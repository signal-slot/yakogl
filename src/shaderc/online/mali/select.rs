// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Selection of a vertex shader: the program Mesa's NIR has before
//! instruction selection ([`super::nir`]; a fragment shader's is
//! [`super::nir_fs`]) to the BIR Mesa's Valhall compiler has when its
//! optimisation passes are
//! done and `bi_lower_branch` has run (the program
//! `BIFROST_MESA_DEBUG=shaders` prints first, bifrost_compile.c:4538-4539).
//!
//! * the IDVS split (bifrost_compile.c:4374-4399): the position variant
//!   keeps the position stores, the varying variant the varying stores
//!   ([`vs_variant`]);
//! * the output stores (`pan_nir_lower_vs_outputs`,
//!   panfrost/compiler/pan_nir_lower_vs_outputs.c:57-103): per output a
//!   `lea_buf_pan` of the varying buffer and one 32-bit `store_global` per
//!   component at `+4k` (26.2.1 splits the store, tools/mali/README-pan_shc.md,
//!   "VS stores"); `.istream` for the position, `.estream` for a generic
//!   varying;
//! * the uniforms: words of Mesa's packed uniform block ([`UboLayout`]),
//!   pushed as FAU words by `bi_opt_push_ubo` (fau.rs);
//! * the generic varyings' layout, shared with the fragment side
//!   ([`generic_layout`]).
//!
//! The resulting order and operand forms are the reference's, read from
//! the shim driver's dump (Mesa 26.2.1 on drm-shim,
//! `tools/mali/drm_shim_ref.sh run`): the corpus and the selector's
//! populations (tools/mali/testdata/sel_*, tests.rs `POPULATION`,
//! `UNIFORM_POPULATION` and `VARYING_POPULATION`) are checked to the byte
//! by the tests. A shape
//! outside them is refused with its own message ([`super::MaliError`]),
//! never approximated.

use super::bir::{Access, Dest, Idx, Ins, LodMode, Op, Prog, Src, Swz, TexDim};
use super::emit;
use super::fau::FauWord;
use super::nir;
use super::MaliError;
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::Module;

/// The fp32 lane a mediump pass past a read array's end stores (nir_fs.rs
/// `past_end_lanes`): a NaN of its own payload, which no folding makes
/// (Rust's and NIR's NaN results are the canonical `0x7FC00000`), so only
/// that rule's lanes become Mesa's fp16 NaN `0x7E00` ([`f16_exact`]); any
/// other NaN stays refused.
pub const PAST_END_NAN: u32 = 0x7FC0_7E00;

/// `f2f16` of a constant (NIR folds it), refused unless fp16 holds the
/// value exactly: then the rounding mode cannot matter.
pub fn f16_exact(bits: u32) -> Option<u16> {
    if bits == PAST_END_NAN {
        return Some(0x7E00);
    }
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0 && man == 0 {
        return Some(sign);
    }
    if exp == 0xff || exp == 0 {
        return None; /* inf, NaN, an fp32 subnormal (none is an fp16 value we take) */
    }
    let e = exp - 127;
    if (-14..=15).contains(&e) {
        /* normal: 10 mantissa bits */
        if man & 0x1fff != 0 {
            return None;
        }
        return Some(sign | (((e + 15) as u16) << 10) | (man >> 13) as u16);
    }
    if (-24..-14).contains(&e) {
        /* fp16 subnormal: the implicit one and the mantissa shifted */
        let full = man | 0x80_0000;
        let shift = 13 + (-14 - e) as u32;
        if full & ((1 << shift) - 1) != 0 {
            return None;
        }
        return Some(sign | (full >> shift) as u16);
    }
    None
}

/// `_mesa_float_to_half` (round to nearest even) of a constant whose fp16
/// value is normal, as GLSL's lower_precision converts a mediump
/// operation's constant operand (`lower_constant`, lower_precision.cpp:
/// 993-1010); None for one that is not (an infinity, a NaN, a subnormal or
/// an overflow), unless fp16 holds it exactly ([`f16_exact`]).
pub fn f16_rtne(bits: u32) -> Option<u16> {
    if let Some(h) = f16_exact(bits) {
        return Some(h);
    }
    let sign = ((bits >> 16) & 0x8000) as u16;
    let e = ((bits >> 23) & 0xff) as i32 - 127;
    let man = bits & 0x7f_ffff;
    if !(-14..=15).contains(&e) {
        return None;
    }
    let (q, r) = (((e + 15) as u32) << 10 | man >> 13, man & 0x1fff);
    let q = q + (r > 0x1000 || (r == 0x1000 && q & 1 == 1)) as u32;
    /* a carry into the exponent past 15 is an infinity */
    (q < 0x7c00).then_some(sign | q as u16)
}

/// The fp32 bits of the normal (or zero) fp16 value `h` ([`f16_rtne`]'s
/// results are such), exact.
pub fn f16_bits(h: u16) -> u32 {
    let sign = u32::from(h & 0x8000) << 16;
    let e = u32::from(h >> 10 & 0x1f);
    let man = u32::from(h & 0x3ff);
    if e == 0 && man == 0 {
        return sign;
    }
    sign | (e + 127 - 15) << 23 | man << 13
}

/// `_mesa_float_to_half` (util/half_float.c:57-133, round to nearest
/// even) of any constant but a NaN: what NIR's fold of `f2f16` leaves where
/// a highp constant meets a mediump colour. A tie goes to the even
/// mantissa; a value under fp16's normals rounds to a subnormal, to the
/// least normal or to a zero of its sign (an fp32 subnormal too); a value
/// past the greatest half, an infinity included, is the infinity of its
/// sign. None for a NaN other than [`PAST_END_NAN`] ([`f16_exact`]).
pub fn f16_mesa(bits: u32) -> Option<u16> {
    if bits == PAST_END_NAN {
        return Some(0x7E00);
    }
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0xff {
        return (man == 0).then_some(sign | 0x7c00);
    }
    if exp == 0 {
        return Some(sign); /* a zero, or an fp32 subnormal: "denorm float maps to 0 half" */
    }
    let e = exp - 127;
    if e > 15 {
        return Some(sign | 0x7c00);
    }
    /* the quotient in units of the result's last place and what is left:
     * a normal keeps 10 mantissa bits under its exponent, a value under
     * 2^-14 counts in units of 2^-24 (`lroundevenf((1 << 24) * |x|)`) */
    let (q, r, half) = if e >= -14 {
        (((e + 15) as u32) << 10 | man >> 13, man & 0x1fff, 0x1000)
    } else {
        let shift = (-1 - e) as u32;
        if shift > 25 {
            return Some(sign);
        }
        let full = man | 0x80_0000;
        (full >> shift, full & ((1 << shift) - 1), 1 << (shift - 1))
    };
    /* a carry runs into the exponent: 0x400 is the least normal, 0x7c00
     * the infinity */
    let q = q + (r > half || (r == half && q & 1 == 1)) as u32;
    Some(sign | q as u16)
}

pub use crate::shaderc::online::mali_codegen::MAX_VARYINGS;

/// The passes a kept loop runs at most when its count cannot be read from
/// the program (nir_fs.rs `loop_cap_limit`): the PowerVR's and the V3D's
/// `UNIFORM_LOOP_CAP` (the GC7000's `select::LOOP_CAP`), one number for
/// every back end.
pub const LOOP_CAP: u32 = crate::shaderc::online::powervr::unroll::UNIFORM_LOOP_CAP;

/// One generic varying where Mesa puts it: the front end's location, its
/// 32-bit components and its byte offset in a vertex's generic varyings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingAt {
    pub location: u8,
    pub comps: u8,
    pub offset: u16,
}

/// The generic varying layout Mesa's link gives a program's smooth float
/// varyings, in its order (`varying_matches_assign_locations`,
/// compiler/glsl/gl_nir_link_varyings.c:2820-2960): the varyings sorted by
/// packing order (`compute_packing_order`, :2695-2708: a vec4 first, then a
/// vec2, a float, a vec3), equal ones in declaration order, each from the
/// next free component. Two varyings may share a slot (GLSL's
/// `lower_packed_varyings`: the sort puts them together whenever a vec2, a
/// float or a vec3 follows one that is not a vec4), and Mesa's link then
/// keeps the components where the count puts them (`compact_varyings`), so
/// a varying's byte offset is 4 times its first component (measured:
/// sel_v_color_uv puts the vec2 at byte 16, sel_v_v4v4v2 the vec2 at 32,
/// and the shim's sel_v_packed the second of two vec2 at byte 8, both read
/// by one four-lane load).
///
/// `decls` are the stage's varyings in declaration order (location,
/// components): the producer's order decides (measured on the board's
/// GLSL path: two vec2 declared the other way round swap halves), so a
/// fragment shader that declares them in another order lays them out
/// otherwise, and the link compiles it again with its reads in the vertex
/// shader's order (link.rs `VaryingOrder`).
///
/// A matrix is declared once per column, and sorted by the components of
/// the whole matrix (`glsl_without_array(var->type)`, :2697): a mat2 as a
/// vec4, before a vec2 (the shim's mat2_v2b: `vec4(t.x, m[0].y, ..)` of a
/// `vec2 t` declared first loads m[0] in lanes 0-1, t in 2-3); `decls`
/// carry each declaration's GL type for it.
pub fn generic_layout(
    decls: impl Iterator<Item = (u8, u8, u16)>,
    out: &mut [VaryingAt; MAX_VARYINGS],
) -> Result<usize, MaliError> {
    let rank = |comps: u8| match comps % 4 {
        0 => 0,
        2 => 1,
        1 => 2,
        _ => 3,
    };
    let mut ranks = [0u8; MAX_VARYINGS];
    let mut n = 0;
    for (location, comps, gl_type) in decls {
        if n >= MAX_VARYINGS {
            return Err(MaliError::VaryingLocation);
        }
        if !(1..=4).contains(&comps) {
            /* the front end's varyings are 1 to 4 components */
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let r = rank(matrix_comps(gl_type).unwrap_or(comps));
        /* a stable insertion: after every one of the same or a lower rank */
        let at = ranks[..n].iter().position(|&x| x > r).unwrap_or(n);
        out.copy_within(at..n, at + 1);
        ranks.copy_within(at..n, at + 1);
        out[at] = VaryingAt { location, comps, offset: 0 };
        ranks[at] = r;
        n += 1;
    }
    let mut component = 0u16;
    for v in out[..n].iter_mut() {
        v.offset = 4 * component;
        component += v.comps as u16;
    }
    Ok(n)
}

/// The components of a float matrix type (`glsl_get_component_slots`);
/// None for any other type.
fn matrix_comps(gl_type: u16) -> Option<u8> {
    use crate::gl::consts as gl;
    Some(match gl_type as u32 {
        gl::GL_FLOAT_MAT2 => 4,
        gl::GL_FLOAT_MAT3 => 9,
        gl::GL_FLOAT_MAT4 => 16,
        gl::GL_FLOAT_MAT2x3 | gl::GL_FLOAT_MAT3x2 => 6,
        gl::GL_FLOAT_MAT2x4 | gl::GL_FLOAT_MAT4x2 => 8,
        gl::GL_FLOAT_MAT3x4 | gl::GL_FLOAT_MAT4x3 => 12,
        _ => return None,
    })
}

/// Emit `SPLIT v` into `n` scalars; returns them.
pub(super) fn split(p: &mut Prog<'_>, v: u16, n: usize) -> Result<[u16; 4], MaliError> {
    let mut d = [0u16; 4];
    let mut dests = [Dest::NULL; 4];
    for k in 0..n {
        d[k] = p.temp()?;
        dests[k] = Dest::ssa(d[k]);
    }
    p.push(Ins::new(Op::Split, &dests[..n], &[Src::ssa(v)]))?;
    Ok(d)
}

/// `lea_buf_pan` of the varying buffer's position/generic section: resource
/// table 61, buffer 0 (`pan_res_handle(61, 0)`, the `0x3d000000` constant,
/// pan_nir_lower_vs_outputs.c:64-72), index = the IDVS output buffer index
/// in r59 (`load_idvs_output_buf_index_pan`); the point size's at that
/// index plus 4 (`IADD_IMM.i32 r59, #4`, the attribs section).
fn lea(p: &mut Prog<'_>, psiz: bool) -> Result<[u16; 2], MaliError> {
    let index =
        if psiz { Src::ssa(alu(p, Op::IaddImmI32(4), &[Src::of(Idx::Reg(59))])?) } else { Src::of(Idx::Reg(59)) };
    let v = p.temp()?;
    let mut i = Ins::new(Op::LeaBufImm { table: 61, index: 0 }, &[Dest::ssa(v)], &[index]);
    i.dest[0] = Dest::ssa(v);
    p.push(i)?;
    let s = split(p, v, 2)?;
    Ok([s[0], s[1]])
}

/// `LD_ATTR_IMM` of attribute record `record` ([`nir::Nir::attribute_record`]:
/// vsattr_between's `b` at location 2 is record 1 when location 1 is not
/// read), vertex and instance id in r60/r61, and its SPLIT.
fn ld_attr(p: &mut Prog<'_>, record: u8, n: u8) -> Result<[u16; 4], MaliError> {
    let v = p.temp()?;
    p.push(Ins::new(
        Op::LdAttrImm { index: record, vecsize: n },
        &[Dest::ssa(v)],
        &[Src::of(Idx::Reg(60)), Src::of(Idx::Reg(61))],
    ))?;
    split(p, v, n as usize)
}

pub(super) fn alu(p: &mut Prog<'_>, op: Op, srcs: &[Src]) -> Result<u16, MaliError> {
    let v = p.temp()?;
    p.push(Ins::new(op, &[Dest::ssa(v)], srcs))?;
    Ok(v)
}

/// One uniform, or one element of a uniform array, in Mesa's packed block
/// ([`UboLayout`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UboRow {
    /// The front end's first dword.
    pub dword: u16,
    /// Mesa's first 32-bit word.
    pub word: u16,
    /// Its components, one front-end dword each.
    pub comps: u16,
    /// Two fp16 components a word (a mediump fragment shader's float
    /// uniform, `LowerPrecisionFloat16Uniforms`; `glsl_count_dword_slots`
    /// gives a 16-bit vector `DIV_ROUND_UP(components, 2)` dwords); else
    /// one fp32 or int32 component a word.
    pub halves: bool,
}

