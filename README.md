<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/ov-swing-lockup-dark.svg">
    <img src="assets/logo/ov-swing-lockup-light.svg" width="360" alt="OpenView">
  </picture>
</p>

<p align="center"><b>Chart it. Trade it.</b><br>
Free and open source for Windows: TradingView-style charts with 185 indicators, joined to MetaTrader 5 trading.</p>

<p align="center">
  <img src="https://shieldcn.dev/badge/platform-Windows%2010%2F11-2563eb.svg" alt="Platform: Windows 10/11">
  <img src="https://shieldcn.dev/badge/built%20with-Rust-d97706.svg" alt="Built with Rust">
  <a href="LICENSE"><img src="https://shieldcn.dev/badge/license-MIT-7c3aed.svg" alt="License: MIT"></a>
</p>

<p align="center"><img src="assets/screenshots/main.jpg" width="820" alt="OpenView chart with zones, levels and RSI, dark mode"></p>

**Trading is risky: you can lose money. Try a demo account first. Not financial advice.** Screenshots show sample data.

| **185** indicators | **22** drawing tools | **25** timeframes, and your own |
|:---:|:---:|:---:|
| 154 match public libraries, 30 match published formulas or TradingView scripts | Lines, channels, pitchfork, Fibonacci, shapes, text, measure | 1 tick to 12 months |

Crypto, gold, forex, indices and stocks. No account needed.

## <img src="assets/icons/rocket-launch.svg" width="22" height="22" alt=""> Set up in three steps

1. **Download** `OpenView-Setup.exe` from this repository's Releases page and compare its checksum. No release is published yet; until then, [build it yourself](#build-from-source).
2. **Install.** Run it. No admin rights are needed. The file is not code signed yet, so Windows SmartScreen can show a warning.
3. **Connect data.** Crypto works at once. For gold, forex and trading, open MetaTrader 5 and log in once; OpenView finds it ([steps](mt5/README.txt)). Press **Algo Trading** there to send orders.

Scripted install for an agent: give it this repository and [AGENTS.md](AGENTS.md).

## <img src="assets/icons/chart-line-up.svg" width="22" height="22" alt=""> Every indicator you reach for

Moving averages, trend, momentum, volatility, volume and statistics. Stack as many as you like on one chart, change any setting and see it at once, make your own from formulas, or paste a TradingView Pine Script (versions 4 to 6). Plots, fills, shapes, lines, boxes, labels, background and candle colours, higher timeframes of the same symbol, your own saved libraries and strategy backtests work. A strategy never places an order. Polylines are drawn as straight lines without fill. Tables are not drawn, and other symbols cannot be requested. Search the catalog by name, grouped by type, with a plain explanation on hover.

<p align="center"><img src="assets/screenshots/indicators.jpg" width="820" alt="Bollinger Bands, MACD and Stochastic"></p>

<p align="center"><img src="assets/screenshots/catalog.jpg" width="820" alt="Indicator catalog"></p>

<details>
<summary><b>All 185 indicators, default settings and how to read them</b></summary>

The indicator list shows the ones that match TradingView first: `sma`, `ema`, `ema9`, `ema21`, `ema34`, `ema90`, `rsi`, `stoch`, `sr`, `smc`, `msb_ob`, `sma_cross`, `autofib` and `autofib_ext`. The rest start in the Archive group, and search finds them all. The button at the end of a row moves an indicator into the Archive or out of it.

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

</details>

## <img src="assets/icons/chart-line-up.svg" width="22" height="22" alt=""> Trade from the chart

<p align="center"><img src="assets/screenshots/trade.jpg" width="820" alt="Orders, positions and bulk actions"></p>

- Buy and sell at market. Set stop loss and take profit as money ("lose at most 50") or as a price, or drag their lines on the chart.
- One-click: every button acts on one press. Off by default.
- Positions and history, as in MetaTrader's Toolbox.
- In one press: set stops on many, move to breakeven, close half, reverse, close profitable, close losing, close all. Tick rows to limit any of these.
- Lot size worked out from the share of equity you want to risk.
- Daily loss limit, profit target and split take profits. These act by themselves, so they are off until you set them and work only while the app is open.
- Demo and real accounts are labelled on every confirmation. Start with a demo account.

## <img src="assets/icons/squares-four.svg" width="22" height="22" alt=""> Home and settings

A dashboard with your watchlist, little price lines, biggest moves, saved layouts and account summary; one settings window for the whole app; TradingView's mouse and keys; symbols grouped by market with icons; Inputs, Style and Visibility for each indicator; automatic Fibonacci retracement and extension.

<p align="center"><img src="assets/screenshots/home.jpg" width="820" alt="Home dashboard"></p>

## <img src="assets/icons/stack.svg" width="22" height="22" alt=""> Structure, drawn for you

