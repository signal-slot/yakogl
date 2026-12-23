// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io.c (get_io_offset)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c (nir_deref_instr_is_known_out_of_bounds)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (nir_amul_imm)
// Upstream-Copyright: Copyright (C) 2014, 2018 Intel Corporation (nir_lower_io.c, nir_deref.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The offset `nir_lower_io` gives an access through an array or matrix
//! element (S7c): the deref chain from the variable to the element as
//! arithmetic on the indices, in the type size the caller's pass counts
//! in (vec4 slots for IO, dwords for the packed uniforms).

use super::{Builder, DefId, Deref, DerefType, Kind, NirOp, PassError, Shader, Type};

type R<T> = Result<T, PassError>;

fn refuse<T>(pass: &'static str, shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass, shape })
}

/// The deref of `d`, when `d` is one.
fn deref_of(sh: &Shader, d: DefId) -> Option<Deref> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr),
        _ => None,
    }
}

/// `glsl_get_length` of an array, matrix or vector type.
fn length(ty: Type) -> u32 {
    if ty.array != 0 {
        ty.array
    } else if ty.cols > 1 {
        ty.cols as u32
    } else {
        ty.vec as u32
    }
}

/// The most links a chain holds: a structure uniform's (from_ir/
/// struct_uniforms.rs) nests up to the front end's 16 structures, with an
/// element and a column more.
const N: usize = 20;

/// One link of a chain, from the variable outwards: an array element (the
/// element's type, the index) or a structure's field (the structure's
/// type, the field).
#[derive(Clone, Copy)]
enum Link {
    Array(Type, DefId),
    Struct(Type, u32),
}

/// The links of the chain that ends at `d`, from the variable outwards
/// (`nir_deref_path` without the variable's deref). Refused: a vector
/// component (no reference pair has one here).
fn chain(sh: &Shader, pass: &'static str, d: DefId) -> R<([Link; N], usize)> {
    let mut path = [Link::Struct(Type::vec(super::BaseType::Float, 0), 0); N];
    let mut n = 0;
    let mut at = d;
    loop {
        let Some(dr) = deref_of(sh, at) else { return refuse(pass, "an access through a non-deref") };
        if dr.deref_type == DerefType::Var {
            break;
        }
        if n == N {
            return refuse(pass, "a deref chain of more than twenty links");
        }
        let i = sh.def_instr(at);
        let parent = sh.src_def(sh.instr_src(i, 0));
        let Some(p) = deref_of(sh, parent) else { return refuse(pass, "an access through a non-deref") };
        path[n] = match dr.deref_type {
            DerefType::Array => {
                if p.ty.array == 0 && p.ty.cols == 1 {
                    return refuse(pass, "a deref of a vector component");
                }
                Link::Array(dr.ty, sh.src_def(sh.instr_src(i, 1)))
            }
            DerefType::Struct(f) => Link::Struct(p.ty, f),
            _ => return refuse(pass, "a deref other than of a variable, an array element or a structure field"),
        };
        n += 1;
        at = parent;
    }
    path[..n].reverse();
    Ok((path, n))
}

/// `type_size` of `ty` with a structure in it: a structure the sum of its
/// fields' (`glsl_count_dword_slots`, `glsl_count_attribute_slots`), times
/// an array's length. Refused: a structure whose fields are not all known
/// (a print's, [`super::StructEntry`]).
pub fn size_of(sh: &Shader, pass: &'static str, ty: Type, type_size: fn(Type) -> u32) -> R<u32> {
    let super::BaseType::Struct(s) = ty.base else { return Ok(type_size(ty)) };
    if !sh.struct_is_whole(s) {
        return refuse(pass, "a uniform of a structure type (its layout is not known)");
    }
    let mut n = 0;
    let mut k = 0;
    while let Some((_, f)) = sh.struct_field(s, k) {
        n += size_of(sh, pass, f, type_size)?;
        k += 1;
    }
    Ok(n * ty.array.max(1))
}

