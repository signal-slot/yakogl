# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# yakogl/CMakeLists.txt
#
# Builds libyakogl.a for host / Linux / generic cross targets: the Rust
# archive (capi/: the yakogl crate + panic handler, post-processed by
# capi/assemble.cmake) plus the C parts that stay C: the selected OSAL
# (src/osal/<platform>.c), the ABI/FFI layout checks, the driver's OS-free
# command generators the PowerVR backend calls through FFI, and on hosted
# targets the EH personality forwarder (capi/eh_personality.c). Apps compile
# against <GLES2/gl2.h> and link target GLES2.
#
# The Zephyr build does NOT use this file - it uses zephyr/ (a Zephyr module).
# The bare-metal build has a plain Makefile (baremetal.mk).
#
# Options (see also capi/yakogl_capi.cmake for the cargo ones):
#   -DYAKOGL_OSAL=zephyr|baremetal|linux  (default: linux)
#   -DYAKOGL_GPU=powervr|vivante|v3d|v3d71 (default: powervr; v3d: OSAL linux
#                                          only, the host model of the Pi 4;
#                                          v3d71: the same model with the Pi 5's
#                                          7.1 table, cargo gpu-v3d71)
#   -DYAKOGL_SHADERC=offline|online|precompiled (default: online; precompiled:
#                                          no compiler, needs YAKOGL_PRECOMPILED_SHADERS)
#   -DYAKOGL_PRECOMPILED_SHADERS=ON|OFF    the precompiled tier in front of the
#                                          compiler (default: OFF, zephyr/Kconfig
#                                          YAKOGL_PRECOMPILED_SHADERS for the cost)
#   -DYAKOGL_PRECOMPILED_APPS="<app>..."   required with the tier on: the `app`
#                                          names this build runs (empty = error)
#   -DYAKOGL_PVR_DRIVER_DIR=<powervr-bxs-am62p/src>
#   -DYAKOGL_SHARED=ON|OFF                 (also build libEGL.so.1 +
#                                           libGLESv2.so.2; default: OFF)
#   -DYAKOGL_RUST_LINKAGE=staticlib|external
#        staticlib (default): GLES2 = libyakogl.a (Rust + C).
#        external: GLES2 = libyakogl_c.a, the C parts only; the application
#        links the yakogl crate into its own Rust staticlib and links that
#        too (README.md, "Linking").
#   -DYAKOGL_RUST_TARGET=<triple>          (default: host; cross builds derive it
#                                           from the C toolchain)
#   -DYAKOGL_RUST_TARGET_CPU=<cpu>         (default: the target's baseline)
#   -DYAKOGL_CARGO_PROFILE=release|dev     (default: release)
#   -DYAKOGL_CARGO=<cargo> -DYAKOGL_RUSTUP_TOOLCHAIN=<name>
#   -DYAKOGL_CARGO_BUILD_STD=AUTO|ON|OFF
#   -DYAKOGL_EH_PERSONALITY=ON|OFF         (external linkage, hosted targets:
#        libyakogl_c.a defines rust_eh_personality, under the name the
#        toolchain's compiler_builtins references, for a no_std Rust
#        staticlib; OFF when that staticlib links std, which has its own)

cmake_minimum_required(VERSION 3.20)
project(YakoGL C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)

set(YAKOGL_OSAL "linux" CACHE STRING "OSAL backend: zephyr|baremetal|linux")
set_property(CACHE YAKOGL_OSAL PROPERTY STRINGS zephyr baremetal linux)
set(YAKOGL_GPU "powervr" CACHE STRING "GPU backend: powervr|vivante|v3d|v3d71 (v3d, v3d71: OSAL linux only)")
set_property(CACHE YAKOGL_GPU PROPERTY STRINGS powervr vivante v3d v3d71)
# The shader back end. `online` (the default) compiles src/shaderc/online/
# in: the in-process compiler, which compiles the shaders an application
# writes as it runs. `offline` links the Mesa reference as the table
# (the crate's `mesa-reference-table`): measurement builds only, to be
# replaced by the table our own compiler precompiles.
set(YAKOGL_SHADERC "online" CACHE STRING "Shader back end: online|offline (offline: the Mesa reference, measurement only)")
set_property(CACHE YAKOGL_SHADERC PROPERTY STRINGS offline online precompiled)
if(NOT YAKOGL_SHADERC MATCHES "^(offline|online|precompiled)$")
  message(FATAL_ERROR "YAKOGL_SHADERC must be offline|online|precompiled (got '${YAKOGL_SHADERC}')")
