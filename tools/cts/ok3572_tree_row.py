#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Read one Forlinx OK3572-C dEQP row's console: did the run start, end, reset or hang?

  python3 -I tools/cts/ok3572_tree_row.py [--label L] [--back] CONSOLE
  python3 -I tools/cts/ok3572_tree_row.py --header
  python3 -I tools/cts/ok3572_tree_row.py --merge OUT.tsv RECORDS_DIR...

The NanoPC-T6's reader (tools/cts/t6-console-row.py) with the OK3572-C's
lines: the same rules, statuses, columns and merge, loaded as a second
instance of that file whose line patterns are this board's
(driver/zephyr/lib/board/ok3572_c/ok3572_c.c, driver/samples/zephyr/deqp/
src/mali_board.c). t6-console-row.py's header says the statuses (done,
reset, hang, console-lost, noboot) and the merge rule; nothing of it is
copied here and the T6's own reader is not changed.

  start  `OK3572:A1` (the image's first raw line), `OK3572:B console up`,
         `ok3572_deqp: build <describe>` or `*** Booting Zephyr OS`
  end    `ok3572_c: <why>: PSCI SYSTEM_RESET at N ms (F feeds)`, or
         `deqp: OK|FAILED (rc=N)` when no PSCI line follows
  reset  `ok3572_c: feeding stopped at N ms after F feeds (...)` (WDT0
         resets the SoC), `ok3572_c: WDT0 arming FAILED`, `board: fatal
         error`, dEQP's `FATAL ERROR` / `deqp: fatal` / `deqp: exception`,
         or the board starting again (U-Boot, DDR training, Linux) with no
         end line before it

In pstore mode (OK3572_IMAGE_CONSOLE=pstore) the image's console is the run
directory's image-console.txt: it follows console.txt when that lacks the
image's output (a result or end line) and starts with `OK3572:B console up`.
The console of a run directory of `tools/board.sh ok3572-c run` is its
console.txt ("HH:MM:SS line", derived from console.ts), else console.raw:
the stamp is taken off every line before it is read. That capture holds the
whole cycle (Linux's reboot, U-Boot and the typed lines, the image, the boot
back into Linux); read_capture() returns the image's part of it (cut()), so a
slice keeps the image's lines only. A row whose board came back into Linux
(meta.txt back=1) and whose capture has no start line (U-Boot was not
stopped: board.sh's no_prompt) is console-lost with --back, so
`ok3572-deqp-images.sh --run --rerun-lost-of` takes it again.

Exit 0 whatever the status (2 for a usage error or an unreadable file).
Self-test: tools/cts/ok3572-tree-selftest.sh.
"""
import argparse
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def _load_t6_reader():
    """a fresh instance of t6-console-row.py (never the T6's own module object)
    with the OK3572-C's line patterns"""
    spec = importlib.util.spec_from_file_location("ok3572_console_row", os.path.join(HERE, "t6-console-row.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    m.RE_START = re.compile(r"\bOK3572:A1\b|OK3572:B console up|\bok3572_deqp: build |\*\*\* Booting Zephyr OS")
    m.RE_END_PSCI = re.compile(r"\bok3572_c: [^:]+: PSCI SYSTEM_RESET at (\d+) ms")
    m.RE_RESET_MS = re.compile(r"\bok3572_c: feeding stopped at (\d+) ms after \d+ feeds\b")
    m.RE_RESET = re.compile(
        r"\bboard: fatal error \d+|\bok3572_c: WDT0 arming FAILED|^FATAL ERROR|\bdeqp: fatal\b|"
        r"\bdeqp: exception\b")
    return m


row = _load_t6_reader()
_classify_t6 = row.classify

# console.txt's stamp (board.sh's console_from_ts): "HH:MM:SS " in front of every line
STAMP = re.compile(r"^\d\d:\d\d:\d\d ?", re.M)
# U-Boot's line before the jump (`go`): the slice's console starts there
RE_GO = re.compile(r"^## Starting application at ")


def unstamp(text):
    return STAMP.sub("", text.replace("\x00", "").replace("\r", ""))


def classify(text, elapsed=None, timeout=None, back=False):
    return _classify_t6(unstamp(text), elapsed, timeout, back)


def cut(text):
    """the image's part of a whole-cycle capture: from U-Boot's `## Starting
    application` (else the first start line) to the end line, or else to the
    first line of the board starting again, or else to the capture's end;
    the text itself when no start line is in it"""
    lines = unstamp(text).split("\n")
    first = None
    for i, l in enumerate(lines):
        s = l.strip()
        if first is None and RE_GO.match(s):
            first = i
        if row.RE_START.search(s):
            first = i if first is None else first
            break
    else:
        return "\n".join(lines)
    last = len(lines)
    started = False
    for j in range(first, len(lines)):
        s = lines[j].strip()
        if not started:
            started = bool(row.RE_START.search(s))
            continue
        if row.RE_END_PSCI.search(s) or row.RE_REBOOT.search(s):
            last = j + 1
            break
    body = "\n".join(lines[first:last])
    return body if body.endswith("\n") else body + "\n"


def back_of(rd):
    """the board came back into Linux after the row (board.sh's meta.txt
    back=1) and the row was not stopped as NEEDS-PERSON (rc_cycle=5)"""
    try:
        with open(os.path.join(rd, "meta.txt"), encoding="utf-8", errors="replace") as f:
            meta = f.read().splitlines()
    except OSError:
        return False
    rc = [l[len("rc_cycle="):] for l in meta if l.startswith("rc_cycle=")]
    if rc and rc[-1] == "5":
        return False
    return "back=1" in meta


# the first line of the image's console copy in pstore (tools/ok3572_uboot_console.py's
# IMAGE_FIRST): a file that starts otherwise is a Linux boot's console, not the image's
IMAGE_FIRST = "OK3572:B console up"


def serial_has_image(text):
    """the serial copy holds the image's own output: a result line or an end line"""
    for l in unstamp(text).split("\n"):
        s = l.strip()
        if row.RE_CASE.match(s) or row.RE_END_PSCI.search(s) or row.RE_END_RC.search(s):
            return True
    return False


def with_image(text, image):
    """text (the serial copy, or None) with the pstore copy of the image's console
    (board.sh's image-console.txt, OK3572_IMAGE_CONSOLE=pstore) after it, when the
    serial copy lacks the image's output and the file is the image's; else text"""
    if image is None or (text is not None and serial_has_image(text)):
        return text
    img = image.replace("\x00", "").replace("\r", "")
    if not img.lstrip().startswith(IMAGE_FIRST):
        return text
    if text is None:
        return img
    last = [l for l in unstamp(text).split("\n") if l.strip()]
    if last and last[-1].strip().startswith(IMAGE_FIRST):
        # the serial copy ends at the line the image's copy begins with
        img = img.lstrip().partition("\n")[2]
    return (text if text.endswith("\n") else text + "\n") + img


def image_text(rd):
    f = os.path.join(rd, "image-console.txt")
    if os.path.isfile(f):
        with open(f, "rb") as fh:
            return fh.read().decode("utf-8", "replace")
    return None


def console_text(rd):
    text = None
    for n in ("console.txt", "console.raw"):
        f = os.path.join(rd, n)
        if os.path.isfile(f):
            with open(f, "rb") as fh:
                text = fh.read().decode("utf-8", "replace")
            break
    return with_image(text, image_text(rd))


def read_capture(rd, back_default=None):
    """(verdict, the image's part of the console) of run directory rd, or None
    without a console; the verdict from console-row.txt, else read now"""
    text = console_text(rd)
    if text is None:
        return None
    verdict = None
    try:
        with open(os.path.join(rd, "console-row.txt"), encoding="utf-8") as fh:
            lines = fh.read().splitlines()
        if len(lines) >= 2:
            verdict = lines[1].split("\t")[1]
    except (OSError, IndexError):
        pass
    if verdict is None:
        verdict = classify(text, back=back_of(rd) if back_default is None else back_default)[0]
    return verdict, cut(text)


# the instance's merge() and the slice writer's best_captures() read through these
row.classify = classify
row.read_capture = read_capture


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--header", action="store_true", help="print the column names and stop")
    ap.add_argument("--label", default="-", help="the row's label (first column)")
    ap.add_argument("--back", action="store_true",
                    help="the board came back into Linux after the row: a capture with no end is console-lost")
    ap.add_argument("--merge", metavar="OUT.tsv", help="merge the per-case statuses of the records directories given as arguments")
    ap.add_argument("--image", metavar="FILE",
                    help="the image's console from pstore (image-console.txt), taken when CONSOLE lacks the image's output")
    ap.add_argument("console", nargs="*")
    a = ap.parse_args(argv)
    if a.header:
        print(row.HEADER)
        return 0
    if a.merge:
        if not a.console:
            ap.error("--merge needs at least one records directory")
        return row.merge(a.merge, a.console)
    if len(a.console) != 1:
        ap.error("one CONSOLE file")
    try:
        with open(a.console[0], "rb") as f:
            text = f.read().decode("utf-8", "replace")
    except OSError as e:
        print("ok3572_tree_row: %s: %s" % (a.console[0], e.strerror), file=sys.stderr)
        return 2
    if a.image:
        try:
            with open(a.image, "rb") as f:
                text = with_image(text, f.read().decode("utf-8", "replace"))
        except OSError:
            pass
    status, secs, result, line = classify(text, back=a.back)
    print("\t".join((a.label, status, secs, result, line)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
