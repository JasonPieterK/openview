#!/usr/bin/env bash
# Put a private Windows Python with the MetaTrader5 package in target/mt5-python,
# for the installer. Every download is checked against a fixed hash.
set -euo pipefail
cd "$(dirname "$0")/.."
ver=3.13.16
sha=95fad176338f1d6a799e45946488063f4aa61764e6cff2f132ddeffbf7a04c34
cache=target/mt5-cache
out=target/mt5-python
mkdir -p "$cache"
[ -f "$cache/python.nupkg" ] || curl -fsSL -o "$cache/python.nupkg" "https://api.nuget.org/v3-flatcontainer/python/$ver/python.$ver.nupkg"
echo "$sha  $cache/python.nupkg" | sha256sum -c - >/dev/null
rm -rf "$out" "$cache/unpacked" "$cache/wheels"
unzip -q "$cache/python.nupkg" 'tools/*' -d "$cache/unpacked"
mv "$cache/unpacked/tools" "$out"
pip download -q -d "$cache/wheels" --only-binary=:all: --platform win_amd64 --python-version 3.13 --require-hashes --no-deps -r mt5/requirements.txt
mkdir -p "$out/Lib/site-packages"
for w in "$cache"/wheels/*.whl; do unzip -qo "$w" -d "$out/Lib/site-packages"; done
# Parts a price and order link never uses.
rm -rf "$out"/include "$out"/libs "$out"/Lib/{test,idlelib,tkinter,turtledemo,ensurepip,pydoc_data,venv} \
  "$out"/DLLs/{tcl,tk,_tkinter,_test}* "$out"/Lib/site-packages/numpy/{_core,lib,linalg,random,ma,fft,polynomial,typing,testing,f2py,strings,char,rec}/tests
find "$out" -name __pycache__ -type d -prune -exec rm -rf {} +
du -sh "$out"
