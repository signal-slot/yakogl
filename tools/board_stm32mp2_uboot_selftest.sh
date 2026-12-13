#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/** driver/rust/Cargo.toml
# gate-reads: driver/rust/src/* driver/rust/src/board/*
# gate-reads: driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-reads: driver/tools/kexec-zephyr/board_lock.sh driver/tools/pvrlab/runner/Cargo.toml
# gate-reads: driver/tools/uboot-mp2/*.cmd driver/tools/uboot-mp2/build.sh
# gate-reads: examples/femtovg/check/Cargo.toml examples/slint/check/Cargo.toml
# gate-reads: examples/triangle-rust/Cargo.toml examples/triangle/** include/EGL/** include/GLES2/**
# gate-reads: include/GLES3/** src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/**
# gate-reads: src/pvr/** src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-reads: src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-reads: tests/reference/** third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-reads: third_party/mesa-26.2.1/src/imagination/include/* tools/*.py
# gate-reads: tools/board-session-lib.sh tools/board-stm32mp2-uboot.sh tools/cts/gles2-mustpass.txt
# gate-reads: tools/cts/gles3-mustpass.txt tools/mali/panthor/Cargo.toml tools/precompile/**
# gate-reads: tools/selftest_checks.sh tools/shaders/internal/es/fbload.frag
# gate-reads: tools/testdata/mp2-uboot-yk-record/** tools/uboot-netboot-lib.sh tools/yakogl-tools/**
#
# board_stm32mp2_uboot_selftest.sh - tools/board-stm32mp2-uboot.sh without a
# board (the DK's typed U-Boot one-shot runner).
#
#   tools/board_stm32mp2_uboot_selftest.sh
#
# 1. Every verb under --dry-run, both backends, with ssh, scp, curl, stty,
#    flock and sudo replaced by stubs that record any call: rc 0, the plan as
#    "DRY ..." lines (the environment records before and after, read with
#    dd of the u-boot-env partition and tools/uboot_env.py check and print,
#    the /boot sha256 records, the staging, the typed line, the reboot, the diffs, the verdict
#    shape), the UNDO before the staging, no stub run, nothing written on the
#    host, no host name, address or console path in the output.
# 2. The refusals that need no board: an image of 255 MiB or more (refused
#    before anything else, live too: not one ssh), 255 MiB less one byte
#    accepted, no AArch64 header, no watchdog marker (and MP2_NO_WATCHDOG=1),
#    a bad name, no BOARD_HOST, no BOARD_UART, a bad BOARD_BOOT, uboot-tftp
#    without its server or with a port, --expect-watchdog with an image that
#    does not hang, an unknown verb.
# 3. The runner's text: no environment write, no partition write, no module,
#    tailscale or sshd command, no distro-loop file name; the typed lines echo
#    their undo first, set only mp2z_* (and on the net route autoload and the
#    two TFTP timeouts, each saved before and put back after the fetch), load
#    the script to ${scriptaddr}, keep the 255 MiB bound (mmc), bound a dead
#    TFTP server under the IWDG, stay under CONFIG_SYS_CBSIZE and end in "run
#    bootcmd".
# 4. A fake board (ssh runs the command in a scratch tree; the dd of
#    u-boot-env reads a 512 KiB image that tools/uboot_env.py set builds from
#    a text file, copy 2 blank as on the DK's card; there is no fw_printenv; the reboot starts a new "uptime") and a fake console helper (it
#    records the typed line and plays a boot): a run that comes back (the
#    verdict line, also in verdict.txt, the empty diffs, the staged files
#    gone, the record redacted, tools/mp2_uboot_record_check.py passing), the
#    TFTP route, a changed environment and a changed stock file (rc 6), a
#    refusal on the console (rc 4), a reboot that did not happen
#    (not_rebooted), a board that never comes back (rc 7, NEEDS A PERSON, one
#    reboot, the state file kept, then disarm leaves nothing), a run cut off by
#    TERM (its exit removes the staged files) and by SIGKILL (disarm removes
#    them and the record), --expect-watchdog (watchdog_reset rc 0 with it, rc
#    4 without, psci_reset_before_wdog), a TFTP fetch that ends in a reset
#    (fetch_reset), status reading bootcmd from the dd'd image, and the live
#    refusals: a bad CRC in copy 1, a copy 2 neither valid nor blank, a
#    partition of another size, scriptaddr unset or in
#    the window, a standalone default set (tools/mp2s_guard.py --for
#    oneshot), a pending one-shot (yako_once, a hook or an environment write
#    in bootcmd, env_default=1, stored mp2z_*), /boot on the eMMC, files of an
#    earlier run, a busy console, a dead TFTP server. The command log never
#    writes the environment or a device. The image's yk-record lines (gap G3)
#    give result=record:<KIND>, resets= and record= in the header's verdict
#    line order, resets= a number when the record carries one, and an invalid
#    record is bad_record (rc 4); three of these run on fixtures under
#    tools/testdata/mp2-uboot-yk-record/.
# 5. The run directory: every live refusal runs under the same name, so
#    several fall in one second; each run gets a directory of its own, and a
#    run whose name exists already takes the next -2, -3, ... (before
#    3b6d50fb's selftest was made deterministic, a second run in the same
#    second died on "exists" and a refusal case failed at random).
# 5b. The card is found through the disk /boot is on (type SD, lsblk PARTLABEL), never by
#    mmcblk number or by-partlabel: the board's numbering, a renumbered card, an MMC /boot,
#    no or two u-boot-env, the dd lines, a renumbering by the reset (env_dev_before/after).
# 6. The board's sessions (prechecks, tools/board-session-lib.sh): our own
#    ssh seen from a forwarding address is ours, a third address is refused
#    with the same message, an empty seen address keeps the old rule (only
#    this host's addresses are ours); the dry run reads the seen address
#    right after who and without MP2_SUDO.
# Prints "board_stm32mp2_uboot_selftest: N checks, F failed"; exit 0 only when
# F is 0 and every check line ran (tools/selftest_checks.sh).
set -uo pipefail
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
B="$HERE/board-stm32mp2-uboot.sh"
# shellcheck source=tools/selftest_checks.sh
. "$HERE/selftest_checks.sh"
checks_sites check live_refused

S=$(mktemp -d)
trap 'pkill -f "$S/" 2>/dev/null; rm -rf "$S"' EXIT
n=0
fails=0
out=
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
        [ "${MP2U_SELFTEST_DEBUG:-0}" = 1 ] && [ -n "${out:-}" ] && sed 's/^/        | /' <<<"$out" | head -60
    fi
}
unset BOARD_HOST BOARD_UART BOARD_BOOT NETBOOT_SERVER NETBOOT_TFTP_ROOT MP2_SUDO MP2_KNOWN_HOSTS MP2_NO_WATCHDOG \
    RUN_BOUND RETURN_BOUND MP2_REBOOT_GRACE MP2U_POLL MP2U_SETTLE MP2U_CONSOLE LOCK BOARD_LOCK LOCK_WAIT HOLD_MAX

# ---- fake images ----------------------------------------------------------------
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
MK='gc_wdog_arm: armed OP-TEE arm,smc-wdt'
mkimg "$S/img/mp2_hello.bin" 4194304 "$MK"
mkimg "$S/img/nomarker.bin" 4194304 'no watchdog here'
mkimg "$S/img/noheader.bin" 4194304 "$MK" 1
mkimg "$S/img/huge.bin" 4194304 "$MK"
truncate -s $((255 * 1024 * 1024)) "$S/img/huge.bin"           # exactly 255 MiB: refused
mkimg "$S/img/edge.bin" 4194304 "$MK"
truncate -s $((255 * 1024 * 1024 - 1)) "$S/img/edge.bin"       # one byte less: accepted
HANG='mp2_hello: hanging on purpose with interrupts locked, the OP-TEE watchdog must reset'
mkimg "$S/img/hang.bin" 4194304 "$MK $HANG"
SHA8=$(sha256sum "$S/img/mp2_hello.bin" | cut -c1-8)

# ---- stubs: any of these running is a failure of --dry-run --------------------------
mkdir -p "$S/stub"
for c in ssh scp curl stty flock sudo; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$S" > "$S/stub/$c"
    chmod +x "$S/stub/$c"
done
dry() { PATH="$S/stub:$PATH" "$B" --dry-run "$@"; }
untouched() { [ ! -s "$S/touched" ]; }
FAKE_HOST=mp2board.example.lab
FAKE_UART=bridgehost.example.lab:40001
leaks() { grep -qE 'mp2board|bridgehost|40001|example\.lab|192\.0\.2\.77' <<<"$1"; }
line_of() { grep -n -m1 -e "$1" <<<"$out" | cut -d: -f1; }
before() { local a b; a=$(line_of "$1"); b=$(line_of "$2"); [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]; }

