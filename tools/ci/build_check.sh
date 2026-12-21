#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Whether the library builds for each GPU: `cargo check -p yakogl --lib`
# in the feature set of each GPU's compiler configuration, one after the
# other. .github/workflows/main-build.yml runs it on every push to main and
# every pull request (the colour of main's tip, in minutes), and
# main-watch.yml before its rows. It needs cargo and a C compiler only: the
# build scripts compile the C the tree vendors and read no file of the
# gate's environment.
#
# Why: two pull requests can each build and the tree of both not. On
# 2026-12-21 one added `tan` to the list of src/shaderc/online/mali/snir/
# builtins.rs and another left out its `mod tan;`: the Mali crate did not
# compile on main for hours (fixed by e32942ec7d), and no run on main said
# so (issue #30776).
#
# Each GPU feature excludes the others, so the sets are checked one by one:
# `--workspace` unifies the features of every member and always fails, and
# `--tests` or `--all-targets` fail on test targets that need features of
# their own (their headers name them). The library is what every row
# builds first. One set per GPU, with its in-process compiler
# (shaderc-online), where most of the code is.
#
# Every set is checked; the exit status is 1 when one failed, and each
# failed set is named on a line that starts with "FAIL".
set -u
cd "$(dirname "$0")/../.." || exit 2

SETS=(
  host-test,gpu-mali,shaderc-online,no-shader-table
  host-test,gpu-vivante,shaderc-online
  host-test,gpu-v3d,shaderc-online
  host-test,gpu-powervr,shaderc-online
)

rc=0
for f in "${SETS[@]}"; do
  echo "cargo check -p yakogl --lib --no-default-features --features $f"
  if cargo check -p yakogl --lib --no-default-features --features "$f"; then
    echo "ok    $f"
  else
    echo "FAIL  $f"
    rc=1
  fi
done
exit "$rc"
