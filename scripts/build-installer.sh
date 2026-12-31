#!/usr/bin/env bash
# Cross-build the Windows installer on Linux.
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64, nsis.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test
cargo build --release --target x86_64-pc-windows-gnu
bash scripts/fetch-mt5-runtime.sh
mkdir -p dist
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
makensis -V2 "-DVERSION=$version" installer/openview.nsi
# What NSIS writes, in bytes, so that the window's bar shows how far it really is.
bytes() { find "$@" -type f -printf '%s\n' | awk '{ total += $1 } END { print total }'; }
SETUP_SIZE_APP=$(bytes target/x86_64-pc-windows-gnu/release/openview.exe LICENSE THIRD_PARTY_NOTICES.md assets/licenses.txt assets/fonts/OFL.txt)
SETUP_SIZE_MT5=$(bytes mt5/openview_mt5.py mt5/openview_replay.py mt5/replay mt5/README.txt target/mt5-python)
export SETUP_SIZE_APP SETUP_SIZE_MT5
# The window the person sees: it carries the NSIS setup and runs it.
SETUP_PAYLOAD="$PWD/dist/OpenView-Setup-core.exe" cargo build --release --target x86_64-pc-windows-gnu --features setup-ui --bin openview-setup
cp target/x86_64-pc-windows-gnu/release/openview-setup.exe dist/OpenView-Setup.exe
(cd dist && sha256sum OpenView-Setup.exe | tee OpenView-Setup.exe.sha256)
