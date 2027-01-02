#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# selftest.sh - stage.sh and prompt-go.sh's dry run without a board.
#
#   bash driver/tools/uboot-t6/selftest.sh
#
# An `ssh` first in PATH plays the board: it runs the command it is given
# with bash on this host, with /boot, /proc/device-tree and
# /sys/kernel/kexec_loaded moved under a temporary directory, `id -u`
# answering 0, and it logs every command. It refuses a command that would
# reboot. The checks:
#
# - stage.sh stages, checks and undoes an image on a made-up /boot; the stock
#   files keep their bytes throughout; the fingerprint names a stock file
#   changed behind its back; it refuses a name U-Boot's prompt would not
#   take; and every command it sent is in the short list of what it may
#   write (install, cat into the .part file, chmod, mv, sync, rm -rf of
#   /boot/yakogl), with no block device, dd, module or reboot in any.
# - prompt-go.sh's dry run on a made-up image: refuses an image whose entry
#   lacks T6:G, refuses one that is not staged, and on a staged one prints
#   the commands and exits 0 without a reboot; takes gl_test and deqp, and
#   a dEQP image's wait is its own WDT0 bound; --go refuses without T6_HAND or T6_POWER=lease:<id>
#   and with a T6_UART that is no tty.
# - prompt-reads.sh (prompt-lib.sh is shared): its dry run and the same two
#   refusals, with its own self-test answered by a fake python3.
# - both with T6_UART=rfc2217://<host>:<port>: the dry runs say so without
#   connecting, --go goes through t6-uart-rfc2217.py, and no output names
#   the address.
# - prompt-lib.sh's exit_when_back, the runners' last step, with a fake
#   board(): a tool code that says "no Linux login on the UART" becomes the
#   code of the login seen when ssh finds a new boot_id, and stays when it
#   finds none (issue #11874); other codes are as before; the two runners
#   call it with their codes.
# - prompt-go.sh's own exit codes 3 (an image refused), 40 (a bad rfc2217
#   address) and 1 (no Armbian back); 41 has no case without a board (see
#   the comment at its check).
# - prompt-lib.sh's reboot_and_wait_tool with a fake board() and a process
#   in the tool's place: the file that ends the tool's wait on a silent UART
#   is made on a new boot_id only, and both runners hand that file to their
#   tool (issue #11943).
#
# The last line: "uboot-t6 selftest: N checks run, F failed", with ", check
# lines not run: ..." when a check line of this file did not run.
set -u
here=$(cd "$(dirname "$0")" && pwd)
run=0
failed=0
# The lines of this file whose check has run. Every line that calls check
# must be in it at the end: a check that a condition skipped fails the
# test, and no count is kept by hand.
declare -A ran=()
check() { # <what> <0 = ok>
	run=$((run + 1))
	ran[${BASH_LINENO[0]}]=1
	if [ "$2" = 0 ]; then
		echo "$1 ok"
	else
		echo "$1 FAIL"
		failed=$((failed + 1))
	fi
}

# What is waited for here is an event (a file, a port, a question asked),
# never a time in which it should have come: how long it takes is the host's
# load. Only an event that never comes ends at HANG seconds, and its check
# fails.
HANG=120

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The fake board's root has "yakogl" in its path on purpose: the gate's
# TMPDIR in CI has it too (~/.cache/yakogl/tmp), and a check that looked for
# the staged directory by that word alone failed there and nowhere else.
root=$tmp/yakogl/board
mkdir -p "$root/boot/dtb/rockchip" "$root/dt" "$tmp/fakebin"
printf 'friendlyarm,nanopc-t6\0rockchip,rk3588\0' >"$root/dt/compatible"
echo 0 >"$root/kexec_loaded"
printf 'kernel' >"$root/boot/Image"
printf 'dtb' >"$root/boot/dtb/rockchip/rk3588-nanopc-t6.dtb"
printf 'script' >"$root/boot/boot.scr"
ln -s boot.scr "$root/boot/boot.link"     # Armbian's /boot has links (Image, uInitrd, dtb)
stock() { (cd "$root/boot" && find . -path ./yakogl -prune -o -type f -print0 | sort -z | xargs -0 sha256sum); }
stock_before=$(stock)

