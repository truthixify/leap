#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

runtime="${1:?Pass the installed iOS simulator runtime identifier}"
device="${2:-com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro}"
xcodebuild -quiet -project LeapExample.xcodeproj -scheme LeapExample \
  -configuration Debug -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath .local/DerivedData build

sim=$(xcrun simctl create LeapExampleCheck "$device" "$runtime")
cleanup() {
  xcrun simctl shutdown "$sim" >/dev/null 2>&1 || true
  xcrun simctl delete "$sim"
}
trap cleanup EXIT
xcrun simctl boot "$sim"
xcrun simctl bootstatus "$sim"
app=org.example.LeapExample
xcrun simctl install "$sim" .local/DerivedData/Build/Products/Debug-iphonesimulator/LeapExample.app
file="$(xcrun simctl get_app_container "$sim" "$app" data)/Documents/samples.json"
xcrun simctl launch "$sim" "$app" --test-samples
for ((i=0; i<120; ++i)); do
  [[ -s "$file" ]] && break
  sleep 1
done
python3 - "$file" <<'PY'
import json
from pathlib import Path
import sys

rows = json.loads(Path(sys.argv[1]).read_text())
expected = [
    ("Rewrite", "Checked", "swap", ""),
    ("Wrong type", "TypeError", "", ""),
    ("Corrected", "Checked", "copy", ""),
    ("Unfinished", "Incomplete", "", ""),
    ("Unsupported tactic", "Unsupported", "", ""),
    ("Missing import", "MissingImport", "", ""),
    ("With an axiom", "Checked", "premise, conditional", "premise"),
    ("Rewrite", "Checked", "swap", ""),
]
for i, row in enumerate(rows):
    print(row)
    if row["cleared"] != "true" or (int(row["open"]) >= 0) != (i == 0):
        sys.exit("Unexpected editor or environment state")
if [(r["sample"], r["status"], r["targets"], r["assumptions"]) for r in rows] != expected:
    sys.exit("Unexpected sample result")
print("All eight revisions passed")
PY
