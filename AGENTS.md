# OpenView: guide for agents

OpenView is a free, open source (MIT) chart app for Windows. It shows prices. It cannot place or see trades. Not financial advice. Published and developed by Jason.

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

## 3. Gold and forex (optional)

1. In MetaTrader 5: File, Open Data Folder, then MQL5\Experts.
2. Copy `OpenViewBridge.mq5` from `%LOCALAPPDATA%\Programs\OpenView\mt5` there.
3. Open it in MetaEditor and press F7.
4. Drag OpenViewBridge onto any chart and keep MetaTrader 5 open. OpenView shows "MT5: Live".

The bridge only reads prices. It was not yet tested against a live terminal.

## Read the chart

| Tool | What it does |
| --- | --- |
| `get_chart` | Symbol, price, candles (default 40, max 1000), indicator values, zones, levels, signals, alerts. Times are UTC |
| `set_chart` | `symbol`, `source` (binance or mt5), `timeframe` (1m 3m 5m 15m 30m 1H 2H 4H 6H 12H 1D 1W 1M), `type`, `layout` (1, 2, 4), `log`, `percent`, `bars`, `compare`, `pane` |
| `indicators` | `action`: list, catalog, add, set, remove, clear. 12 per chart |
| `create_indicator` | Your own lines from formulas |
| `draw` | add, list, remove, clear. A point is [time, price] |
| `alerts` | add, list, remove price alerts |
| `settings` | Read with no patch, change with a patch |
| `replay` | start, step, play, pause, exit |
| `my_setup`, `undo` | Apply the daily setup. Undo your last change |

## Read the indicators

1. Call `indicators` with `{"action":"catalog","query":"rsi"}` to find an id.
2. Call `indicators` with `{"action":"add","id":"rsi","params":[14]}`.
3. Call `get_chart`. State the value with symbol, timeframe and time.
4. Say what the value is before what it may mean. Do not give buy or sell advice.

OpenView Signals use closed candles only. On past GOOG daily and EURUSD hourly data about half reached the first target before the stop.

Formula language for `create_indicator`: series `open high low close volume hl2 hlc3`; `+ - * / > < >= <=`; `sma ema rma wma stdev sum highest lowest shift change rsi (x,n)`; `abs sqrt log min max`. Example: `ema(close,9) - ema(close,21)`.

Every indicator id, its defaults and how to read it are in the [README](README.md#every-indicator-you-reach-for).

## Debug

Every error reads: what happened, `Fix:` what to do, then a code. All codes are in [docs/errors.md](docs/errors.md). The log is `%APPDATA%\OpenView\error.log`; show the person its last lines.

| Symptom | Check |
| --- | --- |
| `claude mcp add` fails | The path to OpenView.exe exists |
| White or slow window | `$env:OPENVIEW_RENDERER="gl"`, then start the app from that shell |
| No crypto prices | Internet connection, and whether Binance is reachable |
| No gold or forex | MT5 open, bridge compiled and attached |

## Never

Trade (the app cannot). Ask for broker or account passwords. Read or send `agent.json` or `account.json`: they hold private tokens.

## Uninstall

Windows Settings, Apps, OpenView, Uninstall. Settings stay in `%APPDATA%\OpenView`.
