# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# The board layer (include/yakogl_board.h; driver/docs/one-method.md,
# section 2). Added by ../../CMakeLists.txt for every image.

# yakogl_board.h and yakogl_record.h for every image; board_internal.h for
# the board code that is still compiled by samples (rpi4/rpi_wdog.c).
zephyr_include_directories(include common)

# SCTLR_EL1.A cleared on every core (common/el1_align.h): every arm64 image,
# with the board layer or without. A board with its own z_arm64_el1_plat_init
# calls the same helper there.
if(CONFIG_ARM64 AND NOT CONFIG_YAKOGL_BOARD_OWN_EL1_PLAT_INIT)
  zephyr_library_named(yakogl_board_el1_align)
  zephyr_library_sources(common/el1_align.c)
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The i.MX8MP board support (watchdog, fatal handler, interrupt guard, SNVS
# record, panel console): the yakogl_gc_board library, kept under its name
# for the applications outside this repository that link it.
add_subdirectory_ifdef(CONFIG_YAKOGL_GC_BOARD imx8mp)

# The i.MX 8M Nano's GPU power-up (imx8mn/gc_power_imx8mn.c: a strong
# gc_board_power_on over the crate's soc::imx8mn::gpu_power): every image with
# the Vivante driver for the SoC (imx8mn/Kconfig).
add_subdirectory_ifdef(CONFIG_YAKOGL_IMX8MN_GPU_POWER imx8mn)

# The AM62P MAIN RTI0 self-arm (am62p/rti_arm.c), for the netboot images.
if(CONFIG_YAKOGL_AM62P_RTI_SELF_ARM)
  zephyr_library_named(yakogl_board_am62p_rti)
  zephyr_library_sources(am62p/rti_arm.c)
endif()

# The NanoPC-T6 glue (nanopc_t6/nanopc_t6.c over the yakogl-drivers crate,
# feature rk3588): every image for the board (nanopc_t6/Kconfig).
if(CONFIG_YAKOGL_NANOPC_T6)
  zephyr_library_named(yakogl_board_nanopc_t6)
  zephyr_library_sources(nanopc_t6/nanopc_t6.c nanopc_t6/t6_display_record.c)
  # The result lines kept in DRAM across the reset, when the runner armed it.
  zephyr_library_sources_ifdef(CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION
                               nanopc_t6/t6_result_region.c)
  zephyr_include_directories(nanopc_t6)
  add_dependencies(yakogl_board_nanopc_t6 yakogl_drivers_rust)
  # A GL image (the Mali OSAL in it) embeds the CSF firmware and hands it to
  # the OSAL (nanopc_t6/nanopc_t6_mali.c): driver/src/fw/mali_csffw_blob.h,
  # made by driver/tools/mkmalifw.sh, never committed.
  if(CONFIG_YAKOGL_GPU_MALI)
    get_filename_component(_t6_repo "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
    zephyr_library_sources(nanopc_t6/nanopc_t6_mali.c)
    # The board layer's part (nanopc_t6/Kconfig, YAKOGL_BOARD_NANOPC_T6): its
    # window is the Mali OSAL's (osal_internal.h).
    zephyr_library_sources_ifdef(CONFIG_YAKOGL_BOARD_NANOPC_T6 nanopc_t6/board_nanopc_t6.c)
    # The record screen's ring and its drawing (CONFIG_YAKOGL_BOARD_RECORD_SCREEN
    # with the board layer; the Pi 4 has a ring of its own in board_rpi4.c).
    if(CONFIG_YAKOGL_BOARD_NANOPC_T6 AND CONFIG_YAKOGL_BOARD_RECORD_SCREEN)
      zephyr_library_sources(common/record_screen.c)
    endif()
    zephyr_library_include_directories("${_t6_repo}/src/osal" "${_t6_repo}/driver/src")
  endif()
  # The early banner's reset.S hooks and the WDT0 arming must be ours in
  # the linked image, and its MMU-off code must call no memset/memcpy and
  # branch through no register (nanopc_t6/check_early_hooks.cmake).
  set_property(GLOBAL APPEND PROPERTY extra_post_build_commands
    COMMAND ${CMAKE_COMMAND} -DNM=${CMAKE_NM} -DOBJDUMP=${CMAKE_OBJDUMP}
            -DELF=${ZEPHYR_BINARY_DIR}/${KERNEL_ELF_NAME}
            -P ${CMAKE_CURRENT_SOURCE_DIR}/nanopc_t6/check_early_hooks.cmake)
  # The main thread's stack must hold the image's deepest direct call path
  # (common/check_main_stack.py, its own cases first): nothing guards the
  # stack, and below it lie the idle thread's and the interrupt stack.
  set_property(GLOBAL APPEND PROPERTY extra_post_build_commands
    COMMAND ${PYTHON_EXECUTABLE}
            ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py --selftest
    COMMAND ${PYTHON_EXECUTABLE}
            ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py
            ${CMAKE_NM} ${CMAKE_OBJDUMP}
            ${ZEPHYR_BINARY_DIR}/${KERNEL_ELF_NAME})
  # tools/check.sh builds t6_hello with -DYAKOGL_WERROR=ON (the "zephyr" rows).
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The Forlinx OK3572-C glue (ok3572_c/ok3572_c.c: WDT0 armed at boot, the
# PSCI end): every image for the board (ok3572_c/Kconfig). An image with the
# GPU has the RK3572's blocks, the SMC conduit and the power-on's lines
# (ok3572_c/ok3572_c_gpu.c over the yakogl-drivers crate's ffi::rk3572), and
# a GL image the Mali OSAL's board half (ok3572_c/ok3572_c_mali.c) with the
# CSF firmware embedded.
#
# The firmware header, fw/mali_csffw_blob.h, is a product of the image's own
# build directory: made there by driver/tools/mkmalifw.sh from the file
# MALI_CSFFW names (-DMALI_CSFFW=<file>, or the environment's), else from the
# dependency layout's pinned linux-firmware file (`tools/cts/deps-env.sh
# --layout`, mali-csffw/mali_csffw.bin: the file tools/check.sh's Mali rows
# take), or, without either, copied from driver/src/fw/mali_csffw_blob.h when
# a person made that by hand. So an image row for this board is a plain build
# (driver/samples/check.rows, tools/probes/check.rows): nothing has to write
# the header into the checkout first. The firmware is never committed.
if(CONFIG_YAKOGL_OK3572_C)
  zephyr_library_named(yakogl_board_ok3572_c)
  zephyr_library_sources(ok3572_c/ok3572_c.c)
  zephyr_library_sources_ifdef(CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE ok3572_c/ok3572_c_pstore.c)
  zephyr_include_directories(ok3572_c)
  if(CONFIG_YAKOGL_GPU_MALI OR CONFIG_YAKOGL_OK3572_C_GPU_PROBE)
    zephyr_library_sources(ok3572_c/ok3572_c_gpu.c)
    add_dependencies(yakogl_board_ok3572_c yakogl_drivers_rust)
    get_filename_component(_ok3572_drv "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
    set(MALI_CSFFW "$ENV{MALI_CSFFW}" CACHE FILEPATH
      "The Mali CSF firmware file the OK3572-C's images embed (tools/cts/deps.toml, MALI_CSFFW)")
    if(NOT MALI_CSFFW)
      execute_process(COMMAND "${_ok3572_drv}/../tools/cts/deps-env.sh" --layout
        OUTPUT_VARIABLE _ok3572_layout OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET
        RESULT_VARIABLE _ok3572_layout_rc)
      if(_ok3572_layout_rc EQUAL 0 AND EXISTS "${_ok3572_layout}/mali-csffw/mali_csffw.bin")
        set(MALI_CSFFW "${_ok3572_layout}/mali-csffw/mali_csffw.bin")
      endif()
    endif()
    set(_ok3572_fw_dir "${CMAKE_BINARY_DIR}/yakogl-mali-fw")
    set(_ok3572_fw_h "${_ok3572_fw_dir}/fw/mali_csffw_blob.h")
    if(MALI_CSFFW AND EXISTS "${MALI_CSFFW}")
      execute_process(
        COMMAND bash "${_ok3572_drv}/tools/mkmalifw.sh" "${MALI_CSFFW}" "${_ok3572_fw_h}"
        RESULT_VARIABLE _ok3572_fw_rc OUTPUT_VARIABLE _ok3572_fw_out ERROR_VARIABLE _ok3572_fw_out)
      if(NOT _ok3572_fw_rc EQUAL 0)
        message(FATAL_ERROR "ok3572_c: mkmalifw.sh refused ${MALI_CSFFW}:\n${_ok3572_fw_out}")
      endif()
      set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${MALI_CSFFW}")
      message(STATUS "ok3572_c: CSF firmware header made from ${MALI_CSFFW}")
    elseif(EXISTS "${_ok3572_drv}/src/fw/mali_csffw_blob.h")
      configure_file("${_ok3572_drv}/src/fw/mali_csffw_blob.h" "${_ok3572_fw_h}" COPYONLY)
      message(STATUS "ok3572_c: CSF firmware header copied from driver/src/fw/mali_csffw_blob.h")
    else()
      message(FATAL_ERROR
        "ok3572_c: no Mali CSF firmware: name the file in MALI_CSFFW "
        "(`tools/cts/deps-env.sh --build MALI_CSFFW` fetches the pinned one and "
        "`tools/cts/deps-env.sh` prints its path), or make driver/src/fw/mali_csffw_blob.h "
        "with driver/tools/mkmalifw.sh")
    endif()
    zephyr_include_directories("${_ok3572_fw_dir}")
    # The GPU's bring-up runs on the main thread and its Rust frames are
    # large: the stack must hold the image's deepest direct call path
    # (common/check_main_stack.py, its own cases first), as on the NanoPC-T6.
    set_property(GLOBAL APPEND PROPERTY extra_post_build_commands
      COMMAND ${PYTHON_EXECUTABLE}
              ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py --selftest
      COMMAND ${PYTHON_EXECUTABLE}
              ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py
              ${CMAKE_NM} ${CMAKE_OBJDUMP}
              ${ZEPHYR_BINARY_DIR}/${KERNEL_ELF_NAME})
  endif()
  if(CONFIG_YAKOGL_GPU_MALI)
    get_filename_component(_ok3572_repo "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
    zephyr_library_sources(ok3572_c/ok3572_c_mali.c)
    zephyr_library_include_directories("${_ok3572_repo}/src/osal")
  endif()
  # WDT0's arming must be ours in the linked image and call nothing with the
  # MMU off (ok3572_c/check_early_hooks.cmake).
  set_property(GLOBAL APPEND PROPERTY extra_post_build_commands
    COMMAND ${CMAKE_COMMAND} -DNM=${CMAKE_NM} -DOBJDUMP=${CMAKE_OBJDUMP}
            -DELF=${ZEPHYR_BINARY_DIR}/${KERNEL_ELF_NAME}
            -P ${CMAKE_CURRENT_SOURCE_DIR}/ok3572_c/check_early_hooks.cmake)
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The Orange Pi Zero 2W glue (orangepi_zero2w/orangepi_zero2w.c: the SoC
# watchdog over soc::h618 of the yakogl-drivers crate, armed at PRE_KERNEL_1,
# the PSCI end): every image for the board (orangepi_zero2w/Kconfig).
if(CONFIG_YAKOGL_ORANGEPI_ZERO2W)
  zephyr_library_named(yakogl_board_orangepi_zero2w)
  zephyr_library_sources(orangepi_zero2w/orangepi_zero2w.c)
  zephyr_library_sources_ifdef(CONFIG_YAKOGL_ORANGEPI_ZERO2W_NOUA
    orangepi_zero2w/noua.c orangepi_zero2w/ramlog.c)
  add_dependencies(yakogl_board_orangepi_zero2w yakogl_drivers_rust)
  zephyr_include_directories(orangepi_zero2w)
  if(CONFIG_YAKOGL_GPU_MALI)
    # A GL image: the OSAL's board half. The shader compiler runs on the main
    # thread, whose stack must hold the image's deepest direct call path
    # (common/check_main_stack.py, its own cases first).
    get_filename_component(_opi_repo "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
    zephyr_library_sources(orangepi_zero2w/orangepi_zero2w_mali.c)
    zephyr_library_sources_ifdef(CONFIG_YAKOGL_BOARD_ORANGEPI_ZERO2W
      orangepi_zero2w/board_orangepi_zero2w.c)
    zephyr_library_include_directories("${_opi_repo}/src/osal")
    set_property(GLOBAL APPEND PROPERTY extra_post_build_commands
      COMMAND ${PYTHON_EXECUTABLE}
              ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py --selftest
      COMMAND ${PYTHON_EXECUTABLE}
              ${CMAKE_CURRENT_SOURCE_DIR}/common/check_main_stack.py
              ${CMAKE_NM} ${CMAKE_OBJDUMP}
              ${ZEPHYR_BINARY_DIR}/${KERNEL_ELF_NAME})
  endif()
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The STM32MP257F-DK's A35 board layer core (stm32mp2/stm32mp2.c): every image
# for the board (stm32mp2/Kconfig).
add_subdirectory_ifdef(CONFIG_YAKOGL_STM32MP2 stm32mp2)

# The Verdin iMX95's A55 glue (verdin_imx95/verdin_imx95.c: the PSCI reset, the
# lifetime timer; verdin_imx95_wdog.c: WDOG3 over ip::wdog32 of the
# yakogl-drivers crate), its board layer (the windows, and the screen: the
# X12 LVDS display, verdin_imx95_lvds.c, by default, or the X4 DSI display,
# verdin_imx95_display.c; the record in the BBNSM GPRs: verdin_imx95_record.c),
# the raw SCMI channel (verdin_imx95_scmi.c), and in
# a Mali image the OSAL's board half (verdin_imx95_mali.c: the GPU's power-on
# over SCMI and its bring-up, yd_imx95_osal_up, with the CSF firmware
# driver/src/fw/mali_csffw_blob.h embedded, made by driver/tools/mkmalifw.sh,
# never committed): every image for the board (verdin_imx95/Kconfig).
if(CONFIG_YAKOGL_VERDIN_IMX95)
  zephyr_library_named(yakogl_board_verdin_imx95)
  zephyr_library_sources(verdin_imx95/verdin_imx95.c verdin_imx95/verdin_imx95_wdog.c)
  add_dependencies(yakogl_board_verdin_imx95 yakogl_drivers_rust)
  zephyr_library_sources_ifdef(CONFIG_YAKOGL_BOARD_VERDIN_IMX95 verdin_imx95/board_verdin_imx95.c)
  zephyr_include_directories(verdin_imx95)
  if(CONFIG_YAKOGL_GPU_MALI OR CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY OR
     CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM OR CONFIG_YAKOGL_VERDIN_IMX95_SCMI)
    # the one raw SCMI channel of the GPU's power-on, the display's, the
    # record's BBM GPR writes (and of the probes, tools/probes/verdin_imx95)
    zephyr_library_sources(verdin_imx95/verdin_imx95_scmi.c)
  endif()
  # the record sink: the board layer's last record in the BBNSM GPR4..7
  zephyr_library_sources_ifdef(CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM
    verdin_imx95/verdin_imx95_record.c)
  if(CONFIG_YAKOGL_GPU_MALI)
    get_filename_component(_vi95_repo "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
    zephyr_library_sources(verdin_imx95/verdin_imx95_mali.c)
    zephyr_library_include_directories("${_vi95_repo}/src/osal" "${_vi95_repo}/driver/src")
  endif()
  if(CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY)
    get_filename_component(_vi95_drv "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
    zephyr_library_sources_ifdef(CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS verdin_imx95/verdin_imx95_lvds.c)
    zephyr_library_sources_ifdef(CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X4_DSI verdin_imx95/verdin_imx95_display.c)
    zephyr_library_include_directories("${_vi95_drv}/include")
  endif()
  # tools/check.sh builds the board's images with -DYAKOGL_WERROR=ON.
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The Raspberry Pi 5's PM watchdog alone (rpi4/rpi_wdog.c, the SoC a parameter).
if(CONFIG_YAKOGL_RPI5_WDOG)
  zephyr_library_named(yakogl_board_rpi5_wdog)
  zephyr_library_sources(rpi4/rpi_wdog.c)
  zephyr_library_include_directories(rpi4)
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The Raspberry Pi 5's property mailbox (rpi4/rpi_mbox.c, the SoC a parameter):
# the firmware clock 5 and the clock reads, polling, for the probes.
if(CONFIG_YAKOGL_RPI5_MBOX)
  zephyr_library_named(yakogl_board_rpi5_mbox)
  zephyr_library_sources(rpi4/rpi_mbox.c)
  zephyr_library_include_directories(rpi4)
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The Raspberry Pi 5's screen (rpi5/board_rpi5.c over the Pi 4's rpi4/rpi_mbox.c
# and rpi4/fbcon.c, the SoC a parameter; the decisions from the yakogl-drivers
# crate). YAKOGL_BOARD_RPI5 selects YAKOGL_RPI5_MBOX, whose library carries
# rpi_mbox.c: this one carries the screen and fbcon.
if(CONFIG_YAKOGL_BOARD_RPI5)
  zephyr_library_named(yakogl_board_rpi5)
  zephyr_library_sources(rpi5/board_rpi5.c rpi4/fbcon.c)
  zephyr_library_include_directories(rpi5 rpi4)
  if(TARGET yakogl_drivers_rust)
    add_dependencies(yakogl_board_rpi5 yakogl_drivers_rust)
  endif()
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

# The record writer (common/record.c over the Rust rules): for the board
# layer, and for the i.MX8MP's gc_result.c, which is its sink.
if(CONFIG_YAKOGL_BOARD OR CONFIG_GC_COMMON_RESULT_SNVS)
  zephyr_library_named(yakogl_board_record)
  zephyr_library_sources(common/record.c)
  if(TARGET yakogl_drivers_rust)
    add_dependencies(yakogl_board_record yakogl_drivers_rust)
  endif()
endif()

# The opt-in printk RAM ring (common/ramlog.c, CONFIG_YAKOGL_RAMLOG).
if(CONFIG_YAKOGL_RAMLOG)
  zephyr_library_named(yakogl_board_ramlog)
  zephyr_library_sources(common/ramlog.c)
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()
endif()

if(CONFIG_YAKOGL_BOARD)
  zephyr_library_named(yakogl_board)
  zephyr_library_sources(common/board.c common/sample_glue.c)

  # The build identity sample_glue.c prints first (sample.cmake does the same
  # for the samples that are not on the board layer yet).
  get_filename_component(_yb_repo "${CMAKE_CURRENT_SOURCE_DIR}/../../../.." ABSOLUTE)
  execute_process(COMMAND git -C "${_yb_repo}" describe --always --dirty
    OUTPUT_VARIABLE _yb_tree OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET RESULT_VARIABLE _yb_rc)
  if(NOT _yb_rc EQUAL 0 OR _yb_tree STREQUAL "")
    set(_yb_tree "unknown")
  endif()
  set(_yb_table "none")
  if(EXISTS "${_yb_repo}/tests/reference/blobs.rs")
    file(SHA256 "${_yb_repo}/tests/reference/blobs.rs" _yb_sha)
    string(SUBSTRING "${_yb_sha}" 0 8 _yb_table)
  endif()
  zephyr_library_compile_definitions(YAKOGL_SAMPLE_TREE="${_yb_tree}" YAKOGL_SAMPLE_TABLE="${_yb_table}")

  if(CONFIG_YAKOGL_BOARD_AM62P)
    zephyr_library_sources(am62p/board_am62p.c)
    zephyr_library_sources_ifdef(CONFIG_YAKOGL_SAMPLE_DISPLAY_DUMP am62p/display_dump.c)
  elseif(CONFIG_YAKOGL_BOARD_OK3572_C)
    zephyr_library_sources(ok3572_c/board_ok3572_c.c)
    zephyr_library_include_directories(ok3572_c "${_yb_repo}/src/osal")
  elseif(CONFIG_YAKOGL_BOARD_IMX8MP OR CONFIG_YAKOGL_BOARD_IMX8MN)
    # the i.MX 8M Nano: the same file, its screen in imx8mn/ and only with the
    # option (no YAKOGL_DRV_DISPLAY_IMX8MP)
    zephyr_library_sources(imx8mp/board_imx8mp.c)
    if(CONFIG_YAKOGL_BOARD_IMX8MN_SCREEN)
      zephyr_library_sources(imx8mn/screen_imx8mn.c imx8mn/display_imx8mn.c)
      zephyr_library_include_directories(imx8mn)
    endif()
  elseif(CONFIG_YAKOGL_BOARD_RPI4)
    zephyr_library_sources(rpi4/board_rpi4.c rpi4/rpi_mbox.c rpi4/fbcon.c rpi4/rpi_wdog.c)
    zephyr_library_include_directories(rpi4 "${_yb_repo}/src/osal")
  elseif(CONFIG_SOC_BCM2712)
    # The Raspberry Pi 5 (the glmark2 image): no screen yet (bcm2712/), the
    # PM watchdog and the mailbox from the Pi 4's sources with the SoC a
    # parameter. An image that sets YAKOGL_RPI5_WDOG / YAKOGL_RPI5_MBOX
    # (gl_test, the probes) links them from their own libraries already.
    zephyr_library_sources(bcm2712/board_bcm2712.c)
    if(NOT CONFIG_YAKOGL_RPI5_WDOG)
      zephyr_library_sources(rpi4/rpi_wdog.c)
    endif()
    if(NOT CONFIG_YAKOGL_RPI5_MBOX)
      zephyr_library_sources(rpi4/rpi_mbox.c)
    endif()
    zephyr_library_include_directories(rpi4 "${_yb_repo}/src/osal")
  endif()
endif()
