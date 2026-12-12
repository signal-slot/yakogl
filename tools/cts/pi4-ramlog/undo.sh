#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Run on the Raspberry Pi 4 itself, as root: remove what install.sh added
# (the `dtoverlay=yakogl-ramlog` line of config.txt and the compiled overlay).
# Idempotent. Takes effect at the next boot.
set -euo pipefail
boot=${PI4_BOOT_DIR:-/boot/firmware}
[ -f "$boot/config.txt" ] || boot=/boot
cfg=$boot/config.txt
line=dtoverlay=yakogl-ramlog
[ -f "$cfg" ] || { echo "undo.sh: no config.txt under /boot/firmware or /boot" >&2; exit 1; }

if grep -qx "$line" "$cfg"; then
	tmp=$(mktemp)
	trap 'rm -f "$tmp"' EXIT
	grep -vx "$line" "$cfg" >"$tmp" || true
	# Rewrite in place: config.txt lives on the FAT boot partition.
	cat "$tmp" >"$cfg"
	echo "undo.sh: removed $line from $cfg"
else
	echo "undo.sh: $cfg has no $line"
fi
if [ -e "$boot/overlays/yakogl-ramlog.dtbo" ]; then
	rm -f "$boot/overlays/yakogl-ramlog.dtbo"
	echo "undo.sh: removed $boot/overlays/yakogl-ramlog.dtbo"
fi
sync
