"""Check visible boundaries of the empty two-column regression fixture."""
import sys
import pymupdf


def boundaries(path):
    with pymupdf.open(path) as doc:
        rects = [d["rect"] for d in doc[0].get_drawings()]
        return {(round((r.x0 + r.x1) / 2, 1)) for r in rects if r.width < 1 and r.height > 8}


def check(reference, converted):
    left, right = map(boundaries, (reference, converted))
    if len(left) != 3 or len(right) != 3 or any(
            abs(a - b) > 1 for a, b in zip(sorted(left), sorted(right))):
        raise ValueError(f"Unexpected table borders in pt: {sorted(left)} vs {sorted(right)}")
    print("Table borders in pt", sorted(left), sorted(right))


if __name__ == "__main__":
    check(*sys.argv[1:])