cat >"$tmp/fakebin/ssh" <<EOF
#!/bin/bash
cmd=\${!#}
printf '%s\n---\n' "\$cmd" >>"\${SSH_LOG:-$tmp/ssh.log}"
case "\$cmd" in *reboot*) exit 1 ;; esac
# FAKE_DURING_COPY: a stock file changes while stage.sh copies the image.
case "\$cmd" in *"cat > /boot/yakogl/"*) [ -z "\${FAKE_DURING_COPY:-}" ] || printf x >>"$root/boot/boot.scr" ;; esac
cmd=\${cmd//\/proc\/device-tree/$root/dt}
cmd=\${cmd//\/sys\/kernel\/kexec_loaded/$root/kexec_loaded}
cmd=\${cmd//\/boot/$root/boot}
exec bash -c "id() { echo 0; }; \$cmd"
EOF
# prompt-lib.sh gives a command on the board 30 s, for a board that does not
# answer. The fake one answers: only the hang bound ends it.
printf '#!/bin/sh\nshift\nexec "%s" "%s" "$@"\n' "$(command -v timeout)" "$HANG" >"$tmp/fakebin/timeout"
chmod +x "$tmp/fakebin/ssh" "$tmp/fakebin/timeout"
fake() { PATH=$tmp/fakebin:$PATH BOARD_HOST=root@t6.invalid "$@" 2>&1; }
# prompt-go.sh's commands go to a log of their own.
fake_go() { SSH_LOG=$tmp/go.log fake bash "$here/prompt-go.sh" "$@"; }

# A made-up image: the arm64 Image magic, the watchdog marker, the lines
# prompt-go.sh looks for, as the real ones are in the image.
mkimg() { # <file> [extra line] [lifetime_s]
	{
		head -c 56 /dev/zero
		printf 'ARM\x64'
		head -c 4 /dev/zero
		printf 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s %s; alive_s 5; proof 0; load 0x10000000\0' "${3:-60}"
		printf 'board: watchdog armed\0'
		[ -z "${2:-}" ] || printf '%s\0' "$2"
		head -c 4096 /dev/zero
	} >"$1"
}
mkimg "$tmp/t6_hello.bin" 'T6:G go: SCTLR_EL2 '
fp=$tmp/boot.fingerprint

# ---- stage.sh -----------------------------------------------------------------
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
check "stage: exit 0, the copy is the image (rc $rc)" \
	"$([ "$rc" = 0 ] && cmp -s "$tmp/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"; echo $?)"
check "stage: the fingerprint was written before the copy: the 3 stock files and the stock link" \
	"$([ "$(wc -l <"$fp")" = 4 ] && grep -q 'boot.link -> boot.scr$' "$fp" && ! grep -qF "$root/boot/yakogl" "$fp"; echo $?)"
check "stage: no .part file is left, the mode is 0644" \
	"$([ ! -e "$root/boot/yakogl/.t6_hello.bin.part" ] && [ "$(stat -c %a "$root/boot/yakogl/t6_hello.bin")" = 644 ]; echo $?)"
check "stage: the stock files keep their bytes" "$([ "$(stock)" = "$stock_before" ]; echo $?)"
out=$(fake bash "$here/stage.sh" check "$tmp/t6_hello.bin" "$fp")
rc=$?
check "check: exit 0 (rc $rc)" "$([ "$rc" = 0 ] && grep -q 'still match' <<<"$out"; echo $?)"
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
check "stage again over the same fingerprint: exit 0 (rc $rc)" "$([ "$rc" = 0 ]; echo $?)"

# prompt-go.sh's dry run, while the image is staged.
out=$(fake_go "$tmp/t6_hello.bin" t6_hello)
rc=$?
check "prompt-go dry run: exit 0 and the plan (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'ext4load mmc 0:1 0x10000000 /boot/yakogl/t6_hello.bin' <<<"$out" &&
		grep -qF 'go 0x10000000' <<<"$out" && grep -qF 'dry run: nothing was written' <<<"$out"; echo $?)"
# the probes with a picture are taken too; t6_display is not (it adopts
# what only Linux leaves)
for p in t6_cold triangle; do
	out=$(fake_go "$tmp/t6_hello.bin" "$p")
	rc=$?
	check "prompt-go dry run: probe $p is taken (rc $rc)" \
		"$([ "$rc" = 0 ] && grep -qF "its verdict ($p, T6_ROUTE=uboot)" <<<"$out"; echo $?)"
done
# gl_test and a dEQP row image are taken, judged by their summary lines
for p in gl_test deqp; do
	out=$(fake_go "$tmp/t6_hello.bin" "$p")
	rc=$?
	check "prompt-go dry run: probe $p is taken, judged by its summary lines (rc $rc)" \
		"$([ "$rc" = 0 ] && grep -qF "its verdict ($p, by its summary lines)" <<<"$out" &&
			grep -qF 'dry run: nothing was written' <<<"$out"; echo $?)"
done
# the wait is the image's own bound: a dEQP row image fed for 600 s (TOP 13,
# a 23 s period) ends by 600 + 23 + 60 s after go; the staged copy is
# swapped for it only for this dry run, then the staged image is put back
mkdir "$tmp/life"
mkimg "$tmp/life/t6_hello.bin" 'T6:G go: SCTLR_EL2 ' 600
cp "$tmp/life/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"
out=$(fake_go "$tmp/life/t6_hello.bin" deqp)
rc=$?
cp "$tmp/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"
check "prompt-go dry run: a dEQP image fed for 600 s waits its own 683 s after go (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'lifetime 600 s, proof 0: the image ends by 683 s after go at the latest' <<<"$out"; echo $?)"
# an image of a6957f560 or later also carries the feeder's first-feed line,
# which starts like the marker: it is taken (session uboot-s1d refused every
# probe for it); two arm markers are still refused
mkdir "$tmp/feed"
mkimg "$tmp/feed/t6_hello.bin" 'T6:G go: SCTLR_EL2 '
printf 'yakogl-wdt: nanopc_t6 first feed at %%lld ms\0' >>"$tmp/feed/t6_hello.bin"
cp "$tmp/feed/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"
out=$(fake_go "$tmp/feed/t6_hello.bin" t6_cold)
rc=$?
check "prompt-go dry run: the first-feed line beside the marker is taken (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'dry run: nothing was written' <<<"$out"; echo $?)"
printf 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s 90; alive_s 5; proof 0; load 0x10000000\0' >>"$tmp/feed/t6_hello.bin"
cp "$tmp/feed/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"
out=$(fake_go "$tmp/feed/t6_hello.bin" t6_cold)
rc=$?
cp "$tmp/t6_hello.bin" "$root/boot/yakogl/t6_hello.bin"
check "prompt-go dry run: two arm markers are refused (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF "no single 'yakogl-wdt: nanopc_t6' marker" <<<"$out"; echo $?)"
out=$(fake_go "$tmp/t6_hello.bin" t6_display)
rc=$?
check "prompt-go: t6_display is not a probe of the go route (rc $rc)" "$([ "$rc" = 2 ]; echo $?)"
mkdir "$tmp/nog"
mkimg "$tmp/nog/t6_hello.bin"
out=$(fake_go "$tmp/nog/t6_hello.bin" t6_hello)
rc=$?
check "prompt-go: an image without T6:G is refused (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF 'has no T6:G line' <<<"$out"; echo $?)"
mkimg "$tmp/t6_other.bin" 'T6:G go: SCTLR_EL2 '
out=$(fake_go "$tmp/t6_other.bin" t6_hello)
rc=$?
check "prompt-go: an image that is not staged is refused (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF 'stage it first' <<<"$out"; echo $?)"
out=$(fake_go "$tmp/t6_hello.bin" t6_nonesuch)
rc=$?
check "prompt-go: an unknown probe is usage (rc $rc)" "$([ "$rc" = 2 ]; echo $?)"
# --go's own refusals before the board lock (prompt-lib.sh's uart_ready among
# them), and never a reboot
out=$(fake_go "$tmp/t6_hello.bin" t6_hello --go)
rc=$?
check "prompt-go --go: refused without T6_HAND (rc $rc)" "$([ "$rc" = 3 ] && grep -qF 'needs a power lease or a person' <<<"$out"; echo $?)"
: >"$tmp/not-a-tty"
out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty fake_go "$tmp/t6_hello.bin" t6_hello --go)
rc=$?
check "prompt-go --go: a T6_UART that is no character device is refused (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF 'is not a character device' <<<"$out"; echo $?)"

