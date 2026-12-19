#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test: tools/cts/deqp-uart-tally.py rejoins a result line that the
# OK3572-C's watchdog first-feed line ("yakogl-wdt: ok3572_c first feed at N
# ms", images before 96414d004) split, in the status, in the name, or with
# the foreign line itself cut. The synthetic console is
# testdata/deqp-uart-tally-split.console.txt. Each split case must be one
# result with its own status (a Pass counted once as Pass), nothing damaged,
# no loss reported, and a split that is not that line must stay unjoined.
#
#   tools/cts/deqp-uart-tally-split-selftest.sh
#
# deqp-uart-tally.py rejoins a result line that the OK3572-C watchdog's
# first-feed line split (images before 96414d004): a synthetic console.
# gate-row: row: tools   deqp-uart-tally-split-selftest.sh (a result line split by the watchdog's first-feed line is one result)
# gate-row: run: selftest_row tools/cts/deqp-uart-tally-split-selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
exec python3 -I - <<'PY'
import importlib.util
sp = importlib.util.spec_from_file_location("tally", "tools/cts/deqp-uart-tally.py")
t = importlib.util.module_from_spec(sp)
sp.loader.exec_module(t)
P = "dEQP-GLES2.functional.state_query.a."
text = open("tools/cts/testdata/deqp-uart-tally-split.console.txt").read()
r = t.scan(text)
want = {P + "one": "Pass", P + "two": "Pass", P + "three": "Pass", P + "four": "Fail"}
checks = [
    ("every split case is one result with its own status", r["got"] == want),
    ("no result line is damaged", r["damaged"] == []),
    ("the image's counters agree: nothing lost", r["loss"] is None),
    ("another foreign line is not rejoined",
     "deqp: Pass" + " " + P + "x\n" not in t.rejoin_wdt(["deqp: Pa", "other: line", "ss " + P + "x"])),
    ("a foreign line at a line start joins nothing",
     t.rejoin_wdt(["yakogl-wdt: ok3572_c first feed at 1 ms", "deqp: Pass " + P + "y"])
     == ["yakogl-wdt: ok3572_c first feed at 1 ms", "deqp: Pass " + P + "y"]),
    ("a time stamp on both parts is dropped from the second",
     t.scan("10:00:01 deqp: Pyakogl-wdt: ok3572_c first feed at 1000 ms\n10:00:02 ass " + P + "z\n")["got"]
     == {P + "z": "Pass"}),
]
bad = 0
for desc, ok in checks:
    print("  %s  %s" % ("ok  " if ok else "FAIL", desc))
    bad += not ok
raise SystemExit(1 if bad else 0)
PY
