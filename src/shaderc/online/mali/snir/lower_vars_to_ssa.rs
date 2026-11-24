// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2016 Intel Corporation
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_lower_vars_to_ssa.c,
// nir_phi_builder.c and nir_deref.c (nir_deref_instr_has_complex_use)
// (MIT; holders from those files' headers). The upstream part stays under
// its licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_lower_vars_to_ssa`: loads and stores of function temporaries
//! become SSA values.
//!
//! The phi builder ([`super::regs`]) gives each variable a value whose
//! defs are the blocks that store it; a phi goes where those blocks'
//! iterated dominance frontier needs one, an `undef` at the start of the
//! impl where a variable is read before any store
//! (`nir_phi_builder_value_get_block_def`, nir_phi_builder.c:190-262). The
//! values are added in the order the variables are first read or written
//! (`direct_deref_nodes`); the walks are Mesa's (`nir_foreach_block`,
//! then `nir_foreach_instr_safe`).
//!
//! What a load and a store become, as `rename_variables` (:614-750):
//!
//! - a load: a `mov` of the value, before the load, whose uses it takes;
//! - a store of every component: the value itself, or a `mov` of it when
//!   the store has fewer components than the value (`nir_swizzle`);
//! - a masked store: a `vecN` of the stored lanes and the old value's
//!   other lanes (:736-750).
//!
//! The deref instructions stay; `nir_remove_dead_variables`
//! ([`super::remove_dead_variables`]) takes them out with the variables.
//!
//! Refused by name: a deref of a function temporary other than of the
//! whole variable (array elements, vector components, struct members:
//! the deref-node tree of :30-220) and a function temporary that is not a
//! vector or scalar. `copy_deref` is not in the
//! intrinsic table (the translation lowers copies, note section 4.5), so
//! `lower_copies_to_load_store` has nothing to do.

use super::super::MaliError;
use super::nir_builder::{swizzle, ty_bits};
use super::regs::{PhiBuilder, Slot};
use super::{
    metadata, mode, op_vec, AluSrc, BlockId, Builder, Cursor, DerefType, InstrId, Kind, NirIndex, NirIntrinsic, NirOp,
    Parent, PassError, Shader, VarId,
};

const PASS: &str = "nir_lower_vars_to_ssa";

type R<T> = Result<T, PassError>;

/// Per variable: the deref node of the variable (`deref_node`, :30-60) and
/// the phi builder's value for the one block.
#[derive(Clone, Copy)]
struct Node {
    /// Read or written by a load or store (in `direct_deref_nodes`).
    direct: bool,
    has_complex_use: bool,
    lower_to_ssa: bool,
    /// Its place in `direct_deref_nodes` (the order of first use), from 1;
    /// 0 when it is not there.
    order: u32,
    /// Its phi builder value (`pb_value`).
    value: u32,
}

/// `nir_lower_vars_to_ssa` (:893-905) on `main`: true when it made
/// progress (a function temporary was read or written).
pub fn lower_vars_to_ssa(sh: &mut Shader) -> R<bool> {
    /* Nothing to do... (:811-813) */
    if !(0..sh.num_vars()).any(|v| sh.var(VarId(v)).mode == mode::FUNCTION_TEMP) {
        return Ok(sh.progress(false, metadata::NONE));
    }
    let nodes = sh
        .arena
        .alloc_filled(
            sh.num_vars() as usize,
            Node { direct: false, has_complex_use: false, lower_to_ssa: false, order: 0, value: 0 },
        )
        .map_err(|_| MaliError::OutOfScratch)?;

    let mut order = 0;
    register_variable_uses(sh, nodes, &mut order)?;

    /* :837-857: every direct node that cannot be aliased is lowered. A var
     * deref has no path to alias it; only a complex use stops it. */
    let mut progress = false;
    for n in nodes.iter_mut() {
        if n.direct && !n.has_complex_use {
            n.lower_to_ssa = true;
            progress = true;
        }
    }
    if !progress {
        return Ok(sh.progress(false, metadata::NONE));
    }
    /* :859-892: dominance, a phi builder value per lowered node in list
     * order, each with the blocks of its stores */
    sh.calc_dominance();
    let mut pb = PhiBuilder::new(sh)?;
    for k in 1..=order {
        let Some(v) = (0..nodes.len()).find(|&v| nodes[v].order == k) else { continue };
        if !nodes[v].lower_to_ssa {
            continue;
        }
        let blocks = sh.arena.alloc_filled(pb.num_blocks(), false).map_err(|_| MaliError::OutOfScratch)?;
        store_blocks(sh, VarId(v as u32), blocks)?;
        let (comps, bits) = value_shape(sh, VarId(v as u32));
        nodes[v].value = pb.add_value(sh, comps, bits, blocks)?;
    }
    rename_variables(sh, nodes, &mut pb)?;
    pb.finish(sh)?;
    Ok(sh.progress(true, metadata::CONTROL_FLOW))
}

