// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the Vivante arms of the GL core's CPU texel hooks.
//!
//! [`gc_storage_current`] is `storage_current`, asked before the GL core
//! reads or writes a texture's texels on the CPU: no texture is written back
//! through it.
//!
//! [`gc_read_texels`] is the `read_texels` hook
//! (issue #24, docs/notes/gc-tiled-storage.md): a texture the back end owns
//! (`owned.rs`) has no linear copy to make current, so a CPU read untiles
//! the requested rectangle from its TILED resource, after the kicks that
//! write it. A 4x colour image that holds its samples is averaged by the
//! resolve engine into a temporary first ([`read_averaged`]).

use super::backend::{self, RsBlit, GC_HEAP_DATA};
use super::ms_colour;
use crate::backend::{GlesTextureBind, TexelRect, GLES_TEXBIND_OWNED_MS};
use crate::msaa_hw::gc as hw;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};

/// The GL core is about to touch the texels of a texture on the CPU: nothing
/// is written back here, nothing recorded, no wait.
pub fn gc_storage_current(_: &GlesTextureBind) {}

/// Has a kick that writes owned texture `b` not completed yet: the render
/// that last drew into it (`b.target_kick`, the GL core's stamp) or a GPU
/// mip chain drawn into its storage (`mipmap.rs`, which no stamp names)?
/// The question [`gc_read_texels`] asks before its CPU pass.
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
/// `dst`. False, said once, when nothing was read, and `dst` is as it was:
/// a wait that failed (the GPU's texels never reached memory), a rectangle
/// outside the layout, or no memory to average a 4x image in
/// ([`read_averaged`]).
///
/// # Safety
/// The entry's: `dst` holds `r.h` rows of `r.w` texels of `b.format`,
/// `dst_pitch` bytes apart, and `b.cpu` is the storage's CPU view for
/// `b.bytes` bytes.
pub unsafe fn gc_read_texels(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) -> bool {
    if r.w == 0 || r.h == 0 {
        return true; /* nothing asked for */
    }
    if dst.is_null() {
        return false;
    }
    if b.owned == GLES_TEXBIND_OWNED_MS {
        // SAFETY: the caller's contract.
        return unsafe { read_averaged(b, r, dst, dst_pitch) };
    }
    let Some(l) = crate::backend::owned_rect(b, r) else { return false };
    if owned_write_pending(b, backend::kick_pending_retired) {
        let rc = backend::finish();
        if rc != 0 {
            crate::glog_once!("yakogl/vivante: the kicks writing an owned texture did not complete: not read back");
            crate::backend::note_work_lost("finish before an owned texture's read", rc);
            return false;
        }
    }
    for (at, n) in crate::backend::touched_ranges(b, &l, r).into_iter().flatten() {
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
    true
}

/// [`gc_read_texels`] of a 4x colour image that holds its samples
/// (`GLES_TEXBIND_OWNED_MS`, ms_colour.rs): pixels `r`, each the average of
/// its four samples, in the storage's byte order.
///
/// The CPU cannot read the samples (their order in memory is not measured),
/// so the resolve engine averages them. It writes a whole window of 32x32
/// pixel origins and 16x4 extents ([`ms_colour::window`]), larger than `r`
/// in general, so it writes a temporary of the window's size and only `r` is
/// copied out of that. The kick comes after every kick that draws into the
/// image, and is waited for. False, with `dst` as it was, when there is no
/// memory for the temporary or the kick is refused or lost.
///
/// # Safety
/// `dst` holds `r.h` rows of `r.w` 4-byte pixels, `dst_pitch` bytes apart.
unsafe fn read_averaged(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) -> bool {
    let Some(l) = crate::backend::ms_rect(b, r) else { return false };
    let Some(win) = ms_colour::window(&l, ms_colour::Rect { x: r.x, y: r.y, w: r.w, h: r.h }) else { return false };
    let pitch = (win.w * ms_colour::BPP) as usize;
    let bytes = pitch * win.h as usize;
    let mut tmp = OsalGpuMem::ZERO;
    if osal::gpu_alloc_aligned(GC_HEAP_DATA, bytes, ms_colour::DEST_ALIGN, OSAL_MEM_DATA, &mut tmp) != 0 {
        crate::glog_once!("yakogl/vivante: no memory to average a 4x image in ({} bytes): not read back", bytes);
        return false;
    }
    let averaged = !tmp.cpu.is_null() && average(b, &l, win, &tmp, bytes);
    if averaged {
        // SAFETY: the temporary's `bytes` bytes, which the GPU is done with,
        // and the caller's contract for the rows of `r` at `dst`.
        let (from, to) = unsafe {
            (
                core::slice::from_raw_parts(tmp.cpu as *const u8, bytes),
                core::slice::from_raw_parts_mut(dst, crate::backend::rows_bytes(r, ms_colour::BPP, dst_pitch)),
            )
        };
        let first = (r.y - win.y) as usize * pitch + ((r.x - win.x) * ms_colour::BPP) as usize;
        let row = (r.w * ms_colour::BPP) as usize;
        for y in 0..r.h as usize {
            let (s, d) = (first + y * pitch, y * dst_pitch as usize);
            to[d..d + row].copy_from_slice(&from[s..s + row]);
        }
    } else {
        crate::glog_once!("yakogl/vivante: the resolve of a 4x image did not complete: not read back");
    }
    /* after a failed wait the GPU may still write it: the OSAL holds a freed
     * block until the kicks that may use it have completed */
    osal::gpu_free(&mut tmp);
    averaged
}

/// Average window `win` of 4x image `b` into the `bytes` bytes of `tmp`, its
/// rows `win.w` pixels long, and make them the CPU's to read.
fn average(b: &GlesTextureBind, l: &ms_colour::Layout, win: ms_colour::Rect, tmp: &OsalGpuMem, bytes: usize) -> bool {
    let (Ok(src), Ok(dst)) = (u32::try_from(b.base_gpu), u32::try_from(tmp.gpu)) else { return false };
    let Some(words) = ms_colour::window_words(l, src, win, dst) else { return false };
    /* lines the block's last owner left dirty must not be written back over
     * the resolve, and lines fetched meanwhile must not be read after it */
    // SAFETY: the temporary's live mapping.
    let drop_lines = || unsafe { osal::cache_invd(tmp.cpu, bytes) };
    drop_lines();
    let done = backend::rs_copy_now(&RsBlit {
        config: words.config,
        src: words.src,
        src_stride: words.src_stride,
        dst: words.dst,
        dst_stride: words.dst_stride,
        /* in samples */
        w: win.w * hw::MS_SCALE,
        h: win.h * hw::MS_SCALE,
    }) == 0;
    drop_lines();
    done
}
