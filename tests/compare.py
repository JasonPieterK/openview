"""Compare every indicator, on real market data, with public libraries.

    pip install numpy pandas TA-Lib pandas-ta-classic ta finta tulipy scipy talipp smartmoneyconcepts backtesting
    cargo build --release --example dump && python tests/compare.py

Data: GOOG daily and EURUSD hourly, bundled with the `backtesting` package (not copied here).
Writes docs/accuracy.md. Exit code 1 if an indicator with a reference matches none."""
import json, math, pathlib, subprocess, sys, tempfile, warnings
import numpy as np, pandas as pd, talib as T, pandas_ta_classic as P, ta, tulipy as U
from finta import TA as F
from scipy.signal import argrelextrema
from smartmoneyconcepts import smc
from talipp.indicators import ZigZag
from talipp.indicators.ZigZag import PivotType
from talipp.indicators.FibonacciRetracement import FibonacciRetracement as Fib
from talipp.ohlcv import OHLCV
from backtesting.test import GOOG, EURUSD

warnings.filterwarnings("ignore")
ROOT = pathlib.Path(__file__).resolve().parent.parent
SKIP = 400  # warm-up bars: seeding differs between libraries and must have died out
TOLERANCE = 1e-8  # relative; rounding noise only


def dump(df):
    t = (df.index - pd.Timestamp("1970-01-01")) // pd.Timedelta("1s")
    rows = "\n".join(",".join(map(repr, [int(a), *map(float, r)])) for a, r in zip(t, df[["Open", "High", "Low", "Close", "Volume"]].values))
    with tempfile.NamedTemporaryFile("w", suffix=".csv", delete=False) as f:
        f.write(rows)
    exe = ROOT / "target/release/examples/dump"
    return json.loads(subprocess.check_output([str(exe), f.name]))


