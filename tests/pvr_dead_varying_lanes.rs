// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A varying component the fragment shader can never use is neither written
//! by the program's vertex shader nor iterated by its fragment shader on the
//! PowerVR (issue #1199, src/shaderc/online/powervr/dead_lanes.rs).
//!
//! Each program goes through the entry points in the GL core's order, as in
//! tests/pvr_link_varyings.rs: the two stages' compiles, `compile_vs_linked`
//! with the fragment shader, `link`. Checked on the records and words -- the
//! vertex shader writes exactly the dwords the fragment shader reads, each
//! varying at one offset and width in both stages -- and on the host USC
//! byte model (tests/usc_exec): the pixel is the same bits as with the
//! shaders' own records, which pass every component.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_dead_varying_lanes
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr"))]
use core::ffi::c_char;
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{attrib_name, release_shader, varying_name, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    let g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    g
}

fn log_text(log: &[c_char]) -> String {
    let bytes: Vec<u8> = log.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A record this test holds, given back when it goes.
struct Held(ShcShader);

impl Drop for Held {
    fn drop(&mut self) {
        release_shader(&self.0);
    }
}

impl core::ops::Deref for Held {
    type Target = ShcShader;
    fn deref(&self) -> &ShcShader {
        &self.0
    }
}

fn compile(stage: u32, src: &str) -> Held {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "compiles: {}\n{src}", log_text(&log));
    Held(out)
}

/// The link of `vs` and `fs`: its return code and log.
fn link_pair(vs: &ShcShader, fs: &mut Held) -> (i32, String) {
    let mut log = [0 as c_char; 1024];
    let l = SHC_ONLINE.link.expect("registered");
    // SAFETY: two valid shaders and a log of the size announced.
    let rc = unsafe { l(vs, &mut fs.0, log.as_mut_ptr(), log.len()) };
    (rc, log_text(&log))
}

/// The vertex shader `vs_src` built for a program with `fs`, at `map`'s
/// attribute locations; `None` when the shader's own record is the program's.
fn relink(vs_src: &str, map: Option<&yakogl::shaderc::ShcAttribMap>, fs: &ShcShader) -> Option<Held> {
    let text = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile_vs_linked.expect("registered");
    let map = map.map_or(core::ptr::null(), |m| m as *const _);
    // SAFETY: a NUL-terminated source, a null or valid map, the program's
    // fragment shader, an output and a log of the size announced.
    let rc = unsafe { f(text.as_ptr() as *const c_char, map, fs, &mut vs, log.as_mut_ptr(), log.len()) };
    assert!(rc == 0 || rc == 1, "the program's vertex shader: {}", log_text(&log));
    (rc == 0).then_some(Held(vs))
}

/// A program as the GL core links it, and the same two shaders linked with
/// the vertex shader's own record, which stores every component.
struct Program {
    own_vs: Held,
    vs: Option<Held>,
    fs: Held,
    plain_fs: Held,
}

impl Program {
    fn vs(&self) -> &ShcShader {
        self.vs.as_ref().unwrap_or(&self.own_vs)
    }
}

fn link(vs_src: &str, fs_src: &str) -> Program {
    let own_vs = compile(SHC_STAGE_VERTEX, vs_src);
    let mut plain_fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    let (rc, log) = link_pair(&own_vs, &mut plain_fs);
    assert_eq!(rc, 0, "links: {log}");
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    let vs = relink(vs_src, None, &fs);
    let (rc, log) = link_pair(vs.as_ref().unwrap_or(&own_vs), &mut fs);
    assert_eq!(rc, 0, "links: {log}");
    let p = Program { own_vs, vs, fs, plain_fs };
    assert_wired(p.vs(), &p.fs);
    p
}