/// The constant value of `d` when it is a `load_const` (`nir_src_is_const`,
/// `nir_src_as_uint`).
pub fn as_const(sh: &Shader, d: DefId) -> Option<u64> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => Some(sh.const_values(i)[0]),
        _ => None,
    }
}

/// `nir_deref_instr_is_known_out_of_bounds` (nir_deref.c:143-154): an
/// array deref in the chain of `d` whose index is a constant at or past
/// its parent's length.
pub fn known_out_of_bounds(sh: &Shader, d: DefId) -> bool {
    let mut at = d;
    while let Some(dr) = deref_of(sh, at) {
        if !matches!(dr.deref_type, DerefType::Array | DerefType::Struct(_)) {
            return false;
        }
        let i = sh.def_instr(at);
        let parent = sh.src_def(sh.instr_src(i, 0));
        let Some(p) = deref_of(sh, parent) else { return false };
        if dr.deref_type == DerefType::Array
            && as_const(sh, sh.src_def(sh.instr_src(i, 1))).is_some_and(|c| c >= length(p.ty) as u64)
        {
            return true;
        }
        at = parent;
    }
    false
}

/// `nir_amul_imm` (nir_builder.h:1129-1180) on panfrost: no `has_amul`,
/// no `lower_bitops`, so 0 is a constant 0, 1 the value itself, a power of
/// two an `ishl` and anything else an `imul`, each after its constant.
fn amul_imm(b: &mut Builder, x: DefId, y: u32) -> R<DefId> {
    let bits = b.sh.def(x).bits;
    Ok(match y {
        0 => b.imm(bits, 0)?,
        1 => x,
        _ if y.is_power_of_two() => {
            let s = b.imm(32, y.trailing_zeros() as u64)?;
            b.alu(NirOp::Ishl, &[x.into(), s.into()])?
        }
        _ => {
            let c = b.imm(bits, y as u64)?;
            b.alu(NirOp::Imul, &[x.into(), c.into()])?
        }
    })
}

/// `get_io_offset` (nir_lower_io.c:245-306) of a stage that has no arrayed
/// or compact IO: a constant 0, then for each array element of the chain
/// of `deref` (from the variable outwards) `nir_iadd` of the offset and the
/// index times the element's size (`type_size`). Built at `b`'s cursor.
pub fn io_offset(b: &mut Builder, pass: &'static str, deref: DefId, type_size: fn(Type) -> u32) -> R<DefId> {
    let (path, n) = chain(b.sh, pass, deref)?;
    /* "Just emit code and let constant-folding go to town" */
    let mut offset = b.imm(32, 0)?;
    for &link in &path[..n] {
        match link {
            Link::Array(ty, index) => {
                let size = size_of(b.sh, pass, ty, type_size)?;
                let mul = amul_imm(b, index, size)?;
                offset = b.alu(NirOp::Iadd, &[offset.into(), mul.into()])?;
            }
            /* the fields before it (nir_lower_io.c:279-290), by
             * `nir_iadd_imm`: none for an offset of 0 */
            Link::Struct(parent, f) => {
                let super::BaseType::Struct(s) = parent.base else {
                    return refuse(pass, "a structure field of no structure");
                };
                let mut field_offset = 0;
                for k in 0..f {
                    let (_, t) =
                        b.sh.struct_field(s, k)
                            .ok_or(PassError::Refused { pass, shape: "a structure field the type does not have" })?;
                    field_offset += size_of(b.sh, pass, t, type_size)?;
                }
                if field_offset != 0 {
                    let c = b.imm(32, u64::from(field_offset))?;
                    offset = b.alu(NirOp::Iadd, &[offset.into(), c.into()])?;
                }
            }
        }
    }
    Ok(offset)
}

/// `simplify_offset_src` (nir_lower_io.c:340-348): a run-time offset into
/// an IO variable of one slot is 0, a new constant.
pub fn simplify_offset_src(b: &mut Builder, offset: DefId, num_slots: u32) -> R<DefId> {
    if num_slots == 1 && as_const(b.sh, offset).is_none() {
        return Ok(b.imm(32, 0)?);
    }
    Ok(offset)
}