# prompt-reads.sh, which shares prompt-lib.sh: its dry run and its refusals.
# A python3 first in PATH answers the reads' own self-test (a minute; it
# runs in board_lock_selftest.sh), gives t6-uart-rfc2217.py the hang bound in
# place of its 5 s to connect and to negotiate (the listener below does
# answer, when the host lets it), and passes everything else on.
real_py=$(command -v python3)
cat >"$tmp/patient.py" <<'PY'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("t6_uart_rfc2217", sys.argv[2])
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
m.CONNECT_S = m.NEGOTIATE_S = float(sys.argv[1])
sys.exit(m.main(sys.argv[2:]))
PY
cat >"$tmp/fakebin/python3" <<PY
#!/bin/bash
for a in "\$@"; do [ "\$a" = --self-test ] && { echo "prompt-reads self-test: 1 checks run, 0 failed"; exit 0; }; done
case "\$1 \$2" in "-I "*/t6-uart-rfc2217.py) shift; exec "$real_py" -I -B "$tmp/patient.py" "$HANG" "\$@" ;; esac
exec "$real_py" "\$@"
PY
chmod +x "$tmp/fakebin/python3"
fake_reads() { SSH_LOG=$tmp/go.log fake bash "$here/prompt-reads.sh" "$@"; }
out=$(fake_reads)
rc=$?
check "prompt-reads dry run: exit 0, the plan, the state read (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'md.l 0xfd7c083c 1' <<<"$out" && grep -qF 'board: NanoPC-T6, up' <<<"$out" &&
		grep -qF 'dry run: nothing was written' <<<"$out"; echo $?)"
out=$(fake_reads --go)
rc=$?
check "prompt-reads --go: refused without T6_HAND or T6_POWER (rc $rc)" "$([ "$rc" = 3 ] && grep -qF 'needs a power lease or a person' <<<"$out"; echo $?)"
out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty fake_reads --go)
rc=$?
check "prompt-reads --go: a T6_UART that is no character device is refused (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF 'is not a character device' <<<"$out"; echo $?)"

# The power rule both runners and preflight.sh share (prompt-lib.sh's
# t6_power_form): refused with neither set or a malformed T6_POWER, accepted
# with a lease or a person; the record line says which form held.
for who in prompt-go prompt-reads; do
	if [ $who = prompt-go ]; then run_who() { fake_go "$tmp/t6_hello.bin" t6_hello --go; }
	else run_who() { fake_reads --go; }; fi
	: >"$tmp/not-a-tty"
	out=$(T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty run_who)
	rc=$?
	check "$who --go: neither T6_POWER nor T6_HAND is refused (rc $rc)" "$([ "$rc" = 3 ] && grep -qF 'needs a power lease or a person' <<<"$out"; echo $?)"
	out=$(T6_POWER=lease-x T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty run_who)
	rc=$?
	check "$who --go: a malformed T6_POWER is refused (rc $rc)" "$([ "$rc" = 3 ] && grep -qF 'not lease:<resource id>' <<<"$out"; echo $?)"
	out=$(T6_POWER=lease:x T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty run_who)
	rc=$?
	check "$who --go: T6_POWER=lease:x passes the power rule (rc $rc)" "$([ "$rc" = 3 ] && ! grep -qF 'needs a power lease' <<<"$out" && grep -qF 'is not a character device' <<<"$out"; echo $?)"
	out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$tmp/not-a-tty run_who)
	rc=$?
	check "$who --go: T6_HAND passes the power rule (rc $rc)" "$([ "$rc" = 3 ] && ! grep -qF 'needs a power lease' <<<"$out" && grep -qF 'is not a character device' <<<"$out"; echo $?)"
done
(
	# shellcheck source=prompt-lib.sh
	. "$here/prompt-lib.sh"
	unset T6_HAND T6_POWER
	t6_power_form; a=$?
	T6_POWER=lease:x t6_power_form; b=$?; fb=$T6_POWER_FORM
	T6_HAND=test t6_power_form; c=$?; fc=$T6_POWER_FORM
	T6_HAND=none t6_power_form; d=$?
	T6_POWER=lease: t6_power_form; e=$?
	echo "$a $b $c $d $e $fb $fc"
) >"$tmp/form.out"
check "t6_power_form: the forms it reports (neither 1, lease 0, hand 0, none 1, bare lease: 1)" \
	"$([ "$(cat "$tmp/form.out")" = '1 0 0 1 1 lease:x hand:test' ]; echo $?)"

# T6_UART=rfc2217://<host>:<port> (issue #11611). A listener on 127.0.0.1
# stands for the adapter: it logs each connection and closes it at once. The
# dry runs say T6_UART is an RFC 2217 address and do not connect; --go
# goes through ../kexec-zephyr/t6-uart-rfc2217.py (one connection, its
# refusal: exit 40, before the script's own checks). No output names the
# address.
cat >"$tmp/listen.py" <<'PY'
import os, socket, sys
s = socket.socket()
s.bind(("127.0.0.1", 0))
s.listen(4)
with open(sys.argv[1] + ".new", "w") as o:
    o.write("%d\n" % s.getsockname()[1])
