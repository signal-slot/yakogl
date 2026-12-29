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
  reposts    re-posts of the scene per frame ('glmark2-frame:' frames), from
             the 'render: fence N (frame fence) not moved at 20 ms, re-posted
             K kick(s) (M so far)' lines. The driver prints the first 8 and
             then every 256th, so the count is a range lo-hi: the run's
             counter M at a scene's end is at least the last printed M and
             below the next printed one (or the schedule's next). One number
             when the two meet. The verdict does not use it.
and per arm the picture split against the am62p column of
tools/cts/glmark2-pictures.txt (common-tally.py's judge, as the board run
prints it), the GPU resets and the GL errors of the 'glmark2:' summary line.

Pictures are judged per scene, arm B against arm A (not by the match counts
against the column, which change when an animated probe moves): every probe and
the mean within the table's tolerance; the probes in MOVING (animated scenes,
which move between runs of one image) are left out for those scenes. A scene
absent in an arm is "not judged". One line per scene and a summary line
"pictures arm <suffix> against A: equal N, differs N, not judged N" per arm B..;
a differs in any scene makes the pictures differ.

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
REPOST_RE = re.compile(r"render: fence \d+ \(frame fence\) not moved at 20 ms, re-posted \d+ kick\(s\) \((\d+) so far\)")
SUMMARY_RE = re.compile(r"glmark2: \d+x\d+, shown \w+, GPU resets (\d+), GL errors recorded (\d+)")
SLICE_RE = re.compile(r"^\d{4}-\d\d-\d\d-am62p-glmark2-([0-9a-f]{8})(?:-(.+))?$")


