"""Round-trip the pinned LibreOffice table corpus and verify cells in row order."""
import csv
from itertools import zip_longest
import xml.etree.ElementTree as ET
from zipfile import ZipFile

from lo_corpus import run

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"


def children(node, tag):
    for child in node:
        if child.tag == W + tag:
            yield child
        elif child.tag in (W + "sdt", W + "sdtContent", W + "customXml"):
            yield from children(child, tag)


def value(node, parent, tag, default):
    prop = node.find(f"{W}{parent}/{W}{tag}")
    if prop is None:
        return default
    return prop.get(W + "val", "continue" if tag == "vMerge" else "1")


def visible(node):
    if node.tag in (W + "moveFrom", W + "del"):
        return ""
    if node.tag == W + "t":
        return "".join((node.text or "").replace("\u200b", "").split())
    return "".join(map(visible, node))


def tables(doc):
    result, text = [], []
    for table in doc.iter(W + "tbl"):
        rows = []
        for row in children(table, "tr"):
            cells = []
            for cell in children(row, "tc"):
                cells.append((value(cell, "tcPr", "gridSpan", "1"),
                              value(cell, "tcPr", "vMerge", ""),
                              len(list(children(cell, "tbl")))))
                text.append(visible(cell))
            rows.append((value(row, "trPr", "gridBefore", "0"),
                         value(row, "trPr", "gridAfter", "0"),
                         value(row, "trPr", "tblHeader", "0"), cells))
        result.append(rows)
    return result, text


def read(path):
    with ZipFile(path) as package:
        return tables(ET.fromstring(package.read("word/document.xml")))


def compare(inputs, docs, names, report):
    count = cells = mismatches = failed = 0
    with report.open("w", newline="", encoding="utf-8-sig") as file:
        writer = csv.writer(file)
        writer.writerow(["document", "tables", "rows", "cells", "nested", "gridSpan",
                         "vMerge", "gridBefore", "gridAfter", "structure_ok", "text_differences"])
        for name in names:
            before, text = read(inputs / name)
            after, actual = read(docs / name)
            rows = [row for table in before for row in table]
            slots = [cell for row in rows for cell in row[-1]]
            diff = [i for i, (a, b) in enumerate(zip_longest(text, actual), 1) if a != b]
            writer.writerow([name, len(before), len(rows), len(text), sum(c[2] for c in slots),
                             sum(c[0] != "1" for c in slots), sum(bool(c[1]) for c in slots),
                             sum(int(r[0]) for r in rows), sum(int(r[1]) for r in rows),
                             before == after, " ".join(map(str, diff))])
            if before != after or diff:
                print(name, "structure", before == after, "text", diff[:10])
            count += len(before)
            cells += len(text)
            failed += before != after
            mismatches += len(diff)
    print(f"{len(names)} documents, {count} tables, {cells} cells, "
          f"{failed} structure mismatches, {mismatches} text differences")
    return count > 0 and not failed and not mismatches


if __name__ == "__main__":
    run("table", __doc__, compare)
