#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   pr-verdict.py --selftest (the partial-render verdict lines of synthetic logs)
# gate-row: run: no_board_env python3 -I tools/cts/pr-verdict.py --selftest
"""pr-verdict.py - the partial-render verdict lines from an AM62P serial log.

    python3 -I tools/cts/pr-verdict.py [--expect pr|stop|none] [--arms LETTERS] LOG CASE [CASE...]
    python3 -I tools/cts/pr-verdict.py --selftest

CASE is a gl_test case name (refusehang) or number (175); the forced-PR case
is named by the caller. One line per case:

    pr-verdict: case refusehang PASS partial_renders=1 oom=3 hwr=0 stopped=no

then 'pr-verdict: OK' or 'pr-verdict: FAIL <reason>'; exit 0 / 1. Exit 2: the
log or the arguments are unusable.

--expect pr    (default) the knob on, criteria c1/c2: every case PASS, the
               firmware's partial renders >= 1, GPU recoveries 0, no stop.
On a failure (and on a pass under --expect pr) one more line names the class
of the partial-render failure table, the first row that matches:

    pr-verdict: class 3 F1 page fault

Rows 1 success, 2 F8 corrupt frame, 3 F1 page fault, 4 F9 (CONTEXT_RESET
reason 16), 5 F2, 6 F3, 7 F7/F5 (the stop with no partial render; FENCE_PR
MET or UNMET), 8 stop cause 2 (knob probably off), 9 short-timeout stall, 10
F10 (bad cmd_size), 11 hang ended by the watchdog; 0 no row matches.

--expect stop  the knob-off negative: a 'render: stopped' line with cause 2
               (out of memory at the maximum) or 4 (a kick that did not
               complete) is recorded and is the expected outcome; the case
               verdict is printed, not judged.
--expect none  a case that must pass without a partial render (case 268,
               prordinary): every case PASS, the firmware's partial renders 0,
               GPU recoveries 0, HWR counter 0, no stop.

The knob-on at-maximum wait line ('render: at maximum (list L, P pages),
awaiting the firmware's partial render for up to 10 s'): under --expect pr a
wait a partial render resolved (renders >= 1, no stop, recoveries 0) adds the
note 'at-maximum wait resolved by partial render', and a stop cause 4 after
the wait fails as 'at-maximum wait: firmware did not render partially
(fallback: run C config, see docs/notes/pvr-pr-atmax.md)'. The same line in a
--expect stop (knob-off) log fails as 'knob-off image printed the knob-on
wait line'.

Case prvariants (271) is judged by arm under --expect pr: every selected arm
needs its own 'gl_test: prvariants: arm X (...): PASS' line with at least one
partial render (arm d: two) and no GPU recovery. NOT EXERCISED, NOT SUPPORTED,
'not run', any FAIL word and a missing line fail the run, named by arm:

    pr-verdict: arm a PASS layers=1220 partial_renders=1 recoveries=0

Arm f is a frame without partial-render state: it runs alone, with the knob
on, and is judged by --expect stop. Its line says STOPPED, COMPLETED with right
pixels or COMPLETED with wrong pixels. Only STOPPED is OK, beside the stop
itself and the driver's line that names the kick ('render: kick N, the oldest
that did not complete, has no partial-render state (S colour store(s); ...)')
with two colour stores or more. The at-maximum wait line belongs to such a run
and does not fail it.

The selected arms are --arms (the leg's; the case's 'selected arms passed' line
must then name the same ones), else those of that line, else abcd.

The figures are the run's: the last 'render freelists' lines of the log (the
run-end report). A log with several runs should be cut first.
"""
import re
import sys

# 'gl_test: case N name: PASS|FAIL|TIMEOUT|SKIP (why)' - the runner's verdict
# line, driver/tools/pvrlab/runner/src/lib.rs (the writeln! with {verdict}).
CASE_RE = re.compile(r"gl_test: case (\d+) (\S+): (PASS|FAIL|TIMEOUT|SKIP)\b")
# 'render freelists: R grow requests, S served, U unserved, K KiB taken on
# demand; GPU recoveries N (HWR counter C)' -
# driver/rust/src/gpu/pvr/render.rs, grow_report().
GROW_RE = re.compile(
    r"render freelists: (\d+) grow requests, (\d+) served, (\d+) unserved, \d+ KiB taken on demand; "
    r"GPU recoveries (\d+) \(HWR counter (\d+)\)")
# '... firmware UPDATE_STATS: partial renders P, out of memory M, ...' -
# driver/rust/src/gpu/pvr/render.rs, grow_report() (names: ccb.rs STATS_NAMES).
STATS_RE = re.compile(r"firmware UPDATE_STATS: partial renders (\d+), out of memory (\d+)")
# 'render: stopped: <cause words> (list L, K KiB); no kick is waited ...' -
# driver/rust/src/gpu/pvr/freelist.rs, stop(); words from stop_name().
STOP_RE = re.compile(r"render: stopped: (.*?) \(list (\d+), (\d+) KiB\)")
# 'render: at maximum (list L, P pages), awaiting the firmware's partial render
# for up to 10 s' - driver/rust/src/gpu/pvr/render.rs, the knob-on at-maximum
# wait: with the partial-render knob on this line takes the stop's place while
# the firmware renders partially.
ATMAX_RE = re.compile(r"render: at maximum \(list \d+, \d+ pages\), "
                      r"awaiting the firmware's partial render for up to 10 s")
# 'gl_test: forcedpr: OUTCOME: N layers (S step[s]): requests R (served V, refused U), notices
# O, stop T, partial renders P, GPU recoveries G' - gl_test.c, case_forcedpr() (case 217), the
# summary line; OUTCOME is PASS, NOT EXERCISED, FAIL stopped, FAIL fence timeout, FAIL GPU
# recovery, FAIL pixels or FAIL depth.
FPR_RE = re.compile(
    r"gl_test: forcedpr: (PASS|NOT EXERCISED|FAIL stopped|FAIL fence timeout|FAIL GPU recovery|"
    r"FAIL pixels|FAIL depth): "
    r"(\d+) layers \((\d+) steps?\): requests (\d+) \(served (\d+), refused (\d+)\), "
    r"notices (\d+), stop (\d+), partial renders (\d+), GPU recoveries (\d+)")
