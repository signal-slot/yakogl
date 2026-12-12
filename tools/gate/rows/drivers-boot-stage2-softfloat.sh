#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The AM62P second-stage loader (driver/samples/zephyr/boot_stage2/loader,
# the yakogl-boot-stage2 crate) linted for the target it ships for,
# aarch64-unknown-none-softfloat (the jump is inline assembly there): with
# the installed target, or else with a nightly that has rust-src, which
# builds core for it; with neither the row is a gap (--probe). Its host rows
# are in driver/samples/check.rows.
# gate-row: row: clippy  yakogl-boot-stage2 (aarch64-unknown-none-softfloat)
# gate-row: run: tools/gate/rows/drivers-boot-stage2-softfloat.sh
# gate-row: gap-unless: tools/gate/rows/drivers-boot-stage2-softfloat.sh --probe
# gate-row: scope: drivers pvr vivante
set -u
t=aarch64-unknown-none-softfloat
if [ "${1-}" = --probe ]; then
  rustup target list --installed 2>/dev/null | grep -qx "$t" ||
    [ -d "$(rustc +nightly --print sysroot 2>/dev/null)/lib/rustlib/src/rust/library/core" ] && exit 0
  echo "yakogl-boot-stage2 for aarch64-unknown-none-softfloat: neither the target (rustup target add) nor a nightly with rust-src"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
if rustup target list --installed 2>/dev/null | grep -qx "$t"; then
  cargo clippy -p yakogl-boot-stage2 --target "$t"
else
  CARGO_FUTURE_INCOMPAT_REPORT_FREQUENCY=never cargo +nightly clippy -p yakogl-boot-stage2 \
    --target "$t" -Z build-std=core
fi
