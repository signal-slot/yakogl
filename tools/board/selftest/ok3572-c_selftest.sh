#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# ok3572-c_selftest.sh - tools/board.sh without a board: the Forlinx OK3572-C:
# the typed U-Boot one-shot from /userdata, its reads, and their verdicts.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: ok3572-c
# gate-row: run: no_board_env tools/board/selftest/ok3572-c_selftest.sh
# gate-row: scope: tools
#
#   tools/board/selftest/ok3572-c_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "ok3572-c_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

# the Forlinx OK3572-C (uboot-mmc only): the typed one-shot from /userdata
# through tools/ok3572_uboot_console.py; nothing but /userdata is written,
# nothing is stored in U-Boot, and the helper's scan is the verdict
OKM='yakogl-wdt: ok3572_c WDT0 armed at boot; top 13; lifetime_s 60; load 0x60000000'
mkimg "$S/img/ok3572-c.bin" 4194304 "$OKM"
mkimg "$S/img/ok3572-c-huge.bin" $((256 * 1024 * 1024 + 4096)) "$OKM"
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
md5=$(md5sum "$S/img/ok3572-c.bin" | cut -d' ' -f1)
size=$(wc -c < "$S/img/ok3572-c.bin" | tr -d ' ')
okl() { hs "$out" | grep -n -F -- "$1" | head -1 | cut -d: -f1; }
check "ok3572-c run: rc 0, the bridge probed, the helper's oneshot on it with the staged file, its size and the host's md5, at mmc 0:8 and 0x60000000" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -qE "ok3572_uboot_console.py oneshot bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts /yakogl/once-[A-Za-z0-9._-]+\.bin $size $md5 --part 0:8 --addr 0x60000000 --window 0x10000000 "'
check "ok3572-c run: the typed lines are ext4load from mmc 0:8, md5sum of the loaded bytes, go, and reset, and no other" \
    eval 'hs "$out" | grep -qE "^    typed: ext4load mmc 0:8 0x60000000 /yakogl/once-[A-Za-z0-9._-]+\.bin$" &&
          hs "$out" | grep -qx "    typed: md5sum 0x60000000 0x$(printf %x "$size")" && hs "$out" | grep -qx "    typed: go 0x60000000" &&
          hs "$out" | grep -qx "    typed: reset" && [ "$(hs "$out" | grep -c "^    typed: ")" = "$(hs "$out" | grep -c "^    typed: \(ext4load\|md5sum\|go\|reset\)")" ]'
check "ok3572-c run: no saveenv, env, setenv, fw_setenv, mmc write, boot-area or download command anywhere, and no sudo" \
    eval '! hs "$out" | grep -qE "saveenv|env save|setenv|fw_setenv|fw_printenv|mmc write|mmc dev|rbrom|rockusb|fastboot|ums |download|sudo"'
check "ok3572-c run: /userdata read from /proc/mounts, the stage under /userdata/yakogl read back before the helper starts, the helper before the reboot, the stage removed after" \
    eval '[ "$(okl "/proc/mounts")" -lt "$(okl "cat > /userdata/yakogl/once-")" ] && [ "$(okl "sha256sum /userdata/yakogl/once-")" -lt "$(okl "ok3572_uboot_console.py oneshot")" ] &&
          [ "$(okl "ok3572_uboot_console.py oneshot")" -lt "$(okl "sync; reboot")" ] && [ "$(okl "sync; reboot")" -lt "$(okl "rm -f /userdata/yakogl/once-")" ]'
check "ok3572-c run: every board command writes under /userdata/yakogl or /var/tmp (a tmpfs there) only" \
    eval '! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "/userdata/yakogl|yakogl-board.lease|drop_caches" | grep -q .'
check "ok3572-c run: the bounds from the image's lifetime_s (150 s from the go, 270 s from the reboot, ssh 180 s more), then NEEDS-PERSON" \
    eval 'hs "$out" | grep -q "<= 150 s (RUN_BOUND) + 120 s for the reboot, U-Boot and the load, <= 270 s from the reboot; then ssh from a new boot with kernel DRY-KERNEL, <= 180 s more" &&
          hs "$out" | grep -q "NEEDS-PERSON"'
