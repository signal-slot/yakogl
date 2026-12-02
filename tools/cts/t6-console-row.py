#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Read one NanoPC-T6 dEQP row's console: did the run start, end, reset or hang?

  python3 -I tools/cts/t6-console-row.py [--label L] [--elapsed S --timeout S] CONSOLE
  python3 -I tools/cts/t6-console-row.py [--back] ... CONSOLE
  python3 -I tools/cts/t6-console-row.py --header
  python3 -I tools/cts/t6-console-row.py --merge OUT.tsv RECORDS_DIR...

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
  console-lost
           with --back (the board came back into Armbian after the row, so
           the image's run was over by itself): what would be `hang` or
           `noboot`, a capture that holds no end marker although the row
           finished. The console went silent (the adapter's link, #11686); it
           is neither a pass nor a fail of the row, and its dEQP lines may be
           incomplete. The runner rerun list takes these rows
           (t6-deqp-images.sh --run --rows / --rerun-lost-of).

--merge OUT.tsv DIR...: merge per-case statuses of several records
directories (the first is the earlier run, the others reruns) into OUT.tsv.
Every run directory <YYYYMMDD-HHMM>-<label>-<sha8>[.x] below each DIR is one
capture of its row (console.txt, else uart.log; its verdict from
console-row.txt, else read now). The rule board-rerun-2 used by hand: per
row the captures are ordered from the cleanest (done, then reset, then hang,
then console-lost, then noboot; within a status the one with more result
lines, then the later DIR, then the later directory name), and each case
takes its status from the cleanest capture that has a result line for it
(`deqp: <Status> <case>`). OUT.tsv: header, then
`case status row capture verdict` per case, sorted by case; the summary
(rows, cases, rows still without an end) goes to stdout.

seconds: the uptime of the end or reset line in whole seconds (its N ms), else
--elapsed for a hang, else '-'. result: `P/F/NS/W` from `deqp: done: P passed,
F failed, NS not supported, W warnings`, else '-'. exit_line: the line that
decided the status (the last line for hang, '-' for an empty capture), at
most 200 characters, tabs replaced.

Exit 0 whatever the status (2 for a usage error or an unreadable file).
Self-test: tools/cts/t6-console-row-selftest.sh (cts-selftest.sh check 20d).
"""
import argparse
import os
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
RE_CASE = re.compile(
    r"^deqp: (Pass|Fail|NotSupported|QualityWarning|CompatibilityWarning|"
    r"InternalError|ResourceError|Crash|Timeout) (\S+)"
)
RE_RUNDIR = re.compile(r"^\d{8}-\d{4}-(.+)-[0-9a-f]{8}(?:\..*)?$")
# cleanest first
ORDER = ["done", "reset", "hang", "console-lost", "noboot", "running"]
RE_REBOOT = re.compile(r"U-Boot SPL|\bU-Boot 20\d\d\.|^DDR [Vv0-9]|Booting Linux on physical CPU")


def clean(line):
    line = line.replace("\t", " ").strip()
    return line[:EXIT_LINE_MAX] if line else "-"


def classify(text, elapsed=None, timeout=None, back=False):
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
    if back:
        # the board is back in Armbian: the run ended by itself, only its
        # end marker did not reach the capture
        return "console-lost", secs, result, clean(last or "")
    if not started:
        return "noboot", secs, result, clean(last or "")
    return "hang", secs, result, clean(last or "")


def case_lines(text):
    """{case: last status} of the result lines of one capture; a last line cut
    mid-line (no newline) is not read, its name may be cut."""
    raw = text.replace("\x00", "").replace("\r", "").splitlines()
    if raw and text[-1] not in "\r\n" and RE_CASE.match(raw[-1].strip()):
        raw.pop()
    got = {}
    for l in raw:
        m = RE_CASE.match(l.strip())
        if m:
            got[m.group(2)] = m.group(1)
    return got


def read_capture(rd, back_default=False):
    """(verdict, text) of run directory rd, or None without a console."""
    text = None
    for n in ("console.txt", "uart.log"):
        f = os.path.join(rd, n)
        if os.path.isfile(f):
            with open(f, "rb") as fh:
                text = fh.read().decode("utf-8", "replace")
            break
    if text is None:
        return None
    verdict = None
    try:
        with open(os.path.join(rd, "console-row.txt")) as fh:
            lines = fh.read().splitlines()
        if len(lines) >= 2:
            verdict = lines[1].split("\t")[1]
    except (OSError, IndexError):
        pass
    if verdict is None:
        verdict = classify(text, back=back_default)[0]
    return verdict, text


def merge(out, dirs):
    caps = {}  # row -> [(rank, n_results, dir_index, name, verdict, rundir, cases)]
    for di, d in enumerate(dirs):
        try:
            names = sorted(os.listdir(d))
        except OSError as e:
            print("t6-console-row: %s: %s" % (d, e.strerror), file=sys.stderr)
            return 2
        for name in names:
            m = RE_RUNDIR.match(name)
            rd = os.path.join(d, name)
            if not m or not os.path.isdir(rd):
                continue
            r = read_capture(rd)
            if r is None:
                continue
            verdict, text = r
            cases = case_lines(text)
            rank = ORDER.index(verdict) if verdict in ORDER else len(ORDER)
            caps.setdefault(m.group(1), []).append((rank, -len(cases), -di, _inv(name), verdict, rd, cases))
    result = {}
    unfinished = []
    for row in sorted(caps):
        cl = sorted(caps[row])
        if cl[0][4] != "done":
            unfinished.append("%s %s" % (row, cl[0][4]))
        for c in cl:
            for case, st in c[6].items():
                if case not in result:
                    result[case] = (st, row, c[5], c[4])
    with open(out, "w") as f:
        f.write("case\tstatus\trow\tcapture\tverdict\n")
        for case in sorted(result):
            st, row, rd, v = result[case]
            f.write("%s\t%s\t%s\t%s\t%s\n" % (case, st, row, rd, v))
    print("t6-console-row: --merge: %d rows, %d cases in %s; rows whose best capture has no end: %d%s"
          % (len(caps), len(result), out, len(unfinished), (" (" + ", ".join(unfinished) + ")") if unfinished else ""))
    return 0


class _inv(str):
    """a string that sorts in reverse: the later directory name first"""
    def __lt__(self, o):
        return str.__gt__(self, o)

    def __gt__(self, o):
        return str.__lt__(self, o)


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--header", action="store_true", help="print the column names and stop")
    ap.add_argument("--label", default="-", help="the row's label (first column)")
    ap.add_argument("--elapsed", type=int, help="seconds since the row started (host clock)")
    ap.add_argument("--timeout", type=int, help="the row's timeout in seconds")
    ap.add_argument("--back", action="store_true",
                    help="the board came back into Armbian after the row: a capture with no end is console-lost")
    ap.add_argument("--merge", metavar="OUT.tsv", help="merge the per-case statuses of the records directories given as arguments")
    ap.add_argument("console", nargs="*")
    a = ap.parse_args(argv)
    if a.header:
        print(HEADER)
        return 0
    if a.merge:
        if not a.console:
            ap.error("--merge needs at least one records directory")
        return merge(a.merge, a.console)
    if len(a.console) != 1:
        ap.error("one CONSOLE file")
    a.console = a.console[0]
    if (a.timeout is None) != (a.elapsed is None):
        ap.error("--elapsed and --timeout go together")
    try:
        with open(a.console, "rb") as f:
            text = f.read().decode("utf-8", "replace")
    except OSError as e:
        print("t6-console-row: %s: %s" % (a.console, e.strerror), file=sys.stderr)
        return 2
    status, secs, result, line = classify(text, a.elapsed, a.timeout, a.back)
    print("\t".join((a.label, status, secs, result, line)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
