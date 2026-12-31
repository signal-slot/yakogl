// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The varyings' places ([`link_varyings`]) against Mesa's prints.
//!
//! A pair's `mesa` texts are what Mesa 26.2.1 printed for the two stages of
//! the program on the drm-shim (`NIR_DEBUG=print_vs` and `print_fs`,
//! tools/mali/drm_shim_ref.sh run): the IO `decl_var` lines of the first
//! print inside the link's first `gl_nir_opts` (after
//! `assign_initial_varying_locations`, before anything moves a varying),
//! and the impl of the last print before the first `nir_lower_vars_to_ssa`,
//! the point the translation stands for. The IO variables do not change
//! between the two prints (the passes in between touch no IO variable).

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir;
use super::from_ir_tests::normalise;
use super::link_varyings::{self, Placement, VARYING_SLOT_VAR0};
use super::print::{FRAG_RESULT_NAMES, VARYING_SLOT_NAMES, VERT_ATTRIB_NAMES};
use super::{mode, PassError, Shader, Stage, VarId};
use crate::shaderc::online::codegen;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The IO `decl_var` lines `nir_print_shader` writes for `sh`
/// (nir_print.c:3137-3150 and `print_var_decl`, :957-1048): the shader
/// inputs, then the outputs, each by location 0 to 127 and component; a
/// variable at location -1 is not written. For the stages here only: ES
/// 1.00 has no interpolation qualifier (`INTERP_MODE_NONE`), and every
/// IO variable is a float scalar or vector.
pub fn io_decls(sh: &Shader) -> String {
    let mut out = String::new();
    for (m, word) in [(mode::SHADER_IN, "shader_in"), (mode::SHADER_OUT, "shader_out")] {
        let mut vars: Vec<_> = (0..sh.num_vars())
            .map(|v| sh.var(VarId(v)))
            .filter(|v| v.mode == m && (0..128).contains(&v.location))
            .collect();
        vars.sort_by_key(|v| (v.location, v.location_frac));
        for v in vars {
            let loc = v.location as usize;
            let name = match (sh.stage, m) {
                (Stage::Vertex, mode::SHADER_IN) => VERT_ATTRIB_NAMES[loc].to_string(),
                (Stage::Fragment, mode::SHADER_OUT) => FRAG_RESULT_NAMES[loc].to_string(),
                _ if loc >= VARYING_SLOT_VAR0 as usize => format!("VARYING_SLOT_VAR{}", loc - 32),
                _ => VARYING_SLOT_NAMES[loc].to_string(),
            };
            let (n, cols) = (usize::from(v.ty.vec), usize::from(v.ty.cols.max(1)));
            let ty = match (n, cols) {
                (1, 1) => "float".to_string(),
                (_, 1) => format!("vec{n}"),
                _ if n == cols => format!("mat{n}"),
                _ => format!("mat{cols}x{n}"),
            };
            /* an array varying: `glsl_print_type`'s `[len]`; the lanes are
             * its element's (nir_print.c:1014-1028 reads `glsl_without_array`) */
            let ty = if v.ty.array > 0 { format!("{ty}[{}]", v.ty.array) } else { ty };
            let prec = ["", "highp ", "mediump ", "lowp "][usize::from(v.precision)];
            let f = usize::from(v.location_frac);
            /* the components (nir_print.c:1014-1028): `xyzw` up to four,
             * letters from `a` for more, none for 16 */
            let all = n * cols;
            let lanes = match all {
                16 => String::new(),
                5.. => format!(".{}", &"abcdefghijklmnop"[f..f + all]),
                _ => format!(".{}", &"xyzw"[f..f + all]),
            };
            out.push_str(&format!(
                "decl_var {word} INTERP_MODE_NONE none {prec}{ty} {} ({name}{lanes}, {}, 0)\n",
                v.name, v.driver_location
            ));
        }
    }
    out
}

/// The translation of `src` (stage `stage`) in the program with `partner`:
/// its IO `decl_var` lines and its printed impl, or its refusal.
fn translated(stage: u32, src: &str, partner: Option<&str>) -> Result<(String, String), PassError> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source_nir(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let other = if stage == SHC_STAGE_FRAGMENT { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let p =
            partner.map(|p| codegen::lower_source_nir(other, p.as_bytes(), &[], s).expect("the front end takes it"));
        let mut sh = from_ir::shader_of(&l.module, p.as_ref().map(|p| &p.module), &|_: &str| false, s)?;
        let io = io_decls(&sh);
        Ok((io, super::parse::printed(&mut sh)))
    })
    .expect("the scratch arena is free")
}

struct Pair {
    vs: &'static str,
    fs: &'static str,
    /// Mesa's IO lines and impl of the vertex shader, then the fragment
    /// shader's.
    mesa: [(&'static str, &'static str); 2],
}

