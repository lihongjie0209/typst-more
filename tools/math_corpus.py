"""Run pinned LibreOffice math DOCX through both directions, comparing OMML structure."""
import csv
import xml.etree.ElementTree as ET
from zipfile import ZipFile

from lo_corpus import run

M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"


PROPERTIES = {
    "f": {"type": "bar"},
    "d": {"begChr": "(", "sepChr": "|", "endChr": ")"},
    "nary": {"chr": "∫"},
    "acc": {"chr": "̂"},
    "groupChr": {"chr": "⏟", "pos": "bot"},
    "bar": {"pos": "bot"},
    "borderBox": dict.fromkeys(("hideTop", "hideBot", "hideLeft", "hideRight", "strikeH"), "0"),
}


def properties(node, name):
    result = {}
    for key, default in PROPERTIES.get(name, {}).items():
        child = node.find(f"{M}{name}Pr/{M}{key}")
        value = child.get(M + "val", "1") if child is not None else default
        if name == "acc" and value == "˙":
            value = "\u0307"  # Typst normalizes a spacing dot to its combining form.
        if name == "borderBox":
            value = value not in ("0", "off", "false")
        result[key] = value
    return result


def signature(node):
    """Keep ordered slots and text, ignoring run splits and formatting properties."""
    name = node.tag.split("}")[-1]
    if name.endswith("Pr"):
        return ""
    if name == "t":
        return (node.text or "").replace("\\", "\\\\").replace("<", "\\<")
    if attrs := properties(node, name):
        name += repr(attrs)
    body = "".join(map(signature, node))
    return body if name == "r" else f"<{name}>{body}</{name}>"


def equations(path):
    with ZipFile(path) as package:
        doc = ET.fromstring(package.read("word/document.xml"))
    return [signature(eq) for eq in doc.iter(M + "oMath")]


def compare(inputs, docs, names, report):
    total = matched = 0
    with report.open("w", newline="", encoding="utf-8-sig") as file:
        writer = csv.writer(file)
        writer.writerow(["document", "input", "output", "matched", "different_indices"])
        for name in names:
            before, after = equations(inputs / name), equations(docs / name)
            diff = [i+1 for i in range(max(len(before), len(after)))
                    if before[i:i+1] != after[i:i+1]]
            same = sum(a == b for a, b in zip(before, after))
            writer.writerow([name, len(before), len(after), same, " ".join(map(str, diff))])
            if diff:
                print(name, diff)
            total += max(len(before), len(after))
            matched += same
    print(f"{len(names)} documents, {matched}/{total} matching formula trees")
    return matched == total and total > 0


if __name__ == "__main__":
    run("math", __doc__, compare)
