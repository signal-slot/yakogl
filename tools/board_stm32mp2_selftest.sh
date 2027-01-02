#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board-stm32mp2.sh, the STM32MP257F-DK's one-shot runner (its U-Boot
# environment edited on the host with tools/uboot_env.py: the board has no
# fw_setenv, #1281), without a board: every verb under --dry-run with ssh,
# scp, stty, flock, sudo and fuser stubbed (none may run; no host, address
# or console path in the output), the refusals, the environment edits on a
# synthetic redundant image (hook, unhook, arm, disarm, byte for byte, the
# hook strings pinned), synthetic consoles through the verdict, and the
# redaction of a run directory. No input key: it runs the runner on fake
# images every time.
# gate-row: row: tools   board-stm32mp2.sh dry-run matrix, env edits and replays
# gate-row: run: tools/board_stm32mp2_selftest.sh
#
# board_stm32mp2_selftest.sh - tools/board-stm32mp2.sh without a board
# (tools/check.sh runs it: "tools   board-stm32mp2.sh dry-run matrix, env edits and replays").
#
#   tools/board_stm32mp2_selftest.sh
#
# 1. Every verb under --dry-run against a fake image, with ssh, scp, stty,
#    flock, sudo and fuser replaced by stubs that only record that they were
#    called: each verb exits 0, prints its board commands as "DRY ..." lines
#    (the one-shot's env write and the reboot among them), and no stub may
#    have run; "install" prints the UNDO before any write; nothing is written
#    on the host; no host name, address or console path appears in the output.
# 2. The refusals that need no board: an image without the watchdog marker
#    (to run and to install), one too big for the 256 MiB window, no AArch64
#    header, a bad run name, a run without BOARD_UART (and the blind run
#    MP2_NO_CONSOLE=1 allows) or without BOARD_HOST, an unknown verb; and the
#    device guard on its own, on the DK's real layout (the card mmcblk0, type
#    SD; the eMMC mmcblk1, type MMC, with the same labels): the eMMC's
#    same-label partition, a /boot on a disk of type MMC, a by-partlabel path,
#    a whole disk and every never-written label refused, the card's
#    u-boot-env and bootfs accepted, a partition with the wrong label
#    refused, and an SD card numbered mmcblk1 accepted (the type decides, not
#    the number).
# 3. The environment edits on a synthetic redundant image (built here from
#    the format, as tools/testdata/uboot-env/test_uboot_env.py does: no byte
#    from a board): hook writes preboot=run yako_hook with the hook's
#    variables in one edit and keeps bootcmd as it is in yako_bootcmd_prev,
#    is idempotent, upgrades another version's strings, refuses a foreign
#    hook, refuses a preboot of the environment's own (rc 7, nothing
#    written) and writes no preboot where a person put the bootcmd fallback
#    prefix (that other preboot untouched), never writes bootcmd; unhook
#    gives the variables of the input back (preboot deleted) once bootcmd is
#    ST's again; arm and disarm; a bad CRC
#    and a single-copy layout; the hook strings themselves are pinned; the
#    stock card's shape (copy 1 valid, copy 2 all zero) accepted, the edit in
#    copy 1, a non-zero copy 2 with a bad CRC still refused.
# 4. Replays of synthetic consoles through the verdict (tally): the
#    mp2_identify PASS run is done (rc 0), a FAIL line failed (rc 4), no end
#    line no_end_line with the boot_verdict naming how far it got, PSCI
#    returning psci_returned, a board that did not come back not_back (rc 5),
#    a blind run returned, a one-shot left over rc 6. The layer's reset
#    after a fatal error ("mp2: fatal error: PSCI SYSTEM_RESET ...") is
#    fatal_error (rc 4), never done, through tally and judge alike.
# 5. Redaction of a run directory: host names, addresses and the console's
#    path or bridge become placeholders in the copies.
# 6. A fake board: ssh is a script that logs every command and runs it in a
#    scratch tree (/boot, the u-boot-env partition as a file, /proc/uptime
#    rewritten there; fw_printenv and fw_setenv fail as ST's envtools do
#    without /etc/fw_env.config, so every read of a variable must be the dd
#    read-back decoded on the host; the reboot clears yako_once as U-Boot's
#    hook does, with U-Boot's saveenv (the other copy, flags + 1), and starts
#    a new "uptime"),
#    the console a file with the layer's lines. Through it the live paths run
#    without --dry-run: install (preboot=run yako_hook and the hook's
#    variables in the partition in one write, bootcmd untouched; the
#    pristine image kept, the stock boot files hashed), status reading the
#    hook from preboot, a run that comes back (the
#    verdict line byte for byte, the record, the staged image removed, the
#    one-shot gone), a run whose board never answers again (not_back, rc 5,
#    the NEEDS A PERSON line, one reboot and no retry), the eMMC refused
#    before any write, disarm, and uninstall after which the stock files are
#    byte for byte what they were and the environment's variables the input's.
#    The command log never names the eMMC (mmcblk1), by-partlabel,
#    fw_printenv, fw_setenv, a module, tailscale or sshd, and every dd writes
#    the u-boot-env partition alone. The stock card's shape (copy 2 all zero)
#    installs and runs: the edits land in copy 1, U-Boot's saveenv then makes
#    copy 2 valid and active, and the next arm writes copy 1 with flags 0x04.
#    The fake board's xargs refuses -0 as the DK's BusyBox one does, so
#    install's boot-file record must not need it; a backup left with an empty
#    record counts as a first install.
#    An SD card numbered mmcblk1 is accepted (status reads it). The card
#    renumbered by the reboot (mmcblk2 before, mmcblk0 after, as on
#    2026-11-21): the runner resolves it again and its disarm writes the new
#    number, never the stale one (card_before=, card_after= in meta.txt); a
#    stale node that is not a block device, and a disk of type MMC resolved
#    after the reboot, are REFUSED (rc 7, NEEDS A PERSON) with no write after
#    the reboot. The fake board's "test -b" is isblk. A card whose
#    environment has a preboot of its own: install stops with rc 7 before
#    any write or backup. The console file (BOARD_UART=file:<path>,
#    BOARD_CONSOLE_LOG): a file that grows during the run (its last lines
#    after the board is back) gives a row with the record's verdict, only
#    the bytes appended after the capture started in console.raw and
#    console.txt, console_capture=file, the path nowhere; the same without
#    the end line is no_end_line after RUN_BOUND s; a fatal-error reset in
#    it is fatal_error. Its dry run follows the file and opens no bridge.
# 7. The expected-watchdog run (run --expect-watchdog, the hang option of
#    mp2_hello): the dry run waits WDOG_BOUND, replays of consoles with the
#    hang line give watchdog_reset only when the banner and the hang line
#    were seen, no PSCI line followed and the board came back; the fake board
#    runs it live.
# 8. MP2_HOLD_S: the dry run's wait is extended by the hold, a bad value is
#    refused (rc 2), the live run prints the "hold:" line once the PASS line
#    shows, records hold_s and the extended wait_bound, keeps the verdict
#    line; without it no "hold:" line and no hold_s (cases in 1/2 and 6).
# 9. The runner-safety-audit gaps (the G numbers in the checks' names):
#    bootcmd is ST's and never written (G4: install reaches the hook through
#    the runner-owned preboot instead; the bootcmd prefix is the fallback a
#    person types, and uninstall stops with NEEDS A PERSON, rc 7, while
#    bootcmd carries it); the card is the SD card /boot is on by
#    its sysfs type, whatever its number (G1); ssh is strict
#    about the host key and records none (G7); a reboot that did not happen
#    is disarmed and reported not_rebooted, not NEEDS A PERSON (G10); the
#    lock's watchdog TERM during the reboot's ssh ends the run at once
#    through its undo, a TERM during an environment write lets the write
#    finish, a SIGKILL leaves the state file that the next run shows and
#    disarm clears (G11); the UNDO before staging, cut-off copies (.part),
#    a board read that fails is not "unset", the lock's HOLD_MAX over the
#    run's own bounds, the cycle's own disarm, uninstall's UNDO and its
#    check of the stock files before the record goes.
# 10. The board's sessions (common_prechecks, tools/board-session-lib.sh):
#    our own ssh seen from a forwarding address is ours, a third address is
#    refused with the same message, an empty seen address keeps the old rule
#    (only this host's addresses are ours); the dry run reads the seen
#    address right after who and without MP2_SUDO.
# 11. MP2_RAMLOG=1 (cases in 1, 3 and 6): the dry run prints the UNDO's
#    ramlog line before the arm's one edit, which carries
#    preboot=run yako_ramlog; run yako_hook, the snippet of
#    probes/stm32mp257f_dk/ramlog/uboot_snippet.txt and the .config's
#    address and size, and after the reboot the ring save off, ramlog.bin
#    read and deleted, the bootfs list and stock files checked and the
#    decode, in that order; an image without CONFIG_YAKOGL_RAMLOG=y, without
#    a .config, or with the ring in the load window is refused (rc 3);
#    MP2_RAMLOG=yes is rc 2. The env edits: disarm, unhook and hook over a
#    ring save left in the environment take it away. On the fake board (its
#    reboot saves state/ramlog.src as /boot/yakogl/ramlog.bin when preboot
#    is the ring save, as U-Boot's ext4write would): a blind run's verdict
#    from the decoded ring (blind, console=ramlog, row_eligible=no), the
#    ring save gone and ramlog.bin pulled and removed afterwards; no
#    ramlog.bin gives verdict=done boot_verdict=unknown result=none; with a
#    console the console decides and the ring is kept as ramlog.txt; a ring
#    save left behind makes the next run refuse and disarm remove it; a TERM
#    while armed writes the pre-arm environment (preboot included) back.
# 12. The P10 gaps G3, G6, G7 and restore (runner-p10-gaps): the image's
#    yk-record lines (consoles in tools/testdata/mp2-env-yk-record/) give
#    result=record:<KIND> and resets=, record= after back_after; a fail or
#    FAULT record is failed, an invalid one bad_record, garbled lines no
#    record (the line as before); the NEEDS A PERSON line after not_back
#    names one warm reset through the farm's reset resource and says not to
#    run again (tally and live); the G7 comment at the card lookup; restore
#    prints the undo lines with the card's u-boot-env resolved now (the
#    renumbered card's mmcblk2p7, never the stale mmcblk0p7), runs no dd and
#    writes nothing, and refuses (rc 3, no undo line) when /boot resolves to
#    the eMMC; its code path has dd only inside echo.
#    yakogl-tools decodes the records: YAKOGL_TOOLS, else built here once.
# 13. MP2_SDLOG=1, the console ring on raw sectors of the boot card (cases
#    at the end): probes/stm32mp257f_dk/sdlog/gen_testdata.py builds a card
#    of the DK's size and layout (sparse) and the rings; gpt_range.py on its
#    GPT accepts the default range and refuses a range in a partition, over
#    the primary or the backup GPT, a card of another size and a header that
#    does not check. The dry run prints, in order, the card's facts, the GPT
#    read and its check, the UNDO's sdlog line, the one blanking write
#    against the resolved card and its read-back, then staging; after the
#    reboot the GPT again, the range's read, the decode and the blank again.
#    MP2_SDLOG=yes, with MP2_RAMLOG=1 and for probe are rc 2; an image
#    without CONFIG_YAKOGL_STM32MP2_SDLOG=y rc 3. On the fake board (its
#    reboot copies state/sdlog.src to the card as the image would) the
#    verdict lines are those of sdlog/testdata/<case>.want: ok (a row,
#    console=sdlog), noend (not a row), stale-blank (an earlier run's ring
#    on the card and no new one: sdlog=missing, the stale text read nowhere),
#    truncated, and a range overlapping userfs or the backup GPT refused
#    before any write. The only whole-disk writes are the blank of the
#    range's first sector before the arm and after the read; the GPT and
#    the rest of the ring are as they were.
# Prints "board_stm32mp2_selftest: N checks, F failed"; exit 0 only when F is
# 0 and every check line ran (tools/selftest_checks.sh). About 90 s (the live runs poll every 5 s; the
# watchdog case waits 12 s, and longer on a host too slow to reach the fake
# reboot in 12 s).
set -uo pipefail
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
B="$HERE/board-stm32mp2.sh"
# shellcheck source=tools/selftest_checks.sh
. "$HERE/selftest_checks.sh"
checks_sites check same shape

S=$(mktemp -d)
trap 'rm -rf "$S"' EXIT
n=0
fails=0
check() { # check DESCRIPTION COMMAND...
    checks_ran
    local what=$1
    shift
    n=$((n + 1))
    if "$@"; then
        echo "  PASS  $what"
    else
        echo "  FAIL  $what"
        fails=$((fails + 1))
        # MP2_SELFTEST_DEBUG=1: the last captured output, for a failing check
        [ "${MP2_SELFTEST_DEBUG:-0}" = 1 ] && [ -n "${out:-}" ] && sed 's/^/        | /' <<<"$out" | head -40
    fi
}
same() { # same DESCRIPTION FILE-A FILE-B
    checks_ran
    local what=$1
    n=$((n + 1))
    if [ -s "$2" ] && cmp -s "$2" "$3"; then
        echo "  PASS  $what"
    else
        echo "  FAIL  $what"
        cmp "$2" "$3" 2>&1 | head -3 | sed 's/^/        /'
        fails=$((fails + 1))
    fi
}
unset BOARD_HOST BOARD_UART MP2_NO_CONSOLE MP2_NO_WATCHDOG MP2_SUDO MP2_ENV_OFFSET MP2_ENV_OFFSET2 MP2_ENV_SIZE \
    MP2_BACKUP_DIR RUN_BOUND RETURN_BOUND BOARD_END_RE LOCK BOARD_LOCK LOCK_WAIT HOLD_MAX

# one describe for every runner call below (they take it from BOARD_BUILD_ID)
BOARD_BUILD_ID=$(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown)
export BOARD_BUILD_ID
echo "board_stm32mp2_selftest: build $BOARD_BUILD_ID"
# the record decoder the runner calls for a yk-record line (as tools/board/selftest/lib.sh builds it)
if [ -z "${YAKOGL_TOOLS:-}" ]; then
    (cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "board_stm32mp2_selftest: cannot build yakogl-tools"; exit 1; }
    YAKOGL_TOOLS=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/debug/yakogl-tools
fi
[ -x "$YAKOGL_TOOLS" ] || { echo "board_stm32mp2_selftest: no $YAKOGL_TOOLS"; exit 1; }
export YAKOGL_TOOLS
YKR=$REPO/tools/testdata/mp2-env-yk-record

# ---- fake images: the AArch64 Image header, image_size, a marker ------------
mkimg() { # mkimg FILE FOOTPRINT MARKER [NOHEADER]
    local le
    le=$(printf '%016x' "$2" | sed -E 's/(..)(..)(..)(..)(..)(..)(..)(..)/\\x\8\\x\7\\x\6\\x\5\\x\4\\x\3\\x\2\\x\1/')
    {
        head -c 16 /dev/zero
        printf '%b' "$le"
        head -c 32 /dev/zero
        if [ -n "${4:-}" ]; then printf 'XXXX'; else printf 'ARMd'; fi
        head -c 1000 /dev/zero
        printf '%s\0*** Booting Zephyr OS build selftest ***\0' "$3"
    } > "$1"
}
mkdir -p "$S/img"
mkimg "$S/img/mp2.bin" 4194304 'gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xb200005a, timeout 32 s'
mkimg "$S/img/nomarker.bin" 4194304 'mp2: no watchdog armed by this image'
mkimg "$S/img/huge.bin" $((300 * 1024 * 1024)) 'gc_wdog_arm: armed'
mkimg "$S/img/noheader.bin" 4194304 'gc_wdog_arm: armed' 1
# MP2_RAMLOG=1 images: a build directory's zephyr.bin with its .config
# (older than the image, as a build leaves them): the ring on at ramlog-study's
# address, the ring off, and the ring inside the load window
for v in imgr imgn imgw; do mkdir -p "$S/$v"; cp "$S/img/mp2.bin" "$S/$v/zephyr.bin"; done
printf 'CONFIG_YAKOGL_RAMLOG=y\nCONFIG_YAKOGL_RAMLOG_ADDR=0xb0100000\nCONFIG_YAKOGL_RAMLOG_SIZE=0x10000\n' > "$S/imgr/.config"
printf '# CONFIG_YAKOGL_RAMLOG is not set\n' > "$S/imgn/.config"
printf 'CONFIG_YAKOGL_RAMLOG=y\nCONFIG_YAKOGL_RAMLOG_ADDR=0xafff8000\nCONFIG_YAKOGL_RAMLOG_SIZE=0x10000\n' > "$S/imgw/.config"
touch -d '2001-09-09 01:46:40' "$S/imgr/.config" "$S/imgn/.config" "$S/imgw/.config"
RL_PREBOOT='run yako_ramlog; run yako_hook'
# in_order TEXT STRING...: each STRING (fixed) on a line of TEXT after the previous one's
in_order() {
    local text=$1 s l last=0
    shift
    for s in "$@"; do
        l=$(grep -nF -- "$s" <<<"$text" | cut -d: -f1 | awk -v a="$last" '$1 > a { print; exit }')
        [ -n "$l" ] || return 1
        last=$l
    done
}

# ---- stubs: any of these running is a failure of --dry-run --------------------
mkdir -p "$S/stub"
for c in ssh scp stty flock sudo fuser; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$S" > "$S/stub/$c"
    chmod +x "$S/stub/$c"
done
dry() { PATH="$S/stub:$PATH" "$B" --dry-run "$@"; }
untouched() { [ ! -s "$S/touched" ]; }
# the names a dry run must never print (a fake host and console; the runner
# scrubs them, and the dry run itself names only placeholders). The fixtures
# are shapes the release redaction scan does not count (no login@host, no
# serial-bridge port, documentation addresses only).
FAKE_HOST=mp2board.example.lab
FAKE_UART=bridgehost.example.lab:40001
leaks() { grep -qE 'mp2board|bridgehost|40001|example\.lab' <<<"$1"; }

echo "== 1. every verb under --dry-run (stubs record any board access)"
for verb in status install uninstall disarm; do
    out=$(BOARD_HOST=$FAKE_HOST dry "$verb" 2>&1)
    rc=$?
    check "$verb: rc 0, DRY board lines, no host name in the output" \
        eval '[ "$rc" = 0 ] && grep -q "^DRY board" <<<"$out" && ! leaks "$out"'
done
out=$(BOARD_HOST=$FAKE_HOST dry install 2>&1)
check "install: the UNDO (the dd of the pristine image back) is printed before the env write" \
    eval 'u=$(grep -n "UNDO, should anything" <<<"$out" | cut -d: -f1); w=$(grep -n "dd of=/dev/mmcblk0p7" <<<"$out" | head -1 | cut -d: -f1);
          [ -n "$u" ] && [ -n "$w" ] && [ "$u" -lt "$w" ]'
check "install: the pristine image is kept on the host and on the card, the stock boot files hashed" \
    eval 'grep -q "u-boot-env.bin" <<<"$out" && grep -q "boot-sha256.txt" <<<"$out" && grep -q "cp <env.bin> .*/records/stm32mp257f-dk/uboot-env/" <<<"$out"'
check "install: the env write covers only the two copies (seek 0x7c000/512 = 992, 16 KiB), read back by dd and compared and decoded on the host" \
    eval 'grep -q "head -c 16384 | ssh BOARD .*dd of=/dev/mmcblk0p7 bs=512 seek=992 conv=fsync" <<<"$out" &&
          grep -q "^DRY board\$ dd if=/dev/mmcblk0p7 bs=64k status=none   # > host <env.back>: must equal the host image byte for byte" <<<"$out" &&
          grep -q "^DRY host\$ python3 tools/uboot_env.py ... print <env.back> preboot yako_addr yako_part   # must show the edit (install)" <<<"$out"'
check "dry runs: no verb sends fw_printenv or fw_setenv to the board (ST's envtools cannot start)" \
    eval 'a=$(for v in status install uninstall disarm; do BOARD_HOST=$FAKE_HOST dry "$v" 2>&1; done; BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2.bin" "$S/logs" 2>&1);
          grep -q "^DRY board\$ dd if=" <<<"$a" && ! grep "^DRY board" <<<"$a" | grep -q "fw_printenv\|fw_setenv"'
check "install: the hook's variables: yako_addr 0xa0000000 and yako_part from /boot's partition (8)" \
    eval 'grep -q "yako_addr=0xa0000000 yako_part=8" <<<"$out"'
check "install (preboot): the one env write sets preboot=run yako_hook with the yako_* variables, the UNDO naming preboot first, no NEEDS A PERSON stop" \
    eval 'l=$(grep -n "uboot_env.py .* set <env.bin> <env.new> '"'"'preboot=run yako_hook'"'"' '"'"'yako_hook=" <<<"$out" | cut -d: -f1);
          u=$(grep -n "UNDO, should anything" <<<"$out" | cut -d: -f1); w=$(grep -n "^DRY host\$ tail .* ssh BOARD .*dd of=/dev/mmcblk0p7" <<<"$out" | head -1 | cut -d: -f1);
          [ -n "$l" ] && [ -n "$u" ] && [ -n "$w" ] && [ "$u" -lt "$l" ] && [ "$l" -lt "$w" ] &&
          grep -q "uninstall, which deletes preboot and the yako_\* variables" <<<"$out" && grep -q "preboot only where the environment has none" <<<"$out" && ! grep -q "NEEDS A PERSON" <<<"$out"'
check "install: the lock is taken, the sessions read (who), the mount of /boot and the card's labels read" \
    eval 'grep -q "board_lock.sh" <<<"$out" && grep -q "^DRY board\$ who" <<<"$out" && grep -q "findmnt -n -v -o SOURCE,FSTYPE -T /boot" <<<"$out" && grep -q "lsblk -rno PATH,PARTLABEL" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST MP2_SUDO="sudo -n " dry install 2>&1)
check "install with MP2_SUDO: the board commands carry the prefix" eval 'grep -q "sudo -n dd if=/dev/mmcblk0p7" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry install 2>&1)
check "install (G4): the edit never names bootcmd (ST's variable); yako_bootcmd_prev is recorded" \
    eval 'l=$(grep "uboot_env.py .* set <env.bin>" <<<"$out"); [ -n "$l" ] && ! grep -q "'"'"'bootcmd=" <<<"$l" && grep -q "yako_bootcmd_prev=" <<<"$l" && grep -q "bootcmd is ST.s: never written" <<<"$l"'
check "install (G1): the card is the disk /boot is on, and its sysfs type is read" \
    eval 'grep -q "/sys/block/\${p##\*/}/device/type" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry uninstall 2>&1)
check "uninstall: preboot and the variables unset (bootcmd never written), the UNDO first, the stock files checked, then the staging directory removed" \
    eval 'grep -q "unset <env.bin> <env.new> preboot yako_hook yako_mmc yako_addr yako_part yako_bootcmd_prev yako_once yako_file yako_ramlog yako_ramlog_addr yako_ramlog_size   # preboot only when it is .run yako_hook. or .run yako_ramlog; run yako_hook., a run.s ring save (another is never touched); bootcmd is ST.s: never written" <<<"$out" &&
          u=$(grep -n "UNDO, should the uninstall" <<<"$out" | cut -d: -f1); w=$(grep -n "dd of=" <<<"$out" | head -1 | cut -d: -f1);
          c=$(grep -n "sha256sum -c /boot/yakogl/backup/boot-sha256.txt" <<<"$out" | cut -d: -f1); r=$(grep -n "rm -rf /boot/yakogl" <<<"$out" | cut -d: -f1);
          [ -n "$u" ] && [ -n "$w" ] && [ -n "$c" ] && [ -n "$r" ] && [ "$u" -lt "$w" ] && [ "$c" -lt "$r" ] && ! grep -q "bootcmd=<" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry disarm 2>&1)
