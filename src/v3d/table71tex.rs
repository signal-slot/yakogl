// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The texture half of the V3D 7.1 table (`src/v3d/table71.rs`; P10 of
//! docs/notes/pre-study-rpi5.md, docs/notes/v3d71-gl-table.md section 3):
//! the tiled copies the TMU samples, and `glGenerateMipmap` through the
//! 7.1 TFU.
//!
//! # Tiled copies
//!
//! The GL core keeps every texture raster in its own storage
//! (`GlesTextureBind::base_gpu`, its CPU view `cpu`, the levels at
//! `texture::gl_level_layered`'s offsets). The 7.1 TMU samples the layout
//! Mesa's `v3d_setup_slices` gives (`texture71::layout`: level 0 last and on
//! 4 KiB, UIF, UB-linear or LT per level), so a sampled texture is copied
//! into memory of the table's own, tiled level by level with Mesa's
//! `v3d_store_tiled_image` (broadcom/common/v3d_tiling.c, compiled by
//! driver/src/v3d/v3d_tiling_mesa.c), as the 4.2 table does (`Tiled`). A
//! copy is kept across draws and jobs under its key: the storage, size,
//! levels, layers, type and texel class, the texels' write stamp
//! (`content_gen`) and the render-into stamp (`target_kick`). An unstamped
//! binding (`content_gen` 0, an EGLImage) is copied for the one draw.
//!
//! A copy starts on a 4 KiB page of the V3D's address space
//! ([`COPY_PAGE`]). The texture record itself takes any 64-byte aligned
//! base (v3d_packet.xml, `Texture Shader State` for 7.1: `Texture base
//! pointer` is a 32-bit address whose bits 0..5 carry flags;
//! `texstate71::Refusal::BaseNotAligned`). The page is the layout's:
//! `v3d_setup_slices` puts level 0 on a 4 KiB offset and page-aligns level
//! 1's size (`texture71::layout`, `page_align_offset` and
//! `UIFCFG_PAGE_SIZE`) for buffers that always start on a page, the only
//! placement Mesa's records and the board's passes describe. So the copy's
//! allocation is asked for in whole pages ([`copy_bytes`]): the Zephyr OSAL
//! (`z_gpu_alloc`, src/osal/zephyr_v3d71.c) starts a request of a page or
//! more on a page and a smaller one on any 256-byte granule, which refused
//! every texture smaller than a page (a 2x2 texture, a 4x4 cube map) with
//! [`REF_ADDRESS`].
//!
//! At most [`MAX_COPIES`] copies are live. When a draw needs one more, the
//! least recently used live copy that this draw has not bound already is
//! **marked dead, not freed**: a draw queued earlier, or the job in flight,
//! may still sample it. Dead copies are freed by [`Textures::free_dead`],
//! which the table calls only when its queue is empty and no job is in
//! flight (the start of a new queue, `glFinish`, `glGenerateMipmap`). So a
//! copy is never freed while a draw that names its address can still run.
//!
//! # Superseded copies
//!
//! The stamps of a storage only move forward: a write into its texels moves
//! `content_gen`, a render into it moves `target_kick`. So when a new copy
//! of a storage is made, every older live copy of the same storage (the
//! same key but for the stamps, `Key::same_storage`) can never be looked up
//! again, and is marked dead at once, freed by the next
//! [`Textures::free_dead`]. glmark2's `desktop` renders its screen-sized
//! window textures every frame and samples them: when these copies stayed
//! live until the least-recently-used eviction at [`MAX_COPIES`], dozens of
//! 1.9 MB copies no draw could name held the Pi 5's GPU memory, and its
//! next scene's copies were refused as [`REF_MEMORY`]
//! (tools/cts/log/2026-12-23-pi5-glmark2-0e958d2a, entry 16). A GPU chain
//! of the storage is not dropped this way: it passes to the new copy
//! (section "Mip chains").
//!
//! # Mip chains (P10, `IOC`)
//!
//! `glGenerateMipmap` on a 2D or cube RGBA8 texture (the GL core's offer,
//! `YakoglBackend::generate_mipmap`) makes a copy of level 0 with room for
//! the chain and has the TFU write levels 1.. into it, a cube one job a
//! face at the face's `layer_stride` offset: `mip71::plan`'s
//! `V3dTfu71Args`, packed by `v3d_tfu71_pack` (driver/src/v3d/v3d_tfu71.c,
//! the `IOC` word Mesa's 7.1 `gl_mipgen` job has) and run by the OSAL's
//! `osal_v3d71_tfu` (src/osal/zephyr_v3d71.h), which waits for it. The
//! answer is 1 (`MipChain::Whole`): the chain is the copy's until the GL
//! core asks for it back (`return_mipmap_chain`), and a copy holding it
//! (`chain`) passes it to the next copy of the same storage (a render into
//! level 0 moves `target_kick`, GL keeps levels 1..). A chain copy that has
//! to go is written back into the storage first. A refusal or a failed job
//! answers 0: the GL core filters on the CPU.
//!
//! # The incomplete texture
//!
//! A binding the GL core marks incomplete samples (0, 0, 0, 1) (GL ES 2.0
//! 3.7.10): the table binds a 1x1 black stand-in of its own (a cube map's
//! six faces for a cube binding), copied once and kept.
//!
//! # Rendered depth, sampled in place
//!
//! A depth texture whose rendered depth the GL core left in the table's
//! hands (`GlesTextureBind::depth_id`, after `table71::depth_sampled`
//! answered yes) has no copy: [`bind_depth`] points the texture record at
//! the D24S8 image the jobs stored ([`DepthImage71`]). What the record says
//! about it, from Mesa 26.2.1:
//!
//! * the type is DEPTH24_X8 (v3dx_format_table.c:149-150, S8_UINT_Z24_UNORM
//!   and X8Z24_UNORM; v3d_packet.xml:357 "X low, D high"): bits 31..8 of
//!   each word, the bits `depth_resolve` converts, the stencil byte unread.
//!   Its return size is 32, as R32F's (:91), so the program compiled for
//!   the R32F binding reads it as it is;
//! * a depth type is what the sampler record's Depth Compare Function works
//!   on; with the compare off the function is NEVER and a plain look-up
//!   returns the depth (v3dx_state.c, create_sampler_state);
//! * level 0 is strictly UIF whatever its size, with XOR off and UB_PAD the
//!   image's own (v3d_packet.xml:1665-1668): the image is not
//!   `v3d_setup_slices`'s layout, which is LT or UB-linear for a small
//!   size, and padded or XORed for some heights. Mesa sets the same three
//!   fields from the resource, so that a small UIF image is read as UIF
//!   (v3dx_state.c, v3d_setup_texture_shader_state);
//! * the swizzle stays the R32F binding's, so a program reads the same four
//!   components from either ((d, d, d, 1) in ES 2.0, (d, 0, 0, 1) in 3.0).
//!
//! # No allocator
//!
//! The module uses no `alloc` (the product library is `no_std`, src/lib.rs):
//! the copies are kept in [`SLOTS`] fixed slots, live and dead together, and
//! a refusal's reason is `admit71::reason`'s. A new copy when every slot
//! holds one (dead copies wait for [`Textures::free_dead`]) is refused as
//! [`REF_MEMORY`], as a failed allocation is.

