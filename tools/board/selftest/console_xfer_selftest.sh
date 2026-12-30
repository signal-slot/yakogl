#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# console_xfer_selftest.sh - tools/board/console_xfer.py against a real shell
# on a pty (/bin/sh, and bash with its line editing where installed): intact
# transfers, a slow console, damaged streams, a transfer that cannot succeed
# and one that is interrupted. No board.
# gate-row: row: tools   console_xfer.py self-test
# gate-row: run: tools/board/selftest/console_xfer_selftest.sh
#
#   tools/board/selftest/console_xfer_selftest.sh
#
# Prints "console_xfer_selftest: N checks, F failed"; exit 0 only when F is 0.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/console_xfer.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
python3 -I - "$HERE/../console_xfer.py" "$T" <<'PY'
import importlib.util, os, pty, random, re, select, shutil, signal, sys, time

spec = importlib.util.spec_from_file_location("console_xfer", sys.argv[1])
sys.dont_write_bytecode = True
X = importlib.util.module_from_spec(spec)
spec.loader.exec_module(X)
T = sys.argv[2]
X.REPLY_S = 8.0
SEG, FAST = 16384, 2000000
ran = failed = 0


def check(what, ok, detail=""):
    global ran, failed
    ran += 1
    if not ok:
        failed += 1
        print("console_xfer_selftest: FAIL: %s%s" % (what, " (%s)" % (detail,) if detail != "" else ""))