impl UboRow {
    pub const NONE: UboRow = UboRow { dword: 0, word: 0, comps: 0, halves: false };

    /// The 32-bit words the row takes.
    pub const fn words(&self) -> u16 {
        if self.halves {
            self.comps.div_ceil(2)
        } else {
            self.comps
        }
    }
}

/// Where the uniforms are in Mesa's block: the packed layout of the GL
/// driver's uniform storage (`PackedDriverUniformStorage`: one dword per
/// component, the stage's used uniforms in declaration order, nothing
/// aligned; measured: sel_u_float_vec4 puts the vec4 at word 1,
/// sel_u_vec3_float the float at word 3, sel_u_unused gives an unused
/// uniform no word). A fragment shader's mediump float uniform is fp16
/// there (`LowerPrecisionFloat16Uniforms`: two components a word,
/// sel_u_color), an int uniform one 32-bit word (uniidx_i: `fidx` at byte
/// 32 after `vec4 fcols[4]`'s 8 words, the block's `Size: 36`).
#[derive(Clone, Copy, Debug)]
pub struct UboLayout {
    rows: [UboRow; MAX_LAYOUT_ROWS],
    n: usize,
    /// The block's words through its last row: the exact bytes Mesa gives
    /// the UBO descriptor (`cfg.size`, pan_cmdstream.c:1438-1452) are
    /// `4 * words`.
    words: u16,
    /// Bit k % 32 of word k / 32: Mesa loads each word of row k alone
    /// ([`UboLayout::load_of`]): the row is an array's (an element) or a
    /// matrix (a column).
    split: [u32; MAX_LAYOUT_ROWS / 32],
    /// The loads of a vertex shader `nir_opt_load_store_vectorize` joins
    /// ([`UboLayout::vectorized`]): bit w % 32 of word w / 32 is set where
    /// such a load starts. They share no word, so a start bit and a word
    /// bit ([`UboLayout::load_word`]) per word of the block hold any number
    /// of them.
    ///
    /// In a layout of the shader NIR ([`UboLayout::shader_nir`]), the
    /// block's loads as the NIR keeps them at selection
    /// ([`UboLayout::from_loads`]), which may share words: one may start at
    /// each word, and its words less one, 0 to 3, are the two bits of its
    /// first word in [`UboLayout::load_word`] (the low one) and
    /// [`UboLayout::load_more`]. So they too are any number, as Mesa's push
    /// keeps a range per word and counts no loads (`bi_analyze_ranges`,
    /// bi_opt_push_ubo.c:37-41). Bits and not a byte a word, because the
    /// layout is copied along the compile's deepest stack
    /// (tests/mali_locals.rs bounds it) and the block has Mesa's 4096
    /// words ([`JOIN_WORDS`]).
    load_start: [u32; JOIN_WORDS / 32],
    /// Bit w % 32 of word w / 32: word w is in a load of
    /// [`UboLayout::load_start`]; in a layout of the shader NIR the low bit
    /// of a load's length, as said there.
    load_word: [u32; JOIN_WORDS / 32],
    /// The high bit of a load's length in a layout of the shader NIR
    /// ([`UboLayout::load_start`]).
    load_more: [u32; JOIN_WORDS / 32],
    /// The layout is the shader NIR's ([`UboLayout::from_loads`]), not a
    /// walk's.
    shader_nir: bool,
    /// Bit k % 32 of word k / 32: row k is a struct member's (a vertex
    /// shader's layout, [`UboLayout::vs`]); its split loads join.
    member: [u32; MAX_LAYOUT_ROWS / 32],
}

/// Bit `w` of a bit set of block words (bit w % 32 of word w / 32); a word
/// past the set is clear.
fn bit(set: &[u32], w: u16) -> bool {
    set.get(usize::from(w / 32)).is_some_and(|b| b & (1 << (w % 32)) != 0)
}

/// The struct variable a uniform row is a member of (`s` of `s[1].b[0].a`).
fn struct_var(name: &str) -> Option<&str> {
    let (base, _) = name.split_once('.')?;
    (!base.starts_with("gl_")).then(|| base.split_once('[').map_or(base, |(b, _)| b))
}

/// The words of the block whose loads [`UboLayout::vectorized`] names:
/// the words `fau::push_ubo` reads ([`super::fau::UBO_WORDS`]). A walk's
/// joins are within them ([`UboLayout::join_loads`]), and a load of the
/// shader NIR starting past them is [`MaliError::UboRowsFull`] as a read
/// of such a word is in the push.
const JOIN_WORDS: usize = super::fau::UBO_WORDS;

/// The loads [`UboLayout::join_loads`] reads, in word order: every word
/// of a [`MAX_LAYOUT_ROWS`] block alone at worst. Past them nothing
/// joins.
const JOIN_LOADS: usize = 256;

/// The rows one stage's layout holds: a mediump fragment shader's array
/// takes one row an element ([`UboLayout::fs16`]), so one array of up to
/// 256 elements fits and a longer one is [`MaliError::UboRowsFull`] (case
/// 166's `vec4 u_p[70]`, unitype_166b, is 70 rows that the program only
/// pushes; docs/notes/mali-ubo-rows.md).
pub const MAX_LAYOUT_ROWS: usize = 256;

/// The rows of a block the program loads from memory, which the record
/// keeps for the frame to upload (mod.rs `MaliShader::ubo`, src/mali
/// `StageMeta`); a layout that is only pushed is not kept. Every row the
/// layout holds: a vertex block makes one row a struct member (dEQP-GLES2
/// light_amount's light arrays, about 67 rows for 16dir), and a block past
/// [`MAX_LAYOUT_ROWS`] is already [`MaliError::UboRowsFull`] at its
/// layout.
pub const MAX_UBO_ROWS: usize = MAX_LAYOUT_ROWS;

impl UboLayout {
    pub const NONE: UboLayout = UboLayout {
        rows: [UboRow::NONE; MAX_LAYOUT_ROWS],
        n: 0,
        words: 0,
        split: [0; MAX_LAYOUT_ROWS / 32],
        load_start: [0; JOIN_WORDS / 32],
        load_word: [0; JOIN_WORDS / 32],
        load_more: [0; JOIN_WORDS / 32],
        shader_nir: false,
        member: [0; MAX_LAYOUT_ROWS / 32],
    };

    /// The rows the layout holds, one per uniform or array element (its
    /// use of [`MAX_LAYOUT_ROWS`]).
    pub fn rows(&self) -> usize {
        self.n
    }

    /// The layout of a block the program loads, which the record keeps for
    /// the frame: at most [`MAX_UBO_ROWS`] rows.
    pub fn kept(self) -> Result<UboLayout, MaliError> {
        if self.n > MAX_UBO_ROWS {
            return Err(MaliError::UboRowsFull);
        }
        Ok(self)
    }

    /// The rows, in block order.
    pub fn as_slice(&self) -> &[UboRow] {
        &self.rows[..self.n]
    }

    /// The block's bytes.
    pub fn bytes(&self) -> u32 {
        4 * u32::from(self.words)
    }

    fn push(&mut self, dword: u16, comps: u16, halves: bool) -> Result<(), MaliError> {
        if self.n >= self.rows.len() {
            return Err(MaliError::UboRowsFull);
        }
        let row = UboRow { dword, word: self.words, comps, halves };
        self.rows[self.n] = row;
        self.n += 1;
        self.words += row.words();
        Ok(())
    }

    /// Mesa loads each word of the row [`UboLayout::push`] made last alone
    /// ([`UboLayout::load_of`]).
    fn split_last(&mut self) {
        let k = self.n - 1;
        self.split[k / 32] |= 1 << (k % 32);
    }

    /// Uniform `u` of `comps` front-end dwords as its rows: one, or a
    /// matrix whose columns the front end pads (a mat3's stride of 4) one
    /// row a column, consecutive words in Mesa's block (vsmat3_highp's nine
    /// words; vsmat3_mediump's six, each column's third half alone with a
    /// zero pad half). An array's element or a matrix's column is a load of
    /// its own.
    fn push_uniform(
        &mut self,
        u: &crate::shaderc::online::ir::UniformDecl<'_>,
        comps: u16,
        halves: bool,
    ) -> Result<(), MaliError> {
        /* a matrix array: one row a column of each element, in order
         * (nir.rs `matrix_array`; fp16, each column from a word of its
         * own: deqp_vsuarr_init_mat4's 24 words) */
        if let Some((cols, rows, stride, elem)) = nir::matrix_array(u) {
            for e in 0..u.array_len {
                for c in 0..cols {
                    self.push(u.dword_off + e * elem + c * stride, rows, halves)?;
                    self.split_last();
                }
            }
            return Ok(());
        }
        match (nir::matrix_cols(u.gl_type), nir::array_element(u)) {
            (Some((cols, rows, stride)), _) if stride != rows => {
                for c in 0..cols {
                    self.push(u.dword_off + c * stride, rows, halves)?;
                    self.split_last();
                }
            }
            /* an array whose element does not follow the last one's word:
             * fp16 (each element from a word of its own, deqp_uniarray_*_const_vs)
             * or a vec3 the front end pads (an fp32 struct member's, packed
             * in Mesa's block, deqp_uniarray_struct) */
            (_, Some((stride, comps))) if halves || stride != comps => {
                for e in 0..u.array_len {
                    self.push(u.dword_off + e * stride, comps, halves)?;
                    self.split_last();
                }
            }
            _ => {
                self.push(u.dword_off, comps, halves)?;
                if u.array_len > 1 || is_matrix(u.gl_type) {
                    self.split_last();
                }
            }
        }
        Ok(())
    }

