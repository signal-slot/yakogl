#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# yakogl-mali-panfrost (tools/mali/panfrost) is built for the board (aarch64
# Linux, static; its README gives the command), and its host rows
# (tools/mali/check.rows) do not compile its aarch64 cfg arms (libc's types
# differ there). This lints the crate for the board's target. clippy does
# not link, so the rustup target is all it needs; without it the row is a
# gap (--probe). The board binary itself is not linked by a row.
# gate-row: row: clippy  yakogl-mali-panfrost (aarch64-unknown-linux-gnu)
# gate-row: run: tools/gate/rows/mali-panfrost-aarch64-clippy.sh
# gate-row: gap-unless: tools/gate/rows/mali-panfrost-aarch64-clippy.sh --probe
set -u
t=aarch64-unknown-linux-gnu
if [ "${1-}" = --probe ]; then
  rustup target list --installed 2>/dev/null | grep -qx "$t" && exit 0
  echo "clippy  yakogl-mali-panfrost ($t): needs rustup target $t"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
cargo clippy -p yakogl-mali-panfrost --all-targets --no-deps --target "$t"
