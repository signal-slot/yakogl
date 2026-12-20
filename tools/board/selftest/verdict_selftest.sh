#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# verdict_selftest.sh - tools/board.sh without a board: the verdict and the
# records: the copies' redaction, a single case, the build ids, recorded
# captures and records replayed through the verdict, tally and diff against
# what the old runners printed (tools/testdata/old-runner-outputs.txt).
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: verdict
# gate-row: run: no_board_env tools/board/selftest/verdict_selftest.sh
#
#   tools/board/selftest/verdict_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "verdict_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

BO=1 # the checks from here load board.sh functions: bash only

# the record: finish's redact_run on a pi5 run directory (the console path,
# the bridge, the host names, the addresses; INDEX.txt is written after it)
evalb "$(bsrc | sed -n '/^redact_run() {/,/^}/p; /^redact_dir() {/,/^}/p; /^redact_words() {/,/^}/p; /^uart_is_bridge() /p')"
mkdir -p "$S/redact5" "$S/redact4"
printf '%s\n' "12:00:00 console /dev/ttyFAKE5 by-id /dev/serial/by-id/usb-fake-if00" "12:00:00 pi5-fake.example login: raspi5fake" \
    "12:00:00 eth0: 10.20.30.40 up" "12:00:00 relay pi5-bridge.example:40005 and pi5-bridge.example" > "$S/redact5/console.txt"
cp "$S/redact5/console.txt" "$S/redact4/console.txt"
BOARD=pi5 BOARD_UART=/dev/serial/by-id/usb-fake-if00 UART_REAL=/dev/ttyFAKE5 BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact5"
check "pi5 record redaction: the UART path and the device it resolves to are <BOARD_UART>, host names <board-host>, the address 192.0.2.1" \
    eval '[ "$(head -3 "$S/redact5/console.txt" | tr "\n" "|")" = "12:00:00 console <BOARD_UART> by-id <BOARD_UART>|12:00:00 <board-host> login: <board-host>|12:00:00 eth0: 192.0.2.1 up|" ]'
BOARD=pi5 BOARD_UART=pi5-bridge.example:40005 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact5"
check "pi5 record redaction, BOARD_UART a bridge: host:port <BOARD_UART>, the bridge's host alone <uart-bridge>" \
    eval '[ "$(sed -n 4p "$S/redact5/console.txt")" = "12:00:00 relay <BOARD_UART> and <uart-bridge>" ]'
BOARD=pi4 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact4"
check "pi4 record redaction as before: host names and addresses, the UART path kept" \
    eval '[ "$(head -3 "$S/redact4/console.txt" | tr "\n" "|")" = "12:00:00 console /dev/ttyFAKE5 by-id /dev/serial/by-id/usb-fake-if00|12:00:00 <board-host> login: <board-host>|12:00:00 eth0: 192.0.2.1 up|" ]'
BOARD=pi4

BO=0

echo "== 2b. the copies' redaction (board.sh's own redact_dir, read from its source)"
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^redact_dir() {/,/^}/p')"
mkdir -p "$S/red"
printf '%s\n' 'DHCP client bound to address 10.11.12.13 (785 ms)' \
    'TFTP from server 10.11.12.1; our IP address is 10.11.12.13' 'verdin-imx8mp-00000000 login:' \
    'eth0 aa:bb:cc:dd:ee:0f up' 'twice 172.16.0.9 172.16.0.9' 'keep 192.0.2.7, U-Boot 2024.04 and pi4' > "$S/red/console.txt"
printf 'raw\0bytes 10.11.12.13\0\n' > "$S/red/console.raw"
printf '%s\n' 'DHCP client bound to address 192.0.2.1 (785 ms)' \
    'TFTP from server 192.0.2.2; our IP address is 192.0.2.1' '<board-host> login:' \
    'eth0 02:00:00:00:00:01 up' 'twice 192.0.2.3 192.0.2.3' 'keep 192.0.2.7, U-Boot 2024.04 and pi4' > "$S/red-want.txt"
redact_dir "$S/red" verdin-imx8mp-00000000 pi4
same "IPv4 -> 192.0.2.n per address, MAC, host name (>= 6 characters, whole word); 192.0.2.x, versions and 'pi4' kept" \
    "$S/red-want.txt" "$S/red/console.txt"
check "the binary capture is redacted too, NULs kept" eval '[ "$(tr -dc "\\000" < "$S/red/console.raw" | wc -c)" = 2 ] && grep -aq "192.0.2.1" "$S/red/console.raw"'
# PowerVR's GPU ID (BVNC) has an address's shape: a dotted number with a part
# above 255 is kept anywhere, and the one right after BVNC / GPU ID is kept
# whatever its parts; any other address, on another line or on the same one,
# is still rewritten, and so is an address one space after another
mkdir -p "$S/red-gpuid"
printf '%s\n' 'pvr: BVNC 36.53.104.796 on rgx' 'GPU ID: 33.15.11.3' 'bvnc=4.40.2.51 ok' \
    'bound to 198.51.100.3 198.51.100.5' 'BVNC 33.15.11.3 via 198.51.100.4' 'version 300.1.2.3 kept' \
    'no context 33.15.11.3' > "$S/red-gpuid/console.txt"
printf '%s\n' 'pvr: BVNC 36.53.104.796 on rgx' 'GPU ID: 33.15.11.3' 'bvnc=4.40.2.51 ok' \
    'bound to 192.0.2.1 192.0.2.2' 'BVNC 33.15.11.3 via 192.0.2.3' 'version 300.1.2.3 kept' \
    'no context 192.0.2.4' > "$S/red-gpuid-want.txt"
redact_dir "$S/red-gpuid"
same "GPU ID (BVNC) kept: a part above 255, or right after BVNC / GPU ID; every other address rewritten, on its line too" \
    "$S/red-gpuid-want.txt" "$S/red-gpuid/console.txt"

BO=0

echo "== 2b1. one gl_test case run alone is a result (board.sh single_case)"
# gl_test_run's start line names the case: N >= 0 and not 7 is one case, whose
# own PASS/FAIL/TIMEOUT line is the verdict; the set (7) and a list (-1) are not
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^plain() /p;/^single_case() {/,/^}/p')"
sc_con() { printf '11:39:10 gl_test: start (case=%s pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n' "$1"; shift; printf '11:39:10 %s\n' "$@"; }
sc_con 176 "gl_test: case 176 mapbuf: PASS" "gl_test: OK (rc=0)" > "$S/sc-pass.txt"
sc_con 176 "gl_test: case 176 mapbuf: FAIL" "gl_test: FAILED (rc=-1)" > "$S/sc-fail.txt"
sc_con 25 "gl_test: case 25 stress: TIMEOUT" > "$S/sc-timeout.txt"
sc_con 7 "gl_test: case 1 uniform: PASS" > "$S/sc-setdied.txt"
sc_con -1 "gl_test: case 5 scissor: PASS" > "$S/sc-list.txt"
sc_con 176 "gl_test: case 17 ctx2: PASS" > "$S/sc-other.txt"
sc_con 59 "gl_test: case 59 clear: SKIP (no)" > "$S/sc-skip.txt"
check "single_case: PASS is 'pass 176', FAIL and TIMEOUT are fail" \
    eval '[ "$(single_case "$S/sc-pass.txt")" = "pass 176" ] && [ "$(single_case "$S/sc-fail.txt")" = "fail 176" ] &&
          [ "$(single_case "$S/sc-timeout.txt")" = "fail 25" ]'
# every occurrence is read (v3d_gl_test's frozen record replays the live
# lines): a FAIL anywhere is fail, whichever copy comes last
sc_con 169 "gl_test: case 169 dstex: FAIL" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-failpass.txt"
sc_con 169 "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: FAIL" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-passfail.txt"
sc_con 169 "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-passpass.txt"
check "single_case: a live FAIL and a replayed PASS, and the inverse, are fail; PASS twice is pass" \
    eval '[ "$(single_case "$S/sc-failpass.txt")" = "fail 169" ] && [ "$(single_case "$S/sc-passfail.txt")" = "fail 169" ] &&
          [ "$(single_case "$S/sc-passpass.txt")" = "pass 169" ]'
check "single_case: the set that died after case 1, a list run, another case's line, a SKIP, no console: no result" \
    eval '[ -z "$(single_case "$S/sc-setdied.txt")" ] && [ -z "$(single_case "$S/sc-list.txt")" ] &&
          [ -z "$(single_case "$S/sc-other.txt")" ] && [ -z "$(single_case "$S/sc-skip.txt")" ] && [ -z "$(single_case "$S/none")" ]'
# through board.sh's own verdict: a Pi 4 tryboot run that ended (v3d_gl_test's record end line)
for v in pass fail; do
    d="$S/scrun-$v/20261004-1200-c176-0123abcd"
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=c176\nprobe=0\nback=1\nt_reboot=100\nt_back=200\n' > "$d/meta.txt"
    { cat "$S/sc-$v.txt"; echo "11:39:11 v3d_gl_test RECORD end, build 0123abcd"; } > "$d/console.txt"
done
check "board.sh tally: a single case's PASS is verdict done, its FAIL verdict failed, both result=legacy:gl_test_case" \
    eval 'says pi4 "$S/scrun-pass/20261004-1200-c176-0123abcd" "rc=0 verdict=done .*result=legacy:gl_test_case" &&
          says pi4 "$S/scrun-fail/20261004-1200-c176-0123abcd" "rc=4 verdict=failed .*result=legacy:gl_test_case"'
