# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# mp2_bootstate_sweep: the STM32MP257F-DK's lane-z level at each GPU state
# one boot can be stepped through (README.md): the RCC reset, the RCC clock
# gate, the GC's module clock gating and every SCMI performance level, with
# mp2_bootstate's readings and the mul / mad / varying level draws at each.
#
#   west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/mp2_bootstate_sweep \
#     tools/probes/stm32mp257f_dk/mp2_bootstate_sweep
cmake_minimum_required(VERSION 3.20.0)

# mp2_bootstate's configuration first, then this probe's additions (the
# re-init entry, the repeats, a longer lifetime). Its Kconfig is sourced
# from this one, its overlay included by boards/, its main.c by src/main.c.
set(MP2_BOOTSTATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../mp2_bootstate")
if(NOT DEFINED CONF_FILE)
  set(CONF_FILE "${MP2_BOOTSTATE_DIR}/prj.conf;${CMAKE_CURRENT_SOURCE_DIR}/prj.conf")
endif()

get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
include("${PVR_REPO}/samples/zephyr/common/yakogl_dir.cmake")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(mp2_bootstate_sweep)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE MP2_BOOTSTATE_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR MP2_BOOTSTATE_BUILD STREQUAL "")
  set(MP2_BOOTSTATE_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE MP2_BOOTSTATE_BUILD="${MP2_BOOTSTATE_BUILD}")
message(STATUS "mp2_bootstate_sweep build: ${MP2_BOOTSTATE_BUILD}")

if(NOT CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP)
  message(FATAL_ERROR "mp2_bootstate_sweep: CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP is off (the driver's gc_reinit)")
endif()
if(NOT CONFIG_YAKOGL_VIVANTE_ST)
  message(FATAL_ERROR "mp2_bootstate_sweep: CONFIG_YAKOGL_VIVANTE_ST is off (the DK's compile profile)")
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