use core::ffi::{c_int, c_void};

use crate::backend::{gles_texfmt_bytes, GlesTextureBind, GLES_TEXFMT_R32F, GLES_TEXTYPE_CUBE};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::v3d::admit71::reason;
use crate::v3d::ffi71::{self, V3dTfu71Job};
use crate::v3d::fill71::Refusal;
use crate::v3d::texture::{gl_level_layered, layers as gl_layers};
use crate::v3d::texture71::{self, Layout};
use crate::v3d::{format71, mip71, table71, texfill71, texglue71};

/// Live copies kept at once (the 4.2 table keeps its tiled copies by a
/// byte budget; 64 covers glmark2's scenes and gl_test's texture cases).
pub const MAX_COPIES: usize = 64;
/// Copies kept at once, live and dead: [`MAX_COPIES`] live ones, and room for
/// those one queue of [`table71::QUEUE_CAP`] draws leaves dead until
/// [`Textures::free_dead`] runs at the start of the next queue.
pub const SLOTS: usize = MAX_COPIES + table71::QUEUE_CAP;
/// How long one TFU job may take (the OSAL's own bound is 4 s).
pub const TFU_TIMEOUT_US: u32 = 1_000_000;

/// This module's refusals (module `table71tex`).
pub const TABLE71TEX_REFUSALS: [&str; 6] = [REF_NO_CPU, REF_MEMORY, REF_ADDRESS, REF_CPP, REF_DEPTH_ID, REF_STORAGE];

pub const REF_NO_CPU: &str = "V3D 7.1: a sampled texture has no CPU view of its texels to copy";
pub const REF_MEMORY: &str = "V3D 7.1: out of GPU memory for a texture's tiled copy";
pub const REF_ADDRESS: &str =
    "V3D 7.1: a texture's tiled copy is not 4 KiB aligned inside the V3D's 32-bit address space";
pub const REF_CPP: &str = "V3D 7.1: a texture's storage texel size is not the TMU format's";
/// A binding names rendered depth (`depth_id`) the table has no stored image
/// of at the texture's size. The GL core left the texels stale on the
/// table's own answer, so a copy of them would be the wrong picture.
pub const REF_DEPTH_ID: &str =
    "V3D 7.1: the depth buffer a depth texture was to be sampled from holds no stored depth of the texture's size";
pub const REF_STORAGE: &str = "V3D 7.1: a texture's storage rows are not at the pitch the copy reads them at";

fn refuse(why: &str) -> Refusal {
    Refusal { module: "table71tex", reason: reason(format_args!("{why}")) }
}

fn glue_refusal(r: texglue71::Refusal) -> Refusal {
    Refusal { module: "texglue71", reason: reason(format_args!("{r}")) }
}