check "ok3572-c run: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
out=$(dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, no BOARD_UART: the dry run names <BOARD_UART>, no address" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py oneshot <BOARD_UART> "'
out=$(BOARD_UART=rfc2217://bridge.invalid:1 dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, an rfc2217:// BOARD_UART: rc 2 (no typed client), no reboot" \
    eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "sync; reboot"'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c probe "$S/logs" 2>&1)
rc=$?
check "ok3572-c probe: rc 0, nothing staged, the reboot, no rm" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "cat > /userdata\|rm -f /userdata" && hs "$out" | grep -q "sync; reboot"'
out=$(dry ok3572-c status 2>&1)
check "ok3572-c status: rc 0, the stage directory and the mount, no U-Boot environment read" \
    eval '[ $? = 0 ] && hs "$out" | grep -q "ls -l /userdata/yakogl" && ! hs "$out" | grep -q "fw_printenv"'
for verb in install uninstall disarm nodefault; do
    out=$(dry ok3572-c "$verb" 2>&1)
    rc=$?
    check "ok3572-c $verb: rc 2, refused (the typed route stores nothing)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
done
out=$(dry ok3572-c default "$S/img/ok3572-c.bin" 3 2>&1)
rc=$?
check "ok3572-c default: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
out=$(dry ok3572-c tree "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c tree: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_BOOT=kexec-dev dry ok3572-c status 2>&1)
check "ok3572-c has no kexec-dev (the kernel has none): rc 2" [ $? = 2 ]
out=$(OK3572_EXPECT=maybe dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c OK3572_EXPECT=maybe: rc 2" [ $? = 2 ]
out=$(dry ok3572-c run "$S/img/ok3572-c-huge.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run of an image past 0x60000000 + 256 MiB (zephyr,sram): rc 3, refused before the board" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit 0x60000000..0x70000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(dry ok3572-c run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run of an image without WDT0's marker: rc 3, REFUSED naming WDT0" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*ok3572_c WDT0 armed at boot.*WDT0"'
# the verdict, from a run directory's files: the helper's scan of console.ts
mkok() { # mkok DIR PROBE EXPECT RC_CYCLE LINE...: a run directory of the route
    mkdir -p "$1"
    printf 'board=ok3572-c\nboot=uboot-mmc\nname=%s\nprobe=%s\nroute=typed\nexpect=%s\nt_reboot=1700000001\nt_back=1700000050\nback=1\n' \
        "$(basename "$1")" "$2" "$3" > "$1/meta.txt"
    if [ -n "$4" ]; then echo "rc_cycle=$4" >> "$1/meta.txt"; else echo "up=9" >> "$1/meta.txt"; fi
    d=$1
    shift 4
    printf '1700000002.000 %s\n' "$@" > "$d/console.ts"
    printf '11:00:00 %s\n' "$@" > "$d/console.txt"
}
OKA='U-Boot SPL v5 (Jun 03 2026 - 17:21:06 +0800)'
OKB='U-Boot v5 (Jun 03 2026 - 17:21:06 +0800)'
OKK='Starting kernel ...'
OKG='## Starting application at 0x60000000 ...'
OKE='ok3572_c: ok3572_hello done: PSCI SYSTEM_RESET at 10020 ms (10 feeds)'
mkok "$S/ok3572/hello" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/hello" 2>&1)
rc=$?
check "ok3572-c replay: go, the marker, the image's PSCI end and Linux from a new cycle read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end .*uptime=9s"'
mkok "$S/ok3572/wdt" 0 watchdog '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt" 2>&1)
rc=$?
check "ok3572-c replay, expect=watchdog: a new cycle without an end line reads done by the watchdog, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=watchdog_reset result=console:watchdog_reset"'
mkok "$S/ok3572/wdt-unexpected" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt-unexpected" 2>&1)
rc=$?
check "ok3572-c replay: the same console without the expectation reads watchdog_reset, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=watchdog_reset "'
mkok "$S/ok3572/wdt-ended" 0 watchdog '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt-ended" 2>&1)
rc=$?
check "ok3572-c replay, expect=watchdog: an image that ended by itself reads failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=failed "'
mkok "$S/ok3572/probe" 1 end '' "$OKA" "$OKB" '=> ext4load mmc 0:8 0x60000000 /yakogl/once-probe-none-1.bin' '** File not found /yakogl/once-probe-none-1.bin **' \
    '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/probe" 2>&1)
rc=$?
check "ok3572-c replay: a probe's failed load, the typed reset and Linux back read probe_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=probe_ok "'
mkok "$S/ok3572/stranded" 0 end 5 "$OKA" "$OKB" '=> go 0x60000000' "$OKG"
out=$("$B" ok3572-c tally "$S/ok3572/stranded" 2>&1)
rc=$?
check "ok3572-c replay: no ssh from a new boot reads no_answer, rc 5" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "rc=5 verdict=no_answer "'
# ok3572-c reads: B1, U-Boot's prompt reads through the helper's reads mode
# (its fixed read-only commands, reset on every path); nothing staged
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c reads "$S/logs" 2>&1)
rc=$?
check "ok3572-c reads: rc 0, the bridge probed, the helper's reads mode on it into the run directory, then the reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "ok3572_uboot_console.py reads bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts <rundir> " &&
          [ "$(okl "ok3572_uboot_console.py reads")" -lt "$(okl "sync; reboot")" ] && ! hs "$out" | grep -q "oneshot"'
check "ok3572-c reads: the typed lines are the seven reads and reset last, and no other" \
    eval '[ "$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|")" = "version|coninfo|help|bdinfo|printenv|mmc list|mmc part|reset|" ]'
check "ok3572-c reads: nothing staged or removed, /userdata not read, no U-Boot environment write, no sudo" \
    eval '! hs "$out" | grep -qE "/userdata|/proc/mounts|ext4load|md5sum|go 0x|saveenv|setenv|env save|fw_setenv|mmc write|rockusb|fastboot|ums |sudo"'
check "ok3572-c reads: every board command writes nothing but the lease" \
    eval '! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "yakogl-board.lease|drop_caches" | grep -q .'
check "ok3572-c reads: reset on every path said, the verdict reads_ok named, NEEDS-PERSON kept, nothing written on the host" \
    eval 'hs "$out" | grep -q "reset on every path" && hs "$out" | grep -q "verdict reads_ok" && hs "$out" | grep -q "NEEDS-PERSON" &&
          [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART="file:$S/ok3572-console.log" dry ok3572-c reads "$S/logs" 2>&1)
rc=$?
check "ok3572-c reads, a console file: rc 0, the helper follows it (no reads mode, no bridge), the answers cut by reads-split" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py follow <BOARD_UART> " &&
          ! hs "$out" | grep -q "ok3572_uboot_console.py reads \|ok3572_uboot_console.py probe" &&
          hs "$out" | grep -q "ok3572_uboot_console.py reads-split <rundir>/console.ts <rundir>" && ! hs "$out" | grep -q "$S/ok3572-console.log"'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c reads "$S/logs" setenv 2>&1)
rc=$?
check "ok3572-c reads with a word after the log directory: rc 2 (no command from the caller), nothing done" \
    eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
# ok3572-c chain: the rows of a tree chained at U-Boot's prompt (one Linux
# boot: every image staged and read back, one reboot, the rows typed one
# after the other, the stage removed at the end)
mkimg "$S/img/ok3572-c-2.bin" 4194304 "$OKM two"
mkimg "$S/img/ok3572-c-3.bin" 4194304 "$OKM three"
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 "$S/img/ok3572-c-2.bin" C2 "$S/img/ok3572-c-3.bin" C3 2>&1)
rc=$?
check "ok3572-c chain: rc 0, three images staged and read back under /userdata/yakogl, after the leftover check, before the one reboot" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "cat > /userdata/yakogl/once-C[123]-")" = 3 ] && [ "$(hs "$out" | grep -c "sha256sum /userdata/yakogl/once-C[123]-")" = 3 ] &&
          [ "$(hs "$out" | grep -c "sync; reboot")" = 1 ] && [ "$(okl "ls /userdata/yakogl/once-")" -lt "$(okl "cat > /userdata/yakogl/once-C1-")" ] &&
          [ "$(okl "sha256sum /userdata/yakogl/once-C3-")" -lt "$(okl "sync; reboot")" ]'
check "ok3572-c chain: each row typed ext4load of its own file, md5sum, go and reset, rows in order, nothing else typed" \
    eval '[ "$(hs "$out" | sed -n "s/^    typed: //p" | sed -E "s#/yakogl/once-(C[123])-[^ ]*#\1#; s/^(md5sum 0x60000000) 0x[0-9a-f]+$/\1/" | tr "\n" "|")" = "ext4load mmc 0:8 0x60000000 C1|md5sum 0x60000000|go 0x60000000|reset|ext4load mmc 0:8 0x60000000 C2|md5sum 0x60000000|go 0x60000000|reset|ext4load mmc 0:8 0x60000000 C3|md5sum 0x60000000|go 0x60000000|reset|" ]'
check "ok3572-c chain: row 1's helper before the reboot, rows 2 and 3 after it, the three files removed and read back after the last row" \
    eval '[ "$(okl "row 1 of 3")" -lt "$(okl "sync; reboot")" ] && [ "$(okl "sync; reboot")" -lt "$(okl "row 2 of 3")" ] && [ "$(okl "row 3 of 3")" -lt "$(okl "rm -f /userdata/yakogl/once-C1-")" ] &&
          hs "$out" | grep -q "rm -f /userdata/yakogl/once-C1-[^ ]* /userdata/yakogl/once-C2-[^ ]* /userdata/yakogl/once-C3-[^ ]* && ! ls /userdata/yakogl/once-\*.bin"'
check "ok3572-c chain: no saveenv, setenv, env, mmc write or download command, no sudo; board writes under /userdata/yakogl and the lease only; nothing on the host" \
    eval '! hs "$out" | grep -qE "saveenv|env save|setenv|fw_setenv|fw_printenv|mmc write|mmc dev|rockusb|fastboot|ums |sudo" &&
          ! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "/userdata/yakogl|yakogl-board.lease|drop_caches" | grep -q . && [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 "$S/img/ok3572-c-2.bin" C1 2>&1)
rc=$?
check "ok3572-c chain naming a row twice: rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(OK3572_EXPECT=watchdog BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 2>&1)
rc=$?
check "ok3572-c chain with OK3572_EXPECT=watchdog (run's alone): rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_UART=bridge.invalid:1 dry x2 chain "$S/logs" "$S/img/x2.bin" C1 2>&1)
rc=$?
check "chain on another board: rc 2, the OK3572-C's verb named" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "OK3572-C.s verb"'
# a chained row's record: its capture ends at its own end line (the next
# cycle is the next row's): done with chained=1, hang without
mkok "$S/ok3572/chained" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE"
echo chained=1 >> "$S/ok3572/chained/meta.txt"
out=$("$B" ok3572-c tally "$S/ok3572/chained" 2>&1)
rc=$?
check "ok3572-c replay, a chained row (chained=1): go, the marker and the end line read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end"'
mkok "$S/ok3572/unchained" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE"
out=$("$B" ok3572-c tally "$S/ok3572/unchained" 2>&1)
check "ok3572-c replay, the same console of a run's row (no chained=1): hang, rc 4" \
    eval 'hs "$out" | grep -q "verdict=hang "'
BO=1 # ok3572_chain_space is board.sh's (bash)
evalb "$(bsrc | sed -n '/^ok3572_chain_space() {/,/^}/p')"
STAGE_DIR=/userdata/yakogl
check "ok3572_chain_space: the images and one copy of the largest fit: 0; one byte short: 1, the bytes and --batch named" \
    eval 'ok3572_chain_space 3000 2000 1000 > /dev/null && ! ok3572_chain_space 2999 2000 1000 > /dev/null &&
          { why=$(ok3572_chain_space 2999 2000 1000); hs "$why"; } | grep -q "2999 bytes free, less than the chain.s images (2000 bytes) and the copy of the largest (1000): 3000; .*--batch N"'
BO=0
for board in pi5 x2 imx95 nanopc-t6; do
    out=$(BOARD_UART=bridge.invalid:1 dry "$board" reads "$S/logs" 2>&1)
    rc=$?
    check "$board reads: rc 2, the OK3572-C's verb, nothing done" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "OK3572-C" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_BOOT=uboot-sd dry stm32mp257f-dk reads "$S/logs" 2>&1)
rc=$?
check "stm32mp257f-dk reads: rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
# the reads' verdict: the helper's uboot-reads.txt, the typed reset and Linux back
mkreads() { # mkreads DIR VERDICT RC_CYCLE LINE...: a reads run directory
    d=$1 v=$2
    shift 2
    mkok "$d" 1 end "$@"
    echo "reads=1" >> "$d/meta.txt"
    printf 'ok3572-reads: version: answered, 15 bytes, uboot-read-1-version.txt\nok3572-reads: verdict=%s reset=typed\n' "$v" > "$d/uboot-reads.txt"
}
mkreads "$S/ok3572/reads" answered '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/reads" 2>&1)
rc=$?
check "ok3572-c reads replay: every read answered, reset typed, Linux back: reads_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=reads_ok "'
mkreads "$S/ok3572/reads-short" incomplete '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/reads-short" 2>&1)
rc=$?
check "ok3572-c reads replay: a read not answered: reads_failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=reads_failed "'
mkreads "$S/ok3572/reads-notback" answered '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset'
out=$("$B" ok3572-c tally "$S/ok3572/reads-notback" 2>&1)
rc=$?
check "ok3572-c reads replay: no Linux from a new cycle in the console: reads_failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=reads_failed "'
mkreads "$S/ok3572/reads-stranded" answered 5 "$OKA" "$OKB" '=> version'
out=$("$B" ok3572-c tally "$S/ok3572/reads-stranded" 2>&1)
rc=$?
check "ok3572-c reads replay: no ssh from a new boot: no_answer, rc 5" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "rc=5 verdict=no_answer "'
# OK3572_IMAGE_CONSOLE=pstore: the console file to the go, the image's
# console read from the board's pstore after ssh answered from a new boot
out=$(BOARD_UART=file:$S/ok3572.console OK3572_IMAGE_CONSOLE=pstore dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, OK3572_IMAGE_CONSOLE=pstore: rc 0, no Linux awaited in the console file, pstore's console read after ssh from a new boot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "DRY board\$ cat /sys/fs/pstore/console-ramoops-0" &&
          ! hs "$out" | grep -q "scan <rundir>/console.ts --back" && [ "$(okl "sync; reboot")" -lt "$(okl "console-ramoops-0")" ]'
out=$(OK3572_IMAGE_CONSOLE=pstore dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c run, OK3572_IMAGE_CONSOLE=pstore without the file mode: rc 2" [ $? = 2 ]
out=$(BOARD_UART=file:$S/ok3572.console OK3572_IMAGE_CONSOLE=uart dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c run, OK3572_IMAGE_CONSOLE=uart: rc 2" [ $? = 2 ]
OKP='OK3572:B console up (uart0 through the ns16550 driver)'
mkok "$S/ok3572/pstore" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' "$OKP" "$OKM" "$OKE" > "$S/ok3572/pstore/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore" 2>&1)
rc=$?
check "ok3572-c replay, pstore: the console file to the go and the image's end in image-console.txt read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end"'
mkok "$S/ok3572/pstore-wdt" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' "$OKP" "$OKM" 'deqp: Pass x' > "$S/ok3572/pstore-wdt/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore-wdt" 2>&1)
rc=$?
check "ok3572-c replay, pstore: no end line in image-console.txt reads watchdog_reset, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "verdict=watchdog_reset"'
mkok "$S/ok3572/pstore-linux" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' '[    1.777642] Booting Linux on physical CPU 0x0000000000' "$OKP" "$OKM" "$OKE" > "$S/ok3572/pstore-linux/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore-linux" 2>&1)
rc=$?
check "ok3572-c replay, pstore: a Linux console in image-console.txt is not the image's: not done" \
    eval '[ "$rc" != 0 ] && ! hs "$out" | grep -q "verdict=done"'

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