    /// A vertex shader's: the uniforms its program reads.
    pub fn vs(m: &Module<'_>, vs: &nir::Nir<'_>) -> Result<UboLayout, MaliError> {
        let mut l = UboLayout::NONE;
        let reads = |u: &crate::shaderc::online::ir::UniformDecl<'_>| {
            vs.order[..vs.len].iter().any(|&id| match vs.nodes[id as usize].kind {
                nir::Kind::Uniform { dword, .. } => dword >= u.dword_off && dword < u.dword_off + u.dwords.max(1),
                nir::Kind::UniformIdx { dword, .. } => dword == u.dword_off,
                _ => false,
            })
        };
        let in_block =
            |u: &&crate::shaderc::online::ir::UniformDecl<'_>| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK;
        for u in m.uniforms.iter().filter(in_block) {
            /* a struct variable's member the shader does not read keeps
             * its words when another member is read: Mesa's block holds
             * every member of a used struct uniform, packed
             * (deqp_unif2_arr_struct_array: `s[0].b[1].a` at word 6 beside
             * `s[0].b[1].b[0].x` at 7, one load); it is never pushed */
            let used = reads(u)
                || struct_var(u.name).is_some_and(|v| {
                    m.uniforms.iter().filter(in_block).any(|o| struct_var(o.name) == Some(v) && reads(o))
                });
            if !used {
                continue;
            }
            /* a float array read at a run-time index: one fp32 word an
             * element (uniarray_vs: `ui_two` at word 0, `u_arr` from word 1,
             * the varying program's `IADD_IMM.i32 #0x4`) */
            let (_, comps) = nir::uniform_of_stage(m, u.dword_off, true)?;
            /* an fp16 uniform (nir.rs `fp16_uniform`): two components a
             * word, the low first, a mat4 its columns in order with no
             * padding (vsfp16_19_hello: `transformationMatrix` in words
             * 6-13); each uniform starts a word, and the fp32 ones are not
             * mixed into those words (prec_19b) */
            let halves = vs.order[..vs.len].iter().any(|&id| {
                let nd = vs.nodes[id as usize];
                match nd.kind {
                    nir::Kind::Uniform { dword, .. } => {
                        nd.bits == 16 && dword >= u.dword_off && dword < u.dword_off + u.dwords.max(1)
                    }
                    /* an fp16 element read at a run-time index (nir.rs
                     * `uniform_idx16`): the array's fp16 rows */
                    nir::Kind::UniformIdx { dword, .. } => nd.bits == 16 && dword == u.dword_off,
                    _ => false,
                }
            });
            let first = l.n;
            l.push_uniform(u, comps, halves)?;
            if struct_var(u.name).is_some() {
                for k in first..l.n {
                    l.member[k / 32] |= 1 << (k % 32);
                }
            }
        }
        l.join_loads(vs);
        Ok(l)
    }

    /// `nir_opt_load_store_vectorize` on the uniform block's loads
    /// (bifrost_nir.c:298-310, in `bi_optimize_late`, which runs on the
    /// whole vertex shader before its IDVS variants are cut, :1277 then
    /// :1302-1305): two loads of constant offsets with no hole between
    /// them become one when the result is at most four components and its
    /// bytes at most the low load's alignment (`mem_vectorize_cb`,
    /// :182-199), the lowest first, each result tried with the next
    /// (nir_opt_load_store_vectorize.c `vectorize_sorted_entries`). The
    /// loads are those [`UboLayout::load_of`] names, each cut after its
    /// last word the shader reads (`nir_opt_shrink_vectors` runs before,
    /// bifrost_nir.c:286, and not again). An element's or a column's load
    /// is aligned to 4 bytes and joins nothing; an fp16 row has no
    /// reference and is left apart.
    ///
    /// What it changes is the push of a variant that reads part of a
    /// joined load: the whole of it ([`super::fau::push_ubo`]). Measured:
    /// deqp_varylink_va_multi3 and draw_multi, `u_coordScale` (word 0,
    /// read by the position program) and `u_colorScale` (word 1, by the
    /// varying program): the FAU is the viewport's six words, then both
    /// words, then the position program's constants, and the varying
    /// program reads `u3.w1`.
    fn join_loads(&mut self, vs: &nir::Nir<'_>) {
        const WORDS: usize = JOIN_WORDS;
        /* bit w % 32 of word w / 32: the shader reads word w */
        let mut read = [0u32; WORDS / 32];
        for &id in &vs.order[..vs.len] {
            for v in vs.nodes[id as usize].src {
                let nir::Val::Lane(n, c) = v else { continue };
                let nd = vs.nodes[n as usize];
                let nir::Kind::Uniform { dword, .. } = nd.kind else { continue };
                if nd.bits != 32 {
                    continue;
                }
                let Some(w) = self.word(dword + u16::from(c)) else { continue };
                if let Some(r) = read.get_mut(usize::from(w / 32)) {
                    *r |= 1 << (w % 32);
                }
            }
        }
        /* the loads in word order: (first word, words), None once joined
         * into an earlier one */
        let mut loads = [None::<(u16, u16)>; JOIN_LOADS];
        let mut nloads = 0;
        let mut w = 0u16;
        while usize::from(w) < WORDS.min(usize::from(self.words)) {
            let Some((first, n)) = self.load_of(w) else { break };
            let row = self.rows[..self.n].iter().position(|r| w >= r.word && w < r.word + r.words());
            /* a struct member's split row joins: its element's offset is a
             * constant (`nir_lower_uniforms_to_ubo` aligns the load by it) */
            let apart = row.is_none_or(|k| {
                self.rows[k].halves
                    || (self.split[k / 32] & (1 << (k % 32)) != 0 && self.member[k / 32] & (1 << (k % 32)) == 0)
            });
            let last = (first..first + n).rev().find(|&x| bit(&read, x));
            if let (false, Some(last), Some(l)) = (apart, last, loads.get_mut(nloads)) {
                *l = Some((first, last + 1 - first));
                nloads += 1;
            }
            w = (first + n).max(w + 1);
        }
        for i in 0..nloads {
            let Some(mut low) = loads[i] else { continue };
            let start = low;
            for high in loads[i + 1..nloads].iter_mut() {
                let Some(h) = *high else { continue };
                if h.0 != low.0 + low.1 {
                    break;
                }
                let words = low.1 + h.1;
                let align = if low.0 == 0 { u32::MAX } else { 4 << low.0.trailing_zeros() };
                if words > 4 || 4 * u32::from(words) > align {
                    continue;
                }
                low.1 = words;
                *high = None;
            }
            if low != start {
                /* within [`JOIN_WORDS`] (the loop above stops there) */
                self.mark_load(low.0, low.1);
            }
        }
    }

    /// The load `nir_opt_load_store_vectorize` made of the loads around
    /// Mesa's word `w` ([`UboLayout::join_loads`]): its first word and its
    /// words, pushed whole. None: the word's load is its own
    /// ([`UboLayout::load_of`]).
    pub fn vectorized(&self, w: u16) -> Option<(u16, u16)> {
        /* the loads share no word: the one holding `w` starts at the
         * nearest start at or before it and takes the words after it up
         * to a hole or the next start */
        if !bit(&self.load_word, w) {
            return None;
        }
        let first = (0..=w).rev().find(|&x| bit(&self.load_start, x))?;
        let end = (first + 1..JOIN_WORDS as u16)
            .find(|&x| !bit(&self.load_word, x) || bit(&self.load_start, x))
            .unwrap_or(JOIN_WORDS as u16);
        Some((first, end - first))
    }

    /// The layout is the shader NIR's: its loads are
    /// [`UboLayout::load_at`]'s, and each source names the load it reads
    /// by its first word.
    pub fn is_shader_nir(&self) -> bool {
        self.shader_nir
    }

    /// The words of the shader NIR's load that starts at word `w`.
    pub fn load_at(&self, w: u16) -> Option<u16> {
        (self.shader_nir && bit(&self.load_start, w))
            .then(|| 1 + u16::from(bit(&self.load_word, w)) + 2 * u16::from(bit(&self.load_more, w)))
    }

    /// Marks a load of [`UboLayout::vectorized`] of `words` words at
    /// `first`, the words within [`JOIN_WORDS`].
    fn mark_load(&mut self, first: u16, words: u16) {
        for x in first..first.saturating_add(words).min(JOIN_WORDS as u16) {
            let b = 1 << (x % 32);
            if x == first {
                self.load_start[usize::from(x / 32)] |= b;
            }
            self.load_word[usize::from(x / 32)] |= b;
        }
    }

    /// The layout of Mesa's default uniform block as the shader NIR has it
    /// at selection (docs/notes/mali-shader-nir.md, section 6.2 item 2),
    /// in place of [`UboLayout::vs`]'s walk:
    ///
    /// * `uniforms`: the block's variables, (name, first word, fp16), the
    ///   word being the variable's `driver_location` (the packed storage
    ///   counts it in dwords: deqp_unitype_vsmat3_light's mat4 at 12 after
    ///   a 12-word struct, its mat3 at 28). Each takes the rows
    ///   [`UboLayout::push_uniform`] gives the module's uniform of that
    ///   name, from that word: fp32 words, or two fp16 components a word
    ///   for a variable of a 16-bit type (a mediump fragment shader's,
    ///   `LowerPrecisionFloat16Uniforms`; alu_boolany's `f16vec4 u_v` at
    ///   word 4, two words). `gl_FbWposYTransform`, the state uniform
    ///   `st_nir_lower_wpos_ytransform` adds for gl_FragCoord's y
    ///   (`STATE_FB_WPOS_Y_TRANSFORM`), is no declared uniform: it takes
    ///   the four fp32 words [`UboLayout::fs32`] gives it, at its own
    ///   `driver_location`. Any other name the module does not
    ///   declare, or a uniform in a word an earlier one's rows take, is
    ///   [`MaliError::UniformType`]: the block is not the one the module
    ///   describes.
    /// * `loads`: the block's `load_ubo`s the variant keeps, (first word,
    ///   words), in word order, one a first word and of one to four words
    ///   ([`UboLayout::load_at`]). Two may share words: each is pushed
    ///   whole, a shared word with each of them. `bi_opt_push_ubo` pushes
    ///   the `sr_count` words of each load from its offset
    ///   (bi_opt_push_ubo.c:51-84 `bi_analyze_ranges`, :118-147
    ///   `bi_pick_ubo`), and the NIR's loads are already joined
    ///   (`nir_opt_load_store_vectorize`) and shrunk
    ///   (`nir_opt_shrink_vectors`). Any number of them, as Mesa's: the
    ///   push takes them in word order while the FAU has room for the next
    ///   one, and that load and every one after it stay `LD_PKA`s of the
    ///   block in memory (`bi_pick_ubo`'s return, bi_opt_push_ubo.c:133-135;
    ///   fau.rs `push_ubo`, `keep_loads`). A load starting past the words
    ///   the push reads ([`JOIN_WORDS`]) is [`MaliError::UboRowsFull`], as
    ///   its read is there.
    #[cfg(any(test, feature = "host-test", mali_snir))]
    pub fn from_loads(
        m: &Module<'_>,
        uniforms: &[(&str, u16, bool)],
        loads: &mut dyn Iterator<Item = (u16, u16)>,
    ) -> Result<UboLayout, MaliError> {
        let mut l = UboLayout::NONE;
        for &(name, word, halves) in uniforms {
            if name == FB_WPOS_Y_TRANSFORM_NAME {
                if halves || word < l.words {
                    return Err(MaliError::UniformType);
                }
                l.words = word;
                l.push(super::nir_fs::FB_WPOS_Y_TRANSFORM, 4, false)?;
                continue;
            }
            let u = m.uniforms.iter().find(|u| u.name == name).ok_or(MaliError::UniformType)?;
            if u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK || word < l.words {
                return Err(MaliError::UniformType);
            }
            let (_, comps) = super::nir_fs::uniform_extent(m, u.dword_off)?;
            l.words = word;
            l.push_uniform(u, comps, halves)?;
        }
        l.shader_nir = true;
        let mut next = 0;
        for (first, words) in loads {
            if !(1..=4).contains(&words) || first < next {
                return Err(MaliError::Defect(super::Defect::IrIndex));
            }
            if usize::from(first) >= JOIN_WORDS {
                return Err(MaliError::UboRowsFull);
            }
            let (at, b) = (usize::from(first / 32), first % 32);
            l.load_start[at] |= 1 << b;
            l.load_word[at] |= u32::from((words - 1) & 1) << b;
            l.load_more[at] |= u32::from((words - 1) >> 1) << b;
            next = first + 1;
        }
        Ok(l)
    }

    /// The program reads the block from memory (a [`nir::Kind::UniformIdx`]
    /// node, Mesa's `LD_PKA`): the frame uploads it (`ubo_mask` bit 0).
    pub fn loaded(g: &nir::Nir<'_>) -> bool {
        g.order[..g.len].iter().any(|&id| matches!(g.nodes[id as usize].kind, nir::Kind::UniformIdx { .. }))
    }

    /// A highp fragment shader's: the uniforms its graph reads, fp32 words
    /// as the vertex shader's ([`UboLayout::vs`]), a vec4 array as its
    /// elements in a row (nir_fs.rs `uniform_extent`).
    pub fn fs32(m: &Module<'_>, fs: &nir::Nir<'_>) -> Result<UboLayout, MaliError> {
        let mut l = UboLayout::NONE;
        for u in m.uniforms.iter().filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
            let used = fs.order[..fs.len].iter().any(|&id| match fs.nodes[id as usize].kind {
                nir::Kind::Uniform { dword, .. } => dword >= u.dword_off && dword < u.dword_off + u.dwords.max(1),
                nir::Kind::UniformIdx { dword, .. } => dword == u.dword_off,
                _ => false,
            });
            if !used {
                continue;
            }
            /* a float array read at a run-time index: one fp32 word an
             * element (uniarray_highp: the four ints at words 0-3, `u_arr`
             * from word 4, `IADD_IMM.i32 #0x10`) */
            let (_, comps) = super::nir_fs::uniform_extent(m, u.dword_off)?;
            l.push_uniform(u, comps, false)?;
        }
        /* gl_FbWposYTransform, a vec4 state slot after the declared
         * uniforms (`_mesa_add_state_reference` appends it to the
         * parameters st_nir_assign_uniform_locations lays out) */
        let wpos = super::nir_fs::FB_WPOS_Y_TRANSFORM;
        let reads = |id: &u16| matches!(fs.nodes[*id as usize].kind, nir::Kind::Uniform { dword, .. } if dword == wpos);
        if fs.order[..fs.len].iter().any(reads) {
            l.push(wpos, 4, false)?;
        }
        Ok(l)
    }

    /// A mediump fragment shader's: the uniforms its graph reads, each
    /// float, vec2, vec3 or vec4 as fp16 halves (two a word), an int as one
    /// word, a vec4 array as one row per element (two words each, the
    /// stride of Mesa's `load_ubo(0, index * 8)`, uniidx_i), a float array
    /// as one row per element, each its own word (the fp16 element in the
    /// low half of a dword slot, the stride of Mesa's `load_ubo(0, base +
    /// index * 4)`, case108_uniidx's `vec4[2] uniform_0`), in declaration
    /// order. `highp` names a uniform declared at the other precision, which
    /// Mesa keeps fp32: refused ([`MaliError::FsUniform`]), as is any other
    /// type (no reference draws it).
    pub fn fs16(m: &Module<'_>, fs: &nir::Nir<'_>, highp: &dyn Fn(&str) -> bool) -> Result<UboLayout, MaliError> {
        use crate::gl::consts::{
            GL_BOOL, GL_BOOL_VEC2, GL_BOOL_VEC3, GL_BOOL_VEC4, GL_FLOAT, GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4,
            GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4, GL_INT, GL_INT_VEC2, GL_INT_VEC3, GL_INT_VEC4,
            GL_UNSIGNED_INT, GL_UNSIGNED_INT_VEC2, GL_UNSIGNED_INT_VEC3, GL_UNSIGNED_INT_VEC4,
        };
        let mut l = UboLayout::NONE;
        for u in m.uniforms.iter().filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
            let end = u.dword_off + u.dwords.max(1);
            let used = fs.order[..fs.len].iter().any(|&id| match fs.nodes[id as usize].kind {
                nir::Kind::Uniform { dword, .. } => dword >= u.dword_off && dword < end,
                nir::Kind::UniformIdx { dword, .. } => dword == u.dword_off,
                _ => false,
            });
            if !used {
                continue;
            }
            let (comps, halves) = match u.gl_type as u32 {
                GL_INT | GL_BOOL => (1, false),
                /* a bvec's lanes are 32-bit words, as a bool's (intbool_76_boolany);
                 * an ivec's too (`caps->int16` is false, pan_screen.c:591:
                 * lower_precision narrows no integer; fsivec4's `u2.w0`,
                 * `u2.w1`; deqp_intval_reslib_mixed_fs's `uniform ivec3
                 * ref_out0`, `ICMP_OR.u32.eq.m1 r1, r1^, u2.w1, 0x0`) */
                GL_BOOL_VEC2 | GL_INT_VEC2 => (2, false),
                GL_BOOL_VEC3 | GL_INT_VEC3 => (3, false),
                GL_BOOL_VEC4 | GL_INT_VEC4 => (4, false),
                /* a uint and a uvec the same 32-bit words as an int's
                 * (deqp_sweep226_negapi_uni's `uniform uvec4 uvec4_f`:
                 * `U32_TO_F32 r4, u5.w0`) */
                GL_UNSIGNED_INT => (1, false),
                GL_UNSIGNED_INT_VEC2 => (2, false),
                GL_UNSIGNED_INT_VEC3 => (3, false),
                GL_UNSIGNED_INT_VEC4 => (4, false),
                GL_FLOAT => (1, true),
                /* an array of them too, one element from a word of its own
                 * (deqp_uniarray_vec2_const_fs, vec3_const_fs) */
                GL_FLOAT_VEC2 => (2, true),
                GL_FLOAT_VEC3 => (3, true),
                GL_FLOAT_VEC4 => (4, true),
                /* a mat4: its columns in order as halves, each column a
                 * load of its own (gm2_fsarith_1's `nm`: `FMA.v2f16 r2,
                 * u2.w0, r0.h11, u2.w1`), as the vertex stage's fp16 matrix
                 * ([`UboLayout::vs`]) */
                GL_FLOAT_MAT4 => (16, true),
                /* a mat2 one word a column, a mat3 two (its third half
                 * alone, a zero pad half): fsmat2_mediump, fsmat3_mediump
                 * ([`UboLayout::push_uniform`]) */
                GL_FLOAT_MAT2 => (4, true),
                GL_FLOAT_MAT3 => (9, true),
                _ => return Err(MaliError::FsUniform),
            };
            /* a float uniform Mesa keeps fp32 (declared highp, a struct's
             * member, gl_DepthRange's): one word a component, read at 32
             * bits and narrowed (nir_fs.rs, `FsPrecision::fp32_uniforms`;
             * fshighp_color's `V2F32_TO_V2F16 r0, u2.w0, u2.w1`); an array
             * of one has no reference */
            let halves = if halves && highp(u.name) {
                /* a struct member's array is fp32 ([`UboLayout::push_uniform`],
                 * deqp_uniarray_struct_member_fs), and so is a highp float
                 * array, each element a word of its own
                 * (deqp_stateq_uniform_types_float_arr's `uniformValue[1]`:
                 * `FADD.f32 r0.h0, u2.w0, 0x0.neg`); a highp vector array
                 * has no reference */
                if u.array_len > 1 && !u.name.contains('.') && u.gl_type as u32 != GL_FLOAT {
                    return Err(MaliError::FsUniform);
                }
                false
            } else {
                halves
            };
            /* a matrix array: an element's columns as the matrix's own
             * rows, element after element (deqp_fsunif_arr_mat4's `mediump
             * mat4 u_var[3]`: `u2.w0` to `u13.w1`, a column two words) */
            if let (Some((cols, rows, stride)), true) = (nir::matrix_cols(u.gl_type), u.array_len > 1) {
                let n = u.array_len;
                /* in 32 bits: the products of an array of another shape can
                 * pass a u16; one of this shape is `u.dwords` long */
                let (all, dwords) = (u32::from(n) * u32::from(cols), u32::from(u.dwords));
                if dwords != all * u32::from(stride) && dwords != (all - 1) * u32::from(stride) + u32::from(rows) {
                    return Err(MaliError::FsUniform);
                }
                for c in 0..n * cols {
                    l.push(u.dword_off + c * stride, rows, halves)?;
                    l.split_last();
                }
                continue;
            }
            if is_matrix(u.gl_type) || (u.array_len > 1 && !halves) {
                l.push_uniform(
                    u,
                    if halves { comps } else { super::nir_fs::uniform_extent(m, u.dword_off)?.1 },
                    halves,
                )?;
                continue;
            }
            /* the element's front-end stride: a vec3's is 4 */
            let stride = nir::array_element(u).map_or(comps, |(s, _)| s);
            for e in 0..u.array_len.max(1) {
                l.push(u.dword_off + e * stride, comps, halves)?;
                /* as the other two layouts mark them; a struct's member too:
                 * Mesa loads each word of it the shader reads alone
                 * (linkage.uniform_struct_partial_vec4's `val.b.y` is the
                 * FAU word `u2.w0`, `val.b.x` is not pushed) */
                if u.array_len > 1 || is_matrix(u.gl_type) || u.name.contains('.') {
                    l.split_last();
                }
                /* a struct's member: its word's load is split only after
                 * `nir_opt_vectorize` ([`UboLayout::struct_word`]) */
                if u.array_len <= 1 && !is_matrix(u.gl_type) && struct_var(u.name).is_some() {
                    let k = l.n - 1;
                    l.member[k / 32] |= 1 << (k % 32);
                }
            }
        }
        /* gl_FbWposYTransform, as [`UboLayout::fs32`] places it: a state
         * slot, no declared mediump uniform, so its words stay fp32
         * (prec_84.expect.json: `FMA.f32 r1, r1^, u2.w0, u2.w1`, the words
         * 1.0 and 0.0, before the fp16 constant pair `u3.w0`) */
        let wpos = super::nir_fs::FB_WPOS_Y_TRANSFORM;
        let reads = |id: &u16| matches!(fs.nodes[*id as usize].kind, nir::Kind::Uniform { dword, .. } if dword == wpos);
        if fs.order[..fs.len].iter().any(reads) {
            l.push(wpos, 4, false)?;
        }
        Ok(l)
    }

    /// Word `w` is a struct member's (a vertex shader's layout, and a
    /// mediump fragment shader's member that is no array or matrix): Mesa
    /// loads the struct's members as one before `bifrost_postprocess_nir`
    /// splits the loads, so `nir_opt_vectorize` sees their words as lanes
    /// of one load (deqp_newtext_texlanes_struct_sampler_nested's
    /// `V2F32_TO_V2F16 r1, u2.w1, u2.w0` of `s.b.b.x` and `s.a`).
    pub fn struct_word(&self, w: u16) -> bool {
        self.rows[..self.n]
            .iter()
            .position(|r| w >= r.word && w < r.word + r.words())
            .is_some_and(|k| self.member[k / 32] & (1 << (k % 32)) != 0)
    }

    /// The row that holds front-end dword `dword`.
    fn row(&self, dword: u16) -> Option<&UboRow> {
        self.rows[..self.n].iter().find(|r| dword >= r.dword && dword < r.dword + r.comps)
    }

    /// Mesa's word of a front-end dword (a 32-bit row; a halves row's word
    /// holds two dwords, [`UboLayout::half`]).
    pub fn word(&self, dword: u16) -> Option<u16> {
        self.row(dword).map(|r| r.word + if r.halves { (dword - r.dword) / 2 } else { dword - r.dword })
    }

    /// The word and half (0: low, 1: high) of a front-end dword in a halves
    /// row, and the row's first word (the `load_ubo` the push counts from).
    pub fn half(&self, dword: u16) -> Option<(u16, u8, u16)> {
        let r = self.row(dword).filter(|r| r.halves)?;
        let k = dword - r.dword;
        Some((r.word + k / 2, (k % 2) as u8, r.word))
    }

    /// The component count of the row that holds front-end dword `dword`
    /// (1 for a float uniform or a float array's element).
    pub fn row_comps(&self, dword: u16) -> Option<u16> {
        self.row(dword).map(|r| r.comps)
    }

    /// The words of the `load_ubo` that reads Mesa's word `w` once
    /// `bifrost_postprocess_nir` has split the loads (bifrost_nir.c:1009-1017,
    /// `nir_lower_mem_access_bit_sizes` with `mem_access_size_align_cb`,
    /// :776-835): its first word and its word count, before
    /// `nir_opt_shrink_vectors` (bifrost_nir.c:286) takes off its lanes
    /// past the last one read (never its first ones: `shrink_start` is
    /// false). `bi_opt_push_ubo` pushes each load from its first word
    /// (bi_opt_push_ubo.c:61-95, :120-147; fau.rs [`super::fau::push_ubo`]).
    ///
    /// st lowers a uniform read to one `load_ubo` of the uniform, or of an
    /// array element or a matrix column (st_glsl_to_nir.cpp:700-715,
    /// `nir_lower_uniforms_to_ubo`). Its alignment is what the callback
    /// splits by (nir_lower_uniforms_to_ubo.c:86-98):
    ///
    /// * a whole uniform's offset is a constant there, so the alignment is
    ///   the offset's own: a load whose bytes round up to more than that is
    ///   cut into pieces of the alignment's size, each piece's start
    ///   aligned to its own (`required_align`, bifrost_nir.c:794-799);
    ///   measured: a highp vec4 at byte 0 read at `.z` alone is one
    ///   three-word load, at byte 4 (after a float) a load of bytes 8-15,
    ///   at byte 8 (after a vec2) a load of bytes 16-23; a mediump vec4 at
    ///   byte 0 one two-word load, at byte 4 a load a word, a mediump vec3
    ///   at byte 4 a word and a half (tools/mali/testdata/uniload_*);
    /// * an element's or a column's offset is not, so the alignment is 4
    ///   and every word is its own load (femtovg's `frag[10].x` and
    ///   `frag[10].z`, fvg_fill_image_nodiscard_noscissor; a mat4's
    ///   `m[1].z` alone, uniload_vs_mat4z).
    pub fn load_of(&self, w: u16) -> Option<(u16, u16)> {
        let k = self.rows[..self.n].iter().position(|r| w >= r.word && w < r.word + r.words())?;
        if self.split[k / 32] & (1 << (k % 32)) != 0 {
            return Some((w, 1));
        }
        let r = self.rows[k];
        let (start, bytes) = (4 * u32::from(r.word), u32::from(r.comps) * if r.halves { 2 } else { 4 });
        let (mut at, mut left) = (start, bytes);
        while left > 0 {
            /* `nir_combined_align` of the piece's start; offset 0 is
             * NIR_ALIGN_MUL_MAX's */
            let align = if at == 0 { 1 << 30 } else { 1 << at.trailing_zeros() };
            let mut size = left.min(16);
            if align < size.next_power_of_two() {
                size = align;
            }
            let (first, end) = (at / 4, (at + size).div_ceil(4));
            if u32::from(w) < end {
                return Some((first as u16, (end - first) as u16));
            }
            at += size;
            left -= size;
        }
        None
    }

    /// What Mesa's word `w` holds, as a push word.
    pub fn fau(&self, w: u16) -> Option<FauWord> {
        let r = self.rows[..self.n].iter().find(|r| w >= r.word && w < r.word + r.words())?;
        if r.halves {
            let k = 2 * (w - r.word);
            return Some(FauWord::UniformHalves { lo: r.dword + k, hi: (k + 1 < r.comps).then_some(r.dword + k + 1) });
        }
        if r.dword == super::nir_fs::FB_WPOS_Y_TRANSFORM {
            return Some(FauWord::FbWposYTransform((w - r.word) as u8));
        }
        Some(FauWord::Uniform { dword: r.dword + (w - r.word) })
    }
}

