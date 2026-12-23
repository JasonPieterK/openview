"""Writes tests/reference.json from TA-Lib (independent C implementation).
Run: pip install TA-Lib numpy && python tests/reference.py"""
import json, math, random, pathlib
import numpy as np, talib as t

random.seed(7)
o, h, l, c, v = [], [], [], [], []
px = 100.0
for i in range(900):
    op = px
    px = max(20.0, op + random.uniform(-1, 1) + 0.25 * math.sin(i / 37))
    o.append(op); c.append(px)
    h.append(max(op, px) + random.random()); l.append(min(op, px) - random.random())
    v.append(100 + 900 * random.random())
o, h, l, c, v = (np.array(x) for x in (o, h, l, c, v))

r = {}  # "indicator_id/plot_index[:params]" -> series
def add(key, s): r[key] = [None if not math.isfinite(x) else float(x) for x in s[-200:]]
add("sma/0", t.SMA(c, 20)); add("ema/0", t.EMA(c, 20)); add("wma/0", t.WMA(c, 20))
add("dema/0", t.DEMA(c, 20)); add("tema/0", t.TEMA(c, 20)); add("trima/0", t.TRIMA(c, 20))
add("kama/0", t.KAMA(c, 10)); add("t3/0", t.T3(c, 5, 0.7))
add("midpoint/0", t.MIDPOINT(c, 14)); add("midprice/0", t.MIDPRICE(h, l, 14))
add("median/0", t.MEDPRICE(h, l)); add("typical/0", t.TYPPRICE(h, l, c))
add("avgprice/0", t.AVGPRICE(o, h, l, c)); add("wclose/0", t.WCLPRICE(h, l, c))
add("sar/0", t.SAR(h, l, 0.02, 0.2))
add("adx/0", t.ADX(h, l, c, 14)); add("adx/1", t.PLUS_DI(h, l, c, 14)); add("adx/2", t.MINUS_DI(h, l, c, 14))
add("adxr/0", t.ADXR(h, l, c, 14)); add("dx/0", t.DX(h, l, c, 14))
dn, up = t.AROON(h, l, 14); add("aroon/0", up); add("aroon/1", dn); add("aroonosc/0", t.AROONOSC(h, l, 14))
add("linreg_slope/0", t.LINEARREG_SLOPE(c, 14)); add("linreg_angle/0", t.LINEARREG_ANGLE(c, 14))
add("linreg_intercept/0", t.LINEARREG_INTERCEPT(c, 14)); add("lsma/0", t.LINEARREG(c, 25)); add("tsf/0", t.TSF(c, 14))
add("trix/0", t.TRIX(c, 18))
add("rsi/0", t.RSI(c, 14))
k, d = t.STOCH(h, l, c, 14, 3, 0, 3, 0); add("stoch/0", k); add("stoch/1", d)
k, d = t.STOCHF(h, l, c, 14, 3, 0); add("stochf/0", k); add("stochf/1", d)
k, d = t.STOCHRSI(c, 14, 14, 3, 0); add("stochrsi/0", d)
m, s, hh = t.MACD(c, 12, 26, 9); add("macd/0", hh); add("macd/1", m); add("macd/2", s)
add("apo/0", t.APO(c, 12, 26, 1)); add("ppo/0", t.PPO(c, 12, 26, 1))
add("cci/0", t.CCI(h, l, c, 20)); add("willr/0", t.WILLR(h, l, c, 14))
add("mom/0", t.MOM(c, 10)); add("roc/0", t.ROC(c, 9)); add("uo/0", t.ULTOSC(h, l, c, 7, 14, 28))
add("bop/0", t.BOP(o, h, l, c))
u, mid, lo = t.BBANDS(c, 20, 2, 2, 0); add("bb/0", u); add("bb/1", mid); add("bb/2", lo)
add("atr/0", t.ATR(h, l, c, 14)); add("natr/0", t.NATR(h, l, c, 14)); add("trange/0", t.TRANGE(h, l, c))
add("stdev/0", t.STDDEV(c, 20, 1)); add("variance/0", t.VAR(c, 20, 1))
add("correl/0", t.CORREL(c, v, 20))
add("ad/0", t.AD(h, l, c, v)); add("adosc/0", t.ADOSC(h, l, c, v, 3, 10)); add("mfi/0", t.MFI(h, l, c, v, 14))
obv = t.OBV(c, v); add("obv/0", obv - obv[0])

bars = [[60 * i, float(o[i]), float(h[i]), float(l[i]), float(c[i]), float(v[i])] for i in range(len(c))]
pathlib.Path(__file__).with_name("reference.json").write_text(json.dumps({"bars": bars, "series": r}))
print(len(r), "series")