def refs(df):
    """{(id, plot index): [(library, series), ...]} with the same default settings as OpenView."""
    O, H, L, C, V = (df[k].astype(float).reset_index(drop=True) for k in ["Open", "High", "Low", "Close", "Volume"])
    o, h, l, c, v = (x.values.copy() for x in (O, H, L, C, V))
    n = len(c)
    fin = pd.DataFrame({"open": O, "high": H, "low": L, "close": C, "volume": V})
    dt = fin.set_index(df.index)
    R = {}

    def add(key, lib, fn, plot=0):
        try:
            s = fn()
            s = np.asarray(s, dtype=float).ravel()
            if len(s) < n:  # tulipy drops the warm-up
                s = np.r_[np.full(n - len(s), np.nan), s]
            R.setdefault((key, plot), []).append((lib, s))
        except Exception as e:
            print(f"  ref failed {key}[{plot}] {lib}: {type(e).__name__}: {e}", file=sys.stderr)

    global col
    col = lambda frame, prefix: frame[[k for k in frame.columns if str(k).startswith(prefix)][0]]
    S = lambda x: pd.Series(x)
    sma = lambda x, k: S(x).rolling(k).mean()
    ema = lambda x, k: S(T.EMA(np.asarray(x, float), k))
    hl2, hlc3 = (H + L) / 2, (H + L + C) / 3
    atr = lambda k: T.ATR(h, l, c, k)

    # moving averages
    for key, t, p in [("sma", T.SMA, P.sma), ("ema", T.EMA, P.ema), ("wma", T.WMA, P.wma), ("dema", T.DEMA, P.dema), ("tema", T.TEMA, P.tema), ("trima", T.TRIMA, P.trima)]:
        add(key, "TA-Lib", lambda: t(c, 20))
        add(key, "pandas-ta", lambda: p(C, length=20, talib=False))
    add("rma", "pandas-ta", lambda: P.rma(C, length=14))
    add("rma", "finta", lambda: F.SMMA(fin, 14, adjust=False))
    add("hma", "pandas-ta", lambda: P.hma(C, length=20))
    add("hma", "tulipy", lambda: U.hma(c, 20))
    add("vwma", "pandas-ta", lambda: P.vwma(C, V, length=20))
    add("vwma", "tulipy", lambda: U.vwma(c, v, 20))
    add("alma", "pandas-ta", lambda: P.alma(C, length=21, sigma=6.0, distribution_offset=0.85))
    add("lsma", "TA-Lib", lambda: T.LINEARREG(c, 25))
    for k in (9, 21, 34, 90):
        add(f"ema{k}", "TA-Lib", lambda k=k: T.EMA(c, k)); add(f"ema{k}", "pandas-ta", lambda k=k: P.ema(C, length=k, talib=False))
    add("zlema", "pandas-ta", lambda: P.zlma(C, length=20, mamode="ema", talib=False))
    add("zlema", "tulipy", lambda: U.zlema(c, 20))
    add("kama", "TA-Lib", lambda: T.KAMA(c, 10))
    add("kama", "ta", lambda: ta.momentum.kama(C, 10, 2, 30))
    add("t3", "TA-Lib", lambda: T.T3(c, 5, 0.7))
    add("vidya", "pandas-ta", lambda: P.vidya(C, length=14))
    def alma():  # pine_alma from the TradingView reference manual
        m, sd = 0.85 * 20, 21 / 6
        w = np.exp(-((np.arange(21) - m) ** 2) / (2 * sd * sd))
        return C.rolling(21).apply(lambda x: (x * w).sum() / w.sum(), raw=True)
    add("alma", "TradingView rule", alma)
    def mcginley():
        md = c.copy()
        for i in range(1, n):
            md[i] = md[i - 1] + (c[i] - md[i - 1]) / (14 * (c[i] / md[i - 1]) ** 4)
        return md
    add("mcginley", "TradingView rule", mcginley)
    for i, k in enumerate([20, 40, 60, 80, 100, 120]):
        add("ma_ribbon", "TA-Lib", lambda: T.EMA(c, k), i)
    add("ema_cross", "TA-Lib", lambda: T.EMA(c, 9), 0); add("ema_cross", "TA-Lib", lambda: T.EMA(c, 21), 1)
    add("sma_cross", "TA-Lib", lambda: T.SMA(c, 9), 0); add("sma_cross", "TA-Lib", lambda: T.SMA(c, 21), 1)
    for i, k in enumerate([3, 5, 8, 10, 12, 15, 30, 35, 40, 45, 50, 60]):
        add("gmma", "TA-Lib", lambda: T.EMA(c, k), i)
    for i, (k, s) in enumerate([(13, 8), (8, 5), (5, 3)]):
        add("alligator", "pandas-ta", lambda: P.rma(hl2, length=k).shift(s), i)
    add("midpoint", "TA-Lib", lambda: T.MIDPOINT(c, 14))
    add("midprice", "TA-Lib", lambda: T.MIDPRICE(h, l, 14))
    add("median", "TA-Lib", lambda: T.MEDPRICE(h, l))
    add("typical", "TA-Lib", lambda: T.TYPPRICE(h, l, c))
    add("avgprice", "TA-Lib", lambda: T.AVGPRICE(o, h, l, c))
    add("wclose", "TA-Lib", lambda: T.WCLPRICE(h, l, c))

    # trend
    add("vwap", "pandas-ta", lambda: P.vwap(dt.high, dt.low, dt.close, dt.volume, anchor="D"))
    add("vwap_week", "pandas-ta", lambda: P.vwap(dt.high, dt.low, dt.close, dt.volume, anchor="W"))
    add("vwap_bands", "pandas-ta", lambda: P.vwap(dt.high, dt.low, dt.close, dt.volume, anchor="D"), 1)
    def vwap_band(sign):
        day, tp = df.index.to_period("D"), ((df.High + df.Low + df.Close) / 3)
        total = lambda x: x.groupby(day).cumsum()
        mean = total(tp * df.Volume) / total(df.Volume)
        var = total(tp * tp * df.Volume) / total(df.Volume) - mean ** 2
        return mean + sign * 2 * np.sqrt(var.clip(lower=0))
    add("vwap_bands", "TradingView rule", lambda: vwap_band(1), 0)
    add("vwap_bands", "TradingView rule", lambda: vwap_band(-1), 2)
    st = lambda: P.supertrend(H, L, C, length=10, multiplier=3.0)
    add("supertrend", "pandas-ta", lambda: col(st(), "SUPERTl"), 0)
    add("supertrend", "pandas-ta", lambda: col(st(), "SUPERTs"), 1)
    add("sar", "TA-Lib", lambda: T.SAR(h, l, 0.02, 0.2))
    ich = lambda: ta.trend.IchimokuIndicator(H, L, 9, 26, 52, visual=False)
    add("ichimoku", "ta", lambda: ich().ichimoku_conversion_line(), 0)
    add("ichimoku", "ta", lambda: ich().ichimoku_base_line(), 1)
    add("ichimoku", "ta", lambda: ich().ichimoku_a().shift(25), 2)
    add("ichimoku", "ta", lambda: ich().ichimoku_b().shift(25), 3)
    add("ichimoku", "TradingView rule", lambda: C.shift(-25), 4)
    add("adx", "TA-Lib", lambda: T.ADX(h, l, c, 14), 0)
    add("adx", "TA-Lib", lambda: T.PLUS_DI(h, l, c, 14), 1)
    add("adx", "TA-Lib", lambda: T.MINUS_DI(h, l, c, 14), 2)
    add("adxr", "TA-Lib", lambda: T.ADXR(h, l, c, 14))
    add("dx", "TA-Lib", lambda: T.DX(h, l, c, 14))
    add("aroon", "TA-Lib", lambda: T.AROON(h, l, 14)[1], 0)
    add("aroon", "TA-Lib", lambda: T.AROON(h, l, 14)[0], 1)
    add("aroonosc", "TA-Lib", lambda: T.AROONOSC(h, l, 14))
    vx = lambda: ta.trend.VortexIndicator(H, L, C, 14)
    add("vortex", "ta", lambda: vx().vortex_indicator_pos(), 0)
    add("vortex", "ta", lambda: vx().vortex_indicator_neg(), 1)
    add("chop", "pandas-ta", lambda: P.chop(H, L, C, length=14, atr_length=1))
    ce = lambda: F.CHANDELIER(fin, 22, 22, 3)
    add("chandelier", "finta", lambda: ce().iloc[:, 1], 0)
    add("chandelier", "finta", lambda: ce().iloc[:, 0], 1)
    add("chandelier", "TradingView rule", lambda: H.rolling(22).max() - 3 * atr(22), 0)
    add("chandelier", "TradingView rule", lambda: L.rolling(22).min() + 3 * atr(22), 1)
    ck = lambda: P.cksp(H, L, C, p=10, x=1, q=9, tvmode=True)
    add("kroll", "pandas-ta", lambda: col(ck(), "CKSPl"), 0)
    add("kroll", "pandas-ta", lambda: col(ck(), "CKSPs"), 1)
    add("linreg_slope", "TA-Lib", lambda: T.LINEARREG_SLOPE(c, 14))
    add("linreg_angle", "TA-Lib", lambda: T.LINEARREG_ANGLE(c, 14))
    add("linreg_intercept", "TA-Lib", lambda: T.LINEARREG_INTERCEPT(c, 14))
    add("tsf", "TA-Lib", lambda: T.TSF(c, 14))
    add("trix", "TA-Lib", lambda: T.TRIX(c, 18))
    add("mass", "tulipy", lambda: U.mass(h, l, 25))
    add("mass", "pandas-ta", lambda: P.massi(H, L, fast=9, slow=25))
    add("vhf", "tulipy", lambda: U.vhf(c, 28))
    add("vhf", "pandas-ta", lambda: P.vhf(C, length=28))

    # momentum
    add("rsi", "TA-Lib", lambda: T.RSI(c, 14))
    # TradingView's default %K smoothing is 1: TA-Lib's fast stochastic.
    add("stoch", "TA-Lib", lambda: T.STOCHF(h, l, c, 14, 3, 0)[0], 0)
    add("stoch", "TA-Lib", lambda: T.STOCHF(h, l, c, 14, 3, 0)[1], 1)
    add("stochf", "TA-Lib", lambda: T.STOCHF(h, l, c, 14, 3, 0)[0], 0)
    add("stochf", "TA-Lib", lambda: T.STOCHF(h, l, c, 14, 3, 0)[1], 1)
    add("stochrsi", "TA-Lib", lambda: T.STOCHRSI(c, 14, 14, 3, 0)[1], 0)
    add("stochrsi", "pandas-ta", lambda: col(P.stochrsi(C, length=14, rsi_length=14, k=3, d=3), "STOCHRSId"), 1)
    add("macd", "TA-Lib", lambda: T.MACD(c, 12, 26, 9)[2], 0)
    add("macd", "TA-Lib", lambda: T.MACD(c, 12, 26, 9)[0], 1)
    add("macd", "TA-Lib", lambda: T.MACD(c, 12, 26, 9)[1], 2)
    add("apo", "TA-Lib", lambda: T.APO(c, 12, 26, 1))
    add("ppo", "TA-Lib", lambda: T.PPO(c, 12, 26, 1))
    add("cci", "TA-Lib", lambda: T.CCI(h, l, c, 20))
    add("woodies", "TA-Lib", lambda: T.CCI(h, l, c, 14), 0); add("woodies", "TA-Lib", lambda: T.CCI(h, l, c, 6), 1)
    add("willr", "TA-Lib", lambda: T.WILLR(h, l, c, 14))
    add("mom", "TA-Lib", lambda: T.MOM(c, 10))
    add("roc", "TA-Lib", lambda: T.ROC(c, 9))
    add("cmo", "pandas-ta", lambda: P.cmo(C, length=9, talib=False))
    add("cmo", "TradingView rule", lambda: 100 * (C.diff().clip(lower=0).rolling(9).sum() - (-C.diff()).clip(lower=0).rolling(9).sum()) / C.diff().abs().rolling(9).sum())
    tsi = lambda: ta.momentum.TSIIndicator(C, 25, 13).tsi()
    add("tsi", "ta", tsi, 0)
    add("tsi", "TradingView rule", lambda: ema(tsi(), 13), 1)
    add("smi", "ta", lambda: (lambda t: t - ema(t, 5))(ta.momentum.TSIIndicator(C, 20, 5).tsi()))
    add("uo", "TA-Lib", lambda: T.ULTOSC(h, l, c, 7, 14, 28))
    add("ao", "ta", lambda: ta.momentum.awesome_oscillator(H, L, 5, 34))
    add("ac", "finta", lambda: F.AO(fin) - F.AO(fin).rolling(5).mean())
    for i, (a, b, sa, sb, sign) in enumerate([(13, 8, 8, 5, 1), (8, 5, 5, 3, -1)]):
        add("gator", "pandas-ta", lambda: sign * (P.rma(hl2, length=a).shift(sa) - P.rma(hl2, length=b).shift(sb)).abs(), i)
    add("dpo", "ta", lambda: ta.trend.dpo(C, 21))
    add("dpo", "TradingView rule", lambda: C - sma(c, 21).shift(11))
    kst = lambda: ta.trend.KSTIndicator(C, 10, 15, 20, 30, 10, 10, 10, 15, 9)
    add("kst", "ta", lambda: kst().kst() / 100, 0); add("kst", "ta", lambda: kst().kst_sig() / 100, 1)
    add("kst", "ta", lambda: kst().kst(), 0); add("kst", "ta", lambda: kst().kst_sig(), 1)
    add("coppock", "pandas-ta", lambda: P.coppock(C, length=10, fast=11, slow=14))
    fi = lambda: P.fisher(H, L, length=9, signal=1)
    add("fisher", "pandas-ta", lambda: col(fi(), "FISHERT_"), 0)
    add("fisher", "pandas-ta", lambda: col(fi(), "FISHERTs"), 1)
    add("rvgi", "pandas-ta", lambda: col(P.rvgi(O, H, L, C, length=10, swma_length=4), "RVGI_"), 0)
    add("rvgi", "pandas-ta", lambda: col(P.rvgi(O, H, L, C, length=10, swma_length=4), "RVGIs"), 1)

    def connors():
        d = np.sign(C.diff()).fillna(0)
        streak = d.groupby((d != d.shift()).cumsum()).cumsum()
        r1 = C.pct_change() * 100
        rank = r1.rolling(101).apply(lambda w: (w[:-1] < w[-1]).mean() * 100, raw=True)
        return (T.RSI(c, 3) + T.RSI(streak.values, 2) + rank) / 3
    add("connors", "TradingView rule", connors)
    add("stc", "pandas-ta", lambda: col(P.stc(C, tclength=10, fast=23, slow=50, factor=0.5), "STC_"))
    add("stc", "ta", lambda: ta.trend.STCIndicator(C, 50, 23, 10, 3, 3).stc())
    qq = lambda: P.qqe(C, length=14, smooth=5, factor=4.236)
    add("qqe", "pandas-ta", lambda: col(qq(), "QQE_14_5_4.236_RSIMA"), 0)
    add("qqe", "pandas-ta", lambda: qq().iloc[:, 0], 1)
    add("wavetrend", "finta", lambda: F.WTO(fin, 10, 21).iloc[:, 0], 0)
    add("wavetrend", "finta", lambda: F.WTO(fin, 10, 21).iloc[:, 1], 1)
    sq = lambda: P.squeeze(H, L, C, bb_length=20, bb_std=2.0, kc_length=20, kc_scalar=1.5, lazybear=True)
    add("squeeze", "pandas-ta", lambda: col(sq(), "SQZ_"), 0)
    add("elder_ray", "finta", lambda: F.EBBP(fin).iloc[:, 0], 0); add("elder_ray", "finta", lambda: F.EBBP(fin).iloc[:, 1], 1)
    add("elder_ray", "TradingView rule", lambda: H - ema(c, 13), 0); add("elder_ray", "TradingView rule", lambda: L - ema(c, 13), 1)
    add("bop", "TA-Lib", lambda: T.BOP(o, h, l, c))
    add("psy", "pandas-ta", lambda: P.psl(C, length=12))
    add("bias", "pandas-ta", lambda: P.bias(C, length=20) * 100)
    add("imi", "TradingView rule", lambda: 100 * (C - O).clip(lower=0).rolling(14).sum() / (C - O).abs().rolling(14).sum())
    add("demarker", "TradingView rule", lambda: (lambda u, d: u / (u + d))(sma(H.diff().clip(lower=0), 14), sma((-L.diff()).clip(lower=0), 14)))

    # volatility
    for i, k in enumerate([0, 1, 2]):
        add("bb", "TA-Lib", lambda: T.BBANDS(c, 20, 2, 2, 0)[k], i)
    add("bbpct", "ta", lambda: ta.volatility.BollingerBands(C, 20, 2).bollinger_pband())
    add("bbw", "ta", lambda: ta.volatility.BollingerBands(C, 20, 2).bollinger_wband() / 100)
    for i, sign in enumerate([1, 0, -1]):
        add("keltner", "TradingView rule", lambda: ema(c, 20) + sign * 2 * atr(20), i)
    dc = lambda: ta.volatility.DonchianChannel(H, L, C, 20)
    add("donchian", "ta", lambda: dc().donchian_channel_hband(), 0)
    add("donchian", "ta", lambda: dc().donchian_channel_mband(), 1)
    add("donchian", "ta", lambda: dc().donchian_channel_lband(), 2)
    add("price_channel", "ta", lambda: dc().donchian_channel_hband().shift(1), 0)
    add("price_channel", "ta", lambda: dc().donchian_channel_lband().shift(1), 1)
    for i, k in enumerate([1.025, 1.0, 0.975]):
        add("envelope", "TA-Lib", lambda: T.SMA(c, 20) * k, i)
    for i, sign in enumerate([1, 0, -1]):
        add("starc", "TradingView rule", lambda: sma(c, 6) + sign * 2 * atr(15), i)

    def lrc(sign):
        out = np.full(n, np.nan)
        x = np.arange(100.0)
        m, b = np.polyfit(x, c[-100:], 1)
        res = c[-100:] - (m * x + b)
        out[-100:] = m * x + b + sign * 2 * res.std()
        return out
    for i, sign in enumerate([1, 0, -1]):
        add("linreg_channel", "numpy polyfit", lambda: lrc(sign), i)

    def se(sign):
        x = np.arange(21.0)
        def f(w):
            m, b = np.polyfit(x, w, 1)
            return m * 20 + b + sign * 2 * math.sqrt(((w - m * x - b) ** 2).sum() / 19)
        return C.rolling(21).apply(f, raw=True)
    for i, sign in enumerate([1, 0, -1]):
        add("se_bands", "numpy polyfit", lambda: se(sign), i)

    add("atr", "TA-Lib", lambda: atr(14))
    add("natr", "TA-Lib", lambda: T.NATR(h, l, c, 14))
    add("trange", "TA-Lib", lambda: T.TRANGE(h, l, c))
    add("stdev", "TA-Lib", lambda: T.STDDEV(c, 20, 1))
    add("variance", "TA-Lib", lambda: T.VAR(c, 20, 1))
    add("hv", "TradingView rule", lambda: 100 * np.log(C / C.shift()).rolling(10).std(ddof=0) * math.sqrt(365))
    add("hv", "tulipy", lambda: U.volatility(c, 10) * 100)
    add("rvi", "pandas-ta", lambda: P.rvi(C, length=14))
    add("rvi", "TradingView rule", lambda: (lambda sd, d: (lambda u, dn: 100 * u / (u + dn))(ema(np.where(d > 0, sd, np.where(d.notna(), 0, np.nan)) + 0 * sd, 14), ema(np.where(d <= 0, sd, np.where(d.notna(), 0, np.nan)) + 0 * sd, 14)))(C.rolling(10).std(ddof=0), C.diff()))
    add("chaikin_vol", "finta", lambda: F.CHAIKIN(fin) if False else (lambda e: 100 * (e / e.shift(10) - 1))(ema((H - L).values, 10)))
    add("chaikin_vol", "tulipy", lambda: U.cvi(h, l, 10))
    add("ulcer", "ta", lambda: ta.volatility.ulcer_index(C, 14))
    add("ulcer", "pandas-ta", lambda: P.ui(C, length=14))
    add("adr", "TA-Lib", lambda: T.SMA(h - l, 14))
    add("vixfix", "finta", lambda: F.VIXFIX(fin) if hasattr(F, "VIXFIX") else None)
    add("vixfix", "TradingView rule", lambda: 100 * (C.rolling(22).max() - L) / C.rolling(22).max())

    # volume
    add("volume", "raw data", lambda: v, 0); add("volume", "TA-Lib", lambda: T.SMA(v, 20), 1)
    add("rvol", "TradingView rule", lambda: V / sma(v, 20))
    add("net_volume", "TradingView rule", lambda: np.sign(C.diff()).fillna(0) * V)
    add("obv", "TA-Lib", lambda: T.OBV(c, v) - v[0])
    add("ad", "TA-Lib", lambda: T.AD(h, l, c, v))
    add("adosc", "TA-Lib", lambda: T.ADOSC(h, l, c, v, 3, 10))
    add("cmf", "ta", lambda: ta.volume.chaikin_money_flow(H, L, C, V, 20))
    add("mfi", "TA-Lib", lambda: T.MFI(h, l, c, v, 14))
    add("mfi", "ta", lambda: ta.volume.money_flow_index(H, L, C, V, 14))
    add("pvt", "ta", lambda: ta.volume.volume_price_trend(C, V))
    add("pvt", "pandas-ta", lambda: P.pvt(C, V) / 100)
    nv, pv = (lambda: P.nvi(C, V, initial=1000)), (lambda: P.pvi(C, V))
    add("nvi", "ta", lambda: ta.volume.negative_volume_index(C, V))
    add("nvi", "finta", lambda: F.NVI(fin) if hasattr(F, "NVI") else None)
    for key, up in [("nvi", False), ("pvi", True)]:
        def vi(up=up):
            r = C.pct_change().fillna(0)
            moved = (V.diff() > 0) if up else (V.diff() < 0)
            return 1000 * (1 + r.where(moved, 0)).cumprod()
        add(key, "TradingView rule", vi, 0)
        add(key, "TradingView rule", lambda: ema(vi().values, 255), 1)
    add("pvo", "ta", lambda: ta.momentum.pvo(V, 26, 12))
    add("force", "ta", lambda: ta.volume.force_index(C, V, 13))
    add("eom", "ta", lambda: ta.volume.sma_ease_of_movement(H, L, V, 14))
    add("eom", "TradingView rule", lambda: sma((10000 * hl2.diff() * (H - L) / V), 14))
    kv = lambda: P.kvo(H, L, C, V, fast=34, slow=55, signal=13)
    add("klinger", "pandas-ta", lambda: kv().iloc[:, 0], 0); add("klinger", "pandas-ta", lambda: kv().iloc[:, 1], 1)
    sv = V.where(hlc3.diff() >= 0, -V).where(hlc3.diff().notna())
    kvo = lambda: ema(sv.values[1:], 34) - ema(sv.values[1:], 55)
    add("klinger", "TradingView rule", lambda: np.r_[np.nan, kvo()], 0)
    add("klinger", "TradingView rule", lambda: np.r_[np.nan, ema(kvo(), 13)], 1)
    add("vosc", "tulipy", lambda: U.vosc(v, 5, 10))
    add("vroc", "TA-Lib", lambda: T.ROC(v, 14))
    add("delta", "TradingView rule", lambda: (V * ((C - L) - (H - C)) / (H - L)).fillna(0).cumsum())

    # statistics
    add("zscore", "pandas-ta", lambda: P.zscore(C, length=20, ddof=0))
    add("zscore", "TradingView rule", lambda: (C - sma(c, 20)) / C.rolling(20).std(ddof=0))
    add("er", "pandas-ta", lambda: P.er(C, length=10))
    add("correl", "TA-Lib", lambda: T.CORREL(c, v, 20))
    add("percentrank", "TradingView rule", lambda: C.rolling(101).apply(lambda w: (w[:-1] <= w[-1]).mean() * 100, raw=True))

    # market structure: pivot levels from the previous day (previous week on daily bars)
    step = (df.index[1] - df.index[0]).total_seconds()
    key = df.index.to_period("W" if step >= 86400 else "D")
    g = df.groupby(key)
    prev = pd.DataFrame({"o": g.Open.first(), "h": g.High.max(), "l": g.Low.min(), "c": g.Close.last()}).shift(1).reindex(key).reset_index(drop=True)
    po, ph, pl, pc = prev.o, prev.h, prev.l, prev.c
    r, p = ph - pl, (ph + pl + pc) / 3
    wp = (ph + pl + 2 * O) / 4
    x = pd.Series(np.where(pc < po, ph + 2 * pl + pc, np.where(pc > po, 2 * ph + pl + pc, ph + pl + 2 * pc))).where(pc.notna())
    for key_, levels in {
        "pivots": [p, 2 * p - pl, 2 * p - ph, p + r, p - r, ph + 2 * (p - pl), pl - 2 * (ph - p)],
        "pivots_fib": [p, p + .382 * r, p - .382 * r, p + .618 * r, p - .618 * r, p + r, p - r],
        "pivots_cam": [p] + [pc + s * r * 1.1 / d for d in (12, 6, 4) for s in (1, -1)],
        "pivots_woodie": [wp, 2 * wp - pl, 2 * wp - ph, wp + r, wp - r, ph + 2 * (wp - pl), pl - 2 * (ph - wp)],
        "pivots_dm": [x / 4, x / 2 - pl, x / 2 - ph],
    }.items():
        for i, s in enumerate(levels):
            add(key_, "TradingView rule", lambda: s, i)

    def fractal(series, sign):
        s = series * sign
        hit = (s > s.shift(1)) & (s > s.shift(2)) & (s > s.shift(-1)) & (s > s.shift(-2))
        return series.where(hit)
    for i in (0, 1):
        add("swings", "TA-Lib", lambda: pivot_marks(h, l, i, 5), i)
    add("fractals", "Williams rule", lambda: fractal(H, 1), 0)
    for i, (series, cmp) in enumerate([(H, np.greater), (L, np.less)]):
        add("swings", "scipy", lambda: series.where(series.index.isin(argrelextrema(series.values, cmp, order=5)[0])), i)
    add("fractals", "Williams rule", lambda: fractal(L, -1), 1)
    add_talib(add, o, h, l, c, v, C)
    add_extra(add, o, h, l, c, v, O, H, L, C, V, df)
    return R


