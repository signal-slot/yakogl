# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gl_test: the one GL suite image for the Verdin AM62P (PowerVR), the Verdin
# iMX8M Plus and Armadillo-X2 (Vivante GC7000UL), the STM32MP257F-DK's A35
# (Vivante GCNanoUltra31), the Raspberry Pi 4 (V3D), the NanoPC-T6
# (Mali-G610) and the Verdin iMX95 (Mali-G310, built only).
# tools/pvrlab/gl_test.c is the on-silicon GL test suite of the Linux harness;
# the same source runs here (printk instead of pr_info). The board is chosen by
# the Zephyr board (-b) only; there is no per-board option here. What differs
# per board is the board's main_*.c (the lines that start the back end and the
# board's way to give a verdict), the board layer (driver/zephyr/lib/board) and
# the board files under boards/.
cmake_minimum_required(VERSION 3.20.0)

# The driver (driver/) and YakoGL (the repository root) are Zephyr modules;
# point ZEPHYR_EXTRA_MODULES at both unless a west manifest lists them.
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
include("${CMAKE_CURRENT_SOURCE_DIR}/../common/yakogl_dir.cmake")

# What the two i.MX8M Plus boards share is boards/imx8mp.conf; the Armadillo's
# console (UART2) comes after it, and the direct boot's after that. Zephyr merges EXTRA_CONF_FILE after
# boards/<board>.conf, and after a file named on the command line, so these
# two go first.
if(NOT BOARD AND DEFINED ENV{BOARD})
  set(BOARD "$ENV{BOARD}")
endif()
if(BOARD MATCHES "^(verdin_imx8mp|armadillo_x2)")
  set(_imx8mp_conf "${CMAKE_CURRENT_LIST_DIR}/boards/imx8mp.conf")
  if(BOARD MATCHES "^armadillo_x2")
    list(APPEND _imx8mp_conf "${CMAKE_CURRENT_LIST_DIR}/boards/armadillo_x2.conf")
  endif()
  # The direct boot (armadillo_x2/mimx8ml8/a53/direct) has no display node.
  if(BOARD MATCHES "^armadillo_x2/.*/direct$")
    list(APPEND _imx8mp_conf "${CMAKE_CURRENT_LIST_DIR}/boards/armadillo_x2_direct.conf")
  endif()
  set(EXTRA_CONF_FILE ${_imx8mp_conf} ${EXTRA_CONF_FILE})
endif()
# The STM32MP257F-DK's A35 takes the board layer's own board files, as
# gc_fence and gc_clear do (examples/zephyr.cmake): app.conf here (the
# Vivante driver, OP-TEE's watchdog, no hold), app.overlay through
# boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay, and gl_test's own needs in
# boards/stm32mp257f_dk_stm32mp257fxx_a35.conf.
if(BOARD MATCHES "^stm32mp257f_dk")
  set(EXTRA_CONF_FILE "${PVR_REPO}/zephyr/lib/board/stm32mp2/app.conf" ${EXTRA_CONF_FILE})
endif()

# The Verdin iMX95's A55: the board layer's app.conf and app.overlay, then
# verdin_imx95.conf here (read-back only, no panel unless asked), as the deqp
# sample takes them (../common/verdin_imx95.cmake).
include("${CMAKE_CURRENT_SOURCE_DIR}/../common/verdin_imx95.cmake")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(gl_test)

target_sources(app PRIVATE "${PVR_REPO}/tools/pvrlab/gl_test.c")

# Zero warnings in our C files is the rule: tools/check.sh builds this
# sample with -DYAKOGL_WERROR=ON (the "zephyr" rows). Off by default, so an
# application built with another toolchain is not stopped by a new warning.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
target_include_directories(app PRIVATE
  "${PVR_REPO}/tools/pvrlab"
  "${YAKOGL_DIR}/include"
  "${YAKOGL_DIR}/src"
  "${YAKOGL_DIR}/src/osal"
  "${PVR_REPO}/src")

