#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Run on the Raspberry Pi 4 itself, as root: compile the RAM-ring
# reserved-memory overlay into the firmware's overlays/ and add the one line
# `dtoverlay=yakogl-ramlog` to the normal config.txt (never tryboot.txt).
# Idempotent: a second run changes nothing. Takes effect at the next boot.
# undo.sh removes both.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
boot=${PI4_BOOT_DIR:-/boot/firmware}
[ -f "$boot/config.txt" ] || boot=/boot
cfg=$boot/config.txt
line=dtoverlay=yakogl-ramlog
[ -f "$cfg" ] || { echo "install.sh: no config.txt under /boot/firmware or /boot" >&2; exit 1; }
command -v dtc >/dev/null || { echo "install.sh: dtc missing (apt install device-tree-compiler)" >&2; exit 1; }

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
dtc -q -@ -I dts -O dtb -o "$tmp" "$here/yakogl-ramlog-overlay.dts"
if ! cmp -s "$tmp" "$boot/overlays/yakogl-ramlog.dtbo"; then
	install -m 0755 "$tmp" "$boot/overlays/yakogl-ramlog.dtbo"
	echo "install.sh: wrote $boot/overlays/yakogl-ramlog.dtbo"
fi

if grep -qx "$line" "$cfg"; then
	echo "install.sh: $cfg already has $line"
else
	# The line must apply to every board: the last section filter in the
	# file has to be [all] (or there is none).
	last=$(grep -E '^\[[^]]*\]' "$cfg" | tail -n 1 || true)
	if [ -n "$last" ] && [ "$last" != "[all]" ]; then
		echo "install.sh: $cfg ends in section $last, not [all]; add $line by hand" >&2
		exit 1
	fi
	# A file without a final newline gets one before the line.
	[ -z "$(tail -c 1 "$cfg")" ] || echo >>"$cfg"
	echo "$line" >>"$cfg"
	echo "install.sh: added $line to $cfg"
fi
sync
echo "install.sh: reboot, then /proc/iomem shows 30000000-303fffff : reserved"