/// The name of the state uniform of gl_FragCoord's y transform
/// (`STATE_FB_WPOS_Y_TRANSFORM`, st_glsl_to_nir.cpp:395-435), as the
/// shader NIR's `decl_var` names it ([`UboLayout::from_loads`]).
#[cfg(any(test, feature = "host-test", mali_snir))]
pub const FB_WPOS_Y_TRANSFORM_NAME: &str = "gl_FbWposYTransform";

/// A GL matrix type: st loads it a column at a time ([`UboLayout::load_of`]).
fn is_matrix(gl_type: u16) -> bool {
    use crate::gl::consts::{
        GL_FLOAT_MAT2x3, GL_FLOAT_MAT2x4, GL_FLOAT_MAT3x2, GL_FLOAT_MAT3x4, GL_FLOAT_MAT4x2, GL_FLOAT_MAT4x3,
        GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4,
    };
    matches!(
        u32::from(gl_type),
        GL_FLOAT_MAT2
            | GL_FLOAT_MAT3
            | GL_FLOAT_MAT4
            | GL_FLOAT_MAT2x3
            | GL_FLOAT_MAT2x4
            | GL_FLOAT_MAT3x2
            | GL_FLOAT_MAT3x4
            | GL_FLOAT_MAT4x2
            | GL_FLOAT_MAT4x3
    )
}

