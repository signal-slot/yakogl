// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR's program link leaves the vertex shader as Mesa's
//! `pco_link_nir` does (issue #29942): a varying the fragment shader does
//! not read is not stored, and one the vertex shader writes as a constant
//! is read by the fragment shader as that constant and not stored either.
//! The vertex output size picks the VDM's vertex cache and the instances per
//! vertex task (driver/src/pvr_vdm_ppp_gen.c, Mesa's table), and each dword
//! is 4 bytes per vertex in the parameter buffer.
//!
//! Each program goes through the entry points in the GL core's order: the
//! two stages' own compiles, `compile_vs_linked` with no map (the program's
//! vertex shader for its fragment shader), then `link`. The picture is
//! checked on the words: the program's vertex shader writes exactly the
//! dwords the fragment shader reads (`uvsw.write`'s addresses against the
//! fragment record's offsets), its code is the code of the same source with
//! the dropped store taken out, and the fragment shader's code is the code
//! of its source with the constant written in place of the varying. And on
//! the host USC byte model (tests/usc_exec): the pixel of a triangle's
//! centre is the same bits before and after the link.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_link_varyings
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr"))]
use core::ffi::c_char;
use std::collections::BTreeSet;
use std::sync::Mutex;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{release_shader, varying_name, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

fn log_text(log: &[c_char]) -> String {
    let bytes: Vec<u8> = log.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn compile(stage: u32, src: &str) -> ShcShader {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "compiles: {}", log_text(&log));
    out
}

/// A linked program: the vertex shader's own record, the program's vertex
/// shader, and the fragment shader as the link left it.
struct Program {
    own_vs: ShcShader,
    vs: ShcShader,
    fs: ShcShader,
    /// `compile_vs_linked` built a vertex shader for the program (0), or the
    /// shader's own record is the program's (1).
    relinked: i32,
}

impl Drop for Program {
    fn drop(&mut self) {
        if self.relinked == 0 {
            release_shader(&self.vs);
        }
        release_shader(&self.own_vs);
        release_shader(&self.fs);
    }
}

fn link(vs_src: &str, fs_src: &str) -> Program {
    let own_vs = compile(SHC_STAGE_VERTEX, vs_src);
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    let text = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let relink = SHC_ONLINE.compile_vs_linked.expect("registered");
    // SAFETY: a NUL-terminated source, the program's fragment shader, an
    // output and a log of the size announced.
    let relinked =
        unsafe { relink(text.as_ptr() as *const c_char, core::ptr::null(), &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    assert!(relinked == 0 || relinked == 1, "the program's vertex shader: {}", log_text(&log));
    if relinked == 1 {
        vs = own_vs;
    }
    let l = SHC_ONLINE.link.expect("registered");
    // SAFETY: two valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "links: {}", log_text(&log));
    Program { own_vs, vs, fs, relinked }
}

fn code(sh: &ShcShader) -> Vec<u32> {
    // SAFETY: the record's code is `usc_dw` dwords.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec()
}

/// The vertex output dwords the program's `uvsw.write`s fill.
fn written_dwords(vs: &ShcShader) -> BTreeSet<u32> {
    let image: Vec<u8> = code(vs).iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut out = BTreeSet::new();
    let mut off = 0usize;
    while off < image.len() {
        let g = decode_group(&image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            if ops_for(r, ph).next().is_some_and(|op| op.name == "uvsw.write") {
                let at = r.get("imm_addr").expect("an address");
                out.extend(at..at + g.hdr.get("rpt").unwrap_or(1));
            }
        }
        if g.total == 0 {
            break;
        }
        off += g.total;
    }
    out
}

/// The fragment record's varyings: name, vertex output offset, components.
fn fs_varyings(fs: &ShcShader) -> Vec<(String, u8, u8)> {
    (0..fs.num_varyings as usize)
        .map(|i| {
            let v = &fs.varyings[i];
            (String::from_utf8_lossy(varying_name(fs, i)).into_owned(), v.vtxout_off, v.components)
        })
        .collect()
}

/// The vertex shader writes every dword the fragment shader reads, and the
/// position, and nothing past its output size.
fn assert_wired(p: &Program) {
    let written = written_dwords(&p.vs);
    for d in 0..4 {
        assert!(written.contains(&d), "gl_Position dword {d}: {written:?}");
    }
    for (name, off, comps) in fs_varyings(&p.fs) {
        for d in u32::from(off)..u32::from(off) + u32::from(comps) {
            assert!(written.contains(&d), "'{name}' reads dword {d} that nothing writes: {written:?}");
        }
    }
    assert!(written.iter().all(|&d| d < u32::from(p.vs.vs_output_size)), "{written:?} within {}", p.vs.vs_output_size);
}

/// Mesa's table (driver/src/pvr_vdm_ppp_gen.c, the BXS-4-64): the
/// instances per vertex task for a vertex output of `n` dwords.
fn instances_per_task(n: u8) -> u32 {
    match (u32::from(n) + 5) * 4 {
        v if v < 14 * 4 => 16,
        v if v < 20 * 4 => 16,
        v if v < 28 * 4 => 12,
        v if v < 44 * 4 => 8,
        _ => 4,
    }
}

const VS: &str = "attribute vec4 a_pos;\n\
varying vec4 v_a;\n\
varying vec2 v_b;\n\
varying vec3 v_c;\n\
void main() {\n\
  v_a = a_pos;\n\
  v_b = a_pos.xy * 0.5;\n\
  v_c = vec3(0.5, 1.0, 2.0);\n\
  gl_Position = a_pos;\n\
}\n";

/// A fragment shader that reads `v_a` and the constant `v_c`, and declares
/// `v_b` without reading it.
const FS_AC: &str = "precision mediump float;\n\
varying vec4 v_a;\n\
varying vec2 v_b;\n\
varying vec3 v_c;\n\
void main() { gl_FragColor = v_a + v_c.xyzx; }\n";

/// A varying the fragment shader does not read is not stored, and the
/// constant one is moved: the vertex output is `gl_Position` and `v_a`.
#[test]
fn an_unread_varying_is_dropped_and_a_constant_one_moves_into_the_fragment_shader() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let p = link(VS, FS_AC);
    assert_eq!(p.own_vs.vs_output_size, 13, "the shader's own record: 4 + 4 + 2 + 3");
    assert_eq!(p.relinked, 0, "the program has a vertex shader of its own");
    assert_eq!(p.vs.vs_output_size, 8, "the program's: gl_Position and v_a");
    assert_eq!(fs_varyings(&p.fs), [("v_a".to_string(), 4, 4)], "v_c is no longer read");
    assert_wired(&p);

    /* the fragment shader is the code of its source with the constant
     * written in place of `v_c` */
    let literal = compile(SHC_STAGE_FRAGMENT, &FS_AC.replace("v_c.xyzx", "vec3(0.5, 1.0, 2.0).xyzx"));
    assert_eq!(code(&p.fs), code(&literal), "the constant is read as the literal");
    release_shader(&literal);
    /* and the vertex shader the code of its source without the two
     * varyings */
    let without = compile(
        SHC_STAGE_VERTEX,
        &VS.replace("varying vec2 v_b;\n", "")
            .replace("varying vec3 v_c;\n", "")
            .replace("v_b = a_pos.xy * 0.5;\n", "")
            .replace("v_c = vec3(0.5, 1.0, 2.0);\n", ""),
    );
    assert_eq!(without.vs_output_size, 8);
    assert_eq!(code(&p.vs), code(&without), "the dropped stores take nothing else with them");
    release_shader(&without);
}

/// The program's vertex shader is keyed by what its fragment shader reads:
/// another fragment shader that reads `v_b` too gets its own, larger
/// vertex shader, and the first pair linked again finds the first record.
#[test]
fn a_vertex_shader_built_for_one_fragment_shader_is_not_another_ones() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let fs_ab = "precision mediump float;\n\
varying vec4 v_a;\n\
varying vec2 v_b;\n\
void main() { gl_FragColor = v_a + v_b.xyxy; }\n";
    let first = link(VS, FS_AC);
    let second = link(VS, fs_ab);
    assert_eq!(second.vs.vs_output_size, 10, "gl_Position, v_a and v_b");
    assert!(!core::ptr::eq(first.vs.priv_, second.vs.priv_), "two records");
    assert_wired(&second);
    let again = link(VS, FS_AC);
    assert!(core::ptr::eq(first.vs.priv_, again.vs.priv_), "the first pair again: its record, from the cache");
    assert!(core::ptr::eq(first.fs.priv_, again.fs.priv_), "and its fragment shader's");
}

/// A program that reads every varying its vertex shader writes, none of
/// them constant, keeps the shader's own record.
#[test]
fn a_program_that_reads_every_varying_keeps_the_shaders_own_record() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let vs = "attribute vec4 a_pos;\nvarying vec4 v_a;\nvarying vec2 v_b;\n\
void main() { v_a = a_pos; v_b = a_pos.zw; gl_Position = a_pos; }\n";
    let fs = "precision mediump float;\nvarying vec4 v_a;\nvarying vec2 v_b;\n\
void main() { gl_FragColor = v_a * v_b.x + v_b.y; }\n";
    let p = link(vs, fs);
    assert_eq!(p.relinked, 1, "nothing to build");
    assert_eq!(p.vs.vs_output_size, 10);
    assert_wired(&p);
}

