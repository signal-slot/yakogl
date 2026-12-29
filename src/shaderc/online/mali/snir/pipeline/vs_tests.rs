// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex shader's run (vs.rs) on hand shaders: what goes through and
//! what is refused.

extern crate std;
use std::vec;

use super::super::io_link::VaryingLink;
use super::super::link_varyings;
use super::super::{parse, PassError, Stage};
use super::{vertex, Options, Variant};
use crate::shaderc::online::arena::Arena;

/// The vertex shader `gl_Position = a_pos;` at the `ssa` point, as
/// Mesa prints it (algfold_189_half), with `extra` lines before the
/// store and `decls` more declarations.
pub(super) fn vs(decls: &str, extra: &str) -> &'static str {
    let t = std::format!(
        "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
{decls}impl main {{
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
{extra}               @store_deref (%0, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
    );
    std::boxed::Box::leak(t.into_boxed_str())
}

/// The places of two varyings the link leaves where they are: VAR0 and
/// VAR1, each a vec4 of its own slot.
const IN_PLACE: [link_varyings::Place; 2] = [in_place(0), in_place(1)];

const fn in_place(n: i32) -> link_varyings::Place {
    let location = link_varyings::VARYING_SLOT_VAR0 + n;
    link_varyings::Place { temp: location, fin: link_varyings::Final { location, frac: 0, comps: 4, packed: false } }
}

/// The link facts of a program whose varyings are highp vec4s at VAR0
/// and VAR1 in both stages, or with `None` the precisions not known.
pub(super) fn opts<'o>(fs_precision: Option<&'o [(u8, u8)]>) -> Options<'o> {
    const VS_PRECISION: [(u8, u8, u8); 2] = [(32, 0, 1), (33, 0, 1)];
    Options { arch: 10, link: VaryingLink { fs_precision, vs_precision: Some(&VS_PRECISION), places: Some(&IN_PLACE) } }
}

pub(super) const HIGHP: Option<&[(u8, u8)]> = Some(&[(32, 1), (33, 1)]);

pub(super) fn run(text: &'static str, fs: Option<&'static str>, o: &Options) -> Result<(), PassError> {
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, text);
    let mut fbuf = vec![0u8; 1 << 22];
    let farena = Arena::new(&mut fbuf);
    let mut fsh = fs.map(|t| parse::shader(&farena, Stage::Fragment, t));
    vertex(&mut sh, fsh.as_mut(), Variant::Position, o, None)
}

pub(super) fn refused(pass: &'static str, shape: &'static str) -> Result<(), PassError> {
    Err(PassError::Refused { pass, shape })
}

#[test]
fn the_plain_position_goes_through() {
    assert_eq!(run(vs("", ""), None, &opts(HIGHP)), Ok(()));
}

#[test]
fn an_op_outside_reachable_is_refused() {
    let t = vs("", "    32x4  %3 = bit_count %2\n");
    assert_eq!(
        run(t, None, &opts(HIGHP)),
        refused("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
    );
}

/// The same store twice: `nir_opt_copy_prop_vars` removes the second
/// (the output already holds the value), and the shader is the plain
/// position's.
#[test]
fn an_output_stored_twice_goes_through() {
    let t = vs("", "               @store_deref (%0, %2) (wrmask=xyzw, access=none)\n");
    assert_eq!(run(t, None, &opts(HIGHP)), Ok(()));
}

/// A varying the fragment shader does not declare keeps location -1
/// (`remove_unused_shader_inputs_and_outputs` would make it a
/// temporary).
/// An output the link does not pair (location -1, printed `~0`)
/// becomes a temporary (`remove_unused_shader_inputs_and_outputs`)
/// whose store goes: the shader is the plain position's.
#[test]
fn an_unpaired_output_goes_away() {
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (~0, 0, 0)\n",
        "    32    %3 = deref_var &v (shader_out highp vec4)\n               @store_deref (%3, %2) (wrmask=xyzw, access=none)\n",
    );
    let printed = |text: &'static str| {
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, text);
        vertex(&mut sh, None, Variant::Position, &opts(HIGHP), None).map(|_| parse::printed(&mut sh))
    };
    let plain = printed(vs("", "")).expect("the plain position goes through");
    assert_eq!(printed(t), Ok(plain));
}