/// One section's stores: `lea_buf`, then per word `addr + 4k` and a
/// 32-bit store (pan_nir_lower_vs_outputs.c:57-103, with
/// `nir_lower_mem_access_bit_sizes` splitting the store,
/// bifrost_nir.c:1009-1017). The address of word k > 0 is `SHADDX.s64
/// (4k, 0), lea` (`lea, (4k, 0)` for an output's first word,
/// [`nir::Kind::Addr`]) with the `lea` pair collected once (CSE).
#[derive(Clone, Copy)]
struct Out {
    lea: [u16; 2],
    la: Option<u16>,
    access: Access,
    /// A 16-bit store (the fp16 point size).
    half: bool,
}

/// `addr + 4k` of word `k`: its two halves.
fn address(p: &mut Prog<'_>, o: &mut Out, k: u8, swapped: bool) -> Result<[u16; 2], MaliError> {
    let c = p.temp()?;
    p.push(Ins::new(Op::Collect, &[Dest::ssa(c)], &[Src::of(Idx::Const(4 * k as u32)), Src::of(Idx::Const(0))]))?;
    let la = match o.la {
        Some(v) => v,
        None => {
            let v = p.temp()?;
            p.push(Ins::new(Op::Collect, &[Dest::ssa(v)], &[Src::ssa(o.lea[0]), Src::ssa(o.lea[1])]))?;
            o.la = Some(v);
            v
        }
    };
    let a = p.temp()?;
    let srcs = if swapped { [Src::ssa(la), Src::ssa(c)] } else { [Src::ssa(c), Src::ssa(la)] };
    p.push(Ins::new(Op::ShaddxS64, &[Dest::ssa(a)], &srcs))?;
    let s = split(p, a, 2)?;
    Ok([s[0], s[1]])
}

fn store(p: &mut Prog<'_>, o: &Out, at: [u16; 2], data: Src) -> Result<(), MaliError> {
    /* a FAU word read by a staging source is copied by a move first */
    let data = match data.idx {
        Idx::Ubo { .. } | Idx::Sysval(..) => Src::ssa(alu(p, Op::MovI32, &[data])?),
        _ => data,
    };
    let op = if o.half { Op::StoreI16 { access: o.access } } else { Op::StoreI32 { access: o.access } };
    p.push(Ins::new(op, &[], &[data, Src::ssa(at[0]), Src::ssa(at[1])]))?;
    Ok(())
}