class Shell:
    """send, wait and buf as in imx8mn.sh's class Console, over a pty. What the
    shell prints is seen `delay` seconds late; `fault(offset, bytes)` returns
    what reaches the shell of the bytes sent at that offset of the stream.
    A wait for an answer counts only the time the shell's processes sleep: one
    that has work but no CPU is late, not silent."""

    def __init__(self, argv, delay=0.0, fault=None):
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.chdir(T)
            # as a board's login shell: a gate row run in the background
            # inherits SIGINT ignored, and Ctrl-C would do nothing
            signal.signal(signal.SIGINT, signal.SIG_DFL)
            os.execve(argv[0], argv, {"PATH": os.environ["PATH"], "PS1": "# ", "LC_ALL": "C",
                                      "TERM": "dumb", "HISTFILE": "/dev/null"})
        self.buf, self.late = bytearray(), []
        self.delay, self.fault = 0.0, None
        self.offset = self.asked = 0
        self.sends = []
        self.wait([("prompt", re.compile(rb"# $"), True)], 20, 0)
        self.line("stty -echo")
        self.delay, self.fault, self.offset, self.asked, self.sends = delay, fault, 0, 0, []

    def read(self, timeout):
        now = time.monotonic()
        if self.late:
            timeout = min(timeout, max(0.0, self.late[0][0] - now))
        if select.select([self.fd], [], [], max(0.0, timeout))[0]:
            self.late.append((time.monotonic() + self.delay, os.read(self.fd, 4096)))
        while self.late and self.late[0][0] <= time.monotonic():
            self.buf += self.late.pop(0)[1]

    def send(self, b):
        self.sends.append((time.monotonic(), len(b)))
        at, self.offset = self.offset, self.offset + len(b)
        if self.fault:
            b = self.fault(at, b)
        while b:
            r, w, _ = select.select([self.fd], [self.fd], [], 10)
            if r:
                self.read(0)
            if w:
                b = b[os.write(self.fd, b[:512]):]

    def asleep(self):
        """Whether none of the shell's processes runs, waits for a CPU or a
        disk, or is stopped; the shell then says nothing more unasked."""
        pids = [self.pid]
        for pid in pids:
            try:
                with open("/proc/%d/stat" % pid) as f:
                    if f.read().rpartition(")")[2].split()[0] not in "SZ":
                        return False
                with open("/proc/%d/task/%d/children" % (pid, pid)) as f:
                    pids += map(int, f.read().split())
            except (FileNotFoundError, ProcessLookupError):
                pass
        return True

    def wait(self, pats, timeout, since):
        self.asked += bool(pats) and not pats[0][2]     # a prompt comes with the answer before it
        left = timeout
        while True:
            for name, rx, anchored in pats:
                m = rx.search(bytes(self.buf[since:]))
                if m:
                    return name, len(self.buf) if anchored else since + m.end()
            if left <= 0:
                return None, None
            t, had = time.monotonic(), len(self.buf)
            self.read(min(left, 0.25))
            # with no pattern it is a pause, in real time
            if not pats or (len(self.buf) == had and self.asleep()):
                left -= time.monotonic() - t

    def line(self, text):
        """Types a line as a person would; what came back, or None."""
        mark = len(self.buf)
        self.send(text.encode() + b"; echo done=$?\r")
        name, end = self.wait([("done", re.compile(rb"done=\d+\r?\n"), False)], 10, mark)
        if not name:
            return None
        self.wait([("prompt", re.compile(rb"# $"), True)], 10, end)
        return bytes(self.buf[mark:end]).replace(b"\r", b"")

    def usable(self):
        self.fault = None
        got = self.line("echo a$((40 + 2))b")
        return got is not None and got.endswith(b"a42b\ndone=0\n")

    def close(self):
        os.close(self.fd)
        try:
            os.kill(self.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        os.waitpid(self.pid, 0)


def cut(first, count):
    """Loses `count` bytes of the stream from offset `first` on, once."""
    return lambda at, b: bytes(c for i, c in enumerate(b, at) if not first <= i < first + count)


def held(fault):
    """Every Ctrl-C reaches the shell together with what is sent after it, as
    when the shell gets no CPU in between; `fault` applies to the rest."""
    late = []

    def f(at, b):
        if b == b"\x03":
            late.append(b)
            return b""
        b = b"".join(late) + fault(at, b)
        late.clear()
        return b
    return f


HANDOVER = 1.0             # s, longer than OUTSTANDING_MAX takes on the line


class Simulated(Shell):
    """A shell behind a line on a simulated clock, which the module reads as its
    time: only the sender's pauses and the hand-overs move it, so what the
    machine takes does not count. The first send() takes HANDOVER, and its bytes
    reach the bridge at its end; `sends` has the simulated times."""

    def __init__(self, argv, **kw):
        self.now = self.paused = self.handover = 0.0
        super().__init__(argv, **kw)
        self.handover = HANDOVER

    def monotonic(self):
        return self.now

    def send(self, b):
        self.now, self.handover = self.now + self.handover, 0.0
        super().send(b)
        self.sends[-1] = (self.now, len(b))

    def wait(self, pats, timeout, since):
        if pats:
            return super().wait(pats, timeout, since)
        step = max(timeout, 1e-6)       # a rounding rest must move the clock too
        self.now += step
        self.paused += step
        self.read(0)
        return None, None


def transfer(what, data, argv=("/bin/sh", "-i"), setup=None, path=None, allow=None, seg=SEG, rate=FAST,
             line=Shell, **kw):
    """(the shell, the segments sent again or the exception, the file, seconds).
    con.sent is what send_file() sent, without the test's own lines."""
    con = line(list(argv), **kw)
    path = path or os.path.join(T, "out")
    if os.path.exists(path):
        os.unlink(path)
    if setup:
        con.line(setup)
    if line is Simulated:
        X.time = con
    before = len(con.sends)
    t = time.monotonic()
    try:
        got = X.send_file(con, path, data, allow=allow, segment=seg, rate=rate)
    except (X.XferError, KeyboardInterrupt) as e:
        got = e
    t = time.monotonic() - t
    X.time = time
    con.sent = con.sends[before:]
    check(what + ": the shell is usable afterwards", con.usable(), bytes(con.buf[-200:]))
    check(what + ": no segment line reached the shell", b"not found" not in con.buf)
    con.close()
    have = open(path, "rb").read() if os.path.isfile(path) else None
    return con, got, have, t


data = random.Random(628).randbytes(3 * SEG - 1234)
path = os.path.join(T, "out")

# intact, in each shell, with the echo on, and at the edges of the sizes
shells = [("/bin/sh", "-i")]
if shutil.which("bash"):
    shells.append((shutil.which("bash"), "--norc", "--noprofile", "-i"))
typed = []
for argv in shells:
    name = "intact, " + os.path.basename(argv[0])
    con, got, have, _ = transfer(name, data, argv, allow=lambda s: typed.append(s) or True)
    check(name, got == 0 and have == data, got)
    con, got, have, _ = transfer(name + ", echo on", data, argv, setup="stty echo")
    check(name + ", echo on", got == 0 and have == data, got)
for size in (0, 1, SEG, SEG + 1):
    con, got, have, _ = transfer("%d bytes" % size, data[:size])
    check("%d bytes" % size, got == 0 and have == data[:size], got)

# the lines typed are the ones the runner's allow-list can take
forms = [re.compile("^(?:" + f + ")" + re.escape(X.RC) + "$") for f in X.line_forms(re.escape(path))]
check("typed lines match line_forms()", typed and all(any(f.match(s) for f in forms) for s in typed))
check("line_forms() is bound to its path",
      not any(f.match(X.receive_line("/etc/passwd", 0) + X.RC) for f in forms))
check("line_forms() takes nothing after a line",
      not any(f.match(X.receive_line(path, 0) + "; reboot" + X.RC) for f in forms))
con, got, have, _ = transfer("a refused line", data, allow=lambda s: "dd" not in s)
check("a refused line is not typed", isinstance(got, X.XferError) and have is None, got)
check("lines fit the tty", all(len(s) < 4096 for s in X.stream(data).split(b"\n") + typed))

# 0.5 s an exchange: the exchanges follow the segments, not the lines
lines = X.stream(data).count(b"\n")
con, got, have, slow = transfer("0.5 s an exchange", data, delay=0.5)
check("0.5 s an exchange: intact", got == 0 and have == data, got)
few = con.asked - 1                     # usable() asked once
check("0.5 s an exchange: exchanges() of them", few == X.exchanges(len(data), SEG), few)
check("0.5 s an exchange: far less than one a line", few < lines / 2, "%d, %d lines" % (few, lines))
check("0.5 s an exchange: not under expected_seconds()",
      slow >= X.expected_seconds(len(data), 0.5, SEG, FAST) * 0.95, "%.1f s" % slow)
X.LINE //= 2
con, got, have, _ = transfer("twice the lines", data)
X.LINE *= 2
check("twice the lines, as many exchanges", got == 0 and con.asked - 1 == few, con.asked - 1)
con, got, have, _ = transfer("half the segment", data, seg=SEG // 2)
check("half the segment, twice the segments' exchanges", got == 0 and con.asked - 1 == 2 * few - 1, con.asked - 1)

# damage in the second segment is repaired by sending that one again
one = len(X.stream(data[:SEG])) + len(X.receive_line(path, 0, SEG) + X.RC) + 1
clean = one * 3
middle = one + one // 2
for name, fault in (("a dropped byte", cut(middle, 1)),
                    ("a spliced line", cut(middle, X.LINE)),
                    ("a lost end line", cut(2 * one - 3, 3)),
                    ("a lost end line, Ctrl-C and what follows at once", held(cut(2 * one - 3, 3))),
                    ("a damaged receiving line", cut(one + 20, 1))):
    con, got, have, _ = transfer(name, data, fault=fault)
    check(name + ": repaired by one segment", got == 1 and have == data, got)
    check(name + ": only one segment more was sent", con.offset < clean + one, con.offset)

# what cannot succeed ends in an error, after a bounded number of sendings
con, got, have, _ = transfer("a persistent fault", data,
                             fault=lambda at, b: b.replace(b"\n", b"", 1) if b" " in b else b[1:])
check("a persistent fault: XferError", isinstance(got, X.XferError), got)
check("a persistent fault: says the sendings", "sending %d of %d" % (X.ATTEMPTS, X.ATTEMPTS) in str(got), got)
check("a persistent fault: bounded", con.offset < (X.ATTEMPTS + 1) * one, con.offset)
con, got, have, _ = transfer("a full disk", data, setup="ulimit -f 40")
check("a full disk: XferError", isinstance(got, X.XferError), got)
con, got, have, _ = transfer("no directory", data, path=os.path.join(T, "none", "out"))
check("no directory: XferError, and no segment is sent", isinstance(got, X.XferError) and "cannot write" in str(got)
      and con.offset < one, got)


# an interrupt in the middle of a line
def interrupt(at, b):
    if at <= middle < at + len(b):
        raise KeyboardInterrupt
    return b


con, got, have, _ = transfer("an interrupt", data, fault=interrupt)
check("an interrupt: passed on", isinstance(got, KeyboardInterrupt), got)

# the pacing at the real line rate, against a bridge that drains at that rate
con, got, have, _ = transfer("the line rate", data[:SEG], rate=X.LINE_BPS, line=Simulated)
held, last, most = 0.0, con.sent[0][0], 0.0
for t, n in con.sent:
    held = max(0.0, held - (t - last) * X.LINE_BPS) + n
    last, most = t, max(most, held)
check("the line rate: intact", got == 0 and have == data[:SEG], got)
check("the line rate: outstanding bytes bounded", most <= X.OUTSTANDING_MAX + 1, most)
want = X.expected_seconds(SEG, 0, SEG)
check("the line rate: takes the line's time", con.paused >= want - 1.5 * X.OUTSTANDING_MAX / X.LINE_BPS,
      "%.2f s, %.2f" % (con.paused, want))

# expected_seconds(): the wire bytes at the line rate, and the round trips
n = 5 * X.SEGMENT + 100
wire = sum(len(X.stream(data[:1] * s)) for s in [X.SEGMENT] * 5 + [100])
base = X.expected_seconds(n)
check("expected_seconds: at least the stream", 0 <= base * X.LINE_BPS - wire < 6 * 500, base)
check("expected_seconds: the round trips", abs(X.expected_seconds(n, 0.57) - base - 0.57 * X.exchanges(n)) < 1e-6)

print("console_xfer_selftest: %d checks, %d failed" % (ran, failed))
sys.exit(1 if failed else 0)
PY