check "disarm: yako_once and yako_file unset, the staged once-*.bin and a cut-off copy's once-*.bin.part removed, then listed empty" \
    eval 'grep -q "unset <env.bin> <env.new> yako_once yako_file" <<<"$out" && grep -q "rm -f /boot/yakogl/once-\*.bin /boot/yakogl/once-\*.bin.part" <<<"$out" &&
          grep -q "ls /boot/yakogl/once-\* 2>/dev/null   # must print nothing" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry status 2>&1)
check "status: the partition read by dd, bootcmd and the yako_* variables decoded on the host, the install state, the stock boot files checked" \
    eval 'grep -q "^DRY board\$ dd if=/dev/mmcblk0p7 bs=64k status=none" <<<"$out" && grep -q "print <env.bin> bootcmd bootdelay boot_targets preboot yako_hook" <<<"$out" &&
          grep -q "^install: ok" <<<"$out" && grep -q "sha256sum -c /boot/yakogl/backup/boot-sha256.txt" <<<"$out"'
check "status (preboot): the hook state read from preboot (decoded with bootcmd), 'install: ok' with bootcmd as ST has it, no line for a person" \
    eval 'grep -q "decoded there: uboot_env.py print bootcmd preboot yako_hook" <<<"$out" && grep -q "^install: ok" <<<"$out" && ! grep -q "a person types" <<<"$out"'

out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry probe "$S/logs" 2>&1)
rc=$?
check "probe (bridge): rc 0, the bridge probed as <BOARD_UART>, the lock, the pre-checks, no reboot, no leak" \
    eval '[ "$rc" = 0 ] && grep -q "am62p_netboot_uart.py probe <BOARD_UART>" <<<"$out" && grep -q "board_lock.sh" <<<"$out" &&
          grep -q "probe: the pre-checks passed" <<<"$out" && ! grep -q "systemctl reboot" <<<"$out" && ! leaks "$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2.bin" "$S/logs" trial 2>&1)
rc=$?
check "run (bridge): rc 0, the image checked (sha256, footprint), the boot command 'sync; systemctl reboot'" \
    eval '[ "$rc" = 0 ] && grep -q "image sha256 $(sha256sum "$S/img/mp2.bin" | cut -c1-16) footprint 4194304" <<<"$out" && grep -q "^DRY board\$ sync; systemctl reboot" <<<"$out"'
check "run: the order is stage, read back, capture, arm, reboot, wait, one-shot gone, staged image removed" \
    eval 'o=$(grep -nE "cat > /boot/yakogl/once-trial-|drop_caches|am62p_netboot_uart.py capture|set <env.bin> <env.new> yako_once=trial-|dd of=/dev/mmcblk0p7|systemctl reboot|wait until ssh answers from a new boot|yako_once must be unset|rm -f /boot/yakogl/once-trial-" <<<"$out" | cut -d: -f1 | paste -sd" " -);
          [ "$(wc -w <<<"$o")" = 9 ] && [ "$(tr " " "\n" <<<"$o" | sort -n | paste -sd" " -)" = "$o" ]'
check "run: the hook must be installed, no one-shot pending, no leftover image, the free space of /boot read" \
    eval 'grep -q "decoded there: uboot_env.py print bootcmd preboot yako_hook" <<<"$out" && grep -q "decoded there: uboot_env.py print yako_once$" <<<"$out" && grep -q "ls /boot/yakogl/once-\* " <<<"$out" && grep -q "df -B1 --output=avail /boot" <<<"$out"'
check "run: the UNDO ('disarm') is printed before the image is staged, and names the cut-off copy" \
    eval 'u=$(grep -n "UNDO, should this run be cut off" <<<"$out" | cut -d: -f1); s=$(grep -n "cat > /boot/yakogl/once-trial-" <<<"$out" | cut -d: -f1);
          [ -n "$u" ] && [ -n "$s" ] && [ "$u" -lt "$s" ] && grep -q "tools/board-stm32mp2.sh disarm   # unsets yako_once and yako_file, removes /boot/yakogl/once-\*.bin and once-\*.bin.part" <<<"$out"'
check "run: the lock's HOLD_MAX covers the wait, the copy and the checks (300 + 900 + 300 = 1500)" grep -q "HOLD_MAX=1500," <<<"$out"
check "run (G10): the wait names the reboot grace (the old boot still answering: not_rebooted, disarmed)" grep -q "min(90, 300) s: not_rebooted, disarmed" <<<"$out"
check "run: the one-shot names the staged file as U-Boot sees it (/yakogl/once-<token>.bin) and waits <= 300 s" \
    eval 'grep -q "yako_file=/yakogl/once-trial-" <<<"$out" && grep -q "<= 300 s" <<<"$out"'
check "run: no host, address or console path in the output; nothing written on the host; no stub ran" \
    eval '! leaks "$out" && [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART RUN_BOUND=200 RETURN_BOUND=100 dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
check "run: RUN_BOUND and RETURN_BOUND set the wait; the name defaults to the image's" \
    eval 'grep -q "<= 300 s" <<<"$out" && grep -q "mp2: build" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=/dev/ttyFAKE0 dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "run (device): rc 0, stty on <BOARD_UART>, the line reader, no bridge command, no device path printed" \
    eval '[ "$rc" = 0 ] && grep -q "stty -F <BOARD_UART> 115200" <<<"$out" && grep -q "read <BOARD_UART> line by line" <<<"$out" &&
          ! grep -q "am62p_netboot_uart.py" <<<"$out" && ! grep -q "ttyFAKE0" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_CONSOLE_LOG=$S/dry-console.example.lab dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "run (console file, BOARD_CONSOLE_LOG): rc 0, the file checked and followed as <BOARD_UART>, no bridge probe, no path in the output, no file made in --dry-run" \
    eval '[ "$rc" = 0 ] && grep -q "^DRY host\$ test the console file <BOARD_UART>" <<<"$out" && grep -q "^DRY host\$ follow <BOARD_UART> from its size now" <<<"$out" &&
          ! grep -q "am62p_netboot_uart.py\|stty" <<<"$out" && ! grep -q "dry-console" <<<"$out" && ! leaks "$out" && [ ! -e "$S/dry-console.example.lab" ] && untouched'
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "run (blind, MP2_NO_CONSOLE=1): rc 0, no probe, no capture" \
    eval '[ "$rc" = 0 ] && ! grep -q "am62p_netboot_uart.py" <<<"$out" && ! grep -q "stty" <<<"$out"'
# MP2_RAMLOG=1 (blind): the undo naming the ramlog preboot before the arm's edit
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_RAMLOG=1 dry run "$S/imgr/zephyr.bin" "$S/logs" rl 2>&1)
rc=$?
check "ramlog dry run (blind): rc 0; the UNDO's ramlog line (preboot back to run yako_hook, ramlog.bin removed) before the arm's edit, which sets the ramlog preboot" \
    eval '[ "$rc" = 0 ] && u=$(grep -n "(MP2_RAMLOG=1) the arm also sets preboot=.run yako_ramlog; run yako_hook. .*puts preboot=run yako_hook back, unsets yako_ramlog yako_ramlog_addr yako_ramlog_size and removes /boot/yakogl/ramlog.bin" <<<"$out" | cut -d: -f1) &&
          e=$(grep -n "set <env.bin> <env.new> yako_once=rl-.* .preboot=run yako_ramlog; run yako_hook." <<<"$out" | cut -d: -f1) && [ -n "$u" ] && [ -n "$e" ] && [ "$u" -lt "$e" ] && untouched'
check "ramlog dry run: the arm's one edit carries the snippet (magic check, ext4write to /yakogl/ramlog.bin, mw.l) and the .config's address and size; the read-back expects them" \
    eval 'grep "set <env.bin> <env.new> yako_once=rl-" <<<"$out" | grep -qF "'"'"'yako_ramlog=if itest.l *\${yako_ramlog_addr} == 0x474C4B59; then if ext4write mmc \${boot_instance}:\${yako_part} \${yako_ramlog_addr} /yakogl/ramlog.bin \${yako_ramlog_size}; then" &&
          grep "set <env.bin> <env.new> yako_once=rl-" <<<"$out" | grep -qF "'"'"'yako_ramlog_addr=0xb0100000'"'"' '"'"'yako_ramlog_size=0x10000'"'"'" &&
          grep -q "print <env.back> yako_once yako_file preboot yako_ramlog_addr yako_ramlog_size   # must show the edit (arm)" <<<"$out"'
check "ramlog dry run: after the reboot, in order: the ring save off (preboot=run yako_hook), ramlog.bin read and deleted, the bootfs list and stock files checked, the decode into console.txt, then the staged image removed" \
    in_order "$(sed -n '/yako_once must be unset/,$p' <<<"$out")" "yako_once must be unset" "the ring save off" "cat /boot/yakogl/ramlog.bin" \
        "rm -f /boot/yakogl/ramlog.bin" "find . -xdev" "sha256sum -c /boot/yakogl/backup/boot-sha256.txt" \
        "ramlog_decode.py <rundir>/ramlog.bin > <rundir>/ramlog.txt   # console.txt, console_source=ramlog" "rm -f /boot/yakogl/once-rl-"
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_RAMLOG=1 dry run "$S/imgn/zephyr.bin" "$S/logs" 2>&1)
rc=$?
check "ramlog: an image built without CONFIG_YAKOGL_RAMLOG=y is REFUSED (rc 3) before the board is touched" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: MP2_RAMLOG=1, but .* was not built with CONFIG_YAKOGL_RAMLOG=y" <<<"$out" && ! grep -q "^DRY board" <<<"$out" && untouched'
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_RAMLOG=1 dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "ramlog: an image with no .config beside it is REFUSED (rc 3), naming MP2_RAMLOG_CONFIG" \
    eval '[ "$rc" = 3 ] && grep -q "needs the image.s Zephyr .config" <<<"$out" && grep -q MP2_RAMLOG_CONFIG <<<"$out" && ! grep -q "^DRY board" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_RAMLOG=1 dry run "$S/imgw/zephyr.bin" "$S/logs" 2>&1)
rc=$?
check "ramlog: a ring overlapping the load window is REFUSED (rc 3); MP2_RAMLOG=yes is a usage error (rc 2)" \
    eval '[ "$rc" = 3 ] && grep -q "overlaps the image.s load window" <<<"$out" && ! grep -q "^DRY board" <<<"$out" &&
          { BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_RAMLOG=yes dry run "$S/imgr/zephyr.bin" "$S/logs" >/dev/null 2>&1; [ $? = 2 ]; }'
out=$(BOARD_HOST=$FAKE_HOST dry disarm 2>&1)
check "ramlog: disarm also unsets yako_ramlog*, puts the ramlog preboot back and removes /boot/yakogl/ramlog.bin" \
    eval 'grep -q "unset yako_ramlog yako_ramlog_addr yako_ramlog_size; preboot=run yako_hook where it is .run yako_ramlog; run yako_hook." <<<"$out" && grep -q "rm -f /boot/yakogl/once-\*.bin /boot/yakogl/once-\*.bin.part /boot/yakogl/ramlog.bin && ! test -e /boot/yakogl/ramlog.bin" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_NO_WATCHDOG=1 dry run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "run of an image without the marker, MP2_NO_WATCHDOG=1: rc 0 with the WARNING" eval '[ "$rc" = 0 ] && grep -q "WARNING: MP2_NO_WATCHDOG=1" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run --expect-watchdog "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "run --expect-watchdog: rc 0, the wait is WDOG_BOUND (default 120 s), not RUN_BOUND + RETURN_BOUND" \
    eval '[ "$rc" = 0 ] && grep -q "<= 120 s" <<<"$out" && ! grep -q "<= 300 s" <<<"$out" && ! leaks "$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART WDOG_BOUND=90 RUN_BOUND=200 dry run --expect-watchdog "$S/img/mp2.bin" "$S/logs" wdog 2>&1)
check "run --expect-watchdog: WDOG_BOUND sets the wait" eval 'grep -q "<= 90 s" <<<"$out"'
check "dry runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

echo "== 2. refusals that need no board"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_HOLD_S=30 dry run "$S/img/mp2.bin" "$S/logs" hold 2>&1)
rc=$?
check "dry run with MP2_HOLD_S=30: rc 0, the wait is RUN_BOUND + RETURN_BOUND + 30 (<= 330 s), no hold line yet" \
    eval '[ "$rc" = 0 ] && grep -q "<= 330 s" <<<"$out" && ! grep -q "^hold:" <<<"$out"'
check "dry run with MP2_HOLD_S=30: the lock's HOLD_MAX grows with the hold (1530)" grep -q "HOLD_MAX=1530," <<<"$out"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_REBOOT_GRACE=soon dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "MP2_REBOOT_GRACE that is not whole seconds: rc 2, named" eval '[ "$rc" = 2 ] && grep -q "MP2_REBOOT_GRACE must be whole seconds" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_HOLD_S=30 WDOG_BOUND=90 dry run --expect-watchdog "$S/img/mp2.bin" "$S/logs" holdw 2>&1)
check "dry run --expect-watchdog with MP2_HOLD_S=30: the wait is WDOG_BOUND + 30 (<= 120 s)" eval 'grep -q "<= 120 s" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_HOLD_S=abc dry run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "MP2_HOLD_S that is not whole seconds: rc 2, named" eval '[ "$rc" = 2 ] && grep -q "MP2_HOLD_S must be whole seconds" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "an image without the watchdog marker: rc 3, REFUSED, names the marker and MP2_NO_WATCHDOG" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED" <<<"$out" && grep -q "gc_wdog_arm: armed" <<<"$out" && grep -q MP2_NO_WATCHDOG <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/huge.bin" "$S/logs" 2>&1)
rc=$?
check "an image of 300 MiB: rc 3, does not fit 0xa0000000..0xb0000000" eval '[ "$rc" = 3 ] && grep -q "does not fit 0xa0000000..0xb0000000" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/noheader.bin" "$S/logs" 2>&1)
rc=$?
check "an image without the AArch64 header: rc 3" eval '[ "$rc" = 3 ] && grep -q "no AArch64 Image header" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2.bin" "$S/logs" 'bad name' 2>&1)
rc=$?
check "a run name with a space: rc 2" eval '[ "$rc" = 2 ] && grep -q "letters, digits" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST "$B" run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "a real run without BOARD_UART: rc 2 before the board is touched, names MP2_NO_CONSOLE" \
    eval '[ "$rc" = 2 ] && grep -q "set BOARD_UART" <<<"$out" && grep -q MP2_NO_CONSOLE <<<"$out" && untouched'
out=$(BOARD_UART=$FAKE_UART PATH="$S/stub:$PATH" "$B" run "$S/img/mp2.bin" "$S/logs" 2>&1)
rc=$?
check "a real run without BOARD_HOST: rc 2 before the board is touched, names BOARD_HOST and the lease" \
    eval '[ "$rc" = 2 ] && grep -q "set BOARD_HOST" <<<"$out" && grep -q "lease" <<<"$out" && untouched'
for verb in status install uninstall disarm; do
    out=$(PATH="$S/stub:$PATH" "$B" "$verb" 2>&1)
    rc=$?
    check "a real $verb without BOARD_HOST: rc 2, nothing touched" eval '[ "$rc" = 2 ] && grep -q "set BOARD_HOST" <<<"$out" && untouched'
done
out=$(BOARD_HOST=$FAKE_HOST dry install "$S/img/nomarker.bin" 2>&1)
rc=$?
check "install with an image without the marker: rc 3, REFUSED before any board line" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED" <<<"$out" && ! grep -q "^DRY" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry install "$S/img/mp2.bin" 2>&1)
rc=$?
check "install <image> (dry run): rc 0, the UNDO before the first change command (every dd of=, cp, mkdir and uboot_env.py set)" \
    eval 'u=$(grep -n "UNDO, should anything" <<<"$out" | cut -d: -f1); w=$(grep -nE "dd of=|mkdir -p|cp <env.bin>|uboot_env.py .* set" <<<"$out" | head -1 | cut -d: -f1);
          [ "$rc" = 0 ] && [ -n "$u" ] && [ -n "$w" ] && [ "$u" -lt "$w" ] && grep -q "tools/board-stm32mp2.sh uninstall" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST dry nosuchverb 2>&1)
rc=$?
check "an unknown verb: rc 2, the usage names run, install [image] and selftest" \
    eval '[ "$rc" = 2 ] && grep -q "tools/board-stm32mp2.sh \[--dry-run\] run" <<<"$out" && grep -q "install \[image\]" <<<"$out" && grep -q "tools/board-stm32mp2.sh selftest" <<<"$out"'
check "the selftest verb runs this script" grep -q '^selftest) exec bash "$HERE/board_stm32mp2_selftest.sh" ;;' "$B"
out=$("$B" 2>&1)
check "no arguments: rc 2" [ $? = 2 ]
check "the refusals touched no stub and wrote nothing" eval '[ ! -e "$S/logs" ] && untouched'

# G7: the comment at the card lookup; restore's code path (P10 gaps)
check "P10 G7: the card lookup (where_env) carries the comment that mmcblkN names move across a one-shot reboot, so devices are found by label, never by a fixed name" \
    eval 'c=$(awk "/^where_env\(\) \{/ { exit } { print }" "$B" | tail -8); grep -q "P10 gap G7: mmcblkN names move across a one-shot reboot" <<<"$c" && grep -q "mmcblk0 before it and mmcblk2 after it" <<<"$c" && grep -q "never found by a fixed name" <<<"$c" && grep -q "PARTLABEL" <<<"$c"'
rs=$(sed -n "/^cmd_restore() {/,/^}/p" "$B")
check "restore: its code path runs no dd and writes nothing: every line naming dd is an echo, no b/fgw/mp2_ssh/env_write/env_push/rm/cp/redirect to the board" \
    eval '[ -n "$rs" ] && ! grep -E "(^|[^a-z_])dd " <<<"$rs" | grep -vqE "^ *echo " && ! grep -qE "(^|[^a-z_])(b|fgw|mp2_ssh|b_ssh|env_write|env_push|env_restore|take_lock|meta) " <<<"$rs" &&
          ! grep -E "(^| )(rm|cp|mv|tee|dd) " <<<"$rs" | grep -vqE "^ *echo "'
out=$(BOARD_HOST=$FAKE_HOST dry restore "$S/no-such-image.bin" 2>&1)
rc=$?
check "restore: an image that is not there: rc 2, no undo line, no stub" eval '[ "$rc" = 2 ] && grep -q "restore: no image" <<<"$out" && ! grep -q "dd of=" <<<"$out" && untouched'
head -c 4096 /dev/zero > "$S/restore-short.bin"
out=$(BOARD_HOST=$FAKE_HOST dry restore "$S/restore-short.bin" 2>&1)
rc=$?
check "restore: an image shorter than the copies' end: rc 2, no undo line" eval '[ "$rc" = 2 ] && grep -q "shorter than the environment.s end" <<<"$out" && ! grep -q "dd of=" <<<"$out" && untouched'

# the device guard alone (dev_guard, its constants and die, extracted by
# name as section 5 does), on the DK's layout as dk-linux-baseline read it
# under ST's Linux: the microSD is mmcblk0 (sysfs type SD, /boot = p8,
# u-boot-env = p7, the card's labels as #1281 lists them); the eMMC is
# mmcblk1 (type MMC, not booted) with the same labels, its u-boot-env p5
# (the rest of EMMC_TABLE's numbering is this fixture's, not read)
CARD_TABLE='/dev/mmcblk0
/dev/mmcblk0p1 fsbla1
/dev/mmcblk0p2 fsbla2
/dev/mmcblk0p3 metadata1
/dev/mmcblk0p4 metadata2
/dev/mmcblk0p5 fip-a
/dev/mmcblk0p6 fip-b
/dev/mmcblk0p7 u-boot-env
/dev/mmcblk0p8 bootfs
/dev/mmcblk0p9 vendorfs
/dev/mmcblk0p10 rootfs
/dev/mmcblk0p11 userfs'
EMMC_TABLE='/dev/mmcblk1
/dev/mmcblk1p1 metadata1
/dev/mmcblk1p2 metadata2
/dev/mmcblk1p3 fip-a
/dev/mmcblk1p4 fip-b
/dev/mmcblk1p5 u-boot-env
/dev/mmcblk1p6 bootfs
/dev/mmcblk1p7 vendorfs
/dev/mmcblk1p8 rootfs
/dev/mmcblk1p9 userfs'
guard() { # guard DEV WANT-LABEL [TABLE [CARD [TYPE]]]: the guard's rc and message
    bash -c '
set -uo pipefail
B=$1; dev=$2; want=$3; PART_TABLE=$4; CARD_DISK=$5; CARD_TYPE=$6; TAG=guard
eval "$(sed -n "/^NEVER_LABELS=/p; /^PART_RE=/p; /^scrub() {/,/^}/p; /^die() /p; /^dev_guard() {/,/^}/p" "$B")"
dev_guard "$dev" "$want" && echo ok
' _ "$B" "$1" "$2" "${3:-$CARD_TABLE}" "${4-/dev/mmcblk0}" "${5-SD}" 2>&1
}
for p in 1:fsbla1 2:fsbla2 3:metadata1 4:metadata2 5:fip-a 6:fip-b 9:vendorfs 10:rootfs 11:userfs; do
    out=$(guard "/dev/mmcblk0p${p%%:*}" "${p#*:}")
    rc=$?
    check "guard: /dev/mmcblk0p${p%%:*} (${p#*:}) refused even when asked for by its own label, rc 3" \
        eval '[ "$rc" = 3 ] && grep -q "REFUSED: /dev/mmcblk0p${p%%:*} is labelled ${p#*:}: never written" <<<"$out"'
