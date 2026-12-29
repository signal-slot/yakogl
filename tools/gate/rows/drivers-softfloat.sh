#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# yakogl-drivers for the target it ships for, aarch64-unknown-none-softfloat
# (no FP/SIMD registers: the code runs at PRE_KERNEL_1 and in ISRs). With
# the target installed for the default toolchain that is a plain check;
# otherwise a nightly with rust-src builds core for it; with neither the row
# is a gap (--probe). The feature sets an image builds: all SoC drivers; the
# AM62P's (the GPU's rgxlayer and the display path); the i.MX 8M Plus GC7000
# kernel side (gpu::vivante); the NanoPC-T6's (rk3588, mali, as
# driver/zephyr/CMakeLists.txt builds it); the i.MX 95's GPU power-on over
# SCMI (imx95, soc::imx95) and the Verdin iMX95's Mali image (imx95, rk3588,
# mali); the Orange Pi Zero 2W's watchdog glue (h618) and GPU probe (h618,
# mali); and none (only the SoC-independent I2C driver, ip::sn65dsi8x).
# gate-row: row: check   yakogl-drivers (aarch64-unknown-none-softfloat)
# gate-row: run: tools/gate/rows/drivers-softfloat.sh
# gate-row: gap-unless: tools/gate/rows/drivers-softfloat.sh --probe
set -u
t=aarch64-unknown-none-softfloat
if [ "${1-}" = --probe ]; then
  rustup target list --installed 2>/dev/null | grep -qx "$t" ||
    [ -d "$(rustc +nightly --print sysroot 2>/dev/null)/lib/rustlib/src/rust/library/core" ] && exit 0
  echo "yakogl-drivers for aarch64-unknown-none-softfloat: neither the target (rustup target add) nor a nightly with rust-src"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
for f in imx8mp,am62p,pvr,vivante am62p,pvr imx8mp,vivante rk3588,mali imx95 imx95,rk3588,mali h618 h618,mali ""; do
  if rustup target list --installed 2>/dev/null | grep -qx "$t"; then
    cargo check -p yakogl-drivers --no-default-features --features "$f" --target "$t" || exit 1
  else
    CARGO_FUTURE_INCOMPAT_REPORT_FREQUENCY=never cargo +nightly check -p yakogl-drivers \
      --no-default-features --features "$f" --target "$t" -Z build-std=core || exit 1
  fi
done
