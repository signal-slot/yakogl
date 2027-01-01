#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A table per scene from the glmark2 frame-series lines of a console.

usage: python3 -I tools/cts/glmark2_series.py [--keep-first] [--over MULT]
           [--tsv] console.txt [console.txt ...]

The lines are the glmark2 image's CONFIG_GLMARK2_FRAME_SERIES lines
(driver/samples/zephyr/glmark2/src/gm_frame_series.h):

    glmark2-series: NAME: intervals T stored S left out L (us: interval/wait/busy)
    glmark2-series: NAME: @F: i/w/b i/w/b ...

For each file and scene: the number of frames, the minimum, median and maximum
of each field in microseconds, the frames above MULT times the field's median
(default 1.5) and the distances between them, in frames. A frame number is the
series' index (0: the scene's first). A scene's first entry includes the
scene's start and is left out of all of that unless --keep-first is given. A
scene printed again under the same name in one file is "NAME #2", and so on.

A series line that does not read whole (cut, joined with other text, or short
of its entries) is counted per file and listed by line number, and none of its
entries are used. So is the sample's "not printed" line. "missing" counts a
scene's stored entries that no good line gave; a distance across a missing
entry may be longer than the real one. Not seen: a line cut inside the last
number of its last entry that still ends in a newline.

--tsv prints one tab-separated row per file, scene and field, after a header
row; a file without scenes is one row with "-" as its scene. "broken" is the
file's count; lists are comma-separated.

Exit 0, broken lines included; 2 on a bad argument or an unreadable file.
"""

import argparse
import re
import statistics
import sys

PREFIX = "glmark2-series:"
FIELDS = ("interval", "wait", "busy")
PER_LINE = 8
HEAD = re.compile(PREFIX + r" (.*): intervals (\d+) stored (\d+) left out (\d+)"
                  r" \(us: interval/wait/busy\)$")
DATA = re.compile(PREFIX + r" (.*): @(\d+):((?: \d+/\d+/\d+)+)$")
# a data line that lost its start
TAIL = re.compile(r": @\d+:(?: \d+/\d+/\d+)+")


class Scene:
    def __init__(self, name, stored=None, left_out=None):
        self.name = name
        self.stored = stored  # None: the first line is lost
        self.left_out = left_out
        self.lines = []  # (line number, first index, [(i, w, b)])

    def overlaps(self, first, count):
        if self.stored is not None and first + count > self.stored:
            return True
        return any(first < f + len(e) and f < first + count for _, f, e in self.lines)

    def entries(self, broken):
        """index -> (i, w, b). A line short of its entries goes to `broken`."""
        out = {}
        starts = {first for _, first, _ in self.lines}
        for number, first, ents in self.lines:
            end = first + len(ents)
            # a short line is whole when it ends the store, or when the next
            # line goes on from it (the image's line buffer was full)
            if len(ents) < PER_LINE and end != self.stored and end not in starts:
                broken.append(number)
                continue
            for k, entry in enumerate(ents):
                out[first + k] = entry
        return out


def is_series(line):
    if "glmark2-series" in line or TAIL.search(line):
        return True
    # cut inside the prefix
    at = line.rfind("glmark2-s")
    return at >= 0 and PREFIX.startswith(line[at:])


def parse(data):
    """(scenes, broken line numbers) of one console's bytes."""
    scenes, current, broken = [], {}, []
    lines = data.split(b"\n")
    unterminated = len(lines) if lines[-1] else 0
    for number, raw in enumerate(lines, 1):
        line = raw.decode("utf-8", "replace").rstrip("\r")
        if not is_series(line):
            continue
        head, body = HEAD.search(line), DATA.search(line)
        match = head or body
        # the last line of a file without its newline may be cut anywhere
        if number == unterminated or not match or "glmark2-" in match.group(1):
            broken.append(number)
            continue
        name = match.group(1)
        if head:
            current[name] = Scene(name, int(head.group(3)), int(head.group(4)))
            scenes.append(current[name])
            continue
        first = int(body.group(2))
        ents = [tuple(map(int, e.split("/"))) for e in body.group(3).split()]
        if len(ents) > PER_LINE:
            broken.append(number)
            continue
        scene = current.get(name)
        if scene is None or scene.overlaps(first, len(ents)):
            scene = current[name] = Scene(name)
            scenes.append(scene)
        scene.lines.append((number, first, ents))
    return scenes, broken