fn image(sh: &ShcShader) -> Vec<u8> {
    // SAFETY: the record's code is `usc_dw` dwords.
    let code = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    code.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The vertex output dwords the program's `uvsw.write`s fill.
fn written_dwords(vs: &ShcShader) -> BTreeSet<u32> {
    let image = image(vs);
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

/// A record's varyings: name, vertex output offset, components.
fn varyings(sh: &ShcShader) -> Vec<(String, u8, u8)> {
    (0..sh.num_varyings as usize)
        .map(|i| {
            let v = &sh.varyings[i];
            (String::from_utf8_lossy(varying_name(sh, i)).into_owned(), v.vtxout_off, v.components)
        })
        .collect()
}

fn v(name: &str, off: u8, comps: u8) -> (String, u8, u8) {
    (name.to_string(), off, comps)
}

/// Both stages agree on every varying, and the vertex shader writes its
/// whole output: no dword of it is a gap.
fn assert_wired(vs: &ShcShader, fs: &ShcShader) {
    let outs = varyings(vs);
    for f in varyings(fs) {
        assert!(outs.contains(&f), "{f:?} is not in the vertex record: {outs:?}");
    }
    let all: BTreeSet<u32> = (0..u32::from(vs.vs_output_size)).collect();
    assert_eq!(written_dwords(vs), all, "every output dword is written, none past the size");
}

/// Mesa's table (driver/src/pvr_vdm_ppp_gen.c, the BXS-4-64): the
/// instances per vertex task for a vertex output of `n` dwords.
fn instances_per_task(n: u8) -> u32 {
    match (u32::from(n) + 5) * 4 {
        v if v < 20 * 4 => 16,
        v if v < 28 * 4 => 12,
        v if v < 44 * 4 => 8,
        _ => 4,
    }
}

/// The pixel at the centre of a triangle whose attributes are made from
/// `seed`, on the byte model: each vertex run, each fragment input iterated
/// from the vertex output dwords its record names (the mean of the three).
fn centre_pixel(vs: &ShcShader, fs: &ShcShader, seed: u32) -> u32 {
    let small = |k: u32| {
        let h = (k * 64 + seed + 1).wrapping_mul(0x9e37_79b9);
        0.125 + ((h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b) >> 20) as f32 / 8192.0
    };
    /* the image descriptors (20 dwords each) come first, then the block */
    let shared = |sh: &ShcShader, inp: &mut usc_exec::Inputs| {
        if sh.num_uniforms == 0 {
            return;
        }
        // SAFETY: the record's rows are `num_uniforms` long.
        let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, usize::from(sh.num_uniforms)) };
        let sampler = |t: u16| matches!(t, 0x8B5E | 0x8B60);
        let n = rows.iter().filter(|r| sampler(r.gl_type)).count();
        for i in 0..n {
            inp.shared[20 * i..20 * i + 4].copy_from_slice(&usc_exec::tex_state(0x51 + 2 * i as u32));
        }
        for r in rows.iter().filter(|r| !sampler(r.gl_type)) {
            for k in 0..u32::from(r.dwords) {
                let int = r.gl_type == 0x1404;
                inp.shared[20 * n + usize::from(r.dword_off) + k as usize] =
                    if int { seed % 2 } else { small(u32::from(r.dword_off) + k + 400).to_bits() };
            }
        }
    };
    let outs: Vec<_> = (0..3u32)
        .map(|k| {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            shared(vs, &mut inp);
            for a in &vs.attribs[..vs.num_attribs as usize] {
                for c in 0..u32::from(a.components) {
                    inp.vtxin[a.vi_reg as usize + c as usize] = small(16 * k + 4 * u32::from(a.location) + c).to_bits();
                }
            }
            usc_exec::run_binary(&image(vs), &inp, true).expect("the vertex program on the model")
        })
        .collect();
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    shared(fs, &mut inp);
    let mut at = if fs.uses_z != 0 { 4 } else { 0 };
    if fs.uses_w != 0 {
        inp.coeff[at] = 1.0f32.to_bits();
        at += 4;
    }
    for v in &fs.varyings[..fs.num_varyings as usize] {
        for c in 0..v.components as usize {
            let d = u32::from(v.vtxout_off) + c as u32;
            let mean = outs.iter().map(|o| f32::from_bits(o[&d])).sum::<f32>() / 3.0;
            inp.coeff[at + 4 * c] = mean.to_bits();
            inp.coeff[at + 4 * c + 2] = mean.to_bits();
        }
        at += 4 * v.components as usize;
    }
    usc_exec::run_binary(&image(fs), &inp, true).expect("the fragment program on the model")[&0]
}