# 'gl_test: forcedpr: B of N depth samples differ; first at window pixel (X,Y) from the top
# left: got G want W (of 255)' - gl_test.c, case_forcedpr(): the depth read-back differs.
DEPTH_RE = re.compile(r"gl_test: forcedpr: \d+ of \d+ depth samples differ; first at window pixel "
                      r"\(\d+,\d+\) from the top left: got \d+ want \d+ \(of 255\)")
# 'gl_test: prvariants: arm A (TARGET): VERDICT: ...' - gl_test.c, prv_run_arm() and
# case_prvariants(): the arm's verdict line. VERDICT is PASS, NOT EXERCISED, FAIL stopped, FAIL
# fence timeout, FAIL GPU recovery, FAIL GL error, FAIL pixels or (arm h) FAIL depth, followed by the counts below;
# or NOT SUPPORTED / not run, followed by a reason. Arm f has STOPPED and COMPLETED with
# right|wrong pixels in the place of FAIL stopped, PASS and FAIL pixels.
ARM_RE = re.compile(r"gl_test: prvariants: arm ([a-z]) \([^)]*\): "
                    r"(PASS|NOT EXERCISED|NOT SUPPORTED|not run|STOPPED|COMPLETED with (?:right|wrong) pixels|"
                    r"FAIL[^:]*): (.*)")
ARM_COUNTS_RE = re.compile(r"(\d+) layers \(\d+ steps?\): .*partial renders (\d+) \(want \d+ or more\), "
                           r"GPU recoveries (\d+)")
# 'gl_test: prvariants: P of S selected arms passed (arms "abcd")' - case_prvariants()
ARMS_TOTAL_RE = re.compile(r'gl_test: prvariants: \d+ of \d+ selected arms passed \(arms "([a-z]*)"\)')
# 'render: kick N, the oldest that did not complete, has no partial-render state (S colour
# store(s); WHY): it queued no 3D_PR' - render.rs, say_stopped_without_3d_pr(), after the
# cause 4 stop line with the knob on.
NO_STATE_RE = re.compile(r"render: kick (\d+), the oldest that did not complete, has no partial-render state "
                         r"\((\d+) colour store\(s\); (.*?)\): it queued no 3D_PR")
# The cause numbers are board::record GPU_STOP_* (driver/rust/src/board/record.rs).
STOP_CAUSES = (
    ("the parameter manager out of memory with its freelist at the maximum", 2),
    ("a freelist grow past the host's table of grows", 3),
    ("a kick that did not complete in the stop's time", 4),
)
# 'GPU_STOP (20) tag 2: cause 2 (...) fence F GPU recoveries N ...' - the board
# record's decode, driver/rust/src/board/record.rs (used when the stop line is
# lost from the capture).
RECORD_RE = re.compile(r"GPU_STOP \(\d+\) tag \d+: cause (\d+) ")


def parse(text):
    """The log's facts: case verdicts, run-end figures, stop cause."""
    f = {"cases": {}, "pr": None, "oom": None, "hwr": None, "grow": None, "stop": None,
         "hwr_counter": None,
         "atmax": False, "fpr": None, "arms": {}, "selected": None, "no_state": None}
    for line in text.splitlines():
        m = CASE_RE.search(line)
        if m:
            f["cases"][m.group(1)] = f["cases"][m.group(2)] = m.group(3)
        m = FPR_RE.search(line)
        if m:  # the last summary is the run's
            f["fpr"] = {"outcome": m.group(1), "layers": int(m.group(2)), "steps": int(m.group(3)),
                        "pr": int(m.group(9)), "hwr": int(m.group(10))}
        m = ARM_RE.search(line)
        if m:  # the last line of an arm is the run's
            n = ARM_COUNTS_RE.match(m.group(3))
            if n:
                f["arms"][m.group(1)] = (m.group(2), tuple(int(x) for x in n.groups()))
            elif m.group(2) in ("NOT SUPPORTED", "not run"):
                f["arms"][m.group(1)] = (m.group(2), None)
            else:  # a verdict cut off before its counts is no verdict
                f["arms"].pop(m.group(1), None)
        m = ARMS_TOTAL_RE.search(line)
        if m:
            f["selected"] = m.group(1)
        m = NO_STATE_RE.search(line)
        if m:
            f["no_state"] = (int(m.group(1)), int(m.group(2)), m.group(3))
        if ATMAX_RE.search(line):
            f["atmax"] = True
        m = GROW_RE.search(line)
        if m:
            f["grow"] = tuple(int(x) for x in m.groups()[:3])
            f["hwr"] = int(m.group(4))
            f["hwr_counter"] = int(m.group(5))
        m = STATS_RE.search(line)
        if m:
            f["pr"], f["oom"] = int(m.group(1)), int(m.group(2))
        m = STOP_RE.search(line)
        if m and f["stop"] is None:  # the first cause stays, as in the driver
            f["stop"] = next((c for w, c in STOP_CAUSES if m.group(1) == w), 0)
        m = RECORD_RE.search(line)
        if m and f["stop"] is None:
            f["stop"] = int(m.group(1))
    return f


