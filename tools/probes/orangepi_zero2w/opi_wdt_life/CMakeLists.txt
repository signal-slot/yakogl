# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_wdt_life: a run longer than the watchdog's 16 s, its main loop feeding
# up to the image's lifetime, and its end (src/main.c; issue #33058). No GPU,
# no display.
#
#   west build -p always -b orangepi_zero2w -d build/opi_wdt_life yakogl/tools/probes/orangepi_zero2w/opi_wdt_life
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_wdt_life)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OPI_WDT_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OPI_WDT_BUILD STREQUAL "")
  set(OPI_WDT_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OPI_WDT_BUILD="${OPI_WDT_BUILD}")
message(STATUS "opi_wdt_life build: ${OPI_WDT_BUILD}")

target_sources(app PRIVATE src/main.c)

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
