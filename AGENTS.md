# OpenView: guide for agents

OpenView is a free, open source (MIT) app for Windows that joins market charts with MetaTrader 5 trading. It can send market orders through the person's own MetaTrader 5. Trading is risky: you can lose money. Try a demo account first. Not financial advice. Published and developed by Jason.

The person gave you this repository to install and set up OpenView on their Windows PC. Follow the steps in order. Ask before you run the setup file and before any change they did not ask for.

## 1. Install (Windows 10 or 11, no admin rights)

From a released copy (none is published yet):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

With a setup file the person already has:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Setup .\OpenView-Setup.exe -Sha256 <value they trust>
```

The script downloads the file and its `.sha256` from the latest release, stops if they differ, installs silently to `%LOCALAPPDATA%\Programs\OpenView` and registers the MCP server if `claude` is on PATH. Add `-WhatIf` to see the steps without doing them. The setup file is not code signed: say so to the person. Never turn off SmartScreen or antivirus.

If there is no release and no file, build it: `cargo build --release`, then run `target\release\openview.exe`.

## 2. Connect

```powershell
claude mcp add openview -- "$env:LOCALAPPDATA\Programs\OpenView\OpenView.exe" --mcp
```

Ask the person to open OpenView, press **Agent** at the bottom and switch control on. You cannot do this step. Then call `get_chart` and tell them the symbol, timeframe and price you see. Restart your session if the tools do not appear.

## 3. MetaTrader 5: gold, forex and trading (optional)

1. The person installs MetaTrader 5, opens it and logs in once. A demo account is best.
2. Start OpenView. It finds MetaTrader by itself and shows "MT5: Live". There is no Expert Advisor to install.
3. To send orders, the person presses **Algo Trading** in MetaTrader's top bar.

An agent can trade only if the person ticks **Also let it trade in MetaTrader** under **Agent**. It is off by default, and each order waits for their confirmation on screen unless they switched One-click on. Never trade unless the person asked for that order. Tools: `account` (balance, positions, recent deals), `history` (win rate and result), `trade` (buy, sell, close, modify, with `sl` and `tp` prices), `positions` (close all, winners or losers, half, reverse, breakeven) and `pending` (limit and stop orders). The MetaTrader link was not yet tested against a live terminal.

## Read the chart

| Tool | What it does |
| --- | --- |
| `get_chart` | Symbol, price, candles (default 40, max 1000), indicator values, zones, levels, alerts. Times are UTC |
| `set_chart` | `symbol`, `source` (binance or mt5), `timeframe` (1m 3m 5m 15m 30m 1H 2H 4H 6H 12H 1D 1W 1M), `type`, `layout` (1, 2, 4), `log`, `percent`, `bars`, `compare`, `pane` |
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

## Draw a trend line

1. `get_chart` with `{"candles":200}` lists the swing highs and lows with their times.
2. `draw` with `{"action":"add","tool":"Trend line","points":[[time,"low"],[time,"low"]]}` (`"high"` for a falling line).
3. Read the answer: a good line has 3 or more touches and no candle closed through it.

## Read the indicators

1. Call `indicators` with `{"action":"catalog","query":"rsi"}` to find an id.
2. Call `indicators` with `{"action":"add","id":"rsi","params":[14]}`.
3. Call `get_chart`. State the value with symbol, timeframe and time.
4. Say what the value is before what it may mean. Do not give buy or sell advice.

Formula language for `create_indicator`: series `open high low close volume hl2 hlc3`; `+ - * / > < >= <=`; `sma ema rma wma stdev sum highest lowest shift change rsi (x,n)`; `abs sqrt log min max`. Example: `ema(close,9) - ema(close,21)`.

Every indicator id, its defaults and how to read it are in the [README](README.md#every-indicator-you-reach-for).

## Debug

Every error reads: what happened, `Fix:` what to do, then a code. All codes are in [docs/errors.md](docs/errors.md). The log is `%APPDATA%\OpenView\error.log`; show the person its last lines.

| Symptom | Check |
| --- | --- |
| `claude mcp add` fails | The path to OpenView.exe exists |
| White or slow window | `$env:OPENVIEW_RENDERER="gl"`, then start the app from that shell |
| No crypto prices | Internet connection, and whether Binance is reachable |
| No gold or forex | MetaTrader 5 open and logged in |
| Orders refused | Algo Trading is on in MetaTrader, and the account allows it. In OpenView: Settings, OpenView, General, Trading is on, and the child lock is off |
| "MT5 charts are off" | The person switched Charts off in Settings, OpenView, General |
| "OpenView is locked" | The person has to type the PIN. Never ask for it, and never remove `lock.json` for them unasked |

## Never

Trade without the person asking for that exact order. Ask for broker or account passwords. Read or send `agent.json` or `account.json`: they hold private tokens.

## Uninstall

Windows Settings, Apps, OpenView, Uninstall. It removes the app and everything it saved, including settings in `%APPDATA%\OpenView`. Updating over an old version keeps them.
