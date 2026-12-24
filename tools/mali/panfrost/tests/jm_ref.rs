// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The library's arch-7 frame builder (src/mali/jm/) against Mesa 26.2.1's
//! own frames, field by field, scene by scene (README.md, "jm against
//! Mesa").
//!
//! Each scene of jm_ref/scenes.txt is a GL draw described once, by
//! tools/mali/gl_ref.py's arguments. jm_ref.sh drew it with Mesa on the
//! `--gpu g31` drm-shim and committed the memory of Mesa's frame that the
//! walk reads (jm_ref/<scene>.mem); this test reads the same arguments,
//! makes the GL state they set into the builder's inputs (src/mali/draw.rs,
//! as the back end's GL-state translation does), builds the frame, and
//! walks both frames with the one decoder, src/jm_walk.rs. Every line that
//! differs (a field's value, or a field one side has and the other has not)
//! must be explained by a rule of jm_ref/<scene>.allow or jm_ref/common.allow
//! (`<id> <side> <regex>`, side `-` Mesa's line and `+` the builder's, the
//! regex searched in `path: value`, tri_ref.allow's form); a rule that
//! explains nothing is stale and fails too. The two walks are written to
//! build/jm_ref/<scene>.{mesa,jm}.lines for reading.
//!
//! The programs are Mesa's own (jm_programs.rs: each record as Mesa's
//! compiler describes the scene's shaders), so what is compared is the
//! frame, not the compiler.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_ref`

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use regex::Regex;
use yakogl_mali::mali::arena::Arena;
use yakogl_mali::mali::blend::{self, Base, Blending, Channel, Factor};
use yakogl_mali::mali::draw::{
    Cull, DepthStencilState, DrawCall, Indices, StencilFace, Target, TargetFormat, ThreadStorage, Topology,
    VertexAttribute, VertexBuffer, Viewport, ZsAttachment,
};
use yakogl_mali::mali::draw::{SampledTexture, TexelLayout, TextureLevel, MAX_TEXTURE_LEVELS, SWIZZLE_RGBA};
use yakogl_mali::mali::frame::FrameError;
use yakogl_mali::mali::genxml::shared::{Func, MipmapMode, StencilOp, WrapMode};
use yakogl_mali::mali::genxml::v7::{Format, RgbComponentOrder};
use yakogl_mali::mali::jm::draw::add_draw;
use yakogl_mali::mali::jm::frame::{begin_frame, end_frame_preloaded, Clear, Context, HeapRange, G31_TILE_BUDGET};
use yakogl_mali::mali::jm::preload::Preload;
use yakogl_mali_panfrost::frame::single_sample_positions;
use yakogl_mali_panfrost::jm_walk::{walk, Excerpt, Memory, UNDEFINED};

mod jm_programs;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("jm_ref")
}

/// One line of scenes.txt.
struct Scene {
    name: String,
    vs: String,
    fs: String,
    args: Vec<String>,
}

fn scenes() -> Vec<Scene> {
    let text = std::fs::read_to_string(dir().join("scenes.txt")).expect("jm_ref/scenes.txt");
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            assert!(w.len() >= 3, "scenes.txt: {l:?}");
            Scene {
                name: w[0].into(),
                vs: w[1].into(),
                fs: w[2].into(),
                args: w[3..].iter().map(|s| s.to_string()).collect(),
            }
        })
        .collect()
}

/// gl_ref.py's GL names.
fn gl_func(name: &str) -> Func {
    match name {
        "NEVER" => Func::NEVER,
        "LESS" => Func::LESS,
        "EQUAL" => Func::EQUAL,
        "LEQUAL" => Func::LEQUAL,
        "GREATER" => Func::GREATER,
        "NOTEQUAL" => Func::NOT_EQUAL,
        "GEQUAL" => Func::GEQUAL,
        "ALWAYS" => Func::ALWAYS,
        _ => panic!("not a GL compare function: {name}"),
    }
}

fn gl_stencil_op(name: &str) -> StencilOp {
    match name {
        "KEEP" => StencilOp::KEEP,
        "ZERO" => StencilOp::ZERO,
        "REPLACE" => StencilOp::REPLACE,
        "INCR" => StencilOp::INCR_SAT,
        "DECR" => StencilOp::DECR_SAT,
        "INVERT" => StencilOp::INVERT,
        "INCR_WRAP" => StencilOp::INCR_WRAP,
        "DECR_WRAP" => StencilOp::DECR_WRAP,
        _ => panic!("not a GL stencil op: {name}"),
    }
}