/// Why `glGenerateMipmap` is left to the CPU (logged by
/// [`Textures::generate`]).
#[derive(Debug)]
enum NoChain {
    /// a named refusal of this module, or a plain reason
    Named(&'static str),
    /// a cube binding that is not six square faces
    CubeShape {
        width: u32,
        height: u32,
        layers: u16,
    },
    Glue(texglue71::Refusal),
    Mip(mip71::Refusal),
    Compose(texture71::Refusal),
    /// the copy of level 0 was refused (its reason)
    Copy(Refusal),
    /// the TFU job failed: the OSAL's answer and `TFU_CS` after it
    Tfu {
        rc: i32,
        cs: u32,
    },
}

impl core::fmt::Display for NoChain {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            NoChain::Named(why) => f.write_str(why),
            NoChain::CubeShape { width, height, layers } => {
                write!(f, "a cube map's bind is {}x{} with {} layers, not six square faces", width, height, layers)
            }
            NoChain::Glue(r) => write!(f, "{r}"),
            NoChain::Mip(r) => write!(f, "{r}"),
            NoChain::Compose(r) => write!(f, "{r}"),
            NoChain::Copy(r) => write!(f, "{}", r.reason),
            NoChain::Tfu { rc, cs } => write!(f, "the TFU job failed ({rc}, TFU_CS {:#x})", cs),
        }
    }
}

/// `struct pipe_box` (Mesa util/box.h).
#[repr(C)]
struct PipeExtent {
    x: i32,
    width: i32,
    y: i32,
    height: i32,
    z: i16,
    depth: i16,
}

/// `struct osal_v3d71_tfu_status` (src/osal/zephyr_v3d71.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct OsalV3d71TfuStatus {
    pub cs_before: u32,
    pub cs_after: u32,
    pub hub_int_sts: u32,
    pub su: u32,
    pub us: u32,
}

extern "C" {
    /// Mesa's v3d_tiling.h: tile the `box` of raster rows at `src` into the
    /// level at `dst` (`tiling` is `enum v3d_tiling_mode`, `image_h` the
    /// level's padded height).
    fn v3d_store_tiled_image(
        dst: *mut c_void,
        dst_stride: u32,
        src: *mut c_void,
        src_stride: u32,
        tiling: c_int,
        cpp: c_int,
        image_h: u32,
        b: *const PipeExtent,
    );
    /// The same box back out into raster rows.
    fn v3d_load_tiled_image(
        dst: *mut c_void,
        dst_stride: u32,
        src: *mut c_void,
        src_stride: u32,
        tiling: c_int,
        cpp: c_int,
        image_h: u32,
        b: *const PipeExtent,
    );
    /// src/osal/zephyr_v3d71.h: run one 7.1 TFU job and wait for it.
    fn osal_v3d71_tfu(j: *const V3dTfu71Job, timeout_us: u32, st: *mut OsalV3d71TfuStatus) -> i32;
}

/// What identifies the bytes of a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    base_gpu: u64,
    width: u32,
    height: u32,
    levels: u32,
    layers: u32,
    type_: u8,
    format: u8,
    content_gen: u32,
    target_kick: u32,
    /// the table's black stand-in (`base_gpu` 0)
    stand_in: bool,
}

/// Does the GL core say DECODE for the texture bound on `b`'s unit
/// (GL_TEXTURE_SRGB_DECODE_EXT, the bound sampler's value first)? True (the
/// default) when there is no context, no such texture, or the extension is
/// not exposed. Only 2D and cube bindings are read; Mesa's rule is
/// st_sampler_view.c:359-361 (`util_format_linear` for SKIP_DECODE).
fn bound_srgb_decode(b: &GlesTextureBind) -> bool {
    use crate::gl::consts::{GL_SKIP_DECODE_EXT, GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP};
    let Some(c) = crate::gl::context::current() else { return true };
    let unit = usize::from(b.unit);
    let (name, target) = if b.type_ == GLES_TEXTYPE_CUBE {
        (c.bound_texture_cube.get(unit).copied(), GL_TEXTURE_CUBE_MAP)
    } else {
        (c.bound_texture_2d.get(unit).copied(), GL_TEXTURE_2D)
    };
    let Some(name) = name else { return true };
    let ti =
        if name == 0 { crate::gl::texture::default_slot(target) } else { c.texture_ref(name).map(|_| name as usize) };
    let Some(ti) = ti else { return true };
    let t = &c.objs_ref().textures[ti];
    if !t.used {
        return true;
    }
    crate::gl::texture::srgb_decode_for_unit(c, unit, t, ti) != GL_SKIP_DECODE_EXT
}

impl Key {
    /// The storage a chain belongs to: the key without the stamps.
    fn same_storage(&self, o: &Key) -> bool {
        !self.stand_in
            && !o.stand_in
            && (self.base_gpu, self.width, self.height, self.levels, self.layers, self.type_, self.format)
                == (o.base_gpu, o.width, o.height, o.levels, o.layers, o.type_, o.format)
    }
}

