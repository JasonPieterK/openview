# OpenView features

## More in the app

- Orders: market, limit and stop orders through MetaTrader 5, from the ticket beside the chart.
- Replay video (Windows): turn closed trades into a video, three styles, tall or wide. Made on the computer; nothing is uploaded.
- Second currency: balance and profit also show in any of 158 currencies.
- MetaTrader accounts: change between the accounts MetaTrader has logged in to.
- Child lock: a PIN for the whole app, or only for trading.

## Read the chart

| Tool | What it does |
| --- | --- |
| `get_chart` | Symbol, price, candles (default 40, max 1000), indicator values, zones, levels, alerts. Times are UTC |
| `set_chart` | `symbol`, `source` (binance or mt5), `timeframe` (1m 3m 5m 15m 30m 1H 2H 4H 6H 12H 1D 1W 1M), `type`, `layout` (1, 2, 4), `log`, `percent`, `bars`, `pane` |
| `indicators` | `action`: list, catalog, add, set, remove, clear. |
| `create_indicator` | Your own lines from formulas |
| `draw` | add, list, remove, clear. A point is [time, price]. `color` sets the colour of any drawing; Highlight colours the full width between two prices |
| `alerts` | add, list, remove price alerts |
| `settings` | Read with no patch, change with a patch |
| `replay` | start, step, play, pause, exit |
| `screenshot` | A picture of the window. Refused while the Account window is open |
| `candles` | Candles and swing points of any symbol and timeframe, screen unchanged |
| `symbols`, `watchlist` | Find a symbol, its lot sizes and spread; prices of the watch list |
| `news` | Economic calendar |
| `indicator_history`, `go_to` | Past indicator values; scroll to a time |
| `backtest` | Run a Pine `strategy()` on the chart's candles |
| `risk_size`, `trade_plan` | Lots for a set risk; draw entry, stop and target (sends no order) |
| `my_setup`, `undo` | Apply the daily setup. Undo your last change |

## Read the indicators

1. Call `indicators` with `{"action":"catalog","query":"rsi"}` to find an id.
2. Call `indicators` with `{"action":"add","id":"rsi","params":[14]}`.
3. Call `get_chart`. State the value with symbol, timeframe and time.
4. Say what the value is before what it may mean. Do not give buy or sell advice.

## All 185 indicators