/// A GL blend factor as gallium's (`pipe_blendfactor`, st/mesa's
/// translate_blend).
fn gl_factor(name: &str) -> Factor {
    let f = |base, invert| Factor { base, invert };
    match name {
        "ZERO" => Factor::ZERO,
        "ONE" => Factor::ONE,
        "SRC_COLOR" => f(Base::SrcColor, false),
        "ONE_MINUS_SRC_COLOR" => f(Base::SrcColor, true),
        "SRC_ALPHA" => f(Base::SrcAlpha, false),
        "ONE_MINUS_SRC_ALPHA" => f(Base::SrcAlpha, true),
        "DST_ALPHA" => f(Base::DstAlpha, false),
        "ONE_MINUS_DST_ALPHA" => f(Base::DstAlpha, true),
        "DST_COLOR" => f(Base::DstColor, false),
        "ONE_MINUS_DST_COLOR" => f(Base::DstColor, true),
        "SRC_ALPHA_SATURATE" => f(Base::SrcAlphaSaturate, false),
        "CONSTANT_COLOR" => f(Base::ConstColor, false),
        "ONE_MINUS_CONSTANT_COLOR" => f(Base::ConstColor, true),
        "CONSTANT_ALPHA" => f(Base::ConstAlpha, false),
        "ONE_MINUS_CONSTANT_ALPHA" => f(Base::ConstAlpha, true),
        _ => panic!("not a GL blend factor: {name}"),
    }
}

fn floats(v: &str) -> Vec<f32> {
    v.split(',').map(|x| x.parse().unwrap_or_else(|_| panic!("not a number list: {v}"))).collect()
}

fn ints(v: &str) -> Vec<i64> {
    v.split(',').map(|x| x.parse().unwrap_or_else(|_| panic!("not an integer list: {v}"))).collect()
}

/// `FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK` (gl_ref.py `--stencil`).
fn stencil_face(v: &str) -> StencilFace {
    let w: Vec<&str> = v.split(',').collect();
    assert_eq!(w.len(), 7, "--stencil FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK: {v}");
    let n = |s: &str| u8::try_from(s.parse::<u32>().expect("a stencil value") & 0xff).unwrap();
    StencilFace {
        func: gl_func(w[0]),
        reference: n(w[1]),
        value_mask: n(w[2]),
        fail: gl_stencil_op(w[3]),
        depth_fail: gl_stencil_op(w[4]),
        depth_pass: gl_stencil_op(w[5]),
        write_mask: n(w[6]),
    }
}

/// The GL state gl_ref.py sets for a scene's arguments, with gl_ref.py's
/// defaults: a WxH RGBA8 texture as the FBO's colour attachment (64x64),
/// cleared to opaque blue, the viewport the whole target, six vertices,
/// every attribute a vec4 client array.
struct Gl {
    prim: Topology,
    size: (u32, u32),
    viewport: [i32; 4],
    depth_range: (f32, f32),
    depth_stencil: bool,
    depth_func: Func,
    depth_mask: bool,
    stencil: [StencilFace; 2],
    blend: Option<Blending>,
    blend_color: [f32; 4],
    cull: Option<String>,
    front_cw: bool,
    polygon_offset: Option<[f32; 2]>,
    scissor: Option<[i32; 4]>,
    colour_mask: u8,
    line_width: f32,
    indices: Option<(u32, Vec<u32>)>,
    occlusion: bool,
    target: TargetFormat,
    /// `--constant-attrib`: the attribute and its current value.
    constant: Option<(String, [f32; 4])>,
    /// `--clear-only`: the frame is the clear, no draw.
    clear_only: bool,
    /// `--second-frame`: the draw again in a second frame that keeps the
    /// first one's target (and depth/stencil buffer).
    second_frame: bool,
    /// `--interleaved`: every attribute in one array buffer of six
    /// vertices, stride the vertex, each at its place in it.
    interleaved: bool,
    /// `--tex2d`: each sampler2D's texture: size, levels, the GL min and
    /// mag filters and wrap modes by name.
    tex2d: Option<Tex2d>,
}