struct Copy71 {
    key: Key,
    mem: OsalGpuMem,
    gpu: u32,
    layout: Layout,
    /// The GL core's storage it was copied from (its CPU view), for a chain
    /// written back.
    src: *mut u8,
    last_use: u32,
    /// Levels 1.. are the TFU's chain, not the storage's (module docs).
    chain: bool,
    /// Replaced or evicted; freed by [`Textures::free_dead`].
    dead: bool,
}

/// One sampled unit, bound: the copy it samples and the two records' values.
#[derive(Clone, Debug)]
pub struct Bound71 {
    pub copy: usize,
    /// The copy's GPU address (the record's buffer).
    pub gpu: u32,
    pub filled: texfill71::Filled71,
}

/// A kept D24S8 image a depth texture is sampled from (module docs,
/// "Rendered depth, sampled in place"): one level, UIF without XOR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthImage71 {
    pub address: u32,
    pub bytes: u32,
    /// UIF block rows past the texture's own height (`Level 0 UB_PAD`).
    pub ub_pad: u32,
}

/// What a copy is, for a test (`table71::texture_copies`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyInfo {
    pub gpu: u32,
    /// The layout's bytes (the allocation is [`copy_bytes`] of them).
    pub bytes: usize,
    pub base_gpu: u64,
    pub chain: bool,
    pub dead: bool,
}

/// The copies in [`SLOTS`] fixed slots, in the order they were made: the
/// first `len` slots hold one each. An index stays a copy's until
/// [`Copies::retain_live`] closes the gaps.
struct Copies {
    slots: [Option<Copy71>; SLOTS],
    len: usize,
}

impl Copies {
    const NEW: Copies = Copies { slots: [const { None }; SLOTS], len: 0 };

    fn iter(&self) -> core::iter::Flatten<core::slice::Iter<'_, Option<Copy71>>> {
        self.slots[..self.len].iter().flatten()
    }

    fn iter_mut(&mut self) -> core::iter::Flatten<core::slice::IterMut<'_, Option<Copy71>>> {
        self.slots[..self.len].iter_mut().flatten()
    }

    fn len(&self) -> usize {
        self.len
    }

    fn is_full(&self) -> bool {
        self.len == SLOTS
    }

    /// Append `c` (the caller checked [`Copies::is_full`]).
    fn push(&mut self, c: Copy71) {
        self.slots[self.len] = Some(c);
        self.len += 1;
    }

    /// Drop the dead copies, the live ones keeping their order.
    fn retain_live(&mut self) {
        let mut kept = 0;
        for i in 0..self.len {
            match self.slots[i].take() {
                Some(c) if !c.dead => {
                    self.slots[kept] = Some(c);
                    kept += 1;
                }
                _ => {}
            }
        }
        self.len = kept;
    }

    fn clear(&mut self) {
        for s in &mut self.slots[..self.len] {
            *s = None;
        }
        self.len = 0;
    }
}

impl core::ops::Index<usize> for Copies {
    type Output = Copy71;
    fn index(&self, i: usize) -> &Copy71 {
        match &self.slots[..self.len][i] {
            Some(c) => c,
            None => unreachable!("the first `len` slots hold a copy each"),
        }
    }
}

impl core::ops::IndexMut<usize> for Copies {
    fn index_mut(&mut self, i: usize) -> &mut Copy71 {
        match &mut self.slots[..self.len][i] {
            Some(c) => c,
            None => unreachable!("the first `len` slots hold a copy each"),
        }
    }
}

/// The table's copies.
pub struct Textures {
    copies: Copies,
    clock: u32,
    /// TFU jobs run and failed since init.
    pub tfu_jobs: u32,
    pub tfu_failed: u32,
}

/// The 1x1 black (0, 0, 0, 1) RGBA8 texels of the stand-in, six faces, in
/// the GL core's storage that [`move_level`] reads them from: a row is a
/// whole pixel pair (`tex_pitch(1)` = 2 texels), so face `f` starts at byte
/// `8 * f` (`gl_level_layered(1, 1, 6, 4, 0)`). Six faces of 2 texels, not
/// six texels: with 6 texels faces 3..5 (-Y, +Z, -Z) were read
/// from the bytes after the array, and an incomplete cube sampled them
/// instead of (0, 0, 0, 1) (docs/notes/v3d71-texture-state.md).
static BLACK: [[u8; 4]; BLACK_TEXELS] = [[0, 0, 0, 255]; BLACK_TEXELS];
/// Six layers of one row of `tex_pitch(1)` texels.
const BLACK_TEXELS: usize = 6 * crate::gl::context::tex_pitch(1) as usize;

/// The page a tiled copy starts on (module docs, "Tiled copies").
pub const COPY_PAGE: u32 = 4096;

/// The bytes asked of the OSAL for a copy whose layout is `layout_size`
/// bytes: whole pages, so that the copy starts on one (module docs).
pub const fn copy_bytes(layout_size: u32) -> usize {
    (layout_size as usize).next_multiple_of(COPY_PAGE as usize)
}