/// The narrowed program draws what the shaders' own records draw, and not
/// one flat colour (which a wrong component could hide in).
fn assert_same_pixels(p: &Program) {
    let mut seen = BTreeSet::new();
    for seed in 0..16 {
        let want = centre_pixel(&p.own_vs, &p.plain_fs, seed);
        assert_eq!(centre_pixel(p.vs(), &p.fs, seed), want, "seed {seed}");
        seen.insert(want);
    }
    assert!(seen.len() > 2, "the inputs reach the pixel: {seen:x?}");
}

/// The interface and the data flow of glmark2's refract (its shaders are
/// GPL and not copied here): a normal, a position and a projected map
/// coordinate, 4 + 3 + 4 + 4 dwords.
const REFRACT_VS: &str = "attribute vec3 a_pos;\nattribute vec3 a_normal;\n\
uniform mat4 u_mvp;\nuniform mat4 u_light;\n\
varying vec3 v_normal;\nvarying vec4 v_pos;\nvarying vec4 v_map;\n\
void main() {\n\
  vec4 p = vec4(a_pos, 1.0);\n\
  v_normal = normalize(a_normal);\n\
  v_pos = u_light * p;\n\
  v_map = u_mvp * p;\n\
  gl_Position = u_mvp * p;\n\
}\n";

/// Each `vec3` of the map's quotient is used by its x and y alone.
const REFRACT_FS: &str = "precision highp float;\n\
uniform sampler2D u_depth;\nuniform sampler2D u_image;\n\
varying vec3 v_normal;\nvarying vec4 v_pos;\nvarying vec4 v_map;\n\
void main() {\n\
  vec3 eye = normalize(-v_pos.xyz);\n\
  vec3 bent = refract(eye, normalize(v_normal), 0.9);\n\
  vec3 m = (v_map.xyz / v_map.w) + bent;\n\
  vec2 uv = m.st * 0.5 + 0.5;\n\
  vec3 back = v_pos.xyz + bent * texture2D(u_depth, uv).x;\n\
  vec4 texel = texture2D(u_image, back.st * 0.5 + 0.5);\n\
  gl_FragColor = texel + vec4(0.1 * max(0.0, dot(eye, v_pos.xyz / v_pos.w)));\n\
}\n";

/// refract's pair: `v_map.z` goes, `v_map.w` takes its place, and the
/// vertex output is 14 dwords, 16 instances a vertex task instead of 12.
#[test]
fn refracts_pair_has_14_output_dwords() {
    let _g = alone();
    let p = link(REFRACT_VS, REFRACT_FS);
    assert_eq!(p.own_vs.vs_output_size, 15, "every component");
    assert_eq!(p.vs().vs_output_size, 14, "without v_map.z");
    assert_eq!([instances_per_task(15), instances_per_task(14)], [12, 16]);
    let want = [v("v_normal", 4, 3), v("v_pos", 7, 4), v("v_map", 11, 3)];
    assert_eq!(varyings(p.vs()), want);
    assert_eq!(varyings(&p.fs), want);
    assert_same_pixels(&p);
}

/// The same program reading `v_map.z` keeps it.
#[test]
fn a_program_that_reads_z_keeps_it() {
    let _g = alone();
    let p = link(REFRACT_VS, &REFRACT_FS.replace("vec4(0.1 *", "vec4(m.z * 0.01) + vec4(0.1 *"));
    assert!(p.vs.is_none(), "the shader's own record is the program's");
    assert_eq!(p.vs().vs_output_size, 15);
    assert_eq!(varyings(&p.fs)[2], v("v_map", 11, 4));
    assert_same_pixels(&p);
}