impl Gl {
    fn parse(args: &[String]) -> Gl {
        let face = StencilFace {
            func: Func::ALWAYS,
            reference: 1,
            value_mask: 0xff,
            fail: StencilOp::KEEP,
            depth_fail: StencilOp::KEEP,
            depth_pass: StencilOp::REPLACE,
            write_mask: 0xff,
        };
        let mut g = Gl {
            prim: Topology::Triangles,
            size: (64, 64),
            viewport: [0, 0, 64, 64],
            depth_range: (0.0, 1.0),
            depth_stencil: false,
            depth_func: Func::LESS,
            depth_mask: true,
            stencil: [face, face],
            blend: None,
            blend_color: [0.0; 4],
            cull: None,
            front_cw: false,
            polygon_offset: None,
            scissor: None,
            colour_mask: 0xf,
            line_width: 1.0,
            indices: None,
            occlusion: false,
            target: TargetFormat::Rgba8888,
            constant: None,
            clear_only: false,
            second_frame: false,
            interleaved: false,
            tex2d: None,
        };
        let mut viewport_given = false;
        let mut back_given = false;
        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            let v = args.get(i + 1).map(String::as_str).unwrap_or("");
            i += 2;
            match a {
                "--prim" => {
                    g.prim = match v {
                        "triangles" => Topology::Triangles,
                        "lines" => Topology::Lines,
                        "points" => Topology::Points,
                        _ => panic!("--prim {v}"),
                    }
                }
                "--size" => {
                    let (w, h) = v.split_once('x').expect("--size WxH");
                    g.size = (w.parse().unwrap(), h.parse().unwrap());
                }
                "--viewport" => {
                    let x = ints(v);
                    g.viewport = [x[0] as i32, x[1] as i32, x[2] as i32, x[3] as i32];
                    viewport_given = true;
                }
                "--depth-range" => {
                    let x = floats(v);
                    g.depth_range = (x[0], x[1]);
                }
                "--depth-stencil" => {
                    g.depth_stencil = true;
                    i -= 1;
                }
                "--depth-func" => g.depth_func = gl_func(v),
                "--depth-mask" => g.depth_mask = v == "1",
                "--stencil" => {
                    g.stencil[0] = stencil_face(v);
                    if !back_given {
                        g.stencil[1] = g.stencil[0];
                    }
                }
                "--stencil-back" => {
                    g.stencil[1] = stencil_face(v);
                    back_given = true;
                }
                "--blend-func" => {
                    let (s, d) = v.split_once(',').expect("--blend-func SRC,DST");
                    let c = Channel { func: blend::Func::Add, src: gl_factor(s), dst: gl_factor(d) };
                    g.blend = Some(Blending { rgb: c, alpha: c });
                }
                "--blend-color" => {
                    let x = floats(v);
                    g.blend_color = [x[0], x[1], x[2], x[3]];
                }
                "--cull" => g.cull = Some(v.to_string()),
                "--front-face" => g.front_cw = v == "cw",
                "--polygon-offset" => {
                    let x = floats(v);
                    g.polygon_offset = Some([x[0], x[1]]);
                }
                "--scissor" => {
                    let x = ints(v);
                    g.scissor = Some([x[0] as i32, x[1] as i32, x[2] as i32, x[3] as i32]);
                }
                "--color-mask" => {
                    let x = ints(v);
                    g.colour_mask = x.iter().enumerate().fold(0, |m, (k, b)| m | (u8::from(*b != 0) << k));
                }
                "--line-width" => g.line_width = floats(v)[0],
                "--indices" => {
                    let (ty, list) = v.split_once(':').expect("--indices u16|u32:I,I,...");
                    let size = if ty == "u32" { 4 } else { 2 };
                    g.indices = Some((size, ints(list).into_iter().map(|x| x as u32).collect()));
                }
                "--occlusion" => {
                    g.occlusion = true;
                    i -= 1;
                }
                "--tex2d" => {
                    let w: Vec<&str> = v.split(',').collect();
                    let (x, y) = w[0].split_once('x').expect("--tex2d WxH,...");
                    g.tex2d = Some((
                        (x.parse().unwrap(), y.parse().unwrap()),
                        w[1].parse().unwrap(),
                        w[2].into(),
                        w[3].into(),
                        w[4].into(),
                        w[5].into(),
                    ));
                }
                "--interleaved" => {
                    g.interleaved = true;
                    i -= 1;
                }
                "--clear-only" => {
                    g.clear_only = true;
                    i -= 1;
                }
                "--second-frame" => {
                    g.second_frame = true;
                    i -= 1;
                }
                /* the values jm_programs.rs gives the scene's uniforms */
                "--uniform-values" => i -= 1,
                "--target" => {
                    g.target = match v {
                        "rgb565" => TargetFormat::Rgb565,
                        "xrgb8888" => TargetFormat::Xrgb8888,
                        _ => panic!("--target {v}"),
                    }
                }
                "--constant-attrib" => {
                    let (n, x) = v.split_once('=').expect("--constant-attrib NAME=X,Y,Z,W");
                    let x = floats(x);
                    g.constant = Some((n.to_string(), [x[0], x[1], x[2], x[3]]));
                }
                _ => panic!("jm_ref: gl_ref.py argument {a} is not read by this test; teach it the GL state"),
            }
        }
        if !viewport_given {
            g.viewport = [0, 0, g.size.0 as i32, g.size.1 as i32];
        }
        g
    }

    /// The draw's depth/stencil state as st/mesa and gallium make it
    /// (`DepthStencilState`'s rules, src/mali/draw.rs).
    fn zs(&self) -> DepthStencilState {
        if !self.depth_stencil {
            return DepthStencilState::OFF;
        }
        DepthStencilState {
            depth_func: self.depth_func,
            depth_write: self.depth_mask,
            stencil_test: true,
            faces: self.stencil,
        }
    }

    /// The winding of the faces culled: glCullFace with glFrontFace.
    fn cull(&self) -> Cull {
        match self.cull.as_deref() {
            None => Cull::None,
            /* front faces are CCW unless glFrontFace(GL_CW) */
            Some("back") => {
                if self.front_cw {
                    Cull::Ccw
                } else {
                    Cull::Cw
                }
            }
            Some("front") => {
                if self.front_cw {
                    Cull::Cw
                } else {
                    Cull::Ccw
                }
            }
            Some(other) => panic!("--cull {other}"),
        }
    }
}

