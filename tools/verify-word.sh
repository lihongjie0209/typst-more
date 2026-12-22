#!/usr/bin/env bash
# Validate the cached Word PDFs and the two local Chinese reference documents.
set -euo pipefail
cd "$(dirname "$0")/.."
refs=${1:-target/word}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
if [[ -z "${TYPST_MORE_FONT_PATHS:-}" ]]; then
  winfonts=$(wslpath -u 'C:\Windows\Fonts')
  mkdir "$out/fonts"
  for font in arial{,bd,bi,i}.ttf ariblk.ttf calibri{,b,i,l,li,z}.ttf cambria.ttc cambria{b,i,z}.ttf times{,bd,bi,i}.ttf symbol.ttf msyh.ttc simsun.ttc; do
    cp "$winfonts/$font" "$out/fonts/"
  done
  export TYPST_MORE_FONT_PATHS="$out/fonts"
fi
for name in demo advanced; do
  cargo run --quiet --locked -- --word-layout --pdf "tests/fixtures/$name.docx" -o "$out/$name"
  python3 tools/compare.py --repeats "tests/fixtures/$name.pdf" "$out/$name/main.pdf"
done
python3 tools/corpus.py --word-refs "$refs" --repeats --strict --fidelity
