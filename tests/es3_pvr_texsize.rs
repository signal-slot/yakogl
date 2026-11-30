// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `textureSize` on the PowerVR's online compiler (dEQP-GLES3
//! shaders.texture_functions.texturesize, 38 cases): every sampler kind --
//! 2D, cube, 2D array and 3D, float, integer and shadow -- in the vertex and
//! the fragment stage, with the TPU's own cube, array and volume on and
//! off, run in the byte model over the descriptor words
//! `pvr::backend::texture_descriptor` writes for the bind the draw makes for
//! that program (the stacked image, or the twiddled copy the record asks
//! for): at levels 0 to 7 of a 100x31x18 texture, and at each row of dEQP's
//! own table (`TextureSizeCase::iterate`, es3fShaderTextureFunctionTests.cpp:
//! six sizes from 1x2x1 to 128x64x32 at the levels it checks). The expected
//! size is GLSL ES 3.00 8.8's: each dimension halved `lod` times and at
//! least 1, the layer count of an array unshifted. A program that reads a
//! copy's word says so in the record (`native_cube` bits 0, 1, 2), so the
//! draw binds that copy; a stacked one says nothing. No program samples.
//!
//! dEQP's three "with lod base" rows set `GL_TEXTURE_BASE_LEVEL` 1 and
//! expect level `lod + 1`'s size. A 2D texture's base level is the
//! descriptor's (tests/pvr_texsize_base_level.rs). A cube or 2D array
//! sampled without a mipmap filter gets the one-level native copy, which
//! holds the base level and is described at its extent: `mod base_level`
//! below draws through the GL API (feature `host-test`) at base levels 1
//! and 2, checks the copy's texels and sizes it in the byte model.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_texsize
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::{
    GlesTextureBind, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
    GLES_TEXTYPE_3D, GLES_TEXTYPE_3D_TWIDDLED, GLES_TEXTYPE_CUBE, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
    GLES_WRAP_CLAMP_TO_EDGE,
};
use yakogl::shaderc::online::powervr::chain::{compile_fragment, compile_vertex};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::SHC_UNIFORM_NO_BLOCK;

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets,
/// and the switches are process-wide: one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The three switches set for the closure, and back at their defaults
/// after it, panic or not.
fn with_native<T>(cube: bool, array: bool, vol: bool, f: impl FnOnce() -> T) -> T {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_cube(yakogl::shaderc::PVR_NATIVE_CUBE_DEFAULT);
            yakogl::shaderc::pvr_set_native_array(yakogl::shaderc::PVR_NATIVE_ARRAY_DEFAULT);
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
        }
    }
    let _off = Off;
    yakogl::shaderc::pvr_set_native_cube(i32::from(cube));
    yakogl::shaderc::pvr_set_native_array(i32::from(array));
    yakogl::shaderc::pvr_set_native_3d(i32::from(vol));
    f()
}

/// A texture's level-0 extent: `w x h`, `n` layers or slices (a cube's
/// faces are `w x w`), and how the bind describes its chain: `levels`
/// levels, filtered through them (`mip`, dEQP's cases filter NEAREST over
/// `lod + 1` levels) or not.
#[derive(Clone, Copy)]
struct Size {
    w: u32,
    h: u32,
    n: u32,
    levels: u8,
    mip: bool,
}

/// The texture of the all-levels sweep: 100x31, 18 layers or slices,
/// seven levels (100 -> 1), a mipmap filter so the stacked binds describe
/// the chain.
const SWEEP: Size = Size { w: 100, h: 31, n: 18, levels: 7, mip: true };

/// The slice grid the GL core tiles an `n`-slice 3D texture in (texture.rs
/// grid_cols_for: the smallest c with c * c >= depth; rows ceil(n / c)),
/// which the compiler recomputes from the layer count (`vol_grid`).
fn grid(n: u32) -> (u32, u32) {
    let cols = (1..).find(|c| c * c >= n).unwrap();
    (cols, n.div_ceil(cols))
}

/// A bind of kind `type_`, the image `w x h` as the backend is told it.
fn bind(type_: u8, w: u32, h: u32, layers: u16, sz: Size) -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_,
        layers,
        base_gpu: 0x80_0000_9000,
        width: w,
        height: h,
        stride_texels: w,
        bytes: w * h * 4 * u32::from(layers.max(1)),
        linear_filter: u8::from(sz.mip),
        min_linear: u8::from(sz.mip),
        mip_filter: u8::from(sz.mip),
        mip_levels: sz.levels,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_r: GLES_WRAP_CLAMP_TO_EDGE,
        ..GlesTextureBind::ZERO
    }
}