# --- the failure table's patterns; each cites the code that prints it. ---
# render: HWR during fence N (counter A -> B)   - render.rs, wait_for().
HWR_FENCE_RE = re.compile(r"render: HWR during fence \d+ ")
# '  HWR[e] dm=.. type=.. ... BIF read|write VA=0x...' - render.rs, wait_for(),
# the per-entry dump of the HWR info buffer that follows the line above.
HWR_BIF_RE = re.compile(r"HWR\[\d+\] .* BIF (?:read|write) VA=0x")
# 'FWCCB: CONTEXT_RESET ctxid=.. reason=N dm=..' - ccb.rs, the
# FWCCB_CMD_CONTEXT_RESET_NOTIFICATION arm of the FWCCB service.
RESET_RE = re.compile(r"FWCCB: CONTEXT_RESET .*\breason=(\d+)\b")
# 'FWCCB: cmd type=0x%08x (unhandled, skipping)' - ccb.rs, the last arm of the
# FWCCB service; 0x2abc0070 and 0x2abc006d are the types the earlier runs
# showed (F2, F3). The dedicated page-fault / GPU-restart lines of pr-diag-fwccb
# are not in ccb.rs yet: add their exact text here when they land.
UNHANDLED_F2 = "cmd type=0x2abc0070 (unhandled"
UNHANDLED_F3 = "cmd type=0x2abc006d (unhandled"
# 'render: stall: frag[n] off=.. FENCE_PR ufo 0x.. needs V, is W  (MET - ...)'
# or '(UNMET - ...)' - render.rs, the CCB dump (stall_dump) with the FENCE_PR kind.
FENCE_PR_RE = re.compile(r"stall: frag\[\d+\] off=\d+ FENCE_PR .*\((UNMET|MET) -")
# 'render: fence N timeout (ufo=U) waiting on the W' - render.rs, wait_for().
TIMEOUT_RE = re.compile(r"render: fence \d+ timeout ")
# 'render: stall: ' - render.rs, the stall dump's lines (all start so).
STALL_RE = re.compile(r"render: stall: ")
# 'render: stall: what[n] off=O bad cmd_size=S (type=..)' - render.rs, the CCB dump.
BAD_SIZE_RE = re.compile(r"stall: .*bad cmd_size=")
# 'gl_test: forcedpr: B of N pixels differ; first at ...' - gl_test.c,
# case_forcedpr(): the read-back differs.
PIXELS_RE = re.compile(r"gl_test: \w+: \d+ of \d+ pixels differ")


def selected_arms(f, arms):
    return sorted(set(arms or f["selected"] or "abcd"))


def stop_arm(f, arms):
    """(lines, failure reasons) of arm f under --expect stop: the kick that ran out of memory
    is stopped and named. The stop line itself is judged with the other stops."""
    lines, bad = [], []
    ran, want = f["selected"], selected_arms(f, arms)
    if want != ["f"]:
        bad.append("arm f runs alone, not with %s" % "".join(a for a in want if a != "f"))
    if arms and ran is not None and set(ran) != set(arms):
        bad.append('image ran arms "%s", want "%s"' % (ran, arms))
    verdict_ = f["arms"].get("f", ("MISSING", None))[0]
    if verdict_ != "STOPPED":
        bad.append("arm f %s (want STOPPED)" % verdict_)
    if f["no_state"] is None:
        bad.append("the driver named no kick without partial-render state")
    else:
        lines.append("pr-verdict: stopped kick %d has no partial-render state: %d colour stores, %s" % f["no_state"])
        if f["no_state"][1] < 2:
            bad.append("the named kick stores %d colour (want 2 or more: arm f's)" % f["no_state"][1])
    return lines, bad


def arm_verdicts(f, arms):
    """(lines, failure reasons) of case prvariants' arms; arms as --arms, or None."""
    lines, bad = [], []
    ran = f["selected"]
    if arms and ran is not None and set(ran) != set(arms):
        bad.append('image ran arms "%s", want "%s"' % (ran, arms))
    for a in selected_arms(f, arms):
        verdict_, counts = f["arms"].get(a, ("MISSING", None))
        line = "pr-verdict: arm %s %s" % (a, verdict_)
        if counts:
            line += " layers=%d partial_renders=%d recoveries=%d" % counts
        lines.append(line)
        want = 2 if a == "d" else 1
        if verdict_ == "MISSING":
            bad.append("arm %s is MISSING" % a)
        elif verdict_ != "PASS":
            bad.append("arm %s %s" % (a, verdict_))
        elif counts[1] < want:
            bad.append("arm %s partial renders %d (want >= %d)" % (a, counts[1], want))
        elif counts[2] != 0:
            bad.append("arm %s GPU recoveries %d (want 0)" % (a, counts[2]))
    return lines, bad


def has_arms(cases):
    return "271" in cases or "prvariants" in cases


def classify(text, f, cases, arms=None):
    """(class number, mode words) of the first matching row of the table."""
    lines = text.splitlines()
    done = all(f["cases"].get(c) == "PASS" for c in cases)
    if has_arms(cases):
        done = done and not arm_verdicts(f, arms)[1]
    differs = any(PIXELS_RE.search(ln) or DEPTH_RE.search(ln) for ln in lines)
    differs = differs or (f["fpr"] is not None and f["fpr"]["outcome"] in ("FAIL pixels", "FAIL depth"))
    differs = differs or (has_arms(cases) and any(
        v in ("FAIL pixels", "FAIL depth", "COMPLETED with wrong pixels") for v, _ in f["arms"].values()))
    if done and f["pr"] and f["pr"] >= 1 and f["hwr"] == 0 and not differs and f["stop"] is None:
        return 1, "success"
    if f["pr"] is not None and differs and f["hwr"] == 0:
        return 2, "F8 corrupt frame"
    hwr_at = [i for i, ln in enumerate(lines) if HWR_FENCE_RE.search(ln)]
    if hwr_at and any(HWR_BIF_RE.search(ln) for ln in lines[hwr_at[0]:]):
        return 3, "F1 page fault"
    reasons = [int(m.group(1)) for m in map(RESET_RE.search, lines) if m]
    if 16 in reasons:
        return 4, "F9 context reset, reason 16"
    if 13 in reasons or UNHANDLED_F2 in text:
        return 5, "F2 firmware page fault"
    if UNHANDLED_F3 in text:
        return 6, "F3 GPU restart"
    if f["stop"] == 4 and not f["pr"]:
        met = [m.group(1) for m in map(FENCE_PR_RE.search, lines) if m]
        if met:
            return 7, "F5 FENCE_PR unmet" if met[0] == "UNMET" else "F7 FENCE_PR met"
        return 7, "F7/F5 kick did not complete, partial renders 0"
    if f["stop"] == 2:
        return 8, "stop cause 2, not a partial-render failure (knob probably off)"
    if TIMEOUT_RE.search(text) and STALL_RE.search(text):
        return 9, "short-timeout stall"
    if BAD_SIZE_RE.search(text):
        return 10, "F10 bad cmd_size"
    if f["stop"] is None and not any(c in f["cases"] for c in cases):
        return 11, "hang ended by the watchdog"
    return 0, "unclassified"


