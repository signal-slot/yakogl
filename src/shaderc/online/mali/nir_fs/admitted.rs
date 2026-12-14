// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The operand forms the selection admits at each place ([`ADMITTED`]), and
//! the varying and read records.

/// What a node of the colour is, as an operand or as an output word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Form {
    Half,
    HalfSwapped,
    Splat,
    Mk,
    Uniform,
    Const,
    /// An operation's result.
    Op,
    Neg,
    Abs,
    /// A word of the texture look-up's result.
    Tex,
    /// A word of the uniform array element read at a run-time index
    /// ([`Kind::UniformIdx`], Mesa's `LD_PKA`).
    Ubo,
}

/// Where a node stands: an operand of an operation, or an output word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Place {
    AddA,
    AddB,
    MulA,
    MulB,
    FmaA,
    FmaB,
    FmaC,
    Output,
    /// The operand of an fneg.
    NegSrc,
    AbsSrc,
}

/// The places a [`Form`] may stand in.
pub(super) const PLACES: u8 = Place::AbsSrc as u8 + 1;
const _: () = assert!((Form::Ubo as u32 + 1) * PLACES as u32 <= u128::BITS);

/// A production of the vectoriser: a form in a place, one bit each
/// (`Form as u8 * PLACES + Place as u8`).
pub const fn prod(f: Form, at: Place) -> u128 {
    1 << (f as u8 * PLACES + at as u8)
}

/// The productions the references draw: a node in any other
/// place is refused ([`MaliError::FsOperandForm`]), until a reference
/// draws it.
pub const ADMITTED: u128 = {
    use Form::*;
    use Place::*;
    prod(Half, AddA)
        | prod(Half, AddB)
        | prod(Half, MulA)
        | prod(Half, MulB)
        | prod(Half, FmaA)
        | prod(Half, FmaB)
        | prod(Half, FmaC)
        | prod(Half, Output)
        | prod(HalfSwapped, AddA)
        | prod(HalfSwapped, MulA)
        | prod(HalfSwapped, FmaA)
        | prod(Splat, AddB)
        | prod(Splat, MulB)
        /* a lane first in a product of two lanes (deqp_misc_constmat_mat4
         * _mediump: `FMA.v2f16 r1, r0.h00, u2.w0, 0x0.neg`) */
        | prod(Splat, MulA)
        | prod(Splat, FmaB)
        | prod(Mk, AddB)
        | prod(Mk, FmaC)
        | prod(Mk, MulA)
        | prod(Mk, Output)
        | prod(Uniform, AddB)
        | prod(Uniform, MulB)
        | prod(Const, MulA)
        | prod(Const, MulB)
        | prod(Const, FmaB)
        | prod(Const, FmaC)
        | prod(Uniform, FmaB)
        | prod(Uniform, FmaC)
        | prod(Uniform, Output)
        | prod(Const, Output)
        | prod(Op, MulA)
        | prod(Op, Output)
        | prod(Const, AddA)
        | prod(HalfSwapped, AddB)
        /* a swapped pair second in a product, a `.h10` swizzle on the
         * operand (deqp_opform_mul_float_vec4's `in0 * v_in1.wzyx`:
         * `FMA.v2f16 r2, r0.h00, r2^.h10, 0x0.neg`) */
        | prod(HalfSwapped, MulB)
        /* `-a2.yx` (fsneg_swapped, fstex_cubedir_negyx) */
        | prod(HalfSwapped, NegSrc)
        /* a swapped pair as a colour word (fsopform FO5:
         * deqp_fsopform_ho_attrloc_vec2's `IADD.v2u16 r1, r0.h10, 0x0`;
         * deqp_fsopform_ho_rnd_expr89's swapped conversion) */
        | prod(HalfSwapped, Output)
        | prod(Half, NegSrc)
        | prod(Op, NegSrc)
        | prod(Neg, AddB)
        | prod(Neg, FmaA)
        | prod(Neg, Output)
        | prod(Half, AbsSrc)
        | prod(Op, AbsSrc)
        | prod(Const, AddB)
        | prod(Abs, AddA)
        | prod(Abs, MulA)
        | prod(Abs, NegSrc)
        | prod(Abs, Output)
        | prod(Tex, Output)
        /* dEQP's operator colour, `vec4(res, 0.0, 0.0, 1.0) * scale + bias`
         * ([`vectorise`]'s computed lane beside a constant): the lane and
         * the constant's half fused-multiplied (deqp_constop_op_abs:
         * `U16_TO_U32` then `FMA.v2f16`) */
        | prod(Mk, FmaA)
        /* #32 (b): case 122's `0.5 * (fcols[fidx] + t)` (uniidx_i), case
         * 108 D's `fcols[fidx]` alone (uniidx_d) and case 197's `mix(v,
         * t, u_pick)`, `ffma(u_pick, t - v, v)` (vtl_fs) */
        | prod(Ubo, AddA)
        | prod(Ubo, Output)
        | prod(Tex, AddA)
        | prod(Tex, AddB)
        | prod(Op, MulB)
        | prod(Op, FmaB)
        | prod(Uniform, FmaA)
        /* case 2's `t0 * 0.5 + t1 * 0.25` (texmore_2): the fusion's
         * `ffma(t0, 0.5, fmul(t1, 0.25))` */
        | prod(Tex, MulA)
        | prod(Tex, FmaA)
        /* a uniform first in a sum: `mix(color1, color2, t)` of two vec3
         * uniforms, `FADD.v2f16 r1, u2.w1, u2.w0.neg` (gm2_fsop_1,
         * jellyfish fs 8ee5; docs/notes/mali-fs-operand.md) */
        | prod(Uniform, AddA)
        /* `mix`'s `b - a` of two uniforms, the negation a modifier of the
         * uniform (`u2.w0.neg`, gm2_fsop_1) */
        | prod(Uniform, NegSrc)
        | prod(Op, FmaC)
        /* case 75's `vec4(u_k.x - 0.5, u_k.y - 1.0, 1.0 - u_k.z, 1.0)`
         * (varyconst_75_immneg): the uniform's pair first in a sum */
        | prod(Uniform, AddA)
        /* `mix`'s `b - a` of two uniforms, the negation a modifier of the
         * uniform (`u2.w0.neg`, gm2_fsop_1) */
        | prod(Uniform, NegSrc)
        /* case 166's `u_p[56].x * u_p[0]` (unitype_166a): a uniform's
         * component first in a product, `fmul %2.xx, %3.xy` */
        | prod(Uniform, MulA)
        /* case 166's `r += u_w[0].x * texture2D(u_s0, c)` (unitype_166c):
         * a look-up's word second in the product and in its fusion,
         * `ffma(u_w[k].x, t, r)` */
        | prod(Tex, MulB)
        | prod(Tex, FmaB)
        /* glmark2's `Color = vec4(diffuse * Albedo.rgb, Albedo.a)` of a
         * white `Albedo` (gm2_arithconst_3): three colour lanes the link
         * merged into one, the first output word that lane in both
         * halves, `IADD.v2u16 r1, r0.h00, 0x0` */
        | prod(Splat, Output)
        /* glmark2's lit `vec3(0.1) + vec3(0.8 * d)` (gm2_fsarith_1): the
         * constant pair first in the fused product, `FMA.v2f16 r1, u8.w0,
         * r1^.h00, 0x2E660000.h11` */
        | prod(Const, FmaA)
        /* `mix(a, b, t)` of a float varying `t` (gm2_fsmisc_7): `t`
         * converted alone, first in the `ffma`, `FMA.v2f16 r0, r4.h00, r2^,
         * r0^` */
        | prod(Splat, FmaA)
        /* `mix(FILL, LINE, I)` of a computed scalar `I` (gm2_fsmisc_6): `I`
         * first in the `ffma`, `FMA.v2f16 r1, r0.h00, u2.w1, 0x38000000` */
        | prod(Op, FmaA)
        /* terrain's `mix(a, b, 1.0 - c)` of three look-ups (gm2_texswz_5):
         * a word negated in the sum, `FADD.v2f16 r0, 0x3C000000.h11,
         * r0.neg`, and the addend of the `ffma`, `FMA.v2f16 r0, r0^, r4^,
         * r2^` */
        | prod(Tex, NegSrc)
        | prod(Tex, FmaC)
        /* dEQP's `res += u_arr[k]` over a mediump vec2, vec3 or vec4 array
         * (deqp_uniarray_vec4_const_fs): the running sum first, `FADD.v2f16
         * r0, r0^, u4.w0` */
        | prod(Op, AddA)
        /* deqp_uniarray_dyn_vec4_fs's first sum of two loaded elements,
         * `FADD.v2f16 r1, r4^, r2^` */
        | prod(Ubo, AddB)
};

