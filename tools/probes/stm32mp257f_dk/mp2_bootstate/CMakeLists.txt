# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# mp2_bootstate: what sets the STM32MP257F-DK's lane-z level, read in one
# boot (README.md): the firmware's GPU state, the GPU's register window at
# three points of the bring-up, the measured GPU clock, gl_test case 189's
# checks 2 and 3 and the texel pair, and one verdict line.
#
#   west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/mp2_bootstate \
#     tools/probes/stm32mp257f_dk/mp2_bootstate
cmake_minimum_required(VERSION 3.20.0)

# driver/ and YakoGL (the repository root) are Zephyr modules, as for
# gl_test (driver/samples/zephyr/gl_test).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
include("${PVR_REPO}/samples/zephyr/common/yakogl_dir.cmake")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(mp2_bootstate)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE MP2_BOOTSTATE_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR MP2_BOOTSTATE_BUILD STREQUAL "")
  set(MP2_BOOTSTATE_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE MP2_BOOTSTATE_BUILD="${MP2_BOOTSTATE_BUILD}")
message(STATUS "mp2_bootstate build: ${MP2_BOOTSTATE_BUILD}")

if(NOT CONFIG_YAKOGL_STM32MP2_BOOTSTATE)
  message(FATAL_ERROR "mp2_bootstate: CONFIG_YAKOGL_STM32MP2_BOOTSTATE is off (the board layer's readings)")
endif()
if(NOT CONFIG_YAKOGL_VIVANTE_ST)
  message(FATAL_ERROR "mp2_bootstate: CONFIG_YAKOGL_VIVANTE_ST is off (the DK's compile profile)")
endif()

target_sources(app PRIVATE src/main.c)
target_include_directories(app PRIVATE
  "${YAKOGL_DIR}/include"
  "${YAKOGL_DIR}/src"
  "${YAKOGL_DIR}/src/osal"
  "${YAKOGL_DIR}/src/vivante"
  "${PVR_REPO}/src/vivante")

# Zero warnings in our C files with -DYAKOGL_WERROR=ON; off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