/// One IDVS variant of a vertex shader (bifrost_compile.c:4374-4399): the
/// program's nodes the stores of output `out` need (0: the position
/// variant, 1: the varying variant), in the program's order, each as the
/// BIR Mesa selects for it (bifrost_compile.c `bi_emit_alu`,
/// `bi_emit_intrinsic`):
///
/// * `load_input`: `LD_ATTR_IMM` of the lanes the program reads, and its
///   SPLIT; `load_ubo` and the sysval loads: FAU words (`bi_opt_push_ubo`
///   pushes them);
/// * an ALU operation: the row of `bi_emit_alu` it is (emit.rs); the
///   passes after selection fold its modifiers and immediates (opt.rs).
pub fn vs_variant(
    p: &mut Prog<'_>,
    vs: &mut nir::Nir<'_>,
    out: u8,
    ubo: &UboLayout,
    scratch: &Arena<'_>,
) -> Result<(), MaliError> {
    /* a kept loop the variant needs: its blocks, as the fragment's
     * (nir_fs.rs `select_highp`, the edges in `emit_if`'s and `emit_loop`'s
     * order, bifrost_compile.c:3697-3770); a variant that does not need it
     * is one block ([`nir::variant_dce`]) */
    let blocks = nir::variant_dce(vs, out)?;
    if blocks {
        for _ in 1..vs.nblocks {
            p.new_block()?;
        }
        /* a block nothing refers to after the flattening is dead
         * (`merge_block` left it empty; nir.rs `VsLadder`'s flattened
         * `if`s), as the fragment's */
        for b in 1..vs.nblocks {
            let referenced = vs
                .live_ifs()
                .any(|r| [r.before, r.then_first, r.then_last, r.else_first, r.else_last, r.after].contains(&b))
                || vs.loops[..vs.nloops].iter().any(|r| [r.pre, r.header, r.latch, r.exit].contains(&b))
                || vs.order[..vs.len].iter().any(|&id| vs.block[id as usize] == b);
            p.blocks[b as usize].dead = !referenced;
        }
        for seq in 0..vs.nseq {
            if let Some(r) = vs.ifs[..vs.nifs].iter().find(|r| r.live && r.seq == seq) {
                match r.brk {
                    Some(lp) => p.add_successor(r.then_last, vs.loops[lp as usize].exit)?,
                    None => p.add_successor(r.then_last, r.after)?,
                }
                p.add_successor(r.else_last, r.after)?;
                p.add_successor(r.before, r.else_first)?;
                p.add_successor(r.before, r.then_first)?;
            }
            if let Some(r) = vs.loops[..vs.nloops].iter().find(|r| r.seq == seq) {
                p.add_successor(r.pre, r.header)?;
                p.add_successor(r.latch, r.header)?;
            }
        }
    }
    let lanes = scratch.alloc_filled(nir::MAX_NODES, [Src::NULL; 4]).map_err(|_| MaliError::OutOfScratch)?;
    let mut outs = [None::<Out>; 3];
    let src = |lanes: &[[Src; 4]], v: nir::Val| -> Result<Src, MaliError> {
        match v {
            nir::Val::Const(c) => Ok(Src::of(Idx::Const(c))),
            /* a 16-bit operation's lane: its half of the one value (the low
             * one of a scalar, lane `c`'s of a vector of two), as nir_fs.rs
             * `src32` reads it; a vector's user that reads it whole sets
             * `.h01` below (a mediump local's fp16 arithmetic, nir.rs
             * `vs_alu16`; deqp_intval_opvs_add_int_highp's `F16_TO_F32 r1,
             * r0.h0` and `r0, r0^.h1`) */
            nir::Val::Lane(n, c)
                if matches!(vs.nodes[n as usize].kind, nir::Kind::Alu(_) | nir::Kind::Phi)
                    && vs.nodes[n as usize].bits == 16 =>
            {
                let s = lanes[n as usize][0];
                if s.idx == Idx::Null {
                    return Err(MaliError::Defect(super::Defect::IrIndex));
                }
                Ok(s.swz(if vs.nodes[n as usize].width == 2 && c == 1 { Swz::H11 } else { Swz::H00 }))
            }
            nir::Val::Lane(n, c) => {
                let s = lanes[n as usize][c as usize & 3];
                if s.idx == Idx::Null {
                    return Err(MaliError::Defect(super::Defect::IrIndex));
                }
                Ok(s)
            }
            /* a 16-bit node's first word through a swizzle: an fp16
             * uniform's lanes 0 and 1 whole, or one lane in both halves
             * (nir.rs `vs_pair16`; deqp_unitype_vsmat2_mediump's `FADD.v2f16
             * r1, u5.w1, r0.h00`) */
            nir::Val::Pair(n, swz) if vs.nodes[n as usize].bits == 16 => {
                let s = lanes[n as usize][0];
                if s.idx == Idx::Null {
                    return Err(MaliError::Defect(super::Defect::IrIndex));
                }
                Ok(s.swz(swz))
            }
            nir::Val::Undef | nir::Val::Pair(..) => Err(MaliError::Defect(super::Defect::IrIndex)),
        }
    };
    /* a vec4 array read's offset until its load: `nir_opt_move` moves a
     * `load_ubo` down to its first reader (bifrost_nir.c:375-381;
     * unitype_100.expect.json's varying program: the offset, the look-up,
     * then `LD_PKA.i64`) */
    let stored = scratch.alloc_filled(nir::MAX_NODES, None::<u16>).map_err(|_| MaliError::OutOfScratch)?;
    let pending = scratch.alloc_filled(nir::MAX_NODES, None::<u16>).map_err(|_| MaliError::OutOfScratch)?;
    /* the nodes block by block, each block's in the program's order (a
     * pass that moved a node before a user of another block leaves it in
     * its own block) */
    let order = scratch.alloc_filled(vs.len, 0u16).map_err(|_| MaliError::OutOfScratch)?;
    order.copy_from_slice(&vs.order[..vs.len]);
    if blocks {
        /* stable, in place: `sort_by_key` needs `alloc`, which the image's
         * no_std build lacks (an insertion sort; a program is at most
         * MAX_NODES nodes) */
        for i in 1..order.len() {
            let id = order[i];
            let mut j = i;
            while j > 0 && vs.block[order[j - 1] as usize] > vs.block[id as usize] {
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = id;
        }
    }
    /* a loop header's phis read the body's last values, made later:
     * filled once the body is selected */
    let mut late = [(0u16, nir::Val::Undef); nir::MAX_LOCALS + 1];
    let mut nlate = 0;
    let mut block = 0u8;
    for &id in order.iter() {
        let id = id as usize;
        if !vs.live[id] {
            continue;
        }
        while blocks && block < vs.block[id] {
            vs_end_block(p, vs, lanes, block)?;
            block += 1;
            p.cur = block;
        }
        let nd = vs.nodes[id];
        for v in nd.src {
            let nir::Val::Lane(n, _) = v else { continue };
            let Some(off) = pending[n as usize].take() else { continue };
            /* an fp16 element (nir.rs `uniform_idx16`): its words, each
             * lane its half (`LD_PKA.i32` of a vec2, `.i48` of a vec3,
             * `.i64` of a vec4; deqp_uniarray_dyn_vec{2,3,4}_vs) */
            if let nir::NirNode { kind: nir::Kind::UniformIdx { comps, .. }, bits: 16, .. } = vs.nodes[n as usize] {
                let w = idx16_fetch(p, off, comps)?;
                for c in 0..comps as usize {
                    let swz = if c % 2 == 0 { Swz::H00 } else { Swz::H11 };
                    lanes[n as usize][c] = Src::ssa(w[c / 2]).swz(swz);
                }
                continue;
            }
            let (lo, cnt) = lanes_read(vs, n)?;
            let w = vec4_fetch(p, off, lo, cnt, &mut 0)?;
            for c in 0..cnt as usize {
                lanes[n as usize][lo as usize + c] = Src::ssa(w[c]);
            }
        }
        match nd.kind {
            nir::Kind::Input { loc, comps } => {
                let s = ld_attr(p, vs.attribute_record(loc)?, comps)?;
                for c in 0..comps as usize {
                    lanes[id][c] = Src::ssa(s[c]);
                }
            }
            /* an fp16 uniform's lanes: each its half of the load's words
             * (`u4.w1.h1`, vsfp16_19_hello.expect.json), which the lane's
             * `f2f32` reads */
            nir::Kind::Uniform { dword, comps } if nd.bits == 16 => {
                let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                for c in 0..comps {
                    let (w, half, _) =
                        ubo.half(dword + u16::from(c)).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                    let swz = if half == 0 { Swz::H00 } else { Swz::H11 };
                    lanes[id][c as usize] = Src::of(Idx::Ubo { base, comp: (w - base) as u8 }).swz(swz);
                }
            }
            nir::Kind::Uniform { dword, comps }
                if !blocks && comps == 1 && nd.bits == 32 && lone_uniform(vs, id, dword) =>
            {
                /* `nir_opt_move` leaves a one-lane load whose neighbours
                 * `nir_opt_load_store_vectorize` does not merge where it is
                 * read first; the move a store needs is made there, ahead of
                 * the arithmetic read after it (the FMA's operand order in
                 * deqp_constrnd_sqrtexp2_gen's varying program: the scheduler
                 * takes the move first from the creation order) */
                let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                lanes[id][0] = Src::of(Idx::Ubo { base, comp: 0 });
                stored[id] = Some(alu(p, Op::MovI32, &[lanes[id][0]])?);
            }
            nir::Kind::Uniform { dword, comps } => {
                /* the words Mesa pushes for them are the layout's rule
                 * (`UboLayout::load_of`): an array element's lanes alone
                 * (varyconst_150_a.expect.json pushes `u_p[58].y` without
                 * `u_p[58].x`), a vec4 at byte 0 from its x (sel_u_yz) */
                let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                for c in 0..comps {
                    lanes[id][c as usize] = Src::of(Idx::Ubo { base, comp: c });
                }
            }
            nir::Kind::Sysval(sv) => {
                for c in 0..3u8 {
                    lanes[id][c as usize] = Src::of(Idx::Sysval(sv, c));
                }
            }
            /* the register itself; [`preloads`] makes its `MOV.i32` */
            nir::Kind::Preload { reg } => lanes[id][0] = Src::of(Idx::Reg(reg)),
            /* a 16-bit `vec2` of two constants: one word of the two halves,
             * no instruction (`nir_opt_constant_folding`; nir.rs
             * `vs_const_mat16`, deqp_fmares_k6_const_mediump_mat2_vec2's
             * `FMA.v2f16 r1, u5.w1, r0.h11, 0x0.neg`, u5.w1 = 0x3666bc00) */
            nir::Kind::Alu(nir::Alu::Vec2)
                if nd.bits == 16 && matches!(nd.src, [nir::Val::Const(_), nir::Val::Const(_), _]) =>
            {
                let [nir::Val::Const(lo), nir::Val::Const(hi), _] = nd.src else {
                    return Err(MaliError::Defect(super::Defect::IrIndex));
                };
                lanes[id][0] = Src::of(Idx::Const(lo & 0xffff | hi << 16));
            }
            nir::Kind::Alu(op) => {
                let mut s = [Src::NULL; 3];
                /* an `f2f16` of two lanes reads both 32-bit words
                 * (`V2F32_TO_V2F16`, nir.rs `vs_narrow_input`) */
                let arity = if op == nir::Alu::F2f16 && nd.width == 2 { 2 } else { op.arity() };
                for (k, x) in s.iter_mut().enumerate().take(arity) {
                    let v = nd.src[k];
                    *x = src(lanes, v)?;
                    /* an fp16 operation's sources (nir.rs `vs_alu16`, as
                     * nir_fs.rs `select_highp` reads them): a vector of two
                     * read whole, a constant's half in both lanes
                     * (`bi_alu_src_index`; `FMA.v2f16 r0, r0^, 0x2E660000.h11,
                     * 0x38000000.h11`) */
                    if nd.bits == 16 && op != nir::Alu::F2f16 {
                        /* a `vec2` reads its sources one half each, a lane
                         * of a two-lane node too (`MKVEC.v2i16` takes no
                         * whole word; deqp_misc_spill_*'s `res[1].yzw`
                         * across the fp16 product's pairs) */
                        let vec2 = nd.kind == nir::Kind::Alu(nir::Alu::Vec2);
                        /* a `vec2` of the halves of one pair read by a
                         * two-lane operation is the pair under a swizzle
                         * (`FMA.v2f16 r0, r0^.h10, ..` of `coords.yx * 0.5`,
                         * `MUX.v2i16 .., r0.h00, ..` of a lane in both;
                         * deqp_vsloop4_*) */
                        if let nir::Val::Lane(m, 0) = v {
                            if let nir::NirNode {
                                kind: nir::Kind::Alu(nir::Alu::Vec2),
                                src: [nir::Val::Lane(a, i), nir::Val::Lane(b, j), nir::Val::Undef],
                                bits: 16,
                                width: 2,
                            } = vs.nodes[m as usize]
                            {
                                let pn = vs.nodes[a as usize];
                                /* (a one-lane node's value in both lanes:
                                 * its half under `.h00`, the select of
                                 * nir/kept.rs `vs_ladder16`'s product,
                                 * deqp_vlx_vec_vec2_dynsubw_dlr's `MUX.v2i16
                                 * r0, r0^.h00, r2^.h00, r1^`) */
                                let one = pn.width == 1 && (i, j) == (0, 0);
                                if a == b
                                    && !vec2
                                    && nd.width == 2
                                    && (pn.width == 2 || one)
                                    && pn.bits == 16
                                    && pn.kind != nir::Kind::Alu(nir::Alu::Vec2)
                                {
                                    let sw = match (i, j) {
                                        (0, 0) => Some(Swz::H00),
                                        (1, 1) => Some(Swz::H11),
                                        (1, 0) => Some(Swz::H10),
                                        _ => None,
                                    };
                                    if let Some(sw) = sw {
                                        *x = src(lanes, nir::Val::Lane(a, 0))?.swz(sw);
                                        continue;
                                    }
                                }
                            }
                        }
                        /* a 32-bit compare's mask in a `vec2` of 16-bit
                         * masks: its low half (`MKVEC.v2i16 r3, r3^.h0,
                         * r4^.h0`, deqp_vsloop4_*, [`nir::vs_pair_bcsel16`]) */
                        if vec2 && matches!(v, nir::Val::Lane(m, _) if vs.nodes[m as usize].bits == 32) {
                            *x = x.swz(Swz::H00);
                            continue;
                        }
                        let whole = matches!(v, nir::Val::Lane(m, _)
                            if nd.width == 2 && vs.nodes[m as usize].width == 2 && !vec2)
                            || nir::vs_tex16_word(vs, &nd, v);
                        if whole {
                            *x = x.swz(Swz::H01);
                        } else if op == nir::Alu::Bcsel
                            && k == 0
                            && matches!(v, nir::Val::Lane(m, _) if vs.nodes[m as usize].bits == 32)
                        {
                            /* a 32-bit compare's mask selecting fp16
                             * lanes: its low half in both (nir.rs
                             * `VsLadder`'s flattened passes; `MUX.v2i16 r2,
                             * r2^, u8.w0, r4^.h00`) */
                            *x = x.swz(Swz::H00);
                        } else if matches!(v, nir::Val::Const(c) if c > 0xffff) {
                            /* two different halves, one word (nir.rs
                             * `vs_alu16`; gm2_texvert_4's `u6.w0`) */
                            *x = x.swz(Swz::H01);
                        } else if matches!(v, nir::Val::Const(_)) {
                            *x = x.swz(Swz::H00);
                        }
                    }
                }
                lanes[id][0] = Src::ssa(emit::emit(p, emit::Row { op, bits: nd.bits, width: nd.width }, &s)?);
            }
            nir::Kind::Lea { out: o } => {
                let access = if o == 1 { Access::Estream } else { Access::Istream };
                let st = outs.get_mut(o as usize).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                *st = Some(Out { lea: lea(p, o == 2)?, la: None, access, half: o == 2 });
            }
            nir::Kind::Addr { out: o, word, swapped } => {
                let st = outs
                    .get_mut(o as usize)
                    .and_then(|x| x.as_mut())
                    .ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                let [lo, hi] = address(p, st, word, swapped)?;
                lanes[id][0] = Src::ssa(lo);
                lanes[id][1] = Src::ssa(hi);
            }
            /* no code: a layered look-up reads its sources (below) */
            nir::Kind::VsTexLayer { .. } => {}
            nir::Kind::VsTex { explicit, cube, layers, index, .. } => {
                /* `bi_emit_tex_valhall` (bifrost_compile.c:3488-3574): the
                 * staging words collected (the coordinate, or a cube's
                 * descriptor pair, then the level), TEX_SINGLE of the
                 * handle at the texture's dimension, its fp32 result split;
                 * a staging word not in a register is moved there first.
                 * A `layers` look-up (the `cube_noseam` read) stages
                 * the face's S and T, the layer, then the level, a 2D
                 * array's order (`VA_TEX_SR_ARRAY` before `VA_TEX_SR_LOD`,
                 * pan_nir_lower_tex.c:787-799) */
                let mut words = [nd.src[0], nd.src[1], nd.src[2], nir::Val::Undef];
                if layers {
                    let nir::Val::Lane(p, 0) = nd.src[2] else { return Err(MaliError::Defect(super::Defect::IrIndex)) };
                    let pn = vs.nodes.get(p as usize).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                    words[2] = pn.src[0];
                    words[3] = pn.src[1];
                }
                let n = 2 + usize::from(layers) + usize::from(explicit);
                let mut sr = [Src::NULL; 4];
                /* a constant goes to the COLLECT as it is: the constant
                 * passes make it a FAU word and the vector's lowering moves
                 * it into each staging register (unitype_100.expect.json:
                 * `MOV.i32 r2, u6.w0`, `MOV.i32 r3, u6.w0`) */
                for (k, x) in sr.iter_mut().enumerate().take(n) {
                    let s = src(lanes, words[k])?;
                    *x = if s.ssa_value().is_some() || matches!(s.idx, Idx::Const(_)) {
                        s
                    } else {
                        Src::ssa(alu(p, Op::MovI32, &[s])?)
                    };
                }
                let c = alu(p, Op::Collect, &sr[..n])?;
                let lod = if explicit { LodMode::Explicit } else { LodMode::Zero };
                let dim = match (cube, layers) {
                    (_, true) => TexDim::D2Array,
                    (true, false) => TexDim::Cube,
                    (false, false) => TexDim::D2,
                };
                /* the texels the live users read, one register each in
                 * lane order (`nir_opt_shrink_vectors` and the write mask;
                 * unitype_100.expect.json's `TEX_SINGLE.slot0.reserved.32
                 * .rg.2d.zero @r2:r3` of `v_col.rg`) */
                let mask = match read_mask(vs, id as u16) {
                    0 => 0xf,
                    m => m,
                };
                let handle = Src::of(Idx::Const(super::nir_fs::tex_handle(u32::from(index))));
                if nd.bits == 16 {
                    /* the fp16 texels (nir.rs `vs_tex_read16`): the lanes
                     * up to the last one read, two a register in lane order
                     * (`TEX_SINGLE.slot1.reserved.16.rgb.2d.zero @r0:r1`,
                     * gm2_texvert_3), each lane its half of its register;
                     * a two-lane reader of lanes c and c + 1 reads the
                     * register whole (`vs_tex16_word`) */
                    let mask = tex16_mask(vs, id as u16);
                    let op = Op::TexSingle { sr_count: n as u8, mask, f16: true, skip: false, lod, dim, shadow: false };
                    let r = alu(p, op, &[Src::ssa(c), handle, Src::of(Idx::Const(0))])?;
                    let regs = (8 - mask.leading_zeros() as usize).div_ceil(2);
                    let w = if regs == 1 { [r; 4] } else { split(p, r, regs)? };
                    for (c, x) in lanes[id].iter_mut().enumerate().take(2 * regs) {
                        *x = Src::ssa(w[c / 2]).swz(if c % 2 == 0 { Swz::H00 } else { Swz::H11 });
                    }
                    continue;
                }
                let op = Op::TexSingle { sr_count: n as u8, mask, f16: false, skip: false, lod, dim, shadow: false };
                let r = alu(p, op, &[Src::ssa(c), handle, Src::of(Idx::Const(0))])?;
                let w = match mask.count_ones() {
                    1 => [r; 4],
                    n => split(p, r, n as usize)?,
                };
                let mut k = 0;
                for (c, x) in lanes[id].iter_mut().enumerate() {
                    if mask & (1 << c) != 0 {
                        *x = Src::ssa(w[k]);
                        k += 1;
                    }
                }
            }
            /* an fp16 element: its offset here, its load deferred to its
             * first reader (`pending`), as the fragment walk's
             * (deqp_uniarray_dyn_vec2_vs: both offsets, then both loads) */
            nir::Kind::UniformIdx { dword, comps, .. } if nd.bits == 16 => {
                pending[id] = Some(idx16_offset(p, ubo, dword, comps, src(lanes, nd.src[0])?)?);
            }
            /* a struct array's member (nir.rs `uniform_idx_at`): its
             * offset here, its load deferred to its first reader
             * (`pending`), as a vec4 element's (deqp_vsunif_struct_dynidx:
             * the three `.a` offsets first, each `LD_PKA.i32` before the
             * `FMA.f32` that reads it) */
            nir::Kind::UniformIdx { dword, comps: 1, stride } if stride > 0 => {
                pending[id] = Some(struct_offset(p, ubo, dword, stride, src(lanes, nd.src[0])?)?);
            }
            nir::Kind::UniformIdx { dword, comps: 1, .. } => {
                let off = ubo_offset(p, ubo, dword, src(lanes, nd.src[0])?, &mut 0)?;
                lanes[id][0] = Src::ssa(ubo_fetch(p, off)?);
            }
            /* a vec4 element: its offset here, its load deferred to its
             * first reader (`pending`) */
            nir::Kind::UniformIdx { dword, .. } => {
                let off = vec4_offset(p, ubo, dword, src(lanes, nd.src[0])?, &mut 0)?;
                pending[id] = Some(off);
            }
            /* a kept loop's phi (nir_fs.rs `select_highp`'s): a header's
             * second source is the body's, filled at the end (`late`) */
            nir::Kind::Phi if blocks => {
                let header = vs.loops[..vs.nloops].iter().any(|r| r.header == vs.block[id]);
                let s0 = src(lanes, nd.src[0])?.swz(Swz::H01);
                let s1 = if header { Src::NULL } else { src(lanes, nd.src[1])?.swz(Swz::H01) };
                let r = alu(p, Op::Phi, &[s0, s1])?;
                lanes[id][0] = Src::ssa(r);
                if header {
                    *late.get_mut(nlate).ok_or(MaliError::TooManyValues)? = (r, nd.src[1]);
                    nlate += 1;
                }
            }
            nir::Kind::Tex
            | nir::Kind::TexDesc { .. }
            | nir::Kind::PixelCoord
            | nir::Kind::FragCoordZw
            | nir::Kind::Phi
            | nir::Kind::Discard => return Err(MaliError::Defect(super::Defect::IrIndex)),
            nir::Kind::Store { out: o, word } => {
                let mut data = src(lanes, nd.src[0])?;
                if let nir::Val::Lane(n, 0) = nd.src[0] {
                    if let Some(m) = stored[n as usize] {
                        data = Src::ssa(m);
                    }
                }
                let st =
                    outs.get(o as usize).and_then(|x| x.as_ref()).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
                let at = match nd.src[1] {
                    nir::Val::Lane(a, 0) if word > 0 => {
                        let (lo, hi) = (lanes[a as usize][0], lanes[a as usize][1]);
                        match (lo.ssa_value(), hi.ssa_value()) {
                            (Some(lo), Some(hi)) => [lo, hi],
                            _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
                        }
                    }
                    nir::Val::Undef if word == 0 => st.lea,
                    _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
                };
                store(p, st, at, data)?;
            }
        }
    }
    if blocks {
        while block + 1 < vs.nblocks {
            vs_end_block(p, vs, lanes, block)?;
            block += 1;
            p.cur = block;
        }
        for &(r, v) in &late[..nlate] {
            let s = src(lanes, v)?.swz(Swz::H01);
            let k = p
                .as_slice()
                .iter()
                .position(|i| i.op == Op::Phi && i.dest[0].idx == Idx::Ssa(r, 0))
                .ok_or(MaliError::Defect(super::Defect::IrIndex))?;
            p.ins[k].src[1] = s;
        }
    }
    /* the pass counters' values, which the scheduler looks past */
    for &n in &vs.cap_nodes[..usize::from(vs.ncap)] {
        if let Some(v) = lanes.get(usize::from(n)).and_then(|l| l[0].ssa_value()) {
            p.cap.set(v);
            p.cap_words.set(v);
        }
    }
    for &n in &vs.cap_head[..usize::from(vs.ncap_head)] {
        if let Some(v) = lanes.get(usize::from(n)).and_then(|l| l[0].ssa_value()) {
            p.cap_words.set(v);
        }
    }
    preloads(p)
}

/// What ends block `b` of a vertex variant with a kept loop (nir_fs.rs
/// `end_block`, `emit_if` and `emit_loop`, bifrost_compile.c:3697-3770):
/// before the head test's `if`, `BRANCHZ.i16.eq cond.h0` to the else side
/// (taken when the mask is zero); the then side's `break` jumps to the
/// loop's exit (`bi_emit_jump`, the `BRANCHZ.i16.eq` of the zero constant);
/// the latch jumps back to the header. `bi_opt_control_flow` (opt.rs)
/// inverts and removes the empty blocks afterwards.
fn vs_end_block(p: &mut Prog<'_>, vs: &nir::Nir<'_>, lanes: &[[Src; 4]], b: u8) -> Result<(), MaliError> {
    let jump = |p: &mut Prog<'_>, target: u8| -> Result<(), MaliError> {
        p.push(Ins::new(Op::Branchz { target, eq: true }, &[], &[Src::of(Idx::Const(0))]))?;
        Ok(())
    };
    for r in vs.live_ifs() {
        if r.before == b {
            let nir::Val::Lane(c, 0) = r.cond else { return Err(MaliError::Defect(super::Defect::IrIndex)) };
            let cond = lanes[c as usize][0];
            if cond.idx == Idx::Null {
                return Err(MaliError::Defect(super::Defect::IrIndex));
            }
            p.push(Ins::new(Op::Branchz { target: r.else_first, eq: true }, &[], &[cond.swz(Swz::H00)]))?;
        } else if r.then_last == b {
            match r.brk {
                Some(lp) => jump(p, vs.loops[lp as usize].exit)?,
                None => jump(p, r.after)?,
            }
        }
    }
    for r in vs.loops[..vs.nloops].iter().filter(|r| r.latch == b) {
        jump(p, r.header)?;
    }
    Ok(())
}

