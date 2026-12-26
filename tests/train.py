"""Try rule changes for the buy and sell signals. Choose on old data, judge on new data.

    python tests/backtest.py DATA           (old data: see that file)
    python tests/train.py DATA              (needs DATA/new/gold_new_m1.csv.gz and
                                             DATA/new/{EURUSD,GBPUSD}_{2022..2026}.csv.gz,
                                             Dukascopy 1-minute bid bars)

Choosing data: all trades entered before 2023. Test data: 2023 on, not used to choose.
Every variant is fixed in VARIANTS below. Writes docs/signals-training.md."""
import itertools, pathlib, sys
from concurrent.futures import ProcessPoolExecutor
import numpy as np, pandas as pd
import backtest as B

ROOT = B.ROOT
B.COSTS["XAUUSD"] = (100, 0.45, 0.0)  # Dukascopy's median spread in 2023-2026
TEST = pd.Timestamp("2023-01-01").timestamp()
VARIANTS = list(itertools.product([2, 3, 4, 5],                 # stop distance, ATRs
                                  ["none", "ema200", "higher"],  # trend filter
                                  [False, True],                 # ADX above 20 only
                                  [False, True],                 # London and New York hours only
                                  ["trailing", "TP2", "TP3"]))   # how to leave
NOW = (3, "ema200", False, False, "trailing")                    # what the app does


def variants(tf):
    return [v for v in VARIANTS if not (v[3] and tf in ("4h", "1d"))]


