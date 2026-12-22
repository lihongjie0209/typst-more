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
for name in early-note continued-note; do
  cargo run --quiet --locked -- "tests/fixtures/$name.typ" -o "$stage/$name.docx"
done
if [[ -n "${2:-}" ]]; then
  cp "$2/c-aatmay.docx" "$stage/"
fi
cp tools/word-notes.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-notes.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/*.{docx,pdf} "$out"
python3 - "$out" <<'PY'
from pathlib import Path
import sys
from xml.etree import ElementTree as ET
from zipfile import ZipFile


def counts(path):
    with ZipFile(path) as archive:
        trees = [ET.fromstring(archive.read("word/" + part + ".xml"))
                 for part in ("document", "footnotes")]
    text = "".join(node.text or "" for tree in trees for node in tree.iterfind(".//{*}t"))
    discretionary = sum(len(tree.findall(".//{*}softHyphen")) for tree in trees)
    return text.count("\u00ad") + discretionary, text.count("\u200b")


for path in Path(sys.argv[1]).glob("*-edited.docx"):
    original = path.with_name(path.name.removesuffix("-edited.docx") + ".docx")
    before = counts(original)
    after = counts(path)
    if before != after:
        raise ValueError(f"{path}: special character counts changed {before} -> {after}")
    print(f"{original.name} soft hyphens {before[0]}, zero-width spaces {before[1]} retained")
PY
