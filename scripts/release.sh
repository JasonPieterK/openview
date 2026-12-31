#!/usr/bin/env bash
# Sign and publish a release that installed copies of OpenView will offer as an update.
# Runs on your own computer (Git Bash is fine). The private keys never leave it.
#
#   bash scripts/release.sh keys                          once
#   bash scripts/release.sh publish Setup.exe [OpenView.apk] ["What is new"]
#
# Needs: openssl 3, gh (signed in). Only for an APK: Java (keytool) and Android build-tools (apksigner).
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
keys=${OPENVIEW_KEYS:-$HOME/openview-keys}
# The public key built into the app. Tests point this at their own.
public=${OPENVIEW_PUBLIC_KEY:-$repo/src/update_key.pub}

case "${1:-}" in
keys)
  mkdir -p "$keys"
  # The Android key is only for an APK, so it can also be made later, by running this again.
  if [ -e "$keys/android.keystore" ]; then
    :
  elif command -v keytool >/dev/null; then
    echo "Choose a password for the Android key."
    keytool -genkeypair -keystore "$keys/android.keystore" -alias openview -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=OpenView"
  else
    echo "No Java here, so no Android key. Windows updates do not need one."
  fi
  [ ! -e "$keys/update.pem" ] || { echo "The update key already exists in $keys. It was not changed."; exit 0; }
  echo "Choose a password for the update key and remember it."
  openssl genpkey -algorithm ed25519 -aes256 -out "$keys/update.pem"
  openssl pkey -in "$keys/update.pem" -pubout -outform DER | tail -c 32 | base64 > "$repo/src/update_key.pub"
  echo
  echo "Public key (safe to share), now in src/update_key.pub:"
  cat "$repo/src/update_key.pub"
  echo "Back up $keys somewhere safe. Without it no installed copy can be updated."
  ;;
publish)
  [ $# -ge 2 ] || { echo "usage: release.sh publish Setup.exe [OpenView.apk] [notes]"; exit 1; }
  setup=$2
  apk=
  shift 2
  case "${1:-}" in *.apk) apk=$1; shift ;; esac
  said=${1:-}
  for f in "$setup" ${apk:+"$apk"} "$keys/update.pem"; do
    [ -f "$f" ] || { echo "Not found: $f"; exit 1; }
  done
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)
  out=$(mktemp -d)
  cp "$setup" "$out/OpenView-Setup.exe"
  sum() { sha256sum "$1" | cut -d' ' -f1; }
  android=
  if [ -n "$apk" ]; then
    signer=${APKSIGNER:-apksigner}
    command -v "$signer" >/dev/null || { echo "apksigner not found. Set APKSIGNER to its full path (Android SDK, build-tools)."; exit 1; }
    "$signer" sign --ks "$keys/android.keystore" --ks-key-alias openview --out "$out/OpenView.apk" "$apk"
    android=$(printf ',"android":{"file":"OpenView.apk","sha256":"%s"}' "$(sum "$out/OpenView.apk")")
  fi
  # Notes go in as plain text, line by line: quotes and backslashes are dropped so the list stays valid.
  notes=$(printf '%s\n' "$said" | tr -d '"\\\r' | tr '\t' ' ' | awk '{printf "%s%s", (NR>1 ? "\\n" : ""), $0}')
  printf '{"version":"%s","notes":"%s","windows":{"file":"OpenView-Setup.exe","sha256":"%s"}%s}\n' \
    "$version" "$notes" "$(sum "$out/OpenView-Setup.exe")" "$android" > "$out/update.json"
  openssl pkeyutl -sign -rawin -inkey "$keys/update.pem" -in "$out/update.json" | base64 | tr -d '\n' > "$out/update.json.sig"
  # Checked as the app will: with the key built into it. Otherwise every copy would refuse it.
  check=$(mktemp -d)
  { printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'; base64 -d "$public" 2>/dev/null || true; } > "$check/key.der"
  base64 -d "$out/update.json.sig" > "$check/sig"
  openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$check/key.der" -sigfile "$check/sig" -in "$out/update.json" >/dev/null 2>&1 || {
    echo "The key in $public is not the one that signed this. Run 'release.sh keys', commit src/update_key.pub, build again."
    exit 1
  }
  if [ -n "${DRY_RUN:-}" ]; then
    echo "Signed, not published: $out"
    exit 0
  fi
  (cd "$out" && for f in OpenView-Setup.exe ${apk:+OpenView.apk}; do sum "$f" > "$f.sha256"; done)
  read -r -p "Publish v$version to GitHub now? Type yes: " answer
  [ "$answer" = yes ] || { echo "Not published. Files are in $out"; exit 0; }
  gh release create "v$version" "$out"/* --repo JasonPieterK/openview --title "OpenView $version" --notes "${said:-OpenView $version}"
  ;;
*)
  sed -n '2,8p' "$0"
  exit 1
  ;;
esac
