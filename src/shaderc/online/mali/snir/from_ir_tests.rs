// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation from `ir::Module` against Mesa's own NIR, and the
//! classifier over the committed reference pairs.
//!
//! Each hand case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage (the program drawn on the drm-shim with `NIR_DEBUG=print_vs` or
//! `print_fs`; the other stage of a vertex case is
//! `gl_FragColor = vec4(1.0)`, of a fragment case `gl_Position = a_pos`
//! with the varyings written): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, which is the point the translation stands for
//! (from_ir/mod.rs). Both texts are compared after the normalisation of the
//! reference script (docs/notes/mali-shader-nir.md section 7.2): the
//! `decl_var` lines dropped, the SSA names numbered in order of
//! definition, the function temporaries renamed `t0`, `t1`, ... in order
//! of first use, the name comments dropped, the white space reduced.
//!
//! A new item of the translation (a new file under from_ir/) puts its hand
//! cases in a test file of its own, `from_ir_<item>_tests.rs`, with its
//! own [`Case`] table, and uses the helpers here ([`nir_text`],
//! [`hand_partner`], [`normalise`]).

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir;
use super::scope;
use super::PassError;
use crate::shaderc::online::codegen;
use crate::shaderc::online::ir::Origin;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The uniforms of `src` declared mediump or lowp (mod.rs
/// `lowered_vs_constants`'s test).
pub(super) fn fp16_names(stage: u32, src: &str) -> Vec<String> {
    use crate::shaderc::online::{ast::Precision, reflect, sema};
    let st = if stage == SHC_STAGE_FRAGMENT { sema::Stage::Fragment } else { sema::Stage::Vertex };
    store::with_scratch(|s| {
        let Ok(src) = s.alloc_str(src) else { return Vec::new() };
        let Ok(d) = reflect::interface(s, st, src) else { return Vec::new() };
        d.uniforms
            .iter()
            .filter(|u| matches!(u.precision, Precision::Medium | Precision::Low))
            .map(|u| u.name.to_string())
            .collect()
    })
    .expect("the scratch arena is free")
}

/// The translation of one stage, printed as `nir_print_shader` prints it
/// (the defs numbered first), or its refusal. `partner` is the source of
/// the program's other stage.
pub(super) fn nir_text(stage: u32, src: &str, partner: Option<&str>) -> Result<String, PassError> {
    nir_texts(stage, src, partner).map(|t| t.1)
}

/// [`nir_text`] with the IO `decl_var` lines before it
/// (link_varyings_tests.rs `io_decls`).
pub(super) fn nir_texts(stage: u32, src: &str, partner: Option<&str>) -> Result<(String, String), PassError> {
    let fp16 = fp16_names(stage, src);
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source_nir(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let other = if stage == SHC_STAGE_FRAGMENT { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let p =
            partner.map(|p| codegen::lower_source_nir(other, p.as_bytes(), &[], s).expect("the front end takes it"));
        let fp16 = |n: &str| fp16.iter().any(|x| x == n);
        let mut sh = from_ir::shader_of(&l.module, p.as_ref().map(|p| &p.module), &fp16, s)?;
        Ok((super::link_varyings_tests::io_decls(&sh), super::parse::printed(&mut sh)))
    })
    .expect("the scratch arena is free")
}

/// The other stage a hand case was drawn with (this file's head): for a
/// vertex shader `gl_FragColor = vec4(1.0)`, for a fragment shader
/// `gl_Position = a_pos` with its varyings written, in its order.
pub(super) fn hand_partner(stage: u32, src: &str) -> String {
    if stage == SHC_STAGE_VERTEX {
        return "precision highp float; void main() { gl_FragColor = vec4(1.0); }".to_string();
    }
    let _k = store::test_keep();
    let vs = store::with_scratch(|s| {
        let l = codegen::lower_source_nir(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let (mut decls, mut body) = (String::from("attribute vec4 a_pos;"), String::from("gl_Position = a_pos;"));
        for d in l.module.inputs.iter().filter(|d| d.kind == crate::shaderc::online::ir::IoKind::Varying) {
            let ty = ["float", "vec2", "vec3", "vec4"][usize::from(d.components) - 1];
            decls.push_str(&format!(" varying {ty} {};", d.name));
            body.push_str(&format!(" {} = {ty}(0.0);", d.name));
        }
        format!("{decls} void main() {{ {body} }}")
    })
    .expect("the scratch arena is free");
    vs
}

/// The reference script's normalisation of one function body.
pub(super) fn normalise(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut temps: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut s = line.trim().to_string();
        if s.is_empty() || s.starts_with("decl_var") {
            continue;
        }
        /* a deref chain's comment, an IO intrinsic's name comment */
        if let Some(at) = s.find("  // &") {
            s.truncate(at);
        }
        if s.contains('@') {
            if let Some(at) = s.rfind(" // ") {
                if !s[at + 4..].contains('/') {
                    s.truncate(at);
                }
            }
        }
        /* a function temporary's name: t<n> in order of first use */
        if let Some(at) = s.find("= deref_var &") {
            let rest = &s[at + "= deref_var &".len()..];
            if let Some(sp) = rest.find(' ') {
                if rest[sp..].starts_with(" (function_temp") {
                    let name = rest[..sp].to_string();
                    let k = temps.iter().position(|t| *t == name).unwrap_or_else(|| {
                        temps.push(name.clone());
                        temps.len() - 1
                    });
                    s = format!("{}= deref_var &t{}{}", &s[..at], k, &rest[sp..]);
                }
            }
        }
        lines.push(s.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    /* the SSA names, in order of definition */
    let mut names: Vec<String> = Vec::new();
    for l in &lines {
        let mut w = l.split(' ');
        let (Some(a), Some(b), Some(c)) = (w.next(), w.next(), w.next()) else { continue };
        if a.as_bytes()[0].is_ascii_digit() && b.starts_with('%') && c == "=" {
            names.push(b.to_string());
        }
    }
    let mut out = String::new();
    for l in &lines {
        let mut x = String::new();
        let mut rest = l.as_str();
        while let Some(p) = rest.find('%') {
            x.push_str(&rest[..p]);
            let digits = rest[p + 1..].bytes().take_while(u8::is_ascii_digit).count();
            let name = &rest[p..p + 1 + digits];
            let k = names.iter().position(|n| n == name).expect("an SSA name used before its definition");
            x.push_str(&format!("%{k}"));
            rest = &rest[p + 1 + digits..];
        }
        x.push_str(rest);
        out.push_str(&x);
        out.push('\n');
    }
    out
}

pub(super) struct Case {
    pub(super) stage: u32,
    pub(super) src: &'static str,
    pub(super) mesa: &'static str,
}

const CASES: &[Case] = &[
    /* an attribute copied to gl_Position (nir_lower_var_copies); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* an attribute times a uniform; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u_s; void main() { gl_Position = a_pos * u_s; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u_s (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmul %2, %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a constant vector stored to gl_FragColor (a const_temp); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
               @store_deref (%0, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %3 = deref_var &const_temp (function_temp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
               @store_deref (%2, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* varyings written; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec3 a_c; varying vec3 v_c; void main() { v_c = a_c; gl_Position = a_pos; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &v_c (shader_out highp vec3)
    32    %1 = deref_var &a_c (shader_in highp vec3)
    32x3  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyz, access=none)
    32    %3 = deref_var &gl_Position (shader_out highp vec4)
    32    %4 = deref_var &a_pos (shader_in highp vec4)
    32x4  %5 = @load_deref (%4) (access=none)
               @store_deref (%3, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a varying read; a constructor with a constant lane; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec3 v_c; void main() { gl_FragColor = vec4(v_c, 1.0); }",
        mesa: "\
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
    32     %7 = deref_var &v_c (shader_in highp vec3)
    32x3   %8 = @load_deref (%7) (access=none)
    32x4   %9 = mov %8.xyzx
                @store_deref (%6, %9) (wrmask=xyz, access=none)
    32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %11 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a matrix times a vector; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform mat4 u_mvp; void main() { gl_Position = u_mvp * a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 flattening_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000003)
                @store_deref (%6, %7 (0x3)) (wrmask=x, access=none)
    32     %8 = deref_var &flattening_tmp (function_temp vec4)
    32     %9 = deref_var &const_temp (function_temp int)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &u_mvp (uniform highp mat4)
    32    %12 = deref_array &(*%11)[%10] (uniform highp vec4)  // &u_mvp[%10]
    32x4  %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &a_pos (shader_in highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    32    %16 = mov %15.x
    32x4  %17 = fmul %13, %16.xxxx
    32    %18 = deref_var &const_temp#0 (function_temp int)
    32    %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &u_mvp (uniform highp mat4)
    32    %21 = deref_array &(*%20)[%19] (uniform highp vec4)  // &u_mvp[%19]
    32x4  %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &a_pos (shader_in highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32    %25 = mov %24.y
    32x4  %26 = fmul %22, %25.xxxx
    32x4  %27 = fadd %17, %26
    32    %28 = deref_var &const_temp#1 (function_temp int)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = deref_var &u_mvp (uniform highp mat4)
    32    %31 = deref_array &(*%30)[%29] (uniform highp vec4)  // &u_mvp[%29]
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = deref_var &a_pos (shader_in highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
    32    %35 = mov %34.z
    32x4  %36 = fmul %32, %35.xxxx
    32x4  %37 = fadd %27, %36
    32    %38 = deref_var &const_temp#2 (function_temp int)
    32    %39 = @load_deref (%38) (access=none)
    32    %40 = deref_var &u_mvp (uniform highp mat4)
    32    %41 = deref_array &(*%40)[%39] (uniform highp vec4)  // &u_mvp[%39]
    32x4  %42 = @load_deref (%41) (access=none)
    32    %43 = deref_var &a_pos (shader_in highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
    32    %45 = mov %44.w
    32x4  %46 = fmul %42, %45.xxxx
    32x4  %47 = fadd %37, %46
                @store_deref (%8, %47) (wrmask=xyzw, access=none)
    32    %48 = deref_var &gl_Position (shader_out highp vec4)
    32    %49 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %50 = @load_deref (%49) (access=none)
                @store_deref (%48, %50) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a swizzle and a masked write to a local; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec3 a_n; void main() { vec4 t = a_pos; t.xy = a_n.zx; gl_Position = t; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 t
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &t (function_temp highp vec4)
    32     %4 = deref_var &a_n (shader_in highp vec3)
    32x3   %5 = @load_deref (%4) (access=none)
    32x2   %6 = mov %5.zx
    32x4   %7 = mov %6.xyxx
    32x2   %8 = mov %7.xy
    32x4   %9 = mov %8.xyxx
                @store_deref (%3, %9) (wrmask=xy, access=none)
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
    32    %11 = deref_var &t (function_temp highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constant vector; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos + vec4(1.0, 2.0, 3.0, 4.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x3f800000, 0x40000000, 0x40400000, 0x40800000) = (1.000000, 2.000000, 3.000000, 4.000000)
               @store_deref (%0, %1 (1.000000, 2.000000, 3.000000, 4.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a_pos (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fadd %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* built-ins that stay opcodes (floor, max); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u_c; void main() { gl_Position = max(floor(a_pos), u_c); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 floor_retval
    decl_var  INTERP_MODE_NONE none highp vec4 max_retval
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = ffloor %2
    32    %4 = deref_var &u_c (uniform highp vec4)
    32x4  %5 = @load_deref (%4) (access=none)
    32x4  %6 = fmax %3, %5 // preserve:inf,nan
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a dot product into a grafted local, its value stored as vec4(d) (a mov); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec3 a_n; uniform vec3 u_l; void main() { float d = dot(a_n, u_l); gl_Position = vec4(d); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float d
    decl_var  INTERP_MODE_NONE none highp float dot_retval
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_n (shader_in highp vec3)
    32x3  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u_l (uniform highp vec3)
    32x3  %4 = @load_deref (%3) (access=none)
    32    %5 = fdot3 %2, %4
    32x4  %6 = mov %5.xxxx
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a local read before and after a write; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u_c; void main() { vec4 t = a_pos; vec4 r = t; t = t * u_c; gl_Position = r + t; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 r
    decl_var  INTERP_MODE_NONE none highp vec4 t
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp#0
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &r (function_temp highp vec4)
    32     %4 = deref_var &t (function_temp highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &t (function_temp highp vec4)
    32     %7 = deref_var &t (function_temp highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &u_c (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x4  %11 = fmul %8, %10
                @store_deref (%6, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
    32    %13 = deref_var &r (function_temp highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = deref_var &t (function_temp highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32x4  %17 = fadd %14, %16
                @store_deref (%12, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a varying times a uniform in a fragment shader; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u_c; varying vec4 v_c; void main() { gl_FragColor = v_c * u_c; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v_c (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u_c (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmul %2, %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* negation and abs (fp_math_ctrl); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = -abs(a_pos); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 abs_retval
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = fabs %2 // preserve:inf
    32x4  %4 = fneg %3 // preserve:inf
               @store_deref (%0, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* vec4(v, 1.0); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec3 a_n; void main() { gl_Position = vec4(a_n, 1.0); }",
        mesa: "\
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
    32     %7 = deref_var &a_n (shader_in highp vec3)
    32x3   %8 = @load_deref (%7) (access=none)
    32x4   %9 = mov %8.xyzx
                @store_deref (%6, %9) (wrmask=xyz, access=none)
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
    32    %11 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* inversesqrt of a swizzle, sqrt; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos * inversesqrt(a_pos.wzyx) + sqrt(a_pos); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 inversesqrt_retval
    decl_var  INTERP_MODE_NONE none highp vec4 sqrt_retval
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &a_pos (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.wzyx
    32x4   %6 = frsq %5
    32x4   %7 = fmul %2, %6
    32     %8 = deref_var &a_pos (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32x4  %10 = fsqrt %9
    32x4  %11 = fadd %7, %10
                @store_deref (%0, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* the constants' initializers in the order of their reads: a constructor's constant lanes first (pair algfold_constfma_ctl); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u_x, u_q, u_a, u_b; void main() { gl_FragColor = vec4(u_q * u_a + 0.5, u_x * u_b + 0.25, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x3f000000 = 0.500000)
                @store_deref (%2, %3 (0.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x3e800000 = 0.250000)
                @store_deref (%4, %5 (0.250000)) (wrmask=x, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &const_temp (function_temp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
    32x4   %9 = mov %8.xxxy
                @store_deref (%6, %9) (wrmask=zw, access=none)
    32    %10 = deref_var &vec_ctor (function_temp highp vec4)
    32    %11 = deref_var &u_q (uniform highp float)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &u_a (uniform highp float)
    32    %14 = @load_deref (%13) (access=none)
    32    %15 = fmul %12, %14
    32    %16 = deref_var &const_temp#0 (function_temp float)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = fadd %15, %17
    32x4  %19 = mov %18.xxxx
                @store_deref (%10, %19) (wrmask=x, access=none)
    32    %20 = deref_var &vec_ctor (function_temp highp vec4)
    32    %21 = deref_var &u_x (uniform highp float)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &u_b (uniform highp float)
    32    %24 = @load_deref (%23) (access=none)
    32    %25 = fmul %22, %24
    32    %26 = deref_var &const_temp#1 (function_temp float)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = fadd %25, %27
    32x4  %29 = mov %28.xxxx
                @store_deref (%20, %29) (wrmask=y, access=none)
    32    %30 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %31 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
                @store_deref (%30, %32) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constant operand read before the operand after it (pair chain_min_reassoc); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u_q, u_b; void main() { gl_FragColor = vec4(8.0 * u_q * u_b, 0.0, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec3 const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec3)
    32x3   %1 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 0.000000, 1.000000)) (wrmask=xyz, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x41000000 = 8.000000)
                @store_deref (%2, %3 (8.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &vec_ctor (function_temp highp vec4)
    32     %5 = deref_var &const_temp (function_temp vec3)
    32x3   %6 = @load_deref (%5) (access=none)
    32x4   %7 = mov %6.xxyz
                @store_deref (%4, %7) (wrmask=yzw, access=none)
    32     %8 = deref_var &vec_ctor (function_temp highp vec4)
    32     %9 = deref_var &const_temp#0 (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &u_q (uniform highp float)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = fmul %10, %12
    32    %14 = deref_var &u_b (uniform highp float)
    32    %15 = @load_deref (%14) (access=none)
    32    %16 = fmul %13, %15
    32x4  %17 = mov %16.xxxx
                @store_deref (%8, %17) (wrmask=x, access=none)
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %19 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %20 = @load_deref (%19) (access=none)
                @store_deref (%18, %20) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a matrix product flattened after the constructor of its statement; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform mat4 u_m1; uniform vec2 u_w; varying vec4 v_a; void main() { v_a = u_m1 * a_pos + vec4(u_w, 1.0, 1.0); gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    decl_var  INTERP_MODE_NONE none vec4 flattening_tmp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    decl_var  INTERP_MODE_NONE none int const_temp#3
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
                @store_deref (%0, %1 (1.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000001)
                @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000002)
                @store_deref (%6, %7 (0x2)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#3 (function_temp int)
    32     %9 = load_const (0x00000003)
                @store_deref (%8, %9 (0x3)) (wrmask=x, access=none)
    32    %10 = deref_var &vec_ctor (function_temp highp vec4)
    32    %11 = deref_var &const_temp (function_temp vec2)
    32x2  %12 = @load_deref (%11) (access=none)
    32x4  %13 = mov %12.xxxy
                @store_deref (%10, %13) (wrmask=zw, access=none)
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &u_w (uniform highp vec2)
    32x2  %16 = @load_deref (%15) (access=none)
    32x4  %17 = mov %16.xyxx
                @store_deref (%14, %17) (wrmask=xy, access=none)
    32    %18 = deref_var &flattening_tmp (function_temp vec4)
    32    %19 = deref_var &const_temp#0 (function_temp int)
    32    %20 = @load_deref (%19) (access=none)
    32    %21 = deref_var &u_m1 (uniform highp mat4)
    32    %22 = deref_array &(*%21)[%20] (uniform highp vec4)  // &u_m1[%20]
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = deref_var &a_pos (shader_in highp vec4)
    32x4  %25 = @load_deref (%24) (access=none)
    32    %26 = mov %25.x
    32x4  %27 = fmul %23, %26.xxxx
    32    %28 = deref_var &const_temp#1 (function_temp int)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = deref_var &u_m1 (uniform highp mat4)
    32    %31 = deref_array &(*%30)[%29] (uniform highp vec4)  // &u_m1[%29]
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = deref_var &a_pos (shader_in highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
    32    %35 = mov %34.y
    32x4  %36 = fmul %32, %35.xxxx
    32x4  %37 = fadd %27, %36
    32    %38 = deref_var &const_temp#2 (function_temp int)
    32    %39 = @load_deref (%38) (access=none)
    32    %40 = deref_var &u_m1 (uniform highp mat4)
    32    %41 = deref_array &(*%40)[%39] (uniform highp vec4)  // &u_m1[%39]
    32x4  %42 = @load_deref (%41) (access=none)
    32    %43 = deref_var &a_pos (shader_in highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
    32    %45 = mov %44.z
    32x4  %46 = fmul %42, %45.xxxx
    32x4  %47 = fadd %37, %46
    32    %48 = deref_var &const_temp#3 (function_temp int)
    32    %49 = @load_deref (%48) (access=none)
    32    %50 = deref_var &u_m1 (uniform highp mat4)
    32    %51 = deref_array &(*%50)[%49] (uniform highp vec4)  // &u_m1[%49]
    32x4  %52 = @load_deref (%51) (access=none)
    32    %53 = deref_var &a_pos (shader_in highp vec4)
    32x4  %54 = @load_deref (%53) (access=none)
    32    %55 = mov %54.w
    32x4  %56 = fmul %52, %55.xxxx
    32x4  %57 = fadd %47, %56
                @store_deref (%18, %57) (wrmask=xyzw, access=none)
    32    %58 = deref_var &v_a (shader_out highp vec4)
    32    %59 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %60 = @load_deref (%59) (access=none)
    32    %61 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %62 = @load_deref (%61) (access=none)
    32x4  %63 = fadd %60, %62
                @store_deref (%58, %63) (wrmask=xyzw, access=none)
    32    %64 = deref_var &gl_Position (shader_out highp vec4)
    32    %65 = deref_var &a_pos (shader_in highp vec4)
    32x4  %66 = @load_deref (%65) (access=none)
                @store_deref (%64, %66) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* two matrix products, flattened in the order their parents are left (u_m3's first); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform mat4 u_m0; uniform mat4 u_m3; uniform vec4 u_v; void main() { gl_Position = u_m0 * a_pos + (u_m3 * a_pos) * u_v; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 flattening_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    decl_var  INTERP_MODE_NONE none vec4 flattening_tmp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none int const_temp#5
    decl_var  INTERP_MODE_NONE none int const_temp#6
    decl_var  INTERP_MODE_NONE none int const_temp#7
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000001)
                 @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000002)
                 @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000003)
                 @store_deref (%6, %7 (0x3)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#4 (function_temp int)
    32      %9 = load_const (0x00000000)
                 @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#5 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#6 (function_temp int)
    32     %13 = load_const (0x00000002)
                 @store_deref (%12, %13 (0x2)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#7 (function_temp int)
    32     %15 = load_const (0x00000003)
                 @store_deref (%14, %15 (0x3)) (wrmask=x, access=none)
    32     %16 = deref_var &flattening_tmp (function_temp vec4)
    32     %17 = deref_var &const_temp (function_temp int)
    32     %18 = @load_deref (%17) (access=none)
    32     %19 = deref_var &u_m3 (uniform highp mat4)
    32     %20 = deref_array &(*%19)[%18] (uniform highp vec4)  // &u_m3[%18]
    32x4   %21 = @load_deref (%20) (access=none)
    32     %22 = deref_var &a_pos (shader_in highp vec4)
    32x4   %23 = @load_deref (%22) (access=none)
    32     %24 = mov %23.x
    32x4   %25 = fmul %21, %24.xxxx
    32     %26 = deref_var &const_temp#0 (function_temp int)
    32     %27 = @load_deref (%26) (access=none)
    32     %28 = deref_var &u_m3 (uniform highp mat4)
    32     %29 = deref_array &(*%28)[%27] (uniform highp vec4)  // &u_m3[%27]
    32x4   %30 = @load_deref (%29) (access=none)
    32     %31 = deref_var &a_pos (shader_in highp vec4)
    32x4   %32 = @load_deref (%31) (access=none)
    32     %33 = mov %32.y
    32x4   %34 = fmul %30, %33.xxxx
    32x4   %35 = fadd %25, %34
    32     %36 = deref_var &const_temp#1 (function_temp int)
    32     %37 = @load_deref (%36) (access=none)
    32     %38 = deref_var &u_m3 (uniform highp mat4)
    32     %39 = deref_array &(*%38)[%37] (uniform highp vec4)  // &u_m3[%37]
    32x4   %40 = @load_deref (%39) (access=none)
    32     %41 = deref_var &a_pos (shader_in highp vec4)
    32x4   %42 = @load_deref (%41) (access=none)
    32     %43 = mov %42.z
    32x4   %44 = fmul %40, %43.xxxx
    32x4   %45 = fadd %35, %44
    32     %46 = deref_var &const_temp#2 (function_temp int)
    32     %47 = @load_deref (%46) (access=none)
    32     %48 = deref_var &u_m3 (uniform highp mat4)
    32     %49 = deref_array &(*%48)[%47] (uniform highp vec4)  // &u_m3[%47]
    32x4   %50 = @load_deref (%49) (access=none)
    32     %51 = deref_var &a_pos (shader_in highp vec4)
    32x4   %52 = @load_deref (%51) (access=none)
    32     %53 = mov %52.w
    32x4   %54 = fmul %50, %53.xxxx
    32x4   %55 = fadd %45, %54
                 @store_deref (%16, %55) (wrmask=xyzw, access=none)
    32     %56 = deref_var &flattening_tmp#3 (function_temp vec4)
    32     %57 = deref_var &const_temp#4 (function_temp int)
    32     %58 = @load_deref (%57) (access=none)
    32     %59 = deref_var &u_m0 (uniform highp mat4)
    32     %60 = deref_array &(*%59)[%58] (uniform highp vec4)  // &u_m0[%58]
    32x4   %61 = @load_deref (%60) (access=none)
    32     %62 = deref_var &a_pos (shader_in highp vec4)
    32x4   %63 = @load_deref (%62) (access=none)
    32     %64 = mov %63.x
    32x4   %65 = fmul %61, %64.xxxx
    32     %66 = deref_var &const_temp#5 (function_temp int)
    32     %67 = @load_deref (%66) (access=none)
    32     %68 = deref_var &u_m0 (uniform highp mat4)
    32     %69 = deref_array &(*%68)[%67] (uniform highp vec4)  // &u_m0[%67]
    32x4   %70 = @load_deref (%69) (access=none)
    32     %71 = deref_var &a_pos (shader_in highp vec4)
    32x4   %72 = @load_deref (%71) (access=none)
    32     %73 = mov %72.y
    32x4   %74 = fmul %70, %73.xxxx
    32x4   %75 = fadd %65, %74
    32     %76 = deref_var &const_temp#6 (function_temp int)
    32     %77 = @load_deref (%76) (access=none)
    32     %78 = deref_var &u_m0 (uniform highp mat4)
    32     %79 = deref_array &(*%78)[%77] (uniform highp vec4)  // &u_m0[%77]
    32x4   %80 = @load_deref (%79) (access=none)
    32     %81 = deref_var &a_pos (shader_in highp vec4)
    32x4   %82 = @load_deref (%81) (access=none)
    32     %83 = mov %82.z
    32x4   %84 = fmul %80, %83.xxxx
    32x4   %85 = fadd %75, %84
    32     %86 = deref_var &const_temp#7 (function_temp int)
    32     %87 = @load_deref (%86) (access=none)
    32     %88 = deref_var &u_m0 (uniform highp mat4)
    32     %89 = deref_array &(*%88)[%87] (uniform highp vec4)  // &u_m0[%87]
    32x4   %90 = @load_deref (%89) (access=none)
    32     %91 = deref_var &a_pos (shader_in highp vec4)
    32x4   %92 = @load_deref (%91) (access=none)
    32     %93 = mov %92.w
    32x4   %94 = fmul %90, %93.xxxx
    32x4   %95 = fadd %85, %94
                 @store_deref (%56, %95) (wrmask=xyzw, access=none)
    32     %96 = deref_var &gl_Position (shader_out highp vec4)
    32     %97 = deref_var &flattening_tmp#3 (function_temp vec4)
    32x4   %98 = @load_deref (%97) (access=none)
    32     %99 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %100 = @load_deref (%99) (access=none)
    32    %101 = deref_var &u_v (uniform highp vec4)
    32x4  %102 = @load_deref (%101) (access=none)
    32x4  %103 = fmul %100, %102
    32x4  %104 = fadd %98, %103
                 @store_deref (%96, %104) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
",
    },
    /* a subtraction (Mesa's fsub; the front end's fadd of an fneg); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u; void main() { gl_Position = a_pos - u; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fsub %2, %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* an addition of a negation written in the source (fadd, fneg); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u; void main() { gl_Position = a_pos + (-u); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fneg %4 // preserve:inf
    32x4  %6 = fadd %2, %5
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a division (Mesa's fdiv; the front end's fmul of an frcp); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u; void main() { gl_Position = a_pos / u; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fdiv %2, %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a division by a scalar literal (the front end folded its reciprocal); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos / 2.0; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp float)
    32    %1 = load_const (0x40000000 = 2.000000)
               @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a_pos (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp float)
    32    %6 = @load_deref (%5) (access=none)
    32x4  %7 = fdiv %4, %6.xxxx
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a division by a vector literal; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos / vec4(2.0, 4.0, 8.0, 16.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x40000000, 0x40800000, 0x41000000, 0x41800000) = (2.000000, 4.000000, 8.000000, 16.000000)
               @store_deref (%0, %1 (2.000000, 4.000000, 8.000000, 16.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a_pos (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fdiv %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* 1.0 / u: an fdiv of a constant; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u; void main() { gl_Position = 1.0 / u + a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u (uniform highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = fdiv %4.xxxx, %6
    32     %8 = deref_var &a_pos (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32x4  %10 = fadd %7, %9
                @store_deref (%2, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a division of two subtractions in a fragment shader; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { gl_FragColor = (v - u) / (u - 3.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40400000 = 3.000000)
                @store_deref (%0, %1 (3.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u (uniform highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = fsub %4, %6
    32     %8 = deref_var &u (uniform highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &const_temp (function_temp float)
    32    %11 = @load_deref (%10) (access=none)
    32x4  %12 = fsub %9, %11.xxxx
    32x4  %13 = fdiv %7, %12
                @store_deref (%2, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* `t -= u` on a local; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { vec4 t = v; t -= u; gl_FragColor = t; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 t
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp highp vec4)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &t (function_temp highp vec4)
    32     %4 = deref_var &t (function_temp highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fsub %5, %7
                @store_deref (%3, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %10 = deref_var &t (function_temp highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: clamp(vec4, float, float) of the bounds 0.0 and 1.0: fsat (GLSL's do_algebraic); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; void main() { gl_Position = clamp(a, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 clamp_retval
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = fsat %2 // preserve:inf,nan
               @store_deref (%0, %3) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: clamp(float, float, float) of 0.0 and 1.0: fsat of the lane's mov; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; varying float o; void main() { o = clamp(a.x, 0.0, 1.0); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float clamp_retval
    block b0:  // preds:
    32    %0 = deref_var &o (shader_out highp float)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = mov %2.x
    32    %4 = fsat %3 // preserve:inf,nan
               @store_deref (%0, %4) (wrmask=x, access=none)
    32    %5 = deref_var &gl_Position (shader_out highp vec4)
    32    %6 = deref_var &a (shader_in highp vec4)
    32x4  %7 = @load_deref (%6) (access=none)
               @store_deref (%5, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: clamp(vec4, float, float) of two uniforms: fmin(fmax()); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform float lo; uniform float hi; void main() { gl_Position = clamp(a, lo, hi); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 clamp_retval
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &lo (uniform highp float)
    32    %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmax %2, %4.xxxx // preserve:inf,nan
    32    %6 = deref_var &hi (uniform highp float)
    32    %7 = @load_deref (%6) (access=none)
    32x4  %8 = fmin %5, %7.xxxx // preserve:inf,nan
               @store_deref (%0, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: normalize(vec3): x * rsq(dot(x, x)), the argument read three times; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec3 n; varying vec3 o; void main() { o = normalize(n); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 normalize_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp vec3)
    32     %1 = deref_var &n (shader_in highp vec3)
    32x3   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &n (shader_in highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &n (shader_in highp vec3)
    32x3   %6 = @load_deref (%5) (access=none)
    32     %7 = fdot3 %4, %6
    32     %8 = frsq %7
    32x3   %9 = fmul %2, %8.xxx
                @store_deref (%0, %9) (wrmask=xyz, access=none)
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
    32    %11 = deref_var &a (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: length(vec3): sqrt(dot(x, x)); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec3 n; varying float o; void main() { o = length(n); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float length_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp float)
    32     %1 = deref_var &n (shader_in highp vec3)
    32x3   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &n (shader_in highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32     %5 = fdot3 %2, %4
    32     %6 = fsqrt %5
                @store_deref (%0, %6) (wrmask=x, access=none)
    32     %7 = deref_var &gl_Position (shader_out highp vec4)
    32     %8 = deref_var &a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
                @store_deref (%7, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: reflect(vec4, vec4): I - 2.0 * (dot(N, I) * N); Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec4 i; uniform vec4 n; varying vec4 o; void main() { o = reflect(i, n); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 reflect_retval
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &o (shader_out highp vec4)
    32     %3 = deref_var &i (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &n (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &i (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = fdot4 %8, %10
    32    %12 = deref_var &n (uniform highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x4  %14 = fmul %11.xxxx, %13
    32x4  %15 = fmul %6.xxxx, %14
    32x4  %16 = fsub %4, %15
                @store_deref (%2, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_var &gl_Position (shader_out highp vec4)
    32    %18 = deref_var &a (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
                @store_deref (%17, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: reflect(vec3, vec3) of an attribute and a uniform; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec3 i; uniform vec3 n; varying vec3 o; void main() { o = reflect(i, n); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 reflect_retval
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &o (shader_out highp vec3)
    32     %3 = deref_var &i (shader_in highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &n (uniform highp vec3)
    32x3   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &i (shader_in highp vec3)
    32x3  %10 = @load_deref (%9) (access=none)
    32    %11 = fdot3 %8, %10
    32    %12 = deref_var &n (uniform highp vec3)
    32x3  %13 = @load_deref (%12) (access=none)
    32x3  %14 = fmul %11.xxx, %13
    32x3  %15 = fmul %6.xxx, %14
    32x3  %16 = fsub %4, %15
                @store_deref (%2, %16) (wrmask=xyz, access=none)
    32    %17 = deref_var &gl_Position (shader_out highp vec4)
    32    %18 = deref_var &a (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
                @store_deref (%17, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: mix(vec4, vec4, float): flrp, the float broadcast; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec4 p; attribute vec4 c; uniform float k; varying vec4 o; void main() { o = mix(p, c, k); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 mix_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp vec4)
    32     %1 = deref_var &p (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &c (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &k (uniform highp float)
    32     %6 = @load_deref (%5) (access=none)
    32x4   %7 = flrp %2, %4, %6.xxxx
                @store_deref (%0, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = deref_var &a (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: mix(vec3, vec3, float) of an expression: each operand once; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec3 p; uniform vec3 c; varying vec3 o; void main() { o = mix(p, c, a.x * a.y); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 mix_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp vec3)
    32     %1 = deref_var &p (uniform highp vec3)
    32x3   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &c (uniform highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = mov %6.x
    32     %8 = deref_var &a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.y
    32    %11 = fmul %7, %10
    32x3  %12 = flrp %2, %4, %11.xxx
                @store_deref (%0, %12) (wrmask=xyz, access=none)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
    32    %14 = deref_var &a (shader_in highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: smoothstep(float, float, vec4): its t a compiler_temp of its own statement; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec4 x; uniform float e0; uniform float e1; varying vec4 o; void main() { o = smoothstep(e0, e1, x); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 smoothstep_retval
    decl_var  INTERP_MODE_NONE none vec4 compiler_temp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40400000 = 3.000000)
                @store_deref (%0, %1 (3.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &compiler_temp (function_temp vec4)
    32     %5 = deref_var &x (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &e0 (uniform highp float)
    32     %8 = @load_deref (%7) (access=none)
    32x4   %9 = fsub %6, %8.xxxx
    32    %10 = deref_var &e1 (uniform highp float)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &e0 (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = fsub %11, %13
    32x4  %15 = fdiv %9, %14.xxxx
    32x4  %16 = fsat %15 // preserve:inf,nan
                @store_deref (%4, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_var &o (shader_out highp vec4)
    32    %18 = deref_var &compiler_temp (function_temp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &compiler_temp (function_temp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &const_temp (function_temp float)
    32    %23 = @load_deref (%22) (access=none)
    32    %24 = deref_var &const_temp#0 (function_temp float)
    32    %25 = @load_deref (%24) (access=none)
    32    %26 = deref_var &compiler_temp (function_temp vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32x4  %28 = fmul %25.xxxx, %27
    32x4  %29 = fsub %23.xxxx, %28
    32x4  %30 = fmul %21, %29
    32x4  %31 = fmul %19, %30
                @store_deref (%17, %31) (wrmask=xyzw, access=none)
    32    %32 = deref_var &gl_Position (shader_out highp vec4)
    32    %33 = deref_var &a (shader_in highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
                @store_deref (%32, %34) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: smoothstep inside a sum: t's statement before the caller's; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform float e0; uniform float e1; varying vec4 o; void main() { o = a + smoothstep(e0, e1, a); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 smoothstep_retval
    decl_var  INTERP_MODE_NONE none vec4 compiler_temp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40400000 = 3.000000)
                @store_deref (%0, %1 (3.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &compiler_temp (function_temp vec4)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &e0 (uniform highp float)
    32     %8 = @load_deref (%7) (access=none)
    32x4   %9 = fsub %6, %8.xxxx
    32    %10 = deref_var &e1 (uniform highp float)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &e0 (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = fsub %11, %13
    32x4  %15 = fdiv %9, %14.xxxx
    32x4  %16 = fsat %15 // preserve:inf,nan
                @store_deref (%4, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_var &o (shader_out highp vec4)
    32    %18 = deref_var &a (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &compiler_temp (function_temp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &compiler_temp (function_temp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = deref_var &const_temp (function_temp float)
    32    %25 = @load_deref (%24) (access=none)
    32    %26 = deref_var &const_temp#0 (function_temp float)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &compiler_temp (function_temp vec4)
    32x4  %29 = @load_deref (%28) (access=none)
    32x4  %30 = fmul %27.xxxx, %29
    32x4  %31 = fsub %25.xxxx, %30
    32x4  %32 = fmul %23, %31
    32x4  %33 = fmul %21, %32
    32x4  %34 = fadd %19, %33
                @store_deref (%17, %34) (wrmask=xyzw, access=none)
    32    %35 = deref_var &gl_Position (shader_out highp vec4)
    32    %36 = deref_var &a (shader_in highp vec4)
    32x4  %37 = @load_deref (%36) (access=none)
                @store_deref (%35, %37) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: pow(float, float) of two lanes: fpow of the movs; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; varying float o; void main() { o = pow(a.x, u.y); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float pow_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp float)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = mov %2.x
    32     %4 = deref_var &u (uniform highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = mov %5.y
    32     %7 = fpow %3, %6
                @store_deref (%0, %7) (wrmask=x, access=none)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = deref_var &a (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: cross(vec3, vec3): each argument read twice, swizzled; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; attribute vec3 n, t; varying vec3 o; void main() { o = cross(n, t); gl_Position = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 cross_retval
    block b0:   // preds:
    32     %0 = deref_var &o (shader_out highp vec3)
    32     %1 = deref_var &n (shader_in highp vec3)
    32x3   %2 = @load_deref (%1) (access=none)
    32x3   %3 = mov %2.yzx
    32     %4 = deref_var &t (shader_in highp vec3)
    32x3   %5 = @load_deref (%4) (access=none)
    32x3   %6 = mov %5.zxy
    32x3   %7 = fmul %3, %6
    32     %8 = deref_var &n (shader_in highp vec3)
    32x3   %9 = @load_deref (%8) (access=none)
    32x3  %10 = mov %9.zxy
    32    %11 = deref_var &t (shader_in highp vec3)
    32x3  %12 = @load_deref (%11) (access=none)
    32x3  %13 = mov %12.yzx
    32x3  %14 = fmul %10, %13
    32x3  %15 = fsub %7, %14
                @store_deref (%0, %15) (wrmask=xyz, access=none)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32    %17 = deref_var &a (shader_in highp vec4)
    32x4  %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: a constructor of a lane, vec4(u.z): two movs; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = a * vec4(u.z); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = mov %4.z
    32x4  %6 = mov %5.xxxx
    32x4  %7 = fmul %2, %6
               @store_deref (%0, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: a swizzle naming one lane twice, u.zz: one mov; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = vec4(a.xy * u.zz, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp vec2)
    32x2   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxy
                @store_deref (%2, %5) (wrmask=zw, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.xy
    32    %10 = deref_var &u (uniform highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32x2  %12 = mov %11.zz
    32x2  %13 = fmul %9, %12
    32x4  %14 = mov %13.xyxx
                @store_deref (%6, %14) (wrmask=xy, access=none)
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: a constructor of a float uniform, vec4(s): one mov; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform float s; void main() { gl_Position = a * vec4(s); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &s (uniform highp float)
    32    %4 = @load_deref (%3) (access=none)
    32x4  %5 = mov %4.xxxx
    32x4  %6 = fmul %2, %5
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: a constructor of a lane stored whole; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = vec4(u.z); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &u (uniform highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = mov %2.z
    32x4  %4 = mov %3.xxxx
               @store_deref (%0, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: u.zzzz: one mov; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = a + u.zzzz; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = mov %4.zzzz
    32x4  %6 = fadd %2, %5
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* S10c: a scalar product read broadcast, and a constructor of one; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = (a.x * a.y) * u + vec4(a.z * a.w); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = mov %2.x
    32     %4 = deref_var &a (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = mov %5.y
    32     %7 = fmul %3, %6
    32     %8 = deref_var &u (uniform highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32x4  %10 = fmul %7.xxxx, %9
    32    %11 = deref_var &a (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = mov %12.z
    32    %14 = deref_var &a (shader_in highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    32    %16 = mov %15.w
    32    %17 = fmul %13, %16
    32x4  %18 = mov %17.xxxx
    32x4  %19 = fadd %10, %18
                @store_deref (%0, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10c: a subtraction and a division of a scalar operand; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; void main() { gl_Position = a - u.x + a / u.y; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u (uniform highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = mov %4.x
    32x4   %6 = fsub %2, %5.xxxx
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &u (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.y
    32x4  %12 = fdiv %8, %11.xxxx
    32x4  %13 = fadd %6, %12
                @store_deref (%0, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* S10d: the constants GLSL hands to glsl_to_nir (glsl_const.rs) */
    /* a product by a negated literal: GLSL keeps `fneg` of the literal (an operand is not folded,
     * ast_to_hir.cpp:1504-1513); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * -2.0; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp float)
    32    %1 = load_const (0x40000000 = 2.000000)
               @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp float)
    32    %6 = @load_deref (%5) (access=none)
    32    %7 = fneg %6 // preserve:inf
    32x4  %8 = fmul %4, %7.xxxx
               @store_deref (%2, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a call's constant argument `-1.0` folded (ast_function.cpp:60-64), read broadcast; Mesa's last dump:
     * after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = min(a, -1.0); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp float)
    32    %1 = load_const (0xbf800000 = -1.000000)
               @store_deref (%0, %1 (-1.000000)) (wrmask=x, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp float)
    32    %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmin %4, %6.xxxx // preserve:inf,nan
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants evaluated (ast_function.cpp:656-665): floor, fract, sqrt, inversesqrt; the
     * constructor of them one constant; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(floor(-2.5), fract(-2.25), sqrt(2.0), inversesqrt(3.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0xc0400000, 0x3f400000, 0x3fb504f3, 0x3f13cd3a) = (-3.000000, 0.750000, 1.414214, 0.577350)
               @store_deref (%0, %1 (-3.000000, 0.750000, 1.414214, 0.577350)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants: abs and sign of -0.0, ceil(-0.5) (-0.0), mod's `x - y * floorf(x / y)`; Mesa's
     * last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(abs(-0.0), sign(-0.0), ceil(-0.5), mod(-7.5, 2.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x00000000, 0x00000000, 0x80000000, 0x3f000000) = (0.000000, 0.000000, -0.000000, 0.500000)
               @store_deref (%0, %1 (0.000000, 0.000000, -0.000000, 0.500000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants: MIN2 and MAX2 on signed zeros, clamp, dot_f from +0.0; Mesa's last dump: after
     * nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(min(1.0, -0.0), max(-0.0, 0.0), clamp(3.0, 0.0, 1.0), dot(vec2(-0.0, 1.0), vec2(1.0, 0.0))); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x80000000, 0x00000000, 0x3f800000, 0x00000000) = (-0.000000, 0.000000, 1.000000, 0.000000)
               @store_deref (%0, %1 (-0.000000, 0.000000, 1.000000, 0.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants: length, normalize, reflect of floats; Mesa's last dump: after
     * nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(length(vec3(1.0, 2.0, 2.0)), normalize(vec2(3.0, 4.0)), reflect(0.5, 2.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x40400000, 0x3f19999a, 0x3f4ccccd, 0xc0600000) = (3.000000, 0.600000, 0.800000, -3.500000)
               @store_deref (%0, %1 (3.000000, 0.600000, 0.800000, -3.500000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants at the values C11 Annex F fixes (sin, cos, exp2, log2, acos); a constructor of
     * one folded scalar is a vec4 constant; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(sin(0.0), cos(-0.0), exp2(0.0), log2(1.0)) + vec4(acos(1.0)); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x00000000, 0x3f800000, 0x3f800000, 0x00000000) = (0.000000, 1.000000, 1.000000, 0.000000)
                @store_deref (%0, %1 (0.000000, 1.000000, 1.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp vec4)
    32x4   %3 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
                @store_deref (%2, %3 (0.000000, 0.000000, 0.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &gl_Position (shader_out highp vec4)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp (function_temp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x4   %9 = fmul %6, %8
    32    %10 = deref_var &const_temp#0 (function_temp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32x4  %12 = fadd %9, %11
                @store_deref (%4, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* calls of constants to sin, cos, exp2 and log2 at values C does not fix: glibc's sinf, cosf, exp2f and
     * log2f, bit for bit (fold_libm.rs); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(sin(3.0), cos(3.0), exp2(0.3), log2(3.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x3e1081c3, 0xbf7d7026, 0x3f9d9624, 0x3fcae00d) = (0.141120, -0.989992, 1.231144, 1.584962)
               @store_deref (%0, %1 (0.141120, -0.989992, 1.231144, 1.584962)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* calls of constants to exp, log, pow and tan: glibc's expf, logf, powf, and sinf / cosf (tan's body),
     * bit for bit (fold_libm.rs); Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(exp(0.3), log(3.0), pow(2.0, 0.3), tan(3.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x3facc82d, 0x3f8c9f54, 0x3f9d9624, 0xbe11f7b8) = (1.349859, 1.098612, 1.231144, -0.142547)
               @store_deref (%0, %1 (1.349859, 1.098612, 1.231144, -0.142547)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a subnormal and an infinite result stay as Mesa's ir_constant has them (only a NaN is refused); Mesa's
     * last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * vec4(exp(-100.0), exp(100.0), log(0.0), pow(0.5, 140.0)); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &const_temp (function_temp vec4)
    32x4  %1 = load_const (0x0000001b, 0x7f800000, 0xff800000, 0x00000200) = (0.000000, inf, -inf, 0.000000)
               @store_deref (%0, %1 (0.000000, inf, -inf, 0.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_Position (shader_out highp vec4)
    32    %3 = deref_var &a (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &const_temp (function_temp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x4  %7 = fmul %4, %6
               @store_deref (%2, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* `min(max(x, 0.0), 1.0)` and `max(min(x, 1.0), 0.0)` are GLSL's saturate (opt_algebraic.cpp:318-329): an
     * fsat of x, the constants not read; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = min(max(a, 0.0), 1.0); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = fsat %2 // preserve:inf,nan
               @store_deref (%0, %3) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = max(min(a * u, vec4(1.0)), 0.0) + u; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u (uniform highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x4   %5 = fmul %2, %4
    32x4   %6 = fsat %5 // preserve:inf,nan
    32     %7 = deref_var &u (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x4   %9 = fadd %6, %8
                @store_deref (%0, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* grafted locals as a constructor's arguments: the front end computes the arguments first, GLSL grafts
     * each local's right-hand side into its own store, after the earlier stores (do_tree_grafting); Mesa's
     * last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { float s = a.x + a.y; float r = a.z * a.w; gl_Position = vec4(s, r, 0.0, 1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp vec2)
    32x2   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxy
                @store_deref (%2, %5) (wrmask=zw, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.x
    32    %10 = deref_var &a (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.y
    32    %13 = fadd %9, %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%6, %14) (wrmask=x, access=none)
    32    %15 = deref_var &vec_ctor (function_temp highp vec4)
    32    %16 = deref_var &a (shader_in highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = mov %17.z
    32    %19 = deref_var &a (shader_in highp vec4)
    32x4  %20 = @load_deref (%19) (access=none)
    32    %21 = mov %20.w
    32    %22 = fmul %18, %21
    32x4  %23 = mov %22.xxxx
                @store_deref (%15, %23) (wrmask=y, access=none)
    32    %24 = deref_var &gl_Position (shader_out highp vec4)
    32    %25 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %26 = @load_deref (%25) (access=none)
                @store_deref (%24, %26) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constant variable's read in a constructor and elsewhere; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { const vec2 k = vec2(1.0, -2.0); gl_Position = a * k.y + vec4(min(a.xy, vec2(0.5, -0.5)), k); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &k (function_temp highp vec2)
    32x2   %1 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%0, %1 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp (function_temp vec2)
    32x2   %3 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%2, %3 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp vec2)
    32x2   %5 = load_const (0x3f000000, 0xbf000000) = (0.500000, -0.500000)
                @store_deref (%4, %5 (0.500000, -0.500000)) (wrmask=xy, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp vec2)
    32x2   %7 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%6, %7 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %8 = deref_var &vec_ctor (function_temp highp vec4)
    32     %9 = deref_var &const_temp (function_temp vec2)
    32x2  %10 = @load_deref (%9) (access=none)
    32x4  %11 = mov %10.xxxy
                @store_deref (%8, %11) (wrmask=zw, access=none)
    32    %12 = deref_var &vec_ctor (function_temp highp vec4)
    32    %13 = deref_var &a (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32x2  %15 = mov %14.xy
    32    %16 = deref_var &const_temp#0 (function_temp vec2)
    32x2  %17 = @load_deref (%16) (access=none)
    32x2  %18 = fmin %15, %17 // preserve:inf,nan
    32x4  %19 = mov %18.xyxx
                @store_deref (%12, %19) (wrmask=xy, access=none)
    32    %20 = deref_var &gl_Position (shader_out highp vec4)
    32    %21 = deref_var &a (shader_in highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &const_temp#1 (function_temp vec2)
    32x2  %24 = @load_deref (%23) (access=none)
    32    %25 = mov %24.y
    32x4  %26 = fmul %22, %25.xxxx
    32    %27 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
    32x4  %29 = fadd %26, %28
                @store_deref (%20, %29) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constructor's folded arguments `-1.0` and `2.0 * 3.0` are constant lanes, stored first; Mesa's
     * last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = vec4(-1.0, a.y, 2.0 * 3.0, 1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec3)
    32x3   %1 = load_const (0xbf800000, 0x40c00000, 0x3f800000) = (-1.000000, 6.000000, 1.000000)
                @store_deref (%0, %1 (-1.000000, 6.000000, 1.000000)) (wrmask=xyz, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxyz
                @store_deref (%2, %5) (wrmask=xzw, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.y
    32x4  %10 = mov %9.xxxx
                @store_deref (%6, %10) (wrmask=y, access=none)
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
    32    %12 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a const local's folded initializer and a local's constant initializer (`3.0 * 0.5`, its assignment
     * unfolded) stored at the top, the last declared first; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { const float k = -2.0; float y = 3.0 * 0.5; gl_Position = a * k * y + u * y; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &y (function_temp highp float)
    32     %1 = load_const (0x3fc00000 = 1.500000)
                @store_deref (%0, %1 (1.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &k (function_temp highp float)
    32     %3 = load_const (0xc0000000 = -2.000000)
                @store_deref (%2, %3 (-2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp (function_temp float)
    32     %5 = load_const (0x40400000 = 3.000000)
                @store_deref (%4, %5 (3.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0x3f000000 = 0.500000)
                @store_deref (%6, %7 (0.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0xc0000000 = -2.000000)
                @store_deref (%8, %9 (-2.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &y (function_temp highp float)
    32    %11 = deref_var &const_temp (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &const_temp#1 (function_temp float)
    32    %14 = @load_deref (%13) (access=none)
    32    %15 = fmul %12, %14
                @store_deref (%10, %15) (wrmask=x, access=none)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32    %17 = deref_var &a (shader_in highp vec4)
    32x4  %18 = @load_deref (%17) (access=none)
    32    %19 = deref_var &const_temp#2 (function_temp float)
    32    %20 = @load_deref (%19) (access=none)
    32x4  %21 = fmul %18, %20.xxxx
    32    %22 = deref_var &y (function_temp highp float)
    32    %23 = @load_deref (%22) (access=none)
    32x4  %24 = fmul %21, %23.xxxx
    32    %25 = deref_var &u (uniform highp vec4)
    32x4  %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &y (function_temp highp float)
    32    %28 = @load_deref (%27) (access=none)
    32x4  %29 = fmul %26, %28.xxxx
    32x4  %30 = fadd %24, %29
                @store_deref (%16, %30) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a division of constants is an fdiv of two const_temps (an operand is not folded); Mesa's last dump:
     * after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * (vec4(1.0, 2.0, 3.0, 4.0) / 8.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x3f800000, 0x40000000, 0x40400000, 0x40800000) = (1.000000, 2.000000, 3.000000, 4.000000)
                @store_deref (%0, %1 (1.000000, 2.000000, 3.000000, 4.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x41000000 = 8.000000)
                @store_deref (%2, %3 (8.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_Position (shader_out highp vec4)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp (function_temp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &const_temp#0 (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32x4  %11 = fdiv %8, %10.xxxx
    32x4  %12 = fmul %6, %11
                @store_deref (%4, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* reassociate_constant moves u_b's read behind the constants' product (glsl::passes_nir): read where
     * glsl_to_nir visits it; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { gl_Position = a * ((u_b * 1.0) * u_q * 8.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x41000000 = 8.000000)
                @store_deref (%0, %1 (8.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
                @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_Position (shader_out highp vec4)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp (function_temp float)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &const_temp#0 (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = fmul %8, %10
    32    %12 = deref_var &u_q (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = fmul %11, %13
    32    %15 = deref_var &u_b (uniform highp float)
    32    %16 = @load_deref (%15) (access=none)
    32    %17 = fmul %14, %16
    32x4  %18 = fmul %6, %17.xxxx
                @store_deref (%4, %18) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a const local read in a call's argument is its value; its other read grafted; Mesa's last dump:
     * after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { const float k = 2.0; gl_Position = min(a, k) + a * k; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &k (function_temp highp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &gl_Position (shader_out highp vec4)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &const_temp (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32x4  %11 = fmin %8, %10.xxxx // preserve:inf,nan
    32    %12 = deref_var &a (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &const_temp#0 (function_temp float)
    32    %15 = @load_deref (%14) (access=none)
    32x4  %16 = fmul %13, %15.xxxx
    32x4  %17 = fadd %11, %16
                @store_deref (%6, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* constant initializers of a vector and of a negated literal, the reads grafted; Mesa's last dump:
     * after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { vec4 c = vec4(1.0); float x = -1.5; gl_Position = a + c * x; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &x (function_temp highp float)
    32     %1 = load_const (0xbfc00000 = -1.500000)
                @store_deref (%0, %1 (-1.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &c (function_temp highp vec4)
    32x4   %3 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%2, %3 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &const_temp (function_temp vec4)
    32x4   %5 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%4, %5 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0x3fc00000 = 1.500000)
                @store_deref (%6, %7 (1.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = deref_var &a (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &const_temp (function_temp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &const_temp#1 (function_temp float)
    32    %14 = @load_deref (%13) (access=none)
    32    %15 = fneg %14 // preserve:inf
    32x4  %16 = fmul %12, %15.xxxx
    32x4  %17 = fadd %10, %16
                @store_deref (%8, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a const vector local: its constructor's folded argument makes it a
     * constant; its read as a constructor's argument is its value, its other
     * read grafted; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform float u_q; uniform float u_b; void main() { const vec2 k = vec2(1.0, -2.0); gl_Position = vec4(min(a.xy, vec2(0.5, -0.5)), k) + a * k.y; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &k (function_temp highp vec2)
    32x2   %1 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%0, %1 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp (function_temp vec2)
    32x2   %3 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%2, %3 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp vec2)
    32x2   %5 = load_const (0x3f000000, 0xbf000000) = (0.500000, -0.500000)
                @store_deref (%4, %5 (0.500000, -0.500000)) (wrmask=xy, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp vec2)
    32x2   %7 = load_const (0x3f800000, 0xc0000000) = (1.000000, -2.000000)
                @store_deref (%6, %7 (1.000000, -2.000000)) (wrmask=xy, access=none)
    32     %8 = deref_var &vec_ctor (function_temp highp vec4)
    32     %9 = deref_var &const_temp (function_temp vec2)
    32x2  %10 = @load_deref (%9) (access=none)
    32x4  %11 = mov %10.xxxy
                @store_deref (%8, %11) (wrmask=zw, access=none)
    32    %12 = deref_var &vec_ctor (function_temp highp vec4)
    32    %13 = deref_var &a (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32x2  %15 = mov %14.xy
    32    %16 = deref_var &const_temp#0 (function_temp vec2)
    32x2  %17 = @load_deref (%16) (access=none)
    32x2  %18 = fmin %15, %17 // preserve:inf,nan
    32x4  %19 = mov %18.xyxx
                @store_deref (%12, %19) (wrmask=xy, access=none)
    32    %20 = deref_var &gl_Position (shader_out highp vec4)
    32    %21 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &a (shader_in highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32    %25 = deref_var &const_temp#1 (function_temp vec2)
    32x2  %26 = @load_deref (%25) (access=none)
    32    %27 = mov %26.y
    32x4  %28 = fmul %24, %27.xxxx
    32x4  %29 = fadd %22, %28
                @store_deref (%20, %29) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a global written once and read once is not grafted (opt_tree_grafting.cpp:394): its store stays ahead of the
     * gl_Position store; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute highp vec4 a_pos; attribute highp vec4 a_v; varying highp vec4 v; highp vec4 g; void main() { g = a_v * 2.0; gl_Position = a_pos; v = g; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp vec4 g
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &g (function_temp highp vec4)
    32     %3 = deref_var &a_v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    32x4   %7 = fmul %4, %6.xxxx
                @store_deref (%2, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = deref_var &a_pos (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &v (shader_out highp vec4)
    32    %12 = deref_var &g (function_temp highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
];

/// The hand cases: the translation is Mesa's NIR before
/// `nir_lower_vars_to_ssa`, line for line after the normalisation.
#[test]
fn the_translation_is_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// The printed text is the core printer's, with the function temporaries'
/// `decl_var` lines Mesa writes (c09 of the cases: `r` and `t`).
#[test]
fn the_translation_declares_the_locals_as_mesa_does() {
    let src = CASES[10].src;
    assert!(src.contains("vec4 r = t;"));
    let ours = nir_text(SHC_STAGE_VERTEX, src, None).expect("translated");
    for want in
        ["    decl_var  INTERP_MODE_NONE none highp vec4 r\n", "    decl_var  INTERP_MODE_NONE none highp vec4 t\n"]
    {
        assert!(ours.contains(want), "{ours}");
    }
}

/// GLSL folds a constant call to asin, acos and atan (of one and of two
/// arguments) with glibc's asinf, acosf, atanf and atan2f. The front end
/// expands these built-ins with float compares, which the classifier sets
/// aside, so the fold is checked here on the module itself: each call's
/// value is the bits of Mesa's load_const (drawn on Mesa 26.2.1's
/// drm-shim: `gl_Position = a * vec4(asin(0.3), ..)`, its last dump before
/// nir_lower_vars_to_ssa).
#[test]
fn glsl_const_folds_the_inverse_trigonometric_calls_with_glibc_s_bits() {
    let src =
        "attribute vec4 a; void main() { gl_Position = a * vec4(asin(0.3), acos(0.3), atan(3.0), atan(1.0, -2.0)); }";
    let _k = store::test_keep();
    let got = store::with_scratch(|s| {
        let l = codegen::lower_source_nir(SHC_STAGE_VERTEX, src.as_bytes(), &[], s).expect("the front end takes it");
        let m = &l.module;
        let folded = super::glsl_const::fold(m, &[], &[], s).expect("folded").expect("something to fold");
        (0..m.instrs.len())
            .filter(|&i| {
                matches!(m.origin_of(crate::shaderc::online::ir::ValueId(i as u32)), Some(Origin::Builtin { .. }))
            })
            .map(|i| match folded.instrs[i] {
                crate::shaderc::online::ir::Op::ConstF32(b) => b[0],
                ref op => panic!("call {i} not folded: {op:?}"),
            })
            .collect::<Vec<u32>>()
    })
    .expect("the scratch arena is free");
    assert_eq!(got, [0x3e9c_00ad, 0x3fa2_0faf, 0x3f9f_e0bb, 0x402b_6374]);
}

/// A shape outside the class or outside the translation's rules is a
/// refusal by name.
#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    let vs = |body: &str| format!("attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() {{ {body} }}");
    let cases: &[(u32, String, &str)] = &[
        (SHC_STAGE_VERTEX, vs("gl_Position = radians(a);"), "a call to radians"),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = vec4(a.xy * u.zw.xx, 0.0, 1.0);"),
            "a value read in one lane into several",
        ),
        (SHC_STAGE_VERTEX, vs("gl_Position = vec4(degrees(2.0));"), "a constant call to degrees (Mesa evaluates it"),
        (SHC_STAGE_VERTEX, vs("gl_Position = vec4(reflect(a.x * u.y, u.x));"), "a call to reflect of floats whose I"),
        (SHC_STAGE_VERTEX, vs("gl_Position = vec4(distance(a.xy, vec2(0.5)));"), "a call to distance, faceforward"),
        (SHC_STAGE_VERTEX, vs("gl_Position = 2.0 * normalize(a * u);"), "a call to normalize of a product"),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = vec4(reflect(a.xyz, vec3(0.0, 0.0, 1.0)), 1.0);"),
            "a call to reflect whose N is a product or a constant",
        ),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = vec4(reflect(a.xyz, u.xyz * a.w), 1.0);"),
            "a call to reflect whose N is a product or a constant",
        ),
        (SHC_STAGE_VERTEX, vs("gl_Position = vec4(cross(a.xyz * u.x, u.xyz), 1.0);"), "a call to cross of a product"),
        (SHC_STAGE_VERTEX, vs("gl_Position = clamp(a, 0.0, u.x);"), "a call to clamp with constant bounds other"),
        (SHC_STAGE_VERTEX, vs("gl_Position = clamp(max(a, u), 0.0, 1.0);"), "a call to clamp of a min or max"),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = vec4(normalize(vec3(u_m * a)), 1.0);"),
            "a built-in's argument with a shared value",
        ),
        (
            SHC_STAGE_VERTEX,
            "attribute vec4 a; uniform mat2 u_n; void main() { gl_Position = vec4(a.xy * u_n, 0.0, 1.0); }".into(),
            "a variable read once for several users",
        ),
        (SHC_STAGE_VERTEX, vs("gl_Position = a * radians(0.5);"), "a constant call to radians (Mesa evaluates it"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a * mix(1.0, 2.0, 0.5);"), "a constant call to mix (Mesa evaluates it"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a * sqrt(-1.0);"), "a constant expression whose value is NaN"),
        (
            SHC_STAGE_VERTEX,
            /* mediump: glsl_const.rs `reassociated` takes a highp
             * operation only */
            vs("mediump vec4 m = a; gl_Position = (m * 2.0) * -3.0;"),
            "a constant expression that is no literal in a sum or product with a constant",
        ),
        (
            SHC_STAGE_VERTEX,
            vs("const float k = 2.0; gl_Position = (a * 2.0) * k;"),
            "a constant expression that is no literal in a sum or product with a constant",
        ),
        (SHC_STAGE_VERTEX, vs("gl_Position = clamp(a, 0.0, 2.0);"), "a call to clamp with constant bounds other"),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = min(max(a, 0.0), 0.5);"),
            "a min of a max with constants that GLSL's opt_algebraic makes sat(min(x, b))",
        ),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = min(max(a, -1.0), 2.0);"),
            "a min of a max with constants no saturate rule",
        ),
        (
            SHC_STAGE_VERTEX,
            vs("vec4 t = max(a, 0.0); gl_Position = min(t, 1.0);"),
            "a min of a max with constants through a grafted local",
        ),
        (SHC_STAGE_VERTEX, vs("gl_Position = max(min(max(a, 0.0), 1.0), u);"), "a saturate in a longer tree"),
        /* a lane's post-increment read as a value (from_ir/cf.rs) */
        (SHC_STAGE_VERTEX, vs("vec4 t = a * u; gl_Position = vec4(t.x++);"), "an increment or decrement"),
        (
            SHC_STAGE_VERTEX,
            vs("vec4 t = a * u; float x = t.x; gl_Position = vec4(x, (t = u).y, 0.0, 1.0);"),
            "a right-hand side the IR computes ahead of a store to a local it reads",
        ),
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = vec4(mat3(vec3(u.x, a.y, 0.0), u.xyz, a.xyz) * vec3(0.5), 1.0);"),
            "a matrix product the translation does not build",
        ),
        /* a loop whose body ends in a break (from_ir/cf.rs) */
        (
            SHC_STAGE_VERTEX,
            vs("gl_Position = a; for (int i = 0; i < 2; i++) { gl_Position += u; break; }"),
            "a loop whose body ends in a break",
        ),
        (SHC_STAGE_VERTEX, vs("mat2 m = mat2(a.xy, a.zw); gl_Position = vec4(m[0], m[1]);"), "a matrix constructor"),
        /* int and bool values and ?: are built (from_ir_int_bool_tests.rs,
         * from_ir_cf_tests.rs); a ?: of a constant condition is not */
        (SHC_STAGE_VERTEX, vs("gl_Position = a * (true ? u.y : u.z);"), "a ?: of a constant condition"),
        (
            SHC_STAGE_FRAGMENT,
            /* a return the front end flags (one in a branch where it
             * stood is taken: tests/mali_snir_returns.rs) */
            "precision highp float; varying vec4 v; void main() { gl_FragColor = v; if (v.x > 0.5) { if (v.y > 0.5) \
             return; gl_FragColor *= 0.5; } }"
                .into(),
            "control flow",
        ),
    ];
    for (stage, src, want) in cases {
        match nir_text(*stage, src, None) {
            Err(PassError::Refused { shape: what, .. }) => {
                assert!(what.contains(want), "{src}: refused for {what:?}, not {want:?}")
            }
            other => panic!("{src}: {other:?}, not a refusal for {want:?}"),
        }
    }
    /* a highp `-3.0` (a negation of a literal) moves as GLSL moves it
     * (glsl_const.rs `reassociated`), and the swap is then refused where a
     * literal `3.0`'s is: a vector product made one of two scalars
     * (glsl.rs `reassociate_constant`) */
    for k in ["-3.0", "3.0"] {
        let src = vs(&format!("gl_Position = (a * 2.0) * {k};"));
        match nir_text(SHC_STAGE_VERTEX, &src, None) {
            Err(PassError::Mali(crate::shaderc::online::mali::MaliError::ArithConstant)) => {}
            other => panic!("{src}: {other:?}, not the swap's ArithConstant"),
        }
    }
    /* a module without the origin table: the product's front end */
    let src = "attribute vec4 a; void main() { gl_Position = a; }";
    let _k = store::test_keep();
    let refused = store::with_scratch(|s| {
        let l = codegen::lower_source(SHC_STAGE_VERTEX, src.as_bytes(), &[], s).expect("the front end takes it");
        match from_ir::shader_of(&l.module, None, &|_: &str| false, s) {
            Err(PassError::Refused { shape: what, .. }) => what,
            Ok(_) => "translated",
            Err(PassError::Mali(_)) => "the translation's own error",
        }
    })
    .expect("the scratch arena is free");
    assert!(refused.starts_with("no origin table"), "{refused}");
}

