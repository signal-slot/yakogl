#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   am62p-tq-verdict selftest (go, no-go, between, FAIL, short n, missing case)
# gate-row: run: tools/cts/am62p-tq-verdict-selftest.sh
# gate-row: scope: local
#
# Runs tools/cts/am62p-tq-verdict.py on small synthetic gl_test logs under
# tools/cts/testdata/am62p-tq-verdict/ and checks the verdict word and exit.
set -u
here=$(cd "$(dirname "$0")" && pwd)
d=$here/testdata/am62p-tq-verdict
fail=0
t() { # log, word, exit
	out=$(python3 -I "$here/am62p-tq-verdict.py" "$d/$1.log"); rc=$?
	case $out in "tq-verdict: $2:"*) ;; *) echo "FAIL $1: $out"; fail=1;; esac
	[ "$rc" = "$3" ] || { echo "FAIL $1: exit $rc, want $3"; fail=1; }
}
t go go 0
t nogo no-go 0
t between no-go 0
t none inconclusive 1
t shortn inconclusive 1
t missing inconclusive 1
python3 -I "$here/am62p-tq-verdict.py" "$d/absent.log" >/dev/null 2>&1; [ $? = 2 ] || { echo "FAIL absent file"; fail=1; }
[ $fail = 0 ] && echo "am62p-tq-verdict selftest: ok"
exit $fail
