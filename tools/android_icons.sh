#!/usr/bin/env bash
# Replaces dx's default Android launcher icon with the OpoTester one and rebuilds the APK.
# dx regenerates its Gradle project on every build and has no hook for custom resources,
# so run this AFTER `dx build/bundle --platform android ...`.
#
#   tools/android_icons.sh [debug|release]      (default: debug)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
mode="${1:-debug}"
proj="$root/target/dx/opotester/$mode/android/app"
res="$proj/app/src/main/res"
[ -d "$res" ] || { echo "No generated Android project at $proj: build with dx first." >&2; exit 1; }

rm -f "$res/drawable-v24/ic_launcher_foreground.xml"
cp -R "$root/crates/app/android/res/." "$res/"

# Lint vital crashes on very new JDKs (version parse error) and adds nothing here, so it is skipped.
task=assembleDebug; [ "$mode" = release ] && task=assembleRelease
(cd "$proj" && ./gradlew "$task" -q -x lintVitalAnalyzeRelease -x lintVitalReportRelease -x lintVitalRelease)
echo "APK rebuilt with the OpoTester icon."
