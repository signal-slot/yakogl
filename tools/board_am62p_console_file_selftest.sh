#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of tools/board.sh am62p's console file mode (BOARD_UART=file:<path>
# or BOARD_CONSOLE_LOG=<path>: the console comes from a file the session agent
# fills from the leased console's MCP, while the MCP holds the serial bridge;
# board.sh's header, "The pi5 console file", and tools/cts/README.md section
# 2e). No board, no network:
#   1. --dry-run of run (uboot-mmc, uboot-tftp) and tree with ssh, scp, curl,
#      ping, fuser, flock, stty, sudo and kexec stubbed (none may run): no
#      bridge probe or capture is printed, the follow of the file is, and the
#      file is named <BOARD_UART>, never by its path;
#   2. the refusals: NETBOOT_ROUTE=typed with a console file (it cannot type)
#      and kexec-dev with one, both rc 2;
#   3. board.sh's own capture functions (am62p_file_capture, stop_cap,
#      console_from_ts, cut out of the file and run here) on a fake console
#      file: the bytes before the start are skipped; the U-Boot lines, the
#      image's dEQP end line and one GPU reset appended through
#      tools/console_unescape.py --json, as the agent appends them, reach
#      console.raw, console.ts and console.txt; the phase scan's --back wait
#      ends; meta.txt says console_capture=file and console_file_start; then
#      board.sh am62p tally of the run directory reads the phases
#      (boot_verdict=done) and counts the reset (resets=1).
#   bash tools/board_am62p_console_file_selftest.sh
#
# board.sh am62p with the console from a file (BOARD_UART=file:<path>, the
# leased console's MCP holds the bridge): dry runs, the refusals, and the
# capture's own functions on a fake console file, then the tally. No board.
# gate-row: row: tools   board.sh am62p console file mode (BOARD_UART=file:, BOARD_CONSOLE_LOG; fake console)
# gate-row: run: bash tools/board_am62p_console_file_selftest.sh
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
B="$here/board.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/board-am62p-cf.XXXXXX") || exit 2
CAPPID=
cleanup() { [ -z "$CAPPID" ] || kill "$CAPPID" 2>/dev/null; rm -rf "$work"; }
trap cleanup EXIT

ok=0; failed=0
check() { # name, status (0 = pass)
    if [ "$2" -eq 0 ]; then ok=$((ok + 1)); echo "ok   $1"
    else failed=$((failed + 1)); echo "FAIL $1"; fi
}

# nothing of the operator's environment reaches the runs
unset BOARD_HOST BOARD_UART BOARD_BOOT UART_ADDR BOARD_CONSOLE_LOG NETBOOT_SERVER NETBOOT_TFTP_ROOT \
    NETBOOT_TFTP_LOG NETBOOT_ROUTE NETBOOT_NO_WATCHDOG SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS \
    TREE_PREV LOCK BOARD_LOCK RUN_BOUND RETURN_BOUND BOARD_END_RE HOLD_MAX LOCK_WAIT
export BOARD_BUILD_ID=selftest
# no record lines in these consoles: yakogl-tools is never needed (and never built)
export YAKOGL_TOOLS="$work/no-yakogl-tools"

# a fake image: the AArch64 Image header, image_size, the RTI marker, a dEQP image
mkimg() { # FILE FOOTPRINT MARKER
    local le
    le=$(printf '%016x' "$2" | awk '{ for (i = 15; i >= 1; i -= 2) printf "\\0%03o", index("0123456789abcdef", substr($0, i, 1)) * 16 + index("0123456789abcdef", substr($0, i + 1, 1)) - 17 }')
    {
        head -c 16 /dev/zero
        printf '%b' "$le"
        head -c 32 /dev/zero
        printf 'ARMd'
        head -c 1000 /dev/zero
        printf '%s\0*** Booting Zephyr OS build selftest ***\0' "$3"
    } > "$1"
}
mkdir -p "$work/img" "$work/con" "$work/stub" "$work/log"
img="$work/img/am62p-deqp.bin"
mkimg "$img" 4194304 'rti_arm: armed preload 0xef deqp: summary'
con="$work/con/am62p.console"

