#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2's shaders through the online compiler of each back end
# (tests/glmark2_corpus.rs). The corpus is GPL-3.0 text and never committed:
# tools/hostharness/glmark2/run.sh generates it from GLMARK2_SRC (glmark2 at
# the pinned commit) into build/glmark2-host/shaders. Without GLMARK2_SRC
# the row is a gap (--probe). The same run's logs must hold no depth texture
# sampled stale (shadow and refract on the PowerVR, pvr-depth-resolve: "the
# backend did not resolve its depth"), and no GL error: the GC7000's run has
# the i.MX8MP glmark2 image's GPU memory (run.sh, YAKOGL_GC_CARVEOUT_BYTES),
# where a smaller carve-out raised GL errors in terrain, shadow and refract.
#
# The row regenerates build/glmark2-host/shaders, which
# tests/glmark2_corpus.rs in every test row reads, so it runs alone
# (w:tree). `tools` is among its scopes because it runs
# tools/hostharness/glmark2/run.sh: a change there reaches it. A change of
# its test target reaches it too (tests:).
#
# When the corpus is generated the row leaves a mark in the run's row
# directory: the V3D 7.1 corpus row (tools/gate/rows/v3d71-corpus.sh), which
# is planned after this one and so runs after it, reads this corpus then
# and generates its own otherwise.
# gate-row: row: test    glmark2 corpus generated from GLMARK2_SRC compiles and links (tests/glmark2_corpus.rs)
# gate-row: run: tools/gate/rows/tools-glmark2-corpus.sh
# gate-row: gap-unless: tools/gate/rows/tools-glmark2-corpus.sh --probe
# gate-row: quick: no
# gate-row: scope: pvr vivante v3d tools
# gate-row: uses: w:tree
# gate-row: tests: glmark2_corpus
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ] && exit 0
  echo "glmark2 corpus: no glmark2 tree at GLMARK2_SRC='${GLMARK2_SRC-}' (set GLMARK2_SRC): the glmark2 shaders were NOT compiled"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
mkdir -p build || exit 1
GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-host powervr vivante \
  >build/glmark2-host.log 2>&1 || { tail -20 build/glmark2-host.log; exit 1; }
[ -z "${ROWS_ABS-}" ] || : > "$ROWS_ABS/glmark2-corpus.made"
stale=$(grep -l 'did not resolve its depth' build/glmark2-host/logs/*/*.log || true)
[ -z "$stale" ] || { echo "a depth texture sampled stale in: $stale"; exit 1; }
glerr=$(grep -l -E 'GL error 0x[0-9a-f]+ in ' build/glmark2-host/logs/*/*.log || true)
[ -z "$glerr" ] || {
  echo "GL errors in: $glerr"
  grep -h -E 'GL error 0x|GC carve-out' build/glmark2-host/logs/*/*.log | sort | uniq -c | head -20
  exit 1
}
# and headroom: each entry's GC memory peak (the sum of its heaps' "at
# most", an upper bound) within 3/4 of the modelled carve-out. The host
# returns a free at once and runs one entry per process; the board holds a
# free until its kick completes and runs every entry in one fragmenting
# pool, so a peak near the carve-out here is GL errors there.
budget=$(sed -n 's/^YAKOGL_GC_CARVEOUT_BYTES=\([0-9]*\).*/\1/p' build/glmark2-host/gc-settings.txt)
[ -n "$budget" ] || { echo "no YAKOGL_GC_CARVEOUT_BYTES in build/glmark2-host/gc-settings.txt"; exit 1; }
tight=$(for f in build/glmark2-host/logs/vivante/*.log; do
  awk -v b="$budget" -v f="${f##*/}" '/osal\(linux\): heap 0x/ {
      for (i = 2; i < NF; i++) if ($i == "at" && $(i + 1) == "most,") s += $(i - 1)
    } END { if (s * 4 > b * 3) printf "entry %s: %d of %d bytes\n", f, s, b }' "$f"
done)
[ -z "$tight" ] || { echo "GC7000 peak above 3/4 of the i.MX8MP glmark2 carve-out:"; echo "$tight"; exit 1; }
# Plain `cargo test`, not check.sh's cargo_test: the corpus is generated
# under build/, outside git, so no key of the test cache covers it.
for c in host-test,gpu-powervr,shaderc-online host-test,gpu-vivante,shaderc-online \
  host-test,gpu-v3d,shaderc-online,no-shader-table; do
  GLMARK2_CORPUS="$PWD/build/glmark2-host/shaders" cargo test --no-default-features --features "$c" \
    --test glmark2_corpus -- --nocapture 2>&1 | grep -E '^(SKIP|test result|(powervr|gc7000|v3d):)' || exit 1
done
