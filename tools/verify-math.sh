#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/edit-$(date +%s)}
mkdir -p "$(dirname "$out")"
mkdir "$out"
temp=$(powershell.exe -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')
stage=$(mktemp -d "$(wslpath -u "$temp")/typst-edit-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
cargo run --quiet --locked -- tests/fixtures/math.typ -o "$stage/math.docx"
cargo run --quiet --locked -- tests/fixtures/math-corpus.typ -o "$stage/corpus.docx"
cargo run --quiet --locked -- tests/fixtures/operators.typ -o "$stage/operators.docx"
cp tools/word-math.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-math.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/{math,edited}.{docx,pdf} "$stage/corpus.docx" "$stage"/operators* "$out"
cargo run --quiet --locked -- "$out/edited.docx" -o "$out/project" --pdf
cargo run --quiet --locked -- "$out/project/main.typ" -o "$out/roundtrip.docx"
python3 - "$out/roundtrip.docx" <<'PY'
import sys
from xml.etree import ElementTree
from zipfile import ZipFile

with ZipFile(sys.argv[1]) as package:
    doc = ElementTree.fromstring(package.read("word/document.xml"))
ns = {"m": "http://schemas.openxmlformats.org/officeDocument/2006/math"}
equations = doc.findall(".//m:oMath", ns)
if len(equations) != 5 or equations[1].findtext("m:f/m:den/m:r/m:t", namespaces=ns) != "7":
    raise SystemExit("Edited denominator lost during DOCX → Typst → DOCX")
print("Roundtrip preserved 5 equations and edited denominator")
PY
cargo run --quiet --locked -- "$out/operators-edited.docx" -o "$out/operators-project" --pdf
cargo run --quiet --locked -- "$out/operators-project/main.typ" -o "$out/operators-roundtrip.docx"
python3 - "$out/operators-roundtrip.docx" <<'PY'
import sys
from xml.etree import ElementTree
from zipfile import ZipFile

with ZipFile(sys.argv[1]) as package:
    doc = ElementTree.fromstring(package.read("word/document.xml"))
ns = {"m": "http://schemas.openxmlformats.org/officeDocument/2006/math"}
equations = doc.findall(".//m:oMath", ns)
if len(equations) != 5:
    raise SystemExit("Missing operator equations")
for index, path, expected in [
    (0, ".//m:mr[2]/m:e[2]/m:r/m:t", "9"),
    (2, "m:nary/m:sup/m:r/m:t", "k"),
    (3, "m:nary/m:sup/m:r/m:t", "1"),
    (4, "m:limLow/m:e/m:r/m:t", "lim"),
]:
    if equations[index].findtext(path, namespaces=ns) != expected:
        raise SystemExit(f"Equation {index + 1} lost {path}")
print("Roundtrip preserved matrix edits, summation, integral and limit")
PY