# the one verdict rule for a set or list (board.sh gl_test_set_verdict): any
# failed or timed-out case is failed; every case passed is done
evalb "$(bsrc | sed -n '/^gl_test_set_verdict() {/,/^}/p')"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)\n' > "$S/set-pass.txt"
printf '10:00:01 gl_test: all: 1 of 40 cases failed (39 passed; 0 timed out; first failure case 48 at index 31)\n' > "$S/set-fail.txt"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (39 passed; 1 timed out; first failure case -1 at index -1)\n' > "$S/set-timeout.txt"
check "gl_test_set_verdict: 0 failed is done; 1 failed, or 1 timed out alone, is failed; no all: line is done (the result kind decides)" \
    eval '[ "$(gl_test_set_verdict "$S/set-pass.txt")" = done ] && [ "$(gl_test_set_verdict "$S/set-fail.txt")" = failed ] &&
          [ "$(gl_test_set_verdict "$S/set-timeout.txt")" = failed ] && [ "$(gl_test_set_verdict "$S/none")" = done ]'
BO=0

echo "== 2b2. the i.MX8MP crash route's readiness (board.sh imx8mp_kexec_ready)"
# what the fixed waits stood for, read from the board: systemd settled, the M7
# offline, no jump in progress, no client, the crash window; the uptime is not
# a gate (a board 12 s up whose boot has finished is ready)
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^imx8mp_kexec_ready() {/,/^}/p')"
footprint=1000
check "imx8mp readiness: settled at uptime 12 s is ready (no 180 s floor); 'degraded' too" \
    eval 'imx8mp_kexec_ready running 12.31 offline 0 0 268435456 0 && imx8mp_kexec_ready degraded 12.31 offline 0 0 268435456 0'
check "imx8mp readiness refuses: systemd starting, the M7 running, a jump loaded or running, a client, a small or absent crash window" \
    eval '! imx8mp_kexec_ready starting 999.0 offline 0 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 running 0 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 268435456 1 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 1 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 1 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 999 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 "" 0 >/dev/null &&
          [ "$(imx8mp_kexec_ready starting 1 offline 0 0 268435456 0)" = "systemd is '\''starting'\'', not settled (is-system-running)" ]'
