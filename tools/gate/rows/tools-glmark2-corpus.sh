#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2's shaders through the online compiler of each back end: the row
# generates the corpus and runs every root test target that reads it
# (issue #33913). The corpus is GPL-3.0 text and never committed:
# tools/hostharness/glmark2/run.sh generates it from GLMARK2_SRC (glmark2 at
# the pinned commit) into build/glmark2-corpus/shaders. Without GLMARK2_SRC
# the row is a gap (--probe). The same run's logs must hold no depth texture
# sampled stale (shadow and refract on the PowerVR, pvr-depth-resolve: "the
# backend did not resolve its depth"), and no GL error: the GC7000's run has
# the i.MX8MP glmark2 image's GPU memory (run.sh, YAKOGL_GC_CARVEOUT_BYTES),
# where a smaller carve-out raised GL errors in terrain, shadow and refract.
#
# The tests. A test that reads the corpus (GLMARK2_CORPUS, by default
# build/glmark2-host/shaders) or glmark2's own files (GLMARK2_SRC) is
# #[ignore = "needs the glmark2 corpus: ..."] and fails when it runs where
# there is none (tests/v3d_glmark2_words.rs): the ordinary test rows, which
# have no corpus (it is outside git), report it as ignored, not as passed.
# This row, which knows the corpus is there, is the one that runs it: each
# target (CORPUS_TESTS below, the feature sets of the tests' headers) with
# --include-ignored and with GLMARK2_CORPUS and GLMARK2_SRC set. A new test
# that reads the corpus is added to CORPUS_TESTS and to the `tests:` line;
# the row fails when the two differ.
#
# Not every listed test has that form yet (issue #33909): the others print a
# SKIP line and pass where there is no corpus, so two of them stayed red on
# main for days, each skipping in every row that ran it. The search for a
# SKIP line below is for them, and goes when the last one is #[ignore]d.
#
# What it covers: the PowerVR, GC7000 and V3D 4.2 targets, and the Mali's
# (mali_glmark2_*, mali_gm2_*, in the old walks' build and the shader NIR
# build). The Mali targets read the same corpus texts and files as the
# others: the harness's Mali run (run.sh's opt-in `mali`) writes logs and no
# corpus, so they need none of it and the row does not make it. Not here:
# tests/shaderc71_glmark2_corpus.rs, which the V3D 7.1 corpus row runs
# (tools/gate/rows/v3d71-corpus.sh, the same rule for a SKIP line).
#
# What reaches it: the row builds each back end's library and these test
# targets, so the reads record names the compilers' sources and the tests
# (docs/ci.md, section 3.1), and a change of either runs it.
#
# The row writes a directory of its own, build/glmark2-corpus (and
# build/glmark2-corpus.log, build/check/glmark2-corpus.*.log), and names it
# to its tests with GLMARK2_CORPUS, so it runs beside the other rows: the
# test rows that read the default build/glmark2-host/shaders never see it.
# run.sh writes in the directory it is given only (its CMake and cargo
# builds too; GM2_WRITE=0 leaves the findings files alone). The one other
# reader is the V3D 7.1 corpus row, through the lane glmark2-corpus. The row
# runs tools/hostharness/glmark2/run.sh: a change there reaches it. The test
# targets are built where their feature sets' own rows build them (cargo.sh,
# one target directory per build, cargo's lock on each), so this row builds
# only what no row of the run built before it.
#
# When the corpus is generated the row leaves a mark in the run's row
# directory: the V3D 7.1 corpus row (tools/gate/rows/v3d71-corpus.sh), which
# reads the lane and so starts after this row has ended, reads this corpus
# then and generates its own otherwise.
#
# weight 2: run.sh builds the two GPUs' libraries at once, each ending on one
# core for minutes. From nothing on 4 cores the generation took 382 s and
# 962 CPU seconds (2.5 cores); the rest of the row is cargo's.
# gate-row: row: test    glmark2 corpus generated from GLMARK2_SRC, and every test target that reads it
# gate-row: run: tools/gate/rows/tools-glmark2-corpus.sh
# gate-row: gap-unless: tools/gate/rows/tools-glmark2-corpus.sh --probe
# gate-row: quick: no
# gate-row: uses: w:glmark2-corpus
# gate-row: weight: 2
# gate-row: tests: glmark2_corpus gc_noise_folds gc_sr_shader_count gc_terrain_shader_count gc_terrain_values
# gate-row:   v3d_glmark2_words v3d_terrain_sched_words v3d_terrain_noise_sim
# gate-row:   mali_glmark2_bump_draw mali_glmark2_corpus mali_glmark2_ideas_draw mali_glmark2_refract_draw
# gate-row:   mali_glmark2_shading_draw mali_glmark2_terrain_draw mali_gm2_ideas_finish mali_gm2_terrain_arena
# gate-row:   mali_gm2_terrain_minmax mali_gm2_terrain_nodes mali_gm2_terrain_scratch mali_gm2_terrain_values
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ] && exit 0
  echo "glmark2 corpus: no glmark2 tree at GLMARK2_SRC='${GLMARK2_SRC-}' (set GLMARK2_SRC): the glmark2 shaders were NOT compiled"
  exit 1
fi
. tools/gate/cargo.sh
cargo_state row
mkdir -p build || exit 1
GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-corpus powervr vivante \
  >build/glmark2-corpus.log 2>&1 || { tail -20 build/glmark2-corpus.log; exit 1; }
