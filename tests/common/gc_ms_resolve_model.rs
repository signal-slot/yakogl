// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A software model of one GC7000UL resolve engine (RS) job: it takes the
//! register words of `vivante::ms_colour::resolve_words` and a piece of GPU
//! memory, and does what the words say, averaging included (issue #24).
//!
//! Everything it knows comes from Mesa 26.2.1's etnaviv, not from
//! `ms_colour.rs` or `vivante::layout`, so that a word those get wrong gives
//! wrong pixels here. `state_3d.xml.h` is `src/etnaviv/hw/`, the `.c` files
//! are `src/gallium/drivers/etnaviv/`:
//!
//! | field | source |
//! |---|---|
//! | `RS_CONFIG` formats, `DOWNSAMPLE_X/Y`, `SOURCE_TILED`, `DEST_TILED` | state_3d.xml.h:1351-1360; `RS_FORMAT_A8R8G8B8` :82 |
//! | `RS_SOURCE_STRIDE`, `RS_DEST_STRIDE`: bits 17:0, `SUPER_TILED_NEW`, `TILING` | state_3d.xml.h:1367-1375, :1380-1385 |
//! | a tiled side's stride is four times the row's bytes | `etna_compile_rs_state`, etnaviv_rs.c:76-78 |
//! | TILED is the config bit alone, SUPER_TILED the config bit and both stride bits | the same function, `src_tiled` / `src_super` |
//! | `RS_WINDOW_SIZE`: width 15:0, height 31:16 | state_3d.xml.h:1388-1393 |
//! | the window counts source samples; 16 x 4 pixels granularity | `etna_try_rs_blit`, "converted to source samples here"; etnaviv_internal.h:55-57 |
//! | where a tile and a super-tile start | `etna_compute_tileoffset`, etnaviv_rs.c:626-652 |
//! | the pixels of a 4x4 tile | `DO_TILE`, etnaviv_tiling.c:36-50 |
//! | the tiles of a super-tile | `DRM_FORMAT_MOD_VIVANTE_SUPER_TILED`, drm_fourcc.h ([`SuperOrder`]) |
//!
//! Not from Mesa, which does not say: how the average is rounded. The model
//! rounds to nearest; a test that wants no opinion on it uses samples whose
//! sum is a multiple of four.
//!
//! Words it has no meaning for (`SWAP_RB`, `FLIP`, `MULTI`, `TS_MODE`, other
//! formats, undefined bits) are an error, not a guess.

use yakogl::vivante::ms_colour::ResolveWords;

const CONFIG_SOURCE_FORMAT: u32 = 0x0000_001f;
const CONFIG_DOWNSAMPLE_X: u32 = 0x0000_0020;
const CONFIG_DOWNSAMPLE_Y: u32 = 0x0000_0040;
const CONFIG_SOURCE_TILED: u32 = 0x0000_0080;
const CONFIG_DEST_FORMAT: u32 = 0x0000_1f00;
const CONFIG_DEST_FORMAT_SHIFT: u32 = 8;
const CONFIG_DEST_TILED: u32 = 0x0000_4000;
const CONFIG_KNOWN: u32 = CONFIG_SOURCE_FORMAT
    | CONFIG_DOWNSAMPLE_X
    | CONFIG_DOWNSAMPLE_Y
    | CONFIG_SOURCE_TILED
    | CONFIG_DEST_FORMAT
    | CONFIG_DEST_TILED;
const FORMAT_A8R8G8B8: u32 = 0x06;

const STRIDE_STRIDE: u32 = 0x0003_ffff;
const STRIDE_SUPER_TILED_NEW: u32 = 0x0800_0000;
const STRIDE_TILING: u32 = 0x8000_0000;

/// Bytes of an A8R8G8B8 pixel, the one format modelled.
const BPP: usize = 4;

/// The order of the 4x4 tiles inside a 64x64 super-tile. Which one the
/// GC7000UL uses for colour is not measured; a resolve that starts at a
/// super-tile's corner must be right in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuperOrder {
    /// drm_fourcc.h: 8x4 groups of 2x4 tiles, all row-major.
    Drm,
    /// The bits of the tile's column and row alternate, column first.
    Interleaved,
}

/// The place (0..4096) of pixel (x, y), both below 64, in its super-tile.
pub fn super_index(order: SuperOrder, x: usize, y: usize) -> usize {
    let (tx, ty) = (x / 4, y / 4);
    let tile = match order {
        SuperOrder::Drm => {
            let group = (ty / 4) * 8 + tx / 2;
            group * 8 + (ty % 4) * 2 + tx % 2
        }
        SuperOrder::Interleaved => {
            (0..4).map(|b| ((tx >> b) & 1) << (2 * b) | ((ty >> b) & 1) << (2 * b + 1)).sum::<usize>()
        }
    };
    tile * 16 + (y % 4) * 4 + x % 4
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tiling {
    Linear,
    Tiled,
    SuperTiled,
}

/// One side of the job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// The GPU address the window's first pixel is at.
    pub gpu: u32,
    pub tiling: Tiling,
    /// Bytes of one padded row of pixels.
    pub pitch: usize,
}

