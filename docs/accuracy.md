# Indicator accuracy

Real data: GOOG daily (2,148 bars) and EURUSD hourly (5,000 bars). Default settings.
Pass: every bar after a 400-bar warm-up within 0.0001% of the reference, on both sets.
Reproduce: `python tests/compare.py`.

| Result | Indicators |
|---|---|
| Match a public library | 103 |
| Match a published formula only (no library has the same definition) | 31 |
| No public reference, unit tests only | 8 |
| Total | 142 |

Where only some plots have a library (for example a signal line), the indicator counts as formula only.
Libraries: TA-Lib, pandas-ta-classic, ta, finta, tulipy, scipy.

## Per indicator

| Indicator | Matches |
|---|---|
| `ac` | finta |
| `ad` | TA-Lib |
| `adosc` | TA-Lib |
| `adr` | TA-Lib |
| `adx` | TA-Lib |
| `adxr` | TA-Lib |
| `alligator` | pandas-ta |
| `alma` | TradingView rule |
| `ao` | ta |
| `apo` | TA-Lib |
| `aroon` | TA-Lib |
| `aroonosc` | TA-Lib |
| `atr` | TA-Lib |
| `avgprice` | TA-Lib |
| `bb` | TA-Lib |
| `bbpct` | ta |
| `bbw` | ta |
| `bias` | pandas-ta |
| `bop` | TA-Lib |
| `cci` | TA-Lib |
| `chaikin_vol` | finta, tulipy |
| `chandelier` | TradingView rule |
| `chop` | pandas-ta |
| `cmf` | ta |
| `cmo` | TradingView rule, pandas-ta |
| `connors` | TradingView rule |
| `coppock` | pandas-ta |
| `correl` | TA-Lib |
| `delta` | TradingView rule |
| `dema` | TA-Lib, pandas-ta |
| `demarker` | TradingView rule |
| `donchian` | ta |
| `dpo` | TradingView rule |
| `dx` | TA-Lib |
| `elder_ray` | TradingView rule, finta |
| `ema` | TA-Lib, pandas-ta |
| `ema_cross` | TA-Lib |
| `envelope` | TA-Lib |
| `eom` | TradingView rule |
| `er` | pandas-ta |
| `fisher` | pandas-ta |
| `force` | ta |
| `fractals` | Williams rule |
| `gator` | pandas-ta |
| `gmma` | TA-Lib |
| `hma` | pandas-ta, tulipy |
| `hv` | TradingView rule |
| `ichimoku` | TradingView rule, ta |
| `imi` | TradingView rule |
| `kama` | TA-Lib, ta |
| `keltner` | TradingView rule |
| `klinger` | TradingView rule |
| `kroll` | pandas-ta |
| `kst` | ta |
| `linreg_angle` | TA-Lib |
| `linreg_channel` | numpy polyfit |
| `linreg_intercept` | TA-Lib |
| `linreg_slope` | TA-Lib |
| `lsma` | TA-Lib |
| `ma_ribbon` | TA-Lib |
| `macd` | TA-Lib |
| `mass` | pandas-ta, tulipy |
| `mcginley` | TradingView rule |
| `median` | TA-Lib |
| `mfi` | TA-Lib, ta |
| `midpoint` | TA-Lib |
| `midprice` | TA-Lib |
| `mom` | TA-Lib |
| `natr` | TA-Lib |
| `net_volume` | TradingView rule |
| `nvi` | TradingView rule, ta |
| `obv` | TA-Lib |
| `percentrank` | TradingView rule |
| `pivots` | TradingView rule |
| `pivots_cam` | TradingView rule |
| `pivots_dm` | TradingView rule |
| `pivots_fib` | TradingView rule |
| `pivots_woodie` | TradingView rule |
| `ppo` | TA-Lib |
| `price_channel` | ta |
| `psy` | pandas-ta |
| `pvi` | TradingView rule |
| `pvo` | ta |
| `pvt` | pandas-ta, ta |
| `qqe` | pandas-ta |
| `rma` | finta, pandas-ta |
| `roc` | TA-Lib |
| `rsi` | TA-Lib |
| `rvgi` | pandas-ta |
| `rvi` | TradingView rule |
| `rvol` | TradingView rule |
| `sar` | TA-Lib |
| `se_bands` | numpy polyfit |
| `sma` | TA-Lib, pandas-ta |
| `sma_cross` | TA-Lib |
| `smi` | ta |
| `squeeze` | pandas-ta |
| `starc` | TradingView rule |
| `stc` | pandas-ta, ta |
| `stdev` | TA-Lib |
| `stoch` | TA-Lib |
| `stochf` | TA-Lib |
| `stochrsi` | TA-Lib, pandas-ta |
| `supertrend` | pandas-ta |
| `swings` | scipy |
| `t3` | TA-Lib |
| `tema` | TA-Lib, pandas-ta |
| `trange` | TA-Lib |
| `trima` | TA-Lib, pandas-ta |
| `trix` | TA-Lib |
| `tsf` | TA-Lib |
| `tsi` | TradingView rule, ta |
| `typical` | TA-Lib |
| `ulcer` | pandas-ta, ta |
| `uo` | TA-Lib |
| `variance` | TA-Lib |
| `vhf` | pandas-ta, tulipy |
| `vidya` | pandas-ta |
| `vixfix` | TradingView rule |
| `volume` | TA-Lib, raw data |
| `vortex` | ta |
| `vosc` | tulipy |
| `vroc` | TA-Lib |
| `vwap` | pandas-ta |
| `vwap_bands` | pandas-ta |
| `vwap_week` | pandas-ta |
| `vwma` | pandas-ta, tulipy |
| `wavetrend` | finta |
| `wclose` | TA-Lib |
| `willr` | TA-Lib |
| `wma` | TA-Lib, pandas-ta |
| `woodies` | TA-Lib |
| `zlema` | pandas-ta, tulipy |
| `zscore` | TradingView rule, pandas-ta |

## No public reference

`atr_trail`, `autofib`, `bos`, `frama`, `fvg`, `orderblocks`, `sr`, `zigzag`

`frama`: finta uses closing prices; OpenView uses high and low (Ehlers). `orderblocks`, `fvg`, `bos`, `sr`, `zigzag`, `autofib`, `atr_trail`: no agreed definition.

## Libraries that differ from the TradingView definition

OpenView follows the matching source above where these disagree.

- `alma`: pandas-ta
- `chandelier`: finta
- `dpo`: ta
- `eom`: ta
- `hv`: tulipy
- `klinger`: pandas-ta
- `kst`: ta
- `mfi`: TA-Lib
- `nvi`: finta
- `rvi`: pandas-ta
- `vixfix`: finta
