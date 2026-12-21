// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_var_copies.c
// Upstream-Copyright: Copyright (C) 2009, 2014, 2016, 2018 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_var_copies` and `nir_lower_deref_copy_instr`: a `copy_deref`
//! becomes a load and a store per vector it copies, a wildcard step
//! walked element by element.

use super::super::MaliError;
use super::deref::{self, Path};
use super::{metadata, Builder, Cursor, InstrId, Kind, NirIntrinsic, PassError, Shader};

const PASS: &str = "nir_lower_var_copies";

type R<T> = Result<T, PassError>;

/// `build_deref_to_next_wildcard` (:33-47): `parent` followed along
/// `path` from step `k` up to the next wildcard; the step of that
/// wildcard, or `None` at the end.
fn build_deref_to_next_wildcard(
    b: &mut Builder,
    mut parent: InstrId,
    path: &Path,
    k: &mut Option<usize>,
) -> Result<InstrId, MaliError> {
    let Some(mut j) = *k else { return Ok(parent) };
    while j < path.n {
        if deref::deref(b.sh, path.p[j]).deref_type == super::DerefType::ArrayWildcard {
            *k = Some(j);
            return Ok(parent);
        }
        parent = deref::build_follower(b, parent, path.p[j])?;
        j += 1;
    }
    *k = None;
    Ok(parent)
}

/// `emit_deref_copy_load_store` (:49-91); `dst_k` and `src_k` are the
/// next steps of the paths (`*_deref_arr`), `None` past their end.
fn emit_deref_copy_load_store(
    b: &mut Builder,
    mut dst: InstrId,
    dst_path: &Path,
    mut dst_k: Option<usize>,
    mut src: InstrId,
    src_path: &Path,
    mut src_k: Option<usize>,
) -> Result<(), MaliError> {
    if dst_k.is_some() || src_k.is_some() {
        dst = build_deref_to_next_wildcard(b, dst, dst_path, &mut dst_k)?;
        src = build_deref_to_next_wildcard(b, src, src_path, &mut src_k)?;
    }
    if let (Some(dk), Some(sk)) = (dst_k, src_k) {
        let length = deref::length(deref::deref(b.sh, src).ty);
        for i in 0..length as u64 {
            /* the arguments are evaluated right to left in the reference
             * build: the source element first */
            let s = deref::build_array_imm(b, src, i)?;
            let d = deref::build_array_imm(b, dst, i)?;
            emit_deref_copy_load_store(b, d, dst_path, Some(dk + 1), s, src_path, Some(sk + 1))?;
        }
    } else {
        let value = deref::build_load(b, src)?;
        deref::build_store(b, dst, value, !0)?;
    }
    Ok(())
}

/// `nir_lower_deref_copy_instr` (:93-114): the loads and stores before
/// `copy`, which stays.
pub fn lower_deref_copy_instr(sh: &mut Shader, copy: InstrId) -> R<()> {
    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(copy, 0)))?;
    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(copy, 1)))?;
    let dst_path = deref::path(sh, PASS, dst)?;
    let src_path = deref::path(sh, PASS, src)?;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(copy));
    emit_deref_copy_load_store(&mut b, dst_path.p[0], &dst_path, Some(1), src_path.p[0], &src_path, Some(1))?;
    Ok(())
}

/// `nir_lower_var_copies` (:116-145) on `main`.
pub fn lower_var_copies(sh: &mut Shader) -> R<bool> {
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } = sh.instr(i).kind {
                lower_deref_copy_instr(sh, i)?;
                let dst = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                let src = sh.def_instr(sh.src_def(sh.instr_src(i, 1)));
                sh.instr_remove(i);
                deref::remove_if_unused(sh, dst);
                deref::remove_if_unused(sh, src);
                progress = true;
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}