/// A sampler dimension: its GLSL sampler kinds, the lanes `textureSize`
/// gives, the bind the draw makes with the switch off (the stacked image,
/// draw.rs: width times the grid's columns, height times its rows or the
/// layer count) and on (the twiddled copy, one face's, layer's or the
/// volume's extent), the record bit the copy needs, and whether the third
/// lane halves with the level (a volume's depth) or not (an array's count).
struct Dim {
    kinds: &'static [&'static str],
    lanes: usize,
    stacked: GlesTextureBind,
    native: Option<(GlesTextureBind, u8)>,
    depth_halves: bool,
}

fn dims(sz: Size) -> [Dim; 4] {
    let Size { w, h, n, .. } = sz;
    let (cols, rows) = grid(n);
    [
        Dim {
            kinds: &["sampler2D", "isampler2D", "usampler2D", "sampler2DShadow"],
            lanes: 2,
            stacked: bind(GLES_TEXTYPE_2D, w, h, 0, sz),
            native: None,
            depth_halves: false,
        },
        Dim {
            kinds: &["samplerCube", "isamplerCube", "usamplerCube", "samplerCubeShadow"],
            lanes: 2,
            /* a cube's faces are w x w, six of them one above the other */
            stacked: bind(GLES_TEXTYPE_CUBE, w, w * 6, 6, sz),
            native: Some((bind(GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, w, w, 6, sz), 1)),
            depth_halves: false,
        },
        Dim {
            kinds: &["sampler2DArray", "isampler2DArray", "usampler2DArray", "sampler2DArrayShadow"],
            lanes: 3,
            stacked: bind(GLES_TEXTYPE_2D_ARRAY, w, h * n, n as u16, sz),
            native: Some((bind(GLES_TEXTYPE_2D_ARRAY_TWIDDLED, w, h, n as u16, sz), 2)),
            depth_halves: false,
        },
        Dim {
            kinds: &["sampler3D", "isampler3D", "usampler3D"],
            lanes: 3,
            stacked: bind(GLES_TEXTYPE_3D, w * cols, h * rows, n as u16, sz),
            native: Some((bind(GLES_TEXTYPE_3D_TWIDDLED, w, h, n as u16, sz), 4)),
            depth_halves: true,
        },
    ]
}

/// GLSL ES 3.00 8.8: the size at level `lod`.
fn expected(d: &Dim, sz: Size, lod: u32) -> Vec<u32> {
    let at = |x: u32| (x >> lod).max(1);
    let face = d.kinds[0].contains("Cube");
    let mut v = vec![at(sz.w), at(if face { sz.w } else { sz.h })];
    if d.lanes == 3 {
        v.push(if d.depth_halves { at(sz.n) } else { sz.n });
    }
    v
}

/// The shader of one case: `s` of the kind, the size at the uniform level
/// `il`. A vertex shader writes the lanes to `v` as they are (read back
/// exactly as float bits); a fragment shader writes one lane `c` as its
/// low and high byte, exact through an RGBA8 pixel, or, for `None`, every
/// lane as one byte (a size below 256, as all of dEQP's are).
fn source(stage: Stage, kind: &str, lanes: usize, c: Option<char>) -> String {
    let head = "#version 300 es\nprecision highp float;\nprecision highp int;\n";
    let decl = format!("uniform highp {kind} s;\nuniform int il;\n");
    let (ivec, pad) = if lanes == 3 { ("ivec3", "vec3(t), 255.0") } else { ("ivec2", "vec2(t), 0.0, 255.0") };
    match (stage, c) {
        (Stage::Vertex, _) => {
            let pad = if lanes == 3 { "vec3(t), 0.0" } else { "vec2(t), 0.0, 0.0" };
            format!(
                "{head}{decl}in vec4 a;\nout vec4 v;\nvoid main() {{ gl_Position = a; {ivec} t = textureSize(s, il); v = vec4({pad}); }}\n"
            )
        }
        (_, Some(c)) => format!(
            "{head}{decl}out vec4 o;\nvoid main() {{ int q = textureSize(s, il).{c}; int hi = q / 256; \
             o = vec4(float(q - hi * 256), float(hi), 0.0, 1.0) / 255.0; }}\n"
        ),
        (_, None) => {
            format!(
                "{head}{decl}out vec4 o;\nvoid main() {{ {ivec} t = textureSize(s, il); o = vec4({pad}) / 255.0; }}\n"
            )
        }
    }
}