def fmt(v):
    return "?" if v is None else str(v)


def verdict(text, cases, expect, arms=None):
    """(lines, failure reasons) for a log."""
    f = parse(text)
    stop = "no" if f["stop"] is None else "cause%d" % f["stop"]
    lines, bad = [], []
    for c in cases:
        v = f["cases"].get(c, "MISSING")
        lines.append("pr-verdict: case %s %s partial_renders=%s oom=%s hwr=%s stopped=%s"
                     % (c, v, fmt(f["pr"]), fmt(f["oom"]), fmt(f["hwr"]), stop))
        if expect in ("pr", "none") and v != "PASS":
            bad.append("case %s is %s" % (c, v))
    q = f["fpr"]
    if q is not None:
        lines.append("pr-verdict: forcedpr %s layers=%d steps=%d partial_renders=%d recoveries=%d"
                     % (q["outcome"], q["layers"], q["steps"], q["pr"], q["hwr"]))
        if expect == "pr":
            if q["outcome"] == "NOT EXERCISED":
                bad.append("forcedpr not exercised (no partial render ran)")
            elif q["outcome"] != "PASS":
                bad.append("forcedpr %s" % q["outcome"])
            elif q["pr"] < 1:
                bad.append("forcedpr partial renders %d (want >= 1)" % q["pr"])
            elif q["hwr"] != 0:
                bad.append("forcedpr GPU recoveries %d (want 0)" % q["hwr"])
    stateless = has_arms(cases) and "f" in selected_arms(f, arms)
    if has_arms(cases):
        arm_lines, arm_bad = arm_verdicts(f, arms)
        lines += arm_lines
        if expect == "pr":
            bad += arm_bad
        elif expect == "stop" and stateless:
            stop_lines, stop_bad = stop_arm(f, arms)
            lines += stop_lines
            bad += stop_bad
    if f["grow"] is not None:
        lines.append("pr-verdict: grow requests %d served %d unserved %d" % f["grow"])
    else:
        lines.append("pr-verdict: grow requests ? (no 'render freelists' line)")
    if expect == "pr":
        if f["pr"] is None:
            bad.append("no firmware UPDATE_STATS line")
        elif f["pr"] < 1:
            bad.append("partial renders %d (want >= 1)" % f["pr"])
        if f["hwr"] is None:
            bad.append("no GPU recoveries figure")
        elif f["hwr"] != 0:
            bad.append("GPU recoveries %d (want 0)" % f["hwr"])
        if f["stop"] is not None:
            bad.append("render stopped, cause %d" % f["stop"])
        if f["atmax"]:
            if f["stop"] is None and f["pr"] is not None and f["pr"] >= 1 and f["hwr"] == 0:
                lines.append("pr-verdict: at-maximum wait resolved by partial render")
            elif f["stop"] == 4:
                bad.append("at-maximum wait: firmware did not render partially "
                           "(fallback: run C config, see docs/notes/pvr-pr-atmax.md)")
    elif expect == "none":
        if f["pr"] is None:
            bad.append("no firmware UPDATE_STATS line")
        elif f["pr"] != 0:
            bad.append("partial renders %d (want 0)" % f["pr"])
        if f["hwr"] is None:
            bad.append("no GPU recoveries figure")
        else:
            if f["hwr"] != 0:
                bad.append("GPU recoveries %d (want 0)" % f["hwr"])
            if f["hwr_counter"] != 0:
                bad.append("HWR counter %d (want 0)" % f["hwr_counter"])
        if f["stop"] is not None:
            bad.append("render stopped, cause %d" % f["stop"])
    elif f["stop"] is None:
        bad.append("no 'render: stopped' line (want cause 2 or 4)")
    elif f["stop"] not in (2, 4):
        bad.append("stop cause %d (want 2 or 4)" % f["stop"])
    if expect == "stop" and f["atmax"] and not stateless:
        bad.append("knob-off image printed the knob-on wait line")
    if bad or expect == "pr":
        lines.append("pr-verdict: class %d %s" % classify(text, f, cases, arms))
    return lines, bad


def run(text, cases, expect, arms=None):
    lines, bad = verdict(text, cases, expect, arms)
    for ln in lines:
        print(ln)
    print("pr-verdict: OK" if not bad else "pr-verdict: FAIL " + "; ".join(bad))
    return 1 if bad else 0


# Synthetic logs, in the formats above, behind a serial log prefix.
SERIAL = "[00:01:02.003,000] <inf> yakogl: "
STATS_LINE = (SERIAL + "render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: "
              "partial renders 1, out of memory 3, TA stores 0, 3D stores 1, CDM stores 0, TDM stores 0, other 0\n")
GROW_LINE = (SERIAL + "render freelists: 4 grow requests, 3 served, 1 unserved, 100 KiB taken on demand; "
             "GPU recoveries 0 (HWR counter 0)\n")
LOG_PASS = ("gl_test: case 175 refusehang: PASS\n"
            "gl_test: case 217 forcedpr: PASS\n" + GROW_LINE + STATS_LINE)
STOP_WORDS = "a kick that did not complete in the stop's time"
STOP_LINE = (SERIAL + "render: stopped: %s (list 1, 0 KiB); no kick is waited for or taken from now on\n")
LOG_STOP = (STOP_LINE % STOP_WORDS + "gl_test: case 175 refusehang: TIMEOUT\n" + GROW_LINE
            + STATS_LINE.replace("partial renders 1", "partial renders 0"))
LOG_HWR = LOG_PASS.replace("GPU recoveries 0 (HWR counter 0)", "GPU recoveries 2 (HWR counter 2)")


HWR_LINES = (SERIAL + "render: HWR during fence 7 (counter 0 -> 1)\n"
             "  HWR[0] dm=3 type=1 evt=0x00000000 rflags=0x00000000 hwrno=1 BIF read VA=0x0000123450 x tag_id=1\n")
