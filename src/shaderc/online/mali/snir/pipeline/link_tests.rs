// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The link of a vertex shader with a fragment shader (link.rs, vs.rs) on
//! hand shaders: the varyings' places and what `nir_opt_varyings` moves.

extern crate std;
use std::vec;

use super::super::io_link;
use super::super::link_varyings;
use super::super::{mode, parse, Stage};
use super::vs_tests::{opts, refused, run, vs, HIGHP};
use super::{vertex, Variant};
use crate::shaderc::online::arena::Arena;

/// The fragment shader `gl_FragColor = <expr>;` at the `ssa` point
/// (alu_fsat's print with its input declared), reading the highp
/// varyings `v` (VAR0) and, with `w`, `w` (VAR1): `expr` is the value
/// stored, `%2` the load of `v` and `%4` the load of `w`.
fn fs(w: bool, extra: &str, value: &str) -> &'static str {
    let decl_w =
        if w { "decl_var shader_in INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)\n" } else { "" };
    let load_w = if w {
        "    32    %3 = deref_var &w (shader_in highp vec4)\n    32x4  %4 = @load_deref (%3) (access=none)\n"
    } else {
        ""
    };
    let t = std::format!(
        "decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
{decl_w}decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {{
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
{load_w}{extra}               @store_deref (%0, {value}) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
    );
    std::boxed::Box::leak(t.into_boxed_str())
}

/// `gl_FragColor = v;`
fn fs_v() -> &'static str {
    fs(false, "", "%2")
}

fn varying(extra: &str) -> &'static str {
    vs(
        "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)\n",
        &std::format!("    32    %3 = deref_var &v (shader_out highp vec4)\n{extra}"),
    )
}

const STORE_V: &str = "               @store_deref (%3, %2) (wrmask=xyzw, access=none)\n";

#[test]
fn unknown_fragment_precisions_are_refused() {
    assert_eq!(
        run(varying(STORE_V), Some(fs_v()), &opts(None)),
        refused("nir_link_varying_precision", "the fragment shader's input precisions are not known")
    );
}

#[test]
fn an_unknown_fragment_shader_is_refused() {
    assert_eq!(
        run(varying(STORE_V), None, &opts(HIGHP)),
        refused("nir_opt_varyings", "the fragment shader is not known")
    );
}

/// `gl_FragColor = v;` with an operation `reachable_only` refuses beside
/// it: the fragment shader is refused at `fragment_at_link`, before the
/// link.
fn fs_refused() -> &'static str {
    fs(false, "    32x4  %3 = bit_count %2\n", "%2")
}

