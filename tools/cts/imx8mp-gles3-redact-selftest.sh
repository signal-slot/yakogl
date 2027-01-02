#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-redact-selftest.sh (the board-record redactor and the committed i.MX8MP logs clean)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-redact-selftest.sh
#
# Selftest of imx8mp-gles3-redact.py: --check reports file:line and pattern name without the matched text and
# exits 1, a clean tree exits 0 with 'redact: <n> files clean', --fix rewrites to <tty>/<addr>/<login>, the
# patterns equal the acceptance grep's, and the committed tools/cts/log/*-imx8mp-* directories are clean.
# Samples are built by concatenation. Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/imx8mp-gles3-redact.py
case "${TMPDIR:-$PWD}" in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "refusing a scratch dir under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "${TMPDIR:-$PWD}/gles3-redact-selftest.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
nfail=0 nok=0
ok() { echo "ok: $*"; nok=$((nok + 1)); }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }

tty="/dev/""ttyUSB0"
acm="/dev/""ttyACM1"
addr="10.1.2"".3"
addrp="192.168.0"".7:2222"
login="abc""@""host.example"

mkdir -p "$tmp/clean/sub" "$tmp/dirty"
printf 'Pass 12\nFail 0\nversion 1.2 and /dev/null\n' > "$tmp/clean/a.txt"
printf 'ok\n' > "$tmp/clean/sub/b.txt"
printf '\0\1\2%s\n' "$addr" > "$tmp/clean/bin.dat"
printf 'line1\nport %s here\nx\n' "$tty" > "$tmp/dirty/t.txt"
printf '%s\nconnect %s and %s\n' "$acm" "$addr" "$addrp" > "$tmp/dirty/u.txt"
printf 'mail %s ok\n' "$login" > "$tmp/dirty/l.txt"

out=$(python3 -I "$tool" --check "$tmp/clean" 2>&1); rc=$?
if [ $rc -eq 0 ] && [ "$out" = "redact: 2 files clean" ]; then ok "clean tree, binary skipped"; else bad "clean: rc=$rc out=$out"; fi

out=$(python3 -I "$tool" --check "$tmp/dirty" 2>&1); rc=$?
if [ $rc -eq 1 ]; then ok "dirty tree exits 1"; else bad "dirty rc=$rc"; fi
for want in "t.txt:2: tty" "u.txt:1: tty" "u.txt:2: addr" "l.txt:1: login"; do
    if grep -qF -- "$want" <<<"$out"; then ok "reports $want"; else bad "missing $want in: $out"; fi
done
for leak in "$tty" "$acm" "$addr" "192.168" "abc@" "host.exa"; do
    if grep -qF -- "$leak" <<<"$out"; then bad "output leaks matched text"; else ok "no leak"; fi
done

python3 -I "$tool" --fix "$tmp/dirty" >/dev/null 2>&1; rc=$?
if [ $rc -eq 0 ]; then ok "--fix exits 0"; else bad "--fix rc=$rc"; fi
cat "$tmp/dirty/t.txt" "$tmp/dirty/u.txt" "$tmp/dirty/l.txt" > "$tmp/all"
for want in "port <tty> here" "connect <addr> and <addr>" "mail <login> ok"; do
    if grep -qF -- "$want" "$tmp/all"; then ok "fixed: $want"; else bad "fix lacks: $want"; fi
done
if python3 -I "$tool" --check "$tmp/dirty" >/dev/null 2>&1; then ok "clean after --fix"; else bad "still dirty after --fix"; fi

