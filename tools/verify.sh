#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cargo test --locked
for name in demo advanced; do
  echo "$name"
  cargo run --quiet --locked -- "tests/fixtures/$name.docx" -o "$out/$name" --pdf
  python3 tools/compare.py "tests/fixtures/$name.pdf" "$out/$name/main.pdf"
done