const DESC: u64 = 0x1000_0000;
const VARY: u64 = 0x2000_0000;
const TARGET: u64 = 0x3000_0000;
const ZS: u64 = 0x3800_0000;
const HEAP: u64 = 0x4000_0000;
const CODE: u64 = 0x5000_0000;
/// gl_ref.py's vertex arrays as Mesa uploads them into one 1 MiB upload
/// buffer ([`upload_offsets`]).
const UPLOAD: u64 = 0x6000_0000;
const UPLOAD_BYTES: u32 = 1 << 20;
const OCCLUSION: u64 = 0x7000_0000;
const SCRATCH: u64 = 0x7800_0000;
/// `--tex2d`'s size, levels, minification and magnification filters and
/// S and T wraps.
type Tex2d = ((u32, u32), u32, String, String, String, String);

/// The textures' storage, 1 MiB each.
const TEXTURES: u64 = 0x5800_0000;
/// The array buffer object of `--interleaved`.
const VBO: u64 = 0x6800_0000;

/// The builder's frame for a scene: each chain's head and the memory it
/// built (the descriptor arena; the varyings arena is GPU-only memory the
/// walk does not read).
/// Where the upload buffer holds each attribute, as the offset of vertex 0
/// from its start, for `count` attributes of which `constant` is
/// GL-disabled. st/mesa uploads the current value of a disabled one first,
/// 16 bytes, read with stride 0 (`st_setup_current`, st_atom_array.cpp);
/// then u_vbuf each client array's vertices `lo..=hi` (vec4s, 16 bytes
/// each) one after the other, none below `lo`'s own offset
/// (`u_vbuf_upload_buffers`: `u_upload_data` with the start as the least
/// offset, the buffer offset moved back by it, u_vbuf.c:1229-1239).
/// Also the bytes the draw took of the buffer: the next draw's uploads
/// follow them.
fn upload_offsets(count: u32, constant: Option<u32>, lo: u32, hi: u32) -> (Vec<u32>, u32) {
    let (start, size) = (16 * lo, 16 * (hi - lo + 1));
    let mut cursor = if constant.is_some() { 16 } else { 0 };
    let offsets = (0..count)
        .map(|k| {
            if Some(k) == constant {
                return 0;
            }
            let at = cursor.max(start);
            cursor = at + size;
            at - start
        })
        .collect();
    (offsets, cursor)
}

/// The attribute names of a GLSL ES 1.00 vertex shader in declaration
/// order: gl_ref.py binds them to locations 0, 1, ... so.
fn attribute_names(vs: &str) -> Vec<String> {
    let text = std::fs::read_to_string(dir().join(vs)).unwrap_or_else(|e| panic!("{vs}: {e}"));
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("attribute "))
        .map(|l| l.trim_end_matches(';').split_whitespace().last().unwrap().to_string())
        .collect()
}

