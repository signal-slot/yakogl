# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# ok3572_hello: the first image on the Forlinx OK3572-C
# (docs/notes/pre-study-ok3572-c.md, items H3 and B2): the build line and the
# watchdog arming on uart0, ten seconds counted on the system timer, then the
# PSCI reset back into the boot chain.
#
#   west build -p always -b ok3572_c -d build/ok3572_hello yakogl/tools/probes/ok3572_c/ok3572_hello
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board glue).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(ok3572_hello)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OK3572_HELLO_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OK3572_HELLO_BUILD STREQUAL "")
  set(OK3572_HELLO_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OK3572_HELLO_BUILD="${OK3572_HELLO_BUILD}")
message(STATUS "ok3572_hello build: ${OK3572_HELLO_BUILD}")

target_sources(app PRIVATE src/main.c)

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
