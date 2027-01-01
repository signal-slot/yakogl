#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# selftest.sh - collect.sh and summarize.py without a board.
#
#   tools/probes/stm32mp257f_dk/env_read/selftest.sh
#
# Builds in $TMPDIR a redundant environment in a 512 KiB image (copies of
# 0x2000 at 0x7e000 and 0x7c000, made with tools/uboot_env.py set), a fake
# fw_printenv and fake /boot listings, and runs summarize.py on identical,
# env-changed, bootcmd-changed, /boot-file-changed, yakogl-only-changed and
# corrupt-CRC cases. A fake ssh on PATH answers collect.sh from the same
# fixture, and logs every command it is sent: none may write. Ends with
# "env_read selftest: N ok, M failed"; exit 0 only when M is 0.
#
# gate-row: row: tools   env_read collect.sh and summarize.py on a fake board (offline)
# gate-row: run: selftest_row tools/probes/stm32mp257f_dk/env_read/selftest.sh
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tools=$(cd "$here/../../.." && pwd)
envtool=$tools/uboot_env.py
sum=$here/summarize.py
col=$here/collect.sh
T=$(mktemp -d "${TMPDIR:-/tmp}/env_read.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
L=(--redundant --size 0x2000 --offset 0x7e000 --offset2 0x7c000)

n=0
failed=0
ok() { n=$((n + 1)); echo "ok   $1"; }
bad() { n=$((n + 1)); failed=$((failed + 1)); echo "FAIL $1"; }
# expect NAME WANT_RC CMD...: the exit code of CMD (output kept in $T/out)
expect() {
    local name=$1 want=$2 rc
    shift 2
    "$@" > "$T/out" 2>&1
    rc=$?
    if [ "$rc" = "$want" ]; then ok "$name"; else bad "$name (exit $rc, want $want)"; sed 's/^/     | /' "$T/out" | head -20; fi
}
has() { if grep -q -- "$2" "$T/out"; then ok "$1"; else bad "$1 (no '$2')"; sed 's/^/     | /' "$T/out" | head -20; fi; }

# ---- the fixture -----------------------------------------------------------
python3 -I - "$T/blank.bin" <<'PY'
import struct, sys, zlib
b = bytearray(b"\xff" * 524288)
data = bytearray(b"\xff" * (0x2000 - 5))
s = (b"scriptaddr=0x84000000\0kernel_addr_r=0x84000000\0fdt_addr_r=0x8c000000\0"
     b"ramdisk_addr_r=0x8d000000\0boot_targets=mmc1 mmc0 usb0\0boot_prefixes=/ /boot/\0"
     b"boot_scripts=boot.scr.uimg boot.scr\0boot_syslinux_conf=extlinux/extlinux.conf\0"
     b"bootdelay=1\0bootcmd=run bootcmd_stm32mp\0bootcount=0\0\0")
data[:len(s)] = s
for off, flags in ((0x7e000, 1), (0x7c000, 0)):
    b[off:off + 4] = struct.pack("<I", zlib.crc32(bytes(data)))
    b[off + 4] = flags
    b[off + 5:off + 0x2000] = data
open(sys.argv[1], "wb").write(b)
PY
base=$T/base.bin
mv "$T/blank.bin" "$base"
python3 -I "$envtool" "${L[@]}" set "$base" "$T/env-changed.bin" bootdelay=3 > /dev/null
python3 -I "$envtool" "${L[@]}" set "$base" "$T/boot-changed.bin" bootcmd='run yakogl' > /dev/null
# the corrupt one: a flipped data byte in the active copy
cp "$base" "$T/corrupt.bin"
printf 'Z' | dd of="$T/corrupt.bin" bs=1 seek=$((0x7e000 + 12)) conv=notrunc status=none

# mk DIR IMAGE: a collect.sh-shaped directory (fw_printenv from the image)
mk() {
    mkdir -p "$1/boot"
    cp "$2" "$1/u-boot-env.bin"
    python3 -I "$envtool" "${L[@]}" print "$2" > "$1/fw_printenv.txt" 2> /dev/null
    echo /dev/mmcblk1p7 > "$1/u-boot-env.dev"
    echo SD > "$1/disk-type.txt"
    echo "/dev/mmcblk1p8 ext4" > "$1/boot-mount.txt"
    printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/mmcblk1p8 120000 20000 100000 17%% /boot\n' > "$1/boot-df.txt"
    printf '%s  ./Image\n%s  ./stm32mp257f-dk.dtb\n%s  ./extlinux/extlinux.conf\n%s  ./yakogl/mp2_hello.bin\n' \
        "$(printf 'a%.0s' $(seq 64))" "$(printf 'b%.0s' $(seq 64))" "$(printf 'c%.0s' $(seq 64))" "$(printf 'd%.0s' $(seq 64))" > "$1/boot-sha256.txt"
    printf '1000 ./Image\n2000 ./stm32mp257f-dk.dtb\n300 ./extlinux/extlinux.conf\n400 ./yakogl/mp2_hello.bin\n' > "$1/boot-sizes.txt"
}
# setsha DIR NAME CHAR: that file's sha256 becomes 64 CHARs
setsha() {
    local h
    h=$(head -c 64 /dev/zero | tr '\0' "$3")
    awk -v n="$2" -v h="$h" '{ if ($2 == n) $1 = h; print $1 "  " $2 }' "$1/boot-sha256.txt" > "$1/x" && mv "$1/x" "$1/boot-sha256.txt"
}
mk "$T/a" "$base"
mk "$T/same" "$base"
mk "$T/envchg" "$T/env-changed.bin"
mk "$T/bootcmd" "$T/boot-changed.bin"
mk "$T/filechg" "$base"
setsha "$T/filechg" ./extlinux/extlinux.conf e
mk "$T/yako" "$base"
setsha "$T/yako" ./yakogl/mp2_hello.bin f
echo "1 ./yakogl/extra.bin" >> "$T/yako/boot-sizes.txt"
echo "$(head -c 64 /dev/zero | tr '\0' 9)  ./yakogl/extra.bin" >> "$T/yako/boot-sha256.txt"
mk "$T/corrupt" "$T/corrupt.bin"

# ---- summarize.py ----------------------------------------------------------
S=(python3 -I "$sum")
expect "single: a good directory renders" 0 "${S[@]}" "$T/a"
has "single: section-11 variable row" '^| bootcmd | run bootcmd_stm32mp |'
has "single: an unset variable is shown" '^| altbootcmd | (unset) |'
has "single: the partition size" '524288 bytes'
has "single: both copies checked" 'active copy'
has "single: bootfs partition number" '^| bootfs partition number | 8 |'
has "single: free space" '100000 KiB free'
has "single: /boot file row" '^| ./Image | 1000 |'
expect "identical directories" 0 "${S[@]}" "$T/a" "$T/same"
has "identical: result" 'RESULT: IDENTICAL'
has "identical: fw_printenv diff empty" 'fw_printenv diff: empty'
expect "env changed" 1 "${S[@]}" "$T/a" "$T/envchg"
has "env changed: the variable is named" '^| bootdelay | 1 | 3 |'
expect "bootcmd changed" 1 "${S[@]}" "$T/a" "$T/bootcmd"
has "bootcmd changed: shown" '^| bootcmd '
expect "stock /boot file changed" 1 "${S[@]}" "$T/a" "$T/filechg"
has "/boot file changed: named" 'extlinux/extlinux.conf'
expect "yakogl/ only changed" 0 "${S[@]}" "$T/a" "$T/yako"
has "yakogl/ only: ignored" 'ignored: 2 file'
expect "corrupt CRC, single" 1 "${S[@]}" "$T/corrupt"
has "corrupt CRC: reported" 'FAILED'
expect "corrupt CRC, compare" 1 "${S[@]}" "$T/a" "$T/corrupt"
expect "a missing directory is a usage error" 2 "${S[@]}" "$T/nope"
# an image that differs only in the inactive copy is still a difference
python3 -I "$envtool" "${L[@]}" set "$base" "$T/inactive.bin" zzz=1 > /dev/null
mk "$T/inact" "$T/inactive.bin"
cp "$base" "$T/inact/u-boot-env.bin"
dd if="$T/inactive.bin" of="$T/inact/u-boot-env.bin" bs=1 skip=$((0x7c000)) seek=$((0x7c000)) count=$((0x2000)) conv=notrunc status=none
cp "$T/a/fw_printenv.txt" "$T/inact/fw_printenv.txt"
expect "an image byte differs, fw_printenv does not" 1 "${S[@]}" "$T/a" "$T/inact"

# the DK's case: fw_printenv fails, the partition is good
mkdir -p "$T/fwbad"; cp -R "$T/same/." "$T/fwbad/"
printf 'Cannot initialize environment\n' > "$T/fwbad/fw_printenv.txt"
expect "fw_printenv error only, identical partitions" 0 "${S[@]}" "$T/a" "$T/fwbad"
has "fw_printenv error: empty diff" 'fw_printenv diff: empty'
has "fw_printenv error: flagged" 'fw_printenv unavailable'
has "fw_printenv error: identical" 'RESULT: IDENTICAL'
mkdir -p "$T/fwbad2"; cp -R "$T/envchg/." "$T/fwbad2/"
printf 'Cannot initialize environment\n' > "$T/fwbad2/fw_printenv.txt"
expect "fw_printenv error, a variable changed in the partition" 1 "${S[@]}" "$T/a" "$T/fwbad2"
has "partition change: variable named" '^| bootdelay | 1 | 3 |'
expect "fw_printenv error, single" 0 "${S[@]}" "$T/fwbad"
has "single: flagged" 'fw_printenv unavailable'
has "single: variables from the partition" '^| bootcmd | run bootcmd_stm32mp |'

# ---- collect.sh against a fake ssh -----------------------------------------
mkdir -p "$T/bin"
cat > "$T/bin/ssh" <<'EOF'
#!/bin/bash
# fake ssh: the last argument is the remote command; log it, answer from $FAKE
cmd=${*: -1}
echo "$cmd" >> "$FAKE/ssh.log"
case $cmd in
    findmnt*) echo "/dev/${CARD:-mmcblk1}p8 ext4" ;;
    "cat /sys/block/"*) case $cmd in *"/${CARD:-mmcblk1}/"*) echo "${CTYPE:-SD}" ;; *) echo MMC ;; esac ;;
    "lsblk -rno"*) c=${CARD:-mmcblk1}
        printf '/dev/%s \n/dev/%sp7 u-boot-env\n/dev/%sp8 bootfs\n' "$c" "$c" "$c" ;;
    "lsblk -o"*) echo "NAME SIZE TYPE PARTLABEL MOUNTPOINT"; echo "${CARD:-mmcblk1}p8 1G part bootfs /boot" ;;
    *fw_printenv*) cat "$FAKE/a/fw_printenv.txt" ;;
    *"dd if="*) cat "$FAKE/a/u-boot-env.bin" ;;
    "ls -lR"*) echo "total 0" ;;
    *"-printf"*) cat "$FAKE/a/boot-sizes.txt" ;;
    *sha256sum*) if [ -n "${FAKE_BOOT:-}" ]; then # run it, on a tree of ours, with the DK's xargs
            PATH=$FAKE/board:$PATH sh -c "${cmd/cd \/boot/cd \"\$FAKE_BOOT\"}"
        else cat "$FAKE/a/boot-sha256.txt"; fi ;;
    "df -P"*) cat "$FAKE/a/boot-df.txt" ;;
    *) echo "fake ssh: unexpected command: $cmd" >&2; exit 9 ;;
