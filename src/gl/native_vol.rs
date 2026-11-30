// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR's native 3D texture: a twiddled copy of a 3D texture that the
//! TPU samples as its own TEXTYPE_3D, behind `pvr_native_3d` (default ON;
//! `pvr_set_native_3d(0)` keeps the grid of slices).
//! The design and the reason for it are docs/notes/pvr-3d-native.md.
//!
//! YakoGL stores a 3D texture as a grid of slices, `cols` across, and the
//! PowerVR's shader picks the two slices around the depth coordinate and
//! mixes them (`Sel::vol_uv`): level 0 only, and the wrap mode lost on every
//! axis because the coordinate is clamped into the slice before the TPU
//! sees it. The TPU has a 3D texture type of its own. Mesa's pvr describes
//! a `VK_IMAGE_TYPE_3D` image as `PVR_MEMLAYOUT_3DTWIDDLED`
//! (`pvr_image.c:58-59`) and the TPU then walks its mip chain, filters
//! between slices and wraps all three axes by the sampler's modes. So the
//! storage stays as it is, and the PowerVR samples a DERIVED copy made here
//! and made again when the texels change, the way `gl::native_array` does
//! for a 2D array.
//!
//! The copy's layout is Mesa's: each axis of level 0 rounded up to a power
//! of two (`pvr_image_plane_init_physical_extent`, `pvr_image.c:83-92`),
//! level l the previous level's extent halved on each axis (at least 1),
//! stored in `align(extent, 4)` per axis (`pvr_image_plane_setup_mip_levels`,
//! `pvr_image.c:146-171`: `extent_alignment` 4 for a 3D image), the levels
//! back to back, and a texel at `usclib_twiddle3d`'s index inside its level
//! (`pco/usclib/tex.cl`) over that level's API extent ([`twiddle_extent`]).
//!
//! When is it stale: the texels were written on the CPU (`GlTexture::
//! content_gen`) or a kick rendered into the texture (`framebuffer::
//! texture_target_use`). Both are compared where the draw builds its sampler
//! state (`gl::draw`), not only at bind.
//!
//! The copy starts at GL_TEXTURE_BASE_LEVEL ([`View`]); MAX_LEVEL, MIN_LOD
//! and MAX_LOD reach the descriptor through the view the copy records
//! ([`bound_view`]). docs/notes/pvr-3d-native.md, "Base level, MAX_LEVEL,
//! MIN_LOD and MAX_LOD".

use super::context::{heap_data, GlTexture};
use super::texture::{chain_levels_3d, depth_at, level_held, level_size, texel_offset_3d};
use crate::backend::{self, gles_texfmt_bytes};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// How many volume copies are kept. A draw binds at most a few, but one
/// frame may bind one volume from several base levels (dEQP's
/// texture.mipmap.3d base_level cases draw a cell per level), each its own
/// copy, and a copy a kick may still read is not written again ([`copy`]).
const ENTRIES: usize = 16;

/// The physical extent of a volume of `w x h x d`: each axis rounded up to
/// a power of two on its own (`pvr_image.c:83-92`).
pub fn physical_extent(w: u32, h: u32, d: u32) -> (u32, u32, u32) {
    (w.max(1).next_power_of_two(), h.max(1).next_power_of_two(), d.max(1).next_power_of_two())
}

/// Level `l`'s physical extent: level 0's halved `l` times, at least 1
/// (`u_minify`).
pub fn level_extent(phys: (u32, u32, u32), l: u32) -> (u32, u32, u32) {
    ((phys.0 >> l).max(1), (phys.1 >> l).max(1), (phys.2 >> l).max(1))
}

/// The levels of the TPU's chain over a physical extent: down to 1x1x1, the
/// largest axis deciding.
pub fn chain_levels(phys: (u32, u32, u32)) -> u32 {
    32 - phys.0.max(phys.1).max(phys.2).max(1).leading_zeros()
}

/// Texels a level of physical extent `e` takes: each axis padded to a
/// multiple of 4 (`pvr_image.c:159-163`).
pub fn level_texels(e: (u32, u32, u32)) -> u32 {
    e.0.next_multiple_of(4) * e.1.next_multiple_of(4) * e.2.next_multiple_of(4)
}

/// Texel offset of level `l` in the copy: the levels before it, back to back.
pub fn level_texel_off(phys: (u32, u32, u32), l: u32) -> u32 {
    (0..l).map(|k| level_texels(level_extent(phys, k))).sum()
}

