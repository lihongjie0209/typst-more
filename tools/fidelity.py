"""Score and visualize paired PDFs. Pixel comparisons exclude shared whitespace."""
import argparse
import contextlib
import io
from collections import Counter, defaultdict
from itertools import zip_longest
import json
import math
from pathlib import Path

import numpy as np
import pymupdf as pdf
from PIL import Image, ImageFilter

from compare import compare, match_words, normalize

WEIGHTS = dict(text=25, position=20, pagination=15, style=10, table=10, image=10, visual=10)


def overlap(a, b):
    return 2 * sum((a & b).values()) / max(1, a.total() + b.total())


def styles(page):
    values = Counter()
    for block in page.get_text("dict", flags=pdf.TEXTFLAGS_DICT & ~pdf.TEXT_PRESERVE_IMAGES)["blocks"]:
        for line in block.get("lines", []):
            for s in line["spans"]:
                count = len(normalize(s["text"]))
                if not count:
                    continue
                for key, value in (("font", s['font'].split('+')[-1]), ("size", round(s["size"])),
                                   ("emphasis", s["flags"] & 18), ("color", s["color"])):
                    values[key, value] += count
    return values


def words(page):
    mapping = defaultdict(list)
    for x, y, _, _, token, *_ in page.get_text("words"):
        key = normalize(token)
        if key:
            mapping[key].append((x, y))
    return mapping


def grids(page):
    # Border segments are an approximation, including non-table rules.
    result = defaultdict(list)
    for drawing in page.get_drawings():
        for item in drawing['items']:
            if item[0] == "re":
                rect = item[1]
                if rect.width < 3 or rect.height < 3:
                    if rect.width > 5:
                        result["h"].append((rect.x0, rect.y0))
                    if rect.height > 5:
                        result["v"].append((rect.x0, rect.y0))
                else:
                    for p in (rect.tl, rect.bl):
                        result["h"].append(tuple(p))
                    for p in (rect.tl, rect.tr):
                        result["v"].append(tuple(p))
            elif item[0] == "l":
                a, b = item[1:3]
                if abs(a.x-b.x) < 1 or abs(a.y-b.y) < 1:
                    result["v" if abs(a.x-b.x) < 1 else "h"].append((min(a.x,b.x), min(a.y,b.y)))
    return result


def positions(left, right, tolerance=15):
    count = sum(map(len, left.values())) + sum(map(len, right.values()))
    if not count:
        return None, 0
    pairs = match_words(left, right)
    return 2 * sum(math.dist(a, b) <= tolerance for _, a, b in pairs) / count, len(pairs)


def images(page):
    return {"image": [tuple(i["bbox"]) for i in page.get_image_info()]}


def pixels(page, size):
    canvas = Image.new("RGB", size, "white")
    if page:
        pix = page.get_pixmap(matrix=pdf.Matrix(0.75, 0.75), alpha=False)
        canvas.paste(Image.frombytes("RGB", (pix.width,pix.height), pix.samples))
    return canvas


def visual(left, right, file):
    size = tuple(math.ceil(max(getattr(p.rect,k) for p in (left,right) if p)*0.75)
                 for k in ("width","height"))
    a,b = (pixels(p,size) for p in (left,right))
    if file:
        # Red is reference-only ink. Blue is conversion-only ink.
        old, new = (np.asarray(p.convert('L')) for p in (a,b))
        diff = np.stack((new, np.minimum(old,new), old), axis=2)
        diff[np.max(np.abs(np.asarray(a,dtype='int16')-np.asarray(b)),axis=2)>40,1] = 0
        Image.fromarray(diff).save(file)
    x,y = (255 - np.asarray(p.filter(ImageFilter.GaussianBlur(1.5)),dtype='float32') for p in (a,b))
    return 1 - np.abs(x-y).sum(dtype=float)/max(1.,(x+y).sum(dtype=float))


def evaluate(reference, candidate, out=None):
    rows = []
    issues = set()
    if out:
        out.mkdir(parents=True,exist_ok=True)
    for i,(a,b) in enumerate(zip_longest(reference,candidate),1):
        diff = out / f"page-{i:03}.png" if out else None
        scores = dict.fromkeys(WEIGHTS)
        errors = []
        scores["visual"] = visual(a,b,diff)
        left,right = [Counter(normalize(p.get_text())) if p else Counter() for p in (a,b)]
        missing, extra = (left-right).total(), (right-left).total()
        if missing:
            errors.append("missing-text")
        if extra:
            errors.append("extra-text")
        if not a or not b:
            errors.append("page-count")
            if b and not right and not b.get_image_info() and not b.get_drawings():
                errors.append("extra-blank")
            scores["pagination"] = 0
            scores["text"] = 0
            matched = 0
        else:
            same = max(abs(a.rect.width-b.rect.width),abs(a.rect.height-b.rect.height)) <= 0.5
            if not same:
                errors.append("paper-size")
            scores["text"] = overlap(left,right) if left or right else None
            scores["pagination"] = int(same and not missing and not extra)
            scores["style"] = overlap(styles(a),styles(b)) if left or right else None
            scores["position"], matched = positions(words(a), words(b))
            scores["table"], _ = positions(grids(a),grids(b))
            scores["image"], _ = positions(images(a),images(b),20)
        issues.update(errors)
        rows.append(dict(page=i, matched=matched, missing=missing, extra=extra,
                         issues=errors, scores={k:round(v*100,2) if v is not None else None
                                                for k,v in scores.items()}))
    scores={}
    for key in WEIGHTS:
        nums=[r["scores"][key] for r in rows if r["scores"][key] is not None]
        if nums:
            scores[key]=round(sum(nums)/len(nums),2)
    total=sum(WEIGHTS[k]*v for k,v in scores.items())/sum(WEIGHTS[k] for k in scores)
    return dict(score=round(total,2), scores=scores, issues=sorted(issues), pages=rows)


def batch(refs, converted, output, names=None, check=False):
    output.mkdir(parents=True, exist_ok=False)
    index = refs / "index.json"
    cache = json.loads(index.read_text()) if index.exists() else None
    results = {}
    sources = (refs.glob("*.pdf") if names is None else
               (refs / Path(name).with_suffix(".pdf") for name in names))
    for source in sorted(sources):
        name = source.stem
        if cache is not None and cache.get(name,{}).get("status") != "ok":
            continue
        target = converted / name / "main.pdf"
        if not target.exists():
            results[name] = dict(issues=["compile"], score=0, scores={}, pages=[])
            continue
        with pdf.open(source) as a, pdf.open(target) as b:
            results[name] = evaluate(a,b,output/name)
        if check:
            report = io.StringIO()
            with contextlib.redirect_stdout(report):
                results[name]["passed"] = compare(source, target)
            results[name]["comparison"] = report.getvalue().splitlines()
    if not results:
        raise ValueError("No reference PDFs")
    if check:
        print(sum(bool(row.get("passed")) for row in results.values()), "/", len(results), "passed")
    (output/"scores.json").write_text(json.dumps(results,ensure_ascii=False,indent=2))
    print(len(results), "documents", round(sum(v['score'] for v in results.values())/len(results),2),
          Counter(i for row in results.values() for i in row["issues"]))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for key in ("refs","converted","output"):
        parser.add_argument(key,type=Path)
    parser.add_argument("--check", action="store_true", help="report Poppler acceptance results too")
    batch(**vars(parser.parse_args()))