/// The committed reference pairs through the classifier (section 1 of the
/// note), and every stage in the class through the translation: the
/// counts are printed, none is pinned (a pinned count is a line every
/// branch edits). A stage in the class translates or is refused by name;
/// the compiler's own error is a defect. The link of the two stages is no
/// condition of the class (scope.rs): the pipeline makes it.
#[test]
fn the_classifier_counts_the_committed_pairs() {
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
    /* SNIR_FROM_IR_DUMP=<dir> writes each in-class stage's text (or its
     * refusal) to <dir>/<pair>.<vs|fs>.ours, for a comparison with Mesa's
     * dumps outside the tree */
    let dump = std::env::var("SNIR_FROM_IR_DUMP").ok();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".expect.json").map(String::from))
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.vert")).is_file())
        .filter(|n| std::path::Path::new(&format!("{dir}/{n}.frag")).is_file())
        .collect();
    names.sort();
    let mut out: Vec<(&'static str, u32)> = Vec::new();
    let mut count = |what: &'static str| match out.iter_mut().find(|(w, _)| *w == what) {
        Some(e) => e.1 += 1,
        None => out.push((what, 1)),
    };
    /* stages in the class, pairs with both, stages translated */
    let mut pairs = 0;
    /* risk R2 of the note (section 9): the values of the in-class stages
     * whose origin is not Plain, by kind (Sub, Div, Div by a literal,
     * MatVec, IncDec, Builtin), and of how many values */
    let (mut origins, mut values) = ([0u32; 6], 0u32);
    let (mut vs_in, mut fs_in, mut both, mut vs_ok, mut fs_ok) = (0u32, 0u32, 0u32, 0u32, 0u32);
    for n in &names {
        let vs = std::fs::read_to_string(format!("{dir}/{n}.vert")).expect("the vertex shader");
        let fs = std::fs::read_to_string(format!("{dir}/{n}.frag")).expect("the fragment shader");
        pairs += 1;
        let mut ins = [false; 2];
        for (k, (stage, src)) in [(SHC_STAGE_VERTEX, &vs), (SHC_STAGE_FRAGMENT, &fs)].into_iter().enumerate() {
            let fp16 = fp16_names(stage, src);
            let _k = store::test_keep();
            let verdict = store::with_scratch(|s| {
                let Ok(l) = codegen::lower_source_nir(stage, src.as_bytes(), &[], s) else {
                    return Err("the front end refuses");
                };
                scope::owns(&l.module, &|x: &str| fp16.iter().any(|y| y == x)).map_err(|e| match e {
                    PassError::Refused { shape: w, .. } => w,
                    PassError::Mali(_) => "the classifier's own error",
                })?;
                let mut kinds = [0u32; 6];
                for o in l.module.origin {
                    let k = match o {
                        /* a built-in's step is no GLSL operation, an
                         * initializer, a matrix's column store, an
                         * indexed read, an assignment's or a step's value,
                         * a run-time index's select or a structure's slot
                         * store no operation at all */
                        Origin::Plain
                        | Origin::Step
                        | Origin::Init { .. }
                        | Origin::GlobalInit { .. }
                        | Origin::Column { .. }
                        | Origin::Element
                        | Origin::CtorArg { .. }
                        | Origin::PostCopy
                        | Origin::AssignValue
                        | Origin::Select { .. }
                        | Origin::LoopStep
                        | Origin::Index
                        | Origin::IndexStore
                        | Origin::Whole { .. }
                        | Origin::BuiltinConstant { .. }
                        | Origin::FoldedIndex { .. } => continue,
                        Origin::Sub => 0,
                        Origin::Div { literal: None } => 1,
                        Origin::Div { literal: Some(_) } => 2,
                        Origin::MatVec => 3,
                        Origin::IncDec => 4,
                        Origin::Builtin { .. } => 5,
                    };
                    kinds[k] += 1;
                }
                Ok((kinds, l.module.instrs.len() as u32))
            })
            .expect("the scratch arena is free");
            match verdict {
                Ok((kinds, n)) => {
                    ins[k] = true;
                    for (a, b) in origins.iter_mut().zip(kinds) {
                        *a += b;
                    }
                    values += n;
                }
                Err(w) => count(w),
            }
        }
        vs_in += ins[0] as u32;
        fs_in += ins[1] as u32;
        both += (ins[0] && ins[1]) as u32;
        for (k, (stage, src)) in [(SHC_STAGE_VERTEX, &vs), (SHC_STAGE_FRAGMENT, &fs)].into_iter().enumerate() {
            if !ins[k] {
                continue;
            }
            let other = if k == 0 { &fs } else { &vs };
            let texts = nir_texts(stage, src, Some(other));
            if let Some(dir) = &dump {
                let (io, ours) = match &texts {
                    Ok((io, t)) => (io.clone(), t.clone()),
                    Err(e) => (String::new(), format!("refused: {e:?}\n")),
                };
                let st = if k == 0 { "vs" } else { "fs" };
                std::fs::write(format!("{dir}/{n}.{st}.ours"), ours).expect("the dump directory");
                /* the IO decl_var lines, for a comparison with the print
                 * inside the link's first gl_nir_opts */
                if texts.is_ok() {
                    std::fs::write(format!("{dir}/{n}.{st}.io"), io).expect("the dump directory");
                }
            }
            let text = texts.map(|t| t.1);
            match text {
                Ok(_) => {
                    if k == 0 {
                        vs_ok += 1
                    } else {
                        fs_ok += 1
                    }
                }
                Err(PassError::Refused { shape: w, .. }) => count(w),
                /* the GLSL passes' refusal of a tree no class takes, by
                 * name (glsl.rs; from_ir_join_tests.rs reads it so too) */
                Err(PassError::Mali(
                    e @ (crate::shaderc::online::mali::MaliError::ArithConstant
                    | crate::shaderc::online::mali::MaliError::Rebalance),
                )) => count(e.message()),
                Err(PassError::Mali(e)) => panic!("{n}: the translation's own error {e:?}"),
            }
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    std::println!(
        "committed pairs: {pairs}; in class vertex {vs_in}, fragment {fs_in}, both stages {both}; translated vertex \
         {vs_ok}, fragment {fs_ok}"
    );
    std::println!(
        "origin table of the in-class stages: {} of {values} values not Plain: Sub {}, Div {} (by a literal {}), \
         MatVec {}, IncDec {}, Builtin {}",
        origins.iter().sum::<u32>(),
        origins[0],
        origins[1] + origins[2],
        origins[2],
        origins[3],
        origins[4],
        origins[5]
    );
    std::println!("refusals (classifier, then translation), by name:");
    for (what, k) in &out {
        std::println!("{k:6}  {what}");
    }
    assert!(vs_in > 0 && fs_in > 0, "the class is not empty");
}