endif()
# The precompiled tier (the crate's `precompiled-shaders`): the source list
# compiled at build time by yakogl-precompile, looked up before compiling.
# OFF by default, like the Kconfig symbol, for the measured reason written
# there: one app's table is 4,881,999 bytes of .rodata against the compiler's
# 884,201 of text and rodata. An image that turns it on names the apps it
# runs -- the whole list is 14,154,000 bytes on the AM62P gl_test image
# against 2,427,152 with the tier off.
option(YAKOGL_PRECOMPILED_SHADERS "Precompile the source list in front of the compiler" OFF)
set(YAKOGL_PRECOMPILED_APPS "" CACHE STRING "The source list's apps to precompile (required)")
set(_yakogl_precompiled_args "")
if(YAKOGL_PRECOMPILED_SHADERS)
  separate_arguments(_yakogl_apps UNIX_COMMAND "${YAKOGL_PRECOMPILED_APPS}")
  if(NOT _yakogl_apps)
    message(FATAL_ERROR
      "YAKOGL_PRECOMPILED_SHADERS is ON and YAKOGL_PRECOMPILED_APPS is empty: that is the whole "
      "source list, 14,154,000 bytes on the AM62P gl_test image against 2,427,152 with the tier "
      "off. Name the apps this build runs -- the `app` lines of tools/shaders/precompiled.list, "
      "e.g. -DYAKOGL_PRECOMPILED_APPS=\"gl_test_es100\" -- or set YAKOGL_PRECOMPILED_SHADERS=OFF.")
  endif()
  set(_yakogl_precompiled_args PRECOMPILED PRECOMPILED_APPS ${_yakogl_apps})
elseif(YAKOGL_SHADERC STREQUAL "precompiled")
  message(FATAL_ERROR "YAKOGL_SHADERC=precompiled needs YAKOGL_PRECOMPILED_SHADERS=ON")
endif()
if(NOT YAKOGL_GPU MATCHES "^(powervr|vivante|v3d|v3d71)$")
  message(FATAL_ERROR "YAKOGL_GPU must be powervr|vivante|v3d|v3d71 (got '${YAKOGL_GPU}')")
endif()
# The Pi 4's V3D outside Zephyr: only the Linux OSAL's host model of it
# (src/osal/linux.c, "the V3D"); the bare-metal OSAL does not drive one.
# v3d71 (the Pi 5's 7.1 table) is the same host model.
if(YAKOGL_GPU MATCHES "^v3d(71)?$" AND NOT YAKOGL_OSAL STREQUAL "linux")
  message(FATAL_ERROR "YAKOGL_GPU=${YAKOGL_GPU} needs YAKOGL_OSAL=linux here (the board build is zephyr/)")
