# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mn_display800: the i.MX 8M Nano EVK's HDMI output with the 800x800
# reference picture (README.md). For imx8m_nano_evk/mimx8mn6/a53 only:
#
#   west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d build/imx8mn_display800 \
#     yakogl/driver/samples/imx8mn_display800
#
# The display chain is the yakogl-drivers crate's soc::imx8mn::display,
# built here as libyakogl_drivers.a with the feature imx8mn alone (the
# driver module's own archive is built only for images whose drivers select
# it, and none of them names imx8mn yet).
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the board).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../.." ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(imx8mn_display800)

if(NOT CONFIG_BOARD_IMX8M_NANO_EVK)
  message(FATAL_ERROR "imx8mn_display800: for imx8m_nano_evk/mimx8mn6/a53 only, not ${BOARD}")
endif()

# The picture and its reference.ppm are samples/imx8mn_pattern's; the register
# mapping, the I2C2 pads and the crate's services are the board layer's.
set(_imx8mn_board "${PVR_REPO}/zephyr/lib/board/imx8mn")
target_sources(app PRIVATE src/main.c src/frame.c ../imx8mn_pattern/pattern.c
  "${_imx8mn_board}/display_imx8mn.c")
target_include_directories(app PRIVATE "${PVR_REPO}/rust/include" ../imx8mn_pattern "${_imx8mn_board}")

if(NOT YAKOGL_DIR)
  set(YAKOGL_DIR "${PVR_REPO}/..")
endif()
include("${YAKOGL_DIR}/capi/yakogl_capi.cmake")
set(_yd_archive "${CMAKE_CURRENT_BINARY_DIR}/libyakogl_drivers.a")
yakogl_add_rust_archive(
  CRATE yakogl-drivers
  MANIFEST "${PVR_REPO}/rust/Cargo.toml"
  LIB_NAME yakogl_drivers
  FEATURES imx8mn
  TARGET aarch64-unknown-none-softfloat
  RUSTUP_TOOLCHAIN "${YAKOGL_RUSTUP_TOOLCHAIN}"
  CARGO_TARGET_DIR "${CMAKE_CURRENT_BINARY_DIR}/cargo-drivers"
  OUTPUT "${_yd_archive}"
  TARGET_NAME imx8mn_display800_rust)
add_library(imx8mn_display800_rust_lib STATIC IMPORTED GLOBAL)
set_target_properties(imx8mn_display800_rust_lib PROPERTIES IMPORTED_LOCATION "${_yd_archive}")
add_dependencies(imx8mn_display800_rust_lib imx8mn_display800_rust)
add_dependencies(app imx8mn_display800_rust)
target_link_libraries(app PRIVATE imx8mn_display800_rust_lib)

# Zero warnings in our C files (-DYAKOGL_WERROR=ON, as the gate's images).
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