/// One load of the fragment shader: a 16-byte slot of the compacted
/// generic varyings (`slot`, its first `comps` components, at byte
/// `16 * slot`; [`layout`]), or gl_PointCoord (slot [`POINT_COORD`], two
/// components); `key` is its first read ([`order_keys`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsVarying {
    pub location: u8,
    pub comps: u8,
    pub offset: u16,
    pub(super) key: u32,
    /// Loaded flat (`.src_flat32`): the vertex shader computes its lanes
    /// from uniforms alone ([`super::super::link::FsConsts::flat`]).
    pub flat: bool,
    /// Holds lanes the program does not read: of a varying the link keeps
    /// whole ([`kept_whole`], a dot product's), loaded at the slot's width
    /// ([`layout`]).
    pub whole: bool,
}

impl FsVarying {
    pub const NONE: FsVarying = FsVarying { location: 0, comps: 0, offset: 0, key: 0, flat: false, whole: false };

    pub const fn new(location: u8, comps: u8, offset: u16, key: u32) -> FsVarying {
        FsVarying { location, comps, offset, key, flat: false, whole: false }
    }

    /// Its first read, as an order key.
    pub const fn key(&self) -> u32 {
        self.key
    }
}

/// A varying the fragment shader reads, as the link pairs it: its location,
/// the components read (`mask`) and the byte offset of the first in the
/// compacted layout, where they follow each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsRead {
    pub location: u8,
    pub mask: u8,
    pub offset: u16,
}