fn gpu32(m: &OsalGpuMem) -> Option<u32> {
    u32::try_from(m.gpu).ok().filter(|&a| a != 0 && a.is_multiple_of(COPY_PAGE))
}

/// The levels a binding's copy holds: the chain when the min filter uses
/// mipmaps, else up to the base level.
fn levels_of(b: &GlesTextureBind) -> u32 {
    let stored = u32::from(b.mip_levels).max(1);
    if b.mip_filter != 0 {
        stored
    } else {
        (u32::from(b.base_level) + 1).min(stored)
    }
}

/// Is `b` sampled from rendered depth the table keeps, and not from its
/// texels? An incomplete texture samples the stand-in all the same.
pub fn samples_depth_image(b: &GlesTextureBind) -> bool {
    b.depth_id != 0 && b.incomplete == 0
}

/// The sampler half of a binding.
fn gl_sampler(b: &GlesTextureBind) -> texglue71::GlSampler71 {
    texglue71::GlSampler71 {
        wrap_s: b.wrap_s,
        wrap_t: b.wrap_t,
        wrap_r: b.wrap_r,
        compare_op: b.compare_op,
        /* GL_TEXTURE_CUBE_MAP_SEAMLESS is ES 3.0's, always on there; an
         * ES 2.0 cube keeps GL's wraps for the program's keyed face
         * look-up (sampler71's module docs) */
        seamless: !crate::REPORT_ES2,
        ..texglue71::GlSampler71::filters(b.linear_filter != 0, b.min_linear != 0, b.mip_filter)
    }
}

/// The texture half of a complete binding, its image not placed yet.
fn gl_texture(b: &GlesTextureBind) -> texglue71::GlTexBind71 {
    texglue71::GlTexBind71 {
        unit: u32::from(b.unit),
        tex_type: b.type_,
        texfmt: b.format,
        layers: gl_layers(b),
        width: b.width,
        height: b.height,
        levels: levels_of(b),
        base_level: u32::from(b.base_level),
        max_level: texture71::GL_MAX_LEVEL_DEFAULT,
        swizzle: b.swizzle,
        no_alpha: b.no_alpha != 0,
        bgra: b.bgra != 0,
        depth_luminance: b.depth_luminance != 0,
        srgb_decode: bound_srgb_decode(b),
        incomplete: false,
        bo_address: 0,
    }
}

/// The two records' values of a depth texture sampled from `image`, the
/// depth its jobs stored (module docs, "Rendered depth, sampled in place"),
/// or a named refusal: no image, or what the R32F binding itself is refused
/// for. `p1` as for [`Textures::bind`].
pub fn bind_depth(
    b: &GlesTextureBind,
    image: Option<DepthImage71>,
    p1: Option<u32>,
    ver: u32,
    iprev: u32,
) -> Result<texfill71::Filled71, Refusal> {
    let image = image.filter(|_| b.format == GLES_TEXFMT_R32F).ok_or_else(|| refuse(REF_DEPTH_ID))?;
    let t = texglue71::GlTexBind71 { levels: 1, bo_address: image.address, ..gl_texture(b) };
    let mut glued = texglue71::glue(&t, &gl_sampler(b), ver, iprev).map_err(glue_refusal)?;
    let row = format71::row71("X8Z24_UNORM");
    let composed = &mut glued.composed;
    (composed.tex_type, composed.return_32, composed.row) = (row.tex_type, row.return_32, row);
    composed.base = image.address;
    (composed.level_0_is_strictly_uif, composed.extended) = (true, true);
    composed.level_0_xor_enable = false;
    composed.level_0_ub_pad = image.ub_pad;
    composed.array_stride_64 = image.bytes / 64;
    if let Some(p1) = p1 {
        glued.check_return_size(p1).map_err(glue_refusal)?;
    }
    Ok(texfill71::Filled71 {
        state: texfill71::state_of(&glued.composed),
        sampler: texfill71::sampler_of(&glued.sampler_values),
        tex: glued.composed,
    })
}

/// Tile (`store`) or untile one level of one layer between the GL core's
/// storage `cpu` and the copy at `image`.
///
/// # Safety
/// `cpu` holds the GL core's levels of `key` (`gl_level_layered`), `image`
/// the copy's `layout.size` bytes.
unsafe fn move_level(key: &Key, layout: &Layout, image: *mut u8, cpu: *mut u8, level: u32, layer: u32, store: bool) {
    let cpp = layout.cpp;
    let (off, pitch, rows) = gl_level_layered(key.width, key.height, key.layers, cpp, level);
    let s = layout.slices[level as usize];
    let Some(dst_off) = layout.offset(level, layer) else { return };
    let (lw, lh) = ((key.width >> level).max(1), (key.height >> level).max(1));
    let b = PipeExtent { x: 0, width: lw as i32, y: 0, height: lh as i32, z: 0, depth: 1 };
    let raster = off as usize + (layer * rows * pitch * cpp) as usize;
    // SAFETY: the caller's contract: the level's rows and the slice lie in
    // the two buffers; Mesa's tiler reads one side and writes the other.
    unsafe {
        let (tiled, flat) = (image.add(dst_off as usize) as *mut c_void, cpu.add(raster) as *mut c_void);
        if store {
            v3d_store_tiled_image(
                tiled,
                s.stride,
                flat,
                pitch * cpp,
                s.tiling as c_int,
                cpp as c_int,
                s.padded_height,
                &b,
            );
        } else {
            v3d_load_tiled_image(
                flat,
                pitch * cpp,
                tiled,
                s.stride,
                s.tiling as c_int,
                cpp as c_int,
                s.padded_height,
                &b,
            );
        }
    }
}

