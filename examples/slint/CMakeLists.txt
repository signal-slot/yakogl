# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# slint: the one Slint sample for the Raspberry Pi 4, the Verdin AM62P, the
# Verdin iMX8M Plus and the i.MX 8M Nano EVK (driver/docs/one-method.md, section 5, step 1). The
# board is chosen by the Zephyr board (-b) only; there is no per-board option
# here. What differs per board is the board layer's
# (driver/zephyr/lib/board, CONFIG_YAKOGL_BOARD, and its app.conf and
# app.overlay, which ../zephyr.cmake applies).
#
# What is shared, by path:
#   - the UI, ui/cluster.slint (moved here from gl_slint in Step 1),
#     with the layout for the window's size (Kconfig SLINT_WINDOW_*,
#     driver/samples/zephyr/cluster_dir.cmake): 1024x600 unless the board
#     layer's conf sets the panel's own size;
#   - the no_std Slint workspace (SLINT_NOSTD_DIR) and the femtovg/glow forks
#     (NOSTD_PATCH_DIR), recreated from ../nostd's patches (../nostd/README.md);
#   - the check, ./check (crate yakogl-slint-check, host-tested by
#     tools/check.sh), and through it driver/rust/src/board/record.rs.
cmake_minimum_required(VERSION 3.20.0)

include("${CMAKE_CURRENT_SOURCE_DIR}/../zephyr.cmake")
project(slint)

target_sources(app PRIVATE src/main.c)
# osal_internal.h, for the frame report's counters (CONFIG_SLINT_FRAME_REPORT).
target_include_directories(app PRIVATE "${YAKOGL_DIR}/src/osal")

# ---------------------------------------------------------------------------
# The no_std Slint workspace and the femtovg/glow forks.
# ---------------------------------------------------------------------------
foreach(var SLINT_NOSTD_DIR NOSTD_PATCH_DIR)
  if(NOT ${var} AND DEFINED ENV{${var}})
    set(${var} "$ENV{${var}}")
  endif()
endforeach()
if(NOT SLINT_NOSTD_DIR OR NOT EXISTS "${SLINT_NOSTD_DIR}/internal/renderers/femtovg/Cargo.toml")
  message(FATAL_ERROR
    "slint: SLINT_NOSTD_DIR='${SLINT_NOSTD_DIR}' is not the no_std Slint workspace. "
    "Recreate it as ../nostd/README.md says and pass -DSLINT_NOSTD_DIR=<path>.")
endif()
if(NOT NOSTD_PATCH_DIR)
  get_filename_component(NOSTD_PATCH_DIR "${SLINT_NOSTD_DIR}/../nostd" ABSOLUTE)
endif()
if(NOT EXISTS "${NOSTD_PATCH_DIR}/femtovg/Cargo.toml" OR NOT EXISTS "${NOSTD_PATCH_DIR}/glow/Cargo.toml")
  message(FATAL_ERROR
    "slint: NOSTD_PATCH_DIR='${NOSTD_PATCH_DIR}' must hold the no_std femtovg/ and "
    "glow/ forks (../nostd/README.md). Pass -DNOSTD_PATCH_DIR=<path>.")
endif()

# The revision of the upstream Slint checkout ../nostd/README.md patches. A tree
# with a git history at another commit stops the build (build-inputs.cmake).
set(SLINT_BASE_REV 1007c032ca1573e60dce2113e802e0ccb91c2641)

# The layout generated for the window's size (Kconfig SLINT_WINDOW_*):
# the AM62P's 1024x600 by default, which the other panels also fit, and
# 1280x800 where a board renders at its own panel's size (the Verdin
# iMX8MP's direct image). The layout's unit scales the 1024x600 design to
# that panel. Both are the cluster's (driver/samples/zephyr/cluster/ui),
# shared with the safety core. 800x800 is the round panel of the i.MX 8M
# Nano EVK (boards/imx8m_nano_evk_mimx8mn6_a53.conf), which only this sample
# draws: its layout is this sample's, cluster/ui/800x800 (the same design
# placed inside the panel's circle, gen_round_layout.py there).
include("${PVR_REPO}/samples/zephyr/cluster_dir.cmake")
set(SLINT_LAYOUT "${CONFIG_SLINT_WINDOW_WIDTH}x${CONFIG_SLINT_WINDOW_HEIGHT}")
if(SLINT_LAYOUT STREQUAL "800x800")
  set(CLUSTER_LAYOUT_DIR "${CMAKE_CURRENT_SOURCE_DIR}/cluster/ui/800x800")
elseif(SLINT_LAYOUT MATCHES "^(1024x600|1280x800)$")
  yakogl_drv_layout_dir(CLUSTER_LAYOUT_DIR YAKOGL_DRV_ROOT_DIR ${SLINT_LAYOUT})
else()
  message(FATAL_ERROR "slint: no layout for a ${SLINT_LAYOUT} window (1024x600 and 1280x800 in the cluster's ui/, 800x800 in cluster/ui here)")
endif()

