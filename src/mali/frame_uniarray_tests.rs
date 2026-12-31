// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The frame builder's UBO 0 for a uniform array, from hand-made block
//! rows (the compiler does not emit them yet, `lower-uniarray`): the bytes
//! Mesa 26.2.1 holds for the dEQP-GLES2 uniform-array shapes, as the
//! references pin them (docs/notes/mali-deqp-uniarray.md sections 5 and 7,
//! docs/notes/mali-uniform-arrays.md "The upload").
//!
//! - A plain `mediump` array is fp16, each element rounded up to whole
//!   dwords: float 1 dword, vec2 1, vec3 2, vec4 2 (the loads of
//!   `deqp_uniarray_{float,vec2,vec3,vec4}_const_{fs,vs}`: `16` at 0/4/8/12,
//!   `32x4` at 0, `16x3` at 0/8/16/24, `32x4` at 0 and 16); the GL storage
//!   keeps the packed fp32 dwords (1/2/3/4 an element), the frame converts.
//! - An array that is a struct member is fp32 at 1/2/3/4 dwords an element
//!   (`deqp_uniarray_struct_member_*`: `s.a` 0, `s.b[0..2]` 4-12, `s.c` 16,
//!   range 20; `deqp_uniarray_struct`: range 80, `32x4` loads).
//! - An array that does not start the block starts at the next free word
//!   (Mesa's `IADD_IMM #0x10` after four int index words).
//! - glUniform*v of fewer elements than the array leaves the storage tail
//!   zero (dEQP's `assign_partial`), so the block's tail is zero.
//!
//! # VS uniform arrays: the GL-to-FAU-word mapping (probe-uniwords)
//!
//! A vertex shader's block is the vertex `vs` layout: fp32 only (`halves`
//! false), one row a uniform (a `vec4 a[N]` is one row of 4N words) or a
//! leaf of a struct, in declaration order, each row at the word where the
//! last ended and at the GL storage dword the GL core gave it (the two
//! differ where a uniform has no block word, an unused one). The frame
//! copies the row's dwords as they are, so a block word is the storage
//! dword, except a bool leaf, whose nonzero words `mali_uniform_words`
//! turns into `0xffffffff` first. Pinned by the tests at the end:
//!
//! - `bvec4 b[N]`: glUniform4iv's 4N words 0/1 become 0/`~0`, row `comps`
//!   4N, word offset 4e for element e.
//! - `ivec4 i[N]`: 4N int words unchanged.
//! - `mat4 m[N]`: 16N words, matrix k column c at word 16k + 4c.
//! - two arrays: the second at the first's end in words (8 for two vec4),
//!   skipping the GL dwords of an unused uniform between them.
//! - `struct { mat4 m; float f; } s[N]`: rows `s[k].m` at 17k (16 words) and
//!   `s[k].f` at 17k + 16.
//! - up to 256 rows (the compiler's layout's limit) are kept by
//!   `StageMeta::of` and uploaded
//!   (`a_vertex_block_of_67_rows_is_kept_and_uploaded_in_full`).
//!
//! Feature set: host-test,gpu-mali,shaderc-online,no-shader-table.

use super::arena::Arena;
use super::cs::Stream;
use super::frame::*;
use super::genxml::v10::*;

const DESC: u64 = 0x7fff_fffc_f000;
const TARGET: u64 = 0x7fff_fffe_4000;
const SAMPLES: u64 = 0x7fff_ffff_f000;
const HEAP_DESC: u64 = 0x7fff_ffff_b000;
const GEOMETRY: u64 = 0x7fff_fffe_b000;
const SPDS: u64 = 0x7fff_ffff_d000;

/// The fp16 bits of the integers 0 to 16 (IEEE binary16, written out).
const HALF: [u32; 17] = [
    0x0000, 0x3c00, 0x4000, 0x4200, 0x4400, 0x4500, 0x4600, 0x4700, 0x4800, 0x4880, 0x4900, 0x4980, 0x4a00, 0x4a80,
    0x4b00, 0x4b80, 0x4c00,
];

fn bits(v: u32) -> u32 {
    (v as f32).to_bits()
}

