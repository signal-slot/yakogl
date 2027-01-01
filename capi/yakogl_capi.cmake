# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# capi/yakogl_capi.cmake - cargo integration shared by ../CMakeLists.txt and
# ../zephyr/CMakeLists.txt.
#
# Cache variables (both builds):
#   YAKOGL_RUST_LINKAGE     staticlib: build libyakogl.a (Rust + C parts) here.
#                           external: build only the C parts; the application
#                           links the `yakogl` crate into its own Rust
#                           staticlib (README.md, "Linking").
#   YAKOGL_CARGO            the cargo executable (default: `cargo` on PATH, as
#                           the driver repository's samples use). rustc is
#                           found the way cargo finds it: RUSTC, else PATH.
#   YAKOGL_RUSTUP_TOOLCHAIN RUSTUP_TOOLCHAIN for cargo (empty: inherited).
#   YAKOGL_CARGO_BUILD_STD  AUTO|ON|OFF: `-Z build-std=core` (nightly + rust-src)
#                           instead of the target's precompiled core. AUTO uses
#                           it only when the toolchain has no core for the target.
#   YAKOGL_RUST_TARGET      Rust target triple. Empty: the host for a native
#                           build, derived from the C toolchain for a cross build.
#   YAKOGL_RUST_TARGET_CPU  -C target-cpu (empty: the target's default).
#   YAKOGL_RUST_LLVM_FEATURE  -Z llvm-target-feature, e.g. -strict-align (empty:
#                           the target's default). Built with
#                           -Z build-std=core,alloc, as rustc asks for it,
#                           whatever YAKOGL_CARGO_BUILD_STD says. A toolchain
#                           that is not a nightly or has no rust-src builds
#                           without it, with a warning.
#   YAKOGL_MAX_CONTEXTS     GL contexts that can exist at once (default 2).
#   YAKOGL_MAX_SHARE_GROUPS Share groups that can exist at once (empty, the
#                           default: YAKOGL_MAX_CONTEXTS). Contexts made with
#                           a share context are one group between them.
#   YAKOGL_MAX_PROGRAMS     Length of the program table (default 512); one
#                           fewer programs can exist at once in a share group.
#   YAKOGL_MAX_SHADERS      Length of the shader table (default 512); one
#                           fewer shaders can exist at once in a share group.
#   YAKOGL_MAX_SURFACES     EGL surfaces that can exist at once (default 4).
#   YAKOGL_CARGO_PROFILE    release | dev (dev = cargo profile dev-lto: overflow
#                           checks and debug assertions, one LTO object).
#
# Cargo is run through a DEPFILE (cargo's own dep-info), so it runs only when
# a crate source, a manifest or the command line changed, and libyakogl.a is
# re-assembled only when cargo produced a new staticlib or a C object changed.
# Not tracked: cargo config / CARGO_TARGET_<TRIPLE>_RUSTFLAGS / toolchain
# updates - touch Cargo.toml (or delete the build's cargo/ directory) after
# changing those.
#
# The caller's RUSTFLAGS and CARGO_ENCODED_RUSTFLAGS are NOT passed to an
# archive's cargo build, whether set at configure or at build time: both are
# removed from its environment. cargo would take either one (even an empty
# CARGO_ENCODED_RUSTFLAGS) instead of the archive's own flags (-C target-cpu,
# -Z llvm-target-feature, given as target.<triple>.rustflags), silently; and
# joined with them, flags meant for one crate would reach every archive, the
# drivers one included, which must keep +strict-align. To add flags to an
# archive on purpose, use CARGO_TARGET_<TRIPLE>_RUSTFLAGS or
# target.<triple>.rustflags in a cargo config: cargo joins those with the
# archive's, the archive's last.

include_guard(GLOBAL)

# (Also re-derived inside each function: this file can be included from two
# directories -- yakogl's zephyr/ and driver/zephyr/ -- and the include guard
# leaves the second without this variable.)
set(YAKOGL_CAPI_DIR "${CMAKE_CURRENT_LIST_DIR}")

set(YAKOGL_RUST_LINKAGE "staticlib" CACHE STRING
  "staticlib: build libyakogl.a; external: C parts only, the application links the yakogl crate")
set_property(CACHE YAKOGL_RUST_LINKAGE PROPERTY STRINGS staticlib external)
set(YAKOGL_CARGO "" CACHE FILEPATH "cargo executable (empty: cargo on PATH)")
set(YAKOGL_RUSTUP_TOOLCHAIN "" CACHE STRING "RUSTUP_TOOLCHAIN for cargo (empty: inherited)")
set(YAKOGL_CARGO_BUILD_STD "AUTO" CACHE STRING
  "-Z build-std=core: AUTO (when the toolchain lacks the target's core) | ON | OFF")