/// A vertex shader of four varyings, each component its own value.
const WIDE_VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_b;\n\
varying vec4 v_a;\nvarying vec3 v_b;\nvarying vec4 v_c;\n\
void main() {\n\
  v_a = a_pos * 0.5;\n  v_b = a_b.wzy;\n  v_c = a_pos.wzyx * a_b;\n  gl_Position = a_pos;\n\
}\n";

fn wide(body: &str) -> Program {
    let p = link(
        WIDE_VS,
        &format!(
            "precision highp float;\nuniform float u_k;\nuniform int u_i;\n\
varying vec4 v_a;\nvarying vec3 v_b;\nvarying vec4 v_c;\nvoid main() {{ {body} }}\n"
        ),
    );
    assert_same_pixels(&p);
    p
}

/// The components left are packed without a gap, whichever go: the first,
/// one in the middle, several; and a varying used whole stays.
#[test]
fn the_components_left_are_packed_in_order() {
    let _g = alone();
    let p = wide("gl_FragColor = vec4(v_a.yw, v_b.x, 1.0) * v_c;");
    assert_eq!(varyings(&p.fs), [v("v_a", 4, 2), v("v_b", 6, 1), v("v_c", 7, 4)]);
    assert_eq!(p.vs().vs_output_size, 11);
    /* through a swizzle that repeats and reorders, and through locals */
    let p = wide("vec4 t = v_a.wzyx; vec3 q = v_c.wwy; gl_FragColor = vec4(t.z, v_b.z, q.yz);");
    assert_eq!(varyings(&p.fs), [v("v_a", 4, 1), v("v_b", 5, 1), v("v_c", 6, 2)]);
    assert_eq!(p.vs().vs_output_size, 8);
}

/// A use that is no colour: a condition, a discard, an arm not always run,
/// a loop's carried value, a dot product, a derivative.
#[test]
fn a_component_any_path_can_use_is_kept() {
    let _g = alone();
    for (body, want) in [
        ("gl_FragColor = vec4(v_a.x); if (v_b.y > 9.0) gl_FragColor = vec4(0.5);", vec![(4, 1), (5, 1)]),
        ("if (v_b.z > 9.0) discard; gl_FragColor = v_a.xxxy;", vec![(4, 2), (6, 1)]),
        ("float s = v_a.x; if (u_k > 0.2) s = v_c.z; gl_FragColor = vec4(s, v_a.x, 0.0, 1.0);", vec![(4, 1), (5, 1)]),
        (
            "vec2 s = vec2(v_a.x, v_b.y); for (int i = 0; i < 3; i++) { s = vec2(s.y * 0.5, s.x); } \
gl_FragColor = vec4(s.x);",
            vec![(4, 1), (5, 1)],
        ),
        ("gl_FragColor = vec4(dot(v_a.xyz, v_b) * 0.2);", vec![(4, 3), (7, 3)]),
        ("gl_FragColor = all(lessThan(v_a, v_c)) ? vec4(v_b.x) : vec4(v_b.x * 0.5);", vec![(4, 4), (8, 1), (9, 4)]),
    ] {
        let p = wide(body);
        let got: Vec<(u8, u8)> = varyings(&p.fs).iter().map(|v| (v.1, v.2)).collect();
        assert_eq!(got, want, "{body}");
    }
}

/// A component of a vector read at a run-time index can be any of them.
#[test]
fn a_vector_read_at_a_dynamic_index_is_whole() {
    let _g = alone();
    let p = wide("gl_FragColor = vec4(v_a[u_i], v_b.x, 0.0, 1.0);");
    assert_eq!(varyings(&p.fs), [v("v_a", 4, 4), v("v_b", 8, 1)]);
}

