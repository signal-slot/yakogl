// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A read at a run-time index of a mediump varying array in a fragment
//! shader (dEQP-GLES2 `shaders.indexing.varying_array.{float,vec2,vec3}_
//! {static,dynamic}_write_dynamic_read`; plan #494 item fix-idx3-varying,
//! form A of design-idx3-varying).
//!
//! `nir_lower_indirect_derefs` turns `var[ui_one]` into a ladder of selects
//! on the index's 32-bit compares (`idx < 1`, `idx < 3`, `idx < 2` for four
//! elements). Unlike the read of a mediump local (`tests/mali_idx_read16.rs`)
//! the sides are the varying's fp32 lanes as loaded, so each rung is a
//! 32-bit select, `CSEL.u32`, and the next rung selects between the last
//! rung's selects. lower_precision's `f2fmp` stands on the element read:
//! each lane of the read is narrowed alone after the last rung
//! (`FADD.f32 r1.h0, r1^, 0x0.neg`), and two narrowed lanes are paired by
//! `MKVEC.v2i16` where an fp16 operation reads them:
//!
//! ```text
//! ICMP_OR.s32.lt.m1 r1, u2.w0, 0x1000000.b3, r0
//! LD_VAR_BUF_IMM.f32.slot0.v4.src_f32.center.store.wait0 @r2:r3:r4:r5, r61, index:0x0
//! CSEL.u32.eq r6, r1, 0x0, r4, r2
//! CSEL.u32.eq r1, r1^, 0x0, r5, r3
//! ...
//! CSEL.u32.eq r6, r13, 0x0, r12^, r6^
//! CSEL.u32.eq r1, r13^, 0x0, r7^, r1^
//! FADD.f32 r6.h0, r6^, 0x0.neg
//! FADD.f32 r1.h0, r1^, 0x0.neg
//! ...
//! MKVEC.v2i16 r1, r6^.h0, r1^.h0
//! ```
//!
//! The walk's `Bcsel` arm (nir_fs/instr_int.rs) makes the 32-bit rungs and
//! the narrowings, the program taking the route of the fp16 read ladder
//! (`read16`); `vectorize16`'s `int_pair16` (nir_fs/vector16.rs) pairs the
//! narrowed lanes. The link packs the array (float[4] into one slot, vec2[4]
//! into two, vec3[4] into three contiguous slots): `var[1].x` of `vec3` is
//! slot 0's `.w`.
//!
//! The references were drawn on Mesa 26.2.1's drm-shim with
//! `tools/mali/deqp_ref.sh --instrument shim` from the pairs dEQP writes:
//!
//! * `float_s_d`, `vec2_s_d`, `vec3_s_d`
//!   (`varying_array.<type>_static_write_dynamic_read`; a `_dynamic_write`
//!   case's fragment shader is the same), `vec2_sl_d`
//!   (`vec2_static_loop_write_dynamic_read`) and `float_dl_d`
//!   (`float_dynamic_loop_write_dynamic_read`), whose vertex loops are
//!   compared too: byte-equal ([`MATCHED`]).
//! * `vec4_s_d` (`vec4_static_write_dynamic_read`): each element has a slot
//!   of its own and Mesa reads it in an `if` tree of loads
//!   (`BRANCHZ.eq.reconverge`, no `CSEL`; design-idx3-varying's form B). Ours
//!   is the `CSEL.u32` ladder over all four loads, the same values: it
//!   compiles, NOT Mesa's words ([`DIFFERS`]).
//! * `struct_member_d` (`struct.local.array_member_dynamic_index_fragment`,
//!   a struct's `float b[3]` set from `v_coords` lanes and read at run-time
//!   indices into the colour): the fragment ladder is Mesa's, but Mesa puts
//!   the narrowings of the three reads together after the last select, and
//!   loads only the three lanes read (`.v3`), whose varying the vertex
//!   shader stores alone. It compiles, NOT Mesa's words ([`DIFFERS`]).
//!
//! Not this test: every `_dynamic_loop_read` case, whose loop Mesa unrolls
//! by the array's bound (form C), still refused.
//!
//! `contract` checks every `deqp_idx_varying_*` reference on disk
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_idx_varying
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// References whose pair compiles and matches Mesa's words byte for byte.
const MATCHED: &[&str] = &["float_dl_d", "float_s_d", "vec2_s_d", "vec2_sl_d", "vec3_s_d"];

/// References whose pair compiles with words that are not Mesa's (see the
/// header): moved to [`MATCHED`] when they are.
const DIFFERS: &[&str] = &["struct_member_d", "vec4_s_d"];

fn full(name: &str) -> String {
    format!("deqp_idx_varying_{name}")
}

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&full(name));
    }
}

/// The contract of every `deqp_idx_varying_*` reference
/// (`mali_ref::assert_contract`): [`MATCHED`] stay byte-equal, [`DIFFERS`]
/// keep compiling.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_idx_varying_", MATCHED, DIFFERS);
}
