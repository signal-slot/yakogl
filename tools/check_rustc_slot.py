#!/usr/bin/env -S python3 -I -S
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""tools/check.sh's RUSTC_WRAPPER: the compiler slots, held by compilers.

    check_rustc_slot.py <rustc> <rustc arguments...>

cargo starts every compiler through this program (rustc, and clippy-driver
under `cargo clippy`). It waits until the host's memory has room for the
compiler, then runs it and waits for it. So the bound on compilers at once
is held by the compilers themselves: a row that waits for cargo's build
lock, for another row or for its test binaries holds nothing (issue #25313:
rows held the slots for their whole life, and the one cargo that compiled
got none to spare, so the gate compiled on one core of eight).

The memory: tools/check.sh sizes SLOTS by MemAvailable (one slot per
YAKOGL_CHECK_MEM_PER_COMPILER_MB, default 3072: one rustc of the library
peaks at 2.3 to 2.7 GB, a clippy-driver of it at 2.9 GB). A slot is
YAKOGL_CHECK_SLOT_UNITS units, one lock file each, in YAKOGL_CHECK_SLOTS_DIR.
A compiler of an integration test crate (`--test` on a file under a tests/
directory) or of a build script takes one unit (512 MB of a 3072 MB slot:
1,135 test crates of four whole-suite rows peaked at 170 MB on average and
500 MB at most, issue #25313); every other compiler takes a whole slot. A probe
(`rustc -vV`, cargo's `--crate-name ___ --print=...`) takes none. The units are
flock(2) locks: the kernel lets go of them when the compiler ends, however
it ends, so a killed compiler never keeps its memory booked.

Taking units: a compiler that finds them free at once takes them; any other
first takes the queue lock (`queue`), so the compilers that wait are served
one at a time and a whole slot is not starved by test crates that keep
taking single units. While it waits it lends its jobserver token back:
cargo took one from check.sh's jobserver (YAKOGL_CHECK_JS_FIFO) to start
it, and a waiting compiler would otherwise keep a CPU token from the
compilers that run (their code generation threads take tokens). It takes a
token again before it starts the compiler, so the count stays cargo's.

Each compiler leaves a line in YAKOGL_CHECK_RUSTC_LOG (check.sh's row file),
tab separated: start time, seconds waiting for memory, seconds compiling,
peak memory in kB, units, crate, kind, exit status. check.sh sums them per
row (report_row), so a slow row says whether it compiled, waited or ran.

YAKOGL_CHECK_INNER_WRAPPER is a RUSTC_WRAPPER the caller had set before
check.sh: it is run in place of <rustc>, with <rustc> as its first argument.
"""

import fcntl
import os
import resource
import signal
import subprocess
import sys
import time


def units_of(args):
    """The units a compiler with these arguments takes: 0 for a probe, 1 for a
    test crate or a build script, the whole slot for anything else."""
    slot = int(os.environ.get("YAKOGL_CHECK_SLOT_UNITS", "1"))
    crate = None
    for i, a in enumerate(args[:-1]):
        if a == "--crate-name":
            crate = args[i + 1]
            break
    # `___` is cargo's own probe of the target (--print=file-names)
    if crate is None or crate == "___":
        return 0, crate, "probe"
    if crate.startswith("build_script_"):
        return 1, crate, "build-script"
    if "--test" in args:
        for a in args:
            if a.endswith(".rs") and "/tests/" in "/" + a.replace(os.sep, "/"):
                return 1, crate, "test-crate"
        return slot, crate, "unit-test"
    return slot, crate, "crate"


def try_units(slots_dir, total, need):
    """The fds of `need` unit locks taken without waiting, or None."""
    got = []
    for i in range(total):
        fd = os.open(os.path.join(slots_dir, "u.%d" % i), os.O_RDWR | os.O_CREAT, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            os.close(fd)
            continue
        got.append(fd)
        if len(got) == need:
            return got
    for fd in got:
        os.close(fd)
    return None


def jobserver_fifo():
    """check.sh's jobserver FIFO when this compiler was started under it."""
    fifo = os.environ.get("YAKOGL_CHECK_JS_FIFO", "")
    if not fifo:
        return None
    for v in (os.environ.get("CARGO_MAKEFLAGS", ""), os.environ.get("MAKEFLAGS", "")):
        if "--jobserver-auth=fifo:" + fifo in v.split():
            return fifo
    return None


def take_units(slots_dir, total, need):
    """Wait for `need` units; return their fds."""
    got = try_units(slots_dir, total, need)
    if got is not None:
        return got
    fifo = jobserver_fifo()
    js = None
    if fifo:
        js = os.open(fifo, os.O_RDWR)
        os.write(js, b"+")
    queue = os.open(os.path.join(slots_dir, "queue"), os.O_RDWR | os.O_CREAT, 0o600)
    fcntl.flock(queue, fcntl.LOCK_EX)
    while got is None:
        time.sleep(0.1)
        got = try_units(slots_dir, total, need)
    os.close(queue)
    if js is not None:
        while True:
            try:
                if os.read(js, 1):
                    break
            except InterruptedError:
                continue
        os.close(js)
    return got


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: check_rustc_slot.py <rustc> <rustc arguments...>")
    inner = os.environ.get("YAKOGL_CHECK_INNER_WRAPPER", "")
    cmd = ([inner] if inner else []) + sys.argv[1:]
    slots_dir = os.environ.get("YAKOGL_CHECK_SLOTS_DIR", "")
    need, crate, kind = units_of(sys.argv[2:])
    if not slots_dir or need == 0:
        os.execvp(cmd[0], cmd)
    # Started by a wrapper that holds units of these slots for this same
    # compiler (this wrapper as its own inner wrapper): the units it would
    # wait for are its parent's, which lets go of them only when this one
    # ends. It never gets them, so it stops here and says why (check.sh no
    # longer makes this chain; PR #25319's gate waited 3 h 56 min on it).
    if os.environ.get("YAKOGL_CHECK_SLOTS_HELD") == slots_dir:
        sys.exit("check_rustc_slot.py: started by a check_rustc_slot.py that holds units of %s for this "
                 "compiler (YAKOGL_CHECK_INNER_WRAPPER=%s is the slots' wrapper itself): it would wait for "
                 "its own units for ever" % (slots_dir, inner))
    total = int(os.environ["YAKOGL_CHECK_SLOTS_UNITS_TOTAL"])
    need = min(need, total)
    t0 = time.time()
    held = take_units(slots_dir, total, need)
    t1 = time.time()
    # The compiler inherits the unit locks, so they are held while it runs
    # even if this process is killed.
    child = subprocess.Popen(cmd, pass_fds=held, env=dict(os.environ, YAKOGL_CHECK_SLOTS_HELD=slots_dir))

    def forward(signum, _frame):
        try:
            child.send_signal(signum)
        except ProcessLookupError:
            pass

    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, forward)
    while True:
        try:
            rc = child.wait()
            break
        except InterruptedError:
            continue
    t2 = time.time()
    for fd in held:
        os.close(fd)
    log = os.environ.get("YAKOGL_CHECK_RUSTC_LOG", "")
    if log:
        rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        line = "%.3f\t%.3f\t%.3f\t%d\t%d\t%s\t%s\t%d\n" % (t0, t1 - t0, t2 - t1, rss, need, crate, kind, rc)
        try:
            fd = os.open(log, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o644)
            os.write(fd, line.encode())
            os.close(fd)
        except OSError:
            pass
    if rc < 0:
        signal.signal(-rc, signal.SIG_DFL)
        os.kill(os.getpid(), -rc)
    sys.exit(rc)


if __name__ == "__main__":
    main()
