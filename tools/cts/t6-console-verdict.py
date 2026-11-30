#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Judge one NanoPC-T6 dEQP row from its console text (no board, no ssh).

  python3 -I tools/cts/t6-console-verdict.py [--timeout S --elapsed S] UART_LOG

UART_LOG is a row's console as nanopc-t6.sh saves it (<record>/uart.log).
NULs, CRs, ANSI escapes and a leading "HH:MM:SS " stamp are dropped. The
verdict is one line on stdout, `verdict=<v> key=value ...`, and the exit code:

  pass     0  start, then dEQP's "deqp: summary:" line: the run ended itself
  reset    3  start, then PSCI SYSTEM_RESET / a bootloader banner / a WDT0
              line, and no summary: the board went back before the run ended
  crash    4  start, then "ZEPHYR FATAL ERROR" and no summary
  timeout  5  start, then nothing that ends a run, and the row's time is up
              (--elapsed >= --timeout, or no --elapsed: the console ended
              silent: a hang)
  noboot   6  no start line at all (the image never ran, or the wire is dead)
  running  7  like timeout, but --elapsed is below --timeout: not over yet
  usage    2

start = T6:A..T6:B, "*** Booting Zephyr", a "t6_deqp: build" line or any
"deqp:" line. last_case is the case in progress ("Test case '<c>'" or the
last "deqp: <Status> <c>" line's successor is not known: the last begun one).
"""
import re
import sys

START = re.compile(r"\bT6:(?:A|B)|\*\*\* Booting Zephyr|\bt6_deqp: build |^deqp: ")
SUMMARY = re.compile(r"^deqp: summary: (\d+) cases begun, (\d+) with a result, (\d+) without")
FATAL = re.compile(r"ZEPHYR FATAL ERROR")
RESET = re.compile(r"PSCI SYSTEM_RESET|\bWDT0\b.*(?:fed|feeding|reset)|^U-Boot SPL|^U-Boot 20|^DDR [0-9a-f]|^NOTICE:\s+BL31|^Starting kernel")
BEGAN = re.compile(r"Test case '([^']+)'")
RESULT = re.compile(r"^deqp: (Pass|Fail|NotSupported|QualityWarning|CompatibilityWarning|ResourceError|InternalError|Crash|Timeout|Waiver|NotRun|Lost)\b")
STAMP = re.compile(r"^\d\d:\d\d:\d\d ")
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")


def lines(data):
    text = data.decode("utf-8", "replace").replace("\0", "")
    for ln in text.split("\n"):
        ln = ANSI.sub("", ln.replace("\r", ""))
        yield STAMP.sub("", ln)


def judge(data, timeout=None, elapsed=None):
    started = False
    summary = None
    fatal = reset = False
    case = "-"
    nres = 0
    for ln in lines(data):
        if not started:
            started = bool(START.search(ln))
            if not started:
                continue
        m = SUMMARY.match(ln)
        if m:
            summary = tuple(int(x) for x in m.groups())
            continue
        if summary is not None:
            continue  # after the summary only the reset follows: not a reset's evidence
        if FATAL.search(ln):
            fatal = True
        elif RESET.search(ln):
            reset = True
        m = BEGAN.search(ln)
        if m:
            case = m.group(1)
        if RESULT.match(ln):
            nres += 1
    if not started:
        return "noboot", 6, "no start line"
    if summary is not None:
        return "pass", 0, "begun=%d results=%d without=%d" % summary
    extra = "last_case=%s results=%d" % (case, nres)
    if fatal:
        return "crash", 4, extra
    if reset:
        return "reset", 3, extra
    if timeout is not None and elapsed is not None and elapsed < timeout:
        return "running", 7, extra
    return "timeout", 5, extra


def main(argv):
    timeout = elapsed = None
    pos = []
    it = iter(argv)
    for a in it:
        if a in ("--timeout", "--elapsed"):
            try:
                v = int(next(it))
            except (StopIteration, ValueError):
                print("t6-console-verdict: %s needs a number of seconds" % a, file=sys.stderr)
                return 2
            if a == "--timeout":
                timeout = v
            else:
                elapsed = v
        elif a.startswith("-"):
            print("t6-console-verdict: unknown option %s" % a, file=sys.stderr)
            return 2
        else:
            pos.append(a)
    if len(pos) != 1:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    try:
        with open(pos[0], "rb") as f:
            data = f.read()
    except OSError as e:
        print("verdict=noboot reason=no console (%s)" % e.strerror)
        return 6
    v, rc, extra = judge(data, timeout, elapsed)
    print("verdict=%s %s" % (v, extra))
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
