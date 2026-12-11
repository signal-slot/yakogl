// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The host tests of the pure V3D 7.1 modules (`admit71` to `zskeep71`,
//! `frame71`, `backend71tex`) and of the files the Pi 5's images are built
//! from. They call no GL entry point and touch no state of the library, so
//! their result is the same in every feature set: they are built and run
//! once, in the library's tests of the `gpu-v3d71` set (src/v3d/mod.rs),
//! against the library's own copy of each module.
//!
//! `cargo test --no-default-features --features
//! host-test,gpu-v3d71,shaderc-online,no-shader-table --lib v3d::tests71`
//!
//! Each file is a module of its own. A file that writes a scratch directory
//! names it by the process id: the library test binaries of several feature
//! sets run at once and share build/test-tmp.

#[path = "../../../tests/v3d71_clif/mod.rs"]
mod v3d71_clif;

mod v3d71_admit;
mod v3d71_attr;
mod v3d71_backend71;
mod v3d71_backend71_cases;
mod v3d71_backend71_shapes;
mod v3d71_backend71_tex;
mod v3d71_cjob_fragstate;
mod v3d71_clear_cases;
mod v3d71_clearplan;
mod v3d71_compose;
mod v3d71_compose2;
mod v3d71_compose3;
mod v3d71_compose4;
mod v3d71_compose5;
mod v3d71_cube;
mod v3d71_cube_packed;
mod v3d71_deqp_cmake;
mod v3d71_deqp_rpi5_conf;
mod v3d71_deqp_rpi5_formats;
mod v3d71_draw;
mod v3d71_ffi;
mod v3d71_fill;
mod v3d71_fmt;
mod v3d71_fragops_pins;
mod v3d71_frame;
mod v3d71_gl_tex;
mod v3d71_glmark2_cmake;
mod v3d71_glmark2_rpi5_conf;
mod v3d71_gltest_endline;
mod v3d71_ident;
mod v3d71_job71_cfgbits;
mod v3d71_job71_fixed;
mod v3d71_limits;
mod v3d71_mip;
mod v3d71_mrt4;
mod v3d71_nostd_scan;
mod v3d71_osal_hubid;
mod v3d71_pi5_tree;
mod v3d71_prim;
mod v3d71_record;
mod v3d71_refuse;
mod v3d71_refuse67;
mod v3d71_rpi5_markers;
mod v3d71_rt;
mod v3d71_sampler;
mod v3d71_slices;
mod v3d71_stencilops;
mod v3d71_texfill;
mod v3d71_texfix;
mod v3d71_texfmt;
mod v3d71_texglue;
mod v3d71_texstate;
mod v3d71_texuni;
mod v3d71_tfuplan;
mod v3d71_uniform;
mod v3d71_zskeep;
