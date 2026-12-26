"""Trade the app's own buy and sell signals on past market data. No orders are sent.

    git clone https://github.com/ejtraderLabs/historical-data DATA/fx
    git clone https://github.com/ff137/bitstamp-btcusd-minute-data DATA/btc
    cargo build --release --example signals && python tests/backtest.py DATA

Rules (not tuned): default signal settings; enter at the next bar's open; pay spread and
fees; a gap through the stop fills at the open; when one bar touches both stop and target,
the lower timeframe decides, and the stop counts first if it still cannot. One position at
a time. Writes docs/signals-backtest.md."""
import pathlib, subprocess, sys, tempfile
from concurrent.futures import ProcessPoolExecutor
import numpy as np, pandas as pd

ROOT = pathlib.Path(__file__).resolve().parent.parent
# symbol: (price scale of the file, spread in price, fee per side as a share of price)
COSTS = {"XAUUSD": (100, 0.30, 0.0), "EURUSD": (1e5, 0.00010, 0.0), "GBPUSD": (1e5, 0.00015, 0.0), "BTCUSD": (1, 0.0, 0.001)}
TFS = {"15m": 900, "1h": 3600, "4h": 14400, "1d": 86400}
# exit name: (targets in multiples of the risk, stop follows the trailing line)
EXITS = {"TP1": ([1], False), "TP2": ([2], False), "TP3": ([3], False), "thirds": ([1, 2, 3], False), "trailing": ([], True)}
RISK = 0.01
RANDOM_TRADES = 100_000  # per case and exit: 50 to 200 random runs


