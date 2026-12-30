#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-verdict-test.sh - t6-verdict.sh over the fixtures in testdata/ (*.uart:
# driver/.gitignore ignores *.log): each case's exit code, verdict line and
# per-line statuses. Host only.
#
#   bash driver/tools/kexec-zephyr/t6-verdict-test.sh
#
# The fixtures are the predicted records (driver/docs/nanopc-t6-mali.md:
# Z1's measured t6_hello and t6_gpu lines, Z2's "The expected uart2 record" with
# P = 0x10027000 and B = 0x10037000), not board output. The Z1 stop fixtures
# (t6_mmu-z1stop, t6_fw-z1fail, t6_submit-z3-stop, and the crash route's
# t6_fw-z1-takeover-mask and -hard) and the crash route's success record
# (t6_gpu-crash-pass) carry Z1's record as
# tools/probes/nanopc_t6/common/t6_z1.c prints it: the host cc builds that file
# with tools/probes/nanopc_t6/common/test/t6_z1_test.c, and its lines must be
# the fixture's.
# triangle-cold-pass is the Zephyr part of a board record: the triangle image
# after a normal kexec, its first show the cold chain at 1920x1080
# (2026-11-24, a development run; the tree name in its build line is the
# placeholder of the other fixtures). triangle-uboot-hold90-pass is the Zephyr
# part of a board record too: the U-Boot form of the image (1920x1080, a 90 s
# hold) started by U-Boot's go, from a clean build (2026-11-24, the same
# placeholder). triangle-adopt-pass is predicted from the
# code (examples/triangle, the board layer, the drivers crate), with the
# register values of a board record of the adopt after kexec --crash.
#
# The judge of a NanoPC-T6 record (t6-verdict.sh, what nanopc-t6.sh's record
# is read with), without a board: the predicted records in testdata/ pass,
# and each altered record (a line missing, a value off, a stop line) gets its
# exit code, verdict line and per-line counts. About 11 s. No input key: it
# runs every time.
# gate-row: row: tools   t6-verdict.sh: the predicted records pass, each altered record is named
# gate-row: run: driver/tools/kexec-zephyr/t6-verdict-test.sh
set -euo pipefail
export LC_ALL=C