RESET_LINE = SERIAL + "FWCCB: CONTEXT_RESET ctxid=3 reason=%d dm=3 jobref=1 flags=0x0 PC=0x0000000000 MMU=0x0000000000\n"
HANG_NOCASE = GROW_LINE.replace("GPU recoveries 0", "GPU recoveries 1")
STALL_UNMET = (SERIAL + "render: stall: frag[0] off=0 FENCE_PR ufo 0x00001000 needs 2, is 1"
               "  (UNMET - this is what it is waiting for)\n")
TIMEOUT_LINES = (SERIAL + "render: fence 9 timeout (ufo=8) waiting on the test\n"
                 + SERIAL + "render: stall: frag ccb has nothing unread\n")
FAIL_CASE = "gl_test: case 175 refusehang: FAIL\n"
# The knob-on at-maximum wait line (pr-atmax-gate), and three logs carrying it:
# one the partial render resolves, one followed by a stop cause 4, and a
# knob-off log, which must never print it.
ATMAX_LINE = (SERIAL + "render: at maximum (list 1, 512 pages), awaiting the firmware's "
              "partial render for up to 10 s\n")
LOG_ATMAX_PASS = ATMAX_LINE + LOG_PASS
LOG_ATMAX_NOPR = (ATMAX_LINE + STOP_LINE % STOP_WORDS + "gl_test: case 175 refusehang: TIMEOUT\n"
                  + GROW_LINE + STATS_LINE.replace("partial renders 1", "partial renders 0"))
LOG_ATMAX_KNOBOFF = (ATMAX_LINE + STOP_LINE
                     % "the parameter manager out of memory with its freelist at the maximum"
                     + "gl_test: case 175 refusehang: TIMEOUT\n" + GROW_LINE
                     + STATS_LINE.replace("partial renders 1", "partial renders 0"))


def class_tests():
    """(name, log, wanted class line): one synthetic log per class."""
    fail_pr = FAIL_CASE + GROW_LINE + STATS_LINE
    no_pr = STATS_LINE.replace("partial renders 1", "partial renders 0")
    stop4 = STOP_LINE % STOP_WORDS
    return [
        ("class 1", LOG_PASS, "class 1 success"),
        ("class 2", FAIL_CASE + "gl_test: forcedpr: 5 of 65536 pixels differ; first at (0,0)\n"
         + GROW_LINE + STATS_LINE, "class 2 F8"),
        ("class 3", HWR_LINES + fail_pr, "class 3 F1"),
        ("class 4", RESET_LINE % 16 + fail_pr, "class 4 F9"),
        ("class 5 reason 13", RESET_LINE % 13 + fail_pr, "class 5 F2"),
        ("class 5 unhandled", SERIAL + "FWCCB: cmd type=0x2abc0070 (unhandled, skipping)\n" + fail_pr,
         "class 5 F2"),
        ("class 6", SERIAL + "FWCCB: cmd type=0x2abc006d (unhandled, skipping)\n" + fail_pr, "class 6 F3"),
        ("class 7 UNMET", stop4 + STALL_UNMET + FAIL_CASE + GROW_LINE + no_pr, "class 7 F5"),
        ("class 7 MET", stop4 + STALL_UNMET.replace("UNMET", "MET") + FAIL_CASE + GROW_LINE + no_pr,
         "class 7 F7"),
        ("class 7 no stall", stop4 + FAIL_CASE + GROW_LINE + no_pr, "class 7 F7/F5"),
        ("class 8", STOP_LINE % "the parameter manager out of memory with its freelist at the maximum"
         + FAIL_CASE + GROW_LINE + no_pr, "class 8 stop cause 2"),
        ("class 9", TIMEOUT_LINES + FAIL_CASE + GROW_LINE + STATS_LINE, "class 9 short-timeout"),
        ("class 10", SERIAL + "render: stall: frag[0] off=64 bad cmd_size=99999 (type=0x2abc0001)\n"
         + FAIL_CASE + GROW_LINE + STATS_LINE, "class 10 F10"),
        ("class 11", SERIAL + "render: submitted\n", "class 11 hang"),
    ]


# --expect none: an ordinary run, and the same run with one thing wrong each.
LOG_NONE = ("gl_test: case 268 prordinary: PASS\n" + GROW_LINE
            + STATS_LINE.replace("partial renders 1", "partial renders 0"))


def fpr_line(outcome, pr=1, hwr=0):
    return ("gl_test: forcedpr: %s: 40 layers (3 steps): requests 2 (served 1, refused 1), notices 1, "
            "stop 0, partial renders %d, GPU recoveries %d\n" % (outcome, pr, hwr))


FPR_DEPTH = ("gl_test: forcedpr: 7 of 4096 depth samples differ; first at window pixel (3,4) from the "
             "top left: got 10 want 200 (of 255)\n")
FPR_PIXELS = ("gl_test: forcedpr: 5 of 65536 pixels differ; first at (0,0) from the bottom left: "
              "got 0x00000000 want 0xff0000ff\n")


def arm_line(a, outcome="PASS", pr=None, hwr=0, what="RGBA8 800x600 x1"):
    """An arm's verdict line, in gl_test.c's prv_run_arm()/case_prvariants() format."""
    head = "gl_test: prvariants: arm %s (%s): %s: " % (a, what, outcome)
    if outcome == "NOT SUPPORTED":
        return head + "GL_MAX_SAMPLES is below 4: build with CONFIG_YAKOGL_MSAA_FBO\n"
    if outcome == "not run":
        return head + "an arm before it ended in a stop, a fence timeout or a GPU recovery\n"
    want = 2 if a == "d" else 1
    return head + ("1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, "
                   "partial renders %d (want %d or more), GPU recoveries %d\n"
                   % (want if pr is None else pr, want, hwr))


