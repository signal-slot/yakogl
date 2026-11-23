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
//! (from_ir.rs). Both texts are compared after the normalisation of the
//! reference script (docs/notes/mali-shader-nir.md section 7.2): the
//! `decl_var` lines dropped, the SSA names numbered in order of
//! definition, the function temporaries renamed `t0`, `t1`, ... in order
//! of first use, the name comments dropped, the white space reduced.

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir;
use super::print;
use super::scope::{self, Link, Refusal};
use crate::shaderc::online::codegen;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The uniforms of `src` declared mediump or lowp (mod.rs
/// `lowered_vs_constants`'s test).
fn fp16_names(stage: u32, src: &str) -> Vec<String> {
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
/// (the defs numbered first), or its refusal.
fn nir_text(stage: u32, src: &str, link: &Link) -> Result<String, Refusal> {
    let fp16 = fp16_names(stage, src);
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let mut sh = from_ir::shader_of(&l.module, link, &|n: &str| fp16.iter().any(|x| x == n), s)?;
        sh.index_ssa_defs();
        let mut out = String::new();
        print::function_impl(&mut sh, "main", &mut out).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        Ok(out)
    })
    .expect("the scratch arena is free")
}

/// The reference script's normalisation of one function body.
fn normalise(text: &str) -> String {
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

struct Case {
    stage: u32,
    src: &'static str,
    mesa: &'static str,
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
    /* a dot product into a grafted local; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec3 a_n; uniform vec3 u_l; void main() { float d = dot(a_n, u_l); gl_Position = a_pos * d; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float d
    decl_var  INTERP_MODE_NONE none highp float dot_retval
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &a_n (shader_in highp vec3)
    32x3  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &u_l (uniform highp vec3)
    32x3  %6 = @load_deref (%5) (access=none)
    32    %7 = fdot3 %4, %6
    32x4  %8 = fmul %2, %7.xxxx
               @store_deref (%0, %8) (wrmask=xyzw, access=none)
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
    /* inversesqrt of a lane, sqrt; Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; void main() { gl_Position = a_pos * inversesqrt(a_pos.w) + sqrt(a_pos); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float inversesqrt_retval
    decl_var  INTERP_MODE_NONE none highp vec4 sqrt_retval
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &a_pos (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = mov %4.w
    32     %6 = frsq %5
    32x4   %7 = fmul %2, %6.xxxx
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
];

/// The hand cases: the translation is Mesa's NIR before
/// `nir_lower_vars_to_ssa`, line for line after the normalisation.
#[test]
fn the_translation_is_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, &Link::default()) {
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
    let ours = nir_text(SHC_STAGE_VERTEX, src, &Link::default()).expect("translated");
    for want in
        ["    decl_var  INTERP_MODE_NONE none highp vec4 r\n", "    decl_var  INTERP_MODE_NONE none highp vec4 t\n"]
    {
        assert!(ours.contains(want), "{ours}");
    }
}

/// A shape outside the class or outside the translation's rules is a
/// refusal by name.
#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    let vs = |body: &str| format!("attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() {{ {body} }}");
    let cases: &[(u32, String, &str)] = &[
        (SHC_STAGE_VERTEX, vs("gl_Position = a - u;"), "an fadd of an fneg"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a / u;"), "an fmul of an frcp"),
        (SHC_STAGE_VERTEX, vs("gl_Position = pow(a, u);"), "pow"),
        (SHC_STAGE_VERTEX, vs("gl_Position = u_m * (a * u).wzyx;"), "an ffma other than a matrix product"),
        (SHC_STAGE_VERTEX, vs("gl_Position = (u_m * u_m) * a;"), "a matrix product of a matrix product"),
        (SHC_STAGE_VERTEX, vs("gl_Position = vec4(length(a));"), "a variable read once for several users"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a * sin(3.0);"), "an operation of constants alone"),
        (SHC_STAGE_VERTEX, vs("gl_Position = clamp(a, 0.0, 1.0);"), "a min of a max"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a; if (a.x > u.x) gl_Position = u;"), "control flow: an if"),
        (SHC_STAGE_VERTEX, vs("mat2 m = mat2(a.xy, a.zw); gl_Position = vec4(m[0], m[1]);"), "several slots"),
        (SHC_STAGE_VERTEX, vs("gl_Position = a * float(int(u.x));"), "int"),
        (
            SHC_STAGE_VERTEX,
            "attribute vec4 a; uniform mediump vec4 u; void main() { gl_Position = a * u; }".into(),
            "a mediump or lowp uniform",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision highp float; uniform sampler2D s; varying vec2 v; void main() { gl_FragColor = texture2D(s, v); }"
                .into(),
            "a texture look-up",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision mediump float; varying vec4 v; void main() { gl_FragColor = v * 2.0; }".into(),
            "mediump",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision highp float; varying vec4 v; void main() { gl_FragColor = v; if (v.x > 0.5) discard; }".into(),
            "control flow",
        ),
    ];
    for (stage, src, want) in cases {
        match nir_text(*stage, src, &Link::default()) {
            Err(Refusal::Shape(what)) => assert!(what.contains(want), "{src}: refused for {what:?}, not {want:?}"),
            other => panic!("{src}: {other:?}, not a refusal for {want:?}"),
        }
    }
    /* the link facts */
    let src = "attribute vec4 a; void main() { gl_Position = a; }";
    for (link, want) in [
        (Link { moved: 1, vs_constants: false }, "moves an expression"),
        (Link { moved: 0, vs_constants: true }, "vertex constant"),
    ] {
        match nir_text(SHC_STAGE_VERTEX, src, &link) {
            Err(Refusal::Shape(what)) => assert!(what.contains(want), "{what}"),
            other => panic!("{other:?}"),
        }
    }
}

/// The committed reference pairs through the classifier (section 1 of the
/// note), with the link facts the old path takes, and every stage in the
/// class through the translation: the counts are printed, none is pinned
/// (a pinned count is a line every branch edits). A stage in the class
/// translates or is refused by name; the compiler's own error is a defect.
///
/// The link facts come from the old path (its fragment record's moved
/// expressions, its `fs_constants`), so a pair the old path refuses has
/// none: its stages are classified without them and counted apart, as an
/// upper bound.
#[test]
fn the_classifier_counts_the_committed_pairs() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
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
    /* [link facts known, unknown]: stages in the class, pairs with both,
     * stages translated */
    let (mut pairs, mut unknown) = (0, 0);
    let (mut vs_in, mut fs_in, mut both, mut vs_ok, mut fs_ok) = ([0; 2], [0; 2], [0; 2], [0; 2], [0; 2]);
    for n in &names {
        let vs = std::fs::read_to_string(format!("{dir}/{n}.vert")).expect("the vertex shader");
        let fs = std::fs::read_to_string(format!("{dir}/{n}.frag")).expect("the fragment shader");
        pairs += 1;
        let facts = link_facts(&vs, &fs);
        let u = facts.is_none() as usize;
        unknown += u;
        let link = facts.unwrap_or_default();
        let mut ins = [false; 2];
        for (k, (stage, src)) in [(SHC_STAGE_VERTEX, &vs), (SHC_STAGE_FRAGMENT, &fs)].into_iter().enumerate() {
            let fp16 = fp16_names(stage, src);
            let _k = store::test_keep();
            let verdict = store::with_scratch(|s| {
                let Ok(l) = codegen::lower_source(stage, src.as_bytes(), &[], s) else {
                    return Err("the front end refuses");
                };
                scope::owns(&l.module, &link, &|x: &str| fp16.iter().any(|y| y == x)).map_err(|e| match e {
                    Refusal::Shape(w) => w,
                    Refusal::Error(_) => "the classifier's own error",
                })
            })
            .expect("the scratch arena is free");
            match verdict {
                Ok(()) => ins[k] = true,
                Err(w) if u == 0 => count(w),
                Err(_) => {}
            }
        }
        vs_in[u] += ins[0] as u32;
        fs_in[u] += ins[1] as u32;
        both[u] += (ins[0] && ins[1]) as u32;
        for (k, (stage, src)) in [(SHC_STAGE_VERTEX, &vs), (SHC_STAGE_FRAGMENT, &fs)].into_iter().enumerate() {
            if !ins[k] {
                continue;
            }
            match nir_text(stage, src, &link) {
                Ok(_) => {
                    if k == 0 {
                        vs_ok[u] += 1
                    } else {
                        fs_ok[u] += 1
                    }
                }
                Err(Refusal::Shape(w)) if u == 0 => count(w),
                Err(Refusal::Shape(_)) => {}
                Err(Refusal::Error(e)) => panic!("{n}: the translation's own error {e:?}"),
            }
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    std::println!("committed pairs: {pairs}, of which {unknown} the old path refuses (no link facts)");
    for (u, which) in
        [(0, "pairs with link facts"), (1, "pairs without link facts, classified as if the link moved nothing")]
    {
        std::println!(
            "{which}: in class vertex {}, fragment {}, both stages {}; translated vertex {}, fragment {}",
            vs_in[u],
            fs_in[u],
            both[u],
            vs_ok[u],
            fs_ok[u]
        );
    }
    std::println!("refusals of the pairs with link facts (classifier, then translation), by name:");
    for (what, k) in &out {
        std::println!("{k:6}  {what}");
    }
    assert!(vs_in[0] > 0 && fs_in[0] > 0, "the class is not empty");
}

/// The link facts of a pair as the old path finds them: the fragment
/// shader's moved expressions (its record) and whether the vertex shader
/// gives it constant lanes (mod.rs `fs_constants`). None when the old path
/// refuses either.
fn link_facts(vs: &str, fs: &str) -> Option<Link> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let consts = super::super::fs_constants(vs.as_bytes(), fs.as_bytes(), s).ok()?;
        let (sh, _) =
            codegen::compile_linked_blocks(SHC_STAGE_FRAGMENT, fs.as_bytes(), 0, &[], s, store::keep()).ok()?;
        let moved = super::super::MaliShader::of(&sh)?.moved.len();
        crate::shaderc::online::backend::release(&sh);
        Some(Link { moved, vs_constants: consts.is_some() })
    })
    .expect("the scratch arena is free")
}