done
out=$(guard /dev/mmcblk1p5 u-boot-env "$CARD_TABLE
$EMMC_TABLE")
rc=$?
check "guard: the eMMC's same-label u-boot-env (/dev/mmcblk1p5) refused even when its label is in the table: not a partition of the SD card (/dev/mmcblk0), rc 3" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /dev/mmcblk1p5 is not a partition of the SD card /boot is on (/dev/mmcblk0)" <<<"$out"'
out=$(guard /dev/mmcblk1p5 u-boot-env "$EMMC_TABLE" /dev/mmcblk1 MMC)
rc=$?
check "guard: /boot on a disk of type MMC (the eMMC mmcblk1): its own u-boot-env refused, rc 3" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /dev/mmcblk1, the disk /boot is on, has device type .MMC., not SD" <<<"$out"'
out=$(guard /dev/mmcblk0p7 u-boot-env "$CARD_TABLE" /dev/mmcblk0 "")
rc=$?
check "guard: a disk whose type was not read is refused, rc 3" eval '[ "$rc" = 3 ] && grep -q "device type .unread., not SD" <<<"$out"'
out=$(guard /dev/disk/by-partlabel/u-boot-env u-boot-env "$CARD_TABLE
/dev/disk/by-partlabel/u-boot-env u-boot-env")
rc=$?
check "guard: a /dev/disk/by-partlabel path refused (it resolves to the eMMC on the DK), rc 3" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /dev/disk/by-partlabel/u-boot-env is a /dev/disk/ link" <<<"$out"'
out=$(guard /dev/mmcblk0 u-boot-env)
rc=$?
check "guard: a whole card (/dev/mmcblk0) is not a partition: refused" eval '[ "$rc" = 3 ] && grep -q "not a partition" <<<"$out"'
out=$(guard /dev/mmcblk1 u-boot-env)
rc=$?
check "guard: the whole eMMC (/dev/mmcblk1) refused" eval '[ "$rc" = 3 ] && grep -q "not a partition" <<<"$out"'
out=$(guard /dev/mmcblk0p8 u-boot-env)
rc=$?
check "guard: bootfs asked for as u-boot-env: refused (wrong label)" eval '[ "$rc" = 3 ] && grep -q "labelled .bootfs., not u-boot-env" <<<"$out"'
out=$(guard /dev/mmcblk0p12 u-boot-env)
rc=$?
check "guard: a partition absent from the table: refused ('nothing')" eval '[ "$rc" = 3 ] && grep -q "labelled .nothing." <<<"$out"'
check "guard: the card's u-boot-env (mmcblk0p7) and bootfs (mmcblk0p8) pass" \
    eval '[ "$(guard /dev/mmcblk0p7 u-boot-env)" = ok ] && [ "$(guard /dev/mmcblk0p8 bootfs)" = ok ]'
check "guard: an SD card numbered mmcblk1 (type SD) passes: the type decides, not the number" \
    eval '[ "$(guard /dev/mmcblk1p7 u-boot-env "$(sed s/mmcblk0/mmcblk1/ <<<"$CARD_TABLE")" /dev/mmcblk1 SD)" = ok ]'
out=$(guard /dev/mmcblk2p7 u-boot-env "$CARD_TABLE
/dev/mmcblk2p7 u-boot-env")
rc=$?
check "guard (G1): a u-boot-env partition of another mmc device (numbered 2) refused: not the SD card /boot is on" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /dev/mmcblk2p7 is not a partition of the SD card /boot is on (/dev/mmcblk0)" <<<"$out"'
out=$(guard /dev/mmcblk0p7 u-boot-env "$CARD_TABLE" "")
rc=$?
check "guard (G1): no SD card found (CARD_DISK empty): every device refused" \
    eval '[ "$rc" = 3 ] && grep -q "(none found)" <<<"$out"'

echo "== 3. the environment edits on a synthetic image"
# A 512 KiB u-boot-env partition image with U-Boot's env/mmc.c layout: copy 1
# at 0x7e000 (the top), copy 2 at 0x7c000, 8 KiB each, a flag byte; the rest
# 0xff. Copy 1 is the active one (higher flags). No byte is from a board.
python3 -I - "$S/env.bin" "$S/env-single.bin" "$S/env-badcrc.bin" "$S/env-foreign.bin" "$S/env-blank2.bin" "$S/env-nzbad2.bin" <<'EOF'
import sys, zlib
def copy(entries, size, pad=0xff, flags=None):
    hdr = 4 if flags is None else 5
    data = b"".join(e + b"\0" for e in entries) + b"\0"
    area = data + bytes([pad]) * (size - hdr - len(data))
    return zlib.crc32(area).to_bytes(4, "little") + (b"" if flags is None else bytes([flags])) + area
V = [b"bootdelay=1", b"bootcmd=run bootcmd_stm32mp", b"boot_targets=mmc0 mmc1", b"fdtfile=st/stm32mp257f-dk.dtb"]
img = bytearray(b"\xff" * 0x80000)
img[0x7c000:0x7e000] = copy(V[:3], 0x2000, flags=1)
img[0x7e000:0x80000] = copy(V, 0x2000, flags=2)
open(sys.argv[1], "wb").write(img)
single = bytearray(b"\xff" * 0x80000)
single[0x7e000:0x80000] = copy(V, 0x2000)
open(sys.argv[2], "wb").write(single)
bad = bytearray(img)
bad[0x7e010] ^= 0x55
open(sys.argv[3], "wb").write(bad)
foreign = bytearray(b"\xff" * 0x80000)
foreign[0x7c000:0x7e000] = copy(V[:3], 0x2000, flags=1)
foreign[0x7e000:0x80000] = copy([b"bootdelay=1", b"bootcmd=run yako_hook; run bootcmd_stm32mp", b"yako_hook=echo other"], 0x2000, flags=2)
open(sys.argv[4], "wb").write(foreign)
# the stock card's shape (dk-linux-baseline): copy 1 valid with flags 0x02,
# copy 2 all zero (its CRC invalid); and copy 2 with one non-zero byte
blank2 = bytearray(b"\xff" * 0x80000)
blank2[0x7c000:0x7e000] = bytes(0x2000)
blank2[0x7e000:0x80000] = copy(V, 0x2000, pad=0, flags=2)
open(sys.argv[5], "wb").write(blank2)
nz = bytearray(blank2)
nz[0x7c100] = 1
open(sys.argv[6], "wb").write(nz)
EOF
ENVT() { python3 -I "$HERE/uboot_env.py" --redundant --size 0x2000 --offset 0x7e000 --offset2 0x7c000 "$@"; }
# vals IMAGE NAME...: the values, one per line ("-" when a name is not set)
vals() { local img=$1 v; shift; for v in "$@"; do ENVT print "$img" -n "$v" 2>/dev/null || echo -; done; }
# ENVTB, valsb: the same with the blank-copy opt-in the runner passes
ENVTB() { ENVT --allow-blank-copy "$@"; }
valsb() { local img=$1 v; shift; for v in "$@"; do ENVTB print "$img" -n "$v" 2>/dev/null || echo -; done; }
# flags IMAGE OFFSET: the flag byte of the copy at OFFSET
flags() { od -A n -t u1 -j $(($2 + 4)) -N 1 "$1" | tr -d ' '; }
out=$("$B" env-edit hook "$S/env.bin" "$S/vars.bin" 8 2>&1)
rc=$?
check "hook (G4, preboot): rc 0, 'installed (preboot)'; the output checks (both CRCs), copy 2 written and active" \
    eval '[ "$rc" = 0 ] && [ "$out" = "installed (preboot)" ] && ENVT check "$S/vars.bin" | grep -q "^active: copy 2"'
check "hook (preboot): preboot=run yako_hook added with the yako_* variables in the same edit, nothing else added or changed" \
    eval '[ "$(ENVT diff "$S/env.bin" "$S/vars.bin" | sed "s/=.*//" | sort | paste -sd"|" -)" = "added   preboot|added   yako_addr|added   yako_bootcmd_prev|added   yako_hook|added   yako_mmc|added   yako_part" ] &&
          [ "$(ENVT print "$S/vars.bin" -n preboot)" = "run yako_hook" ]'
check "hook (G4): bootcmd is NOT written (ST's variable), yako_bootcmd_prev keeps it, bootdelay and the rest untouched" \
    eval '[ "$(ENVT print "$S/vars.bin" -n bootcmd)" = "run bootcmd_stm32mp" ] &&
          [ "$(ENVT print "$S/vars.bin" -n yako_bootcmd_prev)" = "run bootcmd_stm32mp" ] &&
          [ "$(vals "$S/vars.bin" bootdelay boot_targets fdtfile | paste -sd"|" -)" = "1|mmc0 mmc1|st/stm32mp257f-dk.dtb" ]'
# the person's edit at U-Boot's prompt, as the line above says it (not the runner's)
ENVT set "$S/vars.bin" "$S/hooked.bin" "bootcmd=run yako_hook; run bootcmd_stm32mp" >/dev/null
out=$("$B" env-edit hook "$S/hooked.bin" "$S/hooked1.bin" 8 2>&1)
check "hook after a person also put the fallback prefix on bootcmd: 'unchanged (bootcmd)', the image byte for byte" eval '[ "$out" = "unchanged (bootcmd)" ] && cmp -s "$S/hooked.bin" "$S/hooked1.bin"'
check "hook: yako_hook echoes its marker first, clears and saves the one-shot BEFORE the load, then runs yako_mmc; a failed saveenv boots Linux" \
    eval 'h=$(ENVT print "$S/hooked.bin" -n yako_hook); [ "$h" = "echo yakogl-mp2: hook; if test -n \"\${yako_once}\"; then echo yakogl-mp2: once=\${yako_once}; setenv yako_once; if saveenv; then echo yakogl-mp2: cleared; run yako_mmc; else echo yakogl-mp2: saveenv failed, booting Linux; fi; fi" ]'
check "hook: yako_mmc loads from mmc \${boot_instance}:\${yako_part} (no device number hard-coded), caches off, go; a failed load boots Linux" \
    eval 'm=$(ENVT print "$S/hooked.bin" -n yako_mmc); [ "$m" = "if ext4load mmc \${boot_instance}:\${yako_part} \${yako_addr} \${yako_file}; then echo yakogl-mp2: go \${yako_addr}; dcache off; icache off; go \${yako_addr}; fi; echo yakogl-mp2: mmc load failed, booting Linux" ]'
check "hook: yako_addr 0xa0000000 (the link address), yako_part 8, no yako_once or yako_file" \
    eval '[ "$(vals "$S/hooked.bin" yako_addr yako_part yako_once yako_file | paste -sd"|" -)" = "0xa0000000|8|-|-" ]'
check "hook: the bytes outside the two copies are untouched" \
    eval 'cmp -s <(head -c $((0x7c000)) "$S/env.bin") <(head -c $((0x7c000)) "$S/vars.bin")'
"$B" env-edit hook "$S/vars.bin" "$S/vars2.bin" 8 >/dev/null 2>&1
check "hook twice (preboot): the image byte for byte" cmp -s "$S/vars.bin" "$S/vars2.bin"
out=$("$B" env-edit hook "$S/hooked.bin" "$S/hooked9.bin" 9 2>&1)
check "hook with another partition number: 'upgraded', bootcmd as the person left it, yako_part 9" \
    eval '[ "$out" = "upgraded (bootcmd)" ] && [ "$(ENVT print "$S/hooked9.bin" -n bootcmd)" = "run yako_hook; run bootcmd_stm32mp" ] && [ "$(ENVT print "$S/hooked9.bin" -n yako_part)" = 9 ]'
out=$("$B" env-edit unhook "$S/hooked.bin" "$S/unhooked-h.bin" 2>&1)
rc=$?
check "unhook while bootcmd still begins with the hook (G4): 'bootcmd still hooked', bootcmd not written, the hook kept, the one-shot gone" \
    eval '[ "$rc" = 0 ] && [ "$out" = "bootcmd still hooked" ] && [ "$(vals "$S/unhooked-h.bin" bootcmd yako_hook yako_once | sed "s/^echo yakogl-mp2: hook; if test.*/HOOK/" | paste -sd"|" -)" = "run yako_hook; run bootcmd_stm32mp|HOOK|-" ]'
out=$("$B" env-edit unhook "$S/vars.bin" "$S/unhooked.bin" 2>&1)
rc=$?
check "unhook once bootcmd is ST's again (preboot): rc 0, 'unhooked', the variables of the input back (no preboot, no yako_*), both CRCs check" \
    eval '[ "$rc" = 0 ] && [ "$out" = unhooked ] && [ -z "$(ENVT diff "$S/env.bin" "$S/unhooked.bin")" ] && ENVT check "$S/unhooked.bin" >/dev/null'
out=$("$B" env-edit unhook "$S/env.bin" "$S/unhooked0.bin" 2>&1)
check "unhook of an image without the hook: 'unhooked', the variables unchanged" \
    eval '[ "$out" = unhooked ] && [ -z "$(ENVT diff "$S/env.bin" "$S/unhooked0.bin")" ]'
check "G4: no edit of the runner changed bootcmd (hook, upgrade, unhook: each output's bootcmd is its input's)" \
    eval '[ "$(ENVT print "$S/vars.bin" -n bootcmd)" = "$(ENVT print "$S/env.bin" -n bootcmd)" ] && [ "$(ENVT print "$S/hooked9.bin" -n bootcmd)" = "$(ENVT print "$S/hooked.bin" -n bootcmd)" ] &&
          [ "$(ENVT print "$S/unhooked-h.bin" -n bootcmd)" = "$(ENVT print "$S/hooked.bin" -n bootcmd)" ] && [ "$(ENVT print "$S/unhooked.bin" -n bootcmd)" = "$(ENVT print "$S/vars.bin" -n bootcmd)" ]'
out=$("$B" env-edit arm "$S/hooked.bin" "$S/armed.bin" trial-0123456789abcdef-1 /yakogl/once-trial-0123456789abcdef-1.bin 2>&1)
check "arm: yako_once and yako_file set, everything else as hooked" \
    eval '[ "$out" = armed ] && [ "$(ENVT diff "$S/hooked.bin" "$S/armed.bin" | sort | paste -sd"|" -)" = "added   yako_file=/yakogl/once-trial-0123456789abcdef-1.bin|added   yako_once=trial-0123456789abcdef-1" ]'
out=$("$B" env-edit disarm "$S/armed.bin" "$S/disarmed.bin" 2>&1)
check "disarm: the variables of the hooked image back" eval '[ "$out" = disarmed ] && [ -z "$(ENVT diff "$S/hooked.bin" "$S/disarmed.bin")" ]'
# an environment with a preboot of its own: never overwritten or wrapped
ENVT set "$S/env.bin" "$S/env-preboot.bin" "preboot=usb start" >/dev/null
out=$("$B" env-edit hook "$S/env-preboot.bin" "$S/xp.bin" 8 2>&1)
rc=$?
check "hook over a preboot of the environment's own: rc 7, NEEDS A PERSON naming it and the bootcmd fallback, no output file" \
    eval '[ "$rc" = 7 ] && grep -q "NEEDS A PERSON: the environment already has a preboot (.usb start.)" <<<"$out" && grep -q "never overwrites or wraps a preboot" <<<"$out" &&
          grep -qF "setenv bootcmd '"'"'run yako_hook; run bootcmd_stm32mp'"'"'; saveenv" <<<"$out" && [ ! -e "$S/xp.bin" ]'
ENVT set "$S/env-preboot.bin" "$S/env-preboot-p.bin" "bootcmd=run yako_hook; run bootcmd_stm32mp" >/dev/null
out=$("$B" env-edit hook "$S/env-preboot-p.bin" "$S/xp1.bin" 8 2>&1)
rc=$?
"$B" env-edit unhook "$S/xp1.bin" "$S/xp2.bin" >/dev/null 2>&1
check "the bootcmd fallback over another preboot: 'installed (bootcmd)', that preboot untouched by hook and by unhook" \
    eval '[ "$rc" = 0 ] && [ "$out" = "installed (bootcmd)" ] && [ "$(ENVT print "$S/xp1.bin" -n preboot)" = "usb start" ] && [ "$(ENVT print "$S/xp2.bin" -n preboot)" = "usb start" ] &&
          [ "$(ENVT diff "$S/env-preboot-p.bin" "$S/xp1.bin" | grep -c preboot)" = 0 ]'
# MP2_RAMLOG=1: a run's ring save left in the environment (the arm's edit on the hooked image)
"$B" env-edit arm "$S/vars.bin" "$S/rl-armed.bin" t-1 /yakogl/once-t-1.bin >/dev/null 2>&1
ENVT set "$S/rl-armed.bin" "$S/rl-armed.bin" "preboot=$RL_PREBOOT" "yako_ramlog=echo ring" yako_ramlog_addr=0xb0100000 yako_ramlog_size=0x10000 >/dev/null
out=$("$B" env-edit disarm "$S/rl-armed.bin" "$S/rl-disarmed.bin" 2>&1)
rc=$?
check "ramlog: disarm of an armed ring save gives the hooked image's variables back (preboot=run yako_hook, no yako_ramlog*, no one-shot), both CRCs check" \
    eval '[ "$rc" = 0 ] && [ -z "$(ENVT diff "$S/vars.bin" "$S/rl-disarmed.bin")" ] && [ "$(ENVT print "$S/rl-disarmed.bin" -n preboot)" = "run yako_hook" ] && ENVT check "$S/rl-disarmed.bin" >/dev/null'
"$B" env-edit unhook "$S/rl-armed.bin" "$S/rl-unhooked.bin" >/dev/null 2>&1
"$B" env-edit hook "$S/rl-armed.bin" "$S/rl-rehooked.bin" 8 > "$S/rl-rehook.out" 2>&1
rc=$?
check "ramlog: unhook removes the ramlog preboot and yako_ramlog* (the input's variables back); hook over it is ours (no rc 7): preboot=run yako_hook, yako_ramlog* gone" \
    eval '[ -z "$(ENVT diff "$S/env.bin" "$S/rl-unhooked.bin")" ] && [ "$rc" = 0 ] && grep -qx "upgraded (preboot)" "$S/rl-rehook.out" &&
          [ "$(vals "$S/rl-rehooked.bin" preboot yako_ramlog yako_ramlog_addr | paste -sd"|" -)" = "run yako_hook|-|-" ]'
out=$("$B" env-edit hook "$S/env-foreign.bin" "$S/x.bin" 8 2>&1)
rc=$?
check "hook over a foreign hook (yako_hook of another origin, no yako_bootcmd_prev): rc 3, 'not ours to touch', no output file" \
    eval '[ "$rc" = 3 ] && grep -q "not ours to touch" <<<"$out" && [ ! -e "$S/x.bin" ]'
out=$("$B" env-edit hook "$S/env-badcrc.bin" "$S/x.bin" 8 2>&1)
rc=$?
check "hook over an image whose active copy has a bad CRC: rc 2, 'does not check', no output file" \
    eval '[ "$rc" = 2 ] && grep -q "does not check" <<<"$out" && grep -q "bad CRC" <<<"$out" && [ ! -e "$S/x.bin" ]'
out=$(MP2_ENV_OFFSET2=none "$B" env-edit hook "$S/env-single.bin" "$S/hooked-single.bin" 8 2>&1)
rc=$?
check "MP2_ENV_OFFSET2=none: a single-copy layout at 0x7e000 gets the hook's variables in place, bootcmd untouched" \
    eval '[ "$rc" = 0 ] && [ "$out" = "installed (preboot)" ] && [ "$(python3 -I "$HERE/uboot_env.py" --size 0x2000 --offset 0x7e000 print "$S/hooked-single.bin" -n bootcmd)" = "run bootcmd_stm32mp" ] &&
          [ "$(python3 -I "$HERE/uboot_env.py" --size 0x2000 --offset 0x7e000 print "$S/hooked-single.bin" -n yako_addr)" = 0xa0000000 ]'
out=$(MP2_ENV_OFFSET2=none "$B" env-edit unhook "$S/hooked-single.bin" "$S/unhooked-single.bin" 2>&1)
same "single copy: hook then unhook gives the input back byte for byte" "$S/env-single.bin" "$S/unhooked-single.bin"
out=$(MP2_ENV_OFFSET=0x7e100 "$B" env-edit hook "$S/env.bin" "$S/x.bin" 2>&1)
rc=$?
check "an offset that is not a sector multiple: rc 2 before any read" eval '[ "$rc" = 2 ] && grep -q "multiple of 512" <<<"$out"'
out=$("$B" env-edit hook "$S/nonexistent.bin" "$S/x.bin" 2>&1)
check "a missing image: rc 2" [ $? = 2 ]
# the stock card's shape: copy 1 valid (flags 0x02), copy 2 all zero
out=$("$B" env-edit hook "$S/env-blank2.bin" "$S/blank-hooked.bin" 8 2>&1)
rc=$?
check "blank copy 2 (the stock card): hook accepted, rc 0, 'installed'; copy 1 rewritten in place (flags 0x02), copy 2 still all zero, no byte outside copy 1 changed" \
    eval '[ "$rc" = 0 ] && [ "$out" = "installed (preboot)" ] && [ "$(flags "$S/blank-hooked.bin" $((0x7e000)))" = 2 ] &&
          cmp -s <(head -c $((0x7e000)) "$S/env-blank2.bin") <(head -c $((0x7e000)) "$S/blank-hooked.bin") &&
          [ "$(valsb "$S/blank-hooked.bin" yako_addr bootcmd | paste -sd"|" -)" = "0xa0000000|run bootcmd_stm32mp" ] &&
          ENVTB check "$S/blank-hooked.bin" | grep -q "^BLANK copy 2" && ! ENVT check "$S/blank-hooked.bin" >/dev/null 2>&1'
ENVTB set "$S/blank-hooked.bin" "$S/blank-person.bin" "bootcmd=run yako_hook; run bootcmd_stm32mp" >/dev/null
out=$("$B" env-edit arm "$S/blank-person.bin" "$S/blank-armed.bin" trial-1 /yakogl/once-trial-1.bin 2>&1)
check "blank copy 2: arm writes yako_once into copy 1 (flags 0x02), copy 2 still blank" \
    eval '[ "$out" = armed ] && [ "$(valsb "$S/blank-armed.bin" yako_once)" = trial-1 ] && [ "$(flags "$S/blank-armed.bin" $((0x7e000)))" = 2 ] &&
          cmp -s <(head -c $((0x7e000)) "$S/env-blank2.bin") <(head -c $((0x7e000)) "$S/blank-armed.bin")'
"$B" env-edit unhook "$S/blank-hooked.bin" "$S/blank-unhooked.bin" >/dev/null 2>&1
same "blank copy 2: hook then unhook gives the stock image back byte for byte (copy 2 still blank)" "$S/env-blank2.bin" "$S/blank-unhooked.bin"
out=$("$B" env-edit hook "$S/env-nzbad2.bin" "$S/x.bin" 8 2>&1)
rc=$?
check "copy 2 zero but for one byte (a bad CRC, not blank): rc 2, 'does not check', no output file" \
    eval '[ "$rc" = 2 ] && grep -q "does not check" <<<"$out" && grep -q "BAD copy 2" <<<"$out" && [ ! -e "$S/x.bin" ]'

echo "== 4. replays of synthetic consoles through the verdict (tally)"
mkrun() { # mkrun DIR KEY=VALUE...
    local d=$1
    shift
    mkdir -p "$d"
    printf 'board=stm32mp257f-dk\nboot=uboot-sd\n' > "$d/meta.txt"
    printf '%s\n' "$@" >> "$d/meta.txt"
}
# the lines the layer and mp2_identify print (stm32mp2.c, stm32mp2_wdog.c,
# tools/probes/stm32mp257f_dk/mp2_identify/src/main.c), after U-Boot's hook
UBOOT='12:00:00 yakogl-mp2: once=trial-0123456789abcdef-1
12:00:00 yakogl-mp2: cleared
12:00:01 yakogl-mp2: go 0xa0000000'
LAYER='12:00:02 MP2:B console up (USART2, polled)
12:00:02 mp2-handover: v=1 el=8 sctlr=0x30c50838 m=0 c=0 i=0 x0=0x2 x1=0xa0000000 pc=0xa0000000
12:00:02 gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xb200005a, timeout 32 s, PET every 1000 ms
12:00:02 *** Booting Zephyr OS build selftest ***'
PASS_END='12:00:06 mp2_identify: PASS: watchdog armed (32 s), 3 PETs in 3012 ms
12:00:06 mp2: mp2_identify done: PSCI SYSTEM_RESET at 4120 ms'
d="$S/runs/20261108-1200-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$PASS_END" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "PASS and the PSCI end line: rc 0, done, row, complete, result pass:mp2_identify, back_after 70s" \
    eval '[ "$rc" = 0 ] && [ "$out" = "board-stm32mp2.sh stm32mp257f-dk trial rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=70s" ]'
d="$S/runs/20261108-1201-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1075
printf '%s\n%s\n12:00:06 mp2_identify: FAIL: watchdog rc -3, 0 PETs, 0 refused (first 0)\n12:00:06 mp2: mp2_identify done: PSCI SYSTEM_RESET at 4120 ms\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a FAIL line then the end: rc 4, failed, complete, result fail:mp2_identify" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:mp2_identify back_after=75s$" <<<"$out"'
d="$S/runs/20261108-1202-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1090
printf '%s\n%s\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "the image started but no end line (the IWDG brought the board back): rc 4, no_end_line, image_started" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=no_end_line boot=uboot-sd row boot_verdict=image_started result=none " <<<"$out"'
d="$S/runs/20261108-1203-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1090
printf '%s\n' "$UBOOT" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
check "U-Boot's go but nothing from the image: no_end_line, uboot_go" grep -q "verdict=no_end_line boot=uboot-sd row boot_verdict=uboot_go" <<<"$out"
# the result lines of mp2_gpu, gc_fence, gc_clear, gc_triangle and gl_test
# (sources: mp2_gpu/src/main.c, gc_*/src/main.c, gl_test's tally)
SHAPE_END='12:00:07 mp2: shape done: PSCI SYSTEM_RESET at 4120 ms'
n_shape=0
shape() { # shape WANT-RESULT DESCRIPTION LINE...  (the verdict's result= field)
    local want=$1 what=$2 dd
    shift 2
    n_shape=$((n_shape + 1))
    dd="$S/runs/20261109-12${n_shape}0-shape-0123abcd"
    mkrun "$dd" name=shape blind=0 back=1 t_reboot=1000 t_back=1070
    printf '%s\n%s\n' "$UBOOT" "$LAYER" > "$dd/console.txt"
    printf '12:00:06 %s\n' "$@" >> "$dd/console.txt"
    printf '%s\n' "$SHAPE_END" >> "$dd/console.txt"
    out=$("$B" tally "$dd" 2>&1)
    check "result lines: $what" grep -q " result=$want back_after=" <<<"$out"
}
shape pass:mp2_gpu "mp2_gpu: verdict PASS is pass:mp2_gpu" 'mp2_gpu: verdict PASS model=0x8000 rev=0x6205 product=0x0 eco=0x0 customer=0x0 intr=ok idle=ok'
shape fail:mp2_gpu "mp2_gpu: verdict FAIL is fail:mp2_gpu" 'mp2_gpu: verdict FAIL idle rc=-5 kind=1 step=2 a=0x0 b=0x0'
shape pass:gc_fence "gc_fence: PASS is pass:gc_fence" 'gc_fence: fence 1 irqs 1 elapsed 120 us irq-latency 9 us (completed 1, wait 0)' 'gc_fence: PASS'
shape fail:gc_fence "gc_fence: FAIL at step 5 is fail:gc_fence" 'gc_fence: FAIL at step 5: -116'
shape pass:gc_clear "gc_clear: PASS is pass:gc_clear" 'gc_clear: PASS'
shape fail:gc_clear "gc_clear: FAIL at step 4 is fail:gc_clear" 'gc_clear: FAIL at step 4: -5'
shape pass:gc_triangle "gc_triangle: PASS (0 failing checks) is pass:gc_triangle" 'gc_triangle: red apex PASS (4,2) = ff0000ff' 'gc_triangle: linear: PASS 64x64 pitch 256 at GPU 0x1000 phys 0x2000 (0 failing checks)' 'gc_triangle: PASS (0 failing checks)'
shape fail:gc_triangle "gc_triangle: FAIL (2 failing checks) is fail:gc_triangle" 'gc_triangle: red apex FAIL (4,2) = 000000ff' 'gc_triangle: FAIL (2 failing checks)'
shape none "gc_triangle sub-lines alone (red apex, linear:, outside) are not a result" 'gc_triangle: red apex PASS (4,2) = ff0000ff' 'gc_triangle: linear: PASS 64x64 pitch 256 at GPU 0x1000 phys 0x2000 (0 failing checks)' 'gc_triangle: outside     FAIL (1,1) = 000000 (3 wrong pixels)'
shape pass:gl_test "gl_test: all: 0 of 1 cases failed is pass:gl_test" 'gl_test: case 1 uniform: PASS' 'gl_test: all: 0 of 1 cases failed (1 passed; 0 timed out)'
shape fail:gl_test "gl_test: all: 2 of 20 cases failed is fail:gl_test" 'gl_test: case 1 uniform: PASS' 'gl_test: case 2 blend: FAIL' 'gl_test: all: 2 of 20 cases failed (18 passed; 0 timed out)'
shape none "gl_test per-case lines without the tally are not a result" 'gl_test: case 1 uniform: PASS' 'gl_test: case 2 blend: FAIL'
shape pass:mp2_identify "the old <prog>: PASS: shape still counts" 'mp2_identify: PASS: watchdog armed (32 s), 3 PETs in 3012 ms'
d="$S/runs/20261108-1204-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1040
printf '12:00:00 yakogl-mp2: once=trial-1\n12:00:00 yakogl-mp2: cleared\n12:00:01 yakogl-mp2: mmc load failed, booting Linux\n' > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
check "the load failed, Linux booted: no_end_line, not_started" grep -q "verdict=no_end_line boot=uboot-sd row boot_verdict=not_started" <<<"$out"
d="$S/runs/20261108-1205-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1090
: > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
check "an empty console: no_end_line, no_lines" grep -q "verdict=no_end_line boot=uboot-sd row boot_verdict=no_lines" <<<"$out"
# dk_verdict's testdata logs that it calls "verdict image FAIL:no-image": the
# runner's judge must fail them too (never a pass), as no_end_line, rc 4
VD="$REPO/tools/probes/stm32mp257f_dk/verdict/testdata"
for t in banner-only cut-off; do
    d="$S/runs/20261108-1210-trial-0123abcd"
    rm -rf "$d"
    mkrun "$d" name=trial blind=1 back=1 t_reboot=1000 t_back=1090
    cp "$VD/image.$t-fail.log" "$S/ext-$t.log"
    "$B" judge "$d" "$S/ext-$t.log" >"$S/out-$t.txt" 2>&1
    rc=$?
    check "judge: dk_verdict's $t log (no image end line): rc 4, no_end_line, never a pass" \
        eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=no_end_line " "$S/out-'$t'.txt" && ! grep -q "result=pass" "$S/out-'$t'.txt"'
done
d="$S/runs/20261108-1206-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1090
printf '%s\n%s\n12:00:06 mp2: mp2_identify done: PSCI SYSTEM_RESET at 4120 ms\n12:00:06 mp2: PSCI SYSTEM_RESET returned -1: halted\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "the end line and then PSCI returned: the end line wins (complete, done); the halted line is in the record" \
    eval '[ "$rc" = 0 ] && grep -q "verdict=done boot=uboot-sd row boot_verdict=complete" <<<"$out"'
d="$S/runs/20261108-1207-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1090
printf '%s\n%s\n12:00:06 mp2: PSCI SYSTEM_RESET returned -1: halted\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "PSCI returned without the end line: rc 4, psci_returned" eval '[ "$rc" = 4 ] && grep -q "verdict=psci_returned boot=uboot-sd row boot_verdict=psci_returned" <<<"$out"'
d="$S/runs/20261108-1208-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=0 t_reboot=1000 t_back=1300 rc_cycle=5
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$PASS_END" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "the board did not come back: rc 5, not_back, back_after absent, even with a PASS" \
    eval '[ "$rc" = 5 ] && grep -q " rc=5 verdict=not_back boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=absent$" <<<"$out"'
check "P10 G6: after not_back the NEEDS A PERSON line names the reset step (one warm reset through the farm's reset resource), says not to run again, then disarm and status" \
    eval 'l=$(grep "NEEDS A PERSON" <<<"$out"); [ "$(grep -c . <<<"$l")" = 1 ] && grep -q "one warm reset of the board through the farm.s reset resource (resource:stm32mp257f-dk-reset" <<<"$l" &&
          grep -q "never retries: do not run it again" <<<"$l" && grep -q "disarm" <<<"$l" && grep -q "status" <<<"$l" && grep -q "Reset reason:" <<<"$l" && grep -q "not retry the step in the same session" <<<"$l" && grep -q "survives the warm reset needs a person to unplug the supply" <<<"$l" && ! grep -qi "power-cycle" <<<"$l" && ! grep -q "Nothing resets it from outside" <<<"$l"'
d="$S/runs/20261108-1209-trial-0123abcd"
mkrun "$d" name=trial blind=1 back=1 t_reboot=1000 t_back=1060
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a blind run that came back: rc 0, returned, blind (never a row), no_console" \
    eval '[ "$rc" = 0 ] && grep -q " rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=60s$" <<<"$out"'
# judge: a blind run's verdict from console text captured outside the runner
d="$S/runs/20261108-1220-trial-0123abcd"
mkrun "$d" name=trial blind=1 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$PASS_END" > "$S/ext-pass.txt"
out=$("$B" judge "$d" "$S/ext-pass.txt" 2>&1)
rc=$?
check "judge: a blind run with a passing external console: rc 0, done, row shape, console=external" \
    eval '[ "$rc" = 0 ] && grep -q " rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=70s console=external$" <<<"$out"'
check "judge: the record has console.txt and meta console_source external" \
    eval 'cmp -s "$S/ext-pass.txt" "$d/console.txt" && grep -qx "console_source=external" "$d/meta.txt"'
out=$("$B" tally "$d" 2>&1)
check "judge: tally of the judged record says the same, marker included" \
    eval 'grep -q "verdict=done .* console=external$" <<<"$out"'
d="$S/runs/20261108-1221-trial-0123abcd"
mkrun "$d" name=trial blind=1 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" '12:00:06 mp2_identify: FAIL: no wdog' > "$S/ext-fail.txt"
out=$("$B" judge "$d" "$S/ext-fail.txt" 2>&1)
rc=$?
check "judge: a blind run with a failing external console: rc 4, failed" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=failed .* result=fail:mp2_identify .* console=external$" <<<"$out"'
d="$S/runs/20261108-1222-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1070
printf '%s\n' "$UBOOT" > "$d/console.txt"
out=$("$B" judge "$d" "$S/ext-pass.txt" 2>&1)
rc=$?
check "judge: refuses to overwrite a runner-captured console.txt (non-zero, file kept)" \
    eval '[ "$rc" != 0 ] && cmp -s <(printf "%s\n" "$UBOOT") "$d/console.txt"'
d="$S/runs/20261108-1223-trial-0123abcd"
mkrun "$d" name=trial blind=1 back=1 t_reboot=1000 t_back=1070
: > "$S/ext-empty.txt"
out=$("$B" judge "$d" "$S/ext-empty.txt" 2>&1)
rc=$?
check "judge: refuses an empty console file (non-zero, no console.txt)" \
    eval '[ "$rc" != 0 ] && [ ! -e "$d/console.txt" ]'
d="$S/runs/20261108-1224-trial-0123abcd"
mkrun "$d" name=trial blind=1 back=0 t_reboot=1000 t_back=1300 rc_cycle=5
out=$("$B" judge "$d" "$S/ext-pass.txt" 2>&1)
rc=$?
check "judge: never turns not_back into a pass (rc 5, not_back)" \
    eval '[ "$rc" = 5 ] && grep -q " verdict=not_back " <<<"$out"'
d="$S/runs/20261108-1210-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1070 rc_cycle=6
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$PASS_END" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a one-shot still set after the cycle: rc 6, the verdict stays done" eval '[ "$rc" = 6 ] && grep -q " rc=6 verdict=done " <<<"$out"'
d="$S/runs/20261108-1211-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n12:00:06 mp2_identify: PASS: ok\n12:00:07 mp2: lifetime: PSCI SYSTEM_RESET at 20001 ms\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$(BOARD_END_RE='^never matches' "$B" tally "$d" 2>&1)
check "BOARD_END_RE overrides the end line" grep -q "verdict=no_end_line" <<<"$out"
out=$("$B" tally "$d" 2>&1)
check "the layer's lifetime reset is an end line too (any <why>)" grep -q "verdict=done .*boot_verdict=complete result=pass:mp2_identify" <<<"$out"
d="$S/runs/20261108-1210-trial-0123abcd"
mkrun "$d" name=trial blind=0 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n12:00:06 mp2_identify: PASS: ok\n12:01:40 mp2: lifetime over: PSCI SYSTEM_RESET at 100012 ms\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a run that hits the lifetime: rc 8, verdict=lifetime, elapsed seconds" \
    eval '[ "$rc" = 8 ] && grep -q " rc=8 verdict=lifetime boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=70s lifetime_after=100s$" <<<"$out"'
# the layer's reset after a fatal error matches the end line's pattern but
# is a crash (display-bringup finding 5): never done, run, tally and judge alike
FATAL_END='12:00:03 mp2: fatal error 4
12:00:03 mp2: fatal error: PSCI SYSTEM_RESET at 394 ms'
d="$S/runs/20261108-1220-fatal-0123abcd"
mkrun "$d" name=fatal blind=0 back=1 t_reboot=1000 t_back=1045
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$FATAL_END" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a fatal-error reset (no result line): rc 4, fatal_error, boot_verdict=fatal, never done" \
    eval '[ "$rc" = 4 ] && [ "$out" = "board-stm32mp2.sh stm32mp257f-dk fatal rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=45s" ]'
d="$S/runs/20261108-1221-fatal-0123abcd"
mkrun "$d" name=fatal blind=0 back=1 t_reboot=1000 t_back=1045
printf '%s\n%s\n12:00:02 mp2_identify: PASS: ok\n%s\n' "$UBOOT" "$LAYER" "$FATAL_END" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "a fatal-error reset after a PASS line: rc 4, fatal_error (the crash is not a clean end)" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=pass:mp2_identify back_after=45s$" <<<"$out"'
d="$S/runs/20261108-1222-fatal-0123abcd"
mkrun "$d" name=fatal blind=1 back=1 t_reboot=1000 t_back=1045
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$FATAL_END" > "$S/ext-fatal.txt"
out=$("$B" judge "$d" "$S/ext-fatal.txt" 2>&1)
rc=$?
check "judge: a blind run whose external console ends in the fatal-error reset: rc 4, fatal_error, console=external" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=45s console=external$" <<<"$out"'
d="$S/runs/20261108-1223-fatal-0123abcd"
mkrun "$d" name=fatal blind=0 back=1 t_reboot=1000 t_back=1045
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$FATAL_END" > "$d/console.txt"
out=$(BOARD_END_RE='PSCI SYSTEM_RESET at' "$B" tally "$d" 2>&1)
rc=$?
check "a fatal-error reset with a wider BOARD_END_RE: still rc 4, fatal_error" \
    eval '[ "$rc" = 4 ] && grep -q " verdict=fatal_error .* boot_verdict=fatal " <<<"$out"'
# G3: the image's yk-record lines (tools/testdata/mp2-env-yk-record/README.md)
ykr() { # ykr FIXTURE: tally of a run that came back with that console
    local dd="$S/runs/20261110-1200-ykr$1-0123abcd"
    mkrun "$dd" name=ykr blind=0 back=1 t_reboot=1000 t_back=1070
    cp "$YKR/$1.console.txt" "$dd/console.txt"
    out=$("$B" tally "$dd" 2>&1)
    rc=$?
}
ykr pass
check "P10 G3: a CASE pass record: rc 0, done, result=record:CASE, resets= and record= its four words after back_after (the line byte for byte)" \
    eval '[ "$rc" = 0 ] && [ "$out" = "board-stm32mp2.sh stm32mp257f-dk ykr rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0101,00010101,00000001,00000000" ]'
ykr fail
check "P10 G3: a CASE record with status fail and no FAIL line: rc 4, failed, result=record:CASE" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0102,00010203,ff0000ff,ff00ff00$" <<<"$out"'
ykr fault
check "P10 G3: a FAULT record: rc 4, failed, result=record:FAULT" \
    eval '[ "$rc" = 4 ] && grep -q " verdict=failed .* result=record:FAULT back_after=70s resets=absent record=594b0305,96000045,40001234,00000010$" <<<"$out"'
ykr invalid
check "P10 G3: a record whose status is invalid: rc 4, bad_record, never done" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=bad_record .* result=record:CASE back_after=70s resets=absent record=594b0103," <<<"$out"'
ykr garbled
check "P10 G3: garbled yk-record lines are no record: result=pass:gl_test from the tally, no resets= and no record= on the line" \
    eval '[ "$rc" = 0 ] && grep -q " rc=0 verdict=done .* result=pass:gl_test back_after=70s$" <<<"$out" && ! grep -q "record=\|resets=\|result=record:" <<<"$out"'
d="$S/runs/20261110-1210-ykrjudge-0123abcd"
mkrun "$d" name=ykr blind=1 back=1 t_reboot=1000 t_back=1070
out=$("$B" judge "$d" "$YKR/pass.console.txt" 2>&1)
rc=$?
check "P10 G3: judge of a blind run with a record console: result=record:CASE, resets= and record= before console=external" \
    eval '[ "$rc" = 0 ] && grep -q " verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0101,00010101,00000001,00000000 console=external$" <<<"$out"'
d="$S/runs/20261110-1211-ykrlost-0123abcd"
mkrun "$d" name=ykr blind=0 back=1 t_reboot=1000 t_back=1070
cp "$YKR/pass.console.txt" "$d/console.txt"
out=$(YAKOGL_TOOLS=$S/no-such-yakogl-tools "$B" tally "$d" 2>&1)
check "P10 G3: yakogl-tools missing: a WARNING, the record not decoded, the earlier result (pass:gl_test) and no record=" \
    eval 'grep -q "WARNING: yakogl-tools is not available" <<<"$out" && grep -q " result=pass:gl_test back_after=70s$" <<<"$out"'
HANG='12:00:03 mp2_hello: hanging on purpose with interrupts locked, the OP-TEE watchdog must reset'
d="$S/runs/20261108-1212-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=1 t_reboot=1000 t_back=1070 expect_wdog=1
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "expected watchdog: banner, hang line, no PSCI line, back: rc 0, watchdog_reset, hung, back_after 70s" \
    eval '[ "$rc" = 0 ] && [ "$out" = "board-stm32mp2.sh stm32mp257f-dk wdog rc=0 verdict=watchdog_reset boot=uboot-sd row boot_verdict=hung result=none back_after=70s" ]'
d="$S/runs/20261108-1213-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=1 t_reboot=1000 t_back=1070 expect_wdog=1
printf '%s\n%s\n%s\n12:00:20 mp2: lifetime over: PSCI SYSTEM_RESET at 20001 ms\n' "$UBOOT" "$LAYER" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "expected watchdog but a PSCI reset line followed: rc 4, psci_reset_before_wdog" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=psci_reset_before_wdog boot=uboot-sd row boot_verdict=complete " <<<"$out"'
d="$S/runs/20261108-1214-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=1 t_reboot=1000 t_back=1070 expect_wdog=1
printf '%s\n%s\n%s\n12:00:20 mp2: PSCI SYSTEM_RESET returned -1: halted\n' "$UBOOT" "$LAYER" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "expected watchdog but PSCI returned: rc 4, psci_returned" eval '[ "$rc" = 4 ] && grep -q "verdict=psci_returned " <<<"$out"'
d="$S/runs/20261108-1215-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=1 t_reboot=1000 t_back=1070 expect_wdog=1
printf '%s\n%s\n' "$UBOOT" "$LAYER" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "expected watchdog, banner but no hang line: rc 4, no_hang, image_started" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=no_hang boot=uboot-sd row boot_verdict=image_started " <<<"$out"'
d="$S/runs/20261108-1216-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=1 t_reboot=1000 t_back=1070 expect_wdog=1
printf '%s\n%s\n' "$UBOOT" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
check "expected watchdog, a hang line without the banner: not a pass (no_end_line, uboot_go)" \
    grep -q "rc=4 verdict=no_end_line boot=uboot-sd row boot_verdict=uboot_go" <<<"$out"
d="$S/runs/20261108-1217-wdog-0123abcd"
mkrun "$d" name=wdog blind=0 back=0 t_reboot=1000 t_back=1300 rc_cycle=5 expect_wdog=1
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "expected watchdog but Linux never came back: rc 5, not_back" \
    eval '[ "$rc" = 5 ] && grep -q " rc=5 verdict=not_back boot=uboot-sd row boot_verdict=hung " <<<"$out"'
d="$S/runs/20261108-1218-hang-0123abcd"
mkrun "$d" name=hang blind=0 back=1 t_reboot=1000 t_back=1070
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$HANG" > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
check "a hang line in a run that did not expect the watchdog: still no_end_line, image_started" \
    grep -q "rc=4 verdict=no_end_line boot=uboot-sd row boot_verdict=image_started " <<<"$out"
d="$S/runs/20261108-1219-norb-0123abcd"
mkrun "$d" name=norb blind=0 back=1 rebooted=0 t_reboot=1000 t_back=1095
: > "$d/console.txt"
out=$("$B" tally "$d" 2>&1)
rc=$?
check "G10: the reboot did not happen (rebooted=0, the board still up): rc 4, not_rebooted, back_after absent, no NEEDS A PERSON" \
    eval '[ "$rc" = 4 ] && grep -q " rc=4 verdict=not_rebooted boot=uboot-sd row boot_verdict=no_lines result=none back_after=absent$" <<<"$out" && ! grep -q "NEEDS A PERSON" <<<"$out"'
out=$("$B" tally "$S/runs/nonexistent" 2>&1)
check "tally of a directory without meta.txt: rc 2" [ $? = 2 ]

echo "== 5. redaction of a run directory"
# The runner redacts a run's copies at the end of a real run only (tally is
# read-only), so redact_run and what it needs are extracted from the script
# by name and run on a directory whose console names the board's host, the
# bridge, the console device and two addresses.
mkdir -p "$S/redact2/run"
printf 'meta=1\n' > "$S/redact2/run/meta.txt"
printf '12:00:00 login from 198.51.100.13 to mp2board.example.lab (198.51.100.13) and 203.0.113.8\n12:00:01 console bridgehost.example.lab:40001 via bridgehost.example.lab\n12:00:02 the device /dev/ttyFAKE0 is <nothing>\n' > "$S/redact2/run/console.txt"
bash -c '
set -uo pipefail
HERE=$1; d=$2
BOARD_HOST=mp2board.example.lab BOARD_UART=bridgehost.example.lab:40001 BHOSTNAME=mp2board.example.lab UART_REAL=/dev/ttyFAKE0
eval "$(sed -n "/^uart_is_bridge()/p; /^redact_words() {/,/^}/p; /^redact_run() {/,/^}/p" "$HERE/board-stm32mp2.sh")"
redact_run "$d"
' _ "$HERE" "$S/redact2/run"
out=$(cat "$S/redact2/run/console.txt")
check "redaction: the board's host name -> <board-host>, the bridge host:port -> <BOARD_UART>, its host alone -> <uart-bridge>" \
    eval 'grep -q "to <board-host> (" <<<"$out" && grep -q "console <BOARD_UART> via <uart-bridge>" <<<"$out" && ! grep -q "example.lab" <<<"$out"'
check "redaction: addresses -> 192.0.2.n in the order first seen, the same address the same n" \
    eval 'grep -q "from 192.0.2.1 to <board-host> (192.0.2.1) and 192.0.2.2" <<<"$out"'
check "redaction: the console device's path -> <BOARD_UART>" grep -q "the device <BOARD_UART> is <nothing>" <<<"$out"
check "redaction: meta.txt untouched when it names nothing" grep -qx "meta=1" "$S/redact2/run/meta.txt"

echo "== 6. the live paths against a fake board (a fake ssh, a fake console)"
F="$S/fake"
mkdir -p "$F/dev" "$F/boot/mmc0_extlinux" "$F/boot/mmc1_extlinux" "$F/proc" "$F/state" "$F/bin" "$S/fakebin" \
    "$F/sys/block/mmcblk0/device" "$F/sys/block/mmcblk1/device"
# the MMC core's word for each disk, as on the DK: the card mmcblk0 is an SD
# card, mmcblk1 the eMMC (G1)
echo SD > "$F/sys/block/mmcblk0/device/type"
echo MMC > "$F/sys/block/mmcblk1/device/type"
cp "$S/env.bin" "$F/dev/mmcblk0p7"
# the partitions as sysfs lists them under their disk, and the bootfs node
# (the runner's card_check asks for both; the fake's isblk takes a file
# under $F/dev for a block device unless state/notblock names it)
mkdir -p "$F/sys/block/mmcblk0/mmcblk0p7" "$F/sys/block/mmcblk0/mmcblk0p8"
touch "$F/sys/block/mmcblk0/mmcblk0p7/partition" "$F/sys/block/mmcblk0/mmcblk0p8/partition" "$F/dev/mmcblk0p8"
# the stock boot files of the card (names as #1281 lists them; contents fake)
printf 'stock Image.gz\n' > "$F/boot/Image.gz"
printf 'stock boot.scr.uimg\n' > "$F/boot/boot.scr.uimg"
printf 'stock stm32mp257f-dk.dtb\n' > "$F/boot/stm32mp257f-dk.dtb"
printf 'label stm32mp257f-dk\n  kernel /Image.gz\n' > "$F/boot/mmc0_extlinux/extlinux.conf"
printf 'label stm32mp257f-dk\n  kernel /Image.gz\n' > "$F/boot/mmc1_extlinux/extlinux.conf"
printf '100.00 300.00\n' > "$F/proc/uptime"
printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
printf '%s\n' "$CARD_TABLE" > "$F/state/lsblk"
# the console as the layer and mp2_identify would print it (section 4's lines, no stamps)
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$PASS_END" | sed 's/^[0-9:]\{8\} //' > "$F/console.txt"
manifest() { (cd "$F/boot" && find . -path ./yakogl -prune -o -type f -print0 | sort -z | xargs -0 sha256sum); }
manifest > "$S/boot-before.txt"
# the commands the fake ssh runs: fw_printenv (and fw_setenv, a symlink to
# it) fail as ST's envtools 0.3.5 does without /etc/fw_env.config; the reboot
# clears yako_once as U-Boot's hook does (setenv, saveenv: U-Boot writes the
# copy it did not load, with its flags + 1, uboot_saveenv below) unless
# state/mode says otherwise, and starts a new boot (uptime 1 s) or, in mode
# "die", never answers again; "noreboot" does nothing (the old boot goes on
# answering), "hang" holds the ssh session 20 s (state/hang_s seconds when
# that file is there), does nothing and leaves the time the hold began in
# state/hang_from
printf '#!/bin/sh\necho "Cannot initialize environment" >&2\nexit 1\n' > "$F/bin/fw_printenv"
ln -s fw_printenv "$F/bin/fw_setenv"
# the DK's xargs is BusyBox's (v1.36.1, /usr/bin/xargs -> busybox.nosuid),
# built without -0: it stops with "invalid option -- '0'", which on the board
# (2026-11-21) left install with an empty boot-sha256.txt
printf '#!/bin/sh\nfor a; do case "$a" in -0 | --null) echo "xargs: invalid option -- '"'"'0'"'"'" >&2; exit 1 ;; esac; done\nexec /usr/bin/xargs "$@"\n' > "$F/bin/xargs"
cat > "$F/bin/uboot_saveenv" <<EOF
#!/usr/bin/env python3
# uboot_saveenv PARTITION NAME...: U-Boot's setenv NAME (unset) and saveenv:
# the environment env_import_redund loads (one valid copy next to a blank
# one, or the copy the flags pick), NAME removed, written to the OTHER copy
# with the loaded copy's flags + 1 (env/mmc.c env_mmc_save)
import importlib.util, sys
spec = importlib.util.spec_from_file_location("ue", "$HERE/uboot_env.py")
ue = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ue)
class A:
    size, offset, offset2, redundant, second, allow_blank_copy = 0x2000, 0x7e000, 0x7c000, True, None, True
path = sys.argv[1]
img = ue.Image(path, A)
src = img.copies[img.active()]
dst = img.copies[1 - img.active()]
entries = ue.apply_unset(src.entries, [n.encode() for n in sys.argv[2:]])
data = b"".join(e + b"\\0" for e in entries) + b"\\0"
area = data + bytes(len(src.area) - len(data))
new = ue.header(area, (src.flags + 1) & 0xff) + area
buf = bytearray(open(path, "rb").read())
buf[dst.offset:dst.offset + len(new)] = new
open(path + ".new", "wb").write(buf)
EOF
cat > "$F/bin/findmnt" <<EOF
#!/bin/sh
cat "$F/state/findmnt"
EOF
cat > "$F/bin/lsblk" <<EOF
#!/bin/sh
cat "$F/state/lsblk"
EOF
printf '#!/bin/sh\necho fakeboard\n' > "$F/bin/uname"
# isblk NODE: test -b on the fake board (a stale node is a regular file: state/notblock)
cat > "$F/bin/isblk" <<EOF
#!/bin/sh
[ -f "\$1" ] || exit 1
grep -qxF "\${1##*/}" "$F/state/notblock" 2>/dev/null && exit 1
exit 0
EOF
printf '#!/bin/sh\nexit 0\n' > "$F/bin/who"
# sync does nothing on the fake board (and the fake ssh takes conv=fsync out
# of a dd): the host's sync waits for every dirty page of the host, so each
# board command with one took as long as the host's other writers made it
# (issue #11043)
printf '#!/bin/sh\nexit 0\n' > "$F/bin/sync"
cat > "$F/bin/systemctl" <<EOF
#!/bin/sh
case "\$1" in
is-system-running) exit 0 ;;
reboot)
    echo reboot >> "$F/state/reboots"
    mode=\$(cat "$F/state/mode" 2>/dev/null)
    case "\$mode" in
    die) touch "$F/state/dead" ;;
    noclear) printf '1.00 1.00\n' > "$F/proc/uptime" ;;
    noreboot) ;;
    flip | stale | emmc)
        # the next boot numbers the disks anew and leaves yako_once set (so
        # the runner's own disarm would write after the cycle): flip, the
        # card mmcblk2 comes back as mmcblk0; stale, the numbering stays but
        # /dev/mmcblk2p7 is a regular file (what dd once made on devtmpfs);
        # emmc, /boot is reported on mmcblk0, whose type is MMC; the card's
        # environment as the reboot left it is kept in state/env.at-reboot
        cp "$F/dev/mmcblk2p7" "$F/state/env.at-reboot"
        case "\$mode" in
        flip)
            mv "$F/dev/mmcblk2p7" "$F/dev/mmcblk0p7"; mv "$F/dev/mmcblk2p8" "$F/dev/mmcblk0p8" ;;
        stale) echo mmcblk2p7 > "$F/state/notblock" ;;
        emmc) echo MMC > "$F/sys/block/mmcblk0/device/type" ;;
        esac
        case "\$mode" in
        flip | emmc)
            printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
            sed s/mmcblk2/mmcblk0/g "$F/state/lsblk" > "$F/state/lsblk.n" && mv "$F/state/lsblk.n" "$F/state/lsblk" ;;
        esac
        printf '1.00 1.00\n' > "$F/proc/uptime" ;;
    hang)
        date +%s > "$F/state/hang_from"
        sleep "\$(cat "$F/state/hang_s" 2>/dev/null || echo 20)" ;;
    *)
        python3 -I "$F/bin/uboot_saveenv" "$F/dev/mmcblk0p7" yako_once &&
            mv "$F/dev/mmcblk0p7.new" "$F/dev/mmcblk0p7"
        # MP2_RAMLOG=1: the boot after the image's reset runs preboot; when it
        # is the ring save and the image wrote a ring (state/ramlog.src),
        # U-Boot's ext4write leaves it as /boot/yakogl/ramlog.bin
        pb=\$(python3 -I "$HERE/uboot_env.py" --redundant --allow-blank-copy --size 0x2000 --offset 0x7e000 --offset2 0x7c000 print "$F/dev/mmcblk0p7" -n preboot 2>/dev/null)
        printf '%s\n' "\$pb" > "$F/state/preboot.at-reboot"
        python3 -I "$HERE/uboot_env.py" --redundant --allow-blank-copy --size 0x2000 --offset 0x7e000 --offset2 0x7c000 print "$F/dev/mmcblk0p7" -n yako_ramlog > "$F/state/ramlog.at-reboot" 2>/dev/null
        if [ "\$pb" = "run yako_ramlog; run yako_hook" ] && grep -q "ext4write mmc " "$F/state/ramlog.at-reboot" && [ -f "$F/state/ramlog.src" ]; then
            cp "$F/state/ramlog.src" "$F/boot/yakogl/ramlog.bin"
        fi
        # MP2_SDLOG=1: the image copied its ring (state/sdlog.src) to the
        # card's whole-disk node at state/sdlog.sector before its reset
        if [ -f "$F/state/sdlog.src" ]; then
            dd if="$F/state/sdlog.src" of="$F/dev/mmcblk0" bs=512 seek="\$(cat "$F/state/sdlog.sector")" conv=notrunc status=none
        fi
        printf '1.00 1.00\n' > "$F/proc/uptime" ;;
    esac ;;
