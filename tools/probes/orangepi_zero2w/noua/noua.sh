#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# noua.sh -- the Linux half of the Orange Pi Zero 2W's no-UART route
# (README.md beside it), run as root on the board's Armbian:
#
#   noua.sh preflight          read only: everything the route needs, one line each
#   noua.sh install <fixup.cmd>   /boot/fixup.scr made from it (nothing else in /boot changes)
#   noua.sh image <zephyr.bin>    /boot/yakogl/zephyr.bin
#   noua.sh arm run|reset|wdt  the one-shot token: the next boot runs the image,
#                              or tries the reset (U-Boot's own, or the watchdog's)
#   noua.sh collect <dir>      region.bin and rtc.bin of the last run, for noua_log.py
#   noua.sh clear              the token and the run's words to 0
#   noua.sh uninstall          clear, and both files removed from /boot
#
# It never reboots the board and never writes outside /boot/fixup.scr,
# /boot/yakogl/, the <dir> of collect and the RTC's general-purpose words 4-7.
set -eu
BOOT=${NOUA_BOOT:-/boot}
SYS=${NOUA_SYS:-/sys}
MARK='yakogl-noua@64000000' # fixup.cmd's node: a fixup.scr with it is ours

die() {
	echo "noua: $*" >&2
	exit 1
}

# nvmem <pattern>: the nvmem file of the device whose sysfs path matches
nvmem() {
	for d in "$SYS"/bus/nvmem/devices/*; do
		[ -e "$d/nvmem" ] || continue
		case $(readlink -f "$d") in
		*$1*) echo "$d/nvmem"; return 0 ;;
		esac
	done
	return 1
}

rtc() { nvmem 7000000.rtc || die "no nvmem device of the RTC (7000000.rtc)"; }

get() { od -An -tx4 -j $((4 * $1)) -N 4 "$(rtc)" | tr -d ' '; }

put() { # <word> <8 hex digits>
	b=$(echo "$2" | sed 's/\(..\)\(..\)\(..\)\(..\)/0x\4 0x\3 0x\2 0x\1/')
	o=
	for x in $b; do o="$o\\$(printf %03o "$x")"; done
	# shellcheck disable=SC2059 # the format is the four bytes
	printf "$o" | dd of="$(rtc)" bs=4 seek="$1" conv=notrunc 2>/dev/null
	[ "$(get "$1")" = "$2" ] || die "RTC word $1 reads $(get "$1") after writing $2"
}

ours() { grep -aqF "$MARK" "$BOOT/fixup.scr"; }

clear_words() { for n in 4 5 6 7; do put $n 00000000; done; }

preflight() {
	bad=0
	say() { # <status> <what>
		if [ "$1" = 0 ]; then echo "ok       $2"; else echo "MISSING  $2"; bad=1; fi
	}
	r=0; grep -aq 'fixup\.scr' "$BOOT/boot.scr" || r=1
	say $r "$BOOT/boot.scr runs \${prefix}fixup.scr"
	r=0; [ ! -e "$BOOT/fixup.scr" ] || ours || r=1
	say $r "$BOOT/fixup.scr is absent or ours"
	r=0; command -v mkimage >/dev/null || r=1
	say $r "mkimage (package u-boot-tools)"
	r=0; modinfo nvmem-rmem >/dev/null 2>&1 || r=1
	say $r "the kernel module nvmem-rmem"
	r=0; f=$(nvmem 7000000.rtc) || r=1
	say $r "the RTC's general-purpose words through nvmem${f:+: $f}"
	if [ $r = 0 ]; then echo "         words 0-7:$(od -An -v -tx4 "$f" | tr -d '\n')"; fi
	r=0; [ "$(df -Pk "$BOOT" | awk 'NR == 2 { print $4 }')" -gt 20480 ] || r=1
	say $r "20 MiB free under $BOOT"
	[ $bad = 0 ] || die "preflight: something is missing: do not install"
	echo "preflight: ok"
}

case ${1:-} in
preflight) preflight ;;
install)
	[ -f "${2:-}" ] || die "usage: noua.sh install <fixup.cmd>"
	grep -qF "$MARK" "$2" || die "$2 is not this route's fixup.cmd"
	preflight
	mkimage -C none -A arm -T script -d "$2" "$BOOT/fixup.scr.new" >/dev/null
	clear_words
	sync
	mv "$BOOT/fixup.scr.new" "$BOOT/fixup.scr"
	sync
	echo "installed $BOOT/fixup.scr ($(sha256sum <"$BOOT/fixup.scr" | cut -c1-16)); undo: noua.sh uninstall"
	;;
image)
	[ -f "${2:-}" ] || die "usage: noua.sh image <zephyr.bin>"
	# an arm64 Image header's magic at byte 56, as zephyr.bin has it
	[ "$(od -An -c -j 56 -N 3 "$2" | tr -d ' ')" = ARM ] || die "$2 is not an arm64 zephyr.bin"
	mkdir -p "$BOOT/yakogl"
	cp "$2" "$BOOT/yakogl/zephyr.bin.new"
	sync
	mv "$BOOT/yakogl/zephyr.bin.new" "$BOOT/yakogl/zephyr.bin"
	sync
	sha256sum "$BOOT/yakogl/zephyr.bin"
	;;
arm)
	case ${2:-} in
	run) t=594b0001; [ -f "$BOOT/yakogl/zephyr.bin" ] || die "no image: noua.sh image <zephyr.bin>" ;;
	reset) t=594b0002 ;;
	wdt) t=594b0003 ;;
	*) die "usage: noua.sh arm run|reset|wdt" ;;
	esac
	[ -e "$BOOT/fixup.scr" ] && ours || die "the script is not installed: noua.sh install <fixup.cmd>"
	clear_words
	id=$(od -An -tx4 -N 4 /dev/urandom | tr -d ' ')
	[ "$id" != 00000000 ] || id=00000001
	put 5 "$id"
	put 4 $t
	sync
	echo "armed: $2, run $id. The next boot takes it: reboot. To drop it: noua.sh clear"
	;;
collect)
	[ -n "${2:-}" ] || die "usage: noua.sh collect <dir>"
	mkdir -p "$2"
	cat "$(rtc)" >"$2/rtc.bin"
	modprobe nvmem-rmem 2>/dev/null || :
	i=0
	until f=$(nvmem yakogl-noua) || [ $i -ge 5 ]; do i=$((i + 1)); sleep 1; done
	if [ -n "$f" ]; then
		cat "$f" >"$2/region.bin"
	else
		: >"$2/region.bin"
		echo "noua: no yakogl-noua region in this boot" >&2
	fi
	echo "collected: $2/region.bin $(wc -c <"$2/region.bin") bytes, $2/rtc.bin $(wc -c <"$2/rtc.bin") bytes"
	;;
clear)
	clear_words
	echo "cleared"
	;;
uninstall)
	clear_words
	if [ -e "$BOOT/fixup.scr" ]; then
		ours || die "$BOOT/fixup.scr is not ours: left as it is"
		rm "$BOOT/fixup.scr"
	fi
	rm -f "$BOOT/yakogl/zephyr.bin"
	[ ! -d "$BOOT/yakogl" ] || rmdir "$BOOT/yakogl"
	sync
	echo "uninstalled: $BOOT is as it was"
	;;
*) sed -n '6,17p' "$0" >&2; exit 2 ;;
esac
