#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Run on the Verdin AM62P's Linux, as root: keep Linux off a RAM-ring region
# (the deqp image's console ring, driver/zephyr/lib/board/common/ramlog.c).
# Writes a reserved-memory overlay for the given region into $AM62P_BOOT_DIR
# (default /boot)/overlays and lists it in overlays.txt (fdt_overlays=, the
# Toradex BSP's mechanism). The base address and the size are required: there
# is no default.
#
#   install.sh --addr 0x... --size 0x...
#
# Idempotent: the same region again changes nothing. The first run keeps the
# original overlays.txt (or the note that there was none) for undo.sh.
# Takes effect at the next boot.
set -euo pipefail
boot=${AM62P_BOOT_DIR:-/boot}
dtc=${DTC:-dtc}
name=yakogl-ramlog
usage() { echo "usage: install.sh --addr <hex address> --size <hex size> (both required, no default)" >&2; exit 2; }
addr= size=
while [ $# -gt 0 ]; do
	case $1 in
	--addr) [ $# -ge 2 ] || usage; addr=$2; shift 2 ;;
	--size) [ $# -ge 2 ] || usage; size=$2; shift 2 ;;
	*) usage ;;
	esac
done
[ -n "$addr" ] && [ -n "$size" ] || usage
hex='^0[xX][0-9a-fA-F]{1,16}$'
[[ $addr =~ $hex && $size =~ $hex ]] || { echo "install.sh: --addr and --size must be hex numbers (0x...)" >&2; exit 2; }
a=$((addr)) s=$((size))
[ "$s" -gt 0 ] || { echo "install.sh: --size must not be 0" >&2; exit 2; }
{ [ $((a % 4096)) -eq 0 ] && [ $((s % 4096)) -eq 0 ]; } || { echo "install.sh: --addr and --size must be multiples of 4096" >&2; exit 2; }
[ -d "$boot" ] || { echo "install.sh: no boot directory $boot" >&2; exit 1; }
command -v "$dtc" >/dev/null || { echo "install.sh: dtc missing (apt install device-tree-compiler)" >&2; exit 1; }

ov=$boot/overlays
txt=$boot/overlays.txt
rec=$ov/$name.record
newdir=had-overlays-dir; [ -d "$ov" ] || newdir=no-overlays-dir
canon=$(printf '0x%x' "$a")
size_c=$(printf '0x%x' "$s")
hi=$(printf '0x%x' $((a >> 32))) lo=$(printf '0x%x' $((a & 0xffffffff)))
shi=$(printf '0x%x' $((s >> 32))) slo=$(printf '0x%x' $((s & 0xffffffff)))
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat >"$tmp/$name.dts" <<DTS
/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * Verdin AM62P: keep Linux off the RAM ring of the deqp image's console
 * (region $canon, size $size_c). A plain no-map node, not ramoops.
 */
/dts-v1/;
/plugin/;

/ {
	compatible = "ti,am62p5";

	fragment@0 {
		target-path = "/reserved-memory";
		__overlay__ {
			/* #address-cells = <2>, #size-cells = <2> */
			yakogl_ramlog: yakogl-ramlog@${canon#0x} {
				reg = <$hi $lo $shi $slo>;
				no-map;
			};
		};
	};
};
DTS
"$dtc" -q -@ -I dts -O dtb -o "$tmp/$name.dtbo" "$tmp/$name.dts"

# Keep the originals once, before the first change.
if [ ! -e "$rec" ]; then
	mkdir -p "$ov"
	if [ -e "$txt" ]; then cp -p "$txt" "$ov/$name.orig"; echo "had-overlays-txt $newdir" >"$rec"
	else echo "no-overlays-txt $newdir" >"$rec"; fi
fi
for f in dts dtbo; do
	if ! cmp -s "$tmp/$name.$f" "$ov/$name.$f"; then
		cat "$tmp/$name.$f" >"$ov/$name.$f"
		echo "install.sh: wrote $ov/$name.$f"
	fi
done

# overlays.txt: add $name.dtbo to the fdt_overlays= line, or add the line.
item=$name.dtbo
if [ -e "$txt" ] && grep -E '^fdt_overlays=' "$txt" | tr -s ' =' '\n\n' | grep -qx "$item"; then
	echo "install.sh: $txt already lists $item"
else
	if [ -e "$txt" ] && grep -qE '^fdt_overlays=' "$txt"; then
		sed -E "0,/^fdt_overlays=/s/^(fdt_overlays=.*[^ ])? *$/\1 $item/" "$txt" >"$tmp/txt"
		sed -i -E 's/^fdt_overlays= +/fdt_overlays=/' "$tmp/txt"
		cat "$tmp/txt" >"$txt"
	else
		if [ -e "$txt" ]; then
			cat "$txt" >"$tmp/txt"
			[ ! -s "$tmp/txt" ] || [ -z "$(tail -c 1 "$tmp/txt")" ] || echo >>"$tmp/txt"
		else : >"$tmp/txt"; fi
		echo "fdt_overlays=$item" >>"$tmp/txt"
		cat "$tmp/txt" >"$txt"
	fi
	echo "install.sh: added $item to $txt"
fi
sync
echo "install.sh: reboot, then /proc/iomem shows the reserved region at $canon"
