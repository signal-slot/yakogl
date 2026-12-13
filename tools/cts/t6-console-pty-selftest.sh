#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-console-pty.py: relay correctness (its --self-test) and that the relay
# is idle while it waits: its CPU time over a few idle seconds is small, with
# no process holding the pty and with a reader holding it open.
# Usage: t6-console-pty-selftest.sh [path of t6-console-pty.py]
# gate-row: row: tools   t6-console-pty-selftest.sh (t6-console-pty.py blocks while idle and still relays)
# gate-row: run: no_board_env bash tools/cts/t6-console-pty-selftest.sh
# gate-row: reads: tools/cts/t6-console-pty-selftest.sh tools/cts/t6-console-pty.py
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tool=${1:-$here/t6-console-pty.py}
python3 -I "$tool" --self-test >/dev/null || { echo "FAIL relay self-test"; exit 1; }
echo "ok   relay self-test"
python3 -I - "$tool" <<'PY'
import os, subprocess, sys, time

tool = sys.argv[1]
HZ = os.sysconf("SC_CLK_TCK")
IDLE_S = 4
LIMIT = 0.10  # CPU seconds per idle second a blocked relay stays far below


def cpu(pid):
    f = open("/proc/%d/stat" % pid).read().rsplit(")", 1)[1].split()
    return (int(f[11]) + int(f[12])) / HZ


def measure(name, runner):
    env = dict(os.environ, T6_CONSOLE_CMD="sleep 60")  # a console that is silent
    p = subprocess.Popen([sys.executable, "-I", tool, "run", "--", sys.executable, "-I", "-c", runner],
                         env=env, stderr=subprocess.DEVNULL)
    time.sleep(1)
    c0 = cpu(p.pid)
    time.sleep(IDLE_S)
    c1 = cpu(p.pid)
    p.terminate()
    p.wait()
    rate = (c1 - c0) / IDLE_S
    print("%s %s: relay used %.3f CPU s per idle s" % ("ok  " if rate < LIMIT else "FAIL", name, rate))
    return rate < LIMIT


closed = "import time; time.sleep(30)"
opened = ("import os,time; fd=os.open(os.environ['T6_UART'],os.O_RDONLY|os.O_NOCTTY); time.sleep(30)")
ok = measure("no process has the slave open", closed)
ok = measure("a reader holds the slave open", opened) and ok
sys.exit(0 if ok else 1)
PY