def arms_log(arms="abcd", replace=None):
    """A case 271 run of arms; replace maps an arm to its line ('' drops it)."""
    replace = replace or {}
    out = "".join(replace.get(a, arm_line(a)) for a in arms)
    ok = all(a not in replace for a in arms)
    out += 'gl_test: prvariants: %d of %d selected arms passed (arms "%s")\n' % (
        len(arms) - sum(a in replace for a in arms), len(arms), arms)
    out += "gl_test: case 271 prvariants: %s\n" % ("PASS" if ok else "FAIL")
    return out + GROW_LINE + STATS_LINE.replace("partial renders 1", "partial renders 5")


NO_STATE_LINE = (SERIAL + "render: kick 7, the oldest that did not complete, has no partial-render state "
                 "(2 colour store(s); several colour attachments): it queued no 3D_PR\n")


def arm_f_log(outcome="STOPPED", stop=True, named=NO_STATE_LINE, arms="f"):
    """A run of arm f, knob on: the at-maximum wait, the stop, the named kick, the arm's line."""
    return (ATMAX_LINE + (STOP_LINE % STOP_WORDS + named if stop else "")
            + arm_line("f", outcome, pr=0, what="two RGBA8 1024x1024 x1").replace("want 1 or", "want 0 or")
            + 'gl_test: prvariants: 0 of 1 selected arms passed (arms "%s")\n' % arms
            + "gl_test: case 271 prvariants: FAIL\n" + GROW_LINE
            + STATS_LINE.replace("partial renders 1", "partial renders 0"))


def stop_arm_tests():
    """(name, log, --arms, --expect, wanted exit, wanted words)."""
    right, wrong = "COMPLETED with right pixels", "COMPLETED with wrong pixels"
    return [
        ("arm f stopped", arm_f_log(), "f", "stop", 0, "pr-verdict: arm f STOPPED layers=1220"),
        ("arm f stopped, arms from the log", arm_f_log(), None, "stop", 0, "pr-verdict: OK"),
        ("arm f, the kick", arm_f_log(), "f", "stop", 0,
         "stopped kick 7 has no partial-render state: 2 colour stores, several colour attachments"),
        ("arm f stopped, no kick named", arm_f_log(named=""), "f", "stop", 1, "the driver named no kick"),
        ("arm f stopped, a one-store kick named", arm_f_log(named=NO_STATE_LINE.replace("(2 col", "(1 col")), "f",
         "stop", 1, "the named kick stores 1 colour"),
        ("arm f completed, right", arm_f_log(right, stop=False), "f", "stop", 1,
         "FAIL arm f COMPLETED with right pixels (want STOPPED)"),
        ("arm f completed, wrong", arm_f_log(wrong, stop=False), "f", "stop", 1,
         "FAIL arm f COMPLETED with wrong pixels (want STOPPED)"),
        ("arm f completed wrong is class 2", arm_f_log(wrong, stop=False), "f", "stop", 1, "class 2 F8 corrupt"),
        ("arm f not exercised", arm_f_log("NOT EXERCISED", stop=False), "f", "stop", 1, "FAIL arm f NOT EXERCISED"),
        ("arm f beside another", arm_f_log(arms="df"), "f", "stop", 1, "image ran arms"),
        ("arm f missing", arms_log("d"), "f", "stop", 1, "arm f MISSING"),
        ("arm f stopped is no pass", arm_f_log(), "f", "pr", 1, "FAIL case 271 is FAIL; arm f STOPPED"),
        ("arm f completed right is no pass", arm_f_log(right, stop=False), "f", "pr", 1, "arm f " + right),
        ("the wait line without arm f", ATMAX_LINE + STOP_LINE % STOP_WORDS + arms_log("a"), "a", "stop", 1,
         "knob-off image printed the knob-on wait line"),
    ]


ARM_PIXELS = ("gl_test: prvariants: arm a: 3 of 480000 pixels differ; first at (1,2) from the bottom left: "
              "got 0x00000000 want 0xff0000ff\n")

# arm g's line for a kick before the sweep without a scratch of its size - prv_reuse_has_scratch()
ARM_G_STEP = ("gl_test: prvariants: arm g: step 2 (the other sizes): the 96x80 kick got no scratch of its size "
              "(want 7680 dwords, last filled 1048576, rc 0); the sweep was not run\n")

# arm h's lines for a wrong depth - prv_depth_judge()
ARM_H_DEPTH = ("gl_test: prvariants: arm h: after the sweep: 458752 of 1048576 pixels differ in depth: early 458752, "
               "early only 0, late 0\n"
               "gl_test: prvariants: arm h: after the sweep: the wrong pixels hold: the clear 0, a filler layer 458752, "
               "a late cell's opening 0, the frame before (0) 0, not drawn by the read-back 0, other 0; first at (0,128) from the bottom left: "
               "got 30000 want 6144 (of 65535), word 0xffff3075\n")

# arm i's line that says its slot kept the memory - prv_reuse_slot()
ARM_I_KEPT = ("gl_test: prvariants: arm i: the 1088x1024 slot (4456448 bytes of scratch) went to 1024x1024 (4194304 "
              "bytes): the back end held 20352 KiB before that kick and 20352 KiB after it: the slot kept its memory\n")
# and for a run that does not show it: the sweep is left out
ARM_I_NOT = ("gl_test: prvariants: arm i: the 1088x1024 slot (4456448 bytes of scratch) went to 1024x1024 (4194304 "
             "bytes): the back end held 20352 KiB before that kick and 20096 KiB after it: not shown to have kept its "
             "memory; the sweep was not run\n")


