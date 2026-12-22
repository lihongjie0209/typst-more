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
cargo run --quiet --locked -- tests/fixtures/reflow.typ -o "$stage/reflow.docx"
cp tools/word-edit.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-edit.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/{reflow.docx,edited.docx,before.pdf,after.pdf} "$out"
cargo run --quiet --locked -- tests/fixtures/styles.typ -o "$stage/styles.docx"
cp tools/word-styles.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-styles.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/{styles.docx,restyled.docx,original-styles.pdf,restyled.pdf} "$out"
cargo run --quiet --locked -- tests/fixtures/cross-page.typ -o "$stage/cross-page.docx"
cp tools/word-cross-page.ps1 "$stage"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-cross-page.ps1")" -Directory "$(wslpath -w "$stage")"
cp "$stage"/{cross-page,expanded,restored}.{docx,pdf} "$out"

# Repeat the edit after the Word-saved copy has gone through both converters.
mkdir "$stage/roundtrip"
cargo run --quiet --locked -- "$stage/restored.docx" --word-layout -o "$out/project"
cargo run --quiet --locked -- "$out/project/main.typ" -o "$stage/roundtrip/cross-page.docx"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(wslpath -w "$stage/word-cross-page.ps1")" -Directory "$(wslpath -w "$stage/roundtrip")"
cp -r "$stage/roundtrip" "$out/"