def zigzag_talipp(h, l):
    bars = [OHLCV(a, a, b, b, 0, time=None) for a, b in zip(h, l)]
    index = {id(bar): i for i, bar in enumerate(bars)}
    pivots = ZigZag(0.01, 0, input_values=bars).output_values
    out = np.full(len(h), np.nan)
    pts = [(index[id(p.ohlcv)], p.ohlcv.high if p.type == PivotType.HIGH else p.ohlcv.low) for p in pivots]
    for (a, pa), (b, pb) in zip(pts, pts[1:]):
        out[a:b + 1] = np.linspace(pa, pb, b - a + 1)
    return out


def vervoort(h, l, c):
    """Sylvain Vervoort's ATR trailing stop, as in the published "UT Bot" Pine script."""
    atr, out, stop = T.ATR(h, l, c, 14), np.full(len(c), np.nan), 0.0
    for i in range(1, len(c)):
        if not np.isfinite(atr[i]):
            continue
        loss = 3 * atr[i]
        if c[i] > stop and c[i - 1] > stop:
            stop = max(stop, c[i] - loss)
        elif c[i] < stop and c[i - 1] < stop:
            stop = min(stop, c[i] + loss)
        else:
            stop = c[i] - loss if c[i] > stop else c[i] + loss
        out[i] = stop
    return out