esac
EOF
chmod +x "$T/bin/ssh"
export FAKE=$T
PATH=$T/bin:$PATH BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh reads a fake board" 0 bash "$col" "$T/got"
expect "collected directory equals the fixture" 0 python3 -I "$sum" "$T/a" "$T/got"
expect "collect.sh without BOARD_HOST refuses" 2 env -u BOARD_HOST bash "$col" "$T/got2"
expect "collect.sh without an argument refuses" 2 env BOARD_HOST=x bash "$col"
# a failing fw_printenv (the DK's) does not fail collect.sh
# shellcheck disable=SC2016 # the fake ssh expands these, not this script
sed -i 's|^    \*fw_printenv\*) cat .*|    *fw_printenv*) if [ -n "${FWFAIL:-}" ]; then echo "Cannot initialize environment" >\&2; exit 1; fi; cat "$FAKE/a/fw_printenv.txt" ;;|' "$T/bin/ssh"
PATH=$T/bin:$PATH FWFAIL=1 BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh tolerates a failing fw_printenv" 0 bash "$col" "$T/got3"
has "failing fw_printenv: error kept" 'fw_printenv failed'
expect "failing fw_printenv: partition equals the fixture" 0 python3 -I "$sum" "$T/a" "$T/got3"
# the real numbering (card mmcblk0, eMMC mmcblk1 with the same labels), a
# renumbered card (mmcblk2), an MMC-type /boot (refused)
for c in mmcblk0 mmcblk2; do
    PATH=$T/bin:$PATH CARD=$c BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh: card on $c" 0 bash "$col" "$T/g-$c"
    has "card on $c: resolved node recorded" "card /dev/$c, u-boot-env /dev/${c}p7"
    if [ "$(cat "$T/g-$c/u-boot-env.dev")" = "/dev/${c}p7" ] && [ "$(cat "$T/g-$c/disk-type.txt")" = SD ]; then ok "card on $c: u-boot-env.dev and disk-type.txt"; else bad "card on $c: u-boot-env.dev and disk-type.txt"; fi
