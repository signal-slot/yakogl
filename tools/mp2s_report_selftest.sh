#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mp2s_report_selftest.sh - tools/mp2s_report.py without a board (plan #362,
# item report-builder).
#
#   tools/mp2s_report_selftest.sh
#
# Fake record directories under $TMPDIR, one per case:
#   - complete: verdict file, console log, identical manifest pair -> exit 0,
#     the record name and sha8, the verdict lines, "boots left 1" / "boots
#     left 0" / the login prompt with their line numbers, "byte-identical:
#     yes", both draft comments with "Result: met";
#   - no manifest -> exit 3, "missing: sha256 manifest";
#   - differing manifest -> exit 0, "byte-identical: no", the stock file that
#     differs, our yakogl/standalone/ file listed apart, "Result: not met";
#   - a *manifest*diff* file instead of the pair, identical and differing;
#   - the note's session layout: console.log and raw.log (the prompt only in
#     raw.log), boot-before.txt / boot-after.txt, a "VERDICT: PASS" and a
#     "VERDICT: FAIL" line of mp2s_record_check.py;
#   - an IP address, a /dev/tty path, a USB serial, a host name and the
#     BOARD_HOST value in the record -> every one replaced with <redacted>,
#     no address left in the output, the count printed;
#   - no console log, no verdict file, a name without a sha8 -> exit 3;
#   - another image and count (3 boots): the count from env-default.txt, from
#     default.txt or from --count, the image from --image; both draft comments
#     name them; "boots left 2" gone -> exit 3; neither in the record nor
#     given -> exit 3 and no report; a contradicting option -> exit 64;
#   - session.txt's "mp2s-session: image:" line: that name is reported, also
#     over the console's banner; --image overrides it; a record without the
#     line is reported as before (the banner, or --image);
#   - usage errors -> exit 64.
#
# A tools/check.sh row for this selftest waits for plan #341, so it is run
# by hand: tools/mp2s_report_selftest.sh
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
T=$(mktemp -d "${TMPDIR:-$here}/mp2s-report-selftest.XXXXXX")
trap 'rm -rf "$T"' EXIT
pass=0
fail=0

report() { python3 -I "$here/mp2s_report.py" "$@"; }

ok() { pass=$((pass + 1)); echo "ok $pass - $1"; }
bad() { fail=$((fail + 1)); echo "not ok - $1"; }

# run NAME WANT_RC DIR...: runs the tool, keeps stdout in $T/NAME.out.
run() {
	local name=$1 want=$2 rc=0
	shift 2
	report "$@" >"$T/$name.out" 2>"$T/$name.err" || rc=$?
	if [ "$rc" = "$want" ]; then ok "$name: exit $rc"; else bad "$name: exit $rc, want $want"; cat "$T/$name.out" "$T/$name.err"; fi
}
has() { # NAME TEXT (fixed string)
	if grep -qF -- "$2" "$T/$1.out"; then ok "$1: has '$2'"; else bad "$1: lacks '$2'"; fi
}
hasnt() { # NAME ERE
	if grep -qE -- "$2" "$T/$1.out"; then bad "$1: matches /$2/"; grep -nE -- "$2" "$T/$1.out"; else ok "$1: no /$2/"; fi
}

H1=1111111111111111111111111111111111111111111111111111111111111111
H2=2222222222222222222222222222222222222222222222222222222222222222
H3=3333333333333333333333333333333333333333333333333333333333333333
H4=4444444444444444444444444444444444444444444444444444444444444444

