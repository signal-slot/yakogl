# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Locate the YakoGL tree and register it, with the driver, as a Zephyr module.
#
# include() this BEFORE find_package(Zephyr), from a sample that has already
# set PVR_REPO to this repository's root.
#
# YakoGL is the repository root: this driver tree is its driver/ directory.
# Another YakoGL tree may be named instead:
#
#   west build ... -- -DYAKOGL_DIR=/path/to/yakogl
#
# or through an environment variable of the same name.
if(NOT YAKOGL_DIR)
  if(DEFINED ENV{YAKOGL_DIR})
    set(YAKOGL_DIR "$ENV{YAKOGL_DIR}")
  else()
    set(YAKOGL_DIR "${PVR_REPO}/..")
  endif()
endif()
get_filename_component(YAKOGL_DIR "${YAKOGL_DIR}" ABSOLUTE)
if(NOT EXISTS "${YAKOGL_DIR}/zephyr/module.yml")
  message(FATAL_ERROR
    "YAKOGL_DIR=${YAKOGL_DIR} is not a YakoGL checkout (no zephyr/module.yml). "
    "Pass -DYAKOGL_DIR=<path to the yakogl repository root>.")
endif()

# YakoGL's module build looks for the driver's headers in driver/src under its
# own root. Say where they actually are, so YAKOGL_DIR may point anywhere.
set(YAKOGL_PVR_DRIVER_DIR "${PVR_REPO}/src")

list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}" "${YAKOGL_DIR}")

# A plain `west build` with no -DZEPHYR_MODULES gets the module list the
# gate's rows pass, from tools/cts/zephyr-modules.sh. That script leaves out a
# workspace project that is a checkout of the full platform: such a checkout
# carries its own Verdin board files, and with them its own copy of the
# i.MX8MP A53 board_early_init_hook. The full-platform safeui at eb1a48e
# (2026-09-22) compiles that hook twice, from its module CMakeLists.txt
# (zephyr_sources) and from its board.cmake (zephyr_library). With safeui as
# a module, every verdin_imx8mp/mimx8ml8/a53 sample then failed to link with
# "multiple definition of board_early_init_hook". This repository's
# gc_board_gic.c (driver/zephyr/lib/board/imx8mp) already does the same GIC
# fix. In a workspace made from this repository's west.yml the list is
# what west would have found. If ZEPHYR_MODULES is given, or the script or
# west cannot run, Zephyr finds the modules on its own as before.
if(NOT DEFINED ZEPHYR_MODULES AND NOT DEFINED ENV{ZEPHYR_MODULES} AND DEFINED ENV{ZEPHYR_BASE})
  get_filename_component(_yk_ws "$ENV{ZEPHYR_BASE}/.." ABSOLUTE)
  set(_yk_mods_sh "${PVR_REPO}/../tools/cts/zephyr-modules.sh")
  find_program(_yk_west west HINTS "${_yk_ws}/.venv/bin")
  if(EXISTS "${_yk_ws}/.west/config" AND EXISTS "${_yk_mods_sh}" AND _yk_west)
    get_filename_component(_yk_west_bin "${_yk_west}" DIRECTORY)
    execute_process(
      COMMAND ${CMAKE_COMMAND} -E env "PATH=${_yk_west_bin}:$ENV{PATH}"
              bash "${_yk_mods_sh}" "${_yk_ws}"
      OUTPUT_VARIABLE _yk_mods
      OUTPUT_STRIP_TRAILING_WHITESPACE
      RESULT_VARIABLE _yk_mods_rc)
    if(_yk_mods_rc EQUAL 0 AND _yk_mods)
      set(ZEPHYR_MODULES "${_yk_mods}")
    endif()
  endif()
endif()
