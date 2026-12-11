#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Raspberry Pi 4 (V3D): one image per
# "# image <LABEL>:" block of a table. The builder is
# tools/cts/deqp-tree-images.sh (its header says the arguments and the
# environment); this name gives it the board rpi_4b.
#
#   tools/cts/pi4-deqp-images.sh [--dry-run] <table> <img-dir> [LABEL...]
#
# Four draw targets (the AM62P rows PQ1 and PN1's shape): a row whose "# image"
# line carries "(with CONFIG_V3D_DEQP_MRT4=y)", or every row with
# V3D_DEQP_MRT4=1 in the environment, is built with -DCONFIG_V3D_DEQP_MRT4=y
# (the knob that calls v3d_debug_set_draw_targets(4)); --dry-run shows it as
# [-DCONFIG_V3D_DEQP_MRT4=y]. Rows without either build knob-free, as before.
exec "$(dirname "$0")/deqp-tree-images.sh" rpi_4b "$@"
