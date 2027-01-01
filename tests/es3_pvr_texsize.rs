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
//! dEQP's "with lod base" rows set `GL_TEXTURE_BASE_LEVEL` and expect level
//! `base + lod`'s size. The compiler adds the base level the image word
//! carries (`tex_size_2d`), which the backend writes for a 2D image and for
//! the chain's copy of a native cube or array. dEQP's textures are NEAREST,
//! though, so a native cube or array is bound as a one-level copy whose word
//! names no base level: `mod gl` below makes the draw through the GL core
//! and checks that this copy is the base level's image and extent
//! (`gl::native_cube::copy_from`, `gl::native_array::copy_from`), so the
//! size is right from the copy's own word (the 10 cube and 10 2D-array
//! texturesize cases that failed on the AM62P with level 0's size).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_texsize
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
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
use yakogl::shaderc::{compiler_constants, SHC_UNIFORM_NO_BLOCK};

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
        /* and the numbers the code reads behind the block, as a draw appends them */
        let end = base + rec.uniform_dwords as usize;
        let consts = compiler_constants(&rec);
        inp.shared[end..end + consts.len()].copy_from_slice(consts);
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

/// The GL core's half: a real draw on a stand-in back end with the
/// PowerVR's flags (the pattern of tests/es3_pvr_texlod.rs), whose bind for
/// a native cube and a native 2D array at GL_TEXTURE_BASE_LEVEL 0, 1, 2 and
/// past the last level is then sized by the compiled `textureSize` programs
/// above.
#[cfg(feature = "host-test")]
mod gl {
    use super::{dims, size_of, source, with_native, Size};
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
    use yakogl::shaderc::online::sema::Stage;