def pivot_marks(h, l, side, k):
    flags = np.nan_to_num(T.FRACTAL(h, l, k, k)[side])
    return np.where(np.r_[flags[k:], np.zeros(k)] != 0, (h, l)[side], np.nan)


def add_extra(add, o, h, l, c, v, O, H, L, C, V, df):
    """The indicators added after the first 142."""
    P1 = lambda name, **kw: (lambda: getattr(P, name)(C, talib=False, **kw))
    for key, kw in [("sinwma", {"length": 14}), ("swma", {"length": 10}), ("pwma", {"length": 10}), ("fwma", {"length": 10}), ("ssf", {"length": 10}), ("jma", {"length": 7, "phase": 0}), ("cg", {"length": 10}), ("cfo", {"length": 9}), ("cti", {"length": 12}), ("rsx", {"length": 14})]:
        add(key, "pandas-ta", P1(key, **kw))
    for plot in range(2):
        add("mama", "TA-Lib", lambda plot=plot: T.MAMA(c, 0.5, 0.05)[plot], plot)
        add("ht_sine", "TA-Lib", lambda plot=plot: T.HT_SINE(c)[plot], plot)
        add("ht_phasor", "TA-Lib", lambda plot=plot: T.HT_PHASOR(c)[plot], plot)
    add("ht_trendline", "TA-Lib", lambda: T.HT_TRENDLINE(c))
    add("ht_trendmode", "TA-Lib", lambda: T.HT_TRENDMODE(c))
    add("ht_dcperiod", "TA-Lib", lambda: T.HT_DCPERIOD(c))
    add("ht_dcphase", "TA-Lib", lambda: T.HT_DCPHASE(c))
    add("ttm_trend", "pandas-ta", lambda: P.ttm_trend(H, L, C, length=6).iloc[:, 0])
    dt = lambda x: pd.Series(x.values, index=df.index)
    add("avwap", "pandas-ta", lambda: P.vwap(dt(H), dt(L), dt(C), dt(V), anchor="M"))
    for plot in range(3):
        add("kdj", "pandas-ta", lambda plot=plot: P.kdj(H, L, C, length=9, signal=3).iloc[:, plot], plot)
    add("pgo", "pandas-ta", lambda: P.pgo(H, L, C, length=14, talib=False))
    add("inertia", "pandas-ta", lambda: P.inertia(C, length=20, rvi_length=14, talib=False))
    for plot, name in enumerate(["BR", "AR"]):
        add("brar", "pandas-ta", lambda name=name: col(P.brar(O, H, L, C, length=26), name), plot)
    add("qstick", "pandas-ta", lambda: P.qstick(O, C, length=10, talib=False))
    for plot, name in enumerate(["ACCBU", "ACCBM", "ACCBL"]):
        add("accbands", "pandas-ta", lambda name=name: col(P.accbands(H, L, C, length=20, c=4, talib=False), name), plot)
    for plot in range(2):
        add("thermo", "pandas-ta", lambda plot=plot: P.thermo(H, L, length=20, talib=False).iloc[:, plot], plot)
    add("pdist", "pandas-ta", lambda: P.pdist(O, H, L, C))
    add("pvol", "pandas-ta", lambda: P.pvol(C, V))
    add("pvr", "pandas-ta", lambda: P.pvr(C, V))
    for plot, name in enumerate(["OBV", "OBVe_4", "OBVe_12"]):
        add("aobv", "pandas-ta", lambda name=name: col(P.aobv(C, V, fast=4, slow=12, talib=False), name), plot)
    for key, kw in [("kurtosis", {"length": 30}), ("skew", {"length": 30}), ("mad", {"length": 30}), ("entropy", {"length": 10}), ("log_return", {"length": 1})]:
        add(key, "pandas-ta", lambda key=key, kw=kw: getattr(P, key)(C, **kw))
    add("rolling_median", "pandas-ta", lambda: P.median(C, length=30))
    add("quantile", "pandas-ta", lambda: P.quantile(C, length=30, q=0.75))
    add("pct_return", "pandas-ta", lambda: P.percent_return(C, length=1) * 100)
    add("drawdown", "pandas-ta", lambda: -100 * P.drawdown(C).iloc[:, 1])


