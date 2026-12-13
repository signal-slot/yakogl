#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The test knobs (`test-knobs`, Cargo.toml): the C entry points and backend
# options the gl_test and deqp images set, and the switches behind them. No
# other row has the feature, so they test each knob's default, which is
# what a product runs; this runs the back end's tests (yakogl-vivante) and
# yakogl-gl's (the GL suite) of the GC7000 build with the knobs in, the
# knob-driven ones among them. Those are named here,
# and each must have run and passed: a knob test that stops being compiled
# would otherwise leave the row green with one test fewer. The label gives
# their count.
#
# The row's command is check.sh's cargo_test_judged: this script reads the
# tests' output on stdin and cargo_test's status in CARGO_TEST_STATUS.
# gate-row: row: test    host-test,gpu-vivante,shaderc-online,test-knobs (--lib, 25 knob tests by name)
# gate-row: run: cargo_test_judged tools/gate/rows/vivante-knob-tests.sh -- --no-fail-fast -p yakogl-vivante -p yakogl-gl --no-default-features
# gate-row:   --features host-test,gpu-vivante,shaderc-online,test-knobs --lib
# gate-row: scope: vivante
set -u
tests=(
  vivante::backend::backend_tests::the_flip_study_draws_a_top_down_target_bottom_up_only_when_asked
  vivante::backend::backend_tests::the_flip_study_ends_a_frame_with_flipped_resolve_copies_only_when_asked
  vivante::backend::backend_tests::msaa_bit_one_adds_etnaviv_s_small_msaa_settings_and_the_probe_reads_the_scratch
  vivante::backend::backend_tests::msaa_bit_two_writes_the_sample_mask_and_coverage_as_etnaviv_does
  vivante::backend::backend_tests::a_multisampled_draw_is_supertiled_and_resolved_like_etnaviv_only_when_on
  vivante::backend::backend_tests::a_4x_rgb565_target_resolves_as_r5g6b5
  vivante::backend::backend_tests::msaa_bit_three_scales_the_viewport_and_clip_to_the_scratch_samples
  vivante::backend::backend_tests::tiled_rt_tests::a_depth_tested_draw_renders_into_a_tiled_shadow_the_rs_copies_back
  vivante::backend::backend_tests::tiled_rt_tests::a_draw_into_a_tiled_shadow_takes_early_depth_and_nothing_else_does
  vivante::backend::backend_tests::tiled_rt_tests::draws_that_do_not_qualify_for_a_shadow_are_drawn_as_before
  vivante::backend::backend_tests::tiled_rt_tests::a_shadow_draw_that_clears_the_colour_tiles_nothing_in
  vivante::backend::backend_tests::tiled_rt_tests::a_draw_elsewhere_finds_the_shadow_written_back_and_a_return_needs_no_tile_in
  vivante::backend::backend_tests::tiled_rt_tests::released_storage_is_never_written_back_by_the_stream
  vivante::backend::backend_tests::tiled_rt_tests::the_copy_back_survives_a_stream_filled_with_shadow_draws
  vivante::ts_probe::tests::hook_tests::every_arm_reads_yes_on_mesas_ts_semantics
  vivante::ts_probe::tests::hook_tests::a_ts_the_rs_ignores_reads_ignored_and_runs_no_k3
  vivante::ts_probe::tests::hook_tests::a_hang_stops_the_arm
  vivante::ts_probe::tests::hook_tests::the_hook_refuses_what_it_cannot_run
  vivante::depth_dump::tests::hook_tests::the_hook_dumps_the_two_reachable_modes
  vivante::depth_dump::tests::hook_tests::the_hook_refuses_what_it_cannot_read
  backend::tests::the_narrow_la_answer_is_the_gc7000_s_knob_and_a_rig_puts_it_back
  backend::tests::the_window_msaa_answer_is_the_gc7000_s_switch
  gl::egl::tests::the_gc7000_offers_the_multisampled_config_while_msaa_is_on
  gl::texture::tests::the_gc7000_narrow_la_knob_selects_the_rgba8_store
  vivante::kick::diff::tests::kick_diff_arm_target_sees_a_late_write_through_the_cpu_cache
)
grep -q "^# gate-row: row: .*(--lib, ${#tests[@]} knob tests by name)\$" "$0" ||
  { echo "$0: the label of its row does not give the count of its ${#tests[@]} knob tests"; exit 1; }
out=$(cat)
if [ "${CARGO_TEST_STATUS:?the command of the row, cargo_test_judged, sets it}" -ne 0 ]; then
  grep -m20 -E '^test result|FAILED|panicked' <<<"$out"
  exit 1
fi
printf '%s\n' "$out" | grep -E '^test result'
for t in "${tests[@]}"; do
  grep -qxF "test $t ... ok" <<<"$out" || { echo "knob test did not run and pass: $t"; exit 1; }
done
exit 0