*) echo "fake systemctl: \$*" >&2; exit 1 ;;
esac
EOF
# the fake ssh: options skipped, the host ignored, the command logged, then
# run by sh with the board's paths rewritten into the scratch tree (dd of=
# a block device would not truncate: notrunc keeps the file's tail)
cat > "$S/fakebin/ssh" <<EOF
#!/bin/bash
F="$F"
opts=
while [ \$# -gt 0 ]; do case "\$1" in -o) opts="\$opts \$2"; shift 2 ;; -*) shift ;; *) break ;; esac; done
shift   # the host
cmd="\$*"
printf '%s\n' "\$cmd" >> "\$F/ssh.log"
printf '%s\n' "\$cmd" >> "\$F/ssh.all.log"
printf '%s\n' "\${opts# }" >> "\$F/ssh.opts"
[ -e "\$F/state/dead" ] && exit 255
# state/ddfail: a read of the partition fails as an ssh that drops would
[ -e "\$F/state/ddfail" ] && case "\$cmd" in *"dd if="*) exit 255 ;; esac
# state/slowdd: a write of the partition holds until state/dd_go is there
# (the test sends its signal in it); state/write_held is there from the
# moment it holds
[ -e "\$F/state/slowdd" ] && case "\$cmd" in *"dd of="*)
    echo held > "\$F/state/write_held"
    while [ ! -e "\$F/state/dd_go" ]; do sleep 0.1; done ;; esac
