# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/console.sh - the board's console: a serial bridge, an RFC
# 2217 server, a local device, or a file the farm's leased console fills. A
# part of tools/board.sh, sourced at its place there: its top-level lines run
# at that point of board.sh, with board.sh's variables and functions.

# uart_is_bridge: BOARD_UART is host:port of a serial bridge (a raw TCP stream
# of the board's UART, one client at a time), not a local device
uart_is_bridge() { ! uart_is_file && { uart_is_rfc2217 || [[ $BOARD_UART =~ ^[^/:]+:[0-9]+$ ]]; }; }

# uart_is_rfc2217: the pi4, am62p and imx8mp consoles reached as
# BOARD_UART=rfc2217://host:port (an RFC 2217 serial server; the nanopc-t6's
# rfc2217:// is its runner's own and not this). Handled as a bridge, through
# tools/uart_rfc2217.py at the board's console speed; the address is never
# printed or recorded (<BOARD_UART>, <uart-bridge>).
uart_is_rfc2217() {
    case "$BOARD" in pi4 | reterminal | am62p | imx8mp | x2) [[ ${BOARD_UART:-} =~ ^rfc2217://[^/:]+:[0-9]+$ ]] ;; *) return 1 ;; esac
}
# uart_rfc2217_hp: host:port of an rfc2217:// BOARD_UART
uart_rfc2217_hp() { echo "${BOARD_UART#rfc2217://}"; }

# ---- the pi5 console file (BOARD_UART=file:<path>; the header's "The pi5
# console file") ----------------------------------------------------------------
# uart_is_file: the pi5's and the pi4's console comes from a file the session
# agent (or another process) fills from the leased console's MCP
# (tools/console_unescape.py); it may grow while the run reads it
# (console_from_file takes the new bytes every 2 s); no bridge or device is
# opened. imx95 with BOARD_BOOT=uboot-mmc too (IMX95_HOOK), and am62p (its
# U-Boot routes: am62p_file_capture). Every other board: never (BOARD_UART as
# before).
uart_is_file() { { [ "$BOARD" = pi5 ] || pi4_path || [ "$IMX95_HOOK" = 1 ] || [ "$BOARD" = ok3572-c ] || [ "$BOARD" = am62p ]; } && [[ ${BOARD_UART:-} == file:?* ]]; }
# uart_file: the path of the console file
uart_file() { printf '%s\n' "${BOARD_UART#file:}"; }
# the path is redacted and scrubbed as the device path is (<BOARD_UART>)
if uart_is_file; then UART_REAL=$(uart_file); fi
CF_OFF=0    # bytes of the console file read into console.raw
CF_DONE=0   # bytes of console.raw written out as console.txt lines

# console_file_check: pi4_prechecks' console check in the file mode: the file
# is a readable regular file, made (empty) when absent, never truncated
console_file_check() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ test the console file $(uart_shown): made empty when absent, never truncated; no bridge or device is opened"
        return 0
    fi
    [ -e "$f" ] || : >> "$f" 2>/dev/null || die "BOARD_UART=file: cannot make the console file <BOARD_UART>"
    { [ -f "$f" ] && [ -r "$f" ]; } || die "BOARD_UART=file: <BOARD_UART> is not a readable regular file"
}

# console_file_start: the capture's start in the file mode (instead of
# pi4_capture_start): from the file's size now on, its bytes are this run's
console_file_start() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ follow $(uart_shown) from its size now: its new bytes into <rundir>/console.raw, its lines into <rundir>/console.txt as 'HH:MM:SS line', every 2 s   # the caller appends the console MCP's serial_read replies through tools/console_unescape.py"
        return 0
    fi
    # (imx95: the staged copy is uboot_on_exit's, the Pis' tryboot files pi4_undo's)
    CF_OFF=$(stat -c %s "$f" 2>/dev/null) || { [ "$BOARD" = imx95 ] || pi4_undo; die "BOARD_UART=file: cannot read the console file (staged image removed; no reboot)"; }
    CF_DONE=0
    : > "$RD/console.raw"
    : > "$RD/console.txt"
    meta console_capture file
    meta console_file_start "$(date '+%F %T') offset $CF_OFF"
    meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py), read from byte $CF_OFF: console.raw; console.txt derived, stamped when board.sh read it"
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        meta console_via "the farm's console connection (BOARD_CONSOLE_LOG, filled from the leased console's MCP)"
    fi
}

# console_from_file [final]: the file's bytes since the last call appended to
# console.raw, and console.raw's complete lines to console.txt ('HH:MM:SS
# line', CRs and NULs dropped, as the device reader does); final: the last
# line without its newline too
console_from_file() {
    local f size
    [ "$DRY" = 1 ] && return 0
    [ -f "$RD/console.raw" ] || return 0
    f=$(uart_file)
    size=$(stat -c %s "$f" 2>/dev/null) || return 0
    if [ "$size" -lt "$CF_OFF" ]; then
        note "the console file shrank ($CF_OFF -> $size bytes): read on from its end" >&2
        CF_OFF=$size
    fi
    if [ "$size" -gt "$CF_OFF" ]; then
        tail -c +$((CF_OFF + 1)) "$f" | head -c $((size - CF_OFF)) >> "$RD/console.raw"
        CF_OFF=$size
    fi
    CF_DONE=$(python3 -I -c '
import sys, time
raw, txt, done, final = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4] == "final"
with open(raw, "rb") as f:
    f.seek(done)
    data = f.read()
end = len(data) if final else data.rfind(b"\n") + 1
if end > 0:
    lines = data[:end].split(b"\n")
    if data[:end].endswith(b"\n"):
        lines.pop()
    stamp = time.strftime("%H:%M:%S").encode()
    with open(txt, "ab") as o:
        for l in lines:
            o.write(stamp + b" " + l.replace(b"\r", b"").replace(b"\0", b"") + b"\n")
print(done + end)
' "$RD/console.raw" "$RD/console.txt" "$CF_DONE" "${1:-}") || CF_DONE=$(stat -c %s "$RD/console.raw")
}

