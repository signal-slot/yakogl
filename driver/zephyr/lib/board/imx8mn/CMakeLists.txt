# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# The i.MX 8M Nano's GPU power-up for the Vivante driver (gc_power_imx8mn.c:
# gc_board_power_on over the crate's yd_gc_power_on_imx8mn). Added by
# ../CMakeLists.txt with CONFIG_YAKOGL_IMX8MN_GPU_POWER (Kconfig here); the
# crate is built with the features imx8mn, imx8mp and vivante for it
# (driver/zephyr/CMakeLists.txt).
zephyr_library_named(yakogl_board_imx8mn)
zephyr_library_sources(gc_power_imx8mn.c)
zephyr_library_include_directories("${YAKOGL_DRIVERS_CRATE_DIR}/include")
# The crate's archive after this library on the link line, as for the
# Vivante driver library.
target_link_libraries(yakogl_board_imx8mn PUBLIC yakogl_drivers_rust_lib)
add_dependencies(yakogl_board_imx8mn yakogl_drivers_rust)
if(YAKOGL_WERROR)
  zephyr_library_compile_options(-Werror)
endif()