# GL_TEST_ES100=ON compiles the suite against the GL ES 1.00 shader set
# (tools/pvrlab/gl_test_shaders_es100.h) instead of the default GLSL 450 one:
# the set an ES 2.0 application could have written, and so the only one an
# ES 2.0 compiler can be asked to compile. Off by default, because the default
# set is what the offline table has always been measured with and the two must
# stay comparable on the same board. The Pi 4 always takes it (below).
option(GL_TEST_ES100 "Compile gl_test against the GL ES 1.00 shader set" OFF)
if(GL_TEST_ES100)
  target_compile_definitions(app PRIVATE GL_TEST_ES100=1)
  message(STATUS "gl_test: GL ES 1.00 shader set (GL_TEST_ES100=ON)")
endif()

if(CONFIG_YAKOGL_GPU_V3D71)
  # ---- Raspberry Pi 5, V3D 7.1 ----------------------------------------------
  # The 7.1 table (docs/notes/v3d71-gl-table.md) through the same GL core and
  # in-process compiler. No screen: the console is the board's UART. The
  # board layer (YAKOGL_GPU_V3D71 selects YAKOGL_RPI5_WDOG and
  # YAKOGL_RPI5_MBOX, driver/zephyr/lib/board) builds
  # driver/zephyr/lib/board/rpi4/rpi_wdog.c and
  # driver/zephyr/lib/board/rpi4/rpi_mbox.c, so this branch adds neither; the
  # watchdog's hold is
  # YAKOGL_RPI5_WDOG_HOLD_S (boards/rpi_5.conf, the Kconfig).
  if(NOT CONFIG_YAKOGL_RPI5_WDOG OR NOT CONFIG_YAKOGL_RPI5_MBOX)
    message(FATAL_ERROR "gl_test: CONFIG_YAKOGL_RPI5_WDOG and CONFIG_YAKOGL_RPI5_MBOX are off (YAKOGL_GPU_V3D71 selects them)")
  endif()
  execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                  OUTPUT_VARIABLE V3D_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                  ERROR_QUIET RESULT_VARIABLE describe_rc)
  if(NOT describe_rc EQUAL 0 OR V3D_BUILD STREQUAL "")
    set(V3D_BUILD "unknown")
  endif()
  target_compile_definitions(app PRIVATE V3D_BUILD="${V3D_BUILD}")

  target_sources(app PRIVATE src/main_rpi5.c)
  # gl_test.c reaches zephyr_v3d.h (osal_v3d_mem_used, ...) only through
  # case 140's include, which a 7.1 build leaves out (tfu140); the 7.1 OSAL
  # (zephyr_v3d71.c) defines the same instruments, so declare them here.
  set_source_files_properties("${PVR_REPO}/tools/pvrlab/gl_test.c" PROPERTIES
    COMPILE_OPTIONS "-include;${YAKOGL_DIR}/src/osal/zephyr_v3d.h")
  target_include_directories(app PRIVATE
    "${PVR_REPO}/zephyr/lib/board/rpi4"             # rpi_mbox.h, rpi_wdog.h
    "${PVR_REPO}/src/v3d"
    "${YAKOGL_DIR}/tools/v3d")                      # tex_linear_case.h (case 109)

  # The GL ES 1.00 shader set, always: as the Pi 4.
  target_compile_definitions(app PRIVATE GL_TEST_ES100=1)
  target_compile_definitions(app PRIVATE GL_TEST_VTL_PASSES=${CONFIG_V3D_GL_TEST_VTL_PASSES})