Zones and levels sit on the price, each one switchable and recolourable under the star button.

- Order blocks and fair value gaps
- BOS, CHoCH, HH, HL, LH and LL labels
- Premium, equilibrium and discount zones, strong and weak highs and lows
- Pivot, support, resistance and Fibonacci, with levels you can type yourself
- **My setup:** moving average cross, RSI with divergence and all of the above in one tap

Old marks can change as new bars confirm swings.

<p align="center"><img src="assets/screenshots/zones.jpg" width="820" alt="Zones and levels"></p>

## <img src="assets/icons/pencil-line.svg" width="22" height="22" alt=""> Draw your own view

22 tools, saved for each symbol: trend lines, channels, pitchfork, Fibonacci retracement, extension, fan and time zones, shapes, Highlight (a colour band between two prices across the chart), price labels and measure. A floating, movable bar holds the common tools. Click a drawing to select it: a bar gives templates, line and text colour with opacity, width, style, settings, alert, lock, delete and clone.

<p align="center"><img src="assets/screenshots/draw.jpg" width="820" alt="Drawings"></p>

## <img src="assets/icons/squares-four.svg" width="22" height="22" alt=""> Four charts, light or dark

1, 2 or 4 charts, crypto, gold and forex side by side, saved layouts, and your own colours for candles, background and lines, saved as looks.

<p align="center"><img src="assets/screenshots/light.jpg" width="820" alt="Four charts, light mode"></p>

## <img src="assets/icons/list-checks.svg" width="22" height="22" alt=""> And the rest

| Feature | What it does |
|---|---|
| Chart types | Candles, hollow, Heikin Ashi, bars, line, step, area, baseline. Log and percent scale |
| Replay | Step or play through past bars |
| Price alerts | Set a level. It fires while the app is open |
| Compare | Lay one symbol over another |
| Motion | Eased panels, menus, prices and transitions. Can be turned off |
| Help | Tooltips on controls and a question mark on the harder ones |

## <img src="assets/icons/robot.svg" width="22" height="22" alt=""> Your agent can drive it

Claude Code and other MCP clients read the chart as text or as a picture and change it: symbols, indicators, your own formula indicators, drawings, alerts, replay, settings and colours. It can find symbols, read the economic calendar, size a position for a set risk, draw a trade plan, review your trade history and test a Pine strategy. Changes to the chart have undo. It can trade (market, limit and stop orders) only if you switch that on as well; each order still asks you unless One-click is on.

```powershell
claude mcp add openview -- "$env:LOCALAPPDATA\Programs\OpenView\OpenView.exe" --mcp
```

Then press **Agent** at the bottom of OpenView and switch control on. It listens on this computer only, protected by a random token. Full guide: [AGENTS.md](AGENTS.md).

<p align="center"><img src="assets/screenshots/agent.jpg" width="820" alt="Agent control"></p>

## <img src="assets/icons/cloud-check.svg" width="22" height="22" alt=""> Account and sync (optional)

Press **Account** to sign in with email, Google or GitHub (the last two once they are switched on for the service), reset a forgotten password, or reset the account. A new email account is confirmed by the mail's link on the same device, which signs you in; the eye in the password box shows what you type. Layouts, drawings and settings then follow you between devices. Without an account everything stays on your computer. Accounts run on OpenView's own server (`server/`); each account can read only its own data.

## <img src="assets/icons/device-mobile.svg" width="22" height="22" alt=""> Android

Not published yet. An APK builds from this source and has not been tried on a real phone. It gets crypto straight from Binance. For gold and forex, sign in to the same account on the PC and the phone, and switch on **Send prices to my phone** on the PC. Keep OpenView and MetaTrader 5 open there. Two more switches, off by default, let the phone see your account and trades (**Send my money and trades**) and ask the PC to change the MetaTrader account (**Phone can switch account**). The phone never trades.

## <img src="assets/icons/database.svg" width="22" height="22" alt=""> Where prices come from

| Source | Markets | Needs |
|---|---|---|
| Binance | Crypto, including gold-backed PAXG | Nothing. Public data, no key |
| Bybit | Crypto, when Binance does not answer | Nothing. Public data, no key |
| biquote.io | Economic calendar (News) | Nothing. No key |
| MetaTrader 5 | Gold, forex, indices and stocks, as your broker lists them | MetaTrader 5 open and logged in. Nothing to install in it |

## <img src="assets/icons/question.svg" width="22" height="22" alt=""> Questions

| Question | Answer |
|---|---|
| Is it free? | Yes. The source is open under the MIT licence, except one indicator that may not be used commercially (see License and credits) |
| Can it place trades? | Yes: market orders through your MetaTrader 5, with a confirmation unless you switch One-click on |
| Why does Windows warn me? | The setup file is not code signed yet |
| Do I need MetaTrader 5? | Only for trading, gold, forex, indices and stocks |
| Do I need an account? | No. It is only for sync and gold or forex on the phone |
| Where is my data? | `%APPDATA%\OpenView`. With an account, a copy of your settings and drawings is also stored there |
| Is it TradingView? | No. OpenView is a separate project |