/// The sampler uniforms of a GLSL ES 1.00 shader in declaration order:
/// true for a samplerCube.
fn samplers(path: &str) -> Vec<bool> {
    let text = std::fs::read_to_string(dir().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("uniform "))
        .filter_map(|l| match l.split_whitespace().next() {
            Some("sampler2D") => Some(false),
            Some("samplerCube") => Some(true),
            _ => None,
        })
        .collect()
}

/// gl_ref.py's texture of a sampler, as the GL core would hand it:
/// RGBA8 levels in Mesa's linear layout (each level's rows on 64 bytes,
/// `pan_image_layout`'s linear row alignment; the trace's strides), a
/// cube's faces stacked on a level's pitch. A cube is gl_test case 113's
/// (16x16, five levels, NEAREST_MIPMAP_NEAREST, clamped), a sampler2D
/// `--tex2d`'s or the 2x2 one (nearest, clamped).
fn texture_of(cube: bool, g: &Gl, at: u64) -> SampledTexture {
    let ((w, h), levels, min, mag, ws, wt) = match (&g.tex2d, cube) {
        (Some(t), false) => t.clone(),
        (_, true) => (
            (16, 16),
            5,
            "NEAREST_MIPMAP_NEAREST".into(),
            "NEAREST".into(),
            "CLAMP_TO_EDGE".into(),
            "CLAMP_TO_EDGE".into(),
        ),
        (None, false) => {
            ((2, 2), 1, "NEAREST".into(), "NEAREST".into(), "CLAMP_TO_EDGE".into(), "CLAMP_TO_EDGE".into())
        }
    };
    let wrap = |n: &str| match n {
        "REPEAT" => WrapMode::REPEAT,
        "CLAMP_TO_EDGE" => WrapMode::CLAMP_TO_EDGE,
        "MIRRORED_REPEAT" => WrapMode::MIRRORED_REPEAT,
        _ => panic!("wrap {n}"),
    };
    let faces = if cube { 6 } else { 1 };
    let mut level = [TextureLevel::default(); MAX_TEXTURE_LEVELS];
    let mut off = 0u64;
    for (l, lv) in level.iter_mut().enumerate().take(levels as usize) {
        let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
        let row_stride = (4 * lw).next_multiple_of(64);
        *lv = TextureLevel { gpu: at + off, row_stride };
        off += u64::from(row_stride * lh * faces).next_multiple_of(64);
    }
    SampledTexture {
        width: w,
        height: h,
        level,
        levels,
        faces,
        array: false,
        volume: false,
        format: Format::RGBA8_UNORM.0 << 12 | RgbComponentOrder::RGBA.0,
        layout: TexelLayout::Texel32,
        block_bytes: 0,
        swizzle: SWIZZLE_RGBA,
        min_nearest: min.starts_with("NEAREST"),
        mag_nearest: mag == "NEAREST",
        /* `pan_pipe_to_mipmode` (G/pan_cmdstream.c:152-168) of the
         * minification filter's mipmap part */
        mipmap: if min.ends_with("MIPMAP_NEAREST") {
            MipmapMode::NEAREST
        } else if min.ends_with("MIPMAP_LINEAR") {
            MipmapMode::TRILINEAR
        } else {
            MipmapMode::NONE
        },
        wrap_s: wrap(&ws),
        wrap_t: wrap(&wt),
        wrap_r: WrapMode::REPEAT,
        compare: None,
    }
}

