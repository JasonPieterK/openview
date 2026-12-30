# Indicator accuracy

Real data: GOOG daily (2,148 bars) and EURUSD hourly (5,000 bars). Default settings.
Pass: every drawn series matches bar for bar after a 400-bar warm-up (relative error up to 1e-8,
gaps in the same places); boxes and levels match as sets over the whole history.
Reproduce: `python tests/compare.py`.

| Result | Indicators |
|---|---|
| Match a public library | 154 |
| Match a published formula or TradingView script (no library has the same definition) | 30 |
| Not verified (`autofib_ext`) | 1 |
| Total | 185 |

If any one series of an indicator has only a formula, it counts as formula.

## Checked against TradingView scripts

`cargo test --test tradingview` compares these with what the TradingView script gives on the same candles.

| Indicator | TradingView script |
|---|---|
| `smc` | LuxAlgo Smart Money Concepts (internal and swing structure, internal order blocks, gaps) |
| `autofib` | Auto fib retracement with TradingView's ZigZag library |
| `sr` | Pivot Points Standard, Traditional |
| `msb_ob` | Market Structure Break & Order Block |
| `sma`, `ema`, `rsi`, `stoch`, `volume`, `sma_cross` | Built-in scripts and the Pine reference (also checked here) |

## Other references

| Indicator | Reference |
|---|---|
| `frama` | TA-Lib `FRAMA` (John Ehlers, median price) |
| `zigzag` | talipp `ZigZag` |
| `atr_trail` | Sylvain Vervoort's rule as in the UT Bot Pine script (no library has it) |

Order blocks, fair value gaps and breaks use swings that need later bars to confirm,
so old marks can change. TradingView draws them the same way.

## Per indicator