fn meta(stage: ShaderStage, ubo: &[UboRow]) -> ShaderMeta<'_> {
    let fragment = stage == ShaderStage::FRAGMENT;
    ShaderMeta {
        stage,
        register_allocation: ShaderRegisterAllocation::_32_PER_THREAD,
        preload: if fragment { 0x3000 } else { 0x3800 },
        secondary: None,
        info: StageInfo {
            sysvals: &[],
            push: &[],
            varyings: 0,
            varying_bytes: 0,
            no_psiz_offset: None,
            colour_outputs: u32::from(fragment),
            samples_texture: false,
            requires_helper_threads: false,
            can_discard: false,
            writes_depth: false,
            writes_stencil: false,
            writes_coverage: false,
            writes_global: false,
            uses_flat_shading: false,
            ubo,
        },
    }
}

/// A draw whose `stage` holds `ubo` rows over `uniforms` (the other stage
/// has no block and no storage), built into a frame: the block's bytes, or
/// the builder's refusal.
fn block_of(stage: ShaderStage, ubo: &[UboRow], uniforms: &[u32]) -> Result<Vec<u8>, FrameError> {
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x4000], vec![0u8; 0x800], vec![0u8; 0x100], vec![0u8; 0x200]);
    let mut words = vec![0u64; 512];
    let layout;
    {
        let mut ctx_a = Arena::new("context", HEAP_DESC, &mut ctx_m).unwrap();
        let heap = tiler_heap_descriptor(&mut ctx_a, 0x8000_00a0_0000, 2 << 20).unwrap();
        let ctx = Context {
            heap: heap.gpu,
            geometry_buffer: GEOMETRY,
            geometry_buffer_size: GEOMETRY_BUFFER_BYTES,
            sample_positions: SAMPLES,
            tiler_max_levels: 8,
            tiler_bin_budget: (2 << 20) - 64,
            tile_budget: TileBudget::G610,
        };
        let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
        let mut code = Arena::new("code", 0x7fff_ffff_c000, &mut code_m).unwrap();
        let mut spds = Arena::new("spds", SPDS, &mut spd_m).unwrap();
        let bin = [0u8; 128];
        let fragment = stage == ShaderStage::FRAGMENT;
        let (vs_ubo, fs_ubo): (&[UboRow], &[UboRow]) = if fragment { (&[], ubo) } else { (ubo, &[]) };
        let vs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::VERTEX, vs_ubo)).unwrap();
        let fs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::FRAGMENT, fs_ubo)).unwrap();
        let attributes = [VertexAttribute {
            buffer: VertexBuffer { gpu: 0x7fff_ffec_c000, size: 192 },
            offset: 0,
            stride: 32,
            components: 4,
            component: Default::default(),
            instance_divisor: 0,
        }];
        let none: &[u32] = &[];
        let draw = DrawCall {
            vs: &vs,
            fs: &fs,
            primitive: Topology::Triangles,
            first_vertex: 0,
            vertex_count: 6,
            instance_count: 1,
            indices: None,
            attributes: &attributes,
            viewport: Viewport { x: 0, y: 0, width: 64, height: 64, near: 0.0, far: 1.0 },
            scissor: None,
            line_width: 1.0,
            flip_y: true,
            blend_color: [0.0; 4],
            blend: None,
            polygon_offset: None,
            sample_mask: 0xf,
            vs_uniforms: if fragment { none } else { uniforms },
            fs_uniforms: if fragment { uniforms } else { none },
            zs: DepthStencilState::OFF,
            colour_mask: 0xf,
            front_cw: false,
            cull: Cull::None,
            textures: &[],
            vs_textures: &[],
            occlusion_query: None,
            blend_shader: None,
            alpha_to_coverage: false,
        };
        let target =
            Target { gpu: TARGET, width: 64, height: 64, row_stride: 256, format: TargetFormat::Rgba8888, samples: 1 };
        let mut cs = Stream::new(&mut words, 92);
        let mut open = begin_frame(&mut desc, &mut cs).unwrap();
        add_draw(&mut open, &mut desc, &mut cs, &ctx, &target, false, &draw)?;
        layout = open.layout;
    }
    let ubos = if stage == ShaderStage::FRAGMENT { layout.fs_ubos } else { layout.vs_ubos };
    let table = ubos.expect("a UBO table");
    let at = |gpu: u64, len: usize| &desc_m[(gpu - DESC) as usize..(gpu - DESC) as usize + len];
    let buffer = at(table.gpu, Buffer::LENGTH);
    let size = u32::from_le_bytes(buffer[4..8].try_into().unwrap()) as usize;
    let address = u64::from_le_bytes(buffer[8..16].try_into().unwrap());
    Ok(at(address, size).to_vec())
}