out=$(BOARD_BOOT=kexec-dev dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp kexec-dev dry run: one readiness read, no uptime floor, no wait on the staged image's age" \
    eval 'hs "$out" | grep -q "systemctl is-system-running --wait" && hs "$out" | grep -q "kexec_crash_loaded" &&
          ! hs "$out" | grep -q "older than 200\|stat -c %Y"'
BO=0

echo "== 2c. the image's build id and the build line it printed (board.sh's own functions)"
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^plain() /p;/^image_build() {/,/^}/p;/^boot_build() {/,/^}/p')"
mkdir -p "$S/bd/zephyr"
cp "$S/img/am62p.bin" "$S/bd/zephyr/zephyr.bin"
printf 'build x: phony\n  DEFINES = -DYAKOGL_SAMPLE_TREE=\\"71145c16\\" -DYAKOGL_SAMPLE_TABLE=\\"1449eb0f\\"\n' > "$S/bd/build.ninja"
check "image_build: the ids of the build.ninja beside the image" \
    eval '[ "$(image_build "$S/bd/zephyr/zephyr.bin")" = "YAKOGL_SAMPLE_TABLE=1449eb0f YAKOGL_SAMPLE_TREE=71145c16" ]'
check "image_build: a <NAME>_BUILD string define is the id (the NanoPC-T6's dEQP image), no other define" \
    eval '[ "$(image_build "$S/bd-t6/zephyr/zephyr.bin")" = "T6_DEQP_BUILD=v0.1.0-7-g0123abcd" ]'
check "image_build without a build.ninja: absent with the reason, never empty" \
    eval '[ "$(image_build "$S/img/am62p.bin")" = "absent (no build id in a build.ninja beside the image)" ]'
check "boot_build: the line a real capture printed at boot" \
    eval 'boot_build "$TD/am62p-netboot-rtiproof-20261003.uart.ts" | grep -q "sample: build tree=[0-9a-f]\{8\} table="'
# the Pi 4 firmware's last line has no newline, so the first Zephyr line (the
# board layer's PRE_KERNEL_2 build line) arrives glued to it (the common set's
# Pi 4 consoles, 2026-10-04); a printf format in the console is no build line
printf '08:12:29 MESS:00:00:06.208753:0: uart: Baud rate change done...\n08:12:29 MESS:00:00:06.210776:0:sample: build tree=abcdef12 table=12345678\n08:12:29 board: watchdog armed\n' > "$S/glued.txt"
printf '08:12:29 sample: build tree=%%s table=%%s\n08:12:29 slint: frame 1 (build + default state): rc 0, ok\n' > "$S/fmt.txt"
check "boot_build: a build line glued to the firmware's last line is found; a format string or '(build + ...' is not one" \
    eval '[ "$(boot_build "$S/glued.txt")" = "sample: build tree=abcdef12 table=12345678" ] &&
          [ "$(boot_build "$S/fmt.txt")" = "absent (the console has no build line)" ]'
# The AM62P's GPU recoveries (pvr_resets, driver/rust/src/gpu/pvr/render.rs): the
# run-end summary first (its N, not the raw counter C), else the HWR lines' last B
# minus the first A (one line may cover several recoveries), else 0 only for a run
# that reached its own end, absent for one cut short
evalb "$(bsrc | sed -n '/^legacy_result() {/,/^}/p;/^pvr_resets() {/,/^}/p;/^ytools() {/,/^}/p')"
LEGACY_RE='^(deqp: summary: |gl_test: all: )'
END_GT='09:00:09 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)'
printf '09:00:01 E: render: HWR during fence 46999 (counter 0 -> 2)\n%s\n' "$END_GT" > "$S/hwr2.txt"
printf '09:00:01 E: render: HWR during fence 100 (counter 0 -> 1)\n09:00:08 I: render freelists: 3 grow requests, 2 served, 1 unserved, 2072 KiB taken on demand; GPU recoveries 3 (HWR counter 3)\n%s\n' "$END_GT" > "$S/hwrsum.txt"
printf '09:00:01 E: render: HWR during fence 7 (counter 4 -> 5)\n09:00:02 E: render: HWR during fence 9 (counter 5 -> 6)\n' > "$S/hwrbase.txt"
printf '09:00:08 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 2 (HWR counter 5)\n' > "$S/sumbase.txt"
printf '09:00:01 glmark2: window 800x600\n09:00:20 W: rti_arm: the sample stopped saying it is alive; the RTI resets the SoC\n' > "$S/cut.txt"
printf '09:00:01 glmark2: window 800x600\n09:00:02 *** ZEPHYR FATAL ERROR 0: CPU exception\n' > "$S/fatal.txt"
check "AM62P resets: a 'counter 0 -> 2' line reads 2 (one line, two recoveries)" eval '[ "$(pvr_resets "$S/hwr2.txt")" = 2 ]'
check "AM62P resets: the run-end summary wins over an earlier counter line (3, not 1)" eval '[ "$(pvr_resets "$S/hwrsum.txt")" = 3 ]'
check "AM62P resets: a counter that started above 0 counts from its start (4 -> 6: 2), the summary's N not its C (2, not 5)" \
    eval '[ "$(pvr_resets "$S/hwrbase.txt")" = 2 ] && [ "$(pvr_resets "$S/sumbase.txt")" = 2 ]'
check "AM62P resets: 0 only for a run that reached its end; cut short or fatal is absent" \
    eval 'printf "%s\n" "$END_GT" > "$S/end.txt"; [ "$(pvr_resets "$S/end.txt")" = 0 ] &&
          [ "$(pvr_resets "$S/cut.txt")" = absent ] && [ "$(pvr_resets "$S/fatal.txt")" = absent ] && [ "$(pvr_resets "$S/none")" = absent ]'
# The Armadillo-X2's GC7000UL recoveries (x2_resets, driver/src/vivante/gc_render.c):
# one "recovering the GPU (" line per recovery, counted only from a console that
# shows the GPU's bring-up; without one the count is unread, never 0 or absent
evalb "$(bsrc | sed -n '/^plain() {/p;/^x2_resets() {/,/^}/p')"
X2_UP='07:48:16 I: GC7000 bring-up milestone 1 complete (Rust; core clock 800000000 Hz, carveout 0x80000000+128M)'
X2_REC1='07:48:16 E: recovering the GPU (fence timeout): fences 2690..2690 abandoned, 2689 already done'
X2_REC2='07:48:16 E: recover: GPU reset and re-initialised (reset 1); fences through 2690 report a lost context'
X2_SUM='07:48:16 deqp: summary: 189 cases begun, 189 with a result, 0 without'
printf '%s\n' "$X2_UP" "$X2_REC1" "$X2_REC2" "$X2_REC1" "$X2_REC2" "$X2_SUM" > "$S/x2rec2.txt"
printf '%s\n' "$X2_UP" "$X2_SUM" > "$S/x2rec0.txt"
printf '%s\n' "$X2_REC1" "$X2_REC2" "$X2_SUM" > "$S/x2late.txt"
printf '\0\0\0\0' > "$S/x2nul.txt"
check "x2 resets: two recoveries read 2 (the start line, not the 'recover:' end line, is counted)" eval '[ "$(x2_resets "$S/x2rec2.txt")" = 2 ]'
check "x2 resets: a console from the bring-up with no recovery reads 0" eval '[ "$(x2_resets "$S/x2rec0.txt")" = 0 ]'
check "x2 resets: no console, a NUL-only one, or one without the bring-up line is unread (never 0)" \
    eval '[ "$(x2_resets "$S/none")" = unread ] && [ "$(x2_resets "$S/x2nul.txt")" = unread ] && [ "$(x2_resets "$S/x2late.txt")" = unread ]'
check "boot_build: absent when the console has none, and without a console" \
    eval '[ "$(boot_build "$TD/pi4-tryboot-TF-29460f96.console.txt")" = "absent (the console has no build line)" ] &&
          boot_build "$S/none" | grep -q "^absent (no console"'

# ---- the replays ------------------------------------------------------------------

BO=0

echo "== 3a. AM62P U-Boot captures: board.sh's verdict against the old phase scan and probe rule"
while read -r cap token probe <&3; do
    if [ "$probe" = 1 ]; then d="$S/am62p/20261003-1200-$cap-probe"; else d="$S/am62p/20261003-1200-$cap-0123abcd"; fi
    mkrun "$d" board=am62p boot=uboot-tftp "name=$cap" "token=$token" "probe=$probe" back=1 t_reboot=100 t_back=170
    cp "$TD/am62p-netboot-$cap-20261003.uart.ts" "$d/console.ts"
    oldline=$(python3 "$HERE/am62p_netboot_uart.py" scan "$d/console.ts" --token "$token")
    old=$(hs " $oldline" | field verdict)
    new=$("$B" am62p tally "$d" | head -1)
    rcn=$(hs "$new" | field rc)
    if [ "$probe" = 1 ]; then
        # the old AM62P runner's probe rule (its "run|probe" step 9): the probe
        # passes (rc 0) only on fetch_failed with the DHCP and "File not found" lines
        oldrc=4
        if [ "$old" = fetch_failed ] && grep -aq 'DHCP client bound' "$d/console.ts" && grep -aq 'File not found' "$d/console.ts"; then oldrc=0; fi
        check "$cap: old verdict=$old rc=$oldrc; new boot_verdict=$(hs "$new" | field boot_verdict) verdict=$(hs "$new" | field verdict) rc=$rcn" \
            eval '[ "$(hs "$new" | field boot_verdict)" = "$old" ] && [ "$rcn" = "$oldrc" ] && [ "$(hs "$new" | field verdict)" = probe_ok ]'
    else
        # the boot verdict is the old runner's; the run's verdict is not: both
        # captures end "gl_test: all: 1 of 38 cases failed", which the old
        # runner called done and the one verdict rule (gl_test_set_verdict,
        # 2026-10-04) calls failed, as the i.MX8MP's CASE record of a set does
        check "$cap: old verdict=$old; new boot_verdict=$(hs "$new" | field boot_verdict), verdict=$(hs "$new" | field verdict) (1 of 38 failed) result=$(hs "$new" | field result) rc=$rcn" \
            eval '[ "$(hs "$new" | field boot_verdict)" = "$old" ] && [ "$old" = done ] && [ "$(hs "$new" | field verdict)" = failed ] &&
                  [ "$rcn" = 4 ] && [ "$(hs "$new" | field result)" = legacy:gl_test_all ]'
    fi
    echo "        old: $(printf "%s" "$oldline" | cut -c1-110)..."
    echo "        new: $new"
done 3<<'CAPS'
rtiproof rtiproof-691c3e985b1f068d-1791013366 0
selfarm selfarmC-f047d34c0b11cb05-1791013634 0
probe probe-none-1791009398 1
CAPS

# the same captures through the eMMC route: U-Boot's ext4load line in place of
# the TFTP lines (the rest of each capture unchanged)
d="$S/am62pm/20261003-1200-selfarm-0123abcd"
mkrun "$d" board=am62p boot=uboot-mmc name=selfarm token=selfarmC-f047d34c0b11cb05-1791013634 probe=0 back=1 t_reboot=100 t_back=170
# (lines 55-72: the network bring-up, DHCP and TFTP between "cleared" and the byte count)
sed -E '55,72d; s/ Bytes transferred = ([0-9]+) .*/ \1 bytes read in 360 ms (43 MiB\/s)/' \
    "$TD/am62p-netboot-selfarm-20261003.uart.ts" > "$d/console.ts"
check "am62p uboot-mmc, the selfarm capture with ext4load's line: boot_verdict done, verdict failed (1 of 38), as over TFTP" \
    eval 'grep -q " 16234368 bytes read in " "$d/console.ts" && ! grep -q "TFTP from" "$d/console.ts" &&
          says am62p "$d" "rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all"'
d="$S/am62pm/20261003-1200-probe-probe"
mkrun "$d" board=am62p boot=uboot-mmc name=probe token=probe-none-1791009398 probe=1 back=1 t_reboot=100 t_back=170
sed -E '55,73d; s/yakogl-netboot: fetch failed, booting Linux/yakogl-netboot: mmc load failed, booting Linux/' \
    "$TD/am62p-netboot-probe-20261003.uart.ts" > "$d/console.ts"
check "am62p uboot-mmc probe: U-Boot's 'mmc load failed' line -> boot_verdict load_failed, probe_ok rc 0" \
    eval 'grep -q "mmc load failed" "$d/console.ts" && ! grep -q "DHCP client" "$d/console.ts" &&
          says am62p "$d" "rc=0 verdict=probe_ok boot=uboot-mmc row boot_verdict=load_failed"'
sed -i 's/mmc load failed/fetch failed/' "$d/console.ts"
check "am62p uboot-mmc probe without the 'mmc load failed' line: probe_failed (TFTP's line is not evidence for the eMMC)" \
    says am62p "$d" "verdict=probe_failed"
d="$S/imxm/20261003-1200-m1-0123abcd"
mkrun "$d" board=imx8mp boot=uboot-mmc name=m1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"
check "imx8mp uboot-mmc: an APP pass record after the cycle -> done, a row, boot_verdict cycled, no tftp field" \
    eval 'says imx8mp "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP" && ! says imx8mp "$d" "tftp="'
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "imx8mp uboot-mmc: the record still the cleared one -> no_record rc 4" says imx8mp "$d" "rc=4 verdict=no_record"
mkrun "$d" board=imx8mp boot=uboot-mmc name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp uboot-mmc probe: back, the one-shot cleared, the record untouched -> probe_ok rc 0" says imx8mp "$d" "rc=0 verdict=probe_ok"
mkrun "$d" board=imx8mp boot=uboot-mmc name=probe probe=1 back=1 rc_cycle=6 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp uboot-mmc probe: yako_once still set after the cycle (the hook never ran) -> not ok, rc 6" \
    says imx8mp "$d" "rc=6 verdict=probe_failed"
# the Verdin iMX95: the same verdicts from the BBM record (bbm.txt), and from
# the console's yk-record lines when the kernel had no raw interface
d="$S/imx95/20261121-1200-v1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc name=v1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 uboot-mmc: an APP pass record in bbm.txt -> done, a row, boot_verdict cycled, the record shown, uptime" \
    eval 'says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP resets=absent record=594b0201,00000001,00000078,00000007 " &&
          says imx95 "$d" " uptime=40s"'
check "imx95: the i.MX8MP's snvs.txt is not the record (an APP pass there, bbm.txt cleared -> no_record)" \
    eval 'echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"; echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt";
          says imx95 "$d" "rc=4 verdict=no_record"'
echo "594b0201 00000002 00000001 00000000" > "$d/bbm.txt"
check "imx95 uboot-mmc: an APP fail record -> failed rc 4" says imx95 "$d" "rc=4 verdict=failed"
rm -f "$d/bbm.txt" "$d/snvs.txt"
check "imx95 uboot-mmc: no record read and no console -> no_record rc 4" says imx95 "$d" "rc=4 verdict=no_record"
printf '%s\n' "12:00:01 verdin_imx95: WDOG3 armed: CS 0x00002120" "12:00:09 yk-record: 594b0201 00000001 00000078 00000007" > "$d/console.txt"
mkrun "$d" board=imx95 boot=uboot-mmc name=v1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000" "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface"
check "imx95 uboot-mmc without the raw interface: the console's yk-record line -> done" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP"
d="$S/imx95/20261121-1200-probe-probe"
mkrun "$d" board=imx95 boot=uboot-mmc name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt"
check "imx95 uboot-mmc probe: back, the one-shot cleared, the record untouched -> probe_ok rc 0" says imx95 "$d" "rc=0 verdict=probe_ok"
d="$S/imx95/20261121-1200-t1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-tftp name=t1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "1791000000.000 tftp: done peer=x file=yakogl/t1.bin bytes=4194304 sha256=0 seconds=1.500 mib_per_s=2.7" > "$d/tftp.txt"
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 uboot-tftp: fetched (the server's log) and an APP pass -> done, tftp=done:4194304B/1.500s" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-tftp row boot_verdict=fetched result=record:APP .* tftp=done:4194304B/1.500s uptime=40s"

# the iMX95 typed one-shot (route=typed): tools/imx95_uboot_console.py's scan of
# console.ts is boot_verdict; the record is bbm.txt or the console's yk-record:
# lines; a glmark2 run (end_re) needs its score line too
mkts() { # mkts FILE LINE...: console.ts rows "<unix time> <line>", one second apart; @PRE95, @GO95 and @END95 stand for their lines
    local f=$1 t=1795000000 x
    shift
    : > "$f"
    for x in "$@"; do
        case "$x" in
        @PRE95) mkts_rows "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Hit any key to stop autoboot:  0 ' 'Verdin iMX95 # if ext4size mmc 0:2 /var/yakogl/once-x.bin' ;;
        @GO95) mkts_rows 'vi95z: loaded 400000' 'md5 for d0000000 ... d03fffff ==> 0123456789abcdef0123456789abcdef' \
            'Verdin iMX95 # echo vi95z: go 0xd0000000; dcache off; icache flush; go 0xd0000000' 'vi95z: go 0xd0000000' \
            'verdin_imx95: WDOG3 armed: CS 0x00002900 -> 0x000021a1 (on), TOVAL 0x400 -> 0xea60, 60 s' '*** Booting Zephyr OS build v4.0 ***' ;;
        @END95) mkts_rows 'verdin_imx95: done: PSCI SYSTEM_RESET at 15677 ms' "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Starting kernel ...' ;;
        *) mkts_rows "$x" ;;
        esac
    done
}
mkts_rows() { # the rows of the mkts call running: mkts_rows LINE...
    local x
    for x in "$@"; do echo "$t.000 $x" >> "$f"; t=$((t + 1)); done
}
SPL95='U-Boot SPL 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
UB95='U-Boot 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
d="$S/imx95/20261128-1200-o1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
mkts "$d/console.ts" @PRE95 @GO95 'gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)' @END95
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 typed: go, armed, the image's end, Linux from a new cycle, an APP pass in bbm.txt -> done, boot_verdict done, uptime" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP .* uptime=40s"
rm -f "$d/bbm.txt"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface"
mkts "$d/console.ts" @PRE95 @GO95 'yk-record: 594b0201 00000001 00000078 00000007' @END95
python3 -I -c 'import sys,time
for r in open(sys.argv[1]):
    t, _, x = r.rstrip("\n").partition(" ")
    print(time.strftime("%H:%M:%S", time.localtime(int(float(t)))), x)' "$d/console.ts" > "$d/console.txt"
