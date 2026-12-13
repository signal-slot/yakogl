// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2017 Broadcom
// SPDX-FileCopyrightText: 2012 Rob Clark
// SPDX-FileCopyrightText: 2022 Raspberry Pi Ltd
//
// The TFU job fields follow Mesa 26.2.1 src/gallium/drivers/v3d/v3dx_tfu.c
// (MIT, Copyright © 2022 Raspberry Pi Ltd), and `mesa_levels` transcribes
// `v3d_setup_slices` of v3d_resource.c in the same directory (MIT, Copyright
// © 2014-2017 Broadcom, Copyright (C) 2012 Rob Clark).
//! V3D 7.1 glGenerateMipmap plan through the TFU with IOC (pure, no `crate::`
//! imports so a test can include it with `#[path]`). It mirrors
//! `driver/src/v3d/v3d_tfu71.{h,c}` (Mesa 26.2.2 `v3dx_tfu.c`, 7.1 branch):
//! ONE job makes every level after the base (`NUMMM` = last - base, `DIMTW`),
//! so there is no split: the 4-bit field (bits 4..7) holds at most 15 and a
//! 16384 px side halves 14 times. A cube face or array layer is one job.
//!
//! Core-only (no allocator): a job's levels are a fixed [`Levels`] of at
//! most [`MAX_LEVELS`], and [`plan_first`] gives the first layer's job (the
//! others differ only in `layer`, [`Job::at_layer`]). [`plan`] gives
//! every layer's job in a fixed [`Jobs`] of at most [`MAX_LAYERS`].

/// `V3D_TFU71_MAX_DIM` (`v3d_tfu71.h`).
pub const MAX_DIM: u32 = 16384;
/// `V3D_TFU71_IOC_NUMMM_SHIFT` (`v3d_tfu71.h`).
pub const IOC_NUMMM_SHIFT: u32 = 4;
/// The NUMMM field is 4 bits wide (bits 4..7; FORMAT starts at bit 12).
pub const MAX_NUMMM: u32 = 15;

/// Texture data types `v3d_tfu71_supports(ttype, true)` accepts
/// (the `return true` group of v3d_tfu71.c).
pub const SUPPORTED_MIPMAP: &[u32] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 25];
/// Types accepted only for a plain copy (`return !for_mipmap`).
pub const SUPPORTED_COPY_ONLY: &[u32] = &[20, 29, 30, 31];

/// `v3d_tfu71_supports`.
pub fn supports(ttype: u32, for_mipmap: bool) -> bool {
    SUPPORTED_MIPMAP.contains(&ttype) || (!for_mipmap && SUPPORTED_COPY_ONLY.contains(&ttype))
}

/// Tiling of one side, Mesa's `enum v3d_tiling_mode` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tiling {
    Raster = 0,
    LinearTile,
    UbLinear1Column,
    UbLinear2Column,
    UifNoXor,
    UifXor,
}

/// Named refusals: what the TFU cannot do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `v3d_tfu71_supports(ttype, true)` is false.
    UnsupportedType,
    /// bytes per texel is not 1, 2, 4, 8 or 16.
    BadCpp,
    /// width or height is 0 or above 16384.
    Dimension,
    /// `last_level < base_level`, or more levels than the larger side halves
    /// to 1, or more than the 4-bit NUMMM field holds.
    LevelCount,
    /// nothing to generate (`last_level == base_level`).
    NoLevels,
    /// the destination is raster ("TFU requires UIF when generating mipmaps").
    RasterDestination,
    /// the source is not the base level's layout (another level, or a
    /// source tiling that differs from the destination's).
    SourceNotBase,
    /// more layers than a cube map's 6 faces ([`MAX_LAYERS`]).
    LayerCount,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::UnsupportedType => "v3d71 tfu: texture type not supported for mipmap generation",
            Refusal::BadCpp => "v3d71 tfu: bytes per texel must be 1, 2, 4, 8 or 16",
            Refusal::Dimension => "v3d71 tfu: base level side is 0 or above 16384",
            Refusal::LevelCount => "v3d71 tfu: level count not expressible by IOC NUMMM",
            Refusal::NoLevels => "v3d71 tfu: no level after the base to generate",
            Refusal::RasterDestination => "v3d71 tfu: mipmaps need a tiled (UIF) destination",
            Refusal::SourceNotBase => "v3d71 tfu: source must be the base level in the destination's layout",
            Refusal::LayerCount => "v3d71 tfu: more than 6 layers (a cube map's faces)",
        }
    }
}