for c in ssh scp curl ping fuser flock stty sudo kexec; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$work" > "$work/stub/$c"
    chmod +x "$work/stub/$c"
done
dry() { PATH="$work/stub:$PATH" BOARD_HOST=lease@board.invalid "$B" --dry-run "$@" 2>&1; }
untouched() { [ ! -s "$work/touched" ]; }
# file_dry OUT: the dry run of the file mode: the file checked and followed,
# named <BOARD_UART>, no bridge client, no path, nothing touched
file_dry() {
    grep -q "test the console file <BOARD_UART>" <<<"$1" &&
        grep -q "am62p_netboot_uart.py follow <BOARD_UART> <rundir>/console.raw <rundir>/console.ts --from" <<<"$1" &&
        ! grep -q "am62p_netboot_uart.py probe\|am62p_netboot_uart.py capture\|uart_rfc2217.py\|am62p_netboot_uart.py typed" <<<"$1" &&
        ! grep -qF "$work/con" <<<"$1" && untouched
}

echo "== 1. --dry-run with a console file"
out=$(BOARD_UART="file:$con" BOARD_BOOT=uboot-mmc dry am62p run "$img" "$work/log"); rc=$?
check "uboot-mmc run, BOARD_UART=file: rc 0, the file followed as <BOARD_UART>, no bridge probe or capture" \
    "$([ "$rc" = 0 ] && file_dry "$out"; echo $?)"
[ "$rc" = 0 ] || printf '%s\n' "$out" | tail -5
out=$(BOARD_UART=bridge.invalid:1 BOARD_CONSOLE_LOG="$con" BOARD_BOOT=uboot-mmc dry am62p run "$img" "$work/log"); rc=$?
check "uboot-mmc run, BOARD_CONSOLE_LOG beside a bridge BOARD_UART: the file wins (rc 0, no bridge)" \
    "$([ "$rc" = 0 ] && file_dry "$out" && ! grep -q "bridge.invalid" <<<"$out"; echo $?)"
out=$(BOARD_UART="file:$con" BOARD_BOOT=uboot-tftp dry am62p run "$img" "$work/log"); rc=$?
check "uboot-tftp run (env route), BOARD_UART=file: rc 0, the file followed, no bridge" \
    "$([ "$rc" = 0 ] && file_dry "$out"; echo $?)"
printf 'e0 %s\n' "$img" > "$work/tree.txt"
out=$(BOARD_UART="file:$con" BOARD_BOOT=uboot-mmc dry am62p tree "$work/tree.txt" "$work/tree"); rc=$?
check "tree of one row, BOARD_UART=file: rc 0, the row's run follows the file, no bridge" \
    "$([ "$rc" = 0 ] && file_dry "$out"; echo $?)"
[ "$rc" = 0 ] || printf '%s\n' "$out" | tail -5

echo "== 2. what the file mode refuses"
out=$(BOARD_UART="file:$con" BOARD_BOOT=uboot-tftp NETBOOT_ROUTE=typed dry am62p run "$img" "$work/log"); rc=$?
check "NETBOOT_ROUTE=typed with a console file: rc 2, 'file mode cannot type', nothing touched" \
    "$([ "$rc" = 2 ] && grep -q "file mode cannot type; use NETBOOT_ROUTE=env" <<<"$out" && untouched; echo $?)"
out=$(BOARD_UART="file:$con" BOARD_BOOT=kexec-dev dry am62p run "$img" "$work/log"); rc=$?
check "kexec-dev with a console file: rc 2, the U-Boot routes named, nothing touched" \
    "$([ "$rc" = 2 ] && grep -q "console file mode) is the U-Boot routes'" <<<"$out" && untouched; echo $?)"