fn le(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The rows of `n` elements of `comps` components of a plain mediump array,
/// the first at storage dword `dword` and block word `word`: fp16, each
/// element `ceil(comps / 2)` words.
fn fp16_rows(n: usize, comps: usize, dword: usize, word: usize) -> Vec<UboRow> {
    (0..n).map(|e| row(dword + e * comps, word + e * comps.div_ceil(2), comps, true)).collect()
}

/// A block row from `usize` positions (the row keeps the compiler's `u16`).
fn row(dword: usize, word: usize, comps: usize, halves: bool) -> UboRow {
    let w = |v: usize| u16::try_from(v).expect("a block position");
    UboRow { dword: w(dword), word: w(word), comps: w(comps), halves }
}

/// The fp16 words Mesa holds for `n` elements of `comps` components valued
/// 1, 2, 3, ... in order: each element's halves low component first, the
/// odd last half zero.
fn fp16_words(n: usize, comps: usize) -> Vec<u32> {
    let mut out = Vec::new();
    for e in 0..n {
        let h = |c: usize| if c < comps { HALF[1 + e * comps + c] } else { 0 };
        for k in 0..comps.div_ceil(2) {
            out.push(h(2 * k) | h(2 * k + 1) << 16);
        }
    }
    out
}

/// `n` elements of `comps` components valued 1, 2, 3, ..., packed.
fn array_storage(n: usize, comps: usize) -> Vec<u32> {
    (0..n * comps).map(|i| bits(1 + i as u32)).collect()
}

/// `uniform mediump {float,vec2,vec3,vec4} u[4]` first in the block, in
/// both stages: 4, 4, 8 and 8 bytes an element, as the references load
/// them (`deqp_uniarray_*_const_*`).
#[test]
fn a_mediump_array_is_fp16_at_mesas_strides() {
    for stage in [ShaderStage::FRAGMENT, ShaderStage::VERTEX] {
        for (comps, stride) in [(1, 4), (2, 4), (3, 8), (4, 8)] {
            let got = block_of(stage, &fp16_rows(4, comps, 0, 0), &array_storage(4, comps)).expect("the draw builds");
            assert_eq!(got.len(), 4 * stride, "{stage:?} comps {comps}: the block's range");
            assert_eq!(got, le(&fp16_words(4, comps)), "{stage:?} comps {comps}");
        }
    }
}

/// Spelled out for the shapes with an odd component count: a vec3 array
/// (the odd half is zero) and a float array (one half in a dword).
#[test]
fn the_odd_half_of_an_element_is_zero() {
    let got = block_of(ShaderStage::FRAGMENT, &fp16_rows(4, 3, 0, 0), &array_storage(4, 3)).unwrap();
    let want = [
        0x4000 << 16 | 0x3c00,
        0x4200,
        0x4500 << 16 | 0x4400,
        0x4600,
        0x4800 << 16 | 0x4700,
        0x4880,
        0x4980 << 16 | 0x4900,
        0x4a00,
    ];
    assert_eq!(got, le(&want));
    let got = block_of(ShaderStage::FRAGMENT, &fp16_rows(4, 1, 0, 0), &array_storage(4, 1)).unwrap();
    assert_eq!(got, le(&[0x3c00, 0x4000, 0x4200, 0x4400]));
}

/// The array behind four int index words (`uniarray_highp`'s shape and the
/// note's `#0x10`): the ints are words 0-3, the array starts at word 4,
/// byte 16, whatever its element type.
#[test]
fn an_array_behind_four_ints_starts_at_byte_16() {
    for stage in [ShaderStage::FRAGMENT, ShaderStage::VERTEX] {
        for comps in 1..=4 {
            let mut rows: Vec<UboRow> = (0..4).map(|i| UboRow { dword: i, word: i, comps: 1, halves: false }).collect();
            rows.extend(fp16_rows(4, comps, 4, 4));
            let mut storage = vec![0, 1, 2, 3];
            storage.extend(array_storage(4, comps));
            let got = block_of(stage, &rows, &storage).expect("the draw builds");
            let mut want = vec![0, 1, 2, 3];
            want.extend(fp16_words(4, comps));
            assert_eq!(got, le(&want), "{stage:?} comps {comps}");
            assert_eq!(got.len(), 16 + 4 * if comps <= 2 { 4 } else { 8 });
        }
    }
}

/// An array that is a struct member stays fp32, one dword a component, no
/// alignment: `struct { float a[2]; vec4 b[2]; }` is 2 + 8 dwords, one row
/// of whole words an element, equal to the storage word for word
/// (`deqp_uniarray_struct`, `deqp_uniarray_struct_member_*`).
#[test]
fn a_struct_member_array_is_fp32_at_one_to_four_dwords() {
    for stage in [ShaderStage::FRAGMENT, ShaderStage::VERTEX] {
        let rows = [
            UboRow { dword: 0, word: 0, comps: 1, halves: false },
            UboRow { dword: 1, word: 1, comps: 1, halves: false },
            UboRow { dword: 2, word: 2, comps: 4, halves: false },
            UboRow { dword: 6, word: 6, comps: 4, halves: false },
        ];
        let storage = array_storage(10, 1);
        let got = block_of(stage, &rows, &storage).expect("the draw builds");
        assert_eq!(got, le(&storage), "{stage:?}");
        /* a vec3 array member: 3 dwords an element, 4 elements, 12 words */
        let rows: Vec<UboRow> = (0..4).map(|e| UboRow { dword: 3 * e, word: 3 * e, comps: 3, halves: false }).collect();
        let storage = array_storage(4, 3);
        assert_eq!(block_of(stage, &rows, &storage).unwrap(), le(&storage), "{stage:?} vec3");
    }
}

/// glUniform2fv of 2 elements into `vec2 u[4]` (and the other types): the
/// GL core leaves storage dwords of the untouched elements zero, and the
/// block holds zero halves there, the block's range still the whole array.
#[test]
fn a_partial_assignment_leaves_the_tail_zero() {
    for (comps, set) in [(1, 2), (2, 2), (3, 1), (4, 3)] {
        let mut storage = array_storage(4, comps);
        for d in &mut storage[set * comps..] {
            *d = 0;
        }
        let got = block_of(ShaderStage::FRAGMENT, &fp16_rows(4, comps, 0, 0), &storage).unwrap();
        let all = fp16_words(4, comps);
        let per = comps.div_ceil(2);
        let mut want = all[..set * per].to_vec();
        want.resize(all.len(), 0);
        assert_eq!(got, le(&want), "comps {comps}, {set} of 4 set");
        assert!(got[set * per * 4..].iter().all(|&b| b == 0), "comps {comps}: the tail");
    }
    /* an fp32 struct member's array too */
    let rows: Vec<UboRow> = (0..2).map(|e| UboRow { dword: 4 * e, word: 4 * e, comps: 4, halves: false }).collect();
    let mut storage = array_storage(2, 4);
    storage[4..].fill(0);
    let got = block_of(ShaderStage::VERTEX, &rows, &storage).unwrap();
    assert_eq!(got, le(&storage));
}

/// Rows naming dwords past the storage keep their refusal, whatever the
/// stride: an array longer than what the draw hands over, a row that does
/// not start where the last ended, and a block row of either stage.
#[test]
fn rows_past_the_storage_are_refused() {
    let is_refused = |r: Result<Vec<u8>, FrameError>, why: &str| match r {
        Err(FrameError::NotBuilt(s)) => assert_eq!(s, NOT_BUILT_UBO_BLOCK),
        other => panic!("{why}: {:?}", other),
    };
    for stage in [ShaderStage::FRAGMENT, ShaderStage::VERTEX] {
        /* 4 vec3 elements over 11 dwords: the last element's dwords 9-11 */
        is_refused(block_of(stage, &fp16_rows(4, 3, 0, 0), &array_storage(4, 3)[..11]), "vec3 past 11 dwords");
        /* a fp32 vec4 element at dword 8 of 10 */
        let rows = [UboRow { dword: 8, word: 0, comps: 4, halves: false }];
        is_refused(block_of(stage, &rows, &array_storage(10, 1)), "vec4 at dword 8 of 10");
        /* no storage at all */
        is_refused(block_of(stage, &fp16_rows(1, 1, 0, 0), &[]), "an empty storage");
        /* a gap in the block (an element placed one word late) */
        let mut rows = fp16_rows(2, 2, 0, 0);
        rows[1].word += 1;
        is_refused(block_of(stage, &rows, &array_storage(2, 2)), "a gap");
    }
}

/* ---- VS uniform arrays (probe-uniwords): the GL-to-FAU-word mapping ---- */

/// A vertex-layout row: whole fp32 words, `comps` dwords from storage
/// `dword`, at block word `word` (the vertex `vs` layout never uses halves).
fn vrow(dword: usize, word: usize, comps: usize) -> UboRow {
    row(dword, word, comps, false)
}

/// A VS block from `rows` over GL storage `gl`, as the backend hands it:
/// `table` names the bool leaves, whose words `mali_uniform_words` turns
/// into `~0` before the frame copies them (backend.rs `vs_buf`).
fn vs_block(rows: &[UboRow], table: &[crate::shaderc::ShcUniform], gl: &[u32]) -> Result<Vec<u8>, FrameError> {
    let mut buf = None;
    let words = super::program::mali_uniform_words(table, gl, &mut buf).to_vec();
    block_of(ShaderStage::VERTEX, rows, &words)
}

fn leaf(off: u16, dwords: u16, gl_type: u32, array_len: u16) -> crate::shaderc::ShcUniform {
    crate::shaderc::ShcUniform {
        dword_off: off,
        dwords,
        gl_type: gl_type as u16,
        array_len,
        ..crate::shaderc::ShcUniform::ZERO
    }
}

/// `uniform bvec4 b[4]`: glUniform4iv of 16 GL words (0 or 1), one fp32 row
/// of 16 words (`comps` 16, word 0): each true word is `0xffffffff` in the
/// block (`mali_uniform_words`), each false one 0; the block is 64 bytes.
#[test]
fn a_bvec4_array_is_sixteen_words_of_all_ones_or_zero() {
    use crate::gl::consts::{GL_BOOL_VEC4, GL_FLOAT};
    let gl: Vec<u32> = (0..16).map(|i| u32::from(i % 3 != 0)).collect();
    let table = [leaf(0, 16, GL_BOOL_VEC4, 4)];
    let want: Vec<u32> = gl.iter().map(|&w| if w != 0 { !0 } else { 0 }).collect();
    let rows = [vrow(0, 0, 16)];
    assert_eq!(ubo_block_bytes(&rows), 64);
    assert_eq!(vs_block(&rows, &table, &gl).unwrap(), le(&want));
    /* one row an element reads the same words: element e at words 4e..4e+4 */
    let per: Vec<UboRow> = (0..4).map(|e| vrow(4 * e, 4 * e, 4)).collect();
    assert_eq!(vs_block(&per, &table, &gl).unwrap(), le(&want));
    /* a float before it moves the array's words by one, not its values */
    let mut gl1 = vec![bits(7)];
    gl1.extend(&gl);
    let table1 = [leaf(0, 1, GL_FLOAT, 1), leaf(1, 16, GL_BOOL_VEC4, 4)];
    let rows1 = [vrow(0, 0, 1), vrow(1, 1, 16)];
    let mut want1 = vec![bits(7)];
    want1.extend(&want);
    assert_eq!(vs_block(&rows1, &table1, &gl1).unwrap(), le(&want1));
}

/// `uniform ivec4 i[3]`: 12 int words in storage order, copied as they are
/// (no `~0` conversion for an int), rows of 12 words or one of 4 an element.
#[test]
fn an_ivec4_array_keeps_its_ints() {
    let gl: Vec<u32> = (0..12).map(|i: i32| (i * 5 - 20) as u32).collect();
    let table = [leaf(0, 12, crate::gl::consts::GL_INT_VEC4, 3)];
    assert_eq!(vs_block(&[vrow(0, 0, 12)], &table, &gl).unwrap(), le(&gl));
    let per: Vec<UboRow> = (0..3).map(|e| vrow(4 * e, 4 * e, 4)).collect();
    assert_eq!(vs_block(&per, &table, &gl).unwrap(), le(&gl));
}

/// `uniform mat4 m[2]`: 32 words, each matrix column-major (the GL core's
/// storage order: column c of matrix k at words 16k + 4c), one row of 32
/// words, so element k is at byte offset 64 k; the block is 128 bytes.
#[test]
fn a_mat4_array_is_column_major_matrices_back_to_back() {
    let gl: Vec<u32> = (0..32).map(|i| bits(100 + i)).collect();
    let rows = [vrow(0, 0, 32)];
    assert_eq!(ubo_block_bytes(&rows), 128);
    let got = vs_block(&rows, &[leaf(0, 32, crate::gl::consts::GL_FLOAT_MAT4, 2)], &gl).unwrap();
    assert_eq!(got, le(&gl));
    /* matrix 1, column 2, row 3 is word 16 + 4 * 2 + 3 = 27 */
    assert_eq!(u32::from_le_bytes(got[4 * 27..4 * 28].try_into().unwrap()), bits(127));
    /* a row a column (4 words) reads the same block */
    let cols: Vec<UboRow> = (0..8).map(|c| vrow(4 * c, 4 * c, 4)).collect();
    assert_eq!(block_of(ShaderStage::VERTEX, &cols, &gl).unwrap(), le(&gl));
}

/// Two arrays in one program, `vec4 a[2]; ivec4 b[2]`, and an unused float
/// `u` declared between them that gets no block word: the rows' storage
/// dwords skip `u`'s dword (GL storage 8) while the block words stay
/// contiguous (`b` at word 8, not 9).
#[test]
fn two_arrays_sit_back_to_back_in_the_block() {
    let mut gl: Vec<u32> = (0..8).map(|i| bits(1 + i)).collect();
    gl.push(bits(99)); /* u, unused: dword 8 */
    gl.extend((0..8).map(|i| 50 + i)); /* b: dwords 9..17 */
    let rows = [vrow(0, 0, 8), vrow(9, 8, 8)];
    let got = block_of(ShaderStage::VERTEX, &rows, &gl).unwrap();
    let mut want: Vec<u32> = gl[..8].to_vec();
    want.extend(&gl[9..17]);
    assert_eq!(got, le(&want));
    assert_eq!(got.len(), 64);
    /* the rows' words must follow each other: b one word late is refused */
    let gap = [vrow(0, 0, 8), vrow(9, 9, 8)];
    let refused = block_of(ShaderStage::VERTEX, &gap, &gl);
    assert!(matches!(refused, Err(FrameError::NotBuilt(s)) if s == NOT_BUILT_UBO_BLOCK));
}

/// `struct S { mat4 m; float f; } s[2]`: one leaf row per member of each
/// element (`s[0].m`, `s[0].f`, `s[1].m`, `s[1].f`), 17 words an element, 34
/// words, all fp32 and equal to the storage word for word.
#[test]
fn an_array_of_structs_with_a_mat_member_is_17_words_an_element() {
    let gl: Vec<u32> = (0..34).map(|i| bits(1 + i)).collect();
    let rows = [vrow(0, 0, 16), vrow(16, 16, 1), vrow(17, 17, 16), vrow(33, 33, 1)];
    assert_eq!(ubo_block_bytes(&rows), 136);
    let got = block_of(ShaderStage::VERTEX, &rows, &gl).unwrap();
    assert_eq!(got, le(&gl));
    /* `s[1].f` is word 33, the last */
    assert_eq!(u32::from_le_bytes(got[132..136].try_into().unwrap()), bits(34));
}

/// The meta `StageMeta::of` makes of a vertex record whose block is `ubo`
/// (the compiler's rows), or its refusal.
fn vs_meta(ubo: &[crate::shaderc::online::mali::select::UboRow]) -> Result<super::program::StageMeta, FrameError> {
    use crate::shaderc::online::mali::{MaliShader, MALI_RECORD_MAGIC};
    let r = MaliShader {
        magic: MALI_RECORD_MAGIC,
        stage: crate::shaderc::SHC_STAGE_VERTEX,
        preload: 0,
        work_reg_count: 0,
        secondary: None,
        no_psiz_offset: None,
        fau: &[],
        attributes: &[],
        varyings: &[],
        colour_f16: false,
        colour_outputs: 0,
        compacted: false,
        moved: &[],
        sampler: None,
        samplers: &[],
        cube_samplers: 0,
        cube_layers: 0,
        helper_threads: false,
        can_discard: false,
        uses_flat_shading: false,
        ubo,
        undef_inputs: false,
        forms_at_link: false,
        program: 0,
        awaits_program: None,
        tls_size: 0,
        arch7: None,
    };
    super::program::StageMeta::of(&r)
}

/// The row limit (`MAX_UBO_ROWS`, upload-audit-vs Issue 3) is the
/// compiler's layout's, 256 rows (select.rs `MAX_LAYOUT_ROWS`): the vertex
/// layout makes one row a struct member, so an array of structs takes many
/// (dEQP-GLES2 light_amount.16dir about 67 rows, 10omni about 43; once
/// refused by a 32-row `StageMeta`). A 67-row vertex block of 16 lights of
/// `{ vec3 colour; vec3 direction; float a; float b; }` after three single
/// uniforms is kept by `StageMeta::of` and uploaded in full: each row's
/// dwords of the GL storage (a vec3 padded to 4 dwords there) at its packed
/// block word. 256 rows are kept, 257 are an invalid record.
#[test]
fn a_vertex_block_of_67_rows_is_kept_and_uploaded_in_full() {
    use crate::shaderc::online::mali::select::UboRow as SelRow;
    let mut sel: Vec<SelRow> = Vec::new();
    let (mut dword, mut word) = (0u16, 0u16);
    let mut leaf = |stride: u16, comps: u16| {
        sel.push(SelRow { dword, word, comps, halves: false });
        dword += stride;
        word += comps;
    };
    for _ in 0..3 {
        leaf(1, 1);
    }
    for _ in 0..16 {
        leaf(4, 3);
        leaf(4, 3);
        leaf(1, 1);
        leaf(1, 1);
    }
    assert_eq!((sel.len(), word), (67, 131));
    let gl: Vec<u32> = (0..u32::from(dword)).map(|i| bits(1 + i)).collect();

    let meta = vs_meta(&sel).expect("a 67-row block is kept");
    let rows = meta.meta().info.ubo;
    assert_eq!(rows.len(), 67, "every row reaches the frame");
    let got = block_of(ShaderStage::VERTEX, rows, &gl).unwrap();
    let want: Vec<u32> = sel
        .iter()
        .flat_map(|r| (0..usize::from(r.comps)).map(move |c| usize::from(r.dword) + c))
        .map(|d| gl[d])
        .collect();
    assert_eq!(want.len(), 131);
    assert_eq!(got, le(&want), "the block is every row's words, in order");
    /* the last light's `b`, the block's last word, is the storage's last dword */
    assert_eq!(u32::from_le_bytes(got[4 * 130..].try_into().unwrap()), *gl.last().unwrap());

    let many: Vec<SelRow> = (0..257).map(|i| SelRow { dword: i, word: i, comps: 1, halves: false }).collect();
    assert!(vs_meta(&many[..256]).is_ok(), "256 rows are kept");
    assert!(matches!(vs_meta(&many), Err(FrameError::Invalid(_))), "257 rows are an invalid record");
}
