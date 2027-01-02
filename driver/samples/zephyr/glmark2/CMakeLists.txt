# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# glmark2: glmark2-es2 (Linaro's OpenGL ES 2.0 benchmark) as a Zephyr image on
# the board layer, one source for the Verdin AM62P, the Verdin iMX8M Plus, the
# Raspberry Pi 4 and the NanoPC-T6 (driver/docs/glmark2.md).
#
#   -DGLMARK2_SRC=<glmark2 checkout at GLMARK2_COMMIT>
#
# glmark2 is GPL-3.0-or-later (its libmatrix is MIT). It is never vendored or
# committed here: its sources are compiled by path from the fetched tree. The
# one file this port changes, libmatrix/util.cc (MIT), is copied into the
# build directory and patched there (patches/). Everything else of upstream
# is compiled unchanged, including CanvasGeneric, GLStateEGL, the glad
# loaders and the bundled libpng / zlib / libjpeg-turbo. Ours: the native
# state over the board layer and the run (src/main.cpp), the dlopen/dlsym
# shim over eglGetProcAddress and the data-file lookup (src/platform.c).
cmake_minimum_required(VERSION 3.20.0)

get_filename_component(PVR_REPO "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
include("${CMAKE_CURRENT_SOURCE_DIR}/../common/yakogl_dir.cmake")

# The STM32MP257F-DK's A35 takes the board layer's own app.conf (the Vivante
# driver, OP-TEE's watchdog, no hold), as gl_test, gc_fence and gc_clear do;
# boards/stm32mp257f_dk_stm32mp257fxx_a35.conf and .overlay add glmark2's own
# needs. Zephyr merges EXTRA_CONF_FILE after the board's .conf, so app.conf
# (HOLD_S=0) wins over prj.conf's.
if(NOT BOARD AND DEFINED ENV{BOARD})
  set(BOARD "$ENV{BOARD}")
endif()
if(BOARD MATCHES "^stm32mp257f_dk")
  set(EXTRA_CONF_FILE "${PVR_REPO}/zephyr/lib/board/stm32mp2/app.conf" ${EXTRA_CONF_FILE})
endif()
# The NanoPC-T6 takes its board layer's app.conf the same way (the Mali back
# end, the console, the MMU's tables), as the examples do
# (examples/zephyr.cmake); boards/nanopc_t6.conf adds glmark2's own needs.
if(BOARD MATCHES "^nanopc_t6")
  set(EXTRA_CONF_FILE "${PVR_REPO}/zephyr/lib/board/nanopc_t6/app.conf" ${EXTRA_CONF_FILE})
endif()
# The Verdin iMX95 takes its board layer's app.conf and app.overlay the same
# way (the Mali back end, the LVDS panel's node, the console, the MMU's
# tables). Zephyr merges boards/<board>.conf before every EXTRA_CONF_FILE, so
# app.conf's carve-out (32 MiB and the windows) would win over glmark2's: the
# board's .conf follows app.conf in the list too, and wins.
if(BOARD MATCHES "^verdin_imx95(/|$)")
  set(EXTRA_CONF_FILE
    "${PVR_REPO}/zephyr/lib/board/verdin_imx95/app.conf"
    "${CMAKE_CURRENT_SOURCE_DIR}/boards/verdin_imx95_mimx9596_a55.conf"
    ${EXTRA_CONF_FILE})
  list(APPEND EXTRA_DTC_OVERLAY_FILE "${PVR_REPO}/zephyr/lib/board/verdin_imx95/app.overlay")
endif()

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(glmark2_zephyr)

# ---------------------------------------------------------------------------
# The upstream tree, at the pinned commit and unmodified.
# ---------------------------------------------------------------------------
set(GLMARK2_COMMIT 22c527cb0556f3a1ac4445aaa52cc532760928d5)
set(GLMARK2_VERSION "2023.01") # meson.build project version at that commit
if(NOT GLMARK2_SRC AND DEFINED ENV{GLMARK2_SRC})
  set(GLMARK2_SRC "$ENV{GLMARK2_SRC}")
endif()
if(NOT GLMARK2_SRC OR NOT EXISTS "${GLMARK2_SRC}/src/default-benchmarks.h")
  message(FATAL_ERROR
    "glmark2: GLMARK2_SRC='${GLMARK2_SRC}' is not a glmark2 checkout. Fetch it:\n"
    "  git clone https://github.com/glmark2/glmark2 <dir> && git -C <dir> checkout ${GLMARK2_COMMIT}\n"
    "and pass -DGLMARK2_SRC=<dir>.")
endif()
execute_process(COMMAND git -C "${GLMARK2_SRC}" rev-parse HEAD
  OUTPUT_VARIABLE _gm_head OUTPUT_STRIP_TRAILING_WHITESPACE
  ERROR_QUIET RESULT_VARIABLE _gm_rc)
if(NOT _gm_rc EQUAL 0)
  set(_gm_head "unknown")
endif()
execute_process(COMMAND git -C "${GLMARK2_SRC}" status --porcelain --untracked-files=no
  OUTPUT_VARIABLE _gm_dirty OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
if(NOT _gm_head STREQUAL GLMARK2_COMMIT OR NOT _gm_dirty STREQUAL "")
  # A score names the code that produced it: another commit, or a modified
  # tree, is not the pinned glmark2.
  message(FATAL_ERROR
    "glmark2: ${GLMARK2_SRC} is at '${_gm_head}' (local changes: '${_gm_dirty}'), "
    "not the pinned ${GLMARK2_COMMIT} without local changes.")
endif()
set(GM "${GLMARK2_SRC}/src")
set(GM_DATA "${GLMARK2_SRC}/data")
set(GM_BUILD "${CMAKE_CURRENT_BINARY_DIR}/glmark2")
message(STATUS "glmark2: upstream ${GLMARK2_COMMIT} (${GLMARK2_VERSION}) from ${GLMARK2_SRC}")

include("${CMAKE_CURRENT_SOURCE_DIR}/../common/sample.cmake")

# ---------------------------------------------------------------------------
# libmatrix/util.cc: copied and patched (Zephyr: the data files come from the
# image, the way upstream's ANDROID arm takes them from the APK's assets).
# ---------------------------------------------------------------------------
set(_util_patch "${CMAKE_CURRENT_SOURCE_DIR}/patches/libmatrix-util-zephyr.patch")
set(_util_cc "${GM_BUILD}/src/libmatrix/util.cc")
find_program(PATCH patch REQUIRED)
add_custom_command(OUTPUT "${_util_cc}"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${GM_BUILD}/src/libmatrix"
  COMMAND ${CMAKE_COMMAND} -E copy "${GM}/libmatrix/util.cc" "${_util_cc}"
  COMMAND ${PATCH} --batch --forward -p1 -d "${GM_BUILD}" -i "${_util_patch}"
  DEPENDS "${GM}/libmatrix/util.cc" "${_util_patch}"
  COMMENT "glmark2: patching libmatrix/util.cc for Zephyr")

# ---------------------------------------------------------------------------
# The data files (data/shaders, data/models, data/textures), linked in as
# they are and decoded on the board by upstream's own readers. One .S with an
# .incbin per file and a table of {name, data, size}; the names are the paths
# glmark2 asks for under GLMARK_DATA_PATH ("/glmark2").
# ---------------------------------------------------------------------------
file(GLOB_RECURSE _gm_data_files RELATIVE "${GM_DATA}" CONFIGURE_DEPENDS
     "${GM_DATA}/shaders/*" "${GM_DATA}/models/*" "${GM_DATA}/textures/*")
list(SORT _gm_data_files)
set(_asm "/* generated by glmark2/CMakeLists.txt: the glmark2 data files */\n")
string(APPEND _asm "\t.section .rodata.glmark2_data, \"a\"\n")
set(_names "\t.section .rodata.glmark2_names, \"a\"\n")
set(_tab "\t.section .rodata.glmark2_table, \"a\"\n\t.balign 8\n")
string(APPEND _tab "\t.global glmark2_asset_table\nglmark2_asset_table:\n")
set(_i 0)
set(_bytes 0)
set(_deps)
foreach(f ${_gm_data_files})
  file(SIZE "${GM_DATA}/${f}" _sz)
  math(EXPR _bytes "${_bytes} + ${_sz}")
  list(APPEND _deps "${GM_DATA}/${f}")
  string(APPEND _asm "\t.balign 16\n.Ld${_i}:\n\t.incbin \"${GM_DATA}/${f}\"\n.Ld${_i}_end:\n")
  string(APPEND _names ".Ln${_i}:\n\t.asciz \"/glmark2/${f}\"\n")
  string(APPEND _tab "\t.quad .Ln${_i}, .Ld${_i}, .Ld${_i}_end - .Ld${_i}\n")
  math(EXPR _i "${_i} + 1")
endforeach()
string(APPEND _tab "\t.global glmark2_asset_table_count\n\t.balign 8\n")
string(APPEND _tab "glmark2_asset_table_count:\n\t.quad ${_i}\n")
set(_assets_s "${CMAKE_CURRENT_BINARY_DIR}/glmark2_assets.S")
file(CONFIGURE OUTPUT "${_assets_s}" CONTENT "${_asm}${_names}${_tab}")
set_source_files_properties("${_assets_s}" PROPERTIES OBJECT_DEPENDS "${_deps}")
message(STATUS "glmark2: ${_i} data files, ${_bytes} bytes linked in")

# ---------------------------------------------------------------------------
# Upstream's sources: src/meson.build's common_sources, the GLESv2 glad
# loader and the EGL state (the glmark2-es2 flavours), unchanged.
# ---------------------------------------------------------------------------
set(_gm_cxx
  benchmark-collection.cpp benchmark.cpp canvas-generic.cpp gl-headers.cpp
  gl-visual-config.cpp image-reader.cpp
  libmatrix/log.cc libmatrix/mat.cc libmatrix/program.cc libmatrix/shader-source.cc
  main-loop.cpp mesh.cpp model.cpp options.cpp results-file.cpp
  scene-buffer.cpp scene-build.cpp scene-bump.cpp scene-clear.cpp scene-conditionals.cpp
  scene.cpp scene-default-options.cpp scene-desktop.cpp scene-effect-2d.cpp
  scene-function.cpp scene-grid.cpp
  scene-ideas/a.cc scene-ideas.cpp scene-ideas/d.cc scene-ideas/e.cc scene-ideas/i.cc
  scene-ideas/lamp.cc scene-ideas/logo.cc scene-ideas/m.cc scene-ideas/n.cc
  scene-ideas/o.cc scene-ideas/s.cc scene-ideas/splines.cc scene-ideas/table.cc
  scene-ideas/t.cc
  scene-jellyfish.cpp scene-loop.cpp scene-pulsar.cpp scene-refract.cpp
  scene-shading.cpp scene-shadow.cpp
  scene-terrain/base-renderer.cpp scene-terrain/blur-renderer.cpp
  scene-terrain/copy-renderer.cpp scene-terrain.cpp scene-terrain/luminance-renderer.cpp
  scene-terrain/normal-from-height-renderer.cpp scene-terrain/overlay-renderer.cpp
  scene-terrain/renderer-chain.cpp scene-terrain/simplex-noise-renderer.cpp
  scene-terrain/terrain-renderer.cpp scene-terrain/texture-renderer.cpp
  scene-texture.cpp shared-library.cpp text-renderer.cpp texture.cpp
  gl-state-egl.cpp)
list(TRANSFORM _gm_cxx PREPEND "${GM}/")
set(_gm_glad "${GM}/glad/src/gles2.c" "${GM}/glad/src/egl.c")

# The bundled image libraries (src/{zlib,libpng,libjpeg-turbo}/meson.build).
set(_zlib adler32.c compress.c crc32.c deflate.c gzclose.c gzlib.c gzread.c gzwrite.c
  infback.c inffast.c inflate.c inftrees.c trees.c uncompr.c zutil.c)
list(TRANSFORM _zlib PREPEND "${GM}/zlib/")
set(_png png.c pngerror.c pnggccrd.c pngget.c pngmem.c pngpread.c pngread.c pngrio.c
  pngrtran.c pngrutil.c pngset.c pngtrans.c pngvcrd.c pngwio.c pngwrite.c pngwtran.c
  pngwutil.c)
list(TRANSFORM _png PREPEND "${GM}/libpng/")
set(_jpeg jcapimin.c jcapistd.c jccoefct.c jccolor.c jcdctmgr.c jchuff.c jcinit.c
  jcmainct.c jcmarker.c jcmaster.c jcomapi.c jcparam.c jcphuff.c jcprepct.c jcsample.c
  jdapimin.c jdapistd.c jdatadst.c jdatasrc.c jdcoefct.c jdcolor.c jddctmgr.c jdhuff.c
  jdinput.c jdmainct.c jdmarker.c jdmaster.c jdmerge.c jdphuff.c jdpostct.c jdsample.c
  jerror.c jfdctflt.c jfdctfst.c jfdctint.c jidctflt.c jidctfst.c jidctint.c jidctred.c
  jmemmgr.c jmemnobs.c jquant1.c jquant2.c jsimd_none.c jutils.c)
list(TRANSFORM _jpeg PREPEND "${GM}/libjpeg-turbo/")

# Upstream's code is built in static libraries of its own, with upstream's
# warnings (-w: not our warning set), and with the kernel's flags and headers
# through zephyr_interface: Zephyr's way for libraries of an application
# (zephyr_library() is for modules). The app links them; the linker pulls in
# what main.cpp references (SceneCollection registers every scene).
foreach(lib zlib png jpeg)
  add_library(glmark2_${lib} STATIC ${_${lib}})
  target_include_directories(glmark2_${lib} PRIVATE
    "${GM}/zlib" "${GM}/libpng" "${GM}/libjpeg-turbo")
  target_compile_options(glmark2_${lib} PRIVATE -w)
  target_link_libraries(glmark2_${lib} PUBLIC zephyr_interface)
  # kernel.h includes generated headers (heap_constants.h, ...)
  add_dependencies(glmark2_${lib} zephyr_generated_headers)
endforeach()
# zlib's gz* file functions use read/write/lseek/close: zlib's own configure
# defines Z_HAVE_UNISTD_H on a POSIX system.
target_compile_definitions(glmark2_zlib PRIVATE Z_HAVE_UNISTD_H)
target_compile_definitions(glmark2_png PRIVATE Z_HAVE_UNISTD_H)

add_library(glmark2_upstream STATIC ${_gm_cxx} ${_gm_glad} "${_util_cc}")
# YakoGL's include/ first: glad's EGL header takes <EGL/eglplatform.h> and
# <KHR/khrplatform.h> from there, so EGLNativeWindowType is YakoGL's
# struct gles_native_window * (glad's own eglplatform.h has no Zephyr arm).
# include/ holds the getopt.h, unistd.h and dlfcn.h glmark2 expects of a
# POSIX system (each says why).
target_include_directories(glmark2_upstream BEFORE PRIVATE
  "${YAKOGL_DIR}/include"
  "${GM}/glad/include" "${GM}" "${GM}/libmatrix" "${GM}/scene-ideas" "${GM}/scene-terrain"
  "${GM}/libpng" "${GM}/zlib" "${GM}/libjpeg-turbo"
  "${CMAKE_CURRENT_SOURCE_DIR}/include")
# _GNU_SOURCE: what g++ predefines on Linux, where glmark2 is built. Zephyr's
# POSIX layer sets _POSIX_C_SOURCE=200809L, which alone hides picolibc's XSI
# and BSD names (M_PI, used by the scenes).
target_compile_definitions(glmark2_upstream PRIVATE _GNU_SOURCE
  GLMARK2_USE_GLESv2 GLMARK2_USE_EGL USE_EXCEPTIONS
  GLMARK_VERSION="${GLMARK2_VERSION}" GLMARK_DATA_PATH="/glmark2"
  GLMARK2_EXECUTABLE="glmark2-es2")
target_compile_options(glmark2_upstream PRIVATE -w)
target_link_libraries(glmark2_upstream PUBLIC zephyr_interface
  glmark2_png glmark2_jpeg glmark2_zlib)
add_dependencies(glmark2_upstream zephyr_generated_headers)

# ---------------------------------------------------------------------------
# Ours.
# ---------------------------------------------------------------------------
target_sources(app PRIVATE src/main.cpp src/platform.c "${_assets_s}")
target_include_directories(app BEFORE PRIVATE
  "${YAKOGL_DIR}/include" "${CMAKE_CURRENT_SOURCE_DIR}/include"
  "${GM}/glad/include" "${GM}" "${GM}/libmatrix")
# The V3D OSAL's job times (zephyr_v3d.h), for the frame-cost line.
target_include_directories(app PRIVATE "${YAKOGL_DIR}/src/osal")
# The PowerVR backend's options (pvr_backend.h), for
# CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT.
target_include_directories(app PRIVATE "${YAKOGL_DIR}/src/pvr")
# The Vivante backend's kick report (gc_kick_log.h), for
# CONFIG_GLMARK2_KICK_SERIES.
target_include_directories(app PRIVATE "${YAKOGL_DIR}/src/vivante")
target_compile_definitions(app PRIVATE
  GLMARK2_USE_GLESv2 GLMARK2_USE_EGL USE_EXCEPTIONS
  GLMARK2_COMMIT="${GLMARK2_COMMIT}" GLMARK_VERSION="${GLMARK2_VERSION}")
target_link_libraries(app PRIVATE glmark2_upstream)
# One lane-z option a boot. Refused here and not by a Kconfig dependency:
# Zephyr only warns about a value it drops for one, and builds the image.
if(CONFIG_GLMARK2_GC_LANE_Z_MODE_AB AND CONFIG_GLMARK2_GC_LANE_Z_START)
  message(FATAL_ERROR
    "glmark2: CONFIG_GLMARK2_GC_LANE_Z_MODE_START=${CONFIG_GLMARK2_GC_LANE_Z_MODE_START} "
    "and CONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y exclude each other.")
endif()
# The Vivante backend's stream slot count and kick-start invalidations
# (CONFIG_GLMARK2_GC_STREAM_SLOTS, CONFIG_GLMARK2_GC_KICK_INVALIDATE):
# compiled only into an image that changes one.
if(CONFIG_GLMARK2_GC_EXPERIMENT)
  target_sources(app PRIVATE src/gm_gc_experiment.c)
endif()
# The HWPerf drains around one named scene and the switch for the re-ring knob
# (src/gm_hwperf_scene.h): compiled only into an image that asks for one.
if(CONFIG_GLMARK2_HWPERF_SCENE_ASKED OR CONFIG_GLMARK2_PVR_WAIT_RERING OR CONFIG_GLMARK2_REATTACH_SAME_KEEPS)
  target_sources(app PRIVATE src/gm_hwperf_scene.c)
endif()