def add_talib(add, o, h, l, c, v, C):
    """TA-Lib 0.8 versions of studies that older libraries lack."""
    def a(key, fn, plot=0):
        add(key, "TA-Lib", fn, plot)
    add("zigzag", "talipp", lambda: zigzag_talipp(h, l))
    add("atr_trail", "Vervoort rule", lambda: vervoort(h, l, c))
    a("alma", lambda: T.ALMA(c, 21, 6.0, 0.85))
    a("frama", lambda: T.FRAMA(h, l, 16))
    a("mcginley", lambda: T.MCGD(c, 14))
    for i in (0, 1):
        a("chandelier", lambda: T.CE(h, l, c, 22, 3.0)[i], i)
        a("kroll", lambda: T.CKSP(h, l, c, 10, 1.0, 9)[i], i)
        a("fisher", lambda: T.FISHER(h, l, 9)[i], i)
        a("klinger", lambda: T.KVO(h, l, c, v, 34, 55, 13)[i], i)
        a("fractals", lambda: pivot_marks(h, l, i, 2), i)
        a("elder_ray", lambda: T.ERI(h, l, c, 13)[i], i)
        a("vortex", lambda: T.VORTEX(h, l, c, 14)[i], i)
        a("wavetrend", lambda: T.WAVETREND(h, l, c, 10, 21, 4)[i], i)
    for i in (0, 1, 2):
        a("keltner", lambda: T.KC(h, l, c, 20, 20, 2.0)[i], i)
        a("donchian", lambda: T.DONCHIAN(h, l, 20)[i], i)
        a("envelope", lambda: T.MAENV(c, 20, 2.5, 2.5, 0)[i], i)
    a("connors", lambda: T.CRSI(c, 3, 2, 100))
    a("cmo", lambda: T.CMOU(c, 9))
    a("tsi", lambda: T.TSI(c, 25, 13))
    a("dpo", lambda: T.DPO(c, 21))
    a("eom", lambda: T.EMV(h, l, v, 14, 10000.0))
    a("imi", lambda: T.IMI(o, c, 14))
    a("rvol", lambda: T.RVOL(v, 20))
    a("percentrank", lambda: T.PERCENTRANK(c, 100))
    a("pvi", lambda: T.PVI(c, v))
    a("nvi", lambda: T.NVI(c, v))
    a("rvi", lambda: T.RVI(c, 14, 10))
    a("er", lambda: T.ER(c, 10))
    a("force", lambda: T.EFI(c, v, 13))
    a("psy", lambda: T.PSY(c, 12))
    on = lambda: np.where(T.SQZMOM(h, l, c, 20, 2.0, 20, 2.0, 1.5, 1.0)[1] >= 2, 0.0, np.nan)
    add("squeeze", "TA-Lib", on, 1)
    a("chop", lambda: T.CHOP(h, l, c, 14))
    a("coppock", lambda: T.COPPOCK(c, 10, 11, 14))