const PAIRS: &[Pair] = &[
    /* the fragment shader reads two of three varyings: the vertex
     * shader's `b` is not paired (location -1, not printed) and `c` takes
     * the second temporary slot, not its declaration's third */
    Pair {
        vs: "attribute vec4 p; varying vec2 a; varying vec4 b; varying float c; \
             void main() { gl_Position = p; a = p.xy; b = p; c = p.z * 2.0; }",
        fs: "precision highp float; varying vec2 a; varying float c; void main() { gl_FragColor = vec4(a, c, 1.0); }",
        mesa: [
            (
                "\
decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 a (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR1.x, 0, 0)
",
                "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &p (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &a (shader_out highp vec2)
    32     %6 = deref_var &p (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x2   %8 = mov %7.xy
                @store_deref (%5, %8) (wrmask=xy, access=none)
    32     %9 = deref_var &b (shader_out highp vec4)
    32    %10 = deref_var &p (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &c (shader_out highp float)
    32    %13 = deref_var &p (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.z
    32    %16 = deref_var &const_temp (function_temp float)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = fmul %15, %17
                @store_deref (%12, %18) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
",
            ),
            (
                "\
decl_var shader_in INTERP_MODE_NONE none highp vec2 a (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
",
                "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxx
                @store_deref (%2, %5) (wrmask=w, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &a (shader_in highp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
    32x4   %9 = mov %8.xyxx
                @store_deref (%6, %9) (wrmask=xy, access=none)
    32    %10 = deref_var &vec_ctor (function_temp highp vec4)
    32    %11 = deref_var &c (shader_in highp float)
    32    %12 = @load_deref (%11) (access=none)
    32x4  %13 = mov %12.xxxx
                @store_deref (%10, %13) (wrmask=z, access=none)
    32    %14 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %15 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
                @store_deref (%14, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            ),
        ],
    },
    /* the two stages declare the varyings in other orders: the pairs
     * take the vertex shader's (`c` first); the fragment shader's `a` is
     * declared but not read, the vertex shader's `a` not written */
    Pair {
        vs: "attribute vec4 p; varying float c; varying vec2 a; varying vec4 b; \
             void main() { gl_Position = p; c = p.w * 2.0; b = p; }",
        fs: "precision highp float; varying vec4 b; varying vec2 a; varying float c; \
             void main() { gl_FragColor = b * c + vec4(2.0); }",
        mesa: [
            (
                "\
decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 b (VARYING_SLOT_VAR1.xyzw, 0, 0)
",
                "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &p (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &c (shader_out highp float)
    32     %6 = deref_var &p (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.w
    32     %9 = deref_var &const_temp (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = fmul %8, %10
                @store_deref (%5, %11) (wrmask=x, access=none)
    32    %12 = deref_var &b (shader_out highp vec4)
    32    %13 = deref_var &p (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            ),
            (
                "\
decl_var shader_in INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
",
                "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x40000000, 0x40000000, 0x40000000, 0x40000000) = (2.000000, 2.000000, 2.000000, 2.000000)
                @store_deref (%0, %1 (2.000000, 2.000000, 2.000000, 2.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &b (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &c (shader_in highp float)
    32     %6 = @load_deref (%5) (access=none)
    32x4   %7 = fmul %4, %6.xxxx
    32     %8 = deref_var &const_temp (function_temp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32x4  %10 = fadd %7, %9
                @store_deref (%2, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            ),
        ],
    },
];

/// Both stages of each pair: the IO lines and the impl are Mesa's.
#[test]
fn both_stages_have_mesa_s_varying_places() {
    for p in PAIRS {
        for (k, (stage, src, other)) in
            [(SHC_STAGE_VERTEX, p.vs, p.fs), (SHC_STAGE_FRAGMENT, p.fs, p.vs)].into_iter().enumerate()
        {
            let (io, text) = match translated(stage, src, Some(other)) {
                Ok(t) => t,
                Err(e) => panic!("{src}: refused: {e:?}"),
            };
            assert_eq!(io, p.mesa[k].0, "{src}");
            assert_eq!(normalise(&text), normalise(p.mesa[k].1), "{src}\n{text}");
        }
    }
}

/// The places by hand, and the refusals by name.
#[test]
fn the_pairs_and_the_refusals() {
    let place = |vs: &str, fs: &str| -> Result<Vec<(String, i32, i32)>, &'static str> {
        let _k = store::test_keep();
        store::with_scratch(|s| {
            let v = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], s).expect("the front end");
            let f = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s).expect("the front end");
            let p = Placement::of(&v.module, &f.module, s).map_err(|e| match e {
                PassError::Refused { shape, .. } => shape,
                PassError::Mali(_) => "the placement's own error",
            })?;
            let outs = v.module.outputs.iter().enumerate();
            let at_vs = |k: usize| p.location(SHC_STAGE_VERTEX, k);
            let at_fs = |name: &str| {
                f.module.inputs.iter().position(|d| d.name == name).map_or(-2, |k| p.location(SHC_STAGE_FRAGMENT, k))
            };
            Ok(outs
                .filter(|(_, d)| d.kind == crate::shaderc::online::ir::IoKind::Varying)
                .map(|(k, d)| (d.name.to_string(), at_vs(k), at_fs(d.name)))
                .collect())
        })
        .expect("the scratch arena is free")
    };
    let vs = "attribute vec4 p; varying float c; varying vec2 a; varying vec4 b; varying vec3 d; \
              void main() { gl_Position = p; c = p.x; a = p.xy; b = p; d = p.xyz; }";
    let fs = "precision highp float; varying vec3 d; varying vec4 b; varying float c; \
              void main() { gl_FragColor = vec4(d, c) + b; }";
    let want = |v: &[(&str, i32, i32)]| -> Vec<(String, i32, i32)> {
        v.iter().map(|(n, a, b)| (n.to_string(), *a, *b)).collect()
    };
    /* the vertex shader's order; `a` is no fragment input (-2 here) */
    assert_eq!(place(vs, fs), Ok(want(&[("c", 32, 32), ("a", -1, -2), ("b", 33, 33), ("d", 34, 34)])));
    /* what GLSL IR keeps of the fragment shader decides which are paired
     * (`varying_use.rs`); each body drawn on Mesa 26.2.1's drm-shim, the
     * places of the print inside the link's first round (of the vertex
     * stream where the fragment stream has none) */
    let vs = "attribute vec4 p; varying vec4 v; varying vec4 w; void main() { gl_Position = p; v = p; w = p; }";
    let w_only = &[("v", -1, -1), ("w", 32, 32)][..];
    let both = &[("v", 32, 32), ("w", 33, 33)][..];
    let v_only = &[("v", 32, 32), ("w", -1, -1)][..];
    for (body, pairs) in [
        /* a literal condition: the branch it takes */
        ("void main() { if (false) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        /* a `const` condition, and a constant expression of one
         * (do_if_simplification's constant_expression_value) */
        ("void main() { const bool k = false; if (k) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        ("const float c = 2.0; void main() { if (c * 0.5 > 2.0) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        /* a constant condition of a built-in Mesa folds with the host's
         * acosf, atanf or atan2f: glibc's values (fold_libm.rs) */
        ("void main() { if (acos(0.5) > 1.0) gl_FragColor = v; else gl_FragColor = w; }", v_only),
        ("void main() { if (atan(1.0) < 0.7) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        /* sin(1.0) is no exact case of fold_float: only the port folds it,
         * and a product with `mali-shader-nir` carries the same port
         * (varying_use.rs `libm`, #26444) */
        ("void main() { if (sin(1.0) > 0.84) gl_FragColor = v; else gl_FragColor = w; }", v_only),
        ("void main() { if (sin(1.0) < 0.84) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        ("void main() { if (atan(1.0, -1.0) > 2.0) gl_FragColor = v; else gl_FragColor = w; }", v_only),
        ("void main() { if (atan(-1.0, -1.0) > -2.0) gl_FragColor = v; else gl_FragColor = w; }", w_only),
        /* a max above a min's constant, with another operation between
         * the two: no tree of do_minmax_prune's */
        ("void main() { gl_FragColor = w * min(max(v.x, 2.0) * w.y, 1.0); }", both),
        /* not Mesa's places: a tree whose limits leave -1.0 alone, so GLSL
         * names neither varying at the link. Both keep a place here */
        ("uniform vec4 r; void main() { gl_FragColor = max(min(max(v, w), min(r, -1.0)), -1.0); }", both),
        /* an if with nothing in it goes, its condition with it */
        ("void main() { if (v.x > 0.5) {} gl_FragColor = w; }", w_only),
        /* an initializer's read stays (its assignment_tmp is read) */
        ("void main() { float t = v.x; gl_FragColor = w; }", both),
        /* a read stored in a local that is read */
        ("void main() { vec4 t; t = v; gl_FragColor = w + t; }", both),
        /* a local of main never read loses its assignments
         * (do_dead_code_unlinked), a global keeps them */
        ("void main() { vec4 t; t = v; gl_FragColor = w; }", w_only),
        ("vec4 g; void main() { g = v; gl_FragColor = w; }", both),
        /* the local's one read is in an if that goes before the count */
        ("void main() { vec4 t; t = v; if (t.x > 0.0) {} gl_FragColor = w; }", w_only),
        /* `t += v` reads t */
        ("void main() { vec4 t = w; t += v; gl_FragColor = w; }", both),
        /* an expression statement keeps no value, nor a constructor's
         * temporary it fills */
        ("void main() { v * w.x; gl_FragColor = w; }", w_only),
        ("void main() { vec4(v.xy, 0.0, 1.0); gl_FragColor = w; }", w_only),
        /* a dead store's constructor, built-in and ?: fill temporaries the
         * store reads, so their reads stay */
        ("void main() { vec4 t; t = vec4(v.xy, 0.0, 1.0); gl_FragColor = w; }", both),
        ("void main() { vec4 t; t = abs(v); gl_FragColor = w; }", both),
        ("void main() { float t; t = v.x > 0.5 ? 1.0 : w.y; gl_FragColor = w; }", both),
        /* a call is never removed: the callee's reads and the arguments
         * stay, whatever the result's store */
        ("float f() { return v.x; } void main() { float t; t = f(); gl_FragColor = w; }", both),
        ("float f(float x) { return 1.0; } void main() { float t; t = f(v.x); gl_FragColor = w; }", both),
        ("float f(float x) { float y; y = x; return 1.0; } void main() { gl_FragColor = w * f(v.x); }", both),
        /* do_lower_jumps removes what follows a return */
        ("void main() { gl_FragColor = w; if (w.x > 0.0) { return; gl_FragColor = v; } }", w_only),
    ] {
        let fs = format!("precision highp float; varying vec4 v; varying vec4 w; {body}");
        assert_eq!(place(vs, &fs), Ok(want(pairs)), "{body}");
    }
    for (vs, fs, what) in [
        /* do_minmax_prune: `clamp` is `min(max(x, lo), hi)`, and a lower
         * bound above the upper one makes `x` redundant; a max and a min of
         * two statements are joined by do_tree_grafting first (both drop
         * `v` on the drm-shim) */
        (
            vs,
            "precision highp float; varying vec4 v; varying vec4 w; \
             void main() { gl_FragColor = clamp(v, 1.0, 0.0) + w; }",
            "a max's constant at or above a min's",
        ),
        (
            vs,
            "precision highp float; varying vec4 v; varying vec4 w; \
             void main() { float t = max(v.x, 2.0); gl_FragColor = w * min(t, 1.0); }",
            "a max's constant at or above a min's",
        ),
        /* a constant condition of a built-in the scan does not fold
         * (radians, a body of Mesa's own): its value decides which varying
         * stays */
        (
            vs,
            "precision highp float; varying vec4 v; varying vec4 w; \
             void main() { if (radians(60.0) > 1.0) gl_FragColor = v; else gl_FragColor = w; }",
            "on which a varying's use depends",
        ),
        /* an ES 3.00 structure: one declaration per member, `s.a` */
        #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
        (
            "#version 300 es\nstruct S { vec2 a; float b; }; in vec4 p; out S s; \
             void main() { gl_Position = p; s.a = p.xy; s.b = p.z; }",
            "#version 300 es\nprecision highp float; struct S { vec2 a; float b; }; in S s; out vec4 c; \
             void main() { c = vec4(s.a, s.b, 1.0); }",
            "a varying of a structure",
        ),
        /* an array of one element has one declaration, as a plain varying */
        (
            "attribute vec4 p; varying float v[1]; void main() { gl_Position = p; v[0] = p.x; }",
            "precision highp float; varying float v; void main() { gl_FragColor = vec4(v); }",
            "with other types",
        ),
        (
            "attribute vec4 p; varying float v[2]; void main() { gl_Position = p; v[0] = p.x; v[1] = p.y; }",
            "precision highp float; varying float v[3]; void main() { gl_FragColor = vec4(v[0], v[1], 0.0, 1.0); }",
            "with other types",
        ),
        (
            "attribute vec4 p; varying mat2 m; void main() { gl_Position = p; m = mat2(p.xy, p.zw); }",
            "precision highp float; varying vec4 m; void main() { gl_FragColor = m; }",
            "with other types",
        ),
        (
            "attribute vec4 p; void main() { gl_Position = p; }",
            "precision highp float; varying vec4 v; void main() { gl_FragColor = v; }",
            "the vertex shader does not declare",
        ),
        (
            "attribute vec4 p; varying vec3 v; void main() { gl_Position = p; v = p.xyz; }",
            "precision highp float; varying vec4 v; void main() { gl_FragColor = v; }",
            "with other types",
        ),
    ] {
        match place(vs, fs) {
            Err(w) => assert!(w.contains(what), "{vs} / {fs}: {w}"),
            Ok(p) => panic!("{vs} / {fs}: placed {p:?}, not refused for {what:?}"),
        }
    }
    /* a matrix is one varying of one temporary slot, whatever it takes:
     * its further columns' declarations (`m[1]`) are not paired */
    let vs = "attribute vec4 p; varying vec2 a; varying mat2 m; varying float c; \
              void main() { gl_Position = p; a = p.xy; m = mat2(p.xy, p.zw); c = p.x; }";
    let fs = "precision highp float; varying vec2 a; varying mat2 m; varying float c; \
              void main() { gl_FragColor = vec4(m[0] + a, m[1].x, c); }";
    assert_eq!(place(vs, fs), Ok(want(&[("a", 32, 32), ("m", 33, 33), ("m[1]", -1, -1), ("c", 34, 34)])));
    /* so is an array, of matrices too */
    let vs = "attribute vec4 p; varying float v[2]; varying mat2 m[2]; \
              void main() { gl_Position = p; v[0] = p.x; v[1] = p.y; m[0] = mat2(p); m[1] = mat2(p.wzyx); }";
    let fs = "precision highp float; varying float v[2]; varying mat2 m[2]; \
              void main() { gl_FragColor = vec4(v[1], m[1][1].x, m[0][0]); }";
    let mut columns = std::vec![("v", 32, 32), ("v[1]", -1, -1), ("m", 33, 33)];
    columns.extend([("m[1]", -1, -1), ("m[2]", -1, -1), ("m[3]", -1, -1)]);
    assert_eq!(place(vs, fs), Ok(want(&columns)));
    /* a stage alone: refused when it uses a varying, else translated */
    let vs = "attribute vec4 p; varying vec4 v; void main() { gl_Position = p; v = p; }";
    match translated(SHC_STAGE_VERTEX, vs, None) {
        Err(PassError::Refused { pass, shape }) => {
            assert_eq!(pass, link_varyings::PASS);
            assert!(shape.contains("the program's other stage"), "{shape}");
        }
        other => panic!("{other:?}"),
    }
    let vs = "attribute vec4 p; varying vec4 v; void main() { gl_Position = p; }";
    assert!(translated(SHC_STAGE_VERTEX, vs, None).is_ok(), "a declared varying the stage never writes");
}

/// Varyings as (name, location, component).
type Places = Vec<(String, i32, u8)>;

/// Mesa's IO line of `line` as (name, location, component), the varyings
/// (`VARYING_SLOT_VAR<n>`) only.
fn varying_of(line: &str) -> Option<(String, i32, u8)> {
    let (head, loc) = line.rsplit_once(" (VARYING_SLOT_VAR")?;
    let name = head.rsplit(' ').next()?.to_string();
    let (n, frac) = slot_of(loc)?;
    Some((name, VARYING_SLOT_VAR0 + n, frac))
}

/// The slot and first component of the place `<n>[.<letters>], ...)` of an
/// IO line (`print_var_decl`, nir_print.c:1014-1026): the letters are
/// `xyzw`, `abcdefghijklmnop` for a type of more than 4 components (a
/// mat3), none for 16 (a mat4).
fn slot_of(loc: &str) -> Option<(i32, u8)> {
    let end = loc.find(|c: char| !c.is_ascii_digit())?;
    let n = loc[..end].parse::<i32>().ok()?;
    let letters = loc[end..].strip_prefix('.').map_or("", |r| r.split([',', ')']).next().unwrap_or(""));
    let first = letters.bytes().next().unwrap_or(b'x');
    let frac = if letters.len() > 4 { first - b'a' } else { b"xyzw".iter().position(|c| *c == first)? as u8 };
    Some((n, frac))
}

/// Over the committed reference pairs (tools/mali/testdata, both stages):
/// the varyings each stage's print declares inside the link's first
/// `gl_nir_opts` against [`Placement::of`], and against the places the
/// translation gave before it took the pair (`VARYING_SLOT_VAR0` + the
/// front end's location, for every varying the stage uses).
///
/// SNIR_LINK_TEXTS=<dir> names the prints: `<dir>/<pair>.<vs|fs>.temp`
/// holds the IO `decl_var` lines of that print, or `NOPRINT` when no pass
/// printed in that round (then Mesa's text shows no place at all). Without
/// it the test checks nothing; the counts are printed, none is pinned.
/// SNIR_LINK_LIST=<file> writes each stage's verdict there.
#[test]
fn the_places_are_mesa_s_on_the_committed_pairs() {
    let Ok(texts) = std::env::var("SNIR_LINK_TEXTS") else { return };
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".expect.json").map(String::from))
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.vert")).is_file())
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.frag")).is_file())
        .collect();
    names.sort();
    let (mut equal, mut differ, mut refused, mut noprint, mut nodraw, mut front) = (0, 0, 0, 0, 0, 0);
    let (mut before_equal, mut moved) = (0, 0);
    let mut reasons: Vec<(&'static str, u32)> = Vec::new();
    let mut differs: Vec<String> = Vec::new();
    let mut verdicts: Vec<String> = Vec::new();
    for n in &names {
        let vs = std::fs::read_to_string(format!("{dir}/{n}.vert")).expect("the vertex shader");
        let fs = std::fs::read_to_string(format!("{dir}/{n}.frag")).expect("the fragment shader");
        let _k = store::test_keep();
        let got = store::with_scratch(|s| {
            let v = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], s).ok()?;
            let f = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s).ok()?;
            /* per stage: the places, then the places before the pair */
            let mut out: [(Result<Places, &'static str>, Places); 2] =
                [(Ok(Vec::new()), Vec::new()), (Ok(Vec::new()), Vec::new())];
            let p = Placement::of(&v.module, &f.module, s);
            for (k, (st, m)) in [(SHC_STAGE_VERTEX, &v.module), (SHC_STAGE_FRAGMENT, &f.module)].into_iter().enumerate()
            {
                let decls = if k == 0 { m.outputs } else { m.inputs };
                let uses = |d: &crate::shaderc::online::ir::IoDecl<'_>| {
                    d.kind == crate::shaderc::online::ir::IoKind::Varying
                        && m.instrs.iter().any(|op| match *op {
                            crate::shaderc::online::ir::Op::StoreOutput { slot, .. } => k == 0 && slot == d.slot(),
                            crate::shaderc::online::ir::Op::LoadInput { slot, .. } => k == 1 && slot == d.slot(),
                            _ => false,
                        })
                };
                out[k].0 = match &p {
                    Ok(p) => Ok(decls
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| p.location(st, *i) >= 0)
                        .map(|(i, d)| (d.name.to_string(), p.location(st, i), 0))
                        .collect()),
                    Err(PassError::Refused { shape, .. }) => Err(*shape),
                    Err(PassError::Mali(_)) => Err("the placement's own error"),
                };
                out[k].1 = decls
                    .iter()
                    .filter(|d| uses(d))
                    .map(|d| (d.name.to_string(), VARYING_SLOT_VAR0 + i32::from(d.location), 0))
                    .collect();
            }
            Some(out)
        })
        .expect("the scratch arena is free");
        let Some(got) = got else {
            front += 2;
            continue;
        };
        for (k, st) in ["vs", "fs"].into_iter().enumerate() {
            let Ok(t) = std::fs::read_to_string(format!("{texts}/{n}.{st}.temp")) else {
                nodraw += 1;
                verdicts.push(format!("{n} {st} NODRAW"));
                continue;
            };
            if t.starts_with("NOPRINT") {
                noprint += 1;
                verdicts.push(format!("{n} {st} NOPRINT"));
                continue;
            }
            let mut mesa: Vec<(String, i32, u8)> = t.lines().filter_map(varying_of).collect();
            mesa.sort();
            let mut before = got[k].1.clone();
            before.sort();
            let after = match &got[k].0 {
                Ok(v) => {
                    let mut v = v.clone();
                    v.sort();
                    v
                }
                Err(w) => {
                    refused += 1;
                    verdicts.push(format!("{n} {st} REFUSED {w}"));
                    match reasons.iter_mut().find(|r| r.0 == *w) {
                        Some(r) => r.1 += 1,
                        None => reasons.push((w, 1)),
                    }
                    continue;
                }
            };
            if after == mesa {
                equal += 1;
                if before == mesa {
                    before_equal += 1;
                    verdicts.push(format!("{n} {st} EQUAL"));
                } else {
                    moved += 1;
                    verdicts.push(format!("{n} {st} EQUAL MOVED"));
                }
            } else {
                differ += 1;
                verdicts.push(format!("{n} {st} DIFFER"));
                differs.push(format!("{n}.{st}: mesa {mesa:?} ours {after:?}"));
            }
        }
    }
    std::println!(
        "stages {}: equal {equal} (of which {before_equal} equal before, {moved} placed otherwise before), \
         differ {differ}, refused {refused}; no print in the round {noprint}, not drawn {nodraw}, front end {front}",
        names.len() * 2
    );
    for (w, k) in &reasons {
        std::println!("{k:6}  {w}");
    }
    for d in &differs {
        std::println!("DIFFER {d}");
    }
    if let Ok(list) = std::env::var("SNIR_LINK_LIST") {
        std::fs::write(list, verdicts.join("\n") + "\n").expect("the list file");
    }
    assert_eq!(differ, 0, "the places differ from Mesa's");
}

/// Mesa's final places (the IO `decl_var` lines of the first print after
/// `nir_lower_io_vars_to_temporaries`) as (name, location, component,
/// packed): a varying that keeps its variable from its own line, one that
/// `gl_nir_lower_packed_varyings` packed from the first `packed:` variable
/// that names it (or a column of it), with [`PACKED`] for its component:
/// such a name lists the varyings in the order the pass visits them, not
/// by component (`packed:c.xy,p` holds `p` in x and y), so the print tells
/// the slot of a packed varying but not its component.
fn finals_of(text: &str) -> Places4 {
    let mut out: Places4 = Vec::new();
    for l in text.lines() {
        let Some((head, loc)) = l.rsplit_once(" (VARYING_SLOT_VAR") else { continue };
        let Some(name) = head.rsplit(' ').next() else { continue };
        let Some((n, first)) = slot_of(loc) else { continue };
        let Some(pieces) = name.strip_prefix("packed:") else {
            out.push((name.to_string(), VARYING_SLOT_VAR0 + n, first, false));
            continue;
        };
        /* a piece is `name`, a part `name.yz`, a matrix's column `name[1]`
         * or a part of one `name[1].yz` (lower_arraylike, :578-626) */
        for p in pieces.split(',') {
            let v = p.split(['.', '[']).next().unwrap_or(p);
            if !out.iter().any(|o| o.0 == v) {
                out.push((v.to_string(), VARYING_SLOT_VAR0 + n, PACKED, true));
            }
        }
    }
    out.sort();
    out
}

/// The component of a packed varying in [`finals_of`].
const PACKED: u8 = 0xff;

/// Varyings as (name, location, component, packed).
type Places4 = Vec<(String, i32, u8, bool)>;

/// [`Placement::finals`] of the program `vs`, `fs`, by name, sorted, a
/// packed varying's component as [`finals_of`] has it.
fn finals(vs: &str, fs: &str) -> Result<Places4, &'static str> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let v = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], s).map_err(|_| "the front end")?;
        let f = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s).map_err(|_| "the front end")?;
        let shape = |e: PassError| match e {
            PassError::Refused { shape, .. } => shape,
            PassError::Mali(_) => "the placement's own error",
        };
        let p = Placement::of(&v.module, &f.module, s).map_err(shape)?;
        let finals = p.finals(&v.module, s).map_err(shape)?;
        let mut out: Places4 = p
            .matches()
            .iter()
            .zip(finals)
            .map(|(m, f)| {
                let frac = if f.packed { PACKED } else { f.frac };
                (v.module.outputs[usize::from(m.output)].name.to_string(), f.location, frac, f.packed)
            })
            .collect();
        out.sort();
        Ok(out)
    })
    .expect("the scratch arena is free")
}

/// Programs drawn on the drm-shim, Mesa's final IO lines of both stages:
/// a scalar packed into a vec2's slot, each keeping its variable (the
/// pair of [`PAIRS`]' first case); two vec3 around a vec4, the second
/// vec3 crossing a slot boundary, so both are packed (the committed pair
/// `gm2_varylink_pack_v3v4v3`); a mat3 and a float (`deqp_fclane_mat_
/// cols_sum`): the mat3's nine components from VAR0 on, packed, and the
/// float after them in VAR2, packed too, its slot touched by the matrix;
/// a mat4 and a float (`deqp_irindex_mat4_pair_unread`): the mat4 keeps
/// its variable in VAR0 to VAR3 (its columns are vec4s), the float its
/// own in VAR4; a vec3[4] (`deqp_idxloc_fs_var_vec3_sd`), packed into
/// three slots; a vec4[4] (`deqp_cfold2_const_other_inot`), which keeps
/// its variable.
#[test]
fn the_final_places_are_mesa_s() {
    let v3v4v3 = (
        include_str!("../../../../tools/mali/testdata/gm2_varylink_pack_v3v4v3.vert"),
        include_str!("../../../../tools/mali/testdata/gm2_varylink_pack_v3v4v3.frag"),
    );
    let mat3 = (
        include_str!("../../../../tools/mali/testdata/deqp_fclane_mat_cols_sum.vert"),
        include_str!("../../../../tools/mali/testdata/deqp_fclane_mat_cols_sum.frag"),
    );
    let mat4 = (
        include_str!("../../../../tools/mali/testdata/deqp_irindex_mat4_pair_unread.vert"),
        include_str!("../../../../tools/mali/testdata/deqp_irindex_mat4_pair_unread.frag"),
    );
    let vec3s = (
        include_str!("../../../../tools/mali/testdata/deqp_idxloc_fs_var_vec3_sd.vert"),
        include_str!("../../../../tools/mali/testdata/deqp_idxloc_fs_var_vec3_sd.frag"),
    );
    let vec4s = (
        include_str!("../../../../tools/mali/testdata/deqp_cfold2_const_other_inot.vert"),
        include_str!("../../../../tools/mali/testdata/deqp_cfold2_const_other_inot.frag"),
    );
    for (vs, fs, mesa) in [
        (
            vec3s.0,
            vec3s.1,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[0],var[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[1].yz,var[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[2].z,var[3] (VARYING_SLOT_VAR2.xyzw, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[0],var[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[1].yz,var[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[2].z,var[3] (VARYING_SLOT_VAR2.xyzw, 0, 0)
",
            ],
        ),
        (
            vec4s.0,
            vec4s.1,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4[4] var (VARYING_SLOT_VAR0.xyzw, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none mediump vec4[4] var (VARYING_SLOT_VAR0.xyzw, 0, 0)
",
            ],
        ),
        (
            mat3.0,
            mat3.1,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 packed:v_mat3[0],v_mat3[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 packed:v_mat3[1].yz,v_mat3[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 packed:v_mat3[2].z,v_coords (VARYING_SLOT_VAR2.xy, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none highp vec4 packed:v_mat3[0],v_mat3[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 packed:v_mat3[1].yz,v_mat3[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 packed:v_mat3[2].z,v_coords (VARYING_SLOT_VAR2.xy, 0, 0)
",
            ],
        ),
        (
            mat4.0,
            mat4.1,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump mat4 v_mat4 (VARYING_SLOT_VAR0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float v_coords (VARYING_SLOT_VAR4.x, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none mediump mat4 v_mat4 (VARYING_SLOT_VAR0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float v_coords (VARYING_SLOT_VAR4.x, 0, 0)
",
            ],
        ),
        (
            PAIRS[0].vs,
            PAIRS[0].fs,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 a (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR0.z, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none highp vec2 a (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR0.z, 0, 0)
",
            ],
        ),
        (
            v3v4v3.0,
            v3v4v3.1,
            [
                "\
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 vertex_position (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:vertex_normal,eye_direction.x (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec2 packed:eye_direction.yz (VARYING_SLOT_VAR2.xy, 0, 0)
",
                "\
decl_var shader_in INTERP_MODE_NONE none mediump vec4 vertex_position (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:vertex_normal,eye_direction.x (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec2 packed:eye_direction.yz (VARYING_SLOT_VAR2.xy, 0, 0)
",
            ],
        ),
    ] {
        let ours = finals(vs, fs).expect("placed");
        for text in mesa {
            assert_eq!(ours, finals_of(text), "{vs}");
        }
    }
}

/// Over the committed reference pairs, both stages: [`Placement::finals`]
/// against Mesa's final places, `<dir>/<pair>.<vs|fs>.final` of
/// SNIR_LINK_TEXTS (the IO lines of the first print after
/// `nir_lower_io_vars_to_temporaries`). Counts printed, none pinned.
#[test]
fn the_final_places_are_mesa_s_on_the_committed_pairs() {
    let Ok(texts) = std::env::var("SNIR_LINK_TEXTS") else { return };
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".expect.json").map(String::from))
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.vert")).is_file())
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.frag")).is_file())
        .collect();
    names.sort();
    let (mut equal, mut packed, mut differ, mut noprint) = (0, 0, 0, 0);
    let mut reasons: Vec<(&'static str, u32)> = Vec::new();
    for n in &names {
        let vs = std::fs::read_to_string(format!("{dir}/{n}.vert")).expect("the vertex shader");
        let fs = std::fs::read_to_string(format!("{dir}/{n}.frag")).expect("the fragment shader");
        let ours = match finals(&vs, &fs) {
            Ok(o) => o,
            Err(w) => {
                match reasons.iter_mut().find(|r| r.0 == w) {
                    Some(r) => r.1 += 2,
                    None => reasons.push((w, 2)),
                }
                continue;
            }
        };
        for st in ["vs", "fs"] {
            let Ok(t) = std::fs::read_to_string(format!("{texts}/{n}.{st}.final")) else {
                noprint += 1;
                continue;
            };
            if t.starts_with("NOPRINT") {
                noprint += 1;
                continue;
            }
            let mesa = finals_of(&t);
            if mesa == ours {
                equal += 1;
                packed += ours.iter().any(|o| o.3) as u32;
            } else {
                differ += 1;
                std::println!("DIFFER {n}.{st}: mesa {mesa:?} ours {ours:?}");
            }
        }
    }
    std::println!(
        "stages {}: equal {equal} (of which {packed} with a packed varying), differ {differ}, refused {}; \
         no print {noprint}",
        names.len() * 2,
        reasons.iter().map(|r| r.1).sum::<u32>()
    );
    for (w, k) in &reasons {
        std::println!("{k:6}  {w}");
    }
    assert_eq!(differ, 0, "the final places differ from Mesa's");
}
