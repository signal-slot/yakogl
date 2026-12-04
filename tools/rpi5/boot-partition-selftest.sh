#!/usr/bin/env bash
# Offline selftest of tools/rpi5/boot-partition.sh: a stub firmware set, no network.
# The script's pinned sha256 is patched in a copy so the stub passes the check
# (and the unpatched script is shown to refuse the stub).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TMPDIR:?}"
W=$(mktemp -d "$TMPDIR/pi5-card-st.XXXXXX")
trap 'rm -rf "$W"' EXIT
fail=0
ok() { echo "ok: $*"; }
bad() { echo "FAIL: $*"; fail=1; }

printf 'stubdtb' > "$W/bcm2712-rpi-5-b.dtb"
mkdir -p "$W/fw"; cp "$W/bcm2712-rpi-5-b.dtb" "$W/fw/"
head -c 4096 /dev/zero > "$W/zephyr.bin"
sha=$(sha256sum "$W/fw/bcm2712-rpi-5-b.dtb" | cut -d' ' -f1)

# the real script refuses the stub (pinned sha256)
if "$HERE/boot-partition.sh" --image "$W/zephyr.bin" --out "$W/o0" --firmware-dir "$W/fw" 2>"$W/e0"; then
    bad "stub firmware accepted by the pinned script"
elif grep -q 'pinned' "$W/e0"; then ok "sha256 mismatch refused"; else bad "wrong refusal: $(cat "$W/e0")"; fi

# a copy with the stub's sha256 (same directory, so pi5-config.sh is found)
cp "$HERE/boot-partition.sh" "$W/bp.sh"
sed -i "s|^FW_SHA256=(.*|FW_SHA256=($sha)|; s|^HERE=.*|HERE=$HERE|" "$W/bp.sh"
bash "$W/bp.sh" --image "$W/zephyr.bin" --out "$W/o1" --firmware-dir "$W/fw" >/dev/null
want=$'[all]\nkernel=yakogl-default.bin\nenable_uart=1\nuart_2ndstage=1'
got=$(grep -v '^#' "$W/o1/config.txt")
[ "$got" = "$want" ] && ok "config.txt lines" || bad "config.txt: $got"
! grep -q 'arm_64bit' "$W/o1/config.txt" && ok "no arm_64bit" || bad "arm_64bit written"
files=$(cd "$W/o1" && find . -type f | sort | tr '\n' ' ')
[ "$files" = "./bcm2712-rpi-5-b.dtb ./config.txt ./yakogl-default.bin " ] && ok "file list" || bad "files: $files"
ls "$W/o1" | grep -E 'start4|fixup4|bootcode|kernel_2712' && bad "Pi 4 / default kernel files present" || ok "no start4/fixup4/bootcode/kernel_2712"
cmp "$W/zephyr.bin" "$W/o1/yakogl-default.bin" && ok "image copied" || bad "image differs"

# the config text is board.sh's: same writer
if grep -q 'pi5_config' "$HERE/../board.sh"; then ok "board.sh uses pi5_config"; else bad "board.sh does not use pi5_config"; fi

# refusals
for t in "--out /dev/null" "--out $W/o1" "--kernel kernel_2712.img --out $W/o2" "--out $W/o3 --fat /dev/null" "--out $W/o4 --hdmi-timings 1920"; do
    # shellcheck disable=SC2086
    if bash "$W/bp.sh" --image "$W/zephyr.bin" --firmware-dir "$W/fw" $t >/dev/null 2>&1; then bad "accepted: $t"; else ok "refused: $t"; fi
done
# block device (any real one the host has)
bdev=$(find /dev -maxdepth 1 -type b 2>/dev/null | head -1 || true)
if [ -n "$bdev" ]; then
    if bash "$W/bp.sh" --image "$W/zephyr.bin" --firmware-dir "$W/fw" --out "$bdev" 2>"$W/eb"; then bad "block device accepted"; else ok "block device refused"; fi
fi
# a symlink to /dev/null as --fat
ln -s /dev/null "$W/link.img"
bash "$W/bp.sh" --image "$W/zephyr.bin" --firmware-dir "$W/fw" --out "$W/o5" --fat "$W/link.img" >/dev/null 2>&1 && bad "device symlink accepted" || ok "device symlink refused"

# a FAT image when the tools exist
if command -v mcopy >/dev/null 2>&1 && { command -v mkfs.vfat >/dev/null 2>&1 || [ -x /usr/sbin/mkfs.vfat ]; }; then
    bash "$W/bp.sh" --image "$W/zephyr.bin" --firmware-dir "$W/fw" --out "$W/o6" --fat "$W/card.img" >/dev/null
    mdir -i "$W/card.img" :: | grep -qi config && ok "FAT image holds config.txt" || bad "FAT image lacks config.txt"
else
    echo "skip: no mkfs.vfat/mcopy (FAT image row)"
fi
[ $fail = 0 ] && echo "boot-partition-selftest: all ok" || { echo "boot-partition-selftest: FAILED"; exit 1; }
