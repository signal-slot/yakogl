# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_hello: the first image on the Orange Pi Zero 2W (issue #33058, stage 1;
# docs/notes/pre-study-orange-pi-zero-2w.md, section 7): the build line and
# the watchdog arming on uart0, ten seconds counted on the system timer, then
# the watchdog's reset back into the boot chain.
#
#   west build -p always -b orangepi_zero2w -d build/opi_hello yakogl/tools/probes/orangepi_zero2w/opi_hello
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_hello)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OPI_HELLO_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OPI_HELLO_BUILD STREQUAL "")
  set(OPI_HELLO_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OPI_HELLO_BUILD="${OPI_HELLO_BUILD}")
message(STATUS "opi_hello build: ${OPI_HELLO_BUILD}")

target_sources(app PRIVATE src/main.c)

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
