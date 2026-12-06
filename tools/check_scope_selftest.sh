#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins tools/check.sh --changed's map from a changed path to the rows it
# selects (scope_of_path), and that a diff of nothing runs nothing. A path
# that lands in the wrong scope skips the rows that would have caught its
# break, so the map is pinned here and read in the gate (scope tools).
set -u
cd "$(dirname "$0")/.." || exit 2
# The plans below pin the default CONFIGS. The gate runs this selftest with
# its own environment, so a narrowed YAKOGL_CHECK_CONFIGS would otherwise
# change every plan here (the narrowed plan below sets it itself).
unset YAKOGL_CHECK_CONFIGS
# The same for MESA_V3D_TREE: with a built Mesa tree, check.sh plans three V3D
# Mesa rows instead of four (no "build v3d mesa reference"), so every plan
# below would lose that row on a host that sets it.
unset MESA_V3D_TREE
# And MESA_PAN_TREE: the pan_shc row is a gap without it and a plan row with
# it; the plans below are made without it.
unset MESA_PAN_TREE
# And DEQP_GLES3_TEST_DIR: without the corpus the shaderc rows carry a gap
# naming it; the plans below are made without it.
unset DEQP_GLES3_TEST_DIR
# check.sh fills an unset input from the dependency layout (tools/cts/deps.toml),
# which would bring every variable above back on a host that has one: the plans
# are made with no layout (a directory that does not exist).
export CONNECTED_DEPS_DIR=$PWD/build/check/no-layout
unset CCFARM_DEPS_DIR
fails=0
checks=0
# every scope a path below maps to; a row's `scope` line may name only these
selectable=" all local licence "
want() {
  local path=$1 scope=$2 got
  checks=$((checks + 1))
  got=$(tools/check.sh --scope-of "$path" | cut -d' ' -f2-)
  selectable+="$got "
  if [ "$got" != "$scope" ]; then
    echo "FAIL $path: scope '$got', expected '$scope'"
    fails=$((fails + 1))
  fi
}
# shared layers and the unknown select every row
want src/gl/draw.rs all
want src/lib.rs all
want src/backend.h all
want src/osal/zephyr.c all
want src/shaderc/online/sema.rs all
want src/shaderc/online/mod.rs all
want capi/assemble.cmake all
want Cargo.toml all
want tools/check.sh all
want tools/land.sh all
# a self-test no other line of the map claims reaches the tools rows (its
# own row is one of them); the script it tests, unknown to the map, every row
want tools/some_new_tool_selftest.sh tools
want tools/some-new-tool-selftest.sh tools
want tools/check_pool_selftest.sh tools
want tools/newdir/selftest.sh tools
want tools/some_new_tool.sh all
want tools/selftest_helper.sh all
# it decides which test targets the whole-suite rows build
want tools/check_live_tests.py all
want tools/check_live_tests_selftest.py tools
# every compiler of every row goes through it (the compiler slots)
want tools/check_rustc_slot.py all
want third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml all
want some/new/place.rs all
# one GPU
want src/pvr/draw.rs "pvr treekey"
want src/shaderc/online/powervr/sched.rs "pvr treekey"
want driver/src/pvr_vdm_ppp_gen.c pvr
want driver/src/fw/pvr_fw_blob.h pvr
want tests/reference/blobs.rs "pvr treekey"
want src/vivante/backend.rs "vivante treekey"
want src/shaderc/online/vivante/isa.rs "vivante treekey"
want tools/hal-nxp/gen_regs.py "vivante drivers"
want tests/gc_mipmap_gpu.rs "vivante treekey"
want src/v3d/job.rs "v3d treekey"
want src/shaderc/online/v3d/prepare.rs "v3d v3d71 treekey"
want src/shaderc/online/v3d_abi.rs "v3d treekey"
# V3D 7.1 (Raspberry Pi 5): its files and the shared V3D files reach the
# v3d71 row too; the 4.2-only paths do not
want src/shaderc/online/v3d/isa71.rs "v3d v3d71 treekey"
want src/shaderc/online/v3d/golden71.rs "v3d v3d71 treekey"
want driver/src/v3d/generated/v3d_packet_v71_pack.h "v3d v3d71"
want driver/src/v3d/v3d_hw.c "v3d v3d71"
want tools/v3d/check71.sh "v3d v3d71"
want tools/v3d/check71.d/xbuild71.sh "v3d v3d71"
want tools/v3d/shim71/clear.clif "v3d v3d71"
want tools/v3d/pi5/v3d_ident.txt "v3d v3d71"
want tools/v3d/qpu_counts_71.tsv "v3d v3d71"
want tools/v3d/job_check.c "v3d v3d71"
want tools/mali/pan_shc.c mali
want tools/mali/gate.env mali
want tools/mali/check.sh mali
want tools/mali/route.sh mali
want tools/mali/route_cells.py mali
want tools/mali/nir_refs.py mali
want tools/mali/testdata/fbload_fbload.nir.sha mali
# glsl2pan.py and gl_ref.py import es100.py: both rows
want tools/vivante/es100.py "vivante mali"
want tests/v3d_cube_noseamless.rs "v3d treekey"
want tests/depth_resolve_v3d.rs "v3d treekey"
# gl_FragDepth's host tests (#340): each GPU's fragdepth rows only, and the
# cases file both GPUs'
want tests/es3_fragdepth_v3d.rs "v3d treekey"
want tests/es3_fragdepth_v3d_state.rs "v3d treekey"
want tests/es3_fragdepth_v3d_sim.rs "v3d treekey"
want tests/es3_fragdepth_gc.rs "vivante treekey"
want tests/es3_fragdepth_cases.rs "vivante v3d treekey"
# plan #360's float colour render-target tests: a GPU's own file reaches that
# GPU's rows (as the fragdepth files do); the shared float tests (es3_color_
# buffer_float, es3_half_float_getters, es3_readpixels_half_float,
# es3_half_float_blend, es3_float_surf_abi, es3_blit_int_err,
# es3_half_float_clearbuffer, es3_float32_rt_off, es3_float_target,
# es3_cbf_report_es2, es3_float_pack) map to `tests` and run in every GPU's
# suite row, like every other tests/ file
want tests/es3_half_float_rt_v3d.rs "v3d treekey"
want tests/es3_v3d_f32_rt_key.rs "v3d treekey"
want tests/es3_v3d_clear_float_words.rs "v3d treekey"
want tests/es3_color_buffer_float_v3d.rs "v3d treekey"
want tests/es3_half_float_rt_pvr.rs "pvr treekey"
want tests/es3_half_float_rt_gc.rs "vivante treekey"
want tests/es3_half_float_mrt_gc.rs "vivante treekey"
want src/mali/backend.rs "mali treekey"
want tests/mali_blend_states.rs "mali treekey"
want tests/mali_vcube_magswitch.rs "mali treekey"
# plan #373 later pins (check-rows2)
want tests/mali_vcube_lod.rs "mali treekey"
want tests/mali_draw_inval.rs "mali treekey"
want tests/mali_draw_inval_rest.rs "mali treekey"
want tests/mali_api_stub.rs "mali treekey"
want tests/mali_blend_words.rs "mali treekey"
want tests/mali_fragment_random_cases.rs "mali treekey"
want tests/mali_zs_fidelity.rs "mali treekey"
want tests/mali_recreate_colour.rs "mali treekey"
want tests/mali_rebind_stencil_gl.rs "mali treekey"
want tests/mali_zs_words.rs "mali treekey"
want tests/mali_blend_words_es2.rs "mali treekey"
want tests/mali_blend_states_es2.rs "mali treekey"
want tests/mali_cube_samplers_es2.rs "mali treekey"
want tests/mali_fragment_random_es2.rs "mali treekey"
want tests/mali_draw_oom_es2.rs "mali treekey"
want tests/mali_rgb565_stencil_es2.rs "mali treekey"
want tests/mali_draw_inval_es2.rs "mali treekey"
want tests/mali_glmark2_blend_draw.rs "mali treekey"
# plan #377's dEQP byte-compare tests, their shared module, and the
# deqp_<family>_* references they read
want tests/mali_deqp_intval.rs "mali treekey"
want tests/mali_deqp_colourpair.rs "mali treekey"
# plan #402's additions to the same row
want tests/mali_deqp_vsconst.rs "mali treekey"
want tests/mali_deqp_mixprec3.rs "mali treekey"
want tests/mali_deqp_vsunif.rs "mali treekey"
want tests/mali_deqp_vsloop.rs "mali treekey"
want tests/mali_deqp_fsunif.rs "mali treekey"
want tests/mali_deqp_vsuniarr.rs "mali treekey"
want tests/mali_deqp_fsint.rs "mali treekey"
want tests/mali_deqp_fsint2.rs "mali treekey"
want tests/mali_deqp_vsloop2.rs "mali treekey"
want tests/mali_deqp_fsunif2.rs "mali treekey"
want tests/mali_deqp_varyload.rs "mali treekey"
want tests/mali_deqp_vsmix.rs "mali treekey"
want tests/mali_deqp_fsunif4.rs "mali treekey"
want tests/mali_deqp_irindex4.rs "mali treekey"
want tests/mali_deqp_vsloop3.rs "mali treekey"
want tools/mali/testdata/deqp_vsunif_x.expect.json mali
want tools/mali/testdata/deqp_vsloop_x.expect.json mali
want tools/mali/testdata/deqp_fsunif_x.expect.json mali
want tools/mali/testdata/deqp_vsuniarr_x.expect.json mali
want tools/mali/testdata/deqp_fsint_x.expect.json mali
want tools/mali/testdata/deqp_fsint2_x.expect.json mali
want tools/mali/testdata/deqp_vsloop2_x.expect.json mali
want tools/mali/testdata/deqp_fsunif2_x.expect.json mali
want tools/mali/testdata/deqp_varyload_x.expect.json mali
want tools/mali/testdata/deqp_vsmix_x.expect.json mali
want tools/mali/testdata/deqp_fsunif4_x.expect.json mali
want tools/mali/testdata/deqp_irindex4_x.expect.json mali
want tools/mali/testdata/deqp_vsloop3_x.expect.json mali
want tests/mali_ref_selftest.rs "mali treekey"
want tests/mali_ref/mod.rs "mali treekey"
want tools/mali/testdata/deqp_colourpair_ck_lane.expect.json mali
# plan #377's check rows: the residue and later mali_deqp_* files, and the
# glmark2 compile corpus
want tests/mali_deqp_arithres.rs "mali treekey"
want tests/mali_deqp_varyres.rs "mali treekey"
want tests/mali_deqp_vsunif3.rs "mali treekey"
want tests/mali_deqp_vsuniarr3.rs "mali treekey"
want tests/mali_deqp_vsconst2.rs "mali treekey"
want tests/mali_deqp_mixprec5.rs "mali treekey"
want tests/mali_deqp_fsunif5.rs "mali treekey"
want tests/mali_deqp_vsloop4.rs "mali treekey"
want tests/mali_deqp_varyload2.rs "mali treekey"
want tests/mali_deqp_t4gap.rs "mali treekey"
want tests/mali_deqp_algrewrite.rs "mali treekey"
want tests/mali_deqp_ar4dyn.rs "mali treekey"
want tests/mali_deqp_constfdot.rs "mali treekey"
want tests/mali_deqp_fcf2c.rs "mali treekey"
want tests/mali_deqp_fcr4.rs "mali treekey"
want tests/mali_deqp_fr6u.rs "mali treekey"
want tests/mali_deqp_fsunires.rs "mali treekey"
want tests/mali_deqp_intvalvs.rs "mali treekey"
want tests/mali_deqp_irx.rs "mali treekey"
want tests/mali_deqp_tc5.rs "mali treekey"
want tests/mali_deqp_uniarr_dyn.rs "mali treekey"
want tests/mali_deqp_vlx.rs "mali treekey"
want tests/mali_glmark2_corpus.rs "mali treekey"
want src/mali/genxml/v10.rs "mali treekey"
want src/shaderc/online/mali/mod.rs "mali treekey"
want tools/mali/gen_pack_rs.py mali
want src/shaderc/online/mali/isa/v10.rs "mali treekey"
want tools/mali/isa-ref/board-2026-10-18.txt mali
# the rest
want driver/tools/pvrlab/gl_test.c gltest
want tools/precompile/prove.sh precompile
want tools/shaders/precompiled.list precompile
want tests/fixtures/precompile_counts.txt "precompile tests"
want tools/yakogl-tools/src/main.rs "toolscrate treekey"
want tools/mali/panthor/src/dev.rs mali
want tools/osal/linux_heap_check.c osal
want driver/samples/zephyr/gl_test/src/main_rpi4.c samples
want tools/probes/nanopc_t6/t6_hello/src/main.c samples
want tools/probes/nanopc_t6/common/t6_picture.c samples
# the STM32MP257F-DK's Zephyr board, SoC, board layer and probes reach its
# image rows; its GPU row's host checks are the Vivante scope's
want driver/boards/st/stm32mp257f_dk/board.yml drivers
want driver/soc/st/stm32mp2x_a35/soc.yml drivers
want driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c drivers
# the Raspberry Pi Zero 2 W's board, SoC and controllers carried from upstream
# Zephyr (driver/UPSTREAM.zephyr-rpi_zero_2w) and their patches
want driver/boards/raspberrypi/rpi_zero_2w/board.yml drivers
want driver/soc/brcm/bcm2710/soc_irq.c drivers
want driver/patches/zephyr-rpi_zero_2w/0001-bcm2710-cpus-no-cpu-release-addr.patch drivers
want driver/UPSTREAM.zephyr-rpi_zero_2w drivers
want tools/probes/stm32mp257f_dk/mp2_hello/src/main.c samples
want tools/vivante/gate_st.sh vivante
want tools/vivante/gate_st_selftest.sh vivante
want tools/host-replay/common.sh samples
want driver/rust/src/lib.rs "drivers treekey"
want driver/CMakeLists.txt drivers
want tools/cts/deqp-uart-tally.py tools
want tools/check_selftests.py tools
want tools/check_selftests_selftest.sh tools
want tools/board.sh tools
want tools/board-stm32mp2.sh tools
want tools/board_stm32mp2_selftest.sh tools
want tools/board-stm32mp2-standalone.sh tools
want tools/board-stm32mp2-uboot.sh tools
want tools/board_stm32mp2_uboot_selftest.sh tools
want tools/board_stm32mp2_standalone_selftest.sh tools
want tools/uboot_env.py tools
want tools/mp2_uboot_console.py tools
want tools/uboot_env_mp2_selftest.py tools
want driver/tools/uboot-mp2/selftest.sh tools
want driver/tools/uboot-mp2/oneshot_selftest.sh tools
want driver/tools/uboot-mp2/qemu/run.sh tools
want tools/env/build-gate-image.sh tools
want tools/hostharness/glmark2/run.sh tools
want tools/pvr-hwperf/decode.py tools
want tools/pvr-hwperf/decode_selftest.sh tools
want tools/pvr-hwperf/some_tool.sh tools
want tools/testdata/pi4-tryboot-F1rerun2-a27d69c0.console.txt tools
# a document reaches the tools rows, which read the documents (issue #25243):
# no list says which row reads which, so none is left out
want docs/standalone-boot.md "docs tools"
want website/index.html "docs tools"
want README.md "docs tools"
want ROADMAP.md "docs tools"
want website/data.js "docs tools"
want docs/release/checklist.md "docs tools"
want docs/notes/x.md "docs tools"
want docs/es2-cts-failures.md "docs tools"
want docs/notes/imx8mp-glmark2-pictures-by-eye.md "docs tools"
want docs/es3/pi4-gles3-fails.tsv "docs tools"
want tools/cts/RESULTS.md "docs tools"
want tools/cts/STATUS.md "docs tools"
want tools/cts/testdata/readme-glmark2/x.md "docs tools"
want tools/mali/README.md "docs tools"
# the plan for a given change (YAKOGL_CHECK_PATHS stands in for the diff)
# A stand-in west workspace, so the image rows are planned rather than gaps
# (plan mode runs nothing, so the directory only has to exist).
# The same for the glmark2 tree (the corpus row needs GLMARK2_SRC/src).
# MESA_V3D_TREE is emptied (PLAN_V3D_TREE overrides it): set, it replaces the v3d Mesa reference build row
# with nothing, so the plan's rows would depend on the host.
mkdir -p build/check/plan-ws/zephyr build/check/plan-gm2/src
plan() {
  ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE=${PLAN_V3D_TREE:-} \
    YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="$1" tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  printf '%s\n' "$out" | grep -qE "$pattern" || { echo "FAIL $label: no line matches '$pattern'"; fails=$((fails + 1)); }
}
# same <label> <want lines> <got lines>: the two sets of lines are equal; a
# failure names each line one side lacks. The checks below compare rows by
# name, not by a count: a row added anywhere edits no number here.
same() {
  local label=$1 d
  checks=$((checks + 1))
  d=$(diff <(printf '%s\n' "$2" | grep . | sort) <(printf '%s\n' "$3" | grep . | sort) | grep '^[<>]')
  [ -z "$d" ] || {
    echo "FAIL $label:"
    printf '%s\n' "$d" | sed 's/^< /  missing: /; s/^> /  extra:   /'
    fails=$((fails + 1))
  }
}
# rows <kinds> <plan output>: the names of the rows printed as one of <kinds>
rows() { printf '%s\n' "$2" | grep -E "^($1) " | cut -c7-; }
out=$(plan docs/standalone-boot.md)
docs_plan=$out
expect "docs: the summary" '^check.sh: [0-9]+ ok, 0 failed, [0-9]+ gap\(s\).*skipped \(--changed HEAD, scopes: docs tools ' "$out"
# A docs change reaches the rows every change reaches (scope all, the licence
# audit and the redaction scan) and every tools row: its plan is the plan of
# a tools file, and it holds the rows that read documents.
tools_plan=$(plan tools/cts/deqp-uart-tally.py)
same "docs: the rows of a tools change" "$(rows 'plan|gap' "$tools_plan")" "$(rows 'plan|gap' "$out")"
for row in "cargo fmt --check" \
  "tools   licence audit (SPDX header or allowlist row for every tracked file)" \
  "tools   cts-selftest.sh (the CTS tools' checks, images-selftest included)" \
  "tools   one-commit-rehearsal-selftest.sh (one-commit docs edit on synthetic records)" \
  "tools   es2-cts-failures.md's Mali block equals the tally of its slices"; do
  printf '%s\n' "$(rows 'plan|gap' "$out")" | grep -qxF -- "$row" || { echo "FAIL docs: row not planned: $row"; fails=$((fails + 1)); }
  checks=$((checks + 1))
