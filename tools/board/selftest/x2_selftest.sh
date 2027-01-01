#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# x2_selftest.sh - tools/board.sh without a board: the Armadillo-X2: kexec-dev
# dry runs, the crash route's readiness, runs against a fake board
# (X2_STOP_APPS, the record, SEL), and uboot-mmc under --dry-run and against a
# fake U-Boot environment.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: x2
# gate-row: run: no_board_env tools/board/selftest/x2_selftest.sh
#
#   tools/board/selftest/x2_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "x2_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

# the Armadillo-X2 (kexec-dev only): root logs in, so no command goes through
# sudo; the loader and the record tool are copied to the tmpfs; the record is
# LPGPR1..3 through snvs_lpgpr, LPGPR0 (U-Boot's boot count) written back as read
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 run: kexec-dev is the default backend, a DEV run, no sudo and no systemctl in any command" \
    eval 'hs "$out" | grep -q "boot kexec-dev (DEV)" && ! hs "$out" | grep -q "sudo" && ! hs "$out" | grep -q "systemctl"'
check "x2 run: both tools copied, the record cleared through snvs_lpgpr with LPGPR0 kept, the image read back" \
    eval 'hs "$out" | grep -q "scp .*/kexec_zephyr .*/snvs_lpgpr user@BOARD:/tmp/yakogl-kexec/" &&
          hs "$out" | grep -qF "snvs_lpgpr write <LPGPR0 as read> 0x00000000 0x00000000 0x00000000" &&
          hs "$out" | grep -q "sha256sum /tmp/yakogl-kexec/zephyr.bin" && ! hs "$out" | grep -q "/sys/bus/nvmem"'
out=$(SEL=0x8003 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2: SEL=0x8003 is written as w1 = 53458003 (LPGPR2)" grep -qF "write <LPGPR0 as read> 0x00000000 0x53458003 0x00000000" <<HS
$out
HS
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 run, no BOARD_UART: no probe, capture, stty or fd scan" \
    eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_UART=bridge.invalid:1 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 run, BOARD_UART host:port: probe and TCP capture before the jump, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          [ "$(hs "$out" | grep -n "capture bridge.invalid:1" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "kexec_zephyr /tmp" | cut -d: -f1)" ]'
out=$(BOARD_UART=/dev/ttyFAKE9 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 run, BOARD_UART a device: fd scan, stty and the line reader into console.txt, no bridge command" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && hs "$out" | grep -q "stty -F /dev/ttyFAKE9" &&
          hs "$out" | grep -q "read /dev/ttyFAKE9 .* into <rundir>/console.txt" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
out=$(dry x2 stage "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 stage dry run: rc 0, every step before the jump (tools, record cleared, image read back), no kexec_zephyr run" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scp .*/kexec_zephyr .*/snvs_lpgpr user@BOARD:/tmp/yakogl-kexec/" &&
          hs "$out" | grep -qF "snvs_lpgpr write <LPGPR0 as read>" && hs "$out" | grep -q "sha256sum /tmp/yakogl-kexec/zephyr.bin" &&
          ! hs "$out" | grep -q "kexec_zephyr /tmp" && ! hs "$out" | grep -q "ping lost"'
check "x2 stage dry run: the tmpfs copies removed after the read-back, one verdict=staged line" \
    eval 'hs "$out" | grep -q "rm -rf /tmp/yakogl-kexec" && [ "$(hs "$out" | grep -c "^verdict=staged ")" = 1 ] &&
          [ "$(hs "$out" | grep -n "sha256sum" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "rm -rf /tmp/yakogl-kexec" | cut -d: -f1)" ]'
out=$(dry imx8mp stage "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mp stage: rc 2 with an explanation, nothing done" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "stage is for the Armadillo-X2" && ! hs "$out" | grep -q "^DRY"'
out=$(dry x2 status 2>&1)
check "x2 status: OpenRC's runlevel and the crash window, no remoteproc" \
    eval 'hs "$out" | grep -q "rc-status -r" && hs "$out" | grep -q "kexec_crash_size" && ! hs "$out" | grep -q "remoteproc"'
check "x2 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

echo "== 2b3. the Armadillo-X2 crash route's readiness (board.sh x2_kexec_ready)"
# the same conditions in Armadillo Base OS's terms: OpenRC settled, no jump in
# progress, no container, the crash window; no M7 word, the uptime not a gate
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^x2_kexec_ready() {/,/^}/p')"
footprint=1000
check "x2 readiness: settled at uptime 12 s is ready" x2_kexec_ready settled 12.31 0 0 268435456 0
check "x2 readiness refuses: OpenRC unsettled, a jump running or loaded, a container, a small or absent crash window" \
    eval '! x2_kexec_ready unsettled 999.0 0 0 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 1 0 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 268435456 1 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 1 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 999 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 "" 0 >/dev/null &&
          [ "$(x2_kexec_ready settled 1 0 2 268435456 0)" = "something is running (containers 2)" ]'
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 kexec-dev dry run: one readiness read (rc-status, podman, the crash window), bounded under the 60 s of a board command" \
    eval '[ "$(hs "$out" | grep -c "rc-status -r")" = 1 ] && hs "$out" | grep -q "podman ps -q" && hs "$out" | grep -q "kexec_crash_size" &&
          hs "$out" | grep -q "\[ \$i -lt 20 \]"'
BO=0

echo "== 6. Armadillo-X2 runs against a fake board (an ssh that answers): X2_STOP_APPS, the X2 record line, SEL"
# The fake board keeps its state in FAKE_X2: running (the running containers'
# names), autostart (those the reboot after the jump starts again), lpgpr (the
# four SNVS words), log (every ssh command, and for each podman stop whether
# the run's meta.txt under FAKE_X2_LOGS held that container's undo line yet).
# Nothing is executed: each command is matched, as the real board would answer.
mkdir -p "$S/x2stub" "$S/x2tools"
cat > "$S/x2stub/ssh" <<'EOF'
#!/bin/sh
st=$FAKE_X2
for c; do cmd=$c; done
echo "ssh $cmd" >> "$st/log"
case $cmd in
*yakogl-board.lease*) exit 0 ;;
*'rc-status -r'*)
    if [ -e "$st/unsettled" ]; then echo unsettled; else echo settled; fi
    printf '100.0\n0\n%s\n268435456\n0\n' "$(grep -c . "$st/running")" ;;
"podman ps --format"*) cat "$st/running" ;;
"podman stop -t 5 "*)
    n=${cmd#podman stop -t 5 }
    if grep -qhx "undo=podman start $n" "$FAKE_X2_LOGS"/*/meta.txt 2>/dev/null; then w=recorded; else w=missing; fi
    echo "stop $n: undo $w before it" >> "$st/log"
    if grep -qx "UNDO: podman start $n" "$FAKE_X2_OUT" 2>/dev/null; then w=printed; else w=missing; fi
    echo "stop $n: UNDO line $w before it" >> "$st/log"
    grep -vxF "$n" "$st/running" > "$st/r.new"; mv "$st/r.new" "$st/running" ;;
"podman start "*)
    n=${cmd#podman start }
    grep -qxF "$n" "$st/running" || echo "$n" >> "$st/running" ;;
*"snvs_lpgpr write "*)
    w=${cmd#*snvs_lpgpr write }; w=${w%%;*}
    echo $w | sed 's/0x//g' > "$st/lpgpr" ;;
*/snvs_lpgpr)
    set -- $(cat "$st/lpgpr")
    printf '0x30370090: 0x%s\n0x30370094: 0x%s\n0x30370098: 0x%s\n0x3037009c: 0x%s\n' "$1" "$2" "$3" "$4" ;;
