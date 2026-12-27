// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lent (no allocator) forms of a textured V3D 7.1 draw against the
//! owned host-test forms and Mesa's 7.1 references: the draws of
//! tools/v3d/pi5/gl_tex2d.clif, gl_texfmt.clif and gl_cube.clif
//! (tools/v3d/pi5/src/gl_shapes.py `tex2d`, `texfmt` and `cube`; one job
//! per glFinish) through
//!
//! * lent: `glue71::ops_textured_inline` -> `fill71::fill_each_textured` ->
//!   `backend71tex::assemble_view_textured`, and
//! * owned: `glue71::ops_textured` -> `fill71::fill_textured` ->
//!   `backend71tex::assemble_filled`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_tex_lent
//! ```
//!
//! Each draw is the GlesDraw the GL core resolves for the shape's
//! `glClear(GL_COLOR_BUFFER_BIT)` and `glDrawArrays(GL_TRIANGLES, 0, 6)`
//! (tests/v3d71_glue_tex.rs's, with the shape's texture, viewport and
//! arrays). The programs are Mesa's offline 7.1 binaries of
//! tools/v3d/gltest-mesa71-tex/ (`texture` for tex2d and texfmt, `cube` for
//! cube), as tests/v3d71_backend71_tex.rs reads them, here with their own
//! uniform lists (the texture words included: the textured fill takes
//! them). The texture and the sampler are composed by `texfill71::fill`.
//!
//! The draw's TMU table (`glue71::TexInputs`) names the records where
//! backend71tex's arena places them: the texture record at the arena's
//! first byte, the sampler record behind it. Both paths build with
//! `backend71tex::CTexBuilder71`, the in-process C builders (the real
//! driver/src/v3d/v3d_job71.c and v3d_tex71.c, which
//! tests/v3d71_table_rig/mod.rs compiles and forwards to).
//!
//! Checked, job by job:
//!
//! * the lent path's binning list, render list, indirect buffer and record
//!   arena are the owned path's, byte for byte, and so are the TMU tables,
//!   the predicted uniform streams, the draws' layouts, the tile list and
//!   the allocation sizes;
//! * the TMU table the assembly placed is the one glue71 and fill71 were
//!   given;
//! * against the reference, as tests/v3d71_backend71_tex.rs compares a
//!   sampled texture: the TEXTURE_SHADER_STATE record field by field (its
//!   buffer addresses relative to the texture's buffer), the SAMPLER_STATE
//!   record's six words, and the flag bits of the TMU Config Parameter 0
//!   and 1 words of the fragment stream, whose address bits are our
//!   records' addresses (the whole words are Mesa's when the records are
//!   where Mesa put them, which tests/v3d71_glue_tex.rs pins).
//!
//! The dump reader and the JSON reader are copied from
//! tests/v3d71_backend71_tex.rs, the GlesDraw from tests/v3d71_glue_tex.rs
//! (the existing tests are not edited).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

/// The C builders `ffi71` declares (only its `#[no_mangle]` forwards are
/// used here, not its OSAL).
mod v3d71_table_rig;

/* backend71tex is the table's private module: included here as the table
 * includes it, its siblings the library's */
use yakogl::v3d::{admit71, backend71, ffi71, fill71, texfill71, texuni71, uniform71};
#[path = "../src/v3d/backend71tex.rs"]
#[allow(dead_code)]
mod backend71tex;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use backend71::List71;
use backend71tex::{Binding71, CTexBuilder71, DrawTex71, TexLent71, TmuSpan71};
use ffi71::V3dJob71Tmu;
use fill71::{ClearQuad, DrawView, History, Op, Program};
use yakogl::backend::*;
use yakogl::v3d::sampler71::{self, Filter, MipFilter, Wrap};
use yakogl::v3d::texture71::{self, GlTex71, Target as TexTarget};
use yakogl::v3d::{glue71, record71};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn num(s: &str) -> u64 {
    let s = s.trim().trim_end_matches(['u', 'U', 'l', 'L']);
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap_or_else(|e| panic!("{s}: {e}")),
        None => s.parse().unwrap_or_else(|e| panic!("{s}: {e}")),
    }
}

/* ---- where the job's buffers sit (tests/v3d71_backend71_tex.rs's) ---- */

const SIZE: u32 = 64;
const G_BCL: u32 = 0x100000;
const G_RCL: u32 = 0x110000;
const G_IND: u32 = 0x120000;
const G_CODE: u32 = 0x200000;
const G_VTX: u32 = 0x300000;
const G_TILE: u32 = 0x400000;
const G_ARENA: u32 = 0x500000;
const G_RT: u32 = 0x1000000;
const G_ZS: u32 = 0x2000000;
const G_TEX: u32 = 0x3000000;
const CL_SIZE: usize = 0x4000;
const ARENA_SIZE: usize = 0x1000;

/* ---- Mesa's programs (tools/v3d/gltest-mesa71*, the .json files, read as data) ---- */

const MESA_TEXTURE: &str = include_str!("../tools/v3d/gltest-mesa71-tex/texture.json");
const MESA_CUBE: &str = include_str!("../tools/v3d/gltest-mesa71-tex/cube.json");
const MESA_CLEAR: &str = include_str!("../tools/v3d/gltest-mesa71/clear.json");

