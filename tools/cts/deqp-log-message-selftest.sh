#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The dEQP image's message line (driver/samples/zephyr/deqp/src/deqp_log.c,
# built on the host with test/deqp_log_mock.c): a case that does not pass
# prints dEQP's message through printk, a passing one nothing more, and
# tools/cts/slices.py reads the message into cases.tsv, also when dEQP's own
# stdout copy is on the console too (a UART run).
# gate-row: row: tools   deqp log message selftest (a non-Pass case's message reaches cases.tsv)
# gate-row: run: selftest_row tools/cts/deqp-log-message-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
sample=$here/../../driver/samples/zephyr/deqp
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

cc -std=gnu11 -O1 -g -Wall -Wextra -Werror -fsanitize=address,undefined \
	-fno-sanitize-recover=undefined -I"$sample/test/stub" \
	"$sample/test/deqp_log_mock.c" -o "$tmp/mock"
mkdir "$tmp/slice"
"$tmp/mock" > "$tmp/slice/console.txt"

p=dEQP-GLES2.mock
x=$(printf '%*s' 479 '' | tr ' ' x)
cat > "$tmp/console.want" <<END
deqp: Pass $p.pass
deqp: QualityWarning $p.warning
  QualityWarning (Low-quality result)
deqp: Fail $p.fail
  Fail (a < b && "c" isn't > 0)
deqp: NotSupported $p.empty
deqp: NotSupported $p.none
deqp: InternalError $p.lines
  InternalError (first line second line )
deqp: Fail $p.long
  Fail ($x)
deqp: Pass $p.after
deqp: summary: 8 cases begun, 8 with a result, 0 without
END
diff "$tmp/console.want" "$tmp/slice/console.txt" || fail "the image's console"

row() { printf '%s\t%s\t-\t%s\n' "$p.$1" "$2" "$3"; }
{
	row after Pass ''
	row empty NotSupported ''
	row fail Fail "a < b && \"c\" isn't > 0"
	row lines InternalError 'first line second line'
	row long Fail "$x"
	row none NotSupported ''
	row pass Pass ''
	row warning QualityWarning 'Low-quality result'
} > "$tmp/cases.want"
record() {
	python3 -I "$here/slices.py" cases --stdout "$tmp/slice" | tail -n +5 |
		diff "$tmp/cases.want" - || fail "$1: cases.tsv"
}
record "printk only"

# a UART run: dEQP's "Test case" line before each case and its own copy of the
# result line after ours
awk -v p="$p" '
	function own() { if (st != "") print "  " st " (" text ")"; st = "" }
	/^deqp: summary/ { own() }
	/^deqp: [A-Z]/ && $2 != "summary:" {
		own()
		print "Test case \047" $3 "\047.."
		print
		st = $2; text = st
		next
	}
	/^  / { print; text = $0; sub(/^[^(]*\(/, "", text); sub(/\)$/, "", text); next }
	{ print }
	' "$tmp/slice/console.txt" > "$tmp/uart.txt"
mv "$tmp/uart.txt" "$tmp/slice/console.txt"
record "with dEQP's own lines"

echo "deqp-log-message selftest: ok"
