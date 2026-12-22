"""Shared downloader and Word → Typst → Word runner for LibreOffice test data."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
REV = "31445f4fa9a527ad954063e0a1fa3a4dc72a241b"
BASE = f"https://raw.githubusercontent.com/LibreOffice/core/{REV}/sw/qa/extras/ooxmlexport/data/"


def run(kind, description, compare):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cache", type=Path, default=ROOT / f"target/lo-{kind}-input")
    args = parser.parse_args()
    cache, out = args.cache.resolve(), args.out.resolve()
    cache.mkdir(parents=True, exist_ok=True)
    names = []
    for line in Path(__file__).with_name(f"{kind}-corpus.sha256").read_text().splitlines():
        digest, name = line.split()
        path = cache / name
        if not path.exists():
            data = subprocess.check_output(["curl", "-fsSL", "--retry", "3", BASE + name])
            if hashlib.sha256(data).hexdigest() != digest:
                raise ValueError(f"download mismatch: {name}")
            path.write_bytes(data)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"cache mismatch: {name}")
        names.append(name)
    out.mkdir(parents=True)
    projects, docs = out / "typ", out / "docx"
    cargo = ["cargo", "run", "--quiet", "--locked", "--example"]
    subprocess.run([*cargo, "corpus", "--", cache, projects, *names],
                   cwd=ROOT, check=True, env=dict(os.environ, TYPST_MORE_WORD_LAYOUT="1"))
    for name in names:
        if not (projects / Path(name).stem / "main.pdf").is_file():
            raise ValueError((projects / Path(name).with_suffix(".log")).read_text())
    subprocess.run([*cargo, "reverse", "--", projects, docs], cwd=ROOT, check=True)
    if not compare(cache, docs, names, out / "results.csv"):
        raise SystemExit(1)