/// The text of stage `s`'s object in v3d_shc's JSON: from its key to the
/// next stage's.
fn stage<'a>(json: &'a str, s: &str) -> &'a str {
    let k = format!("\"{s}\": {{");
    let i = json.find(&k).unwrap_or_else(|| panic!("stage {s}")) + k.len();
    let rest = &json[i..];
    let end = ["\"fs\": {", "\"vs\": {", "\"cs\": {"].iter().filter_map(|k| rest.find(k)).min().unwrap_or(rest.len());
    &rest[..end]
}

/// A scalar value of `obj` (a number, a bool or a quoted hex number).
fn jval<'a>(obj: &'a str, key: &str) -> &'a str {
    let k = format!("\"{key}\": ");
    let i = obj.find(&k).unwrap_or_else(|| panic!("{key}")) + k.len();
    let rest = &obj[i..];
    let end = rest.find([',', '}', '\n']).unwrap_or(rest.len());
    rest[..end].trim().trim_matches('"')
}

fn jb(obj: &str, key: &str) -> bool {
    match jval(obj, key) {
        "true" => true,
        "false" => false,
        v => panic!("{key}: {v}"),
    }
}

fn ju(obj: &str, key: &str) -> u32 {
    num(jval(obj, key)) as u32
}

/// The text inside the `[ ]` of a flat list.
fn jlist<'a>(obj: &'a str, key: &str) -> &'a str {
    let k = format!("\"{key}\": [");
    let i = obj.find(&k).unwrap_or_else(|| panic!("{key}")) + k.len();
    &obj[i..i + obj[i..].find(']').unwrap()]
}

/// One of Mesa's programs as fill71 takes it, with its own uniform lists.
fn mesa_program(json: &str, code: u32) -> Program<'static> {
    let (fs, vs, cs) = (stage(json, "fs"), stage(json, "vs"), stage(json, "cs"));
    let list = |obj: &str| -> &'static [uniform71::Word] {
        let v: Vec<uniform71::Word> = jlist(obj, "uniforms")
            .split('{')
            .skip(1)
            .map(|u| uniform71::Word { contents: ju(u, "contents"), data: ju(u, "data") })
            .collect();
        Box::leak(v.into_boxed_slice())
    };
    let reads = |obj: &str| -> [u8; 16] {
        let v: Vec<u8> = jlist(obj, "vattr_sizes").split(',').map(|x| x.trim().parse().unwrap()).collect();
        assert_eq!(v.len(), 16);
        core::array::from_fn(|i| v[i])
    };
    let vdesc = |obj: &str, at: u32| record71::VertexDesc {
        prog: record71::ProgramDesc {
            code: at,
            uniforms: 0,
            threads: ju(obj, "threads"),
            single_seg: jb(obj, "single_seg"),
            propagate_nans: false,
        },
        vpm_input_size: ju(obj, "vpm_input_size"),
        vpm_output_size: ju(obj, "vpm_output_size"),
        min_input_segments: 1,
        min_output_segments: 0,
        uses_vid: jb(obj, "uses_vid"),
        uses_iid: jb(obj, "uses_iid"),
        uses_base_instance: jb(obj, "uses_biid"),
        uses_base_vertex: false,
        uses_draw_index: false,
    };
    let mut desc = record71::DrawDesc::default();
    desc.fs.prog = record71::ProgramDesc {
        code,
        uniforms: 0,
        threads: ju(fs, "threads"),
        single_seg: jb(fs, "single_seg"),
        propagate_nans: false,
    };
    desc.fs.writes_z = jb(fs, "writes_z");
    desc.fs.disable_ez = jb(fs, "disable_ez");
    desc.fs.num_varyings = ju(fs, "num_inputs");
    desc.fs.uses_center_w = jb(fs, "uses_center_w");
    desc.fs.uses_pid = jb(fs, "uses_pid");
    desc.fs.lock_scoreboard_on_first_thrsw = jb(fs, "lock_scoreboard_on_first_thrsw");
    desc.fs.uses_implicit_point_line_varyings = jb(fs, "uses_implicit_point_line_varyings");
    desc.vs = vdesc(vs, code + 0x100);
    desc.cs = vdesc(cs, code + 0x200);
    desc.point_size = jb(vs, "writes_psiz");
    Program {
        desc,
        cs_reads: reads(cs),
        vs_reads: reads(vs),
        cs_vcm_cache_size: ju(cs, "vcm_cache_size"),
        vs_vcm_cache_size: ju(vs, "vcm_cache_size"),
        separate_segments: jb(vs, "separate_segments") || jb(cs, "separate_segments"),
        varyings: fill71::VaryingFlags {
            flat: [ju(fs, "flat_shade_flags"), 0],
            noperspective: [ju(fs, "noperspective_flags"), 0],
            centroid: [ju(fs, "centroid_flags"), 0],
        },
        discards: jb(fs, "uses_discard"),
        fs_uniforms: list(fs),
        vs_uniforms: list(vs),
        cs_uniforms: list(cs),
    }
}

struct Progs {
    texture: Program<'static>,
    cube: Program<'static>,
    clear: Program<'static>,
}

fn progs() -> &'static Progs {
    static P: OnceLock<Progs> = OnceLock::new();
    P.get_or_init(|| Progs {
        texture: mesa_program(MESA_TEXTURE, G_CODE),
        cube: mesa_program(MESA_CUBE, G_CODE + 0x300),
        clear: mesa_program(MESA_CLEAR, G_CODE + 0x600),
    })
}

