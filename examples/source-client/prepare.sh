#!/usr/bin/env bash
# Build immutable inputs on a Linux host with the pinned Lean and Rust toolchains.
set -euo pipefail

if [[ $# -ne 1 ]]; then
    echo "Provide a new output directory" >&2
    exit 2
fi
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
mkdir -- "$1"
out="$(cd "$1" && pwd)"
mkdir "$out/package"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT

cd "$repo/leap/lean-meta"
lake build -q
cd "$repo/leap"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --locked --bin leap-elab
driver="$(cd "$CARGO_TARGET_DIR/release" && pwd)/leap-elab"

cd "$repo/bench/term-elab/export"
[[ "$(lean --githash)" == 8ace68f13a4e75a6379035dc8cb6366221ca8c1d ]]
lake build -q
export LEAN_PATH="$(lean --print-libdir)"
.lake/build/bin/leapexport --modules="$scratch/modules" Lean
lean --run ../TermElab.lean meta "$scratch/meta" Lean
lean --run ../../file-build/ParseExport.lean "$out/package/parse.jsonl" Lean
"$driver" build-env "$scratch/modules" "$scratch/meta" "$out/package/snap"
python3 "$here/identify.py" "$out/package" >"$out/package.sha256"
cat "$out/package.sha256"
