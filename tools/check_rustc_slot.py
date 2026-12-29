#!/usr/bin/env -S python3 -I -S
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""tools/check.sh's RUSTC_WRAPPER: the compilers' memory, booked by compilers.

    check_rustc_slot.py <rustc> <rustc arguments...>
    check_rustc_slot.py --fit <class>     how many compilers of <class> fit
                                          YAKOGL_CHECK_MEM_BUDGET_MB at once
    check_rustc_slot.py --run <MB> <peak file> <command...>
                                          <command> with <MB> of the budget
                                          booked (see "Other processes")

cargo starts every compiler through this program (rustc, and clippy-driver
under `cargo clippy`). It waits until the memory budget has room for the
compiler, then runs it and waits for it. So the bound on compilers at once
is held by the compilers themselves: a row that waits for cargo's build
lock, for another row or for its test binaries holds nothing (issue #25313:
rows held the slots for their whole life, and the one cargo that compiled
got none to spare, so the gate compiled on one core of eight).

The budget: tools/check.sh sets YAKOGL_CHECK_MEM_BUDGET_MB, MemAvailable at
its start less a part kept back for everything that is not a compiler (the
test binaries, cargo, the shells). The budget is UNIT_MB units, one lock
file each, in YAKOGL_CHECK_SLOTS_DIR. A compiler books the units of its
class (CLASSES below: the measured peak of that kind of compile, with room
on top); a probe (`rustc -vV`, cargo's `--crate-name ___ --print=...`)
books none. So the compilers at once never book more than the budget. The
units are flock(2) locks: the kernel lets go of them when the compiler ends,
however it ends, so a killed compiler never keeps its memory booked.

A compiler that uses more than its class books does not stop: the part kept
back from the budget holds it. It is named instead, so the table cannot rot
silently. Under check.sh its line in the compilers' log (below) carries
both figures, and check.sh names it in the row's output and in its summary
and says to measure the class again (check.sh, `over_class`); the row does
not fail for it. The compiler's standard error is
left alone there: it is cargo's, and rows compare outputs that carry it.
Without a log (the wrapper run by hand) it prints the compiler, its peak
and its class on its standard error instead.

Taking units: a compiler that finds them free at once takes them; any other
first takes the queue lock (`queue`), so the compilers that wait are served
one at a time. While it waits it lends its jobserver token back: cargo took
one from check.sh's jobserver (YAKOGL_CHECK_JS_FIFO) to start it, and a
waiting compiler would otherwise keep a CPU token from the compilers that
run (their code generation threads take tokens). It takes a token again
before it starts the compiler, so the count stays cargo's.

Waiting for the queue lock is done by flock(1), not by this program: cargo
starts another compiler for every token lent back, so every unit of work
that is ready waits at once (over a thousand in a gate run), and what waits
has to cost next to nothing. A Python process costs about 5 MB of its own,
flock(1) about 0.1 MB. So this program lends its token and replaces itself
with `flock -F -x queue <this program> ...` (YAKOGL_CHECK_SLOT_QUEUED
carries when it started and whether it lent a token); flock waits, then
runs this program again with the lock held on a descriptor it inherits,
and only that one process, the head of the queue, polls for its units.
Without flock(1) this program waits for the queue lock itself.

Each compiler leaves a line in YAKOGL_CHECK_RUSTC_LOG (check.sh's row file),
tab separated: start time, seconds waiting for memory, seconds compiling,
peak memory in kB, units, crate, kind, exit status, class, MB the class
books, CPU seconds. The peak is the largest sum of the resident memory of
the compiler and its children (the linker) seen every 0.1 s, or the largest
single process's when that is larger. check.sh sums the lines per row
(report_row) and keeps every line in build/check-times/ (the CI artifact),
so the classes can be measured again from any gate run.

YAKOGL_CHECK_INNER_WRAPPER is a RUSTC_WRAPPER the caller had set before
check.sh: it is run in place of <rustc>, with <rustc> as its first argument.

Other processes: `--run <MB> <peak file> <command...>` books the units of
<MB> from the same budget, the same way (the queue, flock(1)), runs the
command while it holds them and leaves them when it ends. tools/check.sh's
order runs (order_runs) book each test process so: a test binary's run can
be as large as a compiler. It lends no jobserver token while it waits: it was
not started for one. 0 MB books nothing. A run larger than the whole budget
books all of it and so runs with nothing else booked. The command's
environment has no YAKOGL_CHECK_SLOTS_DIR: a compiler the command starts
(a test that runs cargo) runs inside what the command booked, and does not
wait for units the command holds. The peak of the command's process tree (as
for a compiler, sampled every 0.1 s) is written to <peak file> in kB. The
exit status is the command's; a command killed by a signal is said on
standard error and the status is 128 + the signal.
"""

import fcntl
import os
import resource
import signal
import subprocess
import sys
import threading
import time

# The size of one unit of the budget.
UNIT_MB = 128

# The classes: what each kind of compile books, first match wins. `kind` is
# units_of's kind, `crate` the crate name, `feature` a cargo feature the
# compile has ("*": any). `measured` is the largest peak seen (compiler and
# linker together); `books` is that with a quarter on top, rounded up to a
# unit. A compile above `books` is named in the gate's summary (see the
# docstring), so a class that grows by more than a quarter is measured again.
#
# The library is a workspace of crates (docs/notes/crate-split-plan.md), so
# a class is a crate of it and a kind: the crate name is what the compile's
# size follows, and the one the wrapper sees (`--crate-name`). A crate of
# the library has a class of its own where its compile is larger than
# `other` books: the shader back ends (`yakogl_shaderc`) and the Mali's
# code generator (`yakogl_shaderc_mali`), the GL front end, each back end's
# unit-test binary, the C archive. The rest (the facade `yakogl`,
# `yakogl_core`, the Mali's instruction set and descriptor packers, a back
# end's library) stays under `other`. A class has no GPU feature: it books
# the crate's largest compile over the sets (for `yakogl_shaderc` the
# PowerVR set's; the Mali set's is about half of it), and a class per GPU
# would save a few units on the other sets' compiles for a longer table.
# The one exception is the C archive (`yakogl_capi`): the Mali's peaks at
# about twice any other GPU's, and `archive` is also what sizes the artefact
# rows' workers (tools/gate/artefact.sh, `--fit archive`), whose archives
# hold no Mali. Booked at the Mali's size it let 2 of their 4 workers run on
# a 12 GB runner and made each of their archive compiles wait for 3200 MB
# it does not use, so the Mali's archive is `archive-mali` (see below).
#
# How the figures were measured: cold builds through this wrapper
# (YAKOGL_CHECK_RUSTC_LOG, the peak of each compiler's process tree),
# CARGO_INCREMENTAL=0, one cargo at a time with 6 jobs: `cargo test
# --no-run --lib` of every library package in the four GPU sets
# (host-test,shaderc-online with gpu-powervr, gpu-vivante, gpu-v3d with
# no-shader-table, gpu-mali with no-shader-table, and the Mali's again with
# mali-shader-nir), the `tests/` binaries of the PowerVR's, `cargo clippy
# --all-targets` of each set's largest package, and the release archive
# (yakogl-capi) of the PowerVR and the Mali for aarch64-unknown-none and of
# the Mali with mali-shader-nir for the host. `drivers`, `tools`,
# `dependency` and `other` were not measured again: their figures are those
# of the gate runs and cold builds before the split (yakogl-drivers' unit
# test, yakogl-tools in the gate's PERF and CTS self-test rows, bindgen, and
# yakogl-tools' unit test; every library crate that falls to `other` peaked
# lower, at most 389 MB, yakogl-mali-genxml's unit test). A clippy compile
# is the same crate's at about two thirds of its test build's peak, so it
# has no class of its own.
#
# `shaderc` (the yakogl_shaderc library) was measured again on main
# (2026-12-18, a 64-thread host, rustc 1.99.1, the same rules), because the
# gate's own run on main found it over: 1,280 MB in the PowerVR tier row
# (nightly run 50109692691). The measurement above had missed two compiles
# of it, now in the set: the tier sets' (precompiled-shaders: the library
# compiles the 9 MB table, 1,278 MB here) and the glmark2 PERF row's
# `cargo build -p yakogl-tools` (the dev profile, opt-level 1), its largest
# at 1,460 MB. The other classes the measurement covers peaked inside what
# they book in the same run, and are left as they were.
#
# `archive` (the yakogl_capi crate) was measured again on main (2026-12-20,
# a 64-thread host, rustc 1.99.1, the same rules), because the gate found
# it over in two Zephyr image rows: 2,562 MB in ok3572_c gl_test and 2,587
# MB in verdin_imx95 gl_test (pull request run 50534085435). The
# measurement above had missed the Zephyr images' archives, now in the set:
# the `cargo build` capi/yakogl_capi.cmake runs for each image
# (aarch64-unknown-none, cortex-a53, release, osal-zephyr, shaderc-online,
# no-shader-table). The Mali gl_test images' (ok3572_c, nanopc_t6,
# verdin_imx95: gpu-mali, gl-test-runner) is the largest, at 2,556 MB; the
# Mali glmark2 and triangle images' (report-es2 in place of the runner)
# peaked at 2,473 MB. The AM62P and i.MX8MP gl_test images' (test-knobs,
# gl-test-runner, with and without msaa-fbo) peaked at 1,477 MB at most,
# the AM62P image without a compiler (precompiled-shaders) at 813 MB. The
# three archives of the measurement above, built again (osal-baremetal for
# aarch64-unknown-none, osal-linux for the host), peaked at 2,217 MB (Mali),
# 1,196 MB (PowerVR) and 2,195 MB (the Mali with mali-shader-nir).
# The other classes these builds reach peaked inside what they book, and
# are left as they were.
#
# `archive` split by the GPU (2026-12-26, rustc 1.99.1, the same rules on a
# 4-thread host, main 6c6d49ab): `archive-mali` is the figures above, every
# archive with `gpu-mali`. `archive` is every other GPU's, measured over the
# 17 closures of the artefact rows (tools/gate/artefact.sh: mesa_entries and
# knob_closures, osal-zephyr, aarch64-unknown-none, release) and the other
# GPUs' image feature sets (test-knobs with gl-test-runner, with msaa-fbo
# where the GPU has it, for powervr, vivante, v3d and v3d71; vivante-st with
# report-es2; powervr with report-es2): 1,293 MB at most (powervr
# shaderc-online,no-shader-table,precompiled-shaders), the controls
# (mesa-reference-table) and the archives without a compiler 615 to 648 MB.
# It keeps the larger 1,477 MB of the AM62P gl_test image above.
#
# `shaderc-nir` (the shader NIR, yakogl_shaderc_nir) was measured when it
# left the Mali's code generator (2026-12-21, a 64-thread host, the same
# rules, issue #30694): its unit-test build peaked at 1,110 MB (the Mali
# set with mali-shader-nir; 1,069 MB without), its library at 1,049 MB in
# the release archive's build for aarch64-unknown-none with
# mali-shader-nir (1,047 MB for the host, 932 MB in the test profile).
# Both are above `other`. The code generator's own compiles fell in the
# same builds (its unit test 1,806 MB, its library 1,465 MB) and stay
# booked as they were.
#
# `gl-unit-test` (yakogl-gl's unit-test binary) was measured again on main
# (2026-12-21, a 64-thread host, rustc 1.99.1, the same rules), because the
# gate found it over: 1,676 MB in the GC7000 tier set's row (pull request
# run 50792619464; the other rows of that run peaked at 1,391 MB at most).
# The set is `cargo test -p yakogl-gl --no-run --lib` in each of the 21
# feature sets the gate builds it in: src/gl/check.rows, the tier sets
# and the sets without a compiler (precompiled-shaders), the test-knobs
# sets, the V3D and Mali sets (with mali-shader-nir too). The largest was
# the PowerVR test-knobs set's, at 1,618 MB; the tier sets' peaked at
# 1,609 MB (PowerVR) and 1,608 MB (GC7000), the smallest (report-es2 sets)
# at about 1,300 MB. The other classes these builds reach peaked inside
# what they book, and are left as they were.
CLASSES = (
    # name                    kind            crate                  feature measured  books
    ("shaderc-mali-unit-test", "unit-test", "yakogl_shaderc_mali", "*", 2159, 2816),
    ("shaderc-mali", "crate", "yakogl_shaderc_mali", "*", 1973, 2560),
    ("shaderc-nir-unit-test", "unit-test", "yakogl_shaderc_nir", "*", 1110, 1408),
    ("shaderc-nir", "crate", "yakogl_shaderc_nir", "*", 1049, 1408),
    ("shaderc-unit-test", "unit-test", "yakogl_shaderc", "*", 1551, 2048),
    ("shaderc", "crate", "yakogl_shaderc", "*", 1460, 1920),
    ("gl-unit-test", "unit-test", "yakogl_gl", "*", 1618, 2048),
    ("gl", "crate", "yakogl_gl", "*", 565, 768),
    ("mali-unit-test", "unit-test", "yakogl_mali", "*", 712, 896),
    ("vivante-unit-test", "unit-test", "yakogl_vivante", "*", 539, 768),
    ("pvr-unit-test", "unit-test", "yakogl_pvr", "*", 513, 768),
    ("v3d-unit-test", "unit-test", "yakogl_v3d", "*", 512, 640),
    ("archive-mali", "crate", "yakogl_capi", "gpu-mali", 2556, 3200),
    ("archive", "crate", "yakogl_capi", "*", 1477, 1920),
    ("drivers", "*", "yakogl_drivers", "*", 1817, 2304),
    ("tools", "crate", "yakogl_tools", "*", 745, 1024),
    ("test-crate", "test-crate", "*", "*", 547, 768),
    ("build-script", "build-script", "*", "*", 169, 256),
    ("dependency", "dependency", "*", "*", 496, 640),
    ("other", "*", "*", "*", 491, 640),
)


def class_named(name):
    for c in CLASSES:
        if c[0] == name:
            return c
    raise KeyError(name)


def units_of(args):
    """(units, crate, kind, class) of a compiler with these arguments: no
    units for a probe, else its class's."""
    crate = None
    for i, a in enumerate(args[:-1]):
        if a == "--crate-name":
            crate = args[i + 1]
            break
    # `___` is cargo's own probe of the target (--print=file-names)
    if crate is None or crate == "___":
        return 0, crate, "probe", None
    if crate.startswith("build_script_"):
        kind = "build-script"
    elif "--test" in args:
        kind = "unit-test"
        for a in args:
            if a.endswith(".rs") and "/tests/" in "/" + a.replace(os.sep, "/"):
                kind = "test-crate"
                break
    elif "--cap-lints" in args:
        # cargo caps the lints of a package that is not a path in the
        # workspace (libc, cc): a dependency from the registry
        kind = "dependency"
    else:
        kind = "crate"
    for c in CLASSES:
        if c[1] in ("*", kind) and c[2] in ("*", crate) and (c[3] == "*" or 'feature="%s"' % c[3] in args):
            return -(-c[5] // UNIT_MB), crate, kind, c
    raise AssertionError("CLASSES has no class for any kind and crate")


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


# Set for the program flock(1) runs once it has the queue lock:
# "<start time>:<1 when a jobserver token was lent, else 0>".
QUEUED = "YAKOGL_CHECK_SLOT_QUEUED"


def inherited_fd(path):
    """The descriptor this process has open on `path`, or None."""
    try:
        want = os.stat(path)
        names = os.listdir("/proc/self/fd")
    except OSError:
        return None
    for name in names:
        fd = int(name)
        if fd <= 2:
            continue
        try:
            st = os.fstat(fd)
        except OSError:
            continue  # the descriptor listdir itself had open
        if (st.st_dev, st.st_ino) == (want.st_dev, want.st_ino):
            return fd
    return None


def take_units(slots_dir, total, need, t0, queued, lend=True):
    """Wait for `need` units; return their fds. `queued` is QUEUED's value
    when flock(1) started this process with the queue lock held. `lend`:
    lend the jobserver token cargo gave this process while it waits."""
    path = os.path.join(slots_dir, "queue")
    fifo = jobserver_fifo()
    queue = None
    if queued:
        lent = queued.endswith(":1")
        queue = inherited_fd(path)
    else:
        got = try_units(slots_dir, total, need)
        if got is not None:
            return got
        lent = lend and bool(fifo)
        if lent:
            js = os.open(fifo, os.O_RDWR)
            os.write(js, b"+")
            os.close(js)
        os.close(os.open(path, os.O_RDWR | os.O_CREAT, 0o600))
        os.environ[QUEUED] = "%r:%d" % (t0, lent)
        try:
            os.execvp("flock", ["flock", "-F", "-x", path, sys.executable, "-I", "-S", os.path.abspath(__file__)]
                      + sys.argv[1:])
        except OSError:
            del os.environ[QUEUED]  # no flock(1): wait here
    if queue is None:
        queue = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
        fcntl.flock(queue, fcntl.LOCK_EX)
    got = try_units(slots_dir, total, need)
    while got is None:
        time.sleep(0.1)
        got = try_units(slots_dir, total, need)
    os.close(queue)
    if lent and fifo:
        js = os.open(fifo, os.O_RDWR)
        while True:
            try:
                if os.read(js, 1):
                    break
            except InterruptedError:
                continue
        os.close(js)
    return got


def tree_rss_kb(pid):
    """The resident memory of pid and its descendants, in kB."""
    total, todo = 0, [pid]
    while todo:
        p = todo.pop()
        try:
            with open("/proc/%d/status" % p) as f:
                for line in f:
                    if line.startswith("VmRSS:"):
                        total += int(line.split()[1])
                        break
            for t in os.listdir("/proc/%d/task" % p):
                with open("/proc/%d/task/%s/children" % (p, t)) as f:
                    todo += [int(x) for x in f.read().split()]
        except (OSError, ValueError):
            pass  # the process ended meanwhile
    return total


def budget_units():
    return max(1, int(os.environ["YAKOGL_CHECK_MEM_BUDGET_MB"]) // UNIT_MB)


def sample_peak(child):
    """Wait for `child`, forwarding SIGTERM, SIGINT and SIGHUP to it; return
    (its exit status, the peak of its process tree in kB)."""

    def forward(signum, _frame):
        try:
            child.send_signal(signum)
        except ProcessLookupError:
            pass

    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, forward)
    peak = [0]
    done = threading.Event()

    def sample():
        while not done.wait(0.1):
            peak[0] = max(peak[0], tree_rss_kb(child.pid))

    sampler = threading.Thread(target=sample, daemon=True)
    sampler.start()
    while True:
        try:
            rc = child.wait()
            break
        except InterruptedError:
            continue
    done.set()
    sampler.join()
    return rc, max(peak[0], resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)


def run_booked(mb, peak_file, cmd):
    """--run: `cmd` with `mb` MB of the budget booked (the docstring, "Other
    processes")."""
    slots_dir = os.environ.get("YAKOGL_CHECK_SLOTS_DIR", "")
    need = -(-mb // UNIT_MB)
    held = []
    queued = os.environ.pop(QUEUED, "")
    if slots_dir and need > 0:
        total = budget_units()
        t0 = float(queued.split(":")[0]) if queued else time.time()
        held = take_units(slots_dir, total, min(need, total), t0, queued, lend=False)
    env = dict(os.environ)
    env.pop("YAKOGL_CHECK_SLOTS_DIR", None)
    try:
        child = subprocess.Popen(cmd, pass_fds=held, env=env)
    except OSError as e:
        sys.stderr.write("check_rustc_slot.py: cannot run %s: %s\n" % (cmd[0], e))
        sys.exit(127)
    rc, peak_kb = sample_peak(child)
    for fd in held:
        os.close(fd)
    try:
        with open(peak_file, "w") as f:
            f.write("%d\n" % peak_kb)
    except OSError:
        pass
    if rc < 0:
        sys.stderr.write("check_rustc_slot.py: %s was killed by signal %d%s\n" % (
            cmd[0], -rc, " (SIGKILL: the host ran out of memory, or something killed it)"
            if -rc == signal.SIGKILL else ""))
        sys.exit(128 - rc)
    sys.exit(rc)


def main():
    if len(sys.argv) >= 5 and sys.argv[1] == "--run":
        if not sys.argv[2].isdigit():
            sys.exit("check_rustc_slot.py: --run %r: not a count of MB" % sys.argv[2])
        run_booked(int(sys.argv[2]), sys.argv[3], sys.argv[4:])
    if len(sys.argv) == 3 and sys.argv[1] == "--fit":
        c = class_named(sys.argv[2])
        print(max(1, budget_units() // -(-c[5] // UNIT_MB)))
        return
    if len(sys.argv) < 2:
        sys.exit("usage: check_rustc_slot.py <rustc> <rustc arguments...> | --fit <class> | "
                 "--run <MB> <peak file> <command...>")
    inner = os.environ.get("YAKOGL_CHECK_INNER_WRAPPER", "")
    cmd = ([inner] if inner else []) + sys.argv[1:]
    slots_dir = os.environ.get("YAKOGL_CHECK_SLOTS_DIR", "")
    need, crate, kind, cls = units_of(sys.argv[2:])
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
    total = budget_units()
    # A class larger than the whole budget runs alone.
    need = min(need, total)
    queued = os.environ.pop(QUEUED, "")
    t0 = float(queued.split(":")[0]) if queued else time.time()
    held = take_units(slots_dir, total, need, t0, queued)
    t1 = time.time()
    # The compiler inherits the unit locks, so they are held while it runs
    # even if this process is killed.
    child = subprocess.Popen(cmd, pass_fds=held, env=dict(os.environ, YAKOGL_CHECK_SLOTS_HELD=slots_dir))

    rc, peak_kb = sample_peak(child)
    t2 = time.time()
    for fd in held:
        os.close(fd)
    ru = resource.getrusage(resource.RUSAGE_CHILDREN)
    if peak_kb > cls[5] * 1024 and not os.environ.get("YAKOGL_CHECK_RUSTC_LOG", ""):
        sys.stderr.write("check_rustc_slot.py: %s (%s) peaked at %d MB, above the %d MB its class %s books "
                         "(tools/check_rustc_slot.py, CLASSES): measure the class again\n"
                         % (crate, kind, peak_kb // 1024, cls[5], cls[0]))
    log = os.environ.get("YAKOGL_CHECK_RUSTC_LOG", "")
    if log:
        line = "%.3f\t%.3f\t%.3f\t%d\t%d\t%s\t%s\t%d\t%s\t%d\t%.2f\n" % (
            t0, t1 - t0, t2 - t1, peak_kb, need, crate, kind, rc, cls[0], cls[5], ru.ru_utime + ru.ru_stime)
        try:
            fd = os.open(log, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o644)
            os.write(fd, line.encode())
            os.close(fd)
        except OSError:
            pass
    if rc < 0:
        # The compiler died of a signal: say which, then die of the same one,
        # so cargo sees what it would have seen without this wrapper. SIGKILL
        # is what the kernel sends a process when the host is out of memory;
        # it takes no handler, so there is none to reset.
        sys.stderr.write("check_rustc_slot.py: %s (%s) was killed by signal %d%s\n" % (
            crate, kind, -rc, " (SIGKILL: the host ran out of memory, or something killed it)"
            if -rc == signal.SIGKILL else ""))
        if -rc not in (signal.SIGKILL, signal.SIGSTOP):
            signal.signal(-rc, signal.SIG_DFL)
        os.kill(os.getpid(), -rc)
    sys.exit(rc)


if __name__ == "__main__":
    main()
