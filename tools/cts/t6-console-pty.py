#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The NanoPC-T6's console from a command, given to a runner as a tty.

    T6_CONSOLE_CMD='<shell command>' t6-console-pty.py run -- <command> [args...]

Runs T6_CONSOLE_CMD with `sh -c` (its stdin /dev/null, its stdout the board's
console bytes: whatever the farm provides, e.g. a client of the console's
network endpoint written with the lease's variable names, never their
values), makes a pseudo terminal, and runs <command> with T6_UART set to the
pty's slave path (/dev/pts/N) and T6_UART_VIA=T6_CONSOLE_CMD (for a
wrapper's messages; nanopc-t6.sh names the pty by its path). It exits with
the command's status. tools/cts/t6-deqp-images.sh --run uses it when
T6_CONSOLE_CMD is set, around the whole tree, so one console session serves
every row and the runner (driver/tools/kexec-zephyr/nanopc-t6.sh) sees the
local tty it already knows how to check, stty (1500000 raw -echo: a pty
takes any speed) and read.

The command line is taken from the environment, not from argv, so `ps` of
this process does not show it; no message of this tool prints it. Write it
with the lease's variable names ("$RESOURCE_..._HOST"): the shell that runs it
expands them.

What it guarantees (the same rules as driver/tools/kexec-zephyr/
t6-uart-rfc2217.py, read only):

  - Nothing is ever written to the board's console. The console command's
    stdin is /dev/null; what a process writes to the slave is read from the
    master and dropped. The T6's console is an autologin root shell.
  - The slave is raw with echo off before any byte is relayed, and this tool
    does not keep it open (fuser names no holder; TIOCEXCL works).
  - While no process has the slave open, the console's bytes are dropped,
    not queued (poll() reports POLLHUP on the master then); when the last
    opener closes the slave with bytes unread, they are flushed, so a row's
    uart.log never starts with the previous row's tail.
  - When the console command ends (a lost connection, a 'busy' adapter), a
    line says so on stderr and, when a process has the slave open, in the
    stream as "#### t6-console-pty: ..."; it is started again after
    T6_CONSOLE_RESTART_S seconds (default 2) while the command runs.

