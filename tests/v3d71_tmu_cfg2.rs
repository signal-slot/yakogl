// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! TMU Config Parameter 2 of a textured draw through the GL core and the
//! V3D 7.1 table (P10 of docs/notes/pre-study-rpi5.md section 8).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_tmu_cfg2
//! ```
//!
//! A draw's fragment uniform stream is, per look-up, the TMU config P0
//! (texture record), P1 (sampler record) and, only when it differs from a
//! regular look-up's, P2 (Mesa v3d_tex.c, the compiler's `select.rs` `tmu_p2`).
//! Mesa's 7.1 references for the plain shapes (tools/v3d/pi5/gl_tex2d.clif,
//! gl_cube.clif) hold P0 and P1 and no P2: those streams are read here from
//! the dumps with a small local reader (the first test), and every draw below
//! shows the same two-word stream when Mesa would write none. For the shapes
//! Mesa writes a P2 for (a cube at an explicit level: Disable AutoLOD; a
//! constant texel offset: Offset S / T), the expected word is *built* from
//! the 7.1 `TMU Config Parameter 2` field list of the vendored
//! v3d_packet.xml (read, not modified) and the field values Mesa sets, and
//! the emitted word is decoded with the same list, every field compared:
//! Pad, Write conversion, DIM query, LOD Query, Op, Offset R/T/S, Gather
//! Mode/Component, Coefficient Mode, Sample Number, Disable AutoLOD, Offset
//! Format 8. The 7.1 list adds Write conversion and DIM query to 4.2's;
//! the table must leave them zero (the decode compares the whole word).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::collections::HashMap;
use std::ffi::c_void;

use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, Kick, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const W: GLsizei = 64;
/// `V3D_TMU_OP_Regular` of the vendored xml's `TMU Op` enum.
const OP_REGULAR: u32 = 15;

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

// ---- the 7.1 TMU Config Parameter 2 layout, from v3d_packet.xml -----------

/// (name, start, size) of every field of the 7.1 `TMU Config Parameter 2`.
fn p2_fields() -> Vec<(String, u32, u32)> {
    let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
    let open = "<struct name=\"TMU Config Parameter 2\" min_ver=\"71\">";
    let s = xml.find(open).expect("7.1 TMU Config Parameter 2");
    let block = &xml[s..s + xml[s..].find("</struct>").unwrap()];
    let attr = |tag: &str, a: &str| -> String {
        let k = format!(" {a}=\"");
        let j = tag.find(&k).unwrap_or_else(|| panic!("{a} in {tag}")) + k.len();
        tag[j..j + tag[j..].find('"').unwrap()].to_string()
    };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = block[at..].find("<field ") {
        let t0 = at + i;
        let tag = &block[t0..t0 + block[t0..].find('>').unwrap()];
        out.push((attr(tag, "name"), attr(tag, "start").parse().unwrap(), attr(tag, "size").parse().unwrap()));
        at = t0 + tag.len();
    }
    out
}

/// Every field of `word`, by the xml's names.
#[cfg(not(feature = "report-es2"))]
fn decode(word: u32) -> HashMap<String, u32> {
    p2_fields().into_iter().map(|(n, s, z)| (n, (word >> s) & (u32::MAX >> (32 - z)))).collect()
}

/// The word with the named fields set (a signed field as two's complement).
fn encode(sets: &[(&str, i32)]) -> u32 {
    let f = p2_fields();
    let mut w = 0u32;
    for (n, v) in sets {
        let (_, s, z) = f.iter().find(|(m, ..)| m == n).unwrap_or_else(|| panic!("no field {n}"));
        w |= ((*v as u32) & (u32::MAX >> (32 - z))) << s;
    }
    w
}

#[test]
fn the_p2_field_list_is_the_7_1_one() {
    let f = p2_fields();
    let names: Vec<&str> = f.iter().map(|(n, ..)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "Pad",
            "Write conversion",
            "DIM query",
            "LOD Query",
            "Op",
            "Offset R",
            "Offset T",
            "Offset S",
            "Gather Mode",
            "Gather Component",
            "Coefficient Mode",
            "Sample Number",
            "Disable AutoLOD",
            "Offset Format 8"
        ]
    );
    // the fields tile the 32-bit word exactly
    assert_eq!(f.iter().map(|(.., z)| z).sum::<u32>(), 32);
    // a regular look-up's word: Op 15 and nothing else
    assert_eq!(encode(&[("Op", OP_REGULAR as i32)]), 15 << 20);
}

// ---- Mesa's references: the fragment uniform streams of the dumps ----------