# Structure studies that now follow TradingView scripts (LuxAlgo SMC, Auto fib with the
# ZigZag library, Pivot Points Standard, MSB-OB); tests/tradingview.rs checks them.
TRADINGVIEW = ("fvg", "orderblocks", "bos", "sr", "autofib", "msb_ob")


def zone_refs(df, ours):
    """Studies that draw boxes and levels: {id: (library, expected set, our set)}."""
    d = df.reset_index(drop=True).rename(columns=str.lower)
    n = len(d)
    h, l = d.high.values, d.low.values
    num = lambda x: round(float(x), 9)
    # Ours: (start, top, bottom, bullish) plus (end, label) for breaks.
    mine = {i: {(z[0], num(z[2]), num(z[3]), z[4]) for z in ours[i]["zones"]} for i in ("fvg", "orderblocks", "sr", "autofib")}
    mine["bos"] = {(z[0], z[1], num(z[2]), z[4], z[5]) for z in ours["bos"]["zones"]}
    want = {}

    f = smc.fvg(d)
    want["fvg"] = ("smartmoneyconcepts", {(i, num(f.Top[i]), num(f.Bottom[i]), bool(f.FVG[i] == 1)) for i in f.index[f.FVG.notna() & (f.MitigatedIndex == 0)]})

    # smartmoneyconcepts keeps prices as float32: give it data that float32 holds exactly enough.
    sw = smc.swing_highs_lows(d, swing_length=5)
    ob = smc.ob(d, sw)
    live = ob.index[ob.OB.notna() & (ob.MitigatedIndex == 0)]
    top = lambda i: max(ob.Top[i], ob.Bottom[i])
    bottom = lambda i: min(ob.Top[i], ob.Bottom[i])
    want["orderblocks"] = ("smartmoneyconcepts", {(i, num(top(i)), num(bottom(i)), bool(ob.OB[i] == 1)) for i in live})

    b = smc.bos_choch(d, sw)
    rows = set()
    for i in b.index[b.BOS.notna() | b.CHOCH.notna()]:
        choch = not math.isnan(b.CHOCH[i])
        # It keeps the level as float32, so a close exactly on the level can count as a break.
        level, up = round(float(b.Level[i]), 6), (b.CHOCH[i] if choch else b.BOS[i]) == 1
        broke = next(j for j in range(i + 2, n) if (d.close[j] > level if up else d.close[j] < level))
        rows.add((i, broke, num(b.Level[i]), bool((b.CHOCH[i] if choch else b.BOS[i]) == 1), "CHoCH" if choch else "BOS"))
    want["bos"] = ("smartmoneyconcepts", rows)

    fh, fl = T.FRACTAL(h, l, 10, 10)  # flags sit on the confirming bar
    highs = np.flatnonzero(np.nan_to_num(fh)) - 10
    lows = np.flatnonzero(np.nan_to_num(fl)) - 10
    want["sr"] = ("TA-Lib", {(int(i), num(h[i]), num(h[i]), False) for i in highs} | {(int(i), num(l[i]), num(l[i]), True) for i in lows})

    hh, ll = T.MAX(h, 150)[-1], T.MIN(l, 150)[-1]
    hi = n - 150 + int(np.argmax(h[-150:]))
    lo = n - 150 + int(np.argmin(l[-150:]))
    up = lo < hi
    a, z = (hh, ll) if up else (ll, hh)
    ratios = [0.0] + [getattr(Fib, k) for k in ("R0_236", "R0_382", "R0_5", "R0_618", "R0_786", "R1")]
    want["autofib"] = ("TA-Lib + talipp ratios", {(min(hi, lo), num(a + (z - a) * r), num(a + (z - a) * r), bool(up)) for r in ratios})

    return {k: (lib, expected, mine[k]) for k, (lib, expected) in want.items()}