check "imx95 typed, no raw interface: the console's yk-record line -> done" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP"
mkts "$d/console.ts" @PRE95 'vi95z: refused: /var/yakogl/once-x.bin missing, 0x20000000 bytes or more, or not loaded' 'Starting kernel ...'
: > "$d/console.txt"
check "imx95 typed: U-Boot's load line refused -> refused rc 4" says imx95 "$d" "rc=4 verdict=refused boot=uboot-mmc row boot_verdict=refused"
mkts "$d/console.ts" "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Starting kernel ...'
check "imx95 typed: the prompt never caught -> no_prompt rc 4" says imx95 "$d" "rc=4 verdict=no_prompt"
mkts "$d/console.ts" @PRE95 @GO95 "$SPL95" "$UB95" 'Starting kernel ...'
check "imx95 typed: a new cycle after go without the image's end -> watchdog_reset rc 4" says imx95 "$d" "rc=4 verdict=watchdog_reset"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=0 rc_cycle=5 t_reboot=100 t_back=2000 "rec0=00000000 00000000 00000000 00000000"
check "imx95 typed: Linux never answered ssh -> no_answer rc 5" says imx95 "$d" "rc=5 verdict=no_answer"
d="$S/imx95/20261128-1200-gm1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=gm1 probe=0 back=1 up=40 t_reboot=100 t_back=1600 "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface" "end_re=glmark2: score [0-9]+: "
mkts "$d/console.ts" @PRE95 @GO95 @END95
check "imx95 typed glmark2: the image ended without its score line -> no_result rc 4" says imx95 "$d" "rc=4 verdict=no_result boot=uboot-mmc row boot_verdict=no_result"
mkts "$d/console.ts" @PRE95 @GO95 'glmark2: score 195: 33 scenes, 0 failed' 'yk-record: 594b0201 00000001 00000078 00000007' @END95
python3 -I -c 'import sys,time
for r in open(sys.argv[1]):
    t, _, x = r.rstrip("\n").partition(" ")
    print(time.strftime("%H:%M:%S", time.localtime(int(float(t)))), x)' "$d/console.ts" > "$d/console.txt"
check "imx95 typed glmark2: the score line and a pass record -> done" says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done"
d="$S/imx95/20261128-1200-probe-probe"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=probe probe=1 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
mkts "$d/console.ts" @PRE95 'vi95z: refused: /var/yakogl/once-x.bin missing, 0x20000000 bytes or more, or not loaded' 'Starting kernel ...'
echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt"
check "imx95 typed probe: the missing file refused at the prompt, Linux back, the record untouched -> probe_ok rc 0" says imx95 "$d" "rc=0 verdict=probe_ok"
mkts "$d/console.ts" "$SPL95" "$UB95" 'Starting kernel ...'
check "imx95 typed probe: the prompt never caught -> probe_failed rc 4" says imx95 "$d" "rc=4 verdict=probe_failed"

# a live run derives console.txt from the bridge's console.ts (board.sh's own console_from_ts)
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^console_from_ts() {/,/^}/p')"
RD="$S/am62p/20261003-1200-rtiproof-0123abcd"
console_from_ts
check "console_from_ts: one 'HH:MM:SS line' per console.ts row, the verdict unchanged with it" \
    eval '[ "$(wc -l < "$RD/console.txt")" = "$(wc -l < "$RD/console.ts")" ] &&
          grep -qE "^[0-9]{2}:[0-9]{2}:[0-9]{2} gl_test: all: 1 of 38" "$RD/console.txt" &&
          says am62p "$RD" "rc=4 verdict=failed .*result=legacy:gl_test_all"'

BO=0

echo "== 3b. i.MX8MP SNVS records: board.sh's verdict against the old netboot runner's (old-runner-outputs.txt)"
gold "imx8mp netboot runner: verdict <w0..w3>" > "$S/gold-verdict.txt"
i=0
while read -r w0 w1 w2 w3 ov orc; do
    i=$((i + 1))
    old="$ov $orc"
    for boot in uboot-tftp kexec-dev; do
        d="$S/imx/$boot/20261003-1200-r$i-0123abcd"
        mkrun "$d" board=imx8mp "boot=$boot" "name=r$i" probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 \
            "rec0=00000000 00000000 00000000 00000000"
        echo "$w0 $w1 $w2 $w3" > "$d/snvs.txt"
        echo "1791000000.000 tftp: done peer=192.0.2.3:1024 file=yakogl/r$i.bin bytes=1048576 sha256=0 seconds=0.900 mib_per_s=1.1" > "$d/tftp.txt"
        new=$(BOARD_BOOT=$boot "$B" imx8mp tally "$d" | head -1)
        check "$boot $w0 $w1 $w2 $w3: old '$old'; new verdict=$(hs "$new" | field verdict) rc=$(hs "$new" | field rc)" \
            eval '[ "verdict=$(hs "$new" | field verdict) rc=$(hs "$new" | field rc)" = "$old" ]'
        [ "$i" = 3 ] && echo "        new: $new"
    done
done < "$S/gold-verdict.txt"
check "kexec-dev says DEV and never a row" grep -q " DEV .*never a row" <<HS
$new
HS
# the Armadillo-X2: the same record (w3 is not stored there: 00000000), kexec-dev only
d="$S/x2/20261106-1200-app-0123abcd"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"
check "x2 kexec-dev: an APP pass record after the jump -> done, DEV, boot_verdict complete" \
    says x2 "$d" "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:APP .*never a row"
check "x2 kexec-dev: no console -> resets=unread (the record has no reset field), never absent or 0" \
    eval 'says x2 "$d" "rc=0 verdict=done .* resets=unread " && ! says x2 "$d" " resets=absent " && ! says x2 "$d" " resets=0 "'
printf '%s\n' "$X2_UP" "$X2_REC1" "$X2_REC2" > "$d/console.txt"
check "x2 kexec-dev: a pass record and a console with one GC7000UL recovery -> done_with_resets resets=1 rc 4" \
    says x2 "$d" "rc=4 verdict=done_with_resets .* resets=1 "
printf '%s\n' "$X2_UP" > "$d/console.txt"
check "x2 kexec-dev: a pass record and a console from the bring-up with no recovery -> done resets=0" \
    says x2 "$d" "rc=0 verdict=done .* resets=0 "
rm -f "$d/console.txt"
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "x2 kexec-dev: the record still the cleared one, no console -> no_record rc 4" says x2 "$d" "rc=4 verdict=no_record"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)\n' > "$d/console.txt"
check "x2 kexec-dev: no record but the captured console's gl_test set line -> done, result=legacy:gl_test_all" \
    says x2 "$d" "rc=0 verdict=done .*result=legacy:gl_test_all"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
