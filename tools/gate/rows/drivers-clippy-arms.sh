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
# watchdog glue (h618) and GPU probe (h618, mali: gpu::mali::jm). The V3D
# has no feature in this crate (its driver is C, driver/src/v3d). A new
# feature or knob joins this list.
#
# The sets run on four workers at once, each in a target directory of its own
# that all its sets share, not one a set (cargo.sh). The host tests'
# dev-dependency is the GL stack (the yakogl crate and its workspace crates)
# with the same features in every set, so a worker builds it once; after
# that a set is mostly clippy on yakogl-drivers' own unit-test target, one
# compiler on one core. cargo builds one at a time in a directory, so the
# workers cannot share one. A set stays with its worker (its place in the
# list), so a warm run finds its units. The directories are under
# $GATE_TARGET/set and held as cargo.sh holds its own (set_prune.sh). The
# weight is the four compilers the row keeps busy (pool.sh).
# gate-row: row: clippy  yakogl-drivers, each shipped feature arm (-D warnings)
# gate-row: run: tools/gate/rows/drivers-clippy-arms.sh
# gate-row: weight: 4
set -u
. tools/gate/cargo.sh
cargo_state row
sets=("" imx8mp am62p pvr am62p,pvr am62p,pvr,pvr-fine-wait am62p,pvr,pvr-kick-times
  am62p,pvr,pvr-fine-wait,pvr-kick-times am62p,pvr,pvr-grow-scene imx8mp,vivante rk3588,mali imx95
  imx95,rk3588,mali h618 h618,mali)
workers=4
logs=$(mktemp -d) || exit 1
trap 'rm -rf "$logs"' EXIT
for ((w = 0; w < workers; w++)); do
  b=clippy-dev-yakogl-drivers-arms-$w
  gate_set_hold "$b"
  [ -z "${ROW_SEQ-}" ] || echo "$b" >> "$ROWS_ABS/$ROW_SEQ.sets"
  for ((i = w; i < ${#sets[@]}; i += workers)); do
    CARGO_TARGET_DIR="$GATE_TARGET/set/$b" cargo clippy -p yakogl-drivers --no-default-features \
      --features "${sets[i]}" --all-targets -- -D warnings > "$logs/$i.out" 2>&1 || : > "$logs/$i.failed"
  done &
done
wait
rc=0
for i in "${!sets[@]}"; do
  echo "== yakogl-drivers features [${sets[i]}]"
  cat "$logs/$i.out" || rc=1
done
for i in "${!sets[@]}"; do
  [ ! -e "$logs/$i.failed" ] || { echo "clippy refused yakogl-drivers features [${sets[i]}]"; rc=1; }
done
exit "$rc"