/// The byte offset of an fp32 float array element at a run-time index
/// ([`nir::uniform_idx`], array at front-end dword `dword`, `idx` the int
/// uniform's FAU word): NIR's `ishl idx, 2` (`LSHIFT_OR.i32 r0, u5.w1,
/// 0x3020100.b22, 0x0`), then `iadd base, that` for an array past the
/// block's first word (`IADD_IMM.i32 r0, r0^, #0x4` after
/// `va_fuse_add_imm`; uniarray_vs.expect.json, uniarray_highp.expect.json),
/// each row noted in `rows` (the fragment record's rows drawn).
pub(super) fn ubo_offset(
    p: &mut Prog<'_>,
    ubo: &UboLayout,
    dword: u16,
    idx: Src,
    rows: &mut u128,
) -> Result<u16, MaliError> {
    let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
    let mut row = |p: &mut Prog<'_>, op, s: &[Src]| {
        let r = emit::Row { op, bits: 32, width: 1 };
        *rows |= emit::bit(r);
        emit::emit(p, r, s)
    };
    let mut off = row(p, nir::Alu::Ishl, &[idx, Src::of(Idx::Const(2))])?;
    if base > 0 {
        off = row(p, nir::Alu::Iadd, &[Src::of(Idx::Const(4 * u32::from(base))), Src::ssa(off)])?;
    }
    Ok(off)
}

