// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test's texture cases 2 (`case_texture`), 115 (`case_texcube`) and 118
//! (`case_texmip`) through the GL core and the V3D 7.1 table
//! (src/v3d/table71.rs, table71tex.rs) on the host, the texture and sampler
//! records of every job they make checked.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_texcases
//! ```
//!
//! docs/notes/v3d71-texture-state.md section 9 lists these three cases as
//! having no evidence through the table. Each case's GL calls are
//! driver/tools/pvrlab/gl_test.c's (`case_texture`, `case_texcube`,
//! `case_texmip`), with the ES 1.00 sources the V3D build links
//! (driver/tools/pvrlab/gl_test_shaders_es100.h, read from its string
//! literals). The read-backs are made but not looked at: nothing renders on
//! the host. The texel values of 115 are tools/v3d/tex_cube_case.h's; those
//! of 118's levels are stand-ins (one colour per level, a two-colour checker
//! for texture G), since the records do not depend on them.
//!
//! Checked for every job (one per `glFinish`):
//!
//! * the job's texture and sampler records are what texglue71, texfill71 and
//!   v3d_tex71.c compose and pack for the GL texture and sampler at the
//!   table's copy (the table's own composition, end to end);
//! * where Mesa has a 7.1 reference of the same texture (tools/v3d/pi5/*.clif,
//!   read with tests/v3d71_clif): the texture record equals Mesa's with the
//!   addresses moved to our copy (base pointer, Cb/Cr pointers), and the
//!   sampler record equals Mesa's with the filters and wraps set to the
//!   draw's GL state through v3d_packet.xml's `Sampler State` fields. The
//!   references: 2's 64x64 RGBA8 texture is `gl_tex2d`'s, 115's cube is
//!   `gl_cube`'s (the same 12 draws, compared whole, job by job), 118's two
//!   64x64 seven-level chains are `gl_mipgen`'s, and 118's
//!   `glGenerateMipmap` is `gl_mipgen`'s TFU job register for register.
//!   2's 2x2, 4x4, 8x8, three-level 4x4 and 1x1 textures have no Mesa
//!   reference: their records are checked against the composition and the
//!   GL sizes only.
//!
//! No case is refused: each runs with no GL error, no refusal line and no
//! refused draw. The cases' rig is tests/v3d71_table_cases.rs's, included
//! as the module `cases` as tests/v3d71_gl_5967.rs does, so its own tests
//! run in this binary as well.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// The ES 3.0-only tests are out of an ES 2.0 build, and their helpers with them.
#![cfg_attr(feature = "report-es2", allow(dead_code, unused_imports))]

#[path = "v3d71_table_cases.rs"]
mod cases;
mod v3d71_clif;

use std::ffi::{c_void, CString};

use cases::v3d71_table_rig::{self, kicks, live_allocs, log_lines, logs_with, tfu_jobs, Kick};
use cases::{gl, refusals, Gl};
use v3d71_clif::{bits, jobs, read, tex_field};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71;
use yakogl::v3d::texglue71::{
    self, GlSampler71, GlTexBind71, GLES_TEXFMT_RGBA8, GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_REPEAT,
};
use yakogl::v3d::{texfill71, texture71};

static ES100_HEADER: &str = include_str!("../driver/tools/pvrlab/gl_test_shaders_es100.h");
const XML: &str = "third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml";
/// gl_test's window (TW x TH).
const TW: GLsizei = 64;

/* ---- gl_test's sources ------------------------------------------------------------------ */

/// The text of `static const char <sym>[] = "..." "...";` in the ES 1.00
/// header (C string literals: `\n`, `\t`, `\"`, `\\` only), NUL-terminated.
fn header_source(sym: &str) -> String {
    let start =
        ES100_HEADER.find(&format!("static const char {sym}[] =")).unwrap_or_else(|| panic!("{sym} not in the header"));
    let rest = &ES100_HEADER[start..];
    let rest = &rest[..rest.find(";\n").unwrap()];
    let mut out = String::new();
    for line in rest.lines().skip(1) {
        let lit = line
            .trim()
            .strip_prefix('"')
            .and_then(|l| l.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{sym}: {line:?}"));
        let mut it = lit.chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c @ ('"' | '\\')) => out.push(c),
                c => panic!("{sym}: escape {c:?}"),
            }
        }
    }
    out.push('\0');
    out
}