Liveness (docs/notes/mali-t6-runner.md, "Is the console alive?"): the
adapter can lose bytes while it still reports a connection, so neither a
running console command nor the adapter's own state proves that a row was
seen. With T6_LIVE_S=<s> (the cadence at which the target prints a marker;
unset or 0: no liveness, the bridge as above) the bridge reads every line of
the console for a marker

    T6LIVE <seq> <ms>          (seq counts up by one, ms the target's uptime)
    T6LIVE <seq> <ms> end      (the last one before the target stops on purpose)

anywhere in a line, and a marker counts only when it came through end to
end. After a marker that is not an `end` one the next is due: when the
marker sequence skips (markers lost), when no marker came for MISSED
cadences (the link silent), or when the console command ends, the bridge
writes "#### t6-console-pty: bridge-loss: <why>" into the stream (if a
process has the pty open) and on stderr. A seq not above the last one is a
new boot of the target, not a loss. Every reader session (a process opening
the pty until the last one closes it: one row of the runner) ends with a
verdict: observed (markers, none lost), bridge-loss (a loss during the
session; later markers do not take it back) or no-marker (none came).
T6_LIVE_LOG=<file> gets one tab-separated line per marker gap, loss and
session verdict, each with the host's time. The bridge itself never asks the
target for a marker: it writes nothing to the console.

    t6-console-pty.py --row-liveness CONSOLE STATUS
        The row's verdict with liveness: STATUS is t6-console-row.py's for the
        captured CONSOLE. Prints "<status>\\t<why>": bridge-loss when CONSOLE
        holds a bridge-loss line, or, with T6_LIVE_S set, when it holds no
        marker and STATUS is not noboot; else STATUS and an empty why.
        t6-deqp-images.sh --run uses it for every row.

    t6-console-pty.py --self-test
        The bridge against a console command that prints canned lines; no
        board. tools/cts/t6-deqp-run-selftest.sh runs it. The liveness logic:
        tools/cts/t6-console-liveness-selftest.sh.

Exit status: the command's; 2 for a usage error (no T6_CONSOLE_CMD, no
command, a T6_LIVE_S that is not a number) before anything is started.
"""
import errno
import os
import pty
import re
import select
import signal
import subprocess
import sys
import termios
import time
import tty

TAG = "t6-console-pty"


def say(msg):
    sys.stderr.write("%s: %s\n" % (TAG, msg))
    sys.stderr.flush()


def raw_noecho(fd):
    tty.setraw(fd)
    a = termios.tcgetattr(fd)
    a[3] &= ~(termios.ECHO | termios.ECHONL | termios.ICANON)
    termios.tcsetattr(fd, termios.TCSANOW, a)


def slave_open(master):
    """True while some process has the slave open (no POLLHUP on the master)."""
    p = select.poll()
    p.register(master, select.POLLIN | select.POLLHUP)
    for _, ev in p.poll(0):
        if ev & select.POLLHUP:
            return False
    return True


def flush_slave(name):
    """A short open of the slave, TCIFLUSH, close: the bytes nobody read go."""
    try:
        fd = os.open(name, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    except OSError:
        return  # TIOCEXCL held by someone: nobody else can read them either
    try:
        termios.tcflush(fd, termios.TCIFLUSH)
    finally:
        os.close(fd)


MARKER = re.compile(rb"T6LIVE (\d+) (\d+)( end)?")
LOSS_LINE = "#### %s: bridge-loss: " % TAG
MISSED = 3  # cadences without a marker before the link counts as silent
LINE_MAX = 4096  # a partial line longer than this is cut (no marker is that long)


def stamp():
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


class Liveness:
    """End-to-end markers of the target: is the console still carrying it?

    The clock is passed in (monotonic seconds), so the self-test drives it.
    say_loss(why) is called once per loss; log(fields...) gets the record
    lines (T6_LIVE_LOG)."""

    def __init__(self, cadence_s, say_loss, log):
        self.limit = MISSED * cadence_s
        self.say_loss = say_loss
        self.log = log
        self.buf = b""
        self.last_seq = None
        self.last_at = None
        self.expect = False  # a marker is due (the last one was not `end`)
        self.silent = False  # the current silence was reported already
        self.session = None  # the reader session: dict, or None while closed
        self.sessions = 0

    def _loss(self, now, why):
        self.log("loss", why)
        if self.session is not None:
            self.session["losses"] += 1
        self.say_loss(why)

    def feed(self, data, now):
        """Bytes of the console as they came; markers are read line by line."""
        self.buf += data
        *lines, self.buf = self.buf.split(b"\n")
        if len(self.buf) > LINE_MAX:
            self.buf = self.buf[-LINE_MAX:]
        for ln in lines:
            for m in MARKER.finditer(ln):
                self._marker(int(m.group(1)), int(m.group(2)), m.group(3) is not None, now)

    def _marker(self, seq, ms, end, now):
        if self.expect and self.last_seq is not None and seq > self.last_seq + 1:
            self._loss(now, "markers %d..%d missing (the link lost bytes while it stayed up)"
                       % (self.last_seq + 1, seq - 1))
        elif self.last_seq is not None and seq <= self.last_seq:
            self.log("boot", "marker %d after %d: the target started again" % (seq, self.last_seq))
        if self.silent:
            self.log("resumed", "marker %d at target %d ms, %.1f s after the last"
                     % (seq, ms, now - self.last_at))
        self.last_seq, self.last_at = seq, now
        self.expect, self.silent = not end, False
        if self.session is not None:
            self.session["markers"] += 1
            self.session.setdefault("first", seq)
            self.session["last"] = seq
        if end:
            self.log("end", "marker %d at target %d ms: the target stops on purpose" % (seq, ms))

    def tick(self, now):
        """A due marker that did not come in time: the link is silent."""
        if self.expect and not self.silent and now - self.last_at > self.limit:
            self.silent = True
            self._loss(now, "no liveness marker for %.1f s (%d cadences) after marker %d"
                       % (now - self.last_at, MISSED, self.last_seq))

    def console_ended(self, now):
        self.buf = b""
        if self.expect and not self.silent:
            self.silent = True
            self._loss(now, "the console command ended after marker %d" % self.last_seq)

    def open(self, now):
        self.sessions += 1
        self.session = {"n": self.sessions, "markers": 0, "losses": 0}

    def close(self, now):
        """The session's verdict: observed, bridge-loss or no-marker."""
        s, self.session = self.session, None
        if s is None:
            return None
        if s["losses"]:
            v = "bridge-loss"
        elif not s["markers"]:
            v = "no-marker"
        else:
            v = "observed"
        self.log("session", "%d %s: %d marker(s) (%s..%s), %d loss(es)"
                 % (s["n"], v, s["markers"], s.get("first", "-"), s.get("last", "-"), s["losses"]))
        return v

    def due(self, now):
        """Seconds until tick() has something to look at (None: nothing due)."""
        if self.expect and not self.silent:
            return max(0.0, self.last_at + self.limit - now)
        return None


