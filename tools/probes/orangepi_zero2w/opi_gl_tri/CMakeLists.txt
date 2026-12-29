# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_gl_tri: an OpenGL ES 2.0 program on the Orange Pi Zero 2W's GPU, its
# shaders compiled on the board, on the HDMI output.
#
#   west build -p always -b orangepi_zero2w -d build/opi_gl_tri yakogl/tools/probes/orangepi_zero2w/opi_gl_tri
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue), and so is
# the repository (YakoGL).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
get_filename_component(GL_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}" "${GL_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_gl_tri)
include(../disp_common/disp_common.cmake)
target_sources(app PRIVATE src/gl_scene.c)
# the OSAL's window memory (zephyr_mali_jm_board.h)
target_include_directories(app PRIVATE "${GL_REPO}/src/osal")