set_property(CACHE YAKOGL_CARGO_BUILD_STD PROPERTY STRINGS AUTO ON OFF)
set(YAKOGL_CARGO_PROFILE "release" CACHE STRING "Cargo profile: release|dev")
set_property(CACHE YAKOGL_CARGO_PROFILE PROPERTY STRINGS release dev)
# The context pool's size, GL_MAX_CONTEXTS for the C headers and
# YAKOGL_MAX_CONTEXTS for the crate: one setting, so the two cannot disagree.
# A few MB of static state per context (see src/gl/context.rs).
set(YAKOGL_MAX_CONTEXTS "2" CACHE STRING "GL contexts that can exist at once")
# The share groups: a context made with no share context is one of its own,
# contexts made to share are one between them. The object tables and every
# per-object static table exist once per group, a few MB each (see
# src/gl/context.rs), so an application whose contexts all share sets 1.
# Empty is YAKOGL_MAX_CONTEXTS, a group for every context. For the crate
# only: no C header has a table of this length. yakogl_high_water() reports
# the most groups a run had at once.
set(YAKOGL_MAX_SHARE_GROUPS "" CACHE STRING "Share groups that can exist at once (empty: YAKOGL_MAX_CONTEXTS)")
# The program table's length, GL_MAX_PROGRAMS for the C headers and
# YAKOGL_MAX_PROGRAMS for the crate: one setting, as above. Slot 0 is never a
# program, so one fewer can exist at once. Every per-program static table has
# this length (see src/gl/context.rs); yakogl_high_water() reports what a run
# used.
set(YAKOGL_MAX_PROGRAMS "512" CACHE STRING "Length of the program table (programs that can exist at once, plus one)")
# The shader table's length, GL_MAX_SHADERS for the C headers and
# YAKOGL_MAX_SHADERS for the crate: one setting, as above. Slot 0 is never a
# shader, so one fewer can exist at once. A shader a program has attached
# keeps its slot after glDeleteShader, until the program lets go of it. Every
# per-shader static table has this length (see src/gl/context.rs);
# yakogl_high_water() reports what a run used.
set(YAKOGL_MAX_SHADERS "512" CACHE STRING "Length of the shader table (shaders that can exist at once, plus one)")
# The EGL surface table. A slot is small (the pixels are the pbuffer's own
# allocation), so this is a table size rather than a memory budget.
set(YAKOGL_MAX_SURFACES "4" CACHE STRING "EGL surfaces that can exist at once")

if(NOT YAKOGL_RUST_LINKAGE MATCHES "^(staticlib|external)$")
  message(FATAL_ERROR "YAKOGL_RUST_LINKAGE must be staticlib|external (got '${YAKOGL_RUST_LINKAGE}')")
endif()
if(NOT YAKOGL_CARGO_BUILD_STD MATCHES "^(AUTO|ON|OFF)$")
  message(FATAL_ERROR "YAKOGL_CARGO_BUILD_STD must be AUTO|ON|OFF (got '${YAKOGL_CARGO_BUILD_STD}')")
endif()
if(NOT YAKOGL_CARGO_PROFILE MATCHES "^(release|dev)$")
  message(FATAL_ERROR "YAKOGL_CARGO_PROFILE must be release|dev (got '${YAKOGL_CARGO_PROFILE}')")
endif()

# Normalised architecture name of a triple / CMAKE_SYSTEM_PROCESSOR.
function(_yakogl_arch in out)
  string(TOLOWER "${in}" _a)
  string(REGEX REPLACE "-.*" "" _a "${_a}")
  if(_a MATCHES "^(aarch64|arm64)$")
    set(_a aarch64)
  elseif(_a MATCHES "^(x86_64|amd64|x64)$")
    set(_a x86_64)
  elseif(_a MATCHES "^riscv64")
    set(_a riscv64)
  endif()
  set(${out} "${_a}" PARENT_SCOPE)
endfunction()

# yakogl_rust_target(<out>): the Rust triple for this C toolchain, or "" for a
# native build (cargo's host). A cross build never falls back to the host:
# without YAKOGL_RUST_TARGET the triple comes from CMAKE_C_COMPILER_TARGET /
# CMAKE_SYSTEM_PROCESSOR + CMAKE_SYSTEM_NAME, or configuration stops.
function(yakogl_rust_target out)
  if(CMAKE_C_COMPILER_TARGET)
    set(_c "${CMAKE_C_COMPILER_TARGET}")
  else()
    set(_c "${CMAKE_SYSTEM_PROCESSOR}")
  endif()
  _yakogl_arch("${_c}" _carch)

  if(YAKOGL_RUST_TARGET)
    _yakogl_arch("${YAKOGL_RUST_TARGET}" _rarch)
    if(CMAKE_CROSSCOMPILING AND _carch AND NOT _carch STREQUAL _rarch)
      message(FATAL_ERROR
        "YAKOGL_RUST_TARGET=${YAKOGL_RUST_TARGET} does not match the C toolchain "
        "(${_c}): the archive would mix ${_rarch} and ${_carch} objects.")
    endif()
    set(${out} "${YAKOGL_RUST_TARGET}" PARENT_SCOPE)
    return()
  endif()
  if(NOT CMAKE_CROSSCOMPILING)
    set(${out} "" PARENT_SCOPE)
    return()
  endif()

  string(TOLOWER "${_c}" _cl)
  if(CMAKE_SYSTEM_NAME MATCHES "^(Generic|Zephyr)$" OR _cl MATCHES "-none|-elf$")
    set(_os none)
  elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    if(_cl MATCHES "musl")
      set(_os linux-musl)
    else()
      set(_os linux-gnu)
    endif()
  else()
    set(_os "")
  endif()

  set(_t "")
  if(_carch STREQUAL "aarch64" AND _os STREQUAL "none")
    set(_t aarch64-unknown-none)
  elseif(_carch STREQUAL "x86_64" AND _os STREQUAL "none")
    set(_t x86_64-unknown-none)
  elseif(_carch STREQUAL "riscv64" AND _os STREQUAL "none")
    set(_t riscv64gc-unknown-none-elf)
  elseif(_carch MATCHES "^(aarch64|x86_64)$" AND _os MATCHES "^linux")
    set(_t ${_carch}-unknown-${_os})
  elseif(_carch STREQUAL "riscv64" AND _os STREQUAL "linux-gnu")
    set(_t riscv64gc-unknown-linux-gnu)
  endif()
  if(NOT _t)
    message(FATAL_ERROR
      "YakoGL: cannot derive the Rust target for this cross toolchain "
      "(C target '${_c}', system '${CMAKE_SYSTEM_NAME}'). "
      "Set -DYAKOGL_RUST_TARGET=<triple> (64-bit targets only).")
  endif()
  message(STATUS "YakoGL: Rust target ${_t} (from the C toolchain '${_c}', ${CMAKE_SYSTEM_NAME})")
  set(${out} "${_t}" PARENT_SCOPE)
