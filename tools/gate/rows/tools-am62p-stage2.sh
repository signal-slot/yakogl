#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The AM62P second stage (docs/notes/am62p-direct-boot.md, "The second
# stage"): the images am62p-mkboot.py writes for the eMMC user area
# (Python's zlib) decoded by the loader's own Rust (yakogl-boot-stage2:
# header, CRC-32, inflate): every ok-*.img loads, every bad-*.img is
# refused. The row requires the test's "verified" line (without BS2_VECTORS
# it checks nothing).
#
# The LZ4 vectors need the lz4 command, from either side of
# tools/cts/deps.toml: the LZ4 entry built by tools/cts/deps-env.sh --build
# LZ4, exported as $LZ4 and read first (as in tools/am62p-mkboot.py), or the
# ZEPHYR_WS entry's packages, brought by tools/setup-gate-host.sh --install.
# Without it the row is a gap naming what was not checked (--probe), so the
# plan has the same rows on a host with the command and on one without.
# gate-row: row: tools   am62p second stage: mkboot images (stored, deflate, LZ4) decoded by the loader's Rust
# gate-row: run: tools/gate/rows/tools-am62p-stage2.sh
# gate-row: gap-unless: tools/gate/rows/tools-am62p-stage2.sh --probe
# gate-row: scope: tools
# gate-row: reads: Cargo.lock Cargo.toml capi/Cargo.toml driver/rust/Cargo.toml
# gate-row:   driver/samples/zephyr/boot_stage2/loader/** driver/tools/pvrlab/runner/Cargo.toml
# gate-row:   examples/femtovg/check/Cargo.toml examples/slint/check/Cargo.toml
# gate-row:   examples/triangle-rust/Cargo.toml examples/triangle/** src/core/Cargo.toml
# gate-row:   src/mali/genxml/Cargo.toml src/shaderc/online/mali/isa/Cargo.toml tools/*
# gate-row:   tools/*/Cargo.toml tools/*/deps-env.sh tools/*/panthor/Cargo.toml
# gate-row:   tools/*/rows/tools-am62p-stage2.sh
set -u
if [ "${1-}" = --probe ]; then
  { [ -f "${LZ4:-}" ] && [ -x "$LZ4" ]; } || command -v lz4 > /dev/null 2>&1 && exit 0
  echo "am62p second stage: mkboot images decoded by the loader's Rust: no lz4 command and no \$LZ4 (tools/cts/deps-env.sh --build LZ4; or the ZEPHYR_WS packages Debian lz4, app-arch/lz4 via tools/setup-gate-host.sh --install): the second-stage vectors were NOT decoded"
  exit 1
fi
d="$PWD/build/stage2-check"
rm -rf "$d"
python3 tools/am62p-mkboot.py stage2-vectors "$d" > /dev/null || exit 1
out=$(BS2_VECTORS="$d" cargo test -q -p yakogl-boot-stage2 mkboot_vectors -- --nocapture 2>&1) ||
  { printf '%s\n' "$out" | tail -20; exit 1; }
grep -qE '^mkboot_vectors: [0-9]+ images verified' <<<"$out" || {
  echo "mkboot_vectors passed without its verified line"
  exit 1
}
# stage2-vectors writes the deflate and uncompressed vectors without lz4, so
# the LZ4 ones are asserted, not assumed from the verified line.
[ -f "$d/ok-lz4-mixed.img" ] || {
  echo "stage2-vectors wrote no LZ4 vectors (ok-lz4-mixed.img): stage2-vectors resolved no lz4 command (it reads \$LZ4 first, else lz4 on PATH)"
  exit 1
}