echo "== 3. the capture on a fake console file, then the tally"
# board.sh's own functions (board.sh and the files it sources from
# tools/board/), cut out by name
fn() { # NAME...
    local n
    for n in "$@"; do
        awk -v n="$n" '
            !p && index($0, n "() {") == 1 { p = 1; print; if ($0 ~ /}$/) exit; next }
            p { print; if ($0 == "}") exit }' "$B" "$here"/board/*.sh "$here"/board/lib/*.sh
    done
}
fn uart_is_file uart_file uart_shown meta am62p_file_capture stop_cap console_from_ts > "$work/fns.sh"
check "board.sh's capture functions found" "$(for n in uart_is_file uart_file uart_shown meta am62p_file_capture stop_cap console_from_ts; do grep -q "^$n() {" "$work/fns.sh" || exit 1; done; echo 0)"

token=selftest-deqp-0123
rd="$work/log/20261213-0000-deqp-selftest"
mkdir -p "$rd"
# an earlier cycle's bytes, already in the file: never this run's
printf 'U-Boot SPL 2024.04 (old cycle)\r\nStarting kernel ...\r\n' > "$con"
cat > "$work/capture.sh" <<EOF
BOARD=am62p DRY=0 HERE='$here' RD='$rd' IMX95_HOOK=0 BOARD_UART='file:$con' CAP=
pi4_path() { return 1; }
scrubbed() { return 1; }
uart_is_rfc2217() { return 1; }
die() { echo "die: \$1" >&2; exit 3; }
note() { :; }
. '$work/fns.sh'
am62p_file_capture mmc once-x.bin
echo "\$CAP" > '$work/cap.pid'
# the agent's loop stands in here: the run waits on the scan's --back
for _ in \$(seq 60); do
    python3 '$here/am62p_netboot_uart.py' scan '$rd/console.ts' --back 2>/dev/null && { echo back > '$work/back'; break; }
    sleep 0.5
done
stop_cap
console_from_ts
EOF
bash "$work/capture.sh" > "$work/capture.out" 2>&1 &
runner=$!
for _ in $(seq 50); do [ -s "$work/cap.pid" ] && break; sleep 0.1; done
CAPPID=$(cat "$work/cap.pid" 2>/dev/null)
check "the capture started (tools/am62p_netboot_uart.py follow running)" "$([ -n "$CAPPID" ] && kill -0 "$CAPPID" 2>/dev/null; echo $?)"

# the console as the MCP's serial_read gives it, appended through console_unescape.py
# the bytes TEXT stands for: the JSON escapes, then the MCP's \xNN
nbytes() { python3 -I -c 'import json, re, sys; s = json.loads("\"" + sys.argv[1] + "\""); print(len(re.sub(r"\\x[0-9a-fA-F]{2}", "x", s).encode()))' "$1"; }
reply() { # FROM TEXT: one serial_read reply (TEXT: the "output" as JSON writes it)
    local n
    n=$(nbytes "$2")
    printf '{"bytes":%d,"from_offset":%d,"next_offset":%d,"output":"%s"}\n' "$n" "$1" $(($1 + n)) "$2"
}
off=0
append() { # TEXT
    reply "$off" "$1" | python3 -I "$here/console_unescape.py" --json --since "$off" >> "$con" 2>/dev/null || return 1
    off=$((off + $(nbytes "$1")))
}
append 'U-Boot SPL 2024.04-ti (selftest)\r\nU-Boot 2024.04-ti (selftest)\r\nHit any key to stop autoboot:  0 \r\nyakogl-netboot: once='"$token"'\r\nSaving Environment to MMC... OK\r\nyakogl-netboot: cleared\r\n4194304 bytes read in 92 ms (43.5 MiB/s)\r\n'
sleep 1
append '## Starting application at 0x82000000 ...\r\nI: rti_arm: armed\r\n*** Booting Zephyr OS build selftest ***\r\ndeqp: case filter '"'"'dEQP-GLES3.info.*'"'"'\r\nTest case '"'"'dEQP-GLES3.info.vendor'"'"'..\r\ndeqp: Pass dEQP-GLES3.info.vendor\r\nrender: HWR during fence 7 (counter 3 -> 4)\r\n'
sleep 1
append 'Test case '"'"'dEQP-GLES3.info.renderer'"'"'..\r\ndeqp: Pass dEQP-GLES3.info.renderer\r\ndeqp: done: 2 passed, 0 failed, 0 not supported, 0 warnings, complete=1\r\ndeqp: summary: 2 cases begun, 2 with a result, 0 without\r\nI: sample done (0): resetting the SoC\r\n\\x1b\r\nU-Boot SPL 2024.04-ti (selftest)\r\nU-Boot 2024.04-ti (selftest)\r\nStarting kernel ...\r\n\r\n'
check "the console file holds the old bytes and the three replies (console_unescape.py --json)" \
    "$(grep -aq 'old cycle' "$con" && grep -aq 'Starting kernel' <(tail -c 200 "$con") && [ "$(grep -ac 'once=' "$con")" = 1 ]; echo $?)"
wait "$runner"
CAPPID=
check "the scan's --back wait ended on the file capture" "$([ -s "$work/back" ]; echo $?)"
check "the capture stopped with the run (stop_cap): no follow process left" \
    "$(! pgrep -f "am62p_netboot_uart.py follow $con" >/dev/null; echo $?)"
check "console.raw: this run's bytes only, unchanged (CRs kept; the old cycle skipped)" \
    "$(! grep -aq 'old cycle' "$rd/console.raw" && grep -aq $'yakogl-netboot: once='"$token"$'\r' "$rd/console.raw"; echo $?)"
check "console.ts: every row '<unix time> <line>', the hook and the end line among them" \
    "$(! grep -avqE '^[0-9]{9,}\.[0-9]+ ' "$rd/console.ts" && grep -aq ' yakogl-netboot: once=' "$rd/console.ts" &&
        grep -aq ' deqp: summary: ' "$rd/console.ts"; echo $?)"