# mkrec DIR: a complete record.
mkrec() {
	mkdir -p "$1"
	cat >"$1/record-verdict.txt" <<-EOF
	verdict: ok
	PASS boots left 1 then 0, then Linux
	ok 1 - image ran twice
	some other line
	EOF
	cat >"$1/console.log" <<-'EOF'
	1763200000 NOTICE:  BL2: v2.10-stm32mp2-r1.0
	1763200001 mp2s: undo: setenv mp2s_left 0; saveenv; boot   (or a PC: delete yakogl/standalone/boot.scr.uimg)
	1763200002 mp2s: default /yakogl/standalone/default.bin, boots left 1
	1763200003 mp2s: loaded 1a2b0 bytes at 0xa0000000, RAM footprint 0x22000 of the 0x10000000-byte window
	1763200004 mp2s: go 0xa0000000
	1763200005 mp2_hello: stm32mp257f_dk, console usart2 at 115200 baud
	1763200040 NOTICE:  BL2: v2.10-stm32mp2-r1.0
	1763200041 mp2s: default /yakogl/standalone/default.bin, boots left 0
	1763200042 mp2s: go 0xa0000000
	1763200080 NOTICE:  BL2: v2.10-stm32mp2-r1.0
	1763200081 mp2s: default used up, booting Linux
	1763200082 SCRIPT FAILED: continuing...
	1763200100 stm32mp25-disco-e3-c4 login:
	EOF
	printf '%s  ./st-boot.scr.uimg\n%s  ./mmc0_extlinux/extlinux.conf\n%s  ./yakogl/standalone/boot.scr.uimg\n' \
		"$H1" "$H2" "$H3" >"$1/boot-manifest-before.txt"
	cp "$1/boot-manifest-before.txt" "$1/boot-manifest-after.txt"
	echo 'mp2s_left=2' >"$1/env-default.txt"
}

R=$T/records/stm32mp257f-dk
NAME=20261116-1015-standalone-mp2_hello-1556113d

# complete
mkrec "$R/$NAME"
run complete 0 "$R/$NAME"
has complete "record: \`$NAME\`"
has complete "commit: \`1556113d\`"
has complete '`record-verdict.txt`: `verdict: ok`'
has complete '`record-verdict.txt`: `PASS boots left 1 then 0, then Linux`'
has complete '`record-verdict.txt`: `ok 1 - image ran twice`'
hasnt complete 'some other line'
has complete '`console.log:3`: `1763200002 mp2s: default /yakogl/standalone/default.bin, boots left 1`'
has complete '`console.log:8`: `1763200041 mp2s: default /yakogl/standalone/default.bin, boots left 0`'
has complete '`console.log:12`: `1763200082 SCRIPT FAILED: continuing...`'
has complete '`console.log:13`: `1763200100 <redacted> login:`'
has complete 'order boots left 1, boots left 0, Linux login: yes'
has complete 'stock boot files byte-identical: yes'
has complete '## Draft comment for #1281 (not posted)'
has complete '## Draft comment for #7 (not posted)'
has complete '> Result: met.'
has complete "criterion 'a standalone boot from its own storage'"
has complete '`default mp2_hello 2`'
has complete '> - console: `boots left 1` at `console.log:3`, `boots left 0` at `console.log:8`, OpenSTLinux login at `console.log:13`'
has complete '(two counted boots, then OpenSTLinux by itself)'
hasnt complete '^missing: |- missing: '
hasnt complete 'stm32mp25-disco'
has complete 'redactions: 1 '

