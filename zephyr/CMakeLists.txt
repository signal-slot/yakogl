# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# yakogl/zephyr/CMakeLists.txt
#
# Registers yakogl as a Zephyr module that provides YakoGL, gated by
# CONFIG_YAKOGL: the C parts (the Zephyr OSAL and the ABI/FFI layout checks)
# as a Zephyr library, and - with YAKOGL_RUST_LINKAGE=staticlib, the default -
# the Rust archive built by cargo from ../capi (the yakogl crate + its panic
# handler, post-processed by ../capi/assemble.cmake). Point Zephyr at this
# directory as a module (yakogl/zephyr/module.yml, or add yakogl to
# ZEPHYR_EXTRA_MODULES).
#
# The Zephyr OSAL wraps the silicon-proven pvr driver (src/pvr_fw_boot.c,
# src/pvr_render.c) and the PowerVR backend calls the driver's OS-free command
# generators: that driver must be in the same Zephyr build
# (CONFIG_YAKOGL_DRV_GPU_PVR) so those symbols resolve; only its headers are
# needed here.
#
# Configuration: CMake cache variables, e.g. `west build ... --
# -DYAKOGL_RUSTUP_TOOLCHAIN=nightly`, or set() before find_package(Zephyr):
#   YAKOGL_RUST_LINKAGE     staticlib (default) | external: the application
#                           links the yakogl crate (features
#                           ["osal-zephyr", "gpu-<name>"]) into its own Rust staticlib,
#                           with its own panic handler; only the C parts are
#                           built here.
#   YAKOGL_CARGO            cargo executable (default: cargo on PATH, like the
#                           driver repository's samples)
#   YAKOGL_RUSTUP_TOOLCHAIN RUSTUP_TOOLCHAIN for cargo (default: inherited)
#   YAKOGL_CARGO_BUILD_STD  AUTO (default: -Z build-std=core when the toolchain
#                           has no precompiled core for the target, e.g. the
#                           nightly the samples use) | ON | OFF
#   YAKOGL_RUST_TARGET      default aarch64-unknown-none on CONFIG_ARM64
#   YAKOGL_RUST_TARGET_CPU  default cortex-a53 on CONFIG_ARM64 (the AM62P
#                           cores); empty for the target's baseline
#   YAKOGL_CARGO_PROFILE    release (default) | dev
#   YAKOGL_PVR_DRIVER_DIR   the GPU driver sources (default: driver/src here,
#                           else ../src for the old submodule layout)

# Generated linker snippets: rewrite their #include paths to absolute at the
# end of the configure, and stop a build whose snippet names a file no base
# resolves (linker_snippets.cmake). Not gated by CONFIG_YAKOGL: the snippets
# are Zephyr's own.
include("${CMAKE_CURRENT_SOURCE_DIR}/linker_snippets.cmake")