/// The extent level `l`'s texels are twiddled over: the API extent of a
/// `w x h x d` volume halved `l` times, at least 1 (`u_minify`), which
/// [`twiddle3d`] rounds up to a power of two per axis -- not the physical
/// extent halved, which is where the level starts and how much it takes.
/// The two differ for a NPOT side whose half is a power of two: a 65-wide
/// volume's level 1 is 32 wide, twiddled over 32 (8 cubes), in a level that
/// takes 64 (16). Mesa writes a 3D twiddled level so in both of its paths
/// that address one, and the TPU must read what they wrote: the PBE, sized
/// by the image view's extent, which Vulkan minifies to the view's level
/// (`pvr_arch_cmd_buffer.c:1167-1168` -> `PBESTATE_REG_WORD1.size_x =
/// util_logbase2_ceil(width)`, `pvr_arch_job_common.c:279-289`), and the
/// image atomics, twiddled by `usclib_twiddle3d` over
/// `usclib_tex_state_size(.., lod)`, the descriptor's API size shifted by
/// the level (`pco_nir_tex.c:1164-1177`, `usclib/tex.cl:64-94`).
pub fn twiddle_extent(w: u32, h: u32, d: u32, l: u32) -> (u32, u32, u32) {
    ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1))
}

/// The texel index the TPU reads texel (x, y, z) of level `l` of a `w x h x
/// d` volume at: the level's offset in the physical chain plus the twiddle
/// over the level's API extent.
pub fn texel_index(api: (u32, u32, u32), l: u32, x: u32, y: u32, z: u32) -> u32 {
    let phys = physical_extent(api.0, api.1, api.2);
    level_texel_off(phys, l) + twiddle3d(x, y, z, twiddle_extent(api.0, api.1, api.2, l))
}

/// Texel (x, y, z)'s index inside a level of extent `size`, in the order
/// the TPU stores a 3D image: Mesa's `usclib_twiddle3d`
/// (`pco/usclib/tex.cl:152-212`). The level is cut into 4x4x4 cubes; the
/// cubes follow each other in an interleave of their coordinates' bits, one
/// bit of y, then x, then z a round, an axis dropping out when its cubes are
/// used up; inside a cube the slices (z % 4) are 16 texels apart, and a
/// slice is twiddled in 2x2 quads.
pub fn twiddle3d(x: u32, y: u32, z: u32, size: (u32, u32, u32)) -> u32 {
    let cubes = |s: u32| s.max(4).next_power_of_two() / 4;
    let (mut width, mut height, mut depth) = (cubes(size.0), cubes(size.1), cubes(size.2));
    let (cx, cy, cz) = (x / 4, y / 4, z / 4);
    let (mut shift, mut cube, mut i) = (0u32, 0u32, 0u32);
    while width > 1 || height > 1 || depth > 1 {
        if height > 1 {
            cube |= ((cy >> i) & 1) << shift;
            shift += 1;
            height >>= 1;
        }
        if width > 1 {
            cube |= ((cx >> i) & 1) << shift;
            shift += 1;
            width >>= 1;
        }
        if depth > 1 {
            cube |= ((cz >> i) & 1) << shift;
            shift += 1;
            depth >>= 1;
        }
        i += 1;
    }
    let slice = (y & 1) | ((x & 1) << 1) | (((y >> 1) & 1) << 2) | (((x >> 1) & 1) << 3);
    cube * 64 + 16 * (z % 4) + slice
}

/// The levels of `t` a draw with its current filters may sample: 1 without a
/// mipmap filter, else the contiguous run of defined levels from level 0
/// that GL_TEXTURE_MAX_LEVEL allows. (The GL core keeps `levels` at 1 for a
/// 3D grid, so this reads the per-level record.)
pub fn sampled_levels(t: &GlTexture) -> u32 {
    use crate::gl::consts::*;
    let mips = matches!(
        t.min_filter,
        GL_NEAREST_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_NEAREST | GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR
    );
    if !mips {
        return 1;
    }
    let cap = chain_levels_3d(t.width, t.height, u32::from(t.layers)).min(t.max_level as u32 + 1);
    let mut n = 0;
    while n < cap && t.level_defined & (1u16 << n) != 0 && t.level_bad & (1u16 << n) == 0 && level_held(t, n) {
        n += 1;
    }
    n.max(1)
}