# ---------------------------------------------------------------------------
# The Rust staticlib (rust/): built for aarch64-unknown-none (release) with
# -Z build-std=core,alloc, and linked whole.
# ---------------------------------------------------------------------------
find_program(CARGO cargo REQUIRED)
set(UI_DIR "${CMAKE_CURRENT_SOURCE_DIR}/ui")
set(SLINT_UI_FILE "${UI_DIR}/cluster.slint")
set(CARGO_SRC "${CMAKE_CURRENT_SOURCE_DIR}/rust")
set(SLINT_CHECK_DIR "${CMAKE_CURRENT_SOURCE_DIR}/check")
set(cargo_build_dir "${CMAKE_CURRENT_BINARY_DIR}/rust")
set(cargo_target_dir "${cargo_build_dir}/target")
set(RUST_TARGET aarch64-unknown-none)
set(slint_staticlib "${cargo_target_dir}/${RUST_TARGET}/release/libslint_sample.a")
file(MAKE_DIRECTORY "${cargo_build_dir}")
configure_file("${CARGO_SRC}/Cargo.toml.in" "${cargo_build_dir}/Cargo.toml" @ONLY)

# The crates.io part of the build is pinned by rust/Cargo.lock, used with
# --locked: a build whose dependencies would resolve differently stops instead
# of linking other versions. -DSLINT_CARGO_LOCKED=OFF resolves afresh (to
# refresh the lock, README.md); the image then says "lock unpinned".
option(SLINT_CARGO_LOCKED "Build with the committed rust/Cargo.lock and --locked" ON)
set(slint_lock "${CARGO_SRC}/Cargo.lock")
set(slint_cargo_flags "")
if(SLINT_CARGO_LOCKED)
  configure_file("${slint_lock}" "${cargo_build_dir}/Cargo.lock" COPYONLY)
  set(slint_cargo_flags --locked)
endif()
# The route-3 frame report (Kconfig SLINT_FRAME_REPORT): the Rust side times
# its phases only with it.
if(CONFIG_SLINT_FRAME_REPORT)
  list(APPEND slint_cargo_flags --features frame-report)
endif()

# The line the image prints at boot ("slint-build: ..."): the Slint, femtovg
# and glow trees outside the repository, the lock, and (build.rs) the rustc.
# Regenerated at every build, so it is the trees as they are now.
find_package(Git QUIET)
set(slint_inputs "${cargo_build_dir}/build-inputs.txt")
add_custom_command(
  OUTPUT "${slint_inputs}.always"
  BYPRODUCTS "${slint_inputs}"
  COMMAND ${CMAKE_COMMAND}
          "-DSLINT_NOSTD_DIR=${SLINT_NOSTD_DIR}" "-DNOSTD_PATCH_DIR=${NOSTD_PATCH_DIR}"
          "-DSLINT_BASE_REV=${SLINT_BASE_REV}" "-DLOCK_FILE=${slint_lock}"
          "-DLOCKED=${SLINT_CARGO_LOCKED}" "-DOUT=${slint_inputs}"
          "-DGIT_EXECUTABLE=${GIT_EXECUTABLE}"
          -P "${CMAKE_CURRENT_SOURCE_DIR}/build-inputs.cmake"
  COMMENT "slint: build inputs"
  VERBATIM)
add_custom_target(slint_build_inputs DEPENDS "${slint_inputs}.always")

file(GLOB_RECURSE slint_rust_srcs CONFIGURE_DEPENDS
     "${CARGO_SRC}/src/*.rs"
     "${CARGO_SRC}/build.rs"
     "${SLINT_CHECK_DIR}/src/*.rs"
     "${PVR_REPO}/rust/src/board/record.rs"
     "${UI_DIR}/*.slint"
     "${CLUSTER_LAYOUT_DIR}/*.slint"
     "${UI_DIR}/assets/*"
     "${SLINT_NOSTD_DIR}/internal/renderers/femtovg/*.rs"
     "${SLINT_NOSTD_DIR}/internal/core/*.rs"
     "${NOSTD_PATCH_DIR}/femtovg/src/*.rs"
     "${NOSTD_PATCH_DIR}/femtovg/src/*.glsl"
     "${NOSTD_PATCH_DIR}/glow/src/*.rs")

# The core's own scheduling model where Zephyr names it (with --target,
# RUSTFLAGS reach the target's crates only, not the build scripts).
set(slint_rustflags "")
if(CONFIG_CPU_CORTEX_A53)
  set(slint_rustflags "-C target-cpu=cortex-a53")
endif()
# As the YakoGL archive: this code has no pointer to Device memory either, it
# draws through GL.
if(CONFIG_YAKOGL_RUST_UNALIGNED)
  string(APPEND slint_rustflags " -Zllvm-target-feature=-strict-align")
endif()

add_custom_command(
  OUTPUT "${slint_staticlib}"
  COMMAND ${CMAKE_COMMAND} -E env
          "CARGO_TARGET_DIR=${cargo_target_dir}"
          "SLINT_UI_FILE=${SLINT_UI_FILE}"
          "CLUSTER_LAYOUT_DIR=${CLUSTER_LAYOUT_DIR}"
          "SLINT_BUILD_INPUTS_FILE=${slint_inputs}"
          "RUSTFLAGS=${slint_rustflags}"
          ${CARGO} build --release ${slint_cargo_flags}
          -Z build-std=core,alloc
          --target ${RUST_TARGET}
          --manifest-path "${cargo_build_dir}/Cargo.toml"
  DEPENDS ${slint_rust_srcs} "${cargo_build_dir}/Cargo.toml" "${slint_lock}" "${slint_inputs}" slint_build_inputs
  WORKING_DIRECTORY "${cargo_build_dir}"
  COMMENT "cargo build slint_sample (${RUST_TARGET}, release)"
  VERBATIM)
add_custom_target(slint_sample_build DEPENDS "${slint_staticlib}")
add_dependencies(app slint_sample_build)
target_link_libraries(app PRIVATE "${slint_staticlib}")