/// One generated level of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub level: u32,
    pub width: u32,
    pub height: u32,
    /// Bytes of the level's slice (Mesa's `slice->size`, one layer).
    pub bytes: u64,
    /// Offset of the level in the buffer, layer 0 (Mesa's `slice->offset`
    /// after the 4 KiB shift): smaller levels sit BELOW the base level.
    pub offset: u64,
    /// The level's tiling by Mesa's `v3d_setup_slices` rules (not always UIF:
    /// small levels are LINEARTILE or UBLINEAR).
    pub tiling: Tiling,
}

/// Levels a job's [`Levels`] holds: NUMMM's 15 and level 0.
pub const MAX_LEVELS: usize = 16;

const NO_LEVEL: Level = Level { level: 0, width: 0, height: 0, bytes: 0, offset: 0, tiling: Tiling::LinearTile };

/// The levels a job writes, at most [`MAX_LEVELS`], read as a `[Level]`
/// (`len`, indexing, `iter`, `windows`).
#[derive(Clone, Copy)]
pub struct Levels {
    items: [Level; MAX_LEVELS],
    len: u8,
}

impl core::ops::Deref for Levels {
    type Target = [Level];
    fn deref(&self) -> &[Level] {
        &self.items[..self.len as usize]
    }
}

impl<'a> IntoIterator for &'a Levels {
    type Item = &'a Level;
    type IntoIter = core::slice::Iter<'a, Level>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl core::fmt::Debug for Levels {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(&**self, f)
    }
}

impl PartialEq for Levels {
    fn eq(&self, o: &Self) -> bool {
        **self == **o
    }
}

impl Eq for Levels {}

/// One TFU job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub in_level: u32,
    /// First level written (the one after `in_level`).
    pub out_level: u32,
    pub layer: u32,
    pub nummm: u32,
    /// The IOC bits this plan decides: DIMTW | NUMMM << 4.
    pub ioc_mm: u32,
    /// Offset of `in_level` in the buffer, layer 0 (the TFU's IIA/IOA point
    /// here; the hardware writes the smaller levels below it).
    pub base_offset: u64,
    pub levels: Levels,
}

impl Job {
    /// The same job for another layer (cube face or array layer).
    pub fn at_layer(&self, layer: u32) -> Job {
        Job { layer, ..self.clone() }
    }
}

/// Plan inputs.
#[derive(Clone, Copy, Debug)]
pub struct Args {
    /// The base level's size.
    pub width: u32,
    pub height: u32,
    pub base_level: u32,
    pub last_level: u32,
    /// The level the source image is (must equal `base_level`).
    pub src_level: u32,
    pub ttype: u32,
    pub cpp: u32,
    pub src_tiling: Tiling,
    pub dst_tiling: Tiling,
    /// Cube faces or array layers to generate (one job each), from `layer`.
    pub layer: u32,
    pub layer_count: u32,
}

fn utile_height(cpp: u32) -> Option<u32> {
    match cpp {
        1 => Some(8),
        2 | 4 => Some(4),
        8 | 16 => Some(2),
        _ => None,
    }
}

fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

/// Mesa's `v3d_get_ub_pad` (v3d_resource.c), 4 KiB pages, 8 banks.
fn ub_pad(uh: u32, height: u32) -> u32 {
    const PAGE_UB_ROWS: u32 = 4096 / 1024;
    const X15: u32 = (PAGE_UB_ROWS * 3) >> 1;
    const PC_ROWS: u32 = 4096 * 8 / 1024;
    let h_ub = height / (uh * 2);
    let in_pc = h_ub % PC_ROWS;
    if in_pc == 0 {
        0
    } else if in_pc < X15 {
        if h_ub < PC_ROWS {
            0
        } else {
            X15 - in_pc
        }
    } else if in_pc > PC_ROWS - X15 {
        PC_ROWS - in_pc
    } else {
        0
    }
}

