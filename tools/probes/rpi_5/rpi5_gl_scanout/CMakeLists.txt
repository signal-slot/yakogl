# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# rpi5_gl_scanout: G2 and G3 of docs/notes/rpi5-gl-scanout.md (V3D 7.1
# frames rendered into our own XBGR8888 HVS6 plane, swapped in at vblank
# between buffers A and B, then the firmware's list restored). The display
# half is rpi5_scanout32's sequence and decision headers, the GPU half
# rpi5_triangle's job and shaders. See README.md.
#
#   west build -p always -b rpi_5 -d build/rpi5_gl_scanout yakogl/tools/probes/rpi_5/rpi5_gl_scanout \
#     -- -DYAKOGL_WERROR=ON [-DRPI5_GL_SCANOUT_FRAME=textured]
cmake_minimum_required(VERSION 3.20.0)

# driver/ is a Zephyr module (the board layer: the watchdog and the mailbox).
get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../../../driver" ABSOLUTE)
list(APPEND ZEPHYR_EXTRA_MODULES "${PVR_REPO}")

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(rpi5_gl_scanout)

get_filename_component(GLS_ROOT "${PVR_REPO}/.." ABSOLUTE)
set(GLS_S32 "${CMAKE_CURRENT_SOURCE_DIR}/../rpi5_scanout32")
set(GLS_TRI "${CMAKE_CURRENT_SOURCE_DIR}/../rpi5_triangle")
set(GLS_TEX "${CMAKE_CURRENT_SOURCE_DIR}/../rpi5_tex")

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE RPI5_GL_SCANOUT_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR RPI5_GL_SCANOUT_BUILD STREQUAL "")
  set(RPI5_GL_SCANOUT_BUILD "unknown")
endif()
message(STATUS "rpi5_gl_scanout build: ${RPI5_GL_SCANOUT_BUILD}")

# Hardware-written words of a plane entry, rpi5_scanout32's knob and rules
# (its README "Hardware-written words"): "<off>:skip|expect" items joined by
# ',', offsets 0..62, at most 4, each once. The default is the one word the
# board showed changing (entry offset 4, the POS3 context word).
set(RPI5_GL_SCANOUT_HW_WORDS "4:skip" CACHE STRING
    "hardware-written plane-entry words, e.g. 4:skip or 4:skip,7:expect (empty: none)")
if(NOT RPI5_GL_SCANOUT_HW_WORDS STREQUAL "")
  if(NOT RPI5_GL_SCANOUT_HW_WORDS MATCHES "^[0-9]+:(skip|expect)(,[0-9]+:(skip|expect))*$")
    message(FATAL_ERROR "RPI5_GL_SCANOUT_HW_WORDS '${RPI5_GL_SCANOUT_HW_WORDS}': "
                        "want <off>:skip|expect[,<off>:skip|expect...]")
  endif()
  string(REPLACE "," ";" hw_items "${RPI5_GL_SCANOUT_HW_WORDS}")
  list(LENGTH hw_items hw_n)
  if(hw_n GREATER 4)
    message(FATAL_ERROR "RPI5_GL_SCANOUT_HW_WORDS: ${hw_n} items, at most 4")
  endif()
  set(hw_seen "")
  foreach(it IN LISTS hw_items)
    string(REGEX REPLACE ":.*" "" hw_off "${it}")
    if(hw_off GREATER 62)
      message(FATAL_ERROR "RPI5_GL_SCANOUT_HW_WORDS: offset ${hw_off} over 62")
    endif()
    math(EXPR hw_off "${hw_off}")
    if(hw_off IN_LIST hw_seen)
      message(FATAL_ERROR "RPI5_GL_SCANOUT_HW_WORDS: offset ${hw_off} twice")
    endif()
    list(APPEND hw_seen ${hw_off})
  endforeach()
endif()
message(STATUS "rpi5_gl_scanout hardware-written words: '${RPI5_GL_SCANOUT_HW_WORDS}'")

