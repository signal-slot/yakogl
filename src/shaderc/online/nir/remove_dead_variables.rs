// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_remove_dead_variables.c
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_remove_dead_variables`: variables of the given modes that nothing
//! uses are taken out, with the derefs of them and the stores to them.
//!
//! The note (docs/notes/mali-shader-nir.md, sections 5.1 L3 and 5.4) has it
//! right after `nir_lower_vars_to_ssa` in `gl_nir_opts` (modes
//! function_temp, shader_temp and mem_shared, gl_nir_linker.c:60-63) and
//! after `bi_optimize_loop`; no other step of section 8 owns it, so it comes
//! with `lower_vars_to_ssa` (S6b). With it the early checkpoint of section
//! 7.2 (the `ssa` point) is reached.
//!
//! A function or shader temporary is live only when a deref of it is used
//! other than as the deref a store or copy writes (`deref_used_for_not_store`,
//! :31-61); a variable of another mode is live when any deref of it exists.
//! The walks are Mesa's: every block in order (the core's
//! `nir_foreach_block`, `if`s included), the instructions with the `_safe`
//! walk (`nir_shader_instructions_pass`). `opts` (`can_remove_var`) and
//! pointer initializers do not exist here.

use super::super::MaliError;
use super::{lower_samplers, metadata, mode, DerefType, InstrId, Kind, NirIntrinsic, Parent, PassError, Shader, VarId};

/// `deref_used_for_not_store` (:31-61).
fn deref_used_for_not_store(sh: &Shader, deref: InstrId) -> bool {
    for s in sh.foreach_use(sh.instr(deref).def) {
        let Parent::Instr(user) = sh.src_parent(s) else { continue };
        match sh.instr(user).kind {
            Kind::Deref(_) => {
                if deref_used_for_not_store(sh, user) {
                    return true;
                }
            }
            /* The first source of a store or copy is the deref it writes. */
            Kind::Intrinsic { op, .. } => {
                if (op != NirIntrinsic::StoreDeref && op != NirIntrinsic::CopyDeref) || s != sh.instr_src(user, 0) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

/// `nir_remove_dead_variables` (:166-206) with `opts` NULL: true when a
/// variable was removed. `modes` are [`mode`] bits.
pub fn remove_dead_variables(sh: &mut Shader, modes: u32) -> Result<bool, PassError> {
    let n = sh.num_vars() as usize;
    let live = sh.arena.alloc_filled(n, false).map_err(|_| MaliError::OutOfScratch)?;

    /* add_var_use_shader (:95-106): every deref instruction. */
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let Kind::Deref(dr) = sh.instr(i).kind else { continue };
            /* add_var_use_deref (:63-93) */
            if dr.deref_type != DerefType::Var {
                continue;
            }
            let var_mode = sh.var(dr.var).mode;
            if var_mode & (mode::FUNCTION_TEMP | mode::SHADER_TEMP) != 0 && !deref_used_for_not_store(sh, i) {
                continue;
            }
            live[dr.var.0 as usize] = true;
        }
        b = sh.block_cf_tree_next(b);
    }

    /* a read sampler of an array of structures: Mesa's deref starts at the
     * structure array, which stays (the translation splits the sampler out
     * at once, from_ir/tex.rs `struct_samplers`; its size and its
     * samplers' indices are the array's, link_uniforms.rs and
     * lower_samplers.rs) */
    for v in 0..n {
        let var = sh.var(VarId(v as u32));
        if !live[v] || var.mode != mode::UNIFORM {
            continue;
        }
        if let Some(h) = lower_samplers::split_root(var.name).and_then(|root| lower_samplers::holder_of(sh, root)) {
            live[h.0 as usize] |= sh.var(h).ty.array != 0;
        }
    }

    /* remove_dead_vars (:146-164), on the shader's list and then on the
     * locals: one list here, the same variables. */
    let mut progress = false;
    for v in 0..n {
        let m = sh.var(VarId(v as u32)).mode;
        if m & modes == 0 {
            continue;
        }
        if !live[v] {
            sh.var_remove(VarId(v as u32));
            progress = true;
        }
    }

    if progress {
        /* nir_shader_instructions_pass(remove_dead_var_writes) */
        let mut changed = false;
        let mut b = sh.start_block();
        while !b.is_none() {
            let next_block = sh.block_cf_tree_next(b);
            let mut i = sh.block_first_instr(b);
            while !i.is_none() {
                let next = sh.instr_next(i);
                if remove_dead_var_writes(sh, i) {
                    changed = true;
                }
                i = next;
            }
            b = next_block;
        }
        sh.progress(changed, metadata::CONTROL_FLOW);
    } else {
        sh.progress(false, metadata::NONE);
    }
    Ok(progress)
}

/// `remove_dead_var_writes` (:108-144): a deref of a dead variable (mode
/// 0), and a store or copy whose deref is one, are removed.
fn remove_dead_var_writes(sh: &mut Shader, i: InstrId) -> bool {
    match sh.instr(i).kind {
        Kind::Deref(dr) => {
            let parent_modes = match dr.deref_type {
                DerefType::Var => sh.var(dr.var).mode,
                DerefType::Cast => return false,
                _ => {
                    let p = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                    match sh.instr(p).kind {
                        Kind::Deref(pd) => pd.modes,
                        _ => return false,
                    }
                }
            };
            if parent_modes != 0 {
                return false;
            }
            if let Kind::Deref(ref mut d) = sh.instr_mut(i).kind {
                d.modes = 0;
            }
        }
        Kind::Intrinsic { op: NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref, .. } => {
            let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            match sh.instr(d).kind {
                Kind::Deref(dr) if dr.modes == 0 => {}
                _ => return false,
            }
        }
        _ => return false,
    }
    sh.instr_remove(i);
    true
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::super::lower_vars_to_ssa::lower_vars_to_ssa;
    use super::super::parse::printed;
    use super::super::tests::{store, two_vec_ctors, var, vec_ctor};
    use super::super::{mode, Builder, Shader, Stage};
    use super::remove_dead_variables;
    use crate::shaderc::online::arena::Arena;

    /// The function temporaries of a function_temp, shader_temp and
    /// mem_shared call in `gl_nir_opts` (gl_nir_linker.c:60-63).
    const GL_NIR_OPTS: u32 = mode::FUNCTION_TEMP | mode::SHADER_TEMP;

    /// [`vec_ctor`] after `nir_lower_vars_to_ssa` and
    /// `nir_remove_dead_variables`, as Mesa 26.2.1 printed it in the
    /// linker's `gl_nir_opts`: the locals, their derefs and nothing else
    /// go. This is the early checkpoint of the note's section 7.2 for
    /// this shader.
    #[test]
    fn the_locals_and_their_derefs_go() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        vec_ctor(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        assert_eq!(remove_dead_variables(&mut sh, GL_NIR_OPTS), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = mov %1 (0x3f800000)
    32x4   %3 = mov %2.xxxx
    32x4   %4 = vec4 %0.x, %0.y, %0.z, %3.w
    32     %5 = deref_var &a_pos (shader_in highp vec3)
    32x3   %6 = @load_deref (%5) (access=none)
    32x2   %7 = mov %6.xy
    32x4   %8 = mov %7.xyxx
    32x4   %9 = vec4 %8.x, %8.y, %4.z, %4.w
    32    %10 = deref_var &u_w (uniform highp float)
    32    %11 = @load_deref (%10) (access=none)
    32x4  %12 = mov %11.xxxx
    32x4  %13 = vec4 %9.x, %9.y, %12.z, %9.w
    32    %14 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %15 = mov %13
                @store_deref (%14, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
        /* Nothing left to remove; and vars_to_ssa has no locals. */
        assert_eq!(remove_dead_variables(&mut sh, GL_NIR_OPTS), Ok(false));
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(false));
        assert_eq!(printed(&mut sh), want);
    }

    /// [`two_vec_ctors`] after both passes: Mesa's whole dump.
    #[test]
    fn two_constructors_as_mesa_printed_them() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        two_vec_ctors(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        assert_eq!(remove_dead_variables(&mut sh, GL_NIR_OPTS), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x4   %1 = undefined
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = mov %2 (0x3f800000)
    32x4   %5 = mov %4.xxxx
    32x4   %6 = vec4 %1.x, %1.y, %1.z, %5.w
    32     %7 = deref_var &a_pos (shader_in highp vec3)
    32x3   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.xy
    32x4  %10 = mov %9.xyxx
    32x4  %11 = vec4 %10.x, %10.y, %6.z, %6.w
    32    %12 = deref_var &u_w (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32x4  %14 = mov %13.xxxx
    32x4  %15 = vec4 %11.x, %11.y, %14.z, %11.w
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %17 = mov %15
                @store_deref (%16, %17) (wrmask=xyzw, access=none)
    32    %18 = mov %3 (0x40000000)
    32x4  %19 = mov %18.xxxx
    32x4  %20 = vec4 %0.x, %0.y, %0.z, %19.w
    32    %21 = deref_var &u_w (uniform highp float)
    32    %22 = @load_deref (%21) (access=none)
    32x4  %23 = mov %22.xxxx
    32x4  %24 = vec4 %23.x, %20.y, %20.z, %20.w
    32    %25 = deref_var &a_pos (shader_in highp vec3)
    32x3  %26 = @load_deref (%25) (access=none)
    32    %27 = mov %26.z
    32x4  %28 = mov %27.xxxx
    32x4  %29 = vec4 %24.x, %28.y, %24.z, %24.w
    32    %30 = deref_var &a_pos (shader_in highp vec3)
    32x3  %31 = @load_deref (%30) (access=none)
    32    %32 = mov %31.y
    32x4  %33 = mov %32.xxxx
    32x4  %34 = vec4 %29.x, %29.y, %33.z, %29.w
    32    %35 = deref_var &v (shader_out highp vec4)
    32x4  %36 = mov %34
                @store_deref (%35, %36) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// A local only written is dead: its stores go too (Mesa's comment at
    /// gl_nir_linker.c:57-59). A shader output written is not of the
    /// modes asked and stays.
    #[test]
    fn a_local_only_written_goes_with_its_stores() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let t = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "t");
        let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let c = b.load_const(32, &[0; 4]).unwrap();
        let td = b.deref_var(t).unwrap();
        store(&mut b, td, c, 4, 0xf);
        let o = b.deref_var(out).unwrap();
        store(&mut b, o, c, 4, 0xf);
        assert_eq!(remove_dead_variables(&mut sh, GL_NIR_OPTS), Ok(true));
        assert_eq!(sh.var(t).mode, 0);
        let got = printed(&mut sh);
        assert!(!got.contains("&t "), "{got}");
        assert_eq!(got.matches("@store_deref").count(), 1, "{got}");
        assert!(got.contains("deref_var &gl_Position"), "{got}");
    }

    /// The walk covers every block: a local only written inside an `if`
    /// goes with its store, as in the start block.
    #[test]
    fn a_store_inside_an_if_goes_too() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let t = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "t");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let c = b.load_const(32, &[0; 4]).unwrap();
        let cond = b.load_const(1, &[1]).unwrap();
        let nif = b.push_if(cond).unwrap();
        let td = b.deref_var(t).unwrap();
        store(&mut b, td, c, 4, 0xf);
        b.pop_if(nif);
        assert_eq!(remove_dead_variables(&mut sh, GL_NIR_OPTS), Ok(true));
        let got = printed(&mut sh);
        assert!(!got.contains("@store_deref") && !got.contains("deref_var"), "{got}");
    }
}