/// What the TPU is told of a copy of 3D texture `t` for a draw: the copy is
/// the volume as from GL_TEXTURE_BASE_LEVEL, the way a Vulkan image whose
/// level 0 is that level would be, so the descriptor's size, the levels
/// and the LOD clamps are counted from the base level (ES 3.0 3.8.10: the
/// LOD is computed over level_base's size, clamped to [MIN_LOD, MAX_LOD],
/// and the level is level_base plus it, at most q = min(p, MAX_LEVEL);
/// 3.8.9: without a mipmap filter level_base is sampled).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// GL_TEXTURE_BASE_LEVEL inside the chain: the copy's level 0.
    pub base: u32,
    /// The base level's API extent: the descriptor's width, height, depth.
    pub extent: (u32, u32, u32),
    /// The levels the copy holds from the base level: the defined run up to
    /// the end of the chain with a mipmap filter, 1 without one. Not capped
    /// by GL_TEXTURE_MAX_LEVEL, so draws that only change it share a copy.
    pub held: u32,
    /// The levels the sampler may walk: `held` capped by
    /// GL_TEXTURE_MAX_LEVEL (`max_level - base + 1`), at least 1.
    pub levels: u32,
    /// `GlesTextureBind::mip_filter` over those levels: 0 none (or one
    /// level), 1 nearest, 2 linear.
    pub mip_filter: u8,
    /// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD, as the texture has them.
    pub min_lod: f32,
    pub max_lod: f32,
}

/// The [`View`] a draw of `t` with its current filters gets.
pub fn view(t: &GlTexture) -> View {
    use crate::gl::consts::*;
    let mip = match t.min_filter {
        GL_NEAREST_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_NEAREST => 1,
        GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR => 2,
        _ => 0,
    };
    let chain = chain_levels_3d(t.width, t.height, u32::from(t.layers)).clamp(1, 16);
    /* ES 3.0 3.8.10: an immutable texture's level_base is clamped to its
     * levels; a mutable one past its levels is incomplete, which the draw
     * says on its own (`incomplete_reason`), so clamping costs nothing */
    let base = t.base_level.clamp(0, chain as i32 - 1) as u32;
    let usable = |l: u32| t.level_defined & (1u16 << l) != 0 && t.level_bad & (1u16 << l) == 0 && level_held(t, l);
    let held = if mip == 0 { 1 } else { (base..chain).take_while(|&l| usable(l)).count() as u32 }.max(1);
    let levels = (u32::from(t.max_level) + 1).saturating_sub(base).clamp(1, held);
    let (w, h) = level_size(t, base);
    View {
        base,
        extent: (w, h, depth_at(t, base)),
        held,
        levels,
        mip_filter: if levels > 1 { mip } else { 0 },
        min_lod: t.min_lod,
        max_lod: t.max_lod,
    }
}

/// One kept copy: whose texels (the storage's address and size, the base
/// level and the levels held), how fresh (the texels' stamp and the last
/// kick that rendered into them), where, the [`View`] of the draw that last
/// asked for it, and the kick that draw was recorded in (`handed`).
#[derive(Clone, Copy)]
struct Entry {
    src_gpu: u64,
    src_size: usize,
    stamp: u32,
    target_kick: u32,
    mem: OsalGpuMem,
    bytes: u32,
    view: View,
    used: u32,
    handed: u32,
    /// Replaced while a kick may still read it: out of the lookup, its
    /// memory kept for a later copy (and freed with its source's storage).
    stale: bool,
}

const NO_VIEW: View =
    View { base: 0, extent: (0, 0, 0), held: 0, levels: 0, mip_filter: 0, min_lod: 0.0, max_lod: 0.0 };

const EMPTY: Entry = Entry {
    src_gpu: 0,
    src_size: 0,
    stamp: 0,
    target_kick: 0,
    mem: OsalGpuMem::ZERO,
    bytes: 0,
    view: NO_VIEW,
    used: 0,
    handed: 0,
    stale: false,
};

static CACHE: Global<[Entry; ENTRIES]> = Global::new([EMPTY; ENTRIES]);
static TICK: Global<u32> = Global::new(0);
/// Copies made since init (tests, and a board log that wants to know).
static COPIES: Global<u32> = Global::new(0);

/// Copies made since init.
pub fn copies() -> u32 {
    // SAFETY: single-threaded by contract.
    unsafe { *COPIES.get() }
}