os.rename(sys.argv[1] + ".new", sys.argv[1])
while True:
    c, _ = s.accept()
    with open(sys.argv[2], "a") as o:
        o.write("accepted\n")
    c.close()
PY
python3 -I "$tmp/listen.py" "$tmp/listen.port" "$tmp/listen.log" &
listen_pid=$!
trap 'kill "$listen_pid" 2>/dev/null; rm -rf "$tmp"' EXIT
end=$((SECONDS + HANG))
until [ -s "$tmp/listen.port" ] || ! kill -0 "$listen_pid" 2>/dev/null || [ "$SECONDS" -ge "$end" ]; do sleep 0.1; done
lport=$(cat "$tmp/listen.port" 2>/dev/null)
lurl=rfc2217://127.0.0.1:${lport:-0}
: >"$tmp/listen.log"
no_address() { ! grep -qF "127.0.0.1" <<<"$1" && ! grep -qF ":$lport" <<<"$1"; }
out=$(T6_UART=$lurl fake_reads)
rc=$?
check "prompt-reads dry run with an RFC 2217 address: exit 0, says so, no address, no connection (rc $rc)" \
	"$([ "$rc" = 0 ] && [ -n "$lport" ] && grep -qF 'T6_UART is an RFC 2217 address (not opened in a dry run)' <<<"$out" &&
		no_address "$out" && [ ! -s "$tmp/listen.log" ]; echo $?)"
out=$(T6_UART=$lurl fake_go "$tmp/t6_hello.bin" t6_hello)
rc=$?
check "prompt-go dry run with an RFC 2217 address: exit 0, says so, no address, no connection (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'T6_UART is an RFC 2217 address (not opened in a dry run)' <<<"$out" &&
		no_address "$out" && [ ! -s "$tmp/listen.log" ]; echo $?)"
for r in reads go; do
	: >"$tmp/listen.log"
	if [ "$r" = reads ]; then
		out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$lurl fake_reads --go)
	else
		out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=$lurl fake_go "$tmp/t6_hello.bin" t6_hello --go)
	fi
	rc=$?
	check "prompt-$r --go with an RFC 2217 address: through t6-uart-rfc2217.py, one connection, its refusal 40, no address (rc $rc)" \
		"$([ "$rc" = 40 ] && [ "$(grep -c accepted "$tmp/listen.log")" = 1 ] &&
			grep -qF 't6-uart-rfc2217: REFUSED: the server closed the connection' <<<"$out" && no_address "$out"; echo $?)"
done
rm "$tmp/fakebin/python3"

# prompt-lib.sh's exit_when_back (issue #11874). The UART's stream can stop
# in the kernel's output; ssh is the other witness of Linux. A subshell
# sources prompt-lib.sh and stands in for the runner around it: rec() to a
# file, board() answering a new boot_id ("new") or nothing ("none", looked
# for 0 s).
back() { # <tool's code> <new|none> [<code>:<code when back> ...]
	local code=$1 state=$2
	shift 2
	rm -rf "$tmp/back"
	mkdir "$tmp/back"
	(
		# shellcheck disable=SC2034  # read by prompt-lib.sh
		REC=$tmp/back TOOL=prompt-go T6_HAND=test old_boot=old-boot t0=$(date +%s) py_rc=$code
		BACK_WAIT_S=0
		[ "$state" = none ] || BACK_WAIT_S=30
		rec() { printf '%s\n' "$*" >>"$REC/record.txt"; }
		# shellcheck source=prompt-lib.sh
		. "$here/prompt-lib.sh"
		board() {
			[ "$state" = new ] || return 1
			case "$1" in *boot_id*) echo new-boot ;; *) echo 12.5 ;; esac
		}
		exit_when_back "$@"
	) >/dev/null 2>&1
}
saw='saw no Linux login on the UART (exit'
back 10 new 6:8 10:0
rc=$?
check "exit_when_back: no login on the UART after the image, a new boot_id over ssh, verdict PASS: exit 0, said in the record (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF "$saw 10), but Armbian answers over ssh with a new boot_id: Linux is back; exit 0" "$tmp/back/record.txt"; echo $?)"
back 10 new 6:8 10:11
rc=$?
check "exit_when_back: the same with the verdict FAIL: exit 11 (rc $rc)" "$([ "$rc" = 11 ]; echo $?)"
back 10 none 6:8 10:0
rc=$?
check "exit_when_back: no login on the UART and no Armbian over ssh: exit 10, no sign of Linux, a hand needed (rc $rc)" \
	"$([ "$rc" = 10 ] && grep -qF 'no Linux login on the UART (exit 10) and no Armbian over ssh' "$tmp/back/record.txt" &&
		grep -qF 'needs test at its power switch' "$tmp/back/record.txt" && ! grep -qF "$saw" "$tmp/back/record.txt"; echo $?)"
back 0 new 6:8 10:0
rc=$?
check "exit_when_back: the login seen on the UART, Armbian back: exit 0 as before, no line about the UART (rc $rc)" \
	"$([ "$rc" = 0 ] && grep -qF 'back in Armbian' "$tmp/back/record.txt" && ! grep -qF "$saw" "$tmp/back/record.txt"; echo $?)"