*sha256sum*) if [ -e "$st/badsha" ]; then echo "0000  zephyr.bin"; else echo "$FAKE_X2_SHA  zephyr.bin"; fi ;;
*kexec_zephyr*--crash*)
    # refuse1, refuse3: the loader refuses with that exit code, nothing jumps
    for r in 1 3; do
        [ -e "$st/refuse$r" ] || continue
        echo "refuse $r" >> "$st/log"
        echo "kexec_zephyr: the interrupt check refused: an unknown chip (fake)" >&2
        exit $r
    done
    echo "jump" >> "$st/log"; cp "$st/autostart" "$st/running"; echo fake-boot-id-2 > "$st/bootid" ;;
"uname -n") echo x2-fake.invalid ;;
*boot_id*) cat "$st/bootid" 2>/dev/null || echo fake-boot-id ;;
*/proc/uptime*) echo 30.0 ;;
esac
exit 0
EOF
printf '#!/bin/sh\necho "scp $*" >> "$FAKE_X2/log"\nexit 0\n' > "$S/x2stub/scp"
# ping: lost once (the jump), then back; never answered with the flag noping
# (a task machine that reaches the board through a forwarded ssh port)
printf '#!/bin/sh\n[ -e "$FAKE_X2/noping" ] && exit 1\n[ -e "$FAKE_X2/pinged" ] && exit 0\n: > "$FAKE_X2/pinged"\nexit 1\n' > "$S/x2stub/ping"
printf '#!/bin/sh\nexit 0\n' > "$S/x2tools/kexec_zephyr"
cp "$S/x2tools/kexec_zephyr" "$S/x2tools/snvs_lpgpr"
chmod +x "$S/x2stub/ssh" "$S/x2stub/scp" "$S/x2stub/ping" "$S/x2tools/kexec_zephyr" "$S/x2tools/snvs_lpgpr"
x2sha=$(sha256sum "$S/img/x2.bin" | cut -d' ' -f1)
# x2board RUNNING AUTOSTART [FLAG...]: a fresh fake board (names space-separated)
x2board() {
    rm -rf "$S/x2b"
    mkdir -p "$S/x2b"
    printf '%s\n' $1 | grep . > "$S/x2b/running"
    printf '%s\n' $2 | grep . > "$S/x2b/autostart"
    echo "0000000a 00000000 00000000 00000000" > "$S/x2b/lpgpr"
    shift 2
    for f in "$@"; do : > "$S/x2b/$f"; done
}
# x2run VERB NAME [VAR=VALUE...]: board.sh x2 VERB against the fake board, in its own
# log directory; X2_OUT its output, X2_RC its exit code, X2_RD the run directory
x2run() {
    local verb=$1 name=$2
    shift 2
    # the output goes to a file the fake board reads (the UNDO line before a stop)
    env BOARD_HOST=tester@x2-fake.invalid LOCK="$S/x2-$name.lock" LOCK_WAIT=0 X2_TOOLS="$S/x2tools" FAKE_X2="$S/x2b" \
        FAKE_X2_LOGS="$S/x2logs-$name" FAKE_X2_OUT="$S/x2out-$name" FAKE_X2_SHA="$x2sha" "$@" PATH="${x2stubs:-$S/x2stub}:$PATH" \
        "$B" x2 "$verb" "$S/img/x2.bin" "$S/x2logs-$name" "$name" > "$S/x2out-$name" 2>&1
    X2_RC=$?
    X2_OUT=$(cat "$S/x2out-$name")
    X2_RD=$(ls -d "$S/x2logs-$name"/*/ 2>/dev/null | head -1)
    X2_RD=${X2_RD%/}
}
# x2eval EXPR: eval EXPR, a check on the last x2run; when it fails, it leaves
# in $S/why what the run left (exit code, its output without the step lines,
# meta.txt, the fake board's command log and running list), which check prints
# under the FAIL line, so a failure on a CI runner says what it read
x2eval() {
    eval "$1" && return 0
    {
        echo "        X2_RC=$X2_RC"
        echo "        output, without the step= lines (last 15):"
        hs "$X2_OUT" | grep -v ' board.sh step=' | tail -n 15 | sed 's/^/          /'
        for f in "$X2_RD/meta.txt" "$S/x2b/log" "$S/x2b/running"; do
            echo "        $f (last 20):"
            if [ -f "$f" ]; then tail -n 20 "$f" | sed 's/^/          /'; else echo "          (none)"; fi
        done
    } > "$S/why"
    return 1
}
# line KEY=VALUE-PREFIX FILE: the first line number that starts so (0 when none)
line() { grep -n -m1 -F -- "$1" "$2" | cut -d: -f1 | grep . || echo 0; }
x2measured='board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP'

x2board slint-launcher ""
x2run run noopt
check "x2, slint-launcher running, no X2_STOP_APPS: refused rc 3 'something is running (containers 1)', kept in meta.txt" \
    x2eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "board.sh x2: something is running (containers 1)$" &&
          grep -qx "refused=something is running (containers 1)" "$X2_RD/meta.txt" && grep -qx "refused_rc=3" "$X2_RD/meta.txt"'
check "x2, no X2_STOP_APPS: no container listed, stopped or started, nothing staged, the container still running" \
    x2eval '! grep -q "podman ps --format\|podman stop\|podman start\|^scp \|^jump" "$S/x2b/log" && grep -qx slint-launcher "$S/x2b/running"'
check "x2 record: meta.txt names the Armadillo-X2 as the board measured, standing in for the Verdin iMX8MP (a refused run too)" \
    x2eval 'grep -qxF "$x2measured" "$X2_RD/meta.txt" && grep -qx "board=x2" "$X2_RD/meta.txt"'

x2board slint-launcher ""
x2run run optin X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, slint-launcher running: the undo printed, the run jumps and comes back (no refusal)" \
    x2eval 'hs "$X2_OUT" | grep -q "board.sh x2: X2_STOP_APPS: undo: podman start slint-launcher$" && grep -qx jump "$S/x2b/log" &&
          ! grep -q "^refused" "$X2_RD/meta.txt" && grep -qx "back=1" "$X2_RD/meta.txt" && grep -qxF "$x2measured" "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1: undo=podman start slint-launcher is in meta.txt before podman stop runs (the board saw it there), before app_stop" \
    x2eval 'grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" &&
          [ "$(line "undo=podman start slint-launcher" "$X2_RD/meta.txt")" -gt 0 ] &&
          [ "$(line "undo=podman start slint-launcher" "$X2_RD/meta.txt")" -lt "$(line "app_stop=slint-launcher" "$X2_RD/meta.txt")" ] &&
          grep -qx "apps_stopped=slint-launcher" "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1: list, then stop -t 5, then the readiness read again says containers=0, then staging and the jump" \
    x2eval 'l=$(line "ssh podman ps --format" "$S/x2b/log"); s=$(line "ssh podman stop -t 5 slint-launcher" "$S/x2b/log");
          j=$(line "jump" "$S/x2b/log"); c=$(line "scp " "$S/x2b/log");
          [ "$l" -gt 0 ] && [ "$l" -lt "$s" ] && [ "$s" -lt "$c" ] && [ "$c" -lt "$j" ] &&
          grep -q "^board_state=openrc settled .* containers=1 " "$X2_RD/meta.txt" &&
          grep -q "^board_state_stopped=openrc settled .* containers=0 " "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1, no autostart: after the return slint-launcher is not running, the undo runs once and is recorded" \
    x2eval '[ "$(grep -c "^ssh podman start slint-launcher$" "$S/x2b/log")" = 1 ] &&
          [ "$(line "ssh podman start slint-launcher" "$S/x2b/log")" -gt "$(line "jump" "$S/x2b/log")" ] &&
          grep -qx "app_back=slint-launcher not running after the return: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'
check "x2, X2_STOP_APPS=1: the record is redacted (no board host name), and no autostart or config command ran" \
    x2eval '! grep -rq "x2-fake.invalid" "$X2_RD" && ! grep -q "atmark\|rc-update\|rc-service\|set_autostart\|podman update" "$S/x2b/log"'

x2board slint-launcher slint-launcher
x2run run optback X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, the container autostarts: after the return it is running again, recorded, no undo run" \
    x2eval 'grep -qx "app_back=slint-launcher running again after the return" "$X2_RD/meta.txt" && ! grep -q "podman start" "$S/x2b/log"'

x2board "slint-launcher slint-home-automation" ""
x2run run opttwo X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, two containers: both undo lines recorded before the first stop, both stopped, both started after the return" \
    x2eval 'grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" && grep -qx "stop slint-home-automation: undo recorded before it" "$S/x2b/log" &&
          [ "$(line "undo=podman start slint-home-automation" "$X2_RD/meta.txt")" -lt "$(line "app_stop=slint-launcher" "$X2_RD/meta.txt")" ] &&
          [ "$(grep -c "^app_back=.* not running after the return: undo run once .* running now$" "$X2_RD/meta.txt")" = 2 ]'

x2board "" ""
x2run run optnone X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, nothing running (the board as the 11-27 probe read it): nothing listed, stopped or started; one readiness read" \
    x2eval '! grep -q "podman ps --format\|podman stop\|podman start" "$S/x2b/log" && grep -qx jump "$S/x2b/log" &&
          [ "$(grep -c "rc-status -r" "$S/x2b/log")" = 1 ] && ! grep -q "^undo=\|^app_" "$X2_RD/meta.txt"'

x2board slint-launcher "" unsettled
x2run run optunsettled X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, OpenRC unsettled: refused on that word before anything is stopped" \
    x2eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "OpenRC is .unsettled., not settled" && ! grep -q "podman ps --format\|podman stop" "$S/x2b/log" &&
          grep -qx slint-launcher "$S/x2b/running"'

x2board slint-launcher "" badsha
x2run run optbadsha X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, a refusal after the stop (the image reads back wrong): no jump, the undo runs and is recorded" \
    x2eval '[ "$X2_RC" = 3 ] && ! grep -qx jump "$S/x2b/log" && grep -q "^ssh podman start slint-launcher$" "$S/x2b/log" &&
          grep -qx "app_back=slint-launcher not running after the refusal: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -q "^refused=the staged image reads back as" "$X2_RD/meta.txt" && grep -qx slint-launcher "$S/x2b/running"'

x2board slint-launcher ""
x2run stage optstage X2_STOP_APPS=1
check "x2 stage, X2_STOP_APPS=1: stopped for the stage, started again at its end (no jump), verdict=staged" \
    x2eval '[ "$X2_RC" = 0 ] && hs "$X2_OUT" | grep -q "^verdict=staged board=x2 " && ! grep -qx jump "$S/x2b/log" &&
          grep -qx "app_back=slint-launcher not running after the stage: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'

x2board "" ""
x2run run sel SEL=4096
check "x2 run, SEL=4096 (glmark2's PERF page 0): w1 = 53451000 in LPGPR2, LPGPR0 kept, sel recorded" \
    x2eval 'grep -q "snvs_lpgpr write 0x0000000a 0x00000000 0x53451000 0x00000000" "$S/x2b/log" && grep -qx "sel=4096" "$X2_RD/meta.txt"'
for sel in 0x1000 0x1004; do
    out=$(SEL=$sel dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
    check "x2 dry run, SEL=$sel (a glmark2 PERF page): w1 = 5345${sel#0x} in LPGPR2" \
        eval 'hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x5345${sel#0x} 0x00000000"'
done
out=$(X2_STOP_APPS=1 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 dry run, X2_STOP_APPS=1: rc 0, the list and stop line before the second readiness read, the return check after the jump, the X2 record line" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "rc-status -r")" = 2 ] &&
          hs "$out" | grep -qF "undo '"'"'podman start <name>'"'"' printed and recorded first, then podman stop -t 5 <name>" &&
          hs "$out" | grep -qF "after the return: each stopped container running again" &&
          hs "$out" | grep -qF "meta.txt: board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL)"'
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 dry run without X2_STOP_APPS: no container list, stop or return check" eval '! hs "$out" | grep -q "podman ps --format\|X2_STOP_APPS"'
out=$(X2_STOP_APPS=yes dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_APPS=yes: rc 2, the two values named" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_STOP_APPS=.yes.: 1 "'

# X2_STOP_CONTAINERS: the same opt-in under the picture sessions' name
x2board slint-launcher ""
x2run run cnoopt X2_STOP_CONTAINERS=0
check "x2, X2_STOP_CONTAINERS=0, slint-launcher running: the refusal unchanged (rc 3, the same line and meta.txt), no UNDO line, nothing listed or stopped" \
    x2eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "board.sh x2: something is running (containers 1)$" &&
          grep -qx "refused=something is running (containers 1)" "$X2_RD/meta.txt" && ! hs "$X2_OUT" | grep -q "^UNDO" &&
          ! grep -q "podman ps --format\|podman stop\|podman start\|^scp \|^jump" "$S/x2b/log" && grep -qx slint-launcher "$S/x2b/running"'
x2board slint-launcher ""
x2run run conopt X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1: 'UNDO: podman start slint-launcher' printed before podman stop ran (the board read it in the output), the run jumps and comes back" \
    x2eval 'hs "$X2_OUT" | grep -qx "UNDO: podman start slint-launcher" && grep -qx "stop slint-launcher: UNDO line printed before it" "$S/x2b/log" &&
          grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" && grep -qx jump "$S/x2b/log" && grep -qx "back=1" "$X2_RD/meta.txt"'
check "x2, X2_STOP_CONTAINERS=1: only podman stop (no rm, no autostart or config command), the names in meta.txt and on the verdict line" \
    x2eval '! grep -q "podman rm\|podman update\|atmark\|rc-update\|rc-service\|tailscale\|sshd\|modprobe\|rmmod" "$S/x2b/log" &&
          grep -qx "apps_stopped=slint-launcher" "$X2_RD/meta.txt" &&
          hs "$X2_OUT" | grep -q "^board.sh x2 conopt rc=.* containers_stopped=slint-launcher"'
x2board "slint-launcher slint-home-automation" ""
x2run run contwo X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1, two containers: both UNDO lines before the first stop, the verdict line names both" \
    x2eval '[ "$(hs "$X2_OUT" | grep -n -m1 "^UNDO: podman start slint-home-automation$" | cut -d: -f1)" -gt 0 ] &&
          [ "$(grep -c "UNDO line printed before it" "$S/x2b/log")" = 2 ] &&
          hs "$X2_OUT" | grep -q " containers_stopped=slint-launcher,slint-home-automation"'
x2board "" ""
x2run run connone X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1, nothing running: no UNDO line, nothing stopped, no containers_stopped on the verdict line" \
    x2eval '! hs "$X2_OUT" | grep -q "^UNDO" && ! grep -q "podman stop" "$S/x2b/log" && ! hs "$X2_OUT" | grep -q containers_stopped'
out=$(X2_STOP_CONTAINERS=1 dry x2 run "$S/img/x2.bin" "$S/logs" x 2>&1)
rc=$?
check "x2 dry run, X2_STOP_CONTAINERS=1: rc 0, the list, then the UNDO podman start line, then the podman stop line, then the second readiness read" \
    eval 'l=$(hs "$out" | grep -n -m1 "^DRY board\\$ podman ps --format" | cut -d: -f1); u=$(hs "$out" | grep -n -m1 "^UNDO: podman start <name>" | cut -d: -f1);
          p=$(hs "$out" | grep -n -m1 "^DRY board\\$ podman stop -t 5 <name>" | cut -d: -f1);
          [ "$rc" = 0 ] && [ -n "$l" ] && [ -n "$u" ] && [ -n "$p" ] && [ "$l" -lt "$u" ] && [ "$u" -lt "$p" ] && [ "$(hs "$out" | grep -c "rc-status -r")" = 2 ]'
out=$(X2_STOP_CONTAINERS=0 dry x2 run "$S/img/x2.bin" "$S/logs" x 2>&1)
check "x2 dry run, X2_STOP_CONTAINERS=0: no container list, UNDO, stop or return check" eval '! hs "$out" | grep -q "podman ps --format\|^UNDO\|podman stop"'
out=$(X2_STOP_CONTAINERS=yes dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_CONTAINERS=yes: rc 2, the value named, no board command" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_STOP_CONTAINERS=.yes.: 1 " && ! hs "$out" | grep -q "^DRY board"'
out=$(X2_STOP_CONTAINERS=1 X2_STOP_APPS=0 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_CONTAINERS=1 with X2_STOP_APPS=0: rc 2, both named, no board command" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "differ: set one" && ! hs "$out" | grep -q "^DRY board"'

# the lease off the eMMC: /tmp on the x2 (its /var/tmp is the eMMC), /var/tmp elsewhere unchanged
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 dry run: the lease is /tmp/yakogl-board.lease (the tmpfs), never /var/tmp (the X2's eMMC)" \
    x2eval 'hs "$out" | grep -q "take /tmp/yakogl-board.lease" && ! hs "$out" | grep -q "/var/tmp"'
out=$(dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp dry run: the lease stays /var/tmp/yakogl-board.lease" grep -q "take /var/tmp/yakogl-board.lease" <<HS
$out
HS
x2board "" ""
x2run run leasetmp
check "x2 run on the fake board: every lease command names /tmp/yakogl-board.lease, none /var/tmp" \
    eval 'grep -q "^ssh .*/tmp/yakogl-board.lease" "$S/x2b/log" && ! grep -q "/var/tmp" "$S/x2b/log"'

# the loader's refusal (exit 1 or 3): verdict=refused at once with its message, no wait, no not_back
for r in 1 3; do
    x2board "" "" "refuse$r"
    s0=$(date +%s)
    x2run run "refused$r"
    s1=$(date +%s)
    check "x2, the loader exits $r: rc 3 within seconds (no 1500 s wait), verdict=refused with the loader's message, no not_back" \
        eval '[ "$X2_RC" = 3 ] && [ $((s1 - s0)) -lt 60 ] && grep -qx "refuse '"$r"'" "$S/x2b/log" && ! grep -qx jump "$S/x2b/log" &&
              hs "$X2_OUT" | grep -q "rc=3 verdict=refused " && ! hs "$X2_OUT" | grep -q "not_back" &&
              hs "$X2_OUT" | grep -q "kexec_zephyr refused (exit '"$r"'): kexec_zephyr: the interrupt check refused: an unknown chip (fake)"'
    check "x2, the loader exits $r: meta.txt keeps refused_rc=3, the loader's message, jump=refused, no t_reboot and no back; tally says refused" \
        eval 'grep -qx "refused_rc=3" "$X2_RD/meta.txt" && grep -qx "jump=refused (exit '"$r"')" "$X2_RD/meta.txt" &&
              grep -q "^refused=kexec_zephyr refused (exit '"$r"'): kexec_zephyr: the interrupt check refused" "$X2_RD/meta.txt" &&
              ! grep -q "^t_reboot=\|^back=\|^rc_cycle=" "$X2_RD/meta.txt" &&
              { t=$("$B" x2 tally "$X2_RD" 2>&1); hs "$t" | grep -q "rc=3 verdict=refused "; }'
done
x2board slint-launcher "" refuse1
x2run run refusedapps X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, the loader refuses: the stopped container is started again (the refusal's undo)" \
    x2eval '[ "$X2_RC" = 3 ] && grep -q "^app_back=slint-launcher not running after the refusal: undo run once" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'

# no ping from this machine (a forwarded ssh port): the ssh reply with a new boot_id is the return
x2board "" "" noping
x2run run noping
check "x2, the board never answers ping: back through ssh (a new boot_id), the timeline says ping n/a, verdict not not_back" \
    x2eval 'grep -qx jump "$S/x2b/log" && grep -qx "back=1" "$X2_RD/meta.txt" && ! grep -q "^rc_cycle=" "$X2_RD/meta.txt" &&
          grep -q "^timeline=jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back [0-9]*s, route --crash$" "$X2_RD/meta.txt" &&
          ! hs "$X2_OUT" | grep -q "not_back"'
x2board "" ""
x2run run pingok
check "x2, ping lost once and answering again at the ssh return: the timeline as before (ping lost, ping back, ssh back), no ping n/a" \
    x2eval 'grep -q "^timeline=jump 0s, ping lost [0-9]*s, ping back [0-9]*s, ssh back [0-9]*s, route --crash$" "$X2_RD/meta.txt"'
check "x2 dry runs here: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

# BOARD_UART's console asked for: a fake bridge (its port in bridge-<mode>.port)
# that is free (a quiet held connection), busy (every client), or taken (free
# for the probe, busy from the next client on)
cat > "$S/x2bridge.py" <<'EOF'
import socket, sys
mode, portfile = sys.argv[1], sys.argv[2]
srv = socket.socket()
srv.bind(("127.0.0.1", 0))
srv.listen(8)
with open(portfile, "w") as f:
    f.write("%d\n" % srv.getsockname()[1])
held, n = [], 0
while True:
    c = srv.accept()[0]
    n += 1
    if mode == "busy" or (mode == "taken" and n > 1):
        c.sendall(b"busy: another client is connected\r\n")
        c.close()
    else:
        held.append(c)
EOF
bridges=
for m in free busy taken; do
    timeout 600 python3 -I "$S/x2bridge.py" "$m" "$S/bridge-$m.port" &
    bridges="$bridges $!"
    i=0; while [ ! -s "$S/bridge-$m.port" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
done
# x2refused PORT: refused on the console, no jump, no address or port said
x2refused() {
    [ "$X2_RC" = 3 ] && ! grep -q "kexec_zephyr .*--crash\|^jump" "$S/x2b/log" &&
        hs "$X2_OUT" | grep -q "^verdict-console=unavailable board=x2 why=.*: refused before the jump" &&
        hs "$X2_OUT" | grep -q "A serial tool may hold the bridge.*give the console lease back and take it again" &&
        ! hs "$X2_OUT" | grep -qF -e 127.0.0.1 -e ":$1"
}
port=$(cat "$S/bridge-busy.port")
x2board "" ""
x2run run uartbusy BOARD_UART="127.0.0.1:$port" X2_CONSOLE_WAIT=0
check "x2, BOARD_UART's bridge busy: refused rc 3 before the jump, nothing run on the board, no address or port" \
    x2eval 'x2refused "$port" && hs "$X2_OUT" | grep -q "the bridge is busy" && [ ! -s "$S/x2b/log" ]'
# (bridge_capture's 10 s between its tries skipped: the stub shortens only that)
mkdir -p "$S/x2nowait"
printf '#!/bin/sh\n[ "$1" = 10 ] && exit 0\nPATH=/usr/bin:/bin exec sleep "$@"\n' > "$S/x2nowait/sleep"
cp "$S/x2stub/ssh" "$S/x2stub/scp" "$S/x2stub/ping" "$S/x2nowait/"
chmod +x "$S/x2nowait/sleep"
port=$(cat "$S/bridge-taken.port")
x2board slint-launcher ""
x2stubs=$S/x2nowait
x2run run uarttaken BOARD_UART="127.0.0.1:$port" X2_STOP_APPS=1
x2stubs=$S/x2stub
check "x2, the bridge taken after the probe: refused rc 3 before the jump, refused_rc in meta.txt, the stopped container started again, no address or port" \
    x2eval 'x2refused "$port" && grep -qx "refused_rc=3" "$X2_RD/meta.txt" && ! grep -q "^t_reboot=" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'
port=$(cat "$S/bridge-free.port")
x2board "" ""
x2run run uartfree BOARD_UART="127.0.0.1:$port"
check "x2, BOARD_UART's bridge free: captured and jumped as before, no refusal" \
    x2eval 'grep -qx jump "$S/x2b/log" && grep -qx "console=serial bridge: console.raw, console.ts; console.txt derived" "$X2_RD/meta.txt" &&
          ! hs "$X2_OUT" | grep -q "verdict-console\|refused before"'
: > "$S/x2clog"
port=$(cat "$S/bridge-busy.port")
x2board "" ""
x2run run uartlog BOARD_UART="127.0.0.1:$port" X2_CONSOLE_WAIT=0 X2_CONSOLE_LOG="$S/x2clog"
check "x2, the bridge busy and X2_CONSOLE_LOG set: that file is the console, the run jumps" \
    x2eval 'grep -qx jump "$S/x2b/log" && grep -q "^console=X2_CONSOLE_LOG: " "$X2_RD/meta.txt" && ! hs "$X2_OUT" | grep -q "verdict-console"'
x2board "" ""
x2run run uartnone
check "x2, no BOARD_UART on the fake board: jumped without a console, as before" \
    x2eval 'grep -qx jump "$S/x2b/log" && ! hs "$X2_OUT" | grep -q "verdict-console"'
# shellcheck disable=SC2086  # the PIDs
kill $bridges 2>/dev/null

echo "== 8. Armadillo-X2 from U-Boot (BOARD_BOOT=uboot-mmc) under --dry-run"
# its own stubs: any of them running is a failure of --dry-run
mkdir -p "$S/x2u/stub"
for c in ssh scp curl ping fuser flock stty sudo kexec; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/x2u/touched"\nexit 99\n' "$c" "$S" > "$S/x2u/stub/$c"
    chmod +x "$S/x2u/stub/$c"
done
x2u() { PATH="$S/x2u/stub:$PATH" BOARD_BOOT=uboot-mmc "$B" --dry-run x2 "$@"; }
# x2u_before OUT A B: the first line matching A comes before the first matching B
x2u_before() {
    local a b
    a=$(hs "$1" | grep -nE -- "$2" | head -1 | cut -d: -f1)
    b=$(hs "$1" | grep -nE -- "$3" | head -1 | cut -d: -f1)
    [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]
}
# what changes the board: a directory or a copy, the record's write, an env write, the reboot
# (the host's own run directory is not the board's)
x2u_change='^DRY board\$ .*(mkdir |snvs_lpgpr write|fw_setenv|cat > |reboot)|^DRY host\$ .*scp '
out=$(x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc probe: rc 0, the env backup (fw_printenv into the run directory) and the UNDO of the arm before any change" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board\$ fw_printenv$" && hs "$out" | grep -q "^BACKUP: .*/env-before.txt$" &&
          x2u_before "$out" "^BACKUP: " "$x2u_change" &&
          x2u_before "$out" "^UNDO: fw_setenv yako_once; fw_setenv yako_src; fw_setenv yako_file$" "$x2u_change"'
check "x2 uboot-mmc probe: refuses unless upgrade_available is 0 and reads /etc/fw_env.config, both before the backup" \
    eval 'x2u_before "$out" "fw_printenv -n upgrade_available" "^BACKUP: " && x2u_before "$out" "cat /etc/fw_env.config" "^BACKUP: "'
check "x2 uboot-mmc probe: armed (yako_once=probe-...), nothing staged, ABOS's reboot, no sudo and no systemctl" \
    eval 'hs "$out" | grep -q "^    yako_once=probe-" && ! hs "$out" | grep -q "cat > " && hs "$out" | grep -q "^DRY board\$ sync; reboot$" &&
          ! hs "$out" | grep -q "sudo\|systemctl"'
mkimg "$S/img/x2-below.bin" $((0x10000000 - 4096)) 'gc_wdog_arm: armed'
out=$(x2u run "$S/img/x2.bin" "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc run: rc 0, the hook loads it with 'load mmc 2:5 0x60000000 /tmp/yakogl/<file>' and starts it with go 0x60000000" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qE "U-Boot at the next boot: if load mmc 2:5 0x60000000 /tmp/yakogl/once-x2-[0-9a-f]{16}-[0-9]+\.bin; then echo yakogl-netboot: go 0x60000000; dcache off; icache off; go 0x60000000; fi"'
check "x2 uboot-mmc run: staged in /var/tmp/yakogl (findmnt: /dev/mmcblk2p5, FSROOT /tmp), read back, armed with the file as U-Boot names it, removed after" \
    eval 'hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T /var/tmp/yakogl" && hs "$out" | grep -q "cat > /var/tmp/yakogl/once-x2-.*\.bin\.part" &&
          hs "$out" | grep -q "drop_caches.*sha256sum /var/tmp/yakogl/once-x2-" && hs "$out" | grep -q "^    yako_src=mmc$" &&
          hs "$out" | grep -q "^    yako_file=/tmp/yakogl/once-x2-.*\.bin$" && hs "$out" | grep -q "^DRY board\$ rm -f /var/tmp/yakogl/once-x2-"'
check "x2 uboot-mmc run: the backup and the UNDO lines (env and staged file) before any change; the record through snvs_lpgpr, LPGPR0 kept; a row" \
    eval 'x2u_before "$out" "^BACKUP: " "$x2u_change" && x2u_before "$out" "^UNDO: fw_setenv yako_once" "$x2u_change" &&
          x2u_before "$out" "^UNDO: rm -f /var/tmp/yakogl/once-x2-" "$x2u_change" &&
          hs "$out" | grep -q "snvs_lpgpr write <LPGPR0 as read>" && hs "$out" | grep -q "boot uboot-mmc (row)" && ! hs "$out" | grep -q "sudo\|systemctl\|kexec_zephyr"'
out=$(x2u run "$S/img/nomarker.bin" "$S/x2u/logs" 2>&1; echo "rc=$?"; NETBOOT_NO_WATCHDOG=1 x2u run "$S/img/nomarker.bin" "$S/x2u/logs" 2>&1; echo "rc=$?")
check "x2 uboot-mmc run of an image without gc_wdog_arm: rc 3, REFUSED, NETBOOT_NO_WATCHDOG=1 too, no board command" \
    eval '[ "$(hs "$out" | grep -c "^rc=3$")" = 2 ] && [ "$(hs "$out" | grep -c "REFUSED: .*gc_wdog_arm: armed")" = 2 ] && ! hs "$out" | grep -q "^DRY board"'
mkimg "$S/img/x2-end.bin" $((0x10000000)) 'gc_wdog_arm: armed'
out=$(x2u run "$S/img/x2-end.bin" "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc run of an image ending at 0x70000000: rc 3, REFUSED, no board command" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*ends at 0x70000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(x2u run "$S/img/x2-below.bin" "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc run of an image ending 4 KiB below 0x70000000: rc 0" [ $? = 0 ]
out=$(x2u install 2>&1)
check "x2 uboot-mmc install: yako_mmc is 'load mmc 2:5', yako_addr 0x60000000; the UNDO of every variable (bootcmd as read, never a bare removal) before the write" \
    eval 'hs "$out" | grep -qF "    yako_mmc=if load mmc 2:5 \${yako_addr} \${yako_file}; then echo yakogl-netboot: go \${yako_addr}; dcache off; icache off; go \${yako_addr}; fi" &&
          hs "$out" | grep -q "^    yako_addr=0x60000000$" && x2u_before "$out" "^UNDO: " "fw_setenv -s" &&
          hs "$out" | grep "^UNDO: " | grep -qF "fw_setenv bootcmd '"'"'<the bootcmd read from the board>'"'"'" &&
          hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_hook" && ! hs "$out" | grep -q "sudo"'
x2u_hook=$(hs "$out" | sed -n 's/^    yako_hook=//p')
x2u_dflt=$(hs "$out" | sed -n 's/^    yako_dflt=//p')
check "x2 uboot-mmc install: the one-shot and the default act only while upgrade_available is 0; every saveenv of the hook's own boots follows setenv bootcount" \
    eval 'hs "$x2u_hook" | grep -qF "setenv yako_once; if test \"\${upgrade_available}\" = 0; then setenv bootcount; if saveenv; then echo yakogl-netboot: cleared; run yako_\${yako_src};" &&
          hs "$x2u_hook" | grep -qF "else echo yakogl-netboot: upgrade pending, booting Linux; saveenv; fi;" &&
          hs "$x2u_hook" | grep -qF "if test -n \"\${yako_default}\"; then if test \"\${upgrade_available}\" = 0; then run yako_dflt; fi; fi" &&
          [ "$(hs "$x2u_dflt" | grep -o "saveenv;" | wc -l)" = 2 ] && [ "$(hs "$x2u_dflt" | grep -o "setenv bootcount; [a-z ]*saveenv" | wc -l)" = 2 ] &&
          ! hs "$out" | grep -q "altbootcmd\|bootlimit\|upgrade_available=\|partconf\|mmcblk2boot\|0x30370090"'
out=$(x2u nodefault 2>&1)
rc=$?
check "x2 uboot-mmc nodefault: rc 0, its UNDO first, yako_default and its count removed in one write and read back, default.bin removed from /var/tmp/yakogl" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "^UNDO: fw_setenv yako_default; fw_setenv yako_default_left$" "fw_setenv -s" &&
          hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=$" && hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default_left=$" &&
          hs "$out" | grep -q "fw_printenv -n yako_default" && hs "$out" | grep -q "^DRY board\$ rm -f /var/tmp/yakogl/default.bin$" && ! hs "$out" | grep -q "sudo"'
out=$(x2u default "$S/img/x2.bin" 2 2>&1)
rc=$?
check "x2 uboot-mmc default 2: rc 0, backup and UNDO before any change, staged as /var/tmp/yakogl/default.bin, yako_default=/tmp/yakogl/default.bin and its count in one write, no reboot" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "^BACKUP: .*/env-before-default-" "$x2u_change" &&
          x2u_before "$out" "^UNDO: fw_setenv yako_default; fw_setenv yako_default_left$" "$x2u_change" &&
          hs "$out" | grep -q "cat > /var/tmp/yakogl/default.bin.part" &&
          hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=/tmp/yakogl/default.bin$" &&
          hs "$out" | grep -A3 "fw_setenv -s" | grep -q "^    yako_default_left=2$" && ! hs "$out" | grep -q "^DRY board.*reboot\|sudo"'
out=$(BOARD_PERSON_PRESENT=1 x2u default "$S/img/x2.bin" forever 2>&1)
rc=$?
check "x2 uboot-mmc default forever: rc 2 even with a person (no remote power control), nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(x2u stage "$S/img/x2.bin" "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc stage: rc 2 (the crash route's verb)" [ $? = 2 ]
out=$(TREE_IMAGE=$S/img/x2.bin x2u tree "$S/am.txt" "$S/x2u/tree" 2>&1)
rc=$?
check "x2 uboot-mmc tree (one image, selector): rc 0, each row a U-Boot one-shot with its selector in LPGPR2, the final line names tally" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^DRY board\$ sync; reboot$")" = 2 ] &&
          hs "$out" | grep -q "0x00000000 0x53450000 0x00000000" && hs "$out" | grep -q "0x00000000 0x53450001 0x00000000" &&
          hs "$out" | tail -1 | grep -q "tally" && ! hs "$out" | grep -q "kexec_zephyr\|sudo"'
out=$(x2u status 2>&1)
check "x2 uboot-mmc status: the hook's variables and the staging directory's mount" \
    eval 'hs "$out" | grep -q "fw_printenv bootcmd bootdelay yako_hook" && hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T /var/tmp"'
out=$(X2_KEEP_KEY=1 x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc probe, X2_KEEP_KEY=1: rc 0, the lease key compared and persisted, its UNDO first, all before the arm's write and the reboot" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "grep -cvxF -f /live/rootfs/root/.ssh/authorized_keys /root/.ssh/authorized_keys" "^UNDO \(board, as root\): " &&
          x2u_before "$out" "^UNDO \(board, as root\): " "persist_file /root/.ssh/authorized_keys && cmp" &&
          x2u_before "$out" "persist_file /root/.ssh/authorized_keys && cmp" "fw_setenv -s" &&
          x2u_before "$out" "persist_file /root/.ssh/authorized_keys && cmp" "^DRY board. sync; reboot$"'
out=$(x2u probe "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc probe without X2_KEEP_KEY: nothing persisted" eval '! hs "$out" | grep -q "persist_file"'
out=$(X2_KEEP_KEY=yes x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc X2_KEEP_KEY=yes: rc 2, nothing done" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_KEEP_KEY=" && ! hs "$out" | grep -q "^DRY"'
check "x2 uboot-mmc dry runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/x2u/logs" ] && [ ! -e "$S/x2u/tree" ] && [ ! -s "$S/x2u/touched" ]'

# ABOS's fw_printenv (libubootenv) prints "Environment OK, copy N" on stdout
# before the values, -n included: a fake board (ssh runs the command here
# under bash, fw_printenv and fw_setenv keep the env in a file) with an
# installed hook of another version, then a real uninstall. bootcmd must come
# back as it was, and no UNDO line or written value may carry that line.
mkdir -p "$S/x2f/stub" "$S/x2f/board"
cat > "$S/x2f/stub/ssh" <<'EOF'
#!/bin/bash
PATH="$X2F/board:$PATH" exec bash -c "${*: -1}"
EOF
cat > "$S/x2f/board/fw_printenv" <<'EOF'
#!/bin/bash
echo "Environment OK, copy 1"
if [ "${1:-}" = -n ]; then sed -n "s/^$2=//p" "$X2F/env"; echo; exit 0; fi
cat "$X2F/env"
EOF
cat > "$S/x2f/board/fw_setenv" <<'EOF'
#!/bin/bash
[ "$1" = -s ] || exit 9
cat "$2" >> "$X2F/written"
while IFS= read -r l; do
    n=${l%%=*}
    grep -v "^$n=" "$X2F/env" > "$X2F/env.new"; mv "$X2F/env.new" "$X2F/env"
    [ -n "${l#*=}" ] && printf '%s\n' "$l" >> "$X2F/env"
done < "$2"
exit 0
EOF
chmod +x "$S/x2f/stub/ssh" "$S/x2f/board/fw_printenv" "$S/x2f/board/fw_setenv"
# shellcheck disable=SC2016  # U-Boot's ${...}
printf '%s\n' 'bootcmd=run yako_hook; mmc dev ${mmcdev}; run rollback;' 'yako_bootcmd_prev=mmc dev ${mmcdev}; run rollback;' \
    'yako_hook=an older hook' 'upgrade_available=0' > "$S/x2f/env"
out=$(X2F="$S/x2f" PATH="$S/x2f/stub:$PATH" BOARD_HOST=tester@x2-fake.invalid BOARD_BOOT=uboot-mmc "$B" x2 uninstall 2>&1)
rc=$?
# shellcheck disable=SC2016
check "x2 uboot-mmc uninstall, fw_printenv saying 'Environment OK': rc 0, bootcmd back as it was, nothing written or printed with that line" \
    eval '[ "$rc" = 0 ] && grep -qxF '\''bootcmd=mmc dev ${mmcdev}; run rollback;'\'' "$S/x2f/env" && ! grep -q "yako_" "$S/x2f/env" &&
          ! grep -q "Environment OK" "$S/x2f/written" && hs "$out" | grep -q "^UNDO: " && ! hs "$out" | grep "^UNDO: " | grep -q "Environment OK"'

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