echo "board_stm32mp2_uboot_selftest"
# one describe for every runner call below (it takes it from BOARD_BUILD_ID)
BOARD_BUILD_ID=$(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown)
export BOARD_BUILD_ID
echo "== 1. --dry-run (stubs record any board access)"
for verb in status disarm; do
    for boot in uboot-mmc uboot-tftp; do
        out=$(BOARD_HOST=$FAKE_HOST BOARD_BOOT=$boot NETBOOT_SERVER=192.0.2.77 dry "$verb" 2>&1)
        rc=$?
        check "$verb $boot: rc 0, DRY board lines, no host name or address" \
            eval '[ "$rc" = 0 ] && grep -q "^DRY board" <<<"$out" && ! leaks "$out"'
    done
done
out=$(BOARD_HOST=$FAKE_HOST dry status 2>&1)
check "status: reads the environment (dd of u-boot-env), the mount of /boot, lists the staged files, prints the undo (disarm)" \
    eval 'grep -q "^DRY board\$ dd if=/dev/<card>p<N> bs=64k status=none  # > <tmp>/env.now.bin (read-only" <<<"$out" && grep -q "findmnt -n -v -o SOURCE,FSTYPE -T /boot" <<<"$out" &&
          grep -q "ls -d /boot/yakogl/mp2z-\*" <<<"$out" && grep -q "UNDO: of anything staged: tools/board-stm32mp2-uboot.sh disarm" <<<"$out"'
check "status (dd): uboot_env.py check and print with the DK layout (0x2000 at 0x7e000 and 0x7c000), no fw_printenv run" \
    eval 'grep -qF "DRY host\$ python3 -I tools/uboot_env.py --size 0x2000 --redundant --offset 0x7e000 --offset2 0x7c000 --allow-blank-copy check <tmp>/env.now.bin" <<<"$out" &&
          grep -qF "allow-blank-copy print <tmp>/env.now.bin | sort" <<<"$out" && ! grep -E "^DRY board" <<<"$out" | sed "s/#.*//" | grep -q fw_printenv'
mkdir -p "$S/logs"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2_hello.bin" "$S/logs" 2>&1)
rc=$?
check "run uboot-mmc: rc 0, no stub ran, no run directory made, no leak" \
    eval '[ "$rc" = 0 ] && untouched && [ -z "$(ls -A "$S/logs")" ] && ! leaks "$out"'
check "run uboot-mmc: lock, console probe, the environment (dd, uboot_env.py print) and the /boot sha256 before, the staging, the reboot" \
    eval 'grep -q "board_lock.sh" <<<"$out" && grep -q "probe <BOARD_UART>" <<<"$out" && grep -q "^DRY board\$ dd if=/dev/<card>p<N> bs=64k status=none  # > <tmp>/env-before.bin" <<<"$out" &&
          grep -q "uboot_env.py .* print <tmp>/env-before.bin | sort   # > .*/env-before.txt" <<<"$out" &&
          grep -q "sha256sum   # > .*/boot-sha256.txt" <<<"$out" && grep -q "cat > /boot/yakogl/mp2z-mp2_hello-.*\.bin\.part" <<<"$out" && grep -q "systemctl reboot" <<<"$out"'
check "run uboot-mmc: tools/mp2s_guard.py --for oneshot on the environment read, before the staging" \
    eval 'grep -q "^DRY host\$ python3 -I tools/mp2s_guard.py --for oneshot --printenv .*/env-before.txt" <<<"$out" &&
          before "mp2s_guard.py --for oneshot" "cat > /boot/yakogl/mp2z-"'
check "run uboot-mmc: the UNDO lines come before the staging and before the typed line" \
    eval 'before "UNDO: board\$ rm -f /boot/yakogl/mp2z-" "cat > /boot/yakogl/mp2z-" && before "UNDO: of the typed line" "dk: typed line: " && before "UNDO: should this run be cut off" "cat > /boot/yakogl"'
check "run uboot-mmc: the script is built from driver/tools/uboot-mp2 and read back" \
    eval 'grep -q "driver/tools/uboot-mp2/build.sh" <<<"$out" && grep -q "payload is mp2-mmc.cmd byte for byte" <<<"$out"'
TL=$(sed -n 's/.*stm32mp257f-dk: typed line: //p' <<<"$out")
TLM=$TL
check "run uboot-mmc: the pending one-shot guard on the environment read, before the staging" \
    eval 'grep -q "^DRY host\$ the pending one-shot guard on .*/env-before.txt" <<<"$out" && before "pending one-shot guard" "cat > /boot/yakogl/mp2z-"'
check "run uboot-mmc: the run directory is made with mkdir alone, -2, -3, ... when its name exists" \
    eval 'grep -q "^DRY host\$ mkdir $S/logs/<YYYYMMDD-HHMMSS>-mp2_hello-$SHA8   # a new directory, -2, -3" <<<"$out"'
check "run uboot-mmc: the typed line: mp2z_* only, script to \${scriptaddr}, the 255 MiB bound, run bootcmd at the end" \
    eval '[[ $TL == "echo mp2z-typed: undo: "*"; setenv mp2z_part 8; setenv mp2z_file /yakogl/mp2z-mp2_hello-"* ]] && grep -qF "itest \${filesize} -lt 0xff00000" <<<"$TL" &&
          grep -qF "load mmc \${boot_instance}:8 \${scriptaddr} /yakogl/mp2z-" <<<"$TL" && grep -qF "source \${scriptaddr}" <<<"$TL" && [[ $TL == *"; run bootcmd" ]]'
check "run uboot-mmc: the cleanup, the environment and /boot after, both diffs, the verdict shape" \
    eval 'grep -q "rm -f /boot/yakogl/mp2z-" <<<"$out" && grep -q "env-after.txt" <<<"$out" && grep -q "boot-sha256.after.txt" <<<"$out" &&
          grep -q "diff <rundir>/env-before.txt <rundir>/env-after.txt   # must be empty" <<<"$out" &&
          grep -q "verdict=<v> boot=uboot-mmc row boot_verdict=<scan>" <<<"$out" && grep -q "not_back, rc 7, NEEDS A PERSON, no retry" <<<"$out"'
rm -f "$S/touched"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART BOARD_BOOT=uboot-tftp NETBOOT_SERVER=192.0.2.77 NETBOOT_TFTP_ROOT=$S/tftp-dry dry run "$S/img/mp2_hello.bin" "$S/logs" 2>&1)
rc=$?
TL=$(sed -n 's/.*stm32mp257f-dk: typed line: //p' <<<"$out")
TLN=$TL
check "run uboot-tftp: the canary asks UDP port 69 (tftp://<server>/, no port), bounded by curl --max-time 5, before the staging" \
    eval 'grep -q "curl -s --max-time 5 tftp://<NETBOOT_SERVER>/yakogl/canary-" <<<"$out" && before "tftp://<NETBOOT_SERVER>/yakogl/canary-" "DRY host\$ cp "'
check "run uboot-tftp: rc 0, no stub, nothing in the TFTP root, the canary, the staging into the root" \
    eval '[ "$rc" = 0 ] && untouched && [ ! -e "$S/tftp-dry" ] && grep -q "curl -s --max-time 5 tftp://" <<<"$out" && grep -q "cp .* $S/tftp-dry/yakogl/mp2z-mp2_hello-.*\.bin" <<<"$out"'
check "run uboot-tftp: the typed line fetches the script to \${scriptaddr}, sets mp2z_* (and saved autoload, timeouts) only, ends in run bootcmd; no address shown" \
    eval '[[ $TL == "echo mp2z-typed: undo: "*"; setenv mp2z_server <NETBOOT_SERVER>; setenv mp2z_file yakogl/mp2z-mp2_hello-"* ]] && grep -qF "if dhcp && tftpboot \${scriptaddr} <NETBOOT_SERVER>:yakogl/mp2z-" <<<"$TL" &&
          [[ $TL == *"; run bootcmd" ]] && ! leaks "$out" && before "UNDO: host\$ rm -f" "DRY host\$ cp "'
out=$(BOARD_HOST=$FAKE_HOST dry stage "$S/img/mp2_hello.bin" 2>&1)
rc=$?
check "stage: rc 0, the undo before the staging, the line a person types, no stub" \
    eval '[ "$rc" = 0 ] && untouched && before "UNDO: board" "cat > /boot/yakogl" && grep -q "a person types at ST" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/edge.bin" "$S/logs" 2>&1); rc=$?
check "an image of 255 MiB less one byte is accepted" eval '[ "$rc" = 0 ] && grep -q "cat > /boot/yakogl" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run --expect-watchdog "$S/img/hang.bin" "$S/logs" 2>&1); rc=$?
check "run --expect-watchdog with a hang image: rc 0, the watchdog_reset rule in the plan" \
    eval '[ "$rc" = 0 ] && grep -q "expect-watchdog: verdict=watchdog_reset (rc 0) needs" <<<"$out"'

echo "== 2. refusals without a board"
refused() { # refused RC PATTERN: the last command's rc and output
    [ "$rc" = "$1" ] && grep -q -- "$2" <<<"$out"
}
rm -f "$S/touched"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/huge.bin" "$S/logs" 2>&1); rc=$?
check "255 MiB: run refused (rc 3) before staging, nothing printed for the board" \
    eval 'refused 3 "255 MiB (267386880) or more" && ! grep -q "^DRY" <<<"$out" && untouched'
