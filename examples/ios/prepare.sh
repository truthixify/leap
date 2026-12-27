#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
: "${LEAP_SOURCE_DIR:?Set LEAP_SOURCE_DIR to the host-prepared package}"
: "${LEAP_SOURCE_DIGEST:?Set LEAP_SOURCE_DIGEST to the approved SHA-256 from the host}"
if [[ ! "$LEAP_SOURCE_DIGEST" =~ ^[0-9a-f]{64}$ ]]; then
  echo 'Expected a lowercase SHA-256 digest.' >&2
  exit 1
fi

case "${1:-both}" in
  simulator) platforms=(iphonesimulator) ;;
  device) platforms=(iphoneos) ;;
  both) platforms=(iphonesimulator iphoneos) ;;
  *) echo "Usage: bash prepare.sh [simulator|device|both]" >&2; exit 2 ;;
esac

mkdir -p .local
verify() {
  if [[ $(python3 ../source-client/identify.py "$1") != "$LEAP_SOURCE_DIGEST" ]]; then
    echo "Package digest mismatch in $1. Check the host export and the expected digest." >&2
    exit 1
  fi
}
verify "$LEAP_SOURCE_DIR"

# Copy only the inputs the loader needs. Never replace a previously staged package.
if [[ ! -e .local/LeanData ]]; then
  staging=$(mktemp -d .local/stage.XXXXXXXX)
  trap 'rm -rf -- "$staging"' EXIT
  mkdir "$staging/snap"
  cp "$LEAP_SOURCE_DIR/parse.jsonl" "$staging/"
  cp "$LEAP_SOURCE_DIR"/snap/* "$staging/snap/"
  verify "$staging"
  mv "$staging" .local/LeanData
fi
verify .local/LeanData
printf 'let expectedDigest = "%s"\n' "$LEAP_SOURCE_DIGEST" > .local/Approval.swift

export IPHONEOS_DEPLOYMENT_TARGET=17.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
for platform in "${platforms[@]}"; do
  target=aarch64-apple-ios
  if [[ "$platform" == iphonesimulator ]]; then target+=-sim; fi
  cargo build --release --locked --target "$target"
  mkdir -p ".local/$platform"
  cp "$CARGO_TARGET_DIR/$target/release/libleap_ios_example.a" ".local/$platform/"
done