# state/holdread: a read of the partition holds 100 s and returns nothing;
# state/read_held is there from the moment it holds (a signal arrives in it)
[ -e "\$F/state/holdread" ] && case "\$cmd" in *"dd if="*) echo held > "\$F/state/read_held"; exec sleep 100 ;; esac
cmd=\$(printf '%s' "\$cmd" | sed -E -e "s#/boot(/|[ );']|\$)#\$F/boot\\1#g" -e "s#/dev/(mmcblk[0-9]+p[0-9]+)#\$F/dev/\\1#g" -e "s#/dev/(mmcblk[0-9]+)([^0-9p]|\\\$)#\$F/dev/\\1\\2#g" \\
    -e "s#test -b #isblk #g" -e "s#/proc/uptime#\$F/proc/uptime#g" -e "s#/sys/block/#\$F/sys/block/#g" -e "s#/proc/sys/vm/drop_caches#\$F/proc/drop_caches#g" -e "s#conv=fsync#conv=notrunc#g")
PATH="\$F/bin:\$PATH" exec sh -c "\$cmd"
EOF
printf '#!/bin/sh\nexit 0\n' > "$S/fakebin/stty"
chmod +x "$F"/bin/* "$S"/fakebin/*
# (the fake ssh ignores the host; a bare name, not login@host: a shape the
# release redaction scan does not count, as the fixtures above)
live() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART=$F/console.txt LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=${RUN_BOUND:-1} RETURN_BOUND=${RETURN_BOUND:-1} "$B" "$@"; }
# live_bg: the same as the runner's own process (exec), so a signal reaches it
live_bg() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART=$F/console.txt LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=${RUN_BOUND:-1} RETURN_BOUND=${RETURN_BOUND:-1} exec "$B" "$@"; }
LEFTF=$S/board.mp2-left   # the state file beside the lock
# wait_for FILE PATTERN SECONDS: until FILE has a line matching PATTERN
wait_for() { local i=0; while [ "$i" -lt $(($3 * 5)) ]; do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; i=$((i + 1)); done; return 1; }
# person_bootcmd VALUE: what a person does at U-Boot's prompt (setenv bootcmd; saveenv), never the runner
person_bootcmd() { ENVT set "$PART" "$PART.p" "bootcmd=$1" >/dev/null && mv "$PART.p" "$PART"; }
leaks_live() { leaks "$1" || grep -q "$F/console.txt" <<<"$1"; }
PART="$F/dev/mmcblk0p7"

out=$(live install 2>&1)
rc=$?
check "live install (preboot): rc 0, no NEEDS A PERSON, the UNDO naming preboot printed, one dd of=, 'installed' from preboot, no host or console path in the output" \
    eval '[ "$rc" = 0 ] && ! grep -q "NEEDS A PERSON" <<<"$out" && grep -q "UNDO, should anything" <<<"$out" && [ "$(grep -c "dd of=" "$F/ssh.log")" = 1 ] &&
          grep -q "deletes preboot and the yako_\* variables" <<<"$out" &&
          grep -q "installed: U-Boot runs yako_hook from preboot=run yako_hook, before .run bootcmd_stm32mp." <<<"$out" && ! leaks_live "$out"'
check "live install (G4, preboot): bootcmd is NOT written; preboot=run yako_hook and the hook's variables are (yako_part 8, yako_addr 0xa0000000, yako_bootcmd_prev), both copies check" \
    eval '[ "$(vals "$PART" bootcmd preboot yako_bootcmd_prev yako_part yako_addr | paste -sd"|" -)" = "run bootcmd_stm32mp|run yako_hook|run bootcmd_stm32mp|8|0xa0000000" ] && ENVT check "$PART" >/dev/null'
check "live install: the pristine image is kept on the host (mode 600) and on the card, byte for byte" \
    eval 'p=$(ls "$S"/backup/*-u-boot-env.bin 2>/dev/null | head -1); [ -n "$p" ] && cmp -s "$p" "$S/env.bin" && [ "$(stat -c %a "$p")" = 600 ] && cmp -s "$F/boot/yakogl/backup/u-boot-env.bin" "$S/env.bin"'
check "live install: boot-sha256.txt lists the five stock files and checks" \
    eval '[ "$(wc -l < "$F/boot/yakogl/backup/boot-sha256.txt")" = 5 ] && (cd "$F/boot" && sha256sum -c --quiet yakogl/backup/boot-sha256.txt)'
check "live install: no board command needs GNU xargs -0 (the DK's xargs is BusyBox's)" \
    eval '! grep -q "xargs -0" "$F/ssh.log"'
check "live install: a backup left with an empty boot-sha256.txt (a cut-off first install) counts as a first install" \
    eval 'grep -q "test -s /boot/yakogl/backup/boot-sha256.txt; then echo kept" "$F/ssh.log"'
check "live install: the bytes outside the two copies of the partition are untouched" \
    eval 'cmp -s <(head -c $((0x7c000)) "$S/env.bin") <(head -c $((0x7c000)) "$PART")'
: > "$F/ssh.log"
out=$(live install 2>&1)
check "live install again: 'installed already, byte for byte; nothing to do', no write, no second pristine image" \
    eval 'grep -q "installed already, byte for byte" <<<"$out" && ! grep -q "dd of=" "$F/ssh.log" && [ "$(ls "$S"/backup/*-u-boot-env.bin | wc -l)" = 1 ]'
out=$(live status 2>&1)
rc=$?
check "live status (preboot): rc 0, 'install: ok' read from preboot=run yako_hook with bootcmd as ST has it, the env and bootfs devices on the SD card, 'stock boot files: unchanged since install', nothing left" \
    eval '[ "$rc" = 0 ] && grep -q "^install: ok" <<<"$out" && grep -qx "preboot=run yako_hook" <<<"$out" && grep -qx "bootcmd=run bootcmd_stm32mp" <<<"$out" && grep -q "^env partition: /dev/mmcblk0p7 .*bootfs: /dev/mmcblk0p8 (U-Boot part 8, card /dev/mmcblk0)" <<<"$out" &&
          grep -q "stock boot files: unchanged since install" <<<"$out" && grep -q "^left behind: nothing recorded" <<<"$out"'

# restore (print-only): the undo lines with the card's u-boot-env resolved now
out=$(BOARD_HOST=$FAKE_HOST dry restore "$S/env.bin" 2>&1)
rc=$?
check "restore --dry-run: rc 0, no stub, the board asked only findmnt/lsblk/sysfs/test -b (no DRY dd), the undo printed for /dev/mmcblk0p7 (seek 992, 16 KiB)" \
    eval '[ "$rc" = 0 ] && untouched && ! grep "^DRY board" <<<"$out" | grep -q "dd " && grep -q "^DRY board.*findmnt" <<<"$out" && grep -q "^DRY board\$ test -b /dev/mmcblk0p7" <<<"$out" &&
          grep -qF "  host\$ tail -c +507905 $S/env.bin | head -c 16384 | ssh <BOARD_HOST> '"'"'dd of=/dev/mmcblk0p7 bs=512 seek=992 conv=fsync'"'"'" <<<"$out" && ! leaks "$out"'
cp "$PART" "$S/restore-before.bin"
: > "$F/ssh.log"
out=$(live restore 2>&1)
rc=$?
check "live restore: rc 0, the newest pristine image of install, the card's u-boot-env resolved now (/dev/mmcblk0p7 on /dev/mmcblk0, type SD), the dd and read-back lines printed with it" \
    eval '[ "$rc" = 0 ] && p=$(ls "$S"/backup/*-u-boot-env.bin | tail -1) && grep -q "restore: the card.s u-boot-env is /dev/mmcblk0p7 now (PARTLABEL u-boot-env on /dev/mmcblk0, the disk /boot is mounted from, device type SD" <<<"$out" &&
          grep -qF "  the image: $p (sha256 $(sha256sum "$p" | cut -d" " -f1)" <<<"$out" && grep -qF "  host\$ tail -c +507905 $p | head -c 16384 | ssh <BOARD_HOST> '"'"'dd of=/dev/mmcblk0p7 bs=512 seek=992 conv=fsync'"'"'" <<<"$out" &&
          grep -qF "  host\$ ssh <BOARD_HOST> '"'"'dd if=/dev/mmcblk0p7 bs=64k status=none'"'"' | tail -c +507905 | head -c 16384 | cmp -" <<<"$out" && ! leaks_live "$out"'
check "live restore: it ran no dd and wrote nothing on the board (the command log has no dd, rm, cp or cat >; the partition byte for byte)" \
    eval '[ -s "$F/ssh.log" ] && ! grep -qE "(^| |;)(dd|rm|cp|mv|tee) |cat >|systemctl" "$F/ssh.log" && cmp -s "$S/restore-before.bin" "$PART" && ! grep -q "UNDO" <<<"$out"'

: > "$F/ssh.log"
: > "$F/ssh.opts"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" trial 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-trial-* 2>/dev/null | head -1)
trial_out=$out
trial_rd=$rd
check "live run (comes back): rc 0 and the verdict line byte for byte but the seconds: done, row, complete, pass:mp2_identify" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk trial rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=[0-9]+s$" <<<"$out"'
check "live run: the verdict line has board.sh's shape (<runner> <board> <name> rc= verdict= boot= row boot_verdict= result= back_after=)" \
    eval 'grep -qE "^board-stm32mp2.sh stm32mp257f-dk [A-Za-z0-9_-]+ rc=[0-9]+ verdict=[a-z_]+ boot=uboot-sd (row|blind) boot_verdict=[a-z_]+ result=(pass|fail):[A-Za-z0-9_]+ back_after=([0-9]+s|absent)$" <<<"$out"'
check "live run: the record (meta.txt, console.txt, INDEX.txt), the console redacted, the index names the verdict" \
    eval '[ -n "$rd" ] && [ -s "$rd/meta.txt" ] && [ -s "$rd/console.txt" ] && [ -s "$rd/INDEX.txt" ] && grep -q "^verdict: board-stm32mp2.sh stm32mp257f-dk trial rc=0 verdict=done" "$rd/INDEX.txt" &&
          grep -q "mp2_identify: PASS" "$rd/console.txt" && ! grep -rq "mp2board\|$F/console.txt" "$rd"'
check "live run: the one-shot was armed with the staged file, cleared by the boot, the staged image removed, the hook still installed" \
    eval 'grep -q "^token=trial-" "$rd/meta.txt" && grep -q "dd if=/dev/mmcblk0p7 bs=64k status=none$" "$F/ssh.log" && [ "$(vals "$PART" yako_once | head -1)" = - ] && [ -z "$(ls "$F"/boot/yakogl/once-*.bin 2>/dev/null)" ] && [ "$(vals "$PART" bootcmd preboot | paste -sd"|" -)" = "run bootcmd_stm32mp|run yako_hook" ] && grep -q "^staged=.*read back equal" "$rd/meta.txt"'
check "live run: one reboot, after the arm's write (dd of=) and its read-back (dd if=, compared and decoded on the host)" \
    eval '[ "$(grep -c "systemctl reboot" "$F/ssh.log")" = 1 ] && w=$(grep -n "dd of=/dev/mmcblk0p7" "$F/ssh.log" | tail -1 | cut -d: -f1); r=$(grep -n "systemctl reboot" "$F/ssh.log" | cut -d: -f1);
          [ -n "$w" ] && [ "$w" -lt "$r" ] && [ "$(awk -v w="$w" -v r="$r" "NR > w && NR < r" "$F/ssh.log" | grep -c "^dd if=/dev/mmcblk0p7 bs=64k status=none$")" -ge 1 ]'
check "live run: the wait is written in the record (wait_bound=2) and back_after is at least the 5 s poll" \
    eval 'grep -qx "wait_bound=2" "$rd/meta.txt" && [ "$(( $(sed -n "s/^t_back=//p" "$rd/meta.txt") - $(sed -n "s/^t_reboot=//p" "$rd/meta.txt") ))" -ge 5 ]'
check "live run (G7): every ssh checks the host key and records none (StrictHostKeyChecking=yes, UpdateHostKeys=no), never StrictHostKeyChecking=no" \
    eval '[ -s "$F/ssh.opts" ] && ! grep -v "StrictHostKeyChecking=yes" "$F/ssh.opts" | grep -q . && ! grep -v "UpdateHostKeys=no" "$F/ssh.opts" | grep -q . && ! grep -q "StrictHostKeyChecking=no" "$F/ssh.opts"'
check "live run: the state file was written ahead of the changes and cleared at the end; the record says what was planned (left=...)" \
    eval '[ ! -e "$LEFTF" ] && grep -q "^left=armed yako_once=trial-" "$rd/meta.txt" && grep -q "^left=rebooting with yako_once=trial-" "$rd/meta.txt"'
: > "$F/ssh.opts"
out=$(MP2_KNOWN_HOSTS=$S/known_hosts.board live status 2>&1)
check "live status with MP2_KNOWN_HOSTS (G7): ssh reads that file only (UserKnownHostsFile, no global file), still strict" \
    eval '! grep -v "UserKnownHostsFile=$S/known_hosts.board" "$F/ssh.opts" | grep -q . && ! grep -v "GlobalKnownHostsFile=/dev/null" "$F/ssh.opts" | grep -q . && ! grep -v "StrictHostKeyChecking=yes" "$F/ssh.opts" | grep -q . && [ ! -e "$S/known_hosts.board" ]'

# the hold: the same run with MP2_HOLD_S=3 prints the hold line when the PASS line shows, waits, and the verdict line is the same
: > "$F/ssh.log"
out=$(MP2_HOLD_S=3 live run "$S/img/mp2.bin" "$S/live-logs" held 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-held-* 2>/dev/null | head -1)
check "live run with MP2_HOLD_S=3: rc 0, one 'hold: result seen at <UTC ISO>, holding 3s' line before the verdict, the verdict line the same as without" \
    eval '[ "$rc" = 0 ] && [ "$(grep -c "^hold: " <<<"$out")" = 1 ] && grep -qE "^hold: result seen at [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z, holding 3s$" <<<"$out" &&
          [ "$(grep -n "^hold: " <<<"$out" | cut -d: -f1)" -lt "$(grep -n "verdict=done" <<<"$out" | head -1 | cut -d: -f1)" ] &&
          grep -qE "^board-stm32mp2.sh stm32mp257f-dk held rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=[0-9]+s$" <<<"$out"'
check "live run with MP2_HOLD_S=3: the record has hold_s=3 and wait_bound=5 (the bound extended by the hold), back_after covers the hold" \
    eval 'grep -qx "hold_s=3" "$rd/meta.txt" && grep -qx "wait_bound=5" "$rd/meta.txt" && [ "$(( $(sed -n "s/^t_back=//p" "$rd/meta.txt") - $(sed -n "s/^t_reboot=//p" "$rd/meta.txt") ))" -ge 8 ]'
check "live run without MP2_HOLD_S (the first run): no hold line, no hold_s in the record" \
    eval '! grep -q "^hold:" <<<"$trial_out" && ! grep -q "^hold_s=" "$trial_rd/meta.txt"'

# a run that hangs on purpose: the console has the hang line and no PSCI line
cp "$F/console.txt" "$F/console.pass"
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$HANG" | sed 's/^[0-9:]\{8\} //' > "$F/console.txt"
: > "$F/ssh.log"
out=$(WDOG_BOUND=2 live run --expect-watchdog "$S/img/mp2.bin" "$S/live-logs" wdog 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-wdog-* 2>/dev/null | head -1)
check "live run --expect-watchdog (comes back, hang line, no PSCI line): rc 0 and verdict=watchdog_reset, boot_verdict=hung" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk wdog rc=0 verdict=watchdog_reset boot=uboot-sd row boot_verdict=hung result=none back_after=[0-9]+s$" <<<"$out"'
check "live run --expect-watchdog without MP2_HOLD_S: no hold line" eval '! grep -q "^hold:" <<<"$out"'
check "live run --expect-watchdog: the record has expect_wdog=1 and wait_bound=2, the index shows the hang line, one reboot, the staged image removed" \
    eval 'grep -qx "expect_wdog=1" "$rd/meta.txt" && grep -qx "wait_bound=2" "$rd/meta.txt" && grep -q "mp2_hello: hanging on purpose" "$rd/INDEX.txt" &&
          [ "$(grep -c "systemctl reboot" "$F/ssh.log")" = 1 ] && [ -z "$(ls "$F"/boot/yakogl/once-*.bin 2>/dev/null)" ]'
# the hold on a sample's result line (gc_triangle: PASS (0 failing checks)): the hold line shows and the verdict is pass:gc_triangle
TRI_END='12:00:06 gc_triangle: PASS (0 failing checks)
12:00:06 mp2: gc_triangle done: PSCI SYSTEM_RESET at 4120 ms'
printf '%s\n%s\n%s\n' "$UBOOT" "$LAYER" "$TRI_END" | sed 's/^[0-9:]\{8\} //' > "$F/console.txt"
: > "$F/ssh.log"
out=$(MP2_HOLD_S=3 live run "$S/img/mp2.bin" "$S/live-logs" holdtri 2>&1)
rc=$?
check "live run with MP2_HOLD_S=3 on a gc_triangle console: the hold line shows and the verdict has result=pass:gc_triangle" \
    eval '[ "$rc" = 0 ] && [ "$(grep -c "^hold: result seen" <<<"$out")" = 1 ] && grep -qE " verdict=done boot=uboot-sd row boot_verdict=complete result=pass:gc_triangle back_after=[0-9]+s$" <<<"$out"'
cp "$F/console.pass" "$F/console.txt"

# the console file (a leased console, P10 H2): the file the session agent
# fills grows during the run; the bytes it had before the capture are not
# this run's (here an older run's FAIL and end lines). feed FILE LINES...:
# in the background, once the fake board has been told to reboot, append the
# lines (no stamps) one by one, the last ones after the board is back (the
# caller lags behind the board)
CFILE=$S/dkcon-feed.example.lab
feed() {
    local f=$1
    shift
    (
        wait_for "$F/ssh.log" "systemctl reboot" 30 || exit 0
        for l in "$@"; do printf '%s\r\n' "$l" >> "$f"; sleep 0.7; done
    ) &
    FEED=$!
}
plain_lines() { sed -E 's/^[0-9:]{8} //' "$1"; }
live_file() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART="file:$CFILE" LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=${RUN_BOUND:-1} RETURN_BOUND=${RETURN_BOUND:-1} "$B" "$@"; }
OLD_RUN='12:00:00 mp2_identify: FAIL: an older run
12:00:01 mp2: mp2_identify done: PSCI SYSTEM_RESET at 999 ms'
mapfile -t YKR_LINES < <(sed 's/^[0-9:]\{8\} //' "$YKR/pass.console.txt")
printf '%s\n' "$OLD_RUN" | sed 's/^[0-9:]\{8\} //' > "$CFILE"
cp "$CFILE" "$S/cfile.before"
: > "$F/ssh.log"
feed "$CFILE" "${YKR_LINES[@]}"
out=$(RUN_BOUND=25 live_file run "$S/img/mp2.bin" "$S/live-logs" cfile 2>&1)
rc=$?
wait "$FEED" 2>/dev/null
rd=$(ls -d "$S"/live-logs/*-cfile-* 2>/dev/null | head -1)
check "live run with a console file that grows during the run (BOARD_UART=file:): rc 0, verdict=done, row, complete, result=record:CASE" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk cfile rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=[0-9]+s resets=absent record=594b0101,00010101,00000001,00000000$" <<<"$out"'
check "live run with a console file: console.raw holds exactly the bytes appended after the capture started, console.txt their lines stamped, the older run's lines in neither" \
    eval '[ -n "$rd" ] && cmp -s "$rd/console.raw" <(tail -c +$(($(stat -c %s "$S/cfile.before") + 1)) "$CFILE") && [ "$(plain_lines "$rd/console.txt")" = "$(printf "%s\n" "${YKR_LINES[@]}")" ] &&
          grep -qE "^[0-9]{2}:[0-9]{2}:[0-9]{2} gl_test: all: 0 of 1 cases failed" "$rd/console.txt" && ! grep -q "an older run" "$rd/console.raw" "$rd/console.txt"'
check "live run with a console file: meta.txt has console_capture=file and console_file_start with the offset, no row_eligible=no, the path nowhere in the record or the output (<BOARD_UART>), the file not truncated" \
    eval 'grep -qx "console_capture=file" "$rd/meta.txt" && grep -qE "^console_file_start=.* offset $(stat -c %s "$S/cfile.before")$" "$rd/meta.txt" && ! grep -q "^row_eligible=" "$rd/meta.txt" &&
          ! grep -q "^console_via=" "$rd/meta.txt" && ! grep -rq "dkcon-feed" "$rd" && ! grep -q "dkcon-feed" <<<"$out" && ! leaks_live "$out" && cmp -s "$S/cfile.before" <(head -c $(stat -c %s "$S/cfile.before") "$CFILE")'
# the same file and BOARD_CONSOLE_LOG (BOARD_UART names a device: the file wins), without the end line
: > "$F/ssh.log"
NOEND=("${YKR_LINES[@]:0:${#YKR_LINES[@]}-1}")
feed "$CFILE" "${NOEND[@]}"
t0=$(date +%s)
out=$(RUN_BOUND=12 BOARD_CONSOLE_LOG=$CFILE live run "$S/img/mp2.bin" "$S/live-logs" cfnoend 2>&1)
rc=$?
t1=$(date +%s)
wait "$FEED" 2>/dev/null
rd=$(ls -d "$S"/live-logs/*-cfnoend-* 2>/dev/null | head -1)
check "live run, console file without the end line (BOARD_CONSOLE_LOG): rc 4, verdict=no_end_line, row, image_started; the end line in the file from before the run does not count" \
    eval '[ "$rc" = 4 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk cfnoend rc=4 verdict=no_end_line boot=uboot-sd row boot_verdict=image_started result=record:CASE back_after=[0-9]+s resets=absent record=594b0101,00010101,00000001,00000000$" <<<"$out"'
check "live run, console file without the end line: the file was followed for RUN_BOUND s from the reboot (12 s), console_via names BOARD_CONSOLE_LOG, the device BOARD_UART unopened" \
    eval '[ $((t1 - t0)) -ge 12 ] && grep -qx "console_capture=file" "$rd/meta.txt" && grep -q "^console_via=the farm.s console connection (BOARD_CONSOLE_LOG" "$rd/meta.txt" &&
          grep -q "gl_test: all: 0 of 1" "$rd/console.txt" && ! grep -rq "dkcon-feed" "$rd" && ! leaks_live "$out"'
# the fatal-error reset through the console file
: > "$F/ssh.log"
feed "$CFILE" "MP2:B console up (USART2, polled)" "mp2: fatal error 4" "mp2: fatal error: PSCI SYSTEM_RESET at 394 ms"
out=$(RUN_BOUND=25 live_file run "$S/img/mp2.bin" "$S/live-logs" cffatal 2>&1)
rc=$?
wait "$FEED" 2>/dev/null
check "live run, console file ending in the fatal-error reset: rc 4, verdict=fatal_error, row, boot_verdict=fatal" \
    eval '[ "$rc" = 4 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk cffatal rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=[0-9]+s$" <<<"$out"'

# G10: the reboot command did not reboot: the old boot goes on answering
echo noreboot > "$F/state/mode"
printf '100000.00 300.00\n' > "$F/proc/uptime"
: > "$F/ssh.log"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" norb 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-norb-* 2>/dev/null | head -1)
check "live run whose reboot did not happen (G10): rc 4, verdict not_rebooted, no NEEDS A PERSON" \
    eval '[ "$rc" = 4 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk norb rc=4 verdict=not_rebooted boot=uboot-sd row .* back_after=absent$" <<<"$out" && ! grep -q "NEEDS A PERSON" <<<"$out"'
check "live run whose reboot did not happen (G10): disarmed (the pre-arm environment back: no yako_once, yako_file not this run's), the staged image removed, rebooted=0 in the record, no state left" \
    eval '[ "$(vals "$PART" yako_once | head -1)" = - ] && ! vals "$PART" yako_file | grep -q norb &&[ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] &&
          grep -qx "rebooted=0" "$rd/meta.txt" && grep -qx "disarmed=not rebooted" "$rd/meta.txt" && [ ! -e "$LEFTF" ] && [ "$(grep -c "systemctl reboot" "$F/ssh.log")" = 1 ]'
: > "$F/ssh.log"
out=$(MP2_REBOOT_GRACE=3 RUN_BOUND=100 RETURN_BOUND=100 live run "$S/img/mp2.bin" "$S/live-logs" norbg 2>&1)
rc=$?
check "live run whose reboot did not happen, MP2_REBOOT_GRACE=3 inside a 200 s bound: not_rebooted at the first poll after the grace, disarmed" \
    eval '[ "$rc" = 4 ] && grep -q " verdict=not_rebooted " <<<"$out" && [ "$(vals "$PART" yako_once | head -1)" = - ] && [ "$(grep -c "cut -d. -f1 /proc/uptime" "$F/ssh.log")" = 1 ]'

# the one-shot not cleared by the boot: the cycle's own disarm, rc 6, and a
# record, not an exit without a verdict
echo noclear > "$F/state/mode"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" noclr 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-noclr-* 2>/dev/null | head -1)
check "live run whose boot left yako_once set: rc 6, verdict done, the one-shot disarmed by the runner, recorded, nothing left" \
    eval '[ "$rc" = 6 ] && grep -q " rc=6 verdict=done " <<<"$out" && [ "$(vals "$PART" yako_once yako_file | paste -sd"|" -)" = "-|-" ] &&
          grep -qx "disarmed=after the cycle" "$rd/meta.txt" && [ ! -e "$LEFTF" ]'
rm -f "$F/state/mode"

# MP2_RAMLOG=1 against the fake board: the image's ring (the pass console,
# no stamps, in ramlog.c's format at 0x10000 bytes) is what the fake U-Boot
# saves on the boot after the reset when preboot is the ring save
sed 's/^[0-9:]\{8\} //' "$F/console.txt" > "$S/rl-console.txt"
python3 -I - "$F/state/ramlog.src" "$S/rl-console.txt" <<'PY'
import struct, sys
text = open(sys.argv[2], "rb").read()
size = 0x10000 - 32
data = bytearray(size)
data[:len(text)] = text
open(sys.argv[1], "wb").write(struct.pack("<8I", 0x474C4B59, 1, size, len(text), text.count(b"\n"), 0, 0, 0) + bytes(data))
PY
live_rl() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART='' MP2_NO_CONSOLE=1 MP2_RAMLOG=1 LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=1 RETURN_BOUND=1 "$B" "$@"; }
: > "$F/ssh.log"
out=$(live_rl run "$S/imgr/zephyr.bin" "$S/live-logs" rlpass 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-rlpass-* 2>/dev/null | head -1)
check "live ramlog run (blind): rc 0, the verdict computed from the ring's text: done, complete, pass:mp2_identify, still 'blind', marked console=ramlog" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk rlpass rc=0 verdict=done boot=uboot-sd blind boot_verdict=complete result=pass:mp2_identify back_after=[0-9]+s console=ramlog$" <<<"$out"'
check "live ramlog run: the record: console.txt and ramlog.txt from the ring, console_source=ramlog, row_eligible=no, ramlog=decoded, ramlog_sha256, no ramlog.bin kept" \
    eval '[ -n "$rd" ] && grep -q "^mp2_identify: PASS" "$rd/console.txt" && cmp -s "$rd/console.txt" "$rd/ramlog.txt" && grep -qx "console_source=ramlog" "$rd/meta.txt" && grep -qx "row_eligible=no" "$rd/meta.txt" &&
          grep -qx "ramlog=decoded" "$rd/meta.txt" && grep -qx "ramlog_sha256=$(sha256sum < "$F/state/ramlog.src" | cut -d" " -f1)" "$rd/meta.txt" && [ ! -e "$rd/ramlog.bin" ] && grep -q "mp2_identify: PASS" "$rd/INDEX.txt"'
check "live ramlog run: the boot ran preboot=run yako_ramlog; run yako_hook with the snippet; after the run preboot=run yako_hook again, yako_ramlog* and the one-shot unset" \
    eval '[ "$(cat "$F/state/preboot.at-reboot")" = "$RL_PREBOOT" ] && grep -q "ext4write mmc \${boot_instance}:\${yako_part} \${yako_ramlog_addr} /yakogl/ramlog.bin" "$F/state/ramlog.at-reboot" &&
          [ "$(vals "$PART" preboot yako_ramlog yako_ramlog_addr yako_ramlog_size yako_once | paste -sd"|" -)" = "run yako_hook|-|-|-|-" ] && grep -qx "ramlog_preboot=removed after the cycle (preboot=run yako_hook)" "$rd/meta.txt" && ENVT check "$PART" >/dev/null'
check "live ramlog run: ramlog.bin read then deleted on the card, the bootfs list back to the staged one, the stock files unchanged, the staged image removed, no state left" \
    eval 'in_order "$(cat "$F/ssh.log")" "systemctl reboot" "cat /boot/yakogl/ramlog.bin" "rm -f /boot/yakogl/ramlog.bin" "find . -xdev" "rm -f /boot/yakogl/once-rlpass-" &&
          [ ! -e "$F/boot/yakogl/ramlog.bin" ] && grep -qx "bootfs_list=staged" "$rd/meta.txt" && grep -qx "stock_files=unchanged" "$rd/meta.txt" && grep -qx "ramlog_removed=yes" "$rd/meta.txt" &&
          [ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] && [ ! -e "$LEFTF" ] && ! leaks_live "$out"'
# no ring came back (the image never wrote one, or DDR lost it): done, boot_verdict unknown, not a pass
mv "$F/state/ramlog.src" "$F/state/ramlog.src.keep"
: > "$F/ssh.log"
out=$(live_rl run "$S/imgr/zephyr.bin" "$S/live-logs" rlnone 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-rlnone-* 2>/dev/null | head -1)
check "live ramlog run with no ramlog.bin: rc 0, verdict=done boot_verdict=unknown result=none (not a pass), blind, ramlog=missing named as the documented limit (line, meta, WARNING and NOTE), the ring save removed all the same" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk rlnone rc=0 verdict=done boot=uboot-sd blind boot_verdict=unknown result=none back_after=[0-9]+s ramlog=missing:ddr_lost_in_warm_reset$" <<<"$out" &&
          grep -qx "ramlog_limit=ddr_lost_in_warm_reset" "$rd/meta.txt" && grep -q "WARNING: MP2_RAMLOG=1: the DK.s warm reset does not keep DDR" <<<"$out" && grep -q "NOTE: no ring came back (ramlog=missing), as documented" <<<"$out" &&
          grep -qx "ramlog=missing" "$rd/meta.txt" && grep -qx "row_eligible=no" "$rd/meta.txt" && ! grep -q "^console_source=" "$rd/meta.txt" && [ ! -s "$rd/console.txt" ] &&
          [ "$(vals "$PART" preboot yako_ramlog | paste -sd"|" -)" = "run yako_hook|-" ] && ! grep -q "rm -f /boot/yakogl/ramlog.bin" "$F/ssh.log"'
mv "$F/state/ramlog.src.keep" "$F/state/ramlog.src"
# alongside a console: the console is the verdict's, the ring is kept as ramlog.txt
: > "$F/ssh.log"
out=$(MP2_RAMLOG=1 live run "$S/imgr/zephyr.bin" "$S/live-logs" rlcon 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-rlcon-* 2>/dev/null | head -1)
check "live ramlog run alongside a console: rc 0, the row's verdict from the console (no console=ramlog), the ring's text kept as ramlog.txt, no row_eligible=no" \
    eval '[ "$rc" = 0 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk rlcon rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=[0-9]+s$" <<<"$out" &&
          grep -q "^mp2_identify: PASS" "$rd/ramlog.txt" && ! grep -q "^console_source=" "$rd/meta.txt" && ! grep -q "^row_eligible=" "$rd/meta.txt" && [ ! -e "$F/boot/yakogl/ramlog.bin" ]'
# what a run cut off after the reset leaves (the ring save in preboot, a
# saved ramlog.bin): the next run refuses, disarm takes both away
ENVT set "$PART" "$PART.r" "preboot=$RL_PREBOOT" "yako_ramlog=echo ring" yako_ramlog_addr=0xb0100000 yako_ramlog_size=0x10000 >/dev/null && mv "$PART.r" "$PART"
cp "$F/state/ramlog.src" "$F/boot/yakogl/ramlog.bin"
: > "$F/ssh.log"
out=$(live_rl run "$S/imgr/zephyr.bin" "$S/live-logs" rlleft 2>&1)
rc=$?
cp "$F/ssh.log" "$S/rlleft.ssh.log"
out2=$(live disarm 2>&1)
rc2=$?
check "ramlog left behind: the next run refuses (rc 3, 'disarm' named, no write); disarm (rc 0) puts preboot=run yako_hook back, unsets yako_ramlog*, removes ramlog.bin" \
    eval '[ "$rc" = 3 ] && grep -q "preboot is a run.s ring save .* .disarm. puts preboot=run yako_hook back" <<<"$out" && ! grep -q "dd of=" "$S/rlleft.ssh.log" &&
          [ "$rc2" = 0 ] && [ "$(vals "$PART" preboot yako_ramlog yako_ramlog_addr yako_ramlog_size | paste -sd"|" -)" = "run yako_hook|-|-|-" ] && [ ! -e "$F/boot/yakogl/ramlog.bin" ] && ENVT check "$PART" >/dev/null'

# G11: the lock's watchdog sends TERM while the reboot's ssh is in the
# foreground (state/mode hang: it holds the session HOLD_MAX + 8 s); the run
# must end at once through its undo, well inside the watchdog's 10 s before
# KILL.
# The watchdog counts HOLD_MAX from the lock, so this is that case only when
# the run reached the reboot inside HOLD_MAX. 12 s is enough on an idle host
# (the reboot comes about 5 s after the start) and not on a loaded one: on
# 2026-11-23 a gate run had the watchdog fire before the arm, and the undo
# check below failed on a run that had nothing to undo (issue #11043). So a
# run the watchdog ended before the reboot is not judged: the case runs again
# with HOLD_MAX doubled, and the first run that reached the reboot is the one
# the two checks read. A run that ended any other way is judged as it is.
# "Reached" is the fake board holding the reboot's ssh (state/hang_from), not
# the ssh's line in ssh.log: that line comes a moment before the hold.
echo hang > "$F/state/mode"
printf '100.00 300.00\n' > "$F/proc/uptime"
reached=0
for hold in 12 24 48 96; do
    : > "$F/ssh.log"
    rm -f "$F/state/hang_from"
    echo $((hold + 8)) > "$F/state/hang_s"
    HOLD_MAX=$hold live_bg run "$S/img/mp2.bin" "$S/live-logs" "wdkill$hold" > "$S/wdkill.out" 2>&1 &
    pid=$!
    wait "$pid"
    rc=$?
    end=$(date +%s)
    out=$(cat "$S/wdkill.out")
    if [ -s "$F/state/hang_from" ]; then
        reached=1
        break
    fi
    [ "$rc" = 143 ] && grep -q "held the board past ${hold}s" <<<"$out" || break
    [ "$hold" = 96 ] || echo "  (HOLD_MAX=$hold: the watchdog fired before the run reached the reboot; the case again with twice the time)"
done
rm -f "$F/state/hang_s"
[ "$reached" = 1 ] || echo "  (no run reached the reboot's ssh; the last one: HOLD_MAX=$hold, rc $rc. The two checks below read it and fail)"
check "G11: the lock's watchdog TERM during the reboot's ssh (HOLD_MAX 12 s, doubled up to 96 s while the host does not reach the reboot in it): rc 143 before the held ssh would have ended, the watchdog's lines shown" \
    eval '[ "$reached" = 1 ] && [ "$rc" = 143 ] && [ "$end" -lt "$(($(cat "$F/state/hang_from") + hold + 8))" ] && grep -q "SIGTERM: ending through the undo" <<<"$out" && grep -q "held the board past ${hold}s" <<<"$out"'
check "G11: the undo ran: the pre-arm environment back (no yako_once, yako_file not this run's), the staged image removed, the state file cleared, the lock free" \
    eval '[ "$(vals "$PART" yako_once | head -1)" = - ] && ! vals "$PART" yako_file | grep -q wdkill &&[ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] && [ ! -e "$LEFTF" ] &&
          grep -q "writing the pre-arm environment back" <<<"$out" && ! [ -s "$S/board.lock" ]'
# MP2_RAMLOG=1 and a TERM while the reboot's ssh holds (the one-shot still
# the runner's): the pre-arm environment goes back, the ring save with it
: > "$F/ssh.log"
rm -f "$F/state/hang_from"
PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART='' MP2_NO_CONSOLE=1 MP2_RAMLOG=1 LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=1 RETURN_BOUND=1 \
    "$B" run "$S/imgr/zephyr.bin" "$S/live-logs" rlterm > "$S/rlterm.out" 2>&1 &
pid=$!
# the signal goes in once the fake board holds the reboot's ssh
# (state/hang_from), not a fixed time after its line (issue #25624)
until [ -s "$F/state/hang_from" ] || ! kill -0 "$pid" 2>/dev/null; do sleep 0.1; done
kill -TERM "$pid"
wait "$pid"
rc=$?
out=$(cat "$S/rlterm.out")
check "ramlog: a TERM during the reboot's ssh (armed with the ring save): rc 143, the pre-arm environment back: preboot=run yako_hook, no yako_ramlog*, no one-shot; the staged image removed, no state left" \
    eval '[ "$rc" = 143 ] && grep -q "writing the pre-arm environment back" <<<"$out" && [ "$(vals "$PART" preboot yako_ramlog yako_ramlog_addr yako_once | paste -sd"|" -)" = "run yako_hook|-|-|-" ] &&
          [ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] && [ ! -e "$LEFTF" ] && ! [ -s "$S/board.lock" ]'
# a SIGKILL runs no trap: the state file written ahead says what is left,
# the next run refuses and shows it, disarm applies the undo and clears it
: > "$F/ssh.log"
rm -f "$F/state/hang_from"
live_bg run "$S/img/mp2.bin" "$S/live-logs" killed > "$S/killed.out" 2>&1 &
pid=$!
until [ -s "$F/state/hang_from" ] || ! kill -0 "$pid" 2>/dev/null; do sleep 0.1; done
kill -KILL "$pid"
wait "$pid" 2>/dev/null
check "G11: SIGKILL after the arm: the state file names the armed one-shot and the staged image (no address in it)" \
    eval '[ -s "$LEFTF" ] && grep -q "^left=rebooting with yako_once=killed-" "$LEFTF" && grep -q "^left=/boot/yakogl/once-killed-.*\.bin on the card" "$LEFTF" && ! leaks "$(cat "$LEFTF")"'
rm -f "$F/state/mode"
# the lock's watchdog (a subshell of the killed run, with its command line)
# ends within a second of its run: wait until it has (issue #25624; this
# was a sleep of 2 s)
while pgrep -f -- "$S/live-logs killed\$" > /dev/null; do sleep 0.1; done
out=$(live run "$S/img/mp2.bin" "$S/live-logs" after 2>&1)
rc=$?
check "the next run after a SIGKILL: rc 3, refuses (a one-shot pending), shows the earlier run's record" \
    eval '[ "$rc" = 3 ] && grep -q "a one-shot is already pending" <<<"$out" && grep -q "an earlier run left this record" <<<"$out" && [ -s "$LEFTF" ]'
mkdir -p "$F/boot/yakogl" && printf 'cut\n' > "$F/boot/yakogl/once-cut-0-1.bin.part"
out=$(live disarm 2>&1)
rc=$?
check "disarm after a SIGKILL: rc 0, the record shown, yako_once and yako_file gone, the staged image and a cut-off .part removed, the state file cleared" \
    eval '[ "$rc" = 0 ] && grep -q "an earlier run left this record" <<<"$out" && [ "$(vals "$PART" yako_once yako_file | paste -sd"|" -)" = "-|-" ] &&
          [ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] && [ ! -e "$LEFTF" ]'
out=$(live disarm 2>&1)
rc=$?
check "disarm again: rc 0, nothing written (idempotent)" eval '[ "$rc" = 0 ] && grep -q "disarmed: no one-shot pending" <<<"$out" && ! grep -q "disarming:" <<<"$out"'
printf 'cut\n' > "$F/boot/yakogl/once-cut-0-1.bin.part"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" part 2>&1)
rc=$?
check "a run with a cut-off copy (once-*.bin.part) on the card: rc 3, refused before any change, names disarm" \
    eval '[ "$rc" = 3 ] && grep -q "or a cut-off copy" <<<"$out" && grep -q "disarm" <<<"$out"'
rm -f "$F/boot/yakogl/once-cut-0-1.bin.part"
touch "$F/state/ddfail"
out=$(live disarm 2>&1)
rc=$?
check "disarm when the board's variable read fails: rc 5, 'not taken as unset', not 'disarmed'" \
    eval '[ "$rc" = 5 ] && grep -q "cannot read yako_once from the board .*not taken as unset" <<<"$out" && ! grep -q "disarmed:" <<<"$out"'
rm -f "$F/state/ddfail"
# a TERM while an environment write is in flight: the write finishes (never
# cut in half), then the script ends
ENVT set "$PART" "$PART.a" yako_once=cut-1 yako_file=/yakogl/once-cut-1.bin >/dev/null && mv "$PART.a" "$PART"
touch "$F/state/slowdd"
rm -f "$F/state/write_held" "$F/state/dd_go"
: > "$F/ssh.log"
live_bg disarm > "$S/slowdd.out" 2>&1 &
pid=$!
# the TERM goes in while the fake board holds the write, and the write ends
# only after it (issue #25624: the write took 3 s and the TERM came 1 s
# after its ssh line; a test not scheduled for 2 s sent it after the write)
until [ -e "$F/state/write_held" ] || ! kill -0 "$pid" 2>/dev/null; do sleep 0.1; done
kill -TERM "$pid"
touch "$F/state/dd_go"
wait "$pid"
rc=$?
rm -f "$F/state/slowdd" "$F/state/write_held" "$F/state/dd_go"
out=$(cat "$S/slowdd.out")
check "G11: a TERM during an environment write: rc 143 after the write finished (both copies check, the one-shot gone), not cut in half" \
    eval '[ "$rc" = 143 ] && grep -q "waiting for the environment write in flight" <<<"$out" && ENVT check "$PART" >/dev/null && [ "$(vals "$PART" yako_once | head -1)" = - ]'
# a TERM while an environment read is in flight. The runner calls the read as
# a function with its stdout and stderr in files, and bash runs a trap with
# the redirections of the command it interrupts: the ending's lines went into
# those files and the run ended with rc 143 and no word (issue #11043)
touch "$F/state/holdread"
rm -f "$F/state/read_held"
live_bg disarm > "$S/holdread.out" 2>&1 &
pid=$!
wait_for "$F/state/read_held" held 90
held=$?
kill -TERM "$pid"
wait "$pid"
rc=$?
rm -f "$F/state/holdread" "$F/state/read_held"
out=$(cat "$S/holdread.out")
check "G11: a TERM during an environment read: rc 143, the ending's line on the run's own stderr (not in the read's files)" \
    eval '[ "$held" = 0 ] && [ "$rc" = 143 ] && grep -q "SIGTERM: ending through the undo" <<<"$out"'

echo die > "$F/state/mode"
: > "$F/ssh.log"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" gone 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-gone-* 2>/dev/null | head -1)
check "live run (never answers again): rc 5, verdict not_back, back_after absent" \
    eval '[ "$rc" = 5 ] && grep -qE "^board-stm32mp2.sh stm32mp257f-dk gone rc=5 verdict=not_back boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=absent$" <<<"$out"'
check "live run (never answers again): the NEEDS A PERSON line after the verdict, naming the wait, no retry, and the reset step (P10 G6: one warm reset through the farm's reset resource)" \
    eval 'v=$(grep -n "verdict=not_back" <<<"$out" | head -1 | cut -d: -f1); p=$(grep -n "NEEDS A PERSON" <<<"$out" | cut -d: -f1);
          [ -n "$v" ] && [ -n "$p" ] && [ "$p" -gt "$v" ] && grep -q "within 2 s after the reboot" <<<"$out" && grep -q "never retries: do not run it again" <<<"$out" &&
          grep -q "one warm reset of the board through the farm.s reset resource (resource:stm32mp257f-dk-reset" <<<"$out"'
check "live run (never answers again): exactly one reboot, no command after the board went silent, the staged image left on the card" \
    eval '[ "$(grep -c "systemctl reboot" "$F/ssh.log")" = 1 ] && [ "$(tail -c 2000 "$F/ssh.log" | grep -c "cut -d. -f1 /proc/uptime")" -ge 1 ] &&
          [ -n "$(ls "$F"/boot/yakogl/once-gone-*.bin 2>/dev/null)" ] && grep -q "^back=0" "$rd/meta.txt" && grep -q "^cleanup=not done: Linux not back" "$rd/meta.txt"'
check "live run (never answers again): the state file names the staged image and the reboot, and the undo ('disarm')" \
    eval 'grep -q "^left=/boot/yakogl/once-gone-.*on the card" "$LEFTF" && grep -q "^left=the board was rebooted and is not back" "$LEFTF" && grep -q "the undo, once the board answers: tools/board-stm32mp2.sh disarm" <<<"$out"'
rm -f "$F/state/dead" "$F/state/mode"
printf '1.00 1.00\n' > "$F/proc/uptime"
out=$(live disarm 2>&1)
rc=$?
check "live disarm (after the board is back by hand): rc 0, yako_once and yako_file gone, the staged image removed, the state file cleared" \
    eval '[ "$rc" = 0 ] && grep -q "disarmed: no one-shot pending" <<<"$out" && [ "$(vals "$PART" yako_once yako_file | paste -sd"|" -)" = "-|-" ] && [ -z "$(ls "$F"/boot/yakogl/once-*.bin 2>/dev/null)" ] && [ ! -e "$LEFTF" ]'

# the eMMC as the DK has it: mmcblk1, sysfs type MMC, the same labels
printf '/dev/mmcblk1p6 ext4\n' > "$F/state/findmnt"
printf '%s\n' "$EMMC_TABLE" > "$F/state/lsblk"
cp "$PART" "$F/dev/mmcblk1p5"
cp "$PART" "$S/emmc-before.bin"
: > "$F/ssh.log"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" emmc 2>&1)
rc=$?
check "live run with /boot on the eMMC (mmcblk1, type MMC, the card's labels): rc 3, REFUSED 'not SD', no dd of=, no staging, no reboot (the record holds no t_reboot)" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /boot is on /dev/mmcblk1, whose /sys/block/mmcblk1/device/type is .MMC., not SD" <<<"$out" && ! grep -q "dd of=" "$F/ssh.log" && ! grep -q "cat > /boot" "$F/ssh.log" &&
          ! grep -q "systemctl reboot" "$F/ssh.log" && ! grep -q "^t_reboot=" "$S"/live-logs/*-emmc-*/meta.txt'