impl Textures {
    pub const NEW: Textures = Textures { copies: Copies::NEW, clock: 0, tfu_jobs: 0, tfu_failed: 0 };

    /// Every copy, live and dead, in the order they were made.
    pub fn info<C: FromIterator<CopyInfo>>(&self) -> C {
        C::from_iter(self.copies.iter().map(|c| CopyInfo {
            gpu: c.gpu,
            bytes: c.layout.size as usize,
            base_gpu: c.key.base_gpu,
            chain: c.chain,
            dead: c.dead,
        }))
    }

    fn live(&self) -> usize {
        self.copies.iter().filter(|c| !c.dead).count()
    }

    /// Free every dead copy. Only when nothing queued or in flight can name
    /// one (the module docs): the caller's contract.
    pub fn free_dead(&mut self) {
        for c in self.copies.iter_mut().filter(|c| c.dead) {
            osal::gpu_free(&mut c.mem);
        }
        self.copies.retain_live();
    }

    /// Free everything (shutdown: nothing runs any more).
    pub fn free_all(&mut self) {
        for c in self.copies.iter_mut() {
            osal::gpu_free(&mut c.mem);
        }
        self.copies.clear();
    }

    /// Write a chain copy's levels 1.. back into the GL core's storage and
    /// drop the flag.
    fn chain_back(c: &mut Copy71) {
        if !c.chain || c.src.is_null() {
            c.chain = false;
            return;
        }
        // SAFETY: the copy's own memory; the TFU job that wrote it has
        // completed (osal_v3d71_tfu waits).
        unsafe { osal::cache_invd(c.mem.cpu, c.mem.size) };
        for layer in 0..c.layout.layers {
            for level in 1..c.key.levels {
                // SAFETY: `src` is the storage the copy was made from, still
                // allocated (`released` drops the flag before it goes),
                // holding every level of every layer of the key.
                unsafe { move_level(&c.key, &c.layout, c.mem.cpu as *mut u8, c.src, level, layer, false) };
            }
        }
        c.chain = false;
    }

    /// Make room for one more live copy: the least recently used live copy
    /// not in `pinned` (the copies this draw bound already), a copy without
    /// a GPU chain first, is marked dead. Never freed here (module docs).
    fn evict(&mut self, pinned: &[usize]) {
        while self.live() >= MAX_COPIES {
            let pick = |chain: bool| {
                self.copies
                    .iter()
                    .enumerate()
                    .filter(|(i, c)| !c.dead && c.chain == chain && !pinned.contains(i))
                    .min_by_key(|(_, c)| c.last_use)
                    .map(|(i, _)| i)
            };
            let Some(i) = pick(false).or_else(|| pick(true)) else { return };
            let c = &mut self.copies[i];
            Self::chain_back(c);
            c.dead = true;
        }
    }