/// Does the program sample (an `smp` anywhere)?
fn samples(image: &[u8]) -> bool {
    let mut off = 0usize;
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            if ops_for(r, ph).any(|o| o.name == "smp") {
                return true;
            }
        }
        off += g.total;
    }
    false
}

/// One program through the chain and the byte model over descriptor
/// `desc` of the one sampler `s`, at level `lod`, the stacked layer count
/// `layers` in the hidden uniform when the program has it: (the record's
/// `native_cube`, whether it samples, the output dwords -- a fragment
/// program's pixel at 0, a vertex program's outputs by dword).
fn run(
    stage: Stage,
    src: &str,
    desc: &[u32],
    lod: u32,
    layers: u32,
) -> (u8, bool, std::collections::BTreeMap<u32, u32>) {
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, stage, text).unwrap_or_else(|e| panic!("front end: {}\n{src}", e.msg));
        let rec = if stage == Stage::Fragment {
            compile_fragment(&l.module, &l.reflection, a)
        } else {
            compile_vertex(&l.module, &l.reflection, a)
        }
        .unwrap_or_else(|e| panic!("refused: {e:?}\n{src}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name_of = |n: &[core::ffi::c_char]| -> String {
            n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
        };
        let samplers = rows.iter().filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK).count();
        assert_eq!(samplers, 1, "the one sampler keeps its row: {src}");
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        /* the shared file as the driver fills it: the sampler's descriptor,
         * then the uniform block by name */
        inp.shared[..desc.len()].copy_from_slice(desc);
        let base = desc.len();
        for u in rows.iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK) {
            let value = match name_of(&u.name).as_str() {
                "il" => lod,
                "pvr_layers_s" => (layers as f32).to_bits(),
                _ => 0,
            };
            for k in 0..u.dwords as usize {
                inp.shared[base + u.dword_off as usize + k] = value;
            }
        }
        let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the byte model: {e}\n{src}"));
        (rec.native_cube, samples(&image), out)
    })
    .unwrap()
}

/// `textureSize` of program `kind` over `desc` at `lod` in `stage`: the
/// lanes, and the record's flag. A fragment program per lane when `wide`
/// (two bytes a lane), else one program for every lane (a byte each).
fn size_of(stage: Stage, kind: &str, lanes: usize, desc: &[u32], lod: u32, layers: u32, wide: bool) -> (Vec<u32>, u8) {
    match stage {
        Stage::Vertex => {
            let src = source(stage, kind, lanes, None);
            let (flag, smp, out) = run(stage, &src, desc, lod, layers);
            assert!(!smp, "{kind}: textureSize samples nothing");
            /* gl_Position is outputs 0..3; v follows */
            ((4..4 + lanes as u32).map(|k| f32::from_bits(*out.get(&k).expect("an output")) as u32).collect(), flag)
        }
        _ if wide => {
            let mut v = Vec::new();
            let mut flag = 0;
            for c in "xyz".chars().take(lanes) {
                let src = source(stage, kind, lanes, Some(c));
                let (f, smp, out) = run(stage, &src, desc, lod, layers);
                assert!(!smp, "{kind}: textureSize samples nothing");
                let px = *out.get(&0).expect("a pixel");
                v.push((px & 0xff) + ((px >> 8) & 0xff) * 256);
                flag = f;
            }
            (v, flag)
        }
        _ => {
            let src = source(stage, kind, lanes, None);
            let (flag, smp, out) = run(stage, &src, desc, lod, layers);
            assert!(!smp, "{kind}: textureSize samples nothing");
            let px = *out.get(&0).expect("a pixel");
            ((0..lanes as u32).map(|k| (px >> (8 * k)) & 0xff).collect(), flag)
        }
    }
}

/// Every kind of `sz` at `lod` in `stage`, the switches all on or all off:
/// the size is GLSL's and the record asks for the copy it read, or nothing.
fn check_at(stage: Stage, native: bool, sz: Size, lod: u32, wide: bool) {
    for d in dims(sz) {
        let (bind, want_flag) = match (&d.native, native) {
            (Some((b, flag)), true) => (b, *flag),
            _ => (&d.stacked, 0),
        };
        let desc = yakogl::pvr::backend::texture_descriptor(bind);
        for kind in d.kinds {
            let (got, flag) =
                with_native(native, native, native, || size_of(stage, kind, d.lanes, &desc, lod, sz.n, wide));
            assert_eq!(
                got,
                expected(&d, sz, lod),
                "{stage:?} {kind} native {native}: textureSize(s, {lod}) of {}x{}x{}",
                sz.w,
                sz.h,
                sz.n
            );
            assert_eq!(flag, want_flag, "{stage:?} {kind} native {native}: the record's copy bits");
        }
    }
}