/// Can this texture be copied? A 3D grid ([`texture_alloc_storage_3d`]'s
/// PowerVR arrangement) of some size, uncompressed, with a CPU view.
///
/// [`texture_alloc_storage_3d`]: super::texture
fn copyable(t: &GlTexture) -> bool {
    t.layers >= 1 && t.grid_cols != 0 && t.width != 0 && t.height != 0 && t.block_bytes == 0 && !t.mem.cpu.is_null()
}

/// The bytes of a copy of `levels` levels of a volume of physical extent
/// `phys`: the sampled levels alone, or with more than one the whole chain
/// to 1x1x1 (the TPU derives nothing from the tail, but a mip walk must not
/// leave the allocation).
pub fn copy_bytes(phys: (u32, u32, u32), bpp: u32, levels: u32) -> u32 {
    let n = if levels > 1 { chain_levels(phys) } else { 1 };
    level_texel_off(phys, n) * bpp
}

/// Might a kick still read copy `e`: the one it was handed to a draw in
/// ([`Entry::handed`], `backend::kick_id()` then), or the next, which the
/// draw lands in when the back end ends the open frame for it
/// (`gl::draw::restamp_draw`). Kicks complete in order.
fn in_flight(e: &Entry) -> bool {
    e.handed != 0 && (backend::kick_pending(e.handed) || backend::kick_pending(e.handed.wrapping_add(1)))
}

/// The twiddled copy of 3D texture `t` as from its base level ([`view`]),
/// as (gpu address, bytes): the kept one when neither its texels' stamp nor
/// the last kick that rendered into them moved, else made again.
/// `target_kick` is `framebuffer::texture_target_use` for `t`; the caller
/// has waited for it. `_levels` is the caller's [`sampled_levels`], counted
/// from level 0 (the Mali's count, which gl::draw passes both back ends);
/// the levels copied are the [`View`]'s, from the base level, so it is not
/// read. None when the texture cannot be described (no CPU view, not a
/// grid) or there is no memory for the copy; the caller then keeps the grid.
///
/// Copies are kept per base level and level count, so a frame that draws
/// one volume from several base levels binds a copy for each. A copy that a
/// kick may still read ([`in_flight`]) is never written again: a stale one
/// is dropped from the lookup and its slot reused once its kicks are done,
/// and when every slot is in flight the open frame is submitted and waited
/// for (`backend::flush`, `backend::finish`) before the least recently used
/// is written. The [`View`] is recorded for the back end's descriptor
/// ([`bound_view`]), which the draw builds before the next copy is asked for.
pub fn copy(t: &GlTexture, target_kick: u32, _levels: u32) -> Option<(u64, u32)> {
    if !copyable(t) {
        return None;
    }
    let v = view(t);
    let bpp = gles_texfmt_bytes(t.texfmt);
    let phys = physical_extent(v.extent.0, v.extent.1, v.extent.2);
    let bytes = copy_bytes(phys, bpp, v.held);
    // SAFETY: single-threaded by contract; no other reference is live.
    let (cache, tick) = unsafe { (CACHE.get(), TICK.get()) };
    *tick = tick.wrapping_add(1);
    let kick = backend::kick_id();

    let same = |e: &Entry| {
        e.src_gpu == t.mem.gpu
            && e.src_size == t.mem.size
            && e.view.base == v.base
            && e.view.held == v.held
            && !e.stale
            && !e.mem.impl_.is_null()
    };
    let hit = cache.iter().position(same);
    if let Some(i) = hit {
        let e = &mut cache[i];
        /* a stamp of 0 is storage an EGLImage shares: never trusted */
        if t.content_gen != 0 && e.stamp == t.content_gen && e.target_kick == target_kick && e.bytes == bytes {
            e.used = *tick;
            e.handed = kick;
            e.view = v;
            return Some((e.mem.gpu, bytes));
        }
    }
    /* the copy to write: the stale one, unless a kick may still read it
     * (then it leaves the lookup, keeping its memory for a later copy);
     * else an empty slot, else the least recently used that no kick reads */
    let i = match hit {
        Some(i) if !in_flight(&cache[i]) => i,
        _ => {
            if let Some(i) = hit {
                cache[i].stale = true;
                cache[i].used = 0;
            }
            let lru = |busy_ok: bool, cache: &[Entry; ENTRIES]| {
                cache
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| busy_ok || !in_flight(e))
                    .min_by_key(|(_, e)| if e.mem.impl_.is_null() { 0 } else { e.used.max(1) })
                    .map(|(i, _)| i)
            };
            match lru(false, cache) {
                Some(i) => i,
                None => {
                    /* every copy may be read by a kick: let them complete */
                    backend::flush();
                    if backend::finish() != 0 {
                        return None;
                    }
                    lru(true, cache).unwrap_or(0)
                }
            }
        }
    };
    let e = &mut cache[i];
    if e.mem.size < bytes as usize || e.mem.impl_.is_null() {
        if !e.mem.impl_.is_null() {
            osal::gpu_free(&mut e.mem);
        }
        *e = EMPTY;
        if osal::gpu_alloc(heap_data(), bytes as usize, OSAL_MEM_DATA, &mut e.mem) != 0 || e.mem.cpu.is_null() {
            if !e.mem.impl_.is_null() {
                osal::gpu_free(&mut e.mem);
            }
            *e = EMPTY;
            return None;
        }
    }
    // SAFETY: both views cover what is read and written: the source is the
    // texture's own storage, which `texel_offset_3d` describes (every level
    // `level_held` and defined lies inside it), the destination was
    // allocated to at least `bytes`.
    unsafe {
        osal::cache_invd(t.mem.cpu, t.mem.size);
        let src = t.mem.cpu as *const u8;
        let dst = e.mem.cpu as *mut u8;
        core::ptr::write_bytes(dst, 0, bytes as usize);
        let (w, h, d) = v.extent;
        for k in 0..v.held {
            /* level k of the copy is GL level base + k: its extent is the
             * base level's halved k times (floor of floor) */
            let l = v.base + k;
            if t.level_defined & (1u16 << l) == 0 || t.level_bad & (1u16 << l) != 0 || !level_held(t, l) {
                continue;
            }
            let (lw, lh) = level_size(t, l);
            let ld = depth_at(t, l);
            let ext = twiddle_extent(w, h, d, k);
            let base = level_texel_off(phys, k);
            for z in 0..ld {
                for y in 0..lh {
                    for x in 0..lw {
                        let s = texel_offset_3d(t, l, x, y, z);
                        let o = (base + twiddle3d(x, y, z, ext)) * bpp;
                        core::ptr::copy_nonoverlapping(src.add(s), dst.add(o as usize), bpp as usize);
                    }
                }
            }
        }
        osal::cache_flush(e.mem.cpu, bytes as usize);
    }
    e.src_gpu = t.mem.gpu;
    e.src_size = t.mem.size;
    e.stamp = t.content_gen;
    e.target_kick = target_kick;
    e.bytes = bytes;
    e.view = v;
    e.used = *tick;
    e.handed = kick;
    e.stale = false;
    // SAFETY: single-threaded by contract.
    unsafe { *COPIES.get() = COPIES.get().wrapping_add(1) };
    Some((e.mem.gpu, bytes))
}