def arm_tests():
    """(name, log, --arms, wanted exit, wanted words)."""
    d1 = arm_line("d", pr=1)
    # the case line says PASS in the next logs: the arm lines alone must fail them
    passing = lambda log: log.replace("case 271 prvariants: FAIL", "case 271 prvariants: PASS")
    return [
        ("all arms pass", arms_log(), None, 0, "pr-verdict: OK"),
        ("all arms pass, line per arm", arms_log(), None, 0,
         "pr-verdict: arm d PASS layers=1220 partial_renders=2 recoveries=0"),
        ("legs' arms abd", arms_log("abd"), "abd", 0, "pr-verdict: OK"),
        ("legs' arm c", arms_log("c"), "c", 0, "pr-verdict: OK"),
        ("legs' arm e", arms_log("e"), "e", 0, "pr-verdict: arm e PASS layers=1220 partial_renders=1 recoveries=0"),
        ("legs' arm g", arms_log("g"), "g", 0, "pr-verdict: arm g PASS layers=1220 partial_renders=1 recoveries=0"),
        ("arm g not exercised", passing(ARM_G_STEP + arms_log("g", {"g": arm_line("g", "NOT EXERCISED", pr=0)})), "g", 1,
         "FAIL arm g NOT EXERCISED"),
        ("legs' arm i", ARM_I_KEPT + arms_log("i"), "i", 0,
         "pr-verdict: arm i PASS layers=1220 partial_renders=1 recoveries=0"),
        ("arm i not exercised", passing(ARM_I_NOT + arms_log("i", {"i": arm_line("i", "NOT EXERCISED", pr=0)})), "i", 1,
         "FAIL arm i NOT EXERCISED"),
        ("legs' arm h", arms_log("h"), "h", 0, "pr-verdict: arm h PASS layers=1220 partial_renders=1 recoveries=0"),
        ("arm h's depth", passing(ARM_H_DEPTH + arms_log("h", {"h": arm_line("h", "FAIL depth")})), "h", 1,
         "FAIL arm h FAIL depth"),
        ("arm h's depth is class 2", ARM_H_DEPTH + arms_log("h", {"h": arm_line("h", "FAIL depth")}), "h", 1,
         "class 2 F8 corrupt frame"),
        ("arm h's pixels", passing(arms_log("h", {"h": arm_line("h", "FAIL pixels")})), "h", 1, "FAIL arm h FAIL pixels"),
        ("arm h not exercised", passing(arms_log("h", {"h": arm_line("h", "NOT EXERCISED", pr=0)})), "h", 1,
         "FAIL arm h NOT EXERCISED"),
        ("arm h, right depth without a partial render", arms_log("h", {"h": arm_line("h", pr=0)}).replace(
            "prvariants: FAIL", "prvariants: PASS"), "h", 1, "FAIL arm h partial renders 0 (want >= 1)"),
        ("NOT EXERCISED", passing(arms_log(replace={"c": arm_line("c", "NOT EXERCISED", pr=0)})), None, 1,
         "FAIL arm c NOT EXERCISED"),
        ("NOT SUPPORTED", passing(arms_log(replace={"c": arm_line("c", "NOT SUPPORTED")})), None, 1,
         "FAIL arm c NOT SUPPORTED"),
        ("not run", passing(arms_log(replace={"b": arm_line("b", "not run")})), None, 1, "FAIL arm b not run"),
        ("missing arm", passing(arms_log(replace={"b": ""})), None, 1, "FAIL arm b is MISSING"),
        ("missing arm of the leg's", arms_log("ab"), "abd", 1, "arm d is MISSING"),
        ("image ran other arms", arms_log("abcd"), "abd", 1, 'image ran arms "abcd", want "abd"'),
        ("no total line, no --arms", "gl_test: case 271 prvariants: PASS\n" + arm_line("a") + GROW_LINE
         + STATS_LINE, None, 1, "arm d is MISSING"),
        ("verdict line cut off", passing(arms_log(replace={"a": arm_line("a")[:80] + "\n"})), None, 1,
         "arm a is MISSING"),
        ("arm d, one partial render", passing(arms_log(replace={"d": d1})), None, 1,
         "FAIL arm d partial renders 1 (want >= 2)"),
        ("arm with a recovery", passing(arms_log(replace={"a": arm_line("a", hwr=1)})), None, 1,
         "arm a GPU recoveries 1 (want 0)"),
        ("FAIL pixels is class 2", ARM_PIXELS + arms_log(replace={"a": arm_line("a", "FAIL pixels")}), None, 1,
         "class 2 F8 corrupt frame"),
    ] + [(w, passing(arms_log(replace={"a": arm_line("a", w)})), None, 1, "FAIL arm a " + w)
         for w in ("FAIL stopped", "FAIL fence timeout", "FAIL GPU recovery", "FAIL GL error", "FAIL pixels")]


