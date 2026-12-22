#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/edit-$(date +%s)}
mkdir -p "$(dirname "$out")"
mkdir "$out"
temp=$(powershell.exe -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')
stage=$(mktemp -d "$(wslpath -u "$temp")/typst-edit-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
if [[ -z "${TYPST_MORE_FONT_PATHS:-}" ]]; then
  mkdir "$stage/fonts"
  cp "$(wslpath -u 'C:\Windows\Fonts\calibri.ttf')" "$(wslpath -u 'C:\Windows\Fonts\calibrib.ttf')" "$stage/fonts/"
  export TYPST_MORE_FONT_PATHS="$stage/fonts"
fi
cargo run --quiet --locked -- tests/fixtures/native.typ -o "$stage/native.docx"
cargo run --quiet --locked -- tests/fixtures/variants.typ -o "$stage/variants.docx"
cp tools/word-native.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-native.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/{native,changed,variants}.{docx,pdf} "$out"
pdftotext -layout "$out/changed.pdf" "$out/changed.txt"
python3 - "$out/changed.txt" <<'PY'
import sys
from pathlib import Path
pages = Path(sys.argv[1]).read_text().split("\f")
pages = [" ".join(page.split()) for page in pages if page.strip()]
assert len(pages) == 3, pages
for i, page in enumerate(pages, 1):
    assert f"Sheet {i} of 3" in page, page
    assert "Edited report" in page, page
variants = Path(sys.argv[1]).with_name("variants.pdf")
import subprocess
text = subprocess.check_output(["pdftotext", "-layout", variants, "-"], text=True)
pages = [" ".join(p.split()) for p in text.split("\f") if p.strip()]
assert len(pages) == 3, pages
for i, label in enumerate(["Cover", "Even", "Odd"], 1):
    assert pages[i-1].startswith(label) and pages[i-1].replace(" ", "").endswith(f"{i}/3"), pages
print("First, even and odd variants OK")
print("All inherited headers and PAGE/NUMPAGES fields updated")
PY