back 6 new 6:8 10:0
rc=$?
check "exit_when_back: prompt-go's 6 (refused, reset, no login on the UART) with Armbian back: exit 8 (rc $rc)" "$([ "$rc" = 8 ]; echo $?)"
back 6 new 6:0
rc=$?
check "exit_when_back: prompt-reads' 6 with Armbian back: exit 0 (rc $rc)" "$([ "$rc" = 0 ]; echo $?)"
back 9 none 6:8 10:0
rc=$?
check "exit_when_back: a code not in the list, no Armbian: exit 1 as before (rc $rc)" "$([ "$rc" = 1 ]; echo $?)"
back 5 none 6:8 10:0
rc=$?
check "exit_when_back: stopped at the prompt, no Armbian: exit 5 as before (rc $rc)" "$([ "$rc" = 5 ]; echo $?)"
# prompt-go.sh's own exit codes 1, 3, 40 and 41 (the header's "Exit:" and
# README.md's exit codes); prompt-go.py's other codes are pinned by its own
# self-test.
# - 3, refused before anything was changed: an image that is no AArch64
#   Image, with the message that says the board was not rebooted, and no
#   reboot reached the fake ssh.
mkdir "$tmp/g3"
head -c 4096 /dev/zero >"$tmp/g3/t6_hello.bin"
: >"$tmp/g3.log"
out=$(SSH_LOG=$tmp/g3.log fake bash "$here/prompt-go.sh" "$tmp/g3/t6_hello.bin" t6_hello)
rc=$?
check "prompt-go exit 3: an image that is no AArch64 Image is refused, the board not rebooted (rc $rc)" \
	"$([ "$rc" = 3 ] && grep -qF 'REFUSED: ' <<<"$out" && grep -qF 'is not an AArch64 Image' <<<"$out" &&
		grep -qF 'the board was not rebooted' <<<"$out" && ! grep -q 'reboot' "$tmp/g3.log"; echo $?)"
# - 40, t6-uart-rfc2217.py could not open the session or set the line, so
#   prompt-go.sh did not start: a T6_UART that is no rfc2217://<host>:<port>
#   (port 0, a placeholder host that never resolves) is refused by the tool
#   before it connects; the placeholder is not printed.
out=$(T6_HAND=test T6_RECORD_DIR=$tmp T6_UART=rfc2217://example.invalid:0 fake_go "$tmp/t6_hello.bin" t6_hello --go)
rc=$?
check "prompt-go exit 40: a T6_UART that is no rfc2217://<host>:<port> is refused by t6-uart-rfc2217.py, nothing started (rc $rc)" \
	"$([ "$rc" = 40 ] && grep -qF 'T6_UART is not rfc2217://<host>:<port>' <<<"$out" &&
		! grep -qF 'example.invalid' <<<"$out" && ! grep -q 'prompt-go.sh: record' <<<"$out"; echo $?)"
# - 1, the board did not come back into Armbian: reached by exit_when_back
#   when the tool's code is none of prompt-go.sh's no-login codes (6, 10) and
#   neither ssh nor the UART shows Linux; the record says the board needs
#   the hand. prompt-go.sh itself gets there only after --go has rebooted a
#   board, so the case drives the function with prompt-go.sh's own list
#   (6:8 10:0) and its tool's code 9 (`go` not answered).
back 9 none 6:8 10:0
rc=$?
check "prompt-go exit 1: the board did not come back into Armbian: exit 1, a hand needed, in the record (rc $rc)" \
	"$([ "$rc" = 1 ] && grep -qF 'no Armbian' "$tmp/back/record.txt" &&
		grep -qF 'the board needs test at its power switch' "$tmp/back/record.txt"; echo $?)"
# - 41, t6-uart-rfc2217.py failed while the command ran: no case. It needs
#   a session that opens and sets 1500000 8N1 (a full RFC 2217 server) and
#   then a failure of the relay under a running prompt-go.sh --go, which
#   also needs a pty board, the board lock and a rebooting ssh; none of that
#   exists without a board. The tool's own self-test (t6-uart-rfc2217.py
#   --self-test, a fake adapter) pins 41, and prompt-go.sh passes the tool's
#   status through (`exec`), so it adds no code of its own.
check "prompt-go exit 41 has no case here: prompt-go.sh execs t6-uart-rfc2217.py, whose self-test pins 41" \
	"$(grep -qF 'exec python3 -I "$K/t6-uart-rfc2217.py" run -- bash' "$here/prompt-go.sh" &&
		grep -qx 'FAILED = 41' "$here/../kexec-zephyr/t6-uart-rfc2217.py"; echo $?)"

# The runners hand it their codes: prompt-go.sh 6:8 and 10:<0 when the
# verdict's last line is PASS, else 11>, prompt-reads.sh 6:0.
check "prompt-go.sh and prompt-reads.sh call exit_when_back with their no-login codes" \
	"$(grep -qx 'exit_when_back 6:8 10:$seen' "$here/prompt-go.sh" &&
		grep -qxF '[ "$(tail -n 1 "$REC/verdict.txt" 2>/dev/null)" != "VERDICT $PROBE PASS" ] || seen=0' "$here/prompt-go.sh" &&
		grep -qF 'seen=13' "$here/prompt-go.sh" &&
		grep -qx 'exit_when_back 6:0' "$here/prompt-reads.sh"; echo $?)"