endif()
set(YAKOGL_RUST_TARGET "" CACHE STRING "Rust target triple (empty: host, or derived from the cross C toolchain)")
set(YAKOGL_RUST_TARGET_CPU "" CACHE STRING "Rust -C target-cpu (empty: the target's default)")
# A conformance build reports OpenGL ES 2.0 rather than ES 3.0 (the crate's
# `report-es2` feature; see Cargo.toml for what changes). ON by default: YakoGL
# reports ES 2.0 until the ES 3.0 work has progressed far enough to make 3.0 the
# default. Qt's RHI (Qt Quick 3D), dEQP-GLES3 and anything else that needs an
# ES 3.0 context configures with -DYAKOGL_REPORT_ES2=OFF.
option(YAKOGL_REPORT_ES2 "report OpenGL ES 2.0 (default) rather than ES 3.0 from glGetString/glGetIntegerv" ON)
# The test knobs (the crate's `test-knobs` feature): the C entry points an
# on-silicon suite sets to run an experiment's arms. OFF in a product build.
option(YAKOGL_TEST_KNOBS "compile in the test knobs (gc_debug_set_msaa and the like); never in a product" OFF)
# ES 3.0 multisample renderbuffers (the crate's `msaa-fbo` feature): 4x
# framebuffers on the back ends that can draw and resolve them. OFF by default.
option(YAKOGL_MSAA_FBO "report GL_MAX_SAMPLES 4 and draw into 4x framebuffers (the crate's msaa-fbo feature)" OFF)
# ES 3.0 float colour targets (the crate's `color-buffer-float` feature): claim
# GL_EXT_color_buffer_float where the back end draws them. OFF by default.
option(YAKOGL_COLOR_BUFFER_FLOAT "claim GL_EXT_color_buffer_float where the back end draws float colour targets (the crate's color-buffer-float feature)" OFF)
# The PowerVR back end's index reuse (the crate's `pvr-vertex-reuse`
# feature): equal vertices of a long non-indexed triangle list get one index
# (src/pvr/vertex_reuse.rs). OFF by default here; a Zephyr build takes the
# driver's Kconfig instead, which is on by default on the AM62P.
option(YAKOGL_PVR_VERTEX_REUSE "let the PowerVR back end draw a non-indexed triangle list that repeats vertices with reused indices (the crate's pvr-vertex-reuse feature)" OFF)
# The PowerVR compiler's shared wait (the crate's `pvr-fetch-gang` feature):
# a long fragment program's independent texture fetches are issued together
# and waited for once (src/shaderc/online/powervr/fetch_gang.rs). OFF by
# default here; a Zephyr build takes the driver's Kconfig instead, which is
# on by default on the AM62P.
option(YAKOGL_PVR_FETCH_GANG "let the PowerVR compiler wait once for a long fragment program's independent texture fetches (the crate's pvr-fetch-gang feature)" OFF)
# The PowerVR back end's hardware instance divisors (the crate's
# `pvr-instance-divisor` feature): the PDS divides per stream (a multiplier
# and a shift) instead of the GL core drawing instance by instance
# (docs/notes/instanceid-per-draw.md, row "P3 (full path)"). OFF by default.
option(YAKOGL_PVR_INSTANCE_DIVISOR "let the PowerVR back end take instance divisors above 1 in hardware (the crate's pvr-instance-divisor feature)" OFF)
# The Mali's shader NIR compile path (docs/notes/mali-shader-nir.md section
# 7.4), read by a Mali archive only. ON by default: the crate's
# `mali-shader-nir` feature; OFF: its `mali-old-walks`, the old walks alone.
option(YAKOGL_MALI_SHADER_NIR "compile a Mali program through the shader NIR path when it takes both stages (ON: the crate's mali-shader-nir feature; OFF: mali-old-walks, the old walks alone)" ON)
# The STM32MP257F's GCNANOULTRA31_VIP2 as the Vivante back end's active profile
# (the crate's `vivante-st` feature, implies gpu-vivante). OFF = the i.MX8MP's.
option(YAKOGL_VIVANTE_ST "build the Vivante back end with the STM32MP257F's profile (the crate's vivante-st feature)" OFF)
# The i.MX 8M Nano's GC7000UL (revision 0x6203) as the Vivante back end's active
# profile (the crate's `vivante-imx8mn` feature, implies gpu-vivante; not with
# YAKOGL_VIVANTE_ST). OFF = the i.MX8MP's.
option(YAKOGL_VIVANTE_IMX8MN "build the Vivante back end with the i.MX 8M Nano's profile (the crate's vivante-imx8mn feature)" OFF)
# The gl_test runner (the crate's `gl-test-runner` feature): the walker of
# driver/tools/pvrlab/gl_test.c, which a build that links that file needs
# (gl_test_run calls it). OFF in a product build.
option(YAKOGL_GL_TEST_RUNNER "compile in the gl_test runner (gl_test_run's walker, for a build that links gl_test.c); never in a product" OFF)
option(YAKOGL_EH_PERSONALITY "external linkage, hosted: define rust_eh_personality in libyakogl_c.a" ON)
include("${CMAKE_CURRENT_SOURCE_DIR}/capi/yakogl_capi.cmake")