check "x2 kexec-dev: the ping never lost (no jump) -> no_jump rc 4" says x2 "$d" "rc=4 verdict=no_jump"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 lost=3 rc_cycle=5 t_reboot=100
check "x2 kexec-dev: Linux not back -> not_back rc 5" says x2 "$d" "rc=5 verdict=not_back"
# a run refused before its reboot (run_refused, #6838): its exit code and its
# message, never "the board did not come back"; a run that rebooted is not one
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 refused_rc=3 "refused=the board is leased to another run and LOCK_WAIT ran out: holder=other:1"
check "x2 kexec-dev: refused before the jump (refused_rc 3, no t_reboot) -> refused rc 3, the message on its own line, exit code 3" \
    eval 'says x2 "$d" "rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none .*never a row" &&
          says x2 "$d" "^  refused: the board is leased to another run and LOCK_WAIT ran out: holder=other:1$" &&
          { "$B" x2 tally "$d" > /dev/null 2>&1; [ $? = 3 ]; }'
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 refused_rc=2 "refused=no image"
check "x2 kexec-dev: refused with exit code 2 -> refused rc 2" says x2 "$d" "rc=2 verdict=refused "
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 lost=3 rc_cycle=5 t_reboot=100 refused_rc=3 "refused=a later refusal"
check "x2 kexec-dev: a refusal in a run that jumped (t_reboot) is not read: Linux not back stays not_back rc 5" \
    eval 'says x2 "$d" "rc=5 verdict=not_back" && ! says x2 "$d" "refused"'
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0
check "x2 kexec-dev: meta.txt alone, no refusal kept -> not_back rc 5 (unchanged)" says x2 "$d" "rc=5 verdict=not_back"
# the TFTP and boot verdicts the old netboot runner gave without a record (its step 9)
d="$S/imx/x/20261003-1200-nr-0123abcd"
mkrun "$d" board=imx8mp boot=uboot-tftp name=nr probe=0 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp: no TFTP line for the token -> no_request rc 4" says imx8mp "$d" "rc=4 verdict=no_request"
echo "1791000000.000 tftp: done peer=x file=yakogl/nr.bin bytes=10 sha256=0 seconds=0.1 mib_per_s=0" > "$d/tftp.txt"
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "imx8mp: fetched, the record still the cleared one -> no_record rc 4" says imx8mp "$d" "rc=4 verdict=no_record"
mkrun "$d" board=imx8mp boot=uboot-tftp name=nr probe=0 rc_cycle=5 up=4000 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp: the same Linux still up -> no_reboot rc 5" says imx8mp "$d" "rc=5 verdict=no_reboot"
mkrun "$d" board=imx8mp boot=uboot-tftp name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
echo "1791000000.000 tftp: refused peer=x file=yakogl/p.bin cause=not_found" > "$d/tftp.txt"
check "imx8mp probe: not_found and the record untouched -> probe_ok rc 0" says imx8mp "$d" "rc=0 verdict=probe_ok"

echo "== 3c. Pi 4 records (29460f96 full tree): board.sh's verdict against the old tryboot runner's end-line rule"
# what the old runner's END_RE said for each record (complete = end line seen and Linux back)
endsec="pi4 tryboot runner: end line seen (its END_RE on the record): TF XT GT21 TF-without-its-end-lines"
check "old-runner-outputs.txt has the end-line section (4 records)" [ "$(gold "$endsec" | grep -c .)" = 4 ]
for L in TF XT GT21; do
    d="$S/pi4/full/20261003-1300-$L-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=$L" probe=0 back=1 t_reboot=100 t_back=370
    cp "$TD/pi4-tryboot-$L-29460f96.console.txt" "$d/console.txt"
    oldend=$(gold "$endsec" | awk -v l="$L" '$1 == l { print $2 }')
    new=$("$B" pi4 tally "$d" | head -1)
    check "$L: old end line seen=$oldend, Linux back (old runner: complete, rc 0); new verdict=$(hs "$new" | field verdict) result=$(hs "$new" | field result) resets=$(hs "$new" | field resets) rc=$(hs "$new" | field rc)" \
        eval '[ "$oldend" = 1 ] && [ "$(hs "$new" | field verdict)" = done ] && [ "$(hs "$new" | field rc)" = 0 ] && [ "$(hs "$new" | field resets)" = 0 ]'
done
# the same record captured through a serial bridge (BOARD_UART=host:port):
# console.ts rows "<unix time> line", console.txt derived by board.sh's own
# console_from_ts, line for line the device capture's, and the same verdict.
# The rows are made by python3, as console_from_ts reads them: gawk (mktime)
# is not on every gate host, and a missing gawk failed these two checks on
# hosts with only mawk (2026-10-12).
d="$S/pi4/bridge/20261003-1300-GT21-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=GT21 probe=0 back=1 t_reboot=100 t_back=370
python3 - "$TD/pi4-tryboot-GT21-29460f96.console.txt" > "$d/console.ts" <<'EOF'
import calendar, sys
# "HH:MM:SS line" -> "<unix time of 2026-10-03 HH:MM:SS UTC>.<row % 1000> line"
for n, line in enumerate(open(sys.argv[1], "rb"), 1):
    line = line.rstrip(b"\n")
    hms, _, rest = line.partition(b" ")
    h, m, s = (int(x) for x in hms.split(b":"))
    t = calendar.timegm((2026, 10, 3, h, m, s, 0, 0, 0))
    sys.stdout.buffer.write(b"%d.%03d %s\n" % (t, n % 1000, rest))
EOF
BO=1 # console_from_ts is board.sh's (bash)
mine && RD=$d TZ=UTC console_from_ts
same "pi4 bridge capture: console.txt derived from console.ts equals the device capture's" "$TD/pi4-tryboot-GT21-29460f96.console.txt" "$d/console.txt"
check "pi4 bridge capture: the same verdict as the device capture (done rc 0)" says pi4 "$d" "rc=0 verdict=done"
check "reterminal (and cm4) tally of the same record: the pi4's verdict, the line names the board and measured_on=reTerminal(CM4)" \
    eval 'says reterminal "$d" "^board.sh reterminal GT21 rc=0 verdict=done .* measured_on=reTerminal(CM4)$" &&
          says cm4 "$d" "^board.sh reterminal GT21 rc=0 verdict=done .* measured_on=reTerminal(CM4)$"'
BO=0
# a bridge capture holds the Linux shutdown and the lines after the end line:
# row E of the a27d69c0 tree (2026-10-10), whose live verdict was no_end_line
# though its console has both end lines ("plain | grep -q" under pipefail,
# racing its last write). Replayed with SIGPIPE ignored, as a runner started
# from a Python parent has it (EPIPE then fails the writer), ten times.
d="$S/pi4/bridge/20261010-1846-E-d54677f9"
mkrun "$d" board=pi4 boot=tryboot name=E probe=0 back=1 t_reboot=1791625623 t_back=1791625920
cp "$TD/pi4-tryboot-E-a27d69c0.uart.ts" "$d/console.ts"
RD=$d console_from_ts
bad=0
for i in 1 2 3 4 5 6 7 8 9 10; do
    o=$(python3 -c 'import os, signal, sys; signal.signal(signal.SIGPIPE, signal.SIG_IGN); os.execv(sys.argv[1], sys.argv[1:])' "$B" pi4 tally "$d" 2>&1 | head -1)
    hs "$o" | grep -q "rc=0 verdict=done .*result=legacy:" || bad=$((bad + 1))
done
check "pi4 bridge capture E (a27d69c0): verdict done in 10 of 10 tallies with SIGPIPE ignored ($bad not)" [ "$bad" = 0 ]
# deterministic: the end line followed by far more than a pipe's worth (64 KiB)
d="$S/pi4/tail/20261003-1300-TFtail-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=TFtail probe=0 back=1
{ cat "$TD/pi4-tryboot-TF-29460f96.console.txt"
  for i in $(seq 4000); do printf '12:00:00 [  OK  ] Stopped unit-%04d.service - a Linux line after the end\n' "$i"; done; } > "$d/console.txt"
# (with SIGPIPE ignored the cut-short writer also complains on stderr; the
# tally must print its verdict line and nothing else)
o=$(python3 -c 'import os, signal, sys; signal.signal(signal.SIGPIPE, signal.SIG_IGN); os.execv(sys.argv[1], sys.argv[1:])' "$B" pi4 tally "$d" 2>&1 >/dev/null)
check "pi4: the end line followed by 4000 more lines (> 64 KiB) is still the end: done, and nothing on stderr with SIGPIPE ignored" \
    eval 'says pi4 "$d" "rc=0 verdict=done" && [ -z "$o" ]'
d="$S/pi4/cut/20261003-1300-TFcut-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=TFcut probe=0 back=1
grep -v -e 'deqp: summary' -e 'v3d_deqp: build' "$TD/pi4-tryboot-TF-29460f96.console.txt" > "$d/console.txt"
oldend=$(gold "$endsec" | awk '$1 == "TFcut" { print $2 }')
check "TF without its end lines: old end line seen=$oldend (rc 1, partial); new no_end_line rc 4" \
    eval '[ "$oldend" = 0 ] && says pi4 "$d" "rc=4 verdict=no_end_line"'
mkrun "$d" board=pi4 boot=tryboot name=TFcut probe=0 back=0
check "Linux not back: old rc 1 'look at the board'; new not_back rc 5" says pi4 "$d" "rc=5 verdict=not_back"
f="$S/pi4/full/20261003-1300-TF-0123abcd/console.txt"
printf '12:00:00 osal(v3d): job 7: GPU reset (recovery 1)\n' >> "$f"
check "a GPU reset line turns done into done_with_resets (never a clean pass)" \
    says pi4 "${f%/*}" "verdict=done_with_resets .*resets=1"
sed -i '$d' "$f"
d="$S/pi4/yk/20261003-1300-yk-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=yk probe=0 back=1
printf '12:00:00 yk-record: 594b0e13 00000000 000012e8 00000000\n12:00:01 v3d_gl_test RECORD end, build x\n' > "$d/console.txt"
d2="$S/pi4/fp/20261003-1300-fp-0123abcd"
mkrun "$d2" board=pi4 boot=tryboot name=fp probe=0 back=1
printf '12:00:00 yk-record: 594b0f01 1a2b3c4d 00000002 04000258\n' > "$d2/console.txt"
check "a lone FINGERPRINT record is no result and no end: no_end_line" says pi4 "$d2" "verdict=no_end_line"
printf '12:00:01 yk-record: 594b0601 1234abcd 5678ef01 9abc2345\n12:00:01 yk-record: 594b0f02 1a2b3c4d 00000002 04000258\n' >> "$d2/console.txt"
check "PROBES then FINGERPRINT: the verdict is the PROBES record" says pi4 "$d2" "verdict=done .*result=record:PROBES"
check "a yk-record breadcrumb wins over the legacy end line: died_after=console_lcdif_read" \
    says pi4 "$d" "verdict=died_after=console_lcdif_read .*result=record:STAGE"
