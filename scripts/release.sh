#!/usr/bin/env bash
# Sign and publish a release that installed copies of OpenView will offer as an update.
# Runs on your own computer (Git Bash is fine). The private keys never leave it.
#
#   bash scripts/release.sh keys                          once
#   bash scripts/release.sh publish Setup.exe OpenView.apk ["What is new"]
#
# Needs: openssl 3, gh (signed in); for the APK also Java (keytool) and Android build-tools (apksigner).
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
keys=${OPENVIEW_KEYS:-$HOME/openview-keys}

case "${1:-}" in
keys)
  [ ! -e "$keys/update.pem" ] || { echo "Keys already exist in $keys. Nothing changed."; exit 1; }
  command -v keytool >/dev/null || { echo "Install Java first: keytool is missing."; exit 1; }
  mkdir -p "$keys"
  echo "Choose a password for the update key and remember it."
  openssl genpkey -algorithm ed25519 -aes256 -out "$keys/update.pem"
  echo "Choose a password for the Android key."
  keytool -genkeypair -keystore "$keys/android.keystore" -alias openview -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=OpenView"
  openssl pkey -in "$keys/update.pem" -pubout -outform DER | tail -c 32 | base64 > "$repo/src/update_key.pub"
  echo
  echo "Public key (safe to share), now in src/update_key.pub:"
  cat "$repo/src/update_key.pub"
  echo "Back up $keys somewhere safe. Without it no installed copy can be updated."
  ;;
publish)
  [ $# -ge 3 ] || { echo "usage: release.sh publish Setup.exe OpenView.apk [notes]"; exit 1; }
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)
  out=$(mktemp -d)
  cp "$2" "$out/OpenView-Setup.exe"
  signer=${APKSIGNER:-apksigner}
  command -v "$signer" >/dev/null || { echo "apksigner not found. Set APKSIGNER to its full path (Android SDK, build-tools)."; exit 1; }
  "$signer" sign --ks "$keys/android.keystore" --ks-key-alias openview --out "$out/OpenView.apk" "$3"
  sum() { sha256sum "$1" | cut -d' ' -f1; }
  # Notes go in as plain text: quotes and backslashes are dropped so the list stays valid.
  notes=$(printf '%s' "${4:-}" | tr -d '"\\\n\r')
  printf '{"version":"%s","notes":"%s","windows":{"file":"OpenView-Setup.exe","sha256":"%s"},"android":{"file":"OpenView.apk","sha256":"%s"}}\n' \
    "$version" "$notes" "$(sum "$out/OpenView-Setup.exe")" "$(sum "$out/OpenView.apk")" > "$out/update.json"
  openssl pkeyutl -sign -rawin -inkey "$keys/update.pem" -in "$out/update.json" | base64 | tr -d '\n' > "$out/update.json.sig"
  if [ -n "${DRY_RUN:-}" ]; then
    echo "Signed, not published: $out"
    exit 0
  fi
  (cd "$out" && sum OpenView-Setup.exe > OpenView-Setup.exe.sha256 && sum OpenView.apk > OpenView.apk.sha256)
  read -r -p "Publish v$version to GitHub now? Type yes: " answer
  [ "$answer" = yes ] || { echo "Not published. Files are in $out"; exit 0; }
  gh release create "v$version" "$out"/* --repo JasonPieterK/openview --title "OpenView $version" --notes "${4:-OpenView $version}"
  ;;
*)
  sed -n '2,8p' "$0"
  exit 1
  ;;
esac
