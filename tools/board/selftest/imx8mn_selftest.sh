#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# imx8mn_selftest.sh - tools/board.sh without a board: the i.MX 8M Nano EVK
# (tools/board/imx8mn.sh), its console route under --dry-run, its console
# driver's allow-list and scan, and runs against a fake console that replays
# the board's recorded transcript (the U-Boot and Linux lines of the survey,
# docs/notes/pre-study-imx8mn-evk.md) and receives the image by YMODEM; the
# same on the jog boot chain the board has since 2026-12-28 (its console:
# tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/console.txt);
# NXP's Linux asked for while /boot.scr is armed, whose image must not start
# (section 3d);
# run --staged, the image read from the eMMC, with and without the table's
# selector (section 3c);
# stage's segments (tools/board/console_xfer.py) received by a real shell, one of
# them damaged on the way (section 4);
# and the tree verb on a fake 29-entry console (section 8): the table staged
# once, boot.scr's boots played from the partition, the console split per entry;
# and tree --jog (section 9): the jog chain, whose fake board is power-cycled when
# the runner's line asks for it, each cycle with the outcome the case names.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: imx8mn
# gate-row: run: no_board_env tools/board/selftest/imx8mn_selftest.sh
#
#   tools/board/selftest/imx8mn_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "imx8mn_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"
# every check here runs in the POSIX pass (no BO region): under sh the bash
# pass would only repeat the fake board's runs without counting them
if [ "$MODE" = bash ]; then part_end; exit 0; fi

mkimg "$S/img/imx8mn.bin" 4194304 'board: watchdog armed'
mkimg "$S/img/imx8mn-nowd.bin" 4194304 'nothing arms here'
mkimg "$S/img/imx8mn-huge.bin" $((256 * 1024 * 1024 + 4096)) 'board: watchdog armed'
# one image per kind: the end line's text is among the image's strings
for k in 'glmark2: score %s' 'deqp: summary: %s' 'gl_test: all: %s'; do
    kn=$(printf '%s' "$k" | sed 's/:.*//')
    cp "$S/img/imx8mn.bin" "$S/img/imx8mn-$kn.bin"
    printf "$k\\0" x >> "$S/img/imx8mn-$kn.bin"
done
# imx8mn.bin's CRC-32 and size (IX: as the crc32 line has it)
IC=$(python3 -I -c 'import zlib, sys; print("%08x" % (zlib.crc32(open(sys.argv[1], "rb").read()) & 0xffffffff))' "$S/img/imx8mn.bin")
IZ=$(($(wc -c < "$S/img/imx8mn.bin"))); IX=$(printf '0x%x' "$IZ")
# the console driver alone (its check, lines and scan modes open nothing)
drv() { IMX8MN_TOOLS_DIR=$HERE python3 -I -c "$(sed -n "/^read -r -d '' IMX8MN_PY <<'PY'/,/^PY\$/p" "$HERE/board/imx8mn.sh" | sed '1d;$d')" "$@"; }

echo "== 1. the dry runs: the steps printed, nothing run, nothing written"
# the end line and its bound belong to the image's kind; IMX8MN_WAIT (the
# autoboot line's wait) decides none of them, RUN_BOUND overrides explicitly
for k in glmark2 deqp gl_test; do
    eval "o_$k=\$(IMX8MN_WAIT=7 dry imx8mn run \"\$S/img/imx8mn-$k.bin\" \"\$S/logs\" 2>&1)"