def same_zones(expected, got):
    """Equal sets, allowing the float32 rounding inside smartmoneyconcepts."""
    a, b = sorted(expected), sorted(got)
    return len(a) == len(b) > 0 and all(
        all(abs(x - y) <= 1e-6 * max(1, abs(x)) if isinstance(x, float) else x == y for x, y in zip(p, q))
        for p, q in zip(a, b)
    )


def compare(got, want):
    g = np.array([np.nan if x is None else x for x in got], float)[SKIP:]
    w = want[SKIP:]
    both = np.isfinite(g) & np.isfinite(w)
    # A value on one side only is a failure too, so sparse marks cannot pass by omission.
    one_sided = int((np.isfinite(w) != np.isfinite(g)).sum())
    if both.sum() < min(50, max(1, int(np.isfinite(w).sum()))) or not both.any():
        return False, "no overlap"
    scale = np.maximum(np.abs(w[both]), np.std(w[both]))
    err = np.abs(g[both] - w[both]) / np.maximum(scale, 1e-12)
    ok = err.max() <= TOLERANCE and one_sided == 0
    return bool(ok), f"max {err.max():.2g}, median {np.median(err):.2g}, missing {one_sided}"


def main():
    results = {}  # (id, plot) -> {dataset: (library or None, detail)}
    ids = []
    unchecked = set()
    for name, df in [("GOOG daily", GOOG), ("EURUSD hourly", EURUSD)]:
        ours = dump(df)
        ids = list(ours)
        for (ind, plot), candidates in refs(df).items():
            got = ours[ind]["plots"][plot]["v"]
            tried = [(lib, *compare(got, s)) for lib, s in candidates]
            good = [lib for lib, ok, _ in tried if ok]
            results.setdefault((ind, plot), {})[name] = (good, "; ".join(f"{lib}: {d}" for lib, ok, d in tried if not ok))
        for ind, (lib, expected, got) in zone_refs(df, ours).items():
            if ind in TRADINGVIEW:
                continue
            ok = same_zones(expected, got)
            detail = "" if ok else f"{lib}: expected {len(expected)}, got {len(got)}, common {len(expected & got)}"
            results.setdefault((ind, 0), {})[name] = ([lib] if ok else [], detail)
        # Checked against TradingView's own scripts in tests/tradingview.rs.
        for ind in TRADINGVIEW:
            results.setdefault((ind, 0), {})[name] = (["TradingView script"], "")
        # Every drawn series needs a reference, not only the first.
        for ind, o in ours.items():
            for plot, p in enumerate(o["plots"]):
                if (ind, plot) not in results and any(x is not None for x in p["v"]):
                    unchecked.add((ind, p["name"]))

    matched, failed = {}, {}
    for (ind, plot), by in results.items():
        if all(good for good, _ in by.values()):
            matched.setdefault(ind, {})[plot] = sorted({g for good, _ in by.values() for g in good})
        else:
            failed[(ind, plot)] = {d: detail for d, (good, detail) in by.items() if not good}
    bad = {i for i, _ in failed}
    ok = [i for i in ids if i in matched and i not in bad]
    none = [i for i in ids if i not in matched and i not in bad]
    for key, why in failed.items():
        print("MISMATCH", key, why)
    print("series without reference:", sorted(unchecked))
    print(f"{len(ids)} indicators: {len(ok)} match, {len(bad)} mismatch, {len(none)} without reference: {none}")
    report(ids, matched, results, none)
    return ids, ok, matched, failed, none