def row_liveness(text, status, live_on):
    """(status, why) of a row from its captured console and t6-console-row.py's status."""
    for ln in text.splitlines():
        i = ln.find(LOSS_LINE)
        if i >= 0:
            return "bridge-loss", ln[i + len(LOSS_LINE):].strip()
    if live_on and status != "noboot" and not MARKER.search(text.encode("utf-8", "replace")):
        return "bridge-loss", "no liveness marker in the capture (T6_LIVE_S is set)"
    return status, ""


class Console:
    """The console command, started again when it ends."""

    def __init__(self, cmd, restart_s):
        self.cmd = cmd
        self.restart_s = restart_s
        self.proc = None
        self.next_start = 0.0
        self.starts = 0

    def start(self):
        self.proc = subprocess.Popen(["sh", "-c", self.cmd], stdin=subprocess.DEVNULL,
                                     stdout=subprocess.PIPE, start_new_session=True)
        os.set_blocking(self.proc.stdout.fileno(), False)
        self.starts += 1

    def fd(self):
        return self.proc.stdout.fileno() if self.proc else None

    def ended(self):
        rc = self.proc.wait()
        self.proc.stdout.close()
        self.proc = None
        self.next_start = time.monotonic() + self.restart_s
        return rc

    def stop(self):
        if self.proc:
            try:
                os.killpg(self.proc.pid, signal.SIGTERM)
            except OSError:
                pass
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(self.proc.pid, signal.SIGKILL)
                self.proc.wait()
            self.proc.stdout.close()
            self.proc = None