/// The blocks that store variable `v` (`node->stores`).
fn store_blocks(sh: &Shader, v: VarId, blocks: &mut [bool]) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } = sh.instr(i).kind {
                if local_deref(sh, i)? == Some(v) {
                    blocks[sh.block(b).index as usize] = true;
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// The deref a load or store reads (`nir_src_as_deref(src[0])`), when it
/// is a function temporary's: `get_deref_node` (:222-249) returns no node
/// for another mode. A deref other than of the whole variable is refused.
fn local_deref(sh: &Shader, intrin: InstrId) -> R<Option<VarId>> {
    let d = sh.src_def(sh.instr_src(intrin, 0));
    let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind else {
        return Err(PassError::Refused { pass: PASS, shape: "a load or store through a value that is not a deref" });
    };
    if dr.modes != mode::FUNCTION_TEMP {
        return Ok(None);
    }
    if dr.deref_type != DerefType::Var {
        return Err(PassError::Refused {
            pass: PASS,
            shape: "a deref of a function temporary other than of the whole variable",
        });
    }
    let ty = sh.var(dr.var).ty;
    if ty.array != 0 || ty.cols != 1 {
        return Err(PassError::Refused { pass: PASS, shape: "a function temporary that is not a vector or scalar" });
    }
    Ok(Some(dr.var))
}

/// `register_variable_uses` (:470-516): mark each variable read or
/// written, and each with a complex use; every block in order
/// (`nir_foreach_block`).
fn register_variable_uses(sh: &Shader, nodes: &mut [Node], order: &mut u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        register_block(sh, block, nodes, order)?;
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

fn register_block(sh: &Shader, block: BlockId, nodes: &mut [Node], order: &mut u32) -> R<()> {
    for i in sh.block_instrs(block) {
        match sh.instr(i).kind {
            Kind::Deref(dr) => {
                if dr.deref_type == DerefType::Var && deref_instr_has_complex_use(sh, i) {
                    nodes[dr.var.0 as usize].has_complex_use = true;
                }
            }
            Kind::Intrinsic {
                op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), num_components, ..
            } => {
                if let Some(v) = local_deref(sh, i)? {
                    let n = &mut nodes[v.0 as usize];
                    n.direct = true;
                    if n.order == 0 {
                        *order += 1;
                        n.order = *order;
                    }
                    /* What rename_variables builds for a masked store is a
                     * vec2 to vec4; checked here so that a refusal leaves
                     * the shader as it was. */
                    let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
                    if op == NirIntrinsic::StoreDeref
                        && wrmask != (1u32 << num_components) - 1
                        && !(2..=4).contains(&num_components)
                    {
                        return Err(PassError::Refused {
                            pass: PASS,
                            shape: "a masked store of other than 2 to 4 lanes",
                        });
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `nir_deref_instr_has_complex_use` (nir_deref.c) with no options: a use
/// other than as the deref a load reads or a store writes. Child derefs
/// are refused before this matters (`local_deref`), so a use by another
/// deref counts as complex here only when Mesa's does.
fn deref_instr_has_complex_use(sh: &Shader, deref: InstrId) -> bool {
    let d = sh.instr(deref).def;
    for s in sh.foreach_use_including_if(d) {
        let Parent::Instr(user) = sh.src_parent(s) else { return true };
        match sh.instr(user).kind {
            Kind::Deref(child) => {
                if s != sh.instr_src(user, 0)
                    || !matches!(child.deref_type, DerefType::Struct(_) | DerefType::ArrayWildcard | DerefType::Array)
                    || deref_instr_has_complex_use(sh, user)
                {
                    return true;
                }
            }
            Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {}
            Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } => {
                if s != sh.instr_src(user, 0) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

/// `glsl_get_vector_elements` and `glsl_get_bit_size` of a variable.
fn value_shape(sh: &Shader, v: VarId) -> (u8, u8) {
    let ty = sh.var(v).ty;
    (ty.vec, ty_bits(ty))
}

/// `rename_variables` (:614-762), every block in order.
fn rename_variables<'a>(sh: &mut Shader<'_, 'a>, nodes: &mut [Node], pb: &mut PhiBuilder<'a>) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        rename_block(sh, block, nodes, pb)?;
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

fn rename_block<'a>(sh: &mut Shader<'_, 'a>, block: BlockId, nodes: &mut [Node], pb: &mut PhiBuilder<'a>) -> R<()> {
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
        let Kind::Intrinsic { op, num_components, .. } = sh.instr(i).kind else {
            i = next;
            continue;
        };
        if !matches!(op, NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref) {
            i = next;
            continue;
        }
        let Some(v) = local_deref(sh, i)? else {
            i = next;
            continue;
        };
        let node = nodes[v.0 as usize];
        if !node.lower_to_ssa {
            i = next;
            continue;
        }
        if op == NirIntrinsic::LoadDeref {
            let val = pb.get_block_def(sh, node.value, block)?;
            /* A mov, left to copy propagation (:650-668). */
            let val = Builder::at(sh, Cursor::BeforeInstr(i)).alu(NirOp::Mov, &[val.into()])?;
            /* nir_def_replace */
            let old = sh.instr(i).def;
            sh.def_rewrite_uses(old, val);
            sh.instr_remove(i);
        } else {
            let value = sh.src_def(sh.instr_src(i, 1));
            let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
            let n = num_components;
            let full = (1u32 << n) - 1;
            let new_def = if wrmask == full {
                /* nir_swizzle of the identity (:713-724): the value, or a
                 * mov to the store's component count. */
                let identity: [u8; 16] = core::array::from_fn(|k| k as u8);
                swizzle(&mut Builder::at(sh, Cursor::BeforeInstr(i)), value, &identity[..n as usize])?
            } else {
                let old = pb.get_block_def(sh, node.value, block)?;
                /* nir_vec_scalars of the new and old lanes (:725-740). */
                let vec = op_vec(n as u32).ok_or(MaliError::Defect(super::super::Defect::IrIndex))?;
                let mut srcs = [AluSrc::from(value); 4];
                for (k, s) in srcs.iter_mut().enumerate().take(n as usize) {
                    let d = if wrmask & (1 << k) != 0 { value } else { old };
                    *s = AluSrc::swz(d, &[k as u8]);
                }
                Builder::at(sh, Cursor::BeforeInstr(i)).alu_comps(vec, n, &srcs[..n as usize])?
            };
            pb.set(sh, node.value, block, Slot::Def(new_def));
            sh.instr_remove(i);
        }
        i = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::tests::{load, store, two_vec_ctors, var, vec_ctor};
    use super::super::{mode, Builder, PassError, Shader, Stage, VarId};
    use super::lower_vars_to_ssa;
    use crate::shaderc::online::arena::Arena;

    /// [`vec_ctor`] after `nir_lower_vars_to_ssa`, as Mesa 26.2.1 printed
    /// it in the linker's `gl_nir_opts` (`NIR_DEBUG=print_vs`): the undef
    /// for the lanes never written at the start, a `mov` per load, a
    /// `vec4` per masked store, the derefs left.
    #[test]
    fn a_constructor_becomes_vecs_as_mesa_makes_them() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        vec_ctor(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let want = "
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = deref_var &const_temp (function_temp float)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = deref_var &vec_ctor (function_temp highp vec4)
    32     %4 = deref_var &const_temp (function_temp float)
    32     %5 = mov %2 (0x3f800000)
    32x4   %6 = mov %5.xxxx
    32x4   %7 = vec4 %0.x, %0.y, %0.z, %6.w
    32     %8 = deref_var &vec_ctor (function_temp highp vec4)
    32     %9 = deref_var &a_pos (shader_in highp vec3)
    32x3  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.xy
    32x4  %12 = mov %11.xyxx
    32x4  %13 = vec4 %12.x, %12.y, %7.z, %7.w
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &u_w (uniform highp float)
    32    %16 = @load_deref (%15) (access=none)
    32x4  %17 = mov %16.xxxx
    32x4  %18 = vec4 %13.x, %13.y, %17.z, %13.w
    32    %19 = deref_var &gl_Position (shader_out highp vec4)
    32    %20 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %21 = mov %18
                @store_deref (%19, %21) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// Two constructors read before written: each undef is inserted at
    /// the start of the impl when its variable is first read, so the
    /// second one comes first (`nir_before_impl`, nir_phi_builder.c:218).
    /// The middle of Mesa's dump is the same pattern as above.
    #[test]
    fn undefs_go_to_the_start_in_reverse_order() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        two_vec_ctors(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let got = printed(&mut sh);
        let head = "    block b0:   // preds:
    32x4   %0 = undefined
    32x4   %1 = undefined
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &const_temp (function_temp float)
    32     %8 = mov %3 (0x3f800000)
    32x4   %9 = mov %8.xxxx
    32x4  %10 = vec4 %1.x, %1.y, %1.z, %9.w
";
        let tail = "
    32    %25 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %26 = deref_var &const_temp#1 (function_temp float)
    32    %27 = mov %5 (0x40000000)
    32x4  %28 = mov %27.xxxx
    32x4  %29 = vec4 %0.x, %0.y, %0.z, %28.w
    32    %30 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %31 = deref_var &u_w (uniform highp float)
    32    %32 = @load_deref (%31) (access=none)
    32x4  %33 = mov %32.xxxx
    32x4  %34 = vec4 %33.x, %29.y, %29.z, %29.w
    32    %35 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %36 = deref_var &a_pos (shader_in highp vec3)
    32x3  %37 = @load_deref (%36) (access=none)
    32    %38 = mov %37.z
    32x4  %39 = mov %38.xxxx
    32x4  %40 = vec4 %34.x, %39.y, %34.z, %34.w
    32    %41 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %42 = deref_var &a_pos (shader_in highp vec3)
    32x3  %43 = @load_deref (%42) (access=none)
    32    %44 = mov %43.y
    32x4  %45 = mov %44.xxxx
    32x4  %46 = vec4 %40.x, %40.y, %45.z, %40.w
    32    %47 = deref_var &v (shader_out highp vec4)
    32    %48 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %49 = mov %46
                @store_deref (%47, %49) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert!(got.contains(head), "{got}");
        assert!(got.ends_with(tail), "{got}");
    }

    /// No function temporary, or one never read nor written: no progress
    /// and nothing changed, as Mesa (`nir_no_progress`, :811-813 and
    /// :859-861).
    #[test]
    fn no_local_access_is_no_progress() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let c = b.load_const(32, &[0; 4]).unwrap();
        let o = b.deref_var(out).unwrap();
        store(&mut b, o, c, 4, 0xf);
        let before = printed(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(false));
        var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "unused");
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(false));
        sh.var_remove(VarId(1));
        assert_eq!(printed(&mut sh), before);
    }

    /// A deref of a local used other than by a load or a store's deref
    /// (here stored as a value) is a complex use: Mesa leaves the
    /// variable alone (:420-427 with `nir_deref_instr_has_complex_use`).
    #[test]
    fn a_complex_use_leaves_the_variable() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let t = var(&mut sh, mode::FUNCTION_TEMP, 1, 1, "t");
        let p = var(&mut sh, mode::FUNCTION_TEMP, 1, 1, "p");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let pd = b.deref_var(p).unwrap();
        let td = b.deref_var(t).unwrap();
        store(&mut b, pd, td, 1, 0x1);
        let td2 = b.deref_var(t).unwrap();
        load(&mut b, td2, 1);
        let before = printed(&mut sh);
        /* p is lowered (its store goes); t keeps its load. */
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let after = printed(&mut sh);
        assert_ne!(before, after);
        assert!(after.contains("@load_deref"));
        assert!(!after.contains("@store_deref"));
    }

    /// A deref of an element of a local is outside the one-block port: a
    /// refusal by name, nothing changed.
    #[test]
    fn an_element_deref_of_a_local_is_refused() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let t = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "t");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let td = b.deref_var(t).unwrap();
        let k = b.imm(32, 1).unwrap();
        let e = b.sh.deref_array_create(td, k).unwrap();
        b.insert(e).unwrap();
        let ed = b.sh.instr(e).def;
        load(&mut b, ed, 1);
        let before = printed(&mut sh);
        assert_eq!(
            lower_vars_to_ssa(&mut sh),
            Err(PassError::Refused {
                pass: "nir_lower_vars_to_ssa",
                shape: "a deref of a function temporary other than of the whole variable"
            })
        );
        assert_eq!(printed(&mut sh), before);
    }

    /// The IDVS `if`s of pan_nir_lower_vs_outputs: each `vs_out_tmp` is stored
    /// before the `if`s and loaded inside one, so the load takes the stored
    /// value (no phi). algfold_189_half (vertex), the nir_lower_vars_to_ssa after
    /// pan_nir_lower_vs_outputs
    /// (bifrost_nir.c:986).
    #[test]
    fn the_idvs_ifs_read_the_stores_before_them() {
        check(
            Stage::Vertex,
            THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_BEFORE,
            Some(THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_AFTER),
            &mut lower_vars_to_ssa,
        );
    }

    const THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &gl_Position (shader_out highp vec4)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = mov %2.w
    32     %8 = frcp %7
    32     %9 = load_const (0x47000000 = 32768.000000)
    32    %10 = load_const (0xc7000000 = -32768.000000)
    32    %11 = fmax %8, %10 (-32768.000000)
    32    %12 = fmin %11, %9 (32768.000000)
    32x3  %13 = mov %2.xyz
    32x3  %14 = fmul %13, %12.xxx
    32x3  %15 = fmul %14, %5
    32x3  %16 = fadd %15, %6
    32    %17 = mov %16.z
    32    %18 = mov %16.y
    32    %19 = mov %16.x
    32x4  %20 = vec4 %19, %18, %17, %12
    32    %21 = mov %20.w
    32    %22 = frcp %21
    32    %23 = @load_noperspective_varyings_pan
    32    %24 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%24, %20) (wrmask=xyzw, access=none)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32    %30 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %31 = @load_deref (%30) (access=none)
        32    %32 = @load_idvs_output_buf_index_pan
        32    %33 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %34 = @lea_buf_pan (%33 (0x3d000000), %32)
        64    %35 = pack_64_2x32 %34
        64    %36 = load_const (0x0000000000000000)
        64    %37 = iadd %35, %36 (0x0)
                    @store_global (%31, %37) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &gl_Position (shader_out highp vec4)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = mov %2.w
    32     %8 = frcp %7
    32     %9 = load_const (0x47000000 = 32768.000000)
    32    %10 = load_const (0xc7000000 = -32768.000000)
    32    %11 = fmax %8, %10 (-32768.000000)
    32    %12 = fmin %11, %9 (32768.000000)
    32x3  %13 = mov %2.xyz
    32x3  %14 = fmul %13, %12.xxx
    32x3  %15 = fmul %14, %5
    32x3  %16 = fadd %15, %6
    32    %17 = mov %16.z
    32    %18 = mov %16.y
    32    %19 = mov %16.x
    32x4  %20 = vec4 %19, %18, %17, %12
    32    %21 = mov %20.w
    32    %22 = frcp %21
    32    %23 = @load_noperspective_varyings_pan
    32    %24 = deref_var &vs_out_tmp (function_temp vec4)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32    %30 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %31 = mov %20
        32    %32 = @load_idvs_output_buf_index_pan
        32    %33 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %34 = @lea_buf_pan (%33 (0x3d000000), %32)
        64    %35 = pack_64_2x32 %34
        64    %36 = load_const (0x0000000000000000)
        64    %37 = iadd %35, %36 (0x0)
                    @store_global (%31, %37) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
