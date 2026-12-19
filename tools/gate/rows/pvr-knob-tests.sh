#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The test knobs (`test-knobs`, Cargo.toml): the C entry points and backend
# options the gl_test and deqp images set, and the switches behind them. No
# other row has the feature, so they test each knob's default, which is
# what a product runs; this runs the back end's tests (yakogl-pvr) and
# yakogl-gl's (the GL suite) of the PowerVR build with the knobs in, the
# knob-driven ones among them. Those are named here,
# and each must have run and passed: a knob test that stops being compiled
# would otherwise leave the row green with one test fewer. The label gives
# their count.
#
# The row's command is check.sh's cargo_test_judged: this script reads the
# tests' output on stdin and cargo_test's status in CARGO_TEST_STATUS.
# gate-row: row: test    host-test,gpu-powervr,shaderc-online,test-knobs (--lib, 10 knob tests by name)
# gate-row: run: cargo_test_judged tools/gate/rows/pvr-knob-tests.sh -- --no-fail-fast -p yakogl-pvr -p yakogl-gl --no-default-features
# gate-row:   --features host-test,gpu-powervr,shaderc-online,test-knobs --lib
set -u
tests=(
  pvr::backend::rig_tests::a_dump_switched_on_before_the_backend_starts_keeps_its_budget
  pvr::backend::rig_tests::a_frame_past_the_primitive_budget_is_split_into_kicks
  pvr::backend::rig_tests::an_instanced_draw_past_the_budget_is_split_by_instances
  pvr::backend::rig_tests::the_knob_selects_each_clip_mode
  pvr::backend::rig_tests::the_pbe_twiddle_probe_sets_the_memlayout_and_log2_sizes_and_is_off_by_default
  pvr::backend::rig_tests::the_per_draw_debug_dump_has_a_budget_of_draws_from_when_it_is_switched_on
  pvr::backend::rig_tests::the_per_draw_debug_line_names_each_shaders_usc_size
  backend::tests::the_narrow_la_answer_is_the_powervr_s_knob_and_a_rig_puts_it_back
  gl::texture::tests::teximage_uploads::tex_image_alpha_and_luminance_rows
  gl::texture::tests::teximage_uploads::narrow_off_keeps_luminance_in_rgba8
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
