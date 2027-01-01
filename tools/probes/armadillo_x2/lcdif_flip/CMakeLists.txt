# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# lcdif_flip: does an address written to the LCDIFv3 before its latch replace
# the pending one (README.md)? The Armadillo-X2's configuration and overlay
# are the board layer's (examples/zephyr.cmake).
cmake_minimum_required(VERSION 3.20.0)
include("${CMAKE_CURRENT_SOURCE_DIR}/../../../../examples/zephyr.cmake")
project(lcdif_flip)

if(NOT CONFIG_BOARD_ARMADILLO_X2)
  message(FATAL_ERROR "lcdif_flip: for armadillo_x2/mimx8ml8/a53 only, not ${BOARD}")
endif()

target_sources(app PRIVATE src/main.c src/flip_trial.c src/late_lead.c)

# Zero warnings in our C files: the gate builds probes with -DYAKOGL_WERROR=ON.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
