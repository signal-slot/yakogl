#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Run on the Verdin AM62P's Linux, as root: undo install.sh. overlays.txt is
# restored byte for byte from the copy install.sh kept (or removed, if the
# board had none), and the overlay files and the record are removed.
# Idempotent. Takes effect at the next boot.
set -euo pipefail
boot=${AM62P_BOOT_DIR:-/boot}
name=yakogl-ramlog
ov=$boot/overlays
txt=$boot/overlays.txt
rec=$ov/$name.record
newdir=
if [ -e "$rec" ]; then
	read -r had newdir <"$rec"
	if [ "$had" = had-overlays-txt ]; then
		cat "$ov/$name.orig" >"$txt"
		echo "undo.sh: restored $txt"
	else
		rm -f "$txt"
		echo "undo.sh: removed $txt (the board had none)"
	fi
else
	echo "undo.sh: no record of an install under $ov"
fi
rm -f "$ov/$name.record" "$ov/$name.orig" "$ov/$name.dts" "$ov/$name.dtbo"
[ "${newdir:-}" != no-overlays-dir ] || rmdir "$ov" 2>/dev/null || true
sync