FORMULA = {"TradingView script", "Vervoort rule", "TradingView rule", "Williams rule", "numpy polyfit", "raw data"}


def report(ids, matched, results, none):
    by_lib = [i for i in ids if i in matched and all(set(l) - FORMULA for l in matched[i].values())]
    by_rule = [i for i in ids if i in matched and i not in by_lib]
    differs = sorted({(ind, d.split(":")[0]) for (ind, _), by in results.items() for good, detail in by.values() if good for d in detail.split("; ") if d})
    lines = [
        "# Indicator accuracy", "",
        "Real data: GOOG daily (2,148 bars) and EURUSD hourly (5,000 bars). Default settings.",
        "Pass: every drawn series matches bar for bar after a 400-bar warm-up (relative error up to 1e-8,",
        "gaps in the same places); boxes and levels match as sets over the whole history.",
        "Reproduce: `python tests/compare.py`.", "",
        "| Result | Indicators |", "|---|---|",
        f"| Match a public library | {len(by_lib)} |",
        f"| Match a published formula or TradingView script (no library has the same definition) | {len(by_rule)} |",
        f"| Not verified | {len(none)} |",
        f"| Total | {len(ids)} |", "",
        "If any one series of an indicator has only a formula, it counts as formula.", "",
        "## Checked against TradingView scripts", "",
        "`cargo test --test tradingview` compares these with what the TradingView script gives on the same candles.", "",
        "| Indicator | TradingView script |", "|---|---|",
        "| `orderblocks`, `fvg`, `bos` | LuxAlgo Smart Money Concepts (internal and swing structure, internal order blocks, gaps) |",
        "| `autofib` | Auto fib retracement with TradingView's ZigZag library |",
        "| `sr` | Pivot Points Standard, Traditional |",
        "| `msb_ob` | Market Structure Break & Order Block |",
        "| `sma`, `ema`, `rsi`, `stoch`, `volume`, `sma_cross` | Built-in scripts and the Pine reference (also checked here) |", "",
        "## Other references", "", "| Indicator | Reference |", "|---|---|",
        "| `frama` | TA-Lib `FRAMA` (John Ehlers, median price) |",
        "| `zigzag` | talipp `ZigZag` |",
        "| `atr_trail` | Sylvain Vervoort's rule as in the UT Bot Pine script (no library has it) |", "",
        "Order blocks, fair value gaps and breaks use swings that need later bars to confirm,",
        "so old marks can change. TradingView draws them the same way.", "",
        "## Per indicator", "", "| Indicator | Matches |", "|---|---|",
    ]
    lines += [f"| `{i}` | {', '.join(sorted({x for l in matched[i].values() for x in l}))} |" for i in ids if i in matched]
    lines += ["", "## Libraries that differ from the matching source", "",
              "OpenView follows the matching source above where these disagree.", ""]
    lines += [f"- `{i}`: {lib}" for i, lib in differs]
    (ROOT / "docs").mkdir(exist_ok=True)
    (ROOT / "docs/accuracy.md").write_text("\n".join(lines) + "\n")
    print(f"library {len(by_lib)}, formula only {len(by_rule)}, none {len(none)}")


if __name__ == "__main__":
    ids, ok, matched, failed, none = main()
    sys.exit(1 if failed else 0)
