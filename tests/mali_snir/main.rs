// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! in host tests: each module is one shape or family of it.
//!
//! The modules of this directory are one test target: one link and one
//! process for all of them in each row that runs it, where each was its own
//! binary before (issue #33182). A new test of the shader NIR path is a
//! module here: `mod <name>;` below and <name>.rs in this directory, with
//! no gate line of its own (the target's row is the line below). A test
//! that also runs with `report-es2` is a module of
//! tests/mali_snir_report_es2/.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process: a
//! module serialises its compiles with the library's re-entrant
//! `store::test_lock()` (as mali_ref's `route` does), never with a mutex of
//! its own, which would not keep out another module's compile or
//! `forget_compiled`.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod aggsel;
mod argument_index;
mod atanmp;
mod barecall;
mod body_start;
mod boolvec;
mod branch_call;
mod builtin_order;
mod builtinconst;
mod bvec_allany;
mod cfold3_vec3;
mod cfold5;
mod cfrand38;
mod comb15;
mod comb71;
mod compare_order;
mod const_exprs;
mod constfold;
mod cr1;
mod cs16;
mod cubeharn;
mod degrad;
mod discard;
mod es2;
mod explog;
mod faceforward;
mod fcflow_r0;
mod fne_order;
mod fopform_s0;
mod frag20;
mod fsarith2_6;
mod fsignc;
mod fsopform;
mod fspair;
mod fsplit_b;
mod fsproj;
mod fsrcp;
mod fstransc;
mod func_agg;
mod geom;
mod glcel;
mod glcfif;
mod glmark2_cel;
mod glsv;
mod graft_place;
mod graft_swzk;
mod iand16;
mod idiv;
mod intcond44;
mod inv_varying;
mod invar;
mod invariance;
mod invariant;
mod invtrig;
mod ivtex_fau;
mod leftopen_c1;
mod localarray;
mod localstruct;
mod loop_cap;
mod loopbrk;
mod m4_cf;
mod m4forms;
mod mali_deqp_matched_b2;
mod mali_deqp_opform2;
mod mali_deqp_snir_bodies;
mod mat4_out;
mod matched;
mod matcompmult;
mod matconst;
mod matconst_local;
mod matgraft;
mod mathfn;
mod matop;
mod matparam;
mod matrix_element;
mod matshared;
mod optvar_uelem;
mod plain_exprs;
mod plain_programs;
mod posvaryres;
mod projw;
mod prroute1;
mod prroute2;
mod prroute3;
mod random_shaders;
mod random_vertex55;
mod reassoc;
mod retloop;
mod returns;
mod routegap;
mod rows16;
mod s1_bcd;
mod sampler_after_struct;
mod sampler_instruct;
mod sampler_params;
mod sampler_struct;
mod scope;
mod sdyn_local;
mod sel_misc;
mod sncf;
mod sncf2;
mod sncf3;
mod sncf4;
mod sndyn;
mod snir206;
mod snir206b;
mod snloc;
mod snmo;
mod snmp;
mod snrf;
mod snsa;
mod snsb;
mod snsc;
mod snsd;
mod snse;
mod snsf;
mod snsg;
mod snsh;
mod snsi;
mod snsj;
mod snsk;
mod snsl;
mod snsm;
mod snsn;
mod snso;
mod snsp;
mod snsq;
mod snsq_f80;
mod snsr;
mod snss;
mod snst;
mod snsu;
mod snsv;
mod snsw;
mod snsx;
mod snsy;
mod snsz;
mod snvm;
mod splitlanes;
mod ssv;
mod stmt_misc;
mod struct_dloop;
mod struct_dynidx;
mod struct_sampler;
mod struct_uniform;
mod structeq;
mod structidx;
mod structuni;
mod swizswiz;
mod swizswiz2;
mod swzswz;
mod sysval;
mod tan;
mod tex_args;
mod tex_ublock;
mod tmpdyn;
mod tmploop;
mod trigfold;
mod uapi_random;
mod ubo;
mod ubo_loads;
mod uniidx;
mod uniidx_mat;
mod uniidx_mp;
mod uniidx_types;
mod varying_arrays;
mod varying_dynread;
mod varying_lanes;
mod varying_order;
mod varyings_uniarray;
mod vec_idx;
mod vertex_g3;
mod vs_tex;
mod vskern;
mod vstex;
mod vswidek_av87;