out=$(BOARD_HOST=$FAKE_HOST dry stage "$S/img/huge.bin" 2>&1); rc=$?
check "255 MiB: stage refused (rc 3) before staging" eval 'refused 3 "255 MiB" && ! grep -q "^DRY" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART BOARD_BOOT=uboot-tftp NETBOOT_TFTP_ROOT=$S/tftp-dry dry run "$S/img/huge.bin" "$S/logs" 2>&1); rc=$?
check "255 MiB: refused on the TFTP route too, nothing in the root" eval 'refused 3 "255 MiB" && [ ! -e "$S/tftp-dry" ]'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/noheader.bin" "$S/logs" 2>&1); rc=$?
check "no AArch64 header: refused" eval 'refused 3 "no AArch64 Image header"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/nomarker.bin" "$S/logs" 2>&1); rc=$?
check "no watchdog marker: refused" eval 'refused 3 "does not contain"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_NO_WATCHDOG=1 dry run "$S/img/nomarker.bin" "$S/logs" 2>&1); rc=$?
check "no watchdog marker with MP2_NO_WATCHDOG=1: accepted with a warning" eval '[ "$rc" = 0 ] && grep -q "WARNING: MP2_NO_WATCHDOG=1" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2_hello.bin" "$S/logs" 'bad name' 2>&1); rc=$?
check "a bad run name: rc 2" eval 'refused 2 "letters, digits"'
out=$(BOARD_UART=$FAKE_UART PATH="$S/stub:$PATH" "$B" run "$S/img/mp2_hello.bin" "$S/logs" 2>&1); rc=$?
check "no BOARD_HOST: rc 2" eval 'refused 2 "set BOARD_HOST"'
out=$(BOARD_HOST=$FAKE_HOST PATH="$S/stub:$PATH" "$B" run "$S/img/mp2_hello.bin" "$S/logs" 2>&1); rc=$?
check "no BOARD_UART: rc 2 (the typed line is the route)" eval 'refused 2 "set BOARD_UART"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_BOOT=extlinux dry status 2>&1); rc=$?
check "a bad BOARD_BOOT: rc 2" eval 'refused 2 "BOARD_BOOT must be"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART BOARD_BOOT=uboot-tftp PATH="$S/stub:$PATH" "$B" run "$S/img/mp2_hello.bin" "$S/logs" 2>&1); rc=$?
check "uboot-tftp without NETBOOT_SERVER: rc 2" eval 'refused 2 "set NETBOOT_SERVER"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART BOARD_BOOT=uboot-tftp NETBOOT_SERVER=192.0.2.77:6969 NETBOOT_TFTP_ROOT=$S/tftp-dry PATH="$S/stub:$PATH" "$B" run "$S/img/mp2_hello.bin" "$S/logs" 2>&1); rc=$?
check "uboot-tftp with NETBOOT_SERVER host:port: rc 2 (U-Boot asks port 69 only), nothing in the root" \
    eval 'refused 2 "asks UDP port 69 only" && [ ! -e "$S/tftp-dry" ] && ! leaks "$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run --expect-watchdog "$S/img/mp2_hello.bin" "$S/logs" 2>&1); rc=$?
check "--expect-watchdog with an image that does not hang on purpose: rc 3 before anything" \
    eval 'refused 3 "is not an image that hangs on purpose" && ! grep -q "^DRY" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART dry run "$S/img/mp2_hello.bin" "$S/logs" "$(printf "n%.0s" $(seq 1 700))" 2>&1); rc=$?
check "a typed line of CONFIG_SYS_CBSIZE (1024) or more: rc 3 before the staging" \
    eval 'refused 3 "not under U-Boot.s CONFIG_SYS_CBSIZE" && ! grep -q "cat > /boot/yakogl" <<<"$out"'
out=$(dry frobnicate 2>&1); rc=$?
check "an unknown verb: rc 2 and the usage" eval 'refused 2 "status"'
check "no stub ran in any refusal" untouched

echo "== 3. the runner's text"
code=$(grep -v '^[[:space:]]*#' "$B")
check "no environment write anywhere in the runner (save""env, fw_set""env, env save|write|erase)" \
    eval '! grep -qE "save""env|fw_set""env|env (save|write|erase)" "$B"'
check "no device write (dd of=, mmc write, ext4write, mkfs, sgdisk, parted)" \
    eval '! grep -qE "dd of=|mmc write|ext4write|mkfs|sgdisk|parted|wipefs" "$B"'
check "no module, tailscale or sshd command" \
    eval '! grep -qE "modprobe|insmod|rmmod|tailscale|sshd" <<<"$code"'
check "no distro-loop file name (extlinux.conf, boot.scr)" eval '! grep -qE "extlinux\.conf|boot\.scr" "$B"'
check "bootcmd is only run, never set" eval '! grep -qE "setenv bootcmd|env set bootcmd" <<<"$code"'
check "the go window and the size bound are the plan's (0xa0000000..0xb0000000, 255 MiB)" \
    eval 'grep -q "^LOAD=0xa0000000" "$B" && grep -q "^LOAD_END=0xb0000000" "$B" && grep -q "^MAX_IMG=\$((255 \* 1024 \* 1024))" "$B" && [ $((0xff00000)) = $((255 * 1024 * 1024)) ]'
check "the typed lines store nothing and never set bootcmd (both routes)" \
    eval '! grep -qE "save""env|env +(save|write|erase)|fw_set""env|setenv bootcmd|env set bootcmd|setenv env_default" <<<"$TLM$TLN"'
check "the typed lines echo their undo first, under a prefix the scan does not take for the script" \
    eval '[[ $TLM == "echo mp2z-typed: undo: "* ]] && [[ $TLN == "echo mp2z-typed: undo: "* ]] &&
          printf "%s\n" "NOTICE:  BL2: v2.10" "U-Boot 2023.10-stm32mp2" "STM32MP> $TLM" "mp2z-typed: undo: RAM only, mp2z_*: reset or run bootcmd forgets them" \
              "Starting kernel ..." > "$S/undo.ts" &&
          { python3 -I "$REPO/tools/mp2_uboot_console.py" scan "$S/undo.ts" || true; } | grep -q " stopped=yes script=absent refused=absent "'
pos() { local x=${TLN%%"$1"*}; [ "$x" != "$TLN" ] && echo "${#x}"; }
saved_first() { # saved_first VAR SAVE: SAVE (setenv mp2z_t* ${VAR}) comes before "setenv VAR <value>", the put-back after the fetch
    local a b c d
    a=$(pos "setenv $2 \${$1}") && b=$(pos "setenv $1 ") && c=$(pos "if dhcp && tftpboot") && d=$(pos "setenv $1 \${$2}") &&
        [ "$a" -lt "$b" ] && [ "$b" -lt "$c" ] && [ "$c" -lt "$d" ] && [ "$d" -lt "$(pos "source \${scriptaddr}")" ]
}
check "the tftp typed line saves autoload, tftptimeout and tftptimeoutcountmax before it sets them and puts them back before source" \
    eval 'saved_first autoload mp2z_tal && saved_first tftptimeout mp2z_ttmo && saved_first tftptimeoutcountmax mp2z_ttcnt'
check "the tftp typed line bounds a dead server inside the IWDG: (3 + 1) x 2000 ms = 8 s < 32 s; a failed fetch is a refusal" \
    eval 'grep -qF "setenv tftptimeout 2000; setenv tftptimeoutcountmax 3;" <<<"$TLN" && [ $(((3 + 1) * 2000)) -lt 32000 ] &&
          grep -qF "else echo mp2z: refused: dhcp or the script" <<<"$TLN" && ! grep -q tftpdstp <<<"$TLN"'
check "both typed lines are under CONFIG_SYS_CBSIZE (1024)" eval '[ ${#TLM} -lt 1024 ] && [ ${#TLN} -lt 1024 ]'

