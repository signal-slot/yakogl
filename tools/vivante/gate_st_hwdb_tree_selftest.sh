#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/deps-env.sh tools/cts/deps.toml tools/cts/deps_env.py tools/vivante/*
# gate-reads: tools/vivante/testdata/hwdb-compare-st-6205.txt
#
# gate_st_hwdb_tree_selftest.sh - a gate row of the STM32MP257F's GPU
# (issues #7, #1281): the ST row's hwdb comparison (gate_st.sh hwdb)
# on a Mesa 26.2.1 etnaviv tree. A pass with a tree; a gap (exit 77) without
# MESA_ETNA_TREE and without a tree mesa-etna-build.sh can make; a failure
# otherwise. tools/vivante/gate_st_tree.sh says how.
exec "$(dirname "${BASH_SOURCE[0]}")/gate_st_tree.sh" hwdb