done
expect "docs: no Mali row" '^skip  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
# c35b3702 (2026-11-30) changed docs/es3-cts-failures.md and
# docs/es3/am62p-gles3-notpass.tsv alone; its gate passed with the docs scope
# and main stayed red for 15.5 h on the self-test that pinned the document. Its
# paths must plan the row that checks the live document (and the checker's
# fixture self-test), so that pull request's own gate would have failed.
want docs/es3-cts-failures.md "docs tools"
want docs/es3/am62p-gles3-notpass.tsv "docs tools"
out=$(plan "docs/es3-cts-failures.md docs/es3/am62p-gles3-notpass.tsv")
expect "c35b3702: its diff plans the live es3-cts-failures.md check" \
  "^plan  tools   es3-cts-failures.md's family tables agree with the not-pass triage\$" "$out"
expect "c35b3702: its diff plans the checker's self-test" \
  "^plan  tools   check-gles3-failures-doc-selftest.sh " "$out"
# the checker changed alone reaches its live row too
out=$(plan tools/cts/check-gles3-failures-doc.py)
expect "check-gles3-failures-doc.py: plans the live check" \
  "^plan  tools   es3-cts-failures.md's family tables agree with the not-pass triage\$" "$out"
# the document a tools row reads, changed alone, plans what any document plans
out=$(plan tools/cts/RESULTS.md)
same "RESULTS.md: the rows of a docs change" "$(rows 'plan|gap' "$docs_plan")" "$(rows 'plan|gap' "$out")"
out=$(plan tools/cts/log/2026-11-15-t6-gles2-S1-37305608/results.tsv)
expect "a slice file: the block check" "^plan  tools   es2-cts-failures.md's Mali block equals the tally of its slices\$" "$out"
out=$(plan src/v3d/job.rs)
expect "v3d: its clippy row" '^plan  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table$' "$out"
expect "v3d: its image" '^plan  zephyr  rpi4 ' "$out"
expect "v3d: the Mesa reference" '^plan  run     v3d job_check' "$out"
expect "v3d: no PowerVR row" '^skip  clippy  host-test,gpu-powervr$' "$out"
expect "v3d: no AM62P image" '^skip  zephyr  am62p gl_test image, -Werror' "$out"
expect "v3d: no precompiled tables" '^skip  gen     precompiled table gpu-powervr:' "$out"
expect "v3d: no Mali row" '^skip  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
# --no-clippy (a pull request's run): the same change plans no clippy row; each
# is counted as left to the nightly, never as a gap or a skip. Without the
# flag the clippy rows stay (the checks above).
out=$(ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=src/v3d/job.rs tools/check.sh --no-clippy --changed HEAD 2>&1 |
  sed 's/\x1b\[[0-9;]*m//g')
