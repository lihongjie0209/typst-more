"""Compare a Word reference PDF with a Typst PDF using Poppler."""
import argparse
from collections import Counter, defaultdict
from difflib import SequenceMatcher
from itertools import zip_longest
import math
from pathlib import Path
import statistics
import subprocess
import unicodedata
import xml.etree.ElementTree as ET


def run(*args):
    return subprocess.check_output(args, encoding="utf-8")


def normalize(text):
    return "".join(unicodedata.normalize("NFKC", text).split())


def pages(path):
    lines = run("pdftotext", "-layout", path, "-").split("\f")
    boxes = ET.fromstring(run("pdftotext", "-bbox", path, "-"))
    images = Counter()
    for line in run("pdfimages", "-list", path).splitlines():
        fields = line.split()
        if len(fields) > 2 and fields[2] == "image":
            images[int(fields[0])] += 1
    for i, page in enumerate(boxes.findall(".//{*}page"), 1):
        words = defaultdict(list)
        for word in page.findall(".//{*}word"):
            words[normalize(word.text or "")].append(
                (float(word.get("xMin")), float(word.get("yMin"))))
        yield (float(page.get("width")), float(page.get("height"))), normalize(lines[i-1]), words, images[i]


def match_words(reference, candidate):
    """One-to-one nearest matches for equal text, independent of extraction order."""
    matches = []
    for key in sorted(reference.keys() & candidate.keys()):
        if not key:
            continue
        left, right = reference[key], candidate[key]
        if len(left)*len(right) > 65536:
            # Bound memory on exceptionally dense pages.
            order = lambda p: (round(p[1]/4), p[0])
            matches.extend((key, x, y) for x, y in zip(sorted(left, key=order), sorted(right, key=order)))
            continue
        edges = sorted((math.dist(x,y), i,j) for i,x in enumerate(left) for j,y in enumerate(right))
        used_left, used_right = set(), set()
        for _, i, j in edges:
            if i not in used_left and j not in used_right:
                matches.append((key,left[i],right[j]))
                used_left.add(i)
                used_right.add(j)
    return matches


def compare(reference, candidate, *, repeats=False):
    ok = True
    for i, (a, b) in enumerate(zip_longest(pages(reference), pages(candidate)), 1):
        if a is None or b is None:
            print(f"第 {i} 页多出或缺失")
            ok = False
            continue
        size, text, words, images = a
        other_size, other_text, other_words, other_images = b
        missing = Counter(text) - Counter(other_text)
        extra = Counter(other_text) - Counter(text)
        ratio = SequenceMatcher(None, text, other_text, autojunk=False).ratio()
        offsets = [(math.dist(x,y),key) for key,x,y in match_words(words, other_words)
                   if repeats or len(words[key]) == len(other_words[key]) == 1]
        mode = "匹配词" if repeats else "唯一词"
        median = statistics.median(x[0] for x in offsets) if offsets else math.inf
        worst, token = max(offsets, default=(math.inf, "无匹配"))
        passed = (max(abs(x-y) for x, y in zip(size, other_size)) <= 0.5
                  and images == other_images and not missing and not extra
                  and ratio >= 0.95 and (not text or (median <= 15 and worst <= 30)))
        ok &= passed
        print(f"第 {i} 页 {'通过' if passed else '未通过'}，纸张 {size} / {other_size}，"
              f"图片 {images} / {other_images}，缺字 {missing.total()}，多字 {extra.total()}，"
              f"顺序相似度 {ratio:.2%}，{len(offsets)} 个{mode}偏移中位数 {median:.2f} pt，最大 {worst:.2f} pt（{token}）")
        if text != other_text:
            print("  Word ", text)
            print("  Typst", other_text)
    return ok


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("word_pdf", type=Path)
    parser.add_argument("typst_pdf", type=Path)
    parser.add_argument("--repeats", action="store_true")
    args = parser.parse_args()
    raise SystemExit(0 if compare(args.word_pdf, args.typst_pdf, repeats=args.repeats) else 1)