fn check(stage: Stage, native: bool) {
    for lod in 0..8u32 {
        check_at(stage, native, SWEEP, lod, true);
    }
}

/// With every switch off: the stacked image's word, the whole stack's
/// height divided by the face, layer or row count (at least 1: a 100-high
/// face at level 7 is 4 stacked rows, not 0), a volume's slice grid, each
/// dimension halved by the level (the slice count too).
#[test]
fn the_fragment_stage_sizes_every_stacked_kind_at_every_level() {
    check(Stage::Fragment, false);
}

#[test]
fn the_vertex_stage_sizes_every_stacked_kind_at_every_level() {
    check(Stage::Vertex, false);
}

/// With the TPU's own cube, array and volume on: the copy's word (one
/// face's or layer's size, the depth field), and the record asks for the
/// copy (bits 0, 1, 2) although nothing samples; a 2D sampler is unchanged.
#[test]
fn the_fragment_stage_sizes_every_native_kind_at_every_level() {
    check(Stage::Fragment, true);
}

#[test]
fn the_vertex_stage_sizes_every_native_kind_at_every_level() {
    check(Stage::Vertex, true);
}

/// dEQP's table (`TextureSizeCase::iterate`), the rows with base level 0:
/// (width, height, depth or layers, lod, the expected size). The expected
/// column is dEQP's, so the rule the sweep tests use is shown to be its;
/// a cube's rows are the square sizes only, a 2D or array row whose level
/// has no texel in either dimension is skipped, as dEQP skips them.
const DEQP_TABLE: [([u32; 3], u32, [u32; 3]); 33] = [
    ([1, 2, 1], 1, [1, 1, 1]),
    ([1, 2, 1], 0, [1, 2, 1]),
    ([1, 3, 2], 0, [1, 3, 2]),
    ([1, 3, 2], 1, [1, 1, 1]),
    ([100, 31, 18], 0, [100, 31, 18]),
    ([100, 31, 18], 1, [50, 15, 9]),
    ([100, 31, 18], 2, [25, 7, 4]),
    ([100, 31, 18], 3, [12, 3, 2]),
    ([100, 31, 18], 4, [6, 1, 1]),
    ([100, 31, 18], 5, [3, 1, 1]),
    ([100, 31, 18], 6, [1, 1, 1]),
    ([100, 128, 32], 0, [100, 128, 32]),
    ([100, 128, 32], 1, [50, 64, 16]),
    ([100, 128, 32], 2, [25, 32, 8]),
    ([100, 128, 32], 3, [12, 16, 4]),
    ([100, 128, 32], 4, [6, 8, 2]),
    ([100, 128, 32], 5, [3, 4, 1]),
    ([100, 128, 32], 6, [1, 2, 1]),
    ([100, 128, 32], 7, [1, 1, 1]),
    ([128, 64, 32], 0, [128, 64, 32]),
    ([128, 64, 32], 1, [64, 32, 16]),
    ([128, 64, 32], 2, [32, 16, 8]),
    ([128, 64, 32], 3, [16, 8, 4]),
    ([128, 64, 32], 4, [8, 4, 2]),
    ([128, 64, 32], 5, [4, 2, 1]),
    ([128, 64, 32], 6, [2, 1, 1]),
    ([128, 64, 32], 7, [1, 1, 1]),
    ([1, 1, 1], 0, [1, 1, 1]),
    ([64, 64, 64], 0, [64, 64, 64]),
    ([64, 64, 64], 1, [32, 32, 32]),
    ([64, 64, 64], 2, [16, 16, 16]),
    ([64, 64, 64], 3, [8, 8, 8]),
    ([64, 64, 64], 4, [4, 4, 4]),
];