fn hexs(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

/// `name_0xBASE+0xOFF` -> BASE + OFF
fn addr(s: &str) -> u32 {
    let (nb, off) = s.split_once('+').unwrap();
    hexs(nb.rsplit_once("_0x").unwrap().1) + hexs(off)
}

/// The fragment uniform streams of every job of a Mesa clif (as
/// tools/v3d/pi5/src/texstate71.py reads them): the words from the stream's
/// address up to the next uniform stream of the job.
fn clif_streams(rel: &str) -> Vec<Vec<u32>> {
    let clif = read(rel);
    let mut out = Vec::new();
    let mut mem: HashMap<u32, u32> = HashMap::new();
    let (mut frag, mut all): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
    let mut at: Option<u32> = None;
    let mut flush = |mem: &mut HashMap<u32, u32>, frag: &mut Vec<u32>, all: &mut Vec<u32>| {
        for &fs in frag.iter() {
            let end = all.iter().copied().filter(|&a| a > fs).min();
            let mut s = vec![];
            let mut a = fs;
            while let Some(&w) = mem.get(&a) {
                if end.is_some_and(|e| a >= e) {
                    break;
                }
                s.push(w);
                a += 4;
            }
            out.push(s);
        }
        mem.clear();
        frag.clear();
        all.clear();
    };
    for raw in clif.lines() {
        let Some(l) = raw.strip_prefix("MESA: info: ") else { continue };
        if l == "@wait_render_all_cores" {
            flush(&mut mem, &mut frag, &mut all);
        } else if let Some(r) = l.strip_prefix("@format binary /* [") {
            at = Some(addr(r.split(']').next().unwrap()));
        } else if l.starts_with('@') {
            at = None;
        } else {
            let t = l.trim();
            if let Some(a) = at.as_mut() {
                if t.starts_with("0x") && t.split_whitespace().all(|w| w.len() == 10 && w.starts_with("0x")) {
                    for w in t.split_whitespace() {
                        mem.insert(*a, hexs(w));
                        *a += 4;
                    }
                    continue;
                }
            }
            if let Some(p) = t.find("Shader Uniforms Address: */ [") {
                let a = hexs(t.rsplit("/* 0x").next().unwrap().split(' ').next().unwrap());
                all.push(a);
                if t[..p].trim_start_matches("/*").trim().ends_with("Fragment") {
                    frag.push(a);
                }
            }
        }
    }
    out
}

#[test]
fn mesas_plain_2d_and_cube_samples_write_no_p2() {
    for rel in ["tools/v3d/pi5/gl_tex2d.clif", "tools/v3d/pi5/gl_cube.clif"] {
        let streams = clif_streams(rel);
        assert!(!streams.is_empty(), "{rel}: no fragment stream");
        for s in &streams {
            // P0, P1 only: a regular look-up (Op 15, all else 0) has no P2 word
            assert_eq!(s.len(), 2, "{rel}: {s:#x?}");
        }
    }
}

// ---- the GL side ---------------------------------------------------------------------

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
#[cfg(not(feature = "report-es2"))]
const VS3: &str = "#version 300 es\nin vec4 a_pos;\nin vec2 a_uv;\nout vec2 v_uv;\n\
                   void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_2D: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                     void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";
const FS_BIAS: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = texture2D(u_a, v_uv, 1.5); }\n\0";
#[cfg(not(feature = "report-es2"))]
const FS_LOD: &str = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_a;\nin vec2 v_uv;\nout vec4 o;\n\
                      void main() { o = textureLod(u_a, v_uv, 1.0); }\n\0";
#[cfg(not(feature = "report-es2"))]
const FS_OFFSET: &str =
    "#version 300 es\nprecision mediump float;\nuniform sampler2D u_a;\nin vec2 v_uv;\nout vec4 o;\n\
                         void main() { o = textureOffset(u_a, v_uv, ivec2(1, -2)); }\n\0";
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = textureCube(u_a, vec3(v_uv, 1.0)); }\n\0";
#[cfg(not(feature = "report-es2"))]
const FS_CUBE_LOD: &str =
    "#version 300 es\nprecision mediump float;\nuniform samplerCube u_a;\nin vec2 v_uv;\nout vec4 o;\n\
                           void main() { o = textureLod(u_a, vec3(v_uv, 1.0), 1.0); }\n\0";