#[cfg(test)]
mod tests {
    use super::super::io_link::{lower_io, lower_uniforms, TypeSize};
    use super::super::opt_constant_folding::opt_constant_folding;
    use super::super::parse::check;
    use super::super::Stage;

    /// A uniform array read at a run-time index: the offset is the index
    /// times the element's dwords (1: the index itself) after the constant
    /// 0, and the UBO load's alignment is the multiplier's. uniarray_vs
    /// (vertex), Mesa's prints before the state tracker's `nir_lower_io`
    /// of the uniforms and after its `nir_lower_uniforms_to_ubo`
    /// (`NIR_DEBUG=print_vs` on the drm-shim).
    #[test]
    fn a_run_time_index_scales_into_the_ubo_offset() {
        check(Stage::Vertex, RUN_TIME_INDEX_BEFORE, Some(RUN_TIME_INDEX_AFTER), &mut |sh| {
            lower_uniforms(sh).map(|p| p.0)
        });
    }

    const RUN_TIME_INDEX_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp int ui_two (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float[4] u_arr (1, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = deref_var &ui_two (uniform highp int)
    32     %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &u_arr (uniform highp float[4])
    32     %5 = deref_array &(*%4)[%3] (uniform highp float)  // &u_arr[%3]
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = mov %1.x
    32     %8 = mov %1.y
    32     %9 = mov %1.z
    32    %10 = mov %1.w
    32x4  %11 = vec4 %7, %8, %9, %10
                @store_output (%11, %0 (0x0)) (base=0, range=0, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1 no_signed_zero, xfb())  // gl_Position
    32    %12 = ffma %6, %0 (0.000000), %6 // exact, preserve:inf,nan
                @store_output (%12, %0 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v_color
                // succs: b1
    block b1:
}
";

    const RUN_TIME_INDEX_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp int ui_two (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float[4] u_arr (1, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[2] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = deref_var &ui_two (uniform highp int)
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000002)
    32     %6 = ishl %3 (0x0), %5 (0x2)
    32     %7 = @load_ubo (%4 (0x0), %6) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %8 = deref_var &u_arr (uniform highp float[4])
    32     %9 = deref_array &(*%8)[%7] (uniform highp float)  // &u_arr[%7]
    32    %10 = load_const (0x00000000)
    32    %11 = iadd %10 (0x0), %7
    32    %12 = load_const (0x00000000 = 0.000000)
    32    %13 = load_const (0x00000002)
    32    %14 = ishl %11, %13 (0x2)
    32    %15 = load_const (0x00000004)
    32    %16 = iadd %14, %15 (0x4)
    32    %17 = @load_ubo (%12 (0x0), %16) (access=none, align_mul=4, align_offset=0, range_base=4, range=16)
    32    %18 = mov %1.x
    32    %19 = mov %1.y
    32    %20 = mov %1.z
    32    %21 = mov %1.w
    32x4  %22 = vec4 %18, %19, %20, %21
                @store_output (%22, %0 (0x0)) (base=0, range=0, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1 no_signed_zero, xfb())  // gl_Position
    32    %23 = ffma %17, %0 (0.000000), %17 // exact, preserve:inf,nan
                @store_output (%23, %0 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v_color
                // succs: b1
    block b1:
}
";

    /// An attribute matrix read through a column: the offset is iadd(0,
    /// column) in vec4 slots, the range and the slots the matrix's two.
    /// vsattr_matcol (vertex), Mesa's prints before and after the link's
    /// `nir_lower_io` (`NIR_DEBUG=print_vs` on the drm-shim).
    #[test]
    fn an_attribute_column_offsets_the_input_load() {
        check(Stage::Vertex, ATTRIBUTE_COLUMN_BEFORE, Some(ATTRIBUTE_COLUMN_AFTER), &mut |sh| {
            lower_io(sh, TypeSize::Vec4)
        });
    }

    const ATTRIBUTE_COLUMN_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp mat2 m (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
                @store_deref (%1, %3) (wrmask=xyzw, access=none)
    32     %4 = deref_var &m (shader_in highp mat2)
    32     %5 = deref_array &(*%4)[1] (shader_in highp vec2)  // &m[1]
    32x2   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &b (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &out@v-temp (function_temp mediump vec4)
    32x4  %10 = vec4 %6.x, %6.y, %8.x, %8.y
                @store_deref (%9, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %13 = @load_deref (%11) (access=none)
                @store_deref (%12, %13) (wrmask=xyzw, access=none)
    32    %14 = deref_var &out@v-temp (function_temp mediump vec4)
    32    %15 = deref_var &v (shader_out mediump vec4)
    32x4  %16 = @load_deref (%14) (access=none)
                @store_deref (%15, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

    const ATTRIBUTE_COLUMN_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp mat2 m (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
    block b0:   // preds:
    32     %0 = load_const (0x00000001)
    32     %1 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32     %3 = load_const (0x00000000)
    32x4   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
                @store_deref (%1, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &m (shader_in highp mat2)
    32     %6 = deref_array &(*%5)[1] (shader_in highp vec2)  // &m[1]
    32     %7 = load_const (0x00000000)
    32     %8 = iadd %7 (0x0), %0 (0x1)
    32x2   %9 = @load_input (%8) (base=0, range=2, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=2)  // m
    32    %10 = deref_var &b (shader_in highp vec4)
    32    %11 = load_const (0x00000000)
    32x4  %12 = @load_input (%11 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // b
    32    %13 = deref_var &out@v-temp (function_temp mediump vec4)
    32x4  %14 = vec4 %9.x, %9.y, %12.x, %12.y
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %17 = @load_deref (%15) (access=none)
    32    %18 = load_const (0x00000000)
                @store_output (%17, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %19 = deref_var &out@v-temp (function_temp mediump vec4)
    32    %20 = deref_var &v (shader_out mediump vec4)
    32x4  %21 = @load_deref (%19) (access=none)
    32    %22 = load_const (0x00000000)
                @store_output (%21, %22 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v
                // succs: b1
    block b1:
}
";

    /// The column's constant offset then moves into the base and the
    /// location, one slot (`nir_opt_constant_folding`, the link's next
    /// pass): Mesa's print after it.
    #[test]
    fn the_column_offset_folds_into_the_location() {
        check(Stage::Vertex, ATTRIBUTE_COLUMN_BEFORE, Some(ATTRIBUTE_COLUMN_FOLDED), &mut |sh| {
            lower_io(sh, TypeSize::Vec4)?;
            opt_constant_folding(sh)
        });
    }

    const ATTRIBUTE_COLUMN_FOLDED: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp mat2 m (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32     %3 = load_const (0x00000000)
    32x4   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
                @store_deref (%1, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &m (shader_in highp mat2)
    32     %6 = deref_array &(*%5)[1] (shader_in highp vec2)  // &m[1]
    32     %7 = load_const (0x00000001 = 0.000000)
    32     %8 = load_const (0x00000000)
    32x2   %9 = @load_input (%8 (0x0)) (base=1, range=2, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // m
    32    %10 = deref_var &b (shader_in highp vec4)
    32    %11 = load_const (0x00000000)
    32x4  %12 = @load_input (%11 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // b
    32    %13 = deref_var &out@v-temp (function_temp mediump vec4)
    32x4  %14 = vec4 %9.x, %9.y, %12.x, %12.y
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %17 = @load_deref (%15) (access=none)
    32    %18 = load_const (0x00000000)
                @store_output (%17, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %19 = deref_var &out@v-temp (function_temp mediump vec4)
    32    %20 = deref_var &v (shader_out mediump vec4)
    32x4  %21 = @load_deref (%19) (access=none)
    32    %22 = load_const (0x00000000)
                @store_output (%21, %22 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v
                // succs: b1
    block b1:
}
";
}
