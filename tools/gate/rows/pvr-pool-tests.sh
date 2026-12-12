#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The PowerVR render pool's free lists (driver/rust/src/gpu/pvr/pool.rs, the
# pool pvr_render.c calls in the Zephyr build): its host tests, the golden
# trace of the C pool it replaced replayed to equality among them. They also
# run in the "test    yakogl-drivers" row; this row asserts their population
# (the count and the golden test by name), so a test that stops being
# compiled or matched fails here instead of shrinking the row. A full table
# puts the free on the overflow chain, never drops it. The top region's
# tests and the glmark2/Slint/cluster replays on the AM62P's layout
# (pool/tests/replay.rs) are among them, glmark2's replay with the
# POT-extent NPOT chains per carve-out (pool/tests/replay/carveout.rs:
# refused at 64 MiB, fits the glmark2 image's overlay carve-out), and the
# same with the partial render's scratch reserved at the window's size
# (pool/tests/replay/pr_scratch.rs: the colour scratch fits at 800x600 and
# costs terrain its last HWRT block, the depth/stencil one costs refract).
#
# The row's command is check.sh's cargo_test_judged: this script reads the
# tests' output on stdin and cargo_test's status in CARGO_TEST_STATUS.
# gate-row: row: test    pvr render pool (Rust; the C pool's golden trace replayed, 38 tests)
# gate-row: run: cargo_test_judged tools/gate/rows/pvr-pool-tests.sh -- --no-fail-fast -p yakogl-drivers --all-features
# gate-row:   gpu::pvr::pool::
# gate-row: scope: pvr drivers
set -u
want=38
out=$(cat)
if [ "${CARGO_TEST_STATUS:?the command of the row, cargo_test_judged, sets it}" -ne 0 ]; then
  printf '%s\n' "$out" | tail -20
  exit 1
fi
grep -qE "^test result: ok\. $want passed; 0 failed; 0 ignored;" <<<"$out" || {
  echo "pvr pool tests: not exactly $want passed:"
  grep -m3 -E '^test result' <<<"$out"
  exit 1
}
grep -qE 'pool::tests::the_rust_pool_replays_the_c_pools_golden_trace \.\.\. ok$' <<<"$out" || {
  echo "pvr pool tests: the golden-trace replay did not run"
  exit 1
}