/// A varying array read at a run-time index can be read at any element:
/// every element keeps each component the read takes, all four when it takes
/// the vector. At constant indices each element keeps its own.
#[test]
fn every_element_of_an_array_read_at_a_dynamic_index_is_kept() {
    let _g = alone();
    let vs = "attribute vec4 a_pos;\nattribute vec4 a_b;\nvarying vec4 v_r[2];\n\
void main() { v_r[0] = a_pos; v_r[1] = a_b; gl_Position = a_pos; }\n";
    for (read, want) in [
        ("v_r[u_i]", [(4, 4), (8, 4)]),
        ("vec4(v_r[u_i].xz, 0.0, 1.0)", [(4, 2), (6, 2)]),
        ("vec4(v_r[0].xy, v_r[1].z, 1.0)", [(4, 2), (6, 1)]),
    ] {
        let fs = format!(
            "precision highp float;\nuniform int u_i;\nvarying vec4 v_r[2];\nvoid main() {{ gl_FragColor = {read}; }}\n"
        );
        let p = link(vs, &fs);
        assert_eq!(varyings(&p.fs).iter().map(|v| (v.1, v.2)).collect::<Vec<_>>(), want, "{read}");
        assert_same_pixels(&p);
    }
}

/// A matrix read by a run-time column keeps every column, with each
/// component the read takes.
#[test]
fn every_column_of_a_matrix_read_by_a_dynamic_column_is_kept() {
    let _g = alone();
    let vs = "attribute vec4 a_pos;\nattribute vec4 a_b;\nvarying mat3 v_m;\n\
void main() { v_m = mat3(a_pos.xyz, a_b.xyz, a_b.wxy); gl_Position = a_pos; }\n";
    for (read, want) in [
        ("vec4(v_m[u_i], 1.0)", [(4, 3), (7, 3), (10, 3)]),
        ("vec4(v_m[u_i].x, 0.25, 0.5, 1.0)", [(4, 1), (5, 1), (6, 1)]),
        ("vec4(v_m * vec3(0.5, 0.25, 0.125), 1.0)", [(4, 3), (7, 3), (10, 3)]),
    ] {
        let fs = format!(
            "precision highp float;\nuniform int u_i;\nvarying mat3 v_m;\nvoid main() {{ gl_FragColor = {read}; }}\n"
        );
        let p = link(vs, &fs);
        assert_eq!(varyings(&p.fs).iter().map(|v| (v.1, v.2)).collect::<Vec<_>>(), want, "{read}");
        assert_same_pixels(&p);
    }
}

/// The built-ins are no varyings: gl_Position keeps its four dwords and
/// gl_PointSize its one (`assert_wired`), and gl_FragCoord and
/// gl_PointCoord the iterators they had, beside a varying that shrinks.
#[test]
fn the_builtins_stay_whole() {
    let _g = alone();
    let vs = "attribute vec4 a_pos;\nvarying vec4 v_a;\n\
void main() { v_a = a_pos * 0.5; gl_PointSize = a_pos.x; gl_Position = a_pos; }\n";
    for (read, z, pntc) in [("gl_FragCoord.z", 1, 0), ("gl_FragCoord.w", 0, 0), ("gl_PointCoord.y", 0, 1)] {
        let fs = format!(
            "precision highp float;\nvarying vec4 v_a;\nvoid main() {{ gl_FragColor = vec4(v_a.z, {read}, 0.0, 1.0); }}\n"
        );
        let p = link(vs, &fs);
        assert_eq!(varyings(&p.fs), [v("v_a", 4, 1)], "{read}");
        assert_eq!((p.vs().vs_psize_off, p.vs().vs_output_size), (5, 6), "{read}");
        for f in [&p.fs, &p.plain_fs] {
            assert_eq!((f.uses_z, f.uses_w, f.uses_pntc), (z, 1, pntc), "{read}");
        }
    }
}

/// ES 3.00: a flat integer varying and a centroid one shrink as a smooth
/// one does, each in its own group of the vertex output. A build that
/// reports ES 2.0 refuses GLSL ES 3.00.
#[cfg(not(feature = "report-es2"))]
#[test]
fn flat_and_centroid_varyings_shrink_too() {
    let _g = alone();
    let vs = "#version 300 es\nin vec4 a_pos;\nflat out ivec3 v_i;\ncentroid out vec4 v_c;\nout vec2 v_s;\n\
void main() { v_i = ivec3(a_pos.xyz * 9.0); v_c = a_pos; v_s = a_pos.zw; gl_Position = a_pos; }\n";
    let fs = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
flat in ivec3 v_i;\ncentroid in vec4 v_c;\nin vec2 v_s;\nout vec4 o;\n\
void main() { o = vec4(float(v_i.z), v_c.yw, v_s.y); }\n";
    let p = link(vs, fs);
    let mut got = varyings(&p.fs);
    got.sort();
    assert_eq!(got, [v("v_c", 4, 2), v("v_i", 7, 1), v("v_s", 6, 1)]);
}

