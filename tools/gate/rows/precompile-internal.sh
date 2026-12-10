#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The back ends' own programs (the frame and clear quads' shaders; the list's
# `internal` lines), committed as src/pvr/internal.rs and
# src/vivante/internal.rs because every image binds them, compiler or not:
# made again by our compiler and required to be the committed bytes, so a
# compiler change that moves one of them moves the file in the same commit
# (and tests/internal_programs.rs runs the new programs against Mesa's).
# gate-row: row: gen     src/pvr/internal.rs == yakogl-precompile --internal (our compiler)
# gate-row: run: tools/gate/rows/precompile-internal.sh powervr
# gate-row: scope: precompile pvr vivante
# gate-row: uses: w:precompile-bin
#
# gate-row: row: gen     src/vivante/internal.rs == yakogl-precompile --internal (our compiler)
# gate-row: run: tools/gate/rows/precompile-internal.sh vivante
# gate-row: scope: precompile pvr vivante
# gate-row: uses: w:precompile-bin
set -u
. tools/gate/cargo.sh
cargo_state row
case "${1-}" in
powervr) cargo run -q -p yakogl-precompile --features gpu-powervr -- --internal --verify src/pvr/internal.rs ;;
vivante) cargo run -q -p yakogl-precompile --features gpu-vivante -- --internal --verify src/vivante/internal.rs ;;
*) echo "usage: tools/gate/rows/precompile-internal.sh powervr|vivante" >&2; exit 2 ;;
esac