/// Each row of dEQP's table, as dEQP binds it (NEAREST, `lod + 1` levels),
/// in both stages with the switches off and on: the answer is dEQP's
/// expected size (an array's third lane its layer count), through one
/// fragment program per kind (every lane a byte: no dEQP size reaches 256).
fn deqp_rows(stage: Stage, native: bool) {
    for ([w, h, n], lod, want) in DEQP_TABLE {
        let sz = Size { w, h, n, levels: (lod + 1) as u8, mip: false };
        let at = |x: u32| (x >> lod).max(1);
        assert_eq!([at(w), at(h), at(n)], want, "the rule is dEQP's expected column for {w}x{h}x{n} at {lod}");
        let square = w == h;
        let valid_2d = (w >> lod) != 0 || (h >> lod) != 0;
        for d in dims(sz) {
            let cube = d.kinds[0].contains("Cube");
            if (cube && !square) || (!cube && !d.depth_halves && !valid_2d) {
                continue;
            }
            let (bind, want_flag) = match (&d.native, native) {
                (Some((b, flag)), true) => (b, *flag),
                _ => (&d.stacked, 0),
            };
            let desc = yakogl::pvr::backend::texture_descriptor(bind);
            for kind in d.kinds {
                let (got, flag) =
                    with_native(native, native, native, || size_of(stage, kind, d.lanes, &desc, lod, n, false));
                let mut exp = vec![want[0], if cube { want[0] } else { want[1] }];
                if d.lanes == 3 {
                    exp.push(if d.depth_halves { want[2] } else { n });
                }
                assert_eq!(got, exp, "{stage:?} {kind} native {native}: textureSize(s, {lod}) of {w}x{h}x{n}");
                assert_eq!(flag, want_flag, "{stage:?} {kind} native {native}: the record's copy bits");
            }
        }
    }
}

#[test]
fn deqps_table_in_the_fragment_stage_stacked() {
    deqp_rows(Stage::Fragment, false);
}

#[test]
fn deqps_table_in_the_fragment_stage_native() {
    deqp_rows(Stage::Fragment, true);
}

#[test]
fn deqps_table_in_the_vertex_stage_stacked() {
    deqp_rows(Stage::Vertex, false);
}

#[test]
fn deqps_table_in_the_vertex_stage_native() {
    deqp_rows(Stage::Vertex, true);
}

/// A native cube that is also sampled: one program, the sample's `smp` and
/// the size from the same TEXTYPE_CUBE word (one face's extent, not a
/// sixth of it): the record asks for the copy once (bit 0).
#[test]
fn a_sampled_native_cube_sizes_one_face() {
    let src = "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp samplerCube s;\n\
               uniform int il;\nuniform vec3 c;\nout vec4 o;\nvoid main() { int q = textureSize(s, il).y; int hi = q / 256; \
               o = vec4(float(q - hi * 256), float(hi), 0.0, 1.0) / 255.0 + 0.0 * texture(s, c); }\n";
    let desc =
        yakogl::pvr::backend::texture_descriptor(&bind(GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, SWEEP.w, SWEEP.w, 6, SWEEP));
    for lod in [0u32, 3] {
        let (flag, smp, out) = with_native(true, false, false, || run(Stage::Fragment, src, &desc, lod, 6));
        assert!(smp, "the cube is sampled");
        assert_eq!(flag, 1, "the copy, once");
        let px = *out.get(&0).expect("a pixel");
        assert_eq!((px & 0xff) + ((px >> 8) & 0xff) * 256, (SWEEP.w >> lod).max(1), "the face's height at level {lod}");
    }
}

/// dEQP's "lod base" rows on a cube and a 2D array, through the GL API: a
/// texture at GL_TEXTURE_BASE_LEVEL 1 or 2 sampled without a mipmap filter
/// gets the one-level native copy (`gl::native_cube::copy`,
/// `gl::native_array::copy`, `single`), and that copy is the BASE level's,
/// not level 0's (ES 3.0.6 3.8.10: a sampler without a mipmap filter reads
/// level_base; GLSL ES 3.00 8.8: `textureSize(s, lod)` is level
/// `level_base + lod`'s size). On the AM62P the 10 cube and 10 2D-array
/// shaders.texture_functions.texturesize "lod base" cases (dEQP
/// `TextureSizeCase`: `lod + lodBase + 1` levels, NEAREST, base 1) got
/// "Got unexpected texture size": the copy was level 0 and the bind stated
/// level 0's extent.
///
/// A stand-in back end with the PowerVR's layout fields (all zero, as
/// tests/pvr_texsize_base_level.rs) keeps the draw's bind; the bind's
/// descriptor (`pvr::backend::texture_descriptor`) is run in the byte model
/// for every sampler kind in both stages, and the copy's texels (the host's
/// GPU address is its CPU pointer) are the base level's, in the TPU's
/// twiddled order. 2D and 3D textures are not here: a 2D texture's base
/// level is the descriptor's (tests/pvr_texsize_base_level.rs), and the
/// native volume's copy has its own view (`gl::native_vol`).
#[cfg(feature = "host-test")]
mod base_level {
    use super::{size_of, COMPILING};
    use core::ffi::{c_char, c_void};
    use std::ffi::CString;
    use std::sync::Mutex;
    use yakogl::backend::{
        GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
        GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
    };
    use yakogl::gl::consts::*;
    use yakogl::gl::draw::*;
    use yakogl::gl::program::*;
    use yakogl::gl::shader::*;
    use yakogl::gl::state::*;
    use yakogl::gl::texture::*;
    use yakogl::gl::types::*;
    use yakogl::gl::vertex::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
    use yakogl::pvr::backend::texture_descriptor;
    use yakogl::shaderc::online::sema::Stage;

