// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The guards (guards*.rs) on shaders with their triggers.

extern crate std;
use std::vec;

use super::super::tests::{load, store, var};
use super::super::{mode, parse, Builder, Ix, NirIndex, NirIntrinsic, NirOp, Shader, Stage};
use super::guards_alu::{int64_native, no_64bit_value, no_lower_alu_op, no_pack_op};
use super::guards_io::{constant_io_offsets, contiguous_write_masks, full_store_masks};
use super::guards_vars::{no_constant_local_array, no_deref_left_but_uniform};
use super::vs_tests::refused;
use crate::shaderc::online::arena::Arena;

// ---- the guards a whole run meets later than an earlier refusal; each
// called on a shader with its trigger ----

pub(super) fn with_shader(f: &mut dyn FnMut(&mut Shader)) {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    f(&mut sh);
}

/// A local `float t[2]` filled with constants at constant indices and
/// read at an index known at run time: Mesa's link makes it a hidden
/// uniform (`nir_lower_const_arrays_to_uniforms`), which is refused; a
/// store of a value that is not a constant keeps it a temporary.
#[test]
fn a_constant_local_array_is_refused() {
    let text = |value: &str| {
        let t = std::format!(
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {{
    decl_var  INTERP_MODE_NONE none highp float[2] t
    block b0:  // preds:
    32    %0 = deref_var &a_pos (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = load_const (0x00000000 = 0.000000)
    32    %3 = load_const (0x3f800000 = 1.000000)
{value}    32    %5 = deref_var &t (function_temp highp float[2])
    32    %6 = deref_array &(*%5)[0] (function_temp highp float)  // &t[0]
               @store_deref (%6, %4) (wrmask=x, access=none)
    32    %7 = f2i32 %1.x
    32    %8 = deref_array &(*%5)[%7] (function_temp highp float)  // &t[%7]
    32    %9 = @load_deref (%8) (access=none)
    32x4 %10 = vec4 %9, %9, %9, %9
    32   %11 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%11, %10) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
        );
        std::boxed::Box::leak(t.into_boxed_str())
    };
    let guard = |t: &'static str| {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let sh = parse::shader(&arena, Stage::Vertex, t);
        no_constant_local_array(&sh, "nir_lower_const_arrays_to_uniforms")
    };
    assert_eq!(
        guard(text("    32    %4 = load_const (0x40000000 = 2.000000)\n")),
        refused(
            "nir_lower_const_arrays_to_uniforms",
            "a constant local array (it becomes a hidden uniform, issue #11939)"
        )
    );
    assert_eq!(guard(text("    32    %4 = fmul %1.y, %3\n")), Ok(()));
}

/// The guard's table is sized from the shader (Mesa's `var_infos`): with
/// 300 locals declared before it, the constant array is still found, and
/// so many variables alone are no refusal.
#[test]
fn the_constant_local_array_guard_walks_past_256_variables() {
    let text = |value: &str| {
        let mut locals = std::string::String::new();
        for k in 0..300 {
            locals.push_str(&std::format!("    decl_var  INTERP_MODE_NONE none highp float u{k}\n"));
        }
        let t = std::format!(
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {{
{locals}    decl_var  INTERP_MODE_NONE none highp float[2] t
    block b0:  // preds:
    32    %0 = deref_var &a_pos (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = load_const (0x00000000 = 0.000000)
    32    %3 = load_const (0x3f800000 = 1.000000)
{value}    32    %5 = deref_var &t (function_temp highp float[2])
    32    %6 = deref_array &(*%5)[0] (function_temp highp float)  // &t[0]
               @store_deref (%6, %4) (wrmask=x, access=none)
    32    %7 = f2i32 %1.x
    32    %8 = deref_array &(*%5)[%7] (function_temp highp float)  // &t[%7]
    32    %9 = @load_deref (%8) (access=none)
    32x4 %10 = vec4 %9, %9, %9, %9
    32   %11 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%11, %10) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
        );
        std::boxed::Box::leak(t.into_boxed_str())
    };
    let guard = |t: &'static str| {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let sh = parse::shader(&arena, Stage::Vertex, t);
        assert!(sh.num_vars() > 300, "the locals are the shader's variables");
        let used = arena.used();
        let got = no_constant_local_array(&sh, "nir_lower_const_arrays_to_uniforms");
        assert_eq!(arena.used(), used, "the table is given back to the arena");
        got
    };
    assert_eq!(
        guard(text("    32    %4 = load_const (0x40000000 = 2.000000)\n")),
        refused(
            "nir_lower_const_arrays_to_uniforms",
            "a constant local array (it becomes a hidden uniform, issue #11939)"
        )
    );
    assert_eq!(guard(text("    32    %4 = fmul %1.y, %3\n")), Ok(()));
}

#[test]
fn the_deref_guards_name_their_triggers() {
    with_shader(&mut |sh| {
        let t = var(sh, mode::FUNCTION_TEMP, 4, 1, "t");
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let d = b.deref_var(t).unwrap();
        let c = b.load_const(32, &[0; 4]).unwrap();
        store(&mut b, d, c, 4, 0xf);
        load(&mut b, d, 4);
        assert_eq!(
            no_deref_left_but_uniform(sh, "gl_nir_lower_buffers"),
            Ok(()),
            "a temporary's deref is not a block's"
        );
    });
    with_shader(&mut |sh| {
        let v = var(sh, mode::SYSTEM_VALUE, 1, 0, "gl_VertexID");
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        b.deref_var(v).unwrap();
        assert_eq!(
            no_deref_left_but_uniform(sh, "gl_nir_lower_buffers"),
            Ok(()),
            "a system value's deref is not a block's"
        );
    });
}

#[test]
fn the_alu_guards_name_their_triggers() {
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm(32, 1).unwrap();
        let y = b.imm(32, 2).unwrap();
        let v = b.alu(NirOp::Vec2, &[x.into(), y.into()]).unwrap();
        b.alu(NirOp::Pack64_2x32, &[v.into()]).unwrap();
        assert_eq!(no_pack_op(sh, "nir_lower_pack"), refused("nir_lower_pack", "a pack or unpack operation"));
        assert_eq!(no_64bit_value(sh, "nir_lower_int64"), refused("nir_lower_int64", "a 64-bit value"));
        assert_eq!(int64_native(sh, "nir_lower_int64"), Ok(()));
    });
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm(64, 1).unwrap();
        /* a 64-bit mov has no lowering class: it stays */
        b.alu(NirOp::Mov, &[x.into()]).unwrap();
        assert_eq!(int64_native(sh, "nir_lower_int64"), Ok(()));
        let mut b = Builder::at(sh, at);
        b.alu(NirOp::Imul, &[x.into(), x.into()]).unwrap();
        assert_eq!(
            int64_native(sh, "nir_lower_int64"),
            refused("nir_lower_int64", "a 64-bit operation it lowers (only iadd and isub stay on v10)")
        );
    });
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm(32, 1).unwrap();
        b.alu(NirOp::BitfieldReverse, &[x.into()]).unwrap();
        assert_eq!(
            no_lower_alu_op(sh, "nir_lower_alu"),
            refused("nir_lower_alu", "a bit-count or bit-reverse operation")
        );
    });
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm(32, 7).unwrap();
        b.alu(NirOp::UmulHigh, &[x.into(), x.into()]).unwrap();
        assert_eq!(
            no_lower_alu_op(sh, "nir_lower_alu"),
            refused("nir_lower_alu", "a umul_high (the lowering of a multiply-high is not ported)")
        );
    });
}