fn build(scene: &Scene) -> Result<Vec<(u64, Memory)>, FrameError> {
    let g = Gl::parse(&scene.args);
    let (vsp, fsp, uniforms) = jm_programs::for_scene(&scene.vs, &scene.fs, CODE)
        .unwrap_or_else(|| panic!("no program record for {}", scene.name));
    let (w, h) = g.size;
    let target =
        Target { gpu: TARGET, width: w, height: h, row_stride: g.target.bytes() * w, format: g.target, samples: 1 };
    let zs = g.depth_stencil.then_some(ZsAttachment { gpu: ZS, row_stride: 4 * w, clear_depth: 1.0, clear_stencil: 0 });
    let (lo, hi) = g.indices.as_ref().map_or((0, 5), |(_, l)| (*l.iter().min().unwrap(), *l.iter().max().unwrap()));
    let constant = g.constant.as_ref().map(|(n, _)| {
        attribute_names(&scene.vs).iter().position(|a| a == n).unwrap_or_else(|| panic!("no attribute {n}")) as u32
    });
    let n_attr = vsp.info.attribute_count;
    let interleaved = (0..n_attr).map(|k| VertexAttribute {
        buffer: VertexBuffer { gpu: VBO, size: 6 * 16 * n_attr },
        offset: 16 * k,
        stride: 16 * n_attr,
        components: 4,
        instance_divisor: 0,
    });
    let (offsets, uploaded) = upload_offsets(vsp.info.attribute_count, constant, lo, hi);
    /* the arrays of a frame's draw, whose uploads start `at` bytes into
     * the upload buffer (the second frame's after the first's) */
    let attributes_at = |at: u32| -> Vec<VertexAttribute> {
        if g.interleaved {
            return interleaved.clone().collect();
        }
        offsets
            .iter()
            .copied()
            .enumerate()
            .map(|(k, offset)| VertexAttribute {
                buffer: VertexBuffer { gpu: UPLOAD + u64::from(at), size: UPLOAD_BYTES - at },
                offset,
                stride: if Some(k as u32) == constant { 0 } else { 16 },
                components: 4,
                instance_divisor: 0,
            })
            .collect()
    };
    let attributes = attributes_at(0);
    let (indices, bounds, count) = match &g.indices {
        Some((size, list)) => {
            let bytes: Vec<u8> = list
                .iter()
                .flat_map(|&i| if *size == 4 { i.to_le_bytes().to_vec() } else { (i as u16).to_le_bytes().to_vec() })
                .collect();
            let lo = *list.iter().min().unwrap();
            let hi = *list.iter().max().unwrap();
            (Some((bytes, *size)), Some([lo, hi]), list.len() as u32)
        }
        None => (None, None, 6),
    };
    /* the units in declaration order, the vertex shader's first */
    let vs_cubes = samplers(&scene.vs);
    let fs_cubes = samplers(&scene.fs);
    let mut unit = 0u64;
    let mut tex = |cube: bool| {
        unit += 1;
        texture_of(cube, &g, TEXTURES + (unit << 20))
    };
    let vs_textures: Vec<SampledTexture> = vs_cubes.iter().map(|&c| tex(c)).collect();
    let fs_textures: Vec<SampledTexture> = fs_cubes.iter().map(|&c| tex(c)).collect();
    let d = DrawCall {
        vs: &vsp,
        fs: &fsp,
        primitive: g.prim,
        first_vertex: 0,
        vertex_count: count,
        instance_count: 1,
        indices: None,
        attributes: &attributes,
        viewport: Viewport {
            x: g.viewport[0],
            y: g.viewport[1],
            width: g.viewport[2],
            height: g.viewport[3],
            near: g.depth_range.0,
            far: g.depth_range.1,
        },
        scissor: g.scissor,
        line_width: g.line_width,
        /* the pbuffer of --target xrgb8888 is a window system surface,
         * which Mesa stores top-down */
        flip_y: g.target == TargetFormat::Xrgb8888,
        blend_color: g.blend_color,
        blend: g.blend,
        blend_shader: None,
        polygon_offset: g.polygon_offset,
        sample_mask: 0xff,
        vs_uniforms: &uniforms.0,
        fs_uniforms: &uniforms.1,
        zs: g.zs(),
        colour_mask: g.target.draw_mask(g.colour_mask, if g.target == TargetFormat::Rgba8888 { 8 } else { 0 }),
        front_cw: g.front_cw,
        cull: g.cull(),
        textures: &fs_textures,
        vs_textures: &vs_textures,
        occlusion_query: g.occlusion.then_some(OCCLUSION),
        alpha_to_coverage: false,
    };
    /* the preload programs (`--second-frame`), Mesa's, at their own place */
    let preload_colour = jm_programs::preload_colour(CODE + (1 << 20));
    let preload_zs = jm_programs::preload_zs(CODE + (2 << 20));
    let mut chains = Vec::new();
    for second in [false, true].into_iter().take(1 + usize::from(g.second_frame)) {
        /* each frame's descriptors from the same place: Mesa's transient
         * pool hands the second frame the first one's memory again, after
         * the first frame's submit (`panfrost_batch_cleanup`) */
        let mut desc_mem = vec![0u8; 4 << 20];
        let mut desc = Arena::new("desc", DESC, &mut desc_mem).unwrap();
        let mut vary_mem = vec![0u8; 1 << 20];
        let mut vary = Arena::new("varyings", VARY, &mut vary_mem).unwrap();
        let samples = desc.upload(&single_sample_positions(), 64).unwrap();
        let ctx = Context {
            heap: HeapRange { base: HEAP, size: 128 << 20 },
            sample_positions: samples.gpu,
            tiler_max_levels: 2,
            tile_budget: G31_TILE_BUDGET,
        };
        /* the index buffer, uploaded with the draw (`panfrost_get_index_buffer`) */
        let attributes = attributes_at(if second { uploaded } else { 0 });
        let d = DrawCall {
            attributes: &attributes,
            indices: indices
                .as_ref()
                .map(|(bytes, size)| Indices { gpu: desc.upload(bytes, 64).unwrap().gpu, size: *size }),
            ..d
        };
        let colour = (!second).then_some([0.0, 0.0, 1.0, 1.0]);
        let mut open = begin_frame(target, zs, Clear { colour }).unwrap();
        if !g.clear_only {
            add_draw(&mut desc, &mut vary, &ctx, &mut open, &d, bounds)?;
        }
        /* the scratch memory of a program with thread storage (Mesa's
         * `panfrost_batch_get_scratchpad`, at the batch's submit) */
        let storage = Some(ThreadStorage { gpu: SCRATCH, tls_size: 1 << 16 });
        let preload = Preload {
            colour: second.then_some(&preload_colour),
            zs: (second && zs.is_some()).then_some(&preload_zs),
            /* the G31 of PAN_GPU_ID 0x7093 is arch 7.0 */
            early_zs_always: false,
        };
        let end = end_frame_preloaded(&mut desc, &ctx, &mut open, storage, &preload)?;
        let bytes = desc.used().to_vec();
        let mem = || {
            let mut m = Memory::new();
            m.add(DESC, bytes.clone());
            m
        };
        chains.extend([end.kick.vertex_tiler, end.kick.fragment].into_iter().filter(|&h| h != 0).map(|h| (h, mem())));
    }
    Ok(chains)
}

