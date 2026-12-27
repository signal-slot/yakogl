#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""dEQP-GLES2 on the Orange Pi Zero 2W, a row a boot (README.md beside this).

  opi_deqp.py run <dir> --image <zephyr.bin> [--only GLOB]... [--rows N]
  opi_deqp.py status <dir> [--only GLOB]...
  opi_deqp.py slice <dir> <tools/cts/log/...> --commit SHA --date YYYY-MM-DD

run: the first cases of tools/cts/gles2-mustpass.txt that <dir> has no result
for go into the image's case slot; the image is copied to the board, armed and
booted (../noua/noua.sh); once Linux is back the console's zone is collected and
decoded; and again, until every case has a result or N rows ran. It can be
stopped at any time: the same command goes on where <dir> is. BOARD in the
environment is the ssh name of the board as root, with noua.sh installed.

<dir>/row-NNNN has a row's names.txt (what was asked), armed (noua's run id),
region.bin and rtc.bin (what came back), console.txt (the console, its records
as the tree's "deqp: <Status> <case>" lines) and result.tsv, written last.

Exit 0: every case asked for has a result; 1: some have none yet; 2: usage;
3: the board needs a hand, the message says what.
"""
import argparse
import fnmatch
import hashlib
import importlib.util
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "../../../.."))
MUSTPASS = os.path.join(REPO, "tools/cts/gles2-mustpass.txt")
NOUA = "/root/noua/noua.sh"


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


nl = load("noua_log", os.path.join(HERE, "../noua/noua_log.py"))
slot = load("deqp_slot", os.path.join(REPO, "tools/cts/mp2-deqp-slot.py"))

# driver/samples/zephyr/deqp/src/deqp_log.c, DEQP_ROW_RECORD
BEGIN = re.compile(r"@(\d+) ([0-9a-f]{16})")
RESULT = re.compile(r"=([A-Za-z]+) (\d+)(?: lost=(\d+))?(?: (.*))?")
# src/zero2w_board.c and orangepi_zero2w.c
TOO_LONG = "deqp: the case took more than "
LIFETIME = "orangepi_zero2w: lifetime over"
FULL = "orangepi_zero2w: the log is full, the row is over"
# noua_log.py's lines for what the console lacks
HOLE = re.compile(r"^\[noua: records? .*(?:overwritten|lost)", re.M)

# How many cases a row asks for: what the console's zone holds of them when they
# pass. ROW_LOG: the start of an image (1.5 KiB), and the 8 KiB at which
# zero2w_board.c ends the row. Cases that fail or print take more: that row ends
# earlier, and the cases left are the next row's.
CASE_LOG = len("@1000 0123456789abcdef\n=Pass 99999\n")
ROW_LOG = 2048 + 8192
DONE = "deqp: done: "
MARKS = "deqp: marks: "


def batch():
    return ((nl.ZONE_BYTES // nl.SLOT - 1) * nl.TEXT - ROW_LOG) // CASE_LOG


class Hand(Exception):
    """The board needs a person."""


def fnv(name):
    h = 0xCBF29CE484222325
    for c in name.encode("ascii"):
        h = (h ^ c) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    return h


def read(path, mode="r"):
    with open(path, mode) as f:
        return f.read()


def write(path, data):
    with open(path + ".new", "wb" if isinstance(data, bytes) else "w") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.replace(path + ".new", path)


def mustpass(only):
    names = [s for s in read(MUSTPASS).split("\n") if s.startswith("dEQP-")]
    return [n for n in names if not only or any(fnmatch.fnmatchcase(n, g) for g in only)]


def decode(text, names, ended):
    """({case: (status, ms, detail)}, the console with the names in it).

    `ended`: why the image has no end of its own, or None. A record names its
    case by the hash of the name, so a record that was lost shifts nothing.
    The cases without an outcome are not in the result: they were not run, or
    the console lacks the place where their records could be.
    """
    by_hash = {fnv(n): n for n in names}
    if len(by_hash) != len(names):
        raise ValueError("two names of the row have one hash")
    got, out, running = {}, [], None
    lines = text.split("\n")
    for line, after in zip(lines, lines[1:] + [""]):
        if line and after.startswith("[noua: record"):
            running = None  # cut off
            out.append(line)
            continue
        b, r = BEGIN.fullmatch(line), RESULT.fullmatch(line)
        if b:
            running = by_hash.get(int(b[2], 16))
            if running is None:
                out.append("[opi_deqp: case %s of the run is not in the row: hash %s]" % (b[1], b[2]))
        elif r and running:
            detail = [] if r[1] == "Pass" else [(r[4] or "").replace("\t", " ").strip()]
            if r[3]:
                detail.insert(0, "GPU work lost during this case: " + r[3])
            got[running] = (r[1], r[2], "; ".join(d for d in detail if d))
            out.append("deqp: %s %s" % (r[1], running))
            running = None
        else:
            if line.startswith("[noua: record"):
                running = None  # what follows need not be this case's
            out.append(line)
    if TOO_LONG in text and running:
        got[running] = ("Timeout", "-", "the case took longer than the image lets one take")
    elif DONE in text and not HOLE.search(text):
        for n in names:
            got.setdefault(n, ("NoResult", "-", "the row ended without this case"))
    elif running and ended and LIFETIME not in text:
        got[running] = ("Crash", "-", ended)
    return got, "\n".join(out)


def again(text):
    """Why cases of the row are left for the next one."""
    if HOLE.search(text):
        return "the console lacks records, theirs could be among them"
    if FULL in text:
        return "the log zone was full"
    if LIFETIME in text:
        return "the image's lifetime was over"
    return "the row ended before them"


def tsv(got):
    return "".join("%s\t%s\t%s\t%s\n" % ((n,) + got[n]) for n in sorted(got))


def untsv(path):
    return {f[0]: tuple(f[1:]) for f in (s.split("\t") for s in read(path).split("\n") if s)}


class Session:
    def __init__(self, top):
        self.top = top
        os.makedirs(top, exist_ok=True)

    def rows(self):
        return sorted(d for d in os.listdir(self.top) if re.fullmatch(r"row-\d{4}", d))

    def path(self, *p):
        return os.path.join(self.top, *p)

    def results(self):
        got = {}
        for r in self.rows():
            if os.path.exists(self.path(r, "result.tsv")):
                here = untsv(self.path(r, "result.tsv"))
                # a missing record is no result, whoever wrote it down as one
                if "NoResult" in (v[0] for v in here.values()) and HOLE.search(read(self.path(r, "console.txt"))):
                    here = {n: v for n, v in here.items() if v[0] != "NoResult"}
                for n, v in here.items():
                    got.setdefault(n, v)
        return got

    def same_image(self, image):
        digest = hashlib.sha256(image).hexdigest()
        p = self.path("image.sha256")
        if not os.path.exists(p):
            write(p, digest + "\n")
        elif read(p).strip() != digest:
            raise SystemExit("%s was begun with another image: take another directory" % self.top)

    def room(self, batch):
        """How many cases the next row takes: after a row that left no record at
        all, a quarter of it, so that the case that does it is found."""
        n = batch
        for r in reversed(self.rows()):
            if not os.path.exists(self.path(r, "lost")):
                break
            n = min(n, max(1, len(read(self.path(r, "names.txt")).split()) // 4))
        return n

    def empty(self, row):
        """The row's console came back, and no case has an outcome in it."""
        p = self.path(row, "result.tsv")
        return os.path.exists(p) and not os.path.getsize(p) and not os.path.exists(self.path(row, "lost"))

    def finish(self, row, region, rtc):
        """Decode what came back into the row's result.tsv."""
        names = read(self.path(row, "names.txt")).split()
        rc, verdict, report, text = nl.judge(region, rtc, "run")
        ended = None if "verdict PASS" in "\n".join(report) else verdict
        got, console = decode(text, names, ended)
        write(self.path(row, "console.txt"), console + "\n" + "\n".join(report) + "\nVERDICT: %s\n" % verdict)
        if not text:
            self.lose(row, verdict)
        else:
            write(self.path(row, "result.tsv"), tsv(got))
        return got, verdict

    def lose(self, row, why):
        """The row left no case on record."""
        names = read(self.path(row, "names.txt")).split()
        write(self.path(row, "lost"), why + "\n")
        got = {}
        if len(names) == 1 and self.results():  # the image does work
            got = {names[0]: ("Crash", "-", "alone in a row, and nothing on record: " + why)}
        write(self.path(row, "result.tsv"), tsv(got))


class Board:
    def __init__(self, name, wait):
        self.name, self.wait = name, wait

    def ssh(self, *cmd, check=True):
        r = subprocess.run(["ssh", "-o", "ConnectTimeout=5", "-o", "BatchMode=yes", self.name, *cmd],
                           text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        if check and r.returncode:
            raise Hand("%s: %s" % (" ".join(cmd), (r.stderr or r.stdout).strip()))
        return r.stdout.strip() if r.returncode == 0 else None

    def boot_id(self):
        """(the running Linux's boot id or None, why there is none)"""
        try:
            return self.ssh("cat", "/proc/sys/kernel/random/boot_id"), None
        except Hand as e:
            return None, str(e).rsplit(":", 1)[-1].strip() or "no answer"

    def copy(self, src, dst):
        if subprocess.run(["scp", "-q", "-o", "BatchMode=yes", src, dst]).returncode:
            raise Hand("scp failed: is the board up?")

    def arm(self, image):
        self.copy(image, "%s:/root/noua/deqp.bin" % self.name)
        said = self.ssh("sh", NOUA, "image", "/root/noua/deqp.bin")
        if hashlib.sha256(read(image, "rb")).hexdigest() not in said:
            raise Hand("the image on the board is not the one sent")
        return re.search(r"run ([0-9a-f]{8})", self.ssh("sh", NOUA, "arm", "run"))[1]

    def boot(self):
        old, why = self.boot_id()
        if old is None:
            raise Hand("the board does not answer before its reboot: " + why)
        self.ssh("reboot", check=False)
        begun = told = time.monotonic()
        while time.monotonic() < begun + self.wait:
            time.sleep(5)
            new, why = self.boot_id()
            if new and new != old:
                return
            if time.monotonic() >= told + 60:
                told = time.monotonic()
                print("waiting for the board, %d min: %s" % ((told - begun) // 60, (
                    "it answers, but has not rebooted yet (the same boot id)" if new else
                    "ssh does not reach it (%s): the image is running, Linux is booting, or this "
                    "host's network to it is down" % why)), flush=True)
        raise Hand("the board is not back after %d s: power it off and on by hand, then run this again" % self.wait)

    def collect(self, to):
        self.ssh("sh", NOUA, "collect", "/root/noua/deqp")
        for f in ("region.bin", "rtc.bin"):
            self.copy("%s:/root/noua/deqp/%s" % (self.name, f), os.path.join(to, f))


def settle(s, board, booted=False):
    """A row armed and not decoded, from this run or one that was stopped."""
    for row in s.rows():
        if os.path.exists(s.path(row, "result.tsv")):
            continue
        if not os.path.exists(s.path(row, "armed")):
            continue  # never started: run() takes the directory again
        board.collect(s.path(row))
        region, rtc = (read(s.path(row, f), "rb") for f in ("region.bin", "rtc.bin"))
        token, run = nl.words(rtc, 16, 2)
        if token in nl.TOKEN:
            if booted:
                raise Hand("a boot did not take the token: is the script installed (noua.sh install)?")
            board.boot()
            return settle(s, board, True)
        if "%08x" % run != read(s.path(row, "armed")).strip():
            s.lose(row, "the board lost power: the record is gone")
            print("%s: no record" % row)
            continue
        got, verdict = s.finish(row, region, rtc)
        asked = len(read(s.path(row, "names.txt")).split())
        console = read(s.path(row, "console.txt"))
        left = "; %d run again: %s" % (asked - len(got), again(console)) if len(got) < asked else ""
        print("%s: %d of %d cases have a result%s; %s" % (row, len(got), asked, left, verdict), flush=True)
        for line in console.split("\n"):
            if line.startswith(MARKS):
                print("%s: %s" % (row, line[len(MARKS):]), flush=True)


def run(a):
    if "BOARD" not in os.environ:
        print("opi_deqp: BOARD is not set (the ssh name of the board as root)", file=sys.stderr)
        return 2
    image = read(a.image, "rb")
    names = mustpass(a.only)
    if not names:
        print("opi_deqp: --only names no case of %s" % MUSTPASS, file=sys.stderr)
        return 2
    s = Session(a.dir)
    s.same_image(image)
    room = slot.find(image)[1]
    board = Board(os.environ["BOARD"], a.wait)
    settle(s, board)
    ran = 0
    while True:
        got = s.results()
        left = [n for n in names if n not in got]
        print("opi_deqp: %d of %d cases have a result" % (len(names) - len(left), len(names)), flush=True)
        if not left:
            return 0
        if a.rows is not None and ran >= a.rows:
            return 1
        last = s.rows()[-1:]
        if ran and s.empty(last[0]):
            raise Hand("the row gave no case a result: read %s" % s.path(last[0], "console.txt"))
        row, size = [], 0
        for n in left[: s.room(a.batch)]:
            size += len(n) + 1
            if size > room:
                break
            row.append(n)
        old = [r for r in s.rows() if not os.path.exists(s.path(r, "result.tsv"))]
        d = old[0] if old else "row-%04d" % (len(s.rows()) + 1)
        os.makedirs(s.path(d), exist_ok=True)
        write(s.path(d, "names.txt"), "\n".join(row) + "\n")
        patched = bytearray(image)
        slot.write(patched, -1, ",".join(row))
        write(s.path("zephyr.bin"), bytes(patched))
        print("%s: %d cases from %s" % (d, len(row), row[0]), flush=True)
        write(s.path(d, "armed"), board.arm(s.path("zephyr.bin")) + "\n")
        board.boot()
        settle(s, board, True)
        ran += 1


def status(a):
    got = Session(a.dir).results()
    names = mustpass(a.only)
    count = {}
    for n in names:
        st = got.get(n, ("no result yet",))[0]
        count[st] = count.get(st, 0) + 1
        if n in got and (st != "Pass" or got[n][2]):
            print("%s\t%s\t%s" % (st, n, got[n][2]))
    print("opi_deqp: " + ", ".join("%d %s" % (count[k], k) for k in sorted(count)))
    return 1 if "no result yet" in count else 0


def make_slice(a):
    got = Session(a.dir).results()
    name = os.path.basename(os.path.normpath(a.out))
    head = "# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: %s Signal Slot, Inc.\n" % a.date[:4]
    os.makedirs(a.out)
    write(os.path.join(a.out, "slice.txt"), head + "# %s: what ran, against which commit, when "
          "(tools/cts/log/README.md, \"The slice format\")\nboard=zero2w\nset=gles2\ncommit=%s\ndate=%s\nresult=cases\n"
          "scope=%d cases of tools/cts/gles2-mustpass.txt, dEQP on Zephyr on the board\n" % (name, a.commit, a.date, len(got)))
    rows = "".join("%s\t%s\t-\t%s\n" % (n, got[n][0], got[n][2]) for n in sorted(got))
    write(os.path.join(a.out, "cases.tsv"), head + "# %s: one line per case, by opi_deqp.py slice\n"
          "case\tstatus\tvalue\tdetail\n" % name + rows)
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(description="dEQP-GLES2 on the Orange Pi Zero 2W, a row a boot.")
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("dir")
    r.add_argument("--image", required=True)
    r.add_argument("--only", action="append", default=[], metavar="GLOB")
    r.add_argument("--rows", type=int, help="stop after this many")
    r.add_argument("--batch", type=int, default=batch(),
                   help="cases in a row at most (%(default)s: what the console's zone holds)")
    r.add_argument("--wait", type=int, default=2400,
                   help="seconds until the board must be back: the image's lifetime and two boots (2400)")
    t = sub.add_parser("status")
    t.add_argument("dir")
    t.add_argument("--only", action="append", default=[], metavar="GLOB")
    c = sub.add_parser("slice")
    c.add_argument("dir")
    c.add_argument("out")
    c.add_argument("--commit", required=True)
    c.add_argument("--date", required=True)
    a = p.parse_args(argv)
    try:
        return {"run": run, "status": status, "slice": make_slice}[a.cmd](a)
    except Hand as e:
        print("opi_deqp: %s" % e, file=sys.stderr)
        return 3


if __name__ == "__main__":
    sys.exit(main())
