# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# ok3572_gpu: the Forlinx OK3572-C's first GPU image
# (docs/notes/pre-study-ok3572-c.md, items B3 and B4; this directory's
# README.md says its steps and its lines): the Mali-G310 powered, its
# identity, the CSF firmware's boot, then the PSCI reset.
#
#   west build -p always -b ok3572_c -d build/ok3572_gpu yakogl/tools/probes/ok3572_c/ok3572_gpu
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue, the Rust crate).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(ok3572_gpu)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OK3572_GPU_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OK3572_GPU_BUILD STREQUAL "")
  set(OK3572_GPU_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OK3572_GPU_BUILD="${OK3572_GPU_BUILD}")
message(STATUS "ok3572_gpu build: ${OK3572_GPU_BUILD}")

# main.c includes "fw/mali_csffw_blob.h", which the board glue's build makes
# from the file MALI_CSFFW names (driver/zephyr/lib/board/CMakeLists.txt; the
# firmware is never committed).
target_sources(app PRIVATE src/main.c)

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
