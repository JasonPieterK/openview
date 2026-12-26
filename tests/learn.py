"""Train a model to skip weak buy and sell signals, then judge it on data it never saw.

    python tests/learn.py DATA      (same DATA as tests/train.py, plus USDJPY, AUDUSD,
                                     USDCAD and EURJPY files in DATA/new for 2022..2026)

The signals are the app's own. The model only says "take" or "skip". It learns from
gold, euro, pound and Bitcoin trades entered before 2023, and it is chosen by walking
forward one year at a time (2018-2022). It is then judged once on three unseen sets:
the same markets from 2023, four other markets 2012-2022, and those four from 2023.
Writes docs/signals-learning.md."""
import pathlib, sys
from concurrent.futures import ProcessPoolExecutor
import numpy as np, pandas as pd
from sklearn.ensemble import HistGradientBoostingRegressor, RandomForestRegressor
from sklearn.linear_model import Ridge
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler
import backtest as B, train as T

KNOWN = ["XAUUSD", "EURUSD", "GBPUSD", "BTCUSD"]
OTHER = {"USDJPY": (1e3, 0.012, 0.0), "AUDUSD": (1e5, 0.00013, 0.0), "USDCAD": (1e5, 0.00018, 0.0), "EURJPY": (1e3, 0.018, 0.0)}
B.COSTS.update(OTHER)
TFS = ["15m", "1h", "4h"]  # the daily chart has too few trades to learn from
FEATURES = ["adx", "atr_rank", "from_ema200", "higher", "hour_sin", "hour_cos", "weekday", "body", "rsi", "run", "since", "volume", "tf", "buy"]
MODELS = {
    "straight line": lambda: make_pipeline(StandardScaler(), Ridge(alpha=10.0)),
    "boosted trees": lambda: HistGradientBoostingRegressor(max_depth=3, learning_rate=0.03, max_iter=200, min_samples_leaf=200, random_state=1),
    "random forest": lambda: RandomForestRegressor(n_estimators=200, max_depth=5, min_samples_leaf=100, random_state=1, n_jobs=-1),
}
SKIPS = [0.25, 0.5, 0.75]  # share of signals the model throws away, judged on its training data