# Probes of animated scenes that move between runs of one image (the note in
# glmark2-pictures.txt, and what the landed ab slices show): the scene's frame
# at the last sample is not the same one. (scene tag, substring of the scene's
# info or "", probes, why). Such a probe is left out of the arm-to-arm
# comparison; every other probe and the mean are still compared. A scene not
# listed is judged strictly: every probe and the mean within the table's tolerance.
MOVING = (
    ("buffer", "", ("c",), "buffer: the animated column under probe c"),
    ("terrain", "", ("c", "br"), "terrain: the camera moves, probes c and br"),
    ("jellyfish", "", ("c",), "jellyfish: the animated body under probe c"),
    ("refract", "", ("c",), "refract: the animated object under probe c"),
    ("shadow", "", ("c",), "shadow: the animated object under probe c"),
    ("desktop", "effect=shadow", ("tr",), "desktop shadow: the animated window under probe tr"),
    ("conditionals", "vertex-steps=5", ("tr",), "conditionals: the animated edge under probe tr"),
)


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

    # The driver prints 'N so far' (a running counter of the whole run) on the
    # first 8 re-posts and then on every 256th only (render.rs's wait loop).
    # The count of a scene is the counter at its glmark2-frame line less the
    # counter at the previous one, known as a range: the lowest the last
    # printed N before the point, the highest the one below the next printed N
    # (or, with none after, below the next one the schedule would print).
    events = []  # ("r", N) printed re-post line, ("f", scene, frames)
    for line in text.replace("\r", "").split("\n"):
        r = REPOST_RE.search(line)
        if r:
            events.append(("r", int(r.group(1))))
            continue
        f = FRAME_RE.search(line)
        if f:
            events.append(("f", f.group(1), int(f.group(2))))
    prints = [e[1] for e in events if e[0] == "r"]
    if any(y < x for x, y in zip(prints, prints[1:])):
        raise Unreadable("%s: the re-post counter ('so far') goes down: not one run" % path)
    reposts = {s: [0, 0] for s in SCENES}
    frames = {s: 0 for s in SCENES}
    tot = [0, 0]
    tot_fr = 0
    last = 0
    prev = (0, 0)
    for i, e in enumerate(events):
        if e[0] == "r":
            last = e[1]
            continue
        nxt = next((x[1] for x in events[i + 1:] if x[0] == "r"), None)
        hi = last if last < 8 else (last // 256 + 1) * 256 - 1
        if nxt is not None:
            hi = min(hi, nxt - 1)
        lo_n, hi_n = max(0, last - prev[1]), max(0, hi - prev[0])
        prev = (last, hi)
        tot[0] += lo_n
        tot[1] += hi_n
        tot_fr += e[2]
        if e[1] in reposts:
            reposts[e[1]][0] += lo_n
            reposts[e[1]][1] += hi_n
            frames[e[1]] += e[2]
    rpf = {s: ((reposts[s][0] / frames[s], reposts[s][1] / frames[s]) if frames[s] else None) for s in SCENES}
    rpf["all"] = (tot[0] / tot_fr, tot[1] / tot_fr) if tot_fr else None
    arm["reposts"] = reposts
    arm["printed"] = len(prints)
    arm["rpf"] = rpf

    pics = tally.glmark2_pictures(text)
    judged = tally.judge_pictures(pics, tally.read_picture_table(), COLUMN)
    if judged is None:
        raise Unreadable("%s: no glmark2-picture: lines in GM.console.txt" % path)
    arm["pic"] = tally.picture_states(judged)
    arm["pictures"] = pics
    arm["tol"] = tally.read_picture_table()["tolerance"]
    arm["probes"] = tally.PICTURE_PROBES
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


def rng(v, spec="%.3f"):
    if v is None:
        return "-"
    return spec % v[0] if v[0] == v[1] else (spec + "-" + spec) % tuple(v)


def split_text(p):
    return ", ".join("%s %d" % (k, p[k]) for k in sorted(p, key=lambda k: (k != "match", k))) or "none"


def moving_of(info):
    m = re.match(r"\[([\w-]+)\] (.*)$", info)
    tag, rest = (m.group(1), m.group(2)) if m else ("", info)
    out, why = [], []
    for t, sub, probes, w in MOVING:
        if t == tag and sub in rest:
            out += [p for p in probes if p not in out]
            why.append(w)
    return out, "; ".join(why)


def judge_scene(a, b, info):
    """(state, text) of one scene, A against B: equal, differs or not judged"""
    sa, sb = a["pictures"]["scenes"], b["pictures"]["scenes"]
    if info not in sa or info not in sb:
        return "not judged", "scene missing in one arm"
    va, vb = sa[info], sb[info]
    if va is None or vb is None:
        return "not judged", "no readback in %s" % ("both arms" if va is None and vb is None else "arm A" if va is None else "arm B")
    tol = a["tol"]
    moving, why = moving_of(info)
    if va["size"] != vb["size"]:
        return "differs", "size %dx%d vs %dx%d" % (va["size"] + vb["size"])
    if va["black"] != vb["black"]:
        return "differs", "black %s vs %s" % ("yes" if va["black"] else "no", "yes" if vb["black"] else "no")
    off = []
    for p in a["probes"]:
        if p in moving:
            continue
        x, y = va["probes"][p], vb["probes"][p]
        d = max(abs(int(x[i:i + 2], 16) - int(y[i:i + 2], 16)) for i in (0, 2, 4))
        if d > tol:
            off.append("probe %s %s vs %s (off %d)" % (p, x[:6], y[:6], d))
    d = max(abs(x - y) for x, y in zip(va["mean"], vb["mean"]))
    if d > tol:
        off.append("mean %d %d %d vs %d %d %d (off %d)" % (va["mean"] + vb["mean"] + (d,)))
    if off:
        return "differs", "; ".join(off)
    if moving:
        return "equal", "stable probes and mean; probe %s left out (%s)" % (",".join(moving), why)
    return "equal", "every probe and the mean"


def judge_pictures_ab(a, b):
    """([(info, state, text)], {state: count}) over the scenes of both arms"""
    infos = list(a["pictures"]["order"]) + [i for i in b["pictures"]["order"] if i not in a["pictures"]["scenes"]]
    rows = [(i,) + judge_scene(a, b, i) for i in infos]
    counts = {}
    for r in rows:
        counts[r[1]] = counts.get(r[1], 0) + 1
    return rows, counts


def verdict(a, b):
    why = []
    gain = (a["ms"]["terrain"] - b["ms"]["terrain"]) / a["ms"]["terrain"]
    rows, counts = judge_pictures_ab(a, b)
    same = not counts.get("differs")
    worse = b["resets"] > a["resets"] or b["glerrors"] > a["glerrors"]
    if not same or worse or gain < -MARGIN:
        v = "loss"
    elif gain >= MARGIN:
        v = "win"
    else:
        v = "equal"
    return v, same, rows, counts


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
                s, f(a["ms"][s], "%.2f"), rng(a["rpf"][s]),
                "  (%s re-posts)" % rng(n, "%d") if n is not None else ""))
        print("  pictures against column %s: %d scenes, %s" % (COLUMN, a["scenes_judged"], split_text(a["pic"])))
        print("  GPU resets %d, GL errors %d" % (a["resets"], a["glerrors"]))
    a = arms[0]
    for b in arms[1:]:
        v, same, rows, counts = verdict(a, b)
        for info, state, text in rows:
            print("picture %s %s: %s (%s)" % (b["label"], info, state, text))
        print("pictures arm %s against A: equal %d, differs %d, not judged %d" % (
            b["label"], counts.get("equal", 0), counts.get("differs", 0), counts.get("not judged", 0)))
        print("ab: arm %s terrain %s vs %s, reposts/frame %s vs %s, pictures %s -> %s" % (
            b["label"], f(a["ms"]["terrain"], "%.2f"), f(b["ms"]["terrain"], "%.2f"),
            rng(a["rpf"]["terrain"], "%.2f"), rng(b["rpf"]["terrain"], "%.2f"),
            "equal" if same else "differ", v))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
