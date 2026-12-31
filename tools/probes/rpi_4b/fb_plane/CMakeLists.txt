# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# fb_plane: a buffer of our own shown as a firmware plane on the Pi 4 family,
# and when a new address is taken. See README.md.
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the board layer's headers).
get_filename_component(FB_PLANE_DRIVER "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${FB_PLANE_DRIVER}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(fb_plane)

# The image prints its own commit first.
execute_process(COMMAND git -C "${FB_PLANE_DRIVER}" describe --always --dirty
                OUTPUT_VARIABLE FB_PLANE_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR FB_PLANE_BUILD STREQUAL "")
  set(FB_PLANE_BUILD "unknown")
endif()

# The mailbox and the watchdog are the board layer's own files. The layer
# itself (CONFIG_YAKOGL_BOARD) stays off: it would take the framebuffer and
# draw the console into it.
set(FB_PLANE_RPI4 ${FB_PLANE_DRIVER}/zephyr/lib/board/rpi4)
target_sources(app PRIVATE src/main.c src/plane_core.c
  ${FB_PLANE_RPI4}/rpi_mbox.c ${FB_PLANE_RPI4}/rpi_wdog.c)
target_include_directories(app PRIVATE ${FB_PLANE_RPI4})
# At most this long after boot, also when a register read hangs.
target_compile_definitions(app PRIVATE FB_PLANE_BUILD="${FB_PLANE_BUILD}" RPI_WDOG_HOLD_S=180)

if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
