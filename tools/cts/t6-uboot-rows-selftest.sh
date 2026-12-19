#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-uboot-rows-selftest.sh - t6-uboot-rows.sh with a fake prompt-go.
#
#   bash tools/cts/t6-uboot-rows-selftest.sh
#
# t6-uboot-rows.sh with a fake prompt-go (local route) and judging recorded
# lease-route transcripts (T6_CONSOLE=lease): rows.tsv, the stop rule, resume.
# gate-row: row: tools   t6-uboot-rows-selftest.sh (the T6 dEQP row runner, local and lease route)
# gate-row: run: selftest_row tools/cts/t6-uboot-rows-selftest.sh
if [ -z "$BASH_VERSION" ]; then exec bash "$0" "$@"; fi
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# Every case sees only the route variables it declares: the caller's
# T6_CONSOLE, T6_HAND and T6_POWER (a lease-route session sets them) are dropped.
unset T6_CONSOLE T6_HAND T6_POWER T6_LEASE_TRANSCRIPTS
T=$(mktemp -d "${TMPDIR:-/tmp}/t6rows.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
fails=0
# check <name> <command...>: ok when the command succeeds
check() {
	local n=$1
	shift
	if "$@"; then echo "ok: $n"; else echo "FAIL: $n"; fails=$((fails + 1)); fi
}
eq() { [ "$1" = "$2" ]; }
lines() { wc -l < "$1" | tr -d ' '; }

cat > "$T/tree.txt" <<'X'
# image T6S1R01: 1
# image T6S1R02: 2
# image T6S1R03: 3
# image T6S1R04: 4
# image T6S1R05: 5
X
for l in T6S1R01 T6S1R02 T6S1R03 T6S1R04; do
	mkdir -p "$T/img/$l/zephyr"
	echo "$l" > "$T/img/$l/zephyr/zephyr.bin"
done
mkdir -p "$T/img/T6S1R05" # label known, no zephyr.bin

# Fake prompt-go: its exit code is the first line of $FAKE_CODES (consumed).
cat > "$T/fake.sh" <<'X'
#!/bin/sh
echo "$@" >> "$FAKE_CALLS"
code=$(head -n 1 "$FAKE_CODES"); sed -i 1d "$FAKE_CODES"
echo "prompt-go.sh: record /rec/$(cat "$1")"
exit "$code"
X
chmod +x "$T/fake.sh"
export PROMPT_GO=$T/fake.sh TREE=$T/tree.txt FAKE_CALLS=$T/calls FAKE_CODES=$T/codes
R=$HERE/t6-uboot-rows.sh
run() { bash "$R" "$@" > "$T/stdout" 2> "$T/stderr"; }
row() { awk -F'\t' -v l="$1" -v c="$2" -v r="$3" '$1 == l && $2 == c && $4 == r { f = 1 } END { exit !f }' "$4"; }

: > "$FAKE_CALLS"
run "$T/img" "$T/o1" T6S1R01 NOPE
check "unknown label refused with 2" eq $? 2
check "unknown label: nothing ran" test ! -s "$FAKE_CALLS"

run "$T/img" "$T/o1" T6S1R01 T6S1R05
check "missing image refused with 2" eq $? 2
check "missing image: nothing ran" test ! -s "$FAKE_CALLS"

printf '0\n11\n0\n' > "$FAKE_CODES"
run "$T/img" "$T/o2" T6S1R01 T6S1R02 T6S1R03 --go
check "0/11/0 run exits 0" eq $? 0
check "0/11/0 gives three rows" eq "$(lines "$T/o2/rows.tsv")" 3
check "row 2 is 11 with its record" row T6S1R02 11 /rec/T6S1R02 "$T/o2/rows.tsv"
check "--go passed on" grep -q -- '--go' "$FAKE_CALLS"
check "deqp probe passed" grep -q ' deqp' "$FAKE_CALLS"

: > "$FAKE_CALLS"
printf '0\n10\n0\n' > "$FAKE_CODES"
run "$T/img" "$T/o3" T6S1R01 T6S1R02 T6S1R03 T6S1R04
check "stop at 10 exits 3" eq $? 3
check "stop at 10: two rows" eq "$(lines "$T/o3/rows.tsv")" 2
check "stop at 10: two calls, later labels unrun" eq "$(lines "$FAKE_CALLS")" 2
check "stop says a person may be needed" grep -q 'may need a person' "$T/stderr"
check "no --go without --go" test -z "$(grep -- '--go' "$FAKE_CALLS")"

# 13 (console lost after go): UNREAD, stop; its row is never a failing row.
: > "$FAKE_CALLS"
printf '0\n13\n0\n' > "$FAKE_CODES"
run "$T/img" "$T/o4" T6S1R01 T6S1R02 T6S1R03 T6S1R04
check "stop at 13 exits 3" eq $? 3
check "stop at 13: two rows" eq "$(lines "$T/o4/rows.tsv")" 2
check "stop at 13: two calls, later labels unrun" eq "$(lines "$FAKE_CALLS")" 2
check "13 row is UNREAD, not a failing row" awk -F'\t' '$1 == "T6S1R02" && $2 == 13 && $3 ~ /UNREAD/ && $3 !~ /FAIL/ { f = 1 } END { exit !f }' "$T/o4/rows.tsv"
check "13 stop names a new console connection" grep -q 'new console connection' "$T/stderr"

# resume: R01 done (0), R02 stopped at 10 (not done): R02..R04 run.
: > "$FAKE_CALLS"
printf '0\n11\n0\n' > "$FAKE_CODES"
run "$T/img" "$T/o3" T6S1R01 T6S1R02 T6S1R03 T6S1R04
check "resume exits 0" eq $? 0
check "resume ran three rows" eq "$(lines "$FAKE_CALLS")" 3
check "resume skipped the done row" test -z "$(grep T6S1R01 "$FAKE_CALLS")"
check "R01 once in rows.tsv" eq "$(cut -f1 "$T/o3/rows.tsv" | grep -c T6S1R01)" 1

# Lease route (T6_CONSOLE=lease): judged from transcripts through
# prompt-go.py judge. Transcript = the typed prompt exchange for the image
# (made here from its size and crc) + a recorded image console, read only.
D=$HERE/../../driver/tools/kexec-zephyr/testdata
GOPY=$HERE/../../driver/tools/uboot-t6/prompt-go.py
mkdir -p "$T/tr"
mk_tr() { # <LABEL> <console file> -> $T/tr/<LABEL>.txt
	local sz crc hx
	sz=$(stat -c %s "$T/img/$1/zephyr/zephyr.bin")
	crc=$(python3 -I -c 'import sys,zlib;print("%08x"%zlib.crc32(open(sys.argv[1],"rb").read()))' "$T/img/$1/zephyr/zephyr.bin")
	hx=$(printf '%x' "$sz")
	{
		printf 'Hit any key to stop autoboot:  0\n=> ext4size mmc 0:1 /boot/yakogl/%s.bin\n=> printenv filesize\nfilesize=%s\n' "$1" "$hx"
		printf '=> ext4load mmc 0:1 0x10000000 /boot/yakogl/%s.bin\n%s bytes read in 1 ms (1 MiB/s)\n' "$1" "$sz"
		printf '=> md.l 0x10000038 1\n10000038: 644d5241                             ARMd\n'
		printf '=> crc32 0x10000000 %s\ncrc32 for 10000000 ... %08x ==> %s\n=> go 0x10000000\n' "$hx" "$((0x10000000 + sz - 1))" "$crc"
		cat "$2"
	} > "$T/tr/$1.txt"
}
mk_tr T6S1R01 "$D/t6_fw-uboot-real.uart"
mk_tr T6S1R02 "$D/t6_cold-uboot-real.uart"
mk_tr T6S1R03 "$D/t6_gpu-uboot-real.uart"
export T6_LEASE_TRANSCRIPTS=$T/tr
L() { T6_CONSOLE=lease run "$@"; }
rcof() { awk -F'\t' -v l="$2" '$1 == l { print $2 }' "$1/rows.tsv"; }
direct() { # <LABEL> [--linux-back]: prompt-go.py judge's own code for the transcript
	local l=$1 sz crc
	shift
	sz=$(stat -c %s "$T/img/$l/zephyr/zephyr.bin")
	crc=$(python3 -I -c 'import sys,zlib;print("%08x"%zlib.crc32(open(sys.argv[1],"rb").read()))' "$T/img/$l/zephyr/zephyr.bin")
	python3 -I "$GOPY" judge "$T/tr/$l.txt" "$T/direct.$l" "$l.bin" "$sz" "$crc" deqp "$@" > /dev/null 2>&1
	echo $?
}

: > "$FAKE_CALLS"
L "$T/img" "$T/l0" T6S1R01 --go
check "lease: --go refused with 2" eq $? 2
(unset T6_LEASE_TRANSCRIPTS; T6_CONSOLE=lease run "$T/img" "$T/l0" T6S1R01)
check "lease: no transcript directory refused with 2" eq $? 2

# the recorded consoles end without a login: with the route's new-boot_id
# marker each is a judged row, without it judge stops at 10.
for l in T6S1R01 T6S1R02 T6S1R03; do : > "$T/tr/$l.linux-back"; done
L "$T/img" "$T/l1" T6S1R01 T6S1R03 T6S1R02 T6S1R04
rc=$?
check "lease: the local prompt-go never ran" test ! -s "$FAKE_CALLS"
check "lease: stops at a code other than 0/11 (exit 3)" eq "$rc" 3
check "lease: stop leaves the later label unjudged" eq "$(rcof "$T/l1" T6S1R04)" ""
for l in T6S1R01 T6S1R03 T6S1R02; do
	r=$(rcof "$T/l1" $l)
	[ -n "$r" ] || continue
	check "lease: $l row code is prompt-go.py judge's own" eq "$r" "$(direct $l --linux-back)"
	check "lease: $l row names a record directory" awk -F'\t' -v l=$l -v d="$T/l1/$l.rec" '$1 == l && $4 == d { f = 1 } END { exit !f }' "$T/l1/rows.tsv"
	[ "$r" = 11 ] && check "lease: $l FAIL row has verdict.txt" test -s "$T/l1/$l.rec/verdict.txt"
done

# a label with no transcript yet: stop 3, no row
rm -f "$T/tr/T6S1R04.txt"
L "$T/img" "$T/l2" T6S1R01 T6S1R04
check "lease: missing transcript stops with 3" eq $? 3
check "lease: missing transcript: no row for it" eq "$(rcof "$T/l2" T6S1R04)" ""

# without the marker the same transcript stops at judge's 10 (no login), 3 here
rm -f "$T/tr/T6S1R01.linux-back"
L "$T/img" "$T/l3" T6S1R01 T6S1R02
check "lease: no marker, no login: stops with 3" eq $? 3
check "lease: no marker: row is judge's code without --linux-back" eq "$(rcof "$T/l3" T6S1R01)" "$(direct T6S1R01)"
check "lease: no marker: judge's code is not the marker run's" test "$(direct T6S1R01)" != "$(direct T6S1R01 --linux-back)"

# resume: rows done with 0/11 are skipped, others rerun
L "$T/img" "$T/l1" T6S1R01 T6S1R03 T6S1R02 T6S1R04 > /dev/null
check "lease: rerun does not repeat a finished row" eq "$(cut -f1 "$T/l1/rows.tsv" | grep -c T6S1R01)" 1
unset T6_LEASE_TRANSCRIPTS

if [ "$fails" = 0 ]; then echo "t6-uboot-rows-selftest: all ok"; exit 0; fi
echo "t6-uboot-rows-selftest: $fails failed"
exit 1