def load(data, symbol):
    """{timeframe: DataFrame[t,o,h,l,c,v]} plus the finer series used inside a bar."""
    if symbol == "BTCUSD":
        d = pathlib.Path(data) / "btc/data"
        m = pd.concat([pd.read_csv(d / "historical/btcusd_bitstamp_1min_2012-2025.csv.gz"), pd.read_csv(d / "updates/btcusd_bitstamp_1min_latest.csv")])
        m = m.drop_duplicates("timestamp").sort_values("timestamp")
        m = m[m.timestamp >= pd.Timestamp("2015-01-01").timestamp()]  # earlier minutes are mostly empty
        m.columns = list("tohlcv")[: m.shape[1]]
        out = {}
        for name, sec in TFS.items():
            g = m.groupby((m.t // sec) * sec)
            out[name] = pd.DataFrame({"t": g.t.first().index, "o": g.o.first().values, "h": g.h.max().values, "l": g.l.min().values, "c": g.c.last().values, "v": g.v.sum().values})
        return out, m
    scale = COSTS[symbol][0]
    out = {}
    for name, file in [("15m", "m15"), ("1h", "h1"), ("4h", "h4"), ("1d", "d1")]:
        f = pd.read_csv(pathlib.Path(data) / f"fx/{symbol}/{symbol}{file}.csv")
        t = (pd.to_datetime(f.Date) - pd.Timestamp("1970-01-01")) // pd.Timedelta("1s")
        out[name] = pd.DataFrame({"t": t, "o": f.open / scale, "h": f.high / scale, "l": f.low / scale, "c": f.close / scale, "v": f.tick_volume}).drop_duplicates("t").sort_values("t")
    return out, out["15m"]


def app_signals(bars):
    with tempfile.NamedTemporaryFile("w", suffix=".csv", delete=False) as f:
        bars.to_csv(f, header=False, index=False)
    text = subprocess.check_output([str(ROOT / "target/release/examples/signals"), f.name], text=True)
    signals, trail, score = [], np.full(len(bars), np.nan), None
    for row in text.splitlines():
        kind, *x = row.split(",")
        if kind == "S":
            signals.append((int(x[0]), x[1] == "1", float(x[2])))
        elif kind == "T":
            trail[int(x[0])] = float(x[1])
        else:
            score = list(map(int, x))
    pathlib.Path(f.name).unlink()
    return signals, trail, score


class Market:
    def __init__(self, bars, fine, tf, symbol):
        self.t, self.o, self.h, self.l, self.c = (bars[k].to_numpy().tolist() for k in "tohlc")
        self.ft, self.fo, self.fh, self.fl = (fine[k].to_numpy() if k == "t" else fine[k].to_numpy().tolist() for k in "tohl")
        self.sec = TFS[tf]
        _, self.spread, self.fee = COSTS[symbol]

    def parts(self, i):
        """The finer candles inside bar i, or the bar itself where there are none."""
        a, b = np.searchsorted(self.ft, [self.t[i], self.t[i] + self.sec])
        if b - a > 1:
            return zip(self.fo[a:b], self.fh[a:b], self.fl[a:b])
        return [(self.o[i], self.h[i], self.l[i])]

    def trade(self, start, end, buy, line, targets, trail):
        """Enter at bar `start`'s open; leave by stop, target or bar `end`'s open.
        Returns (result in multiples of the risk, last bar used), or None if not takeable.
        Prices in the data are bids: a buy pays the spread going in, a sell going out."""
        way = 1 if buy else -1
        entry = self.o[start] + (self.spread if buy else 0.0)
        out_cost = 0.0 if buy else self.spread
        risk = way * (entry - line)  # the stop is where the chart drew it
        # Nobody can size a trade whose stop is next to the entry: that needs huge leverage.
        planned = way * (self.c[start - 1] - line)
        floor = max(0.5 * planned, 5 * (self.spread + 2 * self.fee * entry))
        if risk <= floor or way * (self.o[start] + out_cost - line) <= 0:
            return None
        goals = [entry + way * k * risk for k in targets]
        part = 1.0 / max(len(goals), 1)
        left, got, stop = 1.0, 0.0, line

        def close(price, size):
            return size * (way * (price - entry) - self.fee * (price + entry)) / risk

        for i in range(start, min(end, len(self.o))):
            if trail is not None and i > start:
                seen = trail[i - 1]
                stop = max(stop, min(seen, self.c[i - 1])) if buy else min(stop, max(seen, self.c[i - 1]))
            # Only look inside the bar when it can matter.
            worst = self.l[i] if buy else self.h[i] + self.spread
            best = self.h[i] if buy else self.l[i] + self.spread
            if way * (worst - stop) > 0 and (not goals or way * (best - goals[0]) < 0):
                continue
            for o, h, l in self.parts(i):
                o, worst, best = o + out_cost, (l if buy else h) + out_cost, (h if buy else l) + out_cost
                if way * (o - stop) <= 0:
                    return got + close(o, left), i
                if way * (worst - stop) <= 0:
                    return got + close(stop, left), i
                while goals and way * (best - goals[0]) >= 0:
                    size = left if len(goals) == 1 else part
                    got += close(goals.pop(0), size)
                    left -= size
                    if left <= 1e-9:
                        return got, i
        if end >= len(self.o):
            return None  # still open
        return got + close(self.o[end] + out_cost, left), end


def run_exit(m, entries, trail, targets, trailing):
    """entries: [(signal bar, buy, stop)]. Returns [(time, R)]."""
    out = []
    for k, (i, buy, stop) in enumerate(entries):
        if i + 1 >= len(m.o):
            continue
        end = entries[k + 1][0] + 1 if k + 1 < len(entries) else len(m.o)
        r = m.trade(i + 1, end, buy, stop, targets, trail if trailing else None)
        if r:
            out.append((m.t[i + 1], r[0], buy))
    return out


def stats(trades):
    r = np.array([x[1] for x in trades])
    if len(r) == 0:
        return None
    equity = np.cumprod(1 + RISK * np.maximum(r, -1 / RISK * 0.999))
    peak = np.maximum.accumulate(np.r_[1.0, equity])[1:]
    loss = -r[r < 0].sum()
    sd = r.std(ddof=1) if len(r) > 1 else 0
    return {"n": len(r), "win": 100 * (r > 0).mean(), "mean": r.mean(), "sum": r.sum(), "net": 100 * (equity[-1] - 1),
            "pf": r[r > 0].sum() / loss if loss else float("inf"), "dd": 100 * (1 - equity / peak).max(), "t": r.mean() / (sd / len(r) ** 0.5) if sd else 0}


def one_symbol(job):
    data, symbol = job
    rng = np.random.default_rng(1)
    rows, panel = [], []
    frames, fine = load(data, symbol)
    for tf, bars in frames.items():
        bars = bars.reset_index(drop=True)
        signals, trail, q = app_signals(bars)
        panel.append((symbol, tf, q))
        m = Market(bars, fine, tf, symbol)
        split = m.t[int(len(bars) * 0.6)]
        first = str(pd.Timestamp(int(m.t[0]), unit="s").date())
        last = str(pd.Timestamp(int(m.t[-1]), unit="s").date())
        # Random entries: same count, same stop distance rule, random bar and side.
        usable = np.flatnonzero(np.isfinite(trail) & (np.arange(len(bars)) >= 200))
        back = np.r_[np.array(m.c)[:1], np.array(m.c)[:-1]]
        wide = np.maximum(np.array(m.h) - np.array(m.l), np.maximum(abs(np.array(m.h) - back), abs(np.array(m.l) - back)))
        atr = pd.Series(wide).ewm(alpha=1 / 14, adjust=False).mean().to_numpy()
        randoms = {name: [] for name in EXITS}
        close = np.array(m.c)
        lines = {way: (close - way * 3 * atr).tolist() for way in (1, -1)}
        for _ in range(max(50, min(200, RANDOM_TRADES // max(len(signals), 1)))):
            at = np.sort(rng.choice(usable, len(signals), replace=False))
            sides = rng.permutation([b for _, b, _ in signals])
            entries = [(int(i), bool(b), m.c[i] - (1 if b else -1) * 3 * float(atr[i])) for i, b in zip(at, sides)]
            for name, (targets, trailing) in EXITS.items():
                # A random trade has no flip line; its trailing stop is the same 3 ATR behind.
                if trailing:
                    res = []
                    for k, (i, buy, stop) in enumerate(entries):
                        end = entries[k + 1][0] + 1 if k + 1 < len(entries) else len(m.o)
                        x = m.trade(i + 1, end, buy, stop, [], lines[1 if buy else -1]) if i + 1 < len(m.o) else None
                        if x:
                            res.append(x[0])
                else:
                    res = [x[1] for x in run_exit(m, entries, trail, targets, False)]
                if res:
                    randoms[name].append(np.mean(res))
        for name, (targets, trailing) in EXITS.items():
            trades = run_exit(m, signals, trail, targets, trailing)
            s = stats(trades)
            if not s:
                continue
            # The same trades with no spread and no fee.
            spread, fee, m.spread, m.fee = m.spread, m.fee, 0.0, 0.0
            s["gross"] = stats(run_exit(m, signals, trail, targets, trailing))["mean"]
            m.spread, m.fee = spread, fee
            rnd = np.array(randoms[name])
            s.update(symbol=symbol, tf=tf, exit=name, first=first, last=last,
                     buys=stats([x for x in trades if x[2]]), sells=stats([x for x in trades if not x[2]]),
                         old=stats([x for x in trades if x[0] < split]), new=stats([x for x in trades if x[0] >= split]),
                     rnd=rnd.mean(), beats=100 * (rnd < s["mean"]).mean())
            rows.append(s)
            print(f"gross={s['gross']:+.3f} {symbol} {tf} {name:8} n={s['n']:5} win={s['win']:.0f}% meanR={s['mean']:+.3f} net={s['net']:+.0f}% pf={s['pf']:.2f} dd={s['dd']:.0f}% random={s['rnd']:+.3f} beats={s['beats']:.0f}%", flush=True)
    return rows, panel


def main(data):
    with ProcessPoolExecutor() as pool:
        done = list(pool.map(one_symbol, [(data, s) for s in COSTS]))
    report([r for rows, _ in done for r in rows], [p for _, panel in done for p in panel])


def report(rows, panel):
    good = [s for s in rows if s["mean"] > 0]
    solid = [s for s in good if s["beats"] >= 95 and s["t"] >= 2 and s["old"] and s["new"] and s["old"]["mean"] > 0 and s["new"]["mean"] > 0]
    lines = ["# Buy and sell signals: test on past data", "",
             "Made by `tests/backtest.py` with the app's own signal code, default settings, nothing tuned.",
             "Past results do not tell what comes next. Swap (overnight interest) and slippage are not counted.", "",
             f"- Cases tested: {len(rows)} (symbol, timeframe, way of leaving).",
             f"- Made money after costs: {len(good)}. Lost money: {len(rows) - len(good)}.",
             f"- Made money in both periods, beat 95% of random entries and had t of 2 or more: {len(solid)}"
             + (": " + ", ".join(f"{s['symbol']} {s['tf']} {s['exit']}" for s in solid) if solid else "."), "",
             "A trade is skipped when the next open leaves less than half the drawn risk, or less than five times its cost.",
             "Risk is 1% of the account per trade. R is the amount risked. PF is profit factor.",
             "Early is the first 60% of the history, late the last 40%.", "",
             "| Symbol | TF | Exit | Trades | Win | Avg R before costs | Avg R | Net | PF | Max drop | Buys avg R | Sells avg R | Early avg R | Late avg R | Random avg R | Beats random |",
             "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for s in rows:
        half = lambda x: f"{x['mean']:+.3f}" if x else "-"
        lines.append(f"| {s['symbol']} | {s['tf']} | {s['exit']} | {s['n']} | {s['win']:.0f}% | {s['gross']:+.3f} | {s['mean']:+.3f} | {s['net']:+.0f}% | {s['pf']:.2f} | {s['dd']:.0f}% | {half(s['buys'])} | {half(s['sells'])} | {half(s['old'])} | {half(s['new'])} | {s['rnd']:+.3f} | {s['beats']:.0f}% |")
    lines += ["", "## Data", "", "| Symbol | TF | From | To |", "|---|---|---|---|"]
    lines += [f"| {s['symbol']} | {s['tf']} | {s['first']} | {s['last']} |" for s in rows if s["exit"] == "TP1"]
    lines += ["", "Costs: gold spread 0.30, EURUSD 1.0 pip, GBPUSD 1.5 pips, BTC 0.1% fee per side.",
              "Gold and forex: ejtraderLabs/historical-data (MetaTrader 5 history). BTC: ff137/bitstamp-btcusd-minute-data",
              "(Zielak (mczielinski), Bitcoin Historical Data, Kaggle, CC BY-SA 4.0, and Bitstamp).", ""]
    (ROOT / "docs/signals-backtest.md").write_text("\n".join(lines))


if __name__ == "__main__":
    main(sys.argv[1])
