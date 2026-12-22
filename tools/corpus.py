"""Download pinned fixtures, render with LibreOffice, compare each Typst PDF."""
import argparse
import contextlib
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

from compare import compare

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target/corpus"
TOOLS = ROOT / "tools"
SOURCES = {
    "c": ("4teamwork/docxcompose", "b8bac82507786aa350178ad39bfeb9555b3f7429",
          "tests/docs", "docxcompose.zip"),
    "f": ("4teamwork/docxcompose", "b8bac82507786aa350178ad39bfeb9555b3f7429",
          "tests/docs/composed_fixture", "docxcompose.zip"),
    "t": ("elapouya/python-docx-template", "1f143fbe86c19ecb28c3205d5f4b1547c7e2d7ad",
          "tests/templates", "python-docx-template.zip"),
    "m": ("mwilliamson/python-mammoth", "99a5a90e1a27a4159e542e22104ebbf179439ef2",
          "tests/test-data", "mammoth.zip"),
    "p": ("python-openxml/python-docx", "e45454602b53e8e572b179ccf1c91093ec9f4ed7",
          "features/steps/test_files", "python.zip"),
}


def prepare(inputs, core=False):
    inputs.mkdir(parents=True, exist_ok=True)
    hashes = {name: digest for digest, name in
              (line.split() for line in (TOOLS / ("core.sha256" if core else "corpus.sha256")).read_text().splitlines())}
    for key, (repo, rev, folder, archive) in SOURCES.items():
        wanted = [n for n in hashes if n.startswith(key + "-") and not (inputs / n).exists()]
        if not wanted:
            continue
        path = CACHE / archive
        if not path.exists():
            url = f"https://codeload.github.com/{repo}/zip/{rev}"
            with tempfile.NamedTemporaryFile(dir=CACHE) as temp:
                subprocess.run(["curl", "-fsSL", "--retry", "3", "-o", temp.name, url], check=True)
                path.write_bytes(Path(temp.name).read_bytes())
        with ZipFile(path) as z:
            root = z.namelist()[0].split("/")[0]
            for name in wanted:
                data = z.read(f"{root}/{folder}/{name[2:]}")
                if sha256(data).hexdigest() != hashes[name]:
                    raise ValueError(f"Unexpected upstream content: {name}")
                (inputs / name).write_bytes(data)
    for name, digest in hashes.items():
        if sha256((inputs / name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"Bad fixture checksum: {name}")
    return list(hashes)


def word_references(refs, inputs, names):
    """Reject stale Word exports even when a PDF of the same name exists."""
    index = json.loads((refs / "index.json").read_text())
    script = (TOOLS / "word-batch.ps1").read_bytes()
    available = []
    for name in names:
        stem = Path(name).stem
        row = index.get(stem, {})
        if row.get("status") != "ok":
            continue
        pdf = refs / (stem + ".pdf")
        digest = sha256((inputs / name).read_bytes() + script).hexdigest()
        if (row.get("key") != digest or not pdf.exists() or
                row.get("pdf") != sha256(pdf.read_bytes()).hexdigest()):
            raise ValueError(f"Stale Word reference: {name}")
        available.append(name)
    if not available:
        raise ValueError("No verified Word references")
    return available


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true", help="fail even for known mismatches")
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--word-refs", type=Path, help="verified Word batch cache, enable Word layout")
    source.add_argument("--refs", type=Path, help="existing reference PDF directory, no Office invocation")
    parser.add_argument("--core", action="store_true", help="original 57 fixtures")
    parser.add_argument("--repeats", action="store_true", help="also measure repeated words")
    parser.add_argument("--fidelity", action="store_true", help="write page diffs and scores")
    args = parser.parse_args()
    inputs = CACHE / "inputs"
    names = prepare(inputs, args.core)
    run = Path(tempfile.mkdtemp(prefix="run-", dir=CACHE))
    refs = args.word_refs or args.refs or run / "refs"
    selected = names
    env = os.environ.copy()
    env.pop("TYPST_MORE_WORD_LAYOUT", None)
    if args.word_refs:
        selected = word_references(refs, inputs, names)
        expected = set((TOOLS / "word-coverage.txt").read_text().splitlines())
        missing = [name for name in names if Path(name).stem in expected and name not in selected]
        if missing:
            raise ValueError(f"Word coverage decreased: {missing}")
        print(f"Word references: {len(selected)}/{len(names)}")
        env["TYPST_MORE_WORD_LAYOUT"] = "1"
    output = run / "converted"
    if not args.refs and not args.word_refs:
        refs.mkdir()
        subprocess.run(["libreoffice", "-env:UserInstallation=" + (run / "profile").as_uri(),
                        "--headless", "--convert-to", "pdf", "--outdir", refs,
                        *(inputs / n for n in names)], check=True, timeout=300,
                       stdout=subprocess.DEVNULL)
    subprocess.run(["cargo", "run", "--locked", "--quiet", "--example", "corpus", "--",
                    inputs, output, *names], cwd=ROOT, check=True, env=env)
    errors = [name for name in names if not (output / Path(name).stem / "main.pdf").exists()]
    print(f"Compiled: {len(names)-len(errors)}/{len(names)}", errors)
    results = {}
    for name in selected:
        stem = Path(name).stem
        pdf = output / stem / "main.pdf"
        report = io.StringIO()
        with contextlib.redirect_stdout(report):
            passed = pdf.exists() and compare(refs / (stem + ".pdf"), pdf, repeats=args.repeats)
        results[stem] = {
            "compiled": pdf.exists(), "passed": passed,
            "diagnostics": (output / (stem + ".log")).read_text().splitlines(),
            "pages": report.getvalue().replace("  Word  ", "  Reference  ").splitlines(),
        }
    (run / "report.json").write_text(json.dumps(results, indent=2, ensure_ascii=False))
    if args.fidelity and args.word_refs and "p-tbl-col-props.docx" in selected:
        from check_table import check
        check(refs / "p-tbl-col-props.pdf", output / "p-tbl-col-props/main.pdf")
    if args.fidelity:
        from fidelity import batch
        batch(refs, output, run / "fidelity", selected)
    failed = {name for name, row in results.items() if not row["passed"]}
    known = set((TOOLS / "corpus-known.txt").read_text().splitlines())
    known.update((TOOLS / "expanded-known.txt").read_text().splitlines())
    if args.repeats:
        known = set((TOOLS / "repeats-known.txt").read_text().splitlines())
    if args.word_refs:
        known = set()
    known.intersection_update(results)
    print(f"{len(results)-len(failed)}/{len(results)} passed. Report: {run}/report.json")
    print("Remaining:", sorted(failed))
    print("Regressions:", sorted(failed - known))
    print("New passes:", sorted(known - failed))
    return int(bool(errors or (failed if args.strict else failed - known)))


if __name__ == "__main__":
    raise SystemExit(main())