out=$(live install 2>&1)
rc=$?
check "live install with /boot on the eMMC (G1): rc 3, 'not SD', no write, the eMMC's u-boot-env byte for byte" \
    eval '[ "$rc" = 3 ] && grep -q "not SD" <<<"$out" && ! grep -q "dd of=" "$F/ssh.log" && cmp -s "$S/emmc-before.bin" "$F/dev/mmcblk1p5"'
: > "$F/ssh.log"
out=$(live restore 2>&1)
rc=$?
check "live restore with /boot on the eMMC (mmcblk1, type MMC): rc 3, REFUSED 'not SD' and restore's own refusal, no undo line (no host\$ and no dd of=/dev/mmcblk1p5), no dd sent, the eMMC byte for byte" \
    eval '[ "$rc" = 3 ] && grep -q "REFUSED: /boot is on /dev/mmcblk1, whose /sys/block/mmcblk1/device/type is .MMC., not SD" <<<"$out" &&
          grep -q "restore: REFUSED: the u-boot-env partition did not resolve to the SD card /boot is on; no undo line is printed. The eMMC is never a restore target" <<<"$out" &&
          ! grep -q "host\\$\|dd of=" <<<"$out" && ! grep -q "dd " "$F/ssh.log" && cmp -s "$S/emmc-before.bin" "$F/dev/mmcblk1p5"'