# Exit 13 (the image started, Linux is back by boot_id, its output was not
# captured): prompt-go.sh turns a "VERDICT <probe> UNREAD" last line into 13
# (and PASS into 0, anything else into 11), and exit_when_back hands it out
# when Armbian is back with a new boot_id. The `seen` lines are run here as
# prompt-go.sh has them, on a verdict.txt of each kind.
for v in "UNREAD (console lost 44 bytes after go):13" "PASS:0" "FAIL (4 of 4):11"; do
	rm -rf "$tmp/seen"
	mkdir "$tmp/seen"
	printf 'VERDICT gl_test %s\n' "${v%:*}" >"$tmp/seen/verdict.txt"
	got=$(REC=$tmp/seen PROBE=gl_test bash -c "$(sed -n '/^seen=11$/,/^case .* seen=13/p' "$here/prompt-go.sh"); echo \$seen")
	check "prompt-go.sh: a verdict '${v%:*}' gives seen=${v##*:} (got $got)" "$([ "$got" = "${v##*:}" ]; echo $?)"
done
back 10 new 6:8 10:13
rc=$?
check "prompt-go exit 13: the image ran, UNREAD, Armbian back with a new boot_id: exit 13, said in the record (rc $rc)" \
	"$([ "$rc" = 13 ] && grep -qF 'Linux is back; exit 13' "$tmp/back/record.txt"; echo $?)"
back 13 new 6:8 10:13
rc=$?
check "prompt-go exit 13: the tool's own 13 passes through with Armbian back (rc $rc)" "$([ "$rc" = 13 ]; echo $?)"

# prompt-lib.sh's reboot_and_wait_tool (issue #11943). While the tool
# listens, the runner asks the board over ssh for its boot_id, and makes
# $tmp/linux-back, the tool's sign to end a wait on a silent UART, on a new
# one only. A subshell stands in for the runner again. board() answers the
# questions from a list, one line each and the last line for the rest:
# "old" the boot_id before the reboot, "new" another, "none" no answer. A
# process is the tool: it ends with 6 when the file is there, and with 0
# when the runner asks for the <asks>th time without having made it: by then
# the runner has dealt with the answers before. (9: neither within HANG.)
told() { # <asks> <answer> ...
	local asks=$1
	shift
	rm -rf "$tmp/told"
	mkdir "$tmp/told"
	printf '%s\n' "$@" >"$tmp/told/answers"
	(
		# shellcheck disable=SC2034  # read by prompt-lib.sh
		REC=$tmp/told TOOL=prompt-go old_boot=old-boot BACK_POLL_S=1 tmp=$tmp/told
		rec() { printf '%s\n' "$*" >>"$REC/record.txt"; }
		# shellcheck source=prompt-lib.sh
		. "$here/prompt-lib.sh"
		board() {
			local a
			case "$1" in *boot_id*) ;; *) return 0 ;; esac
			echo asked >>"$tmp/asked"
			a=$(head -n 1 "$tmp/answers")
			[ "$(wc -l <"$tmp/answers")" -le 1 ] || sed -i 1d "$tmp/answers"
			case "$a" in old) echo old-boot ;; new) echo new-boot ;; *) return 1 ;; esac
		}
		: >"$tmp/py.out"
		: >"$tmp/asked"
		bash -c 'while [ "$SECONDS" -lt "$3" ]; do
			[ ! -e "$0" ] || exit 6
			[ "$(wc -l <"$1")" -lt "$2" ] || exit 0
			sleep 0.1
		done
		exit 9' "$tmp/linux-back" "$tmp/asked" "$asks" "$HANG" &
		py_pid=$!
		reboot_and_wait_tool
		exit "$py_rc"
	) >/dev/null 2>&1
}
is_told='Armbian answers over ssh with a new boot_id'
told 3 old
rc=$?
check "reboot_and_wait_tool: the old boot_id over ssh: the tool is not told, its own exit (rc $rc)" \
	"$([ "$rc" = 0 ] && [ ! -e "$tmp/told/linux-back" ] && ! grep -qF "$is_told" "$tmp/told/record.txt"; echo $?)"
told 3 none
rc=$?
check "reboot_and_wait_tool: no answer over ssh: the tool is not told (rc $rc)" \
	"$([ "$rc" = 0 ] && [ ! -e "$tmp/told/linux-back" ] && ! grep -qF "$is_told" "$tmp/told/record.txt"; echo $?)"
told 4 old none new
rc=$?
check "reboot_and_wait_tool: the old boot_id, no answer, then a new one: the file is made, said in the record, the tool ends on it (rc $rc)" \
	"$([ "$rc" = 6 ] && [ -e "$tmp/told/linux-back" ] && [ "$(grep -cF "$is_told" "$tmp/told/record.txt")" = 1 ]; echo $?)"
check "prompt-go.sh and prompt-reads.sh hand \$tmp/linux-back to their tool as its last argument" \
	"$(grep -qF '"$PROBE" "$image_wait" "$tmp/linux-back" >"$tmp/py.out" 2>&1 &' "$here/prompt-go.sh" &&
		grep -qF 'run "$T6_UART" "$REC" "$tmp/linux-back" >"$tmp/py.out" 2>&1 &' "$here/prompt-reads.sh"; echo $?)"

# A stock file changed behind the fingerprint's back: check fails, naming it.
cp "$root/boot/boot.scr" "$tmp/boot.scr.keep"
printf 'changed' >"$root/boot/boot.scr"
out=$(fake bash "$here/stage.sh" check "$tmp/t6_hello.bin" "$fp")
rc=$?
check "check: a stock file that changed is named (rc $rc)" \
	"$([ "$rc" = 1 ] && grep -q 'boot.scr' <<<"$out"; echo $?)"
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
check "stage: refused while a stock file differs (rc $rc)" "$([ "$rc" = 3 ]; echo $?)"
cp "$tmp/boot.scr.keep" "$root/boot/boot.scr"

