#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Verdin iMX95 (i.MX 95, Mali-G310): one image per
# "# image <LABEL>:" block of a table (tools/cts/mali-gles2-tree.txt, the
# NanoPC-T6's rows). The builder is tools/cts/deqp-tree-images.sh (its header
# says the arguments, the environment and what the run script provides); this
# name gives it the board verdin_imx95/mimx9596/a55. Stage 1 is
# `tools/cts/deps-env.sh --build DEQP_WORK --board verdin_imx95`.
#
#   tools/cts/imx95-deqp-images.sh [--dry-run] <table> <img-dir> [LABEL...]
#
# The shader NIR path (opt-in, never the default), as on the NanoPC-T6
# (t6-deqp-images.sh): MALI_SHADER_NIR=1 in the environment builds every image
# with mali-shader-nir.conf, i.e. CONFIG_YAKOGL_MALI_SHADER_NIR=y (the same
# conf fragment as the T6); --dry-run shows it as
# [-DEXTRA_CONF_FILE=mali-shader-nir.conf]. The switch is the builder's.
exec "$(dirname "$0")/deqp-tree-images.sh" verdin_imx95/mimx9596/a55 "$@"
