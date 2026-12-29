# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_gpu_tri_hdmi: the triangle the Orange Pi Zero 2W's GPU draws, on its HDMI
# output: the display engine reads the GPU's render target where it is
# (Kconfig: a copy enlarged by the CPU, 1920x1080).
#
#   west build -p always -b orangepi_zero2w -d build/opi_gpu_tri_hdmi yakogl/tools/probes/orangepi_zero2w/opi_gpu_tri_hdmi
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_gpu_tri_hdmi)
include(../disp_common/disp_common.cmake)
