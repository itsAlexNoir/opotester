#!/usr/bin/env bash
# Signs the release APK so it can be sideloaded. The keystore and passwords stay OUTSIDE the repo.
#
#   OPOTESTER_KEYSTORE=~/keys/opotester.jks tools/sign_android.sh [unsigned.apk] [out.apk]
#
# First time only, create a key (keep the file and the password somewhere safe: updates must use the same key):
#   keytool -genkeypair -v -keystore ~/keys/opotester.jks -alias opotester -keyalg RSA -keysize 4096 -validity 10000
#
# Optional: OPOTESTER_KEY_ALIAS (default opotester). The password is asked for interactively by apksigner.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
: "${OPOTESTER_KEYSTORE:?Set OPOTESTER_KEYSTORE to the path of your .jks file}"
alias_name="${OPOTESTER_KEY_ALIAS:-opotester}"
sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
apksigner="$(ls -d "$sdk"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -1)"
zipalign="$(ls -d "$sdk"/build-tools/*/zipalign 2>/dev/null | sort -V | tail -1)"
[ -x "$apksigner" ] || { echo "apksigner not found under $sdk/build-tools" >&2; exit 1; }

in="${1:-$(ls "$root"/target/dx/opotester/release/android/app/app/build/outputs/apk/release/*.apk | head -1)}"
out="${2:-$root/target/opotester-release.apk}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT

"$zipalign" -f -p 4 "$in" "$tmp/aligned.apk"
"$apksigner" sign --ks "$OPOTESTER_KEYSTORE" --ks-key-alias "$alias_name" --out "$out" "$tmp/aligned.apk"
"$apksigner" verify --verbose "$out" | head -4
echo "Signed APK: $out"