# a GLMARK2 record (the Pi 4's of 2026-10-03, ddd58c27): the unsupported
# scenes are their own count beside the verdict, never folded into it
d3="$S/pi4/gm2/20261003-2309-glmark2-0123abcd"
mkrun "$d3" board=pi4 boot=tryboot name=glmark2 probe=0 back=1
printf '23:16:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n23:16:00 yk-record: 594b1201 000000c9 021d0004 03200258\n' > "$d3/console.txt"
check "a GLMARK2 record: the verdict line says unsupported=4 beside the result" \
    says pi4 "$d3" "result=record:GLMARK2 .* unsupported=4"

# The record's own status (yakogl-tools record --line status=): a pass or a
# kind without one is done, a fail is failed (rc 4), an undefined value is
# bad_record. Each on the console (Pi 4) and in the SNVS (i.MX8MP).
st=0
while read -r want rc w0 w1 w2 w3 what <&3; do
    st=$((st + 1))
    d="$S/pi4/st/20261003-1300-st$st-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=st$st" probe=0 back=1
    printf '12:00:00 yk-record: 594b0401 ff403f80 35706c4e 04000258\n12:00:00 yk-record: %s %s %s %s\n' \
        "$w0" "$w1" "$w2" "$w3" > "$d/console.txt"
    check "pi4 console, PICTURE then $what: verdict=$want rc=$rc" says pi4 "$d" "rc=$rc verdict=$want .*result=record:"
    d="$S/imx/st/20261003-1200-st$st-0123abcd"
    mkrun "$d" board=imx8mp boot=uboot-tftp "name=st$st" probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 \
        "rec0=00000000 00000000 00000000 00000000"
    echo "$w0 $w1 $w2 $w3" > "$d/snvs.txt"
    echo "1791000000.000 tftp: done peer=192.0.2.3:1024 file=yakogl/st$st.bin bytes=1048576 sha256=0 seconds=0.900 mib_per_s=1.1" > "$d/tftp.txt"
    check "imx8mp SNVS, $what: verdict=$want rc=$rc" says imx8mp "$d" "rc=$rc verdict=$want "