endfunction()

# True for targets with an OS (they need the EH personality shim).
function(yakogl_rust_target_is_hosted triple out)
  if(triple MATCHES "-none")
    set(${out} FALSE PARENT_SCOPE)
  else()
    set(${out} TRUE PARENT_SCOPE)
  endif()
endfunction()

# yakogl_add_capi_archive(OUTPUT <libyakogl.a> OSAL <name> GPU <name>
#                         [SHADERC offline|online|precompiled] [NO_SHADER_TABLE]
#                         [PRECOMPILED [PRECOMPILED_APPS <app>...] [PRECOMPILED_LIST <list>]]
#                         TARGET_NAME <tgt> [C_OBJECT_LIBRARY <object library>])
# Adds custom target <tgt> that builds OUTPUT: cargo builds yakogl-capi for
# YAKOGL_RUST_TARGET_RESOLVED, capi/assemble.cmake post-processes it and
# appends the objects of C_OBJECT_LIBRARY. The feature mapping is this
# function's; the cargo + assemble steps are yakogl_add_rust_archive().
function(yakogl_add_capi_archive)
  set(YAKOGL_CAPI_DIR "${CMAKE_CURRENT_FUNCTION_LIST_DIR}")
  cmake_parse_arguments(A "NO_SHADER_TABLE;PRECOMPILED" "OUTPUT;OSAL;GPU;SHADERC;TARGET_NAME;C_OBJECT_LIBRARY;PRECOMPILED_LIST"
    "PRECOMPILED_APPS" ${ARGN})
  set(_features "")
  if(A_OSAL)
    list(APPEND _features "osal-${A_OSAL}")
  endif()
  # The GPU's backend: the crate's `gpu-<name>`.
  if(NOT A_GPU MATCHES "^(powervr|vivante|v3d|v3d71|mali)$")
    message(FATAL_ERROR "yakogl_add_capi_archive: GPU must be powervr|vivante|v3d|v3d71|mali (got '${A_GPU}')")
  endif()
  list(APPEND _features "gpu-${A_GPU}")
  # `online` is the in-process compiler (no_std). `offline` (the default) is
  # the Mesa reference table behind the offline back end: the crate's
  # `mesa-reference-table`, which a measurement image takes on purpose (the
  # "table image" of the gl_test comparisons) and no other build links. It
  # will be replaced by the table our own compiler precompiles.
  # `precompiled`: no compiler and no Mesa table, the precompiled shaders
  # (PRECOMPILED, required) the whole back end.
  if(A_SHADERC STREQUAL "online")
    list(APPEND _features "shaderc-online")
  elseif(A_SHADERC STREQUAL "precompiled")
    if(NOT A_PRECOMPILED)
      message(FATAL_ERROR "SHADERC precompiled needs PRECOMPILED: the precompiled shaders are its only back end")
    endif()
  else()
    list(APPEND _features "mesa-reference-table")
  endif()
  # An image carrying a compiler carries no table: the online choice already
  # leaves the Mesa reference out, and a board image says so as well (the
  # crate's `no-shader-table`).
  if(A_NO_SHADER_TABLE)
    if(NOT A_SHADERC STREQUAL "online" AND NOT A_SHADERC STREQUAL "precompiled")
      message(FATAL_ERROR
        "NO_SHADER_TABLE needs SHADERC online or precompiled: the Mesa table is the offline back end's")
    endif()
    list(APPEND _features "no-shader-table")
  endif()
  # A conformance build reports OpenGL ES 2.0 rather than ES 3.0 (a global,
  # like YAKOGL_CARGO_PROFILE: every archive of one build tree agrees).
  if(YAKOGL_REPORT_ES2)
    list(APPEND _features "report-es2")
  endif()
  # The test knobs (the crate's `test-knobs`), a global too: on only in a
  # test image's build tree, never in a product's.
  if(YAKOGL_TEST_KNOBS)
    list(APPEND _features "test-knobs")
  endif()
  # ES 3.0 multisample renderbuffers (the crate's `msaa-fbo`), a global too:
  # off unless a build tree asks for 4x framebuffers.
  if(YAKOGL_MSAA_FBO)
    list(APPEND _features "msaa-fbo")
  endif()
  # ES 3.0 float colour targets (the crate's `color-buffer-float`), a global
  # too: off unless a build tree asks for GL_EXT_color_buffer_float.
  if(YAKOGL_COLOR_BUFFER_FLOAT)
    list(APPEND _features "color-buffer-float")
  endif()
  # The PowerVR back end's index reuse for non-indexed triangle lists (the
  # crate's `pvr-vertex-reuse`), a global too: off unless the image asks
  # for it (the driver's Kconfig YAKOGL_DRV_GPU_PVR_VERTEX_REUSE).
  if(YAKOGL_PVR_VERTEX_REUSE)
    list(APPEND _features "pvr-vertex-reuse")
  endif()
  # The PowerVR compiler's shared wait for independent texture fetches (the
  # crate's `pvr-fetch-gang`), a global too: off unless the image asks for
  # it (the driver's Kconfig YAKOGL_DRV_GPU_PVR_FETCH_GANG).
  if(YAKOGL_PVR_FETCH_GANG)
    list(APPEND _features "pvr-fetch-gang")
  endif()
  # The PowerVR back end's hardware instance divisors (the crate's
  # `pvr-instance-divisor`), a global too: off unless a build tree asks for
  # them (the Kconfig image switch YAKOGL_PVR_INSTANCE_DIVISOR).
  if(YAKOGL_PVR_INSTANCE_DIVISOR)
    list(APPEND _features "pvr-instance-divisor")
  endif()
  # The PowerVR back end's mipmap chain on the transfer queue (the crate's
  # `pvr-tq-mipmap`), a global too: a Zephyr image sets it from the driver's
  # Kconfig YAKOGL_DRV_GPU_PVR_TQ_MIPMAP (on by default on the AM62P), a
  # plain CMake build has it off unless it asks for it.
  if(YAKOGL_PVR_TQ_MIPMAP)
    list(APPEND _features "pvr-tq-mipmap")
  endif()
  # The PowerVR back end's twiddled copies of static mipmapped textures (the
  # crate's `pvr-twiddled-maps`), a global too: off unless the image asks
  # for them (the driver's Kconfig YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS).
  if(YAKOGL_PVR_TWIDDLED_MAPS)
    list(APPEND _features "pvr-twiddled-maps")
  endif()
  # The PowerVR back end's GPU fence between a transfer-queue mipmap chain
  # and the render kick after it (the crate's `pvr-tq-fence`), a global too:
  # off unless the image asks for it (the driver's Kconfig
  # YAKOGL_DRV_GPU_PVR_TQ_FENCE).
  if(YAKOGL_PVR_TQ_FENCE)
    list(APPEND _features "pvr-tq-fence")
  endif()
  # The V3D 4.2 compiler's shorter fragment tail (the crate's
  # `v3d-tail-order`), a global too: off unless the image asks for it
  # (Kconfig YAKOGL_V3D_TAIL_ORDER).
  if(YAKOGL_V3D_TAIL_ORDER)
    list(APPEND _features "v3d-tail-order")
  endif()
  # The PowerVR back end's lazy mipmap chain (the crate's `pvr-lazy-chain`),
  # a global too: off unless the image asks for it (the driver's Kconfig
  # YAKOGL_DRV_GPU_PVR_LAZY_CHAIN).
  if(YAKOGL_PVR_LAZY_CHAIN)
    list(APPEND _features "pvr-lazy-chain")
  endif()
  # The lazy chain built only up to the highest level a draw can read (the
  # crate's `pvr-chain-levels`), a global too: off unless the image asks for
  # it (the driver's Kconfig YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS).
  if(YAKOGL_PVR_CHAIN_LEVELS)
    list(APPEND _features "pvr-chain-levels")
  endif()
  # The Mali's shader NIR compile path, a global too, read for a Mali
  # archive only (`mali-shader-nir` implies `gpu-mali`, so a PowerVR, Vivante
  # or V3D archive takes no Mali feature): ON (the default, Kconfig
  # YAKOGL_MALI_SHADER_NIR) names the crate's `mali-shader-nir`, OFF its
  # `mali-old-walks`, the old walks alone (docs/notes/mali-shader-nir.md 7.4).
  if(A_GPU STREQUAL "mali")
    if(YAKOGL_MALI_SHADER_NIR)
      list(APPEND _features "mali-shader-nir")
    else()
      list(APPEND _features "mali-old-walks")
    endif()
  endif()
  # The arch-7 Mali (the crate's `mali-bifrost`), a global too: off unless
  # the image's GPU is one (Kconfig YAKOGL_MALI_BIFROST).
  if(YAKOGL_MALI_BIFROST)
    list(APPEND _features "mali-bifrost")
  endif()
  # The Vivante back end's STM32MP257F profile (the crate's `vivante-st`), a
  # global too: off unless the image asks for it (Kconfig YAKOGL_VIVANTE_ST).
  if(YAKOGL_VIVANTE_ST)
    list(APPEND _features "vivante-st")
  endif()
  # The Vivante back end's i.MX 8M Nano profile (the crate's
  # `vivante-imx8mn`), a global too (Kconfig YAKOGL_VIVANTE_IMX8MN).
  if(YAKOGL_VIVANTE_IMX8MN)
    list(APPEND _features "vivante-imx8mn")
  endif()
  # Any other crate feature, comma or semicolon separated (a global, empty by
  # default): tools/cts/host-deqp-run.sh's EXTRA_FEATURES for an opt-in feature
  # that has no option of its own yet.
  if(YAKOGL_EXTRA_FEATURES)
    string(REPLACE "," ";" _extra "${YAKOGL_EXTRA_FEATURES}")
    list(APPEND _features ${_extra})
  endif()
  # The gl_test runner (the crate's `gl-test-runner`): the walker of
  # tools/pvrlab/gl_test.c, in every archive a build of that file links and
  # in no other.
  if(YAKOGL_GL_TEST_RUNNER)
    list(APPEND _features "gl-test-runner")
  endif()
  set(_c_objs "")
  if(A_C_OBJECT_LIBRARY)
    set(_c_objs C_OBJECT_LIBRARY "${A_C_OBJECT_LIBRARY}")
  endif()
  # The precompiled tier: yakogl-precompile (tools/precompile, a host
  # program) compiles the source list with this tree's compiler into this
  # build directory before the crate is built, and the crate includes the
  # table (`precompiled-shaders`, YAKOGL_PRECOMPILED_TABLE). It runs on
  # every build -- the compiler's sources are cargo's to track, not CMake's
  # -- and leaves the table untouched when nothing changed, so the crate is
  # not rebuilt for nothing.
  set(_precompiled "")
  if(A_PRECOMPILED)
    if(A_SHADERC STREQUAL "offline" OR A_GPU STREQUAL "v3d" OR A_GPU STREQUAL "v3d71" OR A_GPU STREQUAL "mali")
      message(FATAL_ERROR "PRECOMPILED needs SHADERC online or precompiled and a PowerVR or GC7000 GPU")
    endif()
    set(_table "${CMAKE_CURRENT_BINARY_DIR}/precompiled/table.rs")
    set(_gen_features "gpu-${A_GPU}")
    if(YAKOGL_REPORT_ES2)
      string(APPEND _gen_features ",report-es2")
    endif()
    set(_gen_args -o "${_table}")
    foreach(_app ${A_PRECOMPILED_APPS})
      list(APPEND _gen_args --app "${_app}")
    endforeach()
    if(A_PRECOMPILED_LIST)
      list(APPEND _gen_args --list "${A_PRECOMPILED_LIST}")
    endif()
    set(_gen_env --unset=RUSTFLAGS --unset=CARGO_BUILD_TARGET)
    if(YAKOGL_RUSTUP_TOOLCHAIN)
      list(APPEND _gen_env "RUSTUP_TOOLCHAIN=${YAKOGL_RUSTUP_TOOLCHAIN}")
    endif()
    if(YAKOGL_CARGO)
      set(_gen_cargo "${YAKOGL_CARGO}")
    else()
      find_program(YAKOGL_CARGO_FOUND cargo REQUIRED)
      set(_gen_cargo "${YAKOGL_CARGO_FOUND}")
    endif()
    get_filename_component(_gen_root "${YAKOGL_CAPI_DIR}/.." ABSOLUTE)
    add_custom_target(${A_TARGET_NAME}_precompiled
      COMMAND ${CMAKE_COMMAND} -E env ${_gen_env} "${_gen_cargo}" run -q -p yakogl-precompile
              --manifest-path "${_gen_root}/Cargo.toml" --target-dir "${CMAKE_CURRENT_BINARY_DIR}/precompile-cargo"
              --features "${_gen_features}" -- ${_gen_args}
      BYPRODUCTS "${_table}"
      WORKING_DIRECTORY "${_gen_root}"
      COMMENT "yakogl-precompile: the precompiled table (apps: ${A_PRECOMPILED_APPS})"
      USES_TERMINAL
      VERBATIM)
    list(APPEND _features "precompiled-shaders")
    set(_precompiled ENV "YAKOGL_PRECOMPILED_TABLE=${_table}" DEPENDS "${_table}"
        DEPENDS_TARGET ${A_TARGET_NAME}_precompiled)
  endif()
  yakogl_add_rust_archive(
    CRATE yakogl-capi
    MANIFEST "${YAKOGL_CAPI_DIR}/Cargo.toml"
    LIB_NAME yakogl_capi
    FEATURES ${_features}
    TARGET "${YAKOGL_RUST_TARGET_RESOLVED}"
    TARGET_CPU "${YAKOGL_RUST_TARGET_CPU}"
    LLVM_FEATURE "${YAKOGL_RUST_LLVM_FEATURE}"
    RUSTUP_TOOLCHAIN "${YAKOGL_RUSTUP_TOOLCHAIN}"
    OUTPUT "${A_OUTPUT}"
    TARGET_NAME "${A_TARGET_NAME}"
    ${_precompiled}
    ${_c_objs})
