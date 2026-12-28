// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2011, 2012 Intel Corporation
// SPDX-FileCopyrightText: 2021, 2022 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_lower_packed_varyings.c (the rewrite of
//    gl_nir_lower_packed_varyings for scalar and vector varyings)
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c (the slots' component counts of
//    varying_matches_assign_locations)
// Upstream-Copyright: Copyright (C) 2011, 2012 Intel Corporation, Copyright (C) 2021, 2022 Valve
//    Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `gl_nir_lower_packed_varyings`: the link's rewrite of the varyings that
//! share a slot into `packed:` variables of whole slots, on one stage
//! (paths under `src/compiler/glsl/` of Mesa 26.2.1).
//!
//! `assign_final_varying_locations` (gl_nir_link_varyings.c:3769-3915)
//! calls it on each stage after the final places are set (:3895-3912), with
//! the slots' component counts of `varying_matches_assign_locations`
//! (:2964-2968). A varying it lowers (`lower_packed_varying_needs_lowering`,
//! gl_nir_lower_packed_varyings.c:212-251: not made explicit by the
//! enhanced layouts and not a vec4, [`Final::packed`]) becomes a shader
//! temporary; each slot it touches gets one `packed:` variable of the
//! stage's mode, a float vector of that slot's components
//! (`create_or_update_packed_varying`, :260-326), and copies between the
//! two are added:
//!
//! - a vertex shader's output is copied into its slots at the end of
//!   `main` (`lower_output_var`, :878-946: at the end of the impl's last
//!   block, before a `return` or `halt` that ends a block);
//! - a fragment shader's input is copied out of its slots at the start of
//!   `main` (`lower_packed_inputs`, :957-992).
//!
//! An array is copied element by element and a matrix column by column
//! (`lower_arraylike`, :578-626), each element or column of the variable
//! through a `deref_array` of a constant index and named `name[i]`. A vector that crosses a slot boundary is "double
//! parked": its left and right parts are copied separately
//! (`lower_varying`, :674-818). The
//! pass ends with `nir_lower_global_vars_to_local` and
//! `nir_fixup_deref_modes` (:1048-1049), which the caller runs. Mesa
//! calls none of it with `NIR_PASS`, so it prints nothing.
//!
//! Refused by name (the link of an ES 2 program on panfrost reaches none
//! of them once [`super::link_varyings::Placement::finals`] accepts its
//! varyings): a varying that is not a 32-bit scalar, vector or matrix or
//! an array of those (the struct members, the 64-bit casts of
//! `bitwise_assign_pack`), and a varying whose place or
//! slots the places do not give.

use super::super::MaliError;
use super::link_varyings::{Final, Place};
use super::nir_builder::{swizzle, vec};
use super::{
    mode, AluSrc, BaseType, Builder, Cursor, DefId, Ix, JumpKind, Kind, NirIndex, NirIntrinsic, NirOp, PassError,
    Shader, Stage, Type, Var, VarId,
};

const PASS: &str = "gl_nir_lower_packed_varyings";

/// `INTERP_MODE_FLAT` (shader_enums.h).
const INTERP_MODE_FLAT: u8 = 2;

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `MAX_VARYING` (shader_enums.h:322), in slots.
const MAX_VARYING: usize = 32;

/// `VARYING_SLOT_VAR0` (shader_enums.h).
const VAR0: i32 = super::link_varyings::VARYING_SLOT_VAR0;

/// The longest variable name the pass builds (a `packed:` list of names).
const NAME_MAX: usize = 256;

/// A name being built ([`NAME_MAX`] bytes at most): Mesa's `ralloc_asprintf`
/// and `nir_variable_append_namef` of the names below.
struct Name {
    buf: [u8; NAME_MAX],
    len: usize,
}

impl Name {
    fn of(parts: &[&str]) -> R<Name> {
        let mut n = Name { buf: [0; NAME_MAX], len: 0 };
        n.push(parts)?;
        Ok(n)
    }

    fn push(&mut self, parts: &[&str]) -> R<()> {
        for p in parts {
            let end = self.len + p.len();
            if end > NAME_MAX {
                return refuse("a varying name of more than 256 bytes");
            }
            self.buf[self.len..end].copy_from_slice(p.as_bytes());
            self.len = end;
        }
        Ok(())
    }

    fn as_str(&self) -> &str {
        /* the parts are whole `str`s, so the bytes are UTF-8 */
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

/// `lower_packed_varyings_state` (:149-210) as one stage of an ES 2
/// program uses it.
struct State<'p> {
    /// The stage's varying mode (`nir_var_shader_out` of the producer,
    /// `nir_var_shader_in` of the consumer).
    mode: u32,
    /// `components`: each slot's component count, from `VARYING_SLOT_VAR0`
    /// on.
    components: [u8; MAX_VARYING],
    /// `packed_varyings`: the `packed:` variable of each slot, `NONE`
    /// before one is made.
    packed: [VarId; MAX_VARYING],
    places: &'p [Place],
}

/// `components[]` of `varying_matches_assign_locations`
/// (gl_nir_link_varyings.c:2964-2968): each pair writes 4 in every slot it
/// fills and its last component + 1 in its last slot; the pairs go in
/// location order, so a slot keeps the count of its last pair.
fn slot_components(places: &[Place]) -> R<[u8; MAX_VARYING]> {
    let mut components = [0u8; MAX_VARYING];
    for f in places.iter().map(|p| p.fin) {
        let start = (f.location - VAR0) * 4 + i32::from(f.frac);
        let end = start + i32::from(f.comps) - 1;
        if start < 0 || f.comps == 0 || end >= (MAX_VARYING * 4) as i32 {
            return refuse("a varying whose final place is outside the generic slots");
        }
        let (first, last) = ((start / 4) as usize, (end / 4) as usize);
        for c in components[first..last].iter_mut() {
            *c = 4;
        }
        components[last] = components[last].max((end % 4 + 1) as u8);
    }
    Ok(components)
}

/// `gl_nir_lower_packed_varyings` (:994-1050) on `sh` (a vertex shader's
/// outputs, a fragment shader's inputs), the varyings at their final
/// places (`places`, [`super::link_varyings::assign_final_varying_locations`]),
/// without its closing `nir_lower_global_vars_to_local` and
/// `nir_fixup_deref_modes`. Returns whether a varying was lowered.
pub fn gl_nir_lower_packed_varyings(sh: &mut Shader, places: &[Place]) -> R<bool> {
    let mode = if sh.stage == Stage::Vertex { mode::SHADER_OUT } else { mode::SHADER_IN };
    let mut st = State { mode, components: slot_components(places)?, packed: [VarId::NONE; MAX_VARYING], places };
    let mut progress = false;
    /* lower_packed_inputs's builder: shader inputs are lowered at the
     * beginning of main() (:961-962) */
    let mut at = sh.before_impl();
    /* nir_foreach_shader_{out,in}_variable_safe: the `packed:` variables
     * made on the way are at the list's end, past `n` (Mesa skips them by
     * their name, :894-896) */
    let n = sh.num_vars();
    for v in (0..n).map(VarId) {
        let Some(fin) = needs_lowering(&st, sh.var(v))? else { continue };
        progress = true;
        if mode == mode::SHADER_OUT {
            lower_output_var(&mut st, sh, v, fin)?;
        } else {
            at = lower_input_var(&mut st, sh, at, v, fin)?;
        }
    }
    Ok(progress)
}

/// The tests of `lower_output_var` (:881-892) and `lower_packed_inputs`
/// (:968-978) with `lower_packed_varying_needs_lowering` (:212-251): a
/// generic varying of the stage's mode whose final place is packed (no
/// explicit location, not a vec4: [`Final::packed`]). Returns its place.
fn needs_lowering(st: &State, var: &Var) -> R<Option<Final>> {
    if var.mode != st.mode || var.location < VAR0 {
        return Ok(None);
    }
    let Some(p) = st.places.iter().find(|p| (p.fin.location, p.fin.frac) == (var.location, var.location_frac)) else {
        return refuse("a varying at a place the link does not name");
    };
    if !p.fin.packed {
        return Ok(None);
    }
    /* the structures of lower_varying are not ported */
    let t = var.ty;
    if !matches!(t.base, BaseType::Float | BaseType::Int | BaseType::Uint)
        || t.vec == 0
        || t.vec > 4
        || t.cols == 0
        || t.cols > 4
    {
        return refuse("a varying other than a 32-bit scalar, vector or matrix or an array of those (structures)");
    }
    if u32::from(t.vec) * u32::from(t.cols) * t.array.max(1) != u32::from(p.fin.comps) {
        return refuse("a varying whose place has another component count than its type");
    }
    Ok(Some(p.fin))
}

/// `lower_output_var` (:878-946) for a stage other than a geometry shader:
/// the varying becomes a shader temporary, and it is copied into its
/// slots before each `return` or `halt` that ends a block and at the end
/// of the impl's last block.
fn lower_output_var(st: &mut State, sh: &mut Shader, v: VarId, fin: Final) -> R<()> {
    /* Change the old varying into an ordinary global. */
    sh.var_mut(v).mode = mode::SHADER_TEMP;
    let Cursor::AfterBlock(last) = sh.after_impl() else {
        return refuse("an impl that does not end in a block");
    };
    let mut b = sh.start_block();
    while !b.is_none() {
        let next = sh.block_cf_tree_next(b);
        let end = sh.block_last_instr(b);
        let ends_in_return_or_halt =
            !end.is_none() && matches!(sh.instr(end).kind, Kind::Jump { kind: JumpKind::Return | JumpKind::Halt, .. });
        if ends_in_return_or_halt {
            pack_output_var(st, sh, Cursor::BeforeInstr(end), v, fin)?;
        } else if b == last {
            pack_output_var(st, sh, Cursor::AfterBlock(b), v, fin)?;
        }
        b = next;
    }
    Ok(())
}

/// `pack_output_var` (:866-876).
fn pack_output_var(st: &mut State, sh: &mut Shader, at: Cursor, v: VarId, fin: Final) -> R<()> {
    let ty = sh.var(v).ty;
    let name = Name::of(&[sh.var(v).name])?;
    let mut b = Builder::at(sh, at);
    let unpacked = Unpacked { var: v, deref: b.deref_var(v)? };
    let fine = (fin.location * 4 + i32::from(fin.frac)) as u32;
    lower_varying(st, &mut b, Part::Out(None), ty, fine, unpacked, name.as_str())?;
    Ok(())
}

/// `lower_packed_inputs` (:957-992) for one input: the varying becomes a
/// shader temporary and is copied out of its slots at the builder's
/// cursor (`at`: `nir_before_impl` for the first input, then where the
/// copies of the one before ended). Returns the cursor after its copies.
fn lower_input_var(st: &mut State, sh: &mut Shader, at: Cursor, v: VarId, fin: Final) -> R<Cursor> {
    /* Change the old varying into an ordinary global. */
    sh.var_mut(v).mode = mode::SHADER_TEMP;
    let ty = sh.var(v).ty;
    let name = Name::of(&[sh.var(v).name])?;
    let mut b = Builder::at(sh, at);
    let unpacked = Unpacked { var: v, deref: b.deref_var(v)? };
    let fine = (fin.location * 4 + i32::from(fin.frac)) as u32;
    lower_varying(st, &mut b, Part::In(!0), ty, fine, unpacked, name.as_str())?;
    Ok(b.cursor)
}

/// The varying being lowered, now a shader temporary, and the deref of
/// the part of it the copies use (`unpacked_var`, `unpacked_var_deref`: of
/// the whole variable, or of a matrix's column).
#[derive(Clone, Copy)]
struct Unpacked {
    var: VarId,
    deref: DefId,
}

/// What [`lower_varying`] has of the part it copies, by the stage's mode.
#[derive(Clone, Copy)]
enum Part {
    /// A vertex shader's output: the part's value (`rhs_swizzle`), `None`
    /// for the whole varying, which each copy loads itself.
    Out(Option<DefId>),
    /// A fragment shader's input: the part's lanes of the varying
    /// (`writemask`), `!0` for the whole.
    In(u32),
}

/// `lower_arraylike` (:578-626) of an array or a matrix of 32-bit floats
/// (no padding: `dmul` is 1), not a geometry shader's input: each element
/// or column in turn (`glsl_get_length`, `glsl_get_array_element`), the
/// variable's element through a `deref_array` of a constant index (a
/// `load_const` inserted before it) and named `name[i]`. Returns the
/// component after the array or matrix.
fn lower_arraylike(
    st: &mut State,
    b: &mut Builder,
    part: Part,
    ty: Type,
    fine: u32,
    unpacked: Unpacked,
    name: &str,
) -> R<u32> {
    let (len, element_type) = if ty.array != 0 {
        (ty.array, Type { array: 0, ..ty })
    } else {
        (u32::from(ty.cols), Type::vec(ty.base, ty.vec))
    };
    let mut fine = fine;
    for i in 0..len {
        let index = b.imm(32, u64::from(i))?;
        let at = b.sh.deref_array_create(unpacked.deref, index)?;
        b.insert(at)?;
        let element = Unpacked { var: unpacked.var, deref: b.sh.instr(at).def };
        let mut digits = [0u8; 10];
        let sub = Name::of(&[name, "[", decimal(i, &mut digits), "]"])?;
        fine = lower_varying(st, b, part, element_type, fine, element, sub.as_str())?;
    }
    Ok(fine)
}

/// `%d` of `n`, written into `buf`.
fn decimal(n: u32, buf: &mut [u8; 10]) -> &str {
    let mut k = buf.len();
    let mut n = n;
    loop {
        k -= 1;
        buf[k] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 || k == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[k..]).unwrap_or("")
}

/// `lower_varying` (:674-818) of a part of type `ty` (a 32-bit float
/// scalar, vector or matrix or an array of those, [`needs_lowering`]) from the component `fine`
/// (in floats: `VARYING_SLOT_*` * 4 + component) on. Returns the component
/// after the part.
fn lower_varying(
    st: &mut State,
    b: &mut Builder,
    part: Part,
    ty: Type,
    fine: u32,
    unpacked: Unpacked,
    name: &str,
) -> R<u32> {
    if ty.array != 0 || ty.cols > 1 {
        /* Arrays are packed/unpacked by considering each array element in
         * sequence, matrices each column vector (:673-686). */
        return lower_arraylike(st, b, part, ty, fine, unpacked, name);
    }
    let comps = u32::from(ty.vec);
    if comps + fine % 4 > 4 {
        /* This vector is going to be "double parked" across two varying
         * slots, so handle it as two separate assignments (:732-808).
         * 32-bit: no padding (:734-741). */
        let left = 4 - fine % 4;
        let right = comps - left;
        /* the first lane of the write offsets the swizzles (:756-765); a
         * vertex shader's part has the mask ~0u */
        let writemask = match part {
            Part::In(m) => m,
            Part::Out(_) => !0,
        };
        let mut offset = 0;
        if writemask != 0 {
            for i in 0..left {
                if writemask & (1 << i) == 0 {
                    offset += 1;
                } else {
                    break;
                }
            }
        }
        let lane = |k: u32| b"xyzw"[k as usize];
        let mut left_swz = [0u8; 4];
        let mut left_name = [0u8; 4];
        for i in 0..left {
            left_swz[i as usize] = (i + offset) as u8;
            left_name[i as usize] = lane(i + offset);
        }
        let mut right_swz = [0u8; 4];
        let mut right_name = [0u8; 4];
        for i in 0..right {
            right_swz[i as usize] = (i + left + offset) as u8;
            right_name[i as usize] = lane(i + left + offset);
        }
        /* left_components is never 0 for 32 bits (:784-787) */
        let sub = Name::of(&[name, ".", lanes(&left_name[..left as usize])])?;
        let left_part = match part {
            Part::Out(rhs) => {
                let whole = match rhs {
                    Some(d) => d,
                    None => load_deref(b, unpacked.deref)?,
                };
                Part::Out(Some(swizzle(b, whole, &left_swz[..left as usize])?))
            }
            Part::In(_) => Part::In(((1 << left) - 1) << offset),
        };
        let fine = lower_varying(st, b, left_part, Type::vec(ty.base, left as u8), fine, unpacked, sub.as_str())?;
        let sub = Name::of(&[name, ".", lanes(&right_name[..right as usize])])?;
        let right_part = match part {
            Part::Out(rhs) => {
                let whole = match rhs {
                    Some(d) => d,
                    None => load_deref(b, unpacked.deref)?,
                };
                Part::Out(Some(swizzle(b, whole, &right_swz[..right as usize])?))
            }
            Part::In(_) => Part::In(((1 << right) - 1) << (left + offset)),
        };
        return lower_varying(st, b, right_part, Type::vec(ty.base, right as u8), fine, unpacked, sub.as_str());
    }

    /* No special handling is necessary; (un)pack the old varying (now
     * temp) from/into the new packed varying (:809-865). */
    let location = (fine / 4) as i32;
    let frac = fine % 4;
    let slot = (location - VAR0) as usize;
    if slot >= MAX_VARYING || u32::from(st.components[slot]) < comps {
        return refuse("a varying part outside the slots the places give");
    }
    let packed = packed_varying_deref(st, b, location, unpacked.var, name)?;
    match part {
        Part::Out(rhs) => {
            let mask = ((1 << comps) - 1) << frac;
            let value = match rhs {
                Some(d) => d,
                None => load_deref(b, unpacked.deref)?,
            };
            /* bitwise_assign_pack (:374-444): a float or a uint into an int
             * vector is a `mov` of it */
            let value = bitwise(b, packed, ty, value)?;
            create_store_deref(b, packed, value, mask)?;
        }
        Part::In(writemask) => {
            let mut swz = [0u8; 4];
            for (i, s) in swz.iter_mut().enumerate().take(comps as usize) {
                *s = (i as u32 + frac) as u8;
            }
            let whole = load_deref(b, packed)?;
            let value = swizzle(b, whole, &swz[..comps as usize])?;
            /* bitwise_assign_unpack (:449-525): the same out of it */
            let value = bitwise(b, packed, ty, value)?;
            create_store_deref(b, unpacked.deref, value, writemask)?;
        }
    }
    Ok(fine + comps)
}

/// The conversion of `bitwise_assign_pack` and `bitwise_assign_unpack` of
/// `value`, a part of type `ty`, into or out of the vector `packed`:
/// a `mov` when their base types differ.
fn bitwise(b: &mut Builder, packed: DefId, ty: Type, value: DefId) -> R<DefId> {
    if deref_type(b.sh, packed)?.base == ty.base {
        return Ok(value);
    }
    Ok(b.alu(NirOp::Mov, &[AluSrc::from(value)])?)
}

/// `get_packed_varying_deref` (:333-361) without the geometry shader's
/// vertex index, with `create_or_update_packed_varying` (:260-326): the
/// slot's `packed:` variable is made the first time (a float vector, for a
/// flat varying an int one of interpolation flat, of the slot's components, the varying's precision, at the slot), its name
/// extended by `,name` after; then a deref of it.
fn packed_varying_deref(st: &mut State, b: &mut Builder, location: i32, v: VarId, name: &str) -> R<DefId> {
    let slot = (location - VAR0) as usize;
    let unpacked = *b.sh.var(v);
    /* a flat varying, or one of integers, packs into an integer vector of
     * interpolation flat (:277-299) */
    let flat = unpacked.interpolation == INTERP_MODE_FLAT || unpacked.ty.base != BaseType::Float;
    let base = if flat { BaseType::Int } else { BaseType::Float };
    if st.packed[slot].is_none() {
        let full = Name::of(&["packed:", name])?;
        let packed = Var {
            mode: st.mode,
            ty: Type::vec(base, st.components[slot]),
            precision: unpacked.precision,
            location,
            location_frac: 0,
            driver_location: 0,
            interpolation: if flat { INTERP_MODE_FLAT } else { unpacked.interpolation },
            centroid: unpacked.centroid,
            name: b.sh.arena.alloc_str(full.as_str()).map_err(|_| MaliError::OutOfScratch)?,
        };
        st.packed[slot] = b.sh.var_create(packed)?;
    } else {
        let p = st.packed[slot];
        let full = Name::of(&[b.sh.var(p).name, ",", name])?;
        b.sh.var_mut(p).name = b.sh.arena.alloc_str(full.as_str()).map_err(|_| MaliError::OutOfScratch)?;
    }
    Ok(b.deref_var(st.packed[slot])?)
}

/// A swizzle's name (`left_swizzle_name`, `right_swizzle_name`).
fn lanes(n: &[u8]) -> &str {
    core::str::from_utf8(n).unwrap_or("")
}

/// `nir_load_deref` of a variable's deref: all its components, access
/// none.
fn load_deref(b: &mut Builder, deref: DefId) -> R<DefId> {
    let ty = deref_type(b.sh, deref)?;
    Ok(b.intrinsic(NirIntrinsic::LoadDeref, ty.vec, 32, &[deref], &[Ix::Set(NirIndex::Access, 0)])?)
}

/// The type of a variable deref.
fn deref_type(sh: &Shader, deref: DefId) -> R<Type> {
    match sh.instr(sh.def_instr(deref)).kind {
        Kind::Deref(d) => Ok(d.ty),
        _ => Err(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex))),
    }
}

/// `create_store_deref` (:527-557): a value of fewer components than the
/// deref's type is spread over the written lanes, the others `undef`;
/// then `nir_store_deref` (the mask cut to the value's components,
/// nir_builder.h:1990-1997).
fn create_store_deref(b: &mut Builder, deref: DefId, value: DefId, writemask: u32) -> R<()> {
    let comps = deref_type(b.sh, deref)?.vec;
    let mut value = value;
    if b.sh.def(value).comps != comps {
        let mut srcs = [DefId::NONE; 4];
        let mut comp = 0u8;
        for (i, s) in srcs.iter_mut().enumerate().take(usize::from(comps)) {
            if writemask & (1 << i) != 0 {
                *s = swizzle(b, value, &[comp])?;
                comp += 1;
            } else {
                *s = b.undef(1, 32)?;
            }
        }
        value = vec(b, &srcs[..usize::from(comps)])?;
    }
    let n = b.sh.def(value).comps;
    let mask = writemask & ((1u32 << n) - 1);
    b.intrinsic(
        NirIntrinsic::StoreDeref,
        n,
        0,
        &[deref, value],
        &[Ix::Set(NirIndex::WriteMask, mask as i32), Ix::Set(NirIndex::Access, 0)],
    )?;
    Ok(())
}