# no manifest
mkrec "$T/nomani/20261116-1016-standalone-1556113d"
rm "$T"/nomani/*/boot-manifest-*
run nomanifest 3 "$T/nomani/20261116-1016-standalone-1556113d"
has nomanifest '- missing: sha256 manifest'
has nomanifest 'stock boot files byte-identical: missing'
has nomanifest 'Result: incomplete record.'
has nomanifest 'boots left 1'

# differing manifest (one stock file changed, one stock file added, our file removed)
D=$T/diffm/20261116-1017-standalone-1556113d
mkrec "$D"
printf '%s  ./st-boot.scr.uimg\n%s  ./mmc0_extlinux/extlinux.conf\n%s  ./ubootefi.var\n' \
	"$H1" "$H4" "$H2" >"$D/boot-manifest-after.txt"
run diffmanifest 0 "$D"
has diffmanifest 'stock boot files byte-identical: no'
has diffmanifest 'differs (changed): `./mmc0_extlinux/extlinux.conf`'
has diffmanifest 'differs (added): `./ubootefi.var`'
has diffmanifest 'ours, not counted (removed): `./yakogl/standalone/boot.scr.uimg`'
hasnt diffmanifest 'differs \(.*\): `./st-boot'
has diffmanifest 'Result: not met.'

# a diff file instead of the pair
D=$T/difffile/20261116-1018-standalone-1556113d
mkrec "$D"
rm "$D"/boot-manifest-*
: >"$D/boot-manifest-diff.txt"
run difffile-same 0 "$D"
has difffile-same 'from `boot-manifest-diff.txt`'
has difffile-same 'stock boot files byte-identical: yes'
printf -- '--- before\n+++ after\n@@ -1,1 +1,1 @@\n-%s  ./st-boot.scr.uimg\n+%s  ./st-boot.scr.uimg\n' "$H1" "$H2" >"$D/boot-manifest-diff.txt"
run difffile-differ 0 "$D"
has difffile-differ 'stock boot files byte-identical: no'
has difffile-differ 'differs (changed): `./st-boot.scr.uimg`'

# the layout of the note's session (steps 2, 3, 6 and 7): console.log without
# the prompt, raw.log with it and the same mp2s lines unstamped,
# boot-before.txt / boot-after.txt, mp2s_record_check.py's "VERDICT:" line.
D=$T/session/20261116-1024-standalone-mp2_hello-1556113d
mkrec "$D"
grep -v 'login:' "$D/console.log" >"$D/c" && mv "$D/c" "$D/console.log"
{
	echo 'NOTICE:  BL2: v2.10-stm32mp2-r1.0'
	echo 'mp2s: default /yakogl/standalone/default.bin, boots left 1'
	echo 'mp2s: default /yakogl/standalone/default.bin, boots left 0'
	echo 'mp2s: default used up, booting Linux'
	echo 'stm32mp25-disco-e3-c4 login: '
} >"$D/raw.log"
mv "$D/boot-manifest-before.txt" "$D/boot-before.txt"
mv "$D/boot-manifest-after.txt" "$D/boot-after.txt"
echo 'VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record' >"$D/record-check-verdict.txt"
run session 0 "$D"
has session '`record-check-verdict.txt`: `VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record`'
has session '`console.log:3`: `1763200002 mp2s: default /yakogl/standalone/default.bin, boots left 1`'
has session '`raw.log:5`: `<redacted> login:`'
hasnt session '`raw.log:[1-4]`'
has session 'order boots left 1, boots left 0, Linux login: yes'
has session 'from `boot-before.txt` against `boot-after.txt`'
has session 'stock boot files byte-identical: yes'
has session '> Result: met.'
echo 'VERDICT: FAIL boot 2: no image line after mp2s: go' >"$D/record-check-verdict.txt"
run session-fail 0 "$D"
has session-fail '- problem: VERDICT: FAIL boot 2'
has session-fail '> Result: not met.'

# redaction. The private addresses and the root login are put together at
# run time: tools/release/redaction-scan.py scans the tree, and a literal
# RFC 1918, link-local or root@<host> value in this file is a finding there.
ip4a=$(printf '%d.%d.%d.%d' 192 168 10 23)
ip4b=$(printf '%d.%d.%d.%d' 10 1 2 3)
ip6=$(printf '%s80::1ff:fe23:4567:890a' fe)
login=$(printf '%s@%s' root board7)
D=$T/ip/20261116-1019-standalone-1556113d
mkrec "$D"
cat >>"$D/record-verdict.txt" <<-EOF
FAIL ssh to $ip4a port 22 timed out (via dk-lab.example.lan)
not ok 2 - console /dev/ttyUSB0 serial: 002A00123456 on $ip6
verdict: ok on secretboardhost
EOF
sed -i "0,/mp2s: go 0xa0000000\$/s|mp2s: go 0xa0000000\$|mp2s: refused: load failed from $ip4b $login, booting Linux|" "$D/console.log"
BOARD_HOST=secretboardhost run ip 0 "$D"
has ip '<redacted>'
hasnt ip '([0-9]{1,3}\.){3}[0-9]{1,3}'
hasnt ip 'fe80|::1ff'
hasnt ip '/dev/tty'
hasnt ip '002A00123456'
hasnt ip 'secretboardhost'
hasnt ip 'dk-lab|example\.lan|board7'
has ip 'FAIL ssh to <redacted> port 22'
has ip 'mp2s: refused: load failed from <redacted> root@<redacted>, booting Linux'
has ip 'serial: <redacted>'
has ip 'Result: not met.'
has ip 'redactions: 9 '

# other missing parts
D=$T/nolog/20261116-1020-standalone-1556113d
mkrec "$D"
rm "$D/console.log"
run nolog 3 --image mp2_hello "$D"
has nolog '- missing: console log (console.log, *.log)'
D=$T/noverdict/20261116-1021-standalone-1556113d
mkrec "$D"
rm "$D/record-verdict.txt"
run noverdict 3 "$D"
has noverdict '- missing: verdict file'
D=$T/nolinux/20261116-1022-standalone-1556113d
mkrec "$D"
sed -i '/login:/d' "$D/console.log"
run nolinux 3 "$D"
has nolinux "- missing: console line 'Linux login'"
D=$T/nosha/20261116-1023-standalone
mkrec "$D"
run nosha 3 "$D"
has nosha '- missing: commit sha8 in the record name'

# another image, another count
D=$T/other/20261116-1025-standalone-1556113d
mkrec "$D"
sed -i 's/mp2_hello: stm32mp257f_dk, console usart2 at 115200 baud/mp2: board: run over: PSCI SYSTEM_RESET at 900 ms/' "$D/console.log"
sed -i '/boots left 1$/i 1763200001 mp2s: default /yakogl/standalone/default.bin, boots left 2' "$D/console.log"
echo 'mp2s_left=3' >"$D/env-default.txt"
run other 0 --image glmark2-es2 "$D"
has other '`default glmark2-es2 3`'
has other '(three counted boots, then OpenSTLinux by itself)'
has other 'order boots left 2, boots left 1, boots left 0, Linux login: yes'
has other '> - console: `boots left 2` at `console.log:3`, `boots left 1` at `console.log:4`, `boots left 0` at `console.log:9`'
has other '> Result: met.'
hasnt other 'mp2_hello'
run other-noimage 3 "$D"
hasnt other-noimage '.'
if grep -qF 'pass --image' "$T/other-noimage.err"; then ok "other-noimage: says --image"; else bad "other-noimage: no --image message"; fi
run other-wrongcount 64 --image glmark2-es2 --count 2 "$D"
rm "$D/env-default.txt"
run other-nocount 3 --image glmark2-es2 "$D"
hasnt other-nocount '.'
if grep -qF 'pass --count' "$T/other-nocount.err"; then ok "other-nocount: says --count"; else bad "other-nocount: no --count message"; fi
run other-optcount 0 --image=glmark2-es2 --count=3 "$D"
has other-optcount '`default glmark2-es2 3`'
echo 'board-stm32mp2-standalone.sh stm32mp257f-dk: default set for 3 boots; nothing was rebooted.' >"$D/default.txt"
run other-runner 0 --image glmark2-es2 "$D"
has other-runner '`default glmark2-es2 3`'
echo 'mp2s_left=2' >"$D/env-default.txt"
run other-disagree 3 --image glmark2-es2 "$D"
rm "$D/env-default.txt"
sed -i '/boots left 2$/d' "$D/console.log"
run other-noleft2 3 --image glmark2-es2 "$D"
has other-noleft2 "- missing: console line 'boots left 2'"
has other-noleft2 'Result: incomplete record.'
run banner-contradicted 64 --image glmark2-es2 "$R/$NAME"

# the name the session driver recorded in session.txt
D=$T/named/20261116-1026-standalone-1556113d
mkrec "$D"
sed -i 's/mp2_hello: stm32mp257f_dk, console usart2 at 115200 baud/mp2: board: run over: PSCI SYSTEM_RESET at 900 ms/' "$D/console.log"
printf 'mp2s-session: image: glmark2\nmp2s-session: step precheck: ok\nmp2s-session: PASS\n' >"$D/session.txt"
run named 0 "$D"
has named '`default glmark2 2`'
has named '> Result: met.'
run named-override 0 --image gl_test "$D"
has named-override '`default gl_test 2`'
hasnt named-override 'glmark2'
sed -i '/: image: /d' "$D/session.txt"
run unnamed 3 "$D"
hasnt unnamed '.'
run unnamed-option 0 --image gl_test "$D"
has unnamed-option '`default gl_test 2`'
# without the line, the console's banner names the image as before
D=$T/oldrec/20261116-1027-standalone-1556113d
mkrec "$D"
printf 'mp2s-session: step precheck: ok\nmp2s-session: PASS\n' >"$D/session.txt"
run oldrec 0 "$D"
has oldrec '`default mp2_hello 2`'
echo 'mp2s-session: image: zephyr.bin' >>"$D/session.txt"
run named-banner 0 "$D"
has named-banner '`default zephyr.bin 2`'

# usage
run usage-count 64 --count 0 "$R/$NAME"
run usage-none 64
run usage-two 64 "$R/$NAME" "$R/$NAME"
run usage-notdir 64 "$T/does-not-exist"
run usage-file 64 "$R/$NAME/console.log"

echo "$pass passed, $fail failed"
[ "$fail" = 0 ]
