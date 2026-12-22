// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A derived 4x4-tiled copy of a mipmapped layered texture (a cube, a 2D
//! array, a 3D texture), or of any texture with 64-bit texels, for the
//! texture unit to sample.
//!
//! The texture unit steps from one face (layer) to the next by the level's
//! 4x4-TILE-padded size, `align4(w) * align4(h) * bpp`, whatever the
//! addressing mode: gl_test 113 on the i.MX8MP (2163f271 / 89cbc3dd) read
//! every face right at levels 0 and 4 of a 16x16 cube and faces 1-5 wrong at
//! levels 1-3, exactly what that step predicts over our linear storage
//! (VIVANTE_NOTES.md, "A mipmapped cube cannot be linear here"). At a level
//! narrower than its chain pitch that step is shorter than one face of linear
//! rows, so no linear layout holds such a texture. The GL core keeps every
//! texture linear; this backend keeps a tiled copy per texture and samples
//! that instead -- Mesa's own sampler layout is tiled.
//!
//! The copy is rebuilt from the linear storage whenever the texture's
//! `content_gen` (a CPU write) or `target_kick` (a render into it) differs
//! from the copy's, before the draw starts recording: a render into the
//! texture still in flight is finished first, and the CPU reads the storage
//! after invalidating its cache -- except a 2D texture of 4-byte texels the
//! resolve engine can tile, whose new copy after a render is an RS copy
//! recorded in the stream after the render instead (see [`rs_fits`],
//! [`emit_pending`]). A texture with one level, a compressed one
//! and a plain 2D one are sampled as they are -- except a 2D texture the
//! vertex stage samples, which is copied too (see `wanted_vs`), and a
//! texture with 64-bit texels (RGBA16F), which is copied into page-aligned
//! memory (see `wide_texels`). A texture of 128-bit texels (RGBA32F/UI/I)
//! sampled as two G32R32 planes is copied the same way, each level's R,G
//! halves first and its B,A halves after them (see `tile_planes`;
//! docs/notes/gc-128bit-texture-sampling.md).

use super::backend::RsBlit;
use super::cmd::GcCmd;
use super::regs::*;
use crate::backend::{
    gles_texfmt_bytes, GlesDraw, GlesTextureBind, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D,
    GLES_TEXTYPE_CUBE,
};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// Where a level of the copy starts: a 64-byte boundary, as the linear
/// chain's levels do (`GC_TEXDESC_LOD_ALIGN`).
const LEVEL_ALIGN: usize = 64;
/// Copies kept at once; the least recently used one whose last sampling kick
/// has completed is the one replaced.
const ENTRIES: usize = 16;
/// Where a copy of 64-bit texels starts: a page, as every texture Mesa hands
/// this GPU is a page-aligned GEM buffer. See [`wide_texels`].
const WIDE_BASE_ALIGN: usize = 4096;
/// Bytes the copies may hold together. The i.MX8MP's GPU memory is a 64 MiB
/// carveout that also holds every texture, the frame arenas and the depth
/// surfaces; sixteen 512x512 mipmapped cubes would take twice this. A copy
/// is made room for by freeing the least recently used copies no pending
/// kick samples; a single copy larger than this evicts every other one and
/// is still made (dEQP texture.size.cube.512x512_rgba4444_mipmap ended the
/// run on the board at 24f64b64 with copies nothing freed).
const BUDGET: usize = 16 << 20;

/// What a copy was made from: a new value of any field is a new copy.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Key {
    base_gpu: u64,
    bytes: u32,
    content_gen: u32,
    target_kick: u32,
    width: u32,
    height: u32,
    layers: u16,
    levels: u8,
    format: u8,
}

struct Entry {
    key: Key,
    mem: OsalGpuMem,
    /// The copy's GPU address: `mem.gpu`, or the first page boundary in it
    /// for 64-bit texels (`WIDE_BASE_ALIGN`).
    gpu: u64,
    /// The kick that last sampled the copy: not reused until it completed.
    used_by: u32,
    /// For the LRU.
    stamp: u32,
    /// The storage was rewritten behind the key ([`storage_rewritten`]):
    /// the copy is never matched again, and goes as soon as no kick reads it.
    stale: bool,
    /// The resolve engine fills the copy ([`rs_fits`]): its layout is padded
    /// to 16x4 and the descriptor says HALIGN SIXTEEN.
    rs: bool,
    /// ...and its RS copy is not yet in a stream that will be submitted:
    /// every draw that samples it records the copy ([`emit_pending`]) until
    /// one is recorded whole ([`recorded`]).
    rs_pending: bool,
    /// The [`prepare`] that last asked for the copy: a pending copy is not
    /// taken back while the draw that wants it is being prepared.
    made_in: u32,
}

struct Cache {
    entries: [Option<Entry>; ENTRIES],
    clock: u32,
}

static CACHE: Global<Cache> = Global::new(Cache { entries: [const { None }; ENTRIES], clock: 0 });
/// [`prepare`] calls, for `made_in`.
static GEN: Global<u32> = Global::new(0);

fn gen() -> u32 {
    // SAFETY: single-threaded by contract; the value is copied out.
    unsafe { *GEN.get() }
}

fn cache() -> &'static mut Cache {
    // SAFETY: single-threaded by contract; each entry point takes it once.
    unsafe { CACHE.get() }
}

