// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The draw path: resolve the current GL context into one [`GlesDraw`] and
//! hand it to the backend (`gl_draw.c`).
//!
//! This is where the recorded GL state machine collapses onto the
//! (silicon-proven) PowerVR backend boundary:
//! ```text
//!   - target      <- default window surface (or the bound FBO's colour buffer)
//!   - do_clear    <- pending glClear (color), fused into this kick's tile-load
//!   - geometry    <- prim + index_count (+ index buffer for glDrawElements)
//!   - shaders     <- linked program's rvs/rfs (USC uploaded once, cached per prog)
//!   - attributes  <- each enabled VS input, resolved via the VS shc_attrib map to
//!                    a gles_attrib (vi register + the bound VBO's GPU VA)
//!   - uniforms    <- program's packed dword block, uploaded and pointed at by both
//!                    VS and FS push-const
//!   - textures    <- the bound TEXTURE_2D wired to its sampler unit
//!   - fixed-func  <- depth / cull / scissor / stencil mapped to PVR enums; blend
//!                    selects a fragment-shader variant (fb-fetch + blend in the FS)
//! ```
#![allow(non_snake_case)]

use core::ffi::c_void;
use core::fmt::Write as _;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use super::buffer;
use super::buffer_table;
use super::compile_note;
use super::consts::*;
use super::context::{
    self, gl_trace, obj_index, tex_pitch, GlContext, GlProgram, GlTexture, GlVertexAttrib, GlVertexInput,
    CAP_COLOR_ATTACHMENTS, CAP_SAMPLERS, MAX_CONTEXTS, MAX_PROGRAMS, MAX_SHARE_GROUPS, MAX_TEXTURES,
    MAX_UNIFORM_DWORDS, MAX_VERTEX_ATTRIBS, TEXTURE_SLOTS,
};
use super::framebuffer;
use super::tf;
use super::types::*;
use crate::backend::{self, *};
use crate::draw_steps::{self, Step};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
use crate::shaderc::online::vivante::wide128_rt::RtPlanes;
use crate::shaderc::{self, *};
use crate::util::{self, Bytes, FmtBuf, Global};

/// State of a glClear that has not been fused into a draw yet. glClear
/// records it (colour captured at glClear time, per GL); the next glDraw*
/// fuses it into `GlesDraw::do_clear` (one kick, clear-on-tile-load);
/// [`flush_pending_clear`] emits a clear-only kick for a glClear with no
/// following draw (called from glFlush/glFinish).
pub struct PendingClear {
    pub color: bool,
    pub rgba: [f32; 4],
    pub depth: bool,
    pub depth_value: f32,
    pub stencil: bool,
    pub stencil_value: u8,
    /// The framebuffer bound when the clear was recorded
    /// ([`pending_clear_for`]).
    pub fb: GLuint,
    /// The state that decides what a clear touches, AS IT STOOD AT THE CALL.
    ///
    /// GL ES 2.0 4.2.3: "the scissor test [and] the buffer writemasks affect
    /// the operation of glClear". They are the application's state at
    /// `glClear`, not whenever this library gets round to emitting the clear
    /// -- and this library defers it, either into the next draw or to a
    /// flush. Reading them late lost the colour clear of an application that
    /// restores its masks before drawing: `glClear(COLOR|STENCIL);
    /// glColorMask(0,0,0,0); draw; glColorMask(1,1,1,1); draw` is the
    /// stencil-then-cover fill FemtoVG and Slint are built on.
    ///
    /// A `glClear` issued under different state cannot join a pending one, so
    /// [`settle_clear_state`] emits the pending clear first rather than
    /// letting the newer state rewrite it.
    pub state: ClearState,
}

/// The write masks and scissor box in force at a `glClear`; see
/// [`PendingClear::state`].
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearState {
    /// One bit per colour channel, as [`clear_color_mask`] packs them.
    pub color_mask: u8,
    pub depth_mask: bool,
    pub stencil_write_mask: u8,
    /// The scissor box, or `None` when the scissor test was off.
    pub scissor: Option<[GLint; 4]>,
    /// glClearBuffer(GL_COLOR, n): bit n; 0 for glClear, every target
    /// (`GlesDraw::clear_target_mask`).
    pub target_mask: u8,
}

impl ClearState {
    /// GL's initial state: every mask open, no scissor -- a clear that
    /// touches every pixel of every buffer it names.
    pub const CLEAR_ALL: ClearState =
        ClearState { color_mask: 0xf, depth_mask: true, stencil_write_mask: 0xff, scissor: None, target_mask: 0 };
}

impl PendingClear {
    /// No clear pending.
    const NONE: PendingClear = PendingClear {
        color: false,
        rgba: [0.0; 4],
        depth: false,
        depth_value: 1.0,
        stencil: false,
        stencil_value: 0,
        fb: 0,
        state: ClearState::CLEAR_ALL,
    };
}

/// The pending clear of each context slot. A clear is a command of the
/// context that issued it, so only that context's draws and flushes consume
/// it. It was one process-wide record until 2026-09-29 (review R-04): with
/// two contexts switched through the C API (`gl_context_set_current`, which
/// did not flush), B's next draw took A's clear -- A's colour in B's target
/// -- and A lost it. Kept here rather than in `GlContext` so that the
/// struct's C view does not change (as `UNIFORM_BUFFERS`), and because the
/// consumers below hold the record across calls that take the context.
static PENDING: Global<[PendingClear; MAX_CONTEXTS]> = Global::new([PendingClear::NONE; MAX_CONTEXTS]);

/// The full clear of each context slot that waits on a framebuffer that is
/// not bound ([`park_pending_clear`]). glmark2 clears the window, then binds
/// an FBO: emitting the window's clear there was a clear-only kick a frame
/// that the window's draw would have carried for nothing
/// (docs/notes/pvr-extra-kick.md, 52 -> 51 kicks a terrain frame).
static PARKED: Global<[PendingClear; MAX_CONTEXTS]> = Global::new([PendingClear::NONE; MAX_CONTEXTS]);

/// For each context slot, the object stamp (`context::next_object_stamp`) at
/// which the pending clear lost a depth or stencil image to a delete but kept
/// that part ([`drop_clear_of`]); 0: it did not.
static CLEAR_DS_GONE: Global<[u32; MAX_CONTEXTS]> = Global::new([0; MAX_CONTEXTS]);

fn clear_ds_gone(c: &GlContext) -> &'static mut u32 {
    // SAFETY: as `pending_clear_of`.
    unsafe { &mut CLEAR_DS_GONE.get()[c.index as usize % MAX_CONTEXTS] }
}

/// `c`'s pending clear (glClear records it; the next draw fuses it in).
pub fn pending_clear_of(c: &GlContext) -> &'static mut PendingClear {
    // SAFETY: single-threaded by contract; callers use the reference for a
    // few field accesses and do not hold it across calls into this module.
    unsafe { &mut PENDING.get()[c.index as usize % MAX_CONTEXTS] }
}

/// `c`'s parked clear ([`PARKED`]).
fn parked_clear_of(c: &GlContext) -> &'static mut PendingClear {
    // SAFETY: as `pending_clear_of`.
    unsafe { &mut PARKED.get()[c.index as usize % MAX_CONTEXTS] }
}

/// A context slot starts, or its context is destroyed: nothing is pending.
pub(super) fn reset_pending_clear(index: u8) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe {
        PENDING.get()[index as usize % MAX_CONTEXTS] = PendingClear::NONE;
        PARKED.get()[index as usize % MAX_CONTEXTS] = PendingClear::NONE;
        CLEAR_DS_GONE.get()[index as usize % MAX_CONTEXTS] = 0;
    }
}

/// Whether `c` has a clear pending (colour, depth or stencil), parked or not.
pub fn has_pending_clear(c: &GlContext) -> bool {
    let (pc, pk) = (pending_clear_of(c), parked_clear_of(c));
    pc.color || pc.depth || pc.stencil || pk.color || pk.depth || pk.stencil
}

/// The current context's pending clear (tests).
#[cfg(test)]
pub fn pending_clear() -> &'static mut PendingClear {
    pending_clear_of(context::current().expect("a current context"))
}

/* Per-program GPU-side cache: USC uploads (fixed after link) + a reusable uniform
 * upload buffer. Keyed by program handle. Kept out of GlProgram so the public
 * object stays small. */
const PROG_MAX_FS_VARIANTS: usize = 4;

/// A variant slot type whose all-zero bytes are an empty slot, so that
/// [`VarSlots`] may hand out a `util::calloc` block as slots.
///
/// # Safety
/// Every field of the type must be valid when all-zero.
unsafe trait ZeroSlot {}

/// The variants of one kind of one program, `N` slots in one heap block
/// (issue #30166). The block is taken at the first draw that needs a
/// variant of this kind, not kept in the draw path's static: a `ShcShader`
/// by value per slot, times every program of every context, was 31 MB of
/// RAM that most programs never use. A program that never needs one holds
/// a null pointer.
///
/// It reads as a slice: empty before the block is taken, all `N` slots
/// after, so a look-up on a program without a block finds nothing. A slot
/// is indexed only after [`VarSlots::take`] gave the block. The block goes
/// with the program ([`invalidate_program_in`]: glDeleteProgram, a relink,
/// and the share group's last holder letting go), after its slots were
/// emptied. All-zero (null) is valid, as `ProgGpu` requires.
struct VarSlots<T: ZeroSlot, const N: usize>(*mut [T; N]);

/// Variant blocks taken and not yet given back, for the host tests: a
/// program that never needs a variant takes none, and a deleted program
/// leaves none.
static LIVE_VAR_SLOTS: AtomicU32 = AtomicU32::new(0);

/// A program's variant block could not be allocated (logged once).
static VAR_SLOTS_OOM_LOGGED: AtomicBool = AtomicBool::new(false);

/// The blend, sampler-state and 128-bit plane variant blocks programs hold
/// now ([`VarSlots`]).
#[cfg(test)]
fn live_shader_variant_blocks() -> u32 {
    LIVE_VAR_SLOTS.load(Ordering::Relaxed)
}

impl<T: ZeroSlot, const N: usize> VarSlots<T, N> {
    /// The block, allocated now if the program has none; `None` when the
    /// heap is out (the caller then does what it does for a variant it
    /// cannot have).
    fn take(&mut self) -> Option<&mut [T; N]> {
        if self.0.is_null() {
            // SAFETY: calloc has no preconditions; all-zero slots are empty
            // (`ZeroSlot`), and calloc's alignment suits any of them.
            let b = unsafe { util::calloc(1, core::mem::size_of::<[T; N]>()) } as *mut [T; N];
            if b.is_null() {
                if !VAR_SLOTS_OOM_LOGGED.swap(true, Ordering::Relaxed) {
                    glog!("yakogl: out of heap for a program's shader variant slots");
                }
                return None;
            }
            LIVE_VAR_SLOTS.fetch_add(1, Ordering::Relaxed);
            self.0 = b;
        }
        // SAFETY: the block allocated above or before, owned by this
        // program's `ProgGpu` alone (single-threaded by contract).
        unsafe { self.0.as_mut() }
    }

    /// Give the block back. The caller emptied every slot first (their
    /// uploads freed, their shaders released); the program has no slot of
    /// this kind afterwards.
    fn free_block(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: the block `take` allocated with util::calloc, freed once
        // (the pointer is cleared below).
        unsafe { util::free(self.0 as *mut c_void) };
        self.0 = core::ptr::null_mut();
        LIVE_VAR_SLOTS.fetch_sub(1, Ordering::Relaxed);
    }
}

impl<T: ZeroSlot, const N: usize> core::ops::Deref for VarSlots<T, N> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        // SAFETY: null, or the block `take` allocated (see `take`).
        unsafe { self.0.as_ref() }.map_or(&[], |b| &b[..])
    }
}

impl<T: ZeroSlot, const N: usize> core::ops::DerefMut for VarSlots<T, N> {
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`.
        unsafe { self.0.as_mut() }.map_or(&mut [], |b| &mut b[..])
    }
}

/// A fragment-shader variant compiled for one blend state (blending is lowered
/// into the FS on this GPU); its USC is uploaded once and reused.
struct ProgFsVariant {
    /// 0 = unused slot.
    blend_key: u32,
    /// The fragment half of the sampler-state variant it was compiled from
    /// ([`ProgLodVariant::key`]); `LodKey::NONE` = the program's own
    /// fragment shader.
    lod_key: shaderc::LodKey,
    /// Looked up and not available.
    missing: bool,
    /// [`ProgGpu::fs_clock`] at its last use.
    stamp: u32,
    sh: ShcShader,
    usc: OsalGpuMem,
}

// SAFETY: every field of ProgFsVariant is valid when all-zero.
unsafe impl ZeroSlot for ProgFsVariant {}

struct ProgGpu {
    valid: bool,
    vs_usc: OsalGpuMem,
    fs_usc: OsalGpuMem,
    uniforms: OsalGpuMem,
    /// The frame that last read `uniforms` (see [`staging_reserve`]).
    uniforms_kick: u32,
    /// The blend variants of the program ([`fs_variant_for`]).
    fs_var: VarSlots<ProgFsVariant, PROG_MAX_FS_VARIANTS>,
    /// Draws that asked for a blend variant: the variants' age.
    fs_clock: u32,
    /// Which texture bindings' filter state each stage's code depends on
    /// (`ShcBackend::lod_sensitivity`, `shaderc::LodKey` bits; [vertex,
    /// fragment]), asked once after the link ([`draw_lod_key`]).
    lod_sense: [u64; 2],
    lod_sense_known: bool,
    /// Whether the fragment shader has a sample-kill variant
    /// (`shaderc::LodKey::sample_kill`): 0 not asked yet, 1 no, 2 yes.
    /// Asked the first time a draw needs one ([`draw_lod_key`]), not after
    /// every link: most programs never draw with a partial sample mask.
    kill_sense: u8,
    /// The sampler-state variants of the program ([`lod_variant_for`]).
    lod_var: VarSlots<ProgLodVariant, PROG_MAX_LOD_VARIANTS>,
    /// Draws that asked for a variant: the variants' age.
    lod_clock: u32,
    /// The vertex-input variants of the program, on the heap from its
    /// first draw that needs one ([`vtx`]); none before.
    #[cfg(feature = "gpu-powervr")]
    vtx: vtx::Variants,
    /// The uniform-value variants of the program ([`uvar`]): null until
    /// its first draw asks, no heap when its vertex shader keys no word.
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    uni: uvar::Variants,
    /// The plan of the fragment shader's discards that only uniforms
    /// decide ([`kill`]): null until the first draw of a program that
    /// discards asks.
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    kill: kill::Plan,
    /// Which sampler bindings a 128-bit plane key would change in each stage
    /// (`shaderc::wide128_sensitivity`; [vertex, fragment]), asked once after
    /// the link ([`wide128_select`]).
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_sense: [u32; 2],
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_sense_known: bool,
    /// Which sampler bindings of each stage are shadow samplers
    /// ([`shadow_units`]; [vertex, fragment]), worked out with `w128_sense`:
    /// a float depth texture bound to one compares in the shader, keyed in
    /// the same plane key ([`shadow_compares`]).
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_shadow: [u32; 2],
    /// The 128-bit plane-join variants of the program ([`w128_variant_for`]).
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_var: VarSlots<ProgW128Variant, PROG_MAX_W128_VARIANTS>,
    /// Draws that asked for a plane variant: the variants' age.
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_clock: u32,
    /// The plane key of the program's last draw ([vertex, fragment]; empty:
    /// its own shaders), for the host tests.
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_last: [shaderc::Wide128Planes; 2],
    /// The render-target plane key of the program's last draw ([vertex,
    /// fragment]; the vertex key is always empty), for the host tests.
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    rt_last: [RtPlanes; 2],
    /// A draw asked for the render-target key since the link.
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    rt_known: bool,
    /// Plane variants dropped for another key (the least recently used slot
    /// taken), for the host tests.
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    w128_evicted: u32,
    /// The dwords of `gl_DepthRange`'s rows in each stage's block ([vertex,
    /// fragment], each [near, far, diff]; [`SHC_UNIFORM_NO_BLOCK`] for a row
    /// the stage lacks), found once after the link ([`depth_range_rows`]).
    depth_rows: [[u16; 3]; 2],
    depth_rows_known: bool,
}

/// 128-bit plane-join variants a program keeps (GC7000): one covers a
/// program drawn with an RGBA32F/UI/I texture, two one that alternates it
/// with another 128-bit binding layout.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
const PROG_MAX_W128_VARIANTS: usize = 2;

/// One 128-bit plane variant: each stage whose plane key is not empty
/// compiled again under it and the draw's sampler-state key
/// (the vertex stage `shaderc::wide128_variant`, the fragment stage
/// `shaderc::wide128_rt_variant` with its sampler and render-target keys
/// together), its USC uploaded once; a fragment variant
/// linked to the draw's vertex shader. A stage whose keys are empty is not
/// held here (the draw keeps the shader it had).
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
struct ProgW128Variant {
    used: bool,
    /// [vertex, fragment] sampler plane keys; with `rt`, never all empty in
    /// a used slot.
    planes: [shaderc::Wide128Planes; 2],
    /// The fragment stage's render-target plane key ([`rt_planes_key`]).
    rt: RtPlanes,
    /// The sampler-state key ([`ProgLodVariant::key`]) it was compiled for.
    lod: [shaderc::LodKey; 2],
    /// Asked for and not available: its draws are refused.
    missing: bool,
    /// [`ProgGpu::w128_clock`] at its last use.
    stamp: u32,
    vs: ShcShader,
    fs: ShcShader,
    vs_usc: OsalGpuMem,
    fs_usc: OsalGpuMem,
}

// SAFETY: every field of ProgW128Variant is valid when all-zero.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
unsafe impl ZeroSlot for ProgW128Variant {}

/// Sampler-state variants a program keeps beside its own two shaders, per
/// share group: a draw whose key has none takes the least recently used
/// slot. Two cover a program drawn with a mipmapped and a plain texture in
/// turn (Qt Quick's atlas and an image), and a program that cycles through
/// more recompiles from the keep region's cache, not from source.
const PROG_MAX_LOD_VARIANTS: usize = 2;

/// One sampler-state variant: the program's two stages compiled for one key
/// (`ShcBackend::sampler_variant`), the fragment shader linked to the
/// vertex shader, each USC uploaded once. A stage whose key is 0 is the
/// program's own shader and its USC (`own_*` false).
struct ProgLodVariant {
    used: bool,
    /// [vertex, fragment] `shaderc::LodKey`; never both `LodKey::NONE` in a
    /// used slot.
    key: [shaderc::LodKey; 2],
    /// Asked for and not available (the compile or the upload failed): its
    /// draws take the program's own shaders.
    missing: bool,
    /// [`ProgGpu::lod_clock`] at its last use.
    stamp: u32,
    vs: ShcShader,
    fs: ShcShader,
    vs_usc: OsalGpuMem,
    fs_usc: OsalGpuMem,
}

// SAFETY: every field of ProgLodVariant is valid when all-zero.
unsafe impl ZeroSlot for ProgLodVariant {}

/// Vertex-input variants (issue #29188): only the PowerVR's fetch takes raw
/// words for the vertex shader to decode.
#[cfg(feature = "gpu-powervr")]
#[path = "draw_vtx.rs"]
mod vtx;
#[cfg(all(feature = "gpu-powervr", feature = "host-test"))]
pub use vtx::{live_variant_blocks, vertex_keys_computed};

/// Uniform-value variants (issue #29236): the PowerVR's vertex shader
/// compiled for the values of the uniform words its branches read.
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
#[path = "draw_uvar.rs"]
mod uvar;
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online", feature = "host-test"))]
pub use uvar::uniform_variant_counts;

/// Discards that only uniforms decide (issue #31633): the PowerVR's draws
/// without the kill where no discard can be reached, and no draw where
/// every fragment is discarded.
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
#[path = "draw_kill.rs"]
mod kill;
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online", feature = "host-test"))]
pub use kill::discard_plan_counts;

/// A glDrawElements that is the last one again (issue #33058): the Mali's
/// arch-7 path takes one without its being built.
#[cfg(feature = "gpu-mali")]
#[path = "draw_repeat.rs"]
mod repeat;
#[cfg(feature = "gpu-mali")]
pub use repeat::{draw_repeats, DRAW_STATE};

/// Room in the keep region for the application's shaders: variants given
/// back when it is full (issue #29236).
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
#[path = "draw_room.rs"]
mod room;
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online", feature = "host-test"))]
pub use room::variants_evicted;

/// An application's compile or link step (the back end's return), run
/// again after variants that only speed draws up are given back when the
/// keep region has no room for it ([`room`]). Elsewhere, run once: no other
/// build keeps such variants.
pub(crate) fn with_keep_room(compile: impl FnMut() -> i32) -> i32 {
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    return room::with_room(compile);
    #[cfg(not(all(feature = "gpu-powervr", feature = "shaderc-online")))]
    {
        let mut compile = compile;
        compile()
    }
}

/// Uses of a vertex-input or uniform-value variant, by every program: the
/// stamp that orders them for [`room`].
#[cfg(feature = "gpu-powervr")]
static VARIANT_TICK: AtomicU32 = AtomicU32::new(0);

/// The next [`VARIANT_TICK`] stamp.
#[cfg(feature = "gpu-powervr")]
fn variant_tick() -> u32 {
    VARIANT_TICK.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// The file-static state of the draw path. Every field is valid when all-zero.
struct DrawState {
    pg: [[ProgGpu; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// Reusable scratch for client-side (non-VBO) index arrays.
    index_scratch: Staging,
    /// ... and for client-side vertex arrays, one per attribute (uploaded per
    /// draw, converted to tightly packed float32).
    attrib_scratch: [Staging; MAX_VERTEX_ATTRIBS],
    /// Staging for a VS input whose attribute index another input of the
    /// same draw already staged into `attrib_scratch` (glBindAttribLocation
    /// may bind two inputs to one index; they must not share a buffer),
    /// by the input's slot in `GlesDraw::attribs`.
    dup_scratch: [Staging; MAX_DRAW_ATTRIBS],
    /// Last-use stamps ([`staging_reserve`]) of the staging buffers.
    index_kick: u32,
    attrib_kick: [u32; MAX_VERTEX_ATTRIBS],
    dup_kick: [u32; MAX_DRAW_ATTRIBS],
    /// Draws the backend refused, reported so far (a budget of
    /// [`DRAW_FAIL_LOGS`] lines).
    draw_fail_reported: u32,
    /* One GlesDraw per user (~1 KB each): kept off small RTOS stacks (one
     * context, no reentrancy). */
    clear_draw: GlesDraw,
    arrays_draw: GlesDraw,
    elements_draw: GlesDraw,
    /// glDrawElements: "indices with no ELEMENT_ARRAY_BUFFER" reports so far.
    index_reported: i32,
}

static STATE: Global<DrawState> = Global::zeroed();

/// The draw path's live pool memory for the owner report
/// ([`super::context::yakogl_pool_owners`]): every program's code and
/// uniforms with its variants, and the staging buffers.
pub(crate) fn pool_owners() -> (crate::osal::OwnerTally, crate::osal::OwnerTally) {
    use crate::osal::OwnerTally;
    // SAFETY: single-threaded by contract (the report runs between frames).
    let st = unsafe { STATE.get() };
    let (mut progs, mut staging) = (OwnerTally::default(), OwnerTally::default());
    for pg in st.pg.iter().flat_map(|g| g.iter()) {
        for m in [&pg.vs_usc, &pg.fs_usc, &pg.uniforms] {
            progs.add(m);
        }
        for v in pg.fs_var.iter() {
            progs.add(&v.usc);
        }
        for v in pg.lod_var.iter() {
            progs.add(&v.vs_usc);
            progs.add(&v.fs_usc);
        }
        #[cfg(feature = "gpu-powervr")]
        pg.vtx.tally(&mut progs);
        #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
        pg.uni.tally(&mut progs);
        #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
        for v in pg.w128_var.iter() {
            progs.add(&v.vs_usc);
            progs.add(&v.fs_usc);
        }
    }
    let blocks = st.attrib_scratch.iter().chain(st.dup_scratch.iter());
    for s in core::iter::once(&st.index_scratch).chain(blocks).filter(|s| !s.on_heap) {
        staging.add(&s.mem);
    }
    (progs, staging)
}

/// The attribute slots of one GlesDraw.
const MAX_DRAW_ATTRIBS: usize = context::MAX_VERTEX_INPUTS;

/// Whether the GPU's fetch of `pa` stays inside the `avail` bytes behind it:
/// a vertex element of one to four components whose last fetch -- `count`
/// vertices (or instances) at `pa.stride`, then `extent` bytes -- ends at or
/// before the end of its buffer or staged copy.
///
/// The one check every attribute passes before the backend sees it,
/// whichever way it was sourced. The GPU reading past the memory it was
/// given is how one client left the GC7000 drawing garbage for every client
/// after it (gl_test 63 on an etna_shc program, a mat4 recorded as 16
/// components: a 64-byte stride over a copy of 16-byte rows); the next
/// mismatch between a record and the draw path must be refused here, not
/// fetched.
fn fetch_fits(pa: &GlesAttrib, count: u32, extent: u64, avail: u64) -> bool {
    let last = u64::from(count.saturating_sub(1)) * u64::from(pa.stride);
    (1..=4).contains(&pa.components) && last.checked_add(extent).is_some_and(|end| end <= avail)
}

/// Refuse a draw whose attribute would be fetched out of range, naming it.
fn refuse_fetch(app: usize, pa: &GlesAttrib, count: u32, extent: u64, avail: u64) -> (GLenum, &'static str) {
    if log_enabled() {
        glog!(
            "yakogl: attribute {} would be fetched out of range: {} components, {} vertices at stride {} \
             and {} bytes each, from {} bytes; refusing the draw",
            app,
            pa.components,
            count,
            pa.stride,
            extent,
            avail
        );
    }
    (GL_INVALID_OPERATION, "glDraw*")
}

/// The vertex inputs a draw fetches, one per attribute location.
/// They depend on the linked vertex shader alone: the link works them out
/// and keeps them with the program (`GlProgram::vertex_inputs`), and a draw
/// reads them there.
///
/// **A matrix attribute is one input per column** (ES 2.0 2.7: a matN takes
/// N consecutive locations, column k at location + k), and on the GC7000
/// each column is its own vertex element, read into register vi_reg + k --
/// both compilers read it there (matattr4.vert: etna_shc and ours read
/// t1..t4). The shader's record lists the matrix once, and not the same way
/// twice: etna_shc (the offline table) as rows x columns
/// components, 16 for a mat4, and ours as one column's, 4. Taken as it
/// stood, the 16 went into the element's byte extent and into a per-vertex
/// staging stride of 64 bytes over a copy the backend sized at 16, so the
/// GPU fetched past the end of it -- and gl_test 63 run on an etna_shc
/// program left the GPU drawing garbage for every later client until the
/// module was reloaded (imx8mp-board, 2026-09-23). The other columns were
/// never fetched either, so 63 drew the wrong picture on every back end.
///
/// The column count and height come from the GL type, never from
/// `components`, so both conventions give the same elements. The V3D build
/// takes the same split: its reflection (the online compiler's) lists a
/// matrix once, and its program fetches one attribute record per column
/// (`chain::attribute_locations`). Vivante and V3D only:
/// the PowerVR's `vi_reg` counts dwords rather than registers, and its table
/// carries no matrix attribute to measure a convention against.
fn vertex_inputs(sh: &ShcShader) -> ([GlVertexInput; MAX_DRAW_ATTRIBS], usize) {
    let mut out = [GlVertexInput::ZERO; MAX_DRAW_ATTRIBS];
    let mut n = 0usize;
    let rows = &sh.attribs[..(sh.num_attribs as usize).min(sh.attribs.len())];
    for whole in rows {
        /* A record that already lists the columns as rows of one name (the
         * PowerVR front end splits a matrix so pco_shc never sees one) is
         * taken as it is. */
        let split = rows.iter().filter(|r| r.name == whole.name).count() > 1;
        /* (columns, rows) of a matCxR (ES 3.00's non-square ones too): C
         * locations of R components each; (1, 1) for anything else */
        let (columns, rows): (u8, u8) = if cfg!(not(feature = "gpu-powervr")) && !split {
            let (c, r) = super::program::gl_type_shape(whole.gl_type);
            if c > 1 {
                (c as u8, r as u8)
            } else {
                (1, 1)
            }
        } else {
            (1, 1)
        };
        for k in 0..columns {
            if n == MAX_DRAW_ATTRIBS {
                return (out, n);
            }
            let mut col =
                GlVertexInput { location: whole.location, components: whole.components, vi_reg: whole.vi_reg };
            if columns > 1 {
                col.location = whole.location.saturating_add(k);
                col.vi_reg = whole.vi_reg.saturating_add(k);
                col.components = rows;
            }
            out[n] = col;
            n += 1;
        }
    }
    (out, n)
}

/// Keep the vertex inputs of `p`'s vertex shader with the program, where
/// every draw reads them: the last step of a link that succeeds.
pub(super) fn keep_vertex_inputs(p: &mut GlProgram) {
    let (inputs, n) = vertex_inputs(&p.rvs);
    p.vertex_inputs = inputs;
    p.num_vertex_inputs = n as u8;
}

/// Keep with the linked program what of the sampler work its draws need: the
/// draw leaves out the rest. Both follow from the two stages' uniform tables
/// alone, so only a link changes them.
pub(super) fn keep_sampler_facts(p: &mut GlProgram) {
    let stages = [&p.rvs, &p.rfs];
    p.has_samplers = stages.iter().any(|sh| sh.sampler_bindings().next().is_some());
    /* the rows [`fill_stage_layer_uniforms`] fills a layer count for */
    p.has_layered_samplers = stages.iter().any(|sh| {
        sh.uniform_table().iter().any(|su| {
            su.dword_off == SHC_UNIFORM_NO_BLOCK
                && (su.binding as usize) < CAP_SAMPLERS
                && matches!(
                    binding_type(su.gl_type),
                    GL_SAMPLER_3D_T | GL_SAMPLER_2D_ARRAY_T | GL_SAMPLER_2D_ARRAY_SHADOW_T
                )
        })
    });
}

/// The staging of one draw's attributes (split out of [`DrawState`] so that
/// build_common can hold it next to the draw being built).
struct AttribStaging<'a> {
    scratch: &'a mut [Staging; MAX_VERTEX_ATTRIBS],
    kick: &'a mut [u32; MAX_VERTEX_ATTRIBS],
    dup: &'a mut [Staging; MAX_DRAW_ATTRIBS],
    dup_kick: &'a mut [u32; MAX_DRAW_ATTRIBS],
}

/* --------------------------------------------------------------------------- */
/* the kick a draw's stamps name */

/* `StampAt::Uniforms` keeps a program slot in 16 bits */
const _: () = assert!(
    MAX_PROGRAMS <= 1 << 16,
    "YAKOGL_MAX_PROGRAMS is past 65536: a draw's stamp keeps the program slot in 16 bits"
);

/// Where a stamp a draw took while it was being built lives
/// ([`draw_stamp`]): what it rendered into or read, and the staging blocks
/// it read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StampAt {
    /// The render-into stamp of texture `ti` in share group `group`
    /// (`framebuffer::texture_target_use`).
    Target {
        group: u8,
        ti: u16,
    },
    /// The render-into stamp of renderbuffer `ri` in share group `group`
    /// (`framebuffer::set_rb_target_use`).
    RbTarget {
        group: u8,
        ri: u16,
    },
    /// `GlTexture::last_use` of texture slot `ti` of share group `group`.
    Texture {
        group: u8,
        ti: u16,
    },
    /// `GlBuffer::last_use` of buffer `bi` of share group `group`.
    Buffer {
        group: u8,
        bi: u16,
    },
    /// [`staging_reserve`]'s stamps, in `DrawState`: the index scratch, an
    /// attribute index's scratch, an input's second scratch, and the
    /// uniform block of program slot `prog` of share group `group`.
    IndexStaging,
    AttribStaging(u8),
    DupStaging(u8),
    Uniforms {
        group: u8,
        prog: u16,
    },
}

/// Distinct stamps one draw (and the pending clear it emits first) can
/// take: its targets, the textures of every unit of both stages, the vertex
/// and index buffers, every staging block, and the uniform buffers a stage
/// reads in place (one buffer per binding point at most,
/// `program::bind_uniform_blocks`).
const DRAW_STAMPS_CAP: usize = (CAP_COLOR_ATTACHMENTS + 1)
    + 2 * CAP_SAMPLERS
    + (MAX_DRAW_ATTRIBS + 1)
    + (MAX_VERTEX_ATTRIBS + MAX_DRAW_ATTRIBS + 2)
    + context::MAX_UNIFORM_BUFFER_BINDINGS;

/// The stamps the draw being built took ([`draw_stamp`]), so they can be
/// moved to the kick that holds the draw once the backend has recorded it
/// ([`restamp_draw`]). `depth` counts open [`DrawStampScope`]s: a pending
/// clear a draw emits first keeps the draw's own stamps.
struct DrawStamps {
    depth: u8,
    n: usize,
    /// A stamp did not fit (never, while the cap counts right): see
    /// [`restamp_draw`].
    lost: bool,
    at: [StampAt; DRAW_STAMPS_CAP],
}

static DRAW_STAMPS: Global<DrawStamps> =
    Global::new(DrawStamps { depth: 0, n: 0, lost: false, at: [StampAt::IndexStaging; DRAW_STAMPS_CAP] });

fn draw_stamps() -> &'static mut DrawStamps {
    // SAFETY: single-threaded by contract; callers hold no other reference.
    unsafe { DRAW_STAMPS.get() }
}

/// The value a draw being built stamps what it renders into or reads with:
/// `backend::kick_id()`, the kick being recorded. That is the kick holding
/// the draw only if the backend does not end the open frame for it: a draw
/// into another target (or one the open frame has no room for) makes the
/// backend submit that frame first, and the draw lands in the next kick.
/// So the place is noted, inside a [`DrawStampScope`], and the stamp moves
/// to the kick the backend actually put the draw in when it returns
/// ([`restamp_draw`]). Outside a scope (a target query, a completeness
/// check) the stamp is only taken.
pub(crate) fn draw_stamp(at: StampAt) -> u32 {
    let s = draw_stamps();
    if s.depth != 0 && !s.at[..s.n].contains(&at) {
        match s.at.get_mut(s.n) {
            Some(slot) => {
                *slot = at;
                s.n += 1;
            }
            None => s.lost = true,
        }
    }
    backend::kick_id()
}

/// The stamp an object keeps when a draw stamps it with `new`: `new`, unless
/// its stamp `old` names the frame the back end has parked
/// ([`hooks::kick_parked`]). A stamp is one number, the newest reader, and
/// a parked frame is a reader that has not run while later kicks complete:
/// its number stays, pending until that frame's kick is done, and the back
/// end makes it cover the frame being recorded too when the parked one is
/// submitted first (docs/notes/egl-open-frame-across-make-current.md,
/// "Stamps that are not overwritten").
pub(crate) fn stamp_over(old: u32, new: u32) -> u32 {
    if old != new && super::hooks::kick_parked(old) {
        old
    } else {
        new
    }
}

/// A draw entry point (or a pending clear's emission) from its start to
/// its end: the stamps taken meanwhile are the ones [`restamp_draw`] moves.
/// Nested scopes share the outer one's stamps.
struct DrawStampScope;

impl DrawStampScope {
    fn open() -> Self {
        let s = draw_stamps();
        if s.depth == 0 {
            s.n = 0;
            s.lost = false;
        }
        s.depth = s.depth.saturating_add(1);
        DrawStampScope
    }
}

impl Drop for DrawStampScope {
    fn drop(&mut self) {
        let s = draw_stamps();
        s.depth = s.depth.saturating_sub(1);
        if s.depth == 0 {
            s.n = 0;
            s.lost = false;
        }
    }
}

/// `DrawState`'s staging stamps, for [`restamp_draw`]; a pending clear
/// stages nothing and passes none.
struct StagingKicks<'a> {
    index: &'a mut u32,
    attrib: &'a mut [u32; MAX_VERTEX_ATTRIBS],
    dup: &'a mut [u32; MAX_DRAW_ATTRIBS],
    pg: &'a mut [[ProgGpu; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
}

/// The backend recorded a draw: every stamp the draw took ([`draw_stamp`])
/// now names `backend::kick_id()`, the kick holding it. After a successful
/// draw that is the open frame the draw is in (or its last part is: the
/// parts before it are in earlier kicks, which complete first); the
/// backend contract says so (`YakoglBackend::kick_id`). Without this move
/// a draw that ended the open frame left stamps naming the kick just
/// submitted: glmark2 shadow's depth pass, after the window clear, was
/// stamped with the clear's kick, which had completed by the time the
/// ground sampled the depth texture, so `texture::resolve_depth` neither
/// submitted nor waited and the PowerVR answered -EBUSY (pvr-depth-resolve,
/// tests/depth_resolve_pvr.rs). Staging stamps without `kicks` are left for
/// the enclosing draw's own call.
fn restamp_draw(kicks: Option<&mut StagingKicks<'_>>) {
    let k = backend::kick_id();
    let s = draw_stamps();
    let mut kicks = kicks;
    for &at in &s.at[..s.n] {
        match (at, kicks.as_deref_mut()) {
            (StampAt::Target { group, ti }, _) => framebuffer::set_target_use(group as usize, ti as usize, k),
            (StampAt::RbTarget { group, ri }, _) => framebuffer::set_rb_target_use(group as usize, ri as usize, k),
            (StampAt::Texture { group, ti }, _) => {
                if let Some(t) = context::objects(group).textures.get_mut(ti as usize) {
                    t.last_use = stamp_over(t.last_use, k);
                }
            }
            (StampAt::Buffer { group, bi }, _) => {
                if let Some(b) = buffer_table::record(group, GLuint::from(bi)) {
                    b.last_use = stamp_over(b.last_use, k);
                }
            }
            (StampAt::IndexStaging, Some(sk)) => *sk.index = k,
            (StampAt::AttribStaging(i), Some(sk)) => sk.attrib[i as usize] = k,
            (StampAt::DupStaging(i), Some(sk)) => sk.dup[i as usize] = k,
            (StampAt::Uniforms { group, prog }, Some(sk)) => sk.pg[group as usize][prog as usize].uniforms_kick = k,
            (_, None) => {}
        }
    }
    if s.lost {
        /* a stamp that could not be noted may name a kick before the one
         * holding the draw: wait for the draw itself instead */
        glog_once!("yakogl: a draw took more stamps than the journal holds; waiting for its kick");
        if backend::flush() == 0 {
            let _ = backend::finish();
        }
    }
}

/// Is texture slot `ti` attached (any point, level or face) to the
/// framebuffer a draw of `c` renders into? The default surface holds no
/// texture. Attachments name a texture by its slot, as the render-into
/// stamp does (`framebuffer::texture_target_use`).
#[cfg(feature = "gpu-powervr")]
fn draw_target_holds(c: &GlContext, ti: usize) -> bool {
    if c.bound_framebuffer == 0 {
        return false;
    }
    c.framebuffer_ref(c.bound_framebuffer).is_some_and(|fb| {
        [&fb.color, &fb.depth, &fb.stencil]
            .into_iter()
            .chain(fb.color_n.iter())
            .any(|a| a.type_ == GL_TEXTURE && a.name as usize == ti)
    })
}

/// Does draw `d` clear its whole depth plane before it draws (the
/// background clear, not a scissored or masked quad: `ds_retention`'s
/// `draw_clears`)? The plane then holds the clear value whatever it held.
fn whole_depth_clear(d: &GlesDraw) -> bool {
    d.do_clear_depth && !d.clear_quad
}

/// Log lines [`submit_draw`] spends on draws the backend refused.
const DRAW_FAIL_LOGS: u32 = 8;

/// Hand a finished draw to the backend. A negative result (the backend
/// could not record it: no room in its arenas, a vertex count beyond its
/// 16-bit index path, ...) means the draw is lost: GL_OUT_OF_MEMORY, the
/// only error GL allows for an implementation limit hit at draw time, and a
/// log line while the budget lasts -- a draw that disappears without a word
/// leaves a hole in the frame nobody can explain. One value is different:
/// `-ENOTSUP` says the GL state is legal but the backend cannot render it
/// yet (a backend gap the backend's own log names). That draw is lost too,
/// but it is reported as GL_INVALID_OPERATION: dEQP treats GL_OUT_OF_MEMORY
/// as a fatal resource error and ends the whole run, while any other error
/// fails only that case (`backend::draw` documents the contract).
///
/// A draw the backend recorded moves the stamps it took to the kick that
/// holds it ([`restamp_draw`]); a lost one leaves them. Depth texels it
/// carried are in the backend's plane now, and so is a whole depth clear
/// (which replaces what the texels held): neither sends the texels again
/// (`texture::depth_seeded`). A lost draw sends them with the next one.
/// Returns whether the draw is recorded.
fn submit_draw(
    c: &mut GlContext,
    reported: &mut u32,
    d: &GlesDraw,
    what: &'static str,
    kicks: Option<&mut StagingKicks<'_>>,
) -> bool {
    let rc = backend::draw(d);
    if rc >= 0 {
        if !d.depth_texels.is_null() || (d.depth_id != 0 && whole_depth_clear(d)) {
            super::texture::depth_seeded(c);
        }
        restamp_draw(kicks);
    } else {
        if *reported < DRAW_FAIL_LOGS && log_enabled() {
            *reported += 1;
            glog!("yakogl: {} was not recorded ({}); the frame is missing it", what, rc);
        }
        let err = if rc == -crate::util::ENOTSUP { GL_INVALID_OPERATION } else { GL_OUT_OF_MEMORY };
        c.set_error(err, what);
    }
    rc >= 0
}

/// A texture's own sampling fields as a draw hands them to the backend
/// (`GlesTextureBind::linear_filter`, `min_linear`, `mip_filter`,
/// `mip_levels`): one function for the draw and for the upload hook
/// (`texture_bind_2d`), so both compute them the same way. The values can
/// still differ between an upload and a later draw (glTexParameteri writes
/// no texels), so a backend never keys on them.
pub(crate) fn sampling_fields(t: &GlTexture) -> (u8, u8, u8, u8) {
    let linear_filter = (t.mag_filter == GL_LINEAR) as u8;
    let min_linear = matches!(t.min_filter, GL_LINEAR | GL_LINEAR_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_LINEAR) as u8;
    /* Only the levels the application filled, and only as far as its
     * GL_TEXTURE_MAX_LEVEL: a sampler allowed past either reads memory
     * nobody wrote (Qt declares a light probe's full chain and prefilters
     * six of its ten levels). */
    let mut lv = t.levels as u32;
    /* glTexStorage* defines every level it names (ES 3.0.6 3.8.4, texels
     * undefined until written), and its layout leaves `levels_written` at 1:
     * with GL_TEXTURE_BASE_LEVEL above 0 the bind keeps them all, or it
     * found one level and the backend sized and sampled level 0 (dEQP-GLES3
     * texture_functions.texturesize on the PowerVR). At base level 0 the
     * clamp stays (Qt's light probe). */
    let mut written = t.levels_written as u32;
    if t.immutable && t.base_level > 0 && written != 0 {
        written = written.max(u32::from(t.immutable_levels));
    }
    if written != 0 && lv > written {
        lv = written;
    }
    if lv > t.max_level as u32 + 1 {
        lv = t.max_level as u32 + 1;
    }
    let mip_levels = lv.max(1) as u8;
    /* a mipmap filter needs the chain; without one the texture is
     * incomplete in GL terms and is sampled from level 0 here */
    let mip_filter = if t.levels > 1 && matches!(t.min_filter, GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR) {
        2
    } else if t.levels > 1 && matches!(t.min_filter, GL_NEAREST_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_NEAREST) {
        1
    } else {
        0
    };
    (linear_filter, min_linear, mip_filter, mip_levels)
}

/// The binding a draw would give a plain 2D texture (one layer, no 3D grid)
/// sampled through a sampler2D, without the draw's side effects (its kick
/// id, the incomplete warning): what the upload hook passes
/// (`backend::texture_uploaded`). The fields a draw also sets from the
/// program (`unit`) are 0.
/// The GL base format of `t` has no alpha channel (`GlesTextureBind::no_alpha`).
/// The integer base formats count too (ES 3.0.6 3.8.15, table 3.24: alpha 1
/// for every base format without A; docs/notes/gc-128bit-swizzle.md).
/// `t.format` is the base format the upload named, so the packed floats
/// (GL_RGB) and RGB10_A2 (GL_RGBA) already come out right.
pub(crate) fn texture_has_no_alpha(t: &GlTexture) -> bool {
    t.bgra
        || matches!(
            t.format,
            GL_RGB
                | GL_LUMINANCE
                | GL_RED
                | GL_RG
                | GL_RGB_INTEGER
                | GL_RG_INTEGER
                | GL_RED_INTEGER
                | GL_ETC1_RGB8_OES
                | GL_COMPRESSED_RGB8_ETC2
                | GL_COMPRESSED_SRGB8_ETC2
                | GL_DEPTH_COMPONENT
        )
}

/// [`GlesTextureBind::depth_luminance`]: a depth texture on the surface that
/// claims GL_OES_depth_texture, which samples it as luminance, (d, d, d, 1)
/// ("depth value is returned as (d, d, d, 1.0) by GLSL texture* calls";
/// GL_OES_packed_depth_stencil: a depth-stencil texture samples "as if the
/// base internal format was DEPTH").
pub(crate) fn texture_depth_luminance(t: &GlTexture) -> bool {
    super::state::DEPTH_TEXTURE_EXTENSIONS && matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
}

/// [`GlesTextureBind::compare_op`]: the compare function less GL_NEVER
/// (bit 0 less, bit 1 equal, bit 2 greater) when the compare mode is
/// GL_COMPARE_REF_TO_TEXTURE. With GL_NONE, bit 4 alone: no compare, the
/// look-up returns the depth itself ("If the value of TEXTURE_COMPARE_MODE
/// is NONE, then r = Dt", ES 3.0.6 3.8.15.1; GLSL ES 3.00 rev 6 8.8 calls a
/// shadow call with comparisons off undefined, which this satisfies too).
/// Bit 3: the texture is a fixed-point depth (DEPTH_COMPONENT16/24,
/// DEPTH24_STENCIL8): "If the texture's internal format indicates a
/// fixed-point depth texture, then Dt and Dref are clamped to the range
/// [0, 1]; otherwise no clamping is performed" (3.8.15.1).
fn compare_op(mode: GLenum, func: GLenum, t: &GlTexture) -> u8 {
    let op = if mode == GL_COMPARE_REF_TO_TEXTURE && (GL_NEVER..=GL_ALWAYS).contains(&func) {
        (func - GL_NEVER) as u8
    } else {
        16
    };
    op | if texture_fixed_depth(t) { 8 } else { 0 }
}

/// Is `t` a fixed-point depth texture (DEPTH_COMPONENT16/24,
/// DEPTH24_STENCIL8, or an unsized depth of UNSIGNED_SHORT / UNSIGNED_INT),
/// whose shadow look-ups clamp Dref to [0, 1] (ES 3.0.6 3.8.15.1)? Not a
/// float one (DEPTH_COMPONENT32F, DEPTH32F_STENCIL8). [`compare_op`]'s bit
/// 3, and the V3D's `LodKey::fixed_depth` ([`stage_lod_key`]).
fn texture_fixed_depth(t: &GlTexture) -> bool {
    matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
        && !matches!(t.type_, GL_FLOAT | GL_FLOAT_32_UNSIGNED_INT_24_8_REV)
}

/// [`GlesTextureBind::base_level`] of texture `t`: the effective
/// GL_TEXTURE_BASE_LEVEL (Mesa st's first_level). An immutable texture
/// clamps it to its last level; a mutable one uses it when the texture has
/// an image at that level and it is at most 15, else 0 (that texture is
/// incomplete: [`incomplete_reason`], which starts at the same base level).
///
/// Never a level the store does not hold ([`super::texture::level_held`]):
/// a back end reads and describes the storage up to this level. Where GL's
/// chain has images the store dropped (one level of an external or NPOT
/// image, after glGenerateMipmap or glTexImage2D of a higher level), it is
/// 0 and the look-up reads the level that is there.
pub(crate) fn bind_base_level(t: &GlTexture) -> u8 {
    let base = t.base_level.max(0);
    let v = if t.immutable && t.immutable_levels > 0 {
        base.min(t.immutable_levels as i32 - 1)
    } else if base <= 15 && (t.level_defined >> base) & 1 != 0 {
        base
    } else {
        0
    };
    if super::texture::level_held(t, v as u32) {
        v.min(u8::MAX as i32) as u8
    } else {
        0
    }
}

#[doc(hidden)]
pub fn texture_bind_2d(t: &GlTexture) -> GlesTextureBind {
    let (linear_filter, min_linear, mip_filter, mip_levels) = sampling_fields(t);
    GlesTextureBind {
        format: t.texfmt,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: t.mem.gpu,
        content_gen: t.content_gen,
        target_kick: 0,
        cpu: t.mem.cpu as *const core::ffi::c_void,
        width: t.width,
        height: t.height,
        stride_texels: t.level_pitch(t.width),
        bytes: t.level_pitch(t.width).saturating_mul(t.height).saturating_mul(gles_texfmt_bytes(t.texfmt)),
        linear_filter,
        min_linear,
        mip_filter,
        mip_levels,
        wrap_s: map_wrap(t.wrap_s),
        wrap_t: map_wrap(t.wrap_t),
        wrap_r: map_wrap(t.wrap_r),
        /* B,G,R,A: an XRGB8888 image, or a texture a draw rendered into */
        bgra: (t.bgra || t.pe_order) as u8,
        incomplete: incomplete_reason(t, t.compare_mode).is_some() as u8,
        no_alpha: texture_has_no_alpha(t) as u8,
        depth_luminance: texture_depth_luminance(t) as u8,
        swizzle: bind_swizzle(t),
        base_level: bind_base_level(t),
        owned: super::texture::owned_kind(t),
        ..GlesTextureBind::ZERO
    }
}

/// [`GlesTextureBind::swizzle`] of texture `t`: GL_TEXTURE_SWIZZLE_R .. _A
/// as the backend contract's [`GlesSwizzle`], each component "itself"
/// (GLES_SWIZZLE_SAME) where it reads its own channel, so the identity --
/// every texture under `report-es2`, where glTexParameter refuses the
/// parameter -- is all zero, as a zeroed bind is.
pub(crate) fn bind_swizzle(t: &GlTexture) -> [u8; 4] {
    const OWN: [GLenum; 4] = [GL_RED, GL_GREEN, GL_BLUE, GL_ALPHA];
    core::array::from_fn(|k| match u32::from(t.swizzle[k]) {
        s if s == OWN[k] => GLES_SWIZZLE_SAME,
        GL_RED => GLES_SWIZZLE_RED,
        GL_GREEN => GLES_SWIZZLE_GREEN,
        GL_BLUE => GLES_SWIZZLE_BLUE,
        GL_ALPHA => GLES_SWIZZLE_ALPHA,
        GL_ZERO => GLES_SWIZZLE_ZERO,
        GL_ONE => GLES_SWIZZLE_ONE,
        _ => GLES_SWIZZLE_SAME, /* not a value glTexParameter stores */
    })
}

/// Instances of the draw being built (draw_instanced sets it around one
/// glDrawArrays/glDrawElements): > 1 makes divisor-1 arrays per-instance
/// streams and the index list instanced.
static DRAW_INSTANCES: AtomicI32 = AtomicI32::new(1);

/// The instance the draw being built is, when draw_instanced draws an
/// instanced draw instance by instance (`GlesDraw::instance_id`); 0 otherwise.
static DRAW_INSTANCE_ID: AtomicU32 = AtomicU32::new(0);

/// A blend variant could not be uploaded (logged once).
static VARIANT_OOM_LOGGED: AtomicBool = AtomicBool::new(false);
/// A blend variant was refused for want of compiler room (logged once).
static VARIANT_NO_ROOM_LOGGED: AtomicBool = AtomicBool::new(false);

/// What a back end's variant or link call wrote into `log`, for a message.
fn log_text(log: &[core::ffi::c_char]) -> &str {
    let n = log.iter().position(|&c| c == 0).unwrap_or(log.len());
    // SAFETY: `log` is `n` initialised bytes before its NUL.
    let b = unsafe { core::slice::from_raw_parts(log.as_ptr().cast::<u8>(), n) };
    core::str::from_utf8(b).unwrap_or("(a log that is not UTF-8)")
}

/// Log lines left for attribute ranges that leave their buffer.
static ATTRIB_RANGE_LOGS: AtomicI32 = AtomicI32::new(8);

/// A client pointer below this is taken for a byte offset meant for a buffer
/// that is not bound, and is refused rather than read (page 0 is unmapped on
/// the Linux harness and holds no application data on the boards). It is
/// what a vertex array reads after glDeleteBuffers reset its binding to zero
/// (ES 2.0.25 2.9): the pointer is still the old offset.
const CLIENT_POINTER_FLOOR: usize = 4096;

/// Log lines left for an enabled client array whose pointer is below
/// [`CLIENT_POINTER_FLOOR`].
static CLIENT_ARRAY_LOGS: AtomicI32 = AtomicI32::new(3);

/// The instance the draw being built is ([`DRAW_INSTANCE_ID`]): the first
/// instance a transform-feedback capture of this draw evaluates.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
pub(super) fn draw_instance_id() -> u32 {
    DRAW_INSTANCE_ID.load(Ordering::Relaxed)
}

/// [`DRAW_INSTANCES`] as the count the draw carries (at least one).
fn draw_instances() -> u32 {
    let n = DRAW_INSTANCES.load(Ordering::Relaxed);
    if n > 1 {
        n as u32
    } else {
        1
    }
}

/// Debug: log the first vertices of every in-place attribute stream at draw
/// time (the backend's PVR_BACKEND_OPT_DEBUG dumps the converted ones).
#[no_mangle]
pub static mut gl_debug_attrib_dump: i32 = 0;

#[no_mangle]
pub unsafe extern "C" fn gl_debug_set_attrib_dump(on: i32) {
    gl_debug_attrib_dump = on;
}

fn attrib_dump_enabled() -> bool {
    // SAFETY: single-threaded by contract; a plain read of an int.
    unsafe { gl_debug_attrib_dump != 0 }
}

/// Debug: the cube-map atlas dump ([`dump_cube_atlas`]): a `cube-bind` line
/// for every draw that samples a cube map, and the per-face means. Off by
/// default: it is a bring-up probe, and on a serial console one line per
/// draw was what a dEQP texture row printed most (the NanoPC-T6's
/// `texture.size.cube` rows, docs/notes/mali-t6-runner.md).
#[no_mangle]
pub static mut gl_debug_cube_dump: i32 = 0;

#[no_mangle]
pub unsafe extern "C" fn gl_debug_set_cube_dump(on: i32) {
    gl_debug_cube_dump = on;
}

fn cube_dump_enabled() -> bool {
    // SAFETY: single-threaded by contract; a plain read of an int.
    unsafe { gl_debug_cube_dump != 0 }
}

extern "C" {
    /// The C library's snprintf: the C printed this dump's floats with `%g`,
    /// which core::fmt has no equivalent of (the PowerVR backend's own
    /// attribute dump uses it the same way).
    fn snprintf(buf: *mut core::ffi::c_char, size: usize, fmt: *const core::ffi::c_char, ...) -> core::ffi::c_int;
}

/// gl_debug_attrib_dump: one vertex of an attribute stream fetched in place,
/// in the C's format ("  attrib vi0 (in place) v0: -1 -1 0 1").
fn dump_in_place_vertex(vi_reg: u8, v: u32, comps: &[f32]) {
    let mut line = [0 as core::ffi::c_char; 96];
    // SAFETY: snprintf writes at most `size` bytes into `line`; the varargs
    // match the format (two unsigned ints).
    let mut n =
        unsafe { snprintf(line.as_mut_ptr(), line.len(), c"  attrib vi%u (in place) v%u:".as_ptr(), vi_reg as u32, v) };
    for x in comps.iter().chain(core::iter::repeat(&0.0)).take(4) {
        if n < 0 || n as usize >= line.len() {
            break;
        }
        // SAFETY: the write stays inside `line` (n < len); `%g` takes the
        // double passed.
        n +=
            unsafe { snprintf(line.as_mut_ptr().add(n as usize), line.len() - n as usize, c" %g".as_ptr(), *x as f64) };
    }
    // SAFETY: snprintf always NUL-terminates inside `line`.
    osal::log_str(unsafe { core::ffi::CStr::from_ptr(line.as_ptr()) });
}

/// `g_osal->log` is set (the C code guards its debug loops with it).
fn log_enabled() -> bool {
    osal::ops().is_some_and(|o| o.log.is_some())
}

/// `if (g_osal->cache_flush) g_osal->cache_flush(cpu, n)`. Unlike
/// `osal::cache_flush` there is no null / n == 0 shortcut: the OSAL call
/// stream stays the one of the C code.
///
/// # Safety
/// `cpu..cpu+n` must be inside a live CPU mapping.
unsafe fn flush_cache(cpu: *mut c_void, n: usize) {
    if let Some(f) = osal::ops().and_then(|o| o.cache_flush) {
        f(cpu, n);
    }
}

/// `if (g_osal->cache_invd) g_osal->cache_invd(cpu, n)`; see [`flush_cache`].
///
/// # Safety
/// As [`flush_cache`].
unsafe fn invd_cache(cpu: *mut c_void, n: usize) {
    if let Some(f) = osal::ops().and_then(|o| o.cache_invd) {
        f(cpu, n);
    }
}

/// The raw bytes of a slice of plain dwords (f32 / u32).
fn dword_bytes<T: Copy>(s: &[T]) -> &[u8] {
    // SAFETY: only used with f32/u32 (no padding, every byte initialised);
    // the length covers exactly the slice.
    unsafe { core::slice::from_raw_parts(s.as_ptr() as *const u8, core::mem::size_of_val(s)) }
}

/// Draws whose uniform arrays the GL core copied into the program's GPU
/// buffer (`build_common`), for the host tests: none on a back end that
/// reads the host arrays ([`backend::uniforms_host_only`]), but for a
/// variant whose block is larger than the program's array.
#[cfg(feature = "host-test")]
static UNIFORM_UPLOADS: AtomicU32 = AtomicU32::new(0);

/// [`UNIFORM_UPLOADS`].
#[cfg(feature = "host-test")]
pub fn uniform_uploads() -> u32 {
    UNIFORM_UPLOADS.load(Ordering::Relaxed)
}

/// Upload host bytes into a GPU allocation, flushing so the GPU sees them.
/// (The C file's put_scratch() is this with off = 0.)
fn put(mem: &mut OsalGpuMem, off: usize, src: &[u8]) -> i32 {
    if !mem.cpu.is_null() {
        // SAFETY: the callers keep off + src.len() inside the allocation
        // `mem` describes (exactly as far as the C code did); a host slice
        // and a GPU mapping never overlap.
        unsafe {
            let dst = (mem.cpu as *mut u8).add(off);
            core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
            flush_cache(dst as *mut c_void, src.len());
        }
        return 0;
    }
    match osal::ops().and_then(|o| o.gpu_write) {
        // SAFETY: `mem` is a live allocation, `src` a valid slice.
        Some(f) => unsafe { f(mem, off, src.as_ptr() as *const c_void, src.len()) },
        None => -1,
    }
}

/// Grow-only scratch: (re)allocate when too small; the bump allocator cannot
/// free, so the old block is simply left behind.
fn scratch_reserve(m: &mut OsalGpuMem, need: usize) -> i32 {
    if !m.impl_.is_null() && m.size >= need {
        return 0;
    }
    if !m.impl_.is_null() {
        osal::gpu_free(m);
    }
    *m = OsalGpuMem::ZERO;
    osal::gpu_alloc(backend::heap_base(GLES_HEAP_DATA), need, OSAL_MEM_DATA, m)
}

/// [`scratch_reserve`] for per-draw staging. With a CPU view the backend
/// keeps a per-draw copy of what the core staged (`GlesAttrib::cpu`,
/// `index_cpu`, `*_uniform_cpu`), so one reusable block is enough. Without
/// one the kick reads the block itself: a block a pending kick still reads
/// is released (the OSAL defers the free until that kick is done) and the
/// draw stages into fresh memory. `kick` stamps the block with the frame
/// that reads it; `at` is where that stamp lives ([`draw_stamp`]).
fn staging_reserve(m: &mut OsalGpuMem, kick: &mut u32, at: StampAt, need: usize) -> i32 {
    if !m.impl_.is_null() && m.cpu.is_null() && backend::kick_pending(*kick) {
        osal::gpu_free(m);
        *m = OsalGpuMem::ZERO;
    }
    let rc = scratch_reserve(m, need);
    if rc == 0 {
        *kick = draw_stamp(at);
    }
    rc
}

/// One reusable block a draw's arrays or indices are staged in. Valid when
/// all-zero (no block).
struct Staging {
    mem: OsalGpuMem,
    /// `mem.cpu` is a block of `util::malloc`, cached memory of `mem.size`
    /// bytes with no device address (`mem.gpu` 0), not an OSAL allocation.
    on_heap: bool,
}

impl Staging {
    #[cfg(any(test, feature = "testutil"))]
    const ZERO: Staging = Staging { mem: OsalGpuMem::ZERO, on_heap: false };

    /// Room for `need` bytes. A back end that copies the staged bytes itself
    /// and never lets the GPU read them ([`backend::staged_on_heap`]) gets a
    /// grow-only heap block: its copy then reads cached memory, not the GPU
    /// memory the boards map uncached. No kick reads such a block, so it
    /// takes no stamp. Any other back end, and a draw the heap has no room
    /// for, gets GPU memory ([`staging_reserve`]), which every back end can
    /// read either way; that block then serves every later draw it is large
    /// enough for, so a full heap does not make draws of different sizes
    /// allocate again and again.
    fn reserve(&mut self, kick: &mut u32, at: StampAt, need: usize) -> i32 {
        let heap = backend::staged_on_heap();
        if heap && self.on_heap && self.mem.size >= need {
            return 0;
        }
        if self.on_heap {
            // SAFETY: `on_heap` says `mem.cpu` is a live block of util::malloc,
            // and nothing keeps its address past the draw that staged there.
            unsafe { util::free(self.mem.cpu) };
            *self = Staging { mem: OsalGpuMem::ZERO, on_heap: false };
        }
        let fits = !self.mem.impl_.is_null() && self.mem.size >= need;
        if heap && !fits {
            // SAFETY: malloc has no preconditions.
            let cpu = unsafe { util::malloc(need) };
            if !cpu.is_null() {
                if !self.mem.impl_.is_null() {
                    osal::gpu_free(&mut self.mem);
                }
                self.mem = OsalGpuMem { cpu, size: need, ..OsalGpuMem::ZERO };
                self.on_heap = true;
                return 0;
            }
        }
        staging_reserve(&mut self.mem, kick, at, need)
    }

    /// The first `n` bytes were written through the CPU view: make them
    /// visible to the GPU. Nothing to do for a heap block.
    ///
    /// # Safety
    /// The block has a CPU view of at least `n` bytes.
    unsafe fn flush(&self, n: usize) {
        if !self.on_heap {
            // SAFETY: the caller's contract.
            unsafe { flush_cache(self.mem.cpu, n) };
        }
    }

    /// [`put`] at the block's start.
    fn put(&mut self, src: &[u8]) -> i32 {
        if !self.on_heap {
            return put(&mut self.mem, 0, src);
        }
        if src.len() > self.mem.size {
            return -1;
        }
        // SAFETY: the heap block holds `mem.size` bytes, at least src.len(),
        // and is no part of the caller's slice.
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), self.mem.cpu as *mut u8, src.len()) };
        0
    }
}

/// One client-array component -> float bits (GL normalisation rules, ES 3.0
/// 2.1.6 / 2.9). An integer attribute (glVertexAttribIPointer) is widened to
/// a 32-bit integer whose bits travel in the float slot: the vertex fetch
/// moves dwords as-is and the shader reads them as an ivec/uvec. The value is
/// returned as its bit pattern so that such integers never pass through a
/// float register. `src` holds the component's bytes (1, 2 or 4 by `type_`).
/// The packed 2_10_10_10 types are not per-component: see [`attrib_row`].
/// Always inline: [`convert_components`] is this with a constant format.
#[inline(always)]
fn attrib_component(src: &[u8], type_: GLenum, normalized: GLboolean, integer: bool) -> u32 {
    let i16_at = |s: &[u8]| i16::from_ne_bytes([s[0], s[1]]);
    let u16_at = |s: &[u8]| u16::from_ne_bytes([s[0], s[1]]);
    let u32_at = |s: &[u8]| u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);

    if integer {
        return match type_ {
            GL_BYTE => (src[0] as i8) as i32 as u32,
            GL_UNSIGNED_BYTE => src[0] as u32,
            GL_SHORT => i16_at(src) as i32 as u32,
            GL_UNSIGNED_SHORT => u16_at(src) as u32,
            _ => u32_at(src),
        };
    }
    let normalized = normalized != 0;
    let f: f32 = match type_ {
        GL_BYTE => signed_component(src[0] as i8 as i32, 8, normalized),
        GL_UNSIGNED_BYTE => unsigned_component(src[0] as u32, 8, normalized),
        GL_SHORT => signed_component(i16_at(src) as i32, 16, normalized),
        GL_UNSIGNED_SHORT => unsigned_component(u16_at(src) as u32, 16, normalized),
        /* glVertexAttribPointer integers are converted to float (ES 3.0 2.9);
         * only glVertexAttribIPointer keeps them (the `integer` path above) */
        GL_INT => signed_component(u32_at(src) as i32, 32, normalized),
        GL_UNSIGNED_INT => unsigned_component(u32_at(src), 32, normalized),
        GL_FIXED => (u32_at(src) as i32) as f32 / 65536.0,
        GL_HALF_FLOAT => half_to_float(u16_at(src)),
        _ => return u32_at(src),
    };
    f.to_bits()
}

/// A signed `bits`-wide component as float: its value, or normalised by
/// max(c / (2^(bits-1) - 1), -1) (ES 3.0 2.1.6.1). Up to 16 bits both
/// operands are exact in f32 and the f32 quotient is the one the C computed;
/// 32-bit values are divided in f64 so that the extremes land on +-1.
fn signed_component(v: i32, bits: u32, normalized: bool) -> f32 {
    if !normalized {
        return v as f32;
    }
    let max = (1u64 << (bits - 1)) - 1;
    if bits <= 16 {
        (v as f32 / max as f32).max(-1.0)
    } else {
        (v as f64 / max as f64).max(-1.0) as f32
    }
}

/// An unsigned `bits`-wide component as float: its value, or c / (2^bits - 1)
/// (in f32 up to 16 bits, as [`signed_component`]).
fn unsigned_component(v: u32, bits: u32, normalized: bool) -> f32 {
    if !normalized {
        return v as f32;
    }
    let max = (1u64 << bits) - 1;
    if bits <= 16 {
        v as f32 / max as f32
    } else {
        (v as f64 / max as f64) as f32
    }
}

/// IEEE 754 binary16 -> binary32 (GL_HALF_FLOAT arrays, half texels).
pub(crate) fn half_to_float(h: u16) -> f32 {
    let sign = ((h >> 15) as u32) << 31;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x3ff) as u32;
    let bits = match (exp, mant) {
        (0, 0) => sign,
        (0, m) => {
            /* subnormal: renormalise */
            let mut m = m;
            let mut e = 1i32;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            let m = m & 0x3ff;
            sign | (((e + 127 - 15) as u32) << 23) | (m << 13)
        }
        (0x1f, m) => sign | 0x7f80_0000 | (m << 13), /* inf / NaN */
        (e, m) => sign | ((e + 127 - 15) << 23) | (m << 13),
    };
    f32::from_bits(bits)
}

/// The packed ES 3.0 types: one 32-bit word holding x, y, z (10 bits each)
/// and w (2 bits), converted per ES 3.0 2.1.6 as their own bit widths.
fn packed_row(word: u32, signed: bool, normalized: bool) -> [u32; 4] {
    let field = |shift: u32, bits: u32| -> f32 {
        let raw = (word >> shift) & ((1u32 << bits) - 1);
        if signed {
            /* sign-extend the field */
            let v = ((raw << (32 - bits)) as i32) >> (32 - bits);
            signed_component(v, bits, normalized)
        } else {
            unsigned_component(raw, bits, normalized)
        }
    };
    [field(0, 10), field(10, 10), field(20, 10), field(30, 2)].map(f32::to_bits)
}

fn is_packed_type(type_: GLenum) -> bool {
    matches!(type_, GL_INT_2_10_10_10_REV | GL_UNSIGNED_INT_2_10_10_10_REV)
}

fn attrib_type_size(type_: GLenum) -> u32 {
    match type_ {
        GL_BYTE | GL_UNSIGNED_BYTE => 1,
        GL_SHORT | GL_UNSIGNED_SHORT | GL_HALF_FLOAT => 2,
        _ => 4,
    }
}

/// The bytes one array element occupies (the default stride): `size`
/// components of the type, or the one word of a packed type.
/// The attribute array's source format, as the backend contract names it.
/// The source format of an array; `integer` (glVertexAttribIPointer) keeps
/// an 8/16-bit array an integer format, which only a backend whose fetch
/// widens it to a 32-bit integer claims.
fn map_attrib_format(type_: GLenum, integer: bool) -> GlesAttribFormat {
    match type_ {
        GL_BYTE if integer => GLES_ATTRIBF_IBYTE,
        GL_UNSIGNED_BYTE if integer => GLES_ATTRIBF_IUBYTE,
        GL_SHORT if integer => GLES_ATTRIBF_ISHORT,
        GL_UNSIGNED_SHORT if integer => GLES_ATTRIBF_IUSHORT,
        GL_BYTE => GLES_ATTRIBF_BYTE,
        GL_UNSIGNED_BYTE => GLES_ATTRIBF_UBYTE,
        GL_SHORT => GLES_ATTRIBF_SHORT,
        GL_UNSIGNED_SHORT => GLES_ATTRIBF_USHORT,
        GL_FIXED => GLES_ATTRIBF_FIXED,
        GL_HALF_FLOAT => GLES_ATTRIBF_HALF,
        _ => GLES_ATTRIBF_FLOAT32,
    }
}

/// Does the array's element have the layout the vertex fetch reads, whatever
/// its format? The packed types, and the 32-bit integers a
/// glVertexAttribPointer call converts to float (ES 3.0 2.9), are rewritten
/// by [`convert_attrib`]; fetched in place they would be read as float words.
/// So is an array whose components do not lie at multiples of their size,
/// where the fetch wants them there (`GLES_ATTRIBF_ALIGNED`).
fn attrib_in_place_layout(ga: &GlVertexAttrib) -> bool {
    let layout = match ga.type_ {
        GL_INT_2_10_10_10_REV | GL_UNSIGNED_INT_2_10_10_10_REV => false,
        GL_INT | GL_UNSIGNED_INT => ga.integer,
        _ => true,
    };
    layout
        && (backend::native_attrib_formats() & gles_attribf_bit(GLES_ATTRIBF_ALIGNED) == 0
            || (ga.offset as u64 | u64::from(attrib_stride(ga))).is_multiple_of(attrib_type_size(ga.type_).into()))
}

/// Can the backend fetch this array as it lies in the vertex buffer?
fn attrib_format_is_native(fmt: GlesAttribFormat) -> bool {
    fmt == GLES_ATTRIBF_FLOAT32 || backend::native_attrib_formats() & gles_attribf_bit(fmt) != 0
}

/// Does the draw fetch array `ga` (with a buffer bound) in place for a
/// vertex shader input of `input_components` components? Its element has
/// the layout the fetch reads, the backend's fetch reads its format, and it
/// is at least as wide as the input -- or narrower, on a backend whose fetch
/// fills the missing components with (0, 0, 0, 1) itself
/// ([`attrib_narrow_fetched`]). Then nothing of it is converted on the CPU,
/// so the draw needs no vertex range for it. build_common fetches such an
/// array in place, and draw_elements uses the same test to leave the element
/// buffer unread.
fn attrib_fetched_in_place(ga: &GlVertexAttrib, input_components: u8) -> bool {
    attrib_in_place_layout(ga)
        && attrib_format_is_native(map_attrib_format(ga.type_, ga.integer))
        && (ga.size as u32 >= u32::from(input_components) || attrib_narrow_fetched(ga))
}

/// How the fetch reads an array as it lies in its buffer.
#[derive(Clone, Copy)]
struct InPlace {
    components: u8,
    format: GlesAttribFormat,
    normalized: u8,
    stride: u32,
    /// The bytes it reads of an element, in the source format. Upstream
    /// 850c039 kept the float width here when it let the other formats
    /// through, which refuses the last element of a tightly packed byte or
    /// short array.
    elem: u64,
}

/// Array `ga` (with a buffer bound) for an input of `input` components as
/// the fetch reads it in place, None when it does not
/// ([`attrib_fetched_in_place`]). Only the input's components, so a wider
/// array never spills into the next input's registers; a narrower one
/// ([`attrib_narrow_fetched`]) names its own, and the fetch fills the rest
/// of the input with (0, 0, 0, 1). `build_common` and a repeated draw
/// (`draw_repeat.rs`) both ask this and [`InPlace::at`] of every array.
#[inline(always)]
fn attrib_in_place(ga: &GlVertexAttrib, input: u8) -> Option<InPlace> {
    let components = input.min(ga.size as u8);
    attrib_fetched_in_place(ga, input).then(|| InPlace {
        components,
        format: map_attrib_format(ga.type_, ga.integer),
        normalized: (ga.normalized != 0) as u8,
        stride: attrib_stride(ga),
        elem: u64::from(components) * u64::from(attrib_type_size(ga.type_)),
    })
}

impl InPlace {
    /// Where element `first` lies in the buffer, its array at byte `offset`.
    fn offset(&self, offset: usize, first: u32) -> Option<u64> {
        (offset as u64).checked_add(u64::from(first) * u64::from(self.stride))
    }

    /// The same, when the `count` elements from it on lie in the buffer's
    /// `size` bytes: the GPU fetches every one of them.
    #[inline(always)]
    fn at(&self, offset: usize, first: u32, count: u32, size: u64) -> Option<u32> {
        let at = self.offset(offset, first)?;
        let last = u64::from(count.checked_sub(1)?) * u64::from(self.stride);
        let end = at.checked_add(last)?.checked_add(self.elem)?;
        u32::try_from(at).ok().filter(|_| end <= size)
    }
}

/// May array `ga`, narrower than its input, be fetched in place with its own
/// component count? Only where the backend's fetch fills the rest with GL's
/// (0, 0, 0, 1) (`GLES_ATTRIBF_NARROW`, the GC7000 and Mali), and never for a
/// glVertexAttribIPointer array, whose `w` is the integer 1: the GL core
/// widens that one (`attrib_row`). A vector map's packed colour (two floats
/// into a vec4) is such an array; converting it read the whole vertex range
/// on the CPU at every draw, and with it every index of the element buffer.
fn attrib_narrow_fetched(ga: &GlVertexAttrib) -> bool {
    !ga.integer && backend::native_attrib_formats() & gles_attribf_bit(GLES_ATTRIBF_NARROW) != 0
}

fn attrib_elem_bytes(ga: &GlVertexAttrib) -> u32 {
    if is_packed_type(ga.type_) {
        4
    } else {
        (ga.size as u32).min(4) * attrib_type_size(ga.type_)
    }
}

/// The array's stride: the explicit one, else one element.
fn attrib_stride(ga: &GlVertexAttrib) -> u32 {
    if ga.stride > 0 {
        ga.stride as u32
    } else {
        attrib_elem_bytes(ga)
    }
}

/// The four dwords a shader input reads from one array element: components
/// the array does not supply read as (0, 0, 0, 1), as GL fills a narrower
/// attribute into a wider shader input. `vsrc` holds one element
/// ([`attrib_elem_bytes`]).
fn attrib_row(vsrc: &[u8], ga: &GlVertexAttrib, comps: u32, tsz: u32, out_comps: u32) -> [u32; 4] {
    let mut row = [0u32; 4];
    let packed = is_packed_type(ga.type_).then(|| {
        let word = u32::from_ne_bytes([vsrc[0], vsrc[1], vsrc[2], vsrc[3]]);
        packed_row(word, ga.type_ == GL_INT_2_10_10_10_REV, ga.normalized != 0)
    });
    for c in 0..out_comps.min(4) {
        row[c as usize] = if let Some(p) = packed {
            p[c as usize]
        } else if c < comps {
            let at = (c * tsz) as usize;
            attrib_component(&vsrc[at..at + tsz as usize], ga.type_, ga.normalized, ga.integer)
        } else if c == 3 {
            /* ES 3.0 2.8: the missing w is 1 in the input's type; an integer
             * array feeds an integer input (glVertexAttribIPointer) */
            if ga.integer {
                1
            } else {
                1.0f32.to_bits()
            }
        } else {
            0.0f32.to_bits()
        };
    }
    row
}

/// Vertices [`convert_blocks`] converts at a time.
const BLOCK_VERTS: usize = 32;
/// Room for the span of array memory one block reads at once.
const SPAN_BYTES: usize = 1024;
/// Up to this stride a block reads its vertices with everything between them,
/// in one copy; beyond it most of that would be thrown away, and each element
/// is copied on its own.
const SPAN_MAX_STRIDE: usize = 64;

/// Words on the stack whose alignment the compiler knows: the boards'
/// strictly aligned builds load them whole, not a byte at a time.
#[repr(C, align(16))]
struct AlignedWords<const N: usize>([u32; N]);

/// The components (or packed words) of one block: at most four a vertex.
type BlockWords = AlignedWords<{ BLOCK_VERTS * 4 }>;

impl<const N: usize> AlignedWords<N> {
    const ZERO: Self = AlignedWords([0; N]);

    fn view<T: Plain>(&self) -> &[T] {
        // SAFETY: `Plain` types have no padding, take any bit pattern and
        // need no more than the block's alignment; the length is the block's.
        unsafe { core::slice::from_raw_parts(self.0.as_ptr() as *const T, N * 4 / core::mem::size_of::<T>()) }
    }

    fn view_mut<T: Plain>(&mut self) -> &mut [T] {
        // SAFETY: as in `view`; the borrow is exclusive.
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr() as *mut T, N * 4 / core::mem::size_of::<T>()) }
    }
}

/// The unsigned integers array memory is moved as.
///
/// # Safety
/// No padding, every bit pattern valid, alignment at most 16.
unsafe trait Plain: Copy {
    /// The value's bytes, first in the array.
    fn bytes(self) -> [u8; 4];
}

// SAFETY: a plain integer.
unsafe impl Plain for u8 {
    #[inline(always)]
    fn bytes(self) -> [u8; 4] {
        [self, 0, 0, 0]
    }
}

// SAFETY: a plain integer.
unsafe impl Plain for u16 {
    #[inline(always)]
    fn bytes(self) -> [u8; 4] {
        let [a, b] = self.to_ne_bytes();
        [a, b, 0, 0]
    }
}

// SAFETY: a plain integer.
unsafe impl Plain for u32 {
    #[inline(always)]
    fn bytes(self) -> [u8; 4] {
        self.to_ne_bytes()
    }
}

/// Converts the elements of a block, packed tightly in the first argument,
/// to the first `n` dwords of the second.
type BlockLoop = fn(&BlockWords, &mut BlockWords, usize);

/// [`attrib_component`] over `n` components of one format.
fn convert_components<T: Plain, const TYPE: GLenum, const NORMALIZED: GLboolean, const INTEGER: bool>(
    src: &BlockWords,
    out: &mut BlockWords,
    n: usize,
) {
    for (d, s) in out.0[..n].iter_mut().zip(src.view::<T>()) {
        *d = attrib_component(&s.bytes(), TYPE, NORMALIZED, INTEGER);
    }
}

/// [`packed_row`] over the words that make `n` components.
fn convert_packed<const SIGNED: bool, const NORMALIZED: bool>(src: &BlockWords, out: &mut BlockWords, n: usize) {
    for (d, &s) in out.0[..n].as_chunks_mut::<4>().0.iter_mut().zip(&src.0) {
        *d = packed_row(s, SIGNED, NORMALIZED);
    }
}

/// The loop that converts array `ga`'s format.
fn block_loop(ga: &GlVertexAttrib) -> BlockLoop {
    macro_rules! components {
        ($t:ty, $type_:ident) => {
            match (ga.integer, ga.normalized != 0) {
                (true, _) => convert_components::<$t, $type_, 0, true>,
                (false, true) => convert_components::<$t, $type_, 1, false>,
                (false, false) => convert_components::<$t, $type_, 0, false>,
            }
        };
    }
    match (ga.type_, ga.normalized != 0) {
        (GL_BYTE, _) => components!(u8, GL_BYTE),
        (GL_UNSIGNED_BYTE, _) => components!(u8, GL_UNSIGNED_BYTE),
        (GL_SHORT, _) => components!(u16, GL_SHORT),
        (GL_UNSIGNED_SHORT, _) => components!(u16, GL_UNSIGNED_SHORT),
        (GL_INT, _) => components!(u32, GL_INT),
        (GL_UNSIGNED_INT, _) => components!(u32, GL_UNSIGNED_INT),
        (GL_FIXED, _) => convert_components::<u32, GL_FIXED, 0, false>,
        (GL_HALF_FLOAT, _) => convert_components::<u16, GL_HALF_FLOAT, 0, false>,
        (GL_INT_2_10_10_10_REV, false) => convert_packed::<true, false>,
        (GL_INT_2_10_10_10_REV, true) => convert_packed::<true, true>,
        (GL_UNSIGNED_INT_2_10_10_10_REV, false) => convert_packed::<false, false>,
        (GL_UNSIGNED_INT_2_10_10_10_REV, true) => convert_packed::<false, true>,
        _ => convert_components::<u32, GL_FLOAT, 0, false>,
    }
}

/// Copies `n` elements of `k` values each, `from` values apart in `src`, to
/// `to` values apart in `dst`. Elements may overlap in `src` (a stride
/// smaller than the element).
fn copy_elements<T: Copy>(src: &[T], from: usize, dst: &mut [T], to: usize, k: usize, n: usize) {
    /* a constant size is moved in registers, not by a call of memcpy */
    fn sized<T: Copy, const K: usize>(src: &[T], from: usize, dst: &mut [T], to: usize, n: usize) {
        for v in 0..n {
            if let (Some(s), Some(d)) = (src[v * from..].first_chunk::<K>(), dst[v * to..].first_chunk_mut::<K>()) {
                *d = *s;
            }
        }
    }
    match k {
        1 => sized::<T, 1>(src, from, dst, to, n),
        2 => sized::<T, 2>(src, from, dst, to, n),
        3 => sized::<T, 3>(src, from, dst, to, n),
        4 => sized::<T, 4>(src, from, dst, to, n),
        _ => {
            for v in 0..n {
                dst[v * to..][..k].copy_from_slice(&src[v * from..][..k]);
            }
        }
    }
}

/// The conversion of [`convert_attrib`]: `count` elements of array `ga` to
/// rows of `out_comps` dwords, bit for bit what [`attrib_row`] builds.
/// `read(at, to, n)` copies the `n` bytes at `at` of the array's first element
/// drawn, `write(at, row_bytes)` stores what is converted; either returns
/// false to give up. The vertex buffers and the scratch are uncached memory
/// on the boards, where each access costs a trip to the DRAM however narrow
/// it is: both are touched in long copies only, and never outside the
/// elements drawn and the gaps between them. Not inlined: the blocks would
/// lie in the stack frame of every draw.
#[inline(never)]
fn convert_blocks(
    ga: &GlVertexAttrib,
    count: usize,
    out_comps: usize,
    read: &mut dyn FnMut(usize, *mut u8, usize) -> bool,
    write: &mut dyn FnMut(usize, &[u8]) -> bool,
) -> bool {
    let convert = block_loop(ga);
    let stride = attrib_stride(ga) as usize;
    /* what a vertex supplies: `take` bytes, converted to `made` dwords, of
     * which the input reads `used` */
    let (take, made, used) = if is_packed_type(ga.type_) {
        (4, 4, out_comps)
    } else {
        let used = (ga.size as usize).min(out_comps);
        (used * attrib_type_size(ga.type_) as usize, used, used)
    };
    let mut span = AlignedWords::<{ SPAN_BYTES / 4 }>::ZERO;
    let mut elems = BlockWords::ZERO;
    let mut vals = BlockWords::ZERO;
    /* the components the array lacks are the same in every block: ES 3.0
     * 2.8, (0, 0, 0, 1), the 1 in the input's type */
    let mut rows = BlockWords::ZERO;
    if out_comps == 4 {
        let one = if ga.integer { 1 } else { 1.0f32.to_bits() };
        rows.0.iter_mut().skip(3).step_by(4).for_each(|w| *w = one);
    }

    let spans = stride <= SPAN_MAX_STRIDE && stride != take;
    let per_block = if spans && take != 0 { ((SPAN_BYTES - take) / stride + 1).min(BLOCK_VERTS) } else { BLOCK_VERTS };
    let mut v = 0;
    while v < count {
        let n = per_block.min(count - v);
        let ok = if take == 0 {
            true /* an array whose pointer was never set (size 0): (0, 0, 0, 1) */
        } else if stride == take {
            read(v * stride, elems.view_mut::<u8>().as_mut_ptr(), n * take)
        } else if spans {
            let ok = read(v * stride, span.view_mut::<u8>().as_mut_ptr(), (n - 1) * stride + take);
            /* in the widest unit both the element and the stride are made of */
            if (stride | take).is_multiple_of(4) {
                copy_elements(&span.0, stride / 4, &mut elems.0, take / 4, take / 4, n);
            } else if (stride | take).is_multiple_of(2) {
                copy_elements(span.view::<u16>(), stride / 2, elems.view_mut(), take / 2, take / 2, n);
            } else {
                copy_elements(span.view::<u8>(), stride, elems.view_mut(), take, take, n);
            }
            ok
        } else {
            elems.view_mut::<u8>().chunks_exact_mut(take).take(n).enumerate().all(|(i, e)| {
                /* (v + i) * stride: the caller checked the last one */
                read((v + i) * stride, e.as_mut_ptr(), take)
            })
        };
        if !ok {
            return false;
        }
        convert(&elems, &mut vals, n * made);
        let out = if made == out_comps {
            &vals
        } else {
            copy_elements(&vals.0, made, &mut rows.0, out_comps, used, n);
            &rows
        };
        if !write(v * out_comps * 4, dword_bytes(&out.0[..n * out_comps])) {
            return false;
        }
        v += n;
    }
    true
}

/// Indices [`stage_indices`] copies at a time.
const BLOCK_INDICES: usize = 128;

/// Why [`stage_indices`] stopped.
enum StageError {
    /// The first index that does not fit the back end's u16 indices.
    AboveU16(u32),
    /// The scratch could not be written.
    Write,
}

/// Copies the `count` indices of type `S` at `src` out as type `D`
/// (`narrow`), handing `write` the byte offset and the bytes of a block at a
/// time, and returns the largest one. An index a u16 `D` cannot hold stops
/// it before its block is written. As in [`convert_blocks`], the element
/// buffer and the scratch may be uncached: each block is one copy in and one
/// copy out. Not inlined: see there.
///
/// # Safety
/// `src` holds `count` indices of type `S`, of any alignment.
#[inline(never)]
unsafe fn stage_indices<S: Plain + Into<u32>, D: Plain>(
    src: *const u8,
    count: usize,
    narrow: impl Fn(u32) -> D,
    write: &mut dyn FnMut(usize, &[u8]) -> bool,
) -> Result<u32, StageError> {
    let (isz, osz) = (core::mem::size_of::<S>(), core::mem::size_of::<D>());
    let mut from = AlignedWords::<BLOCK_INDICES>::ZERO;
    let mut to = AlignedWords::<BLOCK_INDICES>::ZERO;
    let mut max = 0u32;
    let mut at = 0;
    while at < count {
        let n = BLOCK_INDICES.min(count - at);
        // SAFETY: indices at .. at + n are inside the caller's array, and
        // `from` has room for BLOCK_INDICES of at most four bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(src.add(at * isz), from.view_mut::<u8>().as_mut_ptr(), n * isz);
        }
        /* else the compiler sees that a list whose type does not change goes
         * out as it came in, and copies it from the element buffer again
         * instead of from the block: a second read of uncached memory */
        let from = &*core::hint::black_box(&mut from);
        let list = &from.view::<S>()[..n];
        let top = list.iter().fold(0u32, |top, &s| top.max(s.into()));
        if osz == 2 && top > 0xffff {
            let v = list.iter().map(|&s| s.into()).find(|&v| v > 0xffff);
            return Err(StageError::AboveU16(v.unwrap_or(top)));
        }
        max = max.max(top);
        let bytes = if isz == osz {
            from.view::<u8>()
        } else {
            for (d, &s) in to.view_mut::<D>().iter_mut().zip(list) {
                *d = narrow(s.into());
            }
            to.view::<u8>()
        };
        if !write(at * osz, &bytes[..n * osz]) {
            return Err(StageError::Write);
        }
        at += n;
    }
    Ok(max)
}

/// Switch of the whole-row copy of [`convert_attrib`] (on); a test turns it
/// off to get the block conversion's bytes for the same draw.
pub static CLIENT_COPY_FAST: AtomicBool = AtomicBool::new(true);
/// Arrays [`convert_attrib`] copied row-wise, and arrays it converted in
/// blocks (another type, a narrower array, no CPU view).
pub static CLIENT_COPY_FAST_ARRAYS: AtomicU32 = AtomicU32::new(0);
pub static CLIENT_COPY_SLOW_ARRAYS: AtomicU32 = AtomicU32::new(0);

/// Converts vertices first..first+count-1 of an attribute array to packed
/// float32 in the attribute's scratch buffer `m` (vertex `first` lands at 0).
/// The vertex fetch DMAs dwords as-is, so every non-float32 format (and the
/// client-side arrays, which live in app memory) goes through this
/// conversion at draw time. `src` is the CPU view of the array: the client
/// pointer, or the VBO's CPU mapping; a VBO without one is read through the
/// OSAL (`vb` + `vb_off`). `kick` is the scratch's last-use stamp
/// ([`staging_reserve`]).
fn convert_attrib(
    staging: &mut Staging,
    kick: &mut u32,
    at: StampAt,
    ga: &GlVertexAttrib,
    src: *const u8,
    mut vb: Option<&mut OsalGpuMem>,
    vb_off: usize,
    first: u32,
    count: u32,
    out_comps: u32,
) -> i32 {
    let Some(ops) = osal::ops() else {
        return -1;
    };
    let comps = (ga.size as u32).min(4);
    let stride = attrib_stride(ga) as u64;
    let out_comps = out_comps.min(4);
    let row_bytes = out_comps as usize * 4;
    let elem = attrib_elem_bytes(ga) as usize;
    /* an oversized request fails the allocation, it never wraps into a
     * small one */
    let Some(need) = (count as usize).checked_mul(row_bytes) else {
        return -1;
    };

    if (src.is_null() && elem != 0 && !(vb.is_some() && ops.gpu_read.is_some())) || staging.reserve(kick, at, need) != 0
    {
        return -1;
    }
    let m = &mut staging.mem;
    if m.cpu.is_null() && ops.gpu_write.is_none() {
        return -1;
    }
    /* A float array that supplies every component the input reads is
     * already the layout the back end fetches: the rows are the first
     * `row_bytes` of each element, bit for bit what attrib_row() builds. The
     * copy into the scratch stays (the application may change its memory
     * after the draw); the conversion does not. All checks are
     * made once here, not per vertex. */
    if ga.type_ == GL_FLOAT
        && !ga.integer
        && elem != 0
        && !src.is_null()
        && !m.cpu.is_null()
        && out_comps != 0
        && out_comps <= comps
        && CLIENT_COPY_FAST.load(Ordering::Relaxed)
    {
        let Ok(first_at) = usize::try_from(first as u64 * stride) else {
            return -1;
        };
        let from = src.wrapping_add(first_at);
        let dst = m.cpu as *mut u8;
        if stride == row_bytes as u64 {
            // SAFETY: a client array is trusted to hold `elem` bytes per
            // vertex of the range drawn (see the slow path); `m` holds
            // `need` = count * row_bytes bytes (Staging::reserve).
            unsafe { core::ptr::copy_nonoverlapping(from, dst, need) };
        } else {
            let step = stride as usize;
            for v in 0..count as usize {
                // SAFETY: as above, one row per vertex; v * step stays below
                // the array's (count - 1) * stride + elem bytes.
                unsafe {
                    core::ptr::copy_nonoverlapping(from.wrapping_add(v * step), dst.add(v * row_bytes), row_bytes)
                };
            }
        }
        CLIENT_COPY_FAST_ARRAYS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the `need` bytes just written are inside the mapping.
        unsafe { staging.flush(need) };
        return 0;
    }
    CLIENT_COPY_SLOW_ARRAYS.fetch_add(1, Ordering::Relaxed);
    /* u64: (u32 + u32) * stride (< 2^31) cannot overflow; the last vertex's
     * offset fits, so every other one does */
    let last = (first as u64 + u64::from(count.saturating_sub(1))) * stride;
    let (Ok(first_at), Ok(_)) = (usize::try_from(first as u64 * stride), usize::try_from(last)) else {
        return -1;
    };
    let mut read = |at: usize, to: *mut u8, n: usize| -> bool {
        let at = first_at + at;
        if !src.is_null() {
            // SAFETY: the VBO mapping holds the range build_common() checked;
            // a client array is trusted to hold `elem` bytes per vertex of
            // the range drawn, as the C code did (its address is formed
            // without assuming it stays in bounds). `n` bytes from `at` are
            // elements of that range and the gaps between them, and `to` is
            // a block on convert_blocks()'s stack with room for them.
            unsafe { core::ptr::copy_nonoverlapping(src.wrapping_add(at), to, n) };
            return true;
        }
        let (Some(read), Some(vb), Some(off)) = (ops.gpu_read, vb.as_deref_mut(), vb_off.checked_add(at)) else {
            return false;
        };
        // SAFETY: `vb` is a live allocation; `to` has room for `n` bytes (above).
        unsafe { read(vb, off, to as *mut c_void, n) == 0 }
    };
    let mut write = |at: usize, rows: &[u8]| -> bool {
        if !m.cpu.is_null() {
            // SAFETY: Staging::reserve() made `m` at least `need` bytes, and
            // the rows written are the `count` rows of `row_bytes`, in order.
            unsafe { core::ptr::copy_nonoverlapping(rows.as_ptr(), (m.cpu as *mut u8).add(at), rows.len()) };
            return true;
        }
        // SAFETY: `m` is a live allocation of `need` bytes, `rows` a valid slice.
        ops.gpu_write.is_some_and(|write| unsafe { write(m, at, rows.as_ptr() as *const c_void, rows.len()) } == 0)
    };
    if !convert_blocks(ga, count as usize, out_comps as usize, &mut read, &mut write) {
        return -1;
    }
    if !m.cpu.is_null() {
        // SAFETY: the `need` bytes just written are inside the mapping.
        unsafe { staging.flush(need) };
    }
    0
}

/* --------------------------------------------------------------------------- */
/* enum mapping: GL -> PVR backend */

fn map_prim(mode: GLenum) -> Option<GlesPrim> {
    match mode {
        GL_TRIANGLES => Some(GLES_PRIM_TRIANGLES),
        GL_TRIANGLE_STRIP => Some(GLES_PRIM_TRI_STRIP),
        GL_TRIANGLE_FAN => Some(GLES_PRIM_TRI_FAN),
        GL_LINES => Some(GLES_PRIM_LINES),
        GL_LINE_STRIP => Some(GLES_PRIM_LINE_STRIP),
        GL_LINE_LOOP => Some(GLES_PRIM_LINE_LOOP),
        GL_POINTS => Some(GLES_PRIM_POINTS),
        _ => None,
    }
}

/// GL compare enums (0x200..0x207) are in the same order as `GlesCmp`.
fn map_cmp(f: GLenum) -> GlesCmp {
    if !(GL_NEVER..=GL_ALWAYS).contains(&f) {
        return GLES_CMP_ALWAYS;
    }
    f - GL_NEVER
}

/// GL blend factor -> the compiler's codes (gles_shaderc.h).
fn map_blend_factor(f: GLenum) -> u32 {
    match f {
        GL_ZERO => SHC_BF_ZERO,
        GL_ONE => SHC_BF_ONE,
        GL_SRC_COLOR => SHC_BF_SRC_COLOR,
        GL_ONE_MINUS_SRC_COLOR => SHC_BF_INV_SRC_COLOR,
        GL_SRC_ALPHA => SHC_BF_SRC_ALPHA,
        GL_ONE_MINUS_SRC_ALPHA => SHC_BF_INV_SRC_ALPHA,
        GL_DST_ALPHA => SHC_BF_DST_ALPHA,
        GL_ONE_MINUS_DST_ALPHA => SHC_BF_INV_DST_ALPHA,
        GL_DST_COLOR => SHC_BF_DST_COLOR,
        GL_ONE_MINUS_DST_COLOR => SHC_BF_INV_DST_COLOR,
        GL_SRC_ALPHA_SATURATE => SHC_BF_SRC_ALPHA_SATURATE,
        GL_CONSTANT_COLOR => SHC_BF_CONST_COLOR,
        GL_ONE_MINUS_CONSTANT_COLOR => SHC_BF_INV_CONST_COLOR,
        GL_CONSTANT_ALPHA => SHC_BF_CONST_ALPHA,
        GL_ONE_MINUS_CONSTANT_ALPHA => SHC_BF_INV_CONST_ALPHA,
        _ => SHC_BF_ONE,
    }
}

fn map_blend_eq(e: GLenum) -> u32 {
    match e {
        GL_FUNC_SUBTRACT => SHC_BLEND_SUBTRACT,
        GL_FUNC_REVERSE_SUBTRACT => SHC_BLEND_REVERSE_SUBTRACT,
        /* ES 3.0 blend equations glBlendEquation* accepts; the offline table
         * has no MIN/MAX variant, so such a draw takes the missing-variant
         * path (logged once, drawn unblended) instead of rendering as ADD. */
        GL_MIN => SHC_BLEND_MIN,
        GL_MAX => SHC_BLEND_MAX,
        _ => SHC_BLEND_ADD,
    }
}

/// Calls of the helpers a draw used to repeat, for the unit tests
/// (`a_draw_works_its_target_facts_out_once`): per thread, as the tests run.
#[cfg(test)]
pub(crate) mod call_count {
    #[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
    pub(crate) struct Calls {
        pub disabled_channels: u32,
        pub fb_target_n: u32,
    }

    std::thread_local! {
        static CALLS: core::cell::Cell<Calls> = const { core::cell::Cell::new(Calls { disabled_channels: 0, fb_target_n: 0 }) };
    }

    pub(crate) fn bump(f: impl FnOnce(&mut Calls)) {
        CALLS.with(|c| {
            let mut n = c.get();
            f(&mut n);
            c.set(n);
        });
    }

    pub(crate) fn take() -> Calls {
        CALLS.with(|c| c.replace(Calls::default()))
    }
}

/// The channels glColorMask disables, as `shc_blend_key_mask_off` bits.
/// Every channel when the draw buffers write no colour at all
/// ([`framebuffer::colour_writes_off`]).
fn disabled_channels(c: &GlContext) -> u32 {
    #[cfg(test)]
    call_count::bump(|n| n.disabled_channels += 1);
    if framebuffer::colour_writes_off(c) {
        return 0xf;
    }
    let mut off = 0;
    for (ch, m) in c.color_writemask.iter().enumerate() {
        if *m == 0.0 {
            off |= 1u32 << ch;
        }
    }
    off
}

/// The render-target class a fragment shader drawing into `fmt` is compiled
/// for: [`gles_surf_rt_class`], but the back end's own on the PowerVR, which
/// accumulates RGB10_A2 as the sRGB class's four halves
/// (`pvr::backend::rt_class`, docs/es3/pvr-formats.md 10.1) -- for the one
/// target only: beside others the format keeps the core's class, the
/// one-dword slot `target_key.rs` gives it, and the PowerVR back end refuses
/// that draw by name (`REFUSE_RGB10A2_MRT`) rather than the compiler a
/// halves variant of several outputs. `several`: the draw writes more than
/// one colour target ([`resolve_targets`]' `num_targets`).
fn target_rt_class(fmt: u8, several: bool) -> u32 {
    #[cfg(feature = "gpu-powervr")]
    if !several {
        return crate::pvr::backend::rt_class(fmt);
    }
    let _ = several;
    gles_surf_rt_class(fmt)
}

/// The blend state and colour mask of the context as a variant key; 0 when no
/// FS variant is needed (blending off or ONE/ZERO, which is a plain replace,
/// and every channel written). A mask with every channel off is handled by
/// the ISP (`GlesDraw::color_write`), not by a variant.
///
/// Two facts of the draw come in as the build worked them out, so the key
/// does not work them out again: `several`, the draw writes more than one
/// colour target ([`resolve_targets`]' `num_targets`), and `off`, the
/// [`disabled_channels`].
fn blend_key(c: &GlContext, several: bool, off: u32) -> u32 {
    let mut key = SHC_BLEND_KEY_REPLACE;
    let all_off = off;
    /* the render target the fragment output lands in: attachment 0, or the
     * one the draw buffers select (framebuffer::frame_attachment) -- the
     * variant packs the output for the image actually written */
    let n = framebuffer::frame_attachment(c);
    let fmt = framebuffer::fb_target_format_n(c, n);

    /* integer and other-class targets in one draw: the mixed key of the
     * per-target list, which carries neither blend nor colour mask (the back
     * end refuses a draw that has either, by name) */
    if several {
        if let Some(k) = super::target_keys::draw_mixed_key(c) {
            return k;
        }
    }

    /* an integer target: the variant that packs the integer output for its
     * layout (never blended, ES 3.0 4.1.7), with the mask of the channels it
     * has (a channel it lacks is never written, masked or not; an R or RG
     * texture in a four-channel surface has the channels of its format,
     * `fb_target_channel_mask_n`) */
    if let Some(l) = gles_surf_int_layout(fmt) {
        let rt = ShcIntRt { channels: l.channels, bits: l.bits, signed: l.signed };
        let own = ((1u32 << l.channels) - 1) & u32::from(framebuffer::fb_target_channel_mask_n(c, n));
        let off = off & own;
        /* every channel off is the ISP's (`GlesDraw::color_write`), as below */
        let mask = if off != 0 && all_off != 0xf { shc_blend_key_mask_off(off) } else { 0 };
        return shc_blend_key_int_rt(rt) | mask;
    }
    /* GL_RGBA32F: four 32-bit lanes, the RGBA32UI variant, whose 32-bit
     * channels are copied as they are, so the floats land unconverted (the
     * PowerVR's `RGBA32F_LANES`; the one GPU that asks for a key here). A
     * blended draw into it was refused before (`blends_a_32f_draw_buffer`);
     * a colour mask keeps the masked lanes as for an integer target. */
    if fmt == GLES_SURF_RGBA32F {
        let rt = ShcIntRt { channels: 4, bits: 32, signed: false };
        let mask = if off != 0 && off != 0xf { shc_blend_key_mask_off(off) } else { 0 };
        return shc_blend_key_int_rt(rt) | mask;
    }

    if c.blend && !gles_surf_is_integer(fmt) {
        key = shc_blend_key(
            map_blend_factor(c.blend_src),
            map_blend_factor(c.blend_dst),
            map_blend_factor(c.blend_src_a),
            map_blend_factor(c.blend_dst_a),
            map_blend_eq(c.blend_eq),
            map_blend_eq(c.blend_eq_a),
        );
    }
    /* every channel off is the ISP's, as above */
    let off = if off != 0xf { off } else { 0 };
    /* Several draw buffers of which the first is sRGB: the variant that
     * encodes in the shader and writes RGBA8 bytes, one register each (three
     * attachments of halves would not fit the pixel). It has no blend and no
     * colour mask; with either, the key below is the one-target sRGB key,
     * whose halves the PowerVR back end refuses by name to store into
     * several attachments. */
    if gles_surf_is_srgb(fmt) && several && key == SHC_BLEND_KEY_REPLACE && off == 0 {
        return SHC_BLEND_KEY_SRGB_ENCODED;
    }
    /* a float or sRGB render target takes the fragment shader variant that
     * packs its output for that class (a non-zero key even for plain
     * replace) */
    key |= shc_blend_key_target(target_rt_class(fmt, several), off);
    if key == SHC_BLEND_KEY_REPLACE {
        0
    } else {
        key
    }
}

fn map_stencil_op(op: GLenum) -> GlesStencilOp {
    match op {
        GL_ZERO => GLES_SOP_ZERO,
        GL_REPLACE => GLES_SOP_REPLACE,
        GL_INCR => GLES_SOP_INCR_SAT,
        GL_DECR => GLES_SOP_DECR_SAT,
        GL_INVERT => GLES_SOP_INVERT,
        GL_INCR_WRAP => GLES_SOP_INCR_WRAP,
        GL_DECR_WRAP => GLES_SOP_DECR_WRAP,
        _ => GLES_SOP_KEEP,
    }
}

/// Resolve cull enable/mode/front-face into the winding the backend should cull.
fn map_cull(c: &GlContext) -> GlesCull {
    if !c.cull_face || c.cull_mode == GL_FRONT_AND_BACK {
        /* FRONT_AND_BACK culls every polygon, which has no backend
         * equivalent: the draw entry points drop such triangle draws
         * (culls_everything), so what gets here is points and lines, which
         * culling never affects. */
        return GLES_CULL_NONE;
    }

    /* winding of the front face */
    let front_cw = c.front_face == GL_CW;
    /* winding of the faces being culled */
    let cull_front = c.cull_mode == GL_FRONT;
    let culled_cw = if cull_front { front_cw } else { !front_cw };
    if culled_cw {
        GLES_CULL_CW
    } else {
        GLES_CULL_CCW
    }
}

/// Culling is on with GL_FRONT_AND_BACK and the primitive is a polygon: no
/// fragment of the draw survives (ES 3.0 3.6.1), so there is nothing to
/// record (the pending clear stays pending for the next draw or flush).
fn culls_everything(c: &GlContext, prim: GlesPrim) -> bool {
    (c.cull_face
        && c.cull_mode == GL_FRONT_AND_BACK
        && matches!(prim, GLES_PRIM_TRIANGLES | GLES_PRIM_TRI_STRIP | GLES_PRIM_TRI_FAN))
        || covers_no_sample(c)
}

/// A draw into a multisampled framebuffer (the window's samples, or a 4x
/// framebuffer object's, [`super::framebuffer::draw_samples`]) whose sample
/// coverage mask is empty (glSampleCoverage(0, FALSE) or (1, TRUE)) changes no
/// sample, of colour, depth or stencil (ES 2.0 4.1.3): nothing to draw.
fn covers_no_sample(c: &GlContext) -> bool {
    let samples = super::framebuffer::draw_samples(c);
    samples > 1 && c.sample_coverage && sample_coverage_mask(c, samples) == 0
}

/// The glSampleCoverage mask for `samples` samples (the value's share of
/// them, the low bits; inverted on request), as the backends apply it.
fn sample_coverage_mask(c: &GlContext, samples: u8) -> u8 {
    let full = (1u32 << samples.min(8)) - 1;
    let n = (c.sample_coverage_value * samples as f32) as u32;
    let mut m = (1u32 << n.min(8)) - 1;
    if c.sample_coverage_invert {
        m = !m;
    }
    (m & full) as u8
}

/* --------------------------------------------------------------------------- */
/* per-program GPU cache management */

/// Drop the cached USC/uniform GPU uploads of a (re)linked program.
pub fn invalidate_program(c: &mut GlContext, program: GLuint) {
    invalidate_program_in(c.group, program);
}

/// [`invalidate_program`] for a share group with no context left: the cache
/// keys on the group, because the program does (ES 3.0 2.6.1).
pub fn invalidate_program_in(group: u8, program: GLuint) {
    if obj_index(program) >= MAX_PROGRAMS {
        return;
    }
    #[cfg(feature = "gpu-mali")]
    repeat::forget();
    // SAFETY: single-threaded by contract; the draw entry points never call
    // this, so no other reference to STATE is live.
    let pg = unsafe { &mut STATE.get().pg[group as usize][obj_index(program)] };
    if !pg.vs_usc.impl_.is_null() {
        osal::gpu_free(&mut pg.vs_usc);
    }
    if !pg.fs_usc.impl_.is_null() {
        osal::gpu_free(&mut pg.fs_usc);
    }
    if !pg.uniforms.impl_.is_null() {
        osal::gpu_free(&mut pg.uniforms);
    }
    for v in pg.fs_var.iter_mut() {
        if !v.usc.impl_.is_null() {
            osal::gpu_free(&mut v.usc);
        }
        shaderc::release_shader(&v.sh);
    }
    pg.fs_var.free_block();
    for i in 0..pg.lod_var.len() {
        free_lod_variant(pg, i);
    }
    pg.lod_var.free_block();
    #[cfg(feature = "gpu-powervr")]
    pg.vtx.free();
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    pg.uni.free();
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    pg.kill.free();
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    {
        for v in pg.w128_var.iter_mut() {
            free_w128_variant(v);
        }
        pg.w128_var.free_block();
    }
    // SAFETY: every field of ProgGpu is valid when all-zero.
    unsafe { core::ptr::write_bytes(pg as *mut ProgGpu, 0, 1) };
}

/// Release a program's GPU side-allocations (glDeleteProgram, and the last
/// holder of a share group letting its objects go).
pub fn release_program(c: &mut GlContext, program: GLuint) {
    invalidate_program_in(c.group, program);
}

/// [`release_program`] for a group with no context left.
pub fn release_program_in(group: u8, program: GLuint) {
    invalidate_program_in(group, program);
}

#[no_mangle]
pub unsafe extern "C" fn gl_draw_invalidate_program(program: GLuint) {
    if let Some(c) = context::current() {
        invalidate_program(c, program);
    }
}

#[no_mangle]
pub unsafe extern "C" fn gl_draw_release_program(program: GLuint) {
    if let Some(c) = context::current() {
        release_program(c, program);
    }
}

/// Bring-up debug: the GPU allocations holding a linked program's USC.
#[no_mangle]
pub unsafe extern "C" fn gl_draw_debug_usc(program: GLuint, fragment: i32) -> *const OsalGpuMem {
    let Some(c) = context::current() else {
        return core::ptr::null();
    };
    if obj_index(program) >= MAX_PROGRAMS {
        return core::ptr::null();
    }
    let pg = &STATE.get().pg[c.group as usize][obj_index(program)];
    if !pg.valid {
        return core::ptr::null();
    }
    if fragment != 0 {
        &pg.fs_usc
    } else {
        &pg.vs_usc
    }
}

/// The FS variant for blend key `key`: looked up in the shader backend once
/// per (program, key) and its USC uploaded once, in one of
/// [`PROG_MAX_FS_VARIANTS`] slots per program (a new key takes a free slot
/// or the least recently used one). Returns the slot in `pg.fs_var`,
/// `Ok(None)` when the draw needs none (key 0), and the reason when it needs
/// one it cannot have. The draw is then refused (`build_common`), never
/// drawn with the plain shader. A variant that does not exist, does not
/// build or does not link is remembered as missing; one refused for want of
/// room (the compiler's [`VARIANT_NO_ROOM`], or GPU memory for its USC)
/// leaves the slot free, so a later draw asks again.
///
/// `lod_key` is the fragment key of the sampler-state variant `rfs` is
/// (`LodKey::NONE`: the program's own): a blend variant is of one fragment shader, so the
/// slots are keyed by both.
fn fs_variant_for(
    pg: &mut ProgGpu,
    rvs: &ShcShader,
    rfs: &ShcShader,
    key: u32,
    lod_key: shaderc::LodKey,
) -> Result<Option<usize>, &'static str> {
    if key == 0 {
        return Ok(None);
    }
    pg.fs_clock = pg.fs_clock.wrapping_add(1);
    let now = pg.fs_clock;
    if let Some(i) = pg.fs_var.iter().position(|v| v.blend_key == key && v.lod_key == lod_key) {
        pg.fs_var[i].stamp = now;
        return if pg.fs_var[i].missing { Err("no fragment shader variant for its blend key") } else { Ok(Some(i)) };
    }
    /* The program's first blend variant takes its slots. No heap is not a
     * property of the blend state: nothing is remembered, so a later draw
     * tries again. This draw is refused, as for no room for its USC. */
    if pg.fs_var.take().is_none() {
        return Err("out of memory for its blend key's fragment shader variant");
    }
    /* A free slot, or the least recently used one. Its USC goes back through
     * the OSAL's deferred free, which holds it until the frames that may
     * still read it have completed. */
    let slot = pg.fs_var.iter().position(|v| v.blend_key == 0).unwrap_or_else(|| {
        (0..PROG_MAX_FS_VARIANTS).max_by_key(|&i| now.wrapping_sub(pg.fs_var[i].stamp)).unwrap_or(0)
    });
    let v = &mut pg.fs_var[slot];
    if !v.usc.impl_.is_null() {
        osal::gpu_free(&mut v.usc);
    }
    shaderc::release_shader(&v.sh);
    // SAFETY: every field of ProgFsVariant is valid when all-zero.
    unsafe { core::ptr::write_bytes(v as *mut ProgFsVariant, 0, 1) };
    v.blend_key = key;
    v.lod_key = lod_key;
    v.stamp = now;
    let mut log = [0 as core::ffi::c_char; 192];
    let note = compile_note::start();
    let rc = match shaderc::backend().and_then(|b| b.blend_variant) {
        // SAFETY: `rfs` and `v.sh` are valid for the call; the log is as long as said.
        Some(f) => unsafe { f(rfs, key, &mut v.sh, log.as_mut_ptr(), log.len()) },
        None => {
            // SAFETY: the log is valid for its length.
            let _ = unsafe { util::CStrWriter::new(log.as_mut_ptr(), log.len()) }
                .write_str("the shader back end has no blend variants");
            -util::ENOENT
        }
    };
    note.done(compile_note::Kind::Variant, "blend", SHC_STAGE_FRAGMENT, rc);
    /* No room in the compiler now is not a property of the blend state: the
     * slot is freed, so a draw after something was freed tries again (the
     * back end refuses at once until then). This draw is refused. */
    let no_room = |v: &mut ProgFsVariant, log: &[core::ffi::c_char]| {
        if !VARIANT_NO_ROOM_LOGGED.swap(true, Ordering::Relaxed) {
            glog!("yakogl: no room for the blend key 0x{:x} variant ({}); the draw is refused", key, log_text(log));
        }
        shaderc::release_shader(&v.sh);
        // SAFETY: every field of ProgFsVariant is valid when all-zero.
        unsafe { core::ptr::write_bytes(v as *mut ProgFsVariant, 0, 1) };
        Err("no room for its blend key's fragment shader variant")
    };
    if rc == VARIANT_NO_ROOM {
        return no_room(v, &log);
    }
    if rc != 0 {
        glog_once!(
            "yakogl: no fragment shader variant for blend key 0x{:x} ({}); its draws are refused",
            key,
            log_text(&log)
        );
        v.missing = true;
        return Err("no fragment shader variant for its blend key");
    }
    /* The variant is a fresh copy from the shader back end, so its varyings
     * carry the offsets the fragment shader was compiled with -- its own
     * packing, which is not the vertex shader's whenever the fragment stage
     * reads fewer varyings than the vertex stage writes. Link it the same way
     * glLinkProgram linked p.rfs, or it iterates the wrong vertex outputs:
     * customeffect's floor read its transformed UV out of the slot holding
     * the tangent, and every draw into an RGBA16F target takes a variant. */
    if let Some(link) = shaderc::backend().and_then(|b| b.link) {
        // SAFETY: `rvs` and `v.sh` are valid shaders and distinct; the log is as long as said.
        let rc = unsafe { link(rvs, &mut v.sh, log.as_mut_ptr(), log.len()) };
        if rc == VARIANT_NO_ROOM {
            return no_room(v, &log);
        }
        if rc != 0 {
            glog_once!(
                "yakogl: fragment shader variant for key 0x{:x} does not link ({}); its draws are refused",
                key,
                log_text(&log)
            );
            v.missing = true;
            return Err("its blend key's fragment shader variant does not link");
        }
    }
    let bytes = v.sh.usc_dw as usize * 4;
    if alloc_program(bytes, &mut v.usc) != 0 || put(&mut v.usc, 0, dword_bytes(v.sh.usc_words())) != 0 {
        /* Out of memory is not a property of the blend state: free the slot
         * so that the next draw tries again (a `missing` mark would refuse
         * every later draw with that key). This draw is refused. */
        if !VARIANT_OOM_LOGGED.swap(true, Ordering::Relaxed) {
            glog!("yakogl: out of memory for the blend key 0x{:x} variant; the draw is refused", key);
        }
        if !v.usc.impl_.is_null() {
            osal::gpu_free(&mut v.usc);
        }
        shaderc::release_shader(&v.sh);
        // SAFETY: every field of ProgFsVariant is valid when all-zero.
        unsafe { core::ptr::write_bytes(v as *mut ProgFsVariant, 0, 1) };
        return Err("out of memory for its blend key's fragment shader variant");
    }
    Ok(Some(slot))
}

/* ---- sampler-state variants (shaderc::LodKey) ------------------------------
 *
 * A stage's code can depend on the filter state of the samplers it reads
 * (the online compiler says which bindings: ShcBackend::lod_sensitivity):
 * the PowerVR's exact gradients are not needed for a sampler without a
 * mipmap filter, and an explicit level has to be remapped for the c = 0.5
 * switch of mag LINEAR with min NEAREST_MIPMAP_*. Every draw computes the
 * key from the state bound NOW -- the units the sampler uniforms name, the
 * textures bound there, a sampler object's filters -- so glTexParameter,
 * glBindTexture, glBindSampler and glUniform1i need no hook: a changed state
 * is a different key at the next draw. A program with no sensitive binding
 * (every offline-table shader, most programs) costs one compare. */

/// Logged once: a variant a draw asked for could not be had.
static LOD_VARIANT_LOGGED: AtomicBool = AtomicBool::new(false);

/// The texture a stage's sampler binding reads at this draw
/// ([`binding_filters`]).
struct BindingState {
    /// The minification and magnification filters: a sampler object's in
    /// place of the texture's own (ES 3.0 3.8.2).
    min: GLenum,
    mag: GLenum,
    /// The texture has more than one level.
    levels: bool,
    /// Its storage format (`GLES_TEXFMT_*`).
    texfmt: u8,
    /// A fixed-point depth texture ([`texture_fixed_depth`]).
    fixed: bool,
    /// TEXTURE_COMPARE_MODE is COMPARE_REF_TO_TEXTURE (the sampler
    /// object's, else the texture's, as [`compare_op`] reads it).
    compare: bool,
    /// TEXTURE_COMPARE_FUNC, read the same way.
    func: GLenum,
}

/// The texture a stage's sampler binding reads at this draw. `None`: no
/// texture there.
fn binding_filters(c: &GlContext, unit: usize, gl_type: u16) -> Option<BindingState> {
    let (bound, target) = match binding_type(gl_type) {
        GL_SAMPLER_CUBE_T | GL_SAMPLER_CUBE_SHADOW_T => (*c.bound_texture_cube.get(unit)?, GL_TEXTURE_CUBE_MAP),
        GL_SAMPLER_2D_ARRAY_T | GL_SAMPLER_2D_ARRAY_SHADOW_T => {
            (*c.bound_texture_2d_array.get(unit)?, GL_TEXTURE_2D_ARRAY)
        }
        GL_SAMPLER_3D_T => (*c.bound_texture_3d.get(unit)?, GL_TEXTURE_3D),
        _ => (*c.bound_texture_2d.get(unit)?, GL_TEXTURE_2D),
    };
    let slot = if bound == 0 { super::texture::default_slot(target)? } else { bound as usize };
    let t = c.objs_ref().textures.get(slot).filter(|t| slot != 0 && t.used)?;
    let (min, mag) = match super::es3::sampler_state(c, unit) {
        Some((min, mag, _, _, _)) => (min, mag),
        None => (t.min_filter, t.mag_filter),
    };
    let (mode, func) = super::es3::sampler_compare(c, unit).unwrap_or((t.compare_mode, t.compare_func));
    /* a 3D texture held as a grid of slices keeps `levels` at 1 (the back
     * end is told of level 0 alone, `texture_alloc_storage_3d`); its levels
     * above 0 are in the per-level record, which the PowerVR's native volume
     * samples (`native_vol::sampled_levels`). Without them here every 3D
     * binding was keyed `mip_free` and drew with the TPU's per-quad level
     * (texture.mipmap.3d.projected, family pvr-3d-projected-lod) */
    let grid_levels = t.grid_cols != 0 && t.level_defined & !1 != 0;
    Some(BindingState {
        min,
        mag,
        levels: t.levels > 1 || grid_levels,
        texfmt: t.texfmt,
        fixed: texture_fixed_depth(t),
        compare: mode == GL_COMPARE_REF_TO_TEXTURE,
        func,
    })
}

/// Can a cube sampler with these filters read past a face's edge? A LINEAR
/// tap can (seamless on the V3D, per face in ES 2.0: `LodKey::cube_noseam`);
/// NEAREST and NEAREST_MIPMAP_NEAREST read the selected face's texel under
/// both rules.
fn cube_filters_see_seams(min: GLenum, mag: GLenum) -> bool {
    mag == GL_LINEAR || matches!(min, GL_LINEAR | GL_LINEAR_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_LINEAR)
}

/// Is `gl_type` a shadow sampler type?
fn is_shadow_type(gl_type: u16) -> bool {
    gl_type as u32 == GL_SAMPLER_2D_SHADOW || matches!(gl_type, GL_SAMPLER_CUBE_SHADOW_T | GL_SAMPLER_2D_ARRAY_SHADOW_T)
}

/// One stage's key for this draw: of the bindings in `sense`, those whose
/// bound sampler has no mipmap filter in use (`mip_free`: a NEAREST or
/// LINEAR minification, or a texture of one level, `sampling_fields`' rule;
/// for a shadow sampler, also the same filter within the level for
/// minification and magnification and the compare mode on; and of those
/// shadow bindings, the ones whose filter is LINEAR, `shadow_linear`, and
/// each one's compare function, `compare_func`),
/// those with mag LINEAR and min NEAREST_MIPMAP_* (`mag_switch`), those
/// whose texture is stored in a class of 32-bit channels (`ret32`: R32F, a
/// depth texture, and RGBA32F / RGBA32UI / RGBA32I, which the V3D's TMU
/// returns at 32 bits a channel, `gles_texfmt_return_32`), the cube bindings whose filters
/// make the V3D's seamless filtering differ from ES 2.0's per-face rule
/// (`cube_noseam`: mag LINEAR, or min LINEAR / LINEAR_MIPMAP_*), and the
/// shadow bindings whose texture is a fixed-point depth (`fixed_depth`:
/// DEPTH_COMPONENT16/24, DEPTH24_STENCIL8, whose reference the V3D clamps
/// to [0, 1]; never DEPTH_COMPONENT32F or DEPTH32F_STENCIL8).
fn stage_lod_key(c: &GlContext, s: shaderc::LodKey, sh: &ShcShader, units: &[u8; CAP_SAMPLERS]) -> shaderc::LodKey {
    let mut k = shaderc::LodKey::NONE;
    if s.is_none() {
        return k;
    }
    for (binding, gl_type) in sh.sampler_bindings() {
        let bit = 1u32.checked_shl(u32::from(binding)).unwrap_or(0);
        if (s.mip_free | s.shadow_linear | s.mag_switch | s.ret32 | s.cube_noseam | s.fixed_depth) & bit == 0
            || binding as usize >= CAP_SAMPLERS
        {
            continue;
        }
        let Some(BindingState { min, mag, levels, texfmt, fixed, compare, func }) =
            binding_filters(c, units[binding as usize] as usize, gl_type)
        else {
            continue;
        };
        if s.fixed_depth & bit != 0 && fixed {
            k.fixed_depth |= bit;
        }
        if s.ret32 & bit != 0 && crate::backend::gles_texfmt_return_32(texfmt) {
            k.ret32 |= bit;
        }
        if s.cube_noseam & bit != 0 && binding_type(gl_type) == GL_SAMPLER_CUBE_T && cube_filters_see_seams(min, mag) {
            k.cube_noseam |= bit;
        }
        let mipmapped = levels
            && matches!(
                min,
                GL_NEAREST_MIPMAP_NEAREST
                    | GL_LINEAR_MIPMAP_NEAREST
                    | GL_NEAREST_MIPMAP_LINEAR
                    | GL_LINEAR_MIPMAP_LINEAR
            );
        /* a shadow sampler's compare per texel picks its filter within the
         * level by the level of detail (ES 3.0.6 3.8.11: min where it is
         * above 0, mag elsewhere); without it (`pcf_taps` on one level) the
         * two filters must be the same. The variant compiles the look-up of
         * that one filter (`shadow_linear`), and compares by the function
         * bound now (`compare_func`): with the compare mode NONE the base
         * program returns the depth itself */
        let shadow = is_shadow_type(gl_type);
        let one_filter = !shadow
            || (compare
                && (mag == GL_LINEAR) == matches!(min, GL_LINEAR | GL_LINEAR_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_LINEAR));
        if s.mip_free & bit != 0 && !mipmapped && one_filter {
            k.mip_free |= bit;
            if s.shadow_linear & bit != 0 && shadow {
                if mag == GL_LINEAR {
                    k.shadow_linear |= bit;
                }
                k.compare_func |= shaderc::LodKey::compare_func_of(binding, func);
            }
        }
        if s.mag_switch & bit != 0
            && mag == GL_LINEAR
            && matches!(min, GL_NEAREST_MIPMAP_NEAREST | GL_NEAREST_MIPMAP_LINEAR)
        {
            k.mag_switch |= bit;
        }
    }
    k
}

/// The draw's sampler-state key, [vertex, fragment]; the program's
/// sensitivity is asked of the back end the first time (after a link, the
/// cache is new).
fn draw_lod_key(c: &GlContext, pg: &mut ProgGpu, p: &GlProgram, d: &GlesDraw) -> [shaderc::LodKey; 2] {
    let ask = |sh: &ShcShader| match shaderc::backend().and_then(|b| b.lod_sensitivity) {
        // SAFETY: a linked program's shader, valid for the call.
        Some(f) => unsafe { f(sh) },
        None => 0,
    };
    let vs_key = vertex_lod_key(c, pg, p);
    let kill = needs_sample_kill(d, &p.rfs) && {
        if pg.kill_sense == 0 {
            pg.kill_sense = if ask(&p.rfs) & shaderc::LOD_KEY_SAMPLE_KILL != 0 { 2 } else { 1 };
        }
        pg.kill_sense == 2
    };
    /* no discard of the fragment shader can be reached with the uniform
     * values the draw has: the shader without them (`kill`) */
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    let no_kill = kill::no_kill(pg, p, d);
    #[cfg(not(all(feature = "gpu-powervr", feature = "shaderc-online")))]
    let no_kill = false;
    let fs_key = |k: shaderc::LodKey| if no_kill { k.with_no_kill() } else { k };
    let none = shaderc::LodKey::NONE;
    if pg.lod_sense == [0, 0] {
        return [none, fs_key(shaderc::LodKey { sample_kill: kill, ..none })];
    }
    [
        vs_key,
        fs_key(shaderc::LodKey {
            sample_kill: kill,
            ..stage_lod_key(c, shaderc::LodKey::from_bits(pg.lod_sense[1]), &p.rfs, &p.fs_sampler_unit)
        }),
    ]
}

/// The vertex half of the draw's sampler-state key ([`draw_lod_key`]): it
/// depends on the bound samplers only, so `draw_elements` can ask for the
/// draw's vertex-input variant before the draw is built. The program's
/// sensitivity is asked of the back end the first time.
fn vertex_lod_key(c: &GlContext, pg: &mut ProgGpu, p: &GlProgram) -> shaderc::LodKey {
    if !pg.lod_sense_known {
        let ask = |sh: &ShcShader| match shaderc::backend().and_then(|b| b.lod_sensitivity) {
            // SAFETY: a linked program's shader, valid for the call.
            Some(f) if sh.sampler_bindings().next().is_some() => unsafe { f(sh) },
            _ => 0,
        };
        /* the sample-kill bit is not a binding's: `kill_sense` keeps it */
        pg.lod_sense = [ask(&p.rvs), ask(&p.rfs) & !shaderc::LOD_KEY_SAMPLE_KILL];
        pg.lod_sense_known = true;
    }
    if pg.lod_sense == [0, 0] {
        return shaderc::LodKey::NONE;
    }
    stage_lod_key(c, shaderc::LodKey::from_bits(pg.lod_sense[0]), &p.rvs, &p.vs_sampler_unit)
}

/// Does draw `d` need its fragment shader compiled for the sample state
/// (`shaderc::LodKey::sample_kill`)? On a multisampled target, when the
/// sample mask leaves a sample out (glSampleCoverage) or alpha to coverage
/// is on, and the shader does not already carry the epilogue that applies
/// them (a shader that discards does).
fn needs_sample_kill(d: &GlesDraw, fs: &ShcShader) -> bool {
    sample_state_kills(d) && fs.uses_discard == 0
}

/// Does draw `d`'s sample state kill samples: a multisampled target with a
/// sample mask that leaves a sample out, or alpha to coverage?
fn sample_state_kills(d: &GlesDraw) -> bool {
    let full = ((1u32 << d.samples.min(8)) - 1) as u8;
    d.samples > 1 && (d.sample_mask & full != full || d.alpha_to_coverage)
}

/// Empty variant slot `i`: its uploads freed, its shaders released, and the
/// blend variants built on its fragment shader dropped (unless another slot
/// holds the same fragment key).
fn free_lod_variant(pg: &mut ProgGpu, i: usize) {
    let v = &mut pg.lod_var[i];
    if !v.used {
        return;
    }
    let fs_key = v.key[1];
    for m in [&mut v.vs_usc, &mut v.fs_usc] {
        if !m.impl_.is_null() {
            osal::gpu_free(m);
        }
    }
    shaderc::release_shader(&v.vs);
    shaderc::release_shader(&v.fs);
    // SAFETY: every field of ProgLodVariant is valid when all-zero.
    unsafe { core::ptr::write_bytes(v as *mut ProgLodVariant, 0, 1) };
    let shared = pg.lod_var.iter().any(|o| o.used && o.key[1] == fs_key);
    if !fs_key.is_none() && !shared {
        for b in pg.fs_var.iter_mut().filter(|b| b.blend_key != 0 && b.lod_key == fs_key) {
            if !b.usc.impl_.is_null() {
                osal::gpu_free(&mut b.usc);
            }
            shaderc::release_shader(&b.sh);
            // SAFETY: every field of ProgFsVariant is valid when all-zero.
            unsafe { core::ptr::write_bytes(b as *mut ProgFsVariant, 0, 1) };
        }
    }
}

/// Is the variant's fragment shader a program of its own (linked to the
/// variant's vertex shader, its code uploaded)? When the fragment key is set
/// it is; where the program holds both stages' code ([`program_in_fs`]) a
/// vertex key (`cube_noseam`, `mag_switch`) rebuilds it too.
fn fs_rebuilt(key: [shaderc::LodKey; 2]) -> bool {
    !key[1].is_none() || (program_in_fs() && !key[0].is_none())
}

/// Does the record of a program's fragment shader hold the code of both
/// stages, made at the link? On the V3D, and on an arch-7 Mali, which the
/// back end finds at its bring-up (`mali_codegen::arch7_gpu`).
fn program_in_fs() -> bool {
    #[cfg(all(feature = "gpu-mali", feature = "shaderc-online"))]
    if shaderc::online::mali_codegen::arch7_gpu().is_some() {
        return true;
    }
    cfg!(feature = "gpu-v3d")
}

/// The variant slot for `key` (not both `LodKey::NONE`): found, or compiled into a free
/// or the least recently used slot. `None` when it cannot be had -- no
/// such back end entry, a compile, link or upload failure: the draw then
/// takes the program's own shaders, which is what every draw did before
/// (the TPU's quad level, or the hardware's switch at 0), never a refusal.
/// A failure is remembered in the slot, so it is not retried every draw,
/// except a compile refused for want of room ([`VARIANT_NO_ROOM`]), which
/// frees the slot so a later draw asks again.
fn lod_variant_for(pg: &mut ProgGpu, rvs: &ShcShader, rfs: &ShcShader, key: [shaderc::LodKey; 2]) -> Option<usize> {
    pg.lod_clock = pg.lod_clock.wrapping_add(1);
    let now = pg.lod_clock;
    if let Some(i) = pg.lod_var.iter().position(|v| v.used && v.key == key) {
        pg.lod_var[i].stamp = now;
        return (!pg.lod_var[i].missing).then_some(i);
    }
    /* the program's first variant takes its slots; with no heap the draw
     * takes the program's own shaders, and a later draw tries again */
    pg.lod_var.take()?;
    let slot = pg.lod_var.iter().position(|v| !v.used).unwrap_or_else(|| {
        (0..PROG_MAX_LOD_VARIANTS).max_by_key(|&i| now.wrapping_sub(pg.lod_var[i].stamp)).unwrap_or(0)
    });
    free_lod_variant(pg, slot);
    let v = &mut pg.lod_var[slot];
    v.used = true;
    v.key = key;
    v.stamp = now;
    let mut log = [0 as core::ffi::c_char; 192];
    let fail = |v: &mut ProgLodVariant, why: &str, log: &[core::ffi::c_char], rc: i32| -> Option<usize> {
        if !LOD_VARIANT_LOGGED.swap(true, Ordering::Relaxed) {
            glog!(
                "yakogl: no sampler-state variant for key {:#x}:{:#x}/{:#x}:{:#x} ({}: {}); its draws take the \
                 program's own shaders",
                v.key[0].bits(),
                v.key[0].compare_func,
                v.key[1].bits(),
                v.key[1].compare_func,
                why,
                log_text(log)
            );
        }
        for m in [&mut v.vs_usc, &mut v.fs_usc] {
            if !m.impl_.is_null() {
                osal::gpu_free(m);
            }
        }
        shaderc::release_shader(&v.vs);
        shaderc::release_shader(&v.fs);
        v.vs = ShcShader::ZERO;
        v.fs = ShcShader::ZERO;
        if rc == VARIANT_NO_ROOM {
            /* not a property of the key: the slot is free again */
            // SAFETY: every field of ProgLodVariant is valid when all-zero.
            unsafe { core::ptr::write_bytes(v as *mut ProgLodVariant, 0, 1) };
        } else {
            v.missing = true;
        }
        None
    };
    let Some(variant) = shaderc::backend().and_then(|b| b.sampler_variant) else {
        return fail(v, "the shader back end has none", &log, -util::ENOENT);
    };
    let note = compile_note::start();
    // SAFETY: the program's shaders and the slot's outputs, all valid; the log is as long as said.
    let rc = unsafe { variant(rvs, key[0].bits(), key[0].compare_func, &mut v.vs, log.as_mut_ptr(), log.len()) };
    note.done(compile_note::Kind::Variant, "sampler-state", SHC_STAGE_VERTEX, rc);
    if rc != 0 {
        return fail(v, "the vertex shader does not compile", &log, rc);
    }
    let note = compile_note::start();
    // SAFETY: as above.
    let rc = unsafe { variant(rfs, key[1].bits(), key[1].compare_func, &mut v.fs, log.as_mut_ptr(), log.len()) };
    note.done(compile_note::Kind::Variant, "sampler-state", SHC_STAGE_FRAGMENT, rc);
    if rc != 0 {
        return fail(v, "the fragment shader does not compile", &log, rc);
    }
    /* A fragment variant is compiled from the source, with its own varying
     * packing: linked to the vertex shader as glLinkProgram linked the
     * program's (fs_variant_for, the same reason). Key 0 is the program's
     * own, linked already. */
    if fs_rebuilt(key) {
        if let Some(link) = shaderc::backend().and_then(|b| b.link) {
            // SAFETY: two distinct valid shaders; the log is as long as said.
            let rc = unsafe { link(&v.vs, &mut v.fs, log.as_mut_ptr(), log.len()) };
            if rc != 0 {
                return fail(v, "the fragment shader does not link", &log, rc);
            }
        }
    }
    let mut uploaded = true;
    for (k, sh, m) in [(!key[0].is_none(), &v.vs, &mut v.vs_usc), (fs_rebuilt(key), &v.fs, &mut v.fs_usc)] {
        if !k || sh.usc_dw == 0 || sh.usc.is_null() {
            continue;
        }
        if alloc_program(sh.usc_dw as usize * 4, m) != 0 || put(m, 0, dword_bytes(sh.usc_words())) != 0 {
            uploaded = false;
            break;
        }
    }
    if !uploaded {
        return fail(v, "out of shader memory", &[0], -util::ENOMEM);
    }
    Some(slot)
}

/* ---- 128-bit plane-join variants (GC7000, shaderc::wide128_variant) --------
 *
 * The GC7000 samples an RGBA32F/UI/I texture as two G32R32 planes, the B,A
 * plane on a companion sampler slot the back end packs after the stage's
 * own (docs/notes/gc-128bit-texture-sampling.md); the stage's look-up on
 * that binding has to be split into the two plane look-ups and joined.
 * Which bindings hold such a texture is the draw's to say, from the textures
 * bound NOW -- a usampler2D names RGBA8UI and RGBA32UI alike -- so, as the
 * sampler-state key, the plane key is worked out at every draw, once the
 * textures are bound (`build_common`), and the variant kept per key. A
 * program whose stages sample nothing a key could change (every program
 * that reads no texture, every offline-table shader) costs one compare. */

/// Logged once: a plane variant a draw needed could not be had.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
static W128_VARIANT_LOGGED: AtomicBool = AtomicBool::new(false);

/// The companion facts of one draw ([vertex, fragment], by binding): `Some(c)`
/// when the binding's texture is sampled as two planes (`wide`) and its B,A
/// plane has a companion slot `c`, numbered as the stage's `TEX_ID` numbers it
/// (the vertex stage's minus its `VS_SAMPLER_BASE`); `None` otherwise,
/// including a 128-bit binding past the 32 slots (sampled black, by name).
///
/// The slots are the GC7000 back end's (`vivante::texture`'s
/// `emit_textures_inner`), worked out from the same inputs, the draw's
/// bindings and the stages' declared samplers: the fragment stage owns slots
/// 0.. (as many as its highest bound or declared binding), its companions
/// follow in unit order, then the vertex stage's slots and its companions
/// (`companion_slot`; Mesa's unified packing, etnaviv_texture.c:301-322 and
/// 434-438). `wide` is `vivante::texture::wide128_sampled` in a draw.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_companions(
    vs_bound: &[GlesTextureBind],
    vs: &ShcShader,
    fs_bound: &[GlesTextureBind],
    fs: &ShcShader,
    wide: impl Fn(&GlesTextureBind) -> bool,
) -> [[Option<u8>; shaderc::online::vivante::wide128::UNITS]; 2] {
    use crate::vivante::state::GC_MAX_SAMPLERS;
    use crate::vivante::texture::companion_slot;
    const UNITS: usize = shaderc::online::vivante::wide128::UNITS;
    let stage_count = |bound: &[GlesTextureBind], sh: &ShcShader| {
        bound
            .iter()
            .map(|t| t.unit as u32 + 1)
            .chain(sh.sampler_bindings().map(|(b, _)| b as u32 + 1))
            .max()
            .unwrap_or(0)
            .max(bound.len() as u32)
    };
    let fs_count = stage_count(fs_bound, fs);
    let fs_wide = fs_bound.iter().take(GC_MAX_SAMPLERS).filter(|t| wide(t)).count() as u32;
    let vs_base = fs_count + fs_wide;
    let vs_count = stage_count(vs_bound, vs);
    let mut out = [[None; UNITS]; 2];
    for (stage, bound, base, count) in [(1usize, fs_bound, 0u32, fs_count), (0, vs_bound, vs_base, vs_count)] {
        let bound = &bound[..bound.len().min(GC_MAX_SAMPLERS)];
        for t in bound.iter().filter(|t| wide(t) && (t.unit as usize) < UNITS) {
            /* ranked in unit order, as the back end ranks them */
            let rank = bound.iter().filter(|o| wide(o) && o.unit < t.unit).count() as u32;
            if let Some(slot) = companion_slot(base, count, rank) {
                out[stage][t.unit as usize] = Some((slot - base) as u8);
            }
        }
    }
    out
}

/// Empty plane variant `v`: its uploads freed, its shaders released.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn free_w128_variant(v: &mut ProgW128Variant) {
    for m in [&mut v.vs_usc, &mut v.fs_usc] {
        if !m.impl_.is_null() {
            osal::gpu_free(m);
        }
    }
    shaderc::release_shader(&v.vs);
    shaderc::release_shader(&v.fs);
    // SAFETY: every field of ProgW128Variant is valid when all-zero.
    unsafe { core::ptr::write_bytes(v as *mut ProgW128Variant, 0, 1) };
}

/// Why a keyed 128-bit binding's GL texture swizzle cannot be joined, or
/// `None` when every binding that `wide` calls two-plane and `keyed` covers
/// (its unit's companion entry is `Some`) reads (R, G, B, A), or (R, G, B, 1)
/// for a texture with no alpha. The planes hold (R,G) and (B,A): a swizzle
/// that moves a channel across them or puts ZERO/ONE on a lane is not
/// expressed by the join (docs/notes/gc-128bit-swizzle.md section 4).
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn wide128_swizzle_refusal(
    bound: &[GlesTextureBind],
    keyed: &[Option<u8>; shaderc::online::vivante::wide128::UNITS],
    wide: impl Fn(&GlesTextureBind) -> bool,
) -> Option<&'static str> {
    for t in bound.iter().filter(|t| wide(t)) {
        if keyed.get(t.unit as usize).copied().flatten().is_none() {
            continue;
        }
        let no_alpha = t.no_alpha != 0;
        let lanes = backend::wide128_lane_sources(t.swizzle, no_alpha);
        if lanes == [0, 1, 2, 3] || (no_alpha && lanes == [0, 1, 2, 5]) {
            continue;
        }
        return Some("its texture swizzle is not joined by the 128-bit planes");
    }
    None
}

/// Host tests: the draw targets (bit `k`: `d.targets[k]`) the render-target
/// key counts as 128-bit whatever their format ([`set_rt_planes_test_targets`]).
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
static RT_PLANES_TEST_TARGETS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Host tests: count the draw targets of `mask` (bit `k`: the draw's target
/// `k`, after the leading draw buffers it dropped) as 128-bit attachments in
/// the render-target plane key of the draws that follow; 0 puts the formats
/// back in charge. The key alone: the targets keep their format and the back
/// end draws them as it would; a real RGBA32I/UI attachment is in the key by
/// its format.
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn set_rt_planes_test_targets(mask: u8) {
    RT_PLANES_TEST_TARGETS.store(mask, Ordering::Relaxed);
}

/// The fragment stage's render-target plane key of draw `d`: bit `n` for
/// each colour output `n` whose target is an RGBA32I/UI attachment (the
/// GC7000 draws it as two G32R32 planes, docs/notes/gc-128bit-rt-shader.md
/// section 2). Target `k` takes output `k + out_shift` (`GlesDrawTarget`); a
/// target with no surface is no key, so the key is empty for a draw with no
/// RGBA32I/UI target. `refuse_undrawable_targets` lets such a target through
/// (`backend::INTEGER_RT_FORMATS` holds both).
/// A draw with a key that also needs the front-facing twin is refused
/// ([`wide128_select`]).
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn rt_planes_key(d: &GlesDraw) -> RtPlanes {
    #[cfg(feature = "host-test")]
    let forced = RT_PLANES_TEST_TARGETS.load(Ordering::Relaxed);
    #[cfg(not(feature = "host-test"))]
    let forced = 0u8;
    let shift = d.targets[0].out_shift;
    let n = (d.num_targets as usize).min(d.targets.len());
    let mut rt = RtPlanes::NONE;
    for (k, t) in d.targets[..n].iter().enumerate() {
        let wide = matches!(t.format, GLES_SURF_RGBA32I | GLES_SURF_RGBA32UI) || forced & (1 << k) != 0;
        if t.gpu != 0 && wide {
            rt = rt.with(k as u8 + shift);
        }
    }
    rt
}

/// Point draw `d` at the plane variant its bound textures and colour targets
/// need, once they are bound (`d.textures`, `d.vs_textures`, `d.targets`):
/// the program's sensitivity is asked the first time (after a link, the
/// cache is new), and a program whose stages answer 0 drawn into no 128-bit
/// target costs two compares. `lod` is the sampler-state key of the shaders
/// the draw has (0: the program's own), `base_vs` its vertex shader before
/// the key, `fs_blend` whether its fragment shader is a blend variant (the
/// GC7000's front-facing twin).
///
/// Err: the draw needs a plane variant it cannot have, and is refused --
/// drawn with the plain shader it would read the B,A plane as R,G, or store
/// only the R,G half of a 128-bit target.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn wide128_select(
    pg: &mut ProgGpu,
    p: &GlProgram,
    d: &mut GlesDraw,
    lod: [shaderc::LodKey; 2],
    base_vs: &ShcShader,
    fs_blend: bool,
) -> Result<(), &'static str> {
    if !pg.w128_sense_known {
        let sense =
            |sh: &ShcShader| if sh.sampler_bindings().next().is_some() { shaderc::wide128_sensitivity(sh) } else { 0 };
        pg.w128_sense = [sense(&p.rvs), sense(&p.rfs)];
        pg.w128_shadow = [shadow_units(&p.rvs), shadow_units(&p.rfs)];
        pg.w128_sense_known = true;
    }
    /* render targets are fragment outputs: the vertex stage has no key */
    let rt = rt_planes_key(d);
    pg.rt_last = [RtPlanes::NONE, rt];
    pg.rt_known = true;
    if pg.w128_sense == [0, 0] && pg.w128_shadow == [0, 0] && rt.is_empty() {
        return Ok(());
    }
    let mut planes =
        if pg.w128_sense == [0, 0] { [shaderc::Wide128Planes::NONE; 2] } else { wide128_planes_of(pg, p, d)? };
    if pg.w128_shadow != [0, 0] {
        shadow_compares(pg.w128_shadow, d, &mut planes);
        pg.w128_last = planes;
    }
    if planes[0].is_empty() && planes[1].is_empty() && rt.is_empty() {
        return Ok(());
    }
    /* a blend variant is compiled from the source and the facts alone: it
     * would drop the split (shaderc::online::backend::wide128_variant,
     * rt_planes_variant) */
    if fs_blend && !planes[1].is_empty() {
        return Err("its fragment shader needs a front-facing twin and a 128-bit plane key at once");
    }
    if fs_blend && !rt.is_empty() {
        return Err("its fragment shader needs a front-facing twin and a 128-bit render-target key at once");
    }
    let i = w128_variant_for(pg, &p.rvs, &p.rfs, base_vs, planes, rt, lod)?;
    let v = &pg.w128_var[i];
    if !planes[0].is_empty() {
        d.vs = &v.vs;
        d.vs_usc_gpu = v.vs_usc.gpu;
    }
    if !planes[1].is_empty() || !rt.is_empty() {
        d.fs = &v.fs;
        d.fs_usc_gpu = v.fs_usc.gpu;
    }
    Ok(())
}

/// The shadow sampler bindings of `sh` (bit `b`: binding `b`, the
/// `ShcShader::sampler_bindings` numbering the look-ups' units have).
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn shadow_units(sh: &ShcShader) -> u32 {
    sh.sampler_bindings()
        .filter(|&(_, gl_type)| is_shadow_type(gl_type))
        .fold(0, |acc, (b, _)| acc | 1u32.checked_shl(u32::from(b)).unwrap_or(0))
}

/// Key into `planes` ([vertex, fragment]) each shadow binding of `shadow`
/// whose bound texture is a float depth under GL_COMPARE_REF_TO_TEXTURE
/// (`vivante::texture::float_depth_compare`), with its function
/// (`compare_op & 7`): its shadow look-ups compare in the shader, unclamped
/// (ES 3.0.6 3.8.15.1; `shaderc::online::vivante::shadow_cmp`), and the back
/// end samples its owned D24S8 storage as D24X8 with no engine compare. A
/// fixed-point depth binding is not keyed: the texture engine compares it as
/// it samples that same storage.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn shadow_compares(shadow: [u32; 2], d: &GlesDraw, planes: &mut [shaderc::Wide128Planes; 2]) {
    let vs_bound = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
    let fs_bound = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
    for (stage, bound) in [(0usize, vs_bound), (1, fs_bound)] {
        for t in bound {
            let bit = 1u32.checked_shl(u32::from(t.unit)).unwrap_or(0);
            if shadow[stage] & bit != 0 && crate::vivante::texture::float_depth_compare(t) {
                planes[stage] = planes[stage].with_compare(t.unit, t.compare_op & 7);
            }
        }
    }
}

/// Host tests: how many draws walked their bindings for a 128-bit plane key
/// ([`wide128_planes_of`] past its early answer).
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
static W128_KEY_WALKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Host tests: the draws so far that walked their bindings for a 128-bit
/// plane key: only a draw that binds a texture sampled as two planes does.
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_key_walks() -> u32 {
    W128_KEY_WALKS.load(Ordering::Relaxed)
}

/// The sampler plane keys ([vertex, fragment]) of draw `d` for a program
/// whose stages are sensitive to one ([`wide128_select`]), kept as the last
/// draw's; Err when a keyed binding's swizzle cannot be joined.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn wide128_planes_of(
    pg: &mut ProgGpu,
    p: &GlProgram,
    d: &GlesDraw,
) -> Result<[shaderc::Wide128Planes; 2], &'static str> {
    /* No binding of either stage is two planes: no companion, no swizzle to
     * refuse, so both keys are empty. Most draws of a sensitive program
     * (any that samples a 2D texture) bind no 128-bit texture, and the
     * walk below was most of their texture step's instructions on the host
     * (issue #30666). */
    let any_wide = d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())]
        .iter()
        .chain(&d.textures[..(d.num_textures as usize).min(d.textures.len())])
        .any(crate::vivante::texture::wide128_sampled);
    if !any_wide {
        pg.w128_last = [shaderc::Wide128Planes::NONE; 2];
        return Ok(pg.w128_last);
    }
    #[cfg(feature = "host-test")]
    W128_KEY_WALKS.fetch_add(1, Ordering::Relaxed);
    let companion = wide128_companions(
        &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())],
        &p.rvs,
        &d.textures[..(d.num_textures as usize).min(d.textures.len())],
        &p.rfs,
        crate::vivante::texture::wide128_sampled,
    );
    let vs_bound = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
    let fs_bound = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
    let wide = crate::vivante::texture::wide128_sampled;
    if let Some(why) = wide128_swizzle_refusal(vs_bound, &companion[0], wide)
        .or_else(|| wide128_swizzle_refusal(fs_bound, &companion[1], wide))
    {
        return Err(why);
    }
    let planes = [
        shaderc::wide128_planes(pg.w128_sense[0], &companion[0]),
        shaderc::wide128_planes(pg.w128_sense[1], &companion[1]),
    ];
    pg.w128_last = planes;
    Ok(planes)
}

/// Host tests: of `program` in the current context, the 128-bit plane
/// sensitivity ([vertex, fragment]) and the plane key of its last draw;
/// `None` before a draw asked (or after a link).
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_draw_state(program: GLuint) -> Option<([u32; 2], [shaderc::Wide128Planes; 2])> {
    let c = context::current()?;
    if obj_index(program) >= MAX_PROGRAMS {
        return None;
    }
    // SAFETY: single-threaded by contract; read between draws.
    let pg = unsafe { &STATE.get().pg[c.group as usize][obj_index(program)] };
    pg.w128_sense_known.then_some((pg.w128_sense, pg.w128_last))
}

/// One plane variant slot of a program, as [`rt_planes_draw_state`] reads it.
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct W128SlotState {
    /// The [vertex, fragment] sampler plane keys it was asked for.
    pub planes: [shaderc::Wide128Planes; 2],
    /// The fragment stage's render-target plane key it was asked for.
    pub rt: RtPlanes,
    /// Asked for and not available: its draws are refused.
    pub missing: bool,
    /// Where its fragment shader's USC is (0: none, the stage not keyed or
    /// the slot missing), to compare with a draw's `fs_usc_gpu`.
    pub fs_usc_gpu: u64,
}

/// What [`rt_planes_draw_state`] reports of a program.
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RtPlanesDrawState {
    /// The render-target plane key of its last draw ([vertex, fragment]).
    pub last: [RtPlanes; 2],
    /// Its plane variant slots in use, in slot order.
    pub slots: [Option<W128SlotState>; PROG_MAX_W128_VARIANTS],
    /// Variants dropped for another key since the link.
    pub evicted: u32,
    /// Where its own fragment shader's USC is.
    pub own_fs_usc_gpu: u64,
}

/// Host tests: of `program` in the current context, the render-target plane
/// key of its last draw, its plane variant slots and their evictions; `None`
/// before a draw asked (or after a link).
#[cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn rt_planes_draw_state(program: GLuint) -> Option<RtPlanesDrawState> {
    let c = context::current()?;
    if obj_index(program) >= MAX_PROGRAMS {
        return None;
    }
    // SAFETY: single-threaded by contract; read between draws.
    let pg = unsafe { &STATE.get().pg[c.group as usize][obj_index(program)] };
    if !pg.rt_known {
        return None;
    }
    let mut slots = [None; PROG_MAX_W128_VARIANTS];
    for (o, v) in slots.iter_mut().zip(pg.w128_var.iter()) {
        if v.used {
            *o = Some(W128SlotState { planes: v.planes, rt: v.rt, missing: v.missing, fs_usc_gpu: v.fs_usc.gpu });
        }
    }
    Some(RtPlanesDrawState { last: pg.rt_last, slots, evicted: pg.w128_evicted, own_fs_usc_gpu: pg.fs_usc.gpu })
}

/// The plane variant slot for `planes`, the render-target key `rt` and the
/// sampler-state key `lod`: found, or compiled into a free or the least
/// recently used slot (counted in [`ProgGpu::w128_evicted`]). A stage is
/// compiled from the program's own shader (`rvs`, `rfs`) when its key is
/// not empty; a fragment variant is linked to the vertex shader the draw
/// takes (the variant's, or `base_vs`). Err when it cannot be had: a compile
/// the split refuses (an offset or gradient look-up, a companion the shader
/// samples itself, a stored output of a 128-bit target while its second
/// plane has no register), a link
/// that compiled the fragment shader again (and so without the split: the
/// link does not know the key), or an upload that failed. A failure is remembered in the slot, except a compile refused for
/// want of room ([`VARIANT_NO_ROOM`]) and out of memory, which free it.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
fn w128_variant_for(
    pg: &mut ProgGpu,
    rvs: &ShcShader,
    rfs: &ShcShader,
    base_vs: &ShcShader,
    planes: [shaderc::Wide128Planes; 2],
    rt: RtPlanes,
    lod: [shaderc::LodKey; 2],
) -> Result<usize, &'static str> {
    pg.w128_clock = pg.w128_clock.wrapping_add(1);
    let now = pg.w128_clock;
    if let Some(i) = pg.w128_var.iter().position(|v| v.used && v.planes == planes && v.rt == rt && v.lod == lod) {
        pg.w128_var[i].stamp = now;
        return if pg.w128_var[i].missing { Err("no 128-bit plane variant of its shaders") } else { Ok(i) };
    }
    /* the program's first plane variant takes its slots; with no heap this
     * draw is refused, as for no shader memory, and a later draw tries
     * again */
    if pg.w128_var.take().is_none() {
        return Err("out of memory for its 128-bit plane variant");
    }
    let slot = pg.w128_var.iter().position(|v| !v.used).unwrap_or_else(|| {
        pg.w128_evicted = pg.w128_evicted.wrapping_add(1);
        (0..PROG_MAX_W128_VARIANTS).max_by_key(|&i| now.wrapping_sub(pg.w128_var[i].stamp)).unwrap_or(0)
    });
    let v = &mut pg.w128_var[slot];
    free_w128_variant(v);
    v.used = true;
    v.planes = planes;
    v.rt = rt;
    v.lod = lod;
    v.stamp = now;
    let mut log = [0 as core::ffi::c_char; 192];
    let fail = |v: &mut ProgW128Variant, why: &'static str, log: &[core::ffi::c_char], rc: i32| {
        if !W128_VARIANT_LOGGED.swap(true, Ordering::Relaxed) {
            glog!(
                "yakogl: no 128-bit plane variant for units {:#x}/{:#x}, targets {:#x} ({}: {}); its draws are refused",
                v.planes[0].mask,
                v.planes[1].mask,
                v.rt.mask,
                why,
                log_text(log)
            );
        }
        let (planes, rt, lod, stamp) = (v.planes, v.rt, v.lod, v.stamp);
        free_w128_variant(v);
        if rc != VARIANT_NO_ROOM && rc != -util::ENOMEM {
            /* a property of the key: remembered, not compiled again */
            (v.used, v.planes, v.rt, v.lod, v.stamp, v.missing) = (true, planes, rt, lod, stamp, true);
        }
        Err(why)
    };
    /* the fragment stage is keyed by its sampler planes or its targets */
    let keyed = [!planes[0].is_empty(), !planes[1].is_empty() || !rt.is_empty()];
    for stage in 0..2 {
        if !keyed[stage] {
            continue;
        }
        let (src, out) = if stage == 0 { (rvs, &mut v.vs) } else { (rfs, &mut v.fs) };
        let key = lod[stage];
        /* the fragment stage takes both its keys in one compile: either
         * empty is the single entry's variant exactly */
        let rc = if stage == 1 {
            shaderc::wide128_rt_variant(src, planes[1], rt, key, out, &mut log)
        } else {
            shaderc::wide128_variant(src, planes[0], key, out, &mut log)
        };
        if rc != 0 {
            let why =
                if stage == 0 { "the vertex shader does not compile" } else { "the fragment shader does not compile" };
            return fail(v, why, &log, rc);
        }
    }
    /* A fragment variant is compiled from the source, with its own varying
     * packing: linked to the vertex shader as glLinkProgram linked the
     * program's (fs_variant_for, the same reason). A link that has to
     * compile it again (a varying the vertex stage declares and never
     * writes, read as 0) would compile it without the key: refused. */
    if keyed[1] {
        if let Some(link) = shaderc::backend().and_then(|b| b.link) {
            let split = v.fs.usc;
            let vs: *const ShcShader = if planes[0].is_empty() { base_vs } else { &v.vs };
            // SAFETY: two distinct valid shaders; the log is as long as said.
            let rc = unsafe { link(vs, &mut v.fs, log.as_mut_ptr(), log.len()) };
            if rc != 0 {
                return fail(v, "the fragment shader does not link", &log, rc);
            }
            if v.fs.usc != split {
                return fail(v, "the link compiled the fragment shader again, without its planes", &[0], -util::EINVAL);
            }
        }
    }
    for stage in 0..2 {
        let (sh, m) = if stage == 0 { (&v.vs, &mut v.vs_usc) } else { (&v.fs, &mut v.fs_usc) };
        if !keyed[stage] || sh.usc_dw == 0 || sh.usc.is_null() {
            continue;
        }
        if alloc_program(sh.usc_dw as usize * 4, m) != 0 || put(m, 0, dword_bytes(sh.usc_words())) != 0 {
            return fail(v, "out of shader memory", &[0], -util::ENOMEM);
        }
    }
    Ok(slot)
}

/// GPU memory for `bytes` of a program's code, in the shader heap: every
/// program the draw path uploads takes its memory here. The Vivante back end
/// asks for `PROGRAM_ALIGN` (src/core/gpu/vivante.rs says what is known of it);
/// the others ask for no alignment. The address is not checked: this is about
/// speed, and an OSAL may answer with its own alignment.
fn alloc_program(bytes: usize, out: &mut OsalGpuMem) -> i32 {
    let heap = backend::heap_base(GLES_HEAP_SHADER);
    #[cfg(feature = "gpu-vivante")]
    let rc = osal::gpu_alloc_aligned(heap, bytes, crate::vivante::backend::PROGRAM_ALIGN, OSAL_MEM_DATA, out);
    #[cfg(not(feature = "gpu-vivante"))]
    let rc = osal::gpu_alloc(heap, bytes, OSAL_MEM_DATA, out);
    rc
}

/// Ensure the program's USC + uniform GPU buffers exist and its USC is uploaded.
fn ensure_prog_gpu(pg: &mut ProgGpu, rvs: &ShcShader, rfs: &ShcShader) -> i32 {
    if pg.valid {
        return 0;
    }
    let rc = upload_prog_gpu(pg, rvs, rfs);
    if rc != 0 {
        /* all or nothing: a partial upload would be allocated again by the
         * next attempt and the first blocks leaked */
        for m in [&mut pg.vs_usc, &mut pg.fs_usc, &mut pg.uniforms] {
            if !m.impl_.is_null() {
                osal::gpu_free(m);
            }
            *m = OsalGpuMem::ZERO;
        }
    }
    rc
}

fn upload_prog_gpu(pg: &mut ProgGpu, rvs: &ShcShader, rfs: &ShcShader) -> i32 {
    if rvs.usc_dw != 0 && !rvs.usc.is_null() {
        let bytes = rvs.usc_dw as usize * 4;
        if alloc_program(bytes, &mut pg.vs_usc) != 0 {
            return -1;
        }
        if put(&mut pg.vs_usc, 0, dword_bytes(rvs.usc_words())) != 0 {
            return -1;
        }
    }
    if rfs.usc_dw != 0 && !rfs.usc.is_null() {
        let bytes = rfs.usc_dw as usize * 4;
        if alloc_program(bytes, &mut pg.fs_usc) != 0 {
            return -1;
        }
        if put(&mut pg.fs_usc, 0, dword_bytes(rfs.usc_words())) != 0 {
            return -1;
        }
    }
    /* Uniform blocks: the VS block then the FS block, 16-byte aligned
     * (reused every draw). */
    let bytes = staging_stage_dwords(rvs, rfs) * 4 * 2 + 16;
    if osal::gpu_alloc(backend::heap_base(GLES_HEAP_DATA), bytes, OSAL_MEM_DATA, &mut pg.uniforms) != 0 {
        return -1;
    }

    pg.valid = true;
    0
}

/// Dwords each stage's half of a program's uniform staging buffer holds
/// (`ProgGpu::uniforms`, `2 * this * 4 + 16` bytes): a stage's default
/// block, or more where the program's stages lay out more and the GPU reads
/// a stage's uniform blocks past its default block (the V3D,
/// [`context::MAX_STAGE_UNIFORM_DWORDS`]). A blend variant's FS block is the
/// shader's plus the blend constants. The draw uploads at most this a stage.
fn staging_stage_dwords(rvs: &ShcShader, rfs: &ShcShader) -> usize {
    MAX_UNIFORM_DWORDS
        .max(rvs.uniform_dwords as usize)
        .max(rfs.uniform_dwords as usize + context::BLEND_CONSTS_DWORDS)
        .min(context::MAX_STAGE_UNIFORM_DWORDS)
}

/* --------------------------------------------------------------------------- */

/// A GL error to record, with the name of the C function that raised it (the
/// error log names it). Helpers that run while parts of the context are
/// borrowed return it; the caller records it once the borrows have ended.
type DrawError = (GLenum, &'static str);

/// The framebuffer's colour attachment the frame's own target is
/// (`framebuffer::frame_attachment` -- attachment 0, or the one the draw
/// buffers select on ES 3.0): its memory, size and row pitch, or none
/// (`target_gpu` 0, the depth/stencil size) for a complete framebuffer with
/// no colour attachment where the backend draws without one (framebuffer::
/// fb_depth_stencil_only_size). Fails (GL_INVALID_FRAMEBUFFER_OPERATION)
/// when the bound framebuffer is not complete.
fn resolve_target(c: &mut GlContext, d: &mut GlesDraw) -> Result<(), DrawError> {
    /* a texture it renders into holds the pixel engine's channel order
     * from now on (texture::take_pe_order) */
    framebuffer::take_pe_order_targets(c);
    match framebuffer::fb_target_pitched_n(c, framebuffer::frame_attachment(c)) {
        Some((m, w, h, off, pitch)) if w != 0 && h != 0 => {
            d.target_gpu = m.gpu.wrapping_add(off as u64); /* the attached level/face/layer */
            /* a level of an owned layout has no linear rows to view */
            let owned = framebuffer::attachment_owned_n(c, framebuffer::frame_attachment(c));
            d.target_cpu = if m.cpu.is_null() || owned {
                core::ptr::null_mut()
            } else {
                (m.cpu as *mut u8).wrapping_add(off as usize) as *mut c_void
            };
            d.target_w = w;
            d.target_h = h;
            /* the default surface may be a view into a wider buffer, and a
             * level of a PowerVR NPOT chain has its power-of-two pitch */
            d.target_pitch = if c.bound_framebuffer == 0 { c.default_pitch } else { pitch };
            /* linear rows beside an owned depth or stencil image: drawn in
             * the image's render resource, which the back end copies from
             * and to the rows (framebuffer::external_render_image);
             * target_cpu stays the view of the rows */
            (d.target_resolve_gpu, d.target_resolve_pitch) = (0, 0);
            match framebuffer::external_render_n(c, framebuffer::frame_attachment(c)) {
                Some(Ok((resource, resource_pitch))) => {
                    (d.target_resolve_gpu, d.target_resolve_pitch) = (d.target_gpu, crate::backend::draw_pitch(d));
                    (d.target_gpu, d.target_pitch) = (resource, resource_pitch);
                }
                Some(Err(())) => return Err((GL_OUT_OF_MEMORY, "resolve_target")),
                None => {}
            }
            /* a multisampled default surface that keeps its samples in an
             * image of its own (framebuffer::WINDOW_SAMPLES): drawn in that
             * image, which the back end averages into the surface's rows;
             * target_cpu stays the view of the rows. resolve_targets marks
             * the image as the back end's layout, as the render resource
             * above */
            if c.bound_framebuffer == 0 {
                if let Some((samples, samples_pitch)) = framebuffer::window_samples_place(c) {
                    (d.target_resolve_gpu, d.target_resolve_pitch) = (d.target_gpu, crate::backend::draw_pitch(d));
                    (d.target_gpu, d.target_pitch) = (samples, samples_pitch);
                }
            }
            Ok(())
        }
        _ => match framebuffer::fb_depth_stencil_only_size(c) {
            Some((w, h)) => {
                (d.target_gpu, d.target_w, d.target_h, d.target_pitch) = (0, w, h, 0);
                (d.target_resolve_gpu, d.target_resolve_pitch) = (0, 0);
                d.target_cpu = core::ptr::null_mut();
                Ok(())
            }
            None => Err((GL_INVALID_FRAMEBUFFER_OPERATION, "resolve_target")),
        },
    }
}

/// Bring-up: a small fragment block of a large shader, in full. A loop whose
/// bound is a uniform (Quick 3D's environment prefilter runs
/// "i < ubuf2.sampleCount") turns a wrong dword into a kick that never ends.
///
/// Off by default: on a 115200-baud console the lines are ~5 KB a run inside
/// the timed draw (docs/notes/pi4-terrain-uniforms.md). The check is one
/// relaxed load of [`yakogl_fs_dump_budget`] and nothing else.
#[inline]
fn dump_small_fs_block(fs_usc_dw: u32, p: &GlProgram, fs_dw: u16) {
    if yakogl_fs_dump_budget.load(Ordering::Relaxed) != 0 {
        dump_small_fs_block_on(fs_usc_dw, p, fs_dw);
    }
}

#[cold]
fn dump_small_fs_block_on(fs_usc_dw: u32, p: &GlProgram, fs_dw: u16) {
    if fs_dw > 8 || fs_usc_dw <= 900 {
        return;
    }
    // One block off the budget (single-threaded by contract).
    let left = yakogl_fs_dump_budget.load(Ordering::Relaxed);
    if left == 0 {
        return;
    }
    yakogl_fs_dump_budget.store(left - 1, Ordering::Relaxed);
    for (i, v) in p.fs_block().iter().take(fs_dw as usize).enumerate() {
        let u = v.to_bits();

        glog!("  fs uniform[{}] = 0x{:08x}  int {}  float {}", i, u, u as i32, v);
    }
}

/// Blocks `dump_small_fs_block` prints per run (0: none, the default).
/// Bring-up sets it explicitly (e.g. 24, the old fixed budget; an OSAL could
/// read a `YAKOGL_FS_DUMP` variable into it), as `yakogl_trace_log_first`. Each dumped block takes
/// one off it.
#[no_mangle]
pub static yakogl_fs_dump_budget: AtomicU32 = AtomicU32::new(0);

/// Fill both halves of what the target's colour format is: the surface layout
/// the backend writes, and how many alpha bits the GL format behind it has.
/// Both are the frame target's (`framebuffer::frame_attachment`): the window
/// surface may be XRGB8888 or RGB565 (scan-out), FBO textures are RGBA8888 or
/// one of the float formats, and an attachment that names no alpha (GL_RGB,
/// RGB565, RGB8) has none whatever attachment 0 is.
fn set_target_format(c: &GlContext, d: &mut GlesDraw) {
    let n = framebuffer::frame_attachment(c);
    d.target_format = framebuffer::fb_target_format_n(c, n);
    d.target_alpha_bits = framebuffer::fb_target_alpha_bits_n(c, n);
}

/// The draw's sample mask and alpha-to-coverage flag, from the context's
/// coverage state and the target's sample count (`d.samples`, set first):
/// Mesa's state tracker rule (st_atom_msaa.c st_update_sample_state, Mesa
/// 26.2.1): with more than one sample and GL_SAMPLE_COVERAGE on, the first
/// `(unsigned)(value * samples)` samples, inverted with the invert flag. A
/// single-sampled target writes every sample and ignores both (ES 2.0.25
/// 4.1.3: "No changes to the fragment alpha or coverage values are made at
/// this step if the value of SAMPLE_BUFFERS is not one").
///
/// Alpha to coverage alone is off too when draw buffer 0 has an integer
/// format (ES 3.0.6 4.1.3: "If draw buffer zero is not NONE and the buffer it
/// references has an integer format, the SAMPLE_ALPHA_TO_COVERAGE operation is
/// skipped"; Mesa's st_atom_blend.c st_update_blend does the same). ES 3.0 has
/// no multisampled integer storage, so no API call reaches that case today.
fn set_sample_state(c: &GlContext, d: &mut GlesDraw) {
    (d.sample_mask, d.alpha_to_coverage) = (0xf, false);
    if d.samples <= 1 {
        return;
    }
    if c.sample_coverage {
        d.sample_mask = sample_coverage_mask(c, d.samples) & 0xf;
    }
    d.alpha_to_coverage = c.sample_alpha_to_coverage && !draw_buffer0_integer(c);
}

/// Is draw buffer 0 not NONE and of an integer format? Asked of attachment 0,
/// the only one draw buffer 0 can name, not of `d.target_format`, which is the
/// frame attachment's and may be another one's.
fn draw_buffer0_integer(c: &GlContext) -> bool {
    !framebuffer::draw_buffer0_none(c) && gles_surf_is_integer(framebuffer::fb_target_format_n(c, 0))
}

/// Integer and sRGB surfaces already reported as refused (bit `format -
/// GLES_SURF_INT_FIRST`; the sRGB surface is past the integer ones): one log
/// line per format, not one per draw.
static REFUSED_INT_RT: Global<u32> = Global::new(0);

/// A colour target the back end cannot render into is refused by name before
/// the draw (or clear) reaches it: an integer surface it has not learned
/// ([`backend::INTEGER_RT_FORMATS`]), or the sRGB surface on a back end that
/// does not encode ([`backend::SRGB_RT`]). The framebuffer is complete and the
/// storage is there (ES 3.0 requires the formats); drawing garbage into it is
/// worse than saying no, so the draw is dropped with GL_INVALID_OPERATION.
/// `mask` is the clear's target mask (0: every target the draw writes).
fn refuse_undrawable_targets(d: &GlesDraw, mask: u8) -> Result<(), DrawError> {
    for (i, t) in d.targets[..d.num_targets as usize].iter().enumerate() {
        if t.gpu == 0 || (mask != 0 && mask & (1u8 << i.min(7)) == 0) || backend::rt_format_drawable(t.format) {
            continue;
        }
        // SAFETY: single-threaded by contract; no other reference is live.
        let reported = unsafe { REFUSED_INT_RT.get() };
        let bit = 1u32 << (t.format - GLES_SURF_INT_FIRST);
        if *reported & bit == 0 {
            *reported |= bit;
            glog!(
                "draw refused: this back end cannot render into a {} colour attachment (draw buffer {})",
                gles_surf_name(t.format),
                i
            );
        }
        return Err((GL_INVALID_OPERATION, "refuse_undrawable_targets"));
    }
    Ok(())
}

/// Does the back end take a colour write mask per render target
/// (`GlesDraw::per_target_mask`)? The V3D does: its COLOR_WRITE_MASKS packet
/// carries four disable bits per RT (Mesa's v3d_packet.xml "Color Write
/// Masks", field "Mask"; v3dx_emit.c:571-585 packs one per RT with
/// independent blend), which driver/src/v3d/v3d_job.c fills from
/// `V3dJobState::rt_colormask`. A job manager's Mali does: one Blend
/// descriptor a target ([`backend::state_per_target`]). The other back ends
/// key a shader variant per target and read neither field.
fn per_target_mask() -> bool {
    cfg!(feature = "gpu-v3d") || backend::state_per_target()
}

/// Does the back end take a blend enable per render target? The V3D 4.2
/// does: its BLEND_ENABLES packet is a mask of the RTs that blend (Mesa's
/// v3d_packet.xml "Blend Enables", field "Mask", 8 bits; v3dx_emit.c:525-568
/// emits `v3d->blend->blend_enables`, which v3d_create_blend_state,
/// v3dx_state.c:148-156, builds per RT over an independent blend state), and
/// `state::job_state` (`rt_masks`) leaves the integer and 32F targets out
/// of `V3dJobState::rt_blend_mask` (driver/src/v3d/v3d_job.c emit_blend).
/// BLEND_CFG stays one blend state for the RTs that blend. The V3D 7.1
/// build (`gpu-v3d71`, which implies `gpu-v3d`) gives every target the same
/// enable (src/v3d/glue71.rs `draw_state`) and is not one. A job manager's
/// Mali does ([`backend::state_per_target`]). The other back
/// ends blend through a shader variant or one pixel-engine state and read
/// neither field.
fn per_target_blend_enable() -> bool {
    cfg!(all(feature = "gpu-v3d", not(feature = "gpu-v3d71"))) || backend::state_per_target()
}

/// Does the draw blend any target while glEnable(GL_BLEND) is on? An
/// integer target never blends (ES 3.0 4.1.8). With one blend enable for
/// every target the frame target (target 0) answers for all, as before;
/// with one per target ([`per_target_blend_enable`]) any written non-integer
/// target does, so an integer target 0 beside an RGBA8 target 1 leaves
/// target 1 blended (the back end drops target 0's enable). Target 0 counts
/// by its format alone, as before, so a one-target draw answers what it did.
fn draw_blends_a_target(d: &GlesDraw) -> bool {
    if !per_target_blend_enable() {
        return !gles_surf_is_integer(d.target_format);
    }
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    !gles_surf_is_integer(d.target_format)
        || d.targets[1..n].iter().any(|t| t.gpu != 0 && !gles_surf_is_integer(t.format))
}

/// [`per_target_masks`] has logged its refusal (one line, not one per
/// draw).
static REFUSED_UNEVEN_BLEND: Global<bool> = Global::new(false);

/// A draw into several colour targets whose masks differ, on a back end with
/// a mask per target ([`per_target_mask`]). Each target writes the
/// application's mask `app` limited to its own channels: an R or RG integer
/// texture drawn as the four-channel surface of its store has only the
/// format's ([`framebuffer::fb_target_channel_mask_n`]), every other target
/// all four. `d.color_mask` is the frame target's (target 0). Where another
/// written target's mask differs (an R8I texture beside an RGBA8
/// renderbuffer, every channel on), the draw carries every target's own mask
/// (`per_target_mask`, `target_color_mask`); where all agree, nothing is set
/// and every target takes `color_mask`, as before.
///
/// ES 3.0 4.1.8 ignores blending for an integer target only. The V3D 4.2
/// has a blend enable per RT ([`per_target_blend_enable`]): a draw with
/// uneven masks, glEnable(GL_BLEND) on and both integer and non-integer
/// targets is taken, the integer RTs left out of BLEND_ENABLES and the
/// others blended with the one BLEND_CFG. A back end with one blend enable
/// for every RT (the V3D 7.1 build) would blend the integer store, or not
/// blend the other target: there the draw is refused by name with
/// GL_INVALID_OPERATION, as every uneven draw was before the V3D took a
/// mask per RT.
fn per_target_masks(c: &GlContext, d: &mut GlesDraw, app: u8) -> Result<(), DrawError> {
    let lead = d.targets[0].out_shift;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let mut masks = [0u8; GLES_MAX_TARGETS];
    masks[0] = d.color_mask;
    let (mut uneven, mut int, mut other) = (false, false, false);
    for (i, t) in d.targets[..n].iter().enumerate() {
        if t.gpu == 0 {
            continue;
        }
        if gles_surf_is_integer(t.format) {
            int = true;
        } else {
            other = true;
        }
        if i == 0 {
            continue;
        }
        masks[i] = app & framebuffer::fb_target_channel_mask_n(c, lead + i as u8);
        uneven |= masks[i] != d.color_mask;
    }
    if !uneven {
        return Ok(());
    }
    if c.blend && int && other && !per_target_blend_enable() {
        // SAFETY: single-threaded by contract; no other reference is live.
        let reported = unsafe { REFUSED_UNEVEN_BLEND.get() };
        if !*reported {
            *reported = true;
            glog!(
                "draw refused: colour masks {:#x?} per draw buffer (an R or RG integer texture writes only its \
                 format's channels) under glEnable(GL_BLEND) with integer and non-integer targets, and this back \
                 end has one blend enable for every target",
                &masks[..n]
            );
        }
        return Err((GL_INVALID_OPERATION, "per_target_masks"));
    }
    d.per_target_mask = true;
    d.target_color_mask = masks;
    Ok(())
}

/// The draw's colour targets, built from the glDrawBuffers mapping (ES 3.0
/// 4.2.1): slot i is draw buffer i, which writes attachment i or nothing.
/// Each written slot carries its attachment's memory, size and format.
///
/// The list starts at the first slot that writes: glDrawBuffers({GL_NONE,
/// ATT1}) is one target, attachment 1, with `targets[0].out_shift` 1 saying
/// that target `k` takes fragment output `k + 1`. The frame's own target
/// (`target_*`) is that target, not attachment 0, which the draw does not
/// write; `framebuffer::frame_attachment` is the one question both asks, so
/// the frame target is that attachment's own storage, pitch, format and
/// alpha width, resolved by resolve_target and set_target_format before
/// this. A back end that cannot move the outputs refuses a draw with a
/// non-zero shift by name; none draws it into attachment 0 (review R-09).
///
/// A slot with no target past the first one (a GL_NONE draw buffer, or no
/// attachment) is kept as `gpu` 0 and the walk goes on: glDrawBuffers(ATT0,
/// NONE, ATT2) draws into attachment 2 at target 2. `num_targets` is the
/// highest target with a memory, plus one. A backend must skip a `gpu` 0
/// target past the first: it takes the fragment output of that slot and
/// stores it nowhere.
///
/// When no slot writes at all the colour mask is zero instead
/// ([`framebuffer::colour_writes_off`]) and slot 0 keeps its memory. Slot 0
/// keeps its attachment with `gpu` 0 in the other nothing-writes case:
/// draw buffer 0 names GL_NONE, some attachment 1.. is attached (so
/// [`framebuffer::colour_writes_off`] is false) yet none of them has the
/// image or colour-renderable storage [`framebuffer::fb_target_n`] needs,
/// so `frame_attachment` stayed 0 and the frame's own target is not written
/// either — the same `gpu` 0 slot this case had before.
fn resolve_targets(c: &GlContext, d: &mut GlesDraw) {
    let shift = framebuffer::frame_attachment(c);
    let lead = shift as usize;
    d.num_targets = 1;
    d.targets[0] =
        GlesDrawTarget { gpu: d.target_gpu, w: d.target_w, h: d.target_h, format: d.target_format, out_shift: shift };
    d.target_cpus = [core::ptr::null_mut(); GLES_MAX_TARGETS];
    d.target_cpus[0] = d.target_cpu;
    d.target_pitches = [0; GLES_MAX_TARGETS];
    d.target_pitches[0] = d.target_pitch;
    d.target_tiled = 0;
    d.target_layers = [0; GLES_MAX_TARGETS];
    if shift == 0 && framebuffer::draw_buffer0_none(c) && !framebuffer::colour_writes_off(c) {
        d.targets[0].gpu = 0;
        d.target_cpus[0] = core::ptr::null_mut();
    }
    for i in 1..GLES_MAX_TARGETS - lead {
        d.targets[i] = GlesDrawTarget::ZERO;
        if let Some((gpu, w, h, format)) = framebuffer::fb_target_n(c, (i + lead) as u8) {
            d.targets[i] = GlesDrawTarget { gpu, w, h, format, out_shift: 0 };
            d.target_cpus[i] = framebuffer::fb_target_cpu_n(c, (i + lead) as u8);
            d.target_pitches[i] = framebuffer::fb_target_pitch_n(c, (i + lead) as u8);
            d.num_targets = i as u8 + 1;
        }
    }
    /* the targets that are levels of an owned layout (hooks::owned_layout) */
    for i in 0..usize::from(d.num_targets) {
        if d.targets[i].gpu != 0 && framebuffer::attachment_owned_n(c, (i + lead) as u8) {
            d.target_tiled |= 1 << i;
            d.target_layers[i] = framebuffer::attachment_owned_layers_n(c, (i + lead) as u8);
        }
    }
    /* ...and the render resource of an image in linear rows, or the image
     * of a default surface's samples (resolve_target) */
    if d.target_resolve_gpu != 0 && d.targets[0].gpu != 0 {
        d.target_tiled |= 1;
        d.target_layers[0] = 1;
    }
    resolve_target_identity(c, d, lead);
    resolve_target_alpha_bits(c, d, lead);
}

/// `GlesDraw::target_alpha_bits_rt`: the alpha width of the GL format behind
/// each colour target the list holds (target `k` is attachment `k + lead`,
/// [`framebuffer::fb_target_alpha_bits_n`]), 0 for one without alpha (an
/// RGB8 renderbuffer, a GL_RGB texture). `[0]` is `target_alpha_bits`, which
/// set_target_format resolved for the same attachment; a slot with no memory
/// keeps 8, the width every back end assumed before the field.
fn resolve_target_alpha_bits(c: &GlContext, d: &mut GlesDraw, lead: usize) {
    d.target_alpha_bits_rt = [8; GLES_MAX_TARGETS];
    d.target_alpha_bits_rt[0] = d.target_alpha_bits;
    for k in 1..GLES_MAX_TARGETS - lead {
        if d.targets[k].gpu != 0 {
            d.target_alpha_bits_rt[k] = framebuffer::fb_target_alpha_bits_n(c, (k + lead) as u8);
        }
    }
}

/// `GlesDraw::target_id` / `target_gen` and their per-target arrays: the GL
/// object of each colour target the list holds (target `k` is attachment
/// `k + lead`), 0 for a slot with no memory, the window and a texture
/// ([`framebuffer::fb_target_identity`]). The back end keys a 4x
/// renderbuffer's samples by them (docs/notes/es3-msaa-renderbuffers.md (b)5).
fn resolve_target_identity(c: &GlContext, d: &mut GlesDraw, lead: usize) {
    (d.target_ids, d.target_gens) = ([0; GLES_MAX_TARGETS], [0; GLES_MAX_TARGETS]);
    for k in 0..GLES_MAX_TARGETS - lead {
        if d.targets[k].gpu != 0 {
            (d.target_ids[k], d.target_gens[k]) = framebuffer::fb_target_identity(c, (k + lead) as u8);
        }
    }
    (d.target_id, d.target_gen) = (d.target_ids[0], d.target_gens[0]);
}

/// The kept records of [`TargetRecord`]: a framebuffer has the slot of its
/// name modulo the count, so a frame that goes back and forth between a few
/// framebuffers keeps one each.
const KEPT_TARGETS: usize = 4;

macro_rules! target_record {
    ($($field:ident: $ty:ty),* $(,)?) => {
        /// What a draw takes from the bound framebuffer alone, resolved once
        /// and reused by the draws after it while the target stamp stands
        /// ([`resolve_draw_target`]): the fields of `GlesDraw` that
        /// [`resolve_target`], [`set_target_format`], [`resolve_targets`] and
        /// [`resolve_ds_identity`] fill, and the sample count.
        struct TargetRecord {
            /// The framebuffer, the context's pool slot and the stamp
            /// ([`context::target_stamp`]) the record holds for.
            fb: GLuint,
            ctx: u8,
            stamp: u64,
            /// The storage each target renders into, which every draw stamps
            /// ([`framebuffer::stamp_target_use`]).
            storage: [Option<framebuffer::MemLoc>; GLES_MAX_TARGETS],
            $($field: $ty,)*
        }

        impl TargetRecord {
            fn of(c: &GlContext, stamp: u64, d: &GlesDraw) -> TargetRecord {
                let lead = d.targets[0].out_shift;
                TargetRecord {
                    fb: c.bound_framebuffer,
                    ctx: c.index,
                    stamp,
                    /* slot 0 is the frame's own target, stamped also where the
                     * draw does not write it (`gpu` 0) */
                    storage: core::array::from_fn(|k| {
                        let resolved = k == 0 || d.targets[k].gpu != 0;
                        resolved.then(|| framebuffer::target_storage_n(c, lead + k as u8)).flatten()
                    }),
                    $($field: d.$field,)*
                }
            }

            fn put(&self, d: &mut GlesDraw) {
                $(d.$field = self.$field;)*
            }
        }
    };
}

target_record! {
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    target_pitch: u32,
    target_cpu: *mut c_void,
    target_format: u8,
    target_alpha_bits: u8,
    samples: u8,
    num_targets: u8,
    targets: [GlesDrawTarget; GLES_MAX_TARGETS],
    target_cpus: [*mut c_void; GLES_MAX_TARGETS],
    target_pitches: [u32; GLES_MAX_TARGETS],
    target_tiled: u8,
    target_layers: [u32; GLES_MAX_TARGETS],
    target_id: u32,
    target_gen: u32,
    target_ids: [u32; GLES_MAX_TARGETS],
    target_gens: [u32; GLES_MAX_TARGETS],
    target_alpha_bits_rt: [u8; GLES_MAX_TARGETS],
    ds_persist: bool,
    ds_id: u32,
    depth_id: u32,
    depth_gen: u32,
    stencil_id: u32,
    stencil_gen: u32,
    ds_w: u32,
    ds_h: u32,
    depth_owned_gpu: u64,
    depth_owned_pitch: u32,
    target_resolve_gpu: u64,
    target_resolve_pitch: u32,
}

static KEPT: Global<[Option<TargetRecord>; KEPT_TARGETS]> = Global::new([const { None }; KEPT_TARGETS]);

/// The targets of an application's draw into the bound framebuffer: the
/// record kept for it while nothing it was resolved from has changed
/// ([`context::targets_changed`] lists what can), else resolved and kept.
/// A framebuffer that is incomplete or that the back end cannot render into
/// is never kept, so its error is found by every draw. What belongs to the
/// draw and not to the framebuffer is done either way: the attachments take
/// the pixel engine's order, and their storage is stamped with the kick.
/// (Depth's part of that is [`prepare_ds_images`], later in the build.)
fn resolve_draw_target(c: &mut GlContext, d: &mut GlesDraw) -> Result<(), DrawError> {
    let stamp = context::target_stamp();
    // SAFETY: single-threaded by contract; no other reference is live.
    let slot = unsafe { &mut KEPT.get()[c.bound_framebuffer as usize % KEPT_TARGETS] };
    if let Some(r) = slot.as_ref().filter(|r| (r.stamp, r.fb, r.ctx) == (stamp, c.bound_framebuffer, c.index)) {
        framebuffer::take_pe_order_targets(c);
        for loc in r.storage.into_iter().flatten() {
            framebuffer::stamp_target_use(c, loc);
        }
        r.put(d);
        if c.bound_framebuffer == 0 {
            /* the window's is a field of the context, no walk to save */
            d.samples = c.default_samples;
        }
        return Ok(());
    }
    resolve_target(c, d)?;
    set_target_format(c, d);
    d.samples = framebuffer::draw_samples(c);
    resolve_targets(c, d);
    refuse_undrawable_targets(d, 0)?;
    resolve_ds_identity(c, d);
    *slot = Some(TargetRecord::of(c, stamp, d));
    Ok(())
}

/// A clear's target mask (bit k = draw buffer k, [`clear_target_mask`]) as
/// the targets of the draw list it: the bits move down by the leading draw
/// buffers the list dropped (`GlesDrawTarget::out_shift`). A mask that names
/// only dropped draw buffers touches nothing (bit 7).
fn dense_target_mask(d: &GlesDraw, mask: u8) -> u8 {
    let shift = d.targets[0].out_shift;
    if shift == 0 || mask == 0 || mask == 0x80 {
        return mask;
    }
    match mask >> shift {
        0 => 0x80,
        m => m,
    }
}

/* ---- glClear, with the scissor box and the write masks ---------------------
 *
 * GL applies the same state to a clear that it applies to a draw: the colour
 * mask, the depth mask and the stencil write mask each say what the clear may
 * change, and the scissor box says where. The backend's background object can
 * do none of that -- it covers the whole target and writes every channel -- so
 * a clear that needs any of it goes through `GlesDraw::clear_quad`, a
 * full-screen quad the backend draws in sequence with the frame's other
 * objects.
 *
 * Three of the four are free: a buffer whose mask is entirely off is simply
 * not cleared, and the quad carries the scissor and the stencil write mask.
 * The fourth, a colour mask with some channels on and some off, travels in
 * `GlesDraw::clear_color_mask` and is the backend's to apply. The GC7000
 * writes it into the pixel engine's component mask, as it does for a draw
 * (measured on the i.MX8MP: gl_test 102). The
 * PowerVR has no per-channel write mask (Mesa's pvr lowers one into the
 * fragment shader too, docs/gpu-recipes/blending_recipe.md): it draws the
 * clear with the masked clear program for the mask (`pvr::backend`,
 * `CLEAR_MASKED`), and turns a partially masked background clear -- alone or
 * fused into a draw -- into that quad before the draw (measured on the
 * AM62P: dEQP color_clear 19/19). Every backend that draws applies the
 * mask. */
#[derive(Default, Clone, Copy)]
struct ClearPlan {
    /// The buffers this clear still changes.
    color: bool,
    /// The channels the colour clear may write (glColorMask at the glClear).
    color_mask: u8,
    depth: bool,
    stencil: bool,
    stencil_write_mask: u8,
    /// The background object cannot do it: draw a quad instead.
    quad: bool,
    scissor: bool,
    scissor_rect: [GLint; 4],
}

/// The colour channels glColorMask lets a clear write (bit 0 = R .. 3 = A).
fn clear_color_mask(c: &GlContext) -> u8 {
    if framebuffer::colour_writes_off(c) {
        return 0; /* no draw buffer: the colour buffer is not cleared */
    }
    let mut m = 0u8;
    for (i, v) in c.color_writemask.iter().enumerate() {
        if *v != 0.0 {
            m |= 1u8 << i;
        }
    }
    m
}

/// What the pending clear still does against a target of `w` x `h`, or `None`
/// when it does nothing at all.
fn plan_clear(
    pc: &PendingClear,
    (w, h, has_color): (u32, u32, bool),
    has_depth: bool,
    has_stencil: bool,
) -> Option<ClearPlan> {
    /* every one of these is the state at the glClear, not the state now:
     * see `PendingClear::state` */
    let cmask = pc.state.color_mask;
    let mut cp = ClearPlan { stencil_write_mask: pc.state.stencil_write_mask, ..Default::default() };

    /* A buffer the framebuffer does not have is not cleared: ES 2.0 4.2.3
     * clears "the buffers currently enabled for color, depth and stencil
     * writing", and a framebuffer object has each only where something is
     * attached. The target keeps a depth/stencil of its own regardless, so
     * without this a glClear(GL_DEPTH_BUFFER_BIT) on a colour-only FBO wrote
     * a buffer GL says is not there -- and emitted a kick to do it. */
    cp.color = pc.color && cmask != 0 && has_color;
    cp.color_mask = if cp.color { cmask } else { 0 };
    cp.depth = pc.depth && pc.state.depth_mask && has_depth;
    cp.stencil = pc.stencil && cp.stencil_write_mask != 0 && has_stencil;
    if !cp.color && !cp.depth && !cp.stencil {
        return None;
    }
    if let Some(box_) = pc.state.scissor {
        let (x0, y0) = (box_[0], box_[1]);
        if box_[2] <= 0 || box_[3] <= 0 {
            return None; /* an empty box clears nothing */
        }
        let (x1, y1) = (x0.saturating_add(box_[2]), y0.saturating_add(box_[3]));
        /* a box that holds the whole target is the same as no scissor, and
         * the background object is the cheaper way to do it */
        if x0 > 0 || y0 > 0 || x1 < w as GLint || y1 < h as GLint {
            cp.quad = true;
            cp.scissor = true;
            cp.scissor_rect = [x0, y0, box_[2], box_[3]];
        }
    }
    if cp.stencil && cp.stencil_write_mask != 0xff {
        cp.quad = true; /* only some stencil bits may change */
    }
    Some(cp)
}

/// Is a whole clear of this back end clipped to the smallest colour target
/// while the depth/stencil image may be larger? The GC7000 has one scissor
/// and clip for every target and the depth surface, and its plane cache takes
/// a background clear for one of the whole plane. So there a depth or stencil
/// clear that leaves part of the image alone is a clear quad
/// ([`plan_bound_clear`]), which every path treats as a partial write.
const DS_CLEAR_CLIPPED_TO_COLOUR: bool = cfg!(feature = "gpu-vivante");

/// Is the depth or stencil image of the bound framebuffer object larger than
/// the area a clear of it covers: the frame target's `w` x `h` cut to the
/// framebuffer's size ([`framebuffer::fb_extent`])? Never for the window.
fn clear_misses_ds(c: &GlContext, (w, h): (u32, u32)) -> bool {
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer).filter(|_| c.bound_framebuffer != 0) else {
        return false;
    };
    let (w, h) = framebuffer::fb_extent(c, fb).map_or((w, h), |(ew, eh)| (w.min(ew), h.min(eh)));
    [&fb.depth, &fb.stencil].into_iter().any(|a| {
        let (_, _, dw, dh) = ds_identity(c, a);
        dw > w || dh > h
    })
}

/// [`plan_clear`] for the bound framebuffer: a depth or stencil clear that
/// does not reach the whole image is a quad where the back end needs it
/// ([`DS_CLEAR_CLIPPED_TO_COLOUR`]).
fn plan_bound_clear(
    c: &GlContext,
    pc: &PendingClear,
    size: (u32, u32, bool),
    has_depth: bool,
    has_stencil: bool,
) -> Option<ClearPlan> {
    let mut cp = plan_clear(pc, size, has_depth, has_stencil)?;
    if DS_CLEAR_CLIPPED_TO_COLOUR && (cp.depth || cp.stencil) && !cp.quad {
        cp.quad = clear_misses_ds(c, (size.0, size.1));
    }
    Some(cp)
}

/// Does the back end's colour clear of an R or RG integer texture drawn as
/// the four-channel surface of its store need the GL core to narrow the
/// clear value? The V3D's clear writes all four channels of the store, the
/// TLB clear from `GlesDraw::clear_rgba`'s four words (`v3d::state::
/// clear_words`) and the clear quad from the same four, so the GL core hands
/// it the format's channels and 0 (G, B) and 1 (A) in the others
/// ([`clear_channel_groups`]), and a job manager's Mali clears a target
/// whole alike ([`backend::state_per_target`]). The PowerVR and the GC7000
/// get the values as before.
fn narrow_int_clear() -> bool {
    cfg!(feature = "gpu-v3d") || backend::state_per_target()
}

/// A clear fused into a draw has found targets in several channel groups
/// ([`clear_channel_groups`]) and logged its refusal (one line, not one per
/// clear). The draw entry points split such a clear before the draw
/// ([`settle_split_clear`]), so this is the named answer for one that reached
/// the draw unsplit, not a path a glClear is expected to take.
static REFUSED_UNEVEN_CLEAR: Global<bool> = Global::new(false);

/// One pass of a colour clear: targets that take the same value
/// ([`clear_channel_groups`]).
#[derive(Clone, Copy, Debug)]
struct ClearGroup {
    /// The channels (bit 0 R .. 3 A) that keep the application's values.
    channels: u8,
    /// The targets, as `GlesDraw::clear_target_mask`.
    targets: u8,
    /// The clear alpha as these targets' formats hold it; `None`: the frame
    /// target's width decides, as for a clear of one pass
    /// ([`apply_clear_plan`]).
    alpha: Option<f32>,
}

/// The colour clear's passes: the first `.1` entries.
type ClearGroups = ([ClearGroup; GLES_MAX_TARGETS], usize);

/// The colour clear `cp` of value `rgba` grouped into passes, one for each
/// value its targets take. `mask` is the clear's target mask as targets of
/// the draw's dense list (0: every target).
///
/// The alpha: each target takes the clear's alpha as its own format holds it
/// (ES 3.0 4.2.3; `GlesDraw::target_alpha_bits_rt`), 1 for a frame target
/// that has none. So RGB8 at target 0 beside RGBA8 is two passes for a clear
/// alpha of 0.25, and one for an alpha of 1 or under a colour mask that
/// leaves alpha out. A later target without alpha asks for no pass of its
/// own: the back end keeps its alpha at 1 from its width of 0, whatever the
/// clear's is. An integer target's value is raw integer bits and is not
/// rounded.
///
/// The channels, on a back end that narrows ([`narrow_int_clear`]):
/// Every cleared integer target takes the format's channels of its
/// attachment ([`framebuffer::fb_target_channel_mask_n`]), every other target
/// all four; the channels outside them are given 0 (G, B) and 1 (A)
/// ([`apply_clear_plan`]).
///
/// One group (one target, or every target agrees) has the clear's own mask
/// unchanged: the clear is one pass, as it always was. The clear has one
/// value for every target (`clear_rgba`), so targets that disagree (an R8I
/// texture beside an RGBA8 renderbuffer under glClear) are several groups,
/// each with the dense target mask of its own targets: the clear is emitted
/// once per group ([`emit_pending_clear`]), as a run of glClearBuffer calls
/// would be. A target is in one group, so there are never more than
/// [`GLES_MAX_TARGETS`].
fn clear_channel_groups(c: &GlContext, d: &GlesDraw, cp: &ClearPlan, rgba: [f32; 4], mask: u8) -> ClearGroups {
    let mut g = [ClearGroup { channels: 0xf, targets: mask, alpha: None }; GLES_MAX_TARGETS];
    if !cp.color || (!narrow_int_clear() && d.num_targets <= 1) {
        return (g, 1);
    }
    let lead = d.targets[0].out_shift;
    let mut n = 0;
    let count = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    for (i, t) in d.targets[..count].iter().enumerate() {
        if t.gpu == 0 || (mask != 0 && mask & (1u8 << i.min(7)) == 0) {
            continue;
        }
        /* ...and an R8, RG8 or RG16F texture held as RGBA8888 or RGBA16F
         * (`framebuffer::narrow_color_channels`): green and blue alone are
         * narrowed there, and 0 is the same word as a float and as a raw
         * integer. (An RG32F texture's mask lacks alpha, whose 1 is a raw
         * integer below: it is left as it was.) */
        let narrows = gles_surf_is_integer(t.format) || matches!(t.format, GLES_SURF_RGBA8888 | GLES_SURF_RGBA16F);
        let channels =
            if narrow_int_clear() && narrows { framebuffer::fb_target_channel_mask_n(c, lead + i as u8) } else { 0xf };
        let alpha = if cp.color_mask & 0x8 == 0 {
            None /* no target's alpha is cleared */
        } else if gles_surf_is_integer(t.format) {
            Some(rgba[3])
        } else {
            Some(framebuffer::quantise_unorm(rgba[3], d.target_alpha_bits_rt[i]))
        };
        let any_alpha = i != 0 && d.target_alpha_bits_rt[i] == 0;
        let same = |p: &ClearGroup| {
            p.channels == channels && (any_alpha || p.alpha.map(f32::to_bits) == alpha.map(f32::to_bits))
        };
        match g[..n].iter().position(same) {
            Some(k) => g[k].targets |= 1u8 << i,
            None => {
                g[n] = ClearGroup { channels, targets: 1u8 << i, alpha };
                n += 1;
            }
        }
    }
    if n <= 1 {
        let channels = if n == 1 { g[0].channels } else { 0xf };
        return ([ClearGroup { channels, targets: mask, alpha: None }; GLES_MAX_TARGETS], 1);
    }
    (g, n)
}

/// Fill the clear fields of a draw from the plan (and clear the pending one).
/// `group`: this pass's targets and value ([`clear_channel_groups`]); the
/// channels outside `ClearGroup::channels` are given 0 (G, B) and 1 (A).
fn apply_clear_plan(d: &mut GlesDraw, cp: &ClearPlan, pc: &mut PendingClear, group: ClearGroup) {
    let ClearGroup { channels, targets: target_mask, alpha } = group;
    d.do_clear = cp.color;
    d.clear_color_mask = cp.color_mask;
    /* The clear's target mask as targets of the draw's dense list: the same
     * shift resolve_targets applied (`dense_target_mask`), so "the clear
     * names the frame target" means the same thing here as there. */
    d.clear_target_mask = if cp.color { target_mask } else { 0 };
    d.clear_rgba = if cp.color { pc.rgba } else { [0.0; 4] };
    /* an R or RG integer texture in a four-channel store: the channels its
     * format lacks hold 0, 0, 1 (ES 3.0 4.3.2), as raw integer bits */
    if cp.color && channels & 0xf != 0xf {
        for (k, v) in d.clear_rgba.iter_mut().enumerate() {
            if channels & (1u8 << k) == 0 {
                *v = f32::from_bits(u32::from(k == 3));
            }
        }
    }
    /* A clear writes a value the target's format can hold. Only alpha is
     * rounded here: the colour channels of a narrow format (RGB565, RGBA4)
     * differ from the full-precision value by less than a step, which is
     * inside every tolerance, but alpha is 1 bit in RGB5_A1 and absent in
     * GL_RGB / GL_RGB565, where GL says the buffer reads 1 -- a whole-image
     * difference, not a rounding one. */
    /* (an integer target's clear is raw integer bits, not a colour; the
     * format and alpha bits are the frame target's own, so a clear of
     * another draw buffer keeps its own). One of several passes has the
     * alpha its own targets hold, whichever they are. */
    if let Some(a) = alpha {
        if channels & 0x8 != 0 {
            d.clear_rgba[3] = a;
        }
    } else if !gles_surf_is_integer(d.target_format) && (target_mask == 0 || target_mask & 1 != 0) {
        d.clear_rgba[3] = framebuffer::quantise_unorm(d.clear_rgba[3], d.target_alpha_bits);
    }
    d.do_clear_depth = cp.depth;
    d.clear_depth = if cp.depth { pc.depth_value } else { 1.0 };
    d.do_clear_stencil = cp.stencil;
    d.clear_stencil = if cp.stencil { pc.stencil_value } else { 0 };
    d.clear_stencil_write_mask = if cp.stencil { cp.stencil_write_mask } else { 0 };
    pc.color = false;
    pc.depth = false;
    pc.stencil = false;
}

/// Move the pending depth/stencil clears (glClear bits) into the draw.
fn take_pending_ds_clears(d: &mut GlesDraw, pc: &mut PendingClear, (has_depth, has_stencil): (bool, bool)) {
    d.do_clear_depth = pc.depth && has_depth;
    d.clear_depth = if d.do_clear_depth { pc.depth_value } else { 1.0 };
    pc.depth = false;
    d.do_clear_stencil = pc.stencil && has_stencil;
    d.clear_stencil = if d.do_clear_stencil { pc.stencil_value } else { 0 };
    pc.stencil = false;
}

/// Which depth/stencil buffer the target keeps across kicks: each window
/// surface owns one (identified by its buffer's address, `ds_window_id`, bit 31
/// set so it never collides with an FBO id: an application double-buffering through two
/// window surfaces must not share one depth/stencil between them); an FBO has
/// one when a depth or stencil renderbuffer is attached (named by those
/// renderbuffers, so FBOs sharing them share it). A function of the
/// framebuffer alone; what each draw does to the images is
/// [`prepare_ds_images`].
fn resolve_ds_identity(c: &GlContext, d: &mut GlesDraw) {
    d.ds_persist = false;
    d.ds_id = 0;
    (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen, d.ds_w, d.ds_h) = (0, 0, 0, 0, 0, 0);
    (d.depth_owned_gpu, d.depth_owned_pitch) = (0, 0);
    if c.bound_framebuffer == 0 {
        d.ds_persist = true;
        /* the surface's rows, not `target_gpu`: that is the image of the
         * samples for a multisampled surface that keeps one (resolve_target) */
        d.ds_id = super::context::ds_window_id(c.default_surface.gpu);
        /* the window surface's own D24S8: one object for both */
        (d.depth_id, d.stencil_id) = (d.ds_id, d.ds_id);
        (d.ds_w, d.ds_h) = (d.target_w, d.target_h);
        /* ...or, where the back end owns its layout, the storage the EGL
         * surface holds: tested and written in place, no plane of the back
         * end's */
        if let Some((gpu, pitch)) = framebuffer::window_depth_place(c) {
            (d.depth_owned_gpu, d.depth_owned_pitch) = (gpu, pitch);
        }
        return;
    }
    if let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) {
        let depth = ds_identity(c, &fb.depth);
        let stencil = ds_identity(c, &fb.stencil);
        (d.depth_id, d.depth_gen) = (depth.0, depth.1);
        (d.stencil_id, d.stencil_gen) = (stencil.0, stencil.1);
        let size = if depth.0 != 0 { (depth.2, depth.3) } else { (stencil.2, stencil.3) };
        (d.ds_w, d.ds_h) = size;
    }
    let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);
    if let Some((depth, stencil)) = c.framebuffer_ref(c.bound_framebuffer).map(|fb| (fb.depth, fb.stencil)) {
        if has_depth || has_stencil {
            d.ds_persist = true;
            d.ds_id = ds_pair_id(&depth, &stencil);
        }
        let image = if has_depth { depth } else { stencil };
        if let Some((gpu, pitch)) = framebuffer::depth_owned_place(c, &image) {
            (d.depth_owned_gpu, d.depth_owned_pitch) = (gpu, pitch);
        }
    }
}

/// [`resolve_ds_identity`] and [`prepare_ds_images`], for a clear.
fn resolve_ds_storage(c: &mut GlContext, d: &mut GlesDraw) {
    resolve_ds_identity(c, d);
    prepare_ds_images(c, d);
}

/// Before each draw or clear into the depth and stencil attachments that
/// [`resolve_ds_identity`] named in `d`: their images are stamped, and a
/// depth texture's plane made to hold the image drawn. Nothing for the
/// window.
fn prepare_ds_images(c: &mut GlContext, d: &mut GlesDraw) {
    (d.depth_texels, d.depth_texels_pitch, d.depth_texels_unorm24) = (core::ptr::null(), 0, false);
    if c.bound_framebuffer == 0 {
        return;
    }
    let (has_depth, _) = framebuffer::fb_target_depth_stencil(c);
    if let Some((depth, stencil)) = c.framebuffer_ref(c.bound_framebuffer).map(|fb| (fb.depth, fb.stencil)) {
        /* a depth texture's depth reaches its texels only when it is next
         * read (texture::resolve_depth), from this stamp */
        /* an image of a depth texture whose layout the back end owns is
         * the depth/stencil surface itself: the PE tests and writes it in
         * place, so there is no plane to switch, seed or resolve
         * (`GlesDraw::depth_owned_gpu`); the stamp still says which kick
         * rendered it, so a CPU read waits for that kick. So is an owned
         * depth or stencil renderbuffer. With no depth attachment the
         * surface is the stencil attachment's (a D24S8 image whose depth no
         * draw tests or writes) */
        let image = if has_depth { depth } else { stencil };
        if d.depth_owned_gpu != 0 {
            framebuffer::stamp_depth_target(c, &image);
            super::texture::stamp_depth_layer(c, &image);
        } else if has_depth {
            /* the plane holds one image of the texture: another face, layer
             * or level drawn before goes into its own rows first, and this
             * one is seeded from its rows (docs/notes/blit-depth-layers.md (b)) */
            super::texture::depth_image_switch(c, &depth, whole_depth_clear(d));
            framebuffer::stamp_depth_target(c, &depth);
            super::texture::stamp_depth_layer(c, &depth);
            /* depth the CPU wrote into a depth texture since its plane
             * matched it goes into the plane before this draw, unless the
             * draw clears the whole plane first (`submit_draw`) */
            if !whole_depth_clear(d) {
                (d.depth_texels, d.depth_texels_pitch, d.depth_texels_unorm24) = super::texture::depth_seed(c, &depth);
            }
        }
    }
}

/// `GlesDraw::ds_id` of a framebuffer object: the depth attachment's half in
/// bits 30..16, the stencil's in bits 14..0, each the object's name with
/// bit 14 set for a texture. Names are slot indices (below MAX_TEXTURES and
/// MAX_RENDERBUFFERS), so a half never reaches its type bit, and bit 31 stays
/// the window surface's. Without the type bit a depth-stencil texture and a
/// D24S8 renderbuffer of the same name number, each on both points of its
/// own framebuffer, had one id, and the PowerVR kept both in one packed
/// buffer (DS_PACKED is keyed by this id).
fn ds_pair_id(depth: &super::context::GlAttachment, stencil: &super::context::GlAttachment) -> u32 {
    const _: () = assert!(super::context::MAX_TEXTURES <= 0x4000 && super::context::MAX_RENDERBUFFERS <= 0x4000);
    let half = |a: &super::context::GlAttachment| {
        (a.name & 0x3fff) | if a.type_ == GL_TEXTURE && a.name != 0 { 0x4000 } else { 0 }
    };
    (half(depth) << 16) | half(stencil)
}

/// (id, gen, w, h) of the object at a depth or stencil attachment point
/// (`GlesDraw::depth_id`): its serial, bit 30 for a texture; 0 for none.
fn ds_identity(c: &GlContext, a: &super::context::GlAttachment) -> (u32, u32, u32, u32) {
    match a.type_ {
        GL_RENDERBUFFER => c.renderbuffer_ref(a.name).map_or((0, 0, 0, 0), |rb| {
            (super::context::ds_object_id(rb.serial, false), rb.storage_gen, rb.width, rb.height)
        }),
        GL_TEXTURE => c.texture_ref(a.name).map_or((0, 0, 0, 0), |t| {
            let (w, h) = ((t.width >> a.level).max(1), (t.height >> a.level).max(1));
            (super::context::ds_object_id(t.serial, true), t.storage_gen, w, h)
        }),
        _ => (0, 0, 0, 0),
    }
}

/// Emit a clear-only kick for the pending clear, to the framebuffer bound
/// now. `with_ds`: also for a depth/stencil-only clear (which otherwise waits
/// for the next draw to that target). `quiet`: a target that cannot be
/// resolved drops the clear without raising GL_INVALID_FRAMEBUFFER_OPERATION.
fn emit_pending_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32, with_ds: bool, quiet: bool) {
    let _stamps = DrawStampScope::open();
    let pc = pending_clear_of(c);
    if !pc.color && !(with_ds && (pc.depth || pc.stencil)) {
        return;
    }
    if osal::ops().is_none() {
        pc.color = false;
        return;
    }

    d.reset();
    if let Err((e, func)) = resolve_target(c, d) {
        if !quiet {
            c.set_error(e, func);
        }
        pc.color = false;
        if with_ds {
            pc.depth = false;
            pc.stencil = false;
        }
        return;
    }
    set_target_format(c, d);
    d.samples = super::framebuffer::draw_samples(c);
    set_sample_state(c, d);
    resolve_targets(c, d); /* a clear opens the frame: it decides its attachments */
    if pc.color {
        if let Err((e, func)) = refuse_undrawable_targets(d, dense_target_mask(d, pc.state.target_mask)) {
            if !quiet {
                c.set_error(e, func);
            }
            pc.color = false;
            if !(with_ds && (pc.depth || pc.stencil)) {
                return;
            }
        }
    }
    /* The write masks and the scissor box apply to a clear as they do to a
     * draw: a buffer whose mask is entirely off is not cleared, an empty
     * scissor box clears nothing, and anything narrower than the target goes
     * through the quad rather than the background object. */
    let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);
    let Some(cp) = plan_bound_clear(c, pc, (d.target_w, d.target_h, d.target_gpu != 0), has_depth, has_stencil) else {
        pc.color = false;
        if with_ds {
            pc.depth = false;
            pc.stencil = false;
        }
        return;
    };
    /* an R or RG integer texture's clear keeps its absent channels at 0, 0,
     * 1, and each target takes the clear alpha its format holds; targets
     * that take different values are cleared one pass per group, each naming
     * its own targets (`clear_channel_groups`). A clear of one group is the
     * one pass it always was. */
    let mask = dense_target_mask(d, pc.state.target_mask);
    let (groups, n) = clear_channel_groups(c, d, &cp, pc.rgba, mask);
    let base = *d;
    for (k, &group) in groups[..n].iter().enumerate() {
        let mut cp = cp;
        if k > 0 {
            /* the next group's pass: the same target, colour only (depth
             * and stencil went with the first) */
            *d = base;
            (cp.depth, cp.stencil) = (false, false);
        }
        let color = cp.color;
        apply_clear_plan(d, &cp, pc, group);
        d.clear_quad = cp.quad;
        d.scissor = cp.scissor;
        d.scissor_rect = cp.scissor_rect;
        d.stencil_write_mask = cp.stencil_write_mask;
        d.stencil_back_write_mask = cp.stencil_write_mask;
        resolve_ds_storage(c, d);
        /* A depth- or stencil-only clear must leave the colour buffer alone, so
         * the mask follows the colour clear rather than being opened up. */
        d.color_write = color;
        d.color_mask = if color { 0xf } else { 0x0 };
        d.flip_y = framebuffer::fb_flip_y(c);
        d.prim = GLES_PRIM_TRIANGLES;
        d.index_count = 0; /* clear-only kick, no geometry */
        d.viewport = c.viewport;
        /* The depth range matters here as much as the viewport: a backend that
         * clears with a quad puts it through the same viewport transform as
         * geometry, and a zeroed range is not "the default", it is a range of no
         * width. Left unset, the Vivante backend derived PA_VIEWPORT_SCALE_Z =
         * far - near = 0, which collapses every z to the offset, so a clear with
         * no draw behind it wrote depth 0 whatever value it was given. */
        d.depth_range = c.depth_range;

        submit_draw(c, reported, d, "the pending clear", None);
    }
}

/// A pending colour clear whose targets fall into several groups
/// ([`clear_channel_groups`]: an R or RG integer texture drawn as its wide
/// store beside a target that keeps other channels, or formats that hold
/// different alphas of the clear colour) cannot be fused into
/// one draw, which carries one clear value. It is emitted before the draw,
/// one pass per group with depth and stencil in the first
/// ([`emit_pending_clear`]), as [`settle_quad_clear`] does for a clear the
/// background object cannot carry out; the draw then has no clear to fuse.
/// A clear of one group is left for the draw as before. With no attachment
/// past the first there is one group, unless the back end narrows
/// ([`narrow_int_clear`]).
fn settle_split_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    if !pending_clear_of(c).color {
        return;
    }
    if !narrow_int_clear() && !(1..GLES_MAX_TARGETS as u8).any(|n| framebuffer::fb_target_n(c, n).is_some()) {
        return;
    }
    d.reset();
    if resolve_target(c, d).is_err() {
        return; /* the target is the draw's problem to report */
    }
    set_target_format(c, d);
    resolve_targets(c, d);
    let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);
    let pc = pending_clear_of(c);
    let split = plan_bound_clear(c, pc, (d.target_w, d.target_h, d.target_gpu != 0), has_depth, has_stencil)
        .is_some_and(|cp| clear_channel_groups(c, d, &cp, pc.rgba, dense_target_mask(d, pc.state.target_mask)).1 > 1);
    if split {
        emit_pending_clear(c, d, reported, true, false);
    }
}

/// A glClear applies to the framebuffer bound when it was called. A clear
/// still pending when the application has bound another framebuffer since
/// is emitted to its own target now (a clear-only kick, depth/stencil-only
/// clears included), so that the next draw neither fuses it into the wrong
/// target nor loses it. The binding is switched for the emission and put
/// back. glDeleteFramebuffers emits such a clear before the object goes
/// ([`flush_deleted_clear`]); one still pending for a framebuffer that is
/// gone is dropped (silently: there is no object left to report the error
/// against; a target that is merely incomplete still raises
/// GL_INVALID_FRAMEBUFFER_OPERATION, as it did when the clear was fused into
/// the next draw).
/// (Within `c`: each context has its own pending clear.)
///
/// A full clear is the exception ([`park_pending_clear`]): it waits on its
/// framebuffer instead, and goes out with that framebuffer's next draw.
fn settle_pending_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    park_pending_clear(c, d, reported);
    let pc = pending_clear_of(c);
    if !(pc.color || pc.depth || pc.stencil) || pc.fb == c.bound_framebuffer {
        return;
    }
    let now = c.bound_framebuffer;
    emit_to_own_framebuffer(c, d, reported);
    pending_clear_of(c).fb = now;
}

/// Emit the pending clear to the framebuffer it was recorded for, the
/// binding switched for the emission and put back.
fn emit_to_own_framebuffer(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    let pc = pending_clear_of(c);
    let now = c.bound_framebuffer;
    let quiet = pc.fb != 0 && c.framebuffer_ref(pc.fb).is_none();
    c.bound_framebuffer = pc.fb;
    emit_pending_clear(c, d, reported, true, quiet);
    c.bound_framebuffer = now;
    if quiet {
        /* the framebuffer is gone: so is its clear */
        pc.color = false;
        pc.depth = false;
        pc.stencil = false;
    }
}

/// A clear that may wait on its framebuffer while another is bound: the
/// whole colour buffer (every draw buffer, every channel, no scissor; depth
/// and stencil as glClear named them) of the window or of a framebuffer
/// object whose attachments are renderbuffers of this library's own
/// storage. Nothing samples such a framebuffer's pixels, so its clear only
/// has to go out before it is next drawn, read, copied, blitted, swapped or
/// changed ([`flush_parked_clear`]). A texture attachment could be sampled
/// by the draws in between, and an EGLImage's storage seen elsewhere: those
/// clears go out at the bind as before.
fn parkable(c: &GlContext, pc: &PendingClear) -> bool {
    pc.color
        && pc.state == ClearState::CLEAR_ALL
        && (pc.fb == 0 || framebuffer::attachments_private_renderbuffers(c, pc.fb))
}

/// Keep a full pending clear of a framebuffer that is not bound any more as
/// `c`'s parked clear rather than emitting it as a clear-only kick; hand a
/// parked clear back as the pending one when its framebuffer is bound again
/// (a later glClear of it then merges into it, a draw fuses it); and emit a
/// parked clear whose renderbuffers the framebuffers bound now share, or
/// whose framebuffer could not be parked any more (a renderbuffer of it
/// became an EGLImage's since). One clear is parked at a time: a second full
/// clear goes out as before.
fn park_pending_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    let bound = c.bound_framebuffer;
    let (pc, pk) = (pending_clear_of(c), parked_clear_of(c));
    let pending = pc.color || pc.depth || pc.stencil;
    if pending && pc.fb != bound && !(pk.color || pk.depth || pk.stencil) && parkable(c, pc) {
        *pk = core::mem::replace(pc, PendingClear::NONE);
        *clear_ds_gone(c) = 0; /* other framebuffers are drawn before it is back */
    }
    let (pc, pk) = (pending_clear_of(c), parked_clear_of(c));
    if !(pk.color || pk.depth || pk.stencil) {
        return;
    }
    if pk.fb == bound {
        if !(pc.color || pc.depth || pc.stencil) {
            *pc = core::mem::replace(pk, PendingClear::NONE);
        } else {
            /* a clear pends already (of another framebuffer, one that could
             * not be parked): the parked one goes out, so that no parked
             * clear waits on the bound framebuffer, which the application
             * can change from now on */
            emit_parked_clear(c, d, reported);
        }
        return;
    }
    let read = framebuffer::read_framebuffer(c);
    if framebuffer::share_attachment(c, pk.fb, bound)
        || framebuffer::share_attachment(c, pk.fb, read)
        || !parkable(c, pk)
    {
        emit_parked_clear(c, d, reported);
    }
}

/// Emit `c`'s parked clear to its framebuffer now; the pending clear stays
/// as it was. A clear the backend refused stays parked.
fn emit_parked_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    let pk = parked_clear_of(c);
    if !(pk.color || pk.depth || pk.stencil) {
        return;
    }
    let held = core::mem::replace(pending_clear_of(c), core::mem::replace(pk, PendingClear::NONE));
    emit_to_own_framebuffer(c, d, reported);
    let pc = pending_clear_of(c);
    if pc.color || pc.depth || pc.stencil {
        *parked_clear_of(c) = core::mem::replace(pc, held);
    } else {
        *pc = held;
    }
}

/// A framebuffer or renderbuffer object is about to change (an attachment,
/// storage, deletion) or be read as another binding: a parked clear goes
/// out first, to the images it was recorded for.
pub fn flush_parked_clear(c: &mut GlContext) {
    // SAFETY: single-threaded by contract; the framebuffer entry points that
    // call this hold no other reference to STATE.
    let st = unsafe { STATE.get() };
    emit_parked_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
}

/// Images of the framebuffer the pending clear was recorded for are about to
/// be deleted: the clear loses their part. `gone` and `left` are the colour
/// attachments that go and the ones that stay and are drawn to (bit n:
/// attachment n), `depth` and `stencil` whether those points stay. Returns
/// whether an image is left to clear.
///
/// With `waits` (the framebuffer can still be drawn without the images) a
/// depth or stencil part that lost its image is only marked: it clears
/// nothing while the point is empty, and goes when an image that can have
/// contents is attached there ([`clear_precedes_storage`]).
pub(super) fn drop_clear_of(c: &GlContext, gone: u8, left: u8, depth: bool, stencil: bool, waits: bool) -> bool {
    let pc = pending_clear_of(c);
    let mask = pc.state.target_mask;
    if pc.color && (left == 0 || (gone != 0 && (mask == 0 || mask & gone != 0))) {
        /* 0 names every target, those attached later too */
        let kept = if mask == 0 { left } else { mask & left };
        if kept == 0 {
            pc.color = false; /* the mask stays: a later glClear can join */
        } else {
            pc.state.target_mask = kept;
        }
    }
    let alive = pc.color || (pc.depth && depth) || (pc.stencil && stencil);
    if !waits {
        pc.depth &= depth;
        pc.stencil &= stencil;
    } else if (pc.depth && !depth) || (pc.stencil && !stencil) {
        *clear_ds_gone(c) = context::next_object_stamp();
    }
    alive
}

/// Was storage of generation `gen` (`GlRenderbuffer::storage_gen`) specified
/// after the pending clear lost its depth or stencil image? Nothing of `c` is
/// drawn while a clear pends, so such storage still has undefined contents.
pub(super) fn clear_precedes_storage(c: &GlContext, gen: u32) -> bool {
    let gone = *clear_ds_gone(c);
    gone != 0 && gen > gone
}

/// Framebuffer object `fb` is about to be deleted. Its images can live on
/// (a texture, a renderbuffer, an EGLImage's storage) and have to hold the
/// clear, so one still pending for `fb`, bound or left, goes out now. A
/// parked one is [`flush_parked_clear`]'s. Quiet: deleting an incomplete
/// framebuffer raises no error, and its clear goes with it. Also for an image
/// of `fb` about to be deleted (`framebuffer::settle_clear_of_deleted`).
pub fn flush_deleted_clear(c: &mut GlContext, fb: GLuint) {
    let pc = pending_clear_of(c);
    if !(pc.color || pc.depth || pc.stencil) || pc.fb != fb {
        return;
    }
    // SAFETY: as `flush_parked_clear`.
    let st = unsafe { STATE.get() };
    let now = c.bound_framebuffer;
    c.bound_framebuffer = fb;
    emit_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported, true, true);
    c.bound_framebuffer = now;
    /* the name can be handed out again: nothing of this clear may stay */
    let pc = pending_clear_of(c);
    pc.color = false;
    pc.depth = false;
    pc.stencil = false;
}

/// glBindFramebuffer changed a binding: a full clear of the framebuffer left
/// is parked, the one of the framebuffer bound is handed back
/// ([`park_pending_clear`]). Nothing is emitted unless the framebuffers now
/// bound share an image with the parked clear's.
pub fn framebuffer_rebound(c: &mut GlContext) {
    // SAFETY: as `flush_parked_clear`.
    let st = unsafe { STATE.get() };
    park_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
}

/// The masks and scissor box a `glClear` issued now would be subject to.
fn clear_state(c: &GlContext) -> ClearState {
    ClearState {
        color_mask: clear_color_mask(c),
        depth_mask: c.depth_mask,
        stencil_write_mask: c.stencil_writemask as u8,
        scissor: c.scissor_test.then_some(c.scissor),
        target_mask: clear_target_mask(c),
    }
}

/// Why a draw is refused when one of its indices is above 0xffff and the
/// backend reads u16 indices only (`YakoglBackend::max_index_size`): the
/// cause [`backend::note_draw_refused`] logs and counts.
const REF_INDEX_ABOVE_U16: &str = "an index above 0xffff on a back end that reads 16-bit indices only \
     (YakoglBackend::max_index_size; GL_MAX_ELEMENT_INDEX is 0xffff there)";

/// The alignment a u16 index buffer's address needs to be read in place.
/// The PowerVR's VDM takes a whole number of indices (VDMCTRL_INDEX_LIST1
/// index_base_addrlsb has no shift; Mesa's pvr writes a u16 list at any
/// 2-byte address, pvr_vdm_emit_index_list refuses an odd one instead of
/// masking it), so an element-buffer offset of 2 is read in place and an
/// odd one is staged. The old masked form read two bytes early, pairing
/// every index's wrong halves (dEQP-GLES2
/// draw.draw_elements.indices.buffer.index_short, "index offset 2").
///
/// Until 2026-12 this was 4 and an offset of 2 was staged: a copy of the
/// draw's indices, read from the element buffer (uncached memory on the
/// AM62P), at every draw. Mapbox draws its segments at multiples of six
/// bytes, so about half its draws paid it, O(indices) each (issue #29255).
///
/// The Mali-G31 refuses a job whose u16 indices lie at an odd address
/// (DATA_INVALID_FAULT, measured), and a fault can take the frame's later
/// draws with it (issue #37149). Arch 10's builder refuses such an address by
/// name (`mali::frame::INVALID_INDEX_ALIGN`); what its GPUs do with one is
/// not known.
///
/// GC7000 and V3D: that any address does is assumed, not measured. Mesa shows
/// nothing of it: its GL front end leaves out a draw whose offset is no
/// multiple of the index size (src/mesa/main/draw.c, `indices_aligned`), as
/// GL ES 3.0.6 section 2.10 makes the alignment the application's duty.
#[cfg(any(feature = "gpu-powervr", feature = "gpu-mali"))]
const INDEX_ADDR_ALIGN: u64 = 2;
#[cfg(not(any(feature = "gpu-powervr", feature = "gpu-mali")))]
const INDEX_ADDR_ALIGN: u64 = 1;

/// The colour targets a `glClear` issued now touches (`ClearState::
/// target_mask`): the one draw buffer of a glClearBuffer; for glClear, the
/// draw buffers that are not GL_NONE when glDrawBuffers left any out (0,
/// every target, otherwise). All of them GL_NONE is bit 7, a target no
/// framebuffer has: the colour clear touches nothing.
fn clear_target_mask(c: &GlContext) -> u8 {
    // SAFETY: single-threaded by contract; no other reference is live.
    let explicit = unsafe { *CLEAR_TARGET_MASK.get() };
    if explicit != 0 || c.bound_framebuffer == 0 {
        return explicit;
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return 0 };
    let n = (fb.num_draw_buf as usize).min(fb.draw_buf.len());
    if n == 0 || fb.draw_buf[..n].iter().all(|&b| b >= 0) {
        return 0;
    }
    match fb.draw_buf[..n].iter().enumerate().filter(|(_, &b)| b >= 0).fold(0u8, |m, (i, _)| m | 1 << i.min(7)) {
        0 => 0x80,
        m => m,
    }
}

/// The colour targets the next `glClear` touches: 0 all, else one bit per
/// draw buffer. glClearBuffer sets it around its own glClear.
static CLEAR_TARGET_MASK: Global<u8> = Global::new(0);

/// glClearBuffer(GL_COLOR, `drawbuffer`): run `f` (its glClear) as a clear of
/// that draw buffer alone. The mask is part of the clear's state, so a
/// pending clear of other targets is emitted first rather than merged.
pub fn with_clear_target(drawbuffer: u32, f: impl FnOnce()) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let m = unsafe { CLEAR_TARGET_MASK.get() };
    *m = 1u8 << drawbuffer.min(7);
    f();
    *m = 0;
}

/// A clear is carried out under the state in force when `glClear` was called
/// (`PendingClear::state`). So a `glClear` issued under *different* state is a
/// second clear, not more bits for the pending one: this emits the pending
/// clear first, with its own masks and box, and the caller then records the
/// new one under the new state.
///
/// Without this the single `PendingClear` slot silently dropped a clear --
/// `glClear(blue); glEnable(SCISSOR_TEST); glScissor(box); glClear(red)` is
/// two clears, a full blue one and a red box inside it, and the second used
/// to overwrite the first so the blue never happened.
fn settle_clear_state(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    {
        let pc = pending_clear_of(c);
        if !(pc.color || pc.depth || pc.stencil) || pc.state == clear_state(c) {
            return;
        }
    }
    emit_pending_clear(c, d, reported, true, false);
}

/// A pending clear the frame's background object cannot carry out -- one that
/// is scissored, or that must leave some stencil bits or a part of the
/// depth/stencil image alone ([`plan_bound_clear`]) -- is drawn as its
/// own object BEFORE the draw that follows it, which is where GL put it. It
/// joins the frame rather than ending it, so a scissored clear in the middle
/// of a frame no longer forces a flush either.
fn settle_quad_clear(c: &mut GlContext, d: &mut GlesDraw, reported: &mut u32) {
    let needs_quad = {
        let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);
        let pc = pending_clear_of(c);
        if !(pc.color || pc.depth || pc.stencil) {
            return;
        }
        /* the colour target's size, or a depth/stencil-only one's: the frame
         * target, which draw buffers can move past attachment 0 */
        let size = match framebuffer::fb_target_pitched_n(c, framebuffer::frame_attachment(c)) {
            Some((_, w, h, _, _)) if w != 0 && h != 0 => Some((w, h, true)),
            _ => framebuffer::fb_depth_stencil_only_size(c).map(|(w, h)| (w, h, false)),
        };
        match size {
            Some(size) => plan_bound_clear(c, pc, size, has_depth, has_stencil).is_some_and(|cp| cp.quad),
            None => false, /* the target is the draw's problem to report */
        }
    };
    if needs_quad {
        emit_pending_clear(c, d, reported, true, false);
    }
}

/// glClear's view of the pending clear: settles a clear pending for another
/// framebuffer ([`settle_pending_clear`]) and records the framebuffer the
/// clear being added applies to. glClear sets the flags on the result.
pub fn pending_clear_for(c: &mut GlContext) -> &'static mut PendingClear {
    // SAFETY: single-threaded by contract; glClear, the only caller, holds
    // no other reference to STATE.
    let st = unsafe { STATE.get() };
    settle_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    settle_clear_state(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    let pc = pending_clear_of(c);
    if !(pc.color || pc.depth || pc.stencil) {
        pc.fb = c.bound_framebuffer;
        pc.state = clear_state(c);
        *clear_ds_gone(c) = 0;
    }
    pc
}

/// Emit a clear-only kick for a glClear with no following draw.
pub fn flush_pending_clear(c: &mut GlContext) {
    flush_clears(c, true);
}

/// [`flush_pending_clear`] for the bound framebuffer's images alone: a
/// parked clear stays parked. For a CPU access of a texture attached to the
/// bound framebuffer, which a parked clear (of the window or of
/// renderbuffers, [`parkable`]) never reaches.
pub fn flush_bound_clear(c: &mut GlContext) {
    flush_clears(c, false);
}

fn flush_clears(c: &mut GlContext, parked: bool) {
    // SAFETY: single-threaded by contract; the draw entry points never call
    // this, so no other reference to STATE is live.
    let st = unsafe { STATE.get() };
    settle_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    if parked {
        /* a parked clear is a clear no draw followed as much as this one */
        emit_parked_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    }
    /* with_ds: a clear the application never drew behind still has to be
     * carried out here. `glClear(GL_DEPTH_BUFFER_BIT); glFinish();` is a
     * complete request, and gating this on the colour clear alone left it
     * pending, to be applied to whatever draw came next however much later. */
    emit_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported, true, false);
}

#[no_mangle]
pub unsafe extern "C" fn gl_flush_pending_clear() {
    if let Some(c) = context::current() {
        flush_pending_clear(c);
    }
}

/// `c.texture(h)` over the table alone, so that the rest of the context
/// stays borrowable (build_common holds the program while it touches
/// textures; buffers are reached the same way through
/// `buffer_table::live`, keyed by the group).
/// `h` is a slot: a name, or a default object's slot past MAX_TEXTURES.
fn live_texture(textures: &mut [GlTexture; TEXTURE_SLOTS], h: usize) -> Option<&mut GlTexture> {
    if h == 0 || h >= TEXTURE_SLOTS {
        return None;
    }
    let t = &mut textures[h];
    t.used.then_some(t)
}

/* ---- texture wrap and completeness -----------------------------------------
 *
 * GL ES 2.0 section 3.7.10: a texture that is not complete samples (0,0,0,1)
 * everywhere, whatever its texels hold. The rules are
 *   - a minification filter that uses mipmaps needs the whole chain;
 *   - a cube map needs all six faces, specified at one size;
 *   - and, in ES 2.0 without GL_OES_texture_npot, a texture whose width or
 *     height is not a power of two needs GL_CLAMP_TO_EDGE on both axes and a
 *     minification filter that does not use mipmaps.
 *
 * The third is ES 2.0's alone -- ES 3.0 supports NPOT textures with any wrap
 * mode and with mipmaps, and so does ES 2.0 with GL_OES_texture_npot, which
 * every build that reports ES 2.0 claims since 2026-10-07 -- so it applies
 * only where texture::NPOT_RESTRICTED holds, which no build does any more.
 * Where the backend keeps one level of a NPOT image (the PowerVR's stacked
 * NPOT 2D arrays, texture.rs npot_mip_chains) such a texture samples its
 * base level under a mipmap filter.
 *
 * This replaces demoting the filter and sampling level 0, which showed an
 * application's mistake as a picture rather than as black. */
fn draw_is_pot(v: u32) -> bool {
    v != 0 && v & (v - 1) == 0
}

fn min_filter_uses_mipmaps(f: GLenum) -> bool {
    matches!(
        f,
        GL_NEAREST_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_NEAREST | GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR
    )
}

/// Why this texture is not complete, or `None` when it is.
///
/// The reason is carried rather than discarded because an incomplete texture
/// fails *silently*: GL ES 2.0 3.7.10 says every sample of it reads (0,0,0,1),
/// so the application sees black pixels, no GL error, and nothing pointing at
/// the texture. Saying which rule was broken, once, turns that into a one-line
/// answer. (It is what the i.MX8MP's case 20 needed, and it will be what the
/// next one needs.)
/// The levels completeness looks at, as (base, end): the base level, and
/// one past the last level q a mipmap filter needs (`end <= base` when that
/// range is empty). `None` when the base level cannot hold an image.
///
/// ES 3.0 3.8.13: the base level GL_TEXTURE_BASE_LEVEL up to
/// q = min(p, GL_TEXTURE_MAX_LEVEL), p the last level of the base image's
/// chain (the same level whichever level is the base: each level halves the
/// one before). An immutable texture clamps both (3.8.4): the base level to
/// [0, levels - 1] and the maximum level to [base, levels - 1], so its range
/// is never empty. A mutable texture clamps nothing: a base level past the
/// chain has no image, and GL_TEXTURE_MAX_LEVEL below the base level leaves
/// a mipmap filter no level (incomplete), while NEAREST and LINEAR read the
/// base level alone (as Mesa's _mesa_test_texobj_completeness: only its
/// mipmap branch looks at the maximum level). The base level is
/// [`bind_base_level`]'s wherever the texture is complete and the store
/// holds that level.
///
/// ES 2.0 3.7.10 has neither parameter: level 0 and the whole chain.
///
/// dEQP-GLES3 texture.specification samples every texture it makes with
/// NEAREST_MIPMAP_NEAREST and GL_TEXTURE_MAX_LEVEL at its last level; with
/// the whole chain required, every one-level texture (teximage2d_pbo,
/// texsubimage2d_pbo, the *_unpack_params and *_align groups) and every
/// short glTexStorage2D chain was incomplete and read (0,0,0,1).
fn mip_levels_needed(t: &GlTexture) -> Option<(u32, u32)> {
    let p = u32::from(super::context::gl_mip_levels(t.width, t.height).min(15));
    if crate::REPORT_ES2 {
        return Some((0, p));
    }
    let max = u32::try_from(t.max_level_set).unwrap_or(0);
    if t.immutable && t.immutable_levels > 0 {
        let last = u32::from(t.immutable_levels) - 1;
        let base = u32::try_from(t.base_level).unwrap_or(0).min(last);
        /* p stays the bound it was, but never below the base level, which
         * an immutable texture always has */
        let q = max.clamp(base, last).min(p.max(1) - 1).max(base);
        return Some((base, q + 1));
    }
    let base = u32::try_from(t.base_level).ok().filter(|&b| b < 16)?;
    if max < base {
        return Some((base, base));
    }
    /* never fewer than the base level itself: with base level 0 this is the
     * `max(1)` the count from level 0 always had */
    Some((base, p.min(max.saturating_add(1)).max(base + 1)))
}

/// ES 3.0.6 3.8.13 for the sized formats es3_formats does not hold: does
/// this sampler state leave `t` incomplete? GL_R32F is not filterable, and
/// neither is a sized depth format with TEXTURE_COMPARE_MODE NONE: both are
/// complete only with NEAREST magnification and a NEAREST or
/// NEAREST_MIPMAP_NEAREST minification. The filters and the compare mode are
/// the ones the look-up uses (a sampler object's in place of the texture's).
/// An unsized depth texture (`depth_bits` 0) is not held to it, nor is
/// anything under `report-es2`.
pub(super) fn filters_unfilterable(
    t: &GlTexture,
    min_filter: GLenum,
    mag_filter: GLenum,
    compare_mode: GLenum,
) -> bool {
    !crate::REPORT_ES2
        && (mag_filter != GL_NEAREST || !matches!(min_filter, GL_NEAREST | GL_NEAREST_MIPMAP_NEAREST))
        && ((t.format == GL_RED && t.texfmt == GLES_TEXFMT_R32F)
            || (t.depth_bits != 0 && compare_mode != GL_COMPARE_REF_TO_TEXTURE))
}

/// `compare_mode` is the one in effect ([`filters_unfilterable`]); the
/// filters are the ones `t` holds, which a draw replaces with a bound
/// sampler object's for the call.
fn incomplete_reason(t: &GlTexture, compare_mode: GLenum) -> Option<&'static str> {
    let mips = min_filter_uses_mipmaps(t.min_filter);
    let Some((base, end)) = mip_levels_needed(t) else {
        return Some("the base level (GL_TEXTURE_BASE_LEVEL) has no image");
    };

    /* a cube map's faces at the base level: `faces_set` is level 0's record,
     * `level_faces` the other levels' */
    let base_faces = if base == 0 { t.faces_set } else { t.level_faces.get(base as usize).copied().unwrap_or(0) };
    if t.target == GL_TEXTURE_CUBE_MAP && base_faces != 0x3f {
        return Some(if base == 0 {
            "cube map without all six faces"
        } else {
            "cube map without all six faces at the base level (GL_TEXTURE_BASE_LEVEL)"
        });
    }
    if (t.level_defined >> base) & 1 == 0 || (t.level_bad >> base) & 1 != 0 {
        return Some(if base == 0 {
            "level 0 has no image, or one with a zero side"
        } else {
            "the base level (GL_TEXTURE_BASE_LEVEL) has no image, or one that does not fit the chain"
        });
    }
    /* ES 3.0 3.8.13: an integer (or 32-bit float) texture is complete only
     * with nearest filtering */
    if let Some(e) = super::es3_formats::by_index(t.es3_fmt) {
        if e.incomplete_with(t.min_filter, t.mag_filter) {
            return Some("an integer or 32-bit float texture filtered by anything but NEAREST (ES 3.0 3.8.13)");
        }
    }
    if filters_unfilterable(t, t.min_filter, t.mag_filter, compare_mode) {
        return Some(
            "GL_R32F, or a sized depth format without compare, filtered by anything but NEAREST (ES 3.0 3.8.13)",
        );
    }
    if mips && end <= base {
        return Some("a mipmap min filter, but GL_TEXTURE_MAX_LEVEL is below GL_TEXTURE_BASE_LEVEL");
    }
    if mips && u32::from(t.levels) < u32::from(t.chain_levels).min(end) {
        return Some("a mipmap min filter, but fewer levels uploaded than the chain needs");
    }
    /* ES 2.0 3.7.10 / ES 3.0 3.8.13: with a mipmap filter every level of
     * the chain from the base level must have an image, of the chain's size
     * and level 0's format. `levels` is the highest level plus one and
     * cannot see a hole (dEQP texture.completeness.2d.missing_level_1) or a
     * level of another format (format_mismatch_*); the per-level record
     * can. Levels below the base level are not looked at. */
    if mips {
        /* GL's chain, not the store's: where the backend keeps one level of
         * a NPOT image (a PowerVR NPOT array), GL still wants its whole chain, which
         * glGenerateMipmap, glTexStorage2D or the application's own levels
         * record as present without holding them */
        let chain = (((1u32 << end) - 1) & !((1u32 << base) - 1)) as u16;
        if t.level_defined & chain != chain {
            return Some("a mipmap min filter, but a level of the chain has no image");
        }
        if t.level_bad & chain != 0 {
            return Some("a mipmap min filter, but a level of the chain has another size or format");
        }
        /* a cube map's level is complete only when all six faces hold it
         * (the base level's faces were looked at above) */
        let levels = (end as usize).min(t.level_faces.len());
        let first = (base as usize + 1).min(levels);
        if t.target == GL_TEXTURE_CUBE_MAP && t.level_faces[first..levels].iter().any(|&f| f != 0x3f) {
            return Some("a mipmap min filter, but a cube map face lacks a level of the chain, or has one of another size or format");
        }
    }
    if super::texture::NPOT_RESTRICTED
        && (!draw_is_pot(t.width) || !draw_is_pot(t.height))
        && (mips || t.wrap_s != GL_CLAMP_TO_EDGE || t.wrap_t != GL_CLAMP_TO_EDGE)
    {
        return Some("ES 2.0 non-power-of-two: needs CLAMP_TO_EDGE on both axes and no mipmap filter");
    }
    None
}

/// Reported once per process: enough to name the fault, not enough to drown a
/// conformance run, where incomplete textures are tested on purpose.
static INCOMPLETE_TEXTURE_WARNED: Global<bool> = Global::zeroed();

/// Draws that sampled an incomplete texture: one per draw call (glDrawArrays,
/// glDrawElements and their instanced forms) whose program samples, on at
/// least one unit, a texture that is incomplete under the filters the draw
/// uses, and so reads (0,0,0,1) (ES 2.0 3.8.2). The warning above names only
/// the first; this counts every one, for a run whose only result is a
/// record (issue #13). Saturates at u32::MAX. Counted when the draw's
/// textures are resolved, before the backend: a draw refused later
/// (backend::draws_refused) is still counted here.
static INCOMPLETE_TEXTURE_DRAWS: AtomicU32 = AtomicU32::new(0);

/// See [`INCOMPLETE_TEXTURE_DRAWS`].
pub fn incomplete_texture_draws() -> u32 {
    INCOMPLETE_TEXTURE_DRAWS.load(Ordering::Relaxed)
}

/// C view of [`incomplete_texture_draws`]: the draws in this process that
/// sampled an incomplete texture, saturating at 0xffffffff. In every build
/// (a product record carries it: driver/samples/zephyr/glmark2).
#[no_mangle]
pub extern "C" fn yakogl_incomplete_texture_draws() -> u32 {
    incomplete_texture_draws()
}

/// GL's wrap enum as the backend contract's [`GlesWrap`].
fn map_wrap(wrap: GLenum) -> u8 {
    match wrap {
        GL_CLAMP_TO_EDGE => GLES_WRAP_CLAMP_TO_EDGE,
        GL_MIRRORED_REPEAT => GLES_WRAP_MIRRORED_REPEAT,
        _ => GLES_WRAP_REPEAT,
    }
}

/// The GLSL sampler types that read a unit's cube map / 2D array binding.
const GL_SAMPLER_CUBE_T: u16 = 0x8B60;
const GL_SAMPLER_CUBE_SHADOW_T: u16 = 0x8DC5;
const GL_SAMPLER_2D_ARRAY_T: u16 = 0x8DC1;
const GL_SAMPLER_2D_ARRAY_SHADOW_T: u16 = 0x8DC4;
const GL_SAMPLER_3D_T: u16 = 0x8B5F;

/// The float sampler type an `isampler*` / `usampler*` reads the same
/// binding as (ES 3.0 2.11.9: the sampler's dimension picks the texture
/// target, its return type does not); every other type as it is. The
/// matches below on the float types take an integer sampler through this.
const fn binding_type(gl_type: u16) -> u16 {
    match gl_type as u32 {
        GL_INT_SAMPLER_2D | GL_UNSIGNED_INT_SAMPLER_2D => GL_SAMPLER_2D as u16,
        GL_INT_SAMPLER_3D | GL_UNSIGNED_INT_SAMPLER_3D => GL_SAMPLER_3D_T,
        GL_INT_SAMPLER_CUBE | GL_UNSIGNED_INT_SAMPLER_CUBE => GL_SAMPLER_CUBE_T,
        GL_INT_SAMPLER_2D_ARRAY | GL_UNSIGNED_INT_SAMPLER_2D_ARRAY => GL_SAMPLER_2D_ARRAY_T,
        _ => gl_type,
    }
}

/// The emulated 2D arrays carry their layer count in a hidden uniform
/// (pvr_layers_<sampler>) the translator added to the fragment block: the
/// shader divides the stacked texture's height by it. It has to be in the
/// block BEFORE the block is uploaded, so it is filled here and not where the
/// textures are bound (which happens after the upload: the count then reached
/// the GPU one draw late, and the first draw divided by zero).
///
/// Both stages: Qt Quick 3D's morph targets are a sampler2DArray read in the
/// VERTEX shader (texelFetch indexed by gl_VertexID), so a fragment-only fill
/// left the vertex block's layer count at zero and the shader divided the
/// stacked texture's height by it -- the morphed mesh came apart.
fn fill_sampler_layer_uniforms(
    p: &mut GlProgram,
    textures: &[GlTexture; TEXTURE_SLOTS],
    bound_2d_array: &[GLuint],
    bound_3d: &[GLuint],
) {
    let (vs_ptr, vs_cap) = (p.vs_uniforms, p.vs_uniform_cap as usize);
    let (fs_ptr, fs_cap) = (p.fs_uniforms, p.fs_uniform_cap as usize);
    let p: &GlProgram = p;

    for (sh, units, ptr, cap) in
        [(&p.rfs, &p.fs_sampler_unit, fs_ptr, fs_cap), (&p.rvs, &p.vs_sampler_unit, vs_ptr, vs_cap)]
    {
        /* The blocks are C heap allocations the program only points at, so
         * writing one does not alias the reflection read here. */
        let block: &mut [f32] = if ptr.is_null() {
            &mut []
        } else {
            // SAFETY: the stage's block is `cap` dwords the program owns
            // (glLinkProgram; null before a link), and the two stages'
            // blocks are distinct allocations.
            unsafe { core::slice::from_raw_parts_mut(ptr, cap) }
        };
        fill_stage_layer_uniforms(sh, units, block, textures, bound_2d_array, bound_3d);
    }
}

/// One stage of [`fill_sampler_layer_uniforms`]: `units` is the stage's
/// sampler-unit table and `block` its uniform block.
fn fill_stage_layer_uniforms(
    sh: &ShcShader,
    units: &[u8; CAP_SAMPLERS],
    block: &mut [f32],
    textures: &[GlTexture; TEXTURE_SLOTS],
    bound_2d_array: &[GLuint],
    bound_3d: &[GLuint],
) {
    let table = sh.uniform_table();

    for (i, su) in table.iter().enumerate() {
        if su.dword_off != SHC_UNIFORM_NO_BLOCK || su.binding as usize >= CAP_SAMPLERS {
            continue;
        }
        let bound = match binding_type(su.gl_type) {
            GL_SAMPLER_3D_T => bound_3d, /* sampler3D: the slice count, same hidden uniform */
            GL_SAMPLER_2D_ARRAY_T | GL_SAMPLER_2D_ARRAY_SHADOW_T => bound_2d_array, /* (i)sampler2DArray */
            _ => continue,
        };
        let h = bound[units[su.binding as usize] as usize];
        let t = (h != 0 && (h as usize) < MAX_TEXTURES && textures[h as usize].used).then(|| &textures[h as usize]);
        /* the row "pvr_layers_<sampler>", both names whole however long
         * (`shaderc::uniform_row_name`): the 64-byte field cuts a sampler
         * name at 63 characters, and the hidden row's 11 characters sooner */
        const PREFIX: &[u8] = b"pvr_layers_";
        let name = shaderc::uniform_row_name(sh, i);
        for (j, k) in table.iter().enumerate() {
            if k.dword_off != SHC_UNIFORM_NO_BLOCK
                && shaderc::uniform_row_name(sh, j).strip_prefix(PREFIX) == Some(name)
            {
                let layers = match t {
                    Some(t) if t.layers != 0 => t.layers as u32,
                    _ => 1,
                };
                if let Some(slot) = block.get_mut(k.dword_off as usize) {
                    *slot = layers as f32;
                }
                break;
            }
        }
    }
}

/// Section 7.5's `gl_DepthRange`: the online compiler gives a shader that
/// reads it three rows after the application's uniforms,
/// `gl_DepthRange.near`, `.far` and `.diff` ([`SHC_DEPTH_RANGE_ROWS`]),
/// and they are filled here from glDepthRangef before the blocks are
/// uploaded, in both stages. A shader without the rows (every offline table
/// entry) is untouched.
///
/// The rows are found by name ([`stage_depth_range_rows`]) and filled by
/// [`write_depth_range_rows`]. This finds them on each call, for the
/// transform-feedback capture (`tf_capture.rs`); a draw finds them once
/// after the link ([`depth_range_rows`]), since the name lookup over every
/// row cost more than the rest of the draw's uniform step.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
pub(super) fn fill_depth_range_uniforms(p: &mut GlProgram, range: [GLclampf; 2]) {
    let rows = [stage_depth_range_rows(&p.rvs), stage_depth_range_rows(&p.rfs)];
    write_depth_range_rows(p, &rows, range);
}

/// The program's `gl_DepthRange` rows ([`ProgGpu::depth_rows`]), found the
/// first time a draw asks after the link. The link (and glDeleteProgram)
/// zeroes the `ProgGpu` (`invalidate_program_in`), so a relinked program
/// is looked at again.
fn depth_range_rows(pg: &mut ProgGpu, p: &GlProgram) -> [[u16; 3]; 2] {
    if !pg.depth_rows_known {
        pg.depth_rows = [stage_depth_range_rows(&p.rvs), stage_depth_range_rows(&p.rfs)];
        pg.depth_rows_known = true;
    }
    pg.depth_rows
}

/// Where a stage's block holds `gl_DepthRange.near`, `.far` and `.diff`
/// ([`SHC_DEPTH_RANGE_ROWS`]): their dwords, [`SHC_UNIFORM_NO_BLOCK`] for a
/// row the stage does not have.
fn stage_depth_range_rows(sh: &ShcShader) -> [u16; 3] {
    #[cfg(test)]
    DEPTH_ROW_SCANS.with(|n| n.set(n.get() + 1));
    let mut rows = [SHC_UNIFORM_NO_BLOCK; 3];
    for (k, u) in sh.uniform_table().iter().enumerate() {
        if u.dword_off == SHC_UNIFORM_NO_BLOCK {
            continue;
        }
        let name = crate::shaderc::uniform_row_name(sh, k);
        if let Some(m) = SHC_DEPTH_RANGE_ROWS.iter().position(|m| m.as_bytes() == name) {
            rows[m] = u.dword_off;
        }
    }
    rows
}

#[cfg(test)]
std::thread_local! {
    /// How many times this thread looked a stage's rows up by name, for the
    /// tests: a test counts its own lookups, not those of a test running
    /// beside it.
    static DEPTH_ROW_SCANS: core::cell::Cell<u32> = const { core::cell::Cell::new(0) };
}

/// glDepthRangef's near, far and far - near into the rows `rows` names
/// ([vertex, fragment]) of the program's two blocks.
fn write_depth_range_rows(p: &mut GlProgram, rows: &[[u16; 3]; 2], range: [GLclampf; 2]) {
    if *rows == [[SHC_UNIFORM_NO_BLOCK; 3]; 2] {
        return;
    }
    let values = [range[0], range[1], range[1] - range[0]];
    let (vs, fs) = p.blocks_mut();
    for (block, rows) in [(vs, &rows[0]), (fs, &rows[1])] {
        for (&row, &v) in rows.iter().zip(&values) {
            if let Some(slot) = block.get_mut(usize::from(row)) {
                *slot = v;
            }
        }
    }
}

/* ---- the cube-map atlas dump (bring-up) ----------------------------------
 *
 * A light probe that renders flat or saturated magenta is either flat in
 * memory, prefiltered into fewer levels than the sampler is allowed past, or
 * stacked in the wrong order, and the per-draw binding line above cannot tell
 * those apart: one mean per face per level can. Two things it had to learn
 * (upstream 7d1e16c), both the hard way:
 *
 *   - Read after the GPU, not before. The first version read the storage at
 *     the first draw that sampled it and reported the -Z face as empty. It
 *     was still being rendered, and a finish alone does not cover a kick that
 *     is recorded but not yet submitted: the flush has to come first.
 *
 *   - Look more than once. Each atlas is dumped up to five times, spaced by
 *     KICKS rather than by samples of that texture: three dumps inside one
 *     kick say nothing about whether a level is still being rendered, and a
 *     texture the scene rarely samples would never get a second look.
 */
const CUBE_SEEN_MAX: usize = 4;

/// One cube map the dump has met. The C keys on the texture's CPU mapping and
/// keeps the `struct gl_texture *`; here the storage is the identity and the
/// texture is named by its context and table index, so a deleted or replaced
/// texture is noticed instead of followed.
#[derive(Clone, Copy)]
struct CubeSeen {
    cpu: *mut c_void,
    ti: usize,
    ctx: u32,
    dumps: u32,
    last_kick: u32,
}

struct CubeDumpState {
    seen: [CubeSeen; CUBE_SEEN_MAX],
    n: usize,
    /// Swaps dumped so far ([`debug_dump_cubes`]).
    frames: u32,
}

static CUBES: Global<CubeDumpState> = Global::zeroed();

/// The dump state (all-zero is "nothing seen yet").
fn cubes() -> &'static mut CubeDumpState {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { CUBES.get() }
}

/// The mean of one face at one level: every eighth texel of the face's rows,
/// R, G and B as floats.
fn cube_face_mean(texels: &[u8], off: usize, lw: u32, lh: u32, pitch: u32) -> f32 {
    let (sy, sx) = (lh.div_ceil(8).max(1), lw.div_ceil(8).max(1));
    let (mut sum, mut n) = (0.0f32, 0u32);

    for y in (0..lh).step_by(sy as usize) {
        for x in (0..lw).step_by(sx as usize) {
            let px = off + (y as usize * pitch as usize + x as usize) * 8;

            if px + 6 > texels.len() {
                return 0.0;
            }
            for c in 0..3 {
                sum += half_to_float(u16::from_le_bytes([texels[px + c * 2], texels[px + c * 2 + 1]]));
            }
            n += 3;
        }
    }
    if n != 0 {
        sum / n as f32
    } else {
        0.0
    }
}

/// [`cube_face_mean`] for an owned (tiled) texture: the same texels, each read
/// through [`super::hooks::read_texels`] (debug only, so one texel a read).
fn cube_face_mean_owned(t: &GlTexture, lv: u32, face: u32, lw: u32, lh: u32) -> f32 {
    let b = super::texture::owned_bind(t);
    let (sy, sx) = (lh.div_ceil(8).max(1), lw.div_ceil(8).max(1));
    let (mut sum, mut n, mut unread) = (0.0f32, 0u32, 0u32);

    for y in (0..lh).step_by(sy as usize) {
        for x in (0..lw).step_by(sx as usize) {
            let r = super::hooks::TexelRect { level: lv as u8, layer: face, x, y, w: 1, h: 1, ..Default::default() };
            let mut px = [0u8; 8];
            // SAFETY: `px` holds the one RGBA16F texel of `r`, which lies
            // inside the level and layer.
            if !unsafe { super::hooks::read_texels(&b, &r, px.as_mut_ptr(), 8) } {
                unread += 1;
                continue;
            }
            for c in 0..3 {
                sum += half_to_float(u16::from_le_bytes([px[c * 2], px[c * 2 + 1]]));
            }
            n += 3;
        }
    }
    if unread != 0 {
        glog!("  cube face {} level {}: {} texels could not be read; the mean leaves them out", face, lv, unread);
    }
    if n != 0 {
        sum / n as f32
    } else {
        0.0
    }
}

/// One cube map's faces, level by level. `unit` is the sampler binding it was
/// sampled through (0 from the swap).
fn dump_cube_atlas(c: &mut GlContext, ti: usize, unit: u8, when: &str) {
    let t = &c.objs_ref().textures[ti];

    if t.layers < 2 {
        return;
    }
    /* One line for every cube sample, with no budget: the question "does the
     * skybox draw ever bind the light probe at all" cannot be answered from a
     * dump that stops after the first few. */
    glog!("  cube-bind: 0x{:x} unit {} kick {} ({})", t.mem.gpu, unit, backend::kick_id(), when);
    if t.texfmt != GLES_TEXFMT_RGBA16F || t.mem.cpu.is_null() {
        glog!(
            "  cube({}) @0x{:x} {}x{} x{}: fmt {}, cpu {:p} - not dumped",
            when,
            t.mem.gpu,
            t.width,
            t.height,
            t.layers,
            t.texfmt,
            t.mem.cpu
        );
        return;
    }
    let (cpu, ctx) = (t.mem.cpu, c.index as u32);
    let st = cubes();
    let i = match st.seen[..st.n].iter().position(|s| s.cpu == cpu) {
        Some(i) => i,
        None => {
            if st.n >= CUBE_SEEN_MAX {
                return;
            }
            st.seen[st.n] = CubeSeen { cpu, ti, ctx, dumps: 0, last_kick: 0 };
            st.n += 1;
            st.n - 1
        }
    };
    let kick = backend::kick_id();
    if st.seen[i].dumps >= 5 {
        return;
    }
    if st.seen[i].dumps != 0 && kick.wrapping_sub(st.seen[i].last_kick) < 4 {
        return;
    }
    st.seen[i].last_kick = kick;
    st.seen[i].dumps += 1;

    /* The faces are rendered by kicks this draw does not wait for: reading
     * the storage while the last of them is still in flight reports it as
     * empty, which is a property of the measurement and not of the probe.
     * Drain first, and invalidate whatever view of it the CPU holds. */
    flush_pending_clear(c);
    if backend::flush() != 0 || backend::finish() != 0 {
        glog!("  cube({}): the GPU work did not complete; nothing to read", when);
        return;
    }
    let t = &c.objs_ref().textures[ti];
    // SAFETY: the whole CPU mapping of the texture's live allocation.
    unsafe { osal::cache_invd(t.mem.cpu, t.mem.size) };
    glog!(
        "  cube({}) @0x{:x} {}x{} x{}, chain {}, written {}, max_level {}",
        when,
        t.mem.gpu,
        t.width,
        t.height,
        t.layers,
        t.chain_levels,
        t.levels_written,
        t.max_level
    );
    let owned = super::texture::owned_layout_of(t).is_some();
    // SAFETY: the texture owns its live allocation and the GPU is idle
    // (drained just above); nothing else refers to the bytes here.
    let Some(texels) = (unsafe { t.mem.bytes_mut() }) else {
        return;
    };
    for lv in 0..t.chain_levels as u32 {
        let (lw, lh) = (t.width >> lv, t.height >> lv);

        if lw == 0 || lh == 0 {
            break;
        }
        let pitch = t.level_pitch(lw);
        let mut line = FmtBuf::<176>::new();

        for f in 0..t.layers as u32 {
            if line.as_bytes().len() >= 176 - 24 {
                break;
            }
            if owned {
                let _ = write!(line, " {:.4}", cube_face_mean_owned(t, lv, f, lw, lh));
                continue;
            }
            let off = t.level_off[lv as usize] as usize + (f * lh * pitch * 8) as usize;
            let _ = write!(line, " {:.4}", cube_face_mean(texels, off, lw, lh, pitch));
        }
        glog!(
            "  cube({}) level {} ({}x{} @0x{:x}):{}",
            when,
            lv,
            lw,
            lh,
            t.level_off[lv as usize],
            Bytes(line.as_bytes())
        );
    }
}

/// `gl_debug_dump_cubes()`: called from the EGL swap, after the frame's kicks
/// have completed -- the only place a read of GPU-written storage means what
/// it appears to mean.
pub fn debug_dump_cubes() {
    if !cube_dump_enabled() || !log_enabled() || cubes().frames >= 3 {
        return;
    }
    let Some(c) = context::current() else { return };
    cubes().frames += 1;
    for i in 0..cubes().n {
        let s = cubes().seen[i];
        /* the texture may be gone, or its slot reused for another one */
        if s.ctx != c.index as u32 || c.objs().textures[s.ti].mem.cpu != s.cpu {
            continue;
        }
        dump_cube_atlas(c, s.ti, 0, "swap");
    }
}

/// Whole-texture alpha scans left ([`dump_bound_texture`]): the walk is not
/// cheap, so only the first few glyph atlases are measured.
static ALPHA_SCANS: AtomicI32 = AtomicI32::new(4);

/// Debug (`gl_debug_attrib_dump`): a few texels of what the draw is about to
/// sample. A texture that renders flat is either flat in memory or sampled
/// wrongly, and nothing else in the log tells the two apart. `tw` x `rows` is
/// the texture as the sampler sees it (faces/layers stacked).
///
/// Unlike the C, every read is bounded by the allocation: the sample points
/// of a block-compressed texture are computed with the linear pitch, which
/// the store does not follow.
fn dump_bound_texture(t: &GlTexture, binding: u8, tw: u32, rows: u32) {
    if !attrib_dump_enabled() || t.mem.cpu.is_null() || !log_enabled() {
        return;
    }
    let owned = super::texture::owned_layout_of(t).is_some();
    let bpt = gles_texfmt_bytes(t.texfmt) as usize;
    let pitch = tex_pitch(tw) as usize;
    let mut line = FmtBuf::<160>::new();

    for (px, py) in [(1u32, 1u32), (tw / 4, rows / 4), (tw / 2, rows / 2), (tw * 3 / 4, rows * 3 / 4)] {
        let x = if px < tw { px } else { 0 };
        let y = if py < rows { py } else { 0 };
        let need = if t.texfmt == GLES_TEXFMT_RGB565 || bpt == 0 { 2 } else { 4 };
        let mut b = [0u8; 8];
        if owned {
            /* tiled storage: the texel through the back end, from level 0 of
             * the layer the stacked row falls in */
            let lh = t.height.max(1);
            if bpt == 0 || bpt > b.len() || y / lh >= u32::from(t.layers.max(1)) {
                continue;
            }
            let r = super::hooks::TexelRect { level: 0, layer: y / lh, x, y: y % lh, w: 1, h: 1, ..Default::default() };
            // SAFETY: `b` holds the one texel of `r` (bpt <= 8), which lies
            // inside level 0 of the layer.
            if !unsafe { super::hooks::read_texels(&super::texture::owned_bind(t), &r, b.as_mut_ptr(), bpt as u32) } {
                let _ = write!(line, " ({x},{y})=unread");
                continue;
            }
        } else {
            let off = (y as usize)
                .checked_mul(pitch)
                .and_then(|r| r.checked_add(x as usize))
                .and_then(|i| i.checked_mul(bpt.max(1)));
            let Some(off) = off.filter(|o| o.checked_add(need).is_some_and(|e| e <= t.mem.size)) else {
                continue;
            };
            // SAFETY: off + need <= mem.size of a live CPU mapping; bytes
            // need no alignment.
            unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(off), b.as_mut_ptr(), need) };
        }
        let _ = match t.texfmt {
            GLES_TEXFMT_RGBA8 => {
                write!(line, " ({x},{y})={:02x}{:02x}{:02x}{:02x}", b[0], b[1], b[2], b[3])
            }
            GLES_TEXFMT_RGBA16F | GLES_TEXFMT_R16F => write!(
                line,
                " ({x},{y})={:04x}{:04x}",
                b[0] as u32 | ((b[1] as u32) << 8),
                b[2] as u32 | ((b[3] as u32) << 8)
            ),
            _ => write!(line, " ({x},{y})={:02x}{:02x}", b[0], b[1]),
        };
    }
    glog!("  tex unit {} ({}x{} fmt {}):{}", binding, tw, rows, t.texfmt, Bytes(line.as_bytes()));
    /* Where the texture's alpha actually is. A glyph atlas that samples flat
     * is either empty (the upload never arrived) or holds its glyphs
     * somewhere other than where the text's texture coordinates look; four
     * texels cannot tell those apart, a bounding box can. */
    if owned || t.texfmt != GLES_TEXFMT_RGBA8 || ALPHA_SCANS.load(Ordering::Relaxed) <= 0 || tw < 1024 || rows >= 512 {
        return; /* not a glyph atlas's shape */
    }
    /* the last row's last texel must be inside the mapping */
    let last = (rows as usize)
        .checked_sub(1)
        .and_then(|r| r.checked_mul(pitch.checked_mul(4)?))
        .and_then(|r| r.checked_add((tw as usize).checked_mul(4)?));
    if last.is_none_or(|e| e > t.mem.size) {
        return;
    }
    ALPHA_SCANS.fetch_sub(1, Ordering::Relaxed);
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (tw, rows, 0u32, 0u32, 0u32);
    for y in 0..rows {
        // SAFETY: the last texel of the last row is inside the mapping
        // (checked above); alpha is one byte, so no alignment is needed.
        let row = unsafe {
            core::slice::from_raw_parts((t.mem.cpu as *const u8).add(y as usize * pitch * 4), tw as usize * 4)
        };

        for x in 0..tw {
            if row[x as usize * 4 + 3] != 0 {
                n += 1;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    glog!(
        "  tex unit {} alpha: {} of {} texels, box {},{}..{},{}",
        binding,
        n,
        tw.saturating_mul(rows),
        x0,
        y0,
        x1,
        y1
    );
}

/// Fill the shared fixed-function + target + clear + shader/uniform/texture parts
/// of a GlesDraw from the current context. On a GL error returns it for the
/// caller to record. Geometry (prim/index) is filled by the callers. `pgs` is
/// the context's row of the per-program cache, `staging` the per-attribute
/// staging; `program` is a live, linked program (current_drawable_program()).
/// The depth textures of one draw that the backend samples from its own
/// depth buffer ([`resolve_sampled_depth`]): each as (its texture slot, the
/// depth object's id the binding carries, `GlesTextureBind::depth_id`).
struct DepthIds {
    n: usize,
    at: [(usize, u32); 2 * CAP_SAMPLERS],
}

impl DepthIds {
    const NONE: DepthIds = DepthIds { n: 0, at: [(usize::MAX, 0); 2 * CAP_SAMPLERS] };

    /// The id texture slot `ti`'s binding carries: 0 for every texture
    /// whose texels are the texture.
    fn of(&self, ti: usize) -> u32 {
        self.at[..self.n].iter().find(|&&(s, _)| s == ti).map_or(0, |&(_, id)| id)
    }
}

/// [`super::texture::depth_for_draw`] for every 2D texture `program`'s
/// samplers read, before the draw is built: the depth a kick rendered into a
/// depth texture reaches the draw from its texels, resolved now, or from the
/// backend's own depth buffer, which the returned ids name.
fn resolve_sampled_depth(c: &mut GlContext, program: GLuint) -> DepthIds {
    let mut slots = [usize::MAX; 2 * CAP_SAMPLERS];
    let mut n = 0;
    let p = &context::objects(c.group).programs[obj_index(program)];
    for (sh, units) in [(&p.rfs, &p.fs_sampler_unit), (&p.rvs, &p.vs_sampler_unit)] {
        for (binding, gl_type) in sh.sampler_bindings() {
            if binding as usize >= CAP_SAMPLERS
                || matches!(
                    binding_type(gl_type),
                    GL_SAMPLER_CUBE_T
                        | GL_SAMPLER_CUBE_SHADOW_T
                        | GL_SAMPLER_2D_ARRAY_T
                        | GL_SAMPLER_2D_ARRAY_SHADOW_T
                        | GL_SAMPLER_3D_T
                )
            {
                continue; /* what build_common binds from the other targets */
            }
            let bound = c.bound_texture_2d[units[binding as usize] as usize];
            let slot = if bound == 0 { super::texture::default_slot(GL_TEXTURE_2D) } else { Some(bound as usize) };
            if let Some(s) = slot.filter(|_| n < slots.len()) {
                slots[n] = s;
                n += 1;
            }
        }
    }
    let mut ids = DepthIds::NONE;
    for &s in &slots[..n] {
        let id = super::texture::depth_for_draw(c, s);
        if id != 0 && ids.n < ids.at.len() {
            ids.at[ids.n] = (s, id);
            ids.n += 1;
        }
    }
    ids
}

/// What [`bind_sampler`] bound: texture slot `ti`.
struct Bound {
    ti: usize,
    layers: u16,
    incomplete: bool,
}

/// Bind to the next texture of `d`'s vertex or fragment stage what sampler
/// `binding` of `sh`, of GLSL type `gl_type`, reads: the texture of its type
/// bound to `unit`, with the unit's sampler object. None, and nothing bound,
/// for a sampler with no texels. `depth_id` is the id a texture slot's
/// binding carries ([`DepthIds::of`]).
fn bind_sampler(
    c: &GlContext,
    d: &mut GlesDraw,
    sh: &ShcShader,
    vertex: bool,
    (binding, gl_type): (u8, u16),
    unit: usize,
    depth_id: impl Fn(usize) -> u32,
) -> Option<Bound> {
    #[cfg(not(feature = "gpu-powervr"))]
    let _ = sh;
    /* the sampler's GLSL type says which binding of the unit it reads
     * (a samplerCube the cube map, a sampler2DArray the array) */
    let (bound, target) = match binding_type(gl_type) {
        GL_SAMPLER_CUBE_T | GL_SAMPLER_CUBE_SHADOW_T => (c.bound_texture_cube[unit], GL_TEXTURE_CUBE_MAP),
        GL_SAMPLER_2D_ARRAY_T | GL_SAMPLER_2D_ARRAY_SHADOW_T => (c.bound_texture_2d_array[unit], GL_TEXTURE_2D_ARRAY),
        GL_SAMPLER_3D_T => (c.bound_texture_3d[unit], GL_TEXTURE_3D),
        _ => (c.bound_texture_2d[unit], GL_TEXTURE_2D),
    };
    /* Binding 0 is the target's default texture object (ES 2.0 3.7.13),
     * which holds images like any other: dEQP-GLES2
     * texture.completeness.cube.extra_level specifies its six faces
     * with a 2D texture bound, so they land in the default cube map,
     * and expects it sampled. */
    let slot = if bound == 0 { super::texture::default_slot(target) } else { Some(bound as usize) };
    let sampler = super::es3::sampler_state(c, unit);
    /* the render-into stamp is kept by texture NAME (its slot) */
    let target_kick = slot.map_or(0, |s| framebuffer::texture_target_use(c, s));
    /* The frame that renders the texture is parked: it is submitted
     * before this draw's kick. A plain colour texture has no other
     * check: its render is found by the target change alone, which a
     * parked frame does not make
     * (docs/notes/egl-open-frame-across-make-current.md, rule 1). */
    if super::hooks::kick_parked(target_kick) {
        super::hooks::submit_parked();
    }
    /* the texture is an attachment of the framebuffer this draw
     * renders into (a feedback loop, undefined in GL): asked only
     * for a texture some kick rendered into */
    #[cfg(feature = "gpu-powervr")]
    let draws_into = target_kick != 0 && slot.is_some_and(|s| draw_target_holds(c, s));
    let (ti, t) = slot.and_then(|s| live_texture(&mut context::objects(c.group).textures, s).map(|t| (s, t)))?;
    if !t.has_image() {
        return None; /* no texture: the backend binds a black 1x1 */
    }
    /* A depth texture whose storage is deferred and that the backend
     * does not read from its depth buffer in this draw samples its
     * texels, which it must have (resolve_sampled_depth made them;
     * this is for a draw that did not pass there) */
    let depth_id = depth_id(ti);
    if t.storage_deferred && depth_id == 0 && !super::texture::ensure_storage(t) {
        return None;
    }
    /* A backend whose texture unit reads the stack itself is given one
     * layer and the count; the others get the whole stack as one 2D
     * image -- faces and array layers stacked, a 3D texture's slices
     * in a grid. */
    let layered = backend::native_layered_textures();
    let nlayers = if t.layers != 0 { t.layers as u32 } else { 1 };
    let cols = if t.grid_cols != 0 && !layered { t.grid_cols as u32 } else { 1 };
    /* saturating: the texture's own limits keep these products small,
     * and a nonsense one must not wrap into a small byte count */
    let rows = if layered {
        t.height
    } else if t.grid_cols != 0 {
        t.height.saturating_mul(nlayers.div_ceil(cols))
    } else {
        t.height.saturating_mul(nlayers)
    };
    let tw = t.width.saturating_mul(cols);

    let tb = d.bind_texture(vertex)?;
    tb.unit = binding;
    tb.format = t.texfmt;
    tb.type_ = match binding_type(gl_type) {
        GL_SAMPLER_CUBE_T | GL_SAMPLER_CUBE_SHADOW_T => GLES_TEXTYPE_CUBE,
        GL_SAMPLER_2D_ARRAY_T | GL_SAMPLER_2D_ARRAY_SHADOW_T => GLES_TEXTYPE_2D_ARRAY,
        GL_SAMPLER_3D_T => GLES_TEXTYPE_3D,
        _ => GLES_TEXTYPE_2D,
    };
    tb.layers = nlayers as u16;
    /* the whole stack, not one layer: the rows above are what the
     * hardware is told, these are what the storage holds */
    tb.bytes = if t.block_bytes != 0 {
        /* level 0: every face's block grid, back to back */
        t.block_w.saturating_mul(t.block_h).saturating_mul(t.block_bytes as u32).saturating_mul(nlayers)
    } else {
        t.level_pitch(tw)
            .saturating_mul(if layered { rows.saturating_mul(nlayers) } else { rows })
            .saturating_mul(gles_texfmt_bytes(t.texfmt))
    };
    tb.base_gpu = t.mem.gpu;
    /* the stamp names these texels at this address (0: never cached) */
    tb.content_gen = t.content_gen;
    tb.target_kick = target_kick;
    /* a depth texture the backend reads from its depth buffer
     * (texture::depth_for_draw): the texels are stale, by agreement */
    tb.depth_id = depth_id;
    tb.cpu = t.mem.cpu as *const core::ffi::c_void;
    t.last_use = stamp_over(t.last_use, draw_stamp(StampAt::Texture { group: c.group, ti: ti as u16 }));
    tb.width = tw;
    tb.height = rows;
    tb.stride_texels = t.level_pitch(tw);
    tb.bgra = (t.bgra || t.pe_order) as u8;
    /* the back end's own layout (hooks::owned_layout): `base_gpu`
     * is its start, and the rows above say nothing about it; a
     * depth texture's is its D24S8 layout (GLES_TEXBIND_OWNED_DEPTH) */
    tb.owned = super::texture::owned_kind(t);
    tb.no_alpha = texture_has_no_alpha(t) as u8;
    tb.depth_luminance = texture_depth_luminance(t) as u8;
    /* The PowerVR's native cube (gl::native_cube, pvr_native_cube):
     * the TPU samples a twiddled copy. Whether the copy is stale is
     * asked HERE, at every draw, not at bind: the texels' stamp moves
     * at every CPU write, and a kick that rendered into the cube
     * (framebuffer::texture_target_use) makes it stale too -- that
     * kick is waited for before the copy reads the texels. A face
     * rendered into by the frame still being recorded, for another
     * framebuffer than this draw's (dEQP renders a face, binds
     * another framebuffer and samples the cube with no glFlush in
     * between), has that frame submitted and waited for here, so
     * the copy is made from the image that was drawn: the stacked
     * image it would otherwise keep is not what a native-cube
     * program reads. Only a render into the cube by this draw's own
     * framebuffer (a feedback loop, undefined in GL) keeps the
     * stacked image. */
    /* The program decides, and only the program: one the online
     * compiler built with the native cube, or a table row
     * pco compiled from a real samplerCube (glsl2usc since step C;
     * emit.rs sets the flag), samples the TPU's own cube and gets
     * the copy; a stacked-cube program (pvr_native_cube off) must
     * not. The switch no longer asks for it on its own: with it on
     * by default that would hand a copy to a stacked program. The
     * PowerVR's alone: the GC7000 and the V3D sample cubes their own
     * way. */
    #[cfg(feature = "gpu-powervr")]
    if tb.type_ == GLES_TEXTYPE_CUBE && sh.native_cube & 1 != 0 {
        /* the kick that last rendered into it: GlesTextureBind's
         * target_kick, filled above, which the GC7000's tiled copy
         * reads too (one staleness source for both copies) */
        let rendered = tb.target_kick;
        let open = rendered != 0 && rendered == backend::kick_id() && (draws_into || backend::flush() != 0);
        if !open && (rendered == 0 || !backend::kick_pending(rendered) || backend::finish() == 0) {
            /* one level sampled (no mipmap filter, or a one-level
             * chain): a one-level copy, which the backend describes
             * as one level (the same rule, pvr/backend.rs) */
            let (_, _, mip_filter, mip_levels) = sampling_fields(t);
            let single = !(mip_filter != 0 && mip_levels > 1);
            /* a one-level copy is the base level alone, and the
             * bind's extent that level's: the level the sampler
             * reads and textureSize(s, 0) sizes (ES 3.0.6 3.8.13);
             * the chain's copy is from level 0, its base level in
             * the backend's image word */
            let base = if single { super::native_cube::one_level_base(t) } else { 0 };
            if let Some((gpu, bytes)) = super::native_cube::copy_from(t, rendered, single, base) {
                tb.type_ = GLES_TEXTYPE_CUBE_TWIDDLED_PROBE;
                tb.base_gpu = gpu;
                tb.content_gen = 0; /* a copy kept here: not the texture's stamp */
                tb.bytes = bytes;
                tb.width = (t.width >> base).max(1);
                tb.height = (t.height >> base).max(1);
                tb.stride_texels = tb.width;
            }
        }
    }
    /* The PowerVR's native 2D array (gl::native_array,
     * pvr_native_array; docs/es3/pvr-2darray.md): the same rules as
     * the cube's -- the program alone decides (the record's bit 1,
     * set by the online compiler when it sampled the array by layer
     * address), the copy's staleness is asked at every draw, and a
     * layer rendered into by the frame still being recorded, for
     * another framebuffer than this draw's, has that frame submitted
     * and waited for so the copy is made from what was drawn (the
     * cube's rule); only this draw's own framebuffer holding the
     * array (a feedback loop, undefined in GL) keeps the stacked
     * image. The copy is layer-major, each layer a full twiddled
     * chain: the backend describes it as a TEXTYPE_2D of one
     * layer's size with the layer count in the image word. */
    #[cfg(feature = "gpu-powervr")]
    if tb.type_ == GLES_TEXTYPE_2D_ARRAY && sh.native_cube & 2 != 0 {
        let rendered = tb.target_kick;
        let open = rendered != 0 && rendered == backend::kick_id() && (draws_into || backend::flush() != 0);
        if !open && (rendered == 0 || !backend::kick_pending(rendered) || backend::finish() == 0) {
            let (_, _, mip_filter, mip_levels) = sampling_fields(t);
            let single = !(mip_filter != 0 && mip_levels > 1);
            /* the base level alone in a one-level copy, as the
             * cube's above */
            let base = if single { super::native_cube::one_level_base(t) } else { 0 };
            if let Some((gpu, bytes)) = super::native_array::copy_from(t, rendered, single, base) {
                tb.type_ = GLES_TEXTYPE_2D_ARRAY_TWIDDLED;
                tb.base_gpu = gpu;
                tb.content_gen = 0; /* a copy kept here: not the texture's stamp */
                tb.bytes = bytes;
                tb.width = (t.width >> base).max(1);
                tb.height = (t.height >> base).max(1);
                tb.stride_texels = tb.width;
            }
        }
    }
    /* A sampler object bound to the unit replaces the texture's own
     * filters and wraps (ES 3.0 3.8.2), completeness included; the
     * texture's are put back below. Its LOD range and its compare
     * mode and function are applied too (`lod_range`, `compare_op`).
     * The swizzle is the texture's alone (3.8.2 lists it under
     * texture state). */
    let own = (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.wrap_r);
    if let Some(s) = sampler {
        (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.wrap_r) = s;
    }
    (tb.linear_filter, tb.min_linear, tb.mip_filter, tb.mip_levels) = sampling_fields(t);
    /* A PowerVR NPOT cube's chain is laid out packed
     * (texture.rs packed_npot_cube), which only the native cube's
     * copy re-lays for the TPU. Sampled as the stacked image (a
     * stacked-cube program, or no copy could be made) the TPU would
     * find level l at its power-of-two step of (6h) >> l rows, which
     * is not where it is: level 0 alone, as before the chain was
     * held. Not gated on the feature: packed_npot_cube is the back
     * end's flags (no layers walked, packed levels), which only the
     * PowerVR sets, as the layout in texture.rs is. */
    if tb.type_ == GLES_TEXTYPE_CUBE && super::texture::packed_npot_cube_of(t) {
        (tb.mip_filter, tb.mip_levels) = (0, 1);
    }
    /* The same for a PowerVR NPOT 2D array (texture.rs
     * packed_npot_array): only the native array's copy re-lays its
     * packed chain for the TPU (the bind is then
     * GLES_TEXTYPE_2D_ARRAY_TWIDDLED, untouched here). A stacked-array
     * program, or a draw with no copy, walks the stacked image by
     * the power-of-two step of its height and would not find the
     * packed levels: level 0 alone, as before the chain was held. */
    if tb.type_ == GLES_TEXTYPE_2D_ARRAY && super::texture::packed_npot_array_of(t) {
        (tb.mip_filter, tb.mip_levels) = (0, 1);
    }
    /* The Mali's 3D texture: its texture unit reads every level the
     * GL core holds after level 0 (`level_at`, src/mali/backend.rs;
     * docs/notes/mali-3d-levels.md), so it
     * is given the levels a mipmap filter walks, which the GL core
     * does not count for a grid (its `levels` stays 1). `bytes`
     * stays level 0's. Here, after the sampler object's filters are
     * in force. The PowerVR's grid keeps one level. */
    #[cfg(feature = "gpu-mali")]
    if tb.type_ == GLES_TEXTYPE_3D && t.grid_cols != 0 {
        let levels = super::native_vol::sampled_levels(t);
        tb.mip_levels = levels as u8;
        tb.mip_filter = match t.min_filter {
            _ if levels < 2 => 0,
            GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR => 2,
            _ => 1,
        };
    }
    /* The PowerVR's native 3D texture (gl::native_vol,
     * pvr_native_3d; docs/notes/pvr-3d-native.md), by the same rules
     * as the 2D array's: the program alone decides (the record's bit
     * 2), the copy's staleness is asked at every draw, and a slice
     * rendered into by the frame still being recorded, for another
     * framebuffer than this draw's, has that frame submitted and
     * waited for so the copy is made from what was drawn (the
     * cube's rule); only this draw's own framebuffer holding the
     * volume (a feedback loop, undefined in GL) keeps the grid.
     * Here, after the sampler object's filters are in force: the
     * copy holds the levels a mipmap filter walks, which the GL core
     * does not count for a 3D grid (its `levels` stays 1). */
    #[cfg(feature = "gpu-powervr")]
    if tb.type_ == GLES_TEXTYPE_3D && sh.native_cube & 4 != 0 {
        let rendered = tb.target_kick;
        let open = rendered != 0 && rendered == backend::kick_id() && (draws_into || backend::flush() != 0);
        if !open && (rendered == 0 || !backend::kick_pending(rendered) || backend::finish() == 0) {
            let levels = super::native_vol::sampled_levels(t);
            if let Some((gpu, bytes)) = super::native_vol::copy(t, rendered, levels) {
                tb.type_ = GLES_TEXTYPE_3D_TWIDDLED;
                tb.base_gpu = gpu;
                tb.content_gen = 0; /* a copy kept here: not the texture's stamp */
                tb.bytes = bytes;
                tb.width = t.width;
                tb.height = t.height;
                tb.stride_texels = t.width;
                tb.mip_levels = levels as u8;
                tb.mip_filter = match t.min_filter {
                    _ if levels < 2 => 0,
                    GL_NEAREST_MIPMAP_LINEAR | GL_LINEAR_MIPMAP_LINEAR => 2,
                    _ => 1,
                };
            }
        }
    }
    let (mode, func) = super::es3::sampler_compare(c, unit).unwrap_or((t.compare_mode, t.compare_func));
    tb.compare_op = compare_op(mode, func, t);
    tb.wrap_s = map_wrap(t.wrap_s);
    tb.wrap_t = map_wrap(t.wrap_t);
    tb.wrap_r = map_wrap(t.wrap_r);
    tb.swizzle = bind_swizzle(t);
    tb.base_level = bind_base_level(t);
    /* GL_TEXTURE_MIN_LOD and MAX_LOD, the sampler object's when one
     * is bound (ES 3.0.6 3.8.2); GL_TEXTURE_MAX_LEVEL is in
     * `mip_levels` (`sampling_fields`). A backend that does not read
     * them samples as before (the PowerVR does: pvr::texture). */
    let (min_lod, max_lod) = super::es3::sampler_lod(c, unit).unwrap_or((t.min_lod, t.max_lod));
    tb.set_lod_range(min_lod, max_lod);
    let incomplete = incomplete_reason(t, mode);
    (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.wrap_r) = own;
    if let Some(why) = incomplete {
        tb.incomplete = 1;
        // SAFETY: single-threaded by contract; no other reference is live.
        let warned = unsafe { INCOMPLETE_TEXTURE_WARNED.get() };
        if !*warned {
            *warned = true;
            glog!(
                "a texture on unit {} is incomplete and samples (0,0,0,1): {} \
                 (target 0x{:x}, {}x{}, levels {} of {}, min filter 0x{:x}, wrap 0x{:x}/0x{:x})",
                unit,
                why,
                t.target,
                t.width,
                t.height,
                t.levels,
                t.chain_levels,
                t.min_filter,
                t.wrap_s,
                t.wrap_t
            );
        }
    }
    dump_bound_texture(t, binding, tw, rows);
    Some(Bound { ti, layers: t.layers, incomplete: incomplete.is_some() })
}

fn build_common(
    c: &mut GlContext,
    pgs: &mut [ProgGpu; MAX_PROGRAMS],
    staging: AttribStaging<'_>,
    d: &mut GlesDraw,
    program: GLuint,
    vtx_first: u32,
    vtx_count: u32,
    vtx_known: Option<shaderc::VtxKey>,
) -> Result<(), DrawError> {
    const FUNC: &str = "build_common";

    #[cfg(feature = "gpu-mali")]
    repeat::forget();
    d.reset();
    #[cfg(not(feature = "gpu-powervr"))]
    let _ = vtx_known;
    /* each section below is a step of draw_steps.rs */
    let mut clock = draw_steps::Timer::start();

    /* without a sampler there is no depth texture to bring up to date, and
     * no table of them to fill */
    let has_samplers =
        obj_index(program) < MAX_PROGRAMS && context::objects(c.group).programs[obj_index(program)].has_samplers;
    let depth_ids = has_samplers.then(|| resolve_sampled_depth(c, program));
    /* the depth a sampled texture is brought up to (the wait for the kick
     * that rendered it and the copy into its texels, or the submit of that
     * kick when the backend samples the buffer itself) is the textures'
     * time, not the program's */
    clock.lap(Step::GlTextures);
    resolve_draw_target(c, d)?;
    set_sample_state(c, d);
    d.instance_count = draw_instances();
    d.instance_id = DRAW_INSTANCE_ID.load(Ordering::Relaxed);
    /* the active occlusion query counts this draw (the pending clear, the
     * only other thing a draw can carry, is never counted) */
    d.occlusion_query = super::es3::occlusion_query(c);

    /* shaders + their uploaded USC */
    let p = &context::objects(c.group).programs[obj_index(program)];
    let pg = &mut pgs[obj_index(program)];
    if ensure_prog_gpu(pg, &p.rvs, &p.rfs) != 0 {
        return Err((GL_OUT_OF_MEMORY, FUNC));
    }
    d.vs = &p.rvs;
    d.fs = &p.rfs;
    d.vs_usc_gpu = pg.vs_usc.gpu;
    d.fs_usc_gpu = pg.fs_usc.gpu;
    d.vs_output_size_dwords = p.rvs.vs_output_size as u32;

    /* The sampler-state variant this draw's bound samplers ask for (see
     * `draw_lod_key`): the program's two stages as compiled for the key,
     * with the same interface -- varyings, uniforms, samplers, attributes
     * -- so only the code the draw points at changes. Blend variants below
     * are of its fragment shader. */
    let lod_key = draw_lod_key(c, pg, p, d);
    let lod = if lod_key.iter().all(|k| k.is_none()) { None } else { lod_variant_for(pg, &p.rvs, &p.rfs, lod_key) };
    /* copies for the blend variant's compile: `pg` is borrowed mutably there */
    let lod_shaders = lod.map(|i| (pg.lod_var[i].vs, pg.lod_var[i].fs));
    let fs_lod_key = lod.map_or(shaderc::LodKey::NONE, |i| pg.lod_var[i].key[1]);
    if let Some(i) = lod {
        let v = &pg.lod_var[i];
        d.vs = &v.vs;
        d.fs = &v.fs;
        if !v.key[0].is_none() {
            d.vs_usc_gpu = v.vs_usc.gpu;
        }
        if fs_rebuilt(v.key) {
            d.fs_usc_gpu = v.fs_usc.gpu;
        }
    }
    let (base_vs, base_fs): (&ShcShader, &ShcShader) = match &lod_shaders {
        Some((vs, fs)) => (vs, fs),
        None => (&p.rvs, &p.rfs),
    };
    /* The vertex-input variant the bound arrays ask for (see
     * `draw_vtx_key`): the vertex shader compiled for their formats and the
     * vertex half of the sampler-state key, with the program's interface,
     * so the fragment shader above stays the draw's. Without it, the keyed
     * arrays are converted below as before. A uniform-value variant
     * (`uvar`) is compiled for the same keys and takes its place. */
    #[cfg(feature = "gpu-powervr")]
    let vtx_key = match vtx::for_draw(c, pg, p, program, lod_key[0], vtx_known) {
        Some((k, vs, usc_gpu)) => {
            d.vs = vs;
            d.vs_usc_gpu = usc_gpu;
            k
        }
        None => shaderc::VtxKey::NONE,
    };
    /* what the plane key below compiles for, once the textures are bound */
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    let (w128_lod, w128_base_vs) = (lod.map_or([shaderc::LodKey::NONE; 2], |i| pg.lod_var[i].key), *base_vs);

    /* blending: swap in the FS variant compiled for this blend state, and
     * pass the state on as well for a backend that blends in hardware */
    /* blending is ignored for an integer buffer (ES 3.0 4.1.8); on a back
     * end with a blend enable per target ([`per_target_blend_enable`]) an
     * integer target 0 does not keep the others from blending */
    d.blend = c.blend && draw_blends_a_target(d);
    d.blend_src_rgb = map_blend_factor(c.blend_src) as u8;
    d.blend_dst_rgb = map_blend_factor(c.blend_dst) as u8;
    d.blend_src_alpha = map_blend_factor(c.blend_src_a) as u8;
    d.blend_dst_alpha = map_blend_factor(c.blend_dst_a) as u8;
    d.blend_eq_rgb = map_blend_eq(c.blend_eq) as u8;
    d.blend_eq_alpha = map_blend_eq(c.blend_eq_a) as u8;
    d.blend_color = c.blend_color; /* GLclampf is f32 */
    /* worked out once for the blend key and the colour write below */
    let channels_off = disabled_channels(c);
    let several = d.num_targets > 1;
    let mut stencil_only_variant = false; /* see below; folded into d.color_write */
    let mut fs: &ShcShader = base_fs;
    /* the draw's fragment shader is a blend variant (see wide128_select) */
    let mut fs_blend = false;
    {
        /* The V3D blends, masks colour and faces in fixed function (the TLB,
         * CFG_BITS), and its fragment shader is part of the linked program:
         * there is no variant of it to ask for, so its key is always 0 and the
         * program's own FS is the draw's. The keys below are the PowerVR's
         * (and the GC7000's winding). */
        let v3d = cfg!(feature = "gpu-v3d");
        /* The GC7000 blends and masks in its pixel engine as well: its table
         * has no blend variants, and its only key is the winding twin below.
         * (Its draws used to ask for a blend variant, miss it, and draw the
         * plain shader -- right there, and a refusal now.) The Mali blends
         * through its blend descriptor, read by the fragment shader's BLEND
         * instruction (driver/docs/nanopc-t6-mali.md; v10.xml `Blend`): no
         * variant either, and the modes the descriptor cannot express need
         * a blend shader, which is the back end's, not a key's. */
        let fixed_function_blend = v3d || cfg!(feature = "gpu-vivante") || cfg!(feature = "gpu-mali");
        let mut key = if fixed_function_blend { 0 } else { blend_key(c, several, channels_off) };
        /* A colour mask with every channel off is normally an ISP tag-write
         * disable (no fragment shader runs, GlesDraw::color_write = false). A
         * shader with `discard` runs as a punch-through pass whose depth and
         * stencil update wait for the USC's visibility feedback, so with the
         * tags disabled the stencil op never happens (femtovg zeroes its
         * stencil exactly this way, gl_test case 38). Such draws run the
         * ZERO/ONE blend variant instead: the shader executes, its output
         * writes the destination colour back unchanged. */
        /* The shader without its discards (`LodKey::no_kill`) is not such a
         * shader: its draw is a tag-write disable like any other. */
        let stencil_only_discard =
            !fixed_function_blend && channels_off == 0xf && p.rfs.uses_discard != 0 && !fs_lod_key.no_kill();

        if stencil_only_discard {
            /* in the target's class: the colour written back is read and
             * packed as the target holds it (an F16X4 or sRGB pixel is two
             * dwords of halves, not one of bytes; several sRGB attachments
             * hold RGBA8 bytes, `SHC_BLEND_KEY_SRGB_ENCODED`) */
            let cls = if gles_surf_is_srgb(d.target_format) && several {
                SHC_RT_RGBA8
            } else {
                target_rt_class(d.target_format, several)
            };
            key = shc_blend_key(SHC_BF_ZERO, SHC_BF_ONE, SHC_BF_ZERO, SHC_BF_ONE, SHC_BLEND_ADD, SHC_BLEND_ADD)
                | shc_blend_key_target(cls, 0);
        }
        /* gl_FrontFacing where the sense is compiled in rather than draw state
         * (the GC7000: see `YakoglBackend::front_facing_shader_variant`). Two
         * things decide which binary a draw wants, and they compose:
         * glFrontFace, and whether the target is y-flipped -- a flip reverses
         * the winding the rasteriser sees, which is the same asymmetry the cull
         * direction needs. So the variant is taken when exactly one of the two
         * is set, and only for a shader that reads gl_FrontFacing at all; every
         * other shader keeps key 0 and its single binary. */
        if backend::front_facing_shader_variant()
            && p.rfs.reads_front_facing != 0
            && ((c.front_face == GL_CW) ^ framebuffer::fb_flip_y(c))
        {
            key = SHC_VIV_KEY_FRONT_FLIPPED;
        }
        /* A variant the draw needs and cannot have refuses the draw: drawn
         * with the plain shader it would be a picture of another blend state
         * (the PowerVR's subtract variants never built, and fragment_ops
         * drew them as replaces, am62p-board ba0966d7). ES has no error for
         * it: counted (yakogl_draws_refused) and logged; the pending clear
         * below is left for the next draw. */
        match fs_variant_for(pg, base_vs, base_fs, key, fs_lod_key) {
            Ok(Some(slot)) => {
                let v = &pg.fs_var[slot];

                fs_blend = true;
                fs = &v.sh;
                d.fs = &v.sh;
                d.fs_usc_gpu = v.usc.gpu;
                if stencil_only_discard {
                    stencil_only_variant = true;
                }
            }
            Ok(None) => {}
            Err(why) => {
                backend::note_draw_refused(why, key);
                return Err((GL_NO_ERROR, FUNC));
            }
        }
    }

    /* Fuse a pending glClear into this kick, with the write masks applied: a
     * buffer whose mask is entirely off is not cleared, and an empty scissor
     * box clears nothing. A clear that needs the quad was drawn as its own
     * object before this draw (settle_quad_clear), so `quad` is false here;
     * if it were not, fusing it whole is what this always did. */
    let pc = pending_clear_of(c);
    if pc.color || pc.depth || pc.stencil {
        let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);
        match plan_bound_clear(c, pc, (d.target_w, d.target_h, d.target_gpu != 0), has_depth, has_stencil) {
            Some(mut cp) => {
                /* a clear of several channel groups was emitted before the
                 * draw (settle_split_clear); one that reaches it anyway is
                 * refused by name: its colour clear is dropped with
                 * GL_INVALID_OPERATION, the draw and the depth/stencil
                 * clears go on */
                let mask = dense_target_mask(d, pc.state.target_mask);
                let (groups, n) = clear_channel_groups(c, d, &cp, pc.rgba, mask);
                if n > 1 {
                    // SAFETY: single-threaded by contract; no other reference is live.
                    let logged = unsafe { REFUSED_UNEVEN_CLEAR.get() };
                    if !*logged {
                        *logged = true;
                        glog!(
                            "clear refused: its targets take different values {:x?} (the channels or the alpha \
                             their formats lack), a draw carries one clear value, and the clear was not split \
                             before the draw",
                            &groups[..n]
                        );
                    }
                    c.set_error(GL_INVALID_OPERATION, FUNC);
                    (cp.color, cp.color_mask) = (false, 0);
                }
                apply_clear_plan(d, &cp, pc, groups[0])
            }
            None => {
                pc.color = false;
                pc.depth = false;
                pc.stencil = false;
            }
        }
    } else {
        take_pending_ds_clears(d, pc, framebuffer::fb_target_depth_stencil(c));
    }
    prepare_ds_images(c, d);

    clock.lap(Step::GlProgram);

    /* uniforms: upload each stage's block (VS at 0, FS after it, 16-byte
     * aligned for the DMA) and point the stage at its block. The FS block
     * is the variant's: a CONSTANT_* blend variant reads glBlendColor from
     * 4 dwords after the app uniforms. */
    let (fs_uniform_dwords, fs_blend_consts_off, fs_usc_dw) = (fs.uniform_dwords, fs.blend_consts_off, fs.usc_dw);
    {
        /* one reference to the group, split by field: the program is
         * written while the texture table is read */
        let o = context::objects(c.group);
        if o.programs[obj_index(program)].has_layered_samplers {
            fill_sampler_layer_uniforms(
                &mut o.programs[obj_index(program)],
                &o.textures,
                &c.bound_texture_2d_array,
                &c.bound_texture_3d,
            );
        }
        let rows = depth_range_rows(pg, &o.programs[obj_index(program)]);
        write_depth_range_rows(&mut o.programs[obj_index(program)], &rows, c.depth_range);
    }
    /* A stage whose code reads its uniform blocks in place
     * (docs/notes/pvr-ubo-memory-load.md §9) gets the ranges bound to them,
     * and its buffers are stamped with this draw: nothing of a block is
     * copied into its array, and it hands over only the array's dwords the
     * code reads. Every other stage's members are copied into its array. */
    // SAFETY: d.vs and d.fs point at the program's or its variants' records,
    // live for the draw.
    let in_place = unsafe { [shaderc::block_reads_in_place(&*d.vs), shaderc::block_reads_in_place(&*d.fs)] };
    super::program::fill_uniform_blocks(c, program, [in_place[0].is_none(), in_place[1].is_none()]);
    super::program::bind_uniform_blocks(c, program, d, [in_place[0].is_some(), in_place[1].is_some()]);
    /* glBlendColor lives in the block a blend variant reads, right after the
     * application's own uniforms; put it in the host-side array too, so the
     * backend's snapshot carries it (the array keeps BLEND_CONSTS_DWORDS
     * past the block for exactly this). */
    if fs_uniform_dwords != 0 && fs_blend_consts_off != SHC_NO_BLEND_CONSTS {
        let off = fs_blend_consts_off as usize;
        let bc = c.blend_color;
        let blk = c.objs().programs[obj_index(program)].fs_block_with_blend_mut();

        if off + 4 <= blk.len() {
            blk[off..off + 4].copy_from_slice(&bc);
        }
    }
    /* The numbers the PowerVR's code reads behind its array, likewise. */
    let with_constants = {
        let p = &mut c.objs().programs[obj_index(program)];
        // SAFETY: d.vs and d.fs as above.
        let (vs, fs) = unsafe { (&*d.vs, &*d.fs) };
        [p.append_constants(GL_VERTEX_SHADER, vs), p.append_constants(GL_FRAGMENT_SHADER, fs)]
    };
    let p = &c.objs_ref().programs[obj_index(program)];
    {
        /* each stage at most its half of the staging buffer (default block
         * and, on the V3D, uniform blocks: staging_stage_dwords); the FS
         * half starts behind the VS block as uploaded */
        let room = staging_stage_dwords(&p.rvs, &p.rfs) as u16;
        let vs_dw = with_constants[0].unwrap_or(p.rvs.uniform_dwords).min(room).min(in_place[0].unwrap_or(u16::MAX));
        let fs_dw = with_constants[1].unwrap_or(fs_uniform_dwords).min(room).min(in_place[1].unwrap_or(u16::MAX));
        let fs_app_dw = p.rfs.uniform_dwords.min(fs_dw);
        let fs_off = (vs_dw as usize * 4 + 15) & !15usize;
        /* a back end that reads the host arrays only (`uniforms_host_only`:
         * each GPU's table sets it) never reads the staging copy: no reserve,
         * no put (the fields below are set as ever) */
        let host_only = backend::uniforms_host_only();
        if !host_only && (vs_dw != 0 || fs_dw != 0) && pg.uniforms.cpu.is_null() {
            /* no CPU view: the kick reads the block itself, so a block a
             * pending kick reads is not rewritten (staging_reserve) */
            let bytes = pg.uniforms.size;
            let uniforms_at = StampAt::Uniforms { group: c.group, prog: obj_index(program) as u16 };
            if staging_reserve(&mut pg.uniforms, &mut pg.uniforms_kick, uniforms_at, bytes) != 0 {
                return Err((GL_OUT_OF_MEMORY, FUNC));
            }
        }
        /* a failing upload leaves the previous draw's values: the draw is refused */
        let mut rc = 0;
        #[cfg(feature = "host-test")]
        if (vs_dw != 0 || fs_dw != 0) && (!host_only || fs_dw > p.fs_uniform_alloc) {
            UNIFORM_UPLOADS.fetch_add(1, Ordering::Relaxed);
        }
        if vs_dw != 0 {
            /* the block holds min(uniform_dwords, room) = vs_dw dwords,
             * less the compiler's constants, which a host-only back end's
             * code alone has */
            let blk = p.vs_block();
            if !host_only {
                rc |= put(&mut pg.uniforms, 0, dword_bytes(&blk[..(vs_dw as usize).min(blk.len())]));
            }
            d.vs_uniform_gpu = pg.uniforms.gpu;
            d.vs_uniform_dwords = vs_dw;
            /* The backend snapshots the block into the frame's own arena
             * (else draws that share a program in one kick would all read
             * the last one). Hand it the program's host-side array, not the
             * GPU buffer: that buffer belongs to the program and what it
             * holds between the copy above and the backend's read is the
             * program's business, while this array is the values the
             * application set (upstream 98f7331). */
            d.vs_uniform_cpu = p.vs_uniforms as *const c_void;
        }
        if fs_dw != 0 {
            /* a variant whose block is larger than the program's array is
             * read from the GPU buffer (below), so that one is filled even
             * on a host-only backend */
            let host_only = host_only && fs_dw <= p.fs_uniform_alloc;
            if fs_app_dw != 0 && !host_only {
                let blk = p.fs_block();
                rc |= put(&mut pg.uniforms, fs_off, dword_bytes(&blk[..(fs_app_dw as usize).min(blk.len())]));
            }
            if !host_only
                && fs_blend_consts_off != SHC_NO_BLEND_CONSTS
                && fs_blend_consts_off as u32 + 4 <= fs_dw as u32
            {
                rc |= put(&mut pg.uniforms, fs_off + fs_blend_consts_off as usize * 4, dword_bytes(&c.blend_color));
            }
            d.fs_uniform_gpu = pg.uniforms.gpu + fs_off as u64;
            d.fs_uniform_dwords = fs_dw;
            /* the block the shader declares (a blend variant's with its
             * constants), not the compiler's numbers behind it */
            dump_small_fs_block(fs_usc_dw, p, fs_uniform_dwords.min(fs_dw));
            /* as the vertex stage above. The variant's block is the shader's
             * uniforms plus the blend constants, which is what the array
             * holds; a variant that somehow asks for more than that keeps
             * the GPU buffer's view, which is always large enough. */
            d.fs_uniform_cpu = if fs_dw <= p.fs_uniform_alloc {
                p.fs_uniforms as *const c_void
            } else if pg.uniforms.cpu.is_null() {
                core::ptr::null()
            } else {
                // SAFETY: fs_off is inside the uniforms allocation
                // (2 * room * 4 + 16 bytes, vs_dw and fs_dw at most room).
                unsafe { (pg.uniforms.cpu as *const u8).add(fs_off) as *const c_void }
            };
        }
        if rc != 0 {
            return Err((GL_OUT_OF_MEMORY, FUNC));
        }
    }

    clock.lap(Step::GlUniforms);

    /* attributes: each VS input, resolved through the VS attrib map */
    let mut na = 0usize;
    let mut staged_apps = 0u32; /* attribute indices staged into `scratch` by this draw */
    for sa in p.vertex_inputs() {
        if na >= MAX_DRAW_ATTRIBS {
            break;
        }
        if sa.location >= 16 {
            continue;
        }
        let app = p.attrib_app_index[sa.location as usize] as usize; /* glBindAttribLocation remap */
        if app >= MAX_VERTEX_ATTRIBS {
            continue;
        }
        let ga = c.attribs[app];
        let comps = ga.size as u8;
        let slot = na;
        let pa = &mut d.attribs[na];
        na += 1;
        /* an array with a divisor: element i / divisor for instance i (a
         * plain draw is one instance, so every vertex reads element 0);
         * draw_instanced lets a divisor through here for more than one
         * instance only up to the backend's max_instance_divisor */
        let inst = ga.enabled && ga.divisor != 0;
        let a_first = if inst { 0 } else { vtx_first };
        let a_count = if inst { draw_instances().div_ceil(ga.divisor) } else { vtx_count };

        pa.vi_reg = sa.vi_reg;
        pa.components = comps;
        pa.format = GLES_ATTRIBF_FLOAT32;
        pa.normalized = 0;
        pa.cpu = core::ptr::null();
        pa.cpu_bytes = 0;
        pa.per_instance = inst as u8;
        pa.divisor = if inst { ga.divisor.min(u32::from(u16::MAX)) as u16 } else { 0 };

        /* Where this input is staged: the attribute index's scratch, unless
         * another input of this draw already staged there (two inputs bound
         * to one index read it with their own widths). */
        let (m, kick, at) = if staged_apps & (1u32 << app) != 0 {
            (&mut staging.dup[slot], &mut staging.dup_kick[slot], StampAt::DupStaging(slot as u8))
        } else {
            (&mut staging.scratch[app], &mut staging.kick[app], StampAt::AttribStaging(app as u8))
        };

        if !ga.enabled {
            /* no array: every vertex reads the glVertexAttrib* value, a
             * zero-stride fetch of the input's width from scratch */
            if m.reserve(kick, at, 16) != 0 || m.put(dword_bytes(&c.current_attrib[app])) != 0 {
                return Err((GL_OUT_OF_MEMORY, FUNC));
            }
            staged_apps |= 1u32 << app;
            pa.components = sa.components;
            pa.stride = 0;
            pa.offset = 0;
            let m = &m.mem;
            pa.buffer_gpu = m.gpu;
            pa.cpu = m.cpu; /* per-draw copy: the staging is shared */
            pa.cpu_bytes = if m.cpu.is_null() { 0 } else { 16 };
            let extent = u64::from(pa.components) * 4;
            if !fetch_fits(pa, a_count, extent, 16) {
                return Err(refuse_fetch(app, pa, a_count, extent, 16));
            }
            continue;
        }
        let mut vb = None;
        if ga.buffer != 0 {
            match buffer_table::live(c.group, ga.buffer) {
                Some(b) if !b.mem.impl_.is_null() => vb = Some(b),
                _ => return Err((GL_INVALID_OPERATION, FUNC)),
            }
        } else if attrib_elem_bytes(&ga) != 0 && ga.offset < CLIENT_POINTER_FLOOR {
            /* ES 2.0.25 2.9: an array whose buffer binding is zero is read
             * from client memory at its pointer. A pointer this small is an
             * offset into a buffer that is not bound (or was deleted): the
             * read would fault, so the draw is refused by name instead. */
            if CLIENT_ARRAY_LOGS.load(Ordering::Relaxed) > 0 && log_enabled() {
                CLIENT_ARRAY_LOGS.fetch_sub(1, Ordering::Relaxed);
                glog!(
                    "{}: attribute {} is a client array at {:#x} (no ARRAY_BUFFER binding): refused",
                    FUNC,
                    app,
                    ga.offset
                );
            }
            return Err((GL_INVALID_OPERATION, FUNC));
        }
        /* The bytes vertices a_first .. a_first + a_count - 1 span from the
         * array's offset: the last element starts at (last * stride) and is
         * `elem` bytes long. u64 cannot overflow (u32 * < 2^31 + ...). */
        let array_end = |elem: u64| -> Option<u64> {
            let last = (a_first as u64 + a_count as u64).checked_sub(1)?;
            (ga.offset as u64).checked_add(last * attrib_stride(&ga) as u64 + elem)
        };
        #[cfg(feature = "gpu-powervr")]
        {
            let raw = vtx_key.at(sa.location);
            if let Some(vb) = vb.as_deref_mut().filter(|_| !raw.is_none()) {
                /* the draw's vertex shader decodes this array
                 * (`raw_attrib_format`): its elements are moved as whole dwords,
                 * in place, as the fetch reads float32, and no more of them
                 * than the input has components: a component never lies in a
                 * later dword than its own index, and the register after the
                 * input's is the next input's (`powervr::abi::vtxin_reg`) */
                pa.components = (raw.dwords() as u8).min(sa.components);
                pa.format = GLES_ATTRIBF_RAW;
                pa.stride = attrib_stride(&ga);
                /* the vertices' elements in the source format lie inside the
                 * data store, as for an array fetched as it lies (an indexed
                 * draw that is not staged passes vertex 0 only, see
                 * draw_elements) */
                let elem = u64::from(raw.element_bytes());
                let offset = (ga.offset as u64).checked_add(a_first as u64 * pa.stride as u64);
                match (array_end(elem), offset.and_then(|o| u32::try_from(o).ok())) {
                    (Some(end), Some(offset)) if a_count != 0 && end <= vb.size as u64 => pa.offset = offset,
                    _ => return Err((GL_INVALID_OPERATION, FUNC)), /* the array runs past the VBO */
                }
                pa.buffer_gpu = vb.mem.gpu;
                pa.buffer_bytes = vb.size as u64;
                vb.last_use =
                    stamp_over(vb.last_use, draw_stamp(StampAt::Buffer { group: c.group, bi: ga.buffer as u16 }));
                /* the dwords of the last element, up to three bytes past the
                 * data store: inside the allocation (`raw_attrib_format`) */
                let (extent, avail) =
                    (u64::from(pa.components) * 4, (vb.mem.size as u64).saturating_sub(u64::from(pa.offset)));
                if !fetch_fits(pa, a_count, extent, avail) {
                    return Err(refuse_fetch(app, pa, a_count, extent, avail));
                }
                continue;
            }
        }
        if let Some((vb, f)) = vb.as_deref_mut().zip(attrib_in_place(&ga, sa.components)) {
            /* in a VBO, in a format the backend's vertex fetch reads: fetched
             * in place. Every vertex of the range must lie inside the buffer
             * (an indexed draw that is not staged passes vertex 0 only; its
             * indices are not read, see draw_elements). */
            (pa.components, pa.format, pa.normalized, pa.stride) = (f.components, f.format, f.normalized, f.stride);
            match f.at(ga.offset, a_first, a_count, vb.size as u64) {
                Some(offset) => pa.offset = offset,
                /* the array runs past the VBO: nothing downstream could tell
                 * a bad GPU address from a good one, so say which attribute */
                None => {
                    if ATTRIB_RANGE_LOGS.load(Ordering::Relaxed) > 0 && log_enabled() {
                        ATTRIB_RANGE_LOGS.fetch_sub(1, Ordering::Relaxed);
                        glog!(
                            "yakogl: attribute {} fetches {} vertices of {} bytes at {} stride {} from a {}-byte buffer: out of range",
                            app,
                            a_count,
                            f.elem,
                            f.offset(ga.offset, a_first).unwrap_or(u64::MAX),
                            pa.stride,
                            vb.size
                        );
                    }
                    return Err((GL_INVALID_OPERATION, FUNC));
                }
            }
            pa.buffer_gpu = vb.mem.gpu;
            /* the store's size: the range check above held the draw's
             * vertices to it */
            pa.buffer_bytes = vb.size as u64;
            vb.last_use = stamp_over(vb.last_use, draw_stamp(StampAt::Buffer { group: c.group, bi: ga.buffer as u16 }));
            if attrib_dump_enabled() && f.format == GLES_ATTRIBF_FLOAT32 && !vb.mem.cpu.is_null() && log_enabled() {
                /* debug: the first vertices of an in-place stream */
                for v in 0..a_count.min(24) {
                    let mut v4 = [0.0f32; 4];

                    // SAFETY: debug aid; reads the vertices this draw is
                    // about to fetch from the VBO's mapping (range checked
                    // above for the whole draw).
                    unsafe {
                        let base = (vb.mem.cpu as *const u8).add(pa.offset as usize);
                        core::ptr::copy_nonoverlapping(
                            base.add(v as usize * pa.stride as usize),
                            v4.as_mut_ptr() as *mut u8,
                            pa.components as usize * 4,
                        );
                    }
                    dump_in_place_vertex(sa.vi_reg, v, &v4[..pa.components as usize]);
                }
            }
            let avail = (vb.size as u64).saturating_sub(u64::from(pa.offset));
            if !fetch_fits(pa, a_count, f.elem, avail) {
                return Err(refuse_fetch(app, pa, a_count, f.elem, avail));
            }
            continue;
        }

        /* client-side array, a packed format, or an array narrower than
         * the input: the vertex range is converted to packed float32 of
         * the input's width in a scratch buffer */
        pa.components = sa.components;
        if let Some(vb) = vb {
            match array_end(attrib_elem_bytes(&ga) as u64) {
                Some(end) if a_count != 0 && end <= vb.size as u64 => {}
                _ => return Err((GL_INVALID_OPERATION, FUNC)), /* the array runs past the VBO */
            }
            let src = if vb.mem.cpu.is_null() {
                core::ptr::null()
            } else {
                // SAFETY: offset .. end was just checked against the VBO's size.
                unsafe { (vb.mem.cpu as *const u8).add(ga.offset) }
            };
            let r = convert_attrib(
                m,
                kick,
                at,
                &ga,
                src,
                Some(&mut vb.mem),
                ga.offset,
                a_first,
                a_count,
                sa.components as u32,
            );
            if r != 0 {
                return Err((GL_OUT_OF_MEMORY, FUNC));
            }
        } else if convert_attrib(
            m,
            kick,
            at,
            &ga,
            ga.offset as *const u8,
            None,
            0,
            a_first,
            a_count,
            sa.components as u32,
        ) != 0
        {
            return Err((GL_OUT_OF_MEMORY, FUNC));
        }
        staged_apps |= 1u32 << app;
        let m = &m.mem;
        pa.stride = sa.components as u32 * 4;
        pa.offset = 0;
        pa.buffer_gpu = m.gpu;
        /* The scratch is one buffer per attribute index, rewritten by the
         * next draw while this one is still waiting in the kick: hand the
         * backend the CPU bytes so it keeps a per-draw copy. */
        pa.cpu = m.cpu;
        pa.cpu_bytes = if m.cpu.is_null() {
            0
        } else {
            /* convert_attrib() allocated this many bytes: it fits a usize, and
             * a count beyond u32 bytes is not a draw the backend can take */
            match u32::try_from(a_count as u64 * sa.components.min(4) as u64 * 4) {
                Ok(n) => n,
                Err(_) => return Err((GL_OUT_OF_MEMORY, FUNC)),
            }
        };
        /* convert_attrib() packs rows of at most four floats */
        let (extent, avail) = (u64::from(pa.components) * 4, u64::from(a_count) * u64::from(sa.components.min(4)) * 4);
        if !fetch_fits(pa, a_count, extent, avail) {
            return Err(refuse_fetch(app, pa, a_count, extent, avail));
        }
    }
    d.num_attribs = na as u8;

    clock.lap(Step::GlAttribs);

    /* Textures: each sampler binding of a stage reads the texture bound to
     * the unit its glUniform1i named; GlesTextureBind::unit is the sampler
     * binding (the descriptor slot), not the GL unit. The vertex stage has
     * its own descriptors -- Qt Quick 3D reads bone matrices and morph
     * targets from a texture in the vertex shader. */
    /* Cube maps this draw samples, dumped once the loop below has let go of
     * the context (`dump_cube_atlas` drains the GPU, which needs it whole).
     * Upstream dumps each one inside the loop, so with two cube maps in one
     * draw the two dumps arrive after both binding lines rather than
     * interleaved. */
    let mut cube_bindings = [(0usize, 0u8); GLES_MAX_TEX_BINDS];
    let mut num_cube_bindings = 0usize;
    /* a sampler the program uses reads an incomplete texture: counted once
     * per draw below (INCOMPLETE_TEXTURE_DRAWS) */
    let mut samples_incomplete = false;
    let sampler_stages: u8 = if has_samplers { 2 } else { 0 };
    for stage in 0..sampler_stages {
        let (sh, units) = if stage == 1 { (&p.rfs, &p.fs_sampler_unit) } else { (&p.rvs, &p.vs_sampler_unit) };
        let dst_max = if stage == 1 { GLES_MAX_TEX_BINDS } else { crate::backend::GLES_VS_TEX_UNITS };

        /* One binding per sampler, and per ELEMENT of an array of samplers.
         * The link refused a stage with more than `dst_max` of them
         * (program.rs `check_sampler_counts`). */
        for (binding, gl_type) in sh.sampler_bindings() {
            let ndst = if stage == 1 { d.num_textures } else { d.num_vs_textures };

            if ndst as usize >= dst_max {
                break;
            }
            if binding as usize >= CAP_SAMPLERS {
                continue;
            }
            let unit = units[binding as usize] as usize;
            let depth_id = |ti| depth_ids.as_ref().map_or(0, |ids| ids.of(ti));
            let Some(b) = bind_sampler(c, d, sh, stage != 1, (binding, gl_type), unit, depth_id) else { continue };
            samples_incomplete |= b.incomplete;
            if b.layers >= 2 && num_cube_bindings < cube_bindings.len() {
                cube_bindings[num_cube_bindings] = (b.ti, binding);
                num_cube_bindings += 1;
            }
        }
    }
    /* The GC7000's 128-bit plane key, from the textures just bound: the
     * stages that sample an RGBA32F/UI/I texture as two planes take the
     * variant that joins them (wide128_select). */
    #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
    {
        let p = &context::objects(c.group).programs[obj_index(program)];
        if let Err(why) = wide128_select(pg, p, d, w128_lod, &w128_base_vs, fs_blend) {
            backend::note_draw_refused(why, 0);
            return Err((GL_NO_ERROR, FUNC));
        }
    }
    #[cfg(not(all(feature = "gpu-vivante", feature = "shaderc-online")))]
    let _ = fs_blend;
    /* Not gated on the per-draw dump: that one is switched off after the
     * second frame, and a Quick 3D scene samples its prefiltered probe long
     * after. Three lines-per-level dumps of at most four cube maps is
     * nothing next to a frame's worth of draw dumps. Opt-in
     * (`gl_debug_set_cube_dump`): the binding line is one per draw. */
    if cube_dump_enabled() && log_enabled() {
        for &(ti, unit) in &cube_bindings[..num_cube_bindings] {
            dump_cube_atlas(c, ti, unit, "draw");
        }
    }

    if samples_incomplete {
        context::count_saturating(&INCOMPLETE_TEXTURE_DRAWS);
    }
    clock.lap(Step::GlTextures);

    /* fixed-function render state */
    d.depth_range = c.depth_range;
    d.viewport = c.viewport;
    d.flip_y = framebuffer::fb_flip_y(c);

    /* ES 2.0 4.1.4 / 4.1.6: with no depth buffer the depth test always
     * passes and nothing is written; with no stencil buffer the stencil test
     * always passes and nothing is written. The target keeps a depth/stencil
     * buffer of its own whether GL says one exists or not, so a framebuffer
     * object with no such attachment has to be told here, or GL_DEPTH_TEST
     * would test against a buffer the application never asked for. */
    let (has_depth, has_stencil) = framebuffer::fb_target_depth_stencil(c);

    d.depth_test = c.depth_test && has_depth;
    d.polygon_offset = c.polygon_offset_fill;
    d.polygon_offset_factor = c.polygon_offset_factor;
    d.polygon_offset_units = c.polygon_offset_units;
    d.depth_func = map_cmp(c.depth_func);
    d.depth_write = c.depth_mask && has_depth;

    d.cull = map_cull(c);
    d.line_width = c.line_width;

    d.scissor = c.scissor_test;
    d.scissor_rect = c.scissor;

    d.stencil = c.stencil_test && has_stencil;
    d.stencil_func = map_cmp(c.stencil_func);
    d.stencil_ref = c.stencil_ref as u8;
    d.stencil_cmp_mask = c.stencil_mask as u8;
    d.stencil_write_mask = if has_stencil { c.stencil_writemask as u8 } else { 0 };
    d.stencil_sfail = map_stencil_op(c.stencil_sfail);
    d.stencil_dpfail = map_stencil_op(c.stencil_dpfail);
    d.stencil_dppass = map_stencil_op(c.stencil_dppass);
    d.front_cw = c.front_face == GL_CW;
    d.stencil_back_func = map_cmp(c.stencil_back_func);
    d.stencil_back_ref = c.stencil_back_ref as u8;
    d.stencil_back_cmp_mask = c.stencil_back_mask as u8;
    d.stencil_back_write_mask = if has_stencil { c.stencil_back_writemask as u8 } else { 0 };
    d.stencil_back_sfail = map_stencil_op(c.stencil_back_sfail);
    d.stencil_back_dpfail = map_stencil_op(c.stencil_back_dpfail);
    d.stencil_back_dppass = map_stencil_op(c.stencil_back_dppass);

    /* colour write mask: all-off is honoured by the ISP (depth/stencil-only
     * draws) unless the shader discards, when the ZERO/ONE variant above keeps
     * the fragment shader running; per-channel masks are variants too */
    d.color_write = channels_off != 0xf || stencil_only_variant;
    /* and the mask itself, for a backend that masks in hardware */
    d.color_mask = (!channels_off & 0xf) as u8;
    /* an R or RG integer texture drawn as its four-channel surface: only the
     * format's channels (the others read 0, 0, 1) */
    let app_mask = d.color_mask;
    d.color_mask &= framebuffer::fb_target_channel_mask_n(c, framebuffer::frame_attachment(c));
    (d.per_target_mask, d.target_color_mask) = (false, [0; GLES_MAX_TARGETS]);
    if per_target_mask() && d.target_gpu != 0 {
        per_target_masks(c, d, app_mask)?;
    }
    /* no colour target (a depth/stencil-only framebuffer): nothing of colour
     * is written, whatever glColorMask says */
    if d.target_gpu == 0 {
        (d.color_write, d.color_mask) = (false, 0);
    }

    clock.lap(Step::GlState);
    Ok(())
}

/// Record a GL error with or without a current context (without one,
/// gl_set_error() only logs).
fn raise(c: Option<&mut GlContext>, e: GLenum, func: &str) {
    match c {
        Some(c) => c.set_error(e, func),
        None => context::set_error_no_ctx(e, func),
    }
}

/// Shared validation: a linked, current program is required to draw, and the
/// bound framebuffer has to be complete.
///
/// The order matters. GL_INVALID_FRAMEBUFFER_OPERATION outranks every other
/// error a draw can raise (ES 2.0 4.4.5), so a draw with no program into an
/// incomplete framebuffer reports the framebuffer, not the program -- which
/// is what dEQP's negative_api.vertex_array.draw_* cases check. The argument
/// errors (mode, count, index type) come earlier still, in the callers.
fn current_drawable_program(c: Option<&mut GlContext>) -> Option<(&mut GlContext, GLuint)> {
    const FUNC: &str = "current_drawable_program";

    let Some(c) = c else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return None;
    };
    if !framebuffer::fb_target_drawable(c) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FUNC);
        return None;
    }
    if c.cur_program == 0 || !c.program_ref(c.cur_program).is_some_and(|p| p.linked) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    }
    if blends_a_32f_draw_buffer(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    }
    let handle = c.cur_program;
    Some((c, handle))
}

/// EXT_color_buffer_float: "If any draw buffer [is] R32F, RG32F or RGBA32F
/// and blending is enabled, draw commands generate INVALID_OPERATION", unless
/// GL_EXT_float_blend is listed (it is not). The 16F formats and
/// R11F_G11F_B10F blend. Only an ES 3.0 framebuffer object has such a buffer
/// (the extension's rule makes it complete: `framebuffer::is_color_format`).
fn blends_a_32f_draw_buffer(c: &GlContext) -> bool {
    if crate::REPORT_ES2 || !c.blend || c.bound_framebuffer == 0 {
        return false;
    }
    let any_32f = (0..context::max_draw_buffers())
        .any(|i| matches!(framebuffer::draw_buffer_image_format(c, i), Some(GL_R32F | GL_RG32F | GL_RGBA32F)));
    any_32f && !super::state::extension_listed("GL_EXT_float_blend")
}

/// glDrawArrays (traced here: the instanced draws enter it per instance, as
/// the C calls the entry point).
fn draw_arrays(c: Option<&mut GlContext>, st: &mut DrawState, mode: GLenum, first: GLint, count: GLsizei) {
    const FUNC: &str = "glDrawArrays";
    gl_trace!(glDrawArrays);
    let _stamps = DrawStampScope::open();

    if count < 0 {
        return raise(c, GL_INVALID_VALUE, FUNC);
    }
    if first < 0 {
        return raise(c, GL_INVALID_VALUE, FUNC);
    }

    let Some(prim) = map_prim(mode) else {
        return raise(c, GL_INVALID_ENUM, FUNC);
    };

    #[cfg(feature = "gpu-mali")]
    let mut c = c;
    #[cfg(feature = "gpu-mali")]
    if repeat::draw(c.as_deref_mut(), &mut st.arrays_draw, prim, count, repeat::NO_INDICES, first as usize) {
        return;
    }
    let Some((c, handle)) = current_drawable_program(c) else {
        return;
    };
    if super::buffer::draw_reads_a_mapped_buffer(c, false) {
        return c.set_error(GL_INVALID_OPERATION, FUNC);
    }
    /* ES 3.0 transform feedback and rasterizer discard: the argument and
     * capture rules first, then a discarded draw stops here (no back end
     * sees it). Neither is reachable under report-es2 / with default state. */
    if !crate::REPORT_ES2
        && (!tf::pre_draw(c, mode, false, first, count, draw_instances(), FUNC) || c.rasterizer_discard)
    {
        return;
    }
    if count == 0 {
        return;
    }
    if osal::ops().is_none() {
        return;
    }

    /* `first` is folded into the attribute offsets (or the client-array
     * upload) by build_common: the backend fetches vertices sequentially. */
    settle_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    settle_quad_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    settle_split_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    let d = &mut st.arrays_draw;
    if culls_everything(c, prim) {
        if let Err((e, func)) = resolve_target(c, d) {
            c.set_error(e, func);
        }
        return;
    }
    /* every fragment is discarded, by a condition only uniforms decide
     * (`kill`): nothing to record either */
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    if kill::discards_everything(&mut st.pg[c.group as usize], c.group, handle) {
        if let Err((e, func)) = resolve_target(c, d) {
            c.set_error(e, func);
        }
        return;
    }
    let pgs = &mut st.pg[c.group as usize];
    let staging = AttribStaging {
        scratch: &mut st.attrib_scratch,
        kick: &mut st.attrib_kick,
        dup: &mut st.dup_scratch,
        dup_kick: &mut st.dup_kick,
    };
    if let Err((e, func)) = build_common(c, pgs, staging, d, handle, first as u32, count as u32, None) {
        /* GL_NO_ERROR: refused and counted (backend::draws_refused), no GL error */
        if e != GL_NO_ERROR {
            c.set_error(e, func);
        }
        return;
    }

    d.prim = prim;
    d.index_count = count as u32;
    d.index_buf_gpu = 0; /* non-indexed sequential */
    d.index_size = 0;
    d.index_cpu = core::ptr::null();
    d.index_bytes = 0;
    d.index_bounds_valid = false;

    let mut kicks =
        StagingKicks { index: &mut st.index_kick, attrib: &mut st.attrib_kick, dup: &mut st.dup_kick, pg: &mut st.pg };
    let recorded = submit_draw(c, &mut st.draw_fail_reported, d, FUNC, Some(&mut kicks));
    #[cfg(feature = "gpu-mali")]
    if recorded {
        let sense = st.pg[c.group as usize][obj_index(handle)].lod_sense;
        repeat::keep(c, d, prim, repeat::NO_INDICES, sense);
    }
    #[cfg(not(feature = "gpu-mali"))]
    let _ = recorded;
}

#[no_mangle]
pub unsafe extern "C" fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei) {
    draw_arrays(context::current(), STATE.get(), mode, first, count);
}

/// A VBO copy on the C heap (an index buffer without a CPU mapping), freed
/// on every way out of glDrawElements.
struct HeapCopy(*mut u8);

/// The index types glDrawElements takes. ES 2.0 2.8 has `UNSIGNED_BYTE` and
/// `UNSIGNED_SHORT`; `UNSIGNED_INT` needs GL_OES_element_index_uint, which a
/// `report-es2` build does not advertise.
fn is_index_type(type_: GLenum) -> bool {
    match type_ {
        GL_UNSIGNED_SHORT | GL_UNSIGNED_BYTE => true,
        GL_UNSIGNED_INT => !crate::REPORT_ES2,
        _ => false,
    }
}

/// ES 3.0 2.8.1, primitive restart with a fixed index: `get(k)` is index k
/// of `n`, and `restart` (the type's largest value) ends the primitive being
/// assembled. The pieces are written to `out` as the independent list
/// primitive `mode` is made of -- points, lines or triangles -- in GL's
/// vertex order, so the winding and the provoking (last) vertex of every
/// primitive are the ones `mode` would have given: an odd triangle of a
/// strip is (k+1, k, k+2), a fan's is (0, k, k+1), and a loop is closed by
/// (last, first). An incomplete primitive at a restart is dropped, as GL
/// drops it. `out` needs `3 * n` entries; the count written and the list
/// mode come back. `None` for a mode with no list form.
fn restart_to_lists(
    n: usize,
    get: impl Fn(usize) -> u32,
    restart: u32,
    mode: GLenum,
    out: &mut [u32],
) -> Option<(usize, GLenum)> {
    let list = match mode {
        GL_POINTS => GL_POINTS,
        GL_LINES | GL_LINE_STRIP | GL_LINE_LOOP => GL_LINES,
        GL_TRIANGLES | GL_TRIANGLE_STRIP | GL_TRIANGLE_FAN => GL_TRIANGLES,
        _ => return None,
    };
    let mut w = 0usize;
    let mut put = |v: u32| {
        if let Some(slot) = out.get_mut(w) {
            *slot = v;
            w += 1;
        }
    };
    let mut start = 0usize;
    for end in 0..=n {
        if end < n && get(end) != restart {
            continue;
        }
        let len = end - start;
        let s = |i: usize| get(start + i);
        match mode {
            GL_POINTS => (0..len).for_each(|i| put(s(i))),
            GL_LINES => (0..len / 2).for_each(|i| {
                put(s(2 * i));
                put(s(2 * i + 1));
            }),
            GL_LINE_STRIP | GL_LINE_LOOP => {
                for i in 0..len.saturating_sub(1) {
                    put(s(i));
                    put(s(i + 1));
                }
                if mode == GL_LINE_LOOP && len >= 2 {
                    put(s(len - 1));
                    put(s(0));
                }
            }
            GL_TRIANGLES => (0..len / 3).for_each(|i| {
                put(s(3 * i));
                put(s(3 * i + 1));
                put(s(3 * i + 2));
            }),
            GL_TRIANGLE_STRIP => {
                for i in 0..len.saturating_sub(2) {
                    let (a, b) = if i % 2 == 0 { (i, i + 1) } else { (i + 1, i) };
                    put(s(a));
                    put(s(b));
                    put(s(i + 2));
                }
            }
            _ => {
                /* GL_TRIANGLE_FAN */
                for i in 1..len.saturating_sub(1) {
                    put(s(0));
                    put(s(i));
                    put(s(i + 1));
                }
            }
        }
        start = end + 1;
    }
    Some((w, list))
}

impl Drop for HeapCopy {
    fn drop(&mut self) {
        // SAFETY: null or a live malloc block owned by self.
        unsafe { util::free(self.0 as *mut c_void) };
    }
}

/// The smallest and the largest of the `count` indices of `isz` bytes at
/// byte `off` of element buffer `ib` (name `h` of share group `group`),
/// read in place by the draw: from the buffer's cache of them
/// (`index_bounds`), else, on a miss, one pass over its CPU view (its cache
/// lines invalidated first), or over a copy the OSAL reads when it has
/// none. `None` when neither can be had.
fn in_place_index_bounds(
    group: u8,
    h: GLuint,
    ib: &mut super::context::GlBuffer,
    off: usize,
    isz: u8,
    count: GLsizei,
    ops: &osal::OsalOps,
) -> Option<[u32; 2]> {
    /// The indices a miss reads: `n` bytes at `at`, the buffer's own or
    /// those of the heap copy it holds until the pass is done.
    struct Indices {
        at: *const u8,
        n: usize,
        _copy: HeapCopy,
    }
    impl AsRef<[u8]> for Indices {
        fn as_ref(&self) -> &[u8] {
            // SAFETY: `n` readable bytes at `at`, in the buffer's mapping
            // or the heap copy this holds.
            unsafe { core::slice::from_raw_parts(self.at, self.n) }
        }
    }
    let n = (count as usize).checked_mul(usize::from(isz))?;
    let read = || -> Option<Indices> {
        if !ib.mem.cpu.is_null() {
            // SAFETY: the caller checked off + n against the buffer's size,
            // inside its CPU mapping.
            let at = unsafe {
                let at = (ib.mem.cpu as *mut u8).add(off);
                invd_cache(at as *mut c_void, n);
                at
            };
            return Some(Indices { at, n, _copy: HeapCopy(core::ptr::null_mut()) });
        }
        let read = ops.gpu_read?;
        let tmp = HeapCopy(
            // SAFETY: malloc has no preconditions.
            unsafe { util::malloc(n) } as *mut u8,
        );
        // SAFETY: `tmp` has room for n bytes; `ib.mem` is a live allocation
        // holding off + n.
        if tmp.0.is_null() || unsafe { read(&mut ib.mem, off, tmp.0 as *mut c_void, n) } != 0 {
            return None;
        }
        Some(Indices { at: tmp.0, n, _copy: tmp })
    };
    super::index_bounds::bounds(group, h, off, isz, count as u32, read)
}

/// Whether the `bytes` of indices at byte `off` lie in element buffer `ib`.
#[inline(always)]
fn indices_lie_in(ib: &super::context::GlBuffer, off: usize, bytes: usize) -> bool {
    !ib.mem.impl_.is_null() && off.checked_add(bytes).is_some_and(|end| end as u64 <= ib.size.max(0) as u64)
}

/// The size and the address of indices of `type_` at byte `off` of an
/// element buffer at `gpu`, when the GPU reads them there: u16 at its index
/// alignment, u32 (where the backend takes it) at a multiple of 4 too, the
/// alignment Mesa keeps for every index type it hands over
/// (pan_helpers.c:96-97 aligns a copy to the index size; Vulkan's
/// vkCmdBindIndexBuffer requires the offset to be a multiple of it).
/// `draw_elements` and a repeated draw (`draw_repeat.rs`) both ask this and
/// [`indices_lie_in`].
#[inline(always)]
fn index_in_place(type_: GLenum, gpu: u64, off: usize) -> Option<(u8, u64)> {
    let (size, align) = match type_ {
        GL_UNSIGNED_SHORT => (2, INDEX_ADDR_ALIGN),
        GL_UNSIGNED_INT if backend::takes_u32_indices() => (4, INDEX_ADDR_ALIGN.max(4)),
        _ => return None,
    };
    let at = gpu.wrapping_add(off as u64);
    at.is_multiple_of(align).then_some((size, at))
}

fn draw_elements(
    c: Option<&mut GlContext>,
    st: &mut DrawState,
    mode: GLenum,
    count: GLsizei,
    type_: GLenum,
    indices: *const c_void,
) {
    const FUNC: &str = "glDrawElements";
    gl_trace!(glDrawElements);
    let _stamps = DrawStampScope::open();

    if count < 0 {
        return raise(c, GL_INVALID_VALUE, FUNC);
    }
    if !is_index_type(type_) {
        return raise(c, GL_INVALID_ENUM, FUNC);
    }

    let Some(mut prim) = map_prim(mode) else {
        return raise(c, GL_INVALID_ENUM, FUNC);
    };

    #[cfg(feature = "gpu-mali")]
    let mut c = c;
    #[cfg(feature = "gpu-mali")]
    if repeat::draw(c.as_deref_mut(), &mut st.elements_draw, prim, count, type_, indices as usize) {
        return;
    }
    let Some((c, handle)) = current_drawable_program(c) else {
        return;
    };
    if super::buffer::draw_reads_a_mapped_buffer(c, true) {
        return c.set_error(GL_INVALID_OPERATION, FUNC);
    }
    /* ES 3.0 transform feedback (an indexed draw while a capture is on is an
     * error) and rasterizer discard: see draw_arrays */
    if !crate::REPORT_ES2 && (!tf::pre_draw(c, mode, true, 0, count, draw_instances(), FUNC) || c.rasterizer_discard) {
        return;
    }
    if count == 0 {
        return;
    }
    let Some(ops) = osal::ops() else {
        return;
    };
    let (mut mode, mut count) = (mode, count);

    /* The backend reads u16 indices in GPU memory, and u32 ones when it says
     * so (YakoglBackend::max_index_size). An element buffer of a type it
     * reads is used in place; anything else (u8, u32 on a u16-only backend,
     * client-side arrays, an unaligned offset) is copied into the reusable
     * scratch, widened or narrowed to `index_size` bytes an index. The
     * largest index is found along the way so client-side vertex arrays can
     * be uploaded (0 .. max). */
    let takes_u32 = backend::takes_u32_indices();
    let mut index_size: u8 = 2;
    let mut index_gpu = 0u64;
    let mut max_index = 0u32;
    /* the bounds of indices read in place, for a back end that asks */
    let mut in_place_bounds: Option<[u32; 2]> = None;
    let mut src: *const u8 = core::ptr::null(); /* index bytes readable by the CPU */
    let mut tmp = HeapCopy(core::ptr::null_mut()); /* VBO copy when it has no CPU mapping */
    let mut esz: usize = match type_ {
        GL_UNSIGNED_BYTE => 1,
        GL_UNSIGNED_SHORT => 2,
        _ => 4,
    };
    /* count <= i32::MAX: at most 2^33 bytes, a usize on the 64-bit targets */
    let Some(mut src_bytes) = (count as usize).checked_mul(esz) else {
        return c.set_error(GL_OUT_OF_MEMORY, FUNC);
    };
    /* With primitive restart on, the indices are read on the CPU wherever
     * they are, so the restart index can be found (below). */
    let mut need_range = c.primitive_restart;

    /* The vertex range (0..max_index) must be known whenever an attribute
     * is converted at draw time -- client-side arrays, formats the
     * backend's fetch does not read, or an array narrower than its input
     * (a vec2 position feeding a vec4) where the fetch does not fill the
     * missing components itself -- because the conversion produces
     * exactly that many vertices. Only a draw whose buffer arrays are all
     * read in place can use the index buffer without reading it: arrays the
     * fetch reads as they lie, as wide as their inputs
     * (`attrib_fetched_in_place`: float32 everywhere, and the 8/16-bit
     * formats on the GC7000), and the arrays the draw's vertex shader
     * decodes from raw words (`draw_vtx_key`), when its variant can be had
     * (build_common applies the same tests and finds the same variant).
     * Reading the indices is a CPU pass over all of them at every draw,
     * from a mapping that is non-cacheable on the GC7000 boards
     * (zephyr_gc.c), so it costs time in proportion to the index count. */
    /* the key goes on to build_common, which would work out the same */
    let vtx_key = {
        let p = &c.objs_ref().programs[obj_index(handle)];
        #[cfg(feature = "gpu-powervr")]
        let vtx_key = vtx::ready(c, &mut st.pg[c.group as usize][obj_index(handle)], p, handle);
        #[cfg(not(feature = "gpu-powervr"))]
        let vtx_key = shaderc::VtxKey::NONE;

        for sa in &p.rvs.attribs[..p.rvs.num_attribs as usize] {
            let app = if sa.location < 16 { p.attrib_app_index[sa.location as usize] as usize } else { 0xff };

            if app >= MAX_VERTEX_ATTRIBS || !c.attribs[app].enabled {
                continue;
            }
            let ga = &c.attribs[app];
            let in_place = ga.buffer != 0 && attrib_fetched_in_place(ga, sa.components);
            if !in_place && vtx_key.at(sa.location).is_none() {
                need_range = true;
            }
        }
        vtx_key
    };

    if c.bound_element_buffer != 0 {
        /* `indices` is an offset into the buffer; a "negative" one (a
         * pointer value near the top of the address space) must not wrap
         * around the range check */
        let off = indices as usize;
        let ib = match buffer_table::live(c.group, c.bound_element_buffer) {
            Some(ib) if indices_lie_in(ib, off, src_bytes) => ib,
            _ => return c.set_error(GL_INVALID_OPERATION, FUNC),
        };

        if let Some((isz, gpu)) = index_in_place(type_, ib.mem.gpu, off).filter(|_| !need_range) {
            (index_size, index_gpu) = (isz, gpu);
            /* a back end that shades the vertices between the smallest and
             * the largest index (the Mali's arch-7 path) gets them, from
             * the buffer's cache of them or one CPU pass that fills it
             * (`index_bounds`, Mesa's `panfrost_get_index_buffer_bounded`);
             * no other back end pays the pass. Primitive restart (ES 3.0)
             * never reaches here: it reads the indices on the CPU and
             * stages them (`need_range`). Without a CPU view or a read the
             * draw goes without them and the back end refuses it by name. */
            if !c.primitive_restart && super::hooks::index_bounds() {
                in_place_bounds = in_place_index_bounds(c.group, c.bound_element_buffer, ib, off, isz, count, ops);
            }
            ib.last_use = stamp_over(
                ib.last_use,
                draw_stamp(StampAt::Buffer { group: c.group, bi: c.bound_element_buffer as u16 }),
            );
        } else if !ib.mem.cpu.is_null() {
            // SAFETY: off + src_bytes was checked against the buffer's size.
            unsafe {
                let at = (ib.mem.cpu as *mut u8).add(off);
                invd_cache(at as *mut c_void, src_bytes);
                src = at;
            }
        } else if let Some(read) = ops.gpu_read {
            // SAFETY: malloc has no preconditions.
            tmp.0 = unsafe { util::malloc(src_bytes) } as *mut u8;
            // SAFETY: `tmp` has room for src_bytes; `ib.mem` is a live allocation.
            if tmp.0.is_null() || unsafe { read(&mut ib.mem, off, tmp.0 as *mut c_void, src_bytes) } != 0 {
                return c.set_error(GL_OUT_OF_MEMORY, FUNC);
            }
            src = tmp.0;
        } else {
            return c.set_error(GL_INVALID_OPERATION, FUNC);
        }
    } else {
        /* No element buffer: `indices` is a client pointer. A small value
         * is a byte offset meant for a buffer that is not bound (seen from
         * Qt after a failed frame): report it instead of reading page 0. */
        if indices.is_null() || (indices as usize) < CLIENT_POINTER_FLOOR {
            if log_enabled() && st.index_reported < 3 {
                st.index_reported += 1;
                /* %p prints a null pointer as "(nil)" */
                if indices.is_null() {
                    glog!(
                        "glDrawElements: indices (nil) with no ELEMENT_ARRAY_BUFFER bound (vao {})",
                        c.bound_vertex_array
                    );
                } else {
                    glog!(
                        "glDrawElements: indices {:p} with no ELEMENT_ARRAY_BUFFER bound (vao {})",
                        indices,
                        c.bound_vertex_array
                    );
                }
                buffer::debug_dump_bind_hist();
            }
            return c.set_error(GL_INVALID_OPERATION, FUNC);
        }
        src = indices as *const u8;
    }

    /* ES 3.0 2.8.1: with GL_PRIMITIVE_RESTART_FIXED_INDEX on, the type's
     * largest index ends the primitive. The index list is rewritten as the
     * independent list primitive the mode is made of, without the restart
     * index, and drawn as that. Until 2026-09-24 the index was drawn as a
     * vertex: 0xffff made the client-array conversion read 65,536
     * vertices past the application's arrays (a segfault, dEQP-GLES3
     * primitive_restart.*.unsigned_short), and 0xffffffff was refused as
     * over 16 bits. */
    /* the application's index type is u32: the restart rewrite below
     * widens every type to u32, but a u8 or u16 list stays u16 */
    let app_u32 = esz == 4;
    let mut restarted = HeapCopy(core::ptr::null_mut());
    if c.primitive_restart && !src.is_null() {
        let restart = match esz {
            1 => 0xff,
            2 => 0xffff,
            _ => u32::MAX,
        };
        // SAFETY: `src` holds `count` indices of `esz` bytes (as below).
        let sq = unsafe { core::slice::from_raw_parts(src, src_bytes) };
        let get = |k: usize| -> u32 {
            let s = &sq[k * esz..k * esz + esz];
            match esz {
                1 => u32::from(s[0]),
                2 => u32::from(u16::from_ne_bytes([s[0], s[1]])),
                _ => u32::from_ne_bytes([s[0], s[1], s[2], s[3]]),
            }
        };
        let n = count as usize;
        if (0..n).any(|k| get(k) == restart) {
            let Some(cap) = n.checked_mul(3) else {
                return c.set_error(GL_OUT_OF_MEMORY, FUNC);
            };
            // SAFETY: malloc has no preconditions.
            restarted.0 = unsafe { util::malloc(cap * 4) } as *mut u8;
            if restarted.0.is_null() {
                return c.set_error(GL_OUT_OF_MEMORY, FUNC);
            }
            // SAFETY: a fresh block of `cap` u32s (malloc aligns for any type).
            let out = unsafe { core::slice::from_raw_parts_mut(restarted.0 as *mut u32, cap) };
            let Some((w, list)) = restart_to_lists(n, get, restart, mode, out) else {
                return c.set_error(GL_INVALID_ENUM, FUNC);
            };
            if w == 0 {
                /* nothing but restarts and incomplete primitives */
                return;
            }
            (mode, count, esz, src_bytes, src) = (list, w as GLsizei, 4, w * 4, restarted.0 as *const u8);
            let Some(p) = map_prim(mode) else { unreachable!("a list mode") };
            prim = p;
        }
    }

    let staged = !src.is_null();
    if staged {
        /* copy into the scratch, tracking the range: the application's u32
         * indices stay u32 where the backend takes them, everything else
         * becomes u16 */
        index_size = if app_u32 && takes_u32 { 4 } else { 2 };
        let osz = index_size as usize;
        let need = src_bytes / esz * osz;

        if st.index_scratch.reserve(&mut st.index_kick, StampAt::IndexStaging, need) != 0 {
            return c.set_error(GL_OUT_OF_MEMORY, FUNC);
        }
        let m = &mut st.index_scratch.mem;
        let write = ops.gpu_write;
        if m.cpu.is_null() && write.is_none() {
            return c.set_error(GL_OUT_OF_MEMORY, FUNC);
        }
        let mut out = |at: usize, bytes: &[u8]| -> bool {
            if !m.cpu.is_null() {
                // SAFETY: the scratch holds `need` = osz * count bytes, and
                // the blocks written are those bytes, in order.
                unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), (m.cpu as *mut u8).add(at), bytes.len()) };
                return true;
            }
            // SAFETY: `m` is a live allocation of `need` bytes, `bytes` a valid slice.
            write.is_some_and(|write| unsafe { write(m, at, bytes.as_ptr() as *const c_void, bytes.len()) } == 0)
        };
        let n = src_bytes / esz;
        // SAFETY: `src` is the index array (`count` indices of `esz` bytes:
        // a range-checked VBO mapping, its heap copy, or the application's
        // array, trusted as the C code did); bytes need no alignment.
        let r = unsafe {
            match (esz, osz) {
                (1, _) => stage_indices::<u8, u16>(src, n, |v| v as u16, &mut out),
                (2, _) => stage_indices::<u16, u16>(src, n, |v| v as u16, &mut out),
                (_, 2) => stage_indices::<u32, u16>(src, n, |v| v as u16, &mut out),
                _ => stage_indices::<u32, u32>(src, n, |v| v, &mut out),
            }
        };
        max_index = match r {
            Ok(max) => max,
            /* the backend reads u16 indices only: this index has no u16
             * form, and drawing another vertex would be a picture of
             * another mesh. GL_MAX_ELEMENT_INDEX says 0xffff here (ES
             * 3.0 2.8.1 leaves an index above it undefined), so the draw
             * is refused and counted, with no GL error. */
            Err(StageError::AboveU16(v)) => return backend::note_draw_refused(REF_INDEX_ABOVE_U16, v),
            Err(StageError::Write) => return c.set_error(GL_OUT_OF_MEMORY, FUNC),
        };
        if !m.cpu.is_null() {
            // SAFETY: the `need` bytes just written are inside the mapping.
            unsafe { st.index_scratch.flush(need) };
        }
        index_gpu = st.index_scratch.mem.gpu; /* 0 on the heap: `index_cpu` alone */
    }
    drop(tmp);
    drop(restarted);

    /* indexed draws address vertices 0..max_index absolutely */
    settle_pending_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    settle_quad_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    settle_split_clear(c, &mut st.clear_draw, &mut st.draw_fail_reported);
    let d = &mut st.elements_draw;
    if culls_everything(c, prim) {
        if let Err((e, func)) = resolve_target(c, d) {
            c.set_error(e, func);
        }
        return;
    }
    /* every fragment is discarded, by a condition only uniforms decide
     * (`kill`): nothing to record either */
    #[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
    if kill::discards_everything(&mut st.pg[c.group as usize], c.group, handle) {
        if let Err((e, func)) = resolve_target(c, d) {
            c.set_error(e, func);
        }
        return;
    }
    let pgs = &mut st.pg[c.group as usize];
    let staging = AttribStaging {
        scratch: &mut st.attrib_scratch,
        kick: &mut st.attrib_kick,
        dup: &mut st.dup_scratch,
        dup_kick: &mut st.dup_kick,
    };
    if let Err((e, func)) = build_common(c, pgs, staging, d, handle, 0, max_index + 1, Some(vtx_key)) {
        /* GL_NO_ERROR: refused and counted (backend::draws_refused), no GL error */
        if e != GL_NO_ERROR {
            c.set_error(e, func);
        }
        return;
    }

    d.prim = prim;
    d.index_count = count as u32;
    d.index_buf_gpu = index_gpu;
    d.index_size = index_size; /* 2, or 4 for u32 on a backend that takes it */
    /* staged (widened/copied) indices: one scratch for every draw, so the
     * backend snapshots them per draw */
    let staged = staged && !st.index_scratch.mem.cpu.is_null();
    d.index_cpu = if staged { st.index_scratch.mem.cpu } else { core::ptr::null() };
    d.index_bytes = if staged { (count as u32).wrapping_mul(u32::from(index_size)) } else { 0 };
    let bounds = in_place_bounds.filter(|_| !staged);
    d.index_bounds_valid = bounds.is_some();
    [d.index_min, d.index_max] = bounds.unwrap_or([0, 0]);
    if attrib_dump_enabled() && staged && log_enabled() {
        let osz = index_size as usize;
        // SAFETY: the scratch holds the count * osz bytes written above.
        let ix = unsafe { core::slice::from_raw_parts(st.index_scratch.mem.cpu as *const u8, count as usize * osz) };
        let mut line = FmtBuf::<128>::new();

        for q in ix.chunks_exact(osz).take(40) {
            let v = match *q {
                [a, b] => u32::from(u16::from_ne_bytes([a, b])),
                [a, b, c, e] => u32::from_ne_bytes([a, b, c, e]),
                _ => 0,
            };
            let _ = write!(line, " {}", v);
            if line.as_bytes().len() > 100 {
                glog!("  indices:{}", Bytes(line.as_bytes()));
                line = FmtBuf::new();
            }
        }
        if !line.as_bytes().is_empty() {
            glog!("  indices:{} (count {}, max {}, mode 0x{:x})", Bytes(line.as_bytes()), count, max_index, mode);
        }
    }

    let mut kicks =
        StagingKicks { index: &mut st.index_kick, attrib: &mut st.attrib_kick, dup: &mut st.dup_kick, pg: &mut st.pg };
    let recorded = submit_draw(c, &mut st.draw_fail_reported, d, FUNC, Some(&mut kicks));
    #[cfg(feature = "gpu-mali")]
    if recorded {
        let sense = st.pg[c.group as usize][obj_index(handle)].lod_sense;
        repeat::keep(c, d, prim, type_, sense);
    }
    #[cfg(not(feature = "gpu-mali"))]
    let _ = recorded;
}

#[no_mangle]
pub unsafe extern "C" fn glDrawElements(mode: GLenum, count: GLsizei, type_: GLenum, indices: *const c_void) {
    draw_elements(context::current(), STATE.get(), mode, count, type_, indices);
}

/* --------------------------------------------------------------------------- */
/* OpenGL ES 3.0 instanced draws.
 *
 * On the GPU when every per-instance array has divisor 1 (Qt Quick 3D's
 * instancing tables): one draw whose index list carries the instance count,
 * the divisor-1 arrays fetched by the instance number (PDS IR1), and
 * gl_InstanceID from the same register. Other divisors fall back to one draw
 * per instance with each per-instance attribute fed as that instance's
 * constant (the disabled-array path of build_common). */
#[derive(Clone, Copy)]
struct InstanceAttribSave {
    enabled: bool,
    /// Not "current": the driver's kernel-module harness builds the C view of
    /// these sources with the Linux headers, where `current` is a macro
    /// (upstream 7bb2e11).
    value: [GLfloat; 4],
}

/// draw_instanced()'s statics. Valid when all-zero.
struct InstancedState {
    save: [InstanceAttribSave; MAX_VERTEX_ATTRIBS],
}

static INSTANCED: Global<InstancedState> = Global::zeroed();

/// The value attribute array `ga` (divisor > 0) supplies to `instance`.
fn instance_attrib_value(c: &mut GlContext, ga: &GlVertexAttrib, instance: GLuint) -> Option<[GLfloat; 4]> {
    attrib_element(c, ga, u64::from(instance / ga.divisor)).map(|v| v.map(f32::from_bits))
}

/// The four dwords a shader input reads from element `element` of the
/// enabled attribute array `ga`, converted as the draw converts them
/// ([`attrib_row`]: components the array lacks read as (0, 0, 0, 1)). `None`
/// when the element is outside its buffer, or the array is an offset with
/// no buffer bound. Instanced draws read their divisor arrays through it,
/// and the transform-feedback capture every array (`tf_capture.rs`).
pub(super) fn attrib_element(c: &mut GlContext, ga: &GlVertexAttrib, element: u64) -> Option<[u32; 4]> {
    let comps = (ga.size as u32).min(4);
    let tsz = attrib_type_size(ga.type_);
    let elem = attrib_elem_bytes(ga) as usize;
    /* u64: (u32 element) * stride (< 2^31) cannot overflow */
    let rel = element.checked_mul(u64::from(attrib_stride(ga)))?;
    let mut raw = [0u8; 16];

    if elem == 0 {
        /* enabled, but no pointer was ever set (size 0): nothing to read,
         * the element reads as (0, 0, 0, 1) (as the C did) */
        return Some(attrib_row(&[], ga, 0, tsz, 4));
    }
    let src: *const u8 = if ga.buffer == 0 {
        if ga.offset < CLIENT_POINTER_FLOOR {
            return None; /* an offset with no buffer bound, not an address */
        }
        /* a client array: trusted, as the C code did (the address is formed
         * without assuming it stays in bounds) */
        (ga.offset as *const u8).wrapping_add(usize::try_from(rel).ok()?)
    } else {
        let ops = osal::ops()?;
        let vb = c.buffer(ga.buffer)?;
        let off = usize::try_from((ga.offset as u64).checked_add(rel)?).ok()?;

        if vb.mem.impl_.is_null() || off.checked_add(elem)? > vb.size.max(0) as usize {
            return None;
        }
        if !vb.mem.cpu.is_null() {
            // SAFETY: off + elem was just checked against the buffer's size.
            unsafe {
                let at = (vb.mem.cpu as *mut u8).add(off);
                invd_cache(at as *mut c_void, elem);
                at
            }
        } else {
            let read = ops.gpu_read?;
            // SAFETY: `vb.mem` is a live allocation; `raw` has room for the at
            // most 16 bytes of one element.
            if unsafe { read(&mut vb.mem, off, raw.as_mut_ptr() as *mut c_void, elem) } != 0 {
                return None;
            }
            raw.as_ptr()
        }
    };
    // SAFETY: `src` is the element inside the VBO mapping (range checked),
    // the local copy of it, or the application's array (trusted as in C).
    let vsrc = unsafe { core::slice::from_raw_parts(src, elem) };
    Some(attrib_row(vsrc, ga, comps, tsz, 4))
}

fn draw_instanced(
    c: Option<&mut GlContext>,
    mode: GLenum,
    first: GLint,
    count: GLsizei,
    type_: GLenum,
    indices: *const c_void,
    instancecount: GLsizei,
) {
    const FUNC: &str = "draw_instanced";
    let mut per_instance = 0u32; /* bit set of the divisor > 0 arrays in use */

    let Some(c) = c else {
        return;
    };
    // SAFETY: single-threaded by contract; taken once per entry point (this
    // is only called from the instanced entry points).
    let (st, inst_st) = unsafe { (STATE.get(), INSTANCED.get()) };
    if instancecount < 0 {
        return c.set_error(GL_INVALID_VALUE, FUNC);
    }
    if instancecount == 0 {
        return;
    }
    let mut gpu = true;
    let max_divisor = backend::max_instance_divisor();
    for (i, a) in c.attribs.iter().enumerate() {
        if a.enabled && a.divisor != 0 {
            per_instance |= 1u32 << i;
            if a.divisor > max_divisor {
                gpu = false;
            }
        }
    }
    /* Drawn instance by instance below, each instance captures as its own
     * draw: a capture that cannot hold them all is refused before the first
     * one writes anything (ES 3.0 2.15.2: nothing is captured or drawn). */
    if !crate::REPORT_ES2 && !gpu && type_ == 0 && !tf::fits(c, mode, count, instancecount as u32, FUNC) {
        return;
    }
    let draw_once = |c: &mut GlContext, st: &mut DrawState| {
        if type_ != 0 {
            draw_elements(Some(c), st, mode, count, type_, indices);
        } else {
            draw_arrays(Some(c), st, mode, first, count);
        }
    };
    if gpu || instancecount == 1 {
        DRAW_INSTANCES.store(instancecount, Ordering::Relaxed);
        draw_once(c, st);
        DRAW_INSTANCES.store(1, Ordering::Relaxed);
        return;
    }
    let save = &mut inst_st.save;
    for i in (0..MAX_VERTEX_ATTRIBS).filter(|i| per_instance & (1u32 << i) != 0) {
        save[i].enabled = c.attribs[i].enabled;
        save[i].value = c.current_attrib[i];
        c.attribs[i].enabled = false;
    }
    'instances: for inst in 0..instancecount {
        for i in (0..MAX_VERTEX_ATTRIBS).filter(|i| per_instance & (1u32 << i) != 0) {
            let ga = c.attribs[i];
            match instance_attrib_value(c, &ga, inst as GLuint) {
                Some(value) => c.current_attrib[i] = value,
                None => {
                    c.set_error(GL_INVALID_OPERATION, FUNC);
                    break 'instances;
                }
            }
        }
        /* gl_InstanceID for this instance (GlesDraw::instance_id) */
        DRAW_INSTANCE_ID.store(inst as u32, Ordering::Relaxed);
        draw_once(c, st);
    }
    DRAW_INSTANCE_ID.store(0, Ordering::Relaxed);
    for i in (0..MAX_VERTEX_ATTRIBS).filter(|i| per_instance & (1u32 << i) != 0) {
        c.attribs[i].enabled = save[i].enabled;
        c.current_attrib[i] = save[i].value;
    }
}

#[no_mangle]
pub unsafe extern "C" fn glDrawArraysInstanced(mode: GLenum, first: GLint, count: GLsizei, instancecount: GLsizei) {
    gl_trace!(glDrawArraysInstanced);
    draw_instanced(context::current(), mode, first, count, 0, core::ptr::null(), instancecount);
}

#[no_mangle]
pub unsafe extern "C" fn glDrawElementsInstanced(
    mode: GLenum,
    count: GLsizei,
    type_: GLenum,
    indices: *const c_void,
    instancecount: GLsizei,
) {
    gl_trace!(glDrawElementsInstanced);
    let c = context::current();
    if !is_index_type(type_) {
        return raise(c, GL_INVALID_ENUM, "glDrawElementsInstanced");
    }
    draw_instanced(c, mode, 0, count, type_, indices, instancecount);
}

#[no_mangle]
pub unsafe extern "C" fn glDrawRangeElements(
    mode: GLenum,
    start: GLuint,
    end: GLuint,
    count: GLsizei,
    type_: GLenum,
    indices: *const c_void,
) {
    gl_trace!(glDrawRangeElements);
    let c = context::current();
    if end < start {
        return raise(c, GL_INVALID_VALUE, "glDrawRangeElements");
    }
    draw_elements(c, STATE.get(), mode, count, type_, indices); /* the range is a hint */
}

/// The draw path keeps grow-only staging (index / per-attribute scratch) in
/// a file static that outlives a TestGl, while the mock OSAL frees every
/// allocation with the guard: forget the descriptors on both sides of a
/// test so that no test stages into the previous test's freed memory
/// (testutil::TestGl calls this when it is created and dropped).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests(also_programs: bool) {
    // SAFETY: tests holding a TestGl are serialised; no GL call is running.
    unsafe {
        let st = STATE.get();
        let blocks = st.attrib_scratch.iter_mut().chain(st.dup_scratch.iter_mut());
        for s in core::iter::once(&mut st.index_scratch).chain(blocks) {
            if s.on_heap {
                util::free(s.mem.cpu); /* the mock frees its own memory only */
            }
            *s = Staging::ZERO;
        }
        st.index_kick = 0;
        st.attrib_kick = [0; MAX_VERTEX_ATTRIBS];
        st.dup_kick = [0; MAX_DRAW_ATTRIBS];
        st.draw_fail_reported = 0;
        st.index_reported = 0;
        if also_programs {
            /* The mock OSAL freed the slots' uploads with the guard: give
             * the variant blocks back without touching what they hold. */
            for pg in st.pg.iter_mut().flat_map(|g| g.iter_mut()) {
                pg.fs_var.free_block();
                pg.lod_var.free_block();
                #[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
                pg.w128_var.free_block();
            }
            // every field of ProgGpu is valid when all-zero
            core::ptr::write_bytes(&mut st.pg as *mut [[ProgGpu; MAX_PROGRAMS]; MAX_SHARE_GROUPS], 0, 1);
        }
        core::ptr::write_bytes(INSTANCED.as_ptr(), 0, 1); /* valid when all-zero */
        DRAW_INSTANCES.store(1, Ordering::Relaxed);
        VARIANT_OOM_LOGGED.store(false, Ordering::Relaxed);
        VARIANT_NO_ROOM_LOGGED.store(false, Ordering::Relaxed);
        ATTRIB_RANGE_LOGS.store(8, Ordering::Relaxed);
        CLIENT_ARRAY_LOGS.store(3, Ordering::Relaxed);
        core::ptr::write_bytes(CUBES.as_ptr(), 0, 1); /* valid when all-zero: nothing seen */
        *PENDING.get() = [PendingClear::NONE; MAX_CONTEXTS];
        gl_debug_attrib_dump = 0;
        gl_debug_cube_dump = 0;
    }
}

#[cfg(test)]
mod tests;
