# OpenView: guide for agents

OpenView is a free, open source (MIT) chart app for Windows. It shows prices. It cannot place or see trades. Not financial advice. Published and developed by Jason.

## Download

Needs Windows 10 or 11. No admin rights.

1. Read `/release.json` for the file URL and SHA-256. Values that start with REPLACE_ME are not published yet: stop and tell the person.
2. Download the file.
3. Check it. Stop if the two values differ.

```powershell
(Get-FileHash .\OpenView-Setup.exe -Algorithm SHA256).Hash
```

## Set up

1. Tell the person the setup file is not code signed, and ask before you run it.
2. Install silently. This is the standard NSIS switch; it is not yet tested on real Windows.

```powershell
Start-Process .\OpenView-Setup.exe -ArgumentList '/S' -Wait
Test-Path "$env:LOCALAPPDATA\Programs\OpenView\OpenView.exe"
```

The second command must print True.

## Connect your agent

1. Register the app as an MCP server (PowerShell).

```powershell
claude mcp add openview -- "$env:LOCALAPPDATA\Programs\OpenView\OpenView.exe" --mcp
```

2. Ask the person to open OpenView, press **Agent** at the bottom and switch control on. You cannot do this step.
3. Call `get_chart`. Tell the person the symbol, timeframe and price you see.

## Gold and forex (optional)

1. In MetaTrader 5: File, Open Data Folder, then MQL5\Experts.
2. Copy `OpenViewBridge.mq5` from `%LOCALAPPDATA%\Programs\OpenView\mt5` there.
3. Open it in MetaEditor and press F7.
4. Drag OpenViewBridge onto any chart and keep MetaTrader 5 open. OpenView shows "MT5: Live".

The bridge only reads prices. Algo Trading can stay off.

## Errors and debugging

Each error says what happened, how to fix it, and a code such as [OV-401]. The full list is docs/errors.md in the repository.

| You see | Fix |
| --- | --- |
| OpenView is not running. Open the app, then try again. | Ask the person to open it |
| Agent control is off. | Person presses **Agent** and switches it on |
| wrong token | Restart OpenView and your session |
| OpenView did not answer | Wait, then retry once. Then restart the app |
| unknown id; use action catalog | Search the catalog |
| the chart already has 12 indicators | Remove one first |
| unknown tool | Restart your session so the tool list reloads |

| Symptom | Check |
| --- | --- |
| `claude mcp add` fails | The path to OpenView.exe exists |
| White or slow window | `$env:OPENVIEW_RENDERER="gl"` then start the app from that shell |
| No crypto prices | Internet connection, and whether Binance is reachable |
| No gold or forex | MT5 open, bridge compiled and attached |
| Anything else | Show the person the last lines of `%APPDATA%\OpenView\error.log` |

## Ask the person first

Before running the setup file, and before any change they did not ask for.

## Never

Trade (the app cannot). Turn off antivirus or SmartScreen. Ask for broker passwords. Read or send `agent.json`: it holds the local token.

## Uninstall

Windows Settings, Apps, OpenView, Uninstall. Settings stay in `%APPDATA%\OpenView`.