/// Does this texture need the copy? Layered, more than one level or a layer
/// the texture unit would step differently, uncompressed, complete, and
/// with a CPU view of its storage.
///
/// A block format is out, by name: `gles_texfmt_bytes` answers 4 for it, so
/// the copy would move 8-byte blocks as texels. It needs no copy either --
/// the GL core lays its chain out as block grids (`compressed_chain_layout`),
/// a face of which is exactly the texture unit's padded step, and the
/// descriptor addresses it TILED as it is.
///
/// One level is enough when its linear layer is not the tile-padded one:
/// the texture unit steps layers by `align4(w) * align4(h)` texels, and the
/// GL core stores a layer as `stride_texels * h`. For a power-of-two face the
/// two agree and the storage is sampled as it is; for a 63x63 cube face
/// (64 x 63 stored, 64 x 64 stepped) every face after the first is read
/// shifted -- dEQP filtering.cube's sixteen *_npot cases on the i.MX8MP, the
/// only filtering.cube cases the copy had not moved (652000b4), since the GL
/// core gives an NPOT texture one level.
///
/// And a texture with 64-bit texels always, whatever its type and levels
/// (`wide_texels`).
pub fn wanted(t: &GlesTextureBind) -> bool {
    let layered = t.type_ == GLES_TEXTYPE_CUBE || t.type_ == GLES_TEXTYPE_2D_ARRAY || t.type_ == GLES_TEXTYPE_3D;
    let padded = t.stride_texels * t.height != align4(t.width) * align4(t.height);
    (layered && (t.mip_levels > 1 || padded) || wide_texels(t))
        && t.incomplete == 0
        && !t.cpu.is_null()
        && !super::texture::is_block_format(t.format)
}

/// Texels of 64 bits (RGBA16F) are never sampled from the GL core's linear
/// storage. On the i.MX8MP (gl_test 44's probes, #6) the texture unit read
/// the first 64 bytes of such a LINEAR texture as 0 and misread the edge
/// texels of other rows at a 64-byte row stride, while CPU reads of the same
/// memory were right and RGBA8 was not affected; both went away with the
/// texture's base on a page. The GC7000 OSAL aligns allocations to 64 bytes.
/// Mesa never samples that layout on this core: a texture that is rendered
/// into is TILED (etnaviv_resource.c etna_resource_alloc), a texture is a
/// page-aligned GEM buffer, and `etna_texture_handle_incompatible`
/// (etnaviv_texture.c:240) resolves anything else into a TILED one. So the
/// copy of such a texture is that: 4x4-tiled, at a page boundary.
///
/// And a texture of 128-bit texels the back end samples as two G32R32
/// planes ([`super::texture::wide128_sampled`]): the planes are 64-bit
/// texels too, and Mesa keeps such a texture TILED whatever it is bound for
/// (etnaviv_resource.c:592-594). Only while it is sampled that way: a class
/// the mask does not hold is sampled as the black texel, and makes no copy.
fn wide_texels(t: &GlesTextureBind) -> bool {
    gles_texfmt_bytes(t.format) == 8 || super::texture::wide128_sampled(t)
}

/// Bytes a texel of the copy takes: a 128-bit texel is two 8-byte ones, one
/// in each plane.
pub fn copy_bpp(t: &GlesTextureBind) -> u32 {
    match gles_texfmt_bytes(t.format) {
        16 => PLANE_BPP,
        b => b,
    }
}

/// Bytes a texel of one G32R32 plane takes.
const PLANE_BPP: u32 = 8;

/// Where level `level`'s second (B,A) plane starts, from the level's start:
/// after the first plane's layers, `align4(w) * align4(h) * 8` bytes each --
/// half the level, Mesa's `etna_resource_level_second_plane_offset`
/// (etnaviv_resource.h:91-94, `size * depth / 2` of a level sized twice,
/// etnaviv_resource.c:334-335). The layers are the level's own
/// ([`copy_layers`]): a cube's six faces and a 2D array's layers at every
/// level, a volume's `max(depth >> level, 1)` slices -- Mesa's `lvl->depth`,
/// which is `array_size` 1 times the minified depth for a 3D resource.
pub fn second_plane_offset(t: &GlesTextureBind, level: u32) -> usize {
    let (lw, lh) = level_dims(t.width, t.height, level);
    (align4(lw) * align4(lh) * PLANE_BPP) as usize * copy_layers(t, level) as usize
}

/// A texture the vertex stage samples: a layered one as [`wanted`] says,
/// and every plain 2D one too, tiled like a layered one, because Mesa never
/// lets this core's vertex stage read a linear texture (tools/vivante golden
/// mode 26: every level is resolved into a TILED texture first).
fn wanted_vs(t: &GlesTextureBind) -> bool {
    wanted(t)
        || (t.type_ == GLES_TEXTYPE_2D
            && t.incomplete == 0
            && !t.cpu.is_null()
            && !super::texture::is_block_format(t.format))
}

fn key_of(t: &GlesTextureBind) -> Key {
    Key {
        base_gpu: t.base_gpu,
        bytes: t.bytes,
        content_gen: t.content_gen,
        target_kick: t.target_kick,
        width: t.width,
        height: t.height,
        layers: t.layers.max(1),
        levels: t.mip_levels,
        format: t.format,
    }
}

const fn align4(v: u32) -> u32 {
    (v + 3) & !3
}

/// Level `l`'s size, one layer.
const fn level_dims(w: u32, h: u32, l: u32) -> (u32, u32) {
    let lw = w >> l;
    let lh = h >> l;
    (if lw == 0 { 1 } else { lw }, if lh == 0 { 1 } else { lh })
}

/// The tiled copy's layout: level `l` starts at `off[l]`, each of its layers
/// `align4(w_l) * align4(h_l) * bpp` bytes back to back. Returns the offsets
/// and the total.
pub fn tiled_layout(w: u32, h: u32, layers: u32, levels: u32, bpp: u32) -> ([usize; 16], usize) {
    let mut off = [0usize; 16];
    let mut at = 0usize;
    for (l, o) in off.iter_mut().enumerate().take(levels.min(16) as usize) {
        at = (at + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1);
        *o = at;
        let (lw, lh) = level_dims(w, h, l as u32);
        at += (align4(lw) * align4(lh) * bpp) as usize * layers as usize;
    }
    (off, at)
}

/// Does the copy of `t` halve its layers per level? A 3D texture's slices
/// are a depth, and Mesa's setup_miptree (etnaviv_resource.c:311-346) gives
/// level `l` `u_minify(depth0, l)` of them; a cube's faces and a 2D array's
/// layers are `array_size`, the same at every level. A 128-bit volume too:
/// Mesa sizes its level as `2 * layer_stride` a slice (the G32R32 twin's,
/// etnaviv_resource.c:331-335), `depth_l` of them, so each plane holds
/// `depth_l` slices and the second starts `layer_stride * depth_l` into the
/// level ([`second_plane_offset`]); tests/es3_tex3d_wide128_gc.rs.
fn halves_depth(t: &GlesTextureBind) -> bool {
    t.type_ == GLES_TEXTYPE_3D
}

