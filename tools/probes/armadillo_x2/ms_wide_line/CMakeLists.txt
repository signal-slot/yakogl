# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
# ms_wide_line: wide lines in a 4x renderbuffer, printed as text (README.md),
# drawn by YakoGL. The Armadillo-X2's configuration and overlay are the board
# layer's (examples/zephyr.cmake). linux/main.c is the same probe on a Linux
# driver and is not built here.
cmake_minimum_required(VERSION 3.20.0)
include("${CMAKE_CURRENT_SOURCE_DIR}/../../../../examples/zephyr.cmake")
project(ms_wide_line)

if(NOT CONFIG_BOARD_ARMADILLO_X2)
  message(FATAL_ERROR "ms_wide_line: for armadillo_x2/mimx8ml8/a53 only, not ${BOARD}")
endif()

target_sources(app PRIVATE src/main.c src/ms_wide_line.c)

# Zero warnings in our C files: the gate builds probes with -DYAKOGL_WERROR=ON.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
