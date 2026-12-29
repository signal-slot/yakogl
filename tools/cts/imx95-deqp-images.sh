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
# The shader NIR path is the default of every Mali image (zephyr/Kconfig
# YAKOGL_MALI_SHADER_NIR, default y). The old walks alone are the opt-in
# measurement image, as on the NanoPC-T6 (t6-deqp-images.sh): MALI_SHADER_NIR=0
# in the environment builds every image with old-walks.conf, i.e.
# CONFIG_YAKOGL_MALI_SHADER_NIR=n (the same conf fragment as the T6);
# --dry-run shows it as [-DEXTRA_CONF_FILE=old-walks.conf]. Unset or 1: the
# default images. The switch is the builder's.
exec "$(dirname "$0")/deqp-tree-images.sh" verdin_imx95/mimx9596/a55 "$@"