checks=$((checks + 1))
! printf '%s\n' "$out" | grep -qE '^(plan|gap) +clippy' || { echo "FAIL --no-clippy: a clippy row is planned"; fails=$((fails + 1)); }
expect "--no-clippy: the v3d clippy row is left out" '^left  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table ' "$out"
expect "--no-clippy: its test row stays" '^plan  test +host-test,gpu-v3d' "$out"
expect "--no-clippy: counted apart" ', [1-9][0-9]* clippy rows left to the nightly,' "$out"
# A MESA_V3D_TREE that is not a Mesa tree (no build-v3d) is a missing input:
# one gap naming it, not three failing rows.
mkdir -p build/check/plan-notmesa
out=$(PLAN_V3D_TREE=$PWD/build/check/plan-notmesa plan src/v3d/job.rs)
expect "v3d: a MESA_V3D_TREE without build-v3d is a gap" "^gap   v3d tex_check, cl_golden, job_check: MESA_V3D_TREE='.*plan-notmesa' has no build-v3d" "$out"
out=$(plan src/mali/genxml/pack.rs)
expect "mali: its clippy row" '^plan  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
expect "mali: its tests" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(--lib mali' "$out"
mali_lib='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(--lib, every test but the mali:: ones, failures as tools/mali/known-failures.txt\)$'
expect "mali: the rest of the library" "$mali_lib" "$out"
mali_all='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(every tests/ target, failures as tools/mali/known-failures.txt\)$'
mali_all_es2='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,report-es2 \(every tests/ target, failures as tools/mali/known-failures.txt\)$'
expect "mali: every tests/ target" "$mali_all" "$out"
expect "mali: every tests/ target, report-es2" "$mali_all_es2" "$out"
expect "mali: the generated packers" '^plan  gen     src/mali/genxml == tools/mali/gen_pack_rs.py' "$out"
expect "mali: the generated ISA table" '^plan  gen     src/shaderc/online/mali/isa/v10.rs == tools/mali/gen_isa_rs.py' "$out"
expect "mali: no V3D row" '^skip  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table$' "$out"
# a dEQP byte-compare test: its row (and the rest of the mali scope), nothing else
out=$(plan tests/mali_deqp_intval.rs)
expect "mali: the deqp byte-compare row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_deqp_' "$out"
expect "mali: a deqp test runs in every tests/ target too" "$mali_all" "$out"
expect "mali: and in its report-es2 twin" "$mali_all_es2" "$out"
expect "mali: a deqp test change, the mali rows and the tree key row only" '^check.sh: .*\(--changed HEAD, scopes: mali treekey \)' "$out"
out=$(plan tests/mali_deqp_vsconst.rs)
expect "mali: the plan-402 deqp test reaches the same row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_deqp_' "$out"
out=$(plan tools/mali/testdata/deqp_mixprec3_hp_vec3_fn.expect.json)
expect "mali: a plan-402 reference reaches the same row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_deqp_' "$out"
# check rows: a residue deqp test and the glmark2 corpus reach their rows
out=$(plan tests/mali_deqp_cfdead.rs)
expect "mali: a residue deqp test reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_deqp_\{arithres,' "$out"
out=$(plan tests/mali_deqp_intvalvs.rs)
expect "mali: a later deqp test reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_deqp_\{algrewrite,ar4dyn,constfdot,fcf2c,fcr4,fr6u,fsunires,intvalvs,irx,tc5,uniarr_dyn,vlx\}\.rs\)' "$out"
out=$(plan tests/mali_glmark2_corpus.rs)
expect "mali: the glmark2 compile corpus row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(tests/mali_glmark2_corpus\.rs\)' "$out"
# A harness script runs in the row that calls it: tools/hostharness/glmark2/run.sh
# is run by the glmark2 corpus row (a change there once passed a gate that
# skipped the only row able to fail on it).
out=$(plan tools/hostharness/glmark2/run.sh)
expect "hostharness: the glmark2 corpus row" '^plan  test    glmark2 corpus generated from GLMARK2_SRC' "$out"
expect "hostharness: not every row" '^check.sh: .*\(--changed HEAD, scopes: tools \)' "$out"
out=$(plan tools/mali/pan_shc.c)
expect "mali: the pan_shc row, a gap without MESA_PAN_TREE" '^gap   mali pan_shc on the tri pair, the blend references and blend_nir_rules.rs: no MESA_PAN_TREE' "$out"
expect "mali: the snir tables row, a gap without MESA_PAN_TREE" '^gap   mali snir tables == gen_nir_tables.py: no MESA_PAN_TREE' "$out"
expect "mali: the pan_ref_diff self-test needs no Mesa tree" '^plan  run     mali pan_ref_diff and ref_cases self-test' "$out"
expect "mali: the route_cells self-test" '^plan  run     mali route_cells self-test$' "$out"
expect "mali: route.sh measure runs" '^plan  run     mali route.sh measure on tools/mali/testdata' "$out"
expect "mali: not every row" '^check.sh: .*\(--changed HEAD, scopes: mali \)' "$out"
out=$(plan driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c)
expect "nanopc_t6 glue: its image" '^plan  zephyr  nanopc_t6 t6_hello image' "$out"
expect "nanopc_t6 glue: the GPU sample's image" '^plan  zephyr  nanopc_t6 t6_gpu image' "$out"
expect "nanopc_t6 glue: the MMU probe's image" '^plan  zephyr  nanopc_t6 t6_mmu image' "$out"
expect "nanopc_t6 glue: the display adopt probe's image" '^plan  zephyr  nanopc_t6 t6_display image \(D2' "$out"
expect "nanopc_t6 glue: the cold display probe's image" '^plan  zephyr  nanopc_t6 t6_cold image \(D8' "$out"
# Z3's probe (on a run, a gap naming the firmware without it, as the row below)
expect "nanopc_t6 glue: the firmware probe's image" '^plan  zephyr  nanopc_t6 t6_fw image' "$out"
expect "nanopc_t6 glue: the submit probe's image" '^plan  zephyr  nanopc_t6 t6_submit image \(Z4\)' "$out"
expect "nanopc_t6 glue: the drivers crate tests" '^plan  test    yakogl-drivers' "$out"
# the Mali firmware row (a plan row here; on a run, `needs` makes it a gap
# naming the file where MALI_CSFFW or deps-env.sh's place has none)
expect "nanopc_t6 glue: the firmware row" '^plan  test    yakogl-drivers gpu::mali on the board.s mali_csffw.bin' "$out"
# the STM32MP257F-DK: each of its paths plans the board's five image rows
for p in driver/boards/st/stm32mp257f_dk/board.yml driver/soc/st/stm32mp2x_a35/soc.yml \
  driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c tools/probes/stm32mp257f_dk/mp2_gpu/src/main.c; do
  out=$(plan "$p")
  for img in "mp2_hello image \(the return trial, the watchdog marker\)" "mp2_identify image" "mp2_gpu image" \
    "gc_fence image" "gc_clear image"; do
    expect "stm32mp257f_dk $p: the $img row" "^plan  zephyr  stm32mp257f_dk $img" "$out"
  done
done
# without a west workspace its image rows are the zephyr rows' one gap, never a pass
out=$(env -u ZEPHYR_WS YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=tools/probes/stm32mp257f_dk/mp2_hello/src/main.c \
  tools/check.sh --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g')
expect "stm32mp257f_dk without ZEPHYR_WS: the zephyr images gap" "^gap   zephyr images: no west workspace at ZEPHYR_WS=''" "$out"
checks=$((checks + 1))
! printf '%s\n' "$out" | grep -qE '^(plan|ok) +zephyr  stm32mp257f_dk' ||
  { echo "FAIL stm32mp257f_dk without ZEPHYR_WS: an image row is planned"; fails=$((fails + 1)); }
# its GPU row's host check: the gate_st.sh self-test (no Mesa tree), planned
# on a change of the script; the script's hwdb and golden checks need
# MESA_ETNA_TREE, which no runner's layout has, so they are no rows
out=$(plan tools/vivante/gate_st.sh)
checks=$((checks + 1))
! printf '%s\n' "$out" | grep -qE 'gate_st\.sh (hwdb|golden)' ||
  { echo "FAIL gate_st: a row runs a check that needs MESA_ETNA_TREE"; fails=$((fails + 1)); }
expect "gate_st: the self-test row" '^plan  tools   tools/vivante/gate_st_selftest.sh \(no Mesa tree\)$' "$out"
expect "gate_st: the Vivante scope only" '^check.sh: .*\(--changed HEAD, scopes: vivante \)' "$out"
out=$(plan tools/probes/rpi_5/rpi5_hello/src/main.c)
expect "rpi_5 probe: the probe images row" '^plan  zephyr  rpi_5 probe images' "$out"
expect "rpi_5 probe: the fdt_walk host row (or its dtc gap)" '^(plan  test    rpi_5 fdt_walk host test|gap   rpi_5 fdt_walk host test: dtc is not on PATH)' "$out"
out=$(plan tools/probes/verdin_imx95/imx95_scmi/src/main.c)
expect "verdin_imx95 probe: the probe images row" '^plan  zephyr  verdin_imx95 probe images' "$out"
# the glmark2 image for the Verdin iMX95 (panel on, built only): a change under
# its sample directory plans the row
out=$(plan driver/samples/zephyr/glmark2/CMakeLists.txt)
expect "verdin_imx95 glmark2 sample: the glmark2 iMX95 image row" '^plan  zephyr  verdin_imx95 glmark2 image' "$out"
out=$(plan driver/zephyr/lib/board/rpi5/rpi_wdog.c)
expect "board layer: the rpi_5 probe images row" '^plan  zephyr  rpi_5 probe images' "$out"
# the Raspberry Pi Zero 2 W's carried files: its image row and the row that
# compares them with upstream's hashes
for p in driver/boards/raspberrypi/rpi_zero_2w/rpi_zero_2w.dts driver/UPSTREAM.zephyr-rpi_zero_2w; do
  out=$(plan "$p")
  expect "rpi_zero_2w $p: the image row" '^plan  zephyr  rpi_zero_2w hello_world image' "$out"
  expect "rpi_zero_2w $p: the upstream hash row" \
    '^plan  sha256  driver/ Zephyr files for rpi_zero_2w' "$out"
done
# The licence audit reads every tracked file: any added or changed path reaches
# its row, whatever scope the path has (7bd8a8e94 added data under tools/v3d
# and no row that audits licences ran).
out=$(plan tools/v3d/shim71/clear.clif)
expect "licence audit: a v3d data file reaches it" '^plan  .*tools   licence audit' "$out"
out=$(plan docs/standalone-boot.md)
expect "licence audit: a docs file reaches it" '^plan  .*tools   licence audit' "$out"
out=$(plan src/pvr/draw.rs)
expect "licence audit: a pvr file reaches it" '^plan  .*tools   licence audit' "$out"
expect "pvr: no firmware row" '^skip  test    yakogl-drivers gpu::mali on the board.s mali_csffw.bin' "$out"
# The two host rows (2026-10-27) run every key file they compile or decode
# with: a change to one of them reaches the row (they were rows of nothing
# before, so a change that broke them stayed green).
out=$(plan driver/zephyr/lib/board/imx8mp/board_imx8mp.c)
expect "host rows: the board file reaches the latch model" '^plan  host    imx8mp latch model: waits per swap$' "$out"
out=$(plan "driver/zephyr/lib/board/include/yakogl_board.h driver/zephyr/lib/board/common/board_internal.h")
expect "host rows: the headers they compile reach the latch model" '^plan  host    imx8mp latch model: waits per swap$' "$out"
out=$(plan driver/rust/src/board/record.rs)
expect "host rows: the decoder reaches the PERF page row" '^plan  host    glmark2 PERF page' "$out"
out=$(plan driver/samples/zephyr/glmark2/src/gm_perf_page.h)
expect "host rows: the pack header reaches the PERF page row" '^plan  host    glmark2 PERF page' "$out"
expect "host rows: a sample header does not reach the latch model" '^skip  host    imx8mp latch model' "$out"
out=$(plan tools/yakogl-tools/src/recordcmd.rs)
expect "host rows: the decoder's crate reaches the PERF page row" '^plan  host    glmark2 PERF page' "$out"
out=$(plan driver/tools/pvrlab/gl_test.c)
expect "gl_test: the three images" '^plan  zephyr  imx8mp ' "$out"
expect "gl_test: its cc arms" '^plan  cc      gl_test.c ' "$out"
expect "gl_test: the shader header" '^plan  gen     gl_test_shaders' "$out"
expect "gl_test: no host suite" '^skip  test    host-test,gpu-powervr$' "$out"
out=$(plan "src/gl/draw.rs docs/x.md")
expect "a shared layer: every row" '^check.sh: [0-9]+ ok, 0 failed, [0-9]+ gap\(s\).*, 0 skipped \(--changed HEAD, scopes: all\)' "$out"
expect "a shared layer: the path is named" '^      every row: src/gl/draw.rs$' "$out"
# The tier tables are made exactly when a selected row reads them (#127):
# with CONFIGS narrowed to a set without `precompiled-shaders`, the
# no-compiler rows (not CONFIGS rows) still run, so the table row is planned,
# once and before them.
line_of() { printf '%s\n' "$2" | grep -nxF -m1 "$1" | cut -d: -f1; }
order() {
  local label=$1 first=$2 second=$3 out=$4 a b
  checks=$((checks + 1))
  a=$(line_of "$first" "$out")
  b=$(line_of "$second" "$out")
  if [ -z "$a" ] || [ -z "$b" ] || [ "$a" -ge "$b" ]; then
    echo "FAIL $label: '$first' (line ${a:-absent}) is not before '$second' (line ${b:-absent})"
    fails=$((fails + 1))
  fi
}
count() {
  local label=$1 pattern=$2 want=$3 out=$4 got
  checks=$((checks + 1))
  got=$(printf '%s\n' "$out" | grep -cE "$pattern")
  [ "$got" -eq "$want" ] || { echo "FAIL $label: $got line(s) match '$pattern', expected $want"; fails=$((fails + 1)); }
}
gen='plan  gen     precompiled tables for the tier configurations'
nocomp='plan  clippy  host-test,gpu-powervr,precompiled-shaders,no-shader-table (no compiler; lib and its tests)'
out=$(plan tools/mali/panthor/src/dev.rs)
expect "mali: its clippy row" '^plan  clippy  yakogl-mali-panthor$' "$out"
expect "mali: its test row" '^plan  test    yakogl-mali-panthor$' "$out"
# the aarch64 clippy row is a plan row where the rustup target exists and
# a gap line where it does not; either way it is named (the board binary's
# link is a hand step, not a row)
count "mali: its aarch64 clippy row (a plan row or a gap)" '^(plan  |.*gap   )clippy +yakogl-mali-panthor \(aarch64-unknown-linux-gnu' 1 "$out"
expect "mali: no PowerVR row" '^skip  clippy  host-test,gpu-powervr$' "$out"
out=$(YAKOGL_CHECK_CONFIGS="host-test,gpu-powervr" plan src/pvr/draw.rs)
expect "narrowed CONFIGS: the no-compiler rows" "^${nocomp//[()]/.}\$" "$out"
order "narrowed CONFIGS: the tables before their first reader" "$gen" "$nocomp" "$out"
count "narrowed CONFIGS: the table row once" "^plan  gen     precompiled tables for the tier" 1 "$out"
# the control: the full plan keeps its rows, the table row once, before the
# first CONFIGS row that reads the tables
out=$(plan src/gl/draw.rs)
# Every row is in it, as a plan row or a gap (a row whose tool this host
# lacks is a gap here and a plan row on the gate host): none is skipped, and
# its rows are the rows the docs plan above prints, planned or skipped. So a
# row that a selection drops instead of skipping, or that is printed only
# when its scope is selected, is named here. The one exception is the row
# that makes the tier tables: it is planned only before a selected reader
# (uses_tier_tables; "docs: no table row" below).
same "full plan: no row skipped" "" "$(rows skip "$out")"
same "full plan: the rows of every plan" \
  "$(rows 'plan|gap|skip' "$docs_plan")
gen     precompiled tables for the tier configurations" "$(rows 'plan|gap' "$out")"
# A row that names a self-test is reached by a change of that self-test: the
# row's `scope` line holds a scope of the self-test's own path (or the path
# selects every row). scope_of_path sends a self-test it does not know to
# the tools rows on the strength of this, so it is checked for every row and
# not only for those: a self-test run from a row of another scope would
# otherwise change with that row skipped. A row whose `scope` line is not
# made of literal words cannot be checked and is named.
checks=$((checks + 1))
bad=$(python3 -I - <<'PY'
import re, subprocess
text = re.sub(r"\\\n", " ", open("tools/check.sh").read())
scope, rows = None, []
for line in text.split("\n"):
    s = line.strip()
    m = re.match(r"scope\s+(.*)$", s)
    if m:
        words = m.group(1).split()
        scope = words if all(re.fullmatch(r"[a-z0-9]+", w) for w in words) else None
    elif re.match(r"step\s", s):
        for p in re.findall(r"(?<![\w./-])((?:tools|driver)/[\w./-]*selftest\.(?:sh|py))", s):
            rows.append((p, scope))
paths = sorted({p for p, _ in rows})
out = subprocess.run(["tools/check.sh", "--scope-of"] + paths, capture_output=True, text=True, check=True).stdout
of = {l.split()[0]: l.split()[1:] for l in out.splitlines() if l.strip()}
if not rows:
    print("  no row of tools/check.sh names a self-test: the scan reads nothing")
for p, scope in rows:
    if scope is None:
        print("  %s: its row's scope line is not literal words" % p)
    elif of.get(p) != ["all"] and not set(scope) & set(of.get(p, [])):
        print("  %s: path scope '%s', its row's scope '%s'" % (p, " ".join(of.get(p, [])), " ".join(scope)))
PY
) || bad="  the scan failed"
[ -z "$bad" ] || { echo "FAIL a row that names a self-test is not reached by a change of it:"; printf '%s\n' "$bad"; fails=$((fails + 1)); }
# Every scope a row names is one a path selects: a row under a scope that no
# path maps to (scope_of_path) runs in the full plan only, never for a change
# to its own files. The scopes reached through config_scopes are its GPUs and
# precompile, named literally here as well.
checks=$((checks + 1))
bad=$(grep -nE '^[[:space:]]*scope( |$)' tools/check.sh | while IFS=: read -r n rest; do
  for w in $rest; do
    case "$w" in scope | *[\$\"\(\)]*) continue ;; esac
    case "$selectable" in *" $w "*) ;; *) echo "  tools/check.sh:$n: scope '$w'" ;; esac
  done
done)
[ -z "$bad" ] || { echo "FAIL row scopes no path selects:"; printf '%s\n' "$bad"; fails=$((fails + 1)); }
count "full plan: the table row once" "^plan  gen     precompiled tables for the tier" 1 "$out"
order "full plan: the tables before their first reader" "$gen" \
  'plan  clippy  host-test,gpu-powervr,shaderc-online,precompiled-shaders' "$out"
# no reader selected, no table row (a docs change)
out=$(plan docs/standalone-boot.md)
count "docs: no table row" "precompiled tables for the tier" 0 "$out"
# The gl_FragDepth host rows (#340): each GPU's fragdepth test reaches its own
# rows, and the cases file both of them.
out=$(plan tests/es3_fragdepth_v3d_sim.rs)
expect "fragdepth: the V3D sim test reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_fragdepth_v3d_sim.rs\)$' "$out"
expect "fragdepth: it does not reach the GC7000UL writer row" '^skip  test    host-test,gpu-vivante,shaderc-online \(tests/es3_fragdepth_gc.rs\)$' "$out"
out=$(plan tests/es3_fragdepth_gc.rs)
expect "fragdepth: the GC7000UL test reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online \(tests/es3_fragdepth_gc.rs\)$' "$out"
expect "fragdepth: a GC7000UL change skips the V3D writer row" '^skip  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_fragdepth_v3d.rs\)$' "$out"
out=$(plan tests/es3_fragdepth_cases.rs)
count "fragdepth: the cases file reaches its two rows" '^plan  test    .*es3_fragdepth_cases.rs\)$' 2 "$out"
# plan #360's float render-target rows: each GPU-named file reaches its own
# GPU's float rows, and its change skips the other GPUs' float rows.
out=$(plan tests/es3_half_float_rt_gc.rs)
expect "float rt: the GC7000UL test reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online \(tests/es3_half_float_rt_gc.rs\)$' "$out"
expect "float rt: it reaches the MRT pin too" '^plan  test    host-test,gpu-vivante,shaderc-online \(tests/es3_half_float_mrt_gc.rs\)$' "$out"
expect "float rt: a GC7000UL change skips the V3D float rows" '^skip  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_half_float_rt_v3d.rs\)$' "$out"
out=$(plan tests/es3_half_float_rt_pvr.rs)
expect "float rt: the PowerVR test reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_half_float_rt_pvr.rs\)$' "$out"
out=$(plan tests/es3_v3d_clear_float_words.rs)
expect "float clear: the V3D test reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_v3d_clear_float_words.rs\)$' "$out"
out=$(plan tests/es3_color_buffer_float_v3d.rs)
expect "cbf v3d: the test reaches its two rows" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,color-buffer-float \(tests/es3_color_buffer_float_v3d.rs\)$' "$out"
# the shared float contract: every GPU build's row, feature off and on
out=$(plan tests/es3_color_buffer_float.rs)
expect "cbf: the PowerVR row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_color_buffer_float.rs\)$' "$out"
expect "cbf: the GC7000UL row" '^plan  test    host-test,gpu-vivante,shaderc-online \(tests/es3_color_buffer_float.rs\)$' "$out"
expect "cbf: the feature-on row of the PowerVR build" '^plan  test    host-test,gpu-powervr,shaderc-online,color-buffer-float \(tests/es3_color_buffer_float.rs\)$' "$out"
out=$(plan tests/es3_cbf_report_es2.rs)
expect "cbf es2: the GC7000UL build without the compiler" '^plan  test    host-test,gpu-vivante,report-es2 \(tests/es3_cbf_report_es2.rs\)$' "$out"
expect "cbf es2: the V3D report row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 \(tests/es3_cbf_report_es2.rs\)$' "$out"
# A change confined to tests/ (scope tests): the test rows of the targets it
# reaches, and what every change reaches; no image, driver, sample, aarch64,
# table or tool row (tools/check_tests_reach.py names the targets).
want tests/es3_tf_api.rs "tests treekey"
want tests/common/mod.rs "tests treekey"
want tests/usc_exec/mod.rs "tests treekey"
want tests/fixtures/v3d_texref.txt tests
want tests/redaction_scan.rs "tests treekey"
want tools/release/redaction-scan.allow tests
tests_plan=$(plan tests/es3_tf_api.rs)
expect "tests: the summary" 'scopes: tests' "$tests_plan"
expect "tests: the targets" '^check.sh: tests scope: targets .*es3_tf_api.*redaction_scan' "$tests_plan"
expect "tests: a PowerVR suite row" '^plan  test    host-test,gpu-powervr$' "$tests_plan"
expect "tests: a GC7000 suite row" '^plan  test    host-test,gpu-vivante$' "$tests_plan"
expect "tests: the library's test_rules" '^plan  test    .*test_rules::' "$tests_plan"
expect "tests: the target's own row (V3D)" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_tf_api.rs\)$' "$tests_plan"
expect "tests: no other target's row" '^skip  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_srgb.rs\)$' "$tests_plan"
v3d_all='^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(every tests/ target\)$'
expect "tests: the whole-directory V3D row" "$v3d_all" "$tests_plan"
expect "tests: the whole-directory Mali row" "$mali_all" "$tests_plan"
expect "tests: the whole-directory Mali row, report-es2" "$mali_all_es2" "$tests_plan"
v3d_plan=$(plan src/v3d/job.rs)
expect "v3d: the whole-directory tests row" "$v3d_all" "$v3d_plan"
count "v3d: the whole-directory tests row, once" "$v3d_all" 1 "$v3d_plan"
expect "tests: no image" '^skip  zephyr  am62p gl_test image, -Werror' "$tests_plan"
expect "tests: no table proof" '^skip  gen     precompiled table gpu-powervr:' "$tests_plan"
expect "tests: fmt and the licence audit run" '^plan  cargo fmt --check$' "$tests_plan"
expect "tests: the licence audit" '^plan  tools   licence audit' "$tests_plan"
# The rows a change confined to tests/ never plans: an image, a driver, cc, run
# or check row, a check.sh or board tool. `+` after a kind, not a count of
# spaces: a label pads its kind to eight columns (`tools   check.sh ...`), and
# a pattern with one space too few matches no row at all.
not_for_tests='^plan +((zephyr|cc|run|check) |tools +(tools/)?(check|board)|clippy +yakogl-)'
if printf '%s\n' "$tests_plan" | grep -qE "$not_for_tests"; then
  echo "FAIL tests: an image, driver, cc, run, check or tool row is planned"; fails=$((fails + 1))