/// A look-up reads the coordinate lanes its kind has, and its level.
#[test]
fn a_look_up_keeps_its_coordinate() {
    let _g = alone();
    for (body, want) in [
        ("texture2D(u_s, v_a.xy)", vec![(4, 2)]),
        ("texture2DProj(u_s, v_a)", vec![(4, 3)]),
        ("textureCube(u_c, v_a.xyz)", vec![(4, 3)]),
        ("texture2D(u_s, v_a.xy, v_b.z)", vec![(4, 2), (6, 1)]),
    ] {
        let p = link(
            WIDE_VS,
            &format!(
                "precision highp float;\nuniform sampler2D u_s;\nuniform samplerCube u_c;\n\
varying vec4 v_a;\nvarying vec3 v_b;\nvoid main() {{ gl_FragColor = {body}; }}\n"
            ),
        );
        let got: Vec<(u8, u8)> = varyings(&p.fs).iter().map(|v| (v.1, v.2)).collect();
        assert_eq!(got, want, "{body}");
    }
}

/// A program that captures varyings keeps every component.
#[test]
fn a_program_that_captures_varyings_keeps_every_component() {
    let _g = alone();
    let old = yakogl::shaderc::set_link_captures(true);
    let p = link(REFRACT_VS, REFRACT_FS);
    yakogl::shaderc::set_link_captures(old);
    assert!(p.vs.is_none());
    assert_eq!(varyings(&p.fs)[2], v("v_map", 11, 4));
}

/// What the API reports stays: an attribute and a uniform that feed only a
/// component left out are still the program's, and two stages that declare
/// a varying with two types still fail to link.
#[test]
fn attributes_uniforms_and_link_errors_stay() {
    let _g = alone();
    let vs = "attribute vec4 a_pos;\nattribute float a_only_z;\nuniform float u_only_z;\nvarying vec3 v_a;\n\
void main() { v_a = vec3(a_pos.xy, a_only_z * u_only_z); gl_Position = a_pos; }\n";
    let p = link(vs, "precision highp float;\nvarying vec3 v_a;\nvoid main() { gl_FragColor = v_a.xyxy; }\n");
    assert_eq!(p.vs().vs_output_size, 6);
    let names = |sh: &ShcShader| -> Vec<Vec<u8>> {
        (0..sh.num_attribs as usize).map(|i| attrib_name(sh, i).to_vec()).collect()
    };
    assert_eq!(names(p.vs()), names(&p.own_vs));
    assert_eq!(names(p.vs()), [b"a_pos".to_vec(), b"a_only_z".to_vec()]);
    assert_eq!((p.vs().num_uniforms, p.vs().uniform_dwords), (p.own_vs.num_uniforms, p.own_vs.uniform_dwords));

    let fs = "precision highp float;\nvarying vec4 v_a;\nvoid main() { gl_FragColor = v_a.xyxy; }\n";
    let own = compile(SHC_STAGE_VERTEX, vs);
    let mut plain = compile(SHC_STAGE_FRAGMENT, fs);
    let want = link_pair(&own, &mut plain);
    assert!(want.0 != 0 && want.1.contains("with another type"), "{want:?}");
    let mut f = compile(SHC_STAGE_FRAGMENT, fs);
    let linked = relink(vs, None, &f);
    assert_eq!(link_pair(linked.as_ref().unwrap_or(&own), &mut f), want, "the same link error");
}

