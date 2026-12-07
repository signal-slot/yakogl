#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mkboot_vectors.sh: the AM62P second stage (docs/notes/am62p-direct-boot.md,
# "The second stage"): the images tools/am62p-mkboot.py writes for the eMMC
# user area (Python's zlib) decoded by the loader's own Rust
# (yakogl-boot-stage2: header, CRC-32, inflate): every ok-*.img loads, every
# bad-*.img is refused. The row requires the test's "verified" line (without
# BS2_VECTORS it checks nothing). The LZ4 vectors come from the lz4 command
# ($LZ4 first, else lz4 on PATH; the row's block makes it a gap without
# either); stage2-vectors writes the deflate and uncompressed ones without
# it, so their presence is asserted, not assumed from the verified line. The
# row is in check.rows here.
set -u
cd "$(dirname "$0")/../../../../.." || exit 2
d=$PWD/build/stage2-check
rm -rf "$d"
python3 tools/am62p-mkboot.py stage2-vectors "$d" > /dev/null || exit 1
out=$(BS2_VECTORS="$d" cargo test -q -p yakogl-boot-stage2 mkboot_vectors -- --nocapture 2>&1) ||
  { printf '%s\n' "$out" | tail -20; exit 1; }
printf '%s\n' "$out" | grep -qE '^mkboot_vectors: [0-9]+ images verified' || {
  echo "mkboot_vectors passed without its verified line"
  exit 1
}
[ -f "$d/ok-lz4-mixed.img" ] || {
  echo "stage2-vectors wrote no LZ4 vectors (ok-lz4-mixed.img): stage2-vectors resolved no lz4 command (it reads \$LZ4 first, else lz4 on PATH)"
  exit 1
}