    /* ---- the stand-in back end: it keeps the first texture bind of the last draw */

    struct Seen(Option<GlesTextureBind>);
    // SAFETY: the bind's `cpu` pointer is only carried, never dereferenced
    // through SEEN; the cases are serialised by COMPILING.
    unsafe impl Send for Seen {}
    static SEEN: Mutex<Seen> = Mutex::new(Seen(None));

    unsafe extern "C" fn b_init() -> i32 {
        0
    }
    unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
        0x1000_0000
    }
    unsafe extern "C" fn b_ok() -> i32 {
        0
    }
    unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
        // SAFETY: the core passes a live job.
        let d = unsafe { &*d };
        assert!(d.num_textures >= 1, "the program samples one texture");
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(d.textures[0]);
        0
    }

    /* Every field not named here is zero, as in pvr::backend's own table
     * for the layout fields, so a field another change adds needs no edit
     * here (CLAUDE.md, "Two green pull requests, red main"). */
    static BACKEND: YakoglBackend = {
        // SAFETY: YakoglBackend is a pointer, Options of fn pointers, bools
        // and integers, for which all-zero is a valid value.
        let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
        b.name = c"es3-pvr-texsize-base".as_ptr() as *const c_char;
        b.init = Some(b_init);
        b.draw = Some(b_draw);
        b.flush = Some(b_ok);
        b.finish = Some(b_ok);
        b.heap_base = Some(b_heap_base);
        b.max_instance_divisor = 1;
        b
    };

    unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: `out` is the core's.
        unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
        0
    }
    unsafe extern "C" fn o_gpu_free(_m: *mut OsalGpuMem) -> i32 {
        0
    }
    unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

    static OSAL: OsalOps = {
        // SAFETY: OsalOps is Options of fn pointers, for which all-zero is None.
        let mut o: OsalOps = unsafe { core::mem::zeroed() };
        o.gpu_alloc = Some(o_gpu_alloc);
        o.gpu_free = Some(o_gpu_free);
        o.cache_flush = Some(o_cache);
        o.cache_invd = Some(o_cache);
        o
    };

    /// One case at a time, with the native cube and array on (their
    /// defaults, which the GL program and the byte-model programs compile
    /// with): the context, the compiler's arena and its switches are
    /// process-wide, shared with the descriptor-only tests above.
    fn on_fresh_context(case: impl Fn()) {
        let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
        yakogl::shaderc::pvr_set_native_cube(1);
        yakogl::shaderc::pvr_set_native_array(1);
        yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
        // SAFETY: the guard serialises the cases; the tables are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let c = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        yakogl::shaderc::pvr_set_native_cube(yakogl::shaderc::PVR_NATIVE_CUBE_DEFAULT);
        yakogl::shaderc::pvr_set_native_array(yakogl::shaderc::PVR_NATIVE_ARRAY_DEFAULT);
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    }

    fn no_error(what: &str) {
        // SAFETY: a plain GL call.
        let e = unsafe { glGetError() };
        assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
    }

    fn shader(ty: GLenum, text: &str) -> GLuint {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text:?} did not compile");
            s
        }
    }

    const VS: &str =
        "#version 300 es\nin vec4 p;\nout vec2 v;\nvoid main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }\n";

    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

    /// One quad whose program samples `kind` (`coord` its coordinate) and
    /// sizes it, over texture unit 0: the bind the draw handed the back end.
    fn draw_bind(kind: &str, coord: &str) -> GlesTextureBind {
        let fs = format!(
            "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {kind} s;\n\
             uniform int il;\nin vec2 v;\nout vec4 o;\nvoid main() {{ o = vec4(textureSize(s, il).xy, 0.0, 1.0) \
             / 255.0 + 0.0 * texture(s, {coord}); }}\n"
        );
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, 64, 64);
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glUniform1i(glGetUniformLocation(p, c"il".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        no_error("draw");
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).0.expect("the quad was drawn")
    }

    /// Texel (x, y) of layer or face `k` at level `l`: no two texels of one
    /// texture alike (every side here is below 256, every count below 16).
    fn texel(k: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
        [x as u8, y as u8, (k * 16 + l) as u8, 0x7f]
    }

    /// Texel (x, y) -> its index in the TPU's twiddled order over a `w x h`
    /// power-of-two grid: x and y interleaved (y the low bit) over the
    /// smaller side, the larger side's remaining bits above (Mesa's
    /// `pvr_twiddle`, written out here independently of gl::texture).
    fn twiddled(x: u32, y: u32, w: u32, h: u32) -> u32 {
        let n = w.min(h).trailing_zeros();
        let mut out = 0;
        for b in 0..n {
            out |= ((y >> b) & 1) << (2 * b);
            out |= ((x >> b) & 1) << (2 * b + 1);
        }
        out | ((if w > h { x } else { y }) >> n) << (2 * n)
    }

    /// The copy's texel (x, y) of layer or face `k`: `layer` bytes a layer,
    /// level 0 of each a `pw x ph` twiddled grid of RGBA8.
    fn copy_texel(bind: &GlesTextureBind, layer: u32, k: u32, (pw, ph): (u32, u32), x: u32, y: u32) -> [u8; 4] {
        let at = u64::from(k * layer + twiddled(x, y, pw, ph) * 4);
        assert!(at + 4 <= u64::from(bind.bytes), "texel ({x}, {y}) of {k} is inside the copy");
        // SAFETY: the host's GPU address is its CPU pointer (o_gpu_alloc),
        // and the four bytes lie inside the copy (asserted).
        unsafe { *((bind.base_gpu + at) as *const [u8; 4]) }
    }

    /// `textureSize(s, lod)` of every kind of `kinds` (`lanes` of them) in
    /// both stages over `bind`'s descriptor, for each `lod` from 0 to the
    /// last level past the base: level `base + lod`'s `want(lod)`.
    fn sizes(
        bind: &GlesTextureBind,
        kinds: &[&str],
        lanes: usize,
        layers: u32,
        lods: u32,
        want: impl Fn(u32) -> Vec<u32>,
    ) {
        let desc = texture_descriptor(bind);
        for stage in [Stage::Fragment, Stage::Vertex] {
            for kind in kinds {
                for lod in 0..lods {
                    let (got, _) = size_of(stage, kind, lanes, &desc, lod, layers, false);
                    assert_eq!(got, want(lod), "{stage:?} {kind}: textureSize(s, {lod})");
                }
            }
        }
    }

    /// A `w x w` RGBA8 cube of `levels` levels, NEAREST, base level `base`,
    /// every (face, level) [`texel`]: the draw's bind is the one-level
    /// native copy of the base level, and sizes from there.
    fn cube(w: u32, levels: u32, base: u32) {
        let what = format!("cube {w}x{w}, {levels} levels, base {base}");
        let mut name: GLuint = 0;
        // SAFETY: one name; each upload covers its level's face.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_CUBE_MAP, name);
            glTexStorage2D(GL_TEXTURE_CUBE_MAP, levels as GLsizei, GL_RGBA8, w as GLsizei, w as GLsizei);
            for face in 0..6u32 {
                for l in 0..levels {
                    let n = (w >> l).max(1);
                    let px: Vec<u8> = (0..n).flat_map(|y| (0..n).flat_map(move |x| texel(face, l, x, y))).collect();
                    glTexSubImage2D(
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                        l as GLint,
                        0,
                        0,
                        n as GLsizei,
                        n as GLsizei,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        px.as_ptr() as *const c_void,
                    );
                }
            }
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_BASE_LEVEL, base as GLint);
        }
        no_error(&what);
        let bind = draw_bind("samplerCube", "vec3(v * 2.0 - 1.0, 1.0)");
        assert_eq!(bind.type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, "{what}: the native cube's copy");
        let side = (w >> base).max(1);
        assert_eq!((bind.width, bind.height), (side, side), "{what}: the bind states the base level's face");
        let p = side.next_power_of_two();
        let face_bytes = (p * p * 4).next_multiple_of(4096);
        assert_eq!(bind.bytes, 6 * face_bytes, "{what}: six one-level faces of the base level, 4 KiB apart");
        for face in 0..6 {
            for y in 0..side {
                for x in 0..side {
                    assert_eq!(
                        copy_texel(&bind, face_bytes, face, (p, p), x, y),
                        texel(face, base, x, y),
                        "{what}: face {face} texel ({x}, {y}) is the base level's"
                    );
                }
            }
        }
        let kinds = ["samplerCube", "isamplerCube", "usamplerCube", "samplerCubeShadow"];
        sizes(&bind, &kinds, 2, 6, levels - base, |lod| vec![(w >> (base + lod)).max(1); 2]);
        // SAFETY: the name made above.
        unsafe { glDeleteTextures(1, &name) };
    }

    /// A `w x h` RGBA8 2D array of `n` layers and `levels` levels, NEAREST,
    /// base level `base`, every (layer, level) [`texel`]: as [`cube`], the
    /// layer count unshifted in the third lane.
    fn array(w: u32, h: u32, n: u32, levels: u32, base: u32) {
        let what = format!("array {w}x{h}x{n}, {levels} levels, base {base}");
        let mut name: GLuint = 0;
        // SAFETY: one name; each upload covers its level's layers.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_2D_ARRAY, name);
            glTexStorage3D(GL_TEXTURE_2D_ARRAY, levels as GLsizei, GL_RGBA8, w as GLsizei, h as GLsizei, n as GLsizei);
            for l in 0..levels {
                let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
                let px: Vec<u8> = (0..n)
                    .flat_map(|k| (0..lh).flat_map(move |y| (0..lw).flat_map(move |x| texel(k, l, x, y))))
                    .collect();
                glTexSubImage3D(
                    GL_TEXTURE_2D_ARRAY,
                    l as GLint,
                    0,
                    0,
                    0,
                    lw as GLsizei,
                    lh as GLsizei,
                    n as GLsizei,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                );
            }
            glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_BASE_LEVEL, base as GLint);
        }
        no_error(&what);
        let bind = draw_bind("sampler2DArray", "vec3(v, 1.0)");
        assert_eq!(bind.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "{what}: the native array's copy");
        let (bw, bh) = ((w >> base).max(1), (h >> base).max(1));
        assert_eq!((bind.width, bind.height), (bw, bh), "{what}: the bind states the base level's layer");
        let (pw, ph) = (bw.next_power_of_two(), bh.next_power_of_two());
        let layer = (pw * ph * 4).next_multiple_of(4096);
        assert_eq!(bind.bytes, n * layer, "{what}: one-level layers of the base level, 4 KiB apart");
        for k in 0..n {
            for y in 0..bh {
                for x in 0..bw {
                    assert_eq!(
                        copy_texel(&bind, layer, k, (pw, ph), x, y),
                        texel(k, base, x, y),
                        "{what}: layer {k} texel ({x}, {y}) is the base level's"
                    );
                }
            }
        }
        let kinds = ["sampler2DArray", "isampler2DArray", "usampler2DArray", "sampler2DArrayShadow"];
        sizes(&bind, &kinds, 3, n, levels - base, |lod| {
            vec![(w >> (base + lod)).max(1), (h >> (base + lod)).max(1), n]
        });
        // SAFETY: the name made above.
        unsafe { glDeleteTextures(1, &name) };
    }

    /// dEQP's cube "lod base" row (64x64 at lod 1, base 1: `lod + lodBase +
    /// 1` levels, NEAREST -> 16x16), then base 1 and 2 of a whole chain,
    /// power-of-two and not.
    #[test]
    fn a_cube_at_base_level_1_and_2_is_copied_and_sized_from_its_base_level() {
        on_fresh_context(|| {
            cube(64, 3, 1);
            for base in [1, 2] {
                cube(32, 6, base);
                cube(20, 5, base);
            }
        });
    }

    /// dEQP's power-of-two 2D-array "lod base" rows (128x64 at lod 3, 64x64
    /// at lod 1, base 1), then base 1 and 2 of whole chains, wide and tall.
    ///
    /// Not here: the 100x31 row. A non-power-of-two 2D array of more than
    /// one layer keeps level 0 alone on the PowerVR (gl::texture
    /// `npot_mip_chains`: its levels >= 1 are recorded and their texels
    /// dropped), so there is no base level to copy; the one-level copy stays
    /// level 0's (`native_cube::one_level_base` clamps to the levels the
    /// storage holds) until that storage holds its chain.
    #[test]
    fn a_2d_array_at_base_level_1_and_2_is_copied_and_sized_from_its_base_level() {
        on_fresh_context(|| {
            for ((w, h), lod) in [((128, 64), 3), ((64, 64), 1)] {
                array(w, h, 3, lod + 1 + 1, 1);
            }
            for base in [1, 2] {
                array(32, 16, 4, 6, base);
                array(8, 32, 2, 6, base);
            }
        });
    }

    /// Base level 0 keeps level 0's one-level copy, as before.
    #[test]
    fn base_level_0_keeps_level_0() {
        on_fresh_context(|| {
            cube(16, 5, 0);
            array(16, 8, 2, 5, 0);
        });
    }
}