| Indicator | Matches |
|---|---|
| `ac` | finta |
| `accbands` | pandas-ta |
| `ad` | TA-Lib |
| `adosc` | TA-Lib |
| `adr` | TA-Lib |
| `adx` | TA-Lib |
| `adxr` | TA-Lib |
| `alligator` | pandas-ta |
| `alma` | TA-Lib, TradingView rule |
| `ao` | ta |
| `aobv` | pandas-ta |
| `apo` | TA-Lib |
| `aroon` | TA-Lib |
| `aroonosc` | TA-Lib |
| `atr` | TA-Lib |
| `atr_trail` | Vervoort rule |
| `autofib` | TradingView script |
| `avgprice` | TA-Lib |
| `avwap` | pandas-ta |
| `bb` | TA-Lib |
| `bbpct` | ta |
| `bbw` | ta |
| `bias` | pandas-ta |
| `bop` | TA-Lib |
| `brar` | pandas-ta |
| `cci` | TA-Lib |
| `cfo` | pandas-ta |
| `cg` | pandas-ta |
| `chaikin_vol` | finta, tulipy |
| `chandelier` | TA-Lib, TradingView rule |
| `chop` | TA-Lib, pandas-ta |
| `cmf` | ta |
| `cmo` | TA-Lib, TradingView rule, pandas-ta |
| `connors` | TA-Lib, TradingView rule |
| `coppock` | TA-Lib, pandas-ta |
| `correl` | TA-Lib |
| `cti` | pandas-ta |
| `delta` | TradingView rule |
| `dema` | TA-Lib, pandas-ta |
| `demarker` | TradingView rule |
| `donchian` | TA-Lib, ta |
| `dpo` | TradingView rule |
| `drawdown` | pandas-ta |
| `dx` | TA-Lib |
| `elder_ray` | TA-Lib, TradingView rule, finta |
| `ema` | TA-Lib, pandas-ta |
| `ema9` | TA-Lib, pandas-ta |
| `ema21` | TA-Lib, pandas-ta |
| `ema34` | TA-Lib, pandas-ta |
| `ema90` | TA-Lib, pandas-ta |
| `ema_cross` | TA-Lib |
| `entropy` | pandas-ta |
| `envelope` | TA-Lib |
| `eom` | TA-Lib, TradingView rule |
| `er` | TA-Lib, pandas-ta |
| `fisher` | TA-Lib, pandas-ta |
| `force` | TA-Lib, ta |
| `fractals` | TA-Lib, Williams rule |
| `frama` | TA-Lib |
| `fwma` | pandas-ta |
| `gator` | pandas-ta |
| `gmma` | TA-Lib |
| `hma` | pandas-ta, tulipy |
| `ht_dcperiod` | TA-Lib |
| `ht_dcphase` | TA-Lib |
| `ht_phasor` | TA-Lib |
| `ht_sine` | TA-Lib |
| `ht_trendline` | TA-Lib |
| `ht_trendmode` | TA-Lib |
| `hv` | TradingView rule |
| `ichimoku` | TradingView rule, ta |
| `imi` | TA-Lib, TradingView rule |
| `inertia` | pandas-ta |
| `jma` | pandas-ta |
| `kama` | TA-Lib, ta |
| `kdj` | pandas-ta |
| `keltner` | TradingView rule |
| `klinger` | TradingView rule |
| `kroll` | TA-Lib, pandas-ta |
| `kst` | ta |
| `kurtosis` | pandas-ta |
| `linreg_angle` | TA-Lib |
| `linreg_channel` | numpy polyfit |
| `linreg_intercept` | TA-Lib |
| `linreg_slope` | TA-Lib |
| `log_return` | pandas-ta |
| `lsma` | TA-Lib |
| `ma_ribbon` | TA-Lib |
| `macd` | TA-Lib |
| `mad` | pandas-ta |
| `mama` | TA-Lib |
| `mass` | pandas-ta, tulipy |
| `mcginley` | TA-Lib, TradingView rule |
| `median` | TA-Lib |
| `mfi` | TA-Lib, ta |
| `midpoint` | TA-Lib |
| `midprice` | TA-Lib |
| `mom` | TA-Lib |
| `msb_ob` | TradingView script |
| `natr` | TA-Lib |
| `net_volume` | TradingView rule |
| `nvi` | TA-Lib, TradingView rule, ta |
| `obv` | TA-Lib |
| `smc` | TradingView script |
| `pct_return` | pandas-ta |
| `pdist` | pandas-ta |
| `percentrank` | TradingView rule |
| `pgo` | pandas-ta |
| `pivots` | TradingView rule |
| `pivots_cam` | TradingView rule |
| `pivots_dm` | TradingView rule |
| `pivots_fib` | TradingView rule |
| `pivots_woodie` | TradingView rule |
| `ppo` | TA-Lib |
| `price_channel` | ta |
| `psy` | TA-Lib, pandas-ta |
| `pvi` | TA-Lib, TradingView rule |
| `pvo` | ta |
| `pvol` | pandas-ta |
| `pvr` | pandas-ta |
| `pvt` | pandas-ta, ta |
| `pwma` | pandas-ta |
| `qqe` | pandas-ta |
| `qstick` | pandas-ta |
| `quantile` | pandas-ta |
| `rma` | finta, pandas-ta |
| `roc` | TA-Lib |
| `rolling_median` | pandas-ta |
| `rsi` | TA-Lib |
| `rsx` | pandas-ta |
| `rvgi` | pandas-ta |
| `rvi` | TradingView rule |
| `rvol` | TradingView rule |
| `sar` | TA-Lib |
| `se_bands` | numpy polyfit |
| `sinwma` | pandas-ta |
| `skew` | pandas-ta |
| `sma` | TA-Lib, pandas-ta |
| `sma_cross` | TA-Lib |
| `smi` | ta |
| `squeeze` | TA-Lib, pandas-ta |
| `sr` | TradingView script |
| `ssf` | pandas-ta |
| `starc` | TradingView rule |
| `stc` | pandas-ta, ta |
| `stdev` | TA-Lib |
| `stoch` | TA-Lib |
| `stochf` | TA-Lib |
| `stochrsi` | TA-Lib, pandas-ta |
| `supertrend` | pandas-ta |
| `swings` | TA-Lib, scipy |
| `swma` | pandas-ta |
| `t3` | TA-Lib |
| `tema` | TA-Lib, pandas-ta |
| `thermo` | pandas-ta |
| `trange` | TA-Lib |
| `trima` | TA-Lib, pandas-ta |
| `trix` | TA-Lib |
| `tsf` | TA-Lib |
| `tsi` | TA-Lib, TradingView rule, ta |
| `ttm_trend` | pandas-ta |
| `typical` | TA-Lib |
| `ulcer` | pandas-ta, ta |
| `uo` | TA-Lib |
| `variance` | TA-Lib |
| `vhf` | pandas-ta, tulipy |
| `vidya` | pandas-ta |
| `vixfix` | TradingView rule |
| `volume` | TA-Lib, raw data |
| `vortex` | TA-Lib, ta |
| `vosc` | tulipy |
| `vroc` | TA-Lib |
| `vwap` | pandas-ta |
| `vwap_bands` | TradingView rule, pandas-ta |
| `vwap_week` | pandas-ta |
| `vwma` | pandas-ta, tulipy |
| `wavetrend` | TA-Lib, finta |
| `wclose` | TA-Lib |
| `willr` | TA-Lib |
| `wma` | TA-Lib, pandas-ta |
| `woodies` | TA-Lib |
| `zigzag` | talipp |
| `zlema` | pandas-ta, tulipy |
| `zscore` | TradingView rule, pandas-ta |

## Libraries that differ from the matching source

OpenView follows the matching source above where these disagree.

- `alma`: pandas-ta
- `chandelier`: finta
- `dpo`: TA-Lib
- `dpo`: ta
- `eom`: ta
- `fisher`: TA-Lib
- `hv`: tulipy
- `keltner`: TA-Lib
- `klinger`: TA-Lib
- `klinger`: pandas-ta
- `kst`: ta
- `mfi`: TA-Lib
- `nvi`: finta
- `percentrank`: TA-Lib
- `rvi`: TA-Lib
- `rvi`: pandas-ta
- `rvol`: TA-Lib
- `stc`: ta
- `swings`: scipy
- `vixfix`: finta
