#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/route.sh measure over the reference directory: the tool runs
# and gives one row per pair (it compares the two counts itself). The rows
# are not judged here: the landing rules are `compare` of two trees.
# gate-row: row: run     mali route.sh measure on tools/mali/testdata (one row per pair)
# gate-row: run: tools/gate/rows/mali-route-measure.sh
# gate-row: scope: mali local
# gate-row: reads: **/Cargo.toml Cargo.lock build.rs driver/rust/** examples/triangle/** src/**
# gate-row:   tests/* tests/mali_ref/* tools/check_rustc_slot.py tools/mali/route.sh
# gate-row:   tools/mali/testdata/**
set -u
out=$(tools/mali/route.sh measure tools/mali/testdata) || exit 1
printf '%s\n' "$out" | cut -f2 | LC_ALL=C sort | uniq -c
