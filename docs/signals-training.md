# Trying to improve the buy and sell signals

Made by `tests/train.py`. No orders were sent. The app's rules are not changed.

- Variants tried: 144 on 15 minute and 1 hour charts, 72 on 4 hour and daily.
- Each was chosen on trades before 2023, then judged once on 2023 to 2026.
- Gold spread is 0.45 here. Swap and slippage are not counted.

## Result

No variant is clearly better. The app keeps its rules.

- 15 minutes: all 144 variants lost on average in 2023-2026.
- 1 hour: the chosen one is a little higher per trade (+0.043 against +0.020) on a third of the trades. That is within chance.
- 4 hours: higher per trade, but so few trades that the total is smaller.
- Daily: the chosen one failed on new data.

"Walk forward" picks a variant from earlier years only and trades it the next year, 2018 to 2022.
Bitcoin 2023-2026 had been looked at before, with the current rules only.

## Against random entries, 2023 to 2026

| Chart | Rules | Random avg R | Beats this share of random runs |
|---|---|---|---|
| 15m | now | -0.079 | 96% |
| 15m | chosen | -0.035 | 72% |
| 1h | now | -0.021 | 92% |
| 1h | chosen | -0.008 | 86% |
| 4h | now | +0.037 | 98% |
| 4h | chosen | +0.016 | 98% |
| 1d | now | +0.146 | 90% |
| 1d | chosen | +0.162 | 2% |

## Average result per trade, in multiples of the risk (R)

| Chart | Chosen variant | Before 2023: now | chosen | 2023-2026: now | chosen | Walk forward: now | chosen | Variants above zero in 2023-2026 |
|---|---|---|---|---|---|---|---|---|
| 15m | stop 5 ATR, trend higher, ADX off, hours 07-17, leave by trailing | -0.058 | +0.058 | -0.051 | -0.019 | -0.051 | +0.018 | 0 of 144 |
| 1h | stop 5 ATR, trend ema200, ADX off, hours 07-17, leave by trailing | +0.047 | +0.210 | +0.020 | +0.043 | +0.020 | +0.103 | 63 of 144 |
| 4h | stop 4 ATR, trend higher, ADX on, hours all, leave by trailing | +0.195 | +0.367 | +0.143 | +0.245 | +0.174 | +0.194 | 70 of 72 |
| 1d | stop 4 ATR, trend ema200, ADX on, hours all, leave by trailing | +0.324 | +0.486 | +0.333 | -0.143 | +0.063 | +0.043 | 59 of 72 |

## 2023 to 2026, symbol by symbol, 1% of the account risked per trade

| Symbol | Chart | Rules | Trades | Win | Avg R | Net | Profit factor | Max drop |
|---|---|---|---|---|---|---|---|---|
| XAUUSD | 15m | now | 1399 | 34% | +0.034 | +41% | 1.08 | 40% |
| XAUUSD | 15m | chosen | 329 | 40% | +0.053 | +17% | 1.13 | 14% |
| EURUSD | 15m | now | 1509 | 33% | -0.066 | -67% | 0.85 | 68% |
| EURUSD | 15m | chosen | 434 | 38% | +0.007 | +1% | 1.02 | 18% |
| GBPUSD | 15m | now | 1551 | 33% | -0.059 | -64% | 0.87 | 65% |
| GBPUSD | 15m | chosen | 384 | 38% | +0.018 | +5% | 1.05 | 14% |
| BTCUSD | 15m | now | 590 | 31% | -0.112 | -51% | 0.78 | 57% |
| BTCUSD | 15m | chosen | 314 | 29% | -0.154 | -40% | 0.71 | 46% |
| XAUUSD | 1h | now | 337 | 37% | +0.073 | +24% | 1.17 | 13% |
| XAUUSD | 1h | chosen | 110 | 45% | +0.209 | +24% | 1.56 | 9% |
| EURUSD | 1h | now | 355 | 36% | -0.080 | -26% | 0.82 | 29% |
| EURUSD | 1h | chosen | 133 | 40% | +0.097 | +13% | 1.30 | 6% |
| GBPUSD | 1h | now | 375 | 34% | -0.000 | -3% | 1.00 | 15% |
| GBPUSD | 1h | chosen | 132 | 37% | -0.029 | -4% | 0.93 | 12% |
| BTCUSD | 1h | now | 449 | 35% | +0.088 | +39% | 1.19 | 24% |
| BTCUSD | 1h | chosen | 134 | 29% | -0.104 | -14% | 0.79 | 18% |
| XAUUSD | 4h | now | 84 | 48% | +0.254 | +23% | 1.83 | 6% |
| XAUUSD | 4h | chosen | 25 | 28% | +0.319 | +8% | 1.82 | 3% |
| EURUSD | 4h | now | 94 | 41% | +0.010 | +1% | 1.03 | 9% |
| EURUSD | 4h | chosen | 25 | 32% | -0.084 | -2% | 0.82 | 7% |
| GBPUSD | 4h | now | 103 | 33% | -0.003 | -1% | 0.99 | 10% |
| GBPUSD | 4h | chosen | 27 | 48% | +0.161 | +4% | 1.41 | 3% |
| BTCUSD | 4h | now | 118 | 38% | +0.312 | +41% | 1.74 | 7% |
| BTCUSD | 4h | chosen | 42 | 40% | +0.583 | +26% | 2.78 | 3% |
| XAUUSD | 1d | now | 17 | 59% | +0.965 | +17% | 4.22 | 2% |
| XAUUSD | 1d | chosen | 7 | 43% | +0.017 | +0% | 1.07 | 2% |
| EURUSD | 1d | now | 19 | 42% | -0.051 | -1% | 0.84 | 4% |
| EURUSD | 1d | chosen | 8 | 25% | -0.389 | -3% | 0.20 | 3% |
| GBPUSD | 1d | now | 18 | 33% | -0.185 | -3% | 0.49 | 4% |
| GBPUSD | 1d | chosen | 8 | 38% | -0.195 | -2% | 0.50 | 2% |
| BTCUSD | 1d | now | 17 | 47% | +0.602 | +10% | 2.64 | 5% |
| BTCUSD | 1d | chosen | 9 | 33% | -0.006 | -0% | 0.99 | 3% |

Data: 2012-2022 from ejtraderLabs/historical-data; 2023-2026 gold from Touhid-HZ/xauusd-tick-data,
euro and pound from tradesensedev/dukascopy-data (all Dukascopy or MetaTrader). Bitcoin from
ff137/bitstamp-btcusd-minute-data.
