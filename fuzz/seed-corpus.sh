#!/usr/bin/env sh
# Builds the seed corpus for the `read` target from the fixtures: each file
# once per format selector (first byte, see fuzz_targets/read.rs).
set -eu
cd "$(dirname "$0")"
mkdir -p corpus/read
for f in ../fixtures/*.* ../fixtures/excel/*.*; do
  case "$f" in *.json|*.md) continue ;; esac
  [ -f "$f" ] || continue
  name=$(basename "$f")
  for sel in 0 1 2 3 4 5; do
    { printf "\\$(printf '%03o' "$sel")"; cat "$f"; } > "corpus/read/$sel-$name"
  done
done

# `parts` target: each part of the templates once, prefixed with its index in
# PARTS (see fuzz_targets/parts.rs).
mkdir -p corpus/parts
i=0
for entry in \
  reference-libreoffice.xlsx:xl/worksheets/sheet1.xml \
  reference-libreoffice.xlsx:xl/sharedStrings.xml \
  reference-libreoffice.xlsx:xl/workbook.xml \
  reference-libreoffice.xlsx:xl/styles.xml \
  reference-libreoffice.xlsx:xl/_rels/workbook.xml.rels \
  reference-sheetjs.xlsb:xl/worksheets/sheet1.bin \
  reference-sheetjs.xlsb:xl/workbook.bin \
  reference-sheetjs.xlsb:xl/styles.bin \
  reference-libreoffice.ods:content.xml
do
  { printf "\\$(printf '%03o' "$i")"; unzip -p "../fixtures/${entry%%:*}" "${entry#*:}"; } > "corpus/parts/seed-$i"
  i=$((i + 1))
done
