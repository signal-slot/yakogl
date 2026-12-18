#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A/B verdict of AM62P glmark2 wait arms (frame ms, re-posts, pictures).

    tools/cts/am62p-wait-ab-verdict.py <arm A slice dir> <arm B slice dir> [<arm C> ...]

Each argument is a slice directory
tools/cts/log/<date>-am62p-glmark2-<sha8>[-<suffix>]/ with slice.txt,
cases.tsv and GM.console.txt. The first is arm A; every later one is judged
against it. An A/B run is one origin/main commit: arms whose sha8 differ
(directory name or slice.txt commit=) are refused, exit 2.

Per arm and per scene (terrain, shadow, refract, all scenes) it prints
  ms/frame   FrameTime of the scene's 'FPS:' line ('all' = mean over the scenes)
  reposts    'render: fence N (frame fence) not moved at 20 ms, re-posted'
             lines of the scene, per frame ('glmark2-frame:' frames)
and per arm the picture split against the am62p column of
tools/cts/glmark2-pictures.txt (common-tally.py's judge, as the board run
prints it), the GPU resets and the GL errors of the 'glmark2:' summary line.

It ends with one line per arm B..:
  ab: arm <suffix> terrain <ms> vs <ms>, reposts/frame <n> vs <n>, pictures equal|differ -> win|loss|equal
win: terrain at least 2 % faster, pictures equal to A's split, no reset or GL
error more than A's. loss: terrain more than 2 % slower, or pictures differ, or
more resets/errors. Otherwise equal. This is the numbers of one pair of runs,
not a decision: the candidate lands behind its knob after a person reads them.