    /// The live copy of `key`, or a new one tiled from `cpu`.
    fn copy(&mut self, key: Key, layout: &Layout, cpu: *mut u8, pinned: &[usize]) -> Result<usize, Refusal> {
        self.clock = self.clock.wrapping_add(1);
        if key.content_gen != 0 || key.stand_in {
            if let Some(i) = self.copies.iter().position(|c| !c.dead && c.key == key) {
                self.copies[i].last_use = self.clock;
                return Ok(i);
            }
        }
        self.evict(pinned);
        if self.copies.is_full() {
            /* every slot holds a copy a queued draw may still name */
            return Err(refuse(REF_MEMORY));
        }
        let mut mem = OsalGpuMem::ZERO;
        if osal::gpu_alloc(0, copy_bytes(layout.size), OSAL_MEM_DATA, &mut mem) != 0 || mem.cpu.is_null() {
            if !mem.impl_.is_null() || mem.gpu != 0 {
                osal::gpu_free(&mut mem);
            }
            return Err(refuse(REF_MEMORY));
        }
        let Some(gpu) = gpu32(&mem) else {
            osal::gpu_free(&mut mem);
            return Err(refuse(REF_ADDRESS));
        };
        let image = mem.cpu as *mut u8;
        let layers = if key.type_ == GLES_TEXTYPE_CUBE { 6 } else { 1 };
        /* a GPU chain of the same storage: its levels 1.. are GL's, not the
         * storage's (module docs) */
        let chain_from = self.copies.iter().position(|c| !c.dead && c.chain && c.key.same_storage(&key));
        for layer in 0..layers {
            for level in 0..key.levels {
                if level > 0 && chain_from.is_some() {
                    continue;
                }
                // SAFETY: `cpu` holds the key's levels (checked by the
                // caller), `image` is the layout's size.
                unsafe { move_level(&key, layout, image, cpu, level, layer, true) };
            }
        }
        let mut chain = false;
        if let Some(j) = chain_from {
            let old = &mut self.copies[j];
            let below = layout.slices[0].offset as usize;
            for layer in 0..layout.layers {
                let at = (layout.layer_stride * layer) as usize;
                // SAFETY: both copies have this layout; a layer's levels 1..
                // are the bytes below its level 0 (`texture71::layout`), the
                // layers (a cube's faces) `layer_stride` apart.
                unsafe {
                    let old_at = (old.mem.cpu as *const u8).add(at);
                    core::ptr::copy_nonoverlapping(old_at, image.add(at), below);
                }
            }
            old.chain = false;
            old.dead = true;
            chain = true;
        }
        if key.content_gen != 0 && !key.stand_in {
            /* the older copies of this storage hold texels its stamps have
             * moved past: no key names them again, so they are dead now, not
             * when the LRU reaches them (module docs, "Superseded copies") */
            for c in self.copies.iter_mut().filter(|c| !c.dead && !c.chain && c.key.same_storage(&key)) {
                c.dead = true;
            }
        }
        // SAFETY: the copy's own bytes, written above.
        unsafe { osal::cache_flush(mem.cpu, layout.size as usize) };
        let src = if key.stand_in { core::ptr::null_mut() } else { cpu };
        let c = Copy71 { key, mem, gpu, layout: layout.clone(), src, last_use: self.clock, chain, dead: false };
        let i = self.copies.len();
        self.copies.push(c);
        if key.content_gen == 0 && !key.stand_in {
            /* unstamped: for this draw only (freed once it has run) */
            self.copies[i].dead = true;
        }
        Ok(i)
    }

    /// Bind `b` on its unit: the copy and the two records' values, or a
    /// named refusal. `pinned` are the copies this draw bound already;
    /// `p1` the program's TMU Config Parameter 1 data for the unit, when it
    /// reads one (its return size is checked).
    pub fn bind(
        &mut self,
        b: &GlesTextureBind,
        pinned: &[usize],
        p1: Option<u32>,
        ver: u32,
        iprev: u32,
    ) -> Result<Bound71, Refusal> {
        if samples_depth_image(b) {
            /* its texels are stale: `bind_depth`'s */
            return Err(refuse(REF_DEPTH_ID));
        }
        let smp = gl_sampler(b);
        let stand_in = b.incomplete != 0;
        let cube = b.type_ == GLES_TEXTYPE_CUBE;
        let mut t = if stand_in {
            let mut t = if cube {
                texglue71::GlTexBind71::cube(texglue71::GLES_TEXFMT_RGBA8, 1, 1, 0)
            } else {
                texglue71::GlTexBind71::tex2d(texglue71::GLES_TEXFMT_RGBA8, 1, 1, 1, 0)
            };
            t.unit = u32::from(b.unit);
            t
        } else {
            gl_texture(b)
        };
        /* the layout, and every refusal, before anything is copied */
        let probe = texglue71::glue(&t, &smp, ver, iprev).map_err(glue_refusal)?;
        if let Some(p1) = p1 {
            probe.check_return_size(p1).map_err(glue_refusal)?;
        }
        let layout = probe.composed.layout.clone();
        let (key, cpu) = if stand_in {
            let key = Key {
                base_gpu: 0,
                width: 1,
                height: 1,
                levels: 1,
                layers: t.layers,
                type_: t.tex_type,
                format: t.texfmt,
                content_gen: 0,
                target_kick: 0,
                stand_in: true,
            };
            (key, BLACK.as_ptr() as *mut u8)
        } else {
            if b.cpu.is_null() {
                return Err(refuse(REF_NO_CPU));
            }
            if layout.cpp != gles_texfmt_bytes(b.format) {
                return Err(refuse(REF_CPP));
            }
            let key = Key {
                base_gpu: b.base_gpu,
                width: b.width,
                height: b.height,
                levels: t.levels,
                layers: t.layers,
                type_: b.type_,
                format: b.format,
                content_gen: b.content_gen,
                target_kick: b.target_kick,
                stand_in: false,
            };
            /* the levels are read at `gl_level_layered`'s offsets: level 0
             * must be the pitch the GL core gives it */
            let (_, pitch0, _) = gl_level_layered(b.width, b.height, t.layers, layout.cpp, 0);
            if b.stride_texels != 0 && b.stride_texels != pitch0 {
                return Err(refuse(REF_STORAGE));
            }
            (key, b.cpu as *mut u8)
        };
        let copy = self.copy(key, &layout, cpu, pinned)?;
        let gpu = self.copies[copy].gpu;
        t.bo_address = gpu;
        let glued = texglue71::glue(&t, &smp, ver, iprev).map_err(glue_refusal)?;
        let filled = texfill71::fill(&glued.tex, &glued.sampler)
            .map_err(|r| Refusal { module: "texfill71", reason: reason(format_args!("{r}")) })?;
        Ok(Bound71 { copy, gpu, filled })
    }