/// The slices of `v3d_setup_slices` (Mesa 26.2.1 v3d_resource.c:583-736;
/// gallium's files are not vendored) for a single-sampled, uncompressed 2D
/// resource whose level 0 is `width` x `height`, levels `0..=last` laid out
/// from `last` down to 0 (level 0 last), then everything shifted so level 0
/// starts on 4 KiB (:738-754). Returns levels 1..=last and level 0's offset.
/// The pot padding of levels >= 2 follows level 1 (:597-607), so a chain
/// planned from a base above level 0 assumes `width`/`height` are level 0's.
/// `last` is at most [`MAX_NUMMM`] (the caller checked it), so the levels
/// fit [`MAX_LEVELS`].
fn mesa_levels(width: u32, height: u32, cpp: u32, last: u32) -> (Levels, u64) {
    let (uw, uh) = (
        if cpp <= 2 {
            8
        } else if cpp <= 8 {
            4
        } else {
            2
        },
        match cpp {
            1 => 8,
            2 | 4 => 4,
            _ => 2,
        },
    );
    let (bw, bh) = (uw * 2, uh * 2);
    let pot = |d: u32| 2 * (d >> 1).max(1).next_power_of_two();
    let (pw, ph) = (pot(width), pot(height));
    let last = last.min(MAX_LEVELS as u32 - 1);
    let mut slices = [(Tiling::LinearTile, 0u64, 0u64); MAX_LEVELS];
    let mut off = 0u64;
    for i in (0..=last).rev() {
        let (mut lw, mut lh) =
            if i < 2 { ((width >> i).max(1), (height >> i).max(1)) } else { ((pw >> i).max(1), (ph >> i).max(1)) };
        let t = if lw <= uw || lh <= uh {
            lw = align(lw, uw);
            lh = align(lh, uh);
            Tiling::LinearTile
        } else if lw <= bw {
            lw = align(lw, bw);
            lh = align(lh, bh);
            Tiling::UbLinear1Column
        } else if lw <= 2 * bw {
            lw = align(lw, 2 * bw);
            lh = align(lh, bh);
            Tiling::UbLinear2Column
        } else {
            lw = align(lw, 4 * bw);
            lh = align(lh, bh);
            lh += ub_pad(uh, lh) * bh;
            if (lh / bh) % 32 == 0 {
                Tiling::UifXor
            } else {
                Tiling::UifNoXor
            }
        };
        let size = u64::from(lh) * u64::from(lw * cpp);
        slices[i as usize] = (t, off, size);
        let mut total = size;
        // level 1 is page aligned when it could be UIF XOR (:707-716)
        if i == 1 && lw > 4 * bw && lh > (32 - 6) * bh {
            total = total.div_ceil(4096) * 4096;
        }
        off += total;
    }
    let shift = u64::from(align(slices[0].1 as u32, 4096)) - slices[0].1;
    let mut levels = Levels { items: [NO_LEVEL; MAX_LEVELS], len: last as u8 };
    for i in 1..=last {
        let (t, o, size) = slices[i as usize];
        levels.items[i as usize - 1] = Level {
            level: i,
            width: (width >> i).max(1),
            height: (height >> i).max(1),
            bytes: size,
            offset: o + shift,
            tiling: t,
        };
    }
    (levels, slices[0].1 + shift)
}

/// Jobs a plan has: one per layer, at least 1.
pub fn job_count(a: &Args) -> u32 {
    a.layer_count.max(1)
}

/// Layers a plan makes jobs for: a cube map's 6 faces (the 7.1 table has
/// no array textures, texture71's `Target`).
pub const MAX_LAYERS: u32 = 6;