## <img src="assets/icons/warning.svg" width="22" height="22" alt=""> Limits

- Market orders only. No pending orders, no Binance trading, no trading on the phone.
- Automatic closing works only while the app is open.
- Windows 10 and 11. No Android download yet.
- Not tested on real Windows, a real phone, live Binance or a live MetaTrader 5.
- Alerts fire only while the app is open.
- Order blocks, gaps and swings can change as later bars confirm them.

Something wrong? Every error says what happened, how to fix it, and a code: [error codes](docs/errors.md).

## <img src="assets/icons/wrench.svg" width="22" height="22" alt=""> Build from source

You need Rust (stable).

```powershell
cargo test
cargo build --release
```

On Linux, `scripts/build-installer.sh` cross builds `dist/OpenView-Setup.exe` (Windows GNU target, mingw-w64, NSIS). The APK needs the Android SDK and NDK and `cargo apk build --release --lib`. `OPENVIEW_DEMO=1` starts the app with sample data and no network.

## <img src="assets/icons/rocket-launch.svg" width="22" height="22" alt=""> Releases and updates

Installed copies look once a day for a newer release and offer it (switch this off under Settings, OpenView, Data). Nothing installs unless the release list carries the maintainer's signature and the file matches its checksum.

Once, on the maintainer's own computer, in Git Bash in this folder:

1. `bash scripts/release.sh keys`, and choose a password. It writes `src/update_key.pub`, which is public. The private key stays in `~/openview-keys`: back it up, never share it, never commit it.
2. Commit `src/update_key.pub`.
3. `gh auth login`, so that the script may publish.
4. Build the setup file and install it by hand this one time. A copy built before step 2 has no key and never updates itself; every later version arrives by itself.

Each release: raise `version` in `Cargo.toml`, build, then `bash scripts/release.sh publish OpenView-Setup.exe "What is new"`. It asks before it publishes; `DRY_RUN=1` in front only signs. An APK is optional: put `OpenView.apk` after the setup file. It needs Java and Android's `apksigner`; without Java, step 1 makes no Android key, and running it again later adds one.

## <img src="assets/icons/target.svg" width="22" height="22" alt=""> Accuracy

All 181 are checked on real GOOG daily and EURUSD hourly data ([full table](docs/accuracy.md)): 155 against public libraries (mostly TA-Lib and smartmoneyconcepts) and 26 against published formulas.

## <img src="assets/icons/folder-open.svg" width="22" height="22" alt=""> Project layout

| Folder | Content |
|---|---|
| `src/indicators` | Indicator math and registry |
| `src/feed.rs`, `src/cloud.rs` | Binance, MetaTrader 5, account |
| `src/app.rs`, `src/chart.rs` | Interface |
| `src/agent.rs` | MCP server |
| `mt5` | Bridge expert advisor |
| `installer`, `scripts` | Windows setup and scripted install |
| `assets` | Logo, icons, fonts, screenshots |

## <img src="assets/icons/rocket-launch.svg" width="22" height="22" alt=""> Website

The site is in `site/`. cPanel Git Version Control deploys it from the `deploy-web` branch: set it as the checked-out branch, then use "Update from Remote" and "Deploy HEAD Commit". To publish a site change, merge `main` into `deploy-web` first.

## <img src="assets/icons/scales.svg" width="22" height="22" alt=""> License and credits

Pine Script runs on [Pinecone](https://github.com/ferranbt/pinecone) (`pine-lang`, MPL-2.0). Its built-ins, interpreter and parser are included in `vendor/` with small fixes (MPL-2.0 too).

[MIT License](LICENSE). Copyright (c) 2026 Jason Pieter Kusumajaya. Published and developed by Jason.

Two files keep the licence of the TradingView script they come from. `src/indicators/luxalgo_smc.rs` is a port of "Smart Money Concepts" by [LuxAlgo](https://www.tradingview.com/u/LuxAlgo/) under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/): **not for commercial use**, so OpenView with this file in it is not either. `src/indicators/msb.rs` is a port of "Market Structure Break & Order Block" by EmreKb under the [Mozilla Public License 2.0](https://mozilla.org/MPL/2.0/).

[egui](https://github.com/emilk/egui) draws the interface. Icons are [Phosphor](https://phosphoricons.com/) (MIT). IBM Plex (OFL) is the typeface. [opentick](https://github.com/RitOnchain/opentick) was an inspiration. Full list: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Not affiliated with TradingView, MetaQuotes, Binance or Bybit. Not financial advice.