echo "== 4. a fake board and a fake console"
F=$S/board
mkdir -p "$F/boot/mmc0_extlinux" "$F/bin" "$F/proc/sys/vm" "$F/state" "$S/fakebin" "$S/tftp"
printf 'kernel\n' > "$F/boot/Image.gz"
printf 'dtb\n' > "$F/boot/stm32mp257f-dk.dtb"
printf 'label stock\n' > "$F/boot/mmc0_extlinux/stock.conf"
ENV0='arch=arm
bootcmd=run bootcmd_stm32mp
bootdelay=1
ethaddr=00:80:e1:00:00:01
scriptaddr=0x90100000'
# layout.sh CARD EMMC [BOOTON]: the board's disks as Linux numbered them (the DK:
# microSD mmcblk0, type SD, /boot = p8, u-boot-env = p7; eMMC mmcblk1, type MMC)
cat > "$F/layout.sh" <<'EOF'
#!/bin/sh
F=$(dirname "$0")
rm -rf "$F/sys/block"
mkdir -p "$F/sys/block/$1/device" "$F/sys/block/$2/device" "$F/state"
printf 'SD\n' > "$F/sys/block/$1/device/type"
printf 'MMC\n' > "$F/sys/block/$2/device/type"
printf '%s\n' "$1" > "$F/state/card"
printf '%s\n' "$2" > "$F/state/emmc"
printf '/dev/%sp8 ext4\n' "${3:-$1}" > "$F/state/findmnt"
EOF
chmod +x "$F/layout.sh"
reset_board() {
    rm -rf "$F/state" "$F/boot/yakogl"
    mkdir -p "$F/state"
    printf '%s\n' "$ENV0" > "$F/env.txt"
    printf '1000.00 1000.00\n' > "$F/proc/uptime"
    "$F/layout.sh" mmcblk0 mmcblk1   # the board's real numbering: the microSD is mmcblk0, the eMMC mmcblk1
    : > "$F/ssh.log"
    : > "$F/typed.lines"
    rm -f "$S/board.mp2u-left"
}
# The board's u-boot-env partition, as the runner's dd reads it: 512 KiB,
# built from env.txt at every read by tools/uboot_env.py set on a seed whose
# copy 1 (0x7e000, flags 0x02) holds no variable and whose copy 2 (0x7c000)
# is all zeros, as on the DK's card (docs/notes/stm32mp257f-dk-uboot-boot.md,
# section 1). There is no fw_printenv on this board: the runner must not need
# it. state/badcrc spoils a byte of copy 1, state/badcopy2 gives copy 2 a
# non-zero flag byte (neither valid nor blank), state/bigpart makes the
# partition 1 MiB.
mkdir -p "$F/dev"
cat > "$F/seed.py" <<'EOF'
import sys, zlib
SIZE, OFF1, PART = 0x2000, 0x7e000, 0x80000
area = bytes(SIZE - 5)
img = bytearray(PART)
img[OFF1:OFF1 + SIZE] = zlib.crc32(area).to_bytes(4, "little") + b"\x02" + area
with open(sys.argv[1], "wb") as f:
    f.write(img)
EOF
printf '#!/bin/bash\nF="%s" REPO="%s"\n' "$F" "$REPO" > "$F/mkenv"
cat >> "$F/mkenv" <<'EOF'
python3 -I "$F/seed.py" "$F/dev/seed.bin" || exit 1
vars=()
while IFS= read -r l; do [ -n "$l" ] && vars+=("$l"); done < "$F/env.txt"
python3 -I "$REPO/tools/uboot_env.py" --size 0x2000 --redundant --offset 0x7e000 --offset2 0x7c000 --allow-blank-copy \
    set "$F/dev/seed.bin" "$F/dev/u-boot-env" "${vars[@]}" || exit 1
if [ -e "$F/state/badcrc" ]; then printf 'X' | dd of="$F/dev/u-boot-env" bs=1 seek=$((0x7e000 + 9)) conv=notrunc status=none; fi
if [ -e "$F/state/badcopy2" ]; then printf '\001' | dd of="$F/dev/u-boot-env" bs=1 seek=$((0x7c000 + 4)) conv=notrunc status=none; fi
if [ -e "$F/state/bigpart" ]; then truncate -s 1M "$F/dev/u-boot-env"; fi
exit 0
EOF
chmod +x "$F/mkenv"
printf '#!/bin/sh\ncat "%s/state/findmnt"\n' "$F" > "$F/bin/findmnt"
# lsblk: NAME,PARTLABEL,SIZE rows of the disk given (the whole-disk row has no label, as on the board),
# every other call answers bootfs. state/envnone: no u-boot-env on the card; state/envdup: two.
cat > "$F/bin/lsblk" <<EOF
#!/bin/sh
F="$F"
card=\$(cat "\$F/state/card"); emmc=\$(cat "\$F/state/emmc")
for a; do last=\$a; done
d=\${last##*/}
case "\$*" in
*NAME,PARTLABEL,SIZE*)
    sz=524288; [ -e "\$F/state/bigpart" ] && sz=1048576
    if [ "\$d" = "\$card" ]; then
        echo "\$card  7948206080"
        [ -e "\$F/state/envnone" ] || echo "\${card}p7 u-boot-env \$sz"
        [ -e "\$F/state/envdup" ] && echo "\${card}p9 u-boot-env \$sz"
        echo "\${card}p8 bootfs 4294967296"
    else
        echo "\$emmc  7818182656"; echo "\${emmc}p5 u-boot-env 1048576"; echo "\${emmc}p8 bootfs 4294967296"
    fi ;;
*) echo bootfs ;;
esac
EOF
printf '#!/bin/sh\necho fakeboard\n' > "$F/bin/uname"
printf '#!/bin/sh\nexit 0\n' > "$F/bin/who"
cat > "$F/bin/systemctl" <<EOF
#!/bin/sh
[ "\$1" = reboot ] || exit 1
echo reboot >> "$F/state/reboots"
case "\$(cat "$F/state/mode" 2>/dev/null)" in
die) touch "$F/state/dead" "$F/state/rebooted" ;;
noreboot) ;;
hang) while :; do sleep 1; done ;;   # until the self-test kills it
envchange) echo "mp2z_file=left" >> "$F/env.txt"; printf '0.00 0.00\n' > "$F/proc/uptime"; touch "$F/state/rebooted" ;;
bootchange) echo changed >> "$F/boot/stm32mp257f-dk.dtb"; printf '0.00 0.00\n' > "$F/proc/uptime"; touch "$F/state/rebooted" ;;
# the new numbering is in place before the board answers as rebooted (the
# uptime and state/rebooted), as a board's is before its sshd is up
*) [ -e "$F/state/renum" ] && "$F/layout.sh" \$(cat "$F/state/renum"); printf '0.00 0.00\n' > "$F/proc/uptime"; touch "$F/state/rebooted" ;;
esac
EOF
# the fake ssh: options skipped, the host ignored, the command logged and run
# by sh with the board's paths rewritten into the scratch tree
cat > "$S/fakebin/ssh" <<EOF
#!/bin/bash
F="$F"
while [ \$# -gt 0 ]; do case "\$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac; done
shift
cmd="\$*"
printf '%s\n' "\$cmd" >> "\$F/ssh.log"
[ -e "\$F/state/dead" ] && exit 255
case "\$cmd" in *".part"*) echo "fake-ssh: staging" >&2 ;; esac
case "\$cmd" in *"dd if=/dev/"*)
    e=\$(cat "\$F/state/emmc")
    case "\$cmd" in *"dd if=/dev/\$e"*) echo "fake-ssh: dd of the eMMC" >&2; exit 1 ;; esac
    "\$F/mkenv" >&2 || exit 1 ;; esac
cmd=\$(printf '%s' "\$cmd" | sed -E -e "s#/boot(/|[ );']|\\\$)#\$F/boot\\1#g" -e "s#/proc/uptime#\$F/proc/uptime#g" \\
    -e "s#/sys/block/#\$F/sys/block/#g" -e "s#/proc/sys/vm/drop_caches#\$F/proc/sys/vm/drop_caches#g" \\
    -e "s#dd if=/dev/mmcblk[0-9]+p[0-9]+#dd if=\$F/dev/u-boot-env#g")