def run(argv):
    cmd = os.environ.get("T6_CONSOLE_CMD", "")
    if not cmd.strip():
        say("T6_CONSOLE_CMD is not set: nothing started")
        return 2
    if not argv:
        say("usage: T6_CONSOLE_CMD='<command>' t6-console-pty.py run -- <command> [args...]")
        return 2
    try:
        restart_s = float(os.environ.get("T6_CONSOLE_RESTART_S", "2"))
    except ValueError:
        say("T6_CONSOLE_RESTART_S is not a number of seconds")
        return 2
    try:
        live_s = float(os.environ.get("T6_LIVE_S", "0") or "0")
        if live_s < 0 or live_s != live_s:
            raise ValueError
    except ValueError:
        say("T6_LIVE_S is not a number of seconds (the target's marker cadence; 0 or unset: no liveness)")
        return 2
    live_log = os.environ.get("T6_LIVE_LOG", "")
    master, slave = pty.openpty()
    name = os.ttyname(slave)
    raw_noecho(slave)
    os.close(slave)  # the slave is the runner's alone
    os.set_blocking(master, False)
    con = Console(cmd, restart_s)
    con.start()
    env = dict(os.environ, T6_UART=name, T6_UART_VIA="T6_CONSOLE_CMD")
    env.pop("T6_CONSOLE_CMD", None)
    child = subprocess.Popen(argv, env=env, start_new_session=True)

    def forward(sig, _frame):
        try:
            os.killpg(child.pid, sig)
        except OSError:
            pass
    signal.signal(signal.SIGTERM, forward)
    signal.signal(signal.SIGHUP, forward)
    signal.signal(signal.SIGINT, forward)

    was_open = False
    relayed = dropped = 0
    note_q = []
    verdicts = {}

    def live_record(kind, text):
        if not live_log:
            return
        try:
            with open(live_log, "a") as f:
                f.write("%s\t%s\t%s\n" % (stamp(), kind, text))
        except OSError as e:
            say("T6_LIVE_LOG: %s" % e.strerror)
    live = None
    if live_s > 0:
        live = Liveness(live_s, lambda why: note_q.append("bridge-loss: " + why), live_record)
        live_record("start", "liveness on: a marker every %g s, silent after %g s" % (live_s, live.limit))
    while child.poll() is None:
        if con.proc is None and time.monotonic() >= con.next_start:
            con.start()
            note_q.append("console command started again (start %d)" % con.starts)
        # While no process has the slave open the master reports POLLHUP all
        # the time, so select() would return at once on it: leave it out of the
        # wait then (the console's bytes are dropped anyway) and look again
        # after the timeout. Waiting on it while open blocks until the runner
        # writes or the console prints.
        fds = ([master] if was_open else []) + ([con.fd()] if con.proc else [])
        try:
            r, _, _ = select.select(fds, [], [], 0.2)
        except InterruptedError:
            continue
        now_open = slave_open(master)
        if was_open and not now_open:
            flush_slave(name)
        if live and now_open != was_open:
            if now_open:
                live.open(time.monotonic())
            else:
                v = live.close(time.monotonic())
                verdicts[v] = verdicts.get(v, 0) + 1
        was_open = now_open
        if live:
            live.tick(time.monotonic())
        for n in note_q:
            say(n)
            if now_open:
                try:
                    os.write(master, ("\r\n#### %s: %s\r\n" % (TAG, n)).encode())
                except OSError:
                    pass
        note_q = []
        if master in r:
            # what the runner wrote to the slave: dropped, never sent
            try:
                os.read(master, 4096)
            except OSError as e:
                if e.errno not in (errno.EAGAIN, errno.EIO):
                    raise
        if con.proc and con.fd() in r:
            try:
                data = os.read(con.fd(), 65536)
            except BlockingIOError:
                data = None
            if data == b"":
                rc = con.ended()
                note_q.append("console command ended (rc %d); started again in %g s" % (rc, restart_s))
                if live:
                    live.console_ended(time.monotonic())
            elif data:
                if live:
                    live.feed(data, time.monotonic())
                if now_open:
                    try:
                        os.write(master, data)
                        relayed += len(data)
                    except OSError:
                        dropped += len(data)
                else:
                    dropped += len(data)
    rc = child.wait()
    con.stop()
    if live and was_open:
        v = live.close(time.monotonic())
        verdicts[v] = verdicts.get(v, 0) + 1
    os.close(master)
    say("relayed %d bytes, dropped %d while no reader had the pty open; console command started %d time(s)"
        % (relayed, dropped, con.starts))
    if live:
        say("liveness: reader sessions %s" % (", ".join("%s %d" % kv for kv in sorted(verdicts.items())) or "none"))
    return rc if rc >= 0 else 128 - rc