elseif(CONFIG_YAKOGL_GPU_V3D)
  # ---- Raspberry Pi 4, V3D 4.2 ---------------------------------------------
  # Through YakoGL's GL core, its in-process compiler and its V3D backend
  # (docs/online-shaderc/v3d-backend.md, "M6 step B"). The board support (the
  # firmware framebuffer through the mailbox, the HDMI console, the
  # bounded-lifetime watchdog) is the rpi4 board layer's.
  execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                  OUTPUT_VARIABLE V3D_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                  RESULT_VARIABLE describe_rc)
  if(NOT describe_rc EQUAL 0 OR V3D_BUILD STREQUAL "")
    set(V3D_BUILD "unknown")
  endif()
  target_compile_definitions(app PRIVATE V3D_BUILD="${V3D_BUILD}")

  set(V3D_BOARD "${PVR_REPO}/zephyr/lib/board/rpi4")
  target_sources(app PRIVATE
    src/main_rpi4.c
    "${V3D_BOARD}/rpi_mbox.c"
    "${V3D_BOARD}/fbcon.c")
  target_include_directories(app PRIVATE
    "${V3D_BOARD}"
    "${PVR_REPO}/src/v3d"
    "${PVR_REPO}/zephyr/lib/board/common"       # gc_font8x16.h only (fbcon)
    "${YAKOGL_DIR}/tools/v3d")                  # tex_linear_case.h (case 109)

  # The GL ES 1.00 shader set, always: the in-process compiler is the V3D's only
  # shader back end and takes GLSL ES 1.00 (and 3.00); the default GLSL 450 set
  # exists for the offline table, which this GPU does not have.
  target_compile_definitions(app PRIVATE GL_TEST_ES100=1)

  target_compile_definitions(app PRIVATE GL_TEST_VTL_PASSES=${CONFIG_V3D_GL_TEST_VTL_PASSES})

  # The bounded-lifetime watchdog, on by default: every board image carries it.
  # OFF is for a QEMU smoke run only (QEMU resets as soon as it is armed).
  option(V3D_RPI_WDOG "the PM watchdog that resets the board ~60 s after boot" ON)
  if(V3D_RPI_WDOG)
    target_sources(app PRIVATE "${V3D_BOARD}/rpi_wdog.c")
    # the image's whole lifetime, the run and the frozen record together
    # (CONFIG_V3D_GL_TEST_HOLD_S, bounded; see Kconfig)
    target_compile_definitions(app PRIVATE RPI_WDOG_HOLD_S=${CONFIG_V3D_GL_TEST_HOLD_S})
  else()
    message(WARNING "gl_test: built WITHOUT the watchdog (V3D_RPI_WDOG=OFF): QEMU only, never the board")
    target_compile_definitions(app PRIVATE V3D_NO_RPI_WDOG)
  endif()
elseif(CONFIG_YAKOGL_GPU_VIVANTE AND CONFIG_YAKOGL_STM32MP2)
  # ---- STM32MP257F-DK, A35: Vivante GCNanoUltra31 (0x8000/0x6205) ----------
  # The board layer (yakogl_board.h) powers the GPU, arms OP-TEE's watchdog,
  # prints the yk-record line and resets into ST's Linux at the end
  # (driver/zephyr/lib/board/stm32mp2); the suite is the same C.
  if(NOT CONFIG_YAKOGL_BOARD_STM32MP2)
    message(FATAL_ERROR "gl_test: CONFIG_YAKOGL_BOARD is off (boards/stm32mp257f_dk_stm32mp257fxx_a35.conf turns it on)")
  endif()
  target_sources(app PRIVATE src/main_stm32mp2.c)
  target_include_directories(app PRIVATE
    "${YAKOGL_DIR}/src/vivante"
    "${PVR_REPO}/src/vivante")
