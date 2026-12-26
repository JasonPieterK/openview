# Teaching a model to skip weak signals

Made by `tests/learn.py`. No orders were sent. The app's rules are not changed.

- Learned from 16205 trades before 2023. Tried 9 models and skip levels.
- Chosen: boosted trees, skipping about 75%. Walk forward 2018-2022: +0.089R per trade against -0.025R for all signals.
- R is the amount risked. Costs counted; swap and slippage not.

Result: the model helps a little on all three unseen sets, but on new markets the kept
signals still only break even or lose, and on the 1 and 4 hour charts the gain is mostly
within chance. The app keeps its rules.

| Unseen data | Chart | Signals | Kept | Avg R all | Avg R kept | Win all | Win kept | Gain, 95% range |
|---|---|---|---|---|---|---|---|---|
| Same 4 markets, 2023-2026 | all | 6964 | 1769 | -0.017 | +0.071 | 34% | 38% | +0.032 to +0.143 |
| Same 4 markets, 2023-2026 | 15m | 5049 | 455 | -0.042 | -0.032 | 33% | 36% | -0.088 to +0.101 |
| Same 4 markets, 2023-2026 | 1h | 1516 | 992 | +0.023 | +0.077 | 35% | 37% | +0.005 to +0.098 |
| Same 4 markets, 2023-2026 | 4h | 399 | 322 | +0.147 | +0.199 | 40% | 42% | -0.005 to +0.107 |
| 4 new markets, 2012-2022 | all | 17199 | 3740 | -0.036 | +0.025 | 35% | 37% | +0.028 to +0.092 |
| 4 new markets, 2012-2022 | 15m | 13106 | 1181 | -0.050 | +0.043 | 34% | 38% | +0.029 to +0.159 |
| 4 new markets, 2012-2022 | 1h | 3235 | 1929 | +0.027 | +0.036 | 37% | 37% | -0.027 to +0.043 |
| 4 new markets, 2012-2022 | 4h | 858 | 630 | -0.056 | -0.041 | 35% | 36% | -0.030 to +0.059 |
| 4 new markets, 2023-2026 | all | 7762 | 1636 | -0.071 | -0.005 | 33% | 39% | +0.020 to +0.115 |
| 4 new markets, 2023-2026 | 15m | 5975 | 515 | -0.088 | -0.019 | 32% | 41% | -0.016 to +0.157 |
| 4 new markets, 2023-2026 | 1h | 1416 | 847 | -0.021 | -0.002 | 36% | 37% | -0.035 to +0.068 |
| 4 new markets, 2023-2026 | 4h | 371 | 274 | +0.016 | +0.015 | 40% | 41% | -0.070 to +0.059 |
