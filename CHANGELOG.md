# Changelog

## Unreleased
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
