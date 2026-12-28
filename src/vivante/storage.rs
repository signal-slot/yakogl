// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the Vivante arms of the GL core's CPU texel hooks.
//!
//! [`gc_storage_current`] is `storage_current`: before the GL core reads or
//! writes a texture's texels on the CPU, a mip chain the GPU generated and
//! holds tiled (`mipmap.rs`, W11, `gc_tiled_chain`) is untiled into the
//! linear storage.
//!
//! [`gc_read_texels`] is the `read_texels` hook
//! (issue #24, docs/notes/gc-tiled-storage.md): a texture the back end owns
//! (`owned.rs`) has no linear copy to make current, so a CPU read untiles
//! the requested rectangle from its TILED resource, after the kicks that
//! write it.

use super::backend;
use crate::backend::{GlesTextureBind, TexelRect};

/// The GL core is about to touch the texels of `b` on the CPU: a mip chain
/// held tiled (W11, `gc_tiled_chain`) is untiled into the linear storage.
/// Any other texture is current already: nothing recorded, no wait.
pub fn gc_storage_current(b: &GlesTextureBind) {
    super::mipmap::tiled_to_linear_of(b.base_gpu);
}

/// Has a kick that writes owned texture `b` not completed yet: the render
/// that last drew into it (`b.target_kick`, the GL core's stamp) or a GPU
/// mip chain drawn into its storage (`mipmap.rs`, which no stamp names)?
/// The question tiled_copy's `refresh` asks before its CPU pass.
pub fn owned_write_pending(b: &GlesTextureBind, kick_pending: impl Fn(u32) -> bool) -> bool {
    (b.target_kick != 0 && kick_pending(b.target_kick)) || super::mipmap::chain_kick_pending(b.base_gpu, &kick_pending)
}

/// `read_texels` (docs/notes/gc-tiled-storage.md section 2, the readback
/// rows): rectangle `r` of owned texture `b` read on the CPU from the one
/// TILED resource. The kicks that write the texture are waited for first
/// ([`owned_write_pending`], then the back end's finish: the GL core's own
/// wait, `gpu_idle_for_cpu`, normally leaves none), then the tiles the
/// rectangle touches are invalidated in the CPU's cache and untiled
/// ([`super::owned::read_rect`], both planes of a 128-bit level) into
/// `dst`. A wait that fails leaves `dst` as it was, said once: the GPU's
/// texels never reached memory.
///
/// # Safety
/// The entry's: `dst` holds `r.h` rows of `r.w` texels of `b.format`,
/// `dst_pitch` bytes apart, and `b.cpu` is the storage's CPU view for
/// `b.bytes` bytes.
pub unsafe fn gc_read_texels(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) {
    let Some(l) = crate::backend::owned_rect(b, r) else { return };
    if dst.is_null() {
        return;
    }
    if owned_write_pending(b, backend::kick_pending_retired) && backend::finish() != 0 {
        crate::glog_once!("yakogl/vivante: the kicks writing an owned texture did not complete: not read back");
        return;
    }
    for (at, n) in crate::backend::touched_ranges(&l, r).into_iter().flatten() {
        // SAFETY: a range of the storage (`owned::touched` stays in the layer).
        unsafe { crate::osal::cache_invd((b.cpu as *mut u8).add(at) as *mut core::ffi::c_void, n) };
    }
    // SAFETY: the caller's contract: room for the rows of `r` at `dst`, and
    // the storage of the layout's bytes at `b.cpu` (`owned_rect` checked
    // `b.bytes`).
    let (to, storage) = unsafe {
        (
            core::slice::from_raw_parts_mut(
                dst,
                crate::backend::rows_bytes(r, crate::backend::hook_texel_bytes(b, &l, r), dst_pitch),
            ),
            core::slice::from_raw_parts(b.cpu as *const u8, l.bytes as usize),
        )
    };
    crate::backend::read_owned(b, &l, r, storage, to, dst_pitch);
}