#[test]
fn the_store_guards_name_their_triggers() {
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let v = b.load_const(32, &[0; 4]).unwrap();
        let a = b.imm(64, 0).unwrap();
        b.intrinsic(
            NirIntrinsic::StoreGlobal,
            4,
            0,
            &[v, a],
            &[Ix::Set(NirIndex::WriteMask, 0b101), Ix::Set(NirIndex::AlignMul, 4)],
        )
        .unwrap();
        assert_eq!(
            contiguous_write_masks(sh, "nir_lower_wrmasks"),
            refused("nir_lower_wrmasks", "a store_global or store_scratch of part of its value")
        );
        assert_eq!(
            full_store_masks(sh, "nir_opt_shrink_stores"),
            refused("nir_opt_shrink_stores", "a store of more components than it writes")
        );
    });
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm(32, 1).unwrap();
        let off = b.alu(NirOp::Iadd, &[x.into(), x.into()]).unwrap();
        let v = b.imm(32, 0).unwrap();
        b.intrinsic(NirIntrinsic::StoreOutput, 1, 0, &[v, off], &[Ix::Set(NirIndex::WriteMask, 1)]).unwrap();
        assert_eq!(
            constant_io_offsets(sh, "nir_lower_io_indirect_loads"),
            refused("nir_lower_io_indirect_loads", "an IO access at a run-time offset")
        );
    });
}