def self_test():
    """The bridge with a canned console and a reader that stands for the runner."""
    import tempfile
    fails = []
    n = 0

    def check(what, cond):
        nonlocal n
        n += 1
        print("%s %s" % ("ok  " if cond else "FAIL", what))
        if not cond:
            fails.append(what)

    with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as d:
        out = os.path.join(d, "read")
        canned = os.path.join(d, "canned.sh")
        with open(canned, "w") as f:
            f.write("i=0; while :; do i=$((i+1)); printf 'line %d\\r\\n' $i; sleep 0.05; done\n")
        reader = ("import os,sys,time,termios\n"
                  "time.sleep(float(os.environ.get('READER_DELAY','0')))\n"
                  "p=os.environ['T6_UART']\n"
                  "a=termios.tcgetattr(os.open(p,os.O_RDONLY|os.O_NOCTTY))\n"
                  "open(sys.argv[1]+'.echo','w').write(str(a[3]&termios.ECHO))\n"
                  "fd=os.open(p,os.O_RDONLY|os.O_NOCTTY|os.O_NONBLOCK)\n"
                  "buf=b'';t=time.time()\n"
                  "while time.time()-t<1.0:\n"
                  "  try: buf+=os.read(fd,4096)\n"
                  "  except BlockingIOError: time.sleep(0.02)\n"
                  "open(sys.argv[1],'wb').write(buf)\n"
                  "open(sys.argv[1]+'.env','w').write(os.environ.get('T6_UART_VIA','')+'|'+os.environ.get('T6_CONSOLE_CMD','-'))\n"
                  "sys.exit(7)\n")
        env = dict(os.environ, T6_CONSOLE_CMD="sh " + canned)
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "run", "--",
                            sys.executable, "-I", "-c", reader, out], env=env,
                           stderr=subprocess.PIPE, timeout=30)
        check("the command's exit status comes back (7)", p.returncode == 7)
        data = open(out, "rb").read() if os.path.exists(out) else b""
        check("the reader got the console's lines through the pty", b"line " in data)
        check("the slave is raw with echo off", open(out + ".echo").read() == "0")
        check("T6_UART_VIA names T6_CONSOLE_CMD and the command line is not passed on",
              open(out + ".env").read() == "T6_CONSOLE_CMD|-")
        check("the summary line counts relayed bytes", b"relayed " in p.stderr)
        # bytes that came while nobody had the slave open were dropped
        env = dict(os.environ, T6_CONSOLE_CMD="sh " + canned, READER_DELAY="0.6")
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "run", "--",
                            sys.executable, "-I", "-c", reader, out], env=env,
                           stderr=subprocess.PIPE, timeout=30)
        data = open(out, "rb").read()
        check("lines from before the reader opened the pty are dropped, not queued",
              b"line " in data and not data.startswith(b"line 1\r\n") and b"dropped 0 " not in p.stderr)
        # a console command that ends: it is started again, and the stream says so
        once = os.path.join(d, "once.sh")
        with open(once, "w") as f:
            f.write("printf 'boot\\r\\n'; sleep 0.2\n")
        env = dict(os.environ, T6_CONSOLE_CMD="sh " + once, T6_CONSOLE_RESTART_S="0.1")
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "run", "--",
                            sys.executable, "-I", "-c", reader, out], env=env,
                           stderr=subprocess.PIPE, timeout=30)
        data = open(out, "rb").read()
        check("an ended console command is started again", b"started again" in p.stderr)
        check("the stream marks the gap with a '#### t6-console-pty:' line",
              b"#### t6-console-pty: console command ended" in data)
        # no command line: refused before anything starts
        env = dict(os.environ)
        env.pop("T6_CONSOLE_CMD", None)
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "run", "--", "true"],
                           env=env, stderr=subprocess.PIPE, timeout=30)
        check("no T6_CONSOLE_CMD: exit 2", p.returncode == 2 and b"not set" in p.stderr)
    print("t6-console-pty self-test: %d checks, %d failed" % (n, len(fails)))
    return 1 if fails else 0


def main(argv):
    if argv[1:] == ["--self-test"]:
        return self_test()
    if argv[1:3] == ["run", "--"]:
        return run(argv[3:])
    if len(argv) == 4 and argv[1] == "--row-liveness":
        try:
            with open(argv[2], "rb") as f:
                text = f.read().decode("utf-8", "replace")
        except OSError as e:
            say("%s: %s" % (argv[2], e.strerror))
            return 2
        try:
            live_on = float(os.environ.get("T6_LIVE_S", "0") or "0") > 0
        except ValueError:
            say("T6_LIVE_S is not a number of seconds")
            return 2
        print("%s\t%s" % row_liveness(text, argv[3], live_on))
        return 0
    say("usage: T6_CONSOLE_CMD='<command>' %s run -- <command> [args...] | --row-liveness CONSOLE STATUS | --self-test"
        % os.path.basename(argv[0]))
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