# A stock file that changes during the copy: the fingerprint read after the
# change names it (stage exits 1, not 0).
out=$(FAKE_DURING_COPY=1 fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
check "stage: a stock file changed during the copy is named afterwards (rc $rc)" \
	"$([ "$rc" = 1 ] && grep -q "boot.scr" <<<"$out" && grep -q 'differ from .* after stage' <<<"$out"; echo $?)"
cp "$tmp/boot.scr.keep" "$root/boot/boot.scr"

# A stock symbolic link pointed elsewhere is named too.
ln -sfn Image "$root/boot/boot.link"
out=$(fake bash "$here/stage.sh" check "$tmp/t6_hello.bin" "$fp")
rc=$?
check "check: a stock link with another target is named (rc $rc)" \
	"$([ "$rc" = 1 ] && grep -q 'boot.link -> Image' <<<"$out"; echo $?)"
ln -sfn boot.scr "$root/boot/boot.link"

# The undo.
out=$(fake bash "$here/stage.sh" undo "$fp")
rc=$?
check "undo: exit 0, /boot/yakogl gone, 'stock /boot restored' (rc $rc)" \
	"$([ "$rc" = 0 ] && [ ! -e "$root/boot/yakogl" ] && grep -q 'stock /boot restored' <<<"$out"; echo $?)"
check "undo: the stock files keep their bytes" "$([ "$(stock)" = "$stock_before" ]; echo $?)"

# A whole stage-and-undo cycle leaves /boot identical: every entry (path,
# type, mode, link target) and every file's checksum, not only the files the
# fingerprint names.
tree() { (cd "$root/boot" && find . -printf '%p %y %m %l\n' | sort && find . -type f -print0 | sort -z | xargs -0 sha256sum); }
tree_before=$(tree)
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
added=$(diff <(printf '%s\n' "$tree_before") <(tree) || true)
check "cycle: stage only added /boot/yakogl entries, removed or changed nothing (rc $rc)" \
	"$([ "$rc" = 0 ] && ! grep -q '^<' <<<"$added" && [ "$(grep '^>' <<<"$added" | grep -vc '\./yakogl')" = 0 ]; echo $?)"
out=$(fake bash "$here/stage.sh" undo "$fp")
rc=$?
check "cycle: after undo /boot is byte-identical to before stage, modes and links too (rc $rc)" \
	"$([ "$rc" = 0 ] && [ "$(tree)" = "$tree_before" ]; echo $?)"

# The fingerprint's place: T6_RECORD_DIR (written there, path printed), found
# again by an undo in a later shell, T6_FINGERPRINT overriding it, and an
# undo without the file: one line naming the path, only /boot/yakogl
# removed, exit 4.
rd=$tmp/records/session
out=$(T6_RECORD_DIR=$rd fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin")
rc=$?
check "fingerprint: stage with T6_RECORD_DIR writes $rd/t6-boot.fingerprint and prints the path (rc $rc)" \
	"$([ "$rc" = 0 ] && [ -s "$rd/t6-boot.fingerprint" ] && grep -qF "written to $rd/t6-boot.fingerprint" <<<"$out"; echo $?)"
out=$(env T6_RECORD_DIR=$rd bash -c 'PATH='"$tmp"'/fakebin:$PATH BOARD_HOST=root@t6.invalid bash "$1" undo 2>&1' _ "$here/stage.sh")
rc=$?
check "fingerprint: undo in a later shell finds it in T6_RECORD_DIR (rc $rc)" \
	"$([ "$rc" = 0 ] && [ ! -e "$root/boot/yakogl" ] && grep -q 'stock /boot restored' <<<"$out"; echo $?)"
fp2=$tmp/elsewhere/fp
out=$(T6_RECORD_DIR=$rd T6_FINGERPRINT=$fp2 fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin")
check "fingerprint: T6_FINGERPRINT overrides T6_RECORD_DIR" \
	"$([ -s "$fp2" ] && grep -qF "written to $fp2" <<<"$out"; echo $?)"
rm -f "$fp2" "$rd/t6-boot.fingerprint"
out=$(T6_RECORD_DIR=$rd fake bash "$here/stage.sh" undo)
rc=$?
check "fingerprint: undo without the file names the path on one line, removes /boot/yakogl, exits 4 (rc $rc)" \
	"$([ "$rc" = 4 ] && [ ! -e "$root/boot/yakogl" ] && [ "$(grep -c 'NO FINGERPRINT' <<<"$out")" = 1 ] && grep -qF "NO FINGERPRINT at $rd/t6-boot.fingerprint" <<<"$out" || false; echo $?)"
check "fingerprint: undo without the file left the stock files alone" "$([ "$(stock)" = "$stock_before" ]; echo $?)"
rm -f "$rd/t6-boot.fingerprint"
out=$(env -u T6_RECORD_DIR -u T6_FINGERPRINT PATH=$tmp/fakebin:$PATH BOARD_HOST=root@t6.invalid bash "$here/stage.sh" undo 2>&1)
rc=$?
check "fingerprint: no path at all is a usage error (rc $rc)" "$([ "$rc" = 2 ]; echo $?)"

# undo after a stock file changed (a kernel update): /boot/yakogl is removed
# all the same, the change is named, exit 1.
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
printf 'new kernel' >"$root/boot/Image"
out=$(fake bash "$here/stage.sh" undo "$fp")
rc=$?
check "undo after a stock change: /boot/yakogl gone, the change named, exit 1 (rc $rc)" \
	"$([ "$rc" = 1 ] && [ ! -e "$root/boot/yakogl" ] && grep -q 'Image' <<<"$out" && grep -q 'removed all the same' <<<"$out"; echo $?)"
printf 'kernel' >"$root/boot/Image"

# /boot/yakogl as a symbolic link, or holding one: stage and check refuse;
# undo removes the link, not its target.
mkdir "$tmp/outside"
ln -s "$tmp/outside" "$root/boot/yakogl"
out=$(fake bash "$here/stage.sh" stage "$tmp/t6_hello.bin" "$fp")
rc=$?
check "stage: /boot/yakogl as a symbolic link is refused, nothing written through it (rc $rc)" \
	"$([ "$rc" = 3 ] && [ -z "$(ls -A "$tmp/outside")" ]; echo $?)"
out=$(fake bash "$here/stage.sh" undo "$fp")
rc=$?
check "undo: the link is removed, its target kept (rc $rc)" \
	"$([ "$rc" = 0 ] && [ ! -e "$root/boot/yakogl" ] && [ -d "$tmp/outside" ]; echo $?)"
mkdir "$root/boot/yakogl"
ln -s "$tmp/outside/x" "$root/boot/yakogl/t6_hello.bin"
out=$(fake bash "$here/stage.sh" check "$tmp/t6_hello.bin" "$fp")
rc=$?
check "check: a link inside /boot/yakogl is refused (rc $rc)" "$([ "$rc" = 3 ]; echo $?)"
rm -r "$root/boot/yakogl"

out=$(fake bash "$here/stage.sh" undo "$tmp/none.fingerprint")
rc=$?
check "undo without a fingerprint file exits 4, creates nothing (rc $rc)" "$([ "$rc" = 4 ] && [ ! -e "$tmp/none.fingerprint" ]; echo $?)"

# A name the prompt would not take: refused before ssh.
cp "$tmp/t6_hello.bin" "$tmp/bad name.bin"
: >"$tmp/ssh.log.before"; cp "$tmp/ssh.log" "$tmp/ssh.log.before"
out=$(fake bash "$here/stage.sh" stage "$tmp/bad name.bin" "$fp")
rc=$?
check "stage: a name with a space is refused before ssh (rc $rc)" \
	"$([ "$rc" = 3 ] && cmp -s "$tmp/ssh.log" "$tmp/ssh.log.before"; echo $?)"

# What stage.sh sent: the writes are only these, and nothing touches a device.
writes=$(sed '/^---$/d' "$tmp/ssh.log" | grep -E 'install |cat >|chmod |mv |rm |dd |of=|mkfs|modprobe|insmod|/dev/(mmc|sd|nvme|disk|mtd)|reboot|saveenv|fw_setenv|tee ' || true)
allowed='^(set -e; install -d -m 0755 /boot/yakogl; cat > /boot/yakogl/\.t6_hello\.bin\.part; chmod 0644 /boot/yakogl/\.t6_hello\.bin\.part; mv -f /boot/yakogl/\.t6_hello\.bin\.part /boot/yakogl/t6_hello\.bin; sync|rm -rf -- /boot/yakogl && sync)$'
bad=$(grep -vE "$allowed" <<<"$writes" || true)
check "every write sent is in the list, no device, dd, module or reboot (other: '${bad:0:200}')" "$([ -z "$bad" ]; echo $?)"
check "the writes were sent: the stage and the undo" \
	"$(grep -q '^rm -rf -- /boot/yakogl && sync$' <<<"$writes" && grep -q 'install -d -m 0755 /boot/yakogl' <<<"$writes"; echo $?)"
# The rules about the board, as strings: nothing sent over ssh by stage.sh or
# by the dry runs, and nothing typed at U-Boot's prompt, saves or changes the
# environment (so no undo is owed), writes the eMMC, loads or unloads a
# module, or touches systemd, sshd or Tailscale. (The dry runs' ssh reads
# `systemctl is-system-running` and kexec_loaded: read only, taken out first.)
banned='saveenv|setenv|env (set|save|default)|fw_setenv|mmc (write|erase|dev|part)|ext4write|fatwrite|mtd |sf (write|erase)|modprobe|rmmod|insmod|systemctl|(^|[ ;|&])service |tailscale|sshd|kexec'
check "stage.sh sent no saveenv, setenv, mmc write, module, systemctl, tailscale or sshd command" \
	"$(! sed '/^---$/d' "$tmp/ssh.log" | grep -Eq "$banned"; echo $?)"
readonly_log() { sed '/^---$/d; /^[[:space:]]*#/d; s/systemctl is-[a-z-]*//g; s/kexec_loaded//g; s/(pts|sshd)//' "$tmp/go.log"; }
check "prompt-go.sh and prompt-reads.sh dry runs sent no banned command over ssh ('$(readonly_log | grep -Eo ".{0,20}($banned).{0,20}" | head -n 1)')" \
	"$(! readonly_log | grep -Eq "$banned"; echo $?)"
plan=$(python3 -I "$here/prompt-go.py" plan t6_hello.bin 4096 deadbeef)
check "prompt-go.py's plan types only ext4size, printenv filesize, ext4load, md.l, crc32 and go: no setenv, saveenv, mmc write (no undo owed)" \
	"$(! grep -Eq "$banned" <<<"$plan" &&
		[ "$(sed 's/ *#.*//; /^$/d' <<<"$plan" | grep -Evc '^(ext4size mmc 0:1 /boot/yakogl/t6_hello.bin|printenv filesize|ext4load mmc 0:1 0x10000000 /boot/yakogl/t6_hello.bin|md.l 0x[0-9a-f]+ 1|crc32 0x10000000 1000|go 0x10000000)$')" = 0 ]; echo $?)"
# Addresses, UART paths and credentials come from the environment only.
check "stage.sh, prompt-go.*, prompt-lib.sh hold no IPv4 address, UART device path or credential" \
	"$(! grep -nE '\b[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\b|/dev/tty|sshpass|pass(wor)?d|IdentityFile' "$here/stage.sh" "$here/prompt-go.sh" "$here/prompt-go.py" "$here/prompt-lib.sh" | grep -vE '^[^:]*:[0-9]+:[[:space:]]*#' | grep -q .; echo $?)"
check "no command of stage.sh or of prompt-go.sh's dry runs asks for a reboot" \
	"$(! cat "$tmp/ssh.log" "$tmp/go.log" | grep -q 'reboot'; echo $?)"

not_run=
while IFS=: read -r line _; do
	[ -n "${ran[$line]:-}" ] || not_run+=" $line"
# a check call starts its line or follows ; & | ( with no quote before it
# ("stage.sh" check "..." is an argument, not a call)
done < <(grep -nE '^([^#"]*[;&|(][[:space:]]*|[[:space:]]*)check "' "$0")
echo "uboot-t6 selftest: $run checks run, $failed failed${not_run:+, check lines not run:$not_run}"
[ "$failed" = 0 ] && [ "$run" -gt 0 ] && [ -z "$not_run" ]