/// The [`View`] of the copy at `gpu`, as the last [`copy`] that returned it
/// recorded it: what the PowerVR's descriptor of a native 3D texture
/// describes (`pvr::backend`, `GLES_TEXTYPE_3D_TWIDDLED`). None for an
/// address no kept copy has.
pub fn bound_view(gpu: u64) -> Option<View> {
    // SAFETY: single-threaded by contract; no other reference is live.
    let cache = unsafe { CACHE.get() };
    cache.iter().find(|e| !e.stale && !e.mem.impl_.is_null() && e.mem.gpu == gpu).map(|e| e.view)
}

/// Texel storage at `gpu` is being released: drop its copy, so a later
/// texture handed the same address cannot hit it.
pub fn released(gpu: u64) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let cache = unsafe { CACHE.get() };
    for e in cache.iter_mut().filter(|e| e.src_gpu == gpu && !e.mem.impl_.is_null()) {
        osal::gpu_free(&mut e.mem);
        *e = EMPTY;
    }
}

#[cfg(all(test, not(feature = "report-es2")))] /* an ES 3.0 target, entry point or type */
mod tests {
    use super::*;
    use crate::gl::consts::*;
    use crate::gl::texture::{glBindTexture, glGenTextures, glTexParameteri, glTexStorage3D, glTexSubImage3D};
    use crate::gl::types::*;
    use crate::testutil::TestGl;