done
PATH=$T/bin:$PATH CARD=mmcblk1 CTYPE=MMC BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh: MMC-type /boot is refused" 2 bash "$col" "$T/g-mmc"
has "MMC /boot: reason" 'not SD'
if [ -e "$T/g-mmc/u-boot-env.bin" ]; then bad "MMC /boot: nothing of the partition was read"; else ok "MMC /boot: nothing of the partition was read"; fi
# before on mmcblk2, after on mmcblk0: the same fixture, an empty diff
expect "renumbered card: empty diff" 0 python3 -I "$sum" "$T/g-mmcblk2" "$T/g-mmcblk0"
has "renumbered card: identical" 'RESULT: IDENTICAL'
mkdir -p "$T/mmcdir"; cp -R "$T/same/." "$T/mmcdir/"; echo MMC > "$T/mmcdir/disk-type.txt"
expect "a non-SD read in a comparison differs" 1 python3 -I "$sum" "$T/a" "$T/mmcdir"
# the /boot listing, run for real on a tree with spaces in its names; the
# board's xargs is BusyBox's, built without -0
mkdir -p "$T/board" "$T/tree/a dir" "$T/tree/yakogl"
# shellcheck disable=SC2016 # the fake xargs expands these, not this script
printf '#!/bin/sh\nfor a; do case "$a" in -0 | --null) echo "xargs: invalid option -- 0" >&2; exit 1 ;; esac; done\nexec /usr/bin/xargs "$@"\n' > "$T/board/xargs"
chmod +x "$T/board/xargs"
for f in Image 'a b' 'a-b' 'B' 'a dir/two  spaces' ' leading' 'yakogl/x y'; do printf '%s\n' "$f" > "$T/tree/$f"; done
PATH=$T/bin:$PATH FAKE_BOOT=$T/tree BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh lists a tree with spaces in its names" 0 bash "$col" "$T/g-tree"
(cd "$T/tree" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) > "$T/old-form.txt"
if cmp -s "$T/old-form.txt" "$T/g-tree/boot-sha256.txt"; then ok "the listing prints the lines of the old xargs -0 form"; else bad "the listing prints the lines of the old xargs -0 form"; diff "$T/old-form.txt" "$T/g-tree/boot-sha256.txt" | head; fi
printf '#!/bin/sh\n/usr/bin/sha256sum "$@"\nexit 1\n' > "$T/board/sha256sum"
chmod +x "$T/board/sha256sum"
PATH=$T/bin:$PATH FAKE_BOOT=$T/tree BOARD_HOST=user@board MP2_SUDO='' expect "collect.sh: a file that cannot be hashed fails the listing" 3 bash "$col" "$T/g-unread"
rm -f "$T/board/sha256sum"
if grep -q 'xargs -0' "$T/ssh.log"; then bad "no command sent to the board needs xargs -0"; else ok "no command sent to the board needs xargs -0"; fi
# every command sent is one of the read-only ones
if grep -Eq 'fw_setenv|dd of=|mount|modprobe|rmmod|insmod|tailscale|sshd|systemctl| > /dev|tee ' "$T/ssh.log"; then
    bad "no write command was sent to the board"; cat "$T/ssh.log"
else
    ok "no write command was sent to the board"
fi

# ---- the script itself: forbidden commands (comment lines excluded) --------
code=$(grep -v '^[[:space:]]*#' "$col")
for pat in 'fw_setenv' 'dd of=' 'mount ' 'umount' 'modprobe' 'rmmod' 'insmod' 'tailscale' 'sshd' 'systemctl' 'mkfs' 'tee '; do
    if grep -q -- "$pat" <<<"$code"; then bad "collect.sh has no '$pat'"; else ok "collect.sh has no '$pat'"; fi
done
# no board identity in the new files
if grep -nE '([0-9]{1,3}\.){3}[0-9]{1,3}|/dev/tty|\.ts\.net' "$here"/collect.sh "$here"/summarize.py "$here"/README.md; then
    bad "no address, host name or tty path in the files"
else
    ok "no address, host name or tty path in the files"
fi
if command -v shellcheck > /dev/null; then
    if shellcheck "$col" "$here/selftest.sh" > "$T/out" 2>&1; then ok "shellcheck"; else bad "shellcheck"; head -20 "$T/out"; fi
else
    echo "skip shellcheck: not installed"
fi

echo "env_read selftest: $((n - failed)) ok, $failed failed"
[ "$failed" = 0 ]
