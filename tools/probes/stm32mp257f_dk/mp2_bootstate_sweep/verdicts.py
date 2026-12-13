#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""One boot of mp2_bootstate_sweep, read back from its console log.

usage: python3 -I tools/probes/stm32mp257f_dk/mp2_bootstate_sweep/verdicts.py <console log>

Reads the `bootstate: step=...` lines and the `mp2_bootstate_sweep: ...`
lines the probe prints (README.md, "What it prints") wherever they stand in
a line (the runner's console log may put a prefix before them; CR line ends
are fine), and prints one line per step:

    mp2_bootstate_sweep: step=<n> action=<a> rc=<errno> level=<word>
      even=<word> odd=<word> found=<kHz> set=<kHz> clk=<MHz> counter=<MHz>
      gpucfgr=<hex> pwrctl=<hex> fscale=<n> regs=<hash>
      lane=even:<r>/<g>/<b>/<a>,odd:<r>/<g>/<b>/<a>

(`even` and `odd`: the level of the even and the odd 2-pixel column pairs
alone), then the boot's line

    mp2_bootstate_sweep: boot result=<pass|fail|incomplete> steps=<n>
      model=<hex> rev=<hex> customer=<hex> first=<word> differ=<k>

(`differ`: the drawn steps whose level is not the first step's), then one
`mp2_bootstate_sweep: ! <reason>` line for each thing that does not hold.
Each step's level is recomputed from its `e/l/h/o` counts as the probe
computes it (mp2_bootstate's level_word), and a step line that says another
level, counts that do not add up to reps x 2048 per variant and parity, a
step with a non-zero rc, steps out of order, or a PASS line whose step count
is not the number of step lines are reasons.

Exit status: 0 the probe's PASS line, the end line and every step holding;
3 the probe's FAIL line or a reason above; 1 the log stops before the
PASS/FAIL or the end line (incomplete: a boot that hung or a log cut short);
2 usage or an unreadable file.
"""
import re
import sys

NAME = "mp2_bootstate_sweep"
END_RE = re.compile(r"mp2: mp2_bootstate_sweep done: PSCI SYSTEM_RESET at \d+ ms")
STEP_RE = re.compile(
    r"bootstate: step=(\d+) action=(\S+) rc=(-?\d+) level=(\S+) found=(\S+) set=(\S+) "
    r"clk=(\S+) vgpu=(\S+) pd_before=(\S+) regs=(\S+) counter=(\S+) gpucfgr=(\S+) "
    r"pwrctl=(\S+) fscale=(\S+) reps=(\d+) mul\.even=(\S+) mul\.odd=(\S+) mad\.even=(\S+) "
    r"mad\.odd=(\S+) vary\.even=(\S+) vary\.odd=(\S+) lane\.even=(\S+) lane\.odd=(\S+)"
)
ID_RE = re.compile(r"bootstate: id model (0x[0-9a-f]+) rev (0x[0-9a-f]+) customer (0x[0-9a-f]+)")
PASS_RE = re.compile(r"mp2_bootstate_sweep: PASS: (\d+) steps")
FAIL_RE = re.compile(r"mp2_bootstate_sweep: FAIL: (.*)")
VARIANTS = ("mul", "mad", "vary")
FRAME_HALF = 64 * 64 // 2  # the pixels of one column parity in one frame
COUNTS_RE = re.compile(r"^(\d+)/(\d+)/(\d+)/(\d+)$")


def level_word(counts):
    """mp2_bootstate's level_word over (exact, low, high, other) tuples."""
    seen = [any(c[i] for c in counts) for i in range(4)]
    _, low, high, other = seen
    if other or (low and high):
        return "other"
    if low:
        return "low"
    if high:
        return "high"
    return "none"


def quad(text):
    """(a, b, c, d) of 'a/b/c/d', or None ('n/a' or malformed)."""
    m = COUNTS_RE.match(text)
    return tuple(int(m.group(i)) for i in range(1, 5)) if m else None


def parse_step(m):
    g = m.groups()
    step = {
        "n": int(g[0]),
        "action": g[1],
        "rc": int(g[2]),
        "level": g[3],
        "found": g[4],
        "set": g[5],
        "clk": g[6],
        "regs": g[9],
        "counter": g[10],
        "gpucfgr": g[11],
        "pwrctl": g[12],
        "fscale": g[13],
        "reps": int(g[14]),
        "lane": (g[21], g[22]),
        "counts": {},
    }
    for i, v in enumerate(VARIANTS):
        step["counts"][v] = (quad(g[15 + 2 * i]), quad(g[16 + 2 * i]))
    step["lanes"] = (quad(g[21]), quad(g[22]))
    return step


def read(lines):
    got = {
        "steps": [],
        "model": "n/a",
        "rev": "n/a",
        "customer": "n/a",
        "pass": None,
        "fail": None,
        "end": False,
    }
    for line in lines:
        m = STEP_RE.search(line)
        if m:
            got["steps"].append(parse_step(m))
            continue
        m = ID_RE.search(line)
        if m:
            got["model"], got["rev"], got["customer"] = m.groups()
            continue
        m = PASS_RE.search(line)
        if m:
            got["pass"] = int(m.group(1))
            continue
        m = FAIL_RE.search(line)
        if m:
            got["fail"] = m.group(1).strip()
            continue
        if END_RE.search(line):
            got["end"] = True
    return got


def judge_step(s, reasons):
    """The step's per-parity levels, its reasons appended."""
    where = "step %d (%s)" % (s["n"], s["action"])
    if s["rc"] != 0:
        reasons.append("%s: rc %d" % (where, s["rc"]))
    drawn = all(c is not None for v in VARIANTS for c in s["counts"][v])
    if not drawn:
        if s["level"] != "n/a":
            reasons.append("%s: level=%s without its counts" % (where, s["level"]))
        elif s["rc"] == 0:
            reasons.append("%s: rc 0 but nothing drawn" % where)
        return "n/a", "n/a"
    want = s["reps"] * FRAME_HALF
    for v in VARIANTS:
        for k, c in zip(("even", "odd"), s["counts"][v]):
            if sum(c) != want:
                reasons.append(
                    "%s: %s.%s adds up to %d, not %d (reps %d)" % (where, v, k, sum(c), want, s["reps"])
                )
    most = want * len(VARIANTS)
    for k, lane, text in zip(("even", "odd"), s["lanes"], s["lane"]):
        if lane is None or max(lane) > most:
            reasons.append("%s: lane.%s %s is not 4 counts of at most %d" % (where, k, text, most))
    every = [c for v in VARIANTS for c in s["counts"][v]]
    total = level_word(every)
    if s["level"] != total:
        reasons.append("%s: level=%s but its counts give %s" % (where, s["level"], total))
    even = level_word([s["counts"][v][0] for v in VARIANTS])
    odd = level_word([s["counts"][v][1] for v in VARIANTS])
    return even, odd


def judge(got):
    """(result, exit status, per-step lines, reasons)."""
    reasons = []
    out = []
    for i, s in enumerate(got["steps"]):
        if s["n"] != i:
            reasons.append("step %d where step %d was due" % (s["n"], i))
        even, odd = judge_step(s, reasons)
        out.append(
            "%s: step=%d action=%s rc=%d level=%s even=%s odd=%s found=%s set=%s clk=%s "
            "counter=%s gpucfgr=%s pwrctl=%s fscale=%s regs=%s lane=even:%s,odd:%s"
            % (
                NAME,
                s["n"],
                s["action"],
                s["rc"],
                s["level"],
                even,
                odd,
                s["found"],
                s["set"],
                s["clk"],
                s["counter"],
                s["gpucfgr"],
                s["pwrctl"],
                s["fscale"],
                s["regs"],
                s["lane"][0],
                s["lane"][1],
            )
        )
    if got["fail"] is not None:
        reasons.append("the probe failed: " + got["fail"])
    if not got["end"] or (got["pass"] is None and got["fail"] is None):
        missing = []
        if got["pass"] is None and got["fail"] is None:
            missing.append("PASS or FAIL")
        if not got["end"]:
            missing.append("end line")
        reasons.append("no " + " and no ".join(missing) + ": the log stops early")
        status = 3 if got["fail"] is not None else 1
        return ("fail" if status == 3 else "incomplete"), status, out, reasons
    if got["pass"] is not None:
        if got["fail"] is not None:
            reasons.append("both PASS and FAIL")
        if got["pass"] != len(got["steps"]):
            reasons.append(
                "PASS says %d steps but the log has %d step lines" % (got["pass"], len(got["steps"]))
            )
        if not got["steps"]:
            reasons.append("PASS without a step line")
    if reasons:
        return "fail", 3, out, reasons
    return "pass", 0, out, reasons


def summary(got, result):
    drawn = [s["level"] for s in got["steps"] if s["level"] != "n/a"]
    first = drawn[0] if drawn else "n/a"
    differ = sum(1 for w in drawn if w != first)
    return "%s: boot result=%s steps=%d model=%s rev=%s customer=%s first=%s differ=%d" % (
        NAME,
        result,
        len(got["steps"]),
        got["model"],
        got["rev"],
        got["customer"],
        first,
        differ,
    )


def main(argv):
    if len(argv) != 2:
        print(__doc__.splitlines()[2], file=sys.stderr)
        return 2
    try:
        with open(argv[1], encoding="utf-8", errors="replace", newline="") as f:
            lines = f.read().splitlines()
    except OSError as e:
        print("%s: cannot read %s: %s" % (NAME, argv[1], e.strerror), file=sys.stderr)
        return 2
    got = read(lines)
    result, status, out, reasons = judge(got)
    for line in out:
        print(line)
    print(summary(got, result))
    for r in reasons:
        print("%s: ! %s" % (NAME, r))
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv))