check "console.txt: every row 'HH:MM:SS line', derived from console.ts" \
    "$(! grep -avqE '^[0-9]{2}:[0-9]{2}:[0-9]{2} ' "$rd/console.txt" && grep -aq '^[0-9:]\{8\} Starting kernel' "$rd/console.txt"; echo $?)"
check "meta.txt: console_capture=file and console_file_start (time and offset)" \
    "$(grep -q '^console_capture=file$' "$rd/meta.txt" && grep -qE '^console_file_start=[0-9-]+ [0-9:]+ offset [0-9]+$' "$rd/meta.txt"; echo $?)"
scan=$(python3 "$here/am62p_netboot_uart.py" scan "$rd/console.ts" --token "$token" 2>&1)
check "the phase scan of console.ts: done, every phase up to linux" \
    "$(grep -q 'verdict=done back=yes' <<<"$scan" && ! grep -q '=absent' <<<"$scan"; echo $?)"
[ -n "$scan" ] && echo "     $scan"

# the rest of what run_uboot writes before the tally
now=$(date +%s)
printf 'board=am62p\nname=deqp-selftest\nboot=uboot-mmc\nprobe=0\ntoken=%s\nroute=env\nt_arm=%s\nt_reboot=%s\nt_back=%s\nback=1\n' \
    "$token" "$now" "$now" "$((now + 60))" >> "$rd/meta.txt"
out=$("$B" am62p tally "$rd" 2>&1)
check "board.sh am62p tally of the run: boot_verdict=done, the reset counted (resets=1, done_with_resets)" \
    "$(grep -q 'boot_verdict=done ' <<<"$out" && grep -q ' resets=1 ' <<<"$out" && grep -q 'verdict=done_with_resets ' <<<"$out"; echo $?)"
grep -m1 '^board.sh am62p' <<<"$out" | sed 's/^/     /'
check "no file of the run directory names the console file's path" "$(! grep -rqF "$work/con" "$rd"; echo $?)"

echo "board_am62p_console_file_selftest: $ok ok, $failed failed"
[ "$failed" = 0 ]