/// Layers level `l` of the copy of `t` holds ([`halves_depth`]).
pub fn copy_layers(t: &GlesTextureBind, l: u32) -> u32 {
    let layers = t.layers.max(1) as u32;
    if halves_depth(t) {
        (layers >> l).max(1)
    } else {
        layers
    }
}

/// The copy of a 3D texture laid out as Mesa lays out a volume
/// (etnaviv_resource.c:331-342): level `l` holds `max(depth >> l, 1)`
/// slices, each `align4(w_l) * align4(h_l) * bpp` bytes from the next, and
/// the level after it starts `align(layer_stride, 64) * depth_l` bytes on --
/// so level 2 of a 32x32x32 RGBA8 chain is at 128 KiB + 16 KiB, where
/// reserving the level-0 depth at level 1 put it at 128 KiB + 32 KiB. Level
/// 0 and level 1 start where [`tiled_layout`] puts them. Returns the offsets
/// and the total.
pub fn volume_tiled_layout(w: u32, h: u32, depth: u32, levels: u32, bpp: u32) -> ([usize; 16], usize) {
    let mut off = [0usize; 16];
    let mut at = 0usize;
    for (l, o) in off.iter_mut().enumerate().take(levels.min(16) as usize) {
        *o = at;
        let (lw, lh) = level_dims(w, h, l as u32);
        let layer = (align4(lw) * align4(lh) * bpp) as usize;
        let d = (depth >> l).max(1) as usize;
        at += ((layer + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1)) * d;
    }
    (off, at)
}

/// The layout of the copy of `t` at `bpp` bytes a texel: a volume's
/// ([`volume_tiled_layout`], [`halves_depth`]) or a stack of the level-0
/// layer count at every level ([`tiled_layout`]).
pub fn copy_layout(t: &GlesTextureBind, bpp: u32) -> ([usize; 16], usize) {
    if halves_depth(t) {
        volume_tiled_layout(t.width, t.height, t.layers.max(1) as u32, t.mip_levels as u32, bpp)
    } else {
        tiled_layout(t.width, t.height, t.layers.max(1) as u32, t.mip_levels as u32, bpp)
    }
}

/// The linear storage's layout, as the GL core keeps it for this backend and
/// as `texture.rs` build_descriptor walks it: level `l` at a 64-byte boundary,
/// its layers `stride_texels * h_l * bpp` bytes apart, rows `stride_texels *
/// bpp` apart.
pub fn linear_layout(t: &GlesTextureBind, bpp: u32) -> [usize; 16] {
    let layers = t.layers.max(1) as usize;
    let mut off = [0usize; 16];
    let mut at = 0usize;
    for (l, o) in off.iter_mut().enumerate().take(t.mip_levels.min(16) as usize) {
        at = (at + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1);
        *o = at;
        let (_, lh) = level_dims(t.width, t.height, l as u32);
        at += (t.stride_texels * lh * bpp) as usize * layers;
    }
    off
}

