"""Cache Word PDFs for trusted local test documents via WSL interop."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile


def win(path):
    return subprocess.check_output(["wslpath", "-w", path.resolve()], text=True).strip()


def eligible(path, allow_links=False):
    with ZipFile(path) as doc:
        for name in doc.namelist():
            if "embeddings/" in name or "vbaproject" in name.lower():
                return False
            if name.endswith(".rels") and b"External" in doc.read(name):
                if not allow_links:
                    return False
                for rel in ET.fromstring(doc.read(name)):
                    if rel.get("TargetMode") == "External" and (
                        rel.get("Type") != "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                        or not rel.get("Target", "").lower().startswith(("https://", "http://", "mailto:"))
                    ):
                        return False
    return True


def render(inputs, cache, refresh=False, *, allow_links=False):
    cache.mkdir(parents=True, exist_ok=True)
    shell = ["powershell.exe", "-NoProfile"]
    temp = subprocess.check_output(shell + ["-Command", "[IO.Path]::GetTempPath()"],
                                   text=True).strip()
    root = subprocess.check_output(["wslpath", "-u", temp], text=True).strip()
    script = Path(__file__).with_name("word-batch.ps1")
    index = cache / "index.json"
    old = json.loads(index.read_text()) if index.exists() else {}
    rows, pending = {}, []
    for path in sorted(inputs.glob("*.docx")):
        digest = hashlib.sha256(path.read_bytes() + script.read_bytes()).hexdigest()
        key = path.stem
        if not eligible(path, allow_links):
            rows[key] = {"status": "skipped"}
            continue
        dest = cache / (key + ".pdf")
        prior = old.get(key, {})
        if (not refresh and prior.get("key") == digest and dest.exists()
                and prior.get("pdf") == hashlib.sha256(dest.read_bytes()).hexdigest()):
            rows[key] = prior
        else:
            pending.append((path, digest, dest))
    if pending:
        with tempfile.TemporaryDirectory(dir=root) as staging:
            directory = Path(staging)
            shutil.copyfile(script, directory / script.name)
            for path, _, _ in pending:
                shutil.copyfile(path, directory / path.name)
            subprocess.run(shell + ["-ExecutionPolicy", "Bypass", "-File",
                           win(directory / script.name), "-Directory", win(directory)],
                           check=True, timeout=1200)
            version = (directory / "version.txt").read_text().strip()
            for path, digest, dest in pending:
                raw = directory / dest.name
                if raw.exists() and raw.read_bytes().startswith(b"%PDF-"):
                    shutil.copyfile(raw, dest)
                    rows[path.stem] = {"status": "ok", "key": digest, "word": version,
                                       "pdf": hashlib.sha256(dest.read_bytes()).hexdigest()}
                else:
                    rows[path.stem] = {"status": "error"}
    index.write_text(json.dumps(rows, indent=2, sort_keys=True))
    print("rendered", len(pending), "available", sum(r["status"] == "ok" for r in rows.values()),
          "skipped", sum(r["status"] == "skipped" for r in rows.values()))
    return int(any(r["status"] == "error" for r in rows.values()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--refresh", action="store_true")
    parser.add_argument("--allow-links", action="store_true", help="permit ordinary web and mail hyperlinks in generated documents")
    args = parser.parse_args()
    raise SystemExit(render(args.inputs, args.cache, args.refresh, allow_links=args.allow_links))