done 3<<'EOF_ST'
done 0 594b0202 00000001 00000001 00000000 APP status 1 (pass)
failed 4 594b0202 00000602 00000001 00000000 APP status 2 (fail, the triangle's check failure 6)
done 0 594b0601 08420882 00210842 98080883 PROBES tag 1 (pass)
failed 4 594b0602 08420882 00210842 98080883 PROBES tag 2 (fail)
bad_record 4 594b0202 00000003 00000001 00000000 APP status 3 (undefined)
done 0 594b010e ffff0107 ffff0030 00100030 CASE_SET 48 of 48 run, case 16 skipped by name (pass)
failed 4 594b010e 002c0107 ffff002f 00100030 CASE_SET 47 of 48 run, case 16 skipped, failing 44 (fail)
bad_record 4 594b010e 002c0107 ffff0030 00100030 CASE_SET a failure named while 48 of 48 passed (inconsistent)
failed 4 594b010e 0010ff06 0000002f 00000031 CASE_SET_FAIL the earlier set form, c4ccc966 (fail)
EOF_ST

echo "== 3c2. a console capture that lost result lines: done_lossy, Lost in capture (not NoResult)"
# tools/testdata/pi4-tryboot-F1rerun2-a27d69c0.console.txt: the deqp and v3d_deqp lines of the Pi 4's
# 2026-10-10 F1 rerun (a27d69c0). The image counted 1923 cases with a result, the TCP serial bridge
# delivered 1663 (the case numbering jumps #869 -> #1130).
dl="$S/pi4/lossy/20261010-2130-F1-a27d69c0"
mkrun "$dl" board=pi4 boot=tryboot name=F1 probe=0 back=1
cp "$TD/pi4-tryboot-F1rerun2-a27d69c0.console.txt" "$dl/console.txt"
check "pi4 F1 with 260 result lines lost in capture: verdict=done_lossy rc=4 lost=260 (not done)" \
    says pi4 "$dl" "rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 .* lost=260$"
"$B" pi4 tally "$S/pi4/lossy" > "$S/lossy-tally.txt" 2>&1
check "the tree tally prints the Lost in capture lines with the case numbers #870-#1130 and the image's counters" \
    eval 'grep -q "Lost in capture: 260 cases" "$S/lossy-tally.txt" && grep -q "case numbers #870-#1130" "$S/lossy-tally.txt" &&
          grep -q "1923 cases begun, 1923 with a result" "$S/lossy-tally.txt"'
check "the mustpass table has a lost column of 261 and calls none of them NoResult" \
    eval 'grep -q "fragment_ops *1662 *0 *0 *0 *0 *261 *0$" "$S/lossy-tally.txt" && ! grep -q "^NoResult dEQP" "$S/lossy-tally.txt" &&
          [ "$(grep -c "^Lost dEQP" "$S/lossy-tally.txt")" = 261 ]'
check "a complete dEQP record keeps verdict=done (TF)" says pi4 "$S/pi4/full/20261003-1300-TF-0123abcd" "verdict=done "

echo "== 3c3. a dEQP session that dEQP ended itself (complete=0): done_stopped, not done"
# stopped_console COMPLETE: the console of a session of two cases, as
# driver/samples/zephyr/deqp/src/main.cpp prints it; its "done" line says
# whether dEQP went through its whole case list (1) or ended early (0).
stopped_console() {
    local c
    for c in a b; do
        printf '%s\r\n' "Test case 'dEQP-GLES2.info.$c'.." "deqp: Pass dEQP-GLES2.info.$c" '  Pass (Pass)'
    done
    printf '%s\r\n' "deqp: done: 2 passed, 0 failed, 0 not supported, 0 warnings, complete=$1" \
        'deqp: summary: 2 cases begun, 2 with a result, 0 without'
}
for bb in pi4:tryboot nanopc-t6:kexec-dev; do
    b=${bb%%:*}
    for c in 0 1; do
        d="$S/stopped/$b/20261116-0400-c$c-0123abcd"
        mkrun "$d" "board=$b" "boot=${bb#*:}" "name=c$c" probe=0 back=1 t_reboot=100 t_back=130
        stopped_console "$c" > "$d/console.txt"
    done
    check "$b: a session dEQP ended early (complete=0) is done_stopped rc 4, its summary line still the result" \
        says "$b" "$S/stopped/$b/20261116-0400-c0-0123abcd" "rc=4 verdict=done_stopped .*result=legacy:deqp_summary "
    check "$b: the same session with complete=1 is done rc 0" \
        says "$b" "$S/stopped/$b/20261116-0400-c1-0123abcd" "rc=0 verdict=done .*result=legacy:deqp_summary "
done
# a stopped session of a lossy capture: the stop is named, the lost count stays on the line
ds="$S/stopped/pi4/20261116-0400-lossy-0123abcd"
mkrun "$ds" board=pi4 boot=tryboot name=lossy probe=0 back=1 t_reboot=100 t_back=130
stopped_console 0 | sed 's/2 cases begun, 2 with a result/5 cases begun, 5 with a result/' > "$ds/console.txt"
check "pi4: a stopped session whose capture also lost 3 result lines: done_stopped with lost=3 (not done_lossy)" \
    says pi4 "$ds" "rc=4 verdict=done_stopped .* lost=3$"
"$B" pi4 tally "$S/stopped/pi4" > "$S/stopped-tally.txt" 2>&1
check "the tree tally names the stopped sessions STOPPED and the complete one not" \
    eval '[ "$(grep -c "STOPPED: dEQP ended the session early (complete=0)" "$S/stopped-tally.txt")" = 2 ]'

echo "== 3d. Pi 4 tree tally and diff against the old Pi 4 tree runner's (old-runner-outputs.txt)"
"$B" pi4 tally "$S/pi4/full" > "$S/new-tally.txt" 2>&1
P="pi4 tree runner: tally (TF, XT)"
# the per-record lines name the file: compare from ": " on, for the dEQP records
gold "$P: per-record lines from ': '" > "$S/a"
grep -E '/20261003-1300-(TF|XT)-0123abcd/console.txt: ' "$S/new-tally.txt" | sed 's/^[^:]*: //' > "$S/b"
same "per-record dEQP verdicts (deqp-uart-tally.py) equal for TF and XT" "$S/a" "$S/b"
gold "$P: recoveries lines without the name" > "$S/a"
sed -nE '/^20261003-1300-(TF|XT)-0123abcd /s/^[^ ]* *//p' "$S/new-tally.txt" > "$S/b"
same "recoveries lines equal" "$S/a" "$S/b"
# (the Pi 4 tally's stage-1 block after the table is not a table row)
sed -n '/^== mustpass:/,$p' "$S/new-tally.txt" | sed '/^== stage 1/,$d' > "$S/blk"
# The old runner tallied the whole mustpass (17,136 of it "none": groups TF and
# XT never selected). The tally is scoped to the records' case filters now, so
# the golden's result-bearing rows are the reference: every group row with a
# result, column for column, must be ours, and ours has no "none" left.
gold "$P: the mustpass block's group table" |
    awk 'NF == 7 && $1 != "group" && $1 != "TOTAL" && ($2 + $3 + $4 + $5 + $6) > 0 { print $1, $2, $3, $4, $5, $6 }' > "$S/a"
awk 'NF == 7 && $1 != "group" && $1 != "TOTAL" { print $1, $2, $3, $4, $5, $6 }' "$S/blk" > "$S/b"
same "the scoped table's rows equal the old runner's result-bearing rows (pass/fail/n.s./QW/other)" "$S/a" "$S/b"
check "the scoped table: 29 in scope (the golden's 29 with a result), TOTAL none 0, the rest outside" \
    eval 'grep -q "^== mustpass: 29 cases in these records. case filters (17136 outside them" "$S/blk" &&
          grep -qE "^TOTAL +19 +1 +9 +0 +0 +0$" "$S/blk"'
# the diff: one case of TF changed (its first Fail made Pass)
cp -r "$S/pi4/full" "$S/pi4/full2"
sed -i '0,/deqp: Fail dEQP-GLES2/s//deqp: Pass dEQP-GLES2/' "$S/pi4/full2/20261003-1300-TF-0123abcd/console.txt"
gold "pi4 tree runner: tally <B> <baseline>: the per-case diff (TF's first Fail made Pass)" | tail -n +2 > "$S/a"
"$B" pi4 diff "$S/pi4/full" "$S/pi4/full2" | sed 's/ of .* against [^:]*:/:/' > "$S/b"
tail -n +2 "$S/b" > "$S/b2"
same "per-case diff names the old runner's case, and only it" "$S/a" "$S/b2"
check "the diff counts over the scope: 1 of 29 (the old runner said 1 of 17165)" \
    grep -qx "== per-case diff: 1 of 29 mustpass cases differ" "$S/b"
check "the diff names the changed case" grep -q "Fail -> Pass" "$S/b"

echo "== 3e. i.MX8MP tree: tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv as records, board.sh against the old tree runner (old-runner-outputs.txt)"
T="$S/imxtree"
mkdir -p "$T"
cp "$S/img/imx8mp.bin" "$S/one.bin"
sha8=$(sha256sum "$S/one.bin" | cut -c1-8)
awk -v img="$S/one.bin" '/^[[:space:]]*(#|$)/ { next } { printf "e%02d\t%s\t%d\t%s\n", n, img, n, $0; n++ }' \
    "$HERE/cts/imx8mp-full-tree.txt" > "$T/tree.txt"
TAB=$(printf '\t')
crc() { "$YAKOGL_TOOLS" record crc16 "$1"; }
# nth INDEX ARG...: the ARG at INDEX (from 0)
nth() { local n=$1; shift; shift "$n"; printf '%s' "$1"; }
# one kind DEQP record per row, and the DEQP_FAILS pages (six name checks each) of the named rows
while IFS=$TAB read -r idx filt begun pass fail ns other nr names; do
    case "$idx" in \#*) continue ;; esac
    e=$(printf 'e%02d' "$idx")
    d="$T/20261003-1400-$e-$sha8"
    mkrun "$d" board=imx8mp boot=uboot-tftp "name=$e" probe=0 back=1 up=40
    first=ffff
    [ "$names" != - ] && first=$(crc "${names%%;*}")
    printf '594b0801 %04x%04x %04x%04x %s%04x\n' "$fail" "$pass" "$other" "$ns" "$first" "$begun" > "$d/snvs.txt"
    : > "$d/INDEX.txt"
    [ "$names" = - ] && continue
    set -f
    oIFS=$IFS
    IFS=';'
    set -- $names
    IFS=$oIFS
    set +f
    nn=$#
    page=0
    while [ $((page * 6)) -lt "$nn" ]; do
        ws=
        for k in 0 2 4; do
            lo=ffff
            hi=ffff
            [ $((page * 6 + k)) -lt "$nn" ] && lo=$(crc "$(nth $((page * 6 + k)) "$@")")
            [ $((page * 6 + k + 1)) -lt "$nn" ] && hi=$(crc "$(nth $((page * 6 + k + 1)) "$@")")
            ws="$ws $hi$lo"
        done
        p="$T/20261003-1400-$e-p$page-$sha8"
        mkrun "$p" board=imx8mp boot=uboot-tftp "name=$e-p$page" probe=0 back=1
        printf '594b0a%02x%s\n' "$nn" "$ws" > "$p/snvs.txt"
        : > "$p/INDEX.txt"
        page=$((page + 1))
    done
done < "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv"
"$B" imx8mp tally "$T" > "$S/new-imx.txt" 2>&1
same "board.sh results.tsv equals the committed tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" \
    "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" "$T/results.tsv"
mkdir -p "$S/prevdir"
awk -F'\t' 'BEGIN { OFS = FS } !/^#/ && $1 == 1 { $4 = 18 } { print }' "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" > "$S/prevdir/results.tsv"
gold "imx8mp tree runner: rows.md" > "$S/a"
check "old-runner-outputs.txt has the old tree runner's rows.md (29 rows)" [ "$(grep -c '^| [0-9]' "$S/a")" = 29 ]
same "rows.md: board.sh equals the old tree runner's" "$S/a" "$T/rows.md"
gold "imx8mp tree runner: TALLY" > "$S/a"
grep '^TALLY' "$S/new-imx.txt" > "$S/b"
same "the TALLY line equal: $(cat "$S/b")" "$S/a" "$S/b"
gold "imx8mp tree runner: --prev (e01 passed 18): DIFF" > "$S/a"
"$B" imx8mp diff "$S/prevdir" "$T" | sed '1s/ against .*:/:/' > "$S/b"
same "the per-row diff equal ($(tail -1 "$S/b" | sed 's/^ *//'))" "$S/a" "$S/b"
check "the diff names the changed row e01" grep -q '^  e01 now' "$S/b"

echo "== 3f. i.MX8MP GLES3 table image: known CRCs come back as case names (docs/es3/board-recipe-imx8mp.md)"
# row 5 of tools/cts/imx8mp-gles3-tree.txt as a one-image selector tree, its
# records built from the CRCs of two known cases of that table entry: what
# the image of that entry writes (deqp_snvs.c). Nothing of the GLES2 default
# may be needed: the tally must name the failures, not print crc:<hex>.
T3="$S/imx3tree"
mkdir -p "$T3"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$T3/tree.txt"
nA=dEQP-GLES3.functional.attribute_location.bind.float
nB=dEQP-GLES3.functional.attribute_location.bind.int
cA=$(crc "$nA")
cB=$(crc "$nB")
d3="$T3/20261003-1500-e00-$sha8"
mkrun "$d3" board=imx8mp boot=uboot-tftp name=e00 probe=0 back=1 up=40
printf '594b0801 00020001 00000000 %s0003\n' "$cA" > "$d3/snvs.txt"
: > "$d3/INDEX.txt"
p3="$T3/20261003-1500-e00-p0-$sha8"
mkrun "$p3" board=imx8mp boot=uboot-tftp name=e00-p0 probe=0 back=1
printf '594b0a02 %s%s ffffffff ffffffff\n' "$cB" "$cA" > "$p3/snvs.txt"
: > "$p3/INDEX.txt"
"$B" imx8mp tally "$T3" > "$S/new-imx3.txt" 2>&1
check "GLES3 table image: the tally names both failures ($nA; $nB), no crc: left" \
    eval 'grep -qF "$nA;$nB" "$T3/results.tsv" && ! grep -q "crc:" "$T3/results.tsv"'
check "record crc on a known GLES3 check ($cA) prints its name, no list and no prefix given" \
    eval 'o=$("$YAKOGL_TOOLS" record crc "$cA") && hs "$o" | grep -qxF "$nA"'
check "the decoded GLES3 row record names its first fail ($nA)" \
    eval 'o=$("$YAKOGL_TOOLS" record 594b0801 00020001 00000000 "${cA}0003") && hs "$o" | grep -qF "$nA"'

echo "== 3g. Armadillo-X2 tree: three-word records (LPGPR1..3, w3 never stored) decoded without a w3"
# the record of the same one-image selector tree on the X2: snvs.txt holds three words,
# a DEQP row record without its begun count (derived from the other four) and DEQP_FAILS
# pages of four names; no case is claimed to have begun without a result
TX="$S/x2tree"
mkdir -p "$TX"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TX/tree.txt"
x2n="float int ivec2 ivec3 ivec4"
xc0=; xc1=; xc2=; xc3=; xc4=
xi=0
for k in $x2n; do eval "xc$xi=\$(crc \"dEQP-GLES3.functional.attribute_location.bind.$k\")"; xi=$((xi + 1)); done
dx="$TX/20261106-1500-e00-$sha8"
mkrun "$dx" board=x2 boot=kexec-dev name=e00 probe=0 back=1 up=40
printf '594b0801 00050003 00000000\n' > "$dx/snvs.txt"
: > "$dx/INDEX.txt"
for pg in 0 1; do
    px="$TX/20261106-1500-e00-p$pg-$sha8"
    mkrun "$px" board=x2 boot=kexec-dev name=e00-p$pg probe=0 back=1
    if [ "$pg" = 0 ]; then printf '594b0a05 %s%s %s%s\n' "$xc1" "$xc0" "$xc3" "$xc2" > "$px/snvs.txt"
    else printf '594b0a05 ffff%s ffffffff\n' "$xc4" > "$px/snvs.txt"; fi
    : > "$px/INDEX.txt"
done
"$B" x2 tally "$TX" > "$S/new-x2.txt" 2>&1
check "x2 tally: begun is the sum (8), no-result is '-' (not 0), the five failing names come from two pages of four"     eval 'grep -qP "^0\tdEQP-GLES3.functional.attribute_location.\*\t8\t3\t5\t0\t0\t-\t" "$TX/results.tsv"'
check "x2 tally: all five names in results.tsv, none as crc:"     eval 'for k in $x2n; do grep -qF "dEQP-GLES3.functional.attribute_location.bind.$k" "$TX/results.tsv" || exit 1; done; ! grep -q "crc:" "$TX/results.tsv"'
check "x2 tally: the TALLY line has no-result 0 from the '-' (absent is not counted)" grep -q '^TALLY (1 entries): begun 8 passed 3 failed 5 notsup 0 other 0 noresult 0' "$S/new-x2.txt"
check "record --words 3 on that row prints w3 as '-', the line says begun=derived" \
    eval 'o=$("$YAKOGL_TOOLS" record --words 3 594b0801 00050003 00000000) && hs "$o" | grep -q " -$" &&
          o=$("$YAKOGL_TOOLS" record --words 3 --line 594b0801 00050003 00000000) && hs "$o" | grep -q "begun=derived tally=3,5,0,0,8"'
# the page count is page 0's own (its w0 low byte counts a Fail and any other status
# alike): e01 has no Fail and one other status, e02 lost its second page, e03 is e00 as
# a run directory before 15e7d174 wrote it (a stand-in fourth word 00000000, row and pages)
TY="$S/x2tree2"
mkdir -p "$TY"
printf 'e0%s\t%s\t%s\tdEQP-GLES3.functional.attribute_location.*\n' 1 "$S/one.bin" 1 2 "$S/one.bin" 2 3 "$S/one.bin" 3 > "$TY/tree.txt"
xpage() { mkrun "$TY/20261106-1600-$1-$sha8" board=x2 boot=kexec-dev "name=$1" probe=0 back=1 lost=3 up=40; echo "$2" > "$TY/20261106-1600-$1-$sha8/snvs.txt"; : > "$TY/20261106-1600-$1-$sha8/INDEX.txt"; }
xpage e01 '594b0801 00000002 00010000'
xpage e01-p0 "594b0a01 ffff$xc0 ffffffff"
xpage e02 '594b0801 00050003 00000000'
xpage e02-p0 "594b0a05 $xc1$xc0 $xc3$xc2"
xpage e03 '594b0801 00050003 00000000 00000000'
xpage e03-p0 "594b0a05 $xc1$xc0 $xc3$xc2 00000000"
xpage e03-p1 "594b0a05 ffff$xc4 ffffffff 00000000"
"$B" x2 tally "$TY" > "$S/new-x2b.txt" 2>&1
check "x2 tally: a row with 0 failed and 1 other reads its page: the name in results.tsv" \
    eval 'grep -qP "^1\t[^\t]*\t3\t2\t0\t0\t1\t-\tdEQP-GLES3.functional.attribute_location.bind.float$" "$TY/results.tsv"'
check "x2 tally: page 0 says five names (two pages of four), page 1 never finished: PAGE1-ABSENT after the four" \
    eval 'grep -qP "^2\t.*\t8\t3\t5\t0\t0\t-\t([^;\t]+;){4}PAGE1-ABSENT$" "$TY/results.tsv"'
check "x2 tally: the four-word form (w3 a stand-in 00000000) reads as three words: begun 8, no-result '-', five names, no crc:" \
    eval 'l=$(grep -P "^3\t" "$TY/results.tsv") && hs "$l" | grep -qP "\t8\t3\t5\t0\t0\t-\t" && ! hs "$l" | grep -q "crc:" &&
          for k in $x2n; do hs "$l" | grep -qF "bind.$k" || exit 1; done'
check "x2: the TALLY line counts the other status and no no-result; the four-word row's verdict is the three-word row's" \
    eval 'grep -q "^TALLY (3 entries): begun 19 passed 8 failed 10 notsup 0 other 1 noresult 0" "$S/new-x2b.txt" &&
          a=$("$B" x2 tally "$TY/20261106-1600-e02-$sha8" 2>&1); b=$("$B" x2 tally "$TY/20261106-1600-e03-$sha8" 2>&1)
          hs "$b" | grep -q "boot_verdict=complete .*record=594b0801,00050003,00000000 " && [ "$(hs "$a" | sed "s/e02/e03/g")" = "$b" ]'
# the page count is the entry's tally, not 40 pages and not the saturated w0 low byte: 300
# fails (w0 low byte 255) on the X2, four names a page, are 75 pages, each read in full
TW="$S/x2tree3"
mkdir -p "$TW"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TW/tree.txt"
mkrun "$TW/20261106-1700-e00-$sha8" board=x2 boot=kexec-dev name=e00 probe=0 back=1 up=40
echo '594b0801 012c0003 00000000' > "$TW/20261106-1700-e00-$sha8/snvs.txt"; : > "$TW/20261106-1700-e00-$sha8/INDEX.txt"
for pg in $(seq 0 74); do
    mkrun "$TW/20261106-1700-e00-p$pg-$sha8" board=x2 boot=kexec-dev name=e00-p$pg probe=0 back=1
    echo "594b0aff $xc0$xc1 $xc2$xc3" > "$TW/20261106-1700-e00-p$pg-$sha8/snvs.txt"; : > "$TW/20261106-1700-e00-p$pg-$sha8/INDEX.txt"
done
"$B" x2 tally "$TW" > /dev/null 2>&1
check "x2 tally: 300 fails with w0 saturated at 255 read all 75 pages (300 names), no PAGE-ABSENT" \
    eval 'l=$(grep -P "^0\t" "$TW/results.tsv") && [ "$(hs "$l" | tr ";" "\n" | grep -c "^dEQP\|bind\.\|,")" -ge 1 ] && ! hs "$l" | grep -q "ABSENT" && [ "$(hs "$l" | tr ";" "\n" | wc -l)" = 300 ]'
# the same count on the i.MX8MP: page 0 of six names says seven, page 1 never finished
TZ="$S/imxtree2"
mkdir -p "$TZ"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TZ/tree.txt"
mkrun "$TZ/20261003-1600-e00-$sha8" board=imx8mp boot=uboot-tftp name=e00 probe=0 back=1 up=40
printf '594b0801 00070001 00000000 %s0008\n' "$xc0" > "$TZ/20261003-1600-e00-$sha8/snvs.txt"
mkrun "$TZ/20261003-1600-e00-p0-$sha8" board=imx8mp boot=uboot-tftp name=e00-p0 probe=0 back=1
printf '594b0a07 %s%s %s%s ffff%s\n' "$xc1" "$xc0" "$xc3" "$xc2" "$xc4" > "$TZ/20261003-1600-e00-p0-$sha8/snvs.txt"
: > "$TZ/20261003-1600-e00-$sha8/INDEX.txt"
: > "$TZ/20261003-1600-e00-p0-$sha8/INDEX.txt"
"$B" imx8mp tally "$TZ" > /dev/null 2>&1
check "imx8mp tally: page 0 says seven names, page 1 never finished: PAGE1-ABSENT after the five" \
    eval 'grep -qP "\t([^;\t]+;){5}PAGE1-ABSENT$" "$TZ/results.tsv"'

echo "== 3i2b. Pi 4 dEQP tree image: DONE is done, INCOMPLETE and STOPPED are failed, named"
for e in DONE INCOMPLETE STOPPED; do
    d="$S/pi4/deqp$e/20261127-1200-deqp$e-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=deqp$e" probe=0 back=1
    printf '12:00:00 v3d_deqp: build abc\n12:00:09 deqp: done: 10 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n' > "$d/console.txt"
    printf '12:00:10 v3d_deqp: build abc %s: 10 cases, P 10 F 0 R 0 N 0 other 0\n' "$e" >> "$d/console.txt"
done
# after an INCOMPLETE record the image's last line is its closing record
# (v3d_board.c take_closing), after the case lines that follow the record
printf '%s\n' '12:00:11 deqp: Pass dEQP-GLES2.a.k' '12:00:11 v3d_deqp: case #10 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.k' \
    '12:00:12 v3d_deqp: build abc INCOMPLETE END (dEQP ended after the record): 11 cases, P 11 F 0 R 0 N 0 other 0' \
    >> "$S/pi4/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd/console.txt"
for e in cut sum; do
    d="$S/pi4/deqpINC$e/20261127-1200-deqpINC$e-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=deqpINC$e" probe=0 back=1
    printf '%s\n' '12:00:00 v3d_deqp: build abc' '12:00:10 v3d_deqp: build abc INCOMPLETE (the photo deadline came first): 10 cases, P 10 F 0 R 0 N 0 other 0' \
        '12:00:11 deqp: Pass dEQP-GLES2.a.k' > "$d/console.txt"
    [ "$e" = cut ] || printf '12:00:12 deqp: summary: 11 cases begun, 11 with a result, 0 without\n' >> "$d/console.txt"
done
check "pi4 dEQP image ending DONE: verdict=done" says pi4 "$S/pi4/deqpDONE/20261127-1200-deqpDONE-0123abcd" "verdict=done .*result=legacy:v3d_deqp_DONE"
check "pi4 dEQP image ending INCOMPLETE END after the cases that follow its INCOMPLETE record: verdict=failed, named" says pi4 "$S/pi4/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE"
check "pi4 dEQP console cut after its INCOMPLETE record (no closing record): no_end_line, not a pass" says pi4 "$S/pi4/deqpINCcut/20261127-1200-deqpINCcut-0123abcd" "verdict=no_end_line"
check "pi4 dEQP image without the closing record, whose summary follows its INCOMPLETE record: verdict=failed, named INCOMPLETE" says pi4 "$S/pi4/deqpINCsum/20261127-1200-deqpINCsum-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE"
check "pi4 dEQP image ending STOPPED: verdict=failed, named" says pi4 "$S/pi4/deqpSTOPPED/20261127-1200-deqpSTOPPED-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_STOPPED"

part_end