/// `link_program(vs, fs)` (gl_test.c): no attribute binding, as gl_test's.
unsafe fn link_program(vs: &str, fs: &str) -> GLuint {
    let compile = |ty: GLenum, sym: &str| {
        let src = header_source(sym);
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "{sym} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "{vs} + {fs} did not link: {:?}", log_lines());
    prog
}

unsafe fn loc(prog: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    glGetUniformLocation(prog, n.as_ptr())
}

/// `struct puv_vertex`: pos4, uv2.
type Puv = [f32; 6];

/// `puv_quad`: the full-screen quad, uv 0..1.
fn puv_quad() -> [Puv; 6] {
    let c = [
        [-1.0, -1.0, 0.0, 0.0],
        [1.0, -1.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, 0.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0],
    ];
    c.map(|v| [v[0], v[1], 0.0, 1.0, v[2], v[3]])
}

/// `upload_vbo`.
unsafe fn upload_vbo(q: &[Puv]) {
    let mut vbo: GLuint = 0;
    glGenBuffers(1, &mut vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(GL_ARRAY_BUFFER, core::mem::size_of_val(q) as GLsizeiptr, q.as_ptr() as *const c_void, GL_STATIC_DRAW);
}

/// `glVertexAttribPointer` of attributes 0 (pos) and 1 (uv).
unsafe fn puv_attribs() {
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
}

/// `puv_quad_setup`.
unsafe fn puv_quad_setup() {
    upload_vbo(&puv_quad());
    puv_attribs();
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

unsafe fn tex_image(level: GLint, n: GLsizei, texels: &[u8]) {
    assert_eq!(texels.len(), (n * n * 4) as usize);
    glTexImage2D(
        GL_TEXTURE_2D,
        level,
        GL_RGBA as GLint,
        n,
        n,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        texels.as_ptr() as *const c_void,
    );
}

unsafe fn params(target: GLenum, min: GLenum, mag: GLenum, wrap: Option<GLenum>) {
    glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min as GLint);
    glTexParameteri(target, GL_TEXTURE_MAG_FILTER, mag as GLint);
    if let Some(w) = wrap {
        glTexParameteri(target, GL_TEXTURE_WRAP_S, w as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_T, w as GLint);
    }
}

/// `make_quadrant_texture(size)`: red | green over blue | white, NEAREST,
/// CLAMP_TO_EDGE.
unsafe fn make_quadrant_texture(size: u32) -> GLuint {
    let mut px = Vec::new();
    for y in 0..size {
        for x in 0..size {
            let (right, top) = (x >= size / 2, y >= size / 2);
            let r = (!top && !right) || (top && right);
            let g = (!top && right) || (top && right);
            px.extend([if r { 255 } else { 0 }, if g { 255 } else { 0 }, if top { 255 } else { 0 }, 255]);
        }
    }
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    tex_image(0, size as GLsizei, &px);
    params(GL_TEXTURE_2D, GL_NEAREST, GL_NEAREST, Some(GL_CLAMP_TO_EDGE));
    t
}

/// gl_test's `check_gl_error`, as an assertion.
fn no_gl_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
}

/* ---- what one job must hold ------------------------------------------------------------- */

/// A sampler binding of a draw: the GL texture (address left 0, the copy's
/// is filled in) and sampler.
#[derive(Clone, Copy)]
struct Bind {
    t: GlTexBind71,
    s: GlSampler71,
}

fn tex2d(w: u32, levels: u32) -> GlTexBind71 {
    GlTexBind71::tex2d(GLES_TEXFMT_RGBA8, w, w, levels, 0)
}

/// `mip`: 0 none, 1 nearest, 2 linear (texglue71's codes).
fn smp(mag_linear: bool, min_linear: bool, mip: u8, wrap: u8) -> GlSampler71 {
    GlSampler71 { wrap_s: wrap, wrap_t: wrap, ..GlSampler71::filters(mag_linear, min_linear, mip) }
}

/// GL's min filter as (min_linear, mip code).
fn min_of(min: GLenum) -> (bool, u8) {
    match min {
        GL_NEAREST => (false, 0),
        GL_LINEAR => (true, 0),
        GL_NEAREST_MIPMAP_NEAREST => (false, 1),
        GL_LINEAR_MIPMAP_NEAREST => (true, 1),
        GL_NEAREST_MIPMAP_LINEAR => (false, 2),
        GL_LINEAR_MIPMAP_LINEAR => (true, 2),
        m => panic!("min filter {m:#x}"),
    }
}

/// The texture and sampler records texglue71 / texfill71 compose for `b`
/// at `gpu`, packed by v3d_tex71.c.
fn composed(b: &Bind, gpu: u32) -> ([u8; 24], [u8; 24]) {
    let t = GlTexBind71 { bo_address: gpu, ..b.t };
    let glued = texglue71::glue(&t, &b.s, 71, 10).unwrap_or_else(|e| panic!("glue: {e:?}"));
    let f = texfill71::fill(&glued.tex, &glued.sampler).unwrap_or_else(|e| panic!("fill: {e:?}"));
    let (mut tex, mut smp) = ([0u8; 24], [0u8; 24]);
    // SAFETY: 24-byte outputs, live structs.
    unsafe {
        assert!(v3d71_table_rig::v3d_tex71_pack_state(tex.as_mut_ptr(), &f.state));
        assert!(v3d71_table_rig::v3d_tex71_pack_sampler(smp.as_mut_ptr(), &f.sampler));
    }
    (tex, smp)
}

fn words_of(b: &[u8]) -> [u32; 6] {
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// The texture record arena's address (the table's `RECS_BYTES` block).
fn recs() -> u32 {
    let a: Vec<_> = live_allocs().into_iter().filter(|a| a.1 == table71::RECS_BYTES).collect();
    assert_eq!(a.len(), 1, "one record arena: {:?}", live_allocs());
    a[0].0
}

/// One job's records, as found.
#[derive(Clone, Copy, Debug)]
struct Seen {
    tex: [u32; 6],
    smp: [u32; 6],
    /// the copy the job samples
    copy: u32,
}

/// Draw with `glClear` first (when `clear`), then `glFinish`: one job,
/// whose records are checked against the composition of `binds`. With one
/// binding the records are the arena's first two (texture, then sampler);
/// with more, each binding's pair is looked for at its alignment.
unsafe fn draw_job(what: &str, clear: bool, binds: &[Bind]) -> Vec<Seen> {
    let before = kicks().len();
    if clear {
        glClear(GL_COLOR_BUFFER_BIT);
    }
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    no_gl_error(what);
    gl::read_topdown();
    let ks = kicks();
    assert_eq!(ks.len(), before + 1, "{what}: one job per glFinish: {:?}", log_lines());
    assert!(refusals().is_empty(), "{what}: {:?}", refusals());
    let n = ks.len() as u32;
    let sampled = table71::sampled_by(n).unwrap_or_else(|| panic!("{what}: job {n} samples nothing"));
    assert_eq!(sampled.len(), binds.len(), "{what}: copies {sampled:x?}");
    check_records(what, &ks[ks.len() - 1], binds, &sampled)
}

fn check_records(what: &str, k: &Kick, binds: &[Bind], sampled: &[u32]) -> Vec<Seen> {
    let recs = recs();
    if let [b] = binds {
        let (tex, smp) = composed(b, sampled[0]);
        assert_eq!(k.at(recs, 24), tex, "{what}: the texture record");
        assert_eq!(k.at(recs + 24, 24), smp, "{what}: the sampler record");
        return vec![Seen { tex: words_of(&tex), smp: words_of(&smp), copy: sampled[0] }];
    }
    let arena = k.at(recs, 64 * binds.len());
    let found =
        |rec: &[u8; 24], align: usize| (0..arena.len() - 23).step_by(align).any(|o| arena[o..o + 24] == rec[..]);
    binds
        .iter()
        .map(|b| {
            let hit = sampled
                .iter()
                .map(|&c| (c, composed(b, c)))
                .find(|(_, (t, s))| found(t, 32) && found(s, 8))
                .unwrap_or_else(|| panic!("{what}: no copy of {sampled:x?} has the binding's records"));
            Seen { tex: words_of(&hit.1 .0), smp: words_of(&hit.1 .1), copy: hit.0 }
        })
        .collect()
}

/* ---- Mesa's references ------------------------------------------------------------------ */

/// (texture, sampler) records of every draw of `tools/v3d/pi5/<shape>.clif`.
fn mesa(shape: &str) -> Vec<([u32; 6], [u32; 6])> {
    let mut v = Vec::new();
    for job in jobs(&read(&format!("tools/v3d/pi5/{shape}.clif"))) {
        for s in &job.streams {
            assert_eq!(s.len(), 2, "{shape}: the stream is P0, P1");
            let (ta, sa) = (s[0] & !0xf, s[1] & !7);
            v.push((
                std::array::from_fn(|k| job.mem[&(ta + 4 * k as u32)]),
                std::array::from_fn(|k| job.mem[&(sa + 4 * k as u32)]),
            ));
        }
    }
    v
}

/// (start, size) of a field of v3d_packet.xml's `Sampler State` (one struct
/// for every version).
fn smp_field(xml: &str, name: &str) -> (u32, u32) {
    let s = xml.find("<struct name=\"Sampler State\">").expect("Sampler State");
    let block = &xml[s..s + xml[s..].find("</struct>").unwrap()];
    let i = block.find(&format!("<field name=\"{name}\" ")).unwrap_or_else(|| panic!("no field {name}"));
    let line = &block[i..i + block[i..].find('>').unwrap()];
    let num = |attr: &str| -> u32 {
        let k = format!(" {attr}=\"");
        let j = line.find(&k).unwrap() + k.len();
        line[j..j + line[j..].find('"').unwrap()].parse().unwrap()
    };
    (num("start"), num("size"))
}

fn put(w: &mut [u32; 6], (start, size): (u32, u32), v: u32) {
    assert!(size == 32 || v < 1 << size);
    for b in 0..size {
        let bit = start + b;
        w[(bit / 32) as usize] = w[(bit / 32) as usize] & !(1 << (bit % 32)) | ((v >> b) & 1) << (bit % 32);
    }
}

/// Mesa's texture record with its addresses moved to ours: the base pointer
/// to `base` (the flag bits under it kept), the Cb/Cr pointers at the same
/// distance from `base >> 6` as Mesa's are from its base.
fn mesa_tex_at(xml: &str, m: &[u32; 6], base: u32) -> [u32; 6] {
    let mut w = *m;
    w[0] = (m[0] & 0x3f) | (base & !0x3f);
    for n in ["texture base pointer Cb", "texture_base pointer_Cr"] {
        let f = tex_field(xml, n);
        let d = (m[0] >> 6) - bits(m, f.0, f.1);
        put(&mut w, f, (base >> 6) - d);
    }
    w
}

/// Mesa's sampler record with the filters and wraps of `s` (V3D wrap codes:
/// REPEAT 0, CLAMP 1).
fn mesa_smp_as(xml: &str, m: &[u32; 6], s: &GlSampler71) -> [u32; 6] {
    let wrap = |c: u8| match c {
        GLES_WRAP_REPEAT => 0,
        GLES_WRAP_CLAMP_TO_EDGE => 1,
        c => panic!("wrap {c}"),
    };
    let mut w = *m;
    put(&mut w, smp_field(xml, "Mag filter Nearest"), u32::from(!s.mag_linear));
    put(&mut w, smp_field(xml, "Min filter Nearest"), u32::from(!s.min_linear));
    put(&mut w, smp_field(xml, "Mip filter Nearest"), u32::from(s.mip_filter != 2));
    put(&mut w, smp_field(xml, "Wrap S"), wrap(s.wrap_s));
    put(&mut w, smp_field(xml, "Wrap T"), wrap(s.wrap_t));
    w
}

fn tex_bits(xml: &str, w: &[u32; 6], name: &str) -> u32 {
    let (s, z) = tex_field(xml, name);
    bits(w, s, z)
}

/// The GL sizes in a record: (width, height, depth, max level).
fn sizes(xml: &str, w: &[u32; 6]) -> (u32, u32, u32, u32) {
    (
        tex_bits(xml, w, "Image Width"),
        tex_bits(xml, w, "Image Height"),
        tex_bits(xml, w, "Image Depth"),
        tex_bits(xml, w, "Max Level"),
    )
}

/// The record base of a copy (`texture71::layout`'s level 0 for a chain).
fn level0(copy: u32, w: u32, levels: u32) -> u32 {
    copy + texture71::layout(w, w, levels, 4, 1).unwrap().slices[0].offset
}

/// Nothing refused, no GL error line, nothing left to the CPU but what the
/// caller allows.
fn clean(case: u32) {
    assert!(refusals().is_empty(), "case {case}: {:?}", refusals());
    assert_eq!(table71::refused_draws(), 0, "case {case}: {:?}", log_lines());
    assert!(logs_with("GL error").is_empty(), "case {case}: {:?}", log_lines());
}

/* ---- case 2 ----------------------------------------------------------------------------- */

/// Case 2, `case_texture` (gl_test.c:1857): 12 jobs. Returns the jobs'
/// records in order.
unsafe fn case_texture() -> Vec<Vec<Seen>> {
    let clamp = GLES_WRAP_CLAMP_TO_EDGE;
    let nearest = Bind { t: tex2d(0, 1), s: smp(false, false, 0, clamp) };
    let mut out = Vec::new();
    let prog = link_program("gl_test_uv_vs_src", "gl_test_texture_fs_src");
    glUseProgram(prog);
    puv_quad_setup();
    /* four quadrant textures */
    for size in [2u32, 4, 8, 64] {
        let tex = make_quadrant_texture(size);
        out.push(draw_job(&format!("case 2: {size}x{size}"), true, &[Bind { t: tex2d(size, 1), ..nearest }]));
        glDeleteTextures(1, &tex);
    }
    /* the 8x8 gradient */
    {
        let px: Vec<u8> = (0..64u32).flat_map(|i| [(i % 8 * 36) as u8, (i / 8 * 36) as u8, 128, 255]).collect();
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        tex_image(0, 8, &px);
        params(GL_TEXTURE_2D, GL_NEAREST, GL_NEAREST, Some(GL_CLAMP_TO_EDGE));
        out.push(draw_job("case 2: gradient", true, &[Bind { t: tex2d(8, 1), ..nearest }]));
        glDeleteTextures(1, &tex);
    }
    /* mipmaps: a three-level 4x4, NEAREST_MIPMAP_NEAREST */
    {
        let level = |n: usize, c: [u8; 4]| c.repeat(n * n);
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        tex_image(0, 4, &level(4, [255, 0, 0, 255]));
        tex_image(1, 2, &level(2, [0, 255, 0, 255]));
        tex_image(2, 1, &level(1, [0, 0, 255, 255]));
        params(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST, Some(GL_CLAMP_TO_EDGE));
        no_gl_error("case 2: mip upload");
        let mip = |min: GLenum| {
            let (min_linear, m) = min_of(min);
            Bind { t: tex2d(4, 3), s: smp(false, min_linear, m, clamp) }
        };
        glUseProgram(prog);
        puv_quad_setup();
        out.push(draw_job("case 2: mip, magnified", true, &[mip(GL_NEAREST_MIPMAP_NEAREST)]));
        for pass in 0..2 {
            let (x0, n) = if pass == 1 { (40.0f32, 1.0f32) } else { (30.0, 2.0) };
            let (l, r) = (x0 / 64.0 * 2.0 - 1.0, (x0 + n) / 64.0 * 2.0 - 1.0);
            let (top, bot) = (1.0 - x0 / 64.0 * 2.0, 1.0 - (x0 + n) / 64.0 * 2.0);
            let c = [
                [l, bot, 0.0, 0.0],
                [r, bot, 1.0, 0.0],
                [r, top, 1.0, 1.0],
                [l, bot, 0.0, 0.0],
                [r, top, 1.0, 1.0],
                [l, top, 0.0, 1.0],
            ];
            upload_vbo(&c.map(|v| [v[0], v[1], 0.0, 1.0, v[2], v[3]]));
            puv_attribs();
            out.push(draw_job(&format!("case 2: mip, pass {pass}"), true, &[mip(GL_NEAREST_MIPMAP_NEAREST)]));
        }
        /* glGenerateMipmap of a half red / half blue base */
        let base: Vec<u8> = (0..16).flat_map(|i| if i % 4 < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        tex_image(0, 4, &base);
        glGenerateMipmap(GL_TEXTURE_2D);
        no_gl_error("case 2: glGenerateMipmap");
        out.push(draw_job("case 2: generated", true, &[mip(GL_NEAREST_MIPMAP_NEAREST)]));
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        out.push(draw_job("case 2: trilinear", true, &[mip(GL_LINEAR_MIPMAP_LINEAR)]));
        glDeleteTextures(1, &tex);
        puv_quad_setup();
    }
    /* two texture units */
    {
        let prog2 = link_program("gl_test_uv_vs_src", "gl_test_texture2_fs_src");
        glUseProgram(prog2);
        glActiveTexture(GL_TEXTURE0);
        let quad = make_quadrant_texture(4);
        glActiveTexture(GL_TEXTURE1);
        let mut yel: GLuint = 0;
        glGenTextures(1, &mut yel);
        glBindTexture(GL_TEXTURE_2D, yel);
        tex_image(0, 1, &[255, 255, 0, 255]);
        params(GL_TEXTURE_2D, GL_NEAREST, GL_NEAREST, None);
        glActiveTexture(GL_TEXTURE0);
        let (l0, l1) = (loc(prog2, "u_tex0"), loc(prog2, "u_tex1"));
        assert!(l0 >= 0 && l1 >= 0, "sampler locations {l0} {l1}");
        let binds =
            [Bind { t: tex2d(4, 1), ..nearest }, Bind { t: tex2d(1, 1), s: smp(false, false, 0, GLES_WRAP_REPEAT) }];
        glUniform1i(l0, 0);
        glUniform1i(l1, 1);
        out.push(draw_job("case 2: two units", true, &binds));
        glUniform1i(l0, 1);
        glUniform1i(l1, 0);
        out.push(draw_job("case 2: two units swapped", true, &binds));
        let mut u: GLint = -1;
        glGetUniformiv(prog2, l0, &mut u);
        assert_eq!(u, 1, "glGetUniformiv(u_tex0)");
        glDeleteTextures(1, &quad);
        glDeleteTextures(1, &yel);
    }
    out
}

#[test]
fn case_2_texture_draws_with_the_composed_records_and_mesas_where_one_exists() {
    let _g = Gl::new();
    let tfu_before = tfu_jobs().len();
    // SAFETY: `_g`'s context is current.
    let seen = unsafe { case_texture() };
    clean(2);
    assert_eq!(seen.len(), 12, "case 2's jobs");
    let xml = read(XML);
    /* the GL sizes of each job's record */
    let want = [(2, 0), (4, 0), (8, 0), (64, 0), (8, 0), (4, 2), (4, 2), (4, 2), (4, 2), (4, 2)];
    for (i, (job, (w, max))) in seen.iter().zip(want).enumerate() {
        assert_eq!(sizes(&xml, &job[0].tex), (w, w, 1, max), "job {}", i + 1);
    }
    let two: Vec<_> = seen[10].iter().map(|s| sizes(&xml, &s.tex)).collect();
    assert_eq!(two, [(4, 4, 1, 0), (1, 1, 1, 0)], "the two units");
    /* the 64x64 job against Mesa's gl_tex2d: the same RGBA8 64x64 record */
    let (mt, ms) = mesa("gl_tex2d")[0];
    let j = seen[3][0];
    assert_eq!(j.tex, mesa_tex_at(&xml, &mt, j.copy), "64x64: Mesa's gl_tex2d texture record at our copy");
    let s = smp(false, false, 0, GLES_WRAP_CLAMP_TO_EDGE);
    assert_eq!(j.smp, mesa_smp_as(&xml, &ms, &s), "64x64: Mesa's gl_tex2d sampler, wraps CLAMP_TO_EDGE");
    /* the mipmapped draws against Mesa's mip sampler (gl_mipgen: max LOD 15) */
    let (_, mm) = mesa("gl_mipgen")[0];
    for (i, min) in [(5, GL_NEAREST_MIPMAP_NEAREST), (8, GL_NEAREST_MIPMAP_NEAREST), (9, GL_LINEAR_MIPMAP_LINEAR)] {
        let (min_linear, m) = min_of(min);
        let s = smp(false, min_linear, m, GLES_WRAP_CLAMP_TO_EDGE);
        assert_eq!(seen[i][0].smp, mesa_smp_as(&xml, &mm, &s), "job {}: Mesa's mip sampler", i + 1);
    }
    /* the 4x4 base's glGenerateMipmap: one TFU job (the chain is the copy's) */
    let t = tfu_jobs().len() - tfu_before;
    assert_eq!(t, 1, "case 2's glGenerateMipmap: TFU jobs {t}: {:?}", log_lines());
    assert!(logs_with("left to the CPU").is_empty(), "{:?}", log_lines());
    let copy = seen[8][0].copy;
    assert_eq!(seen[8][0].tex[0] & !0x3f, level0(copy, 4, 3), "the generated chain's level 0");
}

/* ---- case 115 --------------------------------------------------------------------------- */

/// tex_cube_case.h's `tcc_faces`: major, sx, ty per face.
const TCC_FACES: [[[f32; 3]; 3]; 6] = [
    [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]],
    [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
    [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
];

/// Case 115, `case_texcube` (gl_test.c:11207): 12 jobs, one per face and
/// filter.
unsafe fn case_texcube() -> Vec<Seen> {
    let prog = link_program("gl_test_texcube_vs_src", "gl_test_texcube_fs_src");
    glUseProgram(prog);
    let lp = glGetAttribLocation(prog, c"a_pos".as_ptr());
    let (l_major, l_sx, l_ty) = (loc(prog, "u_major"), loc(prog, "u_sx"), loc(prog, "u_ty"));
    assert!(lp >= 0 && l_major >= 0 && l_sx >= 0 && l_ty >= 0, "{lp} {l_major} {l_sx} {l_ty}");
    glUniform1i(loc(prog, "u_s"), 0);
    glActiveTexture(GL_TEXTURE0);
    let mut tex: GLuint = 0;
    glGenTextures(1, &mut tex);
    glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    let ramp = [0u8, 85, 170, 255];
    for f in 0..6u32 {
        let px: Vec<u8> = (0..16usize).flat_map(|k| [ramp[k % 4], ramp[k / 4], (16 + 40 * f) as u8, 255]).collect();
        glTexImage2D(
            GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
            0,
            GL_RGBA as GLint,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    no_gl_error("case 115: upload");
    upload_vbo(&puv_quad());
    glVertexAttribPointer(lp as GLuint, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glEnableVertexAttribArray(lp as GLuint);
    glViewport(0, 0, 32, 32);
    let mut out = Vec::new();
    for i in 0..12 {
        let (face, linear) = (i / 2, i & 1 == 1);
        let fc = &TCC_FACES[face];
        glUniform3f(l_major, fc[0][0], fc[0][1], fc[0][2]);
        glUniform3f(l_sx, fc[1][0], fc[1][1], fc[1][2]);
        glUniform3f(l_ty, fc[2][0], fc[2][1], fc[2][2]);
        let filt = if linear { GL_LINEAR } else { GL_NEAREST };
        params(GL_TEXTURE_CUBE_MAP, filt, filt, None);
        glClearColor(0.0, 0.0, 0.0, 0.0);
        let b = Bind {
            t: GlTexBind71::cube(GLES_TEXFMT_RGBA8, 4, 1, 0),
            s: smp(linear, linear, 0, GLES_WRAP_CLAMP_TO_EDGE),
        };
        out.push(draw_job(&format!("case 115: draw {}", i + 1), true, &[b])[0]);
    }
    glDisableVertexAttribArray(lp as GLuint);
    glViewport(0, 0, TW, TW);
    glBindTexture(GL_TEXTURE_CUBE_MAP, 0);
    glDeleteTextures(1, &tex);
    glUseProgram(0);
    glDeleteProgram(prog);
    out
}

// Out of an ES 2.0 build: the cube draw is seamless, an ES 3.0 behaviour.
#[cfg(not(feature = "report-es2"))]
#[test]
fn case_115_texcube_draws_mesas_gl_cube_records_job_by_job() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    let seen = unsafe { case_texcube() };
    clean(115);
    let xml = read(XML);
    let m = mesa("gl_cube");
    assert_eq!((seen.len(), m.len()), (12, 12), "one job per face and filter, as gl_cube");
    let copy = seen[0].copy;
    for (i, (j, (mt, ms))) in seen.iter().zip(&m).enumerate() {
        assert_eq!(j.copy, copy, "draw {}: the one copy of the six faces", i + 1);
        assert_eq!(j.tex, mesa_tex_at(&xml, mt, copy), "draw {}: Mesa's texture record at our copy", i + 1);
        assert_eq!(j.smp, *ms, "draw {}: Mesa's sampler record, whole", i + 1);
    }
    assert_eq!(sizes(&xml, &seen[0].tex), (4, 4, 6, 0), "six 4x4 faces as layers");
}

/* ---- case 118 --------------------------------------------------------------------------- */

/// tex_mip_case.h's `tmc_draws`: (min filter, viewport size, texture G).
const TMC_DRAWS: [(GLenum, GLsizei, bool); 12] = [
    (GL_NEAREST_MIPMAP_NEAREST, 42, false),
    (GL_LINEAR_MIPMAP_NEAREST, 42, false),
    (GL_NEAREST_MIPMAP_LINEAR, 42, false),
    (GL_LINEAR_MIPMAP_LINEAR, 42, false),
    (GL_NEAREST_MIPMAP_NEAREST, 14, false),
    (GL_LINEAR_MIPMAP_NEAREST, 14, false),
    (GL_NEAREST_MIPMAP_LINEAR, 14, false),
    (GL_LINEAR_MIPMAP_LINEAR, 14, false),
    (GL_NEAREST_MIPMAP_NEAREST, 14, true),
    (GL_LINEAR_MIPMAP_NEAREST, 14, true),
    (GL_NEAREST_MIPMAP_LINEAR, 14, true),
    (GL_LINEAR_MIPMAP_LINEAR, 14, true),
];

/// Case 118, `case_texmip` (gl_test.c:11312): texture U (seven levels
/// uploaded), texture G (level 0 and `glGenerateMipmap`), 12 jobs.
unsafe fn case_texmip() -> Vec<Seen> {
    let prog = link_program("gl_test_uv_vs_src", "gl_test_texture_fs_src");
    glUseProgram(prog);
    let mut tex: [GLuint; 2] = [0; 2];
    glGenTextures(2, tex.as_mut_ptr());
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    glBindTexture(GL_TEXTURE_2D, tex[0]);
    for k in 0..7 {
        let n = 64 >> k;
        tex_image(k, n, &[(40 * k) as u8, 255 - (30 * k) as u8, 64, 255].repeat((n * n) as usize));
    }
    glBindTexture(GL_TEXTURE_2D, tex[1]);
    let checker: Vec<u8> = (0..64 * 64)
        .flat_map(|i| if (i % 64 + i / 64) & 1 == 1 { [255, 255, 255, 255] } else { [0, 0, 0, 255] })
        .collect();
    tex_image(0, 64, &checker);
    glGenerateMipmap(GL_TEXTURE_2D);
    no_gl_error("case 118: upload");
    upload_vbo(&puv_quad());
    puv_attribs();
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
    let mut out = Vec::new();
    for (i, (min, size, generated)) in TMC_DRAWS.into_iter().enumerate() {
        glBindTexture(GL_TEXTURE_2D, tex[usize::from(generated)]);
        params(GL_TEXTURE_2D, min, GL_NEAREST, Some(GL_CLAMP_TO_EDGE));
        glViewport(0, 0, size, size);
        glClearColor(0.0, 0.0, 0.0, 0.0);
        let (min_linear, m) = min_of(min);
        let b = Bind { t: tex2d(64, 7), s: smp(false, min_linear, m, GLES_WRAP_CLAMP_TO_EDGE) };
        out.push(draw_job(&format!("case 118: draw {}", i + 1), true, &[b])[0]);
    }
    glViewport(0, 0, TW, TW);
    glDeleteTextures(2, tex.as_ptr());
    out
}

/// The registers of gl_mipgen's SUBMIT_TFU line.
fn mipgen_tfu() -> Vec<(String, u32)> {
    let text = read("tools/v3d/pi5/gl_mipgen.stdout");
    let line = text.lines().find(|l| l.contains("SUBMIT_TFU icfg")).expect("gl_mipgen's SUBMIT_TFU");
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap();
    let mut it = line.split_whitespace().skip_while(|w| *w != "icfg");
    let mut out = vec![];
    while let Some(name) = it.next() {
        if name == "bo_handles" {
            break;
        }
        if name == "coef" {
            for k in 0..4 {
                out.push((format!("coef{k}"), hex(it.next().unwrap())));
            }
        } else {
            out.push((name.to_string(), hex(it.next().unwrap())));
        }
    }
    out
}

#[test]
fn case_118_texmip_draws_mesas_gl_mipgen_records_and_tfu_job() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    let seen = unsafe { case_texmip() };
    clean(118);
    assert!(logs_with("left to the CPU").is_empty(), "{:?}", log_lines());
    let xml = read(XML);
    assert_eq!(seen.len(), 12);
    /* glGenerateMipmap of texture G: Mesa's gl_mipgen TFU job */
    let jobs = tfu_jobs();
    assert_eq!(jobs.len(), 1, "one TFU job makes G's chain: {:?}", log_lines());
    let j = jobs[0];
    let ours = [
        ("icfg", j.icfg),
        ("iia", j.iia),
        ("iis", j.iis),
        ("ica", j.ica),
        ("iua", j.iua),
        ("ioa", j.ioa),
        ("ios", j.ios),
        ("coef0", j.coef[0]),
        ("coef1", j.coef[1]),
        ("coef2", j.coef[2]),
        ("coef3", j.coef[3]),
        ("ioc", j.ioc),
    ];
    let g_copy = seen[8].copy;
    let mesa_tfu = mipgen_tfu();
    assert_eq!(mesa_tfu.len(), ours.len());
    for ((name, v), (mname, mv)) in ours.iter().zip(&mesa_tfu) {
        assert_eq!(name, mname);
        if matches!(*name, "iia" | "ioa") {
            assert_eq!(*v, level0(g_copy, 64, 7), "{name}: G's level 0");
        } else {
            assert_eq!(v, mv, "{name}: Mesa's gl_mipgen");
        }
    }
    /* every draw: Mesa's gl_mipgen texture record at our copy, and its
     * sampler with the draw's filters and CLAMP_TO_EDGE */
    let (mt, ms) = mesa("gl_mipgen")[0];
    for (i, (s, (min, _, generated))) in seen.iter().zip(TMC_DRAWS).enumerate() {
        assert_eq!(s.copy == g_copy, generated, "draw {}: texture {}", i + 1, if generated { 'G' } else { 'U' });
        let base = level0(s.copy, 64, 7);
        assert_eq!(s.tex, mesa_tex_at(&xml, &mt, base), "draw {}: Mesa's gl_mipgen texture record", i + 1);
        let (min_linear, m) = min_of(min);
        let want = mesa_smp_as(&xml, &ms, &smp(false, min_linear, m, GLES_WRAP_CLAMP_TO_EDGE));
        assert_eq!(s.smp, want, "draw {}: Mesa's gl_mipgen sampler with the draw's filters", i + 1);
    }
    assert_eq!(sizes(&xml, &seen[0].tex), (64, 64, 1, 6));
}

/* ---- the three on one context ----------------------------------------------------------- */

/// 2, 115 and 118 one after the other on one context, gl_test's
/// `reset_state` before each, as a gl_test image with the list 2,115,118
/// runs them: each makes its jobs with no refusal.
// Out of an ES 2.0 build: the cube draw is seamless, an ES 3.0 behaviour.
#[cfg(not(feature = "report-es2"))]
#[test]
fn cases_2_115_118_run_in_a_row_on_one_context() {
    let _g = Gl::new();
    let before = kicks().len();
    // SAFETY: `_g`'s context is current.
    unsafe {
        gl::reset_state();
        assert_eq!(case_texture().len(), 12);
        clean(2);
        gl::reset_state();
        assert_eq!(case_texcube().len(), 12);
        clean(115);
        gl::reset_state();
        assert_eq!(case_texmip().len(), 12);
        clean(118);
    }
    assert_eq!(kicks().len() - before, 36, "12 jobs per case");
    assert_eq!(tfu_jobs().len(), 2, "one TFU job for 2's and one for 118's glGenerateMipmap");
}