    /// A `w x h x d` volume of `levels` levels, texel = (z*16 + level, x*8,
    /// y*8, 255), RGBA8, with the given min filter.
    fn volume(gl: &TestGl, w: u32, h: u32, d: u32, levels: u32, min: GLenum) -> GLuint {
        let mut name: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_3D, name);
            glTexStorage3D(GL_TEXTURE_3D, levels as GLsizei, GL_RGBA8, w as GLsizei, h as GLsizei, d as GLsizei);
            glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, min as GLint);
        }
        for l in 0..levels {
            let (lw, lh, ld) = ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1));
            let mut px = Vec::new();
            for z in 0..ld {
                for y in 0..lh {
                    for x in 0..lw {
                        px.extend_from_slice(&[(z * 16 + l) as u8, (x * 8) as u8, (y * 8) as u8, 255]);
                    }
                }
            }
            // SAFETY: lw x lh x ld RGBA8 texels.
            unsafe {
                glTexSubImage3D(
                    GL_TEXTURE_3D,
                    l as GLint,
                    0,
                    0,
                    0,
                    lw as GLsizei,
                    lh as GLsizei,
                    ld as GLsizei,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const core::ffi::c_void,
                )
            };
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        name
    }

    fn bytes_at(gpu: u64, len: usize) -> &'static [u8] {
        // SAFETY: single-threaded; the copy lives in the cache until released.
        let cache = unsafe { CACHE.get() };
        let e = cache.iter().find(|e| e.mem.gpu == gpu).expect("a kept copy");
        // SAFETY: the copy was written through its CPU view, `len` <= its size.
        unsafe { core::slice::from_raw_parts(e.mem.cpu as *const u8, len) }
    }

    /// The texel the TPU would read at integer (x, y, z) of level l of a
    /// copy of a `api` volume: the layout's own arithmetic, from the extents
    /// alone.
    fn tpu_texel(s: &[u8], api: (u32, u32, u32), l: u32, x: u32, y: u32, z: u32) -> [u8; 4] {
        let at = (texel_index(api, l, x, y, z) * 4) as usize;
        s[at..at + 4].try_into().unwrap()
    }

    /// The same 3D filter REPEAT address the TPU applies (GL 3.8.7 on each
    /// axis), over the copy: a texel coordinate outside the level wraps.
    fn repeat(i: i32, n: u32) -> u32 {
        i.rem_euclid(n as i32) as u32
    }

    /// Mesa's numbers (`pvr_image.c`): the physical extent is a power of two
    /// on each axis, every level's axes are padded to 4, the chain runs to
    /// 1x1x1.
    #[test]
    fn a_levels_extent_is_a_power_of_two_padded_to_four() {
        assert_eq!(physical_extent(3, 7, 5), (4, 8, 8));
        assert_eq!(physical_extent(64, 64, 64), (64, 64, 64));
        assert_eq!(level_extent((4, 8, 8), 1), (2, 4, 4));
        assert_eq!(level_extent((4, 8, 8), 3), (1, 1, 1));
        assert_eq!(chain_levels((4, 8, 8)), 4, "8 -> 4 -> 2 -> 1");
        assert_eq!(level_texels((4, 8, 8)), 4 * 8 * 8);
        assert_eq!(level_texels((2, 4, 4)), 4 * 4 * 4, "2 pads to 4 on x");
        assert_eq!(level_texels((1, 1, 1)), 64);
        assert_eq!(level_texel_off((4, 8, 8), 2), 256 + 64);
        assert_eq!(copy_bytes((4, 8, 8), 4, 1), 256 * 4, "one level: level 0 alone");
        assert_eq!(copy_bytes((4, 8, 8), 4, 3), (256 + 64 + 64 + 64) * 4, "the whole chain");
    }

    /// `usclib_twiddle3d` worked by hand: a 4x4x4 level is one cube (slice
    /// z at 16 z, 2x2 quads inside it); an 8x4x4 level is two cubes, x the
    /// cube bit; a 4x4x8 level is two cubes with z the cube bit; with all
    /// three axes 8 the cube bits go y, x, z from the low bit.
    #[test]
    fn the_3d_twiddle_follows_mesas_usclib() {
        let one = (4, 4, 4);
        assert_eq!(twiddle3d(0, 0, 0, one), 0);
        assert_eq!(twiddle3d(0, 1, 0, one), 1, "y is the low bit of the quad");
        assert_eq!(twiddle3d(1, 0, 0, one), 2);
        assert_eq!(twiddle3d(0, 2, 0, one), 4);
        assert_eq!(twiddle3d(2, 0, 0, one), 8);
        assert_eq!(twiddle3d(3, 3, 0, one), 15);
        assert_eq!(twiddle3d(0, 0, 3, one), 48, "slice 3");
        assert_eq!(twiddle3d(3, 3, 3, one), 63);
        assert_eq!(twiddle3d(4, 0, 0, (8, 4, 4)), 64, "the second cube along x");
        assert_eq!(twiddle3d(0, 0, 4, (4, 4, 8)), 64, "the second cube along z");
        assert_eq!(twiddle3d(0, 4, 0, (4, 8, 4)), 64, "the second cube along y");
        let cube = (8, 8, 8);
        assert_eq!(twiddle3d(0, 4, 0, cube), 64, "y first");
        assert_eq!(twiddle3d(4, 0, 0, cube), 128, "then x");
        assert_eq!(twiddle3d(0, 0, 4, cube), 256, "then z");
        /* a level smaller than a cube: 1x1x1 is texel 0 of its 64 */
        assert_eq!(twiddle3d(0, 0, 0, (1, 1, 1)), 0);
        /* a bijection onto 0..n over a level whose axes are all cubes' worth */
        for size in [(4u32, 4u32, 4u32), (8, 4, 4), (4, 8, 8), (16, 8, 4)] {
            let mut seen = vec![false; (size.0 * size.1 * size.2) as usize];
            for z in 0..size.2 {
                for y in 0..size.1 {
                    for x in 0..size.0 {
                        let i = twiddle3d(x, y, z, size) as usize;
                        assert!(!seen[i], "{size:?} ({x}, {y}, {z}) collides at {i}");
                        seen[i] = true;
                    }
                }
            }
        }
    }

    /// Every texel of every level lands at its level's offset and its
    /// twiddled index, for a non-cubic volume with a chain; the copy holds
    /// the whole chain to 1x1x1.
    #[test]
    fn the_copy_holds_every_level_in_the_tpus_order() {
        let gl = TestGl::new(4, 4);
        let (w, h, d, levels) = (8u32, 4u32, 4u32, 4u32);
        let name = volume(&gl, w, h, d, levels, GL_LINEAR_MIPMAP_LINEAR);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        assert_eq!(sampled_levels(t), levels, "a mipmap filter over four defined levels");
        let (gpu, bytes) = copy(t, 0, levels).expect("an RGBA8 volume has a copy");
        let phys = physical_extent(w, h, d);
        assert_eq!(bytes, copy_bytes(phys, 4, levels));
        let s = bytes_at(gpu, bytes as usize);
        for l in 0..levels {
            let (lw, lh, ld) = ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1));
            for z in 0..ld {
                for y in 0..lh {
                    for x in 0..lw {
                        assert_eq!(
                            tpu_texel(s, (w, h, d), l, x, y, z),
                            [(z * 16 + l) as u8, (x * 8) as u8, (y * 8) as u8, 255],
                            "level {l} ({x}, {y}, {z})"
                        );
                    }
                }
            }
        }
    }

    /// A NPOT volume lives in its power-of-two extent (3x7x5 in 4x8x8); a
    /// draw without a mipmap filter gets level 0 alone, and a texel the
    /// image does not have reads zero.
    #[test]
    fn an_npot_volume_is_placed_in_its_power_of_two_extent() {
        let gl = TestGl::new(4, 4);
        let name = volume(&gl, 3, 7, 5, 1, GL_LINEAR);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        assert_eq!(sampled_levels(t), 1);
        let (gpu, bytes) = copy(t, 0, 1).expect("a one-level copy");
        assert_eq!(bytes, 4 * 8 * 8 * 4);
        let s = bytes_at(gpu, bytes as usize);
        for (x, y, z) in [(0u32, 0u32, 0u32), (2, 6, 4), (1, 3, 2)] {
            assert_eq!(tpu_texel(s, (3, 7, 5), 0, x, y, z), [(z * 16) as u8, (x * 8) as u8, (y * 8) as u8, 255]);
        }
        assert_eq!(tpu_texel(s, (3, 7, 5), 0, 3, 7, 7), [0, 0, 0, 0], "outside the 3x7x5 image");
    }

    /// A NPOT volume's mip levels are twiddled over their API extent
    /// (`twiddle_extent`): 17x9x4's level 1 is 8x4x2 (cubes 2x1x1) in a
    /// 16x8x2 level (cubes 4x2x1), so texel (4, 0, 0) is cube 1, where the
    /// physical extent's interleave (y0, x0, ...) would put it in cube 2.
    #[test]
    fn a_npot_volumes_levels_are_twiddled_over_their_api_extent() {
        let gl = TestGl::new(4, 4);
        let (w, h, d, levels) = (17u32, 9u32, 4u32, 3u32);
        let name = volume(&gl, w, h, d, levels, GL_LINEAR_MIPMAP_LINEAR);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let (gpu, bytes) = copy(t, 0, levels).expect("a copy");
        let s = bytes_at(gpu, bytes as usize);
        let phys = physical_extent(w, h, d);
        let at = |i: u32| -> [u8; 4] { s[(i * 4) as usize..(i * 4 + 4) as usize].try_into().unwrap() };
        assert_eq!(at(level_texel_off(phys, 1) + 64), [1, 32, 0, 255], "level 1 (4, 0, 0) in cube 1");
        assert_ne!(at(level_texel_off(phys, 1) + 128), [1, 32, 0, 255], "not the physical extent's cube 2");
        for l in 0..levels {
            let (lw, lh, ld) = twiddle_extent(w, h, d, l);
            for z in 0..ld {
                for y in 0..lh {
                    for x in 0..lw {
                        assert_eq!(
                            tpu_texel(s, (w, h, d), l, x, y, z),
                            [(z * 16 + l) as u8, (x * 8) as u8, (y * 8) as u8, 255],
                            "level {l} ({x}, {y}, {z})"
                        );
                    }
                }
            }
        }
    }

    /// REPEAT on all three axes, mip level 1 of a 4x4x4 volume: a texel
    /// coordinate outside [0, n) wraps into the level the TPU walks, and the
    /// wrapped texel is the one GL names (3.8.7: `i mod n`). This is what the
    /// grid could not do -- it clamped a coordinate into the slice and the
    /// slice index into the stack.
    #[test]
    fn repeat_wraps_inside_the_level_the_copy_holds() {
        let gl = TestGl::new(4, 4);
        let name = volume(&gl, 4, 4, 4, 3, GL_NEAREST_MIPMAP_NEAREST);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let (gpu, bytes) = copy(t, 0, 3).expect("a copy");
        let s = bytes_at(gpu, bytes as usize);
        for (l, n) in [(0u32, 4u32), (1, 2), (2, 1)] {
            for (i, j, k) in [(-1i32, 5i32, -3i32), (n as i32, -(n as i32) - 1, 2 * n as i32 + 1), (7, -7, 7)] {
                let (x, y, z) = (repeat(i, n), repeat(j, n), repeat(k, n));
                assert_eq!(
                    tpu_texel(s, (4, 4, 4), l, x, y, z),
                    [(z * 16 + l) as u8, (x * 8) as u8, (y * 8) as u8, 255],
                    "level {l}: ({i}, {j}, {k}) wraps to ({x}, {y}, {z})"
                );
            }
        }
    }

    #[test]
    fn a_copy_is_kept_until_its_texels_change_or_a_kick_renders_into_it() {
        let gl = TestGl::new(4, 4);
        let name = volume(&gl, 4, 4, 4, 3, GL_NEAREST);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let n0 = copies();
        let (a, _) = copy(t, 0, 1).expect("a copy");
        assert_eq!(copies() - n0, 1);
        assert_eq!(copy(t, 0, 1).map(|c| c.0), Some(a), "the same texels: the kept copy");
        assert_eq!(copies() - n0, 1, "not made again");
        copy(t, 7, 1).expect("a copy");
        assert_eq!(copies() - n0, 2, "made again after the render");
        /* the same volume with a mipmap filter's levels is another kind */
        // SAFETY: plain GL call on the bound volume.
        unsafe { glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint) };
        let t = &gl.ctx().objs_ref().textures[name as usize];
        copy(t, 7, 3).expect("a copy");
        assert_eq!(copies() - n0, 3, "made again for another level count");
        /* the texels were written on the CPU */
        let px = [9u8, 9, 9, 255];
        // SAFETY: one RGBA8 texel of slice 1.
        unsafe {
            glTexSubImage3D(
                GL_TEXTURE_3D,
                0,
                1,
                1,
                1,
                1,
                1,
                1,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const core::ffi::c_void,
            )
        };
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let (gpu, bytes) = copy(t, 7, 3).expect("a copy");
        assert_eq!(copies() - n0, 4, "made again after the write");
        let s = bytes_at(gpu, bytes as usize);
        assert_eq!(tpu_texel(s, (4, 4, 4), 0, 1, 1, 1), px, "and it holds the new texel");
        released(t.mem.gpu);
        let n1 = copies();
        copy(t, 7, 3).expect("a copy");
        assert_eq!(copies() - n1, 1, "a released storage's copy is gone");
    }
}
