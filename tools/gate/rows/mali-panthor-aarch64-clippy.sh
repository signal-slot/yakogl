#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# yakogl-mali-panthor (tools/mali/panthor) is built for the board (aarch64
# Linux; tools/mali/panthor/run-on-board.sh links it static), and its host
# rows (tools/mali/check.rows) do not compile its aarch64 cfg arms. This
# lints the crate for the board's target. clippy does not link, so the
# rustup target is all it needs; without it the row is a gap (--probe).
# `--no-deps`: the crate links the library, which is not linted for an
# aarch64 Linux target (c_char is u8 there, and casts the host needs are
# unnecessary); the library's aarch64 builds have their own clippy rows, and
# this row lints this crate's own code. The board binary itself is linked by
# run-on-board.sh, which prints its build line in the board output: the gate
# hosts carry no cross gcc, so no row links it here.
# gate-row: row: clippy  yakogl-mali-panthor (aarch64-unknown-linux-gnu)
# gate-row: run: tools/gate/rows/mali-panthor-aarch64-clippy.sh
# gate-row: gap-unless: tools/gate/rows/mali-panthor-aarch64-clippy.sh --probe
# gate-row: scope: mali gltest
set -u
t=aarch64-unknown-linux-gnu
if [ "${1-}" = --probe ]; then
  rustup target list --installed 2>/dev/null | grep -qx "$t" && exit 0
  echo "clippy  yakogl-mali-panthor ($t): needs rustup target $t"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
cargo clippy -p yakogl-mali-panthor --all-targets --no-deps --target "$t"
