#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# yakogl-drivers with --all-features is not every arm that ships: a cfg arm
# can lint clean with all features on and fail with one of them off. So
# clippy each feature set an image or a knob builds, alone, with -D
# warnings: none, each SoC, the PowerVR rgxlayer alone and as the AM62P
# builds it, with each opt-in knob and both, the i.MX 8M Plus GC7000 side,
# the NanoPC-T6's (rk3588, mali: the watchdog glue, the GPU power-on, the
# firmware), the i.MX 95's GPU power-on over SCMI (imx95), the Verdin
# iMX95's Mali image (imx95, rk3588, mali), and the Orange Pi Zero 2W's
# watchdog glue (h618), GPU probe (h618, mali: gpu::mali::jm) and faults
# on purpose (h618-inject). The V3D
# has no feature in this crate (its driver is C, driver/src/v3d). A new
# feature or knob joins this list.
# gate-row: row: clippy  yakogl-drivers, each shipped feature arm (-D warnings)
# gate-row: run: tools/gate/rows/drivers-clippy-arms.sh
set -u
. tools/gate/cargo.sh
cargo_state row
for f in "" imx8mp am62p pvr am62p,pvr am62p,pvr,pvr-fine-wait am62p,pvr,pvr-kick-times \
  am62p,pvr,pvr-fine-wait,pvr-kick-times am62p,pvr,pvr-grow-scene imx8mp,vivante rk3588,mali imx95 \
  imx95,rk3588,mali h618 h618,mali h618-inject; do
  echo "== yakogl-drivers features [$f]"
  cargo clippy -p yakogl-drivers --no-default-features --features "$f" --all-targets -- -D warnings ||
    { echo "clippy refused yakogl-drivers features [$f]"; exit 1; }
done
