"""Validate DOCX generated from the pinned set of 150 Typst projects."""
import argparse
import contextlib
import csv
import io
import json
import multiprocessing
from pathlib import Path
import subprocess
from zipfile import ZipFile
import xml.etree.ElementTree as ET

from compare import compare
from corpus import ROOT, TOOLS, word_references
from word_batch import render


def check_styles(archive, document):
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
    styles = ET.fromstring(archive.read("word/styles.xml"))
    defined = {node.get(w + "styleId") for node in styles.findall(w + "style")
               if node.get(w + "type") == "paragraph"}
    if "Normal" not in defined:
        raise ValueError(f"{archive.filename}: missing Normal style")
    for props in document.iter(w + "pPr"):
        outline = props.find(w + "outlineLvl")
        ref = props.find(w + "pStyle")
        if ref is None and outline is None:
            continue  # Table cells and positioning paragraphs use the default.
        expected = "Normal" if outline is None else f'Heading{int(outline.get(w + "val")) + 1}'
        if ref is None or ref.get(w + "val") != expected or expected not in defined:
            raise ValueError(f"{archive.filename}: expected paragraph style {expected}")


def check_stories(archive, document):
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
    rid = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id"
    anchors = {b.get(w + "name") for b in document.iter(w + "bookmarkStart")}
    counts = dict(headerReference=0, footerReference=0, PAGE=0, NUMPAGES=0,
                  hyperlink=0, footnoteReference=0, softHyphen=0, zeroWidthSpace=0)
    refs = [r.get(w + "id") for r in document.iter(w + "footnoteReference")]
    notes = []
    for part in archive.namelist():
        if not part.startswith(("word/document.", "word/footnotes.", "word/header", "word/footer")):
            continue
        tree = ET.fromstring(archive.read(part))
        for node in tree.iter(w + "t"):
            text = node.text or ""
            counts["softHyphen"] += text.count("\u00ad")
            counts["zeroWidthSpace"] += text.count("\u200b")
        counts["softHyphen"] += sum(1 for _ in tree.iter(w + "softHyphen"))
        relfile = "word/_rels/" + Path(part).name + ".rels"
        rels = {r.get("Id"): r for r in ET.fromstring(archive.read(relfile))} if relfile in archive.namelist() else {}
        for tag in ("headerReference", "footerReference", "hyperlink"):
            for node in tree.iter(w + tag):
                counts[tag] += 1
                if tag == "hyperlink" and node.get(w + "anchor") in anchors:
                    continue
                rel = rels.get(node.get(rid))
                kind = tag.removesuffix("Reference")
                if rel is None or not rel.get("Type", "").endswith("/" + kind):
                    raise ValueError(f"{archive.filename} {part}: missing {kind} relationship")
                if kind != "hyperlink" and "word/" + rel.get("Target") not in archive.namelist():
                    raise ValueError(f"{archive.filename}: missing {kind} part")
        for field in tree.iter(w + "fldSimple"):
            code = field.get(w + "instr", "").strip()
            if code in ("PAGE", "NUMPAGES"):
                counts[code] += 1
        notes.extend(n.get(w + "id") for n in tree.iter(w + "footnote") if not n.get(w + "type"))
    if sorted(refs) != sorted(notes) or len(set(notes)) != len(notes):
        raise ValueError(f"{archive.filename}: unpaired footnote references")
    counts["footnoteReference"] = len(refs)
    return counts


def inspect(job):
    name, project, original, candidate, docx = job
    with ZipFile(docx) as archive:
        document = ET.fromstring(archive.read("word/document.xml"))
        check_styles(archive, document)
        for part in archive.namelist():
            if part.endswith((".xml", ".rels")):
                ET.fromstring(archive.read(part))
        row = {tag: len(document.findall(".//{*}" + tag)) for tag in
               ("p", "br", "t", "pStyle", "outlineLvl", "numPr", "tbl", "tc", "gridSpan", "vMerge", "imagedata")}
        row.update(check_stories(archive, document))
    for key, ref in [("typst", project / "main.pdf"), ("original_word", original)]:
        if ref is None:
            continue
        log = io.StringIO()
        with contextlib.redirect_stdout(log):
            row[key] = compare(ref, candidate, repeats=True)
        row[key + "_detail"] = [s for s in log.getvalue().splitlines() if s.startswith("第 ")]
    return name, row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("projects", type=Path, help="converted directory of a Word-layout run")
    parser.add_argument("original", type=Path, help="reference Word PDF cache")
    parser.add_argument("output", type=Path, help="new run directory")
    parser.add_argument("--check-only", action="store_true", help="reuse DOCX and Word exports")
    parser.add_argument("--strict", action="store_true", help="require both comparisons for every available reference")
    args = parser.parse_args()
    names = [s.split()[1] for s in (TOOLS / "corpus.sha256").read_text().splitlines()]
    coverage = set((TOOLS / "word-coverage.txt").read_text().splitlines())
    projects = args.projects.resolve()
    out = args.output.resolve()
    docs, cache = out / "docx", out / "word"
    for name in names:
        for part in ("main.typ", "main.pdf"):
            path = projects / Path(name).stem / part
            if not path.is_file():
                raise FileNotFoundError(path)
    if not args.check_only:
        out.mkdir(parents=True)
        subprocess.run(["cargo", "run", "--locked", "-q", "--example", "reverse",
                        "--", projects, docs], cwd=ROOT, check=True)
        if render(docs, cache, allow_links=True):
            raise RuntimeError("Word export failed, see word/index.json")
    if word_references(cache, docs, names) != names:
        raise ValueError("Incomplete Word export of regenerated DOCX")
    jobs = []
    for name in names:
        stem = Path(name).stem
        original = args.original / (stem + ".pdf") if stem in coverage else None
        jobs.append((stem, projects / stem, original, cache / (stem + ".pdf"), docs / name))
    with multiprocessing.Pool(4) as workers:
        report = dict(workers.map(inspect, jobs))
    (out / "comparison.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    keys = ["document", "typst", "original_word", "p", "br", "t", "pStyle", "outlineLvl", "numPr", "tbl",
            "tc", "gridSpan", "vMerge", "imagedata", "headerReference", "footerReference", "PAGE", "NUMPAGES",
            "hyperlink", "footnoteReference", "softHyphen", "zeroWidthSpace"]
    with (out / "results.csv").open("w", encoding="utf-8-sig", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=keys, extrasaction="ignore")
        writer.writeheader()
        for name, row in report.items():
            writer.writerow(dict(document=name, **row))
    failed = False
    for key in ("typst", "original_word"):
        count = sum(key in row for row in report.values())
        missing = [k for k, v in report.items() if v.get(key) is False]
        print(key, count-len(missing), "/", count, "failed", missing)
        failed |= bool(missing)
    return int(args.strict and failed)


if __name__ == "__main__":
    raise SystemExit(main())