HERE=$(cd "$(dirname "$0")" && pwd)
V=$HERE/t6-verdict.sh
D=$HERE/testdata
WORK=$(mktemp -d "${TMPDIR:-$HERE}/t6-verdict-test.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

fails=0 runs=0

# check <name> <want rc> <want verdict line> <want "ok missing differs"> <probe> <log> [env...]
check() {
	local name=$1 want_rc=$2 want_v=$3 want_n=$4 probe=$5 log=$6
	shift 6
	local out rc=0 got_v got_n
	out=$(env "$@" bash "$V" "$probe" "$log" 2>&1) || rc=$?
	got_v=$(printf '%s\n' "$out" | tail -n 1)
	got_n="$(printf '%s\n' "$out" | grep -c '^ok ' || true) $(printf '%s\n' "$out" | grep -c '^missing ' || true) $(printf '%s\n' "$out" | grep -c '^differs ' || true)"
	runs=$((runs + 1))
	if [ "$rc" = "$want_rc" ] && [ "$got_v" = "$want_v" ] && [ "$got_n" = "$want_n" ]; then
		echo "ok   $name: rc $rc, $got_v, ok/missing/differs $got_n"
	else
		echo "FAIL $name: rc $rc (want $want_rc), '$got_v' (want '$want_v'), ok/missing/differs $got_n (want $want_n)"
		printf '%s\n' "$out" | grep -v '^ok ' | sed 's/^/     /'
		fails=$((fails + 1))
	fi
}

# the line counts: boot 12 + reset 1 + each probe's own
MMU=29 HELLO=27 GPU=34

check t6_mmu-pass 0 'VERDICT t6_mmu PASS' "$MMU 0 0" t6_mmu "$D/t6_mmu-pass.uart"
check t6_mmu-missing 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$((MMU - 1)) 1 0" t6_mmu "$D/t6_mmu-missing.uart"
check t6_mmu-differs 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$((MMU - 1)) 0 1" t6_mmu "$D/t6_mmu-differs.uart"

# the board's pins lines (issue #11859): their words are recorded, an rc below
# 0 for the 5 V switch or for the HDMI0 pins fails the record
cat >"$WORK/pins.txt" <<'PINS'
t6: vbus5v0_usb rc 0, GPIO4_B0 level 1
t6: vbus5v0_usb words: 0xfd5f8088 0x00000000 -> 0x00000000 0xfd5fc144 0x0000d7fd -> 0x0000d7fc 0xfec50000 0x00000000 -> 0x00000100 0xfec50008 0x00000020 -> 0x00000120
t6: HDMI0 pins rc 0
t6: HDMI0 pins words: 0xfd5f8090 0x00000000 -> 0x00000055 0xfd5fc148 0x00001557 -> 0x00001550
PINS
sed "/^T6:C /r $WORK/pins.txt" "$D/t6_mmu-pass.uart" >"$WORK/pins.log"
check t6_mmu-pins 0 'VERDICT t6_mmu PASS' "$MMU 0 0" t6_mmu "$WORK/pins.log"
sed 's/^t6: vbus5v0_usb rc 0, GPIO4_B0 level 1$/t6: vbus5v0_usb rc -5, GPIO4_B0 level 0/; s/-> 0x00000100 /-> 0x00000000 (differs) /' "$WORK/pins.log" >"$WORK/pins-vbus.log"
check t6_mmu-pins-vbus 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$MMU 0 1" t6_mmu "$WORK/pins-vbus.log"
sed 's/^t6: HDMI0 pins rc 0$/t6: HDMI0 pins rc -5/; s/-> 0x00000055 /-> 0x00000000 (differs) /' "$WORK/pins.log" >"$WORK/pins-hdmi.log"
check t6_mmu-pins-hdmi 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$MMU 0 1" t6_mmu "$WORK/pins-hdmi.log"
# an older image's single line
OLD='t6: vbus5v0_usb rc 0, GPIO4_B0 level 1: 0xfd5f8088 0x00000000 -> 0x00000000; HDMI0 pins rc -5: 0xfd5f8090 0x00000000 -> 0x00000000 (differs)'
sed "/^T6:C /a $OLD" "$D/t6_mmu-pass.uart" >"$WORK/pins-old.log"
check t6_mmu-pins-old 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$MMU 0 1" t6_mmu "$WORK/pins-old.log"

# the UART's CR LF, and NULs around the jump
sed 's/$/\r/' "$D/t6_mmu-pass.uart" | sed '1s/^/\x00\x00/' >"$WORK/crlf.log"
check t6_mmu-crlf 0 'VERDICT t6_mmu PASS' "$MMU 0 0" t6_mmu "$WORK/crlf.log"

# the PAs from nm (with and without 0x): equal passes, another differs on
# the pool line and every line derived from P
check t6_mmu-nm 0 'VERDICT t6_mmu PASS' "$MMU 0 0" t6_mmu "$D/t6_mmu-pass.uart" \
	T6_POOL_PA=0000000010027000 T6_BACKING_PA=0x10037000
check t6_mmu-nm-other 1 "VERDICT t6_mmu FAIL (6 of $MMU)" "$((MMU - 6)) 0 6" t6_mmu "$D/t6_mmu-pass.uart" \
	T6_POOL_PA=0x10017000 T6_BACKING_PA=0x10037000

# the identity map: a pool %p that is not its PA differs on that line only
sed 's/^t6_mmu: pool 0x10027000 /t6_mmu: pool 0xffff000010027000 /' "$D/t6_mmu-pass.uart" >"$WORK/va.log"
check t6_mmu-pool-va 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$((MMU - 1)) 0 1" t6_mmu "$WORK/va.log"

# FAULTADDRESS as found is predicted 0, not recorded
sed '/AS0 as found/s/FAULTADDRESS 0x0000000000000000/FAULTADDRESS 0x0000000004001000/' "$D/t6_mmu-pass.uart" >"$WORK/fa.log"
check t6_mmu-faultaddress 1 "VERDICT t6_mmu FAIL (1 of $MMU)" "$((MMU - 1)) 0 1" t6_mmu "$WORK/fa.log"

# a FAIL line from the probe is a differing PASS line, the lines it skips
# missing
sed -e '/the flush after the map/d' \
	-e 's/^t6_mmu: PASS: .*/t6_mmu: FAIL: stop 9 (the flush after the map stopped), refusal 3, detail 0x0000000000000304/' \
	"$D/t6_mmu-pass.uart" >"$WORK/fail.log"
check t6_mmu-probe-fail 1 "VERDICT t6_mmu FAIL (2 of $MMU)" "$((MMU - 2)) 1 1" t6_mmu "$WORK/fail.log"

# an empty record (the first Z1 jump's 0-byte uart.log)
: >"$WORK/empty.log"
check t6_mmu-empty 1 "VERDICT t6_mmu FAIL ($MMU of $MMU)" "0 $MMU 0" t6_mmu "$WORK/empty.log"

# Z1 stopped in t6_mmu (stop 5, the record of 2026-11-11 13:13): the Z1 line
# differs, Z1's record follows it (8 lines judged, ok), Z2's 12 lines are
# missing and the FAIL line stands for PASS
Z1=8
check t6_mmu-z1stop 1 "VERDICT t6_mmu FAIL (14 of $((MMU + Z1)))" "$((MMU + Z1 - 14)) 12 2" t6_mmu "$D/t6_mmu-z1stop.uart"

# another probe's record
check t6_gpu-over-mmu 1 "VERDICT t6_gpu FAIL ($((GPU - 12)) of $GPU)" "12 $((GPU - 12)) 0" t6_gpu "$D/t6_mmu-pass.uart"

check t6_hello-pass 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$D/t6_hello-pass.uart"
# an active priority left by Linux is recorded, not judged: the reset cleared
# it (issue #6366)
sed 's/ICC_AP1R0_EL1 0x00000000 ICC_BPR1_EL1 0x0 /ICC_AP1R0_EL1 0x00100000 ICC_BPR1_EL1 0x7 /' "$D/t6_hello-pass.uart" >"$WORK/ap1r.log"
check t6_hello-ap1r-active 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$WORK/ap1r.log"
# an image without the clear, or one that found SRE clear: that line missing
sed 's/^t6: GICv3 CPU interface: ICC_AP1R0_EL1 .*/t6: GICv3 CPU interface: ICC_SRE_EL1 0x0, SRE clear: not touched/' "$D/t6_hello-pass.uart" >"$WORK/sre.log"
check t6_hello-no-ap1r 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 1 0" t6_hello "$WORK/sre.log"

# T6_ROUTE=uboot (U-Boot's go, t6_hello-uboot-pass: the predicted record,
# not board output): the T6:G line in place of the GIC EOImode line, so the
# count is the same. Each route's record judged as the other's names its
# lines: the go record as kexec misses the EOImode line and has a T6:G; the
# kexec record as uboot misses T6:G.
check t6_hello-uboot-pass 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$D/t6_hello-uboot-pass.uart" T6_ROUTE=uboot
check t6_hello-uboot-as-kexec 1 "VERDICT t6_hello FAIL (2 of $HELLO)" "$((HELLO - 1)) 1 1" t6_hello "$D/t6_hello-uboot-pass.uart"
check t6_hello-kexec-as-uboot 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 1 0" t6_hello "$D/t6_hello-pass.uart" T6_ROUTE=uboot
# a T6:G line that names another range differs
sed 's/0x10000000-0x20000000 cleaned/0x10000000-0x10800000 cleaned/' "$D/t6_hello-uboot-pass.uart" >"$WORK/range.log"
check t6_hello-uboot-range 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/range.log" T6_ROUTE=uboot
# the MMU or a cache left on must never pass: T6:A's SCTLR_EL2 with M, C, I
# set (T6:A differs, and T6:G's read-back no longer equals it); T6:G's
# read-back with them set; a T6:G whose read-back is not T6:A's value
sed '/^T6:A EL2/s/SCTLR_EL2 0x0000000030c50830/SCTLR_EL2 0x0000000030c51835/' "$D/t6_hello-uboot-pass.uart" >"$WORK/a-on.log"
check t6_hello-uboot-t6a-mmu-on 1 "VERDICT t6_hello FAIL (2 of $HELLO)" "$((HELLO - 2)) 0 2" t6_hello "$WORK/a-on.log" T6_ROUTE=uboot
sed '/^T6:G/s/0x0000000030c51835 -> 0x0000000030c50830/0x0000000030c51835 -> 0x0000000030c51835/' "$D/t6_hello-uboot-pass.uart" >"$WORK/g-on.log"
check t6_hello-uboot-t6g-left-on 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/g-on.log" T6_ROUTE=uboot
sed '/^T6:A EL2/a T6:G go: SCTLR_EL2 0x0000000030c51835 -> 0x0000000030c50830 (MMU, D-cache, I-cache off); 0x10000000-0x20000000 cleaned and invalidated to PoC, TLB and I-cache invalidated' \
	"$D/t6_hello-pass.uart" >"$WORK/g-other.log"
check t6_hello-uboot-t6g-not-t6a 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/g-other.log" T6_ROUTE=uboot
# the same record on the kexec route: a T6:G line there differs
check t6_hello-kexec-with-t6g 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$HELLO 0 1" t6_hello "$WORK/g-other.log"
# T6:A's SCTLR_EL2 with the MMU on fails the kexec route too
sed '/^T6:A EL2/s/SCTLR_EL2 0x0000000030400800/SCTLR_EL2 0x0000000030400801/' "$D/t6_hello-pass.uart" >"$WORK/k-on.log"
check t6_hello-kexec-t6a-mmu-on 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/k-on.log"

# the GIC active state line (issue #10530). The fixtures' GICD_TYPER 0xf
# and GICR_TYPER 0 are of the right form, not a prediction: the verdict
# reads them as tokens, and checks the words written against them (1 +
# ITLinesNumber 15 = 16). INTIDs Linux left Active are recorded, not
# judged: the clear deactivated them
GA='t6: GIC active state: '
sed "s/^${GA}\(.*\) as found, 0 INTID(s) active (none)/${GA}\1 as found, 2 INTID(s) active (INTIDs 27 451)/; s/GICR_ISACTIVER0 0x00000000/GICR_ISACTIVER0 0x08000000/" \
	"$D/t6_hello-pass.uart" >"$WORK/active.log"
check t6_hello-gic-active-found 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$WORK/active.log"
# an image without the clear: the line missing
grep -v "^$GA" "$D/t6_hello-pass.uart" >"$WORK/noactive.log"
check t6_hello-gic-active-missing 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 1 0" t6_hello "$WORK/noactive.log"
# an INTID still Active after the clear
sed "/^$GA/s/, 0 still active\$/, 1 still active/" "$D/t6_hello-pass.uart" >"$WORK/still.log"
check t6_hello-gic-active-still 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/still.log"
# no redistributor for CPU 0: the other form of the line
sed "s/^${GA}GICD_TYPER 0x0000000f .* as found, /${GA}GICD_TYPER 0x0000000f, no redistributor with affinity 0x00000000 in 4 frame(s): SGIs and PPIs not scanned, /; /^$GA/s/, 16 word(s)/, 15 word(s)/" \
	"$D/t6_hello-pass.uart" >"$WORK/nordist.log"
check t6_hello-gic-no-redistributor 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/nordist.log"
# the line twice: once per boot
sed "/^$GA/p" "$D/t6_hello-pass.uart" >"$WORK/twice.log"
check t6_hello-gic-active-twice 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/twice.log"
# one word fewer or more than GICD_TYPER's ITLinesNumber 15 announces
sed "/^$GA/s/, 16 word(s)/, 15 word(s)/" "$D/t6_hello-pass.uart" >"$WORK/words15.log"
check t6_hello-gic-words-fewer 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/words15.log"
sed "/^$GA/s/, 16 word(s)/, 17 word(s)/" "$D/t6_hello-pass.uart" >"$WORK/words17.log"
check t6_hello-gic-words-more 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/words17.log"
# the extended ranges count too: GICD_TYPER ESPI with ESPI_range 1 (2
# words) and GICR_TYPER PPInum 2 (2 words): 1 + 2 + 15 + 2 = 20
sed "/^$GA/s/GICD_TYPER 0x0000000f GICR_TYPER 0x0000000000000000 /GICD_TYPER 0x0800010f GICR_TYPER 0x0000000010000000 /" \
	"$D/t6_hello-pass.uart" >"$WORK/ext16.log"
sed "/^$GA/s/, 16 word(s)/, 20 word(s)/" "$WORK/ext16.log" >"$WORK/ext20.log"
check t6_hello-gic-words-extended 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$WORK/ext20.log"
check t6_hello-gic-words-extended-missed 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/ext16.log"
check t6_gpu-pass 0 'VERDICT t6_gpu PASS' "$GPU 0 0" t6_gpu "$D/t6_gpu-pass.uart"
# the U-Boot route (T6_ROUTE=uboot): DCDC1 may be off at U-Boot's hand-over
# (nothing enabled it): the image reports it off and sends the enable frame
# (supply-off), or finds it on and sends none (supply-on). The clock-set line
# (kept 1 = keep, 0 = move) is judged too. The kexec route stays strict.
UG=$((GPU + 2))
check t6_gpu-uboot-supply-on 0 'VERDICT t6_gpu PASS' "$UG 0 0" t6_gpu "$D/t6_gpu-uboot-supply-on-pass.uart" T6_ROUTE=uboot
check t6_gpu-uboot-supply-off 0 'VERDICT t6_gpu PASS' "$UG 0 0" t6_gpu "$D/t6_gpu-uboot-supply-off-pass.uart" T6_ROUTE=uboot
# the off record on the kexec route: the supply line differs
runs=$((runs + 1))
out=$(bash "$V" t6_gpu "$D/t6_gpu-uboot-supply-off-pass.uart" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && grep -q '^differs .*vdd_gpu_s0 off' <<<"$out"; then
	echo "ok   t6_gpu-uboot-supply-off-as-kexec: FAIL on the supply line"
else
	echo "FAIL t6_gpu-uboot-supply-off-as-kexec: rc $rc"
	fails=$((fails + 1))
fi
# a supply line that says neither on nor off, and an enable line that does not
# match the supply (off but "not sent", on but "frame sent")
sed 's/vdd_gpu_s0 off, /vdd_gpu_s0 flaky, /' "$D/t6_gpu-uboot-supply-off-pass.uart" >"$WORK/us-wrong.log"
runs=$((runs + 1))
out=$(T6_ROUTE=uboot bash "$V" t6_gpu "$WORK/us-wrong.log" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && [[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT t6_gpu FAIL ('* ]]; then
	echo "ok   t6_gpu-uboot-supply-wrong: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
else
	echo "FAIL t6_gpu-uboot-supply-wrong: rc $rc"
	fails=$((fails + 1))
fi
sed 's/enable: frame sent;/enable: not sent;/' "$D/t6_gpu-uboot-supply-off-pass.uart" >"$WORK/us-off-nosend.log"
check t6_gpu-uboot-supply-off-not-sent 1 "VERDICT t6_gpu FAIL (1 of $UG)" "$((UG - 1)) 1 0" t6_gpu "$WORK/us-off-nosend.log" T6_ROUTE=uboot
sed 's/enable: not sent;/enable: frame sent;/' "$D/t6_gpu-uboot-supply-on-pass.uart" >"$WORK/us-on-sent.log"
check t6_gpu-uboot-supply-on-sent 1 "VERDICT t6_gpu FAIL (1 of $UG)" "$((UG - 1)) 1 0" t6_gpu "$WORK/us-on-sent.log" T6_ROUTE=uboot
# refuse: gpu_clock_set refused (stop 9), the run ends on its stop line
sed -e '/^t6_gpu: vdd_gpu_s0 enable: /,$d' "$D/t6_gpu-uboot-supply-on-pass.uart" >"$WORK/us-refuse.log"
echo 't6_gpu: FAIL: stop 9 (the GPU clock has no rate), refusal 0, detail 0x0000000059682f00' >>"$WORK/us-refuse.log"
runs=$((runs + 1))
out=$(T6_ROUTE=uboot bash "$V" t6_gpu "$WORK/us-refuse.log" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && [[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT t6_gpu FAIL ('* ]]; then
	echo "ok   t6_gpu-uboot-clock-refuse: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
else
	echo "FAIL t6_gpu-uboot-clock-refuse: rc $rc"
	fails=$((fails + 1))
fi
# the crash kexec: PD_GPU handed over on, Z1 takes the GPU over (four lines)
TAKE=4
check t6_gpu-crash-pass 0 'VERDICT t6_gpu PASS' "$((GPU + TAKE)) 0 0" t6_gpu "$D/t6_gpu-crash-pass.uart"
# an image without the take-over on the crash route: its four lines missing
sed '/^t6_gpu: take-over: /d' "$D/t6_gpu-crash-pass.uart" >"$WORK/notake.log"
check t6_gpu-crash-no-take-over 1 "VERDICT t6_gpu FAIL ($TAKE of $((GPU + TAKE)))" "$GPU $TAKE 0" t6_gpu "$WORK/notake.log"
# the route is chosen by REPAIR_STATUS bit 1 on the hand-over line, as
# gpu_up chooses it: an off-route record whose PD_GPU read powered lacks the
# four take-over lines
sed 's/^\(t6_gpu: PD_GPU at hand-over: .* REPAIR_STATUS 0xfad4000\)1: off or idle$/\13: off or idle/' "$D/t6_gpu-pass.uart" >"$WORK/on.log"
check t6_gpu-on-without-take-over 1 "VERDICT t6_gpu FAIL ($TAKE of $((GPU + TAKE)))" "$GPU $TAKE 0" t6_gpu "$WORK/on.log"

# not_pass <name> <log> <ERE>: t6_gpu's verdict on <log> is FAIL (exit 1),
# and a line not ok names the line that <ERE> matches
not_pass() {
	local name=$1 log=$2 re=$3 out rc=0
	out=$(bash "$V" t6_gpu "$log" 2>&1) || rc=$?
	runs=$((runs + 1))
	if [ "$rc" = 1 ] && [[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT t6_gpu FAIL ('* ]] &&
		grep -Eq "$re" <<<"$(grep -v '^ok ' <<<"$out")"; then
		echo "ok   $name: rc 1, not ok: $re"
	else
		echo "FAIL $name: rc $rc (want 1), no line not ok matching $re"
		printf '%s\n' "$out" | grep -v '^ok ' | sed 's/^/     /'
		fails=$((fails + 1))
	fi
}

# a take-over that did not go cleanly is no PASS: each altered crash record
# differs on the line that shows it
X="$D/t6_gpu-crash-pass.uart"
sed 's/MCU halt: MCU_STATUS 0 after 3 polls of 1 us: DISABLED$/MCU halt: MCU_STATUS 1 after 100001 polls of 1 us: not DISABLED in 100 ms, reset anyway/' "$X" >"$WORK/halt-timeout.log"
not_pass t6_gpu-take-over-halt-timed-out "$WORK/halt-timeout.log" '^differs .*seen "t6_gpu: take-over: MCU halt: MCU_STATUS 1 '
sed 's/MCU halt: MCU_STATUS 0 after/MCU halt: MCU_STATUS 3 after/' "$X" >"$WORK/halt-fatal.log"
not_pass t6_gpu-take-over-halt-fatal "$WORK/halt-fatal.log" '^differs .*seen "t6_gpu: take-over: MCU halt: MCU_STATUS 3 '
sed 's/^t6_gpu: take-over: soft reset:/t6_gpu: take-over: hard reset:/' "$X" >"$WORK/hard.log"
not_pass t6_gpu-take-over-hard-reset "$WORK/hard.log" '^differs .*seen "t6_gpu: take-over: hard reset:'
sed 's/then masks 0x00000000 0x00000000 0x00000000 MCU_STATUS 0$/then masks 0x00020103 0xffffffff 0x0000ffff MCU_STATUS 1/' "$X" >"$WORK/after.log"
not_pass t6_gpu-take-over-not-quiet-after-reset "$WORK/after.log" '^differs .*seen "t6_gpu: take-over: soft reset: .*MCU_STATUS 1"'
sed 's/MCU_STATUS 0$/MCU_STATUS 1/' "$X" >"$WORK/after-mcu.log"
not_pass t6_gpu-take-over-mcu-enabled-after-reset "$WORK/after-mcu.log" '^differs .*seen "t6_gpu: take-over: soft reset: .*MCU_STATUS 1"'
# the masks as found are not panthor's (the JOB mask reads the QoS PRIORITY
# word): a wrong map
sed 's/JOB_INT_MASK 0xffffffff MMU_INT_MASK 0x0000ffff/JOB_INT_MASK 0x80000000 MMU_INT_MASK 0x00000001/' "$X" >"$WORK/aliased.log"
not_pass t6_gpu-take-over-found-not-panthors "$WORK/aliased.log" '^differs .*seen "t6_gpu: take-over: found '
# a take-over line on the off route
sed '/^t6_gpu: PD_GPU after: /a t6_gpu: take-over: found GPU_INT_MASK 0x00000000 JOB_INT_MASK 0x00000000 MMU_INT_MASK 0x00000000, RAWSTAT 0x00000000 0x00000000 0x00000000, MCU_STATUS 0' \
	"$D/t6_gpu-pass.uart" >"$WORK/off-take.log"
not_pass t6_gpu-off-route-take-over-line "$WORK/off-take.log" '^differs  expected no line matching "\^t6_gpu: take-over: "'
# PD_GPU powered with its idle request set: t6_z1.c prints "off or idle",
# gpu_up takes it over, and the verdict judges the take-over lines (all ok)
sed 's/^\(t6_gpu: PD_GPU at hand-over: .* BUS_IDLE_REQ 0x000083c\)e\(.*\): on$/\1f\2: off or idle/' "$X" >"$WORK/idle.log"
out=$(bash "$V" t6_gpu "$WORK/idle.log" 2>&1) && rc=0 || rc=$?
runs=$((runs + 1))
n=$(printf '%s\n' "$out" | grep -c '^ok .*seen "t6_gpu: take-over: ' || true)
if [ "$rc" = 0 ] && [ "$n" = "$TAKE" ] && grep -q 'BUS_IDLE_REQ 0x000083cf .*: off or idle$' "$WORK/idle.log"; then
	echo "ok   t6_gpu-powered-idle: PASS, its $n take-over lines judged"
else
	echo "FAIL t6_gpu-powered-idle: rc $rc, $n take-over lines ok (want $TAKE)"
	printf '%s\n' "$out" | grep -v '^ok ' | sed 's/^/     /'
	fails=$((fails + 1))
fi

# t6_fw: boot 12 + build, WDT0, image, 7 sections, pool, Z3's rc line and 7
# record lines, PASS, reset = 33
FW=33
check t6_fw-pass 0 'VERDICT t6_fw PASS' "$FW 0 0" t6_fw "$D/t6_fw-pass.uart"
check t6_fw-missing 1 "VERDICT t6_fw FAIL (1 of $FW)" "$((FW - 1)) 1 0" t6_fw "$D/t6_fw-missing.uart"
# Z1 refused (step 3; NPLL did not lock, stop 4): the rc line differs, so does
# the stop line, the FAIL line stands for PASS (differs, it names the step)
# and the Z3 record never came; Z1's record follows the stop line (8 ok)
check t6_fw-z1fail 1 "VERDICT t6_fw FAIL (10 of $((FW + Z1)))" "$((FW + Z1 - 9)) 7 3" t6_fw "$D/t6_fw-z1fail.uart"
# the crash route's take-over refused (stop 14): judged as any Z1 stop; the
# record's take-over lines show only the words read (a mask stuck: the found
# line; neither reset: found, cleared, the MCU halt that timed out)
for m in mask hard; do
	check "t6_fw-z1-takeover-$m" 1 "VERDICT t6_fw FAIL (10 of $((FW + Z1)))" "$((FW + Z1 - 9)) 7 3" t6_fw "$D/t6_fw-z1-takeover-$m.uart"
done
# the same stop from an image that does not print Z1's record: its 8 lines
# are named missing
sed '/^t6_fw: Z3: stop /,/^t6_fw: Z1 stopped: /{/^t6_fw: Z3: stop /!d}' "$D/t6_fw-z1fail.uart" >"$WORK/z1bare.log"
check t6_fw-z1-no-record 1 "VERDICT t6_fw FAIL (18 of $((FW + Z1)))" "$((FW - 9)) 15 3" t6_fw "$WORK/z1bare.log"
# stops at boot with no GLB version (step 5, VersionZero): the rc line, the
# version, the interface and the configuration lines differ or are missing
check t6_fw-boot-stop 1 "VERDICT t6_fw FAIL (7 of $FW)" "$((FW - 6)) 2 5" t6_fw "$D/t6_fw-boot-stop.uart"
# the PING not acked (step 5, PingTimeout): the rc line, the last record line
# (acked 0xe, NOT acked) and the FAIL line differ, with the stop line
check t6_fw-ping-lost 1 "VERDICT t6_fw FAIL (4 of $FW)" "$((FW - 3)) 0 4" t6_fw "$D/t6_fw-ping-lost.uart"
# JOB_INT_RAWSTAT without bit 31 differs (hook)
sed 's/JOB_INT_RAWSTAT 0x80000000/JOB_INT_RAWSTAT 0x00000000/' "$D/t6_fw-pass.uart" >"$WORK/job.log"
check t6_fw-job-bit 1 "VERDICT t6_fw FAIL (1 of $FW)" "$((FW - 1)) 0 1" t6_fw "$WORK/job.log"
# GLB version 1.4.0 differs on that line only
sed 's/GLB version 1.5.0 (0x01050000)/GLB version 1.4.0 (0x01040000)/' "$D/t6_fw-pass.uart" >"$WORK/ver.log"
check t6_fw-version 1 "VERDICT t6_fw FAIL (1 of $FW)" "$((FW - 1)) 0 1" t6_fw "$WORK/ver.log"

# t6_submit: t6_fw's 33 lines (the Z3 record) + 11 Z4 lines = 44. The Z4 lines
# are the model's records (board::nanopc_t6_submit's
# the_fixtures_z4_lines_are_the_model_s_records); a stopped run prints its
# record too and is judged by its status fields.
SUB=44
check t6_submit-pass 0 'VERDICT t6_submit PASS' "$SUB 0 0" t6_submit "$D/t6_submit-pass.uart"
# wait timeout (step 14, refusal 19): Z4a, Z4e (extract and seqno 0), Z4j and
# Z4k (the drain did not run: extract 0, ack 0) and the FAIL line differ
check t6_submit-wait-timeout 1 "VERDICT t6_submit FAIL (5 of $SUB)" "$((SUB - 5)) 0 5" t6_submit "$D/t6_submit-wait-timeout.uart"
# Z3 stopped (Z1 refused, stop 5): the rc line, Z4a..Z4e, Z4j and Z4k (zeros),
# the FAIL line and the stop line differ, the 7 record lines are missing;
# Z1's record follows the stop line (8 ok)
check t6_submit-z3-stop 1 "VERDICT t6_submit FAIL (17 of $((SUB + Z1)))" "$((28 + Z1)) 7 10" t6_submit "$D/t6_submit-z3-stop.uart"
# cut after Z4f: Z4g .. Z4k, PASS and the reset line missing
check t6_submit-missing 1 "VERDICT t6_submit FAIL (7 of $SUB)" "$((SUB - 7)) 7 0" t6_submit "$D/t6_submit-missing.uart"
# the watchdog reset the probe during the Z4 wait: the capture ends after the
# last Z3 line with a fresh boot banner. Z4a..Z4k, PASS and the reset line are
# missing, and the first missing line names Z4a
check t6_submit-z4-reset 1 "VERDICT t6_submit FAIL (13 of $SUB)" "$((SUB - 13)) 13 0" t6_submit "$D/t6_submit-z4-reset.uart"
if [ "$(bash "$V" t6_submit "$D/t6_submit-z4-reset.uart" 2>&1 | grep -m1 '^missing ' | grep -c 't6_submit: Z4a:')" = 1 ]; then
	echo "ok   t6_submit-z4-reset: the first missing line is Z4a"
else
	echo "FAIL t6_submit-z4-reset: the first missing line is not Z4a"
	fails=$((fails + 1))
fi
runs=$((runs + 1))
# the target's counts must add up to the pixels read
sed 's/other 0 of 4096 pixels/other 0 of 4095 pixels/' "$D/t6_submit-pass.uart" >"$WORK/pix.log"
check t6_submit-pixels 1 "VERDICT t6_submit FAIL (1 of $SUB)" "$((SUB - 1)) 0 1" t6_submit "$WORK/pix.log"
# a Z3 stop line is a differing line for t6_submit as for t6_fw
sed '/Z3: rc 0/a t6_submit: Z3: stop 5 refusal 5 detail 0x0000000000000000 acked 0x00000000' "$D/t6_submit-pass.uart" >"$WORK/stop.log"
check t6_submit-stop-line 1 "VERDICT t6_submit FAIL (1 of $SUB)" "$SUB 0 1" t6_submit "$WORK/stop.log"

# T6_ROUTE=uboot for t6_fw and t6_submit, with the GPU supply (RK806 DCDC1,
# vdd_gpu_s0) on or off at U-Boot's hand-over. A passing run prints none of
# gpu_up's hand-over lines (these probes' on_handover only feeds the
# watchdog; t6_z1_print_record runs on a Z1 stop only), so the two supply
# states read alike on a pass; a stopped run prints Z1's record, whose
# supply lines say which state it found. The fixtures are built here from
# the kexec fixtures: U-Boot's header (t6_hello-uboot-pass) for the kexec
# one, and for a stop the supply and clock lines of the state.
mk_uboot() { # <kexec fixture> <out>: the U-Boot header, then the body after the kexec header
	sed '/^board: watchdog armed/q' "$D/t6_hello-uboot-pass.uart" >"$2"
	echo '*** Booting Zephyr OS build v4.2.0 ***' >>"$2"
	sed '1,/^board: watchdog armed/d' "$1" >>"$2"
}
# <probe> <on|off> <in> <out>: Z1's supply lines as gpu_up leaves them from U-Boot
mk_supply() {
	local p=$1 st=$2
	if [ "$st" = off ]; then
		sed -e "s/^$p: RK806 at hand-over: POWER_EN0 0x0f POWER_SLP_EN0 0xe0 BUCK1_CONFIG 0xa4 BUCK1_ON_VSEL 0x30: vdd_gpu_s0 on, 800000 uV/$p: RK806 at hand-over: POWER_EN0 0x0e POWER_SLP_EN0 0xe0 BUCK1_CONFIG 0xa4 BUCK1_ON_VSEL 0x1c: vdd_gpu_s0 off, 675000 uV/" \
			-e "s/^$p: clock set: kept 1,.*/$p: clock set: kept 0, CPLL 1500000000 Hz, wrote CLKSEL_CON(158) 0x00001f24 (159) 0x00000000, now 0x00001f24 0x00000000: clk_gpu_src 300000000 Hz/" \
			-e "s/^$p: vdd_gpu_s0 enable: not sent;.*/$p: vdd_gpu_s0 enable: frame sent; POWER_EN0 0x0f BUCK1_ON_VSEL 0x1c after, waited 412 us/" "$3" >"$4"
	else
		cp "$3" "$4"
	fi
}
for pr in t6_fw:$FW:t6_fw-z1fail:10 t6_submit:$SUB:t6_submit-z3-stop:17; do
	IFS=: read -r p n stop nd <<<"$pr"
	mk_uboot "$D/$p-pass.uart" "$WORK/$p-uboot-pass.log"
	# a pass reads alike with the supply on and off
	for st in on off; do
		check "$p-uboot-supply-$st-pass" 0 "VERDICT $p PASS" "$n 0 0" "$p" "$WORK/$p-uboot-pass.log" T6_ROUTE=uboot
	done
	# the same record judged as the kexec route's is not the U-Boot's
	runs=$((runs + 1))
	out=$(bash "$V" "$p" "$WORK/$p-uboot-pass.log" 2>&1) && rc=0 || rc=$?
	if [ "$rc" = 1 ]; then
		echo "ok   $p-uboot-as-kexec: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
	else
		echo "FAIL $p-uboot-as-kexec: rc $rc"
		fails=$((fails + 1))
	fi
	# a Z1 stop: judged as a stop with the supply on or off, never a PASS.
	# Same counts as the kexec route's stop fixture (the same lines differ)
	mk_uboot "$D/$stop.uart" "$WORK/$p-uboot-stop-base.log"
	for st in on off; do
		mk_supply "$p" $st "$WORK/$p-uboot-stop-base.log" "$WORK/$p-uboot-stop-$st.log"
		if [ "$p" = t6_fw ]; then
			want="$((FW + Z1 - 9)) 7 3"
		else
			want="$((28 + Z1)) 7 10"
		fi
		check "$p-uboot-supply-$st-z1-stop" 1 "VERDICT $p FAIL ($nd of $((n + Z1)))" "$want" "$p" "$WORK/$p-uboot-stop-$st.log" T6_ROUTE=uboot
	done
	# a PASS line over a stop record does not turn it into a pass
	for st in on off; do
		sed "/^$p: FAIL: /s/FAIL: .*/PASS/" "$WORK/$p-uboot-stop-$st.log" >"$WORK/$p-uboot-fakepass-$st.log"
		runs=$((runs + 1))
		out=$(T6_ROUTE=uboot bash "$V" "$p" "$WORK/$p-uboot-fakepass-$st.log" 2>&1) && rc=0 || rc=$?
		if [ "$rc" = 1 ]; then
			echo "ok   $p-uboot-supply-$st-stop-fake-pass: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
		else
			echo "FAIL $p-uboot-supply-$st-stop-fake-pass: rc $rc"
			fails=$((fails + 1))
		fi
	done
done

# An image that comes back by WDT0 instead of PSCI SYSTEM_RESET prints no
# reset line; the next boot's U-Boot banner follows its last line (synthetic,
# built from t6_submit-uboot-pass's shape). A completed summary then a banner
# is a PASS; a hung image (no PASS line) is a FAIL naming what is missing,
# from where it stopped (Z4a on; Z4d on), never a pass.
check t6_submit-uboot-wdt0-pass 0 'VERDICT t6_submit PASS' "$SUB 0 0" t6_submit "$D/t6_submit-uboot-wdt0-pass.uart" T6_ROUTE=uboot
# the same record with the feeder's first-feed line and a nonzero GICR_ISACTIVER0
# (synthetic) judges as before: both are informational lines
check t6_submit-uboot-wdt0-pass-newlines 0 'VERDICT t6_submit PASS' "$SUB 0 0" t6_submit "$D/t6_submit-uboot-wdt0-pass-newlines.uart" T6_ROUTE=uboot
check t6_submit-uboot-wdt0-hung 1 "VERDICT t6_submit FAIL (13 of $SUB)" "$((SUB - 13)) 13 0" t6_submit "$D/t6_submit-uboot-wdt0-hung.uart" T6_ROUTE=uboot
check t6_submit-uboot-wdt0-hung-z4 1 "VERDICT t6_submit FAIL (10 of $SUB)" "$((SUB - 10)) 10 0" t6_submit "$D/t6_submit-uboot-wdt0-hung-z4.uart" T6_ROUTE=uboot
# the same pass record on the kexec route has no WDT0 allowance
runs=$((runs + 1))
if bash "$V" t6_submit "$D/t6_submit-uboot-wdt0-pass.uart" >/dev/null 2>&1; then
	echo "FAIL t6_submit-uboot-wdt0-as-kexec: passed"
	fails=$((fails + 1))
else
	echo "ok   t6_submit-uboot-wdt0-as-kexec: FAIL"
fi

# T6:A's CNTFRQ_EL0 field: banner_a_el2 prints it, and every fixture's T6:A
# line carries it, so the PASS cases above already judge the form with the
# field. The record of an image built before the banner gained it prints the
# line without it: the verdict takes no value from the field, so the stripped
# copies pass on both routes (the WDT0 one through T6:G and the reset
# synthesis), and a value that is not a decimal differs on the line.
strip_cntfrq() { sed '/^T6:A EL2 /s/ CNTFRQ_EL0 [0-9]*$//' "$1" >"$2"; }
strip_cntfrq "$D/t6_hello-pass.uart" "$WORK/t6a-nc-k.log"
check t6_hello-t6a-no-cntfrq 0 'VERDICT t6_hello PASS' "$HELLO 0 0" t6_hello "$WORK/t6a-nc-k.log"
strip_cntfrq "$D/t6_submit-uboot-wdt0-pass.uart" "$WORK/t6a-nc-u.log"
check t6_submit-uboot-wdt0-t6a-no-cntfrq 0 'VERDICT t6_submit PASS' "$SUB 0 0" t6_submit "$WORK/t6a-nc-u.log" T6_ROUTE=uboot
sed 's/CNTFRQ_EL0 24000000/CNTFRQ_EL0 x/' "$D/t6_hello-pass.uart" >"$WORK/t6a-cbad.log"
check t6_hello-t6a-cntfrq-not-decimal 1 "VERDICT t6_hello FAIL (1 of $HELLO)" "$((HELLO - 1)) 0 1" t6_hello "$WORK/t6a-cbad.log"
# the fixtures themselves: every T6:A line of every fixture carries the field
runs=$((runs + 1))
loose=''
for f in "$D"/*.uart; do
	a=$(grep -c '^T6:A EL2 ' "$f" || true)
	c=$(grep -c '^T6:A EL2 .* CNTFRQ_EL0 [0-9]*$' "$f" || true)
	if [ "$a" != "$c" ]; then loose="$loose ${f##*/}"; fi
done
if [ -z "$loose" ]; then
	echo "ok   t6-fixture-banner: every fixture's T6:A line carries CNTFRQ_EL0"
else
	echo "FAIL t6-fixture-banner: T6:A without CNTFRQ_EL0 in$loose"
	fails=$((fails + 1))
fi

# t6_display (step D2): the line count is the table's, read from the pass
# run (every line ok), not kept by hand here
DISP=$(bash "$V" t6_display "$D/t6_display-pass.uart" | grep -c '^ok ' || true)
check t6_display-pass 0 'VERDICT t6_display PASS' "$DISP 0 0" t6_display "$D/t6_display-pass.uart"
# the hooks: a pixel clock off by 7.7 %, a PHY PLL not locked, a controller
# clock monitor not locked each differ on that line only
sed 's/pixel clock 65002 kHz/pixel clock 60000 kHz/' "$D/t6_display-pass.uart" >"$WORK/pclk.log"
check t6_display-pclk 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/pclk.log"
sed 's/PHY0 GRF STATUS 0x0000000e/PHY0 GRF STATUS 0x00000006/' "$D/t6_display-pass.uart" >"$WORK/phy.log"
check t6_display-phy 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/phy.log"
sed 's/CMU_STATUS 0x00000255/CMU_STATUS 0x00000254/' "$D/t6_display-pass.uart" >"$WORK/cmu.log"
check t6_display-cmu 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/cmu.log"
# Esmart0 reading another address after the hold differs
sed '/^t6_display: VOP OVL_PORT_SEL/s/YRGB_MST 0x10012000/YRGB_MST 0x0ad17000/' "$D/t6_display-pass.uart" >"$WORK/mst.log"
check t6_display-mst 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/mst.log"
# the overlay selects written must read back: a port select that moved
# during the hold differs on the status line, a layer select on the shown
# line differs there
sed '/^t6_display: VOP OVL_PORT_SEL/s/OVL_PORT_SEL 0xa0547880/OVL_PORT_SEL 0xa0547873/' "$D/t6_display-pass.uart" >"$WORK/ops.log"
check t6_display-port-sel 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/ops.log"
sed '/^t6_display: shown:/s/OVL_LAYER_SEL 0x76513042/OVL_LAYER_SEL 0x76513240/' "$D/t6_display-pass.uart" >"$WORK/ols.log"
check t6_display-layer-sel 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/ols.log"
# an underflow in the frame check differs
sed 's/frame start 1, underflow 0,/frame start 1, underflow 1,/' "$D/t6_display-pass.uart" >"$WORK/under.log"
check t6_display-underflow 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/under.log"
# the adopt refused (VP0 in STANDBY): the five step lines, the hold, the
# three held lines and the seven status lines are missing; the adopt line
# and the FAIL line in place of PASS differ
sed -e '/^t6_display: take-over/,/^t6_display: HDMI0 VIDEO_MONITOR/d' \
	-e 's/^t6_display: PASS: .*/t6_display: FAIL: adopt stop 4/' "$D/t6_display-pass.uart" |
	sed '/^t6_display: FAIL: adopt/i t6_display: adopt rc -5 stop 4 (VP0 is in STANDBY: no picture to adopt), refusal 0, index 0, detail 0x8000000f' >"$WORK/standby.log"
check t6_display-standby 1 "VERDICT t6_display FAIL (18 of $DISP)" "$((DISP - 18)) 16 2" t6_display "$WORK/standby.log"

# t6_display on Linux's 1920x1080 (the adopt keeps it; the buffer is still
# the probe's 1024x768): the pass record with what differs in that mode,
# from the dump of 2026-11-23 (driver/docs/
# nanopc-t6-display-dump-linux-1920x1080.txt): HDMI0 alone in DSP_IF_EN,
# VP0's timing words, Linux's overlay selects and those the adopt writes,
# the vop_mmu DTE, the pixel clock of 2200 x 1125 at 60.006 Hz, the totals,
# the HPD word, the CMU counts and the monitor words. The 1024x768 pixel
# clock on it differs, and so do 1024x768's monitor words: the mode is taken
# from the "found VP0 timing" line only.
D1080=$WORK/t6_display-1920x1080-pass.log
sed -e 's/DSP_IF_EN 0x00040028/DSP_IF_EN 0x00000008/g' \
	-e 's/found VP0 timing 0x05400088 0x01280528 0x03260006 0x00230323 OVL_LAYER_SEL 0x76513240 OVL_PORT_SEL 0xa0547873/found VP0 timing 0x0898002c 0x00c00840 0x04650005 0x00290461 OVL_LAYER_SEL 0x76543210 OVL_PORT_SEL 0xa0507873/' \
	-e 's/DTE_ADDR 0x0ad17100 0x0ad17100/DTE_ADDR 0x02cad100 0x02cad100/' \
	-e 's/0x76513042/0x76543012/g' -e 's/0xa0547880/0xa0507880/g' \
	-e 's/pixel clock 65002 kHz/pixel clock 148514 kHz/' \
	-e 's/HTOTAL_HS_END 0x05400088 VTOTAL_VS_END 0x03260006/HTOTAL_HS_END 0x0898002c VTOTAL_VS_END 0x04650005/' \
	-e 's/SOC_STATUS1 0x001da240/SOC_STATUS1 0x001d6240/' \
	-e 's/VIDQPCLK_FREQ 16250 LINKQPCLK_FREQ 16249/VIDQPCLK_FREQ 35471 LINKQPCLK_FREQ 36863/' \
	-e 's/0x00880018 0x014000a0 0x05400400 0x00060003 0x0026001d 0x03260300/0x002c0058 0x01180094 0x08980780 0x00050004 0x002d0024 0x04650438/' \
	"$D/t6_display-pass.uart" >"$D1080"
if [ "$(diff "$D/t6_display-pass.uart" "$D1080" | grep -c '^>')" = 11 ]; then
	echo "ok   t6_display-1920x1080: 11 lines of the pass record changed"
else
	echo "FAIL t6_display-1920x1080: not 11 lines of the pass record changed (a sed above no longer matches)"
	fails=$((fails + 1))
fi
runs=$((runs + 1))
check t6_display-1920x1080-pass 0 'VERDICT t6_display PASS' "$DISP 0 0" t6_display "$D1080"
sed 's/pixel clock 148514 kHz/pixel clock 65002 kHz/' "$D1080" >"$WORK/pclk1080.log"
check t6_display-1920x1080-pclk 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/pclk1080.log"
sed 's/0x002c0058 0x01180094 0x08980780 0x00050004 0x002d0024 0x04650438/0x00880018 0x014000a0 0x05400400 0x00060003 0x0026001d 0x03260300/' "$D1080" >"$WORK/mon1080.log"
check t6_display-1920x1080-monitor 1 "VERDICT t6_display FAIL (1 of $DISP)" "$((DISP - 1)) 0 1" t6_display "$WORK/mon1080.log"
# a mode that is neither: judged against 1024x768, so the timing line, the
# status line's totals, the pixel clock and the monitor words differ
sed -e 's/found VP0 timing 0x0898002c/found VP0 timing 0x06720028/' "$D1080" >"$WORK/other.log"
check t6_display-other-mode 1 "VERDICT t6_display FAIL (4 of $DISP)" "$((DISP - 4)) 0 4" t6_display "$WORK/other.log"

# t6_cold (step D8): the line counts are the tables', read from the passing
# records (a run to the end, a run stopped after stage 4 as asked)
COLD=$(bash "$V" t6_cold "$D/t6_cold-pass.uart" | grep -c '^ok ' || true)
COLD4=$(bash "$V" t6_cold "$D/t6_cold-stop4.uart" | grep -c '^ok ' || true)
check t6_cold-pass 0 'VERDICT t6_cold PASS' "$COLD 0 0" t6_cold "$D/t6_cold-pass.uart"
check t6_cold-stop4 0 'VERDICT t6_cold PASS' "$COLD4 0 0" t6_cold "$D/t6_cold-stop4.uart"
# the real U-Boot-route image console of session uboot-s4 (2026-12-13, tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/,
# image.log from the T6:A line): 54 ok lines, the verdict of that slice's verdict.txt
check t6_cold-uboot-real 0 'VERDICT t6_cold PASS' "54 0 0" t6_cold "$D/t6_cold-uboot-real.uart" T6_ROUTE=uboot
# a stop after VOP: the picture is up, so the hold and the read-backs
# follow (their overlay selects checked for form: no report line names
# them), and STOPPED in place of PASS
sed -e 's/stop after 0 (run to the end)/stop after 7 (VOP)/' -e '/^t6 display: stage 8 VIDEO$/,/^t6_cold: chain rc/d' \
	-e 's/^t6_cold: PASS: .*/t6_cold: STOPPED: after stage 7 (VOP) as asked/' "$D/t6_cold-pass.uart" |
	sed '/^t6_cold: holding/i t6 display: stopped after stage 7 VOP as asked\nt6_cold: chain rc -140 in 380 ms: stage 7 (VOP), error 1 (stopped as asked), refusal 0, index 0, detail 0x00000000' >"$WORK/cold7.log"
check t6_cold-stop7 0 'VERDICT t6_cold PASS' "$((COLD - 8)) 0 0" t6_cold "$WORK/cold7.log"
# a hang in stage 4 (WDT0 resets the board): the record ends with that
# stage's line; the first line missing is stage 5's, and every line after it
sed '/^t6 display: stage 5 DCLK$/,/^t6: t6_cold done/d' "$D/t6_cold-pass.uart" >"$WORK/hang.log"
check t6_cold-hang 1 "VERDICT t6_cold FAIL (26 of $COLD)" "$((COLD - 26)) 26 0" t6_cold "$WORK/hang.log"
first=$(bash "$V" t6_cold "$WORK/hang.log" | grep -v '^ok ' | sed -n 1p || true)
runs=$((runs + 1))
if [[ $first == 'missing  expected "t6 display: stage 5 DCLK";'* ]]; then
	echo "ok   t6_cold-hang: the first line missing names stage 5"
else
	echo "FAIL t6_cold-hang: the first line not ok is not stage 5's: $first"
	fails=$((fails + 1))
fi
# the "ends" line names where a record without the chain's rc line
# stopped: inside stage 8 VIDEO (its line is the last), inside the reads
# before the chain, and inside stage 4 (the hang above)
# cold_ends <name> <log> <where> [probe]
cold_ends() {
	local got probe=${4:-t6_cold} rc='t6_cold: chain rc'
	[ "$probe" = t6_cold ] || rc='board: chain rc'
	got=$(bash "$V" "$probe" "$2" | grep '^ends ' || true)
	runs=$((runs + 1))
	if [ "$got" = "ends     no \"$rc\" line: the run stopped inside $3" ]; then
		echo "ok   $1: $got"
	else
		echo "FAIL $1: '$got' (want the run stopped inside $3)"
		fails=$((fails + 1))
	fi
}
cold_ends t6_cold-ends-in-phy "$WORK/hang.log" 'stage 4 PHY'
sed '/^t6 display: up, /,/^t6: t6_cold done/d' "$D/t6_cold-pass.uart" >"$WORK/hang8.log"
check t6_cold-hang-video 1 "VERDICT t6_cold FAIL (22 of $COLD)" "$((COLD - 22)) 22 0" t6_cold "$WORK/hang8.log"
cold_ends t6_cold-ends-in-video "$WORK/hang8.log" 'stage 8 VIDEO'
sed '/^t6 display: before: hdmi-tx0 /,/^t6: t6_cold done/d' "$D/t6_cold-pass.uart" >"$WORK/hangbefore.log"
check t6_cold-hang-before 1 "VERDICT t6_cold FAIL (34 of $COLD)" "$((COLD - 34)) 34 0" t6_cold "$WORK/hangbefore.log"
cold_ends t6_cold-ends-in-before "$WORK/hangbefore.log" \
	'the reads before the chain, after "t6 display: before: vop not readable: Gated(Clk { part: Cru, gate: Gate { con: 52, bit: 9 } })"'
# a record that has its rc line has no "ends" line
runs=$((runs + 1))
if bash "$V" t6_cold "$D/t6_cold-pass.uart" | grep -q '^ends '; then
	echo "FAIL t6_cold-pass: an ends line in a record that has the chain's rc"
	fails=$((fails + 1))
else
	echo "ok   t6_cold-pass: no ends line"
fi
# stage 4 failed: the chain's rc and the FAIL line differ, and so does the
# failure line, which no record may have (it counts as a third, beyond the
# table's lines); the stages after it, the report, the hold and the
# read-backs are missing
sed -e '/^t6 display: stage 5 DCLK$/,/^t6_cold: PASS: /d' "$D/t6_cold-pass.uart" |
	sed '/^t6: t6_cold done/i t6 display: stage 4 PHY failed: Phy(Refused { why: LockTimeout, found: 6 })\nt6_cold: chain rc -5 in 170 ms: stage 4 (PHY), error 3 (the PHY), refusal 4, index 0, detail 0x00000006\nt6_cold: FAIL: stage 4 (PHY) failed' >"$WORK/phyfail.log"
check t6_cold-phy-failed 1 "VERDICT t6_cold FAIL (26 of $COLD)" "$((COLD - 25)) 23 3" t6_cold "$WORK/phyfail.log"
# a stage line lost in the middle is missing on its own
sed '/^t6 display: stage 3 GRF$/d' "$D/t6_cold-pass.uart" >"$WORK/nogrf.log"
check t6_cold-no-stage-3 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 1 0" t6_cold "$WORK/nogrf.log"
# each pinned or derived value differs on its own line: another controller,
# a pixel clock off by 7.7 %, Esmart0 on another address after the hold, an
# overlay select that moved during the hold
sed 's/CORE_ID 0x48515458/CORE_ID 0x48515459/' "$D/t6_cold-pass.uart" >"$WORK/core.log"
check t6_cold-core-id 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 0 1" t6_cold "$WORK/core.log"
sed 's/pixel clock 65002 kHz/pixel clock 60000 kHz/' "$D/t6_cold-pass.uart" >"$WORK/cpclk.log"
check t6_cold-pclk 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 0 1" t6_cold "$WORK/cpclk.log"
sed '/^t6_cold: VOP OVL_PORT_SEL/s/YRGB_MST 0x1001d000/YRGB_MST 0x1001e000/' "$D/t6_cold-pass.uart" >"$WORK/cmst.log"
check t6_cold-mst 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 0 1" t6_cold "$WORK/cmst.log"
sed '/^t6_cold: VOP OVL_PORT_SEL/s/OVL_PORT_SEL 0x80007880/OVL_PORT_SEL 0x80007873/' "$D/t6_cold-pass.uart" >"$WORK/cops.log"
check t6_cold-port-sel 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 0 1" t6_cold "$WORK/cops.log"
# the mode (T6_COLD_MODE): a build with the option prints its mode after the
# options line, one line more than the records above, which are of a build
# before it. The 1920x1080 record is the 1024x768 one with what the mode
# changes: the size on the "up" line, VP0's totals, the pixel clock and the
# monitor words; the frame buffer and REGION0_VIR stay 1024x768.
sed '/^t6_cold: options: /a t6_cold: mode 1024x768' "$D/t6_cold-pass.uart" >"$WORK/cmode.log"
check t6_cold-mode-line 0 'VERDICT t6_cold PASS' "$((COLD + 1)) 0 0" t6_cold "$WORK/cmode.log"
sed -e '/^t6_cold: options: /a t6_cold: mode 1920x1080' -e 's/^t6 display: up, 1024x768 at /t6 display: up, 1920x1080 at /' \
	-e 's/pixel clock 65002 kHz/pixel clock 148504 kHz/' \
	-e 's/HTOTAL_HS_END 0x05400088 VTOTAL_VS_END 0x03260006/HTOTAL_HS_END 0x0898002c VTOTAL_VS_END 0x04650005/' \
	-e 's/0x00880018 0x014000a0 0x05400400 0x00060003 0x0026001d 0x03260300/0x002c0058 0x01180094 0x08980780 0x00050004 0x002d0024 0x04650438/' \
	"$D/t6_cold-pass.uart" >"$WORK/c1080.log"
check t6_cold-1920x1080 0 'VERDICT t6_cold PASS' "$((COLD + 1)) 0 0" t6_cold "$WORK/c1080.log"
# each of the mode's values differs on its own line
sed 's/^t6 display: up, 1920x1080 at /t6 display: up, 1024x768 at /' "$WORK/c1080.log" >"$WORK/c1080up.log"
check t6_cold-1920x1080-up 1 "VERDICT t6_cold FAIL (1 of $((COLD + 1)))" "$COLD 0 1" t6_cold "$WORK/c1080up.log"
sed 's/pixel clock 148504 kHz/pixel clock 65002 kHz/' "$WORK/c1080.log" >"$WORK/c1080pclk.log"
check t6_cold-1920x1080-pclk 1 "VERDICT t6_cold FAIL (1 of $((COLD + 1)))" "$COLD 0 1" t6_cold "$WORK/c1080pclk.log"
# a build that says 1920x1080 and programs 1024x768: the "up" line, the
# totals, the pixel clock and the monitor words differ
sed '/^t6_cold: options: /a t6_cold: mode 1920x1080' "$D/t6_cold-pass.uart" >"$WORK/csays.log"
check t6_cold-says-1920x1080 1 "VERDICT t6_cold FAIL (4 of $((COLD + 1)))" "$((COLD - 3)) 0 4" t6_cold "$WORK/csays.log"
# a mode line naming neither mode differs (the rest is judged as 1024x768)
sed '/^t6_cold: options: /a t6_cold: mode 1280x720' "$D/t6_cold-pass.uart" >"$WORK/cother.log"
check t6_cold-other-mode 1 "VERDICT t6_cold FAIL (1 of $((COLD + 1)))" "$COLD 0 1" t6_cold "$WORK/cother.log"

# the hold (T6_PICTURE_HOLD_S, a build option of both display probes) and
# the watchdog's lifetime (CONFIG_YAKOGL_NANOPC_T6_LIFETIME_S) are the
# record's own. hold90 <in> <out> [lifetime s] makes the record of a build
# with a 90 s hold and a lifetime of 130 s (or the one given) from a 30 s
# one: the lifetime on the yakogl-wdt line, the arming line and the probe's
# "fed until" line, the holding line, and six "held" lines after "held 30 s".
# A record of the 30 s default with a lifetime of 60 s stays judged as
# above.
hold90() {
	local life=${3:-130}
	sed -e "s/; lifetime_s 60; /; lifetime_s $life; /" \
		-e "s/, fed until 60 s of uptime, /, fed until $life s of uptime, /" \
		-e "s/^\(t6_[a-z]*\): WDT0 period 22369 ms, fed until 60000 ms of uptime\$/\1: WDT0 period 22369 ms, fed until $((life * 1000)) ms of uptime/" \
		-e 's/^\(t6_[a-z]*\): holding the picture for 30 s: /\1: holding the picture for 90 s: /' \
		-e 's/^\(t6_[a-z]*\): held 30 s$/&\n\1: held 40 s\n\1: held 50 s\n\1: held 60 s\n\1: held 70 s\n\1: held 80 s\n\1: held 90 s/' \
		"$1" >"$2"
}
hold90 "$D/t6_cold-pass.uart" "$WORK/h90.log"
runs=$((runs + 1))
if [ "$(diff "$D/t6_cold-pass.uart" "$WORK/h90.log" | grep -c '^>')" = 10 ]; then
	echo "ok   t6_cold-hold90: 4 lines of the pass record changed, 6 added"
else
	echo "FAIL t6_cold-hold90: not 10 lines of the pass record changed or added (a sed of hold90 no longer matches)"
	fails=$((fails + 1))
fi
check t6_cold-hold90 0 'VERDICT t6_cold PASS' "$((COLD + 6)) 0 0" t6_cold "$WORK/h90.log"
hold90 "$D/t6_display-pass.uart" "$WORK/dh90.log"
check t6_display-hold90 0 'VERDICT t6_display PASS' "$((DISP + 6)) 0 0" t6_display "$WORK/dh90.log"
# the form of the U-Boot route's picture proof (1920x1080, a 90 s hold), as
# a kexec record; a stop after VOP holds the picture as well
hold90 "$WORK/c1080.log" "$WORK/c1080h90.log"
check t6_cold-1920x1080-hold90 0 'VERDICT t6_cold PASS' "$((COLD + 7)) 0 0" t6_cold "$WORK/c1080h90.log"
hold90 "$WORK/cold7.log" "$WORK/cold7h90.log"
check t6_cold-stop7-hold90 0 'VERDICT t6_cold PASS' "$((COLD - 8 + 6)) 0 0" t6_cold "$WORK/cold7h90.log"
# the hold must end 10 s before the lifetime: 90 s in 60 s or in 100 s
# differs on the holding line; 101 s is the shortest that fits
hold90 "$D/t6_cold-pass.uart" "$WORK/h90l60.log" 60
check t6_cold-hold90-life60 1 "VERDICT t6_cold FAIL (1 of $((COLD + 6)))" "$((COLD + 5)) 0 1" t6_cold "$WORK/h90l60.log"
hold90 "$D/t6_display-pass.uart" "$WORK/dh90l60.log" 60
check t6_display-hold90-life60 1 "VERDICT t6_display FAIL (1 of $((DISP + 6)))" "$((DISP + 5)) 0 1" t6_display "$WORK/dh90l60.log"
hold90 "$D/t6_cold-pass.uart" "$WORK/h90l100.log" 100
check t6_cold-hold90-life100 1 "VERDICT t6_cold FAIL (1 of $((COLD + 6)))" "$((COLD + 5)) 0 1" t6_cold "$WORK/h90l100.log"
hold90 "$D/t6_cold-pass.uart" "$WORK/h90l101.log" 101
check t6_cold-hold90-life101 0 'VERDICT t6_cold PASS' "$((COLD + 6)) 0 0" t6_cold "$WORK/h90l101.log"
# a hold that is not a multiple of 10 (its "held" lines are still the 10 s
# marks up to it), and one below 30, differ on the holding line
sed 's/^t6_cold: holding the picture for 30 s: /t6_cold: holding the picture for 35 s: /' "$D/t6_cold-pass.uart" >"$WORK/h35.log"
check t6_cold-hold35 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 0 1" t6_cold "$WORK/h35.log"
sed -e 's/^t6_cold: holding the picture for 30 s: /t6_cold: holding the picture for 20 s: /' -e '/^t6_cold: held 30 s$/d' \
	"$D/t6_cold-pass.uart" >"$WORK/h20.log"
check t6_cold-hold20 1 "VERDICT t6_cold FAIL (1 of $((COLD - 1)))" "$((COLD - 2)) 0 1" t6_cold "$WORK/h20.log"
# the lifetime is the yakogl-wdt line's: a "fed until" line of another one
# differs, on the probe's line and on the arming line
sed 's/fed until 130000 ms of uptime/fed until 60000 ms of uptime/' "$WORK/h90.log" >"$WORK/h90fed.log"
check t6_cold-hold90-fed-until 1 "VERDICT t6_cold FAIL (1 of $((COLD + 6)))" "$((COLD + 5)) 0 1" t6_cold "$WORK/h90fed.log"
sed 's/, fed until 130 s of uptime, /, fed until 60 s of uptime, /' "$WORK/h90.log" >"$WORK/h90arm.log"
check t6_cold-hold90-arming 1 "VERDICT t6_cold FAIL (1 of $((COLD + 6)))" "$((COLD + 5)) 0 1" t6_cold "$WORK/h90arm.log"
# one "held" line per 10 s, in order: one missing makes the later ones
# differ (each is looked for after the one before), one after the hold's
# last differs
sed '/^t6_cold: held 60 s$/d' "$WORK/h90.log" >"$WORK/h90no60.log"
check t6_cold-hold90-no-held-60 1 "VERDICT t6_cold FAIL (4 of $((COLD + 6)))" "$((COLD + 2)) 1 3" t6_cold "$WORK/h90no60.log"
sed '/^t6_cold: held 90 s$/a t6_cold: held 100 s' "$WORK/h90.log" >"$WORK/h90extra.log"
check t6_cold-hold90-held-100 1 "VERDICT t6_cold FAIL (1 of $((COLD + 6)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/h90extra.log"
sed '/^t6_cold: held 30 s$/a t6_cold: held 40 s' "$D/t6_cold-pass.uart" >"$WORK/h30extra.log"
check t6_cold-held-40 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$COLD 0 1" t6_cold "$WORK/h30extra.log"
# no holding line: judged for 30 s as before, so a 90 s record's later
# "held" lines differ as well
sed '/^t6_cold: holding the picture /d' "$D/t6_cold-pass.uart" >"$WORK/hnone.log"
check t6_cold-no-holding-line 1 "VERDICT t6_cold FAIL (1 of $COLD)" "$((COLD - 1)) 1 0" t6_cold "$WORK/hnone.log"
sed '/^t6_cold: holding the picture /d' "$WORK/h90.log" >"$WORK/h90none.log"
check t6_cold-hold90-no-holding-line 1 "VERDICT t6_cold FAIL (7 of $COLD)" "$((COLD - 1)) 1 6" t6_cold "$WORK/h90none.log"

# triangle (examples/triangle on the board layer): the first show by the
# cold chain (the kexec route) and by the adopt (kexec --crash)
TRI=$(bash "$V" triangle "$D/triangle-cold-pass.uart" | grep -c '^ok ' || true)
TRIA=$(bash "$V" triangle "$D/triangle-adopt-pass.uart" | grep -c '^ok ' || true)
check triangle-cold-pass 0 'VERDICT triangle PASS' "$TRI 0 0" triangle "$D/triangle-cold-pass.uart"
check triangle-adopt-pass 0 'VERDICT triangle PASS' "$TRIA 0 0" triangle "$D/triangle-adopt-pass.uart"
# the U-Boot route (T6_ROUTE=uboot): the chain's VIDEO line may read HPD 0,
# since a display powered from the board's 5 V has not raised hot-plug when
# the chain ends; the HPD 1 after the hold stays required. as_uboot <in>
# <out> makes a go record of a kexec one: T6:A and T6:G as the predicted go
# record of t6_hello has them, no GICv3 EOImode line.
as_uboot() {
	local a g
	a=$(grep '^T6:A EL2 ' "$D/t6_hello-uboot-pass.uart")
	g=$(grep '^T6:G go: ' "$D/t6_hello-uboot-pass.uart")
	awk -v a="$a" -v g="$g" '/^T6:A EL2 /{print a; print g; next} /^t6: GICv3 CPU interface: ICC_CTLR_EL1 /{next} {print}' "$1" >"$2"
}
as_uboot "$WORK/c1080h90.log" "$WORK/u1080h90.log"
check t6_cold-uboot-1920x1080-hold90 0 'VERDICT t6_cold PASS' "$((COLD + 7)) 0 0" t6_cold "$WORK/u1080h90.log" T6_ROUTE=uboot
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 0/' "$WORK/u1080h90.log" >"$WORK/uhpd0.log"
check t6_cold-uboot-video-hpd0 0 'VERDICT t6_cold PASS' "$((COLD + 7)) 0 0" t6_cold "$WORK/uhpd0.log" T6_ROUTE=uboot
# the same chain line on the kexec route differs (and so do the go lines)
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 0/' "$WORK/c1080h90.log" >"$WORK/khpd0.log"
check t6_cold-kexec-video-hpd0 1 "VERDICT t6_cold FAIL (1 of $((COLD + 7)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/khpd0.log"
check t6_cold-uboot-video-hpd0-as-kexec 1 "VERDICT t6_cold FAIL (3 of $((COLD + 7)))" "$((COLD + 5)) 1 2" t6_cold "$WORK/uhpd0.log"
# a value that is not a bit differs on both routes
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 2/' "$WORK/u1080h90.log" >"$WORK/uhpd2.log"
check t6_cold-uboot-video-hpd2 1 "VERDICT t6_cold FAIL (1 of $((COLD + 7)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/uhpd2.log" T6_ROUTE=uboot
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 2/' "$WORK/c1080h90.log" >"$WORK/khpd2.log"
check t6_cold-kexec-video-hpd2 1 "VERDICT t6_cold FAIL (1 of $((COLD + 7)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/khpd2.log"
# HPD 0 after the hold differs on the U-Boot route too
sed '/^t6_cold: HPD 1 /s/^t6_cold: HPD 1 /t6_cold: HPD 0 /' "$WORK/uhpd0.log" >"$WORK/uhold0.log"
check t6_cold-uboot-held-hpd0 1 "VERDICT t6_cold FAIL (1 of $((COLD + 7)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/uhold0.log" T6_ROUTE=uboot
# the triangle's chain line keeps HPD 1 on the kexec route
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 0/' "$D/triangle-cold-pass.uart" >"$WORK/thpd0.log"
check triangle-video-hpd0 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/thpd0.log"
# the board's record of the U-Boot route's picture proof (t6_cold at
# 1920x1080, a 90 s hold, a 130 s lifetime, started by U-Boot's go; the
# Zephyr part of the record only). Its chain line reads HPD 0 and the line
# after the hold HPD 1. Read as a kexec record it misses the EOImode line
# and differs on the chain's HPD and on T6:G.
check t6_cold-uboot-hold90-pass 0 'VERDICT t6_cold PASS' "$((COLD + 7)) 0 0" t6_cold "$D/t6_cold-uboot-hold90-pass.uart" T6_ROUTE=uboot
check t6_cold-uboot-hold90-as-kexec 1 "VERDICT t6_cold FAIL (3 of $((COLD + 7)))" "$((COLD + 5)) 1 2" t6_cold "$D/t6_cold-uboot-hold90-pass.uart"
sed '/^t6_cold: HPD 1 /s/^t6_cold: HPD 1 /t6_cold: HPD 0 /' "$D/t6_cold-uboot-hold90-pass.uart" >"$WORK/uboard-hold0.log"
check t6_cold-uboot-hold90-held-hpd0 1 "VERDICT t6_cold FAIL (1 of $((COLD + 7)))" "$((COLD + 6)) 0 1" t6_cold "$WORK/uboard-hold0.log" T6_ROUTE=uboot

# the progress records are not judged
sed '/^yk-record: 594b05/d' "$D/triangle-cold-pass.uart" >"$WORK/tnoprog.log"
check triangle-no-progress-records 0 'VERDICT triangle PASS' "$TRI 0 0" triangle "$WORK/tnoprog.log"
# the mode is the one the board's first-show line names: a 1024x768 build
# passes, and a chain that brought up another mode than the board says
# differs on the chain's "up" line
sed -e 's/cold start at 1920x1080, rc 0/cold start at 1024x768, rc 0/' -e 's/^t6 display: up, 1920x1080 at /t6 display: up, 1024x768 at /' \
	"$D/triangle-cold-pass.uart" >"$WORK/t768.log"
check triangle-1024x768 0 'VERDICT triangle PASS' "$TRI 0 0" triangle "$WORK/t768.log"
sed 's/^t6 display: up, 1920x1080 at /t6 display: up, 1024x768 at /' "$D/triangle-cold-pass.uart" >"$WORK/tup.log"
check triangle-mode-up 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tup.log"
# the chain shows the window: another address in YRGB_MST differs
sed '/^t6 display: VIDEO: /s/YRGB_MST 0x[0-9a-f]*/YRGB_MST 0x19440000/' "$D/triangle-cold-pass.uart" >"$WORK/tmst.log"
check triangle-cold-mst 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tmst.log"
# the cold start is taken after the adopt's stops 1, 2 and 4 only, and the
# board's adopt line names the same stop
sed 's/no picture to adopt (stop 1)/no picture to adopt (stop 6)/' "$D/triangle-cold-pass.uart" >"$WORK/tstop.log"
check triangle-stop-6 1 "VERDICT triangle FAIL (2 of $TRI)" "$((TRI - 2)) 0 2" triangle "$WORK/tstop.log"
sed -e 's/no picture to adopt (stop 1)/no picture to adopt (stop 4)/' \
	-e 's/^board: adopt rc -19 stop 1 (PD_VOP is not powered or not out of idle)/board: adopt rc -19 stop 4 (VP0 is in STANDBY: no picture to adopt)/' \
	"$D/triangle-cold-pass.uart" >"$WORK/tstop4.log"
check triangle-stop-4 0 'VERDICT triangle PASS' "$TRI 0 0" triangle "$WORK/tstop4.log"
# a hang inside stage 4: every later line is missing, and the "ends" line
# names the stage
sed '/^t6 display: stage 5 DCLK$/,/^t6: board: run over/d' "$D/triangle-cold-pass.uart" >"$WORK/thang.log"
check triangle-hang 1 "VERDICT triangle FAIL (33 of $TRI)" "$((TRI - 33)) 33 0" triangle "$WORK/thang.log"
cold_ends triangle-ends-in-phy "$WORK/thang.log" 'stage 4 PHY' triangle
# a stage that fails: its failure line, the rc of the first show and of the
# chain, and the sample's line that the window is not on the screen
sed '/^t6 display: stage 5 DCLK$/,/^t6 display: VIDEO: /d' "$D/triangle-cold-pass.uart" |
	sed -e '/^board: found PD_VOP /i t6 display: stage 4 PHY failed: Phy(Refused { why: LockTimeout, found: 6 })' \
		-e 's/^board: first show: no picture was left running: cold start at 1920x1080, rc 0$/board: first show: no picture was left running: cold start at 1920x1080, rc -5/' \
		-e 's/^board: chain rc 0 in [0-9]* ms: stage 0 (none), error 0 (none), refusal 0, index 0, detail 0x00000000$/board: chain rc -5 in 170 ms: stage 4 (PHY), error 3 (the PHY), refusal 4, index 0, detail 0x00000006\ntriangle: board_show = -5 (the window is not on the screen)/' \
		>"$WORK/tphy.log"
check triangle-phy-failed 1 "VERDICT triangle FAIL (16 of $TRI)" "$((TRI - 14)) 12 4" triangle "$WORK/tphy.log"
# the check: a wrong pixel fails its count line, the check line and the
# sample's last line, and the hold is the failed run's
sed -e 's/inside wrong 0 /inside wrong 12 /' -e 's/^triangle: check PASS .*/triangle: check FAIL: inside pixels wrong (code 1)/' \
	-e 's/^triangle: PASS$/triangle: FAIL rc=-74/' -e 's/^board: holding 60 s/board: holding 40 s/' \
	"$D/triangle-cold-pass.uart" >"$WORK/tcheck.log"
check triangle-check-fail 1 "VERDICT triangle FAIL (4 of $TRI)" "$((TRI - 4)) 0 4" triangle "$WORK/tcheck.log"
# the three counts add up to the window
sed 's/= 194526 inside/= 194527 inside/' "$D/triangle-cold-pass.uart" >"$WORK/tsum.log"
check triangle-pixel-sum 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tsum.log"
sed 's/guard rows: 0 of 8192/guard rows: 3 of 8192/' "$D/triangle-cold-pass.uart" >"$WORK/tguard.log"
check triangle-guard-rows 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tguard.log"
# the PICTURE record carries the picture line's words
sed 's/^yk-record: 594b0407 ff403f80 /yk-record: 594b0407 ff403f81 /' "$D/triangle-cold-pass.uart" >"$WORK/trec.log"
check triangle-record-words 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/trec.log"
sed '/^yk-record: 594b04/d' "$D/triangle-cold-pass.uart" >"$WORK/tnorec.log"
check triangle-no-picture-record 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 1 0" triangle "$WORK/tnorec.log"
sed 's/^yakogl: draws refused 0$/yakogl: draws refused 2/' "$D/triangle-cold-pass.uart" >"$WORK/tref.log"
check triangle-draws-refused 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tref.log"
sed 's/^board: the record screen stays 20 s$/board: no record screen: the display is not up (rc -19)/' "$D/triangle-cold-pass.uart" >"$WORK/tscr.log"
check triangle-no-record-screen 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/tscr.log"
# a fatal error line anywhere fails the record
sed '/^triangle: frame /a board: fatal error 4: halted, WDT0 resets the SoC within 22369 ms' "$D/triangle-cold-pass.uart" >"$WORK/tfatal.log"
check triangle-fatal 1 "VERDICT triangle FAIL (1 of $TRI)" "$TRI 0 1" triangle "$WORK/tfatal.log"
# the adopt route: the window's address on Esmart0 and in the read-back,
# a vop_mmu that did not stop, the rc of the first show
sed '/^board: shown: /s/YRGB_MST 0x1943f000/YRGB_MST 0x19440000/' "$D/triangle-adopt-pass.uart" >"$WORK/tamst.log"
check triangle-adopt-mst 1 "VERDICT triangle FAIL (1 of $TRIA)" "$((TRIA - 1)) 0 1" triangle "$WORK/tamst.log"
sed '/^board: vop_mmu: /s/stall time-out 0/stall time-out 1/' "$D/triangle-adopt-pass.uart" >"$WORK/tastall.log"
check triangle-adopt-stall 1 "VERDICT triangle FAIL (1 of $TRIA)" "$((TRIA - 1)) 0 1" triangle "$WORK/tastall.log"
sed 's/^board: first show: a picture was left running: adopt, rc 0$/board: first show: a picture was left running: adopt, rc -5/' "$D/triangle-adopt-pass.uart" >"$WORK/tarc.log"
check triangle-adopt-rc 1 "VERDICT triangle FAIL (1 of $TRIA)" "$((TRIA - 1)) 0 1" triangle "$WORK/tarc.log"
# no "ends" line for a record that has the chain's rc, nor on the adopt route
for f in "$D/triangle-cold-pass.uart" "$D/triangle-adopt-pass.uart"; do
	runs=$((runs + 1))
	if bash "$V" triangle "$f" | grep -q '^ends '; then
		echo "FAIL ${f##*/}: an ends line in a record that did not stop inside the chain"
		fails=$((fails + 1))
	else
		echo "ok   ${f##*/}: no ends line"
	fi
done

# the board layer's read-backs after the hold (board_nanopc_t6.c, read_back;
# the lines of the display probes, t6_display_read_back, under the tag
# board). triangle-uboot-hold90-pass has them as the board printed them. No
# kexec record of an image with them is a fixture yet: read_back <in> <out>
# puts that record's seven lines after the "screen state" line of a kexec
# record, on the record's own window (its "window ... at phys" line).
TU=$D/triangle-uboot-hold90-pass.uart
read_back() {
	local fb
	fb=$(sed -n 's/^triangle: window 1024x600 at phys 0x\([0-9a-f]*\),.*/\1/p' "$1")
	fb=$(printf '%08x' $((16#$fb)))
	sed -n '/^board: screen state /,/^board: the record screen /{//!p}' "$TU" |
		sed "/^board: VOP OVL_PORT_SEL /s/YRGB_MST 0x[0-9a-f]*/YRGB_MST 0x$fb/" >"$WORK/rb.lines"
	sed "/^board: screen state /r $WORK/rb.lines" "$1" >"$2"
}
RB=7
read_back "$D/triangle-cold-pass.uart" "$WORK/trb.log"
runs=$((runs + 1))
if [ "$(diff "$D/triangle-cold-pass.uart" "$WORK/trb.log" | grep -c '^>')" = "$RB" ]; then
	echo "ok   triangle-read-back: $RB lines added to the pass record"
else
	echo "FAIL triangle-read-back: not $RB lines added (read_back no longer matches the record)"
	fails=$((fails + 1))
fi
# kexec: judged when the record has them, on both first shows; HPD 0 after
# the hold differs, and the chain's VIDEO line keeps HPD 1 on this route
check triangle-read-back 0 'VERDICT triangle PASS' "$((TRI + RB)) 0 0" triangle "$WORK/trb.log"
read_back "$D/triangle-adopt-pass.uart" "$WORK/tarb.log"
check triangle-adopt-read-back 0 'VERDICT triangle PASS' "$((TRIA + RB)) 0 0" triangle "$WORK/tarb.log"
sed 's/^board: HPD 1 /board: HPD 0 /' "$WORK/trb.log" >"$WORK/trbhpd0.log"
check triangle-read-back-hpd0 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/trbhpd0.log"
sed '/^t6 display: VIDEO: /s/, HPD 1$/, HPD 0/' "$WORK/trb.log" >"$WORK/trbv0.log"
check triangle-read-back-video-hpd0 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/trbv0.log"
# the hold of a passed run: 60 s or longer (the U-Boot route's build holds
# 90 s); 50 s differs
sed 's/^board: holding 60 s,/board: holding 90 s,/' "$D/triangle-cold-pass.uart" >"$WORK/th90.log"
check triangle-hold90 0 'VERDICT triangle PASS' "$TRI 0 0" triangle "$WORK/th90.log"
sed 's/^board: holding 60 s,/board: holding 50 s,/' "$D/triangle-cold-pass.uart" >"$WORK/th50.log"
check triangle-hold50 1 "VERDICT triangle FAIL (1 of $TRI)" "$((TRI - 1)) 0 1" triangle "$WORK/th50.log"
# T6_ROUTE=uboot: the board record of the U-Boot form of the image (a 90 s
# hold) started by go, with the read-backs. The chain's VIDEO line reads
# HPD 0 there, as t6_cold's; HPD 1 passes too
check triangle-uboot-hold90-pass 0 'VERDICT triangle PASS' "$((TRI + RB)) 0 0" triangle "$TU" T6_ROUTE=uboot
sed '/^t6 display: VIDEO: /s/, HPD 0$/, HPD 1/' "$TU" >"$WORK/tuv1.log"
check triangle-uboot-video-hpd1 0 'VERDICT triangle PASS' "$((TRI + RB)) 0 0" triangle "$WORK/tuv1.log" T6_ROUTE=uboot
# the same record as kexec: the VIDEO line differs, the EOImode line is
# missing, and the T6:G line differs (judged after the table, so it is not
# one of the table's lines)
check triangle-uboot-hold90-pass-as-kexec 1 "VERDICT triangle FAIL (3 of $((TRI + RB)))" "$((TRI + RB - 2)) 1 2" triangle "$TU"
sed '/^t6 display: VIDEO: /s/, HPD 0$/, HPD 2/' "$TU" >"$WORK/tuv2.log"
check triangle-uboot-video-hpd2 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/tuv2.log" T6_ROUTE=uboot
# the proof is required there: a record without the read-backs (an image
# before them) misses them; HPD 0 after the hold, another buffer on Esmart0
# or another mode's pixel clock differs
sed '/^board: screen state /,/^board: the record screen /{//!d}' "$TU" >"$WORK/tunorb.log"
check triangle-uboot-no-read-back 1 "VERDICT triangle FAIL ($RB of $((TRI + RB)))" "$TRI $RB 0" triangle "$WORK/tunorb.log" T6_ROUTE=uboot
sed 's/^board: HPD 1 /board: HPD 0 /' "$TU" >"$WORK/turbhpd0.log"
check triangle-uboot-read-back-hpd0 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/turbhpd0.log" T6_ROUTE=uboot
sed '/^board: VOP OVL_PORT_SEL /s/YRGB_MST 0x[0-9a-f]*/YRGB_MST 0x19440000/' "$TU" >"$WORK/turbmst.log"
check triangle-uboot-read-back-mst 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/turbmst.log" T6_ROUTE=uboot
sed 's/^board: 60 frames in .*/board: 60 frames in 999900 us: 60006 mHz, pixel clock 65002 kHz/' "$TU" >"$WORK/turbpclk.log"
check triangle-uboot-read-back-pclk 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/turbpclk.log" T6_ROUTE=uboot
# a hold shorter than 60 s differs there as well
sed 's/^board: holding 90 s,/board: holding 50 s,/' "$TU" >"$WORK/tuh50.log"
check triangle-uboot-hold50 1 "VERDICT triangle FAIL (1 of $((TRI + RB)))" "$((TRI + RB - 1)) 0 1" triangle "$WORK/tuh50.log" T6_ROUTE=uboot

# Z1's record in the stop fixtures is what t6_z1.c prints (host cc, the
# probes' printk as printf): a fixture cannot drift from the code
P=$(cd "$HERE/../../.." && pwd)/tools/probes/nanopc_t6/common
if ! command -v cc >/dev/null 2>&1; then
	echo "FAIL t6_z1.c host build: no cc on PATH"
	fails=$((fails + 1))
elif ! cc -std=c11 -Wall -Wextra -Werror -I"$P/test" -I"$P" -I"$HERE/../../rust/include" \
	"$P/t6_z1.c" "$P/test/t6_z1_test.c" -o "$WORK/t6_z1_test"; then
	echo "FAIL t6_z1.c host build"
	fails=$((fails + 1))
else
	for c in t6_mmu:pd:t6_mmu-z1stop t6_fw:pll:t6_fw-z1fail t6_submit:pd:t6_submit-z3-stop \
		t6_fw:mask:t6_fw-z1-takeover-mask t6_fw:hard:t6_fw-z1-takeover-hard \
		t6_gpu:crash:t6_gpu-crash-pass; do
		IFS=: read -r probe stop fx <<<"$c"
		runs=$((runs + 1))
		"$WORK/t6_z1_test" "$probe" "$stop" >"$WORK/z1.want"
		# a stop record ends with its stop line, a run-through with the L2 line
		sed -n "/^$probe: PD_GPU at hand-over/,/^$probe: \(Z1 stopped\|L2 mask\)/p" "$D/$fx.uart" >"$WORK/z1.got"
		if [ -s "$WORK/z1.want" ] && cmp -s "$WORK/z1.want" "$WORK/z1.got"; then
			echo "ok   $fx: Z1's record is t6_z1.c's ($(wc -l <"$WORK/z1.want") lines)"
		else
			echo "FAIL $fx: Z1's record is not what t6_z1.c prints"
			diff "$WORK/z1.want" "$WORK/z1.got" | sed 's/^/     /' || true
			fails=$((fails + 1))
		fi
	done
fi

# usage
rc=0
bash "$V" t6_nonesuch "$D/t6_mmu-pass.uart" >/dev/null 2>&1 || rc=$?
runs=$((runs + 1))
if [ "$rc" = 2 ]; then echo "ok   unknown probe: rc 2"; else echo "FAIL unknown probe: rc $rc (want 2)"; fails=$((fails + 1)); fi
rc=0
T6_ROUTE=tftp bash "$V" t6_hello "$D/t6_hello-pass.uart" >/dev/null 2>&1 || rc=$?
runs=$((runs + 1))
if [ "$rc" = 2 ]; then echo "ok   unknown route: rc 2"; else echo "FAIL unknown route: rc $rc (want 2)"; fails=$((fails + 1)); fi

# ---- the U-Boot route: triangle, and gpu_clock_set's move and refusal ------
# triangle-uboot-{cold,adopt}-pass: the triangle's kexec Zephyr part
# (triangle-{cold,adopt}-pass) behind U-Boot's header (t6_hello-uboot-pass,
# with the image's WDT0 numbers: lifetime 300 s, alive 20 s). Every body line
# is a printf of examples/triangle/src/main.c, the board layer
# (t6_display_record.c, board_first_show, and its read-backs after the hold,
# the seven lines of triangle-uboot-hold90-pass on the record's own window)
# or the drivers crate, as the kexec fixtures. The board's own record of the
# cold chain on this route is the fixture triangle-uboot-hold90-pass above.
check triangle-uboot-cold-pass 0 'VERDICT triangle PASS' "$((TRI + RB)) 0 0" triangle "$D/triangle-uboot-cold-pass.uart" T6_ROUTE=uboot
check triangle-uboot-adopt-pass 0 'VERDICT triangle PASS' "$((TRIA + RB)) 0 0" triangle "$D/triangle-uboot-adopt-pass.uart" T6_ROUTE=uboot
# the same record on the kexec route lacks the kexec boot lines: not a PASS
runs=$((runs + 1))
out=$(bash "$V" triangle "$D/triangle-uboot-cold-pass.uart" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ]; then
	echo "ok   triangle-uboot-as-kexec: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
else
	echo "FAIL triangle-uboot-as-kexec: rc $rc"
	fails=$((fails + 1))
fi
# a failed check stays a FAIL on this route
sed -e 's/inside wrong 0 /inside wrong 12 /' -e 's/^triangle: check PASS .*/triangle: check FAIL: inside pixels wrong (code 1)/' \
	-e 's/^triangle: PASS$/triangle: FAIL/' "$D/triangle-uboot-cold-pass.uart" >"$WORK/tu-fail.log"
runs=$((runs + 1))
out=$(T6_ROUTE=uboot bash "$V" triangle "$WORK/tu-fail.log" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && [[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT triangle FAIL ('* ]]; then
	echo "ok   triangle-uboot-check-fail: FAIL, $(printf '%s\n' "$out" | tail -n 1)"
else
	echo "FAIL triangle-uboot-check-fail: rc $rc"
	fails=$((fails + 1))
fi

# t6_gpu from the state the T6's U-Boot prompt read (note
# nanopc-t6-uboot-handover.md sections 1 and 4; rk3588.rs
# the_clock_u_boot_leaves_is_moved_to_cpll_over_5): CLKSEL_CON(158) 0x1f80
# (the SPLL, no rate), CLKGATE_CON(66) 4, MODE_CON0 0x545, PD_GPU off. The
# lines are t6_z1_print_handover / t6_z1_print_record (tools/probes/nanopc_t6/
# common/t6_z1.c); gpu_clock_set writes 0x40ff0024 and reads back 0x1f24.
# (t6_cold is a display probe: it never calls gpu_up and prints none of
# these lines, so the move is judged on t6_gpu, the probe that prints it.)
check t6_gpu-uboot-clock-move 0 'VERDICT t6_gpu PASS' "$UG 0 0" t6_gpu "$D/t6_gpu-uboot-move-pass.uart" T6_ROUTE=uboot
# the real U-Boot-route image console of session uboot-s6 (2026-12-14, tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/,
# 20261214-095706-t6-uboot-go-t6_gpu/image.log from the T6:A line): the "move" clock outcome with the supply already on
check t6_gpu-uboot-real 0 'VERDICT t6_gpu PASS' "$UG 0 0" t6_gpu "$D/t6_gpu-uboot-real.uart" T6_ROUTE=uboot
# with the first-feed line and a nonzero GICR_ISACTIVER0 (synthetic): the same verdict
check t6_gpu-uboot-clock-move-newlines 0 'VERDICT t6_gpu PASS' "$UG 0 0" t6_gpu "$D/t6_gpu-uboot-move-pass-newlines.uart" T6_ROUTE=uboot
# the move that reads back the SPLL again is not a PASS line the run can reach:
# the record is judged as written, so a wrong "now" word is a plain line check
runs=$((runs + 1))
if grep -q 'wrote CLKSEL_CON(158) 0x40ff0024 (159) 0x00000000, now 0x00001f24' "$D/t6_gpu-uboot-move-pass.uart"; then
	echo "ok   t6_gpu-uboot-clock-move: wrote 0x40ff0024, read back 0x1f24"
else
	echo "FAIL t6_gpu-uboot-clock-move: fixture lost its move words"
	fails=$((fails + 1))
fi
# stop 9 (Stop::ClockSetRefused): the clock is on no OPP rate and the CPLL is
# not 1500 MHz, nothing written; judged FAIL on the FAIL line, with the reason
runs=$((runs + 1))
out=$(T6_ROUTE=uboot bash "$V" t6_gpu "$D/t6_gpu-uboot-clock-refused-stop9.uart" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && grep -q '^differs .*t6_gpu: FAIL: stop 9 (the GPU clock is on no OPP rate' <<<"$out" &&
	[[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT t6_gpu FAIL ('* ]]; then
	echo "ok   t6_gpu-uboot-clock-refused-stop9: FAIL on the stop 9 line, $(printf '%s\n' "$out" | tail -n 1)"
else
	echo "FAIL t6_gpu-uboot-clock-refused-stop9: rc $rc"
	fails=$((fails + 1))
fi

# CNTFRQ_EL0 0 stop: the glue's refusal line is a FAIL naming it
runs=$((runs + 1))
out=$(T6_ROUTE=uboot bash "$V" t6_gpu "$D/t6_gpu-uboot-cntfrq-zero-stop.uart" 2>&1) && rc=0 || rc=$?
if [ "$rc" = 1 ] && grep -q '^differs .*refused the CNTFRQ_EL0 0 time base' <<<"$out" &&
	[[ $(printf '%s\n' "$out" | tail -n 1) == 'VERDICT t6_gpu FAIL ('* ]]; then
	echo "ok   t6_gpu-uboot-cntfrq-zero-stop: FAIL naming the CNTFRQ_EL0 0 refusal"
else
	echo "FAIL t6_gpu-uboot-cntfrq-zero-stop: rc $rc"
	fails=$((fails + 1))
fi

# Committed U-Boot-route t6_fw fixtures (the mk_uboot recipe applied to
# t6_fw-pass.uart: PSCI SYSTEM_RESET return; and the same record stopping
# after the firmware's WDT0 line, before its image line)
check t6_fw-uboot-fixture-pass 0 'VERDICT t6_fw PASS' "$FW 0 0" t6_fw "$D/t6_fw-uboot-pass.uart" T6_ROUTE=uboot
check t6_fw-uboot-fixture-hang-pre-fw 1 "VERDICT t6_fw FAIL (19 of $FW)" "$((FW - 19)) 19 0" t6_fw "$D/t6_fw-uboot-hang-pre-fw.uart" T6_ROUTE=uboot
# the real U-Boot-route image console of session uboot-s7 (2026-12-14, tools/cts/log/2026-12-14-t6-uboot-s7-65de418a/,
# 20261214-210428-t6-uboot-go-t6_fw/image.log): t6_fw with the GPU supply off at hand-over, PASS
check t6_fw-uboot-real 0 'VERDICT t6_fw PASS' "$FW 0 0" t6_fw "$D/t6_fw-uboot-real.uart" T6_ROUTE=uboot

# gl_test and glmark2 as the result region keeps them (predicted from
# t6_result_region.c's prefixes and the samples' lines): 5 lines each.
RG=$D/gl_test-region-pass.uart RM=$D/glmark2-region-pass.uart
check gl_test-region 0 'VERDICT gl_test PASS' '5 0 0' gl_test "$RG"
check glmark2-region 0 'VERDICT glmark2 PASS' '5 0 0' glmark2 "$RM"
# one case run alone: its own line, no "all:" line
sed '/^gl_test: case \(44\|5\) /d; /^gl_test: all: /d; s/(case=7 /(case=1 /' "$RG" >"$WORK/one.log"
check gl_test-one-case 0 'VERDICT gl_test PASS' '5 0 0' gl_test "$WORK/one.log"
sed 's/^gl_test: case 1 uniform: PASS/gl_test: case 1 uniform: SKIP (why)/' "$WORK/one.log" >"$WORK/one-skip.log"
check gl_test-one-skip 1 'VERDICT gl_test FAIL (1 of 5)' '4 0 1' gl_test "$WORK/one-skip.log"
sed 's/^gl_test: case 5 scissor: PASS/gl_test: case 5 scissor: FAIL/; s/all: 0 of 2 cases failed (2 passed/all: 1 of 2 cases failed (1 passed/; s/^gl_test: OK (rc=0)/gl_test: FAILED (rc=1)/' "$RG" >"$WORK/gt-fail.log"
check gl_test-a-case-fails 1 'VERDICT gl_test FAIL (3 of 5)' '3 0 3' gl_test "$WORK/gt-fail.log"
sed 's/all: 0 of 2 cases failed (2 passed/all: 0 of 0 cases failed (0 passed/' "$RG" >"$WORK/gt-none.log"
check gl_test-no-case-ran 1 'VERDICT gl_test FAIL (1 of 5)' '4 0 1' gl_test "$WORK/gt-none.log"
# a hang: the feeder stops, WDT0 resets, no end
{ sed '/^gl_test: case 5 /,$d' "$RG"; echo 't6: feeding stopped at 40000 ms after 40 feeds (no progress): WDT0 resets the SoC within 22369 ms'; } >"$WORK/gt-hang.log"
check gl_test-hang 1 'VERDICT gl_test FAIL (4 of 5)' '2 3 1' gl_test "$WORK/gt-hang.log"
# ended, but without the board's reset line
sed '/PSCI SYSTEM_RESET/d' "$RM" >"$WORK/gm-noend.log"
check glmark2-no-reset-line 1 'VERDICT glmark2 FAIL (1 of 5)' '4 1 0' glmark2 "$WORK/gm-noend.log"
# a scene's frame line is not there
sed '0,/^glmark2-frame: /{/^glmark2-frame: /d}' "$RM" >"$WORK/gm-frame.log"
check glmark2-frame-line-missing 1 'VERDICT glmark2 FAIL (1 of 5)' '4 0 1' glmark2 "$WORK/gm-frame.log"
sed 's/ 2 scenes ran, 0 failed,/ 1 scenes ran, 1 failed,/; s/^glmark2: PASS/glmark2: FAIL rc=-5/' "$RM" >"$WORK/gm-fail.log"
check glmark2-a-scene-fails 1 'VERDICT glmark2 FAIL (2 of 5)' '3 0 2' glmark2 "$WORK/gm-fail.log"
sed 's/GPU resets 0/GPU resets 1/; s/^glmark2: PASS/glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run/' "$RM" >"$WORK/gm-reset.log"
check glmark2-gpu-reset 1 'VERDICT glmark2 FAIL (2 of 5)' '3 0 2' glmark2 "$WORK/gm-reset.log"

if [ "$fails" -eq 0 ]; then
	echo "t6-verdict-test: $runs ok"
	exit 0
fi
echo "t6-verdict-test: $fails of $runs FAILED"
exit 1