/// A constant written under an `if`, a uniform, a matrix and an array stay
/// varyings: only a float of one location that the IR shows constant on
/// every path moves. gl_PointSize stays.
#[test]
fn only_a_constant_on_every_path_moves() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let vs = "attribute vec4 a_pos;\nuniform vec2 u_k;\n\
varying vec2 v_if;\nvarying vec2 v_uni;\nvarying mat2 v_m;\nvarying float v_arr[2];\nvarying float v_unread;\n\
void main() {\n\
  v_if = vec2(1.0);\n\
  if (a_pos.x > 0.0) v_if = vec2(2.0);\n\
  v_uni = u_k;\n\
  v_m = mat2(1.0);\n\
  v_arr[0] = 1.0; v_arr[1] = 2.0;\n\
  v_unread = a_pos.w;\n\
  gl_PointSize = 1.0;\n\
  gl_Position = a_pos;\n\
}\n";
    let fs = "precision mediump float;\n\
varying vec2 v_if;\nvarying vec2 v_uni;\nvarying mat2 v_m;\nvarying float v_arr[2];\n\
void main() { gl_FragColor = vec4(v_if + v_uni + v_m[1] + vec2(v_arr[0], v_arr[1]), 0.0, 1.0); }\n";
    let p = link(vs, fs);
    assert_eq!(p.own_vs.vs_output_size, 4 + 2 + 2 + 4 + 2 + 1 + 1, "every varying and gl_PointSize");
    assert_eq!(p.vs.vs_output_size, 4 + 2 + 2 + 4 + 2 + 1, "less v_unread");
    assert_ne!(p.vs.vs_psize_off, yakogl::shaderc::SHC_NO_PSIZE, "gl_PointSize stays");
    let names: Vec<String> = fs_varyings(&p.fs).into_iter().map(|v| v.0).filter(|n| !n.is_empty()).collect();
    for want in ["v_if", "v_uni", "v_m", "v_arr"] {
        assert!(names.iter().any(|n| n.starts_with(want)), "{want} is still read: {names:?}");
    }
    assert_wired(&p);
}