rm -f "$F/dev/mmcblk1p5"
printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
grep -v u-boot-env <<<"$CARD_TABLE" > "$F/state/lsblk"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" nolabel 2>&1)
rc=$?
check "live run when the card has no u-boot-env label: rc 3, no write" eval '[ "$rc" = 3 ] && grep -q "no partition labelled u-boot-env" <<<"$out" && ! grep -q "dd of=" "$F/ssh.log"'
printf '%s\n' "$CARD_TABLE" > "$F/state/lsblk"

person_bootcmd "run yako_hook; run bootcmd_stm32mp"   # the fallback, as a person would put it
out=$(live uninstall 2>&1)
rc=$?
check "live uninstall while bootcmd begins with the hook (G4): rc 7, NEEDS A PERSON with the line to type, the UNDO printed first, bootcmd and the hook kept, /boot/yakogl kept" \
    eval '[ "$rc" = 7 ] && grep -q "NEEDS A PERSON: bootcmd still begins with" <<<"$out" && grep -qF "setenv bootcmd '"'"'run bootcmd_stm32mp'"'"'; saveenv" <<<"$out" &&
          grep -q "UNDO, should the uninstall go wrong" <<<"$out" && [ "$(vals "$PART" bootcmd)" = "run yako_hook; run bootcmd_stm32mp" ] && [ "$(vals "$PART" yako_hook | cut -c1-21)" = "echo yakogl-mp2: hook" ] && [ -d "$F/boot/yakogl/backup" ]'
person_bootcmd "run bootcmd_stm32mp"
cp "$PART" "$S/pre-uninstall.bin"
printf 'changed Image.gz\n' > "$F/boot/Image.gz"
out=$(live uninstall 2>&1)
rc=$?
check "live uninstall when a stock boot file changed since install: rc 5, named, /boot/yakogl and its record kept for a person" \
    eval '[ "$rc" = 5 ] && grep -q "the stock boot files differ from install.s record" <<<"$out" && [ -s "$F/boot/yakogl/backup/boot-sha256.txt" ]'
printf 'stock Image.gz\n' > "$F/boot/Image.gz"
out=$(live uninstall 2>&1)
rc=$?
check "live uninstall after the person put bootcmd back: rc 0, 'unhooked', the stock files checked, /boot/yakogl removed, the image before the uninstall kept" \
    eval '[ "$rc" = 0 ] && grep -q "unhooked: no preboot of ours, no yako_\* variable, bootcmd .run bootcmd_stm32mp. (not written)" <<<"$out" && grep -q "stock boot files: unchanged since install" <<<"$out" &&
          [ ! -e "$F/boot/yakogl" ] && [ -n "$(ls "$S"/backup/*-u-boot-env.before-uninstall.bin 2>/dev/null)" ]'
check "live uninstall (preboot): preboot=run yako_hook was there before and is deleted; the environment's variables are the input's (no preboot, no yako_*, bootcmd as it was), both copies check" \
    eval '[ "$(vals "$S/pre-uninstall.bin" preboot)" = "run yako_hook" ] && [ "$(vals "$PART" preboot)" = - ] &&
          [ -z "$(ENVT diff "$S/env.bin" "$PART")" ] && ENVT check "$PART" >/dev/null'
manifest > "$S/boot-after.txt"
same "live uninstall: the stock boot files are byte for byte what they were before install (boot.scr.uimg, the extlinux files, Image.gz, the dtb)" "$S/boot-before.txt" "$S/boot-after.txt"
check "live: the whole command log never names the eMMC (mmcblk1), by-partlabel, fw_printenv, fw_setenv, a module, tailscale, sshd or a partition tool" \
    eval '[ -s "$F/ssh.all.log" ] && grep -q "dd if=/dev/mmcblk0p7" "$F/ssh.all.log" && ! grep -qE "mmcblk1|by-partlabel|fw_printenv|fw_setenv|modprobe|insmod|rmmod|tailscale|sshd|sfdisk|fdisk|parted|mkfs" "$F/ssh.all.log"'
check "live: every dd that writes names the u-boot-env partition and the copies' sectors alone (seek=992), every rm is under /boot/yakogl" \
    eval '[ "$(grep -c "dd of=" "$F/ssh.all.log")" -ge 4 ] && ! grep "dd of=" "$F/ssh.all.log" | grep -vq "dd of=/dev/mmcblk0p7 bs=512 seek=992 conv=fsync status=none" &&
          ! grep -E "(^| )rm " "$F/ssh.all.log" | grep -vqE "rm -(f|rf) /boot/yakogl"'
check "live: nothing of the fake board or its host leaked into the host's record directory names or the outputs" \
    eval '! grep -rq "mp2board" "$S/live-logs" && ! ls "$S/live-logs" | grep -q "mp2board"'

# the stock card's environment (dk-linux-baseline): copy 1 valid with flags
# 0x02, copy 2 at 0x7c000 all zero. install and the one-shot work on it; the
# edits land in copy 1, U-Boot's saveenv (the hook's) then writes copy 2
cp "$S/env-blank2.bin" "$PART"
out=$(live install 2>&1)
rc=$?
check "live install on the stock card (copy 2 blank, no preboot): rc 0, preboot and the hook's variables in copy 1 (flags 0x02), copy 2 still all zero" \
    eval '[ "$rc" = 0 ] && [ "$(valsb "$PART" yako_addr bootcmd preboot | paste -sd"|" -)" = "0xa0000000|run bootcmd_stm32mp|run yako_hook" ] && [ "$(flags "$PART" $((0x7e000)))" = 2 ] &&
          cmp -s <(head -c $((0x7e000)) "$S/env-blank2.bin") <(head -c $((0x7e000)) "$PART") && ! grep -q "does not check" <<<"$out"'
: > "$F/ssh.log"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" blank 2>&1)
rc=$?
check "live run on the stock card: rc 0, done; U-Boot's saveenv wrote copy 2 (flags 0x03), both copies valid now and copy 2 active, the one-shot gone" \
    eval '[ "$rc" = 0 ] && grep -q " verdict=done " <<<"$out" && [ "$(flags "$PART" $((0x7c000)))" = 3 ] && ENVT check "$PART" | grep -q "^active: copy 2" &&
          [ "$(vals "$PART" yako_once bootcmd preboot | paste -sd"|" -)" = "-|run bootcmd_stm32mp|run yako_hook" ]'
out=$(live run "$S/img/mp2.bin" "$S/live-logs" blank2 2>&1)
rc=$?
check "the next run after U-Boot's first saveenv: rc 0; its arm wrote copy 1 with flags 0x04 (the inactive one), U-Boot's saveenv copy 2 with 0x05" \
    eval '[ "$rc" = 0 ] && grep -q " verdict=done " <<<"$out" && [ "$(flags "$PART" $((0x7e000)))" = 4 ] && [ "$(flags "$PART" $((0x7c000)))" = 5 ] && [ "$(vals "$PART" yako_once)" = - ]'
# an SD card numbered mmcblk1 (sysfs type SD): accepted, the type decides
# (its commands go to their own log: the log above never names mmcblk1)
cp "$F/ssh.all.log" "$S/ssh.all.keep"
echo SD > "$F/sys/block/mmcblk1/device/type"
printf '/dev/mmcblk1p8 ext4\n' > "$F/state/findmnt"
sed s/mmcblk0/mmcblk1/ <<<"$CARD_TABLE" > "$F/state/lsblk"
cp "$PART" "$F/dev/mmcblk1p7"
mkdir -p "$F/sys/block/mmcblk1/mmcblk1p7" "$F/sys/block/mmcblk1/mmcblk1p8"
touch "$F/sys/block/mmcblk1/mmcblk1p7/partition" "$F/sys/block/mmcblk1/mmcblk1p8/partition" "$F/dev/mmcblk1p8"
out=$(live status 2>&1)
rc=$?
check "live status with the SD card numbered mmcblk1 (type SD): rc 0, its u-boot-env and bootfs read, 'install: ok'" \
    eval '[ "$rc" = 0 ] && grep -q "^install: ok" <<<"$out" && grep -q "^env partition: /dev/mmcblk1p7 .*bootfs: /dev/mmcblk1p8 (U-Boot part 8, card /dev/mmcblk1)" <<<"$out"'
echo MMC > "$F/sys/block/mmcblk1/device/type"
printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
printf '%s\n' "$CARD_TABLE" > "$F/state/lsblk"
rm -rf "$F/dev/mmcblk1p7" "$F/dev/mmcblk1p8" "$F/sys/block/mmcblk1/mmcblk1p7" "$F/sys/block/mmcblk1/mmcblk1p8"
cp "$S/ssh.all.keep" "$F/ssh.all.log"

# the card renumbered between boots (2026-11-21, gc_fence: mmcblk2 before
# the reboot, mmcblk0 after it): the runner resolves the card again once the
# board answers and asks the board about every target before it reads or
# writes it. card_at2: the SD card as mmcblk2 before the reboot; card_home:
# back to mmcblk0 with the one-shot gone, for the cases after these.
card_at2() {
    mkdir -p "$F/sys/block/mmcblk2/device" "$F/sys/block/mmcblk2/mmcblk2p7" "$F/sys/block/mmcblk2/mmcblk2p8"
    echo SD > "$F/sys/block/mmcblk2/device/type"
    touch "$F/sys/block/mmcblk2/mmcblk2p7/partition" "$F/sys/block/mmcblk2/mmcblk2p8/partition"
    mv "$PART" "$F/dev/mmcblk2p7" && mv "$F/dev/mmcblk0p8" "$F/dev/mmcblk2p8"
    printf '/dev/mmcblk2p8 ext4\n' > "$F/state/findmnt"
    sed s/mmcblk0/mmcblk2/g <<<"$CARD_TABLE" > "$F/state/lsblk"
    rm -f "$F/state/notblock" "$F/state/env.at-reboot"
    : > "$F/ssh.log"
}
card_home() {
    rm -f "$F/state/mode" "$F/state/notblock" "$F/dev/mmcblk0p7.emmc"
    echo SD > "$F/sys/block/mmcblk0/device/type"
    [ ! -e "$F/dev/mmcblk2p7" ] || mv "$F/dev/mmcblk2p7" "$PART"
    [ ! -e "$F/dev/mmcblk2p8" ] || mv "$F/dev/mmcblk2p8" "$F/dev/mmcblk0p8"
    ENVTB unset "$PART" "$PART.u" yako_once yako_file >/dev/null && mv "$PART.u" "$PART"
    rm -rf "$F/sys/block/mmcblk2" "$F"/boot/yakogl/once-* "$LEFTF"
    printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
    printf '%s\n' "$CARD_TABLE" > "$F/state/lsblk"
}
after_reboot() { awk -v r="$(grep -n "systemctl reboot" "$F/ssh.log" | head -1 | cut -d: -f1)" 'NR > r' "$F/ssh.log"; }
card_at2
# restore on the renumbered card: the device resolved now (mmcblk2p7), never
# a name of another boot (mmcblk0p7 was the eMMC's vendorfs in the session
# emmc-env-audit read)
out=$(live restore "$S/env.bin" 2>&1)
rc=$?
check "live restore on the card numbered mmcblk2: rc 0, the undo names /dev/mmcblk2p7 alone, never /dev/mmcblk0p7; no dd sent" \
    eval '[ "$rc" = 0 ] && grep -q "is /dev/mmcblk2p7 now (PARTLABEL u-boot-env on /dev/mmcblk2" <<<"$out" && grep -qF "'"'"'dd of=/dev/mmcblk2p7 bs=512 seek=992 conv=fsync'"'"'" <<<"$out" &&
          ! grep -q "mmcblk0p7" <<<"$out" && ! grep -q "dd " "$F/ssh.log"'
: > "$F/ssh.log"
echo flip > "$F/state/mode"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" flip 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-flip-* 2>/dev/null | head -1)
check "card renumbered (mmcblk2 before the reboot, mmcblk0 after): rc 6, the arm written to /dev/mmcblk2p7 before the reboot, the disarm after it to /dev/mmcblk0p7 alone (the card resolved again), nothing named mmcblk2 after the reboot, no file made at the stale node" \
    eval '[ "$rc" = 6 ] && grep -q " rc=6 verdict=done " <<<"$out" && grep -q "dd of=/dev/mmcblk2p7 bs=512 seek=992" "$F/ssh.log" && a=$(after_reboot) &&
          grep -q "dd of=/dev/mmcblk0p7 bs=512 seek=992 conv=fsync status=none" <<<"$a" && ! grep -q "mmcblk2" <<<"$a" && [ ! -e "$F/dev/mmcblk2p7" ] &&
          grep -q "test -b /dev/mmcblk0p7 " <<<"$a" && [ "$(vals "$PART" yako_once yako_file | paste -sd"|" -)" = "-|-" ] && grep -qx "disarmed=after the cycle" "$rd/meta.txt"'
check "card renumbered: the record has card_before=/dev/mmcblk2 and card_after=/dev/mmcblk0 (device names only), the staged image removed" \
    eval 'grep -qx "card_before=/dev/mmcblk2" "$rd/meta.txt" && grep -qx "card_after=/dev/mmcblk0" "$rd/meta.txt" && [ -z "$(ls "$F"/boot/yakogl/once-* 2>/dev/null)" ] && ! grep -q "^card_refused=" "$rd/meta.txt"'
card_home
card_at2
echo stale > "$F/state/mode"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" stale 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-stale-* 2>/dev/null | head -1)
check "a stale node after the reboot (/dev/mmcblk2p7 a regular file, not a block device): rc 7, REFUSED naming it, NEEDS A PERSON, no dd of= and no rm after the reboot, the partition as the reboot left it (yako_once still set)" \
    eval '[ "$rc" = 7 ] && grep -q "REFUSED: after the reboot: /dev/mmcblk2p7 is not a block device" <<<"$out" && grep -q "NEEDS A PERSON: the card did not pass the checks" <<<"$out" &&
          grep -q " rc=7 verdict=done " <<<"$out" && a=$(after_reboot) && ! grep -q "dd of=" <<<"$a" && ! grep -qE "(^| )rm " <<<"$a" &&
          cmp -s "$F/state/env.at-reboot" "$F/dev/mmcblk2p7" && [ "$(vals "$F/dev/mmcblk2p7" yako_once | head -1 | cut -c1-6)" = stale- ]'