/// The point size passes `nir_opt_varyings` untouched and is stored
/// through an `f2f16` (its slot is 16-bit in the layout,
/// `pan_nir_resize_varying_io`), which the late passes fold into a
/// 16-bit constant for the position variant's point size store (as
/// Mesa's prints of psiz_copy_const).
#[test]
fn a_point_size_is_stored_in_16_bits() {
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp float gl_PointSize (VARYING_SLOT_PSIZ.x, 0, 0)\n",
        "    32    %3 = deref_var &gl_PointSize (shader_out highp float)
    32    %4 = load_const (0x3f800000 = 1.000000)
               @store_deref (%3, %4) (wrmask=x, access=none)\n",
    );
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    assert_eq!(vertex(&mut sh, None, Variant::Position, &opts(HIGHP), None), Ok(()));
    let text = parse::printed(&mut sh);
    assert!(text.contains("16    %31 = load_const (0x3c00 = 1.000000 = 15360)"), "{text}");
    assert!(text.contains("@store_global_psiz_pan (%31 (0x3c00), %30)"), "{text}");
}

/// On arch 7 a vertex shader that writes gl_PointSize has no IDVS
/// (bi_should_idvs, bifrost_nir.c:1181-1183): its IDVS variants are
/// refused by name, its one program (`Variant::None`) has the attribute
/// stores without the `if` on the variant; a shader with IDVS refuses
/// `Variant::None`.
#[test]
fn a_point_size_means_no_idvs_on_arch_7() {
    use super::super::parse;
    use super::{IDVS, NO_IDVS};
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp float gl_PointSize (VARYING_SLOT_PSIZ.x, 0, 0)\n",
        "    32    %3 = deref_var &gl_PointSize (shader_out highp float)
    32    %4 = load_const (0x3f800000 = 1.000000)
               @store_deref (%3, %4) (wrmask=x, access=none)\n",
    );
    let o = Options { arch: 7, ..opts(HIGHP) };
    assert_eq!(run(t, None, &o), refused("bi_should_idvs", NO_IDVS));
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    assert_eq!(vertex(&mut sh, None, Variant::Varying, &o, None), refused("bi_should_idvs", NO_IDVS));
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    assert_eq!(vertex(&mut sh, None, Variant::None, &o, None), Ok(()));
    let text = parse::printed(&mut sh);
    assert!(!text.contains("load_shader_output_pan") && !text.contains("if "), "{text}");
    assert_eq!(text.matches("@store_global_cvt_pan").count(), 2, "{text}");
    let mut sh = parse::shader(&arena, Stage::Vertex, vs("", ""));
    assert_eq!(vertex(&mut sh, None, Variant::None, &o, None), refused("bi_should_idvs", IDVS));
}

/// The plain position on arch 7 goes through, and the Valhall selection
/// refuses the shader it gives (`Shader::lowered_for`): no Bifrost back
/// end.
#[test]
fn the_valhall_selection_refuses_an_arch_7_shader() {
    use super::super::super::prog;
    use super::super::select;
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, vs("", ""));
    let o = Options { arch: 7, ..opts(HIGHP) };
    assert_eq!(vertex(&mut sh, None, Variant::Position, &o, None), Ok(()));
    assert_eq!(sh.lowered_for, Some(7));
    let mut sbuf = vec![0u8; 1 << 22];
    let scratch = Arena::new(&mut sbuf);
    let mut p = prog(&scratch).unwrap();
    assert_eq!(
        select::vs_variant(&mut p, &mut sh, &scratch).map(|_| ()),
        refused("bi_emit_instr", "a shader lowered for Bifrost (arch below 9): no Bifrost back end")
    );
}