Exit 0 verdicts printed, 2 refused or unreadable. Stdlib only.
"""
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SCENES = ("terrain", "shadow", "refract")
MARGIN = 0.02
COLUMN = "am62p"

FRAME_RE = re.compile(r"glmark2-frame: \[([\w-]+)\] .*?: (\d+) frames;")
REPOST_RE = re.compile(r"render: fence \d+ \(frame fence\) not moved at 20 ms, re-posted")
SUMMARY_RE = re.compile(r"glmark2: \d+x\d+, shown \w+, GPU resets (\d+), GL errors recorded (\d+)")
SLICE_RE = re.compile(r"^\d{4}-\d\d-\d\d-am62p-glmark2-([0-9a-f]{8})(?:-(.+))?$")


class Unreadable(Exception):
    pass


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), os.path.join(HERE, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError as e:
        raise Unreadable("%s: %s" % (path, e.strerror))


def parse_arm(path, ms_mod, tally):
    d = os.path.normpath(path)
    m = SLICE_RE.match(os.path.basename(d))
    if not m:
        raise Unreadable("%s: not a <date>-am62p-glmark2-<sha8>[-<suffix>] slice directory" % path)
    sha8, suffix = m.group(1), m.group(2)
    meta = read(os.path.join(d, "slice.txt"))
    read(os.path.join(d, "cases.tsv"))
    text = read(os.path.join(d, "GM.console.txt"))
    c = re.search(r"^commit=([0-9a-f]{8})", meta, re.M)
    if not c or c.group(1) != sha8:
        raise Unreadable("%s: slice.txt commit= does not match the directory's sha8 %s" % (path, sha8))
    arm = {"name": os.path.basename(d), "sha8": sha8, "label": suffix or sha8}

    rows = ms_mod.parse(text)[0]
    ms = {}
    for scene in SCENES:
        r = next((r for r in rows if r[0].startswith("[%s] " % scene) and r[1] is not None), None)
        ms[scene] = r[1] if r else None
    vals = [r[1] for r in rows if r[1] is not None]
    ms["all"] = sum(vals) / len(vals) if vals else None
    arm["ms"] = ms

    # re-post lines belong to the scene whose glmark2-frame line follows them
    reposts = {s: 0 for s in SCENES}
    frames = {s: 0 for s in SCENES}
    total_re = total_fr = 0
    pending = 0
    for line in text.replace("\r", "").split("\n"):
        if REPOST_RE.search(line):
            pending += 1
            continue
        f = FRAME_RE.search(line)
        if f:
            n = int(f.group(2))
            total_re += pending
            total_fr += n
            if f.group(1) in reposts:
                reposts[f.group(1)] += pending
                frames[f.group(1)] += n
            pending = 0
    rpf = {s: (reposts[s] / frames[s] if frames[s] else None) for s in SCENES}
    rpf["all"] = total_re / total_fr if total_fr else None
    arm["reposts"] = reposts
    arm["rpf"] = rpf

    pics = tally.glmark2_pictures(text)
    judged = tally.judge_pictures(pics, tally.read_picture_table(), COLUMN)
    if judged is None:
        raise Unreadable("%s: no glmark2-picture: lines in GM.console.txt" % path)
    arm["pic"] = tally.picture_states(judged)
    arm["scenes_judged"] = len(judged["order"])
    s = None
    for s in SUMMARY_RE.finditer(text):
        pass
    if s is None:
        raise Unreadable("%s: no 'glmark2: WxH, shown ..., GPU resets N, GL errors recorded M' line" % path)
    arm["resets"], arm["glerrors"] = int(s.group(1)), int(s.group(2))
    missing = [x for x in SCENES if ms[x] is None]
    if missing:
        raise Unreadable("%s: no FrameTime for %s" % (path, ", ".join(missing)))
    return arm


def f(v, spec="%.3f"):
    return "-" if v is None else spec % v


def split_text(p):
    return ", ".join("%s %d" % (k, p[k]) for k in sorted(p, key=lambda k: (k != "match", k))) or "none"


def verdict(a, b):
    why = []
    gain = (a["ms"]["terrain"] - b["ms"]["terrain"]) / a["ms"]["terrain"]
    same = a["pic"] == b["pic"]
    worse = b["resets"] > a["resets"] or b["glerrors"] > a["glerrors"]
    if not same or worse or gain < -MARGIN:
        v = "loss"
    elif gain >= MARGIN:
        v = "win"
    else:
        v = "equal"
    return v, same


def main(argv):
    if len(argv) < 2:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    try:
        ms_mod, tally = load("glmark2-ms"), load("common-tally")
        arms = [parse_arm(p, ms_mod, tally) for p in argv]
    except Unreadable as e:
        print("am62p-wait-ab: unreadable: %s" % e, file=sys.stderr)
        return 2
    labels = [a["label"] for a in arms]
    if len(set(a["sha8"] for a in arms)) != 1 or len(set(labels)) != len(labels):
        what = ("different sha8 (%s): an A/B run is one origin/main commit" % ", ".join(a["sha8"] for a in arms)
                if len(set(a["sha8"] for a in arms)) != 1 else "two arms with the same suffix: %s" % ", ".join(labels))
        print("am62p-wait-ab: refused: %s" % what, file=sys.stderr)
        return 2

    for i, a in enumerate(arms):
        print("arm %s (%s) %s" % ("AB"[i] if i < 2 else chr(ord("A") + i), a["label"], a["name"]))
        for s in SCENES + ("all",):
            n = a["reposts"].get(s) if s != "all" else None
            print("  %-8s ms/frame %s  reposts/frame %s%s" % (
                s, f(a["ms"][s], "%.2f"), f(a["rpf"][s], "%.3f"),
                "  (%d re-post lines)" % n if n is not None else ""))
        print("  pictures against column %s: %d scenes, %s" % (COLUMN, a["scenes_judged"], split_text(a["pic"])))
        print("  GPU resets %d, GL errors %d" % (a["resets"], a["glerrors"]))
    a = arms[0]
    for b in arms[1:]:
        v, same = verdict(a, b)
        print("ab: arm %s terrain %s vs %s, reposts/frame %s vs %s, pictures %s -> %s" % (
            b["label"], f(a["ms"]["terrain"], "%.2f"), f(b["ms"]["terrain"], "%.2f"),
            f(a["rpf"]["terrain"], "%.2f"), f(b["rpf"]["terrain"], "%.2f"),
            "equal" if same else "differ", v))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