check "a stale node: the record has card_refused= and card_after=/dev/mmcblk2, the state file names the refusal and the staged image for a person" \
    eval 'grep -q "^card_refused=after the reboot: /dev/mmcblk2p7 is not a block device" "$rd/meta.txt" && grep -qx "card_after=/dev/mmcblk2" "$rd/meta.txt" &&
          grep -q "^left=the card was refused after the reboot" "$LEFTF" && grep -q "^left=/boot/yakogl/once-stale-.*on the card" "$LEFTF" && ! leaks_live "$out"'
card_home
card_at2
cp "$S/env.bin" "$F/dev/mmcblk0p7"
cp "$S/env.bin" "$S/emmc0-before.bin"
echo emmc > "$F/state/mode"
out=$(live run "$S/img/mp2.bin" "$S/live-logs" emmct 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-emmct-* 2>/dev/null | head -1)
check "the disk resolved after the reboot has type MMC (the eMMC as mmcblk0): rc 7, REFUSED 'not SD', NEEDS A PERSON, no dd of= and no rm after the reboot, the eMMC's /dev/mmcblk0p7 and the card's partition byte for byte" \
    eval '[ "$rc" = 7 ] && grep -q "REFUSED: after the reboot: /boot is on /dev/mmcblk0, whose /sys/block/mmcblk0/device/type is .MMC., not SD" <<<"$out" && grep -q "NEEDS A PERSON: the card did not pass" <<<"$out" &&
          a=$(after_reboot) && ! grep -q "dd of=" <<<"$a" && ! grep -qE "(^| )rm " <<<"$a" && cmp -s "$S/emmc0-before.bin" "$F/dev/mmcblk0p7" && cmp -s "$F/state/env.at-reboot" "$F/dev/mmcblk2p7" &&
          grep -qx "card_before=/dev/mmcblk2" "$rd/meta.txt" && grep -qx "card_after=/dev/mmcblk0" "$rd/meta.txt"'
mv "$F/dev/mmcblk0p7" "$F/dev/mmcblk0p7.emmc"
card_home

# a card whose environment has a preboot of its own: install refuses with
# rc 7 before any change (no write, no pristine image, nothing to undo)
ENVTB set "$S/env-blank2.bin" "$PART" "preboot=usb start" >/dev/null
cp "$PART" "$S/preboot-before.bin"
: > "$F/ssh.log"
nb=$(ls "$S"/backup/*-u-boot-env.bin | wc -l)
out=$(live install 2>&1)
rc=$?
check "live install over a stock preboot: rc 7, NEEDS A PERSON naming it, the partition byte for byte, no dd of=, no new pristine image, no UNDO" \
    eval '[ "$rc" = 7 ] && grep -q "NEEDS A PERSON: the environment already has a preboot (.usb start.)" <<<"$out" && cmp -s "$S/preboot-before.bin" "$PART" &&
          ! grep -q "dd of=" "$F/ssh.log" && [ "$(ls "$S"/backup/*-u-boot-env.bin | wc -l)" = "$nb" ] && ! grep -q "UNDO" <<<"$out" && ! leaks_live "$out"'

echo "== 10. the board's sessions (common_prechecks)"
# A session is ours when it comes from one of this host's addresses or from
# the address the board sees for our ssh (a task machine reaches the board
# through a forwarding address, which is none of its own;
# tools/board-session-lib.sh). The function as board-stm32mp2.sh has it, against a
# board that answers who with $1 and the seen command with $2; this host's
# addresses are 127.0.0.1 and 192.0.2.10 (a stub ip). A board read after the
# two means the sessions passed: "ok". Every address here is a documentation one.
eval "$(sed -n '/^common_prechecks() {/,/^}/p' "$B")"
# shellcheck source=tools/board-session-lib.sh
. "$REPO/tools/board-session-lib.sh"
fk_prechecks() { # fk_prechecks WHO SEEN: common_prechecks' output, then "rc=N"
    (
        fk_who=$1 fk_seen=$2 SU= BOARD_HOST=fake-board
        bget() {
            case $2 in
            who) printf -v "$1" '%s' "$fk_who" ;;
            "$(board_session_seen_cmd)") printf -v "$1" '%s' "$fk_seen" ;;
            true | 'uname -n') printf -v "$1" '%s' "${3:-}" ;;
            *) echo "ok"; exit 0 ;;
            esac
        }
        ip() { printf '1: lo    inet 127.0.0.1/8 scope host lo\n2: eth0    inet 192.0.2.10/24 scope global eth0\n'; }
        meta() { :; }
        die() { echo "die: $1"; exit 3; }
        common_prechecks
        echo "ok"
    ) 2>&1
    echo "rc=$?"
}
fk_fwd="root     pts/0        2026-11-19 10:00 (198.51.100.7)"
fk_third="root     pts/1        2026-11-19 10:01 (203.0.113.9)"
fk_own="root     pts/2        2026-11-19 10:02 (192.0.2.10)"
out=$(fk_prechecks "$fk_fwd" 198.51.100.7)
check "sessions: our own ssh through a forwarding address (who's address = the address the board sees for us) is ours: rc 0" \
    eval 'grep -qx "ok" <<<"$out" && grep -qx "rc=0" <<<"$out"'
out=$(fk_prechecks "$fk_fwd
$fk_third" 198.51.100.7)
check "sessions: a session from a third address is still refused: rc 3, the same message" \
    eval 'grep -qxF "die: the board has sessions from other machines; ask before taking it:" <<<"$out" && grep -qx "rc=3" <<<"$out"'
out=$(fk_prechecks "$fk_fwd
$fk_own" '')
check "sessions: an empty seen address keeps the old rule: this host's address is ours, the forwarding one is refused" \
    eval 'grep -qxF "die: the board has sessions from other machines; ask before taking it:" <<<"$out" && grep -qx "rc=3" <<<"$out"'
out=$(fk_prechecks "$fk_own" '')
check "sessions: an empty seen address and only this host's address: rc 0" \
    eval 'grep -qx "ok" <<<"$out" && grep -qx "rc=0" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_SUDO="sudo -n " dry run "$S/img/mp2.bin" "$S/logs" trial 2>&1)
rc=$?
check "sessions: the dry run reads the address the board sees for our ssh right after who, without MP2_SUDO's sudo: rc 0" \
    eval '[ "$rc" = 0 ] && grep -q "^DRY board\$ sudo -n true" <<<"$out" && grep -A1 -x "DRY board\\$ who" <<<"$out" | grep -qxF "DRY board\$ $(board_session_seen_cmd)"'

echo "== 13. MP2_SDLOG=1 (the console ring on raw sectors of the card)"
SDD=$HERE/probes/stm32mp257f_dk/sdlog
SDW=$SDD/testdata
mkdir -p "$S/sd"
printf 'MP2:B console up (USART2, polled)\nmp2_identify: PASS: a stale ring of an earlier run\nmp2: mp2_identify done: PSCI SYSTEM_RESET at 4000 ms\n' > "$S/sd-stale.txt"
python3 -I "$SDD/gen_testdata.py" "$S/sd" 0x10000 "$S/rl-console.txt" "$S/sd-stale.txt"
check "sdlog: the generator makes the card (the DK's 124735488 sectors), its GPT head and the rings ok, noend, stale and truncated of 0x10000 bytes" \
    eval '[ "$(stat -c %s "$S/sd/card.img")" = $((124735488 * 512)) ] && [ "$(stat -c %s "$S/sd/gpt.bin")" = $((34 * 512)) ] &&
          [ "$(stat -c %s "$S"/sd/ring-ok.bin "$S"/sd/ring-noend.bin "$S"/sd/ring-stale.bin "$S"/sd/ring-truncated.bin | sort -u)" = 65536 ]'
gptr() { python3 -I "$SDD/gpt_range.py" "$@"; }
out=$(gptr "$S/sd/gpt.bin" 124735488 10485760 128); rc=$?
check "sdlog gpt_range: the default range 10485760+128 on the DK's card is free (after userfs's end 10065886, before the backup GPT at 124735455): rc 0" \
    eval '[ "$rc" = 0 ] && grep -qx "ok: sectors 10485760..10485887 are free: in no partition (the last one ends at 10065886), inside the usable sectors 34..124735454, before the backup GPT at 124735455" <<<"$out"'
check "sdlog gpt_range: a range in userfs, over the backup GPT, over the primary GPT, on a card of another size, and on a GPT whose header CRC does not check: each refused, rc 3" \
    eval 'o=$(gptr "$S/sd/gpt.bin" 124735488 10065800 128); [ $? = 3 ] && grep -q "overlaps partition 11 .userfs." <<<"$o" &&
          o=$(gptr "$S/sd/gpt.bin" 124735488 124735400 128); [ $? = 3 ] && grep -q "overlaps the backup GPT (sectors 124735455..124735487)" <<<"$o" &&
          o=$(gptr "$S/sd/gpt.bin" 124735488 20 1); [ $? = 3 ] && grep -q "overlaps the primary GPT" <<<"$o" &&
          o=$(gptr "$S/sd/gpt.bin" 249737216 10485760 128); [ $? = 3 ] && grep -q "not this card.s table" <<<"$o" &&
          cp "$S/sd/gpt.bin" "$S/sd/gpt-bad.bin" && printf X | dd of="$S/sd/gpt-bad.bin" bs=1 seek=$((512 + 40)) conv=notrunc status=none &&
          o=$(gptr "$S/sd/gpt-bad.bin" 124735488 10485760 128); [ $? = 3 ] && grep -q "CRC32 does not check" <<<"$o"'
# images: the channel on at the default sector, at a sector inside userfs,
# with the range over the backup GPT, and off
for v in imgs imgso imgsb imgsn; do mkdir -p "$S/$v"; cp "$S/img/mp2.bin" "$S/$v/zephyr.bin"; done
sdcfg() { printf 'CONFIG_YAKOGL_RAMLOG=y\nCONFIG_YAKOGL_RAMLOG_ADDR=0xb0100000\nCONFIG_YAKOGL_RAMLOG_SIZE=0x10000\nCONFIG_YAKOGL_STM32MP2_SDLOG=y\nCONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR=%s\n' "$1"; }
sdcfg 10485760 > "$S/imgs/.config"
sdcfg 10000000 > "$S/imgso/.config"
sdcfg 124735400 > "$S/imgsb/.config"
printf 'CONFIG_YAKOGL_RAMLOG=y\nCONFIG_YAKOGL_RAMLOG_SIZE=0x10000\n# CONFIG_YAKOGL_STM32MP2_SDLOG is not set\n' > "$S/imgsn/.config"
touch -d '2001-09-09 01:46:40' "$S/imgs/.config" "$S/imgso/.config" "$S/imgsb/.config" "$S/imgsn/.config"
rm -f "$S/touched"
out=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_SDLOG=1 dry run "$S/imgs/zephyr.bin" "$S/logs" sd 2>&1)
rc=$?
check "sdlog dry run (blind): rc 0, no stub ran, no host; in order: the card's facts and GPT read and checked, the UNDO's sdlog line, the one blanking write of sector 10485760 against the resolved /dev/mmcblk0 and its read-back, then staging and the reboot" \
    eval '[ "$rc" = 0 ] && untouched && ! leaks "$out" &&
          in_order "$out" "DRY board\$ test -b /dev/mmcblk0 && echo blk=1" "DRY board\$ dd if=/dev/mmcblk0 bs=512 count=34 status=none" \
            "gpt_range.py <gpt.bin> 124735488 10485760 128" "(MP2_SDLOG=1) sector 10485760 of /dev/mmcblk0" \
            "DRY board\$ dd if=/dev/mmcblk0 bs=512 count=34 status=none" \
            "first sector blanked (before the arm)" \
            "dd if=/dev/mmcblk0 bs=512 skip=10485760 count=1 status=none   # > host: must be 512 zero bytes" "cat > /boot/yakogl/once-sd-" "systemctl reboot"'
check "sdlog dry run: after the reboot, in order: the GPT again, the range read (dd skip=10485760 count=128), the decode into console.txt, the GPT again and the blank after the read; two whole-disk writes in all, both that one sector" \
    eval 'in_order "$(sed -n "/yako_once must be unset/,\$p" <<<"$out")" "yako_once must be unset" "gpt_range.py <gpt.bin> 124735488 10485760 128" \
            "DRY board\$ dd if=/dev/mmcblk0 bs=512 skip=10485760 count=128 status=none" "ramlog_decode.py <rundir>/sdlog.bin > <rundir>/ramlog.txt   # console.txt, console_source=sdlog" \
            "gpt_range.py <gpt.bin> 124735488 10485760 128" "first sector blanked (after the read)" &&
          [ "$(grep -c "dd of=/dev/mmcblk0 " <<<"$out")" = 2 ] && [ "$(grep "first sector blanked (before the arm)\|first sector blanked (after the read)" <<<"$out" | grep -c "^DRY host. head -c 512 /dev/zero | ssh BOARD .dd of=/dev/mmcblk0 bs=512 seek=10485760 count=1 conv=fsync status=none.   # the one write")" = 2 ]'
check "sdlog refusals without a board: MP2_SDLOG=yes, MP2_SDLOG=1 with MP2_RAMLOG=1 and probe are rc 2; an image without CONFIG_YAKOGL_STM32MP2_SDLOG=y is REFUSED (rc 3) before any board command" \
    eval '{ BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_SDLOG=yes dry run "$S/imgs/zephyr.bin" "$S/logs" >/dev/null 2>&1; [ $? = 2 ]; } &&
          { BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_SDLOG=1 MP2_RAMLOG=1 dry run "$S/imgs/zephyr.bin" "$S/logs" >/dev/null 2>&1; [ $? = 2 ]; } &&
          { BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_SDLOG=1 dry probe "$S/logs" >/dev/null 2>&1; [ $? = 2 ]; } &&
          o=$(BOARD_HOST=$FAKE_HOST MP2_NO_CONSOLE=1 MP2_SDLOG=1 dry run "$S/imgsn/zephyr.bin" "$S/logs" 2>&1); [ $? = 3 ] &&
          grep -q "REFUSED: MP2_SDLOG=1, but .* was not built with CONFIG_YAKOGL_RAMLOG=y and CONFIG_YAKOGL_STM32MP2_SDLOG=y" <<<"$o" && ! grep -q "^DRY board" <<<"$o" && untouched'

# the fake board for the channel: the card as a whole-disk node, its size in
# sysfs, the hook installed on a fresh environment, the board as at the start
mv "$S/sd/card.img" "$F/dev/mmcblk0"
echo 124735488 > "$F/sys/block/mmcblk0/size"
echo SD > "$F/sys/block/mmcblk0/device/type"
rm -f "$F/state/mode" "$F/state/dead" "$F/state/notblock" "$F/state/sdlog.src"
printf '/dev/mmcblk0p8 ext4\n' > "$F/state/findmnt"
printf '%s\n' "$CARD_TABLE" > "$F/state/lsblk"
printf '100.00 300.00\n' > "$F/proc/uptime"
cp "$S/env.bin" "$PART"
out=$(live install 2>&1)
rc_inst=$?
echo 10485760 > "$F/state/sdlog.sector"
live_sd() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART='' MP2_NO_CONSOLE=1 MP2_SDLOG=1 LOCK=$S/board.lock LOCK_WAIT=0 MP2_BACKUP_DIR=$S/backup RUN_BOUND=1 RETURN_BOUND=1 "$B" "$@"; }
# sd_want CASE: the verdict (or refusal) line of $out is sdlog/testdata/CASE.want
# ("# " lines are its SPDX header; back_after's seconds are <s>)
sd_want() {
    local want got
    want=$(grep -v '^# ' "$SDW/$1.want")
    got=$(grep -E "^board-stm32mp2.sh stm32mp257f-dk( [A-Za-z0-9_-]+ rc=|: REFUSED: )" <<<"$out" | tail -1 | sed -E 's/back_after=[0-9]+s/back_after=<s>s/')
    [ -n "$want" ] && [ "$got" = "$want" ]
}
sector() { dd if="$F/dev/mmcblk0" bs=512 skip="$1" count="${2:-1}" status=none; }
cp "$S/sd/ring-ok.bin" "$F/state/sdlog.src"
dd if="$S/sd/ring-stale.bin" of="$F/dev/mmcblk0" bs=512 seek=10485760 conv=notrunc status=none
tail_before=$(sector 124735455 33 | sha256sum)
: > "$F/ssh.log"
out=$(live_sd run "$S/imgs/zephyr.bin" "$S/live-logs" sdok 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-sdok-* 2>/dev/null | head -1)
check "live sdlog run (blind, the image wrote its ring): rc 0, the verdict line of sdlog/testdata/ok.want (a row, console=sdlog), the install before it rc 0" \
    eval '[ "$rc_inst" = 0 ] && [ "$rc" = 0 ] && sd_want ok'
check "live sdlog run: the record: console.txt and ramlog.txt are the ring's text, console_source=sdlog, sdlog=ok, row_eligible=yes, sdlog_sha256 of the range, the range and the card's size, no sdlog.bin kept, no host" \
    eval '[ -n "$rd" ] && cmp -s "$rd/console.txt" "$S/rl-console.txt" && cmp -s "$rd/ramlog.txt" "$S/rl-console.txt" && grep -qx "console_source=sdlog" "$rd/meta.txt" &&
          grep -qx "sdlog=ok" "$rd/meta.txt" && grep -qx "row_eligible=yes" "$rd/meta.txt" && ! grep -q "^sdlog_lost=" "$rd/meta.txt" &&
          grep -qx "sdlog_sha256=$(sha256sum < "$S/sd/ring-ok.bin" | cut -d" " -f1)" "$rd/meta.txt" && grep -qx "sdlog_sector=10485760" "$rd/meta.txt" && grep -qx "sdlog_bytes=65536" "$rd/meta.txt" &&
          grep -qx "card_sectors=124735488" "$rd/meta.txt" && grep -qx "sdlog_blank_before=ok" "$rd/meta.txt" && grep -qx "sdlog_blank_after=ok" "$rd/meta.txt" &&
          [ ! -e "$rd/sdlog.bin" ] && ! leaks_live "$out" && [ "$("$B" tally "$rd" 2>&1 | sed -E "s/back_after=[0-9]+s/back_after=<s>s/")" = "$(grep -v "^# " "$SDW/ok.want")" ]'
check "live sdlog run: in order the GPT read, the blank before the arm, staging, the reboot, the GPT again, the range read, the blank after it; the only whole-disk writes are those two blanks of sector 10485760" \
    eval 'in_order "$(cat "$F/ssh.log")" "dd if=/dev/mmcblk0 bs=512 count=34" "dd of=/dev/mmcblk0 bs=512 seek=10485760 count=1 conv=fsync status=none" "cat > /boot/yakogl/once-sdok-" \
            "systemctl reboot" "dd if=/dev/mmcblk0 bs=512 count=34" "dd if=/dev/mmcblk0 bs=512 skip=10485760 count=128 status=none" "dd of=/dev/mmcblk0 bs=512 seek=10485760 count=1 conv=fsync status=none" &&
          [ "$(grep -c "dd of=/dev/mmcblk0 " "$F/ssh.log")" = 2 ] && [ "$(grep -c "dd of=/dev/mmcblk0 bs=512 seek=10485760 count=1 conv=fsync status=none" "$F/ssh.log")" = 2 ]'
check "live sdlog run: the card after it: the range's first sector blank again, the rest of the ring as the image wrote it, the primary GPT and the backup GPT byte for byte" \
    eval 'cmp -s <(sector 10485760) <(head -c 512 /dev/zero) && cmp -s <(sector 10485761 127) <(tail -c +513 "$S/sd/ring-ok.bin") &&
          cmp -s <(sector 0 34) "$S/sd/gpt.bin" && [ "$(sector 124735455 33 | sha256sum)" = "$tail_before" ]'
# the image's text without its end line: judged, never a row
cp "$S/sd/ring-noend.bin" "$F/state/sdlog.src"
out=$(live_sd run "$S/imgs/zephyr.bin" "$S/live-logs" sdnoend 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-sdnoend-* 2>/dev/null | head -1)
check "live sdlog run, a ring without the image's end line: rc 4, the line of sdlog/testdata/noend.want (no_end_line, blind, console=sdlog), sdlog=ok, row_eligible=no" \
    eval '[ "$rc" = 4 ] && sd_want noend && grep -qx "sdlog=ok" "$rd/meta.txt" && grep -qx "row_eligible=no" "$rd/meta.txt"'
# an earlier run's ring on the card and no new one: the blank before the arm
# makes it unreadable, so it is missing, never this run's
rm -f "$F/state/sdlog.src"
dd if="$S/sd/ring-stale.bin" of="$F/dev/mmcblk0" bs=512 seek=10485760 conv=notrunc status=none
out=$(live_sd run "$S/imgs/zephyr.bin" "$S/live-logs" sdstale 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-sdstale-* 2>/dev/null | head -1)
check "live sdlog run, a stale ring on the card and none written: rc 0, the line of sdlog/testdata/stale-blank.want (returned, blind, unknown, none, sdlog=missing); the stale text nowhere in the record" \
    eval '[ "$rc" = 0 ] && sd_want stale-blank && grep -qx "sdlog=missing" "$rd/meta.txt" && grep -qx "row_eligible=no" "$rd/meta.txt" &&
          ! grep -q "^console_source=" "$rd/meta.txt" && [ ! -s "$rd/console.txt" ] && [ ! -e "$rd/ramlog.txt" ] && ! grep -rq "stale ring" "$rd"'
cp "$S/sd/ring-truncated.bin" "$F/state/sdlog.src"
out=$(live_sd run "$S/imgs/zephyr.bin" "$S/live-logs" sdtrunc 2>&1)
rc=$?
rd=$(ls -d "$S"/live-logs/*-sdtrunc-* 2>/dev/null | head -1)
check "live sdlog run, a ring whose header claims more than the range: rc 0, the line of sdlog/testdata/truncated.want (sdlog=truncated), row_eligible=no, the first sector blanked again" \
    eval '[ "$rc" = 0 ] && sd_want truncated && grep -qx "sdlog=truncated" "$rd/meta.txt" && grep -qx "row_eligible=no" "$rd/meta.txt" && cmp -s <(sector 10485760) <(head -c 512 /dev/zero)'
# a range that is not free space: refused before any write
rm -f "$F/state/sdlog.src"
dd if="$S/sd/ring-stale.bin" of="$F/dev/mmcblk0" bs=512 seek=10000000 conv=notrunc status=none
: > "$F/ssh.log"
out=$(live_sd run "$S/imgso/zephyr.bin" "$S/live-logs" sdover 2>&1)
rc=$?
check "live sdlog run with the range in userfs: rc 3, the refusal of sdlog/testdata/overlap.want, before any write (no dd of=, no staging, no reboot), the sector as it was" \
    eval '[ "$rc" = 3 ] && sd_want overlap && ! grep -q "dd of=" "$F/ssh.log" && ! grep -q "cat > /boot" "$F/ssh.log" && ! grep -q "systemctl reboot" "$F/ssh.log" &&
          cmp -s <(sector 10000000) <(head -c 512 "$S/sd/ring-stale.bin")'
: > "$F/ssh.log"
out=$(live_sd run "$S/imgsb/zephyr.bin" "$S/live-logs" sdback 2>&1)
rc=$?
check "live sdlog run with the range over the backup GPT: rc 3, the refusal of sdlog/testdata/backup.want, before any write, the backup GPT byte for byte" \
    eval '[ "$rc" = 3 ] && sd_want backup && ! grep -q "dd of=" "$F/ssh.log" && ! grep -q "systemctl reboot" "$F/ssh.log" && [ "$(sector 124735455 33 | sha256sum)" = "$tail_before" ]'

echo "board_stm32mp2_selftest: $n checks, $fails failed"
checks_end && [ "$fails" = 0 ]