/// One allow rule.
struct Rule {
    file: String,
    id: String,
    side: char,
    re: Regex,
    used: bool,
}

fn rules(path: &Path) -> Vec<Rule> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|(n, l)| {
            let mut w = l.trim().splitn(3, char::is_whitespace);
            let (id, side, re) = (w.next().unwrap(), w.next().unwrap_or(""), w.next().unwrap_or("").trim());
            assert!(side == "-" || side == "+", "{}:{}: want '<id> <-|+> <regex>'", path.display(), n + 1);
            Rule {
                file: path.file_name().unwrap().to_string_lossy().into(),
                id: id.into(),
                side: side.chars().next().unwrap(),
                re: Regex::new(re).unwrap_or_else(|e| panic!("{}:{}: {e}", path.display(), n + 1)),
                used: false,
            }
        })
        .collect()
}

/// The differing lines: `(side, line)`, Mesa's `-` and the builder's `+`,
/// keyed by path. A word Mesa left undefined (`undefined`: it differed
/// between jm_ref.sh's runs) asks for no value, so it matches whatever the
/// builder wrote at the same path.
fn differences(mesa: &[String], mine: &[String]) -> Vec<(char, String)> {
    let split = |l: &String| {
        let (p, v) = l.split_once(": ").unwrap_or((l.as_str(), ""));
        (p.to_string(), v.to_string())
    };
    let theirs: HashMap<String, String> = mesa.iter().map(split).collect();
    let ours: HashMap<String, String> = mine.iter().map(split).collect();
    let mut out = Vec::new();
    let same = |p: &String, mesa: Option<&String>, mine: Option<&String>| match (mesa, mine) {
        (Some(a), Some(_)) if a == UNDEFINED => true,
        (a, b) => a == b && a.is_some() && !p.is_empty(),
    };
    for l in mesa {
        let (p, v) = split(l);
        if !same(&p, Some(&v), ours.get(&p)) {
            out.push(('-', l.clone()));
        }
    }
    for l in mine {
        let (p, v) = split(l);
        if !same(&p, theirs.get(&p), Some(&v)) {
            out.push(('+', l.clone()));
        }
    }
    out
}