/// A line layer's vertex shader of the shape a vector map draws (our own
/// source): 13 varyings, 26 dwords, for data-driven colour, opacity, blur
/// and width, the line's normal and antialiasing, and a dash pattern.
/// `v_gamma_scale` is 1.0 here (a view with no pitch).
const LINE_VS: &str = "precision highp float;\n\
attribute vec2 a_pos_normal;\n\
attribute vec4 a_data;\n\
attribute vec4 a_color;\n\
attribute vec2 a_opacity_blur;\n\
attribute vec2 a_width_floor;\n\
attribute vec4 a_dash_from;\n\
attribute vec4 a_dash_to;\n\
uniform mat4 u_matrix;\n\
uniform vec2 u_units_to_pixels;\n\
uniform float u_ratio;\n\
uniform float u_device_pixel_ratio;\n\
uniform vec2 u_patternscale_a;\n\
uniform vec2 u_patternscale_b;\n\
uniform float u_tex_y_a;\n\
uniform float u_tex_y_b;\n\
varying vec2 v_normal;\n\
varying vec2 v_width2;\n\
varying float v_gamma_scale;\n\
varying float v_linesofar;\n\
varying vec4 v_color;\n\
varying float v_opacity;\n\
varying float v_blur;\n\
varying vec2 v_tex_a;\n\
varying vec2 v_tex_b;\n\
varying vec4 v_dash_from;\n\
varying vec4 v_dash_to;\n\
varying float v_floorwidth;\n\
varying float v_width;\n\
void main() {\n\
  vec2 pos = floor(a_pos_normal * 0.5);\n\
  vec2 normal = a_pos_normal - 2.0 * pos;\n\
  normal.y = normal.y * 2.0 - 1.0;\n\
  float width = a_width_floor.x;\n\
  float halfwidth = width / 2.0;\n\
  float outset = halfwidth + (halfwidth == 0.0 ? 0.0 : 1.0 / u_device_pixel_ratio);\n\
  vec2 dist = outset * a_data.xy / 63.0;\n\
  float linesofar = (floor(a_data.z / 4.0) + a_data.w * 64.0) * 2.0;\n\
  gl_Position = u_matrix * vec4(pos + dist / u_ratio, 0.0, 1.0);\n\
  v_normal = normal;\n\
  v_width2 = vec2(outset, halfwidth);\n\
  v_gamma_scale = 1.0;\n\
  v_linesofar = linesofar;\n\
  v_color = a_color;\n\
  v_opacity = a_opacity_blur.x;\n\
  v_blur = a_opacity_blur.y;\n\
  v_tex_a = vec2(linesofar * u_patternscale_a.x / a_width_floor.y, normal.y * u_patternscale_a.y + u_tex_y_a);\n\
  v_tex_b = vec2(linesofar * u_patternscale_b.x / a_width_floor.y, normal.y * u_patternscale_b.y + u_tex_y_b);\n\
  v_dash_from = a_dash_from;\n\
  v_dash_to = a_dash_to;\n\
  v_floorwidth = a_width_floor.y;\n\
  v_width = width;\n\
}\n";

