#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/edit-$(date +%s)}
mkdir -p "$(dirname "$out")"
mkdir "$out"
temp=$(powershell.exe -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')
stage=$(mktemp -d "$(wslpath -u "$temp")/typst-edit-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
for name in header nested; do
  cargo run --quiet --locked -- "tests/fixtures/table-$name.typ" -o "$stage/$name.docx"
done
cp tools/word-tables.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-tables.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/*.{docx,pdf} "$out"
python3 - "$out/header.pdf" <<'PY'
import subprocess
import sys
pages = subprocess.check_output(["pdftotext", "-layout", sys.argv[1], "-"], text=True)
pages = [p for p in pages.split("\f") if p.strip()]
if len(pages) < 2 or any(p.count("Name") != 1 or p.count("Cost") != 1 for p in pages):
    raise SystemExit("Missing repeated table header")
if sum(p.count("Item") for p in pages) != 40 or "Tail" not in pages[-1]:
    raise SystemExit("Incorrect body rows or following paragraph")
print(f"Verified 40 rows and repeated headings across {len(pages)} Word pages")
PY
for name in header nested; do
  cargo run --quiet --locked -- "$out/$name-edited.docx" -o "$out/$name-project" --pdf
  cargo run --quiet --locked -- "$out/$name-project/main.typ" -o "$out/$name-roundtrip.docx"
done
python3 - "$out" <<'PY'
from pathlib import Path
import sys
from xml.etree import ElementTree as ET
from zipfile import ZipFile

for name, index, count in [("header", 0, 41), ("nested", 1, 2)]:
    with ZipFile(Path(sys.argv[1]) / f"{name}-roundtrip.docx") as package:
        doc = ET.fromstring(package.read("word/document.xml"))
    tables = doc.findall(".//{*}tbl")
    if len(tables) != index + 1 or tables[0].find("./{*}tr/{*}trPr/{*}tblHeader") is None:
        raise SystemExit(f"Missing {name} table or header")
    rows = tables[index].findall("./{*}tr")
    cell = rows[-1].findall("./{*}tc")[-1]
    if len(rows) != count or "".join(n.text or "" for n in cell.findall(".//{*}t")) != "75":
        raise SystemExit(f"Lost {name} cell edit")
    print(f"{name} edited cell retained through DOCX → Typst → DOCX")
PY