[ -z "${ROWS_ABS-}" ] || : > "$ROWS_ABS/glmark2-corpus.made"
stale=$(grep -l 'did not resolve its depth' build/glmark2-corpus/logs/*/*.log || true)
[ -z "$stale" ] || { echo "a depth texture sampled stale in: $stale"; exit 1; }
glerr=$(grep -l -E 'GL error 0x[0-9a-f]+ in ' build/glmark2-corpus/logs/*/*.log || true)
[ -z "$glerr" ] || {
  echo "GL errors in: $glerr"
  grep -h -E 'GL error 0x|GC carve-out' build/glmark2-corpus/logs/*/*.log | sort | uniq -c | head -20
  exit 1
}
# and headroom: each entry's GC memory peak (the sum of its heaps' "at
# most", an upper bound) within 3/4 of the modelled carve-out. The host
# returns a free at once and runs one entry per process; the board holds a
# free until its kick completes and runs every entry in one fragmenting
# pool, so a peak near the carve-out here is GL errors there.
budget=$(sed -n 's/^YAKOGL_GC_CARVEOUT_BYTES=\([0-9]*\).*/\1/p' build/glmark2-corpus/gc-settings.txt)
[ -n "$budget" ] || { echo "no YAKOGL_GC_CARVEOUT_BYTES in build/glmark2-corpus/gc-settings.txt"; exit 1; }
tight=$(for f in build/glmark2-corpus/logs/vivante/*.log; do
  awk -v b="$budget" -v f="${f##*/}" '/osal\(linux\): heap 0x/ {
      for (i = 2; i < NF; i++) if ($i == "at" && $(i + 1) == "most,") s += $(i - 1)
    } END { if (s * 4 > b * 3) printf "entry %s: %d of %d bytes\n", f, s, b }' "$f"
done)
[ -z "$tight" ] || { echo "GC7000 peak above 3/4 of the i.MX8MP glmark2 carve-out:"; echo "$tight"; exit 1; }
# The test targets that read the corpus or glmark2's files, by feature set:
# one line each, the features and then the targets.
CORPUS_TESTS=(
  "host-test,gpu-powervr,shaderc-online glmark2_corpus"
  "host-test,gpu-vivante,shaderc-online glmark2_corpus gc_noise_folds gc_sr_shader_count gc_terrain_shader_count gc_terrain_values"
  "host-test,gpu-v3d,shaderc-online v3d_glmark2_words v3d_terrain_sched_words"
  "host-test,gpu-v3d,shaderc-online,no-shader-table glmark2_corpus v3d_terrain_noise_sim"
  "host-test,gpu-mali,shaderc-online,no-shader-table mali_glmark2_bump_draw mali_glmark2_corpus mali_glmark2_ideas_draw
    mali_glmark2_refract_draw mali_glmark2_shading_draw mali_glmark2_terrain_draw mali_gm2_ideas_finish
    mali_gm2_terrain_minmax mali_gm2_terrain_nodes mali_gm2_terrain_values"
  "host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir mali_glmark2_corpus mali_glmark2_terrain_draw
    mali_gm2_terrain_arena mali_gm2_terrain_minmax mali_gm2_terrain_scratch mali_gm2_terrain_values"
)
# the `tests:` line above names exactly these targets
declared=$(sed -n '/^# gate-row: tests:/,/^set -u/{s/^# gate-row: tests://p;s/^# gate-row:   //p}' "$0" | tr ' ' '\n' | grep . | sort -u)
listed=$(for c in "${CORPUS_TESTS[@]}"; do printf '%s\n' ${c#* }; done | sort -u)
[ "$declared" = "$listed" ] || {
  echo "the row's \`tests:\` line and CORPUS_TESTS name different targets:"
  diff <(echo "$declared") <(echo "$listed")
  exit 1
}
# Plain `cargo test`, not check.sh's cargo_test: the corpus is generated
# under build/, outside git, so no key of the test cache covers it. Each
# set's summary goes to the row's log and its whole output to
# build/check/glmark2-corpus.<features>.log.
mkdir -p build/check || exit 1
export GLMARK2_SRC GLMARK2_CORPUS="$PWD/build/glmark2-corpus/shaders"
failed=0
for c in "${CORPUS_TESTS[@]}"; do
  feats=${c%% *}
  targets=()
  # shellcheck disable=SC2086  # the targets are words
  for t in ${c#* }; do targets+=(--test "$t"); done
  log="build/check/glmark2-corpus.$feats.log"
  cargo test --no-fail-fast --no-default-features --features "$feats" "${targets[@]}" -- --include-ignored --nocapture >"$log" 2>&1
  status=$?
  echo "== $feats"
  grep -E '^(test result|(powervr|gc7000|v3d):)|^ +Running |panicked|FAILED' "$log" | sed -E 's/^ +(Running [^ ]+) .*/\1/' | head -80
  [ "$status" -eq 0 ] || { echo "cargo test exited $status (the whole output: $log)"; failed=1; }
  # a target whose tests the feature set compiles out checked nothing either
  if grep -E '^test result: ok\. 0 passed' "$log"; then
    echo "a target ran no test in $feats: nothing of it was checked (the whole output: $log)"
    failed=1
  fi
  # the row made the corpus: a test that skipped it did not check it (the
  # tests not #[ignore]d yet, above)
  if grep -E '(^|[^A-Za-z0-9_])SKIP([^A-Za-z0-9_]|$)' "$log"; then
    echo "a test skipped although GLMARK2_CORPUS and GLMARK2_SRC were set: its glmark2 half was NOT checked (the whole output: $log)"
    failed=1
  fi
done
exit "$failed"
