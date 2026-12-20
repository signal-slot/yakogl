#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""One boot of mp2_bootstate, read back from its console log as one line.

usage: python3 -I tools/probes/stm32mp257f_dk/mp2_bootstate/verdicts.py <console log>

Reads the `bootstate: ...` and `mp2_bootstate: ...` lines the probe prints
(README.md, "What it prints") wherever they stand in a line (the runner's
console log may put a prefix before them; CR line ends are fine), and
prints

    mp2_bootstate: boot result=<pass|fail|incomplete> level=<...> found=<kHz>
      set=<kHz> clk=<MHz> counter=<MHz|n/a> pll3-hse=<kHz|n/a> pll3-hsi=<kHz|n/a>
      gpucfgr=<hex|n/a> model=<hex> rev=<hex> customer=<hex> fscale=<n|n/a>
      vgpu=<mV|n/a> pd_before=<...> regs=<hash> alpha=<0xgot/0xwant/word|n/a>

on one line, then one `mp2_bootstate: ! <reason>` line for each thing that
does not hold. The level is recomputed from the four draws' `frame exact a
low b high c other d` totals as the probe computes it (main.c level_word),
and a verdict line that says another level is a reason (the probe's own
reading disagrees with its counts).

Exit status: 0 the probe's PASS line, its verdict, the end line and a level
that agrees; 3 the probe's FAIL line or a reason above; 1 the log stops
before the verdict or the end line (incomplete: a boot that hung or a log
cut short); 2 usage or an unreadable file.
"""
import re
import sys

END_RE = re.compile(r"mp2: mp2_bootstate done: PSCI SYSTEM_RESET at \d+ ms")
VERDICT_RE = re.compile(
    r"bootstate: verdict level=(\S+) found=(\S+) set=(\S+) clk=(\S+) vgpu=(\S+) "
    r"pd_before=(\S+) regs=(\S+)"
)
FRAME_RE = re.compile(
    r"bootstate: (half|mods|texel-scaled|texel-bare) pixel \(\d+,\d+\) 0x[0-9a-f]{8} "
    r"want 0x[0-9a-f]{8}; frame exact (\d+) low (\d+) high (\d+) other (\d+)"
)
ALPHA_RE = re.compile(
    r"bootstate: texel alpha scaled 0x([0-9a-f]{2}) want 0x([0-9a-f]{2}) level=(\S+)"
)
COUNTER_RE = re.compile(r"bootstate: gpu-counter (\d+|n/a)")
PLL_RE = re.compile(r"bootstate: rcc pll3-khz hse (\d+) hsi (\d+)")
GPUCFGR_RE = re.compile(r"bootstate: rcc gpucfgr (0x[0-9a-f]{8})")
ID_RE = re.compile(r"bootstate: id model (0x[0-9a-f]+) rev (0x[0-9a-f]+) customer (0x[0-9a-f]+)")
FSCALE_RE = re.compile(r"bootstate: ctl fscale (\d+)/64")
PASS_RE = re.compile(r"mp2_bootstate: PASS: ")
FAIL_RE = re.compile(r"mp2_bootstate: FAIL: (.*)")
DRAWS = ("half", "mods", "texel-scaled", "texel-bare")


def level_word(frames):
    """main.c's level_word over the totals of the draws that were read."""
    if set(frames) != set(DRAWS):
        return "other"
    seen = [any(f[i] for f in frames.values()) for i in range(4)]
    _, low, high, other = seen
    if other or (low and high):
        return "other"
    if low:
        return "low"
    if high:
        return "high"
    return "none"


def read(lines):
    """The readings of one log: a dict of fields and a list of reasons."""
    got = {
        "verdict": None,
        "frames": {},
        "alpha": None,
        "counter": "n/a",
        "pll3-hse": "n/a",
        "pll3-hsi": "n/a",
        "gpucfgr": "n/a",
        "model": "n/a",
        "rev": "n/a",
        "customer": "n/a",
        "fscale": "n/a",
        "pass": False,
        "fail": None,
        "end": False,
    }
    for line in lines:
        m = VERDICT_RE.search(line)
        if m:
            got["verdict"] = m.groups()
            continue
        m = FRAME_RE.search(line)
        if m:
            got["frames"][m.group(1)] = tuple(int(m.group(i)) for i in range(2, 6))
            continue
        m = ALPHA_RE.search(line)
        if m:
            got["alpha"] = m.groups()
            continue
        m = COUNTER_RE.search(line)
        if m:
            got["counter"] = m.group(1)
            continue
        m = PLL_RE.search(line)
        if m:
            got["pll3-hse"], got["pll3-hsi"] = m.group(1), m.group(2)
            continue
        m = GPUCFGR_RE.search(line)
        if m:
            got["gpucfgr"] = m.group(1)
            continue
        m = ID_RE.search(line)
        if m:
            got["model"], got["rev"], got["customer"] = m.groups()
            continue
        m = FSCALE_RE.search(line)
        if m:
            got["fscale"] = m.group(1)
            continue
        if PASS_RE.search(line):
            got["pass"] = True
            continue
        m = FAIL_RE.search(line)
        if m:
            got["fail"] = m.group(1).strip()
            continue
        if END_RE.search(line):
            got["end"] = True
    return got


def judge(got):
    """(result, exit status, reasons)."""
    reasons = []
    if got["fail"] is not None:
        reasons.append("the probe failed: " + got["fail"])
    if got["verdict"] is None or not got["end"]:
        missing = [w for w, ok in (("verdict", got["verdict"]), ("end line", got["end"])) if not ok]
        reasons.append("no " + " and no ".join(missing) + ": the log stops early")
        status = 3 if got["fail"] is not None else 1
        return ("fail" if status == 3 else "incomplete"), status, reasons
    if got["fail"] is None:
        if not got["pass"]:
            reasons.append("neither PASS nor FAIL before the end line")
        want = level_word(got["frames"])
        if got["verdict"][0] != want:
            reasons.append(
                "verdict level=%s but the frames' counts give %s" % (got["verdict"][0], want)
            )
    if got["alpha"] is not None and got["alpha"][2] != alpha_word(*got["alpha"][:2]):
        reasons.append(
            "alpha level=%s but 0x%s against want 0x%s gives %s"
            % (got["alpha"][2], got["alpha"][0], got["alpha"][1], alpha_word(*got["alpha"][:2]))
        )
    if reasons:
        return "fail", 3, reasons
    return "pass", 0, reasons


def alpha_word(have, want):
    """main.c's alpha_word: none within +-2 of the want, else excess or short."""
    d = int(have, 16) - int(want, 16)
    return "none" if abs(d) <= 2 else "excess" if d > 0 else "short"


def summary(got, result):
    a = got["alpha"]
    v = got["verdict"] or ("n/a",) * 7
    return (
        "mp2_bootstate: boot result=%s level=%s found=%s set=%s clk=%s counter=%s "
        "pll3-hse=%s pll3-hsi=%s gpucfgr=%s model=%s rev=%s customer=%s fscale=%s "
        "vgpu=%s pd_before=%s regs=%s alpha=%s"
        % (
            result,
            v[0],
            v[1],
            v[2],
            v[3],
            got["counter"],
            got["pll3-hse"],
            got["pll3-hsi"],
            got["gpucfgr"],
            got["model"],
            got["rev"],
            got["customer"],
            got["fscale"],
            v[4],
            v[5],
            v[6],
            "0x%s/0x%s/%s" % a if a else "n/a",
        )
    )


def main(argv):
    if len(argv) != 2:
        print(__doc__.splitlines()[2], file=sys.stderr)
        return 2
    try:
        with open(argv[1], encoding="utf-8", errors="replace", newline="") as f:
            lines = f.read().splitlines()
    except OSError as e:
        print("mp2_bootstate: cannot read %s: %s" % (argv[1], e.strerror), file=sys.stderr)
        return 2
    got = read(lines)
    result, status, reasons = judge(got)
    print(summary(got, result))
    for r in reasons:
        print("mp2_bootstate: ! " + r)
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv))