endfunction()

# yakogl_add_rust_archive(CRATE <package> MANIFEST <its Cargo.toml>
#                         LIB_NAME <the [lib] name: cargo writes lib<LIB_NAME>.a>
#                         [FEATURES <feature>...] [TARGET <triple>] [TARGET_CPU <cpu>]
#                         [LLVM_FEATURE <features>]
#                         [RUSTUP_TOOLCHAIN <toolchain>] [CARGO_TARGET_DIR <dir>]
#                         OUTPUT <archive> TARGET_NAME <tgt>
#                         [C_OBJECT_LIBRARY <object library>]
#                         [ENV <VAR=value>...] [DEPENDS <file>...]
#                         [DEPENDS_TARGET <target>])
# One no_std staticlib crate of this workspace as a post-processed archive:
# cargo builds <package> (--no-default-features, the given features, the
# workspace's release or dev-lto profile) for TARGET (empty: the host), and
# capi/assemble.cmake makes its Rust runtime and compiler_builtins' libc/libm
# names local -- which is what lets several such archives (libyakogl.a,
# libyakogl_drivers.a, an application's librustapp.a) sit in one image --
# and appends the objects of C_OBJECT_LIBRARY. Adds custom target <tgt>.
# RUSTUP_TOOLCHAIN empty: inherited. -Z build-std=core follows
# YAKOGL_CARGO_BUILD_STD for this archive's toolchain and target.
function(yakogl_add_rust_archive)
  set(YAKOGL_CAPI_DIR "${CMAKE_CURRENT_FUNCTION_LIST_DIR}")
  cmake_parse_arguments(A "" "CRATE;MANIFEST;LIB_NAME;TARGET;TARGET_CPU;LLVM_FEATURE;RUSTUP_TOOLCHAIN;CARGO_TARGET_DIR;OUTPUT;TARGET_NAME;C_OBJECT_LIBRARY;DEPENDS_TARGET"
    "FEATURES;ENV;DEPENDS" ${ARGN})
  foreach(_req CRATE MANIFEST LIB_NAME OUTPUT TARGET_NAME)
    if(NOT A_${_req})
      message(FATAL_ERROR "yakogl_add_rust_archive: ${_req} is required")
    endif()
  endforeach()
  set(_root "${YAKOGL_CAPI_DIR}/..")
  get_filename_component(_root "${_root}" ABSOLUTE)
  set(_triple "${A_TARGET}")

  if(YAKOGL_CARGO)
    set(_cargo "${YAKOGL_CARGO}")
  else()
    find_program(YAKOGL_CARGO_FOUND cargo)
    if(NOT YAKOGL_CARGO_FOUND)
      message(FATAL_ERROR "YakoGL: cargo not found; install Rust or set -DYAKOGL_CARGO=<path>")
    endif()
    set(_cargo "${YAKOGL_CARGO_FOUND}")
  endif()
  set(_env "YAKOGL_MAX_CONTEXTS=${YAKOGL_MAX_CONTEXTS}" "YAKOGL_MAX_PROGRAMS=${YAKOGL_MAX_PROGRAMS}"
    "YAKOGL_MAX_SHADERS=${YAKOGL_MAX_SHADERS}" "YAKOGL_MAX_SURFACES=${YAKOGL_MAX_SURFACES}" ${A_ENV})
  # Empty: the crate's default, YAKOGL_MAX_CONTEXTS, whatever the caller's
  # environment holds.
  if(YAKOGL_MAX_SHARE_GROUPS STREQUAL "")
    list(APPEND _env "--unset=YAKOGL_MAX_SHARE_GROUPS")
  else()
    list(APPEND _env "YAKOGL_MAX_SHARE_GROUPS=${YAKOGL_MAX_SHARE_GROUPS}")
  endif()
  if(A_RUSTUP_TOOLCHAIN)
    list(APPEND _env "RUSTUP_TOOLCHAIN=${A_RUSTUP_TOOLCHAIN}")
  endif()
  # The draw step timer (src/core/draw_steps.rs) is compiled out where the
  # caller set YAKOGL_DRAW_STEP_STATS to OFF (zephyr/CMakeLists.txt, from
  # CONFIG_YAKOGL_DRAW_STEP_STATS); a caller that sets nothing has it.
  if(DEFINED YAKOGL_DRAW_STEP_STATS AND NOT YAKOGL_DRAW_STEP_STATS)
    list(APPEND _env "YAKOGL_DRAW_STEP_STATS=n")
  else()
    list(APPEND _env "--unset=YAKOGL_DRAW_STEP_STATS")
  endif()
  # See "The caller's RUSTFLAGS" at the head of this file. After ${A_ENV}, so
  # nothing above puts one back.
  list(APPEND _env "--unset=RUSTFLAGS" "--unset=CARGO_ENCODED_RUSTFLAGS")
  if(NOT "$ENV{RUSTFLAGS}$ENV{CARGO_ENCODED_RUSTFLAGS}" STREQUAL "")
    message(STATUS "YakoGL: ${A_CRATE}: RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS are not passed to cargo "
      "(to add flags: CARGO_TARGET_<TRIPLE>_RUSTFLAGS)")
  endif()
  # The C a crate compiles itself (yakogl-shaderc's build script: Mesa's QPU
  # packer for gpu-v3d; yakogl's: the PowerVR backend's csbgen packer
  # wrappers for a PowerVR build) is compiled by this build's C compiler: the `cc`
  # crate reads CC_<target>/AR_<target> (CC/AR for a native build), so the
  # objects in the archive come from the same toolchain as the rest of the
  # image, and nothing compiles those files a second time.
  if(_triple)
    string(REPLACE "-" "_" _triple_us "${_triple}")
    list(APPEND _env "CC_${_triple_us}=${CMAKE_C_COMPILER}" "AR_${_triple_us}=${CMAKE_AR}")
  else()
    list(APPEND _env "CC=${CMAKE_C_COMPILER}" "AR=${CMAKE_AR}")
  endif()

  # rustc of the same toolchain, found the way cargo itself finds it: RUSTC
  # in the environment, else `rustc` on PATH. The rustup proxies honour
  # RUSTUP_TOOLCHAIN and the override files of the source directory, so this
  # is the rustc cargo builds with. It is not "the rustc next to cargo": a
  # compiler-cache shim directory (kache, sccache) fronts cargo on PATH and
  # holds no rustc.
  if(DEFINED ENV{RUSTC})
    set(_rustc "$ENV{RUSTC}")
  else()
    find_program(YAKOGL_RUSTC_FOUND rustc)
    if(NOT YAKOGL_RUSTC_FOUND)
      message(FATAL_ERROR "YakoGL: rustc not found on PATH (cargo is ${_cargo}); install Rust or set RUSTC")
    endif()
    set(_rustc "${YAKOGL_RUSTC_FOUND}")
  endif()
  execute_process(COMMAND ${CMAKE_COMMAND} -E env ${_env} "${_rustc}" --print sysroot
    WORKING_DIRECTORY "${_root}" OUTPUT_VARIABLE _sysroot OUTPUT_STRIP_TRAILING_WHITESPACE
    RESULT_VARIABLE _rc)
  execute_process(COMMAND ${CMAKE_COMMAND} -E env ${_env} "${_rustc}" -V
    WORKING_DIRECTORY "${_root}" OUTPUT_VARIABLE _rustc_v OUTPUT_STRIP_TRAILING_WHITESPACE)
  if(NOT _rc EQUAL 0)
    message(FATAL_ERROR "YakoGL: '${_rustc} --print sysroot' failed (RUSTUP_TOOLCHAIN='${A_RUSTUP_TOOLCHAIN}')")
  endif()

  set(_build_std OFF)
  set(_build_std_crates core)
  set(_nightly FALSE)
  if(_rustc_v MATCHES "-(nightly|dev)")
    set(_nightly TRUE)
  endif()
  if(_triple)
    file(GLOB _core "${_sysroot}/lib/rustlib/${_triple}/lib/libcore-*.rlib")
    if(YAKOGL_CARGO_BUILD_STD STREQUAL "ON")
      set(_build_std ON)
    elseif(YAKOGL_CARGO_BUILD_STD STREQUAL "AUTO" AND NOT _core)
      if(_nightly AND EXISTS "${_sysroot}/lib/rustlib/src/rust/library/core")
        set(_build_std ON)
      else()
        message(FATAL_ERROR
          "YakoGL: ${_rustc_v} has no precompiled core for ${_triple} (building ${A_CRATE}). Either "
          "`rustup target add ${_triple}` for this toolchain, or use a nightly "
          "toolchain with rust-src (`rustup component add rust-src`) so that "
          "-Z build-std=core is used.")
      endif()
    elseif(YAKOGL_CARGO_BUILD_STD STREQUAL "OFF" AND NOT _core)
      message(FATAL_ERROR "YakoGL: ${_rustc_v} has no precompiled core for ${_triple} and YAKOGL_CARGO_BUILD_STD=OFF")
    endif()
  endif()

  set(_triple_note "${_triple}")
  if(NOT _triple)
    set(_triple_note "host")
  endif()
  # The cargo target directory: <binary dir>/cargo unless the caller names
  # one (two archives built from one CMake directory need two).
  if(A_CARGO_TARGET_DIR)
    set(_target_dir "${A_CARGO_TARGET_DIR}")
  else()
    set(_target_dir "${CMAKE_CURRENT_BINARY_DIR}/cargo")
  endif()
  set(_args build -p "${A_CRATE}" --manifest-path "${_root}/Cargo.toml"
      --target-dir "${_target_dir}" --no-default-features)
  if(A_FEATURES)
    string(REPLACE ";" "," _features "${A_FEATURES}")
    list(APPEND _args --features "${_features}")
  endif()
  if(YAKOGL_CARGO_PROFILE STREQUAL "release")
    list(APPEND _args --release)
    set(_pdir release)
  else()
    list(APPEND _args --profile dev-lto)
    set(_pdir dev-lto)
  endif()
  # target.<triple>.rustflags in a native build too (with rustc's host):
  # build.rustflags gives way to any target.<host>.rustflags of the caller's.
  if(_triple)
    list(APPEND _args --target "${_triple}")
    set(_pdir "${_triple}/${_pdir}")
    set(_flags_triple "${_triple}")
  else()
    execute_process(COMMAND ${CMAKE_COMMAND} -E env ${_env} "${_rustc}" -vV
      WORKING_DIRECTORY "${_root}" OUTPUT_VARIABLE _rustc_vv)
    if(NOT _rustc_vv MATCHES "host: ([^ \r\n]+)")
      message(FATAL_ERROR "YakoGL: '${_rustc} -vV' names no host triple")
    endif()
    set(_flags_triple "${CMAKE_MATCH_1}")
  endif()
  # the feature changes every function: core's generics and its own code are
  # built with it, not taken from the toolchain. A toolchain that cannot do
  # that gets a working archive without the feature, and is told so.
  if(A_LLVM_FEATURE)
    set(_missing "")
    if(NOT _nightly)
      set(_missing "it is not a nightly")
    elseif(NOT EXISTS "${_sysroot}/lib/rustlib/src/rust/library/core")
      set(_missing "it has no rust-src (`rustup component add rust-src`)")
    endif()
    if(_missing)
      message(WARNING
        "YakoGL: ${A_CRATE} is built without -Z llvm-target-feature=${A_LLVM_FEATURE}, which needs a "
        "nightly toolchain with rust-src, and this is ${_rustc_v}: ${_missing}. "
        "The archive works, but without '-strict-align' its code reads and writes words that may be "
        "unaligned a byte at a time, which costs CPU time in every frame. "
        "On Zephyr, CONFIG_YAKOGL_RUST_UNALIGNED=n asks for this build without the warning.")
      set(A_LLVM_FEATURE "")
    else()
      set(_build_std ON)
      set(_build_std_crates core,alloc)
      message(STATUS "YakoGL: Rust target features '${A_LLVM_FEATURE}'")
    endif()
  endif()
  if(_build_std)
    list(APPEND _args -Z build-std=${_build_std_crates})
  endif()
  set(_rustflags "")
  if(A_TARGET_CPU)
    list(APPEND _rustflags "\"-Ctarget-cpu=${A_TARGET_CPU}\"")
  endif()
  if(A_LLVM_FEATURE)
    list(APPEND _rustflags "\"-Zllvm-target-feature=${A_LLVM_FEATURE}\"")
  endif()
  if(_rustflags)
    list(JOIN _rustflags "," _rustflags)
    list(APPEND _args --config "target.${_flags_triple}.rustflags=[${_rustflags}]")
  endif()
  set(_rust_lib "${_target_dir}/${_pdir}/lib${A_LIB_NAME}.a")

  add_custom_command(OUTPUT "${_rust_lib}"
    COMMAND ${CMAKE_COMMAND} -E env ${_env} "${_cargo}" ${_args}
    DEPFILE "${_target_dir}/${_pdir}/lib${A_LIB_NAME}.d"
    DEPENDS "${_root}/Cargo.toml" "${A_MANIFEST}" ${A_DEPENDS}
    WORKING_DIRECTORY "${_root}"
    COMMENT "cargo build ${A_CRATE} (${_rustc_v}; target ${_triple_note})"
    USES_TERMINAL
    VERBATIM)

  foreach(_tool AR NM OBJCOPY)
    if(NOT CMAKE_${_tool})
      message(FATAL_ERROR "YakoGL: CMAKE_${_tool} is not set (needed to assemble ${A_OUTPUT})")
    endif()
  endforeach()
  set(_objs "")
  set(_obj_deps "")
  if(A_C_OBJECT_LIBRARY)
    # '|'-separated: a ';' list would be split into separate arguments.
    set(_objs "$<JOIN:$<TARGET_OBJECTS:${A_C_OBJECT_LIBRARY}>,|>")
    set(_obj_deps "$<TARGET_OBJECTS:${A_C_OBJECT_LIBRARY}>" ${A_C_OBJECT_LIBRARY})
  endif()
  add_custom_command(OUTPUT "${A_OUTPUT}"
    COMMAND ${CMAKE_COMMAND}
            "-DRUST_LIB=${_rust_lib}" "-DOUTPUT=${A_OUTPUT}" "-DLTO_MEMBER=${A_LIB_NAME}"
            "-DAR=${CMAKE_AR}" "-DNM=${CMAKE_NM}" "-DOBJCOPY=${CMAKE_OBJCOPY}"
            "-DC_OBJECTS=${_objs}"
            -P "${YAKOGL_CAPI_DIR}/assemble.cmake"
    DEPENDS "${_rust_lib}" "${YAKOGL_CAPI_DIR}/assemble.cmake" ${_obj_deps}
    VERBATIM
    COMMENT "assemble ${A_OUTPUT}")
  add_custom_target(${A_TARGET_NAME} ALL DEPENDS "${A_OUTPUT}")
  if(A_DEPENDS_TARGET)
    add_dependencies(${A_TARGET_NAME} ${A_DEPENDS_TARGET})
  endif()

  set(_bs "")
  if(_build_std)
    set(_bs ", -Z build-std=${_build_std_crates}")
  endif()
  message(STATUS "YakoGL: ${A_CRATE}: cargo ${_cargo} (${_rustc_v}), target '${_triple}'${_bs}, profile ${YAKOGL_CARGO_PROFILE}")
endfunction()
