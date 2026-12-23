#!/usr/bin/env bash
# Cross-build the Windows installer on Linux.
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64, nsis.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test
cargo build --release --target x86_64-pc-windows-gnu
mkdir -p dist
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
makensis -V2 "-DVERSION=$version" installer/openview.nsi
sha256sum dist/OpenView-Setup.exe
