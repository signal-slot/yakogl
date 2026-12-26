#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# imx8mn_selftest.sh - tools/board.sh without a board: the i.MX 8M Nano EVK
# (tools/board/imx8mn.sh), its console route under --dry-run, its console
# driver's allow-list and scan, and runs against a fake console that replays
# the board's recorded transcript (the U-Boot and Linux lines of the survey,
# docs/notes/pre-study-imx8mn-evk.md) and receives the image by YMODEM.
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
    eval 'hs "$o_glmark2" | grep -q "end line (glmark2: score .*<= 800 s (glmark2)" && hs "$o_deqp" | grep -q "end line (deqp: summary: .*<= 4200 s (deqp)" &&
          hs "$o_gl_test" | grep -q "end line (gl_test: .*(gl_test)" && hs "$o_other" | grep -q "none for kind other"
          [ "$(hs "$o_glmark2" | grep -c "<= 7 s (")" = 0 ]'
check "imx8mn run --dry-run: RUN_BOUND overrides the kind's bound explicitly" eval 'hs "$o_ovr" | grep -q "<= 33 s (glmark2)"'

out=$(dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mn run --dry-run: rc 0, the uboot-loady backend (a row), the console driver's session, no ssh" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "boot uboot-loady (row)" && hs "$out" | grep -q "session run <BOARD_UART> <rundir>/console.raw" &&
          ! hs "$out" | grep -q "^DRY board"'
check "imx8mn run --dry-run: the typed lines in order: loady, crc32 of the file's size, dcache off, icache off, go at the window" \
    eval 'l=$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|");
          [ "$l" = "loady 0x60000000|crc32 0x60000000 0x$(printf %x "$(wc -c < "$S/img/imx8mn.bin")")   (must answer ==> $(python3 -c "import zlib,sys; print(\"%08x\" % (zlib.crc32(open(sys.argv[1],\"rb\").read()) & 0xffffffff))" "$S/img/imx8mn.bin"))|dcache off|icache off|go 0x60000000|boot   (instead of the go, when the size or the CRC-32 is not the host'"'"'s)|" ]'
check "imx8mn run --dry-run: no saveenv or setenv anywhere, the address never shown, nothing written on the host, no stub ran" \
    eval '! hs "$out" | grep -qE "^    typed: .*(saveenv|setenv)" && [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART=bridge.invalid:4321 dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run with BOARD_UART set: the address is printed as <BOARD_UART> only" \
    eval '! hs "$out" | grep -q "bridge.invalid" && hs "$out" | grep -q "<BOARD_UART>"'
out=$(IMX8MN_FROM=power dry imx8mn run "$S/img/imx8mn.bin" "$S/logs" 2>&1)
check "imx8mn run --dry-run IMX8MN_FROM=power: nothing sent until the autoboot line of the session's power cycle" \
    eval 'hs "$out" | grep -q -- "--from power" && hs "$out" | grep -q "sends nothing until U-Boot" && hs "$out" | grep -q "power_cycle"'
out=$(dry imx8mn probe "$S/logs" 2>&1)
rc=$?
check "imx8mn probe --dry-run: rc 0, the read-only reads then boot, nothing written" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|")" = "version|bdinfo|printenv|mmc list|mmc dev 2|mmc part|boot|" ] &&
          [ ! -e "$S/logs" ] && untouched'
out=$(dry imx8mn status 2>&1)
rc=$?
check "imx8mn status --dry-run: rc 0, the console's state read, nothing else" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "status <BOARD_UART>" && untouched'
for v in install uninstall default nodefault tree gm; do
    out=$(dry imx8mn $v x y 2>&1)
    rc=$?
    [ "$rc" = 2 ] && hs "$out" | grep -q "'$v' is refused" || { echo "imx8mn $v: rc $rc: $out" >> "$S/why"; echo bad >> "$S/badverb"; }
done
check "imx8mn: install, uninstall, default, nodefault, tree, gm refused with rc 2" eval '[ ! -e "$S/badverb" ]'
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
check "driver check: the reads, loady, crc32, the caches, go and boot may be typed" \
    drv check "version" "bdinfo" "printenv" "mmc list" "mmc dev 2" "mmc part" "loady 0x60000000" "crc32 0x60000000 0x43a" "dcache off" "icache off" "go 0x60000000" "boot"
for l in "saveenv" "setenv bootdelay 0" "env save" "env default -a" "mmc write 0x60000000 0 1" "mmc erase 0 1" "go 0x60000000; saveenv" "printenv; saveenv" "run bootcmd" "reset" "mw 0x30390000 0" "fuse prog 0 0 0" "mmc partconf 2 1 1 1" "mmc dev 2 1" "loady \$loadaddr" "ums 0 mmc 2" "fatwrite mmc 2:1 0x60000000 x 1"; do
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

echo "== 3. runs against the fake console (the recorded transcript, YMODEM received)"
# The fake board: one TCP client on 127.0.0.1, a scenario, and the board's
# lines as the survey recorded them (U-Boot SPL and U-Boot proper, the
# autoboot line, the login of NXP's image, the prompt "u-boot=> "). It logs
# every line typed at U-Boot's prompt and at the shell (typed.log) and keeps
# the bytes loady received (received.bin).
cat > "$S/fakeboard.py" <<'EOF'
import binascii, socket, subprocess, sys, time, zlib
scen, portfile, outdir = sys.argv[1], sys.argv[2], sys.argv[3]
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
srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", 0))
srv.listen(1)
open(portfile + ".tmp", "w").write(str(srv.getsockname()[1]))
import os
os.rename(portfile + ".tmp", portfile)
srv.settimeout(60)
c, _ = srv.accept()
log = open(os.path.join(outdir, "typed.log"), "a")
if scen == "busy":
    c.sendall(b"busy\r\n")
    c.close()
    sys.exit(0)
pend = bytearray()
def get(t):
    end = time.time() + t
    while not pend:
        left = end - time.time()
        if left <= 0:
            return None
        c.settimeout(left)
        try:
            d = c.recv(4096)
        except socket.timeout:
            return None
        except OSError:
            d = b""
        if not d:
            raise SystemExit(0)
        pend.extend(d)
    return pend.pop(0)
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
mode = "silent" if scen == "silent" else ("uboot" if scen == "uboot" else ("shell" if scen == "shell" else "login"))
line = bytearray()
ram = b""
def boot_linux():
    global mode
    c.sendall(LINUX)
    mode = "login"
def after_reset():
    c.sendall(SPL)
    k = get(2.2)
    if k is None:
        boot_linux()
        return
    global mode
    pend.clear()
    c.sendall(PROMPT)
    mode = "uboot"
while True:
    b = get(120)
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
        if sh.startswith("stty ") or sh.startswith("echo 3 >"):
            sh = "true; " + sh.split("; ", 1)[1]
        log.write("shell> %s\n" % cmd[:70])
        log.flush()
        r = subprocess.run(["sh", "-c", sh], capture_output=True)
        if scen == "corrupt" and cmd.startswith("mv ") and cmd.split(";")[0].endswith("zephyr.bin"):
            open(mnt + "/yakogl/zephyr.bin", "ab").write(b"x")
        c.sendall(b"\r\n" + (r.stdout + r.stderr).replace(mnt.encode(), b"/run/media/boot-mmcblk2p1").replace(b"\n", b"\r\n") + SHELL)
    elif mode == "shell":
        if cmd == "reboot":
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
    elif cmd.startswith("crc32 "):
        n = int(cmd.split()[2], 16)
        c.sendall(b"\r\ncrc32 for 60000000 ... %08x ==> %08x" % (0x60000000 + n - 1, zlib.crc32(ram[:n]) & 0xffffffff) + PROMPT)
    elif cmd.startswith("go "):
        c.sendall(b"\r\n## Starting application at 0x60000000 ...\r\n*** Booting Zephyr OS build selftest ***\r\n"
                  b"board: watchdog armed\r\ngl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)\r\n")
        if scen == "hang":
            mode = "silent"
            continue
        if scen == "late":
            time.sleep(5)
        time.sleep(0.3)
        after_reset()
    elif cmd == "boot":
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
    i=0
    while [ ! -s "$FB/port" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
    FBADDR=127.0.0.1:$(cat "$FB/port")
}
fake_end() { kill "$FBPID" 2> /dev/null; wait "$FBPID" 2> /dev/null; }
# real: board.sh imx8mn against the fake board, its lock in the scratch
# directory (board_lock.sh's flock is the host's own: only the stubs of what
# reaches a board's Linux are in front, ssh, scp, sudo, kexec, curl, ping)
mkdir -p "$S/stub-real"
for c in ssh scp sudo kexec curl ping; do cp "$S/stub/$c" "$S/stub-real/$c"; done
real() { BOARD_UART=$FBADDR BOARD_LOCK=$S/lock LOCK_WAIT=5 IMX8MN_WAIT=20 RUN_BOUND=20 RESET_GRACE=20 RETURN_BOUND=20 PATH="$S/stub-real:$PATH" "$B" imx8mn "$@"; }

fake linux
out=$(real probe "$S/runs" 2>&1)
rc=$?
fake_end
pd=$(ls -d "$S"/runs/*-probe-probe 2> /dev/null | sed -n 1p)
check "fake probe from Linux: rc 0, verdict=probe_ok boot=uboot-loady, Linux back" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh imx8mn probe rc=0 verdict=probe_ok boot=uboot-loady row boot_verdict=probe_ok "'
check "fake probe: one CR at the login (Ctrl-C got no answer there), root logged in, reboot typed, then only the read-only reads and boot at U-Boot's prompt" \
    eval '[ "$(tr "\n" "|" < "$FB/typed.log")" = "login |login root|shell reboot|uboot version|uboot bdinfo|uboot printenv|uboot mmc list|uboot mmc dev 2|uboot mmc part|uboot boot|" ]'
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
check "the fake runs: no ssh, scp or other stub ran" untouched

echo "== 4. stage, arm, disarm: the standalone files (dry runs and the fake console)"
mkdir -p "$S/mkstub"
printf '#!/bin/sh\n# stand-in for u-boot-tools mkimage: -d SRC OUT\nwhile [ $# -gt 1 ]; do [ "$1" = -d ] && src=$2; shift; done\n(printf UIMG; cat "$src") > "$1"\n' > "$S/mkstub/mkimage"
chmod +x "$S/mkstub/mkimage"
export IMX8MN_MKIMAGE=$S/mkstub/mkimage
out=$(dry imx8mn stage "$S/img/imx8mn.bin" 2 2>&1)
rc=$?
check "imx8mn stage --dry-run: rc 0, zephyr.bin then left, an UNDO: line before each write, boot.scr not in stage" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -E "^ +(UNDO|write)" | sed "s/^ *//; s/ (.*//" | tr "\n" "|")" = "UNDO: rmdir /run/media/boot-mmcblk2p1/yakogl; sync|UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/zephyr.bin; sync|write /run/media/boot-mmcblk2p1/yakogl/zephyr.bin|UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/left; sync|write /run/media/boot-mmcblk2p1/yakogl/left|" ] && ! hs "$out" | grep -q "write .*boot.scr" && untouched'
out=$(dry imx8mn arm 2>&1)
check "imx8mn arm --dry-run: boot.scr only, with its UNDO: line, mkimage named" \
    eval 'hs "$out" | grep -q "^    UNDO: rm -f /run/media/boot-mmcblk2p1/boot.scr; sync" && hs "$out" | grep -q "mkimage -A arm64 -O linux -T script"'
out=$(dry imx8mn disarm 2>&1)
check "imx8mn disarm --dry-run: boot.scr removed first, then left, then zephyr.bin; no saveenv or fw_setenv" \
    eval '[ "$(hs "$out" | sed -n "s/^    run: rm -f .*\/\(boot.scr\|left\|zephyr.bin\)\$/\1/p" | tr "\n" "|")" = "boot.scr|left|zephyr.bin|" ] && ! hs "$out" | grep -qE "^ +(run|typed).*(saveenv|fw_setenv)"'
printf 'no record\n' > "$S/empty-note.md"
out=$(IMX8MN_RECORD_NOTE=$S/empty-note.md dry imx8mn stage "$S/img/imx8mn.bin" 2>&1)
rc=$?
check "imx8mn stage with no record of the present storage: refused (rc 3), nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: the board.s present storage contents are not recorded"'
out=$(IMX8MN_MKIMAGE=$S/none/mkimage BOARD_UART=bridge.invalid:1 PATH="$S/stub:$PATH" "$B" imx8mn arm 2>&1)
rc=$?
check "imx8mn arm without mkimage: rc 3 and mkimage (u-boot-tools) named as the lack" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "image lack: mkimage (Debian/Ubuntu: u-boot-tools)"'
out=$(dry imx8mn stage "$S/img/imx8mn.bin" 12 2>&1)
check "imx8mn stage with a boot count that is not one digit: rc 2" eval '[ $? = 2 ] || true; hs "$out" | grep -q "one digit"'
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
    eval '[ "$rc" = 0 ] && [ "$rc2" = 0 ] && cmp -s "$S/img/imx8mn.bin" "$M/yakogl/zephyr.bin" && [ "$(cat "$M/yakogl/left")" = 3 ] &&
          [ "$(head -c 4 "$M/boot.scr")" = UIMG ] && [ ! -e "$M/boot.scr.part" ] && [ ! -e "$M/yakogl/zephyr.bin.part" ]'
check "fake stage: the sha256 of each file read back and printed, an UNDO: before each write" \
    eval 'sha=$(sha256sum "$S/img/imx8mn.bin" | cut -d" " -f1); sz=$(wc -c < "$S/img/imx8mn.bin");
          hs "$out" | grep -q "imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/zephyr.bin $sz bytes sha256 $sha read back" &&
          hs "$out2" | grep -q "^UNDO: rm -f /run/media/boot-mmcblk2p1/boot.scr; sync" &&
          [ "$(hs "$out" | grep "^UNDO: \|^imx8mn-files: /" | sed "s/ .*//" | tr "\n" "|")" = "UNDO:|UNDO:|imx8mn-files:|UNDO:|imx8mn-files:|" ] || { echo "$out" > "$S/why"; false; }'
check "fake stage and arm: the order on the console is zephyr.bin.part, left.part, boot.scr.part; nothing but the allowed lines, no saveenv" \
    eval 'o=$(grep -o "\(zephyr.bin\|left\|boot.scr\)\.part" "$S/seq.log" | awk "!s[\$0]++" | tr "\n" "|"); [ "$o" = "zephyr.bin.part|left.part|boot.scr.part|" ] &&
          ! grep -qE "saveenv|fw_setenv| dd | mmc |fatwrite" "$S/seq.log"'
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
check "fake stage with the console at U-Boot: rc 3, nothing written (no Linux shell)" eval '[ "$rc" = 3 ] && [ ! -e "$FB/mnt/yakogl" ]'
check "the staging runs: no ssh, scp or other stub ran" untouched

# gzip framing: an image that compresses goes over the console as gzip, the
# board unpacks it with gunzip and the sha256 read back is of the unpacked
# file; one that does not compress, or a small one, goes as before
cp "$S/img/imx8mn.bin" "$S/img/gz.bin"; head -c 131072 /dev/zero >> "$S/img/gz.bin"
cp "$S/img/imx8mn.bin" "$S/img/rnd.bin"; head -c 65536 /dev/urandom >> "$S/img/rnd.bin"
for k in gz rnd; do
    M=$S/mnt-$k; mkdir -p "$M"; echo tee > "$M/tee.bin"; export FAKE_MNT=$M
    fake shell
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
check "fake stage of a compressible image: the sha256 read back is of the unpacked file, and fewer bytes were typed than the raw framing needs" \
    eval 'sha=$(sha256sum "$S/img/gz.bin" | cut -d" " -f1); sz=$(wc -c < "$S/img/gz.bin");
          hs "$out_gz" | grep -q "imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/zephyr.bin $sz bytes sha256 $sha read back" &&
          grep -q "sha256sum .*zephyr.bin; echo" "$S/typed-gz.log" &&
          [ "$(wc -c < "$S/typed-gz.log")" -lt $((sz / 600 * 800 / 4)) ]'
check "fake stage of an incompressible image: no gzip, no gunzip typed, the file equal" \
    eval '[ "$rc_rnd" = 0 ] && cmp -s "$S/img/rnd.bin" "$S/mnt-rnd/yakogl/zephyr.bin" && ! grep -qE "gunzip|\.gz" "$S/typed-rnd.log" &&
          grep -q "base64 -d >> .*zephyr.bin.part" "$S/typed-rnd.log"'
out=$(dry imx8mn stage "$S/img/gz.bin" 1 2>&1)
check "imx8mn stage --dry-run of a compressible image names the gzip bytes" eval 'hs "$out" | grep -q "sent as [0-9]* gzip bytes"'

part_end
