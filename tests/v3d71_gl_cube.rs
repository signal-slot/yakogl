// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A seamless cube map drawn through the GL core and the V3D 7.1 table
//! (P10 / U8 of docs/notes/pre-study-rpi5.md), the texture and sampler state
//! of the job checked against Mesa's `gl_cube` reference
//! (tools/v3d/pi5/gl_cube.clif).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_cube
//! ```
//!
//! The GL calls are tools/v3d/pi5/src/gl_shapes.py `cube`: six 4x4 GL_RGBA
//! faces at level 0 (R = ramp of x, G = ramp of y, B = 16 + 40 * face),
//! wrap S/T CLAMP_TO_EDGE, drawn with NEAREST and then LINEAR filters. The
//! draws go through `yakogl_backend_v3d71` (tests/v3d71_table_rig). Checked,
//! for both draws: the texture record's words equal Mesa's, base address
//! apart (it is the table's copy; Cb/Cr pointers are the copy >> 6), words 1-3;
//! and the sampler record equals Mesa's whole. The words of
//! `v3d71_cube.rs`'s UNCARRIED list (UIF XOR disable, flips, chroma offsets,
//! Cb/Cr pointers, Pad) are checked in the job as Mesa's values: the C packer
//! v3d_tex71.c writes them. The record has no seamless bit on 7.1 (the cube
//! type is the whole of it); the sampler's wraps are CLAMP_TO_EDGE as Mesa's
//! state tracker forces. The copy holds six 64-byte faces.
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::collections::HashMap;
use std::ffi::c_void;

use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, Rig};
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
/// The BO address of the cube's buffer in the reference.
const BO: u32 = 0xd000;

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn hexs(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

/// `name_0xBASE+0xOFF` -> BASE + OFF
fn at(s: &str) -> u32 {
    let (nb, off) = s.split_once('+').unwrap();
    hexs(nb.rsplit_once("_0x").unwrap().1) + hexs(off)
}

struct Job {
    mem: HashMap<u32, u32>,
    /// the fragment uniform streams (P0, P1 of sampler 0)
    streams: Vec<Vec<u32>>,
}

/// The jobs of a Mesa clif: the binary words of each job's buffers and its
/// fragment uniform streams (as tools/v3d/pi5/src/texstate71.py reads them).
fn jobs(clif: &str) -> Vec<Job> {
    let mut out = Vec::new();
    let mut mem: HashMap<u32, u32> = HashMap::new();
    let mut recs: Vec<u32> = Vec::new();
    let mut unif: Vec<u32> = Vec::new();
    let mut addr: Option<u32> = None;
    let finish = |mem: HashMap<u32, u32>, recs: Vec<u32>, unif: Vec<u32>| {
        let mut streams = Vec::new();
        for fs in recs {
            let end = unif.iter().copied().filter(|&a| a > fs).min();
            let mut s = Vec::new();
            let mut a = fs;
            while let Some(&w) = mem.get(&a) {
                if end.is_some_and(|e| a >= e) {
                    break;
                }
                s.push(w);
                a += 4;
            }
            streams.push(s);
        }
        Job { mem, streams }
    };
    for raw in clif.lines() {
        let Some(l) = raw.strip_prefix("MESA: info: ") else { continue };
        if l == "@wait_render_all_cores" {
            out.push(finish(std::mem::take(&mut mem), std::mem::take(&mut recs), std::mem::take(&mut unif)));
            continue;
        }
        if let Some(r) = l.strip_prefix("@format binary /* [") {
            addr = Some(at(r.split(']').next().unwrap()));
            continue;
        }
        if let Some(r) = l.strip_prefix("@format blank ") {
            if let Some(inner) = r.split('[').nth(1) {
                let inner = inner.split(']').next().unwrap();
                let (lo, hi) = inner.split_once("..").unwrap();
                let (lo, hi) = (at(lo), at(&format!("{}+{hi}", inner.split('+').next().unwrap())));
                let mut a = lo & !3;
                while a <= hi {
                    mem.entry(a).or_insert(0);
                    a += 4;
                }
            }
            addr = None;
            continue;
        }
        if l.starts_with('@') {
            addr = None;
            continue;
        }
        let t = l.trim();
        if let Some(a) = addr.as_mut() {
            if t.starts_with("0x") && t.split_whitespace().all(|w| w.len() == 10 && w.starts_with("0x")) {
                for w in t.split_whitespace() {
                    mem.insert(*a, hexs(w));
                    *a += 4;
                }
                continue;
            }
        }
        if let Some(p) = t.find("Shader Uniforms Address: */ [") {
            let kind = t[..p].trim_start_matches("/*").trim();
            let a = hexs(t.rsplit("/* 0x").next().unwrap().split(' ').next().unwrap());
            unif.push(a);
            if kind.ends_with("Fragment") {
                recs.push(a);
            }
        }
    }
    out
}

/// One draw of the reference: its texture and sampler records.
struct Draw {
    tex: [u32; 6],
    smp: [u32; 6],
}

fn draws() -> Vec<Draw> {
    let mut v = Vec::new();
    for job in jobs(&read("tools/v3d/pi5/gl_cube.clif")) {
        for s in &job.streams {
            assert_eq!(s.len(), 2, "the stream is P0, P1");
            let (ta, sa) = (s[0] & !0xf, s[1] & !7);
            v.push(Draw {
                tex: std::array::from_fn(|k| job.mem[&(ta + 4 * k as u32)]),
                smp: std::array::from_fn(|k| job.mem[&(sa + 4 * k as u32)]),
            });
        }
    }
    v
}

/// Bits `start..start + size` (size <= 32) of a record's words.
fn bits(w: &[u32], start: u32, size: u32) -> u32 {
    (0..size).fold(0, |v, k| {
        let b = start + k;
        v | ((w[(b / 32) as usize] >> (b % 32)) & 1) << k
    })
}

/// (start, size) of a field of the 7.1 "Texture Shader State" struct.
fn tex_field(xml: &str, name: &str) -> (u32, u32) {
    let open = "<struct name=\"Texture Shader State\"";
    let mut from = 0;
    while let Some(i) = xml[from..].find(open) {
        let s = from + i;
        let e = s + xml[s..].find("</struct>").unwrap();
        let block = &xml[s..e];
        if block[..block.find('>').unwrap()].contains("min_ver=\"71\"") {
            let key = format!("<field name=\"{name}\" ");
            let i = block.find(&key).unwrap_or_else(|| panic!("no field {name}"));
            let line = &block[i..i + block[i..].find('>').unwrap()];
            let num = |attr: &str| -> u32 {
                let k = format!("{attr}=\"");
                let j = line.find(&k).unwrap() + k.len();
                line[j..j + line[j..].find('"').unwrap()].parse().unwrap()
            };
            return (num("start"), num("size"));
        }
        from = e;
    }
    panic!("no 7.1 Texture Shader State");
}

/// The fields `v3d71_cube.rs` lists as UNCARRIED by texture71 (Mesa's values
/// for this cube; the C packer writes them).
const UNCARRIED: [(&str, u32); 8] = [
    ("UIF XOR disable", 0),
    ("Flip texture X Axis", 0),
    ("Flip texture Y Axis", 0),
    ("Chroma offset x", 1),
    ("Chroma offset y", 1),
    ("texture base pointer Cb", BO >> 6),
    ("texture_base pointer_Cr", BO >> 6),
    ("Pad", 0),
];

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = textureCube(u_a, vec3(v_uv, 1.0)); }\n\0";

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