fi
checks=$((checks + 1))
# the tree-wide redaction scan runs whatever test file changed
expect "tests: redaction_scan is a target of every narrowed run" 'targets .*redaction_scan' "$(plan tests/es3_srgb.rs)"
# a shared module reaches the targets that use it, and a mix with src/ is every row
expect "tests: a shared module reaches its users" 'targets .*es3_gc_const_array' "$(plan tests/common/mod.rs)"
mix_plan=$(plan "tests/es3_tf_api.rs src/gl/draw.rs")
expect "tests: a tests/ and src/ mix is every row" 'scopes: all' "$mix_plan"
# The control of the check above: in a plan of every row the pattern names a
# row of each kind, so a tests-only plan that held one would be refused.
refused=$(printf '%s\n' "$mix_plan" | grep -E "$not_for_tests")
for kind in 'zephyr  ' 'cc      ' 'run     ' 'check   ' 'tools   check\.sh ' 'tools   board\.sh ' \
  'tools   tools/check_' 'tools   tools/board_' 'clippy  yakogl-'; do
  expect "tests: the pattern refuses a '$kind' row" "^plan  $kind" "$refused"
done
# a fixture a tool outside tests/ reads is every row
expect "tests: a fixture a tool reads is every row" 'scopes: all' "$(plan tests/fixtures/v3d_texref.txt)"
# the glmark2 corpus test runs from a wrapper row, the knob tests from theirs
expect "tests: glmark2_corpus selects its corpus row" '^plan  test    glmark2 corpus' "$(plan tests/glmark2_corpus.rs)"
expect "tests: gc_kick_diff selects its knob row" '^plan  test    .*tests/gc_kick_diff.rs' "$(plan tests/gc_kick_diff.rs)"
# The tree key row (scope treekey): every .rs file the scan reads reaches it,
# a test file with a GPU's scope too, and so does the scan itself; a document
# and a tools/cts script do not (TREE_KEY_SCAN_DIRS in tools/check.sh).
want tools/check_tree_key_scan.py "tools treekey"
want driver/samples/zephyr/gl_test/check/src/main.rs "samples treekey"
want tools/precompile/src/main.rs "precompile treekey"
want driver/samples/zephyr/gl_test/src/main_am62p.c samples
want src/pvr/ffi_layout_check.c pvr
treekey='^plan  tools   tree key: every path a test names is under TEST_TREE_PATHS$'
for p in tests/treekey_probe.rs tests/mali_treekey_probe.rs src/pvr/draw.rs driver/rust/src/treekey_probe.rs \
  tools/check_tree_key_scan.py; do
  expect "tree key: $p reaches its row" "$treekey" "$(plan "$p")"
