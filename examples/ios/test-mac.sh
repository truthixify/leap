#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
out="${1:?Pass a new directory for results}"
test -f .local/Approval.swift && test -d .local/LeanData || {
  echo "Run prepare.sh first." >&2
  exit 1
}
mkdir "$out"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --locked
xcrun swiftc -parse-as-library -swift-version 6 -O -Xlinker -dead_strip -target arm64-apple-macos14.0 \
  -import-objc-header LeapExample.h Editor.swift MeasurementRun.swift MeasureMac.swift \
  .local/Approval.swift "$CARGO_TARGET_DIR/release/libleap_ios_example.a" \
  -o .local/MeasureMac
for i in {1..5}; do
  .local/MeasureMac --measure "$i" > "$out/trial-$i.json"
done
python3 summarize.py "$out"/trial-*.json