impl Side {
    fn decode(gpu: u32, config_tiled: bool, stride: u32) -> Result<Side, String> {
        if stride & !(STRIDE_STRIDE | STRIDE_SUPER_TILED_NEW | STRIDE_TILING) != 0 {
            return Err(format!("stride {stride:#010x}: a bit that is not modelled"));
        }
        let (tiling, new) = (stride & STRIDE_TILING != 0, stride & STRIDE_SUPER_TILED_NEW != 0);
        let field = (stride & STRIDE_STRIDE) as usize;
        let (tiling, pitch) = match (config_tiled, tiling, new) {
            (false, false, false) => (Tiling::Linear, field),
            (true, false, false) => (Tiling::Tiled, field / 4),
            (true, true, true) => (Tiling::SuperTiled, field / 4),
            _ => return Err(format!("stride {stride:#010x}: no tiling Mesa writes (config bit {config_tiled})")),
        };
        /* whole tiles in a row; 16 pixels is the least padding of a level */
        let row = BPP * if tiling == Tiling::SuperTiled { 64 } else { 16 };
        if pitch == 0 || !pitch.is_multiple_of(row) {
            return Err(format!("stride {stride:#010x}: a row of {pitch} bytes"));
        }
        /* a window starts on 16 x 4 pixels at least */
        if !gpu.is_multiple_of(64) {
            return Err(format!("address {gpu:#010x} is not on a tile"));
        }
        Ok(Side { gpu, tiling, pitch })
    }

    /// The GPU address of pixel (x, y) of the window.
    fn at(&self, order: SuperOrder, x: usize, y: usize) -> usize {
        let offset = match self.tiling {
            Tiling::Linear => y * self.pitch + x * BPP,
            Tiling::Tiled => (y & !3) * self.pitch + BPP * (((x & !3) << 2) + (y & 3) * 4 + (x & 3)),
            Tiling::SuperTiled => {
                (y & !63) * self.pitch + BPP * (((x & !63) << 6) + super_index(order, x & 63, y & 63))
            }
        };
        self.gpu as usize + offset
    }
}

/// What the words of a resolve say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub source: Side,
    pub dest: Side,
    /// Source samples averaged into one pixel, on each axis: 1 or 2.
    pub scale: (usize, usize),
    /// The pixels written, on each axis.
    pub pixels: (usize, usize),
}

/// Decode the register values. An error when the hardware would not do them
/// or the model has no meaning for them.
pub fn decode(w: &ResolveWords) -> Result<Job, String> {
    let config = w.config;
    let formats = (config & CONFIG_SOURCE_FORMAT, (config & CONFIG_DEST_FORMAT) >> CONFIG_DEST_FORMAT_SHIFT);
    if config & !CONFIG_KNOWN != 0 || formats != (FORMAT_A8R8G8B8, FORMAT_A8R8G8B8) {
        return Err(format!("config {config:#010x} is not modelled"));
    }
    let scale =
        (if config & CONFIG_DOWNSAMPLE_X != 0 { 2 } else { 1 }, if config & CONFIG_DOWNSAMPLE_Y != 0 { 2 } else { 1 });
    let samples = ((w.window & 0xffff) as usize, (w.window >> 16) as usize);
    if samples.0 == 0
        || samples.1 == 0
        || !samples.0.is_multiple_of(16 * scale.0)
        || !samples.1.is_multiple_of(4 * scale.1)
    {
        return Err(format!("window {:#010x} is not a multiple of 16 x 4 pixels", w.window));
    }
    Ok(Job {
        source: Side::decode(w.src, config & CONFIG_SOURCE_TILED != 0, w.src_stride)?,
        dest: Side::decode(w.dst, config & CONFIG_DEST_TILED != 0, w.dst_stride)?,
        scale,
        pixels: (samples.0 / scale.0, samples.1 / scale.1),
    })
}

/// Do the job on `mem`, the GPU memory from address `base` on. An error, and
/// perhaps half a picture, when it reaches outside `mem`.
pub fn run(w: &ResolveWords, order: SuperOrder, base: u32, mem: &mut [u8]) -> Result<(), String> {
    let job = decode(w)?;
    let index = |gpu: usize| {
        gpu.checked_sub(base as usize)
            .filter(|i| i + BPP <= mem.len())
            .ok_or_else(|| format!("address {gpu:#x} is outside the memory: {job:x?}"))
    };
    let (kx, ky) = job.scale;
    let mut writes = Vec::with_capacity(job.pixels.0 * job.pixels.1);
    for y in 0..job.pixels.1 {
        for x in 0..job.pixels.0 {
            let mut sum = [0u32; BPP];
            for sample in 0..kx * ky {
                let i = index(job.source.at(order, x * kx + sample % kx, y * ky + sample / kx))?;
                for (s, b) in sum.iter_mut().zip(&mem[i..i + BPP]) {
                    *s += u32::from(*b);
                }
            }
            let n = (kx * ky) as u32;
            writes.push((index(job.dest.at(order, x, y))?, sum.map(|s| ((s + n / 2) / n) as u8)));
        }
    }
    for (i, pixel) in writes {
        mem[i..i + BPP].copy_from_slice(&pixel);
    }
    Ok(())
}