set(YAKOGL_DIR "${CMAKE_CURRENT_SOURCE_DIR}")
set(YAKOGL_SRC "${YAKOGL_DIR}/src")

# The shared structs are pinned at their LP64 layout (the crate refuses other
# targets too; this says so before cargo runs).
if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
  message(FATAL_ERROR "YakoGL supports 64-bit (LP64) targets only (this C compiler has ${CMAKE_SIZEOF_VOID_P}-byte pointers)")
endif()

# ---- the driver's command generators (C, shared with the driver's own render
# path). The driver lives in driver/ of this repository, so the default is
# driver/src; another driver tree may be named with YAKOGL_PVR_DRIVER_DIR.
set(YAKOGL_PVR_DRIVER_DIR "${YAKOGL_DIR}/driver/src" CACHE PATH "driver/src (the PowerVR driver sources)")
set(PVR_DRIVER_SRC "${YAKOGL_PVR_DRIVER_DIR}")
if(NOT EXISTS "${PVR_DRIVER_SRC}/pvr_render.h")
  message(FATAL_ERROR "YAKOGL_PVR_DRIVER_DIR=${PVR_DRIVER_SRC} has no pvr_render.h: point it at driver/src")
endif()

# ---- OSAL selection ---------------------------------------------------------
if(YAKOGL_OSAL STREQUAL "zephyr")
  set(YAKOGL_OSAL_DEF "YAKOGL_OSAL_ZEPHYR")
elseif(YAKOGL_OSAL STREQUAL "baremetal")
  set(YAKOGL_OSAL_DEF "YAKOGL_OSAL_BAREMETAL")
elseif(YAKOGL_OSAL STREQUAL "linux")
  set(YAKOGL_OSAL_DEF "YAKOGL_OSAL_LINUX")
else()
  message(FATAL_ERROR "YAKOGL_OSAL must be zephyr|baremetal|linux (got '${YAKOGL_OSAL}')")
endif()

# ---- shared libraries: on by default exactly where they are the point ------
if(NOT DEFINED YAKOGL_SHARED)
  set(YAKOGL_SHARED OFF)
endif()
if(YAKOGL_SHARED AND NOT YAKOGL_RUST_LINKAGE STREQUAL "staticlib")
  message(FATAL_ERROR
    "YAKOGL_SHARED needs YAKOGL_RUST_LINKAGE=staticlib: the shared objects are "
    "linked from the assembled libyakogl.a, which the external linkage does not build.")
endif()

yakogl_rust_target(YAKOGL_RUST_TARGET_RESOLVED)
yakogl_rust_target_is_hosted("${YAKOGL_RUST_TARGET_RESOLVED}" _hosted)

# ---- the C parts --------------------------------------------------------------
# The two *_layout_check.c files have no code: they pin the structs the C
# headers share with the crate (abi_layout_check.c) and the driver structs and
# constants src/pvr/ffi.rs mirrors (ffi_layout_check.c), so drift on either
# side fails this build.
set(_c_sources
    "${YAKOGL_SRC}/osal/${YAKOGL_OSAL}.c"
    "${YAKOGL_SRC}/abi_layout_check.c")