done
for p in docs/notes/x.md tools/cts/deqp-uart-tally.py; do
  expect "tree key: $p does not reach its row" '^skip  tools   tree key: ' "$(plan "$p")"
done
# --local: a shared-layer change runs the local set only
local_plan() {
  ZEPHYR_WS=$PWD/build/check/plan-ws YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="$1" tools/check.sh --local HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
out=$(local_plan src/gl/draw.rs)
expect "local: fmt" '^plan  cargo fmt --check$' "$out"
expect "local: the PowerVR compiler suite" '^plan  test    host-test,gpu-powervr,shaderc-online$' "$out"
expect "local: the GC7000 compiler suite" '^plan  test    host-test,gpu-vivante,shaderc-online$' "$out"
expect "local: the V3D suite" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(--lib' "$out"
expect "local: the gl_test arms" '^plan  cc      gl_test.c ' "$out"
expect "local: the tree key row" "$treekey" "$out"
expect "local: no report-es2 pair" '^skip  test    host-test,gpu-powervr,shaderc-online,report-es2$' "$out"
expect "local: no image" '^skip  zephyr  am62p gl_test image, -Werror' "$out"
expect "local: no table proof" '^skip  gen     precompiled table gpu-powervr:' "$out"
# One gap: its shaderc-online rows compile tests/es3_shaderc_corpus.rs, and the
# plans here run without the dEQP corpus (DEQP_GLES3_TEST_DIR unset above).
expect "local: the summary says so" '^check.sh: [0-9]+ ok, 0 failed, 1 gap\(s\).*skipped \(--local HEAD, scopes: all\)' "$out"
# The local set is small beside the whole plan (40 of 807 rows on 2026-12-03).
# The bound says --local trimmed the plan: at most a tenth of the rows, never
# a count of rows, which every new local row would move (the old bound, 9 to
# 39 rows, made main red when the Mali rows brought the set to 40).
local_ok=$(printf '%s\n' "$out" | sed -nE 's/^check\.sh: ([0-9]+) ok, .*$/\1/p' | tail -n 1)
local_skip=$(printf '%s\n' "$out" | sed -nE 's/^check\.sh: [0-9]+ ok, .* ([0-9]+) skipped \(--local HEAD.*$/\1/p' | tail -n 1)
checks=$((checks + 1))
if [ -n "$local_ok" ] && [ -n "$local_skip" ] && [ "$local_ok" -ge 9 ] && [ $((local_ok * 10)) -le $((local_ok + local_skip)) ]; then :; else
  echo "FAIL local: the set is at least 9 rows and at most a tenth of the plan: ${local_ok:-?} ok, ${local_skip:-?} skipped"; fails=$((fails + 1))
fi
expect "local: the corpus gap" '^gap   es3_shaderc_corpus: no dEQP GLES3 corpus at' "$out"
out=$(local_plan src/v3d/job.rs)
expect "local on a V3D change: the whole V3D scope" '^plan  zephyr  rpi4 ' "$out"
# multisample test files (plan #339): src/ multisample sources select every row;
# each test file reaches its own row
want src/gl/msaa.rs all
want src/msaa_store.rs all
want src/msaa_hw/gc.rs all
out=$(plan tests/es3_msaa_v3d.rs)
expect "msaa: es3_msaa_v3d reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_v3d.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d.rs)
expect "msaa: es3_msaa_v3d reaches its msaa-fbo row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_v3d.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr.rs)
expect "msaa: es3_msaa_pvr reaches its msaa-fbo row" '^plan  test    host-test,gpu-powervr,shaderc-online,test-knobs,msaa-fbo \(tests/es3_msaa_pvr.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc.rs)
expect "msaa: es3_msaa_gc reaches its msaa-fbo row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_gc.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_pad.rs)
expect "msaa: es3_msaa_gc_pad reaches its msaa-fbo row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_gc_pad.rs\)$' "$out"
out=$(plan src/vivante/msaa_fbo.rs)
expect "msaa: the GC 4x FBO code reaches es3_msaa_gc_pad" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_gc_pad.rs\)$' "$out"
out=$(plan src/msaa_hw/gc.rs)
expect "msaa: the GC 4x words reach es3_msaa_gc_pad" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_gc_pad.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali.rs)
expect "msaa: es3_msaa_mali reaches its msaa-fbo row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_mali.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_blit_errors.rs)
expect "msaa: es3_msaa_gl_blit_errors reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_counts.rs)
expect "msaa: es3_msaa_gl_counts reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_counts2.rs)
expect "msaa: es3_msaa_gl_counts2 reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_counts8.rs)
expect "msaa: es3_msaa_gl_counts8 reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_ds_formats.rs)
expect "msaa: es3_msaa_gl_ds_formats reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_ds_only.rs)
expect "msaa: es3_msaa_gl_ds_only reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_invalidate.rs)
expect "msaa: es3_msaa_gl_invalidate reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_layer.rs)
expect "msaa: es3_msaa_gl_layer reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_mixed_size.rs)
expect "msaa: es3_msaa_gl_mixed_size reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_off.rs)
expect "msaa: es3_msaa_gl_off reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_order.rs)
expect "msaa: es3_msaa_gl_order reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_rbsamples.rs)
expect "msaa: es3_msaa_gl_rbsamples reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_readbuf.rs)
expect "msaa: es3_msaa_gl_readbuf reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_restore.rs)
expect "msaa: es3_msaa_gl_restore reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_scissor.rs)
expect "msaa: es3_msaa_gl_scissor reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_shared.rs)
expect "msaa: es3_msaa_gl_shared reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_switch.rs)
expect "msaa: es3_msaa_gl_switch reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_\{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_off.rs)
expect "msaa: es3_msaa_gl_off reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_clear.rs)
expect "msaa: es3_msaa_v3d_clear reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_formats.rs)
expect "msaa: es3_msaa_v3d_formats reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_invalidate.rs)
expect "msaa: es3_msaa_v3d_invalidate reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_life.rs)
expect "msaa: es3_msaa_v3d_life reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_mrt.rs)
expect "msaa: es3_msaa_v3d_mrt reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_order.rs)
expect "msaa: es3_msaa_v3d_order reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_region.rs)
expect "msaa: es3_msaa_v3d_region reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_sizes.rs)
expect "msaa: es3_msaa_v3d_sizes reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_switch.rs)
expect "msaa: es3_msaa_v3d_switch reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_v3d_window.rs)
expect "msaa: es3_msaa_v3d_window reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_v3d_sizes.rs)
expect "msaa: es3_msaa_ds_v3d_sizes reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_pvr_sizes.rs)
expect "msaa: es3_msaa_ds_pvr_sizes reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_resolve.rs)
expect "msaa: es3_msaa_ds_resolve reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_clear.rs)
expect "msaa: es3_msaa_pvr_clear reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_formats.rs)
expect "msaa: es3_msaa_pvr_formats reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_invalidate.rs)
expect "msaa: es3_msaa_pvr_invalidate reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_life.rs)
expect "msaa: es3_msaa_pvr_life reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_mrt.rs)
expect "msaa: es3_msaa_pvr_mrt reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_order.rs)
expect "msaa: es3_msaa_pvr_order reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_region.rs)
expect "msaa: es3_msaa_pvr_region reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_scissor.rs)
expect "msaa: es3_msaa_pvr_scissor reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_sizes.rs)
expect "msaa: es3_msaa_pvr_sizes reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_switch.rs)
expect "msaa: es3_msaa_pvr_switch reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_pvr_window.rs)
expect "msaa: es3_msaa_pvr_window reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_resolve.rs)
expect "msaa: es3_msaa_ds_resolve reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_msaa_ds_resolve.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_gc_sizes.rs)
expect "msaa: es3_msaa_ds_gc_sizes reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_clear.rs)
expect "msaa: es3_msaa_gc_clear reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_formats.rs)
expect "msaa: es3_msaa_gc_formats reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_invalidate.rs)
expect "msaa: es3_msaa_gc_invalidate reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_life.rs)
expect "msaa: es3_msaa_gc_life reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_mrt.rs)
expect "msaa: es3_msaa_gc_mrt reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_order.rs)
expect "msaa: es3_msaa_gc_order reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_pad.rs)
expect "msaa: es3_msaa_gc_pad reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_region.rs)
expect "msaa: es3_msaa_gc_region reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_switch.rs)
expect "msaa: es3_msaa_gc_switch reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gc_window.rs)
expect "msaa: es3_msaa_gc_window reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online,msaa-fbo \(tests/es3_msaa_\{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_ds_gc.rs)
expect "msaa: es3_msaa_ds_gc reaches its row" '^plan  test    host-test,gpu-vivante,shaderc-online \(tests/es3_msaa_ds_gc.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_formats.rs)
expect "msaa: es3_msaa_mali_formats reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_invalidate.rs)
expect "msaa: es3_msaa_mali_invalidate reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_invalidate_ds.rs)
expect "msaa: es3_msaa_mali_invalidate_ds reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_life.rs)
expect "msaa: es3_msaa_mali_life reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_region.rs)
expect "msaa: es3_msaa_mali_region reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_mali_switch.rs)
expect "msaa: es3_msaa_mali_switch reaches its row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo \(tests/es3_msaa_\{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch\}.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_blitmask.rs)
expect "msaa: es3_msaa_gl_blitmask reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_blitmask.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_clear.rs)
expect "msaa: es3_msaa_gl_clear reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_clear.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_complete.rs)
expect "msaa: es3_msaa_gl_complete reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_complete.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_copy.rs)
expect "msaa: es3_msaa_gl_copy reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_copy.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_coverage.rs)
expect "msaa: es3_msaa_gl_coverage reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_coverage.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_draws.rs)
expect "msaa: es3_msaa_gl_draws reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_draws.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_ds.rs)
expect "msaa: es3_msaa_gl_ds reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_ds.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_es31_absent.rs)
expect "msaa: es3_msaa_gl_es31_absent reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_es31_absent.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_formats.rs)
expect "msaa: es3_msaa_gl_formats reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_formats.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_iformat.rs)
expect "msaa: es3_msaa_gl_iformat reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_iformat.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_life.rs)
expect "msaa: es3_msaa_gl_life reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_life.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_mrt.rs)
expect "msaa: es3_msaa_gl_mrt reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_mrt.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_query.rs)
expect "msaa: es3_msaa_gl_query reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_query.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_rect.rs)
expect "msaa: es3_msaa_gl_rect reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_rect.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_srgb.rs)
expect "msaa: es3_msaa_gl_srgb reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_srgb.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_state.rs)
expect "msaa: es3_msaa_gl_state reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_state.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_texdst.rs)
expect "msaa: es3_msaa_gl_texdst reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_texdst.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_window.rs)
expect "msaa: es3_msaa_gl_window reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_gl_window.rs\)$' "$out"
out=$(plan tests/es3_msaa_read_errors.rs)
expect "msaa: es3_msaa_read_errors reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_msaa_read_errors.rs\)$' "$out"
out=$(plan tests/es3_msaa_gl_es2ctx.rs)
expect "msaa: es3_msaa_gl_es2ctx reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online,report-es2 \(tests/es3_msaa_gl_es2ctx.rs\)$' "$out"
out=$(plan tests/msaa_store_api.rs)
expect "msaa: msaa_store_api reaches its row" '^plan  test    host-test,gpu-powervr \(tests/msaa_store_api.rs\)$' "$out"
out=$(plan tests/msaa_hw_gc_api.rs)
expect "msaa: msaa_hw_gc_api reaches its row" '^plan  test    host-test,gpu-vivante \(tests/msaa_hw_gc_api.rs\)$' "$out"
out=$(plan tests/pvr_msaa_rb.rs)
expect "msaa: pvr_msaa_rb reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/pvr_msaa_rb.rs\)$' "$out"
out=$(plan tests/es3_pvr_3d_rt.rs)
expect "pvr: es3_pvr_3d_rt reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_pvr_3d_rt.rs\)$' "$out"
out=$(plan tests/pvr_array_rt.rs)
expect "pvr: pvr_array_rt reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/pvr_array_rt.rs\)$' "$out"
out=$(plan tests/pvr_rgba32f_rt.rs)
expect "pvr: pvr_rgba32f_rt reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/pvr_rgba32f_rt.rs\)$' "$out"
out=$(plan tests/pvr_npot_cube.rs)
expect "pvr: pvr_npot_cube reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/pvr_npot_cube.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_edges.rs)
expect "msaa: depth_resolve_pvr_edges reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/depth_resolve_pvr_edges.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_edges.rs)
expect "msaa: depth_resolve_pvr_edges reaches its report-es2 row" '^plan  test    host-test,gpu-powervr,shaderc-online,report-es2 \(tests/depth_resolve_pvr_edges.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_edges.rs)
expect "msaa: depth_resolve_pvr_edges reaches its msaa-fbo row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/depth_resolve_pvr_edges.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_rows.rs)
expect "msaa: depth_resolve_pvr_rows reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/depth_resolve_pvr_rows.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_rows.rs)
expect "msaa: depth_resolve_pvr_rows reaches its report-es2 row" '^plan  test    host-test,gpu-powervr,shaderc-online,report-es2 \(tests/depth_resolve_pvr_rows.rs\)$' "$out"
out=$(plan tests/depth_resolve_pvr_rows.rs)
expect "msaa: depth_resolve_pvr_rows reaches its msaa-fbo row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/depth_resolve_pvr_rows.rs\)$' "$out"
out=$(plan tests/pvr_msaa_ds_blit.rs)
expect "msaa: pvr_msaa_ds_blit reaches its msaa-fbo row" '^plan  test    host-test,gpu-powervr,shaderc-online,msaa-fbo \(tests/pvr_msaa_ds_blit.rs\)$' "$out"
out=$(plan tests/pvr_invalidate_unbind_blit_msaa.rs)
expect "msaa: pvr_invalidate_unbind_blit_msaa reaches its row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/pvr_invalidate_unbind_blit_msaa.rs\)$' "$out"
out=$(plan tests/es3_rgb10a2_msaa_v3d.rs)
expect "msaa: es3_rgb10a2_msaa_v3d reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_rgb10a2_msaa_v3d.rs\)$' "$out"
out=$(plan tests/es3_v3d_int_rg_msaa.rs)
expect "msaa: es3_v3d_int_rg_msaa reaches its row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_v3d_int_rg_msaa.rs\)$' "$out"
out=$(plan tests/es3_rgb10a2_packmsaa_fallback.rs)
expect "msaa: es3_rgb10a2_packmsaa_fallback reaches its gc7000ul row" '^plan  test    host-test,gpu-vivante,shaderc-online,test-knobs \(tests/es3_rgb10a2_packmsaa_fallback.rs\)$' "$out"
out=$(plan tests/es3_rgb10a2_packmsaa_fallback.rs)
expect "msaa: es3_rgb10a2_packmsaa_fallback reaches its report-es2 row" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 \(tests/es3_rgb10a2_packmsaa_fallback.rs\)$' "$out"
# A change of tools/check.sh runs the rows whose definition it changed
# (rows_changed_by_script). YAKOGL_CHECK_BASE_SCRIPT stands in for the merge
# base's script: this script with one edit, so each case below is the change
# from that edit back to this script.
base_sh=build/check/scope-base.sh
script_plan() {
  YAKOGL_CHECK_BASE_SCRIPT=$base_sh ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 \
    MESA_V3D_TREE= YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="${1:-tools/check.sh}" tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
# base_edit <python expression of s>: the base is this script, edited
base_edit() {
  python3 -c 'import re, sys; s = open("tools/check.sh").read(); t = eval(sys.argv[1]); assert t != s or sys.argv[1] == "s", "the edit changed nothing"; open(sys.argv[2], "w").write(t)' "$1" "$base_sh"
}
heavy='^plan  test    host-test,gpu-powervr$'
# the same script: no row changed; the gate's own self-tests still run
base_edit 's'
out=$(script_plan)
expect "script, same: no row changed" '^check.sh: tools/check.sh changed the definition of 0 row\(s\)' "$out"
expect "script, same: the --jobs self-test runs (it reads check.sh)" '^plan  tools   check.sh --jobs: ' "$out"
expect "script, same: the scope self-test runs" '^plan  tools   check.sh --changed: ' "$out"
expect "script, same: the test cache self-test runs" '^plan  tools   check.sh test cache: ' "$out"
expect "script, same: a test row does not run" "^skip  test    host-test,gpu-powervr$" "$out"
# a function rows call (knobs_file_tests): those rows, and no other
base_edit 's.replace("""  printf \x27%s\\n\x27 "$out" | tests_as_declared "tests/$1.rs"\n""", """  printf \x27%s\\n\x27 "$out" | tests_as_declared "tests/$1.rs" || return 1\n""")'
out=$(script_plan)
expect "script, wrapper: its rows run" '^plan  test    host-test,gpu-vivante,shaderc-online,test-knobs \(tests/gc_kick_diff.rs, every declared test\)$' "$out"
expect "script, wrapper: a row that does not call it does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a function a function of the rows calls (nextest_verdict, through cargo_test)
base_edit 's.replace("""    echo "no tests selected in $2"\n""", """    echo "no test selected in $2"\n""")'
out=$(script_plan)
expect "script, called by a wrapper: a row of cargo_test runs" "$heavy" "$out"
expect "script, called by a wrapper: a row outside cargo_test does not" '^skip  tools   check-gles3-failures-doc-selftest.sh ' "$out"
# a row's command
base_edit 's.replace("""step "build   yakogl-capi (no_std)" cargo build -p yakogl-capi""", """step "build   yakogl-capi (no_std)" cargo build -q -p yakogl-capi""")'
out=$(script_plan)
expect "script, command: the row runs" '^plan  build   yakogl-capi \(no_std\)$' "$out"
expect "script, command: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a row the base did not have
base_edit 're.sub(r"\nstep \"clippy  yakogl-tools\" [^\n]*\n", "\n", s, count=1)'
out=$(script_plan)
expect "script, new row: it runs" '^plan  clippy  yakogl-tools$' "$out"
expect "script, new row: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a variable only a function of the row reads
base_edit 's.replace("KNOB_VIVANTE_SYMBOLS=\"gc_debug_chain_open_kick ", "KNOB_VIVANTE_SYMBOLS=\"gc_debug_x gc_debug_chain_open_kick ", 1)'
out=$(script_plan)
expect "script, variable: the row whose function reads it runs" '^plan  no test knob in the artefact$' "$out"
expect "script, variable: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# the machinery: a function no row calls (run_row), a statement of the
# set-up, a statement below the rows line that changes the shell
for edit in 's.replace("  export ROW_SEQ=$n", "  export ROW_SEQ=$n ROW_X=1", 1)|fn:run_row' \
  's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "JOBS=${YAKOGL_CHECK_JOBS:-1}\nJOBS_X=1\n", 1)|setup' \
  's.replace("# ==== the rows ====\n", "# ==== the rows ====\numask 0022\n", 1)|shell'; do
  base_edit "${edit%|*}"
  out=$(script_plan)
  expect "script, machinery ${edit#*|}: every row" "^      every row: tools/check.sh \(outside the row definitions: ${edit#*|}\)$" "$out"
  expect "script, machinery ${edit#*|}: the test row runs" "$heavy" "$out"
done
# a comment of the set-up changes no row
base_edit 's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "# a comment\nJOBS=${YAKOGL_CHECK_JOBS:-1}\n", 1)'
out=$(script_plan)
expect "script, comment: no row changed" '^check.sh: tools/check.sh changed the definition of 0 row\(s\)' "$out"
# a merge base from before the rule: every row
printf '#!/bin/bash\necho an old gate\n' > "$base_sh"
out=$(script_plan)
expect "script, old base: every row" "^      every row: tools/check.sh \(the merge base's script cannot list its row definitions\)$" "$out"
expect "script, old base: the test row runs" "$heavy" "$out"
# with another path: its scope's rows and the changed rows
base_edit 's.replace("""step "build   yakogl-capi (no_std)" cargo build -p yakogl-capi""", """step "build   yakogl-capi (no_std)" cargo build -q -p yakogl-capi""")'
out=$(script_plan "tools/check.sh src/mali/x.rs")
expect "script and a path: the path's scopes" '^check.sh: --changed HEAD: 2 path\(s\), scopes: mali treekey $' "$out"
expect "script and a path: the changed row" '^plan  build   yakogl-capi \(no_std\)$' "$out"
expect "script and a path: a row of the scope" '^plan  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
expect "script and a path: a row of neither" "^skip  test    host-test,gpu-powervr$" "$out"
rm -f "$base_sh"
echo "check_scope_selftest: $checks checks run (planned $checks), $fails failed"
[ "$fails" -eq 0 ]