def selftest():
    cases = [
        ("recoveries 0 is required for class 1", LOG_HWR, ["refusehang"], "pr", 1, "class 0"),
        ("pass log, expect pr", LOG_PASS, ["refusehang", "forcedpr"], "pr", 0,
         "pr-verdict: case refusehang PASS partial_renders=1 oom=3 hwr=0 stopped=no"),
        ("pass log, case by number", LOG_PASS, ["175"], "pr", 0, "pr-verdict: OK"),
        ("knob-off stop, expect stop", LOG_STOP, ["refusehang"], "stop", 0,
         "pr-verdict: case refusehang TIMEOUT partial_renders=0 oom=3 hwr=0 stopped=cause4"),
        ("knob-off stop, expect pr", LOG_STOP, ["refusehang"], "pr", 1, "pr-verdict: FAIL"),
        ("pass log, expect stop", LOG_PASS, ["refusehang"], "stop", 1, "no 'render: stopped'"),
        ("HWR > 0, expect pr", LOG_HWR, ["refusehang"], "pr", 1, "GPU recoveries 2 (want 0)"),
        ("partial renders 0, expect pr", LOG_PASS.replace("partial renders 1", "partial renders 0"),
         ["refusehang"], "pr", 1, "partial renders 0 (want >= 1)"),
        ("case absent", LOG_PASS, ["nosuch"], "pr", 1, "case nosuch is MISSING"),
        ("stop cause 3 is no expected stop",
         LOG_STOP.replace(STOP_WORDS, "a freelist grow past the host's table of grows"),
         ["refusehang"], "stop", 1, "stop cause 3"),
        ("stop cause 2 from the record only",
         "GPU_STOP (20) tag 2: cause 2 (out of memory with the freelist at its maximum) fence 30871 "
         "GPU recoveries 0 list 1 KiB 0\n" + GROW_LINE + STATS_LINE,
         ["refusehang"], "stop", 0, "stopped=cause2"),
        ("grow line", LOG_PASS, ["refusehang"], "pr", 0, "pr-verdict: grow requests 4 served 3 unserved 1"),
        ("at-max wait resolved, expect pr", LOG_ATMAX_PASS, ["refusehang", "forcedpr"], "pr", 0,
         "at-maximum wait resolved by partial render"),
        ("at-max wait, firmware did not render partially", LOG_ATMAX_NOPR, ["refusehang"], "pr", 1,
         "at-maximum wait: firmware did not render partially (fallback: run C config, "
         "see docs/notes/pvr-pr-atmax.md)"),
        ("at-max wait line in a knob-off log", LOG_ATMAX_KNOBOFF, ["refusehang"], "stop", 1,
         "knob-off image printed the knob-on wait line"),
        ("217 PASS", LOG_PASS + fpr_line("PASS"), ["forcedpr"], "pr", 0,
         "pr-verdict: forcedpr PASS layers=40 steps=3 partial_renders=1 recoveries=0"),
        ("217 PASS with partial renders 0", LOG_PASS + fpr_line("PASS", pr=0), ["forcedpr"], "pr", 1,
         "forcedpr partial renders 0 (want >= 1)"),
        ("217 PASS with recoveries", LOG_PASS + fpr_line("PASS", hwr=1), ["forcedpr"], "pr", 1,
         "forcedpr GPU recoveries 1 (want 0)"),
        ("217 NOT EXERCISED is no pass", LOG_PASS + fpr_line("NOT EXERCISED", pr=0), ["forcedpr"], "pr", 1,
         "forcedpr not exercised"),
        ("217 FAIL stopped", LOG_PASS + fpr_line("FAIL stopped"), ["forcedpr"], "pr", 1,
         "forcedpr FAIL stopped"),
        ("217 FAIL fence timeout", LOG_PASS + fpr_line("FAIL fence timeout"), ["forcedpr"], "pr", 1,
         "forcedpr FAIL fence timeout"),
        ("217 FAIL pixels", LOG_PASS + fpr_line("FAIL pixels") + FPR_PIXELS, ["forcedpr"], "pr", 1,
         "class 2 F8 corrupt frame"),
        ("217 FAIL depth", LOG_PASS + fpr_line("FAIL depth") + FPR_DEPTH, ["forcedpr"], "pr", 1,
         "class 2 F8 corrupt frame"),
        ("217 FAIL depth, no detail line", LOG_PASS + fpr_line("FAIL depth"), ["forcedpr"], "pr", 1,
         "class 2 F8 corrupt frame"),
        ("217 depth line alone is class 2", FAIL_CASE + FPR_DEPTH + GROW_LINE + STATS_LINE, ["refusehang"],
         "pr", 1, "class 2 F8 corrupt frame"),
        ("217 summary printed, knob off", LOG_STOP + fpr_line("FAIL stopped", pr=0), ["refusehang"],
         "stop", 0, "pr-verdict: forcedpr FAIL stopped layers=40"),
        ("none: ordinary run", LOG_NONE, ["prordinary"], "none", 0, "pr-verdict: OK"),
        ("none: a partial render", LOG_NONE.replace("partial renders 0", "partial renders 1"),
         ["268"], "none", 1, "pr-verdict: FAIL partial renders 1 (want 0)"),
        ("none: a stop", STOP_LINE % STOP_WORDS + LOG_NONE, ["268"], "none", 1,
         "pr-verdict: FAIL render stopped, cause 4"),
        ("none: case not PASS", LOG_NONE.replace("prordinary: PASS", "prordinary: FAIL"), ["268"], "none", 1,
         "pr-verdict: FAIL case 268 is FAIL"),
        ("none: GPU recoveries", LOG_NONE.replace("GPU recoveries 0", "GPU recoveries 1"), ["268"], "none", 1,
         "pr-verdict: FAIL GPU recoveries 1 (want 0)"),
        ("none: HWR counter", LOG_NONE.replace("HWR counter 0", "HWR counter 1"), ["268"], "none", 1,
         "pr-verdict: FAIL HWR counter 1 (want 0)"),
        ("none: no run-end lines", "gl_test: case 268 prordinary: PASS\n", ["268"], "none", 1,
         "no firmware UPDATE_STATS line; no GPU recoveries figure"),
    ]
    cases += [("log for " + n, t, ["refusehang"], "pr", 0 if w.startswith("class 1 ") else 1, w)
              for n, t, w in class_tests()]
    cases = [c + (None,) for c in cases]
    cases += [("271: " + n, t, ["271"], "pr", rc, w, arms) for n, t, arms, rc, w in arm_tests()]
    cases += [("271: " + n, t, ["271"], ex, rc, w, arms) for n, t, arms, ex, rc, w in stop_arm_tests()]
    failed = 0
    for name, text, cs, expect, want_rc, want, arms in cases:
        lines, bad = verdict(text, cs, expect, arms)
        out = "\n".join(lines + ["pr-verdict: " + ("OK" if not bad else "FAIL " + "; ".join(bad))])
        rc = 1 if bad else 0
        if rc == want_rc and want in out:
            print("  ok    " + name)
        else:
            failed += 1
            print("  FAIL  %s: rc %d (want %d), want %r in:\n%s" % (name, rc, want_rc, want, out))
    print("pr-verdict selftest: %s" % ("FAILED %d" % failed if failed else "all passed"))
    return 1 if failed else 0


def main(argv):
    expect = "pr"
    args = argv[1:]
    if args == ["--selftest"]:
        return selftest()
    arms = None
    while len(args) >= 2 and args[0] in ("--expect", "--arms"):
        if args[0] == "--expect":
            expect = args[1]
        else:
            arms = args[1]
        args = args[2:]
    if (expect not in ("pr", "stop", "none") or len(args) < 2
            or (arms is not None and not re.fullmatch("[a-z]+", arms))):
        print(__doc__.split("\n\n")[1], file=sys.stderr)
        return 2
    try:
        with open(args[0], encoding="utf-8", errors="replace") as fh:
            text = fh.read()
    except OSError as e:
        print("pr-verdict: %s" % e, file=sys.stderr)
        return 2
    return run(text, args[1:], expect, arms)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