def resample(m, sec):
    g = m.groupby((m.t // sec) * sec)
    return pd.DataFrame({"t": g.t.first().index, "o": g.o.first().values, "h": g.h.max().values, "l": g.l.min().values, "c": g.c.last().values, "v": g.v.sum().values})


def sets(data, symbol):
    """[(name, {tf: bars}, finer bars, hours the clock is ahead of UTC)]"""
    old, fine = B.load(data, symbol)
    if symbol == "BTCUSD":
        return [("all", old, fine, 0)]
    new = pathlib.Path(data) / "new"
    if symbol == "XAUUSD":
        m = pd.read_csv(new / "gold_new_m1.csv.gz")[list("tohlcv")]
    else:
        m = pd.concat([pd.read_csv(new / f"{symbol}_{y}.csv.gz") for y in range(2022, 2027)])
        m = m[m.volume > 0]
        m = pd.DataFrame({"t": m.timestamp // 1000, "o": m.open, "h": m.high, "l": m.low, "c": m.close, "v": m.volume})
    m = m.drop_duplicates("t").sort_values("t")
    return [("old", old, fine, 2), ("new", {tf: resample(m, sec) for tf, sec in B.TFS.items()}, m, 0)]


def seeded(x, n, alpha):
    """An average that starts as the plain mean of the first n values, as the app does."""
    out = np.full(len(x), np.nan)
    if len(x) >= n:
        prev = out[n - 1] = sum(x[:n]) / n
        for i in range(n, len(x)):
            prev += alpha * (x[i] - prev)
            out[i] = prev
    return out


def prepare(bars, tf):
    h, l, c, t = (bars[k].to_numpy() for k in "hlct")
    back = np.r_[c[:1], c[:-1]]
    tr = np.maximum(h - l, np.maximum(abs(h - back), abs(l - back)))
    tr[0] = h[0] - l[0]
    atr = seeded(tr.tolist(), 14, 1 / 14)
    up, down = np.r_[0, np.diff(h)], np.r_[0, -np.diff(l)]
    smooth = lambda x: pd.Series(x).ewm(alpha=1 / 14, adjust=False).mean().to_numpy()
    wide = smooth(tr)
    plus = smooth(np.where((up > down) & (up > 0), up, 0)) / wide
    minus = smooth(np.where((down > up) & (down > 0), down, 0)) / wide
    adx = smooth(np.nan_to_num(abs(plus - minus) / (plus + minus)) * 100)
    # Higher timeframe: only bars that had closed by the time this bar closed.
    sec = B.TFS[tf] * 4
    high = bars.groupby(bars.t // sec).c.last()
    trend = high > high.ewm(span=50, adjust=False, min_periods=50).mean()
    down_trend = high < high.ewm(span=50, adjust=False, min_periods=50).mean()
    at = np.searchsorted((high.index.to_numpy() + 1) * sec, t + B.TFS[tf], side="right") - 1
    pick = lambda s: np.where(at >= 0, s.to_numpy()[np.maximum(at, 0)], False)
    return {"atr": atr, "ema200": seeded(c.tolist(), 200, 2 / 201), "adx": adx, "up": pick(trend), "down": pick(down_trend)}


def trail_of(c, atr, mult):
    """The app's ATR trailing stop."""
    out, stop = np.full(len(c), np.nan), 0.0
    for i in range(1, len(c)):
        if atr[i] != atr[i]:
            continue
        k, now, before = mult * atr[i], c[i], c[i - 1]
        if now > stop and before > stop:
            stop = max(now - k, stop)
        elif now < stop and before < stop:
            stop = min(now + k, stop)
        else:
            stop = now - k if now > stop else now + k
        out[i] = stop
    return out


def flips(c, trail):
    ok = np.flatnonzero(np.isfinite(trail))
    above = c[ok] > trail[ok]
    return [(int(i), bool(a), float(trail[i])) for i, a, was in zip(ok[1:], above[1:], above[:-1]) if a != was]


def allowed(signals, x, c, hours, trend, strong, session):
    out = []
    for i, buy, stop in signals:
        if trend == "ema200" and not (x["ema200"][i] == x["ema200"][i] and (c[i] > x["ema200"][i]) == buy):
            continue
        if trend == "higher" and not x["up" if buy else "down"][i]:
            continue
        if strong and not x["adx"][i] > 20:
            continue
        if session and not 7 <= hours[i] < 17:
            continue
        if abs(c[i] - stop) > 0:
            out.append((i, buy, stop))
    return out


def one(job):
    data, symbol = job
    out = {}  # (tf, variant) -> [(time, R, buy)]
    for name, frames, fine, ahead in sets(data, symbol):
        for tf, bars in frames.items():
            bars = bars.reset_index(drop=True)
            x, c, t = prepare(bars, tf), bars.c.to_numpy(), bars.t.to_numpy()
            hours = ((t + B.TFS[tf]) // 3600 - ahead) % 24
            m = B.Market(bars, fine, tf, symbol)
            lines = {k: trail_of(c, x["atr"], k) for k in (2, 3, 4, 5)}
            raw = {k: flips(c, v) for k, v in lines.items()}
            lists = {k: v.tolist() for k, v in lines.items()}
            for v in variants(tf):
                mult, trend, strong, session, way = v
                targets, trailing = B.EXITS[way]
                got = B.run_exit(m, allowed(raw[mult], x, c, hours, trend, strong, session), lists[mult], targets, trailing)
                if name == "old":  # the old files end in March 2022
                    got = [g for g in got if g[0] < TEST]
                elif name == "new":
                    got = [g for g in got if g[0] >= TEST]
                out.setdefault((tf, v), []).extend(got)
            print(symbol, name, tf, "done", flush=True)
    return symbol, out


def by_chance(job):
    """For each chosen chart: the mean R of 200 sets of random entries on the test data,
    with the same count, sides, stop distance and way of leaving."""
    data, symbol, chosen = job
    rng, out = np.random.default_rng(1), {}
    for name, frames, fine, _ in sets(data, symbol):
        if name == "old":
            continue
        for tf, v in chosen:
            bars = frames[tf].reset_index(drop=True)
            x, c, t = prepare(bars, tf), bars.c.to_numpy(), bars.t.to_numpy()
            m = B.Market(bars, fine, tf, symbol)
            mult, trend, strong, session, way = v
            targets, trailing = B.EXITS[way]
            hours = ((t + B.TFS[tf]) // 3600) % 24
            trail = trail_of(c, x["atr"], mult)
            sides = [b for i, b, _ in allowed(flips(c, trail), x, c, hours, trend, strong, session) if t[i] >= TEST]
            usable = np.flatnonzero(np.isfinite(x["atr"]) & (t >= TEST) & (np.arange(len(c)) >= 200))
            behind = {w: (c - w * mult * x["atr"]).tolist() for w in (1, -1)}
            runs = []
            for _ in range(200):
                at = np.sort(rng.choice(usable, len(sides), replace=False))
                entries = [(int(i), bool(b), behind[1 if b else -1][i]) for i, b in zip(at, rng.permutation(sides))]
                got = []
                for k, (i, buy, stop) in enumerate(entries):
                    end = entries[k + 1][0] + 1 if k + 1 < len(entries) else len(c)
                    r = m.trade(i + 1, end, buy, stop, targets, behind[1 if buy else -1] if trailing else None) if i + 1 < len(c) else None
                    if r:
                        got.append(r[0])
                runs.append(np.mean(got) if got else 0.0)
            out[(tf, v)] = runs
    return symbol, out


def mean_r(all_trades, tf, v, keep, least):
    """Mean over symbols of each symbol's mean R, so that no symbol outweighs the others."""
    means = []
    for trades in all_trades.values():
        r = [x[1] for x in trades[(tf, v)] if keep(x[0])]
        if len(r) >= least:
            means.append(np.mean(r))
    return float(np.mean(means)) if len(means) >= 3 else float("-inf")


def main(data):
    with ProcessPoolExecutor() as pool:
        trades = dict(pool.map(one, [(data, s) for s in B.COSTS]))
    year = lambda y: pd.Timestamp(f"{y}-01-01").timestamp()
    lines = ["# Trying to improve the buy and sell signals", "",
             "Made by `tests/train.py`. No orders were sent. The app's rules are not changed.", "",
             f"- Variants tried: {len(variants('1h'))} on 15 minute and 1 hour charts, {len(variants('4h'))} on 4 hour and daily.",
             "- Each was chosen on trades before 2023, then judged once on 2023 to 2026.",
             "- Gold spread is 0.45 here. Swap and slippage are not counted.", ""]
    summary, detail = [], []
    for tf in B.TFS:
        least = 10 if tf == "1d" else 30
        best = max(variants(tf), key=lambda v: mean_r(trades, tf, v, lambda t: t < TEST, least))
        # Walk forward: choose on the years before, trade the next year.
        walk, base = [], []
        for y in range(2018, 2023):
            pick = max(variants(tf), key=lambda v: mean_r(trades, tf, v, lambda t: t < year(y), least if tf != "1d" else 5))
            for s in trades:
                walk += [x[1] for x in trades[s][(tf, pick)] if year(y) <= x[0] < year(y + 1)]
                base += [x[1] for x in trades[s][(tf, NOW)] if year(y) <= x[0] < year(y + 1)]
        before = lambda v: mean_r(trades, tf, v, lambda t: t < TEST, least)
        after = lambda v: mean_r(trades, tf, v, lambda t: t >= TEST, 5)
        summary.append((tf, best, before(NOW), before(best), after(NOW), after(best), np.mean(base), np.mean(walk)))
        positive = sum(after(v) > 0 for v in variants(tf))
        summary[-1] += (positive, len(variants(tf)))
        for s in trades:
            for label, v in (("now", NOW), ("chosen", best)):
                st = B.stats([x for x in trades[s][(tf, v)] if x[0] >= TEST])
                if st:
                    detail.append((s, tf, label, st))
        print(tf, best, "before", round(before(NOW), 3), round(before(best), 3), "after", round(after(NOW), 3), round(after(best), 3), "walk", round(float(np.mean(base)), 3), round(float(np.mean(walk)), 3), "positive", positive, flush=True)
    name = lambda v: f"stop {v[0]} ATR, trend {v[1]}, ADX {'on' if v[2] else 'off'}, hours {'07-17' if v[3] else 'all'}, leave by {v[4]}"
    chosen = [(row[0], v) for row in summary for v in (NOW, row[1])]
    with ProcessPoolExecutor() as pool:
        chance = dict(pool.map(by_chance, [(data, s, chosen) for s in B.COSTS]))
    lines += ["## Against random entries, 2023 to 2026", "", "| Chart | Rules | Random avg R | Beats this share of random runs |", "|---|---|---|---|"]
    for tf, best, *_ in summary:
        for label, v in (("now", NOW), ("chosen", best)):
            runs = np.mean([chance[s][(tf, v)] for s in chance], axis=0)
            got = mean_r(trades, tf, v, lambda t: t >= TEST, 5)
            lines.append(f"| {tf} | {label} | {runs.mean():+.3f} | {100 * (runs < got).mean():.0f}% |")
    lines.append("")
    lines += ["## Average result per trade, in multiples of the risk (R)", "",
              "| Chart | Chosen variant | Before 2023: now | chosen | 2023-2026: now | chosen | Walk forward: now | chosen | Variants above zero in 2023-2026 |",
              "|---|---|---|---|---|---|---|---|---|"]
    lines += [f"| {tf} | {name(v)} | {a:+.3f} | {b:+.3f} | {c:+.3f} | {d:+.3f} | {e:+.3f} | {f:+.3f} | {p} of {n} |" for tf, v, a, b, c, d, e, f, p, n in summary]
    lines += ["", "## 2023 to 2026, symbol by symbol, 1% of the account risked per trade", "",
              "| Symbol | Chart | Rules | Trades | Win | Avg R | Net | Profit factor | Max drop |", "|---|---|---|---|---|---|---|---|---|"]
    lines += [f"| {s} | {tf} | {label} | {x['n']} | {x['win']:.0f}% | {x['mean']:+.3f} | {x['net']:+.0f}% | {x['pf']:.2f} | {x['dd']:.0f}% |" for s, tf, label, x in detail]
    lines += ["", "Data: 2012-2022 from ejtraderLabs/historical-data; 2023-2026 gold from Touhid-HZ/xauusd-tick-data,",
              "euro and pound from tradesensedev/dukascopy-data (all Dukascopy or MetaTrader). Bitcoin from",
              "ff137/bitstamp-btcusd-minute-data.", ""]
    (ROOT / "docs/signals-training.md").write_text("\n".join(lines))


if __name__ == "__main__":
    main(sys.argv[1])
