// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2017 Etnaviv Project
// The MIT part is derived from Mesa 26.2.1: the draw state follows etnaviv_state.c, etnaviv_emit.c,
// etnaviv_rs.c, etnaviv_resource.c and etnaviv_shader.c in
// src/gallium/drivers/etnaviv/ (Copyright (c) 2012-2017 Etnaviv Project). The upstream part
// stays under its licence (LICENSES/MIT.txt); our changes are Apache-2.0.
//! The Vivante GC7000 backend: one resolved GL draw becomes LOAD_STATE
//! commands and a DRAW_INSTANCED in the frame's command stream.
//!
//! The GPU is immediate mode and has no firmware, so a frame is one command
//! stream that the front end fetches: draws accumulate into it, whatever
//! target each draws into, until the buffer fills, a multisampled target is
//! left, or the GL core asks for a flush (the swap is one), and then the
//! stream is submitted through the OSAL, which appends the EVENT
//! that raises the fence ([`super::kick`]).
//!
//! Every draw computes the whole state block, in ascending register order,
//! because the hardware wants some registers written together and because a
//! first backend that is obviously correct beats one that is minimal; a
//! group whose words equal the ones the stream holds last is left out of the
//! stream ([`super::dedup`]). Mesa's
//! etnaviv driver (etnaviv_emit.c, etnaviv_state.c) is the reference for the
//! encodings; VIVANTE_NOTES.md says what each group is for.

use core::ffi::c_void;
use yakogl_core::gpu::vivante::PROGRAM_ALIGN;

use crate::backend::*;
use crate::draw_steps::{Step, Timer};
use crate::kick_order;
use crate::msaa_hw;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::shaderc::{
    ShcShader, SHC_BF_CONST_ALPHA, SHC_BF_CONST_COLOR, SHC_BF_DST_ALPHA, SHC_BF_DST_COLOR, SHC_BF_INV_CONST_ALPHA,
    SHC_BF_INV_CONST_COLOR, SHC_BF_INV_DST_ALPHA, SHC_BF_INV_DST_COLOR, SHC_BF_INV_SRC_ALPHA, SHC_BF_INV_SRC_COLOR,
    SHC_BF_ONE, SHC_BF_SRC_ALPHA, SHC_BF_SRC_ALPHA_SATURATE, SHC_BF_SRC_COLOR, SHC_BF_ZERO, SHC_BLEND_ADD,
    SHC_VIV_NO_REG,
};
use crate::util::{Global, ENOMEM};

use super::cmd::GcCmd;
use super::dedup::{self, Group};
use super::early_z::{draw_early_z, early_z, ColorLayout, EarlyZ, EarlyZInput};
use super::internal::{GC_INTERNAL_CLEAR_PS, GC_INTERNAL_CLEAR_VS, GC_INTERNAL_TABLE};
use super::kick::{GcKick, GC_KICK_MAGIC, GC_KICK_TAIL_BYTES};
use super::layout::Layout;
use super::pe_overwrite::{self, PeTarget};
use super::pe_zs::{pe_zs, ZsFunc, ZsInput};
use super::regs::*;
use super::rs_clear::{self, SurfaceLayout};
use super::state::*;
use super::{shader, texture};

/// The clear quad's vertex shader (internal/es/quad.vert, our compiler's);
/// the mipmap quad's too (mipmap.rs).
pub(super) fn clear_vs() -> &'static ShcShader {
    &GC_INTERNAL_TABLE[GC_INTERNAL_CLEAR_VS].shader
}

/// The clear quad's fragment shader (internal/es/clear.frag): one uniform
/// vec4, the colour, which every mask clears with (glColorMask is the pixel
/// engine's on this GPU).
fn clear_ps() -> &'static ShcShader {
    &GC_INTERNAL_TABLE[GC_INTERNAL_CLEAR_PS].shader
}

/* Device-VA heaps. The GC7000's MMU addresses 32 bits, so the bases are low
 * and far enough apart for the pools the GL core allocates in. */
/// Buffers, textures, render targets.
pub(super) const GC_HEAP_DATA: u64 = 0x4000_0000;

/// The data heap's base, for the tile-status probe (ts_probe.rs).
#[cfg(feature = "test-knobs")]
pub(super) const fn heap_data() -> u64 {
    GC_HEAP_DATA
}
/// Shader code the ICACHE fetches.
const GC_HEAP_SHADER: u64 = 0x5000_0000;
/// Command streams and frame arenas.
const GC_HEAP_COMMAND: u64 = 0x6000_0000;

/// Command streams in flight. The GL core's swap pipelines the CPU against
/// the GPU (`finish_previous`: everything but the frame just swapped), so the
/// streams of one whole swap-frame are running while the next one records.
/// A swap-frame is one kick when its stream fits, but a full stream, glFlush
/// or leaving a multisampled target (its resolve ends the stream,
/// docs/notes/gc-kick-continue.md D2) closes a kick early, and a stream slot
/// is reused only once its kick has completed (`frame_open`) -- with two
/// slots a two-kick frame made the next frame's first kick wait for this
/// frame's first, which undid most of the overlap. Four leave room for two kicks a frame.
const GC_FRAMES: usize = 4;
/// Room for the slots the test knob [`gc_debug_set_stream_slots`] may ask
/// for; without `test-knobs` there is no such knob and no such room.
const GC_FRAMES_MAX: usize = if cfg!(feature = "test-knobs") { 5 } else { GC_FRAMES };
/// Words in one command stream. Slint's cluster records about 66 K words a
/// frame (263 draws, 2026-10-01, gc_slint on the Verdin): 64 K split every
/// frame into two kicks.
const GC_CMD_WORDS: usize = 128 * 1024;
const GC_ARENA_BYTES: usize = 1024 * 1024;

pub(crate) struct GcState {
    pub(super) inited: bool,
    frames: [GcFrame; GC_FRAMES_MAX],
    /// The slots in use, the first of `frames`: [`GC_FRAMES`] unless the
    /// slot-count knob was set before [`gc_init`].
    slots: usize,
    /// The frame being recorded.
    cur: usize,
    recording: bool,
    /// Id of the last submitted frame.
    kick_id: u32,
    kicks: u32,
    pub(super) waits: u32,
    /// [`finish`] calls since init ([`gc_finishes`]).
    finishes: u32,
    /// The fence of the last kick submitted before the latest swap: what the
    /// next swap waits for ([`gc_finish_previous`]).
    swap_fence: i64,
    /// Per stream slot, the last fence whose outcome is known: waited for, or
    /// asked about once it read as complete ([`fence_outcome`]). It is the
    /// slot's own fence once that kick is reported, and an older one before.
    fence_settled: [i64; GC_FRAMES_MAX],
    /// GL_VARYING_COMPONENT_USE may hold a marked point coordinate: the last
    /// draw wrote one, or this process has not written the register yet and
    /// the GPU keeps what a previous client left (the class gl_test 63 found
    /// for the vertex-id register). The next draw writes it back to all
    /// GENERIC (see `shader::emit_shader_state`). True from `gc_init`.
    component_use_marked: bool,
    /// `component_use_marked` as the last shader group written left it: a
    /// draw that skips the group by its key (dedup.rs) leaves the register
    /// as that draw did.
    shader_marks_after: bool,
    /// Draws refused since init ([`gc_refused_draws`]), and the return codes
    /// already logged.
    refused: u32,
    refused_logged: [i32; 4],
    refused_nlogged: usize,

    /* the target of the last draw recorded; a change ends the kick only when
     * a 4x target is left (its resolve runs at the end of the stream) */
    target_gpu: u64,
    target_w: u32,
    target_h: u32,

    /* one depth/stencil buffer, grown to the largest target seen */
    pub(super) depth: OsalGpuMem,
    pub(super) depth_stride: u32,
    pub(super) depth_w: u32,
    pub(super) depth_h: u32,
    /// Where the surface starts inside that allocation: zero.
    pub(super) depth_surface_off: u32,
    /// The layout of that surface ([`OwnedDepth::layout`]): `SuperTiled`
    /// for an owned depth image drawn in place, `Linear` for a
    /// single-sampled window's depth and while there is no surface.
    pub(super) depth_layout: Layout,
    /// The colour target of the draw being recorded when it is a level of
    /// an owned layout (`GlesDraw::target_tiled`, [`owned_target`]): the
    /// pixel engine renders into it TILED, in place ([`owned_takes`]). 0
    /// otherwise; set by every [`draw_one`].
    owned_rt: u64,
    /// The render resource of an image in linear rows that the stream being
    /// recorded has drawn into and not yet copied back ([`ExtTarget`]): the
    /// copy is written where the stream leaves the resource (`draw_one`) or
    /// ends (`frame_submit`), and its room is kept free until then.
    ext_owed: Option<ExtTarget>,

    /* The scratch surface a multisampled draw rasterises into, and where the
     * resolve engine has to copy it back to when the frame ends. */
    msaa: OsalGpuMem,
    msaa_bytes: u32,
    /* The colour surface a draw with no colour target names
     * ([`ensure_no_colour_surface`]); never written. */
    no_colour: OsalGpuMem,
    ms_dest_gpu: u64,
    ms_dest_w: u32,
    ms_dest_h: u32,
    ms_dest_bpp: u32,
    /// The multisampled target's surface format (picks the resolve's RS format).
    ms_dest_surf: u8,
    /// The destination's row pitch in bytes (`draw_pitch` x bpp: a window
    /// that is a view into a wider buffer keeps its own).
    ms_dest_stride: u32,
    /// The scratch the multisampled target renders into and the resolve
    /// reads: `msaa` for the window, the target's own slot for a 4x
    /// framebuffer object (msaa_fbo.rs).
    ms_dest_scratch: u64,
    /// The CPU view of `ms_dest_gpu` (`GlesDraw::target_cpu`), as an
    /// address: where a padded resolve's rectangle is copied ([`PadCopy`]).
    ms_dest_cpu: usize,
    /// `ms_dest_gpu` is a level of an owned layout ([`owned_target`]): the
    /// resolve writes it TILED, at `ms_dest_stride` (its 16-padded row),
    /// over the whole padded window, which the layout's 16x4 padding holds
    /// ([`emit_resolve`]); never through `ms_pad`.
    ms_dest_owned: bool,
    /// The linear temporary a padded resolve writes (a 4x framebuffer object
    /// whose size is not the RS's alignment, msaa_fbo.rs `needs_pad`), grown
    /// as needed, and the copy out of it the submit still owes.
    ms_pad: OsalGpuMem,
    ms_pad_bytes: u32,
    /// The draw last taken into the stream was a 4x draw without a scratch
    /// ([`ms_no_scratch`]: no colour surface, [`ms_depth_only`], or a colour
    /// target drawn in its own samples, [`ms_in_place`]): the stream holds
    /// 4x state no `ms_dest_gpu` stands for, and a draw of another kind
    /// starts a new stream as one that leaves a 4x colour target does
    /// ([`draw_one`]).
    ms_depth_open: bool,
    ms_pad_copy: Option<PadCopy>,
    /// The room of the scratch's resolve ([`RS_BLIT_WORDS`]) is kept free in
    /// the stream being recorded ([`ms_resolve_reserve`]).
    ms_room: bool,
    /// The 4x surface the stream being recorded has drawn into and not yet
    /// averaged into its rows ([`MsSurface`]): the resolve is written where
    /// the stream leaves the surface (`draw_one`) or ends (`frame_submit`),
    /// and its room is kept free until then.
    ms_surf_owed: Option<MsSurface>,

    /* the clear quad's two shaders, uploaded once; the mipmap quad draws
     * with the same vertex shader (mipmap.rs) */
    pub(super) clear_vs_code: OsalGpuMem,
    clear_ps_code: OsalGpuMem,
    /// The GPU mipmap quad's fragment program (`internal::GC_INTERNAL_MIPGEN_PS`),
    /// uploaded once with the clear quad's (mipmap.rs).
    pub(super) mipgen_ps_code: OsalGpuMem,
    /// The fence of the last kick of the newest GPU-made mipmap chain
    /// (mipmap.rs; 0 for none): what `gc_return_mipmap_chain` waits for
    /// before the GL core reads or writes a chain's texels on the CPU.
    pub(super) mip_fence: i64,
    /// The kick that holds the last level of the newest GPU-made mipmap
    /// chain when the chain stays in the open kick (`gc_chain_open_kick`,
    /// docs/notes/gc-kick-continue.md C5; 0 for none, and always 0 with the
    /// knob off): what `gc_return_mipmap_chain` waits for then, by kick id.
    pub(super) mip_kick: u32,
    /// GPU mipmap chains made, and asked for but left to the CPU, since
    /// init (`gc_backend_mip_chains`).
    pub(super) mip_chains: u32,
    pub(super) mip_chains_refused: u32,
    /// A GPU mipmap chain is being recorded (mipmap.rs): a level of an owned
    /// one renders tiled (`owned_takes`), and the draws' texture words depend
    /// on the chain, so their group has no key (texture.rs `textures_key`).
    pub(super) chain_stream: bool,
    /// One opaque black RGBA8 texel: what GL's incomplete texture samples as
    /// (GL ES 2.0 section 3.7.10). Allocated once, bound in place of any
    /// texture the GL core marks incomplete.
    black_tex: OsalGpuMem,
}

impl GcState {
    const ZERO: GcState = GcState {
        inited: false,
        frames: [GcFrame::ZERO; GC_FRAMES_MAX],
        slots: GC_FRAMES,
        cur: 0,
        recording: false,
        kick_id: 0,
        kicks: 0,
        waits: 0,
        finishes: 0,
        swap_fence: 0,
        fence_settled: [0; GC_FRAMES_MAX],
        component_use_marked: false,
        shader_marks_after: false,
        refused: 0,
        refused_logged: [0; 4],
        refused_nlogged: 0,
        target_gpu: 0,
        target_w: 0,
        target_h: 0,
        depth: OsalGpuMem::ZERO,
        depth_stride: 0,
        depth_w: 0,
        depth_h: 0,
        depth_surface_off: 0,
        depth_layout: Layout::Linear,
        owned_rt: 0,
        ext_owed: None,
        msaa: OsalGpuMem::ZERO,
        msaa_bytes: 0,
        no_colour: OsalGpuMem::ZERO,
        ms_dest_gpu: 0,
        ms_dest_w: 0,
        ms_dest_h: 0,
        ms_dest_bpp: 0,
        ms_dest_surf: 0,
        ms_dest_stride: 0,
        ms_dest_scratch: 0,
        ms_dest_cpu: 0,
        ms_dest_owned: false,
        ms_pad: OsalGpuMem::ZERO,
        ms_pad_bytes: 0,
        ms_depth_open: false,
        ms_pad_copy: None,
        ms_room: false,
        ms_surf_owed: None,
        clear_vs_code: OsalGpuMem::ZERO,
        clear_ps_code: OsalGpuMem::ZERO,
        mipgen_ps_code: OsalGpuMem::ZERO,
        mip_fence: 0,
        mip_kick: 0,
        mip_chains: 0,
        mip_chains_refused: 0,
        chain_stream: false,
        black_tex: OsalGpuMem::ZERO,
    };
}

static G: Global<GcState> = Global::new(GcState::ZERO);

/// The backend's state. Single-threaded by contract, like the rest of the
/// library: an entry point takes it once and passes it down.
/// Leave only `leave` bytes of the open frame's arena, for the tests in
/// `backend_tests.rs`: a descriptor that does not fit is otherwise reachable
/// only by recording thousands of draws. Says what the test wants rather than
/// handing out the backend's state, which is private.
#[cfg(test)]
pub(super) fn squeeze_frame_arena_for_tests(leave: usize) {
    let g = g();
    let cur = g.cur;
    let f = &mut g.frames[cur];

    f.arena_used = (f.arena.size.saturating_sub(leave)) as u32;
}

pub(super) fn g() -> &'static mut GcState {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { G.get() }
}

/* ---- small helpers ------------------------------------------------------ */

/// 16.16 fixed point, the form the viewport and scissor registers take.
fn f2fixp(f: f32) -> u32 {
    (f * 65536.0) as i32 as u32
}

fn unorm8(f: f32) -> u32 {
    if f <= 0.0 {
        0
    } else if f >= 1.0 {
        255
    } else {
        (f * 255.0 + 0.5) as u32
    }
}

/// IEEE binary32 -> binary16, for the half-float blend colour registers.
fn f2half(f: f32) -> u32 {
    let u = f.to_bits();
    let sign = (u >> 16) & 0x8000;
    let exp = ((u >> 23) & 0xff) as i32 - 127 + 15;
    let mant = u & 0x007f_ffff;

    if (u >> 23) & 0xff == 0xff {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    if exp >= 0x1f {
        return sign | 0x7c00;
    }
    if exp <= 0 {
        return sign; /* denormals flush to zero */
    }
    sign | ((exp as u32) << 10) | (mant >> 13)
}

fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) & !(a - 1)
}

/* ---- render target ------------------------------------------------------ */

/// The pixel engine's colour format, and whether it is in the extended set.
/// It writes 32-bit pixels in B,G,R,A order, which is exactly the window
/// surface's XRGB8888; `YakoglBackend::rt_rgba8888_is_bgra` is what tells the
/// GL core to swap an RGBA8888 target back on read-back.
///
/// The ES 3.0 integer surfaces ([`GC_INTEGER_RT_FORMATS`]) take the PE's
/// integer formats (rnndb `PE_FORMAT`, `hw/state_3d.xml.h:104-111`), one for
/// both signs: the output mode says signed or unsigned
/// (`shader.rs` `ps_color_output_mode`). Their names list the channels from
/// the high bits down, so R is the low byte, half or word: the R,G,B,A order
/// in memory GL's packed integer layout is (`backend::gles_surf_int_layout`),
/// and no swap on read-back. The 32-bit-channel ones (R32, RG32) have no
/// integer format; they take R32F and G32R32F, whose 32-bit channels the
/// UIF32 output mode stores as the register's bits (`COLOR_OUTPUT_MODE_UIF32`,
/// `hw/state_3d.xml.h:132`, "UI or F32"). RGBA32I/UI: the enum has no
/// 128-bit format at all (`hw/state_3d.xml.h:89-113`), so each of its two
/// planes is a `G32R32F` target, as etnaviv renders one
/// ([`hw_target_list`], docs/notes/gc-128bit-render-targets.md).
pub fn pe_color_format(surf_format: u8) -> (u32, bool) {
    match surf_format {
        GLES_SURF_RGB565 => (GC_PE_FORMAT_R5G6B5, false),
        GLES_SURF_XRGB8888 => (GC_PE_FORMAT_X8R8G8B8, false),
        GLES_SURF_RGBA16F => (GC_PE_FORMAT_A16B16G16R16F, true),
        GLES_SURF_R16F => (GC_PE_FORMAT_R16F, true),
        GLES_SURF_R32F => (GC_PE_FORMAT_R32F, true),
        GLES_SURF_R8I | GLES_SURF_R8UI => (GC_PE_FORMAT_R8I, true),
        GLES_SURF_RG8I | GLES_SURF_RG8UI => (GC_PE_FORMAT_G8R8I, true),
        GLES_SURF_RGBA8I | GLES_SURF_RGBA8UI => (GC_PE_FORMAT_A8B8G8R8I, true),
        GLES_SURF_R16I | GLES_SURF_R16UI => (GC_PE_FORMAT_R16I, true),
        GLES_SURF_RG16I | GLES_SURF_RG16UI => (GC_PE_FORMAT_G16R16I, true),
        GLES_SURF_RGBA16I | GLES_SURF_RGBA16UI => (GC_PE_FORMAT_A16B16G16R16I, true),
        GLES_SURF_R32I | GLES_SURF_R32UI => (GC_PE_FORMAT_R32F, true),
        GLES_SURF_RG32I | GLES_SURF_RG32UI => (GC_PE_FORMAT_G32R32F, true),
        GLES_SURF_RGBA32I | GLES_SURF_RGBA32UI => (GC_PE_FORMAT_G32R32F, true),
        GLES_SURF_RGB10_A2UI => (GC_PE_FORMAT_A2B10G10R10UI, true),
        /* GL_RGB10_A2 in its own surface (backend::GLES_SURF_RGB10_A2): the
         * unorm word, rendered and blended by the PE (etnaviv_format.c:167) */
        GLES_SURF_RGB10_A2 => (GC_PE_FORMAT_A2B10G10R10, true),
        _ => (GC_PE_FORMAT_A8R8G8B8, false),
    }
}

pub use yakogl_core::gpu::vivante::GC_INTEGER_RT_FORMATS;

use yakogl_core::gpu::vivante::int_rt_bit;

pub use yakogl_core::gpu::vivante::GC_INT_RT_PLANES;

/// The 64-bit integer surfaces, drawn in place in their owned TILED level
/// (see [`GC_INTEGER_RT_FORMATS`]).
pub const GC_INT_RT_64BPP: u32 = int_rt_bit(GLES_SURF_RGBA16I)
    | int_rt_bit(GLES_SURF_RGBA16UI)
    | int_rt_bit(GLES_SURF_RG32I)
    | int_rt_bit(GLES_SURF_RG32UI);

/// Multisampling, and whether the rasteriser is told about it.
///
/// This switch is the window's: a multisampled framebuffer object in a
/// `msaa-fbo` build ([`fbo_draw`]) and a surface that owns its samples
/// ([`ms_surface`]) do not ask it. With it, 4x rasterises into a scratch
/// surface twice the size on each axis and the resolve engine averages it
/// back. OFF unless `gc_debug_msaa` asks, until the board has measured it: the
/// first attempt never wrote the target, and set up the surface and the
/// resolve unlike etnaviv in four ways (Mesa, MIT), which is what the switch
/// now carries --
///
/// 1. a multisampled render target is SUPERTILED (etnaviv_resource.c: the
///    "MSAA render target" layout), padded to 64x64; ours was linear;
/// 2. the PE is told so: PE_COLOR_FORMAT_SUPER_TILED and, on a core with
///    CACHE128B256BPERLINE (this one), _SUPER_TILED_NEW; and never OVERWRITE
///    on a multisampled target (etnaviv_state.c: only when nr_samples <= 1);
/// 3. the resolve reads a tiled source: RS_CONFIG_SOURCE_TILED, the source
///    stride shifted left by 2 with RS_SOURCE_STRIDE_TILING and
///    _SUPER_TILED_NEW (etnaviv_rs.c, etna_compile_rs_state);
/// 4. RS_WINDOW_SIZE is in SOURCE samples, twice the target on each axis
///    (etna_try_rs_blit: "the RS width/height are converted to source
///    samples"); ours was the target's size.
const GC_MSAA_ENABLE: bool = false;
const GC_MSAA_RASTERISE: bool = true;

/// Turns 4x multisampling on for measurement (gl_test case 16,
/// CONFIG_GC_GL_TEST_MSAA), and with it the EGL 4x config (gl/egl.rs
/// `offered_configs`). Bit 1 adds etnaviv's SMALL_MSAA settings
/// ([`msaa_extras`]), bit 2 a per-draw PS_MSAA_CONFIG, bit 3 the window-space
/// scaling (`vp_scale`), bit 4 etnaviv's SINGLE_BUFFER value for the
/// supertiled scratch (`single_buffer`). Bits 1 and 4 are what Mesa 26.2.1
/// writes for every 4x target on this core; bits 2 and 3 are not
/// (docs/notes/gc-msaa-addresses.md). A test knob: it and
/// its setter exist only with the `test-knobs` feature, and without it 4x is
/// `GC_MSAA_ENABLE`'s, off, until the board has run it (issue #4).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut gc_debug_msaa: i32 = 0;

/// Set [`gc_debug_msaa`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_msaa(on: i32) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(gc_debug_msaa).write(on) }
}

/// `gc_debug_msaa`'s value; 0 in a build without `test-knobs`.
fn msaa_bits() -> i32 {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: single-threaded by contract; a plain read of an int only
        // the setter writes.
        unsafe { core::ptr::addr_of!(gc_debug_msaa).read() }
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        0
    }
}

/// Does a draw into `target` render tiled, in place: a level of an owned
/// mip chain while the chain is recorded (`mipmap::owned_level_target`), or
/// the owned colour target of the draw being recorded (`owned_rt`). The
/// address is the target's own.
fn owned_takes(target: u64) -> Option<u64> {
    let g = g();
    (g.chain_stream && super::mipmap::owned_level_target(target) || target != 0 && g.owned_rt == target)
        .then_some(target)
}

/// Is the frame's own colour target of `gl` a level, face, layer or slice
/// of a texture whose layout this back end owns (`owned.rs`,
/// `GlesDraw::target_tiled` bit 0)? Such a target is TILED with 16x4
/// padding, the layout's, and is rendered there in place: no shadow, no
/// copy and no CPU pass (docs/notes/gc-tiled-storage.md section 2 row 10).
pub(super) fn owned_target(gl: &GlesDraw) -> bool {
    gl.target_tiled & 1 != 0 && gl.target_gpu != 0
}

/// PE_COLOR_STRIDE of an owned target: one row of its 16-padded width,
/// the owned layout's level pitch (`owned::owned_layout`, Mesa's
/// `level->stride`); for a 128-bit one the row of one 8-byte plane
/// (`owned::Layout::plane_bpp`).
fn owned_stride(gl: &GlesDraw) -> u32 {
    let bpp = gles_surf_bytes_per_pixel(gl.target_format);
    super::layout::stride(Layout::Tiled, gl.target_w, if bpp == 16 { 8 } else { bpp }, true)
}

/// Where the B,A plane of an owned 128-bit target in GL slot `slot` starts,
/// from the slot's attached layer (`gpu`): the owned layout's
/// [`super::owned::Layout::second_plane_offset`] of a level of the target's
/// size with the level's layers (`GlesDraw::target_layers`), so the same
/// layer of the second plane. `None` for a slot that is not owned
/// (`GlesDraw::target_tiled`) or not 128-bit.
fn owned_plane1_offset(gl: &GlesDraw, slot: u8) -> Option<u64> {
    let s = usize::from(slot);
    if s >= GLES_MAX_TARGETS || gl.target_tiled & (1 << s) == 0 || !is_128bpp_target(attachment_format(gl, slot)) {
        return None;
    }
    let (w, h) = if slot == 0 { (gl.target_w, gl.target_h) } else { (gl.targets[s].w, gl.targets[s].h) };
    let layers = gl.target_layers[s].max(1);
    let l = super::owned::owned_layout(super::owned::Kind::Array2D, 16, w, h, layers, 1, super::owned::PAD_X)?;
    l.second_plane_offset(0).map(u64::from)
}

/// Does the draw have one colour attachment, slot 0, an owned level: one
/// hardware target, or a 128-bit level's two planes ([`owned_plane1_offset`])?
///
/// Not a 4x target drawn in its own samples ([`ms_in_place`]): that storage
/// is super-tiled samples, not a TILED level, and takes the 4x draw's words.
fn owned_one(gl: &GlesDraw) -> bool {
    !ms_in_place(gl) && owned_target(gl) && hw_target_list(gl).list().iter().all(|t| t.slot == 0)
}

/// Why a draw into an owned target cannot render it in place, or `None`
/// when it can: one colour attachment, or several that are all owned
/// levels ([`owned_mrt`]: each in place, a 128-bit one as its two planes),
/// not drawn bottom-up. A single 128-bit attachment is its two planes, two hardware
/// targets, each rendered in place in the owned layout
/// ([`owned_plane1_offset`]).
///
/// A draw through the 4x scratch renders there as for any target and is
/// resolved by the RS into the owned level, TILED ([`emit_resolve`], Mesa's
/// resolve into a tiled resource). The GL core never hands one over (ES 3.0
/// 4.4.4.2: a texture image has no samples, and a framebuffer whose images
/// differ in samples is incomplete), so only a back end's own draw reaches
/// that arm.
///
/// A bottom-up draw keeps its refusal for a layout reason: it starts the
/// colour surface at its last row with a negative PE_COLOR_STRIDE, which
/// flips a LINEAR surface row by row; on a TILED one the stride is a row of
/// 4x4 tiles, so the negative stride reverses the rows of tiles while the
/// four pixel rows inside each tile stay top-down -- not a flip. It is only
/// the flip study's arm (`FLIP_STUDY_NEGATIVE_STRIDE`, a `test-knobs`
/// knob) of a top-down target (`flip_y`, the default framebuffer, which is
/// never owned). Every other build flips a `flip_y` draw by mirroring the
/// viewport ([`mirrors`]), which serves an owned target as it serves a
/// linear one.
fn owned_target_refusal(gl: &GlesDraw) -> Option<&'static str> {
    if !owned_any(gl) {
        return None;
    }
    if hw_target_list(gl).n != 1 && !owned_one(gl) && owned_mrt(gl).is_none() {
        return Some("an owned colour target beside one with no tiled place (linear storage)");
    }
    if negative_stride(gl.flip_y) {
        return Some("an owned texture level drawn bottom-up (a negative stride does not flip a TILED surface)");
    }
    None
}

/// GL_LUMINANCE, GL_ALPHA and GL_LUMINANCE_ALPHA textures are stored narrow
/// (one and two bytes a texel: GLES_TEXFMT_L8 / A8 / LA8) and sampled with
/// the texture unit's own L8 / A8 / A8L8 formats, as Mesa does, instead of
/// expanded into RGBA8 -- a quarter of the memory for a 2048x2048 L8 chain
/// (dEQP texture.size's 2048 cases, 22 MiB as RGBA8). gl_test 132 draws both
/// stores right on the i.MX8MP (RESULTS, 4f40f622 run 4). With the
/// `test-knobs` feature, `gc_debug_set_narrow_la(0)` selects the RGBA8 store
/// again, for case 132's second arm; a texture keeps the store it was
/// specified with.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut gc_debug_narrow_la: i32 = 1;

/// Set [`gc_debug_narrow_la`]; returns the previous value (gl_test 132 runs
/// both arms and puts it back, as the PowerVR's `pvr_debug_set_narrow_la`).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_narrow_la(on: i32) -> i32 {
    // SAFETY: single-threaded by contract; plain loads and stores of an int.
    unsafe { core::ptr::addr_of_mut!(gc_debug_narrow_la).replace(on) }
}

/// Are L8 / A8 / LA8 stored narrow? Always, unless a `test-knobs` build has
/// set `gc_debug_narrow_la` to 0.
pub fn narrow_la_on() -> bool {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: single-threaded by contract; a plain read of an int only
        // the setter writes.
        (unsafe { core::ptr::addr_of!(gc_debug_narrow_la).read() }) != 0
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        true
    }
}

/// The channels a clear writes: its glClear's colour mask, all four when it
/// has none, none when it clears no colour. A mask of 0 with a colour clear
/// is a producer that predates the field, and means all four.
///
/// The clear quad programs PE_COLOR_FORMAT's COMPONENTS from it, the field
/// every draw already takes its colour mask from, and loses the OVERWRITE
/// hint with any channel off, as a masked draw does. The i.MX8MP measured
/// both ways while this was a switch (gc_debug_masked_clear, removed by the
/// clean-up): gl_test 102 maskclear FAIL with every channel written
/// (80ffffff), PASS masked; dEQP-GLES2 color_clear 18/19 masked (the one
/// left, long_masked_rgba, is its own row); fbo.render's rbo_rgb5_a1
/// color_clear and stencil_clear end with an alpha-only masked clear and
/// zeroed RGB with every channel written.
fn clear_components(d: &GlesDraw, clear_color: bool) -> u32 {
    if !clear_color {
        return 0;
    }
    let m = u32::from(d.clear_color_mask) & 0xf;
    if m != 0 {
        m
    } else {
        0xf
    }
}

/// Does render target `rt` take this draw's colour clear?
/// `clear_target_mask` 0 is every target (glClear), bit n target `n` alone
/// (glClearBuffer(GL_COLOR, n) — the GL core has already moved the draw
/// buffer down to its target by `GlesDrawTarget::out_shift`), and 0x80 none
/// at all (glClear with only dropped draw buffers).
fn clear_takes(gl: &GlesDraw, rt: usize) -> bool {
    let m = gl.clear_target_mask;
    m == 0 || (m & 0x80 == 0 && m & (1 << rt) != 0)
}

/// Does draw buffer `slot` (1 or later) hold a GL format without alpha in a
/// surface that stores one (`GlesDraw::target_alpha_bits_rt` 0: RGB8 in
/// RGBA8888, RGB16F in RGBA16F)? Its alpha reads 1 (ES 2.0 4.3.1), so draws
/// leave it and clears store 1, as slot 0's (`target_alpha_bits`). A surface
/// that stores no alpha (RG16UI) keeps the whole mask and its OVERWRITE:
/// Mesa's `util_format_colormask_full` counts only the channels there are.
fn alpha_absent(gl: &GlesDraw, slot: usize) -> bool {
    slot != 0
        && gl.targets[slot].gpu != 0
        && gl.target_alpha_bits_rt[slot] == 0
        && matches!(gl.targets[slot].format, GLES_SURF_RGBA8888 | GLES_SURF_RGBA16F)
}

/// How the colour clear gives the draw buffers of [`alpha_absent`] their
/// alpha of 1, when the clear quad has one value for every target.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ClearAlpha {
    /// None is cleared, or the clear's alpha is 1 already.
    AsGiven,
    /// Every target cleared lacks alpha: the quad's alpha is 1.
    One,
    /// Another target keeps the clear's own alpha: those bytes are left out
    /// and a last pass writes them (`GcDraw::clear_planes` 3).
    Apart,
}

fn clear_alpha_of(gl: &GlesDraw) -> ClearAlpha {
    let cleared = |k: usize| clear_takes(gl, k);
    let n = mrt_targets(gl);
    if !gl.do_clear || gl.clear_rgba[3] == 1.0 || !(1..n).any(|k| cleared(k) && alpha_absent(gl, k)) {
        ClearAlpha::AsGiven
    } else if (gl.target_gpu != 0 && cleared(0) && gl.target_alpha_bits != 0)
        || (1..n).any(|k| gl.targets[k].gpu != 0 && cleared(k) && !alpha_absent(gl, k))
    {
        ClearAlpha::Apart
    } else {
        ClearAlpha::One
    }
}

/// How many render targets this draw writes: every one the GL core gives it
/// (`GlesDraw::targets`), up to the four this core drives. RT0 is the
/// colour surface; RT1..3 are programmed in the 8-RT bank as Mesa's etnaviv
/// does (address, stride, format, the draw's colour mask and blend), and
/// PS_OUTPUT_REG names each target's register from the shader's output rows.
pub fn mrt_targets(gl: &GlesDraw) -> usize {
    (gl.num_targets as usize).clamp(1, 4)
}

/// The draw buffers this draw programs as hardware render targets, in
/// order: the GL slot of hardware target k at index k, and how many there
/// are. Slot 0 is always the first (the GL core's list starts at the first
/// draw buffer that writes; `GlesDrawTarget::out_shift` says how many it
/// dropped, and the shader's output moves up by that). A later slot the GL
/// core carries with `gpu` 0 -- a GL_NONE draw buffer, or no attachment,
/// kept so the slots after it keep their numbers (ES 3.0 4.2.1) -- is not
/// a target: nothing is programmed for it and its fragment output is
/// stored nowhere. The slots after it move down one hardware target and
/// take their own shader output through PS_OUTPUT_REG, as Mesa's etnaviv
/// compacts null colour buffers (etnaviv_state.c, etna_set_framebuffer_state:
/// `ps_output_remap[rt] = rt_output[i]`, RT_COUNT from the real targets only).
///
/// A 128-bit attachment ([`GC_INT_RT_PLANES`]) is two hardware targets, as
/// Mesa draws one (etnaviv_state.c:140-163, `etna_fb_expand_128bit`): its
/// R,G plane in the attachment's own place, its B,A plane (`plane` 1)
/// appended after every ordinary target, in the order the 128-bit
/// attachments appear, so up to eight (docs/notes/gc-128bit-rt-shader.md
/// sections 3 and 4). Both planes render in place in the attachment's owned
/// two-plane level ([`owned_plane1_offset`]); `draw_one` refuses a 128-bit
/// attachment in linear storage.
pub fn hw_target_list(gl: &GlesDraw) -> HwTargets {
    if one_target(gl) {
        return HwTargets { t: [HwTarget::ZERO; GC_MAX_HW_TARGETS], n: 1 };
    }
    walk_target_list(gl)
}

/// Is the draw's target list slot 0 alone without walking it? At most one
/// draw buffer, and no 128-bit colour surface bound there to add its B,A
/// plane. A draw asks for the list about a dozen times, and
/// [`owned_mrt`] has no answer for such a draw.
fn one_target(gl: &GlesDraw) -> bool {
    gl.num_targets <= 1 && !(gl.target_gpu != 0 && is_128bpp_target(gl.target_format))
}

/// [`hw_target_list`] of any draw, slot by slot.
fn walk_target_list(gl: &GlesDraw) -> HwTargets {
    let mut l = HwTargets { t: [HwTarget::ZERO; GC_MAX_HW_TARGETS], n: 1 };
    for (slot, t) in gl.targets.iter().enumerate().take(mrt_targets(gl)).skip(1) {
        if t.gpu != 0 {
            l.t[l.n].slot = slot as u8;
            l.n += 1;
        }
    }
    let plain = l.n;
    for i in 0..plain {
        let slot = l.t[i].slot;
        /* slot 0 is listed even with no colour surface (`target_gpu` 0) */
        if (slot != 0 || gl.target_gpu != 0) && is_128bpp_target(attachment_format(gl, slot)) {
            l.t[l.n] = HwTarget { slot, plane: 1 };
            l.n += 1;
        }
    }
    l
}

/// The hardware targets the 8-RT bank and PE_COLOR_* can drive: RT0 and
/// RT1..7 (Mesa's `num_rts` 8 on HALTI2+, etnaviv_screen.c:774-777).
pub const GC_MAX_HW_TARGETS: usize = 8;

/// One hardware render target: the GL draw-buffer slot it draws (index into
/// `GlesDraw::targets`, 0 the colour surface), and which plane of it. `plane`
/// is 0 for an ordinary target and for a 128-bit attachment's R,G half, 1
/// for its B,A half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HwTarget {
    pub slot: u8,
    pub plane: u8,
}

impl HwTarget {
    pub const ZERO: HwTarget = HwTarget { slot: 0, plane: 0 };
}

/// A draw's hardware render targets in order ([`hw_target_list`]): `t[..n]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HwTargets {
    pub t: [HwTarget; GC_MAX_HW_TARGETS],
    pub n: usize,
}

impl HwTargets {
    /// The targets, in hardware order.
    pub fn list(&self) -> &[HwTarget] {
        &self.t[..self.n]
    }

    /// The fragment output hardware target `rt` stores: an ordinary target
    /// or R,G plane its slot plus the draw buffers the GL core dropped in
    /// front (`shift`, `GlesDrawTarget::out_shift`); a B,A plane output
    /// `4 + k`, `k` its attachment's rank among the 128-bit ones, which
    /// `shift` does not move (Mesa's `rt_companion`, `next_output` from
    /// `max_render_targets`, etnaviv_state.c:141-163).
    pub fn output(&self, rt: usize, shift: usize) -> usize {
        let t = self.t[rt];
        if t.plane == 0 {
            shift + t.slot as usize
        } else {
            4 + self.t[..rt].iter().filter(|p| p.plane == 1).count()
        }
    }
}

/// The surface format GL slot `slot` of the draw holds: the colour surface's
/// for slot 0, as every other reader of the list takes it.
pub fn attachment_format(gl: &GlesDraw, slot: u8) -> u8 {
    if slot == 0 {
        gl.target_format
    } else {
        gl.targets[slot as usize].format
    }
}

/// Is `format` a 128-bit colour surface, drawn as two 64-bit planes?
pub fn is_128bpp_target(format: u8) -> bool {
    gles_surf_is_integer(format) && GC_INT_RT_PLANES & int_rt_bit(format) != 0
}

/// The colour write mask of hardware target `t` from the draw's 4-bit RGBA
/// mask (bit 0 R .. bit 3 A): unchanged for an ordinary target, the low two
/// bits for a 128-bit attachment's R,G plane and `(mask >> 2) & 3` for its
/// B,A plane (etnaviv_blend.c:153-163; `pe_target::plane_masks`).
pub fn hw_target_mask(gl: &GlesDraw, t: HwTarget, mask: u32) -> u32 {
    if !is_128bpp_target(attachment_format(gl, t.slot)) {
        return mask;
    }
    let (rg, ba) = super::pe_target::plane_masks((mask & 0xf) as u8);
    u32::from(if t.plane == 0 { rg } else { ba })
}

/// Hardware target `t`'s bank words: its address, PE_RT_CONFIG stride and
/// PE format. An ordinary target is its attachment's storage at the
/// pair-padded linear pitch; a draw of several owned levels takes each
/// level's own row instead ([`hw_target_bank_surface`]). A 128-bit
/// attachment's plane is a 64-bit `G32R32F` target (its integers stored as
/// the register's bits under UIF32, `shader::ps_color_output_mode`): the
/// B,A plane of an owned level at the same layer of the level's second
/// plane ([`owned_plane1_offset`]), else at `plane_offset` of the padded
/// size (`pe_target.rs`, the layout of one level and layer; `draw_one`
/// refuses that draw), with the stride of an 8-byte tiled row
/// (docs/notes/gc-128bit-render-targets.md).
pub fn hw_target_surface(gl: &GlesDraw, t: HwTarget) -> (u64, u32, u32) {
    let (gpu, w, h, format) = if t.slot == 0 {
        (gl.target_gpu, gl.target_w, gl.target_h, gl.target_format)
    } else {
        let a = gl.targets[t.slot as usize];
        (a.gpu, a.w, a.h, a.format)
    };
    if !is_128bpp_target(format) {
        return (gpu, target_pitch(w, gles_surf_bytes_per_pixel(format)), pe_color_format(format).0);
    }
    /* an owned level's B,A plane: the same layer of the level's second
     * plane, in place (the stride is the owned layout's 8-byte row too) */
    if let (1, Some(off)) = (t.plane, owned_plane1_offset(gl, t.slot)) {
        return (gpu + off, super::pe_target::stride(w), GC_PE_FORMAT_G32R32F);
    }
    let (pw, ph) = super::pe_target::padded(w, h);
    let base = if t.plane == 1 { gpu + super::pe_target::plane_offset(pw, ph) as u64 } else { gpu };
    (base, super::pe_target::stride(w), GC_PE_FORMAT_G32R32F)
}

/// Does this draw select the flat shade model? When a fragment input the
/// program declares is flat, as Mesa's etnaviv does ("if shader has flat
/// varyings, switch to flat shading", etnaviv_shader.c, MIT):
/// PA_SYSTEM_MODE's PROVOKING_VERTEX_LAST governs only the flat model, and
/// the smooth one takes the first vertex for a flat varying. gl_test 89
/// (flatlast) reads GL's last vertex so.
fn flat_shade_model(fs: &ShcShader) -> bool {
    fs.viv.in_[..(fs.viv.num_in as usize).min(fs.viv.in_.len())].iter().any(|io| u32::from(io.interp) == GC_INTERP_FLAT)
}

/// With `gc_debug_msaa` bit 1 (a value of 3) as well: the three things
/// etnaviv's 4x setup does that this backend did not, for a board run to
/// try as one arm -- PE_LOGIC_OP UNK24 = 5 on a SMALL_MSAA core
/// (etnaviv_state.c), and one more fragment input and temporary
/// (PS_INPUT_COUNT_MSAA, PS_TEMP_REGISTER_CONTROL_MSAA: "MSAA adds another
/// input", etnaviv_shader.c). Mesa, MIT; read and transcribed.
pub fn msaa_extras(gl: &GlesDraw) -> bool {
    ms_scale(gl) > 1 && (msaa_bits() & 2 != 0 || fbo_draw(gl) || ms_surface(gl))
}

/// Hardware target `rt`'s place from the draw's attachments (`bound`, one
/// per attachment in hardware order, [`OwnedMrt::own`]): its own entry, or
/// for a 128-bit attachment's B,A plane its attachment's entry with the
/// plane-1 address (`Bound::plane1`).
pub fn hw_target_bound(
    hw: &HwTargets,
    bound: &[super::pe_target::Bound; super::pe_target::MAX_TARGETS],
    rt: usize,
) -> super::pe_target::Bound {
    let t = hw.t[rt];
    if t.plane == 0 {
        return bound[rt];
    }
    let i = hw.list().iter().position(|o| o.plane == 0 && o.slot == t.slot).unwrap_or(0);
    super::pe_target::Bound { gpu: bound[i].plane1, ..bound[i] }
}

/// Is GL slot `slot` of the draw a level of an owned layout
/// (`GlesDraw::target_tiled` bit `slot`) with a memory?
fn slot_owned(gl: &GlesDraw, slot: u8) -> bool {
    let gpu = if slot == 0 { gl.target_gpu } else { gl.targets[slot as usize].gpu };
    gl.target_tiled & (1 << slot) != 0 && gpu != 0
}

/// Does any hardware target of the draw name an owned level?
fn owned_any(gl: &GlesDraw) -> bool {
    hw_target_list(gl).list().iter().any(|t| slot_owned(gl, t.slot))
}

/// The colour targets of a draw of several hardware targets with an owned
/// level among them ([`owned_mrt`]), one entry per attachment in hardware
/// order (`n` of them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedMrt {
    /// Attachment `i`'s owned level, rendered TILED in place: its address
    /// and the 16-padded row of the owned layout (`owned_stride`), with the
    /// B,A plane's address for a 128-bit one. Of a 4x draw in place
    /// ([`ms_in_place`]): the image of its samples, SUPER_TILED, and the
    /// padded row of those ([`ms_pitch`]).
    pub own: [super::pe_target::Bound; super::pe_target::MAX_TARGETS],
    pub n: usize,
    /// PE_LOGIC_OP SINGLE_BUFFER of the draw: 3 when a target has pixels of
    /// 16 bits or fewer, else 2 (`pe_target::single_buffer_of`).
    pub single: u32,
}

/// The targets of a draw of several hardware targets, every one an owned
/// level, or `None` when the draw has one target or cannot render every
/// target tiled in place.
///
/// PE_LOGIC_OP SINGLE_BUFFER is one switch for every target of a draw and
/// the 8-RT bank's RT_CONFIG has no bit that tells TILED from LINEAR (Mesa's
/// etnaviv gives every colour buffer of a framebuffer one layout,
/// etnaviv_state.c `target_linear`), so the PE cannot write an owned level
/// TILED and a linear partner LINEAR in one draw. Every target is an owned level,
/// rendered in place at its own address and 16-padded row (the
/// single-target case's [`owned_stride`]).
///
/// A 128-bit attachment (RGBA32I/UI) is two 64-bit `G32R32F` hardware
/// targets, as Mesa's etnaviv draws one (`etna_fb_expand_128bit`): its R,G
/// plane at the attachment's place in the list, its B,A plane after every
/// ordinary target ([`hw_target_list`]). Both planes share their
/// attachment's entry ([`hw_target_bound`]): plane 0 at the layer's address
/// and plane 1 at the same layer of the level's second plane
/// ([`owned_plane1_offset`], Mesa's
/// `etna_resource_level_second_plane_offset`), each with the 16-padded row
/// of one 8-byte plane, as the owned single-target case ([`owned_stride`]).
///
/// One image on two attachments is drawn: its address goes into both
/// targets. ES 3.0 calls such a framebuffer complete and leaves only the
/// stored value undefined when the two outputs differ.
///
/// The targets of a 4x draw in place ([`ms_in_place`]) are answered here too,
/// with the row of their samples; the SUPER_TILED bits are `emit_pe_state`'s.
///
/// `None` (the draw is refused, [`owned_target_refusal`]) for a target in
/// linear storage beside an owned one (an EGLImage's; the GL core answers
/// GL_FRAMEBUFFER_UNSUPPORTED for it first) and a draw through the 4x scratch
/// or bottom-up.
fn owned_mrt(gl: &GlesDraw) -> Option<OwnedMrt> {
    if one_target(gl) {
        return None;
    }
    walk_owned_mrt(gl)
}

/// [`owned_mrt`] of any draw.
fn walk_owned_mrt(gl: &GlesDraw) -> Option<OwnedMrt> {
    use super::pe_target::{Bound, MAX_TARGETS};
    let hw = hw_target_list(gl);
    /* one entry per attachment: the B,A planes, listed last, share their
     * attachment's entry ([`hw_target_bound`]) */
    let attachments = hw.list().iter().filter(|t| t.plane == 0).count();
    if hw.n < 2 || attachments > MAX_TARGETS || ms_via_scratch(gl) || negative_stride(gl.flip_y) {
        return None;
    }
    if !hw.list().iter().any(|t| slot_owned(gl, t.slot)) {
        return None;
    }
    let in_samples = ms_in_place(gl);
    let mut out = OwnedMrt { own: [Bound::ZERO; MAX_TARGETS], n: attachments, single: 2 };
    for (i, ht) in hw.list()[..attachments].iter().enumerate() {
        let (gpu, w, format) = if ht.slot == 0 {
            (gl.target_gpu, gl.target_w, gl.target_format)
        } else {
            let a = gl.targets[ht.slot as usize];
            (a.gpu, a.w, a.format)
        };
        if gpu == 0 {
            return None;
        }
        let bpp = gles_surf_bytes_per_pixel(format);
        let wide = is_128bpp_target(format);
        if !matches!(bpp, 1 | 2 | 4 | 8) && !wide {
            return None;
        }
        if bpp <= 2 {
            out.single = 3;
        }
        /* a target in linear storage beside an owned one: the PE cannot
         * write one TILED and the other LINEAR in one draw */
        if !slot_owned(gl, ht.slot) {
            return None;
        }
        out.own[i] = if wide {
            let stride = super::layout::stride(Layout::Tiled, w, 8, true);
            Bound { gpu, plane1: gpu + owned_plane1_offset(gl, ht.slot)?, stride }
        } else if in_samples {
            Bound { gpu, plane1: 0, stride: ms_pitch(w, bpp) }
        } else {
            Bound { gpu, plane1: 0, stride: super::layout::stride(Layout::Tiled, w, bpp, true) }
        };
    }
    Some(out)
}

/// Hardware target `rt`'s bank words ([`hw_target_surface`]), or the owned
/// level `bound` of a draw of several owned targets ([`owned_mrt`]): the
/// level's address and the stride of its padded rows, in the target's own
/// PE format.
pub fn hw_target_bank_surface(gl: &GlesDraw, ht: HwTarget, bound: Option<&super::pe_target::Bound>) -> (u64, u32, u32) {
    match bound {
        Some(b) => (b.gpu, b.stride, pe_color_format(attachment_format(gl, ht.slot)).0),
        None => hw_target_surface(gl, ht),
    }
}

/// The depth/stencil surface of a draw whose depth attachment (or, with no
/// depth attached, stencil attachment) is an image of an owned depth texture
/// or an owned renderbuffer (`GlesDraw::depth_owned_gpu`): that image of
/// the SUPER_TILED D24S8 resource (`owned::depth_layout`, Mesa's
/// `etna_resource` with `paddingX = paddingY = 64`), tested and written in
/// place, as etnaviv's `etna_update_zsa` / `etna_set_framebuffer_state`
/// point PE_DEPTH_ADDR at the `etna_surface` of the resource level and
/// layer, with no copy before or after.
///
/// A single-sampled window's depth ([`window_depth`]) is the one such
/// surface that is not super-tiled: see [`OwnedDepth::layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OwnedDepth {
    /// The image's GPU address (a page boundary: the layout's base
    /// alignment, and every level and layer a multiple of 16 KiB from it).
    pub gpu: u64,
    /// The level's row pitch in bytes (`align(w, 64) * 4`).
    pub stride: u32,
    /// The rows the image covers: `align(ds_h, 64)`, one super-tile row.
    pub rows: u32,
    /// How the pixel engine lays the surface out: `SuperTiled` beside an
    /// owned (TILED) colour target or the 4x scratch (a 4x window's too, as
    /// Mesa has it), `Linear` for a single-sampled window's depth. The
    /// engine has one switch for both surfaces of a draw (`PE_LOGIC_OP`
    /// SINGLE_BUFFER, [`single_buffer`]): 1, which the window's linear
    /// colour needs, makes the depth surface row-linear too, whatever
    /// `PE_DEPTH_CONFIG` says (`owned::window_depth_offset` has the
    /// measurement). The draw says what the engine does, so the CPU's
    /// reads and writes (`hooks::window_depth`) find the words.
    pub layout: Layout,
}

/// Is the depth/stencil of this draw the window's (bit 31 of the object
/// id)?
fn window_depth(gl: &GlesDraw) -> bool {
    const WINDOW: u32 = 1 << 31;
    (gl.depth_id | gl.stencil_id) & WINDOW != 0
}

impl OwnedDepth {
    /// The backend's depth fields (`depth`, `depth_stride`, ...) name this
    /// surface for the draw about to be recorded; no CPU view (the dumps
    /// leave it).
    fn make_current(self) {
        let g = g();
        g.depth =
            OsalGpuMem { cpu: core::ptr::null_mut(), gpu: self.gpu, phys: 0, size: 0, impl_: core::ptr::null_mut() };
        g.depth_stride = self.stride;
        g.depth_layout = self.layout;
        g.depth_w = self.stride / 4;
        g.depth_h = self.rows;
        g.depth_surface_off = 0;
    }
}

/// The draw's depth/stencil surface in place ([`OwnedDepth`]), when its
/// depth attachment, or its stencil attachment where there is no depth, is
/// an owned image. `None` when it is
/// not, and when the shape cannot be drawn in place, named once in the log
/// (the draw is refused then, `draw_one`): the PE has one D24S8 surface, so
/// a stencil attachment other than the depth image itself has nowhere to go; a
/// multisampled image drawn single-sampled ([`owned_depth_scale`]); a colour
/// target larger than
/// the image's padded size would make the PE write past it, into the next
/// layer or level; a pitch or address the PE cannot take. The address is on
/// the layout's base alignment (`owned::SUPER_BASE_ALIGN`, as every level and
/// layer of such a layout is): off it the rasteriser's early depth and the
/// pixel engine's late stage read each other's depth wrongly.
pub(super) fn owned_depth(gl: &GlesDraw) -> Option<OwnedDepth> {
    if gl.depth_owned_gpu == 0 {
        return None;
    }
    let k = owned_depth_scale(gl);
    let rows = (gl.ds_h * k).div_ceil(super::owned::SUPER_PAD) * super::owned::SUPER_PAD;
    let why = if gl.depth_id != 0 && gl.stencil_id != 0 && gl.stencil_id != gl.depth_id {
        "its stencil attachment is another object"
    } else if ms_scale(gl) != k {
        ms_depth_refusal(gl)
    } else if gl.target_w.min(gl.ds_w) * k > gl.depth_owned_pitch / 4 || gl.target_h.min(gl.ds_h) * k > rows {
        "the depth image is smaller than its own padded size"
    } else if gl.depth_owned_pitch == 0
        || !gl.depth_owned_pitch.is_multiple_of(4 * super::owned::SUPER_PAD)
        || !gl.depth_owned_gpu.is_multiple_of(u64::from(super::owned::SUPER_BASE_ALIGN))
        || gl.depth_owned_gpu > u64::from(u32::MAX)
    {
        "its place is not a super-tiled surface the PE can address"
    } else {
        /* a 4x window's colour is the super-tiled scratch, not the window's
         * linear pixels (`k` is the draw's own scale here) */
        let layout = if window_depth(gl) && k == 1 { Layout::Linear } else { Layout::SuperTiled };
        return Some(OwnedDepth { gpu: gl.depth_owned_gpu, stride: gl.depth_owned_pitch, rows, layout });
    };
    glog_once!("yakogl/vivante: draw refused: an owned depth/stencil image as the attachment, but {}", why);
    None
}

/// Has the draw being recorded no colour surface in any slot and a
/// super-tiled depth surface (an owned depth image in place,
/// [`OwnedDepth`])? Its `PE_LOGIC_OP`
/// SINGLE_BUFFER is then 2 ([`single_buffer`]), Mesa's value for a framebuffer without a colour
/// buffer (etnaviv_state.c, "Single buffer setup"): the field is the pixel
/// engine's one layout switch for both surfaces, and under 1 it writes the
/// depth row-linear whatever `PE_DEPTH_CONFIG` says
/// (`owned::window_depth_offset` has the measurement), where the texture unit
/// and the CPU read it super-tiled. A single-sampled window drawn with no
/// draw buffer is not such a draw: its depth is row-linear and keeps 1.
fn depth_only_super(gl: &GlesDraw) -> bool {
    gl.target_gpu == 0 && hw_target_list(gl).n == 1 && g().depth_layout == Layout::SuperTiled
}

/// Does this draw open with a clear of every channel of the whole target, so
/// that what the storage held is of no use (no tile-in)? The quad and the
/// fill both cover the whole target whatever the viewport is.
fn clears_whole_colour(gl: &GlesDraw) -> bool {
    gl.do_clear
        && !gl.scissor
        && gl.color_write
        && gl.num_targets <= 1
        && clear_takes(gl, 0)
        && (gl.clear_color_mask == 0 || gl.clear_color_mask == 0xf)
}

/// A colour image in linear rows drawn through its render resource
/// (`GlesDraw::target_resolve_gpu`): an EGLImage of an application's or a
/// native buffer beside an owned depth or stencil image. PE_LOGIC_OP
/// SINGLE_BUFFER is one switch for the colour and the depth surface; with
/// 1, the value of linear colour rows, the pixel engine writes the depth in
/// rows too, whatever PE_DEPTH_CONFIG says, while the owned depth image is
/// described and read super-tiled. So the draw renders a 4x4-tiled resource
/// the image's owner holds, as any owned level ([`owned_target`]:
/// SINGLE_BUFFER 2, super-tiled depth), and the resolve engine copies the
/// image's rows in before the first draw that does not clear the resource
/// whole ([`ext_begin`]) and the resource back to the rows where the stream
/// leaves it or ends ([`ext_settle`]): Mesa etnaviv's default for a linear
/// colour buffer (etnaviv_resource.c `etna_resource_get_render_compatible`,
/// etnaviv_state.c `etna_update_render_surface`). It is no cached copy: the
/// resource is the draw's target, and the rows are current after every
/// kick.
///
/// The resolve engine copies windows of 16 x 4 pixels, and an image's rows
/// have no padding to widen one into. An image of another size
/// ([`ExtTarget::direct`]) has both copies go through the linear temporary
/// of the padded 4x resolve (`GcState::ms_pad`), and the CPU moves the
/// image's own rectangle between that and the rows: out of it once the
/// kick's fence has passed ([`PadCopy`], [`finish_pad_copy`]), so leaving
/// such an image ends the kick; into it before the draw is recorded, with
/// every earlier kick over ([`ext_load`]), so a draw that needs it starts a
/// kick of its own. One stream has one user of the temporary at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ExtTarget {
    /// The tiled resource (`target_gpu`) and the image's rows.
    resource: u32,
    rows: u32,
    /// The CPU view of the image's rows, as an address (0: none).
    rows_cpu: usize,
    /// Bytes from one of the image's rows to the next.
    pitch: u32,
    w: u32,
    h: u32,
}

impl ExtTarget {
    /// Is the image a window of the resolve engine as it is, so that the
    /// engine reads and writes the rows themselves?
    fn direct(&self) -> bool {
        msaa_hw::gc::rs_resolvable(self.w, self.h)
    }

    /// The resolve engine's copy between the two: 32-bit pixels moved as
    /// they are (A8R8G8B8 on both sides, no exchange of red and blue). The
    /// linear side is the image's rows, or the temporary at `pad` with the
    /// window widened to 16 x 4 pixels ([`ExtTarget::direct`]).
    fn copy(&self, pad: u32) -> rs_clear::WindowResolve {
        let (dst_addr, dst_pitch, dst_rows) = if self.direct() {
            (self.rows, self.pitch, self.h)
        } else {
            (pad, msaa_hw::gc::resolve_pad_pitch(self.w, 4), msaa_hw::gc::rs_resolve_extent(self.w, self.h).1)
        };
        rs_clear::WindowResolve {
            src_addr: self.resource,
            dst_addr,
            width: self.w,
            height: self.h,
            format: GC_RS_FORMAT_A8R8G8B8,
            swap_rb: false,
            dst_pitch,
            dst_rows,
        }
    }

    /// The bytes of the temporary of an image that is not
    /// [`ExtTarget::direct`].
    fn pad_bytes(&self) -> u32 {
        msaa_hw::gc::resolve_pad_bytes(self.w, self.h, 4)
    }

    /// The copy the CPU makes out of the temporary at `pad` once the kick is
    /// over; `None` for an image the engine writes itself.
    fn pad_copy(&self, pad: &OsalGpuMem) -> Option<PadCopy> {
        (!self.direct()).then(|| PadCopy {
            src: pad.cpu as usize,
            src_pitch: msaa_hw::gc::resolve_pad_pitch(self.w, 4),
            src_bytes: self.pad_bytes(),
            dst: self.rows_cpu,
            dst_stride: self.pitch,
            row_bytes: self.w * 4,
            rows: self.h,
        })
    }
}

/// The [`ExtTarget`] of a draw, when its colour target is one.
fn ext_target(gl: &GlesDraw) -> Option<ExtTarget> {
    /* with more than one sample the two addresses are a 4x surface's
     * samples and rows ([`MsSurface`]), never a render resource */
    (gl.target_resolve_gpu != 0 && owned_target(gl) && !ms_surface_shape(gl)).then(|| ExtTarget {
        resource: gl.target_gpu as u32,
        rows: gl.target_resolve_gpu as u32,
        rows_cpu: gl.target_cpu as usize,
        pitch: gl.target_resolve_pitch * 4,
        w: gl.target_w,
        h: gl.target_h,
    })
}

/// Why a draw through a render resource ([`ext_target`]) cannot be
/// recorded, or `None`: the two copies are the resolve engine's, which
/// takes 32-bit pixels in a window of its own alignment that the image's
/// rows or the temporary hold (`rs_clear::swap_resolve_window`), at
/// addresses of 32 bits; the temporary needs a CPU view of the rows.
/// The GL core answers GL_FRAMEBUFFER_UNSUPPORTED for such an image first
/// (`framebuffer::gc_colour_list_ok`).
fn ext_target_refusal(gl: &GlesDraw) -> Option<&'static str> {
    let t = ext_target(gl)?;
    if gles_surf_bytes_per_pixel(gl.target_format) != 4 || !one_target(gl) || ms_colour_4x(gl) {
        Some("a linear image drawn through a render resource that is not one 32-bit single-sampled target")
    } else if gl.target_gpu > u64::from(u32::MAX) || gl.target_resolve_gpu > u64::from(u32::MAX) {
        Some("a render resource or its image past the 32-bit addresses")
    } else if rs_clear::swap_resolve_window(&t.copy(0)) != Ok(msaa_hw::gc::rs_resolve_extent(t.w, t.h))
        || t.pitch < t.w * 4
    {
        Some("a linear image whose size or row pitch the resolve engine cannot copy to and from its render resource")
    } else if !t.direct() && t.rows_cpu == 0 {
        Some("a linear image whose rows the resolve engine cannot write (16 x 4 pixels) and that has no CPU view")
    } else {
        None
    }
}

/// The render resource this draw enters with what the image's rows hold:
/// one the stream owes no copy back yet, in a draw that does not open with
/// a clear of the whole of it.
fn ext_enters_loaded(gl: &GlesDraw) -> Option<ExtTarget> {
    /* a clear covers the colour area; a smaller depth image may limit it */
    let whole = clears_whole_colour(gl) && gl.ds_w >= gl.target_w && gl.ds_h >= gl.target_h;
    ext_target(gl).filter(|t| !whole && g().ext_owed != Some(*t))
}

/// Put the rectangle of an image the resolve engine cannot read
/// ([`ExtTarget::direct`]) into the temporary, for the copy the stream being
/// recorded starts with. The rows are what the kicks before this one left:
/// `draw_one` submitted the stream that was open, and the newest of them is
/// waited for here. No kick uses the temporary then ([`finish_pad_copy`]
/// waited for the last that did). Non-zero when that wait failed (counted as
/// lost GPU work): the rows are not known, and the draw is refused.
fn ext_load(t: &ExtTarget) -> i32 {
    let g = g();
    let rc = wait_frame((g.cur + g.slots - 1) % g.slots);
    if rc != 0 {
        crate::backend::note_work_lost("wait for an image's rows", rc);
        return -1;
    }
    let (row_bytes, pad_pitch, pad_bytes) = (t.w * 4, msaa_hw::gc::resolve_pad_pitch(t.w, 4), t.pad_bytes() as usize);
    let rows_bytes = ((t.h - 1) * t.pitch + row_bytes) as usize;
    // SAFETY: `rows_cpu` is the CPU view of the image's storage, `h` rows of
    // `pitch` bytes (`ext_target_refusal`: not null, a pitch that holds a
    // row), `ms_pad` a live mapping of at least `pad_bytes` (`draw_one`:
    // `ensure_ms_pad`); they are two allocations, and no kick in flight
    // writes either.
    unsafe {
        osal::cache_invd(t.rows_cpu as *mut c_void, rows_bytes);
        let from = core::slice::from_raw_parts(t.rows_cpu as *const u8, rows_bytes);
        let to = core::slice::from_raw_parts_mut(g.ms_pad.cpu as *mut u8, pad_bytes);
        if !msaa_hw::gc::copy_resolved_rect(
            from,
            t.pitch as usize,
            to,
            pad_pitch as usize,
            row_bytes as usize,
            t.h as usize,
        ) {
            return -1;
        }
        osal::cache_flush(g.ms_pad.cpu, pad_bytes);
    }
    0
}

/// Before a draw into a render resource the stream has not drawn into yet
/// ([`ExtTarget`]): the image's rows are copied in, unless the draw opens
/// with a clear of the whole of it, and the copy back is owed from here on,
/// its words' room kept free of the draws (`rs_clear::SWAP_RESOLVE_WORDS`).
/// Non-zero, with nothing recorded or owed, when the rows cannot be read
/// ([`ext_load`]).
fn ext_begin(gl: &GlesDraw) -> i32 {
    let Some(t) = ext_target(gl) else {
        return 0;
    };
    let g = g();
    if g.ext_owed == Some(t) {
        return 0;
    }
    if ext_enters_loaded(gl).is_some() {
        if !t.direct() && ext_load(&t) != 0 {
            return -1;
        }
        if let Ok(words) = rs_clear::copy_in(&t.copy(g.ms_pad.gpu as u32)) {
            g.frames[g.cur].w.append(words.as_slice());
        }
    }
    let w = &mut g.frames[g.cur].w;
    w.cap = w.cap.saturating_sub(rs_clear::SWAP_RESOLVE_WORDS as u32);
    g.ext_owed = Some(t);
    0
}

/// The copy back the stream owes ([`GcState::ext_owed`]): the render
/// resource into the image's rows, in the room [`ext_begin`] kept. Returns
/// the copy an image of an unaligned size leaves for after the kick's fence
/// ([`ExtTarget::pad_copy`]).
fn ext_settle() -> Option<PadCopy> {
    let g = g();
    let t = g.ext_owed.take()?;
    let w = &mut g.frames[g.cur].w;
    w.cap += rs_clear::SWAP_RESOLVE_WORDS as u32;
    let words = rs_clear::swap_resolve(&t.copy(g.ms_pad.gpu as u32)).ok()?;
    w.append(words.as_slice());
    t.pad_copy(&g.ms_pad)
}

/// Mesa's early-depth rule for a draw into an owned target (`early_z.rs`), or
/// `None` for every other draw: a clear (the quad), a stencil test, no depth
/// test, and a draw into the storage keep today's "never" ([`draw_ez`]). A
/// program that writes depth or discards is inside the rule: it keeps the
/// write (or both) late.
fn tiled_ez(d: &GcDraw) -> Option<EarlyZ> {
    let gl = d.gl;
    if d.is_clear || gl.stencil || !gl.depth_test {
        return None;
    }
    /* no depth image: the test counts as disabled ([`no_depth`]) */
    if no_depth(gl) {
        return None;
    }
    /* an owned target drawn in place ([`owned_takes`]) or an owned MRT draw
     * ([`owned_mrt_ez`]) */
    if owned_takes(gl.target_gpu).is_none() && !owned_mrt_ez(gl) {
        return None;
    }
    let color = ColorLayout::Tiled;
    Some(early_z(&EarlyZInput {
        depth_enabled: true,
        depth_func_always: gl.depth_func == GLES_CMP_ALWAYS,
        depth_write: gl.depth_write,
        writes_z: d.fs.viv.ps_depth_out_reg != SHC_VIV_NO_REG,
        uses_discard: fs_discards(d.fs),
        /* Mesa's "the first colour target has more than one sample"
         * (etnaviv_state.c:1067-1070): only a draw through the 4x scratch */
        msaa: ms_via_scratch(gl),
        ..EarlyZInput::gc7000(color)
    }))
}

/// Does an owned MRT draw ([`owned_mrt`]) take Mesa's early-depth rule as a
/// single owned target does? Mesa reads the layout of the first bound
/// colour target only (`etnaviv_state.c:1010-1023`, "Stop after the first
/// render target"); here that is the first hardware target, an owned
/// level, TILED in place, as every target of such a draw is.
///
/// The depth surface must be super-tiled as well, as every depth surface
/// is beside a TILED colour target in Mesa: an owned depth texture's or
/// renderbuffer's image in place ([`owned_depth`]). With a row-linear depth
/// surface, a state Mesa never has and no board has run with early depth,
/// the draw stays at "never". So does a 4x draw in place ([`ms_in_place`]),
/// with several targets as with one.
fn owned_mrt_ez(gl: &GlesDraw) -> bool {
    g().depth_layout == Layout::SuperTiled && !ms_in_place(gl) && owned_mrt(gl).is_some()
}

/// The factor each side of this draw's owned depth/stencil image
/// (`GlesDraw::depth_owned_gpu`) is stored at: 2 when the framebuffer is
/// multisampled, 1 otherwise. The GL core lays a multisampled depth or
/// stencil renderbuffer, and the depth of a multisampled window, out at
/// twice the width and height (gl/framebuffer.rs `ms_depth_scale`), as
/// Mesa's etnaviv keeps a multisampled resource's samples inside its own
/// allocation (etnaviv_resource.c `setup_miptree` with
/// `translate_samples_to_xyscale`'s 2 x 2 for 4 samples); every attachment
/// of a complete framebuffer has the framebuffer's count, so
/// `GlesDraw::samples` says which the image is.
pub(super) fn owned_depth_scale(gl: &GlesDraw) -> u32 {
    if gl.samples > 1 {
        2
    } else {
        1
    }
}

/// Why a draw whose owned depth/stencil image holds four samples a pixel
/// is refused: it would be drawn single-sampled ([`ms_scale`] 1). Mesa has
/// no such draw: a multisampled surface is always rendered multisampled,
/// its depth addressed at the surface's own size. Drawn single-sampled the
/// image would hold one sample a pixel in some draws and four in others,
/// which only a second surface and a table of which one is current could
/// follow. The colour
/// side decides ([`ms_via_scratch`]), so the reason is its.
fn ms_depth_refusal(gl: &GlesDraw) -> &'static str {
    if fbo_draw(gl) {
        match super::msaa_fbo::unsupported(gl, hw_target_list(gl).n) {
            Some("no colour target") => "it is multisampled and the draw has no colour target to keep samples for",
            Some("more than one colour target") => {
                "it is multisampled and a draw of several colour targets is single-sampled"
            }
            Some(_) => "it is multisampled and the colour target cannot be drawn 4x",
            None => "it is multisampled and the draw is not",
        }
    } else if !msaa_on() {
        "it is multisampled and 4x drawing is off"
    } else if !ms_resolvable(gl) {
        "it is multisampled and the target is not a resolve size (width a multiple of 16, height of 4)"
    } else {
        "it is multisampled and the draw is not"
    }
}

/// The early-depth decision of this draw: [`tiled_ez`], else "never"; and
/// [`late_depth_msaa`] in its `RA_EARLY_DEPTH` word.
fn draw_ez(d: &GcDraw) -> EarlyZ {
    let mut ez = tiled_ez(d).unwrap_or_else(|| draw_early_z(d.fs.viv.ps_depth_out_reg != SHC_VIV_NO_REG));
    if late_depth_msaa(d) {
        ez.ra_word |= super::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
    }
    ez
}

/// The depth and stencil state of this draw as the pixel engine takes it
/// ([`pe_zs`]): [`emit_pe_state`]'s, and what [`late_depth_msaa`] reads.
fn draw_zs(d: &GcDraw) -> super::pe_zs::ZsOutput {
    let gl = d.gl;
    pe_zs(ZsInput {
        is_clear: d.is_clear,
        clear_depth: d.clear_depth,
        clear_stencil: d.clear_stencil,
        depth_test: gl.depth_test,
        depth_write: gl.depth_write,
        stencil_test: gl.stencil,
        has_depth_attachment: gl.depth_id != 0,
        has_stencil_attachment: gl.stencil_id != 0,
    })
}

/// Does this draw take `RA_EARLY_DEPTH_LATE_DEPTH_MSAA`? Mesa's rule
/// (etnaviv_state.c:1065-1077, Mesa 26.2.1): the late stage tests or writes
/// depth or stencil and the colour target has more than one sample. Here: a
/// draw through the 4x scratch ([`ms_scale`]) with a depth or stencil image,
/// whose pixel engine stage is on ([`draw_zs`]: a test, a write, or a clear's
/// quad) and not given to the early stage (`EarlyZ::pe_bits`' `DISABLE_ZS`).
///
/// Measured on the Armadillo-X2 (GC7000UL, 2026-12-30): without the bit a 4x
/// draw writes no depth at all. The surface's words kept depth 0 behind a
/// clear to 1.0 and depth-tested draws, while their stencil bits were
/// written: GL_LESS then passed nowhere (dEQP-GLES3
/// multisample.fbo_4_samples.depth, fbo.msaa.4_samples.depth_component24,
/// fbo.invalidate.whole.unbind_blit_msaa_depth_stencil). With it each sample
/// holds its own depth.
fn late_depth_msaa(d: &GcDraw) -> bool {
    ms_scale(d.gl) > 1 && !no_depth(d.gl) && !draw_zs(d).disable_zs
}

/// Does this draw's framebuffer have neither a depth nor a stencil image?
/// Then it has no depth surface at all, as in Mesa's etnaviv, whose
/// framebuffer state without a zsbuf is `PE_DEPTH_CONFIG` `DEPTH_MODE_NONE`,
/// `PE_DEPTH_STRIDE` 0 and no depth address (etnaviv_state.c:471-477, Mesa
/// 26.2.1): [`draw_one`] makes no surface current for it and
/// [`emit_pe_state`] writes [`NO_DEPTH_CONFIG`], a zero stride, address and
/// normalisation and the stencil state off. Both tests count as disabled
/// (GL ES 3.0 4.1.5, 4.1.4), so the rasteriser's early test is off too
/// ([`tiled_ez`]). Host-tested only (tests/gc_no_depth_mode.rs); the
/// part's behaviour with these words is still to be measured.
pub(super) fn no_depth(gl: &GlesDraw) -> bool {
    gl.depth_id == 0 && gl.stencil_id == 0 && gl.depth_owned_gpu == 0
}

/// `PE_DEPTH_CONFIG` of a draw with [`no_depth`]: the framebuffer's
/// `DEPTH_MODE_NONE` (no format, no UNK18, no SUPER_TILED: those are the
/// zsbuf arm's, etnaviv_state.c:428-432) ORed (etnaviv_emit.c:500-501) with
/// the depth/stencil state's half for no test, no write and no stencil,
/// `DEPTH_FUNC(ALWAYS) | DISABLE_ZS` (etnaviv_state.c:1045-1051): 0x01000700.
const NO_DEPTH_CONFIG: u32 = GC_PE_DEPTH_MODE_NONE | pe_depth_func(GLES_CMP_ALWAYS) | GC_PE_DEPTH_DISABLE_ZS;

/// Does the fragment program discard? The compiler's flag, or a TEXKILL in
/// the words (`shader::discards`): either one keeps the early write off.
fn fs_discards(fs: &ShcShader) -> bool {
    if fs.uses_discard != 0 {
        return true;
    }
    if fs.usc.is_null() {
        return false;
    }
    // SAFETY: the compiled program's `usc_dw` dwords, live for the draw.
    shader::discards(unsafe { core::slice::from_raw_parts(fs.usc, fs.usc_dw as usize) })
}

/// PE_LOGIC_OP's SINGLE_BUFFER field for this draw. 2 for a draw into a
/// tiled colour target (`wide`): Mesa's value for a tiled target of more
/// than 16 bits a pixel on a SINGLE_BUFFER core (etnaviv_state.c:536-539).
/// 2 as well with no colour target in any slot and a super-tiled depth surface
/// ([`depth_only_super`]), as Mesa, whose dummy target is not linear
/// (etnaviv_state.c:397-407): under 1 the PE writes depth row-linear whatever
/// PE_DEPTH_CONFIG says (`owned::window_depth_offset`, measured on the
/// Armadillo-X2), and every reader of the surface takes it as super-tiled.
/// Else 1, the linear-surface value; with `gc_debug_msaa` bit 4 (a value of 16), a 4x
/// draw into the supertiled scratch takes the value Mesa's etnaviv gives a
/// target that is not linear on a SINGLE_BUFFER core: 2, or 3 for a 16-bit
/// target (etnaviv_state.c:536-539, Mesa 26.2.1, MIT; this core has the
/// feature: hwdb gc7000 0x6204, `REG_PEEnhancements3` = 1, which
/// etna_hwdb.c:84 maps to SINGLE_BUFFER). The 4x path wrote 1 with a
/// SUPER_TILED colour format, a pair Mesa never emits. Issue #4; opt-in
/// until the board has run it.
fn single_buffer(gl: &GlesDraw, wide: bool) -> u32 {
    if depth_only_super(gl) {
        return 2;
    }
    if wide && owned_target(gl) && gles_surf_bytes_per_pixel(gl.target_format) <= 2 {
        3
    } else if wide {
        2
    } else if ms_scale(gl) > 1 && (msaa_bits() & 16 != 0 || fbo_draw(gl) || ms_surface(gl)) {
        if gles_surf_bytes_per_pixel(gl.target_format) <= 2 {
            3
        } else {
            2
        }
    } else {
        1
    }
}

/// PE_LOGIC_OP's sRGB bit for RT0: set for an sRGB target, clear for every
/// other, and its `_MASK` bit never: as for every masked field of a Vivante
/// state word, a set `_MASK` bit keeps the field's old value, so the
/// `0xc000_0000` this wrote before never set the bit and no sRGB target was
/// encoded (gc-srgb-target, i.MX8MP dEQP-GLES3 at 9bc82915). Mesa writes
/// `VIVS_PE_LOGIC_OP_SRGB` alone (etnaviv_state.c:326-327, the word emitted
/// whole at etnaviv_emit.c:571), as it writes `PS_MSAA_CONFIG` with every
/// mask set but the one of the field it means (etnaviv_blend.c:104); the same
/// rule as [`GC_PE_COLOR_FORMAT_FORMAT_EXT_MASK`] (gl_test 44, #6). The bit
/// is written on every draw, so a draw after an sRGB one clears it.
fn pe_logic_op_srgb(srgb: bool) -> u32 {
    if srgb {
        GC_PE_LOGIC_OP_SRGB
    } else {
        0
    }
}

/// The factor the window-space state (viewport, scissor, clip) is scaled by
/// on a 4x draw: 2 with `gc_debug_msaa` bit 3 (a value of 8), else 1. The
/// hypothesis behind it: the scratch surface is twice the target on each axis and the rasteriser works
/// in its samples, so a viewport, scissor and clip left in target pixels
/// cover only the scratch's top-left quarter: a clear fills that quarter and
/// the triangle lands in it, which the resolve then shows as a picture a
/// quarter of its size in the corner (gl_test 16's "x4 inside" reads the
/// clear colour). Not Mesa's: etnaviv 26.2.1 writes the viewport
/// (etnaviv_state.c:585-590) and the scissor and clip (etnaviv_emit.c:440-457)
/// in target pixels for a 4x target too; its msaa_xscale / msaa_yscale only
/// size the surface (etnaviv_resource.c:327-328) and the resolve window
/// (etnaviv_rs.c:809-810). Board arms 1 and 9 read the same
/// (ab43a20c5:tools/cts/log/board-sessions/imx8mp-gltest-r2.md).
fn vp_scale(gl: &GlesDraw) -> u32 {
    if ms_scale(gl) > 1 && msaa_bits() & 8 != 0 {
        ms_scale(gl)
    } else {
        1
    }
}

/// `vp_scale` applied to the viewport's half sizes and centre.
fn vp_scaled(gl: &GlesDraw, half_w: f32, half_h: f32, cx: f32, cy: f32) -> (f32, f32, f32, f32) {
    let k = vp_scale(gl) as f32;
    (half_w * k, half_h * k, cx * k, cy * k)
}

/// `vp_scale` applied to a clip rectangle [x0, y0, x1, y1].
fn clip_scaled(gl: &GlesDraw, clip: [i32; 4]) -> [i32; 4] {
    let k = vp_scale(gl) as i32;
    clip.map(|v| v * k)
}

/// What the multisampled scratch surface holds, for the board: `out[0..4]`
/// = its bytes, how many of its dwords are non-zero, the index of the first
/// that is and its value. Read after the frame has finished (the resolve
/// leaves the samples in place), it says which half of a failed 4x frame
/// failed: a scratch with data and a blank target is the resolve's, an
/// empty scratch the draw's. -1 when there is no scratch surface. Reads
/// through the CPU view, which the harnesses map non-cacheable. A test
/// probe, like the two after it: only with the `test-knobs` feature.
///
/// # Safety
/// `out` is null or points at four writable `u32`s.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn gc_debug_msaa_scratch(out: *mut u32) -> i32 {
    let g = g();
    if g.msaa.cpu.is_null() || g.msaa_bytes == 0 || out.is_null() {
        return -1;
    }
    // SAFETY: the scratch surface is `msaa_bytes` long and alive while the
    // backend is; the caller hands four u32s.
    let words = unsafe { core::slice::from_raw_parts(g.msaa.cpu as *const u32, g.msaa_bytes as usize / 4) };
    let first = words.iter().position(|w| *w != 0);
    let res = [
        g.msaa_bytes,
        words.iter().filter(|w| **w != 0).count() as u32,
        first.map_or(u32::MAX, |i| i as u32),
        first.map_or(0, |i| words[i]),
    ];
    // SAFETY: the caller's contract: four writable u32s at `out`.
    unsafe { core::slice::from_raw_parts_mut(out, 4) }.copy_from_slice(&res);
    0
}

/// Which 256-byte chunks of the multisampled scratch surface hold any
/// non-zero byte, one flag per chunk into `out` (at most `n`); returns how
/// many chunks the surface has, or -1 when there is none. A count of
/// written dwords cannot tell a half the PE never reached in y from one in
/// x or from a stride that skips lines; where in the supertiled surface the
/// writes landed can.
///
/// # Safety
/// `out` is null or points at `n` writable bytes.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn gc_debug_msaa_scratch_map(out: *mut u8, n: u32) -> i32 {
    let g = g();
    if g.msaa.cpu.is_null() || g.msaa_bytes == 0 || out.is_null() {
        return -1;
    }
    // SAFETY: the scratch surface is `msaa_bytes` long and alive while the
    // backend is.
    let bytes = unsafe { core::slice::from_raw_parts(g.msaa.cpu as *const u8, g.msaa_bytes as usize) };
    let chunks = bytes.chunks(256);
    let total = chunks.len();
    // SAFETY: the caller's contract: `n` writable bytes at `out`.
    let dst = unsafe { core::slice::from_raw_parts_mut(out, n as usize) };
    for (d, c) in dst.iter_mut().zip(chunks) {
        *d = c.iter().any(|b| *b != 0) as u8;
    }
    total as i32
}

/// Zero the multisampled scratch surface, so a probe can tell what one frame
/// wrote from what an earlier one left. -1 when there is none.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_msaa_scratch_zero() -> i32 {
    let g = g();
    if g.msaa.cpu.is_null() || g.msaa_bytes == 0 {
        return -1;
    }
    // SAFETY: the scratch surface is `msaa_bytes` long and alive while the
    // backend is; no frame is in flight when a test calls this after glFinish.
    unsafe { core::ptr::write_bytes(g.msaa.cpu as *mut u8, 0, g.msaa_bytes as usize) };
    0
}

/// Is 4x multisampling on in this build/process?
pub fn msaa_on() -> bool {
    GC_MSAA_ENABLE || msaa_bits() != 0
}

/// Whether a 4x target of this size can be resolved: the resolve engine
/// takes widths in multiples of 16 (etnaviv aborts otherwise: "scribbling
/// over memory, or the GPU hanging") and, in source samples, heights in
/// multiples of 8 -- a target height in multiples of 4, so the window never
/// reaches past the target.
fn ms_resolvable(gl: &GlesDraw) -> bool {
    gl.target_w & 15 == 0 && gl.target_h & 3 == 0
}

/// The factor a multisampled draw's surfaces are scaled by (1 = none): the
/// colour scratch's ([`ms_via_scratch`]), the colour target's own when it
/// holds its samples ([`ms_in_place`]) and the depth image's, also of a 4x
/// draw with no colour surface ([`ms_depth_only`]).
fn ms_scale(gl: &GlesDraw) -> u32 {
    if (ms_colour_4x(gl) || ms_depth_only(gl)) && GC_MSAA_RASTERISE {
        2
    } else {
        1
    }
}

/// Is this a draw into a 4x framebuffer object that has no colour surface in
/// any slot (no colour attachment, or every draw buffer GL_NONE) and an
/// owned depth/stencil image? ES 3.0 requires such a framebuffer, and Mesa's
/// etnaviv draws it 4x: the sample count is the depth surface's where there
/// is no colour buffer (etnaviv_state.c, "MSAA setup": `MAX2(nr_samples_depth,
/// nr_samples_color)`), beside its dummy colour target.
///
/// "This draw is 4x" ([`ms_scale`]) and "this draw has a 4x colour scratch"
/// ([`ms_via_scratch`]) are two questions, and this draw answers yes to the
/// first only. It takes the multisample state ([`emit_msaa_state`],
/// [`msaa_extras`], [`late_depth_msaa`]) and its depth image in place at the
/// samples' size ([`owned_depth`]: the address and pitch of the 2 x 2
/// layout, super-tiled, SINGLE_BUFFER 2 by [`depth_only_super`]). It has no
/// scratch, no slot in msaa_fbo.rs's store, no reload and no resolve: the
/// colour surface is the dummy one with no components and a stride of 0
/// ([`ensure_no_colour_surface`]), and depth is never resolved by the GPU
/// (a depth blit reads each pixel's first sample on the CPU).
///
/// Host-tested only (tests/gc_ms_depth_only.rs); what the part draws with
/// these words is a board's to show.
fn ms_depth_only(gl: &GlesDraw) -> bool {
    fbo_draw(gl) && gl.target_gpu == 0 && gl.depth_owned_gpu != 0 && hw_target_list(gl).n == 1
}

/// Whether this draw renders into the scratch surface instead of the target:
/// a 4x framebuffer object the store keeps ([`fbo_draw`], [`fbo_4x`]), or,
/// with the knob, the window (and any other draw of more than one sample).
///
/// Never a target drawn in its own samples ([`ms_in_place`]): that draw has
/// no scratch, no slot in the store and no resolve.
fn ms_via_scratch(gl: &GlesDraw) -> bool {
    if fbo_draw(gl) {
        return !ms_in_place(gl) && fbo_4x(gl);
    }
    /* a 4x surface drawn in its own samples has no scratch either, top-down
     * (a window, which the knob's rule would take) or not ([`ms_surface`]) */
    !ms_surface(gl) && msaa_on() && gl.samples > 1 && ms_resolvable(gl)
}

/// "Drawn in place": is every colour target of this draw a 4x image that
/// holds its own samples, so that the pixel engine draws straight into it?
/// The framebuffer is a 4x one ([`fbo_draw`]), each target is owned
/// ([`slot_owned`]) and its size and format have a sample layout
/// ([`super::ms_colour::layout_of`]: one SUPER_TILED level of 2 x 2 texels a
/// pixel, Mesa etnaviv's multisampled resource). The format test matters: a
/// 4x RGBA16F renderbuffer is owned too, but as one TILED level of one
/// sample a pixel, drawn single-sampled ([`fbo_4x`]).
///
/// Such a draw takes the 4x scratch's words (`emit_pe_state`: the
/// super-tiled colour format, the samples' pitch, SINGLE_BUFFER by
/// [`single_buffer`]'s 4x arm, the multisample state) with the target's own
/// address, and nothing else of the scratch's. Targets 1 and up say the same
/// in the 8-RT bank ([`owned_mrt`]), each with its own address and pitch; a
/// draw buffer set to GL_NONE is no target ([`hw_target_list`]). There is no
/// slot in msaa_fbo.rs's store, no reload, no padded temporary and no resolve
/// where the stream ends. The samples stay where they were drawn, for the
/// next draw and for the resolve engine's averaging read (storage.rs).
///
/// Every 4x colour renderbuffer of such a size and format is such a target:
/// the GL core allocates it as this layout (gl/framebuffer.rs
/// `rb_ms_colour_samples`) and averages it only for a colour blit out of it,
/// through the read hook. A texture image has no samples.
/// [`ms_in_place_refusal`] has the lists of several targets that are not
/// drawn. Host-tested only (tests/gc_ms_inplace_draw.rs,
/// tests/gc_ms_inplace_mrt.rs, tests/gc_ms_colour_in_place.rs).
///
/// A 4x surface that owns its samples ([`ms_surface`]) is such a draw as
/// well, in both row orientations, and is the one kind that is resolved: its
/// samples are averaged into the surface's rows ([`MsSurface`]).
fn ms_in_place(gl: &GlesDraw) -> bool {
    ms_surface(gl) || fbo_draw(gl) && ms_sample_image(gl, 0) && ms_in_place_refusal(gl).is_none()
}

/// Is GL slot `slot` of the draw an owned image whose size and format have a
/// 4x sample layout ([`ms_in_place`]'s test of one target)?
fn ms_sample_image(gl: &GlesDraw, slot: u8) -> bool {
    let (w, h) =
        if slot == 0 { (gl.target_w, gl.target_h) } else { (gl.targets[slot as usize].w, gl.targets[slot as usize].h) };
    slot_owned(gl, slot) && super::ms_colour::layout_of(w, h, attachment_format(gl, slot)).is_some()
}

/// Why a draw of several colour targets with 4x images that hold their own
/// samples among them is refused, or `None`. Several are drawn in place
/// ([`ms_in_place`]) when every target is such an image and each another
/// image. Any other list would fall to the single-sampled TILED words
/// ([`owned_mrt`]) and write one sample a pixel over the samples.
///
/// The images may differ in size: each target has its own address and row
/// of samples ([`owned_mrt`]), and the draw is clipped to the area they
/// share ([`colour_area`]), as single-sampled targets are. An image beside
/// one without samples (a half float) is GL_FRAMEBUFFER_UNSUPPORTED before
/// it gets here (`framebuffer::gc_colour_list_ok`): the core has one sample
/// count for all targets of a draw (GL_MULTI_SAMPLE_CONFIG). So is one image
/// on two draw buffers; the refusal of it here is a guard.
fn ms_in_place_refusal(gl: &GlesDraw) -> Option<&'static str> {
    if !fbo_draw(gl) || one_target(gl) {
        return None;
    }
    let hw = hw_target_list(gl);
    let list = hw.list();
    if list.len() < 2 || !list.iter().any(|t| ms_sample_image(gl, t.slot)) {
        return None;
    }
    let image = |slot: u8| if slot == 0 { gl.target_gpu } else { gl.targets[usize::from(slot)].gpu };
    if !list.iter().all(|t| ms_sample_image(gl, t.slot)) {
        Some("a 4x colour target that holds its own samples beside one that does not")
    } else if list.iter().enumerate().any(|(i, t)| list[..i].iter().any(|o| image(o.slot) == image(t.slot))) {
        Some("one 4x colour image that holds its own samples on two draw buffers")
    } else {
        None
    }
}

/// A 4x draw that writes no colour, beside a 4x depth or stencil image, whose
/// colour target has one sample a pixel (a half float): the draw without that
/// target, so that it is drawn 4x into its depth image ([`ms_depth_only`]).
/// `None` for every other draw.
///
/// With every draw buffer GL_NONE the framebuffer is complete whatever its
/// colour images are, and the GL core still names attachment 0 as the frame's
/// target with an empty colour mask (`framebuffer::frame_attachment`). Kept,
/// that image would make the draw single-sampled beside a depth image of
/// four samples, which is refused ([`owned_depth`]). The target's size stays:
/// it limits the area as before.
fn ms_unwritten_target_out(gl: &GlesDraw) -> Option<GlesDraw> {
    let writes = gl.do_clear || gl.index_count != 0 && gl.color_mask != 0;
    if writes || !fbo_draw(gl) || !one_target(gl) || gl.depth_owned_gpu == 0 {
        return None;
    }
    if !slot_owned(gl, 0) || ms_sample_image(gl, 0) {
        return None;
    }
    let mut d = *gl;
    (d.target_gpu, d.target_id, d.target_gen, d.target_tiled) = (0, 0, 0, 0);
    d.target_cpu = core::ptr::null_mut();
    d.targets[0].gpu = 0;
    Some(d)
}

/// Has the draw the shape of a 4x surface that owns its samples: more than
/// one sample and rows to resolve into (`GlesDraw::target_resolve_gpu`)?
fn ms_surface_shape(gl: &GlesDraw) -> bool {
    gl.samples > 1 && gl.target_resolve_gpu != 0
}

/// A 4x surface that owns its samples (an EGL window, pbuffer or lent
/// surface; issue #24), as one of its draws names it with no field of its
/// own: `target_gpu` is the image of its samples ([`super::ms_colour`]: one
/// SUPER_TILED level of 2 x 2 samples a pixel, `target_tiled` bit 0),
/// `target_resolve_gpu` and `target_resolve_pitch` are the rows the surface
/// shows, reads and swaps, and `target_cpu` is the CPU view of those rows.
///
/// The pixel engine draws the samples in place ([`ms_in_place`]), top-down
/// (`flip_y`, the mirrored viewport: [`mirrors`]) or not, always with the
/// whole of the measured 4x state ([`msaa_extras`], [`single_buffer`]). The
/// resolve engine averages them 2 x 2 into the rows wherever the stream
/// stops drawing into the surface: before a draw into another target
/// (`draw_one`) and at the end of every kick (`frame_submit`), so a read, a
/// blit, a swap and glFinish find current rows once the kick has completed.
/// The room of that resolve is kept free from the surface's first draw in a
/// stream ([`ms_surface_begin`]). The samples are never stale, so nothing
/// is loaded back into them: there is no reload draw and no kept-sample
/// slot, as Mesa's etnaviv keeps a multisampled resource and resolves it
/// into the single-sampled one (etnaviv_rs.c `etna_try_rs_blit`).
///
/// The resolve engine writes windows of 16 x 4 pixels at an address of 64
/// bytes ([`MsSurface::direct`]). Rows it cannot write that way take the
/// padded temporary and the CPU copy of the rectangle ([`PadCopy`],
/// [`finish_pad_copy`]), which runs after the kick's fence: so leaving such
/// a surface ends the kick.
///
/// The GL core hands every multisampled default surface over this way
/// (gl/framebuffer.rs `WINDOW_SAMPLES`, gl/draw.rs `resolve_target`), in
/// every build. Host-tested only (tests/gc_ms_surface_draw.rs,
/// tests/gc_ms_surface.rs); XRGB8888's resolve format and a top-down
/// surface's picture are a board's to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MsSurface {
    /// The image of the samples and the surface's rows.
    samples: u32,
    rows: u32,
    /// The CPU view of the rows, as an address (0: none).
    rows_cpu: usize,
    /// Bytes from one of the rows to the next.
    pitch: u32,
    w: u32,
    h: u32,
    /// The `GLES_SURF_*` format of both.
    format: u8,
}

impl MsSurface {
    /// Does the resolve engine write the rows themselves: a window of its
    /// own alignment, which is then exactly the surface, at an address of
    /// its alignment?
    fn direct(&self) -> bool {
        msaa_hw::gc::rs_resolvable(self.w, self.h) && self.rows.is_multiple_of(super::ms_colour::DEST_ALIGN)
    }

    /// The bytes of the padded temporary of a surface that is not
    /// [`MsSurface::direct`].
    fn pad_bytes(&self) -> u32 {
        msaa_hw::gc::resolve_pad_bytes(self.w, self.h, super::ms_colour::BPP)
    }

    /// The resolve of the whole surface and the copy it leaves to the CPU:
    /// into the rows with none, or into the temporary at `pad` with the
    /// copy of the surface's rectangle. `None` when the resolve engine
    /// cannot do it ([`super::ms_colour::resolve_words`]).
    fn resolve(&self, pad: &OsalGpuMem) -> Option<(RsBlit, Option<PadCopy>)> {
        use super::ms_colour::{self, Dest, DestLayout, Rect};
        let l = ms_colour::layout_of(self.w, self.h, self.format)?;
        let win = ms_colour::window(&l, Rect { x: 0, y: 0, w: self.w, h: self.h })?;
        let (words, copy) = if self.direct() {
            let dst = Dest { gpu: self.rows, layout: DestLayout::Linear, pitch: self.pitch, rows: self.h };
            (ms_colour::resolve_words(&l, self.samples, win, &dst)?, None)
        } else {
            let pad_pitch = win.w * ms_colour::BPP;
            let pad_bytes = pad_pitch.checked_mul(win.h)?;
            if pad.cpu.is_null() || pad.gpu > u64::from(u32::MAX) || pad.size < pad_bytes as usize || self.rows_cpu == 0
            {
                return None;
            }
            let copy = PadCopy {
                src: pad.cpu as usize,
                src_pitch: pad_pitch,
                src_bytes: pad_bytes,
                dst: self.rows_cpu,
                dst_stride: self.pitch,
                row_bytes: self.w * ms_colour::BPP,
                rows: self.h,
            };
            (ms_colour::window_words(&l, self.samples, win, pad.gpu as u32)?, Some(copy))
        };
        let blit = RsBlit {
            config: words.config,
            src: words.src,
            src_stride: words.src_stride,
            dst: words.dst,
            dst_stride: words.dst_stride,
            w: words.window & 0xffff,
            h: words.window >> 16,
        };
        Some((blit, copy))
    }
}

/// Why a draw with the shape of a 4x surface ([`ms_surface_shape`]) cannot
/// be drawn in the surface's samples and resolved, or `None`. Such a draw is
/// refused, never drawn another way: every other path would write one sample
/// a pixel over the samples, or take the rows for a render resource's image.
fn ms_surface_refusal(gl: &GlesDraw) -> Option<&'static str> {
    use super::ms_colour;
    if !ms_surface_shape(gl) {
        return None;
    }
    if !one_target(gl) || !slot_owned(gl, 0) {
        return Some("a 4x surface whose samples are not one owned image");
    }
    let Some(l) = ms_colour::layout_of(gl.target_w, gl.target_h, gl.target_format) else {
        return Some("a 4x surface whose size or format has no sample layout");
    };
    if gl.target_gpu > u64::from(u32::MAX)
        || gl.target_resolve_gpu > u64::from(u32::MAX)
        || !gl.target_gpu.is_multiple_of(u64::from(l.align))
    {
        return Some("a 4x surface whose samples or rows the engines cannot address");
    }
    if gl.target_resolve_pitch < gl.target_w || gl.target_resolve_pitch > ms_colour::RS_STRIDE_MAX / ms_colour::BPP {
        return Some("a 4x surface whose row pitch does not hold its width or fit the resolve engine");
    }
    let t = ms_surface_of(gl);
    if t.direct() {
        /* the temporary is not looked at */
        if t.resolve(&OsalGpuMem::ZERO).is_none() {
            return Some("a 4x surface the resolve engine cannot average into its rows");
        }
    } else if t.rows_cpu == 0 {
        return Some("a 4x surface whose rows the resolve engine cannot write (16 x 4 pixels at 64 bytes) and that has no CPU view");
    }
    None
}

/// The [`MsSurface`] a draw of that shape names.
fn ms_surface_of(gl: &GlesDraw) -> MsSurface {
    MsSurface {
        samples: gl.target_gpu as u32,
        rows: gl.target_resolve_gpu as u32,
        rows_cpu: gl.target_cpu as usize,
        pitch: gl.target_resolve_pitch * super::ms_colour::BPP,
        w: gl.target_w,
        h: gl.target_h,
        format: gl.target_format,
    }
}

/// Is this a draw into a 4x surface that owns its samples ([`MsSurface`])?
fn ms_surface(gl: &GlesDraw) -> bool {
    ms_surface_shape(gl) && ms_surface_refusal(gl).is_none()
}

/// Before a draw into a 4x surface the stream has not drawn into since its
/// last resolve ([`MsSurface`]): the resolve is owed from here on, and its
/// words' room is kept free of the draws ([`RS_BLIT_WORDS`]), as the query's
/// suspend and the render resource's copy back keep theirs.
fn ms_surface_begin(gl: &GlesDraw) {
    if !ms_surface(gl) {
        return;
    }
    let t = ms_surface_of(gl);
    let g = g();
    if g.ms_surf_owed == Some(t) {
        return;
    }
    debug_assert!(g.ms_surf_owed.is_none(), "the surface before was left: `draw_one` resolved it");
    let w = &mut g.frames[g.cur].w;
    w.cap = w.cap.saturating_sub(RS_BLIT_WORDS);
    g.ms_surf_owed = Some(t);
}

/// The resolve the stream owes ([`GcState::ms_surf_owed`]): the surface's
/// samples averaged into its rows, in the room [`ms_surface_begin`] kept.
/// Returns the copy a padded resolve leaves for after the kick's fence.
fn ms_surface_settle() -> Option<PadCopy> {
    let g = g();
    let t = g.ms_surf_owed.take()?;
    let w = &mut g.frames[g.cur].w;
    w.cap += RS_BLIT_WORDS;
    let Some((blit, copy)) = t.resolve(&g.ms_pad) else {
        /* the draw checked both (`ms_surface_refusal`, `draw_one`) */
        glog_once!("yakogl/vivante: a 4x surface's resolve has no words or no temporary; its rows are not written");
        return None;
    };
    let at = w.used;
    emit_rs(w, &blit);
    debug_assert!(w.used - at == RS_BLIT_WORDS, "the resolve took the room kept for it");
    copy
}

/// Keep the room of the scratch's resolve ([`emit_resolve`], one
/// [`RS_BLIT_WORDS`]) free in the stream being recorded, once, from the
/// first draw into a 4x target with a scratch: `frame_submit` gives it back
/// before it writes the resolve. Without it the draws could fill the stream,
/// and the resolve was then cut short with nothing but a log line.
///
/// Called inside the draw's [`Mark`], as [`ext_begin`] and
/// [`ms_surface_begin`] are: the stream may hold less than this room when a
/// 4x target is entered from another one (the boundary asks for
/// [`TARGET_BOUNDARY_WORDS`] only). The draw then does not fit, and taking it
/// back gives the room back with it, so the kick that ends there keeps what
/// the stream owed before (an armed query's suspend).
fn ms_resolve_reserve() {
    let g = g();
    if g.ms_dest_gpu == 0 || g.ms_room || !g.recording {
        return;
    }
    let w = &mut g.frames[g.cur].w;
    w.cap = w.cap.saturating_sub(RS_BLIT_WORDS);
    g.ms_room = true;
}

/// Is the colour surface the pixel engine draws the super-tiled image of a
/// 4x target's samples: the scratch ([`ms_via_scratch`]) or the target's own
/// storage ([`ms_in_place`])?
fn ms_colour_4x(gl: &GlesDraw) -> bool {
    ms_via_scratch(gl) || ms_in_place(gl)
}

/// Is this a 4x draw without a scratch ([`ms_depth_only`], [`ms_in_place`])?
/// Its stream holds 4x state that no pending resolve stands for
/// (`GcState::ms_depth_open`).
fn ms_no_scratch(gl: &GlesDraw) -> bool {
    ms_depth_only(gl) || ms_in_place(gl)
}

/// A draw into a multisampled framebuffer object in a `msaa-fbo` build: more
/// than one sample and not mirrored (`flip_y` is the window's, never an
/// FBO's; gl/framebuffer.rs `fb_flip_y`). Such a draw renders 4x with the
/// whole of arm 19's state (bits 1 and 4 of `gc_debug_msaa`:
/// [`msaa_extras`], [`single_buffer`];
/// docs/notes/es3-msaa-renderbuffers.md (c3) "Gate", the one measured arm),
/// whatever the knob says: into its targets' own samples ([`ms_in_place`],
/// every 4x colour renderbuffer with a sample layout), or into a scratch of
/// the sample store (msaa_fbo.rs: a 4x pbuffer or lent surface, whose
/// storage is linear rows); or single-sampled when [`fbo_4x`] says it can do
/// neither. The window keeps the knob's rule.
fn fbo_draw(gl: &GlesDraw) -> bool {
    super::msaa_fbo::ON && gl.samples > 1 && !gl.flip_y
}

/// Can this FBO draw keep its samples ([`super::msaa_fbo::unsupported`])?
fn fbo_4x(gl: &GlesDraw) -> bool {
    super::msaa_fbo::unsupported(gl, hw_target_list(gl).n).is_none()
}

/// The scratch surface's pitch in bytes: twice the target's width, padded to
/// a 64-pixel supertile.
/// The row pitch of a single-sampled target `w` pixels wide: whole pixel
/// pairs, as the GL core stores every colour surface (gl/context.rs
/// `tex_pitch`: FBO storage, read-back, the sampler's stride, and the pitch
/// egl.rs requires of a native window). The pixel engine was told `w * bpp`,
/// one pixel short a row at an odd width, so every row of a 127-, 111- or
/// 55-wide dEQP fbo.render NPOT target landed one pixel further left than
/// the one before (a shear), read back and sampled at the stored pitch.
fn target_pitch(w: u32, bpp: u32) -> u32 {
    (w.wrapping_add(1) & !1) * bpp
}

fn ms_pitch(w: u32, bpp: u32) -> u32 {
    align_up(w * 2, 64) * bpp
}

pub use yakogl_core::gpu::vivante::DRAWS_WITHOUT_COLOUR;

pub use yakogl_core::gpu::vivante::NON_POWER_OF_TWO;

pub use yakogl_core::gpu::vivante::READS_LANE_Z_LITERALS;

pub use yakogl_core::gpu::vivante::line_width_range_of;

pub use yakogl_core::gpu::vivante::LINE_WIDTH_RANGE;

/// The line width a draw programs (`PA_LINE_WIDTH`, `PA_WIDE_LINE_WIDTH0/1`
/// take half of it). With `vivante-st` it is clamped to the built part's
/// [`LINE_WIDTH_RANGE`] ([1.0, 16.0] on the STM32MP257F, Q11): what the GL
/// core reports is what the hardware is asked to draw, while
/// `glGetFloatv(GL_LINE_WIDTH)` keeps the width as set (GL ES 2.0 6.1.2). Without it the GL
/// width is programmed as it was, so the i.MX8MP's streams do not change.
pub fn programmed_line_width(width: f32) -> f32 {
    if cfg!(feature = "vivante-st") {
        width.clamp(LINE_WIDTH_RANGE[0], LINE_WIDTH_RANGE[1])
    } else {
        width
    }
}

/// Bytes of the surface a draw with no colour target names: Mesa's etnaviv
/// dummy render target, 64x64 RGBA8 (etnaviv_screen.c:1144-1151, Mesa 26.2.1).
const NO_COLOUR_SURFACE_BYTES: usize = 64 * 64 * 4;

/// The colour surface for a draw with no colour target (`target_gpu` 0, a
/// depth/stencil-only framebuffer; `backend::DEPTH_ONLY_TARGETS`). The pixel
/// engine is given its address with no components and a stride of 0, so it
/// writes none of it, as etnaviv does for nr_cbufs == 0 (etnaviv_state.c:
/// 397-407). Allocated once, at the first such draw.
fn ensure_no_colour_surface() -> i32 {
    let g = g();
    if !g.no_colour.impl_.is_null() {
        return 0;
    }
    osal::gpu_alloc(GC_HEAP_DATA, NO_COLOUR_SURFACE_BYTES, OSAL_MEM_DATA, &mut g.no_colour)
}

fn ensure_msaa(w: u32, h: u32, bpp: u32) -> i32 {
    let g = g();
    let bytes = ms_pitch(w, bpp) * align_up(h * 2, 64);

    if !g.msaa.impl_.is_null() && bytes <= g.msaa_bytes {
        return 0;
    }
    if !g.msaa.impl_.is_null() {
        osal::gpu_free(&mut g.msaa);
    }
    if osal::gpu_alloc(GC_HEAP_DATA, bytes as usize, OSAL_MEM_DATA, &mut g.msaa) != 0 {
        return -1;
    }
    g.msaa_bytes = bytes;
    0
}

/// Make the padded resolve's temporary at least `bytes` long (`ms_pad`).
fn ensure_ms_pad(bytes: u32) -> i32 {
    let g = g();
    if !g.ms_pad.impl_.is_null() && bytes <= g.ms_pad_bytes {
        return 0;
    }
    if !g.ms_pad.impl_.is_null() {
        osal::gpu_free(&mut g.ms_pad);
        g.ms_pad_bytes = 0;
    }
    if osal::gpu_alloc(GC_HEAP_DATA, bytes as usize, OSAL_MEM_DATA, &mut g.ms_pad) != 0 {
        g.ms_pad = OsalGpuMem::ZERO;
        return -1;
    }
    g.ms_pad_bytes = bytes;
    0
}

/// A per-draw PS_MSAA_CONFIG for a multisampled draw: sample coverage on at
/// 16/16, the sample mask enabled and all four samples in it -- written,
/// where the context word leaves every one of these fields at the hardware's
/// default. Only with gc_debug_msaa bit 2. Not Mesa's: etnaviv 26.2.1 writes
/// only the alpha-to-coverage bits of this register ([`ps_msaa_config`]).
fn ps_msaa_config_written() -> u32 {
    let written = GC_PS_MSAA_SAMPLE_COVERAGE_MASK
        | GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_MASK
        | GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_FIELD
        | GC_PS_MSAA_SAMPLE_COVERAGE_INVERT
        | GC_PS_MSAA_SAMPLE_COVERAGE_INVERT_MASK
        | GC_PS_MSAA_SAMPLE_MASK_MASK
        | GC_PS_MSAA_SAMPLE_MASK_ENABLE_MASK
        | GC_PS_MSAA_SAMPLE_MASK_FIELD;
    (!(GC_PS_MSAA_ALPHA_TO_COVERAGE | GC_PS_MSAA_ALPHA_TO_COVERAGE_MASK) & !written)
        | GC_PS_MSAA_SAMPLE_COVERAGE
        | (16 << 20)
        | GC_PS_MSAA_SAMPLE_MASK_ENABLE
        | 0xf
}

/// The PS_MSAA_CONFIG word of a 4x draw: Mesa's (etnaviv_blend.c
/// `etna_blend_state_create`: every write mask set but alpha to coverage's,
/// and its bit when it is on), or the knob's fields
/// ([`ps_msaa_config_written`]) with the same bit.
fn ps_msaa_config(alpha_to_coverage: bool) -> u32 {
    let base = if msaa_bits() & 4 != 0 {
        ps_msaa_config_written()
    } else {
        !(GC_PS_MSAA_ALPHA_TO_COVERAGE | GC_PS_MSAA_ALPHA_TO_COVERAGE_MASK)
    };
    base | if alpha_to_coverage { GC_PS_MSAA_ALPHA_TO_COVERAGE } else { 0 }
}

/// The sample mask and alpha to coverage of a 4x draw. A clear quad shares
/// the `GlesDraw` of the draw it is fused with and takes neither: glClear
/// writes every sample (ES 3.0 4.2.3), as Mesa's blitter clears with the
/// sample mask `~0` and a blend state of its own.
fn coverage_state(d: &GcDraw) -> (u32, bool) {
    if d.is_clear {
        (0xf, false)
    } else {
        (u32::from(d.gl.sample_mask), d.gl.alpha_to_coverage)
    }
}

/// The sample configuration of a draw: single-sampled, or 4x with the draw's
/// sample mask, its alpha to coverage and the sample positions and centroid
/// table (the blob's values, by way of Mesa).
///
/// PS_MSAA_CONFIG is written for every 4x draw, so one without alpha to
/// coverage clears the bit of the one before it. A single-sampled draw does
/// not write it: a draw that leaves a 4x target starts a new stream
/// (`draw_one`), and [`emit_context_init`] clears the bit there. The dither
/// table goes out as one LOAD_STATE: written one by one the group would
/// outgrow its 48 words in dedup.rs.
fn emit_msaa_state(c: &mut GcCmd, d: &GcDraw) {
    const SAMPLES_4X: [u32; 3] = [0xeaa2_6e26, 0xe6ae_622a, 0xaaa2_2a22];
    const CENTROIDS_4X: [u32; 12] = [
        0x4a6e_2688,
        0x8888_88a2,
        0x8888_88ea,
        0x8888_88c6,
        0x4662_2a88,
        0x8888_88ae,
        0x8888_88e6,
        0x8888_88ca,
        0x262a_2288,
        0x8866_88a2,
        0x8888_66aa,
        0x6688_88a6,
    ];
    /* etnaviv_emit.c `etna_emit_state`, with the first alpha-to-coverage draw */
    const ALPHA_TO_COVERAGE_DITHER: [u32; 8] =
        [0x6e80_e680, 0x2ac4_2a4c, 0x15fb_5d3b, 0x9d73_91f7, 0x08e6_91f7, 0x4ca2_5d3b, 0xbf51_2a4c, 0x37d9_e680];

    if ms_scale(d.gl) <= 1 {
        c.state(GC_GL_MULTI_SAMPLE_CONFIG, GC_MSAA_SAMPLES_NONE | msaa_enables(0xf));
        return;
    }
    let (mask, alpha_to_coverage) = coverage_state(d);
    c.state(GC_GL_MULTI_SAMPLE_CONFIG, GC_MSAA_SAMPLES_4X | msaa_enables(mask));
    c.state(GC_PS_MSAA_CONFIG, ps_msaa_config(alpha_to_coverage));
    if alpha_to_coverage {
        c.state_multi(GC_PS_ALPHA_TO_COVERAGE_DITHER, &ALPHA_TO_COVERAGE_DITHER);
    }
    c.state(GC_RA_MULTISAMPLE_UNK00E04, 0);
    for (i, w) in SAMPLES_4X.iter().enumerate() {
        c.state(ra_multisample_unk00e10(i as u32), *w);
    }
    for (i, w) in CENTROIDS_4X.iter().enumerate() {
        c.state(ra_centroid_table(i as u32), *w);
    }
}

/* ---- the default-framebuffer flip study, OFF in every build ------------ */

/// A test knob for the gl_FragCoord flip study (RESULTS.md at 275bb1519,
/// "option (c)"), set by `gc_debug_set_flip_experiment` and 0 unless a test
/// asks. It and its setter exist only with the `test-knobs` feature; without
/// it the study is never on.
///
/// 1, `FLIP_STUDY_NEGATIVE_STRIDE`: a top-down target (the default
/// framebuffer, `flip_y`) is drawn BOTTOM-UP instead of through a mirrored
/// viewport: the colour surface starts at its last row with a negative
/// stride, and the viewport, scissor, clear clip, cull and front face treat
/// it as the unflipped target an FBO is. If the pixel engine takes a negative
/// stride, the picture is upright AND gl_FragCoord.y, dFdy and point sprites
/// are GL's, for nothing.
///
/// 2, `FLIP_STUDY_RS_COPY`: every frame ends with 100 resolve-engine
/// copies of its target into the scratch surface with RS_CONFIG_FLIP set,
/// then one plain copy back -- so the target reads back mirrored, and the
/// frame's fence time over 100 copies is the cost of a flip at present.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut gc_debug_flip_experiment: i32 = 0;

/// Set [`gc_debug_flip_experiment`] (gl_test's flip-study cases).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_flip_experiment(mode: i32) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(gc_debug_flip_experiment).write(mode) }
}

const FLIP_STUDY_NEGATIVE_STRIDE: i32 = 1;
const FLIP_STUDY_RS_COPY: i32 = 2;
/// Copies per frame in the RS arm: enough that the fence time is theirs.
const FLIP_STUDY_COPIES: u32 = 100;

/// `gc_debug_flip_experiment`'s value; 0 in a build without `test-knobs`.
fn flip_mode() -> i32 {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: single-threaded by contract; a plain read of an int only
        // the setter writes.
        unsafe { core::ptr::addr_of!(gc_debug_flip_experiment).read() }
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        0
    }
}

/// Is this draw's y mirrored by the viewport? `flip_y`, unless the flip
/// study draws the target bottom-up instead.
pub(super) fn mirrors(flip_y: bool) -> bool {
    flip_y && flip_mode() != FLIP_STUDY_NEGATIVE_STRIDE
}

/// Does the colour surface run upwards from its last row?
fn negative_stride(flip_y: bool) -> bool {
    flip_y && flip_mode() == FLIP_STUDY_NEGATIVE_STRIDE
}

/// One resolve-engine copy: the registers of an RS blit, with no tile
/// status (this backend runs none) and one pixel pipe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct RsBlit {
    /// RS_CONFIG: the formats, the tiling of each side, downsampling, flip.
    pub config: u32,
    pub src: u32,
    /// RS_SOURCE_STRIDE as written: a tiled layout's is given times four.
    pub src_stride: u32,
    pub dst: u32,
    /// RS_DEST_STRIDE as written.
    pub dst_stride: u32,
    /// The window, in source samples.
    pub w: u32,
    pub h: u32,
}

/// The words [`emit_rs`] writes: twenty-two one-register LOAD_STATEs of two
/// words each, the stall's two tokens among them.
const RS_BLIT_WORDS: u32 = 22 * 2;

/// Record `b`: the colour and depth caches flushed and the PE drained first,
/// so what the PE wrote before is in memory when the RS reads it
/// (etnaviv_rs.c:845-850), then the RS block in Mesa's order
/// (etna_submit_rs_state, etnaviv_rs.c:221-257, single buffer).
pub(super) fn emit_rs(c: &mut GcCmd, b: &RsBlit) {
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_COLOR | GC_FLUSH_DEPTH);
    c.stall(GC_SYNC_RA, GC_SYNC_PE);
    c.state(GC_RS_CONFIG, b.config);
    c.state(GC_RS_SOURCE_STRIDE, b.src_stride);
    c.state(GC_RS_DEST_STRIDE, b.dst_stride);
    c.state(rs_pipe_source_addr(0), b.src);
    c.state(rs_pipe_dest_addr(0), b.dst);
    c.state(rs_pipe_offset(0), 0);
    c.state(rs_pipe_offset(1), 0);
    c.state(GC_RS_WINDOW_SIZE, rs_window_width(b.w) | rs_window_height(b.h));
    c.state(rs_dither(0), 0xffff_ffff); /* dithering off */
    c.state(rs_dither(1), 0xffff_ffff);
    c.state(GC_RS_CLEAR_CONTROL, 0); /* a copy, not a fill */
    for i in 0..4 {
        c.state(rs_fill_value(i), 0);
    }
    c.state(GC_RS_EXTRA_CONFIG, 0);
    c.state(GC_RS_SINGLE_BUFFER, GC_RS_SINGLE_BUFFER_ENABLE);
    c.state(GC_RS_KICKER, GC_RS_KICKER_VALUE);
    c.state(GC_RS_SINGLE_BUFFER, 0);
}

/// One resolve-engine copy, linear A8R8G8B8 to linear A8R8G8B8, `flip`
/// setting RS_CONFIG_FLIP (etnaviv state_3d.xml.h: VIVS_RS_CONFIG_FLIP).
fn emit_rs_copy(c: &mut GcCmd, src: u32, dst: u32, w: u32, h: u32, flip: bool) {
    let fmt = GC_RS_FORMAT_A8R8G8B8;
    let config = rs_source_format(fmt) | rs_dest_format(fmt) | if flip { GC_RS_CONFIG_FLIP } else { 0 };
    emit_rs(c, &RsBlit { config, src, src_stride: w * 4, dst, dst_stride: w * 4, w, h });
}

/// The RS arm: [`FLIP_STUDY_COPIES`] flipped copies of the frame's target
/// into the scratch surface, then one plain copy back. A width the resolve
/// engine refuses (not a multiple of 16) is left alone and logged.
fn rs_flip_study(c: &mut GcCmd) {
    let g = g();
    let (w, h, target) = (g.target_w, g.target_h, g.target_gpu as u32);
    if target == 0 {
        return; /* no colour target: nothing to copy */
    }
    if w == 0 || h == 0 || w % 16 != 0 {
        glog_once!("yakogl/vivante: flip study: {}x{} is not a resolve-engine size; no copies", w, h);
        return;
    }
    if ensure_msaa(w, h, 4) != 0 {
        glog_once!("yakogl/vivante: flip study: no scratch surface for {}x{}", w, h);
        return;
    }
    let scratch = g.msaa.gpu as u32;
    for _ in 0..FLIP_STUDY_COPIES {
        emit_rs_copy(c, target, scratch, w, h, true);
    }
    emit_rs_copy(c, scratch, target, w, h, false);
}

/// The RS format of a multisampled resolve: R5G6B5 for an RGB565 target (etnaviv
/// `etna_compatible_rs_format`), A4R4G4B4 for other 16-bit ones, else A8R8G8B8.
fn ms_rs_format(surf_format: u8, bpp: u32) -> u32 {
    match (surf_format, bpp) {
        (GLES_SURF_RGB565, _) => GC_RS_FORMAT_R5G6B5,
        (_, 2) => GC_RS_FORMAT_A4R4G4B4,
        _ => GC_RS_FORMAT_A8R8G8B8,
    }
}

/// The copy a padded resolve leaves to the CPU (gc-msaa-pad): the target's
/// own `w` x `h` out of the linear temporary the RS wrote, into the storage,
/// once the kick that holds the resolve has completed ([`finish_pad_copy`]).
/// The resolve is a 4x target's, or the copy of a render resource back to
/// its image ([`ExtTarget`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct PadCopy {
    /// The temporary's CPU view and row pitch in bytes.
    src: usize,
    src_pitch: u32,
    /// Its bytes, for the cache invalidate.
    src_bytes: u32,
    /// The storage's CPU view and row pitch in bytes.
    dst: usize,
    dst_stride: u32,
    /// The rectangle: bytes a row, rows.
    row_bytes: u32,
    rows: u32,
}

/// Average the supertiled scratch surface back into the linear target, 2x2
/// samples to a pixel (see GC_MSAA_ENABLE for how this follows etnaviv).
///
/// A target whose size is not the RS's alignment (only a 4x framebuffer
/// object: the window's 4x needs one, `ms_resolvable`) is resolved over the
/// padded rectangle (`msaa_hw::gc::rs_resolve_extent`, as Mesa rounds the
/// window up within a resource's padding, etnaviv_rs.c:807-821) into the
/// linear temporary `ms_pad`, never into the storage, which has no padding:
/// a 119-wide window at the storage's pitch would write into the next row
/// and past the last one. The submit then copies the `w` x `h` rectangle
/// out ([`PadCopy`]). The PE drew with the real viewport and scissor, so
/// the padding columns and rows of the scratch hold nothing the copy keeps.
fn emit_resolve(c: &mut GcCmd) {
    let g = g();
    let src_pitch = ms_pitch(g.ms_dest_w, g.ms_dest_bpp);
    let mut dst_stride = g.ms_dest_stride;
    let fmt = ms_rs_format(g.ms_dest_surf, g.ms_dest_bpp);
    let (mut sw, mut sh) = (g.ms_dest_w * 2, g.ms_dest_h * 2);
    let mut dst = g.ms_dest_gpu as u32;
    g.ms_pad_copy = None;
    if g.ms_dest_owned {
        /* an owned level: the padded window lands in the level's own 16x4
         * padding, TILED, with no temporary (Mesa rounds the window up
         * within a resource's padding, etnaviv_rs.c:807-821); a tiled
         * destination's stride is given times four, with no TILING bit
         * (that one is the super-tiled form, etna_compile_rs_state) */
        let (ew, eh) = msaa_hw::gc::rs_resolve_extent(g.ms_dest_w, g.ms_dest_h);
        let config = rs_source_format(fmt)
            | rs_dest_format(fmt)
            | GC_RS_SOURCE_TILED
            | GC_RS_DEST_TILED
            | if GC_MSAA_RASTERISE { GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y } else { 0 };
        let src_stride = (src_pitch << 2) | GC_RS_SOURCE_STRIDE_TILING | GC_RS_SOURCE_STRIDE_SUPER_TILED_NEW;
        let src = g.ms_dest_scratch as u32;
        emit_rs(c, &RsBlit { config, src, src_stride, dst, dst_stride: dst_stride << 2, w: ew * 2, h: eh * 2 });
        return;
    }
    if !msaa_hw::gc::rs_resolvable(g.ms_dest_w, g.ms_dest_h) {
        let (w, h, bpp) = (g.ms_dest_w, g.ms_dest_h, g.ms_dest_bpp);
        let pad_pitch = msaa_hw::gc::resolve_pad_pitch(w, bpp);
        let pad_bytes = msaa_hw::gc::resolve_pad_bytes(w, h, bpp);
        if g.ms_dest_cpu == 0 || g.ms_pad.cpu.is_null() || g.ms_pad_bytes < pad_bytes {
            /* the draw set both up (`draw_one`); without them no window
             * the RS takes stays inside the storage */
            glog_once!("yakogl/vivante: a padded 4x resolve has no temporary or no CPU view; not resolved");
            return;
        }
        let (ew, eh) = msaa_hw::gc::rs_resolve_extent(w, h);
        (sw, sh) = (ew * 2, eh * 2);
        dst = g.ms_pad.gpu as u32;
        g.ms_pad_copy = Some(PadCopy {
            src: g.ms_pad.cpu as usize,
            src_pitch: pad_pitch,
            src_bytes: pad_bytes,
            dst: g.ms_dest_cpu,
            dst_stride,
            row_bytes: w * bpp,
            rows: h,
        });
        dst_stride = pad_pitch;
    }
    let config = rs_source_format(fmt)
        | rs_dest_format(fmt)
        | GC_RS_SOURCE_TILED
        | if GC_MSAA_RASTERISE { GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y } else { 0 };
    /* a tiled source's stride is given times four, with the supertile bits
     * (TS mode 0: this backend runs no tile status); the window is in
     * source samples */
    let src_stride = (src_pitch << 2) | GC_RS_SOURCE_STRIDE_TILING | GC_RS_SOURCE_STRIDE_SUPER_TILED_NEW;
    let src = g.ms_dest_scratch as u32;
    emit_rs(c, &RsBlit { config, src, src_stride, dst, dst_stride, w: sw, h: sh });
}

/// The copy a padded resolve left ([`PadCopy`]), once `fence` (the kick
/// holding the resolve) has completed: the target's `w` x `h` from the
/// temporary into the storage, nothing else of the storage written. It runs
/// right after the submit, before anything else can be recorded, so no later
/// job, CPU reader or reload draw (which samples the storage) sees the
/// storage before it. Non-zero when that wait failed: the target was not
/// written, and the submit's caller reports it ([`frame_submit`]).
fn finish_pad_copy(copy: PadCopy, fence: i64) -> i32 {
    let rc = wait_fence(fence);
    if rc != 0 {
        glog_once!("yakogl/vivante: the wait for a padded resolve failed; its target is not written");
        return rc;
    }
    let PadCopy { src, src_pitch, src_bytes, dst, dst_stride, row_bytes, rows } = copy;
    let dst_bytes = (rows.saturating_sub(1) * dst_stride + row_bytes) as usize;
    // SAFETY: `src` is the live `ms_pad` mapping of at least `src_bytes`
    // (`emit_resolve` checked), `dst` the CPU view of the storage the GL core
    // gave for this target, `rows` rows of `dst_stride` with the last one
    // `row_bytes` long (`target_pitch` x `target_h`); the kick that wrote
    // `src` has completed and nothing else writes either until this returns.
    unsafe {
        osal::cache_invd(src as *mut c_void, src_bytes as usize);
        /* the storage too: a line the copy writes in part goes back whole,
         * and what it holds beside the rectangle must be memory's */
        osal::cache_invd(dst as *mut c_void, dst_bytes);
        let from = core::slice::from_raw_parts(src as *const u8, src_bytes as usize);
        let to = core::slice::from_raw_parts_mut(dst as *mut u8, dst_bytes);
        if !msaa_hw::gc::copy_resolved_rect(
            from,
            src_pitch as usize,
            to,
            dst_stride as usize,
            row_bytes as usize,
            rows as usize,
        ) {
            glog_once!("yakogl/vivante: a padded resolve does not fit its temporary; its target is not written");
            return 0;
        }
        osal::cache_flush(dst as *mut c_void, dst_bytes);
    }
    0
}

/// The reload quad's corners in clip space (x, y, z, w): a triangle strip
/// over the whole target, as the mipmap quad's (mipmap.rs `QUAD`).
static RELOAD_QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// The draw that starts a 4x framebuffer object's job from its resolved
/// storage in every sample (`msaa_hw::gc::SampleLoad::Broadcast`): the RS
/// has no upsample (`msaa_hw::gc::RS_CAN_UPSAMPLE`), so the storage
/// (`target_gpu`, which the job before resolved into) is drawn as a texture
/// into the target's scratch at 4x, one fragment a pixel writing all four of
/// its samples, as Mesa's blitter does for a single-sampled source. Built as
/// mipmap.rs's `record_level` (the quad vertex program, `mipgen.frag`
/// sampling at `gl_FragCoord.xy * u_scale`, `scale` = 1 / the target's size)
/// with the forms of `msaa_hw::gc::reload_draw`: a nearest one-level
/// CLAMP_TO_EDGE sampler, so each pixel reads its own texel back; no depth,
/// stencil, blend or scissor, every channel. `None` without the programs.
/// Recorded by `record` directly, never through `draw_one`: it takes the
/// depth surface and the frame of the draw it comes before.
fn reload_draw(gl: &GlesDraw, scale: &[f32; 2]) -> Option<GlesDraw> {
    let r = msaa_hw::gc::reload_draw(gl.target_format)?;
    let g = g();
    if g.mipgen_ps_code.impl_.is_null() || g.clear_vs_code.impl_.is_null() {
        return None;
    }
    let vs = clear_vs();
    let (w, h) = (gl.target_w, gl.target_h);
    let pitch = crate::backend::draw_pitch(gl);
    let bpp = gles_surf_bytes_per_pixel(gl.target_format);
    let mut d = GlesDraw::ZERO;
    d.target_gpu = gl.target_gpu;
    d.target_w = w;
    d.target_h = h;
    d.target_format = r.target_format;
    d.target_alpha_bits = 8;
    d.target_pitch = gl.target_pitch;
    d.target_cpu = gl.target_cpu;
    d.targets[0] = GlesDrawTarget { gpu: gl.target_gpu, w, h, format: r.target_format, out_shift: 0 };
    d.num_targets = 1;
    d.samples = r.samples;
    d.sample_mask = 0xf;
    d.prim = GLES_PRIM_TRI_STRIP;
    d.index_count = 4;
    d.instance_count = 1;
    d.vs = vs;
    d.fs = super::mipmap::mipgen_ps();
    d.vs_usc_gpu = g.clear_vs_code.gpu;
    d.fs_usc_gpu = g.mipgen_ps_code.gpu;
    d.attribs[0] = GlesAttrib {
        vi_reg: vs.viv.in_[0].reg,
        components: 4,
        format: GLES_ATTRIBF_FLOAT32,
        normalized: 0,
        stride: 16,
        offset: 0,
        buffer_gpu: 0,
        cpu: RELOAD_QUAD.as_ptr() as *const c_void,
        cpu_bytes: core::mem::size_of_val(&RELOAD_QUAD) as u32,
        per_instance: 0,
        divisor: 0,
        buffer_bytes: 0,
    };
    d.num_attribs = 1;
    d.fs_uniform_cpu = scale.as_ptr() as *const c_void;
    d.fs_uniform_dwords = 2;
    d.textures[0] = GlesTextureBind {
        unit: 0,
        format: r.tex_format,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: gl.target_gpu,
        width: w,
        height: h,
        stride_texels: pitch,
        bytes: pitch.wrapping_mul(h).wrapping_mul(bpp),
        linear_filter: msaa_hw::gc::RELOAD_LINEAR_FILTER,
        min_linear: msaa_hw::gc::RELOAD_LINEAR_FILTER,
        mip_filter: 0,
        mip_levels: 1,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        bgra: r.bgra,
        ..GlesTextureBind::ZERO
    };
    if owned_target(gl) {
        /* an owned level is read as what it is: a one-level owned 2D
         * texture at the level's start, TILED with the layout's 16x4
         * padding (`owned::layout_of` gives a level its row from its width
         * alone, so the place of the level in its own texture does not
         * matter) */
        let layout = super::owned::layout_of(GLES_TEXTYPE_2D, r.tex_format, w, h, 1, 1)?;
        d.textures[0].owned = 1;
        d.textures[0].bytes = layout.bytes;
    }
    d.num_textures = 1;
    d.viewport = msaa_hw::gc::reload_viewport(w, h);
    d.depth_range = [0.0, 1.0];
    d.depth_func = GLES_CMP_ALWAYS;
    d.cull = GLES_CULL_NONE;
    d.color_mask = 0xf;
    d.color_write = true;
    d.line_width = 1.0;
    Some(d)
}

/* ---- fixed-function state ----------------------------------------------- */

/// `shc_blend_factor` (what gl/draw.rs resolved) -> PE_ALPHA_CONFIG codes.
fn blend_factor(f: u8) -> u32 {
    match f as u32 {
        SHC_BF_ONE => GC_BLEND_ONE,
        SHC_BF_SRC_COLOR => GC_BLEND_SRC_COLOR,
        SHC_BF_SRC_ALPHA => GC_BLEND_SRC_ALPHA,
        SHC_BF_DST_ALPHA => GC_BLEND_DST_ALPHA,
        SHC_BF_DST_COLOR => GC_BLEND_DST_COLOR,
        SHC_BF_SRC_ALPHA_SATURATE => GC_BLEND_SRC_ALPHA_SATURATE,
        SHC_BF_CONST_COLOR => GC_BLEND_CONSTANT_COLOR,
        SHC_BF_CONST_ALPHA => GC_BLEND_CONSTANT_ALPHA,
        SHC_BF_ZERO => GC_BLEND_ZERO,
        SHC_BF_INV_SRC_COLOR => GC_BLEND_ONE_MINUS_SRC_COLOR,
        SHC_BF_INV_SRC_ALPHA => GC_BLEND_ONE_MINUS_SRC_ALPHA,
        SHC_BF_INV_DST_ALPHA => GC_BLEND_ONE_MINUS_DST_ALPHA,
        SHC_BF_INV_DST_COLOR => GC_BLEND_ONE_MINUS_DST_COLOR,
        SHC_BF_INV_CONST_COLOR => GC_BLEND_ONE_MINUS_CONSTANT_COLOR,
        SHC_BF_INV_CONST_ALPHA => GC_BLEND_ONE_MINUS_CONSTANT_ALPHA,
        _ => GC_BLEND_ONE,
    }
}

/// `shc_blend_func` and `gles_cmp` already hold the hardware's codes
/// (add/subtract/reverse subtract/min/max, and never..always).
fn stencil_op(op: GlesStencilOp) -> u32 {
    match op {
        GLES_SOP_ZERO => GC_STENCIL_OP_ZERO,
        GLES_SOP_REPLACE => GC_STENCIL_OP_REPLACE,
        GLES_SOP_INCR_SAT => GC_STENCIL_OP_INCR,
        GLES_SOP_DECR_SAT => GC_STENCIL_OP_DECR,
        GLES_SOP_INVERT => GC_STENCIL_OP_INVERT,
        GLES_SOP_INCR_WRAP => GC_STENCIL_OP_INCR_WRAP,
        GLES_SOP_DECR_WRAP => GC_STENCIL_OP_DECR_WRAP,
        _ => GC_STENCIL_OP_KEEP,
    }
}

fn prim_type(p: GlesPrim) -> u32 {
    match p {
        GLES_PRIM_TRI_STRIP => GC_PRIM_TRIANGLE_STRIP,
        GLES_PRIM_TRI_FAN => GC_PRIM_TRIANGLE_FAN,
        GLES_PRIM_LINES => GC_PRIM_LINES,
        GLES_PRIM_LINE_STRIP => GC_PRIM_LINE_STRIP,
        GLES_PRIM_LINE_LOOP => GC_PRIM_LINE_LOOP,
        GLES_PRIM_POINTS => GC_PRIM_POINTS,
        _ => GC_PRIM_TRIANGLES,
    }
}

/// The render area the draw's colour targets share, in pixels from their
/// common origin: the smallest width and the smallest height of all of them
/// (ES 3.0 4.4.4.2 lets them differ in size). The core has one SE scissor
/// and clip for every target, so a draw and a clear are clipped to it, as
/// Mesa limits the framebuffer to its smallest attachment
/// (st_atom_framebuffer.c:61-69, :196-198), and no target is written past
/// its own storage.
fn colour_area(gl: &GlesDraw) -> (u32, u32) {
    hw_target_list(gl).list().iter().filter(|t| t.slot != 0).fold((gl.target_w, gl.target_h), |(w, h), t| {
        let a = gl.targets[t.slot as usize];
        (w.min(a.w), h.min(a.h))
    })
}

/// Does a clear of the whole render area cover the whole depth/stencil
/// image? Not when the image is larger than a colour target: the part past
/// the area keeps its contents.
fn area_covers_ds(gl: &GlesDraw) -> bool {
    let (w, h) = colour_area(gl);
    gl.ds_w <= w && gl.ds_h <= h
}

/// The clipping rectangle of a CLEAR quad: the whole render area
/// ([`colour_area`]), narrowed by the scissor only when the GL core asked for
/// it (`clear_quad`).
///
/// A clear is not a draw. GL's glClear ignores the viewport altogether, and
/// the scissor box that applies to it is the one in force when glClear was
/// called -- not the one the draw it was fused into happens to have. The GL
/// core resolves both: a clear the background object cannot carry out arrives
/// as a `clear_quad` with its own scissor box, and any other clear arrives
/// with the scissor off and covers the area.
fn clear_clip_rect(d: &GlesDraw) -> [i32; 4] {
    let (w, h) = colour_area(d);
    let (w, h) = (w as i32, h as i32);
    if !d.clear_quad || !d.scissor {
        return [0, 0, w, h];
    }
    let (sx0, sy0) = (d.scissor_rect[0], d.scissor_rect[1]);
    let (sx1, sy1) = (sx0.saturating_add(d.scissor_rect[2]), sy0.saturating_add(d.scissor_rect[3]));
    let (mut y0, mut y1) = (sy0, sy1);
    if mirrors(d.flip_y) {
        let h = d.target_h as i32;
        let t = h - sy1;
        y1 = h - sy0;
        y0 = t;
    }
    let x0 = sx0.clamp(0, w);
    let x1 = sx1.clamp(x0, w);
    let y0c = y0.clamp(0, h);
    let y1c = y1.clamp(y0c, h);
    [x0, y0c, x1, y1c]
}

/// The clipping rectangle: the viewport, narrowed by the scissor, clamped to
/// the render area ([`colour_area`]). GL's window origin is bottom-left; a
/// top-down target (the window surface) needs the y range mirrored, which is
/// what `flip_y` says.
fn clip_rect(d: &GlesDraw) -> [i32; 4] {
    let (mut x0, mut y0) = (d.viewport[0], d.viewport[1]);
    let (mut x1, mut y1) = (x0 + d.viewport[2], y0 + d.viewport[3]);

    if d.scissor {
        let (sx0, sy0) = (d.scissor_rect[0], d.scissor_rect[1]);
        let (sx1, sy1) = (sx0 + d.scissor_rect[2], sy0 + d.scissor_rect[3]);

        x0 = x0.max(sx0);
        y0 = y0.max(sy0);
        x1 = x1.min(sx1);
        y1 = y1.min(sy1);
    }
    if mirrors(d.flip_y) {
        let h = d.target_h as i32;
        let t = h - y1;

        y1 = h - y0;
        y0 = t;
    }
    /* Every bound into the target, the lower ones as well: the SE takes
     * them as 16.16 (`x << 16` in a u32), so a box wholly right of or above
     * the target with x or y at 65536 or more wrapped -- 70000 became column
     * 4464, and 65546 would have been column 10, inside the target, for a
     * draw GL says is scissored away. Clamped, a box wholly outside is an
     * empty rectangle at the edge, which the clear's rectangle already was. */
    let (w, h) = colour_area(d);
    let (w, h) = (w as i32, h as i32);
    x0 = x0.clamp(0, w);
    y0 = y0.clamp(0, h);
    x1 = x1.clamp(x0, w);
    y1 = y1.clamp(y0, h);
    [x0, y0, x1, y1]
}

/* ---- the state block ---------------------------------------------------- */

fn emit_vertex_elements(c: &mut GcCmd, d: &GcDraw) {
    let n = (d.num_elems as usize).min(GC_MAX_VERTEX_ELEMENTS);
    let mut cfg0 = [0u32; GC_MAX_VERTEX_ELEMENTS];
    let mut cfg1 = [0u32; GC_MAX_VERTEX_ELEMENTS];
    let mut scale = [0u32; GC_MAX_VERTEX_ELEMENTS];

    for i in 0..n {
        let e = &d.elems[i];

        cfg0[i] = attrib_type(e.type_ as u32)
            | attrib_endian(0)
            | attrib_stream(e.stream as u32)
            | attrib_num(e.components as u32)
            | attrib_normalize(e.normalize as u32)
            | attrib_start(e.start as u32);
        cfg1[i] = attrib_end(e.end as u32) | if e.nonconsecutive { GC_ATTRIB_NONCONSECUTIVE } else { 0 };
        /* the integer 1 for a pure-integer element, which the fetch passes
         * on as an integer; 1.0f for every other one, which it converts to
         * float (Mesa 26.2.1 etnaviv_state.c:777-780) */
        scale[i] = if attrib_type_is_integer(e.type_) { 1 } else { 1.0f32.to_bits() };
    }
    c.state_multi(nfe_generic_attrib_config0(0), &cfg0[..n]);
    c.state_multi(nfe_generic_attrib_scale(0), &scale[..n]);
    c.state_multi(nfe_generic_attrib_config1(0), &cfg1[..n]);
}

fn emit_streams(c: &mut GcCmd, d: &GcDraw) {
    let n = (d.num_streams as usize).min(GC_MAX_VERTEX_ELEMENTS);

    for (i, s) in d.streams.iter().enumerate().take(n) {
        c.state(nfe_vertex_streams_base_addr(i as u32), s.gpu as u32);
    }
    for (i, s) in d.streams.iter().enumerate().take(n) {
        c.state(nfe_vertex_streams_control(i as u32), vertex_stream_stride(s.stride));
    }
    for (i, s) in d.streams.iter().enumerate().take(n) {
        c.state(nfe_vertex_streams_vertex_divisor(i as u32), s.divisor);
    }
}

/// Viewport, scissor and the rasteriser: registers 0x00a00..0x00e08.
fn emit_raster_state(c: &mut GcCmd, d: &GcDraw) {
    let gl = d.gl;
    /* A CLEAR IS NOT A DRAW, and this is where the difference is easiest to
     * lose. glClear is a full-screen quad here, written in clip space
     * (-1..1); the viewport transform maps clip space onto the viewport
     * rectangle. So putting a clear through the application's viewport
     * shrinks it to that rectangle and leaves the rest of the surface
     * standing -- which is what the board measured: a 32x32 viewport on a
     * 64x64 surface left 3072 of 4096 pixels untouched, first at (32,0)
     * (cts-runner clear_viewport probe, both pairs,
     * glGetError 0).
     *
     * ES 2.0 3.7.3 lists what affects a clear -- the scissor test, the
     * colour mask and the write masks -- and the viewport is not among them,
     * which follows from what a viewport IS: it transforms vertices, and a
     * clear has none of its own. The quad is this backend's implementation
     * detail and must not become visible through it.
     *
     * The scissor still applies, and does so through the clipping rectangle
     * (`clear_clip_rect`), not through this transform. */
    let vp = if d.is_clear { [0, 0, gl.target_w as i32, gl.target_h as i32] } else { gl.viewport };
    let half_w = vp[2] as f32 * 0.5;
    let mut half_h = vp[3] as f32 * 0.5;
    let cx = vp[0] as f32 + half_w;
    let mut cy = vp[1] as f32 + half_h;
    /* A clear quad carries GL's window-space clear depth, which is already
     * in 0..1: putting it through the application's glDepthRangef as well
     * would map it twice. */
    let (near, far) = if d.is_clear { (0.0, 1.0) } else { (gl.depth_range[0], gl.depth_range[1]) };

    /* GL's bottom-left window origin against a top-down target */
    if mirrors(gl.flip_y) {
        cy = gl.target_h as f32 - cy;
        half_h = -half_h;
    }
    let (half_w, half_h, cx, cy) = vp_scaled(gl, half_w, half_h, cx, cy);
    c.state_fixp(GC_PA_VIEWPORT_SCALE_X, f2fixp(half_w));
    c.state_fixp(GC_PA_VIEWPORT_SCALE_Y, f2fixp(half_h));
    /* The GPU maps clip z 0..1 to the depth range, GL maps -1..1: fold the
     * halving into the scale and the bias into the offset. */
    c.state(GC_PA_VIEWPORT_SCALE_Z, (far - near).to_bits());
    c.state_fixp(GC_PA_VIEWPORT_OFFSET_X, f2fixp(cx));
    c.state_fixp(GC_PA_VIEWPORT_OFFSET_Y, f2fixp(cy));
    c.state(GC_PA_VIEWPORT_OFFSET_Z, near.to_bits());

    c.state(GC_PA_LINE_WIDTH, (programmed_line_width(gl.line_width) * 0.5).to_bits());
    c.state(GC_PA_POINT_SIZE, 0.5f32.to_bits());
    /* PROVOKING_VERTEX_LAST because GL's provoking vertex is the last one, and
     * a flat-shaded varying takes its value from that vertex. Mesa sets it
     * unconditionally for the same reason; this backend never did, so its
     * PA_SYSTEM_MODE read 0x10 against Mesa's 0x11 in the golden diff.
     *
     * GLSL ES 1.00 has no `flat`; the table's flat inputs are gl_test case
     * 89's (es300/flatlast: the flat colour of each triangle's last
     * vertex), the one case behind it. */
    c.state(GC_PA_SYSTEM_MODE, GC_PA_SYSTEM_MODE_HALF_PIXEL_CENTER | GC_PA_SYSTEM_MODE_PROVOKING_VERTEX_LAST);

    c.state(GC_PA_ATTRIBUTE_ELEMENT_COUNT, pa_attribute_element_count_count(super::shader::pa_attribute_rows(d.fs)));

    let shade = if !d.is_clear && flat_shade_model(d.fs) {
        GC_PA_CONFIG_SHADE_MODEL_FLAT
    } else {
        GC_PA_CONFIG_SHADE_MODEL_SMOOTH
    };
    let mut pa_config = GC_PA_CONFIG_FILL_SOLID | shade | GC_PA_CONFIG_WIDE_LINE;
    if !d.is_clear {
        /*
         * Mirror the culled winding for a target that is NOT flipped.
         *
         * The rasteriser's screen space runs y down. The window surface is
         * top-down, so the viewport flip puts it in exactly that space and the
         * winding needs no correction. An FBO is not flipped: it keeps GL's
         * y-up, which is upside down to the rasteriser, and its winding comes
         * out reversed -- so it is the un-flipped target that needs the
         * mirror.
         *
         * This was here with the polarity the other way round, which made
         * gl_test case 4's first check cull a triangle that should have been
         * drawn. Removing it altogether fixed checks 1 to 4 and left check 5,
         * the same test against an FBO, still failing -- and the golden stream
         * says why: for identical GL calls into an FBO, Mesa emits
         * CULL_FACE_CCW where this backend emitted CW.
         *
         *     ours  PA_CONFIG 0x00412100   CULL_FACE_CW
         *     Mesa  PA_CONFIG 0x00412200   CULL_FACE_CCW
         */
        let cull = if mirrors(gl.flip_y) {
            gl.cull
        } else {
            match gl.cull {
                GLES_CULL_CW => GLES_CULL_CCW,
                GLES_CULL_CCW => GLES_CULL_CW,
                other => other,
            }
        };
        pa_config |= match cull {
            GLES_CULL_CW => GC_PA_CONFIG_CULL_FACE_CW,
            GLES_CULL_CCW => GC_PA_CONFIG_CULL_FACE_CCW,
            _ => GC_PA_CONFIG_CULL_FACE_OFF,
        };
        if d.vs.viv.vs_pointsize_out_reg != SHC_VIV_NO_REG {
            pa_config |= GC_PA_CONFIG_POINT_SIZE_ENABLE;
        }
        /* A point is rasterised as a sprite (ES always does) and the
         * rasteriser generates the coordinate only when the fragment shader
         * reads it: Mesa's etnaviv sets POINT_SPRITE_ENABLE from the
         * rasteriser state and clears it for a fragment shader with no point
         * coordinate input (etnaviv_rasterizer.c:51, etnaviv_shader.c:197-198). */
        if super::shader::reads_point_coord(d.fs) {
            pa_config |= GC_PA_CONFIG_POINT_SPRITE_ENABLE;
        }
    }
    c.state(GC_PA_CONFIG, pa_config);
    let half_width = programmed_line_width(gl.line_width) * 0.5;
    c.state(GC_PA_WIDE_LINE_WIDTH0, half_width.to_bits());
    c.state(GC_PA_WIDE_LINE_WIDTH1, half_width.to_bits());

    let mut clip = if d.is_clear { clear_clip_rect(gl) } else { clip_rect(gl) };
    /* a depth image smaller than the colour target: the render area is
     * their intersection (Mesa's st_atom_framebuffer.c:61-69, :196-198), so
     * the PE never addresses depth past the image's rows and columns */
    if gl.depth_owned_gpu != 0 && gl.ds_w != 0 && gl.ds_h != 0 {
        clip[2] = clip[2].min(gl.ds_w as i32).max(clip[0]);
        clip[3] = clip[3].min(gl.ds_h as i32).max(clip[1]);
    }
    let clip = clip_scaled(gl, clip);
    c.state_fixp(GC_SE_SCISSOR_LEFT, (clip[0] as u32) << 16);
    c.state_fixp(GC_SE_SCISSOR_TOP, (clip[1] as u32) << 16);
    c.state_fixp(GC_SE_SCISSOR_RIGHT, ((clip[2] as u32) << 16) + GC_SE_SCISSOR_MARGIN_RIGHT);
    c.state_fixp(GC_SE_SCISSOR_BOTTOM, ((clip[3] as u32) << 16) + GC_SE_SCISSOR_MARGIN_BOTTOM);
    let offset = gl.polygon_offset && !d.is_clear;
    c.state(GC_SE_DEPTH_SCALE, if offset { gl.polygon_offset_factor } else { 0.0 }.to_bits());
    /* the units are scaled by the depth buffer's resolution, like Mesa's
     * depth_mrd for a 24-bit buffer */
    c.state(GC_SE_DEPTH_BIAS, if offset { gl.polygon_offset_units * 2.0 / 16777215.0 } else { 0.0 }.to_bits());
    c.state(GC_SE_CONFIG, 0);
    c.state_fixp(GC_SE_CLIP_RIGHT, ((clip[2] as u32) << 16) + GC_SE_CLIP_MARGIN);
    c.state_fixp(GC_SE_CLIP_BOTTOM, ((clip[3] as u32) << 16) + GC_SE_CLIP_MARGIN);
}

/// The constant blend colour's B and G halves (PE_ALPHA_COLOR_EXT0, and each
/// further target's PE_HALTI5_RT_ALPHA_COLOR_EXT0).
fn blend_color_ext0(gl: &GlesDraw) -> u32 {
    f2half(gl.blend_color[0]) | (f2half(gl.blend_color[1]) << 16)
}

/// The constant blend colour's R and A halves (PE_ALPHA_COLOR_EXT1, and each
/// further target's PE_HALTI5_RT_ALPHA_COLOR_EXT1).
fn blend_color_ext1(gl: &GlesDraw) -> u32 {
    f2half(gl.blend_color[2]) | (f2half(gl.blend_color[3]) << 16)
}

/// Depth, stencil, blending and the colour surface: registers
/// 0x01400..0x014bc.
fn emit_pe_state(c: &mut GcCmd, d: &GcDraw, depth_stride: u32, depth_addr: u32) {
    let gl = d.gl;
    /* Depth and stencil as pe_zs.rs says: a clear tests ALWAYS and writes
     * depth only when it clears it; a draw writes only with the test on (GL
     * 4.1.5); and with no depth or stencil attachment the pixel engine skips
     * the stage (DISABLE_ZS), clears included, as Mesa's draws there do. A
     * colour-only clear into a target with an attachment tests ALWAYS and
     * writes nothing: the route-3 cluster clears its window's colour every
     * frame (2026-11-04). */
    let zs = draw_zs(d);
    let depth_func = match zs.depth_func {
        ZsFunc::Always => GLES_CMP_ALWAYS,
        ZsFunc::Gl => gl.depth_func,
    };
    /* A colour format with no alpha (GL_RGB, GL_RGB565) reads alpha 1 (ES 2.0
     * 4.3.1), and its storage is RGBA8 here: a draw leaves the alpha byte as
     * the clear wrote it -- 1, the GL core rounds a clear's alpha to the
     * format's 0 bits -- instead of storing the fragment's. The PowerVR does
     * the same with the PBE's swizzle (`target_alpha_bits`). Without it the
     * fragment's alpha stayed in the byte and a GL_RGB texture rendered into
     * and sampled afterwards read it (dEQP fbo.render.depth.tex2d_rgb_*). */
    let no_alpha = if !d.is_clear && gl.target_alpha_bits == 0 { 0x7 } else { 0xf };
    /* ...and a clear of such a target writes its alpha (1) whatever the mask:
     * the channel is not there for GL, so a masked clear leaving the byte as
     * it was would only let an old value survive */
    let clear_alpha = if gl.target_alpha_bits == 0 { 0x8 } else { 0 };
    /* Both describe the frame target alone (`target_alpha_bits` is draw slot
     * 0's), so `rt_mask` applies them to slot 0 only: the other draw buffers
     * keep the application's alpha. Applied to every target, an R/RG/RGB
     * attachment 0 left every other target's alpha unwritten (an RGBA32I/UI
     * B,A plane's A too): dEQP-GLES3 fragment_out.random.0/11/17/27/31/33/
     * 41/43/64/71/72 on the X2 (issue #24, tests/gc_fragout_random.rs).
     * A later draw buffer takes the same two rules from its own format
     * (`alpha_absent`, tests/gc_mrt_alpha_mask.rs). */
    let (slot0_and, slot0_or) = if d.is_clear { (0xf, clear_alpha) } else { (no_alpha, 0) };
    let color_mask = if d.is_clear { clear_components(gl, d.clear_color) } else { gl.color_mask as u32 };
    /* A clear writes only the draw buffers `clear_target_mask` names
     * (glClearBuffer(GL_COLOR, n)): RT n's channels are its mask or none. */
    /* ...and an R8 or RG8 texture held as RGBA8888 keeps the green and blue
     * it lacks at 0 (`narrow_rt`): out of a draw's mask, and out of a clear's
     * when the clear has several targets (one target's clear value has 0
     * there, `narrow_rt::clear_value`) */
    let targets = hw_target_list(gl).n;
    let apart = clear_alpha_of(gl) == ClearAlpha::Apart;
    let rt_mask = |rt: usize| {
        if d.is_clear && !clear_takes(gl, rt) {
            0
        } else {
            let m = match (color_mask, rt) {
                (0, _) => 0,
                (m, 0) if d.clear_planes != 3 => (m & slot0_and) | slot0_or,
                /* the pass of the absent alphas alone ([`emit_clear`]) */
                (_, k) if d.clear_planes == 3 => u32::from(alpha_absent(gl, k)) << 3,
                (m, k) if !alpha_absent(gl, k) => m,
                (m, _) if d.is_clear && !apart => m | 0x8,
                (m, _) => m & 0x7,
            };
            super::narrow_rt::components(m, super::narrow_rt::slot_lacks(gl, rt as u8), d.is_clear, targets)
        }
    };
    let (format, ext_format) = pe_color_format(gl.target_format);
    /*
     * ONE / ZERO with ADD is what "no blending" computes, and Mesa's etnaviv
     * never programs the blender for it (etna_blend_state_create: alpha_enable
     * is false for exactly that combination). Nor should we: measured on
     * 2026-09-21, a draw with the blender enabled and those factors writes
     * nothing at all on this part, while the same draw with GL_BLEND off comes
     * out. Enabling the blender also costs the OVERWRITE hint below, so
     * treating it as disabled is both correct and faster.
     */
    let blend = !d.is_clear
        && gl.blend
        && !(gl.blend_src_rgb as u32 == SHC_BF_ONE
            && gl.blend_dst_rgb as u32 == SHC_BF_ZERO
            && gl.blend_eq_rgb as u32 == SHC_BLEND_ADD
            && gl.blend_src_alpha as u32 == SHC_BF_ONE
            && gl.blend_dst_alpha as u32 == SHC_BF_ZERO
            && gl.blend_eq_alpha as u32 == SHC_BLEND_ADD);

    /*
     * Depth: always a D24S8 buffer in memory, tested as GL asks, and
     * super-tiled.
     *
     * The buffer is the GL object's own image ([`owned_depth`]), padded
     * to align(w,64) by align(h,64), which is exactly the 64x64 a
     * super-tile wants, and Mesa describes every depth surface it makes as
     * super-tiled.
     *
     * Measured 2026-09-30 (gl_test 169, the surface's words dumped on the
     * i.MX8MP): without GC_PE_DEPTH_SUPER_TILED the PE writes the surface
     * ROW-LINEAR at `depth_stride`, neither super-tiled nor 4x4-tiled: a
     * single-sampled window's depth (`OwnedDepth::layout`).
     */
    let mut pe_depth = GC_PE_DEPTH_MODE_Z
        | GC_PE_DEPTH_FORMAT_D24S8
        | GC_PE_DEPTH_UNK18
        | pe_depth_func(depth_func)
        | if zs.depth_write { GC_PE_DEPTH_WRITE_ENABLE } else { 0 };
    if zs.disable_zs {
        pe_depth |= GC_PE_DEPTH_DISABLE_ZS;
    }
    /* A draw into an owned target takes Mesa's early-depth rule, both halves
     * of it (EARLY_Z, and DISABLE_ZS when nothing is left for the late
     * stage); every other draw is "never" (`draw_ez`). */
    let trt = if owned_mrt(gl).is_some() || ms_via_scratch(gl) { None } else { owned_takes(gl.target_gpu) };
    pe_depth |= match tiled_ez(d) {
        Some(ez) => ez.pe_bits & (GC_PE_DEPTH_EARLY_Z | GC_PE_DEPTH_DISABLE_ZS),
        None => draw_early_z(d.fs.viv.ps_depth_out_reg != SHC_VIV_NO_REG).pe_bits & GC_PE_DEPTH_EARLY_Z,
    };
    /* the depth surface of such a draw is super-tiled, as Mesa describes
     * every depth surface ([`OwnedDepth::layout`]) */
    if g().depth_layout == Layout::SuperTiled {
        debug_assert!(
            trt.is_some() || gl.target_gpu == 0 || gl.depth_owned_gpu != 0 || owned_any(gl) || ms_scale(gl) > 1,
            "a super-tiled depth surface is for the draws without a colour target, owned targets, owned depth and 4x draws"
        );
        pe_depth |= GC_PE_DEPTH_SUPER_TILED;
    }
    /* no depth or stencil image: no surface, Mesa's words ([`no_depth`]);
     * the normalisation is the zsbuf arm's alone (etnaviv_state.c:449), 0
     * without one (:214) */
    let none = no_depth(gl);
    let (pe_depth, depth_stride, depth_addr) =
        if none { (NO_DEPTH_CONFIG, 0, 0) } else { (pe_depth, depth_stride, depth_addr) };
    c.state(GC_PE_DEPTH_CONFIG, pe_depth);
    c.state(GC_PE_DEPTH_NEAR, 0.0f32.to_bits());
    c.state(GC_PE_DEPTH_FAR, 1.0f32.to_bits());
    /* 2^24 - 1 */
    c.state(GC_PE_DEPTH_NORMALIZE, if none { 0 } else { 16777215.0f32.to_bits() });
    c.state(GC_PE_DEPTH_STRIDE, depth_stride);

    /* stencil, front and back */
    let (pe_stencil_op, ref_front, ref_back, mut mask_front, mut mask_back, pe_stencil_cfg);
    let (cmp_front, cmp_back);
    if d.is_clear {
        pe_stencil_op = pe_stencil_func_front(GLES_CMP_ALWAYS)
            | pe_stencil_func_back(GLES_CMP_ALWAYS)
            | pe_stencil_pass_front(GC_STENCIL_OP_REPLACE)
            | pe_stencil_pass_back(GC_STENCIL_OP_REPLACE)
            | pe_stencil_fail_front(GC_STENCIL_OP_REPLACE)
            | pe_stencil_fail_back(GC_STENCIL_OP_REPLACE)
            | pe_stencil_depth_fail_front(GC_STENCIL_OP_REPLACE)
            | pe_stencil_depth_fail_back(GC_STENCIL_OP_REPLACE);
        ref_front = gl.clear_stencil as u32;
        ref_back = ref_front;
        /* GL: the stencil write mask says which bits a clear may change --
         * the mask of the glClear, which a clear fused into a draw carries
         * apart from the draw's own (gl_test 9, frame 5: glClear under 0xff,
         * glStencilMask(0xfe), draw; the clear used 0xfe, kept bit 0 of the
         * previous frame's stencil 1, and EQUAL 1 then drew everywhere). */
        mask_front =
            if gl.clear_stencil_write_mask != 0 { gl.clear_stencil_write_mask } else { gl.stencil_write_mask } as u32;
        mask_back = mask_front;
        pe_stencil_cfg = if d.clear_stencil { GC_PE_STENCIL_MODE_ONE_SIDED } else { GC_PE_STENCIL_MODE_DISABLED };
        cmp_front = 0xff;
        cmp_back = 0xff;
        if !d.clear_stencil {
            mask_front = 0; /* write nothing */
            mask_back = 0;
        }
    } else {
        /* Which half of the pixel engine's two-sided stencil state is
         * "front" is decided the same way the cull direction is: by
         * glFrontFace against the target's y flip. Sending GL's front state
         * to the PE's front half unconditionally gave a back-facing triangle
         * the front face's operation whenever exactly one of the two held. */
        let swap = gl.front_cw != mirrors(gl.flip_y);
        /* a generic pick, so every pair swaps the same way */
        fn pick<T>(swap: bool, front: T, back: T) -> (T, T) {
            if swap {
                (back, front)
            } else {
                (front, back)
            }
        }
        let (f_func, b_func) = pick(swap, gl.stencil_func, gl.stencil_back_func);
        let (f_sfail, b_sfail) = pick(swap, gl.stencil_sfail, gl.stencil_back_sfail);
        let (f_dpfail, b_dpfail) = pick(swap, gl.stencil_dpfail, gl.stencil_back_dpfail);
        let (f_dppass, b_dppass) = pick(swap, gl.stencil_dppass, gl.stencil_back_dppass);
        let (f_ref, b_ref) = pick(swap, gl.stencil_ref, gl.stencil_back_ref);
        let (f_wmask, b_wmask) = pick(swap, gl.stencil_write_mask, gl.stencil_back_write_mask);
        let (f_cmask, b_cmask) = pick(swap, gl.stencil_cmp_mask, gl.stencil_back_cmp_mask);

        pe_stencil_op = pe_stencil_func_front(f_func)
            | pe_stencil_func_back(b_func)
            | pe_stencil_pass_front(stencil_op(f_dppass))
            | pe_stencil_pass_back(stencil_op(b_dppass))
            | pe_stencil_fail_front(stencil_op(f_sfail))
            | pe_stencil_fail_back(stencil_op(b_sfail))
            | pe_stencil_depth_fail_front(stencil_op(f_dpfail))
            | pe_stencil_depth_fail_back(stencil_op(b_dpfail));
        ref_front = f_ref as u32;
        ref_back = b_ref as u32;
        mask_front = f_wmask as u32;
        mask_back = b_wmask as u32;
        cmp_front = f_cmask as u32;
        cmp_back = b_cmask as u32;
        pe_stencil_cfg = if gl.stencil { GC_PE_STENCIL_MODE_TWO_SIDED } else { GC_PE_STENCIL_MODE_DISABLED };
    }
    /* no depth or stencil image ([`no_depth`]): the zeroed stencil state
     * Mesa's state tracker binds with the test off (st_atom_depth.c:100;
     * etnaviv_zsa.c:113-128: func NEVER, every operation KEEP, masks and
     * references 0, MODE_DISABLED) */
    let [pe_stencil_op, pe_stencil_cfg, ref_front, ref_back, mask_front, mask_back, cmp_front, cmp_back] = if none {
        [0, GC_PE_STENCIL_MODE_DISABLED, 0, 0, 0, 0, 0, 0]
    } else {
        [pe_stencil_op, pe_stencil_cfg, ref_front, ref_back, mask_front, mask_back, cmp_front, cmp_back]
    };
    c.state(GC_PE_STENCIL_OP, pe_stencil_op);
    c.state(
        GC_PE_STENCIL_CONFIG,
        pe_stencil_cfg
            | pe_stencil_ref_front(ref_front)
            | pe_stencil_mask_front(cmp_front)
            | pe_stencil_write_mask_front(mask_front),
    );
    c.state(GC_PE_ALPHA_OP, 0); /* no alpha test in ES 2.0 */

    /* blending, and the constant colour in both byte and half-float form */
    c.state(
        GC_PE_ALPHA_BLEND_COLOR,
        pe_blend_color_r(unorm8(gl.blend_color[0]))
            | pe_blend_color_g(unorm8(gl.blend_color[1]))
            | pe_blend_color_b(unorm8(gl.blend_color[2]))
            | pe_blend_color_a(unorm8(gl.blend_color[3])),
    );
    /* A target whose format has no alpha reads destination alpha as 1 (ES 2.0
     * 4.3.1): the factors that read it are rewritten to the constant they
     * then are, so the stored byte never matters to a blend -- Mesa's
     * state tracker does the same for an RGB format emulated in RGBA
     * (st_atom_blend.c fix_xrgb_alpha). `alpha_bits` is the target's own
     * width, so each target gets its own word
     * (tests/gc_mrt_blend_dst_alpha.rs). */
    let factor = |f: u8, alpha_bits: u8| {
        let x = blend_factor(f);
        if alpha_bits != 0 {
            x
        } else if x == GC_BLEND_DST_ALPHA {
            GC_BLEND_ONE
        } else if x == GC_BLEND_ONE_MINUS_DST_ALPHA || x == GC_BLEND_SRC_ALPHA_SATURATE {
            GC_BLEND_ZERO
        } else {
            x
        }
    };
    let blend_word = |alpha_bits: u8| {
        let separate = gl.blend_src_rgb != gl.blend_src_alpha
            || gl.blend_dst_rgb != gl.blend_dst_alpha
            || gl.blend_eq_rgb != gl.blend_eq_alpha;

        GC_PE_ALPHA_BLEND_ENABLE_COLOR
            | if separate { GC_PE_ALPHA_BLEND_SEPARATE_ALPHA } else { 0 }
            | pe_alpha_src_func_color(factor(gl.blend_src_rgb, alpha_bits))
            | pe_alpha_dst_func_color(factor(gl.blend_dst_rgb, alpha_bits))
            | pe_alpha_eq_color(gl.blend_eq_rgb as u32)
            | pe_alpha_src_func_alpha(factor(gl.blend_src_alpha, alpha_bits))
            | pe_alpha_dst_func_alpha(factor(gl.blend_dst_alpha, alpha_bits))
            | pe_alpha_eq_alpha(gl.blend_eq_alpha as u32)
    };
    /* The rewrite can leave ONE, ZERO, ADD: no blending, for which the blender
     * must be off (`blend` above), as etna_blend_state_create decides from
     * the rewritten factors. Each target decides for itself: a later one with
     * alpha still blends (tests/gc_blend_replace_slot0.rs). */
    const REPLACE: u32 =
        GC_PE_ALPHA_BLEND_ENABLE_COLOR | pe_alpha_src_func_color(GC_BLEND_ONE) | pe_alpha_src_func_alpha(GC_BLEND_ONE);
    let rt0_word = if blend { blend_word(gl.target_alpha_bits) } else { 0 };
    let rt0_blend = rt0_word != 0 && rt0_word & !GC_PE_ALPHA_BLEND_SEPARATE_ALPHA != REPLACE;
    c.state(GC_PE_ALPHA_CONFIG, if rt0_blend { rt0_word } else { 0 });

    /* the colour surface. OVERWRITE tells the PE the draw replaces whole
     * pixels, which it cannot do while blending or masking channels, nor on
     * a multisampled target (etnaviv_state.c): pe_overwrite.rs. A clear's
     * mask is already final (its alpha included), so it goes in as a target
     * with alpha. Every target is `Fbo` there: GlesDraw does not say which
     * is the window, and the window reports 8 alpha bits, so `Window`'s
     * answer would never differ. */
    /* the 4x scratch, or a 4x target's own samples ([`ms_in_place`]): the
     * same words, but the address below */
    let ms = ms_colour_4x(gl);
    let alpha_bits = if d.is_clear { 8 } else { u32::from(gl.target_alpha_bits) };
    /* a 128-bit attachment's clear, pass by pass (`GcDraw::clear_planes`) */
    let pass_mask = |t: HwTarget, m: u32| match (d.clear_planes, t.plane) {
        (1, 1) | (2, 0) => 0,
        _ => m,
    };
    let rt0 = pe_overwrite::pe_color(
        pass_mask(HwTarget::ZERO, hw_target_mask(gl, HwTarget::ZERO, rt_mask(0))),
        rt0_blend,
        alpha_bits,
        PeTarget::Fbo,
        ms,
    );
    let mut pe_color = if ext_format {
        pe_color_format_format_ext(format) | GC_PE_COLOR_FORMAT_FORMAT_MASK
    } else {
        pe_color_format_format(format)
    } | pe_color_format_components(rt0.components);
    if rt0.overwrite {
        pe_color |= GC_PE_COLOR_FORMAT_OVERWRITE;
    }
    if ms {
        pe_color |= GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
    }
    c.state(GC_PE_COLOR_FORMAT, pe_color);
    /* several targets, every one an owned level drawn in place, `bound[rt]`
     * hardware target rt's ([`owned_mrt`]) */
    let owned_n = owned_mrt(gl);
    let bound = owned_n.map(|o| o.own);
    let pitch = if ms {
        ms_pitch(gl.target_w, gles_surf_bytes_per_pixel(gl.target_format))
    } else if let Some(b) = bound {
        b[0].stride
    } else if trt.is_some() && owned_target(gl) {
        owned_stride(gl)
    } else if trt.is_some() {
        super::layout::stride(Layout::Tiled, gl.target_w, 4, true)
    } else {
        /* tex_pitch(w), or a view's wider pitch (draw_pitch) */
        crate::backend::draw_pitch(gl) * gles_surf_bytes_per_pixel(gl.target_format)
    };
    /* the flip study's arm (i): a top-down target drawn bottom-up, from its
     * last row with a negative stride (off unless gc_debug_flip_experiment) */
    let upward = negative_stride(gl.flip_y) && !ms_via_scratch(gl);
    let stride = if gl.target_gpu == 0 {
        0 /* no colour target: the dummy surface, never written */
    } else if upward {
        (pitch as i32).wrapping_neg() as u32
    } else {
        pitch
    };
    c.state(GC_PE_COLOR_STRIDE, stride);

    /* Render targets 1..7: the 8-RT bank, index rt - 1, as
     * etnaviv programs it for a HALTI2+ core (etnaviv_state.c:250-420,
     * etnaviv_emit.c, etnaviv_blend.c:150-200). ES 3.0 has one colour mask
     * and one blend state for every draw buffer, so each target takes RT0's,
     * the blend factors read with the target's own alpha (`blend_word`).
     * A draw's targets are either all in linear storage, and linear like RT0
     * then is, or all owned levels, each TILED in place under the draw's one
     * SINGLE_BUFFER value ([`owned_mrt`]), or all 4x images that hold their
     * own samples ([`ms_in_place`]). Only the last have the SUPER_TILED bits,
     * both of them as RT0's format word has (etnaviv_state.c:332, :336); no
     * board has run these yet. The stride is the level's row as it is, as
     * Mesa gives RT_CONFIG `level->stride` (etnaviv_state.c:330).
     * RT_COUNT (PS_CONTROL, shader.rs) is what enables them; nothing is
     * written for a single-target draw. A slot with no target (`gpu` 0) is
     * skipped and the slots after it move down ([`hw_target_list`]); the
     * colour mask is still the GL slot's, since glClearBuffer names draw
     * buffers, and a 128-bit attachment's plane takes its half of it
     * ([`hw_target_mask`]), its B,A plane in its attachment's second plane
     * ([`hw_target_bound`]). A clear of a 128-bit attachment is two passes,
     * one a plane ([`emit_clear`], `GcDraw::clear_planes`). */
    let hw = hw_target_list(gl);
    /* never the scratch, which stands in for RT0 alone */
    let bank_ms = ms_in_place(gl);
    let super_tiled = if bank_ms { GC_RT_CONFIG_SUPER_TILED | GC_RT_CONFIG_SUPER_TILED_NEW } else { 0 };
    for (rt, &ht) in hw.list().iter().enumerate().skip(1) {
        let slot = ht.slot as usize;
        let format = attachment_format(gl, ht.slot);
        let ht_bound = bound.as_ref().map(|b| hw_target_bound(&hw, b, rt));
        let (gpu, rt_pitch, fmt) = hw_target_bank_surface(gl, ht, ht_bound.as_ref());
        /* an integer draw buffer is never blended (ES 3.0 4.1.8), whatever
         * the float or unorm ones beside it are */
        let rt_word =
            if blend && !gles_surf_is_integer(format) { blend_word(gl.target_alpha_bits_rt[slot]) } else { 0 };
        /* a missing alpha can turn the factors into ONE, ZERO, ADD: no
         * blending, for which the blender must be off (`blend` above), as
         * etna_blend_state_create decides from the rewritten factors */
        let rt_blend = rt_word != 0 && rt_word & !GC_PE_ALPHA_BLEND_SEPARATE_ALPHA != REPLACE;
        c.state(pe_rt_addr_8_pipe(rt as u32, 0), gpu as u32);
        let srgb = if gles_surf_is_srgb(format) { GC_RT_CONFIG_SRGB } else { 0 };
        c.state(pe_rt_config_8(rt as u32), rt_config_stride(rt_pitch) | rt_config_format(fmt) | super_tiled | srgb);
        /* these targets keep 8 alpha bits (GlesDraw::target_alpha_bits). A
         * multisampled one takes no OVERWRITE, as RT0 takes none; Mesa asks
         * for RT0's samples only and leaves the bit on for these
         * (etnaviv_blend.c:171-173) */
        let rt_color = pe_overwrite::pe_color(
            pass_mask(ht, hw_target_mask(gl, ht, rt_mask(slot))),
            rt_blend,
            8,
            PeTarget::Fbo,
            bank_ms,
        );
        c.state(
            pe_halti5_rt_colormask(rt as u32),
            pe_halti5_rt_colormask_components(rt_color.components)
                | if rt_color.overwrite { GC_PE_HALTI5_RT_COLORMASK_OVERWRITE } else { 0 },
        );
        c.state(pe_halti5_rt_alpha_config(rt as u32), if rt_blend { rt_word } else { 0 });
        /* the constant blend colour is per target too: RT0's
         * PE_ALPHA_COLOR_EXT0/1 below is RT0's alone, and a CONSTANT_COLOR
         * or CONSTANT_ALPHA factor on this target reads this bank's words
         * (etnaviv_blend.c, etnaviv_emit.c: every RT gets the same value) */
        c.state(pe_halti5_rt_alpha_color_ext0(rt as u32), blend_color_ext0(gl));
        c.state(pe_halti5_rt_alpha_color_ext1(rt as u32), blend_color_ext1(gl));
    }
    c.state(GC_PE_HDEPTH_CONTROL, 0); /* hierarchical depth off */
    /* one pixel pipe on this part: both pipe registers name the same surface */
    /* one pixel pipe on this part: both pipe registers name the same
     * surface, the scratch one while a multisampled draw rasterises */
    let color_gpu = if gl.target_gpu == 0 {
        g().no_colour.gpu as u32
    } else if ms_via_scratch(gl) {
        g().ms_dest_scratch as u32
    } else if ms_in_place(gl) {
        /* the target's own samples, where they stay */
        gl.target_gpu as u32
    } else if let Some(gpu) = trt {
        gpu as u32
    } else if upward {
        (gl.target_gpu + u64::from(gl.target_h.saturating_sub(1)) * u64::from(pitch)) as u32
    } else {
        gl.target_gpu as u32
    };
    c.state(pe_pipe_color_addr(0), color_gpu);
    c.state(pe_pipe_color_addr(1), color_gpu);
    c.state(pe_pipe_depth_addr(0), depth_addr);
    c.state(pe_pipe_depth_addr(1), depth_addr);

    c.state(GC_PE_STENCIL_CONFIG_EXT, pe_stencil_ref_back(ref_back));
    /* SINGLE_BUFFER(1) is what a linear colour surface needs; the 4x
     * scratch, an owned target and a super-tiled depth surface with no
     * colour target need another ([`single_buffer`]). A draw of several
     * owned levels with a 16-bit-or-narrower target among them takes
     * Mesa's 3 ([`OwnedMrt::single`]). */
    let single = owned_n.map_or_else(|| single_buffer(gl, trt.is_some()), |o| o.single);
    let unk24 = if msaa_extras(gl) { pe_logic_op_unk24(5) } else { 0 };
    c.state(
        GC_PE_LOGIC_OP,
        GC_PE_LOGIC_OP_BASE
            | pe_logic_op_op(GC_LOGIC_OP_COPY)
            | pe_logic_op_single_buffer(single)
            | unk24
            | pe_logic_op_srgb(gles_surf_is_srgb(gl.target_format)),
    );
    c.state(pe_dither(0), 0xffff_ffff); /* dithering off */
    c.state(pe_dither(1), 0xffff_ffff);
    c.state(GC_PE_ALPHA_COLOR_EXT0, blend_color_ext0(gl));
    c.state(GC_PE_ALPHA_COLOR_EXT1, blend_color_ext1(gl));
    c.state(GC_PE_STENCIL_CONFIG_EXT2, pe_stencil_mask_back(cmp_back) | pe_stencil_write_mask_back(mask_back));
    c.state(GC_PE_MEM_CONFIG, 0); /* COLOR_TS_MODE(0), the 128B mode; no depth TS */
    /* no surface has a tile status: the PE writes every tile and reads none */
    c.state(GC_TS_MEM_CONFIG, 0);
}

/// The rasteriser's early-depth decision: [`draw_ez`]'s word.
///
/// Mesa drives both halves of early Z from one decision: the rasteriser's
/// RA_EARLY_DEPTH_TEST_ENABLE and the pixel engine's PE_DEPTH_CONFIG_EARLY_Z
/// both follow `early_z_test`, and that needs `early_z_allowed`, which
/// `etna_update_zsa` clears outright when the colour target is linear. So
/// both halves here come from [`tiled_ez`]: a draw into an owned target,
/// which is TILED, takes Mesa's rule, and every draw it keeps out (a target
/// in linear storage such as the window, no colour target, the clear quad, a
/// stencil test, no depth test or image) is "never".
///
/// Keep it one decision. Early depth was once enabled by halves: the
/// rasteriser got RA_EARLY_DEPTH_TEST_ENABLE whenever the depth test was on
/// and the shader neither discarded nor wrote depth, while PE_DEPTH_CONFIG
/// did not have EARLY_Z. So the two halves of the pipe disagreed about
/// whether the depth test had already happened, from the first draw that
/// turned the depth test on -- which is gl_test case 3, where a kick first
/// fails to complete.
fn emit_ra_state(c: &mut GcCmd, d: &GcDraw) {
    let mut ra = GC_RA_EARLY_DEPTH_BASE | GC_RA_EARLY_DEPTH_FORWARD_Z | GC_RA_EARLY_DEPTH_FORWARD_W;

    /* the last varying decides how the rasteriser packs the varying stream */
    /* the last row, not the last varying: a packed row holds several
     * (docs/notes/gc-varying-packing.md) */
    let last_2x = crate::shaderc::viv_rows(d.fs.viv.inputs()).last().is_some_and(|r| r.components <= 2);
    c.state(GC_RA_CONTROL, GC_RA_CONTROL_UNK0 | if last_2x { GC_RA_CONTROL_LAST_VARYING_2X } else { 0 });
    /*
     * `ra` is the "never" word: no RA_EARLY_DEPTH_TEST_ENABLE, and
     * WRITE_DISABLE. Mesa gates the write-disable on early_zs, which needs
     * the same early_z_allowed a linear colour target denies; a program that
     * writes gl_FragDepth denies it too (early_z.rs), and the rule says so
     * for both. A draw into an owned target takes its word from the rule
     * ([`tiled_ez`]), which can differ.
     */
    ra |= GC_RA_EARLY_DEPTH_WRITE_DISABLE;
    let ez = draw_ez(d);
    if owned_takes(d.gl.target_gpu).is_none() && !owned_mrt_ez(d.gl) {
        /* ...and a 4x draw's late stage is named to the rasteriser */
        let late = if late_depth_msaa(d) { super::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA } else { 0 };
        debug_assert_eq!(ez.ra_word, ra | late);
    }
    c.state(GC_RA_EARLY_DEPTH, ez.ra_word);
}

/// Which caches must be written back before this draw's state lands. Any
/// state group may have changed, so the flush is unconditional (and outside
/// the groups [`super::dedup`] skips); narrowing it is an optimisation that
/// needs hardware to verify.
fn emit_flushes(c: &mut GcCmd) {
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_COLOR | GC_FLUSH_DEPTH | GC_FLUSH_TEXTURE | GC_FLUSH_SHADER_L1);
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_TEXTUREVS);
    c.stall(GC_SYNC_RA, GC_SYNC_PE);
    c.state(GC_TS_FLUSH_CACHE, GC_TS_FLUSH);
}

/// [`emit_target_boundary`]'s length: five one-register LOAD_STATEs of two
/// words (the semaphore token one of them) and the front end's two-word
/// STALL.
const TARGET_BOUNDARY_WORDS: u32 = 5 * 2 + 2;

/// Where a kick would have ended and the next begun, inside one stream: a
/// draw into another target, which may read what the draws before wrote (a
/// GPU mipmap chain's next level, mipmap.rs; terrain's next pass sampling
/// the map the last one drew). A target change needs only the colour and
/// depth flush and the RA-PE stall (Mesa's ETNA_DIRTY_FRAMEBUFFER rule,
/// docs/notes/gc-kick-continue.md); this writes what a kick boundary wrote
/// before the change stopped ending the kick. The OSAL's epilogue first
/// (driver/rust/src/gpu/vivante/cmdbuf.rs `ring_submit`: the pixel engine's
/// colour and depth caches and the shader L1 written back, the tile status
/// flushed, the front end held until the pixel engine has drained), then
/// what the next stream's [`emit_context_init`] invalidates (the descriptor
/// cache); the next draw's [`emit_flushes`] invalidates the texture caches
/// behind it. [`TARGET_BOUNDARY_WORDS`] words.
fn emit_target_boundary(c: &mut GcCmd) {
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_COLOR | GC_FLUSH_DEPTH | GC_FLUSH_SHADER_L1);
    c.state(GC_TS_FLUSH_CACHE, GC_TS_FLUSH);
    c.stall(GC_SYNC_FE, GC_SYNC_PE);
    c.state(GC_NTE_DESCRIPTOR_FLUSH, 0);
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_DESCRIPTOR);
}

/* ---- one draw ----------------------------------------------------------- */

/* ---- occlusion queries ---------------------------------------------------
 * etnaviv's sample provider (etnaviv_query_acc_occlusion.c): the pixel engine
 * keeps a running count; "resume" points GL_OCCLUSION_QUERY_ADDR at a 64-bit
 * slot, "suspend" writes GL_OCCLUSION_QUERY_CONTROL, which stores the count
 * there, and the result is the sum of the slots. Mesa suspends at every
 * flush and around internal draws and resumes into a new slot
 * (etnaviv_context.c, etnaviv_query.c); here the counter is armed for a
 * draw that carries a handle and suspended before a draw that carries
 * another (or none: every clear), and at the end of every stream. Each
 * handle owns OQ_SLOTS slots; a query that suspends more often than that
 * stops counting and answers "some passed" (allowed for the conservative
 * target; logged). A query that counted in a stream that was lost (the
 * submit refused, the wait failed, a reset abandoned the kick) answers an
 * error: its slots do not hold the count. */

/// Slots per handle; 8 bytes each.
const OQ_SLOTS: usize = 64;
const OQ_BYTES: usize = GLES_QUERY_HANDLES as usize * OQ_SLOTS * 8;
/// The suspend's words (a RA->PE stall, 4, and the CONTROL write, 2): kept
/// free in the stream while the counter is armed, so the end of the frame
/// always has room for it.
const OQ_SUSPEND_WORDS: u32 = 6;

#[derive(Clone, Copy)]
struct GcOq {
    /// The handle armed in the stream being recorded (0: none).
    on: u32,
    /// Per handle: the slots its query has filled (the next one to arm).
    used: [u8; GLES_QUERY_HANDLES as usize],
    /// Per handle (bit): it ran out of slots.
    overflow: u64,
    /// The handles (bits) that counted in the stream being recorded.
    open: u64,
    /// The same per stream slot, for the kick whose fence the slot holds.
    streams: [u64; GC_FRAMES_MAX],
    /// Per handle (bit): a stream it counted in was lost.
    lost: u64,
}

impl GcOq {
    const ZERO: GcOq = GcOq {
        on: 0,
        used: [0; GLES_QUERY_HANDLES as usize],
        overflow: 0,
        open: 0,
        streams: [0; GC_FRAMES_MAX],
        lost: 0,
    };
}

static OQ: Global<GcOq> = Global::new(GcOq::ZERO);
/// The slots, allocated by the first query (`gc_query_begin`).
static OQ_MEM: Global<OsalGpuMem> = Global::new(OsalGpuMem::ZERO);

fn oq() -> &'static mut GcOq {
    // SAFETY: single-threaded by contract; callers take it once per use.
    unsafe { OQ.get() }
}

fn oq_mem() -> &'static mut OsalGpuMem {
    // SAFETY: as above.
    unsafe { OQ_MEM.get() }
}

/// Stop counting into the armed handle's slot: the pixel engine has
/// finished the draws before (the stall; Mesa writes CONTROL in stream order
/// without one, the PE's timing is unobserved) and stores the count.
fn oq_suspend(c: &mut GcCmd) {
    let q = oq();
    if q.on == 0 {
        return;
    }
    c.cap += OQ_SUSPEND_WORDS;
    c.stall(GC_SYNC_RA, GC_SYNC_PE);
    c.state(GC_GL_OCCLUSION_QUERY_CONTROL, GC_OQ_CONTROL_VALUE);
    let h = q.on as usize;
    q.used[h] = q.used[h].saturating_add(1);
    q.on = 0;
}

/// Make `handle` (0: none) the one the next draw counts into.
fn oq_arm(c: &mut GcCmd, handle: u32) {
    if oq().on == handle {
        return;
    }
    oq_suspend(c);
    let mem = *oq_mem();
    if handle == 0 || handle >= GLES_QUERY_HANDLES || mem.cpu.is_null() {
        return;
    }
    let q = oq();
    let h = handle as usize;
    let slot = q.used[h] as usize;
    if slot >= OQ_SLOTS {
        if q.overflow & 1 << h == 0 {
            glog_once!("yakogl/vivante: an occlusion query suspended more than {} times: it answers true", OQ_SLOTS);
        }
        q.overflow |= 1 << h;
        return;
    }
    c.state(GC_GL_OCCLUSION_QUERY_ADDR, (mem.gpu + ((h * OQ_SLOTS + slot) * 8) as u64) as u32);
    c.cap = c.cap.saturating_sub(OQ_SUSPEND_WORDS);
    q.on = handle;
    q.open |= 1 << h;
}

/// The kick of `fence` is lost: so is what its stream counted.
fn oq_kick_lost(fence: i64) {
    if fence <= 0 {
        return;
    }
    if let Some(i) = g().frames.iter().position(|f| f.fence == fence) {
        let q = oq();
        q.lost |= q.streams[i];
    }
}

/// A draw of `gl` was refused with `rc`, so no stream holds it: is that a loss
/// for the occlusion query it was to count on? The rule follows the GL error
/// the GL core makes of `rc` (`gl/draw.rs`, `submit_draw`):
///
/// - GL_OUT_OF_MEMORY, every `rc` but `-ENOTSUP`, is a draw that should have
///   happened: a failed wait for a stream slot, a refused submit, no memory,
///   a draw that does not fit, and the limits reported the same way. The
///   query is lost, since 'none passed' could cull something visible.
/// - `-ENOTSUP`, GL_INVALID_OPERATION, is a state this back end does not draw,
///   refused by name on purpose. It is no loss: the query counts nothing for
///   it, as the draw puts nothing on the screen.
///
/// A draw without vertices (a clear-only one too) had nothing to count.
fn oq_draw_refused(gl: &GlesDraw, rc: i32) {
    let h = gl.occlusion_query;
    if rc != -crate::util::ENOTSUP && gl.index_count != 0 && h != 0 && h < GLES_QUERY_HANDLES {
        oq().lost |= 1 << h;
    }
}

/// An occlusion query starts on `handle`: its slots are zeroed. The GL core
/// has waited for every kick that counted on it (so it is not armed in the
/// stream being recorded either: that kick was submitted first).
pub extern "C" fn gc_query_begin(handle: u32) -> i32 {
    if !g().inited || handle == 0 || handle >= GLES_QUERY_HANDLES || oq().on == handle {
        return -1;
    }
    let mem = oq_mem();
    if mem.cpu.is_null() {
        let mut m = OsalGpuMem::ZERO;
        if osal::gpu_alloc(GC_HEAP_DATA, OQ_BYTES, OSAL_MEM_DATA, &mut m) != 0 || m.cpu.is_null() {
            osal::gpu_free(&mut m);
            glog_once!("yakogl/vivante: no GPU memory for the occlusion query slots ({} bytes)", OQ_BYTES);
            return -ENOMEM;
        }
        *mem = m;
    }
    let h = handle as usize;
    let at = (mem.cpu as *mut u8).wrapping_add(h * OQ_SLOTS * 8);
    // SAFETY: the handle's OQ_SLOTS slots inside the live mapping; no kick
    // writes them (the GL core waited).
    unsafe {
        core::ptr::write_bytes(at, 0, OQ_SLOTS * 8);
        cache_flush_raw(at as *mut c_void, OQ_SLOTS * 8);
    }
    let q = oq();
    q.used[h] = 0;
    let other = !(1 << h);
    q.overflow &= other;
    q.lost &= other;
    q.open &= other;
    q.streams.iter_mut().for_each(|s| *s &= other);
    0
}

/// The samples counted on `handle`: the sum of the slots its query filled
/// (etnaviv's occlusion_result), every kick that stored one complete; `-EIO`
/// when a stream that counted on it was lost, or a draw it was to count was
/// refused as lost ([`oq_draw_refused`]).
///
/// # Safety
/// `samples` is null or valid for writing one u64.
pub unsafe extern "C" fn gc_query_result(handle: u32, samples: *mut u64) -> i32 {
    let mem = *oq_mem();
    if handle == 0 || handle >= GLES_QUERY_HANDLES || mem.cpu.is_null() || samples.is_null() {
        return -1;
    }
    let h = handle as usize;
    /* A complete kick may be one a reset abandoned, and nobody need have
     * waited for it: ask. The loss is given once, so it is counted here. */
    let mut reset = 0;
    for i in 0..g().slots {
        if oq().streams[i] & 1 << h != 0 {
            if let Some(rc) = fence_outcome(g().frames[i].fence) {
                reset = if rc != 0 { rc } else { reset };
            }
        }
    }
    if reset != 0 {
        crate::backend::note_work_lost("an occlusion query's kick", reset);
    }
    let q = oq();
    if q.lost & 1 << h != 0 {
        return -crate::util::EIO;
    }
    let at = (mem.cpu as *mut u8).wrapping_add(h * OQ_SLOTS * 8) as *mut u64;
    let n = q.used[h] as usize;
    // SAFETY: the handle's slots inside the live mapping; the kicks that
    // stored them completed (the GL core's contract); `samples` is the
    // caller's u64.
    unsafe {
        osal::cache_invd(at as *mut c_void, OQ_SLOTS * 8);
        let sum = (0..n).fold(0u64, |s, i| s.wrapping_add(at.add(i).read_volatile()));
        *samples = if q.overflow & 1 << h != 0 { sum.max(1) } else { sum };
    }
    0
}

/* ---- the keys of the costly groups (dedup.rs `group_keyed`) --------------
 * Each lists every input its writer reads: the GL state, the shaders, and
 * the knobs and surfaces the writer looks up itself. An input left out makes
 * a draw skip words that differ; a `host-test` build checks every hit
 * (`dedup::set_verify`). A shader is named by its address and its code's. */

/// The two shaders' words of a key.
fn shader_words(d: &GcDraw) -> [u32; 8] {
    let (vs, fs) = (d.vs as *const ShcShader as usize as u64, d.fs as *const ShcShader as usize as u64);
    let (vc, fc) = (d.vs_code_gpu, d.fs_code_gpu);
    [
        vs as u32,
        (vs >> 32) as u32,
        fs as u32,
        (fs >> 32) as u32,
        vc as u32,
        (vc >> 32) as u32,
        fc as u32,
        (fc >> 32) as u32,
    ]
}

pub(super) fn shaders_key(k: &mut dedup::Key, d: &GcDraw) {
    k.array(&shader_words(d));
}

/// `emit_raster_state`'s inputs (and `clip_rect`'s, `clear_clip_rect`'s).
fn raster_key(k: &mut dedup::Key, d: &GcDraw) -> bool {
    let gl = d.gl;
    let [sx, sy, sw, sh] = gl.scissor_rect.map(|v| v as u32);
    let [vx, vy, vw, vh] = gl.viewport.map(|v| v as u32);
    let (area_w, area_h) = colour_area(gl);
    /* the depth image limits the clip only when the draw has owned depth */
    let ds = if gl.depth_owned_gpu != 0 && gl.ds_w != 0 && gl.ds_h != 0 { [gl.ds_w, gl.ds_h] } else { [0; 2] };
    k.array(&ds);
    k.array(&[
        u32::from(d.is_clear)
            | u32::from(gl.clear_quad) << 1
            | u32::from(gl.scissor) << 2
            | u32::from(mirrors(gl.flip_y)) << 3
            | u32::from(gl.polygon_offset) << 4,
        sx,
        sy,
        sw,
        sh,
        vx,
        vy,
        vw,
        vh,
        gl.target_w,
        gl.target_h,
        area_w,
        area_h,
        gl.depth_range[0].to_bits(),
        gl.depth_range[1].to_bits(),
        vp_scale(gl),
        gl.line_width.to_bits(),
        gl.cull,
        gl.polygon_offset_factor.to_bits(),
        gl.polygon_offset_units.to_bits(),
    ]);
    shaders_key(k, d);
    true
}

/// `emit_pe_state`'s inputs. None for a draw of several owned targets
/// ([`owned_mrt`], a 4x one in place among them), whose bank words the key
/// does not hold: such a draw writes the group again, so no target's mode or
/// address is ever taken from the draw before.
fn pe_key(k: &mut dedup::Key, d: &GcDraw, depth_stride: u32, depth_addr: u32) -> bool {
    let gl = d.gl;
    if owned_mrt(gl).is_some() {
        return false;
    }
    /* the early-Z rule's inputs (emit_pe_state): the program's, and whether
     * the draw renders into an owned target in place, which, and with what
     * layout of depth */
    let trt = if ms_via_scratch(gl) { None } else { owned_takes(gl.target_gpu) };
    let owned = trt.unwrap_or(0);
    let ez = draw_ez(d);
    let [b0, b1, b2, b3] = gl.blend_color.map(f32::to_bits);
    let [t0, t1, t2, t3] = &gl.targets;
    let [l0, l1, l2, l3] = gl.target_layers;
    k.array(&[
        u32::from(d.fs.viv.ps_depth_out_reg != SHC_VIV_NO_REG),
        owned as u32,
        (owned >> 32) as u32,
        ez.pe_bits,
        ez.ra_word,
        g().depth_layout as u32,
        u32::from(d.is_clear)
            | u32::from(d.clear_color) << 1
            | u32::from(d.clear_depth) << 2
            | u32::from(d.clear_stencil) << 3
            | u32::from(gl.depth_test) << 4
            | u32::from(gl.depth_write) << 5
            | u32::from(gl.stencil) << 6
            | u32::from(gl.blend) << 7
            | u32::from(gl.front_cw) << 8
            | u32::from(mirrors(gl.flip_y)) << 9
            | u32::from(ms_via_scratch(gl)) << 10
            | u32::from(ms_in_place(gl)) << 15
            | u32::from(negative_stride(gl.flip_y)) << 11
            | u32::from(msaa_extras(gl)) << 12
            | u32::from(gl.depth_id != 0) << 13
            | u32::from(gl.stencil_id != 0) << 14,
        gl.depth_func,
        /* the channels each target's image lacks (`narrow_rt`), which take its
         * mask: the address alone does not say the format */
        super::narrow_rt::lacks_of(gl),
        u32::from_le_bytes([gl.target_alpha_bits, gl.clear_color_mask, gl.clear_target_mask, gl.target_format]),
        /* the other draw buffers' alpha widths (their masks and blend factors),
         * and what a clear makes of them */
        u32::from_le_bytes(gl.target_alpha_bits_rt),
        u32::from(d.is_clear && clear_alpha_of(gl) == ClearAlpha::Apart),
        u32::from_le_bytes([gl.blend_src_rgb, gl.blend_dst_rgb, gl.blend_src_alpha, gl.blend_dst_alpha]),
        u32::from_le_bytes([gl.blend_eq_rgb, gl.blend_eq_alpha, gl.color_mask, gl.clear_stencil]),
        b0,
        b1,
        b2,
        b3,
        gl.stencil_func,
        gl.stencil_sfail,
        gl.stencil_dpfail,
        gl.stencil_dppass,
        gl.stencil_back_func,
        gl.stencil_back_sfail,
        gl.stencil_back_dpfail,
        gl.stencil_back_dppass,
        u32::from_le_bytes([gl.stencil_ref, gl.stencil_cmp_mask, gl.stencil_write_mask, gl.clear_stencil_write_mask]),
        u32::from_le_bytes([gl.stencil_back_ref, gl.stencil_back_cmp_mask, gl.stencil_back_write_mask, 0]),
        gl.target_gpu as u32,
        (gl.target_gpu >> 32) as u32,
        gl.target_w,
        gl.target_h,
        crate::backend::draw_pitch(gl),
        u32::from(gl.num_targets),
        t0.gpu as u32,
        (t0.gpu >> 32) as u32,
        t0.w,
        u32::from(t0.format),
        t1.gpu as u32,
        (t1.gpu >> 32) as u32,
        t1.w,
        u32::from(t1.format),
        t2.gpu as u32,
        (t2.gpu >> 32) as u32,
        t2.w,
        u32::from(t2.format),
        t3.gpu as u32,
        (t3.gpu >> 32) as u32,
        t3.w,
        u32::from(t3.format),
        g().no_colour.gpu as u32,
        g().ms_dest_scratch as u32,
        depth_stride,
        depth_addr,
        single_buffer(gl, trt.is_some()),
        /* an owned 128-bit target is drawn in place: its B,A plane's address
         * follows the level's layers, and its clear is two passes, one a plane */
        u32::from_le_bytes([gl.target_tiled, d.clear_planes, 0, 0]),
        l0,
        l1,
        l2,
        l3,
    ]);
    true
}

/// `shader::emit_shader_state`'s inputs, with what GL_VARYING_COMPONENT_USE
/// holds before it (`component_use_needs_write`).
fn shader_key(k: &mut dedup::Key, d: &GcDraw) -> bool {
    shaders_key(k, d);
    let n = (d.num_elems as usize).min(GC_MAX_VERTEX_ELEMENTS);
    /* each element's input register, four a word; 0 past the count */
    let mut elems = [0u32; GC_MAX_VERTEX_ELEMENTS.div_ceil(4)];
    for (i, e) in d.elems[..n].iter().enumerate() {
        elems[i / 4] |= u32::from(e.vs_reg) << (i % 4 * 8);
    }
    k.array(&elems);
    /* each hardware target's slot, its plane in bit 7; and, past the first,
     * its format (0 past the count) */
    let hw = hw_target_list(d.gl);
    let mut slots = [0u32; GC_MAX_HW_TARGETS.div_ceil(4)];
    for (i, t) in hw.t.iter().enumerate() {
        slots[i / 4] |= u32::from(t.slot | t.plane << 7) << (i % 4 * 8);
    }
    k.array(&slots);
    let mut formats = [0u32; GC_MAX_HW_TARGETS - 1];
    for (f, t) in formats.iter_mut().zip(&hw.list()[1..]) {
        *f = u32::from(attachment_format(d.gl, t.slot));
    }
    k.array(&formats);
    k.array(&[
        u32::from(d.num_elems),
        hw.n as u32,
        /* GC_PS_OUTPUT_REG names each target's fragment output, and the list's
         * shift moves them: two draws of one stream that differ only in
         * out_shift (dense from slot 0, dense from slot 1) write it apart. */
        u32::from(d.gl.targets[0].out_shift),
        u32::from(d.gl.target_format),
        u32::from(msaa_extras(d.gl)),
        u32::from(g().component_use_marked),
        /* GC_VS_HALTI5_UNK008A0 follows the test knob (false without
         * `test-knobs`): a switch inside one stream writes the group again */
        u32::from(super::knob_vs_out_quarter::on())
            /* ...and it, GC_VS_LOAD_BALANCING and GC_VS_HALTI5_OUTPUT_COUNT
             * the [loop] hang knob's modes 1, 4, 5 and 8 */
            | super::knob_loop_hang::shader_group_mode() << 1
            /* ...and PS_INPUT_COUNT's DUAL16 bit the lane-z knob's mode 5,
             * above the hang knob's modes (bits 1 to 4) */
            | u32::from(super::knobs_lane_z::dual16_sh_config()) << 8,
    ]);
    true
}

/// `shader::emit_shader_code`'s and `shader::emit_uniforms`' inputs: the
/// uniform blocks, the copies' addresses, the orientation the frag-coord
/// and point-coord constants follow, and what a texture-size constant reads.
fn program_key(k: &mut dedup::Key, d: &GcDraw) -> bool {
    shaders_key(k, d);
    /* a block's address is nonzero only for a draw the GL core handed a
     * block range (`block_addresses`); the flag says whether they follow */
    let blocks = d.gl.num_vs_ubos != 0 || d.gl.num_fs_ubos != 0;
    k.array(&[
        d.vs_ubo_gpu as u32,
        d.fs_ubo_gpu as u32,
        u32::from(mirrors(d.gl.flip_y)),
        d.gl.target_h,
        d.textures.len() as u32,
        d.vs_textures.len() as u32,
        /* SH_CONFIG at both code pointers follows the lane-z knob's mode 5
         * (`shader::sh_config`, a test knob) */
        u32::from(blocks) | u32::from(super::knobs_lane_z::dual16_sh_config()) << 1,
    ]);
    if blocks {
        k.array(&d.vs_block_gpu.map(|b| b as u32));
        k.array(&d.fs_block_gpu.map(|b| b as u32));
    }
    k.words(d.vs_uniforms);
    k.words(d.fs_uniforms);
    for t in d.textures.iter().chain(d.vs_textures) {
        k.array(&[
            u32::from_le_bytes([t.unit, t.type_, t.mip_filter, t.mip_levels]),
            t.width,
            t.height,
            /* textureSize's constants count from the base level (u16 below u8) */
            u32::from(t.layers) | u32::from(t.base_level) << 16,
        ]);
    }
    true
}

/// How `emit_draw` fits `d` into DRAW_INSTANCED's 24-bit instance and
/// vertex counts: (instances per part, vertices per part, vertices one part
/// advances `first` by), or `None` when the draw cannot be split without
/// changing what it draws (a counted refusal, never a truncated count).
/// An instance split restarts gl_InstanceID and the per-instance fetch at 0
/// in every part, so it needs neither; a vertex split keeps each part on a
/// primitive boundary (a strip repeats the vertices it shares, an even step
/// keeps a triangle strip's winding; a fan or a loop cannot be cut). An
/// indexed draw's third word is the index bias, not the start (the start is
/// the index stream's base, written once), so it is never split by vertex.
fn draw_parts(d: &GcDraw) -> Option<(u32, u32, u32)> {
    const MAX: u32 = 0xff_ffff;
    let instances = d.instance_count.max(1);
    if instances > MAX {
        let n = (d.num_streams as usize).min(GC_MAX_VERTEX_ELEMENTS);
        let per_instance = d.streams[..n].iter().any(|s| s.divisor != 0);
        let splits = d.vertex_count <= MAX && !per_instance && d.vs.vs_instance_id_reg1 == 0;
        return splits.then_some((MAX, d.vertex_count, 0));
    }
    if d.vertex_count <= MAX {
        return Some((instances, d.vertex_count, d.vertex_count));
    }
    if instances > 1 || d.indexed {
        return None;
    }
    match d.prim {
        GC_PRIM_POINTS | GC_PRIM_TRIANGLES => Some((1, MAX, MAX)),
        GC_PRIM_LINES => Some((1, MAX - 1, MAX - 1)),
        GC_PRIM_LINE_STRIP => Some((1, MAX, MAX - 1)),
        GC_PRIM_TRIANGLE_STRIP => Some((1, MAX - 1, MAX - 3)),
        _ => None,
    }
}

/// The depth surface's stride and base address are the backend's, not the
/// frame's, so `emit_draw` is handed them rather than reaching for the global
/// state while the frame is borrowed.
///
/// Each state group goes through [`dedup::group`]: written only when its
/// words differ from the ones the stream holds last for it. That needs each
/// group's registers to be written by no other group and by nothing else
/// between two draws of a stream: each writer below owns its registers (the
/// vertex elements, the index stream, the vertex streams, the rasteriser's
/// viewport and scissor, RA_CONTROL and RA_EARLY_DEPTH, the multisample
/// state, the pixel engine, the two stages' wiring, the instruction ranges
/// with the constant file, and the samplers with their descriptor addresses
/// and INVALIDATEs, `texture::emit_textures`). The flushes (the texture
/// cache's among them, which is what a texture whose texels changed under
/// an unchanged descriptor needs), the stalls, the occlusion counter and the
/// prefetches are written at every draw, outside the groups; `emit_context_init` runs only
/// at the start of a stream, where the groups are forgotten (`frame_open`).
fn emit_draw(f: &mut GcFrame, d: &GcDraw, depth_stride: u32, depth_addr: u32) -> i32 {
    let Some((part_instances, part_vertices, vertex_step)) = draw_parts(d) else {
        glog_once!("yakogl/vivante: draw refused: a count past DRAW_INSTANCED's 24 bits that cannot be split");
        return -crate::util::EINVAL;
    };
    emit_flushes(&mut f.w);
    /* after the flushes' RA->PE stall: the draws before are done when the
     * counter switches. A clear is never counted (ES 3.0 4.2.3). */
    oq_arm(&mut f.w, if d.is_clear { 0 } else { d.gl.occlusion_query });
    dedup::group(&mut f.w, Group::Vertex, |c| emit_vertex_elements(c, d));

    dedup::group(&mut f.w, Group::Index, |c| {
        if d.indexed {
            c.state(GC_FE_INDEX_STREAM_BASE_ADDR, d.index_gpu as u32);
            c.state(GC_FE_INDEX_STREAM_CONTROL, d.index_type);
            c.state(GC_FE_PRIMITIVE_RESTART_INDEX, 0);
        }
    });
    dedup::group(&mut f.w, Group::Streams, |c| emit_streams(c, d));
    dedup::group_keyed(
        &mut f.w,
        Group::Raster,
        |k| raster_key(k, d),
        |c| {
            emit_raster_state(c, d);
            true
        },
    );
    dedup::group(&mut f.w, Group::Ra, |c| emit_ra_state(c, d));
    dedup::group(&mut f.w, Group::Msaa, |c| emit_msaa_state(c, d));
    dedup::group_keyed(
        &mut f.w,
        Group::Pe,
        |k| pe_key(k, d, depth_stride, depth_addr),
        |c| {
            emit_pe_state(c, d, depth_stride, depth_addr);
            true
        },
    );
    match dedup::group_keyed(&mut f.w, Group::Shader, |k| shader_key(k, d), |c| shader::emit_shader_state(c, d)) {
        /* the writer's one effect besides its words: what
         * GL_VARYING_COMPONENT_USE holds now, as it was after the draw
         * the key was taken from (the key holds what it held before) */
        dedup::Keyed::Hit => g().component_use_marked = g().shader_marks_after,
        dedup::Keyed::Ran(true) => g().shader_marks_after = g().component_use_marked,
        dedup::Keyed::Ran(false) => return -1,
    }

    /* The shader and sampler state is not self-synchronising: hold the front
     * end until the pixel engine has finished the draw already in flight. */
    f.w.stall(GC_SYNC_FE, GC_SYNC_PE);
    let rc = texture::emit_textures(f, d);
    if rc != 0 {
        return rc;
    }
    dedup::group_keyed(
        &mut f.w,
        Group::Program,
        |k| program_key(k, d),
        |c| {
            shader::emit_shader_code(c, d);
            shader::emit_uniforms(c, d);
            true
        },
    );
    shader::emit_prefetch(&mut f.w);
    /* the [loop] hang knob's mode 6 (a test knob) holds the front end instead */
    f.w.stall(if super::knob_loop_hang::draw_fe_stall() { GC_SYNC_FE } else { GC_SYNC_RA }, GC_SYNC_PE);

    /* one DRAW_INSTANCED per part (draw_parts); most draws are one part */
    let instances = d.instance_count.max(1);
    let mut i = 0;
    while i < instances {
        let n = part_instances.min(instances - i);
        let mut v = 0;
        loop {
            let nv = part_vertices.min(d.vertex_count - v);
            f.w.draw_instanced(d.indexed, d.prim, n, nv, d.first + v);
            if vertex_step == 0 || v + nv >= d.vertex_count {
                break;
            }
            v += vertex_step;
        }
        i += n;
    }
    0
}

/// Mesa's context-init `PS_MSAA_CONFIG` (etnaviv_context.c,
/// `etna_reset_gpu_state`: `0x6fffffff & 0xf70fffff & 0xfff6ffff &
/// 0xfffff6ff & 0xffffff7f`): every write mask clear, so the sample mask is
/// 0xf, its enable 0, sample coverage off with value 16 and no invert.
/// [`emit_context_init`] writes it only under lane-z knob mode 6
/// (`knobs_lane_z::LANE_Z_PS_MSAA_CONFIG_INIT`, dual16-study H1).
pub const PS_MSAA_CONFIG_MESA_INIT: u32 = 0x6706_f67f;

/// The state a fresh command stream has to establish before its first draw:
/// the 3D pipe, the constants the blob writes once, and the descriptor-based
/// texture unit. Mesa calls this the GPU state reset. Public for the host
/// tests that read its words (tests/vivante_dual16_h1_knob.rs).
pub fn emit_context_init(c: &mut GcCmd) {
    let zero = [0u32; GC_NFE_GENERIC_ATTRIB_COUNT];

    c.state(GC_GL_PIPE_SELECT, GC_PIPE_3D);
    c.state(GC_GL_API_MODE, GC_API_MODE_OPENGL);
    c.state(GC_PA_W_CLIP_LIMIT, 0x3400_0001);
    c.state(GC_PA_FLAGS, 0);
    c.state(GC_PA_VIEWPORT_UNK00A80, 0x38a0_1404);
    c.state(GC_PA_VIEWPORT_UNK00A84, 8192.0f32.to_bits());
    c.state(GC_PA_ZFARCLIPPING, 0);
    c.state(GC_RA_HDEPTH_CONTROL, 0x0000_7000);
    c.state(GC_PS_CONTROL_EXT, 0);
    c.state(GC_VS_HALTI1_UNK00884, 0x0000_0808);
    c.state(GC_RA_UNK00E0C, 0);
    c.state(GC_PS_HALTI3_UNK0103C, 0x7654_3210);
    c.state(GC_PE_HALTI4_UNK014C0, 0);
    c.state(GC_NTE_DESCRIPTOR_CONTROL, GC_NTE_DESCRIPTOR_ENABLE);
    c.state(GC_FE_HALTI5_UNK007D8, 0x0000_0002);
    c.state(GC_PS_SAMPLER_BASE, 0);
    c.state(GC_SH_CONFIG, super::shader::sh_config());
    if let Some((reg, val)) = super::knobs_lane_z::st_init_word() {
        /* lane-z knob modes 8 and 9 (ST row): a state galcore's context
         * buffer writes and yakogl never did (issue #29705) */
        c.state(reg, val);
    }
    /* alpha to coverage off, every sample written */
    /* alpha to coverage off, every sample written. The five masks this used
     * to AND together were a transcription of the blob's word; only two bits
     * of it mean anything and the rest cleared bits Mesa leaves set. */
    if super::knobs_lane_z::ps_msaa_config_init() {
        /* lane-z knob mode 6 (dual16-study H1): Mesa's word first, which
         * writes the sample-mask and sample-coverage fields this one
         * leaves as they were */
        c.state(GC_PS_MSAA_CONFIG, PS_MSAA_CONFIG_MESA_INIT);
    }
    c.state(GC_PS_MSAA_CONFIG, !(GC_PS_MSAA_ALPHA_TO_COVERAGE | GC_PS_MSAA_ALPHA_TO_COVERAGE_MASK));
    c.state(GC_GL_BUG_FIXES, 0x6);
    /* the descriptor cache holds nothing from an earlier stream */
    c.state(GC_NTE_DESCRIPTOR_FLUSH, 0);
    c.state(GC_GL_FLUSH_CACHE, GC_FLUSH_DESCRIPTOR);
    /* the [loop] hang knob's modes 7 and 8 (a test knob) */
    if super::knob_loop_hang::icache_invalidate() {
        c.state(GC_VS_ICACHE_INVALIDATE, GC_VS_ICACHE_INVALIDATE_ALL);
    }
    if let Some(word) = super::knob_loop_hang::usc_control() {
        c.state(GC_GL_USC_CONTROL, word);
    }
    /* some parts come out of reset with attributes enabled; clearing the whole
     * array gives the front end the edge it needs to disable them */
    c.state_multi(nfe_generic_attrib_config0(0), &zero);
}

/// Under lane-z knob mode 7 on the ST row (`knobs_lane_z::flop_reset`,
/// plan #548's flop-reset-knob): take the PPU flop-reset job's three buffers
/// from `alloc` (the frame arena in [`frame_open`], each
/// `flop_reset::BUFFER_ALIGN`-aligned, about 1 KiB), write the input image
/// and the four instructions into them, and return the job's command words
/// (galcore's encoding, `flop_reset::PPU_ENCODING_GALCORE`), which
/// [`emit_frame_start`] puts in front of the context init. `Ok(None)` under
/// every other mode and row, without calling `alloc`; `Err(())` when the
/// knob asks for the job and `alloc` has no room. Public for
/// tests/vivante_flop_reset_knob.rs.
#[allow(clippy::result_unit_err)]
pub fn flop_reset_prelude(
    mut alloc: impl FnMut(usize, usize) -> Option<(*mut u8, u64)>,
) -> Result<Option<[u32; yakogl_core::gpu::vivante::flop_reset::COMMAND_WORDS]>, ()> {
    use yakogl_core::gpu::vivante::flop_reset;
    if !super::knobs_lane_z::flop_reset() {
        return Ok(None);
    }
    let a = flop_reset::BUFFER_ALIGN;
    let (input_cpu, input) = alloc(flop_reset::INPUT_BYTES, a).ok_or(())?;
    let (_, output) = alloc(flop_reset::OUTPUT_BYTES, a).ok_or(())?;
    let (shader_cpu, shader) = alloc(flop_reset::SHADER_BYTES, a).ok_or(())?;
    let job = flop_reset::flop_reset_job(
        flop_reset::FlopResetBuffers { input: input as u32, output: output as u32, shader: shader as u32 },
        flop_reset::PPU_ENCODING_GALCORE,
    );
    // SAFETY: `alloc` handed out INPUT_BYTES at `input_cpu` and SHADER_BYTES
    // at `shader_cpu`, each 64-byte aligned (so u32-aligned) and not
    // overlapping; INPUT_IMAGE is INPUT_BYTES / 4 words and the instructions
    // SHADER_BYTES / 4. galcore leaves the output unwritten; so does this.
    unsafe {
        core::ptr::copy_nonoverlapping(
            flop_reset::INPUT_IMAGE.as_ptr(),
            input_cpu as *mut u32,
            flop_reset::INPUT_IMAGE.len(),
        );
        core::ptr::copy_nonoverlapping(job.instructions.as_ptr(), shader_cpu as *mut u32, job.instructions.len());
    }
    Ok(Some(job.commands))
}

/// The words a frame's stream opens with: the `prelude`
/// ([`flop_reset_prelude`]'s job, only under lane-z knob mode 7 on the ST
/// row), then [`emit_context_init`], which writes `GL_PIPE_SELECT` 3D and
/// `GL_API_MODE` OPENGL first and so takes the GPU back from the job's
/// OpenCL mode. With no prelude this is the context init alone, as before
/// the mode existed. Public for tests/vivante_flop_reset_knob.rs.
pub fn emit_frame_start(c: &mut GcCmd, prelude: Option<&[u32]>) {
    if let Some(words) = prelude {
        for &w in words {
            c.word(w);
        }
    }
    emit_context_init(c);
}

/* ---- the slow-kick experiment (test knobs, issue #1281) ------------------
 * Two switches for the board session that looks for what holds the slow
 * phase of glmark2 terrain's first kick (tools/cts/log/
 * 2027-01-01-mp2-glmark2-4bacbf3c-terrain-kicks): the number of stream slots
 * and cache invalidations at the start of every kick. Both off by default,
 * and then no word of a stream changes. */

#[cfg(feature = "test-knobs")]
static STREAM_SLOTS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(GC_FRAMES);

/// Use `slots` stream slots in turn, 3 to 5, from the next [`gc_init`] on (a
/// back end already up keeps its own); 4 is the default. Returns 0, or
/// -EINVAL for another number, which changes nothing.
///
/// 3 leaves every other buffer at its default address (the fourth slot's
/// memory stays allocated). 5 takes 1.5 MiB more of the pool, which moves
/// what is allocated later; a pool without that room fails [`gc_init`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_stream_slots(slots: u32) -> i32 {
    if !(3..=GC_FRAMES_MAX as u32).contains(&slots) {
        return -crate::util::EINVAL;
    }
    STREAM_SLOTS.store(slots as usize, core::sync::atomic::Ordering::Relaxed);
    0
}

/// What each bit of [`gc_debug_set_kick_invalidate`]'s mask writes, bit 0
/// first: register and value. Names and bits are rnndb's
/// (driver/src/vivante/hw/state*.xml.h). Bits 0 to 7 repeat what a kick's
/// start writes anyway ([`emit_context_init`], the first draw's
/// [`emit_flushes`]); bits 8 to 11 are not written there otherwise.
#[cfg(feature = "test-knobs")]
pub const KICK_INVALIDATE: [(u32, u32); 12] = [
    (GC_GL_FLUSH_CACHE, GC_FLUSH_DEPTH),
    (GC_GL_FLUSH_CACHE, GC_FLUSH_COLOR),
    (GC_GL_FLUSH_CACHE, GC_FLUSH_TEXTURE),
    (GC_GL_FLUSH_CACHE, GC_FLUSH_TEXTUREVS),
    (GC_GL_FLUSH_CACHE, GC_FLUSH_SHADER_L1),
    (GC_TS_FLUSH_CACHE, GC_TS_FLUSH),
    /* with NTE_DESCRIPTOR_FLUSH before it, as the context init has it */
    (GC_GL_FLUSH_CACHE, GC_FLUSH_DESCRIPTOR),
    (GC_VS_ICACHE_INVALIDATE, GC_VS_ICACHE_INVALIDATE_ALL),
    /* GL_FLUSH_CACHE SHADER_L2 */
    (GC_GL_FLUSH_CACHE, 0x0000_0040),
    /* GL_FLUSH_CACHE UNK10 and UNK11: meaning unknown. Mesa writes both
     * around its BLT engine's work (0xc23, etnaviv_blt.c) and its NN and TP
     * jobs (etnaviv_ml.c), and so does the PPU flop-reset job. */
    (GC_GL_FLUSH_CACHE, 0x0000_0400),
    (GC_GL_FLUSH_CACHE, 0x0000_0800),
    /* MMUv2_CONFIGURATION MODE_MASK | FLUSH: the MMU's address translations,
     * as docs/notes/imx8mp-gc-driver-notes.md (M2) gives the word */
    (0x0000_0184, 0x0000_0018),
];

/// The mask bit above the table's: the front-end command SNAP_PAGES, not a
/// register write. Its meaning is not documented (the name suggests it aligns
/// shader-cache allocations to pages). ST's kernel driver sends it after a
/// flush and stall when it loads a context (gcnano-binaries c981b560,
/// hal/kernel/arch/gc_hal_kernel_context.c); Mesa never does.
#[cfg(feature = "test-knobs")]
pub const KICK_SNAP_PAGES: u32 = 1 << KICK_INVALIDATE.len();

/// SNAP_PAGES: opcode 0x13 in bits 31:27 with bits 4:0 set, then 0; two
/// words, so the stream stays 64-bit aligned.
#[cfg(feature = "test-knobs")]
const SNAP_PAGES: [u32; 2] = [0x9800_001f, 0];

#[cfg(feature = "test-knobs")]
static INVALIDATE_MASK: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Write the invalidations `mask` names ([`KICK_INVALIDATE`]) at the start of
/// every kick opened from here on, then hold the front end until the pixel
/// engine is done with them, then send SNAP_PAGES if [`KICK_SNAP_PAGES`] is
/// set; 0, the default, writes nothing. Returns 0, or
/// -EINVAL for a mask with an unknown bit, which changes nothing.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_kick_invalidate(mask: u32) -> i32 {
    if mask & !(KICK_SNAP_PAGES | (KICK_SNAP_PAGES - 1)) != 0 {
        return -crate::util::EINVAL;
    }
    INVALIDATE_MASK.store(mask, core::sync::atomic::Ordering::Relaxed);
    0
}

/// The invalidations asked for, one LOAD_STATE each, and one FE to PE stall
/// behind them: the descriptor and instruction cache writes of the context
/// init have none before the first draw's state. SNAP_PAGES goes behind the
/// stall, which is there for [`KICK_SNAP_PAGES`] alone as well.
#[cfg(feature = "test-knobs")]
fn emit_kick_invalidate(c: &mut GcCmd) {
    let mask = INVALIDATE_MASK.load(core::sync::atomic::Ordering::Relaxed);
    if mask == 0 {
        return;
    }
    for (i, &(reg, value)) in KICK_INVALIDATE.iter().enumerate() {
        if mask & 1 << i == 0 {
            continue;
        }
        if value == GC_FLUSH_DESCRIPTOR {
            c.state(GC_NTE_DESCRIPTOR_FLUSH, 0);
        }
        c.state(reg, value);
    }
    c.stall(GC_SYNC_FE, GC_SYNC_PE);
    if mask & KICK_SNAP_PAGES != 0 {
        SNAP_PAGES.iter().for_each(|&w| c.word(w));
    }
}

/* ---- frames ------------------------------------------------------------- */

fn frame_open(target_gpu: u64, w: u32, h: u32) -> i32 {
    let g = g();
    let cur = g.cur;
    let fence = g.frames[cur].fence;

    /* the frame's buffers are still in the GPU's hands until its fence has
     * completed; wait rather than overwrite a stream being fetched */
    match fence_outcome(fence) {
        Some(0) => {}
        /* a reset threw the slot's kick away: counted, and the slot is free
         * for the caller's draw */
        Some(rc) => crate::backend::note_work_lost("a stream slot's kick", rc),
        None => {
            g.waits += 1;
            let rc = wait_fence(fence);
            if rc != 0 {
                /* the caller's GL error speaks of its own draw; the kicks up to
                 * this slot's are lost as well */
                crate::backend::note_work_lost("wait for a stream slot", rc);
                return -1;
            }
        }
    }
    let f = &mut g.frames[cur];
    f.arena_used = 0;
    f.extra_used = 0;
    f.w.words = f.cmd.cpu as *mut u32;
    f.w.used = 0;
    /* The last GC_KICK_TAIL_BYTES of the buffer belong to the OSAL (it writes
     * a LINK there to run the stream), so they are not capacity. The
     * allocation is 64-byte aligned and the tail is 8, which leaves an even
     * capacity: that is what lets frame_submit's closing pad word always
     * fit. */
    if f.w.words.is_null() || f.cmd.size <= GC_KICK_TAIL_BYTES as usize {
        return -1;
    }
    f.w.cap = ((f.cmd.size - GC_KICK_TAIL_BYTES as usize) / 4) as u32;
    f.w.overflow = false;
    g.ms_room = false; /* a new stream: no room kept */
    oq().on = 0; /* a new stream: nothing armed */
    oq().open = 0;
    /* ...and no state group known: the first draw writes every one */
    dedup::invalidate();
    /* lane-z knob mode 7 on the ST row: the PPU flop-reset job first, its
     * buffers in this frame's arena (flushed with it at the submit) */
    let Ok(prelude) = flop_reset_prelude(|bytes, align| f.arena_alloc(bytes, align)) else {
        return -1;
    };
    emit_frame_start(&mut f.w, prelude.as_ref().map(|p| &p[..]));
    #[cfg(feature = "test-knobs")]
    emit_kick_invalidate(&mut f.w);
    g.recording = true;
    #[cfg(feature = "test-knobs")]
    super::kick_log::opened();
    frame_open_to_osal(true);
    g.target_gpu = target_gpu;
    g.target_w = w;
    g.target_h = h;
    0
}

/// Tell the OSAL whether a frame that may reference GPU memory is being
/// recorded (OSAL_QUERY_GC_FRAME_OPEN): without one it holds a free only for
/// the last submitted kick instead of the next one, which does not exist
/// until something draws (dEQP texture.size on the i.MX8MP ran out of the
/// carveout with 32 MiB held that way). An OSAL without the query keeps
/// holding for the next kick. The V3D's job_open_to_osal is the same rule.
fn frame_open_to_osal(open: bool) {
    if let Some(q) = osal::ops().and_then(|o| o.query) {
        let mut v = open as u32;
        // SAFETY: a u32 in-parameter of the size passed.
        let _ = unsafe { q(osal::OSAL_QUERY_GC_FRAME_OPEN, &mut v as *mut u32 as *mut c_void, 4) };
    }
}

/// [`frame_submit`] where the back end ends the frame for a reason of its
/// own: no wrapper of the GL core (`backend::flush`, `finish`, ...) sees the
/// result, so a failure is counted as lost GPU work here. An entry point the
/// GL core counts calls [`frame_submit`] and returns what it says instead.
pub(super) fn submit_counted(what: &str) -> i32 {
    let rc = frame_submit();
    if rc != 0 {
        crate::backend::note_work_lost(what, rc);
    }
    rc
}

/// Close the open frame and hand it to the GPU. Non-zero when work in it is
/// lost: the kick did not submit, or the wait for its padded 4x resolve
/// failed ([`finish_pad_copy`]). The caller reports it, once: to the GL core,
/// whose wrappers count it, or through [`submit_counted`].
fn frame_submit() -> i32 {
    let g = g();

    if !g.recording {
        return 0;
    }
    g.recording = false;
    /* closed on every path below: submitted, or lost with a message */
    frame_open_to_osal(false);
    /* the stream ends (after the resolve below, which writes the pixel
     * engine's and the resolve engine's registers): its groups go with it */
    dedup::invalidate();
    let f = &mut g.frames[g.cur];
    /* the count of a query still armed is stored before the stream ends
     * (etnaviv suspends every active query at a flush); its room was kept */
    oq_suspend(&mut f.w);
    /* a render resource the stream drew into goes back to its image's rows
     * ([`ext_settle`]), so they are current when the kick has completed */
    let image_copy = ext_settle();
    /* ...and a 4x surface's samples are averaged into its rows
     * ([`ms_surface_settle`]), once a kick */
    let surface_copy = ms_surface_settle();
    let f = &mut g.frames[g.cur];
    if f.w.overflow {
        glog_once!("yakogl/vivante: command buffer full; the frame is truncated");
    }

    /* A multisampled frame rasterised into the scratch surface: average it
     * back into the target before the frame ends, while the stream is still
     * being written. The resolve runs at the end of the stream only, so a
     * draw that leaves the 4x target ends the stream (`draw_one`,
     * docs/notes/gc-kick-continue.md D2). */
    let mut pad_copy = None;
    let mut resolved = 0;
    if g.ms_dest_gpu != 0 {
        /* in the room kept since the target's first draw ([`ms_resolve_reserve`]) */
        if core::mem::take(&mut g.ms_room) {
            f.w.cap += RS_BLIT_WORDS;
        }
        emit_resolve(&mut f.w);
        pad_copy = g.ms_pad_copy.take();
        resolved = core::mem::take(&mut g.ms_dest_gpu);
    }
    if flip_mode() == FLIP_STUDY_RS_COPY {
        rs_flip_study(&mut g.frames[g.cur].w);
    }
    let f = &mut g.frames[g.cur];

    /* [loop] hang knob mode 2 (a test knob): one more stall closes the stream.
     * Whole or not at all: a STALL command cut short would take the next
     * words as its token. */
    if super::knob_loop_hang::frame_end_stall() {
        if f.w.used + 4 <= f.w.cap {
            f.w.stall(GC_SYNC_FE, GC_SYNC_PE);
        } else {
            glog_once!("yakogl/vivante: no room for the [loop] hang knob's stall: a frame went without it");
        }
    }

    /* The stream ends where the backend's last command ends: the OSAL adds the
     * flushes and the EVENT that raise the fence (kick.rs). The front end
     * fetches 64-bit words, so hand it an even number of them. */
    f.w.pad();

    // SAFETY: the words written so far, and the arena bytes handed out, are
    // both inside their live mappings.
    unsafe {
        cache_flush_raw(f.cmd.cpu, f.w.used as usize * 4);
        if !f.arena.cpu.is_null() {
            cache_flush_raw(f.arena.cpu, f.arena_used as usize);
        }
        if !f.extra.cpu.is_null() && f.extra_used != 0 {
            cache_flush_raw(f.extra.cpu, f.extra_used as usize);
        }
    }

    let kick = GcKick { magic: GC_KICK_MAGIC, stream_bytes: f.w.used * 4, stream_gpu: f.cmd.gpu };
    /* A stream that does not reach the GPU leaves GL_VARYING_COMPONENT_USE
     * as the kick before it did, not as recorded: unknown, so the next draw
     * writes it. */
    let Some(submit) = osal::ops().and_then(|o| o.submit) else {
        g.component_use_marked = true;
        oq().lost |= oq().open;
        return -1;
    };
    // SAFETY: `kick` is a live GcKick of the size passed.
    let fence = unsafe { submit(&kick as *const GcKick as *const c_void, core::mem::size_of::<GcKick>()) };
    if fence < 0 {
        glog_once!("yakogl/vivante: submit failed ({})", fence as i32);
        g.component_use_marked = true;
        oq().lost |= oq().open;
        return -1;
    }
    f.fence = fence;
    oq().streams[g.cur] = oq().open;
    /* a 4x framebuffer object's scratch holds every sample of the job, and
     * the stream resolves it into the storage (msaa_fbo.rs): only now, a
     * stream that was lost stored nothing */
    if resolved != 0 {
        super::msaa_fbo::stored(resolved);
    }
    g.kick_id = kick_order::next(g.kick_id);
    g.frames[g.cur].kick_id = g.kick_id;
    g.kicks = g.kicks.wrapping_add(1);
    #[cfg(feature = "test-knobs")]
    super::kick_log::submitted(g.cur, &g.frames[g.cur]);
    g.cur = (g.cur + 1) % g.slots;
    /* a padded resolve went into the temporary: its rectangle reaches the
     * storage now (`emit_resolve`). A stream holds one of the three at most:
     * a draw that leaves such a target ends it (`draw_one`) */
    pad_copy.or(surface_copy).or(image_copy).map_or(0, |copy| finish_pad_copy(copy, fence))
}

/* ---- the clear quad ----------------------------------------------------- */

/// A glClear the resolve engine's fill does not take ([`emit_rs_clear`]) is a
/// full-screen quad, which lets one draw clear colour, depth and stencil
/// together with the state the GL asked for. The tile-status fast clear is an
/// optimisation this backend leaves out.
fn emit_clear(f: &mut GcFrame, gl: &GlesDraw, code: (u64, u64), depth: (u32, u32)) -> i32 {
    const CORNER: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];
    /* GL's window-space clear depth 0..1, back through the viewport transform
     * into the clip space the quad is drawn in */
    let z = gl.clear_depth * 2.0 - 1.0;

    let Some((cpu, quad_gpu)) = f.arena_alloc(core::mem::size_of::<f32>() * 16, 16) else {
        return -1;
    };
    // SAFETY: the arena handed out 16 floats at `cpu`, 16-byte aligned.
    let quad: &mut [f32] = unsafe { core::slice::from_raw_parts_mut(cpu as *mut f32, 16) };
    for (i, corner) in CORNER.iter().enumerate() {
        quad[i * 4] = corner[0];
        quad[i * 4 + 1] = corner[1];
        quad[i * 4 + 2] = z;
        quad[i * 4 + 3] = 1.0;
    }
    let mut color = gl.clear_rgba;
    let alpha = clear_alpha_of(gl);
    if alpha == ClearAlpha::One {
        color[3] = 1.0;
    }
    /* the second pass's value for a 128-bit attachment's B,A plane, below */
    let ba = [color[2], color[3], color[2], color[3]];

    let mut d = GcDraw::new(gl, clear_vs(), clear_ps());
    d.vs_code_gpu = code.0;
    d.fs_code_gpu = code.1;
    // SAFETY: `color` is four floats on this stack frame, which outlives the
    // emit below; the clear shader reads them as its four constant dwords.
    d.fs_uniforms = unsafe { core::slice::from_raw_parts(color.as_ptr() as *const u32, 4) };
    d.streams[0] = GcStream { gpu: quad_gpu, stride: 16, divisor: 0 };
    d.num_streams = 1;
    d.elems[0] = GcElem {
        stream: 0,
        type_: GC_DATA_TYPE_FLOAT as u8,
        components: 4,
        normalize: GC_NORMALIZE_OFF as u8,
        start: 0,
        end: 16,
        nonconsecutive: true,
        vs_reg: clear_vs().viv.in_[0].reg,
    };
    d.num_elems = 1;
    d.vertex_count = 4;
    d.instance_count = 1;
    d.prim = GC_PRIM_TRIANGLE_STRIP;
    d.is_clear = true;
    d.clear_color = gl.do_clear;
    d.clear_depth = gl.do_clear_depth;
    d.clear_stencil = gl.do_clear_stencil;

    /* A 128-bit attachment's B,A plane takes the clear shader's one output,
     * whose x,y are R,G: its value is cleared by a second pass of the quad
     * with (B,A) in x,y, into the B,A planes alone (Mesa clears the two
     * planes apart, `(g << 32) | r` then `(a << 32) | b`, etnaviv_rs.c:399-419;
     * docs/notes/gc-derivate-float-surface.md). */
    let planes =
        gl.do_clear && hw_target_list(gl).list().iter().any(|t| t.plane == 1 && clear_takes(gl, t.slot as usize));
    d.clear_planes = u8::from(planes);
    let rc = emit_draw(f, &d, depth.0, depth.1);
    if rc != 0 {
        return rc;
    }
    d.clear_depth = false;
    d.clear_stencil = false;
    if planes {
        // SAFETY: as `color` above.
        d.fs_uniforms = unsafe { core::slice::from_raw_parts(ba.as_ptr() as *const u32, 4) };
        d.clear_planes = 2;
        let rc = emit_draw(f, &d, depth.0, depth.1);
        if rc != 0 {
            return rc;
        }
    }
    if alpha == ClearAlpha::Apart {
        /* alpha 1 into the alpha of the targets without one, which the
         * passes above left out (one clear value serves every target) */
        const ONES: [u32; 4] = [0x3f80_0000; 4];
        d.fs_uniforms = &ONES;
        d.clear_planes = 3;
        return emit_draw(f, &d, depth.0, depth.1);
    }
    0
}

/// [`emit_rs_clear`] on (the default) or off, for a board experiment that
/// wants the quad back.
static RS_CLEAR: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

fn gc_rs_clear_on() -> bool {
    RS_CLEAR.load(core::sync::atomic::Ordering::Relaxed)
}

/// Clears by the resolve engine's fill ([`emit_rs_clear`]) or always by the
/// quad.
pub extern "C" fn gc_debug_rs_clear(on: bool) {
    RS_CLEAR.store(on, core::sync::atomic::Ordering::Relaxed);
}

/// The resolve engine's fill for the clear `gl` asks for, or `None` when it
/// stays the quad: etnaviv's RS clear of a surface without tile status
/// (Mesa 26.2.1 etnaviv_rs.c etna_clear_rs), its words from
/// [`rs_clear::rs_clear`]. The quad shaded every pixel through the pixel
/// engine at its ~4 ns a pixel: about 4 ms of the route-3 cluster's frame
/// for its full-window clear (2026-11-05), and a depth pass's clear of its
/// whole depth surface each frame (glmark2 shadow, refract).
///
/// `ds` is the depth/stencil surface the draw was given: its row stride in
/// bytes, GPU address and rows ([`OwnedDepth`]). It is D24S8
/// and padded to 64x64, so its whole padded size is the fill's window, as
/// Mesa fills a padded surface. The colour fill covers the target's own
/// width and height at its row pitch: a window surface may be a view into a
/// wider scan-out buffer whose other columns are not the target's.
///
/// The clear stays the quad when it is scissored, multisampled or into a
/// 64-bit target; (colour) into several targets or none, masked, not
/// A8R8G8B8 or X8R8G8B8, not 16x4-aligned or drawn upward; (depth/stencil)
/// with no attachment, a stencil write mask other than 0xff, or storage
/// larger than the render area ([`area_covers_ds`]).
/// glDepthMask is already in `do_clear_depth` (gl/draw.rs). When one plane
/// stays the quad, the whole clear does.
/// The red, green and blue bytes of the resolve engine's A8R8G8B8 fill word
/// for a clear colour into a target of `format`: each channel's unorm byte,
/// or, for an sRGB target, its sRGB encoding (ES 3.0.6 4.1.8, the clear
/// value is linear; `gl::srgb::encode`). The fill writes the word as it is,
/// past the pixel engine whose PE_LOGIC_OP sRGB bit encodes a draw, so
/// unencoded it stored the linear value (gc-srgb-target: fbo.color.clear and
/// shared_colorbuffer_clear of srgb8_alpha8). Mesa packs its RS clear value
/// through the surface's sRGB format (etnaviv_clear_blit.c
/// etna_clear_blit_pack_rgba, util_pack_color). Alpha is linear.
fn rs_fill_rgb(format: u8, rgb: [f32; 3]) -> u32 {
    let ch = |v: f32| {
        if gles_surf_is_srgb(format) {
            u32::from(crate::gl::srgb::encode(v))
        } else {
            unorm8(v)
        }
    };
    (ch(rgb[0]) << 16) | (ch(rgb[1]) << 8) | ch(rgb[2])
}

fn rs_clear_of(gl: &GlesDraw, ds: (u32, u32, u32)) -> Option<rs_clear::Clear> {
    if gl.scissor || ms_scale(gl) > 1 || owned_mrt(gl).is_some() {
        return None;
    }
    let colour = if gl.do_clear {
        if gl.target_gpu == 0 || gl.num_targets > 1 || !gl.color_write || !clear_takes(gl, 0) {
            return None;
        }
        if gl.clear_color_mask != 0 && gl.clear_color_mask != 0xf {
            return None;
        }
        let alpha = match pe_color_format(gl.target_format) {
            (GC_PE_FORMAT_A8R8G8B8, false) => None,
            (GC_PE_FORMAT_X8R8G8B8, false) => Some(0xffu32),
            _ => return None,
        };
        let (w, h) = (gl.target_w, gl.target_h);
        if w == 0 || h == 0 || w % 16 != 0 || h % 4 != 0 || negative_stride(gl.flip_y) {
            return None;
        }
        let [r, g_, b, a] = gl.clear_rgba;
        let pixel = (alpha.unwrap_or_else(|| unorm8(a)) << 24) | rs_fill_rgb(gl.target_format, [r, g_, b]);
        /* into an owned target, the fill covers its whole (exact) size and
         * names its layout, as Mesa does: called linear it writes the same
         * bytes, and took longer on the STM32MP257F-DK (issue #1281) */
        let (addr, pitch, layout) = match owned_takes(gl.target_gpu) {
            Some(owned) => (owned as u32, super::layout::stride(Layout::Tiled, w, 4, true), SurfaceLayout::Tiled),
            None => (gl.target_gpu as u32, crate::backend::draw_pitch(gl) * 4, SurfaceLayout::Linear),
        };
        Some(rs_clear::ColourClear {
            surface: rs_clear::Surface { addr, padded_width: w, padded_height: h, bpp: 4, pitch, layout },
            pixel,
            write_mask: 0xf,
        })
    } else {
        None
    };
    let depth_stencil = if gl.do_clear_depth || gl.do_clear_stencil {
        if gl.depth_id == 0 && gl.stencil_id == 0 {
            return None; /* no attachment: the quad's pixel engine skips it (pe_zs.rs) */
        }
        if !area_covers_ds(gl) {
            return None;
        }
        let (stride, addr, rows) = ds;
        let stencil_write_mask =
            if gl.clear_stencil_write_mask != 0 { gl.clear_stencil_write_mask } else { gl.stencil_write_mask };
        /* an owned depth image, or a window's row-linear depth */
        let layout =
            if g().depth_layout == Layout::SuperTiled { SurfaceLayout::SuperTiled } else { SurfaceLayout::Linear };
        Some(rs_clear::DepthStencilClear {
            surface: rs_clear::Surface {
                addr,
                padded_width: stride / 4,
                padded_height: rows,
                bpp: 4,
                pitch: 0,
                layout,
            },
            has_stencil: true,
            clear_depth: gl.do_clear_depth,
            clear_stencil: gl.do_clear_stencil,
            depth: gl.clear_depth,
            stencil: gl.clear_stencil,
            depth_write: true,
            stencil_write_mask,
        })
    } else {
        None
    };
    Some(rs_clear::Clear { width: gl.target_w, height: gl.target_h, scissor: None, colour, depth_stencil })
}

/// Record the clear `gl` asks for as the resolve engine's fill
/// ([`rs_clear_of`], `ds` as there). Returns false when the clear is not one
/// it takes, and the caller draws the quad.
fn emit_rs_clear(f: &mut GcFrame, gl: &GlesDraw, ds: (u32, u32, u32)) -> bool {
    let Some(clear) = rs_clear_of(gl, ds) else {
        return false;
    };
    let Ok(words) = rs_clear::rs_clear(&clear) else {
        return false;
    };
    f.w.append(words.as_slice());
    true
}

/* ---- the backend entry points ------------------------------------------- */

fn completed_fence() -> i64 {
    match osal::ops().and_then(|o| o.completed) {
        // SAFETY: a plain query of the OSAL.
        Some(f) => unsafe { f() },
        None => i64::MAX, /* no way to ask: nothing is ever still pending */
    }
}

/// Has the job of `fence` (> 0) completed?
///
/// The GC7000 driver numbers its jobs in a `u32`, 0 left out
/// (driver/src/vivante/gc_render.c), and the OSAL hands the number on in the
/// `i64`: after `u32::MAX` comes 1. Two such numbers are ordered by their
/// wrapping distance, as the driver's own `fence_done` is, and right for
/// fences less than 2^31 apart: an older one can read as running, which
/// costs a wait. An answer outside the 32 bits is not that counter's
/// (`completed_fence`'s "cannot ask") and is ordered as it is; 0 is "no job
/// completed yet".
pub(super) fn fence_completed(fence: i64) -> bool {
    let done = completed_fence();
    match (u32::try_from(done), u32::try_from(fence)) {
        (Ok(done), Ok(fence)) => done != 0 && kick_order::at_or_before(fence, done),
        _ => done >= fence,
    }
}

/// The GPU mipmap chain stays in the open kick (mipmap.rs,
/// docs/notes/gc-kick-continue.md C5): no submit before or after the chain,
/// and `gc_return_mipmap_chain` waits for the chain's kick by its id. Off
/// unless this is set, until a board has run it. A test knob: it and its
/// setter exist only with the `test-knobs` feature, and a build without it
/// submits every chain before glGenerateMipmap returns, as before.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut gc_debug_chain_open_kick: i32 = 0;

/// Set [`gc_debug_chain_open_kick`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_chain_open_kick(on: i32) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(gc_debug_chain_open_kick).write(on) }
}

/// `gc_debug_chain_open_kick` is set; false in a build without `test-knobs`.
pub(super) fn chain_open_kick_on() -> bool {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: single-threaded by contract; a plain read of an int only
        // the setter writes.
        unsafe { core::ptr::addr_of!(gc_debug_chain_open_kick).read() != 0 }
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        false
    }
}

/// The fence of the kick submitted last (0 before any): what a caller that
/// just closed a frame with [`gc_flush`] remembers it by (mipmap.rs).
pub(super) fn last_submitted_fence() -> i64 {
    let g = g();
    g.frames[(g.cur + g.slots - 1) % g.slots].fence
}

/// Wait for `fence` without a bound: 0, or the OSAL's error. A kick that is
/// over afterwards is settled: [`fence_outcome`] does not report it again.
pub(super) fn wait_fence(fence: i64) -> i32 {
    let rc = match osal::ops().and_then(|o| o.wait) {
        // SAFETY: a plain wait on a fence this backend was handed.
        Some(f) => unsafe { f(fence, -1) },
        None => -1,
    };
    if rc == 0 || fence_completed(fence) {
        settle_fence(fence);
    }
    if rc != 0 {
        /* the driver may have reset the GPU: the register's value is unknown */
        g().component_use_marked = true;
        oq_kick_lost(fence);
    }
    rc
}

/// Note that the outcome of `fence` is known. False when it was before, or
/// when no stream slot holds the fence any more: `frame_open` settled it
/// before the slot was reused.
fn settle_fence(fence: i64) -> bool {
    let g = g();
    match g.frames.iter().position(|f| f.fence == fence) {
        Some(i) => core::mem::replace(&mut g.fence_settled[i], fence) != fence,
        None => false,
    }
}

/// How the kick of `fence` ended: `None` while it runs, `Some(0)` when there
/// is nothing to report, and the OSAL's error, once, when the kick is lost.
///
/// A GPU reset makes the fences it abandons read as complete, since nothing
/// uses their memory any more; only the OSAL's wait still tells them from
/// finished ones (-ECANCELED, driver/src/vivante/gc_render.c
/// `gc_render_recover`), and it does so every time. So a complete fence
/// nobody waited for is asked about once; that wait returns at once. An OSAL
/// without `completed` is not asked: a fence it has not finished would be
/// taken for a hang.
pub(super) fn fence_outcome(fence: i64) -> Option<i32> {
    if fence <= 0 {
        return Some(0);
    }
    if !fence_completed(fence) {
        return None;
    }
    let Some(wait) = osal::ops().filter(|o| o.completed.is_some()).and_then(|o| o.wait) else {
        return Some(0);
    };
    if !settle_fence(fence) {
        return Some(0);
    }
    // SAFETY: a plain query of a fence this backend was handed.
    let rc = unsafe { wait(fence, 0) };
    if rc != 0 {
        /* what the register holds after the reset is unknown */
        g().component_use_marked = true;
        oq_kick_lost(fence);
    }
    Some(rc)
}

/// The instruction cache fetches a shader from memory, so the backend's own
/// programs are uploaded once, the way the GL core uploads a program's, on a
/// [`PROGRAM_ALIGN`] boundary.
fn upload_shader(sh: &ShcShader, out: &mut OsalGpuMem) -> i32 {
    let bytes = sh.usc_dw as usize * 4;

    if osal::gpu_alloc_aligned(GC_HEAP_SHADER, bytes, PROGRAM_ALIGN, OSAL_MEM_DATA, out) != 0 {
        return -1;
    }
    if !out.cpu.is_null() {
        // SAFETY: the allocation is `bytes` long and the shader's code is
        // `usc_dw` dwords.
        unsafe {
            core::ptr::copy_nonoverlapping(sh.usc as *const u8, out.cpu as *mut u8, bytes);
            cache_flush_raw(out.cpu, bytes);
        }
        return 0;
    }
    match osal::ops().and_then(|o| o.gpu_write) {
        // SAFETY: the shader's code is `bytes` long.
        Some(f) => unsafe { f(out, 0, sh.usc as *const c_void, bytes) },
        None => -1,
    }
}

/// Swap in whether GL_VARYING_COMPONENT_USE now holds a marked point
/// coordinate, and say whether it did before.
pub(crate) fn swap_component_use_marked(now: bool) -> bool {
    core::mem::replace(&mut g().component_use_marked, now)
}

/// Must this draw write GL_VARYING_COMPONENT_USE? When it marks a component
/// itself, and on the draw after one that did -- including the process's
/// first draw (02fc8b79), which writes it GENERIC whatever an earlier client
/// left.
pub(crate) fn component_use_needs_write(marks: bool) -> bool {
    let was = swap_component_use_marked(marks);
    marks || was
}

/// A test knob's caller reset the GPU between two kicks, with none in flight
/// and none lost (`gc_render_reset_when_idle`, driver/src/vivante/gc_render.h).
/// A stream writes all its state itself ([`frame_open`]) but for
/// GL_VARYING_COMPONENT_USE, which is left out while the register is known to
/// hold GENERIC: unknown now, so the next draw writes it. Call it with no
/// stream open (after glFlush).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_gpu_was_reset() {
    g().component_use_marked = true;
}

pub extern "C" fn gc_init() -> i32 {
    let g = g();

    if g.inited {
        return 0;
    }
    *g = GcState::ZERO;
    /* Unknown until written: the first draw of the process writes
     * GL_VARYING_COMPONENT_USE GENERIC, whatever an earlier client left. */
    g.component_use_marked = true;
    /* the state-group skip is on from init, nothing known (a test that
     * compares it with every group written turns it off after this) */
    dedup::set_enabled(true);
    #[cfg(feature = "test-knobs")]
    {
        g.slots = STREAM_SLOTS.load(core::sync::atomic::Ordering::Relaxed);
    }
    /* never fewer than the default's: with 3 slots the fourth's buffers stay
     * allocated and unused, so every later allocation keeps its address */
    for f in g.frames.iter_mut().take(g.slots.max(GC_FRAMES)) {
        if osal::gpu_alloc(GC_HEAP_COMMAND, GC_CMD_WORDS * 4, OSAL_MEM_DATA, &mut f.cmd) != 0
            || osal::gpu_alloc(GC_HEAP_COMMAND, GC_ARENA_BYTES, OSAL_MEM_DATA, &mut f.arena) != 0
        {
            return -1;
        }
    }
    if upload_shader(clear_vs(), &mut g.clear_vs_code) != 0
        || upload_shader(clear_ps(), &mut g.clear_ps_code) != 0
        || upload_shader(super::mipmap::mipgen_ps(), &mut g.mipgen_ps_code) != 0
    {
        return -1;
    }
    /* GL's incomplete texture: one opaque black RGBA8 texel (R=G=B=0, A=1) */
    if osal::gpu_alloc(GC_HEAP_SHADER, 4, OSAL_MEM_DATA, &mut g.black_tex) != 0 {
        return -1;
    }
    {
        let texel = 0xFF00_0000u32.to_le_bytes();
        if !g.black_tex.cpu.is_null() {
            // SAFETY: the allocation is four bytes long.
            unsafe {
                core::ptr::copy_nonoverlapping(texel.as_ptr(), g.black_tex.cpu as *mut u8, 4);
                cache_flush_raw(g.black_tex.cpu, 4);
            }
        } else if let Some(f) = osal::ops().and_then(|o| o.gpu_write) {
            // SAFETY: the texel is four bytes; the OSAL bounds the write.
            if unsafe { f(&mut g.black_tex, 0, texel.as_ptr() as *const c_void, 4) } != 0 {
                return -1;
            }
        } else {
            return -1;
        }
    }
    g.inited = true;
    0
}

pub extern "C" fn gc_shutdown() {
    let g = g();

    if !g.inited {
        return;
    }
    for f in g.frames.iter_mut().take(g.slots.max(GC_FRAMES)) {
        osal::gpu_free(&mut f.cmd);
        osal::gpu_free(&mut f.arena);
        if !f.extra.impl_.is_null() {
            osal::gpu_free(&mut f.extra);
        }
    }
    g.depth = OsalGpuMem::ZERO;
    (g.depth_stride, g.depth_w, g.depth_h) = (0, 0, 0);
    if !g.clear_vs_code.impl_.is_null() {
        osal::gpu_free(&mut g.clear_vs_code);
    }
    if !g.clear_ps_code.impl_.is_null() {
        osal::gpu_free(&mut g.clear_ps_code);
    }
    if !g.mipgen_ps_code.impl_.is_null() {
        osal::gpu_free(&mut g.mipgen_ps_code);
    }
    super::mipmap::reset();
    /* the kept samples of every 4x framebuffer object (msaa_fbo.rs) */
    super::msaa_fbo::release_all();
    if !g.ms_pad.impl_.is_null() {
        osal::gpu_free(&mut g.ms_pad);
        g.ms_pad_bytes = 0;
    }
    if !g.black_tex.impl_.is_null() {
        osal::gpu_free(&mut g.black_tex);
    }
    if !g.no_colour.impl_.is_null() {
        osal::gpu_free(&mut g.no_colour);
    }
    if !oq_mem().impl_.is_null() {
        osal::gpu_free(oq_mem());
    }
    *oq_mem() = OsalGpuMem::ZERO;
    *oq() = GcOq::ZERO;
    dedup::invalidate();
    *g = GcState::ZERO;
}

/// The GPU address of the 1x1 opaque black texel GL's incomplete texture
/// samples as (0 before gc_init, which leaves the descriptor unbuilt).
pub(super) fn black_texel_gpu() -> u64 {
    g().black_tex.gpu
}

/// What one draw may take from the frame arena, rounded up: every client
/// array and a client index array copied at 64-byte alignment
/// ([`GcFrame::snapshot`]), plus a margin for the rest -- the uniform
/// snapshots, the texture descriptors and the clear quad. A frame whose arena
/// cannot take this much more is submitted before the draw rather than
/// failing in the middle of it: dEQP texture.vertex draws a 127 x 127 grid
/// from client arrays (16,384 vertices, 96,774 u16 indices, ~450 KB) several
/// times in one frame, and the second grid found the 1 MiB arena full and
/// was dropped -- the picture came back the clear colour (i.MX8MP,
/// 2085847f).
fn staging_need(gl: &GlesDraw) -> usize {
    const MARGIN: usize = 64 * 1024;
    let round = |b: u32| (b as usize + 63) & !63;
    let attribs: usize = gl.attribs[..(gl.num_attribs as usize).min(gl.attribs.len())]
        .iter()
        .filter(|a| !a.cpu.is_null())
        .map(|a| round(a.cpu_bytes))
        .sum();
    let index = if gl.index_cpu.is_null() { 0 } else { round(gl.index_bytes) };
    /* the two stage arrays' copies for `load` (ubo_copy), taken whether the
     * program reads one or not: a default block is a few KiB (a stage with
     * uniform blocks hands over its default rows only) */
    let ubo =
        round(u32::from(gl.vs_uniform_dwords) * 4 + UBO_TAIL) + round(u32::from(gl.fs_uniform_dwords) * 4 + UBO_TAIL);
    /* and the copies of block ranges shorter than their blocks (block_gpu) */
    let blocks: usize = stage_ubos(gl, false)
        .iter()
        .chain(stage_ubos(gl, true))
        .filter(|u| !reads_range_in_place(u))
        .map(|u| round(block_copy_bytes(u)))
        .sum();
    attribs + index + ubo + blocks + MARGIN
}

/// The ranges the GL core bound to a stage's uniform blocks
/// (`GlesDraw::vs_ubos` / `fs_ubos`): one per block of its block table, for
/// a stage whose code reads its blocks in place (every GC7000 stage that
/// declares one, `shaderc::block_reads_in_place`).
fn stage_ubos(gl: &GlesDraw, fragment: bool) -> &[GlesUbo] {
    let (u, n) = if fragment { (&gl.fs_ubos, gl.num_fs_ubos) } else { (&gl.vs_ubos, gl.num_vs_ubos) };
    &u[..usize::from(n).min(u.len())]
}

/// Whether the code reads block range `u` where the buffer holds it: the
/// range holds the whole block, at a dword-aligned address the GPU's
/// 32-bit `load` base reaches (`SHC_VIV_CONST_UBO_ADDR` is one dword).
/// Every read stays inside the block (select.rs `member_read`), so inside
/// the range.
fn reads_range_in_place(u: &GlesUbo) -> bool {
    u.gpu != 0 && u.gpu.is_multiple_of(4) && u.bytes >= u.size && u.gpu + u64::from(u.size) <= u64::from(u32::MAX)
}

/// The bytes of a block's frame-arena copy: the block's size, at least one
/// 16-byte chunk (a `load` reads one).
fn block_copy_bytes(u: &GlesUbo) -> u32 {
    u.size.max(16).next_multiple_of(16)
}

/// Where the code reads block range `u` from (`SHC_VIV_CONST_UBO_ADDR`,
/// data `k + 1`): the range itself when it holds the whole block
/// ([`reads_range_in_place`]), so no byte of the block is copied on the
/// CPU. Otherwise (a range shorter than the block, no buffer bound, storage
/// with no device address) a frame-arena copy of the block's size: the
/// range's whole dwords, read through its CPU view, then zeros, so a read
/// past the range reads 0 and never leaves the copy. That is the only CPU
/// copy of block bytes, as on the PowerVR
/// (docs/notes/pvr-ubo-memory-load.md §9.2). 0 when the arena is full.
fn block_gpu(f: &mut GcFrame, u: &GlesUbo) -> u64 {
    if reads_range_in_place(u) {
        return u.gpu;
    }
    let bytes = block_copy_bytes(u) as usize;
    let Some((cpu, gpu)) = f.arena_alloc(bytes, 64) else {
        return 0;
    };
    let have = if u.cpu.is_null() { 0 } else { (u.bytes.min(u.size) as usize / 4 * 4).min(bytes) };
    // SAFETY: the arena handed out `bytes` bytes at `cpu`; the GL core's
    // range holds `u.bytes` bytes at `u.cpu`, and `have` is no more.
    unsafe {
        if have != 0 {
            core::ptr::copy_nonoverlapping(u.cpu as *const u8, cpu, have);
        }
        core::ptr::write_bytes(cpu.add(have), 0, bytes - have);
    }
    gpu
}

/// Fill `out[k]` for every block `k` the stage's code reads
/// (`SHC_VIV_CONST_UBO_ADDR` with data `k + 1`) from its range in `ubos`
/// ([`block_gpu`]). `false` when the arena cannot take a copy, or when the
/// draw hands over no range for a block the code reads (the GL core hands
/// one for every block of a stage that declares any, unbound ones too, so
/// this is a draw built without `bind_uniform_blocks`: its block's size is
/// not known, and no copy could hold every read).
fn block_addresses(f: &mut GcFrame, sh: &ShcShader, ubos: &[GlesUbo], out: &mut [u64; GLES_MAX_STAGE_UBOS]) -> bool {
    let contents = sh.viv.const_contents();
    let data = sh.viv.const_data();
    for (c, d) in contents.iter().zip(data) {
        let Some(k) = (*c == crate::shaderc::SHC_VIV_CONST_UBO_ADDR).then(|| (*d as usize).checked_sub(1)).flatten()
        else {
            continue;
        };
        if k >= out.len() || out[k] != 0 {
            continue;
        }
        let Some(u) = ubos.get(k) else {
            glog_once!("yakogl/vivante: a draw hands over no range for uniform block {}; draw refused", k);
            return false;
        };
        out[k] = block_gpu(f, u);
        if out[k] == 0 {
            return false;
        }
    }
    true
}

/// Bytes past a block's last dword that a `load` of its last element may
/// read: a load fetches four dwords whatever the element's width.
const UBO_TAIL: u32 = 16;

/// The stage reads its uniform array from memory: the
/// `SHC_VIV_CONST_UBO_ADDR` slot with data 0.
const UBO_ARRAY: u8 = 1;
/// The stage reads a uniform block: a slot with another data, whose address
/// is its bound range ([`block_addresses`]).
const UBO_BLOCKS: u8 = 2;

/// What `sh`'s constant table says it reads of uniform buffers ([`UBO_ARRAY`],
/// [`UBO_BLOCKS`]); a draw asks through `dedup::ubo_reads`.
fn ubo_uses(sh: &ShcShader) -> u8 {
    let data = sh.viv.const_data();
    sh.viv
        .const_contents()
        .iter()
        .zip(data)
        .filter(|(c, _)| **c == crate::shaderc::SHC_VIV_CONST_UBO_ADDR)
        .fold(0, |uses, (_, d)| uses | if *d == 0 { UBO_ARRAY } else { UBO_BLOCKS })
}

/// Copy a stage's uniform block into the frame arena for `load`, with room
/// for the last element's four-dword fetch; its GPU address, or 0.
fn ubo_copy(f: &mut GcFrame, block: &[u32]) -> u64 {
    let bytes = block.len() * 4;
    let Some((cpu, gpu)) = f.arena_alloc(bytes + UBO_TAIL as usize, 64) else {
        return 0;
    };
    // SAFETY: the arena handed out `bytes + UBO_TAIL` bytes at `cpu`.
    unsafe {
        core::ptr::copy_nonoverlapping(block.as_ptr() as *const u8, cpu, bytes);
        core::ptr::write_bytes(cpu.add(bytes), 0, UBO_TAIL as usize);
    }
    gpu
}

fn attrib_data_type(fmt: u8) -> u8 {
    (match fmt {
        GLES_ATTRIBF_IBYTE | GLES_ATTRIBF_IUBYTE => GC_DATA_TYPE_BYTE_I,
        GLES_ATTRIBF_ISHORT | GLES_ATTRIBF_IUSHORT => GC_DATA_TYPE_SHORT_I,
        GLES_ATTRIBF_BYTE => GC_DATA_TYPE_BYTE,
        GLES_ATTRIBF_UBYTE => GC_DATA_TYPE_UNSIGNED_BYTE,
        GLES_ATTRIBF_SHORT => GC_DATA_TYPE_SHORT,
        GLES_ATTRIBF_USHORT => GC_DATA_TYPE_UNSIGNED_SHORT,
        GLES_ATTRIBF_FIXED => GC_DATA_TYPE_FIXED,
        _ => GC_DATA_TYPE_FLOAT,
    }) as u8
}

/// A pure-integer element type ([`GC_DATA_TYPE_BYTE_I`], [`GC_DATA_TYPE_SHORT_I`]).
fn attrib_type_is_integer(type_: u8) -> bool {
    matches!(type_ as u32, GC_DATA_TYPE_BYTE_I | GC_DATA_TYPE_SHORT_I)
}

/// The element's GC_NORMALIZE_* field. A glVertexAttribIPointer byte/short
/// array is widened to a 32-bit integer, sign-extended for the signed types
/// and zero-extended for the unsigned ones (Mesa 26.2.1
/// etnaviv_translate.h:406-414: SIGN_EXTEND for pure sint, OFF for uint).
fn attrib_normalize_of(a: &GlesAttrib) -> u8 {
    (match a.format {
        GLES_ATTRIBF_IBYTE | GLES_ATTRIBF_ISHORT => GC_NORMALIZE_SIGN_EXTEND,
        GLES_ATTRIBF_IUBYTE | GLES_ATTRIBF_IUSHORT => GC_NORMALIZE_OFF,
        _ if a.normalized != 0 => GC_NORMALIZE_SIGN_EXTEND,
        _ => GC_NORMALIZE_OFF,
    }) as u8
}

fn attrib_bytes(fmt: u8) -> u8 {
    match fmt {
        GLES_ATTRIBF_BYTE | GLES_ATTRIBF_UBYTE | GLES_ATTRIBF_IBYTE | GLES_ATTRIBF_IUBYTE => 1,
        GLES_ATTRIBF_SHORT | GLES_ATTRIBF_USHORT | GLES_ATTRIBF_ISHORT | GLES_ATTRIBF_IUSHORT => 2,
        _ => 4,
    }
}

/// The widest vertex a shared stream may have: the stream's stride, an
/// element's START and a run's END are 8-bit fields (regs.rs
/// `vertex_stream_stride`, `attrib_start`, `attrib_end`; Mesa 26.2.1
/// etnaviv_state.c:742 asserts `end_offset - start_offset < 256`).
const GC_SHARED_STRIDE_MAX: u32 = 255;

/// One vertex stream of a draw.
#[derive(Clone, Copy)]
enum StreamPlan {
    /// Staged arrays of `rows` packed rows each, of one divisor, interleaved
    /// into one per-draw copy in the order they joined; `stride` is the sum
    /// of their element sizes.
    Staged { rows: u32, stride: u32, divisor: u32 },
    /// Arrays of the buffer object at `buffer`, of one stride and one
    /// divisor, fetched where they are. `lo` and `hi` are the lowest and the
    /// highest byte offset of an array in the buffer, `end` the highest end
    /// of a first element; the stream's base is `lo`.
    Buffer { buffer: u64, lo: u32, hi: u32, end: u32, stride: u32, divisor: u32 },
    /// Attribute `attrib` alone: a disabled array's constant (stride 0), or
    /// an array whose stride a shared stream cannot have.
    Alone { attrib: usize },
}

impl StreamPlan {
    /// Take the array at byte `off` of `buffer`, its elements `size` bytes,
    /// into this stream if it is one of that buffer, stride and divisor and
    /// stays within a stream's limits. What the GPU reads does not change:
    /// base + START is the array's own address, as in a stream of its own.
    ///
    /// The arrays must be interleaved (less than one stride apart), every
    /// START and END must fit its field, and the distance must be whole
    /// dwords: START is then a multiple of 4, as Mesa always gives it
    /// (etnaviv_screen.c:235, `PIPE_VERTEX_INPUT_ALIGNMENT_4BYTE`), and the
    /// base is aligned as each array's own address is.
    fn join_buffer(&mut self, array: (u64, u32, u32), off: u32, size: u32) -> bool {
        let StreamPlan::Buffer { buffer, lo, hi, end, stride, divisor } = self else {
            return false;
        };
        let (l, h, e) = ((*lo).min(off), (*hi).max(off), (*end).max(off + size));
        let fits = (*buffer, *stride, *divisor) == array
            && h - l < *stride
            && e - l <= GC_SHARED_STRIDE_MAX
            && off.abs_diff(*lo).is_multiple_of(4);
        if fits {
            (*lo, *hi, *end) = (l, h, e);
        }
        fits
    }
}

/// Copy `rows` packed elements of `size` bytes from `src` to every `row`
/// bytes from `dst`. An element of one to four dwords, both ends dword
/// aligned, moves as dwords: a `memcpy` of so few bytes goes byte by byte on
/// the boards (compiler_builtins below 16 bytes), and `dst` is uncached.
///
/// # Safety
/// `src` holds `rows * size` bytes, `dst` `(rows - 1) * row + size`, and the
/// two do not overlap.
unsafe fn copy_elements(src: *const u8, size: usize, dst: *mut u8, row: usize, rows: usize) {
    /// The elements as `[u32; N]`: a fixed size the compiler moves inline.
    ///
    /// # Safety
    /// As `copy_elements`, with `size` 4 * N and everything dword aligned.
    unsafe fn dwords<const N: usize>(src: *const u8, dst: *mut u8, row: usize, rows: usize) {
        let src = src as *const [u32; N];
        for r in 0..rows {
            // SAFETY: the caller's contract.
            unsafe { (dst.add(r * row) as *mut [u32; N]).write(src.add(r).read()) };
        }
    }
    let aligned = (src as usize | dst as usize | row | size).is_multiple_of(4);
    // SAFETY: the caller's contract, passed on.
    unsafe {
        match size {
            _ if size == row => core::ptr::copy_nonoverlapping(src, dst, rows * size),
            4 if aligned => dwords::<1>(src, dst, row, rows),
            8 if aligned => dwords::<2>(src, dst, row, rows),
            12 if aligned => dwords::<3>(src, dst, row, rows),
            16 if aligned => dwords::<4>(src, dst, row, rows),
            _ => {
                for r in 0..rows {
                    core::ptr::copy_nonoverlapping(src.add(r * size), dst.add(r * row), size);
                }
            }
        }
    }
}

/// The vertex streams of a draw. The staged arrays (`GlesAttrib::cpu`: the
/// GL core's packed float copies of client arrays and of converted buffer
/// arrays) of one divisor and one row count share one stream, interleaved
/// again into one per-draw copy, each element at its offset in the vertex.
/// The arrays interleaved in one buffer object share one stream over that
/// buffer ([`StreamPlan::join_buffer`]); every other attribute has a stream
/// of its own. One shared stream is what Mesa binds, and its command stream is
/// shorter than that of one stream an array (STM32MP257F-DK,
/// tools/cts/log/2027-01-02-mp2-glmark2-c5ed0118-stream-merge).
///
/// The GL core stages each client array in a scratch of its own (gl/draw.rs),
/// so the application's interleaving is gone by the time the arrays reach
/// here. Mesa's GL front end merges interleaved client arrays that share a
/// stride and a divisor into one binding (Mesa 26.2.1
/// src/mesa/main/arrayobj.c:673-740), and etnaviv programs one stream per
/// binding, START the element's offset, END measured from the start of its
/// run of consecutive elements and NONCONSECUTIVE on the last element of each
/// run (etnaviv_state.c:724-772). The interleaved copy gives the stream and
/// element words Mesa gives for dEQP's interleaved client arrays. Until
/// 2026-12 every staged array had a stream of its own, and a GC7000UL
/// triangle draw of ten of them hung the GPU (gc-vs-outputs-14,
/// docs/notes/imx8mp-draw-state.md "Vertex streams").
fn build_vertex_input(f: &mut GcFrame, d: &mut GcDraw, gl: &GlesDraw) -> i32 {
    let n = (gl.num_attribs as usize).min(GC_MAX_VERTEX_ELEMENTS);
    let mut plans = [StreamPlan::Alone { attrib: 0 }; GC_MAX_VERTEX_ELEMENTS];
    let mut ns = 0usize;
    /* per attribute: its stream, and its byte offset in the stream's vertex
     * (in the buffer, for a StreamPlan::Buffer, whose `lo` may still move) */
    let mut at = [(0usize, 0u32); GC_MAX_VERTEX_ELEMENTS];
    let elem_size = |a: &GlesAttrib| u32::from(a.components) * u32::from(attrib_bytes(a.format));
    /* the array's divisor (GlesAttrib: 0 means 1), 0 per vertex */
    let divisor_of = |a: &GlesAttrib| if a.per_instance != 0 { u32::from(a.divisor.max(1)) } else { 0 };

    for (i, a) in gl.attribs[..n].iter().enumerate() {
        let size = elem_size(a);
        let divisor = divisor_of(a);
        /* a packed copy, one element a row; a constant (stride 0) is not */
        let packed = !a.cpu.is_null() && size != 0 && a.stride == size && a.cpu_bytes % size == 0;
        let rows = if packed { a.cpu_bytes / size } else { 0 };
        if a.cpu.is_null() && (1..=GC_SHARED_STRIDE_MAX).contains(&a.stride) {
            let array = (a.buffer_gpu, a.stride, divisor);
            let s = plans[..ns].iter_mut().position(|p| p.join_buffer(array, a.offset, size)).unwrap_or_else(|| {
                let (lo, end) = (a.offset, a.offset + size);
                plans[ns] = StreamPlan::Buffer { buffer: a.buffer_gpu, lo, hi: lo, end, stride: a.stride, divisor };
                ns += 1;
                ns - 1
            });
            at[i] = (s, a.offset);
            continue;
        }
        let joined = (rows != 0)
            .then(|| {
                plans[..ns].iter_mut().enumerate().find_map(|(s, p)| match p {
                    StreamPlan::Staged { rows: r, stride, divisor: dv }
                        if *r == rows && *dv == divisor && *stride + size <= GC_SHARED_STRIDE_MAX =>
                    {
                        let off = *stride;
                        *stride += size;
                        Some((s, off))
                    }
                    _ => None,
                })
            })
            .flatten();
        at[i] = joined.unwrap_or_else(|| {
            plans[ns] = if rows != 0 && size <= GC_SHARED_STRIDE_MAX {
                StreamPlan::Staged { rows, stride: size, divisor }
            } else {
                StreamPlan::Alone { attrib: i }
            };
            ns += 1;
            (ns - 1, 0)
        });
    }

    for (s, p) in plans[..ns].iter().enumerate() {
        d.streams[s] = match *p {
            StreamPlan::Alone { attrib } => {
                let a = &gl.attribs[attrib];
                let gpu = if a.cpu.is_null() || a.cpu_bytes == 0 {
                    a.buffer_gpu + u64::from(a.offset)
                } else {
                    // SAFETY: the GL core's staging holds `cpu_bytes` bytes at `cpu`.
                    match unsafe { f.snapshot(a.cpu, a.cpu_bytes) } {
                        0 => return -1,
                        base => base,
                    }
                };
                GcStream { gpu, stride: a.stride, divisor: divisor_of(a) }
            }
            StreamPlan::Buffer { buffer, lo, stride, divisor, .. } => {
                GcStream { gpu: buffer + u64::from(lo), stride, divisor }
            }
            StreamPlan::Staged { rows, stride, divisor } => {
                let (rows, row) = (rows as usize, stride as usize);
                let Some((dst, gpu)) = f.arena_alloc(rows * row, 64) else {
                    return -1;
                };
                for (a, &(_, off)) in gl.attribs[..n].iter().zip(&at[..n]).filter(|(_, &(st, _))| st == s) {
                    // SAFETY: the staging holds `rows * size` bytes at `cpu`
                    // (rows is cpu_bytes / size); the arena block holds
                    // `rows * row`, and `off + size <= row`.
                    unsafe { copy_elements(a.cpu as *const u8, a.stride as usize, dst.add(off as usize), row, rows) };
                }
                GcStream { gpu, stride, divisor }
            }
        };
    }

    /* START is the element's offset in the vertex; END is measured from the
     * start of the run of consecutive elements it is in, and NONCONSECUTIVE
     * marks a run's last element (etnaviv_state.c:736-772). A stream of one
     * attribute is START 0, END its size, NONCONSECUTIVE. */
    let mut run_start = None;
    for (i, a) in gl.attribs[..n].iter().enumerate() {
        let (s, start) = at[i];
        let base = if let StreamPlan::Buffer { lo, .. } = plans[s] { lo } else { 0 };
        let first = *run_start.get_or_insert(start);
        let end = start + elem_size(a);
        let follows = i + 1 < n && at[i + 1] == (s, end);
        d.elems[i] = GcElem {
            stream: s as u8,
            type_: attrib_data_type(a.format),
            components: a.components,
            normalize: attrib_normalize_of(a),
            start: (start - base) as u8,
            end: (end - first) as u8,
            nonconsecutive: !follows,
            vs_reg: a.vi_reg,
        };
        if !follows {
            run_start = None;
        }
    }
    d.num_elems = n as u8;
    d.num_streams = ns as u8;

    /* A vertex shader that reads no attribute (or only gl_VertexID): there is
     * no way to disable every element on the hardware, so Mesa plugs in a
     * dummy RGBA8 UNORM element on a buffer of stride 0 (Mesa 26.2.1
     * etnaviv_state.c:710-720, :615-620) and sends it to the first register
     * past the shader's temporaries (etnaviv_shader.c:357-376). The input and
     * temporary counts follow from the element (shader.rs). */
    if n == 0 {
        let Some((dst, gpu)) = f.arena_alloc(4, 64) else {
            return -1;
        };
        // SAFETY: the arena block holds four bytes.
        unsafe { dst.write_bytes(0, 4) };
        d.streams[0] = GcStream { gpu, stride: 0, divisor: 0 };
        d.elems[0] = GcElem {
            stream: 0,
            type_: GC_DATA_TYPE_UNSIGNED_BYTE as u8,
            components: 4,
            normalize: GC_NORMALIZE_SIGN_EXTEND as u8, /* every UNORM format, as attrib_normalize_of */
            start: 0,
            end: 4,
            nonconsecutive: true,
            vs_reg: d.vs.temps as u8,
        };
        d.num_elems = 1;
        d.num_streams = 1;
    }
    0
}

/// The uniform blocks of one draw. The constant registers are written as
/// command-stream words, not read from memory, so each stage's block is copied
/// to the CPU first (the C keeps the same two arrays as function statics).
static UNIFORM_BLOCKS: Global<[[u32; GC_MAX_UNIFORM_DWORDS]; 2]> = Global::zeroed();

/// Copy one stage's uniform block out of the draw. `vertex` picks the buffer.
/// A block larger than the constant registers is not copied: the block is
/// read where the GL core keeps it. The constant file takes only the dwords
/// the shader's slots name, and a default row past them is a `load` from the
/// array's copy in memory (`ubo_copy`, select.rs `block_read`), so the whole
/// array has to be reachable. (A uniform block member is not in this array:
/// it is read from its bound range, `block_addresses`.) `None` only for a block that is that large and
/// has no CPU mapping or is not dword aligned, which `gc_draw` refuses.
///
/// # Safety
/// `cpu` must be null or hold `dwords` dwords, which stay valid until the end
/// of the draw.
unsafe fn take_uniforms(cpu: *const c_void, dwords: u16, vertex: bool) -> Option<&'static [u32]> {
    let n = dwords as usize;
    if n > GC_MAX_UNIFORM_DWORDS {
        if cpu.is_null() || !(cpu as *const u32).is_aligned() {
            glog_once!(
                "yakogl/vivante: {} uniform block of {} dwords has no aligned CPU mapping; draw refused",
                if vertex { "vertex" } else { "fragment" },
                n
            );
            return None;
        }
        // SAFETY: the caller's contract; the block is only read.
        return Some(unsafe { core::slice::from_raw_parts(cpu as *const u32, n) });
    }
    // SAFETY: single-threaded by contract; the two blocks are used only
    // between here and the end of the draw that asked for them.
    let blocks = unsafe { UNIFORM_BLOCKS.get() };
    let block = &mut blocks[usize::from(!vertex)];

    if cpu.is_null() {
        /* the constant registers are command-stream words, so the block has
         * to be readable by the CPU */
        block[..n].fill(0);
        glog_once!("yakogl/vivante: {} uniforms have no CPU mapping", if vertex { "vertex" } else { "fragment" });
    } else {
        // SAFETY: the caller's contract.
        unsafe { core::ptr::copy_nonoverlapping(cpu as *const u32, block.as_mut_ptr(), n) };
    }
    Some(&block[..n])
}

/// # Safety
/// `draw` is null or points at one resolved draw the GL core owns.
pub unsafe extern "C" fn gc_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the caller's contract, passed on.
    let rc = unsafe { draw_one(draw) };
    if rc != 0 && g().inited {
        /* every early return of the draw comes through here */
        // SAFETY: as above.
        if let Some(gl) = unsafe { draw.as_ref() } {
            oq_draw_refused(gl, rc);
        }
        /* Never silent: every refused draw is counted (`gc_refused_draws`),
         * and the first of each return code is logged. dEQP texture.vertex
         * drew nothing for a whole group with no line anywhere (the frame
         * arena, 2085847f). */
        let g = g();
        g.refused = g.refused.wrapping_add(1);
        if !g.refused_logged[..g.refused_nlogged].contains(&rc) {
            if g.refused_nlogged < g.refused_logged.len() {
                g.refused_logged[g.refused_nlogged] = rc;
                g.refused_nlogged += 1;
            }
            glog!("yakogl/vivante: draw refused ({rc}); {} refused since init", g.refused);
        }
    }
    rc
}

/// Draws the backend refused since init, every one (the V3D's
/// `v3d_refused_draws`); a run that reads non-zero here dropped geometry.
#[no_mangle]
pub extern "C" fn gc_refused_draws() -> u32 {
    g().refused
}

/// [`gc_draw`]'s body; the mipmap quad's draws come in here too
/// (mipmap.rs), uncounted by `gc_draw`'s refusal log.
///
/// # Safety
/// As for [`gc_draw`].
pub(super) unsafe fn draw_one(draw: *const GlesDraw) -> i32 {
    // SAFETY: the caller's contract.
    let Some(gl) = (unsafe { draw.as_ref() }) else {
        return -1;
    };
    if !g().inited {
        return -1;
    }
    /* a colour clear of one R8 or RG8 texture held as RGBA8888 writes 0 in
     * the green and blue it lacks (`narrow_rt`): the clear quad and the
     * resolve engine's fill both take the value from here */
    let narrowed = super::narrow_rt::clear_value(gl);
    let gl = narrowed.as_ref().unwrap_or(gl);
    let depth_only = ms_unwritten_target_out(gl);
    let gl = depth_only.as_ref().unwrap_or(gl);
    /* a level of an owned layout is rendered TILED in place (`owned_rt`,
     * [`owned_takes`]); what that cannot serve is refused by name, never
     * drawn as linear rows over the tiles */
    g().owned_rt = 0;
    if let Some(why) = owned_target_refusal(gl) {
        glog_once!("yakogl/vivante: draw refused: {}", why);
        return -crate::util::ENOTSUP;
    }
    if let Some(why) = ext_target_refusal(gl) {
        glog_once!("yakogl/vivante: draw refused: {}", why);
        return -crate::util::ENOTSUP;
    }
    if let Some(why) = ms_in_place_refusal(gl) {
        glog_once!("yakogl/vivante: draw refused: {}", why);
        return -crate::util::ENOTSUP;
    }
    if let Some(why) = ms_surface_refusal(gl) {
        glog_once!("yakogl/vivante: draw refused: {}", why);
        return -crate::util::ENOTSUP;
    }
    if owned_one(gl) {
        g().owned_rt = gl.target_gpu;
    }
    /* each part below is a step of draw_steps.rs */
    let mut clock = Timer::start();
    /* one instance of an instanced draw the GL core draws instance by
     * instance: the FE starts the instance ID at 0 for every draw, so a
     * program that reads gl_InstanceID is refused (counted by gc_draw). The
     * online compiler names such programs in vs_instance_id_reg1
     * (shaderc/online/abi.rs, docs/notes/instanceid-per-draw.md V0); before
     * that it left the field 0 and these draws went through with
     * gl_InstanceID reading 0 in every instance. */
    if gl.instance_id != 0 && !gl.vs.is_null() && unsafe { (*gl.vs).vs_instance_id_reg1 } != 0 {
        glog_once!("yakogl/vivante: draw refused: an instance drawn on its own (a divisor past 0xffff) whose program reads gl_InstanceID");
        return -crate::util::EINVAL;
    }
    let hw = hw_target_list(gl);
    let n = hw.n;
    /* An integer surface this back end does not draw
     * ([`GC_INTEGER_RT_FORMATS`]); the GL core refuses it by name before it
     * gets here (`backend::rt_format_drawable`), and this is the back end's
     * own word. A 128-bit one (RGBA32I/UI) is the two planes of an owned
     * level, alone or beside other owned levels ([`owned_mrt`]). A 64-bit
     * integer target ([`GC_INT_RT_64BPP`]) beside another draw buffer,
     * 64-bit or narrower (RG32I + R8I + RGB8), is drawn when every target
     * of the draw is an owned level ([`owned_mrt`]). What that cannot serve
     * stays refused: a draw bottom-up with a negative stride or through the
     * 4x scratch of a multisampled framebuffer. */
    let multi_wide = n > 1 && owned_mrt(gl).is_some();
    if hw.list().iter().any(|&HwTarget { slot: s, .. }| {
        let (gpu, f) = if s == 0 {
            (gl.target_gpu, gl.target_format)
        } else {
            (gl.targets[s as usize].gpu, gl.targets[s as usize].format)
        };
        if gpu == 0 || !gles_surf_is_integer(f) {
            return false;
        }
        let bit = 1u32 << (f - GLES_SURF_INT_FIRST);
        GC_INTEGER_RT_FORMATS & bit == 0
            || (n > 1 && !multi_wide && GC_INT_RT_64BPP & bit != 0)
            || (!multi_wide && !owned_target(gl) && GC_INT_RT_PLANES & bit != 0)
    }) {
        return -crate::util::ENOTSUP;
    }
    /* A colour target of 64 bits a pixel or more in linear storage (an
     * RGBA16F, RGBA16I/UI, RG32I/UI or RGBA32I/UI surface the back end does
     * not own): the PE writes 64-bit pixels into a LINEAR surface at the
     * wrong places (gl_test case 44: it moves 16-byte pixel pairs inside a
     * row), and Mesa never renders one (its render targets are tiled).
     * The GL core allocates every such texture and renderbuffer as an owned
     * TILED level (`hooks::owned_layout`), so only a back end's own caller
     * gets here; refused by name instead of storing garbage. */
    if hw.list().iter().any(|&HwTarget { slot: s, .. }| {
        let (gpu, f) = if s == 0 {
            (gl.target_gpu, gl.target_format)
        } else {
            (gl.targets[s as usize].gpu, gl.targets[s as usize].format)
        };
        gpu != 0 && !slot_owned(gl, s) && gles_surf_bytes_per_pixel(f) >= 8
    }) {
        glog_once!("yakogl/vivante: draw refused: a colour target of 64 bits a pixel or more in linear storage (the pixel engine misplaces such pixels in a LINEAR surface)");
        return -crate::util::ENOTSUP;
    }
    let ms = ms_scale(gl);
    if fbo_draw(gl) && ms == 1 {
        if let Some(why) = super::msaa_fbo::unsupported(gl, n) {
            glog_once!("yakogl/vivante: a 4x framebuffer object drawn single-sampled: {}", why);
        }
    } else if msaa_on() && gl.samples > 1 && ms == 1 {
        glog_once!(
            "yakogl/vivante: a {}x{} target is not a resolve size (width a multiple of 16, height of 4); drawing single-sampled",
            gl.target_w,
            gl.target_h
        );
    }
    /* The depth/stencil surface this draw tests and writes is its GL
     * object's own image, in place ([`owned_depth`]): a texture level, a
     * renderbuffer, a window's or a lent surface's depth. The back end has
     * no surface of its own to give a draw, as Mesa's etnaviv has none: its
     * zsbuf is the `etna_surface` of the resource. */
    let in_place = owned_depth(gl);
    if gl.depth_owned_gpu != 0 && in_place.is_none() {
        g().owned_rt = 0;
        return -crate::util::ENOTSUP; /* `owned_depth` named the shape */
    }
    clock.lap(Step::BackRest);
    if let Some(surface) = in_place {
        surface.make_current();
    } else if no_depth(gl) {
        /* no depth or stencil image: no surface ([`no_depth`]) */
        let g = g();
        g.depth = OsalGpuMem::ZERO;
        (g.depth_stride, g.depth_w, g.depth_h, g.depth_surface_off) = (0, 0, 0, 0);
        g.depth_layout = Layout::Linear;
    } else {
        /* a depth or stencil object with no storage of its own: every GL
         * image has it (gl/framebuffer.rs), so only a back end's own caller
         * gets here */
        glog_once!(
            "yakogl/vivante: draw refused: a depth or stencil attachment without owned storage (depth id {:#x}, stencil id {:#x})",
            gl.depth_id,
            gl.stencil_id
        );
        g().owned_rt = 0;
        return -crate::util::ENOTSUP;
    }
    clock.lap(Step::BackDs);
    if gl.target_gpu == 0 && ensure_no_colour_surface() != 0 {
        return -ENOMEM;
    }

    clock.lap(Step::BackRest);
    clock.lap(Step::BackTextures);

    /* A stream with no room left, an arena that cannot take this draw's
     * copies, or a draw that leaves a multisampled target ends the frame.
     * Any other target change continues the stream behind the flushes and
     * the stall a kick boundary made (docs/notes/gc-kick-continue.md C1). */
    let need = staging_need(gl);
    /* A draw whose copies are larger than the arena starts a frame of its
     * own with memory of its own for them (`ensure_extra`), instead of being
     * refused: dEQP texture.vertex.2d draws 127x127 quads, four vertices
     * each, from client arrays -- 1,225,804 bytes -- and every one of its 45
     * cases came back black on the i.MX8MP because the draw was refused with
     * GL_OUT_OF_MEMORY (gl_test 129's grid pass, check 12, ed71ce69). */
    let big = need > GC_ARENA_BYTES;
    {
        let g = g();
        let full = big || g.frames[g.cur].arena_used as usize + need > GC_ARENA_BYTES;
        let w = &g.frames[g.cur].w;
        let retarget = gl.target_gpu != g.target_gpu;
        /* the 4x scratch is resolved at the end of the stream only (D2): a
         * draw to another target ends it, and so does a single-sampled draw
         * to the same one (more draw buffers), which writes the storage the
         * resolve would then copy the older samples over */
        let leaves_4x = g.ms_dest_gpu != 0 && (retarget || !ms_via_scratch(gl));
        /* ...and so does a draw after 4x draws without a scratch
         * ([`ms_no_scratch`]) that is not one itself: a single-sampled draw
         * does not write PS_MSAA_CONFIG ([`emit_msaa_state`]) */
        let leaves_4x = leaves_4x || g.ms_depth_open && !ms_no_scratch(gl);
        /* the stream leaves a 4x surface it drew into ([`MsSurface`]: other
         * samples, or other rows for the same ones). Its rows are averaged
         * here, in the stream; a surface resolved through the padded
         * temporary ends the kick, since the CPU copies its rectangle after
         * the fence ([`finish_pad_copy`]) */
        let leaves_surface = g.ms_surf_owed.is_some_and(|o| !ms_surface(gl) || o != ms_surface_of(gl));
        let leaves_pad = leaves_surface && g.ms_surf_owed.is_some_and(|o| !o.direct());
        /* ...and so does leaving the render resource of an image the
         * resolve engine cannot write. A draw that loads such an image
         * starts a kick: the CPU reads the rows first, which the open
         * stream may still write ([`ext_load`]) */
        let image_pad = g.ext_owed.is_some_and(|o| !o.direct() && ext_target(gl) != Some(o))
            || ext_enters_loaded(gl).is_some_and(|t| !t.direct());
        /* a change continues the stream only with room for the boundary:
         * the draw's own overflow is handled below */
        let room = w.used + TARGET_BOUNDARY_WORDS <= w.cap;
        if g.recording && (leaves_4x || leaves_pad || image_pad || retarget && !room || w.overflow || full) {
            submit_counted("submit before a draw");
        } else if g.recording && (retarget || leaves_surface) {
            /* the stream leaves a render resource: its image's rows first,
             * which this draw may sample ([`ext_settle`]); and a 4x
             * surface's rows (no copy is left: the resolve wrote them) */
            let _ = ext_settle();
            let _ = ms_surface_settle();
            if retarget {
                let g = self::g();
                /* the same stream, behind the flushes a kick's end and start
                 * would have made; the state groups stay known (the PE's key
                 * holds the target, so its words are written again) */
                emit_target_boundary(&mut g.frames[g.cur].w);
            }
        }
    }
    if !g().recording && frame_open(gl.target_gpu, gl.target_w, gl.target_h) != 0 {
        return -1;
    }
    {
        let g = g();
        g.target_gpu = gl.target_gpu;
        g.target_w = gl.target_w;
        g.target_h = gl.target_h;
        g.ms_depth_open = ms_no_scratch(gl);
    }
    if big && ensure_extra(need) != 0 {
        return -ENOMEM;
    }
    clock.lap(Step::BackFrame);
    /* The multisampled destination is set after the frame decision: a
     * kick that ended because this draw left a 4x target has resolved into
     * that target's own storage, not into this draw's (C3). The submits
     * before the decision (`prepare`'s finish) also resolve the destination
     * before this one. */
    /* A 4x framebuffer object renders into its own scratch (msaa_fbo.rs);
     * the first of its draws in this job starts from the samples kept, from
     * its whole clear, or from the resolved storage drawn into every sample
     * (`reload`, recorded before the draw). */
    let began_4x = ms_via_scratch(gl) && g().ms_dest_gpu != gl.target_gpu;
    let mut reload = None;
    let reload_scale = msaa_hw::gc::reload_scale(gl.target_w, gl.target_h).unwrap_or([0.0; 2]);
    if ms_via_scratch(gl) {
        let bpp = gles_surf_bytes_per_pixel(gl.target_format);
        let scratch = if fbo_draw(gl) {
            let kept = super::msaa_fbo::slot(gl, GC_HEAP_DATA);
            if kept.is_none() {
                glog_once!(
                    "yakogl/vivante: no memory to keep the samples of a {}x{} 4x target; this job's are its own",
                    gl.target_w,
                    gl.target_h
                );
            }
            let load = msaa_hw::gc::sample_load(kept.map(|k| k.1), clears_whole_colour(gl));
            if began_4x && load == msaa_hw::gc::SampleLoad::Broadcast {
                match reload_draw(gl, &reload_scale) {
                    Some(r) => reload = Some(r),
                    None => {
                        glog_once!(
                            "yakogl/vivante: a 4x target's samples cannot be reloaded (no program); draw refused"
                        );
                        return -crate::util::ENOTSUP;
                    }
                }
            }
            match kept {
                Some((gpu, _)) => gpu,
                None if ensure_msaa(gl.target_w, gl.target_h, bpp) == 0 => g().msaa.gpu,
                None => return -ENOMEM,
            }
        } else {
            if ensure_msaa(gl.target_w, gl.target_h, bpp) != 0 {
                return -ENOMEM;
            }
            g().msaa.gpu
        };
        /* a size that is not the RS's alignment resolves into the padded
         * temporary, and the submit copies its rectangle out (`emit_resolve`) */
        let owned = owned_target(gl);
        if fbo_draw(gl)
            && super::msaa_fbo::needs_pad(gl)
            && ensure_ms_pad(msaa_hw::gc::resolve_pad_bytes(gl.target_w, gl.target_h, bpp)) != 0
        {
            return -ENOMEM;
        }
        let g = g();
        g.ms_dest_cpu = gl.target_cpu as usize;
        g.ms_dest_gpu = gl.target_gpu;
        g.ms_dest_w = gl.target_w;
        g.ms_dest_h = gl.target_h;
        g.ms_dest_bpp = bpp;
        g.ms_dest_surf = gl.target_format;
        g.ms_dest_stride = if owned { owned_stride(gl) } else { crate::backend::draw_pitch(gl) * bpp };
        g.ms_dest_scratch = scratch;
        g.ms_dest_owned = owned;
    } else if ms_surface(gl) {
        /* rows the resolve engine cannot write take the padded temporary:
         * made here, after the frame decision, which ended the kick of any
         * surface that used it before ([`MsSurface`]) */
        let t = ms_surface_of(gl);
        if !t.direct() {
            if ensure_ms_pad(t.pad_bytes()) != 0 {
                return -ENOMEM;
            }
            if t.resolve(&g().ms_pad).is_none() {
                glog_once!(
                    "yakogl/vivante: draw refused: a 4x surface the resolve engine cannot average into its temporary"
                );
                return -crate::util::ENOTSUP;
            }
        }
    } else if !ms_in_place(gl) {
        /* written without its samples: what a 4x target kept of them no
         * longer matches its storage (msaa_fbo.rs). A target drawn in its
         * own samples has nothing there: no slot, reload or pad */
        for t in hw.list() {
            let gpu = if t.slot == 0 { gl.target_gpu } else { gl.targets[t.slot as usize].gpu };
            super::msaa_fbo::touched(gpu);
        }
    }

    /* an image the resolve engine cannot copy takes the same temporary,
     * made after the frame decision as a 4x surface's is ([`ExtTarget`]) */
    if let Some(t) = ext_target(gl).filter(|t| !t.direct()) {
        if ensure_ms_pad(t.pad_bytes()) != 0 {
            return -ENOMEM;
        }
        let pad = &g().ms_pad;
        if pad.cpu.is_null() || pad.gpu > u64::from(u32::MAX) {
            glog_once!("yakogl/vivante: draw refused: no temporary for a linear image the resolve engine cannot copy");
            return -crate::util::ENOTSUP;
        }
    }

    /* The stream has no room check before a draw, and a draw's size is not
     * known until it is written (its state, uniforms and descriptors), so a
     * draw that runs out of room is rolled back and recorded again at the
     * start of a new frame. Before this the writer only noted the overflow:
     * the draw was lost, its last LOAD_STATE could end without its payload
     * right before the kick's tail, and nothing counted it. dEQP
     * color_clear.long_masked_rgba (100 to 500 masked, scissored clears in
     * one frame) is the shape that reaches it. */
    /* the reload of a 4x target's samples first (`reload` above) */
    let record_ms = |clock: &mut Timer| {
        // SAFETY: `reload` is a draw of the backend's own quad and program
        // into this draw's target; its array and block outlive the call.
        let rc = reload.as_ref().map_or(0, |r| unsafe { record(r, clock) });
        if rc != 0 {
            rc
        } else {
            // SAFETY: the caller's contract, passed on.
            unsafe { record(gl, clock) }
        }
    };
    let mark = Mark::take();
    if ext_begin(gl) != 0 {
        return -1;
    }
    ms_surface_begin(gl);
    /* the resolve that ends a scratch's stream has its room from here on */
    ms_resolve_reserve();
    let mut rc = record_ms(&mut clock);
    if g().frames[g().cur].w.overflow {
        mark.restore();
        /* a 4x target this draw began holds nothing of this job yet: the
         * submit does not resolve its scratch over the storage the reload
         * reads (restore_ms_dest below sets it again) */
        if began_4x {
            g().ms_dest_gpu = 0;
        }
        submit_counted("submit of a full stream");
        if frame_open(gl.target_gpu, gl.target_w, gl.target_h) != 0 {
            return -1;
        }
        if big && ensure_extra(need) != 0 {
            return -ENOMEM;
        }
        clock.lap(Step::BackFrame);
        mark.restore_ms_dest();
        let again = Mark::take();
        if ext_begin(gl) != 0 {
            return -1;
        }
        ms_surface_begin(gl);
        /* the resolve that ends a scratch's stream has its room from here on */
        ms_resolve_reserve();
        rc = record_ms(&mut clock);
        if g().frames[g().cur].w.overflow {
            again.restore();
            glog_once!("yakogl/vivante: a draw does not fit an empty command buffer ({} words)", GC_CMD_WORDS);
            return -ENOMEM;
        }
    }
    if rc == 0 {
        #[cfg(feature = "test-knobs")]
        super::kick_log::drawn(gl);
    }
    clock.lap(Step::BackRest);
    rc
}

/// The GL core says the depth/stencil contents of object `id` are gone
/// (`YakoglBackend::attachment_gone`). The image is the object's own, so
/// there is nothing of depth or stencil to forget here; what a 4x colour
/// attachment kept of its samples goes (msaa_fbo.rs).
pub extern "C" fn gc_attachment_gone(id: u32) {
    if !g().inited || id == 0 {
        return;
    }
    /* a 4x colour attachment's kept samples */
    super::msaa_fbo::gone(id);
}

/// The open frame's `extra` block holds at least `need` bytes: a draw's copies
/// that the arena cannot take (see `draw_one`). The frame's fence has
/// completed (frame_open waited for it), so an older block is no longer read
/// and can be replaced. -ENOMEM, logged, when the pool has no such block.
fn ensure_extra(need: usize) -> i32 {
    let g = g();
    let f = &mut g.frames[g.cur];
    /* `need` already rounds each copy to its 64-byte start and has room to
     * spare (`staging_need`) */
    let want = need;
    if f.extra.size >= want {
        return 0;
    }
    if !f.extra.impl_.is_null() {
        osal::gpu_free(&mut f.extra);
    }
    f.extra_used = 0;
    if osal::gpu_alloc(GC_HEAP_COMMAND, want, OSAL_MEM_DATA, &mut f.extra) != 0 {
        f.extra = OsalGpuMem::ZERO;
        glog_once!("vivante: no {want} bytes for a draw's client arrays and indices; the draw is refused");
        return -ENOMEM;
    }
    0
}

/// Where the frame being recorded stood before a draw, and the backend state
/// a draw changes as it records: enough to take a draw back out of the frame.
struct Mark {
    cur: usize,
    used: u32,
    arena_used: u32,
    extra_used: u32,
    component_use_marked: bool,
    ms_dest: (u64, u32, u32, u32, u32, u8, u64, bool),
    /// The occlusion counter's state and the stream's capacity (the armed
    /// counter keeps room for its suspend): a draw taken back leaves the
    /// counter as it found it.
    oq: GcOq,
    cap: u32,
    /// The copy back the stream owed before the draw ([`ext_begin`]).
    ext_owed: Option<ExtTarget>,
    /// The 4x surface resolve it owed ([`ms_surface_begin`]).
    ms_surf_owed: Option<MsSurface>,
    /// Whether the scratch's resolve had its room ([`ms_resolve_reserve`]);
    /// the room itself is in `cap`.
    ms_room: bool,
}

impl Mark {
    fn take() -> Mark {
        let g = g();
        let f = &g.frames[g.cur];
        Mark {
            cur: g.cur,
            used: f.w.used,
            arena_used: f.arena_used,
            extra_used: f.extra_used,
            component_use_marked: g.component_use_marked,
            ms_dest: (
                g.ms_dest_gpu,
                g.ms_dest_w,
                g.ms_dest_h,
                g.ms_dest_bpp,
                g.ms_dest_stride,
                g.ms_dest_surf,
                g.ms_dest_scratch,
                g.ms_dest_owned,
            ),
            oq: *oq(),
            cap: f.w.cap,
            ext_owed: g.ext_owed,
            ms_surf_owed: g.ms_surf_owed,
            ms_room: g.ms_room,
        }
    }

    /// Take the draw back out: the frame ends where it did before it.
    fn restore(&self) {
        let g = g();
        let f = &mut g.frames[self.cur];
        f.w.used = self.used;
        f.w.overflow = false;
        f.arena_used = self.arena_used;
        f.extra_used = self.extra_used;
        f.w.cap = self.cap;
        g.component_use_marked = self.component_use_marked;
        g.ext_owed = self.ext_owed;
        g.ms_surf_owed = self.ms_surf_owed;
        g.ms_room = self.ms_room;
        *oq() = self.oq;
        /* the groups the draw kept are no longer in the stream */
        dedup::invalidate();
    }

    /// Submitting the frame resolved and forgot the multisampled target;
    /// the draw about to be recorded again still renders into it.
    fn restore_ms_dest(&self) {
        let g = g();
        (
            g.ms_dest_gpu,
            g.ms_dest_w,
            g.ms_dest_h,
            g.ms_dest_bpp,
            g.ms_dest_stride,
            g.ms_dest_surf,
            g.ms_dest_scratch,
            g.ms_dest_owned,
        ) = self.ms_dest;
    }
}

/// Record one draw into the open frame: its clear, then its geometry, each
/// part timed under its step on `clock` (draw_steps.rs).
///
/// # Safety
/// `draw_one`'s contract; a frame is open.
unsafe fn record(gl: &GlesDraw, clock: &mut Timer) -> i32 {
    let g = g();
    let code = (g.clear_vs_code.gpu, g.clear_ps_code.gpu);
    let depth = (g.depth_stride, g.depth.gpu as u32 + g.depth_surface_off);
    let ds = (depth.0, depth.1, g.depth_h);
    let cur = g.cur;

    if (gl.do_clear || gl.do_clear_depth || gl.do_clear_stencil)
        && !(gc_rs_clear_on() && emit_rs_clear(&mut g.frames[cur], gl, ds))
        && emit_clear(&mut g.frames[cur], gl, code, depth) != 0
    {
        return -1;
    }
    clock.lap(Step::BackEmit);
    if gl.index_count == 0 {
        return 0; /* a clear-only kick has no geometry */
    }
    // SAFETY: the GL core hands a draw whose vs/fs are live compiled shaders.
    let (Some(vs), Some(fs)) = (unsafe { gl.vs.as_ref() }, unsafe { gl.fs.as_ref() }) else {
        return -1;
    };
    let mut d = GcDraw::new(gl, vs, fs);
    d.vs_code_gpu = gl.vs_usc_gpu;
    d.fs_code_gpu = gl.fs_usc_gpu;
    d.textures = &gl.textures[..(gl.num_textures as usize).min(gl.textures.len())];
    d.vs_textures = &gl.vs_textures[..(gl.num_vs_textures as usize).min(gl.vs_textures.len())];
    d.prim = prim_type(gl.prim);
    d.vertex_count = gl.index_count;
    d.instance_count = gl.instance_count.max(1);

    if gl.vs_uniform_dwords != 0 {
        // SAFETY: the GL core's block holds `vs_uniform_dwords` dwords.
        let Some(u) = (unsafe { take_uniforms(gl.vs_uniform_cpu, gl.vs_uniform_dwords, true) }) else {
            return -1; /* the block is past the constant registers; `take_uniforms` named it */
        };
        d.vs_uniforms = u;
    }
    if gl.fs_uniform_dwords != 0 {
        // SAFETY: as above.
        let Some(u) = (unsafe { take_uniforms(gl.fs_uniform_cpu, gl.fs_uniform_dwords, false) }) else {
            return -1; /* as above */
        };
        d.fs_uniforms = u;
    }
    clock.lap(Step::BackUniforms);

    let f = &mut g.frames[cur];
    if build_vertex_input(f, &mut d, gl) != 0 {
        return -1;
    }
    clock.lap(Step::BackVertex);
    /* a stage that reads a uniform array at a run-time index loads it from a
     * copy of its block in memory (select.rs LoadUniformIdx) */
    let vs_reads = dedup::ubo_reads(vs, d.vs_code_gpu, ubo_uses);
    let fs_reads = dedup::ubo_reads(fs, d.fs_code_gpu, ubo_uses);
    if vs_reads & UBO_ARRAY != 0 {
        d.vs_ubo_gpu = ubo_copy(f, d.vs_uniforms);
        if d.vs_ubo_gpu == 0 {
            return -1;
        }
    }
    if fs_reads & UBO_ARRAY != 0 {
        d.fs_ubo_gpu = ubo_copy(f, d.fs_uniforms);
        if d.fs_ubo_gpu == 0 {
            return -1;
        }
    }
    /* each block the code reads with `load`: its bound range in place, or a
     * copy of a short one (block_gpu) */
    if (vs_reads & UBO_BLOCKS != 0 && !block_addresses(f, vs, stage_ubos(gl, false), &mut d.vs_block_gpu))
        || (fs_reads & UBO_BLOCKS != 0 && !block_addresses(f, fs, stage_ubos(gl, true), &mut d.fs_block_gpu))
    {
        return -1;
    }
    clock.lap(Step::BackUniforms);

    if gl.index_buf_gpu != 0 || !gl.index_cpu.is_null() {
        d.indexed = true;
        d.index_type = match gl.index_size {
            1 => GC_INDEX_TYPE_U8,
            4 => GC_INDEX_TYPE_U32,
            _ => GC_INDEX_TYPE_U16,
        };
        d.index_gpu = gl.index_buf_gpu;
        if !gl.index_cpu.is_null() && gl.index_bytes != 0 {
            // SAFETY: the GL core's staging holds `index_bytes` bytes.
            d.index_gpu = unsafe { f.snapshot(gl.index_cpu, gl.index_bytes) };
            if d.index_gpu == 0 {
                return -1;
            }
        }
    }
    clock.lap(Step::BackVertex);
    let rc = emit_draw(f, &d, depth.0, depth.1);
    #[cfg(feature = "test-knobs")]
    super::kick_log::recorded(&d, depth.1);
    clock.lap(Step::BackEmit);
    rc
}

pub extern "C" fn gc_flush() -> i32 {
    frame_submit()
}

fn wait_frame(i: usize) -> i32 {
    let g = g();
    let fence = g.frames[i].fence;

    fence_outcome(fence).unwrap_or_else(|| {
        g.waits += 1;
        wait_fence(fence)
    })
}

pub extern "C" fn gc_finish() -> i32 {
    finish()
}

/// [`gc_finish`] for Rust callers, which hand it on as a closure-free `Fn`.
pub(super) fn finish() -> i32 {
    g().finishes += 1;
    let mut rc = if frame_submit() != 0 { -1 } else { 0 };
    for i in 0..g().slots {
        if rc == 0 {
            rc = wait_frame(i);
        } else {
            /* a reset abandons every kick in flight: this one error stands
             * for all of them. A kick still running is not waited for. */
            let _ = fence_outcome(g().frames[i].fence);
        }
    }
    rc
}

/// Run one resolve-engine copy in a kick of its own, after everything
/// recorded so far, and wait for it: a CPU read of an image that only the
/// RS can read (storage.rs). Non-zero when a kick was refused or the wait
/// failed; the destination then holds nothing of use, and the loss is
/// counted.
pub(super) fn rs_copy_now(b: &RsBlit) -> i32 {
    if !g().inited || submit_counted("submit before a resolve copy") != 0 || frame_open(0, 0, 0) != 0 {
        return -1;
    }
    let g = g();
    emit_rs(&mut g.frames[g.cur].w, b);
    if submit_counted("submit of a resolve copy") != 0 {
        return -1;
    }
    let rc = wait_frame((g.cur + g.slots - 1) % g.slots);
    if rc != 0 {
        crate::backend::note_work_lost("wait for a resolve copy", rc);
    }
    rc
}

/// Record the resolve-engine job of `words`, which averages window `win` of
/// a 4x image into a GL image (a 4x blit the engine does straight into its
/// destination, hooks.rs `hook_resolve_direct`), and say which kick holds
/// it: the stream being recorded, which is not submitted here. `None`, with
/// nothing recorded, when no stream can be had.
///
/// The job comes after everything recorded so far, in the same stream when
/// that one can hold it: [`emit_rs`] flushes the pixel engine's caches and
/// drains it first, as a target change does. Before it, what the stream owes
/// is settled as a draw that leaves the target settles it: an armed
/// occlusion query stores its count (the job is no draw of the query's), a
/// render resource goes back into its image's rows and a 4x surface's
/// samples into its rows. A stream that must end first is submitted and a
/// new one opened: one with a 4x scratch, which is resolved at the end of
/// its stream only, one that owes a copy the CPU makes after the fence, one
/// that has overflowed, and one without room for the job.
///
/// The next draw enters its target anew (the boundary of a target change),
/// whichever target it is.
pub fn resolve_direct(words: &super::ms_colour::ResolveWords, win: super::ms_colour::Rect) -> Option<u32> {
    if !g().inited {
        return None;
    }
    let b = &RsBlit {
        config: words.config,
        src: words.src,
        src_stride: words.src_stride,
        dst: words.dst,
        dst_stride: words.dst_stride,
        /* in samples */
        w: win.w * msaa_hw::gc::MS_SCALE,
        h: win.h * msaa_hw::gc::MS_SCALE,
    };
    if g().recording {
        let g = g();
        let ends = g.ms_dest_gpu != 0
            || g.ext_owed.is_some_and(|o| !o.direct())
            || g.ms_surf_owed.is_some_and(|o| !o.direct())
            || g.frames[g.cur].w.overflow;
        if !ends {
            oq_suspend(&mut g.frames[g.cur].w);
            let _ = ext_settle();
            let _ = ms_surface_settle();
        }
        let w = &self::g().frames[self::g().cur].w;
        if (ends || w.overflow || w.used + RS_BLIT_WORDS > w.cap)
            && submit_counted("submit before a direct resolve") != 0
        {
            return None;
        }
    }
    if !g().recording && frame_open(0, 0, 0) != 0 {
        return None;
    }
    let g = g();
    let w = &mut g.frames[g.cur].w;
    if w.used + RS_BLIT_WORDS > w.cap {
        return None; /* not even a new stream holds it */
    }
    emit_rs(w, b);
    (g.target_gpu, g.target_w, g.target_h) = (0, 0, 0);
    Some(gc_kick_id())
}

/// [`finish`] calls since init, from glFinish and from the back end's own
/// paths (a 64-bit target, a depth surface): a host test reads
/// whether a draw waited for the GPU.
pub extern "C" fn gc_finishes() -> u32 {
    g().finishes
}

/// What a pipelined swap waits for: every kick submitted before the previous
/// swap -- the frame before the one just swapped -- so the caller may show
/// that frame's buffer while this one renders (the contract of
/// `YakoglBackend::finish_previous`, and what the PowerVR backend does).
///
/// This used to wait for the slot before `cur`, which with two slots is the
/// kick JUST submitted: every swap was a glFinish and the CPU never recorded
/// a frame while the GPU drew one. Measured 2026-10-01 on the Verdin (Slint
/// cluster, 1280x800): 68 ms a frame = 12.6 ms recording + 47.8 ms waiting
/// for the GPU + 7.7 ms for the flip, in series.
pub extern "C" fn gc_finish_previous() -> i32 {
    let g = g();
    let newest = g.frames[(g.cur + g.slots - 1) % g.slots].fence;
    let prev = core::mem::replace(&mut g.swap_fence, newest);

    fence_outcome(prev).unwrap_or_else(|| {
        g.waits += 1;
        wait_fence(prev)
    })
}

/// The kick being recorded: the id the frame now open will be submitted
/// under (`frame_submit` numbers them by [`kick_order::next`]). The GL core
/// stamps what a draw reads and writes with it (`last_use`, `texture_target_use`, the
/// staging blocks) and a fence sync takes `kick_id() - 1` as the last kick
/// submitted, the PowerVR backend's contract. Answering the last SUBMITTED
/// kick instead stamped everything the open frame used with the frame
/// before it: once that one completed, glTexSubImage2D wrote the texels in
/// place under a draw not yet submitted, and a fence signalled one kick
/// early.
pub extern "C" fn gc_kick_id() -> u32 {
    kick_order::next(g().kick_id)
}

/// A test's counter, `last` the last kick submitted (nothing in flight and no
/// frame open): no slot keeps an id.
#[cfg(feature = "host-test")]
pub fn set_last_kick(last: u32) {
    let g = g();
    g.kick_id = last;
    g.frames.iter_mut().for_each(|f| f.kick_id = 0);
}

/// Is kick `kick_id` still to complete? The kick being recorded is, while
/// the frame is open: it has not even been submitted.
pub extern "C" fn gc_kick_pending(kick_id: u32) -> bool {
    kick_pending_retired(kick_id)
}

/// [`gc_kick_pending`] for Rust callers, which hand it on as a closure-free `Fn`.
pub(super) fn kick_pending_retired(kick_id: u32) -> bool {
    /* nothing is written back when a kick completes any more: a colour
     * target is drawn in place in its own storage */
    kick_pending(kick_id)
}

/// The stream slot that stands for submitted kick `kick_id`: of the kicks a
/// slot holds, the newest that is `kick_id` or before it ([`kick_order`]).
/// That is the kick's own slot while one holds it. The GL core's id of the
/// last kick, `kick_id() - 1`, is 1 for `u32::MAX`, which no slot holds, and
/// takes the slot of `u32::MAX`. None for 0, for the kick being recorded, for
/// an id after it (none was handed out) and for a kick older than every
/// slot's (its slot was waited for and reused).
fn kick_slot(kick_id: u32) -> Option<&'static GcFrame> {
    let g = g();
    let recording = kick_order::next(g.kick_id);
    /* bounded by the next id, not the last: after `u32::MAX` the id 1 lies
     * before 2 and after `u32::MAX` */
    if kick_id == 0 || !kick_order::before(kick_id, recording) {
        return None;
    }
    g.frames
        .iter()
        .filter(|f| f.kick_id != 0 && kick_order::at_or_before(f.kick_id, kick_id))
        .min_by_key(|f| kick_id.wrapping_sub(f.kick_id))
}

/// The fence kick `kick_id` was submitted under, while its stream slot
/// still holds it; 0 otherwise (not submitted, or too old).
pub(super) fn kick_fence(kick_id: u32) -> i64 {
    kick_slot(kick_id).map_or(0, |f| f.fence)
}

/// [`kick::wait_kick`](super::kick::wait_kick) for the GL core
/// (`YakoglBackend::wait_kick`): the sync waits, and the swap of a pipelined
/// or double-buffered window, which waits for its previous frame's last kick
/// here instead of in [`gc_finish_previous`] (the 64-bit targets are
/// retired by `kick::wait_kick` itself).
pub extern "C" fn gc_wait_kick(kick_id: u32) -> i32 {
    if !g().inited {
        return -1;
    }
    super::kick::wait_kick(kick_id)
}

/// [`gc_kick_pending`] without writing anything back.
fn kick_pending(kick_id: u32) -> bool {
    let g = g();

    if kick_order::is_recording(kick_id, g.kick_id) {
        return g.recording;
    }
    /* no slot: 0, or too old to still be in flight */
    kick_slot(kick_id).is_some_and(|f| f.fence > 0 && !fence_completed(f.fence))
}

/// The GL core drops the storage `[base, base + bytes)`: what the back end
/// keeps by its address goes too.
pub extern "C" fn gc_texture_released(base: u64, bytes: u64) {
    /* and the kept samples of a 4x target in it (msaa_fbo.rs) */
    super::msaa_fbo::released(base, bytes);
}

pub extern "C" fn gc_heap_base(heap: GlesHeap) -> u64 {
    match heap {
        GLES_HEAP_SHADER | GLES_HEAP_PROGRAM => GC_HEAP_SHADER,
        _ => GC_HEAP_DATA,
    }
}

/// # Safety
/// Both pointers are null or writable.
pub unsafe extern "C" fn gc_counters(kicks: *mut u32, waits: *mut u32) {
    let g = g();

    // SAFETY: the caller's contract.
    unsafe {
        if !kicks.is_null() {
            kicks.write(g.kicks);
        }
        if !waits.is_null() {
            waits.write(g.waits);
        }
    }
}

/// The Vivante implementation of the backend contract ([`crate::backend`]).
#[no_mangle]
pub static yakogl_backend_vivante: YakoglBackend = YakoglBackend {
    name: super::profile::ACTIVE.name.as_ptr(),
    /* the front end reads byte and short arrays as they lie, so the GL core
     * does not have to convert them to float32 first; the integer ones
     * (glVertexAttribIPointer) it widens to 32-bit integers (BYTE_I/SHORT_I).
     * An element names the array's own component count (NUM) and the fetch
     * fills the rest of the input register with (0, 0, 0, 1), so an array
     * narrower than its input is fetched in place too (GLES_ATTRIBF_NARROW;
     * Mesa 26.2.1 etnaviv_state.c:766 takes NUM from the source format, and
     * its shader key has no vertex format in it) */
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_NARROW)
        /* build_vertex_input and gc_draw copy staged data into the arena */
        | gles_attribf_bit(GLES_ATTRIBF_STAGED_ON_HEAP)
        | gles_attribf_bit(GLES_ATTRIBF_BYTE)
        | gles_attribf_bit(GLES_ATTRIBF_UBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_SHORT)
        | gles_attribf_bit(GLES_ATTRIBF_USHORT)
        | gles_attribf_bit(GLES_ATTRIBF_FIXED)
        | gles_attribf_bit(GLES_ATTRIBF_IBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_IUBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_ISHORT)
        | gles_attribf_bit(GLES_ATTRIBF_IUSHORT),
    /* pe_color_format(): this pixel engine has no RGBA8888 render format, so a
     * GL RGBA8888 target is written as A8R8G8B8, which is B,G,R,A in memory */
    rt_rgba8888_is_bgra: true,
    /* One LINEAR_STRIDE covers all sixteen levels the descriptor names, and a
     * level is fetched from a 64-byte boundary, so the chain is laid out at
     * level 0's pitch with every level aligned. */
    mip_level_align: 64,
    /* Mesa gives a compressed resource ETNA_LAYOUT_LINEAR and pads it by
     * nothing, so its 4x4 blocks lie in raster rows with the row pitch in the
     * descriptor's LINEAR_STRIDE -- not in the PowerVR TPU's twiddled order
     * over a power-of-two block grid. */
    compressed_blocks_in_rows: true,
    /* The texture unit reads a cube map, a 2D array and a 3D texture from the
     * descriptor's type, one layer's size and SLICE, so the GL core stacks
     * the layers plainly and leaves the sampling to the hardware (the PowerVR
     * does it in the shader instead). */
    native_layered_textures: true,
    /* Mesa compiles gl_FrontFacing's comparison into the shader and picks it
     * with a key (etnaviv_nir.c: ine for one winding, ieq for the other),
     * because the hardware value carries no sense. So do we. */
    front_facing_shader_variant: true,
    etc1_decoded_at_upload: false,
    init: Some(gc_init),
    shutdown: Some(gc_shutdown),
    draw: Some(gc_draw),
    flush: Some(gc_flush),
    finish: Some(gc_finish),
    finish_previous: Some(gc_finish_previous),
    kick_id: Some(gc_kick_id),
    kick_pending: Some(gc_kick_pending),
    heap_base: Some(gc_heap_base),
    counters: Some(gc_counters),
    texture_released: Some(gc_texture_released),
    /* depth/stencil stay in the GL core's hands across a swap */
    surface_swapped: None,
    texture_uploaded: None,
    /* a 2D RGBA8 chain is drawn level by level into the storage by the
     * pixel engine (mipmap.rs); every other chain stays the GL core's CPU
     * box filter */
    generate_mipmap: Some(super::mipmap::gc_generate_mipmap),
    return_mipmap_chain: Some(super::mipmap::gc_return_mipmap_chain),
    linear_row_align: 0,
    /* the backend copies the program's host arrays (vs/fs_uniform_cpu)
     * into its frame arena and never reads the GPU copy: the GL core's
     * upload and range flush per draw were for nothing (2026-11-05) */
    uniforms_host_only: true,
    /* every depth/stencil image is its GL object's own storage, which the
     * GL core reads and writes through the texel hooks (hooks.rs): the back
     * end keeps no plane of its own to write or resolve */
    ds_write: None,
    stencil_resolve: None,
    /* 4x framebuffer objects: one scratch per live 4x colour target, kept
     * across jobs and resolved by the RS into the renderbuffer's storage at
     * every job end (msaa_fbo.rs, docs/notes/es3-msaa-renderbuffers.md (a),
     * (c3)). Host-tested (tests/es3_msaa_gc.rs), BOARD-UNVERIFIED: only the
     * window's arm 19 has run on the i.MX8MP, so the `msaa-fbo` feature turns
     * it on and a build without it reports no multisample FBOs, as before */
    #[cfg(feature = "msaa-fbo")]
    max_samples: 4,
    #[cfg(not(feature = "msaa-fbo"))]
    max_samples: 0,
    /* FE_INDEX_STREAM_CONTROL takes UNSIGNED_INT (state.xml.h:124) on a
     * part with chipFeatures_32_BIT_INDICES: Mesa 26.2.1 etnaviv binds an
     * R32_UINT index buffer only then (etnaviv_screen.c:603-608) and maps
     * index size 4 to TYPE_UNSIGNED_INT (etnaviv_translate.h:439-450); the
     * feature is the hwdb's REG_FE20BitIndex (etna_hwdb.c:45), 1 for both
     * GC7000 revision 0x6204 entries of the NXP database (the i.MX8MP,
     * hwdb/nxp/gc_feature_database.h:18982, 19876) and both GC8000
     * revision 0x6205 entries of ST's (the STM32MP257F,
     * hwdb/st/gc_feature_database.h:4867, 5798). gc_draw maps
     * index_size 4 to GC_INDEX_TYPE_U32; indexed draws are never split
     * (draw_parts), so no index address is stepped. BOARD-UNVERIFIED: no
     * u32 draw has run on either board yet */
    max_index_size: 4,
    /* the array's own divisor in the stream's divisor state (0x14680 + 4i),
     * as Mesa etnaviv programs it on every HALTI2+ part (this GPU is HALTI5):
     * one DRAW_INSTANCED, gl_InstanceID 0..n-1. Whether this FE takes more
     * than 1 is not measured on the board yet (gl_test x2-instmix,
     * docs/notes/instanceid-per-draw.md V1) */
    max_instance_divisor: 0xffff,
    /* one kick's fence, the open frame submitted first (kick.rs): the sync
     * waits and the GL core's wait before a depth resolve */
    wait_kick: Some(gc_wait_kick),
    /* the texture unit reads the storage */
    samples_texel_copies: false,
    attachment_gone: Some(gc_attachment_gone),
    depth_resolve: None,
    query_begin: Some(gc_query_begin),
    query_end: None,
    query_result: Some(gc_query_result),
};

/// The backend's own tests (the module is large enough to keep them apart, as
/// `pvr/backend_tests.rs` does).
#[cfg(test)]
#[path = "backend_tests.rs"]
mod backend_tests;