fn table() -> backend71::Table71 {
    // HUB_IDENT1 and HUB_IDENT3 of the board (tools/v3d/pi5/README.md)
    backend71::init(0x0008_1117, 0x0002_0a10).expect("the Pi 5's identity")
}

/* ---- the shapes: gl_shapes.py's calls, one entry per job ----------------------- */

const GL_RGBA: u32 = 0x1908;
const GL_RGBA8: u32 = 0x8058;
const GL_SRGB8_ALPHA8: u32 = 0x8C43;
const GL_RGB565: u32 = 0x8D62;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_UNSIGNED_SHORT_5_6_5: u32 = 0x8363;

/// A square texture with its buffer at `G_TEX`, on the Pi 5's 7.1.10.
fn gl_tex(target: TexTarget, internal_format: u32, ty: u32, size: u32) -> GlTex71 {
    GlTex71 {
        target,
        internal_format,
        ty,
        width: size,
        height: size,
        levels: 1,
        base_level: 0,
        max_level: texture71::GL_MAX_LEVEL_DEFAULT,
        swizzle: texture71::GL_SWIZZLE_IDENTITY,
        srgb_decode: true,
        bo_address: G_TEX,
        ver: 71,
        iprev: 10,
    }
}

fn smp(f: Filter, wrap: Wrap) -> sampler71::Input {
    sampler71::Input {
        min_filter: f,
        mag_filter: f,
        mip_filter: MipFilter::None,
        wrap_s: wrap,
        wrap_t: wrap,
        ..sampler71::Input::default_2d()
    }
}

/// One job of a shape: a clear fused into one textured draw.
struct Case {
    program: &'static Program<'static>,
    /// The arrays enabled of the 24-byte puv vertex (pos4, then uv2).
    arrays: usize,
    viewport: u32,
    clear: [f32; 4],
    tex: GlTex71,
    sampler: sampler71::Input,
    vs_words: Vec<u32>,
    fs_words: Vec<u32>,
}

/// tools/v3d/tex_cube_case.h tcc_faces' major axes, GL's face order.
const CUBE_MAJOR: [[f32; 3]; 6] =
    [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];

const SHAPES: [&str; 3] = ["tex2d", "texfmt", "cube"];

/// The jobs of a shape (tests/v3d71_backend71_tex.rs `shape_tex2d`,
/// `shape_texfmt`, `shape_cube`).
fn shape(name: &str) -> Vec<Case> {
    let quad = |tex: GlTex71, f: Filter| Case {
        program: &progs().texture,
        arrays: 2,
        viewport: SIZE,
        clear: [0.0, 0.0, 0.0, 1.0],
        tex,
        sampler: smp(f, Wrap::Repeat),
        vs_words: vec![],
        fs_words: vec![],
    };
    match name {
        "tex2d" => [Filter::Nearest, Filter::Linear]
            .map(|f| quad(gl_tex(TexTarget::Tex2d, GL_RGBA8, GL_UNSIGNED_BYTE, 64), f))
            .into(),
        "texfmt" => vec![
            quad(gl_tex(TexTarget::Tex2d, GL_SRGB8_ALPHA8, GL_UNSIGNED_BYTE, 64), Filter::Nearest),
            quad(gl_tex(TexTarget::Tex2d, GL_RGB565, GL_UNSIGNED_SHORT_5_6_5, 64), Filter::Nearest),
        ],
        "cube" => (0..12)
            .map(|i| {
                let m = CUBE_MAJOR[i / 2];
                let axis: Vec<u32> = [m[0], m[1], m[2], 0.0].iter().map(|v| v.to_bits()).collect();
                let f = if i & 1 == 1 { Filter::Linear } else { Filter::Nearest };
                Case {
                    program: &progs().cube,
                    arrays: 1,
                    viewport: 32,
                    clear: [0.0; 4],
                    tex: gl_tex(TexTarget::Cube, GL_RGBA, GL_UNSIGNED_BYTE, 4),
                    sampler: smp(f, Wrap::ClampToEdge),
                    vs_words: [axis.clone(), axis.clone()].concat(),
                    fs_words: axis,
                }
            })
            .collect(),
        _ => unreachable!(),
    }
}

