# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_disp_link: the Orange Pi Zero 2W's HDMI timing and link from cold, with the
# display engine closed.
#
#   west build -p always -b orangepi_zero2w -d build/opi_disp_link yakogl/tools/probes/orangepi_zero2w/opi_disp_link
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_disp_link)
include(../disp_common/disp_common.cmake)
