# OpenView: guide for agents

OpenView is a free, open source (MIT) app for Windows that joins market charts with MetaTrader 5 trading. It can send market, limit and stop orders through the person's own MetaTrader 5. Trading is risky: you can lose money. Try a demo account first. Not financial advice. Published and developed by Jason.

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

## MetaTrader 5: gold, forex and trading (optional)

1. The person installs MetaTrader 5, opens it and logs in once. A demo account is best.
2. Start OpenView. It finds MetaTrader by itself and shows "MT5: Live". There is no Expert Advisor to install.
3. To send orders, the person presses **Algo Trading** in MetaTrader's top bar.

An agent can trade only if the person ticks **Also let it trade in MetaTrader** under **Agent**. It is off by default, and each order waits for their confirmation on screen unless they switched One-click on. Never trade unless the person asked for that order. Tools: `account` (balance, positions, history) and `trade` (buy, sell, close, modify), `pending` (limit and stop orders) and `positions` (many at once). The MetaTrader link was not yet tested against a live terminal.

## Errors and debugging

Each error says what happened, how to fix it, and a code such as [OV-401]. The full list is docs/errors.md in the repository.

| You see | Fix |
| --- | --- |
| OpenView is not running. Open the app, then try again. | Ask the person to open it |
| Agent control is off. | Person presses **Agent** and switches it on |
| wrong token | Restart OpenView and your session |
| OpenView did not answer | Wait, then retry once. Then restart the app |
| unknown id; use action catalog | Search the catalog |
| unknown tool | Restart your session so the tool list reloads |

| Symptom | Check |
| --- | --- |
| `claude mcp add` fails | The path to OpenView.exe exists |
| White or slow window | `$env:OPENVIEW_RENDERER="gl"` then start the app from that shell |
| No crypto prices | Internet connection, and whether Binance is reachable |
| No gold or forex | MetaTrader 5 open and logged in |
| Orders refused | Algo Trading is on in MetaTrader, and the account allows it |
| Anything else | Show the person the last lines of `%APPDATA%\OpenView\error.log` |

## Ask the person first

Before running the setup file, and before any change they did not ask for.

## Never

Trade without the person asking for that exact order. Turn off antivirus or SmartScreen. Ask for broker passwords. Read or send `agent.json` or `account.json`: they hold private tokens.

## Uninstall

Windows Settings, Apps, OpenView, Uninstall. It removes the app and everything it saved, including settings in `%APPDATA%\OpenView`. Updating over an old version keeps them.
