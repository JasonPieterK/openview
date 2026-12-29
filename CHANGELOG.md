# Changelog

## Unreleased
- Removed: OpenView Signals (buy and sell marks, stop and target lines, past-signal score and signal alerts). Indicator lines named Signal (MACD and others) and price alerts stay.
- Support / Resistance can be locked to a timeframe: Auto, 1 hour, 4 hours, Daily, Weekly, Monthly or Yearly. The levels come from that timeframe's own candles, so 4-hour pivots keep the same numbers on every chart; on a chart with longer candles only the running period is drawn. New charts use Daily (the day before, D-1).
- Support / Resistance rounds like a hand-kept sheet: the pivot to cents first, then each level from it (prices of 100 and more). "Rounding: None" gives TradingView's unrounded numbers. R1–R3 and S1–S3 by default; "Levels" shows up to R5 and S5.
- The chart looks like a TradingView daily setup (drawing only; every number is unchanged):
  - Support / Resistance: the running period's lines reach the price axis with "◆ RESISTANCE #1 ◆", "◆ PIVOT POINT ◆" and "◆ SUPPORT #1 ◆" in bold italic on the right and a coloured price tag; maroon, yellow and blue, lighter on dark themes. Older periods are thin lines with no name.
  - New charts keep 46 empty bars right of the newest bar, so names and labels sit clear of the candles.
  - Auto Fib: one line colour, no fill and "0.618(price)" labels just past the newest bar, drawn over the other lines. "One colour" in its settings brings back the level colours.
  - MSB-OB: filled boxes (magenta and pink bearish, greens bullish) reaching 10 bars past the newest bar with the name in white at their right end; blue zigzag, green and red MSB lines.
  - Order blocks and gaps use LuxAlgo's colours with no name; BOS / CHoCH write their name above a rising break and below a falling one, internal ones dashed and smaller.
  - RSI purple with a dotted pink average and a light purple band; level lines in sub-panes are dashed; Stochastic, Volume average and the MA crossover use TradingView's colours.
  - Legend uses the short titles (MA, EMA, RSI, Stoch, Vol, MSB-OB, Moving average crossover).
- The 12 indicators in daily use give TradingView's output, checked by `cargo test --test tradingview`:
  - EMA starts on the first bar, as TradingView's `ta.ema` does; RSI reads 100 when there are no losses.
  - Stochastic defaults to %K smoothing 1, as TradingView's.
  - Order blocks, fair value gaps and BOS / CHoCH follow LuxAlgo's Smart Money Concepts rules (own code), with internal and swing structure.
  - Auto Fib picks the same swing as TradingView's Auto fib retracement and adds the 3.618 level.
  - Support / Resistance is TradingView's Pivot Points Standard (Traditional).
- Defaults and drawing as on TradingView's own indicators:
  - SMA and EMA default to length 9.
  - Fair value gaps: up to 250 shown (was 50).
  - Support / Resistance on Auto uses monthly pivots on every chart of a day or more.
  - Auto Fib draws each level in its own colour, labels "0.618(price)" on the left and shades between levels; the level colours follow TradingView's.
  - Support / Resistance lines are one orange, labelled "P (price)" on the left.
  - New: Market Structure Break & Order Block (MSB-OB). Moving Average Crossover defaults to 9 / 21.
- The other indicators sit in an Archive group in the list, still there to add and to find by search. New charts open with the Moving Average Crossover.
- New Highlight drawing tool colours the band between two prices; the agent `draw` tool accepts `color`.
- Fixed: changes made by an agent are saved at once, also when the window is minimised.
- Settings is a wide window with the pages at the left; a phone keeps the full-screen list.
- Money is written 10,312.90. Type amounts the same way: 50.5 is correct, 1.000 is refused.
- Price boxes refuse a decimal comma: 1,07 shows a message and is no longer read as 107. 65,467.29 is correct.
- Deleting all drawings shows an Undo button.
- Prices, candles and the balance show the real value at once; only the colour flash moves.
- Fixed: a crash in very narrow charts, and a second one with the automatic Fibonacci.
- Fixed: Replay changed the scale to Log; the phone bars for drawing and replay went off the screen.
- Popups open and close faster, and an empty chart no longer draws without a break.
- Clearer names, contrast, text size and button sizes, also for screen readers.
- Uninstalling on Windows now removes everything, including settings and sign-in; updating keeps them.
- Bars and indicator lines follow the chosen theme.
- Fixed: typing on Android and on text drawings; boxes no longer overshoot or jump.
- One-click trading shows a warning to accept; Settings has a Legal page with the licences.

## 0.1.0 - 2026-12-23
### New
- First version: live charts, 142 indicators, 21 drawing tools, replay, price alerts, multi-chart, dark and light mode.
- Binance crypto data and a MetaTrader 5 bridge for gold, forex and stocks.
- OpenView Signals: buy and sell marks with stop, targets, score and alerts.
- Eased animations, in and out (menus, lists, tooltips and charts too), with a switch to turn them off.
- All 142 indicators checked against public references.
- TradingView-style structure and zones (BOS, CHoCH, order blocks, fair value gaps, HH/HL/LH/LL, premium and discount, swing Fibonacci, support and resistance), each switchable and recolourable.
- One shape for every error (what happened, how to fix, code), see docs/errors.md.
- Your own colours for candles, background and lines, saved as looks.
- Agent control (MCP) for Claude Code and other local agents, with formula indicators, activity log and undo.
- Android app with a phone layout, with gold and forex from your PC through your account; optional sign-in and settings sync.
- "My setup" in one tap, RSI divergence, moving average cross marks, price tags and candle countdown.
- Tooltips and short explanations; DirectX drawing on Windows with an OpenGL fallback.
- Windows setup with its own artwork, component choice (Full, Minimal or custom) and uninstaller.
- Indicator accuracy checked on real market data, see docs/accuracy.md.
