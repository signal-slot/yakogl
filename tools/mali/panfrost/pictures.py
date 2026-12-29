#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Compare the pictures pf_app drew with those mesa_app drew.

    python3 -I pictures.py OURS MESA [--sheet FILE.png] [--tsv FILE.tsv] [--size N]
        OURS and MESA are directories a `run` of the two programs wrote. For
        each picture: the largest difference per channel (R G B A) and the
        number of pixels with a channel more than 2 of 255 apart. The sheet
        has a row per picture: ours, Mesa's, the difference times 16.
    python3 -I pictures.py --one DIR [--sheet FILE.png] [--size N]
        A sheet of one run alone.

README.md, "Pictures". Needs numpy and Pillow. Exit: 0 every picture is in
both runs, from the same inputs, with no pixel over 2; 1 otherwise; 2 usage.
The inputs' hash is each run's own (results.tsv): two different ones mean
that the programs were not built from the same scenes, and their difference
says nothing about the GL.
"""

import argparse
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

LIMIT = 2
SIZE = 512


def results(run):
    """{picture: {column: value}} of a run's results.tsv."""
    with open(os.path.join(run, "results.tsv"), encoding="utf-8") as f:
        rows = [line.rstrip("\n").split("\t") for line in f]
    return {r[0]: dict(zip(rows[0], r)) for r in rows[1:]}


def renderer(run):
    try:
        with open(os.path.join(run, "run.txt"), encoding="utf-8") as f:
            return " / ".join(f.read().split("\n")).strip(" /")
    except OSError:
        return "(no run.txt)"


def picture(run, name):
    """The RGBA pixels, or None when the picture was not drawn."""
    try:
        with Image.open(os.path.join(run, name + ".ppm")) as i:
            rgb = np.asarray(i.convert("RGB"))
    except OSError:
        return None
    alpha = np.full(rgb.shape[:2], 255, np.uint8)
    path = os.path.join(run, name + ".a.pgm")
    if os.path.exists(path):
        with Image.open(path) as i:
            alpha = np.asarray(i.convert("L"))
    return np.dstack([rgb, alpha])


def compare(a, b):
    """(largest difference per channel, pixels over LIMIT)."""
    d = np.abs(a.astype(np.int16) - b.astype(np.int16))
    return [int(v) for v in d.reshape(-1, 4).max(axis=0)], int((d.max(axis=2) > LIMIT).sum())


def cell(px, size, words):
    if px is None:
        i = Image.new("RGB", (size, size), (60, 20, 20))
        ImageDraw.Draw(i).multiline_text((8, size // 2 - 20), words, fill=(255, 200, 190))
        return i
    return Image.fromarray(px[:, :, :3]).resize((size, size), Image.Resampling.LANCZOS)


def sheet(cells, columns, size, path):
    """cells: [(caption, image)], row by row."""
    band = 18
    rows = -(-len(cells) // columns)
    s = Image.new("RGB", (columns * (size + 4) + 4, rows * (size + band + 4) + 4), (30, 32, 38))
    d = ImageDraw.Draw(s)
    for k, (caption, image) in enumerate(cells):
        x, y = 4 + k % columns * (size + 4), 4 + k // columns * (size + band + 4)
        d.text((x + 2, y + 3), caption, fill=(255, 220, 140))
        s.paste(image, (x, y + band))
    s.save(path)


def wrap(text, n=34):
    return "\n".join(text[i:i + n] for i in range(0, min(len(text), 8 * n), n))


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("runs", nargs="+", metavar="DIR")
    p.add_argument("--one", action="store_true")
    p.add_argument("--sheet")
    p.add_argument("--tsv")
    p.add_argument("--size", type=int, default=256)
    a = p.parse_args()
    if len(a.runs) != (1 if a.one else 2):
        p.error("one directory with --one, else two: ours and Mesa's")
    tables = [results(r) for r in a.runs]
    for r in a.runs:
        print(f"{r}: {renderer(r)}")
    names = sorted(set().union(*tables))
    cells, lines, bad = [], [], 0
    for n in names:
        rows = [t.get(n, {"status": "not run", "detail": "", "inputs": "-"}) for t in tables]
        px = [picture(r, n) for r in a.runs]
        tiles = [cell(i, a.size, wrap(f"{w['status']}: {w['detail']}")) for i, w in zip(px, rows)]
        said = [w["status"] for w in rows]
        if a.one:
            cells.append((f"{n} {said[0]}", tiles[0]))
            continue
        if any(i is None for i in px):
            verdict, most, over, diff = "no picture", ["-"] * 4, "-", None
        else:
            most, over = compare(*px)
            verdict = "same" if max(most) == 0 else "close" if over == 0 else "differs"
            d = np.abs(px[0].astype(np.int16) - px[1].astype(np.int16)).max(axis=2)
            diff = np.dstack([np.minimum(d * 16, 255).astype(np.uint8)] * 4)
            if rows[0]["inputs"] != rows[1]["inputs"]:
                verdict = "OTHER INPUTS"
        bad += verdict not in ("same", "close")
        lines.append([n, verdict, *map(str, most), str(over), *said, rows[0]["draw_ms"] if "draw_ms" in rows[0] else "-",
                      rows[1]["draw_ms"] if "draw_ms" in rows[1] else "-"])
        cells += [
            (f"{n} ours: {said[0]}", tiles[0]),
            (f"Mesa: {said[1]}", tiles[1]),
            (f"x16  max {'/'.join(map(str, most))}  over {over}", cell(diff, a.size, "no difference to show")),
        ]
    head = ["picture", "verdict", "max_r", "max_g", "max_b", "max_a", "over2", "ours", "mesa", "ours_draw_ms", "mesa_draw_ms"]
    if not a.one:
        for w in [head, *lines]:
            print("  ".join(v.ljust(12 if i < 2 else 6) for i, v in enumerate(w)))
        print(f"{len(names) - bad} of {len(names)} pictures within {LIMIT} of 255")
        if a.tsv:
            with open(a.tsv, "w", encoding="utf-8") as f:
                f.writelines("\t".join(w) + "\n" for w in [head, *lines])
    if a.sheet:
        sheet(cells, 8 if a.one else 6, a.size, a.sheet)
        print(f"sheet: {a.sheet}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