    // SAFETY (Send): GlesTextureBind holds a raw `cpu` pointer; the tests
    // read only its plain fields.
    struct SendBind(GlesTextureBind);
    unsafe impl Send for SendBind {}
    static BIND_SLOT: Mutex<Option<SendBind>> = Mutex::new(None);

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
        if d.num_textures > 0 {
            *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(SendBind(d.textures[0]));
        }
        0
    }

    /* Built from zero with the fields used here set, so a field another
     * change adds to YakoglBackend needs no edit (CLAUDE.md). Zero is the
     * PowerVR's shape for the flags that matter: packed levels, no layered
     * TPU walk. */
    static PVR_SHAPE: YakoglBackend = {
        // SAFETY: all-zero is a valid YakoglBackend (null, None, false, 0).
        let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
        b.name = c"pvr texsize stand-in".as_ptr() as *const c_char;
        b.init = Some(b_init);
        b.draw = Some(b_draw);
        b.flush = Some(b_ok);
        b.finish = Some(b_ok);
        b.heap_base = Some(b_heap_base);
        b.max_instance_divisor = 1;
        b
    };

    /// GPU memory is host memory: a copy's `base_gpu` is its address.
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
        // SAFETY: all-zero OsalOps is every hook None.
        let mut o: OsalOps = unsafe { core::mem::zeroed() };
        o.gpu_alloc = Some(o_gpu_alloc);
        o.gpu_free = Some(o_gpu_free);
        o.cache_flush = Some(o_cache);
        o.cache_invd = Some(o_cache);
        o
    };

    /// `case` with a GL context on the stand-in, the native cube and array
    /// on (the caller holds the compiler through `with_native`).
    fn on_powervr<T>(case: impl FnOnce() -> T) -> T {
        // SAFETY: `with_native`'s guard serialises the tests; the tables
        // are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &PVR_SHAPE;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let c = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        match r {
            Ok(v) => v,
            Err(e) => std::panic::resume_unwind(e),
        }
    }

    fn no_error(what: &str) {
        // SAFETY: a plain GL call.
        let e = unsafe { glGetError() };
        assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
    }

    fn shader(ty: GLenum, text: &str) -> GLuint {
        let c = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text} did not compile");
            s
        }
    }

    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

    /// A program whose fragment shader takes `textureSize` of sampler
    /// `kind` (the shader the size checks compile), in use, sampler unit 0.
    fn program(kind: &str, lanes: usize) {
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(
                p,
                shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n"),
            );
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, &source(Stage::Fragment, kind, lanes, None)));
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        }
        no_error("the program");
    }

    fn draw() -> GlesTextureBind {
        *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // SAFETY: plain GL call; the program and attribute were set up.
        unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
        no_error("the quad");
        BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()).take().expect("drawn with a texture").0
    }

    const FACES: [GLenum; 6] = [
        GL_TEXTURE_CUBE_MAP_POSITIVE_X,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
        GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
        GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
    ];

    /// The byte every texel of level `l` holds.
    fn mark(l: u32) -> u8 {
        0x10 * (l as u8 + 1)
    }

    /// An immutable RGBA8 texture of `target` (a cube of `w x w`, or an
    /// array of `w x h`, `n` layers) with `levels` levels, as dEQP's
    /// TextureSizeCase makes it: glTexStorage, NEAREST. Level l's texels
    /// are all `mark(l)`.
    fn texture(target: GLenum, [w, h, n]: [u32; 3], levels: u32) {
        let mut name = 0;
        // SAFETY: plain GL calls; each level's pixels are a live Vec.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(target, name);
            if target == GL_TEXTURE_CUBE_MAP {
                glTexStorage2D(target, levels as GLsizei, GL_RGBA8, w as GLsizei, w as GLsizei);
            } else {
                glTexStorage3D(target, levels as GLsizei, GL_RGBA8, w as GLsizei, h as GLsizei, n as GLsizei);
            }
            for l in 0..levels {
                let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
                let px = vec![mark(l); (lw * lw.max(lh) * n.max(1) * 4) as usize];
                let ptr = px.as_ptr() as *const c_void;
                let (l, lw, lh) = (l as GLint, lw as GLsizei, lh as GLsizei);
                if target == GL_TEXTURE_CUBE_MAP {
                    for f in FACES {
                        glTexSubImage2D(f, l, 0, 0, lw, lw, GL_RGBA, GL_UNSIGNED_BYTE, ptr);
                    }
                } else {
                    glTexSubImage3D(target, l, 0, 0, 0, lw, lh, n as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, ptr);
                }
            }
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        no_error("the texture");
    }

    /// The first texel's first byte of the copy a bind names.
    fn first_byte(t: &GlesTextureBind) -> u8 {
        // SAFETY: the stand-in's GPU addresses are host addresses
        // (`o_gpu_alloc`), and a copy is never empty or freed.
        unsafe { *(t.base_gpu as *const u8) }
    }

    /// The binds the draw makes for `kind` over a `levels`-level texture of
    /// `size` at each GL_TEXTURE_BASE_LEVEL of `bases`, with the texture's
    /// filter `min`: (base level asked, the bind, its copy's first byte).
    fn binds(
        target: GLenum,
        kind: &str,
        lanes: usize,
        size: [u32; 3],
        levels: u32,
        min: GLenum,
        bases: &[u32],
    ) -> Vec<(u32, GlesTextureBind, u8)> {
        with_native(true, true, true, || {
            on_powervr(|| {
                texture(target, size, levels);
                program(kind, lanes);
                // SAFETY: a plain GL call.
                unsafe { glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min as GLint) };
                bases
                    .iter()
                    .map(|&b| {
                        // SAFETY: a plain GL call.
                        unsafe { glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, b as GLint) };
                        let t = draw();
                        (b, t, first_byte(&t))
                    })
                    .collect()
            })
        })
    }

    /// A row of [`KINDS`].
    type Kind = (GLenum, &'static str, usize, u8, [u32; 3], u32);

    /// The two native kinds: the GL target, the sampler, its lanes, the
    /// copy's bind type, the texture (width, height, layers; a cube's faces
    /// are width-square) and its level count: dEQP's "with lod base" rows
    /// are its 128x64x32 texture, powers of two, whose levels the storage
    /// holds (a NPOT array's storage on the PowerVR is level 0 alone, so
    /// its one-level copy stays level 0: `gl::native_cube::one_level_base`).
    const KINDS: [Kind; 2] = [
        (GL_TEXTURE_CUBE_MAP, "samplerCube", 2, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, [64, 64, 6], 5),
        (GL_TEXTURE_2D_ARRAY, "sampler2DArray", 3, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, [128, 64, 5], 5),
    ];

    /// `textureSize(s, lod)` of `kind` in both stages over the descriptor of
    /// bind `t`, for every `lod` the texture has from `base` on: level
    /// `base + lod`'s size (GLSL ES 3.00 8.8 with ES 3.0.6 3.8.13's base
    /// level), an array's third lane its layer count.
    fn sizes_from(t: &GlesTextureBind, kind: &str, lanes: usize, [w, h, n]: [u32; 3], levels: u32, base: u32) {
        let desc = yakogl::pvr::backend::texture_descriptor(t);
        let cube = kind.contains("Cube");
        for lod in 0..levels - base {
            let at = |x: u32| (x >> (base + lod)).max(1);
            let mut want = vec![at(w), at(if cube { w } else { h })];
            if lanes == 3 {
                want.push(n);
            }
            for stage in [Stage::Fragment, Stage::Vertex] {
                let (got, _) = with_native(true, true, true, || size_of(stage, kind, lanes, &desc, lod, n, false));
                assert_eq!(got, want, "{stage:?} {kind}: textureSize(s, {lod}) at base level {base}");
            }
        }
    }

    /// dEQP's texturesize cases (NEAREST, glTexStorage): the one-level copy
    /// of a native cube or 2D array is GL_TEXTURE_BASE_LEVEL's image -- its
    /// texels and its extent in the bind -- so `textureSize(s, lod)` is
    /// level `base + lod`'s size. Base level 9 of a five-level immutable
    /// texture is level 4 (ES 3.0.6 3.8.4 clamps it). Level 0's copy and
    /// size at base level 1 and 2 was the AM62P's "Got unexpected texture
    /// size".
    fn a_one_level_native_copy_is_the_base_level(k: usize) {
        let (target, kind, lanes, ty, size, levels) = KINDS[k];
        for (asked, t, byte) in binds(target, kind, lanes, size, levels, GL_NEAREST, &[0, 1, 2, 9]) {
            let base = asked.min(levels - 1);
            let [w, h, _] = size;
            let h = if target == GL_TEXTURE_CUBE_MAP { w } else { h };
            assert_eq!(t.type_, ty, "{kind}: the native copy");
            assert_eq!(
                (t.width, t.height, t.stride_texels),
                ((w >> base).max(1), (h >> base).max(1), (w >> base).max(1)),
                "{kind}: the bind's extent at base level {asked}"
            );
            assert_eq!(byte, mark(base), "{kind}: the copy's texels at base level {asked}");
            sizes_from(&t, kind, lanes, size, levels, base);
        }
    }

    #[test]
    fn a_one_level_native_cube_copy_is_the_base_level() {
        a_one_level_native_copy_is_the_base_level(0);
    }

    #[test]
    fn a_one_level_native_array_copy_is_the_base_level() {
        a_one_level_native_copy_is_the_base_level(1);
    }

    /// Under a mipmap filter nothing moved: the copy is the whole chain from
    /// level 0, the bind level 0's extent, and the backend's image word
    /// names the base level, which the compiled `textureSize` adds.
    #[test]
    fn a_chain_native_copy_still_starts_at_level_0() {
        for (target, kind, lanes, ty, size, levels) in KINDS {
            for (base, t, byte) in binds(target, kind, lanes, size, levels, GL_NEAREST_MIPMAP_NEAREST, &[0, 1, 2]) {
                let [w, h, _] = size;
                let h = if target == GL_TEXTURE_CUBE_MAP { w } else { h };
                assert_eq!(t.type_, ty, "{kind}: the native copy");
                assert_eq!((t.width, t.height, t.base_level), (w, h, base as u8), "{kind}: level 0's extent");
                assert_eq!(byte, mark(0), "{kind}: the chain's copy starts at level 0");
                sizes_from(&t, kind, lanes, size, levels, base);
            }
        }
    }

    /// How a 3D texture is made: glTexImage3D or glTexStorage3D, with every
    /// level filled or never filled (no pixels given, as dEQP's
    /// TextureSizeCase does with a null pointer for some paths).
    fn texture_3d(storage: bool, filled: bool, [w, h, d]: [u32; 3], levels: u32) {
        let mut name = 0;
        // SAFETY: plain GL calls; each level's pixels are a live Vec.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_3D, name);
            if storage {
                glTexStorage3D(GL_TEXTURE_3D, levels as GLsizei, GL_RGBA8, w as GLsizei, h as GLsizei, d as GLsizei);
            }
            for l in 0..levels {
                let (lw, lh, ld) = ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1));
                let px = vec![mark(l); (lw * lh * ld * 4) as usize];
                let ptr = if filled { px.as_ptr() as *const c_void } else { core::ptr::null() };
                let (li, lw, lh, ld) = (l as GLint, lw as GLsizei, lh as GLsizei, ld as GLsizei);
                if !storage {
                    glTexImage3D(GL_TEXTURE_3D, li, GL_RGBA8 as GLint, lw, lh, ld, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr);
                } else if filled {
                    glTexSubImage3D(GL_TEXTURE_3D, li, 0, 0, 0, lw, lh, ld, GL_RGBA, GL_UNSIGNED_BYTE, ptr);
                }
            }
            glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        no_error("the 3D texture");
    }

    /// dEQP's shaders.texture_functions.texturesize.*3d* "with lod base" rows:
    /// `textureSize(sampler3D, 0)` at GL_TEXTURE_BASE_LEVEL 1 and 2 is that
    /// base level's width, height and depth (each halved, at least 1), for
    /// glTexImage3D and glTexStorage3D textures, filled and never filled,
    /// in both stages. (Pins what the tip already does: inv-texsize-3d.)
    #[test]
    fn a_3d_texture_sizes_its_base_level() {
        let size = [16u32, 8, 4];
        let levels = 5;
        for storage in [false, true] {
            for filled in [false, true] {
                let got = with_native(true, true, true, || {
                    on_powervr(|| {
                        texture_3d(storage, filled, size, levels);
                        program("sampler3D", 3);
                        [1u32, 2]
                            .iter()
                            .map(|&b| {
                                // SAFETY: a plain GL call.
                                unsafe { glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_BASE_LEVEL, b as GLint) };
                                let t = draw();
                                /* the descriptor reads the copy's recorded view: inside the context */
                                (b, yakogl::pvr::backend::texture_descriptor(&t))
                            })
                            .collect::<Vec<_>>()
                    })
                });
                for (base, desc) in got {
                    let at = |x: u32| (x >> base).max(1);
                    let want = vec![at(size[0]), at(size[1]), at(size[2])];
                    for stage in [Stage::Fragment, Stage::Vertex] {
                        let (sz, _) =
                            with_native(true, true, true, || size_of(stage, "sampler3D", 3, &desc, 0, 1, false));
                        assert_eq!(
                            sz, want,
                            "{stage:?} textureSize(sampler3D, 0) at base level {base} (storage {storage}, filled {filled})"
                        );
                    }
                }
            }
        }
    }

    /// The depth formats dEQP's shadow texturesize cases use: the sized
    /// format, the upload's format and type.
    const DEPTH_FORMATS: [(GLenum, GLenum, GLenum, &str); 4] = [
        (GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, "DEPTH_COMPONENT16"),
        (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, "DEPTH_COMPONENT24"),
        (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, "DEPTH_COMPONENT32F"),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, "DEPTH24_STENCIL8"),
    ];

    /// A depth-format immutable texture of `target` (cube of `w x w`, or an
    /// array of `w x h`, `n` layers), every level filled with zero depth,
    /// compare-to-texture, with the minification filter `min`.
    fn depth_texture(target: GLenum, [w, h, n]: [u32; 3], levels: u32, fmt: (GLenum, GLenum, GLenum), min: GLenum) {
        let mut name = 0;
        // SAFETY: plain GL calls; each level's pixels are a live Vec.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(target, name);
            if target == GL_TEXTURE_CUBE_MAP {
                glTexStorage2D(target, levels as GLsizei, fmt.0, w as GLsizei, w as GLsizei);
            } else {
                glTexStorage3D(target, levels as GLsizei, fmt.0, w as GLsizei, h as GLsizei, n as GLsizei);
            }
            for l in 0..levels {
                let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
                let px = vec![0u8; (lw * lw.max(lh) * n.max(1) * 4) as usize];
                let ptr = px.as_ptr() as *const c_void;
                let (l, lw, lh) = (l as GLint, lw as GLsizei, lh as GLsizei);
                if target == GL_TEXTURE_CUBE_MAP {
                    for f in FACES {
                        glTexSubImage2D(f, l, 0, 0, lw, lw, fmt.1, fmt.2, ptr);
                    }
                } else {
                    glTexSubImage3D(target, l, 0, 0, 0, lw, lh, n as GLsizei, fmt.1, fmt.2, ptr);
                }
            }
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexParameteri(target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
        }
        no_error("the depth texture");
    }

    /// dEQP's shaders.texture_functions.texturesize samplerCubeShadow and
    /// sampler2DArrayShadow rows over depth-format textures: at
    /// GL_TEXTURE_BASE_LEVEL 0, 1 and 2, `textureSize(s, lod)` is level
    /// `base + lod`'s size (an array's layer count unshifted), in both
    /// stages, with a NEAREST filter (the one-level native copy) and a
    /// mipmap filter (the chain).
    fn depth_sizes_its_base_level(target: GLenum, kind: &str, lanes: usize, size: [u32; 3]) {
        let levels = 5;
        for (internal, format, ty, name) in DEPTH_FORMATS {
            for min in [GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST] {
                let got = with_native(true, true, true, || {
                    on_powervr(|| {
                        depth_texture(target, size, levels, (internal, format, ty), min);
                        program(kind, lanes);
                        [0u32, 1, 2]
                            .iter()
                            .map(|&b| {
                                // SAFETY: a plain GL call.
                                unsafe { glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, b as GLint) };
                                let t = draw();
                                (b, t)
                            })
                            .collect::<Vec<_>>()
                    })
                });
                for (base, t) in got {
                    assert!(t.width > 0, "{name} with filter 0x{min:x}: a bind at base level {base}");
                    sizes_from(&t, kind, lanes, size, levels, base);
                }
            }
        }
    }

    #[test]
    fn a_depth_cube_texture_sizes_its_base_level() {
        depth_sizes_its_base_level(GL_TEXTURE_CUBE_MAP, "samplerCubeShadow", 2, [64, 64, 6]);
    }

    #[test]
    fn a_depth_2d_array_texture_sizes_its_base_level() {
        depth_sizes_its_base_level(GL_TEXTURE_2D_ARRAY, "sampler2DArrayShadow", 3, [128, 64, 5]);
    }

    /// The table the other tests size is the one these kinds come from.
    #[test]
    fn the_native_kinds_are_the_tables() {
        let d = dims(Size { w: 64, h: 64, n: 6, levels: 1, mip: false });
        for (_, kind, lanes, ty, _, _) in KINDS {
            let row = d.iter().find(|r| r.kinds[0] == kind).expect("a row");
            assert_eq!((row.lanes, row.native.as_ref().map(|n| n.0.type_)), (lanes, Some(ty)), "{kind}");
        }
    }
}
