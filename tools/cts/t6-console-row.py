#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Read one NanoPC-T6 dEQP row's console: did the run start, end, reset or hang?

  python3 -I tools/cts/t6-console-row.py [--label L] [--elapsed S --timeout S] CONSOLE
  python3 -I tools/cts/t6-console-row.py --header

CONSOLE is the row's serial console as captured (uart.log or console.txt of
the row's run directory, from the jump until the board is back in Armbian;
NULs and CRs are dropped). One tab-separated line is printed:

  label  status  seconds  result  exit_line

The lines read are the image's own (driver/zephyr/lib/board/nanopc_t6/
nanopc_t6.c, board_nanopc_t6.c, driver/samples/zephyr/deqp/src/):

  start  `T6:A` (the image's first raw line), `T6:B console up`,
         `t6_deqp: build <describe>` or `*** Booting Zephyr OS`
  end    `t6: <why>: PSCI SYSTEM_RESET at N ms (F feeds)`, the image's own
         reset back to Linux at the end of its run; or `deqp: OK|FAILED
         (rc=N)`, the sample's last line before it, when no PSCI line
         follows (a cut capture; what follows it is the end's reset)
  reset  after the start and before an end: `t6: feeding stopped at N ms
         after F feeds (lifetime over|no progress)` (WDT0 resets the SoC),
         `board: fatal error`, `t6: WDT0 arming FAILED`, dEQP's `FATAL
         ERROR` / `deqp: fatal` / `deqp: exception`, or the board starting
         again (`U-Boot SPL`, `U-Boot 20xx.`, `DDR ` training banner,
         `Booting Linux on physical CPU`) with no end line before it

status, the first rule that matches:

  done     an end line came first (the run reached its own reset; the
           dEQP verdicts are in the line `deqp: done: ...`)
  reset    a reset line came first (the run did not end by itself)
  hang     started, neither an end nor a reset, and --elapsed is at least
           --timeout (the row's time is up), or no --timeout was given (the
           capture is closed: what it holds is all there is)
  running  started, neither yet, --elapsed below --timeout (a live capture)
  noboot   no start line (with --timeout: only once the time is up; before
           that `running`)

seconds: the uptime of the end or reset line in whole seconds (its N ms), else
--elapsed for a hang, else '-'. result: `P/F/NS/W` from `deqp: done: P passed,
F failed, NS not supported, W warnings`, else '-'. exit_line: the line that
decided the status (the last line for hang, '-' for an empty capture), at
most 200 characters, tabs replaced.

Exit 0 whatever the status (2 for a usage error or an unreadable file).
Self-test: tools/cts/t6-console-row-selftest.sh (cts-selftest.sh check 20d).
"""
import argparse
import re
import sys

HEADER = "label\tstatus\tseconds\tresult\texit_line"
EXIT_LINE_MAX = 200

RE_START = re.compile(r"^T6:A\b|T6:B console up|\bt6_deqp: build |\*\*\* Booting Zephyr OS")
RE_END_PSCI = re.compile(r"\bt6: [^:]+: PSCI SYSTEM_RESET at (\d+) ms")
RE_END_RC = re.compile(r"\bdeqp: (?:OK|FAILED) \(rc=-?\d+\)")
RE_DONE = re.compile(
    r"\bdeqp: done: (\d+) passed, (\d+) failed, (\d+) not supported, (\d+) warnings"
)
RE_RESET_MS = re.compile(
    r"\bt6: feeding stopped at (\d+) ms after \d+ feeds \((?:lifetime over|no progress)\)"
)
RE_RESET = re.compile(
    r"\bboard: fatal error \d+|\bt6: WDT0 arming FAILED|^FATAL ERROR|\bdeqp: fatal\b|"
    r"\bdeqp: exception\b"
)
RE_REBOOT = re.compile(r"U-Boot SPL|\bU-Boot 20\d\d\.|^DDR [Vv0-9]|Booting Linux on physical CPU")


def clean(line):
    line = line.replace("\t", " ").strip()
    return line[:EXIT_LINE_MAX] if line else "-"


def classify(text, elapsed=None, timeout=None):
    """(status, seconds, result, exit_line) of one row's console text."""
    started = False
    end_rc = None
    result = "-"
    last = None
    for raw in text.replace("\x00", "").replace("\r", "").splitlines():
        line = raw.strip()
        if not line:
            continue
        last = line
        m = RE_DONE.search(line)
        if m:
            result = "/".join(m.groups())
        if not started:
            if RE_START.search(line):
                started = True
            continue
        m = RE_END_PSCI.search(line)
        if m:
            return "done", str(int(m.group(1)) // 1000), result, clean(line)
        if RE_END_RC.search(line):
            # the sample's end: its PSCI line, with the uptime, follows
            end_rc = clean(line)
            continue
        if end_rc:
            # after the end, whatever comes (the board starting again) is the
            # end's reset, not a reset of the run
            continue
        m = RE_RESET_MS.search(line)
        if m:
            return "reset", str(int(m.group(1)) // 1000), result, clean(line)
        if RE_RESET.search(line) or RE_REBOOT.search(line):
            return "reset", "-", result, clean(line)
    if end_rc:
        return "done", "-", result, end_rc
    up = timeout is None or (elapsed is not None and elapsed >= timeout)
    if not up:
        return "running", "-", result, clean(last or "")
    secs = str(elapsed) if elapsed is not None else "-"
    if not started:
        return "noboot", secs, result, clean(last or "")
    return "hang", secs, result, clean(last or "")


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--header", action="store_true", help="print the column names and stop")
    ap.add_argument("--label", default="-", help="the row's label (first column)")
    ap.add_argument("--elapsed", type=int, help="seconds since the row started (host clock)")
    ap.add_argument("--timeout", type=int, help="the row's timeout in seconds")
    ap.add_argument("console", nargs="?")
    a = ap.parse_args(argv)
    if a.header:
        print(HEADER)
        return 0
    if not a.console:
        ap.error("no CONSOLE file")
    if (a.timeout is None) != (a.elapsed is None):
        ap.error("--elapsed and --timeout go together")
    try:
        with open(a.console, "rb") as f:
            text = f.read().decode("utf-8", "replace")
    except OSError as e:
        print("t6-console-row: %s: %s" % (a.console, e.strerror), file=sys.stderr)
        return 2
    status, secs, result, line = classify(text, a.elapsed, a.timeout)
    print("\t".join((a.label, status, secs, result, line)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