unsafe fn program() -> GLuint {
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
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, FS_CUBE));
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

/// Face `f` of `cube`: 4x4 RGBA, R = ramp[x], G = ramp[y], B = 16 + 40 f.
fn face_texels(f: u32) -> Vec<u8> {
    let ramp = [0u8, 0x55, 0xaa, 0xff];
    (0..16usize).flat_map(|k| [ramp[k % 4], ramp[k / 4], (16 + 40 * f) as u8, 0xff]).collect()
}

fn words_of(b: &[u8]) -> [u32; 6] {
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// One cube draw with `filter`; returns (texture words, sampler words,
/// copy address, copy bytes) of the job it made.
unsafe fn cube_draw(g: &Gl, filter: GLenum, upload: bool) -> ([u32; 6], [u32; 6]) {
    if upload {
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        for f in 0..6 {
            let px = face_texels(f);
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
    }
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, filter as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, filter as GLint);
    let before = kicks().len();
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    let ks = kicks();
    assert_eq!(ks.len(), before + 1, "one job per draw");
    let k = &ks[before];
    (words_of(k.at(g.recs, 24)), words_of(k.at(g.recs + 24, 24)))
}

#[test]
fn a_seamless_cube_draw_has_mesas_texture_and_sampler_state() {
    let g = Gl::new();
    let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
    let mesa = draws();
    assert_eq!(mesa.len(), 12);
    // SAFETY: the context is current.
    let (tex_n, smp_n, tex_l, smp_l) = unsafe {
        program();
        quad();
        let (tn, sn) = cube_draw(&g, GL_NEAREST, true);
        let (tl, sl) = cube_draw(&g, GL_LINEAR, false);
        (tn, sn, tl, sl)
    };
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));

    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "one copy of the six faces: {copies:?}");
    let copy = copies[0];
    assert_eq!(copy.bytes, 6 * 64, "six 64-byte faces");

    for (tex, smp, want_smp) in [(tex_n, smp_n, mesa[0].smp), (tex_l, smp_l, mesa[1].smp)] {
        let r = mesa[0].tex;
        // the sampler record is Mesa's whole (NEAREST, LINEAR; wraps CLAMP)
        assert_eq!(smp, want_smp, "sampler record");
        // the texture record: everything but the base pointer's address
        assert_eq!(tex[0] & 0x3f, r[0] & 0x3f, "flag bits below the base pointer");
        assert_eq!(tex[0] & !0x3f, copy.gpu, "the base is the copy's level 0");
        assert_eq!(tex[1..4], r[1..4], "stride, size, levels, swizzle, type, transfer");
        // the words texture71 does not carry hold Mesa's values in the job
        for (n, v) in UNCARRIED {
            // Mesa's Cb/Cr pointers are its BO's address >> 6; ours the copy's
            let v = if v == BO >> 6 { copy.gpu >> 6 } else { v };
            let (s, w) = tex_field(&xml, n);
            assert_eq!(bits(&tex, s, w), v, "{n}");
        }
        // seamless: the cube type, six layers, a 64-byte face stride
        let f = |n: &str| {
            let (s, w) = tex_field(&xml, n);
            bits(&tex, s, w)
        };
        assert_eq!((f("Image Width"), f("Image Height"), f("Image Depth")), (4, 4, 6));
        assert_eq!(f("Array Stride (64-byte aligned)"), 1);
        assert_eq!(f("Texture type"), bits(&r, tex_field(&xml, "Texture type").0, tex_field(&xml, "Texture type").1));
    }
    assert_ne!(copy.base_gpu, 0, "the cube, not the stand-in");
}
