#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of pvr-cmd3d-decode.py: the sample log (built from render.rs's
# print format, dword n = 0xA0000000|n except the shared block and the flags)
# decodes to the expected file byte for byte, from a file and from stdin; then
# the 3D and 3D_PR of the completed kick's dump at placements 0, A, B, C and D.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
td="$here/testdata"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
python3 -I "$here/pvr-cmd3d-decode.py" "$td/pvr-cmd3d-sample.log" >"$tmp"
diff -u "$td/pvr-cmd3d-sample.expected" "$tmp"
python3 -I "$here/pvr-cmd3d-decode.py" <"$td/pvr-cmd3d-sample.log" | diff -u "$td/pvr-cmd3d-sample.expected" -
# 3D_PR (its "render: pr: 3D_PR:" header, placement A; pvr-cmd3d-pr.log: dword
# n = 0xA0000000|n except the words a PR fills): the partial-render fields are
# named, byte for byte
python3 -I "$here/pvr-cmd3d-decode.py" "$td/pvr-cmd3d-pr.log" >"$tmp"
diff -u "$td/pvr-cmd3d-pr.expected" "$tmp"
for w in "PR EOT data address" "PR PBE" "PR Z/S" "pds_pr_bgnd[2].hi  (scratch load)" "SPMSCRATCHBUFFER(PR)" ", 3D_PR, placement A (1, from the log)"; do
	grep -qF "$w" "$td/pvr-cmd3d-pr.expected" || { echo "pvr-cmd3d-decode-selftest: $w missing" >&2; exit 1; }
done
# the ordinary 3D sample is never taken for a 3D_PR
if grep -qF "3D_PR" "$td/pvr-cmd3d-sample.expected"; then
	echo "pvr-cmd3d-decode-selftest: sample taken for 3D_PR" >&2
	exit 1
fi

fail() {
	echo "pvr-cmd3d-decode-selftest: $*" >&2
	sed 's/^/    /' "$tmp" >&2
	exit 1
}

# cmd KIND FLAGS: one command as fmt_pr_cmd prints it (KIND "-": word lines of
# the stall dump, no header); every word 0 but dword 76.
cmd() {
	z="00000000 00000000 00000000 00000000 00000000 00000000 00000000 00000000"
	p="yd: render: pr: "
	if [ "$1" = - ]; then p="yd: "; else echo "${p}$1: 80 words"; fi
	for i in ' 0' ' 8' 16 24 32 40 48 56 64; do echo "${p}c3d[$i]: $z"; done
	echo "${p}c3d[72]: 00000000 00000000 00000000 00000000 $2 00000000 00000000 00000001"
}
# kick N: the placement line and both commands of a kick with a filled frag_pr
kick() {
	echo "yd: render: frag_pr filled (placement $1)"
	cmd 3D 00080180
	cmd 3D_PR 00080180
}
# run [OPTION...]: decode the log on stdin into $tmp
run() { python3 -I "$here/pvr-cmd3d-decode.py" "$@" >"$tmp"; }
# title RECORD TEXT: the record's header line, whole
title() {
	grep -qxF "record $1: c3d, 80 words$2" "$tmp" || fail "record $1: header is not '$2'"
}
# at RECORD DWORD NAME: the whole name of one dword
at() {
	got=$(awk -v r="$1:" -v d="dw$2" '$1 == "record" { on = $2 == r }
		on && $1 == d { sub(/^ *dw[0-9]+ +[0-9a-f]+  /, ""); print }' "$tmp")
	[ "$got" = "$3" ] || fail "record $1 dw$2: '$got', want '$3'"
}
# triple RECORD DWORD NAME SUFFIX: the six dwords of a triple
triple() {
	j=0
	for n in '0].lo' '0].hi' '1].lo' '1].hi' '2].lo' '2].hi'; do
		at "$1" $(($2 + j)) "$3[$n$4"
		j=$((j + 1))
	done
}
# unplaced RECORD DWORD...
unplaced() {
	r=$1
	shift
	for d in "$@"; do at "$r" "$d" "(unplaced)"; done
}
clear70="  (clear)"
clear64="  (clear)  (unpinned)"
load="  (scratch load)  (unpinned)"

kick 0 | run
title 1 ", 3D, placement 0 (0, from the log)"
title 2 ", 3D_PR, placement 0 (0, from the log)"
for r in 1 2; do
	triple $r 70 pds_bgnd "$clear70"
	unplaced $r 62 64 69
done
# only the 3D_PR's words carry the PR annotations
at 1 15 "event_pixel_pds_data"
at 2 15 "event_pixel_pds_data  (PR EOT data address)"

kick 1 | run
title 2 ", 3D_PR, placement A (1, from the log)"
for r in 1 2; do
	triple $r 64 pds_pr_bgnd "$load"
	triple $r 70 pds_bgnd "$clear70"
	unplaced $r 62 63
done

kick 2 | run
title 1 ", 3D, placement B (2, from the log)"
for r in 1 2; do
	triple $r 62 pds_pr_bgnd "$load"
	triple $r 70 pds_bgnd "$clear70"
	unplaced $r 68 69
done

kick 3 | run
title 1 ", 3D, placement C (3, from the log)"
title 2 ", 3D_PR, placement C (3, from the log)"
triple 1 70 pds_pr_bgnd "$load"
triple 2 70 pds_bgnd "$clear70"
unplaced 1 64 69
unplaced 2 64 69

kick 4 | run
title 1 ", 3D, placement D (4, from the log)"
title 2 ", 3D_PR, placement D (4, from the log)"
for r in 1 2; do
	triple $r 64 pds_bgnd "$clear64"
	triple $r 70 pds_pr_bgnd "$load"
done

# --placement overrides the log's line, as a letter or a number
for o in D 4; do
	kick 1 | run --placement $o
	title 1 ", 3D, placement D (4, from --placement)"
	triple 1 64 pds_bgnd "$clear64"
done
if kick 1 | run --placement 5 2>/dev/null; then fail "--placement 5 accepted"; fi

# no placement line, no header: the scratch flag claims neither
cmd - 00080180 | run
title 1 ", command kind unknown (3D or 3D_PR), placement unknown"
triple 1 64 "bgnd@dw64..69" "  (placement unknown)"
triple 1 70 "bgnd@dw70..75" "  (placement unknown)"
at 1 15 "event_pixel_pds_data"
if grep -qF ", 3D_PR" "$tmp"; then fail "3D_PR claimed from the flag"; fi

# C with no header: which triple dword 70 holds depends on the command
{ echo "yd: render: frag_pr filled (placement 3)"; cmd - 00080180; } | run
triple 1 70 "bgnd@dw70..75" "  (3D: scratch load; 3D_PR: clear)"
unplaced 1 64

# no scratch flag: no frag_pr, so no placement moved the clear
{ echo "yd: render: frag_pr filled (placement 4)"; cmd 3D 00000180; } | run
title 1 ", 3D"
triple 1 70 pds_bgnd ""
unplaced 1 64

# a command the ring no longer holds leaves its kind to no later record
{ echo "yd: render: pr: 3D_PR: no longer in the client CCB"; cmd - 00080180; } | run
title 1 ", command kind unknown (3D or 3D_PR), placement unknown"

if echo "no words here" | python3 -I "$here/pvr-cmd3d-decode.py" 2>/dev/null; then
	echo "pvr-cmd3d-decode-selftest: empty input must fail" >&2
	exit 1
fi
echo "pvr-cmd3d-decode-selftest: ok"