/// Byte offset of texel (x, y) inside one tiled layer `tw` texels wide
/// (a multiple of 4): 4x4 tiles row-major, texels row-major inside a tile.
#[cfg(test)]
const fn tiled_offset(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    let tile = (y / 4) * (tw / 4) + x / 4;
    ((tile * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Fill `dst` (the tiled layout) from `src` (the linear one).
///
/// # Safety
/// `src` holds the linear storage of `t` and `dst` the tiled layout's bytes.
unsafe fn tile(t: &GlesTextureBind, src: *const u8, dst: *mut u8, bpp: u32) {
    let (toff, _) = copy_layout(t, bpp);
    let loff = linear_layout(t, bpp);
    let pitch = t.stride_texels * bpp;
    for l in 0..t.mip_levels.min(16) as u32 {
        let (lw, lh) = level_dims(t.width, t.height, l);
        let tw = align4(lw);
        let layer_tiled = (tw * align4(lh) * bpp) as usize;
        let layer_linear = (pitch * lh) as usize;
        /* a volume's level l is its first depth_l slots of the storage (the
         * GL core's `depth_at`), its slices packed in the copy */
        for k in 0..copy_layers(t, l) {
            let s = loff[l as usize] + k as usize * layer_linear;
            if bpp == 16 {
                /* the two planes of a 128-bit level, each a layer of 8-byte
                 * texels: the level is twice the plane, so `layer_tiled` is
                 * two plane layers and the second plane starts half-way */
                let plane_layer = layer_tiled / 2;
                let d0 = toff[l as usize] + k as usize * plane_layer;
                let d1 = toff[l as usize] + second_plane_offset(t, l) + k as usize * plane_layer;
                // SAFETY: `s` is this layer of the linear layout and `d0`, `d1`
                // its layer of each plane, inside the level (the caller's contract).
                unsafe { tile_planes(src.add(s), dst.add(d0), dst.add(d1), (lw, lh), tw, pitch) };
                continue;
            }
            let d = toff[l as usize] + k as usize * layer_tiled;
            // SAFETY: `s` and `d` are this layer in each layout (the caller's contract).
            unsafe { tile_layer(src.add(s), dst.add(d), (lw, lh), tw, pitch, bpp) };
        }
    }
}

/// One layer of one level of 128-bit texels, de-interleaved into the two
/// G32R32 planes Mesa samples (etnaviv_texture_desc.c:404-415): bytes 0-7 of
/// each texel (R, G) into `dst0`, bytes 8-15 (B, A) into `dst1`, both
/// 4x4-tiled at 8 bytes a texel as [`tile_layer`] tiles a 64-bit layer.
///
/// # Safety
/// `src` holds `lh` rows of `pitch` bytes; `dst0` and `dst1` each the
/// `tw`-wide tiled layer of 8-byte texels.
unsafe fn tile_planes(src: *const u8, dst0: *mut u8, dst1: *mut u8, (lw, lh): (u32, u32), tw: u32, pitch: u32) {
    for ty in 0..lh.div_ceil(4) {
        for tx in 0..lw.div_ceil(4) {
            let x0 = tx * 4;
            let n = (lw - x0).min(4);
            let tile = ((ty * (tw / 4) + tx) * 16 * PLANE_BPP) as usize;
            for r in 0..(lh - ty * 4).min(4) {
                let from = ((ty * 4 + r) * pitch + x0 * 16) as usize;
                let to = tile + (r * 4 * PLANE_BPP) as usize;
                for i in 0..n as usize {
                    // SAFETY: texel i of the run, inside each layout (the caller's contract).
                    unsafe {
                        core::ptr::copy_nonoverlapping(src.add(from + i * 16), dst0.add(to + i * 8), 8);
                        core::ptr::copy_nonoverlapping(src.add(from + i * 16 + 8), dst1.add(to + i * 8), 8);
                    }
                }
            }
        }
    }
}

/// One layer of one level, `(lw, lh)` texels. A tile row is four texels,
/// contiguous in both layouts, so it moves as one run: the texel-by-texel
/// copy was 0.3 to 0.45 ms a frame for glmark2 terrain's two 256x256 maps
/// (docs/notes/gc-terrain-tiled-copy.md). A tile the right edge cuts moves
/// its `lw % 4` texels, the rest of it stays zero.
///
/// # Safety
/// `src` holds `lh` rows of `pitch` bytes; `dst` the `tw`-wide tiled layer.
unsafe fn tile_layer(src: *const u8, dst: *mut u8, (lw, lh): (u32, u32), tw: u32, pitch: u32, bpp: u32) {
    for ty in 0..lh.div_ceil(4) {
        for tx in 0..lw.div_ceil(4) {
            let x0 = tx * 4;
            let n = (lw - x0).min(4);
            let tile = ((ty * (tw / 4) + tx) * 16 * bpp) as usize;
            for r in 0..(lh - ty * 4).min(4) {
                let from = ((ty * 4 + r) * pitch + x0 * bpp) as usize;
                let to = tile + (r * 4 * bpp) as usize;
                // SAFETY: both runs are inside their layouts (the caller's contract).
                unsafe {
                    match (n, bpp) {
                        (4, 4) => core::ptr::copy_nonoverlapping(src.add(from), dst.add(to), 16),
                        (4, 8) => core::ptr::copy_nonoverlapping(src.add(from), dst.add(to), 32),
                        _ => core::ptr::copy_nonoverlapping(src.add(from), dst.add(to), (n * bpp) as usize),
                    }
                }
            }
        }
    }
}

/// Make every texture of `d` that wants a copy have a current one. Called
/// before the draw records anything: it may finish the GPU (a render into
/// the texture still in flight). Returns non-zero when a copy could not be
/// made -- the draw is then refused rather than sampling the linear storage,
/// which reads the wrong faces.
pub fn prepare(d: &GlesDraw, kick_pending: impl Fn(u32) -> bool, finish: impl Fn() -> i32) -> i32 {
    // SAFETY: single-threaded by contract; no other reference to GEN is held.
    unsafe {
        let g = GEN.get();
        *g = g.wrapping_add(1);
    }
    for t in copied(d) {
        if refresh(t, &kick_pending, &finish) != 0 {
            return -1;
        }
    }
    0
}

/// The textures of `d` that are sampled from a copy.
fn copied(d: &GlesDraw) -> impl Iterator<Item = &GlesTextureBind> {
    let fs = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
    let vs = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
    fs.iter().filter(|t| wanted(t)).chain(vs.iter().filter(|t| wanted_vs(t)))
}

/// Can the resolve engine make the copy of `t`? A plain 2D texture of one
/// level with 4-byte texels (copied as A8R8G8B8, Mesa's
/// etna_compatible_rs_format for any 4-byte block), at least 16 wide, its
/// width a multiple of 16 and its height of 4 (etnaviv_rs.c:87-92; the
/// window is then the whole level and the 16x4-padded layout the RS writes
/// is the 4x4-padded one, byte for byte), its storage on 64 bytes as a
/// GL core level is. glmark2 terrain's 256x256 height and normal maps are.
fn rs_fits(t: &GlesTextureBind) -> bool {
    t.type_ == GLES_TEXTYPE_2D
        && t.mip_levels == 1
        && t.layers <= 1
        && gles_texfmt_bytes(t.format) == 4
        && !wide_texels(t)
        && t.width >= 16
        && t.width.is_multiple_of(16)
        && t.height >= 4
        && t.height.is_multiple_of(4)
        && t.base_gpu.is_multiple_of(LEVEL_ALIGN as u64)
        && t.stride_texels >= t.width
}

/// The RS copy of `t`'s linear level 0 into the 4x4-tiled copy at `dst`
/// (etna_compile_rs_state, etnaviv_rs.c:76-132): a linear source at the
/// storage's row pitch, a TILED destination whose stride is its padded row
/// of texels times four (one row of tiles), no downsampling, no flip.
fn rs_blit(t: &GlesTextureBind, dst: u64) -> RsBlit {
    let fmt = GC_RS_FORMAT_A8R8G8B8;
    RsBlit {
        config: rs_source_format(fmt) | rs_dest_format(fmt) | GC_RS_DEST_TILED,
        src: t.base_gpu as u32,
        src_stride: t.stride_texels * 4,
        dst: dst as u32,
        dst_stride: (t.width.next_multiple_of(16) * 4) << 2,
        w: t.width,
        h: t.height,
    }
}

/// Record into `c` the RS copies [`prepare`] made for `d` and no stream yet
/// holds for sure, each once; the copies are then read by `kick`, the kick
/// being recorded, and are not freed before it completes. Called before the
/// draw records anything, again when the draw is recorded again in a new
/// frame.
pub fn emit_pending(d: &GlesDraw, c: &mut GcCmd, kick: u32) {
    let mut done = [false; ENTRIES];
    for t in copied(d) {
        let key = key_of(t);
        let entries = &mut cache().entries;
        let Some(i) = entries.iter().position(|e| e.as_ref().is_some_and(|e| e.key == key && !e.stale)) else {
            continue;
        };
        let Some(e) = entries[i].as_mut() else { continue };
        if !e.rs_pending || done[i] {
            continue;
        }
        done[i] = true;
        super::backend::emit_rs(c, &rs_blit(t, e.gpu));
        e.used_by = kick;
    }
}

/// `d` was recorded whole: the RS copies [`emit_pending`] wrote for it go
/// with that stream.
pub fn recorded(d: &GlesDraw) {
    for t in copied(d) {
        let key = key_of(t);
        if let Some(e) = cache().entries.iter_mut().flatten().find(|e| e.key == key && !e.stale) {
            e.rs_pending = false;
        }
    }
}

fn refresh(t: &GlesTextureBind, kick_pending: &impl Fn(u32) -> bool, finish: &impl Fn() -> i32) -> i32 {
    let key = key_of(t);
    let c = cache();
    c.clock = c.clock.wrapping_add(1);
    let clock = c.clock;
    let gen = gen();
    if let Some(e) = c.entries.iter_mut().flatten().find(|e| e.key == key && !e.stale) {
        e.stamp = clock;
        e.made_in = gen;
        return 0;
    }
    /* the texels the GPU wrote must be in memory before the CPU reads them:
     * a render into the texture, and the kicks of a GPU-made mipmap chain
     * (mipmap.rs), which no stamp of the GL core's names. A render the
     * resolve engine can tile from is not waited for: the RS copy goes into
     * the stream after it (`emit_pending`), and no CPU pass is made. */
    let rendered = t.target_kick != 0 && kick_pending(t.target_kick);
    let rs = rendered && rs_fits(t);
    if !rs && (rendered || super::mipmap::chain_kick_pending(t.base_gpu, kick_pending)) && finish() != 0 {
        return -1;
    }
    /* the older copies of this storage are stale now: free the ones no kick
     * still reads, so a texture updated every frame holds one slot */
    for e in c.entries.iter_mut() {
        if e.as_ref().is_some_and(|e| e.key.base_gpu == key.base_gpu && !busy(e, kick_pending)) {
            if let Some(mut old) = e.take() {
                osal::gpu_free(&mut old.mem);
            }
        }
    }
    let bpp = gles_texfmt_bytes(t.format);
    let (_, total) = copy_layout(t, bpp);
    /* a copy of 64-bit texels starts on a page: room to move up to one */
    let align = if wide_texels(t) { WIDE_BASE_ALIGN } else { 1 };
    let alloc = if total == 0 { 0 } else { total + align - 1 };
    /* room under the budget: least recently used first, never one a
     * pending kick samples nor one this draw samples ([`held`]); a draw
     * whose copies are more than the budget holds them all, over it */
    loop {
        let held: usize = c.entries.iter().flatten().map(|e| e.mem.size).sum();
        if held + alloc <= BUDGET {
            break;
        }
        let Some(i) = lru_idle(c, kick_pending) else { break };
        if let Some(mut old) = c.entries[i].take() {
            osal::gpu_free(&mut old.mem);
        }
    }
    let Some(slot) = victim(c, kick_pending) else {
        crate::glog_once!("vivante: no free tiled-copy slot (every one in flight)");
        return -1;
    };
    if let Some(mut old) = c.entries[slot].take() {
        osal::gpu_free(&mut old.mem);
    }
    let mut mem = OsalGpuMem::ZERO;
    if alloc == 0 || osal::gpu_alloc(super::backend::heap_data(), alloc, OSAL_MEM_DATA, &mut mem) != 0 {
        crate::glog_once!("vivante: no GPU memory for a {total}-byte tiled copy");
        return -1;
    }
    if mem.cpu.is_null() {
        osal::gpu_free(&mut mem);
        return -1;
    }
    /* the CPU view and the GPU address move together: one allocation */
    let skip = base_skip(mem.gpu, align);
    if rs {
        /* the RS writes every byte of the copy: `rs_fits` makes the window
         * the whole tile-padded level */
        let gpu = mem.gpu + skip as u64;
        c.entries[slot] = Some(Entry {
            key,
            mem,
            gpu,
            used_by: 0,
            stamp: clock,
            stale: false,
            rs: true,
            rs_pending: true,
            made_in: gen,
        });
        return 0;
    }
    let src_bytes = t.bytes as usize;
    // SAFETY: `t.cpu` is the storage's CPU view for `t.bytes` bytes (the GL
    // core's contract); `mem` was just allocated with `alloc` bytes, and
    // `skip + total <= alloc` (base_skip is below `align`).
    unsafe {
        let dst = (mem.cpu as *mut u8).add(skip);
        osal::cache_invd(t.cpu as *mut core::ffi::c_void, src_bytes);
        core::ptr::write_bytes(dst, 0, total);
        tile(t, t.cpu as *const u8, dst, bpp);
        osal::cache_flush(dst as *mut core::ffi::c_void, total);
    }
    /* the storage read, the zero fill and the tiled writes (at most the
     * padded copy), all on the carve-out: PERF page 4 */
    super::mipmap::fallback_counters()
        .carveout_cpu_bytes
        .fetch_add(src_bytes as u64 + 2 * total as u64, core::sync::atomic::Ordering::Relaxed);
    let gpu = mem.gpu + skip as u64;
    c.entries[slot] = Some(Entry {
        key,
        mem,
        gpu,
        used_by: 0,
        stamp: clock,
        stale: false,
        rs: false,
        rs_pending: false,
        made_in: gen,
    });
    0
}

/// Levels of the storage at `base_gpu` are about to be rewritten by the GPU
/// behind the GL core's stamps (a GPU-made mipmap chain, mipmap.rs): every
/// copy of it is stale from here. The ones no pending kick samples are
/// freed; one a kick still reads keeps its memory until that kick completes
/// (the `refresh` of a new copy of the storage, or the LRU, frees it) and
/// is never handed out again.
pub fn storage_rewritten(base_gpu: u64, kick_pending: impl Fn(u32) -> bool) {
    for e in cache().entries.iter_mut() {
        let Some(en) = e.as_mut() else { continue };
        if en.key.base_gpu != base_gpu {
            continue;
        }
        if busy(en, &kick_pending) {
            en.stale = true;
        } else if let Some(mut old) = e.take() {
            osal::gpu_free(&mut old.mem);
        }
    }
}

/// Bytes from `gpu` up to the next multiple of `align` (a power of two).
const fn base_skip(gpu: u64, align: usize) -> usize {
    (gpu.wrapping_neg() & (align as u64 - 1)) as usize
}

/// The slot to (re)use: an empty one, else the least recently used one
/// [`held`] does not keep.
fn victim(c: &Cache, kick_pending: &impl Fn(u32) -> bool) -> Option<usize> {
    if let Some(i) = c.entries.iter().position(|e| e.is_none()) {
        return Some(i);
    }
    c.entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.as_ref().map(|e| (i, e)))
        .filter(|(_, e)| !held(e, kick_pending))
        .min_by_key(|(_, e)| e.stamp)
        .map(|(i, _)| i)
}

/// The least recently used copy [`held`] does not keep, if any.
fn lru_idle(c: &Cache, kick_pending: &impl Fn(u32) -> bool) -> Option<usize> {
    c.entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.as_ref().map(|e| (i, e)))
        .filter(|(_, e)| !held(e, kick_pending))
        .min_by_key(|(_, e)| e.stamp)
        .map(|(i, _)| i)
}

/// May the copy not be freed to make room for another? Not while [`busy`],
/// and not while the draw being prepared samples it: [`refresh`] made or
/// matched it in this [`prepare`] (`made_in`). Freeing such a copy for a
/// later texture of the same draw left that texture with no copy, and
/// [`lookup`] then gave its descriptor the linear storage, read with the
/// wrong face steps: eight 256x256 RGBA16F cubes of one draw (3 MiB of
/// copy each, 16 MiB of budget) lost the copies of units 0-2 this way
/// (tests/es3_gc_units_cube.rs), the shape of dEQP-GLES3 texture.units'
/// many-cube draws that failed on the Armadillo-X2 (gc-units-cube-mixed,
/// gc-units-cube-residual). Mesa has no such budget: each of those textures
/// is its own TILED resource for as long as it exists.
fn held(e: &Entry, kick_pending: &impl Fn(u32) -> bool) -> bool {
    busy(e, kick_pending) || e.made_in == gen()
}

/// Does a kick still to complete sample (or fill) this copy, or does the
/// draw being prepared still have to record its RS copy?
fn busy(e: &Entry, kick_pending: &impl Fn(u32) -> bool) -> bool {
    e.used_by != 0 && kick_pending(e.used_by) || e.rs_pending && e.made_in == gen()
}

/// The copy of `t` (after [`prepare`]): its GPU address, its levels' offsets,
/// its level-0 layer size and the descriptor's HALIGN (SIXTEEN for a copy
/// the resolve engine made, padded to 16x4; else FOUR), and it is marked as
/// used by `kick`, the kick being recorded (`gc_kick_id`). `None` when `t` wants no copy. A 2D
/// texture has one only when [`prepare`] made it for the vertex stage; the
/// fragment stage then samples the same copy, which is as current as the
/// storage (the key carries `content_gen` and `target_kick`).
pub fn lookup(t: &GlesTextureBind, kick: u32) -> Option<(u64, [usize; 16], u32, u32)> {
    if !wanted_vs(t) {
        return None;
    }
    let key = key_of(t);
    let e = cache().entries.iter_mut().flatten().find(|e| e.key == key && !e.stale)?;
    e.used_by = kick;
    let bpp = gles_texfmt_bytes(t.format);
    let (off, _) = copy_layout(t, bpp);
    /* a 128-bit texture's layer step is one plane's: each plane is a stack of
     * G32R32 layers (Mesa's layer_stride of the 64-bit twin,
     * etnaviv_resource.c:315-331) */
    let slice = align4(t.width) * align4(t.height) * copy_bpp(t);
    let halign = if e.rs { GC_TEXTURE_HALIGN_SIXTEEN } else { GC_TEXTURE_HALIGN_FOUR };
    Some((e.gpu, off, slice, halign))
}

/// Free every copy (backend shutdown).
pub fn release_all() {
    for e in cache().entries.iter_mut() {
        if let Some(mut old) = e.take() {
            osal::gpu_free(&mut old.mem);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_moves_up_to_its_alignment_and_no_further() {
        assert_eq!(base_skip(0x1000, 4096), 0, "already on a page");
        assert_eq!(base_skip(0x1040, 4096), 4096 - 64, "the GC7000 OSAL's 64-byte alignment");
        assert_eq!(base_skip(0x1fff, 4096), 1);
        assert_eq!(base_skip(0x1040, 1), 0, "no alignment asked");
    }

    #[test]
    fn a_texel_lands_in_its_4x4_tile_row_major() {
        /* an 8-wide layer is two tiles across: (5, 6) is in tile (1, 1), the
         * fourth tile, at row 2 column 1 inside it */
        assert_eq!(tiled_offset(0, 0, 8, 4), 0);
        assert_eq!(tiled_offset(3, 0, 8, 4), 3 * 4);
        assert_eq!(tiled_offset(0, 1, 8, 4), 4 * 4, "the next row of a tile follows its first");
        assert_eq!(tiled_offset(4, 0, 8, 4), 16 * 4, "the next tile follows a whole tile");
        assert_eq!(tiled_offset(0, 4, 8, 4), 2 * 16 * 4, "the second row of tiles");
        assert_eq!(tiled_offset(5, 6, 8, 4), (3 * 16 + 2 * 4 + 1) * 4);
    }

    /// The texel-by-texel copy `tile_layer` replaced.
    fn tile_layer_by_texel(src: &[u8], dst: &mut [u8], (lw, lh): (u32, u32), tw: u32, pitch: u32, bpp: u32) {
        for y in 0..lh {
            for x in 0..lw {
                let from = (y * pitch + x * bpp) as usize;
                let to = tiled_offset(x, y, tw, bpp);
                dst[to..to + bpp as usize].copy_from_slice(&src[from..from + bpp as usize]);
            }
        }
    }

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i.wrapping_mul(2654435761) >> 7) as u8 | 1).collect()
    }

    #[test]
    fn a_tile_row_run_moves_the_same_bytes_as_the_texel_copy() {
        /* sizes cut by the right and the bottom edge, 1, 2 and 8 byte
         * texels, and a row pitch wider than the layer */
        for (lw, lh) in [(256, 256), (17, 13), (1, 1), (5, 3), (4, 4), (2, 7)] {
            for bpp in [1u32, 2, 4, 8] {
                let tw = align4(lw);
                let pitch = (lw + 3) * bpp;
                let src = pattern((pitch * lh) as usize);
                let mut want = vec![0u8; (tw * align4(lh) * bpp) as usize];
                let mut got = want.clone();
                tile_layer_by_texel(&src, &mut want, (lw, lh), tw, pitch, bpp);
                // SAFETY: `src` holds `lh` rows of `pitch` bytes, `got` the tiled layer.
                unsafe { tile_layer(src.as_ptr(), got.as_mut_ptr(), (lw, lh), tw, pitch, bpp) };
                assert_eq!(got, want, "{lw}x{lh}, {bpp} bytes a texel");
            }
        }
    }

    /// A 128-bit texel's R,G half lands in plane 0 and its B,A half in plane
    /// 1, each where the 64-bit tiled copy puts an 8-byte texel.
    #[test]
    fn a_128_bit_layer_splits_into_two_tiled_g32r32_planes() {
        for (lw, lh) in [(8u32, 8u32), (17, 13), (1, 1), (5, 3), (2, 7)] {
            let tw = align4(lw);
            let pitch = (lw + 1) * 16;
            let src = pattern((pitch * lh) as usize);
            let (mut rg, mut ba) = (std::vec![0u8; (pitch * lh) as usize], std::vec![0u8; (pitch * lh) as usize]);
            for y in 0..lh {
                for x in 0..lw {
                    let s = (y * pitch + x * 16) as usize;
                    let d = (y * pitch / 2 + x * 8) as usize;
                    rg[d..d + 8].copy_from_slice(&src[s..s + 8]);
                    ba[d..d + 8].copy_from_slice(&src[s + 8..s + 16]);
                }
            }
            let layer = (tw * align4(lh) * 8) as usize;
            let (mut want0, mut want1) = (std::vec![0u8; layer], std::vec![0u8; layer]);
            tile_layer_by_texel(&rg, &mut want0, (lw, lh), tw, pitch / 2, 8);
            tile_layer_by_texel(&ba, &mut want1, (lw, lh), tw, pitch / 2, 8);
            let (mut got0, mut got1) = (std::vec![0u8; layer], std::vec![0u8; layer]);
            // SAFETY: `src` holds `lh` rows of `pitch` bytes, each plane the tiled layer.
            unsafe { tile_planes(src.as_ptr(), got0.as_mut_ptr(), got1.as_mut_ptr(), (lw, lh), tw, pitch) };
            assert_eq!((got0, got1), (want0, want1), "{lw}x{lh}");
        }
    }

    /// A 128-bit chain is the 64-bit twin's chain with each level twice as
    /// long: plane 0's layers, then plane 1's, the second half-way into the
    /// level (Mesa's second_plane_offset), every level on 64 bytes.
    #[test]
    fn a_128_bit_level_holds_its_two_planes_half_and_half() {
        let t = GlesTextureBind {
            width: 16,
            height: 8,
            layers: 6,
            mip_levels: 5,
            format: crate::backend::GLES_TEXFMT_RGBA32F,
            ..GlesTextureBind::ZERO
        };
        let (off, total) = tiled_layout(16, 8, 6, 5, 16);
        for l in 0..5u32 {
            let (lw, lh) = level_dims(16, 8, l);
            let plane = (align4(lw) * align4(lh) * 8 * 6) as usize;
            assert_eq!(second_plane_offset(&t, l), plane, "level {l}");
            let end = if l < 4 { off[l as usize + 1] } else { total };
            assert_eq!(end - off[l as usize], 2 * plane, "level {l}: two planes and nothing else");
        }
        assert_eq!(copy_bpp(&t), 8, "the planes' texel");
    }

    #[test]
    #[ignore = "timing: cargo test --release -- --ignored --nocapture"]
    fn timing_of_a_256_square_layer() {
        let (lw, lh, bpp) = (256u32, 256u32, 4u32);
        let src = pattern((lw * lh * bpp) as usize);
        let mut dst = vec![0u8; src.len()];
        let n = 2000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            tile_layer_by_texel(std::hint::black_box(&src), &mut dst, (lw, lh), lw, lw * bpp, bpp);
            std::hint::black_box(dst.as_ptr());
        }
        let old = t.elapsed().as_secs_f64() * 1e3 / n as f64;
        let t = std::time::Instant::now();
        for _ in 0..n {
            // SAFETY: as in the test above.
            unsafe { tile_layer(std::hint::black_box(src.as_ptr()), dst.as_mut_ptr(), (lw, lh), lw, lw * bpp, bpp) };
            std::hint::black_box(dst.as_ptr());
        }
        let new = t.elapsed().as_secs_f64() * 1e3 / n as f64;
        println!("tile 256x256 RGBA8: per texel {old:.4} ms, per tile row {new:.4} ms");
    }

    /// Every `(register, value)` a LOAD_STATE of `words` writes, in order.
    fn writes(words: &[u32]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            assert_eq!(w & 0xf800_0000, GC_OP_LOAD_STATE, "word {i}: only LOAD_STATEs expected");
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                out.push((base + 4 * k as u32, words[i + 1 + k]));
            }
            i += 1 + count + if count & 1 == 0 { 1 } else { 0 };
        }
        out
    }

    /// What the resolve engine does with the registers `w` set when the
    /// kicker is written, for the one case `rs_blit` programs: A8R8G8B8 to
    /// A8R8G8B8, a linear source, a TILED destination (4x4 tiles row-major,
    /// texels row-major in a tile, a row of tiles RS_DEST_STRIDE / 4 * 4
    /// bytes, etnaviv_rs.c:76-78), no downsampling, no flip. `mem` maps a
    /// GPU address to a byte of one of the buffers.
    fn run_rs(w: &[(u32, u32)], src: &[u8], src_gpu: u32, dst: &mut [u8], dst_gpu: u32) {
        let reg = |r: u32| w.iter().rev().find(|(a, _)| *a == r).map(|(_, v)| *v).expect("register not written");
        let config = reg(GC_RS_CONFIG);
        let fmt = GC_RS_FORMAT_A8R8G8B8;
        assert_eq!(config, rs_source_format(fmt) | rs_dest_format(fmt) | GC_RS_DEST_TILED, "RS_CONFIG");
        assert_eq!(reg(GC_RS_CLEAR_CONTROL), 0, "a copy, not a fill");
        assert_eq!(reg(GC_RS_EXTRA_CONFIG), 0);
        assert_eq!((reg(rs_pipe_offset(0)), reg(rs_pipe_offset(1))), (0, 0));
        let ss = reg(GC_RS_SOURCE_STRIDE);
        let ds = reg(GC_RS_DEST_STRIDE);
        assert_eq!(ss & (GC_RS_SOURCE_STRIDE_TILING | GC_RS_SOURCE_STRIDE_SUPER_TILED_NEW), 0, "linear source");
        let win = reg(GC_RS_WINDOW_SIZE);
        let (ww, wh) = (win & 0xffff, win >> 16);
        assert_eq!(win, rs_window_width(ww) | rs_window_height(wh), "window encoding");
        assert!(ww.is_multiple_of(16) && wh.is_multiple_of(4), "{ww}x{wh} is no RS window");
        let s0 = (reg(rs_pipe_source_addr(0)) - src_gpu) as usize;
        let d0 = (reg(rs_pipe_dest_addr(0)) - dst_gpu) as usize;
        for y in 0..wh {
            for x in 0..ww {
                let from = s0 + (y * ss + x * 4) as usize;
                let to = d0 + ((y / 4) * ds + (x / 4) * 64 + ((y % 4) * 4 + x % 4) * 4) as usize;
                dst[to..to + 4].copy_from_slice(&src[from..from + 4]);
            }
        }
    }

    /// The RS words for a copy fill it with exactly what the CPU's `tile`
    /// writes, behind the flush and the stall, and the resolve engine is
    /// asked only where it fits.
    #[test]
    fn the_rs_copy_writes_what_the_cpu_tiling_writes() {
        let (src_gpu, dst_gpu) = (0x0010_0000u32, 0x0080_0000u32);
        for (w, h, stride) in [(16u32, 4u32, 16u32), (32, 8, 48), (256, 256, 256), (48, 12, 64)] {
            let t = GlesTextureBind {
                type_: GLES_TEXTYPE_2D,
                width: w,
                height: h,
                stride_texels: stride,
                layers: 1,
                mip_levels: 1,
                format: crate::backend::GLES_TEXFMT_RGBA8,
                base_gpu: src_gpu as u64,
                ..GlesTextureBind::ZERO
            };
            assert!(rs_fits(&t), "{w}x{h}");
            let src = pattern((stride * h * 4) as usize);
            let (_, total) = tiled_layout(w, h, 1, 1, 4);
            let mut want = vec![0u8; total];
            // SAFETY: `src` is the linear level, `want` the tiled layout.
            unsafe { tile(&t, src.as_ptr(), want.as_mut_ptr(), 4) };

            let mut buf = vec![0u32; 256];
            let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
            super::super::backend::emit_rs(&mut c, &rs_blit(&t, dst_gpu as u64));
            assert!(!c.overflow);
            let wr = writes(&buf[..c.used as usize]);
            assert_eq!(wr[0], (GC_GL_FLUSH_CACHE, GC_FLUSH_COLOR | GC_FLUSH_DEPTH), "the PE's caches flushed first");
            assert_eq!(wr[1], (GC_GL_SEMAPHORE_TOKEN, stall_token(GC_SYNC_RA, GC_SYNC_PE)), "then the PE drained");
            let kicks: Vec<usize> =
                wr.iter().enumerate().filter(|(_, (r, _))| *r == GC_RS_KICKER).map(|(i, _)| i).collect();
            assert_eq!(kicks.len(), 1, "one RS operation");
            assert!(wr.iter().position(|(r, _)| *r == GC_RS_CONFIG).unwrap() > 2, "the RS after the stall");

            let mut got = vec![0u8; total];
            run_rs(&wr[..kicks[0]], &src, src_gpu, &mut got, dst_gpu);
            assert_eq!(got, want, "{w}x{h}, row pitch {stride} texels");
        }
        let fits = |w, h, levels, format| {
            rs_fits(&GlesTextureBind {
                type_: GLES_TEXTYPE_2D,
                width: w,
                height: h,
                stride_texels: w,
                layers: 1,
                mip_levels: levels,
                format,
                ..GlesTextureBind::ZERO
            })
        };
        assert!(!fits(24, 8, 1, crate::backend::GLES_TEXFMT_RGBA8), "width not a multiple of 16");
        assert!(!fits(16, 6, 1, crate::backend::GLES_TEXFMT_RGBA8), "height not a multiple of 4");
        assert!(!fits(16, 16, 2, crate::backend::GLES_TEXFMT_RGBA8), "a chain");
        assert!(!fits(16, 16, 1, crate::backend::GLES_TEXFMT_RGBA16F), "64-bit texels");
    }

    #[test]
    fn a_16_cubes_levels_are_six_tile_padded_faces_each() {
        /* worked by hand: level l is six faces of align4(16 >> l)^2 texels,
         * 4 bytes each; 2x2 and 1x1 pad to a whole 4x4 tile */
        let (off, total) = tiled_layout(16, 16, 6, 5, 4);
        let face = [16 * 16 * 4, 8 * 8 * 4, 4 * 4 * 4, 4 * 4 * 4, 4 * 4 * 4];
        let mut at = 0;
        for (l, f) in face.iter().enumerate() {
            assert_eq!(off[l], at, "level {l}");
            at += 6 * f;
        }
        assert_eq!(total, at);
        assert_eq!(&off[..5], &[0, 6144, 7680, 8064, 8448]);
        assert!(off[..5].iter().all(|o| o % LEVEL_ALIGN == 0), "every level on a 64-byte boundary");
    }
}
