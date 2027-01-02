// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2022-2023 Imagination Technologies Ltd.
// SPDX-FileCopyrightText: 2025 Imagination Technologies Ltd.
// Mesa part (MIT, Mesa 26.2.1 src/imagination/), named where used:
// pbe_emit_words_z_only transcribes pvr_setup_emit_state
// (pvr_arch_cmd_buffer.c) and the z-only arm of pvr_arch_job_common.c;
// pbe_int_packmode transcribes the integer rows of pvr_pbe_format_table
// (pvr_arch_formats.c); the texture format table follows Mesa's format
// table and setup_pck_info (pvr_arch_tex_state.c); the FS meta word's
// fields are those of common/pvr_iface.h; the SPM words follow
// pvr_arch_spm.c and this core's device constants
// common/device_info/bxs-4-64.h. The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! PowerVR BXS-4-64 command backend for YakoGL.
//!
//! The boundary between the GL core (`gl::draw`) and the PowerVR command
//! generator: the core resolves the current GL context into one [`GlesDraw`]
//! and calls [`pvr_backend_draw`]; the backend records the draw into the
//! current frame's command streams (VDM/PPP/PDS in GPU memory, via the OSAL)
//! and [`pvr_backend_flush`] submits the frame as one GEOM+FRAG kick.
//!
//! One kick per frame (not per draw) keeps the on-chip depth buffer and the
//! colour tiles coherent across the draw calls of a frame. When a frame has
//! to be split (draw table / arena limits) or does not start with a clear,
//! the next kick loads the colour back through a full-screen texel-fetch
//! quad and the depth/stencil through the ISP Z load/store unit (a packed
//! D24S8 buffer per target, `GlesDraw::ds_persist`).
//!
//! What is recorded:
//!
//! ```text
//!   per draw   : vertex-fetch PDS (one DMA stream per attribute), fragment
//!                kick-USC PDS, coefficient (DOUTI) PDS for the FS varyings,
//!                common-store DMA PDS (uniforms / texture+sampler state),
//!                one full PPP state block, and VDM_STATE + INDEX_LIST blocks
//!                appended to the frame's VDM control stream;
//!   per frame  : the ISP background object (clear colour), the EOT pixel-event
//!                data (framebuffer address), the PBE surface words, and the
//!                trailing PPP terminate block + STREAM_TERMINATE.
//! ```
//!
//! `pvr_backend_flush()` hands the frame to the platform (OSAL submit/wait ->
//! the driver's render service, src/pvr_render.c) as one GEOM+FRAG kick.
//!
//! Everything the generators need is reused from the driver
//! (src/pvr_vdm_ppp_gen.c, src/pvr_pds_render_gen.c,
//! src/pvr_pds_pixel_event_gen.c, see [`super::ffi`]); constants below that
//! are not derived are the DDK-captured "oracle" values the self-test render
//! uses (src/pvr_fw_boot.c pvr_render_ta3d), each noted where used.
//!
//! Memory: two bump arenas (PDS heap, GENERAL heap) hold the per-frame
//! programs, PPP blocks and descriptors and are reset after every flush; the
//! VDM stream lives in its own buffer. Persistent objects (clear FS, background
//! object programs, EOT data, sequential index scratch) are allocated at init.
//! All GPU memory is allocated through the OSAL; the backend never calls an
//! OS API directly.

// The arithmetic deliberately keeps the C code's shape (the output is compared
// bit for bit with the C backend): no clamp() (NaN behaves differently), no
// saturating_sub rewrites, the C nesting of conditions (div_ceil replaces the
// C's `(x + n - 1) / n` only where it gives the same value without the
// overflow).
//
// Floating point: no expression here is written with f32::mul_add, and rustc
// never contracts `a * b + c` into a fused multiply-add. That matches the C
// library as the silicon-verified Zephyr builds compiled it: Zephyr's C
// standard is `-std=c17` (Kconfig STD_C17, CONFIG_GNU_C_EXTENSIONS off; the
// yakogl and driver modules add no dialect flag), and GCC in an ISO dialect
// defaults to -ffp-contract=off. Checked with the Zephyr SDK 1.0.1 compiler
// (aarch64-zephyr-elf-gcc 14.3.0, -O2 and -Os) on the kick's clear-depth word
// `(uint32_t)(dz * 16777215.0f + 0.5f)`: -std=c17 emits fmul + fadd, while
// -std=gnu11 / gnu17 emit fmadd (so do clang at its default -ffp-contract=on
// and the Linux kernel-module build of the pvrlab harness, now retired, which
// used the kernel's -std=gnu11). The two C builds therefore differ by 1 LSB for some
// depths; the Rust port targets Zephyr and bare metal (baremetal.mk is
// -std=c11 too) and keeps the unfused result.
#![allow(clippy::manual_clamp, clippy::implicit_saturating_sub, clippy::collapsible_if)]

use core::ffi::{c_char, c_int, c_void};
use core::mem::size_of;
use core::ptr::NonNull;

use super::csbgen as csb;
use super::ffi::*;
use super::internal::*;
use super::texture::{self as tex_lod, TexLod};
use crate::backend::*;
use crate::draw_steps::{Step, Timer};
use crate::ds_retention::{self, Parked, Plane, DEPTH, STENCIL};
use crate::gl::context::{one_wide_level_pitch, pot_level_side, CAP_MIP_LEVELS};
use crate::kick_order;
use crate::osal::render::*;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA, OSAL_QUERY_PVR_PARTIAL_RENDER, OSAL_QUERY_RENDER_STATIC};
use crate::shaderc::{self, ShcShader, SHC_FS_META_DEFAULT, SHC_NO_META, SHC_NO_PSIZE, SHC_UNIFORM_NO_BLOCK};
use crate::util::{self, Bytes, Global, EBUSY, EINVAL, EIO, ENODEV, ENOENT, ENOMEM, ENOSPC, ETIMEDOUT};

/* ---- the backend options (enum pvr_backend_option; defaults: all 0) -------
 *
 * Three are product options: ONE_IN_FLIGHT, FS_TEMPS_MIN and IF_LOWERING.
 * The ones documented as a test knob take effect only with the `test-knobs`
 * feature (`opt_is_test_knob`): without it the backend reads them as 0 and
 * setting one changes nothing. A RETIRED slot keeps its number so every
 * later option keeps its own (ffi_layout_check.c pins them); setting one
 * changes nothing. */
pub type PvrBackendOption = u32;
pub use yakogl_core::gpu::pvr::DRAWS_WITHOUT_COLOUR;

/// A test knob. 1: vertex positions are already in screen space (x,y pixels,
/// z, w=1) and the TA must not apply the viewport transform (PPP
/// pretransform). Used to reproduce the silicon test rig through the GL path
/// (gl_test_run's `pretransform`).
pub const PVR_BACKEND_OPT_PRETRANSFORM: PvrBackendOption = 0;
/// A test knob (gl_test 62 clipz sweeps it). The TA clip mode: [`PVR_DEPTH_CLIP_FRONT_REAR`],
/// [`PVR_DEPTH_CLIP_FRONT_REAR_DEPTH`] or [`PVR_DEPTH_CLIP_OFF`]. Unset, and
/// anything else, is FRONT_REAR -- near/far clipping as GL ES 2.0 2.11 asks
/// for it.
///
/// It was off for a while, as a known conformance gap, because FRONT_REAR
/// clipped the wrong volume: dEQP's clip_z cases came back as a sliver of the
/// reference, the shape you get when the hardware clips `0 <= z <= w` and GL
/// wants `-w <= z <= w`. That turned out not to be the clip mode's doing at
/// all but [`ppp_ctrl`]'s `opengl` bit, which selects the volume, and which
/// we inherited clear from Mesa -- a Vulkan driver, and Vulkan clips
/// `0 <= z <= w`. With bit 0 set the TA clips GL's volume, so FRONT_REAR is
/// simply right and is the default.
///
/// The 1 and 2 values are the ones `z_probe` and `gl_test` case 62 already
/// pass, and they still mean what they meant. What changed is that 0 now
/// selects the default rather than "off", and switching clipping off for
/// bring-up takes [`PVR_DEPTH_CLIP_OFF`].
pub const PVR_BACKEND_OPT_DEPTH_CLIP: PvrBackendOption = 1;
/// [`PVR_BACKEND_OPT_DEPTH_CLIP`]: near and far clipping, GL's volume.
pub const PVR_DEPTH_CLIP_FRONT_REAR: u32 = 1;
/// [`PVR_BACKEND_OPT_DEPTH_CLIP`]: the mode that clips against depth. It
/// clips nothing on its own (measured by `z_probe`: not even a quad beyond
/// the far plane), so it is a bring-up value, not an alternative.
pub const PVR_DEPTH_CLIP_FRONT_REAR_DEPTH: u32 = 2;
/// [`PVR_BACKEND_OPT_DEPTH_CLIP`]: no near/far clipping. A conformance gap --
/// geometry beyond the far plane is drawn where GL would cut it -- kept for
/// bracketing a suspected clipping problem during bring-up.
pub const PVR_DEPTH_CLIP_OFF: u32 = 3;
/// A test knob (gl_test 62 clipz sweeps it). CR_PPP_CTRL value override (0 =
/// the default for the current mode).
pub const PVR_BACKEND_OPT_PPP_CTRL: PvrBackendOption = 2;
/// A test knob. 1: never merge adjacent attributes into one DMA stream (one DDMAD per
/// attribute); 0: merge attributes that are contiguous in memory and in their
/// vi registers (fewer DMAs, the layout the test rig used).
pub const PVR_BACKEND_OPT_NO_COALESCE: PvrBackendOption = 3;
/// A test knob. 1: log every generated PPP/VDM/PDS word (bring-up comparison).
pub const PVR_BACKEND_OPT_DEBUG: PvrBackendOption = 4;
/// RETIRED: was TERM0, a raw TA_STATE_TERMINATE0 override for the trailing
/// PPP block, a bisection knob nothing set.
pub const PVR_BACKEND_OPT_RETIRED_TERM0: PvrBackendOption = 5;
/// RETIRED: was NO_SUBMIT, "build the frame but do not submit it", the A/B
/// hand-off to the self-test rig, which went with pvrgpu.ko
/// (driver/tools/pvrlab/README.md). The slot keeps its number so every later
/// option keeps its own (ffi_layout_check.c pins them); setting it changes
/// nothing.
pub const PVR_BACKEND_OPT_RETIRED_NO_SUBMIT: PvrBackendOption = 6;
/// A test knob. 1: after every kick, log a summary of the target's stored depth/stencil
/// buffer (bring-up aid for the ISP Z load/store path).
pub const PVR_BACKEND_OPT_DS_DUMP: PvrBackendOption = 7;
/// A test knob. Primitives one kick may tile before the frame is split (0 = the built-in
/// budget). A test can set it low to exercise the split on a workload small
/// enough for any parameter buffer.
pub const PVR_BACKEND_OPT_PRIM_BUDGET: PvrBackendOption = 8;
/// RETIRED: was MRT_STRIDE, a bring-up override of CR_USC_PIXEL_OUTPUT_CTRL's
/// width (gl_test set it to its default, 0).
pub const PVR_BACKEND_OPT_RETIRED_MRT_STRIDE: PvrBackendOption = 9;
/// RETIRED: was FORCE_MIP0, every texture sampled from level 0, an A/B
/// nothing set.
pub const PVR_BACKEND_OPT_RETIRED_FORCE_MIP0: PvrBackendOption = 10;
/// RETIRED: was DBIAS_INT. ISP_CTL.dbias_is_int is always set in a frame
/// with a depth/stencil buffer (see `isp_ctl`'s caller in `flush`), measured
/// on the AM62P (RESULTS 1i).
pub const PVR_BACKEND_OPT_RETIRED_DBIAS_INT: PvrBackendOption = 11;
/// A test knob, PROBE ONLY: 1 = colour target 0 is written TWIDDLE_2D instead of linear
/// (PBESTATE_REG_WORD0.memlayout = 1 at [32:33]; REG_WORD1 size_x [60:63] and
/// size_y [28:31] = log2 of a power-of-two target; pbestate.xml:53-58, 137-153,
/// 246-281; Mesa pvr_arch_job_common.c:140-157, 280-290). The native-cube
/// probe's second half: whether the PBE can write what a TEXTYPE_CUBE reads.
/// Anything that samples or reads back the target afterwards sees twiddled
/// bytes; only the probe turns it on.
pub const PVR_BACKEND_OPT_PBE_TWIDDLE: PvrBackendOption = 12;
/// MEASUREMENT: 1 = one kick in flight. A flush of the GL core
/// (`pvr_backend_flush`: the swap's, glFlush's, a context switch's) waits
/// for the kick it submitted, so every kick starts on an idle GPU
/// (docs/notes/pvr-fence-wait.md, "The next experiment"). It adds only that
/// wait; glFinish, the swap's own wait, the frame-set reuse and every kick
/// are untouched. Off by default (0: a flush leaves its kick running).
pub const PVR_BACKEND_OPT_ONE_IN_FLIGHT: PvrBackendOption = 13;
/// RETIRED: was SWAP_DROPS_ZS. The swap always drops the window's
/// depth/stencil ([`pvr_backend_surface_swapped`]).
pub const PVR_BACKEND_OPT_RETIRED_SWAP_DROPS_ZS: PvrBackendOption = 14;
/// MEASUREMENT: the fragment kick declares at least this many temporaries
/// per instance (`max(fs.temps, value)`, capped at [`FS_TEMPS_MIN_CAP`]); 0
/// (the default) declares the shader's own count. The program is unchanged:
/// only the per-instance allocation the PDS kick asks the USC for grows, so
/// a run with it set separates the cost of a larger temporary allocation
/// (fewer resident instances) from the cost of the instructions. Never a
/// default: it exists for the online-vs-table A/B of the FemtoVG programs
/// (the online ones declare about twice the table's temporaries), and stays
/// a product option until the shader-compiler rename.
pub const PVR_BACKEND_OPT_FS_TEMPS_MIN: PvrBackendOption = 15;
/// MEASUREMENT: how the online compiler lowers an `if` whose arms are
/// straight-line arithmetic ([`crate::shaderc::IfLowering`]):
/// [`PVR_IF_LOWERING_DEFAULT`] (0, the compiler chooses by the arms'
/// sizes, `select::branch_pays`), [`PVR_IF_LOWERING_PREDICATE`] or [`PVR_IF_LOWERING_BRANCH`]
/// (pco's `lower_if_cond_exec`, the arms under the execution mask with a
/// branch past each). Read when a shader is compiled from its source; the
/// cache keys a shader by it, and its blend and sampler-state variants keep
/// it, so the same source compiles both ways on one context (gl_test 195).
/// Any other value is the default. The table path ignores it.
pub const PVR_BACKEND_OPT_IF_LOWERING: PvrBackendOption = 16;
/// [`PVR_BACKEND_OPT_IF_LOWERING`]'s values.
pub const PVR_IF_LOWERING_DEFAULT: u32 = 0;
pub const PVR_IF_LOWERING_PREDICATE: u32 = 1;
pub const PVR_IF_LOWERING_BRANCH: u32 = 2;
/// OPT-IN: 1 = a kick that can be partially rendered carries the
/// partial-render state in its `frag_pr` block ([`pr_fill`]): the SPM colour
/// scratch for its size, the PR PBE words that store into it, the PR
/// end-of-tile data, and the PR background-object program that loads it
/// back (docs/notes/pvr-render-pool.md, "Design: the firmware's partial
/// render"). Its resources are built at the first such kick, so with it 0
/// (the default) no allocation, no PDS byte and no kick word changes.
pub const PVR_BACKEND_OPT_PARTIAL_RENDER: PvrBackendOption = 17;
pub const PVR_BACKEND_OPT_COUNT: usize = 18;

/// Is `o` a test knob: an option that takes effect only with the
/// `test-knobs` feature?
const fn opt_is_test_knob(o: PvrBackendOption) -> bool {
    matches!(
        o,
        PVR_BACKEND_OPT_PRETRANSFORM
            | PVR_BACKEND_OPT_DEPTH_CLIP
            | PVR_BACKEND_OPT_PPP_CTRL
            | PVR_BACKEND_OPT_NO_COALESCE
            | PVR_BACKEND_OPT_DEBUG
            | PVR_BACKEND_OPT_DS_DUMP
            | PVR_BACKEND_OPT_PRIM_BUDGET
            | PVR_BACKEND_OPT_PBE_TWIDDLE
    )
}

/// Is `o` a retired slot, which nothing reads?
const fn opt_is_retired(o: PvrBackendOption) -> bool {
    matches!(
        o,
        PVR_BACKEND_OPT_RETIRED_TERM0
            | PVR_BACKEND_OPT_RETIRED_NO_SUBMIT
            | PVR_BACKEND_OPT_RETIRED_MRT_STRIDE
            | PVR_BACKEND_OPT_RETIRED_FORCE_MIP0
            | PVR_BACKEND_OPT_RETIRED_DBIAS_INT
            | PVR_BACKEND_OPT_RETIRED_SWAP_DROPS_ZS
    )
}
/// The largest count [`PVR_BACKEND_OPT_FS_TEMPS_MIN`] declares: the most a
/// DOUTU word can declare.
pub const FS_TEMPS_MIN_CAP: u32 = PVR_PDS_DOUTU_MAX_TEMPS;

/* ---- this GPU's device-VA heap configuration (pvr_rogue_heap_config.h;
 * mirrors the driver's src/pvr_internal.h). The OSAL bump-allocates inside
 * these. ---- */
pub(crate) const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAP_WINDOW: u64 = 0x4000_0000;

/* ---- sizes ---- */
/* Sized for real UI frames: a Slint dashboard is ~130 draws in one kick (each
 * draw needs its PPP/vpds/uniform-snapshot bytes here). The old 64K/256K sizes
 * forced a frame split at ~57 draws, and continuation kicks currently fail to
 * reload the previous kick's colour (an open multi-kick TODO) so earlier draws
 * were lost -- keep complex frames in one kick until that is fixed. */
/// How many kicks may be recorded ahead of the GPU (one set of per-kick
/// resources each, about 5 MiB): the most a build can ask for, and the
/// default ([`pvr_backend_set_frame_arenas`] may ask for fewer).
const PVR_BACKEND_FRAME_SETS: usize = 4;
/// Colour attachments one kick may write at most: the render layer's
/// `PVR_RENDER_MAX_RT`, four. What a kick of this backend writes is the
/// smaller [`Backend::eot_pairs`], the count the driver's static end-of-tile
/// PDS program moves ([`eot_four_rt`]).
const PVR_BACKEND_MAX_RT: u32 = PVR_RENDER_MAX_RT as u32;

/// `pvr_render_eot_pds_pairs` (driver/src/pvr_render.h, a static inline the
/// Rust side cannot link): the emit-word pairs the driver's static
/// end-of-tile PDS program moves when `pvr_render_eot_four_rt` is `four_rt`.
pub const fn eot_pds_pairs(four_rt: bool) -> u32 {
    if four_rt {
        PVR_RENDER_MAX_RT as u32
    } else {
        PVR_RENDER_EOT_PDS_PAIRS as u32
    }
}

/// Whether this backend draws four colour targets, the one place that
/// decides it: true when the GL core's draw-target count
/// ([`crate::backend::draw_targets`], `GL_MAX_DRAW_BUFFERS`) is above the
/// driver's default three end-of-tile pairs. The driver's
/// `pvr_render_eot_four_rt` must be set to this before `pvr_render_init`
/// (the Zephyr OSAL's init does it from [`pvr_backend_eot_four_rt`]), and
/// [`pvr_backend_init`] latches [`eot_pds_pairs`] of it: every render's
/// end-of-tile data is generated for that many pairs, so a draw-target knob
/// only has to set the count before the display is initialised.
pub fn eot_four_rt() -> bool {
    crate::backend::draw_targets() > PVR_RENDER_EOT_PDS_PAIRS
}

/// [`eot_four_rt`] for the platform's C code: what to set
/// `pvr_render_eot_four_rt` to before `pvr_render_init`.
#[no_mangle]
pub extern "C" fn pvr_backend_eot_four_rt() -> bool {
    eot_four_rt()
}

/// The end-of-tile pairs the running backend generates every render's data
/// for ([`eot_pds_pairs`] of [`eot_four_rt`] when it was initialised); 0
/// before [`pvr_backend_init`].
pub fn pvr_backend_eot_pairs() -> u32 {
    // SAFETY: single-threaded by contract; a read of one field.
    unsafe { PVR.get() }.b.eot_pairs
}
/// Primitives one kick may tile. The parameter buffer the firmware fills while
/// tiling is finite (the driver grows it out of the GPU carveout, tens of
/// MiB); a Quick 3D scene like simplefog draws 2000 instances of a sphere,
/// about ten million triangles, in ONE call and outgrows any pool this board
/// can spare. Past this many primitives the frame is split: the kick so far is
/// rendered and the next one loads its colour and depth back, which is the
/// same thing a partial render does, decided by the host. ~16 bytes of
/// parameter buffer per primitive measured on this silicon, so 1.5M keeps a
/// kick near 24 MiB.
const PRIMS_PER_KICK_MAX: u32 = 1_500_000;
/// `true`: DMA only the prefix of a uniform block the compiled shader reads
/// (`ShcShader::uniform_sh_dwords`). Off: the count the compiler reports is
/// not a bound on what the shader reads -- Qt Quick 3D's post-processing
/// vertex shader reports 64 dwords of a 100-dword block and reads its
/// transform from dword 64 on, and the truncated block left the transform
/// zero, so the pass drew nothing (sceneeffects rendered a black view).
const PVR_BACKEND_UNIFORM_PREFIX: bool = false;
/// The default arenas, measured
/// (docs/notes/pvr-render-pool.md, the frame-set run):
/// glmark2's largest frame on the AM62P used 325896 bytes of PDS and 516768 of
/// GENERAL. 768 KiB and 1024 KiB are 2.4 and 2.0 times that, so its frames are
/// not split. With 4 sets that is 7488 KiB of the render pool, where
/// 4 x (4 MiB + 1 MiB) took 20800 KiB.
const ARENA_PDS_BYTES: u32 = 768 * 1024;
const ARENA_GEN_BYTES: u32 = 1024 * 1024;
/// The largest arenas [`pvr_backend_set_frame_arenas`] accepts: the sizes
/// the backend built before the measurement (a Slint dashboard's ~130 draws
/// in one kick was the reason, above).
const ARENA_PDS_MAX: u32 = 1024 * 1024;
const ARENA_GEN_MAX: u32 = 4096 * 1024;

/// The frame sets a backend init builds ([`pvr_backend_set_frame_arenas`]):
/// how many, and each one's GENERAL and PDS arena bytes. The defaults are
/// the constants above; a smaller configuration takes less of the render
/// pool (docs/notes/pvr-render-pool.md, the frame sets are
/// 20.3 MiB of the fixed use).
#[derive(Clone, Copy)]
struct ArenaCfg {
    sets: usize,
    gen_bytes: u32,
    pds_bytes: u32,
}

static ARENA_CFG: Global<ArenaCfg> =
    Global::new(ArenaCfg { sets: PVR_BACKEND_FRAME_SETS, gen_bytes: ARENA_GEN_BYTES, pds_bytes: ARENA_PDS_BYTES });

/// Why a frame had no room for a draw ([`EFRAME_FULL`]), named in the
/// refusal line of a draw that does not fit an empty frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FullCause {
    None,
    GenArena,
    PdsArena,
    VdmStream,
    DbiasTable,
    ScissorTable,
}

impl FullCause {
    fn name(self) -> &'static str {
        match self {
            FullCause::None => "an unnamed limit",
            FullCause::GenArena => "the general arena",
            FullCause::PdsArena => "the pds arena",
            FullCause::VdmStream => "the vdm stream",
            FullCause::DbiasTable => "the depth-bias table",
            FullCause::ScissorTable => "the scissor table",
        }
    }
}

/// The cause of the last [`EFRAME_FULL`] (single-threaded by contract).
static FULL_CAUSE: Global<FullCause> = Global::new(FullCause::None);

fn frame_full(cause: FullCause) -> i32 {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *FULL_CAUSE.get() = cause };
    -EFRAME_FULL
}
const VDM_STREAM_BYTES: u32 = 64 * 1024;
/// PDS data/code segment alignment (self-test pds_put).
const PDS_ALIGN: u32 = 128;
const PPP_ALIGN: u32 = 16;
const MAX_DRAWS_PER_FRAME: u32 = 1024;
/// Slots of [`Backend::pds_seen`], direct-mapped by the top bits of
/// [`pds_hash`].
const PDS_SEEN_SLOTS: usize = 32;
/// The longest segment a slot holds: a vertex-fetch data segment, the longest
/// a draw puts. The slots take 18 KB of the backend's own (cached) state.
const PDS_SEEN_WORDS: usize = VDATA_DWORDS;
const _: () = assert!(
    PDS_SEEN_SLOTS.is_power_of_two()
        && VCODE_DWORDS <= PDS_SEEN_WORDS
        && CDATA_DWORDS + CCODE_DWORDS <= PDS_SEEN_WORDS
        && DMA_DATA_DWORDS <= PDS_SEEN_WORDS
        && DMA_CODE_DWORDS <= PDS_SEEN_WORDS
);

/// A PDS program (or one segment of one) the open frame's PDS arena already
/// holds: at `off` in the arena, `bytes` long, its words hashing to `hash`
/// ([`pds_put`]). `bytes` 0: an empty slot. `words` is a copy of what was put
/// there, to compare with instead of the arena, which the boards map Normal
/// non-cacheable.
struct PdsSeen {
    off: u32,
    bytes: u32,
    hash: u32,
    words: [u32; PDS_SEEN_WORDS],
}

/// Entries of each of [`Backend::kick_once`] and [`Backend::coeff_once`]:
/// the (program, variant, sample rate) combinations one frame draws with
/// before the oldest is generated again.
const PDS_ONCE_SLOTS: usize = 16;

/// Off: every draw generates its kick-USC and coefficient programs
/// ([`pvr_backend_set_pds_once`]). A test switch, not a `PVR_BACKEND_OPT_*`.
static PDS_ONCE_OFF: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// A fragment kick-USC PDS program the open frame holds, by everything
/// `pvr_pds_render_kick_usc_program` reads: the FS code's heap offset, its
/// temps and the sample rate. `end` (arena-relative, past its words) 0: an
/// empty slot.
#[derive(Clone, Copy)]
struct KickOnce {
    usc_off: u32,
    temps: u32,
    rate: u32,
    /// The program's PDS heap offset (what the draw points at).
    off: u32,
    end: u32,
}

impl KickOnce {
    const ZERO: KickOnce = KickOnce { usc_off: 0, temps: 0, rate: 0, off: 0, end: 0 };
}

/// A coefficient (DOUTI) PDS program the open frame holds, by everything
/// `pvr_pds_render_coeff_program` reads: the W/Z/point-coord flags and the
/// varyings as iterated (`s.cv`). `end` as in [`KickOnce`]; a program
/// without code takes no bytes and keeps `end` 0 with `used` set.
#[derive(Clone, Copy)]
struct CoeffOnce {
    used: bool,
    flags: u32,
    nv: u32,
    cv: [PvrPdsCoeffVarying; PVR_PDS_COEFF_MAX_VARYINGS as usize],
    info: PvrPdsCoeffInfo,
    off: u32,
    end: u32,
}

impl CoeffOnce {
    const ZERO: CoeffOnce = CoeffOnce {
        used: false,
        flags: 0,
        nv: 0,
        cv: [PvrPdsCoeffVarying::ZERO; PVR_PDS_COEFF_MAX_VARYINGS as usize],
        info: PvrPdsCoeffInfo {
            data_size_dw: 0,
            code_size_dw: 0,
            coeff_dwords: 0,
            pds_varyingsize: 0,
            usc_varyingsize: 0,
        },
        off: 0,
        end: 0,
    };

    fn holds(&self, flags: u32, cv: &[PvrPdsCoeffVarying]) -> bool {
        self.used
            && self.flags == flags
            && self.nv as usize == cv.len()
            && self.cv[..cv.len()]
                .iter()
                .zip(cv)
                .all(|(a, b)| a.components == b.components && a.interp == b.interp && a.vtxout_off == b.vtxout_off)
    }
}

/// A vertex-fetch PDS program kept by its layout (docs/notes/pvr-draw-pds.md):
/// everything `pvr_pds_render_vertex_program_ids_base` reads but the stream
/// addresses. It is generated once, with the first draw's addresses; a later
/// draw of the layout copies its data words and patches only the addresses
/// in ([`patch_vertex_addresses`]), as Mesa's driver does with
/// stream_patch_offsets. The words depend on the key alone, so an entry holds
/// across frames. Its code goes into each frame's PDS arena once
/// (`code_off`, `code_end` as `end` in [`KickOnce`]; forgotten with the
/// arena's bytes, [`pds_once_forget`]).
#[derive(Clone, Copy)]
struct VtxLayout {
    used: bool,
    /// The generator's scalar inputs ([`vtx_layout_head`]).
    head: [u32; 6],
    /// Each stream but its address ([`stream_layout`]).
    streams: [[u32; 5]; PVR_PDS_VERTEX_MAX_STREAMS as usize],
    /// The stream addresses `data` was generated with.
    addrs: [u64; PVR_PDS_VERTEX_MAX_STREAMS as usize],
    info: PvrPdsRenderVertexInfo,
    data: [u32; VDATA_DWORDS],
    code: [u32; VCODE_DWORDS],
    /// The code's PDS heap offset in the open frame and the arena offset its
    /// words end at; `code_end` 0: not put in this frame.
    code_off: u32,
    code_end: u32,
}

/// The slots of [`Backend::vtx_layouts`]: the (vertex program, layout)
/// pairs a frame draws with, kept across frames; when full, the oldest is
/// replaced.
const VTX_LAYOUT_SLOTS: usize = 16;

/// The scalar inputs of the vertex-fetch generator ([`VtxLayout::head`]):
/// the vertex program's USC heap offset and temps, the gl_VertexID and
/// gl_InstanceID registers (the latter with its base-to-streams flag), the
/// base instance and the stream count.
fn vtx_layout_head(usc_off: u32, temps: u32, vid_reg: u32, iid_reg: u32, base: u32, nstreams: usize) -> [u32; 6] {
    [usc_off, temps, vid_reg, iid_reg, base, nstreams as u32]
}

/// A stream's inputs to the generator but its address.
fn stream_layout(st: &PvrPdsVertexStream) -> [u32; 5] {
    [st.stride, st.dma_size, st.dst_reg, st.per_instance, st.divisor]
}

impl VtxLayout {
    const ZERO: VtxLayout = VtxLayout {
        used: false,
        head: [0; 6],
        streams: [[0; 5]; PVR_PDS_VERTEX_MAX_STREAMS as usize],
        addrs: [0; PVR_PDS_VERTEX_MAX_STREAMS as usize],
        info: PvrPdsRenderVertexInfo {
            data_size_dw: 0,
            code_size_dw: 0,
            temps_used: 0,
            vdm_pds_data_size_units: 0,
            vdm_pds_temp_size_units: 0,
            vdm_usc_unified_size_units: 0,
            stream_addr_count: 0,
            stream_addr_dw: [0; PVR_PDS_VERTEX_MAX_STREAMS as usize],
        },
        data: [0; VDATA_DWORDS],
        code: [0; VCODE_DWORDS],
        code_off: 0,
        code_end: 0,
    };

    /// Whether this entry is the program of `head` ([`vtx_layout_head`])
    /// and the layout of `streams`.
    fn holds(&self, head: &[u32; 6], streams: &[PvrPdsVertexStream]) -> bool {
        self.used
            && self.head == *head
            && self.streams[..streams.len()].iter().zip(streams).all(|(l, st)| *l == stream_layout(st))
    }
}

/// Whether a program the generator wrote (`info`, for `nstreams` streams)
/// can be kept and patched: it named each stream's address word inside the
/// data segment, and its words fit [`VtxLayout`].
fn vertex_program_patchable(info: &PvrPdsRenderVertexInfo, nstreams: usize) -> bool {
    let data = info.data_size_dw as usize;
    info.stream_addr_count as usize == nstreams
        && data <= VDATA_DWORDS
        && info.code_size_dw as usize <= VCODE_DWORDS
        && info.stream_addr_dw[..nstreams].iter().all(|&dw| usize::from(dw) + 1 < data)
}

/// Move the stream addresses of a vertex-fetch data segment from `from` to
/// `to`. Each address word is the address with the SLC mode bits ORed in
/// above it (pvr_pds.c, pvr_pds_write_dma_address), so the bits that differ
/// are the addresses' own: the word becomes `word ^ (from ^ to)`.
/// `info` is [`vertex_program_patchable`].
fn patch_vertex_addresses(data: &mut [u32], info: &PvrPdsRenderVertexInfo, from: &[u64], to: &[u64]) {
    #[cfg(test)]
    VTX_PATCHES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    patch_address_words(data, &info.stream_addr_dw, from.iter().copied(), to.iter().copied());
}

/// [`patch_vertex_addresses`]' words: the address whose low half is at
/// dword `at[k]` goes from the k-th of `from` to the k-th of `to`.
#[inline]
fn patch_address_words(data: &mut [u32], at: &[u16], from: impl Iterator<Item = u64>, to: impl Iterator<Item = u64>) {
    for ((&dw, a), b) in at.iter().zip(from).zip(to) {
        let delta = a ^ b;
        if let Some(w) = data.get_mut(usize::from(dw)..usize::from(dw) + 2) {
            w[0] ^= delta as u32;
            w[1] ^= (delta >> 32) as u32;
        }
    }
}

/// How many data segments [`patch_vertex_addresses`] patched, for the unit
/// tests.
#[cfg(test)]
static VTX_PATCHES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

const DMA_KICKS: usize = PVR_PDS_DMA_MAX_KICKS as usize;
/// The words `pvr_pds_render_dma_program` documents for its most kicks.
const DMA_DATA_DWORDS: usize = 3 * DMA_KICKS;
const DMA_CODE_DWORDS: usize = DMA_KICKS + 1;

/// A common-store DMA program (descriptors, uniforms) kept by its shape
/// (docs/notes/pvr-draw-pds.md): the kick count and each kick's dwords and
/// destination, everything `pvr_pds_render_dma_program` reads but the
/// addresses. As a [`VtxLayout`], it is generated once, a later draw patches
/// its own addresses into the data words, it holds across frames, and its
/// code goes into each frame's PDS arena once.
#[derive(Clone, Copy)]
struct DmaShape {
    /// The kicks `data` was generated with (their addresses are what a
    /// patch starts from); `nkicks` 0: an empty slot.
    nkicks: usize,
    kicks: [PvrPdsDmaKick; DMA_KICKS],
    /// As in [`VtxLayout`].
    code_off: u32,
    code_end: u32,
    info: PvrPdsRenderDmaInfo,
    data: [u32; DMA_DATA_DWORDS],
    code: [u32; DMA_CODE_DWORDS],
}

/// The slots of [`Backend::dma_shapes`], shared by the two stages and kept
/// across frames; when full, the oldest is replaced.
const DMA_SHAPE_SLOTS: usize = 16;

impl DmaShape {
    const ZERO: DmaShape = DmaShape {
        nkicks: 0,
        kicks: [PvrPdsDmaKick::ZERO; DMA_KICKS],
        code_off: 0,
        code_end: 0,
        info: PvrPdsRenderDmaInfo {
            data_size_dw: 0,
            code_size_dw: 0,
            temps_used: 0,
            addr_count: 0,
            addr_dw: [0; DMA_KICKS],
        },
        data: [0; DMA_DATA_DWORDS],
        code: [0; DMA_CODE_DWORDS],
    };

    /// The program of `kicks`, from the generator; `None` when it refuses.
    fn generate(kicks: &[PvrPdsDmaKick]) -> Option<DmaShape> {
        if kicks.is_empty() {
            return None;
        }
        let mut p = DmaShape { nkicks: kicks.len(), ..DmaShape::ZERO };
        p.kicks.get_mut(..kicks.len())?.copy_from_slice(kicks);
        // SAFETY: data/code have the sizes the generator documents for up to
        // PVR_PDS_DMA_MAX_KICKS kicks; kicks.len() is within that (above).
        let rc = unsafe {
            pvr_pds_render_dma_program(
                kicks.as_ptr(),
                kicks.len() as u32,
                0,
                p.data.as_mut_ptr(),
                p.code.as_mut_ptr(),
                &mut p.info,
            )
        };
        (rc == 0).then_some(p)
    }

    /// Whether this entry is the program of `kicks` but for the addresses.
    fn holds(&self, kicks: &[PvrPdsDmaKick]) -> bool {
        self.nkicks != 0
            && self.nkicks == kicks.len()
            && self.kicks[..self.nkicks]
                .iter()
                .zip(kicks)
                .all(|(a, b)| a.dwords == b.dwords && a.dest_offset == b.dest_offset)
    }

    /// Whether the program can be kept and patched: the generator named each
    /// kick's address word inside the data segment.
    fn patchable(&self) -> bool {
        let data = self.info.data_size_dw as usize;
        self.info.addr_count as usize == self.nkicks
            && data <= DMA_DATA_DWORDS
            && self.info.code_size_dw as usize <= DMA_CODE_DWORDS
            && self.info.addr_dw[..self.nkicks].iter().all(|&dw| usize::from(dw) + 1 < data)
    }

    /// The data words with the addresses of `kicks`, which this entry
    /// [`holds`](DmaShape::holds).
    fn data_for(&self, kicks: &[PvrPdsDmaKick]) -> [u32; DMA_DATA_DWORDS] {
        let mut data = self.data;
        let addr = |k: &PvrPdsDmaKick| k.address;
        patch_address_words(
            &mut data,
            &self.info.addr_dw,
            self.kicks[..self.nkicks].iter().map(addr),
            kicks.iter().map(addr),
        );
        data
    }
}

/// A draw's common-store DMA program in the open frame's PDS arena
/// ([`put_dma_program`]).
struct DmaPut {
    data_off: u32,
    code_off: u32,
    temps: u32,
    data_dw: usize,
    data: [u32; DMA_DATA_DWORDS],
}

enum DmaFail {
    /// The generator refused the kicks.
    Refused,
    /// The arena's answer ([`pds_put`]).
    Put(i32),
}

/// The packed words of one block as the last draw had them, by every input
/// of its builder but the PDS data offset: that one moves with every draw and
/// is set in the one word the builder says holds it ([`PvrOffsetWord`]). The
/// words are a function of the key and the offset alone. `n` 0: nothing kept.
#[derive(Clone, Copy)]
struct KeptWords<const K: usize, const N: usize> {
    n: usize,
    key: [u32; K],
    words: [u32; N],
    at: PvrOffsetWord,
}

impl<const K: usize, const N: usize> KeptWords<K, N> {
    const ZERO: KeptWords<K, N> = KeptWords { n: 0, key: [0; K], words: [0; N], at: PvrOffsetWord { dw: 0, mask: 0 } };

    /// The block for `key` and `data_off` into `out`, and its dwords. `None`:
    /// other inputs, or an offset its field does not hold (the builder
    /// refuses the draw then).
    fn copy_to(&self, key: &[u32; K], data_off: u32, out: &mut [u32]) -> Option<usize> {
        if self.n == 0 || data_off & !self.at.mask != 0 || self.key != *key {
            return None;
        }
        let out = out.get_mut(..self.n)?;
        out.copy_from_slice(&self.words[..self.n]);
        let w = out.get_mut(self.at.dw as usize)?;
        *w = *w & !self.at.mask | data_off;
        Some(self.n)
    }

    fn keep(&mut self, key: &[u32; K], words: &[u32], at: PvrOffsetWord) {
        if let Some(w) = self.words.get_mut(..words.len()) {
            w.copy_from_slice(words);
            (self.n, self.key, self.at) = (words.len(), *key, at);
        }
    }
}

/// The state words of the last draw ([`KeptWords`]): the PPP block, the
/// terminate block behind it (no PDS offset: a function of the target's
/// size), and the VDM's PDS and VDM state blocks. A generator that names no
/// offset word (the host tests' stand-ins) builds all four at every draw.
struct KeptState {
    ppp: KeptWords<PPP_KEY_DWORDS, { PVR_PPP_BLOCK_MAX_DWORDS as usize }>,
    term: KeptWords<2, 3>,
    pds: KeptWords<4, 3>,
    vdm: KeptWords<6, 5>,
}

impl KeptState {
    const ZERO: KeptState =
        KeptState { ppp: KeptWords::ZERO, term: KeptWords::ZERO, pds: KeptWords::ZERO, vdm: KeptWords::ZERO };
}

const PPP_STATE_DWORDS: usize = size_of::<PvrPppState>() / 4;
const PPP_KEY_DWORDS: usize = PPP_STATE_DWORDS + 8;

/// The PPP block's inputs but its data offset, floats as their bits (the
/// viewport is handed over so).
fn ppp_key(fi: &PvrPppFragInputs, st: &PvrPppState) -> [u32; PPP_KEY_DWORDS] {
    let PvrPppFragInputs {
        pixel_program_code_offset,
        texture_program_code_offset,
        texture_program_data_offset: _,
        texture_program_data_size_bytes,
        texture_program_temps,
        shared_reg_count,
        isp_userpass,
        passtype,
        varying_program_code_offset,
        data_word: _,
    } = *fi;
    let mut key = [0u32; PPP_KEY_DWORDS];
    let (s, f) = key.split_at_mut(PPP_STATE_DWORDS);
    // SAFETY: PvrPppState is repr(C) of 4-byte integers alone (ffi.rs pins
    // each field's offset and the size: no padding), so it reads as words.
    s.copy_from_slice(unsafe { &*(st as *const PvrPppState).cast::<[u32; PPP_STATE_DWORDS]>() });
    f.copy_from_slice(&[
        pixel_program_code_offset,
        texture_program_code_offset,
        texture_program_data_size_bytes,
        texture_program_temps,
        shared_reg_count,
        isp_userpass,
        passtype as u32,
        varying_program_code_offset,
    ]);
    key
}

/// The PDS state block's inputs but its data offset.
fn pds_state_key(ps: &PvrVdmPdsState) -> [u32; 4] {
    let PvrVdmPdsState {
        pds_data_offset: _,
        pds_code_offset,
        pds_data_size_bytes,
        pds_temps,
        usc_common_size_bytes,
        data_word: _,
    } = *ps;
    [pds_code_offset, pds_data_size_bytes, pds_temps, usc_common_size_bytes]
}

/// The VDM state block's inputs but its data offset.
fn vdm_state_key(vs: &PvrVdmVsState) -> [u32; 6] {
    let PvrVdmVsState {
        vs_pds_data_offset: _,
        vs_pds_code_offset,
        vs_pds_data_size_bytes,
        vs_pds_temps,
        vs_output_size_bytes,
        vs_input_size_bytes,
        flatshade_control,
        data_word: _,
    } = *vs;
    [
        vs_pds_code_offset,
        vs_pds_data_size_bytes,
        vs_pds_temps,
        vs_output_size_bytes,
        vs_input_size_bytes,
        flatshade_control,
    ]
}

/* worst case one draw records: vertex/kick/coeff/DMA/VS-uniform PDS programs
 * (each PDS_ALIGN-padded), PPP block + terminate + descriptors + index copy,
 * and the VDM blocks (PDS state 3 + PPP 2 + VDM 5 + 2 index lists 6 + 3) */
const PDS_PER_DRAW_MAX: u32 = 8 * 1024;
/// Two 1536-dword uniform snapshots + staged attributes: the headroom
/// draw_part asks of a frame that already has draws, not a bound on a draw.
/// A stage array with uniform blocks (up to MAX_STAGE_UNIFORM_DWORDS, its
/// blocks read by `ld` from the snapshot) that then does not fit gets
/// -EFRAME_FULL and is retried on a fresh frame
/// (docs/notes/pvr-ubo-memory-load.md §8.2).
const GEN_PER_DRAW_MAX: u32 = 16 * 1024;
const VDM_PER_DRAW_MAX: u32 = 24;
/// How long a kick may take before the wait gives up. A heavy Quick 3D frame
/// on this GPU -- screen-space reflections, a runtime-loaded model, an IBL
/// material at 1024x600 -- takes well over a second, and a few take several:
/// at 3 s the wait returned while the GPU was still working, the frame set was
/// reused underneath it and the picture never arrived. A hang is reported late
/// rather than a slow frame reported as a hang.
const WAIT_MS: u32 = 20000;
/// Size of the per-set static PDS page.
const PDS_STATIC_BYTES: u32 = 4096;

/* ---- Mesa's csbgen packers (src/pvr/csbgen.rs) ------------------------- */
/// Packs one csbgen structure into its `$n` dwords: Mesa's `pvr_csb_pack`
/// (src/imagination/vulkan/pvr_csb.h), over the generated `ROGUE_*_pack()`
/// (driver/src/pvr/generated/csbgen/rogue/, build.rs compiles the wrappers).
macro_rules! csb_pack {
    ($pack:ident, $n:literal, $v:expr) => {{
        let mut dw = [0u32; $n];
        let v = $v;
        // SAFETY: the packer reads one initialised structure and writes its
        // `_length` dwords, which is `$n` (the bindings carry the lengths of
        // the generated header; csb_pack_lengths pins them).
        unsafe { csb::$pack(dw.as_mut_ptr().cast(), &v) };
        dw
    }};
}

/// Two packed dwords as the 64-bit register value the render kick carries.
const fn dw64(dw: [u32; 2]) -> u64 {
    dw[0] as u64 | (dw[1] as u64) << 32
}

/// A device address for an address field.
const fn dev_addr(addr: u64) -> csb::pvr_dev_addr_t {
    csb::pvr_dev_addr_t { addr }
}

/* ---- the fragment registers: Mesa's values for this core ----------------- */
/// Output registers a pixel has: four, this core having no
/// `eight_output_registers` feature (DDK rgxconfig_km_36.V.104.796.h, Mesa
/// `rogue_get_max_output_regs_per_pixel`).
const PVR_BACKEND_MAX_OUT_REGS: u32 = 4;
/// The BXS-4-64's partition count (Mesa common/device_info/bxs-4-64.h
/// `max_partitions`).
const BXS_MAX_PARTITIONS: u32 = 16;

/// CR_USC_PIXEL_OUTPUT_CTRL as Mesa's `pvr_arch_setup_tiles_in_flight`
/// (vulkan/pvr_arch_job_common.c) packs it for a pixel of `width`
/// (ROGUE_CR_PIXEL_WIDTH): this core has `usc_pixel_partition_mask`, so the
/// partition mask is every partition, `(1 << max_partitions) - 1`, and
/// `enable_4th_partition` stays clear. With the four output registers a
/// pixel has here (4REGISTERS) that is 0x0007_fff9, the value the DDK
/// capture had.
fn usc_pixel_output_ctrl(width: u32) -> u32 {
    csb_pack!(
        ROGUE_CR_USC_PIXEL_OUTPUT_CTRL_pack,
        1,
        csb::ROGUE_CR_USC_PIXEL_OUTPUT_CTRL {
            partition_mask: (1 << BXS_MAX_PARTITIONS) - 1,
            enable_4th_partition: false,
            width,
        }
    )[0]
}

/// The USC's reserved partition store, in dwords: what Mesa reads as
/// `pvr_device_runtime_info.total_reserved_partition_size` (the kernel's
/// answer; the DDK firmware here reserves 8192 dwords). Not a Mesa value.
const RESERVED_PARTITION_DWORDS: u32 = 8192;

/// The output registers a pixel has under CR_USC_PIXEL_OUTPUT_CTRL.width
/// (ROGUE_CR_PIXEL_WIDTH: 0: 2, 1: 4, 2: 8, 3: 1).
fn pixel_width_regs(width: u32) -> u32 {
    match width & 3 {
        csb::ROGUE_CR_PIXEL_WIDTH_2REGISTERS => 2,
        csb::ROGUE_CR_PIXEL_WIDTH_4REGISTERS => 4,
        csb::ROGUE_CR_PIXEL_WIDTH_8REGISTERS => 8,
        _ => 1,
    }
}

/// Tiles in flight for a frame of `samples` whose pixels have `pixel_regs`
/// output registers (the width CR_USC_PIXEL_OUTPUT_CTRL says), as Mesa's
/// `pvr_arch_setup_tiles_in_flight` (vulkan/pvr_arch_job_common.c, Mesa
/// 26.2.1, MIT) computes it for the BXS-4-64 (common/device_info/bxs-4-64.h:
/// isp_samples_per_pixel 4, 16x16 tiles, max_partitions 16,
/// isp_max_tiles_in_flight 6, usc_min_output_registers_per_pix 2, one raster
/// pipe, simple_parameter_format_version 2, paired tiles not requested). A
/// tile takes a USC partition of `pixel_regs` x samples x 256 dwords, and
/// the ISP may hold no more tiles than the reserved partition store fits.
/// Mesa derives this and the output control's width from the same pixel
/// width; so does this. At the four registers this backend programs that is
/// six tiles at one sample (PIPE(5), the DDK capture's value) and two at 4x.
///
/// It used to take the pixel at two registers whatever the width said, which
/// let the ISP have four 4x tiles in flight against a store that holds two
/// of the partitions the USC then allocates. gl_test 198's 4x picture --
/// 1024 alpha-to-coverage triangles over 64x64 pixels, 64 objects a 16x16
/// tile -- locked the fragment DM up on the AM62P with no USC slot in use
/// and no page fault (firmware: DM3 timed out, phase count 0; HWR type
/// UNKNOWNFAILURE), twice, both pictures lost (records/am62p/
/// 20261010-1515-c196-198-452d6c31-e85a4597). dEQP's same picture over
/// 256x256 (four objects a tile) passed with the same words, as
/// gl_test 16's one 4x triangle does: the over-commit needs objects enough
/// a tile. Nothing else in the 4x kick contradicts another of its words or
/// Mesa's sizing (HWRT, ZLS extents). With today's tile count case 198
/// passes on the board, both pictures and no GPU reset
/// (tools/cts/log/2026-12-30-am62p-gltest-71b4dafc). That is what is shown;
/// that the over-commit caused the lockup is inferred, as no run changed
/// only the tile count.
///
/// `fs_shared_dw`, the most shared registers a fragment program of the frame
/// takes, caps the tiles further ([`fs_shared_tiles_in_flight`]), as Mesa
/// takes the minimum of the two.
fn isp_tiles_in_flight(samples: u32, pixel_regs: u32, fs_shared_dw: u32) -> u32 {
    const USC_MIN_OUTPUT_REGS: u32 = 2; /* usc_min_output_registers_per_pix */
    const TILE_DWORDS: u32 = 16 * 16; /* tile_size_x * tile_size_y */
    let width = pixel_regs.max(USC_MIN_OUTPUT_REGS).next_power_of_two();
    let partition = width * samples.clamp(1, 4) * TILE_DWORDS;
    let usable = RESERVED_PARTITION_DWORDS.min(partition * BXS_MAX_PARTITIONS);
    let partitions_available = BXS_MAX_PARTITIONS.min(usable / partition);
    /* one phantom (num_raster_pipes): the USC's tiles are the partitions,
     * the ISP's at most isp_max_tiles_in_flight of them (version 2 caps the
     * total by the partitions again, which changes nothing here) */
    ISP_MAX_TILES_IN_FLIGHT.min(partitions_available).min(fs_shared_tiles_in_flight(fs_shared_dw)).max(1)
}

/// The BXS-4-64's `isp_max_tiles_in_flight` (Mesa
/// common/device_info/bxs-4-64.h).
const ISP_MAX_TILES_IN_FLIGHT: u32 = 6;

/// The tiles in flight the common store has room for when the largest
/// fragment program takes `fs_shared_dw` shared registers, as Mesa's
/// `pvr_arch_calc_fscommon_size_and_tiles_in_flight` (vulkan/pvr_arch_device.c,
/// Mesa 26.2.1, MIT) computes it for the BXS-4-64 (common/device_info/
/// bxs-4-64.h: s8xe with one raster pipe, so one allocation a tile; ERN 38748,
/// so no spare one): the available shared registers over twice the count, the
/// double being Mesa's margin for fragmentation. The count is in whole units
/// of 16, as the PPP state allocates it, and 0 is no cap. Six tiles up to 592
/// registers, then 5 from 608, 4 from 720, 3 from 912, 2 from 1200 and 1 from
/// 1808.
fn fs_shared_tiles_in_flight(fs_shared_dw: u32) -> u32 {
    const AVAILABLE_SHAREDS: u32 = 7168; /* reserved_shared_size - max_coeffs */
    const FRAGMENTATION: u32 = 2;
    const SHARED_UNIT: u32 = 16; /* TA_STATE_PDS_SIZEINFO2.usc_sharedsize */
    if fs_shared_dw == 0 {
        return ISP_MAX_TILES_IN_FLIGHT;
    }
    let size = fs_shared_dw.next_multiple_of(SHARED_UNIT);
    (AVAILABLE_SHAREDS / (size * FRAGMENTATION)).clamp(1, ISP_MAX_TILES_IN_FLIGHT)
}

/// CR_ISP_CTL as Mesa's `pvr_render_job_ws_fragment_state_init`
/// (vulkan/pvr_arch_job_render.c) packs it: `sample_pos`, `process_empty_tiles`
/// (every render here wants its empty tiles stored), `skip_init_hdrs` from
/// `gpu_multicore_support` (bxs-4-64.h has it; Mesa clears it again under
/// quirks 72168/72463 -- both set for 36.53.104.796 -- when the render is at
/// most two tiles wide and its tile-group row count is odd; that is NOT
/// applied here, so a target 32 px wide or less keeps the bit where Mesa
/// clears it: a divergence from Mesa kept to keep today's bytes, an open
/// question), `dbias_is_int` for an integer ZLS format
/// on a core with ERN 42307, and `pipe_enable` = tiles in flight - 1
/// ([`isp_tiles_in_flight`] for the frame's samples, pixel width and largest
/// fragment shared-register count).
/// 0x8003_5000 at one sample, 0x8003_1000 at 4x, with four registers a pixel
/// and at most 592 shared registers.
fn isp_ctl(samples: u32, pixel_regs: u32, fs_shared_dw: u32, dbias_is_int: bool) -> u32 {
    csb_pack!(
        ROGUE_CR_ISP_CTL_pack,
        1,
        csb::ROGUE_CR_ISP_CTL {
            skip_init_hdrs: true,
            process_empty_tiles: true,
            sample_pos: true,
            dbias_is_int,
            pipe_enable: isp_tiles_in_flight(samples, pixel_regs, fs_shared_dw) - 1,
            ..Default::default()
        }
    )[0]
}

/// CR_ISP_AA.mode for a frame of `samples`.
fn isp_aa(samples: u32) -> u32 {
    let mode = match samples {
        4 => csb::ROGUE_CR_ISP_AA_MODE_TYPE_AA_4X,
        2 => csb::ROGUE_CR_ISP_AA_MODE_TYPE_AA_2X,
        _ => csb::ROGUE_CR_ISP_AA_MODE_TYPE_AA_NONE,
    };
    csb_pack!(ROGUE_CR_ISP_AA_pack, 1, csb::ROGUE_CR_ISP_AA { mode })[0]
}

/// CR_ISP_BGOBJVALS as Mesa packs it (pvr_arch_job_render.c): `mask` always
/// set, the clear stencil. `enablebgtag` stays clear: enabling it locked the
/// TA on a split frame, and loads use a quad.
fn isp_bgobjvals(stencil: u8) -> u32 {
    csb_pack!(
        ROGUE_CR_ISP_BGOBJVALS_pack,
        1,
        csb::ROGUE_CR_ISP_BGOBJVALS { enablebgtag: false, mask: true, stencil: stencil as u32 }
    )[0]
}
/// PDS DOUTU sample rate (pvr_rogue_pds_defs.h): the fragment program runs
/// once per pixel (INSTANCE) or once per covered sample (FULL).
const PDS_DOUTU_SAMPLE_RATE_INSTANCE: u32 = 0;
const PDS_DOUTU_SAMPLE_RATE_FULL: u32 = 2;
/// The rate a draw's fragment program runs at in a frame of `samples`.
///
/// At INSTANCE rate on a multisampled target the program runs once for the
/// pixel and its output goes to every sample the primitive covers. That is
/// right for a program that only writes, but a program that reads the pixel
/// (blending, lowered into the shader, or a colour mask keeping channels)
/// reads ONE sample's colour and writes the combination to all the covered
/// ones: along an edge the samples another primitive owns take this one's
/// blend of that other colour, which is the 4x config's blend failures and
/// the "overlapping fragments" of rasterization.fill_rules (additive
/// blending over a shared edge). Mesa's pvr runs every fragment program at
/// FULL rate when the rasterization has more than one sample
/// (pvr_arch_cmd_buffer.c setup_pds_fragment_program); here only the
/// programs that read the pixel do, which keeps the plain draws at one
/// invocation per pixel.
///
/// A program with the kill epilogue (`uses_discard`: its own discards, or
/// compiled for the sample state) runs per sample too: the epilogue kills
/// the sample `SR_SAMP_NUM` names when the sample mask, alpha to coverage
/// or the ISP's coverage leave it out, and once per pixel that is sample 0
/// deciding for the whole pixel.
fn fs_sample_rate(samples: u32, per_sample: bool) -> u32 {
    if samples > 1 && per_sample {
        PDS_DOUTU_SAMPLE_RATE_FULL
    } else {
        PDS_DOUTU_SAMPLE_RATE_INSTANCE
    }
}

/// pco's `PVR_FS_META_SAMPLE_MASK` field of the control word
/// (`src/imagination/common/pvr_iface.h`): bits 9..24.
const FS_META_SAMPLE_MASK_SHIFT: u32 = 9;
const FS_META_SAMPLE_MASK_BITS: u32 = 0xffff << FS_META_SAMPLE_MASK_SHIFT;
/// `PVR_FS_META_ALPHA_TO_COVERAGE`: bit 25.
const FS_META_ALPHA_TO_COVERAGE: u32 = 1 << 25;

/// The per-draw control word a program with the kill epilogue reads: the
/// default (every sample, no alpha to coverage, no alpha to one) with the
/// draw's sample mask and alpha-to-coverage bit on a multisampled frame, as
/// Mesa's pvr fills it (pvr_arch_cmd_buffer.c: `ms.sample_mask <<
/// PVR_FS_META_SAMPLE_MASK_OFFSET`, the alpha-to-coverage bit). A frame of
/// one sample keeps the default: GL ignores both there (ES 2.0 4.1.3).
fn fs_meta_word(samples: u32, d: &GlesDraw) -> u32 {
    if samples <= 1 {
        return SHC_FS_META_DEFAULT;
    }
    let full = (1u32 << samples.min(16)) - 1;
    let mask = u32::from(d.sample_mask) & full;
    (SHC_FS_META_DEFAULT & !FS_META_SAMPLE_MASK_BITS & !FS_META_ALPHA_TO_COVERAGE)
        | mask << FS_META_SAMPLE_MASK_SHIFT
        | if d.alpha_to_coverage { FS_META_ALPHA_TO_COVERAGE } else { 0 }
}
/* ISP Z load/store: depth/stencil kept in memory across kicks. The buffer is
 * packed D24S8 (cr.xml ZLS_FORMAT_TYPE 24BITINT, 4 bytes/pixel), laid out in
 * whole ZLS tiles (Mesa aligns the image to the ZLS tile size when it has
 * no zls_subtile feature, as BXS-4-64). The background depth is then a 24-bit
 * unorm (Mesa pvr_arch_job_render.c ISP_BGOBJDEPTH for 24BITINT). */
/// The tile the ISP's Z load/store works in: the 16x16 screen tile doubled,
/// because this core has `simple_internal_parameter_format` version 2
/// (`rogue_get_zls_tile_size_xy`). A depth/stencil buffer aligned to 16 is
/// short of what the ISP then writes, and the store runs off the end of it.
const ZLS_TILE: u32 = 32;

/// CR_ISP_ZLSCTL for a packed D24S8 buffer of `tiles_x` x `tiles_y` ISP
/// tiles (the extents are tiles - 1, ten bits each): both halves stored
/// every kick (`forcezstore`), loaded when the buffer holds a previous
/// kick's values (`forcezload` with either), 24BITINT both ways (Mesa
/// pvr_arch_job_render.c, `pvr_frag_state_stream_init` for this format).
#[cfg(test)] // the csbgen test's name for the storing word; the backend calls isp_zlsctl_stores
fn isp_zlsctl(tiles_x: u32, tiles_y: u32, load_depth: bool, load_stencil: bool) -> u64 {
    isp_zlsctl_stores(tiles_x, tiles_y, load_depth, load_stencil, true)
}

/// [`isp_zlsctl`], with the store halves (`zstoreen`, `sstoreen`,
/// `forcezstore`) on or off: off for a frame whose depth/stencil nothing
/// will read ([`pvr_backend_surface_swapped`]).
fn isp_zlsctl_stores(tiles_x: u32, tiles_y: u32, load_depth: bool, load_stencil: bool, store: bool) -> u64 {
    dw64(csb_pack!(
        ROGUE_CR_ISP_ZLSCTL_pack,
        2,
        csb::ROGUE_CR_ISP_ZLSCTL {
            zlsextent_x_z: (tiles_x - 1) & 0x3ff,
            zlsextent_y_z: (tiles_y - 1) & 0x3ff,
            zloadformat: csb::ROGUE_CR_ZLS_FORMAT_TYPE_24BITINT,
            zstoreformat: csb::ROGUE_CR_ZLS_FORMAT_TYPE_24BITINT,
            zstoreen: store,
            sstoreen: store,
            forcezstore: store,
            zloaden: load_depth,
            sloaden: load_stencil,
            forcezload: load_depth || load_stencil,
            ..Default::default()
        }
    ))
}

/// `CR_ISP_ZLSCTL.zonlyrender`, ORed into [`isp_zlsctl_stores`]'s word for
/// a frame with no colour target. Mesa's pvr sets it for a render with no
/// end-of-tile surface, no fragment side effects and no depth feedback
/// (pvr_arch_cmd_buffer.c:1687-1689, packed at pvr_arch_job_render.c:1005,
/// Mesa 26.2.1, MIT). An ES 2.0 fragment shader has no side effects, and
/// sampling the depth texture being rendered into is a feedback loop GL
/// leaves undefined.
fn isp_zlsctl_zonlyrender() -> u64 {
    dw64(csb_pack!(ROGUE_CR_ISP_ZLSCTL_pack, 2, csb::ROGUE_CR_ISP_ZLSCTL { zonlyrender: true, ..Default::default() }))
}

/// RGXFWIF_CMD3D depth-buffer flag (driver/src/pvr_drv.h
/// PVR_FRAG_FLAGS_DEPTHBUFFER): value from DDK capture; to be derived per
/// Mesa (step 3). Not derivable from Mesa: Mesa submits through the
/// mainline DRM interface (drm_pvr_submit_job, whose fragment flags are
/// the kernel's), and RGXFWIF_CMD3D is a structure of the DDK's user-mode
/// driver, which neither Mesa nor the vendored DDK kernel source defines.
const FRAG_FLAGS_DEPTHBUFFER: u32 = 0x0000_0080;
/// RGXFWIF_CMD3D stencil-buffer flag (PVR_FRAG_FLAGS_STENCILBUFFER): value
/// from DDK capture; to be derived per Mesa (step 3). Not derivable from
/// Mesa, as FRAG_FLAGS_DEPTHBUFFER.
const FRAG_FLAGS_STENCILBUFFER: u32 = 0x0000_0100;
/// RGXFWIF_CMD3D "this render has visibility results" flag: the firmware
/// collects the ISP's visibility-test counts. Mesa's pvrsrvkm firmware
/// interface ROGUE_FWIF_RENDERFLAGS_GETVISRESULTS (pvr_rogue_fwif.h:53-56;
/// set by pvr_arch_srv_job_render.c:750-751 for a job with get_vis_results),
/// in the flag set whose DEPTHBUFFER (0x80) and STENCILBUFFER (0x100) are the
/// two values above the DDK capture gave.
const FRAG_FLAGS_GETVISRESULTS: u32 = 0x0000_0020;
/// Visibility result areas: one per kick in flight that counts, each
/// GLES_QUERY_HANDLES dwords (ISPCTL.visreg = the query handle), 16-byte
/// aligned as ISP_OCLQRY_BASE wants (ROGUE_OQUERY_ALIGN).
const VIS_SLOTS: usize = 8;
const VIS_SLOT_BYTES: usize = GLES_QUERY_HANDLES as usize * 4;
/// Depth/stencil buffers kept at once ([`ds_retention::DS_SLOTS`], shared by
/// every backend): a window surface and every framebuffer object with a
/// depth or stencil attachment wants one. A buffer that holds contents is
/// never given to another target: past this many, or when GPU memory runs
/// out first, a draw is refused by name (`ds_make_room`, `ds_get`).
const PVR_BACKEND_MAX_DS: usize = ds_retention::DS_SLOTS;
/* Depth bias (glPolygonOffset): ISP_DBIAS_BASE points at a table of
 * {constant, slope, clamp} float triples that STATE_ISPDBSC indexes per
 * object. With the 24-bit ZLS format the ISP adds the constant as-is
 * (ISP_CTL.dbias_is_int, ERN 42307 on this GPU), so GL's r * units becomes
 * units / 2^23 (Mesa pvr_calculate_final_depth_bias_contant_factor); with the
 * float on-chip format the hardware scales the constant by 2^(e-23) itself. */
const DBIAS_MAX_ENTRIES: u32 = 64;
/* ISP scissor table (CR_ISP_SCISSOR_BASE): two dwords per entry, pixel
 * rectangles (IPF_SCISSOR_WORD_0/1: min [31:16], max [15:0], max exclusive).
 * The region clip alone is tile granular (16 px). */
const SCISSOR_MAX_ENTRIES: u32 = 256;
/// Draws whose per-draw dump PVR_BACKEND_OPT_DEBUG pays for from when it is
/// switched on (upstream a3b7374).
/// (a Quick 3D scene spends its first forty kicks turning an .hdr into a cube
/// map and its mip chain, so 48 ran out before the scene itself was drawn)
const DBG_DRAW_BUDGET: u32 = 400;
/* Bring-up log budgets (upstream's function-local statics), spent once per
 * backend lifetime: what the first kicks of a run were and what each of their
 * draws ran.
 *
 * The per-kick and per-draw ones default to nothing, where upstream spends 60
 * and 120. They are written to a serial console, and on the AM62P that
 * console IS the frame time for as long as the budget lasts: with 2 draws per
 * frame, 120 draws is the first 60 frames, each of them ~76 ms against a
 * steady-state 5.7 ms. Measured 2026-09-22 with gl_test's panel cube --
 * record_draw 3 994 411 us over the first 200 frames with the budgets, 1 803
 * us without, and the slow frames 63 of 199 against 3. It is the first thing
 * anyone sees an application do, so it is off unless asked for. The dump
 * option (PVR_BACKEND_OPT_DEBUG) still turns the per-draw line on. */
const MRT_LOG_BUDGET: u32 = 8;
const KICK_LOG_BUDGET: u32 = 0;
const DRAW_LOG_BUDGET: u32 = 0;
/// ... and what the per-draw dump raises that budget to, for the same reason
/// [`DBG_DRAW_BUDGET`] is large.
const DRAW_LOG_BUDGET_DEBUG: u32 = 400;
/// CR_TE_PSG as Mesa packs it (pvr_arch_job_render.c,
/// `pvr_geom_state_stream_init`): `completeonterminate` (every geometry
/// phase here ends its render), `region_stride` 0 (one layer, no region
/// headers per view), `forcenewstate` only with quirk 52942, which this core
/// does not have. 0x0002_0000.
fn te_psg() -> u32 {
    csb_pack!(
        ROGUE_CR_TE_PSG_pack,
        1,
        csb::ROGUE_CR_TE_PSG { completeonterminate: true, region_stride: 0, ..Default::default() }
    )[0]
}

/// CR_PPP_CTRL. Mesa (pvr_arch_job_render.c, `pvr_geom_state_stream_init`)
/// sets `wclampen` and `fixed_point_format`; the clip-space word below adds
/// `opengl`. With `pretransform` (PVR_BACKEND_OPT_PRETRANSFORM, the DDK's
/// pretransformed float vertices) the word is `opengl | wclampen`, 0x3:
/// value from DDK capture, a field choice Mesa has no counterpart for (it
/// never draws pretransformed vertices).
///
/// Without it: opengl | wclampen | fixed_point_format (HW viewport), 0x203.
///
/// `fixed_point_format` (bit 9) is Mesa's, and has to be: our VS emits Mesa's
/// clip-space coordinate format and the PSG reads the position word according
/// to this register. `opengl` (bit 0) is the DDK's, and selects which volume
/// the TA clips near and far against:
///
///   bit 0 clear   `0 <= z <= w`, the Vulkan/D3D volume. Mesa is a **Vulkan**
///                 driver, so its 0x202 leaves it clear, and taking that
///                 value for its coordinate format brought the convention
///                 along with it. GL geometry between the eye and the near
///                 plane was clipped away.
///   bit 0 set     `-w <= z <= w`, which is GL's.
///
/// Measured on silicon with `z_probe` (pvrgpu-platform, task #43): at 0x202
/// with FRONT_REAR a quad at NDC z -0.5 is clipped; at 0x203 it is drawn and
/// one beyond the far plane is still clipped. See
/// `driver/docs/gpu-recipes/depth-clip-convention.md`.
fn ppp_ctrl(pretransform: bool) -> u32 {
    csb_pack!(
        ROGUE_CR_PPP_CTRL_pack,
        1,
        csb::ROGUE_CR_PPP_CTRL {
            opengl: true,
            wclampen: true,
            fixed_point_format: if pretransform { 0 } else { 1 },
            ..Default::default()
        }
    )[0]
}

/// A draw or clear of several colour attachments one of which is RGB10_A2
/// that is not drawn as a mix of its per-target keys
/// (`target_key::SHC_TARGET_KEY_RGB10A2`): a blend, a colour mask, more draw
/// buffers than a mixed key carries, or a clear alone. An sRGB attachment
/// beside it is not a reason: it takes its own slot of the mixed key
/// (`SHC_TARGET_KEY_SRGB`) and the list draws (pinned by
/// `tests/es3_pvr_int_mixed_gl.rs`, `mix_l_*`).
pub const REFUSE_RGB10A2_MRT: &str =
    "yakogl/pvr: draw refused: an RGB10_A2 colour attachment beside another (not built)";

/// PBESTATE_REG_WORD0's channel swizzle (chan0..3) for a target of this
/// surface format: memory R,G,B,A, or B,G,R,A for XRGB8888 scan-out and for
/// RGB565 (the R5G6B5 pack mode puts channel 0 in the low bits, and an
/// RGB565 target keeps red high, DRM order); with the alpha lane SWIZ.ONE
/// when the GL format behind it has no alpha.
///
/// SWIZ.ONE: the PBE writes 1 there, whatever the shader produced.
///
/// A colour target whose GL format has no alpha (GL_RGB, GL_RGB565) still has
/// an alpha byte in memory, because the storage is RGBA8 whatever the format
/// asked for; GL says such a buffer reads 1 (ES 2.0 4.3.1). Doing it in the
/// PBE costs nothing and covers every writer at once -- the background object,
/// the clear quad and any draw -- where a write mask would have needed a
/// fragment shader variant per shader (glColorMask is lowered into the shader
/// on this GPU) and would have left the alpha already in memory alone.
fn pbe_swizzle(fmt: u8, alpha_one: bool, absent: u8) -> [csb::ROGUE_PBESTATE_SWIZ; 4] {
    let mut swiz = if fmt == GLES_SURF_XRGB8888 || fmt == GLES_SURF_RGB565 {
        [
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN2,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN1,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN0,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN3,
        ]
    } else {
        [
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN0,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN1,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN2,
            csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN3,
        ]
    };
    /* an integer surface stores the channels it has, alpha included */
    if alpha_one && !gles_surf_is_integer(fmt) {
        swiz[3] = csb::ROGUE_PBESTATE_SWIZ_ONE;
    }
    /* A store with four lanes behind a format with fewer (GL_R8 and GL_RG8
     * in RGBA8888 texels, GL_RG16F in four halves): the lanes of the
     * channels the format lacks take the PBE's constants, 0 for green and
     * blue and 1 for alpha, whichever lane the format's order put them in.
     * A texture is sampled from this store and a blit copies it, so what is
     * stored has to be what ES 3.0 4.3.2 says the image reads. */
    if absent & 0xf != 0 && pbe_four_lanes(fmt) {
        for s in swiz.iter_mut() {
            let ch = *s;
            if ch <= csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN3 && absent & (1u8 << ch) != 0 {
                *s = if ch == csb::ROGUE_PBESTATE_SWIZ_SOURCE_CHAN3 {
                    csb::ROGUE_PBESTATE_SWIZ_ONE
                } else {
                    csb::ROGUE_PBESTATE_SWIZ_ZERO
                };
            }
        }
    }
    swiz
}

/// The surfaces whose pixel has a lane for each of R, G, B and A and holds a
/// fixed-point or float colour: the ones an R, RG or RGB format of fewer
/// channels is kept in (`gl::framebuffer` `renderbuffer_surf_format`), so
/// the ones [`pbe_swizzle`] gives constants for absent channels. A
/// one-channel surface (R16F, R32F) has no such lane and an integer surface
/// stores the channels it has under a write mask.
fn pbe_four_lanes(fmt: u8) -> bool {
    matches!(fmt, GLES_SURF_RGBA8888 | GLES_SURF_XRGB8888 | GLES_SURF_SRGB8_A8 | GLES_SURF_RGBA16F)
}

/// The PBE register words (CR_PBE_WORD0/1 of an attachment) for a `tw` x
/// `th` target of format `fmt` whose rows are `pitch` pixels apart
/// (`tex_pitch(tw)`, or wider for a window that is a view into a wider
/// scan-out buffer): PBESTATE_REG_WORD0 -- tile relative, `downscale`
/// (resolve the samples on emit) on a multisampled frame, linestride = the
/// row pitch in pixel pairs minus one whatever the pixel size (gl_test case
/// 21 checks RGB565 rows), the channel order -- and PBESTATE_REG_WORD1,
/// maxclip_x/y. `twiddle` (PVR_BACKEND_OPT_PBE_TWIDDLE, power-of-two
/// targets only) stores the target twiddled, with its log2 size. An sRGB
/// target sets `gamma` (REG_WORD0 bit 4, pbestate.xml:268): the PBE encodes
/// red, green and blue on store, as Mesa's pvr_arch_pbe_pack_state does for
/// PVR_PBE_GAMMA_ENABLED (pvr_arch_job_common.c:163-171; `twocomp_gamma`
/// only for a two-component format, which this is not).
pub fn pbe_reg_words(
    fmt: u8,
    alpha_one: bool,
    tw: u32,
    th: u32,
    pitch: u32,
    downscale: bool,
    twiddle: bool,
) -> [u64; 2] {
    pbe_reg_words_gamma(fmt, gles_surf_is_srgb(fmt), alpha_one, 0, tw, th, pitch, downscale, twiddle)
}

/// [`pbe_reg_words`] for an attachment whose GL format lacks the channels
/// `absent` (bit 0 R .. bit 3 A, `gl::framebuffer::fb_absent_channels_at`):
/// in a four-lane store their lanes are written 0 (green, blue) and 1
/// (alpha) instead of the fragment's ([`pbe_swizzle`]). 0 is
/// [`pbe_reg_words`].
#[allow(clippy::too_many_arguments)]
pub fn pbe_reg_words_absent(
    fmt: u8,
    alpha_one: bool,
    absent: u8,
    tw: u32,
    th: u32,
    pitch: u32,
    downscale: bool,
    twiddle: bool,
) -> [u64; 2] {
    pbe_reg_words_gamma(fmt, gles_surf_is_srgb(fmt), alpha_one, absent, tw, th, pitch, downscale, twiddle)
}

/// [`pbe_reg_words_absent`] with REG_WORD0 `gamma` given rather than taken
/// from the format: an SRGB8_ALPHA8 attachment beside one of another format
/// is drawn as an RGBA8 one ([`srgb_beside_other_as_rgba8`]) whose PBE state
/// still encodes on store, per render target as Mesa's
/// pvr_arch_pbe_pack_state sets `reg.gamma` per attachment
/// (pvr_arch_job_common.c:163-171).
#[allow(clippy::too_many_arguments)]
pub fn pbe_reg_words_gamma(
    fmt: u8,
    gamma: bool,
    alpha_one: bool,
    absent: u8,
    tw: u32,
    th: u32,
    pitch: u32,
    downscale: bool,
    twiddle: bool,
) -> [u64; 2] {
    let [swiz_chan0, swiz_chan1, swiz_chan2, swiz_chan3] = pbe_swizzle(fmt, alpha_one, absent);
    let w0 = csb_pack!(
        ROGUE_PBESTATE_REG_WORD0_pack,
        2,
        csb::ROGUE_PBESTATE_REG_WORD0 {
            tilerelative: true,
            downscale,
            linestride: pitch.wrapping_sub(1) / 2,
            memlayout: if twiddle {
                csb::ROGUE_PBESTATE_MEMLAYOUT_TWIDDLE_2D
            } else {
                csb::ROGUE_PBESTATE_MEMLAYOUT_LINEAR
            },
            swiz_chan0,
            swiz_chan1,
            swiz_chan2,
            swiz_chan3,
            gamma,
            ..Default::default()
        }
    );
    let w1 = csb_pack!(
        ROGUE_PBESTATE_REG_WORD1_pack,
        2,
        csb::ROGUE_PBESTATE_REG_WORD1 {
            maxclip_x: tw.wrapping_sub(1),
            maxclip_y: th.wrapping_sub(1),
            size_x: if twiddle { tw.trailing_zeros() } else { 0 },
            size_y: if twiddle { th.trailing_zeros() } else { 0 },
            ..Default::default()
        }
    );
    [dw64(w0), dw64(w1)]
}

/// PBESTATE_STATE_WORD0/1 for a render with no colour attachment: word 0
/// zero, word 1 only `emptytile`, so the PBE writes nothing. Transcribed from
/// Mesa's pvr (pvr_setup_emit_state, pvr_arch_cmd_buffer.c:1508-1515, and
/// pvr_arch_job_common.c:102-111, Mesa 26.2.1, MIT).
fn pbe_emit_words_z_only() -> [u32; 2] {
    let w1 = csb_pack!(
        ROGUE_PBESTATE_STATE_WORD1_pack,
        1,
        csb::ROGUE_PBESTATE_STATE_WORD1 { emptytile: true, ..Default::default() }
    );
    [0, w1[0]]
}

/// The PBE pack mode of an integer surface: Mesa 26.2.1's
/// pvr_pbe_format_table (vulkan/pvr_arch_formats.c:195-266) for the pipe
/// format of the layout -- R8_UINT U8 :201, R8_SINT S8 :202, R8G8_UINT U8U8
/// :206, R8G8_SINT S8S8 :207, R8G8B8A8_UINT/SINT U8U8U8U8/S8S8S8S8 :211-212,
/// R16_UINT/SINT U16/S16 :230-231, R16G16_* U16U16/S16S16 :235-236,
/// R16G16B16A16_* U16U16U16U16/S16S16S16S16 :243-244, R32_* U32/S32
/// :246-247, R32G32_* U32U32/S32S32 :249-250, R32G32B32A32_*
/// U32U32U32U32/S32S32S32S32 :255-256, and R10G10B10A2_UINT one packed U32
/// dword :227 (the PBE has no 10/10/10/2 integer pack; the program packs it).
fn pbe_int_packmode(l: GlesIntLayout) -> csb::ROGUE_PBESTATE_PACKMODE {
    use csb::*;
    match (l.channels, l.bits, l.signed) {
        (1, 8, false) => ROGUE_PBESTATE_PACKMODE_U8,
        (1, 8, true) => ROGUE_PBESTATE_PACKMODE_S8,
        (1, 16, false) => ROGUE_PBESTATE_PACKMODE_U16,
        (1, 16, true) => ROGUE_PBESTATE_PACKMODE_S16,
        (1, 32, false) => ROGUE_PBESTATE_PACKMODE_U32,
        (1, 32, true) => ROGUE_PBESTATE_PACKMODE_S32,
        (2, 8, false) => ROGUE_PBESTATE_PACKMODE_U8U8,
        (2, 8, true) => ROGUE_PBESTATE_PACKMODE_S8S8,
        (2, 16, false) => ROGUE_PBESTATE_PACKMODE_U16U16,
        (2, 16, true) => ROGUE_PBESTATE_PACKMODE_S16S16,
        (2, 32, false) => ROGUE_PBESTATE_PACKMODE_U32U32,
        (2, 32, true) => ROGUE_PBESTATE_PACKMODE_S32S32,
        (4, 8, false) => ROGUE_PBESTATE_PACKMODE_U8U8U8U8,
        (4, 8, true) => ROGUE_PBESTATE_PACKMODE_S8S8S8S8,
        (4, 16, false) => ROGUE_PBESTATE_PACKMODE_U16U16U16U16,
        (4, 16, true) => ROGUE_PBESTATE_PACKMODE_S16S16S16S16,
        (4, 32, true) => ROGUE_PBESTATE_PACKMODE_S32S32S32S32,
        (4, 32, false) => ROGUE_PBESTATE_PACKMODE_U32U32U32U32,
        /* RGB10_A2UI */
        _ => ROGUE_PBESTATE_PACKMODE_U32,
    }
}

pub use yakogl_core::gpu::pvr::surf_out_dwords;

pub use yakogl_core::gpu::pvr::RGBA32F_LANES;

pub use yakogl_core::gpu::pvr::raw_layout;

/// Is the surface's colour raw lanes ([`raw_layout`]): an integer surface
/// or RGBA32F?
pub const fn raw_lanes(fmt: u8) -> bool {
    raw_layout(fmt).is_some()
}

/// A draw or clear of several colour attachments one of which is RGBA32F:
/// its four output registers ([`RGBA32F_LANES`]) leave none for another
/// attachment, and the tile-buffer spill is not built for it.
pub const REFUSE_RGBA32F_MRT: &str =
    "yakogl/pvr: draw refused: an RGBA32F colour attachment beside another (not built)";

use yakogl_core::gpu::pvr::unorm_halves;

pub use yakogl_core::gpu::pvr::rt_class;

/// The class of the pixel a surface's colour is accumulated in, for the
/// back end's own programs (the frame load, the clears): the shader class
/// ([`gles_surf_rt_class`]), with an sRGB target's linear halves taken as
/// RGBA16F's -- the load's TPU decode and the PBE's encode on store are what
/// differ, not the program.
fn pixel_class(fmt: u8) -> u32 {
    match rt_class(fmt) {
        crate::shaderc::SHC_RT_SRGB => crate::shaderc::SHC_RT_F16X4,
        c => c,
    }
}

/// The PBESTATE_STATE_WORD0/1 pair attachment `mrt_index` hands the
/// end-of-tile program: the surface address, which 32-bit output register
/// its source starts at (`source_pos`) and how it is packed. An 8-bit target
/// is 8 per channel and normalised (U8U8U8U8, or R5G6B5); a float target's
/// registers hold halves or floats (F16_PER_CHANNEL), with its pack mode
/// F16F16F16F16 / F16 / F32 and no normalisation, and the fragment shader is
/// the variant compiled for that class. An integer target is 8 per channel
/// (Mesa pvr_arch_pbe_get_src_format_and_gamma, pvr_arch_job_common.c:51-53:
/// any integer format), not normalised, in its integer pack mode
/// ([`pbe_int_packmode`]), its registers the dwords the program packed. An
/// sRGB or RGB10_A2 target ([`unorm_halves`]) is F16 per channel and
/// normalised.
pub fn pbe_emit_words(addr: u64, fmt: u8, source_pos: u32, mrt_index: u32) -> [u32; 2] {
    let float = gles_surf_is_float(fmt);
    /* RGBA32F is raw lanes as an integer target is: 8 per channel, not
     * normalised, its own pack mode below ([`RGBA32F_LANES`]) */
    let int = raw_layout(fmt);
    /* An sRGB target: F16 source (pvr_arch_pbe_get_src_format_and_gamma,
     * pvr_arch_job_common.c:56-60), normalised, packed U8U8U8U8 (Mesa's
     * FORMAT(R8G8B8A8_SRGB, U8U8U8U8, F16), pvr_arch_formats.c:213); the
     * encode is REG_WORD0's gamma ([`pbe_reg_words`]). An RGB10_A2 target:
     * F16 source (channel 0 is 10 bits wide, over 8:
     * pvr_arch_job_common.c:72-73), normalised, packed A2R10B10G10 (Mesa's
     * FORMAT(R10G10B10A2_UNORM, A2R10B10G10, F16), pvr_arch_formats.c:223). */
    let halves = unorm_halves(fmt);
    let packmode = match (fmt, int) {
        (GLES_SURF_RGBA32F, _) => csb::ROGUE_PBESTATE_PACKMODE_F32F32F32F32,
        (_, Some(l)) => pbe_int_packmode(l),
        (GLES_SURF_RGB10_A2, _) => csb::ROGUE_PBESTATE_PACKMODE_A2R10B10G10,
        (GLES_SURF_RGBA16F, _) => csb::ROGUE_PBESTATE_PACKMODE_F16F16F16F16,
        (GLES_SURF_R16F, _) => csb::ROGUE_PBESTATE_PACKMODE_F16,
        _ if float => csb::ROGUE_PBESTATE_PACKMODE_F32,
        (GLES_SURF_RGB565, _) => csb::ROGUE_PBESTATE_PACKMODE_R5G6B5,
        _ => csb::ROGUE_PBESTATE_PACKMODE_U8U8U8U8,
    };
    let w0 =
        csb_pack!(ROGUE_PBESTATE_STATE_WORD0_pack, 1, csb::ROGUE_PBESTATE_STATE_WORD0 { address_low: dev_addr(addr) });
    let w1 = csb_pack!(
        ROGUE_PBESTATE_STATE_WORD1_pack,
        1,
        csb::ROGUE_PBESTATE_STATE_WORD1 {
            address_high: dev_addr(addr),
            source_format: if float || halves {
                csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL
            } else {
                csb::ROGUE_PBESTATE_SOURCE_FORMAT_8_PER_CHANNEL
            },
            /* "every channel normalized" (Mesa pvr_vk_format_is_fully_normalized,
             * pvr_formats.h:264-273): neither a float nor an integer one is */
            norm: !float && int.is_none(),
            packmode,
            source_pos,
            mrt_index: mrt_index & 7,
            ..Default::default()
        }
    );
    [w0[0], w1[0]]
}
/// Mesa _PVR_CLEAR_ATTACH_DATA_COUNT.
const CLEAR_ATTACH_DWORDS: u32 = 6;
/// TA_REGION_CLIP unit: the 16x16 tile (PVR_SCISSOR: clip [0,0] = top-left
/// 16x16 px; Mesa pvr_get_geom_region_clip_align_size).
const REGION_CLIP_PIXELS: u32 = 16;
/// The ISP's screen tile (ROGUE_IPF_TILE_SIZE_PIXELS). The ZLS tile is twice
/// it on this core (see `ZLS_TILE`), and CR_ISP_ZLSCTL's extents are counted
/// in THIS one.
const ISP_TILE: u32 = 16;

/// `n` rounded up to a multiple of `a` (a power of two).
const fn align_up_pow2(n: u32, a: u32) -> u32 {
    (n + a - 1) & !(a - 1)
}

/* Texture state (docs/gpu-recipes/mesa_texture_layout.md, silicon-verified),
 * packed with Mesa's TEXSTATE packers (csbgen/rogue/texstate.xml). */
/// One texel format's TEXSTATE_IMAGE_WORD0 fields: the format, its swizzle
/// (swiz0..3, the GL channels made from the texel's), the texture type. The
/// size, and a cube's textype, are added per texture ([`tex_image_word0`]).
#[derive(Clone, Copy)]
struct TexFormat {
    /// texstate.xml FORMAT, or FORMAT_COMPRESSED when `compressed`.
    texformat: u32,
    compressed: bool,
    swiz: [csb::ROGUE_TEXSTATE_SWIZ; 4],
    textype: csb::ROGUE_TEXSTATE_TEXTYPE,
    /// The STRIDE word's `alpha_msb` ([`tex_stride_image_word1`]). Mesa sets
    /// it for an RGB format whose fourth channel is W
    /// (`vk_format_is_alpha_on_msb`, pvr_arch_tex_state.c:253-254); the
    /// formats yakogl sampled before the ES 3.0 classes keep the `true` they
    /// were verified with on the board, and the ES 3.0 classes take Mesa's
    /// value (false for R11G11B10F and RGB9E5, whose alpha is the constant 1).
    alpha_msb: bool,
    /// TEXSTATE_IMAGE_WORD0 `gamma` (texstate.xml:287-288, bit 3): the TPU
    /// decodes red, green and blue from sRGB before it filters, alpha left
    /// linear -- Mesa's for a four-component sRGB format
    /// (pvr_arch_tex_state.c:207-226, `word0.gamma = ROGUE_TEXSTATE_GAMMA_ON`).
    gamma: bool,
}

const SWIZ_R: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRCCHAN_0;
const SWIZ_G: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRCCHAN_1;
const SWIZ_B: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRCCHAN_2;
const SWIZ_A: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRCCHAN_3;
const SWIZ_ONE: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRC_ONE;
const SWIZ_ZERO: csb::ROGUE_TEXSTATE_SWIZ = csb::ROGUE_TEXSTATE_SWIZ_SRC_ZERO;
const SWIZ_RGBA: [csb::ROGUE_TEXSTATE_SWIZ; 4] = [SWIZ_R, SWIZ_G, SWIZ_B, SWIZ_A];

/// A STRIDE (linear) texture of `texformat`.
const fn tex_stride(texformat: u32, swiz: [csb::ROGUE_TEXSTATE_SWIZ; 4]) -> TexFormat {
    TexFormat {
        texformat,
        compressed: false,
        swiz,
        textype: csb::ROGUE_TEXSTATE_TEXTYPE_STRIDE,
        alpha_msb: true,
        gamma: false,
    }
}

/// A STRIDE texture of `texformat` whose alpha is the constant 1, without
/// `alpha_msb` (Mesa's value for such a format, [`TexFormat::alpha_msb`]).
const fn tex_stride_no_alpha(texformat: u32, swiz: [csb::ROGUE_TEXSTATE_SWIZ; 4]) -> TexFormat {
    TexFormat { alpha_msb: false, ..tex_stride(texformat, swiz) }
}

/// U8U8U8U8, identity swizzle.
const TEXF_RGBA8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8U8U8U8, SWIZ_RGBA);
/// The sRGB class: U8U8U8U8 (Mesa's FORMAT(R8G8B8A8_SRGB, U8U8U8U8, ...),
/// pvr_arch_formats.c:105) with the TPU's gamma decode on.
const TEXF_SRGB8_A8: TexFormat = TexFormat { gamma: true, ..TEXF_RGBA8 };
/// Its image meta PCK_INFO: Mesa's setup_pck_info (pvr_arch_tex_state.c:
/// 84-112) for R8G8B8A8_SRGB, which pco_pipe_to_pck_format (pco/pco.c:
/// 387-461) does not list: "no pack format" (0x1f) with UNORM (0x100), the
/// format being unsigned normalised.
const TEX_PCK_INFO_SRGB8_A8: u32 = PVR_PCK_FORMAT_INVALID | PCO_PCK_UNORM;
/// ... read as B,G,R,A (swiz0 = chan 2, swiz2 = chan 0).
const TEXF_BGRA8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8U8U8U8, [SWIZ_B, SWIZ_G, SWIZ_R, SWIZ_A]);
/* Float texel formats (Mesa pvr_arch_tex_state.c setup_pck_info /
 * pco_pipe_to_pck_format): F16F16F16F16, F16, F32. The meta PCK_INFO is
 * PCO_PCK_FORMAT_F16F16 (14) with SPLIT for halves and PCO_PCK_FORMAT_F32
 * (15) for floats (pco's, not a csbgen word). A single-channel texture reads
 * (r, 0, 0, 1). */
const TEXF_RGBA16F: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_F16F16F16F16, SWIZ_RGBA);
const TEXF_R16F: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_F16, [SWIZ_R, SWIZ_ZERO, SWIZ_ZERO, SWIZ_ONE]);
const TEXF_R32F: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_F32, [SWIZ_R, SWIZ_ZERO, SWIZ_ZERO, SWIZ_ONE]);
/// R32F read as luminance (r, r, r, 1), the L8 swizzle: a depth texture
/// under GL_OES_depth_texture (`GlesTextureBind::depth_luminance`).
const TEXF_R32F_LUMINANCE: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_F32, [SWIZ_R, SWIZ_R, SWIZ_R, SWIZ_ONE]);
/* The ISP's packed D24S8 depth/stencil buffer read as a depth texture
 * ([`depth_buffer_binding`], docs/notes/pvr-depth-sample.md): Mesa's TPU
 * format for the depth aspect of a D24S8 image, X8U24
 * (pvr_arch_formats.c:156, `FORMAT_DEPTH_STENCIL(Z24_UNORM_S8_UINT, ST8U24,
 * X8U24, U8X24)`: the 24-bit unorm in bits 23..0 as the red channel, the
 * stencil byte ignored), a STRIDE image as every linear texture here. Read
 * as (r, 0, 0, 1), and as the luminance (r, r, r, 1) of GL_OES_depth_texture.
 * `alpha_msb` is Mesa's for the format (false: no alpha). The pack info is
 * Mesa's setup_pck_info for Z24X8_UNORM, which pco_pipe_to_pck_format does
 * not list ("no pack format", 0x1f) with UNORM (0x100). */
const TEXF_X8U24: TexFormat =
    tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_X8U24, [SWIZ_R, SWIZ_ZERO, SWIZ_ZERO, SWIZ_ONE]);
const TEXF_X8U24_LUMINANCE: TexFormat =
    tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_X8U24, [SWIZ_R, SWIZ_R, SWIZ_R, SWIZ_ONE]);
const TEX_PCK_INFO_X8U24: u32 = PVR_PCK_FORMAT_INVALID | PCO_PCK_UNORM;
/// pco's PCK_INFO SPLIT flag (pco_pipe_to_pck_format).
const PCO_PCK_SPLIT: u32 = 0x20;
const TEX_PCK_INFO_F16: u32 = 14 | PCO_PCK_SPLIT;
const TEX_PCK_INFO_F32: u32 = 15;
/* Compressed (ETC) textures: TEXTYPE 2D (twiddled, no stride word),
 * FORMAT_COMPRESSED ETC2_RGB / ETC2A_RGBA / ETC2_PUNCHTHROUGHA, RGB formats
 * read alpha as SRC_ONE, IMAGE_WORD1 tpu_image_state_v2_compression_mode =
 * TPU; the pack info is "no conversion" (PVR_PCK_FORMAT_INVALID 0x1f) +
 * UNORM (bit 8): Mesa pvr_arch_tex_state.c / setup_pck_info for
 * VK_FORMAT_ETC2_*. */
const fn tex_etc(texformat: u32, swiz: [csb::ROGUE_TEXSTATE_SWIZ; 4]) -> TexFormat {
    TexFormat {
        texformat,
        compressed: true,
        swiz,
        textype: csb::ROGUE_TEXSTATE_TEXTYPE_2D,
        alpha_msb: false,
        gamma: false,
    }
}
const TEXF_ETC2_RGB: TexFormat =
    tex_etc(csb::ROGUE_TEXSTATE_FORMAT_COMPRESSED_ETC2_RGB, [SWIZ_R, SWIZ_G, SWIZ_B, SWIZ_ONE]);
const TEXF_ETC2_RGBA: TexFormat = tex_etc(csb::ROGUE_TEXSTATE_FORMAT_COMPRESSED_ETC2A_RGBA, SWIZ_RGBA);
/* the sRGB blocks: the same TPU formats with the gamma decode on
 * (pvr_arch_tex_state.c:226, docs/es3/pvr-formats.md:406) */
const TEXF_ETC2_SRGB_RGB: TexFormat = TexFormat { gamma: true, ..TEXF_ETC2_RGB };
/* Mesa sets alpha_msb for a format with alpha on the MSB (vk_format_is_alpha_on_msb,
 * pvr_arch_tex_state.c:308); with gamma on, the TPU then leaves channel 0 linear
 * and decodes alpha (docs/notes/pvr-etc2-eac.md 6.1). */
const TEXF_ETC2_SRGB_RGBA: TexFormat = TexFormat { gamma: true, alpha_msb: true, ..TEXF_ETC2_RGBA };
/// Is the texel class ETC2 blocks, laid out as the twiddled block grid?
fn is_etc2(f: u8) -> bool {
    matches!(
        f,
        GLES_TEXFMT_ETC2_RGB
            | GLES_TEXFMT_ETC2_RGBA
            | GLES_TEXFMT_ETC2_RGB_PT
            | GLES_TEXFMT_ETC2_SRGB_RGB
            | GLES_TEXFMT_ETC2_SRGB_RGBA
    )
}
const TEXF_ETC2_PT: TexFormat = tex_etc(csb::ROGUE_TEXSTATE_FORMAT_COMPRESSED_ETC2_PUNCHTHROUGHA, SWIZ_RGBA);
/* 16-bit R5G6B5: STRIDE textype, alpha read as SRC_ONE. The TPU's channel 0
 * is the low 5 bits; DRM RGB565 keeps red in the high bits, so channels 0
 * and 2 are swapped like the XRGB8888 swizzle. */
const TEXF_RGB565: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_R5G6B5, [SWIZ_B, SWIZ_G, SWIZ_R, SWIZ_ONE]);
const TEX_PCK_INFO_COMPRESSED_UNORM: u32 = 0x11f;
/* The narrow luminance/alpha texels (U8, U8U8), STRIDE textype, the GL
 * channels made by the swizzle: L8 (L,L,L,1), A8 (0,0,0,A), LA8 (L,L,L,A). */
const TEXF_L8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8, [SWIZ_R, SWIZ_R, SWIZ_R, SWIZ_ONE]);
const TEXF_A8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8, [SWIZ_ZERO, SWIZ_ZERO, SWIZ_ZERO, SWIZ_R]);
const TEXF_LA8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8U8, [SWIZ_R, SWIZ_R, SWIZ_R, SWIZ_G]);
/* GL_R8 and GL_RG8 in the same U8 and U8U8, read (R,0,0,1) and (R,G,0,1):
 * Mesa's R8_UNORM and R8G8_UNORM rows (docs/es3/pvr-formats.md section 2) */
const TEXF_R8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8, [SWIZ_R, SWIZ_ZERO, SWIZ_ZERO, SWIZ_ONE]);
const TEXF_RG8: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8U8, [SWIZ_R, SWIZ_G, SWIZ_ZERO, SWIZ_ONE]);

/* The ES 3.0 storage classes (src/core/backend.rs GLES_TEXFMT_R11G11B10F ..
 * GLES_TEXFMT_RGBA32F; docs/es3/sized-formats.md): every one four components
 * wide in memory, a component the GL format lacks stored as (0, 0, 0, 1) by
 * the GL core, so the swizzle is the identity except where the TPU format has
 * no alpha. TPU formats from Mesa 26.2.1's pvr_format_table
 * (vulkan/pvr_arch_formats.c, the row of the pipe format the class holds):
 *   R11G11B10F  R11G11B10_FLOAT     F10F11F11      :150
 *   RGB9E5      R9G9B9E5_FLOAT      SE9995         :151
 *   RGB10A2     R10G10B10A2_UNORM   A2R10B10G10    :115
 *   RGB10A2UI   R10G10B10A2_UINT    A2R10B10G10    :119
 *   RGBA8_SNORM R8G8B8A8_SNORM      S8S8S8S8       :102
 *   RGBA8UI/I   R8G8B8A8_UINT/SINT  U8U8U8U8 / S8S8S8S8  :103-104
 *   RGBA16UI/I  R16G16B16A16_UINT/SINT  U16U16U16U16 / S16S16S16S16  :135-136
 *   RGBA32UI/I  R32G32B32A32_UINT/SINT  U32U32U32U32 / S32S32S32S32  :147-148
 *   RGBA32F     R32G32B32A32_FLOAT  F32F32F32F32   :149
 * The swizzle is the format's util swizzle (u_format.yaml: xyz1 for
 * R11G11B10_FLOAT and R9G9B9E5_FLOAT, xyzw for the others) through
 * pvr_get_hw_swizzle (pvr_arch_tex_state.c:40-64). An integer class is read
 * by an isampler/usampler, whose `smp` has no `fcnorm` (pco_nir_tex.c:236):
 * the TPU hands back the integers, sign-extended for the S formats. */
const TEXF_R11G11B10F: TexFormat =
    tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_F10F11F11, [SWIZ_R, SWIZ_G, SWIZ_B, SWIZ_ONE]);
const TEXF_RGB9E5: TexFormat =
    tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_SE9995, [SWIZ_R, SWIZ_G, SWIZ_B, SWIZ_ONE]);
const TEXF_RGB10A2: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_A2R10B10G10, SWIZ_RGBA);
const TEXF_RGBA8_SNORM: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_S8S8S8S8, SWIZ_RGBA);
const TEXF_RGBA8UI: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U8U8U8U8, SWIZ_RGBA);
const TEXF_RGBA8I: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_S8S8S8S8, SWIZ_RGBA);
const TEXF_RGBA16UI: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U16U16U16U16, SWIZ_RGBA);
const TEXF_RGBA16I: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_S16S16S16S16, SWIZ_RGBA);
const TEXF_RGBA32UI: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U32U32U32U32, SWIZ_RGBA);
const TEXF_RGBA32I: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_S32S32S32S32, SWIZ_RGBA);
const TEXF_RGBA32F: TexFormat = tex_stride(csb::ROGUE_TEXSTATE_FORMAT_F32F32F32F32, SWIZ_RGBA);
/* Their image meta PCK_INFO, as Mesa's setup_pck_info (pvr_arch_tex_state.c:
 * 84-112) builds it from pco_pipe_to_pck_format (pco/pco.c:387-461; format
 * numbers pco/pco_isa.py:981-1003; bits common/pvr_iface.h:132-142): S8888
 * (1) with SCALE (0x40) for RGBA8 SNORM, U1010102 (8) with SCALE and UNORM
 * (0x100) for RGB10A2 UNORM, F111110 (12) for R11G11B10F, and "no pack
 * format" (PVR_PCK_FORMAT_INVALID, 0x1f) for the integer classes, RGB9E5 and
 * RGBA32F -- pco reads it only for a shadow compare's clamp and a formatless
 * image store, neither of which these reach. */
const PCO_PCK_SCALE: u32 = 0x40;
const PCO_PCK_UNORM: u32 = 0x100;
const PVR_PCK_FORMAT_INVALID: u32 = 0x1f;
const TEX_PCK_INFO_RGBA8_SNORM: u32 = 1 | PCO_PCK_SCALE;
const TEX_PCK_INFO_RGB10A2_UNORM: u32 = 8 | PCO_PCK_SCALE | PCO_PCK_UNORM;
const TEX_PCK_INFO_R11G11B10F: u32 = 12;

/// The ES 3.0 storage class `format`'s texture format and pack info, `None`
/// for every other format ([`build_tex_desc`]).
fn es3_tex_format(format: u8) -> Option<(TexFormat, u32)> {
    Some(match format {
        GLES_TEXFMT_R11G11B10F => (TEXF_R11G11B10F, TEX_PCK_INFO_R11G11B10F),
        GLES_TEXFMT_RGB9E5 => (TEXF_RGB9E5, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGB10A2 => (TEXF_RGB10A2, TEX_PCK_INFO_RGB10A2_UNORM),
        GLES_TEXFMT_RGB10A2UI => (TEXF_RGB10A2, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA8_SNORM => (TEXF_RGBA8_SNORM, TEX_PCK_INFO_RGBA8_SNORM),
        GLES_TEXFMT_RGBA8UI => (TEXF_RGBA8UI, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA8I => (TEXF_RGBA8I, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA16UI => (TEXF_RGBA16UI, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA16I => (TEXF_RGBA16I, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA32UI => (TEXF_RGBA32UI, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA32I => (TEXF_RGBA32I, PVR_PCK_FORMAT_INVALID),
        GLES_TEXFMT_RGBA32F => (TEXF_RGBA32F, PVR_PCK_FORMAT_INVALID),
        _ => return None,
    })
}

/// The four-channel integer classes, which also hold the R, RG and RGB
/// integer formats the PowerVR does not sample packed (R8UI in RGBA8UI,
/// RG32I in RGBA32I, ...: `PVR_SAMPLED_TEXFMTS`, es3_formats' widening).
const fn is_int_store(format: u8) -> bool {
    matches!(
        format,
        GLES_TEXFMT_RGBA8UI
            | GLES_TEXFMT_RGBA8I
            | GLES_TEXFMT_RGBA16UI
            | GLES_TEXFMT_RGBA16I
            | GLES_TEXFMT_RGBA32UI
            | GLES_TEXFMT_RGBA32I
    )
}

/// Format `f` of the ES 3.0 class bound as `t`, reading alpha as 1 when `t`
/// is an integer store whose GL format has no alpha (`no_alpha`:
/// GL_RED_INTEGER, GL_RG_INTEGER, GL_RGB_INTEGER; ES 3.0.6 3.8.15 and table
/// 3.24 read an absent alpha as 1). The store's alpha lane is not that 1: a
/// glTexImage2D(..., NULL) store is cleared to 0, and a draw into an R or RG
/// integer texture packs all four lanes of the four-channel surface, the
/// absent ones from the shader's output (dEQP fbo.color.tex2d.r8ui writes
/// 0 there: its output scale is valueMax - valueMin, 0 for an absent
/// channel). An `isampler2D` then read (r, 0, 0, 0) where GL says
/// (r, 0, 0, 1). Green and blue stay the store's: an upload stores 0 there,
/// and what a draw stores there is the GL core's colour mask's.
const fn int_store_alpha(mut f: TexFormat, t: &GlesTextureBind) -> TexFormat {
    if t.no_alpha != 0 && is_int_store(t.format) {
        f.swiz[3] = SWIZ_ONE;
    }
    f
}

/// TEXSTATE_IMAGE_WORD0 of a `width` x `height` image of format `f`, as
/// `textype` (the format's own, or CUBE for the native cube).
fn tex_image_word0(f: TexFormat, textype: csb::ROGUE_TEXSTATE_TEXTYPE, width: u32, height: u32) -> [u32; 2] {
    let [swiz0, swiz1, swiz2, swiz3] = f.swiz;
    csb_pack!(
        ROGUE_TEXSTATE_IMAGE_WORD0_pack,
        2,
        csb::ROGUE_TEXSTATE_IMAGE_WORD0 {
            texformat: if f.compressed { 0 } else { f.texformat },
            texformat_compressed: if f.compressed { f.texformat } else { 0 },
            width: width.wrapping_sub(1),
            height: height.wrapping_sub(1),
            swiz0,
            swiz1,
            swiz2,
            swiz3,
            textype,
            gamma: if f.gamma { csb::ROGUE_TEXSTATE_GAMMA_ON } else { csb::ROGUE_TEXSTATE_GAMMA_OFF },
            ..Default::default()
        }
    )
}

/// TEXSTATE_STRIDE_IMAGE_WORD1 of a linear image: `alpha_msb`, the row
/// stride in texels minus one, `levels` mip levels (num_mip_levels, and
/// mipmaps_present when more than one), the image address.
fn tex_stride_image_word1(stride_texels: u32, levels: u32, base_gpu: u64, alpha_msb: bool) -> [u32; 2] {
    csb_pack!(
        ROGUE_TEXSTATE_STRIDE_IMAGE_WORD1_pack,
        2,
        csb::ROGUE_TEXSTATE_STRIDE_IMAGE_WORD1 {
            num_mip_levels: levels,
            alpha_msb,
            mipmaps_present: levels > 1,
            stride: stride_texels.wrapping_sub(1),
            texaddr: dev_addr(base_gpu),
            ..Default::default()
        }
    )
}

/// TEXSTATE_IMAGE_WORD1 of a twiddled image (texstate.xml:292-312: not the
/// stride word): `num_mip_levels` at [0:3], `depth` (array layers - 1),
/// `mipmaps_present`, the image address, baselevel 0. An ETC image is
/// decoded by the TPU (compression mode TPU); `alpha_msb` is as the format
/// says (Mesa sets it from `vk_format_is_alpha_on_msb` in either word,
/// pvr_arch_tex_state.c:253-254 and :308-309): clear for the ETC2 RGB
/// classes, set for SRGB8_ALPHA8_ETC2_EAC and the non-ETC formats.
fn tex_twiddled_image_word1(
    etc: bool,
    alpha_msb: bool,
    num_mip_levels: u32,
    depth: u32,
    mipmaps_present: bool,
    base_gpu: u64,
) -> [u32; 2] {
    csb_pack!(
        ROGUE_TEXSTATE_IMAGE_WORD1_pack,
        2,
        csb::ROGUE_TEXSTATE_IMAGE_WORD1 {
            alpha_msb,
            tpu_image_state_v2_compression_mode: if etc {
                csb::ROGUE_TEXSTATE_COMPRESSION_MODE_TPU
            } else {
                csb::ROGUE_TEXSTATE_COMPRESSION_MODE_NONE
            },
            num_mip_levels,
            depth,
            mipmaps_present,
            texaddr: dev_addr(base_gpu),
            ..Default::default()
        }
    )
}

/// The LOD clamp's maximum, u4.6 (texstate.xml CLAMP MAX).
const TEX_SAMPLER_MAXLOD_MAX: u32 = csb::ROGUE_TEXSTATE_CLAMP_MAX;

/// GL's wrap mode as the TPU's ADDRMODE, one axis at a time, because GL
/// wraps S and T independently: FLIP is GL's mirrored repeat.
fn tpu_addrmode(wrap: u8) -> csb::ROGUE_TEXSTATE_ADDRMODE {
    match wrap {
        GLES_WRAP_CLAMP_TO_EDGE => csb::ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE,
        GLES_WRAP_MIRRORED_REPEAT => csb::ROGUE_TEXSTATE_ADDRMODE_FLIP,
        _ => csb::ROGUE_TEXSTATE_ADDRMODE_REPEAT,
    }
}

/// The wrap mode's name, for the per-draw texture dump.
fn wrap_name(wrap: u8) -> &'static str {
    match wrap {
        GLES_WRAP_CLAMP_TO_EDGE => "clamp",
        GLES_WRAP_MIRRORED_REPEAT => "mirror",
        _ => "repeat",
    }
}

/// pvr_combined_image_sampler_descriptor.
const TEX_DESC_DWORDS: u32 = 20;
/// Descriptor slots per draw: one per sampler the shader declares (the
/// compiler put the uniform block after them, so this must not be the smaller
/// number).
const PVR_BACKEND_MAX_SAMPLERS: usize = GLES_MAX_TEX_BINDS;
/// Image meta PCK_INFO for RGBA8 UNORM (pco_shc: pck_info(rgba8_unorm)).
const TEX_PCK_INFO_RGBA8_UNORM: u32 = 0x140;

/// The C file's `#ifdef PVR_BACKEND_TRACE`: a per-frame console trace (~7 ms
/// per line on a 115200-baud UART). Off, as in every C build configuration.
const PVR_BACKEND_TRACE: bool = false;

#[derive(Clone, Copy)]
struct Arena {
    mem: OsalGpuMem,
    bump: u32,
}

/// Which depth/stencil buffer: [`zs_keys`].
#[derive(Clone, Copy, PartialEq, Eq)]
struct DsKey {
    /// DS_PACKED: one D24S8 per `GlesDraw::ds_id` (both halves). DS_DEPTH:
    /// a depth object's own D24S8 (`depth_id`). DS_STENCIL: a stencil
    /// object's separate buffer (`stencil_id`), read through
    /// CR_ISP_STENCIL_LOAD_BASE's enable -- never the same bytes as a
    /// packed buffer, whose stencil sits in another byte.
    kind: u8,
    id: u32,
    /// The object's `storage_gen`: a respecified object is a new buffer.
    gen: u32,
}

const DS_PACKED: u8 = 0;
const DS_DEPTH: u8 = 1;
const DS_STENCIL: u8 = 2;

impl DsKey {
    const ZERO: DsKey = DsKey { kind: DS_PACKED, id: 0, gen: 0 };
}

/// One depth/stencil buffer the ISP loads and stores (per [`DsKey`]).
#[derive(Clone, Copy)]
struct DsBuf {
    id: DsKey,
    /* the target size/samples it was sized for */
    w: u32,
    h: u32,
    samples: u32,
    /// A completed kick stored into it.
    valid: bool,
    mem: OsalGpuMem,
    /// What its depth and stencil planes hold for GL ([`Plane`]): a buffer
    /// with a live plane is never let go for another target. Only the
    /// planes its kind keeps are tracked (a DS_DEPTH buffer's stencil byte
    /// and a DS_STENCIL buffer's depth stay Undefined).
    planes: [Plane; 2],
    /// The GL object of each plane (`GlesDraw::depth_id` form; 0: none):
    /// `attachment_gone` of one undefines its plane, and a buffer left
    /// holding nothing is freed.
    owners: [u32; 2],
    /// [`Backend::ds_clock`] when a frame last asked for it: the least
    /// recently used buffer that may go is the one given up.
    used: u32,
}

impl DsBuf {
    const ZERO: DsBuf = DsBuf {
        id: DsKey::ZERO,
        w: 0,
        h: 0,
        samples: 0,
        valid: false,
        mem: OsalGpuMem::ZERO,
        planes: [Plane::UNDEFINED; 2],
        owners: [0; 2],
        used: 0,
    };

    /// The planes a buffer of this kind keeps.
    fn kept_planes(&self) -> &'static [usize] {
        match self.id.kind {
            DS_PACKED => &[DEPTH, STENCIL],
            DS_DEPTH => &[DEPTH],
            _ => &[STENCIL],
        }
    }

    /// Holds contents GL keeps: never let go for another target.
    fn holds_contents(&self) -> bool {
        !self.mem.impl_.is_null() && self.planes.iter().any(|p| p.is_live())
    }
}

/// Where a frame keeps one half of its depth/stencil ([`Backend::frame_ds`],
/// [`Backend::frame_s`]). "No attachment" and "no memory" are two states: the
/// first is a legal target (an FBO with no depth or stencil), the second is a
/// target whose attachment exists and whose buffer could not be allocated,
/// so a draw that tests it would draw against on-chip values nothing loads
/// and nothing stores.
///
/// All-zero is [`DsStore::NoAttachment`] (the explicit discriminant 0), so
/// the zero-initialised [`PVR`] stays valid.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DsStore {
    /// No buffer is wanted: the target has no depth/stencil attachment (for
    /// [`Backend::frame_s`]: no separate stencil, it is in `frame_ds`).
    NoAttachment = 0,
    /// The buffer: an index into [`Backend::ds`].
    Buf(u32) = 1,
    /// The target has the attachment and its buffer could not be allocated.
    NoMemory = 2,
}

impl DsStore {
    fn buf(self) -> Option<usize> {
        match self {
            DsStore::Buf(i) => Some(i as usize),
            _ => None,
        }
    }
}

/// Attachments whose depth or stencil contents are lost ([`Backend::ds_lost`]).
#[derive(Clone, Copy)]
struct DsLost {
    key: DsKey,
    z: bool,
    s: bool,
}

impl DsLost {
    const ZERO: DsLost = DsLost { key: DsKey::ZERO, z: false, s: false };
}

/// Lost attachments remembered at once. An entry goes when a clear covers
/// what it lost; one more loss than this forgets the oldest, with a log line.
const DS_LOST_MAX: usize = 16;

/// One set of the per-kick resources (see [`Backend::sets`]).
#[derive(Clone, Copy)]
struct FrameSet {
    pds: Arena,
    gen: Arena,
    vdm: OsalGpuMem,
    dbias: OsalGpuMem,
    scissor: OsalGpuMem,
    pds_static: OsalGpuMem,
    bg_color: OsalGpuMem,
    bg_kick_off: u32,
    bg_dma_data_off: u32,
    bg_dma_code_off: u32,
    eot_data_off: u32,
    eot_data_local: u32,
    /// The partial render's own end-of-tile PDS data (docs/notes/pvr-pr-eot.md
    /// 3.6): one PDS_ALIGN slot after the normal one, same program.
    eot_pr_data_off: u32,
    eot_pr_data_local: u32,
    /// The kick that last used the set (0: none).
    fence: i64,
    /// The other kick numbers that kick stands for ([`Frame::ids`]): they
    /// are pending until it has completed.
    ids: [u32; FRAME_IDS],
    nids: u8,
}

/// The kick numbers one frame can have been recorded under before the one
/// it is submitted with ([`Frame::ids`]).
const FRAME_IDS: usize = 16;
/// How often one frame is set aside ([`frame_park`]) before it is submitted
/// instead. A frame also takes the numbers of a parked frame submitted
/// while it was being recorded ([`flush_parked`]), its own old number and
/// that frame's: 2 * PARK_IDS + 1 fit `FRAME_IDS`.
const PARK_IDS: usize = 4;
/// Kick numbers taken out of the sequence and not yet behind the completed
/// kick ([`Backend::holes`]).
const KICK_HOLES: usize = 16;

/// An open frame set aside (docs/notes/egl-open-frame-across-make-current.md):
/// every field of [`Backend`] that says what the frame being recorded is and
/// how far its tables are filled, copied out by [`frame_save`] and back by
/// [`frame_load`]. The frame's memory is its frame set, which the rotation
/// steps over while the frame is parked. Not kept: the per-frame caches of
/// uploaded programs (`pds_seen`, `kick_once`, `coeff_once`, a vertex
/// layout's code, `varying_pairs`), which a frame loaded again starts anew.
#[derive(Clone, Copy)]
struct Frame {
    open: bool,
    /// The frame set (`Backend::cur`) and its arenas' cursors.
    set: usize,
    pds_bump: u32,
    gen_bump: u32,
    ndraws: u32,
    prims: u32,
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    target_pitch: u32,
    target_format: u8,
    target_alpha_bits: u8,
    target_flip_y: bool,
    target_absent: [u8; PVR_BACKEND_MAX_RT as usize],
    targets: [GlesDrawTarget; PVR_BACKEND_MAX_RT as usize],
    num_targets: u8,
    samples: u32,
    clear_rgba: [f32; 4],
    clear_depth: f32,
    clear_stencil: u8,
    frame_clr: [Plane; 2],
    frame_wrote: [bool; 2],
    frame_ds_id: u32,
    frame_ds_persist: bool,
    frame_ds: DsStore,
    frame_s: DsStore,
    frame_zs: [u32; 4],
    frame_gamma: u8,
    frame_cleared: bool,
    frame_loads_color: bool,
    frame_quads: u32,
    frame_tile_buffers: u32,
    frame_fs_shared_dw: u32,
    ndbias: u32,
    dbias_last: [f32; 3],
    nscissor: u32,
    scissor_last: [u32; 2],
    load_depth: bool,
    load_stencil: bool,
    vdm_dw: u32,
    term_gpu: u64,
    ds_refused_logged: bool,
    /* what a parked frame never has, kept for the frame being recorded
     * when a parked one is submitted around it ([`flush_parked`]) */
    vis_frame: u64,
    frame_clip: (u32, u32),
    frame_pitch: [u32; PVR_BACKEND_MAX_RT as usize],
    swap_drops_zs: bool,
    frame_swapped: bool,
    /// `Backend::geom_after`: a parked frame keeps what its vertex shaders
    /// sample.
    geom_after: i64,
    /// `Backend::geom_tq`, as `geom_after`.
    #[cfg(feature = "pvr-tq-mipmap")]
    geom_tq: u32,
    /// `Backend::frame_ctx`, `frame_ids`, `frame_nids`, `frame_pinned`.
    ctx: u32,
    ids: [u32; FRAME_IDS],
    nids: u8,
    pinned: bool,
}

/// The id the GL core sees of the kick numbered `n` ([`Backend::holes`]):
/// `n` itself up to `u32::MAX`, then the ids from 2 on again and again, as
/// [`kick_order::next`] counts.
fn kick_id_of(n: i64) -> u32 {
    const WRAP: i64 = u32::MAX as i64;
    if n <= WRAP {
        n as u32
    } else {
        ((n - 2) % (WRAP - 1) + 2) as u32
    }
}

/// The driver's own 32-bit number of the kick with fence `f`, for the words
/// that name a kick to it: 0 is no kick, so 1 follows `u32::MAX`
/// (src/osal/fence32.h, `fence32_of`).
fn driver_fence(f: i64) -> u32 {
    if f <= 0 {
        0
    } else {
        ((f - 1) % i64::from(u32::MAX) + 1) as u32
    }
}

/// The backend's state (`static struct { ... } B` + `B_stats` of the C file).
struct Backend {
    inited: bool,
    st: PvrRenderStatic,
    opt: [u32; PVR_BACKEND_OPT_COUNT],

    pds: Arena,
    /// The PDS programs the open frame has uploaded, for [`pds_put`] to
    /// point a draw at instead of uploading the same words again.
    pds_seen: [PdsSeen; PDS_SEEN_SLOTS],
    /// The kick-USC and coefficient programs the open frame's draws point
    /// at, by their generators' inputs: a draw that matches one reuses its
    /// offset without generating it ([`pds_once_forget`]). Cleared with the
    /// arena; a failed draw's entries go with the bytes it gives back.
    kick_once: [KickOnce; PDS_ONCE_SLOTS],
    coeff_once: [CoeffOnce; PDS_ONCE_SLOTS],
    /// The slot each table replaces next (oldest first).
    kick_once_next: u8,
    coeff_once_next: u8,
    /// The vertex-fetch programs by layout ([`VtxLayout`]), kept across
    /// frames; the slot replaced next.
    vtx_layouts: [VtxLayout; VTX_LAYOUT_SLOTS],
    vtx_layout_next: u8,
    /// The common-store DMA programs by shape ([`DmaShape`]), kept across
    /// frames; the slot replaced next.
    dma_shapes: [DmaShape; DMA_SHAPE_SLOTS],
    dma_shape_next: u8,
    /// The last draw's packed state words, forgotten with the frame and by a
    /// failed draw ([`pds_once_forget`]).
    kept: KeptState,
    gen: Arena,
    vdm: OsalGpuMem,
    /// u16 0..N-1.
    seq_idx: OsalGpuMem,
    seq_idx_count: u32,

    /// Sets of the per-kick resources (the arenas, the VDM stream, the
    /// depth-bias table, the background/EOT PDS page and the clear colour):
    /// the next kick is recorded into one while the GPU still reads the
    /// others. The fields above/below stay the "active" copies; a set is
    /// copied in when a frame starts (`frame_set_activate`) and its fence is
    /// waited for before it is reused, so the set count is how many kicks may
    /// be in flight. A Quick 3D frame is several passes (shadow maps, the
    /// scene, effects), and with two sets a pass could not start until the one
    /// before last had finished.
    sets: [FrameSet; PVR_BACKEND_FRAME_SETS],
    /// The sets in use: the first `nsets` of `sets` ([`ArenaCfg`]).
    nsets: usize,
    /// The active set.
    cur: usize,
    /// The most recent kick submitted (0: none).
    last_fence: i64,
    /// When each frame set last became the set being recorded, on
    /// `set_clock` (0: never); [`Backend::next_set`] takes the oldest.
    set_seq: [u64; PVR_BACKEND_FRAME_SETS],
    set_clock: u64,
    /// Kick numbers (docs/notes/egl-open-frame-across-make-current.md, "Its
    /// own kick number"), 64 bits wide as the fences are; the GL core sees
    /// the id of one ([`kick_id_of`]). A kick's number is its fence plus
    /// `id_base`, plus one for each entry of `holes` at or below it
    /// ([`Backend::number_of_fence`]). A hole is a number a frame was
    /// recorded under when it was parked: no kick is submitted with it. `holes` is ascending; one the completed
    /// kick has passed is folded into `id_base` ([`Backend::holes_fold`]).
    /// With no frame ever parked both are zero and a number is its fence.
    id_base: i64,
    holes: [i64; KICK_HOLES],
    nholes: usize,
    /// The frame set aside by `eglMakeCurrent` ([`frame_park`]); `open`
    /// false: none.
    parked: Frame,
    /// Frames parked, parked frames taken up again by a draw into their
    /// target, and parked frames submitted because something depended on
    /// them, since the back end started (instruments;
    /// [`pvr_backend_parked_counters`]).
    parks: u32,
    park_resumes: u32,
    park_submits: u32,

    /* persistent frag-side objects */
    /// Clear FS USC (one colour dword).
    clear_fs: OsalGpuMem,
    /// Clear FS USC for two colour dwords (RGBA16F targets).
    clear_fs2: OsalGpuMem,
    /// Its kick-USC PDS program.
    bg_kick2_off: u32,
    /// Clear FS USC for three colour dwords (three 8-bit attachments,
    /// [`mrt_clear_dwords`]), and its kick-USC PDS program.
    clear_fs3: OsalGpuMem,
    bg_kick3_off: u32,
    /// Clear FS USC for four colour dwords: an RGBA32I/UI target's clear
    /// quad, and four 8-bit attachments' background clear
    /// ([`mrt_clear_dwords`]).
    clear_fs4: OsalGpuMem,
    /// The kick-USC PDS program of that four-attachment background clear:
    /// built only when the backend draws four targets ([`Backend::eot_pairs`]
    /// 4), after the partial render's slot, so no three-target byte of the
    /// page moves.
    bg_kick4_off: u32,
    /// The clear-attach programs ([`clear_program`], one, two and four
    /// dwords) with their pixel output writes moved to register 1, 2 or 3
    /// ([`clear_program_at`]): a clear of one attachment past the first.
    /// Uploaded on first use.
    clear_fs_at: [[OsalGpuMem; 3]; 3],
    /// bg kick program, bg colour DMA program, EOT data.
    pds_static: OsalGpuMem,
    /// CLEAR_ATTACH_DWORDS dwords.
    bg_color: OsalGpuMem,
    bg_kick_off: u32,
    bg_dma_data_off: u32,
    bg_dma_code_off: u32,
    /* Framebuffer load (frames that start without a colour clear): the
     * first draw of the frame is a full-screen quad whose FS fetches the
     * target's previous texel under each pixel (Mesa's index-list load).
     * The quad's shader descriptors and its synthesised draw live in
     * `FbLoad`, outside this struct. */
    fbload_fs: OsalGpuMem,
    fbload_vs: OsalGpuMem,
    fbload_quad: OsalGpuMem,
    /// One opaque black RGBA8 texel: what GL's incomplete texture, and a
    /// sampler with nothing bound, read as (GL ES 2.0 section 3.7.10). It
    /// replaces the driver's zeroed border page, which gave (0,0,0,0).
    black_tex: OsalGpuMem,
    /// The GPU mipmap quad's fragment program ([`PVR_INTERNAL_MIPGEN`]):
    /// draws level n of a chain by sampling level n-1 at the centre of each
    /// of its texels ([`pvr_generate_mipmap`]).
    mipgen_fs: OsalGpuMem,
    /// The three-levels quad's fragment program ([`PVR_INTERNAL_MIPGEN3`],
    /// [`record_mip_levels`]): uploaded at the first chain drawn with
    /// [`pvr_backend_set_mip_three_levels`] on, so that with it off no
    /// allocation moves.
    mipgen3_fs: OsalGpuMem,
    /// The fence of the last kick of the last chain made on the GPU (0:
    /// none): what [`pvr_return_mipmap_chain`] waits for before the GL core
    /// reads or writes such a chain's levels on the CPU.
    mip_fence: i64,
    /// The newest submitted kick that writes something a vertex shader of
    /// the frame being recorded samples (0: none): a render target's last
    /// render, or the last kick of a mipmap chain made on the GPU
    /// ([`Backend::vs_samples`]). The frame's kick names it
    /// (`PvrRenderKick::frag.geom_after`) while it has not completed, and
    /// the driver then queues the geometry command behind a fence on the
    /// GPU; nothing waits on the CPU.
    geom_after: i64,
    /// The chains render kicks made that may still be in flight: the
    /// texture's address and the chain's last kick (0: free). A chain is in
    /// flight no longer than its last kick, and a frame set a kick bounds
    /// the kicks in flight, so one entry a set holds them all; a new chain
    /// takes its own texture's entry, else the one with the oldest kick.
    mip_made: [(u64, i64); PVR_BACKEND_FRAME_SETS],
    /// Chains made on the GPU, and chains asked for but left to the CPU's
    /// filter, since the backend started (instruments).
    mip_chains: u32,
    mip_chains_refused: u32,
    /// Only the levels over [`MIP_CPU_TAIL_TEXELS`] on the GPU, waited for,
    /// and the tail to the GL core (path B of
    /// docs/notes/am62p-pvr-mipmap-kicks.md). False, the default: every
    /// level on the GPU, nothing waited for. Off since its board run: slower
    /// than the whole chain (see the constant). Set by the host tests of
    /// the prefix.
    mip_cpu_tail: bool,
    /// The chains on the transfer queue ([`mip_chain_tq`]) that have not
    /// been seen complete, `tq[..tq_n]`, the oldest first: the transfer
    /// queue runs them in that order, so their fences rise and the kicks
    /// they run after do not fall. Without the feature `pvr-tq-fence` there
    /// is one at most, and the kick it runs after is `last_fence` for as
    /// long as it is there (the gate in [`flush`]); with it, render kicks go
    /// out while chains are in flight, one entry a chain.
    #[cfg(feature = "pvr-tq-mipmap")]
    tq: [TqChain; TQ_CHAINS],
    #[cfg(feature = "pvr-tq-mipmap")]
    tq_n: usize,
    /// The transfer fence of the newest chain in flight that a vertex
    /// shader of the frame being recorded samples ([`Backend::vs_samples`];
    /// feature `pvr-tq-fence`): the frame's kick then has its geometry wait
    /// for the transfer queue too (`PvrRenderKick::tq_geom`). 0: none.
    #[cfg(feature = "pvr-tq-mipmap")]
    geom_tq: u32,
    /// A transfer chain did not complete: every later chain is drawn with
    /// render kicks.
    #[cfg(feature = "pvr-tq-mipmap")]
    tq_dead: bool,
    /// The extent the PBE clips attachment 0 to in the next frame
    /// [`record_mip_level`] opens, and in the open frame (0, 0: the
    /// target's own extent, every frame but a chain level's). Set only for
    /// the duration of one level's `draw_one`, reset after it whatever it
    /// returned. A level's
    /// frame declares level 1's size as its target, so every level of a
    /// chain renders with one hardware render-target set (the driver keeps
    /// one per size, and the first board run of this path recycled a set
    /// for nearly every level kick), and writes only the level's own
    /// texels through this clip ([`pbe_reg_words`] maxclip).
    mip_clip: (u32, u32),
    frame_clip: (u32, u32),
    /// The row pitch, in texels, of each colour attachment past the first in
    /// the next frame [`record_mip_levels`] opens, and in the open frame (0:
    /// the target's width rounded up to even, every frame but a
    /// three-levels render's): a chain level's storage pitch is its
    /// power-of-two-rounded width ([`mip_chain_layout`]). Set, moved and
    /// reset as `mip_clip` is.
    mip_pitch: [u32; PVR_BACKEND_MAX_RT as usize],
    frame_pitch: [u32; PVR_BACKEND_MAX_RT as usize],
    /// The attachment slots (bit i: slot i) of the draw being recorded, and
    /// of the open frame, that are SRGB8_ALPHA8 attachments beside one of
    /// another format, drawn as RGBA8 ([`srgb_beside_other_as_rgba8`]): their
    /// PBE state sets `gamma` ([`pbe_reg_words_gamma`]) and their frame load
    /// decodes. Set per draw in `pvr_backend_draw`, taken by `frame_begin_with`
    /// and compared by `frame_ends_here`.
    draw_gamma: u8,
    frame_gamma: u8,
    /// fbload FS variants that pack what they read for a float target
    /// (index = gles_surf_rt_class - 1: RGBA16F, R16F, R32F).
    fbload_fs_rt: [OsalGpuMem; 3],
    /// fbload FS variants for an integer target ([`FBLOAD_INT`]): the
    /// pixel's bits read raw and written back as 1, 2 or 4 dwords.
    fbload_fs_int: [OsalGpuMem; 3],
    /// The frame load's programs ([`FBLOAD_ROWS`]) with their pixel output
    /// writes moved up by 1, 2 or 3 registers ([`pixel_output_bytes`]), for
    /// an attachment past the first of a frame that loads several
    /// ([`record_attachment_loads`]). Uploaded when a frame first needs one.
    fbload_fs_at: [[OsalGpuMem; 3]; FBLOAD_ROWS.len()],
    /// The frame load's programs for an attachment spilled to a tile buffer
    /// ([`FBLOAD_TB_ROWS`]) and the clears of one ([`CLEAR_TB`]), uploaded
    /// when a frame first needs one ([`tile_program`]).
    fbload_tb: [OsalGpuMem; FBLOAD_TB_ROWS.len()],
    clear_tb: [OsalGpuMem; CLEAR_TB.len()],
    /// The tile buffer whose address the next recorded draw's fragment
    /// program finds at its first pair (`tile_buffer_sh`): None for every
    /// draw of the application (tile buffer 0 there), k for the load or
    /// clear quad of the attachment spilled to tile buffer k
    /// ([`attachment_tile_buffer`], [`record_tile_quad`]).
    tb_quad: Option<u8>,
    /// The masked clear FS variants ([`CLEAR_MASKED`]), in its order.
    clear_mask_fs: [OsalGpuMem; CLEAR_MASKED_N],
    /// This frame begins with a colour clear.
    frame_cleared: bool,
    /// This frame's first object reloads the target's colour (it began
    /// without a colour clear): a colour clear can no longer join it.
    frame_loads_color: bool,
    /// The open frame renders into the surface being swapped: its kick
    /// stores no depth/stencil. Set by `pvr_backend_surface_swapped`,
    /// consumed by the next flush.
    swap_drops_zs: bool,
    /// Kicks whose depth/stencil store the swap dropped (instrument).
    swap_zs_dropped: u32,
    /// The open frame renders into the surface being swapped (set by
    /// `pvr_backend_surface_swapped`, whatever the option above says): its
    /// kick is the frame's last, so it keeps no samples ([`MsStore`]).
    frame_swapped: bool,
    /// The samples of the multisampled targets across a split, one store a
    /// target ([`MsStores`]).
    ms: MsStores,
    /// Load/clear quads recorded ahead of the app's draws.
    frame_quads: u32,
    /// Tile buffers this frame's fragment shaders spilled outputs into: the
    /// end-of-tile program loads the last attachment back from one.
    frame_tile_buffers: u32,
    /// The most shared registers a fragment program recorded in this frame
    /// takes: caps the kick's tiles in flight ([`fs_shared_tiles_in_flight`]).
    frame_fs_shared_dw: u32,
    eot_data_off: u32,
    eot_data_local: u32,
    /// The partial render's own end-of-tile PDS data (docs/notes/pvr-pr-eot.md
    /// 3.6): one PDS_ALIGN slot after the normal one, same program.
    eot_pr_data_off: u32,
    eot_pr_data_local: u32,
    bg_dma_data_dw: u32,
    bg_dma_temps: u32,
    /// The partial render's load shader, programs and scratches
    /// ([`PVR_BACKEND_OPT_PARTIAL_RENDER`]): all zero until the option's
    /// first kick.
    pr: PrLoad,
    /// [`pvr_backend_set_option`] set or cleared
    /// [`PVR_BACKEND_OPT_PARTIAL_RENDER`]: [`pvr_backend_init`] then keeps
    /// that value instead of the driver's knob. Survives init.
    pr_opt_set: bool,

    /* current frame */
    frame_open: bool,
    /// The GL context that was current when the frame began (0: none), for
    /// the kick descriptor: a parked frame is submitted while another
    /// context is current.
    frame_ctx: u32,
    /// The kick numbers the frame was recorded under before its present one
    /// ([`pvr_backend_kick_id`]): one for each time it was parked, and the
    /// numbers it took over from a parked frame submitted while it was
    /// being recorded ([`flush_parked`]). What the GL core stamped with them
    /// is in this frame's kick, so they are pending until that kick has
    /// completed ([`FrameSet::ids`] after the submit).
    frame_ids: [u32; FRAME_IDS],
    frame_nids: u8,
    /// The frame cannot be parked any more: frees the back end held for it
    /// went to the OSAL tagged with the next kick ([`held_release`]), which
    /// this frame must therefore be.
    frame_pinned: bool,
    ndraws: u32,
    /// Primitives tiled into the open kick.
    prims: u32,
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    /// Attachment 0's row pitch in pixels ([`crate::backend::draw_pitch`]):
    /// the PBE's line stride and the load's texture stride.
    target_pitch: u32,
    /// `GLES_SURF_*`.
    target_format: u8,
    /// `GlesDraw::target_alpha_bits` of the frame's attachment 0: 0 means the
    /// GL format has no alpha, so the PBE writes 1 there.
    target_alpha_bits: u8,
    /// The frame's target orientation (for a synthesised object).
    target_flip_y: bool,
    /// Per attachment slot of the frame: the channels (bit 0 R .. bit 3 A)
    /// its GL format lacks in a store that has them
    /// (`gl::framebuffer::bound_target_absent_channels`, taken when the
    /// frame opens); the PBE writes 0, 0, 1 there ([`pbe_swizzle`]).
    target_absent: [u8; PVR_BACKEND_MAX_RT as usize],
    /// Colour attachments beyond the first (a G-buffer pass writes three):
    /// `[0]` mirrors `target_gpu`/`w`/`h`/`format`, and `num_targets` 0 means
    /// one.
    targets: [GlesDrawTarget; PVR_BACKEND_MAX_RT as usize],
    num_targets: u8,
    /// The end-of-tile pairs every render's data is generated for, and the
    /// most colour attachments a frame keeps: [`eot_pds_pairs`] of
    /// [`eot_four_rt`], latched by [`pvr_backend_init`] (three, or four with
    /// the driver's `pvr_render_eot_four_rt`).
    eot_pairs: u32,
    /// The frame's target sample count.
    samples: u32,
    clear_rgba: [f32; 4],
    clear_depth: f32,
    clear_stencil: u8,
    /* depth/stencil memory of the frame's target (none: on-chip only) and
     * whether this kick loads them back (a kick always stores them) */
    ds: [DsBuf; PVR_BACKEND_MAX_DS],
    /// Planes of buffers let go while they held only a clear value
    /// (src/core/ds_retention.rs): given back when their key is drawn again.
    ds_parked: Parked<DsKey, Plane, PVR_BACKEND_MAX_DS>,
    /// What `ds_make_room` took back from `ds_parked` for the frame it admits:
    /// `frame_begin` starts the new buffers from these clear values.
    ds_restore: [Plane; 2],
    /// Planes `pvr_backend_ds_write` wrote into objects no buffer held yet
    /// (a blit into a depth/stencil renderbuffer never drawn into): the
    /// object's first frame starts from them ([`ds_seed_staged`]).
    ds_stage: super::ds_stage::DsStage,
    /// The frame's whole clears of the depth and the stencil (Undefined:
    /// none), and whether a draw of the frame wrote them: what the kick
    /// leaves in the frame's buffers (`ds_settle`).
    frame_clr: [Plane; 2],
    frame_wrote: [bool; 2],
    /// `GlesDraw::ds_id` and `ds_persist` of the frame, so a draw that wants
    /// a different depth/stencil buffer ends this frame rather than joining
    /// it. Two framebuffer objects can share one colour buffer and keep
    /// depth/stencil of their own (dEQP's fbo.render.shared_colorbuffer and
    /// .shared_depthbuffer are built on it), and the colour address, size and
    /// sample count -- all this used to compare -- are then identical.
    frame_ds_id: u32,
    frame_ds_persist: bool,
    /// The frame's depth/stencil buffer (the C `frame_ds` pointer), or why
    /// it has none.
    frame_ds: DsStore,
    /// With depth and stencil kept apart ([`split_zs_on`]) and the frame's two
    /// renderbuffers: the stencil's own buffer, which the ISP loads and
    /// stores through CR_ISP_STENCIL_LOAD_BASE with its separate-stencil
    /// enable; `frame_ds` then holds the depth. `NoAttachment`: the stencil
    /// is in `frame_ds` (packed D24S8).
    frame_s: DsStore,
    /// Attachments whose contents were lost (their buffer could not be
    /// allocated), per half: [`ds_refuse_lost`].
    ds_lost: [DsLost; DS_LOST_MAX],
    nds_lost: usize,
    /// Draws and clears refused for a depth/stencil the backend could not
    /// keep (`pvr_backend_ds_refused`), and whether this frame logged one.
    ds_refused: u32,
    ds_refused_logged: bool,
    /// Draws refused because every one of the PVR_BACKEND_MAX_DS buffers held
    /// contents GL keeps ([`ds_make_room`]); not in `ds_refused`.
    ds_full_refused: u32,
    /// The most depth/stencil buffers held at once since the process began,
    /// and the most bytes they held at once ([`ds_report`]); 0 slots: the
    /// backend never allocated one.
    ds_slots_peak: u32,
    ds_bytes_peak: usize,
    /// Buffers given up to make room for another target's ([`ds_make_room`]):
    /// each one is a free and a new allocation, and a count that grows with
    /// the frames says the application uses more targets than there are
    /// slots.
    ds_given_up: u32,
    /// Draws that sampled a depth texture from its depth buffer, no CPU
    /// resolve ([`depth_buffer_binding`]), and draws whose binding named a
    /// buffer that was not there to sample (black instead).
    depth_direct: u32,
    depth_refused: u32,
    /// Depth/stencil buffer requests ([`ds_get`]): the buffers' age.
    ds_clock: u32,
    /// The frame arenas' high-water marks over every kick recorded so far,
    /// bytes: [GENERAL arena, PDS arena, VDM stream] (the owner report).
    arena_hw: [u32; 3],
    /// The frame's (depth_id, depth_gen, stencil_id, stencil_gen).
    frame_zs: [u32; 4],
    /// DBIAS_MAX_ENTRIES x 3 floats.
    dbias: OsalGpuMem,
    /// Entries used by this frame.
    ndbias: u32,
    /// The last entry (draws with the same state share it).
    dbias_last: [f32; 3],
    /// Occlusion queries (docs/es3/occlusion-query.md 3.2): the result areas
    /// (VIS_SLOTS x VIS_SLOT_BYTES, allocated by the first query), the
    /// handles counted by the open frame, per area the kick that writes it
    /// (0: free) and the handles it holds, and per handle the sum of its
    /// completed kicks' counts, and whether some count was lost.
    vis: OsalGpuMem,
    vis_frame: u64,
    vis_fence: [i64; VIS_SLOTS],
    vis_mask: [u64; VIS_SLOTS],
    vis_sum: [u64; GLES_QUERY_HANDLES as usize],
    vis_lost: u64,
    /// SCISSOR_MAX_ENTRIES x 2 dwords.
    scissor: OsalGpuMem,
    /// Entries used by this frame.
    nscissor: u32,
    scissor_last: [u32; 2],
    load_depth: bool,
    load_stencil: bool,
    warned_no_psize: bool,
    warned_load: bool,
    warned_ds: bool,
    /// A fragment varying iterated from an offset the vertex shader does not
    /// write there (an unlinked shader) was reported.
    ///
    /// (Upstream's `warned_dbias_full` / `warned_scissor_full` have no
    /// counterpart: a full per-frame depth-bias or scissor table splits the
    /// frame here instead of reusing another draw's entry, so there is
    /// nothing to warn about.)
    warned_varying: bool,
    /// The stage pairs whose varyings the open frame checked
    /// ([`check_varyings_once`]); the slot replaced next.
    varying_pairs: [(usize, usize); VARYING_PAIR_SLOTS],
    varying_pairs_next: u8,
    /// Sampler image addresses outside the heaps reported so far.
    warned_tex_addr: u32,
    /// A colour attachment past the pixel's output registers was reported.
    warned_out_regs: bool,
    /// A kick with more attachments than its fragment shader writes outputs.
    warned_mrt_outputs: u32,
    /// A draw refused because its fragment stage needed more common-store
    /// DMA kicks than the program holds (reported once).
    warned_dma_kicks: bool,
    /// A draw refused because draw buffer 0 was GL_NONE while a later one
    /// was written (review R-09; reported once).
    warned_draw_buffer0: bool,
    /// Bring-up lines left for the multi-attachment emit words.
    mrt_log_left: u32,
    /// Bring-up lines left for the per-kick summary.
    kick_log_left: u32,
    /// Bring-up lines left for the per-draw shader/texture summary.
    draw_log_left: u32,
    /// A draw was dropped because it cannot fit a frame or be split.
    warned_big: bool,
    vdm_dw: u32,
    /// Per-draw dumps still allowed (see [`pvr_backend_set_option`]).
    dbg_draws_left: u32,
    /// Terminate block of the last draw's PPP.
    term_gpu: u64,

    /// The kick descriptor handed to the OSAL. Built in place (zeroed, then
    /// field writes) so that its padding bytes are zero like the C memset's:
    /// the descriptor crosses the OSAL as raw bytes.
    kick: PvrRenderKick,

    /* `B_stats`: not part of the state pvr_backend_init() resets */
    kicks: u32,
    waits: u32,
    /// Fence waits that gave up (WAIT_MS) with the kick still incomplete.
    wait_timeouts: u32,
    draws_total: u32,
    tiles_total: u32,
    /// What the kicks were spent on: full-screen quads the driver added to
    /// reload colour or clear, and kicks a frame was split into because one
    /// could not hold the geometry.
    quads_total: u32,
    splits_total: u32,
    /// Draws recorded as nothing because they can touch no pixel (draw_box).
    draws_empty_box: u32,
}

/// The framebuffer-load quad's hand-built shader descriptors and the draw
/// synthesised from them. Kept off the stack like the C `B.load_draw`, and
/// outside [`Backend`] because `record_draw` reads the draw (and, through its
/// `vs`/`fs` pointers, the descriptors) while it mutates the backend state.
struct FbLoad {
    vs_sh: ShcShader,
    fs_sh: ShcShader,
    /// The float-target load FS variants (as `Backend::fbload_fs_rt`).
    fs_rt_sh: [ShcShader; 3],
    /* Float targets are cleared by a full-screen quad drawn with the clear
     * USC as its FS (the background object leaves their pixels untouched on
     * silicon: gl_test case 44). The packed colour is the quad's uniform. */
    clear_fs_sh: ShcShader,
    clear_fs2_sh: ShcShader,
    /// The four-dword clear (RGBA32I/UI targets).
    clear_fs4_sh: ShcShader,
    /// The clears of an attachment spilled to a tile buffer ([`CLEAR_TB`]).
    clear_tb_sh: [ShcShader; CLEAR_TB.len()],
    /// The integer-target load FS variants (as `Backend::fbload_fs_int`).
    fs_int_sh: [ShcShader; 3],
    clear_pack: [u32; 4],
    /// The masked clear variants' metadata (as `Backend::clear_mask_fs`), and
    /// the clear colour they read: four floats, clear.frag's uniform.
    clear_mask_sh: [ShcShader; CLEAR_MASKED_N],
    clear_rgba: [f32; 4],
    /// The frame load's uniform, `u_flip`: gl_FragCoord.y's pair again
    /// ([`fragcoord_y_pair`]), so that y * s + o undoes the flip the
    /// compiler applies and the fetch reads the pixel's own memory row.
    load_flip: [f32; 2],
    load_draw: GlesDraw,
    /// What the frame's load bound for each colour attachment it restored,
    /// by attachment slot (`gpu` 0 for one it did not load): attachment 0's
    /// is the quad above, the others' [`record_attachment_loads`]'.
    loads: [AttachmentLoad; PVR_BACKEND_MAX_RT as usize],
    /// The GPU mipmap quad's fragment program as our compiler recorded it
    /// (`mipgen.frag`: one texture, the uniform block `u_scale`) and the
    /// block's two floats, 1 / the level's width and height
    /// ([`record_mip_level`]; its draw is [`MIP_DRAW`]).
    mip_fs_sh: ShcShader,
    mip_scale: [f32; 2],
    /// The three-levels quad's program as our compiler recorded it
    /// (`mipgen3.frag`: one texture, the block `u_l1`, `u_l2`, `u_l3`) and
    /// the block, (1/W, 1/H, W, H) of each level ([`record_mip_levels`]).
    mip3_fs_sh: ShcShader,
    mip3_u: [f32; 12],
}

/// Keep a framebuffer's depth and stencil apart when they are two
/// renderbuffers (on, measured on the AM62P: dEQP fbo 646/0 apart against
/// 632/14 packed, and gl_test 123 zsapart passing, both at 5ba5cc97 and
/// again on the identity-keyed build at 0b17df0d; am62p-board): the depth
/// in a D24S8 buffer of its own, under the depth object's identity
/// (`GlesDraw::depth_id` / `depth_gen`, [`zs_keys`]), and the stencil in a
/// buffer of its own under the stencil object's, loaded and stored through
/// CR_ISP_STENCIL_LOAD_BASE with the separate-stencil enable (cr.xml
/// ISP_STENCIL_LOAD_BASE.enable). Packed, one D24S8 buffer per (depth,
/// stencil) pair, two FBOs sharing a depth renderbuffer with stencils of
/// their own each got a fresh depth: dEQP
/// fbo.render.shared_depthbuffer.*_stencil_index8 (7) and, since the orphan
/// rule moves a deleted-but-attached stencil to another name,
/// recreate_stencilbuffer.no_rebind_*_stencil_index8 (7) on the AM62P
/// (a60104c2). The V3D's `v3d_split_zs` is the same fix. Mesa never pairs a
/// depth buffer with a separate stencil (Vulkan has one depth/stencil
/// attachment), so the stencil buffer is given a whole D24S8 buffer's bytes
/// whatever the ISP stores per sample (the ISP's separate-stencil layout is
/// still unread; the pictures agree). With the `test-knobs` feature,
/// `pvr_debug_set_split_zs(false)` packs them again: gl_test 123 runs both
/// arms. Read when a frame opens; buffers kept under the other setting are
/// not reused. A test knob, so in the `pvr_debug_*` namespace the gate reads
/// (tools/check.sh "no test knob in the artefact"), as the GC7000's
/// `gc_debug_*`.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut pvr_debug_split_zs: i32 = 1;

/// Set [`pvr_debug_split_zs`]; returns the previous setting (gl_test 123's
/// `v3d_split_zs` signature).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn pvr_debug_set_split_zs(on: bool) -> bool {
    let was = split_zs_on();
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_debug_split_zs).write(i32::from(on)) }
    if was != on {
        glog_once!(
            "pvr_backend: depth and stencil {} (pvr_debug_set_split_zs)",
            if on { "apart" } else { "in one buffer" }
        );
    }
    was
}

/// Are a framebuffer's depth and stencil kept apart? Always, unless a
/// `test-knobs` build has set `pvr_debug_set_split_zs(false)`.
pub fn split_zs_on() -> bool {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: a plain read of an int only the setter writes.
        (unsafe { core::ptr::addr_of!(pvr_debug_split_zs).read() }) != 0
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        true
    }
}

/// GL_LUMINANCE, GL_ALPHA and GL_LUMINANCE_ALPHA textures are stored narrow
/// (1, 1 and 2 bytes a texel) instead of expanded into RGBA8: a 2048x2048
/// L8 chain is 5.3 MiB instead of 21.3 (the AM62P's texture.size.2d
/// 2048x2048_l8_mipmap ran out of the 128 MiB carve-out), sampled with pack
/// info 0x140 (see `tex_desc_sampler`). Measured on the AM62P at 0b17df0d:
/// the 2048x2048 L8 mip chain frees 16,384 KiB less at close (26,755
/// against 43,139 KiB), and texture is 730/77 in all three arms with
/// identical failing sets; gl_test 132 passes in all three. With the
/// `test-knobs` feature, `pvr_debug_set_narrow_la` selects the arm: 0 the
/// RGBA8 store, 1 the default, 2 narrow with pack info 0x11f. Read when a
/// texture's storage is laid out: a texture keeps the layout it was created
/// with. A test knob, in the `pvr_debug_*` namespace (see
/// [`pvr_debug_split_zs`]); the GC7000's `gc_debug_narrow_la` is its twin.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub static mut pvr_debug_narrow_la: i32 = 1;

/// Set [`pvr_debug_narrow_la`]; returns the previous value (gl_test 132 runs
/// every arm and puts it back).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn pvr_debug_set_narrow_la(mode: i32) -> i32 {
    let was = narrow_la_mode();
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_debug_narrow_la).write(mode) }
    was
}

/// The narrow store's arm: 1 (narrow, pack info 0x140) unless a `test-knobs`
/// build has set `pvr_debug_set_narrow_la`.
fn narrow_la_mode() -> i32 {
    #[cfg(feature = "test-knobs")]
    {
        // SAFETY: a plain read of an int only the setter writes.
        unsafe { core::ptr::addr_of!(pvr_debug_narrow_la).read() }
    }
    #[cfg(not(feature = "test-knobs"))]
    {
        1
    }
}

/// Are L8 / A8 / LA8 stored narrow?
pub fn narrow_la_on() -> bool {
    narrow_la_mode() != 0
}

/// gl_FragCoord.y's pair for draw `d`, (scale, offset): (-1, height) on a
/// target stored top-down (`flip_y`), (1, 0) on any other (see where
/// `record_draw` DMAs it). The frame load's `u_flip` is the same pair.
fn fragcoord_y_pair(d: &GlesDraw) -> [f32; 2] {
    if d.flip_y {
        [-1.0, d.target_h as f32]
    } else {
        [1.0, 0.0]
    }
}

/// The output dwords the background clear writes when the frame's
/// attachments are several (at most [`Backend::eot_pairs`], three or four)
/// and each is 8-bit or integer: the register after the last attachment's,
/// as the end-of-tile emit lays them out ([`attachment_out_reg`]: one
/// register per 8-bit attachment, an integer attachment's packed dwords on
/// an even register when two or more). Else 0 (the single-target programs).
/// Then each attachment's packed clear colour is uploaded at its registers
/// ([`mrt_clear_registers`]) and the background object runs the n-dword
/// clear program (two: the RGBA16F one, which is the same moves; three:
/// PVR_USC_CLEAR_FS3; four: the RGBA32UI one, `bg_kick4_off`, built only
/// on a four-pair backend), so every attachment starts from the clear
/// colour; the one-dword program writes pixel output 0 alone, and the other
/// attachments were emitted from output registers nothing wrote (gl_test
/// 106 mrt3: the clear reached only draw buffer 0). Measured on the AM62P
/// at cece5c23 (Linux path, online pair) with 8-bit attachments: 106 mask 0
/// with it, mask 6 without, 55 and the regression set 29/29 in both arms.
/// Not with a float-class attachment among them (the background object
/// leaves those pixels untouched on silicon, [`clears_by_quad`]), nor past
/// the pixel's four registers, nor four on a three-pair backend. A clear of
/// some draw buffers only (`clear_target_mask`), or of several that the
/// background object cannot clear while one is integer, never reaches it:
/// [`pvr_backend_draw`] makes it per-target quads
/// ([`clear_by_target_quads`]).
fn mrt_clear_dwords(b: &Backend) -> u32 {
    let fmt = |i: usize| if i != 0 { b.targets[i].format } else { b.target_format };
    mrt_clear_regs(b.num_targets as usize, b.eot_pairs, frame_out_base(b), fmt)
}

/// [`mrt_clear_dwords`] for the frame a draw `d` would open: the same walk
/// over the draw's targets ([`frame_begin_with`] keeps `eot_pairs` of them,
/// attachment 0 the draw's own target).
fn mrt_clear_dwords_of(d: &GlesDraw, eot_pairs: u32) -> u32 {
    let n = (if d.num_targets > 1 { d.num_targets } else { 1 }).min(eot_pairs as u8) as usize;
    let fmt = |i: usize| if i != 0 { d.targets[i].format } else { d.target_format };
    mrt_clear_regs(n, eot_pairs, u32::from(d.targets[0].out_shift), fmt)
}

/// [`mrt_clear_dwords`]'s walk over `n` attachments of formats `fmt(i)` on
/// an `eot_pairs`-pair backend, from output register `base` (the frame's
/// [`frame_out_base`]). A list that starts past draw buffer 0 (`base` != 0)
/// takes this clear for one attachment too: the one-dword background clear
/// writes register 0, which its emit does not read; the registers below
/// `base` start from 0 ([`mrt_clear_registers`]).
fn mrt_clear_regs(n: usize, eot_pairs: u32, base: u32, fmt: impl Fn(usize) -> u8) -> u32 {
    let least = if base != 0 { 1 } else { 2 };
    if !(least..=eot_pairs as usize).contains(&n) {
        return 0;
    }
    let mut out = base;
    for i in 0..n {
        let f = fmt(i);
        if rt_class(f) != 0 {
            return 0;
        }
        let regs = surf_out_dwords(f);
        if regs >= 2 && out & 1 != 0 {
            out += 1;
        }
        out += regs;
    }
    /* a program for that many dwords: one, two and three always, four only
     * where its kick was built (`bg_kick4_off`) */
    if out > PVR_BACKEND_MAX_OUT_REGS || (out == 4 && eot_pairs != 4) {
        return 0;
    }
    out
}

/// What the pixel's output registers start from under the background
/// clear of several attachments ([`mrt_clear_dwords`] dwords of them): each
/// attachment's clear colour packed for its format ([`clear_uniform`]: the
/// RGBA8 bytes, an integer attachment's raw dwords) at the registers the
/// end-of-tile emit stores it from ([`attachment_out_reg`]). A register no
/// attachment takes (the odd one before a two-dword attachment) is 0.
fn mrt_clear_registers(b: &Backend) -> [u32; PVR_BACKEND_MAX_OUT_REGS as usize] {
    let mut regs = [0u32; PVR_BACKEND_MAX_OUT_REGS as usize];
    for i in 0..(b.num_targets as usize).min(b.targets.len()) {
        let fmt = if i != 0 { b.targets[i].format } else { b.target_format };
        let Some(reg) = attachment_out_reg(b, i) else { break };
        let packed = clear_uniform(fmt, &b.clear_rgba);
        let n = surf_out_dwords(fmt) as usize;
        regs[reg as usize..reg as usize + n].copy_from_slice(&packed[..n]);
    }
    regs
}

/// The TA object type of a point sprite on this target: SPRITE_10UV on a
/// target stored y-up (an FBO, and a pbuffer since orientation step 1),
/// SPRITE_01UV elsewhere. gl_PointCoord's origin is the top of the WINDOW;
/// with SPRITE_01UV the iterator's t starts at the top of the STORED image,
/// which is the window only on a target stored top-down, so a y-up target
/// takes the kind that mirrors t, for every program, the table's pco
/// programs included, which a shader rewrite could not. ppp.xml's OBJTYPE
/// has three sprite kinds -- SPRITE_10UV (2), SPRITE_UV (3), SPRITE_01UV
/// (4); the board chose: dEQP-GLES2 builtin_variable.pointcoord, which
/// draws into a pbuffer, passes with SPRITE_10UV and fails with SPRITE_UV
/// and with SPRITE_01UV, and gl_test is 83/105 in all three (AM62P Linux,
/// 27ebd89a).
fn point_objtype(flip_y: bool) -> u32 {
    if !flip_y {
        PVR_TA_OBJTYPE_SPRITE_10UV
    } else {
        PVR_TA_OBJTYPE_SPRITE_01UV
    }
}

/// The `ds` keys a frame's depth and stencil live under. Off (or a window,
/// whose ids carry bit 31, or one object on both points): one packed buffer
/// per `ds_id`, as always. With `split` and an FBO whose depth is its own
/// object, the depth under that object's identity (`depth_id`, `depth_gen`:
/// a serial that follows the object through the orphan rule, and a stamp
/// that moves when its storage is specified again), shared by every FBO
/// that attaches it, and a stencil object on the other point under its own
/// (`stencil_id`, `stencil_gen`) as a separate buffer. A stencil-only FBO
/// keeps the packed buffer.
fn zs_keys(d: &GlesDraw, split: bool) -> (DsKey, Option<DsKey>) {
    let window = crate::gl::context::ds_id_is_window(d.ds_id) || crate::gl::context::ds_id_is_window(d.depth_id);
    if split && !window && d.depth_id != 0 && d.depth_id != d.stencil_id {
        let depth = DsKey { kind: DS_DEPTH, id: d.depth_id, gen: d.depth_gen };
        let stencil = (d.stencil_id != 0).then_some(DsKey { kind: DS_STENCIL, id: d.stencil_id, gen: d.stencil_gen });
        (depth, stencil)
    } else {
        (DsKey { kind: DS_PACKED, id: d.ds_id, gen: 0 }, None)
    }
}

/// The masked clear programs: internal/es/clear.frag's blend variants for a
/// colour mask (the channels left off are read back from the pixel,
/// `uses_fbfetch`), for each partial mask M = 1..=14 (bit 0 R .. 3 A, set =
/// written) -- first the RGBA8 forms, then the RGBA16F ones. The PowerVR has
/// no per-channel colour write mask in the ISP or the PBE: our compiler
/// lowers a write mask into the fragment shader (as Mesa's pvr does,
/// pvr_arch_pipeline.c, `rt->write_mask` into `blend_opts.rt[].colormask`).
/// Rows of [`PVR_INTERNAL_TABLE`] (`internal powervr clear_m*`).
const CLEAR_MASKED_N: usize = 28;
#[rustfmt::skip]
const CLEAR_MASKED: [usize; CLEAR_MASKED_N] = [
    PVR_INTERNAL_CLEAR_M1, PVR_INTERNAL_CLEAR_M2, PVR_INTERNAL_CLEAR_M3, PVR_INTERNAL_CLEAR_M4,
    PVR_INTERNAL_CLEAR_M5, PVR_INTERNAL_CLEAR_M6, PVR_INTERNAL_CLEAR_M7, PVR_INTERNAL_CLEAR_M8,
    PVR_INTERNAL_CLEAR_M9, PVR_INTERNAL_CLEAR_MA, PVR_INTERNAL_CLEAR_MB, PVR_INTERNAL_CLEAR_MC,
    PVR_INTERNAL_CLEAR_MD, PVR_INTERNAL_CLEAR_ME,
    PVR_INTERNAL_CLEAR_M1_F16X4, PVR_INTERNAL_CLEAR_M2_F16X4, PVR_INTERNAL_CLEAR_M3_F16X4,
    PVR_INTERNAL_CLEAR_M4_F16X4, PVR_INTERNAL_CLEAR_M5_F16X4, PVR_INTERNAL_CLEAR_M6_F16X4,
    PVR_INTERNAL_CLEAR_M7_F16X4, PVR_INTERNAL_CLEAR_M8_F16X4, PVR_INTERNAL_CLEAR_M9_F16X4,
    PVR_INTERNAL_CLEAR_MA_F16X4, PVR_INTERNAL_CLEAR_MB_F16X4, PVR_INTERNAL_CLEAR_MC_F16X4,
    PVR_INTERNAL_CLEAR_MD_F16X4, PVR_INTERNAL_CLEAR_ME_F16X4,
];

/// The frame load's programs by render-target class (1 RGBA16F, 2 R16F, 3
/// R32F): internal/es/fbload.frag's variant packing the texel for it.
const FBLOAD_RT: [usize; 3] = [PVR_INTERNAL_FBLOAD_F16X4, PVR_INTERNAL_FBLOAD_F16, PVR_INTERNAL_FBLOAD_F32];

/// The frame load's programs for an integer target, by the dwords its pixel
/// takes (1, 2, 4): internal/es/fbload_int.frag compiled for the R32UI,
/// RG32UI and RGBA32UI layouts, the target bound as a raw unsigned texel of
/// its size ([`int_load_texfmt`]).
const FBLOAD_INT: [usize; 3] = [PVR_INTERNAL_FBLOAD_U32, PVR_INTERNAL_FBLOAD_U32X2, PVR_INTERNAL_FBLOAD_U32X4];

/// Its index in [`FBLOAD_INT`] for a pixel of `dwords` output dwords.
const fn fbload_int_index(dwords: u32) -> usize {
    match dwords {
        1 => 0,
        2 => 1,
        _ => 2,
    }
}

/// Every program of the frame load, by [`fbload_row`]: RGBA8's, the float
/// classes' ([`FBLOAD_RT`]) and the integer layouts' ([`FBLOAD_INT`]).
const FBLOAD_ROWS: [usize; 7] = [
    PVR_INTERNAL_FBLOAD,
    PVR_INTERNAL_FBLOAD_F16X4,
    PVR_INTERNAL_FBLOAD_F16,
    PVR_INTERNAL_FBLOAD_F32,
    PVR_INTERNAL_FBLOAD_U32,
    PVR_INTERNAL_FBLOAD_U32X2,
    PVR_INTERNAL_FBLOAD_U32X4,
];

/// The frame load's programs for an attachment spilled to a tile buffer, by
/// [`fbload_row`] as [`FBLOAD_ROWS`]: the same sources compiled with their
/// output behind a four-register target (`spill@RT` in
/// tools/shaders/precompiled.list), so each stores the pixel's dwords to
/// tile buffer 0 -- the attachment's own tile buffer, whose address the
/// draw puts there ([`Backend::tb_quad`]) -- and writes no output register.
const FBLOAD_TB_ROWS: [usize; 7] = [
    PVR_INTERNAL_FBLOAD_TB,
    PVR_INTERNAL_FBLOAD_TB_F16X4,
    PVR_INTERNAL_FBLOAD_TB_F16,
    PVR_INTERNAL_FBLOAD_TB_F32,
    PVR_INTERNAL_FBLOAD_TB_U32,
    PVR_INTERNAL_FBLOAD_TB_U32X2,
    PVR_INTERNAL_FBLOAD_TB_U32X4,
];

/// The clear of an attachment spilled to a tile buffer, by the packed
/// colour's dwords (1, 2, 4: [`fbload_int_index`]'s order): our encoder's
/// `tile_clear:N` (`powervr::assemble::build_clear_tile`), shared registers
/// 0..N stored to the tile buffer whose address pair is at
/// [`CLEAR_TB_SH`].
const CLEAR_TB: [&[u32]; 3] = [&PVR_INTERNAL_CLEAR_TB1, &PVR_INTERNAL_CLEAR_TB2, &PVR_INTERNAL_CLEAR_TB4];

/// `build_clear_tile`'s tile-buffer address pair (`CLEAR_TILE_SH`) and
/// temporaries (`CLEAR_TILE_TEMPS`); tests/es3_pvr_spill_load.rs holds them
/// to the encoder's.
pub const CLEAR_TB_SH: u16 = 4;
pub const CLEAR_TB_TEMPS: u16 = 12;

/// The [`FBLOAD_ROWS`] index of the program that loads a `fmt` attachment,
/// as [`record_frame_quad`] picks it for attachment 0: an integer target's
/// layout, else its float class (0 for the RGBA8 one).
fn fbload_row(fmt: u8) -> usize {
    if raw_lanes(fmt) {
        4 + fbload_int_index(surf_out_dwords(fmt))
    } else {
        pixel_class(fmt) as usize
    }
}

/// What the frame's load bound for one colour attachment
/// ([`FbLoad::loads`]): its program (the [`FBLOAD_ROWS`] index and the
/// code's address), the attachment as the texture it read, and the first
/// pixel output register it wrote (`PVR_BACKEND_MAX_OUT_REGS + k` for one
/// stored to tile buffer k, [`record_tile_load`]).
#[derive(Clone, Copy)]
struct AttachmentLoad {
    row: usize,
    fs_usc_gpu: u64,
    tex: GlesTextureBind,
    out_reg: u32,
}

/// The byte offsets of the pixel output writes of one of the frame load's
/// programs ([`FBLOAD_ROWS`]), output register 0 first, and how many there
/// are. Each is the destination byte of a move into the special bank at
/// index 32 + k (pixel output k): a one-instruction main group (`da` 3, the
/// single-source `byp`, upper source and ISS zero) whose eighth byte is the
/// `1_1b6i` destination, 0x20 | k. The groups are walked by their headers'
/// lengths (words in the low nibble, 0 for 16). None when the walk does not
/// end on the last byte or the writes are not outputs 0, 1, ... in order:
/// a program laid out otherwise is not moved. The host tests decode every
/// row and check these are exactly its output writes.
fn pixel_output_bytes(words: &[u32]) -> Option<([usize; 4], usize)> {
    let byte = |i: usize| (words[i / 4] >> (i % 4 * 8)) as u8;
    let end = words.len() * 4;
    let (mut at, mut n, mut off) = ([0usize; 4], 0usize, 0usize);
    while off + 2 <= end {
        let len = match byte(off) & 0xf {
            0 => 32,
            w => 2 * w as usize,
        };
        if off + len > end {
            return None;
        }
        if len >= 8
            && byte(off) >> 4 == 3
            && byte(off + 3) == 0x87
            && byte(off + 5) == 0
            && byte(off + 6) == 0
            && byte(off + 7) & 0xfc == 0x20
        {
            if n == at.len() || usize::from(byte(off + 7) & 3) != n {
                return None;
            }
            at[n] = off + 7;
            n += 1;
        }
        off += len;
    }
    (off == end && n != 0).then_some((at, n))
}

/// The pixel output register the frame's attachment 0 starts the walk at:
/// the draw buffers its list dropped (`targets[0].out_shift`,
/// glDrawBuffers({GL_NONE, ATT1, ..})), one register each. The program
/// writes fragment output n at register n when every output is one 8-bit
/// register (`chain::build_fragment_with`'s several-outputs path, the only
/// one a shifted list is drawn with, [`shifted_list_drawn`]), so target k,
/// output k + shift, is at register k + shift. 0 for every other frame.
fn frame_out_base(b: &Backend) -> u32 {
    u32::from(b.targets[0].out_shift)
}

/// Whether a draw whose list starts past draw buffer 0 (`out_shift` != 0,
/// review R-09) is drawn: every attachment it writes is one 8-bit output
/// register (no integer, float-class, sRGB or RGB10_A2 one: their programs
/// do not place output n at register n), one sample, the dropped draw
/// buffers and the list within the pixel's four registers, and a background
/// clear that writes the list's registers from the shift on
/// ([`mrt_clear_regs`]: four registers only on a four-pair backend).
pub fn shifted_list_drawn(d: &GlesDraw, eot_pairs: u32) -> bool {
    let shift = u32::from(d.targets[0].out_shift);
    let n = (d.num_targets as usize).clamp(1, d.targets.len());
    let fmt = |i: usize| if i == 0 { (d.target_gpu, d.target_format) } else { (d.targets[i].gpu, d.targets[i].format) };
    let one_register =
        |f: u8| !gles_surf_is_integer(f) && !gles_surf_is_srgb(f) && rt_class(f) == 0 && surf_out_dwords(f) == 1;
    d.samples <= 1
        && d.target_gpu != 0
        && shift + n as u32 <= PVR_BACKEND_MAX_OUT_REGS
        && (0..n).all(|i| fmt(i).0 == 0 || one_register(fmt(i).1))
        && mrt_clear_dwords_of(d, eot_pairs) != 0
}

/// The first pixel output register attachment `i` of the frame takes: the
/// end-of-tile emit's walk ([`flush`]'s emit loop), from the frame's
/// [`frame_out_base`], each attachment after the one before, one of two or
/// more dwords on an even register. None when it runs past the pixel's four
/// registers (not emitted from them).
fn attachment_out_reg(b: &Backend, i: usize) -> Option<u32> {
    let fmt = |j: usize| if j != 0 { b.targets[j].format } else { b.target_format };
    out_reg_walk(frame_out_base(b), i, fmt)
}

/// [`attachment_out_reg`] for the frame draw `d` would open: the register
/// the end-of-tile emit reads target `i` of `d` from, the walk starting at
/// the register of output `targets[0].out_shift`. None for a target with no
/// memory (a GL_NONE slot, not emitted) and one past the pixel's four
/// registers.
pub fn draw_target_out_reg(d: &GlesDraw, i: usize) -> Option<u32> {
    let present = if i == 0 { d.target_gpu != 0 } else { d.targets.get(i)?.gpu != 0 };
    if !present {
        return None;
    }
    let fmt = |j: usize| if j != 0 { d.targets[j].format } else { d.target_format };
    out_reg_walk(u32::from(d.targets[0].out_shift), i, fmt)
}

/// The register walk of [`attachment_out_reg`] from register `base`.
fn out_reg_walk(base: u32, i: usize, fmt: impl Fn(usize) -> u8) -> Option<u32> {
    let mut out = base;
    for j in 0..=i {
        let regs = surf_out_dwords(fmt(j));
        let spos = if regs >= 2 && out & 1 != 0 { out + 1 } else { out };
        if spos + regs > PVR_BACKEND_MAX_OUT_REGS {
            return None;
        }
        if j == i {
            return Some(spos);
        }
        out = spos + regs;
    }
    None
}

/// The GPU address of load program `row` ([`FBLOAD_ROWS`]) writing its
/// pixel outputs from register `reg` on: the uploaded row for 0, else its
/// copy with the output writes moved ([`pixel_output_bytes`]), uploaded the
/// first time a frame asks for it. None when the row's writes cannot be
/// moved there or the upload fails.
fn fbload_program_at(b: &mut Backend, row: usize, reg: u32) -> Option<u64> {
    let base = match row {
        0 => &b.fbload_fs,
        1..=3 => &b.fbload_fs_rt[row - 1],
        _ => &b.fbload_fs_int[row - 4],
    };
    if reg == 0 {
        return Some(base.gpu);
    }
    let mem = &mut b.fbload_fs_at[row][reg as usize - 1];
    if mem.gpu != 0 {
        return Some(mem.gpu);
    }
    let sh = internal(FBLOAD_ROWS[row]);
    let words = internal_words(sh);
    let (at, n) = pixel_output_bytes(words)?;
    if n as u32 != surf_dwords_of_row(row) || n as u32 + reg > PVR_BACKEND_MAX_OUT_REGS {
        return None;
    }
    if upload_words(mem, words) != 0 {
        return None;
    }
    for &i in &at[..n] {
        let moved = (words[i / 4] >> (i % 4 * 8)) as u8 + reg as u8;
        mem_write(mem, i as u32, &[moved]);
    }
    cache_flush(mem, 0, (words.len() * 4) as u32);
    Some(mem.gpu)
}

/// The byte offsets of the pixel output writes of a clear-attach program
/// (`PVR_INTERNAL_CLEAR_ATTACH*`, `powervr::assemble::build_clear_attach`:
/// shared register k copied to pixel output k), output register 0 first, and
/// how many there are. Each is a main group (header `da` 3, `0x87` at byte
/// 3) whose shared source is byte 4 (`0x80 | k`, byte 5 `0x08`) and whose
/// `0x20 | k` destination is byte 9: the k-th copy of the four-dword program
/// differs from the one-dword program's copy in those two bytes alone. The
/// groups are walked by their headers' lengths as [`pixel_output_bytes`]
/// walks them. None when the walk does not end on the last byte or the
/// writes are not outputs 0, 1, ... in order.
fn clear_output_bytes(words: &[u32]) -> Option<([usize; 4], usize)> {
    let byte = |i: usize| (words[i / 4] >> (i % 4 * 8)) as u8;
    let end = words.len() * 4;
    let (mut at, mut n, mut off) = ([0usize; 4], 0usize, 0usize);
    while off + 2 <= end {
        let len = match byte(off) & 0xf {
            0 => 32,
            w => 2 * w as usize,
        };
        if off + len > end {
            return None;
        }
        if len >= 10
            && byte(off) >> 4 == 3
            && byte(off + 3) == 0x87
            && byte(off + 4) & 0xfc == 0x80
            && byte(off + 5) == 0x08
            && byte(off + 9) & 0xfc == 0x20
        {
            if n == at.len() || usize::from(byte(off + 9) & 3) != n {
                return None;
            }
            at[n] = off + 9;
            n += 1;
        }
        off += len;
    }
    (off == end && n != 0).then_some((at, n))
}

/// The GPU address of the clear-attach program of `dwords` colour dwords
/// ([`clear_program`]: one, two or four) writing its pixel outputs from
/// register `reg` on: the uploaded program for 0, else its copy with the
/// output writes moved ([`clear_output_bytes`], as [`fbload_program_at`]
/// moves a load), uploaded the first time a clear asks for it. None when the
/// program's writes cannot be moved there or the upload fails.
fn clear_program_at(b: &mut Backend, dwords: u32, reg: u32) -> Option<u64> {
    let (base, words, i): (&OsalGpuMem, &[u32], usize) = match dwords {
        2 => (&b.clear_fs2, &PVR_INTERNAL_CLEAR_ATTACH2, 1),
        4 => (&b.clear_fs4, &PVR_INTERNAL_CLEAR_ATTACH4, 2),
        _ => (&b.clear_fs, &PVR_INTERNAL_CLEAR_ATTACH1, 0),
    };
    if reg == 0 {
        return Some(base.gpu);
    }
    let (at, n) = clear_output_bytes(words)?;
    let want = if dwords == 2 || dwords == 4 { dwords } else { 1 };
    if n as u32 != want || n as u32 + reg > PVR_BACKEND_MAX_OUT_REGS {
        return None;
    }
    let mem = &mut b.clear_fs_at[i][reg as usize - 1];
    if mem.gpu != 0 {
        return Some(mem.gpu);
    }
    if upload_words(mem, words) != 0 {
        return None;
    }
    for &i in &at[..n] {
        let moved = (words[i / 4] >> (i % 4 * 8)) as u8 + reg as u8;
        mem_write(mem, i as u32, &[moved]);
    }
    cache_flush(mem, 0, (words.len() * 4) as u32);
    Some(mem.gpu)
}

/// The pixel output dwords load program `row` ([`FBLOAD_ROWS`]) writes.
const fn surf_dwords_of_row(row: usize) -> u32 {
    match row {
        1 | 5 => 2,
        6 => 4,
        _ => 1,
    }
}

/* Raw unsigned texels the integer frame load binds the target as, by its
 * pixel's bytes (pvr-private texture formats: the GL core never names them;
 * [`build_tex_desc`] decodes them): the TPU's U8, U16, U32, U32U32 and
 * U32U32U32U32 (texstate.xml) read through the load's usampler2D, so the
 * pixel's bits come back unconverted however the PBE packed them. */
const PVR_TEXFMT_RAW8: u8 = 0xf0;
const PVR_TEXFMT_RAW16: u8 = 0xf1;
const PVR_TEXFMT_RAW32: u8 = 0xf2;
const PVR_TEXFMT_RAW64: u8 = 0xf3;
const PVR_TEXFMT_RAW128: u8 = 0xf4;
/// A depth texture's depth/stencil buffer bound in place of its texels
/// (`GlesTextureBind::depth_id`, [`depth_buffer_binding`]): the ISP's
/// packed D24S8 words read as X8U24 ([`TEXF_X8U24`]). pvr-private, as the
/// raw formats above.
const PVR_TEXFMT_DEPTH_BUFFER: u8 = 0xf5;

/// The raw texel an integer surface's frame load reads it as.
fn int_load_texfmt(surf: u8) -> u8 {
    match gles_surf_bytes_per_pixel(surf) {
        1 => PVR_TEXFMT_RAW8,
        2 => PVR_TEXFMT_RAW16,
        4 => PVR_TEXFMT_RAW32,
        8 => PVR_TEXFMT_RAW64,
        _ => PVR_TEXFMT_RAW128,
    }
}

/// A raw texel's texture format and bytes ([`int_load_texfmt`]); `None`
/// for every other format.
fn raw_tex_format(format: u8) -> Option<(TexFormat, u32)> {
    let x = [SWIZ_R, SWIZ_ZERO, SWIZ_ZERO, SWIZ_ONE];
    let xy = [SWIZ_R, SWIZ_G, SWIZ_ZERO, SWIZ_ONE];
    Some(match format {
        PVR_TEXFMT_RAW8 => (tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_U8, x), 1),
        PVR_TEXFMT_RAW16 => (tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_U16, x), 2),
        PVR_TEXFMT_RAW32 => (tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_U32, x), 4),
        PVR_TEXFMT_RAW64 => (tex_stride_no_alpha(csb::ROGUE_TEXSTATE_FORMAT_U32U32, xy), 8),
        PVR_TEXFMT_RAW128 => (tex_stride(csb::ROGUE_TEXSTATE_FORMAT_U32U32U32U32, SWIZ_RGBA), 16),
        _ => return None,
    })
}

/// Row `i` of the internal table: a program our compiler made.
fn internal(i: usize) -> &'static ShcShader {
    &PVR_INTERNAL_TABLE[i].shader
}

/// The words of a program of the internal table.
fn internal_words(sh: &ShcShader) -> &'static [u32] {
    // SAFETY: a row of the generated table points at its own `[u32; usc_dw]`
    // static.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }
}

/// The clear-attach programs' temporaries: they move shared registers to
/// pixel outputs and touch none.
const CLEAR_ATTACH_TEMPS: u32 = 0;

/// Which [`CLEAR_MASKED`] program clears `mask` (written channels, 1..=14)
/// on a target of render-target class `class` (0 RGBA8, 1 RGBA16F); `None`
/// for a mask that is not partial or a class with no masked form (the
/// one-channel float targets, whose one channel is written or not).
fn clear_masked_index(class: u32, mask: u8) -> Option<usize> {
    let m = (mask & 0xf) as usize;
    if m == 0 || m == 0xf {
        return None;
    }
    match class {
        0 => Some(m - 1),
        1 => Some(14 + m - 1),
        _ => None,
    }
}

/// The masked clear program [`record_clear_quad`] draws for `mask` on a
/// target of class `class`: public so the host tests run exactly the table's
/// entry in the byte model (a table out of order fails there).
pub fn clear_masked_program(class: u32, mask: u8) -> Option<&'static ShcShader> {
    clear_masked_index(class, mask).map(|i| internal(CLEAR_MASKED[i]))
}

/* + the id DOUTWs of pvr_pds_render_vertex_program_ids, + the base
 * instance's constant (up to 2 data dwords with the bank's padding) and its
 * ADD32 (1 code dword) of pvr_pds_render_vertex_program_ids_base: 16 streams
 * with both ids and a base take 21 code dwords (the generator's
 * PVR_PDS_VERTEX_MAX_DATA_DW and PVR_PDS_VERTEX_MAX_CODE_DW), + the
 * instance divides of every stream (VDIVIDE_CODE_DWORDS) */
const VDATA_DWORDS: usize = 8 * PVR_PDS_VERTEX_MAX_STREAMS as usize + 8 + 2;
const VCODE_DWORDS: usize = PVR_PDS_VERTEX_MAX_STREAMS as usize + 4 + 1 + VDIVIDE_CODE_DWORDS;
/* Mesa's instance divide (pvr_pds.c pvr_pds_vertex_shader, the multiplier
 * and shift of pvr_pipeline_pds.c:846-864): at most two LIMM, the MAD and two
 * SFTLP64 per stream (PVR_PDS_VERTEX_DIVIDE_CODE_DW; a power of two is one
 * SFTLP32), for each of the streams under the feature pvr-instance-divisor.
 * Without it no stream has a divisor (stream_divisor) and none is added. */
#[cfg(feature = "pvr-instance-divisor")]
const VDIVIDE_CODE_DWORDS: usize = PDS_DIVIDE_CODE_DWORDS as usize * PVR_PDS_VERTEX_MAX_STREAMS as usize;
#[cfg(not(feature = "pvr-instance-divisor"))]
const VDIVIDE_CODE_DWORDS: usize = 0;
/// The code dwords of Mesa's instance divide of one stream at most
/// (driver/src/pvr_pds_render_gen.h PVR_PDS_VERTEX_DIVIDE_CODE_DW).
pub const PDS_DIVIDE_CODE_DWORDS: u32 = 5;
/// Mesa's PDS temp block (pvr_pds.c PVR_PDS_TEMPS_BLOCK_SIZE; the
/// generator's PVR_PDS_VERTEX_MAX_TEMPS): a vertex program needing more is
/// refused by the generator and drawn instance by instance here
/// ([`draw_instances_flattened`]).
pub const PDS_VERTEX_MAX_TEMPS: u32 = 32;
/* iterators: W, the point coordinate, then the varyings */
/* Iterators: the varyings plus Z, W and the point coordinate. */
const CDATA_DWORDS: usize = 2 * (PVR_PDS_COEFF_MAX_VARYINGS as usize + 3) + 2;
const CCODE_DWORDS: usize = PVR_PDS_COEFF_MAX_VARYINGS as usize + 3;

/// The per-draw program scratch (function-level `static` arrays in C): the
/// backend is single-threaded and these arrays would otherwise cost ~2 KB of
/// a small RTOS stack.
struct Scratch {
    streams: [PvrPdsVertexStream; PVR_PDS_VERTEX_MAX_STREAMS as usize],
    vdata: [u32; VDATA_DWORDS],
    vcode: [u32; VCODE_DWORDS],
    cv: [PvrPdsCoeffVarying; PVR_PDS_COEFF_MAX_VARYINGS as usize],
    cdata: [u32; CDATA_DWORDS],
    ccode: [u32; CCODE_DWORDS],
    cprog: [u32; CDATA_DWORDS + CCODE_DWORDS],
    kicks: [PvrPdsDmaKick; PVR_PDS_DMA_MAX_KICKS as usize],
    ppp: [u32; PVR_PPP_BLOCK_MAX_DWORDS as usize],
}

struct Pvr {
    b: Backend,
    fbload: FbLoad,
    scratch: Scratch,
}

// All-zero is a valid Pvr: integers, floats, bools, raw pointers and arrays /
// structs of those (no references, no Option, and no enum but `DsStore`,
// whose discriminant 0 is a variant).
static PVR: Global<Pvr> = Global::zeroed();

/* ------------------------------------------------------------------------- */
fn heap_base_of(gpu: u64) -> u64 {
    if (HEAP_USC_BASE..HEAP_USC_BASE + HEAP_WINDOW).contains(&gpu) {
        return HEAP_USC_BASE;
    }
    if (HEAP_PDS_BASE..HEAP_PDS_BASE + HEAP_WINDOW).contains(&gpu) {
        return HEAP_PDS_BASE;
    }
    HEAP_GENERAL_BASE
}

/// Exec-base-relative offset of a GPU VA inside its heap.
fn heap_off_of(gpu: u64) -> u32 {
    gpu.wrapping_sub(heap_base_of(gpu)) as u32
}

fn cache_flush(m: &OsalGpuMem, off: u32, n: u32) {
    if m.cpu.is_null() || n == 0 {
        return;
    }
    // SAFETY: every caller passes a range it just wrote inside the live
    // allocation `m` (off + n <= m.size).
    unsafe { osal::cache_flush((m.cpu as *mut u8).add(off as usize) as *mut c_void, n as usize) };
}

/// Copy `src` into the CPU mapping of `m` at byte offset `off`. The C code
/// memcpy'd unchecked; a range outside the mapping (never produced by the
/// callers) is dropped instead.
fn mem_write<T: Copy>(m: &OsalGpuMem, off: u32, src: &[T]) {
    let bytes = core::mem::size_of_val(src);

    if m.cpu.is_null() || (off as usize).saturating_add(bytes) > m.size {
        return;
    }
    // SAFETY: m describes a live CPU mapping of m.size bytes and the range was
    // just checked against it; T is plain data (u8/u16/u32/f32 words).
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr() as *const u8, (m.cpu as *mut u8).add(off as usize), bytes) };
}

/// An allocation the backend writes through its CPU mapping without further
/// checks (the C code would fault on a platform that does not map it; here
/// that is an init/draw error instead).
fn alloc_mapped(heap: u64, size: usize, out: &mut OsalGpuMem) -> i32 {
    let rc = osal::gpu_alloc_now(heap, size, OSAL_MEM_DATA, out);

    if rc == 0 && out.cpu.is_null() {
        return -EIO; /* bring-up platforms CPU-map the carveout */
    }
    rc
}

impl Backend {
    /// Make a frame set the active one: its resources become the copies the
    /// recording code writes into.
    fn frame_set_activate(&mut self, set: usize) {
        let fs = self.sets[set];

        self.pds = fs.pds;
        self.gen = fs.gen;
        self.vdm = fs.vdm;
        self.dbias = fs.dbias;
        self.scissor = fs.scissor;
        self.pds_static = fs.pds_static;
        self.bg_color = fs.bg_color;
        self.bg_kick_off = fs.bg_kick_off;
        self.bg_dma_data_off = fs.bg_dma_data_off;
        self.bg_dma_code_off = fs.bg_dma_code_off;
        self.eot_data_off = fs.eot_data_off;
        self.eot_data_local = fs.eot_data_local;
        self.eot_pr_data_off = fs.eot_pr_data_off;
        self.eot_pr_data_local = fs.eot_pr_data_local;
    }

    /// The highest fence the GPU has completed (a platform without in-flight
    /// kicks reports every submitted fence as completed).
    fn completed_fence(&self) -> i64 {
        let done = match osal::ops().and_then(|o| o.completed) {
            // SAFETY: an OSAL entry of the documented signature.
            Some(f) => unsafe { f() },
            None => self.last_fence,
        };
        /* a chain on the transfer queue is part of the kick it runs after:
         * that kick has completed once the chain has */
        #[cfg(feature = "pvr-tq-mipmap")]
        for c in &self.tq[..self.tq_n] {
            /* the oldest chain still running decides (they run in order);
             * one whose kick has not completed itself hides nothing */
            if done < c.after {
                break;
            }
            if self.tq_query_wait(c.fence, 0) != 0 {
                return c.after - 1;
            }
        }
        done
    }

    /// [`osal::OSAL_QUERY_PVR_TQ_WAIT`] for a chain's fence: 0 reached, the
    /// OSAL's error otherwise (`timeout_us` 0: one look).
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_query_wait(&self, fence: u32, timeout_us: u32) -> i32 {
        let Some(query) = osal::ops().and_then(|o| o.query) else {
            return -ENODEV;
        };
        let mut w = osal::OsalPvrTqWait { fence, timeout_us, completed: 0 };
        // SAFETY: `w` is what OSAL_QUERY_PVR_TQ_WAIT takes, and its size.
        unsafe {
            query(
                osal::OSAL_QUERY_PVR_TQ_WAIT,
                &mut w as *mut osal::OsalPvrTqWait as *mut c_void,
                size_of::<osal::OsalPvrTqWait>(),
            )
        }
    }

    /// A chain is on the transfer queue and its last blit has not completed
    /// (the newest chain's: the others run before it).
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_busy(&self) -> bool {
        self.tq[..self.tq_n].last().is_some_and(|c| self.tq_query_wait(c.fence, 0) != 0)
    }

    /// Wait for the blits of the chains that run after kick `fence` or an
    /// earlier one, those kicks having completed: for the newest of them,
    /// which is the last to run. A chain that does not complete in
    /// [`TQ_WAIT_US`] is given up with every chain behind it, said once and
    /// counted as a wait that timed out; the transfer queue then makes no
    /// more chains.
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_wait(&mut self, fence: i64) -> i32 {
        let n = self.tq[..self.tq_n].iter().take_while(|c| c.after <= fence).count();
        if n == 0 {
            return 0;
        }
        let last = self.tq[n - 1];
        let rc = self.tq_query_wait(last.fence, TQ_WAIT_US);
        if rc != 0 {
            self.tq_n = 0;
            self.tq_dead = true;
            self.wait_timeouts = self.wait_timeouts.wrapping_add(1);
            glog_once!(
                "pvr_backend: the transfer queue's mipmap chain after kick {} did not complete ({}): chains are drawn with render kicks from here",
                last.after,
                rc
            );
            return -ETIMEDOUT;
        }
        self.tq.copy_within(n..self.tq_n, 0);
        self.tq_n -= n;
        0
    }

    /// The gate of [`flush`]: no render kick is submitted while a chain is
    /// on the transfer queue. The chain's first blit is fenced on the render
    /// service's fence word holding the kick it runs after, an equality the next
    /// kick would break; and the next kick may sample the chain. So the
    /// kick the chain runs after is waited for, then the chain.
    ///
    /// With the feature `pvr-tq-fence` this is not the gate
    /// ([`Backend::tq_fence_kick`] is) but the wait on the CPU for every
    /// chain in flight, where one is still needed: the newest chain's kick
    /// is waited for, and the chains with it.
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_settle(&mut self) {
        let Some(newest) = self.tq[..self.tq_n].last() else {
            return;
        };
        let after = newest.after;
        if self.wait_fence(after, osal::OSAL_WAIT_SITE_KICK) != 0 && self.tq_n != 0 {
            /* the render kick itself did not complete: its wait said so */
            self.tq_dead = true;
        }
        /* a wait that found the kick complete found the chains complete too
         * (`completed_fence`) */
        self.tq_n = 0;
    }

    /// A chain is queued: the transfer fence of its last blit, the render
    /// kick it runs after and its texture. Without the feature
    /// `pvr-tq-fence` a chain still pending runs after this same kick (the
    /// gate lets no kick out in between) and this one's fence is behind
    /// its, so one entry stands for both.
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_queued(&mut self, c: TqChain) {
        if !TQ_FENCE && self.tq_n != 0 {
            self.tq_n = 0;
        }
        if self.tq_n == TQ_CHAINS {
            /* [`mip_chain_tq`] made room; not reached */
            self.tq_settle();
        }
        self.tq[self.tq_n] = c;
        self.tq_n += 1;
    }

    /// Forget the chains seen complete, the oldest first (one look each,
    /// until one is still running).
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_reap(&mut self) {
        let n = self.tq[..self.tq_n].iter().take_while(|c| self.tq_query_wait(c.fence, 0) == 0).count();
        self.tq.copy_within(n..self.tq_n, 0);
        self.tq_n -= n;
    }

    /// The gate of [`flush`] with the feature `pvr-tq-fence`: the kick is
    /// submitted while chains are on the transfer queue, and the GPU orders
    /// it. The kick names the fence of the newest chain not seen complete
    /// (`PvrRenderKick::tq_after`) and the driver queues its fragment
    /// commands behind a FENCE on it: the kick may sample a chain, and the
    /// chain's own first blit is fenced on the render service's fence word
    /// holding the kick it runs after, an equality this kick breaks only
    /// when it completes -- after the chain, by that FENCE. So EVERY kick
    /// submitted while a chain is in flight names one, whatever it draws.
    /// The newest, because the fence word is tested for equality too: it
    /// stays at the newest chain's number until a chain queued after this
    /// kick runs, which is after this kick.
    ///
    /// The geometry waits too (`tq_geom`) when a vertex shader of the frame
    /// samples a chain that is still in flight ([`Backend::vs_samples`]).
    ///
    /// Nothing waits on the CPU here. What does is every CPU-side use:
    /// [`Backend::wait_fence`] (a finish, a read-back, the levels handed
    /// back for an upload, a frame-set reuse) waits for the chains of the
    /// kick it waits for, [`pvr_backend_free_fence`] holds memory freed
    /// meanwhile for the next kick, which is behind the chains, and a chain
    /// drawn with render kicks after all settles first ([`mip_chain_gpu`]).
    #[cfg(feature = "pvr-tq-mipmap")]
    fn tq_fence_kick(&mut self) {
        let geom = core::mem::take(&mut self.geom_tq);
        (self.kick.tq_after, self.kick.tq_geom) = (0, 0);
        self.tq_reap();
        let Some(newest) = self.tq[..self.tq_n].last().copied() else {
            return;
        };
        if newest.fence == 0 {
            /* the fence counter wrapped to the value that names none */
            self.tq_settle();
            return;
        }
        self.kick.tq_after = newest.fence;
        let sampled = geom != 0 && self.tq[..self.tq_n].iter().any(|c| c.fence == geom);
        self.kick.tq_geom = u32::from(sampled);
    }

    fn wait_fence(&mut self, fence: i64, site: u32) -> i32 {
        if fence <= 0 || fence <= self.completed_fence() {
            return 0;
        }
        self.waits = self.waits.wrapping_add(1);
        let Some(wait) = osal::ops().and_then(|o| o.wait) else {
            return -ENODEV; /* pvr_backend_init() checked it */
        };
        osal::set_wait_site(site);
        // SAFETY: an OSAL entry of the documented signature.
        let rc = unsafe { wait(fence, WAIT_MS as i64 * 1000) };
        if rc != 0 {
            self.wait_timeouts = self.wait_timeouts.wrapping_add(1);
            glog_once!("pvr_backend: kick {} did not complete ({})", fence, rc);
            return if rc > 0 { -ETIMEDOUT } else { rc };
        }
        /* the kick a transfer chain runs after is complete with its chain */
        #[cfg(feature = "pvr-tq-mipmap")]
        if self.tq_n != 0 {
            return self.tq_wait(fence);
        }
        0
    }

    /// Option `o`'s value: 0 for a test knob in a build without
    /// `test-knobs`, so the code behind it folds away there.
    fn opt(&self, o: PvrBackendOption) -> u32 {
        if !cfg!(feature = "test-knobs") && opt_is_test_knob(o) {
            return 0;
        }
        self.opt[o as usize]
    }

    fn frame_ds(&self) -> Option<&DsBuf> {
        self.frame_ds.buf().map(|i| &self.ds[i])
    }

    /// The number of the kick with fence `f` ([`Backend::holes`]).
    fn number_of_fence(&self, f: i64) -> i64 {
        let mut n = f + self.id_base;
        for &h in &self.holes[..self.nholes] {
            if h <= n {
                n += 1;
            }
        }
        n
    }

    /// The number of the frame being recorded, or of the next one to begin.
    fn cur_number(&self) -> i64 {
        self.number_of_fence(self.last_fence + 1)
    }

    /// The id of that frame.
    fn cur_id(&self) -> u32 {
        kick_id_of(self.cur_number())
    }

    /// The number `id` (not 0) stands for: the newest one with that id, no
    /// later than the frame being recorded. `kick_id() - 1`, 1 after the
    /// wrap, is `u32::MAX`'s ([`kick_order`]).
    fn number_of_id(&self, id: u32) -> i64 {
        let cur = self.cur_number();
        cur - i64::from(kick_order::age(id, kick_id_of(cur)))
    }

    /// Fold the holes the completed kick has passed into `id_base`: every
    /// kick still running has a number above them.
    fn holes_fold(&mut self) {
        let done = self.completed_fence();
        let mut n = 0;
        while n < self.nholes && self.holes[n] <= done + self.id_base {
            self.id_base += 1;
            n += 1;
        }
        self.holes.copy_within(n..self.nholes, 0);
        self.nholes -= n;
    }

    /// `id` is a number the parked frame was recorded under.
    fn names_parked(&self, id: u32) -> bool {
        let id = kick_id_of(self.number_of_id(id));
        self.parked.open && self.parked.ids[..self.parked.nids as usize].contains(&id)
    }

    /// `id` is an earlier number of the frame being recorded.
    fn names_recorded(&self, id: u32) -> bool {
        let id = kick_id_of(self.number_of_id(id));
        self.frame_open && self.frame_ids[..self.frame_nids as usize].contains(&id)
    }

    /// The newest submitted kick `id` also stands for (0: none).
    fn alias_fence(&self, id: u32) -> i64 {
        let id = kick_id_of(self.number_of_id(id));
        let named = |s: &&FrameSet| s.ids[..s.nids as usize].contains(&id);
        self.sets[..self.nsets].iter().filter(named).map(|s| s.fence).max().unwrap_or(0)
    }

    /// The fence of the kick numbered `id`, None for the frame being
    /// recorded or a later one. A hole answers the kick after it.
    fn fence_of_id(&self, id: u32) -> Option<i64> {
        let (n, last) = (self.number_of_id(id), self.number_of_fence(self.last_fence));
        if n > last {
            return None;
        }
        let holes = self.holes[..self.nholes].iter().filter(|&h| (n..=last).contains(h)).count() as i64;
        Some(self.last_fence - (last - n - holes))
    }

    /// A vertex shader of the frame being recorded samples `t`: note the
    /// newest submitted kick that writes it, for the kick's geometry to
    /// wait for on the GPU ([`Backend::geom_after`]).
    ///
    /// The fragment stage needs none of this: the fragment commands of all
    /// kicks run in submit order. The geometry commands do too, but among
    /// themselves only: a kick's geometry phase starts when the one before
    /// it has finished, while earlier kicks' fragment phases still render.
    ///
    /// - The last render into the texture (`target_kick`, the GL core's
    ///   stamp). The number is asked two things, as
    ///   [`pvr_backend_kick_pending`] and [`pvr_backend_wait_kick`] ask them:
    ///   - the submitted kick it also stands for ([`Backend::alias_fence`]),
    ///     always: a parked frame submitted while this frame is open
    ///     ([`flush_parked`]) hands its numbers to this frame, so the
    ///     number is then one of this frame's own and still names a kick
    ///     in flight (another context rendered the texture, this one has
    ///     drawn already and now samples it);
    ///   - the kick it numbers ([`Backend::fence_of_id`]), unless it is a
    ///     number of the frame being recorded: there that count answers a
    ///     kick that took the number over, not a render of the texture.
    ///     The texture is then an attachment of this very frame (a
    ///     feedback loop: a kick cannot wait for itself) and no submitted
    ///     kick stands for it.
    ///
    ///   A number of a frame still parked names nothing: that frame is not
    ///   submitted. The GL core submits the frame that renders a sampled
    ///   texture before the draw that samples it (`draw.rs`,
    ///   `kick_parked`), so a writer is never parked when its reader is
    ///   recorded.
    /// - The texture's mipmap chain, when render kicks made it after that:
    ///   its last kick ([`Backend::chain_made`]). A chain on the transfer
    ///   queue has no entry: [`flush_frame`] lets no kick out before it has
    ///   completed, and the kick it runs after with it.
    ///   With the feature `pvr-tq-fence` kicks do go out before it has: the
    ///   chain is then noted in `geom_tq`, for [`Backend::tq_fence_kick`].
    ///
    /// Whether the kick noted has completed is asked once, when the frame's
    /// kick is built.
    fn vs_samples(&mut self, t: &GlesTextureBind) {
        let mut after = 0;
        let id = t.target_kick;
        if id != 0 && !self.names_parked(id) {
            after = self.alias_fence(id);
            if !self.names_recorded(id) {
                after = after.max(self.fence_of_id(id).unwrap_or(0));
            }
        }
        if t.base_gpu != 0 {
            let chain = self.mip_made.iter().filter(|m| m.0 == t.base_gpu).map(|m| m.1);
            after = chain.fold(after, i64::max);
        }
        self.geom_after = self.geom_after.max(after);
        /* a chain of the texture on the transfer queue: the newest one, for
         * the kick's geometry to wait for on the GPU (`tq_fence_kick`) */
        #[cfg(feature = "pvr-tq-mipmap")]
        if TQ_FENCE && t.base_gpu != 0 {
            let noted = self.tq[..self.tq_n].iter().position(|c| c.fence == self.geom_tq);
            let chain = self.tq[..self.tq_n].iter().rposition(|c| c.base_gpu == t.base_gpu);
            if let Some(i) = chain {
                if self.geom_tq == 0 || noted.is_none_or(|j| j < i) {
                    self.geom_tq = self.tq[i].fence;
                }
            }
        }
    }

    /// Render kicks made the mipmap chain of the texture at `base_gpu`, the
    /// last of them `fence` ([`Backend::mip_made`]).
    fn chain_made(&mut self, base_gpu: u64, fence: i64) {
        let i = self.mip_made.iter().position(|m| m.0 == base_gpu).unwrap_or_else(|| {
            let oldest = self.mip_made.iter().enumerate().min_by_key(|(_, m)| m.1);
            oldest.map_or(0, |(i, _)| i)
        });
        self.mip_made[i] = (base_gpu, fence);
    }

    /// The frame set the next frame is recorded into: the one that was the
    /// set being recorded longest ago ([`Backend::set_taken`]), never the
    /// parked frame's (at least three are in use then). A kick is submitted
    /// from the set being recorded, so this is the set whose kick is the
    /// oldest, or one with no kick yet: the wait for it is the shortest.
    /// With no frame ever set aside a set is taken only when a frame
    /// begins, and the order is the rotation `cur + 1`, which also breaks a
    /// tie. A frame taken up again makes its set the newest: the rotation
    /// alone would give the next frame the set of the kick submitted just
    /// before that frame's, and wait for it while older sets are free.
    fn next_set(&self) -> usize {
        let kept = |i: &usize| !(self.parked.open && *i == self.parked.set);
        let from = self.cur + 1;
        (from..from + self.nsets)
            .map(|i| i % self.nsets)
            .filter(kept)
            .min_by_key(|&i| self.set_seq[i])
            .unwrap_or(from % self.nsets)
    }

    /// `set` becomes the set being recorded: a frame begins in it, or a
    /// frame that was set aside is loaded again ([`frame_load`]).
    fn set_taken(&mut self, set: usize) {
        self.set_clock += 1;
        self.set_seq[set] = self.set_clock;
    }

    /// The parked frame draws into depth/stencil slot `i`.
    fn parked_holds_ds(&self, i: usize) -> bool {
        self.parked.open && (self.parked.frame_ds.buf() == Some(i) || self.parked.frame_s.buf() == Some(i))
    }
}

/// Parking is on ([`pvr_set_parking`]): `eglMakeCurrent` may set a frame
/// aside, and frees are held for the frames not yet submitted ([`HELD`]).
static PARKING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn parking() -> bool {
    PARKING.load(core::sync::atomic::Ordering::Relaxed)
}

/// Frees the back end holds at once. The last [`HELD_RESERVE`] are for its
/// own frees, made where no frame can be submitted.
const HELD_FREES: usize = 256;
const HELD_RESERVE: usize = 32;

/// GPU memory freed while a frame that may still name it is not submitted
/// (docs/notes/egl-open-frame-across-make-current.md, "Frees held back").
/// The OSAL keeps a free until the kick recorded at the time has completed,
/// which is the next kick submitted. With a parked frame that is another
/// frame's kick, so with parking on a free waits here and reaches the OSAL
/// when every frame open at the time has been submitted ([`held_release`]).
/// Outside [`Backend`]: a free made inside the back end adds to it while the
/// state is borrowed.
struct HeldFrees {
    n: usize,
    mem: [OsalGpuMem; HELD_FREES],
}

static HELD: Global<HeldFrees> = Global::zeroed();

/// Blocks [`held_free`] kept for good because the list was full.
static HELD_KEPT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Hand every held free to the OSAL. Called when no frame is open or
/// parked, or with the one frame open pinned as the next kick.
fn held_release() {
    // SAFETY: single-threaded by contract; no other reference is live.
    let h = unsafe { HELD.get() };
    for m in &mut h.mem[..h.n] {
        osal::gpu_free_now(m);
    }
    h.n = 0;
}

/// A free made by the back end itself: held with parking on, else the
/// OSAL's at once, as before. With the list full the block is kept and
/// never reaches the OSAL: a held free is never made early.
pub(super) fn held_free(mem: &mut OsalGpuMem) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let h = unsafe { HELD.get() };
    if !parking() || mem.impl_.is_null() {
        osal::gpu_free_now(mem);
        return;
    }
    if h.n == HELD_FREES {
        /* No room, and no frame can be submitted from here (the back end's
         * state is borrowed). A frame not yet submitted may read the block,
         * and the OSAL would tag the free with the next kick, which need
         * not be that frame's: the block is kept, never freed early. Losing
         * it is the lesser harm, as in `pvr_backend_shutdown`. The GL
         * core's next free or flush empties the list. */
        glog_once!(
            "pvr_backend: more than {} frees held: a block of {} bytes is kept, not freed",
            HELD_FREES,
            mem.size
        );
        HELD_KEPT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        *mem = OsalGpuMem::ZERO;
        return;
    }
    h.mem[h.n] = *mem;
    h.n += 1;
    *mem = OsalGpuMem::ZERO;
}

/// The OSAL wrapper's hook ([`osal::set_free_hooks`]): a free the GL core
/// makes. True: held, `mem` cleared. With no frame open or parked nothing
/// can name the memory later, and what was held goes first. With the list
/// full the parked frame is submitted and the frame being recorded pinned,
/// so the frees can go.
fn free_hold(mem: &mut OsalGpuMem) -> bool {
    // SAFETY: single-threaded by contract; the GL core frees outside the
    // back end's entry points, so no reference to its state is live.
    let b = unsafe { &PVR.get().b };
    if !b.inited || !parking() {
        return false;
    }
    // SAFETY: as above.
    let n = unsafe { HELD.get() }.n;
    if !(b.frame_open || b.parked.open) {
        held_release();
        return false;
    }
    if n >= HELD_FREES - HELD_RESERVE {
        unpark();
        // SAFETY: as above.
        if unsafe { HELD.get() }.n == 0 {
            return false;
        }
        /* a frame is still parked: this free waits with the others */
    }
    held_free(mem);
    true
}

/// The OSAL wrapper's hook: an allocation of the GL core was refused. True:
/// held frees went to the OSAL (the parked frame submitted first), so the
/// allocation is worth one more try.
fn alloc_refused() -> bool {
    // SAFETY: as in `free_hold`.
    let b = unsafe { &PVR.get().b };
    // SAFETY: as above.
    let n = unsafe { HELD.get() }.n;
    if !b.inited || !parking() || (n == 0 && !b.parked.open) {
        return false;
    }
    unpark();
    true
}

/// What the next [`pvr_backend_flush`] submits ([`flush_scoped`]).
const FLUSH_ALL: u8 = 0;
const FLUSH_RECORDED: u8 = 1;
const FLUSH_PARKED: u8 = 2;
static FLUSH_SCOPE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(FLUSH_ALL);

/// One of the two open frames submitted for the GL core's hooks
/// (src/pvr/hooks.rs): through the back end's table entry
/// ([`pvr_backend_flush`], which reads the scope), never by a call of
/// [`flush`]. The hooks are in every link of this crate, a host test on a
/// mock table included, and such a binary has no command generators for a
/// flush to call. A frame is parked only when this back end's table is the
/// one installed, so with `inited` the entry is this back end's. No
/// reference to the back end's state is held across the call.
fn flush_scoped(scope: u8) -> i32 {
    use core::sync::atomic::Ordering;
    FLUSH_SCOPE.store(scope, Ordering::Relaxed);
    let rc = crate::backend::flush();
    FLUSH_SCOPE.store(FLUSH_ALL, Ordering::Relaxed);
    rc
}

/// Submit the parked frame and hand the held frees to the OSAL. A frame
/// being recorded stays open and is pinned: the frees are tagged with the
/// next kick, which it now has to be. A parked frame whose submit fails is
/// dropped (nothing of it reached the GPU), so the frees go all the same;
/// while a frame is still parked they do not. For the hooks: the caller holds no
/// reference to the back end's state.
fn unpark() {
    // SAFETY: single-threaded by contract; released before the flush.
    let parked = unsafe { PVR.get() }.b.parked.open;
    if parked {
        let rc = flush_scoped(FLUSH_PARKED);
        if rc != 0 {
            glog_once!("pvr_backend: the parked frame did not submit ({})", rc);
        }
    }
    // SAFETY: single-threaded by contract; taken after the flush returned.
    let b = unsafe { &mut PVR.get().b };
    if b.parked.open {
        /* the flush did not reach this back end (another table is the one
         * installed): the frame may still be submitted, and the frees wait
         * for it */
        glog_once!("pvr_backend: the parked frame is still parked: the held frees stay");
        return;
    }
    if b.frame_open {
        b.frame_pinned = true;
    }
    held_release();
}

/// The frame being recorded as a [`Frame`].
fn frame_save(b: &Backend) -> Frame {
    Frame {
        open: b.frame_open,
        set: b.cur,
        pds_bump: b.pds.bump,
        gen_bump: b.gen.bump,
        ndraws: b.ndraws,
        prims: b.prims,
        target_gpu: b.target_gpu,
        target_w: b.target_w,
        target_h: b.target_h,
        target_pitch: b.target_pitch,
        target_format: b.target_format,
        target_alpha_bits: b.target_alpha_bits,
        target_flip_y: b.target_flip_y,
        target_absent: b.target_absent,
        targets: b.targets,
        num_targets: b.num_targets,
        samples: b.samples,
        clear_rgba: b.clear_rgba,
        clear_depth: b.clear_depth,
        clear_stencil: b.clear_stencil,
        frame_clr: b.frame_clr,
        frame_wrote: b.frame_wrote,
        frame_ds_id: b.frame_ds_id,
        frame_ds_persist: b.frame_ds_persist,
        frame_ds: b.frame_ds,
        frame_s: b.frame_s,
        frame_zs: b.frame_zs,
        frame_gamma: b.frame_gamma,
        frame_cleared: b.frame_cleared,
        frame_loads_color: b.frame_loads_color,
        frame_quads: b.frame_quads,
        frame_tile_buffers: b.frame_tile_buffers,
        frame_fs_shared_dw: b.frame_fs_shared_dw,
        ndbias: b.ndbias,
        dbias_last: b.dbias_last,
        nscissor: b.nscissor,
        scissor_last: b.scissor_last,
        load_depth: b.load_depth,
        load_stencil: b.load_stencil,
        vdm_dw: b.vdm_dw,
        term_gpu: b.term_gpu,
        ds_refused_logged: b.ds_refused_logged,
        vis_frame: b.vis_frame,
        geom_after: b.geom_after,
        #[cfg(feature = "pvr-tq-mipmap")]
        geom_tq: b.geom_tq,
        frame_clip: b.frame_clip,
        frame_pitch: b.frame_pitch,
        swap_drops_zs: b.swap_drops_zs,
        frame_swapped: b.frame_swapped,
        ctx: b.frame_ctx,
        ids: b.frame_ids,
        nids: b.frame_nids,
        pinned: b.frame_pinned,
    }
}

/// Make `f` the frame being recorded: its frame set the active one, with
/// its cursors. The caches of what a frame uploaded start empty (they name
/// offsets of the arena of the frame recorded until now).
fn frame_load(b: &mut Backend, f: &Frame) {
    b.cur = f.set;
    b.set_taken(f.set);
    b.frame_set_activate(f.set);
    b.pds.bump = f.pds_bump;
    b.gen.bump = f.gen_bump;
    pds_once_forget(b, 0);
    b.varying_pairs = [(0, 0); VARYING_PAIR_SLOTS];
    b.varying_pairs_next = 0;
    b.tb_quad = None;
    b.frame_open = f.open;
    b.ndraws = f.ndraws;
    b.prims = f.prims;
    b.target_gpu = f.target_gpu;
    b.target_w = f.target_w;
    b.target_h = f.target_h;
    b.target_pitch = f.target_pitch;
    b.target_format = f.target_format;
    b.target_alpha_bits = f.target_alpha_bits;
    b.target_flip_y = f.target_flip_y;
    b.target_absent = f.target_absent;
    b.targets = f.targets;
    b.num_targets = f.num_targets;
    b.samples = f.samples;
    b.clear_rgba = f.clear_rgba;
    b.clear_depth = f.clear_depth;
    b.clear_stencil = f.clear_stencil;
    b.frame_clr = f.frame_clr;
    b.frame_wrote = f.frame_wrote;
    b.frame_ds_id = f.frame_ds_id;
    b.frame_ds_persist = f.frame_ds_persist;
    b.frame_ds = f.frame_ds;
    b.frame_s = f.frame_s;
    b.frame_zs = f.frame_zs;
    b.frame_gamma = f.frame_gamma;
    b.frame_cleared = f.frame_cleared;
    b.frame_loads_color = f.frame_loads_color;
    b.frame_quads = f.frame_quads;
    b.frame_tile_buffers = f.frame_tile_buffers;
    b.frame_fs_shared_dw = f.frame_fs_shared_dw;
    b.ndbias = f.ndbias;
    b.dbias_last = f.dbias_last;
    b.nscissor = f.nscissor;
    b.scissor_last = f.scissor_last;
    b.load_depth = f.load_depth;
    b.load_stencil = f.load_stencil;
    b.vdm_dw = f.vdm_dw;
    b.term_gpu = f.term_gpu;
    b.ds_refused_logged = f.ds_refused_logged;
    b.vis_frame = f.vis_frame;
    b.geom_after = f.geom_after;
    #[cfg(feature = "pvr-tq-mipmap")]
    {
        b.geom_tq = f.geom_tq;
    }
    b.frame_clip = f.frame_clip;
    b.frame_pitch = f.frame_pitch;
    b.swap_drops_zs = f.swap_drops_zs;
    b.frame_swapped = f.frame_swapped;
    b.frame_ctx = f.ctx;
    b.frame_ids = f.ids;
    b.frame_nids = f.nids;
    b.frame_pinned = f.pinned;
}

/// Set the frame being recorded aside
/// (docs/notes/egl-open-frame-across-make-current.md, "The rule"): nothing
/// is submitted, and the next frame is recorded into another frame set.
/// The number the frame was recorded under is taken out of the sequence and
/// stays pending until the frame's kick has completed. False, with nothing
/// changed: there is no frame, one is parked already, or this one cannot be
/// parked (the note's list); the caller submits it as before.
fn frame_park(b: &mut Backend) -> bool {
    if !b.inited || !parking() || !b.frame_open || b.parked.open {
        return false;
    }
    let plain = b.target_gpu != 0
        && b.samples == 1
        && b.vis_frame == 0
        && b.frame_clip == (0, 0)
        && b.frame_pitch == [0; PVR_BACKEND_MAX_RT as usize]
        && !b.frame_swapped
        && !b.swap_drops_zs;
    if !plain
        || b.frame_pinned
        || b.frame_nids as usize >= PARK_IDS
        || b.nsets < 3
        || b.opt(PVR_BACKEND_OPT_ONE_IN_FLIGHT) != 0
    {
        return false;
    }
    b.holes_fold();
    if b.nholes == KICK_HOLES {
        return false;
    }
    let number = b.cur_number();
    let mut f = frame_save(b);
    f.ids[f.nids as usize] = kick_id_of(number);
    f.nids += 1;
    b.holes[b.nholes] = number;
    b.nholes += 1;
    b.parked = f;
    b.frame_open = false;
    b.frame_nids = 0;
    b.frame_pinned = false;
    b.parks = b.parks.wrapping_add(1);
    true
}

/// Submit the parked frame, before whatever depends on it. A frame being
/// recorded stays open around it: the parked frame's kick takes the number
/// that frame was recorded under, so that number and the parked frame's
/// own become earlier numbers of the frame being recorded, pending until
/// its kick has completed (a stamp that kept the parked frame's number
/// covers both readers). The held frees stay held while a frame is open.
fn flush_parked(p: &mut Pvr) -> i32 {
    if !p.b.inited || !p.b.parked.open {
        return 0;
    }
    let f = p.b.parked;
    p.b.parked.open = false;
    p.b.park_submits = p.b.park_submits.wrapping_add(1);
    if !p.b.frame_open {
        frame_load(&mut p.b, &f);
        return flush(p);
    }
    let r = frame_save(&p.b);
    let (r_id, before) = (p.b.cur_id(), p.b.last_fence);
    frame_load(&mut p.b, &f);
    let rc = flush_frame(p);
    let b = &mut p.b;
    frame_load(b, &r);
    if b.last_fence != before {
        for id in core::iter::once(r_id).chain(f.ids[..f.nids as usize].iter().copied()) {
            /* room by construction (PARK_IDS) */
            if (b.frame_nids as usize) < FRAME_IDS {
                b.frame_ids[b.frame_nids as usize] = id;
                b.frame_nids += 1;
            }
        }
    }
    rc
}

/// The rows of [`frame_ends_here`] that say which target a frame renders
/// into, of the frame being recorded or of a parked one.
struct FrameKey<'a> {
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    target_pitch: u32,
    samples: u32,
    num_targets: u8,
    targets: &'a [GlesDrawTarget; PVR_BACKEND_MAX_RT as usize],
    frame_gamma: u8,
    frame_ds_persist: bool,
    frame_ds_id: u32,
    frame_zs: [u32; 4],
}

impl<'a> FrameKey<'a> {
    fn recorded(b: &'a Backend) -> Self {
        FrameKey {
            target_gpu: b.target_gpu,
            target_w: b.target_w,
            target_h: b.target_h,
            target_pitch: b.target_pitch,
            samples: b.samples,
            num_targets: b.num_targets,
            targets: &b.targets,
            frame_gamma: b.frame_gamma,
            frame_ds_persist: b.frame_ds_persist,
            frame_ds_id: b.frame_ds_id,
            frame_zs: b.frame_zs,
        }
    }

    fn parked(b: &'a Backend) -> Self {
        let f = &b.parked;
        FrameKey {
            target_gpu: f.target_gpu,
            target_w: f.target_w,
            target_h: f.target_h,
            target_pitch: f.target_pitch,
            samples: f.samples,
            num_targets: f.num_targets,
            targets: &f.targets,
            frame_gamma: f.frame_gamma,
            frame_ds_persist: f.frame_ds_persist,
            frame_ds_id: f.frame_ds_id,
            frame_zs: f.frame_zs,
        }
    }

    /// The draw `d` renders into something this frame renders into: one of
    /// its colour attachments, or its depth/stencil.
    fn shares_target(&self, d: &GlesDraw) -> bool {
        let mine = |gpu: u64| gpu != 0 && self.targets[..self.num_targets as usize].iter().any(|t| t.gpu == gpu);
        let n = (d.num_targets as usize).min(d.targets.len());
        let [depth_id, _, stencil_id, _] = self.frame_zs;
        let ds = |id: u32| id != 0 && (id == depth_id || id == stencil_id);
        mine(d.target_gpu)
            || d.targets[..n].iter().skip(1).any(|t| mine(t.gpu))
            || (d.ds_persist
                && self.frame_ds_persist
                && (d.ds_id == self.frame_ds_id || ds(d.depth_id) || ds(d.stencil_id)))
    }
}

/// A draw arrives while a frame is parked. One that joins the frame being
/// recorded changes nothing. One into the parked frame's target takes that
/// frame up again: the frame being recorded, of another target, is
/// submitted as the draw would submit it anyway, and the parked frame is
/// the one recorded from here on. One into something the parked frame
/// renders into, without being its target, has the parked frame submitted
/// first.
fn parked_meets_draw(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let b = &p.b;
    if b.frame_open && !target_differs(&FrameKey::recorded(b), b, d) {
        return 0;
    }
    let key = FrameKey::parked(b);
    if target_differs(&key, b, d) {
        return if key.shares_target(d) { flush_parked(p) } else { 0 };
    }
    let rc = flush(p);
    if rc != 0 {
        return rc;
    }
    let f = p.b.parked;
    p.b.parked.open = false;
    frame_load(&mut p.b, &f);
    p.b.park_resumes = p.b.park_resumes.wrapping_add(1);
    0
}

fn arena_init(a: &mut Arena, heap: u64, bytes: u32) -> i32 {
    let rc = osal::gpu_alloc_now(heap, bytes as usize, OSAL_MEM_DATA, &mut a.mem);

    a.bump = 0;
    rc
}

/// Internal "the open frame cannot take this draw" code: an arena, the VDM
/// stream or a per-frame table (depth bias, scissor) is full. The draw is
/// rolled back and retried once in a fresh frame; what leaves the backend is
/// -ENOMEM (see [`crate::backend::draw`]).
const EFRAME_FULL: i32 = ENOSPC;

/// The fragment stage needed more common-store DMA kicks than the program
/// holds: reported once, and the draw fails (-E2BIG) rather than run a
/// shader that reads registers nothing wrote.
fn dma_kicks_full(b: &mut Backend) -> i32 {
    if !b.warned_dma_kicks {
        b.warned_dma_kicks = true;
        glog!("pvr_backend: a draw needs more than {} common-store DMA kicks; refused", PVR_PDS_DMA_MAX_KICKS);
    }
    -E2BIG
}

/// A VDM block or the PPP state block refused a value that does not fit its
/// field (`PVR_VDM_FIELD_REFUSED`): a size, an enum, a table index, a clip
/// tile, or an address that is out of range or misaligned. The draw fails
/// (-E2BIG) with the field and the value named, instead of the hardware
/// reading a masked value (a smaller size, another enum entry, an earlier
/// address).
/// The first few are logged; every one fails its draw.
fn vdm_field_refused(why: &PvrVdmFieldRefusal) -> i32 {
    static LOGGED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    if LOGGED.fetch_add(1, core::sync::atomic::Ordering::Relaxed) < 4 {
        // SAFETY: the emitter sets `field` to a static NUL-terminated string
        // (or leaves it null, which reads as empty).
        let name = core::str::from_utf8(unsafe { util::cstr_bytes(why.field) }).unwrap_or("?");
        if why.unit_bytes != 0 {
            glog!(
                "yakogl/pvr: draw refused: {} = {} units of {} bytes does not fit (max {})",
                name,
                why.value,
                why.unit_bytes,
                why.max
            );
        } else {
            /* a plain value: an enum, a table index, a tile, the low bits of a misaligned address */
            glog!("yakogl/pvr: draw refused: {} = {} does not fit (max {})", name, why.value, why.max);
        }
    }
    -E2BIG
}

/// Append one common-store DMA kick, or say there is no room: a kick left
/// out is a shared register the shader reads and nobody wrote, a wrong
/// picture with no error, so the caller fails the draw instead.
fn dma_push(kicks: &mut [PvrPdsDmaKick], n: &mut usize, k: PvrPdsDmaKick) -> bool {
    match kicks.get_mut(*n) {
        Some(slot) => {
            *slot = k;
            *n += 1;
            true
        }
        None => false,
    }
}

/// What a stage that declares a uniform block reads with `ld`
/// (docs/notes/pvr-ubo-memory-load.md §8.4, §9; the record's
/// `chain::UboRecord`).
#[derive(Clone, Copy, Default)]
struct UboPairs {
    /// The shared register of the first address pair plus one, absolute; 0
    /// when the stage reads no uniform-block member with `ld` (every table
    /// shader, and every build without the online compiler).
    off1: u16,
    /// The block address pairs after the array's pair.
    blocks: u16,
    /// The flat array's dwords the code reads.
    array_dwords: u16,
}

fn ubo_pairs(sh: &ShcShader) -> UboPairs {
    #[cfg(feature = "shaderc-online")]
    {
        crate::shaderc::online::backend::pvr_ubo_record(sh).map_or(UboPairs::default(), |r| UboPairs {
            off1: r.ubo_addr_off1,
            blocks: r.blocks,
            array_dwords: r.array_dwords,
        })
    }
    #[cfg(not(feature = "shaderc-online"))]
    {
        let _ = sh;
        UboPairs::default()
    }
}

/// [`UboPairs::off1`].
fn ubo_addr_off1(sh: &ShcShader) -> u16 {
    ubo_pairs(sh).off1
}

/// How much of a stage's `dwords`-dword uniform array a draw snapshots into
/// the GENERAL arena and how much of it the PDS DMAs to the shared registers:
/// `(snapshot, dma)`. A stage that reads its uniform-block members with `ld`
/// (`ubo_off1 != 0`) snapshots the whole array, which the `ld` reads at the
/// pair's address, and DMAs only the default prefix the compiler reports
/// (`uniform_sh_dwords`; the blocks never reach the shared registers).
/// Every other stage is as before: the DMA takes the whole array, or the
/// reported prefix under PVR_BACKEND_UNIFORM_PREFIX, and the snapshot is
/// what the DMA reads.
fn uniform_split(sh: &ShcShader, ubo_off1: u16, dwords: u16) -> (u32, u32) {
    let n = dwords as u32;
    if ubo_off1 != 0 {
        return (n, (sh.uniform_sh_dwords as u32).min(n));
    }
    let dma = if PVR_BACKEND_UNIFORM_PREFIX && sh.uniform_sh_dwords != 0 && (sh.uniform_sh_dwords as u32) < n {
        sh.uniform_sh_dwords as u32 /* the prefix the shader reads */
    } else {
        n
    };
    (dma, dma)
}

/// The device address a stage's `ld` reads block `u` at
/// (docs/notes/pvr-ubo-memory-load.md §9): the bound range itself when it
/// holds the whole block (`size` bytes) at a dword-aligned device address.
/// Otherwise -- a range shorter than the block, no buffer bound, storage
/// with no device address -- a copy in the GENERAL arena, `size` bytes:
/// the range's whole dwords, then zeros, so a read past the range reads 0
/// and never leaves the copy.
fn ubo_block_gpu(b: &mut Backend, u: &GlesUbo) -> Result<u64, i32> {
    if u.gpu != 0 && u.gpu & 3 == 0 && u.bytes >= u.size {
        return Ok(u.gpu);
    }
    let size = u.size.max(4).next_multiple_of(4);
    let have = if u.cpu.is_null() { 0 } else { u.bytes.min(size) & !3 };
    let mut gpu = 0u64;
    // SAFETY: the GL core's range: `bytes` readable bytes at `cpu`, for the
    // draw; `have` is at most that (and 0 when `cpu` is null).
    let rc = unsafe { arena_put_zero_padded(&mut b.gen, u.cpu as *const u8, have, size, 16, &mut gpu) };
    if rc != 0 {
        return Err(rc);
    }
    Ok(gpu)
}

/// The address pairs of a stage that reads uniform-block members with `ld`
/// (docs/notes/pvr-ubo-memory-load.md §8.5, §9), from `sh[off1 - 1]` on, by
/// one more common-store DMA kick: `snap_gpu`, the device address of this
/// draw's copy of the stage's flat array, then for each block `k` of the
/// stage's block table the address of `ubos[k]` ([`ubo_block_gpu`]), each
/// low dword first. Raises `shared_dw` to cover them. -EINVAL when the code
/// may read the array past the shared prefix (`array_dwords > prefix`)
/// and there is no dword-aligned copy of it, or when the draw hands over
/// fewer blocks than the record names.
fn ubo_pairs_kick(
    b: &mut Backend,
    u: UboPairs,
    prefix: u32,
    snap_gpu: u64,
    ubos: &[GlesUbo],
    kicks: &mut [PvrPdsDmaKick],
    nkicks: &mut usize,
    shared_dw: &mut u32,
) -> i32 {
    if u32::from(u.array_dwords) > prefix && (snap_gpu == 0 || snap_gpu & 3 != 0) {
        glog_once!("yakogl/pvr: draw refused: a uniform read has no dword-aligned array (0x{:x})", snap_gpu);
        return -EINVAL;
    }
    let blocks = usize::from(u.blocks);
    if blocks > ubos.len() || blocks > GLES_MAX_STAGE_UBOS {
        glog_once!("yakogl/pvr: draw refused: the code reads {} uniform blocks, the draw binds {}", blocks, ubos.len());
        return -EINVAL;
    }
    let mut words = [0u32; 2 + 2 * GLES_MAX_STAGE_UBOS];
    words[0] = snap_gpu as u32;
    words[1] = (snap_gpu >> 32) as u32;
    for (k, ub) in ubos[..blocks].iter().enumerate() {
        let gpu = match ubo_block_gpu(b, ub) {
            Ok(g) => g,
            Err(rc) => return rc,
        };
        words[2 + 2 * k] = gpu as u32;
        words[3 + 2 * k] = (gpu >> 32) as u32;
    }
    let n = 2 + 2 * blocks;
    let lo = u.off1 as u32 - 1;
    let mut table_gpu = 0u64;
    let rc = arena_put_words(&mut b.gen, &words[..n], 8, None, Some(&mut table_gpu));
    if rc != 0 {
        return rc;
    }
    if !dma_push(kicks, nkicks, PvrPdsDmaKick { address: table_gpu, dwords: n as u32, dest_offset: lo }) {
        return dma_kicks_full(b);
    }
    *shared_dw = (*shared_dw).max(lo + n as u32);
    0
}

/// Copy `bytes` into the arena at the next `align`-aligned offset (`align` a
/// power of two). Reports the heap-relative offset (exec-base relative)
/// and/or the GPU VA of the copy. -[`EFRAME_FULL`] when the copy does not fit
/// (every size is checked: `bytes` comes from a C-ABI draw and the release
/// profile has no overflow checks).
///
/// # Safety
/// `src` must be valid for `bytes` bytes.
unsafe fn arena_put(
    a: &mut Arena,
    src: *const u8,
    bytes: u32,
    align: u32,
    heap_off_out: Option<&mut u32>,
    gpu_out: Option<&mut u64>,
) -> i32 {
    debug_assert!(align.is_power_of_two());
    let cause = if a.mem.gpu >= HEAP_PDS_BASE && a.mem.gpu - HEAP_PDS_BASE < HEAP_WINDOW {
        FullCause::PdsArena
    } else {
        FullCause::GenArena
    };
    let Some(off) = a.bump.checked_add(align - 1).map(|v| v & !(align - 1)) else {
        return frame_full(cause);
    };
    let Some(end) = off.checked_add(bytes) else {
        return frame_full(cause);
    };

    if end as usize > a.mem.size {
        return frame_full(cause);
    }
    if a.mem.cpu.is_null() {
        return -EIO; /* bring-up platforms CPU-map the carveout */
    }
    if bytes != 0 {
        if src.is_null() {
            return -EINVAL;
        }
        // The arena is a live mapping and off..end was just checked against it.
        core::ptr::copy_nonoverlapping(src, (a.mem.cpu as *mut u8).add(off as usize), bytes as usize);
    }
    a.bump = end;
    if let Some(o) = heap_off_out {
        /* a device offset inside the heap's window: the arena lies in it */
        *o = heap_off_of(a.mem.gpu).wrapping_add(off);
    }
    if let Some(g) = gpu_out {
        *g = a.mem.gpu.wrapping_add(off as u64);
    }
    0
}

/// [`arena_put`] of `bytes` bytes from `src`, followed by zeros up to
/// `total` bytes, in one place of the arena: its device address in `gpu`.
///
/// # Safety
/// `src` must be valid for `bytes` bytes when `bytes` is not 0.
unsafe fn arena_put_zero_padded(
    a: &mut Arena,
    src: *const u8,
    bytes: u32,
    total: u32,
    align: u32,
    gpu: &mut u64,
) -> i32 {
    if bytes > total {
        return -EINVAL;
    }
    let rc = arena_put(a, src, bytes, align, None, Some(gpu));
    if rc != 0 {
        return rc;
    }
    /* the zeros start where the bytes ended: the arena is one bump */
    let Some(end) = a.bump.checked_add(total - bytes) else {
        return frame_full(FullCause::GenArena);
    };
    if end as usize > a.mem.size {
        return frame_full(FullCause::GenArena);
    }
    // The arena is a live mapping (arena_put checked `cpu`) and bump..end was
    // just checked against it.
    core::ptr::write_bytes((a.mem.cpu as *mut u8).add(a.bump as usize), 0, (total - bytes) as usize);
    a.bump = end;
    0
}

/// [`arena_put`] of backend-built words.
fn arena_put_words(
    a: &mut Arena,
    words: &[u32],
    align: u32,
    heap_off_out: Option<&mut u32>,
    gpu_out: Option<&mut u64>,
) -> i32 {
    let Ok(bytes) = u32::try_from(core::mem::size_of_val(words)) else {
        return frame_full(FullCause::GenArena);
    };
    // SAFETY: the slice is valid for its own length.
    unsafe { arena_put(a, words.as_ptr() as *const u8, bytes, align, heap_off_out, gpu_out) }
}

/// A hash of a PDS program's words, one multiply a word: [`pds_put`]'s slot
/// (the top bits, which every word reaches) and first check. The step and the
/// multiplier are FxHash's (the low half of its 64-bit constant).
fn pds_hash(words: &[u32]) -> u32 {
    words.iter().fold(0, |h: u32, &w| (h.rotate_left(5) ^ w).wrapping_mul(0x2722_0a95))
}

/// The slot of [`Backend::pds_seen`] a hash maps to.
fn pds_slot(hash: u32) -> usize {
    (hash >> (u32::BITS - PDS_SEEN_SLOTS.trailing_zeros())) as usize
}

/// Put a PDS program, or one segment of one, into the open frame's PDS
/// arena, and give its heap offset in `heap_off`; when the frame already
/// holds the same words, give their offset and upload nothing.
///
/// Most of what a draw uploads is the same for every draw of its program:
/// the fragment kick program, the coefficient program, the code segments
/// of the vertex and common-store DMA programs; only the data segments that
/// carry per-draw addresses differ. Uploaded per draw, each of them
/// PDS_ALIGN-padded, a draw of dEQP's multisample shape (two client arrays,
/// a varying, the fragment control word) took six blocks, 768 bytes, so the
/// 768 KiB arena held 1014 of them -- fewer than the draw cap
/// ([`MAX_DRAWS_PER_FRAME`]) -- and a split 4x frame reloads its resolved
/// colour into every sample (dEQP-GLES2 multisample.constancy_*, gl_test
/// 198). Shared, the same draw takes two. Mesa's pvr keeps those programs
/// with the pipeline and uploads only the per-draw data segments
/// (pvr_cmd_buffer_upload_pds_data): the hardware reads a program's code and
/// data where its state words point, so two draws may point at one.
///
/// The words are compared, all of them, with the slot's copy; the arena is
/// never read. The copy is what the arena holds at the remembered offset:
/// nothing below the bump is written again in the frame, and an entry goes
/// when its bytes are given back ([`pds_once_forget`]). A taken slot is
/// replaced by the next program that maps to it, and a segment longer than a
/// slot (no draw makes one) is not remembered: either is uploaded again when
/// it comes back, never refused.
fn pds_put(b: &mut Backend, words: &[u32], heap_off: &mut u32) -> i32 {
    if words.is_empty() || words.len() > PDS_SEEN_WORDS {
        return arena_put_words(&mut b.pds, words, PDS_ALIGN, Some(heap_off), None);
    }
    let bytes = core::mem::size_of_val(words) as u32;
    let hash = pds_hash(words);
    let seen = &mut b.pds_seen[pds_slot(hash)];
    if seen.bytes == bytes && seen.hash == hash && seen.words[..words.len()] == *words {
        *heap_off = heap_off_of(b.pds.mem.gpu).wrapping_add(seen.off);
        return 0;
    }
    let mut gpu = 0u64;
    let rc = arena_put_words(&mut b.pds, words, PDS_ALIGN, Some(heap_off), Some(&mut gpu));
    if rc == 0 {
        (seen.off, seen.bytes, seen.hash) = (gpu.wrapping_sub(b.pds.mem.gpu) as u32, bytes, hash);
        seen.words[..words.len()].copy_from_slice(words);
    }
    rc
}

/// Forget the segments [`pds_put`] remembers ([`Backend::pds_seen`]), the
/// kick-USC and coefficient programs ([`Backend::kick_once`],
/// [`Backend::coeff_once`]) and the vertex-fetch and common-store DMA code
/// put in the frame ([`VtxLayout::code_end`], [`DmaShape::code_end`]) whose words reach past arena offset `bump`: all
/// of them when a frame resets its PDS arena (`bump` 0), those a failed
/// draw put when its transaction gives the bytes back. Bytes below the bump
/// are not written again in the frame, so an entry below it stays true.
/// A [`VtxLayout`]'s and a [`DmaShape`]'s own words stay: they do not depend
/// on the arena. The last draw's packed state words ([`Backend::kept`]) go
/// either way.
fn pds_once_forget(b: &mut Backend, bump: u32) {
    b.kept = KeptState::ZERO;
    for s in b.pds_seen.iter_mut().filter(|s| s.off + s.bytes > bump) {
        s.bytes = 0;
        s.off = 0;
    }
    for v in b.vtx_layouts.iter_mut().filter(|v| v.code_end > bump) {
        v.code_end = 0;
    }
    for s in b.dma_shapes.iter_mut().filter(|s| s.code_end > bump) {
        s.code_end = 0;
    }
    if bump == 0 {
        b.kick_once = [KickOnce::ZERO; PDS_ONCE_SLOTS];
        b.coeff_once = [CoeffOnce::ZERO; PDS_ONCE_SLOTS];
        (b.kick_once_next, b.coeff_once_next) = (0, 0);
        return;
    }
    for k in b.kick_once.iter_mut().filter(|k| k.end > bump) {
        *k = KickOnce::ZERO;
    }
    for c in b.coeff_once.iter_mut().filter(|c| c.end > bump) {
        *c = CoeffOnce::ZERO;
    }
}

/// The arena-relative end of `dwords` words put at PDS heap offset `off`.
fn pds_end_of(b: &Backend, off: u32, dwords: usize) -> u32 {
    off.wrapping_sub(heap_off_of(b.pds.mem.gpu)).wrapping_add(dwords as u32 * 4)
}

/// Put the common-store DMA program of `kicks` into the open frame: a kept
/// program of their shape ([`DmaShape`]) with their addresses patched in and
/// its code put once a frame, or, with `once` off or a program that cannot
/// be patched, one generated for this draw.
fn put_dma_program(b: &mut Backend, kicks: &[PvrPdsDmaKick], once: bool) -> Result<DmaPut, DmaFail> {
    let held = if once { b.dma_shapes.iter().position(|s| s.holds(kicks)) } else { None };
    let mut fresh = None;
    let slot = match held {
        Some(i) => Some(i),
        None => {
            let p = DmaShape::generate(kicks).ok_or(DmaFail::Refused)?;
            if once && p.patchable() {
                let i = usize::from(b.dma_shape_next) % DMA_SHAPE_SLOTS;
                b.dma_shapes[i] = p;
                b.dma_shape_next = ((i + 1) % DMA_SHAPE_SLOTS) as u8;
                Some(i)
            } else {
                fresh = Some(p);
                None
            }
        }
    };
    let p = match (&fresh, slot) {
        (Some(p), _) => p,
        (None, i) => &b.dma_shapes[i.unwrap_or(0)],
    };
    let data_dw = (p.info.data_size_dw as usize).min(DMA_DATA_DWORDS);
    let mut put =
        DmaPut { data_off: 0, code_off: p.code_off, temps: p.info.temps_used, data_dw, data: p.data_for(kicks) };
    /* the code, unless the frame has it already */
    let code = (p.code_end == 0).then(|| (p.code, (p.info.code_size_dw as usize).min(DMA_CODE_DWORDS)));

    let mut rc = pds_put(b, &put.data[..data_dw], &mut put.data_off);
    if let (0, Some((words, n))) = (rc, &code) {
        rc = pds_put(b, &words[..*n], &mut put.code_off);
        if let (0, Some(i)) = (rc, slot) {
            let end = pds_end_of(b, put.code_off, *n);
            let s = &mut b.dma_shapes[i];
            (s.code_off, s.code_end) = (put.code_off, end);
        }
    }
    if rc != 0 {
        return Err(DmaFail::Put(rc));
    }
    Ok(put)
}

/// Draws generate their kick-USC and coefficient PDS programs once per frame
/// and inputs, and their vertex-fetch and common-store DMA programs once per
/// layout, and pack a state block again only when its inputs changed (`true`,
/// the default), or do all of it at every draw (`false`): the
/// switch the host tests compare the two with (tests/pvr_pds_once.rs).
pub fn pvr_backend_set_pds_once(on: bool) {
    PDS_ONCE_OFF.store(!on, core::sync::atomic::Ordering::Relaxed);
}

/// Off: a GPU mipmap chain is one kick a level. On: level 1 is one kick,
/// then each render draws the next three levels from the one above them
/// ([`record_mip_levels`], docs/notes/pvr-mip-three-levels.md). A switch,
/// not a `PVR_BACKEND_OPT_*` ([`pvr_backend_set_mip_three_levels`]).
static MIP_THREE_LEVELS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(MIP_THREE_LEVELS_DEFAULT);

/// [`MIP_THREE_LEVELS`] at start: off. An AM62P board session's on arm (image E)
/// builds its image with this `true` (or calls
/// [`pvr_backend_set_mip_three_levels`] before the first GL call).
const MIP_THREE_LEVELS_DEFAULT: bool = false;

/// GPU mipmap chains draw three levels a render (`true`) or one level a
/// kick (`false`, the default): candidate 2 of
/// docs/notes/am62p-slow-terrain.md, kept off until a board run measures it
/// (tests/pvr_mip_three_levels.rs). Read at each chain; survives
/// [`pvr_backend_init`] and [`pvr_backend_shutdown`].
pub fn pvr_backend_set_mip_three_levels(on: bool) {
    MIP_THREE_LEVELS.store(on, core::sync::atomic::Ordering::Relaxed);
}

/* ------------------------------------------------------------------------- */
#[no_mangle]
pub extern "C" fn pvr_backend_heap_base(heap: GlesHeap) -> u64 {
    match heap {
        GLES_HEAP_SHADER => HEAP_USC_BASE,
        GLES_HEAP_PROGRAM => HEAP_PDS_BASE,
        _ => HEAP_GENERAL_BASE,
    }
}

#[no_mangle]
pub extern "C" fn pvr_backend_set_option(opt: PvrBackendOption, value: u32) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let b = &mut unsafe { PVR.get() }.b;

    if (opt as usize) >= PVR_BACKEND_OPT_COUNT || opt_is_retired(opt) {
        return;
    }
    if !cfg!(feature = "test-knobs") && opt_is_test_knob(opt) {
        glog_once!("pvr_backend: option {} is a test knob, not in this build (test-knobs)", opt);
        return;
    }
    b.opt[opt as usize] = value;
    if opt == PVR_BACKEND_OPT_PARTIAL_RENDER {
        b.pr_opt_set = true;
    }
    /* read by the compiler, which knows nothing of this array */
    if opt == PVR_BACKEND_OPT_IF_LOWERING {
        crate::shaderc::set_if_lowering(value);
    }
    /* The per-draw dump costs ~30 console lines a draw: switching it on
     * gives it a budget of draws, so a first frame that takes seconds to
     * arrive is still dumped and a running app is not flooded. The budget
     * survives pvr_backend_init(), so switching the dump on before the first
     * GL call works (the C resets it there and prints nothing). */
    if opt == PVR_BACKEND_OPT_DEBUG && value != 0 {
        b.dbg_draws_left = DBG_DRAW_BUDGET;
    }
}

fn dump_words(tag: &str, w: &[u32]) {
    let n = w.len();
    let mut i = 0;

    while i < n {
        match n - i {
            1 => glog!("  {}[{}]={:08x}", tag, i, w[i]),
            2 => glog!("  {}[{}]={:08x} {:08x}", tag, i, w[i], w[i + 1]),
            3 => glog!("  {}[{}]={:08x} {:08x} {:08x}", tag, i, w[i], w[i + 1], w[i + 2]),
            _ => glog!("  {}[{}]={:08x} {:08x} {:08x} {:08x}", tag, i, w[i], w[i + 1], w[i + 2], w[i + 3]),
        }
        i += 4;
    }
}

/* ------------------------------------------------------------------------- *
 * init
 * ------------------------------------------------------------------------- */
/// The per-set static PDS page (background kick program, background colour
/// DMA program, EOT data slot) and the clear-colour dwords, built into the
/// active fields; `static_objects_init()` calls it once per frame set.
fn frame_set_static_init(b: &mut Backend) -> i32 {
    let mut rc = alloc_mapped(HEAP_PDS_BASE, PDS_STATIC_BYTES as usize, &mut b.pds_static);
    if rc != 0 {
        return rc;
    }
    rc = alloc_mapped(HEAP_GENERAL_BASE, 64, &mut b.bg_color);
    if rc != 0 {
        return rc;
    }

    let mut off: u32;
    let mut end: u32;
    /* Background object: kick-USC PDS [data(8) | code(1)] contiguous -> the
     * clear FS; BGRND0.shader_addr points at the DATA start. */
    {
        let mut ki = PvrPdsRenderKickUscInfo::default();
        let mut kd = [0u32; 8];
        let mut kc = [0u32; 1];

        // SAFETY: kd/kc have the sizes the generator documents (8 / 1 dwords).
        if unsafe {
            pvr_pds_render_kick_usc_program(
                heap_off_of(b.clear_fs.gpu) as u64,
                CLEAR_ATTACH_TEMPS,
                0,
                kd.as_mut_ptr(),
                kc.as_mut_ptr(),
                &mut ki,
            )
        } != 0
        {
            glog_once!("pvr_backend: the background kick program for the one-dword clear was refused");
            return -EINVAL;
        }
        /* the generator's counts, clamped to what the buffers hold (the
         * offsets below are derived from them) */
        let (mut dn, mut cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
        off = 0;
        mem_write(&b.pds_static, off, &kd[..dn as usize]);
        mem_write(&b.pds_static, off + dn * 4, &kc[..cn as usize]);
        b.bg_kick_off = heap_off_of(b.pds_static.gpu) + off;
        end = off + (dn + cn) * 4;
        /* the same for the two-dword clear (RGBA16F targets) */
        off = (end + 63) & !63;
        // SAFETY: as above.
        if unsafe {
            pvr_pds_render_kick_usc_program(
                heap_off_of(b.clear_fs2.gpu) as u64,
                CLEAR_ATTACH_TEMPS,
                0,
                kd.as_mut_ptr(),
                kc.as_mut_ptr(),
                &mut ki,
            )
        } != 0
        {
            glog_once!("pvr_backend: the background kick program for the two-dword clear was refused");
            return -EINVAL;
        }
        (dn, cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
        mem_write(&b.pds_static, off, &kd[..dn as usize]);
        mem_write(&b.pds_static, off + dn * 4, &kc[..cn as usize]);
        b.bg_kick2_off = heap_off_of(b.pds_static.gpu) + off;
        end = off + (dn + cn) * 4;
        /* and for three (three 8-bit attachments) */
        off = (end + 63) & !63;
        // SAFETY: as above.
        if unsafe {
            pvr_pds_render_kick_usc_program(
                heap_off_of(b.clear_fs3.gpu) as u64,
                CLEAR_ATTACH_TEMPS,
                0,
                kd.as_mut_ptr(),
                kc.as_mut_ptr(),
                &mut ki,
            )
        } != 0
        {
            glog_once!("pvr_backend: the background kick program for the three-dword clear was refused");
            return -EINVAL;
        }
        (dn, cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
        mem_write(&b.pds_static, off, &kd[..dn as usize]);
        mem_write(&b.pds_static, off + dn * 4, &kc[..cn as usize]);
        b.bg_kick3_off = heap_off_of(b.pds_static.gpu) + off;
        end = off + (dn + cn) * 4;
    }
    /* Background colour DMA (CLEAR_ATTACH_DWORDS dwords -> common store 0..). */
    {
        let mut ci = PvrPdsRenderColorUploadInfo::default();
        let mut cd = [0u32; 3];
        let mut cc = [0u32; 2];

        // SAFETY: cd/cc have the sizes the generator documents (3 / 2 dwords).
        if unsafe {
            pvr_pds_render_color_upload_program(
                b.bg_color.gpu,
                CLEAR_ATTACH_DWORDS,
                0,
                0,
                cd.as_mut_ptr(),
                cc.as_mut_ptr(),
                &mut ci,
            )
        } != 0
        {
            glog_once!("pvr_backend: the background colour DMA program was refused");
            return -EINVAL;
        }
        let (dn, cn) = (ci.data_size_dw.min(cd.len() as u32), ci.code_size_dw.min(cc.len() as u32));
        off = (end + PDS_ALIGN - 1) & !(PDS_ALIGN - 1);
        mem_write(&b.pds_static, off, &cd[..dn as usize]);
        b.bg_dma_data_off = heap_off_of(b.pds_static.gpu) + off;
        off = (off + dn * 4 + PDS_ALIGN - 1) & !(PDS_ALIGN - 1);
        mem_write(&b.pds_static, off, &cc[..cn as usize]);
        b.bg_dma_code_off = heap_off_of(b.pds_static.gpu) + off;
        b.bg_dma_data_dw = dn;
        b.bg_dma_temps = ci.temps_used;
        end = off + cn * 4;
    }
    off = (end + PDS_ALIGN - 1) & !(PDS_ALIGN - 1);
    b.eot_data_local = off;
    b.eot_data_off = heap_off_of(b.pds_static.gpu) + off;
    /* The partial render's end-of-tile data: the slot after the normal one
     * (the last thing in the page, so no knob-off byte moves). */
    b.eot_pr_data_local = off + PDS_ALIGN;
    b.eot_pr_data_off = b.eot_data_off + PDS_ALIGN;
    if b.eot_pr_data_local + PR_EOT_DATA_MAX_DW * 4 > PDS_STATIC_BYTES {
        return -ENOMEM;
    }
    /* Four 8-bit attachments' background clear ([`mrt_clear_dwords`] 4):
     * the four-dword clear-attach program's kick, after the partial
     * render's slot (the page's last thing until now), and only when the
     * backend draws four targets, so a three-target backend's page holds
     * the bytes it held. */
    if b.eot_pairs == 4 {
        let mut ki = PvrPdsRenderKickUscInfo::default();
        let mut kd = [0u32; 8];
        let mut kc = [0u32; 1];

        // SAFETY: kd/kc have the sizes the generator documents (8 / 1 dwords).
        if unsafe {
            pvr_pds_render_kick_usc_program(
                heap_off_of(b.clear_fs4.gpu) as u64,
                CLEAR_ATTACH_TEMPS,
                0,
                kd.as_mut_ptr(),
                kc.as_mut_ptr(),
                &mut ki,
            )
        } != 0
        {
            glog_once!("pvr_backend: the background kick program for the four-dword clear was refused");
            return -EINVAL;
        }
        let (dn, cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
        off = b.eot_pr_data_local + PDS_ALIGN;
        if off + (dn + cn) * 4 > PDS_STATIC_BYTES {
            return -ENOMEM;
        }
        mem_write(&b.pds_static, off, &kd[..dn as usize]);
        mem_write(&b.pds_static, off + dn * 4, &kc[..cn as usize]);
        b.bg_kick4_off = heap_off_of(b.pds_static.gpu) + off;
    }
    0
}

/// Most dwords the end-of-tile data takes: 3 per render target plus 2 (the
/// `ed` buffer of the frame's end-of-tile write).
const PR_EOT_DATA_MAX_DW: u32 = 3 * PVR_BACKEND_MAX_RT + 2;
/* The normal slot's largest data ends before the PR slot begins. */
const _: () = assert!(PR_EOT_DATA_MAX_DW * 4 <= PDS_ALIGN);

/// The partial render's end-of-tile PDS data words (docs/notes/pvr-pr-eot.md
/// 3.4): the normal generator, `pairs` targets (the static program's,
/// [`Backend::eot_pairs`]), pair 0 the given PBE state pair and the rest
/// zero. Returns the dword count written to `out` (at least
/// [`PR_EOT_DATA_MAX_DW`] long). `doutu_src0` is the end-of-tile program's
/// DOUTU (eot1's).
fn pr_eot_data_words(doutu_src0: u64, state_pair: [u32; 2], pairs: u32, out: &mut [u32]) -> Result<u32, i32> {
    if out.len() < PR_EOT_DATA_MAX_DW as usize || !(1..=PVR_BACKEND_MAX_RT).contains(&pairs) {
        return Err(-EINVAL);
    }
    let mut emit = [0u32; 2 * PVR_BACKEND_MAX_RT as usize];
    emit[..2].copy_from_slice(&state_pair);
    let mut ec = [0u32; PVR_BACKEND_MAX_RT as usize + 1];
    let (mut dsz, mut csz) = (0u32, 0u32);
    // SAFETY: emit holds 2 * PVR_BACKEND_MAX_RT dwords, out/ec the documented
    // 3N+1 / N+1 (out checked above to hold 3N+2), and `pairs` is at most
    // PVR_BACKEND_MAX_RT.
    let rc = unsafe {
        pvr_pds_generate_pixel_event_tq(
            doutu_src0,
            emit.as_ptr(),
            pairs,
            0,
            out.as_mut_ptr(),
            ec.as_mut_ptr(),
            &mut dsz,
            &mut csz,
        )
    };
    if rc != 0 || dsz > PR_EOT_DATA_MAX_DW {
        return Err(-EINVAL);
    }
    Ok(dsz)
}

/// Build the partial render's end-of-tile data and write it into its slot of
/// `pds_static`, then flush. Leaves the normal slot alone.
fn pr_eot_data_write(b: &Backend, doutu_src0: u64, state_pair: [u32; 2]) -> Result<u32, i32> {
    let mut ed = [0u32; PR_EOT_DATA_MAX_DW as usize];
    let n = pr_eot_data_words(doutu_src0, state_pair, b.eot_pairs, &mut ed)?;
    mem_write(&b.pds_static, b.eot_pr_data_local, &ed[..n as usize]);
    cache_flush(&b.pds_static, 0, PDS_STATIC_BYTES);
    Ok(n)
}

/* ---- the partial render's background load ([`PVR_BACKEND_OPT_PARTIAL_RENDER`];
 * docs/notes/pvr-pr-bgload.md, docs/notes/pvr-pr-spm-const.md) ---- */

#[path = "spm_load_blob.rs"]
mod spm_load_blob;
use spm_load_blob::{SPM_LOAD_CONSTS_DWORDS, SPM_LOAD_ENTRY, SPM_LOAD_TEMPS, SPM_LOAD_USC};
#[path = "spm_load_2dw_blob.rs"]
mod spm_load_2dw_blob;
use spm_load_2dw_blob::{SPM_LOAD_2DW_CONSTS_DWORDS, SPM_LOAD_2DW_ENTRY, SPM_LOAD_2DW_TEMPS, SPM_LOAD_2DW_USC};
#[path = "spm_load_msaa4_blob.rs"]
mod spm_load_msaa4_blob;
use super::spm::SpmLoad;
use spm_load_msaa4_blob::{
    SPM_LOAD_MSAA4_CONSTS_DWORDS, SPM_LOAD_MSAA4_ENTRY, SPM_LOAD_MSAA4_SAMPLE_SHADING, SPM_LOAD_MSAA4_TEMPS,
    SPM_LOAD_MSAA4_USC,
};

/* every load shader reads the same eight constants dwords (sampler sh0-3,
 * image sh4-7), so one constants buffer layout and one DMA serve them all */
const _: () = assert!(SPM_LOAD_2DW_CONSTS_DWORDS == SPM_LOAD_CONSTS_DWORDS);
const _: () = assert!(SPM_LOAD_MSAA4_CONSTS_DWORDS == SPM_LOAD_CONSTS_DWORDS);

/// The load shaders built on first use, after the one-dword one
/// ([`PrLoad::kick_off`]): [`PrLoad::variant_fs`] index of each.
const PR_VARIANTS: [SpmLoad; 2] = [SpmLoad::TwoDwords, SpmLoad::OneDwordMsaa4];

/// One shipped load shader's words, entry, temps and DOUTU sample rate
/// ([`super::spm::spm_load_for`] selects which).
fn spm_load_blob(l: SpmLoad) -> (&'static [u32], u32, u32, u32) {
    match l {
        SpmLoad::OneDword => (&SPM_LOAD_USC, SPM_LOAD_ENTRY, SPM_LOAD_TEMPS, PDS_DOUTU_SAMPLE_RATE_INSTANCE),
        SpmLoad::TwoDwords => {
            (&SPM_LOAD_2DW_USC, SPM_LOAD_2DW_ENTRY, SPM_LOAD_2DW_TEMPS, PDS_DOUTU_SAMPLE_RATE_INSTANCE)
        }
        /* sample shading: once per sample, as Mesa's DOUTU for it
         * (pvr_arch_spm.c:216-221) */
        SpmLoad::OneDwordMsaa4 => (
            &SPM_LOAD_MSAA4_USC,
            SPM_LOAD_MSAA4_ENTRY,
            SPM_LOAD_MSAA4_TEMPS,
            if SPM_LOAD_MSAA4_SAMPLE_SHADING { PDS_DOUTU_SAMPLE_RATE_FULL } else { PDS_DOUTU_SAMPLE_RATE_INSTANCE },
        ),
    }
}

/// Render sizes, sample counts and load shaders one backend keeps an SPM
/// scratch for at once (the window's, an FBO's...). A further combination
/// takes over the least recently used slot no kick in flight reads
/// ([`pr_scratch_for`]); with none, its kick carries no partial-render state,
/// says so once and is counted ([`PrLoad::no_scratch`]).
const PR_SCRATCH_SLOTS: usize = 4;
/// The partial render's PDS page: the load kick at 0, the constants DMA's
/// code at [`PDS_ALIGN`], then one DMA data segment per scratch, then the
/// kick of each of [`PR_VARIANTS`] ([`pr_variant_kick_local`]).
const PR_PDS_BYTES: u32 = PDS_ALIGN * (2 + PR_SCRATCH_SLOTS as u32 + PR_VARIANTS.len() as u32);

/// The PR page offset of variant `v`'s load kick (after the scratches' DMA
/// data, so the one-dword layout is the one it was before the variants).
const fn pr_variant_kick_local(v: usize) -> u32 {
    PDS_ALIGN * (2 + PR_SCRATCH_SLOTS as u32 + v as u32)
}
/// The constants buffer the DMA copies to sh0-7 (sampler, image words).
const PR_CONSTS_BYTES: usize = SPM_LOAD_CONSTS_DWORDS as usize * 4;

/// One render size's SPM colour scratch, with the constants buffer that
/// names it to the load shader and the DMA data that copies that buffer.
#[derive(Clone, Copy)]
struct PrScratch {
    w: u32,
    h: u32,
    samples: u32,
    /// The load shader that reads it back (its dword count sizes it).
    load: SpmLoad,
    mem: OsalGpuMem,
    bytes: u64,
    consts: OsalGpuMem,
    /// PDS heap offset of the constants DMA's data segment.
    dma_data_off: u32,
    /// The newest kick submitted with this scratch (0: none). The slot may
    /// be taken over once it has completed; the smallest is the least
    /// recently used slot.
    fence: i64,
}

impl PrScratch {
    const ZERO: PrScratch = PrScratch {
        w: 0,
        h: 0,
        samples: 0,
        load: SpmLoad::OneDword,
        mem: OsalGpuMem::ZERO,
        bytes: 0,
        consts: OsalGpuMem::ZERO,
        dma_data_off: 0,
        fence: 0,
    };
}

/// What the partial render's background load needs, built at the first kick
/// with [`PVR_BACKEND_OPT_PARTIAL_RENDER`] ([`pr_load_init`]).
#[derive(Clone, Copy)]
struct PrLoad {
    /// [`pr_load_init`] ran (`ok`: and built everything).
    tried: bool,
    ok: bool,
    /// The load shader ([`SPM_LOAD_USC`]) in the USC heap.
    load_fs: OsalGpuMem,
    /// The PDS page ([`PR_PDS_BYTES`]).
    pds: OsalGpuMem,
    /// PDS heap offsets: the load kick (data then code), the DMA code.
    kick_off: u32,
    dma_code_off: u32,
    /// The DMA program's data dwords and temps (the SIZEINFO word's).
    dma_data_dw: u32,
    dma_temps: u32,
    scratch: [PrScratch; PR_SCRATCH_SLOTS],
    /// Kicks that carried no partial-render state for want of a scratch.
    no_scratch: u32,
    /// The scratch slot of the last kick [`pr_fill`] filled
    /// ([`pvr_backend_pr_scratch_peek`] reads it).
    last_filled: Option<usize>,
    /// The [`PR_VARIANTS`] load shaders in the USC heap, uploaded the first
    /// time a frame needs one ([`pr_variant_kick`]), and their kicks' PDS
    /// heap offsets (0: not built).
    variant_fs: [OsalGpuMem; PR_VARIANTS.len()],
    variant_kick_off: [u32; PR_VARIANTS.len()],
    /// A variant was tried and could not be built: not tried again.
    variant_failed: [bool; PR_VARIANTS.len()],
}

impl PrLoad {
    const ZERO: PrLoad = PrLoad {
        tried: false,
        ok: false,
        load_fs: OsalGpuMem::ZERO,
        pds: OsalGpuMem::ZERO,
        kick_off: 0,
        dma_code_off: 0,
        dma_data_dw: 0,
        dma_temps: 0,
        scratch: [PrScratch::ZERO; PR_SCRATCH_SLOTS],
        no_scratch: 0,
        last_filled: None,
        variant_fs: [OsalGpuMem::ZERO; PR_VARIANTS.len()],
        variant_kick_off: [0; PR_VARIANTS.len()],
        variant_failed: [false; PR_VARIANTS.len()],
    };

    /// Every allocation it holds, for the free and the owner report.
    fn mems(&mut self) -> impl Iterator<Item = &mut OsalGpuMem> {
        [&mut self.load_fs, &mut self.pds]
            .into_iter()
            .chain(self.scratch.iter_mut().flat_map(|s| [&mut s.mem, &mut s.consts]))
            .chain(self.variant_fs.iter_mut())
    }

    /// The PDS heap offset of the kick of load shader `l` (0: not built).
    fn kick_of(&self, l: SpmLoad) -> u32 {
        match PR_VARIANTS.iter().position(|&v| v == l) {
            Some(v) => self.variant_kick_off[v],
            None => self.kick_off,
        }
    }
}

/// The 8 constants dwords (sh0-7) the load shader reads for a `w` x `h`
/// scratch at `scratch_gpu` (docs/notes/pvr-pr-spm-const.md, sections 2-3;
/// Mesa pvr_arch_spm.c:638-691, :818-831): a point, clamp-to-edge sampler
/// with non-normalised coordinates, and a linear R32_UINT image of the
/// scratch, its row `w` aligned to the PBE's line-stride alignment (the
/// rows the PR PBE words store, [`super::spm::pbe_state`]). Of `dwords` 2
/// (the two-dword load), an R32G32_UINT image: format U32U32, swizzle
/// {X, Y, 0, 1} (`pvr_get_format_from_dword_count`, pvr_arch_spm.c:621-634,
/// and its format's swizzle); the sample count goes to `smpcnt`.
fn pr_load_consts(w: u32, h: u32, samples: u32, dwords: u32, scratch_gpu: u64) -> [u32; 8] {
    let smp = csb_pack!(
        ROGUE_TEXSTATE_SAMPLER_WORD0_pack,
        2,
        csb::ROGUE_TEXSTATE_SAMPLER_WORD0 {
            non_normalized_coords: true,
            addrmode_u: csb::ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE,
            addrmode_v: csb::ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE,
            minfilter: csb::ROGUE_TEXSTATE_FILTER_POINT,
            magfilter: csb::ROGUE_TEXSTATE_FILTER_POINT,
            maxlod: csb::ROGUE_TEXSTATE_CLAMP_MIN,
            minlod: csb::ROGUE_TEXSTATE_CLAMP_MIN,
            dadjust: csb::ROGUE_TEXSTATE_DADJUST_ZERO_UINT,
            ..Default::default()
        }
    );
    let img0 = csb_pack!(
        ROGUE_TEXSTATE_IMAGE_WORD0_pack,
        2,
        csb::ROGUE_TEXSTATE_IMAGE_WORD0 {
            texformat: if dwords == 2 { csb::ROGUE_TEXSTATE_FORMAT_U32U32 } else { csb::ROGUE_TEXSTATE_FORMAT_U32 },
            width: w.wrapping_sub(1),
            height: h.wrapping_sub(1),
            smpcnt: samples.max(1).trailing_zeros(),
            swiz0: SWIZ_R,
            swiz1: if dwords == 2 { SWIZ_G } else { SWIZ_ZERO },
            swiz2: SWIZ_ZERO,
            swiz3: SWIZ_ONE,
            textype: csb::ROGUE_TEXSTATE_TEXTYPE_STRIDE,
            gamma: csb::ROGUE_TEXSTATE_GAMMA_OFF,
            ..Default::default()
        }
    );
    let stride = w.next_multiple_of(super::spm::PBE_LINESTRIDE_ALIGNMENT);
    let img1 = tex_stride_image_word1(stride, 1, scratch_gpu, false);
    [smp[0], smp[1], 0, 0, img0[0], img0[1], img1[0], img1[1]]
}

/// Build the load shader and its static PDS programs once: the kick of the
/// load shader (sample rate INSTANCE, [`SPM_LOAD_TEMPS`]) and the code of
/// the one-kick constants DMA. Refused or out of memory: no partial-render
/// state from this backend, said once.
fn pr_load_init(b: &mut Backend) -> bool {
    if b.pr.tried {
        return b.pr.ok;
    }
    b.pr.tried = true;
    let mut rc = upload_words(&mut b.pr.load_fs, &SPM_LOAD_USC);
    if rc == 0 {
        rc = alloc_mapped(HEAP_PDS_BASE, PR_PDS_BYTES as usize, &mut b.pr.pds);
    }
    if rc != 0 {
        glog_once!("pvr_backend: no memory for the partial render's background load ({}): kicks carry no PR state", rc);
        return false;
    }
    let mut ki = PvrPdsRenderKickUscInfo::default();
    let (mut kd, mut kc) = ([0u32; 8], [0u32; 1]);
    // SAFETY: kd/kc have the sizes the generator documents (8 / 1 dwords).
    if unsafe {
        pvr_pds_render_kick_usc_program(
            (heap_off_of(b.pr.load_fs.gpu) + SPM_LOAD_ENTRY) as u64,
            SPM_LOAD_TEMPS,
            0, /* ROGUE_PDSINST_DOUTU_SAMPLE_RATE_INSTANCE: no sample shading */
            kd.as_mut_ptr(),
            kc.as_mut_ptr(),
            &mut ki,
        )
    } != 0
    {
        glog_once!("pvr_backend: the partial render's load kick program was refused: kicks carry no PR state");
        return false;
    }
    let (dn, cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
    mem_write(&b.pr.pds, 0, &kd[..dn as usize]);
    mem_write(&b.pr.pds, dn * 4, &kc[..cn as usize]);
    b.pr.kick_off = heap_off_of(b.pr.pds.gpu);
    /* the DMA's code does not depend on the source address (its data
     * segment carries it, built per scratch in pr_scratch_for) */
    let mut ci = PvrPdsRenderColorUploadInfo::default();
    let (mut cd, mut cc) = ([0u32; 3], [0u32; 2]);
    // SAFETY: cd/cc have the sizes the generator documents (3 / 2 dwords).
    if unsafe {
        pvr_pds_render_color_upload_program(0, SPM_LOAD_CONSTS_DWORDS, 0, 0, cd.as_mut_ptr(), cc.as_mut_ptr(), &mut ci)
    } != 0
    {
        glog_once!("pvr_backend: the partial render's constants DMA program was refused: kicks carry no PR state");
        return false;
    }
    let cn = ci.code_size_dw.min(cc.len() as u32);
    mem_write(&b.pr.pds, PDS_ALIGN, &cc[..cn as usize]);
    b.pr.dma_code_off = heap_off_of(b.pr.pds.gpu) + PDS_ALIGN;
    b.pr.dma_data_dw = ci.data_size_dw.min(cd.len() as u32);
    b.pr.dma_temps = ci.temps_used;
    cache_flush(&b.pr.pds, 0, PR_PDS_BYTES);
    b.pr.ok = true;
    true
}

/// The kick of load shader `l`: the one-dword one's from [`pr_load_init`],
/// a [`PR_VARIANTS`] one built the first time it is asked for (its USC code
/// and its kick program in the PR page). `false` when it cannot be built
/// (said once; the frame then carries no partial-render state).
fn pr_variant_kick(b: &mut Backend, l: SpmLoad) -> bool {
    let Some(v) = PR_VARIANTS.iter().position(|&x| x == l) else {
        return true;
    };
    if b.pr.variant_kick_off[v] != 0 {
        return true;
    }
    if b.pr.variant_failed[v] {
        return false;
    }
    let (usc, entry, temps, rate) = spm_load_blob(l);
    if upload_words(&mut b.pr.variant_fs[v], usc) != 0 {
        b.pr.variant_failed[v] = true;
        glog_once!("pvr_backend: no memory for a partial-render load shader: those frames carry no PR state");
        return false;
    }
    let mut ki = PvrPdsRenderKickUscInfo::default();
    let (mut kd, mut kc) = ([0u32; 8], [0u32; 1]);
    // SAFETY: kd/kc have the sizes the generator documents (8 / 1 dwords).
    if unsafe {
        pvr_pds_render_kick_usc_program(
            (heap_off_of(b.pr.variant_fs[v].gpu) + entry) as u64,
            temps,
            rate,
            kd.as_mut_ptr(),
            kc.as_mut_ptr(),
            &mut ki,
        )
    } != 0
    {
        b.pr.variant_failed[v] = true;
        glog_once!("pvr_backend: a partial-render load kick program was refused: those frames carry no PR state");
        return false;
    }
    let (dn, cn) = (ki.data_size_dw.min(kd.len() as u32), ki.code_size_dw.min(kc.len() as u32));
    let local = pr_variant_kick_local(v);
    mem_write(&b.pr.pds, local, &kd[..dn as usize]);
    mem_write(&b.pr.pds, local + dn * 4, &kc[..cn as usize]);
    cache_flush(&b.pr.pds, local, PDS_ALIGN);
    b.pr.variant_kick_off[v] = heap_off_of(b.pr.pds.gpu) + local;
    true
}

/// The scratch slot for a `w` x `h` render at `samples` samples reloaded by
/// load shader `load`: the one built for that, or a new one (the scratch,
/// its constants buffer and its DMA data) in an empty slot, else in the least
/// recently used slot whose kicks have all completed. `None` when every slot
/// has a kick in flight (nothing is waited for) or no memory is left.
///
/// A slot taken over keeps its memory when the new scratch fits in it: no
/// kick reads it any more, so it is written in place. A scratch too small
/// goes back ([`held_free`]: the OSAL holds it until the frame's kick has
/// completed) and a larger one is allocated.
///
/// The render does not need the old contents cleared: the scratch is loaded
/// only by a render the firmware resumes after a partial render of the same
/// kick, which stored the tiles first, and kicks render in submit order. (A
/// later frame of the same combination finds the last one's contents too.)
/// It is zeroed all the same, as a fresh allocation is, because
/// [`pvr_backend_pr_scratch_peek`] tells an unwritten scratch by its zeros.
fn pr_scratch_for(b: &mut Backend, w: u32, h: u32, samples: u32, load: SpmLoad) -> Option<usize> {
    if let Some(i) =
        b.pr.scratch.iter().position(|s| s.bytes != 0 && (s.w, s.h, s.samples, s.load) == (w, h, samples, load))
    {
        return Some(i);
    }
    /* the load shader's output dwords a pixel, no tile buffer (Mesa's size
     * for that configuration) */
    let bytes = super::spm::scratch_size(w, h, samples, load.output_dwords(), 0);
    if bytes > u32::MAX as u64 {
        return None; /* before a slot is given up for it */
    }
    let i = match b.pr.scratch.iter().position(|s| s.bytes == 0) {
        Some(i) => i,
        None => {
            let done = b.completed_fence();
            let idle = b.pr.scratch.iter().enumerate().filter(|(_, s)| s.fence <= done);
            idle.min_by_key(|(_, s)| s.fence)?.0
        }
    };
    let old = core::mem::replace(&mut b.pr.scratch[i], PrScratch::ZERO);
    if b.pr.last_filled == Some(i) {
        b.pr.last_filled = None; /* what that kick left is given up */
    }
    let mut s = PrScratch { w, h, samples, load, bytes, mem: old.mem, consts: old.consts, ..PrScratch::ZERO };
    if !s.mem.impl_.is_null() && (s.mem.size as u64) < bytes {
        held_free(&mut s.mem);
        s.mem = OsalGpuMem::ZERO;
    }
    let mut rc = 0;
    if s.mem.impl_.is_null() {
        rc = osal::gpu_alloc_now(HEAP_GENERAL_BASE, bytes as usize, OSAL_MEM_DATA, &mut s.mem);
    } else if !s.mem.cpu.is_null() {
        // SAFETY: the live CPU mapping, `bytes` <= its size (checked above);
        // no kick in flight names it.
        unsafe { core::ptr::write_bytes(s.mem.cpu as *mut u8, 0, bytes as usize) };
        cache_flush(&s.mem, 0, bytes as u32);
    }
    if rc == 0 && s.consts.impl_.is_null() {
        rc = alloc_mapped(HEAP_GENERAL_BASE, PR_CONSTS_BYTES, &mut s.consts);
    }
    let mut ci = PvrPdsRenderColorUploadInfo::default();
    let (mut cd, mut cc) = ([0u32; 3], [0u32; 2]);
    // SAFETY: cd/cc have the sizes the generator documents (3 / 2 dwords).
    if rc == 0
        && unsafe {
            pvr_pds_render_color_upload_program(
                s.consts.gpu,
                SPM_LOAD_CONSTS_DWORDS,
                0,
                0,
                cd.as_mut_ptr(),
                cc.as_mut_ptr(),
                &mut ci,
            )
        } != 0
    {
        rc = -EINVAL;
    }
    if rc != 0 {
        for m in [&mut s.mem, &mut s.consts] {
            if !m.impl_.is_null() {
                held_free(m);
            }
        }
        return None;
    }
    mem_write(&s.consts, 0, &pr_load_consts(w, h, samples, load.output_dwords(), s.mem.gpu));
    cache_flush(&s.consts, 0, PR_CONSTS_BYTES as u32);
    let local = PDS_ALIGN * (2 + i as u32);
    mem_write(&b.pr.pds, local, &cd[..ci.data_size_dw.min(cd.len() as u32) as usize]);
    cache_flush(&b.pr.pds, local, PDS_ALIGN);
    s.dma_data_off = heap_off_of(b.pr.pds.gpu) + local;
    b.pr.scratch[i] = s;
    Some(i)
}

/// The three `pds_pr_bgnd` words (CR_PDS_BGRND0/1/3) of the load for
/// scratch slot `i` (the kick of its load shader), packed as the frame's
/// `pds_bgnd` is
/// (docs/notes/pvr-pr-bgload.md 4): the load kick and the DMA code, the DMA
/// data, and the sizes in the fields' units -- the 8 constants dwords in
/// 16s, the DMA data in 4 dwords (as Mesa, pvr_arch_spm.c:911-913) and its
/// temps in 4s.
fn pr_bgnd_words(pr: &PrLoad, i: usize) -> [u64; 3] {
    [
        dw64(csb_pack!(
            ROGUE_CR_PDS_BGRND0_BASE_pack,
            2,
            csb::ROGUE_CR_PDS_BGRND0_BASE {
                shader_addr: dev_addr(pr.kick_of(pr.scratch[i].load) as u64),
                texunicode_addr: dev_addr(pr.dma_code_off as u64),
            }
        )),
        dw64(csb_pack!(
            ROGUE_CR_PDS_BGRND1_BASE_pack,
            2,
            csb::ROGUE_CR_PDS_BGRND1_BASE {
                varying_addr: dev_addr(0),
                texturedata_addr: dev_addr(pr.scratch[i].dma_data_off as u64),
            }
        )),
        dw64(csb_pack!(
            ROGUE_CR_PDS_BGRND3_SIZEINFO_pack,
            2,
            csb::ROGUE_CR_PDS_BGRND3_SIZEINFO {
                usc_sharedsize: SPM_LOAD_CONSTS_DWORDS.div_ceil(16),
                pds_texturestatesize: pr.dma_data_dw.div_ceil(4),
                pds_tempsize: pr.dma_temps.div_ceil(4),
                ..Default::default()
            }
        )),
    ]
}

/// Fill the kick's `frag_pr` block ([`PVR_BACKEND_OPT_PARTIAL_RENDER`]) for
/// a frame of one colour attachment, no tile buffer, that load shader `load`
/// reloads ([`super::spm::spm_load_for`]: one output dword at one sample or
/// at 4x, two output dwords at one sample). Any other frame, or one whose
/// resources cannot be had, keeps the block zero (no partial-render state,
/// today's behaviour). `doutu` is the frame's one-target end-of-tile DOUTU:
/// the PR has one emit whatever the frame's (docs/notes/pvr-pr-eot.md 3.4).
///
/// Of the 3D_PR's depth/stencil words only `isp_zlsctl` is in the block, and
/// only for a frame with a depth/stencil buffer: the frame's word with the
/// stores on ([`super::pr_zs::pr_zs_words`]), which a swapped frame's 3D has
/// off (`swap_drops_zs`). The Z/S bases, the background depth and the flags
/// are the 3D's, which the driver copies (docs/notes/pvr-pr-zs.md). It reads
/// the 3D's words, so it runs after `flush` has built them.
///
/// Returns the scratch slot the block names, for its [`PrScratch::fence`]
/// once the kick is submitted; `None` with the block zero.
fn pr_fill(b: &mut Backend, doutu: u64, load: SpmLoad) -> Option<usize> {
    if !pr_load_init(b) || !pr_variant_kick(b, load) {
        return None;
    }
    let (w, h, samples) = (b.target_w, b.target_h, b.samples.max(1));
    let Some(i) = pr_scratch_for(b, w, h, samples, load) else {
        b.pr.no_scratch = b.pr.no_scratch.wrapping_add(1);
        glog_once!("pvr_backend: no SPM scratch for a {}x{} render: its kicks carry no PR state", w, h);
        return None;
    };
    let s = b.pr.scratch[i];
    let pbe = super::spm::pbe_state(w, h, load.output_dwords(), 0, samples, s.mem.gpu)?;
    let Ok(n) = pr_eot_data_write(b, doutu, pbe.state) else {
        glog_once!("pvr_backend: the partial render's end-of-tile program was refused: kicks carry no PR state");
        return None;
    };
    let pr = &mut b.kick.frag_pr;
    pr.spm_scratch_gpu = s.mem.gpu;
    pr.spm_scratch_bytes = s.bytes as u32;
    pr.pbe_word[0] = [pbe.reg[0], pbe.reg[1]];
    pr.eot_pds_data = b.eot_pr_data_off;
    pr.eot_pds_data_bytes = n * 4;
    pr.pds_pr_bgnd = pr_bgnd_words(&b.pr, i);
    let f = &b.kick.frag;
    if f.cmd_flags & FRAG_FLAGS_DEPTHBUFFER != 0 {
        let zs = super::pr_zs::pr_zs_words(
            f.isp_zlsctl,
            f.isp_zload_store_base,
            f.isp_stencil_load_store_base,
            u64::from(f.isp_bgobjdepth),
            f.cmd_flags,
        );
        b.kick.frag_pr.isp_zlsctl = zs.isp_zlsctl;
    }
    b.pr.last_filled = Some(i);
    Some(i)
}

/// Upload one program's words into `mem` (USC heap).
fn upload_words(mem: &mut OsalGpuMem, words: &[u32]) -> i32 {
    let bytes = core::mem::size_of_val(words);
    let rc = alloc_mapped(HEAP_USC_BASE, bytes, mem);
    if rc != 0 {
        return rc;
    }
    mem_write(mem, 0, words);
    cache_flush(mem, 0, bytes as u32);
    0
}

fn static_objects_init(b: &mut Backend, fl: &mut FbLoad) -> i32 {
    /* The background object's clear programs (our encoder's clear-attach:
     * shared register k to pixel output k, the packed colour DMAed there). */
    let mut rc = upload_words(&mut b.clear_fs2, &PVR_INTERNAL_CLEAR_ATTACH2);
    if rc == 0 {
        rc = upload_words(&mut b.clear_fs3, &PVR_INTERNAL_CLEAR_ATTACH3);
    }
    if rc == 0 {
        rc = upload_words(&mut b.clear_fs, &PVR_INTERNAL_CLEAR_ATTACH1);
    }
    if rc == 0 {
        rc = upload_words(&mut b.clear_fs4, &PVR_INTERNAL_CLEAR_ATTACH4);
    }
    if rc != 0 {
        return rc;
    }
    /* the same programs as a quad's FS: hand-built descriptors (no compiler
     * record describes a program the encoder built from no source) */
    fl.clear_fs_sh = ShcShader::ZERO;
    fl.clear_fs_sh.meta_off = SHC_NO_META;
    fl.clear_fs_sh.usc = PVR_INTERNAL_CLEAR_ATTACH1.as_ptr();
    fl.clear_fs_sh.usc_dw = PVR_INTERNAL_CLEAR_ATTACH1.len() as u32;
    fl.clear_fs_sh.temps = CLEAR_ATTACH_TEMPS as u16;
    fl.clear_fs_sh.num_outputs = 1;
    fl.clear_fs_sh.uniform_dwords = 1;
    fl.clear_fs2_sh = fl.clear_fs_sh;
    fl.clear_fs2_sh.usc = PVR_INTERNAL_CLEAR_ATTACH2.as_ptr();
    fl.clear_fs2_sh.usc_dw = PVR_INTERNAL_CLEAR_ATTACH2.len() as u32;
    fl.clear_fs2_sh.uniform_dwords = 2;
    fl.clear_fs4_sh = fl.clear_fs_sh;
    fl.clear_fs4_sh.usc = PVR_INTERNAL_CLEAR_ATTACH4.as_ptr();
    fl.clear_fs4_sh.usc_dw = PVR_INTERNAL_CLEAR_ATTACH4.len() as u32;
    fl.clear_fs4_sh.uniform_dwords = 4;
    fl.clear_fs4_sh.num_outputs = 4;
    for (sh, (words, dwords)) in fl.clear_tb_sh.iter_mut().zip(CLEAR_TB.iter().zip([1u16, 2, 4])) {
        *sh = ShcShader::ZERO;
        sh.meta_off = SHC_NO_META;
        sh.usc = words.as_ptr();
        sh.usc_dw = words.len() as u32;
        sh.temps = CLEAR_TB_TEMPS;
        sh.uniform_dwords = dwords;
        sh.num_tile_buffers = 1;
        sh.tile_buffer_sh = CLEAR_TB_SH;
    }

    for i in 0..b.nsets {
        rc = frame_set_static_init(b);
        if rc != 0 {
            return rc;
        }
        let fs = &mut b.sets[i];
        fs.pds_static = b.pds_static;
        fs.bg_color = b.bg_color;
        fs.bg_kick_off = b.bg_kick_off;
        fs.bg_dma_data_off = b.bg_dma_data_off;
        fs.bg_dma_code_off = b.bg_dma_code_off;
        fs.eot_data_off = b.eot_data_off;
        fs.eot_data_local = b.eot_data_local;
        fs.eot_pr_data_off = b.eot_pr_data_off;
        fs.eot_pr_data_local = b.eot_pr_data_local;
    }

    /* Framebuffer load: the quad's VS/FS USC and its six clip-space vertices. */
    const QUAD: [[f32; 4]; 6] = [
        [-1.0, -1.0, 0.0, 1.0],
        [1.0, -1.0, 0.0, 1.0],
        [1.0, 1.0, 0.0, 1.0],
        [-1.0, -1.0, 0.0, 1.0],
        [1.0, 1.0, 0.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0],
    ];
    const QUAD_BYTES: usize = 6 * 4 * size_of::<f32>();

    rc = upload_words(&mut b.fbload_fs, internal_words(internal(PVR_INTERNAL_FBLOAD)));
    if rc == 0 {
        rc = upload_words(&mut b.fbload_vs, internal_words(internal(PVR_INTERNAL_QUAD_VS)));
    }
    if rc == 0 {
        rc = upload_words(&mut b.mipgen_fs, internal_words(internal(PVR_INTERNAL_MIPGEN)));
    }
    if rc == 0 {
        rc = alloc_mapped(HEAP_GENERAL_BASE, QUAD_BYTES, &mut b.fbload_quad);
    }
    if rc == 0 {
        rc = alloc_mapped(HEAP_GENERAL_BASE, 4, &mut b.black_tex);
    }
    if rc != 0 {
        return rc;
    }
    /* GL's incomplete texture, and what a sampler with nothing bound reads:
     * one opaque black RGBA8 texel (R=G=B=0, A=1). */
    mem_write(&b.black_tex, 0, &[0xFF00_0000u32]);
    cache_flush(&b.black_tex, 0, 4);
    for (i, &row) in FBLOAD_RT.iter().enumerate() {
        rc = upload_words(&mut b.fbload_fs_rt[i], internal_words(internal(row)));
        if rc != 0 {
            return rc;
        }
        fl.fs_rt_sh[i] = *internal(row);
    }
    for (i, &row) in FBLOAD_INT.iter().enumerate() {
        rc = upload_words(&mut b.fbload_fs_int[i], internal_words(internal(row)));
        if rc != 0 {
            return rc;
        }
        fl.fs_int_sh[i] = *internal(row);
    }
    for (i, &row) in CLEAR_MASKED.iter().enumerate() {
        rc = upload_words(&mut b.clear_mask_fs[i], internal_words(internal(row)));
        if rc != 0 {
            return rc;
        }
        fl.clear_mask_sh[i] = *internal(row);
    }
    mem_write(&b.fbload_quad, 0, &QUAD);
    cache_flush(&b.fbload_quad, 0, QUAD_BYTES as u32);
    /* The quad's two shaders as our compiler recorded them: the FS's record
     * says it reads one texture (the target, sh0..19), the flip pair
     * `u_flip` (the uniform block, sh20..21) and gl_FragCoord.y's pair
     * after it (`fragcoord_ytf_off1`), and carries no ISP-feedback meta word
     * (`meta_off` SHC_NO_META: a zeroed one would DMA SHC_FS_META_DEFAULT
     * into sh0, the texture descriptor, and the colour reload would sample
     * garbage -- gl_test cases 11/13/21 read zeros once). */
    fl.vs_sh = *internal(PVR_INTERNAL_QUAD_VS);
    fl.fs_sh = *internal(PVR_INTERNAL_FBLOAD);
    /* the GPU mipmap quad's FS: the same shape (one texture at sh0..19, a
     * two-float block after it, gl_FragCoord.y's pair after that) */
    fl.mip_fs_sh = *internal(PVR_INTERNAL_MIPGEN);
    /* the three-levels quad's: the same, with a 12-dword block */
    fl.mip3_fs_sh = *internal(PVR_INTERNAL_MIPGEN3);
    /* EOT (pixel event) DATA segment slot; rewritten per frame with the
     * framebuffer address. The CODE lives at the static PDS offset the
     * firmware expects (PVR_RENDER_EOT_PDS_CODE_OFF, placed by the driver). */
    cache_flush(&b.pds_static, 0, PDS_STATIC_BYTES);
    0
}

#[no_mangle]
pub extern "C" fn pvr_backend_init() -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    let b = &mut p.b;

    if b.inited {
        return 0;
    }
    let Some(ops) = osal::ops() else {
        return -ENODEV;
    };
    if ops.gpu_alloc.is_none() || ops.submit.is_none() || ops.wait.is_none() {
        return -ENODEV;
    }
    {
        /* options may be set before init (and B_stats is not part of B) */
        let opt = b.opt;
        let pr_opt_set = b.pr_opt_set;
        /* ... and so may PVR_BACKEND_OPT_DEBUG, which hands out the dump
         * budget: keep it, or the dump an application asks for before the
         * first GL call never prints a line (the C loses it here). */
        let dbg_left = b.dbg_draws_left;
        let (kicks, waits) = (b.kicks, b.waits);
        let wait_timeouts = b.wait_timeouts;
        let (draws, tiles) = (b.draws_total, b.tiles_total);
        let (quads, splits) = (b.quads_total, b.splits_total);
        let empty_box = b.draws_empty_box;
        let ds_refused = b.ds_refused;
        let ds_full_refused = b.ds_full_refused;
        let (ds_slots_peak, ds_bytes_peak) = (b.ds_slots_peak, b.ds_bytes_peak);
        let ds_given_up = b.ds_given_up;
        let (depth_direct, depth_refused) = (b.depth_direct, b.depth_refused);
        let arena_hw = b.arena_hw;

        // SAFETY: all-zero is a valid Backend (see PVR); b is exclusive.
        unsafe { core::ptr::write_bytes(b as *mut Backend, 0, 1) };
        b.opt = opt;
        b.pr_opt_set = pr_opt_set;
        b.dbg_draws_left = dbg_left;
        b.kicks = kicks;
        b.waits = waits;
        b.wait_timeouts = wait_timeouts;
        b.draws_total = draws;
        b.tiles_total = tiles;
        b.quads_total = quads;
        b.splits_total = splits;
        b.draws_empty_box = empty_box;
        b.ds_refused = ds_refused;
        b.ds_full_refused = ds_full_refused;
        (b.ds_slots_peak, b.ds_bytes_peak) = (ds_slots_peak, ds_bytes_peak);
        b.ds_given_up = ds_given_up;
        (b.depth_direct, b.depth_refused) = (depth_direct, depth_refused);
        b.arena_hw = arena_hw;
        /* Bring-up budgets. The C keeps these in function-local statics, so
         * they survive an init; here they are part of the state init resets,
         * which makes a run's first kicks dumped whenever the backend starts
         * and keeps the unit tests independent of their order. */
        b.mrt_log_left = MRT_LOG_BUDGET;
        b.kick_log_left = KICK_LOG_BUDGET;
        b.draw_log_left = DRAW_LOG_BUDGET;
        /* the count the driver's end-of-tile program was brought up for
         * (`pvr_render_eot_four_rt`, set from the same decision before
         * `pvr_render_init`) */
        b.eot_pairs = eot_pds_pairs(eot_four_rt());
    }

    let queried = match ops.query {
        // SAFETY: `st` is a PvrRenderStatic, what OSAL_QUERY_RENDER_STATIC fills.
        Some(query) => unsafe {
            query(
                OSAL_QUERY_RENDER_STATIC,
                &mut b.st as *mut PvrRenderStatic as *mut c_void,
                size_of::<PvrRenderStatic>(),
            ) == 0
        },
        None => false,
    };
    if !queried {
        glog!("pvr_backend: platform has no render service");
        return -ENODEV;
    }
    if b.st.heap_base[PVR_RENDER_HEAP_GENERAL] != HEAP_GENERAL_BASE
        || b.st.heap_base[PVR_RENDER_HEAP_PDS] != HEAP_PDS_BASE
        || b.st.heap_base[PVR_RENDER_HEAP_USC] != HEAP_USC_BASE
    {
        glog!(
            "pvr_backend: heap layout mismatch with the driver: general 0x{:x} pds 0x{:x} usc 0x{:x} (expected 0x{:x} 0x{:x} 0x{:x})",
            b.st.heap_base[PVR_RENDER_HEAP_GENERAL],
            b.st.heap_base[PVR_RENDER_HEAP_PDS],
            b.st.heap_base[PVR_RENDER_HEAP_USC],
            HEAP_GENERAL_BASE,
            HEAP_PDS_BASE,
            HEAP_USC_BASE
        );
        return -EINVAL;
    }

    /* The partial render follows the driver's knob unless the application
     * said otherwise. An OSAL that does not answer has no knob: off. */
    if !b.pr_opt_set {
        let mut knob = 0u32;
        let answered = match ops.query {
            // SAFETY: `knob` is the u32 OSAL_QUERY_PVR_PARTIAL_RENDER fills.
            Some(query) => unsafe {
                query(OSAL_QUERY_PVR_PARTIAL_RENDER, &mut knob as *mut u32 as *mut c_void, size_of::<u32>()) == 0
            },
            None => false,
        };
        b.opt[PVR_BACKEND_OPT_PARTIAL_RENDER as usize] = u32::from(answered && knob != 0);
        if answered && knob != 0 {
            glog!("pvr_backend: partial render on (the driver's knob)");
        }
    }

    /* (the C code reads `rc` uninitialised in this loop's condition; every
     * build that works starts it at 0) */
    let mut rc = 0;
    // SAFETY: single-threaded by contract; no other reference is live.
    let cfg = unsafe { *ARENA_CFG.get() };
    b.nsets = cfg.sets;
    for i in 0..b.nsets {
        if rc != 0 {
            break;
        }
        let fs = &mut b.sets[i];

        rc = arena_init(&mut fs.pds, HEAP_PDS_BASE, cfg.pds_bytes);
        if rc == 0 {
            rc = arena_init(&mut fs.gen, HEAP_GENERAL_BASE, cfg.gen_bytes);
        }
        if rc == 0 {
            rc = alloc_mapped(HEAP_GENERAL_BASE, VDM_STREAM_BYTES as usize, &mut fs.vdm);
        }
        if rc == 0 {
            rc =
                osal::gpu_alloc_now(HEAP_GENERAL_BASE, (DBIAS_MAX_ENTRIES * 12) as usize, OSAL_MEM_DATA, &mut fs.dbias);
        }
        if rc == 0 {
            rc = osal::gpu_alloc_now(
                HEAP_GENERAL_BASE,
                (SCISSOR_MAX_ENTRIES * 8) as usize,
                OSAL_MEM_DATA,
                &mut fs.scissor,
            );
        }
    }
    if rc == 0 {
        rc = static_objects_init(b, &mut p.fbload);
    }
    if rc == 0 {
        b.cur = 0;
        (b.set_seq, b.set_clock) = ([0; PVR_BACKEND_FRAME_SETS], 0);
        b.frame_set_activate(0);
    }
    if rc != 0 {
        glog!("pvr_backend: init failed ({})", rc);
        return rc;
    }
    b.inited = true;
    glog!(
        "pvr_backend: init ok (pds arena off 0x{:x}, gen arena 0x{:x}, vdm 0x{:x}, clear_fs off 0x{:x})",
        heap_off_of(b.pds.mem.gpu),
        b.gen.mem.gpu,
        b.vdm.gpu,
        heap_off_of(b.clear_fs.gpu)
    );
    0
}

#[no_mangle]
pub extern "C" fn pvr_backend_shutdown() {
    // SAFETY: single-threaded by contract; no other reference is live.
    let p = unsafe { PVR.get() };
    if !p.b.inited {
        return;
    }
    /* A frame still being recorded is submitted, as a finish would, and the
     * last kick is waited for: the GPU may read every block below until it
     * completes. If it does not, the memory is kept (freeing what the GPU
     * still reads would be worse than losing it) and the line says so. */
    if flush_parked(p) != 0 {
        glog!("pvr_backend: shutdown: the parked frame did not submit; dropped");
    }
    if p.b.frame_open && flush(p) != 0 {
        glog!("pvr_backend: shutdown: the open frame did not submit; dropped");
    }
    let b = &mut p.b;
    let last = b.last_fence;
    if b.wait_fence(last, osal::OSAL_WAIT_SITE_SHUTDOWN) != 0 {
        glog!("pvr_backend: shutdown: kick {} did not complete: the backend's pool memory is kept", last);
        b.inited = false;
        held_release(); /* the OSAL keeps them until that kick is done */
        #[cfg(feature = "pvr-vertex-reuse")]
        super::vertex_reuse::reset(|_| ()); /* its lists are kept too */
        #[cfg(feature = "pvr-twiddled-maps")]
        super::twiddled_copy::reset(|_| ()); /* and its copies */
        #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
        super::lazy_chain::reset();
        return;
    }
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    super::lazy_chain::reset();
    #[cfg(feature = "pvr-vertex-reuse")]
    super::vertex_reuse::reset(osal::gpu_free_now);
    #[cfg(feature = "pvr-twiddled-maps")]
    super::twiddled_copy::reset(osal::gpu_free_now);
    /* Everything pvr_backend_init() and the draws allocated (the owner
     * report's backend lines name the same set): the frame sets in use, the
     * persistent programs and tables, the depth/stencil buffers. The
     * "active" fields (pds, gen, vdm, ...) are copies of a set's and are not
     * freed twice. */
    for i in 0..b.nsets {
        let fs = &mut b.sets[i];
        for m in [
            &mut fs.pds.mem,
            &mut fs.gen.mem,
            &mut fs.vdm,
            &mut fs.dbias,
            &mut fs.scissor,
            &mut fs.pds_static,
            &mut fs.bg_color,
        ] {
            osal::gpu_free_now(m);
        }
    }
    for m in [
        &mut b.clear_fs,
        &mut b.clear_fs2,
        &mut b.clear_fs3,
        &mut b.clear_fs4,
        &mut b.fbload_fs,
        &mut b.fbload_vs,
        &mut b.mipgen_fs,
        &mut b.mipgen3_fs,
        &mut b.fbload_quad,
        &mut b.black_tex,
        &mut b.seq_idx,
    ] {
        osal::gpu_free_now(m);
    }
    for m in b.fbload_fs_rt.iter_mut().chain(b.fbload_fs_int.iter_mut()).chain(b.clear_mask_fs.iter_mut()) {
        osal::gpu_free_now(m);
    }
    for m in b.fbload_fs_at.iter_mut().flatten().chain(b.clear_fs_at.iter_mut().flatten()) {
        osal::gpu_free_now(m);
    }
    for m in b.fbload_tb.iter_mut().chain(b.clear_tb.iter_mut()) {
        osal::gpu_free_now(m);
    }
    for s in b.ds.iter_mut() {
        osal::gpu_free_now(&mut s.mem);
        *s = DsBuf::ZERO;
    }
    b.ds_stage.clear();
    for s in b.ms.slot.iter_mut() {
        osal::gpu_free_now(&mut s.mem);
    }
    b.ms = MsStores::ZERO;
    for m in b.pr.mems() {
        if !m.impl_.is_null() {
            osal::gpu_free_now(m);
        }
    }
    b.pr = PrLoad::ZERO;
    if !b.vis.impl_.is_null() {
        osal::gpu_free_now(&mut b.vis);
    }
    b.vis = OsalGpuMem::ZERO;
    /* uploaded on demand: the next backend's first chain uploads it again */
    b.mipgen3_fs = OsalGpuMem::ZERO;
    (b.vis_frame, b.vis_fence, b.vis_mask, b.vis_lost) = (0, [0; VIS_SLOTS], [0; VIS_SLOTS], 0);
    b.vis_sum = [0; GLES_QUERY_HANDLES as usize];
    b.inited = false;
    /* what the back end held, and what it freed just now with parking on */
    held_release();
}

/* ------------------------------------------------------------------------- *
 * occlusion queries (docs/es3/occlusion-query.md 3.2)
 *
 * A draw carrying a query handle is a TRANSLUCENT object with
 * TA_STATE_ISPCTL.vistest and visreg = the handle; a kick with such draws
 * names a zeroed result area of its own as CR_ISP_OCLQRY_BASE and sets
 * FRAG_FLAGS_GETVISRESULTS; once the kick has completed the area's dwords
 * are added to the handles' sums on the CPU. Whether the ISP adds into a
 * dword or overwrites it is not known (Mesa keeps one register per query
 * across renders); an area per kick makes the answer the same either way.
 * The GL core ends the frame at glEndQuery through `query_end`: an occluder
 * recorded after the query in the same kick would otherwise hide the
 * query's draws in the ISP.
 * ------------------------------------------------------------------------- */

/// Add the counts of every completed kick's result area to its handles'
/// sums, and free the area.
fn vis_fold(b: &mut Backend) {
    let done = b.completed_fence();
    for i in 0..VIS_SLOTS {
        if b.vis_fence[i] == 0 || b.vis_fence[i] > done || b.vis.cpu.is_null() {
            continue;
        }
        let at = (b.vis.cpu as *mut u8).wrapping_add(i * VIS_SLOT_BYTES) as *mut u32;
        // SAFETY: the area is inside the live mapping; its kick completed.
        unsafe { osal::cache_invd(at as *mut c_void, VIS_SLOT_BYTES) };
        let mut m = b.vis_mask[i];
        while m != 0 {
            let h = m.trailing_zeros() as usize;
            m &= m - 1;
            // SAFETY: h < GLES_QUERY_HANDLES dwords into the area.
            let n = unsafe { at.add(h).read_volatile() };
            b.vis_sum[h] = b.vis_sum[h].wrapping_add(u64::from(n));
        }
        (b.vis_fence[i], b.vis_mask[i]) = (0, 0);
    }
}

/// A free result area for the kick being submitted: one whose kick has
/// completed (folded first), else the oldest one, after waiting for it.
fn vis_take_slot(b: &mut Backend) -> Option<usize> {
    if b.vis.cpu.is_null() {
        return None;
    }
    vis_fold(b);
    if let Some(i) = (0..VIS_SLOTS).find(|&i| b.vis_fence[i] == 0) {
        return Some(i);
    }
    let oldest = (0..VIS_SLOTS).min_by_key(|&i| b.vis_fence[i])?;
    if b.wait_fence(b.vis_fence[oldest], osal::OSAL_WAIT_SITE_VIS_SLOT) != 0 {
        return None;
    }
    vis_fold(b);
    (b.vis_fence[oldest] == 0).then_some(oldest)
}

/// `YakoglBackend::query_begin`: a query starts on `handle`. Every kick that
/// counted on it has completed (the GL core waited), so its areas fold into
/// the old sum before the sum is reset.
#[no_mangle]
pub extern "C" fn pvr_backend_query_begin(handle: u32) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };
    if !b.inited {
        return -ENODEV;
    }
    if handle == 0 || handle >= GLES_QUERY_HANDLES {
        return -EINVAL;
    }
    if b.vis.impl_.is_null() && alloc_mapped(HEAP_GENERAL_BASE, VIS_SLOTS * VIS_SLOT_BYTES, &mut b.vis) != 0 {
        if !b.vis.impl_.is_null() {
            held_free(&mut b.vis);
        }
        b.vis = OsalGpuMem::ZERO;
        glog_once!("pvr_backend: no GPU memory for the visibility results ({} bytes)", VIS_SLOTS * VIS_SLOT_BYTES);
        return -ENOMEM;
    }
    vis_fold(b);
    let bit = 1u64 << handle;
    b.vis_sum[handle as usize] = 0;
    b.vis_lost &= !bit;
    0
}

/// `YakoglBackend::query_end`: the query on `handle` ended. A frame that
/// holds its draws is submitted now, so nothing recorded after glEndQuery
/// shares their kick (the TBDR ordering hazard, 3.2).
#[no_mangle]
pub extern "C" fn pvr_backend_query_end(handle: u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if p.b.inited && p.b.frame_open && handle < GLES_QUERY_HANDLES && p.b.vis_frame & (1u64 << handle) != 0 {
        let _ = flush(p); /* a failed submit is counted by the kick's own result: lost */
    }
}

/// `YakoglBackend::query_result`: the samples counted on `handle` (a
/// non-exact count, Mesa's occlusionQueryPrecise = false; any non-zero value
/// is "passed"), every kick that counted on it completed.
///
/// # Safety
/// `samples` is null or valid for writing one u64.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_query_result(handle: u32, samples: *mut u64) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };
    if !b.inited || samples.is_null() || handle == 0 || handle >= GLES_QUERY_HANDLES {
        return -EINVAL;
    }
    vis_fold(b);
    let n = b.vis_sum[handle as usize];
    let lost = b.vis_lost & (1u64 << handle) != 0;
    // SAFETY: the caller's u64.
    unsafe { *samples = if lost { n.max(1) } else { n } };
    0
}

/* ------------------------------------------------------------------------- *
 * helpers
 * ------------------------------------------------------------------------- */
/// float -> IEEE half bits (round toward zero, overflow to infinity).
fn f32_to_f16_bits(f: f32) -> u32 {
    let x = f.to_bits();
    let sign = (x >> 16) & 0x8000;
    let exp = (x >> 23) & 0xff;
    let mut mant = x & 0x7f_ffff;

    if exp == 0xff {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    if exp > 142 {
        return sign | 0x7c00;
    }
    if exp < 103 {
        return sign;
    }
    if exp < 113 {
        mant |= 0x80_0000;
        return sign | (mant >> (126 - exp));
    }
    sign | ((exp - 112) << 10) | (mant >> 13)
}

/// The clear colour as the clear FS's output dwords for a float target:
/// RGBA16F = four halves in two dwords, R16F = one half, R32F = the float.
/// The clear colour as the clear fragment shader receives it.
///
/// For an ordinary target that is RGBA8 in the pixel's output-register order
/// -- the clear FS writes those bytes as its RGBA output and the PBE swizzle
/// puts them in the surface's memory layout on emit -- and for a float
/// render-target class it is the float encoding.
///
/// One function because there were three callers and they disagreed. The
/// background object packed with `pack_rgba8` and used the float encoding
/// only for a float class, which is right; `record_clear_quad` called
/// `pack_clear_float` unconditionally, and its fallthrough -- correct for
/// R32F, where the red channel IS the pixel -- handed an RGBA8888 target the
/// raw float bits of the red channel. A scissored clear therefore wrote
/// 0x3f800000 where it meant opaque red, which is what gl_test case 58's
/// "the clear is after the draw" check reads on the board and what dEQP-EGL's
/// twelve color_clears failures are.
///
/// For an integer target the four values are the raw integers of
/// glClearBuffer{i,ui}v (`GlesDraw::clear_rgba`'s bit patterns), packed into
/// the target's dwords by [`pack_clear_int`]. Zero past the dwords the
/// target takes ([`surf_out_dwords`]).
///
/// An sRGB target takes the linear colour as four halves, clamped to [0, 1]
/// (the target is unsigned normalised, ES 3.0.6 4.2.3), and the PBE encodes
/// it on store -- Mesa packs an sRGB clear colour the same way, as
/// F16F16F16F16 for the gamma'd PBE (pvr_arch_job_transfer.c:2372-2384).
pub fn clear_uniform(surf: u8, c: &[f32; 4]) -> [u32; 4] {
    /* RGBA32F's floats are its raw dwords ([`RGBA32F_LANES`]) */
    if let Some(l) = raw_layout(surf) {
        pack_clear_int(l, &c.map(f32::to_bits))
    } else if rt_class(surf) != 0 {
        let [a, b] = pack_clear_float(surf, c);
        [a, b, 0, 0]
    } else {
        [pack_rgba8(c), 0, 0, 0]
    }
}

/// An integer target's clear: Mesa's pvr_get_hw_clear_color
/// (vulkan/pvr_formats.c:145-218) for its accumulation format -- the low
/// byte (UINT8/SINT8, :177-182) or half-word (UINT16/SINT16, :193-198) of
/// each value side by side, a 32-bit value as it is (UINT32/SINT32,
/// :210-215), RGB10_A2UI as one 10/10/10/2 dword
/// (pvr_pack_a2x10y10z10_uint, :103-121) -- which is the program's own
/// packing of an integer output (`powervr::chain::pack_int_output`), so the
/// clear program moves the dwords to the pixel outputs as a draw would
/// write them. Only the target's channels: the rest of each dword is 0.
fn pack_clear_int(l: GlesIntLayout, v: &[u32; 4]) -> [u32; 4] {
    let low = |x: u32, n: u32| if n >= 32 { x } else { x & ((1 << n) - 1) };
    let mut out = [0u32; 4];
    for c in 0..l.channels as usize {
        let (dword, offset, width) = match l.bits {
            32 => (c, 0, 32),
            16 => (c / 2, 16 * (c % 2) as u32, 16),
            8 => (0, 8 * c as u32, 8),
            _ => (0, 10 * c as u32, if c == 3 { 2 } else { 10 }),
        };
        out[dword] |= low(v[c], width) << offset;
    }
    out
}

/// The float encoding of a clear colour for a float render-target class
/// (and an sRGB target's linear halves, clamped: [`clear_colour`]). Only
/// reached for those: [`clear_uniform`] is the way in.
fn pack_clear_float(surf: u8, c: &[f32; 4]) -> [u32; 2] {
    let c = &clear_colour(surf, c);
    if surf == GLES_SURF_RGBA16F || unorm_halves(surf) {
        [f32_to_f16_bits(c[0]) | (f32_to_f16_bits(c[1]) << 16), f32_to_f16_bits(c[2]) | (f32_to_f16_bits(c[3]) << 16)]
    } else if surf == GLES_SURF_R16F {
        [f32_to_f16_bits(c[0]), 0]
    } else {
        [c[0].to_bits(), 0]
    }
}

/// The clear colour a program writes into a target of format `surf`: as
/// given, but clamped to [0, 1] for an sRGB target, which is unsigned
/// normalised (ES 3.0.6 4.2.3) and whose F16 accumulation would keep a value
/// past 1 for the next blend to read. (An RGBA8 target's bytes clamp in
/// `pack_rgba8`; a float target keeps the value.) NaN clamps to 0.
fn clear_colour(surf: u8, c: &[f32; 4]) -> [f32; 4] {
    if unorm_halves(surf) {
        c.map(|v| {
            if v >= 1.0 {
                1.0
            } else if v > 0.0 {
                v
            } else {
                0.0
            }
        })
    } else {
        *c
    }
}

/// A `ShcShader::vs_*_id_reg1` field (register + 1, 0 = not read) as the
/// vertex program generator's register argument.
fn id_reg_of(reg1: u8) -> u32 {
    if reg1 != 0 {
        reg1 as u32 - 1
    } else {
        PVR_PDS_NO_ID_REG
    }
}

/// `PVR_PDS_ID_BASE_TO_STREAMS` when the vertex program has to add the
/// draw's base instance (GlesDraw::instance_id) to the instance number its
/// per-instance streams are fetched by, with or without a gl_InstanceID
/// register: under the feature pvr-instance-divisor, whenever a stream is per
/// instance (a chunk of a split draw starts at its first instance without a
/// base move). 0 otherwise, and always without the feature (the base then
/// goes only with a gl_InstanceID register, as before).
fn base_to_streams(streams: &[PvrPdsVertexStream]) -> u32 {
    if cfg!(feature = "pvr-instance-divisor") && streams.iter().any(|s| s.per_instance != 0) {
        PVR_PDS_ID_BASE_TO_STREAMS
    } else {
        0
    }
}

fn pack_rgba8(c: &[f32; 4]) -> u32 {
    let mut v = 0u32;

    for (i, &ch) in c.iter().enumerate() {
        let mut f = ch;

        if f < 0.0 {
            f = 0.0;
        }
        if f > 1.0 {
            f = 1.0;
        }
        let u = (f * 255.0 + 0.5) as i32;
        v |= (u as u32 & 0xff) << (8 * i); /* memory order R,G,B,A (LE 0xAABBGGRR) */
    }
    v
}

fn fbits(f: f32) -> u32 {
    f.to_bits()
}

fn map_cmp(c: GlesCmp) -> u32 {
    /* GlesCmp is in TA_CMPMODE order (NEVER..ALWAYS). */
    c & 7
}

fn seq_indices_ensure(b: &mut Backend, count: u32) -> i32 {
    let want = if count < 1024 { 1024 } else { count };

    if !b.seq_idx.cpu.is_null() && b.seq_idx_count >= count {
        return 0;
    }
    if count > 0xFFFF {
        return -EINVAL; /* u16 indices */
    }
    let mut fresh = OsalGpuMem::ZERO;
    if alloc_mapped(HEAP_GENERAL_BASE, (want * 2) as usize, &mut fresh) != 0 {
        osal::gpu_free_now(&mut fresh);
        return -ENOMEM;
    }
    /* the smaller one goes back: the OSAL holds it until the kicks that may
     * still read it (the open frame's, those in flight) have completed */
    held_free(&mut b.seq_idx);
    b.seq_idx = fresh;
    // SAFETY: a fresh, CPU-mapped (alloc_mapped), allocator-aligned block of
    // want * 2 bytes that nothing else references yet.
    let p = unsafe { core::slice::from_raw_parts_mut(b.seq_idx.cpu as *mut u16, want as usize) };
    for (i, v) in p.iter_mut().enumerate() {
        *v = i as u16;
    }
    cache_flush(&b.seq_idx, 0, want * 2);
    b.seq_idx_count = want;
    0
}

/// The clear-attach program that moves `dwords` packed colour dwords from
/// the uniform block to the pixel outputs ([`clear_uniform`]): its USC
/// address and its descriptor. One dword for the 8-bit targets, R16F and
/// R32F, two for RGBA16F, an integer target's one, two or four.
fn clear_program(b: &Backend, fl: &FbLoad, dwords: u32) -> (u64, *const ShcShader) {
    match dwords {
        2 => (b.clear_fs2.gpu, &fl.clear_fs2_sh),
        4 => (b.clear_fs4.gpu, &fl.clear_fs4_sh),
        _ => (b.clear_fs.gpu, &fl.clear_fs_sh),
    }
}

/// A draw into SRGB8_ALPHA8 attachments beside attachments of another
/// format as this back end draws it: every attachment of the list as the
/// non-sRGB ones are (the program writes each output in draw buffer 0's
/// class, one output register for an RGBA8 one), the sRGB attachments as
/// RGBA8 whose PBE state sets `gamma`: the PBE encodes their red, green and
/// blue on store, per render target as Mesa sets `reg.gamma` per attachment
/// (pvr_arch_job_common.c:163-171), from the linear bytes the program wrote
/// (an 8-per-channel source, where Mesa's halves would take two registers and
/// a program of the sRGB class). Their frame load decodes (the texture's
/// TPU gamma) to the linear bytes the RGBA8 load program packs, and their
/// clear colour is the linear one the RGBA8 attachments take: the PBE
/// encodes it with the rest. The second value is the slots (bit i: slot i,
/// 0 the frame's own `target_format`) that store with gamma.
fn srgb_beside_other_as_rgba8(d: &GlesDraw) -> (GlesDraw, u8) {
    let mut e = *d;
    let mut gamma = 0u8;
    let n = (e.num_targets as usize).min(e.targets.len());
    for (i, t) in e.targets[..n].iter_mut().enumerate() {
        if gles_surf_is_srgb(t.format) {
            t.format = GLES_SURF_RGBA8888;
            if t.gpu != 0 {
                gamma |= 1 << i;
            }
        }
    }
    if gles_surf_is_srgb(e.target_format) {
        e.target_format = GLES_SURF_RGBA8888;
        gamma |= 1;
    }
    (e, gamma)
}

/// Does the draw's attachment list hold an SRGB8_ALPHA8 attachment beside an
/// integer one under a mixed key (`super::target_keys::draw_target_keys`
/// gives the list, `target_key::SHC_TARGET_KEY_SRGB` its sRGB slot)? Such
/// an attachment is drawn as it is, not as RGBA8 ([`srgb_beside_other_as_rgba8`]):
/// the program writes its clamped colour as four halves in two registers
/// on an even one (`powervr::chain::TargetPack::Class` `SHC_RT_SRGB`), the
/// PBE state of the SRGB8_ALPHA8 format reads them as an F16 source and
/// encodes on store (`gamma`, [`pbe_reg_words_absent`]), the frame load
/// decodes it to halves (the RGBA16F load, [`pixel_class`]) and its clear is
/// its own quad of the linear colour's clamped halves
/// ([`clear_by_target_quads`], [`clear_uniform`]): the halves keep the
/// precision RGBA8's linear bytes lose before the encode.
fn srgb_slot_in_int_mix(d: &GlesDraw) -> bool {
    use crate::target_key::SHC_TARGET_KEY_SRGB;
    super::target_keys::draw_target_keys(d).is_ok_and(|(k, n)| {
        k[..n].contains(&SHC_TARGET_KEY_SRGB) && k[..n].iter().any(|&t| shaderc::ShcIntRt::of_key(t).is_some())
    })
}

/// A draw into several sRGB attachments as this back end draws it: into
/// RGBA8 attachments whose bytes are already encoded. The fragment shader
/// encodes its outputs ([`shaderc::SHC_BLEND_KEY_SRGB_ENCODED`]: one output
/// register each, where the halves of an sRGB attachment take two and three
/// would not fit the pixel's four); the clear colour's red, green and blue
/// are encoded here, to the byte the curve gives (`gl::srgb::encode`, the
/// GL core's codec), which the RGBA8 pack keeps exactly. From here on the
/// frame, its load (the bytes read back raw and stored as they were), its
/// clear and its end-of-tile emit (U8 sources, no PBE gamma) are the RGBA8
/// several-attachment path's.
fn srgb_targets_as_rgba8(d: &GlesDraw) -> GlesDraw {
    let mut e = *d;
    let n = (e.num_targets as usize).min(e.targets.len());
    for t in e.targets[..n].iter_mut().filter(|t| gles_surf_is_srgb(t.format)) {
        t.format = GLES_SURF_RGBA8888;
    }
    if gles_surf_is_srgb(e.target_format) {
        e.target_format = GLES_SURF_RGBA8888;
    }
    for c in e.clear_rgba[..3].iter_mut() {
        *c = f32::from(crate::gl::srgb::encode(*c)) / 255.0;
    }
    e
}

/// Is a colour clear of this surface drawn as a quad through the clear
/// program, rather than left to the background object? The float classes
/// (whose pixels the background object leaves untouched on silicon: gl_test
/// case 44) and the integer surfaces, whose clear is raw bits the
/// background program and the USC clear register were never measured with.
fn clears_by_quad(surf: u8) -> bool {
    rt_class(surf) != 0 || raw_lanes(surf)
}

/// The frame's first object: a full-screen quad that (a) loads the target's
/// colour when the frame does not clear it -- its FS (fbload.frag) fetches
/// the previous texel under every pixel, so earlier kicks into this target
/// survive (frames the GL core splits and apps that draw incrementally;
/// Mesa's index-list load) -- and/or (b) writes the depth/stencil clear
/// values into every pixel. (b) is needed because the ISP stores only the
/// pixels some object covered: uncovered pixels test against the background
/// depth fine, but the Z store writes 0 for them and the next kick would load
/// that (seen on silicon: gl_test case 13). Mesa clears attachments at the
/// start of a render the same way (pvr_perform_start_of_render_clears).
fn record_frame_quad(
    p: &mut Pvr,
    d: &GlesDraw,
    load_color: bool,
    init_depth: bool,
    init_stencil: bool,
    clear_float: bool,
) -> i32 {
    let b = &mut p.b;
    let fl = &mut p.fbload;
    let (vs_sh, fs_sh): (*const ShcShader, *const ShcShader) = (&fl.vs_sh, &fl.fs_sh);
    let rt_class = pixel_class(d.target_format);
    let rt_sh: *const ShcShader = if rt_class != 0 { &fl.fs_rt_sh[rt_class as usize - 1] } else { core::ptr::null() };
    /* an integer target, or RGBA32F's raw lanes ([`raw_layout`]) */
    let int = raw_lanes(d.target_format);
    let dwords = surf_out_dwords(d.target_format);
    let int_sh: *const ShcShader = &fl.fs_int_sh[fbload_int_index(dwords)];
    let (clear_gpu, clear_sh) = clear_program(b, fl, dwords);
    if clear_float {
        fl.clear_pack = clear_uniform(d.target_format, &b.clear_rgba);
    }
    let clear_pack: *const u32 = fl.clear_pack.as_ptr();
    let ld = &mut fl.load_draw;

    *ld = GlesDraw::ZERO;
    ld.target_gpu = d.target_gpu;
    ld.target_w = d.target_w;
    ld.target_h = d.target_h;
    ld.target_format = d.target_format;
    ld.prim = GLES_PRIM_TRIANGLES;
    ld.index_count = 6;
    ld.vs = vs_sh;
    ld.fs = fs_sh;
    ld.vs_usc_gpu = b.fbload_vs.gpu;
    ld.fs_usc_gpu = b.fbload_fs.gpu;
    if rt_class != 0 {
        /* a float target: the load FS packs the texel for its class (an
         * sRGB one's as RGBA16F's, the texture state decoding it,
         * `gles_surf_texfmt`) */
        ld.fs = rt_sh;
        ld.fs_usc_gpu = b.fbload_fs_rt[rt_class as usize - 1].gpu;
    }
    if int {
        /* an integer target: the load FS writes the pixel's bits back as
         * its dwords, read raw (`int_load_texfmt`, below) */
        ld.fs = int_sh;
        ld.fs_usc_gpu = b.fbload_fs_int[fbload_int_index(dwords)].gpu;
    }
    ld.attribs[0].vi_reg = 0;
    ld.attribs[0].components = 4;
    ld.attribs[0].stride = 16;
    ld.attribs[0].buffer_gpu = b.fbload_quad.gpu;
    ld.num_attribs = 1;
    ld.vs_output_size_dwords = 4;
    ld.textures[0].unit = 0;
    ld.textures[0].base_gpu = d.target_gpu;
    ld.textures[0].width = d.target_w;
    ld.textures[0].height = d.target_h;
    /* the target's own pitch: tex_pitch(w), or a view's wider one */
    ld.textures[0].stride_texels = crate::backend::draw_pitch(d);
    ld.target_pitch = d.target_pitch;
    ld.textures[0].wrap_s = GLES_WRAP_CLAMP_TO_EDGE;
    ld.textures[0].wrap_t = GLES_WRAP_CLAMP_TO_EDGE;
    ld.textures[0].mip_levels = 1;
    ld.textures[0].format = if int {
        int_load_texfmt(d.target_format)
    } else if b.frame_gamma & 1 != 0 {
        /* an sRGB attachment 0 drawn as RGBA8 ([`srgb_beside_other_as_rgba8`]) */
        GLES_TEXFMT_SRGB8_A8
    } else {
        gles_surf_texfmt(d.target_format)
    };
    ld.textures[0].bgra = if d.target_format == GLES_SURF_XRGB8888 { 1 } else { 0 };
    /* A multisampled frame going on from the kick before: the samples that
     * kick stored, not the resolved colour -- the store bound as the target's
     * multisampled image ([`MsStore`]; the descriptor's `smpcnt` is set
     * where it is built, `build_desc_block`), read by the same program at
     * the full sample rate (`loads_samples`), each instance its own sample. */
    if let Some(s) = b.ms.holding(d).filter(|_| load_color) {
        ld.textures[0].base_gpu = b.ms.slot[s].mem.gpu;
    }
    /* a list that starts past draw buffer 0 ([`frame_out_base`]): the load
     * writes the register attachment 0 is emitted from (8-bit only,
     * [`shifted_list_drawn`], so the RGBA8 row) */
    let base = frame_out_base(b);
    if load_color && base != 0 {
        let Some(gpu) = fbload_program_at(b, 0, base) else {
            glog_once!("yakogl/pvr: frame load: colour attachment 0 is not restored (no output registers for it)");
            return -1;
        };
        ld.fs_usc_gpu = gpu;
    }
    ld.num_textures = 1;
    ld.viewport[2] = d.target_w as i32;
    ld.viewport[3] = d.target_h as i32;
    ld.flip_y = d.flip_y;
    /* the load FS's uniform block: u_flip (fbload.frag) */
    fl.load_flip = fragcoord_y_pair(ld);
    ld.fs_uniform_cpu = fl.load_flip.as_ptr() as *const c_void;
    ld.fs_uniform_dwords = 2;
    ld.color_write = load_color; /* else the ISP writes depth/stencil only */
    ld.line_width = 1.0;
    /* the quad's z is 0 in NDC: a collapsed depth range lands it exactly on
     * the clear depth */
    ld.depth_func = GLES_CMP_ALWAYS;
    if init_depth {
        ld.depth_test = true;
        ld.depth_write = true;
        ld.depth_range = [b.clear_depth, b.clear_depth];
    } else {
        ld.depth_range[1] = 1.0;
    }
    if init_stencil {
        ld.stencil = true;
        ld.stencil_func = GLES_CMP_ALWAYS;
        ld.stencil_back_func = GLES_CMP_ALWAYS;
        ld.stencil_ref = b.clear_stencil;
        ld.stencil_back_ref = b.clear_stencil;
        ld.stencil_cmp_mask = 0xff;
        ld.stencil_back_cmp_mask = 0xff;
        ld.stencil_write_mask = 0xff;
        ld.stencil_back_write_mask = 0xff;
        ld.stencil_sfail = GLES_SOP_REPLACE;
        ld.stencil_dpfail = GLES_SOP_REPLACE;
        ld.stencil_dppass = GLES_SOP_REPLACE;
        ld.stencil_back_sfail = GLES_SOP_REPLACE;
        ld.stencil_back_dpfail = GLES_SOP_REPLACE;
        ld.stencil_back_dppass = GLES_SOP_REPLACE;
    }
    if !load_color && !clear_float {
        /* Depth/stencil only: the colour write is masked, so the quad has no
         * reason to sample the target -- a full-screen texture fetch per kick
         * whose result nothing keeps. The one-dword clear shader is the
         * cheapest program the driver has. */
        ld.fs = &fl.clear_fs_sh;
        ld.fs_usc_gpu = b.clear_fs.gpu;
        ld.num_textures = 0;
        ld.fs_uniform_cpu = clear_pack as *const c_void;
        ld.fs_uniform_dwords = 1;
    }
    if clear_float {
        /* the clear colour through the clear USC, as an ordinary draw: the
         * target's packed dwords moved to its pixel outputs */
        ld.fs = clear_sh;
        ld.fs_usc_gpu = clear_gpu;
        ld.num_textures = 0;
        ld.fs_uniform_cpu = clear_pack as *const c_void;
        ld.fs_uniform_dwords = dwords as u16;
        ld.color_write = true;
    }
    if record_draw_txn(b, &mut p.scratch, &fl.load_draw, 0, 6, None) != 0 {
        if !b.warned_load {
            glog!("pvr_backend: could not record the frame's load/clear quad");
        }
        b.warned_load = true;
        return -1;
    }
    b.frame_quads += 1;
    fl.loads = [AttachmentLoad::ZERO; PVR_BACKEND_MAX_RT as usize];
    if load_color {
        let ld = &fl.load_draw;
        let row = fbload_row(d.target_format);
        fl.loads[0] =
            AttachmentLoad { row, fs_usc_gpu: ld.fs_usc_gpu, tex: ld.textures[0], out_reg: frame_out_base(b) };
        if b.num_targets > 1 {
            return record_attachment_loads(p);
        }
    }
    0
}

impl AttachmentLoad {
    const ZERO: AttachmentLoad = AttachmentLoad { row: 0, fs_usc_gpu: 0, tex: GlesTextureBind::ZERO, out_reg: 0 };
}

/// The rest of a frame load of several colour attachments: the quad
/// [`record_frame_quad`] just recorded restored attachment 0 (from pixel
/// output register 0, where the end-of-tile emit reads it), so each later
/// attachment gets an object of its own, recorded after it -- the same
/// full-screen quad with that attachment's own program ([`fbload_row`]:
/// its integer layout read raw, or its float class), the attachment bound
/// as its texture, and the program's pixel output writes moved to the
/// registers the emit stores that attachment from ([`attachment_out_reg`],
/// [`fbload_program_at`]). It writes those registers alone, so what the
/// objects before it left in the others stays. Colour only: the depth and
/// stencil initialisation was the first quad's, and with the depth test
/// off each object is TRANSLUCENT, kept in submission order behind it.
/// An attachment with no target (a GL_NONE slot) is skipped, as the emit
/// skips it; one past the pixel's four registers, or whose program cannot
/// be moved, is not loaded, by name.
fn record_attachment_loads(p: &mut Pvr) -> i32 {
    for i in 1..(p.b.num_targets as usize).min(p.b.targets.len()) {
        let t = p.b.targets[i];
        if t.gpu == 0 {
            continue;
        }
        let row = fbload_row(t.format);
        if attachment_out_reg(&p.b, i).is_none() {
            if let Some(k) = attachment_tile_buffer(&p.b, i) {
                let rc = record_tile_load(p, i, k);
                if rc != 0 {
                    return rc;
                }
                continue;
            }
        }
        let b = &mut p.b;
        let fl = &mut p.fbload;
        let Some((reg, gpu)) = attachment_out_reg(b, i).and_then(|reg| Some((reg, fbload_program_at(b, row, reg)?)))
        else {
            glog_once!(
                "yakogl/pvr: frame load: colour attachment {} ({}) is not restored (no output registers for it)",
                i,
                gles_surf_name(t.format)
            );
            continue;
        };
        let int = raw_lanes(t.format);
        let sh: *const ShcShader = match row {
            0 => &fl.fs_sh,
            1..=3 => &fl.fs_rt_sh[row - 1],
            _ => &fl.fs_int_sh[row - 4],
        };
        let ld = &mut fl.load_draw;
        ld.fs = sh;
        ld.fs_usc_gpu = gpu;
        ld.textures[0].base_gpu = t.gpu;
        ld.textures[0].width = t.w;
        ld.textures[0].height = t.h;
        /* the emit's pitch for an attachment past the first */
        ld.textures[0].stride_texels = t.w.wrapping_add(1) & !1;
        ld.textures[0].format = if int {
            int_load_texfmt(t.format)
        } else if b.frame_gamma & (1 << i) != 0 {
            /* stored by the PBE's gamma: decoded by the TPU's, as the
             * RGBA8 load program packs linear bytes ([`srgb_beside_other_as_rgba8`]) */
            GLES_TEXFMT_SRGB8_A8
        } else {
            gles_surf_texfmt(t.format)
        };
        ld.textures[0].bgra = if t.format == GLES_SURF_XRGB8888 { 1 } else { 0 };
        ld.color_write = true;
        ld.depth_test = false;
        ld.depth_write = false;
        ld.depth_range = [0.0, 1.0];
        ld.stencil = false;
        if record_draw_txn(b, &mut p.scratch, &fl.load_draw, 0, 6, None) != 0 {
            if !b.warned_load {
                glog!("pvr_backend: could not record the frame's load of colour attachment {}", i);
            }
            b.warned_load = true;
            return -1;
        }
        b.frame_quads += 1;
        let ld = &fl.load_draw;
        fl.loads[i] = AttachmentLoad { row, fs_usc_gpu: ld.fs_usc_gpu, tex: ld.textures[0], out_reg: reg };
    }
    let (b, fl) = (&p.b, &p.fbload);
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
        for (i, l) in fl.loads.iter().enumerate().filter(|(_, l)| l.tex.base_gpu != 0) {
            glog!(
                "pvr_backend: frame load: attachment {} from 0x{:x} (texfmt 0x{:x}), load row {} at 0x{:x}, output register {}",
                i,
                l.tex.base_gpu,
                l.tex.format,
                l.row,
                l.fs_usc_gpu,
                l.out_reg
            );
        }
    }
    0
}

/// The tile buffer the end-of-tile emit reads the frame's attachment `i`
/// back from, when the frame spills it ([`attachment_out_reg`] has no
/// register for it): the attachments past the pixel's four output
/// registers are the last ones (`mrt_layout::layout`), the k-th of them in
/// tile buffer k, as the compiler stores them (`chain::target_layout`) and
/// the end-of-tile program loads them ([`spill_emit_program`]). None for an
/// attachment in the registers, one with no memory, one past the driver's
/// tile buffers, and a multisampled frame (the tile-buffer programs were
/// captured single-sampled).
fn attachment_tile_buffer(b: &Backend, i: usize) -> Option<usize> {
    let n = (b.num_targets as usize).min(b.targets.len());
    let present = |j: usize| if j == 0 { b.target_gpu != 0 } else { b.targets[j].gpu != 0 };
    if i == 0 || i >= n || !present(i) || b.samples > 1 || attachment_out_reg(b, i).is_some() {
        return None;
    }
    let first = (0..n).find(|&j| attachment_out_reg(b, j).is_none())?;
    let k = i - first;
    (k < PVR_RENDER_TILE_BUFFERS && b.st.tile_buffer_gpu[k] != 0).then_some(k)
}

/// The GPU address of a tile-buffer program ([`FBLOAD_TB_ROWS`],
/// [`CLEAR_TB`]) in `mem`, uploaded the first time a frame asks for it.
fn tile_program(mem: &mut OsalGpuMem, words: &[u32]) -> Option<u64> {
    if mem.gpu == 0 && upload_words(mem, words) != 0 {
        return None;
    }
    Some(mem.gpu)
}

/// Records `d` (a load or clear quad of the frame's attachment spilled to
/// tile buffer `k`) with that tile buffer's address at its program's first
/// pair ([`Backend::tb_quad`]).
fn record_tile_quad(b: &mut Backend, scratch: &mut Scratch, d: &GlesDraw, k: usize) -> i32 {
    b.tb_quad = Some(k as u8);
    let rc = record_draw_txn(b, scratch, d, 0, 6, None);
    b.tb_quad = None;
    rc
}

/// The frame load of attachment `i`, spilled to tile buffer `k`
/// ([`attachment_tile_buffer`]): the same full-screen quad as
/// [`record_attachment_loads`]' (the attachment bound as its texture, read
/// by its row's program, [`fbload_row`]), whose program stores the texel to
/// the tile buffer ([`FBLOAD_TB_ROWS`]) instead of the output registers, so
/// the end-of-tile emit stores the pixel back unless a later object wrote
/// it. Without it a continued frame, or a draw that does not cover the
/// target, stored the tile buffer's stale dwords for every pixel no draw
/// wrote. Colour only, after attachment 0's quad, as the others.
fn record_tile_load(p: &mut Pvr, i: usize, k: usize) -> i32 {
    let b = &mut p.b;
    let fl = &mut p.fbload;
    let t = b.targets[i];
    let row = fbload_row(t.format);
    let Some(gpu) = tile_program(&mut b.fbload_tb[row], internal_words(internal(FBLOAD_TB_ROWS[row]))) else {
        glog_once!(
            "yakogl/pvr: frame load: colour attachment {} ({}) in tile buffer {} is not restored (no program)",
            i,
            gles_surf_name(t.format),
            k
        );
        return 0;
    };
    let ld = &mut fl.load_draw;
    ld.fs = internal(FBLOAD_TB_ROWS[row]);
    ld.fs_usc_gpu = gpu;
    ld.textures[0].base_gpu = t.gpu;
    ld.textures[0].width = t.w;
    ld.textures[0].height = t.h;
    ld.textures[0].stride_texels = t.w.wrapping_add(1) & !1;
    ld.textures[0].format = if raw_lanes(t.format) {
        int_load_texfmt(t.format)
    } else if b.frame_gamma & (1 << i) != 0 {
        GLES_TEXFMT_SRGB8_A8
    } else {
        gles_surf_texfmt(t.format)
    };
    ld.textures[0].bgra = if t.format == GLES_SURF_XRGB8888 { 1 } else { 0 };
    ld.color_write = true;
    ld.depth_test = false;
    ld.depth_write = false;
    ld.depth_range = [0.0, 1.0];
    ld.stencil = false;
    if record_tile_quad(b, &mut p.scratch, &fl.load_draw, k) != 0 {
        if !b.warned_load {
            glog!("pvr_backend: could not record the frame's load of colour attachment {} (tile buffer {})", i, k);
        }
        b.warned_load = true;
        return -1;
    }
    b.frame_quads += 1;
    let ld = &fl.load_draw;
    fl.loads[i] = AttachmentLoad {
        row,
        fs_usc_gpu: ld.fs_usc_gpu,
        tex: ld.textures[0],
        out_reg: PVR_BACKEND_MAX_OUT_REGS + k as u32,
    };
    0
}

/// A glClear the frame's background object cannot carry out: one with the
/// scissor on, or one that must leave some stencil bits alone. The ISP
/// background object covers the whole target and has no scissor and no write
/// masks, so the clear becomes a full-screen quad drawn in sequence with the
/// frame's other objects -- the same quad [`record_frame_quad`] builds, with
/// this draw's scissor, colour write enable, depth write and stencil write
/// mask.
///
/// The colour comes from the clear shader (a constant from a uniform), so a
/// per-channel colour mask (`d.clear_color_mask`, the GL mask captured at
/// the glClear -- never `d.color_mask`, which is the next draw's) is applied
/// by drawing with the
/// masked clear program for it ([`CLEAR_MASKED`]): glColorMask is lowered
/// into the fragment shader on this GPU, as Mesa's pvr lowers a write mask.
/// Measured on the AM62P (Zephyr, f9f4896f): dEQP color_clear 19/19 and the
/// gl_test regression set plus 102, 103 and 107 32/32 masked, 30/32 with
/// every channel cleared (am62p-board).
///
/// The colour goes to the frame's attachments `d.clear_target_mask` names
/// (0: attachment 0 alone, the quad's colour as it always was): attachment 0
/// by this quad, each later one by a quad of its own
/// ([`record_slot_clear_quad`]).
///
/// A glClear (`clear_target_mask` 0) of a frame whose attachments are
/// several with an integer one among them clears every attachment the frame
/// has ([`frame_int_beside_another`]): each in its own class, attachment 0
/// by this quad and each later one at its own registers. A clear quad that
/// wrote attachment 0 alone left the others to whatever the frame's load put
/// in their registers, so a scissored glClear of RGBA8 + R32UI left R32UI
/// uncleared.
fn record_clear_quad(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let slots = match d.clear_target_mask {
        0 => match frame_int_beside_another(&p.b) {
            0 => 1,
            present => present,
        },
        m => m,
    };
    let rc = record_clear_quad0(p, d, slots & 1 != 0);
    if rc != 0 || !d.do_clear {
        return rc;
    }
    for k in 1..(p.b.num_targets as usize).min(PVR_BACKEND_MAX_RT as usize) {
        if slots & (1 << k) != 0 {
            let rc = record_slot_clear_quad(p, d, k);
            if rc != 0 {
                return rc;
            }
        }
    }
    0
}

/// The frame's present attachments (bit i: attachment i) when they are
/// several and one of them is integer, else 0.
fn frame_int_beside_another(b: &Backend) -> u8 {
    let n = (b.num_targets as usize).min(b.targets.len());
    let slot =
        |i: usize| if i == 0 { (b.target_gpu, b.target_format) } else { (b.targets[i].gpu, b.targets[i].format) };
    let present = (0..n).filter(|&i| slot(i).0 != 0).fold(0u8, |m, i| m | 1 << i);
    let int = (0..n).any(|i| present & (1 << i) != 0 && gles_surf_is_integer(slot(i).1));
    if present.count_ones() > 1 && int {
        present
    } else {
        0
    }
}

/// Whether the frame's attachments are drawn by the program of their mixed
/// key or of their one integer layout, which stores every attachment past
/// the pixel's four output registers to its own tile buffer
/// ([`int_targets_drawn`]): an integer attachment beside another
/// ([`frame_int_beside_another`]), or a dense list of two or more whose
/// per-target keys differ (RGBA8 beside RGBA16F, a float-class mix of four
/// targets past the registers) or are RGB10_A2's
/// (`target_key::shc_blend_key_mixed`'s rule), or such a mix around a
/// GL_NONE draw buffer that `target_keys::slot_target_keys` lists. The
/// end-of-tile emit reads
/// several spilled attachments back only for such a frame
/// ([`spill_emit_program`]).
fn frame_spills_per_target(b: &Backend) -> bool {
    if frame_int_beside_another(b) != 0 {
        return true;
    }
    let n = (b.num_targets as usize).min(b.targets.len());
    let slot =
        |i: usize| if i == 0 { (b.target_gpu, b.target_format) } else { (b.targets[i].gpu, b.targets[i].format) };
    if n < 2 {
        return false;
    }
    if (0..n).any(|i| slot(i).0 == 0) {
        /* a GL_NONE draw buffer among them: per target where the list has
         * keys and they are a mix's (`target_keys::slot_target_keys`: the
         * slot is one register stored nowhere, and no spilled slot is it) */
        let mut slots = [None; PVR_BACKEND_MAX_RT as usize];
        for (i, s) in slots.iter_mut().enumerate().take(n) {
            *s = (slot(i).0 != 0).then_some(slot(i).1);
        }
        return super::target_keys::slot_target_keys(&slots[..n])
            .is_ok_and(|(k, m)| crate::target_key::shc_blend_key_mixed(&k[..m]).is_some());
    }
    let Some(k0) = crate::target_key::gles_surf_mixed_target_key(slot(0).1) else { return false };
    let mut differ = false;
    for i in 1..n {
        match crate::target_key::gles_surf_mixed_target_key(slot(i).1) {
            Some(k) => differ |= k != k0,
            None => return false,
        }
    }
    differ || k0 == crate::target_key::SHC_TARGET_KEY_RGB10A2
}

/// The channels a colour clear under `mask` (bit 0 R .. 3 A) writes in an
/// attachment of `fmt`, as the clear quads take it: a one-channel float
/// target has red alone, written or not; an integer one its own channels,
/// all (0xf) or none, else the mask as it is (keeps some of its channels).
fn clear_mask_of(fmt: u8, mask: u8) -> u8 {
    let mut mask = mask & 0xf;
    if pixel_class(fmt) >= 2 {
        mask = if mask & 1 != 0 { 0xf } else { 0 };
    }
    if let Some(l) = raw_layout(fmt) {
        let own = (1u8 << l.channels) - 1;
        mask = match mask & own {
            0 => 0,
            m if m == own => 0xf,
            _ => mask,
        };
    }
    mask
}

/// A colour clear under a colour mask that keeps some channels, of a mix: an
/// integer attachment beside one of another format.
pub const REFUSE_MIX_CLEAR_MASK: &str =
    "yakogl/pvr: clear refused: a colour mask that keeps some channels of a colour attachment beside an integer one (not built)";

/// Whether the colour clear of `d` is refused ([`REFUSE_MIX_CLEAR_MASK`]):
/// the attachments (within `max_rt`) are several, one is integer and they
/// are not all of one format, and the clear names an attachment whose
/// channels the mask keeps only some of ([`clear_mask_of`]) where no clear
/// program can keep the others -- attachment 0 when it is integer, any
/// later one (the per-attachment clear programs write every channel). A
/// float attachment 0 under such a mask takes the masked clear program, as
/// a single target does, and is drawn.
fn mix_clear_refused(d: &GlesDraw, max_rt: u32) -> bool {
    if !d.do_clear {
        return false;
    }
    let (slots, present) = clear_slots(d, max_rt);
    let fmt = |i: usize| if i == 0 { d.target_format } else { d.targets[i].format };
    let has = |i: usize| present & (1 << i) != 0;
    let n = PVR_BACKEND_MAX_RT as usize;
    let int = (0..n).any(|i| has(i) && gles_surf_is_integer(fmt(i)));
    let first = (0..n).find(|&i| has(i)).map(fmt);
    let one_format = (0..n).all(|i| !has(i) || Some(fmt(i)) == first);
    if present.count_ones() < 2 || !int || one_format {
        return false;
    }
    (0..n).any(|i| {
        let m = clear_mask_of(fmt(i), d.clear_color_mask);
        slots & (1 << i) != 0 && m != 0 && m != 0xf && (i != 0 || gles_surf_is_integer(fmt(i)))
    })
}

/// The attachments of `d` (bit i: attachment i, within the `max_rt` a
/// frame keeps) the frame it opens spills to tile buffers: present, and past
/// the pixel's four output registers ([`draw_target_out_reg`] has none).
fn draw_spilled_present(d: &GlesDraw, max_rt: u32) -> u8 {
    let (_, present) = clear_slots(d, max_rt);
    (1..PVR_BACKEND_MAX_RT as usize)
        .filter(|&i| present & (1 << i) != 0 && draw_target_out_reg(d, i).is_none())
        .fold(0u8, |m, i| m | 1 << i)
}

/// The frame slots (bit i: attachment i) a colour clear of `d` writes, and
/// the slots `d` has (a slot with no target, a GL_NONE draw buffer, is not
/// one), both within the `max_rt` attachments a frame keeps.
/// `clear_target_mask` 0 is every slot; a bit past the slots is dropped.
fn clear_slots(d: &GlesDraw, max_rt: u32) -> (u8, u8) {
    let n = (u32::from(d.num_targets.max(1))).min(max_rt).min(PVR_BACKEND_MAX_RT) as usize;
    let present =
        (0..n).filter(|&i| if i == 0 { d.target_gpu != 0 } else { d.targets[i].gpu != 0 }).fold(0u8, |m, i| m | 1 << i);
    let slots = if d.clear_target_mask == 0 { present } else { d.clear_target_mask & present };
    (slots, present)
}

/// Whether the colour clear of `d` (a whole-target one, the background
/// object's otherwise) is drawn as one quad per attachment instead: it
/// clears some of several attachments and not the others (glClearBuffer of
/// one draw buffer, `clear_target_mask`), which the background object
/// cannot do -- it starts every attachment from the clear colour -- or the
/// attachments are several, one is integer, and the background clear of
/// several attachments cannot carry them ([`mrt_clear_dwords_of`] 0: a
/// float-class attachment among them, one past the pixel's four registers,
/// four registers on a three-pair backend) -- or it names an attachment the
/// frame spills to a tile buffer ([`draw_spilled_present`]), which the
/// background object's registers never reach. The frame then loads every
/// attachment, as a frame without a colour clear does, and each attachment
/// the clear names is drawn over by a quad that writes its own output
/// registers, or its own tile buffer, alone ([`record_slot_clear_quad`]),
/// so the others keep their pixels.
fn clear_by_target_quads(b: &Backend, d: &GlesDraw) -> bool {
    if !d.do_clear || d.clear_quad {
        return false;
    }
    let (slots, present) = clear_slots(d, b.eot_pairs);
    let several = present.count_ones() > 1;
    let fmt = |i: usize| if i == 0 { d.target_format } else { d.targets[i].format };
    let any_int = (0..PVR_BACKEND_MAX_RT as usize).any(|i| present & (1 << i) != 0 && gles_surf_is_integer(fmt(i)));
    slots != present
        || (several && any_int && mrt_clear_dwords_of(d, b.eot_pairs) == 0)
        || slots & draw_spilled_present(d, b.eot_pairs) != 0
}

/// The colour clear of the frame's attachment `k` (1..): the same
/// full-screen quad as [`record_clear_quad0`]'s, under the clear's scissor,
/// whose program is the clear-attach program of that attachment's dwords
/// with its output writes moved to the registers the end-of-tile emit
/// stores attachment `k` from ([`attachment_out_reg`],
/// [`clear_program_at`]). It writes those registers alone, so the other
/// attachments keep what the frame's load (or a draw) left in theirs. Colour
/// only. An attachment the frame spills to tile buffer t
/// ([`attachment_tile_buffer`]) has its packed colour stored there instead
/// ([`CLEAR_TB`]), the tile buffer the end-of-tile emit stores it from. An
/// attachment the emit stores from neither, or a colour mask that keeps
/// some of its channels (the masked programs write pixel output 0), is not
/// cleared, by name.
fn record_slot_clear_quad(p: &mut Pvr, d: &GlesDraw, k: usize) -> i32 {
    let t = p.b.targets[k];
    if t.gpu == 0 {
        return 0;
    }
    let mask = clear_mask_of(t.format, d.clear_color_mask);
    if mask == 0 {
        return 0;
    }
    if mask != 0xf {
        glog_once!(
            "yakogl/pvr: clear of colour attachment {} ({}) under a partial colour mask: not cleared (not built)",
            k,
            gles_surf_name(t.format)
        );
        return 0;
    }
    let b = &mut p.b;
    let dwords = surf_out_dwords(t.format);
    /* an attachment spilled to tile buffer `tb`: its packed colour stored
     * there ([`CLEAR_TB`]), where the end-of-tile emit reads it */
    let tile = if attachment_out_reg(b, k).is_none() { attachment_tile_buffer(b, k) } else { None };
    if let Some(tb) = tile {
        let i = fbload_int_index(dwords);
        let Some(gpu) = tile_program(&mut b.clear_tb[i], CLEAR_TB[i]) else {
            glog_once!(
                "yakogl/pvr: clear of colour attachment {} ({}) in tile buffer {}: no program, not cleared",
                k,
                gles_surf_name(t.format),
                tb
            );
            return 0;
        };
        let fl = &mut p.fbload;
        fl.clear_pack = clear_uniform(t.format, &d.clear_rgba);
        let sh: *const ShcShader = &fl.clear_tb_sh[i];
        clear_quad_draw(b, fl, d, sh, gpu, [1, 2, 4][i]);
        if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
            glog!(
                "pvr_backend: clear of colour attachment {} ({}) into tile buffer {}, program at 0x{:x}",
                k,
                gles_surf_name(t.format),
                tb,
                gpu
            );
        }
        if record_tile_quad(b, &mut p.scratch, &fl.load_draw, tb) != 0 {
            if !b.warned_load {
                glog!("pvr_backend: could not record the clear quad of colour attachment {}", k);
            }
            b.warned_load = true;
            return -1;
        }
        return 0;
    }
    let Some((reg, gpu)) = attachment_out_reg(b, k).and_then(|reg| Some((reg, clear_program_at(b, dwords, reg)?)))
    else {
        glog_once!(
            "yakogl/pvr: clear of colour attachment {} ({}): no output registers for it, not cleared",
            k,
            gles_surf_name(t.format)
        );
        return 0;
    };
    let fl = &mut p.fbload;
    let (_, sh) = clear_program(b, fl, dwords);
    fl.clear_pack = clear_uniform(t.format, &d.clear_rgba);
    clear_quad_draw(b, fl, d, sh, gpu, dwords as u16);
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
        glog!(
            "pvr_backend: clear of colour attachment {} ({}) from output register {}, program at 0x{:x}",
            k,
            gles_surf_name(t.format),
            reg,
            gpu
        );
    }
    if record_draw_txn(b, &mut p.scratch, &fl.load_draw, 0, 6, None) != 0 {
        if !b.warned_load {
            glog!("pvr_backend: could not record the clear quad of colour attachment {}", k);
        }
        b.warned_load = true;
        return -1;
    }
    0
}

/// [`record_slot_clear_quad`]'s quad in `fl.load_draw`: the full-screen
/// quad under the clear's scissor, drawn by program `sh` at `gpu` from the
/// `dwords` packed colour dwords in `fl.clear_pack`. Colour only.
fn clear_quad_draw(b: &Backend, fl: &mut FbLoad, d: &GlesDraw, sh: *const ShcShader, gpu: u64, dwords: u16) {
    let clear_pack: *const c_void = fl.clear_pack.as_ptr() as *const c_void;
    let vs_sh: *const ShcShader = &fl.vs_sh;
    let ld = &mut fl.load_draw;

    *ld = GlesDraw::ZERO;
    ld.target_gpu = d.target_gpu;
    ld.target_w = d.target_w;
    ld.target_h = d.target_h;
    ld.target_pitch = d.target_pitch;
    ld.target_format = d.target_format;
    ld.samples = d.samples;
    ld.prim = GLES_PRIM_TRIANGLES;
    ld.index_count = 6;
    ld.vs = vs_sh;
    ld.vs_usc_gpu = b.fbload_vs.gpu;
    ld.attribs[0].vi_reg = 0;
    ld.attribs[0].components = 4;
    ld.attribs[0].stride = 16;
    ld.attribs[0].buffer_gpu = b.fbload_quad.gpu;
    ld.num_attribs = 1;
    ld.vs_output_size_dwords = 4;
    ld.viewport[2] = d.target_w as i32;
    ld.viewport[3] = d.target_h as i32;
    ld.flip_y = d.flip_y;
    ld.line_width = 1.0;
    ld.scissor = d.scissor;
    ld.scissor_rect = d.scissor_rect;
    ld.fs = sh;
    ld.fs_usc_gpu = gpu;
    ld.fs_uniform_cpu = clear_pack;
    ld.fs_uniform_dwords = dwords;
    ld.color_write = true;
    ld.color_mask = 0xf;
    ld.depth_func = GLES_CMP_ALWAYS;
    ld.depth_range[1] = 1.0;
}

/// [`record_clear_quad`]'s quad: attachment 0's colour (when `slot0`), the
/// depth and the stencil.
fn record_clear_quad0(p: &mut Pvr, d: &GlesDraw, slot0: bool) -> i32 {
    let has_ds = p.b.frame_ds.buf().is_some();
    let class = pixel_class(d.target_format);
    let mut mask = if d.do_clear && slot0 { d.clear_color_mask & 0xf } else { 0 };
    /* A one-channel float target has only red: it is written or it is not. */
    if class >= 2 {
        mask = if mask & 1 != 0 { 0xf } else { 0 };
    }
    /* An integer target: its own channels written or none. A mask that
     * keeps some of them would need the pixel's other channels kept, which
     * the masked clear programs do for the float classes only (they convert
     * what they read): refused by name. RGBA32F's raw lanes as well. */
    if let Some(l) = raw_layout(d.target_format) {
        let own = (1u8 << l.channels) - 1;
        mask = match mask & own {
            0 => 0,
            m if m == own => 0xf,
            _ => {
                glog_once!(
                    "yakogl/pvr: clear refused: a colour mask that keeps some channels of a {} target",
                    gles_surf_name(d.target_format)
                );
                return -util::ENOTSUP;
            }
        };
    }
    let color = d.do_clear && slot0 && mask != 0;
    let depth = d.do_clear_depth && has_ds;
    let stencil = d.do_clear_stencil && has_ds;

    if !color && !depth && !stencil {
        return 0;
    }
    let b = &mut p.b;
    let fl = &mut p.fbload;
    let dwords = surf_out_dwords(d.target_format);
    let masked = if raw_lanes(d.target_format) { None } else { clear_masked_index(class, mask) };
    let (mut clear_gpu, clear_one) = clear_program(b, fl, dwords);
    /* a list that starts past draw buffer 0 ([`frame_out_base`]): the clear
     * writes the register attachment 0 is emitted from. The masked clear
     * programs write pixel output 0 and are not moved: refused by name. */
    let base = frame_out_base(b);
    if color && base != 0 {
        if masked.is_some() {
            glog_once!(
                "yakogl/pvr: clear refused: a colour mask that keeps some channels, draw buffer 0 GL_NONE (not built)"
            );
            return -util::ENOTSUP;
        }
        let Some(gpu) = clear_program_at(b, dwords, base) else {
            glog_once!("yakogl/pvr: clear of colour attachment 0: no output registers for it, not cleared");
            return -util::ENOTSUP;
        };
        clear_gpu = gpu;
    }
    let clear_sh: *const ShcShader = match masked {
        Some(i) => &fl.clear_mask_sh[i],
        None => clear_one,
    };
    fl.clear_pack = clear_uniform(d.target_format, &d.clear_rgba);
    fl.clear_rgba = clear_colour(d.target_format, &d.clear_rgba);
    let clear_pack: *const c_void = match masked {
        /* clear.frag's uniform: the colour as four floats */
        Some(_) => fl.clear_rgba.as_ptr() as *const c_void,
        None => fl.clear_pack.as_ptr() as *const c_void,
    };
    let vs_sh: *const ShcShader = &fl.vs_sh;
    let ld = &mut fl.load_draw;

    *ld = GlesDraw::ZERO;
    ld.target_gpu = d.target_gpu;
    ld.target_w = d.target_w;
    ld.target_h = d.target_h;
    ld.target_pitch = d.target_pitch;
    ld.target_format = d.target_format;
    ld.samples = d.samples;
    ld.prim = GLES_PRIM_TRIANGLES;
    ld.index_count = 6;
    ld.vs = vs_sh;
    ld.vs_usc_gpu = b.fbload_vs.gpu;
    ld.attribs[0].vi_reg = 0;
    ld.attribs[0].components = 4;
    ld.attribs[0].stride = 16;
    ld.attribs[0].buffer_gpu = b.fbload_quad.gpu;
    ld.num_attribs = 1;
    ld.vs_output_size_dwords = 4;
    ld.viewport[2] = d.target_w as i32;
    ld.viewport[3] = d.target_h as i32;
    ld.flip_y = d.flip_y;
    ld.line_width = 1.0;
    ld.scissor = d.scissor;
    ld.scissor_rect = d.scissor_rect;

    /* the clear colour, packed for the target's class, through the clear USC */
    ld.fs = clear_sh;
    ld.fs_usc_gpu = match masked {
        Some(i) => b.clear_mask_fs[i].gpu,
        None => clear_gpu,
    };
    ld.fs_uniform_cpu = clear_pack;
    ld.fs_uniform_dwords = match masked {
        Some(_) => 4,
        None => dwords as u16,
    };
    ld.color_write = color;
    ld.color_mask = mask;

    /* The quad sits at NDC z 0; a collapsed depth range puts it exactly on
     * the clear depth, and depth ALWAYS makes every covered pixel take it. */
    ld.depth_func = GLES_CMP_ALWAYS;
    if depth {
        ld.depth_test = true;
        ld.depth_write = true;
        ld.depth_range = [d.clear_depth, d.clear_depth];
    } else {
        ld.depth_range[1] = 1.0;
    }
    if stencil {
        ld.stencil = true;
        ld.stencil_func = GLES_CMP_ALWAYS;
        ld.stencil_back_func = GLES_CMP_ALWAYS;
        ld.stencil_ref = d.clear_stencil;
        ld.stencil_back_ref = d.clear_stencil;
        ld.stencil_cmp_mask = 0xff;
        ld.stencil_back_cmp_mask = 0xff;
        /* GL: the stencil write mask says which bits the clear may change */
        ld.stencil_write_mask = d.stencil_write_mask;
        ld.stencil_back_write_mask = d.stencil_write_mask;
        ld.stencil_sfail = GLES_SOP_REPLACE;
        ld.stencil_dpfail = GLES_SOP_REPLACE;
        ld.stencil_dppass = GLES_SOP_REPLACE;
        ld.stencil_back_sfail = GLES_SOP_REPLACE;
        ld.stencil_back_dpfail = GLES_SOP_REPLACE;
        ld.stencil_back_dppass = GLES_SOP_REPLACE;
    }
    /* Not counted as a frame quad: it is one of the frame's objects, so a
     * later background clear still sees draws ahead of it and flushes. */
    if record_draw_txn(b, &mut p.scratch, &fl.load_draw, 0, 6, None) != 0 {
        if !b.warned_load {
            glog!("pvr_backend: could not record the scissored/masked clear quad");
        }
        b.warned_load = true;
        return -1;
    }
    0
}

/// The depth/stencil buffer for ds_id at w x h (an index into `b.ds`; `None`:
/// it could not be allocated): allocated tile aligned on first use. A buffer resized under the same
/// id (renderbuffer re-storage) goes back to the pool and gets a fresh
/// allocation. A free slot is there: `ds_make_room` made room before the
/// frame began (a buffer that holds contents is never given up for another);
/// when there is none, or the allocation fails, the answer is `None` and
/// `ds_resolve` marks the attachment's contents lost.
fn ds_get(b: &mut Backend, id: DsKey, w: u32, h: u32, samples: u32) -> Option<usize> {
    let mut free_slot: Option<usize> = None;
    /* per-sample storage: 4 words a pixel at 4x ([`ds_bytes`], [`ds_sample0`]);
     * a size whose buffer bytes do not fit a usize gets no buffer (the C
     * code wrapped and allocated a buffer smaller than the ISP writes) */
    let bytes = ds_bytes(w, h, samples);
    b.ds_clock = b.ds_clock.wrapping_add(1);
    let now = b.ds_clock;

    for (i, s) in b.ds.iter_mut().enumerate().take(PVR_BACKEND_MAX_DS) {
        if !s.mem.impl_.is_null() && s.id == id {
            if s.w == w && s.h == h && s.samples == samples {
                s.used = now;
                return Some(i);
            }
            /* resized under the same id: the old buffer goes back */
            held_free(&mut s.mem);
            *s = DsBuf::ZERO;
            free_slot = Some(i);
            break;
        }
        if s.mem.impl_.is_null() && free_slot.is_none() {
            free_slot = Some(i);
        }
    }
    /* Every slot taken is not reached from draw_one: `ds_make_room` made
     * room before the frame began, or refused the draw. No buffer is given
     * up here. */
    let slot = match (free_slot, bytes) {
        (Some(i), Some(bytes))
            if osal::gpu_alloc_now(HEAP_GENERAL_BASE, bytes, OSAL_MEM_DATA, &mut b.ds[i].mem) == 0 =>
        {
            i
        }
        _ => {
            if !b.warned_ds {
                glog!(
                    "pvr_backend: no depth/stencil buffer for target {}/{}/{} ({}x{}): a draw or clear that uses it is refused",
                    id.kind,
                    id.id,
                    id.gen,
                    w,
                    h
                );
                b.warned_ds = true;
            }
            return None;
        }
    };
    let s = &mut b.ds[slot];
    s.id = id;
    s.w = w;
    s.h = h;
    s.samples = samples;
    s.valid = false;
    s.used = now;
    ds_note_peak(b);
    Some(slot)
}

/// After an allocation: the buffers held now, against the peaks.
fn ds_note_peak(b: &mut Backend) {
    let held = b.ds.iter().filter(|s| !s.mem.impl_.is_null());
    let (n, bytes) = held.fold((0u32, 0usize), |(n, bytes), s| (n + 1, bytes.saturating_add(s.mem.size)));
    b.ds_slots_peak = b.ds_slots_peak.max(n);
    b.ds_bytes_peak = b.ds_bytes_peak.max(bytes);
}

/// The depth/stencil line a run ends with: the most buffers held at once of
/// PVR_BACKEND_MAX_DS, the most bytes they held at once, the buffers given
/// up to make room for another target's, and the draws
/// refused (slots full: every buffer held contents GL keeps; no buffer: one
/// could not be allocated, or its contents were lost that way). A backend
/// that never allocated a buffer says so instead of a peak of 0, which
/// would read like headroom that was measured.
fn ds_report(b: &Backend, out: &mut impl core::fmt::Write) -> core::fmt::Result {
    if b.ds_slots_peak == 0 {
        out.write_str("ds slots: none allocated")?;
    } else {
        write!(out, "ds slots peak {}/{}, ds bytes peak {}", b.ds_slots_peak, PVR_BACKEND_MAX_DS, b.ds_bytes_peak)?;
    }
    write!(
        out,
        ", ds given up {}, ds refused {} (slots full {}, no buffer {}), depth sampled from the buffer {} (refused {})",
        b.ds_given_up,
        b.ds_full_refused.wrapping_add(b.ds_refused),
        b.ds_full_refused,
        b.ds_refused,
        b.depth_direct,
        b.depth_refused
    )
}

/// The depth/stencil buffers draw `d` wants for its frame (`frame_ds`,
/// `frame_s`), allocated on first use, sized by the target: the ISP stores
/// the whole render extent, and a depth attachment smaller than the colour
/// (ES 3.0 ds_w/ds_h) must not be written past its end. A buffer that could
/// not be allocated is `NoMemory`, and its attachment's contents are marked
/// lost ([`ds_refuse_lost`]).
fn ds_resolve(b: &mut Backend, d: &GlesDraw) -> (DsStore, DsStore) {
    if !d.ds_persist {
        return (DsStore::NoAttachment, DsStore::NoAttachment);
    }
    let samples = frame_samples(d.samples);
    let (depth_key, stencil_key) = zs_keys(d, split_zs_on());
    let Some(z) = ds_get(b, depth_key, d.target_w, d.target_h, samples) else {
        ds_lost_mark(b, depth_key);
        /* a separate stencil is loaded and stored only beside a depth buffer:
         * this frame cannot keep it either (its own buffer keeps what it
         * holds, so it is not marked lost) */
        let s = if stencil_key.is_some() { DsStore::NoMemory } else { DsStore::NoAttachment };
        return (DsStore::NoMemory, s);
    };
    let s = match stencil_key {
        None => DsStore::NoAttachment,
        Some(k) => match ds_get(b, k, d.target_w, d.target_h, samples) {
            Some(i) => DsStore::Buf(i as u32),
            None => {
                ds_lost_mark(b, k);
                DsStore::NoMemory
            }
        },
    };
    (DsStore::Buf(z as u32), s)
}

/// The halves (depth, stencil) of `key` whose contents are lost.
fn ds_lost_find(b: &Backend, key: DsKey) -> (bool, bool) {
    b.ds_lost[..b.nds_lost].iter().find(|l| l.key == key).map_or((false, false), |l| (l.z, l.s))
}

/// Remember that `key`'s buffer could not be allocated: what it held (both
/// halves of a packed buffer, one of a split one) is gone.
fn ds_lost_mark(b: &mut Backend, key: DsKey) {
    let (z, s) = match key.kind {
        DS_DEPTH => (true, false),
        DS_STENCIL => (false, true),
        _ => (true, true),
    };
    let n = b.nds_lost;
    if let Some(l) = b.ds_lost[..n].iter_mut().find(|l| l.key == key) {
        (l.z, l.s) = (l.z || z, l.s || s);
        return;
    }
    if n == DS_LOST_MAX {
        let old = b.ds_lost[0].key;
        glog_once!(
            "yakogl/pvr: {} depth/stencil attachments lost at once: target {}/{}/{} is forgotten, and a draw that tests \
             it is no longer refused",
            DS_LOST_MAX,
            old.kind,
            old.id,
            old.gen
        );
        b.ds_lost.copy_within(1.., 0);
        b.nds_lost -= 1;
    }
    b.ds_lost[b.nds_lost] = DsLost { key, z, s };
    b.nds_lost += 1;
}

/// A clear covered halves `z` / `s` of `key`: they hold defined values again.
fn ds_lost_lift(b: &mut Backend, key: DsKey, z: bool, s: bool) {
    let n = b.nds_lost;
    let Some(i) = b.ds_lost[..n].iter().position(|l| l.key == key) else {
        return;
    };
    let l = &mut b.ds_lost[i];
    (l.z, l.s) = (l.z && !z, l.s && !s);
    if !l.z && !l.s {
        b.ds_lost.copy_within(i + 1..n, i);
        b.ds_lost[n - 1] = DsLost::ZERO;
        b.nds_lost -= 1;
    }
}

/// What a frame can do with one half (depth or stencil) of its target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ZsHalf {
    /// It has a buffer holding what the application put there, or the
    /// target has no such attachment.
    Kept,
    /// It has a buffer, but what the attachment held was lost with an
    /// earlier failed allocation and no clear has covered it since.
    Lost,
    /// This frame has no buffer for it.
    NoMemory,
}

/// The (depth, stencil) halves of draw `d`'s target, in a frame whose
/// buffers are `zs`.
fn zs_halves(b: &Backend, d: &GlesDraw, (ds, s): (DsStore, DsStore)) -> (ZsHalf, ZsHalf) {
    if !d.ds_persist {
        return (ZsHalf::Kept, ZsHalf::Kept);
    }
    let half = |store: DsStore, lost: bool| match store {
        DsStore::NoMemory => ZsHalf::NoMemory,
        _ if lost => ZsHalf::Lost,
        _ => ZsHalf::Kept,
    };
    let (depth_key, stencil_key) = zs_keys(d, split_zs_on());
    let (z_lost, s_lost) = ds_lost_find(b, depth_key);
    let z = half(ds, z_lost);
    let st = match stencil_key {
        /* a separate stencil object */
        Some(k) => half(s, ds_lost_find(b, k).1),
        /* the packed buffer's stencil byte */
        None if depth_key.kind == DS_PACKED => half(ds, s_lost),
        /* a split depth with no stencil attachment: no stencil to keep */
        None => ZsHalf::Kept,
    };
    (z, st)
}

/// Which halves (depth, stencil) the clear in `d` writes everywhere: no
/// scissor box and, for the stencil, every bit.
fn clear_covers(d: &GlesDraw) -> (bool, bool) {
    let whole = !(d.clear_quad && d.scissor);
    let z = d.do_clear_depth && whole;
    let s = d.do_clear_stencil && whole && (!d.clear_quad || d.clear_stencil_write_mask == 0xff);
    (z, s)
}

/// Refuse draw `d` (-ENOMEM, the contract's "does not fit" row) when it uses
/// a depth or stencil the backend cannot keep, in a frame whose buffers are
/// `zs`.
///
/// The rule, per half (depth, stencil) of an attachment: once its buffer
/// could not be allocated, every draw that tests that half is refused --
/// and every clear of it while there is still no buffer -- until a clear
/// with no scissor box and (for stencil) every bit writes the whole half.
///
/// A draw that neither tests nor clears depth or stencil goes ahead: ES 2.0
/// 4.1.5/4.1.6 let nothing else read them, and this rule covers whoever
/// reads them later.
fn ds_refuse_lost(b: &mut Backend, d: &GlesDraw, zs: (DsStore, DsStore)) -> i32 {
    let (z, s) = zs_halves(b, d, zs);
    let (covers_z, covers_s) = clear_covers(d);
    /* a clear-only draw carries the GL state, but draws no geometry */
    let (tests_z, tests_s) = (d.index_count != 0 && d.depth_test, d.index_count != 0 && d.stencil);
    let why = if z == ZsHalf::NoMemory && (tests_z || d.do_clear_depth) {
        "it tests or clears depth, and no buffer can keep it"
    } else if s == ZsHalf::NoMemory && (tests_s || d.do_clear_stencil) {
        "it tests or clears stencil, and no buffer can keep it"
    } else if z == ZsHalf::Lost && tests_z && !covers_z {
        "it tests depth that was lost with its buffer, and no clear has covered it since"
    } else if s == ZsHalf::Lost && tests_s && !covers_s {
        "it tests stencil that was lost with its buffer, and no clear has covered it since"
    } else {
        return 0;
    };
    b.ds_refused = b.ds_refused.wrapping_add(1);
    if !b.ds_refused_logged {
        b.ds_refused_logged = true;
        glog!(
            "yakogl/pvr: draw refused: no depth/stencil buffer for a {}x{} target; {} ({} refused so far)",
            d.target_w,
            d.target_h,
            why,
            b.ds_refused
        );
    }
    -ENOMEM
}

/// After draw `d` went into the frame (buffers `zs`): the halves its clear
/// covers hold defined values again.
fn ds_lift_cleared(b: &mut Backend, d: &GlesDraw, (ds, s): (DsStore, DsStore)) {
    let (covers_z, covers_s) = clear_covers(d);
    if !d.ds_persist || !(covers_z || covers_s) || b.nds_lost == 0 {
        return;
    }
    let (depth_key, stencil_key) = zs_keys(d, split_zs_on());
    if ds.buf().is_some() {
        ds_lost_lift(b, depth_key, covers_z, covers_s && stencil_key.is_none());
    }
    if let (Some(k), Some(_)) = (stencil_key, s.buf()) {
        ds_lost_lift(b, k, false, covers_s);
    }
}

/// Write the depth texels draw `d` carries (`GlesDraw::depth_texels`: the
/// CPU wrote its depth texture since this buffer matched it) into the depth
/// buffer of the frame `d` opens, `zs`, before the frame begins: the frame
/// then loads them (ZLS load, as after a stored kick) and the draw tests
/// against them.
///
/// The layout is the one `pvr_backend_depth_resolve` reads, written the
/// other way: packed D24S8 words, depth in bits 23..0
/// ([`ds_retention::depth_unorm24`], the exact reverse of the resolve's
/// [`ds_retention::unorm24_depth`]), row-linear at the ZLS-tile-aligned
/// width, row 0 at GL's y 0. The stencil byte (bits 31..24) is kept where
/// a kick stored the buffer (`valid`); a buffer never stored takes the
/// stencil a new frame would have initialised it to (its parked clear
/// value, else 0) and depth 1.0 outside the texels, as the frame's own
/// initialisation would have written. The buffer then counts as stored,
/// its depth plane as contents GL keeps, and a depth lost with an earlier
/// failed allocation as defined again.
///
/// 0 also when the frame has no buffer for its depth (`ds_refuse_lost`
/// refuses the draw then). `-ENOTSUP`, named once in the log, for a
/// multisampled buffer or one with no CPU view: a depth texture is a
/// single-sampled attachment and every buffer here is CPU-mapped, so
/// neither is expected, and the draw is refused rather than tested against
/// depth the texels no longer hold.
fn ds_seed_depth(b: &mut Backend, d: &GlesDraw, (ds, _): (DsStore, DsStore)) -> i32 {
    // SAFETY: the GL core's contract for the draw it hands over.
    let Some(t) = (unsafe { ds_retention::DepthTexels::of(d) }) else { return 0 };
    let Some(i) = ds.buf() else { return 0 };
    let (depth_key, _) = zs_keys(d, split_zs_on());
    let restore_s = b.ds_restore[STENCIL].cleared_value().unwrap_or(0);
    let s = &mut b.ds[i];
    let aw = s.w.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let rows = s.h.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    if s.samples > 1 || s.mem.cpu.is_null() || aw.saturating_mul(rows).saturating_mul(4) > s.mem.size {
        glog_once!(
            "yakogl/pvr: draw refused: the depth the CPU wrote into object 0x{:x} cannot go into its depth buffer \
             ({} samples, {} CPU view)",
            d.depth_id,
            s.samples,
            if s.mem.cpu.is_null() { "no" } else { "a" }
        );
        return -util::ENOTSUP;
    }
    // SAFETY: a live, CPU-mapped allocation of at least aw * rows words
    // (checked above); no kick uses it (the GL core waited for every kick
    // that used the plane, and the frame this draw opens is not begun).
    let words = unsafe {
        osal::cache_invd(s.mem.cpu, aw * rows * 4);
        core::slice::from_raw_parts_mut(s.mem.cpu as *mut u32, aw * rows)
    };
    let (sw, sh, stored) = (s.w as usize, s.h as usize, s.valid);
    for (y, row) in words.chunks_exact_mut(aw).take(sh).enumerate() {
        for (x, w) in row.iter_mut().take(sw).enumerate() {
            let stencil = if stored { *w & 0xff00_0000 } else { restore_s << 24 };
            let inside = (x as u32) < t.w && (y as u32) < t.h;
            let depth = if inside {
                t.unorm24(x as u32, y as u32)
            } else if stored {
                *w & 0xff_ffff
            } else {
                0xff_ffff
            };
            *w = stencil | depth;
        }
    }
    // SAFETY: the words just written, inside the allocation.
    unsafe { osal::cache_flush(s.mem.cpu, aw * rows * 4) };
    s.valid = true;
    (s.planes[DEPTH], s.owners[DEPTH]) = (Plane::LIVE, d.depth_id);
    /* not initialised to a parked clear value: it holds the texels */
    b.ds_restore[DEPTH] = Plane::UNDEFINED;
    ds_lost_lift(b, depth_key, true, false);
    0
}

/// Before the frame `d` opens begins: the planes a blit wrote into its depth
/// or stencil object while no buffer held it (`ds_stage`, from
/// [`pvr_backend_ds_write`]) go into the buffer the frame got, `zs`, which
/// then loads them as it would a stored kick's.
///
/// The words are the layout [`pvr_backend_ds_write`] writes. A plane not
/// staged keeps what the buffer holds when a kick stored it (`valid`), else
/// what a new frame would initialise it to (its parked clear value, else
/// depth 1.0 and stencil 0). The buffer then counts as stored, and the
/// staged planes as contents GL keeps, owned by their object.
///
/// A staged plane the buffer cannot take is dropped, named once in the log:
/// a stencil kept apart ([`split_zs_on`], the ISP's separate-stencil layout,
/// which `ds_write` does not write either), a multisampled buffer (a blit's
/// destination is single-sampled), or a buffer with no CPU view. So is one
/// when the frame has no buffer at all (`ds_refuse_lost` then refuses a draw
/// that tests it).
fn ds_seed_staged(b: &mut Backend, d: &GlesDraw, (ds, _): (DsStore, DsStore)) {
    let (depth_key, stencil_key) = zs_keys(d, split_zs_on());
    if stencil_key.is_some() && b.ds_stage.has(d.stencil_id, STENCIL) {
        glog_once!(
            "yakogl/pvr: the stencil a blit wrote into object 0x{:x} is lost: its buffer is kept apart",
            d.stencil_id
        );
    }
    /* the object of each plane the frame's buffer keeps, if it has one staged */
    let ids = match ds.buf() {
        Some(i) => {
            let kept = b.ds[i].kept_planes();
            let on = [d.depth_id, if stencil_key.is_some() { 0 } else { d.stencil_id }];
            [DEPTH, STENCIL].map(|pl| if kept.contains(&pl) && b.ds_stage.has(on[pl], pl) { on[pl] } else { 0 })
        }
        None => [0; 2],
    };
    if let (Some(i), true) = (ds.buf(), ids != [0; 2]) {
        ds_seed_staged_into(b, i, ids);
        ds_lost_lift(b, depth_key, ids[DEPTH] != 0, ids[STENCIL] != 0);
    }
    /* what the buffer did not take is dropped: the objects' planes are its
     * now (or lost, said above) */
    for id in [d.depth_id, d.stencil_id] {
        b.ds_stage.forget(id);
    }
}

/// [`ds_seed_staged`]'s copy: plane `pl` of `ids[pl]` (0: none) into buffer
/// `i`. A buffer that takes no CPU write loses them, said once.
fn ds_seed_staged_into(b: &mut Backend, i: usize, ids: [u32; 2]) {
    let s = &b.ds[i];
    let aw = s.w.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let rows = s.h.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    if s.samples > 1 || s.mem.cpu.is_null() || aw.saturating_mul(rows).saturating_mul(4) > s.mem.size {
        glog_once!(
            "yakogl/pvr: the depth/stencil a blit wrote into object 0x{:x} is lost: its buffer takes no CPU \
             write ({} samples)",
            ids[DEPTH] | ids[STENCIL],
            s.samples
        );
        return;
    }
    let (cpu, valid, sw, sh) = (s.mem.cpu, s.valid, s.w, s.h);
    // SAFETY: a live, CPU-mapped allocation of at least aw * rows words
    // (checked above); no kick uses it (the GL core waited for every kick
    // that used the object before its blit, and the frame this draw opens
    // is not begun).
    let words = unsafe {
        osal::cache_invd(cpu, aw * rows * 4);
        core::slice::from_raw_parts_mut(cpu as *mut u32, aw * rows)
    };
    if !valid {
        let depth = b.ds_restore[DEPTH].cleared_value().map_or(1.0, f32::from_bits);
        let stencil = b.ds_restore[STENCIL].cleared_value().unwrap_or(0) & 0xff;
        words.fill(ds_retention::depth_unorm24(depth) | stencil << 24);
    }
    for (pl, &id) in ids.iter().enumerate() {
        /* one object on both points: both planes in one go */
        if id == 0 || (pl == STENCIL && ids[DEPTH] == id) {
            continue;
        }
        let Some(mut st) = b.ds_stage.take(id) else { continue };
        st.planes = [DEPTH, STENCIL].map(|q| st.planes[q] && ids[q] == id);
        super::ds_stage::seed(&st, words, aw, sw, sh);
        super::ds_stage::release(&mut st);
    }
    // SAFETY: the words just written, inside the allocation.
    unsafe { osal::cache_flush(cpu, aw * rows * 4) };
    let s = &mut b.ds[i];
    s.valid = true;
    for (pl, &id) in ids.iter().enumerate() {
        if id != 0 {
            (s.planes[pl], s.owners[pl]) = (Plane::LIVE, id);
            /* not initialised to a parked clear value: it holds the blit's */
            b.ds_restore[pl] = Plane::UNDEFINED;
        }
    }
}

/// The packed D24S8 words of buffer `s` the resolves read, and where pixel
/// (x, y)'s first sample is among them: `(words, at)` with `at(x, y)` the
/// word index. One sample a pixel: row-linear at the ZLS-tile-aligned width
/// `aw`. Four samples: the buffer [`ds_bytes`] sizes (4 words a pixel), the
/// four samples of a pixel side by side, pixels row-linear at `aw`: sample
/// k of pixel (x, y) is word `(y * aw + x) * 4 + k`, and the resolves read
/// k = 0. That is the layout the BXS-4-64 stores (AM62P probe of a 4x
/// D24S8 renderbuffer, plan #337 item probe-msaa-ds, measured on the board:
/// a full-buffer dump of a depth plane drawn per pixel), not the 2-by-2
/// scaled image of Mesa `rogue_get_isp_scale_xy_from_samples` the model
/// took before. Two samples (stored as four by the GL core, so not reached
/// from GL) keep the 1-by-2 model, BOARD-UNVERIFIED. ES 3.0 4.3.3 leaves
/// which sample a depth or stencil resolve takes to the implementation
/// (note docs/notes/es3-msaa-renderbuffers.md (b)8). `None` when the buffer
/// is smaller than that layout.
fn ds_sample0(s: &DsBuf) -> Option<DsSample0> {
    let aw = s.w.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let (row, sx, sy) = match s.samples {
        4 => (aw * 4, 4usize, 1usize),
        2 => (aw, 1, 2),
        _ => (aw, 1, 1),
    };
    let bytes = ds_bytes(s.w, s.h, s.samples)?;
    (bytes <= s.mem.size).then_some(DsSample0 { n: bytes / 4, row, sx, sy })
}

/// Where [`ds_sample0`] finds each pixel's first sample: pixel (x, y) is
/// word `y * sy * row + x * sx` of the buffer's `n` words (the `words`,
/// `stride`, `sx`, `sy` of [`ds_retention::d24s8_depth_rows`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DsSample0 {
    /// Words of the layout, all inside the allocation.
    n: usize,
    /// Words a pixel row: the aligned width, times 4 at 4x (4 words a pixel).
    row: usize,
    /// Word step a pixel along a row: 4 at 4x (its samples), else 1.
    sx: usize,
    /// Source rows a pixel row: 2 at 2x, else 1.
    sy: usize,
}

/// `h` rows of `pitch` elements at `dst`, less the last row's padding, as a
/// slice (empty when `h` or the last row's `w` is 0).
///
/// # Safety
/// `dst` holds `h` rows of `pitch` elements, `w <= pitch`, writable and
/// aliased by nothing else while the slice lives.
unsafe fn ds_dst_rows<'a, T>(dst: *mut T, w: u32, h: u32, pitch: u32) -> &'a mut [T] {
    let len = match h {
        0 => 0,
        _ => (h as usize - 1) * pitch as usize + w as usize,
    };
    // SAFETY: the caller's contract; `len` ends at the last row's `w`-th
    // element, inside the rows.
    unsafe { core::slice::from_raw_parts_mut(dst, len) }
}

/// Bytes of the packed D24S8 buffer of a w x h target (whole ZLS tiles, per
/// sample), or `None` when that does not fit a usize.
fn ds_bytes(w: u32, h: u32, samples: u32) -> Option<usize> {
    let aw = (w.div_ceil(ZLS_TILE) as usize).checked_mul(ZLS_TILE as usize * if samples == 4 { 2 } else { 1 })?;
    let ah = (h.div_ceil(ZLS_TILE) as usize).checked_mul(ZLS_TILE as usize * if samples >= 2 { 2 } else { 1 })?;

    aw.checked_mul(ah)?.checked_mul(4)
}

/// The samples of a multisampled target across a split.
///
/// A 4x frame resolves its samples on its end-of-tile store (PBE REG_WORD0
/// `downscale`, pbestate.xml:255), so a frame the back end split into two
/// kicks (a full arena, the draw cap, a glFinish or glReadPixels before more
/// drawing) handed the next kick one colour per pixel, and that kick's
/// load quad wrote it to every sample: a sample the later draws left
/// uncovered held the average, not its own colour (#1289,
/// pvr-msaa-split; dEQP's multisample.constancy_* before `a4f64950`).
///
/// Now a multisampled kick that may not be the frame's last (no swap) emits
/// each tile twice: resolved into the target as before, and unresolved
/// (`downscale` off) into this store, the TPU's multisampled image of the
/// target -- TEXSTATE_IMAGE_WORD0 `smpcnt` (texstate.xml:273, two bits:
/// log2 of the samples) over the target's own width, height and stride,
/// `samples` times the single-sampled bytes. The next kick's load quad
/// binds the store as that image in place of the target and runs at the
/// full sample rate ([`fs_sample_rate`]), so each instance reads and writes
/// its own sample. A kick that stores no samples (a swap's, a 1x frame's)
/// into the store's target leaves it stale (`valid` false), and the next
/// frame reloads the resolved colour as before.
///
/// ES 3.0's 4x framebuffer objects (`msaa-fbo`) make several multisampled
/// targets: an application drawing by turns into two 4x framebuffers, or a
/// 4x framebuffer and the 4x window, splits each target's frame at every
/// switch. So there is a store per target, up to [`MS_STORES`] of them
/// ([`MsStores`]), each keyed by its target (colour address, extent, row
/// pitch, format, samples); a target beyond them takes the store of the
/// one stored least recently, whose next frame then reloads its resolved
/// colour (as when there is no room for a store at all).
///
/// Unmeasured on the board (#1289): that
/// the PBE's unresolved layout is the TPU's `smpcnt` layout over the same
/// stride, and that a per-sample fetch of it reads the running instance's
/// sample.
#[derive(Clone, Copy)]
struct MsStore {
    mem: OsalGpuMem,
    /// [`MsStores::clock`] when a kick last stored the target's samples
    /// here: the slot of the least of them is the one a new target takes.
    used: u32,
    /// The target the store holds the samples of: its colour address,
    /// extent, row pitch, format and sample count.
    target_gpu: u64,
    w: u32,
    h: u32,
    pitch: u32,
    format: u8,
    samples: u32,
    /// A submitted kick stored every sample of that target here, and no
    /// later kick wrote the target without them.
    valid: bool,
}

/// Bytes of the sample store of an `h`-row target of `format` whose rows
/// are `pitch` pixels apart, at `samples` a pixel: the TPU's multisampled
/// image, `samples` single-sampled images' worth. `None` when that does not
/// fit a usize.
fn ms_bytes(h: u32, pitch: u32, format: u8, samples: u32) -> Option<usize> {
    (pitch as usize)
        .checked_mul(h as usize)?
        .checked_mul(gles_surf_bytes_per_pixel(format) as usize)?
        .checked_mul(samples as usize)
}

/// Sample stores at most: the multisampled targets whose samples are kept
/// across kicks at once ([`MsStores`]). Four, as an application's (or
/// dEQP's) alternation between a few 4x targets and the 4x window needs,
/// without holding a 4x image's memory for every 4x renderbuffer drawn.
const MS_STORES: usize = 4;

/// The sample stores ([`MsStore`]), one a multisampled target, at most
/// [`MS_STORES`], the least recently stored one taken for a new target.
#[derive(Clone, Copy)]
struct MsStores {
    slot: [MsStore; MS_STORES],
    /// Counts the kicks that stored samples: [`MsStore::used`].
    clock: u32,
}

/// The sample store for the open frame's target, allocated or resized: its
/// slot, or `None` (once named in the log) when the pool has no room for
/// it, and the frame then stores its resolved colour only, as before.
///
/// The target's own slot when it has one (same key, or the same address
/// with another extent, format or count: the renderbuffer specified again);
/// else an empty slot or one that holds nothing any more (a swapped window
/// buffer's), the least recently stored first; else the slot stored least
/// recently, whose target loses its samples (its next frame reloads the
/// resolved colour). A slot
/// taken for another key holds nothing until this frame's kick settles.
fn ms_store_ready(b: &mut Backend) -> Option<usize> {
    let t = MsStoreTarget {
        gpu: b.target_gpu,
        w: b.target_w,
        h: b.target_h,
        pitch: b.target_pitch,
        format: b.target_format,
        samples: b.samples,
    };
    let bytes = ms_bytes(t.h, t.pitch, t.format, t.samples)?;
    let ms = &mut b.ms;
    let i = ms
        .slot
        .iter()
        .position(|s| s.keyed(&t))
        .or_else(|| ms.slot.iter().position(|s| s.target_gpu == t.gpu))
        .unwrap_or_else(|| (0..MS_STORES).min_by_key(|&i| (ms.slot[i].valid, ms.slot[i].used)).unwrap_or(0));
    let s = &mut ms.slot[i];
    if !s.keyed(&t) {
        /* another target's (or none's): it holds nothing for this one, and
         * the target it held loses its samples */
        s.valid = false;
        (s.target_gpu, s.w, s.h, s.pitch, s.format, s.samples) = (t.gpu, t.w, t.h, t.pitch, t.format, t.samples);
    }
    if !s.mem.impl_.is_null() && s.mem.size >= bytes {
        return Some(i);
    }
    /* too small for this target: the old store goes back (the OSAL holds it
     * until the kicks that may still read it have completed) */
    held_free(&mut s.mem);
    *s = MsStore::ZERO;
    if osal::gpu_alloc_now(HEAP_GENERAL_BASE, bytes, OSAL_MEM_DATA, &mut s.mem) != 0 {
        s.mem = OsalGpuMem::ZERO;
        glog_once!(
            "pvr_backend: no sample store for the {}x{} {}x target ({} bytes): a split frame reloads its resolved colour",
            t.w,
            t.h,
            t.samples,
            bytes
        );
        return None;
    }
    Some(i)
}

impl MsStores {
    const ZERO: MsStores = MsStores { slot: [MsStore::ZERO; MS_STORES], clock: 0 };

    /// The slot holding every sample of the target draw `d` renders into,
    /// as the frame `d` opens would render it.
    fn holding(&self, d: &GlesDraw) -> Option<usize> {
        self.slot.iter().position(|s| s.holds(d))
    }

    /// The store whose memory is at `gpu`: a draw binding that address reads
    /// a target's samples. Nothing else binds a store's address.
    fn at(&self, gpu: u64) -> Option<&MsStore> {
        self.slot.iter().find(|s| !s.mem.impl_.is_null() && s.mem.gpu == gpu)
    }

    /// After a kick into target `t` was submitted: it stored every sample
    /// in slot `stored` (from [`ms_store_ready`]), or it wrote the target
    /// without them, and no slot holds that target's samples any more. The
    /// other targets' slots stay as they are.
    fn settle(&mut self, t: MsStoreTarget, stored: Option<usize>) {
        match stored {
            Some(i) => {
                self.clock = self.clock.wrapping_add(1);
                let s = &mut self.slot[i];
                (s.target_gpu, s.w, s.h, s.pitch) = (t.gpu, t.w, t.h, t.pitch);
                (s.format, s.samples, s.valid, s.used) = (t.format, t.samples, true, self.clock);
            }
            None => {
                for s in self.slot.iter_mut().filter(|s| s.target_gpu == t.gpu) {
                    s.valid = false;
                }
            }
        }
    }

    /// The storage `[base_gpu, end)` is going back to the pool: the slots
    /// of a target there hold nothing more. Their memory goes back too (the
    /// OSAL holds it until the kicks that may still read it have completed),
    /// except while `open` (the open frame's target, whose recorded load
    /// may bind it) is in the range: that slot only stops counting, and its
    /// memory is the next target's.
    fn release(&mut self, base_gpu: u64, end: u64, open: Option<u64>) {
        let inside = |g: u64| (base_gpu..end).contains(&g);
        for s in self.slot.iter_mut().filter(|s| s.target_gpu != 0 && inside(s.target_gpu)) {
            if open.is_some_and(inside) {
                s.valid = false;
            } else {
                held_free(&mut s.mem);
                *s = MsStore::ZERO;
            }
        }
    }
}

impl MsStore {
    const ZERO: MsStore = MsStore {
        mem: OsalGpuMem::ZERO,
        used: 0,
        target_gpu: 0,
        w: 0,
        h: 0,
        pitch: 0,
        format: 0,
        samples: 0,
        valid: false,
    };

    /// Is the store keyed by target `t` (whatever it holds)?
    fn keyed(&self, t: &MsStoreTarget) -> bool {
        self.target_gpu == t.gpu
            && (self.w, self.h, self.pitch) == (t.w, t.h, t.pitch)
            && (self.format, self.samples) == (t.format, t.samples)
    }

    /// Does the store hold every sample of the target draw `d` renders
    /// into, as the frame `d` opens would render it?
    fn holds(&self, d: &GlesDraw) -> bool {
        self.valid
            && !self.mem.impl_.is_null()
            && self.target_gpu == d.target_gpu
            && (self.w, self.h, self.pitch) == (d.target_w, d.target_h, crate::backend::draw_pitch(d))
            && self.format == d.target_format
            && self.samples == frame_samples(d.samples)
    }
}

/// The open frame's target, as [`MsStores::settle`] records it.
struct MsStoreTarget {
    gpu: u64,
    w: u32,
    h: u32,
    pitch: u32,
    format: u8,
    samples: u32,
}

/// Is draw `d` the frame's load quad reading the sample store? Nothing else
/// binds the store's address. Such a draw runs at the full sample rate,
/// whatever its program.
fn loads_samples(b: &Backend, d: &GlesDraw) -> bool {
    d.num_textures == 1 && b.ms.at(d.textures[0].base_gpu).is_some()
}

/// Mark descriptor `w`'s image as one of `samples` samples a texel:
/// TEXSTATE_IMAGE_WORD0 `smpcnt` (texstate.xml:273, bits 62..63) is log2 of
/// the count, which its two bits fit up to 8x.
fn tex_desc_set_samples(w: &mut [u32], samples: u32) {
    let s = csb_pack!(
        ROGUE_TEXSTATE_IMAGE_WORD0_pack,
        2,
        csb::ROGUE_TEXSTATE_IMAGE_WORD0 { smpcnt: samples.max(1).ilog2(), ..Default::default() }
    );
    w[0] |= s[0];
    w[1] |= s[1];
}

/// Before a draw opens a frame: every depth/stencil buffer the frame needs
/// ([`zs_keys`]) has a slot, or gets one from a buffer that holds nothing GL
/// keeps -- no live plane ([`Plane`]), not in the open frame. A buffer whose
/// planes hold a clear value is let go only when they fit `ds_parked`, and a
/// key that comes back takes its planes from there (`ds_restore`). With
/// every slot holding contents the draw is refused: `-ENOMEM` and one named
/// line (src/core/ds_retention.rs). It used to give up the oldest buffer and draw
/// on, so another framebuffer's depth was lost with no error.
fn ds_make_room(b: &mut Backend, d: &GlesDraw) -> i32 {
    b.ds_restore = [Plane::UNDEFINED; 2];
    if !d.ds_persist {
        return 0;
    }
    let (depth_key, stencil_key) = zs_keys(d, split_zs_on());
    let want = [Some(depth_key), stencil_key];
    let held = |b: &Backend, k: DsKey| b.ds.iter().any(|s| !s.mem.impl_.is_null() && s.id == k);
    let missing: usize = want.iter().flatten().filter(|&&k| !held(b, k)).count();
    let mut free = b.ds.iter().filter(|s| s.mem.impl_.is_null()).count();
    while free < missing {
        let open = |i: usize| {
            (b.frame_open && (b.frame_ds.buf() == Some(i) || b.frame_s.buf() == Some(i))) || b.parked_holds_ds(i)
        };
        let can_go = |i: usize| {
            let s = &b.ds[i];
            let cleared = s.planes.iter().any(|p| p.cleared_value().is_some());
            !s.mem.impl_.is_null()
                && !open(i)
                && !want.contains(&Some(s.id))
                && !s.holds_contents()
                && (!cleared || b.ds_parked.has_room())
        };
        /* the least recently used of the buffers that may go */
        let now = b.ds_clock;
        let Some(i) = (0..PVR_BACKEND_MAX_DS).filter(|&i| can_go(i)).max_by_key(|&i| now.wrapping_sub(b.ds[i].used))
        else {
            let id = if d.depth_id != 0 && !held(b, depth_key) { d.depth_id } else { d.stencil_id };
            b.ds_full_refused = b.ds_full_refused.wrapping_add(1);
            return ds_retention::refuse("pvr", id, PVR_BACKEND_MAX_DS);
        };
        let s = b.ds[i];
        if s.planes.iter().any(|p| p.cleared_value().is_some()) {
            b.ds_parked.park(s.id, s.owners, s.planes);
        }
        held_free(&mut b.ds[i].mem);
        b.ds[i] = DsBuf::ZERO;
        b.ds_given_up = b.ds_given_up.wrapping_add(1);
        free += 1;
    }
    let new_keys = want.map(|k| k.filter(|&k| !held(b, k)));
    for k in new_keys.into_iter().flatten() {
        if let Some(planes) = b.ds_parked.take(k) {
            let kept = DsBuf { id: k, ..DsBuf::ZERO }.kept_planes();
            for &p in kept {
                b.ds_restore[p] = planes[p];
            }
        }
    }
    ds_retention::admitted();
    0
}

/// After the frame's kick: what its buffers hold for GL now (the frame's
/// whole clears, and its writes) and whose planes they are.
fn ds_settle(b: &mut Backend) {
    let [depth_id, _, stencil_id, _] = b.frame_zs;
    for slot in [b.frame_ds, b.frame_s] {
        let Some(i) = slot.buf() else { continue };
        let s = &mut b.ds[i];
        for &p in s.kept_planes() {
            s.planes[p] = s.planes[p].after(b.frame_clr[p].cleared_value(), b.frame_wrote[p]);
        }
        s.owners = match s.id.kind {
            DS_PACKED => [depth_id, stencil_id],
            DS_DEPTH => [depth_id, 0],
            _ => [0, stencil_id],
        };
    }
}

/// The GL core says the depth/stencil contents of object `id` are gone
/// (`YakoglBackend::attachment_gone`): its planes are undefined in every
/// buffer and in `ds_parked`, and a buffer left holding nothing is freed. A
/// packed buffer keeps the other object's plane: deleting a framebuffer's
/// stencil renderbuffer does not take its depth (ES 2.0 4.4.3). A frame
/// still drawing into it is submitted first, so its kick settles before the
/// planes are undefined and no memory is freed under a kick not yet made.
#[no_mangle]
pub extern "C" fn pvr_backend_attachment_gone(id: u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited || id == 0 {
        return;
    }
    p.b.ds_parked.forget(id);
    p.b.ds_stage.forget(id);
    let [parked_depth, _, parked_stencil, _] = p.b.parked.frame_zs;
    if p.b.parked.open && (parked_depth == id || parked_stencil == id) {
        let rc = flush_parked(p);
        if rc != 0 {
            glog_once!("pvr_backend: the parked frame drawing into object 0x{:x} did not submit ({})", id, rc);
        }
    }
    let [depth_id, _, stencil_id, _] = p.b.frame_zs;
    if p.b.frame_open && p.b.frame_ds.buf().is_some() && (depth_id == id || stencil_id == id) {
        let rc = flush(p);
        if rc != 0 {
            glog_once!("pvr_backend: the frame drawing into object 0x{:x} did not submit ({}) before it went", id, rc);
        }
    }
    for s in p.b.ds.iter_mut().filter(|s| !s.mem.impl_.is_null() && s.owners.contains(&id)) {
        for pl in [DEPTH, STENCIL] {
            if s.owners[pl] == id {
                (s.owners[pl], s.planes[pl]) = (0, Plane::UNDEFINED);
            }
        }
        if s.planes == [Plane::UNDEFINED; 2] {
            held_free(&mut s.mem);
            *s = DsBuf::ZERO;
        }
    }
}

/// The slot of the single-sampled buffer whose depth plane GL object `id`
/// (a depth texture's `GlesDraw::depth_id` form) owns and that holds depth a
/// submitted kick stored, at `w` x `h`: what a draw may sample in place of
/// the texels ([`pvr_depth_sampled`], [`depth_buffer_binding`]). A plane
/// that is a whole clear alone, or undefined, is not it (the CPU resolve
/// writes the clear value); nor is a buffer the frame being recorded still
/// draws into (the GL core submitted that kick before it asked, so this is
/// a check, not a path), nor one sized for another target.
fn depth_buffer_sampleable(b: &Backend, id: u32, w: u32, h: u32) -> Option<usize> {
    let i = ds_plane_buf(b, DEPTH, id)?;
    let s = &b.ds[i];
    let open = (b.frame_open && (b.frame_ds.buf() == Some(i) || b.frame_s.buf() == Some(i))) || b.parked_holds_ds(i);
    (s.valid && s.planes[DEPTH].is_live() && s.samples <= 1 && (s.w, s.h) == (w, h) && !open).then_some(i)
}

/// Will the next draw sample the depth GL object `id` (a depth texture's
/// `GlesDraw::depth_id` form, `w` x `h`) rendered from the buffer that
/// holds it, instead of the GL core's texels
/// (`crate::backend::samples_rendered_depth`)? True when the buffer owned
/// by `id` holds depth a submitted kick stored at that size
/// ([`depth_buffer_sampleable`]): the GL core then puts `id` into the
/// draw's binding (`GlesTextureBind::depth_id`) and resolves nothing, and
/// [`depth_buffer_binding`] points the draw's texture state at the buffer.
/// False: the GL core resolves on the CPU as before
/// ([`pvr_backend_depth_resolve`]).
///
/// A reading of the pool, nothing more: the GL core has submitted the kick
/// that rendered the depth first (`backend::flush`, as
/// `texture::resolve_depth` did before it read the buffer), so `valid` and
/// the plane say what that kick stored. No submit and no wait here: the GPU
/// runs kicks in order ([`flush`]), so the kick that samples the buffer
/// reads it after the one that stored it. The TPU converts the 24-bit
/// unorm the ISP stored, the bits [`pvr_backend_depth_resolve`] converts
/// on the CPU, so a draw reads the same depth either way, less the
/// resolve: on the AM62P that was the whole of glmark2 shadow's frame
/// (docs/notes/pvr-depth-sample.md).
pub fn pvr_depth_sampled(id: u32, w: u32, h: u32) -> bool {
    // SAFETY: single-threaded by contract; a read of the backend's state.
    let p = unsafe { PVR.get() };
    p.b.inited && id != 0 && depth_buffer_sampleable(&p.b, id, w, h).is_some()
}

/// May the GL core defer a depth texture's R32F storage
/// (`crate::backend::defers_depth_storage`)? Yes while initialised: a draw
/// that samples a rendered depth texture reads this backend's D24S8 buffer
/// ([`pvr_depth_sampled`]) and never the texels, so glmark2's shadow and
/// refract need no 7.68 MB R32F store for their 1600x1200 shadow map. A
/// draw that falls back to the texels, and every CPU read or write of them,
/// has the GL core allocate them first (`gl::texture::ensure_storage`).
pub fn pvr_defers_depth_storage() -> bool {
    // SAFETY: single-threaded by contract; a read of the backend's state.
    unsafe { PVR.get() }.b.inited
}

/// (draws that sampled a depth texture from its depth buffer, draws whose
/// binding named a buffer that was not there), the counts the exit line
/// prints ([`ds_report`]); for the host tests of the path
/// (tests/depth_resolve_pvr_backend.rs).
pub fn pvr_backend_depth_sample_stats() -> (u32, u32) {
    // SAFETY: single-threaded by contract; a read of the backend's state.
    let b = &unsafe { PVR.get() }.b;
    (b.depth_direct, b.depth_refused)
}

/// The binding a draw samples depth texture `t` through when the GL core
/// left its rendered depth in this backend's buffer (`t.depth_id`, set after
/// [`pvr_depth_sampled`] answered true): the buffer's words as an X8U24
/// STRIDE image ([`PVR_TEXFMT_DEPTH_BUFFER`], [`build_tex_desc`]) at the
/// ZLS-tile-aligned width the ISP stores rows at ([`pvr_backend_depth_resolve`]
/// reads the same layout), one level, the API extent, the texture's own
/// sampler state. `None` when the buffer is not there to sample (gone, or
/// holding other depth since): the texels are stale by the GL core's
/// agreement, so the caller binds the black texel and one line says so.
/// Between the answer and the draw nothing frees a buffer holding contents
/// ([`ds_make_room`] never takes one), so that is a check, not a path.
fn depth_buffer_binding(b: &mut Backend, t: &GlesTextureBind) -> Option<GlesTextureBind> {
    let Some(i) = depth_buffer_sampleable(b, t.depth_id, t.width, t.height) else {
        b.depth_refused = b.depth_refused.wrapping_add(1);
        glog_once!(
            "pvr_backend: the depth buffer a {}x{} depth texture was to be sampled from holds no stored depth of its \
             size: the draw samples black",
            t.width,
            t.height
        );
        return None;
    };
    let s = b.ds[i];
    let aw = s.w.div_ceil(ZLS_TILE) * ZLS_TILE;
    let rows = s.h.div_ceil(ZLS_TILE) * ZLS_TILE;
    b.depth_direct = b.depth_direct.wrapping_add(1);
    if b.depth_direct == 1 {
        glog!(
            "pvr_backend: a {}x{} depth texture is sampled from its depth buffer (X8U24, stride {}): no CPU resolve",
            t.width,
            t.height,
            aw
        );
    }
    Some(GlesTextureBind {
        format: PVR_TEXFMT_DEPTH_BUFFER,
        type_: GLES_TEXTYPE_2D,
        layers: 0,
        base_gpu: s.mem.gpu,
        stride_texels: aw,
        bytes: aw.wrapping_mul(rows).wrapping_mul(4),
        mip_filter: 0,
        mip_levels: 1,
        content_gen: 0,
        target_kick: 0,
        cpu: core::ptr::null(),
        ..*t
    })
}

/// Write the depth plane of GL object `id` (a depth texture) into `w` x `h`
/// floats at `dst`, `pitch` a row (`YakoglBackend::depth_resolve`).
///
/// The plane is in the buffer whose depth `id` owns (a packed D24S8 or the
/// object's own). Live: the words the ISP stored, which are packed D24S8
/// (ZLS_FORMAT 24BITINT, depth in bits 23..0) laid out LINEARLY at the
/// ZLS-tile-aligned width: ZLSCTL asks for no twiddling, and Mesa's
/// alignment transfer reads such a store as rows of `bufferRowLength` =
/// the aligned width (pvr_arch_cmd_buffer.c, the ds alignment transfer).
/// Confirmed on the AM62P (2026-10-01, gl_test 169: the rendered ramp read
/// back exactly). A multisampled buffer (a 4x renderbuffer's, the 4x
/// window's) gives one sample a pixel ([`ds_sample0`]). A plane that holds a
/// whole clear only (here or parked) is that value everywhere. 1 when it
/// holds nothing; -EBUSY when the frame being recorded still draws into it
/// (the GL core submits and waits for that kick first).
///
/// # Safety
/// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited || id == 0 || dst.is_null() || w > pitch {
        return 1;
    }
    let b = &p.b;
    if b.frame_open && b.frame_zs[0] == id {
        return -crate::util::EBUSY;
    }
    let fill = |v: f32| {
        // SAFETY: the caller's contract; the slice is dropped before return.
        ds_retention::fill_depth_rows(unsafe { ds_dst_rows(dst, w, h, pitch) }, w, h, pitch, v);
        0
    };
    let held =
        b.ds.iter().find(|s| !s.mem.impl_.is_null() && s.kept_planes().contains(&DEPTH) && s.owners[DEPTH] == id);
    let plane = held.map_or(Plane::UNDEFINED, |s| s.planes[DEPTH]);
    if let Some(v) = plane.cleared_value() {
        return fill(f32::from_bits(v));
    }
    let Some(s) = held.filter(|_| plane.is_live()) else {
        /* a clear value parked when its buffer went to another target */
        let parked = b.ds_parked.iter().find(|e| e.owners[DEPTH] == id).and_then(|e| e.planes[DEPTH].cleared_value());
        if let Some(v) = parked {
            return fill(f32::from_bits(v));
        }
        /* a plane a blit wrote before any frame drew into the object */
        // SAFETY: the caller's contract.
        return if unsafe { b.ds_stage.read(id, DEPTH, dst as *mut c_void, w, h, pitch) } { 0 } else { 1 };
    };
    if !s.valid || s.mem.cpu.is_null() {
        return 1;
    }
    /* a multisampled buffer reads one sample a pixel ([`ds_sample0`]) */
    let Some(l) = ds_sample0(s) else {
        return -crate::util::EINVAL;
    };
    // SAFETY: a live, CPU-mapped allocation of at least l.n words (checked
    // by ds_sample0), which no pending kick writes (the GL core waited).
    let words = unsafe {
        osal::cache_invd(s.mem.cpu, l.n * 4);
        core::slice::from_raw_parts(s.mem.cpu as *const u32, l.n)
    };
    /* the min(w, s.w) x min(h, s.h) corner, by rows; the rest stays */
    // SAFETY: the caller's contract; `dst` is not the buffer's memory.
    let rows = unsafe { ds_dst_rows(dst, w, h, pitch) };
    ds_retention::d24s8_depth_rows(words, l.row, l.sx, l.sy, s.w, s.h, rows, w, h, pitch);
    0
}

/// The slot of the buffer that holds plane `pl` of GL object `id`.
fn ds_plane_buf(b: &Backend, pl: usize, id: u32) -> Option<usize> {
    b.ds.iter().position(|s| !s.mem.impl_.is_null() && s.kept_planes().contains(&pl) && s.owners[pl] == id)
}

/// A whole clear that was parked for plane `pl` of object `id`.
fn ds_parked_clear(b: &Backend, pl: usize, id: u32) -> Option<u32> {
    b.ds_parked.iter().find(|e| e.owners[pl] == id).and_then(|e| e.planes[pl].cleared_value())
}

/// Read the stencil plane of GL object `id` into `w` x `h` bytes at `dst`,
/// `pitch` a row (`YakoglBackend::stencil_resolve`), as [`pvr_backend_depth_resolve`]
/// writes the depth: the stencil byte (bits 31..24) of each packed D24S8
/// word, in the same row-linear layout at the ZLS-tile-aligned width.
/// Packed buffers only: a stencil kept apart ([`split_zs_on`], a buffer of its
/// own) is stored in the ISP's separate-stencil layout, which is unread, so
/// it answers -ENOTSUP. A whole clear is its value everywhere, here and once
/// parked; 1 when nothing is held (the texels stay); -EBUSY when the open
/// frame draws into it.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` bytes, `w <= pitch`.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_stencil_resolve(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited || id == 0 || dst.is_null() || w > pitch {
        return 1;
    }
    let b = &p.b;
    if b.frame_open && b.frame_zs[STENCIL * 2] == id {
        return -crate::util::EBUSY;
    }
    let fill = |v: u32| {
        // SAFETY: the caller's contract; the slice is dropped before return.
        ds_retention::fill_stencil_rows(unsafe { ds_dst_rows(dst, w, h, pitch) }, w, h, pitch, v as u8);
        0
    };
    let held = ds_plane_buf(b, STENCIL, id).map(|i| &b.ds[i]);
    let plane = held.map_or(Plane::UNDEFINED, |s| s.planes[STENCIL]);
    if let Some(v) = plane.cleared_value() {
        return fill(v);
    }
    let Some(s) = held.filter(|_| plane.is_live()) else {
        if let Some(v) = ds_parked_clear(b, STENCIL, id) {
            return fill(v);
        }
        /* a plane a blit wrote before any frame drew into the object */
        // SAFETY: the caller's contract.
        return if unsafe { b.ds_stage.read(id, STENCIL, dst as *mut c_void, w, h, pitch) } { 0 } else { 1 };
    };
    if s.id.kind == DS_STENCIL {
        return -crate::util::ENOTSUP;
    }
    if !s.valid || s.mem.cpu.is_null() {
        return 1;
    }
    /* a multisampled buffer reads one sample a pixel ([`ds_sample0`]) */
    let Some(l) = ds_sample0(s) else {
        return -crate::util::EINVAL;
    };
    // SAFETY: a live, CPU-mapped allocation of at least l.n words (checked
    // by ds_sample0), which no pending kick writes (the GL core waited).
    let words = unsafe {
        osal::cache_invd(s.mem.cpu, l.n * 4);
        core::slice::from_raw_parts(s.mem.cpu as *const u32, l.n)
    };
    // SAFETY: the caller's contract; `dst` is not the buffer's memory.
    let rows = unsafe { ds_dst_rows(dst, w, h, pitch) };
    ds_retention::d24s8_stencil_rows(words, l.row, l.sx, l.sy, s.w, s.h, rows, w, h, pitch);
    0
}

/// Write a `w` x `h` rectangle at (`x`, `y`) of plane `plane`
/// ([`crate::backend::DS_PLANE_DEPTH`]: f32 depth; `DS_PLANE_STENCIL`: u8)
/// of GL object `id` into the buffer that holds it (`YakoglBackend::ds_write`).
///
/// The layout is the one [`pvr_backend_depth_resolve`] and
/// [`pvr_backend_stencil_resolve`] read: packed D24S8 words, row-linear at
/// the ZLS-tile-aligned width, the write changing only its own half of each
/// word ([`ds_retention::depth_unorm24`], like the frame's own seeding of
/// CPU-written depth, `ds_seed_depth`). The plane becomes live (a clear value
/// that is no longer the whole plane must not be parked). A buffer no kick
/// has stored into yet is first filled with what a frame would initialise it
/// to (a plane's clear value, else depth 1.0 and stencil 0), so the pixels
/// outside the rectangle are defined. An object no buffer holds yet (no
/// frame has drawn into it, as the fresh destination of dEQP's
/// `fbo.msaa` resolve blit) has the rectangle staged ([`super::ds_stage`]):
/// the resolves read it, and the object's first frame starts from it
/// ([`ds_seed_staged`]). 1 when nothing is held for the plane and no
/// staging entry is left (nothing written); -EBUSY when the open frame draws into it; -ENOMEM when
/// only a parked clear value remains (no buffer to write into); -ENOTSUP for
/// a stencil kept apart or a multisampled buffer; -EINVAL for a rectangle
/// outside the buffer. An empty rectangle (`w` or `h` 0) is a probe: every
/// check above runs, nothing is written or initialised, and 0 says the buffer
/// can be written.
///
/// # Safety
/// `src` holds `h` rows of `pitch` elements of the plane's type, `w <= pitch`.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_ds_write(
    id: u32,
    plane: u32,
    src: *const c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pitch: u32,
) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited || id == 0 || src.is_null() || w > pitch {
        return 1;
    }
    let pl = match plane {
        crate::backend::DS_PLANE_DEPTH => DEPTH,
        crate::backend::DS_PLANE_STENCIL => STENCIL,
        _ => return -crate::util::EINVAL,
    };
    let b = &mut p.b;
    if b.frame_open && b.frame_zs[pl * 2] == id {
        return -crate::util::EBUSY;
    }
    let Some(i) = ds_plane_buf(b, pl, id) else {
        if ds_parked_clear(b, pl, id).is_some() {
            return -crate::util::ENOMEM;
        }
        /* no frame has drawn into the object yet: the plane is staged, and
         * its first frame starts from it ([`ds_seed_staged`]) */
        if !b.ds_stage.can_stage(id) {
            return 1;
        }
        // SAFETY: the caller's contract.
        return unsafe { b.ds_stage.write(id, pl, src, x, y, w, h, pitch) };
    };
    let s = &mut b.ds[i];
    if s.id.kind == DS_STENCIL || s.samples > 1 || s.mem.cpu.is_null() {
        return -crate::util::ENOTSUP;
    }
    if x as u64 + w as u64 > s.w as u64 || y as u64 + h as u64 > s.h as u64 {
        return -crate::util::EINVAL;
    }
    let aw = s.w.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let rows = s.h.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    if aw.saturating_mul(rows).saturating_mul(4) > s.mem.size {
        return -crate::util::EINVAL;
    }
    if w == 0 || h == 0 {
        return 0;
    }
    // SAFETY: a CPU-mapped allocation of at least aw * rows words (checked
    // above), which no pending kick touches (the GL core waited).
    let words = unsafe { core::slice::from_raw_parts_mut(s.mem.cpu as *mut u32, aw * rows) };
    if s.valid {
        // SAFETY: the same words.
        unsafe { osal::cache_invd(s.mem.cpu, aw * rows * 4) };
    } else {
        let depth = s.planes[DEPTH].cleared_value().map_or(1.0, f32::from_bits);
        let stencil = s.planes[STENCIL].cleared_value().unwrap_or(0) & 0xff;
        words.fill(ds_retention::depth_unorm24(depth) | stencil << 24);
    }
    for row in 0..h as usize {
        for col in 0..w as usize {
            let at = row * pitch as usize + col;
            let word = &mut words[(y as usize + row) * aw + x as usize + col];
            // SAFETY: the caller's contract: (col, row) is inside the rows.
            *word = unsafe {
                if pl == DEPTH {
                    (*word & 0xff00_0000) | ds_retention::depth_unorm24((src as *const f32).add(at).read())
                } else {
                    (*word & 0x00ff_ffff) | u32::from((src as *const u8).add(at).read()) << 24
                }
            };
        }
    }
    // SAFETY: the same words.
    unsafe { osal::cache_flush(s.mem.cpu, aw * rows * 4) };
    s.valid = true;
    s.planes[pl] = Plane::LIVE;
    0
}

/// PVR_BACKEND_OPT_DS_DUMP: what the ISP stored after the kick `fence`
/// (row-linear and tile-linear readings of a few pixels, and a census).
///
/// The census counts depth AND stencil. It used to count only the depth half
/// (`v & 0xff_ffff`), so every dump of a run that changed nothing but the
/// stencil printed the same three numbers -- which is how this dump was once
/// read as evidence that a stencil clear had written nothing. An instrument
/// that cannot see the thing under test says nothing about it, whatever
/// numbers it prints.
fn ds_dump(b: &DsBuf, fence: i64) {
    const PTS: [[u32; 2]; 6] = [[4, 4], [32, 32], [60, 40], [61, 28], [16, 16], [48, 48]];
    /* (the first sample plane: the dump reads pixel positions) */
    let aw = b.w.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let ah = b.h.div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
    let Some(n) = aw.checked_mul(ah) else {
        return;
    };
    let (mut zero, mut far, mut other) = (0u32, 0u32, 0u32);
    /* the stencil byte's census: how many pixels hold 0, how many hold the
     * most common other value, and what that value is */
    let (mut s_zero, mut s_other, mut s_val) = (0u32, 0u32, 0u32);

    if b.mem.cpu.is_null() || n.saturating_mul(4) > b.mem.size || n < 4 {
        return;
    }
    // SAFETY: the buffer is a live, CPU-mapped, allocator-aligned allocation of
    // at least n * 4 bytes (checked above); the kick that wrote it completed.
    let p = unsafe {
        osal::cache_invd(b.mem.cpu, n * 4);
        core::slice::from_raw_parts(b.mem.cpu as *const u32, n)
    };
    for &v in p {
        let d = v & 0xff_ffff;

        if d == 0 {
            zero += 1;
        } else if d == 0xff_ffff {
            far += 1;
        } else {
            other += 1;
        }
        let st = v >> 24;

        if st == 0 {
            s_zero += 1;
        } else {
            s_other += 1;
            s_val = st; /* the last non-zero one seen; they are one value in practice */
        }
    }
    glog!(
        "  ds {}x{} (kind {} id {} gen {}) after kick {}: depth zero={} far={} other={}, stencil zero={} nonzero={} (0x{:02x})",
        aw,
        ah,
        b.id.kind,
        b.id.id,
        b.id.gen,
        fence,
        zero,
        far,
        other,
        s_zero,
        s_other,
        s_val
    );
    glog!("  ds [0..3]={:08x} {:08x} {:08x} {:08x}", p[0], p[1], p[2], p[3]);
    for pt in PTS {
        let (x, y) = (pt[0] as u64, pt[1] as u64);
        let (t, aw64) = (ZLS_TILE as u64, aw as u64);
        /* small constants times a u32-derived width: no u64 overflow */
        let row = y * aw64 + x;
        let tile = ((y / t) * (aw64 / t) + x / t) * t * t + (y % t) * t + x % t;

        if row < n as u64 && tile < n as u64 {
            glog!("  ds ({:2},{:2}): row-linear {:08x}  tile-linear {:08x}", x, y, p[row as usize], p[tile as usize]);
        }
    }
}

fn frame_begin(p: &mut Pvr, d: &GlesDraw) {
    let zs = ds_resolve(&mut p.b, d);
    frame_begin_with(p, d, zs);
}

/// [`frame_begin`] with the frame's depth/stencil already found
/// ([`ds_resolve`]): [`draw_one`] finds them first, to refuse a draw whose
/// depth/stencil has no buffer before the frame takes anything from it.
fn frame_begin_with(p: &mut Pvr, d: &GlesDraw, (frame_ds, frame_s): (DsStore, DsStore)) {
    let b = &mut p.b;

    b.frame_open = true;
    b.ndraws = 0;
    b.vis_frame = 0;
    b.geom_after = 0;
    #[cfg(feature = "pvr-tq-mipmap")]
    {
        b.geom_tq = 0;
    }
    /* the frame is the current context's, whichever context is current
     * when its kick is submitted (a parked frame's is another) */
    b.frame_ctx = crate::gl::context::current_id();
    b.frame_nids = 0;
    b.frame_pinned = false;
    /* The channels each attachment's GL format lacks, for the PBE's swizzle
     * at the kick. The draw carries the store's surface class only
     * (RGBA8888 for GL_R8), so the GL core is asked by the image's address:
     * the frame opens inside the draw or clear that names it, with its
     * framebuffer bound. A frame the back end opens for an image of its own
     * (a mip level, a blit's target that is not bound) matches no
     * attachment and stores every lane, as before. */
    for (i, a) in b.target_absent.iter_mut().enumerate() {
        let gpu = match i {
            0 => d.target_gpu,
            _ if i < d.num_targets as usize && i < d.targets.len() => d.targets[i].gpu,
            _ => 0,
        };
        *a = crate::gl::framebuffer::bound_target_absent_channels(gpu);
    }
    b.target_gpu = d.target_gpu;
    b.target_w = d.target_w;
    b.target_h = d.target_h;
    /* a chain level's frame clips its store to the level (`record_mip_level`) */
    b.frame_clip = b.mip_clip;
    b.mip_clip = (0, 0);
    b.frame_pitch = b.mip_pitch;
    b.mip_pitch = [0; PVR_BACKEND_MAX_RT as usize];
    b.target_pitch = crate::backend::draw_pitch(d);
    b.target_format = d.target_format;
    b.frame_gamma = b.draw_gamma;
    b.target_alpha_bits = d.target_alpha_bits;
    b.target_flip_y = d.flip_y;
    b.num_targets = (if d.num_targets > 1 { d.num_targets } else { 1 }).min(b.eot_pairs as u8);
    /* the shift of a list that starts past draw buffer 0 is the frame's:
     * every register walk of it starts there ([`frame_out_base`]) */
    let shift = if d.num_targets != 0 { d.targets[0].out_shift } else { 0 };
    b.targets[0] =
        GlesDrawTarget { gpu: d.target_gpu, w: d.target_w, h: d.target_h, format: d.target_format, out_shift: shift };
    for i in 1..b.num_targets as usize {
        b.targets[i] = d.targets[i];
    }
    b.samples = if d.samples == 4 {
        4
    } else if d.samples == 2 {
        2
    } else {
        1
    };
    /* A clear quad carries its clear values for itself; the frame it opens
     * starts with no background clear at all (the quad, recorded next, is
     * what writes them, inside the scissor). */
    let bg_color = d.do_clear && !d.clear_quad;
    let bg_depth = d.do_clear_depth && !d.clear_quad;
    let bg_stencil = d.do_clear_stencil && !d.clear_quad;

    /* A z-only frame (no colour target) has no colour to load: its tiles
     * are never stored. */
    let load_color = !bg_color && d.target_gpu != 0;

    b.frame_cleared = bg_color;
    b.frame_loads_color = load_color; /* record_frame_quad(.., load_color, ..) below */
    b.swap_drops_zs = false;
    b.frame_swapped = false;
    if bg_color {
        b.clear_rgba = d.clear_rgba;
    }
    b.clear_depth = if bg_depth { d.clear_depth } else { 1.0 };
    b.clear_stencil = if bg_stencil { d.clear_stencil } else { 0 };
    /* A buffer given a slot again after its planes were parked with a clear
     * value (ds_make_room) is new, so the frame initialises it: to that value,
     * which is what it held. The frame counts it as cleared to it. */
    let clears = ds_retention::draw_clears(d);
    for p in [DEPTH, STENCIL] {
        b.frame_clr[p] = clears[p].map_or(b.ds_restore[p], Plane::cleared);
    }
    if let (false, Some(v)) = (bg_depth, b.ds_restore[DEPTH].cleared_value()) {
        b.clear_depth = f32::from_bits(v);
    }
    if let (false, Some(v)) = (bg_stencil, b.ds_restore[STENCIL].cleared_value()) {
        b.clear_stencil = v as u8;
    }
    b.ds_restore = [Plane::UNDEFINED; 2];
    b.frame_wrote = ds_retention::draw_writes(d);
    /* The next frame set: this kick is recorded into it while the GPU may
     * still read the earlier ones'. It is free once the kick that last used
     * it has completed (usually long ago; at worst this waits a few frames). */
    /* the frame recorded last: its arenas' use, before the next set's
     * cursors replace them */
    note_arena_hw(b);
    b.cur = b.next_set();
    b.set_taken(b.cur);
    if b.wait_fence(b.sets[b.cur].fence, osal::OSAL_WAIT_SITE_FRAME_SET) != 0 {
        glog_once!("pvr_backend: reusing frame set {} before its kick completed", b.cur);
    }
    b.sets[b.cur].nids = 0;
    b.frame_set_activate(b.cur);
    b.pds.bump = 0;
    pds_once_forget(b, 0);
    b.varying_pairs = [(0, 0); VARYING_PAIR_SLOTS];
    b.varying_pairs_next = 0;
    b.gen.bump = 0;
    b.vdm_dw = 0;
    b.term_gpu = 0;
    b.frame_quads = 0;
    b.frame_tile_buffers = 0;
    b.frame_fs_shared_dw = 0;
    b.prims = 0;
    b.ndbias = 0;
    b.nscissor = 0;
    /* depth/stencil start from memory unless cleared, or never stored yet
     * (then they are initialised to the clear values, so every pixel of
     * the buffer is defined from the first kick on) */
    b.frame_ds_id = d.ds_id;
    b.frame_ds_persist = d.ds_persist;
    b.frame_zs = [d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen];
    (b.frame_ds, b.frame_s) = (frame_ds, frame_s);
    {
        let ds_valid = b.frame_ds().map(|ds| ds.valid);
        /* apart, the stencil's own buffer says whether it holds a store
         * (a stencil without a buffer of its own is refused by ds_refuse_lost;
         * the packed buffer's byte then carries nothing anyone reads) */
        let s_valid = match b.frame_s.buf() {
            Some(i) => Some(b.ds[i].valid),
            None => ds_valid,
        };
        let init_depth = ds_valid.is_some_and(|valid| bg_depth || !valid);
        let init_stencil = s_valid.is_some_and(|valid| bg_stencil || !valid);

        b.load_depth = ds_valid.is_some() && !init_depth;
        /* a depth object's own buffer with no stencil beside it keeps no
         * stencil (`DsBuf::kept_planes`): nothing to load (Mesa sets sloaden
         * with a stencil attachment only, pvr_arch_job_render.c) */
        let keeps_stencil =
            b.frame_s.buf().is_some() || b.frame_ds().is_some_and(|ds| ds.kept_planes().contains(&STENCIL));
        b.load_stencil = s_valid.is_some() && !init_stencil && keeps_stencil;
        let clear_float = bg_color && clears_by_quad(d.target_format);

        if load_color || init_depth || init_stencil || clear_float {
            let _ = record_frame_quad(p, d, load_color, init_depth, init_stencil, clear_float);
        }
    }
}

/// The descriptor a draw binds for `t` ([`build_tex_desc`] with the
/// debug option off: the bind's own base level and LOD range as the draw
/// takes them, [`tex_lod::bind_lod`]), for the host tests that pin the state
/// words of a texture kind against their design (tests/es3_pvr_2darray.rs,
/// tests/es3_pvr_texlod.rs).
pub fn texture_descriptor(t: &GlesTextureBind) -> [u32; TEX_DESC_DWORDS as usize] {
    texture_descriptor_lod(t, &tex_lod::bind_lod(t))
}

/// [`texture_descriptor`] with GL_TEXTURE_BASE_LEVEL, MAX_LEVEL, MIN_LOD and
/// MAX_LOD (`lod`, [`super::texture`]), for tests/pvr_tex_lod_words.rs.
pub fn texture_descriptor_lod(t: &GlesTextureBind, lod: &TexLod) -> [u32; TEX_DESC_DWORDS as usize] {
    let mut w = [0u32; TEX_DESC_DWORDS as usize];
    let mut warned = u32::MAX; /* no address warning on a test's address */
    build_tex_desc_lod(&mut w, t, &mut warned, lod);
    w
}

/// One pvr_combined_image_sampler_descriptor (TEX_DESC_DWORDS, zeroed by the
/// caller): image words 0..3, image meta 4..7, sampler words 8..11, sampler
/// meta 12..15, gather words 16..19.
/// The swiz0..3 of a descriptor: the bind's GL_TEXTURE_SWIZZLE_* (in
/// base-format terms) composed with the format's own swizzle, as Mesa
/// composes a view's swizzle with the format's (pvr_get_hw_swizzle). ZERO and
/// ONE stay the TPU's constants. All `GLES_SWIZZLE_SAME` is the identity.
fn compose_tex_swizzle(fmt: [csb::ROGUE_TEXSTATE_SWIZ; 4], bind: &[u8; 4]) -> [csb::ROGUE_TEXSTATE_SWIZ; 4] {
    core::array::from_fn(|k| match swizzle_source(k, bind[k]) {
        c @ 0..=3 => fmt[c],
        4 => SWIZ_ZERO,
        _ => SWIZ_ONE,
    })
}

/// The descriptor of a draw's bind: [`build_tex_desc_lod`] with the level
/// parameters the bind carries ([`tex_lod::bind_lod`]: GL_TEXTURE_BASE_LEVEL,
/// MIN_LOD and MAX_LOD; GL's defaults on a zeroed bind).
fn build_tex_desc(w: &mut [u32], t: &GlesTextureBind, warned: &mut u32) {
    build_tex_desc_lod(w, t, warned, &tex_lod::bind_lod(t));
}

/// [`build_tex_desc`] with the texture's level and LOD parameters (`lod`,
/// [`super::texture`]): the base level in TEXSTATE_IMAGE_WORD1.baselevel of
/// a twiddled image, or a linear one's address, extent and stride moved to
/// it; GL_TEXTURE_MAX_LEVEL capping the levels walked; MIN_LOD and MAX_LOD
/// in SAMPLER_WORD0 minlod and maxlod. [`TexLod::DEFAULT`] packs the words
/// [`build_tex_desc`] always packed.
fn build_tex_desc_lod(w: &mut [u32], t: &GlesTextureBind, warned: &mut u32, lod: &TexLod) {
    build_tex_desc_at(w, t, warned, lod, None);
}

/// [`build_tex_desc_lod`], with `copy` the address of the twiddled copy of
/// a plain 2D texture's whole chain (twiddled_copy.rs; `None` everywhere
/// without the feature `pvr-twiddled-maps`): the image words are then a
/// TEXTYPE_2D's over the copy, as an ETC image's are, and every other word
/// is as for the storage.
fn build_tex_desc_at(w: &mut [u32], t: &GlesTextureBind, warned: &mut u32, lod: &TexLod, copy: Option<u64>) {
    let mut fmt: TexFormat;

    /* An image address outside the heaps is a texture fetch the TCU will
     * fault on (the fault's VA is then this address plus a texel offset,
     * which reads as a small unmapped address). Say so here, where the
     * binding is still known. */
    if t.base_gpu < HEAP_GENERAL_BASE && *warned < 4 {
        *warned += 1;
        glog!(
            "pvr_backend: sampler {}: image address 0x{:x} is not a heap address ({}x{} fmt {})",
            t.unit,
            t.base_gpu,
            t.width,
            t.height,
            t.format
        );
    }
    /* the mip chain the sampler may walk: levels consecutive in memory
     * (Mesa pvr_image_plane_setup_mip_levels). A non-power-of-two chain is
     * laid out as its power-of-two extent's (gl::texture pot_chain_layout):
     * the stride is that width, word 0 keeps the API extent, as Mesa's
     * image view states them. */
    /* The base level is these words' for a 2D image and the native cube
     * and array. The emulated cube and the stacked array and volume are
     * tall images the shader addresses, and the native volume's copy starts
     * at its base level (gl::native_vol::View): theirs is the GL core's, and
     * they are described from level 0 here. The native volume's copy is
     * capped by MAX_LEVEL too (View::levels), which `levels` must not do
     * again below (its one-level-format check). */
    let max_level = if t.type_ == GLES_TEXTYPE_3D_TWIDDLED { TexLod::DEFAULT.max_level } else { lod.max_level };
    let lod_from_base = TexLod { base_level: 0, max_level, ..*lod };
    let lod = if matches!(t.type_, GLES_TEXTYPE_2D | GLES_TEXTYPE_CUBE_TWIDDLED_PROBE | GLES_TEXTYPE_2D_ARRAY_TWIDDLED)
    {
        lod
    } else {
        &lod_from_base
    };
    let mut levels: u32 = tex_lod::sampled_levels(t, lod);
    /* the base level: TEXSTATE_IMAGE_WORD1.baselevel of a twiddled word, a
     * linear image's address moved to it (below) */
    let base = tex_lod::base_level(t, lod);
    /* a format whose chain the sampler never walks keeps level 0 */
    let mut one_level_format = false;

    if t.format == GLES_TEXFMT_RGBA8 {
        fmt = if t.bgra != 0 { TEXF_BGRA8 } else { TEXF_RGBA8 };
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(4); /* layer size (bytes) */
        w[7] = TEX_PCK_INFO_RGBA8_UNORM;
    } else if t.format == GLES_TEXFMT_SRGB8_A8 {
        /* the RGBA8 texels, decoded by the TPU (never B,G,R,A: no scan-out
         * image is sRGB) */
        fmt = TEXF_SRGB8_A8;
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(4);
        w[7] = TEX_PCK_INFO_SRGB8_A8;
    } else if t.format == GLES_TEXFMT_RGB565 {
        fmt = TEXF_RGB565;
        levels = 1;
        one_level_format = true;
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(2);
        w[7] = TEX_PCK_INFO_COMPRESSED_UNORM; /* no pack conversion: the TPU hands back unorm */
    } else if matches!(t.format, GLES_TEXFMT_L8 | GLES_TEXFMT_A8 | GLES_TEXFMT_LA8 | GLES_TEXFMT_R8 | GLES_TEXFMT_RG8) {
        fmt = match t.format {
            GLES_TEXFMT_L8 => TEXF_L8,
            GLES_TEXFMT_A8 => TEXF_A8,
            GLES_TEXFMT_R8 => TEXF_R8,
            GLES_TEXFMT_RG8 => TEXF_RG8,
            _ => TEXF_LA8,
        };
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(gles_texfmt_bytes(t.format));
        /* Mesa's pack format for R8/R8G8 UNORM is U8888 with the UNORM bit
         * (0x140, pco_pipe_to_pck_format), and pco reads it only for shadow
         * compares and formatless stores; RGB565 samples right with 0x11f.
         * Which one the narrow formats want is the board's to say:
         * `pvr_debug_set_narrow_la` 1 takes 0x140, 2 takes 0x11f. */
        w[7] = if narrow_la_mode() == 2 { TEX_PCK_INFO_COMPRESSED_UNORM } else { TEX_PCK_INFO_RGBA8_UNORM };
    } else if matches!(t.format, GLES_TEXFMT_RGBA16F | GLES_TEXFMT_R16F | GLES_TEXFMT_R32F) {
        fmt = match t.format {
            GLES_TEXFMT_RGBA16F => TEXF_RGBA16F,
            GLES_TEXFMT_R16F => TEXF_R16F,
            _ if t.depth_luminance != 0 => TEXF_R32F_LUMINANCE,
            _ => TEXF_R32F,
        };
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(gles_texfmt_bytes(t.format));
        w[7] = if t.format == GLES_TEXFMT_R32F { TEX_PCK_INFO_F32 } else { TEX_PCK_INFO_F16 };
    } else if let Some((f, pck)) = es3_tex_format(t.format) {
        fmt = int_store_alpha(f, t);
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(gles_texfmt_bytes(t.format));
        w[7] = pck;
    } else if t.format == PVR_TEXFMT_DEPTH_BUFFER {
        /* a depth texture read from its depth buffer (depth_buffer_binding):
         * one level, the ISP's packed D24S8 words as X8U24 at the ZLS-tile-
         * aligned width the binding carries as its stride */
        fmt = if t.depth_luminance != 0 { TEXF_X8U24_LUMINANCE } else { TEXF_X8U24 };
        levels = 1;
        one_level_format = true;
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(4);
        w[7] = TEX_PCK_INFO_X8U24;
    } else if let Some((f, bytes)) = raw_tex_format(t.format) {
        /* an integer target's frame load: its pixels as raw unsigned bits */
        fmt = f;
        levels = 1;
        one_level_format = true;
        w[4] = t.stride_texels.wrapping_mul(t.height).wrapping_mul(bytes);
        w[7] = PVR_PCK_FORMAT_INVALID;
    } else {
        fmt = if t.format == GLES_TEXFMT_ETC2_RGB {
            TEXF_ETC2_RGB
        } else if t.format == GLES_TEXFMT_ETC2_RGBA {
            TEXF_ETC2_RGBA
        } else if t.format == GLES_TEXFMT_ETC2_SRGB_RGB {
            TEXF_ETC2_SRGB_RGB
        } else if t.format == GLES_TEXFMT_ETC2_SRGB_RGBA {
            TEXF_ETC2_SRGB_RGBA
        } else {
            TEXF_ETC2_PT
        };
        /* The TWIDDLED word (texstate.xml IMAGE_WORD1): num_mip_levels at
         * [0:3] and baselevel at [60:63] -- the tail below writes `levels`
         * at [60:63] for the STRIDE word only. It wrote it here too until
         * 2026-09-24, so every ETC texture asked for base level 1 with no
         * levels (the AM62P's filtering.2d *_etc1, format.etc1). The GL
         * core lays the chain out level-major and packed, level l's grid
         * level 0's power-of-two grid halved l times (texture.rs
         * level_block_grid), which is the TPU's walk (Mesa
         * pvr_image_plane_setup_mip_levels: max(1, (POT(W)/4) >> l)
         * blocks), NPOT sizes included. */
        w[4] = t.bytes;
        w[7] = TEX_PCK_INFO_COMPRESSED_UNORM;
    }
    fmt.swiz = compose_tex_swizzle(fmt.swiz, &t.swizzle);
    if t.type_ == GLES_TEXTYPE_CUBE_TWIDDLED_PROBE {
        /* The native cube (gl::native_cube, pvr_native_cube): the TPU's own
         * cube over Mesa's twiddled face-major layout, in the format's own
         * word 0 and pack info above. TEXSTATE_IMAGE_WORD0.textype = CUBE (3,
         * texstate.xml:248-253, bits 0..2); the twiddled IMAGE_WORD1
         * (texstate.xml:292-312) is NOT the stride word: num_mip_levels at
         * [0:3], depth = array layers - 1 = 5 at [4:14] (Mesa
         * pvr_arch_tex_state.c:278-286), mipmaps_present [15], texaddr
         * [16:53], baselevel [60:63] = 0, the rest as the format's. The
         * image meta's layer size is one face's full chain, 4 KiB aligned
         * (pvr_image.c), which is what the copy is laid out in. */
        let iw0 = tex_image_word0(fmt, csb::ROGUE_TEXSTATE_TEXTYPE_CUBE, t.width, t.height);
        /* The level count in the IMAGE word is the copy's whole chain, to
         * 1x1 of the face's power-of-two side, whatever the filter: the TPU
         * steps from face to face by the layer size it derives from it,
         * one level's size for a count of 1 and the full chain for any
         * more (Mesa pvr_image_plane_setup_mip_levels adds the rest of the
         * chain only when mip_levels > 1), and gl::native_cube lays every
         * face out as its full chain. With the sampler's count here, every
         * single-level cube read faces 1..5 from the wrong bytes on the
         * AM62P (am62p-board, 33a24bd7: 132 non-mipmap cases with
         * YAKOGL_PVR_NATIVE_CUBE=1). How far the sampler may walk is the
         * SAMPLER's LOD range (`tex_desc_sampler` over `levels`).
         *
         * A draw that samples ONE level gets a one-level copy (level 0 in
         * faces of its own size, gl::native_cube::copy's `single`, decided
         * by the same rule as here: a mipmap filter over more than one
         * level), described as one level. Declaring the whole chain over
         * it let the one-level sampler's maxlod of 1.0 (the min/mag choice
         * the TPU makes on the clamped LOD) read level 1, which the texture
         * never had: 3b634e98's native arm, filtering.cube min != mag (32)
         * and size.cube 256/512 non-mipmap, all white (6). The debug
         * FORCE_MIP0 option does not change the layout here. */
        let single = !(t.mip_filter != 0 && t.mip_levels > 1);
        let chain = if single { 1 } else { 32 - t.width.max(1).next_power_of_two().leading_zeros() };
        /* an ETC cube: the compressed word's mode (TPU decode) and no
         * alpha_msb, as its 2D word above; gl::native_cube lays its faces
         * out as the block grids the TPU walks. Step C's default sent ETC1
         * cubes here with the copy refusing them: filtering.cube.*_etc1 and
         * format.etc1_cube_pot failed on the AM62P (15550645). */
        let etc = is_etc2(t.format);
        let iw1 = tex_twiddled_image_word1(etc, !etc || fmt.alpha_msb, chain.min(15), 5, chain > 1, t.base_gpu);
        w[4] = t.bytes / 6; /* one face, 4 KiB aligned (gl::native_cube) */
        w[0..2].copy_from_slice(&iw0);
        w[2..4].copy_from_slice(&iw1);
        /* GL_TEXTURE_BASE_LEVEL in IMAGE_WORD1.baselevel (texstate.xml:293,
         * Mesa's view base_mip_level) when the copy holds the chain: a
         * one-level copy is level 0 alone. num_mip_levels stays the copy's
         * chain, which the face stride is derived from (above). */
        if !single {
            tex_lod::set_image_word1_baselevel(&mut w[2..4], base);
        }
        tex_desc_sampler_lod(w, t, levels, Some((lod.min_lod, lod.max_lod)));
        /* GL ES 2.0 cube maps are not seamless: each face filters and wraps
         * by its own address modes (dEQP's ES 2.0 reference,
         * seamlessCubeMap false), which SAMPLER_WORD1.cemedge_dontfilter
         * selects (texstate.xml, bit 63; Mesa pvr_arch_sampler.c sets it
         * for VK_EXT_non_seamless_cube_map). ES 3.0 requires seamless: the
         * bit stays clear there. With it clear the AM62P's native arm
         * still failed texture_functions.vertex.texturecubelod in its
         * high-LOD corner, where a face is 2x2 and every sample is on an
         * edge (am62p-board, 33a24bd7). */
        if crate::REPORT_ES2 {
            let w1 = csb_pack!(
                ROGUE_TEXSTATE_SAMPLER_WORD1_pack,
                2,
                csb::ROGUE_TEXSTATE_SAMPLER_WORD1 { cemedge_dontfilter: true, ..Default::default() }
            );
            w[10] = w1[0];
            w[11] = w1[1];
            /* the gather sampler's SAMPLER_WORD1 is a copy of this one
             * (`tex_desc_gather`, Mesa's memcpy) */
            w[18] = w1[0];
            w[19] = w1[1];
        }
        return;
    }
    if t.type_ == GLES_TEXTYPE_2D_ARRAY_TWIDDLED {
        /* The native 2D array (gl::native_array, pvr_native_array;
         * docs/es3/pvr-2darray.md section 3): Mesa's description of an
         * array, which has no hardware array path either
         * (pco_nir_tex.c:468) -- TEXSTATE_IMAGE_WORD0.textype = 2D
         * (pvr_arch_tex_state.c:157-161, the 2D and 2D_ARRAY cases are one
         * line), width and height ONE layer's; the twiddled IMAGE_WORD1
         * with depth = layers - 1 (:284-290; 11 bits, 2048 layers at most,
         * ES 3.0 requires 256), the chain's level count and
         * mipmaps_present; image meta dword 4 one layer's bytes
         * (PCO_IMAGE_META_LAYER_SIZE, :318), which the shader multiplies
         * the clamped layer by and adds to the image address in the two
         * `tao` data words (pco_nir_tex.c:675-688). The base address is
         * published in meta dwords 5 and 6 (Mesa's BUFFER_ELEMS and
         * Z_SLICE, read only by buffer textures and 2D views of 3D,
         * pco_nir_tex.c:75,546-560, never by an array program), low dword
         * first, so the shader adds with a carry instead of decoding
         * texaddr's bitfields (section 4.2, the recommended way).
         *
         * The level count is the copy's whole chain to 1x1 of the layer's
         * power-of-two extent whatever the filter, or 1 for a one-level copy
         * (gl::native_array::copy's `single`, the same rule as here): the
         * TPU derives the layer stride from it, and a single-level sampler
         * over a declared chain read levels the texture never had on the
         * AM62P (the cube's 3b634e98). How far the sampler may walk is the
         * SAMPLER's LOD range (`tex_desc_sampler` over `levels`). */
        let layers = u32::from(t.layers).max(1);
        let iw0 = tex_image_word0(fmt, csb::ROGUE_TEXSTATE_TEXTYPE_2D, t.width, t.height);
        let single = !(t.mip_filter != 0 && t.mip_levels > 1);
        let (pw, ph) = (t.width.max(1).next_power_of_two(), t.height.max(1).next_power_of_two());
        let chain = if single { 1 } else { 32 - pw.max(ph).leading_zeros() };
        let etc = is_etc2(t.format);
        let iw1 = tex_twiddled_image_word1(
            etc,
            !etc || fmt.alpha_msb,
            chain.min(15),
            (layers - 1).min(2047),
            chain > 1,
            t.base_gpu,
        );
        w[0..2].copy_from_slice(&iw0);
        w[2..4].copy_from_slice(&iw1);
        w[4] = t.bytes / layers; /* one layer, its full chain, 4 KiB aligned (gl::native_array) */
        w[5] = t.base_gpu as u32;
        w[6] = (t.base_gpu >> 32) as u32;
        /* the base level as the cube's: IMAGE_WORD1.baselevel over a copy
         * of the whole chain */
        if !single {
            tex_lod::set_image_word1_baselevel(&mut w[2..4], base);
        }
        /* the sampler's w axis is not used: the layer is an address, not a
         * coordinate (section 3.4) */
        tex_desc_sampler_lod(w, t, levels, Some((lod.min_lod, lod.max_lod)));
        return;
    }
    if t.type_ == GLES_TEXTYPE_3D_TWIDDLED {
        /* The native 3D texture (gl::native_vol, pvr_native_3d;
         * docs/notes/pvr-3d-native.md): Mesa's description of a
         * VK_IMAGE_TYPE_3D image in the 3DTWIDDLED layout --
         * TEXSTATE_IMAGE_WORD0.textype = 3D (pvr_arch_tex_state.c:170-176),
         * width and height level 0's API extent (:230-233), the twiddled
         * IMAGE_WORD1 with depth = depth - 1 (:277-282), the chain's level
         * count and mipmaps_present. The sampler's address mode on the third
         * axis is the texture's WRAP_R (`tex_desc_sampler`). The image meta
         * layer size is the copy's bytes (a volume has one "layer"). The
         * level count is the levels the copy holds and the sampler may walk:
         * a one-level draw gets a one-level copy. `alpha_msb` is the
         * format's, as in its STRIDE word: clear for R11G11B10F and RGB9E5,
         * whose alpha is the constant 1 (the cube's and the array's words
         * keep the `true` they were verified with).
         *
         * The copy is the volume as from GL_TEXTURE_BASE_LEVEL
         * (gl::native_vol::View, recorded by the copy the draw just made):
         * its level 0 is the base level, so the size is the base level's,
         * the levels are counted from it and capped by MAX_LEVEL, and the
         * sampler clamps the LOD to MIN_LOD and MAX_LOD -- what a Vulkan
         * view of an image whose level 0 is that level, with a sampler of
         * that minLod and maxLod, packs (baselevel 0). A bind no copy has
         * recorded (a test's) is described as the bind says.
         *
         * MIN_LOD and MAX_LOD are the bind's when the draw set them
         * (`lod_set`; gl::draw `set_lod_range`): the sampler object's when
         * one is bound to the unit, else the texture's (ES 3.0.6 3.8.2). The
         * view records the texture's own, which a sampler object overrides
         * (dEQP-GLES3 samplers.*_tex_3d.diff_{min,max}_lod). A bind without
         * them (a test's) takes the view's. */
        let view = crate::gl::native_vol::bound_view(t.base_gpu);
        let mut vt = *t;
        let bind_lod = if t.lod_set != 0 { Some(t.lod_range()) } else { None };
        /* without a recorded copy, the bind's own MIN_LOD and MAX_LOD */
        let mut lod = bind_lod.or(Some((lod.min_lod, lod.max_lod)));
        if let Some(v) = view {
            (vt.width, vt.height, vt.layers) = (v.extent.0, v.extent.1, v.extent.2.min(u32::from(u16::MAX)) as u16);
            /* a format that walks no chain (`levels` 1 above) stays one */
            let single_format = levels == 1 && t.mip_filter != 0 && t.mip_levels > 1;
            (vt.mip_filter, vt.mip_levels) = if single_format { (0, 1) } else { (v.mip_filter, v.levels as u8) };
            levels = if vt.mip_filter != 0 && vt.mip_levels > 1 { u32::from(vt.mip_levels) } else { 1 };
            lod = bind_lod.or(Some((v.min_lod, v.max_lod)));
        }
        let t = &vt;
        let iw0 = tex_image_word0(fmt, csb::ROGUE_TEXSTATE_TEXTYPE_3D, t.width, t.height);
        let depth = u32::from(t.layers).max(1);
        let iw1 = tex_twiddled_image_word1(
            false,
            fmt.alpha_msb,
            levels.min(15),
            (depth - 1).min(2047),
            levels > 1,
            t.base_gpu,
        );
        w[0..2].copy_from_slice(&iw0);
        w[2..4].copy_from_slice(&iw1);
        w[4] = t.bytes;
        /* the LOD range the draw put on the bind, a sampler object's among
         * them, over the one recorded for the copy (`tex_lod::volume_lod`) */
        tex_desc_sampler_lod(w, t, levels, tex_lod::volume_lod(t, lod));
        return;
    }
    /* the STRIDE word for a linear image; the ETC formats' twiddled word,
     * where [60:63] is baselevel and the level count is [0:3] */
    let twiddled = is_etc2(t.format) || copy.is_some();
    /* A linear 2D image at GL_TEXTURE_BASE_LEVEL > 0: the STRIDE word has
     * no baselevel, so the image is stated from the base level on (its
     * address, extent and stride; super::texture::rebase_stride_bind). A
     * format whose chain is never walked (`one_level_format`) is level 0
     * alone. The other types here have base 0 (`lod_from_base` above). */
    let rebased;
    let mut lod = *lod;
    let mut t = t;
    if base > 0 && !twiddled && !one_level_format && t.type_ == GLES_TEXTYPE_2D {
        rebased = tex_lod::rebase_stride_bind(t, &lod);
        lod = tex_lod::rebased_lod(t, &lod);
        t = &rebased;
        levels = tex_lod::sampled_levels(t, &lod);
        w[4] = t.bytes;
    }
    let textype = if copy.is_some() { csb::ROGUE_TEXSTATE_TEXTYPE_2D } else { fmt.textype };
    let iw0 = tex_image_word0(fmt, textype, t.width, t.height);
    let iw1 = if twiddled {
        /* Mesa: baselevel the view's base level, num_mip_levels its level
         * count from there, mipmaps_present whether the image holds a chain
         * (pvr_arch_image.c `image->vk.mip_levels > 1`), which a base level
         * past 0 says it does */
        let mut iw1 = tex_twiddled_image_word1(
            is_etc2(t.format),
            fmt.alpha_msb,
            levels & 0xf,
            0,
            levels > 1 || base > 0,
            copy.unwrap_or(t.base_gpu),
        );
        tex_lod::set_image_word1_baselevel(&mut iw1, base);
        iw1
    } else {
        tex_stride_image_word1(t.stride_texels, levels, t.base_gpu, fmt.alpha_msb)
    };

    w[0..2].copy_from_slice(&iw0);
    w[2..4].copy_from_slice(&iw1);
    if t.type_ == GLES_TEXTYPE_2D_ARRAY {
        /* The stacked 2D array handed to a program built for the native
         * array (`pvr_native_array`): the GL core does so when it makes no
         * twiddled copy -- at 472630df for every layer rendered in the open
         * frame (dEQP fbo.color.tex2darray), and still for a framebuffer
         * that holds the array or a copy it cannot allocate. Such a program
         * overrides the texture address with base (meta dwords 5 and 6) +
         * clamp(layer, 0, depth) * layer size (meta dword 4; select.rs
         * `array_layer_addr`), depth being IMAGE_WORD1 bits 4..14, here
         * the STRIDE word's stride. Left 0 and the format's whole image
         * size, those sent the TPU to a small unmapped address: a TCU fault
         * and a GPU hang recovery per draw on the AM62P (row 1, 102 of them).
         * The image's own address and a layer size of 0 keep every layer of
         * such a program on the image these words describe: wrong texels,
         * which GL leaves undefined for a feedback loop, but never a fault.
         * The stacked program (`array_uv`) reads none of the three dwords. */
        w[4] = 0;
        w[5] = t.base_gpu as u32;
        w[6] = (t.base_gpu >> 32) as u32;
    }
    tex_desc_sampler_lod(w, t, levels, Some((lod.min_lod, lod.max_lod)));
}

/// A LOD in the sampler's u4.6 CLAMP ([`tex_lod::lod_clamp`]).
fn tex_lod_clamp(lod: f32) -> u32 {
    tex_lod::lod_clamp(lod).min(TEX_SAMPLER_MAXLOD_MAX)
}

/// Sampler words 8 and 9 of a descriptor: address modes, filters and the LOD
/// range over `levels` levels; and sampler meta word 0 (dword 12), the depth
/// compare a shadow look-up reads when it runs (Mesa's
/// PCO_SAMPLER_META_COMPARE_OP; the online compiler's shadow_compare).
///
/// With GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD (`lod`; GL's defaults
/// -1000 and 1000 pack the words `None` packs) the LOD the TPU computes is
/// clamped to them as GL clamps it (ES 3.0 3.8.10, before the choice
/// between the min and mag filters and of the level), inside the range
/// the levels allow. A negative bound is LOD 0, which GL's choice reads
/// the same way (a LOD at most 0 magnifies). Mesa packs a Vulkan
/// sampler's minLod and maxLod into the same two fields.
///
/// Also writes the gather sampler of dwords 16..19 from the same words
/// ([`tex_desc_gather`]), which every PCF gather reads.
fn tex_desc_sampler_lod(w: &mut [u32], t: &GlesTextureBind, levels: u32, lod: Option<(f32, f32)>) {
    w[12] = t.compare_op as u32;
    w[13] = shadow_filter_word(t, levels);
    let filter =
        |linear: u8| if linear != 0 { csb::ROGUE_TEXSTATE_FILTER_LINEAR } else { csb::ROGUE_TEXSTATE_FILTER_POINT };
    let mut maxlod = 0;
    if levels > 1 {
        /* The LOD range covers the chain and stops at its last level: the
         * levels past it are memory nobody wrote (an application may declare
         * a full chain and fill part of it), and the GL core already clamped
         * `levels` to what was written. u4.6, so 64 per level. */
        maxlod = ((levels - 1) * 64).min(TEX_SAMPLER_MAXLOD_MAX);
    } else if t.min_linear != t.linear_filter {
        /* The TPU chooses between the min and mag filters on the CLAMPED LOD
         * (<= 0 magnifies, > 0 minifies; Mesa pvr_arch_sampler.c:88-97), and
         * GL chooses on the unclamped one. With maxlod 0 every pixel of a
         * single-level texture magnified, so GL_TEXTURE_MIN_FILTER was never
         * applied: dEQP texture.filtering.2d linear_nearest_* and
         * nearest_linear_* failed on the AM62P with either compiler. A max of
         * LOD 1.0 lets the clamped LOD be positive; the image descriptor still
         * has one level, so the texel still comes from level 0. */
        maxlod = 64;
    }
    let mut minlod = csb::ROGUE_TEXSTATE_CLAMP_MIN;
    if let Some((lo, hi)) = lod {
        maxlod = maxlod.min(tex_lod_clamp(hi));
        minlod = tex_lod_clamp(lo).min(maxlod);
    }
    let smp = csb::ROGUE_TEXSTATE_SAMPLER_WORD0 {
        /* LOD bias 0, minlod 0 but for a native volume's MIN_LOD */
        dadjust: csb::ROGUE_TEXSTATE_DADJUST_ZERO_UINT,
        minlod,
        maxlod,
        addrmode_u: tpu_addrmode(t.wrap_s),
        addrmode_v: tpu_addrmode(t.wrap_t),
        /* the third axis is sampled only by the native 3D texture; the
         * 2D, emulated cube and array targets address inside one tall 2D
         * image and never read it */
        addrmode_w: if t.type_ == GLES_TEXTYPE_3D_TWIDDLED {
            tpu_addrmode(t.wrap_r)
        } else {
            csb::ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE
        },
        magfilter: filter(t.linear_filter),
        minfilter: filter(t.min_linear),
        mipfilter: levels > 1 && t.mip_filter == 2,
        ..Default::default()
    };
    let w0 = csb_pack!(ROGUE_TEXSTATE_SAMPLER_WORD0_pack, 2, smp);
    w[8] = w0[0];
    w[9] = w0[1];
    tex_desc_gather(w, smp);
}

/// The gather sampler of a descriptor, dwords 16..19 (Mesa's
/// `pvr_sampler_descriptor.gather_words`, pvr_common.h:198-202; what pco's
/// `nir_load_smp_state_pco(.flags = tg4)` reads, pco_nir_tex.c:515-521), as
/// Mesa builds it from the sampler's own words (pvr_arch_sampler.c:220-232):
/// SAMPLER_WORD0 `smp` with `mipfilter` off and both filters LINEAR in
/// dwords 16 and 17 -- its address modes, LOD clamps and bias are the
/// sampler's -- and SAMPLER_WORD1 (dwords 10 and 11) copied to 18 and 19.
///
/// A PCF gather replaces the level and wants the raw 2x2 footprint at that
/// one level whatever the bind's filters are: through the sampler's own
/// words a `*_MIPMAP_*` bind hands the TPU its mipmap filter and POINT
/// filters with the gather (docs/notes/pvr-pcf.md,
/// docs/notes/pvr-shadow-es3.md section 4: G-POINT and G-MIP, the 2D and
/// cube `*_MIPMAP_*` texture.shadow fails on the AM62P; the native 2D
/// array's mipmap PCF faulted there, pixel case PM1). Written for every
/// texture type, as every gather reads it (chain.rs
/// `GATHER_SAMPLER_DWORD`). A cube's SAMPLER_WORD1 under `REPORT_ES2`
/// (`cemedge_dontfilter`) is written after this, into 10..11 and 18..19
/// both.
fn tex_desc_gather(w: &mut [u32], smp: csb::ROGUE_TEXSTATE_SAMPLER_WORD0) {
    let g0 = csb_pack!(
        ROGUE_TEXSTATE_SAMPLER_WORD0_pack,
        2,
        csb::ROGUE_TEXSTATE_SAMPLER_WORD0 {
            mipfilter: false,
            minfilter: csb::ROGUE_TEXSTATE_FILTER_LINEAR,
            magfilter: csb::ROGUE_TEXSTATE_FILTER_LINEAR,
            ..smp
        }
    );
    w[16] = g0[0];
    w[17] = g0[1];
    w[18] = w[10];
    w[19] = w[11];
}

/// Sampler meta word 1 (dword 13, Mesa's PCO_SAMPLER_META_RSVD0, which no
/// pco program reads): the filter a shadow look-up applies to the compare
/// results (the online compiler's PCF arm, select.rs shadow_compare;
/// docs/es3/pvr-2darray.md section 7.2), over the `levels` levels the
/// sampler walks. Bit 0: compare per texel -- some filter of the sampler
/// blends texels or levels; 0 for NEAREST both ways with no mipmap filter
/// over a chain that is not walked, where the TPU's one texel compared is
/// the whole filter, and then the word is 0. NEAREST_MIPMAP_NEAREST over a
/// chain is not that: the level is the program's pick (bit 3, dEQP's
/// ceil(lambda + 0.5) - 1), not the TPU's rounding, so it is `1|2|4|8`. With bit 0: bit 1 the
/// magnification filter is NEAREST, bit 2 the minification filter's
/// within-level filter is NEAREST, bit 3 the level is the nearest one
/// (`*_MIPMAP_NEAREST`), bit 4 two levels are blended (`*_MIPMAP_LINEAR`),
/// bits 8..11 the last level, `levels - 1`. Bit 0 alone is LINEAR/LINEAR
/// over one level.
fn shadow_filter_word(t: &GlesTextureBind, levels: u32) -> u32 {
    let chain = levels > 1;
    let mip_linear = chain && t.mip_filter == 2;
    let mip_nearest = chain && t.mip_filter == 1;
    if t.linear_filter == 0 && t.min_linear == 0 && !mip_linear && !mip_nearest {
        return 0;
    }
    let mut m = 1;
    if t.linear_filter == 0 {
        m |= 2;
    }
    if t.min_linear == 0 {
        m |= 4;
    }
    if mip_nearest {
        m |= 8;
    }
    if mip_linear {
        m |= 16;
    }
    m | (levels.max(1) - 1).min(15) << 8
}

/* ------------------------------------------------------------------------- *
 * draw
 * ------------------------------------------------------------------------- */
/// Largest vertex count one sequential (non-indexed) index list can address:
/// the indices are u16 (the silicon-proven INDEX_LIST encoding).
const SEQ_MAX_VERTICES: u32 = 0xFFFF;
/// Pieces a split sequential draw may take (at most ~4.2M vertices).
const MAX_PIECES: u32 = 64;

/// The sample count a frame of `samples` renders with (the draw table's 0 and
/// any unsupported count are single-sampled).
fn frame_samples(samples: u8) -> u32 {
    if samples == 4 {
        4
    } else if samples == 2 {
        2
    } else {
        1
    }
}

/// Checks of the parts of a C-ABI draw the recorder would otherwise index or
/// trust blindly (the table is filled by the GL core, but also by the
/// on-silicon test suite and any other C caller).
fn draw_is_well_formed(d: &GlesDraw) -> bool {
    /* zero attributes is legal: a vertex shader may build its geometry from
     * gl_VertexID alone (upstream b879c58) */
    if d.num_attribs as u32 > PVR_PDS_VERTEX_MAX_STREAMS {
        return false;
    }
    /* staged indices must cover the indices the GPU reads (the core stages
     * index_count * index_size bytes; a wrapped product is caught here too) */
    let isz = index_bytes_per(d);
    d.index_cpu.is_null() || d.index_bytes == 0 || ((d.index_bytes / isz) as u64) >= d.index_count as u64
}

/// Bytes per index of an indexed draw: 4 for the u32 indices the GL core
/// hands over as they are (`max_index_size` 4, VDMCTRL_INDEX_LIST0's B32),
/// else 2 (u16, B16: the core widens u8; a C caller that leaves
/// `index_size` 0 meant u16, as before the field was read).
fn index_bytes_per(d: &GlesDraw) -> u32 {
    if d.index_size == 4 {
        4
    } else {
        2
    }
}

/// The staged indices of a draw, u16 or u32, as [`draw_indexed_pieces`]
/// reads them.
#[derive(Clone, Copy)]
enum StagedIndices<'a> {
    U16(&'a [u16]),
    U32(&'a [u32]),
}

impl StagedIndices<'_> {
    fn len(&self) -> usize {
        match self {
            StagedIndices::U16(i) => i.len(),
            StagedIndices::U32(i) => i.len(),
        }
    }

    fn get(&self, k: usize) -> u32 {
        match self {
            StagedIndices::U16(i) => u32::from(i[k]),
            StagedIndices::U32(i) => i[k],
        }
    }

    /// Bytes per index.
    fn size(&self) -> u32 {
        match self {
            StagedIndices::U16(_) => 2,
            StagedIndices::U32(_) => 4,
        }
    }

    /// The address of index `k` (`k <= len`).
    fn at(&self, k: usize) -> *const c_void {
        match self {
            StagedIndices::U16(i) => i[k..].as_ptr() as *const c_void,
            StagedIndices::U32(i) => i[k..].as_ptr() as *const c_void,
        }
    }
}

/// Whether `d` cannot join the frame that is open, so the frame is submitted
/// first. Everything the frame fixed at `frame_begin` is here: the colour
/// target, its size, the sample count, how many attachments it has, and which
/// depth/stencil buffer is behind it. A clear after the frame's own draws
/// ends it too -- the frame has one background clear, at its start -- when
/// it reaches here: most such clears are drawn as a clear quad inside the
/// frame before this is asked ([`clear_joins_frame`]), and the two clear
/// rows below are for the ones that quad does not carry.
///
/// The depth/stencil buffer is the one that is easy to miss: two framebuffer
/// objects can share a colour buffer and keep depth/stencil of their own, so
/// the colour address, the size and the sample count all agree while the
/// draws must not land in one frame (dEQP's fbo.render.shared_colorbuffer and
/// .shared_depthbuffer).
/// The target rows of [`frame_ends_here`]: the draw `d` renders into
/// another target than the frame `f` (`b` for what is not a frame's: the
/// attachment limit and the draw's gamma slots).
fn target_differs(f: &FrameKey<'_>, b: &Backend, d: &GlesDraw) -> bool {
    /* (the C code compared the raw sample count with the frame's normalised
     * one, so a draw with an unsupported count, e.g. 3, split every frame) */
    let dtargets = if d.num_targets != 0 { d.num_targets } else { 1 };

    f.target_gpu != d.target_gpu
        || f.target_w != d.target_w
        || f.target_h != d.target_h
        || f.target_pitch != crate::backend::draw_pitch(d)
        || f.samples != frame_samples(d.samples)
        || f.num_targets != dtargets.min(b.eot_pairs as u8)
        /* a list that starts past draw buffer 0 reads its outputs from other
         * registers: {NONE, ATT1} after a draw into attachment 1 alone is
         * another frame */
        || f.targets[0].out_shift != if d.num_targets != 0 { d.targets[0].out_shift } else { 0 }
        /* the other attachments too: a frame stores the slots it began with,
         * so a draw into (A, none, C) after one into (A, B, C) -- or into
         * (A, D, C) -- is another frame, or its output 1 would land in B */
        || (1..f.num_targets as usize).any(|i| {
            let (x, y) = (&f.targets[i], &d.targets[i]);
            (x.gpu, x.w, x.h, x.format) != (y.gpu, y.w, y.h, y.format)
        })
        /* an sRGB attachment drawn as RGBA8 beside another format stores
         * with the PBE's gamma ([`srgb_beside_other_as_rgba8`]): a frame
         * of other slots is another frame */
        || f.frame_gamma != b.draw_gamma
        || f.frame_ds_persist != d.ds_persist
        || (d.ds_persist && f.frame_ds_id != d.ds_id)
        /* apart, a respecified object (same names, a new stamp) is another
         * buffer, and so another frame */
        || (d.ds_persist && split_zs_on() && f.frame_zs != [d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen])
}

fn frame_ends_here(b: &Backend, d: &GlesDraw, any_clear: bool) -> bool {
    target_differs(&FrameKey::recorded(b), b, d)
        /* A whole-target clear after the frame's objects, which
         * [`clear_joins_frame`] left out: made the background clear, it
         * would sit under the objects drawn before it. */
        || (any_clear && b.ndraws > b.frame_quads)
        /* A colour clear into a frame whose first object reloads the old
         * colour: made the background clear, it would be painted over by
         * that load quad, which the frame draws first. dEQP color_clear's
         * scissored cases (a clear under a box that misses the target opened
         * the frame, then a full clear followed) and glColorMask(0,0,0,0) +
         * glClear(COLOR|DEPTH) before a colour clear both read back the
         * picture from before the clear (AM62P, 2026-09-24). A clear quad
         * is drawn after the load quad and is right, so this row is also
         * only for the clears [`clear_joins_frame`] left out. */
        || (any_clear && d.do_clear && b.frame_loads_color)
}

/// Whether the whole-target glClear `d` (the background object's kind, not
/// a clear quad) is drawn into the open frame as a clear quad instead of
/// ending it (issue #29933). Such a clear came after the frame's objects
/// (its draws, or the colour load quad it began with): the frame's one
/// background clear is behind them, so [`frame_ends_here`] used to end the
/// frame and start the next from the clear -- a store and a reload of
/// colour, depth and stencil, and one more kick, for each mid-frame clear
/// (Mapbox Streets clears its stencil twice a page frame for its clipping
/// masks: three kicks a frame on the AM62P).
///
/// The quad is the one a scissored or masked clear already draws
/// ([`record_clear_quad`]), here with no scissor: a full-screen quad over
/// the whole target that writes the clear colour through the clear program
/// (the masked program for a partial colour mask), the clear depth (depth
/// ALWAYS, the depth range collapsed to it) and the clear stencil (stencil
/// ALWAYS, REPLACE, under the clear's write mask). The ISP draws it in
/// submission order after the objects before it, so every pixel of the
/// target holds the clear values afterwards. Mesa's pvr does the same for
/// vkCmdClearAttachments inside a render (Mesa 26.2.1
/// `rogue/pvr_blit.c` `pvr_clear_attachments`: one quad per attachment in
/// the render's control stream, the depth as the quad's z, the stencil by
/// ISP REPLACE of `sref`), and never ends the render for it. A float or
/// integer target takes it too: its background colour clear is a quad of
/// the same clear program already ([`clears_by_quad`], [`record_frame_quad`]).
///
/// It is not drawn (the frame ends as before) when:
///
/// - the frame is not open, or the clear comes before any object: the
///   background clear is right there and costs nothing;
/// - the clear could not join the frame anyway: a target change or any
///   other row of [`frame_ends_here`];
/// - the frame has several colour attachments: the clear quad writes
///   attachment 0, and each later one by a quad of its own
///   ([`record_slot_clear_quad`]) only where the frame carries it -- not
///   under a partial colour mask, and refused for several SRGB8_ALPHA8
///   attachments -- while the background clear writes every attachment;
/// - the draw table or an arena is full ([`frame_has_room`]): a clear quad
///   is recorded without [`draw_part`]'s split, so it would be lost;
/// - the draw carries depth texels or staged ones (the caller checks):
///   such a draw opens a frame of its own in any case.
fn clear_joins_frame(b: &Backend, d: &GlesDraw) -> bool {
    let clears = d.do_clear || d.do_clear_depth || d.do_clear_stencil;
    if d.clear_quad || !clears || !b.frame_open {
        return false;
    }
    let after_objects = b.ndraws > b.frame_quads || (d.do_clear && b.frame_loads_color);
    let one_attachment = d.num_targets <= 1 && b.num_targets <= 1;
    after_objects && one_attachment && frame_has_room(b) && !frame_ends_here(b, d, false)
}

/// Whether a draw into several colour attachments, some integer, is drawn
/// (`Ok`), else the line it is refused with ([`super::target_keys`]). The
/// draw is no clear quad, and the glClear fused into it, if any, is carried
/// out in each attachment's own class (the frame's background clear, every
/// attachment's packed colour at its registers, [`mrt_clear_dwords`], or
/// the per-attachment quads over the frame's load of every attachment,
/// [`clear_by_target_quads`], [`record_clear_quad`]). A clear under a colour
/// mask that keeps some channels is refused for one integer layout, and for
/// a mix where an attachment would keep some of its channels other than a
/// float attachment 0, which takes the masked clear program
/// ([`mix_clear_refused`], [`REFUSE_MIX_CLEAR_MASK`]). The attachments are
/// one of:
///
/// - One integer layout, every attachment present: `fs` is that layout's
///   integer variant (no colour mask) writing every attachment's dwords. It
///   packs output `n` into the pixel's dwords from `n * d`, `d` the layout's
///   dword count (`chain::pack_int_output`), which is where the end-of-tile
///   emit reads attachment `n` from when every attachment takes `d`
///   registers: dEQP's shader executor (modf's `out0` and `out1`). Past the
///   pixel's four output registers the program is the per-target one
///   (`chain::build_fragment_with`) that stores the attachments that do not
///   fit to tile buffers, drawn where the end-of-tile emit reads that
///   layout back ([`super::mrt_layout::layout`], [`spill_emit_program`]:
///   three RG32UI or RGBA16I, `eot3_tb`; two RGBA32UI, `eot2_tb1`; three,
///   `eot3_tb12`; four RG32UI, `eot4_tb2`; four RGBA32UI, `eot4_tb3`).
/// - A mix (integer beside float, or integer layouts that differ, dense, at
///   most `SHC_MIXED_MAX_TARGETS`; an SRGB8_ALPHA8 attachment takes its own
///   slot, two registers of halves, [`srgb_slot_in_int_mix`]): `fs` is the
///   variant of the draw's mixed key
///   ([`super::target_keys::draw_mixed_key`]) writing the
///   registers the layout spans. The compiler puts target `i` at
///   `shc_mixed_layout`'s start `i` (each after the one before, one of
///   two or more dwords on an even register), the walk the end-of-tile emit
///   and the frame load make ([`attachment_out_reg`]). The key carries no
///   blend and no colour mask, so a draw with either is refused by name. The
///   first attachment past the four registers and every one after it are
///   stored to tile buffers 0.. and read back by the end-of-tile program of
///   that layout, as for one layout (R32I, R16I, RGBA32UI: `eot3_tb`; RGBA8
///   beside RGBA32UI: `eot2_tb1`; RGBA32UI before two others: `eot3_tb12`;
///   four targets: `eot4_tb`, `eot4_tb2`, `eot4_tb3`, whose lists have a key
///   since the budget lift, inv-mrt4-budget step 4; the frame load and a
///   clear of a spilled one write its tile buffer, [`record_tile_load`],
///   [`record_slot_clear_quad`]). Four targets within the
///   registers (dEQP `fragment_out.random.24`, `.94`) are `eot4`'s. A
///   GL_NONE draw buffer between two of them is a slot of the key too, one
///   register that is stored nowhere, where
///   [`super::target_keys::slot_target_keys`] lists it (slot 0 present, the
///   slot kept in the registers): the attachments past the registers spill
///   as in the dense list, and the end-of-tile program is the one of the
///   attachments that are emitted (ATT0, NONE, ATT2 and a spilled ATT3:
///   `eot3_tb`).
pub fn int_targets_drawn(d: &GlesDraw, fs: Option<&ShcShader>) -> Result<(), &'static str> {
    use super::target_keys::*;
    let n = (d.num_targets as usize).min(d.targets.len());
    if d.clear_quad {
        return Err(REFUSE_NOT_A_MIX);
    }
    if let Some(l) = gles_surf_int_layout(d.target_format) {
        if d.targets[1..n].iter().all(|t| t.format == d.target_format) {
            if d.do_clear && d.clear_color_mask & 0xf != 0xf {
                return Err(REFUSE_NOT_A_MIX);
            }
            let rt = shaderc::ShcIntRt { channels: l.channels, bits: l.bits, signed: l.signed };
            /* in the registers (`n * d` dwords), or the last attachments in
             * tile buffers, which the end-of-tile emit reads back
             * ([`spill_emit_program`]) */
            let per = [rt.dwords() as u8; super::mrt_layout::MAX_TARGETS];
            let Ok(lay) = super::mrt_layout::layout(&per[..n.min(per.len())]) else {
                return Err(REFUSE_ONE_LAYOUT_PAST_FOUR);
            };
            let ok = d.target_gpu != 0
                && d.targets[1..n].iter().all(|t| t.gpu != 0)
                && fs.is_some_and(|fs| {
                    fs.blend_key == shaderc::shc_blend_key_int_rt(rt)
                        && fs.num_outputs == lay.output_regs
                        && fs.num_tile_buffers == lay.tile_buffers
                });
            return if ok { Ok(()) } else { Err(REFUSE_NOT_A_MIX) };
        }
    }
    let key = draw_mixed_key(d)?;
    if mix_clear_refused(d, PVR_BACKEND_MAX_RT) {
        return Err(REFUSE_MIX_CLEAR_MASK);
    }
    let (keys, k) = draw_target_keys(d)?;
    /* the registers the list spans and the attachments past them, which the
     * program stores to tile buffers 0.. and the end-of-tile emit reads back
     * ([`spill_emit_program`]) */
    let Some(lay) = crate::target_key::shc_mixed_layout(&keys[..k]) else {
        return Err(REFUSE_FOUR_REGISTERS);
    };
    /* `d.blend` is attachment 0's (ES 3.0 4.1.8: off for an integer one),
     * so an integer attachment 0 says nothing of the float ones beside it:
     * then any state but the replace (ONE, ZERO, ADD; all 0 when nothing
     * set it) is refused too, glBlendFunc under GL_BLEND off with it */
    let replace = |src: u8, dst: u8| {
        (src, dst) == (shaderc::SHC_BF_ONE as u8, shaderc::SHC_BF_ZERO as u8) || (src, dst) == (0, 0)
    };
    let replaces = replace(d.blend_src_rgb, d.blend_dst_rgb)
        && replace(d.blend_src_alpha, d.blend_dst_alpha)
        && u32::from(d.blend_eq_rgb) == shaderc::SHC_BLEND_ADD
        && u32::from(d.blend_eq_alpha) == shaderc::SHC_BLEND_ADD;
    if d.blend || (gles_surf_is_integer(d.target_format) && !replaces) {
        return Err(REFUSE_MIX_BLEND);
    }
    if d.color_write && d.color_mask & 0xf != 0xf {
        return Err(REFUSE_MIX_MASK);
    }
    if fs.is_some_and(|fs| fs.blend_key == key && fs.num_outputs == lay.span && fs.num_tile_buffers == lay.spilled) {
        Ok(())
    } else {
        Err(REFUSE_NOT_A_MIX)
    }
}

/// The end-of-tile program of a frame of `targets` emitted attachments whose
/// last `spilled` (one or more) come back from tile buffers 0..spilled
/// ([`super::mrt_layout::program_for`]): `eot2_tb1`; `eot3_tb` and
/// `eot3_tb12`; `eot4_tb`, `eot4_tb2` and `eot4_tb3`. The end-of-tile emit
/// ([`flush`]'s emit loop) takes one spilled attachment, the last, from
/// `eot_doutu_src0_tb_n[targets]` as it always did, and several only for a
/// frame drawn per target ([`frame_spills_per_target`]: an integer
/// attachment beside another, or a mix of float classes, whose draws
/// [`int_targets_drawn`] accepted): a frame of one float class is emitted
/// as before. Four targets with two or three spilled (`eot4_tb2`,
/// `eot4_tb3`) are a mix's only past the budget lift (inv-mrt4-budget step
/// 4, `target_key::spill_has_program`).
fn spill_emit_program(targets: u8, spilled: u8) -> Option<super::mrt_layout::EotProgram> {
    if spilled == 0 {
        return None;
    }
    super::mrt_layout::program_for(targets, spilled)
}

/// The float class (RGBA16F, R16F or R32F) a fragment program laid several
/// colour outputs out for, one target of that class each: its key is the
/// plain replace key of the class (`SHC_BLEND_KEY_REPLACE |
/// shc_blend_key_rt(class)`, which the online chain compiles per target when
/// the shader writes more than one colour, `chain::build_fragment_with`) and
/// it spans more output registers than one target of the class takes.
/// `None` for every other program, a single output of that key included.
fn per_target_float_class(fs: &ShcShader) -> Option<u32> {
    use shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32};
    let cls = [SHC_RT_F16X4, SHC_RT_F16, SHC_RT_F32]
        .into_iter()
        .find(|&c| fs.blend_key == SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(c))?;
    let one = if cls == SHC_RT_F16X4 { 2 } else { 1 };
    (fs.num_outputs > one).then_some(cls)
}

#[no_mangle]
pub unsafe extern "C" fn pvr_backend_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    // SAFETY: the caller passes null or a valid draw that outlives the call.
    let d = unsafe { draw.as_ref() };

    let (true, Some(d)) = (p.b.inited, d) else {
        return -EINVAL;
    };
    if d.target_w == 0 || d.target_h == 0 {
        return -EINVAL;
    }
    /* a mipmap chain left pending that this draw may read goes first */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    lazy_draw(p, d);
    /* No colour target: a depth/stencil-only framebuffer
     * (DRAWS_WITHOUT_COLOUR), a z-only frame. With no depth or stencil
     * either there is nothing the draw could write. */
    if d.target_gpu == 0 && d.depth_id == 0 && d.stencil_id == 0 {
        return -EINVAL;
    }
    /* Draw buffer 0 GL_NONE while a later one is written
     * (glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}), ES 3.0 4.2.1): the
     * list starts at attachment 1 (`out_shift` 1), and target k takes
     * fragment output k + shift. The frame keeps the shift
     * ([`frame_out_base`]) and every register walk of it -- the end-of-tile
     * emit's source positions, the frame load, the clears -- starts at the
     * register output `shift` is written to, so nothing is read from the
     * registers of the dropped draw buffers (review R-09). Drawn where that
     * register is `shift` ([`shifted_list_drawn`]), else refused by name,
     * never drawn with the wrong output. */
    if d.targets[0].out_shift != 0 && !shifted_list_drawn(d, p.b.eot_pairs) {
        if !p.b.warned_draw_buffer0 {
            p.b.warned_draw_buffer0 = true;
            glog!(
                "yakogl/pvr: draw refused: draw buffer 0 is GL_NONE while a later draw buffer is written, \
                 into a colour attachment that is not one 8-bit output register or at 4x (not built)"
            );
        }
        return -util::ENOTSUP;
    }
    /* An integer colour attachment beside another one: drawn only as
     * [`int_targets_drawn`] says (attachments of one layout, or a mix, with
     * the program that packs them all where the emit reads them), else
     * refused by name, never drawn with the wrong packing (one log site per
     * line: `glog_once!` keys on the site). A clear alone (no primitives)
     * runs no program of the application's: a full clear is the
     * background object's, each attachment's packed colour at its registers
     * ([`mrt_clear_dwords`]); one of some attachments, or one the
     * background object cannot carry, loads each attachment with its own
     * program and is a quad per attachment ([`clear_by_target_quads`]). */
    let ntargets = (d.num_targets as usize).min(d.targets.len());
    /* Several colour attachments at 4x (a 4x framebuffer object with more
     * than one draw buffer): not built. Each attachment would resolve on its
     * own store, but the sample store across kicks ([`MsStore`]) holds one
     * attachment, and a wide pixel at four samples is a USC partition the
     * ISP's tiles in flight were never measured with
     * (docs/notes/es3-msaa-renderbuffers.md (c1)). Refused by name, never
     * drawn with lost samples. */
    if d.samples > 1 && d.targets[1..ntargets.max(1)].iter().any(|t| t.gpu != 0) {
        glog_once!("yakogl/pvr: draw refused: several colour attachments of a multisampled framebuffer (not built)");
        return -util::ENOTSUP;
    }
    /* A colour clear of a mix under a mask that keeps some channels of an
     * attachment no clear program can keep them in: refused by name, the
     * clear alone or fused into a draw, before any part of it is recorded. */
    if mix_clear_refused(d, p.b.eot_pairs) {
        glog_once!("{}", REFUSE_MIX_CLEAR_MASK);
        return -util::ENOTSUP;
    }
    if ntargets > 1
        && d.index_count != 0
        && (d.targets[..ntargets].iter().any(|t| t.gpu != 0 && gles_surf_is_integer(t.format))
            || super::target_keys::draw_mixed_key(d).is_ok())
    {
        use super::target_keys::*;
        // SAFETY: the GL core's draw points `fs` at a live record or at nothing.
        if let Err(why) = int_targets_drawn(d, unsafe { d.fs.as_ref() }) {
            match why {
                REFUSE_GL_NONE => glog_once!("{}", REFUSE_GL_NONE),
                REFUSE_FOUR_REGISTERS => glog_once!("{}", REFUSE_FOUR_REGISTERS),
                REFUSE_MIX_TARGETS => glog_once!("{}", REFUSE_MIX_TARGETS),
                REFUSE_ONE_LAYOUT_PAST_FOUR => glog_once!("{}", REFUSE_ONE_LAYOUT_PAST_FOUR),
                REFUSE_MIX_BLEND => glog_once!("{}", REFUSE_MIX_BLEND),
                REFUSE_MIX_MASK => glog_once!("{}", REFUSE_MIX_MASK),
                REFUSE_MIX_CLEAR_MASK => glog_once!("{}", REFUSE_MIX_CLEAR_MASK),
                _ => glog_once!("{}", REFUSE_NOT_A_MIX),
            }
            return -util::ENOTSUP;
        }
    }
    /* Several attachments drawn by a program built per target for one float
     * class ([`per_target_float_class`]): every output is laid out for that
     * class, so an attachment of another class would be stored from
     * registers holding another packing. Refused by name, never drawn with
     * the wrong packing, until a mix of float classes has a key of its own. */
    if ntargets > 1 && d.index_count != 0 && !d.clear_quad {
        // SAFETY: the GL core's draw points `fs` at a live record or at nothing.
        if let Some(cls) = unsafe { d.fs.as_ref() }.and_then(per_target_float_class) {
            let other = rt_class(d.target_format) != cls
                || d.targets[1..ntargets].iter().any(|t| t.gpu != 0 && rt_class(t.format) != cls);
            if other {
                glog_once!(
                    "yakogl/pvr: draw refused: several colour outputs of one float class beside an attachment of another class (not built)"
                );
                return -util::ENOTSUP;
            }
        }
    }
    /* An RGB10_A2 attachment beside another is drawn by the program of the
     * draw's mixed key, its halves at two registers of the layout
     * (`target_key::SHC_TARGET_KEY_RGB10A2`; [`int_targets_drawn`] accepted
     * it above). Any other program of several targets writes it as one
     * dword of bytes or with the sRGB class's encode: refused by name, never
     * stored from the wrong packing. */
    if ntargets > 1
        && d.targets[..ntargets].iter().any(|t| t.gpu != 0 && t.format == GLES_SURF_RGB10_A2)
        && !(d.index_count != 0 && !d.clear_quad && super::target_keys::draw_mixed_key(d).is_ok())
    {
        glog_once!("{}", REFUSE_RGB10A2_MRT);
        return -util::ENOTSUP;
    }
    /* An RGBA32F attachment takes the pixel's four output registers
     * ([`RGBA32F_LANES`]): beside another attachment it has no per-target
     * key and would need the tile-buffer spill. Refused by name, never
     * stored from registers another attachment's colour shares. */
    let present = || d.targets[..ntargets].iter().filter(|t| t.gpu != 0);
    if present().count() > 1 && present().any(|t| t.format == GLES_SURF_RGBA32F) {
        glog_once!("{}", REFUSE_RGBA32F_MRT);
        return -util::ENOTSUP;
    }
    /* An sRGB attachment beside an integer one under a mixed key is drawn
     * as it is: its slot's halves, the PBE encoding on store
     * ([`srgb_slot_in_int_mix`]); its draw was checked against the mixed
     * key above ([`int_targets_drawn`]). An sRGB attachment beside one of
     * another format is drawn as RGBA8
     * whose PBE state encodes it ([`srgb_beside_other_as_rgba8`]). Several
     * sRGB attachments alone are drawn as RGBA8 ones whose bytes are
     * already encoded ([`srgb_targets_as_rgba8`]): a program that does not
     * encode is refused by name there -- the one-target
     * sRGB variant of a blend or a colour mask writes halves, which the RGBA8
     * attachments would take for bytes. The back end's own programs (the
     * frame's load and clear) are RGBA8's then. */
    let several_srgb;
    p.b.draw_gamma = 0;
    let d = if ntargets > 1 && srgb_slot_in_int_mix(d) {
        d
    } else if ntargets > 1
        && d.targets[..ntargets].iter().any(|t| t.gpu != 0 && gles_surf_is_srgb(t.format))
        && d.targets[..ntargets].iter().any(|t| t.gpu != 0 && !gles_surf_is_srgb(t.format))
    {
        /* An sRGB attachment beside one of another format: drawn as RGBA8
         * whose PBE state encodes on store, per render target
         * ([`srgb_beside_other_as_rgba8`]). The program writes every output
         * as the class of draw buffer 0; one of the sRGB class (the
         * encoding variant, which encodes every output, or the one-target
         * sRGB key's halves) would store the other attachments wrong. */
        let key = if d.index_count != 0 && !d.clear_quad {
            // SAFETY: the GL core's draw points `fs` at a live record or at nothing.
            unsafe { d.fs.as_ref() }.map(|fs| fs.blend_key)
        } else {
            None
        };
        if key.is_some_and(|k| shaderc::shc_blend_key_class(k) == shaderc::SHC_RT_SRGB) {
            glog_once!(
                "yakogl/pvr: draw refused: an SRGB8_ALPHA8 draw buffer 0 beside an attachment of another format \
                 (its program encodes every output)"
            );
            return -util::ENOTSUP;
        }
        let (e, gamma) = srgb_beside_other_as_rgba8(d);
        p.b.draw_gamma = gamma;
        several_srgb = e;
        &several_srgb
    } else if ntargets > 1 && d.targets[..ntargets].iter().any(|t| t.gpu != 0 && gles_surf_is_srgb(t.format)) {
        /* the program of a draw that runs one (a clear runs the back end's) */
        let key = if d.index_count != 0 && !d.clear_quad {
            // SAFETY: the GL core's draw points `fs` at a live record or at nothing.
            unsafe { d.fs.as_ref() }.map(|fs| fs.blend_key)
        } else {
            None
        };
        if key.is_some_and(|k| k != shaderc::SHC_BLEND_KEY_SRGB_ENCODED && k != shaderc::SHC_BLEND_KEY_KEEP) {
            glog_once!(
                "yakogl/pvr: draw refused: several SRGB8_ALPHA8 attachments with a blend or a colour mask (not built)"
            );
            return -util::ENOTSUP;
        }
        /* A scissored or masked colour clear is a quad whose program writes
         * pixel output 0 alone (`record_clear_quad`): the other attachments
         * would be stored from registers nothing wrote. The full clear is the
         * background object's, which writes every attachment. */
        if d.clear_quad && d.do_clear {
            glog_once!(
                "yakogl/pvr: clear refused: a scissored or masked colour clear of several SRGB8_ALPHA8 attachments"
            );
            return -util::ENOTSUP;
        }
        several_srgb = srgb_targets_as_rgba8(d);
        &several_srgb
    } else {
        d
    };
    /* A clear quad whose box misses the target clears nothing: it must not
     * open (or end) a frame either -- a frame it opened would begin with a
     * colour-load quad for nothing (see draw_box). The box is judged against
     * the whole target, as record_clear_quad draws it: a clear is not bounded
     * by the application's viewport (ES 2.0 4.2.3). */
    let clear_box_empty = || {
        let mut whole = *d;
        whole.viewport = [0, 0, d.target_w as i32, d.target_h as i32];
        draw_box(&whole).is_none()
    };
    if d.clear_quad && clear_box_empty() {
        p.b.draws_empty_box = p.b.draws_empty_box.wrapping_add(1);
        return 0;
    }
    /* A colour clear under a partial mask that reaches the background
     * object -- alone, or fused into the draw that follows it -- cannot be
     * the background clear, which writes every channel: the colour goes to
     * the masked clear quad (recorded before the draw, where GL put the
     * clear), and the frame keeps the pixels the mask leaves alone. Depth
     * and stencil stay on the background path. So does a colour clear of
     * some of several attachments, or of several where one is integer
     * ([`clear_by_target_quads`]): the quad carries the attachments it
     * clears, each drawn by a quad of its own over the frame's load. */
    /* A whole-target clear after the frame's objects: a clear quad in the
     * frame, where GL put the clear, then the draw it was fused into, if
     * any ([`clear_joins_frame`]). */
    if p.b.parked.open {
        /* before the clear is judged: a parked frame the draw takes up
         * again is the frame the clear may join */
        let rc = parked_meets_draw(p, d);
        if rc != 0 {
            return public_rc(rc);
        }
    }
    let staged = d.ds_persist && (p.b.ds_stage.holds(d.depth_id) || p.b.ds_stage.holds(d.stencil_id));
    if d.depth_texels.is_null() && !staged && clear_joins_frame(&p.b, d) {
        /* a background clear writes every bit: 0 is "not given" for both
         * masks (`GlesDraw::clear_color_mask`, `clear_stencil_write_mask`),
         * and the GL core sends a narrower mask as a clear quad already */
        let stencil_mask = match d.clear_stencil_write_mask {
            0 => 0xff,
            m => m,
        };
        let quad = GlesDraw {
            clear_quad: true,
            scissor: false,
            index_count: 0,
            clear_color_mask: match d.clear_color_mask & 0xf {
                0 => 0xf,
                m => m,
            },
            clear_stencil_write_mask: stencil_mask,
            stencil_write_mask: stencil_mask,
            stencil_back_write_mask: stencil_mask,
            /* the quad runs the clear program, not the draw's */
            vs: core::ptr::null(),
            fs: core::ptr::null(),
            ..*d
        };
        let rc = draw_one(p, &quad);
        if rc != 0 || d.index_count == 0 {
            return rc;
        }
        let draw =
            GlesDraw { do_clear: false, clear_color_mask: 0, do_clear_depth: false, do_clear_stencil: false, ..*d };
        return draw_one(p, &draw);
    }
    let partial = |m: u8| (m & 0xf) != 0 && (m & 0xf) != 0xf;
    let by_targets = clear_by_target_quads(&p.b, d);
    if d.do_clear && !d.clear_quad && (partial(d.clear_color_mask) || by_targets) {
        let mut rest = *d;
        rest.do_clear = false;
        rest.clear_color_mask = 0;
        let mut quad = *d;
        if by_targets {
            /* the attachments by name (0x80, a slot no frame has: none) */
            quad.clear_target_mask = match clear_slots(d, p.b.eot_pairs).0 {
                0 => 0x80,
                s => s,
            };
        }
        quad.clear_quad = true;
        quad.do_clear_depth = false;
        quad.do_clear_stencil = false;
        quad.scissor = false;
        quad.index_count = 0;
        /* the depth texels go into the buffer once, with the first part,
         * which opens the frame (the later parts would open another) */
        quad.depth_texels = core::ptr::null();
        let seeds = !rest.depth_texels.is_null();
        /* the depth/stencil part, and the frame, first; then the colour */
        if seeds
            || rest.do_clear_depth
            || rest.do_clear_stencil
            || !p.b.frame_open
            || frame_ends_here(&p.b, &rest, false)
        {
            let rc = draw_one(p, &GlesDraw { index_count: 0, ..rest });
            if rc != 0 {
                return rc;
            }
        }
        let rc = draw_one(p, &quad);
        if rc != 0 || rest.index_count == 0 {
            return rc;
        }
        let tail = GlesDraw { do_clear_depth: false, do_clear_stencil: false, depth_texels: core::ptr::null(), ..rest };
        return draw_one(p, &tail);
    }
    draw_one(p, d)
}

/// One draw (or clear) the GL core sent, the masked-clear split already made.
fn draw_one(p: &mut Pvr, d: &GlesDraw) -> i32 {
    /* Frame boundaries: target change or a clear after draws => new frame.
     * A clear quad is an ordinary object in the frame, not the frame's
     * background clear: it must not force a flush and must not overwrite the
     * frame's clear values. */
    let any_clear = !d.clear_quad && (d.do_clear || d.do_clear_depth || d.do_clear_stencil);
    /* depth texels the CPU wrote go into the buffer before a frame loads
     * it: such a draw always opens a frame of its own */
    let staged = d.ds_persist && (p.b.ds_stage.holds(d.depth_id) || p.b.ds_stage.holds(d.stencil_id));
    let seeds = (!d.depth_texels.is_null() || staged) && d.ds_persist;
    let ends = |b: &Backend| b.frame_open && (seeds || frame_ends_here(b, d, any_clear));
    /* each part below is a step of draw_steps.rs; record_draw times its
     * own parts, and what no lap names is BackRest */
    let mut clock = Timer::start();

    /* a frame this draw opens needs its depth/stencil buffers: made room
     * for, or the draw is refused before anything is recorded */
    if !p.b.frame_open || ends(&p.b) {
        let mut rc = ds_make_room(&mut p.b, d);
        if rc != 0 && p.b.parked.open {
            /* the parked frame holds slots: submitted, they may go */
            let _ = flush_parked(p);
            rc = ds_make_room(&mut p.b, d);
        }
        if rc != 0 {
            return rc;
        }
    }
    clock.lap(Step::BackDs);
    if ends(&p.b) {
        let rc = flush(p);
        if rc != 0 {
            return public_rc(rc);
        }
    }
    clock.lap(Step::BackFrame);
    /* the frame's depth/stencil (found now for a frame this draw opens), the
     * texels it starts from, and the refusal of a draw that uses one it
     * cannot keep, before the frame takes anything from the draw */
    let zs = if p.b.frame_open { (p.b.frame_ds, p.b.frame_s) } else { ds_resolve(&mut p.b, d) };
    if staged {
        ds_seed_staged(&mut p.b, d, zs);
    }
    if seeds {
        let rc = ds_seed_depth(&mut p.b, d, zs);
        if rc != 0 {
            return rc;
        }
    }
    let rc = ds_refuse_lost(&mut p.b, d, zs);
    if rc != 0 {
        return rc;
    }
    clock.lap(Step::BackDs);
    /* A program that writes gl_FragDepth drawn to a target with no colour
     * attachment: Mesa's pvr runs it by clearing the job's z-only render
     * (`pvr_arch_cmd_buffer.c` :1689 `job->z_only_render = ... &&
     * !has_depth_feedback`) and giving the draw the depth-feedback pass
     * (`pvr_arch_pipeline.c` :1351); this backend's z-only frame is built
     * whole from the target at flush and has no depth-feedback variant of
     * it, so the draw is refused by name here -- before the frame takes
     * anything, including a clear, from it -- rather than leave the written
     * depth unwritten. */
    // SAFETY: as in record_draw: d.fs is null (skipped here, refused there)
    // or a shader descriptor that outlives the call.
    if d.target_gpu == 0 && !d.fs.is_null() && unsafe { (*d.fs).writes_depth } != 0 {
        glog_once!("yakogl/pvr: draw refused: gl_FragDepth in a draw to a framebuffer without a colour attachment");
        return -EINVAL;
    }
    if !p.b.frame_open {
        frame_begin_with(p, d, zs);
    } else if any_clear {
        let b = &mut p.b;

        /* a clear before any draw of this frame: the frame starts from it */
        if d.do_clear {
            b.frame_cleared = true;
            b.clear_rgba = d.clear_rgba;
        }
        if d.do_clear_depth {
            b.clear_depth = d.clear_depth;
            b.load_depth = false;
            b.frame_clr[DEPTH] = Plane::cleared(d.clear_depth.to_bits());
        }
        if d.do_clear_stencil {
            b.clear_stencil = d.clear_stencil;
            b.load_stencil = false;
            b.frame_clr[STENCIL] = Plane::cleared(u32::from(d.clear_stencil));
        }
        /* the depth/stencil clear values must reach every pixel */
        let clear_float = d.do_clear && clears_by_quad(b.target_format);
        let has_ds = b.frame_ds.buf().is_some();

        if (has_ds && (d.do_clear_depth || d.do_clear_stencil)) || clear_float {
            let _ =
                record_frame_quad(p, d, false, has_ds && d.do_clear_depth, has_ds && d.do_clear_stencil, clear_float);
        }
    }
    clock.lap(Step::BackFrame);

    let writes = ds_retention::draw_writes(d);
    p.b.frame_wrote = [p.b.frame_wrote[DEPTH] || writes[DEPTH], p.b.frame_wrote[STENCIL] || writes[STENCIL]];
    if d.clear_quad {
        let rc = record_clear_quad(p, d);
        if rc == 0 {
            ds_lift_cleared(&mut p.b, d, zs);
        }
        return public_rc(rc);
    }
    /* the frame carries the background clear from here on */
    ds_lift_cleared(&mut p.b, d, zs);
    if d.index_count == 0 {
        return 0; /* clear-only: the frame carries the clear */
    }
    if d.vs.is_null() || d.fs.is_null() || d.vs_usc_gpu == 0 || d.fs_usc_gpu == 0 {
        glog_once!("pvr_backend: draw without linked shaders");
        return -EINVAL;
    }
    if !draw_is_well_formed(d) {
        glog_once!("pvr_backend: malformed draw ({} attributes, {} indices)", d.num_attribs, d.index_count);
        return -EINVAL;
    }
    let rc = public_rc(draw_sized(p, d));
    clock.lap(Step::BackRest);
    rc
}

/// A frame split in the middle of a draw: the open frame submitted and the
/// next one begun for `d`, timed as [`Step::BackFrame`].
fn split_frame(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let mut clock = Timer::start();
    let rc = flush(p);
    if rc == 0 {
        frame_begin(p, d);
    }
    clock.lap(Step::BackFrame);
    rc
}

/* ------------------------------------------------------------------------- *
 * glGenerateMipmap on the GPU
 *
 * The GL core box-filters a chain on the CPU (gl/texture.rs glGenerateMipmap)
 * unless the backend makes it (`YakoglBackend::generate_mipmap`). Here each
 * level above 0 of a 2D RGBA8 chain is one kick: a frame of its own into the
 * level, holding one full-screen quad whose fragment program
 * (tools/shaders/internal/es/mipgen.frag) samples the level above through a
 * one-level bilinear CLAMP_TO_EDGE sampler at the centre of each texel -- the
 * 2x2 box average where the level is half the one above (every level of a
 * power-of-two chain), the bilinear sample between the nearest four on a
 * NPOT chain's odd steps (ES 3.0.6 3.8.9 leaves the filter open). The kicks
 * go out in order behind the kick that rendered level 0 (the GL core hands
 * the texture over after it) and nothing is waited for -- unless the chain
 * ends in levels the GPU leaves (one texel wide with rows under them, a
 * tall image's; or small ones, `MIP_CPU_TAIL_TEXELS`, off by default): then
 * only the levels before them are drawn and waited for, and the GL core filters the tail on the CPU with
 * this same sample (gl/texture.rs `mip_step_gpu_sample`). The levels are
 * written straight into the GL core's storage at the offsets the TPU walks
 * (`mip_chain_layout`), so the GL core asks nothing back but a wait
 * (`pvr_return_mipmap_chain`) before it reads or writes them on the CPU.
 *
 * Why: glmark2's terrain (800x600, 10 levels) and refract (1600x1200, 11
 * levels) ask for their chains every frame, and the CPU filter cost them
 * 1467 and 2046 ms of GL-call time a frame on the AM62P (main
 * `e3749a25`).
 * ------------------------------------------------------------------------- */

/// One level of a 2D RGBA8 chain as the TPU walks it from level 0's address
/// and stride: `off` bytes from level 0, the GL extent `w` x `h` in the
/// top-left of a `pitch` x `rows` physical level ([`mip_chain_layout`]).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct MipLevel {
    off: u32,
    w: u32,
    h: u32,
    pitch: u32,
    rows: u32,
}

/// The first `levels` levels of the chain of a `w` x `h` RGBA8 2D texture
/// whose level 0 rows are `stride` texels apart, as the TPU walks them from
/// level 0's address (Mesa 26.2.1 pvr `pvr_image_plane_init_physical_extent`
/// and `pvr_image_plane_setup_mip_levels`, the rules gl/texture.rs
/// `chain_layout_npot` and `pot_chain_layout` lay the storage out by): the
/// physical extent is each side rounded up to a power of two, level l is
/// max(pw >> l, 1) texels a row -- a 1-wide level above a wider base one
/// texel a row, a 1-wide base pair-padded (`one_wide_level_pitch`) -- by
/// max(ph >> l, 1) rows, and each level follows the one before. `None` for
/// a size of 0, fewer than two levels, more than `out` holds, a `stride`
/// that is not level 0's pitch by that rule (a layout this backend did not
/// ask for), or offsets past u32.
fn mip_chain_layout(w: u32, h: u32, stride: u32, levels: u32, out: &mut [MipLevel]) -> Option<usize> {
    if w == 0 || h == 0 || levels < 2 || levels as usize > out.len() {
        return None;
    }
    let (pw, ph) = (w.checked_next_power_of_two()?, h.checked_next_power_of_two()?);
    let mut off: u32 = 0;
    for l in 0..levels {
        let pitch = one_wide_level_pitch(pw, pot_level_side(pw, l), true);
        let rows = pot_level_side(ph, l);
        if l == 0 && pitch != stride {
            return None;
        }
        out[l as usize] = MipLevel { off, w: pot_level_side(w, l), h: pot_level_side(h, l), pitch, rows };
        off = off.checked_add(pitch.checked_mul(rows)?.checked_mul(RGBA8_BYTES)?)?;
    }
    Some(levels as usize)
}

/// Bytes per RGBA8 texel.
const RGBA8_BYTES: u32 = 4;

/// The draw of level `dst` of the chain at `base` from level `src`
/// ([`pvr_generate_mipmap`]): a frame of its own into `dst` -- the level's
/// own pitch, a background clear so the frame loads no colour first -- with
/// one full-screen quad over the level's extent, the fragment program
/// [`PVR_INTERNAL_MIPGEN`] sampling `src` bound as a one-level
/// linear-filtered CLAMP_TO_EDGE texture at gl_FragCoord.xy / the level's
/// size (its uniform block).
///
/// The frame's target is `hwrt` wide and high -- level 1's size, for every
/// level of the chain -- and the store is clipped to the level
/// (`Backend::mip_clip`, the PBE's maxclip): the driver keeps one hardware
/// render-target set per target size and recycles a set through the
/// firmware when they run out, and a chain of nine sizes, eight times a
/// frame (glmark2's terrain), recycled one for nearly every kick (the first
/// board run, 2026-10-16: 3.7 s a frame). The tiles past the level hold the
/// background alone and store nothing.
///
/// Kept in a static of its own (`MIP_DRAW`), as the frame quad's draw is
/// kept off the stack, because [`draw_one`] mutates the backend while it
/// reads the draw. Through `draw_one`, so the frame still open (the one
/// that rendered level 0, or the level before) is submitted first. 0, or
/// the draw's error.
fn record_mip_level(p: &mut Pvr, base: u64, src: &MipLevel, dst: &MipLevel, hwrt: (u32, u32)) -> i32 {
    record_mip_levels(p, base, src, core::slice::from_ref(dst), hwrt)
}

/// [`record_mip_level`] for `dst` = levels l+1, l+2 (and l+3) of the chain
/// at `base`, drawn from level l (`src`) in one render
/// ([`pvr_backend_set_mip_three_levels`], docs/notes/pvr-mip-three-levels.md):
/// slot 0 is level l+1 as `record_mip_level` makes it, slots 1 and 2 the
/// smaller levels, each stored to its GL extent (its `GlesDrawTarget` size)
/// at its storage pitch (`Backend::mip_pitch`), by the quad's program
/// [`PVR_INTERNAL_MIPGEN3`] with (1/W, 1/H, W, H) of each level in its
/// block. One level is [`record_mip_level`]'s draw, word for word.
fn record_mip_levels(p: &mut Pvr, base: u64, src: &MipLevel, dst: &[MipLevel], hwrt: (u32, u32)) -> i32 {
    // SAFETY: single-threaded by contract; `d` is read by draw_one alone
    // until it returns, and nothing else refers to the static meanwhile.
    let d = unsafe { MIP_DRAW.get() };
    let fl = &mut p.fbload;
    let three = dst.len() > 1;
    let (block, dwords, fs_sh, fs_gpu): (*const f32, u16, *const ShcShader, u64) = if three {
        fl.mip3_u = [0.0; 12];
        for (k, l) in dst.iter().enumerate().take(3) {
            fl.mip3_u[4 * k..4 * k + 4].copy_from_slice(&[1.0 / l.w as f32, 1.0 / l.h as f32, l.w as f32, l.h as f32]);
        }
        (fl.mip3_u.as_ptr(), 12, &fl.mip3_fs_sh, p.b.mipgen3_fs.gpu)
    } else {
        fl.mip_scale = [1.0 / dst[0].w as f32, 1.0 / dst[0].h as f32];
        (fl.mip_scale.as_ptr(), 2, &fl.mip_fs_sh, p.b.mipgen_fs.gpu)
    };
    let vs_sh: *const ShcShader = &fl.vs_sh;
    let dst0 = &dst[0];

    /* the frame this draw opens clips its store to the level */
    p.b.mip_clip = (dst0.w, dst0.h);
    *d = GlesDraw::ZERO;
    d.target_gpu = base.wrapping_add(dst0.off as u64);
    d.target_w = hwrt.0.max(dst0.w);
    d.target_h = hwrt.1.max(dst0.h);
    d.target_pitch = dst0.pitch;
    d.target_format = GLES_SURF_RGBA8888;
    if three {
        /* the smaller levels: slots 1 and 2, their extents and pitches */
        let m = dst.len().min(3);
        d.num_targets = m as u8;
        d.targets[0] = GlesDrawTarget {
            gpu: d.target_gpu,
            w: d.target_w,
            h: d.target_h,
            format: GLES_SURF_RGBA8888,
            out_shift: 0,
        };
        for (k, l) in dst.iter().enumerate().take(m).skip(1) {
            d.targets[k] = GlesDrawTarget {
                gpu: base.wrapping_add(l.off as u64),
                w: l.w,
                h: l.h,
                format: GLES_SURF_RGBA8888,
                out_shift: 0,
            };
            p.b.mip_pitch[k] = l.pitch;
        }
    }
    d.target_alpha_bits = 8; /* the sampled alpha, as the CPU filter averages it */
    /* the frame's background clear: the quad covers every pixel, so the
     * colour never shows, and the frame loads nothing first */
    d.do_clear = true;
    d.clear_color_mask = 0xf;
    d.prim = GLES_PRIM_TRIANGLES;
    d.index_count = 6;
    d.vs = vs_sh;
    d.fs = fs_sh;
    d.vs_usc_gpu = p.b.fbload_vs.gpu;
    d.fs_usc_gpu = fs_gpu;
    d.attribs[0] =
        GlesAttrib { vi_reg: 0, components: 4, stride: 16, buffer_gpu: p.b.fbload_quad.gpu, ..GlesAttrib::ZERO };
    d.num_attribs = 1;
    d.vs_output_size_dwords = 4;
    d.textures[0] = GlesTextureBind {
        unit: 0,
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: base.wrapping_add(src.off as u64),
        width: src.w,
        height: src.h,
        stride_texels: src.pitch,
        bytes: src.pitch.wrapping_mul(src.rows).wrapping_mul(RGBA8_BYTES),
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 0,
        mip_levels: 1,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        ..GlesTextureBind::ZERO
    };
    d.num_textures = 1;
    d.viewport = [0, 0, dst0.w as i32, dst0.h as i32];
    d.depth_range = [0.0, 1.0];
    d.depth_func = GLES_CMP_ALWAYS;
    d.fs_uniform_cpu = block as *const c_void;
    d.fs_uniform_dwords = dwords;
    d.color_write = true;
    d.color_mask = 0xf;
    d.line_width = 1.0;
    let rc = draw_one(p, d);
    /* the clip lives for this draw alone: a draw refused before it opened
     * its frame must not clip the next unrelated frame's store */
    p.b.mip_clip = (0, 0);
    p.b.mip_pitch = [0; PVR_BACKEND_MAX_RT as usize];
    rc
}

/// [`record_mip_level`]'s draw: all-zero is a valid `GlesDraw` (integers,
/// floats, bools, null pointers), as `PVR` is.
static MIP_DRAW: Global<GlesDraw> = Global::zeroed();

/// The levels of a chain the GPU draws are those over this many texels, and
/// level 1 always; the GL core filters the rest on the CPU with the GPU's
/// filter (gl/texture.rs `mip_step_gpu_sample`) once they completed.
///
/// Why: a kick costs about a millisecond on the AM62P however little it
/// draws (the firmware's take-up between post and geometry done, issue #42),
/// and glmark2's terrain made 43 of its 53 kicks a frame here, one a level of
/// five chains: levels of 3x2 texels cost what 400x300 did. Above 64x64 the
/// GPU keeps the levels whose CPU reads would cost more than a kick (level 1
/// of 800x600 is 469 KiB); below, the tail of a 10-level chain is under
/// 10 KiB. Terrain's 800x600 chain keeps levels 1..=3 (400x300 to 100x75,
/// every one an even step), its 256x256 chain level 1.
///
/// Off by default (`Backend::mip_cpu_tail`): on the AM62P (2026-11-01,
/// gl_test case 216 mipchains) the prefix cut the kicks a frame from 40 to
/// 15 but took the frame from 46.15 to 82.95 ms, and glmark2 terrain from
/// 83 to 124 ms. Each prefix call spent 15.4 ms in the wait for its pass
/// and its 3 level kicks (queued, a kick costs about 1.15 ms) and 7.9 ms in
/// the CPU tail, whose byte reads of the non-cacheable carve-out are DRAM
/// accesses each (the timing build of 2026-10-29). It comes back when a wait
/// for a kick costs what a queued kick does.
const MIP_CPU_TAIL_TEXELS: u32 = 64 * 64;

/// The last level of the chain `lv` (`n` levels) the GPU draws
/// ([`MIP_CPU_TAIL_TEXELS`] when `tail`): 1 at least, `n` - 1 when every
/// level is large or without `tail`.
fn mip_gpu_last(lv: &[MipLevel], n: usize, tail: bool) -> usize {
    (1..n).take_while(|&l| !tail || l == 1 || lv[l].w * lv[l].h > MIP_CPU_TAIL_TEXELS).last().unwrap_or(1)
}

/// Upload [`PVR_INTERNAL_MIPGEN3`] the first time a chain asks for it
/// (`Backend::mipgen3_fs`). False when the upload fails: the chain is then
/// drawn a kick a level.
fn mip3_program(b: &mut Backend) -> bool {
    if !b.mipgen3_fs.impl_.is_null() {
        return true;
    }
    if upload_words(&mut b.mipgen3_fs, internal_words(internal(PVR_INTERNAL_MIPGEN3))) != 0 {
        glog_once!("pvr_backend: the three-levels mipmap program did not upload; a kick a level");
        b.mipgen3_fs = OsalGpuMem::ZERO;
        return false;
    }
    true
}

/// How long the pending transfer chain is waited for once the render kick it
/// runs after has completed (`Backend::tq_wait`): a chain is at most twelve
/// blits of well under a millisecond each.
#[cfg(feature = "pvr-tq-mipmap")]
const TQ_WAIT_US: u32 = 2_000_000;

/// The render kick that follows a chain on the transfer queue waits for it
/// on the GPU, not the CPU (feature `pvr-tq-fence`, not a default feature;
/// Kconfig `YAKOGL_DRV_GPU_PVR_TQ_FENCE`, default n; issue #1199):
/// [`Backend::tq_fence_kick`] in place of [`Backend::tq_settle`] in
/// [`flush_frame`]. False: every kick waits for the chains before it on the
/// CPU.
#[cfg(feature = "pvr-tq-mipmap")]
const TQ_FENCE: bool = cfg!(feature = "pvr-tq-fence");

/// The chains in flight the back end keeps ([`Backend::tq`]). glmark2
/// terrain queues five a frame; a chain more waits on the CPU for the ones
/// before it ([`mip_chain_tq`]), which also bounds what the driver's
/// transfer ring holds.
#[cfg(feature = "pvr-tq-mipmap")]
const TQ_CHAINS: usize = 8;

/// One chain on the transfer queue: the texture, the transfer fence of its
/// last blit and the render kick it runs after.
#[cfg(feature = "pvr-tq-mipmap")]
#[derive(Clone, Copy, Default)]
struct TqChain {
    base_gpu: u64,
    fence: u32,
    after: i64,
}

/// The chain `lv` of the texture at `base_gpu` on the transfer queue
/// (feature `pvr-tq-mipmap`, not a default feature; Kconfig
/// `YAKOGL_DRV_GPU_PVR_TQ_MIPMAP`, on by default for the AM62P's Zephyr
/// images; issue #1199 candidate 8, docs/notes/pvr-tq-mipmap.md): one
/// TQ_3D blit a level instead of one render kick a level, all queued by one
/// OSAL query ([`osal::OSAL_QUERY_PVR_TQ_CHAIN`]) behind the last render
/// kick submitted -- the open frame, which rendered level 0 if anything
/// did, is submitted first -- and not waited for. The chain is then part of
/// that kick: `completed_fence` does not report the kick complete before
/// the chain, a wait for it waits for the chain, and [`flush`] submits no
/// later kick before the chain has completed.
///
/// False, and nothing queued, when the platform does not take the chain (no
/// such query, a chain the driver refuses, no room yet), before the first
/// render kick (the chain needs a kick to belong to), or after a chain that
/// did not complete: the caller then draws the chain with render kicks, and
/// the flush made here is the one its first level's draw would have made.
///
/// Without `submit_open` the open frame stays open: a chain that was left
/// pending at its glGenerateMipmap (feature `pvr-lazy-chain`,
/// [`lazy_build`]) reads level 0 as the kicks submitted so far leave it,
/// and the frame being recorded may be the one that writes it next.
#[cfg(feature = "pvr-tq-mipmap")]
fn mip_chain_tq(p: &mut Pvr, base_gpu: u64, lv: &[MipLevel], submit_open: bool) -> bool {
    if p.b.tq_dead || lv.len() > osal::OSAL_PVR_TQ_MAX_LEVELS {
        return false;
    }
    let Some(query) = osal::ops().and_then(|o| o.query) else {
        return false;
    };
    if submit_open && flush(p) != 0 {
        return false;
    }
    let after = p.b.last_fence;
    if after <= 0 {
        return false;
    }
    /* room for one more chain in flight: else the ones before it are waited
     * for (only with `pvr-tq-fence`: without it none is in flight here) */
    if p.b.tq_n == TQ_CHAINS {
        p.b.tq_reap();
        if p.b.tq_n == TQ_CHAINS {
            p.b.tq_settle();
        }
        if p.b.tq_dead {
            return false;
        }
    }
    let mut c =
        osal::OsalPvrTqChain { base_gpu, levels: lv.len() as u32, after: driver_fence(after), ..Default::default() };
    for (o, l) in c.lv.iter_mut().zip(lv) {
        *o = osal::OsalPvrTqLevel { off: l.off, w: l.w, h: l.h, pitch: l.pitch, rows: l.rows };
    }
    let mut ask = || {
        // SAFETY: `c` is what OSAL_QUERY_PVR_TQ_CHAIN takes, and its size.
        unsafe {
            query(
                osal::OSAL_QUERY_PVR_TQ_CHAIN,
                &mut c as *mut osal::OsalPvrTqChain as *mut c_void,
                size_of::<osal::OsalPvrTqChain>(),
            )
        }
    };
    let mut rc = ask();
    /* no room yet behind the chains still in flight (only with
     * `pvr-tq-fence`): they are waited for, and the chain asked once more */
    if TQ_FENCE && rc == -EBUSY && p.b.tq_n != 0 {
        p.b.tq_settle();
        if p.b.tq_dead {
            return false;
        }
        rc = ask();
    }
    if rc != 0 {
        glog_once!("pvr_backend: the transfer queue did not take a mipmap chain ({}): render kicks", rc);
        return false;
    }
    let b = &mut p.b;
    b.tq_queued(TqChain { base_gpu, fence: c.fence, after });
    b.mip_fence = after;
    glog_once!("pvr_backend: mipmap chains go to the transfer queue ({} levels after kick {})", lv.len(), after);
    #[cfg(feature = "pvr-lazy-chain")]
    super::lazy_chain::tq_took();
    true
}

/// [`pvr_generate_mipmap`]: the levels drawn -- `None` the whole chain, its
/// last kick in flight; `Some(n)` levels 1 ..= n, every kick of them
/// complete -- or why the chain is left to the GL core.
fn mip_chain_gpu(p: &mut Pvr, t: &GlesTextureBind, levels: u32) -> Result<Option<usize>, &'static str> {
    let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
    let (n, last) = mip_chain_plan(&p.b, t, levels, &mut lv)?;
    /* the chain, or a tall image's prefix, as transfer-queue blits, when the
     * build has them and the platform takes it; else the render kicks, as
     * without */
    #[cfg(feature = "pvr-tq-mipmap")]
    if (last + 1 == n || !p.b.mip_cpu_tail) && mip_chain_tq(p, t.base_gpu, &lv[..=last], true) {
        return mip_chain_end(p, last, n);
    }
    mip_chain_kicks(p, t, &lv, last, n)
}

/// What [`mip_chain_gpu`] draws of the chain of `levels` levels of `t`: its
/// layout in `lv`, the levels the GPU can draw (`n`: up to the first level
/// the PBE cannot write) and the last of them it does draw (`last`), or why
/// the chain is left to the GL core. Nothing is recorded or submitted.
fn mip_chain_plan(
    b: &Backend,
    t: &GlesTextureBind,
    levels: u32,
    lv: &mut [MipLevel; CAP_MIP_LEVELS],
) -> Result<(usize, usize), &'static str> {
    if t.format != GLES_TEXFMT_RGBA8 || t.bgra != 0 {
        return Err("not a plain RGBA8 texture");
    }
    if t.type_ != GLES_TEXTYPE_2D || t.layers > 1 {
        return Err("not a 2D texture");
    }
    /* the GENERAL heap's u32 offsets, as the driver's pool maps them: a
     * texture over 256 KiB sits in the top region, at a heap offset of 1 GiB
     * (TOP_VA, driver/rust/src/gpu/pvr/mem.rs) plus its carve-out offset --
     * every chain glmark2 asks for is there (the first board run of this
     * path refused them all under a 1 GiB window, 2026-10-16) */
    if t.base_gpu < HEAP_GENERAL_BASE || t.base_gpu - HEAP_GENERAL_BASE > u64::from(u32::MAX) {
        return Err("an image address outside the heap");
    }
    if b.mipgen_fs.impl_.is_null() {
        return Err("no mipmap program");
    }
    let n = mip_chain_layout(t.width, t.height, t.stride_texels, levels, lv)
        .ok_or("a chain layout this backend does not walk")?;
    /* the PBE writes rows in pixel pairs (`pbe_reg_words` linestride): a
     * level one texel a row with rows under it cannot be its target. The
     * GPU stops before the first such level (a tall image has one near the
     * end of its chain) and the GL core filters from there; level 1 being
     * one (2x128) leaves the whole chain to it */
    let end = (1..n).find(|&l| !lv[l].pitch.is_multiple_of(2) && lv[l].rows > 1).unwrap_or(n);
    if end == 1 {
        return Err("a level one texel wide above a taller tail: the PBE writes pixel pairs");
    }
    Ok((n, mip_gpu_last(&lv[..], end, b.mip_cpu_tail)))
}

/// Levels 1 ..= `last` of the chain `lv` (`n` levels) of `t` with render
/// kicks, one a level (or three levels a render), all submitted: the rest
/// of [`mip_chain_gpu`] when the transfer queue does not take the chain.
fn mip_chain_kicks(
    p: &mut Pvr,
    t: &GlesTextureBind,
    lv: &[MipLevel; CAP_MIP_LEVELS],
    last: usize,
    n: usize,
) -> Result<Option<usize>, &'static str> {
    /* the render kicks below read and write what a chain still on the
     * transfer queue may write: it is waited for on the CPU (with
     * `pvr-tq-fence`; without it none is in flight once a kick is out) */
    #[cfg(feature = "pvr-tq-mipmap")]
    if TQ_FENCE {
        p.b.tq_settle();
    }
    /* three levels a render: only on the all-GPU arm (path B's prefix keeps
     * a kick a level), and only with the program uploaded */
    let three = last + 1 == n && MIP_THREE_LEVELS.load(core::sync::atomic::Ordering::Relaxed) && mip3_program(&mut p.b);
    let mut l = 1;
    while l <= last {
        /* level 1 alone, then up to three levels from the one above them */
        let m = if three && l > 1 { (last + 1 - l).min(3) } else { 1 };
        let hwrt = (lv[1].w, lv[1].h);
        let rc = if m == 1 {
            record_mip_level(p, t.base_gpu, &lv[l - 1], &lv[l], hwrt)
        } else {
            record_mip_levels(p, t.base_gpu, &lv[l - 1], &lv[l..l + m], hwrt)
        };
        l += m;
        if rc != 0 {
            /* the levels recorded so far may be in flight, and the CPU
             * filter is about to rewrite them: wait them out first */
            let _ = flush(p);
            let last = p.b.last_fence;
            let _ = p.b.wait_fence(last, osal::OSAL_WAIT_SITE_MIP_ERR);
            return Err("a level's draw was refused");
        }
    }
    if flush(p) != 0 {
        let last = p.b.last_fence;
        let _ = p.b.wait_fence(last, osal::OSAL_WAIT_SITE_MIP_ERR);
        return Err("the chain's last kick did not submit");
    }
    p.b.mip_fence = p.b.last_fence;
    let made = p.b.mip_fence;
    p.b.chain_made(t.base_gpu, made);
    mip_chain_end(p, last, n)
}

/// [`mip_chain_gpu`]'s answer for a chain of `n` levels whose levels 1 ..=
/// `last` are submitted, `Backend::mip_fence` naming them: `None` when that
/// is all of them, else the prefix, waited for.
fn mip_chain_end(p: &mut Pvr, last: usize, n: usize) -> Result<Option<usize>, &'static str> {
    if last + 1 == n {
        return Ok(None);
    }
    /* the GL core filters the tail from level `last` on the CPU: it must be
     * in the storage first */
    let fence = p.b.mip_fence;
    if p.b.wait_fence(fence, osal::OSAL_WAIT_SITE_MIP_TAIL) != 0 {
        return Err("the chain's kicks did not complete");
    }
    Ok(Some(last))
}

/// glGenerateMipmap's chain of `t` is left pending (feature
/// `pvr-lazy-chain`, not a default feature; Kconfig
/// `YAKOGL_DRV_GPU_PVR_LAZY_CHAIN`, default n; issue #1199,
/// docs/notes/lazy-mip-chain.md; the state and the rules are
/// lazy_chain.rs's): true, and the answer to the GL core is "the whole
/// chain". Only a chain the transfer queue would take whole -- the plan of
/// [`mip_chain_gpu`] draws every level, the queue is alive and has taken a
/// chain before, a render kick exists for the chain to run after. The open
/// frame is submitted first, as [`mip_chain_tq`] submits it: level 0 at this
/// call is what the kicks submitted so far leave, and stays that until a
/// kick that writes the texture is submitted, which builds the chain first
/// ([`lazy_frame_submits`]).
///
/// A chain of the same texture still pending was dropped before this
/// ([`pvr_generate_mipmap`]), whatever is answered here.
#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
fn lazy_record(p: &mut Pvr, t: &GlesTextureBind, levels: u32) -> bool {
    use super::lazy_chain;
    let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
    let Ok((n, last)) = mip_chain_plan(&p.b, t, levels, &mut lv) else {
        return false;
    };
    let takes = last + 1 == n
        && n <= osal::OSAL_PVR_TQ_MAX_LEVELS
        && !p.b.tq_dead
        && lazy_chain::tq_seen()
        && osal::ops().is_some_and(|o| o.query.is_some());
    if !takes || flush(p) != 0 || p.b.last_fence <= 0 {
        return false;
    }
    lazy_chain::record(t, levels)
}

/// Does a frame not yet submitted (the one being recorded, or the parked
/// one) render into the storage `[base, end)`?
#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
fn lazy_writer_open(b: &Backend, base: u64, end: u64) -> bool {
    let holds = |gpu: u64| gpu != 0 && (base..end).contains(&gpu);
    let open = b.frame_open
        && (holds(b.target_gpu)
            || b.targets[..(b.num_targets as usize).min(b.targets.len())].iter().any(|t| holds(t.gpu)));
    let f = &b.parked;
    let parked = f.open
        && (holds(f.target_gpu)
            || f.targets[..(f.num_targets as usize).min(f.targets.len())].iter().any(|t| holds(t.gpu)));
    open || parked
}

/// Build the pending chain of the texture whose storage holds `gpu`, if
/// there is one (lazy_chain.rs says when): on the transfer queue, behind
/// the last kick submitted and with no frame submitted for it -- level 0 is
/// then what it was at the glGenerateMipmap call, since no kick that writes
/// the texture went out meanwhile ([`lazy_frame_submits`]).
///
/// A queue that refuses the chain after all (it died, or the driver has no
/// room even after a wait): render kicks, as [`mip_chain_gpu`] falls back,
/// unless a frame not yet submitted writes the texture -- those kicks would
/// submit it first. Then the kicks submitted are waited for and the levels
/// are filtered on the CPU from level 0 (`lazy_chain::filter_cpu`), a valid
/// chain of the right level 0, though not the GPU's bytes.
///
/// `upto` is the highest level to build (`lazy_chain::ALL`: every one; a
/// level below the last only with the feature `pvr-chain-levels`, Kconfig
/// `YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS`, default n). The chain then stays
/// pending with the levels it has, and a later call makes the next ones
/// from the highest of them, which the blits queued before have written by
/// then: the transfer queue runs in order. A queue that refuses some levels
/// gets none: every level still missing is made the other way, so no chain
/// of the texture is pending while kicks render its levels.
#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
fn lazy_build(p: &mut Pvr, gpu: u64, upto: u32) {
    use super::lazy_chain;
    let Some((t, levels, from, to)) = lazy_chain::take(gpu, upto) else {
        return;
    };
    let (from, to) = (from as usize, to as usize);
    /* a twiddled copy of the texture holds the old levels */
    #[cfg(feature = "pvr-twiddled-maps")]
    super::twiddled_copy::chain_made(t.base_gpu, held_free);
    let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
    let (n, last) = match mip_chain_plan(&p.b, &t, levels, &mut lv) {
        Ok(plan) => plan,
        Err(why) => {
            /* not reached: the plan held when the chain was recorded */
            glog!("pvr_backend: a pending mipmap chain cannot be built ({}): its levels are stale", why);
            lazy_chain::finish(t.base_gpu, 0);
            return;
        }
    };
    let to = to.min(last);
    if from >= to {
        /* not reached: the plan's last level is the chain's */
        lazy_chain::finish(t.base_gpu, 0);
        return;
    }
    if from == 0 {
        p.b.mip_chains = p.b.mip_chains.wrapping_add(1);
    }
    if mip_chain_tq(p, t.base_gpu, &lv[from..=to], false) {
        return;
    }
    /* refused: levels `from` + 1 ..= `last`, with level `from` as their
     * level 0 */
    lazy_chain::finish(t.base_gpu, (last - to) as u32);
    let (lv, last, n) = if from == 0 {
        (lv, last, n)
    } else {
        let mut rest = [MipLevel::default(); CAP_MIP_LEVELS];
        rest[..=last - from].copy_from_slice(&lv[from..=last]);
        (rest, last - from, last - from + 1)
    };
    if !lazy_writer_open(&p.b, t.base_gpu, t.base_gpu.saturating_add(u64::from(t.bytes))) {
        if let Err(why) = mip_chain_kicks(p, &t, &lv, last, n) {
            glog!("pvr_backend: a pending mipmap chain was not drawn ({}): its levels are stale", why);
        }
        return;
    }
    let fence = p.b.last_fence;
    let waited = p.b.wait_fence(fence, osal::OSAL_WAIT_SITE_SETTLE) == 0;
    let mut at = [lazy_chain::Level::default(); CAP_MIP_LEVELS];
    for (o, l) in at.iter_mut().zip(&lv[..=last]) {
        *o = lazy_chain::Level { off: l.off, w: l.w, h: l.h, pitch: l.pitch };
    }
    if !waited || !lazy_chain::filter_cpu(&t, &at[..=last]) {
        glog!("pvr_backend: a pending mipmap chain could not be made before its level 0 is rendered again: its levels are stale");
    }
}

/// The frame being recorded is about to be submitted: a pending chain of a
/// texture it renders into (any level of it) is built first, from level 0
/// as it still is.
#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
fn lazy_frame_submits(p: &mut Pvr) {
    if !super::lazy_chain::any() {
        return;
    }
    let n = (p.b.num_targets as usize).min(p.b.targets.len());
    let mut gpus = [0u64; PVR_BACKEND_MAX_RT as usize + 1];
    gpus[0] = p.b.target_gpu;
    for (o, t) in gpus[1..].iter_mut().zip(&p.b.targets[..n]) {
        *o = t.gpu;
    }
    for gpu in gpus {
        if gpu != 0 {
            lazy_build(p, gpu, super::lazy_chain::ALL);
        }
    }
}

/// A draw arrives: the pending chain of each texture it samples is built
/// first, unless every look-up of it in this draw is proven to read level 0
/// alone (`lazy_chain::draw_needs`); with the feature `pvr-chain-levels`,
/// up to the highest level a look-up of it in this draw can read, and not
/// at all when that level is built.
#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
fn lazy_draw(p: &mut Pvr, d: &GlesDraw) {
    while let Some((gpu, upto)) = super::lazy_chain::draw_needs(d) {
        lazy_build(p, gpu, upto);
    }
}

/// glGenerateMipmap on the 2D texture `b` describes, whose storage holds a
/// chain of `levels` levels (`YakoglBackend::generate_mipmap`): a plain
/// RGBA8 2D texture at a heap address gets its levels 1.. drawn on the GPU
/// ([`mip_chain_gpu`], one kick per level, every kick submitted before this
/// returns) and the answer is 1: the GL core filters nothing. A chain with a
/// 1-wide level above a taller tail (the PBE's pixel pairs: a tall image) has
/// the levels before it drawn, 1 ..= n, waited for, and the answer is `2 + n`:
/// the GL core filters the tail with the GPU's filter. So it is for a chain
/// with levels of [`MIP_CPU_TAIL_TEXELS`] or fewer under `mip_cpu_tail`. 0 -- the GL
/// core's CPU box filter, as before -- for any other texture (another
/// format, B,G,R,A, a cube or array layer, an address outside the heap), a
/// chain whose layout this backend does not walk (`mip_chain_layout`), a
/// chain whose level 1 is already such a 1-wide one (2x128), a
/// level's draw refused (the kicks recorded so far are waited for, since the
/// CPU filter rewrites their levels), or a backend that is not running.
/// Logged once with the reason, and counted.
///
/// # Safety
/// `b` is null or points at a binding that outlives the call.
pub unsafe extern "C" fn pvr_generate_mipmap(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    // SAFETY: the caller's contract.
    let Some(t) = (unsafe { b.as_ref() }) else { return 0 };
    if !p.b.inited {
        return 0;
    }
    /* a twiddled copy of the texture holds the old levels */
    #[cfg(feature = "pvr-twiddled-maps")]
    super::twiddled_copy::chain_made(t.base_gpu, held_free);
    /* a chain of the texture still pending is dropped: nothing saw its
     * levels, and this call makes every one of them again (before the
     * flushes below, which would build it for a frame that renders level 0) */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    super::lazy_chain::superseded(t.base_gpu);
    /* the levels are drawn from level 0, which a parked frame may render:
     * it goes first, as the target change submits the frame being recorded */
    let rc = flush_parked(p);
    if rc != 0 {
        glog_once!("pvr_backend: the parked frame did not submit ({}) before a mipmap chain", rc);
    }
    /* a chain the transfer queue would take is left pending: built before
     * the first use that can see a level above 0, or never */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    if lazy_record(p, t, levels) {
        return 1;
    }
    match mip_chain_gpu(p, t, levels) {
        Ok(drawn) => {
            p.b.mip_chains = p.b.mip_chains.wrapping_add(1);
            if p.b.mip_chains == 1 {
                glog!(
                    "pvr_backend: the GPU made levels 1..={} of the {}-level chain of a {}x{} texture, the GL core the rest",
                    drawn.unwrap_or(levels as usize - 1),
                    levels,
                    t.width,
                    t.height
                );
            }
            match drawn {
                None => 1,
                Some(n) => 2 + n as i32,
            }
        }
        Err(why) => {
            p.b.mip_chains_refused = p.b.mip_chains_refused.wrapping_add(1);
            if p.b.mip_chains_refused == 1 {
                glog!(
                    "pvr_backend: the {}-level chain of a {}x{} texture (format {}) is left to the CPU: {}",
                    levels,
                    t.width,
                    t.height,
                    t.format,
                    why
                );
            }
            0
        }
    }
}

/// The GL core is about to read or write levels 1.. of a texture on the CPU
/// whose last glGenerateMipmap this backend made (`YakoglBackend::
/// return_mipmap_chain`): the levels are in the storage already, written by
/// the chain's kicks, so the wait for the last of them is all there is.
///
/// # Safety
/// `b` is null or points at a binding that outlives the call.
pub unsafe extern "C" fn pvr_return_mipmap_chain(_b: *const GlesTextureBind, _levels: u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited {
        return;
    }
    /* a chain still pending is built now: the CPU is about to read or write
     * a level of the texture */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    // SAFETY: the caller's contract.
    if let Some(t) = unsafe { _b.as_ref() } {
        lazy_build(p, t.base_gpu, super::lazy_chain::ALL);
    }
    let b = &mut p.b;
    if b.mip_fence == 0 {
        return;
    }
    let fence = b.mip_fence;
    if b.wait_fence(fence, osal::OSAL_WAIT_SITE_SETTLE) != 0 {
        glog_once!("pvr_backend: the kicks that made a mipmap chain did not complete: the CPU reads what they left");
    }
}

/// The GPU mipmap chains made, and asked for but left to the CPU, since the
/// backend started ([`pvr_generate_mipmap`]).
///
/// # Safety
/// `made` and `refused` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_mip_chains(made: *mut u32, refused: *mut u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    // SAFETY: null or valid, per the contract above.
    unsafe {
        if !made.is_null() {
            *made = b.mip_chains;
        }
        if !refused.is_null() {
            *refused = b.mip_chains_refused;
        }
    }
}

/// Primitives one instance of this draw puts through the tiler.
fn draw_prims(d: &GlesDraw) -> u32 {
    let n = match d.prim {
        GLES_PRIM_TRI_STRIP | GLES_PRIM_TRI_FAN => d.index_count.saturating_sub(2),
        GLES_PRIM_LINES => d.index_count / 2,
        GLES_PRIM_LINE_STRIP => d.index_count.saturating_sub(1),
        _ => d.index_count / 3,
    };
    if n != 0 {
        n
    } else {
        1
    }
}

/// Move every per-instance attribute on to instance `first`: the stream the
/// PDS DMAs is addressed by the instance number, which starts at 0 again in
/// each chunk, so the chunk's base has to move instead.
///
/// The offsets are computed with checked arithmetic (the C wraps them): an
/// attribute whose base would leave its object is emptied rather than handed
/// to the GPU as a wild address.
fn attribs_advance_instances(dd: &mut GlesDraw, first: u32) {
    if first == 0 {
        return;
    }
    for a in dd.attribs[..dd.num_attribs as usize].iter_mut() {
        if a.per_instance == 0 {
            continue;
        }
        let Some(skip) = first.checked_mul(a.stride) else {
            a.cpu_bytes = 0;
            a.offset = u32::MAX;
            continue;
        };
        if !a.cpu.is_null() {
            if skip as usize > a.cpu_bytes as usize {
                a.cpu_bytes = 0;
                continue;
            }
            // SAFETY: `skip <= cpu_bytes`, so the new base is inside the
            // staged copy (or one past its end, which `cpu_bytes = 0` makes
            // unreadable).
            a.cpu = unsafe { (a.cpu as *const u8).add(skip as usize) } as *const c_void;
            a.cpu_bytes -= skip;
        } else {
            a.offset = a.offset.saturating_add(skip);
        }
    }
}

/// The PDS temps the vertex program takes for streams of these divisors, in
/// stream order (0 or 1: no divide), counted the way Mesa's
/// pvr_pds_get_temps() allocates them in pvr_pds_vertex_shader(): IR0 and
/// IR1, then two temps on a 64-bit boundary for a multiply (a divisor that
/// is not a power of two), one for a shift (a power of two). The generator
/// refuses a program above [`PDS_VERTEX_MAX_TEMPS`] (Mesa only asserts it):
/// 15 streams of odd divisors take 32, 16 take 34.
pub fn pds_vertex_temps(divisors: impl IntoIterator<Item = u32>) -> u32 {
    divisors.into_iter().fold(2, |next, d| match d {
        0 | 1 => next,
        d if d.is_power_of_two() => next + 1,
        _ => ((next + 1) & !1) + 2,
    })
}

/// Whether the vertex program of `d` could need more than Mesa's PDS temps:
/// the count of its attributes as streams in vi register order, the order
/// the vertex fetch builds them in. Coalescing only removes streams, and
/// removing one never raises the count (each allocation is monotone in
/// where it starts), so this bounds the program's real need. Public for the
/// host tests (tests/es3_pvr_divisor_pds_many.rs).
#[cfg(feature = "pvr-instance-divisor")]
pub fn instance_divides_overrun_temps(d: &GlesDraw) -> bool {
    let n = d.num_attribs as usize;
    if n > PVR_PDS_VERTEX_MAX_STREAMS as usize {
        return false; /* refused by the vertex fetch */
    }
    let mut order = [0u8; PVR_PDS_VERTEX_MAX_STREAMS as usize];
    for (i, o) in order[..n].iter_mut().enumerate() {
        *o = i as u8;
    }
    for i in 1..n {
        /* the vertex fetch's insertion sort by vi_reg */
        let k = order[i];
        let mut j = i;

        while j > 0 && d.attribs[order[j - 1] as usize].vi_reg > d.attribs[k as usize].vi_reg {
            order[j] = order[j - 1];
            j -= 1;
        }
        order[j] = k;
    }
    pds_vertex_temps(order[..n].iter().map(|&o| stream_divisor(&d.attribs[o as usize]))) > PDS_VERTEX_MAX_TEMPS
}

/// Turn every per-instance attribute of `dd` into a constant one (per vertex,
/// stride 0) holding its element for `instance`: instance / divisor, the
/// element the PDS would have fetched. The offsets are checked as in
/// [`attribs_advance_instances`]. Public for the host tests.
#[cfg(feature = "pvr-instance-divisor")]
pub fn attribs_flatten_instance(dd: &mut GlesDraw, instance: u32) {
    for a in dd.attribs[..dd.num_attribs as usize].iter_mut() {
        if a.per_instance == 0 {
            continue;
        }
        let elem = instance / u32::from(a.divisor.max(1));
        match elem.checked_mul(a.stride) {
            None => {
                a.cpu_bytes = 0;
                a.offset = u32::MAX;
            }
            Some(skip) if !a.cpu.is_null() => {
                if skip as usize > a.cpu_bytes as usize {
                    a.cpu_bytes = 0;
                } else {
                    // SAFETY: `skip <= cpu_bytes`: inside the staged copy (or
                    // one past its end, which `cpu_bytes = 0` makes unread).
                    a.cpu = unsafe { (a.cpu as *const u8).add(skip as usize) } as *const c_void;
                    /* one element is read: copy no more into the arena */
                    a.cpu_bytes = (a.cpu_bytes - skip).min(a.components as u32 * 4);
                }
            }
            Some(skip) => a.offset = a.offset.saturating_add(skip),
        }
        a.per_instance = 0;
        a.divisor = 0;
        a.stride = 0;
    }
}

/// A draw whose instance divides need more PDS temps than Mesa's block holds
/// ([`instance_divides_overrun_temps`]: 16 streams of odd divisors, or 16
/// with a mix that pads to more than 32), drawn instance by instance with its
/// per-instance attributes as constants, as the GL core draws divisors above
/// `max_instance_divisor` (src/gl/draw.rs draw_instanced): no stream divides,
/// gl_InstanceID is the draw's base plus the instance (GlesDraw::instance_id,
/// fix P1). The clear goes with the first instance only.
#[cfg(feature = "pvr-instance-divisor")]
fn draw_instances_flattened(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let inst = if d.instance_count != 0 { d.instance_count } else { 1 };

    for i in 0..inst {
        let mut dd = *d;

        if i > 0 {
            dd.do_clear = false;
            dd.do_clear_depth = false;
            dd.do_clear_stencil = false;
        }
        dd.instance_count = 1;
        let instance = d.instance_id.wrapping_add(i);
        dd.instance_id = instance;
        attribs_flatten_instance(&mut dd, instance);
        let rc = draw_sized(p, &dd);
        if rc != 0 {
            return rc;
        }
    }
    0
}

/// Record the draw, splitting the frame when it alone would tile more than a
/// kick's parameter buffer holds. An instanced draw splits by instances; a
/// single non-instanced draw that big goes through whole (nothing here can
/// slice an index list without breaking strips and fans).
fn draw_sized(p: &mut Pvr, d: &GlesDraw) -> i32 {
    #[cfg(feature = "pvr-instance-divisor")]
    if instance_divides_overrun_temps(d) {
        return draw_instances_flattened(p, d);
    }
    let budget = if p.b.opt(PVR_BACKEND_OPT_PRIM_BUDGET) != 0 {
        p.b.opt(PVR_BACKEND_OPT_PRIM_BUDGET)
    } else {
        PRIMS_PER_KICK_MAX
    };
    let inst = if d.instance_count != 0 { d.instance_count } else { 1 };
    let per = draw_prims(d);
    let total = match per.checked_mul(inst) {
        Some(t) if t <= budget => t,
        _ => budget.saturating_add(1),
    };

    if total <= budget && (p.b.prims == 0 || p.b.prims.saturating_add(total) <= budget) {
        p.b.prims = p.b.prims.saturating_add(total);
        return draw_dispatch(p, d);
    }
    /* Whatever follows continues the same picture: the clear belongs to the
     * kick that already carried it, and a second one would wipe it. */
    let mut cont = *d;

    cont.do_clear = false;
    cont.do_clear_depth = false;
    cont.do_clear_stencil = false;
    if p.b.ndraws > 0 {
        /* finish what is tiled first */
        let rc = split_frame(p, &cont);
        if rc != 0 {
            return rc;
        }
        p.b.splits_total = p.b.splits_total.wrapping_add(1);
    }
    /* A shader that reads gl_InstanceID gets each chunk's first instance as
     * the vertex fetch's base (GlesDraw::instance_id, Mesa's
     * instance_id_modifier): the PDS adds it to the instance number before
     * the per-instance DMAs too, so its per-instance arrays are not advanced
     * here as well. With hardware divisors (feature pvr-instance-divisor)
     * every chunk goes that way: the vertex program adds the base whenever a
     * stream is per instance (PVR_PDS_ID_BASE_TO_STREAMS), and a base move
     * would be wrong for a divisor stream unless first % divisor == 0. */
    #[cfg(not(feature = "pvr-instance-divisor"))]
    // SAFETY: checked non-null by pvr_backend_draw; the core's linked program.
    let reads_instance_id = !d.vs.is_null() && unsafe { (*d.vs).vs_instance_id_reg1 } != 0;
    #[cfg(feature = "pvr-instance-divisor")]
    let reads_instance_id = true;
    if inst == 1 || per >= budget {
        p.b.prims = p.b.prims.saturating_add(total); /* cannot be split any finer */
        return draw_dispatch(p, &cont);
    }
    let chunk = (budget / per).max(1);
    let mut first = 0u32;
    while first < inst {
        let mut dd = cont;
        let n = chunk.min(inst - first);

        dd.instance_count = n;
        if reads_instance_id {
            dd.instance_id = cont.instance_id.wrapping_add(first);
        } else {
            attribs_advance_instances(&mut dd, first);
        }
        let rc = draw_dispatch(p, &dd);
        if rc != 0 {
            return rc;
        }
        p.b.prims = p.b.prims.saturating_add(n.saturating_mul(per));
        first += n;
        if first < inst {
            let rc = split_frame(p, &dd);
            if rc != 0 {
                return rc;
            }
        }
    }
    0
}

/// One draw into the open frame: whole, or cut into 16-bit index lists when a
/// sequential draw is longer than one list can address, or cut into pieces
/// when its staged data is too large.
///
/// A draw whose staged data (client indices and arrays) is more than half an
/// empty GENERAL arena is cut into pieces that each fit: an indexed one into
/// pieces of its index list ([`draw_indexed_pieces`]), a sequential one into
/// runs of its vertices ([`draw_sequential_pieces`]). Until the second, a
/// glDrawArrays of client arrays larger than an empty arena was refused
/// whole: dEQP-GLES3's builtin_functions.precision vec3/vec4 draws, 24,384
/// vertices of four arrays (1.27 MB), ended AM62P image 7 on f2a13877.
fn draw_dispatch(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let sequential = d.index_buf_gpu == 0 && (d.index_cpu.is_null() || d.index_bytes == 0);
    if sequential && d.index_count > SEQ_MAX_VERTICES {
        draw_chunked(p, d)
    } else if staged_bytes(d) > p.b.gen.mem.size as u64 / 2 {
        if sequential {
            draw_sequential_pieces(p, d)
        } else {
            draw_indexed_pieces(p, d)
        }
    } else {
        draw_part(p, d, 0, d.index_count, None)
    }
}

/// How a draw of mode `prim` is cut on primitive boundaries: the vertices
/// (or indices) per piece beyond the first `overlap` are a multiple of
/// `unit`, and the next piece repeats the last `overlap`. A strip's two
/// (an even number of triangles per piece keeps the winding), a line
/// strip's one. `unit` 0: fans and loops, whose primitives reach back to the
/// first vertex, cannot be cut.
fn cut_unit(prim: GlesPrim) -> (u32, u32) {
    match prim {
        GLES_PRIM_POINTS => (1, 0),
        GLES_PRIM_LINES => (2, 0),
        GLES_PRIM_LINE_STRIP => (1, 1),
        GLES_PRIM_TRI_STRIP => (2, 2),
        GLES_PRIM_TRI_FAN | GLES_PRIM_LINE_LOOP => (0, 0),
        _ => (3, 0), /* a triangle list (record_draw's default topology) */
    }
}

/// What recording `d` whole copies into the GENERAL arena from the GL core's
/// staging: its client indices and every staged attribute.
fn staged_bytes(d: &GlesDraw) -> u64 {
    let idx = if d.index_cpu.is_null() { 0 } else { d.index_bytes as u64 };
    d.attribs[..(d.num_attribs as usize).min(d.attribs.len())]
        .iter()
        .filter(|a| !a.cpu.is_null())
        .fold(idx, |n, a| n + a.cpu_bytes as u64)
}

/// The arena bytes a piece of a draw copies: `n` indices of `index_size`
/// bytes (0 for a piece of a sequential draw, which copies none) and, of
/// each staged attribute, vertices `vmin..=vmax` (a per-instance or
/// constant one whole), each copy 16-byte aligned as [`record_draw`] places
/// it.
fn piece_bytes(d: &GlesDraw, n: u32, index_size: u32, vmin: u32, vmax: u32) -> u64 {
    let pad = |b: u64| b + 15;
    d.attribs[..d.num_attribs as usize].iter().filter(|a| !a.cpu.is_null() && a.cpu_bytes != 0).fold(
        if n == 0 { 0 } else { pad(n as u64 * u64::from(index_size)) },
        |sum, a| {
            let bytes = if a.per_instance != 0 || a.stride == 0 {
                a.cpu_bytes as u64
            } else {
                let from = vmin as u64 * a.stride as u64;
                let want = (vmax - vmin) as u64 * a.stride as u64 + a.components as u64 * 4;
                (a.cpu_bytes as u64).saturating_sub(from).min(want)
            };
            sum + pad(bytes)
        },
    )
}

/// The next piece of an indexed draw from index `start`: the most indices
/// (a multiple of `unit` beyond the `overlap` the next piece repeats) whose
/// copies stay within `budget` bytes, and the vertex range they read.
/// `None` when not even one primitive fits.
fn next_index_piece(
    d: &GlesDraw,
    idx: StagedIndices<'_>,
    start: usize,
    unit: usize,
    overlap: usize,
    budget: u64,
) -> Option<(u32, u32, u32)> {
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    let mut best = None;
    let mut end = start;
    while end < idx.len() {
        /* the next primitive's indices (a strip's first piece takes its
         * first `overlap` vertices with its first primitive) */
        let step = if end == start { (unit + overlap).max(unit) } else { unit };
        let next = (end + step).min(idx.len());
        for k in end..next {
            let v = idx.get(k);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if piece_bytes(d, (next - start) as u32, idx.size(), lo, hi) > budget {
            break;
        }
        end = next;
        best = Some(((end - start) as u32, lo, hi - lo + 1));
    }
    best
}

/// An indexed draw whose client indices and arrays do not fit half an empty
/// GENERAL arena, drawn as pieces of its index list that do: each piece
/// copies its own indices and, of every staged attribute, only the vertex
/// window its indices read ([`record_draw`]'s `win`). dEQP's vertex-texture
/// grids are such draws: 127 x 127 quads of four client vertices each,
/// 64,516 vertices of two vec2 arrays and 96,774 indices, 1.2 MB against
/// the 1 MiB default arena (dEQP-GLES2.functional.texture.vertex.2d.*).
///
/// Lists cut anywhere on a primitive boundary; strips repeat the vertices
/// the next piece continues from, an even number of triangles per piece
/// keeping the winding, as [`draw_chunked`]. Fans and loops, whose
/// primitives reach back to the first vertex, and a draw with a second index
/// list go whole (refused when they do not fit). A draw whose indices are
/// scattered so widely that one primitive's window does not fit is refused
/// the same way. A failure after some pieces were recorded leaves those in
/// the frame.
fn draw_indexed_pieces(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let (unit, overlap) = cut_unit(d.prim);
    let (unit, overlap) = (unit as usize, overlap as usize);
    let second = d.index_count2 != 0 && d.index_buf2_gpu != 0;
    let isz = index_bytes_per(d);
    if unit == 0
        || second
        || d.index_cpu.is_null()
        || !(d.index_cpu as usize).is_multiple_of(isz as usize)
        || (d.index_bytes / isz) < d.index_count
    {
        return draw_part(p, d, 0, d.index_count, None);
    }
    // SAFETY: the core stages index_bytes bytes of indices of isz bytes at
    // index_cpu for this draw (aligned to isz, checked above), and
    // index_count <= index_bytes / isz was just checked.
    let idx = unsafe {
        if isz == 4 {
            StagedIndices::U32(core::slice::from_raw_parts(d.index_cpu as *const u32, d.index_count as usize))
        } else {
            StagedIndices::U16(core::slice::from_raw_parts(d.index_cpu as *const u16, d.index_count as usize))
        }
    };
    let budget = p.b.gen.mem.size as u64 / 2;
    /* count the pieces first: past MAX_PIECES the draw is refused before
     * anything is recorded (the bound draw_chunked keeps) */
    let mut pieces = 0u32;
    let mut start = 0usize;
    loop {
        let Some((n, _, _)) = next_index_piece(d, idx, start, unit, overlap, budget) else {
            return draw_part(p, d, 0, d.index_count, None); /* refused by name */
        };
        pieces += 1;
        if pieces > MAX_PIECES {
            if !p.b.warned_big {
                glog!(
                    "pvr_backend: an indexed draw of {} indices needs more than {} pieces to fit its client arrays: not drawn",
                    d.index_count,
                    MAX_PIECES
                );
                p.b.warned_big = true;
            }
            return -E2BIG;
        }
        if start + n as usize >= idx.len() {
            break;
        }
        start += n as usize - overlap;
    }
    /* as draw_chunked: a piece that opens a new frame loads the colour */
    let mut cont = *d;
    cont.do_clear = false;
    cont.do_clear_depth = false;
    cont.do_clear_stencil = false;
    let mut start = 0usize;
    loop {
        let Some((n, vmin, vcount)) = next_index_piece(d, idx, start, unit, overlap, budget) else {
            unreachable!("counted above");
        };
        let mut pd = if start == 0 { *d } else { cont };
        /* start + n <= index_count indices of the staging */
        pd.index_cpu = idx.at(start);
        pd.index_bytes = n * isz;
        pd.index_count = n;
        if pd.index_buf_gpu != 0 {
            pd.index_buf_gpu += start as u64 * u64::from(isz);
        }
        let rc = draw_part(p, &pd, 0, n, Some((vmin, vcount)));
        if rc != 0 {
            return rc;
        }
        if start + n as usize >= idx.len() {
            return 0;
        }
        start += n as usize - overlap;
    }
}

/// The next piece of a sequential draw of `total` vertices from vertex
/// `start`: all the vertices left when their copies fit `budget` bytes,
/// else the most (`overlap` plus a multiple of `unit`, at least one
/// step) that do. `None` when not even one step fits.
fn next_seq_piece(d: &GlesDraw, total: u32, start: u32, unit: u32, overlap: u32, budget: u64) -> Option<u32> {
    let left = total - start;
    let fits = |n: u32| piece_bytes(d, 0, 2, start, start + n - 1) <= budget;
    if fits(left) {
        return Some(left);
    }
    if left <= overlap + unit || !fits(overlap + unit) {
        return None;
    }
    /* the copies grow with the vertices: the largest k that fits, by
     * bisection (k = lo fits; past hi the piece would be the whole rest,
     * which does not) */
    let (mut lo, mut hi) = (1u32, (left - 1 - overlap) / unit);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(overlap + mid * unit) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some(overlap + lo * unit)
}

/// A sequential draw (glDrawArrays) of at most SEQ_MAX_VERTICES vertices
/// whose staged arrays do not fit half an empty GENERAL arena, drawn as runs
/// of its vertices that do: each piece copies, of every staged per-vertex
/// attribute, only its own vertices ([`record_draw`]'s `win`), and reads
/// the sequential index list from its first vertex on, so its indices --
/// and gl_VertexID with them -- are the draw's own and the VBO-resident
/// attributes are fetched as for the whole draw.
///
/// The cut is [`draw_indexed_pieces`]'s: lists on a primitive boundary,
/// strips repeating the vertices the next piece continues from; fans, loops
/// and a draw with a second index list go whole (refused by name when they
/// do not fit), as does a draw one primitive of which is more than half an
/// arena. A failure after some pieces were recorded leaves those in the
/// frame.
fn draw_sequential_pieces(p: &mut Pvr, d: &GlesDraw) -> i32 {
    let (unit, overlap) = cut_unit(d.prim);
    /* every piece starts at an even vertex: its index address is the list's
     * plus two bytes a vertex, kept 4-byte aligned as these pieces were
     * built and run (a B16 list may start at any 2-byte address,
     * pvr_vdm_emit_index_list). A triangle list then steps by six, a line
     * strip or a point list by two. */
    let unit = if unit % 2 == 0 { unit } else { unit * 2 };
    let second = d.index_count2 != 0 && d.index_buf2_gpu != 0;
    let total = d.index_count;
    if unit == 0 || second || total == 0 || total > SEQ_MAX_VERTICES {
        return draw_part(p, d, 0, total, None);
    }
    let budget = p.b.gen.mem.size as u64 / 2;
    /* count the pieces first: past MAX_PIECES the draw is refused before
     * anything is recorded (the bound draw_chunked keeps) */
    let mut pieces = 0u32;
    let mut start = 0u32;
    loop {
        let Some(n) = next_seq_piece(d, total, start, unit, overlap, budget) else {
            return draw_part(p, d, 0, total, None); /* refused by name */
        };
        pieces += 1;
        if pieces > MAX_PIECES {
            if !p.b.warned_big {
                glog!(
                    "pvr_backend: a non-indexed draw of {} vertices needs more than {} pieces to fit its client arrays: not drawn",
                    total,
                    MAX_PIECES
                );
                p.b.warned_big = true;
            }
            return -E2BIG;
        }
        if start + n >= total {
            break;
        }
        start += n - overlap;
    }
    /* every piece addresses the one sequential list, made long enough now */
    let rc = seq_indices_ensure(&mut p.b, total);
    if rc != 0 {
        return rc;
    }
    /* as draw_chunked: a piece that opens a new frame loads the colour */
    let mut cont = *d;
    cont.do_clear = false;
    cont.do_clear_depth = false;
    cont.do_clear_stencil = false;
    let mut start = 0u32;
    loop {
        let Some(n) = next_seq_piece(d, total, start, unit, overlap, budget) else {
            unreachable!("counted above");
        };
        let mut pd = if start == 0 { *d } else { cont };
        /* (read each time: a frame a piece opens may record a load quad) */
        pd.index_buf_gpu = p.b.seq_idx.gpu + start as u64 * 2;
        pd.index_count = n;
        let rc = draw_part(p, &pd, 0, n, Some((start, n)));
        if rc != 0 {
            return rc;
        }
        if start + n >= total {
            return 0;
        }
        start += n - overlap;
    }
}

/// The internal "frame full" code leaves the backend as -ENOMEM.
fn public_rc(rc: i32) -> i32 {
    if rc == -EFRAME_FULL {
        -ENOMEM
    } else {
        rc
    }
}

/// Whether the open frame's draw table and arenas can take one more draw of
/// at most PDS_PER_DRAW_MAX / GEN_PER_DRAW_MAX bytes and VDM_PER_DRAW_MAX
/// stream words. [`draw_part`] splits the frame when they cannot; a clear
/// quad, which is recorded without that split, joins the frame only when
/// they can ([`clear_joins_frame`]).
fn frame_has_room(b: &Backend) -> bool {
    b.ndraws < MAX_DRAWS_PER_FRAME
        && b.pds.bump.saturating_add(PDS_PER_DRAW_MAX) as usize <= b.pds.mem.size
        && b.gen.bump.saturating_add(GEN_PER_DRAW_MAX) as usize <= b.gen.mem.size
        && b.vdm_dw.saturating_add(VDM_PER_DRAW_MAX).saturating_mul(4) <= VDM_STREAM_BYTES
}

/// Record vertices `first..first + count` of `d` (the whole draw: 0 and
/// `d.index_count`; `win` as [`record_draw`]'s) into the open frame. Split the frame (the next kick
/// loads this one's colour back) when the draw table or an arena could not
/// take another draw -- a draw needs at most PDS_PER_DRAW_MAX /
/// GEN_PER_DRAW_MAX bytes plus its staged data, and VDM_PER_DRAW_MAX stream
/// words -- and once more when the draw still did not fit (large staged
/// arrays or indices, full depth-bias / scissor tables).
fn draw_part(p: &mut Pvr, d: &GlesDraw, first: u32, count: u32, win: Option<(u32, u32)>) -> i32 {
    if p.b.ndraws > 0 && !frame_has_room(&p.b) {
        let rc = split_frame(p, d);
        if rc != 0 {
            return rc;
        }
    }
    let mut rc = record_draw_txn(&mut p.b, &mut p.scratch, d, first, count, win);
    if rc == -EFRAME_FULL && p.b.ndraws > p.b.frame_quads {
        /* the frame's earlier draws took the room: a fresh frame has it */
        rc = split_frame(p, d);
        if rc != 0 {
            return rc;
        }
        rc = record_draw_txn(&mut p.b, &mut p.scratch, d, first, count, win);
    }
    if rc == -EFRAME_FULL && !p.b.warned_big {
        // SAFETY: single-threaded by contract; no other reference is live.
        let cause = unsafe { *FULL_CAUSE.get() };
        let size = match cause {
            FullCause::GenArena => p.b.gen.mem.size,
            FullCause::PdsArena => p.b.pds.mem.size,
            FullCause::VdmStream => p.b.vdm.size,
            _ => 0,
        };
        glog!(
            "pvr_backend: a draw ({} vertices/indices) does not fit an empty frame: {} ({} bytes) is too small; not drawn",
            count,
            cause.name(),
            size
        );
        p.b.warned_big = true;
    }
    rc
}

/// A sequential draw of more vertices than one u16 index list addresses: cut
/// into pieces of at most SEQ_MAX_VERTICES vertices, each an ordinary draw
/// whose per-vertex streams start at the piece's first vertex. Strips repeat
/// the vertices the next piece continues from (an even number of triangles
/// per piece keeps the winding). Fans and loops, whose primitives reach back
/// to the first vertex, and shaders that read gl_VertexID (the index restarts
/// per piece) cannot be cut: -E2BIG. A failure after some pieces were
/// recorded leaves those in the frame.
fn draw_chunked(p: &mut Pvr, d: &GlesDraw) -> i32 {
    // SAFETY: checked non-null by the caller; the core's linked program.
    let vs = unsafe { &*d.vs };
    /* (vertices per piece are a multiple of `unit`; `overlap` vertices are
     * drawn again by the next piece) */
    let (unit, overlap) = cut_unit(d.prim);
    /* a second index list would be emitted once per piece */
    let second = d.index_count2 != 0 && d.index_buf2_gpu != 0;
    if unit == 0 || vs.vs_vertex_id_reg1 != 0 || second {
        if !p.b.warned_big {
            glog!(
                "pvr_backend: a non-indexed draw of {} vertices (mode {}{}) cannot be split into 16-bit index lists: not drawn",
                d.index_count,
                d.prim,
                if vs.vs_vertex_id_reg1 != 0 { ", gl_VertexID" } else { "" }
            );
            p.b.warned_big = true;
        }
        return -E2BIG;
    }
    /* Staged (client) arrays are copied per piece: keep a piece's copies
     * within half an empty arena so that every piece fits a fresh frame. */
    let mut len = SEQ_MAX_VERTICES - SEQ_MAX_VERTICES % unit;
    {
        let staged: u64 = d.attribs[..d.num_attribs as usize]
            .iter()
            .filter(|a| !a.cpu.is_null() && a.cpu_bytes != 0 && a.per_instance == 0)
            .map(|a| a.stride as u64)
            .sum();
        if let Some(fit) = (p.b.gen.mem.size as u64 / 2).checked_div(staged) {
            let fit = fit as u32 - fit as u32 % unit;
            if fit < len {
                len = fit;
            }
            if len <= overlap {
                return frame_full(FullCause::GenArena);
            }
        }
    }
    let total = d.index_count;
    /* A bound on the work one draw can cost: MAX_PIECES pieces are several
     * million vertices, more than any real frame, while an extreme count
     * (glDrawArrays(.., INT_MAX) over a 256-byte buffer, the harness's
     * hostile.draw_extremes) would otherwise record tens of thousands of
     * draws and submit hundreds of kicks before returning. */
    if (total as u64).div_ceil((len - overlap) as u64) > MAX_PIECES as u64 {
        if !p.b.warned_big {
            glog!("pvr_backend: a non-indexed draw of {} vertices is past the backend's limit: not drawn", total);
            p.b.warned_big = true;
        }
        return -E2BIG;
    }
    /* A piece that has to open a new frame must not clear it again: the
     * earlier pieces are in the kick just submitted, so the new frame loads
     * the colour back (and the depth/stencil the ISP stored) instead. */
    let mut cont = *d;
    cont.do_clear = false;
    cont.do_clear_depth = false;
    cont.do_clear_stencil = false;
    let mut first = 0u32;
    loop {
        let n = len.min(total - first);
        let rc = draw_part(p, if first == 0 { d } else { &cont }, first, n, None);
        if rc != 0 {
            return rc;
        }
        if n >= total - first {
            return 0;
        }
        first += n - overlap;
    }
}

extern "C" {
    /// The C library's snprintf, which the C backend used for the `%g` of the
    /// PVR_BACKEND_OPT_DEBUG attribute dump (core::fmt has no `%g`).
    fn snprintf(buf: *mut c_char, size: usize, fmt: *const c_char, ...) -> c_int;
}

/// PVR_BACKEND_OPT_DEBUG: the first vertices of a draw-time converted attribute.
fn dump_attrib(a: &GlesAttrib) {
    let f = a.cpu as *const f32;
    /* (components 0 is rejected before the dump; a zero divisor still
     * dumps nothing instead of faulting) */
    let Some(nv) = a.cpu_bytes.checked_div(a.components as u32 * 4) else {
        return;
    };

    if f.is_null() {
        return;
    }
    let mut v = 0u32;
    while v < nv && v < 24 {
        let mut line = [0 as c_char; 96];
        // SAFETY: snprintf writes at most `size` bytes into `line`; the varargs
        // match the format (two unsigned ints).
        let mut n =
            unsafe { snprintf(line.as_mut_ptr(), line.len(), c"  attrib vi%u v%u:".as_ptr(), a.vi_reg as u32, v) };
        for c in 0..a.components as u32 {
            if n < 0 || n as usize >= line.len() {
                break;
            }
            // SAFETY: the staged attribute holds cpu_bytes bytes, i.e. nv whole
            // vertices of `components` floats, and v < nv; the write stays
            // inside `line` (n < len); `%g` takes the double passed.
            n += unsafe {
                let x = f.add((v * a.components as u32 + c) as usize).read_unaligned();
                snprintf(line.as_mut_ptr().add(n as usize), line.len() - n as usize, c" %g".as_ptr(), x as f64)
            };
        }
        // SAFETY: snprintf always NUL-terminates inside `line`.
        osal::log_str(unsafe { core::ffi::CStr::from_ptr(line.as_ptr()) });
        v += 1;
    }
}

/// A texture binding in one line, for the per-draw log: everything the
/// sampler state is built from, since a texture that samples flat
/// (customeffect's repeating checkerboard) is either the wrong memory, the
/// wrong wrap, or a mip chain the LOD picks the top of.
fn log_tex_desc(tag: &str, i: usize, t: &GlesTextureBind) {
    glog!(
        "pvr_backend:    {}{} unit {}: 0x{:x} {}x{} stride {} f{}, {} level(s), mag {}, min {}, mip {}, wrap {}/{}",
        tag,
        i,
        t.unit,
        t.base_gpu,
        t.width,
        t.height,
        t.stride_texels,
        t.format,
        t.mip_levels,
        if t.linear_filter != 0 { "linear" } else { "nearest" },
        if t.min_linear != 0 { "linear" } else { "nearest" },
        t.mip_filter,
        wrap_name(t.wrap_s),
        wrap_name(t.wrap_t)
    );
}

/// Samplers a stage declares. They need a descriptor each, bound or not: an
/// unbound one then reads the 1x1 border texture rather than whatever sh0
/// holds.
fn stage_sampler_count(sh: Option<&ShcShader>) -> u32 {
    sh.map_or(0, |sh| sh.uniform_table().iter().filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK).count() as u32)
}

/// The address of the twiddled copy the draw's descriptor of `t` points at
/// (twiddled_copy.rs), or None: the storage. A copy is made here, from the
/// storage's CPU view, once the kicks of a chain made on the GPU have
/// completed ([`pvr_return_mipmap_chain`]'s wait).
#[cfg(feature = "pvr-twiddled-maps")]
fn twiddled_copy_for(b: &mut Backend, t: &GlesTextureBind) -> Option<u64> {
    use super::twiddled_copy::{self, Found, SrcLevel, MAX_LEVELS};
    match twiddled_copy::lookup(t, held_free) {
        Found::Storage => None,
        Found::Copy(gpu) => Some(gpu),
        Found::Make => {
            let mut lv = [MipLevel::default(); MAX_LEVELS];
            let n = mip_chain_layout(t.width, t.height, t.stride_texels, u32::from(t.mip_levels), &mut lv)?;
            let fence = b.mip_fence;
            if fence != 0 && b.wait_fence(fence, osal::OSAL_WAIT_SITE_SETTLE) != 0 {
                return None; /* the levels may not be there yet: asked again at the next draw */
            }
            let mut src = [SrcLevel::default(); MAX_LEVELS];
            for (s, l) in src.iter_mut().zip(&lv[..n]) {
                *s = SrcLevel { off: l.off, pitch: l.pitch };
            }
            twiddled_copy::make(t, &src[..n], HEAP_GENERAL_BASE)
        }
    }
}

/// For the host tests: the texture descriptors the last stage that bound
/// any was given, each with the binding it was built from
/// ([`last_stage_descriptors`]).
#[cfg(feature = "host-test")]
mod host_test_descs {
    use super::{GlesTextureBind, Global, TEX_DESC_DWORDS};
    pub(super) type Desc = (GlesTextureBind, [u32; TEX_DESC_DWORDS as usize]);
    pub(super) static LAST: Global<Vec<Desc>> = Global::new(Vec::new());

    pub(super) fn note(first: bool, t: &GlesTextureBind, w: &[u32]) {
        // SAFETY: single-threaded by contract; no other reference is live.
        let last = unsafe { LAST.get() };
        if first {
            last.clear();
        }
        last.push((*t, core::array::from_fn(|i| w[i])));
    }
}

/// For the host tests: the binding and the descriptor words of each sampler
/// of the last stage a draw built descriptors for, in binding order (the
/// fragment stage's, when both stages sample).
#[cfg(feature = "host-test")]
pub fn last_stage_descriptors() -> Vec<(GlesTextureBind, [u32; TEX_DESC_DWORDS as usize])> {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { host_test_descs::LAST.get() }.clone()
}

/// One stage's texture descriptors, in binding order, in the per-frame arena.
/// `*dw` is 0 when the stage has no samplers and nothing was written.
///
/// One `pvr_combined_image_sampler_descriptor` per sampler the stage uses,
/// packed contiguously (sh0, sh20, ...) in binding order -- the exact layout
/// the compiler assigns, which puts the shader's uniform block after them, so
/// a short block would have the shader read image state out of its own
/// uniforms. The set is the union of the stage's declared samplers and the
/// textures the draw named (the internal framebuffer-load draw sets its
/// texture directly, with no uniform reflection). Each slot gets the named
/// texture for its binding, or a 1x1 black texture (the zeroed border page)
/// so a stray sample never faults. Descriptor words: image 0..3, image meta
/// 4..7, sampler 8..11, sampler meta 12..15, gather sampler 16..19
/// ([`tex_desc_gather`]).
fn build_desc_block(
    b: &mut Backend,
    sh: Option<&ShcShader>,
    texs: &[GlesTextureBind],
    gpu: &mut u64,
    dw: &mut u32,
) -> i32 {
    const DESC: usize = TEX_DESC_DWORDS as usize;
    let mut sbind = [0u8; PVR_BACKEND_MAX_SAMPLERS];
    let mut ns = 0usize;

    *dw = 0;
    if let Some(sh) = sh {
        for u in sh.uniform_table() {
            if ns >= PVR_BACKEND_MAX_SAMPLERS {
                break;
            }
            if u.dword_off == SHC_UNIFORM_NO_BLOCK {
                sbind[ns] = u.binding;
                ns += 1;
            }
        }
    }
    for t in texs {
        if ns >= PVR_BACKEND_MAX_SAMPLERS {
            break;
        }
        if !sbind[..ns].contains(&t.unit) {
            sbind[ns] = t.unit;
            ns += 1;
        }
    }
    if ns == 0 {
        return 0;
    }
    for i in 1..ns {
        /* insertion sort by binding */
        let v = sbind[i];
        let mut j = i;

        while j > 0 && sbind[j - 1] > v {
            sbind[j] = sbind[j - 1];
            j -= 1;
        }
        sbind[j] = v;
    }
    let mut desc = [0u32; PVR_BACKEND_MAX_SAMPLERS * DESC];

    for (i, &unit) in sbind[..ns].iter().enumerate() {
        let fallback = GlesTextureBind {
            unit,
            base_gpu: b.black_tex.gpu,
            width: 1,
            height: 1,
            stride_texels: 1,
            linear_filter: 0,
            wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
            wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
            ..GlesTextureBind::ZERO
        };
        /* (the last texture naming the binding wins) Nothing bound, or a
         * texture GL calls incomplete: both sample (0,0,0,1) (GL ES 2.0
         * section 3.7.10), which is what the fallback texel holds. */
        let t = texs.iter().rev().find(|t| t.unit == unit && t.incomplete == 0);
        /* a depth texture whose rendered depth the GL core left in this
         * backend's buffer (depth_id, pvr_depth_sampled) reads the buffer;
         * a binding whose buffer is not there samples black (the texels are
         * stale by agreement) */
        let from_buffer = t.filter(|t| t.depth_id != 0).and_then(|t| depth_buffer_binding(b, t));
        let bound = match (&from_buffer, t) {
            (Some(d), _) => d,
            (None, Some(t)) if t.depth_id == 0 => t,
            _ => &fallback,
        };

        /* a static mipmapped texture sampled from its twiddled copy
         * (twiddled_copy.rs; off unless the build asks for it) */
        #[cfg(feature = "pvr-twiddled-maps")]
        let copy = match (&from_buffer, t) {
            (None, Some(t)) if t.depth_id == 0 && b.ms.at(t.base_gpu).is_none() => twiddled_copy_for(b, t),
            _ => None,
        };
        #[cfg(not(feature = "pvr-twiddled-maps"))]
        let copy: Option<u64> = None;
        let w = &mut desc[i * DESC..(i + 1) * DESC];
        match copy {
            None => build_tex_desc(w, bound, &mut b.warned_tex_addr),
            Some(_) => build_tex_desc_at(w, bound, &mut b.warned_tex_addr, &tex_lod::bind_lod(bound), copy),
        }
        #[cfg(feature = "host-test")]
        host_test_descs::note(i == 0, bound, &desc[i * DESC..(i + 1) * DESC]);
        /* the sample store ([`MsStore`]): the target's multisampled image */
        if let Some(s) = t.and_then(|t| b.ms.at(t.base_gpu)) {
            tex_desc_set_samples(&mut desc[i * DESC..(i + 1) * DESC], s.samples);
        }
    }
    let rc = arena_put_words(&mut b.gen, &desc[..ns * DESC], 32, None, Some(gpu));
    if rc != 0 {
        return rc;
    }
    *dw = ns as u32 * TEX_DESC_DWORDS;
    0
}

/// Each stage pair the open frame's draws use: `(vertex record, fragment
/// record)` addresses, for [`check_varyings_once`]. Cleared at the frame's
/// start; when full, the oldest entry is replaced.
const VARYING_PAIR_SLOTS: usize = 16;

/// How many times [`check_varyings`] ran, for the unit tests.
#[cfg(test)]
static VARYING_CHECKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// [`check_varyings`] once per stage pair and frame. The check compares the
/// varyings by name, which cost more than the rest of the coefficient step
/// when it ran at every draw. A pair's records do not change within a frame
/// unless the program is linked again, and a pair linked again in the middle
/// of a frame is checked from the next frame on: the check only reports.
fn check_varyings_once(b: &mut Backend, vs: &ShcShader, fs: &ShcShader) {
    if b.warned_varying {
        return;
    }
    let pair = (vs as *const ShcShader as usize, fs as *const ShcShader as usize);
    if b.varying_pairs.contains(&pair) {
        return;
    }
    let slot = usize::from(b.varying_pairs_next) % VARYING_PAIR_SLOTS;
    b.varying_pairs[slot] = pair;
    b.varying_pairs_next = ((slot + 1) % VARYING_PAIR_SLOTS) as u8;
    check_varyings(b, vs, fs);
}

/// The fragment shader's varyings must be iterated from the offsets the
/// VERTEX shader writes them at, which is what the link step patches them
/// to. A path that skips linking (a fragment-shader variant used to) leaves
/// the fragment shader's own packing, and the draw then iterates the wrong
/// vertex outputs without a word. Reported once.
#[cold]
#[inline(never)]
fn check_varyings(b: &mut Backend, vs: &ShcShader, fs: &ShcShader) {
    #[cfg(test)]
    VARYING_CHECKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let nv = usize::from(fs.num_varyings).min(fs.varyings.len());
    for (vi, var) in fs.varyings[..nv].iter().enumerate() {
        /* whole names (`shaderc::varying_name`), never the fields */
        let fname = crate::shaderc::varying_name(fs, vi);
        let vv = (0..vs.num_varyings as usize)
            .find(|&j| !fname.is_empty() && crate::shaderc::varying_name(vs, j) == fname)
            .map(|j| &vs.varyings[j]);

        if let Some(vv) = vv.filter(|vv| vv.vtxout_off != var.vtxout_off) {
            b.warned_varying = true;
            glog!(
                "pvr_backend: varying '{}' iterated from vtxout {}, but the vertex shader writes it at {} (unlinked shader)",
                Bytes(fname),
                var.vtxout_off,
                vv.vtxout_off
            );
            return;
        }
    }
}

/// [`record_draw`] as a transaction: a draw that fails leaves the frame as it
/// was (arena bumps, depth-bias / scissor tables, the terminate block), so a
/// failed draw neither wastes the frame's room nor changes what later draws
/// record, and it can be retried in a fresh frame.
fn record_draw_txn(
    b: &mut Backend,
    s: &mut Scratch,
    d: &GlesDraw,
    first: u32,
    count: u32,
    win: Option<(u32, u32)>,
) -> i32 {
    let saved = (b.pds.bump, b.gen.bump, b.ndbias, b.dbias_last, b.nscissor, b.scissor_last, b.term_gpu, b.vdm_dw);
    let rc = record_draw(b, s, d, first, count, win);

    if rc != 0 {
        (b.pds.bump, b.gen.bump, b.ndbias, b.dbias_last, b.nscissor, b.scissor_last, b.term_gpu, b.vdm_dw) = saved;
        pds_once_forget(b, b.pds.bump);
    }
    rc
}

/// The pixels a draw can touch, top-down in the target: the viewport, cut to
/// the scissor box when the test is on, clamped to the target. `None` when
/// nothing is left.
///
/// An empty box has to stop the draw rather than reach the PPP: a box wholly
/// outside the target used to come out inverted (top below bottom after the
/// y flip, or right of left in x) and went to TA_REGION_CLIP as such, with no
/// ISP scissor entry. The firmware then never started the kick's geometry
/// phase (the geometry CCB unread, fence 1 never signalled): `glScissor(0,
/// -200, 100, 50); glClear(GL_COLOR_BUFFER_BIT)` on a 256x256 target wedged
/// the GPU every time, and dEQP-GLES2 color_clear.complex_rgb, whose random
/// boxes include such rectangles, wedged on its first kick (the "shape 2"
/// stall). An x-only miss did not wedge but cleared tile column 0.
fn draw_box(d: &GlesDraw) -> Option<[i32; 4]> {
    let (mut x0, mut y0) = (d.viewport[0], d.viewport[1]);
    let (mut x1, mut y1) = (x0.saturating_add(d.viewport[2]), y0.saturating_add(d.viewport[3]));

    if d.scissor {
        let (sx0, sy0) = (d.scissor_rect[0], d.scissor_rect[1]);
        let (sx1, sy1) = (sx0.saturating_add(d.scissor_rect[2]), sy0.saturating_add(d.scissor_rect[3]));

        x0 = x0.max(sx0);
        y0 = y0.max(sy0);
        x1 = x1.min(sx1);
        y1 = y1.min(sy1);
    }
    let h = d.target_h as i32;
    let top = if d.flip_y { h.saturating_sub(y1) } else { y0 }.max(0);
    let bot = if d.flip_y { h.saturating_sub(y0) } else { y1 }.min(h);
    let (x0, x1) = (x0.max(0), x1.min(d.target_w as i32));

    (x1 > x0 && bot > top).then_some([x0, top, x1, bot])
}

/// Record one draw into the open frame: PDS programs, descriptors, PPP state
/// block and VDM blocks. `first` / `count`: the vertices of a sequential draw
/// to record (a piece of a larger one, see [`draw_chunked`]), otherwise 0 and
/// `d.index_count`. `win`: a piece of a split indexed draw (see
/// [`draw_indexed_pieces`]) reads vertices `win.0 .. win.0 + win.1` only, so
/// each staged per-vertex attribute is copied for that window alone and its
/// stream addressed as if the copy began at vertex 0 (the indices stay
/// absolute: gl_VertexID and the VBO-resident attributes are unchanged).
/// Returns 0, -[`EFRAME_FULL`] (the frame has no room),
/// -EINVAL (a draw the backend cannot encode), -ENOMEM (no memory for the
/// sequential indices) or -EIO (an arena without a CPU mapping).
fn record_draw(b: &mut Backend, s: &mut Scratch, d: &GlesDraw, first: u32, count: u32, win: Option<(u32, u32)>) -> i32 {
    // SAFETY: d.vs / d.fs are null (rejected here) or point at shader
    // descriptors that outlive the draw: the core's linked program, or the
    // backend's own FbLoad descriptors, which nothing mutates while recording.
    let (Some(vs), Some(fs)) = (unsafe { d.vs.as_ref() }, unsafe { d.fs.as_ref() }) else {
        return -EINVAL;
    };
    /* A draw that can touch no pixel is recorded as nothing (see draw_box):
     * before anything is allocated, and not counted in ndraws, so a frame of
     * such draws alone still gets flush()'s covering object. */
    if draw_box(d).is_none() {
        b.draws_empty_box = b.draws_empty_box.wrapping_add(1);
        if b.draws_empty_box == 1 {
            glog!("pvr_backend: a draw outside the target (viewport/scissor box empty) is recorded as nothing");
        }
        return 0;
    }
    let mut rc: i32;
    /* each part below is a step of draw_steps.rs (draw_one laps the rest) */
    let mut clock = Timer::start();

    /* ---- topology ---- */
    let (topology, objtype) = match d.prim {
        GLES_PRIM_TRI_STRIP => (PVR_VDM_TOPOLOGY_TRI_STRIP, PVR_TA_OBJTYPE_TRIANGLE),
        GLES_PRIM_TRI_FAN => (PVR_VDM_TOPOLOGY_TRI_FAN, PVR_TA_OBJTYPE_TRIANGLE),
        GLES_PRIM_LINES => (PVR_VDM_TOPOLOGY_LINE_LIST, PVR_TA_OBJTYPE_LINE),
        GLES_PRIM_LINE_STRIP => (PVR_VDM_TOPOLOGY_LINE_STRIP, PVR_TA_OBJTYPE_LINE),
        GLES_PRIM_LINE_LOOP => (PVR_VDM_TOPOLOGY_LINE_LOOP, PVR_TA_OBJTYPE_LINE),
        GLES_PRIM_POINTS => (PVR_VDM_TOPOLOGY_POINT_LIST, point_objtype(d.flip_y)),
        _ => (PVR_VDM_TOPOLOGY_TRI_LIST, PVR_TA_OBJTYPE_TRIANGLE),
    };

    /* ---- index buffer: the proven path is indexed u16 (u32 as B32 where
     * the GL core handed them over so); synthesise u16 0..N-1 ---- */
    let piece = first != 0 || count != d.index_count;
    let mut index_gpu = d.index_buf_gpu;
    let index_size = if index_gpu != 0 || (!d.index_cpu.is_null() && d.index_bytes != 0) {
        index_bytes_per(d)
    } else {
        2 /* the sequential list */
    };
    if !d.index_cpu.is_null() && d.index_bytes != 0 {
        /* per-draw copy of the GL core's staged indices */
        // SAFETY: the core stages index_bytes bytes at index_cpu for this draw.
        let irc =
            unsafe { arena_put(&mut b.gen, d.index_cpu as *const u8, d.index_bytes, 16, None, Some(&mut index_gpu)) };
        if irc != 0 {
            return irc;
        }
    }
    /* equal vertices of a long triangle list under one index
     * (vertex_reuse.rs; off unless the build asks for it) */
    #[cfg(feature = "pvr-vertex-reuse")]
    if index_gpu == 0 {
        index_gpu = super::vertex_reuse::list_for(d, vs, first, count, HEAP_GENERAL_BASE, held_free).unwrap_or(0);
    }
    if index_gpu == 0 {
        rc = seq_indices_ensure(b, count);
        if rc != 0 {
            return rc;
        }
        index_gpu = b.seq_idx.gpu;
    }

    /* ---- vertex-fetch PDS (one stream per attribute) ---- */
    let mut vinfo = PvrPdsRenderVertexInfo::default();
    let (mut v_pds_data, mut v_pds_code) = (0u32, 0u32);

    /* No attributes at all is a real draw: a vertex shader that builds its
     * geometry from gl_VertexID reads nothing (Qt Quick 3D's post-processing
     * passes draw their full-screen triangle that way). The vertex-fetch
     * program is then just the id registers and the USC launch. */
    if d.num_attribs as u32 > PVR_PDS_VERTEX_MAX_STREAMS {
        glog_once!("pvr_backend: {} attributes not supported", d.num_attribs);
        return -EINVAL;
    }
    let attribs = &d.attribs[..d.num_attribs as usize];
    let mut nstreams = 0usize;
    {
        /* Order the attributes by vi register, then merge runs that are
         * contiguous both in memory (same buffer, same stride, adjacent
         * offsets) and in vi registers into one DMA stream. An interleaved
         * VBO with the attributes in register order becomes a single DMA of
         * the whole vertex (the layout the test rig used). */
        let mut order = [0u8; PVR_PDS_VERTEX_MAX_STREAMS as usize];
        /* GPU address of each attribute's first vertex */
        let mut abase = [0u64; PVR_PDS_VERTEX_MAX_STREAMS as usize];

        for (i, a) in attribs.iter().enumerate() {
            /* float32, or raw words the vertex shader decodes: either way
             * `components` dwords an element, moved as they lie */
            if (a.format != GLES_ATTRIBF_FLOAT32 && a.format != GLES_ATTRIBF_RAW)
                || a.components == 0
                || a.components > 4
            {
                glog_once!("pvr_backend: only float32 or raw vec1..4 attributes are supported");
                return -EINVAL;
            }
            order[i] = i as u8;
            /* a piece of a split sequential draw starts at vertex `first` */
            let skip = if a.per_instance == 0 { first as u64 * a.stride as u64 } else { 0 };
            if !a.cpu.is_null() && a.cpu_bytes != 0 {
                /* draw-time data: the GL core's staging is reused by the
                 * next draw, so this draw gets its own copy in the arena
                 * (a piece copies only the bytes its vertices use) */
                let window = win.filter(|_| a.per_instance == 0 && a.stride != 0);
                let (from, len) = if let Some((vmin, vcount)) = window {
                    /* a piece of a split indexed draw: its vertex window */
                    let from = vmin as u64 * a.stride as u64;
                    let want = (vcount.max(1) - 1) as u64 * a.stride as u64 + a.components as u64 * 4;
                    match (from < a.cpu_bytes as u64)
                        .then(|| (from as u32, (a.cpu_bytes as u64 - from).min(want) as u32))
                    {
                        Some(r) => r,
                        None => return -EINVAL, /* the staging ends before the window */
                    }
                } else if !piece || a.per_instance != 0 || a.stride == 0 {
                    (0, a.cpu_bytes) /* the whole draw, per instance, or a constant */
                } else {
                    let want = count as u64 * a.stride as u64 + a.components as u64 * 4;
                    match (skip < a.cpu_bytes as u64)
                        .then(|| (skip as u32, (a.cpu_bytes as u64 - skip).min(want) as u32))
                    {
                        Some(r) => r,
                        None => return -EINVAL, /* the staging ends before the piece */
                    }
                };
                // SAFETY: the core stages cpu_bytes bytes at a.cpu for this
                // draw, and from + len <= cpu_bytes.
                let arc = unsafe {
                    arena_put(&mut b.gen, (a.cpu as *const u8).add(from as usize), len, 16, None, Some(&mut abase[i]))
                };
                if arc != 0 {
                    return arc;
                }
                if window.is_some() {
                    /* the stream's vertex 0 lies `from` bytes before the
                     * copy; the piece's indices never reach below win.0 */
                    abase[i] = abase[i].wrapping_sub(from as u64);
                }
            } else {
                abase[i] = a.buffer_gpu.wrapping_add(a.offset as u64).wrapping_add(skip);
            }
        }
        for i in 1..attribs.len() {
            /* insertion sort by vi_reg */
            let k = order[i];
            let mut j = i;

            while j > 0 && attribs[order[j - 1] as usize].vi_reg > attribs[k as usize].vi_reg {
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = k;
        }
        let coalesce = b.opt(PVR_BACKEND_OPT_NO_COALESCE) == 0;
        for &o in &order[..attribs.len()] {
            nstreams = add_stream(&mut s.streams, nstreams, &attribs[o as usize], abase[o as usize], coalesce);
        }
    }
    /* draw_sized drew a draw above Mesa's PDS temps instance by instance;
     * should one still reach here, it is refused, never generated */
    if cfg!(feature = "pvr-instance-divisor")
        && pds_vertex_temps(s.streams[..nstreams].iter().map(|st| if st.per_instance != 0 { st.divisor } else { 0 }))
            > PDS_VERTEX_MAX_TEMPS
    {
        glog_once!("yakogl/pvr: draw refused: {} stream divides need more than the PDS temps", nstreams);
        return -EINVAL;
    }
    /* gl_VertexID / gl_InstanceID (ES 3.0): the vertex fetch writes IR0/IR1
     * into the vtxin registers the compiler reads them from. gl_InstanceID
     * starts at the draw's base instance (GlesDraw::instance_id: the
     * instance the GL core draws on its own, or the first of a chunk), which
     * the PDS adds to IR1 (docs/notes/instanceid-per-draw.md, fix P1). */
    /* The kick-USC and coefficient programs are generated once per frame
     * and inputs, and later draws point at them; the vertex-fetch and the
     * common-store DMA programs once per layout, and a later draw patches
     * its addresses in (docs/notes/pvr-draw-pds.md). The bring-up dump
     * generates every draw's, to print its words. */
    let once = !(PDS_ONCE_OFF.load(core::sync::atomic::Ordering::Relaxed)
        || (b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0));
    let vhead = vtx_layout_head(
        heap_off_of(d.vs_usc_gpu),
        vs.temps as u32,
        id_reg_of(vs.vs_vertex_id_reg1),
        id_reg_of(vs.vs_instance_id_reg1) | base_to_streams(&s.streams[..nstreams]),
        d.instance_id,
        nstreams,
    );
    let mut vaddrs = [0u64; PVR_PDS_VERTEX_MAX_STREAMS as usize];
    for (a, st) in vaddrs.iter_mut().zip(&s.streams[..nstreams]) {
        *a = st.address;
    }
    let vaddrs = &vaddrs[..nstreams];
    let mut vlayout =
        if once { b.vtx_layouts.iter().position(|v| v.holds(&vhead, &s.streams[..nstreams])) } else { None };
    if vlayout.is_none() {
        // SAFETY: vdata/vcode have the sizes the generator documents for up
        // to PVR_PDS_VERTEX_MAX_STREAMS streams plus the id DOUTWs and the
        // base; nstreams <= num_attribs <= that.
        if unsafe {
            pvr_pds_render_vertex_program_ids_base(
                u64::from(vhead[0]),
                vhead[1],
                s.streams.as_ptr(),
                nstreams as u32,
                0,
                vhead[2],
                vhead[3],
                vhead[4],
                s.vdata.as_mut_ptr(),
                s.vcode.as_mut_ptr(),
                &mut vinfo,
            )
        } != 0
        {
            glog_once!(
                "yakogl/pvr: draw refused: the vertex fetch program was refused ({} streams, {} temps)",
                nstreams,
                vs.temps
            );
            return -EINVAL;
        }
        if once && vertex_program_patchable(&vinfo, nstreams) {
            let slot = usize::from(b.vtx_layout_next) % VTX_LAYOUT_SLOTS;
            let v = &mut b.vtx_layouts[slot];
            *v = VtxLayout { used: true, head: vhead, info: vinfo, ..VtxLayout::ZERO };
            for (l, st) in v.streams.iter_mut().zip(&s.streams[..nstreams]) {
                *l = stream_layout(st);
            }
            v.addrs[..nstreams].copy_from_slice(vaddrs);
            let (nd, nc) = (vinfo.data_size_dw as usize, vinfo.code_size_dw as usize);
            v.data[..nd].copy_from_slice(&s.vdata[..nd]);
            v.code[..nc].copy_from_slice(&s.vcode[..nc]);
            b.vtx_layout_next = ((slot + 1) % VTX_LAYOUT_SLOTS) as u8;
            vlayout = Some(slot);
        }
    }
    /* a kept program: its data words with this draw's addresses, and its
     * code unless the frame has it already */
    let mut put_vcode = true;
    if let Some(i) = vlayout {
        let v = &b.vtx_layouts[i];
        vinfo = v.info;
        let (nd, nc) = (vinfo.data_size_dw as usize, vinfo.code_size_dw as usize);
        s.vdata[..nd].copy_from_slice(&v.data[..nd]);
        patch_vertex_addresses(&mut s.vdata[..nd], &vinfo, &v.addrs[..nstreams], vaddrs);
        if v.code_end != 0 {
            v_pds_code = v.code_off;
            put_vcode = false;
        } else {
            s.vcode[..nc].copy_from_slice(&v.code[..nc]);
        }
    }
    let vdata = &s.vdata[..(vinfo.data_size_dw as usize).min(VDATA_DWORDS)];
    let vcode = &s.vcode[..(vinfo.code_size_dw as usize).min(VCODE_DWORDS)];
    /* Bring-up: one compact line per draw of the first kicks -- which shader
     * it runs and which images it samples. Enough to see what a
     * post-processing pass reads without the full per-draw dump.
     *
     * The budget is larger when the dump was asked for, because a Quick 3D
     * scene with an image-based light spends its first forty kicks turning
     * the .hdr into a cube map and its mip chain, and a budget of 120 draws
     * ran out before the scene itself was drawn. */
    /* (no `draw_log_left != 0` here any more: the default budget is 0, and
     * this is what turns the per-draw line back on) */
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.draw_log_left < DRAW_LOG_BUDGET_DEBUG {
        b.draw_log_left = DRAW_LOG_BUDGET_DEBUG;
    }
    if b.draw_log_left != 0 {
        b.draw_log_left -= 1;
        glog!(
            "pvr_backend: k{} d{}: vs {}, fs {}, fs dw {}, vs dw {}, {} tex, fs uniforms {}/{} dw",
            b.cur_id(),
            b.ndraws,
            shaderc::shader_source_name(vs),
            shaderc::shader_source_name(fs),
            fs.usc_dw,
            vs.usc_dw,
            d.num_textures,
            d.fs_uniform_dwords,
            fs.uniform_dwords
        );
        if d.num_vs_textures != 0 {
            glog!("pvr_backend:    {} vertex-stage texture(s)", d.num_vs_textures);
        }
        if !d.vs_uniform_cpu.is_null() && d.vs_uniform_dwords >= 16 {
            // SAFETY: the core's block holds vs_uniform_dwords >= 16 dwords;
            // the application's array may be unaligned, so read it unaligned.
            let f = |i: usize| unsafe { (d.vs_uniform_cpu as *const f32).add(i).read_unaligned() };

            glog!(
                "pvr_backend:    vs block cpu {:?} gpu 0x{:x}, shader prefix {}",
                d.vs_uniform_cpu,
                d.vs_uniform_gpu,
                vs.uniform_sh_dwords
            );
            glog!(
                "pvr_backend:    vs uniforms {} dw, first matrix: {} {} {} {} / {} {} {} {} / {} {} {} {} / {} {} {} {}",
                d.vs_uniform_dwords,
                f(0), f(1), f(2), f(3),
                f(4), f(5), f(6), f(7),
                f(8), f(9), f(10), f(11),
                f(12), f(13), f(14), f(15)
            );
        }
        if !d.fs_uniform_cpu.is_null() && d.fs_uniform_dwords >= 8 {
            /* The head of the fragment block: two draws of the same program
             * that should differ (four custom materials with four different
             * colours) and do not are a snapshot that did not happen. */
            // SAFETY: the block holds fs_uniform_dwords >= 8 dwords; the
            // array may be unaligned, so read it unaligned.
            let f = |i: usize| unsafe { (d.fs_uniform_cpu as *const f32).add(i).read_unaligned() };

            if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 {
                // SAFETY: as above; the block is a dword array of the
                // library's own, so it is aligned.
                let blk = unsafe {
                    core::slice::from_raw_parts(d.fs_uniform_cpu as *const u32, (d.fs_uniform_dwords as usize).min(160))
                };
                dump_words("fs_uni_block", blk);
            }
            glog!(
                "pvr_backend:    fs block gpu 0x{:x}, first 8: {} {} {} {} / {} {} {} {}",
                d.fs_uniform_gpu,
                f(0),
                f(1),
                f(2),
                f(3),
                f(4),
                f(5),
                f(6),
                f(7)
            );
        }
        glog!(
            "pvr_backend:    {} attrib(s), prim {}, {} index/vertices, depth {}{} func {}, blend {}, cull {}/{}, colour_write {}, viewport {},{} {}x{}, scissor {}",
            d.num_attribs,
            d.prim,
            d.index_count,
            if d.depth_test { "test" } else { "off" },
            if d.depth_write { "+write" } else { "" },
            d.depth_func,
            d.blend as u32,
            d.cull,
            d.front_cw as u32,
            d.color_write as u32,
            d.viewport[0],
            d.viewport[1],
            d.viewport[2],
            d.viewport[3],
            d.scissor as u32
        );
        for (i, t) in d.textures[..(d.num_textures as usize).min(d.textures.len())].iter().enumerate() {
            if b.draw_log_left == 0 {
                break;
            }
            b.draw_log_left -= 1;
            log_tex_desc("tex", i, t);
        }
        for (i, t) in d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())].iter().enumerate() {
            if b.draw_log_left == 0 {
                break;
            }
            b.draw_log_left -= 1;
            log_tex_desc("vstex", i, t);
        }
    }
    /* The draw's own attachment list, not the frame's: a frame-load or
     * clear quad (`load_draw`, no list) writes the one attachment it
     * restores by design, so three RGBA16F attachments' loads of 0 and 1
     * (two registers each) are no missing output, and the line was read as
     * one on the AM62P (docs/notes/pvr-fragout-array-float.md section 3). */
    if d.num_targets > 1 && u32::from(fs.num_outputs) < u32::from(d.num_targets) && b.warned_mrt_outputs < 4 {
        b.warned_mrt_outputs += 1;
        glog!(
            "pvr_backend: {} colour attachments but the fragment shader writes {} output(s)",
            d.num_targets,
            fs.num_outputs
        );
    }
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
        glog!(
            "pvr_backend: draw {}: {} attrib(s) -> {} stream(s), vs usc off 0x{:x} dw {} temps {}, fs usc off 0x{:x} dw {} temps {}, idx {}, uniforms vs {}/{} fs {}/{} dw",
            b.ndraws,
            d.num_attribs,
            nstreams,
            heap_off_of(d.vs_usc_gpu),
            vs.usc_dw,
            vs.temps,
            heap_off_of(d.fs_usc_gpu),
            fs.usc_dw,
            fs.temps,
            d.index_count,
            d.vs_uniform_dwords,
            vs.uniform_dwords,
            d.fs_uniform_dwords,
            fs.uniform_dwords
        );
        glog!("  idx gpu 0x{:x}, vs usc gpu 0x{:x}, fs usc gpu 0x{:x}", index_gpu, d.vs_usc_gpu, d.fs_usc_gpu);
        for (i, st) in s.streams[..nstreams].iter().enumerate() {
            glog!(
                "  stream[{}]: addr 0x{:x} stride {} size {} -> vi{}",
                i,
                st.address,
                st.stride,
                st.dma_size,
                st.dst_reg
            );
        }
        for a in attribs {
            dump_attrib(a);
        }
        dump_words("vpds_data", vdata);
        dump_words("vpds_code", vcode);
        if d.index_buf_gpu == 0 && !b.seq_idx.cpu.is_null() {
            // SAFETY: seq_idx is a CPU-mapped block of at least 1024 u16s
            // (seq_indices_ensure).
            let ix = unsafe { core::slice::from_raw_parts(b.seq_idx.cpu as *const u16, 6) };

            glog!("  seq_idx @0x{:x}: {} {} {} {} {} {}", b.seq_idx.gpu, ix[0], ix[1], ix[2], ix[3], ix[4], ix[5]);
        }
    }
    rc = pds_put(b, vdata, &mut v_pds_data);
    if rc == 0 && put_vcode {
        rc = pds_put(b, vcode, &mut v_pds_code);
    }
    if rc != 0 {
        return rc;
    }
    if let (Some(i), true) = (vlayout, put_vcode) {
        let end = pds_end_of(b, v_pds_code, vcode.len());
        let v = &mut b.vtx_layouts[i];
        (v.code_off, v.code_end) = (v_pds_code, end);
    }
    clock.lap(Step::BackVertex);

    /* The kick-USC and coefficient programs depend on the fragment program
     * and the sample rate, not on the draw (`once` above). */

    /* ---- fragment kick-USC PDS: [data(8) | code(1)] contiguous ---- */
    let mut k_prog = [0u32; 9];
    let mut k_pds_data = 0u32;
    let usc_off = heap_off_of(d.fs_usc_gpu);
    let temps = (fs.temps as u32).max(b.opt(PVR_BACKEND_OPT_FS_TEMPS_MIN).min(FS_TEMPS_MIN_CAP));
    let rate =
        fs_sample_rate(b.samples, d.blend || fs.uses_fbfetch != 0 || fs.uses_discard != 0 || loads_samples(b, d));
    let kick_key = KickOnce { usc_off, temps, rate, ..KickOnce::ZERO };
    let kick_hit = if once {
        b.kick_once.iter().find(|k| k.end != 0 && (k.usc_off, k.temps, k.rate) == (usc_off, temps, rate)).map(|k| k.off)
    } else {
        None
    };
    if let Some(off) = kick_hit {
        k_pds_data = off;
    } else {
        let mut ki = PvrPdsRenderKickUscInfo::default();

        // SAFETY: k_prog holds the 8 data dwords followed by the 1 code dword.
        if unsafe {
            pvr_pds_render_kick_usc_program(
                usc_off as u64,
                temps,
                rate,
                k_prog.as_mut_ptr(),
                k_prog.as_mut_ptr().add(8),
                &mut ki,
            )
        } != 0
        {
            glog_once!(
                "yakogl/pvr: draw refused: the fragment kick program was refused ({} temps, max {})",
                temps,
                PVR_PDS_DOUTU_MAX_TEMPS
            );
            return -EINVAL;
        }
        let n = ((ki.data_size_dw + ki.code_size_dw) as usize).min(k_prog.len());
        rc = pds_put(b, &k_prog[..n], &mut k_pds_data);
        if rc != 0 {
            return rc;
        }
        if once && n != 0 {
            let slot = b.kick_once_next as usize % PDS_ONCE_SLOTS;
            b.kick_once[slot] = KickOnce { off: k_pds_data, end: pds_end_of(b, k_pds_data, n), ..kick_key };
            b.kick_once_next = ((slot + 1) % PDS_ONCE_SLOTS) as u8;
        }
        if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
            dump_words("kick_prog", &k_prog);
        }
    }

    /* ---- coefficient (DOUTI) PDS for the FS varyings: [data | code] ---- */
    let mut coeff = PvrPdsCoeffInfo::default();
    let mut coeff_off = 0u32;
    {
        let nv = fs.num_varyings as u32;

        if nv > PVR_PDS_COEFF_MAX_VARYINGS {
            return -EINVAL;
        }
        for (cv, var) in s.cv.iter_mut().zip(&fs.varyings[..nv as usize]) {
            cv.components = var.components as u32;
            cv.interp = match var.interp {
                2 => PVR_PDS_COEFF_FLAT,
                1 => PVR_PDS_COEFF_NPC,
                _ => PVR_PDS_COEFF_SMOOTH,
            };
            /* Perspective-correct (smooth) iteration divides by the RHW
             * plane, which only exists when the FS asked for it (uses_w:
             * pco always sets it for smooth inputs). A shader without it
             * (the hand-written texture FS) can only be iterated
             * non-perspective; a perspective iterator without the W plane
             * produced v = min(u, v) on silicon. */
            if fs.uses_w == 0 && cv.interp == PVR_PDS_COEFF_SMOOTH {
                cv.interp = PVR_PDS_COEFF_NPC;
            }
            cv.vtxout_off = var.vtxout_off as u32;
        }
        check_varyings_once(b, vs, fs);
        let flags = fs.uses_w as u32 | ((fs.uses_z != 0) as u32) << 16 | ((fs.uses_pntc != 0) as u32) << 17;
        let cv = &s.cv[..nv as usize];
        let hit = if once { b.coeff_once.iter().find(|c| c.holds(flags, cv)) } else { None };
        if let Some(c) = hit {
            (coeff, coeff_off) = (c.info, c.off);
        } else {
            // SAFETY: cdata/ccode have the sizes the generator documents for
            // up to PVR_PDS_COEFF_MAX_VARYINGS varyings; nv was checked
            // against that.
            if unsafe {
                pvr_pds_render_coeff_program(
                    fs.uses_w as i32,
                    /* gl_FragCoord.z: pco reads the Z plane from set 0, ahead
                     * of W (Mesa pvr_arch_pipeline.c:1503-1518); the TE only
                     * hands it over when OUTPUT_SEL says so (z_pres below). */
                    (fs.uses_z != 0) as i32,
                    /* gl_PointCoord: pco reads it from the 8 coefficients
                     * after W, iterated by a point-sprite DOUTI (Mesa
                     * pvr_arch_pipeline.c:1530-1540), and puts the varyings
                     * after it. Without the iterator the shader read
                     * coefficients nobody wrote (case 83: s = t = 1.0 across
                     * the sprite). */
                    (fs.uses_pntc != 0) as i32,
                    s.cv.as_ptr(),
                    nv,
                    s.cdata.as_mut_ptr(),
                    s.ccode.as_mut_ptr(),
                    &mut coeff,
                )
            } != 0
            {
                glog_once!("yakogl/pvr: draw refused: the varying coefficient program was refused ({} varyings)", nv);
                return -EINVAL;
            }
            let mut end = 0u32;
            if coeff.code_size_dw != 0 {
                let nd = (coeff.data_size_dw as usize).min(CDATA_DWORDS);
                let nc = (coeff.code_size_dw as usize).min(CCODE_DWORDS);

                s.cprog[..nd].copy_from_slice(&s.cdata[..nd]);
                s.cprog[nd..nd + nc].copy_from_slice(&s.ccode[..nc]);
                rc = pds_put(b, &s.cprog[..nd + nc], &mut coeff_off);
                if rc != 0 {
                    return rc;
                }
                end = pds_end_of(b, coeff_off, nd + nc);
                if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
                    dump_words("coeff_prog", &s.cprog[..nd + nc]);
                }
            }
            if once {
                let slot = b.coeff_once_next as usize % PDS_ONCE_SLOTS;
                let mut c = CoeffOnce { used: true, flags, nv, info: coeff, off: coeff_off, end, ..CoeffOnce::ZERO };
                c.cv[..cv.len()].copy_from_slice(cv);
                b.coeff_once[slot] = c;
                b.coeff_once_next = ((slot + 1) % PDS_ONCE_SLOTS) as u8;
            }
        }
    }

    clock.lap(Step::BackEmit);

    /* ---- common-store DMA PDS: texture+sampler state and/or FS uniforms ---- */
    let mut nkicks = 0usize;
    let mut shared_dw = 0u32;
    let textures = &d.textures[..(d.num_textures as usize).min(d.textures.len())];

    {
        let mut desc_gpu = 0u64;
        let mut desc_dw = 0u32;

        rc = build_desc_block(b, Some(fs), textures, &mut desc_gpu, &mut desc_dw);
        if rc != 0 {
            return rc;
        }
        if desc_dw != 0 {
            if !dma_push(
                &mut s.kicks,
                &mut nkicks,
                PvrPdsDmaKick { address: desc_gpu, dwords: desc_dw, dest_offset: shared_dw },
            ) {
                return dma_kicks_full(b);
            }
            shared_dw += desc_dw;
        }
    }
    clock.lap(Step::BackTextures);
    let fs_ubo = ubo_pairs(fs);
    let fs_ubo_off1 = fs_ubo.off1;
    let fs_ubos = &d.fs_ubos[..usize::from(d.num_fs_ubos).min(GLES_MAX_STAGE_UBOS)];
    if d.fs_uniform_dwords != 0 {
        /* Snapshot per draw (see the VS uniform note below): pg->uniforms
         * is shared per program, so several draws sharing a program in one
         * kick would otherwise all read the last draw's block.
         * With PVR_BACKEND_UNIFORM_PREFIX only the prefix the shader reads
         * goes to the shared registers (uniform_sh_dwords). A stage that
         * reads its uniform-block members with `ld` (ubo_addr_off1) keeps
         * the array the code reads in the snapshot (the GL core hands over
         * no more: `UboRecord::array_dwords`), the `ld` target of a default
         * row past the shared prefix, and DMAs only its default prefix; its
         * members are read in the bound buffers
         * (docs/notes/pvr-ubo-memory-load.md §8.5, §9). */
        let mut fs_uni_gpu = d.fs_uniform_gpu;
        let (snap_dw, uni_dw) = uniform_split(fs, fs_ubo_off1, d.fs_uniform_dwords);

        if !d.fs_uniform_cpu.is_null() {
            // SAFETY: the core's uniform block holds fs_uniform_dwords dwords,
            // and snap_dw is at most that.
            rc = unsafe {
                arena_put(&mut b.gen, d.fs_uniform_cpu as *const u8, snap_dw * 4, 16, None, Some(&mut fs_uni_gpu))
            };
            if rc != 0 {
                /* -EFRAME_FULL: draw_part retries on a fresh frame (§8.2) */
                return rc;
            }
        }
        /* sh0.. (sh20.. after a texture) */
        if uni_dw != 0 {
            if !dma_push(
                &mut s.kicks,
                &mut nkicks,
                PvrPdsDmaKick { address: fs_uni_gpu, dwords: uni_dw, dest_offset: shared_dw },
            ) {
                return dma_kicks_full(b);
            }
            shared_dw += uni_dw;
        }
        if fs_ubo_off1 != 0 {
            rc = ubo_pairs_kick(b, fs_ubo, uni_dw, fs_uni_gpu, fs_ubos, &mut s.kicks, &mut nkicks, &mut shared_dw);
            if rc != 0 {
                return rc;
            }
        }
        if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 && !d.fs_uniform_cpu.is_null() {
            /* The block as the shader will read it. A loop whose bound is a
             * uniform (Quick 3D's environment prefilter runs
             * "i < ubuf2.sampleCount") turns a wrong dword into a kick that
             * never ends, so the numbers matter, not just the size. */
            for i in 0..uni_dw.min(8) {
                // SAFETY: the core's block holds fs_uniform_dwords >= uni_dw
                // dwords; the application's array may be unaligned.
                let (u, f) = unsafe {
                    let p = (d.fs_uniform_cpu as *const u32).add(i as usize);

                    (p.read_unaligned(), (p as *const f32).read_unaligned())
                };

                glog!("  fs_uniform[{}] = 0x{:08x}  int {}  float {}", i, u, u as i32, f);
            }
        }
    } else if fs_ubo_off1 != 0 {
        /* no default dword to read: only the blocks' pairs (the array's is
         * never read, and is refused if the record says it may be) */
        rc = ubo_pairs_kick(b, fs_ubo, 0, 0, fs_ubos, &mut s.kicks, &mut nkicks, &mut shared_dw);
        if rc != 0 {
            return rc;
        }
    }
    /* A fragment shader that uses discard is compiled in FULL mode: the USC
     * reads a per-draw ISP-feedback control word from a shared register the
     * compiler reserved at sh[meta_off]. Without it the USC reads garbage
     * there, colour writes get disabled and every fragment is dropped. Supply
     * the benign default (colour writes on, all sample-mask bits, no a2c/a2one).
     * meta_off is the absolute shared-register index pco_shc reported (already
     * past the descriptors + uniform prefix), so it is the dest_offset verbatim
     * -- do not add shared_dw. */
    if fs.meta_off != SHC_NO_META {
        let mut meta_gpu = 0u64;

        rc = arena_put_words(&mut b.gen, &[fs_meta_word(b.samples, d)], 4, None, Some(&mut meta_gpu));
        if rc != 0 {
            return rc;
        }
        if !dma_push(
            &mut s.kicks,
            &mut nkicks,
            PvrPdsDmaKick { address: meta_gpu, dwords: 1, dest_offset: fs.meta_off as u32 },
        ) {
            return dma_kicks_full(b);
        }
        if fs.meta_off as u32 + 1 > shared_dw {
            shared_dw = fs.meta_off as u32 + 1;
        }
    }
    /* gl_FrontFacing: the USC combines the ISP's facing bit with a front-face
     * op from a shared register (Mesa PVR_BUFFER_TYPE_FRONT_FACE_OP). The ISP
     * calls its clockwise triangles front; GL's front face is clockwise for
     * the TA exactly as in the two-sided stencil mapping below. Points and
     * lines are always front. */
    if fs.fs_front_face_off1 != 0 {
        let ta_swapped = !d.flip_y && b.opt(PVR_BACKEND_OPT_PRETRANSFORM) == 0;
        let front_cw_in_ta = d.front_cw != ta_swapped;
        let ff_op: u32 = if objtype != PVR_TA_OBJTYPE_TRIANGLE {
            2
        } else if front_cw_in_ta {
            0
        } else {
            1
        };
        let ff_off = fs.fs_front_face_off1 as u32 - 1;
        let mut ff_gpu = 0u64;

        rc = arena_put_words(&mut b.gen, &[ff_op], 4, None, Some(&mut ff_gpu));
        if rc != 0 {
            return rc;
        }
        if !dma_push(&mut s.kicks, &mut nkicks, PvrPdsDmaKick { address: ff_gpu, dwords: 1, dest_offset: ff_off }) {
            return dma_kicks_full(b);
        }
        if ff_off + 1 > shared_dw {
            shared_dw = ff_off + 1;
        }
    }
    /* gl_FragCoord.y: the online compiler's program computes
     * y' = y * scale + offset from the pair the record names
     * (`fragcoord_ytf_off1`), so GL's y counts up from the bottom on every
     * target. The special registers count down from the top of the stored
     * image (gl_test case 82, both targets), so a target stored top-down
     * (`flip_y`: today the window surface) gets (-1, height) and every
     * other target (1, 0). pco's table programs read y unchanged and carry
     * no pair. */
    if fs.fragcoord_ytf_off1 != 0 {
        let [scale, offset] = fragcoord_y_pair(d);
        let ytf_off = fs.fragcoord_ytf_off1 as u32 - 1;
        let mut ytf_gpu = 0u64;

        rc = arena_put_words(&mut b.gen, &[scale.to_bits(), offset.to_bits()], 4, None, Some(&mut ytf_gpu));
        if rc != 0 {
            return rc;
        }
        if !dma_push(&mut s.kicks, &mut nkicks, PvrPdsDmaKick { address: ytf_gpu, dwords: 2, dest_offset: ytf_off }) {
            return dma_kicks_full(b);
        }
        shared_dw = shared_dw.max(ytf_off + 2);
    }
    /* Tile buffers: a fragment shader with more outputs than the pixel's four
     * registers hold stores the rest to memory, addressed from the shared
     * registers the compiler placed after everything else it reads. The
     * load or clear quad of a spilled attachment stores to its tile buffer
     * 0, which is the attachment's own (`tb_quad`, [`record_tile_quad`]). */
    if fs.num_tile_buffers != 0 {
        let first = usize::from(b.tb_quad.unwrap_or(0)).min(PVR_RENDER_TILE_BUFFERS - 1);
        let n = (fs.num_tile_buffers as usize).min(PVR_RENDER_TILE_BUFFERS - first);
        let mut addr = [0u32; PVR_RENDER_TILE_BUFFERS * 2];
        let mut addr_gpu = 0u64;

        for i in 0..n {
            addr[i * 2] = b.st.tile_buffer_gpu[first + i] as u32;
            addr[i * 2 + 1] = (b.st.tile_buffer_gpu[first + i] >> 32) as u32;
        }
        rc = arena_put_words(&mut b.gen, &addr[..n * 2], 8, None, Some(&mut addr_gpu));
        if rc != 0 {
            return rc;
        }
        let k = PvrPdsDmaKick { address: addr_gpu, dwords: n as u32 * 2, dest_offset: fs.tile_buffer_sh as u32 };
        if !dma_push(&mut s.kicks, &mut nkicks, k) {
            return dma_kicks_full(b);
        }
        shared_dw = shared_dw.max(fs.tile_buffer_sh as u32 + n as u32 * 2);
        /* a spilled attachment's quad: the tile buffers up to its own are
         * the frame's, whatever the quads before it said */
        b.frame_tile_buffers = match b.tb_quad {
            Some(_) => b.frame_tile_buffers.max((first + n) as u32),
            None => n as u32,
        };
    }
    let (t_pds_data, t_pds_code, t_data_bytes, t_temps) = if nkicks != 0 {
        match put_dma_program(b, &s.kicks[..nkicks], once) {
            Ok(p) => (p.data_off, p.code_off, p.data_dw as u32 * 4, p.temps),
            Err(DmaFail::Refused) => {
                glog_once!(
                    "yakogl/pvr: draw refused: the fragment common-store DMA program was refused ({} kicks)",
                    nkicks
                );
                return -EINVAL;
            }
            Err(DmaFail::Put(rc)) => return rc,
        }
    } else {
        /* No common-store DMA: still bind a valid PDS program (the background
         * colour DMA) with pds_texturestatesize = 0, exactly as the proven rig
         * does; a 0 pointer would name the VDM_SYNC program at PDS offset 0. */
        (b.bg_dma_data_off, b.bg_dma_code_off, 0, 0)
    };
    clock.lap(Step::BackUniforms);

    /* ---- PPP state block ---- */
    let mut fi = PvrPppFragInputs::ZERO;
    let mut st = PvrPppState::ZERO;
    let mut ppp_n = 0u32;
    let mut ppp_gpu = 0u64;

    fi.pixel_program_code_offset = k_pds_data;
    fi.texture_program_code_offset = t_pds_code;
    fi.texture_program_data_offset = t_pds_data;
    fi.texture_program_data_size_bytes = t_data_bytes;
    fi.texture_program_temps = t_temps;
    fi.shared_reg_count = shared_dw;
    fi.isp_userpass = 0;
    /* Pass type, as Mesa's pvr chooses it (pvr_arch_pipeline.c):
     *  - a program that writes gl_FragDepth runs DEPTH_FEEDBACK, ahead of
     *    the kill there: the ISP takes the pixel's depth from the feedback
     *    the program emits. A program never both kills and feeds depth
     *    back -- the chain refuses a shader that writes gl_FragDepth and
     *    discards -- so the two branches here are exclusive;
     *  - a shader that kills pixels (discard/texkill) runs PUNCH_THROUGH so
     *    the ISP resolves tag/visibility feedback (TRANSLUCENT deadlocks it);
     *  - depth-writing, non-blended geometry runs OPAQUE, which lets the ISP
     *    do hidden-surface removal: only the front-most fragment per pixel is
     *    shaded, and, crucially, front geometry submitted before back geometry
     *    in the same kick still wins (Qt's opaque batches are sorted
     *    front-to-back and rely on the depth test, not on submission order);
     *  - everything else (blended, reading the pixel -- a colour-masked draw
     *    or clear keeps channels of what is under it, and Mesa's pvr runs
     *    `uses.fbfetch` TRANSLUCENT -- or depth-write off) runs TRANSLUCENT,
     *    which keeps submission order and composites every fragment.
     * A draw with no colour output (a stencil-only or depth-only pass) has no
     * fragment to defer, so it stays TRANSLUCENT. */
    /* A draw counted by an occlusion query is TRANSLUCENT, not OPAQUE: its
     * visibility test must see the depth buffer as the draws before it left
     * it, in submission order, not the hidden-surface result of the whole
     * kick (docs/es3/occlusion-query.md 3.2, "TBDR ordering hazard" 2; a
     * conservative choice, unverified on the ISP). */
    let counted = d.occlusion_query != 0 && d.occlusion_query < GLES_QUERY_HANDLES && !b.vis.cpu.is_null();
    let passtype = if fs.writes_depth != 0 {
        /* a written gl_FragDepth: the ISP takes the depth from the program */
        PVR_PPP_PASSTYPE_DEPTH_FEEDBACK
    } else if fs.uses_discard != 0 {
        PVR_PPP_PASSTYPE_PUNCH_THROUGH
    } else if d.depth_test && d.depth_write && !d.blend && fs.uses_fbfetch == 0 && d.color_write && !counted {
        PVR_PPP_PASSTYPE_OPAQUE
    } else {
        PVR_PPP_PASSTYPE_TRANSLUCENT
    };
    fi.passtype = passtype as u8;
    fi.varying_program_code_offset = coeff_off;

    st.objtype = objtype;
    if counted {
        /* Mesa's pvr_setup_isp_faces_and_control: vistest, visreg = the
         * query's slot (here its handle) in the kick's result area */
        st.vis_test = 1;
        st.vis_reg = d.occlusion_query;
        b.vis_frame |= 1u64 << d.occlusion_query;
    }
    if objtype == PVR_TA_OBJTYPE_LINE {
        /* ISPA.pointlinewidth: 4.4 fixed point, minus 1 (0 stays 0), max 255
         * (Mesa). Point sprites take their size from the VS's gl_PointSize
         * output instead (OUTPUT_SEL.psprite_size_pres), never from here. */
        let px = d.line_width;
        let mut w: u32 = if px <= 0.0 { 0 } else { (px * 16.0 + 0.5) as u32 };

        if w != 0 {
            w -= 1;
        }
        if w > 255 {
            w = 255;
        }
        st.point_line_width = w;
    }
    if d.prim == GLES_PRIM_POINTS && vs.vs_psize_off == SHC_NO_PSIZE && !b.warned_no_psize {
        glog!("pvr_backend: GL_POINTS with a vertex shader that does not write gl_PointSize: the sprite size is undefined");
        b.warned_no_psize = true;
    }
    /* lines (and points) must not be triangle-merged by the PDS (Mesa) */
    st.tri_merge_disable = (objtype != PVR_TA_OBJTYPE_TRIANGLE) as i32;
    if d.depth_test {
        st.depth_cmp = map_cmp(d.depth_func);
        st.depth_write = d.depth_write as i32;
    } else {
        st.depth_cmp = PVR_TA_CMPMODE_ALWAYS;
        st.depth_write = 0;
    }
    if d.stencil {
        /* GlesStencilOp is the ISPB op encoding */
        st.stencil_cmp = map_cmp(d.stencil_func);
        st.stencil_ref = d.stencil_ref as u32;
        st.stencil_cmp_mask = d.stencil_cmp_mask as u32;
        st.stencil_write_mask = d.stencil_write_mask as u32;
        st.stencil_sop_fail = d.stencil_sfail;
        st.stencil_sop_dfail = d.stencil_dpfail;
        st.stencil_sop_pass = d.stencil_dppass;
        st.stencil_back_cmp = map_cmp(d.stencil_back_func);
        st.stencil_back_ref = d.stencil_back_ref as u32;
        st.stencil_back_cmp_mask = d.stencil_back_cmp_mask as u32;
        st.stencil_back_write_mask = d.stencil_back_write_mask as u32;
        st.stencil_back_sop_fail = d.stencil_back_sfail;
        st.stencil_back_sop_dfail = d.stencil_back_dpfail;
        st.stencil_back_sop_pass = d.stencil_back_dppass;
        /* Two-sided only when the faces differ and the object has faces.
         * The TA's front words apply to its clockwise triangles; the
         * winding the TA sees equals the GL window-space winding exactly
         * when the cull mapping below needs no swap (flipped or
         * pretransformed targets), so the GL front state goes into the
         * front words when the GL front face is clockwise there. */
        if objtype == PVR_TA_OBJTYPE_TRIANGLE
            && (st.stencil_back_cmp != st.stencil_cmp
                || st.stencil_back_ref != st.stencil_ref
                || st.stencil_back_cmp_mask != st.stencil_cmp_mask
                || st.stencil_back_write_mask != st.stencil_write_mask
                || st.stencil_back_sop_fail != st.stencil_sop_fail
                || st.stencil_back_sop_dfail != st.stencil_sop_dfail
                || st.stencil_back_sop_pass != st.stencil_sop_pass)
        {
            let ta_winding_swapped = !d.flip_y && b.opt(PVR_BACKEND_OPT_PRETRANSFORM) == 0;
            let front_cw_in_ta = d.front_cw != ta_winding_swapped;

            st.two_sided = 1;
            if !front_cw_in_ta {
                core::mem::swap(&mut st.stencil_cmp, &mut st.stencil_back_cmp);
                core::mem::swap(&mut st.stencil_ref, &mut st.stencil_back_ref);
                core::mem::swap(&mut st.stencil_cmp_mask, &mut st.stencil_back_cmp_mask);
                core::mem::swap(&mut st.stencil_write_mask, &mut st.stencil_back_write_mask);
                core::mem::swap(&mut st.stencil_sop_fail, &mut st.stencil_back_sop_fail);
                core::mem::swap(&mut st.stencil_sop_dfail, &mut st.stencil_back_sop_dfail);
                core::mem::swap(&mut st.stencil_sop_pass, &mut st.stencil_back_sop_pass);
            }
        }
    } else {
        /* GL: stencil test off = always pass, stencil buffer untouched */
        st.stencil_cmp = PVR_TA_CMPMODE_ALWAYS;
        st.stencil_sop_fail = PVR_TA_STENCILOP_KEEP;
        st.stencil_sop_dfail = PVR_TA_STENCILOP_KEEP;
        st.stencil_sop_pass = PVR_TA_STENCILOP_KEEP;
    }
    st.color_write_disable = if d.color_write { 0 } else { 1 };
    if d.polygon_offset && objtype == PVR_TA_OBJTYPE_TRIANGLE && !b.dbias.impl_.is_null() {
        let e: [f32; 3] = [
            if b.frame_ds.buf().is_some() { d.polygon_offset_units / 8388608.0 } else { d.polygon_offset_units },
            d.polygon_offset_factor,
            0.0, /* no clamp */
        ];
        let ebits = e.map(f32::to_bits);

        /* (compared as bytes, like the C memcmp) */
        if b.ndbias == 0 || b.dbias_last.map(f32::to_bits) != ebits {
            /* a full table: the frame is split (the C code reused the last
             * entry, i.e. drew with another draw's offset) */
            if b.ndbias >= DBIAS_MAX_ENTRIES {
                return frame_full(FullCause::DbiasTable);
            }
            {
                if !b.dbias.cpu.is_null() {
                    mem_write(&b.dbias, b.ndbias * 12, &ebits);
                    cache_flush(&b.dbias, b.ndbias * 12, 12);
                } else if let Some(gpu_write) = osal::ops().and_then(|o| o.gpu_write) {
                    // SAFETY: an OSAL entry of the documented signature; the
                    // source is the 12 bytes of `ebits`.
                    unsafe {
                        gpu_write(&mut b.dbias, (b.ndbias * 12) as usize, ebits.as_ptr() as *const c_void, 12);
                    }
                }
                b.dbias_last = e;
                b.ndbias += 1;
            }
        }
        st.dbias_enable = 1;
        st.dbias_index = b.ndbias.wrapping_sub(1);
    }

    /* What bounds rasterisation: the VIEWPORT, narrowed by the scissor box
     * when the test is on.
     *
     * GL clips a primitive at the view volume and the viewport transform maps
     * that volume onto the viewport rectangle, so nothing GL draws lands
     * outside the viewport. The hardware clipper works to a guard band rather
     * than exactly at the volume -- a performance feature, and fine -- but
     * then something has to bound rasterisation to the viewport, and only the
     * scissor did. With GL_SCISSOR_TEST off, a primitive with a vertex far
     * outside was rasterised past the viewport edge: a border strip on
     * exactly the side the vertex went out, which is what dEQP's clipping
     * group sees. Clipping to the viewport can never drop a fragment GL asks
     * for, so this is right whatever the guard band turns out to be.
     *
     * A rectangle that covers the whole target is left off: nothing can be
     * drawn outside the target anyway, so the common full-screen draw emits
     * the same block it always did. */
    {
        /* Region clip is REGION_CLIP_PIXELS granular. GL y is bottom-up; the
         * region clip is top-down. */
        let Some([x0, top, x1, bot]) = draw_box(d) else {
            return 0; /* record_draw returned before this for an empty box */
        };
        /* the whole target: nothing to clip away */
        let whole = x0 <= 0 && top <= 0 && x1 >= d.target_w as i32 && bot >= d.target_h as i32;
        if !whole {
            st.clip_enable = 1;
            st.clip_left = x0 as u32 / REGION_CLIP_PIXELS;
            st.clip_right = if x1 > 0 { (x1 as u32 - 1) / REGION_CLIP_PIXELS } else { 0 };
            st.clip_top = top as u32 / REGION_CLIP_PIXELS;
            st.clip_bottom = if bot > 0 { (bot as u32 - 1) / REGION_CLIP_PIXELS } else { 0 };
            /* the pixel-exact part: an ISP scissor table entry (the region
             * clip above only drops whole tiles; Mesa sets both). Each half
             * is two 16-bit fields the IPF reads straight from this memory
             * table, not a PPP/VDM stream word, but with the same hardware
             * bound (Mesa csbgen rogue/ipf.xml:150-166: SCISSOR_WORD_0
             * scw0_xmin[31:16]/scw0_xmax[15:0], SCISSOR_WORD_1
             * scw1_ymin[31:16]/scw1_ymax[15:0]): a coordinate that does not
             * fit is refused, not folded into the low bits of a smaller,
             * silently wrong rectangle. */
            if !b.scissor.impl_.is_null() && x1 >= x0 && bot >= top {
                let mut w = [0u32; 2];
                let mut why = PvrVdmFieldRefusal::ZERO;

                // SAFETY: `w` holds the two dwords the builder writes.
                if unsafe {
                    pvr_isp_build_scissor_word(x0 as u32, x1 as u32, top as u32, bot as u32, w.as_mut_ptr(), &mut why)
                } < 0
                {
                    return vdm_field_refused(&why);
                }

                if b.nscissor == 0 || b.scissor_last != w {
                    /* a full table: the frame is split (the C code reused the
                     * last entry, i.e. clipped to another draw's rectangle) */
                    if b.nscissor >= SCISSOR_MAX_ENTRIES {
                        return frame_full(FullCause::ScissorTable);
                    }
                    {
                        if !b.scissor.cpu.is_null() {
                            mem_write(&b.scissor, b.nscissor * 8, &w);
                            cache_flush(&b.scissor, b.nscissor * 8, 8);
                        } else if let Some(gpu_write) = osal::ops().and_then(|o| o.gpu_write) {
                            // SAFETY: an OSAL entry of the documented signature; the
                            // source is the 8 bytes of `w`.
                            unsafe {
                                gpu_write(&mut b.scissor, (b.nscissor * 8) as usize, w.as_ptr() as *const c_void, 8);
                            }
                        }
                        b.scissor_last = w;
                        b.nscissor += 1;
                    }
                }
                st.scissor_enable = 1;
                st.scissor_index = b.nscissor.wrapping_sub(1);
            }
        }
    }

    if b.opt(PVR_BACKEND_OPT_PRETRANSFORM) == 0 {
        /* GL viewport -> TA viewport words (Mesa pvr_setup_viewport). Window y
         * is bottom-up in GL; the framebuffer rows are top-down, so flip y with
         * a negative y scale. NDC z [-1,1] -> window [0,1]. */
        let (vx, vy) = (d.viewport[0] as f32, d.viewport[1] as f32);
        let (vw, vh) = (d.viewport[2] as f32, d.viewport[3] as f32);
        let top = if d.flip_y { d.target_h as f32 - vy - vh } else { vy };
        let ysc = if d.flip_y { -vh * 0.5 } else { vh * 0.5 };

        st.viewport_enable = 1;
        st.viewport[0] = fbits(vx + vw * 0.5);
        st.viewport[1] = fbits(vw * 0.5);
        st.viewport[2] = fbits(top + vh * 0.5);
        st.viewport[3] = fbits(ysc);
        st.viewport[4] = fbits((d.depth_range[0] + d.depth_range[1]) * 0.5);
        st.viewport[5] = fbits((d.depth_range[1] - d.depth_range[0]) * 0.5);
        st.pretransform = 0;
        st.drawclippededges = 1;
        st.wclampen = 1;
        st.flatshade_vtx = PVR_TA_FLATSHADE_VERTEX_2;
        /* Near/far clipping is ON by default now that the TA clips GL's
         * volume ([`ppp_ctrl`]'s `opengl` bit). The knob keeps the values
         * z_probe and gl_test case 62 already pass -- 1 FRONT_REAR,
         * 2 FRONT_REAR_DEPTH -- so nothing on a board has to be rebuilt to
         * mean what it meant; what changed is that an application asking for
         * nothing gets the conformant answer, and that turning it OFF now
         * takes an explicit PVR_DEPTH_CLIP_OFF instead of being the default. */
        st.clip_mode = match b.opt(PVR_BACKEND_OPT_DEPTH_CLIP) {
            PVR_DEPTH_CLIP_OFF => PVR_TA_CLIP_MODE_NONE,
            PVR_DEPTH_CLIP_FRONT_REAR_DEPTH => PVR_TA_CLIP_MODE_FRONT_REAR_DEPTH,
            _ => PVR_TA_CLIP_MODE_FRONT_REAR,
        };
    } else {
        st.pretransform = 1; /* screen-space vertices, as the test rig */
    }
    /* d.cull names the winding to cull in GL window space (y up). On
     * silicon the TA's CW/CCW matches that directly when the viewport
     * transform flips y into the top-down window surface (gl_test case 4);
     * rendering into a texture does not flip, which inverts the winding
     * the TA sees, so swap there. Pretransformed vertices are the rig's
     * screen-space layout and are left alone. */
    {
        /* GL culls polygons only: a line or a point is never culled (ES 3.0
         * 13.6.1). The TA applies its cull test to whatever the object type
         * generates, so a line list drawn by a material with back-face
         * culling on -- Qt's PrincipledMaterial by default -- would have the
         * hardware cull lines by the winding of the quad it expands them
         * into. */
        let mut cull = match d.prim {
            GLES_PRIM_TRIANGLES | GLES_PRIM_TRI_STRIP | GLES_PRIM_TRI_FAN => d.cull,
            _ => GLES_CULL_NONE,
        };

        if cull != GLES_CULL_NONE && !d.flip_y && b.opt(PVR_BACKEND_OPT_PRETRANSFORM) == 0 {
            cull = if cull == GLES_CULL_CW { GLES_CULL_CCW } else { GLES_CULL_CW };
        }
        st.cullmode = match cull {
            GLES_CULL_CW => PVR_TA_CULLMODE_CW,
            GLES_CULL_CCW => PVR_TA_CULLMODE_CCW,
            _ => PVR_TA_CULLMODE_NONE,
        };
    }

    st.vtxsize = vs.vs_output_size as u32;
    st.rhw_pres = (fs.uses_w != 0) as i32;
    st.z_pres = (fs.uses_z != 0) as i32;
    st.psprite_size_pres = (vs.vs_psize_off != SHC_NO_PSIZE) as i32;
    /* ShcShader carries no per-VS varying list: every VS varying the
     * offline compiler emits is smooth (perspective), so classify all of the
     * non-position output dwords as f32_linear. Without an RHW plane
     * (uses_w = 0) they are iterated non-perspective (see the coefficient
     * program above), so they belong to the f32_npc partition instead. */
    {
        /* the user varyings: everything after the position, minus the point
         * size dword (which is not interpolated) */
        let mut nvar: u32 = if vs.vs_output_size > 4 { vs.vs_output_size as u32 - 4 } else { 0 };

        if vs.vs_psize_off != SHC_NO_PSIZE && nvar != 0 {
            nvar -= 1;
        }

        /* The partitions are laid out in the vertex shader's output order
         * (smooth, flat, noperspective), so the counts come from its
         * varyings' interp. A flat output declared f32_linear is
         * interpolated by the clipper at the guard band. Dwords no varying
         * accounts for stay in the default class. */
        let (mut flat, mut npc) = (0u32, 0u32);

        for v in &vs.varyings[..vs.num_varyings as usize] {
            match v.interp {
                2 => flat += v.components as u32,
                1 => npc += v.components as u32,
                _ => {}
            }
        }
        flat = flat.min(nvar);
        npc = npc.min(nvar - flat);
        let smooth = nvar - flat - npc;

        st.f32_flat = flat;
        st.f32_linear = if fs.uses_w != 0 { smooth } else { 0 };
        st.f32_npc = npc + if fs.uses_w != 0 { 0 } else { smooth };
    }
    st.usc_varyingsize = coeff.usc_varyingsize;
    st.pds_varyingsize = coeff.pds_varyingsize;

    /* The last draw's words when only the data offset moved (`Backend::kept`);
     * every word is emitted either way: whether the GPU keeps state between
     * index lists is not verified. */
    let ppp_key = ppp_key(&fi, &st);
    let mut ppp_at = PvrOffsetWord::default();
    if let Some(n) = if once { b.kept.ppp.copy_to(&ppp_key, t_pds_data, &mut s.ppp) } else { None } {
        ppp_n = n as u32;
    } else {
        let mut why = PvrVdmFieldRefusal::ZERO;

        fi.data_word = Some(NonNull::from(&mut ppp_at));
        // SAFETY: ppp holds PVR_PPP_BLOCK_MAX_DWORDS, the documented worst
        // case. A size field that does not fit refuses the block (nothing
        // written): the draw fails as a refused VDM state does.
        if unsafe { pvr_ppp_build_block(&fi, &st, s.ppp.as_mut_ptr(), &mut ppp_n, &mut why) } < 0 {
            return vdm_field_refused(&why);
        }
        if once && ppp_at.mask != 0 {
            b.kept.ppp.keep(&ppp_key, &s.ppp[..(ppp_n as usize).min(s.ppp.len())], ppp_at);
        }
    }
    /* The DDK/rig layout: the 3-word terminate block sits right after the
     * PPP block (ppp + words*4); the stream's trailing PPP_STATE_UPDATE
     * references it there. Emit both together so a single reference works. */
    {
        let ppp_words = ppp_n as usize;

        if ppp_words + 3 > s.ppp.len() {
            return -EINVAL; /* beyond the generator's documented maximum */
        }
        let term_key = [d.target_w, d.target_h];
        let kept = if once { b.kept.term.copy_to(&term_key, 0, &mut s.ppp[ppp_words..]) } else { None };
        let tail = match kept {
            Some(n) => n,
            None => {
                let mut why = PvrVdmFieldRefusal::ZERO;
                // SAFETY: three more dwords fit behind the block (checked above).
                let n = unsafe {
                    pvr_ppp_build_terminate_block(d.target_w, d.target_h, s.ppp.as_mut_ptr().add(ppp_words), &mut why)
                };
                if n < 0 {
                    return vdm_field_refused(&why);
                }
                let n = (n as usize).min(s.ppp.len() - ppp_words);
                /* kept beside a kept PPP block only (KeptState) */
                if once && b.kept.ppp.n != 0 {
                    b.kept.term.keep(&term_key, &s.ppp[ppp_words..ppp_words + n], PvrOffsetWord::default());
                }
                n
            }
        };

        let total = ppp_words + tail;
        rc = arena_put_words(&mut b.gen, &s.ppp[..total], PPP_ALIGN, None, Some(&mut ppp_gpu));
        if rc != 0 {
            return rc;
        }
        b.term_gpu = ppp_gpu + ppp_n as u64 * 4;
    }
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 {
        glog!(
            "  ppp @0x{:x} ({} words) k_pds=0x{:x} coeff=0x{:x} tex d/c=0x{:x}/0x{:x} shared={}",
            ppp_gpu,
            ppp_n,
            k_pds_data,
            coeff_off,
            t_pds_data,
            t_pds_code,
            shared_dw
        );
        dump_words("ppp", &s.ppp[..ppp_n as usize]);
    }
    clock.lap(Step::BackEmit);

    /* ---- vertex uniforms: a DOUTD program the VDM runs on a PDS state
     * update, filling the VS's shared registers (sh0..) from the block ---- */
    let mut ps = PvrVdmPdsState::default();
    let mut has_ps = false;

    let vs_textures = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
    /* what the vertex stage samples must be written before the geometry
     * phase runs: the kick names the newest kick that writes any of it */
    for t in vs_textures {
        b.vs_samples(t);
    }

    if d.vs_uniform_dwords != 0
        || d.num_vs_textures != 0
        || stage_sampler_count(Some(vs)) != 0
        || ubo_addr_off1(vs) != 0
    {
        /* The vertex stage's shared registers, in the order the compiler laid
         * them out: its texture descriptors first, then the uniform block. A
         * vertex shader that samples (Qt Quick 3D's bone and morph-target
         * textures) reads its image state from sh0.., so the block cannot
         * start there. */
        let mut vk = [PvrPdsDmaKick::ZERO; PVR_PDS_DMA_MAX_KICKS as usize];
        let mut nvk = 0usize;
        let mut vs_shared_dw = 0u32;
        let mut vdesc_gpu = 0u64;
        let mut vdesc_dw = 0u32;

        if build_desc_block(b, Some(vs), vs_textures, &mut vdesc_gpu, &mut vdesc_dw) != 0 {
            return -ENOMEM;
        }
        clock.lap(Step::BackTextures);
        if vdesc_dw != 0 {
            vk[nvk] = PvrPdsDmaKick { address: vdesc_gpu, dwords: vdesc_dw, dest_offset: vs_shared_dw };
            nvk += 1;
            vs_shared_dw += vdesc_dw;
        }
        /* Snapshot this draw's VS uniforms into the per-frame arena: the
         * source (pg->uniforms) is shared per program and is overwritten
         * by the next draw, so a kick with several draws sharing a program
         * would otherwise read the last draw's block. */
        let mut vs_uni_gpu = d.vs_uniform_gpu;
        /* a stage that reads its block members with `ld`: the array the
         * code reads in the snapshot, its default prefix in the shared
         * registers, the snapshot's address and each bound block's in the
         * pairs (uniform_split, ubo_pairs_kick) */
        let vs_ubo = ubo_pairs(vs);
        let vs_ubo_off1 = vs_ubo.off1;
        let (vs_snap_dw, vs_uni_dw) = uniform_split(vs, vs_ubo_off1, d.vs_uniform_dwords);

        if vs_snap_dw != 0 && !d.vs_uniform_cpu.is_null() {
            // SAFETY: the core's uniform block holds vs_uniform_dwords dwords,
            // and vs_snap_dw is at most that.
            rc = unsafe {
                arena_put(&mut b.gen, d.vs_uniform_cpu as *const u8, vs_snap_dw * 4, 16, None, Some(&mut vs_uni_gpu))
            };
            if rc != 0 {
                return rc;
            }
        }
        if vs_uni_dw != 0 {
            vk[nvk] = PvrPdsDmaKick { address: vs_uni_gpu, dwords: vs_uni_dw, dest_offset: vs_shared_dw };
            nvk += 1;
            vs_shared_dw += vs_uni_dw;
        }
        if vs_ubo_off1 != 0 {
            /* three kicks at most (descriptors, prefix, pair): vk holds
             * PVR_PDS_DMA_MAX_KICKS */
            let snap = if d.vs_uniform_dwords != 0 { vs_uni_gpu } else { 0 };
            let vs_ubos = &d.vs_ubos[..usize::from(d.num_vs_ubos).min(GLES_MAX_STAGE_UBOS)];
            rc = ubo_pairs_kick(b, vs_ubo, vs_uni_dw, snap, vs_ubos, &mut vk, &mut nvk, &mut vs_shared_dw);
            if rc != 0 {
                return rc;
            }
        }
        let p = match put_dma_program(b, &vk[..nvk], once) {
            Ok(p) => p,
            Err(DmaFail::Refused) => {
                glog_once!("yakogl/pvr: draw refused: the vertex common-store DMA program was refused ({} kicks)", nvk);
                return -EINVAL;
            }
            Err(DmaFail::Put(rc)) => return rc,
        };
        ps.pds_data_offset = p.data_off;
        ps.pds_code_offset = p.code_off;
        ps.pds_data_size_bytes = p.data_dw as u32 * 4;
        ps.pds_temps = p.temps;
        ps.usc_common_size_bytes = vs_shared_dw * 4;
        has_ps = true;
        if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.dbg_draws_left != 0 {
            glog!(
                "  vs uniforms: {} dwords @0x{:x}, pds d/c=0x{:x}/0x{:x}",
                d.vs_uniform_dwords,
                d.vs_uniform_gpu,
                ps.pds_data_offset,
                ps.pds_code_offset
            );
            dump_words("vs_uni_prog", &p.data[..p.data_dw]);
            /* ...and the block itself, which is what a shader that computes
             * a constant (the skybox's eye direction) is reading. */
            if !d.vs_uniform_cpu.is_null() {
                // SAFETY: the core's block holds vs_uniform_dwords dwords and
                // is a dword array of the library's own (the program's
                // uniforms or the GPU buffer's CPU view), so it is aligned.
                let blk = unsafe {
                    core::slice::from_raw_parts(d.vs_uniform_cpu as *const u32, (d.vs_uniform_dwords as usize).min(160))
                };
                dump_words("vs_uni_block", blk);
            }
        }
        clock.lap(Step::BackUniforms);
    }

    /* ---- VDM stream: [PDS state,] PPP state, VDM state, index list(s) ---- */
    {
        let mut vss = PvrVdmVsState::default();

        if (b.vdm_dw as usize + 3 + 2 + 5 + 4 + 3 + 2 + 1) * 4 > b.vdm.size {
            return frame_full(FullCause::VdmStream);
        }
        vss.vs_pds_data_offset = v_pds_data;
        vss.vs_pds_code_offset = v_pds_code;
        vss.vs_pds_data_size_bytes = vinfo.data_size_dw * 4;
        vss.vs_pds_temps = vinfo.temps_used;
        vss.vs_output_size_bytes = vs.vs_output_size as u32 * 4;
        /* the input vertex: every vtxin register a stream DMAs (the
         * unified store per instance is sized from this, not from the
         * outputs -- a 9-input/8-output shader lost vertices 16.. ) */
        {
            let mut vin = 0u32;

            for a in attribs {
                let end = a.vi_reg as u32 + a.components as u32;

                if end > vin {
                    vin = end;
                }
            }
            vss.vs_input_size_bytes = vin * 4;
        }
        vss.flatshade_control = PVR_VDM_FLATSHADE_CONTROL_VERTEX_2;

        let base = b.vdm.cpu as *mut u32;
        let mut dw = b.vdm_dw as usize;
        let mut why = PvrVdmFieldRefusal::ZERO;
        // SAFETY: the VDM stream is CPU-mapped (alloc_mapped) and the worst
        // case of the blocks emitted here (20 dwords with an instance count) was checked against its
        // size above; the PDS and VDM state emitters write the 3 and 5
        // dwords of their arrays, the others return the dwords they wrote. A refusal
        // returns before b.vdm_dw moves, so the words written past it are
        // not part of the stream (record_draw_txn rolls the rest back).
        unsafe {
            if has_ps {
                let key = pds_state_key(&ps);
                let mut w = [0u32; 3];
                if !once || b.kept.pds.copy_to(&key, ps.pds_data_offset, &mut w).is_none() {
                    let mut at = PvrOffsetWord::default();
                    ps.data_word = Some(NonNull::from(&mut at));
                    if pvr_vdm_emit_pds_state(w.as_mut_ptr(), &ps, &mut why) < 0 {
                        return vdm_field_refused(&why);
                    }
                    if once && at.mask != 0 {
                        b.kept.pds.keep(&key, &w, at);
                    }
                }
                core::ptr::copy_nonoverlapping(w.as_ptr(), base.add(dw), w.len());
                dw += w.len();
            }
            let n = pvr_vdm_emit_ppp_state(base.add(dw), ppp_gpu, ppp_n, &mut why);
            if n < 0 {
                return vdm_field_refused(&why);
            }
            dw += n as usize;
            let key = vdm_state_key(&vss);
            let mut w = [0u32; 5];
            if !once || b.kept.vdm.copy_to(&key, v_pds_data, &mut w).is_none() {
                let mut at = PvrOffsetWord::default();
                vss.data_word = Some(NonNull::from(&mut at));
                if pvr_vdm_emit_vdm_state(w.as_mut_ptr(), &vss, &mut why) < 0 {
                    return vdm_field_refused(&why);
                }
                if once && at.mask != 0 {
                    b.kept.vdm.keep(&key, &w, at);
                }
            }
            core::ptr::copy_nonoverlapping(w.as_ptr(), base.add(dw), w.len());
            dw += w.len();
            let n = pvr_vdm_emit_index_list_instanced(
                base.add(dw),
                topology,
                index_gpu,
                count,
                d.instance_count,
                index_size,
                &mut why,
            );
            if n < 0 {
                return vdm_field_refused(&why);
            }
            dw += n as usize;
            if d.index_count2 != 0 && d.index_buf2_gpu != 0 {
                /* the second list has the first's index size */
                let n = if index_size == 4 {
                    pvr_vdm_emit_index_list_instanced(
                        base.add(dw),
                        topology,
                        d.index_buf2_gpu,
                        d.index_count2,
                        1,
                        4,
                        &mut why,
                    )
                } else {
                    pvr_vdm_emit_index_list(base.add(dw), topology, d.index_buf2_gpu, d.index_count2, &mut why)
                };
                if n < 0 {
                    return vdm_field_refused(&why);
                }
                dw += n as usize;
            }
        }
        b.vdm_dw = dw as u32;
    }
    b.dbg_draws_left = b.dbg_draws_left.saturating_sub(1);
    b.ndraws += 1;
    /* here, not where the count is made: a draw that fails is not in the kick */
    b.frame_fs_shared_dw = b.frame_fs_shared_dw.max(shared_dw);
    clock.lap(Step::BackEmit);
    0
}

/* ------------------------------------------------------------------------- *
 * flush: close the stream, build the kick, submit, wait
 * ------------------------------------------------------------------------- */
fn flush(p: &mut Pvr) -> i32 {
    let rc = flush_frame(p);
    /* every frame the held frees could be named by is submitted */
    if !p.b.frame_open && !p.b.parked.open && parking() {
        held_release();
    }
    rc
}

/// [`flush`] without the release of the held frees: the frame being
/// recorded alone, whatever is parked.
fn flush_frame(p: &mut Pvr) -> i32 {
    let mut term = [0u32; 3];
    let mut term_gpu = 0u64;

    if !p.b.inited || !p.b.frame_open {
        return 0;
    }
    /* a mipmap chain left pending reads level 0 as it is before this kick */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    lazy_frame_submits(p);

    /* A kick with nothing to tile leaves the region headers as the geometry
     * phase found them, and a freshly allocated HWRT set is zeros: the
     * fragment phase's IPF then follows a null pointer (BIF fault at VA 0,
     * tag IPF_OTHERS -- the IBL and effects demos, which clear a target with
     * no draw behind it). Give such a frame one covering object that writes
     * no colour, so the geometry phase writes real headers and the clear
     * still comes from the background object. */
    if p.b.ndraws == 0 && p.b.frame_quads == 0 {
        let mut q = GlesDraw::ZERO;

        q.target_gpu = p.b.target_gpu;
        q.target_w = p.b.target_w;
        q.target_h = p.b.target_h;
        q.target_format = p.b.target_format;
        q.samples = p.b.samples as u8;
        q.flip_y = p.b.target_flip_y;
        let _ = record_frame_quad(p, &q, false, false, false, false);
    }
    let b = &mut p.b;

    /* trailing PPP terminate block (after the last draw's PPP block, or a
     * standalone one for a clear-only frame) + STREAM_TERMINATE */
    if b.term_gpu != 0 {
        term_gpu = b.term_gpu;
    } else {
        let mut why = PvrVdmFieldRefusal::ZERO;
        // SAFETY: `term` holds the three dwords the builder writes.
        if unsafe { pvr_ppp_build_terminate_block(b.target_w, b.target_h, term.as_mut_ptr(), &mut why) } < 0 {
            /* a frame that cannot be closed is dropped, as below */
            let rc = vdm_field_refused(&why);
            glog_once!("pvr_backend: the frame's terminate block was refused: frame dropped");
            b.frame_open = false;
            return rc;
        }
        let rc = arena_put_words(&mut b.gen, &term, PPP_ALIGN, None, Some(&mut term_gpu));
        if rc != 0 {
            /* a frame that cannot be closed is dropped, not kept open (every
             * later draw and flush would fail on it again) */
            glog_once!("pvr_backend: no room for the frame's terminate block ({}): frame dropped", rc);
            b.frame_open = false;
            return rc;
        }
    }
    if (b.vdm_dw as usize + 2 + 1) * 4 > b.vdm.size {
        /* unreachable: every draw reserves the trailer's room */
        b.frame_open = false;
        return frame_full(FullCause::VdmStream);
    }
    {
        let base = b.vdm.cpu as *mut u32;
        let mut dw = b.vdm_dw as usize;
        let mut why = PvrVdmFieldRefusal::ZERO;
        // SAFETY: the VDM stream is CPU-mapped (alloc_mapped) and the three
        // trailer dwords fit (checked above).
        let n = unsafe { pvr_vdm_emit_ppp_state(base.add(dw), term_gpu, 3, &mut why) };
        if n < 0 {
            let rc = vdm_field_refused(&why);
            glog_once!("pvr_backend: the frame's trailing PPP state update was refused: frame dropped");
            b.frame_open = false;
            return rc;
        }
        dw += n as usize;
        // SAFETY: as above.
        dw += unsafe { pvr_vdm_emit_terminate(base.add(dw)) } as usize;
        b.vdm_dw = dw as u32;
    }
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 {
        glog!("  terminate @0x{:x}: {:08x} {:08x} {:08x}", term_gpu, term[0], term[1], term[2]);
        // SAFETY: the first vdm_dw dwords of the CPU-mapped stream were just written.
        dump_words("vdm", unsafe { core::slice::from_raw_parts(b.vdm.cpu as *const u32, b.vdm_dw as usize) });
    }

    /* per-frame frag-side data: clear colour + EOT data (framebuffer address).
     * The clear FS writes these bytes as the pixel's RGBA output registers, so
     * the clear colour is left in RGBA (pack_rgba8) order exactly like a drawn
     * solid colour; the PBE swizzle (pbe_word[0] below: BGRA for XRGB8888)
     * reorders the channels into the surface's memory layout on emit. */
    let packed = clear_uniform(b.target_format, &b.clear_rgba);
    /* Colour attachments the end-of-tile program actually emits (what the
     * pixel's four output registers hold), and whether the last one's data
     * comes back from a tile buffer. */
    let mut nrt = 0u32;
    /* The attachment slot each emitted state is for: a slot with no target
     * (gpu 0, a GL_NONE draw buffer) is skipped, so emit j can be slot i > j. */
    let mut slot_of = [0usize; PVR_BACKEND_MAX_RT as usize];
    let mut tb_emit = false;
    /* the emitted attachments that come back from tile buffers, the k-th of
     * them from tile buffer k (0 unless `tb_emit`) */
    let mut tb_emits = 0u32;
    /* this kick stores every sample of its target too, in this slot of the
     * sample stores ([`MsStores`]) */
    let store_slot;
    {
        let mut col = [0u32; CLEAR_ATTACH_DWORDS as usize];
        let mut ed = [0u32; 3 * PVR_BACKEND_MAX_RT as usize + 2];
        let mut ec = [0u32; PVR_BACKEND_MAX_RT as usize + 2];
        let (mut dsz, mut csz) = (0u32, 0u32);
        let da = b.target_gpu;

        /* the packed colour: one dword, RGBA16F's two, an integer target's
         * one to four (`clear_uniform`; zero past what the target takes) */
        col[..4].copy_from_slice(&packed);
        /* several 8-bit or integer attachments: each attachment's packed
         * colour at its own registers (`mrt_clear_registers`; the PBE
         * converts an 8-bit one's bytes to that attachment's format) */
        if mrt_clear_dwords(b) != 0 {
            col[..4].copy_from_slice(&mrt_clear_registers(b));
        }
        mem_write(&b.bg_color, 0, &col);
        cache_flush(&b.bg_color, 0, CLEAR_ATTACH_DWORDS * 4);

        /* PBESTATE_STATE_WORD0/1 per colour attachment ([`pbe_emit_words`]:
         * the address, its source, its packing). The end-of-tile program reads attachment i's
         * pair from shared registers 2i, 2i+1; the PDS CODE that fills them
         * is generated once, by the driver, for `eot_pairs` (three, or four
         * with `pvr_render_eot_four_rt`), so the data of every render, of
         * one target or four, carries that many pairs and the unused ones
         * stay zero. */
        let nrt_want = if b.num_targets != 0 { b.num_targets as u32 } else { 1 };
        let mut emit = [0u32; 2 * PVR_BACKEND_MAX_RT as usize];
        /* a list that starts past draw buffer 0: from the register of its
         * first output ([`frame_out_base`]) */
        let mut out_regs = frame_out_base(b);

        for i in 0..nrt_want {
            let a = if i != 0 { b.targets[i as usize].gpu } else { da };
            let fmt = if i != 0 { b.targets[i as usize].format } else { b.target_format };

            /* Which attachment this state is for, and which 32-bit slot of
             * the shader's output registers it takes: attachment i emits
             * output i, and an output is one register for the 8-bit formats,
             * two for RGBA16F, an integer target's packed dwords for it
             * (`surf_out_dwords`; PBESTATE_STATE_WORD1 mrt_index at 16..18,
             * source_pos at 14..15). A 64-bit source starts at an even
             * register (pbe2_in_xe), and a pixel has four of them: the
             * compiler lays the outputs out the same way, and an attachment
             * past the fourth register is not emitted -- writing it would
             * have the USC run past its output registers, which faults the
             * GPU -- unless the shader stored it to a tile buffer, which the
             * end-of-tile program loads back from dword 0. */
            let regs = surf_out_dwords(fmt);
            let mut spos = out_regs;

            if regs >= 2 && (spos & 1) != 0 {
                spos += 1;
            }
            if tb_emit {
                /* after a spilled attachment every later one is spilled too
                 * (`mrt_layout::layout`), whatever it would take */
                spos = 0;
            } else if spos + regs > PVR_BACKEND_MAX_OUT_REGS {
                /* The compiler spills in output order, this attachment and
                 * every one after it (`chain::target_layout`), the k-th
                 * spilled one read back from tile buffer k: the last
                 * attachment alone, or, in a frame drawn per target
                 * ([`frame_spills_per_target`]), the last several
                 * ([`spill_emit_program`]).
                 * Those are all present (no GL_NONE slot among the spilled
                 * ones, `target_keys::slot_target_keys`), and the program
                 * stored each. */
                let rest = nrt_want - i;
                /* the emits of the frame: the attachments emitted so far
                 * and the spilled ones. A GL_NONE slot before them took its
                 * register and has no emit, so the program is the one of
                 * the attachments that are emitted (`eot3_tb` for ATT0,
                 * NONE, ATT2 and a spilled ATT3), the one the DOUTU below
                 * is taken from. */
                let emits = nrt + rest;
                /* (two attachments or more: slot [1] of the table is the
                 * three-attachment program of two spilled, not a
                 * one-attachment one) */
                let last = rest == 1 && emits >= 2 && b.st.eot_doutu_src0_tb_n[emits as usize] != 0;
                let several = rest >= 2
                    && frame_spills_per_target(b)
                    && b.frame_tile_buffers >= rest
                    && a != 0
                    && (i + 1..nrt_want).all(|k| b.targets[k as usize].gpu != 0)
                    && spill_emit_program(emits as u8, rest as u8).is_some_and(|p| p.doutu(&b.st) != 0);
                if b.frame_tile_buffers != 0 && (last || several) {
                    spos = 0;
                    tb_emit = true;
                } else {
                    if !b.warned_out_regs {
                        b.warned_out_regs = true;
                        glog!(
                            "pvr_backend: colour attachment {} needs output register {} of {}: not emitted",
                            i,
                            spos,
                            PVR_BACKEND_MAX_OUT_REGS
                        );
                    }
                    break;
                }
            }
            if !tb_emit {
                out_regs = spos + regs;
            }
            /* A slot with no target (gpu 0: a GL_NONE draw buffer between two
             * attachments, see resolve_targets) is configured but never
             * stored: the shader still writes its output registers, which are
             * counted above so the later slots read theirs, but it gets no
             * emit, so nothing is stored for it. A zeroed state pair would
             * store the tile to GPU address 0. Slot 0 is always the frame's
             * own target. */
            if i != 0 && a == 0 {
                continue;
            }
            let j = nrt as usize;
            slot_of[j] = i as usize;
            nrt += 1;
            tb_emits += u32::from(tb_emit);
            /* A z-only frame (no colour target, i == 0 with a == 0): its one
             * emit is the empty-tile state ([`pbe_emit_words_z_only`]). */
            let words = if a == 0 { pbe_emit_words_z_only() } else { pbe_emit_words(a, fmt, spos, j as u32) };
            emit[j * 2..j * 2 + 2].copy_from_slice(&words);
        }
        if nrt == 0 {
            nrt = 1;
        }
        /* A multisampled frame that may go on in another kick (no swap):
         * its one attachment emitted again, unresolved, into the sample
         * store ([`MsStore`]) -- a second state pair from the same output
         * registers (source_pos 0), mrt_index 1, through the two-emit
         * end-of-tile program. Not with several attachments or a tile
         * buffer (ES 2.0 has neither at 4x), and not for a z-only frame. */
        store_slot =
            if b.samples > 1 && nrt == 1 && b.num_targets <= 1 && !tb_emit && b.target_gpu != 0 && !b.frame_swapped {
                ms_store_ready(b)
            } else {
                None
            };
        if let Some(s) = store_slot {
            emit[2..4].copy_from_slice(&pbe_emit_words(b.ms.slot[s].mem.gpu, b.target_format, 0, 1));
            nrt = 2;
        }
        if nrt > 1 && b.opt(PVR_BACKEND_OPT_DEBUG) != 0 && b.mrt_log_left != 0 {
            b.mrt_log_left -= 1;
            glog!(
                "pvr_backend: {} colour attachments, emit words {:08x} {:08x} / {:08x} {:08x} / {:08x} {:08x}",
                nrt,
                emit[0],
                emit[1],
                emit[2],
                emit[3],
                emit[4],
                emit[5]
            );
            glog!(
                "pvr_backend: eot doutu[{}]=0x{:x} (1 rt: 0x{:x}), pds info 0x{:x}",
                nrt,
                b.st.eot_doutu_src0_n[nrt as usize],
                b.st.eot_doutu_src0,
                b.st.event_pixel_pds_info_n[nrt as usize]
            );
        }
        let doutu = if tb_emits > 1 {
            /* the last several from tile buffers 0.. */
            spill_emit_program(nrt as u8, tb_emits as u8).map_or(0, |p| p.doutu(&b.st))
        } else if tb_emit {
            b.st.eot_doutu_src0_tb_n[nrt as usize]
        } else if b.st.eot_doutu_src0_n[nrt as usize] != 0 {
            b.st.eot_doutu_src0_n[nrt as usize]
        } else {
            b.st.eot_doutu_src0
        };
        /* the pairs the driver's static program moves, whatever this
         * render emits (`eot_pairs`; the frame kept no more targets) */
        let pairs = b.eot_pairs.min(PVR_BACKEND_MAX_RT);
        // SAFETY: at most PVR_BACKEND_MAX_RT render targets: emit holds 2 *
        // that dwords, ed/ec the documented 3N+1 / N+1.
        if unsafe {
            pvr_pds_generate_pixel_event_tq(
                doutu,
                emit.as_ptr(),
                pairs,
                0,
                ed.as_mut_ptr(),
                ec.as_mut_ptr(),
                &mut dsz,
                &mut csz,
            )
        } != 0
        {
            /* a frame without its end-of-tile program cannot be closed */
            glog_once!("pvr_backend: the frame's end-of-tile pixel event program was refused: frame dropped");
            b.frame_open = false;
            return -EINVAL;
        }
        mem_write(&b.pds_static, b.eot_data_local, &ed[..(dsz as usize).min(ed.len())]);
        cache_flush(&b.pds_static, 0, PDS_STATIC_BYTES);
    }

    // SAFETY: all-zero is a valid PvrRenderKick; zeroing it in place (rather
    // than assigning a value) also zeroes its padding, like the C memset.
    unsafe { core::ptr::write_bytes(&mut b.kick as *mut PvrRenderKick, 0, 1) };
    b.kick.width = b.target_w;
    b.kick.height = b.target_h;
    b.kick.samples = b.samples;
    /* the context the frame began in (`frame_begin_with`): a frame parked
     * at a context switch is submitted with another context current */
    b.kick.ctx = b.frame_ctx;
    b.kick.geom.vdm_ctrl_stream_base = b.vdm.gpu;
    b.kick.geom.ppp_ctrl = if b.opt(PVR_BACKEND_OPT_PPP_CTRL) != 0 {
        b.opt(PVR_BACKEND_OPT_PPP_CTRL)
    } else {
        ppp_ctrl(b.opt(PVR_BACKEND_OPT_PRETRANSFORM) != 0)
    };
    b.kick.geom.te_psg = te_psg();

    /* CR_USC_PIXEL_OUTPUT_CTRL.width says how many output registers a pixel
     * has (ROGUE_CR_PIXEL_WIDTH: 0: 2, 1: 4, 2: 8, 3: 1); four, the most this
     * core has. */
    let pixel_width = csb::ROGUE_CR_PIXEL_WIDTH_4REGISTERS;
    b.kick.frag.usc_pixel_output_ctrl = usc_pixel_output_ctrl(pixel_width);
    /* The USC clear register is what the tiles start from (the background
     * object only runs on empty tiles); a frame that keeps its colour drew
     * the load quad first, so the register value does not matter then. */
    b.kick.frag.usc_clear_register[0] = packed[0];
    /* Several 8-bit or integer attachments ([`mrt_clear_dwords`]): each
     * output register starts from its attachment's packed colour too
     * (`mrt_clear_registers`, what the background program uploads). A frame
     * with any object on a tile starts that tile from these registers, not
     * from the background object, and a clear-only frame always has one (the
     * covering quad `flush` records): with register 0 alone, gl_test 106's
     * clear left attachments 1 and 2 at 0x00000000 while the background
     * program wrote all three (am62p-board, 5d194af8, both arms). */
    let n = mrt_clear_dwords(b) as usize;
    if n != 0 {
        let regs = mrt_clear_registers(b);
        b.kick.frag.usc_clear_register[..n].copy_from_slice(&regs[..n]);
    }
    /* The background object's depth is what the frame's depth buffer starts
     * from: the GL depth clear value (window space, 0..1), in the ZLS
     * format's encoding (24-bit unorm with a depth/stencil buffer, float
     * bits for the on-chip F32Z default). Tiles the ISP loads take the
     * stored values instead. */
    if let Some(ds_gpu) = b.frame_ds().map(|ds| ds.mem.gpu) {
        /* CR_ISP_ZLSCTL's extents count ISP TILES, not ZLS tiles, and the
         * count is rounded up to a multiple of two
         * (Mesa pvr_arch_job_render.c: rogue_get_isp_num_tiles_xy over the
         * extent already aligned to the ZLS tile size, then minus one;
         * rogue_hw_utils.h:154 divides by tile_size_x/y = 16 and
         * :161 aligns the result to 2). Dividing by ZLS_TILE instead gave
         * half the count, and the ISP then stored half the buffer: a 64x64
         * target came back with depth and stencil for y 0..31 only, so a
         * stencil written in one kick was not all there in the next, which
         * is 56 dEQP fbo.render cases (RESULTS.md at 275bb1519, 2026-09-22).
         *
         * (the draw rejected a zero size: tx, ty >= 1)
         *
         * The size is the ZLS-tile-aligned one, which is what `ds_bytes`
         * allocates and what the ISP writes. */
        let tx = align_up_pow2(b.target_w.div_ceil(ZLS_TILE) * ZLS_TILE / ISP_TILE, 2);
        let ty = align_up_pow2(b.target_h.div_ceil(ZLS_TILE) * ZLS_TILE / ISP_TILE, 2);
        let dz: f32 = if b.clear_depth < 0.0 {
            0.0
        } else if b.clear_depth > 1.0 {
            1.0
        } else {
            b.clear_depth
        };

        /* unfused multiply-add on purpose: see the floating-point note at
         * the top of the file */
        b.kick.frag.isp_bgobjdepth = (dz * 16777215.0 + 0.5) as u32;
        b.kick.frag.isp_zlsctl = isp_zlsctl_stores(tx, ty, b.load_depth, b.load_stencil, !b.swap_drops_zs)
            | if b.target_gpu == 0 { isp_zlsctl_zonlyrender() } else { 0 };
        /* packed D24S8: one buffer, the stencil base without its
         * separate-stencil enable bit (Mesa pvr_arch_job_render.c) */
        b.kick.frag.isp_zload_store_base =
            dw64(csb_pack!(ROGUE_CR_ISP_ZLOAD_BASE_pack, 2, csb::ROGUE_CR_ISP_ZLOAD_BASE { addr: dev_addr(ds_gpu) }));
        /* apart (split_zs_on): the stencil's own buffer, fetched from this
         * base (CR_ISP_STENCIL_LOAD_BASE.enable) */
        let (stencil_gpu, enable) = match b.frame_s.buf() {
            Some(i) => (b.ds[i].mem.gpu, true),
            None => (ds_gpu, false),
        };
        b.kick.frag.isp_stencil_load_store_base = dw64(csb_pack!(
            ROGUE_CR_ISP_STENCIL_LOAD_BASE_pack,
            2,
            csb::ROGUE_CR_ISP_STENCIL_LOAD_BASE { addr: dev_addr(stencil_gpu), enable }
        ));
        b.kick.frag.cmd_flags = FRAG_FLAGS_DEPTHBUFFER | FRAG_FLAGS_STENCILBUFFER;
        /* The depth-bias constant is a 24-bit integer count, which is what
         * ISP_CTL.dbias_is_int selects -- but the bit is applied with the rest
         * of isp_ctl below, not here: an OR at this point was overwritten by
         * the plain assignment that follows, so the kick never carried it.
         * That was the bug behind polygon_offset.*_with_units (the encoder
         * writes units/2^23 for the integer path while the hardware, left in
         * its float mode, scaled the constant by 2^(e-23) again and the offset
         * vanished; the slope term is unaffected, which is why the *_factor*
         * cases passed). Carried from the C and found by reading, 2026-09-22. */
    } else {
        b.kick.frag.isp_bgobjdepth = fbits(b.clear_depth);
    }
    b.kick.frag.isp_dbias_base =
        dw64(csb_pack!(ROGUE_CR_ISP_DBIAS_BASE_pack, 2, csb::ROGUE_CR_ISP_DBIAS_BASE { addr: dev_addr(b.dbias.gpu) }));
    b.kick.frag.isp_scissor_base = dw64(csb_pack!(
        ROGUE_CR_ISP_SCISSOR_BASE_pack,
        2,
        csb::ROGUE_CR_ISP_SCISSOR_BASE { addr: dev_addr(b.scissor.gpu) }
    ));
    /* the background object's stencil byte is what the frame starts from */
    b.kick.frag.isp_bgobjvals = isp_bgobjvals(b.clear_stencil);
    b.kick.frag.isp_aa = isp_aa(b.samples);
    /* dbias_is_int here, with the rest of the word, or it is lost -- see the
     * depth/stencil arm above. Set in a frame with a depth/stencil buffer,
     * so the ISP takes glPolygonOffset's constant as the 24-bit integer
     * count the encoder writes (Mesa
     * pvr_calculate_final_depth_bias_contant_factor). Measured on the AM62P
     * on Zephyr (RESULTS 1i, a53c0122 / f963dee5): dEQP polygon_offset.*
     * 10/4 with the bit clear, 14/0 set; gl_test 65 polyunit FAIL clear,
     * PASS set; the regression set 37/1 both ways, identical per case. */
    let dbias_is_int = b.frame_ds.buf().is_some();
    /* the ISP's tiles in flight from the same pixel width as the output
     * control above (Mesa pvr_arch_setup_tiles_in_flight), capped by the
     * largest fragment program's shared registers */
    b.kick.frag.isp_ctl = isp_ctl(b.samples, pixel_width_regs(pixel_width), b.frame_fs_shared_dw, dbias_is_int);
    b.kick.frag.event_pixel_pds_info = if tb_emit && b.st.event_pixel_pds_info_tb_n[nrt as usize] != 0 {
        b.st.event_pixel_pds_info_tb_n[nrt as usize]
    } else if b.st.event_pixel_pds_info_n[nrt as usize] != 0 {
        b.st.event_pixel_pds_info_n[nrt as usize]
    } else {
        b.st.event_pixel_pds_info
    };
    b.kick.frag.event_pixel_pds_data = b.eot_data_off;
    /* PBE REG_WORD0/1 per attachment: [`pbe_reg_words`]. */
    b.kick.frag.num_rt = nrt;
    for (rt, &slot) in slot_of.iter().enumerate().take(nrt as usize) {
        /* the sample store's emit (state 1): the target's words again with
         * `downscale` off, so every sample of the tile goes out, linear over
         * the target's own row pitch ([`MsStore`]) */
        if store_slot.is_some() && rt == 1 {
            let [w0, w1] = pbe_reg_words(
                b.target_format,
                b.target_alpha_bits == 0,
                b.target_w,
                b.target_h,
                b.target_pitch,
                false,
                false,
            );
            b.kick.frag.pbe_word[rt][0] = w0;
            b.kick.frag.pbe_word[rt][1] = w1;
            continue;
        }
        /* PBE register words per emitted state (its mrt_index), from the
         * attachment slot that state is for */
        let fmt = if slot != 0 { b.targets[slot].format } else { b.target_format };
        /* a chain level's frame: the target is level 1's size (one render
         * target set for the whole chain), the store is clipped to the level */
        let clipped = slot == 0 && b.frame_clip != (0, 0);
        let tw = if slot != 0 {
            b.targets[slot].w
        } else if clipped {
            b.frame_clip.0
        } else {
            b.target_w
        };
        let th = if slot != 0 {
            b.targets[slot].h
        } else if clipped {
            b.frame_clip.1
        } else {
            b.target_h
        };
        /* a three-levels render's secondary levels: their storage pitch */
        let pitch = if slot != 0 && b.frame_pitch[slot] != 0 {
            b.frame_pitch[slot]
        } else if slot != 0 {
            tw.wrapping_add(1) & !1
        } else {
            b.target_pitch
        };

        /* a view's padded rows are not a twiddled surface */
        let twiddle = rt == 0
            && b.opt(PVR_BACKEND_OPT_PBE_TWIDDLE) != 0
            && tw.is_power_of_two()
            && th.is_power_of_two()
            && pitch == tw.wrapping_add(1) & !1;
        /* a z-only frame stores nothing: its register words are zero, as
         * Mesa's (pvr_arch_job_common.c:102-111) */
        let [w0, w1] = if slot == 0 && b.target_gpu == 0 {
            [0, 0]
        } else {
            let gamma = gles_surf_is_srgb(fmt) || b.frame_gamma & (1 << slot) != 0;
            let alpha_one = rt == 0 && b.target_alpha_bits == 0;
            pbe_reg_words_gamma(fmt, gamma, alpha_one, b.target_absent[slot], tw, th, pitch, b.samples > 1, twiddle)
        };
        b.kick.frag.pbe_word[rt][0] = w0;
        b.kick.frag.pbe_word[rt][1] = w1;
    }
    /* background object: clear FS kick + colour DMA (CR_PDS_BGRND0/1/3) */
    let shader = match mrt_clear_dwords(b) {
        2 => b.bg_kick2_off,
        3 => b.bg_kick3_off,
        4 => b.bg_kick4_off,
        _ if b.target_format == GLES_SURF_RGBA16F || unorm_halves(b.target_format) => b.bg_kick2_off,
        _ => b.bg_kick_off,
    };
    b.kick.frag.pds_bgnd[0] = dw64(csb_pack!(
        ROGUE_CR_PDS_BGRND0_BASE_pack,
        2,
        csb::ROGUE_CR_PDS_BGRND0_BASE {
            shader_addr: dev_addr(shader as u64),
            texunicode_addr: dev_addr(b.bg_dma_code_off as u64),
        }
    ));
    b.kick.frag.pds_bgnd[1] = dw64(csb_pack!(
        ROGUE_CR_PDS_BGRND1_BASE_pack,
        2,
        csb::ROGUE_CR_PDS_BGRND1_BASE {
            varying_addr: dev_addr(0),
            texturedata_addr: dev_addr(b.bg_dma_data_off as u64),
        }
    ));
    /* the sizes in the fields' units (cr.xml PDS_BGRND3_SIZEINFO, as Mesa's
     * pvr_arch_cmd_buffer.c fills it): shared registers in 16s (the
     * clear-attach data), texture-state data in 4 dwords, temps in 4s */
    b.kick.frag.pds_bgnd[2] = dw64(csb_pack!(
        ROGUE_CR_PDS_BGRND3_SIZEINFO_pack,
        2,
        csb::ROGUE_CR_PDS_BGRND3_SIZEINFO {
            usc_sharedsize: CLEAR_ATTACH_DWORDS.div_ceil(16),
            pds_texturestatesize: b.bg_dma_data_dw.wrapping_mul(4).div_ceil(4),
            pds_tempsize: b.bg_dma_temps.div_ceil(4),
            ..Default::default()
        }
    ));
    /* The partial-render state, opt-in: only a frame a shipped load shader
     * can reload (super::spm::spm_load_for): one attachment -- with its 4x
     * sample store beside it, the second emit of the same output registers
     * that the PR's one emit does not need -- of one output dword at one
     * sample or 4x, or of two (an RGBA16F-class target, RG32UI/I,
     * RGBA16UI/I) at one sample; no tile buffer, not a chain level. */
    let mut pr_slot = None;
    if b.opt(PVR_BACKEND_OPT_PARTIAL_RENDER) != 0
        && b.target_gpu != 0
        && (nrt == 1 || store_slot.is_some() && nrt == 2)
        && !tb_emit
        && b.frame_clip == (0, 0)
    {
        /* the pixel's dwords from the surface format, not from the clear
         * program: an integer target of two or four dwords and an RGBA32F
         * one start from the one-dword clear too. 0 (no state) for a list
         * the several-attachment clear covers, one past draw buffer 0
         * included: its output is not at register 0. */
        let dwords =
            if mrt_clear_dwords(b) == 0 && frame_out_base(b) == 0 { surf_out_dwords(b.target_format) } else { 0 };
        if let Some(load) = super::spm::spm_load_for(dwords, b.samples.max(1)) {
            let doutu = if b.st.eot_doutu_src0_n[1] != 0 { b.st.eot_doutu_src0_n[1] } else { b.st.eot_doutu_src0 };
            pr_slot = pr_fill(b, doutu, load);
        }
    }

    /* publish everything the GPU reads */
    cache_flush(&b.pds.mem, 0, b.pds.bump);
    cache_flush(&b.gen.mem, 0, b.gen.bump);
    cache_flush(&b.vdm, 0, b.vdm_dw * 4);

    if PVR_BACKEND_TRACE {
        glog!(
            "pvr_backend: flush {} draw(s) {}x{} vdm_dw={} clear=0x{:08x} zls={}{}",
            b.ndraws,
            b.target_w,
            b.target_h,
            b.vdm_dw,
            packed[0],
            if b.frame_ds.buf().is_some() { "store" } else { "off" },
            if b.load_depth { "+load" } else { "" }
        );
    }
    if b.opt(PVR_BACKEND_OPT_DEBUG) != 0 {
        let k = &b.kick;

        glog!(
            "  frag: epds_data=0x{:x} pbe0=0x{:x} pbe1=0x{:x} bgnd0=0x{:x} bgnd1=0x{:x} bgnd3=0x{:x}",
            k.frag.event_pixel_pds_data,
            k.frag.pbe_word[0][0],
            k.frag.pbe_word[0][1],
            k.frag.pds_bgnd[0],
            k.frag.pds_bgnd[1],
            k.frag.pds_bgnd[2]
        );
        glog!(
            "  geom: vdm=0x{:x} ppp_ctrl=0x{:x} te_psg=0x{:x} target=0x{:x}",
            k.geom.vdm_ctrl_stream_base,
            k.geom.ppp_ctrl,
            k.geom.te_psg,
            b.target_gpu
        );
    }
    b.frame_open = false;
    b.ds_refused_logged = false; /* the next frame logs its own refusal */

    /* The frame's visibility tests count into a result area of its own,
     * zeroed now, read once the kick has completed (`vis_fold`). */
    let vis_frame = core::mem::take(&mut b.vis_frame);
    let vis_slot = if vis_frame != 0 { vis_take_slot(b) } else { None };
    if let Some(i) = vis_slot {
        let off = (i * VIS_SLOT_BYTES) as u32;
        mem_write(&b.vis, off, &[0u32; GLES_QUERY_HANDLES as usize]);
        cache_flush(&b.vis, off, VIS_SLOT_BYTES as u32);
        let gpu = b.vis.gpu + off as u64;
        b.kick.frag.isp_oclqry_base =
            dw64(csb_pack!(ROGUE_CR_ISP_OCLQRY_BASE_pack, 2, csb::ROGUE_CR_ISP_OCLQRY_BASE { addr: dev_addr(gpu) }));
        b.kick.frag.cmd_flags |= FRAG_FLAGS_GETVISRESULTS;
    } else if vis_frame != 0 {
        b.vis_lost |= vis_frame; /* no area: those queries answer "passed" */
    }

    /* a chain on the transfer queue completes before the next kick goes
     * out, or (feature `pvr-tq-fence`) before the GPU starts it */
    #[cfg(feature = "pvr-tq-mipmap")]
    if TQ_FENCE {
        b.tq_fence_kick();
    } else {
        b.tq_settle();
    }
    /* The geometry's fence: a vertex shader of the frame samples what kick
     * `geom_after` writes ([`Backend::vs_samples`]). While that kick is in
     * flight the kick names it and the driver queues the geometry command
     * behind a fence on the GPU; one that has completed is not named, and
     * the kick is what it was. Asked only for a frame that noted one. */
    let geom_after = core::mem::take(&mut b.geom_after);
    if geom_after > 0 && geom_after > b.completed_fence() {
        b.kick.frag.geom_after = driver_fence(geom_after);
    }
    let Some(submit) = osal::ops().and_then(|o| o.submit) else {
        return -ENODEV; /* pvr_backend_init() checked it */
    };
    // SAFETY: the OSAL's submit takes the kick descriptor and its size.
    let fence = unsafe { submit(&b.kick as *const PvrRenderKick as *const c_void, size_of::<PvrRenderKick>()) };
    if fence < 0 {
        glog_once!("pvr_backend: submit failed ({})", fence as i32);
        b.vis_lost |= vis_frame;
        return fence as i32;
    }
    if let Some(i) = vis_slot {
        (b.vis_fence[i], b.vis_mask[i]) = (fence, vis_frame);
    }
    if let Some(i) = pr_slot {
        b.pr.scratch[i].fence = fence;
    }
    /* The kick runs while the application records the next frame; the GPU
     * executes kicks in order, so a later kick that samples this target or
     * loads its depth/stencil needs no wait. pvr_backend_finish() (glFinish,
     * read-back, context switch) and the frame-set reuse above wait. */
    b.sets[b.cur].fence = fence;
    /* what was stamped with the frame's earlier numbers is in this kick */
    (b.sets[b.cur].ids, b.sets[b.cur].nids) = (b.frame_ids, b.frame_nids);
    b.frame_nids = 0;
    b.last_fence = fence;
    b.draws_total = b.draws_total.wrapping_add(b.ndraws);
    b.quads_total = b.quads_total.wrapping_add(b.frame_quads);
    b.tiles_total = b.tiles_total.wrapping_add(b.target_w.wrapping_add(15) / 16 * (b.target_h.wrapping_add(15) / 16));
    b.kicks = b.kicks.wrapping_add(1);
    /* Bring-up: what the first kicks of a run were, to see how many a frame
     * costs and why (a new target, more attachments, a frame the application
     * ended, or a split). */
    if b.kick_log_left != 0 {
        b.kick_log_left -= 1;
        glog!(
            "pvr_backend: kick {}: target 0x{:x} {}x{} fmt {} rt {}, {} draws, {} quads{}",
            fence,
            b.target_gpu,
            b.target_w,
            b.target_h,
            b.target_format,
            nrt,
            b.ndraws,
            b.frame_quads,
            match (b.frame_ds.buf().is_some(), store_slot.is_some()) {
                (true, true) => ", ds, samples",
                (true, false) => ", ds",
                (false, true) => ", samples",
                (false, false) => "",
            }
        );
    }
    /* the sample store: this kick filled it with every sample of the
     * target, or wrote the target without them */
    let target = MsStoreTarget {
        gpu: b.target_gpu,
        w: b.target_w,
        h: b.target_h,
        pitch: b.target_pitch,
        format: b.target_format,
        samples: b.samples,
    };
    b.ms.settle(target, store_slot);
    ds_settle(b);
    if b.swap_drops_zs {
        /* the swap dropped it (pvr_backend_surface_swapped): this kick
         * stored nothing, so the buffer holds no plane GL keeps (EGL 1.5
         * 3.10.1) */
        b.swap_drops_zs = false;
        b.swap_zs_dropped = b.swap_zs_dropped.wrapping_add(1);
        for slot in [b.frame_ds, b.frame_s] {
            if let Some(i) = slot.buf() {
                b.ds[i].valid = false;
                b.ds[i].planes = [Plane::UNDEFINED; 2];
            }
        }
        return 0;
    }
    if let Some(i) = b.frame_s.buf() {
        b.ds[i].valid = true; /* the ISP stores the separate stencil too */
    }
    if let Some(i) = b.frame_ds.buf() {
        b.ds[i].valid = true; /* the ISP stores this kick's depth/stencil */
        if b.opt(PVR_BACKEND_OPT_DS_DUMP) != 0 {
            let rc = b.wait_fence(fence, osal::OSAL_WAIT_SITE_DS_DUMP);
            if rc != 0 {
                return rc;
            }
            ds_dump(&b.ds[i], fence);
        }
    }
    0
}

/// `YakoglBackend::surface_swapped`: `eglSwapBuffers` is posting the window
/// surface whose colour buffer is at `surface_gpu`, before the swap's flush.
/// The open frame rendering into that surface ends with that flush: its
/// kick keeps no samples for a next kick ([`MsStore`]).
///
/// The swap also drops the window's depth/stencil (EGL 1.5 3.10.1: they are
/// undefined after `eglSwapBuffers`): with a depth/stencil buffer behind the
/// frame, the flush that follows stores no depth/stencil (the ZLS store bits
/// off) and the buffer is marked not valid with its planes undefined, so the
/// next frame initialises it instead of loading it. Only that kick changes.
/// The V3D backend does the same (`v3d_surface_swapped`); the hook is called
/// for window surfaces only (`egl.rs`: a pbuffer swap "has no effect").
/// Measured on the AM62P (RESULTS.md at 275bb1519, "the swap drops the window's
/// depth/stencil": glmark2 315 -> 550, gl_test 37/38 both ways).
#[no_mangle]
pub extern "C" fn pvr_backend_surface_swapped(surface_gpu: u64) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };
    if !b.inited || !b.frame_open || b.target_gpu != surface_gpu {
        return;
    }
    b.frame_swapped = true;
    if b.frame_ds.buf().is_some() {
        b.swap_drops_zs = true;
    }
}

/// `YakoglBackend::texture_released`: the GL core is about to free the
/// storage `[base_gpu, + bytes)` of a texture or renderbuffer. The one thing
/// this backend keeps for such storage is the sample store of a 4x target
/// ([`MsStores`], keyed by the target's address): a 4x renderbuffer deleted or
/// specified again can come back at the same address and size, and its next
/// frame must not load the samples of the old one. The store's memory goes
/// back with it ([`MsStores::release`]; kept for the next 4x target while
/// the open frame draws into the storage).
#[no_mangle]
pub extern "C" fn pvr_backend_texture_released(base_gpu: u64, bytes: u64) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    if !p.b.inited {
        return;
    }
    /* a parked frame that renders into the storage is submitted before the
     * free is scheduled, so its kick is among those the free waits for */
    let end = base_gpu.saturating_add(bytes);
    let f = &p.b.parked;
    if f.open && f.targets[..f.num_targets as usize].iter().any(|t| (base_gpu..end).contains(&t.gpu)) {
        let rc = flush_parked(p);
        if rc != 0 {
            glog_once!("pvr_backend: the parked frame did not submit ({}) before its target went", rc);
        }
    }
    #[cfg(feature = "pvr-twiddled-maps")]
    super::twiddled_copy::released(base_gpu, bytes, held_free);
    /* a chain left pending on the storage is never built */
    #[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-tq-mipmap"))]
    super::lazy_chain::released(base_gpu, end);
    let b = &mut p.b;
    let open = b.frame_open.then_some(b.target_gpu);
    b.ms.release(base_gpu, end, open);
}

#[no_mangle]
pub extern "C" fn pvr_backend_flush() -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };
    /* everything recorded: the parked frame first (it is the older one in
     * GL's order), then the frame being recorded. One of the two alone for
     * a hook that asks so ([`flush_scoped`]). */
    let scope = FLUSH_SCOPE.load(core::sync::atomic::Ordering::Relaxed);
    if scope == FLUSH_PARKED {
        return public_rc(flush_parked(p));
    }
    let parked = if scope == FLUSH_RECORDED { 0 } else { flush_parked(p) };
    let rc = public_rc(flush(p));
    let rc = if parked != 0 { public_rc(parked) } else { rc };
    if rc != 0 || p.b.opt(PVR_BACKEND_OPT_ONE_IN_FLIGHT) == 0 {
        return rc;
    }
    /* PVR_BACKEND_OPT_ONE_IN_FLIGHT: the kick just submitted completes
     * before the next one is recorded */
    let last = p.b.last_fence;
    let rc = p.b.wait_fence(last, osal::OSAL_WAIT_SITE_FINISH);
    if rc != 0 {
        glog_once!("pvr_backend: one kick in flight: kick {} did not complete ({})", last, rc);
    }
    rc
}

#[no_mangle]
pub extern "C" fn pvr_backend_finish() -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };

    /* every kick submitted. A parked frame is not one and stays: the swap
     * of a window that must be complete finishes, and must not cut a page
     * another context left open. Who depends on the parked frame submits
     * it first (`pvr_backend_flush`, `pvr_backend_wait_kick`,
     * `pvr_submit_parked`). */
    b.wait_fence(b.last_fence, osal::OSAL_WAIT_SITE_FINISH)
}

#[no_mangle]
pub extern "C" fn pvr_backend_finish_previous() -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };

    /* Everything but the most recent kick: the swap's wait where the GL
     * core has no kick of the previous frame to wait for (the first swap,
     * a pbuffer); a window's later swaps wait for that kick
     * (`pvr_backend_wait_kick`). Waiting by fence, not by set: with several
     * sets in flight the "other" set is not the previous kick. */
    let target = if b.last_fence > 1 { b.last_fence - 1 } else { 0 };
    b.wait_fence(target, osal::OSAL_WAIT_SITE_SWAP)
}

/// `YakoglBackend::wait_kick`: wait until kick `kick_id` has completed,
/// submitting nothing recorded after it. The fence is found from the id by
/// its distance back from the last kick, across the wrap of the u32 too
/// ([`Backend::fence_of_id`]). The kick being
/// recorded is submitted first, then waited for. Every GL context submits
/// through this one backend state, so the ids are one sequence, and the GPU
/// runs the kicks in submission order (see the submit in `flush`): the
/// kicks before it are complete too, and the ones after it keep running.
/// The swap of a pipelined or double-buffered window waits this way for the
/// last kick of its previous frame (`eglSwapBuffers`); so do the sync waits.
#[no_mangle]
pub extern "C" fn pvr_backend_wait_kick(kick_id: u32) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let p = unsafe { PVR.get() };

    if kick_id == 0 {
        return 0; /* "no kick" */
    }
    /* a number of the parked frame: that frame is submitted, and its kick
     * (or the kick of a frame that took its numbers over) waited for */
    if p.b.names_parked(kick_id) {
        let rc = public_rc(flush_parked(p));
        if rc != 0 {
            return rc;
        }
    }
    let fence = match p.b.fence_of_id(kick_id) {
        Some(f) if !p.b.names_recorded(kick_id) => f,
        _ => {
            /* the kick being recorded, or an earlier number of it: submit
             * it (a flush with nothing recorded submits nothing, and the
             * last kick is waited for) */
            let rc = public_rc(flush(p));
            if rc != 0 {
                return rc;
            }
            let last = p.b.last_fence;
            return p.b.wait_fence(last, osal::OSAL_WAIT_SITE_KICK);
        }
    };
    /* the kick itself, and the later kick the number also stands for */
    let fence = fence.max(p.b.alias_fence(kick_id));
    p.b.wait_fence(fence, osal::OSAL_WAIT_SITE_KICK)
}

/// # Safety
/// `kicks` and `waits` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_counters(kicks: *mut u32, waits: *mut u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };

    // SAFETY: null or valid, per the contract above.
    unsafe {
        if !kicks.is_null() {
            *kicks = b.kicks;
        }
        if !waits.is_null() {
            *waits = b.waits;
        }
    }
}

/// Objects recorded and 16x16 tiles covered by every kick so far: with the
/// kick latency (`yakogl_zephyr_gpu_times`) this says whether a slow frame is
/// geometry, pixels or per-kick overhead.
///
/// # Safety
/// `draws` and `tiles` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_workload(draws: *mut u32, tiles: *mut u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };

    // SAFETY: null or valid, per the contract above.
    unsafe {
        if !draws.is_null() {
            *draws = b.draws_total;
        }
        if !tiles.is_null() {
            *tiles = b.tiles_total;
        }
    }
}

/// What the kicks carried beyond the application's draws: full-screen quads
/// the driver added (colour reload / clear) and kicks a frame was split into.
///
/// # Safety
/// `quads` and `splits` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_overhead(quads: *mut u32, splits: *mut u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };

    if !quads.is_null() {
        // SAFETY: the caller guarantees the pointer is writable.
        unsafe { *quads = b.quads_total };
    }
    if !splits.is_null() {
        // SAFETY: the caller guarantees the pointer is writable.
        unsafe { *splits = b.splits_total };
    }
}

#[no_mangle]
pub extern "C" fn pvr_backend_kick_id() -> u32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };

    b.cur_id() /* the kick being recorded */
}

/// Fence waits that timed out since the process started: a read-back after
/// one of them reads whatever the GPU had finished, not the frame asked for,
/// so a harness counts them around a check instead of trusting its pixels.
#[no_mangle]
pub extern "C" fn pvr_backend_wait_timeouts() -> u32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    unsafe { PVR.get().b.wait_timeouts }
}

/// What [`pvr_backend_pr_scratch_peek`] found (`struct pvr_backend_pr_scratch`,
/// pvr_backend.h; ffi_layout_check.c pins its size).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PvrBackendPrScratch {
    /// The scratch's size.
    pub dwords: u32,
    /// Dwords that are 0.
    pub zero: u32,
    /// Dwords that are not 0 and equal `clear_value`.
    pub clear: u32,
    /// Every other dword.
    pub other: u32,
    /// The index and value of the first of those (both 0 when `other` is 0).
    pub first_other_index: u32,
    pub first_other_value: u32,
}

const _: () = assert!(size_of::<PvrBackendPrScratch>() == 24);

/// A diagnostic: what is in the SPM scratch of the last kick that got a
/// filled frag_pr block ([`PVR_BACKEND_OPT_PARTIAL_RENDER`]). Call it after
/// glFinish: it waits for nothing and submits nothing. It invalidates the CPU
/// cache over the scratch and reads it through its CPU mapping; no GPU word
/// changes. `clear_value` is the packed clear colour.
///
/// No separate fill is needed to tell an unwritten scratch: the OSALs this
/// back end runs on zero an allocation (the driver's pool on Zephyr,
/// linux.c, baremetal.c), so a scratch no partial render has stored into
/// counts as all `zero`. The back end reuses the scratch for each later kick of the same
/// size, samples and load shader without clearing it, so it holds what every
/// partial render of that combination left there; it is zeroed when another
/// combination takes its slot over ([`pr_scratch_for`]). With `clear_value` 0 those
/// dwords count as `zero`, not `clear`.
///
/// Returns 0; -EINVAL for a null `out`; -ENOENT when no kick has been filled
/// since the back end started, or the last one's scratch was given up for a
/// combination that then got none; -EIO when the scratch has no CPU mapping. On an
/// error `out` is left as it was.
///
/// # Safety
/// `out` is null or writable.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_pr_scratch_peek(clear_value: u32, out: *mut PvrBackendPrScratch) -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    if out.is_null() {
        return -EINVAL;
    }
    let Some(s) = b.pr.last_filled.map(|i| b.pr.scratch[i]) else {
        return -ENOENT;
    };
    let bytes = s.bytes as usize;
    if s.mem.cpu.is_null() || bytes > s.mem.size {
        return -EIO;
    }
    // SAFETY: the live CPU mapping of the scratch, `bytes` of it (checked).
    unsafe { osal::cache_invd(s.mem.cpu, bytes) };
    let mut r = PvrBackendPrScratch { dwords: (bytes / 4) as u32, ..Default::default() };
    for i in 0..r.dwords {
        // SAFETY: inside the mapping (above), page aligned; volatile, the GPU
        // wrote it.
        let v = unsafe { core::ptr::read_volatile((s.mem.cpu as *const u32).add(i as usize)) };
        if v == 0 {
            r.zero += 1;
        } else if v == clear_value {
            r.clear += 1;
        } else {
            if r.other == 0 {
                (r.first_other_index, r.first_other_value) = (i, v);
            }
            r.other += 1;
        }
    }
    // SAFETY: the caller's contract.
    unsafe { out.write(r) };
    0
}

/// Draws and clears refused since the process started because their
/// depth/stencil buffer could not be allocated or its contents were lost
/// that way (`ds_refuse_lost`): each is a GL_OUT_OF_MEMORY the application saw.
#[no_mangle]
pub extern "C" fn pvr_backend_ds_refused() -> u32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    unsafe { PVR.get().b.ds_refused }
}

/// [`ds_report`]'s line into `buf` (`cap` bytes, NUL-terminated,
/// truncated to fit). For the OSAL's report at process exit.
///
/// # Safety
/// `buf` is null or writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_ds_report(buf: *mut c_char, cap: usize) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    // SAFETY: the caller's contract.
    let mut w = unsafe { crate::util::CStrWriter::new(buf, cap) };
    /* CStrWriter never fails: it truncates */
    let _ = ds_report(b, &mut w);
}

/// The newest kick that may read GPU memory freed now, given the newest kick
/// submitted: the kick being recorded (`last_submitted + 1`) while a frame is
/// open, else `last_submitted` itself. The backend submits only from
/// [`flush`], which closes the frame, so with no frame open no unsubmitted
/// kick holds anything; the memory is free once `last_submitted` completes
/// (docs/notes/pvr-render-pool.md, mechanism 2). The OSAL
/// uses it under `CONFIG_YAKOGL_PVR_POOL_RECLAIM`; it tags every free
/// `last_submitted + 1` otherwise.
#[no_mangle]
pub extern "C" fn pvr_backend_free_fence(last_submitted: u32) -> u32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    let next = last_submitted.wrapping_add(1).max(1); /* 0 is no kick's fence */

    /* a chain on the transfer queue reads and writes its texture after the
     * last kick submitted has completed: memory freed meanwhile is held for
     * the next kick, which goes out only once the chain is done (`flush`) */
    #[cfg(feature = "pvr-tq-mipmap")]
    if b.inited && b.tq_busy() {
        return next;
    }
    if b.inited && (b.frame_open || b.parked.open) {
        next
    } else {
        last_submitted
    }
}

/// The frame sets the next backend init builds
/// (`CONFIG_YAKOGL_PVR_FRAME_SETS`, `_ARENA_GEN_KB`, `_ARENA_PDS_KB`; the
/// Zephyr OSAL calls this before the backend starts): `sets` kicks recorded
/// ahead of the GPU, each with a GENERAL arena of `gen_kib` and a PDS arena
/// of `pds_kib`. The defaults are 4 x (1024 + 768 KiB). Refused, with nothing changed: -EBUSY once the backend runs with
/// another configuration (the arenas exist; asking for the one it has is
/// 0, as a repeated OSAL init does), -EINVAL for 0 or more than 4 sets, for an arena
/// smaller than one draw's worst case (GEN 16 KiB, PDS 8 KiB), or larger
/// than the sizes before the measurement (4096 KiB GENERAL, 1024 KiB PDS).
#[no_mangle]
pub extern "C" fn pvr_backend_set_frame_arenas(sets: u32, gen_kib: u32, pds_kib: u32) -> i32 {
    // SAFETY: single-threaded by contract; no other reference is live.
    let p = unsafe { PVR.get() };
    let (gen, pds) = (gen_kib.saturating_mul(1024), pds_kib.saturating_mul(1024));
    // SAFETY: as above.
    let cur = unsafe { *ARENA_CFG.get() };
    if p.b.inited {
        /* a repeated OSAL init asks for what the backend already has */
        let same = cur.sets == sets as usize && cur.gen_bytes == gen && cur.pds_bytes == pds;
        return if same { 0 } else { -EBUSY };
    }
    if sets == 0
        || sets as usize > PVR_BACKEND_FRAME_SETS
        || !(GEN_PER_DRAW_MAX..=ARENA_GEN_MAX).contains(&gen)
        || !(PDS_PER_DRAW_MAX..=ARENA_PDS_MAX).contains(&pds)
    {
        return -EINVAL;
    }
    // SAFETY: as above.
    unsafe { *ARENA_CFG.get() = ArenaCfg { sets: sets as usize, gen_bytes: gen, pds_bytes: pds } };
    0
}

/// Before a frame's arenas are reset: what the frame just recorded used.
fn note_arena_hw(b: &mut Backend) {
    let used = [b.gen.bump, b.pds.bump, b.vdm_dw.saturating_mul(4)];
    for (hw, u) in b.arena_hw.iter_mut().zip(used) {
        *hw = (*hw).max(u);
    }
}

/// The backend's lines of the run-end owner report
/// (`CONFIG_YAKOGL_PVR_POOL_OWNERS`,
/// docs/notes/pvr-render-pool.md): the frame sets with their
/// arenas' high-water marks, the persistent programs and tables, and the
/// depth/stencil buffers. Returns their KiB.
#[no_mangle]
pub extern "C" fn pvr_backend_pool_owners() -> u64 {
    use crate::osal::OwnerTally;
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };
    if !b.inited {
        crate::glog!("pool owner backend: not initialised");
        return 0;
    }
    /* the last frame's use stays in the cursors until the next frame starts */
    note_arena_hw(b);
    let mut sets = OwnerTally::default();
    for fs in &b.sets {
        for m in [&fs.pds.mem, &fs.gen.mem, &fs.vdm, &fs.dbias, &fs.scissor, &fs.pds_static, &fs.bg_color] {
            sets.add(m);
        }
    }
    let mut statics = OwnerTally::default();
    for m in [
        &b.clear_fs,
        &b.clear_fs2,
        &b.clear_fs3,
        &b.clear_fs4,
        &b.fbload_fs,
        &b.fbload_vs,
        &b.mipgen_fs,
        &b.mipgen3_fs,
        &b.fbload_quad,
        &b.black_tex,
        &b.seq_idx,
    ] {
        statics.add(m);
    }
    for m in b.fbload_fs_rt.iter().chain(b.fbload_fs_int.iter()).chain(b.clear_mask_fs.iter()) {
        statics.add(m);
    }
    for m in b.fbload_fs_at.iter().flatten().chain(b.clear_fs_at.iter().flatten()) {
        statics.add(m);
    }
    for m in b.fbload_tb.iter().chain(b.clear_tb.iter()) {
        statics.add(m);
    }
    let mut ds = OwnerTally::default();
    for s in &b.ds {
        ds.add(&s.mem);
    }
    /* the sample store ([`MsStore`]) beside the depth/stencil buffers: the
     * per-sample memory a multisampled frame keeps across a split */
    for s in &b.ms.slot {
        ds.add(&s.mem);
    }
    /* the partial render's load shader, programs and scratches: nothing
     * unless PVR_BACKEND_OPT_PARTIAL_RENDER built them */
    for m in b.pr.mems() {
        statics.add(m);
    }
    let kib =
        sets.report("backend frame sets") + statics.report("backend statics") + ds.report("backend depth/stencil");
    let size = |m: &OsalGpuMem| m.size as u32;
    crate::glog!(
        "pool owner backend frame arenas high-water: general {} of {} bytes, pds {} of {} bytes, vdm {} of {} bytes ({} sets)",
        b.arena_hw[0],
        size(&b.sets[0].gen.mem),
        b.arena_hw[1],
        size(&b.sets[0].pds.mem),
        b.arena_hw[2],
        size(&b.sets[0].vdm),
        b.nsets
    );
    kib
}

#[no_mangle]
pub extern "C" fn pvr_backend_kick_pending(kick_id: u32) -> bool {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };

    if kick_id == 0 {
        return false;
    }
    /* a frame not submitted yet under an earlier number of it, or a kick
     * still running that an earlier number stands for */
    if b.names_parked(kick_id) || b.names_recorded(kick_id) {
        return true;
    }
    let done = b.completed_fence();
    b.number_of_id(kick_id) > b.number_of_fence(done) || b.alias_fence(kick_id) > done
}

/// Frames parked, parked frames taken up again by a draw into their target,
/// and parked frames submitted because something depended on them, since
/// the back end started. An instrument for the board session and the host
/// tests; no product code reads it.
///
/// # Safety
/// Each pointer is null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn pvr_backend_parked_counters(parks: *mut u32, resumes: *mut u32, submits: *mut u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    for (out, v) in [(parks, b.parks), (resumes, b.park_resumes), (submits, b.park_submits)] {
        if !out.is_null() {
            // SAFETY: valid for a write, per the contract above.
            unsafe { *out = v };
        }
    }
}

/// `BackendHooks::set_parking`: `eglMakeCurrent` may park from now on (or
/// no longer). Turning it off submits what is parked and lets the held
/// frees go. True: this back end parks.
pub fn pvr_set_parking(on: bool) -> bool {
    use core::sync::atomic::Ordering;
    // SAFETY: single-threaded by contract; the GL core calls this outside
    // the back end's entry points.
    let inited = unsafe { PVR.get() }.b.inited;
    if !on && PARKING.load(Ordering::Relaxed) && inited {
        unpark();
    }
    PARKING.store(on, Ordering::Relaxed);
    if on {
        osal::set_free_hooks(Some(free_hold), Some(alloc_refused));
    } else {
        osal::set_free_hooks(None, None);
    }
    true
}

/// `BackendHooks::open_frame_target`: the address of colour attachment 0 of
/// the frame being recorded (0: no frame, or none to park).
pub fn pvr_open_frame_target() -> u64 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    if b.inited && parking() && b.frame_open && !b.parked.open {
        b.target_gpu
    } else {
        0
    }
}

/// `BackendHooks::park_frame`: [`frame_park`].
pub fn pvr_park_frame() -> bool {
    // SAFETY: single-threaded by contract; taken once per entry point.
    frame_park(unsafe { &mut PVR.get().b })
}

/// `BackendHooks::flush_recorded`: submit the frame being recorded and
/// leave the parked one. None with nothing parked: the GL core's flush is
/// the table's, as before.
pub fn pvr_flush_recorded() -> Option<i32> {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    (b.inited && b.parked.open).then(|| flush_scoped(FLUSH_RECORDED))
}

/// The frame being recorded alone, as [`pvr_flush_recorded`] submits it,
/// for the back end's own tests (no table is installed there).
#[cfg(test)]
pub(super) fn pvr_backend_flush_recorded_for_tests() -> i32 {
    // SAFETY: single-threaded by contract; taken once per entry point.
    public_rc(flush(unsafe { PVR.get() }))
}

/// `BackendHooks::kick_parked`: `kick_id` is a number of the parked frame.
pub fn pvr_kick_parked(kick_id: u32) -> bool {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    b.inited && kick_id != 0 && b.names_parked(kick_id)
}

/// `BackendHooks::submit_parked`: [`flush_parked`], for a dependent the GL
/// core found.
pub fn pvr_submit_parked() {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    if b.inited && b.parked.open {
        let rc = flush_scoped(FLUSH_PARKED);
        if rc != 0 {
            glog_once!("pvr_backend: the parked frame did not submit ({})", rc);
        }
    }
}

/// `BackendHooks::last_kick`: the number of the last kick submitted (0:
/// none). `kick_id() - 1` is that only while no frame was ever parked: a
/// parked frame's number is a hole below the next kick's.
pub fn pvr_last_kick() -> Option<u32> {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &PVR.get().b };
    b.inited.then(|| if b.last_fence == 0 { 0 } else { kick_id_of(b.number_of_fence(b.last_fence)) })
}

/// Let `last` be the id of the last kick submitted, so a test can stand
/// before the wrap of the ids (tests/pvr_kick_wrap.rs). At least one kick was
/// submitted, every one has completed, and no frame is open or parked.
#[cfg(feature = "host-test")]
pub fn set_last_kick(last: u32) {
    // SAFETY: single-threaded by contract; taken once per entry point.
    let b = unsafe { &mut PVR.get().b };
    assert!(b.inited && !b.frame_open && !b.parked.open, "a frame is open or parked");
    assert!(b.last_fence != 0 && b.completed_fence() >= b.last_fence, "no kick yet, or one runs");
    b.nholes = 0;
    b.id_base = i64::from(last) - b.last_fence;
}

/// The PowerVR implementation of the backend contract (`crate::backend`).
#[no_mangle]
pub static yakogl_backend_pvr: YakoglBackend = YakoglBackend {
    name: c"PowerVR BXS (Rogue XE)".as_ptr(),
    /* The vertex fetch is a DMA of dwords: it reads float32 as it lies, and
     * hands any other source format's raw words to a vertex shader that
     * decodes them (GLES_ATTRIBF_RAW, issue #29188; Mesa's pvr does the
     * same, pco_nir_pvi). The GL core converts the rest: client arrays,
     * and a program whose decoding variant cannot be had. */
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_RAW)
        /* record_draw copies staged data into the GENERAL arena */
        | gles_attribf_bit(GLES_ATTRIBF_STAGED_ON_HEAP),
    /* the PBE writes an RGBA8888 target as R,G,B,A */
    rt_rgba8888_is_bgra: false,
    /* the TPU walks the chain itself from one base and one stride: the
     * packed layout is what it wants */
    mip_level_align: 0,
    /* the TPU reads a block format from the twiddled block grid, not rows */
    compressed_blocks_in_rows: false,
    /* a cube map and a 3D texture are sampled by the shader here (glsl2usc
     * rewrites them), so the backend only ever sees one 2D image */
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(pvr_backend_init),
    shutdown: Some(pvr_backend_shutdown),
    draw: Some(pvr_backend_draw),
    flush: Some(pvr_backend_flush),
    finish: Some(pvr_backend_finish),
    finish_previous: Some(pvr_backend_finish_previous),
    kick_id: Some(pvr_backend_kick_id),
    kick_pending: Some(pvr_backend_kick_pending),
    heap_base: Some(pvr_backend_heap_base),
    counters: Some(pvr_backend_counters),
    /* keeps nothing per texel storage (it samples the GL core's own) but
     * the sample store of a 4x target, which a release makes stale */
    texture_released: Some(pvr_backend_texture_released),
    /* depth/stencil stay in the GL core's hands across a swap */
    surface_swapped: Some(pvr_backend_surface_swapped),
    texture_uploaded: None,
    /* a 2D RGBA8 chain is made on the GPU, one quad per level, into the GL
     * core's own storage (`pvr_generate_mipmap`); every other chain stays the
     * GL core's CPU box filter */
    generate_mipmap: Some(pvr_generate_mipmap),
    return_mipmap_chain: Some(pvr_return_mipmap_chain),
    linear_row_align: 0,
    /* each draw's uniform arrays are snapshotted from the host arrays into
     * the frame's arena (record_draw: `vs_uniform_cpu`, `fs_uniform_cpu`);
     * the program's GPU copy was read by no draw */
    uniforms_host_only: true,
    ds_write: Some(pvr_backend_ds_write),
    stencil_resolve: Some(pvr_backend_stencil_resolve),
    /* a 4x framebuffer object is drawn as the 4x window is (CR_ISP_AA 4X,
     * the PBE's `downscale` resolving into the renderbuffer at every tile
     * store, the sample store across kicks: [`MsStore`]); one colour
     * attachment at 4x (several are refused by name in the draw), depth and
     * stencil read back at one sample a pixel (`ds_sample0`). Opt-in: the
     * `msaa-fbo` feature turns it on (host-tested, BOARD-UNVERIFIED); without
     * it the GL core reports GL_MAX_SAMPLES 1 and stores every FBO
     * single-sampled (docs/notes/es3-msaa-renderbuffers.md (c1), (f5)) */
    #[cfg(feature = "msaa-fbo")]
    max_samples: 4,
    #[cfg(not(feature = "msaa-fbo"))]
    max_samples: 0,
    /* VDMCTRL_INDEX_LIST0's index_size takes B32 (csbgen vdm.xml; Mesa
     * 26.2.1 writes it for a VK_INDEX_TYPE_UINT32 draw,
     * pvr_arch_cmd_buffer.c:8692-8694, pvr_csb_enum_helpers.h:230-235, and
     * reports fullDrawIndexUint32 and maxDrawIndexedIndexValue UINT32_MAX,
     * pvr_physical_device.c:234, 701): record_draw passes the draw's index
     * size to pvr_vdm_emit_index_list_instanced, and draw_indexed_pieces
     * cuts a u32 list as a u16 one. BOARD-UNVERIFIED: the AM62P has run u16
     * lists only (the DDK triangle test's encoding) */
    max_index_size: 4,
    /* the PDS fetches a per-instance array by the instance number: divisor 1 */
    #[cfg(not(feature = "pvr-instance-divisor"))]
    max_instance_divisor: 1,
    /* the PDS divides the instance number by each stream's divisor (Mesa's
     * multiplier and shift, pvr_pipeline_pds.c:846-864); GlesAttrib::divisor
     * is a u16, so the GL core draws larger divisors instance by instance */
    #[cfg(feature = "pvr-instance-divisor")]
    max_instance_divisor: 0xffff,
    wait_kick: Some(pvr_backend_wait_kick),
    /* the texture unit reads the storage */
    samples_texel_copies: false,
    attachment_gone: Some(pvr_backend_attachment_gone),
    depth_resolve: Some(pvr_backend_depth_resolve),
    query_begin: Some(pvr_backend_query_begin),
    query_end: Some(pvr_backend_query_end),
    query_result: Some(pvr_backend_query_result),
};

/// Append attribute `a` (first element at `base`) to the vertex-fetch streams
/// `streams[..n]`, visited in vi_reg order: an attribute that continues the
/// previous stream (same rate and stride, the next bytes, the next registers)
/// widens its DMA instead of taking a stream of its own. Returns the new count.
fn add_stream(streams: &mut [PvrPdsVertexStream], n: usize, a: &GlesAttrib, base: u64, coalesce: bool) -> usize {
    if n > 0 && coalesce {
        let prev = &mut streams[n - 1];

        if prev.per_instance == a.per_instance as u32
            && prev.divisor == stream_divisor(a)
            && prev.stride == a.stride
            && prev.address.wrapping_add(prev.dma_size as u64) == base
            && prev.dst_reg + prev.dma_size / 4 == a.vi_reg as u32
        {
            prev.dma_size += a.components as u32 * 4;
            return n;
        }
    }
    streams[n] = PvrPdsVertexStream {
        address: base,
        stride: a.stride,
        dma_size: a.components as u32 * 4,
        dst_reg: a.vi_reg as u32,
        per_instance: (a.per_instance != 0) as u32,
        divisor: stream_divisor(a),
    };
    n + 1
}

/// The divisor a stream of attribute `a` is fetched with: 0 for a
/// per-vertex attribute; for a per-instance one its GL divisor (0 read as 1)
/// under the feature pvr-instance-divisor, which the PDS divides the instance
/// number by, and 0 (no divide) without it, where the GL core hands over
/// divisor 1 only.
fn stream_divisor(a: &GlesAttrib) -> u32 {
    if cfg!(feature = "pvr-instance-divisor") && a.per_instance != 0 {
        u32::from(a.divisor.max(1))
    } else {
        0
    }
}

/* ---- the words before csbgen (tests only) --------------------------------
 * Until docs/source-form.md step 3 these words were written by hand (shifts
 * and masks in this file) or taken from the DDK capture. The tests keep them
 * as literal pins: `csbgen_words_equal_the_hand_packed_ones` proves every
 * packer call above gives these bytes, and the older tests still decode the
 * words they check against them. */
#[cfg(test)]
const TEX_IMAGE_WORD0_BASE: u64 = 0x6000_0A64;
#[cfg(test)]
const TEX_IMAGE_WORD0_BGRA: u64 = 0x6000_8864;
#[cfg(test)]
const TEX_IMAGE_WORD1_BASE: u64 = 0x0800_0000_0000_0000;
#[cfg(test)]
const TEX_IMAGE_WORD1_COMPRESSED_TPU: u64 = 1 << 54;
#[cfg(test)]
const TEX_IMAGE_WORD0_RGBA16F: u64 = (28 << 27) | 0x0A64;
#[cfg(test)]
const TEX_IMAGE_WORD0_R16F: u64 = (11 << 27) | 0x2D84;
#[cfg(test)]
const TEX_IMAGE_WORD0_R32F: u64 = (18 << 27) | 0x2D84;
#[cfg(test)]
const TEX_IMAGE_WORD0_R32F_LUMINANCE: u64 = (18 << 27) | 0x0084;
#[cfg(test)]
const TEX_IMAGE_WORD0_ETC2_RGB: u64 = (68 << 27) | 0x0A81;
#[cfg(test)]
const TEX_IMAGE_WORD0_ETC2_RGBA: u64 = (69 << 27) | 0x0A61;
#[cfg(test)]
const TEX_IMAGE_WORD0_ETC2_PT: u64 = (70 << 27) | 0x0A61;
#[cfg(test)]
const TEX_IMAGE_WORD0_RGB565: u64 = (5 << 27) | 0x8884;
#[cfg(test)]
const TEX_IMAGE_WORD0_L8: u64 = 0x0084;
#[cfg(test)]
const TEX_IMAGE_WORD0_A8: u64 = 0x16D04;
#[cfg(test)]
const TEX_IMAGE_WORD0_LA8: u64 = (7 << 27) | 0x0024;
#[cfg(test)]
const TEX_IMAGE_WORD0_R8: u64 = 0x2D84;
#[cfg(test)]
const TEX_IMAGE_WORD0_RG8: u64 = (7 << 27) | 0x0D84;
#[cfg(test)]
const TEX_SAMPLER_WORD0_LO: u32 = 0x0000_0FFF;
#[cfg(test)]
const TEX_SAMPLER_MAG_LINEAR_HI: u32 = 0x0000_0010;
#[cfg(test)]
const TEX_SAMPLER_MIN_LINEAR_HI: u32 = 0x0000_0040;
#[cfg(test)]
const TEX_SAMPLER_MIP_LINEAR_HI: u32 = 0x0000_0100;
#[cfg(test)]
const TEX_SAMPLER_WORD1_CEMEDGE_DONTFILTER_HI: u32 = 1 << 31;
#[cfg(test)]
const TEX_SAMPLER_ADDRMODE_U_SHIFT: u32 = 9;
#[cfg(test)]
const TEX_SAMPLER_ADDRMODE_V_SHIFT: u32 = 12;
#[cfg(test)]
const TEX_SAMPLER_ADDRMODE_W_SHIFT: u32 = 24;
#[cfg(test)]
const TEX_ADDRMODE_REPEAT: u32 = 0;
#[cfg(test)]
const TEX_ADDRMODE_FLIP: u32 = 1;
#[cfg(test)]
const TEX_ADDRMODE_CLAMP_TO_EDGE: u32 = 2;
#[cfg(test)]
const USC_PIXEL_OUTPUT_CTRL: u32 = 0x0007_fff9;
#[cfg(test)]
const ISP_CTL_DEFAULT: u32 = 0x8003_5000;
#[cfg(test)]
const ISP_CTL_MSAA4: u32 = 0x8003_1000;
#[cfg(test)]
const ISP_CTL_DBIAS_IS_INT: u32 = 1 << 20;
#[cfg(test)]
const ISP_BGOBJVALS_MASK: u32 = 0x0000_0100;
#[cfg(test)]
const ISP_STENCIL_BASE_SEPARATE: u64 = 1;
#[cfg(test)]
const TE_PSG_DEFAULT: u32 = 0x0002_0000;
#[cfg(test)]
const PPP_CTRL_PRETRANSFORM: u32 = 0x3;
#[cfg(test)]
const PPP_CTRL_CLIPSPACE: u32 = 0x203;
#[cfg(test)]
const PBE_SWIZZLE_RGBA: u64 = 0x6880_0000;
#[cfg(test)]
const PBE_SWIZZLE_BGRA: u64 = 0x60a0_0000;
#[cfg(test)]
const PBE_SWIZ_ONE: u64 = 4 << 29;
#[cfg(test)]
const PBE_TILERELATIVE: u64 = 1 << 57;
#[cfg(test)]
const PBE_DOWNSCALE: u64 = 1 << 56;
#[cfg(test)]
const EOT_EMIT_WORD1_FLAGS: u32 = 0x82000;
#[cfg(test)]
const ZLSCTL_FORCEZLOAD: u64 = 1 << 1;
#[cfg(test)]
const ZLSCTL_FORCEZSTORE: u64 = 1 << 2;
#[cfg(test)]
const ZLSCTL_SLOADEN: u64 = 1 << 14;
#[cfg(test)]
const ZLSCTL_ZLOADEN: u64 = 1 << 15;
#[cfg(test)]
const ZLSCTL_SSTOREEN: u64 = 1 << 18;
#[cfg(test)]
const ZLSCTL_ZSTOREEN: u64 = 1 << 19;

#[cfg(test)]
#[path = "backend_tests.rs"]
mod rig_tests;

#[cfg(test)]
#[path = "backend_csbgen_tests.rs"]
mod csbgen_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// This table is the shape the GL core's
    /// `a_generated_npot_chain_is_complete_with_repeat` runs as the mock: the
    /// TPU walks the chain itself (packed, not a layered texture unit), so
    /// the GL core lays a NPOT 2D chain out as the chain of its power-of-two
    /// extent, Mesa pvr's layout (src/gl/texture.rs `pot_chain_layout`):
    /// glmark2 terrain's 800x600 is ten levels in the 5,592,404 bytes of the
    /// 1024x1024 chain, not one level of 800 * 600 * 4 bytes.
    #[test]
    fn the_powervr_lays_a_npot_chain_out_as_its_power_of_two_extent() {
        let pvr = &yakogl_backend_pvr;
        assert_eq!((pvr.mip_level_align, pvr.native_layered_textures), (0, false));
        let (_, levels, bytes, pitch) =
            crate::gl::texture::chain_layout_npot(800, 600, 1, 4, false, 0, true, true).unwrap();
        assert_eq!((levels, bytes, pitch), (10, 5_592_404, 0));
    }

    fn attr(vi_reg: u8, components: u8, stride: u32, per_instance: u8) -> GlesAttrib {
        GlesAttrib { vi_reg, components, stride, per_instance, ..GlesAttrib::ZERO }
    }

    #[test]
    fn interleaved_attributes_share_a_stream_only_at_the_same_rate() {
        let mut st = [PvrPdsVertexStream::ZERO; 4];
        /* one buffer, one stride: pos (vi0..3) then colour (vi4..7) */
        let mut n = add_stream(&mut st, 0, &attr(0, 4, 40, 0), 0x1000, true);
        n = add_stream(&mut st, n, &attr(4, 4, 40, 0), 0x1010, true);
        assert_eq!(n, 1);
        assert_eq!((st[0].address, st[0].dma_size, st[0].dst_reg, st[0].per_instance), (0x1000, 32, 0, 0));
        /* per-instance offset + colour interleaved in the next bytes, next registers: a stream of their own
         * (indexed by the instance number), then coalesced with each other */
        n = add_stream(&mut st, n, &attr(8, 2, 40, 1), 0x1020, true);
        assert_eq!(n, 2, "a per-instance array never joins a per-vertex stream");
        n = add_stream(&mut st, n, &attr(10, 4, 40, 1), 0x1028, true);
        assert_eq!(n, 2);
        assert_eq!((st[1].address, st[1].dma_size, st[1].dst_reg, st[1].per_instance), (0x1020, 24, 8, 1));
        /* the reverse: a per-vertex array after a per-instance stream */
        n = add_stream(&mut st, n, &attr(14, 4, 40, 0), 0x1038, true);
        assert_eq!((n, st[2].per_instance), (3, 0));
        /* without coalescing every attribute is a stream */
        let n = add_stream(&mut st, 1, &attr(4, 4, 40, 0), 0x1010, false);
        assert_eq!((n, st[1].address, st[1].dst_reg), (2, 0x1010, 4));
    }

    #[test]
    fn a_target_with_no_alpha_takes_the_pbe_swizzle_that_writes_one() {
        /* REG_WORD0.swiz_chan3 [29:31] (pbestate.xml): SOURCE_CHAN3 = 3 is
         * the fragment's alpha, SWIZ.ONE = 4 is the constant 1. Only that
         * field moves -- the colour lanes stay where the format put them. */
        for fmt in [GLES_SURF_RGBA8888, GLES_SURF_XRGB8888, GLES_SURF_RGB565] {
            let with_alpha = pbe_reg_words(fmt, false, 64, 64, 64, false, false)[0];
            let no_alpha = pbe_reg_words(fmt, true, 64, 64, 64, false, false)[0];
            assert_eq!(with_alpha >> 29 & 0x7, 3, "fmt {fmt}: the shader's alpha");
            assert_eq!(no_alpha >> 29 & 0x7, 4, "fmt {fmt}: SWIZ.ONE");
            assert_eq!(with_alpha & !(0x7 << 29), no_alpha & !(0x7 << 29), "fmt {fmt}: colour lanes unchanged");
        }
    }

    #[test]
    fn id_register_fields_map_to_the_generator_argument() {
        assert_eq!(id_reg_of(0), PVR_PDS_NO_ID_REG);
        assert_eq!(id_reg_of(1), 0);
        assert_eq!(id_reg_of(5), 4);
        assert_eq!(id_reg_of(255), 254);
    }

    #[test]
    fn f16_bits_of_common_values() {
        assert_eq!(f32_to_f16_bits(0.0), 0);
        assert_eq!(f32_to_f16_bits(1.0), 0x3C00);
        assert_eq!(f32_to_f16_bits(-1.0), 0xBC00);
        assert_eq!(f32_to_f16_bits(0.5), 0x3800);
        assert_eq!(f32_to_f16_bits(1e9), 0x7C00);
        assert_eq!(f32_to_f16_bits(f32::NAN) & 0x7E00, 0x7E00);
        assert_eq!(f32_to_f16_bits(1e-30), 0);
        assert_eq!(f32_to_f16_bits(-(2f32.powi(-16))), 0x8100, "a negative subnormal");
    }

    #[test]
    fn clear_colour_of_a_float_target_is_packed_for_its_class() {
        let c = [1.0f32, 0.5, 0.0, 2.0];
        /* RGBA16F: two dwords of two halves each (r | g << 16, b | a << 16) */
        assert_eq!(pack_clear_float(GLES_SURF_RGBA16F, &c), [0x3C00 | (0x3800 << 16), 0x4000 << 16]);
        assert_eq!(pack_clear_float(GLES_SURF_R16F, &c), [0x3C00, 0]);
        assert_eq!(pack_clear_float(GLES_SURF_R32F, &[-0.25, 9.0, 9.0, 9.0]), [(-0.25f32).to_bits(), 0]);
        /* unclamped: a float target keeps values past [0, 1] */
        assert_eq!(pack_clear_float(GLES_SURF_R16F, &[-2.0, 0.0, 0.0, 0.0]), [0xC000, 0]);
    }

    #[test]
    fn the_clear_uniform_is_packed_for_the_target_and_not_for_the_first_channel() {
        /* The clear FS gets one dword for an ordinary target and it has to be
         * the RGBA8 pixel. pack_clear_float's fallthrough is right only for
         * R32F, where the red channel IS the pixel; sending it for an
         * RGBA8888 target wrote the float bits of red -- 0x3f800000 for
         * opaque red -- which is what a scissored clear put on the board. */
        let red = [1.0, 0.0, 0.0, 1.0];
        assert_eq!(clear_uniform(GLES_SURF_RGBA8888, &red), [pack_rgba8(&red), 0, 0, 0]);
        assert_ne!(clear_uniform(GLES_SURF_RGBA8888, &red)[0], 1.0f32.to_bits(), "not the red channel's float");
        for surf in [GLES_SURF_RGBA8888, GLES_SURF_XRGB8888, GLES_SURF_RGB565] {
            let c = [0.25, 0.5, 0.75, 1.0];
            assert_eq!(clear_uniform(surf, &c), [pack_rgba8(&c), 0, 0, 0], "surf {surf}");
        }
        /* the float classes keep their encoding */
        let c = [1.0, 0.5, 2.0, 0.0];
        assert_eq!(clear_uniform(GLES_SURF_RGBA16F, &c)[..2], pack_clear_float(GLES_SURF_RGBA16F, &c));
        assert_eq!(clear_uniform(GLES_SURF_R16F, &c)[..2], pack_clear_float(GLES_SURF_R16F, &c));
        assert_eq!(clear_uniform(GLES_SURF_R32F, &c), [1.0f32.to_bits(), 0, 0, 0], "R32F is the red channel");
    }

    /// An integer target's clear is its raw integers packed as Mesa's
    /// pvr_get_hw_clear_color packs them for its accumulation format
    /// (vulkan/pvr_formats.c:145-218): the low byte of each value side by
    /// side (UINT8/SINT8 :177-182), the low half-word (UINT16/SINT16
    /// :193-198), the value as it is (UINT32/SINT32 :210-215), one
    /// 10/10/10/2 dword for RGB10_A2UI (pvr_pack_a2x10y10z10_uint
    /// :103-121) -- the expected words written out by hand -- and the clear
    /// program moves that many dwords.
    #[test]
    fn an_integer_clear_is_the_raw_values_packed_for_the_target() {
        let v = [0x1234_5678u32, 0xfedc_ba98, 0x0000_0302, 0xffff_ffff];
        let c = v.map(f32::from_bits);
        for (surf, want, dwords) in [
            (GLES_SURF_R8UI, [0x78, 0, 0, 0], 1),
            (GLES_SURF_R8I, [0x78, 0, 0, 0], 1),
            (GLES_SURF_RG8UI, [0x9878, 0, 0, 0], 1),
            (GLES_SURF_RGBA8UI, [0xff02_9878, 0, 0, 0], 1),
            (GLES_SURF_RGBA8I, [0xff02_9878, 0, 0, 0], 1),
            (GLES_SURF_R16UI, [0x5678, 0, 0, 0], 1),
            (GLES_SURF_RG16I, [0xba98_5678, 0, 0, 0], 1),
            (GLES_SURF_RGBA16UI, [0xba98_5678, 0xffff_0302, 0, 0], 2),
            (GLES_SURF_R32I, [0x1234_5678, 0, 0, 0], 1),
            (GLES_SURF_RG32UI, [0x1234_5678, 0xfedc_ba98, 0, 0], 2),
            (GLES_SURF_RGBA32UI, v, 4),
            (GLES_SURF_RGBA32I, v, 4),
            /* 0x278 | 0x298 << 10 | 0x302 << 20 | 3 << 30 */
            (GLES_SURF_RGB10_A2UI, [0x278 | 0x298 << 10 | 0x302 << 20 | 3 << 30, 0, 0, 0], 1),
        ] {
            assert_eq!(clear_uniform(surf, &c), want, "{}", gles_surf_name(surf));
            assert_eq!(surf_out_dwords(surf), dwords, "{}", gles_surf_name(surf));
        }
        assert!(clears_by_quad(GLES_SURF_RGBA8UI) && clears_by_quad(GLES_SURF_R16F));
        assert!(!clears_by_quad(GLES_SURF_RGBA8888));
    }

    /// The PBE state of an integer target, field by field against Mesa
    /// 26.2.1: the pack mode of pvr_pbe_format_table
    /// (vulkan/pvr_arch_formats.c:195-266, the row of the layout's pipe
    /// format; texstate numbers from csbgen/rogue/pbestate.xml:60-123),
    /// `norm` 0 (pvr_vk_format_is_fully_normalized, pvr_formats.h:264-273),
    /// `source_format` 8_PER_CHANNEL (pvr_arch_job_common.c:51-53: any
    /// integer format), and the register swizzle the identity with no
    /// SWIZ.ONE for alpha whatever the target's alpha bits.
    #[test]
    fn integer_pbe_words_are_mesas() {
        /* (surface, pipe format, PACKMODE value) */
        let rows: [(u8, &str, u32); 19] = [
            (GLES_SURF_R8I, "R8_SINT", 48),
            (GLES_SURF_R8UI, "R8_UINT", 47),
            (GLES_SURF_R16I, "R16_SINT", 50),
            (GLES_SURF_R16UI, "R16_UINT", 49),
            (GLES_SURF_R32I, "R32_SINT", 53),
            (GLES_SURF_R32UI, "R32_UINT", 52),
            (GLES_SURF_RG8I, "R8G8_SINT", 36),
            (GLES_SURF_RG8UI, "R8G8_UINT", 35),
            (GLES_SURF_RG16I, "R16G16_SINT", 38),
            (GLES_SURF_RG16UI, "R16G16_UINT", 37),
            (GLES_SURF_RG32I, "R32G32_SINT", 41),
            (GLES_SURF_RG32UI, "R32G32_UINT", 40),
            (GLES_SURF_RGBA8I, "R8G8B8A8_SINT", 1),
            (GLES_SURF_RGBA8UI, "R8G8B8A8_UINT", 0),
            (GLES_SURF_RGBA16I, "R16G16B16A16_SINT", 9),
            (GLES_SURF_RGBA16UI, "R16G16B16A16_UINT", 8),
            (GLES_SURF_RGBA32I, "R32G32B32A32_SINT", 12),
            (GLES_SURF_RGBA32UI, "R32G32B32A32_UINT", 11),
            (GLES_SURF_RGB10_A2UI, "R10G10B10A2_UINT", 52),
        ];
        for (surf, pipe, packmode) in rows {
            let [_, w1] = pbe_emit_words(0x80_0000_1000, surf, 0, 0);
            let w1 = w1 as u64;
            /* pbestate.xml STATE_WORD1 (as a 32-bit word): packmode [7:12],
             * norm [13], source_pos [14:15], mrt_index [16:18],
             * source_format [19] */
            assert_eq!((w1 >> 7) & 0x3f, u64::from(packmode), "{pipe}: packmode");
            assert_eq!((w1 >> 13) & 1, 0, "{pipe}: norm");
            assert_eq!(
                (w1 >> 19) & 1,
                u64::from(csb::ROGUE_PBESTATE_SOURCE_FORMAT_8_PER_CHANNEL),
                "{pipe}: source_format"
            );
            for alpha_one in [false, true] {
                let w0 = pbe_reg_words(surf, alpha_one, 64, 64, 64, false, false)[0];
                let ident = pbe_reg_words(GLES_SURF_RGBA8888, false, 64, 64, 64, false, false)[0];
                assert_eq!(w0, ident, "{pipe}: the identity swizzle, alpha_one {alpha_one}");
            }
        }
    }

    /// An sRGB target's PBE state against Mesa 26.2.1: the pack mode of its
    /// FORMAT row, U8U8U8U8 (vulkan/pvr_arch_formats.c:213, PACKMODE 0 in
    /// csbgen/rogue/pbestate.xml:61), `norm` set (the format is fully
    /// normalised), `source_format` F16_PER_CHANNEL (0, pbestate.xml:156;
    /// pvr_arch_pbe_get_src_format_and_gamma, pvr_arch_job_common.c:56-60)
    /// and REG_WORD0's `gamma` (bit 4, pbestate.xml:268; set at
    /// pvr_arch_job_common.c:163-171) -- the RGBA8888 register words with
    /// that one bit, which no other surface sets. Its colour is two output
    /// dwords of halves; its programs are RGBA16F's; it clears by quad.
    #[test]
    fn srgb_pbe_words_are_mesas() {
        let [_, w1] = pbe_emit_words(0x80_0000_1000, GLES_SURF_SRGB8_A8, 2, 1);
        let w1 = w1 as u64;
        assert_eq!((w1 >> 7) & 0x3f, 0, "packmode U8U8U8U8");
        assert_eq!((w1 >> 13) & 1, 1, "norm");
        assert_eq!((w1 >> 19) & 1, u64::from(csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL), "source_format");
        assert_eq!(csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL, 0);
        /* the RGBA8888 state but for those fields */
        let [_, rgba] = pbe_emit_words(0x80_0000_1000, GLES_SURF_RGBA8888, 2, 1);
        assert_eq!(w1 & !(1 << 19), rgba as u64 & !(1 << 19), "only source_format differs from RGBA8888");
        for alpha_one in [false, true] {
            let srgb = pbe_reg_words(GLES_SURF_SRGB8_A8, alpha_one, 64, 64, 64, false, false);
            let rgba = pbe_reg_words(GLES_SURF_RGBA8888, alpha_one, 64, 64, 64, false, false);
            assert_eq!(srgb[0], rgba[0] | 1 << 4, "gamma, alpha_one {alpha_one}");
            assert_eq!(srgb[1], rgba[1], "REG_WORD1 alike");
        }
        let all = [GLES_SURF_RGBA8888, GLES_SURF_XRGB8888, GLES_SURF_RGB565, GLES_SURF_RGBA16F, GLES_SURF_R16F]
            .into_iter()
            .chain([GLES_SURF_R32F])
            .chain(GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST);
        for surf in all {
            let w0 = pbe_reg_words(surf, false, 64, 64, 64, false, false)[0];
            assert_eq!(w0 & 1 << 4, 0, "{}: no gamma", gles_surf_name(surf));
        }
        assert_eq!(surf_out_dwords(GLES_SURF_SRGB8_A8), 2);
        assert_eq!(pixel_class(GLES_SURF_SRGB8_A8), crate::shaderc::SHC_RT_F16X4);
        assert_eq!(pixel_class(GLES_SURF_RGBA16F), crate::shaderc::SHC_RT_F16X4);
        assert!(clears_by_quad(GLES_SURF_SRGB8_A8));
        assert_eq!(gles_surf_texfmt(GLES_SURF_SRGB8_A8), GLES_TEXFMT_SRGB8_A8, "the frame load decodes");
    }

    /// An RGB10_A2 target is the sRGB target's accumulation without the
    /// gamma: the shader class of unsigned-normalised halves, two output
    /// dwords, its back-end programs RGBA16F's, cleared by quad (not by the
    /// RGBA8 background program of several targets), its clear colour
    /// clamped, its frame load the class's own TPU decode. PBE words:
    /// tests/es3_pvr_rgb10a2_rt.rs.
    #[test]
    fn rgb10a2_accumulates_like_srgb_without_gamma() {
        assert_eq!(rt_class(GLES_SURF_RGB10_A2), crate::shaderc::SHC_RT_SRGB);
        assert_eq!(pixel_class(GLES_SURF_RGB10_A2), crate::shaderc::SHC_RT_F16X4);
        assert_eq!(surf_out_dwords(GLES_SURF_RGB10_A2), 2);
        assert!(unorm_halves(GLES_SURF_RGB10_A2) && unorm_halves(GLES_SURF_SRGB8_A8));
        assert!(!unorm_halves(GLES_SURF_RGBA16F) && !unorm_halves(GLES_SURF_RGB10_A2UI));
        assert!(clears_by_quad(GLES_SURF_RGB10_A2));
        assert_eq!(mrt_clear_regs(2, 4, 0, |_| GLES_SURF_RGB10_A2), 0);
        assert_eq!(mrt_clear_regs(2, 4, 0, |_| GLES_SURF_RGBA8888), 2);
        assert_eq!(clear_mask_of(GLES_SURF_RGB10_A2, 0b0101), 0b0101);
        assert_eq!(clear_colour(GLES_SURF_RGB10_A2, &[1.5, 0.5, -1.0, f32::NAN]), [1.0, 0.5, 0.0, 0.0]);
        assert_eq!(gles_surf_texfmt(GLES_SURF_RGB10_A2), GLES_TEXFMT_RGB10A2, "the frame load decodes");
        let w0 = pbe_reg_words(GLES_SURF_RGB10_A2, false, 64, 64, 64, false, false)[0];
        assert_eq!(w0 & 1 << 4, 0, "no gamma");
    }

    /// An sRGB target's clear is its linear colour as RGBA16F's two dwords
    /// of halves, clamped to [0, 1] first (unsigned normalised; NaN to 0);
    /// the PBE encodes it. The masked clear's float uniform is clamped alike.
    #[test]
    fn an_srgb_clear_is_the_clamped_linear_colour_in_halves() {
        let c = [1.5f32, 0.5, -1.0, f32::NAN];
        assert_eq!(clear_colour(GLES_SURF_SRGB8_A8, &c), [1.0, 0.5, 0.0, 0.0]);
        assert_eq!(clear_uniform(GLES_SURF_SRGB8_A8, &c), [0x3C00 | (0x3800 << 16), 0, 0, 0]);
        let g = [0.2f32, 0.2, 0.2, 1.0];
        assert_eq!(clear_uniform(GLES_SURF_SRGB8_A8, &g)[..2], pack_clear_float(GLES_SURF_RGBA16F, &g));
        /* a float target is not clamped */
        assert_eq!(clear_colour(GLES_SURF_RGBA16F, &c)[0], 1.5);
    }

    /// An sRGB texture's descriptor is the RGBA8 one with TEXSTATE_IMAGE_WORD0
    /// `gamma` on (bit 3, texstate.xml:287-288; Mesa's for a four-component
    /// sRGB format, pvr_arch_tex_state.c:207-226) and the pack info of
    /// setup_pck_info for R8G8B8A8_SRGB, which pco_pipe_to_pck_format leaves
    /// out: INVALID (0x1f) with UNORM (0x100). No other class sets the bit.
    #[test]
    fn an_srgb_texture_is_the_rgba8_descriptor_with_the_tpu_gamma() {
        let base = GlesTextureBind {
            base_gpu: 0x80_0000_1000,
            width: 3,
            height: 12,
            stride_texels: 4,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        let srgb = desc(&GlesTextureBind { format: GLES_TEXFMT_SRGB8_A8, ..base });
        let rgba = desc(&GlesTextureBind { format: GLES_TEXFMT_RGBA8, ..base });
        assert_eq!(srgb[0], rgba[0] | 1 << 3, "word 0: gamma");
        assert_eq!(srgb[1..7], rgba[1..7], "the rest of the image words and the meta");
        assert_eq!(srgb[7], 0x11f, "PCK_INFO");
        assert_eq!(srgb[8..], rgba[8..], "the sampler words");
        for format in [
            GLES_TEXFMT_RGBA8,
            GLES_TEXFMT_RGBA16F,
            GLES_TEXFMT_R16F,
            GLES_TEXFMT_R32F,
            GLES_TEXFMT_L8,
            GLES_TEXFMT_RGBA8_SNORM,
            GLES_TEXFMT_RGBA8UI,
            GLES_TEXFMT_RGB10A2,
        ] {
            assert_eq!(desc(&GlesTextureBind { format, ..base })[0] & 1 << 3, 0, "format {format}: no gamma");
        }
    }

    /// The compressed sRGB classes are the ETC2 descriptors with the TPU
    /// gamma on (word 0 bit 3) and nothing else different: the same block
    /// format and the twiddled image word, for one level and for a chain.
    #[test]
    fn a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma() {
        for mip_levels in [1, 4] {
            let base = GlesTextureBind {
                base_gpu: 0x80_0000_1000,
                width: 8,
                height: 8,
                stride_texels: 8,
                mip_levels,
                mip_filter: u8::from(mip_levels > 1),
                ..GlesTextureBind::ZERO
            };
            for (srgb, linear) in
                [(GLES_TEXFMT_ETC2_SRGB_RGB, GLES_TEXFMT_ETC2_RGB), (GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXFMT_ETC2_RGBA)]
            {
                let s = desc(&GlesTextureBind { format: srgb, ..base });
                let l = desc(&GlesTextureBind { format: linear, ..base });
                assert_eq!(s[0], l[0] | 1 << 3, "format {srgb}, {mip_levels} level(s): word 0 gamma");
                assert_eq!(l[0] & 1 << 3, 0, "format {linear}: no gamma");
                if srgb == GLES_TEXFMT_ETC2_SRGB_RGBA {
                    /* Mesa's alpha_msb for a format with alpha (docs/notes/pvr-etc2-eac.md 6.2) */
                    assert_eq!(s[3], l[3] | 1 << 27, "format {srgb}: alpha_msb");
                    assert_eq!(s[1..3], l[1..3]);
                    assert_eq!(s[4..], l[4..]);
                } else {
                    assert_eq!(s[1..], l[1..], "format {srgb}: the twiddled word, the meta and the sampler");
                }
            }
        }
    }

    #[test]
    fn rgba8_clear_packing_clamps_the_unclamped_gl_value() {
        assert_eq!(pack_rgba8(&[-1.0, 2.0, 0.5, 1.0]), 0xFF80_FF00);
    }

    fn desc(t: &GlesTextureBind) -> [u32; TEX_DESC_DWORDS as usize] {
        let mut w = [0u32; TEX_DESC_DWORDS as usize];
        build_tex_desc(&mut w, t, &mut 0);
        w
    }

    /// A shadow look-up reads its compare function from sampler meta word 0,
    /// descriptor dword 12 (select.rs shadow_compare): the bind's compare_op
    /// goes there, and nothing else writes it.
    /// Revert check: without the write, dword 12 stays 0 (NEVER) whatever
    /// the texture's function.
    #[test]
    fn the_compare_op_is_sampler_meta_word_0() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_R32F,
            type_: GLES_TEXTYPE_2D,
            base_gpu: HEAP_GENERAL_BASE + 0x2000,
            width: 4,
            height: 4,
            stride_texels: 4,
            bytes: 64,
            ..GlesTextureBind::ZERO
        };
        for op in 0..8u8 {
            assert_eq!(desc(&GlesTextureBind { compare_op: op, ..t })[12], op as u32);
        }
        assert_eq!(&desc(&GlesTextureBind { compare_op: 3, ..t })[13..16], &[0, 0, 0], "the other meta words stay 0");
    }

    /// Sampler meta word 1 (dword 13) is the shadow look-up's filter
    /// (select.rs shadow_compare's PCF arm, `shadow_filter_word`): bit 0 the
    /// compare per texel, bits 1 and 2 a NEAREST magnification and
    /// minification filter, bit 3 the nearest level, bit 4 two levels
    /// blended, bits 8..11 the last level. Bit 0 alone is LINEAR/LINEAR over
    /// one level; NEAREST both ways over a chain that is not walked gives 0
    /// (the filtered depth's compare is exact), while NEAREST_MIPMAP_NEAREST
    /// over a chain gives `1|2|4|8|5<<8` (the program picks the level, see
    /// docs/notes/pvr-pcf.md). A compare-less sampler gets the
    /// word too: the shader's final select on bit 4 of word 0 wins.
    #[test]
    fn the_shadow_filter_is_sampler_meta_word_1() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_R32F,
            type_: GLES_TEXTYPE_2D,
            base_gpu: HEAP_GENERAL_BASE + 0x2000,
            width: 32,
            height: 64,
            stride_texels: 32,
            bytes: 32 * 64 * 4,
            linear_filter: 1,
            min_linear: 1,
            compare_op: 1,
            ..GlesTextureBind::ZERO
        };
        assert_eq!(desc(&t)[13], 1, "LINEAR/LINEAR, one level");
        assert_eq!(desc(&GlesTextureBind { mip_levels: 6, ..t })[13], 1, "a chain the sampler does not walk");
        assert_eq!(
            desc(&GlesTextureBind { mip_filter: 1, mip_levels: 6, ..t })[13],
            1 | 8 | 5 << 8,
            "LINEAR_MIPMAP_NEAREST over six levels"
        );
        assert_eq!(
            desc(&GlesTextureBind { mip_filter: 2, mip_levels: 6, ..t })[13],
            1 | 16 | 5 << 8,
            "trilinear over six levels"
        );
        assert_eq!(
            desc(&GlesTextureBind { mip_filter: 2, mip_levels: 1, ..t })[13],
            1,
            "a mipmap filter over one level"
        );
        assert_eq!(desc(&GlesTextureBind { linear_filter: 0, ..t })[13], 1 | 2, "NEAREST mag");
        assert_eq!(desc(&GlesTextureBind { min_linear: 0, ..t })[13], 1 | 4, "NEAREST min");
        let nearest = GlesTextureBind { linear_filter: 0, min_linear: 0, ..t };
        assert_eq!(desc(&nearest)[13], 0, "NEAREST both ways: the filtered compare");
        assert_eq!(
            desc(&GlesTextureBind { mip_filter: 1, mip_levels: 6, ..nearest })[13],
            1 | 2 | 4 | 8 | 5 << 8,
            "NEAREST_MIPMAP_NEAREST: the program picks the level"
        );
        assert_eq!(
            desc(&GlesTextureBind { mip_filter: 2, mip_levels: 6, ..nearest })[13],
            1 | 2 | 4 | 16 | 5 << 8,
            "NEAREST_MIPMAP_LINEAR blends two levels"
        );
        assert_eq!(
            desc(&GlesTextureBind {
                mip_filter: 2,
                mip_levels: 6,
                wrap_s: GLES_WRAP_MIRRORED_REPEAT,
                wrap_t: GLES_WRAP_MIRRORED_REPEAT,
                ..t
            })[13],
            1 | 16 | 5 << 8,
            "the wrap modes are not in the word: the TPU's gather wraps"
        );
        assert_eq!(desc(&GlesTextureBind { compare_op: 16, ..t })[13], 1, "no compare: the bit stands, bit 4 wins");
        assert_eq!(desc(&GlesTextureBind { format: GLES_TEXFMT_RGBA8, ..t })[13], 1, "any format: the sampler decides");
    }

    /// An ETC texture's IMAGE_WORD1 is the TWIDDLED word (texstate.xml
    /// IMAGE_WORD1): the level count at [0:3], mipmaps_present at [15],
    /// baselevel 0 at [60:63]. The stride word's count at [60:63] was
    /// written into it until 2026-09-24: base level 1 of a chain of none.
    /// Every level the GL core laid out is walked, NPOT sizes included (the
    /// layout is the TPU's, texture.rs level_block_grid).
    #[test]
    fn an_etc_chain_is_described_in_the_twiddled_word() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_ETC2_RGB,
            type_: GLES_TEXTYPE_2D,
            base_gpu: HEAP_GENERAL_BASE + 0x2000,
            width: 16,
            height: 8,
            bytes: 128,
            mip_filter: 1,
            mip_levels: 4,
            ..GlesTextureBind::ZERO
        };
        let word1 = |t: &GlesTextureBind| {
            let w = desc(t);
            (w[2] as u64 | (w[3] as u64) << 32, w)
        };
        let (iw1, w) = word1(&t);
        assert_eq!(iw1 & 0xf, 4, "num_mip_levels at [0:3]");
        assert_eq!((iw1 >> 15) & 1, 1, "mipmaps_present");
        assert_eq!(iw1 >> 60, 0, "baselevel 0, not the stride word's count");
        assert_eq!((iw1 >> 54) & 7, 1, "compression mode TPU");
        assert_eq!((iw1 >> 16) & 0x3F_FFFF_FFFF, (HEAP_GENERAL_BASE + 0x2000) >> 2);
        assert_eq!(desc_maxlod(&w), 3 * 64);
        let (iw1, _) = word1(&GlesTextureBind { mip_filter: 0, ..t });
        assert_eq!((iw1 & 0xf, (iw1 >> 15) & 1, iw1 >> 60), (1, 0, 0), "one level, base 0");
        /* a NPOT chain too: the GL core lays it out as the TPU walks it
         * (texture.rs the_twiddled_etc_chain_is_laid_out_as_the_tpu_walks_it) */
        let (iw1, _) = word1(&GlesTextureBind { width: 12, ..t });
        assert_eq!((iw1 & 0xf, iw1 >> 60), (4, 0), "a NPOT chain walks its levels");
    }

    /// An ETC cube's copy (gl::native_cube lays the block grids face-major)
    /// is described as TEXTYPE_CUBE in the ETC format's word 0, with the
    /// compressed IMAGE_WORD1 mode (TPU decode) and no alpha_msb, the chain
    /// and six faces as for an uncompressed cube. Step C's default sent ETC1
    /// cubes to this path while it excluded them (AM62P, 15550645).
    #[test]
    fn an_etc_cube_copy_is_a_compressed_textype_cube() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_ETC2_RGB,
            type_: GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
            layers: 6,
            base_gpu: HEAP_GENERAL_BASE + 0x3000,
            width: 8,
            height: 8,
            stride_texels: 8,
            bytes: 4096 * 6,
            mip_filter: 1,
            mip_levels: 4,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 3, "TEXTYPE_CUBE");
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_ETC2_RGB & !7 & 0xffff_ffff, "the ETC2 RGB format bits");
        assert_eq!((iw1 >> 54) & 7, 1, "compression mode TPU");
        assert_eq!((iw1 >> 59) & 1, 0, "no alpha_msb");
        assert_eq!(((iw1 >> 4) & 0x7ff, iw1 & 0xf), (5, 4), "six faces, the 8x8 chain's four levels");
        assert_eq!(w[4], 4096, "one face");
    }

    #[test]
    fn the_cube_probe_descriptor_is_a_twiddled_textype_cube() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
            layers: 6,
            base_gpu: HEAP_GENERAL_BASE + 0x1000,
            width: 8,
            height: 8,
            stride_texels: 8,
            bytes: 4096 * 6,
            mip_filter: 1,
            mip_levels: 4,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 3, "TEXTYPE_CUBE");
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_BASE & !7, "format and swizzle as a stride RGBA8");
        assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff), (7, 7), "one face's size");
        assert_eq!(iw1 & 0xf, 4, "num_mip_levels at [0:3] in the twiddled word");
        assert_eq!((iw1 >> 4) & 0x7ff, 5, "depth = six layers - 1");
        assert_eq!((iw1 >> 15) & 1, 1, "mipmaps_present");
        assert_eq!((iw1 >> 16) & 0x3F_FFFF_FFFF, (HEAP_GENERAL_BASE + 0x1000) >> 2);
        assert_eq!(iw1 >> 60, 0, "baselevel 0, not the stride word's level count");
        assert_eq!((iw1 >> 59) & 1, 1, "alpha_msb as for RGBA8");
        assert_eq!(w[4], 4096, "the meta layer size is one face (its full chain, 4 KiB aligned)");
        assert_eq!(desc_maxlod(&w), 3 * 64);
        /* single-level sampling (no mipmap filter): a one-level copy
         * (gl::native_cube::copy's `single`), described as one level with
         * no mipmaps_present, so the TPU's face stride is level 0's and the
         * sampler cannot leave it (3b634e98's native arm read level 1 of a
         * declared chain: white) */
        let w1 = desc(&GlesTextureBind { mip_filter: 0, bytes: 4096 * 6, ..t });
        let iw1 = w1[2] as u64 | (w1[3] as u64) << 32;
        assert_eq!((iw1 & 0xf, (iw1 >> 15) & 1), (1, 0), "one level, no mipmaps_present");
        assert_eq!(w1[4], 4096, "one face: level 0, 4 KiB aligned");
        assert_eq!(w1[11] >> 31, u32::from(crate::REPORT_ES2), "non-seamless exactly in an ES 2.0 build");
        /* a mipmap filter over one written level is one level too */
        let wl = desc(&GlesTextureBind { mip_levels: 1, ..t });
        assert_eq!((wl[2] as u64) & 0xf, 1, "a one-level chain");
        /* a 6x6 face with a chain is copied into its 8x8 power-of-two chain */
        let w6 = desc(&GlesTextureBind { width: 6, height: 6, ..t });
        assert_eq!((w6[2] as u64) & 0xf, 4, "8, 4, 2, 1");
        /* the stacked cube of every other path is untouched: a stride 2D */
        let w = desc(&GlesTextureBind { type_: GLES_TEXTYPE_CUBE, height: 48, ..t });
        assert_eq!(w[0] & 7, 4, "TEXTYPE_STRIDE");
        assert_eq!(w[11], 0, "no cube sampler bits on a 2D image");
        /* a float cube keeps its format's word 0 and pack info: Qt Quick
         * 3D's light probe is RGBA16F (gl::native_cube copies any linear
         * format) */
        let f = GlesTextureBind { format: GLES_TEXFMT_RGBA16F, bytes: 8192 * 6, ..t };
        let w = desc(&f);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 3, "TEXTYPE_CUBE");
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_RGBA16F & !7 & 0xffff_ffff, "the RGBA16F format bits");
        assert_eq!(((iw1 >> 4) & 0x7ff, iw1 & 0xf), (5, 4), "the twiddled word: six faces, four levels");
        assert_eq!(w[7], TEX_PCK_INFO_F16, "halves back as halves");
        assert_eq!(w[4], 8192, "one face");
        /* a compressed cube is a native cube too since the ETC1 cube fix
         * (an_etc_cube_copy_is_a_compressed_textype_cube) */
        let e = desc(&GlesTextureBind { format: GLES_TEXFMT_ETC2_RGB, ..t });
        assert_eq!(e[0] & 7, 3, "TEXTYPE_CUBE for a compressed cube");
    }

    /// The native 3D texture's descriptor (gl::native_vol, pvr_native_3d;
    /// docs/notes/pvr-3d-native.md): TEXTYPE_3D of level 0's size, the
    /// depth less one in the twiddled image word, the levels the copy holds
    /// (one when no mipmap filter walks them), and the third axis's address
    /// mode from WRAP_R -- the field the grid hard-wired to CLAMP_TO_EDGE
    /// because its depth was the shader's.
    #[test]
    fn a_3d_descriptor_is_a_twiddled_textype_3d_with_the_depth_and_the_third_wrap() {
        let base = HEAP_GENERAL_BASE + 0x9000;
        let t = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_3D_TWIDDLED,
            layers: 5,
            base_gpu: base,
            width: 3,
            height: 7,
            stride_texels: 3,
            bytes: 4096,
            mip_filter: 2,
            mip_levels: 4,
            linear_filter: 1,
            min_linear: 1,
            wrap_s: GLES_WRAP_REPEAT,
            wrap_t: GLES_WRAP_MIRRORED_REPEAT,
            wrap_r: GLES_WRAP_REPEAT,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 2, "TEXTYPE_3D, not STRIDE");
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_BASE & !7, "format and swizzle as a stride RGBA8");
        assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff), (2, 6), "level 0's API size, not the power of two");
        assert_eq!(iw1 & 0xf, 4, "the levels the copy holds");
        assert_eq!((iw1 >> 4) & 0x7ff, 4, "depth = 5 - 1");
        assert_eq!((iw1 >> 15) & 1, 1, "mipmaps_present");
        assert_eq!((iw1 >> 16) & 0x3F_FFFF_FFFF, base >> 2, "texaddr");
        assert_eq!((iw1 >> 59) & 1, 1, "alpha_msb as for RGBA8");
        assert_eq!(iw1 >> 60, 0, "baselevel 0");
        assert_eq!(w[7], TEX_PCK_INFO_RGBA8_UNORM);
        assert_eq!(desc_maxlod(&w), 3 * 64, "the sampler walks the written levels");
        let mode = |w: &[u32; TEX_DESC_DWORDS as usize], shift: u32| (w[9] >> shift) & 7;
        assert_eq!(mode(&w, TEX_SAMPLER_ADDRMODE_U_SHIFT), TEX_ADDRMODE_REPEAT);
        assert_eq!(mode(&w, TEX_SAMPLER_ADDRMODE_V_SHIFT), TEX_ADDRMODE_FLIP);
        assert_eq!(mode(&w, TEX_SAMPLER_ADDRMODE_W_SHIFT), TEX_ADDRMODE_REPEAT, "REPEAT on r reaches the TPU");
        let c = desc(&GlesTextureBind { wrap_r: GLES_WRAP_CLAMP_TO_EDGE, ..t });
        assert_eq!(mode(&c, TEX_SAMPLER_ADDRMODE_W_SHIFT), TEX_ADDRMODE_CLAMP_TO_EDGE);
        /* one level (no mipmap filter): one level, no mipmaps_present */
        let w1 = desc(&GlesTextureBind { mip_filter: 0, mip_levels: 1, ..t });
        let iw1 = w1[2] as u64 | (w1[3] as u64) << 32;
        assert_eq!((iw1 & 0xf, (iw1 >> 15) & 1, (iw1 >> 4) & 0x7ff), (1, 0, 4));
        /* the depth's 11 bits */
        for n in [1u16, 2, 256, 2048] {
            let wn = desc(&GlesTextureBind { layers: n, ..t });
            assert_eq!((wn[2] >> 4) & 0x7ff, u32::from(n) - 1, "{n} slices");
        }
        /* every other path keeps its third axis clamped: a stride 2D */
        let s = desc(&GlesTextureBind { type_: GLES_TEXTYPE_2D, ..t });
        assert_eq!(mode(&s, TEX_SAMPLER_ADDRMODE_W_SHIFT), TEX_ADDRMODE_CLAMP_TO_EDGE);
    }

    /// The native 2D array's descriptor (gl::native_array, pvr_native_array;
    /// docs/es3/pvr-2darray.md section 10, test 1): a twiddled TEXTYPE_2D of
    /// one layer's size, the layer count less one in the image word's
    /// `depth`, the chain's level count, one layer's bytes in meta dword 4
    /// and the base address in meta dwords 5 and 6 (low first). The stacked
    /// array of every other path is a stride 2D whose meta words keep a
    /// native-array program's layer address on the image itself.
    #[test]
    fn an_array_descriptor_is_a_twiddled_textype_2d_with_the_layer_count() {
        let base = HEAP_GENERAL_BASE + 0x5000;
        let t = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
            layers: 7,
            base_gpu: base,
            width: 8,
            height: 4,
            stride_texels: 8,
            bytes: 4096 * 7,
            mip_filter: 1,
            mip_levels: 4,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 1, "TEXTYPE_2D (twiddled), not STRIDE");
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_BASE & !7, "format and swizzle as a stride RGBA8");
        assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff), (7, 3), "one layer's size, not the stack's");
        assert_eq!(iw1 & 0xf, 4, "the 8x4 chain's four levels (8x4, 4x2, 2x1, 1x1) at [0:3]");
        assert_eq!((iw1 >> 4) & 0x7ff, 6, "depth = layers - 1");
        assert_eq!((iw1 >> 15) & 1, 1, "mipmaps_present");
        assert_eq!((iw1 >> 16) & 0x3F_FFFF_FFFF, base >> 2, "texaddr");
        assert_eq!((iw1 >> 59) & 1, 1, "alpha_msb as for RGBA8");
        assert_eq!(iw1 >> 60, 0, "baselevel 0, not the stride word's level count");
        assert_eq!(w[4], 4096, "meta dword 4: one layer's bytes (a 4 KiB multiple)");
        assert_eq!((w[5], w[6]), (base as u32, 0x80), "meta dwords 5, 6: the base, low dword first");
        assert_eq!(w[7], TEX_PCK_INFO_RGBA8_UNORM);
        assert_eq!(desc_maxlod(&w), 3 * 64, "the sampler walks the written levels");
        assert_eq!(w[11], 0, "no cube sampler bits");
        /* one level sampled (no mipmap filter): a one-level copy, described
         * as one level with no mipmaps_present */
        let w1 = desc(&GlesTextureBind { mip_filter: 0, ..t });
        let iw1 = w1[2] as u64 | (w1[3] as u64) << 32;
        assert_eq!((iw1 & 0xf, (iw1 >> 15) & 1, (iw1 >> 4) & 0x7ff), (1, 0, 6), "one level, seven layers");
        /* a 5x3 layer with a chain is copied into its 8x4 power-of-two
         * chain: four levels, the API size in word 0 */
        let w5 = desc(&GlesTextureBind { width: 5, height: 3, ..t });
        let iw0 = w5[0] as u64 | (w5[1] as u64) << 32;
        assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff, w5[2] as u64 & 0xf), (4, 2, 4));
        /* the layer count's 11 bits: 1, 2, 256 and 2048 layers */
        for n in [1u16, 2, 256, 2048] {
            let wn = desc(&GlesTextureBind { layers: n, bytes: 4096 * u32::from(n), ..t });
            assert_eq!((wn[2] >> 4) & 0x7ff, u32::from(n) - 1, "{n} layers");
            assert_eq!(wn[4], 4096, "{n} layers: one layer's bytes");
        }
        /* an ETC array: the compressed word's mode (TPU decode), no
         * alpha_msb, TEXTYPE_2D as the format's own */
        let e = desc(&GlesTextureBind { format: GLES_TEXFMT_ETC2_RGB, ..t });
        let iw1 = e[2] as u64 | (e[3] as u64) << 32;
        assert_eq!(e[0] & 7, 1, "TEXTYPE_2D");
        assert_eq!(((iw1 >> 54) & 7, (iw1 >> 59) & 1, (iw1 >> 4) & 0x7ff, iw1 & 0xf), (1, 0, 6, 4));
        assert_eq!((e[5], e[6]), (base as u32, 0x80));
        /* a float array keeps its format's word 0 and pack info */
        let f = desc(&GlesTextureBind { format: GLES_TEXFMT_R32F, bytes: 4096 * 7, ..t });
        let iw0 = f[0] as u64 | (f[1] as u64) << 32;
        assert_eq!(iw0 & !7 & 0xffff_ffff, TEX_IMAGE_WORD0_R32F & !7 & 0xffff_ffff, "the R32F format bits");
        assert_eq!(f[7], TEX_PCK_INFO_F32);
        /* the stacked array of every other path is a stride 2D of the
         * whole stack's height; its meta words point a native-array
         * program's layer address at the image itself (layer size 0, its
         * own base), never at an unmapped address
         * (tests/pvr_fbo_tex2darray_layers.rs) */
        let s = desc(&GlesTextureBind { type_: GLES_TEXTYPE_2D_ARRAY, height: 28, ..t });
        assert_eq!(s[0] & 7, 4, "TEXTYPE_STRIDE");
        assert_eq!(((s[0] as u64 | (s[1] as u64) << 32) >> 48) & 0x3fff, 27, "the stack's height");
        assert_eq!((s[4], s[5], s[6]), (0, base as u32, 0x80), "layer size 0, the image's own base");
        assert_eq!(texture_descriptor(&t), w, "the host tests' entry point is the same descriptor");
    }

    #[test]
    fn float_texture_descriptors_use_the_float_formats_and_pack_info() {
        let base = GlesTextureBind {
            base_gpu: 0x80_0000_1000,
            width: 3,
            height: 12,
            stride_texels: 4,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        for (format, word0, bytes, pck) in [
            (GLES_TEXFMT_RGBA16F, TEX_IMAGE_WORD0_RGBA16F, 8u32, TEX_PCK_INFO_F16),
            (GLES_TEXFMT_R16F, TEX_IMAGE_WORD0_R16F, 2, TEX_PCK_INFO_F16),
            (GLES_TEXFMT_R32F, TEX_IMAGE_WORD0_R32F, 4, TEX_PCK_INFO_F32),
        ] {
            let w = desc(&GlesTextureBind { format, ..base });
            let iw0 = word0 | (2u64 << 34) | (11u64 << 48);
            assert_eq!((w[0], w[1]), (iw0 as u32, (iw0 >> 32) as u32), "format {format}");
            /* STRIDE texture: the row pitch minus one in IMAGE_WORD1 */
            let iw1 = TEX_IMAGE_WORD1_BASE | 3 | (1u64 << 60) | ((0x80_0000_1000u64 >> 2) << 16);
            assert_eq!((w[2], w[3]), (iw1 as u32, (iw1 >> 32) as u32), "format {format}");
            assert_eq!(w[4], 4 * 12 * bytes, "layer bytes, format {format}");
            assert_eq!(w[7], pck, "format {format}");
        }
        /* the texstate FORMAT field (bits 27..32) */
        assert_eq!(TEX_IMAGE_WORD0_RGBA16F >> 27, 28);
        assert_eq!(TEX_IMAGE_WORD0_R16F >> 27, 11);
        assert_eq!(TEX_IMAGE_WORD0_R32F >> 27, 18);
        assert_eq!(TEX_PCK_INFO_F16, 0x2e);
    }

    /// A depth texture under GL_OES_depth_texture (`depth_luminance`) is the
    /// same R32F look-up with the luminance swizzle, r,r,r,1 (L8's, which
    /// the board samples as (L, L, L, 1)); nothing else in the word changes.
    #[test]
    fn a_luminance_depth_texture_swizzles_its_red_into_green_and_blue() {
        let base = GlesTextureBind {
            base_gpu: 0x80_0000_1000,
            width: 3,
            height: 12,
            stride_texels: 4,
            mip_levels: 1,
            format: GLES_TEXFMT_R32F,
            ..GlesTextureBind::ZERO
        };
        let red = desc(&base);
        let lum = desc(&GlesTextureBind { depth_luminance: 1, ..base });
        let swiz = |w: u64| (((w >> 14) & 7), ((w >> 11) & 7), ((w >> 8) & 7), ((w >> 5) & 7));
        assert_eq!(swiz(TEX_IMAGE_WORD0_R32F), (0, 5, 5, 4), "(r, 0, 0, 1)");
        assert_eq!(swiz(TEX_IMAGE_WORD0_R32F_LUMINANCE), (0, 0, 0, 4), "(r, r, r, 1)");
        assert_eq!(TEX_IMAGE_WORD0_R32F_LUMINANCE & !0x7fe0, TEX_IMAGE_WORD0_R32F & !0x7fe0, "only the swizzle");
        let iw0 = TEX_IMAGE_WORD0_R32F_LUMINANCE | (2u64 << 34) | (11u64 << 48);
        assert_eq!((lum[0], lum[1]), (iw0 as u32, (iw0 >> 32) as u32));
        assert_eq!(lum[2..], red[2..], "the rest of the descriptor is the R32F one");
    }

    /// A depth texture read from its depth buffer (`depth_buffer_binding`,
    /// `PVR_TEXFMT_DEPTH_BUFFER`) is Mesa's depth-aspect view of a D24S8
    /// image: FORMAT X8U24 (texstate.xml: 21) as a STRIDE image, (r, 0, 0,
    /// 1), or the luminance (r, r, r, 1) under GL_OES_depth_texture, no
    /// `alpha_msb` (Z24X8 has none), one level whatever the sampler's mip
    /// filter asks (the buffer holds level 0 alone), the row stride the
    /// binding carries (the ZLS-tile-aligned width), the layer size that
    /// stride times the height in words, and Mesa's pack info for a format
    /// pco has no pack format for: "no pack format" with UNORM (0x11f). The
    /// sampler words are the texture's own.
    #[test]
    fn a_depth_buffer_binding_is_mesas_x8u24_stride_image() {
        let t = GlesTextureBind {
            format: PVR_TEXFMT_DEPTH_BUFFER,
            base_gpu: 0x80_0000_2000,
            width: 1600,
            height: 1200,
            stride_texels: 1600, /* a 32-aligned width stays itself */
            mip_filter: 2,
            mip_levels: 1,
            linear_filter: 0,
            wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
            wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
            ..GlesTextureBind::ZERO
        };
        let red = desc(&t);
        let lum = desc(&GlesTextureBind { depth_luminance: 1, ..t });
        let swiz = |w: u64| (((w >> 14) & 7), ((w >> 11) & 7), ((w >> 8) & 7), ((w >> 5) & 7));
        let (w0_red, w0_lum) = (red[0] as u64 | (red[1] as u64) << 32, lum[0] as u64 | (lum[1] as u64) << 32);
        assert_eq!((w0_red >> 27) & 0x3f, 21, "FORMAT X8U24");
        assert_eq!(w0_red & 7, 4, "TEXTYPE STRIDE");
        assert_eq!(swiz(w0_red), (0, 5, 5, 4), "(r, 0, 0, 1)");
        assert_eq!(swiz(w0_lum), (0, 0, 0, 4), "(r, r, r, 1)");
        assert_eq!(w0_lum & !0x7fe0, w0_red & !0x7fe0, "only the swizzle");
        assert_eq!(((w0_red >> 34) & 0x3fff, (w0_red >> 48) & 0x3fff), (1599, 1199), "the API extent");
        let stride = tex_stride_image_word1(1600, 1, 0x80_0000_2000, false);
        assert_eq!(red[2..4], stride, "one level at the buffer's stride and address, no alpha_msb");
        assert_eq!(lum[2..], red[2..], "the rest of the descriptor is the same");
        assert_eq!(red[4], 1600 * 1200 * 4, "the layer's bytes");
        assert_eq!(red[7], 0x11f, "Mesa's pack info for Z24X8_UNORM");
        /* an aligned stride wider than the texture: the ISP's rows */
        let wide = desc(&GlesTextureBind { width: 1000, height: 700, stride_texels: 1024, ..t });
        assert_eq!(wide[2..4], tex_stride_image_word1(1024, 1, 0x80_0000_2000, false));
        assert_eq!(wide[4], 1024 * 700 * 4);
    }

    /// The ES 3.0 storage classes' descriptors against Mesa 26.2.1, field by
    /// field, the expected values written down from Mesa's own tables rather
    /// than from `es3_tex_format`: the TPU format is the
    /// `pvr_format_table` row of the class's pipe format
    /// (vulkan/pvr_arch_formats.c:102-151) as a texstate.xml FORMAT number
    /// (csbgen/rogue/texstate.xml:96-193); the swizzle is the pipe format's
    /// util swizzle through `pvr_get_hw_swizzle` (pvr_arch_tex_state.c:40-64,
    /// SRCCHAN_n = n, SRC_ONE = 4); `alpha_msb` is
    /// `vk_format_is_alpha_on_msb` (vulkan/util/vk_format.h:214-226, used at
    /// pvr_arch_tex_state.c:253); the pack info is `setup_pck_info`
    /// (pvr_arch_tex_state.c:84-112) over `pco_pipe_to_pck_format`
    /// (pco/pco.c:387-461) with pco_isa.py's numbers (u8888 0, s8888 1,
    /// u1010102 8, f111110 12) and pvr_iface.h's bits (SCALE 0x40, UNORM
    /// 0x100, INVALID 0x1f).
    #[test]
    fn es3_class_descriptors_are_mesas() {
        let base = GlesTextureBind {
            base_gpu: 0x80_0000_1000,
            width: 3,
            height: 12,
            stride_texels: 4,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        const ID: [u64; 4] = [0, 1, 2, 3];
        const XYZ1: [u64; 4] = [0, 1, 2, 4];
        /* (class, pipe format, FORMAT, swizzle, alpha_msb, bytes, pack info) */
        type Row = (u8, &'static str, u64, [u64; 4], bool, u32, u32);
        let rows: [Row; 13] = [
            (GLES_TEXFMT_R11G11B10F, "R11G11B10_FLOAT", 88, XYZ1, false, 4, 12),
            (GLES_TEXFMT_RGB9E5, "R9G9B9E5_FLOAT", 26, XYZ1, false, 4, 0x1f),
            (GLES_TEXFMT_RGB10A2, "R10G10B10A2_UNORM", 14, ID, true, 4, 8 | 0x40 | 0x100),
            (GLES_TEXFMT_RGB10A2UI, "R10G10B10A2_UINT", 14, ID, true, 4, 0x1f),
            (GLES_TEXFMT_RGBA8_SNORM, "R8G8B8A8_SNORM", 13, ID, true, 4, 1 | 0x40),
            (GLES_TEXFMT_RGBA8UI, "R8G8B8A8_UINT", 12, ID, true, 4, 0x1f),
            (GLES_TEXFMT_RGBA8I, "R8G8B8A8_SINT", 13, ID, true, 4, 0x1f),
            (GLES_TEXFMT_RGBA16UI, "R16G16B16A16_UINT", 29, ID, true, 8, 0x1f),
            (GLES_TEXFMT_RGBA16I, "R16G16B16A16_SINT", 30, ID, true, 8, 0x1f),
            (GLES_TEXFMT_RGBA32UI, "R32G32B32A32_UINT", 62, ID, true, 16, 0x1f),
            (GLES_TEXFMT_RGBA32I, "R32G32B32A32_SINT", 63, ID, true, 16, 0x1f),
            (GLES_TEXFMT_RGBA32F, "R32G32B32A32_FLOAT", 61, ID, true, 16, 0x1f),
            /* the base classes keep their words: one of them, as a guard */
            (GLES_TEXFMT_RGBA8, "R8G8B8A8_UNORM", 12, ID, true, 4, 0x140),
        ];
        for (format, pipe, texformat, swiz, alpha_msb, bytes, pck) in rows {
            let w = desc(&GlesTextureBind { format, ..base });
            let iw0 = w[0] as u64 | (w[1] as u64) << 32;
            let iw1 = w[2] as u64 | (w[3] as u64) << 32;
            assert_eq!(iw0 & 7, 4, "{pipe}: TEXTYPE_STRIDE");
            assert_eq!((iw0 >> 27) & 0x7f, texformat, "{pipe}: FORMAT");
            let got = [(iw0 >> 14) & 7, (iw0 >> 11) & 7, (iw0 >> 8) & 7, (iw0 >> 5) & 7];
            assert_eq!(got, swiz, "{pipe}: swiz0..3");
            assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff), (2, 11), "{pipe}: width, height less one");
            assert_eq!(
                iw0 & !(0x3fff << 34 | 0x3fff << 48 | 0x7f << 27 | 0xfff << 5 | 7),
                0,
                "{pipe}: nothing else in word 0"
            );
            assert_eq!((iw1 >> 59) & 1 != 0, alpha_msb, "{pipe}: alpha_msb");
            let want1 = (u64::from(alpha_msb) << 59) | 3 | (1u64 << 60) | ((0x80_0000_1000u64 >> 2) << 16);
            assert_eq!(iw1, want1, "{pipe}: the STRIDE word");
            assert_eq!(w[4], 4 * 12 * bytes, "{pipe}: layer bytes");
            assert_eq!(gles_texfmt_bytes(format), bytes, "{pipe}: the class's texel");
            assert_eq!(w[7], pck, "{pipe}: PCK_INFO");
        }
    }

    /// An integer cube, 3D texture and 2D array that a program reads through
    /// the stacked 2D image (a STRIDE textype of the whole stack's height,
    /// the extra axis addressed by the shader) have the integer class's 2D
    /// descriptor over that image: the class's TPU FORMAT (Mesa
    /// `pvr_format_table`, as `es3_class_descriptors_are_mesas`), PCK_INFO
    /// INVALID (the `smp` has no `fcnorm`, so the TPU hands back raw bits),
    /// the stack's height less one in word 0, the row pitch less one in word
    /// 1 and the stack's bytes in meta dword 4; no base in the meta words
    /// (those are the twiddled native targets'), except the 2D array's,
    /// whose meta words keep a native-array program on the image itself
    /// (layer size 0, its own base).
    #[test]
    fn integer_stacked_cube_3d_and_array_descriptors_are_the_class_over_the_stack() {
        /* (target, texel width, stack height: six 4-texel faces, a 3-slice
         * grid of 4 x 4 slices, seven 4-texel layers) */
        let targets = [(GLES_TEXTYPE_CUBE, 4u32, 24u32), (GLES_TEXTYPE_3D, 12, 4), (GLES_TEXTYPE_2D_ARRAY, 4, 28)];
        /* (class, FORMAT, bytes per texel) */
        let classes = [
            (GLES_TEXFMT_RGBA8I, 13u64, 4u32),
            (GLES_TEXFMT_RGBA8UI, 12, 4),
            (GLES_TEXFMT_RGBA16I, 30, 8),
            (GLES_TEXFMT_RGBA16UI, 29, 8),
            (GLES_TEXFMT_RGBA32I, 63, 16),
            (GLES_TEXFMT_RGBA32UI, 62, 16),
        ];
        for (type_, width, height) in targets {
            for (format, texformat, bytes) in classes {
                let t = GlesTextureBind {
                    base_gpu: 0x80_0000_1000,
                    type_,
                    format,
                    width,
                    height,
                    stride_texels: width,
                    mip_levels: 1,
                    ..GlesTextureBind::ZERO
                };
                let w = desc(&t);
                let iw0 = w[0] as u64 | (w[1] as u64) << 32;
                let iw1 = w[2] as u64 | (w[3] as u64) << 32;
                let what = format!("target {type_} format {format}");
                assert_eq!(iw0 & 7, 4, "{what}: TEXTYPE_STRIDE");
                assert_eq!((iw0 >> 27) & 0x7f, texformat, "{what}: FORMAT");
                assert_eq!(
                    ((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff),
                    (u64::from(width) - 1, u64::from(height) - 1),
                    "{what}: the stack's size less one"
                );
                assert_eq!((iw1 >> 59) & 1, 1, "{what}: alpha_msb");
                assert_eq!(iw1 & 0xffff, u64::from(width) - 1, "{what}: the row pitch less one");
                assert_eq!(w[7], PVR_PCK_FORMAT_INVALID, "{what}: PCK_INFO invalid, raw integers");
                if type_ == GLES_TEXTYPE_2D_ARRAY {
                    /* a native-array program's layer address stays on the
                     * image (tests/pvr_fbo_tex2darray_layers.rs) */
                    assert_eq!((w[4], w[5], w[6]), (0, 0x1000, 0x80), "{what}: layer size 0, its own base");
                } else {
                    assert_eq!(w[4], width * height * bytes, "{what}: the stack's bytes");
                    assert_eq!((w[5], w[6]), (0, 0), "{what}: no base in the meta words");
                }
            }
        }
    }

    #[test]
    fn narrow_luminance_alpha_descriptors_take_u8_formats_swizzles_and_their_pack_info() {
        let base = GlesTextureBind {
            base_gpu: 0x80_0000_1000,
            width: 3,
            height: 12,
            stride_texels: 4,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        /* pack info 0x140, the default; 0x11f is a test-knobs arm (mode 2) */
        let modes: &[(i32, u32)] = if cfg!(feature = "test-knobs") {
            &[(1, TEX_PCK_INFO_RGBA8_UNORM), (2, TEX_PCK_INFO_COMPRESSED_UNORM)]
        } else {
            &[(1, TEX_PCK_INFO_RGBA8_UNORM)]
        };
        for &(mode, pck) in modes {
            #[cfg(feature = "test-knobs")]
            let was = pvr_debug_set_narrow_la(mode);
            for (format, word0, bytes) in [
                (GLES_TEXFMT_L8, TEX_IMAGE_WORD0_L8, 1u32),
                (GLES_TEXFMT_A8, TEX_IMAGE_WORD0_A8, 1),
                (GLES_TEXFMT_LA8, TEX_IMAGE_WORD0_LA8, 2),
                (GLES_TEXFMT_R8, TEX_IMAGE_WORD0_R8, 1),
                (GLES_TEXFMT_RG8, TEX_IMAGE_WORD0_RG8, 2),
            ] {
                let w = desc(&GlesTextureBind { format, ..base });
                let iw0 = word0 | (2u64 << 34) | (11u64 << 48);
                assert_eq!((w[0], w[1]), (iw0 as u32, (iw0 >> 32) as u32), "format {format}");
                let iw1 = TEX_IMAGE_WORD1_BASE | 3 | (1u64 << 60) | ((0x80_0000_1000u64 >> 2) << 16);
                assert_eq!((w[2], w[3]), (iw1 as u32, (iw1 >> 32) as u32), "format {format}");
                assert_eq!(w[4], 4 * 12 * bytes, "layer bytes, format {format}");
                assert_eq!(w[7], pck, "format {format} mode {mode}");
            }
            #[cfg(feature = "test-knobs")]
            pvr_debug_set_narrow_la(was);
        }
        /* texstate.xml FORMAT (bits 27..33): U8 = 0, U8U8 = 7; STRIDE textype 4;
         * swizzles (14..16, 11..13, 8..10, 5..7), SRCCHAN_n = n, ONE 4, ZERO 5 */
        let swiz = |w: u64| (((w >> 14) & 7), ((w >> 11) & 7), ((w >> 8) & 7), ((w >> 5) & 7));
        assert_eq!((TEX_IMAGE_WORD0_L8 >> 27, TEX_IMAGE_WORD0_A8 >> 27, TEX_IMAGE_WORD0_LA8 >> 27), (0, 0, 7));
        assert_eq!(swiz(TEX_IMAGE_WORD0_L8), (0, 0, 0, 4), "L8 reads (L, L, L, 1)");
        assert_eq!(swiz(TEX_IMAGE_WORD0_A8), (5, 5, 5, 0), "A8 reads (0, 0, 0, A)");
        assert_eq!(swiz(TEX_IMAGE_WORD0_LA8), (0, 0, 0, 1), "LA8 reads (L, L, L, A)");
        assert_eq!((TEX_IMAGE_WORD0_R8 >> 27, TEX_IMAGE_WORD0_RG8 >> 27), (0, 7), "R8 is U8, RG8 U8U8");
        assert_eq!(swiz(TEX_IMAGE_WORD0_R8), (0, 5, 5, 4), "R8 reads (R, 0, 0, 1)");
        assert_eq!(swiz(TEX_IMAGE_WORD0_RG8), (0, 1, 5, 4), "RG8 reads (R, G, 0, 1)");
        for w0 in [TEX_IMAGE_WORD0_L8, TEX_IMAGE_WORD0_A8, TEX_IMAGE_WORD0_LA8, TEX_IMAGE_WORD0_R8, TEX_IMAGE_WORD0_RG8]
        {
            assert_eq!(w0 & 7, 4, "STRIDE");
        }
    }

    #[test]
    fn a_float_texture_keeps_its_mip_chain() {
        let t = GlesTextureBind {
            format: GLES_TEXFMT_RGBA16F,
            width: 4,
            height: 4,
            stride_texels: 4,
            mip_levels: 3,
            mip_filter: 2,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw1 = ((w[3] as u64) << 32) | w[2] as u64;
        assert_eq!(iw1 >> 60, 3);
        assert_ne!(iw1 & (1 << 15), 0, "mipmaps_present");
        assert_ne!(w[9] & TEX_SAMPLER_MIP_LINEAR_HI, 0);
    }

    /// The u4.6 maxlod of a descriptor: sampler word0 [23:31] plus word1 [0].
    fn desc_maxlod(w: &[u32; TEX_DESC_DWORDS as usize]) -> u32 {
        ((w[8] >> 23) & 0x1ff) | ((w[9] & 1) << 9)
    }

    #[test]
    fn the_lod_range_stops_at_the_last_level_of_the_chain() {
        /* levels the core says are filled, not the hardware maximum: a
         * sampler allowed past them reads memory nobody wrote */
        let base = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            width: 64,
            height: 64,
            stride_texels: 64,
            mip_filter: 2,
            ..GlesTextureBind::ZERO
        };
        for (levels, maxlod) in [(2u8, 64u32), (3, 128), (7, 384)] {
            let w = desc(&GlesTextureBind { mip_levels: levels, ..base });

            assert_eq!(desc_maxlod(&w), maxlod, "{levels} level(s)");
            assert_eq!(((w[3] as u64) << 32 | w[2] as u64) >> 60, levels as u64);
        }
        /* a chain longer than the hardware's CLAMP MAX is clamped to it */
        assert_eq!(desc_maxlod(&desc(&GlesTextureBind { mip_levels: 16, ..base })), TEX_SAMPLER_MAXLOD_MAX);
        /* one level: no LOD range at all */
        assert_eq!(desc_maxlod(&desc(&GlesTextureBind { mip_levels: 1, ..base })), 0);
    }

    /// glmark2 terrain's 800x600 RGBA8 chain, as the GL core binds it (gl::
    /// draw a_generated_npot_chain_is_complete_with_repeat: ten levels,
    /// LINEAR_MIPMAP_LINEAR, stride 1024): laid out as the 1024x1024 chain
    /// (gl::texture pot_chain_layout, Mesa pvr's physical extent), it is
    /// described as Mesa's pvr_arch_tex_state.c describes a linear image:
    /// - TEXSTATE_IMAGE_WORD0 (texstate.xml:272-291): textype STRIDE (4),
    ///   texformat U8U8U8U8 (12) at [27:33], the API extent minus one,
    ///   width 799 at [34:47] and height 599 at [48:61];
    /// - TEXSTATE_STRIDE_IMAGE_WORD1 (texstate.xml:315-329): stride 1023 at
    ///   [0:14] (the physical width, Mesa's `u_minify(physical_extent.width,
    ///   base_level)`), mipmaps_present at [15], texaddr at [16:53],
    ///   alpha_msb at [59], num_mip_levels 10 at [60:63];
    /// - the sampler's maxlod 9 levels (u4.6: 576).
    ///
    /// The TPU finds level l at the offset Mesa's pvr_image_plane_setup_mip_
    /// levels gives it from that stride and the power-of-two height; the GL
    /// core put it there (gl::texture the_powervr_800x600_chain_has_mesas_
    /// offsets).
    #[test]
    fn an_800x600_npot_chain_is_a_stride_texture_of_the_power_of_two_pitch() {
        let base_gpu = HEAP_GENERAL_BASE + 0x40_0000;
        let t = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D,
            layers: 1,
            base_gpu,
            width: 800,
            height: 600,
            stride_texels: 1024,
            bytes: 1024 * 600 * 4,
            linear_filter: 1,
            min_linear: 1,
            mip_filter: 2,
            mip_levels: 10,
            ..GlesTextureBind::ZERO
        };
        let w = desc(&t);
        let iw0 = w[0] as u64 | (w[1] as u64) << 32;
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!(iw0 & 7, 4, "textype STRIDE");
        assert_eq!((iw0 >> 27) & 0x7f, 12, "texformat U8U8U8U8");
        assert_eq!(((iw0 >> 34) & 0x3fff, (iw0 >> 48) & 0x3fff), (799, 599), "the API extent, minus one");
        assert_eq!(iw0, 0x0257_0C7C_6000_0A64, "IMAGE_WORD0");
        assert_eq!(iw1 & 0x7fff, 1023, "stride: the power-of-two width, minus one");
        assert_eq!((iw1 >> 15) & 1, 1, "mipmaps_present");
        assert_eq!((iw1 >> 16) & 0x3F_FFFF_FFFF, base_gpu >> 2, "texaddr: level 0");
        assert_eq!((iw1 >> 59) & 1, 1, "alpha_msb");
        assert_eq!(iw1 >> 60, 10, "num_mip_levels: GL's ten");
        assert_eq!(iw1, 0xA800_0000_0000_83FF | (base_gpu >> 2) << 16, "STRIDE_IMAGE_WORD1");
        assert_eq!(desc_maxlod(&w), 9 * 64, "the LOD range stops at level 9 (1x1)");
        /* the same chain without a mipmap filter samples level 0 alone, at
         * the same stride */
        let w = desc(&GlesTextureBind { mip_filter: 0, ..t });
        let iw1 = w[2] as u64 | (w[3] as u64) << 32;
        assert_eq!((iw1 & 0x7fff, (iw1 >> 15) & 1, iw1 >> 60), (1023, 0, 1));
    }

    #[test]
    fn a_single_level_texture_whose_filters_differ_can_still_minify() {
        /* The TPU picks the min or mag filter on the CLAMPED LOD (Mesa
         * pvr_arch_sampler.c:88-97); with maxlod 0 it always magnified, so
         * GL_TEXTURE_MIN_FILTER was ignored (dEQP filtering.2d linear_nearest_*
         * and nearest_linear_*, AM62P). One level, filters differing: LOD up
         * to 1.0, and the image still has one level (the texel is level 0's). */
        let base = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            width: 64,
            height: 64,
            stride_texels: 64,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        for (min, mag, want) in [(1u8, 0u8, 64u32), (0, 1, 64), (1, 1, 0), (0, 0, 0)] {
            let w = desc(&GlesTextureBind { min_linear: min, linear_filter: mag, ..base });
            assert_eq!(desc_maxlod(&w), want, "min_linear {min} linear_filter {mag}");
            assert_eq!(((w[3] as u64) << 32 | w[2] as u64) >> 60, 1, "one level in the image");
        }
    }

    #[test]
    fn s_and_t_wrap_are_programmed_independently() {
        let base = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            width: 4,
            height: 4,
            stride_texels: 4,
            mip_levels: 1,
            ..GlesTextureBind::ZERO
        };
        /* ADDRMODE is three bits per axis: REPEAT 0, FLIP 1 (GL's mirrored
         * repeat), CLAMP_TO_EDGE 2. W is never sampled and always clamps. */
        let mask = (7 << TEX_SAMPLER_ADDRMODE_U_SHIFT)
            | (7 << TEX_SAMPLER_ADDRMODE_V_SHIFT)
            | (7 << TEX_SAMPLER_ADDRMODE_W_SHIFT);
        let want = |u: u32, v: u32| {
            (u << TEX_SAMPLER_ADDRMODE_U_SHIFT)
                | (v << TEX_SAMPLER_ADDRMODE_V_SHIFT)
                | (TEX_ADDRMODE_CLAMP_TO_EDGE << TEX_SAMPLER_ADDRMODE_W_SHIFT)
        };

        for (ws, wt, u, v) in [
            (GLES_WRAP_REPEAT, GLES_WRAP_REPEAT, TEX_ADDRMODE_REPEAT, TEX_ADDRMODE_REPEAT),
            (GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_REPEAT, TEX_ADDRMODE_CLAMP_TO_EDGE, TEX_ADDRMODE_REPEAT),
            (GLES_WRAP_REPEAT, GLES_WRAP_CLAMP_TO_EDGE, TEX_ADDRMODE_REPEAT, TEX_ADDRMODE_CLAMP_TO_EDGE),
            (GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_CLAMP_TO_EDGE, TEX_ADDRMODE_CLAMP_TO_EDGE, TEX_ADDRMODE_CLAMP_TO_EDGE),
            (GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_REPEAT, TEX_ADDRMODE_FLIP, TEX_ADDRMODE_REPEAT),
            (GLES_WRAP_REPEAT, GLES_WRAP_MIRRORED_REPEAT, TEX_ADDRMODE_REPEAT, TEX_ADDRMODE_FLIP),
            (GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_CLAMP_TO_EDGE, TEX_ADDRMODE_FLIP, TEX_ADDRMODE_CLAMP_TO_EDGE),
        ] {
            let t = GlesTextureBind { wrap_s: ws, wrap_t: wt, ..base };
            assert_eq!(desc(&t)[9] & mask, want(u, v), "wrap {ws}/{wt}");
        }
        /* the bits the descriptor used to be written with, by hand */
        assert_eq!(TEX_ADDRMODE_CLAMP_TO_EDGE << TEX_SAMPLER_ADDRMODE_U_SHIFT, 0x0000_0400);
        assert_eq!(TEX_ADDRMODE_CLAMP_TO_EDGE << TEX_SAMPLER_ADDRMODE_V_SHIFT, 0x0000_2000);
        assert_eq!(TEX_ADDRMODE_CLAMP_TO_EDGE << TEX_SAMPLER_ADDRMODE_W_SHIFT, 0x0200_0000);
    }
}
