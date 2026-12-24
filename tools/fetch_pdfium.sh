#!/usr/bin/env bash
# Downloads the prebuilt PDFium libraries into third_party/pdfium/<platform>/ (git-ignored).
# Source: https://github.com/bblanchon/pdfium-binaries (Chromium build pinned below).
# Usage: tools/fetch_pdfium.sh [platform ...]   (default: mac-arm64 win-x64 android-arm64 android-x64)
#        tools/fetch_pdfium.sh --stage <platform>   fetch it and copy just its library to
#                                                   third_party/bundle/pdfium.bin, which Dioxus.toml bundles
set -euo pipefail

TAG="chromium/8230"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/third_party/pdfium"
STAGE=""
if [ "${1:-}" = "--stage" ]; then STAGE="${2:?--stage needs a platform}"; shift 2; set -- "$STAGE"; fi
PLATFORMS=("$@")
[ ${#PLATFORMS[@]} -eq 0 ] && PLATFORMS=(mac-arm64 win-x64 android-arm64 android-x64)

# sha256 of each archive, recorded the first time it was downloaded and checked on every later run.
checksum() {
  case "$1" in
    mac-arm64) echo "ff40366e606f1e8fc60a1bc263794f386ec6ce0c891f714d87f2e7c38e324110" ;;
    win-x64) echo "87e9e231c61305fb571cd18e2fa19f9d95a2f3604bd2214a82153da9bfaebdfa" ;;
    android-arm64) echo "ed3c3ea004f2ebba30b1f9f3866a6fdf16895cf2be135a7d276441e10d07cae8" ;;
    android-x64) echo "922abf8b534ad141235f4b8ae42281782b48d7d9d17fc6f91bd290949bc4f1a1" ;;
    *) echo "" ;;
  esac
}

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

mkdir -p "$DEST"
for p in "${PLATFORMS[@]}"; do
  out="$DEST/$p"
  if [ -d "$out/lib" ] || [ -d "$out/bin" ]; then echo "$p: already there"; continue; fi
  tmp="$(mktemp -d)"
  echo "$p: downloading"
  curl -fsSL -o "$tmp/pdfium.tgz" "https://github.com/bblanchon/pdfium-binaries/releases/download/${TAG/\//%2F}/pdfium-$p.tgz"
  got="$(sha256 "$tmp/pdfium.tgz")"
  want="$(checksum "$p")"
  if [ -n "$want" ] && [ "$got" != "$want" ]; then echo "$p: checksum mismatch ($got)" >&2; exit 1; fi
  mkdir -p "$out"
  tar -xzf "$tmp/pdfium.tgz" -C "$out"
  rm -rf "$tmp"
done
if [ -n "$STAGE" ]; then
  # One fixed file name for every platform, so Dioxus.toml can list it as a resource.
  mkdir -p "$ROOT/third_party/bundle"
  lib="$(ls "$DEST/$STAGE"/lib/libpdfium.* "$DEST/$STAGE"/bin/pdfium.dll 2>/dev/null | head -1 || true)"
  [ -n "$lib" ] || { echo "no PDFium library found for $STAGE" >&2; exit 1; }
  cp "$lib" "$ROOT/third_party/bundle/pdfium.bin"
  cp "$DEST/$STAGE/LICENSE" "$ROOT/third_party/bundle/LICENSE-pdfium"
  rm -rf "$ROOT/third_party/bundle/pdfium"
  echo "staged $STAGE: $(basename "$lib") -> third_party/bundle/pdfium.bin"
fi
echo "done: $DEST"
