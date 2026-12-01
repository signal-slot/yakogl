#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate_st_table_tree_selftest.sh - a gate row of the STM32MP257F's GPU
# (issues #7, #1281): the ST shader table against etna_shc (gate_st_table.sh)
# on a Mesa 26.2.1 etnaviv tree. A pass with a tree; a gap (exit 77) without
# MESA_ETNA_TREE and without a tree mesa-etna-build.sh can make; a failure
# otherwise. tools/vivante/gate_st_tree.sh says how.
exec "$(dirname "${BASH_SOURCE[0]}")/gate_st_tree.sh" table