    /// Texel storage `[base, base + bytes)` is released: its copies are
    /// dead, and a chain they hold goes with the storage.
    pub fn released(&mut self, base: u64, bytes: u64) {
        let end = base.saturating_add(bytes.max(1));
        for c in self.copies.iter_mut().filter(|c| !c.key.stand_in && c.key.base_gpu >= base && c.key.base_gpu < end) {
            c.chain = false;
            c.src = core::ptr::null_mut();
            c.dead = true;
        }
    }

    /// `glGenerateMipmap` of the 2D or cube texture `b` with a chain of
    /// `levels` levels: 1 when the TFU made it in a copy (a cube: one job a
    /// face, each at the face's `layer_stride` offset, `mip71::plan`), 0
    /// when the GL core filters (logged by name). The caller has emptied its
    /// queue and waited for the job in flight.
    pub fn generate(&mut self, b: &GlesTextureBind, levels: u32, ver: u32, iprev: u32) -> i32 {
        match self.try_generate(b, levels, ver, iprev) {
            Ok(answer) => answer,
            Err(why) => {
                glog!("yakogl/v3d71: glGenerateMipmap left to the CPU: {}", why);
                0
            }
        }
    }

    fn try_generate(&mut self, b: &GlesTextureBind, levels: u32, ver: u32, iprev: u32) -> Result<i32, NoChain> {
        if b.cpu.is_null() {
            return Err(NoChain::Named(REF_NO_CPU));
        }
        let cube = b.type_ == GLES_TEXTYPE_CUBE;
        if cube && (b.layers != 6 || b.width != b.height) {
            return Err(NoChain::CubeShape { width: b.width, height: b.height, layers: b.layers });
        }
        let mut t = if cube {
            texglue71::GlTexBind71::cube(b.format, b.width, levels, 0)
        } else {
            texglue71::GlTexBind71::tex2d(b.format, b.width, b.height, levels, 0)
        };
        t.base_level = u32::from(b.base_level);
        t.no_alpha = b.no_alpha != 0;
        t.bgra = b.bgra != 0;
        let gl = texglue71::gl_tex(&t, ver, iprev).map_err(NoChain::Glue)?;
        let plan = mip71::plan(&gl).map_err(NoChain::Mip)?;
        if plan.jobs.is_empty() {
            return Ok(0); /* nothing after the base level */
        }
        let layout = texture71::compose(&gl).map_err(NoChain::Compose)?.layout;
        if layout.cpp != gles_texfmt_bytes(b.format) {
            return Err(NoChain::Named(REF_CPP));
        }
        /* every copy of this storage is older than the chain: dead (the
         * caller waited, nothing runs) */
        let key = Key {
            base_gpu: b.base_gpu,
            width: b.width,
            height: b.height,
            levels,
            layers: t.layers,
            type_: b.type_,
            format: b.format,
            content_gen: b.content_gen,
            target_kick: b.target_kick,
            stand_in: false,
        };
        for c in self.copies.iter_mut().filter(|c| !c.dead && c.key.base_gpu == b.base_gpu) {
            c.chain = false;
            c.dead = true;
        }
        self.free_dead();
        /* the levels up to the base level from the storage, those after it by
         * the TFU, which reads the base level: a key of that many levels
         * tiles them alone into the chain's layout */
        let source = Key { levels: u32::from(b.base_level) + 1, ..key };
        let i = self.copy(source, &layout, b.cpu as *mut u8, &[]).map_err(NoChain::Copy)?;
        self.copies[i].key = key;
        let gpu = self.copies[i].gpu;
        let plan = mip71::plan(&texture71::GlTex71 { bo_address: gpu, ..gl }).map_err(NoChain::Mip)?;
        for j in &plan.jobs {
            let mut job = V3dTfu71Job::default();
            // SAFETY: plain structs of the sizes the header pins.
            if !unsafe { ffi71::v3d_tfu71_pack(&j.args, &mut job) } {
                self.copies[i].dead = true;
                return Err(NoChain::Named("v3d_tfu71_pack declined the job"));
            }
            let mut st = OsalV3d71TfuStatus::default();
            // SAFETY: a packed job over the copy's memory, flushed by `copy`.
            let rc = unsafe { osal_v3d71_tfu(&job, TFU_TIMEOUT_US, &mut st) };
            self.tfu_jobs += 1;
            if rc != 0 {
                self.tfu_failed += 1;
                self.copies[i].dead = true;
                return Err(NoChain::Tfu { rc, cs: st.cs_after });
            }
        }
        self.copies[i].chain = true;
        Ok(1)
    }

    /// The GL core reads or writes levels 1.. of `b`'s storage: a chain the
    /// TFU made goes back into it first.
    pub fn return_chain(&mut self, b: &GlesTextureBind) {
        for c in self.copies.iter_mut().filter(|c| c.chain && c.key.base_gpu == b.base_gpu) {
            Self::chain_back(c);
        }
    }
}