struct Gl {
    ctx: *mut GlContext,
    /// The texture record arena (the table's fifth allocation at init).
    recs: u32,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        let allocs = live_allocs();
        assert_eq!(allocs.len(), 5, "the job arenas");
        assert_eq!(allocs[4].1, table71::RECS_BYTES);
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        Gl { ctx, recs: allocs[4].0, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn program(vs: &str, fs: &str) -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    glUniform1i(glGetUniformLocation(prog, c"u_a".as_ptr()), 0);
    prog
}

unsafe fn quad() {
    let v: [[f32; 6]; 6] = [
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
    ];
    let mut vbo: GLuint = 0;
    glGenBuffers(1, &mut vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(
        GL_ARRAY_BUFFER,
        core::mem::size_of_val(&v) as GLsizeiptr,
        v.as_ptr() as *const c_void,
        GL_STATIC_DRAW,
    );
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

/// A 4x4 RGBA texture (target `GL_TEXTURE_2D`) with a full mip chain, or a
/// cube map of six such faces; NEAREST filters, CLAMP_TO_EDGE wraps.
unsafe fn texture(cube: bool) {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    let target = if cube { GL_TEXTURE_CUBE_MAP } else { GL_TEXTURE_2D };
    glBindTexture(target, t);
    let px = [0x80u8; 4 * 4 * 4];
    for f in 0..if cube { 6 } else { 1 } {
        let face = if cube { GL_TEXTURE_CUBE_MAP_POSITIVE_X + f } else { GL_TEXTURE_2D };
        glTexImage2D(face, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    }
    glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
}

/// The fragment uniform words of the draw's one look-up: found in the job's
/// memory by the pair P0 (the texture record at `recs`) and P1 (the sampler
/// record 24 bytes after it), then every following word that is a P2 (Op
/// field 15 and nothing above bit 24 but LOD Query, the words after P1 of
/// these one-sample programs are otherwise zero or a float constant). The
/// memory past the job's copy is still zeros: a word there reads as 0.
fn stream(k: &Kick, recs: u32) -> Vec<u32> {
    let mem = k.mem();
    let w = |i: usize| mem.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    let hits: Vec<usize> = (0..mem.len() / 4).filter(|&i| w(i) & !0xf == recs && w(i + 1) & !7 == recs + 24).collect();
    assert_eq!(hits.len(), 1, "one P0/P1 pair in the job, found at {hits:x?}");
    let i = hits[0];
    let mut s = vec![w(i), w(i + 1)];
    while (w(i + s.len()) >> 20) & 0xf == OP_REGULAR && w(i + s.len()) >> 25 == 0 {
        s.push(w(i + s.len()));
    }
    s
}

/// Draw once with `vs`/`fs` over a 2D or cube texture; the P0/P1/P2 words.
unsafe fn draw(g: &Gl, vs: &str, fs: &str, cube: bool) -> Vec<u32> {
    program(vs, fs);
    quad();
    texture(cube);
    let before = kicks().len();
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));
    let ks = kicks();
    assert_eq!(ks.len(), before + 1, "one job per draw");
    stream(&ks[before], g.recs)
}

/// The P2 word of a stream, or None for a regular look-up (P0, P1 only).
fn p2_of(s: &[u32]) -> Option<u32> {
    assert!(s.len() == 2 || s.len() == 3, "{s:#x?}");
    s.get(2).copied()
}

/// Every field of `word` is `want`'s (by the xml's names), the others 0.
#[cfg(not(feature = "report-es2"))]
fn assert_fields(word: u32, want: &[(&str, i32)]) {
    let d = decode(word);
    let w = decode(encode(want));
    for (n, v) in &w {
        assert_eq!(d[n], *v, "{n} of {word:#010x}");
    }
    // nothing outside the named fields: the word is the encoding
    assert_eq!(word, encode(want), "{word:#010x}");
}

#[test]
fn a_plain_2d_sample_has_no_p2() {
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS, FS_2D, false) };
    // as Mesa's gl_tex2d: P0, P1 only
    assert_eq!(p2_of(&s), None, "{s:#x?}");
}

#[test]
fn a_biased_2d_sample_has_no_p2() {
    // Mesa carries a bias on TMUB, not in P2 (v3d_tex.c), and its regular
    // look-up has no P2 word
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS, FS_BIAS, false) };
    assert_eq!(p2_of(&s), None, "{s:#x?}");
}

/// ES 3.0 only: a GLSL ES 3.00 shader (textureLod/textureOffset), which an
/// ES 2.0 build refuses at #version.
#[cfg(not(feature = "report-es2"))]
#[test]
fn an_explicit_lod_2d_sample_has_no_p2() {
    // a 2D look-up at an explicit level writes TMUSLOD, which implies
    // Disable AutoLOD: no P2 (select.rs; Mesa v3d_tex.c:146-149, 303-306)
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS3, FS_LOD, false) };
    assert_eq!(p2_of(&s), None, "{s:#x?}");
}

/// ES 3.0 only: a GLSL ES 3.00 shader (textureLod/textureOffset), which an
/// ES 2.0 build refuses at #version.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_texel_offset_sets_offset_s_and_t() {
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS3, FS_OFFSET, false) };
    let p2 = p2_of(&s).unwrap_or_else(|| panic!("a P2 for the offset: {s:#x?}"));
    assert_fields(p2, &[("Op", OP_REGULAR as i32), ("Offset S", 1), ("Offset T", -2)]);
}

#[test]
fn a_plain_cube_sample_has_no_p2() {
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS, FS_CUBE, true) };
    // as Mesa's gl_cube: P0, P1 only
    assert_eq!(p2_of(&s), None, "{s:#x?}");
}

/// ES 3.0 only: a GLSL ES 3.00 shader (textureLod/textureOffset), which an
/// ES 2.0 build refuses at #version.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_cube_sample_at_an_explicit_lod_sets_disable_autolod() {
    let g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { draw(&g, VS3, FS_CUBE_LOD, true) };
    let p2 = p2_of(&s).unwrap_or_else(|| panic!("a P2 for the cube level: {s:#x?}"));
    assert_fields(p2, &[("Op", OP_REGULAR as i32), ("Disable AutoLOD", 1)]);
}
