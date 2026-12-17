#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A/B verdict of AM62P glmark2 wait arms (frame ms, re-posts, pictures).

    tools/cts/am62p-wait-ab-verdict.py <arm A slice> <arm B slice> [<arm C slice> ...]

Each argument is a slice directory tools/cts/log/<date>-am62p-glmark2-<sha8>[-<suffix>]/
with slice.txt, cases.tsv and GM.console.txt. Arm A is the first; an arm is
named by its suffix (arm A without one is "A"). An A/B run is one origin/main
commit: arms whose sha8 differ are refused (exit 2) before anything is read.

Per arm and per scene (terrain, shadow, refract, all scenes) it prints
  frame ms          'glmark2-frame: [scene] ...: N frames; us per frame: ... frame U'
                    (the 'FPS: n FrameTime: X ms' line when a scene has no frame line);
                    "all" is the mean over the scenes
  reposts/frame     'render: fence N (frame fence) not moved at 20 ms, re-posted' lines
                    that precede the scene's glmark2-frame line, over its frames
and per arm the picture split against the am62p column of
tools/cts/glmark2-pictures.txt (common-tally.py --gm-pictures, the judge the
GM row uses), the GPU resets and the GL errors ('glmark2: ... GPU resets R, GL
errors recorded E').

It ends with one line per arm B.. against A:
  ab: arm <suffix> terrain <B ms> vs <A ms>, reposts/frame <B> vs <A>, pictures equal|differ -> win|loss|equal
win: pictures equal, no more resets or GL errors than A, terrain fell by more
than 2 %. loss: pictures differ, more resets or GL errors, or terrain rose by
more than 2 %. Otherwise equal. A "win" is a host reading of one record, not a
confirmation: the confirmation run decides.

Exit 0 verdicts printed, 2 refused or unreadable. Stdlib only.
"""
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
NOISE = 0.02
SCENES = (("terrain", "[terrain] <default>"), ("shadow", "[shadow] <default>"), ("refract", "[refract] <default>"))
SLICE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}-am62p-glmark2-([0-9a-f]{8})(?:-(.+))?$")
FRAME_RE = re.compile(r"glmark2-frame: (\[\w+\] .*?): (\d+) frames; us per frame: .*?\bframe (\d+)\b")
REPOST_RE = re.compile(r"render: fence \d+ \(frame fence\) not moved at 20 ms, re-posted")
HEALTH_RE = re.compile(r"glmark2: .*GPU resets (\d+), GL errors recorded (\d+)")
PIC_RE = re.compile(r"glmark2 pictures against column (\S+): (\d+) scenes, match (\d+)((?:, [a-z-]+ \d+)*)")
PIC_SCENE_RE = re.compile(r"^scene (.+): picture ([a-z ]+) \(", re.M)


class Refused(Exception):
    pass


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), os.path.join(HERE, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def identify(path):
    path = path.rstrip("/")
    m = SLICE_RE.match(os.path.basename(path))
    if not m:
        raise Refused("%s: not a slice directory <date>-am62p-glmark2-<sha8>[-<suffix>]" % path)
    for n in ("slice.txt", "cases.tsv", "GM.console.txt"):
        if not os.path.isfile(os.path.join(path, n)):
            raise Refused("%s: no %s" % (path, n))
    commit = None
    with open(os.path.join(path, "slice.txt"), encoding="utf-8", errors="replace") as f:
        for line in f:
            if line.startswith("commit="):
                commit = line.strip()[7:]
    if commit is not None and commit[:8] != m.group(1):
        raise Refused("%s: slice.txt commit %s is not the directory's sha8 %s" % (path, commit[:8], m.group(1)))
    return path, m.group(1), m.group(2)


def pictures(console):
    r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "common-tally.py"), "--gm-pictures", console, "am62p"],
                       capture_output=True, text=True)
    if r.returncode not in (0, 1):
        raise Refused("%s: pictures not judged: %s" % (console, (r.stderr or r.stdout).strip()[:200]))
    m = PIC_RE.search(r.stdout)
    if not m:
        raise Refused("%s: no picture verdict" % console)
    split = {"match": int(m.group(3))}
    for k, v in re.findall(r"([a-z-]+) (\d+)", m.group(4)):
        split[k] = int(v)
    return split, dict(PIC_SCENE_RE.findall(r.stdout))


def parse_arm(path, sha, suffix, glmark2_ms, first):
    with open(os.path.join(path, "GM.console.txt"), encoding="utf-8", errors="replace") as f:
        text = f.read()
    d = {"label": suffix or ("A" if first else "?"), "sha": sha, "scenes": {}}
    pending = 0
    for line in text.splitlines():
        if REPOST_RE.search(line):
            pending += 1
        m = FRAME_RE.search(line)
        if m:
            frames = int(m.group(2))
            d["scenes"][m.group(1)] = {"frames": frames, "ms": int(m.group(3)) / 1000.0, "reposts": pending}
            pending = 0
    for scene, ms, _fps, _note in glmark2_ms.parse(text)[0]:
        if scene not in d["scenes"] and ms is not None:
            d["scenes"][scene] = {"frames": None, "ms": ms, "reposts": None}
    h = HEALTH_RE.findall(text)
    d["resets"], d["gl_errors"] = (int(h[-1][0]), int(h[-1][1])) if h else (None, None)
    d["pic"], d["pic_scenes"] = pictures(os.path.join(path, "GM.console.txt"))
    if not d["scenes"]:
        raise Refused("%s: no glmark2-frame or FPS lines" % path)
    return d


def agg(arm, key):
    """(ms, reposts a frame, frames) of one scene key, or of all scenes"""
    if key is None:
        rows = list(arm["scenes"].values())
        if not rows:
            return None
        ms = sum(r["ms"] for r in rows) / len(rows)
        fr = sum(r["frames"] or 0 for r in rows)
        rp = sum(r["reposts"] or 0 for r in rows)
        return ms, (rp / fr if fr else None), fr
    r = arm["scenes"].get(key)
    if r is None:
        return None
    return r["ms"], (r["reposts"] / r["frames"] if r["frames"] and r["reposts"] is not None else None), r["frames"]


def fmt(v, spec="%.3f"):
    return "-" if v is None else spec % v


def split_text(p):
    return ", ".join("%s %d" % (k, p[k]) for k in sorted(p, key=lambda k: (k != "match", k)))


def main(argv):
    if len(argv) < 2:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    try:
        ids = [identify(a) for a in argv]
        shas = sorted({i[1] for i in ids})
        if len(shas) > 1:
            raise Refused("arms are not one origin/main commit: sha8 %s (an A/B run is one commit)" % ", ".join(shas))
        names = [i[2] for i in ids]
        if len(set(names)) != len(names):
            raise Refused("two arms with the same suffix %s" % names)
        if any(n is None for n in names[1:]):
            raise Refused("arm B.. needs a suffix to be named")
        glmark2_ms = load("glmark2-ms")
        arms = [parse_arm(p, s, x, glmark2_ms, i == 0) for i, (p, s, x) in enumerate(ids)]
    except Refused as e:
        print("am62p-wait-ab: refused: %s" % e, file=sys.stderr)
        return 2

    print("commit %s, arm A %s, arms against it: %s" % (shas[0], arms[0]["label"], ", ".join(a["label"] for a in arms[1:])))
    print()
    print("| arm | scene | frame ms | reposts/frame |")
    print("|---|---|---|---|")
    for a in arms:
        for name, key in SCENES + (("all", None),):
            r = agg(a, key)
            print("| %s | %s | %s | %s |" % (a["label"], name, fmt(r and r[0]), fmt(r and r[1], "%.4f")))
    print()
    for a in arms:
        print("arm %s: pictures against column am62p: %d scenes, %s; GPU resets %s, GL errors %s" % (
            a["label"], sum(a["pic"].values()), split_text(a["pic"]), a["resets"], a["gl_errors"]))
    print()
    base = arms[0]
    for b in arms[1:]:
        ta, tb = agg(base, SCENES[0][1]), agg(b, SCENES[0][1])
        if ta is None or tb is None:
            print("am62p-wait-ab: refused: no terrain frame line in arm %s" % (b["label"] if tb is None else base["label"]),
                  file=sys.stderr)
            return 2
        equal = b["pic"] == base["pic"] and b["pic_scenes"] == base["pic_scenes"]  # split and each scene's state
        worse = (b["resets"] or 0) > (base["resets"] or 0) or (b["gl_errors"] or 0) > (base["gl_errors"] or 0)
        if not equal or worse:
            verdict = "loss"
        elif tb[0] < ta[0] * (1 - NOISE):
            verdict = "win"
        elif tb[0] > ta[0] * (1 + NOISE):
            verdict = "loss"
        else:
            verdict = "equal"
        print("ab: arm %s terrain %.3f vs %.3f, reposts/frame %s vs %s, pictures %s -> %s" % (
            b["label"], tb[0], ta[0], fmt(tb[1], "%.4f"), fmt(ta[1], "%.4f"), "equal" if equal else "differ", verdict))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