# console_file_whole: the pi5's console.txt holds the image's last line: no
# line of PI5_FILE_EARLY_RE in it, or PI5_FILE_LAST_RE too. With BOARD_END_RE
# set the caller's expression is the end, and its first match is whole.
console_file_whole() {
    [ -z "${BOARD_END_RE:-}" ] || return 0
    grep -aqE "$PI5_FILE_EARLY_RE" < <(plain "$RD/console.txt" 2>/dev/null) || return 0
    grep -aqE "$PI5_FILE_LAST_RE" < <(plain "$RD/console.txt" 2>/dev/null)
}

# console_file_wait T0 BOUND: the pi5's wait for the image's end in the file
# mode (run_tryboot, in place of the bridge's loop); sets the caller's ended
# as that loop does (1: end_seen).
# Why it is its own wait: the bridge's loop stops at the first line of the end
# expression and keeps TAIL_S seconds more, which on a live line is everything
# the image still prints. A console file is appended in steps, one serial_read
# reply at a time, and the next step can come later than that: the capture
# then stopped between 'glmark2: score' and the yk-record and 'glmark2: PASS'
# lines of the same image (the first GM row of
# tools/cts/log/2026-12-15-pi5-glmark2-04aaf6ba), and would between 'deqp:
# summary:' and a dEQP image's record screen. So here the wait ends when the
# image's last line is in the file (console_file_whole), whenever its step
# comes, or at BOUND seconds after T0 (RUN_BOUND), and it says which:
# meta.txt's console_file_end, and a note when the bound ended it.
console_file_wait() {
    local t0=$1 bound=$2 whole=0
    ended=0
    while :; do
        console_from_file
        if end_seen "$RD/console.txt"; then
            ended=1
            if console_file_whole; then whole=1; break; fi
        fi
        # (the file is read once more at the bound: a step that came during
        # the last sleep counts)
        [ $(($(date +%s) - t0)) -lt "$bound" ] || break
        sleep 2
    done
    if [ "$whole" = 1 ]; then
        meta console_file_end "the image's last line, $(($(date +%s) - t0)) s after the reboot"
    elif [ "$ended" = 1 ]; then
        meta console_file_end "timeout: the image's last line ($PI5_FILE_LAST_RE) not in the console file $bound s after the reboot (RUN_BOUND); what it printed after its first end line is not in the record"
        note "timeout: the image's first end line is in the console file but its last line ($PI5_FILE_LAST_RE) is not, $bound s after the reboot (RUN_BOUND): the capture ends here, cut off (boot_verdict=cut_off, never a pass), and what the image printed after that line is not in the record" >&2
    else
        meta console_file_end "timeout: no end line in the console file $bound s after the reboot (RUN_BOUND)"
        note "timeout: no end line in the console file $bound s after the reboot (RUN_BOUND): the capture ends here, cut off (boot_verdict=no_end_line, never a pass)" >&2
    fi
}

# uart_cli_set: UART_CLI and UART_TAIL, the client of BOARD_UART's bridge and
# what follows its arguments (CLI SUBCOMMAND ADDR ... TAIL)
uart_cli_set() {
    if uart_is_rfc2217; then
        UART_CLI=(python3 "$HERE/uart_rfc2217.py"); UART_TAIL=(--baud 115200)
    else
        UART_CLI=(python3 "$HERE/am62p_netboot_uart.py"); UART_TAIL=()
    fi
}
UART_CLI=(); UART_TAIL=()

# bridge_capture: the capture of BOARD_UART's bridge into console.raw and
# console.ts (tools/am62p_netboot_uart.py capture: the bridge's protocol, no
# board's); CAP its PID. The bridge holds one client; "busy" is the previous
# one, retried up to 12 times 10 s apart. Returns 1 when it never connected.
bridge_capture() {
    local try
    uart_cli_set
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) capture $(uart_shown) <rundir>/console.raw <rundir>/console.ts &   # 'busy' retried 12 x 10 s"
        return 0
    fi
    for try in $(seq 1 12); do
        # (the pi5: its errors name the bridge, so they go through scrub)
        if scrubbed || uart_is_rfc2217; then
            "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "${UART_TAIL[@]}" 2> >(scrub >&2) &
        else
            "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" &
        fi
        CAP=$!
        sleep 3
        if kill -0 "$CAP" 2>/dev/null; then return 0; fi
        wait "$CAP" 2>/dev/null
        CAP=
        note "bridge busy or unreachable (try $try of 12)" >&2
        sleep 10
    done
    return 1
}