/// The byte offset of a uniform struct array's member at a run-time index
/// (nir.rs `uniform_idx_at`: element 0's member at front-end dword
/// `dword`, the next element's `stride` dwords on, `idx` the int uniform's
/// FAU word): NIR's `ishl idx, log2(stride bytes)` (`nir_opt_algebraic`'s
/// `imul` by a power of two; `LSHIFT_OR.i32 r1, u6.w1, r0.b33, 0x0` of the
/// byte table `0x3020100`), then `iadd` of the member's byte offset in
/// Mesa's block (`IADD_IMM.i32 r2, r1, #0xC`; deqp_vsunif_struct_dynidx).
/// Any other stride is NIR's `imul idx, stride bytes` (`IMUL.i32 r3,
/// u6.w0, 0x44000000.b3` of deqp_vsunif3_struct_arr_dynidx's 68-byte `S`).
fn struct_offset(p: &mut Prog<'_>, ubo: &UboLayout, dword: u16, stride: u16, idx: Src) -> Result<u16, MaliError> {
    let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
    let next = ubo.word(dword + stride).ok_or(MaliError::UniformIndexed)?;
    let bytes = 4 * u32::from(next.checked_sub(base).ok_or(MaliError::UniformIndexed)?);
    let mut off = if bytes.is_power_of_two() {
        let row = emit::Row { op: nir::Alu::Ishl, bits: 32, width: 1 };
        emit::emit(p, row, &[idx, Src::of(Idx::Const(bytes.trailing_zeros()))])?
    } else {
        let row = emit::Row { op: nir::Alu::Imul, bits: 32, width: 1 };
        emit::emit(p, row, &[idx, Src::of(Idx::Const(bytes))])?
    };
    if base > 0 {
        let row = emit::Row { op: nir::Alu::Iadd, bits: 32, width: 1 };
        off = emit::emit(p, row, &[Src::of(Idx::Const(4 * u32::from(base))), Src::ssa(off)])?;
    }
    Ok(off)
}

/// The byte offset of an fp16 vec2, vec3 or vec4 array element at a
/// run-time index (nir.rs `uniform_idx16`): NIR's `ishl idx, 2` (a vec2's
/// one word) or `ishl idx, 3` (a vec3's or vec4's two; `LSHIFT_OR.i32 r1,
/// u5.w1, r0.b33, 0x0` of the byte table `0x3020100`), then `iadd base,
/// that` (`IADD_IMM.i32 r1, r1^, #0x10`; deqp_uniarray_dyn_vec{2,3,4}_vs).
fn idx16_offset(p: &mut Prog<'_>, ubo: &UboLayout, dword: u16, comps: u8, idx: Src) -> Result<u16, MaliError> {
    let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
    let row = emit::Row { op: nir::Alu::Ishl, bits: 32, width: 1 };
    let shift = if comps <= 2 { 2 } else { 3 };
    let mut off = emit::emit(p, row, &[idx, Src::of(Idx::Const(shift))])?;
    if base > 0 {
        let row = emit::Row { op: nir::Alu::Iadd, bits: 32, width: 1 };
        off = emit::emit(p, row, &[Src::of(Idx::Const(4 * u32::from(base))), Src::ssa(off)])?;
    }
    Ok(off)
}

/// The fp16 element's load at its byte offset ([`idx16_offset`]): a
/// float's half `LD_PKA.i16` (deqp_res_runtime_index_float_dyn_vs); a vec2's
/// pair `LD_PKA.i32`; a vec3's six bytes `LD_PKA.i48` (two registers, the z
/// in the second's low half); a vec4's eight `LD_PKA.i64`; split into its
/// words (nir_fs.rs `ubo_fetch`).
fn idx16_fetch(p: &mut Prog<'_>, off: u16, comps: u8) -> Result<[u16; 4], MaliError> {
    let s = [Src::ssa(off), Src::of(Idx::Const(0))];
    if comps <= 2 {
        let ld = alu(p, Op::LdPka { words: 1, half: comps == 1 }, &s)?;
        return Ok([ld; 4]);
    }
    let ld = alu(p, Op::LdPka { words: 2, half: comps == 3 }, &s)?;
    let w = split(p, ld, 2)?;
    Ok([w[0], w[1], 0, 0])
}

/// The element's load at its byte offset ([`ubo_offset`]): `LD_PKA.i32` of
/// UBO 0 (the mode descriptor the constant 0), one fp32 word.
pub(super) fn ubo_fetch(p: &mut Prog<'_>, off: u16) -> Result<u16, MaliError> {
    alu(p, Op::LdPka { words: 1, half: false }, &[Src::ssa(off), Src::of(Idx::Const(0))])
}

/// The lanes of vec4 array read `id` of graph `g` its users take: (the
/// lowest, the count up to the highest), what Mesa leaves of the
/// `load_ubo`: its alignment at a run-time offset is 4, so
/// `nir_lower_mem_access_bit_sizes` splits it into a load a word
/// (`UboLayout::load_of`), the lanes no one reads die and the vectoriser
/// joins the rest (unitype_100.expect.json's fragment `.ba`,
/// `IADD_IMM.i32 #0x8` then `LD_PKA.i64`).
pub(super) fn lanes_read(g: &nir::Nir<'_>, id: u16) -> Result<(u8, u8), MaliError> {
    let mask = read_mask(g, id);
    if mask == 0 {
        return Err(MaliError::Defect(super::Defect::IrIndex));
    }
    let low = mask.trailing_zeros() as u8;
    Ok((low, 8 - mask.leading_zeros() as u8 - low))
}

/// The lanes of node `id` of graph `g` its live users read ([`nir::dce`]),
/// bit k lane k.
pub(super) fn read_mask(g: &nir::Nir<'_>, id: u16) -> u8 {
    let mut mask = 0u8;
    for (u, s) in g.uses(id).filter(|&(u, _)| g.live[u as usize]) {
        if let nir::Val::Lane(_, c) = g.nodes[u as usize].src[s] {
            mask |= 1 << (c & 7);
        }
    }
    mask
}

/// A one-lane 32-bit uniform load that a store reads directly, with no other
/// uniform load of the shader (live in this variant or not) within four
/// dwords of it: `nir_opt_load_store_vectorize` has nothing to merge it with.
fn lone_uniform(g: &nir::Nir<'_>, id: usize, dword: u16) -> bool {
    let stored = g
        .uses(id as u16)
        .any(|(u, _)| g.live[u as usize] && matches!(g.nodes[u as usize].kind, nir::Kind::Store { .. }));
    stored
        && !g.order[..g.len].iter().any(|&o| {
            o as usize != id
                && matches!(g.nodes[o as usize].kind,
                nir::Kind::Uniform { dword: d, .. } | nir::Kind::UniformIdx { dword: d, .. }
                    if d.abs_diff(dword) < 4)
        })
}

/// The write mask of the fp16 vertex look-up `id` (nir.rs `vs_is_tex16`):
/// its lanes 0 up to the last one a live user reads, a register read whole
/// counting both its lanes, a half read through a swizzle its lane.
fn tex16_mask(g: &nir::Nir<'_>, id: u16) -> u8 {
    let mut last = 0u8;
    for (u, s) in g.uses(id).filter(|&(u, _)| g.live[u as usize]) {
        let nd = g.nodes[u as usize];
        let top = match nd.src[s] {
            v @ nir::Val::Lane(_, c) if nir::vs_tex16_word(g, &nd, v) => c + 1,
            nir::Val::Lane(_, c) => c,
            nir::Val::Pair(_, Swz::H00) => 0,
            nir::Val::Pair(..) => 1,
            _ => 0,
        };
        last = last.max(top & 3);
    }
    ((1u16 << (last + 1)) - 1) as u8
}

/// The fp32 read of a vec4 array element at a run-time index
/// ([`nir::uniform_idx`], array at front-end dword `dword`, `idx` the int
/// uniform's FAU word): NIR's `ishl idx, 4` (16 bytes an element;
/// `LSHIFT_OR.i32 r0, u5.w1, 0x7060504.b00, 0x0`, the table's byte 4), then
/// `iadd` of the array's base; [`vec4_fetch`] loads it.
pub(super) fn vec4_offset(
    p: &mut Prog<'_>,
    ubo: &UboLayout,
    dword: u16,
    idx: Src,
    rows: &mut u128,
) -> Result<u16, MaliError> {
    let base = ubo.word(dword).ok_or(MaliError::Defect(super::Defect::IrIndex))?;
    let mut row = |p: &mut Prog<'_>, op, s: &[Src]| {
        let r = emit::Row { op, bits: 32, width: 1 };
        *rows |= emit::bit(r);
        emit::emit(p, r, s)
    };
    let mut off = row(p, nir::Alu::Ishl, &[idx, Src::of(Idx::Const(4))])?;
    if base > 0 {
        off = row(p, nir::Alu::Iadd, &[Src::of(Idx::Const(4 * u32::from(base))), Src::ssa(off)])?;
    }
    Ok(off)
}

/// The load of a vec4 element's lanes `lo` to `lo + n - 1` at element
/// offset `off` ([`vec4_offset`]): the `iadd` of the bytes below the lowest
/// lane read ([`lanes_read`]), `LD_PKA` of the lanes (`.i128` of four,
/// unitype_116v.expect.json's varying program; `.i64` of `.rg`,
/// unitype_100.expect.json's), split.
pub(super) fn vec4_fetch(p: &mut Prog<'_>, off: u16, lo: u8, n: u8, rows: &mut u128) -> Result<[u16; 4], MaliError> {
    let mut off = off;
    if lo > 0 {
        let r = emit::Row { op: nir::Alu::Iadd, bits: 32, width: 1 };
        *rows |= emit::bit(r);
        off = emit::emit(p, r, &[Src::ssa(off), Src::of(Idx::Const(4 * u32::from(lo)))])?;
    }
    let ld = alu(p, Op::LdPka { words: n, half: false }, &[Src::ssa(off), Src::of(Idx::Const(0))])?;
    if n == 1 {
        return Ok([ld, 0, 0, 0]);
    }
    split(p, ld, n as usize)
}

/// `bi_preload` (bifrost_compile.c): each preloaded register is read once,
/// through a `MOV.i32` inserted at the start of the program's first block
/// (`bi_before_block(bi_start_block(..))`, even when that block is
/// otherwise empty) when it is first used, so the moves stand in the
/// reverse order of first use.
pub(super) fn preloads(p: &mut Prog<'_>) -> Result<(), MaliError> {
    let mut made: [(u8, u16); 8] = [(0, 0); 8];
    let mut n = 0usize;
    for i in 0..p.n {
        for s in 0..p.ins[i].ns as usize {
            let Idx::Reg(r) = p.ins[i].src[s].idx else { continue };
            let v = match made[..n].iter().find(|(reg, _)| *reg == r) {
                Some(&(_, v)) => v,
                None => {
                    let v = p.temp()?;
                    made[n] = (r, v);
                    n += 1;
                    v
                }
            };
            p.ins[i].src[s].idx = Idx::Ssa(v, 0);
        }
    }
    for &(r, v) in &made[..n] {
        p.insert_in(0, Ins::new(Op::MovI32, &[Dest::ssa(v)], &[Src::of(Idx::Reg(r))]), 0)?;
    }
    Ok(())
}