def number_text(value):
    return str(int(value)) if value == int(value) else "%.1f" % value


def summarize(data, keep_first, over):
    """([scene summaries], sorted broken line numbers) of one console."""
    scenes, broken = parse(data)
    out, seen = [], {}
    for scene in scenes:
        entries = scene.entries(broken)
        seen[scene.name] = seen.get(scene.name, 0) + 1
        name = scene.name
        if seen[name] > 1:
            name += " #%d" % seen[name]
        frames = sorted(k for k in entries if keep_first or k != 0)
        fields = []
        for column, field in enumerate(FIELDS):
            values = [entries[k][column] for k in frames]
            if not values:
                fields.append((field, None, None, None, []))
                continue
            median = statistics.median(values)
            slow = [k for k in frames if entries[k][column] > over * median]
            fields.append((field, min(values), median, max(values), slow))
        out.append({
            "name": name,
            "frames": len(frames),
            "stored": scene.stored,
            "left_out": scene.left_out,
            "missing": None if scene.stored is None else scene.stored - len(entries),
            "fields": fields,
        })
    return out, sorted(broken)


def known(value):
    return "?" if value is None else str(value)


def distances(slow):
    return [b - a for a, b in zip(slow, slow[1:])]


def print_text(path, scenes, broken, over):
    print("== %s" % path)
    where = " (line %s)" % ", ".join(map(str, broken)) if broken else ""
    print("cut or broken series lines: %d%s" % (len(broken), where))
    if not scenes:
        print("no scene with series lines")
    for s in scenes:
        print("\nscene: %s" % s["name"])
        print("  frames %d (stored %s, left out %s, missing %s)"
              % (s["frames"], known(s["stored"]), known(s["left_out"]), known(s["missing"])))
        if not s["frames"]:
            continue
        print("  %-8s %10s %10s %10s  (us)" % ("field", "min", "median", "max"))
        for field, low, median, high, _ in s["fields"]:
            print("  %-8s %10d %10s %10d" % (field, low, number_text(median), high))
        for field, _, _, _, slow in s["fields"]:
            print("  %s over %g x median: %d frames" % (field, over, len(slow)))
            if slow:
                print("    at: %s" % " ".join(map(str, slow)))
            if len(slow) > 1:
                print("    distances: %s" % " ".join(map(str, distances(slow))))


def print_tsv(path, scenes, broken):
    rows = []
    for s in scenes:
        for field, low, median, high, slow in s["fields"]:
            rows.append([s["name"], s["frames"], known(s["stored"]), known(s["left_out"]),
                         known(s["missing"]), field,
                         "-" if low is None else low,
                         "-" if median is None else number_text(median),
                         "-" if high is None else high,
                         ",".join(map(str, slow)), ",".join(map(str, distances(slow)))])
    if not rows:
        rows.append(["-"] + [""] * 10)
    for row in rows:
        cells = [path, len(broken)] + row
        print("\t".join(str(c).replace("\t", " ") for c in cells))


def main(argv):
    parser = argparse.ArgumentParser(
        prog="glmark2_series.py", description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--keep-first", action="store_true",
                        help="keep each scene's first entry")
    parser.add_argument("--over", type=float, default=1.5, metavar="MULT",
                        help="a slow frame is above MULT x the median (default 1.5)")
    parser.add_argument("--tsv", action="store_true", help="tab-separated values")
    parser.add_argument("consoles", nargs="+", metavar="console")
    args = parser.parse_args(argv)
    if not args.over > 0:
        parser.error("--over must be above 0")
    results = []
    for path in args.consoles:
        try:
            with open(path, "rb") as f:
                data = f.read()
        except OSError as e:
            print("glmark2_series.py: %s: %s" % (path, e.strerror), file=sys.stderr)
            return 2
        results.append((path, *summarize(data, args.keep_first, args.over)))
    if args.tsv:
        print("\t".join(("file", "broken", "scene", "frames", "stored", "left_out", "missing",
                         "field", "min", "median", "max", "over_frames", "distances")))
    for i, (path, scenes, broken) in enumerate(results):
        if args.tsv:
            print_tsv(path, scenes, broken)
        else:
            if i:
                print()
            print_text(path, scenes, broken, args.over)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
