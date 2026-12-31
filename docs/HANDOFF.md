# OpenView handoff, 31 Dec 2026

## Done (all on main, 3e98083)
Indicators and the four TradingView scripts; chart lines, TP/SL money, Buy/Sell pad; symbols, MT5 sync, more and custom timeframes; TradingView-style Settings; fixed panels, pop-ups, news, footer; grouped positions panel, position lines, order ticket; MT5 Charts/Trading switches, child lock, publish updates without an APK; animations; speed and memory pass.
`cargo test` passed (186 + integration). Tried only on Linux with demo data and a pretend MT5.

## Left
1. Windows installer: build was stopped mid-compile. No new .exe. The old one in the last delivery is from f49b7bc (none of the above).
2. Android APK: phone layouts not yet checked against the new features. No phone trading (user dropped it).
3. Not verified on a real Windows PC or MetaTrader 5.
4. Auto-update: needs update_key.pub (README, "Releases and updates") and a release.

## Build the .exe (Linux)
    rustup target add x86_64-pc-windows-gnu
    sudo apt-get install -y mingw-w64 nsis unzip
    bash scripts/build-installer.sh      # dist/OpenView-Setup.exe + .sha256
Windows compile of the new code has not finished once; expect possible errors.

## Build the .apk
.github/workflows/android.yml runs on push to main or "Run workflow" (GitHub > Actions > android). It has never run for this repo: check Actions is enabled. Artifact: OpenView-apk.

## Notes
The LuxAlgo port is CC BY-NC-SA 4.0: no commercial use.