# The PowerVR backend calls the driver's OS-free command generators through
# FFI, and pins their structs; the GC7000 has no such driver and writes its
# own command stream, so a vivante build compiles neither. (The OSALs still
# include the driver's render-service headers, so the path is required
# either way.)
if(YAKOGL_GPU STREQUAL "powervr")
  list(APPEND _c_sources
      "${YAKOGL_SRC}/pvr/ffi_layout_check.c"
      "${PVR_DRIVER_SRC}/pvr_vdm_ppp_gen.c"
      "${PVR_DRIVER_SRC}/pvr_pds_render_gen.c"
      "${PVR_DRIVER_SRC}/pvr_pds_pixel_event_gen.c")
  # The generators are Mesa's PDS generators and csbgen packers
  # (third_party/mesa-26.2.1) called by the driver's sequencing.
  include("${YAKOGL_DIR}/driver/compat/pvr_mesa.cmake")
  list(APPEND _c_sources ${PVR_MESA_SOURCES})
  set(YAKOGL_GPU_DEF "YAKOGL_GPU_POWERVR")
elseif(YAKOGL_GPU STREQUAL "v3d")
  # The V3D: the job builder the backend calls through FFI and what it
  # shares (zephyr/CMakeLists.txt lists the same, with the hardware steps
  # v3d_hw.c, which the Linux OSAL does not call), and the FFI's pins.
  list(APPEND _c_sources
      "${PVR_DRIVER_SRC}/v3d/v3d_job.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tex.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tiling_mesa.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_frame.c"
      "${YAKOGL_SRC}/v3d/ffi_layout_check.c")
  set(YAKOGL_GPU_DEF "YAKOGL_GPU_V3D")
elseif(YAKOGL_GPU STREQUAL "v3d71")
  # The V3D 7.1 (the Pi 5's table, the crate's gpu-v3d71, which implies
  # gpu-v3d) on the Linux OSAL's host model. The 7.1 job builder and the
  # pins of its structs, as zephyr/CMakeLists.txt's CONFIG_YAKOGL_GPU_V3D71
  # arm lists them, at V3D_CL_VER 71 with the frame builder whose tiling and
  # allocation sizes the builder takes (v3d_frame.c, one generation per
  # build: 71 here). The 4.2 builder, the texture layout and Mesa's tiling
  # stay at 42 for what the host OSAL and the crate's 4.2 code reference
  # (linux.c's v3d_job_pack_skip and its TFU model); the 7.1 table does not
  # call the 4.2 builder. No v3d_hw.c: the host model drives no GPU.
  # YAKOGL_GPU_V3D71 tells linux.c to answer the 7.1 queries (the hub
  # identity).
  set(_v3d71_c
      "${PVR_DRIVER_SRC}/v3d/v3d_frame.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_job71.c"
      # The 7.1 texture state and TFU records the 7.1 table calls from Rust
      # (Mesa's tiling is in the list below, one build of it for both).
      "${PVR_DRIVER_SRC}/v3d/v3d_tex71.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tfu71.c"
      "${YAKOGL_SRC}/v3d/ffi71_layout_check.c")
  list(APPEND _c_sources
      "${PVR_DRIVER_SRC}/v3d/v3d_job.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tex.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tiling_mesa.c"
      "${YAKOGL_SRC}/v3d/ffi_layout_check.c"
      ${_v3d71_c})
  set_source_files_properties(${_v3d71_c} PROPERTIES COMPILE_DEFINITIONS "V3D_CL_VER=71")
  set(YAKOGL_GPU_DEF "YAKOGL_GPU_V3D" "YAKOGL_GPU_V3D71")
else()
  set(YAKOGL_GPU_DEF "YAKOGL_GPU_VIVANTE")
endif()
# The C forwarder of rust_eh_personality: a no_std crate's unwind tables name
# it although YakoGL never unwinds (newer nightlies: as the mangled
# `__rustc::rust_eh_personality`), and capi/assemble.cmake renames the Rust
# side's references to yakogl_rust_eh_personality, which the forwarder defines.
if(_hosted
   AND (YAKOGL_RUST_LINKAGE STREQUAL "staticlib" OR YAKOGL_EH_PERSONALITY))
  list(APPEND _c_sources "${YAKOGL_DIR}/capi/eh_personality.c")