# the patterns are the acceptance grep's: byte-identical text, same verdict on samples
acc='/dev/tty(USB|ACM)|([0-9]{1,3}\.){3}[0-9]{1,3}(:[0-9]+)?|[A-Za-z0-9._-]+@[A-Za-z0-9-]+\.[A-Za-z]'
pyacc=$(python3 -I -c '
import importlib.util, sys
s = importlib.util.spec_from_file_location("r", sys.argv[1])
m = importlib.util.module_from_spec(s)
s.loader.exec_module(m)
print("|".join(p for _, p, _ in m.PATTERNS))' "$tool")
if [ "$pyacc" = "$acc" ]; then ok "patterns byte-identical to the acceptance grep"; else bad "pattern text differs"; fi
mkdir -p "$tmp/m"   # (a dotless a@b is flagged by the X2 login pattern, beyond the grep, so it is not a sample here)
for s in "$tty" "$acm" "$addr" "$addrp" "$login" "1.2.3" "x/dev/ttyS0"; do
    printf '%s\n' "$s" > "$tmp/m/s.txt"
    grep -EIq -- "$acc" "$tmp/m/s.txt"; g=$?
    python3 -I "$tool" --check "$tmp/m" >/dev/null 2>&1; p=$?
    if [ $((g + p)) -eq 1 ]; then ok "grep and tool agree"; else bad "grep/tool differ (g=$g p=$p)"; fi
done

# Armadillo-X2 shapes: each is flagged under its pattern name, none leaks into the output, --fix cleans them
# and legitimate X2 content is not flagged. Samples are concatenated so this file holds no real value.
mkdir -p "$tmp/x2" "$tmp/x2ok"
printf 'ssh root''@''armadillo-x2 up\n'                      > "$tmp/x2/login.txt"
printf 'host x2-lab.tail1a2b3c.ts''.net ok\n'                > "$tmp/x2/tailnet.txt"
printf 'peer 100.64.''12.34 up\n'                            > "$tmp/x2/cgnat.txt"
printf 'ip fd7a:115c:''a1e0::1234 up\n'                      > "$tmp/x2/ipv6.txt"
printf 'ip 2001:db8:0:0:''0:0:0:1 up\n'                      > "$tmp/x2/ipv6b.txt"
printf 'ether 00:11:22:''33:44:55 up\n'                      > "$tmp/x2/mac.txt"
printf 'console /dev/serial/by-id/usb-FTDI_FT232R_A50285BI-if00-port0\n' > "$tmp/x2/byid.txt"
printf 'usb-FTDI_FT232R_A50285BI-''if00-port0\n'             > "$tmp/x2/usbname.txt"
printf 'iSerial 3 A50285BI\n'                                > "$tmp/x2/iserial.txt"
printf 'ID_SERIAL_SHORT=A50285BI\n'                          > "$tmp/x2/idserial.txt"
printf 'port rfc2217:''//console-host:4001\n'                > "$tmp/x2/rfc.txt"
printf 'uart /dev/''ttymxc1 opened\n'                            > "$tmp/x2/mxc.txt"
printf 'UNDO: podman start demo''-app-7\n'                    > "$tmp/x2/undo.txt"
printf 'undo=podman stop -t 5 demo''-app-7\n'                 > "$tmp/x2/stop.txt"
printf 'verdict=ok containers_stopped=demo''-a,demo-b\n'      > "$tmp/x2/cstop.txt"
printf 'app_back=demo''-app-7 running again after the jump\n' > "$tmp/x2/back.txt"
printf 'demohost''-x2:~# uname\n'                             > "$tmp/x2/prompt.txt"
printf 'demohost''-x2 login: \n'                              > "$tmp/x2/getty.txt"
printf 'SerialNumber: ZQ9XR7T2\n'                           > "$tmp/x2/sn.txt"
printf 'SerialNumber=ZQ9X''R7T2 next\n'                        > "$tmp/x2/sn2.txt"
printf 'demohost.lab.example''.org login: \n'                  > "$tmp/x2/gettyfq.txt"
printf 'demohost.lab.example''.org:~# uname\n'                 > "$tmp/x2/promptfq.txt"
out=$(python3 -I "$tool" --check "$tmp/x2" 2>&1); rc=$?
if [ $rc -eq 1 ]; then ok "X2 tree exits 1"; else bad "X2 rc=$rc"; fi
for want in "login.txt:1: login" "tailnet.txt:1: tailnet" "cgnat.txt:1: addr" "ipv6.txt:1: ipv6" "ipv6b.txt:1: ipv6" \
            "mac.txt:1: mac" "byid.txt:1: tty" "usbname.txt:1: usbserial" "iserial.txt:1: usbserial" \
            "idserial.txt:1: usbserial" "rfc.txt:1: url" "mxc.txt:1: ttymxc" "undo.txt:1: container" \
            "stop.txt:1: container" "cstop.txt:1: container" "back.txt:1: container" "prompt.txt:1: prompt" \
            "getty.txt:1: prompt" "sn.txt:1: usbserial" "sn2.txt:1: usbserial" "gettyfq.txt:1: prompt" "promptfq.txt:1: prompt"; do
    if grep -qF -- "$want" <<<"$out"; then ok "X2 reports $want"; else bad "X2 missing $want"; fi
done
for leak in armadillo-x2 tail1a2b3c 100.64 fd7a 2001:db8 00:11:22 A50285BI console-host ttymxc1 demo-app demo-a demohost ZQ9X lab.example; do
    if grep -qF -- "$leak" <<<"$out"; then bad "X2 output leaks $leak"; else ok "X2 no leak of $leak"; fi
done
python3 -I "$tool" --fix "$tmp/x2" >/dev/null 2>&1
if grep -qxF 'SerialNumber: <serial>' "$tmp/x2/sn.txt" && grep -qxF 'SerialNumber=<serial> next' "$tmp/x2/sn2.txt"; then ok "--fix keeps the SerialNumber keyword, replaces the value"; else bad "SerialNumber --fix result"; fi
if python3 -I "$tool" --check "$tmp/x2" >/dev/null 2>&1; then ok "X2 clean after --fix"; else bad "X2 still dirty after --fix"; fi
if grep -rqE 'armadillo-x2|tail1a2b3c|A50285BI|console-host|fd7a|00:11:22|demo-app|demohost|ttymxc1|ZQ9X|lab\.example' "$tmp/x2"; then bad "X2 --fix left a tail"; else ok "X2 --fix left no tail"; fi
cat > "$tmp/x2ok/a.txt" <<'EOT'
staging in /tmp/yakogl-kexec, window 0x60000000 size 0x10000000
record words 0xdeadbeef 00000000 ffffffff
sha256 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
time 12:34:56 std::vector dEQP-GLES3.functional.shaders.x
console=ttymxc1,115200 root=/dev/mmcblk2p2
UNDO: podman start <name>   # one line per name listed
app_back not read: Linux did not come back
Last login: Mon on ttyS0
EOT
if python3 -I "$tool" --check "$tmp/x2ok" >/dev/null 2>&1; then ok "legitimate X2 content not flagged"; else bad "legitimate X2 content flagged"; fi

# a MAC address is joined by one separator throughout: a time range ('hh:mm:ss-hh:mm:ss', six digit pairs) is not
# one, and stays as it is; made-up addresses in both forms and both cases are reported and replaced
mkdir -p "$tmp/time" "$tmp/mac"
printf 'Session 04:35:56-''04:40:08 UTC,\n23:59:58-''00:00:07\n' > "$tmp/time/s.txt"
cp "$tmp/time/s.txt" "$tmp/time.orig"
if python3 -I "$tool" --check "$tmp/time" >/dev/null 2>&1; then ok "a time range is clean"; else bad "a time range is reported"; fi
python3 -I "$tool" --fix "$tmp/time" >/dev/null 2>&1
if cmp -s "$tmp/time/s.txt" "$tmp/time.orig"; then ok "--fix leaves a time range"; else bad "--fix changed a time range"; fi
printf 'a 02:ab:cd:''ef:12:34 b\na 02:AB:CD:''EF:12:34 b\na 02-ab-cd-''ef-12-34 b\na 02-AB-CD-''EF-12-34 b\n' > "$tmp/mac/s.txt"
out=$(python3 -I "$tool" --check "$tmp/mac" 2>/dev/null)
for n in 1 2 3 4; do
    if grep -q ":$n: mac\$" <<<"$out"; then ok "address form $n reported"; else bad "address form $n not reported"; fi
done
python3 -I "$tool" --fix "$tmp/mac" >/dev/null 2>&1
if [ "$(cat "$tmp/mac/s.txt")" = "$(printf 'a <mac> b\n%.0s' 1 2 3 4)" ]; then ok "--fix replaces both address forms"; else bad "--fix of the address forms"; fi

# the c8 grep finds nothing in a --fix output of the X2 samples
if grep -rEIn '/dev/tty(USB|ACM)|([0-9]{1,3}\.){3}[0-9]{1,3}(:[0-9]+)?|[A-Za-z0-9._-]+@[A-Za-z0-9-]+\.[A-Za-z]' "$tmp/x2" >/dev/null; then
    bad "c8 grep finds a hit after --fix of X2 samples"; else ok "c8 grep clean after --fix of X2 samples"; fi

# check c8 ($acc above), alternative by alternative: for each sample the c8 grep and --check agree, a hit is
# reported under its pattern's name and the c8 grep finds nothing after --fix; the 'none' samples are version
# strings, device names and fragments c8 itself does not flag. Documentation ranges and example.invalid only,
# concatenated like the samples above.
mkdir -p "$tmp/c8"
c8case() {  # want name text
    rm -f "$tmp/c8"/*
    printf '%s\n' "$3" > "$tmp/c8/s.txt"
    grep -EIq -- "$acc" "$tmp/c8/s.txt"; local g=$?
    local out p
    out=$(python3 -I "$tool" --check "$tmp/c8" 2>&1); p=$?
    if [ "$1" = hit ]; then
        if [ $g -eq 0 ] && [ $p -eq 1 ] && grep -q ":1: $2\$" <<<"$out"; then ok "c8 $2 flagged: $3"; else bad "c8 $2 not flagged (g=$g p=$p): $3"; fi
        python3 -I "$tool" --fix "$tmp/c8" >/dev/null 2>&1
        if grep -EIq -- "$acc" "$tmp/c8/s.txt"; then bad "c8 $2: grep still hits after --fix"; else ok "c8 $2: clean after --fix"; fi
    else
        if [ $g -ne 0 ] && [ $p -eq 0 ]; then ok "c8 not flagged: $3"; else bad "c8 flagged by grep or tool (g=$g p=$p): $3"; fi
    fi
}
d="/dev/"; at="@"; doc="192.0.2"
c8case hit tty "a ${d}ttyUSB0 b"
c8case hit tty "a ${d}ttyACM12 b"
c8case hit tty "${d}ttyUSB"
c8case hit addr "host $doc.7 up"
c8case hit addr "host $doc.7:2222 up"
c8case hit addr "$doc.7:1"
c8case hit addr "version 1.2.3"".4 here"
c8case hit addr "ip 999.999.999"".999"
c8case hit addr "x$doc.7y"
c8case hit addr "me$at$doc.7"
c8case hit login "me${at}example.invalid"
c8case hit login "ssh -o X=1 me${at}host.example.invalid"
c8case hit login "a.b-c_d${at}e-f.gh"
c8case hit login "<me${at}host.example.invalid>"
c8case none none "version 1.2.3 and 1.2 and 4.6.0"
c8case none none "${d}ttyS0 ${d}null ${d}tty"
c8case none none "user$at and ${at}host and 1$at and $at"
c8case none none "$doc and $doc.x and 1.2.3."
c8case none none "commit 6dd73c16f029 sha 0123456789abcdef"

# the two accepted forms: the dEQP version after 'vulkan-cts-' and the <user@board> / <user@host> placeholders.
# --check passes them and --fix keeps them; anything else on the same line is still reported and fixed.
mkdir -p "$tmp/acc" "$tmp/accbad"
ver="vulkan-cts-1.3.4"".0"
ph="<user${at}board> <user${at}host>"
printf 'dEQP Core %s-555-g93bca018 started\n%s.\nBOARD_HOST=%s \\\n' "$ver" "$ver" "$ph" > "$tmp/acc/s.txt"
cp "$tmp/acc/s.txt" "$tmp/acc.orig"
if python3 -I "$tool" --check "$tmp/acc" >/dev/null 2>&1; then ok "dEQP version and placeholders pass"; else bad "version or placeholder flagged"; fi
python3 -I "$tool" --fix "$tmp/acc" >/dev/null 2>&1
if cmp -s "$tmp/acc/s.txt" "$tmp/acc.orig"; then ok "--fix keeps them"; else bad "--fix changed an accepted form"; fi
printf '%s-555 peer %s.7\n%s me%sexample.invalid\n' "$ver" "$doc" "$ph" "$at" > "$tmp/accbad/s.txt"
out=$(python3 -I "$tool" --check "$tmp/accbad" 2>&1)
if grep -q ':1: addr$' <<<"$out" && grep -q ':2: login$' <<<"$out"; then ok "a hit beside an accepted form is reported"; else bad "hit beside an accepted form lost: $out"; fi
python3 -I "$tool" --fix "$tmp/accbad" >/dev/null 2>&1
if [ "$(cat "$tmp/accbad/s.txt")" = "$ver-555 peer <addr>
$ph <login>" ]; then ok "--fix rewrites the hit and keeps the accepted form"; else bad "--fix beside an accepted form"; fi
for s in "$ver:22" "$ver.5" "vulkan-cts $doc.7" "opengl-cts-$doc.7" "<user${at}t6>" "<me${at}board>" "user${at}board" \
        "<user${at}board.example.invalid>" "<user${at}board"; do
    printf '%s\n' "$s" > "$tmp/accbad/s.txt"
    if python3 -I "$tool" --check "$tmp/accbad" >/dev/null 2>&1; then bad "accepted: $s"; else ok "still reported: $s"; fi
done

# a glmark2 frame dump: 600 rows of 1600 base64 characters are checked in seconds (they were quadratic in the
# row's length: 0.17 s a row), and a hit beside or after such rows is still found
mkdir -p "$tmp/dump" "$tmp/dumphit"
python3 -I - "$tmp" <<'PY'
import base64, os, sys
rows = ["glmark2-fb: %d %04x %s" % (y, y, base64.b64encode(bytes((x * 7 + y) & 255 for x in range(1200))).decode())
        for y in range(600)]
open(os.path.join(sys.argv[1], "dump", "console.txt"), "w").write("\n".join(rows) + "\n")
tail = ["mail abc" + "@" + "host.example", "name board.tail1234" + ".ts" + ".net up", rows[0] + " x" + "@" + "y.zz"]
open(os.path.join(sys.argv[1], "dumphit", "console.txt"), "w").write("\n".join(rows[:50] + tail) + "\n")
PY
t0=$(date +%s)
if python3 -I "$tool" --check "$tmp/dump" >/dev/null 2>&1; then ok "a frame dump's rows are clean"; else bad "a frame dump's rows are reported"; fi
t1=$(date +%s)
if [ $((t1 - t0)) -le 30 ]; then ok "600 dump rows checked in $((t1 - t0)) s"; else bad "600 dump rows took $((t1 - t0)) s (quadratic again)"; fi
out=$(python3 -I "$tool" --check "$tmp/dumphit" 2>/dev/null)
if [ "$(grep -c ':51: login$' <<<"$out")" = 2 ] && grep -q ':52: tailnet$' <<<"$out" && [ "$(grep -c ':53: login$' <<<"$out")" = 2 ]; then
    ok "hits after and on dump rows are still found"; else bad "hits after dump rows: $out"; fi
cp "$tmp/dump/console.txt" "$tmp/dump.orig"
t0=$(date +%s)
python3 -I "$tool" --fix "$tmp/dump" "$tmp/dumphit" >/dev/null 2>&1
t1=$(date +%s)
if [ $((t1 - t0)) -le 30 ] && cmp -s "$tmp/dump.orig" "$tmp/dump/console.txt"; then ok "--fix leaves 600 clean dump rows as they are, in $((t1 - t0)) s"
else bad "--fix of 600 clean dump rows: $((t1 - t0)) s, or the rows changed"; fi
if python3 -I "$tool" --check "$tmp/dumphit" >/dev/null 2>&1 && grep -q '^mail <login> ok$\|^mail <login>$' "$tmp/dumphit/console.txt" &&
    grep -q '^name <host> up$' "$tmp/dumphit/console.txt" && head -n 50 "$tmp/dumphit/console.txt" | cmp -s - <(head -n 50 "$tmp/dump.orig"); then
    ok "--fix rewrites the hits after dump rows and no row"; else bad "--fix after dump rows"; fi

# committed i.MX8MP logs, if any
set -- "$here"/log/*-imx8mp-*
if [ -e "$1" ]; then
    if python3 -I "$tool" --check "$@" >/dev/null; then ok "committed i.MX8MP logs clean"; else bad "committed i.MX8MP logs have hits"; fi
else
    ok "no committed i.MX8MP logs yet"
fi

echo "redact selftest: $nok ok, $nfail failed"
[ $nfail -eq 0 ]