/// The fragment shader variant for solid lines: no dash pattern.
const LINE_FS_SOLID: &str = "precision mediump float;\n\
uniform highp float u_device_pixel_ratio;\n\
varying vec2 v_normal;\n\
varying vec2 v_width2;\n\
varying float v_gamma_scale;\n\
varying float v_linesofar;\n\
varying vec4 v_color;\n\
varying float v_opacity;\n\
varying float v_blur;\n\
varying vec2 v_tex_a;\n\
varying vec2 v_tex_b;\n\
varying vec4 v_dash_from;\n\
varying vec4 v_dash_to;\n\
varying float v_floorwidth;\n\
varying float v_width;\n\
void main() {\n\
  float dist = length(v_normal) * v_width2.s;\n\
  float blur2 = (v_blur + 1.0 / u_device_pixel_ratio) * v_gamma_scale;\n\
  float alpha = clamp(min(dist - (v_width2.t - blur2), v_width2.s - dist) / blur2, 0.0, 1.0);\n\
  gl_FragColor = v_color * (alpha * v_opacity);\n\
}\n";

/// The fragment shader variant for dashed lines: the pattern's two rows.
const LINE_FS_DASHED: &str = "precision mediump float;\n\
uniform highp float u_device_pixel_ratio;\n\
uniform float u_sdfgamma;\n\
uniform float u_mix;\n\
uniform sampler2D u_image;\n\
varying vec2 v_normal;\n\
varying vec2 v_width2;\n\
varying float v_gamma_scale;\n\
varying float v_linesofar;\n\
varying vec4 v_color;\n\
varying float v_opacity;\n\
varying float v_blur;\n\
varying vec2 v_tex_a;\n\
varying vec2 v_tex_b;\n\
varying vec4 v_dash_from;\n\
varying vec4 v_dash_to;\n\
varying float v_floorwidth;\n\
varying float v_width;\n\
void main() {\n\
  float dist = length(v_normal) * v_width2.s;\n\
  float blur2 = (v_blur + 1.0 / u_device_pixel_ratio) * v_gamma_scale;\n\
  float alpha = clamp(min(dist - (v_width2.t - blur2), v_width2.s - dist) / blur2, 0.0, 1.0);\n\
  float sdfdist_a = texture2D(u_image, v_tex_a + v_dash_from.xy).a;\n\
  float sdfdist_b = texture2D(u_image, v_tex_b + v_dash_to.xy).a;\n\
  float sdfdist = mix(sdfdist_a, sdfdist_b, u_mix);\n\
  float sdfwidth = min(v_dash_from.z * v_dash_from.w, v_dash_to.z * v_dash_to.w);\n\
  float edge = u_sdfgamma / (sdfwidth * v_floorwidth + v_linesofar * 0.0 + v_width * 0.0 + 1.0);\n\
  alpha *= smoothstep(0.5 - edge, 0.5 + edge, sdfdist);\n\
  gl_FragColor = v_color * (alpha * v_opacity);\n\
}\n";