done
o_other=$(IMX8MN_WAIT=7 dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
o_ovr=$(RUN_BOUND=33 dry imx8mn run "$S/img/imx8mn-glmark2.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run: each image kind waits for its own end line with its own bound, not IMX8MN_WAIT's" \
    eval 'hs "$o_glmark2" | grep -q "end line (glmark2: score .*<= 800 s (glmark2)" && hs "$o_deqp" | grep -q "end line (deqp: summary: .*<= 720 s (deqp)" &&
          hs "$o_gl_test" | grep -q "end line (gl_test: .*(gl_test)" && hs "$o_other" | grep -q "none for kind other" &&
          [ "$(hs "$o_glmark2" | grep -c "<= 7 s (")" = 0 ]'
# one dEQP boot runs one entry, and the image's watchdog ends it at
# GC_BOARD_WDOG_SECONDS + 60 s: the bound is that and 60 s of margin
check "imx8mn run --dry-run: the dEQP bound is the deqp conf's WDOG_SECONDS + 60 s of WDOG1 + 60 s of margin" \
    eval 'w=$(sed -n "s/^CONFIG_GC_BOARD_WDOG_SECONDS=//p" "$HERE/../driver/samples/zephyr/deqp/boards/armadillo_x2_mimx8ml8_a53.conf");
          [ -n "$w" ] && hs "$o_deqp" | grep -q "<= $((w + 60 + 60)) s (deqp)"'
check "imx8mn run --dry-run: RUN_BOUND overrides the kind's bound explicitly" eval 'hs "$o_ovr" | grep -q "<= 33 s (glmark2)"'

out=$(dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run --dry-run: rc 0, the uboot-loady backend (a row), the console driver's session, no ssh" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "boot uboot-loady (row)" && hs "$out" | grep -q "session run <BOARD_UART> <rundir>/console.raw" &&
          ! hs "$out" | grep -q "^DRY board"'
check "imx8mn run --dry-run: the typed lines in order: loady, crc32 of the file's size, dcache off, icache off, go at the window" \
    eval 'l=$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|");
          [ "$l" = "loady 0x60000000|crc32 0x60000000 0x$(printf %x "$(wc -c < "$S/img/imx8mn.bin")")   (must answer ==> $(python3 -c "import zlib,sys; print(\"%08x\" % (zlib.crc32(open(sys.argv[1],\"rb\").read()) & 0xffffffff))" "$S/img/imx8mn.bin"))|dcache off|icache off|go 0x60000000|fatls mmc 2:1   (instead of the go, when the size or the CRC-32 is not the host'"'"'s)|printenv linux_bootcmd   (no /boot.scr there)|run linux_bootcmd   (when it shows the variable)|boot   (when it does not)|printenv bsp_bootcmd   (/boot.scr there: Linux without the scan that runs it)|run sr_ir_v2_cmd   (then)|run bsp_bootcmd   (then)|" ]'
check "imx8mn run --dry-run: no saveenv or setenv anywhere, the address never shown, nothing written on the host, no stub ran" \
    eval '! hs "$out" | grep -qE "^    typed: .*(saveenv|setenv)" && [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART=bridge.invalid:4321 dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run with BOARD_UART set: the address is printed as <BOARD_UART> only" \
    eval '! hs "$out" | grep -q "bridge.invalid" && hs "$out" | grep -q "<BOARD_UART>"'
out=$(IMX8MN_FROM=power dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run IMX8MN_FROM=power: keys from before U-Boot SPL of the session's power cycle, never a CR, only what follows SPL judged" \
    eval 'hs "$out" | grep -q -- "--from power" && hs "$out" | grep -q "from before U-Boot SPL (<= 300 s)" && hs "$out" | grep -q "only what comes from U-Boot SPL on is judged" && hs "$out" | grep -q "never a CR" && hs "$out" | grep -q "power_cycle"'
# run --staged: the same run, the image from the eMMC; --selector N the table's entry
out=$(dry imx8mn run --staged --selector 3 "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run --staged --selector 3 --dry-run: rc 0, the exact U-Boot lines in order: fatload of the staged file, crc32, the selector's two words written then read, dcache off, icache off, go; nothing written" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | sed -n "s/^    typed: //p" | sed "/^fatls/,\$d")" = "fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin   (must answer $IZ bytes read)
crc32 0x60000000 $IX   (must answer ==> $IC)
mw.l 0x30370094 0
mw.l 0x30370098 0x53450003
md.l 0x30370094 1   (must answer 00000000)
md.l 0x30370098 1   (must answer 53450003)
dcache off
icache off
go 0x60000000" ] && ! hs "$out" | grep -q "YMODEM\|typed: loady" && [ ! -e "$S/logs" ] && untouched || { echo "$out" > "$S/why"; false; }'
out=$(dry imx8mn run --staged "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run --staged --dry-run without --selector: fatload, crc32, the caches and go, no mw.l or md.l" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | sed -n "s/^    typed: \([a-z0-9.]*\).*/\1/p" | tr "\n" " ")" = "fatload crc32 dcache icache go fatls printenv run boot printenv run run " ]'
for a in "0 0x53450000" "98 0x53450062"; do
    out=$(dry imx8mn run --staged --selector ${a% *} "$S/img/imx8mn.bin" "$S/logs" 2>&1)
    hs "$out" | grep -qx "    typed: mw.l 0x30370098 ${a#* }" || echo "selector $a: $out" >> "$S/badsel"
done
for a in "--staged --selector 99" "--staged --selector 07" "--staged --selector x" "--staged --selector -1" "--selector 3" "--selector 3 --staged"; do
    out=$(dry imx8mn run $a "$S/img/imx8mn.bin" "$S/logs" 2>&1)
    rc=$?
    [ "$rc" = 2 ] && ! hs "$out" | grep -q "typed: " || echo "run $a: rc $rc: $out" >> "$S/badsel"
done
check "imx8mn run --staged --selector: 0 to 98 taken; 99, 07, x, -1 and a --selector without --staged before it refused with rc 2" \
    eval '[ ! -e "$S/badsel" ] || { cat "$S/badsel" > "$S/why"; false; }'
out=$(dry imx8mn run --staged "$S/img/imx8mn-nowd.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run --staged: an image without the watchdog marker refused as by run (rc 3)" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*board: watchdog armed"'
out=$(dry imx8mn probe "$S/logs" 2>&1)
rc=$?
check "imx8mn probe --dry-run: rc 0, the read-only reads then the way to Linux, nothing written" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|")" = "version|bdinfo|printenv|mmc list|mmc dev 2|mmc part|fatls mmc 2:1|printenv linux_bootcmd   (no /boot.scr there)|run linux_bootcmd   (when it shows the variable)|boot   (when it does not)|printenv bsp_bootcmd   (/boot.scr there: Linux without the scan that runs it)|run sr_ir_v2_cmd   (then)|run bsp_bootcmd   (then)|" ] &&
          [ ! -e "$S/logs" ] && untouched'
out=$(dry imx8mn status 2>&1)
rc=$?
check "imx8mn status --dry-run: rc 0, the console's state read, nothing else" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "status <BOARD_UART>" && untouched'
for f in linux power; do
    out=$(unset BOARD_UART IMX8MN_UART; IMX8MN_FROM=$f dry imx8mn linux 2>&1)
    rc=$?
    [ "$rc" = 0 ] && hs "$out" | grep -q "linux <BOARD_UART> --from $f" && hs "$out" | grep -q "login of NXP's Linux" &&
        [ "$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|")" = "fatls mmc 2:1|printenv linux_bootcmd   (no /boot.scr there)|run linux_bootcmd   (when it shows the variable)|boot   (when it does not)|printenv bsp_bootcmd   (/boot.scr there: Linux without the scan that runs it)|run sr_ir_v2_cmd   (then)|run bsp_bootcmd   (then)|" ] ||
        echo "from $f: rc $rc: $out" >> "$S/badlinux"
done
check "imx8mn linux --dry-run without BOARD_UART, from linux and from power: rc 0, its steps printed, nothing run" \
    eval '[ ! -e "$S/badlinux" ] && untouched || { cat "$S/badlinux" > "$S/why"; false; }'
out=$(dry imx8mn linux now 2>&1)
rc=$?
check "imx8mn linux takes no argument (rc 2)" eval '[ "$rc" = 2 ]'
for v in install uninstall default nodefault gm; do
    out=$(dry imx8mn $v x y 2>&1)
    rc=$?
    [ "$rc" = 2 ] && hs "$out" | grep -q "'$v' is refused" || { echo "imx8mn $v: rc $rc: $out" >> "$S/why"; echo bad >> "$S/badverb"; }
done
check "imx8mn: install, uninstall, default, nodefault, gm refused with rc 2" eval '[ ! -e "$S/badverb" ]'
out=$(BOARD_BOOT=uboot-mmc dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn: BOARD_BOOT other than uboot-loady refused (rc 2)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "not one of: uboot-loady"'
out=$(dry imx8mn run "$S/img/imx8mn-nowd.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run: an image without the watchdog marker refused (rc 3)" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*board: watchdog armed"'
out=$(dry imx8mn run "$S/img/imx8mn-huge.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run: an image beyond the 0x60000000..0x70000000 window refused (rc 3)" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit 0x60000000..0x70000000"'
out=$(PATH="$S/stub:$PATH" "$B" imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run without BOARD_UART: rc 2, nothing written" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "no console: set BOARD_UART" && [ ! -e "$S/logs" ]'
out=$(BOARD_UART=file:$S/con PATH="$S/stub:$PATH" "$B" imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run with BOARD_UART=file: rc 2 (YMODEM needs the line), nothing written" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "file: is not taken" && [ ! -e "$S/logs" ] && [ ! -e "$S/con" ]'
check "imx8mn facts: the window and the marker" eval '[ "$("$B" imx8mn facts YAKO_ADDR LOAD_END MARKER | tr "\n" " ")" = "YAKO_ADDR=0x60000000 LOAD_END=0x70000000 MARKER=board: watchdog armed " ]'

echo "== 2. the console driver: the allow-list and the scan"
check "driver check: the reads, loady, crc32, the caches, go, boot, the linux_bootcmd lines and those of the way to Linux past /boot.scr may be typed" \
    drv check "version" "bdinfo" "printenv" "mmc list" "mmc dev 2" "mmc part" "loady 0x60000000" "crc32 0x60000000 0x43a" "dcache off" "icache off" "go 0x60000000" "boot" "printenv linux_bootcmd" "run linux_bootcmd" "fatls mmc 2:1" "printenv bsp_bootcmd" "run sr_ir_v2_cmd" "run bsp_bootcmd"
check "driver check: the staged file's fatload and the selector's words, entries 0 to 98, may be typed" \
    drv check "fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin" "mw.l 0x30370094 0" "mw.l 0x30370098 0x53450000" "mw.l 0x30370098 0x5345001c" "mw.l 0x30370098 0x53450062" "md.l 0x30370094 1" "md.l 0x30370098 1"
for l in "fatload mmc 2:1 0x60000000 /yakogl/left" "fatload mmc 2:1 0x60000000 /yakogl/zephyrxbin" "fatload mmc 2:2 0x60000000 /yakogl/zephyr.bin" "fatload mmc 1:1 0x60000000 /yakogl/zephyr.bin" "fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin 10" \
    "mw.l 0x30370090 0" "mw.l 0x3037009c 0" "mw.l 0x30370094 1" "mw.l 0x30370098 0" "mw.l 0x30370098 0x53450063" "mw.l 0x30370098 0x53460001" "mw.l 0x30370094 0 4" "mw.b 0x30370094 0" "mwxl 0x30370094 0" "md.l 0x30370090 1" "md.l 0x30370094 4" "md.l 0x30370094" \
    "saveenv" "setenv bootdelay 0" "env save" "env default -a" "mmc write 0x60000000 0 1" "mmc erase 0 1" "go 0x60000000; saveenv" "printenv; saveenv" "run bootcmd" "run jog_boot" "run bsp_bootcmd2" "run bsp_bootcmd bootcmd" "run sr_ir_v2_cmd bootcmd" "run mmcboot" "printenv bsp_bootcmd bootcmd" "fatls mmc 2:2" "fatls mmc 2:1 /yakogl" "fatls mmc 2:1; boot" "fatrm mmc 2:1 /boot.scr" "bootflow scan -lb" "run linux_bootcmd2" "run linux_bootcmd bootcmd" "printenv bootcmd" "printenv linux_bootcmd bootcmd" "reset" "mw 0x30390000 0" "fuse prog 0 0 0" "mmc partconf 2 1 1 1" "mmc dev 2 1" "loady \$loadaddr" "ums 0 mmc 2" "fatwrite mmc 2:1 0x60000000 x 1"; do
    drv check "$l" 2>/dev/null && echo "accepted: $l" >> "$S/accepted"
done
check "driver check: storage, environment and chained lines refused" eval '[ ! -e "$S/accepted" ] || { cat "$S/accepted" > "$S/why"; false; }'
cat > "$S/ev-done" <<'EOF'
imx8mn: 1766570000.001 console_open
imx8mn: 1766570000.400 state login
imx8mn: 1766570000.500 typed root
imx8mn: 1766570001.000 typed reboot
imx8mn: 1766570001.001 reboot_typed
imx8mn: 1766570031.000 autoboot_seen
imx8mn: 1766570031.600 prompt
imx8mn: 1766570032.000 typed loady 0x60000000
imx8mn: 1766570032.100 loady_ready
imx8mn: 1766570400.000 ymodem_sent bytes=4194304 blocks=4096
imx8mn: 1766570400.500 size_ok bytes=4194304
imx8mn: 1766570401.000 typed crc32 0x60000000 0x400000
imx8mn: 1766570401.200 crc_ok 6a8ec50e
imx8mn: 1766570402.000 go 0x60000000
imx8mn: 1766570460.000 reset_seen
imx8mn: 1766570490.000 linux_back
EOF
check "driver scan: a whole run's events are done" eval '[ "$(drv scan "$S/ev-done")" = "imx8mn-scan: verdict=done phases=console_open,state,typed,reboot_typed,autoboot_seen,prompt,loady_ready,ymodem_sent,size_ok,crc_ok,go,reset_seen,linux_back" ]'
grep -v 'reset_seen\|linux_back' "$S/ev-done" > "$S/ev-hang"
check "driver scan: a go without the image's reset is no_reset (exit 1)" eval 'o=$(drv scan "$S/ev-hang"); [ $? = 1 ] && [ "${o%% phases=*}" = "imx8mn-scan: verdict=no_reset" ]'
grep -v 'crc_ok\|go \|reset_seen' "$S/ev-done" > "$S/ev-crc"
echo 'imx8mn: 1766570401.200 crc_mismatch board=00000000 host=6a8ec50e' >> "$S/ev-crc"
check "driver scan: a CRC that is not the host's is crc_mismatch" eval 'o=$(drv scan "$S/ev-crc"); [ "${o%% phases=*}" = "imx8mn-scan: verdict=crc_mismatch" ]'
printf 'imx8mn: 1766570000.001 console_open\nimx8mn: 1766570018.000 state silent\n' > "$S/ev-silent"
check "driver scan: a silent console is no_answer" eval 'o=$(drv scan "$S/ev-silent"); [ "${o%% phases=*}" = "imx8mn-scan: verdict=no_answer" ]'
sed 's/linux_back/jog_back/' "$S/ev-done" > "$S/ev-jogback"
check "driver scan: a run after whose reset the jog image came up is done, the event says which" \
    eval 'o=$(drv scan "$S/ev-jogback"); [ $? = 0 ] && [ "${o%% phases=*}" = "imx8mn-scan: verdict=done" ] && case $o in *,jog_back) true ;; *) false ;; esac'
grep -v 'linux_back' "$S/ev-done" > "$S/ev-notback"
check "driver scan: neither Linux nor the jog image after the reset is not_back" eval 'o=$(drv scan "$S/ev-notback"); [ "${o%% phases=*}" = "imx8mn-scan: verdict=not_back" ]'

echo "== 3. runs against the fake console (the recorded transcript, YMODEM received)"
# The fake board: one TCP client on 127.0.0.1, a scenario, and the board's
# lines as the survey recorded them (U-Boot SPL and U-Boot proper, the
# autoboot line, the login of NXP's image, the prompt "u-boot=> "). It logs
# every line typed at U-Boot's prompt and at the shell (typed.log) and keeps
# the bytes loady received (received.bin).
#
# The fake board owns the time. The driver runs as shipped with time.time,
# time.monotonic, time.sleep and select.select replaced (fakeclock.py) by ones that ask the
# board: a wait is posted on a second connection as "deadline, bytes read,
# bytes written" (-1 read for a sleep, which reads nothing), and the clock
# moves, at once, to the earlier of the two sides' deadlines only when both
# wait and no byte is on its way. So a bound runs out when the scenario never
# answers and at no other time, however slow the host is, and no wait takes
# real time.
cat > "$S/fakeclock.py" <<'EOF'
import select as _select, socket as _socket, time as _time


class _Con:
    """The console connection, its bytes counted, and the clock's beside it."""
    cur = None

    def __init__(self, s, k):
        self.s, self.k, self.rx, self.tx, self.now, self.part = s, k, 0, 0, _real(), b""
        _Con.cur = self

    def fileno(self):
        return self.s.fileno()

    def recv(self, n):
        d = self.s.recv(n)
        self.rx += len(d)
        return d

    def sendall(self, b):
        self.tx += len(b)
        self.s.sendall(b)

    def close(self):
        self.s.close()
        self.k.close()

    def ticks(self):
        """The times the board has sent; False when it has gone."""
        if self.k.fileno() < 0:
            return False    # closed here, and no new connection yet
        while _sel([self.k], [], [], 0)[0]:
            try:
                d = self.k.recv(4096)
            except OSError:
                d = b""
            if not d:
                return False
            *lines, self.part = (self.part + d).split(b"\n")
            if lines:
                self.now = float(lines[-1])
        return True


_reads = 0
_real, _sel, _conn = _time.time, _select.select, _socket.create_connection


def _connect(addr, timeout=None):
    import os
    s = _conn(addr)
    con = _Con(s, _conn((addr[0], int(os.environ["FAKE_CLOCK"]))))
    # the board's first tick: its clock may be far ahead of the host's
    _sel([con.k], [], [])
    con.ticks()
    return con


def _now():
    return _Con.cur.now if _Con.cur else _real()


def _mono():
    """The same clock, a microsecond on at each reading: a real one never stands
    still, and console_xfer.py's pacing reads it until its bytes are out."""
    global _reads
    _reads += 1
    return _now() + _reads * 1e-6


def _wait(r, w, x, t):
    c = _Con.cur
    end = c.now + t
    while True:
        up = c.ticks()
        if r and _sel([c], [], [], 0)[0]:
            c.ticks()
            return r, [], []
        if c.now >= end:
            return [], [], []
        if up:
            try:
                c.k.sendall(b"%r %d %d\n" % (end, c.rx if r else -1, c.tx))
            except OSError:
                pass    # the board has gone: ticks() says so next
            _sel(([c] if r else []) + [c.k], [], [])
        elif r:
            # the board is gone: its close is what the console reads next
            _sel([c], [], [])
        else:
            # no board to move the clock: a sleep still takes its time
            c.now = max(c.now, end)
            return [], [], []


_socket.create_connection, _time.time, _time.monotonic, _select.select = _connect, _now, _mono, _wait
_time.sleep = lambda t: _wait([], [], [], t) and None
EOF
cat > "$S/fakeboard.py" <<'EOF'
import binascii, select, socket, subprocess, sys, time, zlib
scen, portfile, outdir = sys.argv[1], sys.argv[2], sys.argv[3]
# SNVS LPGPR1 and LPGPR2 with an earlier boot's record; jogsnvsro does not take a write
snvs = {"0x30370094": 0x594b0103, "0x30370098": 0x010aff05}
SPL = (b"\r\nU-Boot SPL 2026.04-lf_v2026.04+g6eeef838dac+p0 (Jun 02 2026)\r\nDRAM rate 3200MTS\r\n"
       b"Trying to boot from BOOTROM\r\nBoot Stage: Primary boot\r\nimage offset 0x0, pagesize 0x200, ivt offset 0x0\r\n"
       b"NOTICE:  BL31: v2.14.1(release):lf-6.18.20-2.0.0-rc1-5-g0779f89a5\r\n\r\n"
       b"U-Boot 2026.04-lf_v2026.04+g6eeef838dac+p0\r\n\r\nCPU:   i.MX8MNano Quad Rev1.0 A53 at 1200 MHz\r\n"
       b"Model: NXP i.MX8MNano DDR4 EVK board\r\nDRAM:  2 GiB\r\n"
       b"Loading Environment from MMC... Reading from MMC(2)... *** Warning - bad CRC, using default environment\r\n\r\n"
       b"flash target is MMC:2\r\nNet:   eth0: ethernet@30be0000\r\nHit any key to stop autoboot:  2 ")
LINUX = (b"\r\nRunning BSP bootcmd ...\r\nswitch to partitions #0, OK\r\nmmc2(part 0) is current device\r\n"
         b"35678720 bytes read in 160 ms (212.7 MiB/s)\r\nBooting from mmc ...\r\n41767 bytes read in 4 ms\r\n"
         b"Starting kernel ...\r\n\r\n[    0.000000] Booting Linux on physical CPU 0x0000000000 [0x410fd034]\r\n"
         b"\r\nNXP i.MX Release Distro 6.18-wrynose imx8mnevk ttymxc1\r\n\r\n"
         b"Type 'root' to login with superuser privileges (no password will be asked).\r\n\r\nimx8mnevk login: ")
# the jog chain (tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/console.txt):
# SPL and a small U-Boot, which starts the jog image, or on an early key the
# full U-Boot, whose bootcmd is the jog image again
JOGSPL = SPL[:SPL.index(b"U-Boot 2026")] + (b"\r\nU-Boot 2026.04-g35ccdb119a1d-dirty (Dec 28 2026 - 20:01:39 +0900)\r\n\r\n"
          b"DRAM:  2 GiB\r\nCore:  141 devices, 9 uclasses, devicetree: separate\r\nMMC:   FSL_SDHC: 2\r\n"
          b"Loading Environment from <NULL>... OK\r\nIn:    serial\r\nOut:   serial\r\nErr:   serial\r\n")
JOGFULL = (b"jog: full U-Boot\r\n\r\n\r\nU-Boot 2026.04-g35ccdb119a1d-dirty (Dec 28 2026 - 09:30:09 +0900)\r\n\r\nReset cause: POR\r\n\r\n"
           b"Model: NXP i.MX8MNano EVK board\r\nLoading Environment from MMC... Reading from MMC(2)... OK\r\n"
           b"Normal Boot\r\nHit any key to stop autoboot: 0\r\nNet:   eth0: ethernet@30be0000\r\n")
JOGIMG = b"*** Booting Zephyr OS build jogtest ***\r\njog: the Jog Display at 800x800\r\n"
LOGIN = b"\r\nimx8mnevk login: "
SHELL = b"\r\nroot@imx8mnevk:~# "
PROMPT = b"\r\nu-boot=> "
ANS = {
    "version": b"U-Boot 2026.04-lf_v2026.04+g6eeef838dac+p0\r\n\r\naarch64-poky-linux-gcc (GCC) 15.2.0",
    "bdinfo": b"boot_params = 0x0000000000000000\r\nDRAM bank   = 0x0000000000000000\r\n-> start    = 0x0000000040000000\r\n-> size     = 0x0000000016000000\r\nrelocaddr   = 0x00000000becea000",
    "printenv": b"bootdelay=2\r\nboot_targets=usb0 mmc1 mmc2 dhcp\r\nfdtfile=imx8mn-evk.dtb\r\nloadaddr=0x40400000\r\nmmcdev=2\r\n\r\nEnvironment size: 6034/65532 bytes",
    "mmc list": b"FSL_SDHC: 1\r\nFSL_SDHC: 2 (eMMC)",
    "mmc dev 2": b"switch to partitions #0, OK\r\nmmc2(part 0) is current device",
    "mmc part": b"\r\nPartition Map for mmc device 2  --   Partition Type: DOS\r\n\r\nPart\tStart Sector\tNum Sectors\tUUID\t\tType\r\n  1\t16384     \t524288    \t076c4a2a-01\t0c Boot\r\n  2\t540672    \t19369292  \t076c4a2a-02\t83",
    "dcache off": b"", "icache off": b"",
}
import os
# FAKE_REC: the records both images print on the jog chain, the words of
# tools/cts/log/2026-12-30-imx8mn-glmark2-59b844ac/console.txt: the jog image's
# breadcrumbs, and the image's own, "done" (to its verdict record and end line)
# or "die" (a breadcrumb, then the reset with no end line)
REC = os.environ.get("FAKE_REC")
if REC:
    JOGIMG += b"".join(b"yk-record: %s\r\n" % w for w in (b"594b0502 000000a1 00000001 00000002", b"594b0503 00000101 00000001 00000003", b"594b0505 00000102 00000001 00000005"))
def listen():
    k = socket.socket()
    k.bind(("127.0.0.1", 0))
    k.listen(1)
    return k
srv, clksrv = listen(), listen()
open(portfile + ".tmp", "w").write("%d %d\n" % (srv.getsockname()[1], clksrv.getsockname()[1]))
os.rename(portfile + ".tmp", portfile)
PARENT = os.getppid()
def ready(socks):
    """Blocks for one of socks; ends with the self-test that started this."""
    while True:
        r = select.select(socks, [], [], 5)[0]
        if r:
            return r
        if os.getppid() != PARENT:
            raise SystemExit(0)
class Board:
    """The console, and the clock the driver waits on (fakeclock.py)."""
    now = 0.0
    def accept(self):
        ready([srv])
        self.con = srv.accept()[0]
        self.clk = clksrv.accept()[0]
        self.rx = self.tx = 0
        self.want, self.part = None, b""
        self.now = max(self.now, time.time())
        self.tick()
    def tick(self):
        try:
            self.clk.sendall(b"%r\n" % self.now)
        except OSError:
            pass    # the driver has left: the console's end says so
    def sendall(self, b):
        self.tx += len(b)
        self.con.sendall(b)
    def close(self):
        self.con.close()
        self.clk.close()
    def wait(self, end, take):
        """Until the driver's bytes are in pend (take) or the clock is at end:
        True for bytes, False for the end, None when the driver closed."""
        socks = [self.con, self.clk]
        while True:
            if take and pend:
                return True
            if self.want and self.want[1] in (self.tx, -1) and self.want[2] == self.rx:
                # both sides wait and nothing is on its way: to the earlier deadline
                self.now = max(self.now, min(end, self.want[0]))
                if self.want[0] <= self.now:
                    self.want = None
                self.tick()
            if self.now >= end:
                return False
            for s in ready(socks):
                try:
                    d = s.recv(4096)
                except OSError:
                    d = b""
                if s is self.con:
                    if not d:
                        return None
                    self.rx += len(d)
                    pend.extend(d)
                elif not d:
                    socks.remove(s)
                else:
                    *lines, self.part = (self.part + d).split(b"\n")
                    if lines:
                        t, rx, tx = lines[-1].split()
                        self.want = (float(t), int(rx), int(tx))
pend = bytearray()
c = Board()
c.accept()
log = open(os.path.join(outdir, "typed.log"), "a")
if scen == "busy":
    c.sendall(b"busy\r\n")
    c.close()
    sys.exit(0)
# the tree scenarios keep the board across clients: stage, arm, the console
# of the boots and disarm are one client each, in turn
MULTI = scen.startswith("tree")
# jogtree (tree --jog): the board kept across clients too, power-cycled when the
# tree's output (FAKE_OUT) has a new imx8mn-power-cycle line. Letter N of
# FAKE_PLAN is what cycle N does: c the prompt is caught, j the jog image starts,
# n no power, h caught and the image hangs, s and g the session is killed (its
# process group, FAKE_OUT.pid) at SPL or half way through the image; c after the last
JT = scen == "jogtree"
class NewClient(Exception):
    pass
def next_client():
    c.close()
    c.accept()
    if os.environ.get("FAKE_BUSY"):
        # the bridge has not let go of the last connection yet
        c.sendall(b"busy\r\n")
        c.close()
        c.accept()
def get(t):
    while True:
        r = c.wait(c.now + t, True)
        if r:
            return pend.pop(0)
        if r is False:
            return None
        if JT:
            raise NewClient
        if not MULTI:
            raise SystemExit(0)
        c.close()
        c.accept()
def pause(t):
    """The board busy for t: what the driver types meanwhile stays in pend."""
    c.wait(c.now + t, False)
def getn(n, t=10):
    out = bytearray()
    for _ in range(n):
        b = get(t)
        if b is None:
            return None
        out.append(b)
    return bytes(out)
def ymodem():
    data, size = bytearray(), None
    while True:
        c.sendall(b"C")
        b = get(1)
        if b == 1:
            break
    blk = getn(132)
    hdr = blk[2:130]
    size = int(hdr.split(b"\0")[1].split(b" ")[0])
    c.sendall(b"\x06C")
    eots = 0
    while True:
        b = get(10)
        if b == 4:
            eots += 1
            if eots == 1:
                c.sendall(b"\x15")
                continue
            c.sendall(b"\x06C")
            getn(133)
            c.sendall(b"\x06")
            break
        n = 1024 if b == 2 else 128
        blk = getn(n + 4)
        pay = blk[2:2 + n]
        if binascii.crc_hqx(pay, 0).to_bytes(2, "big") != blk[2 + n:]:
            c.sendall(b"\x15")
            continue
        data += pay
        c.sendall(b"\x06")
    data = bytes(data[:size])
    if scen == "badcrc":
        data = bytes([data[0] ^ 0xff]) + data[1:]
    return data
damaged = False
def receive(sh):
    """A line that reads the console: run by a real shell, the lines typed after
    it given to its input until the "." line, or killed by a Ctrl-C (None). Logs
    the base64 characters and the first of them. The scenario damage loses one
    byte of the first segment, once."""
    global damaged
    p = subprocess.Popen(["sh", "-c", sh], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    c.sendall(b"\r\n" + p.stdout.readline().replace(b"\n", b"\r\n"))
    got, text = bytearray(), bytearray()
    while text != b".\n":
        if text.endswith(b"\n"):
            got += text
            text.clear()
        b = get(120)
        if b is None or b == 3:
            p.kill()
            p.communicate()
            return None
        if scen == "damage" and not damaged and len(got) + len(text) == 5000:
            damaged = True
            continue
        text.append(b)
    log.write("shell< %d %s\n" % (len(got) - got.count(b"\n"), got[:40].decode("latin-1").split("\n")[0]))
    log.flush()
    return p.communicate(bytes(got + text))[0]
mode = {"silent": "silent", "uboot": "uboot", "shell": "shell", "damage": "shell", "jogprompt": "uboot", "jogsnvsro": "uboot", "jogimage": "jog", "jogtree": "jog"}.get(scen, "login")
JOGCHAIN = scen.startswith("jog")
line = bytearray()
ram = b""
def boot_linux():
    global mode
    c.sendall(LINUX)
    mode = "login"
def image_out(i):
    """entry i of the dEQP image: its build line, selector, two cases (entry 0
    one accepted NotSupported more, FAKE_FAIL's entry a Fail), done, summary"""
    cs = [("Pass", "dEQP-GLES2.functional.fake.e%02d.a" % i),
          ("Fail" if os.environ.get("FAKE_FAIL") == str(i) else "Pass", "dEQP-GLES2.functional.fake.e%02d.b" % i)]
    if i == 0:
        cs.append(("NotSupported", "dEQP-GLES2.functional.fake.ns"))
    t = (b"## Starting application at 0x60000000 ...\r\n*** Booting Zephyr OS build selftest ***\r\nboard: watchdog armed\r\n"
         b"I: sample: build tree=%s table=6c5b8a70\r\nI: deqp: selector %d\r\n" % (os.environ.get("FAKE_COMMIT", "0000000").encode(), i))
    for st, n in cs:
        t += b"deqp: %s %s\r\n" % (st.encode(), n.encode())
    np, nf, nn = sum(x == "Pass" for x, _ in cs), sum(x == "Fail" for x, _ in cs), sum(x == "NotSupported" for x, _ in cs)
    t += b"deqp: done: %d passed, %d failed, %d not supported, 0 warnings, complete=1\r\n" % (np, nf, nn)
    t += b"deqp: summary: %d cases begun, %d with a result, 0 without\r\nI: sample done (0): resetting the SoC\r\n" % (len(cs), len(cs))
    return t
def part():
    """The directory standing for the FAT partition."""
    return os.environ.get("FAKE_MNT") or os.path.join(outdir, "mnt")
def fatls():
    """U-Boot's list of it, with NXP's own files; FAKE_LS=cut: one line lost,
    FAKE_LS=error: no list."""
    if os.environ.get("FAKE_LS") == "error":
        return b"\r\n** Unrecognized filesystem type **"
    rows, n, d = [b" 35678720   Image", b"    41767   imx8mn-evk.dtb"], 2, 0
    for f in sorted(os.listdir(part())) if os.path.isdir(part()) else []:
        if os.path.isdir(os.path.join(part(), f)):
            rows.append(b"            " + f.encode() + b"/")
            d += 1
        else:
            rows.append(b" %8d   %s" % (os.path.getsize(os.path.join(part(), f)), f.encode()))
            n += 1
    if os.environ.get("FAKE_LS") == "cut":
        rows = [r for r in rows if not r.endswith(b"   boot.scr")]
    return b"\r\n" + b"\r\n".join(rows) + b"\r\n\r\n%d file(s), %d dir(s)\r\n" % (n, d)
def scan_boot():
    """What `run linux_bootcmd` and the old chain's `boot` do: the boot scan, which
    takes an armed /boot.scr and starts its image, else NXP's Linux."""
    if not os.path.exists(part() + "/boot.scr"):
        boot_linux()
        return
    log.write("the armed image started\n")
    log.flush()
    c.sendall(b"\r\n** Booting bootflow 'mmc@30b60000.bootdev.part_1' with script\r\nyakogl: go 0x60000000\r\n" + image_out(0))
    pause(0.3)
    after_reset()
def table_boots():
    """boot.scr's counted table (tools/board/imx8mn-boot.cmd) on the partition
    the staging wrote: a boot per entry, then its own disarm and Linux;
    treefall: entry 5's selector does not read back and it falls to Linux"""
    mnt = os.environ.get("FAKE_MNT") or os.path.join(outdir, "mnt")
    while os.path.exists(mnt + "/boot.scr"):
        c.sendall(SPL + b"0\r\n** Booting bootflow 'mmc@30b60000.bootdev.part_1' with script\r\n")
        left = open(mnt + "/yakogl/left").read()
        ll, nn = int(left[:2]), int(left[3:5])
        if ll == 0:
            c.sendall(b"yakogl: no boots left, removing boot.scr, booting Linux\r\n")
            os.remove(mnt + "/boot.scr")
            break
        i = nn - ll
        if scen == "treefall" and i == 5:
            c.sendall(b"yakogl: the selector did not read back from SNVS LPGPR1..2\r\nyakogl: default used up or load failed, booting Linux\r\n")
            break
        c.sendall(b"yakogl: entry 0x%x selector 0x5345%04x\r\n" % (i, i))
        open(mnt + "/yakogl/left", "w").write("%02d/%02d\n" % (ll - 1, nn))
        c.sendall(b"3290928 bytes read in 16 ms (196.2 MiB/s)\r\nyakogl: go 0x60000000\r\n" + image_out(i))
    boot_linux()
def jog_reset(caught):
    """SPL to the jog image, or to the full U-Boot's prompt when a key comes
    early on a start that takes it (caught)."""
    global mode
    if scen == "joglate" and caught:
        # the output is late: the small U-Boot's wait for a key is over when
        # the driver reads U-Boot SPL, so only keys sent before that count
        pause(1.5)
        k = pend.pop(0) if pend else None
        c.sendall(JOGSPL)
    else:
        # jogdroplost: the connection lost SPL's own lines
        c.sendall(JOGSPL[JOGSPL.index(b"\r\nU-Boot 2026"):] if scen == "jogdroplost" and caught else JOGSPL)
        k = get(1.5) if caught else pause(1.5)
    if k is None:
        c.sendall(JOGIMG)
        mode = "jog"
        return
    if scen == "jogstopped":
        # a key stopped the full U-Boot's autoboot: its own line, here cut by
        # a read, and the prompt later (tools/cts/log/
        # 2026-12-31-imx8mn-glmark2-f86a747c-shadow, run glmark2-shadowF)
        head, tail = JOGFULL.split(b"Net:")
        c.sendall(head + b"jog: stopp")
        pause(0.5)
        c.sendall(b"ed\r\n")
        pause(0.5)
        c.sendall(b"Net:" + tail)
    else:
        c.sendall(JOGFULL)
    pause(0.5)
    pend.insert(0, k)
    only_keys("after SPL")
    # the full U-Boot stops by itself: the keys have ended at its line
    pause(0.5)
    if pend:
        log.write("after jog: full U-Boot: %r\n" % bytes(pend))
        log.flush()
        pend.clear()
    c.sendall(PROMPT)
    mode = "uboot"
def only_keys(when):
    """What the driver sent without a prompt: a space and Ctrl-C only; any other
    byte, a CR above all, is logged, and no check's typed.log has such a line."""
    bad = bytes(b for b in pend if b not in b" \x03")
    if bad:
        log.write("%s: %r\n" % (when, bad))
        log.flush()
    pend.clear()
def power_cycle():
    """The session's power cycle, 8 s after the driver came; on the jog chain the
    jog image, which runs until then, prints a line meanwhile."""
    pause(4)
    if JOGCHAIN:
        c.sendall(b"jog: touch 400,400\r\n")
    pause(4)
    only_keys("before SPL")
def after_reset():
    if JOGCHAIN:
        jog_reset(False)
        return
    c.sendall(SPL)
    k = get(2.2)
    if k is None:
        boot_linux()
        return
    global mode
    pend.clear()
    c.sendall(PROMPT)
    mode = "uboot"
cycles, act = 0, "c"
def kill_session():
    """SIGKILL to the session once it has recorded all that the board sent: the
    clock moves only when the driver waits with every byte read (Board.wait),
    and it writes what it read to console.raw before it waits again."""
    global mode
    pause(0.1)
    os.killpg(int(open(os.environ["FAKE_OUT"] + ".pid").read()), 9)
    mode = "jog"
    while c.wait(c.now + 1000, False) is not None:
        pass    # the next get() finds the client gone
def arrive():
    """A client is there: one whose first byte is a space sends a power start's
    keys and has asked for a power cycle; any other finds the board as it is."""
    global cycles, act, mode
    if not c.wait(c.now + 8, True) or pend[0] != 0x20:
        return
    power_cycle()
    asks = [l for l in open(os.environ["FAKE_OUT"]) if l.startswith("imx8mn-power-cycle: ")]
    if len(asks) != cycles + 1:
        log.write("%d lines at cycle %d\n" % (len(asks), cycles + 1))
        log.flush()
        return
    act = (os.environ.get("FAKE_PLAN", "")[cycles:] or "c")[0]
    cycles += 1
    log.write("cycle %s %s\n" % (act, asks[-1].split()[1]))
    log.flush()
    if act == "s":
        c.sendall(JOGSPL)
        kill_session()
    elif act != "n":
        jog_reset(act != "j")
if scen in ("power", "jogcold", "jogmiss", "jogstopped", "joglate", "jogdrop", "jogdroplost", "jogdropend"):
    power_cycle()
    if scen == "jogdropend":
        # the bridge goes with the power and does not come back
        srv.close()
        clksrv.close()
        c.close()
        sys.exit(0)
    if scen in ("jogdrop", "jogdroplost"):
        # the connection ends at the power cycle; on the next one a jog line that
        # the bridge still held comes first
        next_client()
        c.sendall(b"jog: touch 401,401\r\n")
        pause(1)
        only_keys("before SPL")
    if scen == "power":
        after_reset()
    else:
        jog_reset(scen != "jogmiss")
arrived = not JT
while True:
    try:
        if not arrived:
            arrived = True
            arrive()
        b = get(4 if mode == "jog" else 120)
    except NewClient:
        line.clear()
        pend.clear()
        next_client()
        arrived = False
        continue
    if mode == "jog":
        # the image takes no key; it prints a line now and then
        if b is None:
            c.sendall(b"jog: touch 400,400\r\n")
        elif b == 13:
            log.write("jog CR\n")
            log.flush()
        continue
    if b is None and JT:
        continue
    if b is None:
        break
    if mode == "silent":
        continue
    if b == 3:
        line.clear()
        if mode == "uboot":
            c.sendall(b"<INTERRUPT>" + PROMPT)
        elif mode == "shell":
            c.sendall(b"^C" + SHELL)
        continue
    if b != 13:
        line.append(b)
        c.sendall(bytes((b,)))
        continue
    cmd = line.decode("latin-1").strip()
    line.clear()
    log.write("%s %s\n" % (mode, cmd))
    log.flush()
    if mode == "login":
        c.sendall(SHELL if cmd == "root" else LOGIN)
        mode = "shell" if cmd == "root" else "login"
    elif mode == "shell" and cmd not in ("reboot", "root", ""):
        # the staging lines: run for real on a directory standing for the FAT partition
        mnt = os.environ.get("FAKE_MNT") or os.path.join(outdir, "mnt")
        sh = cmd.replace("/run/media/boot-mmcblk2p1", mnt)
        # not the host's to do: its terminal, its page cache, and its sync (which
        # writes back every file system's dirty pages, those of the jobs beside
        # this one too: longer than the driver's 60 s for a line on a busy host)
        if sh.startswith(("stty ", "echo 3 >", "sync; ")):
            sh = "true; " + sh.split("; ", 1)[1]
        if scen == "nogz" and sh.startswith("command -v gunzip"):
            sh = "false; " + sh.split("; ", 1)[1]
        log.write("shell> %s\n" % cmd[:70])
        log.flush()
        if "read -r l" in sh:
            out = receive(sh)
            if out is None:
                c.sendall(b"^C" + SHELL)
                continue
        else:
            out = subprocess.run(["sh", "-c", sh], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout
        if scen == "corrupt" and cmd.startswith("mv ") and cmd.split(";")[0].endswith("zephyr.bin"):
            open(mnt + "/yakogl/zephyr.bin", "ab").write(b"x")
        c.sendall(b"\r\n" + out.replace(mnt.encode(), b"/run/media/boot-mmcblk2p1").replace(b"\n", b"\r\n") + SHELL)
    elif mode == "shell":
        if cmd == "reboot" and MULTI:
            c.sendall(b"\r\n[  OK  ] Stopped target Graphical Interface.\r\nreboot: Restarting system\r\n")
            table_boots()
        elif cmd == "reboot":
            c.sendall(b"\r\n[  OK  ] Stopped target Graphical Interface.\r\nreboot: Restarting system\r\n")
            after_reset()
        else:
            c.sendall(SHELL)
    elif cmd in ANS:
        c.sendall(b"\r\n" + ANS[cmd] + PROMPT)
    elif cmd.startswith("loady "):
        c.sendall(b"\r\n## Ready for binary (ymodem) download to 0x60000000 at 115200 bps...\r\n")
        ram = ymodem()
        open(os.path.join(outdir, "received.bin"), "wb").write(ram)
        c.sendall(b"\r\n## Total Size      = 0x%08x = %d Bytes\r\n## Start Addr      = 0x60000000" % (len(ram), len(ram)) + PROMPT)
    elif cmd.startswith("fatload mmc 2:1 "):
        f = (os.environ.get("FAKE_MNT") or os.path.join(outdir, "mnt")) + cmd.split()[4]
        if os.path.isfile(f):
            ram = open(f, "rb").read()
            c.sendall(b"\r\n%d bytes read in 16 ms (196.2 MiB/s)" % len(ram) + PROMPT)
        else:
            c.sendall(b"\r\n** Unable to read file %s **\r\nFailed to load '%s'" % (cmd.split()[4].encode(), cmd.split()[4].encode()) + PROMPT)
    elif cmd.startswith("mw.l ") and cmd.split()[1] in snvs:
        if scen != "jogsnvsro":
            snvs[cmd.split()[1]] = int(cmd.split()[2], 16)
        c.sendall(PROMPT)
    elif cmd.startswith("md.l ") and cmd.split()[1] in snvs:
        c.sendall(b"\r\n%s: %08x                             ...." % (cmd.split()[1][2:].encode(), snvs[cmd.split()[1]]) + PROMPT)
    elif cmd.startswith("crc32 "):
        n = int(cmd.split()[2], 16)
        out = b"\r\ncrc32 for 60000000 ... %08x ==> " % (0x60000000 + n - 1)
        if scen == "crcsplit":
            c.sendall(out)
            pause(0.3)    # ends only once the driver has read up to here
            out = b""
        c.sendall(out + b"%08x" % (zlib.crc32(ram[:n]) & 0xffffffff) + PROMPT)
    elif cmd.startswith("go "):
        open(os.path.join(outdir, "snvs-at-go"), "w").write("%08x/%08x\n" % tuple(snvs.values()))
        if JT:
            w0, w1 = snvs.values()
            i = w1 & 0xffff if w0 == 0 and w1 >> 16 == 0x5345 and not os.environ.get("FAKE_NOSEL") else 0
            log.write("image %d\n" % i)
            log.flush()
            out = image_out(i)
            if act in "hg":
                c.sendall(b"\r\n" + out[:out.index(b"deqp: done")])
                mode = "silent"
                if act == "g":
                    kill_session()
                continue
            c.sendall(b"\r\n" + out)
            pause(0.3)
            after_reset()
            continue
        if REC:
            c.sendall(b"\r\n## Starting application at 0x60000000 ...\r\nboard: watchdog armed\r\nyk-record: 594b0506 00000103 00000088 00000006\r\n")
            if REC == "done":
                c.sendall(b"yk-record: 594b120e fc3f0086 6184003f 00258320\r\nglmark2: PASS\r\n")
            pause(0.3)
            after_reset()
            continue
        c.sendall(b"\r\n## Starting application at 0x60000000 ...\r\n*** Booting Zephyr OS build selftest ***\r\n"
                  b"board: watchdog armed\r\ngl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)\r\n")
        if scen == "hang":
            mode = "silent"
            continue
        if scen == "late":
            pause(5)
        pause(0.3)
        after_reset()
    elif cmd == "printenv linux_bootcmd":
        c.sendall(b"\r\n" + (b"linux_bootcmd=run sr_ir_v2_cmd; bootflow scan -lb; run bsp_bootcmd" if JOGCHAIN else b'## Error: "linux_bootcmd" not defined') + PROMPT)
    elif cmd == "boot" and JOGCHAIN:
        c.sendall(b"\r\n" + JOGIMG)
        mode = "jog"
    elif cmd == "boot" or cmd == "run linux_bootcmd" and JOGCHAIN:
        scan_boot()
    elif cmd == "fatls mmc 2:1":
        c.sendall(fatls() + PROMPT)
    elif cmd == "printenv bsp_bootcmd":
        c.sendall(b"\r\nbsp_bootcmd=" + (os.environ.get("FAKE_BSP") or "setenv opteeoverlay yes;echo Running BSP bootcmd ...; mmc dev ${mmcdev}; if mmc rescan; then if run loadimage; then run mmcboot; else run netboot; fi; fi;").encode() + PROMPT)
    elif cmd == "run sr_ir_v2_cmd":
        c.sendall(PROMPT)
    elif cmd == "run bsp_bootcmd":
        boot_linux()
    else:
        c.sendall(b"\r\nUnknown command '" + cmd.encode() + b"' - try 'help'" + PROMPT)
EOF
# fake SCENARIO: the fake board started on a free port of 127.0.0.1; FB its
# directory (typed.log, received.bin), FBADDR its host:port
fake() {
    FB=$S/fb-$1-$$-$(date +%s%N)
    mkdir -p "$FB"
    python3 -I "$S/fakeboard.py" "$1" "$FB/port" "$FB" 2> "$FB/err" &
    FBPID=$!
    while [ ! -s "$FB/port" ] && kill -0 "$FBPID" 2> /dev/null; do sleep 0.05; done
    read -r FBPORT FAKE_CLOCK < "$FB/port"
    export FAKE_CLOCK
    FBADDR=127.0.0.1:$FBPORT
}
fake_end() { kill "$FBPID" 2> /dev/null; wait "$FBPID" 2> /dev/null; }
# real: board.sh imx8mn against the fake board, its lock in the scratch
# directory (board_lock.sh's flock is the host's own: only the stubs of what
# reaches a board's Linux are in front, ssh, scp, sudo, kexec, curl, ping, and
# a python3 that puts fakeclock.py before the console driver's text). The bounds
# are seconds of the fake board's clock.
mkdir -p "$S/stub-real"
cat > "$S/stub-real/python3" <<EOF
#!/bin/sh
case \$3 in
*'prog="imx8mn console driver"'*)
    src=\$3
    shift 3
    exec "$(command -v python3)" -I -c "\$(cat "$S/fakeclock.py")
\$src" "\$@" ;;
esac
exec "$(command -v python3)" "\$@"
EOF
chmod +x "$S/stub-real/python3"
for c in ssh scp sudo kexec curl ping; do cp "$S/stub/$c" "$S/stub-real/$c"; done
real() { BOARD_UART=$FBADDR BOARD_LOCK=$S/lock LOCK_WAIT=5 IMX8MN_WAIT=20 RUN_BOUND=20 RESET_GRACE=20 RETURN_BOUND=20 PATH="$S/stub-real:$PATH" "$B" imx8mn "$@"; }

fake linux
out=$(real probe "$S/runs" 2>&1)
rc=$?
fake_end
pd=$(ls -d "$S"/runs/*-probe-probe 2> /dev/null | sed -n 1p)
check "fake probe from Linux: rc 0, verdict=probe_ok boot=uboot-loady, Linux back" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh imx8mn probe rc=0 verdict=probe_ok boot=uboot-loady row boot_verdict=probe_ok "'
check "fake probe: one CR at the login (Ctrl-C got no answer there), root logged in, reboot typed, then only the read-only reads, the question for linux_bootcmd (not there) and boot at U-Boot's prompt" \
    eval '[ "$(tr "\n" "|" < "$FB/typed.log")" = "login |login root|shell reboot|uboot version|uboot bdinfo|uboot printenv|uboot mmc list|uboot mmc dev 2|uboot mmc part|uboot fatls mmc 2:1|uboot printenv linux_bootcmd|uboot boot|" ]'
check "fake probe: each read saved, every one answered, the record's files there and the address in none of them" \
    eval '[ -n "$pd" ] && grep -q "^bootdelay=2" "$pd/uboot-read-3-printenv.txt" && grep -q "076c4a2a-01" "$pd/uboot-read-6-mmc-part.txt" &&
          grep -qx "imx8mn-reads: verdict=answered boot=typed linux=back" "$pd/uboot-reads.txt" &&
          [ -s "$pd/console.txt" ] && [ -s "$pd/events.log" ] && [ -s "$pd/INDEX.txt" ] && ! grep -rq "$FBADDR" "$pd"'

fake linux
out=$(real run "$S/img/imx8mn.bin" "$S/runs" gl 2>&1)
rc=$?
fake_end
rd=$(ls -d "$S"/runs/*-gl-* 2> /dev/null | sed -n 1p)
check "fake run from Linux: rc 0, verdict=done, the gl_test line the result" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh imx8mn gl rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=legacy:gl_test_all "'
check "fake run: the bytes U-Boot received by YMODEM are the image's" cmp -s "$S/img/imx8mn.bin" "$FB/received.bin"
check "fake run: at U-Boot's prompt loady, crc32, dcache off, icache off, go and nothing else" \
    eval '[ "$(sed -n "s/^uboot //p" "$FB/typed.log" | tr "\n" "|")" = "loady 0x60000000|crc32 0x60000000 0x$(printf %x "$(wc -c < "$S/img/imx8mn.bin")")|dcache off|icache off|go 0x60000000|" ]'
check "fake run: the console and the events recorded, the image's reset and Linux after it" \
    eval '[ -n "$rd" ] && grep -q "gl_test: all: 0 of 50" "$rd/console.txt" && grep -q " reset_seen" "$rd/events.log" && grep -q " linux_back" "$rd/events.log" &&
          grep -qx "back=1" "$rd/meta.txt"'
out2=$("$B" imx8mn tally "$rd" 2>&1)
check "fake run: tally re-reads the same verdict line from the record" \
    eval '[ "$(hs "$out" | grep "^board.sh imx8mn gl rc=")" = "$(hs "$out2" | grep "^board.sh imx8mn gl rc=")" ]'

fake badcrc
out=$(real run "$S/img/imx8mn.bin" "$S/runs" badcrc 2>&1)
rc=$?
fake_end
check "fake run, the board's CRC-32 not the host's: rc 4, verdict=crc_mismatch, no go, boot typed instead" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q " verdict=crc_mismatch " && ! grep -q "^uboot go" "$FB/typed.log" && grep -qx "uboot boot" "$FB/typed.log"'

# a read that ends at crc32's "==> " has not reached the prompt
fake crcsplit
out=$(real run "$S/img/imx8mn.bin" "$S/runs" crcsplit 2>&1)
rc=$?
fake_end
check "fake run with crc32's answer split after '==> ': rc 0, verdict=done, the value read and go typed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=done " && grep -qx "uboot go 0x60000000" "$FB/typed.log" || { echo "$out" > "$S/why"; false; }'

fake uboot
out=$(real probe "$S/runs-u" 2>&1)
rc=$?
fake_end
check "fake probe with the board already at U-Boot's prompt: used as it is (no reboot), probe_ok" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=probe_ok " && ! grep -q "reboot" "$FB/typed.log"'

fake hang
out=$(RUN_BOUND=3 RESET_GRACE=3 real run "$S/img/imx8mn.bin" "$S/runs" hang 2>&1)
rc=$?
fake_end
check "fake run whose image does not reset: rc 5, verdict=no_reset, the power cycle named" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q " verdict=no_reset " && hs "$out" | grep -q "power_cycle"'

# the end line ends the wait: the reset comes later than RUN_BOUND, still done
fake late
out=$(RUN_BOUND=2 RESET_GRACE=15 real run "$S/img/imx8mn-gl_test.bin" "$S/runs" late 2>&1)
rc=$?
fake_end
rl=$(ls -d "$S"/runs/*-late-* 2> /dev/null | sed -n 1p)
check "fake run with the reset after RUN_BOUND but the end line before it: rc 0, verdict=done, end_line then reset_seen in the events" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=done " && [ -n "$rl" ] && grep -q " end_line" "$rl/events.log" &&
          [ "$(grep -o " end_line\| reset_seen" "$rl/events.log" | tr -d "\n")" = " end_line reset_seen" ]'

fake silent
out=$(real run "$S/img/imx8mn.bin" "$S/runs" silent 2>&1)
rc=$?
fake_end
check "fake run on a silent console: rc 5, verdict=no_answer, nothing typed but Ctrl-C and CR, the power cycle named" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q " verdict=no_answer " && [ ! -s "$FB/typed.log" ] && hs "$out" | grep -q "IMX8MN_FROM=power"'

fake busy
out=$(real run "$S/img/imx8mn.bin" "$S/runs" busy 2>&1)
rc=$?
fake_end
bd=$(ls -d "$S"/runs/*-busy-* 2> /dev/null | sed -n 1p)
check "fake run on a busy bridge: rc 3, nothing typed, the record a refusal (tally: verdict=refused)" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "the console is busy" && [ ! -s "$FB/typed.log" ] && [ -n "$bd" ] && says imx8mn "$bd" " rc=3 verdict=refused "'
# the old chain's power start and the verb linux on it
fake power
out=$(IMX8MN_FROM=power real probe "$S/runs-p" 2>&1)
rc=$?
fake_end
check "fake probe IMX8MN_FROM=power on the old chain: only spaces and Ctrl-C before the prompt, the prompt reached, probe_ok, no CR at the prompt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=probe_ok " && [ "$(sed -n 1p "$FB/typed.log")" = "uboot version" ] && ! grep -qx "uboot *" "$FB/typed.log"'
fake uboot
out=$(real linux 2>&1)
rc=$?
fake_end
check "fake linux from the old chain's prompt: boot typed (no linux_bootcmd there), Linux at its login, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qx "imx8mn-linux: state=login" && [ "$(tr "\n" "|" < "$FB/typed.log")" = "uboot fatls mmc 2:1|uboot printenv linux_bootcmd|uboot boot|" ]'
fake shell
out=$(real linux 2>&1)
rc=$?
fake_end
check "fake linux with NXP's Linux up already: rc 0, nothing typed, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qx "imx8mn-linux: state=shell" && [ ! -s "$FB/typed.log" ]'
fake silent
out=$(real linux 2>&1)
rc=$?
fake_end
check "fake linux on a silent console: rc 5, the power cycle with IMX8MN_FROM=power named" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "the console is silent: power_cycle.*IMX8MN_FROM=power"'

echo "== 3b. the jog boot chain on the fake console"
fake jogcold
out=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-j" cold 2>&1)
rc=$?
fake_end
jd=$(ls -d "$S"/runs-j/*-cold-* 2> /dev/null | sed -n 1p)
check "fake jog chain, a cold start caught: only spaces and Ctrl-C, never a CR, before the full U-Boot's prompt, none after 'jog: full U-Boot', only the run's lines typed at the prompt" \
    eval '[ "$(tr "\n" "|" < "$FB/typed.log")" = "uboot loady 0x60000000|uboot crc32 0x60000000 0x$(printf %x "$(wc -c < "$S/img/imx8mn.bin")")|uboot dcache off|uboot icache off|uboot go 0x60000000|" ] &&
          [ "$(grep -o " spl_seen\| prompt" "$jd/events.log" | tr -d "\n")" = " spl_seen prompt" ] || { cat "$FB/typed.log" > "$S/why"; false; }'
check "fake jog chain, the return to the jog image after the run's reset: rc 0, verdict=done, the event jog_back (no linux_back), back_to=jog" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=done " && grep -q " jog_back" "$jd/events.log" && ! grep -q " linux_back" "$jd/events.log" &&
          grep -qx "back=1" "$jd/meta.txt" && grep -qx "back_to=jog" "$jd/meta.txt" && ! hs "$out" | grep -q "back_after=?s" || { echo "$out" > "$S/why"; false; }'
check "fake jog chain, a line the jog image printed after the driver came and before the power cycle: on the console before U-Boot SPL, and it did not end the start" \
    eval 'l=$(grep -n "jog: touch 400,400" "$jd/console.txt" | head -1 | cut -d: -f1); s=$(grep -n "U-Boot SPL " "$jd/console.txt" | head -1 | cut -d: -f1);
          [ -n "$l" ] && [ -n "$s" ] && [ "$l" -lt "$s" ] && ! grep -q " jog_started" "$jd/events.log" || { cat "$jd/events.log" > "$S/why"; false; }'
# coldrun SCENARIO: a power start's run against it; CO its output, CRC its exit
# status, CD its record, CE the driver's events of the start in order
coldrun() {
    fake "$1"
    CO=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-c" "$1" 2>&1)
    CRC=$?
    fake_end
    CD=$(ls -d "$S"/runs-c/*-"$1"-* 2> /dev/null | sed -n 1p)
    CE=$(sed -n 's/^imx8mn: [0-9.]* \(console_[a-z]*\|[a-z]*_seen\|full_uboot\|jog_started\|no_autoboot\|prompt\|go\).*/\1/p' "$CD/events.log" | sed '/^reset_seen/,$d' | tr '\n' ' ')
}
# cold_ok EVENTS: the run is good, the start went through EVENTS, and nothing but
# the keys and the run's lines was typed
cold_ok() {
    [ "$CRC" = 0 ] && hs "$CO" | grep -q " verdict=done " && [ "$CE" = "$1 full_uboot prompt go " ] &&
        [ "$(tr "\n" "|" < "$FB/typed.log")" = "uboot loady 0x60000000|uboot crc32 0x60000000 $IX|uboot dcache off|uboot icache off|uboot go 0x60000000|" ] ||
        { echo "rc $CRC, events: $CE"; cat "$FB/typed.log"; echo "$CO"; } > "$S/why"
    [ ! -s "$S/why" ]
}
coldrun joglate
check "fake jog chain, the console's output later than the small U-Boot's wait for a key: the keys sent before U-Boot SPL catch the prompt; rc 0, verdict=done" \
    cold_ok "console_open spl_seen"
FAKE_BUSY=1; export FAKE_BUSY
coldrun jogdrop
unset FAKE_BUSY
check "fake jog chain, the console dropped at the power cycle, then busy once: opened again, the prompt caught; rc 0, verdict=done, a jog line on the new connection not judged" \
    cold_ok "console_open console_dropped console_reopened spl_seen"
check "fake jog chain, the dropped console: one record, with the lines from before and after the drop, the address in none of its files" \
    eval 'grep -q "jog: touch 400,400" "$CD/console.txt" && grep -q "jog: touch 401,401" "$CD/console.txt" && grep -q "gl_test: all: 0 of 50" "$CD/console.txt" && ! grep -rqF -e "$FBADDR" -e 127.0.0.1 "$CD"'
coldrun jogdroplost
check "fake jog chain, the console dropped and U-Boot SPL's line lost with it: the small U-Boot's own line counts as the boot; rc 0, verdict=done" \
    cold_ok "console_open console_dropped console_reopened boot_seen"
coldrun jogdropend
check "fake jog chain, a console that does not come back after the power cycle: rc 5, verdict=no_autoboot once IMX8MN_WAIT is over, nothing typed" \
    eval '[ "$CRC" = 5 ] && hs "$CO" | grep -q " verdict=no_autoboot " && [ "$CE" = "console_open console_dropped no_autoboot " ] && [ ! -s "$FB/typed.log" ] || { echo "rc $CRC, events: $CE"; echo "$CO"; } > "$S/why"; [ ! -s "$S/why" ]'
fake jogstopped
out=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-j" stopped 2>&1)
rc=$?
fake_end
jd=$(ls -d "$S"/runs-j/*-stopped-* 2> /dev/null | sed -n 1p)
check "fake jog chain, a cold start whose full U-Boot prints 'jog: stopped' before its prompt: U-Boot's own line, not the jog image; rc 0, verdict=done, the image started at the prompt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=done " && grep -qx "uboot go 0x60000000" "$FB/typed.log" && grep -q "jog: stopped" "$jd/console.txt" &&
          [ "$(grep -o " spl_seen\| prompt\| jog_started" "$jd/events.log" | tr -d "\n")" = " spl_seen prompt" ] || { echo "$out" > "$S/why"; false; }'
# the jog image's own yk-record: lines, after the image's reset
FAKE_REC=done; export FAKE_REC
fake jogcold
out=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-j" recdone 2>&1)
rc=$?
fake_end
jd=$(ls -d "$S"/runs-j/*-recdone-* 2> /dev/null | sed -n 1p)
check "fake jog chain, a good run then a jog image that prints yk-record lines: rc 0, verdict=done, the result the image's own record" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh imx8mn recdone rc=0 verdict=done .*boot_verdict=done result=record:GLMARK2 .*record=594b120e," || { echo "$out" > "$S/why"; false; }'
check "fake jog chain, the good run's INDEX.txt and summary hold the image's records only; console.txt stays whole with the jog image's" \
    eval 'i=$(sed -n "/^records:/,/^files/p" "$jd/INDEX.txt"); hs "$i" | grep -q GLMARK2 && ! hs "$i" | grep -q 594b0505 && ! hs "$out" | grep -q 594b0505 &&
          grep -q "yk-record: 594b0505" "$jd/console.txt" && grep -q "^jog:\| jog: " "$jd/console.txt" && ! grep -q "yk-record: 594b0505\|U-Boot SPL" "$jd/console.image.txt" ||
          { echo "$i"; echo "$out"; } > "$S/why"; [ ! -s "$S/why" ]'
out2=$("$B" imx8mn tally "$jd" 2>&1)
check "fake jog chain, the good run: tally re-reads the same verdict line" \
    eval '[ "$(hs "$out" | grep "^board.sh imx8mn recdone rc=")" = "$(hs "$out2" | grep "^board.sh imx8mn recdone rc=")" ]'
FAKE_REC=die
fake jogcold
out=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-j" recdie 2>&1)
rc=$?
fake_end
unset FAKE_REC
check "fake jog chain, an image that dies after a phase, then the same jog image: rc 4, died_after with the image's own phase (0x0103), not the jog image's" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "^board.sh imx8mn recdie rc=4 verdict=died_after=[a-z_]* .*boot_verdict=done result=record:PROGRESS .*record=594b0506,00000103," || { echo "$out" > "$S/why"; false; }'

fake jogmiss
out=$(IMX8MN_FROM=power real run "$S/img/imx8mn.bin" "$S/runs-j" miss 2>&1)
rc=$?
fake_end
jd=$(ls -d "$S"/runs-j/*-miss-* 2> /dev/null | sed -n 1p)
check "fake jog chain, a cold start missed: rc 5, verdict=jog_started at once (not a bound), another power cycle named, no line typed" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q " verdict=jog_started " && hs "$out" | grep -q "power_cycle again" && [ ! -s "$FB/typed.log" ] &&
          [ "$(sed -n "s/^imx8mn: \([0-9]*\)[0-9.]* \(spl_seen\|jog_started\).*/\1/p" "$jd/events.log" | tr "\n" " " | { read -r a b; echo $((b - a < 5)); })" = 1 ] || { echo "$out" > "$S/why"; false; }'
fake jogimage
out=$(real status 2>&1)
rc=$?
fake_end
check "fake status with the jog image on the console: state=jog, rc 0" eval '[ "$rc" = 0 ] && hs "$out" | grep -qx "imx8mn-status: state=jog"'
fake jogimage
out=$(real run "$S/img/imx8mn.bin" "$S/runs-j" jog 2>&1)
rc=$?
fake_end
check "fake run with the jog image on the console: rc 3 before any line is typed, a power cycle with IMX8MN_FROM=power named" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "a power cycle with IMX8MN_FROM=power is needed" && ! grep -qv "^jog CR\$" "$FB/typed.log"'
fake jogimage
out=$(real linux 2>&1)
rc=$?
fake_end
check "fake linux with the jog image on the console: rc 3, the power cycle named" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "a power cycle with IMX8MN_FROM=power is needed" && ! hs "$out" | grep -q "imx8mn-linux:"'
fake jogprompt
out=$(real linux 2>&1)
rc=$?
fake_end
check "fake linux from the full U-Boot's prompt: run linux_bootcmd typed, never boot; Linux at its login, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qx "imx8mn-linux: state=login" && [ "$(tr "\n" "|" < "$FB/typed.log")" = "uboot fatls mmc 2:1|uboot printenv linux_bootcmd|uboot run linux_bootcmd|" ]'
fake jogcold
out=$(IMX8MN_FROM=power real linux 2>&1)
rc=$?
fake_end
check "fake linux IMX8MN_FROM=power, the cold start caught: Linux at its login, rc 0, only spaces and Ctrl-C before the prompt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qx "imx8mn-linux: state=login" && [ "$(tr "\n" "|" < "$FB/typed.log")" = "uboot fatls mmc 2:1|uboot printenv linux_bootcmd|uboot run linux_bootcmd|" ]'
fake jogmiss
out=$(IMX8MN_FROM=power real linux 2>&1)
rc=$?
fake_end
check "fake linux IMX8MN_FROM=power, the cold start missed: rc 5, another power cycle named" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "the jog image started instead of U-Boot.s prompt: power_cycle again"'
fake jogprompt
out=$(real probe "$S/runs-j" 2>&1)
rc=$?
fake_end
check "fake probe from the full U-Boot's prompt: the reads, then Linux by run linux_bootcmd, probe_ok" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q " verdict=probe_ok " && [ "$(tail -1 "$FB/typed.log")" = "uboot run linux_bootcmd" ]'
fake jogwarm
out=$(real run "$S/img/imx8mn.bin" "$S/runs-j" warm 2>&1)
rc=$?
fake_end
check "fake run from NXP's Linux on the jog chain, whose warm reboot starts the jog image: rc 5, verdict=jog_started, no wait for an autoboot line" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q " verdict=jog_started " && ! grep -q "^uboot" "$FB/typed.log"'
check "the fake runs: no ssh, scp or other stub ran" untouched

echo "== 3c. run --staged on the jog chain: the image read from the eMMC, the table's selector"
# staged SCENARIO NAME FILE ARGS...: run --staged ARGS of imx8mn.bin with FILE
# as the partition's /yakogl/zephyr.bin (- none); SO its output, SRC its exit
# status, SD its record, ST_TYPED what was typed at U-Boot's prompt
staged() {
    sc=$1; nm=$2; sf=$3; shift 3
    FAKE_MNT=$S/mnt-st-$nm; mkdir -p "$FAKE_MNT/yakogl"; export FAKE_MNT
    [ "$sf" = - ] || cp "$sf" "$FAKE_MNT/yakogl/zephyr.bin"
    fake "$sc"
    SO=$(real run --staged "$@" "$S/img/imx8mn.bin" "$S/runs-st" "$nm" 2>&1)
    SRC=$?
    fake_end
    unset FAKE_MNT
    SD=$(ls -d "$S"/runs-st/*-"$nm"-* 2> /dev/null | sed -n 1p)
    ST_TYPED=$(sed -n 's/^uboot //p' "$FB/typed.log" | tr '\n' '|')
}
# not_run VERDICT: the run staged() did stopped with VERDICT, no go, Linux started
not_run() {
    [ "$SRC" = 4 ] && hs "$SO" | grep -q "^board.sh imx8mn .* verdict=$1 boot=uboot-loady row boot_verdict=$1 " && [ ! -e "$FB/received.bin" ] &&
        case $ST_TYPED in *"go 0x"* | *"cache off"*) false ;; *"|run linux_bootcmd|") true ;; *) false ;; esac || { echo "rc $SRC: $SO"; echo "$ST_TYPED"; } > "$S/why"
    [ ! -s "$S/why" ]
}
SF="fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin|"
IMX8MN_FROM=power; export IMX8MN_FROM
staged jogcold stgood "$S/img/imx8mn.bin"
unset IMX8MN_FROM
check "fake run --staged after a power cycle on the jog chain: rc 0, verdict=done, at the prompt fatload, crc32, the caches and go only; the selector's registers as they were" \
    eval '[ "$SRC" = 0 ] && hs "$SO" | grep -q "^board.sh imx8mn stgood rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=legacy:gl_test_all " &&
          [ "$ST_TYPED" = "${SF}crc32 0x60000000 $IX|dcache off|icache off|go 0x60000000|" ] && grep -qx "594b0103/010aff05" "$FB/snvs-at-go" || { echo "$SO" > "$S/why"; false; }'
check "fake run --staged: meta.txt says the image came from the eMMC, no selector, back at the jog image; the staged file is left as it was" \
    eval 'grep -q "^image_from=the eMMC (mmc 2:1 /yakogl/zephyr.bin" "$SD/meta.txt" && grep -qx "selector=none" "$SD/meta.txt" && grep -qx "back_to=jog" "$SD/meta.txt" &&
          cmp -s "$S/img/imx8mn.bin" "$S/mnt-st-stgood/yakogl/zephyr.bin"'
IMX8MN_FROM=power; export IMX8MN_FROM
staged jogcold stsel "$S/img/imx8mn.bin" --selector 28
unset IMX8MN_FROM
check "fake run --staged --selector 28: both words written, read back, then the go with them in the registers; rc 0, verdict=done, meta.txt names the entry" \
    eval '[ "$SRC" = 0 ] && hs "$SO" | grep -q " verdict=done " && grep -qx "00000000/5345001c" "$FB/snvs-at-go" && grep -qx "selector=28" "$SD/meta.txt" && grep -q " selector_ok 00000000/5345001c" "$SD/events.log" &&
          [ "$ST_TYPED" = "${SF}crc32 0x60000000 $IX|mw.l 0x30370094 0|mw.l 0x30370098 0x5345001c|md.l 0x30370094 1|md.l 0x30370098 1|dcache off|icache off|go 0x60000000|" ] || { echo "$SO" > "$S/why"; false; }'
staged jogprompt stmiss - --selector 3
check "fake run --staged with no staged file: verdict=staged_missing with U-Boot's own answer in the events, no crc32, no selector, no go, NXP's Linux instead" \
    eval 'not_run staged_missing && grep -q " staged_missing .*Unable to read file /yakogl/zephyr.bin" "$SD/events.log" && [ "$ST_TYPED" = "${SF}fatls mmc 2:1|printenv linux_bootcmd|run linux_bootcmd|" ]'
{ cat "$S/img/imx8mn.bin"; echo; } > "$S/img/st-size.bin"
staged jogprompt stsize "$S/img/st-size.bin" --selector 3
check "fake run --staged with a staged file of another size: verdict=size_mismatch with both sizes, no go" \
    eval 'not_run size_mismatch && grep -q " size_mismatch board=$((IZ + 1)) host=$IZ\$" "$SD/events.log"'
{ printf x; tail -c +2 "$S/img/imx8mn.bin"; } > "$S/img/st-crc.bin"
staged jogprompt stcrc "$S/img/st-crc.bin" --selector 3
check "fake run --staged with a staged file of the same size and another CRC-32: verdict=crc_mismatch, no selector written, no go" \
    eval '[ "$(wc -c < "$S/img/st-crc.bin")" = "$IZ" ] && not_run crc_mismatch && case $ST_TYPED in *mw.l*) false ;; esac'
staged jogsnvsro stro "$S/img/imx8mn.bin" --selector 3
check "fake run --staged --selector whose registers do not keep the words: verdict=selector_mismatch naming the register, no go" \
    eval 'not_run selector_mismatch && grep -q " selector_mismatch 0x30370094 board=594b0103 host=00000000" "$SD/events.log"'
check "the staged runs: no ssh, scp or other stub ran" untouched

echo "== 3d. NXP's Linux asked for while /boot.scr is armed: its image never starts"
# armed SCENARIO VERB ARGS...: the real run with /boot.scr and its files on the
# partition; AO its output, ARC its exit status, AT what was typed at the prompt
armed() {
    sc=$1; shift
    FAKE_MNT=$S/mnt-armed-$(date +%s%N); mkdir -p "$FAKE_MNT/yakogl"; export FAKE_MNT
    echo script > "$FAKE_MNT/boot.scr"; printf '03/03\n' > "$FAKE_MNT/yakogl/left"; echo other > "$FAKE_MNT/yakogl/zephyr.bin"; echo tee > "$FAKE_MNT/tee.bin"
    fake "$sc"
    AO=$(real "$@" 2>&1)
    ARC=$?
    fake_end
    AT=$(sed -n 's/^uboot //p' "$FB/typed.log" | tr '\n' '|')
    AM=$FAKE_MNT
    unset FAKE_MNT
}
# still_armed: no image started, and /boot.scr and its count as they were
still_armed() { ! grep -q "the armed image started" "$FB/typed.log" && [ -e "$AM/boot.scr" ] && [ "$(cat "$AM/yakogl/left")" = 03/03 ] || { echo "rc $ARC: $AO"; cat "$FB/typed.log"; } > "$S/why"; [ ! -s "$S/why" ]; }
PAST="fatls mmc 2:1|printenv bsp_bootcmd|run sr_ir_v2_cmd|run bsp_bootcmd|"
for c in jogprompt uboot jogcold; do
    IMX8MN_FROM=linux; [ "$c" != jogcold ] || IMX8MN_FROM=power
    export IMX8MN_FROM
    armed "$c" linux
    unset IMX8MN_FROM
    check "fake linux with /boot.scr armed ($c): Linux by bsp_bootcmd, past the scan; rc 0, the script's image not started, the script and its count untouched" \
        eval '[ "$ARC" = 0 ] && hs "$AO" | grep -qx "imx8mn-linux: state=login" && hs "$AO" | grep -q " boot_scr present" && [ "$AT" = "$PAST" ] && still_armed || { echo "rc $ARC: $AO"; echo "$AT"; } > "$S/why"; [ ! -s "$S/why" ]'
done
armed jogprompt probe "$S/runs-a"
check "fake probe with /boot.scr armed: the reads, then Linux past the scan, probe_ok" \
    eval 'hs "$AO" | grep -q " verdict=probe_ok " && [ "${AT#*mmc part|}" = "$PAST" ] && still_armed'
armed jogprompt run --staged "$S/img/imx8mn.bin" "$S/runs-a" stale
check "fake run --staged with another image staged and armed: size_mismatch, no go, Linux past the scan" \
    eval 'hs "$AO" | grep -q " verdict=size_mismatch " && [ "$AT" = "$SF$PAST" ] && still_armed'
FAKE_LS=cut; export FAKE_LS
armed jogprompt linux; cut_rc=$ARC cut_at=$AT; still_armed; cut_ok=$?
FAKE_LS=error
armed jogprompt linux
unset FAKE_LS
check "fake linux when U-Boot's list lost the boot.scr line, or gives none: rc 3, linux_refused says why, only the list was typed" \
    eval '[ "$cut_rc" = 3 ] && [ "$cut_at" = "fatls mmc 2:1|" ] && [ "$cut_ok" = 0 ] && [ "$ARC" = 3 ] && [ "$AT" = "fatls mmc 2:1|" ] && hs "$AO" | grep -q " linux_refused .*may be armed" && still_armed'
FAKE_BSP='if run loadbootscript; then run bootscript; else run loadimage; run mmcboot; fi'; export FAKE_BSP
armed jogprompt linux
cp "$FB/typed.log" "$S/bsp.typed"; BRC=$ARC BOUT=$AO BAT=$AT; still_armed; bsp_ok=$?
armed jogprompt probe "$S/runs-b"
unset FAKE_BSP
check "fake linux with /boot.scr armed and a bsp_bootcmd that runs a boot script: rc 3, nothing started, the armed state and the way out named" \
    eval '[ "$BRC" = 3 ] && [ "$bsp_ok" = 0 ] && [ "$BAT" = "fatls mmc 2:1|printenv bsp_bootcmd|" ] && hs "$BOUT" | grep -q " linux_refused /boot.scr is armed .*fatrm mmc 2:1 /boot.scr.*disarm"'
check "fake probe in that state: probe_failed, boot=refused in the reads, the board said to be at the prompt" \
    eval 'hs "$AO" | grep -q " verdict=probe_failed " && grep -q " boot=refused linux=not_back" "$S"/runs-b/*/uboot-reads.txt && hs "$AO" | grep -q "was not started, the board is at U-Boot.s prompt" && still_armed'
check "the armed runs: no ssh, scp or other stub ran" untouched

echo "== 4. stage, arm, disarm: the standalone files (dry runs and the fake console)"
out=$(dry imx8mn stage "$S/img/imx8mn.bin" 2 2>&1)
rc=$?
check "imx8mn stage --dry-run: rc 0, zephyr.bin then left, an UNDO: line before each write, boot.scr not in stage" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -E "^ +(UNDO|write)" | sed "s/^ *//; s/ (.*//" | tr "\n" "|")" = "UNDO: rmdir /run/media/boot-mmcblk2p1/yakogl; sync|UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/zephyr.bin; sync|write /run/media/boot-mmcblk2p1/yakogl/zephyr.bin|UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/left; sync|write /run/media/boot-mmcblk2p1/yakogl/left|" ] && ! hs "$out" | grep -q "write .*boot.scr" && untouched'
out=$(dry imx8mn arm 2>&1)
check "imx8mn arm --dry-run: boot.scr only, with its UNDO: line, uimage.py named" \
    eval 'hs "$out" | grep -q "^    UNDO: rm -f /run/media/boot-mmcblk2p1/boot.scr; sync" && hs "$out" | grep -q "uimage.py -A arm64 -O linux -T script"'
out=$(dry imx8mn disarm 2>&1)
check "imx8mn disarm --dry-run: boot.scr removed first, then left, then zephyr.bin; no saveenv or fw_setenv" \
    eval '[ "$(hs "$out" | sed -n "s/^    run: rm -f .*\/\(boot.scr\|left\|zephyr.bin\)\$/\1/p" | tr "\n" "|")" = "boot.scr|left|zephyr.bin|" ] && ! hs "$out" | grep -qE "^ +(run|typed).*(saveenv|fw_setenv)"'
printf 'no record\n' > "$S/empty-note.md"
out=$(IMX8MN_RECORD_NOTE=$S/empty-note.md dry imx8mn stage "$S/img/imx8mn.bin" 2>&1)
rc=$?
check "imx8mn stage with no record of the present storage: refused (rc 3), nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: the board.s present storage contents are not recorded"'
for c in 100 0 07 x; do
    out=$(dry imx8mn stage "$S/img/imx8mn.bin" $c 2>&1)
    rc=$?
    [ "$rc" = 2 ] && hs "$out" | grep -q "1 to 99, at most two digits" || echo "stage $c: rc $rc" >> "$S/badcount"
done
out=$(dry imx8mn stage --table "$S/img/imx8mn.bin" 2>&1)
[ $? = 2 ] || echo "stage --table without N accepted" >> "$S/badcount"
out=$(dry imx8mn arm 100 2>&1)
[ $? = 2 ] || echo "arm 100 accepted" >> "$S/badcount"
check "imx8mn stage and arm with a count that is not 1 to 99 in at most two digits (or --table without N): rc 2" \
    eval '[ ! -e "$S/badcount" ] || { cat "$S/badcount" > "$S/why"; false; }'
out=$(dry imx8mn stage "$S/img/imx8mn.bin" 29 2>&1)
rc=$?
out2=$(dry imx8mn stage --table "$S/img/imx8mn.bin" 29 2>&1)
rc2=$?
check "imx8mn stage --dry-run with two digits: left is 3 bytes (29 boots), --table makes it 6 (29 of 29 entries)" \
    eval '[ "$rc" = 0 ] && [ "$rc2" = 0 ] && hs "$out" | grep -q "write /run/media/boot-mmcblk2p1/yakogl/left (3 bytes" &&
          hs "$out2" | grep -q "write /run/media/boot-mmcblk2p1/yakogl/left (6 bytes" && untouched'
out=$(dry imx8mn arm 29 2>&1)
check "imx8mn arm 29 --dry-run: checks that the staged count is 29 and untouched before boot.scr" \
    eval 'hs "$out" | grep -q "^    check: grep -qx -e 29 -e 29/29 /run/media/boot-mmcblk2p1/yakogl/left"'
# the cmd source itself
check "imx8mn-boot.cmd: no saveenv, no setenv; every start after a fatload and a fatwrite; Linux on any failure" \
    eval '! grep -v "^#" "$HERE/board/imx8mn-boot.cmd" | grep -qE "saveenv|setenv|fw_setenv" && grep -q "fatwrite mmc 2:1" "$HERE/board/imx8mn-boot.cmd" && tail -1 "$HERE/board/imx8mn-boot.cmd" | grep -q "booting Linux"'

# one bridge client at a time: each command its own fake console, all on one
# directory standing for the FAT partition; seq.log the commands in order
M=$S/mnt-seq; mkdir -p "$M"; echo tee > "$M/tee.bin"; : > "$S/seq.log"
export FAKE_MNT=$M
fake shell
out=$(real stage "$S/img/imx8mn.bin" 3 2>&1)
rc=$?
cat "$FB/typed.log" >> "$S/seq.log"
fake_end
fake shell
out2=$(real arm 2>&1)
rc2=$?
cat "$FB/typed.log" >> "$S/seq.log"
fake_end
check "fake stage then arm: rc 0, the files there, zephyr.bin and left and boot.scr as the host has them" \
    eval '[ "$rc" = 0 ] && [ "$rc2" = 0 ] && cmp -s "$S/img/imx8mn.bin" "$M/yakogl/zephyr.bin" && [ "$(cat "$M/yakogl/left")" = 03 ] &&
          [ "$(head -c 4 "$M/boot.scr" | od -An -tx1 | tr -d " ")" = 27051956 ] && [ ! -e "$M/boot.scr.part" ] && [ ! -e "$M/yakogl/zephyr.bin.part" ]'
check "fake stage: the sha256 of each file read back and printed, an UNDO: before each write" \
    eval 'sha=$(sha256sum "$S/img/imx8mn.bin" | cut -d" " -f1); sz=$(wc -c < "$S/img/imx8mn.bin");
          hs "$out" | grep -q "imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/zephyr.bin $sz bytes sha256 $sha read back" &&
          hs "$out2" | grep -q "^UNDO: rm -f /run/media/boot-mmcblk2p1/boot.scr; sync" &&
          [ "$(hs "$out" | grep "^UNDO: \|^imx8mn-files: /" | sed "s/ .*//" | tr "\n" "|")" = "UNDO:|UNDO:|imx8mn-files:|UNDO:|imx8mn-files:|" ] || { echo "$out" > "$S/why"; false; }'
check "fake stage and arm: the order on the console is zephyr.bin.part, left.part, boot.scr.part; nothing but the allowed lines, no saveenv" \
    eval 'o=$(grep -o "\(zephyr.bin\|left\|boot.scr\)\.part" "$S/seq.log" | awk "!s[\$0]++" | tr "\n" "|"); [ "$o" = "zephyr.bin.part|left.part|boot.scr.part|" ] &&
          ! grep -qE "saveenv|fw_setenv| mmc |fatwrite" "$S/seq.log" &&
          ! grep -o " of=[^ ]*" "$S/seq.log" | grep -qvE "^ of=(/run/media/boot-mmcblk2p1/[a-z/.]*\.(part|gz))\$"'
check "fake stage and arm: before each file's first segment one harmless exchange and the time expected" \
    eval '[ "$(printf "%s\n%s\n" "$out" "$out2" | grep -c "^imx8mn-files: sending [0-9]* bytes to /run/media/boot-mmcblk2p1/.*: about [0-9]* s (round trip [0-9.]* s)\$")" = 3 ] &&
          [ "$(sed -n "s/^shell echo yk-sync=0;.*/sync/p; s/^shell dd if=.*/dd/p" "$S/seq.log" | uniq | tr "\n" "|")" = "sync|dd|sync|dd|sync|dd|" ]'
fake shell
out=$(real stage "$S/img/imx8mn.bin" 3 2>&1)
rc=$?
fake_end
check "fake stage again: refused (already staged), rc 3, the files untouched" \
    eval '[ "$rc" = 3 ] && cmp -s "$S/img/imx8mn.bin" "$M/yakogl/zephyr.bin"'
fake shell
out=$(real disarm 2>&1)
rc=$?
cp "$FB/typed.log" "$S/disarm.log"
fake_end
check "fake disarm: rc 0, boot.scr, left, zephyr.bin and the directory gone, tee.bin still there" \
    eval '[ "$rc" = 0 ] && [ ! -e "$M/boot.scr" ] && [ ! -e "$M/yakogl" ] && [ -s "$M/tee.bin" ]'
check "fake disarm: boot.scr is removed before left, left before zephyr.bin" \
    eval 'o=$(grep "^shell> rm -f" "$S/disarm.log" | grep -o "boot.scr\|left\|zephyr.bin" | tr "\n" "|"); [ "$o" = "boot.scr|left|zephyr.bin|" ]'
unset FAKE_MNT

fake shell
mkdir -p "$FB/mnt"; echo tee > "$FB/mnt/tee.bin"
out=$(real arm 2>&1)
rc=$?
fake_end
check "fake arm with nothing staged: rc 3 and boot.scr not written" eval '[ "$rc" = 3 ] && [ ! -e "$FB/mnt/boot.scr" ]'

fake corrupt
mkdir -p "$FB/mnt"; echo tee > "$FB/mnt/tee.bin"
printf 'login\n' > /dev/null
out=$(real stage "$S/img/imx8mn.bin" 1 2>&1)
rc=$?
fake_end
check "fake stage with a wrong read-back: rc 6, FAILED named with the shas, left never written" \
    eval '[ "$rc" = 6 ] && hs "$out" | grep -q "FAILED: read-back sha256" && [ ! -e "$FB/mnt/yakogl/left" ] && [ ! -e "$FB/mnt/boot.scr" ]'

fake uboot
mkdir -p "$FB/mnt"; echo tee > "$FB/mnt/tee.bin"
out=$(real stage "$S/img/imx8mn.bin" 1 2>&1)
rc=$?
fake_end
check "fake stage with the console at U-Boot: rc 3, nothing written (no Linux shell), nothing typed at the prompt" \
    eval '[ "$rc" = 3 ] && [ ! -e "$FB/mnt/yakogl" ] && [ ! -s "$FB/typed.log" ]'
check "the staging runs: no ssh, scp or other stub ran" untouched

# gzip framing: an image that compresses goes over the console as gzip, the
# board unpacks it with gunzip and the sha256 read back is of the unpacked
# file; one that does not compress, or a small one, goes as before
cp "$S/img/imx8mn.bin" "$S/img/gz.bin"; head -c 131072 /dev/zero >> "$S/img/gz.bin"
cp "$S/img/imx8mn.bin" "$S/img/rnd.bin"; head -c 65536 /dev/urandom >> "$S/img/rnd.bin"
# (dmg: the incompressible one, one byte of its first segment lost on the way)
cp "$S/img/rnd.bin" "$S/img/dmg.bin"
for k in gz rnd dmg; do
    M=$S/mnt-$k; mkdir -p "$M"; echo tee > "$M/tee.bin"; export FAKE_MNT=$M
    case $k in dmg) fake damage ;; *) fake shell ;; esac
    out=$(real stage "$S/img/$k.bin" 1 2>&1)
    eval "rc_$k=\$?"
    eval "out_$k=\$out"
    cp "$FB/typed.log" "$S/typed-$k.log"
    fake_end
done
unset FAKE_MNT
check "fake stage of a compressible image: sent as .gz, unpacked by gunzip on the board, the file equal, no .gz or .part left" \
    eval '[ "$rc_gz" = 0 ] && cmp -s "$S/img/gz.bin" "$S/mnt-gz/yakogl/zephyr.bin" && grep -q "base64 -d >> .*zephyr.bin.gz" "$S/typed-gz.log" &&
          grep -q "gunzip -c .*zephyr.bin.gz > .*zephyr.bin.part" "$S/typed-gz.log" && ! grep -q "base64 -d >> .*zephyr.bin.part" "$S/typed-gz.log" &&
          [ -z "$(ls "$S"/mnt-gz/yakogl | grep -E "\.(gz|part)\$")" ]'
check "fake stage of a compressible image: the sha256 read back is of the unpacked file, and fewer bytes were sent than the raw image has" \
    eval 'sha=$(sha256sum "$S/img/gz.bin" | cut -d" " -f1); sz=$(wc -c < "$S/img/gz.bin");
          hs "$out_gz" | grep -q "imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/zephyr.bin $sz bytes sha256 $sha read back" &&
          grep -q "sha256sum .*zephyr.bin; echo" "$S/typed-gz.log" &&
          t=$(awk "/^shell< /{ t += \$2 } END { print t + 0 }" "$S/typed-gz.log"); [ "$t" -gt 0 ] && [ "$t" -lt $((sz / 4)) ]'
check "fake stage of an incompressible image: no gzip, no gunzip typed, the file equal" \
    eval '[ "$rc_rnd" = 0 ] && cmp -s "$S/img/rnd.bin" "$S/mnt-rnd/yakogl/zephyr.bin" && ! grep -qE "gunzip|\.gz" "$S/typed-rnd.log" &&
          grep -q "base64 -d >> .*zephyr.bin.part" "$S/typed-rnd.log"'
# segs K: the segments of zephyr.bin the shell was told to receive, in order
segs() { sed -n 's/^shell dd if=.*zephyr\.bin\.part bs=65536 seek=\([0-9]*\) .*/\1/p' "$S/typed-$1.log" | tr '\n' ' '; }
check "fake stage: one line typed a 64 KiB segment, none a chunk, nothing sent again" \
    eval '[ "$(segs rnd)" = "0 1 " ] && ! hs "$out_rnd" | grep -q " resend "'
check "fake stage with a byte of the first segment lost: that segment alone sent again and named, rc 0, the file equal" \
    eval '[ "$rc_dmg" = 0 ] && [ "$(segs dmg)" = "0 0 1 " ] && cmp -s "$S/img/dmg.bin" "$S/mnt-dmg/yakogl/zephyr.bin" &&
          [ "$(hs "$out_dmg" | grep -c " resend segment 0 of .*zephyr.bin.part, sending 1 of ")" = 1 ] && hs "$out_dmg" | grep -q " sent .*zephyr.bin.part .* segments sent again: 1\$" ||
          { echo "$out_dmg" > "$S/why"; false; }'
out=$(dry imx8mn stage "$S/img/gz.bin" 1 2>&1)
check "imx8mn stage --dry-run of a compressible image names the gzip bytes" eval 'hs "$out" | grep -q "sent as [0-9]* gzip bytes"'

echo "== 5. the console-transfer bounds, with a margin, on the bytes sent"
# loady: the measured run (named in the driver) carried 3202 blocks (3278848
# bytes) in 539 s. The bound must hold that run with its margin, and a dEQP
# image of 11.2 MB at that rate; the old fixed formula did not (size/9000+120).
# stage: console_xfer.py's own calculation; xs BYTES RTT is its answer.
xs() { python3 -I -B -c 'import importlib.util, sys
s = importlib.util.spec_from_file_location("x", sys.argv[1]); x = importlib.util.module_from_spec(s); s.loader.exec_module(x)
print(int(x.expected_seconds(int(sys.argv[2]), float(sys.argv[3]))))' "$HERE/board/console_xfer.py" "$1" "$2"; }
bl() { drv bound loady "$1" | cut -d" " -f1; }
check "driver bound loady: the measured 539 s transfer fits with half again of margin, an 11.2 MB image's 1836 s fits, and the old bound would not have" \
    eval '[ "$(bl 3278848)" -ge $((539 * 3 / 2)) ] && [ "$(bl 11200000)" -ge $((11200000 / 6100 * 3 / 2)) ] &&
          [ $((11200000 / 9000 + 120)) -lt $((11200000 / 6100)) ]'
head -c 3290928 /dev/urandom > "$S/img/rnd-3m.bin"
cp "$S/img/imx8mn.bin" "$S/img/rnd-11m.bin"; head -c 11200000 /dev/urandom >> "$S/img/rnd-11m.bin"
cp "$S/img/imx8mn.bin" "$S/img/zero-11m.bin"; head -c 11200000 /dev/zero >> "$S/img/zero-11m.bin"
check "driver bound stage: console_xfer.py's time for the bytes sent fits with half again of margin at 0.5 s a round trip, and no wait a 600-byte line is left in it" \
    eval 'set -- $(drv bound stage "$S/img/rnd-3m.bin"); [ "$2" = 3290928 ] && [ "$1" -ge $(($(xs "$2" 0.5) * 3 / 2)) ] && [ "$1" -lt $((1340 * 3 / 2)) ] &&
          set -- $(drv bound stage "$S/img/rnd-11m.bin"); [ "$2" = "$(wc -c < "$S/img/rnd-11m.bin")" ] && [ "$1" -ge $(($(xs "$2" 0.5) * 3 / 2)) ] && [ "$1" -lt $((11200000 / 2450)) ]'
check "driver bound stage: a compressible image's hold is set from its gzip bytes, not the raw size" \
    eval 'set -- $(drv bound stage "$S/img/zero-11m.bin"); [ "$2" -lt 1000000 ] && [ "$1" -lt "$(drv bound stage "$S/img/rnd-11m.bin" | cut -d" " -f1)" ]'
out=$(dry imx8mn stage "$S/img/rnd-11m.bin" 2>&1)
check "imx8mn stage --dry-run: HOLD_MAX is the driver's stage bound for the bytes sent" \
    eval 'h=$(drv bound stage "$S/img/rnd-11m.bin" | cut -d" " -f1); hs "$out" | grep -q "^DRY host\$ HOLD_MAX=$h " && untouched'
out=$(dry imx8mn run "$S/img/rnd-11m.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run: the loady bound is the driver's for the image's size" \
    eval 'x=$(bl "$(wc -c < "$S/img/rnd-11m.bin")"); hs "$out" | grep -q "after .loady. (<= $x s)" && [ ! -e "$S/logs" ]'

echo "== 6. the table form: stage --table and arm N on the fake console"
M=$S/mnt-tab; mkdir -p "$M"; echo tee > "$M/tee.bin"; export FAKE_MNT=$M
fake shell
out=$(real stage --table "$S/img/imx8mn.bin" 3 2>&1)
rc=$?
fake_end
fake shell
out2=$(real arm 4 2>&1)
rc2=$?
fake_end
fake shell
out3=$(real arm 3 2>&1)
rc3=$?
fake_end
check "fake stage --table 3: left is '03/03'; arm 4 refused (rc 3, no boot.scr), arm 3 writes boot.scr" \
    eval '[ "$rc" = 0 ] && [ "$(cat "$M/yakogl/left")" = 03/03 ] && [ "$rc2" = 3 ] && hs "$out2" | grep -q "the staged boots are not 4" &&
          [ "$rc3" = 0 ] && [ "$(head -c 4 "$M/boot.scr" | od -An -tx1 | tr -d " ")" = 27051956 ]'
fake shell
out=$(real disarm 2>&1)
rc=$?
fake_end
check "fake disarm after the table form: rc 0, nothing of ours left" eval '[ "$rc" = 0 ] && [ ! -e "$M/boot.scr" ] && [ ! -e "$M/yakogl" ]'
unset FAKE_MNT
# no gunzip on the board and a hold set for the gzip: refused before any write
M=$S/mnt-nogz; mkdir -p "$M"; echo tee > "$M/tee.bin"; export FAKE_MNT=$M
fake nogz
out=$(HOLD_MAX=700 real stage "$S/img/zero-11m.bin" 1 2>&1)
rc=$?
fake_end
unset FAKE_MNT
check "fake stage of a compressible image on a board without gunzip, the hold too short for the raw bytes: rc 3, refused before any write, the hold it needs named" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "stage REFUSED: no gunzip on the board; the raw image needs HOLD_MAX=[0-9]*; nothing written" && [ ! -e "$M/yakogl" ]'

echo "== 7. imx8mn-boot.cmd itself, boot by boot (a hush subset: fakeuboot.py)"
# The script run as U-Boot would, on a directory standing for mmc 2:1 and a
# file standing for SNVS LPGPR0..3, which keeps its words across the resets.
# After each go the image's record overwrites LPGPR1..3 (as gc_result.c
# does); when boot.scr is gone, or the script falls through, it is NXP's
# Linux. The subset is what the script uses (setexpr, mw, fatload, fatwrite,
# fatrm, test, echo, if/then/else/fi, go); any other line is an error, so a
# new command in the script needs this stand-in taught first. Its semantics
# are U-Boot's (cmd/setexpr.c: hex in, %lx out, no masking of a computed
# value; mw masks to its width; fatload reads at most its byte count).
cat > "$S/fakeuboot.py" <<'EOF'
import os, re, sys
cmd, mnt, boots = sys.argv[1], sys.argv[2], int(sys.argv[3])
opts = set(sys.argv[4:])
SNVS = 0x30370090
lp = [0xdead0002, 0x594b0103, 0x010aff05, 0]


def parse(lines):
    out, stack = [], []
    cur = out
    for ln in lines:
        t = ln.strip()
        if not t or t.startswith("#"):
            continue
        m = re.match(r"^if (.*); then$", t)
        if m:
            node = ["if", m.group(1), [], []]
            cur.append(node)
            stack.append((cur, node))
            cur = node[2]
        elif t == "else":
            cur = stack[-1][1][3]
        elif t == "fi":
            cur = stack.pop()[0]
        elif ";" in t:
            raise SystemExit("fakeuboot: a line outside the subset: %s" % t)
        else:
            cur.append(["cmd", t])
    if stack:
        raise SystemExit("fakeuboot: an if without its fi")
    return out


class Go(Exception):
    pass


def hexv(s):
    s = s[2:] if s[:2].lower() == "0x" else s
    m = re.match(r"[0-9a-fA-F]*", s).group(0)
    return int(m, 16) if m else 0


def boot(prog, log):
    mem, env = {}, {}

    def rd(a, w):
        if SNVS <= a < SNVS + 16:
            return lp[(a - SNVS) // 4]
        return int.from_bytes(bytes(mem.get(a + i, 0) for i in range(w)), "little")

    def wr(a, v, w):
        v &= (1 << (8 * w)) - 1
        if SNVS <= a < SNVS + 16:
            if "snvs-ro" not in opts:
                lp[(a - SNVS) // 4] = v
            return
        for i, b in enumerate(v.to_bytes(w, "little")):
            mem[a + i] = b

    def path(p):
        return os.path.join(mnt, p.lstrip("/"))

    def run(t):
        t = re.sub(r"\$\{(\w+)\}", lambda m: env.get(m.group(1), ""), t)
        a = t.split()
        op, w = (a[0].split(".") + [""])[:2]
        w = {"b": 1, "w": 2, "l": 4, "": 4}[w]
        if op == "echo":
            log.append(t[5:])
            return True
        if op == "setexpr":
            arg = lambda s: rd(hexv(s[1:]), w) if s.startswith("*") else hexv(s)
            if len(a) == 3:
                v = arg(a[2])
            elif len(a) == 5:
                x, y = arg(a[2]), arg(a[4])
                v = {"+": x + y, "-": x - y, "*": x * y, "/": x // y if y else 0}[a[3]]
            else:
                raise SystemExit("fakeuboot: setexpr form: %s" % t)
            env[a[1]] = "%x" % (v & (1 << 64) - 1)
            return True
        if op == "mw":
            for i in range(hexv(a[3]) if len(a) > 3 else 1):
                wr(hexv(a[1]) + i * w, hexv(a[2]), w)
            return True
        if op == "test":
            if len(a) != 4 or a[2] not in ("=", "!="):
                raise SystemExit("fakeuboot: test form: %s" % t)
            return (a[1] == a[3]) == (a[2] == "=")
        if op in ("fatload", "fatwrite", "fatrm"):
            if a[1:3] != ["mmc", "2:1"]:
                raise SystemExit("fakeuboot: not mmc 2:1: %s" % t)
            if op == "fatrm":
                if not os.path.exists(path(a[3])):
                    return False
                os.remove(path(a[3]))
                return True
            if op == "fatload":
                if not os.path.isfile(path(a[4])):
                    log.append("** Unable to read file %s **" % a[4])
                    return False
                data = open(path(a[4]), "rb").read()
                if len(a) > 5:
                    data = data[:hexv(a[5])]
                for i, b in enumerate(data):
                    mem[hexv(a[3]) + i] = b
                return True
            if "fat-ro" in opts:
                return False
            if "fat-lost" not in opts:
                open(path(a[4]), "wb").write(bytes(mem.get(hexv(a[3]) + i, 0) for i in range(hexv(a[5]))))
            return True
        if t in ("dcache off", "icache off"):
            return True
        if op == "go":
            raise Go(hexv(a[1]))
        raise SystemExit("fakeuboot: a command outside the subset: %s" % t)

    def block(nodes):
        for n in nodes:
            if n[0] == "cmd":
                run(n[1])
            else:
                block(n[2] if run(n[1]) else n[3])

    block(prog)


prog = parse(open(cmd).read().splitlines())
for k in range(1, boots + 1):
    if not os.path.exists(os.path.join(mnt, "boot.scr")):
        print("boot %d: linux (no boot.scr)" % k)
        continue
    log = []
    try:
        boot(prog, log)
        print("boot %d: linux (%s)" % (k, "; ".join(l for l in log if l.startswith("yakogl:"))))
    except Go as g:
        sel = "%08x/%08x" % (lp[1], lp[2])
        print("boot %d: go 0x%x lpgpr0=%08x sel=%s" % (k, g.args[0], lp[0], sel))
        # the image's record overwrites the selector
        lp[1], lp[2], lp[3] = 0x594b0103, 0x010aff05, 0
EOF
# ub FORM BOOTS [opts]: a partition with left = FORM, the script as boot.scr,
# booted BOOTS times; UB its lines, UBM the partition
ub() {
    UBM=$S/ub-$(date +%s%N); mkdir -p "$UBM/yakogl"
    printf "$1" > "$UBM/yakogl/left"; echo image > "$UBM/yakogl/zephyr.bin"; echo scr > "$UBM/boot.scr"
    ub_n=$2; shift 2
    UB=$(python3 -I "$S/fakeuboot.py" "$HERE/board/imx8mn-boot.cmd" "$UBM" "$ub_n" "$@" 2>&1)
}
ub '03/03\n' 5
check "boot.cmd, a table of 3: boots 1..3 go with selectors 0x53450000..02 in LPGPR2 and LPGPR1 = 0, LPGPR0 never written; then boot.scr gone, Linux" \
    eval 'e=$(printf "boot %s: go 0x60000000 lpgpr0=dead0002 sel=00000000/5345000%s\n" 1 0 2 1 3 2;
          printf "boot 4: linux (yakogl: no boots left, removing boot.scr, booting Linux; yakogl: default used up or load failed, booting Linux)\nboot 5: linux (no boot.scr)");
          [ "$UB" = "$e" ] && [ "$(cat "$UBM/yakogl/left")" = 00/03 ] && [ ! -e "$UBM/boot.scr" ] || { echo "$UB" > "$S/why"; false; }'
ub '29/29\n' 31
check "boot.cmd, a table of 29 (two digits, the tens borrowed at 20 and 10): entries 0..28 in order, one a boot, then disarmed" \
    eval 'got=$(echo "$UB" | sed -n "s/^boot [0-9]*: go .* sel=00000000\/5345\(00[0-9a-f][0-9a-f]\)$/\1/p" | while read -r h; do printf "%d " "0x$h"; done);
          [ "$got" = "$(seq -s " " 0 28) " ] && [ "$(echo "$UB" | sed -n 30p)" = "boot 30: linux (yakogl: no boots left, removing boot.scr, booting Linux; yakogl: default used up or load failed, booting Linux)" ] &&
          [ ! -e "$UBM/boot.scr" ] || { echo "$UB" > "$S/why"; false; }'
ub '02\n' 3
check "boot.cmd, the single-image form (02): two goes with LPGPR1..2 left as the image wrote them (no selector), then disarmed" \
    eval '[ "$(echo "$UB" | grep -c "^boot [12]: go 0x60000000 lpgpr0=dead0002 sel=594b0103/010aff05$")" = 2 ] &&
          case $(echo "$UB" | sed -n 3p) in *"no boots left, removing boot.scr"*) true ;; *) false ;; esac && [ "$(cat "$UBM/yakogl/left")" = 00 ] || { echo "$UB" > "$S/why"; false; }'
ub '03/03\n' 1 snvs-ro
check "boot.cmd, SNVS that does not keep the selector: no go, left not counted down, Linux" \
    eval '[ "$UB" = "boot 1: linux (yakogl: the selector did not read back from SNVS LPGPR1..2; yakogl: default used up or load failed, booting Linux)" ] &&
          [ "$(cat "$UBM/yakogl/left")" = 03/03 ] || { echo "$UB" > "$S/why"; false; }'
for o in fat-ro fat-lost; do
    ub '03/03\n' 1 $o
    case $UB in "boot 1: linux ("*"yakogl: /yakogl/left did not read back as written"*) [ "$(cat "$UBM/yakogl/left")" = 03/03 ] ;; *) false ;; esac || echo "$o: $UB" >> "$S/badwrite"
done
check "boot.cmd, a fatwrite that fails or does not reach the partition: no go, Linux" eval '[ ! -e "$S/badwrite" ] || { cat "$S/badwrite" > "$S/why"; false; }'
for f in '1\n' 'x3\n' '03/1x\n' '05/03\n' '03 03\n'; do
    ub "$f" 1
    case $UB in "boot 1: linux (yakogl: "*) [ -e "$UBM/boot.scr" ] && [ "$(cat "$UBM/yakogl/left")" = "$(printf "$f")" ] || echo "$f: $UB" >> "$S/badform" ;; *) echo "$f: $UB" >> "$S/badform" ;; esac
done
check "boot.cmd, a left that is not LL or LL/NN (one digit, not digits, more left than entries): no go, nothing written, Linux" \
    eval '[ ! -e "$S/badform" ] || { cat "$S/badform" > "$S/why"; false; }'
check "boot.cmd: the selector addresses are written in one place, LPGPR1 and LPGPR2 of SNVS_HP at 0x30370000, and LPGPR0 never" \
    eval '[ "$(grep -c "0x3037009[48]" "$HERE/board/imx8mn-boot.cmd")" = 2 ] && ! grep -v "^#" "$HERE/board/imx8mn-boot.cmd" | grep -q "0x30370090" &&
          [ "$(grep -v "^#" "$HERE/board/imx8mn-boot.cmd" | grep -c "^ *mw\.l ")" = 2 ]'

echo "== 8. tree: the whole table, staged once, one console of its boots, split per entry"
# The dEQP image (both watchdog lines, the dEQP end line) and its ELF beside it
# (tools/imx8mn-image-preflight.py reads it): one PT_LOAD at 0x60000000; the
# ELF of the refused case has a segment past 0x70000000.
TI=$S/tree-img; mkdir -p "$TI/ok" "$TI/far"
mkimg "$TI/ok/zephyr.bin" 4194304 'board: watchdog armed gc_wdog_arm: armed deqp: summary: '
cp "$TI/ok/zephyr.bin" "$TI/far/zephyr.bin"
cp "$S/img/imx8mn-gl_test.bin" "$TI/gl.bin"
printf ' gc_wdog_arm: armed\0' >> "$TI/gl.bin"
python3 -I -c '
import importlib.util, sys
sp = importlib.util.spec_from_file_location("x2pre", sys.argv[1] + "/x2-image-preflight.py")
x2 = importlib.util.module_from_spec(sp); sp.loader.exec_module(x2)
open(sys.argv[2], "wb").write(x2.make_elf([(0x60000000, 0x400000, x2.MARKER)]))
open(sys.argv[3], "wb").write(x2.make_elf([(0x60000000, 0x400000, x2.MARKER), (0x6fff0000, 0x10001, b"")]))
' "$HERE" "$TI/ok/zephyr.elf" "$TI/far/zephyr.elf"
cp "$TI/ok/zephyr.elf" "$TI/gl.elf"
TT=$HERE/cts/imx8mp-full-tree.txt
out=$(TREE_IMAGE=$TI/ok/zephyr.bin dry imx8mn tree "$TT" "$S/tree-dry" 2>&1)
rc=$?
check "imx8mn tree --dry-run: rc 0; the preflight, stage --table of the image with 29 entries, arm 29, the console of 29 boots, disarm, the split and stage 1, in that order; nothing written" \
    eval '[ "$rc" = 0 ] && o=$(hs "$out" | grep -o "imx8mn-image-preflight.py\|=== imx8mn tree: stage --table [^ ]*zephyr.bin 29\|=== imx8mn tree: arm 29\|tree <BOARD_UART> .*--entries 29\|=== imx8mn tree: disarm\|imx8mn-console-split.py --count 29\|es2_stage1" | sed "s/ [^ ]*zephyr.bin / IMG /" | tr "\n" "|") &&
          [ "$o" = "imx8mn-image-preflight.py|=== imx8mn tree: stage --table IMG 29|=== imx8mn tree: arm 29|tree <BOARD_UART> <rundir>/console.raw <rundir>/console.ts --entries 29|=== imx8mn tree: disarm|imx8mn-console-split.py --count 29|es2_stage1|" ] &&
          [ ! -e "$S/tree-dry" ] && untouched || { echo "$out" > "$S/why"; false; }'
check "imx8mn tree --dry-run: each entry bounded by the dEQP bound (720 s) plus the reset grace, and the U-Boot boot time to its go" \
    eval 'hs "$out" | grep -q "per entry <= 120 s to .yakogl: go. (the first 420 s), <= 840 s to U-Boot SPL (deqp 720 s + 120 s)"'
out=$(dry imx8mn tree "$TT" "$S/tree-dry" 2>&1)
rc=$?
check "imx8mn tree without TREE_IMAGE: rc 2, the image named as the lack" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "needs TREE_IMAGE="'
out=$(TREE_IMAGE=$TI/gl.bin TREE_ELF=$TI/gl.elf dry imx8mn tree "$TT" "$S/tree-dry" 2>&1)
rc=$?
check "imx8mn tree of an image that is not the dEQP sample's: rc 2" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is not a dEQP image"'
out=$(TREE_IMAGE=$TI/far/zephyr.bin dry imx8mn tree "$TT" "$S/tree-dry" 2>&1)
rc=$?
check "imx8mn tree of an image whose ELF ends past 0x70000000: refused by the preflight (rc 3), nothing staged" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "preflight: window FAIL" && ! hs "$out" | grep -q "stage --table" && [ ! -e "$S/tree-dry" ]'
awk '!/^#/' "$TT" "$TT" "$TT" "$TT" > "$S/tree-116.txt"
out=$(TREE_IMAGE=$TI/ok/zephyr.bin dry imx8mn tree "$S/tree-116.txt" "$S/tree-dry" 2>&1)
rc=$?
check "imx8mn tree of a table of 116 entries: rc 2 (the counted boot takes 1 to 99)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "takes 1 to 99"'

# the fake board through the whole tree: stage and arm write the partition,
# `reboot` plays boot.scr's 29 boots from it (each entry's image lines), then
# its own disarm and NXP's login; disarm is a fourth client
printf '%s\n' "dEQP-GLES2.functional.fake.ns  # the fake's one accepted NotSupported" > "$S/tree-accepted.txt"
{ for i in $(seq 0 28); do printf 'dEQP-GLES2.functional.fake.e%02d.a\ndEQP-GLES2.functional.fake.e%02d.b\n' "$i" "$i"; done
  echo dEQP-GLES2.functional.fake.ns; } > "$S/tree-mustpass.txt"
FAKE_COMMIT=$(git -C "$REPO" rev-parse --short=9 HEAD); export FAKE_COMMIT
treerun() { # treerun SCENARIO OUTDIR: the tree on a fresh partition; TM the partition, TRC the exit status, TOUT the output
    TM=$S/mnt-$1-$(date +%s%N); mkdir -p "$TM"; echo tee > "$TM/tee.bin"; export FAKE_MNT=$TM
    fake "$1"
    TOUT=$(TREE_IMAGE=$TI/ok/zephyr.bin BOARD_ACCEPTED=$S/tree-accepted.txt BOARD_MUSTPASS=$S/tree-mustpass.txt real tree "$TT" "$2" 2>&1)
    TRC=$?
    rm -f "$2.typed"; cp "$FB/typed.log" "$2.typed" 2> /dev/null
    fake_end
    unset FAKE_MNT
}
treerun tree "$S/tree-ok"
TO=$S/tree-ok
check "fake tree: rc 0, stage 1 PASS, TREE-EXIT; the board left with none of our files (boot.scr, /yakogl gone), tee.bin there" \
    eval '[ "$TRC" = 0 ] && hs "$TOUT" | grep -qx "stage1: PASS" && hs "$TOUT" | grep -qx TREE-EXIT &&
          [ ! -e "$TM/boot.scr" ] && [ ! -e "$TM/yakogl" ] && [ -s "$TM/tee.bin" ] || { echo "$TOUT" > "$S/why"; false; }'
check "fake tree: the image staged once as the table form (left 29/29), armed once with the count checked, reboot typed once, nothing typed at U-Boot" \
    eval '[ "$(grep -c "^shell> mv .*/yakogl/zephyr.bin.part " "$TO.typed")" = 1 ] && grep -A 2 "^shell dd if=.*base64 -d >> .*/yakogl/left.part" "$TO.typed" | grep -qx "shell< 8 MjkvMjkK" &&
          [ "$(grep -c "^shell> mv .*/boot.scr.part " "$TO.typed")" = 1 ] && grep -q "grep -qx -e 29 -e 29/29 " "$TO.typed" &&
          [ "$(grep -c "^shell reboot\$" "$TO.typed")" = 1 ] && ! grep -q "^uboot " "$TO.typed" || { cp "$TO.typed" "$S/why"; false; }'
# entry_file I: e<I>.console.txt of the fake tree is entry I's part only
entry_file() {
    f=$(printf "%s/e%02d.console.txt" "$TO" "$1")
    [ "$(sed -n 1p "$f")" = "# SPDX-License-Identifier: Apache-2.0" ] && sed -n 3p "$f" | grep -q "^# i.MX 8M Nano EVK console (UART2) of entry e" &&
        [ "$(grep -c "^I: deqp: selector $1\$" "$f")" = 1 ] && [ "$(grep -c "deqp: selector" "$f")" = 1 ] && sed -n 4p "$f" | grep -q "sample: build tree=" &&
        tail -1 "$f" | grep -q "sample done (0)" && ! grep -q "U-Boot\|yakogl:" "$f"
}
check "fake tree: e00..e28.console.txt, each its entry only (its selector, build line to sample done, no U-Boot line), with the three # lines" \
    eval '[ "$(ls "$TO"/e[0-9][0-9].console.txt | wc -l)" = 29 ] && [ "$(for i in $(seq 0 28); do entry_file "$i" || echo "e$i"; done)" = "" ]'
check "fake tree: tree.txt has the 29 rows and each entry a run directory <YYYYMMDD-HHMM>-eNN-<sha8>/console.txt for the gate" \
    eval 's8=$(sha256sum "$TI/ok/zephyr.bin" | cut -c1-8); [ "$(wc -l < "$TO/tree.txt")" = 29 ] && [ "$(cut -f1 "$TO/tree.txt" | sed -n 29p)" = e28 ] &&
          [ "$(ls -d "$TO"/[0-9]*-e[0-9][0-9]-"$s8" | wc -l)" = 29 ] && cmp -s "$TO/e17.console.txt" "$(ls -d "$TO"/[0-9]*-e17-"$s8")/console.txt"'
check "fake tree: the capture record (meta.txt, console.raw, console.txt, events.log): 29 entry_go and 29 entry_reset in order, boot.scr removed itself, Linux back, measured on the i.MX 8M Nano EVK" \
    eval 'c=$(ls -d "$TO"/*-tree-* | sed -n 1p); [ -s "$c/console.raw" ] && [ -s "$c/console.txt" ] &&
          [ "$(sed -n "s/^imx8mn: [0-9.]* entry_go //p" "$c/events.log" | tr "\n" " ")" = "$(seq -s " " 0 28) " ] &&
          [ "$(grep -c " entry_reset " "$c/events.log")" = 29 ] && grep -q " disarmed_self " "$c/events.log" && grep -q " linux_back" "$c/events.log" &&
          ! grep -q " entry_wrong " "$c/events.log" && grep -qx "entries=29" "$c/meta.txt" && grep -qx "disarmed=yes" "$c/meta.txt" &&
          grep -q "^measured_on=the i.MX 8M Nano EVK" "$c/meta.txt" && ! grep -rq "$FBADDR" "$TO"'
check "fake tree: slice.txt for tools/cts/log/<date>-imx8mn-gles2-<sha8>/ (board imx8mn, set gles2, listed all, the commit of the build line, the scope on the 8M Nano EVK)" \
    eval 'h=$(git -C "$REPO" rev-parse HEAD); [ "$(sed -n "4,\$p" "$TO/slice.txt" | tr "\n" "|")" = "board=imx8mn|set=gles2|commit=$h|date=$(date +%F)|result=cases|listed=all|scope=entries 0-28 of tools/cts/imx8mp-full-tree.txt, measured on the i.MX 8M Nano EVK|" ] &&
          sed -n 3p "$TO/slice.txt" | grep -q "^# $(date +%F)-imx8mn-gles2-$(printf %.8s "$h"): "'
SL=$S/tree-slice/$(date +%F)-imx8mn-gles2-$(git -C "$REPO" rev-parse --short=8 HEAD); mkdir -p "$SL"; cp "$TO/slice.txt" "$TO"/e*.console.txt "$SL/"
check "fake tree: a slice made of slice.txt and the eNN consoles reads 59 cases (slices.py cases) and passes slices.py check" \
    eval 'o=$(python3 -I "$HERE/cts/slices.py" cases "$SL" 2>&1) && hs "$o" | grep -q "cases.tsv: 59 cases from dEQP consoles (29)" &&
          python3 -I "$HERE/cts/slices.py" check "$SL" > "$S/why" 2>&1'
check "fake tree into an OUTDIR that has a tree: rc 2, nothing typed" eval 'treerun tree "$S/tree-ok"; [ "$TRC" = 2 ] && hs "$TOUT" | grep -q "never overwritten" && [ ! -s "$S/tree-ok.typed" ]'
FAKE_FAIL=7; export FAKE_FAIL
treerun tree "$S/tree-fail"
unset FAKE_FAIL
check "fake tree with a Fail in entry 7: every entry split, stage 1 FAIL (Fail 1), rc 1, disarmed" \
    eval '[ "$TRC" = 1 ] && hs "$TOUT" | grep -qx "Fail 1" && hs "$TOUT" | grep -q "^stage1: FAIL" && [ "$(ls "$S"/tree-fail/e*.console.txt | wc -l)" = 29 ] &&
          [ ! -e "$TM/boot.scr" ] && [ ! -e "$TM/yakogl" ]'
treerun treefall "$S/tree-fall"
check "fake tree whose entry 5 falls through to Linux (selector not read back): rc 6, fell_through named, disarmed (boot.scr still armed there: removed), entries 0..4 split, the rest reported missing" \
    eval '[ "$TRC" = 6 ] && hs "$TOUT" | grep -q "fell_through before entry 5: yakogl: " && [ ! -e "$TM/boot.scr" ] && [ ! -e "$TM/yakogl" ] &&
          [ "$(ls "$S"/tree-fall/e*.console.txt | wc -l)" = 5 ] && hs "$TOUT" | grep -q "entry 5 is missing" || { echo "$TOUT" > "$S/why"; false; }'
check "the tree runs: no ssh, scp or other stub ran" untouched

echo "== 9. tree --jog: the jog chain, the image staged once, one power cycle per entry"
printf 'dEQP-GLES2.functional.fake.e%02d.*\n' 0 1 2 3 > "$S/jog4.txt"
{ for i in 0 1 2 3; do printf 'dEQP-GLES2.functional.fake.e%02d.a\ndEQP-GLES2.functional.fake.e%02d.b\n' "$i" "$i"; done
  echo dEQP-GLES2.functional.fake.ns; } > "$S/jog-mustpass.txt"
out=$(unset BOARD_UART IMX8MN_UART; TREE_IMAGE=$TI/ok/zephyr.bin dry imx8mn tree --jog "$S/jog4.txt" "$S/jog-dry" 2>&1)
rc=$?
check "imx8mn tree --jog --dry-run without BOARD_UART: rc 0; the preflight, Linux, stage --table, each entry's run --staged with its selector, Linux, disarm, the reboot to the jog image, the split and stage 1, in that order; no arm, nothing written" \
    eval '[ "$rc" = 0 ] && o=$(hs "$out" | grep -o "imx8mn-image-preflight.py\|=== imx8mn tree: linux\|=== imx8mn tree: stage --table [^ ]*zephyr.bin 4\|=== imx8mn tree: arm\|=== imx8mn tree: run --staged --selector [0-9]*\|=== imx8mn tree: disarm\| leave <BOARD_UART>\|imx8mn-console-split.py --count 4\|es2_stage1" | sed "s/^=== imx8mn tree: //; s/^ //; s/ [^ ]*zephyr.bin / IMG /" | tr "\n" "|") &&
          [ "$o" = "imx8mn-image-preflight.py|linux|stage --table IMG 4|run --staged --selector 0|run --staged --selector 1|run --staged --selector 2|run --staged --selector 3|linux|disarm|leave <BOARD_UART>|imx8mn-console-split.py --count 4|es2_stage1|" ] &&
          ! hs "$out" | grep -q "write .*boot.scr" && [ ! -e "$S/jog-dry" ] && untouched || { echo "$out" > "$S/why"; false; }'
check "imx8mn tree --jog --dry-run: the power-cycle line's text for Linux, the first entry and the disarm, never at the start of a line" \
    eval '[ "$(hs "$out" | sed -n "s/^ .*prints .imx8mn-power-cycle: \(.*\). once.*/\1/p" | tr "\n" "|")" = "entry=stage cycle=1/5 within=300s|entry=e00 cycle=1/5 within=300s|entry=disarm cycle=1/5 within=300s|" ] &&
          ! hs "$out" | grep -q "^imx8mn-power-cycle:"'
# jogboard PLAN: a fresh partition (TM) and the fake board of the jog chain; one
# board for every session until jogboard_end
jogboard() {
    TM=$S/mnt-jog-$(date +%s%N); mkdir -p "$TM"; echo tee > "$TM/tee.bin"
    FAKE_MNT=$TM FAKE_PLAN=$1 FAKE_OUT=$S/jog-out-$(date +%s%N); export FAKE_MNT FAKE_PLAN FAKE_OUT; : > "$FAKE_OUT"
    fake jogtree
}
jogboard_end() { fake_end; unset FAKE_MNT FAKE_PLAN FAKE_OUT; }
# jogrun OUTDIR [TABLE [IMAGE]]: tree --jog as a process group of its own; TRC its
# exit status, TOUT the output of this session (FAKE_OUT has the board's sessions)
jogrun() {
    jr_out=$1 jr_n=$(wc -l < "$FAKE_OUT")
    BOARD_UART=$FBADDR BOARD_LOCK=$S/lock LOCK_WAIT=5 IMX8MN_WAIT=20 RUN_BOUND=20 RESET_GRACE=20 RETURN_BOUND=20 PATH="$S/stub-real:$PATH" \
        TREE_IMAGE=${3:-$TI/ok/zephyr.bin} TREE_ELF=$TI/ok/zephyr.elf BOARD_ACCEPTED=$S/tree-accepted.txt BOARD_MUSTPASS=$S/jog-mustpass.txt \
        setsid -w sh -c 'echo $$ > "$0.pid"; exec "$@" >> "$0" 2>&1' "$FAKE_OUT" "$B" imx8mn tree --jog "${2:-$S/jog4.txt}" "$jr_out" 2> /dev/null
    TRC=$?
    TOUT=$(tail -n +$((jr_n + 1)) "$FAKE_OUT")
}
# board_log: the power cycles and the images of the fake board, in order
board_log() { sed -n 's/^cycle //p; s/^image /image=/p' "$FB/typed.log" | tr '\n' '|'; }
clean() { [ ! -e "$TM/yakogl" ] && [ ! -e "$TM/boot.scr" ] && [ -s "$TM/tee.bin" ]; }
ev_of() { sed -n "s/^imx8mn: [0-9.]* $1 //p" "$2"/*-tree-*/events.log | tr '\n' '|'; }
S8=$(sha256sum "$TI/ok/zephyr.bin" | cut -c1-8)

# a whole table; the second start of e01 gives the jog image, its third no
# power; and the bridge answers busy once at every connection
FAKE_BUSY=1; export FAKE_BUSY
jogboard ccjnc
jogrun "$S/jog-ok"
unset FAKE_BUSY
cp "$FB/typed.log" "$S/jog-ok.typed"; JLOG=$(board_log)
jogboard_end
JO=$S/jog-ok; JC=$(ls -d "$JO"/*-tree-* 2> /dev/null)
check "fake tree --jog: rc 0, stage 1 PASS, TREE-EXIT; nothing of ours left on the partition" \
    eval '[ "$TRC" = 0 ] && hs "$TOUT" | grep -qx "stage1: PASS" && hs "$TOUT" | grep -qx TREE-EXIT && clean || { echo "rc $TRC"; echo "$TOUT"; } > "$S/why"; [ ! -s "$S/why" ]'
check "fake tree --jog: a power cycle for each line that names the entry, one image per entry in table order; the jog image and a start without U-Boot SPL each ask again for the same entry" \
    eval '[ "$JLOG" = "c entry=stage|c entry=e00|image=0|j entry=e01|n entry=e01|c entry=e01|image=1|c entry=e02|image=2|c entry=e03|image=3|c entry=disarm|" ] &&
          hs "$TOUT" | grep -qx "imx8mn-power-cycle: entry=e01 cycle=3/5 within=20s" && ! grep -q "lines at cycle\|before SPL" "$S/jog-ok.typed" || { echo "$JLOG" > "$S/why"; false; }'
check "fake tree --jog: each missed cycle in the events log with its reason, its run kept under missed/, the started entries named" \
    eval '[ "$(ev_of cycle_missed "$JO")" = "e01 1/5 jog_started missed/e01-1|e01 2/5 no_autoboot missed/e01-2|" ] && [ -s "$JC/missed/e01-1/events.log" ] &&
          [ "$(ev_of entry_started "$JO" | tr "|" "\n" | cut -d" " -f1-3 | tr "\n" "|")" = "e00 cycle 1/5|e01 cycle 3/5|e02 cycle 1/5|e03 cycle 1/5|" ] || { cat "$JC/events.log" > "$S/why"; false; }'
check "fake tree --jog: the image staged once, boot.scr never written, no environment or storage line typed at the prompt, reboot typed once, the board left at its jog image" \
    eval '[ "$(grep -c "^shell> mv .*/yakogl/zephyr.bin.part " "$JO.typed")" = 1 ] && ! grep -q "boot.scr.part" "$JO.typed" && ! grep "^uboot " "$JO.typed" | grep -qE "env save|setenv|saveenv|write|^uboot boot" &&
          [ "$(grep -c "^shell reboot\$" "$JO.typed")" = 1 ] && [ "$(tail -1 "$JO.typed")" = "shell reboot" ] && grep -qx "back_to=jog" "$JC/meta.txt" && grep -qx "done=yes" "$JC/meta.txt" || { cat "$JO.typed" > "$S/why"; false; }'
check "fake tree --jog: OUTDIR as the old form's: tree.txt, e00..e03.console.txt (each its entry, with the three # lines), a run directory per entry with its own verdict, the capture, slice.txt" \
    eval '[ "$(cut -f1 "$JO/tree.txt" | tr "\n" " ")" = "e00 e01 e02 e03 " ] && [ "$(ls "$JO"/e*.console.txt | wc -l)" = 4 ] && [ "$(TO=$JO; for i in 0 1 2 3; do entry_file "$i" || echo "e$i"; done)" = "" ] &&
          [ "$(ls -d "$JO"/[0-9]*-e[0-9][0-9]-"$S8" | wc -l)" = 4 ] && [ "$(cat "$JO"/[0-9]*-e0?-"$S8"/INDEX.txt | grep -c "^verdict: .* verdict=done ")" = 4 ] &&
          [ -s "$JC/console.raw" ] && [ -s "$JC/console.txt" ] && grep -qx "commit=$(git -C "$REPO" rev-parse HEAD)" "$JO/slice.txt" && ! grep -rq "$FBADDR" "$JO"'
check "fake tree --jog: a busy bridge is tried again, and no entry lost to it" eval 'grep -q " console_busy" "$(ls -d "$JO"/*-e02-*)/events.log" && ! grep -q " no_console " "$JC/events.log"'
jogboard c
jogrun "$S/jog-ok"; JRC=$TRC
mkdir "$S/jog-old"; cp "$S/jog-ok/tree.txt" "$S/jog-old/"
jogrun "$S/jog-old"
JLOG=$(cat "$FB/typed.log")
jogboard_end
check "fake tree --jog into an OUTDIR with a finished session, or with a tree.txt of the old form: rc 2, nothing typed" \
    eval '[ "$JRC" = 2 ] && [ "$TRC" = 2 ] && hs "$TOUT" | grep -q "never overwritten" && [ -z "$JLOG" ]'

# e01 hangs: its record stands, the next entry's power cycle ends the hang
jogboard cch
jogrun "$S/jog-hang"; JLOG=$(board_log)
jogboard_end
check "fake tree --jog, an image that hangs: recorded (verdict no_reset) and never run again, the next entries run, disarmed; the split and stage 1 say e01 is cut short, rc 1" \
    eval '[ "$TRC" = 1 ] && [ "$JLOG" = "c entry=stage|c entry=e00|image=0|h entry=e01|image=1|c entry=e02|image=2|c entry=e03|image=3|c entry=disarm|" ] && clean &&
          grep -q "^verdict: .* verdict=no_reset " "$S"/jog-hang/*-e01-"$S8"/INDEX.txt && hs "$TOUT" | grep -q "entry 1 is cut short" && hs "$TOUT" | grep -q "^stage1: FAIL (.*e01" &&
          [ "$(ls "$S"/jog-hang/e*.console.txt | wc -l)" = 3 ] || { echo "rc $TRC $JLOG"; echo "$TOUT"; } > "$S/why"; [ ! -s "$S/why" ]'

# a Fail is a result: not run again
FAKE_FAIL=2; export FAKE_FAIL
jogboard c
jogrun "$S/jog-fail"; JLOG=$(board_log)
jogboard_end
unset FAKE_FAIL
check "fake tree --jog with a Fail in entry 2: run once, stage 1 FAIL (Fail 1), rc 1" \
    eval '[ "$TRC" = 1 ] && hs "$TOUT" | grep -qx "Fail 1" && [ "$JLOG" = "c entry=stage|c entry=e00|image=0|c entry=e01|image=1|c entry=e02|image=2|c entry=e03|image=3|c entry=disarm|" ]'

# the limit, then the same command: on from e01, the image not staged again
jogboard ccjjjjj
jogrun "$S/jog-limit"
JRC=$TRC; JOUT=$TOUT; JLOG=$(board_log); JST=$(ls "$TM/yakogl" 2> /dev/null | tr '\n' ' ')
cp "$TI/ok/zephyr.bin" "$S/img/jog-other.bin"; printf x >> "$S/img/jog-other.bin"
jogrun "$S/jog-limit" "$S/jog4.txt" "$S/img/jog-other.bin"; IRC=$TRC; IOUT=$TOUT
sed 's/e03/e04/' "$S/jog4.txt" > "$S/jog4b.txt"
jogrun "$S/jog-limit" "$S/jog4b.txt"; BRC=$TRC; BOUT=$TOUT
JLOG2=$(board_log)
jogrun "$S/jog-limit"
JLOG3=$(board_log); cp "$FB/typed.log" "$S/jog-limit.typed"
jogboard_end
check "fake tree --jog, five power cycles for e01 that all start the jog image: rc 7, no sixth, no other entry, each in the events log, the image left staged and the way on named" \
    eval '[ "$JRC" = 7 ] && [ "$JLOG" = "c entry=stage|c entry=e00|image=0|j entry=e01|j entry=e01|j entry=e01|j entry=e01|j entry=e01|" ] && [ "$JST" = "left zephyr.bin " ] &&
          [ "$(ev_of cycle_missed "$S/jog-limit" | grep -o "e01 ./5 jog_started" | tr "\n" "|")" = "e01 1/5 jog_started|e01 2/5 jog_started|e01 3/5 jog_started|e01 4/5 jog_started|e01 5/5 jog_started|" ] &&
          hs "$JOUT" | grep -q "stopped (rc 7) with 1 of 4 entries recorded. The same command continues" || { echo "rc $JRC $JLOG"; echo "$JOUT"; } > "$S/why"; [ ! -s "$S/why" ]'
check "fake tree --jog continued with another image: refused (rc 3), the image named, no power cycle asked" \
    eval '[ "$IRC" = 3 ] && hs "$IOUT" | grep -q "REFUSED: .* was started with another image" && ! hs "$IOUT" | grep -q "^imx8mn-power-cycle:" && [ "$JLOG2" = "$JLOG" ]'
check "fake tree --jog continued with another table: refused (rc 3), no power cycle asked" \
    eval '[ "$BRC" = 3 ] && hs "$BOUT" | grep -q "REFUSED: .* was started with another table" && ! hs "$BOUT" | grep -q "^imx8mn-power-cycle:"'
check "fake tree --jog continued after the limit: goes on at e01 without staging again, e00 not run again, rc 0" \
    eval '[ "$TRC" = 0 ] && [ "$JLOG3" = "${JLOG}c entry=e01|image=1|c entry=e02|image=2|c entry=e03|image=3|c entry=disarm|" ] && [ "$(grep -c "^shell> mv .*/zephyr.bin.part " "$S/jog-limit.typed")" = 1 ] ||
          { echo "rc $TRC $JLOG3"; echo "$TOUT"; } > "$S/why"; [ ! -s "$S/why" ]'

# killed twice: at e01's U-Boot SPL (its image not started), then half way
# through e02's image (started: it stands)
jogboard ccscg
jogrun "$S/jog-kill"; JRC=$TRC
jogrun "$S/jog-kill"; IRC=$TRC
jogrun "$S/jog-kill"; JLOG=$(board_log)
jogboard_end
check "fake tree --jog killed before e01's image started, then during e02's: each time the same command goes on at the first entry without a record; no image runs twice" \
    eval '[ "$JRC" = 137 ] && [ "$IRC" = 137 ] && [ "$JLOG" = "c entry=stage|c entry=e00|image=0|s entry=e01|c entry=e01|image=1|g entry=e02|image=2|c entry=e03|image=3|c entry=disarm|" ] ||
          { echo "rc $JRC $IRC $TRC $JLOG"; echo "$TOUT"; } > "$S/why"; [ ! -s "$S/why" ]'
check "fake tree --jog after the kills: e01's empty run under missed/, e02's cut-off run given its verdict and kept, rc 1 (cut short), disarmed" \
    eval '[ "$TRC" = 1 ] && [ "$(ev_of cycle_missed "$S/jog-kill")" = "e01 - interrupted missed/e01-1|" ] && [ "$(ev_of entry_interrupted "$S/jog-kill")" = "e02|" ] &&
          grep -q "^verdict: .* verdict=no_reset " "$S"/jog-kill/*-e02-"$S8"/INDEX.txt && hs "$TOUT" | grep -q "entry 2 is cut short" || { echo "rc $TRC"; echo "$TOUT"; } > "$S/why"; [ ! -s "$S/why" ]'

# an image that does not read the selector runs entry 0 every time
FAKE_NOSEL=1; export FAKE_NOSEL
jogboard c
jogrun "$S/jog-nosel"; JLOG=$(board_log)
jogboard_end
unset FAKE_NOSEL
check "fake tree --jog of an image that does not take the selector: stopped at e01 (rc 6), the Kconfig named" \
    eval '[ "$TRC" = 6 ] && [ "$JLOG" = "c entry=stage|c entry=e00|image=0|c entry=e01|image=0|" ] && hs "$TOUT" | grep -q "e01.s image ran entry 0: .*SNVS_KEEP_LPGPR0"'
# files of someone else's on the partition
jogboard c
mkdir "$TM/yakogl"; echo other > "$TM/yakogl/zephyr.bin"
jogrun "$S/jog-taken"; JLOG=$(board_log); JST=$(cat "$TM/yakogl/zephyr.bin")
jogboard_end
check "fake tree --jog with a file staged already: rc 3, no entry run, the file as it was" \
    eval '[ "$TRC" = 3 ] && [ "$JLOG" = "c entry=stage|" ] && [ "$JST" = other ] && hs "$TOUT" | grep -q "disarm removes them"'
# an earlier session's script still armed: the way to Linux for the stage does not
# start it; the stage refuses, and disarm from that Linux removes it
jogboard c
mkdir "$TM/yakogl"; echo other > "$TM/yakogl/zephyr.bin"; printf '03/03\n' > "$TM/yakogl/left"; echo script > "$TM/boot.scr"
jogrun "$S/jog-armed"; JRC=$TRC
out=$(real disarm 2>&1)
rc=$?
JLOG=$(board_log); cp "$FB/typed.log" "$S/jog-armed.typed"
check "fake tree --jog with /boot.scr armed: Linux up in one power cycle, the stage refused (rc 3), the armed image not started; then disarm: rc 0, all of it removed" \
    eval '[ "$JRC" = 3 ] && [ "$JLOG" = "c entry=stage|" ] && ! grep -q "the armed image started" "$S/jog-armed.typed" && [ "$rc" = 0 ] && clean || { echo "rc $JRC $rc $JLOG"; echo "$TOUT"; echo "$out"; } > "$S/why"; [ ! -s "$S/why" ]'
jogboard_end
FAKE_LS=error; export FAKE_LS
jogboard c
jogrun "$S/jog-nols"; JLOG=$(board_log)
jogboard_end
unset FAKE_LS
check "fake tree --jog when U-Boot cannot list the partition: rc 3 after one power cycle, linux_refused in the events, not five cycles" \
    eval '[ "$TRC" = 3 ] && [ "$JLOG" = "c entry=stage|" ] && ev_of linux_refused "$S/jog-nols" | grep -q "^stage "'
check "the tree --jog runs: no ssh, scp or other stub ran" untouched

part_end