/// A vertex shader that stores a generic varying needs the fragment
/// shader: when that one is refused before the link, its refusal is the
/// program's, not "the fragment shader is not known" (vs.rs; product-route
/// -find P2, tests/mali_snir_prroute2.rs).
#[test]
fn a_fragment_refusal_before_the_link_is_the_program_s() {
    assert_eq!(
        run(varying(STORE_V), Some(fs_refused()), &opts(HIGHP)),
        refused("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
    );
}

/// A vertex shader with no generic varying links alone
/// (`opt_varyings_alone`): the fragment shader's refusal does not matter.
#[test]
fn a_fragment_refusal_does_not_stop_a_vertex_shader_without_a_varying() {
    assert_eq!(run(vs("", ""), Some(fs_refused()), &opts(HIGHP)), Ok(()));
}

#[test]
fn a_varying_of_the_position_goes_through() {
    assert_eq!(run(varying(STORE_V), Some(fs_v()), &opts(HIGHP)), Ok(()));
}

#[test]
fn unknown_final_places_are_refused() {
    let mut o = opts(HIGHP);
    o.link.places = None;
    assert_eq!(
        run(varying(STORE_V), Some(fs_v()), &o),
        refused("gl_nir_link_varyings", "a varying whose final place is not known")
    );
}

/// The final places sort the outputs again: a vec3 and a vec4 the link
/// paired in that order (VAR0, VAR1) end vec4 first (VAR0, VAR1:
/// gm2_nbshrf_8, Mesa's prints at the `ssa` point and after
/// `nir_lower_io_vars_to_temporaries`), and `nir_lower_io_passes`'
/// `nir_sort_variables_by_location` puts them in that order, the derefs
/// with them.
#[test]
fn the_final_places_sort_the_outputs() {
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp vec3 vn (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 vp (VARYING_SLOT_VAR1.xyzw, 0, 0)\n",
        "    32    %3 = deref_var &vn (shader_out highp vec3)
    32x3  %4 = mov %2.xyz
               @store_deref (%3, %4) (wrmask=xyz, access=none)
    32    %5 = deref_var &vp (shader_out highp vec4)
               @store_deref (%5, %2) (wrmask=xyzw, access=none)\n",
    );
    let place = |temp, location, comps| link_varyings::Place {
        temp,
        fin: link_varyings::Final { location, frac: 0, comps, packed: false },
    };
    let places = [place(32, 33, 3), place(33, 32, 4)];
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    assert_eq!(link_varyings::assign_final_varying_locations(&mut sh, Some(&places)), Ok(true));
    assert_eq!(io_link::sort_variables_by_location(&mut sh, mode::SHADER_OUT), Ok(true));
    let outputs: std::vec::Vec<(&str, i32)> = (0..sh.num_vars())
        .map(super::super::VarId)
        .filter(|&v| sh.var(v).mode == mode::SHADER_OUT)
        .map(|v| (sh.var(v).name, sh.var(v).location))
        .collect();
    assert_eq!(outputs, [("gl_Position", 0), ("vp", 32), ("vn", 33)]);
    assert_eq!(io_link::sort_variables_by_location(&mut sh, mode::SHADER_OUT), Ok(false));
    /* every deref names a variable still in the list */
    for i in sh.block_instrs(sh.start_block()) {
        if let super::super::Kind::Deref(d) = sh.instr(i).kind {
            assert_eq!(sh.var(d.var).mode, d.modes, "{}", sh.var(d.var).name);
        }
    }
}

/// A scalar product of a varying by a constant moves into the vertex
/// shader (`backward_inter_shader_code_motion`): the vertex shader
/// stores the product, which `nir_opt_algebraic` makes `x + x`.
#[test]
fn link_motion_moves_a_product() {
    let f = fs(
        false,
        "    32    %3 = load_const (0x40000000 = 2.000000)\n    32    %4 = fmul %2.x, %3 (2.000000)\n    32x4  %5 = vec4 %4, %4, %4, %4\n",
        "%5",
    );
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, varying(STORE_V));
    let mut fbuf = vec![0u8; 1 << 22];
    let farena = Arena::new(&mut fbuf);
    let mut fsh = parse::shader(&farena, Stage::Fragment, f);
    assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
    let text = parse::printed(&mut sh);
    assert!(text.contains(" = fadd %1.x, %1.x"), "{text}");
}

/// A varying of a constant moves into the fragment shader
/// (`propagate_uniform_expressions`): the vertex shader stores the
/// position only.
#[test]
fn a_constant_varying_leaves_the_vertex_shader() {
    let t = varying(
        "    32x4  %4 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)\n               @store_deref (%3, %4) (wrmask=xyzw, access=none)\n",
    );
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    let mut fbuf = vec![0u8; 1 << 22];
    let farena = Arena::new(&mut fbuf);
    let mut fsh = parse::shader(&farena, Stage::Fragment, fs_v());
    assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
    let text = parse::printed(&mut sh);
    assert!(!text.contains("VARYING_SLOT_VAR0"), "{text}");
}

/// A varying of a uniform is the same in every vertex: it becomes
/// flat (`tidy_up_convergent_varyings`, `compact_varyings`), which
/// leaves the vertex shader's store as it is.
#[test]
fn a_varying_the_same_in_every_vertex_goes_through() {
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp vec4 u (~0, 0, 0)\n",
        "    32    %3 = deref_var &v (shader_out highp vec4)
    32    %4 = deref_var &u (uniform highp vec4)
    32x4  %5 = @load_deref (%4) (access=none)
               @store_deref (%3, %5) (wrmask=xyzw, access=none)\n",
    );
    assert_eq!(run(t, Some(fs_v()), &opts(HIGHP)), Ok(()));
}

/// Two varyings of the same value (`deduplicate_outputs`): the second
/// one's store goes, its load reads the first.
#[test]
fn two_varyings_of_one_value_become_one() {
    let t = vs(
        "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)\n",
        "    32    %3 = deref_var &v (shader_out highp vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
    32    %4 = deref_var &w (shader_out highp vec4)
               @store_deref (%4, %2) (wrmask=xyzw, access=none)\n",
    );
    let f = fs(true, "    32x4  %5 = fadd %2, %4\n", "%5");
    let mut buf = vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, t);
    let mut fbuf = vec![0u8; 1 << 22];
    let farena = Arena::new(&mut fbuf);
    let mut fsh = parse::shader(&farena, Stage::Fragment, f);
    assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
    let text = parse::printed(&mut sh);
    assert!(!text.contains("VARYING_SLOT_VAR1"), "{text}");
}