elseif(CONFIG_YAKOGL_GPU_MALI)
  # ---- NanoPC-T6, Mali-G610; Verdin iMX95 and Forlinx OK3572-C, Mali-G310 --
  # Through YakoGL's GL core, its in-process compiler and its Mali backend on
  # the OSAL src/osal/zephyr_mali.c (our own kernel side, board::nanopc_t6_osal).
  # The board glue (the T6: WDT0, the early banner, the PSCI reset back into
  # Armbian, driver/zephyr/lib/board/nanopc_t6; the Verdin iMX95: WDOG3, the
  # GPU's SCMI power-on and the board layer's end, driver/zephyr/lib/board/
  # verdin_imx95; the OK3572-C: WDT0, the GPU's power-on over the PMU, the CRU
  # and the SCMI clock, the PSCI reset, driver/zephyr/lib/board/ok3572_c) is
  # in every image of its board. src/main_mali.c is the one main of the
  # three; the build string's define is the board's (T6_GL_TEST_BUILD,
  # VI95_GL_TEST_BUILD, OK3572_GL_TEST_BUILD: tools/board.sh reads it by that
  # name).
  if(CONFIG_YAKOGL_NANOPC_T6)
    set(_mali_build T6_GL_TEST_BUILD)
  elseif(CONFIG_YAKOGL_BOARD_VERDIN_IMX95)
    set(_mali_build VI95_GL_TEST_BUILD)
  elseif(CONFIG_YAKOGL_OK3572_C)
    set(_mali_build OK3572_GL_TEST_BUILD)
  else()
    message(FATAL_ERROR "gl_test: CONFIG_YAKOGL_GPU_MALI needs the nanopc_t6 board (CONFIG_YAKOGL_NANOPC_T6), "
                        "the verdin_imx95 board with the board layer (CONFIG_YAKOGL_BOARD_VERDIN_IMX95) "
                        "or the ok3572_c board (CONFIG_YAKOGL_OK3572_C)")
  endif()
  execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                  OUTPUT_VARIABLE ${_mali_build} OUTPUT_STRIP_TRAILING_WHITESPACE
                  ERROR_QUIET RESULT_VARIABLE describe_rc)
  if(NOT describe_rc EQUAL 0 OR "${${_mali_build}}" STREQUAL "")
    set(${_mali_build} "unknown")
  endif()
  target_compile_definitions(app PRIVATE ${_mali_build}="${${_mali_build}}")
  message(STATUS "gl_test (${BOARD}) build: ${${_mali_build}}")

  # The CSF firmware, driver/src/fw/mali_csffw_blob.h (driver/tools/mkmalifw.sh;
  # gitignored, never committed), is embedded by the board glue
  # (nanopc_t6_mali.c, verdin_imx95_mali.c): the build stops at its include
  # without it. The OK3572-C's glue (ok3572_c_mali.c) takes the header its
  # own build makes from the file MALI_CSFFW names.
  target_sources(app PRIVATE src/main_mali.c)

  # The GL ES 1.00 shader set, always: the in-process compiler is the Mali's
  # only shader back end (as panthor-gltest builds gl_test.c, and the V3D).
  target_compile_definitions(app PRIVATE GL_TEST_ES100=1)
elseif(CONFIG_YAKOGL_GPU_VIVANTE)
  # ---- Verdin iMX8M Plus, Armadillo-X2: Vivante GC7000UL -------------------
  # Only the few lines that start the backend know which GPU this is, and they
  # are behind CONFIG_YAKOGL_GPU_VIVANTE. Running the suite here is the point:
  # a triangle proves a pipe, this proves the backend.
  if(NOT CONFIG_YAKOGL_GC_BOARD)
    message(FATAL_ERROR "gl_test: CONFIG_YAKOGL_GC_BOARD is off (boards/imx8mp.conf turns it on)")
  endif()
  target_sources(app PRIVATE src/main_imx8mp.c)
  target_include_directories(app PRIVATE
    "${YAKOGL_DIR}/src/vivante"
    "${PVR_REPO}/src/vivante")

  # The panel console prints these on its first line, so that a photograph of
  # the panel says which sample and which build it is. The stamp comes from
  # CMake rather than __DATE__ so the compiler is never asked for the time of
  # day.
  string(TIMESTAMP GC_BUILD_STAMP "%Y-%m-%dT%H:%M:%SZ" UTC)
  target_compile_definitions(yakogl_gc_board PRIVATE
    GC_SAMPLE_NAME="${PROJECT_NAME}"
    GC_BUILD_STAMP="${GC_BUILD_STAMP}")
else()
  # ---- Verdin AM62P: PowerVR BXS-4-64 --------------------------------------
  target_sources(app PRIVATE src/main_am62p.c)
  target_include_directories(app PRIVATE "${YAKOGL_DIR}/src/pvr")
  include("${CMAKE_CURRENT_SOURCE_DIR}/../common/sample.cmake")
  # Case 252's TQ_3D command body (an experiment, CONFIG_GL_TEST_PVR_TQ): it
  # packs its words with Mesa's csbgen headers, so that one file takes the
  # include directories of driver/compat/pvr_mesa.h. Without the knob the
  # file is not built and case 252 keeps gl_test.c's weak default.
  if(CONFIG_GL_TEST_PVR_TQ)
    include("${PVR_REPO}/compat/pvr_mesa.cmake")
    target_sources(app PRIVATE "${PVR_REPO}/tools/pvrlab/gl_test_pvr_tq.c")
    set_property(SOURCE "${PVR_REPO}/tools/pvrlab/gl_test_pvr_tq.c" APPEND PROPERTY
      INCLUDE_DIRECTORIES ${PVR_MESA_INCLUDE_DIRS})
  endif()
endif()
