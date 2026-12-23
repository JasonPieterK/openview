<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/ov-swing-lockup-dark.svg">
    <img src="assets/logo/ov-swing-lockup-light.svg" width="360" alt="OpenView">
  </picture>
</p>

<p align="center">
  Open-source market charts for Windows. Charts only, no trading.
</p>

<p align="center">
  <img src="https://shieldcn.dev/badge/platform-Windows%2010%2F11-2563eb.svg" alt="Platform: Windows 10/11">
  <img src="https://shieldcn.dev/badge/built%20with-Rust-d97706.svg" alt="Built with Rust">
  <a href="LICENSE"><img src="https://shieldcn.dev/badge/license-MIT-7c3aed.svg" alt="License: MIT"></a>
</p>

<p align="center">
  <img src="assets/screenshots/chart-dark.png" width="820" alt="OpenView chart with order blocks, Fibonacci and volume, dark mode">
</p>

> ⚠️ OpenView shows prices. It cannot place or see trades, and it is not financial advice.

## ⬇️ Install

1. Run `OpenView-Setup.exe`. No admin rights are needed.
2. Start OpenView from the Start menu or the desktop.

The installer is not code signed, so Windows SmartScreen can show a warning.

## Android

The phone app gets crypto straight from Binance. Gold and forex come from your PC: make an account under **Account** on both, sign in, and switch on **Send prices to my phone** on the PC. Keep OpenView and MetaTrader open there. It works on any network, sends only while the phone app is open, and reconnects by itself.

The APK is built by the `android` workflow (Actions tab).

## Control it with your agent

A local agent such as Claude Code can read the chart as text and change anything in the app: symbols, indicators, your own formula indicators, drawings, alerts, replay, settings and colours. You see each change live, with a log and undo. It cannot trade.

1. In OpenView, press **Agent** at the bottom and switch control on.
2. Copy the command shown there into a terminal. With the default install folder:

```
claude mcp add openview -- "%LOCALAPPDATA%\Programs\OpenView\OpenView.exe" --mcp
```

It listens on this computer only, protected by a random token. Keep OpenView open while the agent works.

## ✨ Features

| | |
|---|---|
| 📈 **Charts** | Candles, hollow, Heikin Ashi, bars, line, step, area, baseline. 1m to 1M. Log and percent scale |
| 🚦 **OpenView Signals** | Buy and sell arrows from a flipping ATR line, stop and three targets, past-signal score. Closed candles only. Off by default |
| 🎞️ **Motion** | Eased panels, dialogs, prices and transitions. Can be turned off |
| 🧮 **142 indicators** | Moving averages, trend, momentum, volatility, volume, statistics |
| 🧱 **Structure** | Order blocks, fair value gaps, break of structure, support and resistance, pivots, auto Fibonacci |
| ✏️ **Drawings** | 21 tools: lines, channels, pitchfork, Fibonacci, shapes, brush, text, measure. Saved per symbol |
| 🪟 **Layouts** | 1, 2 or 4 charts, compare, saved layouts |
| ⏯️ **Replay** | Step or play through past bars |
| 🔔 **Alerts** | Price levels, while the app is open |
| 🌗 **Themes** | Ledger design, dark and light |

## 🚦 OpenView Signals

Press **Signals** in the toolbar to switch it on or off. The sliders button next to it sets the ATR, the EMA filter, targets, colours and alerts.

Signals use closed candles only and do not move. On past GOOG daily and EURUSD hourly data, about half of the signals reached the first target before the stop. It is not a way to win every time.

## 📡 Data

| Source | Symbols | Needs |
|---|---|---|
| Binance | Crypto, including PAXG (gold backed) | Nothing. Public data, no key |
| MetaTrader 5 | Gold, forex, indices, stocks, as your broker lists them | MT5 running with the bridge. See [mt5/README.txt](mt5/README.txt) |

The MT5 bridge only reads prices. It passes them to the app through files on your computer.

## 🖼️ Screenshots

Screenshots show sample data.

<p align="center">
  <img src="assets/screenshots/layout-light.png" width="820" alt="Four charts, light mode">
</p>

## 🗂️ Your data

Settings, drawings and alerts are in `%APPDATA%\OpenView\state.json`. The uninstaller keeps this folder.

## 🛠️ Build from source

You need Rust (stable).

```powershell
cargo test
cargo build --release
```

On Linux, `scripts/build-installer.sh` cross builds `dist/OpenView-Setup.exe` (needs the Windows GNU target, mingw-w64 and NSIS).

`OPENVIEW_DEMO=1` starts the app with sample data and no network.

## 🎯 Accuracy

All 142 are checked on real GOOG daily and EURUSD hourly data ([full table](docs/accuracy.md)): 116 against public libraries (mostly TA-Lib and smartmoneyconcepts) and 26 against published formulas.

## 📁 Project layout

| Folder | Content |
|---|---|
| `src/indicators` | Indicator math and registry |
| `src/feed.rs` | Binance and MetaTrader 5 data |
| `src/app.rs`, `src/chart.rs` | Interface |
| `mt5` | Bridge expert advisor |
| `installer`, `scripts` | NSIS script and build script |
| `assets` | Logo, icon, fonts, screenshots |

## 📜 License

OpenView is released under the [MIT License](LICENSE). Copyright (c) 2026 Jason Pieter Kusumajaya.

## 🙏 Credits

- [egui](https://github.com/emilk/egui) draws the interface.
- [Phosphor Icons](https://phosphoricons.com/) (MIT) are the icons.
- IBM Plex (OFL) is the typeface.
- [opentick](https://github.com/RitOnchain/opentick) was an inspiration.

Full list: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). OpenView is not affiliated with TradingView, MetaQuotes or Binance.
