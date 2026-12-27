# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# opi_gl_fault: GPU jobs made to fail on the Orange Pi Zero 2W, and the frame after
# each (src/main.c; issue #33058).
#
#   west build -p always -b orangepi_zero2w -d build/opi_gl_fault yakogl/tools/probes/orangepi_zero2w/opi_gl_fault
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the SoC, the board, the board layer), and so is
# the repository (YakoGL). What the board needs for a GL image is the board
# layer's app.conf, as for the examples.
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
get_filename_component(GL_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}" "${GL_REPO}")
list(APPEND EXTRA_CONF_FILE "${PVR_REPO}/zephyr/lib/board/orangepi_zero2w/app.conf")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(opi_gl_fault)

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OPI_GL_FAULT_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OPI_GL_FAULT_BUILD STREQUAL "")
  set(OPI_GL_FAULT_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OPI_GL_FAULT_BUILD="${OPI_GL_FAULT_BUILD}")
message(STATUS "opi_gl_fault build: ${OPI_GL_FAULT_BUILD}")

# The ordinary frame is opi_gl_spin's.
set(SPIN "${CMAKE_CURRENT_SOURCE_DIR}/../opi_gl_spin/src")
target_include_directories(app PRIVATE "${SPIN}")
target_sources(app PRIVATE src/main.c src/fault_scene.c "${SPIN}/spin_scene.c")

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
