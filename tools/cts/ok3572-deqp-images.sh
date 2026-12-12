#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Forlinx OK3572-C (RK3572, Mali-G310): one image
# per "# image <LABEL>:" block of a table (tools/cts/mali-gles2-tree.txt, the
# NanoPC-T6's rows, which the Verdin iMX95's G310 runs too). The builder is
# tools/cts/deqp-tree-images.sh (its header says the arguments, the
# environment and what the run script provides); this name gives it the
# board ok3572_c. Stage 1 is
# `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c`.
#
#   tools/cts/ok3572-deqp-images.sh [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
exec "$(dirname "$0")/deqp-tree-images.sh" ok3572_c "$@"