/// Every draw-time variant of a narrowed program has its layout: the
/// fragment shader for a blend and for a sampler state, the vertex shader
/// for a vertex format, and the one at the link's attribute locations.
#[test]
fn the_variants_have_the_programs_layout() {
    use yakogl::shaderc::{ShcAttribBinding, ShcAttribMap, VtxFormat, VtxKey, SHC_BF_ONE, SHC_BLEND_ADD, VTX_SHORT};
    let _g = alone();
    let p = link(REFRACT_VS, REFRACT_FS);
    let want = [v("v_normal", 4, 3), v("v_pos", 7, 4), v("v_map", 11, 3)];
    let mut log = [0 as c_char; 1024];

    let key =
        yakogl::shaderc::shc_blend_key(SHC_BF_ONE, SHC_BF_ONE, SHC_BF_ONE, SHC_BF_ONE, SHC_BLEND_ADD, SHC_BLEND_ADD);
    let mut b = ShcShader::ZERO;
    // SAFETY: the linked fragment shader, an output and a log of the size announced.
    let rc = unsafe { SHC_ONLINE.blend_variant.unwrap()(&*p.fs, key, &mut b, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", log_text(&log));
    let b = Held(b);
    assert!(!core::ptr::eq(b.priv_, p.fs.priv_));
    assert_eq!(varyings(&b), want, "blend");

    for lod in [yakogl::shaderc::LOD_KEY_SAMPLE_KILL, 0b11] {
        let mut s = ShcShader::ZERO;
        // SAFETY: as above.
        let rc = unsafe { SHC_ONLINE.sampler_variant.unwrap()(&*p.fs, lod, 0, &mut s, log.as_mut_ptr(), log.len()) };
        assert_eq!(rc, 0, "{}", log_text(&log));
        assert_eq!(varyings(&Held(s)), want, "sampler state {lod:#x}");
    }

    let mut key = VtxKey::NONE;
    key.set(0, VtxFormat::new(VTX_SHORT, 3, true, false));
    let [lo, hi] = key.words();
    let mut s = ShcShader::ZERO;
    // SAFETY: the program's vertex shader, an output and a log of the size announced.
    let rc = unsafe { SHC_ONLINE.vertex_variant.unwrap()(p.vs(), 0, 0, lo, hi, &mut s, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", log_text(&log));
    let s = Held(s);
    assert!(!core::ptr::eq(s.priv_, p.vs().priv_));
    assert_eq!((varyings(&s), s.vs_output_size), (want.to_vec(), 14), "vertex format");

    let bind = |text: &str, location: u8, decl: u8| {
        let mut name = [0 as c_char; 32];
        name.iter_mut().zip(text.bytes()).for_each(|(d, c)| *d = c as c_char);
        ShcAttribBinding { name, location, columns: 1, gl_type: 0x8B51, active: 1, decl }
    };
    let mut map = ShcAttribMap::ZERO;
    map.count = 2;
    map.b[0] = bind("a_pos", 5, 0);
    map.b[1] = bind("a_normal", 2, 1);
    let mut fs = compile(SHC_STAGE_FRAGMENT, REFRACT_FS);
    let vs = relink(REFRACT_VS, Some(&map), &fs).expect("a vertex shader of its own");
    let (rc, text) = link_pair(&vs, &mut fs);
    assert_eq!(rc, 0, "{text}");
    assert_wired(&vs, &fs);
    assert_eq!((varyings(&fs), vs.vs_output_size), (want.to_vec(), 14), "at the link's locations");
}

/// A fragment shader linked to a vertex shader built for another one, which
/// leaves out a component this one uses, is refused, never drawn wrong.
#[test]
fn a_vertex_shader_built_for_another_fragment_shader_is_refused() {
    let _g = alone();
    let p = link(REFRACT_VS, REFRACT_FS);
    let mut other = compile(SHC_STAGE_FRAGMENT, &REFRACT_FS.replace("vec4(0.1 *", "vec4(m.z * 0.01) + vec4(0.1 *"));
    let (rc, log) = link_pair(p.vs(), &mut other);
    assert_ne!(rc, 0);
    assert!(log.contains("DeadLaneRead"), "{log}");
}
