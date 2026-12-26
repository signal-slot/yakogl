# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_gpu_tri: the Orange Pi Zero 2W's first triangle from Zephyr (issue
# #33058, stages 3 to 5): opi_gpu_id's bring-up, then an address space, a
# write-value job and the frame pf_tri draws under Linux
# (board::orangepi_zero2w_tri), each step printed, then the watchdog's reset.
# Kconfig has the build that stops after stage 3 or 4 and the other
# page-table format.
#
#   west build -p always -b orangepi_zero2w -d build/opi_gpu_tri yakogl/tools/probes/orangepi_zero2w/opi_gpu_tri
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_gpu_tri)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OPI_GPU_TRI_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OPI_GPU_TRI_BUILD STREQUAL "")
  set(OPI_GPU_TRI_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OPI_GPU_TRI_BUILD="${OPI_GPU_TRI_BUILD}")
message(STATUS "opi_gpu_tri build: ${OPI_GPU_TRI_BUILD}")

target_sources(app PRIVATE src/main.c)

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