def rows(job):
    """One row per signal: what was known when it appeared, and what the trade then made."""
    data, symbol = job
    out = []
    for name, frames, fine, ahead in T.sets(data, symbol):
        for tf in TFS:
            bars = frames[tf].reset_index(drop=True)
            x = T.prepare(bars, tf)
            o, c, t, v, atr = bars.o.to_numpy(), bars.c.to_numpy(), bars.t.to_numpy(), bars.v.to_numpy(), x["atr"]
            hour = ((t + B.TFS[tf]) // 3600 - ahead) % 24
            trail = T.trail_of(c, atr, 3)
            every = T.flips(c, trail)
            signals = T.allowed(every, x, c, hour, "ema200", False, False)
            before = {i: (i - every[k - 1][0] if k else 0) for k, (i, _, _) in enumerate(every)}
            change = np.r_[0, np.diff(c)]
            up = pd.Series(np.maximum(change, 0)).ewm(alpha=1 / 14, adjust=False).mean()
            down = pd.Series(np.maximum(-change, 0)).ewm(alpha=1 / 14, adjust=False).mean()
            rsi = (100 * up / (up + down)).to_numpy()
            rank = pd.Series(atr / c).rolling(500, min_periods=100).rank(pct=True).to_numpy()
            usual = pd.Series(v).rolling(50, min_periods=10).median().to_numpy()
            m = B.Market(bars, fine, tf, symbol)
            lines = trail.tolist()
            for k, (i, buy, stop) in enumerate(signals):
                if i + 1 >= len(c) or i < 200:
                    continue
                if (name == "new" and t[i + 1] < T.TEST) or (name == "old" and t[i + 1] >= T.TEST):
                    continue
                end = signals[k + 1][0] + 1 if k + 1 < len(signals) else len(c)
                got = m.trade(i + 1, end, buy, stop, [], lines)
                if not got:
                    continue
                way, a = (1 if buy else -1), atr[i]
                out.append({
                    "symbol": symbol, "chart": tf, "time": int(t[i + 1]), "R": got[0],
                    "adx": x["adx"][i], "atr_rank": rank[i], "from_ema200": way * (c[i] - x["ema200"][i]) / a,
                    "higher": float(x["up" if buy else "down"][i]), "hour_sin": np.sin(hour[i] * np.pi / 12), "hour_cos": np.cos(hour[i] * np.pi / 12),
                    "weekday": (t[i] // 86400 + 4) % 7, "body": way * (c[i] - o[i]) / a, "rsi": rsi[i] if buy else 100 - rsi[i],
                    "run": way * (c[i] - c[i - 24]) / a, "since": before.get(i, 0), "volume": v[i] / usual[i] if usual[i] else 1.0,
                    "tf": B.TFS[tf], "buy": float(buy),
                })
        print(symbol, name, "done", flush=True)
    return out


def fit(kind, frame, skip):
    model = MODELS[kind]()
    X = np.nan_to_num(frame[FEATURES].to_numpy(float))
    model.fit(X, frame.R.clip(-2, 4))
    bar = np.quantile(model.predict(X), skip)
    return lambda f: model.predict(np.nan_to_num(f[FEATURES].to_numpy(float))) > bar


def judge(frame, take, rng):
    """Mean R of all and of the taken signals, and a 95% range for the difference."""
    r, keep = frame.R.to_numpy(), take(frame)
    month = pd.to_datetime(frame.time, unit="s").dt.to_period("M").astype(str) + frame.symbol
    groups = [np.flatnonzero(month.to_numpy() == g) for g in month.unique()]  # trades of one month move together
    gaps = []
    for _ in range(1000):
        at = np.concatenate([groups[i] for i in rng.integers(0, len(groups), len(groups))])
        if keep[at].any():
            gaps.append(r[at][keep[at]].mean() - r[at].mean())
    low, high = np.percentile(gaps, [2.5, 97.5])
    return len(r), int(keep.sum()), r.mean(), r[keep].mean() if keep.any() else 0.0, 100 * (r > 0).mean(), 100 * (r[keep] > 0).mean() if keep.any() else 0.0, low, high


def main(data):
    with ProcessPoolExecutor(4) as pool:
        all_rows = pd.DataFrame([r for part in pool.map(rows, [(data, s) for s in KNOWN + list(OTHER)]) for r in part])
    all_rows = all_rows.sort_values("time").reset_index(drop=True)
    test = T.TEST
    known, other = all_rows[all_rows.symbol.isin(KNOWN)], all_rows[~all_rows.symbol.isin(KNOWN)]
    learn = known[known.time < test]
    year = lambda y: pd.Timestamp(f"{y}-01-01").timestamp()
    walks = []
    for kind in MODELS:
        for skip in SKIPS:
            taken = []
            for y in range(2018, 2023):
                seen, ahead = learn[learn.time < year(y)], learn[(learn.time >= year(y)) & (learn.time < year(y + 1))]
                taken.append(ahead[fit(kind, seen, skip)(ahead)])
            walks.append((pd.concat(taken).R.mean(), kind, skip))
            print(f"walk forward {kind} skip {skip}: {walks[-1][0]:+.3f}", flush=True)
    base = learn[(learn.time >= year(2018))].R.mean()
    score, kind, skip = max(walks)
    take = fit(kind, learn, skip)
    rng = np.random.default_rng(1)
    sets = [("Same 4 markets, 2023-2026", known[known.time >= test]), ("4 new markets, 2012-2022", other[other.time < test]),
            ("4 new markets, 2023-2026", other[other.time >= test])]
    lines = ["# Teaching a model to skip weak signals", "",
             "Made by `tests/learn.py`. No orders were sent. The app's rules are not changed.", "",
             f"- Learned from {len(learn)} trades before 2023. Tried {len(walks)} models and skip levels.",
             f"- Chosen: {kind}, skipping about {skip:.0%}. Walk forward 2018-2022: {score:+.3f}R per trade against {base:+.3f}R for all signals.",
             "- R is the amount risked. Costs counted; swap and slippage not.", "",
             "| Unseen data | Chart | Signals | Kept | Avg R all | Avg R kept | Win all | Win kept | Gain, 95% range |", "|---|---|---|---|---|---|---|---|---|"]
    for label, frame in sets:
        for tf in ["all"] + TFS:
            part = frame if tf == "all" else frame[frame.chart == tf]
            n, k, a, b, wa, wb, low, high = judge(part, take, rng)
            lines.append(f"| {label} | {tf} | {n} | {k} | {a:+.3f} | {b:+.3f} | {wa:.0f}% | {wb:.0f}% | {low:+.3f} to {high:+.3f} |")
            print(lines[-1], flush=True)
    (B.ROOT / "docs/signals-learning.md").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main(sys.argv[1])