/// The GlesDraw of a job: `glClear(GL_COLOR_BUFFER_BIT)` fused into
/// `glDrawArrays(GL_TRIANGLES, 0, 6)` on the 64x64 RGBA window with its
/// D24S8, the texture on unit 0 (tests/v3d71_glue_tex.rs `tex2d_draw`).
fn gles_draw(c: &Case) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = u64::from(G_RT);
    (d.target_w, d.target_h) = (SIZE, SIZE);
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8;
    d.targets[0] = GlesDrawTarget { gpu: u64::from(G_RT), w: SIZE, h: SIZE, format: 0, out_shift: 0 };
    d.num_targets = 1;
    d.samples = 1;
    d.viewport = [0, 0, c.viewport as i32, c.viewport as i32];
    d.depth_range = [0.0, 1.0];
    (d.ds_persist, d.ds_id, d.depth_id, d.stencil_id) = (true, 1, 1, 1);
    (d.ds_w, d.ds_h) = (SIZE, SIZE);
    (d.color_write, d.color_mask) = (true, 0xf);
    (d.depth_func, d.depth_write) = (GLES_CMP_LESS, true);
    (d.stencil_func, d.stencil_back_func) = (GLES_CMP_ALWAYS, GLES_CMP_ALWAYS);
    (d.stencil_cmp_mask, d.stencil_back_cmp_mask) = (0xff, 0xff);
    (d.stencil_write_mask, d.stencil_back_write_mask) = (0xff, 0xff);
    d.line_width = 1.0;
    (d.do_clear, d.clear_rgba) = (true, c.clear);
    d.prim = GLES_PRIM_TRIANGLES;
    (d.index_count, d.instance_count) = (6, 1);
    /* the 24-byte puv vertex: pos4 +0 at location 0, uv2 +16 at location 1 */
    for (k, (comps, off)) in [(4u8, 0u32), (2, 16)].into_iter().take(c.arrays).enumerate() {
        let mut a = GlesAttrib::ZERO;
        (a.vi_reg, a.components, a.format) = (k as u8, comps, GLES_ATTRIBF_FLOAT32);
        (a.stride, a.offset, a.buffer_gpu) = (24, off, u64::from(G_VTX));
        a.buffer_bytes = 6 * 24u64;
        d.attribs[k] = a;
    }
    d.num_attribs = c.arrays as _;
    /* glue71 reads the binding's unit; the texture itself is texfill71's */
    let mut t = GlesTextureBind::ZERO;
    t.unit = 0;
    (t.format, t.type_, t.layers) = (GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, 1);
    t.base_gpu = u64::from(G_TEX);
    (t.width, t.height, t.stride_texels) = (c.tex.width, c.tex.height, c.tex.width);
    (t.mip_levels, t.content_gen) = (1, 1);
    d.textures[0] = t;
    d.num_textures = 1;
    d
}

fn frame(d: &GlesDraw) -> glue71::Frame71 {
    glue71::frame(d, glue71::DsPlace { gl_format: None, address: G_ZS, memory_format: 4, height_in_ub: 8 }).unwrap()
}

/// The clear quad (not drawn by these shapes: their clears are whole).
fn clear_quad(d: &GlesDraw) -> ClearQuad<'static> {
    ClearQuad { program: &progs().clear, attr: glue71::attrs(d, &[]).unwrap()[0], dummy_addr: G_VTX }
}

/// The draw's TMU table as the table gives it to glue71: unit 0's records
/// where backend71tex's arena places a job's first texture and sampler
/// (24 bytes at the first byte, 24 bytes behind them: Mesa's 32 and 8 byte
/// alignments), and the base level's size.
fn placed(filled: &texfill71::Filled71) -> V3dJob71Tmu {
    let (width, height) = backend71tex::base_size(filled);
    V3dJob71Tmu {
        unit: 0,
        tex_state: G_ARENA,
        sampler: G_ARENA + backend71tex::TEX_RECORD_BYTES,
        width,
        height,
        depth: 1,
        array_size: 1,
    }
}

/* ---- the two paths ---------------------------------------------------------------- */

/// The memory a job is built into, at the G_ addresses.
struct Mem {
    bcl: Vec<u8>,
    rcl: Vec<u8>,
    ind: Vec<u8>,
    arena: Vec<u8>,
}

impl Mem {
    fn new() -> Mem {
        Mem { bcl: vec![0; CL_SIZE], rcl: vec![0; CL_SIZE], ind: vec![0; CL_SIZE], arena: vec![0; ARENA_SIZE] }
    }

    fn builder(&mut self) -> CTexBuilder71<'_> {
        CTexBuilder71::new(
            (&mut self.bcl, G_BCL),
            (&mut self.rcl, G_RCL),
            (&mut self.ind, G_IND),
            (&mut self.arena, G_ARENA),
            backend71::PAGE_SIZE,
        )
    }
}

/// One assembled job, the same from both paths.
#[derive(Debug, PartialEq)]
struct Out {
    bcl: Vec<u8>,
    rcl: Vec<u8>,
    ind: Vec<u8>,
    arena: Vec<u8>,
    /// Per draw: the fragment and the vertex stage's TMU tables.
    tmus: Vec<(Vec<V3dJob71Tmu>, Vec<V3dJob71Tmu>)>,
    /// Per draw: the predicted fragment, vertex and coordinate streams.
    streams: Vec<[Vec<u32>; 3]>,
    layouts: Vec<backend71::DrawLayout71>,
    tile: (u32, u32),
    tile_list: (u32, u32),
    sizes: (u32, u32),
    /// The texture and the sampler records placed.
    records: (usize, usize),
}

fn out_of(b: &CTexBuilder71<'_>) -> Out {
    Out {
        bcl: b.list_bytes(List71::Bcl).to_vec(),
        rcl: b.list_bytes(List71::Rcl).to_vec(),
        ind: b.list_bytes(List71::Ind).to_vec(),
        arena: b.arena_written().to_vec(),
        tmus: vec![],
        streams: vec![],
        layouts: vec![],
        tile: (0, 0),
        tile_list: (0, 0),
        sizes: (0, 0),
        records: (0, 0),
    }
}

