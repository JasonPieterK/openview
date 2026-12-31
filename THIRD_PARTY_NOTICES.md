# Third-party notices

| Part | Licence |
|---|---|
| egui, eframe | MIT or Apache-2.0 |
| Phosphor Icons (egui-phosphor) | MIT |
| IBM Plex Sans and Mono | SIL Open Font License 1.1 (`OFL.txt`) |
| ureq, tungstenite | MIT or Apache-2.0 |
| native-tls | MIT or Apache-2.0 |
| serde, serde_json, chrono | MIT or Apache-2.0 |
| pine-builtins, pine-interpreter, pine-parser and related (`vendor/`, changed) | MPL-2.0, from https://github.com/ferranbt/pinecone |
| "Smart Money Concepts [LuxAlgo]" by LuxAlgo (`src/indicators/luxalgo_smc.rs`, ported to Rust) | CC BY-NC-SA 4.0 |
| "Market Structure Break & Order Block" by EmreKb (`src/indicators/msb.rs`, ported to Rust) | MPL-2.0 |

The full list of parts, with every licence text, is in `assets/licenses.txt`: it is installed with the app and shown under Settings, Legal. Make it again with `python3 scripts/licenses.py`.

## Smart Money Concepts [LuxAlgo]

`src/indicators/luxalgo_smc.rs` is a changed version of [Smart Money Concepts (SMC) [LuxAlgo]](https://www.tradingview.com/script/CnB3fSph-Smart-Money-Concepts-SMC-LuxAlgo/), © LuxAlgo, licensed under [Attribution-NonCommercial-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-nc-sa/4.0/). Changes: rewritten in Rust, run over all candles at once, no alerts. That file stays under the same licence: credit LuxAlgo, no commercial use, share changes alike. OpenView with this file in it may not be used commercially. LuxAlgo does not endorse OpenView.

## Tests

Indicator tests compare against [TA-Lib](https://ta-lib.org/) (BSD). It is not shipped.

OpenView is not affiliated with TradingView, MetaQuotes, Binance, Google or GitHub. Their names and the coin marks belong to their owners.

## cryptocurrency-icons

Coin marks in `assets/coins/`, resized. CC0 1.0. https://github.com/spothq/cryptocurrency-icons

## In the Windows installer: MetaTrader link

Python (PSF License), the MetaTrader5 package by MetaQuotes (MIT) and NumPy (BSD 3-Clause). Their license files are installed in the `python` folder. For replay videos: Pillow (MIT-CMU), imageio-ffmpeg (BSD 2-Clause) and the FFmpeg program it carries (GPL, https://ffmpeg.org, run as a separate program). The video script in `replay` is from [tradereport](https://github.com/JasonPieterK/tradereport) (MIT), with Phosphor icons (MIT) and IBM Plex (OFL).