const NO_JOB: Job = Job {
    in_level: 0,
    out_level: 0,
    layer: 0,
    nummm: 0,
    ioc_mm: 0,
    base_offset: 0,
    levels: Levels { items: [NO_LEVEL; MAX_LEVELS], len: 0 },
};

/// The jobs of a plan, at most [`MAX_LAYERS`], read as a `[Job]` (`len`,
/// indexing, `iter`); `remove` takes one out as `Vec::remove` does.
#[derive(Clone)]
pub struct Jobs {
    items: [Job; MAX_LAYERS as usize],
    len: u8,
}

impl Jobs {
    /// Removes and returns job `i`, shifting the later ones down.
    ///
    /// # Panics
    /// When `i` is not below `len()`, as `Vec::remove` does.
    pub fn remove(&mut self, i: usize) -> Job {
        let len = self.len as usize;
        assert!(i < len, "removal index (is {i}) should be < len (is {len})");
        self.items[i..len].rotate_left(1);
        self.len -= 1;
        core::mem::replace(&mut self.items[len - 1], NO_JOB)
    }
}

impl core::ops::Deref for Jobs {
    type Target = [Job];
    fn deref(&self) -> &[Job] {
        &self.items[..self.len as usize]
    }
}

impl<'a> IntoIterator for &'a Jobs {
    type Item = &'a Job;
    type IntoIter = core::slice::Iter<'a, Job>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl core::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(&**self, f)
    }
}

impl PartialEq for Jobs {
    fn eq(&self, o: &Self) -> bool {
        **self == **o
    }
}

impl Eq for Jobs {}

/// Plan the jobs: `layer_count` jobs (at least 1, at most [`MAX_LAYERS`]),
/// each generating levels `base_level+1 ..= last_level` from `base_level`.
/// The product path takes [`plan_first`] and [`Job::at_layer`] instead, so
/// it holds one job at a time.
pub fn plan(a: &Args) -> Result<Jobs, Refusal> {
    let first = plan_first(a)?;
    let n = job_count(a);
    let mut jobs = Jobs { items: [NO_JOB; MAX_LAYERS as usize], len: n as u8 };
    for k in 0..n {
        jobs.items[k as usize] = first.at_layer(a.layer + k);
    }
    Ok(jobs)
}

/// The first job of the plan (layer `a.layer`); job `k` of
/// [`job_count`] is `at_layer(a.layer + k)`.
pub fn plan_first(a: &Args) -> Result<Job, Refusal> {
    utile_height(a.cpp).ok_or(Refusal::BadCpp)?;
    if a.width == 0 || a.height == 0 || a.width > MAX_DIM || a.height > MAX_DIM {
        return Err(Refusal::Dimension);
    }
    if !supports(a.ttype, true) {
        return Err(Refusal::UnsupportedType);
    }
    if a.last_level < a.base_level {
        return Err(Refusal::LevelCount);
    }
    let nummm = a.last_level - a.base_level;
    if nummm == 0 {
        return Err(Refusal::NoLevels);
    }
    let mut m = a.width.max(a.height);
    let mut halvings = 0;
    while m > 1 {
        m >>= 1;
        halvings += 1;
    }
    if nummm > halvings || nummm > MAX_NUMMM {
        return Err(Refusal::LevelCount);
    }
    if a.dst_tiling == Tiling::Raster {
        return Err(Refusal::RasterDestination);
    }
    if a.src_level != a.base_level || a.src_tiling != a.dst_tiling {
        return Err(Refusal::SourceNotBase);
    }
    if a.layer_count > MAX_LAYERS {
        return Err(Refusal::LayerCount);
    }
    let (levels, base_offset) = mesa_levels(a.width, a.height, a.cpp, nummm);
    Ok(Job {
        in_level: a.base_level,
        out_level: a.base_level + 1,
        layer: a.layer,
        nummm,
        ioc_mm: 1 | nummm << IOC_NUMMM_SHIFT,
        base_offset,
        levels,
    })
}