endif()

if(YAKOGL_RUST_LINKAGE STREQUAL "staticlib")
  add_library(yakogl_c OBJECT ${_c_sources})
else()
  # libyakogl_c.a: what a Rust application that links the yakogl crate
  # itself needs from this build.
  add_library(yakogl_c STATIC ${_c_sources})
  if(_hosted AND YAKOGL_EH_PERSONALITY)
    # The forwarder takes the name the application's staticlib references:
    # the one the toolchain's precompiled compiler_builtins names. That is
    # `rust_eh_personality`, or on newer nightlies rustc's internal
    # `__rustc::rust_eh_personality`, v0-mangled with a hash that changes
    # with the compiler, so it is read off the rlib (rustc found as
    # capi/yakogl_capi.cmake finds it). No rlib: the plain name.
    set(_eh_name rust_eh_personality)
    set(_eh_env "")
    if(YAKOGL_RUSTUP_TOOLCHAIN)
      list(APPEND _eh_env "RUSTUP_TOOLCHAIN=${YAKOGL_RUSTUP_TOOLCHAIN}")
    endif()
    if(DEFINED ENV{RUSTC})
      set(_eh_rustc "$ENV{RUSTC}")
    else()
      find_program(YAKOGL_RUSTC_FOUND rustc)
      set(_eh_rustc "${YAKOGL_RUSTC_FOUND}")
    endif()
    if(_eh_rustc)
      execute_process(COMMAND ${CMAKE_COMMAND} -E env ${_eh_env} "${_eh_rustc}" --print sysroot
        OUTPUT_VARIABLE _eh_sysroot OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
      set(_eh_triple "${YAKOGL_RUST_TARGET_RESOLVED}")
      if(NOT _eh_triple)
        execute_process(COMMAND ${CMAKE_COMMAND} -E env ${_eh_env} "${_eh_rustc}" -vV
          OUTPUT_VARIABLE _eh_vv ERROR_QUIET)
        if(_eh_vv MATCHES "\nhost: ([^\n]+)")
          set(_eh_triple "${CMAKE_MATCH_1}")
        endif()
      endif()
      file(GLOB _eh_rlib "${_eh_sysroot}/lib/rustlib/${_eh_triple}/lib/libcompiler_builtins-*.rlib")
      if(_eh_sysroot AND _eh_triple AND _eh_rlib)
        # (nm also reports the rlib's metadata member as not an object.)
        execute_process(COMMAND "${CMAKE_NM}" -u ${_eh_rlib} OUTPUT_VARIABLE _eh_undef ERROR_QUIET)
        if(_eh_undef MATCHES "[ \t]U[ \t]+(_R[0-9A-Za-z_]*rust_eh_personality)\n")
          set(_eh_name "${CMAKE_MATCH_1}")
        endif()
      endif()
    endif()
    message(STATUS "YakoGL: libyakogl_c.a defines the EH personality as ${_eh_name}")
    set_source_files_properties("${YAKOGL_DIR}/capi/eh_personality.c" PROPERTIES
      COMPILE_DEFINITIONS "YAKOGL_EH_PERSONALITY=${_eh_name}")
  endif()
endif()
target_include_directories(yakogl_c PRIVATE
    "${YAKOGL_DIR}/include"
    "${YAKOGL_SRC}"
    "${YAKOGL_SRC}/osal"
    "${YAKOGL_SRC}/vivante"   # gc_kick.h: the C view of the Vivante submit descriptor
    "${PVR_DRIVER_SRC}")
if(YAKOGL_GPU STREQUAL "powervr")
  target_include_directories(yakogl_c PRIVATE ${PVR_MESA_INCLUDE_DIRS})
elseif(YAKOGL_GPU MATCHES "^v3d(71)?$")
  # v3d_kick.h, the job builder's headers, and the Mesa packers they use
  # (vendored unmodified, as zephyr/CMakeLists.txt includes them)
  target_include_directories(yakogl_c PRIVATE
      "${YAKOGL_SRC}/v3d"
      "${PVR_DRIVER_SRC}/v3d"
      "${PVR_DRIVER_SRC}/v3d/generated"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/src/broadcom"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/src"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/include")
endif()
# GL_MAX_CONTEXTS and the crate's YAKOGL_MAX_CONTEXTS are the same setting
# (capi/yakogl_capi.cmake passes it to cargo), so the C headers describe the
# pool the Rust actually has. GL_MAX_PROGRAMS and YAKOGL_MAX_PROGRAMS too,
# and GL_MAX_SHADERS and YAKOGL_MAX_SHADERS.
target_compile_definitions(yakogl_c PRIVATE ${YAKOGL_OSAL_DEF} ${YAKOGL_GPU_DEF}
    "GL_MAX_CONTEXTS=${YAKOGL_MAX_CONTEXTS}" "GL_MAX_PROGRAMS=${YAKOGL_MAX_PROGRAMS}"
    "GL_MAX_SHADERS=${YAKOGL_MAX_SHADERS}")
# The shared objects are linked from the same objects as the archive, so those
# objects must be position-independent. (The Rust side already is: the Linux
# targets default to relocation-model=pic.)
if(YAKOGL_SHARED)
  set_target_properties(yakogl_c PROPERTIES POSITION_INDEPENDENT_CODE ON)
endif()

# What applications in the same CMake tree link: target GLES2 (as before).
# No libm: neither the Rust archive nor the C parts call it (the archive's
# own math is in the LTO object; compiler_builtins' libm copies are local).
if(YAKOGL_RUST_LINKAGE STREQUAL "staticlib")
  set(YAKOGL_ARCHIVE "${CMAKE_CURRENT_BINARY_DIR}/libyakogl.a")
  yakogl_add_capi_archive(
    OUTPUT "${YAKOGL_ARCHIVE}"
    OSAL "${YAKOGL_OSAL}"
    GPU "${YAKOGL_GPU}"
    SHADERC "${YAKOGL_SHADERC}"
    ${_yakogl_precompiled_args}
    TARGET_NAME yakogl_archive
    C_OBJECT_LIBRARY yakogl_c)
  add_library(GLES2 STATIC IMPORTED GLOBAL)
  set_target_properties(GLES2 PROPERTIES IMPORTED_LOCATION "${YAKOGL_ARCHIVE}")
  target_include_directories(GLES2 INTERFACE "${YAKOGL_DIR}/include")
  add_dependencies(GLES2 yakogl_archive)
else()
  add_library(GLES2 INTERFACE)
  target_include_directories(GLES2 INTERFACE "${YAKOGL_DIR}/include")
  target_link_libraries(GLES2 INTERFACE yakogl_c)
endif()

# ---- libGLESv2.so.2 + libEGL.so.1 -------------------------------------------
#
# An application (and the Khronos conformance suite) links -lEGL -lGLESv2 and
# expects the usual pair of sonames. There is only one copy of the code: the
# GL core, the EGL implementation, the GPU backend and the OSAL share one
# process-wide state, so they must live in ONE object. That object is
# libGLESv2.so.2, which exports both the gl* and the egl* entry points;
# libEGL.so.1 is a forwarder that carries the soname applications look for and
# depends on libGLESv2.so.2 for the symbols.
#
# Both are linked from the assembled libyakogl.a (--whole-archive), so the
# archive and the shared objects can never drift apart. capi/assemble.cmake
# has already made the Rust runtime and compiler_builtins' libc/libm copies
# local, and tools/yakogl.ver keeps everything but the Khronos entry points
# in; what is left to resolve from the platform is libm, hence -lm.
if(YAKOGL_SHARED)
  set(YAKOGL_VERSION_SCRIPT "${YAKOGL_DIR}/tools/yakogl.ver")

  # A shared library needs a translation unit of its own; all the code comes
  # in through --whole-archive below.
  set(YAKOGL_SHARED_TU "${CMAKE_CURRENT_BINARY_DIR}/yakogl_shared_tu.c")
  file(WRITE "${YAKOGL_SHARED_TU}"
"/* SPDX-License-Identifier: Apache-2.0 */\n"
"/* Generated by yakogl/CMakeLists.txt: the anchor translation unit of\n"
" * libGLESv2.so.2. The library's code is linked in from libyakogl.a with\n"
" * --whole-archive; CMake just needs one source file to make a target of. */\n"
"__attribute__((visibility(\"hidden\")))\n"
"const char yakogl_shared_build[] = \"yakogl\";\n")

  add_library(GLESv2_shared SHARED "${YAKOGL_SHARED_TU}")
  set_target_properties(GLESv2_shared PROPERTIES
      OUTPUT_NAME GLESv2 VERSION 2.0.0 SOVERSION 2
      LINK_DEPENDS "${YAKOGL_VERSION_SCRIPT};${YAKOGL_ARCHIVE}")
  add_dependencies(GLESv2_shared yakogl_archive)
  target_include_directories(GLESv2_shared PUBLIC "${YAKOGL_DIR}/include")
  target_link_options(GLESv2_shared PRIVATE
      "-Wl,--whole-archive" "${YAKOGL_ARCHIVE}" "-Wl,--no-whole-archive"
      "-Wl,--version-script=${YAKOGL_VERSION_SCRIPT}")
  target_link_libraries(GLESv2_shared PRIVATE m)

  # The forwarder needs one translation unit (a shared library cannot be built
  # from nothing) and one reference into libGLESv2, so that --as-needed keeps
  # the DT_NEEDED entry that makes dlopen("libEGL.so.1") resolve egl* calls.
  set(YAKOGL_EGL_FORWARD "${CMAKE_CURRENT_BINARY_DIR}/egl_forward.c")
  file(WRITE "${YAKOGL_EGL_FORWARD}"
"/* SPDX-License-Identifier: Apache-2.0 */\n"
"/* Generated by yakogl/CMakeLists.txt. libEGL.so.1 is the soname applications\n"
" * link against; the EGL entry points themselves live in libGLESv2.so.2,\n"
" * because EGL and GL share one process-wide state. The anchor below is a\n"
" * relocation into that library so the dependency survives --as-needed. */\n"
"extern unsigned int eglGetError(void);\n"
"__attribute__((visibility(\"hidden\")))\n"
"unsigned int (*const yakogl_egl_anchor)(void) = eglGetError;\n")

  add_library(EGL_shared SHARED "${YAKOGL_EGL_FORWARD}")
  set_target_properties(EGL_shared PROPERTIES
      OUTPUT_NAME EGL VERSION 1.0.0 SOVERSION 1)
  target_link_options(EGL_shared PRIVATE "-Wl,--no-as-needed")
  target_link_libraries(EGL_shared PRIVATE GLESv2_shared)
endif()

message(STATUS "YakoGL: OSAL=${YAKOGL_OSAL} GPU=${YAKOGL_GPU} shaderc=${YAKOGL_SHADERC} linkage=${YAKOGL_RUST_LINKAGE} shared=${YAKOGL_SHARED} rust-target='${YAKOGL_RUST_TARGET_RESOLVED}' profile=${YAKOGL_CARGO_PROFILE}")

# ---- host tests (tests/): the dEQP-GLES2 negative_api group run against this
# build. Off by default; they need a VK-GL-CTS checkout to extract the case
# bodies from (tests/README.md).
option(YAKOGL_TESTS "build the host tests in tests/" OFF)
if(YAKOGL_TESTS)
  add_subdirectory(tests)
endif()
