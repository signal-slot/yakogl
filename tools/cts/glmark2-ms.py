#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Per-scene ms a frame from a glmark2-es2 board console log, as a Markdown table.

    tools/cts/glmark2-ms.py <console log>             the table
    tools/cts/glmark2-ms.py --cells <console log>     terrain/shadow/refract cells of a result

The log has (driver/docs/glmark2.md, section 1), per scene, upstream's line

    [<scene>] <options>: FPS: <n> FrameTime: <ms> ms     (or "Set up failed" / "Unsupported")

each optionally behind a console timestamp (or cut in two by a library log
line after the scene prefix, the result then on a line of its own), then glmark2's `glmark2 Score: <n>`
banner and the sample's `glmark2: score <n>: <r> scenes ran, <f> failed,
<u> unsupported` line. The table has one row per scene (scene string,
FrameTime ms, FPS) and the final score. `--cells` prints
`terrain 178.86 ms (6 FPS), shadow ..., refract ...`: figures in ms a frame,
never fps alone.

Exit 0: parsed. 1: a scene line damaged (cut off, FPS without FrameTime), a
later pass of a scene that ran where the first did not (or the reverse), a GPU
hang no scene's result covers, a list entry that started (`glmark2-mem: entry
N before setup`, `entry N arm=off before setup`) and printed no result, the
ran count of a summary line (of an A/B image, of each arm's line) disagreeing
with the passes read, no score, or (with --cells) a requested scene without a
time. 2: no glmark2 output in the log. Stdlib only.

The FPS line of a pass whose GPU work was reset or lost says nothing about
it: its time holds the wait for the hung job. A list may name a scene more
than once (each such line is a pass; the scene's row is the first, and the
summary line's ran count is compared with the passes that have a time). When any
pass of a scene hung, the table prints the hang (the pass, the fence) in the
place of its time and --cells gives no cells if it is one of the three. A
caller can ask parse() for the hangs of each scene (slices.py cases does).
"""
import re
import sys

CELL_SCENES = ("terrain", "shadow", "refract")

RESULT_RE = re.compile(r"(?:^|\s)(\[[\w-]+\] .*?): (FPS: .*|Set up failed.*|Unsupported.*)$")
GOOD_RE = re.compile(r"FPS: (\d+) FrameTime: (\d+(?:\.\d+)?) ms\s*$")
# The sample's line at the start of a list entry names no scene: "entry N
# before setup", or "entry N arm=off before setup" in an A/B image
# (driver/samples/zephyr/glmark2/src/main.cpp, print_mem). A scene between the
# number and the words is read too.
START_RE = re.compile(r"glmark2-mem: entry (\d+) (?:(\[[\w-]+\] .*?): )?(?:arm=\w+ )?before setup")
ARM_RE = re.compile(r"glmark2: (arm=\w+): score \d+, ran (\d+), failed \d+, unsupported \d+")
SCORE_RE = re.compile(r"glmark2 Score: (\d+)")
SUMMARY_RE = re.compile(r"glmark2: score (\d+): (\d+) scenes ran, (\d+) failed, (\d+) unsupported")
# A scene's line cut in two by a library log line printed between glmark2's
# scene prefix and its result (the first kick of a new render target logs
# its HWRT on the AM62P, the Mali back end's arena and depth/stencil lines on
# the i.MX95): "[shadow] <default>:I: render: ..." and, lines later,
# " FPS: 95 FrameTime: 10.636 ms" on its own. Which library printed the
# interrupting line does not matter, and no list of logger names is kept:
# the prefix is read by glmark2's own scene grammar. A scene string is
# "[name] <default>" or "[name] key=value:key=value..." (a value has no
# colon and no space), so the longest such string followed by a colon that
# does not start one more key=value is the scene; whatever follows is the
# interrupting line ("I: render: ...", "mali arena ...", "W: ..."). The bare
# result line, with nothing but a console timestamp before it, completes it.
# A header-only line "[scene] opts:" (the X2) is a prefix by itself.
SCENE = r"\[[\w-]+\] (?:<default>|[\w-]+=[^:\s]*(?::[\w-]+=[^:\s]*)*)"
PREFIX_RE = re.compile(r"(?:^|\s)(%s):(?![\w-]+=)" % SCENE)
# A later pass of a scene is cut the same way, but "glmark2-frame: [scene] ..."
# and its like name a scene already seen too: only a prefix at the start of
# the line (behind a console timestamp at most, "12:00:01" or ISO 8601 as
# "2026-12-06T22:04:41.697+09:00") opens a further pass.
PASS_PREFIX_RE = re.compile(r"^(?:\d[\d:.TZ+-]*)?\s*(%s):(?![\w-]+=)" % SCENE)
BARE_RE = re.compile(r"^(?:\S+ )?\s*(FPS: .*|Set up failed.*|Unsupported.*)$")
# The lines of a hung, reset or lost GPU job, as the back ends print them in
# the consoles under tools/cts/log/: (is a GPU reset, the words a detail
# quotes). Vivante (the fence wait and its recovery), V3D, PowerVR (no reset:
# the kick is given up, or the render service stops) and, from any back end,
# the library's report of lost work.
HANG_RES = (
    (False, re.compile(r"\bfence \d+ did not complete in \d+ ms(?: \(completed \d+\))?")),
    (True, re.compile(r"\brecover: GPU reset and re-initialised \(reset \d+\)")),
    (True, re.compile(r"\bosal\(v3d\d*\): job \d+: GPU reset \(recovery \d+\)")),
    (False, re.compile(r"\byakogl/v3d\d*: job \d+ did not complete \(-\d+\)")),
    (False, re.compile(r"\bpvr_backend: kick \d+ did not complete \(-\d+\)")),
    (False, re.compile(r"\brender: stopped: [^;]*")),
    (False, re.compile(r"\brender: fence \d+ \([^)]*\) cannot complete")),
    (False, re.compile(r"\byakogl: GPU work lost: backend [^;]*")),
)
# the sample's count of GPU resets of the whole run (either summary line form)
RESETS_RE = re.compile(r"glmark2: .*\bGPU resets (\d+)")


def hang_words(found):
    """the first line of each kind, in the order printed, and how many more"""
    first = {}
    for kind, _reset, words in found:
        first.setdefault(kind, words)
    more = len(found) - len(first)
    return "; ".join(first.values()) + (" (+%d more such lines)" % more if more else "")


def scene_hang_detail(hung, passes):
    """hung: [(pass, list entry or None, lines)] of one scene; passes: how many
    it had. A scene with one pass names neither."""
    if passes == 1:
        return "GPU hang: " + hang_words(hung[0][2])
    return "GPU hang in %d of %d passes: " % (len(hung), passes) + "; ".join(
        "pass %d%s: %s" % (n, "" if entry is None else " (entry %s)" % entry, hang_words(found))
        for n, entry, found in hung)


def parse(text, hangs=None):
    """-> (rows [(scene, ms, fps, note)], started scenes, score, summary, problems)

    started has the scenes a "before setup" line names; the sample's names none.

    With a dict as hangs, it gets {scene: detail} for every scene during a pass
    of which the GPU hung: the lines after the previous result up to that
    pass's own, or for a pass with no result line up to the next entry (when
    its scene's prefix was printed). A hang no scene's result covers, and a run
    that counts more GPU resets than the scenes show, are added to the
    problems."""
    rows, started, problems = [], [], []
    held = []  # hang lines since the last result line: (kind, is a reset, words)
    resets_shown = resets_counted = 0
    score = summary = None
    timed = 0  # passes with a time since the last summary or arm line
    arm_ran = None  # the ran count of the last arm's line
    seen = set()
    first = {}  # scene: did its first pass run
    passes, hung = {}, {}  # scene: how many passes, [(pass, entry, hang lines)]
    entry = last = None  # list entry, last result
    opened = None  # (list entry, scene or None) of an entry without its result yet
    pending = None  # a started scene whose prefix was seen, its result not yet

    def no_result():
        """the open entry is over and printed no result: a hang since the
        last result was its, not the next scene's"""
        nonlocal opened, pending, held, resets_shown
        if opened is None:
            return
        number, scene = opened
        scene = scene or pending
        where = "%s (entry %s)" % (scene, number) if scene else "entry %s" % number
        if held:
            problems.append("GPU hang: %s in %s, which printed no result" % (hang_words(held), where))
            if scene:
                passes[scene] = passes.get(scene, 0) + 1
                hung.setdefault(scene, []).append((passes[scene], number, held))
                resets_shown += sum(reset for _kind, reset, _words in held)
            held = []
        else:
            problems.append("pass without a result line: %s" % where)
        opened = pending = None

    for line in text.splitlines():
        m = START_RE.search(line)
        if m:
            no_result()
            entry, pending = m.group(1), None
            opened = (entry, m.group(2))
            if m.group(2):
                started.append(m.group(2))
            continue
        if hangs is not None:
            for kind, (reset, rx) in enumerate(HANG_RES):
                m = rx.search(line)
                if m:
                    held.append((kind, reset, m.group(0).strip()))
                    break
            m = RESETS_RE.search(line)
            if m:
                resets_counted = max(resets_counted, int(m.group(1)))
        m = ARM_RE.search(line)
        if m:
            no_result()
            arm_ran = int(m.group(2))
            if arm_ran != timed:
                problems.append("%s says %d scenes ran, %d result lines read" % (m.group(1), arm_ran, timed))
            timed = 0
            continue
        m = SCORE_RE.search(line)
        if m:
            no_result()
            score = int(m.group(1))
            continue
        m = SUMMARY_RE.search(line)
        if m:
            no_result()
            found = tuple(int(g) for g in m.groups())
            # an A/B image's summary is its last arm's; the sample prints a
            # run's line once more in its closing block (no pass in between)
            read = timed if arm_ran is None else arm_ran
            if found[1] != read and not (found == summary and timed == 0 and arm_ran is None):
                problems.append("summary says %d scenes ran, %d result lines read" % (found[1], read))
            summary, timed, arm_ran = found, 0, None
            if score is None:
                score = summary[0]
            continue
        m = RESULT_RE.search(line)
        if m:
            scene, rest = m.group(1), m.group(2)
            pending = None
        elif pending is not None and BARE_RE.search(line):
            scene, rest = pending, BARE_RE.search(line).group(1)
            pending = None
        else:
            p = PREFIX_RE.search(line)
            if p and p.group(1) in seen:
                p = PASS_PREFIX_RE.search(line)
            if p:
                pending = p.group(1)
            continue
        # a knob A/B image prints upstream's line once more (its time rounded
        # from the same stats, so not always to the same digits): not another pass
        if "glmark2-result: " in line and last == scene and opened is None:
            continue
        opened, last = None, scene
        passes[scene] = passes.get(scene, 0) + 1
        if held:
            hung.setdefault(scene, []).append((passes[scene], entry, held))
            resets_shown += sum(reset for _kind, reset, _words in held)
            held = []
        ran = rest.startswith("FPS:")
        g = GOOD_RE.match(rest) if ran else None
        if g:
            timed += 1
        elif ran:
            problems.append("damaged scene line: %s" % line.strip())
        if scene in seen:
            if ran != first[scene]:
                problems.append("pass %d of %s %s, its first pass did %s"
                                % (passes[scene], scene, "ran" if ran else "did not run", "not" if ran else "run"))
            continue
        seen.add(scene)
        first[scene] = ran
        if g:
            rows.append((scene, float(g.group(2)), int(g.group(1)), None))
        elif ran:
            rows.append((scene, None, None, "damaged"))
        else:
            rows.append((scene, None, None, rest.split(":")[0].strip().lower()))
    no_result()
    for scene, of_scene in hung.items():
        hangs[scene] = scene_hang_detail(of_scene, passes[scene])
    if held:
        problems.append("GPU hang: %s outside any scene" % hang_words(held))
    if resets_counted > resets_shown:
        problems.append("the run counts %d GPU resets, the scenes show %d" % (resets_counted, resets_shown))
    return rows, started, score, summary, problems


def main(argv):
    cells = "--cells" in argv
    args = [a for a in argv if a != "--cells"]
    if len(args) != 1 or args[0].startswith("-"):
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    with open(args[0], encoding="utf-8", errors="replace") as f:
        text = f.read()
    hangs = {}
    rows, started, score, summary, problems = parse(text, hangs)
    if not rows and score is None:
        print("error: no glmark2 output in %s" % args[0], file=sys.stderr)
        return 2
    have = {r[0] for r in rows}
    for s in started:
        if s not in have:
            problems.append("scene started, no result line: %s" % s)
    if score is None:
        problems.append("no glmark2 score line")

    if cells:
        out = []
        for name in CELL_SCENES:
            r = next((r for r in rows if r[0].startswith("[%s] " % name) and r[1] is not None), None)
            if r is None:
                problems.append("no ms a frame for %s" % name)
            elif r[0] in hangs:
                problems.append("no ms a frame for %s: %s" % (name, hangs[r[0]]))
            else:
                out.append("%s %.2f ms (%d FPS)" % (name, r[1], r[2]))
        if not problems:
            print(", ".join(out))
    else:
        print("| scene | FrameTime ms | FPS |")
        print("|---|---:|---:|")
        for scene, ms, fps, note in rows:
            if ms is None or scene in hangs:
                print("| %s | %s | - |" % (scene, "; ".join(filter(None, (note, hangs.get(scene))))))
            else:
                print("| %s | %.2f | %d |" % (scene, ms, fps))
        print()
        print("glmark2 Score: %s" % ("-" if score is None else score))
    for p in problems:
        print("FAIL: %s" % p, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