# What each frame draws (src/gl_frame.c): "triangle", rpi5_triangle's
# clear-then-triangle with Mesa's shaders (the default, the G4 record's), or
# "textured", rpi5_tex's T1 textured quad (its tex2d program, rpi5_tex's
# src/shaders_ours.h; the driver's v3d_tex71.c records, v3d_tex.c and
# v3d_tiling_mesa.c layout and tiling) over the plane's middle.
set(RPI5_GL_SCANOUT_FRAME "triangle" CACHE STRING "frame contents: triangle or textured")
if(RPI5_GL_SCANOUT_FRAME STREQUAL "triangle")
  set(gls_textured 0)
elseif(RPI5_GL_SCANOUT_FRAME STREQUAL "textured")
  set(gls_textured 1)
else()
  message(FATAL_ERROR "RPI5_GL_SCANOUT_FRAME '${RPI5_GL_SCANOUT_FRAME}': want triangle or textured")
endif()
message(STATUS "rpi5_gl_scanout frame: ${RPI5_GL_SCANOUT_FRAME}")

# The V3D half is built at V3D_CL_VER 71 (the 7.1 struct v3d_triangle_layout,
# rpi5_triangle's probe.cmake) with Mesa's shaders (RPI5_TRI_OURS 0).
target_compile_definitions(app PRIVATE
  RPI5_GL_SCANOUT_BUILD="${RPI5_GL_SCANOUT_BUILD}"
  RPI5_GL_SCANOUT_HW_WORDS="${RPI5_GL_SCANOUT_HW_WORDS}"
  RPI5_TRI_OURS=0
  RPI5_GL_SCANOUT_TEXTURED=${gls_textured})
set(gls_v71
  src/main.c
  src/gl_frame.c
  ${GLS_TRI}/src/shaders.c
  ${PVR_REPO}/src/v3d/v3d_hw.c
  ${PVR_REPO}/src/v3d/v3d_frame.c
  ${PVR_REPO}/src/v3d/v3d_frame71_tri.c)
target_sources(app PRIVATE ${gls_v71})
set_source_files_properties(${gls_v71} PROPERTIES COMPILE_DEFINITIONS V3D_CL_VER=71)
if(gls_textured)
  # rpi5_tex's split: v3d_tex71.c is its own 7.1 unit; v3d_tex.c and
  # v3d_tiling_mesa.c are built at the default 4.2, as rpi5_tex and rpi5_tfu
  # build them (v3d_tex.c's 4.2 record packers need the 4.2 packets)
  target_sources(app PRIVATE
    ${PVR_REPO}/src/v3d/v3d_tex71.c
    ${PVR_REPO}/src/v3d/v3d_tex.c
    ${PVR_REPO}/src/v3d/v3d_tiling_mesa.c)
  target_include_directories(app PRIVATE ${GLS_TEX}/src)
endif()
# rpi_wdog.h and rpi_mbox.h live with the rpi4 board code; the header-only
# decoders in rpi5_scanout (hvs6_dlist.h, ...) have no source of their own;
# swap_check.h and io_filter.h are rpi5_scanout32's, shaders.h rpi5_triangle's.
target_include_directories(app PRIVATE
  src
  ${GLS_S32}/src
  ${GLS_TRI}/src
  ${GLS_ROOT}/tools/v3d/tri-shaders71
  ${GLS_ROOT}/tools/probes/rpi_5/common/tri_check
  ${PVR_REPO}/zephyr/lib/board/rpi4
  ${PVR_REPO}/zephyr/lib/board/rpi5_scanout
  ${PVR_REPO}/src/v3d
  ${PVR_REPO}/src/v3d/generated
  ${GLS_ROOT}/third_party/mesa-26.2.1/src/broadcom
  ${GLS_ROOT}/third_party/mesa-26.2.1/src
  ${GLS_ROOT}/third_party/mesa-26.2.1/include)

# Zero warnings in our C files (-DYAKOGL_WERROR=ON, the "zephyr" rows).
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