/// The measurement of issue #29942 on the host: the line program
/// ([`LINE_VS`]) linked with the solid and the dashed fragment shader: the
/// vertex output dwords of the shader's own record and of the program's,
/// and the instances per vertex task each gets from Mesa's table.
#[test]
fn line_shaped_program_output_dwords_before_and_after_the_link() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let mut seen = Vec::new();
    for (name, fs) in [("solid", LINE_FS_SOLID), ("dashed", LINE_FS_DASHED)] {
        let p = link(LINE_VS, fs);
        assert_wired(&p);
        let (before, after) = (p.own_vs.vs_output_size, p.vs.vs_output_size);
        println!(
            "line {name}: vertex output {before} dwords ({} instances per task) -> {after} dwords ({} instances per task)",
            instances_per_task(before),
            instances_per_task(after)
        );
        seen.push((before, after));
    }
    /* solid: the dash pattern's six varyings (14 dwords) are not read, and
     * v_gamma_scale moves: 8 instances per task become 16. Dashed: only
     * v_gamma_scale moves, and the band stays. */
    assert_eq!(seen, [(30, 14), (30, 29)]);
    assert_eq!([instances_per_task(30), instances_per_task(14), instances_per_task(29)], [8, 16, 8]);
}

/// With the attribute locations the link decided (glBindAttribLocation),
/// the program's vertex shader is built for the fragment shader's reads as
/// well: the same output as without a map.
#[test]
fn the_vertex_shader_at_the_links_locations_is_built_for_the_fragment_shader_too() {
    use yakogl::shaderc::{ShcAttribBinding, ShcAttribMap};
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let own = compile(SHC_STAGE_VERTEX, VS);
    let mut fs = compile(SHC_STAGE_FRAGMENT, FS_AC);
    /* `a_pos` bound to location 3 */
    let mut map = ShcAttribMap::ZERO;
    map.count = 1;
    let mut name = [0 as c_char; 32];
    for (d, &c) in name.iter_mut().zip(b"a_pos") {
        *d = c as c_char;
    }
    map.b[0] = ShcAttribBinding { name, location: 3, columns: 1, gl_type: 0x8B52, active: 1, decl: 0 };
    let text = format!("{VS}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let relink = SHC_ONLINE.compile_vs_linked.expect("registered");
    // SAFETY: a NUL-terminated source, a map, the program's fragment shader,
    // an output and a log of the size announced.
    let rc = unsafe { relink(text.as_ptr() as *const c_char, &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", log_text(&log));
    assert_eq!(vs.vs_output_size, 8, "gl_Position and v_a");
    assert_eq!(vs.attribs[0].location, 3, "at the link's location");
    let l = SHC_ONLINE.link.expect("registered");
    // SAFETY: two valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "links: {}", log_text(&log));
    let p = Program { own_vs: own, vs, fs, relinked: 0 };
    assert_eq!(fs_varyings(&p.fs), [("v_a".to_string(), 4, 4)]);
    assert_wired(&p);
}

/// A draw's variants keep what the link changed: the program's vertex
/// shader compiled again for a vertex format (short positions) still stores
/// only `v_a`, and the linked fragment shader compiled again for a blend
/// still reads `v_c` as its constant.
#[test]
fn a_draws_variants_keep_the_links_varyings() {
    use yakogl::shaderc::{VtxFormat, VtxKey, SHC_BF_ONE, SHC_BLEND_ADD, VTX_SHORT};
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let p = link(VS, FS_AC);
    let mut key = VtxKey::NONE;
    key.set(0, VtxFormat::new(VTX_SHORT, 4, true, false));
    let [lo, hi] = key.words();
    let mut v = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.vertex_variant.expect("registered");
    // SAFETY: the program's vertex shader, an output and a log of the size announced.
    let rc = unsafe { f(&p.vs, 0, 0, lo, hi, &mut v, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", log_text(&log));
    assert!(!core::ptr::eq(v.priv_, p.vs.priv_), "a variant of its own");
    assert_eq!(v.vs_output_size, 8, "still gl_Position and v_a");
    release_shader(&v);

    let mut b = ShcShader::ZERO;
    let f = SHC_ONLINE.blend_variant.expect("registered");
    /* any key the PowerVR builds: GL_ONE, GL_ONE additive on one target */
    let key =
        yakogl::shaderc::shc_blend_key(SHC_BF_ONE, SHC_BF_ONE, SHC_BF_ONE, SHC_BF_ONE, SHC_BLEND_ADD, SHC_BLEND_ADD);
    // SAFETY: the linked fragment shader, an output and a log of the size announced.
    let rc = unsafe { f(&p.fs, key, &mut b, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", log_text(&log));
    assert_eq!(fs_varyings(&b), [("v_a".to_string(), 4, 4)], "v_c is still the constant");
    release_shader(&b);
}

/// The bytes of a record's program.
fn image(sh: &ShcShader) -> Vec<u8> {
    code(sh).iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The pixel at the centre of a triangle of `pos` (three vec4) and `col`
/// (three vec4), drawn with vertex shader `vs` and fragment shader `fs` on
/// the byte model: each vertex run, each fragment input iterated from the
/// vertex output dwords its record names (the mean of the three vertices),
/// as the back end's coefficient program does (tests/es3_pvr_vout64.rs).
fn centre_pixel(vs: &ShcShader, fs: &ShcShader, pos: &[f32; 12], col: &[f32; 12]) -> u32 {
    let outs: Vec<_> = (0..3)
        .map(|k| {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            for a in &vs.attribs[..vs.num_attribs as usize] {
                let name: String = a.name.iter().take_while(|&&c| c != 0).map(|&c| c as u8 as char).collect();
                let src = if name == "a_pos" { pos } else { col };
                for c in 0..4 {
                    inp.vtxin[a.vi_reg as usize + c] = src[4 * k + c].to_bits();
                }
            }
            usc_exec::run_binary(&image(vs), &inp, true).expect("the vertex program on the model")
        })
        .collect();
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    let z = if fs.uses_z != 0 { 4 } else { 0 };
    let mut at = z;
    if fs.uses_w != 0 {
        inp.coeff[z] = 1.0f32.to_bits();
        at += 4;
    }
    at += if fs.uses_pntc != 0 { 8 } else { 0 };
    for v in &fs.varyings[..fs.num_varyings as usize] {
        for c in 0..v.components as usize {
            let d = u32::from(v.vtxout_off) + c as u32;
            let mean = outs.iter().map(|o| f32::from_bits(o[&d])).sum::<f32>() / 3.0;
            inp.coeff[at + 4 * c] = mean.to_bits();
            inp.coeff[at + 4 * c + 2] = mean.to_bits();
        }
        at += 4 * v.components as usize;
    }
    let px = usc_exec::run_binary(&image(fs), &inp, true).expect("the fragment program on the model");
    px[&0]
}

/// The picture does not change: a program whose vertex shader writes an
/// unread varying first (so the varyings after it move down by its two
/// dwords) and a constant, drawn on the byte model with the shader's own
/// vertex record (the fragment shader linked to it, as before #29942) and
/// with the program's records: the same pixel.
#[test]
fn the_pixel_is_the_same_before_and_after_the_link_on_the_byte_model() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let vs = "attribute vec4 a_pos;\nattribute vec4 a_col;\n\
varying vec2 v_unread;\nvarying vec4 v_a;\nvarying float v_k;\nvarying vec3 v_d;\n\
void main() {\n\
v_unread = a_col.xy;\n\
v_a = a_col * 0.5;\n\
v_k = 0.25;\n\
v_d = a_col.zyx + a_pos.xyz;\n\
gl_Position = a_pos;\n\
}\n";
    let fs =
        "precision highp float;\nvarying vec2 v_unread;\nvarying vec4 v_a;\nvarying float v_k;\nvarying vec3 v_d;\n\
void main() { gl_FragColor = vec4(v_a.xyz * v_k + v_d * 0.5, v_a.w); }\n";
    let pos = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let col = [0.2, 0.4, 0.6, 1.0, 0.8, 0.1, 0.3, 0.5, 0.0, 0.9, 0.7, 0.25];

    /* before: the shader's own vertex record, the fragment shader linked to it */
    let own = compile(SHC_STAGE_VERTEX, vs);
    let mut before = compile(SHC_STAGE_FRAGMENT, fs);
    let mut log = [0 as c_char; 1024];
    let l = SHC_ONLINE.link.expect("registered");
    // SAFETY: two valid shaders and a log of the size announced.
    let rc = unsafe { l(&own, &mut before, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "links: {}", log_text(&log));
    assert_eq!(own.vs_output_size, 4 + 2 + 4 + 1 + 3);
    let want = centre_pixel(&own, &before, &pos, &col);
    /* the shader's value at the centre: (0.308, 0.125, 0.233, 0.292) */
    let rgba: [u8; 4] = want.to_le_bytes();
    assert!(rgba.iter().zip([79u8, 32, 60, 74]).all(|(g, w)| g.abs_diff(w) <= 1), "the pixel: {rgba:?}");
    release_shader(&before);
    release_shader(&own);

    /* after: the program's records */
    let p = link(vs, fs);
    assert_eq!(p.vs.vs_output_size, 4 + 4 + 3, "v_unread dropped, v_k moved");
    assert_eq!(
        fs_varyings(&p.fs),
        [("v_a".to_string(), 4, 4), ("v_d".to_string(), 8, 3)],
        "v_a and v_d moved down by v_unread's two dwords"
    );
    assert_eq!(centre_pixel(&p.vs, &p.fs, &pos, &col), want, "the same pixel");
}

/// A program that captures varyings by transform feedback keeps every
/// vertex output (`shaderc::set_link_captures`, set by the GL core around
/// the link): the capture runs on the CPU and reads the program's vertex
/// record for the samplers and uniforms of the captured values.
#[test]
fn a_program_that_captures_varyings_keeps_the_shaders_own_record() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let old = yakogl::shaderc::set_link_captures(true);
    let p = link(VS, FS_AC);
    yakogl::shaderc::set_link_captures(old);
    assert_eq!(p.relinked, 1, "the shader's own record");
    assert_eq!(p.vs.vs_output_size, 13, "every varying");
    assert_wired(&p);
}

/// gl_test 263 `voutedge` (driver/tools/pvrlab/gl_test_voutedge.inc): a C
/// string literal of that file, its pieces joined and `\n` unescaped.
fn voutedge_source(name: &str) -> String {
    let inc = include_str!("../driver/tools/pvrlab/gl_test_voutedge.inc");
    let decl = format!("static const char {name}[] =");
    let start = inc.find(&decl).unwrap_or_else(|| panic!("{name} in gl_test_voutedge.inc")) + decl.len();
    let body = &inc[start..start + inc[start..].find("\";").expect("the declaration ends") + 1];
    body.split('"').skip(1).step_by(2).collect::<String>().replace("\\n", "\n")
}

/// The board case of the band edge draws the same mesh with two programs
/// whose program vertex shaders must be 22 and 23 output dwords (Mesa's
/// table: 12 and 8 instances per vertex task): every varying read, none a
/// constant, so the link keeps them all.
#[test]
fn voutedge_programs_are_22_and_23_dwords() {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let mut seen = Vec::new();
    for (vs, fs) in [("voutedge_vs22", "voutedge_fs22"), ("voutedge_vs23", "voutedge_fs23")] {
        let p = link(&voutedge_source(vs), &voutedge_source(fs));
        assert_wired(&p);
        seen.push((p.own_vs.vs_output_size, p.vs.vs_output_size, instances_per_task(p.vs.vs_output_size)));
    }
    assert_eq!(seen, [(22, 22, 12), (23, 23, 8)]);
}