#[test]
fn jm_builds_mesa_s_frames() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../build/jm_ref");
    let _ = std::fs::create_dir_all(&out);
    let mut common = rules(&dir().join("common.allow"));
    let mut failures = Vec::new();
    let mut names = BTreeSet::new();
    for scene in scenes() {
        names.insert(scene.name.clone());
        let text = std::fs::read_to_string(dir().join(format!("{}.mem", scene.name)))
            .unwrap_or_else(|e| panic!("jm_ref/{}.mem: {e} (tools/mali/panfrost/jm_ref.sh writes it)", scene.name));
        let theirs = Excerpt::parse(&text).unwrap();
        let mesa = walk(&theirs.iter().map(|(h, m)| (*h, m)).collect::<Vec<_>>());
        let ours = build(&scene).unwrap_or_else(|e| panic!("{}: {e}", scene.name));
        let mine = walk(&ours.iter().map(|(h, m)| (*h, m)).collect::<Vec<_>>());
        let _ = std::fs::write(out.join(format!("{}.mesa.lines", scene.name)), mesa.join("\n") + "\n");
        let _ = std::fs::write(out.join(format!("{}.jm.lines", scene.name)), mine.join("\n") + "\n");
        let mut own = rules(&dir().join(format!("{}.allow", scene.name)));
        for (side, line) in differences(&mesa, &mine) {
            let hit = own.iter_mut().chain(common.iter_mut()).find(|r| r.side == side && r.re.is_match(&line));
            match hit {
                Some(r) => {
                    r.used = true;
                    println!("{}: explained {}:{} {side} {line}", scene.name, r.file, r.id);
                }
                None => failures.push(format!("{}: UNEXPLAINED {side} {line}", scene.name)),
            }
        }
        for r in own.iter().filter(|r| !r.used) {
            failures.push(format!("{}: STALE rule {}:{} {} {}", scene.name, r.file, r.id, r.side, r.re.as_str()));
        }
    }
    for r in common.iter().filter(|r| !r.used) {
        failures.push(format!("STALE rule {}:{} {} {}", r.file, r.id, r.side, r.re.as_str()));
    }
    /* an allow file or excerpt no scene has is stale */
    for e in std::fs::read_dir(dir()).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(stem) = n.strip_suffix(".mem").or_else(|| n.strip_suffix(".allow")) {
            if stem != "common" && !names.contains(stem) {
                failures.push(format!("jm_ref/{n} belongs to no scene of scenes.txt"));
            }
        }
    }
    assert!(failures.is_empty(), "jm against Mesa:\n{}", failures.join("\n"));
}

/// A constant whose channels the equation reads differ is a blend shader's
/// in Mesa (`panfrost_get_blend`, G/pan_context.c:178-183): the builder,
/// which has no blend shader, refuses it rather than pack a constant of 0.
#[test]
fn a_constant_of_differing_channels_is_refused() {
    let scene = Scene {
        name: "blend_const_shader".into(),
        vs: "../tri/pf_tri.vert".into(),
        fs: "../tri/pf_tri.frag".into(),
        args: ["--blend-func", "CONSTANT_COLOR,ONE_MINUS_CONSTANT_COLOR", "--blend-color", "0.25,0.5,0.75,1"]
            .map(String::from)
            .to_vec(),
    };
    assert!(matches!(build(&scene), Err(FrameError::NotBuilt(_))));
}

/// A frame that keeps its target needs the colour preload program, and a
/// depth/stencil preload needs a depth/stencil buffer: without them the
/// frame is refused rather than built with a clear of 0.
#[test]
fn a_kept_target_without_its_preload_is_refused() {
    let mut mem = vec![0u8; 1 << 16];
    let mut desc = Arena::new("desc", DESC, &mut mem).unwrap();
    let ctx = Context {
        heap: HeapRange { base: HEAP, size: 128 << 20 },
        sample_positions: DESC,
        tiler_max_levels: 2,
        tile_budget: G31_TILE_BUDGET,
    };
    let target =
        Target { gpu: TARGET, width: 64, height: 64, row_stride: 256, format: TargetFormat::Rgba8888, samples: 1 };
    let colour = jm_programs::preload_colour(CODE);
    let zs = jm_programs::preload_zs(CODE);
    let invalid = |e| matches!(e, Err(FrameError::Invalid(_)));
    let mut open = begin_frame(target, None, Clear { colour: None }).unwrap();
    assert!(invalid(end_frame_preloaded(&mut desc, &ctx, &mut open, None, &Preload::default())));
    let mut open = begin_frame(target, None, Clear { colour: Some([0.0; 4]) }).unwrap();
    let p = Preload { colour: None, zs: Some(&zs), early_zs_always: false };
    assert!(invalid(end_frame_preloaded(&mut desc, &ctx, &mut open, None, &p)));
    let mut open = begin_frame(target, None, Clear { colour: None }).unwrap();
    let p = Preload { colour: Some(&colour), zs: None, early_zs_always: false };
    assert!(end_frame_preloaded(&mut desc, &ctx, &mut open, None, &p).is_ok());
}