| id | Name | Default settings | How to read |
| --- | --- | --- | --- |
| `sma` | Simple Moving Average | Length 9 | Plain average of price. Above a rising line: trend up. |
| `ema` | Exponential Moving Average | Length 9 | Average weighted to recent bars; turns sooner than SMA. |
| `ema9`, `ema21`, `ema34`, `ema90` | EMA 9, EMA 21, EMA 34, EMA 90 | Length 9, 21, 34, 90 | The same average at four lengths, each its own indicator. |
| `wma` | Weighted Moving Average | Length 20 | Linear weighted average; between SMA and EMA in speed. |
| `rma` | Smoothed Moving Average (RMA) | Length 14 | Slow smoothing, the one inside RSI and ATR. |
| `dema` | Double EMA | Length 20 | EMA with less lag; more false turns. |
| `tema` | Triple EMA | Length 20 | Even less lag than DEMA; noisy when flat. |
| `trima` | Triangular Moving Average | Length 20 | Double-smoothed average; very smooth, late. |
| `hma` | Hull Moving Average | Length 20 | Fast and smooth; watch the slope. |
| `vwma` | Volume Weighted Moving Average | Length 20 | Average weighted by volume; above SMA means heavier volume on higher prices. |
| `alma` | Arnaud Legoux Moving Average | Length 21, Offset 0.85, Sigma 6 | Smooth, low-lag average; offset and sigma set the trade-off. |
| `lsma` | Least Squares Moving Average | Length 25 | End of a fitted line; follows trends tightly. |
| `zlema` | Zero Lag EMA | Length 20 | EMA that corrects for lag; can overshoot. |
| `kama` | Kaufman Adaptive Moving Average | Length 10 | Moves fast in trends, flat in noise. |
| `t3` | Tillson T3 | Length 5, Factor 0.7 | Very smooth multi-EMA; factor controls overshoot. |
| `mcginley` | McGinley Dynamic | Length 14 | Self-adjusting average that hugs price. |
| `vidya` | Variable Index Dynamic Average | Length 14 | Speeds up when momentum is strong. |
| `frama` | Fractal Adaptive Moving Average | Length 16 | Speeds up when price moves in clean swings. |
| `ma_ribbon` | Moving Average Ribbon | Start 20, Step 20 | Several averages; fanned out: trend. Tangled: no trend. |
| `ema_cross` | EMA Cross | Fast 9, Slow 21 | Fast crossing above slow: turn up, below: turn down. |
| `sma_cross` | Moving average crossover | Short 9, Long 21 | TradingView's script: marks where the short SMA crosses the long one, also on a higher timeframe. 50/200 gives the golden and death cross. |
| `gmma` | Guppy Multiple Moving Average | none | Two groups of averages; groups apart and parallel: strong trend. |
| `alligator` | Williams Alligator | Jaw 13, Teeth 8, Lips 5 | Three shifted averages; intertwined: asleep, spread: trending. |
| `midpoint` | Midpoint | Length 14 | Middle of the highest and lowest close. |
| `midprice` | Midprice | Length 14 | Middle of the highest high and lowest low. |
| `median` | Median Price (HL2) | none | (high+low)/2 of each bar. |
| `typical` | Typical Price (HLC3) | none | (high+low+close)/3 of each bar. |
| `avgprice` | Average Price (OHLC4) | none | (open+high+low+close)/4 of each bar. |
| `wclose` | Weighted Close | none | Bar average with close counted twice. |
| `vwap` | VWAP (session) | none | Average traded price since the session start; above it: buyers paid up. |
| `vwap_week` | VWAP (weekly) | none | Same as VWAP, restarted weekly. |
| `vwap_bands` | VWAP Bands | Multiplier 2 | VWAP with deviation bands; far outside is stretched. |
| `supertrend` | Supertrend | ATR length 10, Factor 3 | Line flips side when the trend flips; use it as a trailing level. |
| `sar` | Parabolic SAR | Step 0.02, Max 0.2 | Dots below price: uptrend. Above: downtrend. Poor when flat. |
| `ichimoku` | Ichimoku Cloud | Conversion 9, Base 26, Span B 52 | Above the cloud: up. Inside: unclear. Below: down. |
| `adx` | ADX / Directional Movement | Length 14 | ADX above 25: trending. +DI and -DI give direction. |
| `adxr` | ADX Rating | Length 14 | Smoothed ADX; slower trend-strength reading. |
| `dx` | Directional Index | Length 14 | Raw directional strength, before ADX smoothing. |
| `aroon` | Aroon | Length 14 | How recent the high and low are; Aroon Up near 100: fresh highs. |
| `aroonosc` | Aroon Oscillator | Length 14 | Aroon up minus down; sign gives direction. |
| `vortex` | Vortex Indicator | Length 14 | VI+ above VI-: upward movement leads. |
| `chop` | Choppiness Index | Length 14 | Above 61.8: sideways. Below 38.2: trending. No direction. |
| `chandelier` | Chandelier Exit | Length 22, Multiplier 3 | Trailing stop levels set from ATR. |
| `kroll` | Chande Kroll Stop | ATR length 10, Multiplier 1, Stop length 9 | Two ATR stop lines; price past both suggests a trend. |
| `atr_trail` | ATR Trailing Stop | Length 14, Multiplier 3 | One ATR stop line; a close across it flips side. |
| `linreg_slope` | Linear Regression Slope | Length 14 | Slope of the fitted line; sign is direction. |
| `linreg_angle` | Linear Regression Angle | Length 14 | Same slope as an angle; depends on price scale. |
| `linreg_intercept` | Linear Regression Intercept | Length 14 | Start value of the fitted line. |
| `tsf` | Time Series Forecast | Length 14 | Fitted line pushed one bar ahead; not a forecast of fact. |
| `trix` | TRIX | Length 18 | Rate of change of a triple EMA; zero cross marks turns. |
| `mass` | Mass Index | Length 25 | Range expansion; a rise above 27 then fall below 26.5 warns of a reversal. |
| `vhf` | Vertical Horizontal Filter | Length 28 | High: trending. Low: sideways. |
| `rsi` | Relative Strength Index | Length 14 | Above 70 high, below 30 low; can stay there in strong trends. |
| `stoch` | Stochastic | %K 14, Smooth 1, %D 3 | Close within the recent range; above 80 high, below 20 low. |
| `stochf` | Stochastic Fast | %K 14, %D 3 | Unsmoothed Stochastic; faster and noisier. |
| `stochrsi` | Stochastic RSI | RSI length 14, Stoch length 14, K 3, D 3 | Stochastic of RSI; very sensitive. |
| `macd` | MACD | Fast 12, Slow 26, Signal 9 | Line over signal and above zero: momentum up. |
| `apo` | Absolute Price Oscillator | Fast 12, Slow 26 | Fast minus slow average, in price units. |
| `ppo` | Percentage Price Oscillator | Fast 12, Slow 26 | MACD in percent; comparable across symbols. |
| `cci` | Commodity Channel Index | Length 20 | Beyond +100 or -100: unusual move. |
| `woodies` | Woodies CCI | CCI 14, Turbo 6 | Two CCIs; turbo leads the slower one. |
| `willr` | Williams %R | Length 14 | 0 to -100; above -20 high, below -80 low. |
| `mom` | Momentum | Length 10 | Price change over N bars; sign and size. |
| `roc` | Rate of Change | Length 9 | Percent change over N bars. |
| `cmo` | Chande Momentum Oscillator | Length 9 | -100 to 100 momentum; beyond 50 is stretched. |
| `tsi` | True Strength Index | Long 25, Short 13, Signal 13 | Double-smoothed momentum; signal crosses and zero line. |
| `smi` | SMI Ergodic Oscillator | Long 20, Short 5, Signal 5 | TSI-style oscillator with signal line. |
| `uo` | Ultimate Oscillator | Fast 7, Middle 14, Slow 28 | Momentum over three lengths; above 70 high, below 30 low. |
| `ao` | Awesome Oscillator | Fast 5, Slow 34 | Short minus long midpoint average; zero cross and colour change. |
| `ac` | Accelerator Oscillator | none | Speed of change of the Awesome Oscillator. |
| `gator` | Gator Oscillator | none | Gap between the Alligator lines; wider: stronger trend. |
| `dpo` | Detrended Price Oscillator | Length 21 | Removes the trend to show cycles. |
| `kst` | Know Sure Thing | Signal 9 | Weighted long-term momentum with a signal line. |
| `coppock` | Coppock Curve | WMA 10, Long RoC 14, Short RoC 11 | Slow momentum; a turn up from below zero was built for monthly lows. |
| `fisher` | Fisher Transform | Length 9 | Sharpens extremes; turns are clearer, not surer. |
| `rvgi` | Relative Vigor Index | Length 10 | Closes against opens over the range; compare with its signal. |
| `connors` | Connors RSI | RSI 3, Streak 2, Rank 100 | Short-term stretch: above 90 high, below 10 low. |
| `stc` | Schaff Trend Cycle | Length 10, Fast 23, Slow 50 | 0 to 100 trend cycle; 25 and 75 are the usual lines. |
| `qqe` | QQE | RSI 14, Smoothing 5, Factor 4.236 | Smoothed RSI with volatility bands. |
| `wavetrend` | WaveTrend | Channel 10, Average 21 | Oscillator with two lines; crosses at extremes. |
| `squeeze` | Squeeze Momentum | Length 20 | Bands inside Keltner mean low volatility; histogram shows direction after release. |
| `elder_ray` | Elder Ray (Bull / Bear) | Length 13 | High minus EMA and low minus EMA: strength of each side. |
| `bop` | Balance of Power | none | Where the close sits against the open, per bar range. |
| `psy` | Psychological Line | Length 12 | Share of up bars; above 75 high, below 25 low. |
| `bias` | Bias (distance from SMA %) | Length 20 | Distance from the average in percent. |
| `imi` | Intraday Momentum Index | Length 14 | RSI-like, using open to close moves. |
| `demarker` | DeMarker | Length 14 | 0 to 1; above 0.7 high, below 0.3 low. |
| `bb` | Bollinger Bands | Length 20, StdDev 2 | Band width shows volatility; touching a band is not a signal by itself. |
| `bbpct` | Bollinger %B | Length 20, StdDev 2 | Position in the bands: 1 top, 0 bottom. |
| `bbw` | Bollinger Band Width | Length 20, StdDev 2 | Narrow width often precedes a larger move; no direction. |
| `keltner` | Keltner Channels | Length 20, Multiplier 2 | ATR channel; closes outside show strength. |
| `donchian` | Donchian Channels | Length 20 | Highest high and lowest low; breakouts. |
| `price_channel` | Price Channel (previous bars) | Length 20 | Donchian of previous bars only. |
| `envelope` | Moving Average Envelope | Length 20, Percent 2.5 | Fixed percent around an average. |
| `starc` | STARC Bands | Length 6, Multiplier 2 | ATR bands around a short average. |
| `linreg_channel` | Linear Regression Channel | Length 100, StdDev 2 | Fitted line with deviation bands; shows stretch from trend. |
| `se_bands` | Standard Error Bands | Length 21, Multiplier 2 | Narrow bands: price follows its fitted line closely. |
| `atr` | Average True Range | Length 14 | Typical bar size in price; use for stop distance, not direction. |
| `natr` | Normalized ATR | Length 14 | ATR in percent; compare symbols. |
| `trange` | True Range | none | Range of one bar including gaps. |
| `stdev` | Standard Deviation | Length 20 | Spread of closes; high is volatile. |
| `variance` | Variance | Length 20 | Standard deviation squared. |
| `hv` | Historical Volatility | Length 10 | Annualised volatility of returns. |
| `rvi` | Relative Volatility Index | Length 10, Smoothing 14 | RSI of volatility; above 50 volatility leans up. |
| `chaikin_vol` | Chaikin Volatility | Length 10 | Change in the high-low range. |
| `ulcer` | Ulcer Index | Length 14 | Depth and length of drawdowns; higher is more painful. |
| `adr` | Average Range | Length 14 | Average high minus low. |
| `vixfix` | Williams Vix Fix | Length 22 | Spikes show fear, often near lows. |
| `volume` | Volume | MA 20 | Bars with average; above average supports a move. |
| `rvol` | Relative Volume | Length 20 | Volume against its average; above 1 is busy. |
| `net_volume` | Net Volume | none | Volume signed by up or down bar. |
| `obv` | On Balance Volume | none | Running volume total; disagreement with price is a warning. |
| `ad` | Accumulation / Distribution | none | Volume weighted by where the bar closes. |
| `adosc` | Chaikin Oscillator | Fast 3, Slow 10 | Momentum of accumulation/distribution. |
| `cmf` | Chaikin Money Flow | Length 20 | Above 0 buying pressure, below 0 selling. |
| `mfi` | Money Flow Index | Length 14 | Volume RSI; above 80 high, below 20 low. |
| `pvt` | Price Volume Trend | none | Volume times percent change, summed. |
| `nvi` | Negative Volume Index | Signal 255 | Tracks moves on quieter days. |
| `pvi` | Positive Volume Index | Signal 255 | Tracks moves on busier days. |
| `pvo` | Percentage Volume Oscillator | Fast 12, Slow 26 | MACD of volume. |
| `force` | Elder Force Index | Length 13 | Price change times volume; sign shows which side pushed. |
| `eom` | Ease of Movement | Length 14 | High: price rises on little volume. |
| `klinger` | Klinger Oscillator | Fast 34, Slow 55, Signal 13 | Volume-force oscillator with signal line. |
| `vosc` | Volume Oscillator | Fast 5, Slow 10 | Short against long volume average. |
| `vroc` | Volume Rate of Change | Length 14 | Percent change of volume. |
| `delta` | Cumulative Volume Delta (estimate) | none | Estimated from candles, not real trade data. |
| `zscore` | Z-Score | Length 20 | Distance from the mean in standard deviations; beyond 2 is rare. |
| `er` | Efficiency Ratio | Length 10 | Near 1: clean move. Near 0: noise. |
| `correl` | Correlation (close vs volume) | Length 20 | How closely volume moves with price, -1 to 1. |
| `percentrank` | Percent Rank | Length 100 | Share of past values below the current one. |
| `smc` | Smart Money Concepts [LuxAlgo] | As the script: internal and swing structure, 5 internal order blocks, equal highs and lows, strong and weak high and low | LuxAlgo's script with all its settings: BOS and CHoCH, order blocks, EQH / EQL, fair value gaps, daily, weekly and monthly highs and lows, premium and discount zones, swing points, coloured candles. |
| `sr` | Support / Resistance (Pivot Points) | Timeframe 1 (Auto), Pivots back 15 | TradingView's Pivot Points Standard: P, R1 to R5, S1 to S5 from the previous day, week or month. |
| `msb_ob` | Market Structure Break & Order Block | ZigZag Length 9, Fib Factor 0.33 | EmreKb's script with all its settings: MSB lines where structure breaks, with order, breaker and mitigation blocks. |
| `swings` | Swing Highs / Lows | Swing 5 | Marks swing highs and lows; confirmed only after later bars. |
| `fractals` | Williams Fractals | none | Five-bar turning points; confirmed two bars late. |
| `zigzag` | Zig Zag | Deviation % 1 | Joins swings; the last leg can move. |
| `autofib` | Auto fib retracement | Deviation 3, Depth 10, Extend Right | TradingView's script with all its settings: 22 levels, each with its switch, value and colour, on the last zigzag swing. |
| `autofib_ext` | Auto Fibonacci Extension | Deviation 3, Depth 10, Extend Right | Targets measured from the last three swing points; the same settings. |
| `pivots` | Pivot Points (standard) | none | Levels from the previous period; above pivot leans up. |
| `pivots_fib` | Pivot Points (Fibonacci) | none | Pivot with Fibonacci-spaced levels. |
| `pivots_cam` | Pivot Points (Camarilla) | none | Tight levels near the previous close. |
| `pivots_woodie` | Pivot Points (Woodie) | none | Pivot that weights the close more. |
| `pivots_dm` | Pivot Points (DeMark) | none | One high and low estimate from the previous bar shape. |
| `sinwma` | Sine Weighted Moving Average | Length 14 | Weights follow a sine curve; the middle bars count most. |
| `swma` | Symmetric Weighted Moving Average | Length 10 | Triangle weights; smooth, a little late. |
| `pwma` | Pascal Weighted Moving Average | Length 10 | Weights from Pascal's triangle; very smooth. |
| `fwma` | Fibonacci Weighted Moving Average | Length 10 | Fibonacci weights; recent bars count far more. |
| `ssf` | Super Smoother (Ehlers) | Length 10 | Removes noise with little lag. |
| `jma` | Jurik Moving Average | Length 7, Phase 0 | Smooth and fast; phase trades lag for overshoot. |
| `mama` | MESA Adaptive Moving Average | Fast limit 0.5, Slow limit 0.05 | MAMA above FAMA: up. Crosses mark turns. |
| `ht_trendline` | Hilbert Instantaneous Trendline | none | Trend line matched to the current cycle. |
| `ht_trendmode` | Hilbert Trend or Cycle Mode | none | 1: trending. 0: moving in cycles. |
| `ttm_trend` | TTM Trend | Length 6 | +1: close above the recent average price, -1: below. |
| `avwap` | Anchored VWAP (calendar) | Months 1 | Average paid price since the month, quarter or year began. |
| `kdj` | KDJ | Length 9, Smoothing 3 | Stochastic with a fast J line; over 80 hot, under 20 cold. |
| `pgo` | Pretty Good Oscillator | Length 14 | Distance from average in ATRs; beyond 3 or -3 is strong. |
| `inertia` | Inertia | Length 20, RVI length 14 | Over 50: upward drive, under 50: downward. |
| `cg` | Center of Gravity | Length 10 | Early turning points. |
| `cfo` | Forecast Oscillator | Length 9 | Price above (+) or below (-) its straight-line forecast. |
| `cti` | Correlation Trend Indicator | Length 12 | +1: clean rise, -1: clean fall, near 0: no trend. |
| `brar` | BRAR | Length 26 | Buying and selling pressure; 100 is balanced. |
| `qstick` | Qstick | Length 10 | Average candle body; above 0: mostly rising candles. |
| `rsx` | Jurik RSX | Length 14 | A much smoother RSI. |
| `accbands` | Acceleration Bands | Length 20, Multiplier 4 | A close outside a band shows acceleration. |
| `thermo` | Elder Thermometer | Length 20 | How far today reaches beyond yesterday. |
| `pdist` | Price Distance | none | Distance price travelled in each bar. |
| `pvol` | Price Volume | none | Price times volume per bar. |
| `pvr` | Price Volume Rank | none | 1 both up, 4 both down. |
| `aobv` | Archer On Balance Volume | Fast 4, Slow 12 | OBV with a fast and a slow average. |
| `ht_dcperiod` | Hilbert Dominant Cycle Period | none | Length of the current price cycle in bars. |
| `ht_dcphase` | Hilbert Dominant Cycle Phase | none | Where price is inside the cycle, in degrees. |
| `ht_sine` | Hilbert Sine Wave | none | Crosses mark turns when price is cycling. |
| `ht_phasor` | Hilbert Phasor | none | The two parts of the cycle signal. |
| `kurtosis` | Kurtosis | Length 30 | High: rare large moves in the window. |
| `skew` | Skew | Length 30 | Which side the outlying prices lie on. |
| `mad` | Mean Absolute Deviation | Length 30 | Average distance from the mean. |
| `rolling_median` | Rolling Median | Length 30 | Middle price of the window. |
| `quantile` | Rolling Quantile | Length 30, Quantile 0.75 | Price below which that share of the window lies. |
| `entropy` | Entropy | Length 10 | How evenly price is spread over the window. |
| `log_return` | Log Return | Length 1 | Change as a logarithm. |
| `pct_return` | Percent Return | Length 1 | Change in percent. |
| `drawdown` | Drawdown | none | Percent below the highest close so far. |
