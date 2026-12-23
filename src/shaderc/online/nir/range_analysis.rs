// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_range_analysis.c
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_range_analysis.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_unsigned_upper_bound` (nir_range_analysis.c:2159-2180): the
//! largest value a 32-bit (or narrower) scalar can have, from constants,
//! the integer ALU ops Mesa follows and phis, with Mesa's walk without
//! recursion (`perform_analysis`, :70-110) and its table of the results
//! (`range_ht`), which a caller keeps across queries as Mesa's callers do.
//!
//! No intrinsic of an ES 2 shader has a bound in `get_intrinsic_uub`
//! (:1591-1814 lists compute, subgroup and AMD intrinsics only), nor any
//! texture op in `get_tex_uub` (`texture_samples` with `max_samples`,
//! which panfrost's options leave 0): both give the bit size's mask.
//!
//! `nir_def_num_lsb_zero` (:2634-2654) on the same walk: how many of a
//! scalar's lowest bits are known zero, which the algebraic passes' variable
//! condition `is_unsigned_multiple_of_*` asks (nir_search_helpers.h:149-170).
//! Of its intrinsics (`get_intrinsic_num_lsb`, :2484-2509) an ES 2 shader
//! has none (subgroup reads, `load_param` and AMD arguments): they give 0.

use super::super::MaliError;
use super::fold_helpers::ceil32;
use super::{CfKind, DefId, Kind, NirOp, PassError, Shader};
use crate::shaderc::online::arena::AVec;

type R<T> = Result<T, PassError>;

fn oos<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// A `nir_scalar`: a def and one of its components.
pub type Scalar = (DefId, u8);

/// `range_ht` of the upper bounds: `get_scalar_key` is the def's index and
/// the component; this IR's [`DefId`] names a def as uniquely.
#[derive(Default)]
pub struct RangeHt<'a> {
    entries: AVec<'a, (DefId, u8, u32)>,
}

impl<'a> RangeHt<'a> {
    pub fn new() -> RangeHt<'a> {
        RangeHt { entries: AVec::new() }
    }

    /// `scalar_lookup` (:1540-1548).
    fn lookup(&self, (d, c): Scalar) -> Option<u32> {
        self.entries.as_slice().iter().find(|e| e.0 == d && e.1 == c).map(|e| e.2)
    }

    /// `scalar_insert` (:1550-1555): a new value replaces the old.
    fn insert(&mut self, sh: &Shader<'_, 'a>, (d, c): Scalar, v: u32) -> R<()> {
        if let Some(e) = self.entries.as_mut_slice().iter_mut().find(|e| e.0 == d && e.1 == c) {
            e.2 = v;
            return Ok(());
        }
        self.entries.push(sh.arena, (d, c, v)).map_err(oos)
    }

    pub fn release(self, sh: &Shader<'_, 'a>) {
        self.entries.release(sh.arena);
    }
}

/// `bitmask` (:1436-1440).
fn bitmask(size: u32) -> u32 {
    if size >= 32 {
        u32::MAX
    } else {
        (1u32 << size) - 1
    }
}

/// `util_last_bit64`.
fn last_bit(v: u64) -> u32 {
    64 - v.leading_zeros()
}

fn is_const(sh: &Shader, (d, _): Scalar) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `nir_scalar_as_uint`.
fn as_uint(sh: &Shader, (d, c): Scalar) -> u64 {
    let bits = sh.def(d).bits as u32;
    let v = sh.const_values(sh.def_instr(d))[c as usize];
    if bits >= 64 {
        v
    } else {
        v & ((1u64 << bits) - 1)
    }
}

fn alu_op(sh: &Shader, (d, _): Scalar) -> Option<NirOp> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Alu { op, .. } => Some(op),
        _ => None,
    }
}

/// `nir_scalar_chase_alu_src` (nir.h:3275-3303).
fn chase_alu_src(sh: &Shader, (d, c): Scalar, k: u32) -> Scalar {
    let i = sh.def_instr(d);
    let Kind::Alu { op, .. } = sh.instr(i).kind else { unreachable!("an ALU scalar") };
    let s = sh.instr_src(i, k);
    let comp =
        if op.info().input_sizes[k as usize] == 0 { sh.src(s).swizzle[c as usize] } else { sh.src(s).swizzle[0] };
    (sh.src_def(s), comp)
}

/// `struct scalar_query` with its `analysis_query` head (:37-40,
/// :1518-1521).
#[derive(Clone, Copy)]
struct Query {
    pushed_queries: u32,
    result_index: usize,
    scalar: Scalar,
}

/// Which analysis a walk runs (`process_query` of `struct analysis_state`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Analysis {
    /// `process_uub_query`.
    Uub,
    /// `process_num_lsb_query`.
    NumLsb,
}

struct State<'s, 'a> {
    analysis: Analysis,
    queries: AVec<'a, Query>,
    results: AVec<'a, u32>,
    ht: &'s mut RangeHt<'a>,
}

impl<'a> State<'_, 'a> {
    /// `push_scalar_query` (:1522-1527) with `push_analysis_query`
    /// (:57-68).
    fn push(&mut self, sh: &Shader<'_, 'a>, scalar: Scalar) -> R<()> {
        let q = Query { pushed_queries: 0, result_index: self.results.len(), scalar };
        self.queries.push(sh.arena, q).map_err(oos)?;
        self.results.push(sh.arena, 0).map_err(oos)
    }
}

/// `nir_unsigned_upper_bound` (:2159-2180).
pub fn unsigned_upper_bound<'a>(sh: &Shader<'_, 'a>, ht: &mut RangeHt<'a>, scalar: Scalar) -> R<u32> {
    analyze(sh, ht, scalar, Analysis::Uub)
}

/// `nir_def_num_lsb_zero` (:2634-2654): the number of lowest bits of
/// `scalar` known zero (its bit size for a zero constant). `ht` is the
/// pass's `numlsb_ht`, its own table: not one of upper bounds.
pub fn num_lsb_zero<'a>(sh: &Shader<'_, 'a>, ht: &mut RangeHt<'a>, scalar: Scalar) -> R<u32> {
    analyze(sh, ht, scalar, Analysis::NumLsb)
}

fn analyze<'a>(sh: &Shader<'_, 'a>, ht: &mut RangeHt<'a>, scalar: Scalar, analysis: Analysis) -> R<u32> {
    let mut st = State { analysis, queries: AVec::new(), results: AVec::new(), ht };
    st.push(sh, scalar)?;
    let r = perform_analysis(sh, &mut st);
    st.results.release(sh.arena);
    st.queries.release(sh.arena);
    r
}

/// `perform_analysis` (:70-110).
fn perform_analysis<'a>(sh: &Shader<'_, 'a>, st: &mut State<'_, 'a>) -> R<u32> {
    while let Some(&cur) = st.queries.as_slice().last() {
        /* constants have no key (get_scalar_key, :1529-1538) */
        let keyed = !is_const(sh, cur.scalar);
        /* There might be a cycle-resolving entry for loop header phis.
         * Ignore this when finishing them by testing pushed_queries. */
        if cur.pushed_queries == 0 && keyed {
            if let Some(v) = st.ht.lookup(cur.scalar) {
                st.results.as_mut_slice()[cur.result_index] = v;
                st.queries.pop();
                continue;
            }
        }
        let n = st.results.len() - cur.pushed_queries as usize;
        let mut src = [0u32; 64];
        let np = cur.pushed_queries as usize;
        if np > src.len() {
            let pass = match st.analysis {
                Analysis::Uub => "nir_unsigned_upper_bound",
                Analysis::NumLsb => "nir_def_num_lsb_zero",
            };
            return Err(PassError::Refused { pass, shape: "a query of more than 64 sources" });
        }
        src[..np].copy_from_slice(&st.results.as_slice()[n..]);
        for _ in 0..np {
            st.results.pop();
        }
        let prev_num_queries = st.queries.len();
        let mut result = st.results.as_slice()[cur.result_index];
        match st.analysis {
            Analysis::Uub => process_uub_query(sh, st, cur, &mut result, &src[..np])?,
            Analysis::NumLsb => process_num_lsb_query(sh, st, cur, &mut result, &src[..np])?,
        }
        st.results.as_mut_slice()[cur.result_index] = result;
        let num_queries = st.queries.len();
        if num_queries > prev_num_queries {
            st.queries.as_mut_slice()[prev_num_queries - 1].pushed_queries = (num_queries - prev_num_queries) as u32;
            continue;
        }
        if keyed {
            st.ht.insert(sh, cur.scalar, result)?;
        }
        st.queries.pop();
    }
    Ok(st.results.as_slice()[0])
}

/// `process_uub_query` (:2140-2157).
fn process_uub_query<'a>(
    sh: &Shader<'_, 'a>,
    st: &mut State<'_, 'a>,
    q: Query,
    result: &mut u32,
    src: &[u32],
) -> R<()> {
    let (d, _) = q.scalar;
    *result = bitmask(sh.def(d).bits as u32);
    match sh.instr(sh.def_instr(d)).kind {
        Kind::LoadConst { .. } => *result = as_uint(sh, q.scalar) as u32,
        /* get_intrinsic_uub and get_tex_uub: nothing for ES 2 */
        Kind::Intrinsic { .. } | Kind::Tex(_) => {}
        Kind::Alu { .. } => get_alu_uub(sh, st, q, result, src)?,
        Kind::Phi => get_phi_query(sh, st, q, result, src)?,
        _ => {}
    }
    Ok(())
}

/// `process_num_lsb_query` (:2617-2632).
fn process_num_lsb_query<'a>(
    sh: &Shader<'_, 'a>,
    st: &mut State<'_, 'a>,
    q: Query,
    result: &mut u32,
    src: &[u32],
) -> R<()> {
    let (d, _) = q.scalar;
    *result = 0;
    match sh.instr(sh.def_instr(d)).kind {
        Kind::LoadConst { .. } => {
            let val = as_uint(sh, q.scalar);
            *result = if val != 0 { val.trailing_zeros() } else { sh.def(d).bits as u32 };
        }
        Kind::Alu { .. } => get_alu_num_lsb(sh, st, q, result, src)?,
        /* get_intrinsic_num_lsb: nothing for ES 2 */
        Kind::Phi => get_phi_query(sh, st, q, result, src)?,
        _ => {}
    }
    Ok(())
}

/// `get_alu_num_lsb` (:2518-2615).
fn get_alu_num_lsb<'a>(sh: &Shader<'_, 'a>, st: &mut State<'_, 'a>, q: Query, result: &mut u32, src: &[u32]) -> R<()> {
    use NirOp::*;
    let Some(op) = alu_op(sh, q.scalar) else { return Ok(()) };
    let s = |i: u32| chase_alu_src(sh, q.scalar, i);
    if q.pushed_queries == 0 {
        match op {
            Ior | Ixor | Iadd | Iand | Imul | Pack64_2x32Split => {
                st.push(sh, s(0))?;
                st.push(sh, s(1))?;
            }
            Ishl | U2u64 => st.push(sh, s(0))?,
            Ishr | Ushr => {
                if is_const(sh, s(1)) {
                    st.push(sh, s(0))?;
                }
            }
            Bcsel => {
                st.push(sh, s(1))?;
                st.push(sh, s(2))?;
            }
            _ => {}
        }
        return Ok(());
    }
    let def_bits = sh.def(q.scalar.0).bits as u32;
    match op {
        Ior | Ixor | Iadd | Bcsel => *result = src[0].min(src[1]),
        Iand => *result = src[0].max(src[1]),
        Imul => *result = (src[0] + src[1]).min(def_bits),
        Ishl => {
            let src1 = s(1);
            let mask = def_bits - 1;
            let amount = if is_const(sh, src1) { (as_uint(sh, src1) as u32) & mask } else { 0 };
            *result = (src[0] + amount).min(def_bits);
        }
        Ishr | Ushr => {
            let amount = (as_uint(sh, s(1)) as u32) & (def_bits - 1);
            *result = src[0].saturating_sub(amount);
        }
        U2u64 => {
            let src0 = s(0);
            *result = if src[0] == sh.def(src0.0).bits as u32 { 64 } else { src[0] };
        }
        Pack64_2x32Split => *result = if src[0] < 32 { src[0] } else { 32 + src[1] },
        _ => {}
    }
    Ok(())
}

/// `get_alu_uub` (:1815-2117).
fn get_alu_uub<'a>(sh: &Shader<'_, 'a>, st: &mut State<'_, 'a>, q: Query, result: &mut u32, src: &[u32]) -> R<()> {
    use NirOp::*;
    let Some(op) = alu_op(sh, q.scalar) else { return Ok(()) };
    let def_bits = sh.def(q.scalar.0).bits as u32;
    /* Early exit for unsupported ALU opcodes. */
    match op {
        Umin | Imin | Imax | Umax | Iand | Ior | Ixor | Ishl | Imul | Ushr | Ishr | Iadd | Umod | Udiv | Bcsel
        | B32csel | Ubfe | Bfi | Bfm | BitfieldSelect | Msad4x8 | ExtractU8 | ExtractI8 | ExtractU16 | ExtractI16
        | B2i8 | B2i16 | B2i32 => {}
        U2u1 | U2u8 | U2u16 | U2u32 => {
            if sh.def(chase_alu_src(sh, q.scalar, 0).0).bits > 32 {
                /* If src is >32 bits, return max */
                return Ok(());
            }
        }
        Fsat | Fmul | FmulRtz | Fmulz | F2u32 | F2i32 => {
            if sh.def(chase_alu_src(sh, q.scalar, 0).0).bits != 32 {
                /* Only 32bit floats support for now, return max */
                return Ok(());
            }
        }
        BitCount => {
            let bits = sh.def(chase_alu_src(sh, q.scalar, 0).0).bits as u32;
            if bits > 32 {
                *result = bits;
                return Ok(());
            }
        }
        _ => return Ok(()),
    }
    if q.pushed_queries == 0 {
        for i in 0..op.info().num_inputs as u32 {
            st.push(sh, chase_alu_src(sh, q.scalar, i))?;
        }
        return Ok(());
    }
    let max = bitmask(def_bits);
    let s = |i: u32| chase_alu_src(sh, q.scalar, i);
    match op {
        Umin => *result = src[0].min(src[1]),
        Imin | Imax | Umax => *result = src[0].max(src[1]),
        Iand | Ior | Ixor => {
            let (s0, s1) = (s(0), s(1));
            let combine = |a: u64, b: u64| if op == Iand { a & b } else { a | b };
            *result = if is_const(sh, s0) {
                combine(bitmask(last_bit(src[1] as u64)) as u64, as_uint(sh, s0)) as u32
            } else if is_const(sh, s1) {
                combine(bitmask(last_bit(src[0] as u64)) as u64, as_uint(sh, s1)) as u32
            } else {
                combine(bitmask(last_bit(src[0] as u64)) as u64, bitmask(last_bit(src[1] as u64)) as u64) as u32
            };
        }
        Ishl => {
            let src1 = src[1].min(def_bits - 1);
            /* check overflow */
            if last_bit(src[0] as u64) + src1 <= def_bits {
                *result = src[0].wrapping_shl(src1);
            }
            *result = (*result).min(max);
            let s1 = s(1);
            if is_const(sh, s1) {
                let const_val = 1u32.wrapping_shl((as_uint(sh, s1) as u32) & (def_bits - 1));
                *result = (*result).min(max / const_val * const_val);
            }
        }
        Imul => {
            /* check overflow */
            if src[0] == 0 || src[0].wrapping_mul(src[1]) / src[0] == src[1] {
                *result = src[0].wrapping_mul(src[1]);
            }
            *result = (*result).min(max);
            let (s0, s1) = (s(0), s(1));
            let k = if is_const(sh, s0) {
                Some(as_uint(sh, s0) as u32)
            } else if is_const(sh, s1) {
                Some(as_uint(sh, s1) as u32)
            } else {
                None
            };
            if let Some(const_val) = k {
                *result = max.checked_div(const_val).map_or(0, |q| (*result).min(q * const_val));
            }
        }
        Ushr | Ishr => {
            let s1 = s(1);
            let mask = def_bits - 1;
            let shifts = is_const(sh, s1) && (op == Ushr || src[0] <= 2147483647);
            *result = if shifts { src[0].wrapping_shr((as_uint(sh, s1) as u32) & mask) } else { src[0] };
        }
        Iadd => {
            /* check overflow */
            if src[0].wrapping_add(src[1]) >= src[0] {
                *result = src[0].wrapping_add(src[1]);
            }
            *result = (*result).min(max);
        }
        Umod => *result = if src[1] != 0 { src[1] - 1 } else { 0 },
        Udiv => {
            let s1 = s(1);
            *result = if is_const(sh, s1) { src[0].checked_div(as_uint(sh, s1) as u32).unwrap_or(0) } else { src[0] };
        }
        Bcsel | B32csel => *result = src[1].max(src[2]),
        Ubfe => *result = bitmask(src[2].min(def_bits)),
        Bfm => {
            let s1 = s(1);
            *result = if is_const(sh, s1) {
                let src0 = src[0].min(31);
                let src1 = (as_uint(sh, s1) as u32) & 0x1f;
                bitmask(src0) << src1
            } else {
                let (src0, src1) = (src[0].min(31), src[1].min(31));
                bitmask((src0 + src1).min(32))
            };
        }
        Bfi => {
            let s0s = s(0);
            let s1 = bitmask(last_bit(src[1] as u64)) as u64;
            let s2 = bitmask(last_bit(src[2] as u64)) as u64;
            *result = if is_const(sh, s0s) {
                let s0 = as_uint(sh, s0s);
                /* This case should be eliminated by opt_algebraic. */
                if s0 == 0 {
                    s2 as u32
                } else {
                    let x = s0.trailing_zeros();
                    ((s0 & (s1 << x)) | (!s0 & s2)) as u32
                }
            } else {
                let s0 = bitmask(last_bit(src[0] as u64)) as u64;
                (s0 | s2) as u32
            };
        }
        BitfieldSelect => {
            let s0s = s(0);
            let s1 = bitmask(last_bit(src[1] as u64)) as u64;
            let s2 = bitmask(last_bit(src[2] as u64)) as u64;
            *result = if is_const(sh, s0s) {
                let s0 = as_uint(sh, s0s);
                ((s0 & s1) | (!s0 & s2)) as u32
            } else {
                let s0 = bitmask(last_bit(src[0] as u64)) as u64;
                ((s0 & s1) | s2) as u32
            };
        }
        /* limited floating-point support for f2u32(fmul(load_input(),
         * <constant>)) */
        F2i32 | F2u32 => {
            if src[0] < 0x4f800000 {
                *result = f32::from_bits(src[0]) as u32;
            }
        }
        Fmul | FmulRtz | Fmulz => {
            if src[0] < 0x7f800000 && src[1] < 0x7f800000 {
                /* not a proper rounding-up multiplication, but should be
                 * good enough */
                let max_f = ceil32(f32::from_bits(src[0])) * ceil32(f32::from_bits(src[1]));
                *result = max_f.to_bits();
            }
        }
        Fsat => *result = 0x3f800000,
        U2u1 | U2u8 | U2u16 | U2u32 => *result = src[0].min(max),
        B2i8 | B2i16 | B2i32 => *result = 1,
        Msad4x8 => *result = (src[2] as u64 + 4 * 255).min(u32::MAX as u64) as u32,
        ExtractU8 => *result = src[0].min(u8::MAX as u32),
        ExtractI8 => *result = if src[0] >= 0x80 { max } else { src[0].min(i8::MAX as u32) },
        ExtractU16 => *result = src[0].min(u16::MAX as u32),
        ExtractI16 => *result = if src[0] >= 0x8000 { max } else { src[0].min(i16::MAX as u32) },
        BitCount => *result = last_bit(src[0] as u64),
        _ => {}
    }
    Ok(())
}

/// `search_phi_bcsel` (:1452-1491): at most `buf.len()` phi or bcsel
/// sources, gathered recursively.
fn search_phi_bcsel<'a>(
    sh: &Shader<'_, 'a>,
    scalar: Scalar,
    buf: &mut [Scalar],
    visited: &mut AVec<'a, DefId>,
) -> R<usize> {
    let mut buf_size = buf.len();
    if visited.as_slice().contains(&scalar.0) {
        return Ok(0);
    }
    visited.push(sh.arena, scalar.0).map_err(oos)?;
    let i = sh.def_instr(scalar.0);
    if let Kind::Phi = sh.instr(i).kind {
        let mut num_sources_left = sh.instr_num_srcs(i) as usize;
        if buf_size >= num_sources_left {
            let mut total_added = 0;
            let srcs: AVec<DefId> = {
                let mut v = AVec::new();
                for s in sh.instr_srcs(i) {
                    v.push(sh.arena, sh.src_def(s)).map_err(oos)?;
                }
                v
            };
            for &d in srcs.as_slice() {
                num_sources_left -= 1;
                let room = buf_size - num_sources_left;
                let added = search_phi_bcsel(sh, (d, scalar.1), &mut buf[total_added..total_added + room], visited)?;
                buf_size -= added;
                total_added += added;
            }
            srcs.release(sh.arena);
            return Ok(total_added);
        }
    }
    if let Some(op @ (NirOp::Bcsel | NirOp::B32csel)) = alu_op(sh, scalar) {
        let _ = op;
        if buf_size >= 2 {
            let src1 = chase_alu_src(sh, scalar, 1);
            let src2 = chase_alu_src(sh, scalar, 2);
            let mut added = search_phi_bcsel(sh, src1, &mut buf[..buf_size - 1], visited)?;
            buf_size -= added;
            added += search_phi_bcsel(sh, src2, &mut buf[added..added + buf_size], visited)?;
            return Ok(added);
        }
    }
    buf[0] = scalar;
    Ok(1)
}

/// `get_phi_query` (:1557-1589) with `get_phi_uub` (:2134-2138): the
/// largest bound of the sources, the bit size's mask while a loop header
/// phi is in its cycle; with `get_phi_num_lsb` (:2511-2516): the fewest
/// zero bits of the sources, 0 while in the cycle.
fn get_phi_query<'a>(sh: &Shader<'_, 'a>, st: &mut State<'_, 'a>, q: Query, result: &mut u32, src: &[u32]) -> R<()> {
    let phi = sh.def_instr(q.scalar.0);
    if sh.instr_num_srcs(phi) == 0 {
        return Ok(());
    }
    if q.pushed_queries != 0 {
        *result = src[0];
        for &s in &src[1..] {
            *result = match st.analysis {
                Analysis::Uub => (*result).max(s),
                Analysis::NumLsb => (*result).min(s),
            };
        }
        return Ok(());
    }
    let block = sh.instr(phi).block;
    let prev = sh.cf(sh.block(block).cf).prev;
    if prev.is_none() || matches!(sh.cf(prev).kind, CfKind::Block(_)) {
        /* Resolve cycles by inserting safe_value into range_ht. */
        let safe_value = match st.analysis {
            Analysis::Uub => bitmask(sh.def(q.scalar.0).bits as u32),
            Analysis::NumLsb => 0,
        };
        st.ht.insert(sh, q.scalar, safe_value)?;
        let mut visited = AVec::new();
        let mut defs = [(DefId::NONE, 0u8); 64];
        let def_count = search_phi_bcsel(sh, q.scalar, &mut defs, &mut visited)?;
        visited.release(sh.arena);
        for &d in &defs[..def_count] {
            st.push(sh, d)?;
        }
    } else {
        let srcs: AVec<DefId> = {
            let mut v = AVec::new();
            for s in sh.instr_srcs(phi) {
                v.push(sh.arena, sh.src_def(s)).map_err(oos)?;
            }
            v
        };
        for &d in srcs.as_slice() {
            st.push(sh, (d, q.scalar.1))?;
        }
        srcs.release(sh.arena);
    }
    Ok(())
}

/// `nir_alu_src_comp_get_uint` (nir.h:3343-3353): the constant behind
/// component `comp` of ALU source `k` of `alu`, through movs and vectors.
fn alu_src_comp_get_uint(sh: &Shader, alu: super::InstrId, k: u32, comp: u8) -> Option<u64> {
    let s = sh.instr_src(alu, k);
    let scalar = super::nir_builder::scalar_chase_movs(sh, sh.src_def(s), sh.src(s).swizzle[comp as usize]);
    is_const(sh, scalar).then(|| as_uint(sh, scalar))
}

/// `nir_def_bits_used` (nir_range_analysis.c:2476-2480): the bits of
/// component `comp` of `d` that its users read, as far as two levels of
/// users tell (`ssa_def_bits_used`, :2190-2474). The intrinsic cases are
/// subgroup and Intel operations no ES 2 shader has: an intrinsic use
/// gives every bit, as Mesa's default does.
pub fn def_bits_used(sh: &Shader, d: DefId, comp: u8) -> u64 {
    ssa_def_bits_used(sh, d, comp, 2)
}

fn ssa_def_bits_used(sh: &Shader, d: DefId, comp: u8, recur: i32) -> u64 {
    let bit_size = sh.def(d).bits as u32;
    let all_bits = if bit_size >= 64 { u64::MAX } else { (1u64 << bit_size) - 1 };
    let mut bits_used = 0u64;
    /* Limit recursion */
    if recur <= 0 {
        return all_bits;
    }
    let recur = recur - 1;
    /* Mesa's `comp` is the parameter itself: a scalar use sets it to 0
     * for the uses after it too. */
    let mut comp = comp;
    for s in sh.foreach_use(d) {
        let super::Parent::Instr(user) = sh.src_parent(s) else { return all_bits };
        match sh.instr(user).kind {
            Kind::Alu { op, .. } => {
                let src_idx = sh.instr_srcs(user).position(|x| x == s).unwrap_or(0) as u32;
                let user_def = sh.instr(user).def;
                let swz = sh.src(s).swizzle;
                /* Only look at scalar or trivial ALU. */
                if sh.def(user_def).comps == 1 && swz[0] == comp {
                    comp = 0;
                } else {
                    let n = sh.ssa_alu_instr_src_components(user, src_idx) as usize;
                    let trivial = sh.def(d).comps as usize == n && (0..n).all(|k| swz[k] as usize == k);
                    if !trivial {
                        return all_bits;
                    }
                }
                match op {
                    NirOp::U2u8
                    | NirOp::I2i8
                    | NirOp::U2u16
                    | NirOp::I2i16
                    | NirOp::U2u32
                    | NirOp::I2i32
                    | NirOp::U2u64
                    | NirOp::I2i64 => {
                        let mut def_bits_used = ssa_def_bits_used(sh, user_def, comp, recur);
                        /* If one of the sign-extended bits is used, set the
                         * last src bit as used. */
                        if matches!(op, NirOp::I2i8 | NirOp::I2i16 | NirOp::I2i32 | NirOp::I2i64)
                            && def_bits_used & !all_bits != 0
                        {
                            def_bits_used |= 1u64 << (bit_size - 1);
                        }
                        bits_used |= def_bits_used & all_bits;
                    }
                    NirOp::ExtractU8 | NirOp::ExtractI8 | NirOp::ExtractU16 | NirOp::ExtractI16 => {
                        let Some(chunk) = (if src_idx == 0 { alu_src_comp_get_uint(sh, user, 1, comp) } else { None })
                        else {
                            return all_bits;
                        };
                        let mut defs_bits_used = ssa_def_bits_used(sh, user_def, comp, recur);
                        let field_bits: u64 = if matches!(op, NirOp::ExtractU8 | NirOp::ExtractI8) { 8 } else { 16 };
                        let field_bitmask = (1u64 << field_bits) - 1;
                        if matches!(op, NirOp::ExtractI8 | NirOp::ExtractI16) && defs_bits_used & !field_bitmask != 0 {
                            defs_bits_used |= 1u64 << (field_bits - 1);
                        }
                        bits_used |= (field_bitmask & defs_bits_used).wrapping_shl((chunk * field_bits) as u32);
                    }
                    NirOp::Ishl | NirOp::Ishr | NirOp::Ushr => {
                        let shift = if src_idx == 0 { alu_src_comp_get_uint(sh, user, 1, comp) } else { None };
                        if let Some(shift) = shift {
                            let shift = (shift & (bit_size as u64 - 1)) as u32;
                            let mut def_bits_used = ssa_def_bits_used(sh, user_def, comp, recur);
                            /* If one of the sign-extended bits is used, set
                             * the "last src bit before shifting" as used. */
                            if op == NirOp::Ishr && def_bits_used & !(all_bits >> shift) != 0 {
                                def_bits_used |= 1u64 << (bit_size - 1 - shift);
                            }
                            /* Reverse the shift to get the bits before
                             * shifting. */
                            if op == NirOp::Ushr || op == NirOp::Ishr {
                                bits_used |= (def_bits_used << shift) & all_bits;
                            } else {
                                bits_used |= def_bits_used >> shift;
                            }
                        } else if src_idx == 1 {
                            bits_used |= sh.def(user_def).bits as u64 - 1;
                        } else {
                            return all_bits;
                        }
                    }
                    NirOp::Iand | NirOp::Ior => {
                        let Some(other_src) = alu_src_comp_get_uint(sh, user, 1 - src_idx, comp) else {
                            return all_bits;
                        };
                        let used = ssa_def_bits_used(sh, user_def, comp, recur);
                        if op == NirOp::Iand {
                            bits_used |= used & other_src;
                        } else {
                            bits_used |= used & !other_src;
                        }
                    }
                    NirOp::Ibfe | NirOp::Ubfe => {
                        let offset = if src_idx == 0 { alu_src_comp_get_uint(sh, user, 1, comp) } else { None };
                        if let Some(offset) = offset {
                            let mut def_bits_used = ssa_def_bits_used(sh, user_def, comp, recur);
                            let ubits = sh.def(user_def).bits as u64;
                            let offset = offset & (ubits - 1);
                            let bits_c = alu_src_comp_get_uint(sh, user, 2, comp);
                            let bits = match bits_c {
                                Some(v) => v & (ubits - 1),
                                /* Worst case if bits is not constant. */
                                None => ubits - offset,
                            };
                            let field_bitmask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
                            /* Mesa's `~1u` is 32 bits wide, zero-extended. */
                            let not_test = if bits_c.is_some() { !field_bitmask } else { (!1u32) as u64 };
                            if op == NirOp::Ibfe && def_bits_used & not_test != 0 {
                                if bits_c.is_some() {
                                    def_bits_used |= 1u64.wrapping_shl(bits.wrapping_sub(1) as u32);
                                } else {
                                    def_bits_used |= field_bitmask;
                                }
                            }
                            bits_used |= (field_bitmask & def_bits_used) << offset;
                        } else if src_idx == 1 || src_idx == 2 {
                            let s0 = sh.src_def(sh.instr_src(user, 0));
                            bits_used |= sh.def(s0).bits as u64 - 1;
                        } else {
                            return all_bits;
                        }
                    }
                    NirOp::Imul24 | NirOp::Umul24 => bits_used |= all_bits & 0xff_ffff,
                    NirOp::Mov => bits_used |= ssa_def_bits_used(sh, user_def, comp, recur),
                    NirOp::Bcsel => {
                        if src_idx == 0 {
                            bits_used |= 0x1;
                        } else {
                            bits_used |= ssa_def_bits_used(sh, user_def, comp, recur);
                        }
                    }
                    /* We don't know what this op does */
                    _ => return all_bits,
                }
            }
            Kind::Phi => bits_used |= ssa_def_bits_used(sh, sh.instr(user).def, comp, recur),
            _ => return all_bits,
        }
        /* If we've somehow shown that all our bits are used, we're done */
        debug_assert!(bits_used & !all_bits == 0);
        if bits_used == all_bits {
            return all_bits;
        }
    }
    bits_used
}
