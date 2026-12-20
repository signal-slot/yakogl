#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   ok3572 stop keys: the one-request stop reaches U-Boot before its autoboot check
# gate-row: run: python3 -I tools/ok3572_stopkey_selftest.py
"""Replay self-test of `ok3572_uboot_console.py stop-step`.

A recorded OK3572-C console (U-Boot's banner, "Loading Environment", the
autoboot line) is replayed on a virtual clock into a model of the farm's
serial server that runs the step's calls one after another, each write
taking a slow feeder's latency. U-Boot's autoboot check is the instant of
its "Hit key to stop autoboot" line. The stop holds when a key reaches the
console before that instant, with the server's slow feeder and a late
reply to the first wait. The same replay of the old shape, the wait in one
message and the keys in a message after the agent's round trip, must fail:
that shows the check can fail. STOPKEY_SELFTEST_LATE=1 runs only that
shape as the step under test (exit 1).
"""
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("ok3572_uboot_console", os.path.join(HERE, "ok3572_uboot_console.py"))
con = importlib.util.module_from_spec(spec)
spec.loader.exec_module(con)

# the recorded console: (seconds from SPL's line, text), from the logs of the
# cycles that were not stopped (the gaps are the ones the note gives)
RECORD = [
    (0.00, "U-Boot SPL board init\r\n"),
    (1.60, "\r\nU-Boot v5 (Jun 03 2026 - 17:21:06 +0800)\r\n"),
    (2.10, "Model: Forlinx OK3572-C\r\n"),
    (2.30, "Loading Environment from MMC... "),
    (2.55, "Hit key to stop autoboot('SPACE'):  0 \r\n"),
]
AUTOBOOT = [t for t, x in RECORD if "Hit key" in x][0]
SERVER_LATENCY = 0.35      # slow feeder: each serial call costs this long
FIRST_REPLY_LATE = 0.5     # the first wait's reply comes this late after its line
AGENT_ROUND_TRIP = 6.0     # an agent's turn between two messages


def replay(requests, agent_gap):
    """[(time, text)] of the writes; requests: a list of call lists, each one message."""
    clock, writes = 0.0, []
    for n, calls in enumerate(requests):
        if n:
            clock += agent_gap
        for c in calls:
            if c["call"] == "serial_expect":
                seen = [t for t, x in RECORD if c["text"].strip("\n") in x]
                if seen:
                    clock = max(clock, seen[0] + FIRST_REPLY_LATE)
                else:
                    return writes   # never seen
            else:
                clock += SERVER_LATENCY
                writes.append((clock, c["text"]))
    return writes


def stops(writes):
    return any(t < AUTOBOOT and " " in x for t, x in writes)


def main():
    step = con.stop_step()
    if os.environ.get("STOPKEY_SELFTEST_LATE") == "1":
        # the old shape: the banner wait, a round trip, then the keys
        step_req = [step[:1], step[1:]]
    else:
        step_req = [step]
    bad = 0

    def check(name, ok):
        nonlocal bad
        print("%s %s" % ("ok  " if ok else "FAIL", name))
        bad += not ok

    check("the step is one request: waits and writes in one list",
          step[0]["call"] == "serial_expect" and any(c["call"] == "serial_write" for c in step))
    check("the step writes keys right after the banner wait, before the wait for the env line",
          step[1]["call"] == "serial_write" and step[1]["text"].strip() == "")
    check("the keys reach the console before U-Boot's autoboot check", stops(replay(step_req, AGENT_ROUND_TRIP)))
    # the check must be able to fail: keys after the agent's round trip come late
    old = replay([step[:1], step[1:]], AGENT_ROUND_TRIP)
    check("the old shape (wait and keys in two messages) is caught as late", not stops(old))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
