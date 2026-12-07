#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# carried_zephyr_check.sh: the Zephyr files driver/ carries for the Raspberry
# Pi Zero 2 W (the board, the BCM2710 SoC, its interrupt controllers;
# driver/UPSTREAM.zephyr-rpi_zero_2w) are the upstream files plus the
# recorded patches and nothing else: on a copy, the patches reversed (last
# first, exact context) give every listed hash, and the patches directory
# holds exactly the patches the record lists. git apply, outside any
# repository (the copy's parent is a ceiling), reverses them: git is on every
# gate host, patch(1) need not be. The gate's row is in driver/check.rows.
set -u
cd "$(dirname "$0")/../.." || exit 2
declare u="$PWD/driver/UPSTREAM.zephyr-rpi_zero_2w" t f p listed present
mkdir -p build/check || exit 1
listed=$(grep -oE 'patches/zephyr-rpi_zero_2w/[0-9]{4}-[^ ]+\.patch' "$u" | sort -u)
present=$(cd driver && ls patches/zephyr-rpi_zero_2w/*.patch | sort)
[ "$listed" = "$present" ] || {
  echo "driver/patches/zephyr-rpi_zero_2w/ and the patches: of $u differ:"
  diff <(echo "$listed") <(echo "$present")
  exit 1
}
t=$(mktemp -d "$PWD/build/check/carried-zephyr.XXXXXX") || exit 1
for f in $(awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $2}' "$u"); do
  mkdir -p "$t/${f%/*}" && cp "driver/$f" "$t/$f" || { rm -rf "$t"; exit 1; }
done
for p in $(sort -r <<<"$listed"); do
  GIT_CEILING_DIRECTORIES="${t%/*}" git -C "$t" apply -R -p1 "$PWD/driver/$p" ||
    { echo "driver/$p does not reverse on the carried files"; rm -rf "$t"; exit 1; }
done
(cd "$t" && awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $1 "  " $2}' "$u" | sha256sum --quiet -c -) ||
  { rm -rf "$t"; exit 1; }
rm -rf "$t"