PATH="\$F/bin:\$PATH" exec sh -c "\$cmd"
EOF
printf '#!/bin/sh\n[ -e "%s/state/tftpdead" ] && exit 28\necho canary\n' "$F" > "$S/fakebin/curl"
# the fake console helper: probe answers state/busy; typed records its lines,
# waits for the reboot and plays state/console (or the default boot), stamped
cat > "$S/fakebin/fakecon" <<EOF
#!/bin/bash
F="$F"
case "\$1" in
probe) [ -e "\$F/state/busy" ] && exit 4; exit 0 ;;
typed) ;;
*) exit 2 ;;
esac
raw=\$3 ts=\$4
shift 4
printf '%s\n' "\$@" >> "\$F/typed.lines"
trap 'exit 0' TERM
i=0
while [ ! -e "\$F/state/rebooted" ] && [ \$i -lt 300 ]; do sleep 0.1; i=\$((i + 1)); done
[ -e "\$F/state/rebooted" ] || exit 0
src="\$F/console.done"
[ -e "\$F/state/console" ] && src=\$(cat "\$F/state/console")
while IFS= read -r l; do
    l=\${l//@LINE@/\$1}
    printf '%s\r\n' "\$l" >> "\$raw"
    printf '%s %s\n' "\$(date +%s.%N | cut -c1-14)" "\$l" >> "\$ts"
done < "\$src"
while :; do sleep 0.2; done
EOF
BOOTLOG='NOTICE:  CPU: STM32MP257FAK Rev.Y
NOTICE:  Reset reason: Power-on Reset (PORRSTN)
NOTICE:  BL2: v2.10-stm32mp2-r1.0(release):v2.10.0
I/TC: OP-TEE version: 4.0.0-stm32mp2
U-Boot 2023.10-stm32mp2 (Jan 01 2025 - 10:00:00 +0000)
Hit any key to stop autoboot:  0
STM32MP> @LINE@'
{ printf '%s\n' "$BOOTLOG"; printf '%s\n' 'mp2z: undo: nothing persistent; run bootcmd boots ST Linux' 'mp2z: go 0xa0000000' \
    '*** Booting Zephyr OS build selftest ***' 'mp2_hello: PASS: hello from 198.51.100.99' 'mp2: lifetime: PSCI SYSTEM_RESET at 1234 ms'
  head -5 <<<"$BOOTLOG"; printf '%s\n' 'Hit any key to stop autoboot:  0' 'Starting kernel ...'; } > "$F/console.done"
{ printf '%s\n' "$BOOTLOG"; printf '%s\n' 'mp2z: undo: nothing persistent; run bootcmd boots ST Linux' 'mp2z: refused: ext4load failed' \
    'mp2z: back to bootcmd' 'Starting kernel ...'; } > "$F/console.refused"
{ printf '%s\n' "$BOOTLOG"; printf '%s\n' 'mp2z: undo: nothing persistent; run bootcmd boots ST Linux' 'mp2z: go 0xa0000000' \
    '*** Booting Zephyr OS build selftest ***' 'mp2_hello: PSCI version 0x10002, reset at 20000 ms of uptime at the latest' "$HANG"
  head -5 <<<"$BOOTLOG"; printf '%s\n' 'Hit any key to stop autoboot:  0' 'Starting kernel ...'; } > "$F/console.hang"
{ printf '%s\n' "$BOOTLOG"; head -5 <<<"$BOOTLOG"; printf '%s\n' 'Hit any key to stop autoboot:  0' 'Starting kernel ...'; } > "$F/console.fetchreset"
chmod +x "$F"/bin/* "$S"/fakebin/*
live() { PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2U_CONSOLE=$S/fakebin/fakecon LOCK=$S/board.lock LOCK_WAIT=0 \
    MP2U_POLL=1 MP2U_SETTLE=0 RUN_BOUND=${RUN_BOUND:-20} RETURN_BOUND=${RETURN_BOUND:-20} "$B" "$@"; }
LEFTF=$S/board.mp2u-left
staged_on_card() { ls "$F/boot/yakogl/" 2>/dev/null | grep -q '^mp2z-'; }
log_clean() { # the board commands never write the environment or a device, nor touch modules or services
    # (the one dd allowed is the read of u-boot-env, exactly as the runner spells it)
    ! grep -vxE "(sudo -n )?dd if=/dev/mmcblk[0-9]+p[0-9]+ bs=64k status=none" "$F/ssh.log" |
        grep -qE "save""env|fw_set""env|fw_printenv|dd |of=|modprobe|insmod|rmmod|tailscale|sshd|setenv"
}
vline() { grep '^board-stm32mp2-uboot.sh stm32mp257f-dk ' <<<"$out" | tail -1; }

reset_board
mkdir -p "$S/runs"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" 2>&1); rc=$?
RD=$(ls -d "$S/runs"/*-mp2_hello-* 2>/dev/null | head -1)
check "mmc run: rc 0, verdict=done row, boot_verdict done, result pass, both diffs empty" \
    eval '[ "$rc" = 0 ] && [[ "$(vline)" =~ ^board-stm32mp2-uboot\.sh\ stm32mp257f-dk\ mp2_hello\ rc=0\ verdict=done\ boot=uboot-mmc\ row\ boot_verdict=done\ result=pass:mp2_hello\ resets=absent\ record=absent\ env_diff=empty\ boot_diff=empty\ back_after=[0-9]+s$ ]]'
check "mmc run: the staged files are gone and the directory it made too" eval '! staged_on_card && [ ! -e "$F/boot/yakogl" ]'
check "mmc run: the typed line names the bootfs partition (8) and \${scriptaddr}, typed once" \
    eval '[ "$(grep -c . "$F/typed.lines")" = 1 ] && grep -qF "load mmc \${boot_instance}:8 \${scriptaddr} /yakogl/mp2z-mp2_hello-" "$F/typed.lines"'
check "mmc run: one reboot; the UNDO before the staging" \
    eval '[ "$(grep -c reboot "$F/state/reboots")" = 1 ] && before "UNDO: board\$ rm -f /boot/yakogl/mp2z-" "fake-ssh: staging"'
check "mmc run: the record: env before/after, /boot sha256 before/after, empty diffs, console, typed.log" \
    eval '[ -n "$RD" ] && [ -s "$RD/env-before.txt" ] && cmp -s "$RD/env-before.txt" "$RD/env-after.txt" && [ -s "$RD/boot-sha256.txt" ] &&
          cmp -s "$RD/boot-sha256.txt" "$RD/boot-sha256.after.txt" && [ ! -s "$RD/env.diff" ] && [ ! -s "$RD/boot.diff" ] && [ -s "$RD/console.ts" ] && [ -e "$RD/typed.log" ]'
check "mmc run: the record is redacted (MAC, host, address)" \
    eval 'grep -q "^ethaddr=<redacted>" "$RD/env-before.txt" && ! grep -rqE "00:80:e1|mp2board|bridgehost|198\.51\.100\.99" "$RD" && grep -q "192.0.2.1" "$RD/console.ts"'
check "mmc run (dd): env-before.txt is uboot_env.py print of the dd'd image, sorted: the same variables as the board's text (MAC redacted)" \
    eval 'printf "%s\n" "$ENV0" | sort | sed "s/^ethaddr=.*/ethaddr=<redacted>/" | cmp -s - "$RD/env-before.txt"'
check "mmc run (dd): u-boot-env read with dd twice, no fw_printenv; the raw images stay out of the record, their sha256 in meta.txt" \
    eval '[ "$(grep -cx "dd if=/dev/mmcblk0p7 bs=64k status=none" "$F/ssh.log")" = 2 ] && ! grep -q fw_printenv "$F/ssh.log" &&
          ! ls "$RD"/*.bin > /dev/null 2>&1 && grep -qE "^env_before_bin_sha256=[0-9a-f]{64}$" "$RD/meta.txt" &&
          [ "$(sed -n "s/^env_before_bin_sha256=//p" "$RD/meta.txt")" = "$(sed -n "s/^env_after_bin_sha256=//p" "$RD/meta.txt")" ]'
check "mmc run: the stock files are byte for byte unchanged" eval 'grep -qx kernel "$F/boot/Image.gz" && grep -qx dtb "$F/boot/stm32mp257f-dk.dtb"'
check "mmc run: the board commands never write the environment or a device" log_clean
check "mmc run: no state file left, no leak in the output" eval '[ ! -e "$LEFTF" ] && ! leaks "$out"'
check "mmc run: the staged script is the built mp2-mmc.scr (read back by sha256 on the card)" \
    eval 'grep -q "sha256sum mp2z-mp2_hello-.*\.scr mp2z-mp2_hello-.*\.bin" "$F/ssh.log"'
check "mmc run: verdict.txt holds the verdict line; tools/mp2_uboot_record_check.py passes the record" \
    eval '[ "$(cat "$RD/verdict.txt")" = "$(vline)" ] && python3 -I "$REPO/tools/mp2_uboot_record_check.py" "$RD" > "$S/rc.out" 2>&1'

reset_board
out=$(live status 2>&1); rc=$?
check "status, live (dd): rc 0, bootcmd and scriptaddr printed from the dd'd u-boot-env, no fw_printenv, nothing written" \
    eval '[ "$rc" = 0 ] && grep -qx "bootcmd=run bootcmd_stm32mp" <<<"$out" && grep -qx "scriptaddr=0x90100000" <<<"$out" && ! grep -q fw_printenv "$F/ssh.log" && log_clean && ! leaks "$out"'

reset_board
out=$(BOARD_BOOT=uboot-tftp NETBOOT_SERVER=192.0.2.77 NETBOOT_TFTP_ROOT=$S/tftp live run "$S/img/mp2_hello.bin" "$S/runs" tftp_hello 2>&1); rc=$?
check "tftp run: rc 0, verdict=done boot=uboot-tftp, both diffs empty" \
    eval '[ "$rc" = 0 ] && grep -q "rc=0 verdict=done boot=uboot-tftp row boot_verdict=done result=pass:mp2_hello resets=absent record=absent env_diff=empty boot_diff=empty" <<<"$(vline)"'
check "tftp run: nothing left in the TFTP root, nothing staged on the card" eval '[ -z "$(ls -A "$S/tftp/yakogl")" ] && ! staged_on_card && ! grep -q "\.part" "$F/ssh.log"'
check "tftp run: the typed line fetches the script to \${scriptaddr} from the server; no address in the output" \
    eval 'grep -qF "tftpboot \${scriptaddr} 192.0.2.77:yakogl/mp2z-tftp_hello-" "$F/typed.lines" && ! leaks "$out"'
TR=$(ls -d "$S/runs"/*-tftp_hello-* | head -1)
check "tftp run: the server's address is redacted in the record" eval '! grep -rq "192\.0\.2\.77" "$TR"'
check "tftp run: the line typed on the console saves and restores the timeouts and stores nothing" \
    eval 'grep -qF "setenv mp2z_ttmo \${tftptimeout};" "$F/typed.lines" && grep -qF "setenv tftptimeout \${mp2z_ttmo};" "$F/typed.lines" &&
          ! grep -qE "save""env|env +(save|write|erase)|setenv bootcmd" "$F/typed.lines"'
reset_board
echo "$F/console.fetchreset" > "$F/state/console"
out=$(BOARD_BOOT=uboot-tftp NETBOOT_SERVER=192.0.2.77 NETBOOT_TFTP_ROOT=$S/tftp live run "$S/img/mp2_hello.bin" "$S/runs" fetchreset 2>&1); rc=$?
check "tftp: a reset at the prompt before go: rc 4, verdict=fetch_reset (the route refused, not the image), nothing left in the root" \
    eval '[ "$rc" = 4 ] && grep -q "rc=4 verdict=fetch_reset boot=uboot-tftp row boot_verdict=no_go .* env_diff=empty boot_diff=empty" <<<"$(vline)" && [ -z "$(ls -A "$S/tftp/yakogl")" ]'

reset_board
echo "$F/console.hang" > "$F/state/console"
out=$(live run --expect-watchdog "$S/img/hang.bin" "$S/runs" hangok 2>&1); rc=$?
HR=$(ls -d "$S/runs"/*-hangok-* 2>/dev/null | head -1)
check "--expect-watchdog, the image hangs and the watchdog resets: rc 0, verdict=watchdog_reset row, diffs empty, expect_wdog=1" \
    eval '[ "$rc" = 0 ] && grep -q "rc=0 verdict=watchdog_reset boot=uboot-mmc row boot_verdict=watchdog_reset .* env_diff=empty boot_diff=empty" <<<"$(vline)" &&
          grep -qx "expect_wdog=1" "$HR/meta.txt" && ! staged_on_card'
reset_board
echo "$F/console.hang" > "$F/state/console"
out=$(live run "$S/img/hang.bin" "$S/runs" hangno 2>&1); rc=$?
check "the same hang without --expect-watchdog: rc 4, verdict=watchdog_reset" \
    eval '[ "$rc" = 4 ] && grep -q "rc=4 verdict=watchdog_reset " <<<"$(vline)"'
reset_board
out=$(live run --expect-watchdog "$S/img/hang.bin" "$S/runs" hangpsci 2>&1); rc=$?
check "--expect-watchdog, but the image reset the board itself: rc 4, verdict=psci_reset_before_wdog" \
    eval '[ "$rc" = 4 ] && grep -q "rc=4 verdict=psci_reset_before_wdog " <<<"$(vline)"'

reset_board
echo envchange > "$F/state/mode"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" envch 2>&1); rc=$?
check "a changed environment: rc 6, verdict=env_changed, the diff printed" \
    eval '[ "$rc" = 6 ] && grep -q "verdict=env_changed .* env_diff=changed boot_diff=empty" <<<"$(vline)" && grep -q "> mp2z_file=left" <<<"$out"'
reset_board
echo bootchange > "$F/state/mode"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" bootch 2>&1); rc=$?
check "a changed stock /boot file: rc 6, verdict=boot_changed, the diff names it" \
    eval '[ "$rc" = 6 ] && grep -q "verdict=boot_changed .* boot_diff=changed" <<<"$(vline)" && grep -q "stm32mp257f-dk.dtb" <<<"$out"'
printf 'dtb\n' > "$F/boot/stm32mp257f-dk.dtb"

reset_board
echo "$F/console.refused" > "$F/state/console"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" refusal 2>&1); rc=$?
check "a refusal on the console: rc 4, verdict=refused, cleaned up, diffs empty" \
    eval '[ "$rc" = 4 ] && grep -q "verdict=refused .* boot_verdict=refused result=none resets=absent record=absent env_diff=empty boot_diff=empty" <<<"$(vline)" && ! staged_on_card'

# the image's yk-record lines (gap G3): result=record:<KIND>, record=, resets=.
# Fixture consoles carry no address, host name or device path. A record line
# is four 8-digit hex words; anything else is no record.
rec_console() { # rec_console NAME LINE...: the done console with LINEs before the end line
    local name=$1
    shift
    { printf '%s\n' "$BOOTLOG"; printf '%s\n' 'mp2z: go 0xa0000000' '*** Booting Zephyr OS build selftest ***' "$@" \
        'mp2: lifetime: PSCI SYSTEM_RESET at 1234 ms'
      head -5 <<<"$BOOTLOG"; printf '%s\n' 'Hit any key to stop autoboot:  0' 'Starting kernel ...'; } > "$F/console.$name"
}
rec_run() { # rec_run NAME: a run on console.NAME
    reset_board
    echo "$F/console.$1" > "$F/state/console"
    out=$(live run "$S/img/mp2_hello.bin" "$S/runs" "$1" 2>&1); rc=$?
}
rec_console recpass 'yk-record: 594b0101 00000001 00000005 00000000' 'mp2_hello: PASS: case'
rec_run recpass
check "yk-record, a CASE pass: rc 0, verdict=done, result=record:CASE, record= the four words, resets=absent (the legacy PASS line gives way)" \
    eval '[ "$rc" = 0 ] && grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:CASE resets=absent record=594b0101,00000001,00000005,00000000 env_diff=empty" <<<"$(vline)"'
rec_console recset 'yk-record: 594b0101 ffff0007 ffff0007 ffff0007'
rec_run recset
check "yk-record, a CASE_SET record: rc 0, verdict=done, result=record:CASE, record= its words" \
    eval '[ "$rc" = 0 ] && grep -q "rc=0 verdict=done .* result=record:CASE resets=absent record=594b0101,ffff0007,ffff0007,ffff0007 " <<<"$(vline)"'
rec_run done
check "no yk-record line: the earlier result=pass:mp2_hello, resets=absent, record=absent" \
    eval '[ "$rc" = 0 ] && grep -q " result=pass:mp2_hello resets=absent record=absent env_diff=empty" <<<"$(vline)"'
rec_console recgarbled 'yk-record: 594b0101 00000001 0000005' 'yk-record: 594b0101 00000001 zzzzzzzz 00000000' 'yk-record: 594b0101 00000001'
rec_run recgarbled
check "a garbled yk-record line is absent, never a pass: result=none, resets=absent, record=absent, no record:" \
    eval 'grep -q " result=none resets=absent record=absent env_diff=empty" <<<"$(vline)" && ! grep -q "result=record:\|result=pass" <<<"$(vline)"'

# The same decoded from the file fixtures (tools/testdata/mp2-uboot-yk-record/
# README.md), pinned to the whole line: the header's order result=, resets=,
# record=, env_diff=, boot_diff=, back_after=, resets= a number when the
# record carries a GPU reset count, and an invalid record bad_record (rc 4).
TDY=$REPO/tools/testdata/mp2-uboot-yk-record
rec_fixture() { # rec_fixture NAME FILE: a run whose console plays <FILE> of the fixture directory
    reset_board
    echo "$TDY/$2" > "$F/state/console"
    out=$(live run "$S/img/mp2_hello.bin" "$S/runs" "$1" 2>&1); rc=$?
}
rec_fixture recpassord pass.console.txt
check "fixture pass, the whole line in the header's order: result=record:CASE, resets=absent, record=<the four words comma-joined>, env_diff=, boot_diff=, back_after= (the legacy PASS line gives way)" \
    eval '[ "$rc" = 0 ] && [[ "$(vline)" =~ ^board-stm32mp2-uboot\.sh\ stm32mp257f-dk\ recpassord\ rc=0\ verdict=done\ boot=uboot-mmc\ row\ boot_verdict=done\ result=record:CASE\ resets=absent\ record=594b0101,00010101,00000001,00000000\ env_diff=empty\ boot_diff=empty\ back_after=[0-9]+s$ ]]'
rec_fixture recresets resets.console.txt
check "fixture resets: the record's GPU reset count sits in resets= between result= and record=, before back_after=; status n/a is not bad_record (rc 0, verdict=done)" \
    eval '[ "$rc" = 0 ] && [[ "$(vline)" =~ ^board-stm32mp2-uboot\.sh\ stm32mp257f-dk\ recresets\ rc=0\ verdict=done\ boot=uboot-mmc\ row\ boot_verdict=done\ result=record:DEQP_CASES\ resets=1\ record=594b0904,00000096,00000000,a1e01001\ env_diff=empty\ boot_diff=empty\ back_after=[0-9]+s$ ]]'
rec_fixture recbad invalid.console.txt
check "fixture invalid: an invalid record is verdict=bad_record with rc 4, its words still in record= and the line order unchanged" \
    eval '[ "$rc" = 4 ] && [[ "$(vline)" =~ ^board-stm32mp2-uboot\.sh\ stm32mp257f-dk\ recbad\ rc=4\ verdict=bad_record\ boot=uboot-mmc\ row\ boot_verdict=done\ result=record:CASE\ resets=absent\ record=594b0103,00010209,ff0000ff,ff00ff00\ env_diff=empty\ boot_diff=empty\ back_after=[0-9]+s$ ]]'

reset_board
echo noreboot > "$F/state/mode"
out=$(MP2_REBOOT_GRACE=2 live run "$S/img/mp2_hello.bin" "$S/runs" norb 2>&1); rc=$?
check "a reboot that did not happen: rc 4, verdict=not_rebooted, the staged files removed" \
    eval '[ "$rc" = 4 ] && grep -q "verdict=not_rebooted" <<<"$(vline)" && ! staged_on_card && [ ! -e "$LEFTF" ]'

reset_board
echo die > "$F/state/mode"
out=$(RUN_BOUND=2 RETURN_BOUND=2 live run "$S/img/mp2_hello.bin" "$S/runs" gone 2>&1); rc=$?
check "a board that never comes back: rc 7, verdict=not_back, NEEDS A PERSON, one reboot, no retry" \
    eval '[ "$rc" = 7 ] && grep -q "rc=7 verdict=not_back" <<<"$(vline)" && grep -q "NEEDS A PERSON" <<<"$out" && [ "$(grep -c reboot "$F/state/reboots")" = 1 ]'
check "not_back: the state file names the staged files; they are still on the card" \
    eval 'grep -q "mp2z-mp2_hello\|mp2z-gone" "$LEFTF" && staged_on_card'
rm -f "$F/state/dead"
out=$(live disarm 2>&1); rc=$?
check "then disarm: rc 0, the earlier record shown, nothing staged left, the state file gone" \
    eval '[ "$rc" = 0 ] && grep -q "an earlier run left this record" <<<"$out" && ! staged_on_card && [ ! -e "$LEFTF" ]'
out=$(live disarm 2>&1); rc=$?
check "disarm again: rc 0 (safe to repeat)" eval '[ "$rc" = 0 ]'

# a run cut off by TERM while the reboot's ssh is in flight: its exit undoes
reset_board
echo hang > "$F/state/mode"
( live run "$S/img/mp2_hello.bin" "$S/runs" cutterm > "$S/cut.out" 2>&1; echo "rc=$?" >> "$S/cut.out" ) &
CUT=$!
# until the run has reached the reboot or has ended, however long a loaded
# host takes (a 20 s bound failed with two copies at once: issue #25432)
while [ ! -e "$F/state/reboots" ] && kill -0 "$CUT" 2>/dev/null; do sleep 0.2; done
check "cut off: the run reached the reboot with the files staged" eval '[ -e "$F/state/reboots" ] && staged_on_card'
pkill -TERM -f "board-stm32mp2-uboot.sh run $S/img/mp2_hello.bin $S/runs cutterm"
wait "$CUT"
out=$(cat "$S/cut.out")
check "cut off by TERM: rc 143, the staged files removed by its exit, no state file" \
    eval 'grep -q "rc=143" <<<"$out" && grep -q "SIGTERM: ending through the undo" <<<"$out" && ! staged_on_card && [ ! -e "$LEFTF" ]'
pkill -f "$F/bin/systemctl" 2>/dev/null

# a run killed outright (SIGKILL, no trap): disarm leaves nothing behind
reset_board
echo hang > "$F/state/mode"
( live run "$S/img/mp2_hello.bin" "$S/runs" cutkill > /dev/null 2>&1 ) &
CUT=$!
while [ ! -e "$F/state/reboots" ] && kill -0 "$CUT" 2>/dev/null; do sleep 0.2; done
pkill -KILL -f "board-stm32mp2-uboot.sh run $S/img/mp2_hello.bin $S/runs cutkill"
wait "$CUT"
pkill -f "$S/fakebin/fakecon" 2>/dev/null; pkill -f "$F/bin/systemctl" 2>/dev/null
# until no process of the killed run is left (its lock's watchdog ends within
# a second or two of it), not a fixed sleep
while pgrep -f -- "$S/" > /dev/null; do sleep 0.1; done
check "SIGKILL: the staged files stay, the state file records them" eval 'staged_on_card && grep -q "mp2z-cutkill" "$LEFTF"'
rm -f "$F/state/mode"
out=$(live disarm 2>&1); rc=$?
check "SIGKILL, then disarm: rc 0, no mp2z file on the card, no state file, the stock files untouched" \
    eval '[ "$rc" = 0 ] && ! staged_on_card && [ ! -e "$F/boot/yakogl" ] && [ ! -e "$LEFTF" ] && grep -qx dtb "$F/boot/stm32mp257f-dk.dtb" && log_clean'

echo "== 5. live refusals (before anything is staged)"
# Every refusal runs under the image's own name (mp2_hello), so several fall
# in one second: the runner gives each its own run directory (-2, -3, ...).
nrefusal=0
live_refused() { # live_refused DESCRIPTION PATTERN [ENV=VALUE ...]
    local what=$1 pat=$2
    shift 2
    nrefusal=$((nrefusal + 1))
    : > "$F/ssh.log"
    out=$(env "$@" PATH="$S/fakebin:$PATH" BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2U_CONSOLE=$S/fakebin/fakecon LOCK=$S/board.lock LOCK_WAIT=0 MP2U_POLL=1 \
        "$B" run "$S/img/mp2_hello.bin" "$S/runs" 2>&1)
    rc=$?
    check "$what: rc 3, nothing staged, no reboot" \
        eval '[ "$rc" = 3 ] && grep -q -- "$pat" <<<"$out" && ! grep -q "\.part\|reboot" "$F/ssh.log" && [ ! -e "$F/state/reboots" ] && ! leaks "$out"'
}
reset_board
: > "$F/ssh.log"
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART PATH="$S/fakebin:$PATH" MP2U_CONSOLE=$S/fakebin/fakecon LOCK=$S/board.lock LOCK_WAIT=0 "$B" run "$S/img/huge.bin" "$S/runs" 2>&1); rc=$?
check "255 MiB, live: rc 3 before one ssh" eval '[ "$rc" = 3 ] && [ ! -s "$F/ssh.log" ] && ! staged_on_card'
reset_board; touch "$F/state/badcrc"
# the run directory's name taken already for this second and the next 60
now=$(date +%s)
for t in $(seq "$now" $((now + 60))); do mkdir -p "$S/runs/$(date -d "@$t" +%Y%m%d-%H%M%S)-mp2_hello-$SHA8"; done
ndirs0=$(ls -d "$S/runs"/*-mp2_hello-"$SHA8"* | wc -l)
nrefusal0=$nrefusal
live_refused "a bad CRC in copy 1 (0x7e000) of the dd'd u-boot-env" "REFUSED: a bad CRC in the stored environment (tools/uboot_env.py check"
check "a run whose directory name exists takes the next (-2), the existing one stays empty" \
    eval 'ls -d "$S/runs"/*-mp2_hello-"$SHA8"-2 > /dev/null 2>&1 && [ -s "$(ls -d "$S/runs"/*-mp2_hello-"$SHA8"-2 | head -1)/meta.txt" ] &&
          [ -z "$(ls -A "$S/runs/$(date -d "@$now" +%Y%m%d-%H%M%S)-mp2_hello-$SHA8")" ]'
reset_board; touch "$F/state/badcopy2"
live_refused "copy 2 (0x7c000) neither valid nor blank: a bad CRC" "REFUSED: a bad CRC in the stored environment"
check "the refusals on the environment read ran dd of the card's u-boot-env, never fw_printenv, and wrote nothing" \
    eval 'grep -qx "dd if=/dev/mmcblk0p7 bs=64k status=none" "$F/ssh.log" && ! grep -q fw_printenv "$F/ssh.log" && log_clean'
reset_board; touch "$F/state/bigpart"
live_refused "a u-boot-env of another size than 512 KiB (from lsblk)" "is 1048576 bytes, not the 512 KiB u-boot-env"
check "that refusal came before any dd" eval '! grep -q "dd if=" "$F/ssh.log" && log_clean'
reset_board; printf '%s\n' "$ENV0" | grep -v '^bootcmd=' > "$F/env.txt"
live_refused "no bootcmd in the stored environment" "the stored environment has no bootcmd"
reset_board; printf '%s\n' "$ENV0" | grep -v scriptaddr > "$F/env.txt"
live_refused "scriptaddr unset" "scriptaddr is 'unset'"
reset_board; printf '%s\n' "$ENV0" | sed 's/^scriptaddr=.*/scriptaddr=0xa8000000/' > "$F/env.txt"
live_refused "scriptaddr inside the go window" "inside or next to the go window"
reset_board; printf 'mp2s_left=3\n' >> "$F/env.txt"
live_refused "a standalone default set (mp2s_guard.py --for oneshot)" "REFUSED: mp2s-guard: REFUSE: a standalone default is set (mp2s_left=3)"
reset_board; "$F/layout.sh" mmcblk0 mmcblk1 mmcblk1
live_refused "(c) /boot on a disk of type MMC (the eMMC, mmcblk1)" "says 'MMC', not SD"
reset_board; "$F/layout.sh" mmcblk1 mmcblk0 mmcblk0
live_refused "(c) /boot on a disk of type MMC even when it is called mmcblk0" "says 'MMC', not SD"
reset_board; touch "$F/state/envdup"
live_refused "(d) two u-boot-env partitions on the card" "2 partitions labelled u-boot-env on the card"
reset_board; touch "$F/state/envnone"
live_refused "(d) no u-boot-env partition on the card" "0 partitions labelled u-boot-env on the card"
reset_board; mkdir -p "$F/boot/yakogl"; : > "$F/boot/yakogl/mp2z-old.bin"
live_refused "files of an earlier run on the card" "disarm' first"
rm -rf "$F/boot/yakogl"
reset_board; touch "$F/state/busy"
live_refused "a busy console" "busy or unreachable"
reset_board; printf 'yako_once=1\nyako_file=/yakogl/x.bin\n' >> "$F/env.txt"
live_refused "a pending one-shot (yako_once) in the stored environment" "REFUSED: a pending one-shot in the stored environment (yako_once )"
reset_board; printf '%s\n' "$ENV0" | sed 's/^bootcmd=.*/bootcmd=run yako_hook; run bootcmd_stm32mp/' > "$F/env.txt"
live_refused "a hook in bootcmd" "REFUSED: bootcmd is not ST's plain one"
reset_board; printf '%s\n' "$ENV0" | sed 's/^bootcmd=.*/bootcmd=env save; run bootcmd_stm32mp/' > "$F/env.txt"
live_refused "a bootcmd that writes the environment" "REFUSED: bootcmd is not ST's plain one"
reset_board; printf 'env_default=1\n' >> "$F/env.txt"
live_refused "env_default=1 stored" "REFUSED: env_default=1 is stored"
reset_board; printf 'mp2z_file=/yakogl/old.bin\n' >> "$F/env.txt"
live_refused "an earlier run's mp2z_* stored" "REFUSED: this runner's RAM variables are in the stored environment (mp2z_file )"
reset_board; touch "$F/state/tftpdead"
t0=$SECONDS
live_refused "a dead TFTP server (the canary on port 69)" "the TFTP server does not serve" BOARD_BOOT=uboot-tftp NETBOOT_SERVER=192.0.2.77 NETBOOT_TFTP_ROOT=$S/tftp
check "a dead TFTP server: refused within the IWDG's ~32 s, nothing in the root" \
    eval '[ $((SECONDS - t0)) -lt 32 ] && [ -z "$(ls -A "$S/tftp/yakogl" | grep mp2z-)" ]'
check "every live refusal: the board commands never wrote anything" log_clean
check "every live refusal under one name got a run directory of its own" \
    eval '[ $(($(ls -d "$S/runs"/*-mp2_hello-"$SHA8"* | wc -l) - ndirs0)) = $((nrefusal - nrefusal0)) ] && [ $((nrefusal - nrefusal0)) -ge 10 ]'

echo "== 5b. which disk is the card (never by number or by-partlabel)"
# dd_ok CARD EMMC: every dd names CARD's partition 7, none names /dev/disk/ or the eMMC's disk
dd_ok() {
    grep -q "^dd if=/dev/${1}p7 bs=64k status=none$" "$F/ssh.log" && ! grep -q '/dev/disk/' "$F/ssh.log" &&
        ! grep -E 'dd if=' "$F/ssh.log" | grep -q "/dev/$2"
}
reset_board
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" numa 2>&1); rc=$?
RA=$(ls -d "$S/runs"/*-numa-* 2>/dev/null | head -1)
check "(a) the card is mmcblk0 (the board's numbering): the run proceeds, rc 0, both reads of mmcblk0p7" \
    eval '[ "$rc" = 0 ] && [ "$(grep -cx "dd if=/dev/mmcblk0p7 bs=64k status=none" "$F/ssh.log")" = 2 ] && dd_ok mmcblk0 mmcblk1 && log_clean'
check "(e) the dd lines never name /dev/disk/ or the eMMC's disk (mmcblk1)" eval 'dd_ok mmcblk0 mmcblk1'
check "(a) meta.txt: env_dev_before and env_dev_after are both mmcblk0p7" \
    eval 'grep -qx "env_dev_before=mmcblk0p7" "$RA/meta.txt" && grep -qx "env_dev_after=mmcblk0p7" "$RA/meta.txt"'
reset_board; "$F/layout.sh" mmcblk2 mmcblk0
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" numb 2>&1); rc=$?
RB=$(ls -d "$S/runs"/*-numb-* 2>/dev/null | head -1)
check "(b) the card is mmcblk2 and the eMMC mmcblk0: the run proceeds, both reads of mmcblk2p7, the eMMC's disk never named" \
    eval '[ "$rc" = 0 ] && [ "$(grep -cx "dd if=/dev/mmcblk2p7 bs=64k status=none" "$F/ssh.log")" = 2 ] && dd_ok mmcblk2 mmcblk0 && log_clean'
check "(b) meta.txt: env_dev_before and env_dev_after are mmcblk2p7" \
    eval 'grep -qx "env_dev_before=mmcblk2p7" "$RB/meta.txt" && grep -qx "env_dev_after=mmcblk2p7" "$RB/meta.txt"'
reset_board; "$F/layout.sh" mmcblk2 mmcblk0
printf 'mmcblk0 mmcblk1\n' > "$F/state/renum"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" numf 2>&1); rc=$?
RF=$(ls -d "$S/runs"/*-numf-* 2>/dev/null | head -1)
check "(f) the card is renumbered by the reset (mmcblk2 before, mmcblk0 after): rc 0, the after read resolves again" \
    eval '[ "$rc" = 0 ] && grep -qx "dd if=/dev/mmcblk2p7 bs=64k status=none" "$F/ssh.log" && grep -qx "dd if=/dev/mmcblk0p7 bs=64k status=none" "$F/ssh.log" && ! grep -q "/dev/disk/" "$F/ssh.log"'
check "(f) meta.txt says so: env_dev_before=mmcblk2p7, env_dev_after=mmcblk0p7; the environment diff is empty" \
    eval 'grep -qx "env_dev_before=mmcblk2p7" "$RF/meta.txt" && grep -qx "env_dev_after=mmcblk0p7" "$RF/meta.txt" && grep -qx "env_diff=empty" "$RF/meta.txt"'
reset_board; "$F/layout.sh" mmcblk0 mmcblk1
printf 'mmcblk1 mmcblk0\n' > "$F/state/renum"
out=$(live run "$S/img/mp2_hello.bin" "$S/runs" numg 2>&1); rc=$?
check "(f) a reset that renumbers the card to mmcblk1 (the eMMC's old name) is followed, never the old node: rc 0, the second dd on mmcblk1p7" \
    eval '[ "$rc" = 0 ] && grep -qx "dd if=/dev/mmcblk0p7 bs=64k status=none" "$F/ssh.log" && grep -qx "dd if=/dev/mmcblk1p7 bs=64k status=none" "$F/ssh.log"'
reset_board

echo "== 6. the board's sessions (prechecks)"
# A session is ours when it comes from one of this host's addresses or from
# the address the board sees for our ssh (a task machine reaches the board
# through a forwarding address, which is none of its own;
# tools/board-session-lib.sh). The function as board-stm32mp2-uboot.sh has it, against a
# board that answers who with $1 and the seen command with $2; this host's
# addresses are 127.0.0.1 and 192.0.2.10 (a stub ip). A board read after the
# two means the sessions passed: "ok". Every address here is a documentation one.
eval "$(sed -n '/^prechecks() {/,/^}/p' "$B")"
# shellcheck source=tools/board-session-lib.sh
. "$REPO/tools/board-session-lib.sh"
fk_prechecks() { # fk_prechecks WHO SEEN: prechecks' output, then "rc=N"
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
        prechecks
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
    eval 'grep -qxF "die: the board has sessions from other machines; ask before taking it" <<<"$out" && grep -qx "rc=3" <<<"$out"'
out=$(fk_prechecks "$fk_fwd
$fk_own" '')
check "sessions: an empty seen address keeps the old rule: this host's address is ours, the forwarding one is refused" \
    eval 'grep -qxF "die: the board has sessions from other machines; ask before taking it" <<<"$out" && grep -qx "rc=3" <<<"$out"'
out=$(fk_prechecks "$fk_own" '')
check "sessions: an empty seen address and only this host's address: rc 0" \
    eval 'grep -qx "ok" <<<"$out" && grep -qx "rc=0" <<<"$out"'
out=$(BOARD_HOST=$FAKE_HOST BOARD_UART=$FAKE_UART MP2_SUDO="sudo -n " dry run "$S/img/mp2_hello.bin" "$S/logs" 2>&1)
rc=$?
check "sessions: the dry run reads the address the board sees for our ssh right after who, without MP2_SUDO's sudo: rc 0" \
    eval '[ "$rc" = 0 ] && grep -q "^DRY board\$ sudo -n true" <<<"$out" && grep -A1 -x "DRY board\\$ who" <<<"$out" | grep -qxF "DRY board\$ $(board_session_seen_cmd)"'

pkill -f "$S/fakebin/fakecon" 2>/dev/null
echo "board_stm32mp2_uboot_selftest: $n checks, $fails failed"
checks_end && [ "$fails" = 0 ]