if(CONFIG_YAKOGL)
  get_filename_component(YAKOGL_DIR "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)
  set(YAKOGL_SRC "${YAKOGL_DIR}/src")

  # The driver repository lives in this one, under driver/ (it used to be the
  # other way round: yakogl/ a submodule of the driver repository, whose src/
  # was the parent directory's). YAKOGL_PVR_DRIVER_DIR overrides either for
  # other layouts. An application that is not one of the driver's samples
  # (Qt, say) sets none of this, so the in-tree layout has to be the default.
  if(DEFINED YAKOGL_PVR_DRIVER_DIR)
    set(PVR_DRIVER_SRC "${YAKOGL_PVR_DRIVER_DIR}")
  elseif(EXISTS "${YAKOGL_DIR}/driver/src/pvr_render.h")
    set(PVR_DRIVER_SRC "${YAKOGL_DIR}/driver/src")
  else()
    set(PVR_DRIVER_SRC "${YAKOGL_DIR}/../src")
  endif()

  if(CONFIG_ARM64)
    set(_yakogl_default_target aarch64-unknown-none)
    set(_yakogl_default_cpu cortex-a53)
    # aarch64-unknown-none is a hard-float target: the Rust code uses the FP/SIMD
    # registers anywhere, not only in float math.
    if(NOT CONFIG_FPU)
      message(FATAL_ERROR "CONFIG_YAKOGL needs CONFIG_FPU=y (the Rust archive is built for hard float)")
    endif()
    # Every thread and every interrupt handler may use them: the Rust code does,
    # and so do the memset and memcmp linked below. Without the option Zephyr
    # saves no FP/SIMD register (docs/notes/zephyr-memory-access.md, 3.3).
    if(NOT CONFIG_FPU_SHARING)
      message(FATAL_ERROR "CONFIG_YAKOGL needs CONFIG_FPU_SHARING=y (the Rust archive, memset and memcmp use the FP/SIMD registers in any thread and in interrupt handlers)")
    endif()
  else()
    set(_yakogl_default_target "")
    set(_yakogl_default_cpu "")
  endif()
  set(YAKOGL_RUST_TARGET "${_yakogl_default_target}" CACHE STRING "Rust target triple")
  set(YAKOGL_RUST_TARGET_CPU "${_yakogl_default_cpu}" CACHE STRING "Rust -C target-cpu (empty: the target's default)")
  # A wish: yakogl_add_rust_archive() drops it, with a warning, for a toolchain
  # that cannot build it, and prints the feature when it is used.
  if(CONFIG_YAKOGL_RUST_UNALIGNED)
    set(YAKOGL_RUST_LLVM_FEATURE "-strict-align")
  else()
    set(YAKOGL_RUST_LLVM_FEATURE "")
  endif()
  include("${YAKOGL_DIR}/capi/yakogl_capi.cmake")
  # without the totals the archive's draw step timer is not compiled at all
  if(CONFIG_YAKOGL_DRAW_STEP_STATS)
    set(YAKOGL_DRAW_STEP_STATS ON)
  else()
    set(YAKOGL_DRAW_STEP_STATS OFF)
  endif()
  if(YAKOGL_RUST_TARGET)
    set(YAKOGL_RUST_TARGET_RESOLVED "${YAKOGL_RUST_TARGET}")
  else()
    message(FATAL_ERROR "YakoGL: set -DYAKOGL_RUST_TARGET=<triple> for this architecture (64-bit only)")
  endif()

  # ---- the GPU this build targets (the Kconfig choice) --------------------------
  # The backend and its offline shader table are in the Rust archive, so what
  # the choice picks here is the cargo feature, the C define, and which C parts
  # come with the backend: the PowerVR one calls the driver's OS-free command
  # generators through FFI and pins their structs, and the GC7000 has neither
  # (it writes its own command stream), but it does bring an OSAL of its own,
  # as the V3D and the Mali do.
  if(CONFIG_YAKOGL_GPU_VIVANTE)
    set(YAKOGL_GPU "vivante")
    set(YAKOGL_GPU_DEF "YAKOGL_GPU_VIVANTE")
    set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr_gc.c")
    set(_yakogl_gpu_c "")
  elseif(CONFIG_YAKOGL_GPU_V3D71)
    # The V3D 7.1 (Raspberry Pi 5): its own OSAL over the driver's hardware
    # steps (v3d_hw.c's BCM2712 path) and the board's clock switch
    # (rpi5/rpi5_v3d.c), the 7.1 job builder the backend calls through FFI
    # (v3d_job71.c, with the frame builder whose tiling, allocation sizes and
    # window-position uniforms it takes, v3d_frame.c) and the C pins of its
    # structs (ffi71_layout_check.c, against src/v3d/ffi71.rs), all at
    # V3D_CL_VER 71 (below). The library is linked whole-archive, so every
    # symbol these objects reference must be defined in the image.
    # The crate is built with `gpu-v3d71` (it implies `gpu-v3d`); the C
    # define stays YAKOGL_GPU_V3D.
    set(YAKOGL_GPU "v3d71")
    set(YAKOGL_GPU_DEF "YAKOGL_GPU_V3D")
    set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr_v3d71.c")
    set(_yakogl_gpu_c
      "${PVR_DRIVER_SRC}/v3d/v3d_hw.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_frame.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_job71.c"
      # The 7.1 texture state and TFU records and Mesa's texel tiling, which
      # the 7.1 table calls from Rust (v3d_tex71.c takes only v3d_tex.h's
      # types, not v3d_tex.c or v3d_job.c).
      "${PVR_DRIVER_SRC}/v3d/v3d_tex71.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tfu71.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tiling_mesa.c"
      "${YAKOGL_SRC}/v3d/ffi71_layout_check.c"
      "${PVR_DRIVER_SRC}/../zephyr/lib/board/rpi5/rpi5_v3d.c")
    set_source_files_properties(${_yakogl_osal_c} ${_yakogl_gpu_c}
      PROPERTIES COMPILE_DEFINITIONS "V3D_CL_VER=71")
  elseif(CONFIG_YAKOGL_GPU_V3D)
    # The V3D: the job builder the backend calls through FFI (and the frame
    # builder whose tiling it shares), the driver's hardware steps the OSAL
    # calls, and the pins of the FFI's structs against their headers.
    set(YAKOGL_GPU "v3d")
    set(YAKOGL_GPU_DEF "YAKOGL_GPU_V3D")
    set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr_v3d.c")
    set(_yakogl_gpu_c
      "${PVR_DRIVER_SRC}/v3d/v3d_job.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tex.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_tiling_mesa.c"   # Mesa's v3d_tiling.c, as it is
      "${PVR_DRIVER_SRC}/v3d/v3d_frame.c"
      "${PVR_DRIVER_SRC}/v3d/v3d_hw.c"
      "${YAKOGL_SRC}/v3d/ffi_layout_check.c")
  elseif(CONFIG_YAKOGL_GPU_MALI)
    # The Mali-G610: the OSAL forwards every op to the kernel side in the
    # yakogl-drivers archive (board::nanopc_t6_osal, features rk3588 mali,
    # which CONFIG_YAKOGL_NANOPC_T6 gives it); the backend has no C part.
    set(YAKOGL_GPU "mali")
    set(YAKOGL_GPU_DEF "YAKOGL_GPU_MALI")
    if(CONFIG_YAKOGL_MALI_BIFROST)
      # A job-manager GPU (the Orange Pi Zero 2W's Mali-G31): the kernel side
      # is board::orangepi_zero2w_osal, features h618 mali
      set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr_mali_jm.c")
    else()
      set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr_mali.c")
    endif()
    set(_yakogl_gpu_c "")
  else()
    set(YAKOGL_GPU "powervr")
    set(YAKOGL_GPU_DEF "YAKOGL_GPU_POWERVR")
    set(_yakogl_osal_c "${YAKOGL_SRC}/osal/zephyr.c")
    set(_yakogl_gpu_c "${YAKOGL_SRC}/pvr/ffi_layout_check.c")
  endif()

  # ---- the shader back end (the Kconfig choice) -----------------------------------
  # The in-process compiler also drops the offline table from the image: the
  # two are separate cargo features because a host build wants both, but an
  # image that compiles its own shaders has no use for the bytes it replaced.
  if(CONFIG_YAKOGL_SHADERC_ONLINE)
    set(YAKOGL_SHADERC "online")
    set(YAKOGL_NO_SHADER_TABLE ON)
  elseif(CONFIG_YAKOGL_SHADERC_PRECOMPILED_ONLY)
    # the precompiled shaders alone: no compiler, no Mesa table
    set(YAKOGL_SHADERC "precompiled")
    set(YAKOGL_NO_SHADER_TABLE ON)
  else()
    set(YAKOGL_SHADERC "offline")
    set(YAKOGL_NO_SHADER_TABLE OFF)
  endif()

  # The version this build reports (the crate's `report-es2` feature, which
  # yakogl_add_capi_archive() reads from this variable).
  if(CONFIG_YAKOGL_REPORT_ES2)
    set(YAKOGL_REPORT_ES2 ON)
  else()
    set(YAKOGL_REPORT_ES2 OFF)
  endif()
  # The test knobs (the crate's `test-knobs` feature), which only a test
  # image selects; yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_TEST_KNOBS)
    set(YAKOGL_TEST_KNOBS ON)
  else()
    set(YAKOGL_TEST_KNOBS OFF)
  endif()
  # ES 3.0 multisample renderbuffers (the crate's `msaa-fbo` feature), opt-in:
  # yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_MSAA_FBO)
    set(YAKOGL_MSAA_FBO ON)
  else()
    set(YAKOGL_MSAA_FBO OFF)
  endif()
  # The gl_test runner (the crate's `gl-test-runner` feature), which the
  # gl_test sample selects: the walker of tools/pvrlab/gl_test.c.
  if(CONFIG_YAKOGL_GL_TEST_RUNNER)
    set(YAKOGL_GL_TEST_RUNNER ON)
  else()
    set(YAKOGL_GL_TEST_RUNNER OFF)
  endif()
  # The PowerVR index reuse for non-indexed triangle lists (the crate's
  # `pvr-vertex-reuse` feature), as the driver's option says (on by default
  # on the AM62P); yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE)
    set(YAKOGL_PVR_VERTEX_REUSE ON)
  else()
    set(YAKOGL_PVR_VERTEX_REUSE OFF)
  endif()
  # The PowerVR compiler's shared wait for independent texture fetches (the
  # crate's `pvr-fetch-gang` feature), as the driver's option says (on by
  # default on the AM62P); yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG)
    set(YAKOGL_PVR_FETCH_GANG ON)
  else()
    set(YAKOGL_PVR_FETCH_GANG OFF)
  endif()
  # The PowerVR hardware instance divisors (the crate's
  # `pvr-instance-divisor` feature), off unless the image selects them;
  # yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_PVR_INSTANCE_DIVISOR)
    set(YAKOGL_PVR_INSTANCE_DIVISOR ON)
  else()
    set(YAKOGL_PVR_INSTANCE_DIVISOR OFF)
  endif()
  # The PowerVR mipmap chain on the transfer queue (the crate's
  # `pvr-tq-mipmap` feature), as the driver's option says (on by default
  # on the AM62P); yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP)
    set(YAKOGL_PVR_TQ_MIPMAP ON)
  else()
    set(YAKOGL_PVR_TQ_MIPMAP OFF)
  endif()
  # The PowerVR twiddled copies of static mipmapped textures (the crate's
  # `pvr-twiddled-maps` feature), off unless the image selects the driver's
  # option; yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS)
    set(YAKOGL_PVR_TWIDDLED_MAPS ON)
  else()
    set(YAKOGL_PVR_TWIDDLED_MAPS OFF)
  endif()
  # The GPU fence between a transfer-queue mipmap chain and the render kick
  # after it (the crate's `pvr-tq-fence` feature), off unless the image
  # selects the driver's option; yakogl_add_capi_archive() reads this
  # variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_TQ_FENCE)
    set(YAKOGL_PVR_TQ_FENCE ON)
  else()
    set(YAKOGL_PVR_TQ_FENCE OFF)
  endif()
  # The V3D 4.2 compiler's shorter fragment tail (the crate's
  # `v3d-tail-order` feature), off unless the image selects it;
  # yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_V3D_TAIL_ORDER)
    set(YAKOGL_V3D_TAIL_ORDER ON)
  else()
    set(YAKOGL_V3D_TAIL_ORDER OFF)
  endif()
  # The PowerVR lazy mipmap chain (the crate's `pvr-lazy-chain` feature),
  # off unless the image selects the driver's option;
  # yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_LAZY_CHAIN)
    set(YAKOGL_PVR_LAZY_CHAIN ON)
  else()
    set(YAKOGL_PVR_LAZY_CHAIN OFF)
  endif()
  # The lazy chain built only up to the highest level a draw can read (the
  # crate's `pvr-chain-levels` feature), off unless the image selects the
  # driver's option; yakogl_add_capi_archive() reads this variable too.
  if(CONFIG_YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS)
    set(YAKOGL_PVR_CHAIN_LEVELS ON)
  else()
    set(YAKOGL_PVR_CHAIN_LEVELS OFF)
  endif()
  # The Mali's shader NIR compile path (the crate's `mali-shader-nir`
  # feature), on unless the image deselects it (then `mali-old-walks`).
  if(CONFIG_YAKOGL_MALI_SHADER_NIR)
    set(YAKOGL_MALI_SHADER_NIR ON)
  else()
    set(YAKOGL_MALI_SHADER_NIR OFF)
  endif()
  # The arch-7 Mali (the crate's `mali-bifrost` feature), on the board that
  # has one.
  if(CONFIG_YAKOGL_MALI_BIFROST)
    set(YAKOGL_MALI_BIFROST ON)
  else()
    set(YAKOGL_MALI_BIFROST OFF)
  endif()
  # The Vivante back end's STM32MP257F profile (the crate's `vivante-st`
  # feature), off unless the image selects it.
  if(CONFIG_YAKOGL_VIVANTE_ST)
    set(YAKOGL_VIVANTE_ST ON)
  else()
    set(YAKOGL_VIVANTE_ST OFF)
  endif()
  # The Vivante back end's i.MX 8M Nano profile (the crate's
  # `vivante-imx8mn` feature), off unless the image selects it.
  if(CONFIG_YAKOGL_VIVANTE_IMX8MN)
    set(YAKOGL_VIVANTE_IMX8MN ON)
  else()
    set(YAKOGL_VIVANTE_IMX8MN OFF)
  endif()

  # ---- the C part: the Zephyr OSAL + the ABI/FFI layout pins ---------------------
  # The in-process compiler is lent its working region by a static this file
  # owns; the offline and the precompiled-only builds have no compiler to
  # lend to. Same on both OSALs,
  # so it lives beside them rather than inside either.
  if(CONFIG_YAKOGL_SHADERC_ONLINE)
    set(_yakogl_shaderc_c "${YAKOGL_SRC}/osal/zephyr_shaderc_scratch.c")
  else()
    set(_yakogl_shaderc_c "")
  endif()

  zephyr_library_named(yakogl)
  zephyr_library_sources(
    "${_yakogl_osal_c}"
    "${YAKOGL_SRC}/osal/zephyr_timing.c"   # the clock and draw stats every Zephyr OSAL answers
    "${YAKOGL_SRC}/abi_layout_check.c"
    ${_yakogl_shaderc_c}
    ${_yakogl_gpu_c})
  # GL_MAX_PROGRAMS is the crate's YAKOGL_MAX_PROGRAMS (capi/yakogl_capi.cmake
  # passes it to cargo): the layout pins are written with it. GL_MAX_SHADERS
  # and YAKOGL_MAX_SHADERS too.
  zephyr_library_compile_definitions(YAKOGL_OSAL_ZEPHYR ${YAKOGL_GPU_DEF}
      "GL_MAX_PROGRAMS=${YAKOGL_MAX_PROGRAMS}" "GL_MAX_SHADERS=${YAKOGL_MAX_SHADERS}")
  # tools/check.sh builds the samples with -DYAKOGL_WERROR=ON: the OSAL
  # and the layout pins compile without a warning (off by default).
  if(YAKOGL_WERROR)
    zephyr_library_compile_options(-Werror)
  endif()

  # ---- memcpy, memmove, memset and memcmp, for the whole image --------------------
  # The toolchain's picolibc has a size build, whose four are byte loops, and a
  # speed build; the image's optimisation level picks between them. The four
  # come from the speed build in every image: taken out of its archive by
  # symbol and linked as part of this library, which is linked whole, they win
  # over the C library's and over the weak ones of any Rust archive
  # (docs/notes/zephyr-memory-access.md, 3.2).
  if(CONFIG_ARM64 AND CONFIG_PICOLIBC_USE_TOOLCHAIN)
    set(_yakogl_mem_syms memcmp memcpy memmove memset)   # sorted, as compared below
    set(_yakogl_mem_o "${CMAKE_CURRENT_BINARY_DIR}/yakogl_mem.o")
    execute_process(COMMAND "${CMAKE_C_COMPILER}" -O2 -print-file-name=libc.a
      OUTPUT_VARIABLE _yakogl_libc OUTPUT_STRIP_TRAILING_WHITESPACE
      COMMAND_ERROR_IS_FATAL ANY)
    # A compiler that does not find the file prints the bare name.
    if(NOT IS_ABSOLUTE "${_yakogl_libc}" OR NOT EXISTS "${_yakogl_libc}")
      message(FATAL_ERROR "YakoGL: ${CMAKE_C_COMPILER} -O2 names no libc.a (got '${_yakogl_libc}')")
    endif()
    list(TRANSFORM _yakogl_mem_syms PREPEND "-u;" OUTPUT_VARIABLE _yakogl_mem_undef)
    execute_process(COMMAND "${CMAKE_LINKER}" -r ${_yakogl_mem_undef} -o "${_yakogl_mem_o}" "${_yakogl_libc}"
      COMMAND_ERROR_IS_FATAL ANY)
    # Exactly the four, and nothing they would need from elsewhere: another
    # toolchain may split its files differently.
    execute_process(COMMAND "${CMAKE_NM}" -g -P "${_yakogl_mem_o}"
      OUTPUT_VARIABLE _yakogl_mem_nm COMMAND_ERROR_IS_FATAL ANY)
    string(REGEX MATCHALL "[^\n]+" _yakogl_mem_nm "${_yakogl_mem_nm}")
    # "<name> <type> ...": T is a strong definition in a text section
    list(TRANSFORM _yakogl_mem_nm REPLACE "^([^ ]+) ([^ ]).*$" "\\1 \\2")
    list(SORT _yakogl_mem_nm)
    list(TRANSFORM _yakogl_mem_syms APPEND " T" OUTPUT_VARIABLE _yakogl_mem_want)
    if(NOT _yakogl_mem_nm STREQUAL _yakogl_mem_want)
      message(FATAL_ERROR "YakoGL: the memory functions of ${_yakogl_libc} do not stand alone: "
        "expected '${_yakogl_mem_want}', got '${_yakogl_mem_nm}'")
    endif()
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_yakogl_libc}")
    set_source_files_properties("${_yakogl_mem_o}" PROPERTIES EXTERNAL_OBJECT TRUE GENERATED TRUE)
    target_sources(yakogl PRIVATE "${_yakogl_mem_o}")
    message(STATUS "YakoGL: memcpy, memmove, memset and memcmp from ${_yakogl_libc}")
  elseif(CONFIG_ARM64)
    message(STATUS "YakoGL: memcpy, memmove, memset and memcmp are the C library's own (not the toolchain's picolibc)")
  endif()

  # Public Khronos headers for apps; private OSAL/driver includes.
  zephyr_include_directories("${YAKOGL_DIR}/include")
  zephyr_library_include_directories(
    "${YAKOGL_SRC}"
    "${YAKOGL_SRC}/osal"
    "${YAKOGL_SRC}/vivante"   # gc_kick.h: the C view of the Vivante submit descriptor
    "${YAKOGL_SRC}/v3d"       # v3d_kick.h: the C view of the V3D submit descriptor
    "${PVR_DRIVER_SRC}"
    "${PVR_DRIVER_SRC}/v3d")
  if(CONFIG_YAKOGL_GPU_V3D71)
    # rpi5/rpi5_v3d.c's mailbox (rpi4/rpi_mbox.h; the library is the board
    # layer's, CONFIG_YAKOGL_RPI5_MBOX)
    zephyr_library_include_directories("${PVR_DRIVER_SRC}/../zephyr/lib/board/rpi4")
  endif()
  if(CONFIG_YAKOGL_GPU_V3D)
    # The V3D's packers and texel tiling are Mesa's (driver/src/v3d/v3d_cl.h,
    # v3d_tiling_mesa.c): headers vendored unmodified in third_party/, and
    # what Mesa's generators make from them in driver/src/v3d/generated/.
    # For every target, not only this library: the samples include the
    # texture headers (v3d_tex.h) too.
    zephyr_include_directories(
      "${PVR_DRIVER_SRC}/v3d/generated"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/src/broadcom"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/src"
      "${YAKOGL_DIR}/third_party/mesa-26.2.1/include")
  endif()

  # ---- the Rust archive -----------------------------------------------------------
  if(YAKOGL_NO_SHADER_TABLE)
    set(_yakogl_no_table_arg NO_SHADER_TABLE)
  else()
    set(_yakogl_no_table_arg "")
  endif()
  # The precompiled tier (Kconfig YAKOGL_PRECOMPILED_SHADERS): the table
  # yakogl-precompile writes into this build directory, for these apps.
  set(_yakogl_precompiled_args "")
  if(CONFIG_YAKOGL_PRECOMPILED_SHADERS)
    separate_arguments(_yakogl_apps UNIX_COMMAND "${CONFIG_YAKOGL_PRECOMPILED_APPS}")
    if(NOT _yakogl_apps)
      message(FATAL_ERROR
        "CONFIG_YAKOGL_PRECOMPILED_SHADERS=y and CONFIG_YAKOGL_PRECOMPILED_APPS is empty: that is "
        "the whole source list, 14,154,000 bytes on the AM62P gl_test image against 2,427,152 with "
        "the tier off (zephyr/Kconfig, YAKOGL_PRECOMPILED_SHADERS). Name the apps this image runs "
        "-- the `app` lines of tools/shaders/precompiled.list, e.g. "
        "-DCONFIG_YAKOGL_PRECOMPILED_APPS=\"gl_test_es100\" -- or turn the tier off.")
    endif()
    set(_yakogl_precompiled_args PRECOMPILED PRECOMPILED_APPS ${_yakogl_apps})
    if(NOT CONFIG_YAKOGL_PRECOMPILED_LIST STREQUAL "")
      list(APPEND _yakogl_precompiled_args PRECOMPILED_LIST "${CONFIG_YAKOGL_PRECOMPILED_LIST}")
    endif()
  endif()
  if(YAKOGL_RUST_LINKAGE STREQUAL "staticlib")
    set(_yakogl_rust_archive "${CMAKE_CURRENT_BINARY_DIR}/libyakogl_rust.a")
    yakogl_add_capi_archive(
      OUTPUT "${_yakogl_rust_archive}"
      OSAL zephyr
      GPU "${YAKOGL_GPU}"
      SHADERC "${YAKOGL_SHADERC}"
      ${_yakogl_no_table_arg}
      ${_yakogl_precompiled_args}
      TARGET_NAME yakogl_rust)
    add_library(yakogl_rust_lib STATIC IMPORTED GLOBAL)
    set_target_properties(yakogl_rust_lib PROPERTIES IMPORTED_LOCATION "${_yakogl_rust_archive}")
    add_dependencies(yakogl_rust_lib yakogl_rust)
    add_dependencies(yakogl yakogl_rust)
    zephyr_link_libraries(yakogl_rust_lib)
  endif()
  message(STATUS "YakoGL: GPU=${YAKOGL_GPU} shaderc=${YAKOGL_SHADERC} no-table=${YAKOGL_NO_SHADER_TABLE} test-knobs=${YAKOGL_TEST_KNOBS} msaa-fbo=${YAKOGL_MSAA_FBO} gl-test-runner=${YAKOGL_GL_TEST_RUNNER} vivante-st=${YAKOGL_VIVANTE_ST} linkage=${YAKOGL_RUST_LINKAGE} rust-target=${YAKOGL_RUST_TARGET_RESOLVED} cpu='${YAKOGL_RUST_TARGET_CPU}'")
endif()