/// The bindings of a job's draws: the texture on unit 0 of every GL draw,
/// none for a clear quad; `lists` is `None`, the draws' lists are the
/// program's own.
fn bindings<'a>(clear: impl Iterator<Item = bool>, bind: &'a [Binding71<'a>]) -> Vec<DrawTex71<'a>> {
    clear.map(|c| if c { DrawTex71::default() } else { DrawTex71 { fs: bind, vs: &[], lists: None } }).collect()
}

/// The job through the lent forms: nothing on this path allocates but the
/// test's own bookkeeping.
fn lent(c: &Case) -> Vec<Out> {
    let d = gles_draw(c);
    let fr = frame(&d);
    let attrs = glue71::attrs_inline(&d, &[]).unwrap();
    let input = glue71::DrawInputs {
        program: c.program,
        attrs: attrs.list(),
        vs_words: &c.vs_words,
        fs_words: &c.fs_words,
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let filled = texfill71::fill(&c.tex, &c.sampler).unwrap_or_else(|e| panic!("texfill71: {e}"));
    let given = [placed(&filled)];
    let (o, tmu) =
        glue71::ops_textured_inline(&d, &fr, Some(&input), &glue71::TexInputs { fs: &given, vs: &[] }).unwrap();
    assert_eq!(o.len(), 2, "the fused clear, then the draw");
    assert_eq!((tmu.fs, tmu.vs.len()), (&given[..], 0), "the draw's TMU tables are the ones given");

    let mut slot = core::mem::MaybeUninit::uninit();
    let mut ops = [const { core::mem::MaybeUninit::<Op<'_>>::uninit() }; 2];
    let mut n = 0;
    for op in o.lend(&mut slot) {
        ops[n].write(op);
        n += 1;
    }
    // SAFETY: the first `n` slots were written just above.
    let ops: &[Op<'_>] = unsafe { core::slice::from_raw_parts(ops.as_ptr().cast::<Op<'_>>(), n) };

    let fb = fr.framebuffer(G_TILE);
    let quad = clear_quad(&d);
    let bind = [Binding71 { unit: 0, filled: &filled }];
    let mut views = [DrawView::new(); 2];
    let mut pool = [0u32; 64];
    let mut plans = [backend71::LentPlan71::empty(); 2];
    let mut layouts = [backend71::DrawLayout71::default(); 2];
    let mut tmus = [V3dJob71Tmu::default(); 2];
    let mut spans = [TmuSpan71::default(); 2];
    let mut tex_recs = [(0u32, filled.state); 2];
    let mut smp_recs = [(0u32, filled.sampler); 2];
    let mut out = vec![];
    let r = fill71::fill_each_textured(&fb, record71::BCM2712_D0, &History::NEW, &quad, ops, &[tmu], &mut views, |j| {
        let tex = bindings(j.draws.iter().map(|v| v.is_clear), &bind);
        let mut mem = Mem::new();
        let mut b = mem.builder();
        let mut lent = backend71::Lent71 { pool: &mut pool, plans: &mut plans, layouts: &mut layouts };
        let mut tl = TexLent71 { tmus: &mut tmus, spans: &mut spans, tex: &mut tex_recs, samplers: &mut smp_recs };
        let a = backend71tex::assemble_view_textured(&table(), &fb, j, &tex, &mut b, &mut lent, &mut tl)?;
        let n = a.built.draws;
        assert_eq!(n, j.draws.len());
        let mut o = out_of(&b);
        for i in 0..n {
            let sp = tl.spans[i];
            let fs = tl.tmus[sp.at..sp.at + sp.fs].to_vec();
            let vs = tl.tmus[sp.at + sp.fs..sp.at + sp.fs + sp.vs].to_vec();
            o.tmus.push((fs, vs));
            o.streams.push(lent.plans[i].streams.map(|s| s.of(&lent.pool[..a.plan.words]).to_vec()));
        }
        o.layouts = lent.layouts[..n].to_vec();
        o.tile = (a.built.tiling.tile_w, a.built.tiling.tile_h);
        o.tile_list = a.built.tile_list;
        o.sizes = (a.built.tile_alloc_size, a.built.tile_state_size);
        o.records = (a.plan.tex, a.plan.samplers);
        out.push(o);
        Ok(())
    });
    if let Err(e) = r {
        match e {
            fill71::FillEach::Refused(r) => panic!("the lent path refused: {r}"),
            fill71::FillEach::Full { op } => panic!("the lent path's scratch is full at op {op}"),
        }
    }
    out
}

/// The job through the owned host-test forms.
fn owned(c: &Case) -> Vec<Out> {
    let d = gles_draw(c);
    let fr = frame(&d);
    let attrs = glue71::attrs(&d, &[]).unwrap();
    let input = glue71::DrawInputs {
        program: c.program,
        attrs: &attrs,
        vs_words: &c.vs_words,
        fs_words: &c.fs_words,
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let filled = texfill71::fill(&c.tex, &c.sampler).unwrap_or_else(|e| panic!("texfill71: {e}"));
    let given = [placed(&filled)];
    let t = glue71::ops_textured(&d, &fr, Some(&input), &glue71::TexInputs { fs: &given, vs: &[] }).unwrap();
    let fb = fr.framebuffer(G_TILE);
    let jobs = fill71::fill_textured(&fb, record71::BCM2712_D0, &History::NEW, &clear_quad(&d), &t.ops, &t.tmu)
        .unwrap_or_else(|e| panic!("fill_textured refused: {e}"));
    let bind = [Binding71 { unit: 0, filled: &filled }];
    jobs.iter()
        .map(|job| {
            let tex = bindings(job.job.draws.iter().map(|fd| fd.is_clear), &bind);
            let mut mem = Mem::new();
            let mut b = mem.builder();
            let a = backend71tex::assemble_filled(&table(), &fb, &job.job, &tex, &mut b)
                .unwrap_or_else(|e| panic!("assemble_filled refused: {e}"));
            let mut o = out_of(&b);
            for p in &a.draws {
                o.tmus.push((p.fs_tmu.clone(), p.vs_tmu.clone()));
                o.streams.push(p.plan.streams.clone());
            }
            o.layouts = a.built.layouts.clone();
            o.tile = (a.built.tiling.tile_w, a.built.tiling.tile_h);
            o.tile_list = a.built.tile_list;
            o.sizes = (a.built.tile_alloc_size, a.built.tile_state_size);
            o.records = (a.records.tex.len(), a.records.samplers.len());
            o
        })
        .collect()
}

/* ---- the reference: the dump's TMU Config pairs (tests/v3d71_backend71_tex.rs) ---- */

struct TexRec {
    p0: u32,
    p1: u32,
    tex: [u32; 6],
    smp: [u32; 6],
}

struct TexDump {
    /// per job: the (P0, P1) pairs the fragment shaders' uniform streams hold
    jobs: Vec<Vec<TexRec>>,
    /// every `resource_0x...` buffer's start address
    resources: Vec<u32>,
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or_else(|e| panic!("{s}: {e}"))
}

/// texstate71.py's reading rule: the words of each fragment shader's uniform
/// stream, each pair (P0, P1) whose P0 is a 32-byte aligned address and P1 an
/// 8-byte aligned one, both with six dumped words behind them.
fn parse_texdump(shape: &str) -> TexDump {
    let text = read(&format!("tools/v3d/pi5/gl_{shape}.clif"));
    let mut jobs = Vec::new();
    let mut mem: BTreeMap<u32, u32> = BTreeMap::new();
    let mut fs: Vec<u32> = Vec::new();
    let mut unif: Vec<u32> = Vec::new();
    let mut resources: Vec<u32> = Vec::new();
    let mut addr: Option<u32> = None;
    let finish = |mem: &BTreeMap<u32, u32>, fs: &[u32], unif: &[u32]| -> Vec<TexRec> {
        let mut recs = Vec::new();
        for &f in fs {
            let end = unif.iter().copied().filter(|&a| a > f).min();
            let mut stream = Vec::new();
            let mut a = f;
            while let Some(w) = mem.get(&a) {
                if end.is_some_and(|e| a >= e) {
                    break;
                }
                stream.push(*w);
                a += 4;
            }
            for p in stream.windows(2) {
                let (ta, sa) = (p[0] & !0xf, p[1] & !0x7);
                let have = |b: u32| (0..6).all(|k| mem.contains_key(&(b + 4 * k)));
                if ta % 32 != 0 || !have(ta) || !have(sa) {
                    continue;
                }
                recs.push(TexRec {
                    p0: p[0],
                    p1: p[1],
                    tex: std::array::from_fn(|k| mem[&(ta + 4 * k as u32)]),
                    smp: std::array::from_fn(|k| mem[&(sa + 4 * k as u32)]),
                });
            }
        }
        recs
    };
    let mut resource = |name: &str| {
        if name.starts_with("resource_") {
            let base = hex(name.rsplit('_').next().unwrap());
            if !resources.contains(&base) {
                resources.push(base);
            }
        }
    };
    for raw in text.lines() {
        let Some(line) = raw.strip_prefix("MESA: info: ") else { continue };
        if line == "@wait_render_all_cores" {
            jobs.push(finish(&mem, &fs, &unif));
            mem.clear();
            fs.clear();
            unif.clear();
            continue;
        }
        if let Some(r) = line.strip_prefix("@format binary /* [") {
            let (name, off) = r.split_once('+').unwrap();
            let off = hex(off.split(']').next().unwrap());
            addr = Some(hex(name.rsplit('_').next().unwrap()) + off);
            resource(name);
            continue;
        }
        if let Some(r) = line.strip_prefix("@format blank ") {
            let r = &r[r.find('[').unwrap() + 1..r.find(']').unwrap()];
            let (name, range) = r.split_once('+').unwrap();
            let (lo, hi) = range.split_once("..").unwrap();
            let base = hex(name.rsplit('_').next().unwrap());
            for a in ((base + hex(lo)) & !3..=base + hex(hi)).step_by(4) {
                mem.entry(a).or_insert(0);
            }
            resource(name);
            addr = None;
            continue;
        }
        if line.starts_with('@') {
            addr = None;
            continue;
        }
        let t = line.trim();
        if let Some(a) = addr.as_mut() {
            if !t.is_empty() && t.split(' ').all(|w| w.len() == 10 && w.starts_with("0x")) {
                for w in t.split(' ') {
                    mem.insert(*a, hex(w));
                    *a += 4;
                }
                continue;
            }
        }
        for which in ["Fragment", "Vertex", "Coordinate"] {
            let key = format!("/* {which} Shader Uniforms Address: */ [");
            if let Some(i) = t.find(&key) {
                let r = &t[i + key.len()..];
                let v = &r[r.find("/* ").unwrap() + 3..];
                let a = hex(v.split(' ').next().unwrap());
                unif.push(a);
                if which == "Fragment" {
                    fs.push(a);
                }
            }
        }
    }
    TexDump { jobs, resources }
}

/// (name, start, size) of every field of the 7.1 Texture Shader State, from
/// the vendored packet XML.
fn tex_fields() -> Vec<(String, u32, u32)> {
    let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
    let open = "<struct name=\"Texture Shader State\" min_ver=\"71\">";
    let s = xml.find(open).expect("7.1 Texture Shader State");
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

fn wbits(words: &[u32; 6], start: u32, size: u32) -> u64 {
    let mut v = 0u64;
    for b in 0..size {
        let bit = start + b;
        v |= u64::from(words[(bit / 32) as usize] >> (bit % 32) & 1) << b;
    }
    v
}

fn le_words<const N: usize>(b: &[u8]) -> [u32; N] {
    core::array::from_fn(|i| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))
}

/// The job's sampled texture against the dump's, as
/// tests/v3d71_backend71_tex.rs `tex_cmp`; every difference is a failure
/// (that test's allow list has no texture entry).
fn mesa_cmp(w: &str, c: &Case, o: &Out, m: &TexRec, resources: &[u32], fields: &[(String, u32, u32)]) {
    let draw = o.tmus.iter().position(|t| !t.0.is_empty()).unwrap_or_else(|| panic!("{w}: a textured draw"));
    let t = o.tmus[draw].0[0];
    let list = c.program.fs_uniforms;
    let word = |contents: u32| {
        let i = list.iter().position(|u| u.contents == contents && u.data >> 24 == t.unit).unwrap();
        let at = (o.layouts[draw].fs_uniforms - G_IND) as usize + 4 * i;
        le_words::<1>(&o.ind[at..at + 4])[0]
    };
    let (p0, p1) = (word(texuni71::TMU_CONFIG_P0), word(texuni71::TMU_CONFIG_P1));
    let rec = |addr: u32| -> [u32; 6] { le_words(&o.arena[(addr - G_ARENA) as usize..][..24]) };
    let (tex, smp) = (rec(t.tex_state), rec(t.sampler));

    // the words address our records, at Mesa's alignments
    assert_eq!(p0 & !0xf, t.tex_state, "{w}: P0's address is the texture record's");
    assert_eq!(p1 & !0x7, t.sampler, "{w}: P1's address is the sampler record's");
    assert_eq!(t.tex_state % texuni71::TEX_STATE_ALIGN, 0, "{w}: the texture record's alignment");
    assert_eq!(t.sampler % texuni71::SAMPLER_STATE_ALIGN, 0, "{w}: the sampler record's alignment");
    assert_eq!(p0 & 0xf, m.p0 & 0xf, "{w}: TMU Config Parameter 0's fields");
    assert_eq!(p1 & 0x7, m.p1 & 0x7, "{w}: TMU Config Parameter 1's fields");

    let ref_base = (wbits(&m.tex, 0, 32) as u32) & !63;
    let ref_bo = resources.iter().copied().filter(|r| *r <= ref_base).max().unwrap();
    for (name, start, size) in fields {
        let (x, y) = (wbits(&tex, *start, *size), wbits(&m.tex, *start, *size));
        let (x, y) = match name.as_str() {
            // the address without the flag bits it shares its low 6 bits with
            "Texture base pointer" => ((x & !63) - u64::from(G_TEX), (y & !63) - u64::from(ref_bo)),
            "texture_base pointer_Cr" | "texture base pointer Cb" => {
                ((x << 6) - u64::from(G_TEX), (y << 6) - u64::from(ref_bo))
            }
            _ => (x, y),
        };
        assert_eq!(x, y, "{w}: TEXTURE_SHADER_STATE {name}");
    }
    assert_eq!(smp, m.smp, "{w}: the SAMPLER_STATE record");
}

/* ---- the tests ------------------------------------------------------------------------ */

#[test]
fn the_lent_path_writes_the_owned_paths_bytes_and_mesas_texture_words() {
    let fields = tex_fields();
    assert!(fields.len() > 20, "the 7.1 Texture Shader State's fields: {}", fields.len());
    for name in SHAPES {
        let cases = shape(name);
        let dump = parse_texdump(name);
        assert_eq!(dump.jobs.len(), cases.len(), "gl_{name}: the reference's jobs");
        for (k, c) in cases.iter().enumerate() {
            let w = format!("gl_{name} job {k}");
            let (l, o) = (lent(c), owned(c));
            assert_eq!((l.len(), o.len()), (1, 1), "{w}: one job, the clear fused");
            let (l, o) = (&l[0], &o[0]);
            for (what, a, b) in [
                ("the binning list", &l.bcl, &o.bcl),
                ("the render list", &l.rcl, &o.rcl),
                ("the indirect buffer", &l.ind, &o.ind),
                ("the record arena", &l.arena, &o.arena),
            ] {
                assert!(!a.is_empty(), "{w}: {what} is written");
                assert!(a == b, "{w}: {what} differs between the lent and the owned path");
            }
            assert_eq!(l, o, "{w}: the tables, streams, layouts and sizes");
            assert_eq!(l.tmus.len(), 1, "{w}: the GL draw alone");
            let filled = texfill71::fill(&c.tex, &c.sampler).unwrap();
            assert_eq!(
                l.tmus[0],
                (vec![placed(&filled)], vec![]),
                "{w}: the TMU table the assembly placed is the one glue71 and fill71 were given"
            );
            assert_eq!(l.records, (1, 1), "{w}: one texture and one sampler record");
            assert_eq!(dump.jobs[k].len(), 1, "{w}: the reference samples one texture");
            mesa_cmp(&w, c, l, &dump.jobs[k][0], &dump.resources, &fields);
        }
    }
}

#[test]
fn the_lent_forms_name_their_refusals() {
    let c = &shape("tex2d")[0];
    let d = gles_draw(c);
    let fr = frame(&d);
    let attrs = glue71::attrs_inline(&d, &[]).unwrap();
    let input = glue71::DrawInputs {
        program: c.program,
        attrs: attrs.list(),
        vs_words: &[],
        fs_words: &[],
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let filled = texfill71::fill(&c.tex, &c.sampler).unwrap();
    let given = [placed(&filled)];
    let named = |e: fill71::Refusal, module: &str, reasons: &[&str]| {
        assert_eq!(e.module, module, "{}", e.reason);
        assert!(reasons.contains(&e.reason.as_str()), "{}", e.reason);
    };

    /* glue71: no table, or one for another unit */
    let glue = |fs: &[V3dJob71Tmu]| {
        glue71::ops_textured_inline(&d, &fr, Some(&input), &glue71::TexInputs { fs, vs: &[] }).map(|_| ())
    };
    named(glue(&[]).unwrap_err(), "glue71", &glue71::GLUE71_TEX_REFUSALS);
    named(glue(&[V3dJob71Tmu { unit: 1, ..given[0] }]).unwrap_err(), "glue71", &glue71::GLUE71_TEX_REFUSALS);
    /* without the tables the draw is ops_inline's refusal still */
    named(glue71::ops_inline(&d, &fr, Some(&input)).unwrap_err(), "glue71", &[glue71::GLUE71_REFUSALS[3]]);

    /* fill71: the table count, a unit twice, v3d_job71's address rule */
    let ops: Vec<Op<'_>> =
        glue71::ops_textured(&d, &fr, Some(&input), &glue71::TexInputs { fs: &given, vs: &[] }).unwrap().ops;
    let fb = fr.framebuffer(G_TILE);
    let quad = clear_quad(&d);
    let fill = |tmu: &[fill71::DrawTmu<'_>]| {
        let mut views = [DrawView::new(); 2];
        let mut handed = 0;
        let r =
            fill71::fill_each_textured(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops, tmu, &mut views, |_| {
                handed += 1;
                Ok(())
            });
        match r {
            Ok(()) => Ok(handed),
            Err(fill71::FillEach::Refused(r)) => Err(r),
            Err(fill71::FillEach::Full { op }) => panic!("full at op {op}"),
        }
    };
    let one = fill71::DrawTmu { fs: &given, vs: &[] };
    assert_eq!(fill(&[one]).unwrap(), 1, "the textured draw fills into one job");
    named(fill(&[]).unwrap_err(), "fill71", &fill71::FILL71_TEX_REFUSALS);
    named(fill(&[one, one]).unwrap_err(), "fill71", &fill71::FILL71_TEX_REFUSALS);
    let twice = [given[0], given[0]];
    named(fill(&[fill71::DrawTmu { fs: &twice, vs: &[] }]).unwrap_err(), "fill71", &fill71::FILL71_TEX_REFUSALS);
    let bad = [V3dJob71Tmu { sampler: given[0].sampler | 4, ..given[0] }];
    named(fill(&[fill71::DrawTmu { fs: &bad, vs: &[] }]).unwrap_err(), "fill71", &fill71::FILL71_TEX_REFUSALS);

    /* backend71tex: one entry of bindings per draw of the job */
    let mut views = [DrawView::new(); 2];
    let mut seen = None;
    fill71::fill_each_textured(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops, &[one], &mut views, |j| {
        let mut mem = Mem::new();
        let mut b = mem.builder();
        let (mut pool, mut plans) = ([0u32; 64], [backend71::LentPlan71::empty(); 2]);
        let mut layouts = [backend71::DrawLayout71::default(); 2];
        let (mut tmus, mut spans) = ([V3dJob71Tmu::default(); 2], [TmuSpan71::default(); 2]);
        let (mut tex_recs, mut smp_recs) = ([(0u32, filled.state); 2], [(0u32, filled.sampler); 2]);
        let mut lent = backend71::Lent71 { pool: &mut pool, plans: &mut plans, layouts: &mut layouts };
        let mut tl = TexLent71 { tmus: &mut tmus, spans: &mut spans, tex: &mut tex_recs, samplers: &mut smp_recs };
        seen = Some(backend71tex::assemble_view_textured(&table(), &fb, j, &[], &mut b, &mut lent, &mut tl));
        Ok(())
    })
    .unwrap_or_else(|_| panic!("the fill"));
    named(seen.unwrap().unwrap_err(), "backend71tex", &[backend71tex::REF_BINDINGS]);
}
