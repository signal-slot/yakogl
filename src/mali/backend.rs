// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali-G610 backend table: the GL core's capability answers, the frames
//! its draws and clears build, and their submits through the OSAL
//! (milestones L2 and L3 of driver/docs/nanopc-t6-mali.md).
//!
//! `init` asks the OSAL for the device's counts and the tiler heap
//! ([`crate::osal::mali`]), takes its buffers (each a CPU mapping at a GPU
//! VA), builds the per-context objects once (the heap descriptor and the
//! sample positions, [`frame::build_context`]), runs the queue-init stream
//! (`HEAP_SET`) and compiles the clear program ([`CLEAR_VS`], [`CLEAR_FS`]).
//!
//! A frame stays open from the draw or clear that opens it to the GL core's
//! `flush` (or `finish`, or a draw into another target), as Mesa's batch
//! does: every draw into the same target is added to it
//! (src/mali/frame.rs: [`frame::begin_frame`], [`frame::add_draw`],
//! [`frame::end_frame`]), so its draws are depth-tested against each other
//! in the tile buffer. The frame is built in place in one of two frame
//! slots, every block at its buffer's GPU VA, and submitted when it ends. A
//! slot is built into again only after its last frame's fence: the GPU may
//! still read it until then. A wait that times out or fails leaves the slot
//! in flight, and a frame that needs it is refused (`-EIO`,
//! [`SLOT_STILL_IN_FLIGHT`], counted as lost work) until the OSAL's
//! `completed` reaches that fence. The shader programs are the Valhall back
//! end's (src/shaderc/online/mali/), taken from the draw's shader records
//! ([`super::program`]).
//!
//! Clears, as Mesa does them (`panfrost_clear`, and st/mesa's
//! `clear_with_quad`, Mesa 26.2.1 src/mesa/state_tracker/st_cb_clear.c:
//! 194-309, 406-521): a whole colour clear opens a frame and is its tile
//! buffer's start value. A whole depth or stencil clear is the frame's
//! start value while no draw of the frame has used the attachment, and is
//! kept as the plane's value when no frame is open
//! ([`crate::ds_retention::Plane`]). Any other clear (masked, scissored, or
//! after a draw) is drawn: a quad of the clear program with Mesa's state.
//! A frame that opens without a whole colour clear starts from the
//! target's old image: its pre-frame draw runs the colour preload program
//! (compiled at `init`, src/shaderc/online/mali/preload.rs), which reads
//! the target back into the tile buffer (`frame::FrameShader`).
//!
//! A 4x frame (an EGL surface of the 4x config, or with the `msaa-fbo`
//! feature a 4x framebuffer object) keeps its four samples in the sample
//! store's slot of its target ([`SampleMem`]) and averages them into the
//! target in the same kick ([`frame::resolve_frame`]): the next frame of the
//! target that starts from its image draws each sample back with the
//! per-sample preload program, as Mesa reloads a multisampled surface
//! (tools/cts/log/2026-10-28-splitref, gl_test case 214).
//!
//! Depth and stencil: each attachment pair has a linear D24S8 buffer the
//! frame writes back to ([`frame::ZsAttachment`]); each GL object's plane
//! says what it holds, and a live plane which pair's buffer holds it. A
//! frame starts each plane from a clear value, from nothing GL keeps, or,
//! when a past frame drew it, from the buffer: the frame's first draw that
//! uses the attachment starts the Z/S preload (pre frame 1, one of three
//! programs for the depth, the stencil or both). A plane held in another
//! pair's buffer (one object attached in two framebuffers) is copied into
//! this pair's buffer at the frame's first use of the attachment, and then
//! preloaded ([`take_plane`], docs/notes/mali-zs-sharing.md).
//!
//! What the frame builder does not build is refused before any of that,
//! each cause with its own line (the `NOT_BUILT_*` of `frame.rs` and of this
//! file), counted by [`backend::note_draw_refused`] and returned as
//! `-ENOTSUP`, which the GL core reports as a backend gap
//! (`GL_INVALID_OPERATION`), not as lost work. A refused draw leaves the open
//! frame as it was. A draw whose data does not fit grows the frame's data
//! pool ([`grow_data`]); one that does not fit the other arenas ends the
//! frame and goes on in the next. A draw that fits no frame is `-ENOMEM`, a
//! value a packer refused `-EINVAL`, a submit or a wait that failed `-EIO`
//! (or the wait's own error), and a backend with no Mali OSAL `-ENODEV`.
//!
//! A framebuffer with no colour attachment (depth and/or stencil only,
//! glmark2's shadow pass) is drawn as Mesa's panfrost draws one: a frame
//! with one dummy render target that stores nothing, its depth/stencil
//! written back as any frame's ([`DRAWS_WITHOUT_COLOUR`],
//! [`frame::begin_frame_depth_only`], docs/notes/mali-depth-only.md).
//!
//! The capability answers say what this backend does today: it samples no
//! texel format and renders no integer target. A draw writes
//! up to [`DRAW_TARGETS`] colour targets, in a frame where each starts
//! from a whole clear or, single-sampled, from its old image
//! ([`colour_targets`], [`start_clear`]). Where the GL core
//! needs a limit that is the hardware's, the value is Mesa's for this GPU,
//! cited.

use super::arch::{Arch, ArchKind, Heap, V10};
use super::arena::{Arena, ArenaError, Pool, PoolMark, PoolTop, POOL_CHUNKS};
use super::blend;
use super::cs::Stream;
use super::draw::ComponentType;
use super::frame::{self, DepthStencilState, FrameError, ShaderMeta, StencilFace, TexelLayout};
use super::genxml::v10::{Format, Func, MipmapMode, RgbComponentOrder, StencilOp, WrapMode};
use super::program::{self, StageMeta};
use crate::backend::{
    self, gles_attribf_bit, GlesAttrib, GlesDraw, YakoglBackend, GLES_ATTRIBF_ALIGNED, GLES_ATTRIBF_BYTE,
    GLES_ATTRIBF_FIXED, GLES_ATTRIBF_FLOAT32, GLES_ATTRIBF_HALF, GLES_ATTRIBF_IBYTE, GLES_ATTRIBF_ISHORT,
    GLES_ATTRIBF_IUBYTE, GLES_ATTRIBF_IUSHORT, GLES_ATTRIBF_NARROW, GLES_ATTRIBF_SHORT, GLES_ATTRIBF_STAGED_ON_HEAP,
    GLES_ATTRIBF_UBYTE, GLES_ATTRIBF_USHORT,
};
use crate::draw_steps::{Step, Timer};
use crate::ds_retention::{self, Plane};
use crate::kick_order;
use crate::msaa_hw::mali as msaa_hw;
use crate::msaa_store::{MsaaStore, MSAA_SLOTS};
use crate::osal::mali::{
    OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OsalMaliThreads, OSAL_QUERY_MALI_FRAME_OPEN, OSAL_QUERY_MALI_GPU,
    OSAL_QUERY_MALI_THREADS, OSAL_QUERY_MALI_TILER_HEAP,
};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA, OSAL_MEM_GPU_EXEC};
use crate::shaderc::online::mali::{Arch7Program, MaliShader, Table};
use crate::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use crate::util::{Global, EBUSY, EINVAL, EIO, ENODEV, ENOMEM, ENOTSUP};
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

pub use yakogl_core::gpu::mali::DRAWS_WITHOUT_COLOUR;

pub use yakogl_core::gpu::mali::SAMPLED_TEXFMTS;

pub use yakogl_core::gpu::mali::INTEGER_RT_FORMATS;

pub use yakogl_core::gpu::mali::DRAW_TARGETS;

pub use yakogl_core::gpu::mali::VS_TEX_UNITS;

pub use yakogl_core::gpu::mali::POINT_SIZE_MAX;

/// The log line of an `init` whose OSAL cannot run a Mali queue, and of a
/// draw before `init` succeeded.
pub const NO_MALI_OSAL: &str = "mali: the OSAL has no Mali queue (gpu_alloc, submit, wait, completed and the OSAL_QUERY_MALI_* answers: the panthor development OSAL tools/mali/panthor, or the kernel side driver/rust/src/gpu/mali, milestone Z1)";
/// The OSAL answered the device query with a register count that leaves no
/// user register, or a tiler heap descriptor the frame cannot name.
pub const INVALID_OSAL_ANSWER: &str = "mali: the OSAL's device or tiler heap answer is outside what the frame can use";
/// The OSAL's `GPU_ID` and `CORE_FEATURES` name a GPU that Mesa 26.2.1's
/// model table has no row for ([`super::model::MODELS`]): its tile buffer,
/// which sizes every frame's tile, is not known (Mesa refuses it too,
/// `pan_get_model` returning NULL).
pub const NOT_BUILT_GPU_MODEL: &str =
    "mali: the GPU (GPU_ID, CORE_FEATURES variant) is not a model of Mesa's table (G610, G310v1-v5)";
/// A buffer the OSAL gave without a CPU mapping, or one whose mapping is not
/// 8-byte aligned (the command stream is written as 64-bit words).
pub const INVALID_OSAL_BUFFER: &str = "mali: an OSAL buffer has no 8-byte-aligned CPU mapping";
/// A draw whose shaders carry no Mali program: a record of another origin
/// (the GL core's internal programs, the offline table), not the Valhall
/// back end's.
pub const NO_MALI_PROGRAM: &str =
    "mali: the draw's shaders carry no Mali program (a record the Valhall back end did not make)";
/// A draw whose program uses thread-local storage ([`MaliShader::tls_size`])
/// on an OSAL that does not answer [`OSAL_QUERY_MALI_THREADS`]: the
/// frame's storage is sized from the GPU's thread counts, as Mesa's
/// `pan_get_total_stack_size`, and without them it is not built.
pub const NOT_BUILT_THREAD_COUNTS: &str =
    "mali: a program that uses thread-local storage, on an OSAL that does not give the GPU's thread counts (OSAL_QUERY_MALI_THREADS)";
/// A fence wait ran out of time ([`WAIT_US`]): the frame's slot stays in
/// flight ([`SLOT_STILL_IN_FLIGHT`]).
pub const WAIT_TIMED_OUT: &str = "mali: a frame's fence wait timed out; its slot stays in flight";
/// The OSAL's wait failed (a fault, or the OSAL lost the fence): the slot
/// stays in flight until the OSAL reports the fence complete.
pub const WAIT_FAILED: &str = "mali: a frame's fence wait failed; its slot stays in flight";
/// A frame needs a frame slot whose last frame's wait timed out or failed,
/// and the OSAL has not reported that frame complete since: the GPU may
/// still read the slot, so it is not written. Counted as lost work
/// (`yakogl_gpu_work_lost`), every draw.
pub const SLOT_STILL_IN_FLIGHT: &str =
    "mali: a draw needs a frame slot whose last frame's wait failed and which the OSAL has not reported complete; the draw is refused";
/// An open frame whose end the builder refused or whose submit failed: its
/// draws were taken and will never run. Counted as lost work.
pub const FRAME_LOST: &str = "mali: an open frame could not be ended or submitted; its draws are lost";
/// The draw names no colour surface and no depth or stencil object either:
/// nothing to draw into. The contract of `backend::draw` makes that
/// `-EINVAL` (a core bug), not a gap. With a depth or stencil object it is
/// a depth-only draw ([`depth_only`]).
pub const INVALID_NO_TARGET: &str =
    "mali: the draw has no colour target (target_gpu is 0) and no depth or stencil object";
/// `num_targets` past [`DRAW_TARGETS`], what the GL core was told: its defect.
pub const INVALID_TARGET_COUNT: &str = "mali: the draw has more colour targets than the backend reports";
/* A draw of several colour targets (`GlesDraw::num_targets`), refused by
 * name for what the frame of several does not build ([`check`],
 * [`open_frame`]; frame::NOT_BUILT_MRT for a Z/S preload or a blend
 * shader). A 4x one keeps every target's samples ([`sample_store`]). */
/// Targets 1.. of another size than target 0 (ES 3.0 draws the
/// intersection; the frame's targets are of one size, frame::INVALID_MRT_SIZE).
pub const NOT_BUILT_TARGET_SIZES: &str = "mali: several colour targets of different sizes are not built yet";
/// A frame of several targets writes each at its own row pitch
/// ([`target_row_stride`]), and the GPU wants linear rows on
/// [`TEXTURE_ROW_ALIGN`] bytes, which the GL core gives all it allocates. An
/// imported image (an EGLImage of a native pixmap) has the pitch it came
/// with: 100 RGBA8 pixels in 400 bytes are refused.
pub const NOT_BUILT_TARGETS_PITCH: &str =
    "mali: several colour targets, one with rows that are not a multiple of 64 bytes (an imported image), are not built yet";
/// A 4x frame of several targets that starts from their old images: the
/// colour preload of several targets is the single-sampled one
/// ([`frame::OpenFrame::preload_targets`]); a 4x frame of several keeps
/// each target's samples written back only.
pub const NOT_BUILT_TARGETS_PRELOAD: &str =
    "mali: several 4x colour targets in a frame that does not start from a whole colour clear are not built yet";
/// A colour clear of several targets that is not a start value (masked,
/// scissored, or after a draw) in a build without the clear programs of
/// several outputs ([`MaliState::clear_programs_mrt`]: a report-es2 build,
/// or one whose program did not compile at init): the one-output clear
/// quad writes target 0 only. A whole clear of some draw buffers before
/// any draw is their start value ([`start_clear`]); elsewhere the quad of
/// the frame's slot count writes the targets the clear names.
pub const NOT_BUILT_TARGETS_CLEAR: &str =
    "mali: a colour clear of several targets other than one whole clear before any draw, in a build without the clear programs of several targets, is not built yet";
/// A colour clear drawn as a quad (masked, scissored, or after a draw)
/// while draw buffer 0 is GL_NONE (`GlesDrawTarget::out_shift`), in a
/// build without the clear programs of several outputs
/// ([`NOT_BUILT_TARGETS_CLEAR`]): the one-output clear quad's program
/// writes output 0, whose slot is empty. A whole clear before any draw is
/// the start value of the targets ([`start_clear`]).
pub const NOT_BUILT_SHIFTED_CLEAR: &str =
    "mali: a colour clear other than one whole clear before any draw, while draw buffer 0 is GL_NONE, in a build without the clear programs of several targets, is not built yet";
pub const NOT_BUILT_TARGET_FORMAT: &str =
    "mali: an R32F colour target, or one of a format this back end does not know, is not built yet";
/// An integer colour target (`frame::TargetFormat::is_integer`) whose old
/// image a frame would draw back, or that a colour clear would draw as a
/// quad: the colour preload's and the clear quad's programs store fp32
/// colours, which the blend descriptor would convert into the integers
/// rather than keep their bits (Mesa preloads one through a program of the
/// target's integer type, pan_fb_preload.c). A frame that starts from one
/// whole colour clear of it is built.
pub const NOT_BUILT_INT_LOAD: &str = "mali: an integer colour target in a frame that does not start from a whole colour clear, or a masked or scissored clear of one, is not built yet";
/// The row pitch in bytes does not fit the Render Target descriptor's
/// 32-bit row stride.
pub const INVALID_ROW_STRIDE: &str = "mali: the target's row pitch in bytes does not fit 32 bits";
/* The draw state the frame builder does not build, one line per cause
 * (`check`, in this order). */
/// A blend factor or equation code outside `shc_blend_factor` /
/// `shc_blend_func`: the GL core's defect.
pub const INVALID_BLEND_CODE: &str = "mali: a blend factor or equation code that is not the core's";
/// A cull code outside `GLES_CULL_*`: the GL core's defect.
pub const INVALID_CULL: &str = "mali: the draw's cull winding is not the core's";
pub const INVALID_PRIMITIVE: &str = "mali: the draw's primitive is not a GL primitive";
/// The GL core hands u16 or u32 indices (`GlesDraw::index_size` 2 or 4),
/// `index_bytes` of them staged; anything else is the core's defect.
pub const INVALID_INDEX_SIZE: &str =
    "mali: an indexed draw whose indices are not the core's u16 or u32 (index_size 2 or 4, that many bytes each)";
/// `GlesDraw::occlusion_query` past the handles the GL core hands
/// (1 .. `GLES_QUERY_HANDLES`): the core's defect.
pub const INVALID_QUERY_HANDLE: &str =
    "mali: a draw counted on an occlusion query handle outside 1 .. GLES_QUERY_HANDLES";
/// A depth/stencil attachment smaller than the colour target: the frame
/// writes it back over the whole target (ES 3.0's render area is the
/// intersection; the builder has no such area).
pub const NOT_BUILT_ZS_SIZE: &str = "mali: a depth/stencil attachment smaller than the colour target is not built yet";
/// A frame would use a depth/stencil attachment one of whose planes a past
/// frame drew into and nothing cleared since, and the depth/stencil preload
/// program did not build at `init` (its line was logged then).
pub const NOT_BUILT_ZS_PRELOAD: &str =
    "mali: a frame that uses depth or stencil drawn by an earlier frame and not cleared since, and no Z/S preload program (see its log line at init)";
/// A plane a past frame drew in the buffer of another attachment pair (the
/// object was drawn in another framebuffer), when no buffer holds it any
/// more: its pair's buffer entry was given up (`zs_buffer`), so there is
/// nothing to copy into this pair's buffer ([`take_plane`]). A plane whose
/// buffer is there is copied and drawn.
pub const NOT_BUILT_ZS_ELSEWHERE: &str =
    "mali: a depth or stencil object drawn in another framebuffer's depth/stencil pair whose buffer no longer holds it is not built yet";
/// The clear program did not compile or link at `init` (its line was
/// logged then): a clear that needs the quad is refused.
pub const NOT_BUILT_CLEAR_PROGRAM: &str =
    "mali: a clear that needs the clear quad, whose program did not build at init (see its log line)";
pub const NOT_BUILT_ATTRIBUTE: &str =
    "mali: a vertex attribute of a type without a pixel format here, or with no data, is not built yet";
/// A buffer object above the Buffer descriptor's 32-bit size.
pub const NOT_BUILT_ATTRIBUTE_BUFFER_SIZE: &str =
    "mali: a vertex attribute in a buffer object of 4 GiB or more (the Buffer descriptor's size is 32 bits) is not built yet";
/// Two GL locations of the vertex shader name one attribute record. The
/// compiler numbers a record per location read (Mesa's
/// `util_bitcount64(inputs_read & BITFIELD_MASK(loc))`), so this is a
/// record the compiler did not make, not a shape left unbuilt.
pub const INVALID_ATTRIBUTE_RECORDS: &str =
    "mali: the vertex shader's attribute records name one record from two locations";

/// GL's initial current value of a generic attribute, (0, 0, 0, 1) (ES 2.0
/// section 2.7), as Mesa's current-value element holds it: four floats
/// (`_mesa_draw_current_attrib`, R32G32B32A32_FLOAT).
pub const INITIAL_CURRENT_VALUE: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

pub const NOT_BUILT_TEXTURE_FORMAT: &str =
    "mali: a texture stored in a class this back end does not sample (backend.rs texel_format) is not built yet";
pub const NOT_BUILT_TEXTURE_TYPE: &str =
    "mali: a texture other than one 2D image, a cube map of six faces, a 2D array of at most 256 layers or a 3D texture of at most 256 slices of texels is not built yet";
/// An imported image's texture is copied (its rows are not
/// [`TEXTURE_ROW_ALIGN`] bytes) and the GL core gave no CPU view of it, or
/// one shorter than its rows.
pub const INVALID_TEXTURE_STORAGE: &str = "mali: a texture to copy without a CPU view of its rows";
/// The imported image to copy is the open frame's own target: sampling
/// what the draw renders is undefined in GL (ES 2.0 4.4.3, a feedback loop).
pub const NOT_BUILT_TEXTURE_FEEDBACK: &str =
    "mali: a draw that samples the texture its own frame renders into is not built yet";
/// A draw's binding names a depth texture this backend said it samples
/// from its own buffer ([`mali_depth_sampled`]), and no buffer holds that
/// depth any more: the GL core left the texels stale, so nothing else is
/// right to sample.
pub const NOT_BUILT_DEPTH_SAMPLE_GONE: &str =
    "mali: a depth texture sampled from its depth buffer, and no buffer holds its depth any more";

/// Does a draw sample a rendered depth texture from the attachment pair's
/// D24S8 buffer in place ([`mali_depth_sampled`])? On (the default): the
/// GL core neither waits for the depth pass nor resolves it on the CPU.
/// Off: every such draw samples the R32F texels [`mali_depth_resolve`]
/// fills, as before; host tests that check those texels turn it off.
pub static DEPTH_IN_PLACE: AtomicBool = AtomicBool::new(true);

/// A frame starts from the old image and the preload program did not build
/// at init (its log line says why).
pub const NOT_BUILT_PRELOAD_PROGRAM: &str =
    "mali: a frame without a colour clear, and no preload program to draw the old image back, is not built yet";

/// The texture unit reads a linear row stride that is a multiple of 64
/// bytes: measured on the NanoPC-T6 (0dce654a8:tools/mali/board-ref/2026-10-19-texture,
/// `stride/`: W x 4 textures of 64- and 128-byte rows sample right, of 32,
/// 80 and 96 read back as zeros, with no fault). Mesa lays its linear images
/// out so (`pan_linear_or_tiled_row_align_req` is 64 for these formats on
/// v7+, Mesa 26.2.1 src/panfrost/lib/pan_layout.h:164-230) and refuses an
/// imported one that is not (pan_mod.c:741-746). The GL core lays every
/// row it allocates out so (`YakoglBackend::linear_row_align`). An image
/// imported at its producer's pitch (a native buffer) may not be: this
/// backend does not refuse it as Mesa does, it samples a copy with
/// 64-byte rows from the frame's data arena, and counts every copy
/// (`MaliState::row_copies`, printed at shutdown).
pub const TEXTURE_ROW_ALIGN: u32 = 64;

/// The GL core's mip chain layout for this backend
/// (`YakoglBackend::mip_level_align`): one row pitch, level 0's, every level
/// on a 64-byte boundary, the GC7000's layout, at a level 0 pitch of whole
/// [`TEXTURE_ROW_ALIGN`] bytes: every level is sampled in place (Mesa's
/// linear levels each start on 64 bytes, `pan_image_slice_align`,
/// pan_layout.h:155-161).
pub const MIP_LEVEL_ALIGN: u32 = 64;

/// Initialise the GPU through the OSAL (see the module documentation).
pub extern "C" fn mali_init() -> i32 {
    // SAFETY: the backend entry points run one at a time (the GL core's
    // single-threaded contract), and each takes the state once.
    let g = unsafe { STATE.get() };
    if g.up {
        return 0;
    }
    match bring_up(g) {
        Ok(()) => {
            g.up = true;
            frame_open_to_osal(false);
            0
        }
        Err(rc) => {
            release(g);
            rc
        }
    }
}

/// `GL_RENDERER` before the backend found its GPU's model (no `init` yet,
/// or a host test's mock backend): it names no model rather than a wrong one.
pub const RENDERER_NO_MODEL: &[u8] = b"Arm Mali (YakoGL)\0";

/// `GL_RENDERER`, NUL-terminated: the string of the model `init` found
/// ([`super::model::Model::renderer`]), `"Arm Mali-G610 (YakoGL)"` on the
/// NanoPC-T6; [`RENDERER_NO_MODEL`] without one. A context exists only after
/// `init` succeeded (`eglInitialize`), so a GL client always sees a model.
pub fn renderer() -> &'static [u8] {
    // SAFETY: as in `mali_init`; the GL core calls this on its own thread.
    let g = unsafe { STATE.get() };
    g.model.map_or(RENDERER_NO_MODEL, |m| m.renderer)
}

/// Does this back end need an in-place indexed draw's index bounds
/// (`gl::hooks::index_bounds`)? Yes while it is up on an arch-7 GPU
/// ([`jm_path`]: the vertex job shades the vertices between the smallest
/// and the largest index); arch 10's frame does not read them.
pub fn needs_index_bounds() -> bool {
    // SAFETY: as in `renderer`.
    let g = unsafe { STATE.get() };
    g.up && g.jm.is_some()
}

/// The arch-7 path records the last draw again without its state
/// ([`jm_path::repeat`]); arch 10's frame has no such way.
pub fn repeat_draw() -> Option<crate::gl::hooks::RepeatDraw> {
    fn repeat(d: &GlesDraw, other: crate::gl::hooks::Other) -> bool {
        // SAFETY: as in `mali_init`.
        jm_path::repeat(unsafe { STATE.get() }, d, other)
    }
    needs_index_bounds().then_some(repeat)
}

/// Submit the open frame, wait for every frame, then give every buffer back.
pub extern "C" fn mali_shutdown() {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if g.up {
        let _ = end_open(g);
        let _ = wait_all(g);
    }
    release(g);
    g.up = false;
}

/// A shader as the frame builder takes it: the code and its meta.
#[derive(Clone, Copy, Debug)]
pub struct ShaderInput<'a> {
    pub code: &'a [u8],
    pub meta: ShaderMeta<'a>,
    /// The bytes of thread-local storage a thread of it uses
    /// ([`StageMeta::tls_size`]): the uploaded program's
    /// [`frame::Program::tls_size`].
    pub tls_size: u32,
}

/* The frame memory: one slot holds the open frame while the other may still
 * be read by the GPU. A frame holds every draw from the clear that opens it
 * to the flush, each with its own descriptors, vertex data and program
 * copies, so the sizes hold a few hundred of the measured draws (about
 * 1.6 KiB of descriptors, 0.7 KiB of program and 70 stream words each);
 * each region's high-water is logged when it rises. A 4x frame that splits
 * goes on from its samples (the sample store), and gl_test case 198 draws
 * 1024 times into one, as Mesa runs it
 * (one frame a picture, 0dce654a8:tools/mali/board-ref/2026-10-20-mesa-refs): its
 * draws take 640 bytes of descriptors, 29 stream words and 96 bytes of
 * vertex data each (programs are cached), so the descriptors and the
 * stream hold about 1600 of them. The data region is the first chunk of
 * the frame's data pool: a draw whose data does not fit what is left grows
 * the pool by a chunk of `MAX2(DATA_BYTES, block)` bytes ([`grow_data`]),
 * as Mesa's pool and stream uploader do (gl_test case 197 stages 516,128
 * bytes of client arrays for one draw); a frame whose data fits is built
 * as before, in the first chunk alone. */
const DESC_BYTES: usize = 1024 * 1024;
const DATA_BYTES: usize = 256 * 1024;
const CODE_BYTES: usize = 128 * 1024;
const SPD_BYTES: usize = 32 * 1024;
const CS_WORDS: usize = 48 * 1024;
const CONTEXT_BYTES: usize = 4096;
const INIT_WORDS: usize = 16;
const SLOTS: usize = 2;
/// The bound on one fence wait: a frame of this backend takes well under a
/// millisecond on the board (L1); a wait that runs out is lost work.
const WAIT_US: i64 = 5_000_000;

/// One occlusion query handle's counter: a qword for each of the 64 core ids
/// a shader core mask can name. Mesa sizes it `8 * core_id_range`
/// (`panfrost_create_query`, Mesa 26.2.1 pan_context.c:689; the T6's
/// shader_present 0x50005 gives 19), from a query the OSAL does not answer
/// here (`OsalMaliGpu`); a qword no core writes stays 0, so the sum of all
/// of them is the sum of the written ones.
const QUERY_BLOCK_BYTES: usize = 8 * 64;
/// Every handle's counter, `GLES_QUERY_HANDLES` blocks (handle 0, no query,
/// unused).
const QUERY_BYTES: usize = QUERY_BLOCK_BYTES * backend::GLES_QUERY_HANDLES as usize;

/// The regions of one slot, in this order: desc, data, code, spds, cs.
const REGIONS: [(&str, usize, u32); 5] = [
    ("desc", DESC_BYTES, OSAL_MEM_DATA),
    ("data", DATA_BYTES, OSAL_MEM_DATA),
    ("code", CODE_BYTES, OSAL_MEM_GPU_EXEC),
    ("spds", SPD_BYTES, OSAL_MEM_DATA),
    ("cs", 8 * CS_WORDS, OSAL_MEM_DATA),
];

/// The frame a slot last held, until the OSAL said it completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InFlight {
    kick: u32,
    fence: i64,
    /// A wait for it timed out or failed. The GPU may still read the slot,
    /// so the slot stays in flight; from now on its completion is read from
    /// the OSAL's `completed` (never waited for again), and a draw that
    /// needs the slot is refused ([`SLOT_STILL_IN_FLIGHT`]) until then.
    wait_failed: bool,
}

#[derive(Clone, Copy)]
struct Slot {
    mem: [OsalGpuMem; 5],
    /// The data chunks grown after `mem[1]` ([`grow_data`]), kept for the
    /// slot's later frames; given back at shutdown, or when one that holds
    /// nothing of the open frame is too small for a block.
    data_chunks: [OsalGpuMem; POOL_CHUNKS - 1],
    /// The varying chunks grown after `mem[4]` on an arch-7 GPU, whose
    /// frames keep their varying buffers there (src/mali/backend_jm.rs
    /// `grow_varyings`); as `data_chunks`. Unused on arch 10.
    vary_chunks: [OsalGpuMem; POOL_CHUNKS - 1],
    /// The thread-local storage of the slot's frames
    /// ([`thread_storage`]): made when a frame's program first uses it,
    /// grown when one needs more, kept for the slot's later frames and
    /// given back at shutdown. Each slot has its own, as Mesa gives each
    /// batch its own (`panfrost_batch_get_scratchpad`, pan_job.c:421-441):
    /// a frame in flight never shares it with the one being recorded.
    tls: OsalGpuMem,
    in_flight: Option<InFlight>,
}

/// What one draw is drawn into: the colour target and the depth/stencil
/// objects. A draw with another key ends the open frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TargetKey {
    gpu: u64,
    w: u32,
    h: u32,
    row_stride: u32,
    /// The same memory in another format, or rasterised at another sample
    /// count, is another target.
    format: frame::TargetFormat,
    /// `GlesDraw::target_alpha_bits`: the frame's colour preload reads
    /// alpha 1 for a GL format without alpha ([`frame::OpenFrame::alpha_bits`]).
    alpha_bits: u8,
    samples: u8,
    ds_id: u32,
    /// The depth and the stencil object (`GlesDraw::depth_id`,
    /// `stencil_id`) and their storage generations.
    objects: [(u32, u32); 2],
    ds_w: u32,
    ds_h: u32,
    /// Colour targets 1.. of a draw of several that store somewhere, in
    /// order, `None` past the last ([`colour_targets`]): another set is
    /// another frame. A GL_NONE draw buffer between them is not one of
    /// them but an empty slot ([`TargetKey::empty`]).
    more: [Option<SampleKey>; DRAW_TARGETS - 1],
    /// `GlesDraw::target_id` / `target_gen`: the renderbuffer behind colour
    /// target 0 and its storage generation (0 for the window, a texture or
    /// an EGLImage). The sample store's key ([`sample_id`]); another
    /// renderbuffer in the same memory is another target.
    id: u32,
    gen: u32,
    /// `GlesDraw::target_ids` / `target_gens` of colour targets 1..
    /// (`more[k]`'s), (0, 0) past the last: the sample store's key of
    /// each ([`sample_id_of`]), as `id` / `gen` are target 0's.
    more_ids: [(u32, u32); DRAW_TARGETS - 1],
    /// The frame's empty render-target slots (bit s: slot s, draw buffer
    /// s, fragment output s; [`frame::OpenFrame::empty_slots`]): the
    /// leading GL_NONE draw buffers (`GlesDrawTarget::out_shift` of target
    /// 0) and each GL_NONE draw buffer between two colour targets
    /// (`GlesDrawTarget::gpu` 0, glDrawBuffers({ATT0, GL_NONE, ATT2})).
    /// Another list is another frame: the outputs go to other slots.
    empty: u8,
}

/// Where one plane of the open frame's attachment starts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    /// No object on this attachment point.
    Absent,
    /// The object holds nothing GL keeps: any value will do.
    Undefined,
    /// Cleared to this value (depth as `f32` bits, the stencil value), by
    /// this frame or before it.
    Value(u32),
    /// A past frame drew into it: this pair's buffer holds its contents,
    /// which a frame that uses the attachment preloads.
    Unloaded,
    /// A past frame drew into it in another pair's buffer: the frame's
    /// first use of the attachment copies it into this pair's
    /// ([`take_plane`]), and it is then `Unloaded`.
    Elsewhere,
}

/// The open frame's depth/stencil attachment.
#[derive(Clone, Copy, Debug)]
struct OpenZs {
    /// Its buffer, an index of `MaliState::zsbufs`.
    buf: usize,
    start: [Start; 2],
    /// A draw of the frame wrote the plane.
    written: [bool; 2],
}

/// The frame being recorded.
#[derive(Clone, Copy)]
struct OpenFrame {
    slot: usize,
    /// The tops of the desc, data, code and spds arenas, and the stream's
    /// length.
    tops: Tops,
    cs_len: usize,
    frame: frame::OpenFrame,
    key: TargetKey,
    target: frame::Target,
    clear: [f32; 4],
    zs: Option<OpenZs>,
    /// A 4x frame that keeps its samples (`frame.sample_store`): the
    /// per-sample preload in its code arena, which the resolve after it
    /// runs ([`frame::resolve_frame`]), as does its own colour preload when
    /// the store holds its target's samples.
    kept: Option<frame::FrameShader>,
}

/// One depth/stencil buffer: the attachment pair it is for (its `ds_id`; 0:
/// free), its size and its memory. Memory is given back only at shutdown:
/// a frame in flight may still write it back, and the queue runs frames in
/// order, so a buffer given to another pair is written by its later frames
/// after the earlier frame's write-back.
///
/// The layout is linear D24S8, one 32-bit word a pixel, the depth in the
/// low 24 bits, row 0 at GL's y 0, `pitch` words a row ([`zs_pitch`]): the
/// one row pitch the frames' write-back and preloads, the depth views and
/// every CPU read and write of the buffer use.
#[derive(Clone, Copy)]
struct ZsBuf {
    ds_id: u32,
    w: u32,
    h: u32,
    /// Words a row, `w` or more ([`zs_pitch`]).
    pitch: u32,
    /// 0: one D24S8 image. Otherwise the buffer of a 4x pair that keeps its
    /// samples ([`zs_sample_planes`]): four images this many bytes apart,
    /// sample k at image k; the CPU reads image 0 (sample 0, what a 4x
    /// frame of one image wrote back) and writes every image
    /// ([`spread_samples`]).
    planes: u32,
    mem: OsalGpuMem,
}

impl ZsBuf {
    /// The row stride in bytes.
    fn row_stride(&self) -> u32 {
        4 * self.pitch
    }

    /// The words the buffer's `h` rows take.
    fn words(&self) -> usize {
        (self.pitch as usize).saturating_mul(self.h as usize)
    }
}

/// The row pitch in words of a depth/stencil buffer `w` pixels wide on this
/// GPU. On arch 7 its rows are a multiple of 64 bytes, as Mesa lays out
/// every linear and tiled surface from arch 7 on
/// (`pan_linear_or_tiled_row_align_req` is 64 for Z24_UNORM_S8_UINT and
/// S8_UINT, Mesa 26.2.1 src/panfrost/lib/pan_layout.h:164-230; a pitch
/// that is not is refused, src/panfrost/lib/pan_mod.c:741-750), and the
/// G31's depth/stencil preload reads the buffer as a texture. A frame that
/// preloaded the stencil of a 600-wide buffer at 2400 bytes a row never
/// finished on the board (gl_test case 168, issue #31625); the row stride
/// was its only difference from Mesa's frame (tools/mali/panfrost/jm_ref/gl
/// `preload_stencil_600`). On arch 10 the rows stay `4 * w` bytes, the
/// G610's byte-pinned frames' layout: Mesa asks 64 bytes there too, and
/// the G610 passes case 168 at 2400 (a change of its own, with its frames
/// re-pinned, if it is to follow).
fn zs_pitch(g: &MaliState, w: u32) -> u32 {
    if g.jm.is_some() {
        w.next_multiple_of(TEXTURE_ROW_ALIGN / 4)
    } else {
        w
    }
}

/// One GL object's plane: (object, its storage generation, depth 0 or
/// stencil 1) and what the plane holds. Id 0 is a free entry; a plane not
/// listed is [`Plane::UNDEFINED`].
#[derive(Clone, Copy)]
struct PlaneEntry {
    id: u32,
    gen: u32,
    aspect: usize,
    plane: Plane,
    /// The attachment pair (`ds_id`) whose buffer holds a live plane.
    ds_id: u32,
    /// The plane's size, the attachment pair's `ds_w` x `ds_h` when it was
    /// recorded: what [`mali_ds_write`] makes a buffer of for a plane that
    /// holds a clear only.
    w: u32,
    h: u32,
}

const NO_PLANE: PlaneEntry = PlaneEntry { id: 0, gen: 0, aspect: 0, plane: Plane::UNDEFINED, ds_id: 0, w: 0, h: 0 };
/// The `ds_id`s of the buffers [`mali_ds_write`] makes for a plane that
/// holds a clear only: bit 15 set and bit 31 clear, `DS_WRITE_PAIR | k` for
/// `k < PLANES`. The GL core never names a pair so (gl/draw.rs
/// `resolve_ds_storage`): a window's id has bit 31 set, and a framebuffer
/// object's two halves are bits 30..16 and 14..0, bit 15 always clear.
const DS_WRITE_PAIR: u32 = 0x8000;
/// The planes kept: a depth and a stencil for each depth/stencil buffer.
const PLANES: usize = 2 * ds_retention::DS_SLOTS;
const NO_ZSBUF: ZsBuf = ZsBuf { ds_id: 0, w: 0, h: 0, pitch: 0, planes: 0, mem: OsalGpuMem::ZERO };

/// Where the four samples of a 4x target are kept between frames, one plane
/// a sample ([`frame::SampleStore`]), as Mesa keeps a multisampled surface
/// (tools/cts/log/2026-10-28-splitref): every 4x frame writes its samples
/// into its target's slot (Writeback MSAA Layered) and, in the same kick, a
/// resolve averages them into the single-sampled target the GL core reads
/// ([`frame::resolve_frame`]; for a 4x framebuffer object, the
/// renderbuffer's resolved storage that `glBlitFramebuffer` copies). A later
/// frame of the same target that starts from its image draws the samples
/// back once a sample (the per-sample preload), not the resolved colour into
/// all four (gl_test case 214 splitkick, issue #32).
///
/// The slots are a [`MsaaStore`] keyed on the renderbuffer behind the colour
/// target, `(GlesDraw::target_id, target_gen)` ([`sample_id`]), so that a
/// deleted or respecified renderbuffer never meets its old samples, whatever
/// address its new storage gets; a target with no renderbuffer (the 4x
/// window) keeps its address as the key, generation 0. The slot also keeps
/// the target's layout ([`SampleKey`]: address, size, row stride, format),
/// compared on every lookup; a slot of another layout is freed and made
/// again. A slot stops being loadable
/// ([`crate::msaa_store::Slot::mark_cleared`]) when a frame that does not
/// keep its samples writes its memory (a single-sample draw into the same
/// memory), and goes when its renderbuffer goes ([`mali_attachment_gone`]:
/// deletion, respecification, a whole invalidate) or its surface goes; the
/// release of the memory ([`mali_texture_released`]) frees any slot whose
/// target overlaps it, a second guard.
#[derive(Clone, Copy)]
struct SampleMem {
    /// Four planes of the target (the OSAL keeps it until the kicks that
    /// may use it complete, `gpu_free`'s contract).
    mem: OsalGpuMem,
    /// The target whose samples it holds.
    key: SampleKey,
}

/// The sample store's id and generation for target `key`: the renderbuffer's
/// `(target_id, target_gen)` (`GlesDraw`, `ds_object_id(serial, false)`,
/// below bit 30). A target with no renderbuffer (the window, id 0) keeps its
/// address, tagged with bit 63 so that it never meets a renderbuffer id.
fn sample_id(key: &TargetKey) -> (u64, u32) {
    sample_id_of(key.id, key.gen, key.gpu)
}

/// [`sample_id`] of a colour target with renderbuffer `id` (0: none),
/// storage generation `gen` and memory at `gpu`: target 0's, or one of
/// targets 1.. ([`TargetKey::more_ids`]).
fn sample_id_of(id: u32, gen: u32, gpu: u64) -> (u64, u32) {
    if id != 0 {
        (u64::from(id), gen)
    } else {
        (1 << 63 | gpu, 0)
    }
}

/// The sample store's slots: the shared default ([`MSAA_SLOTS`]), and at
/// least one a colour target of a draw ([`DRAW_TARGETS`]), so that the slots
/// of a 4x frame of several targets, each touched as the frame opens, never
/// evict one another (the least recently used slot goes, one of an earlier
/// frame's).
const SAMPLE_SLOTS: usize = if DRAW_TARGETS > MSAA_SLOTS { DRAW_TARGETS } else { MSAA_SLOTS };

/// A slot that leaves the store: its memory back to the OSAL.
fn free_sample_mem(mut s: SampleMem) {
    osal::gpu_free(&mut s.mem);
}

/// The sample store's slots whose target `pick` names: forgotten as
/// loadable (`free` false), or freed (`free` true).
fn drop_samples(g: &mut MaliState, free: bool, pick: impl Fn(&SampleKey) -> bool) {
    let mut ids = [0u64; SAMPLE_SLOTS];
    for (id, s) in ids.iter_mut().zip(g.samples.iter().filter(|s| pick(&s.handle.key))) {
        *id = s.id;
    }
    for id in ids.into_iter().filter(|&id| id != 0) {
        if free {
            g.samples.gone(id, free_sample_mem);
        } else if let Some(s) = g.samples.get(id) {
            s.mark_cleared();
        }
    }
}

/// A colour image's memory and layout: the one whose samples the store
/// holds (a [`TargetKey`] without the depth/stencil, which the store does
/// not keep), and each of a frame's targets 1.. ([`TargetKey::more`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SampleKey {
    gpu: u64,
    w: u32,
    h: u32,
    row_stride: u32,
    format: frame::TargetFormat,
}

impl SampleKey {
    fn of(key: &TargetKey) -> SampleKey {
        SampleKey { gpu: key.gpu, w: key.w, h: key.h, row_stride: key.row_stride, format: key.format }
    }

    /// Whether its rows share a byte with `[gpu, gpu + bytes)`.
    fn overlaps(&self, gpu: u64, bytes: u64) -> bool {
        let end = self.gpu.saturating_add(u64::from(self.row_stride) * u64::from(self.h));
        self.gpu < gpu.saturating_add(bytes) && gpu < end
    }
}

/// The sample store's slot for 4x target `t` (its [`TargetKey`] `key`):
/// the slot's address, the bytes from one sample's plane to the next (one
/// plane of the target, its row stride times its height, as Mesa's surface
/// stride: 0x4000 for case 214's 64x64 RGB8, splitref section 4.2,
/// [`msaa_hw::store_surface_stride`]), and whether it holds samples a frame
/// loads ([`crate::msaa_store::Slot::needs_load`]). The slot is looked up by
/// [`sample_id`] and made when there is none; one kept for another layout
/// or generation of that id is freed first. None, so that the frame averages into the target
/// as without a store: the per-sample preload did not build at init (its
/// line was logged), the target's rows are not a multiple of 64 bytes (the
/// preload reads the store as a texture,
/// [`frame::NOT_BUILT_PRELOAD_STRIDE`]), or the OSAL gave no memory (its
/// line is logged by [`alloc`]).
///
/// Each colour target of a 4x draw of several has its own slot, keyed on
/// its own renderbuffer (`GlesDraw::target_ids[k]`, [`TargetKey::more_ids`]):
/// `want` is the target's layout, `(id, gen)` its [`sample_id_of`].
fn sample_store(
    g: &mut MaliState,
    want: SampleKey,
    (id, gen): (u64, u32),
    t: &frame::Target,
) -> Option<(u64, u32, bool)> {
    if g.sample_preload.n == 0 || msaa_hw::sample_words(t.samples) != msaa_hw::sample_words(msaa_hw::SAMPLES_4X) {
        return None;
    }
    let plane = msaa_hw::store_surface_stride(t.row_stride, t.height)?;
    if g.samples.get(id).is_some_and(|s| s.handle.key != want) {
        g.samples.gone(id, free_sample_mem);
    }
    /* four planes of the target's rows: its row stride (a multiple of 64,
     * so of the texel's bytes) as the packed width */
    let bpp = t.format.bytes();
    let size = msaa_hw::sample_size(t.row_stride / bpp, t.height, bpp);
    let slot = g.samples.get_or_alloc(
        id,
        gen,
        size,
        |bytes| {
            let mut mem = OsalGpuMem::ZERO;
            if alloc(bytes, OSAL_MEM_DATA, &mut mem).is_err() {
                osal::gpu_free(&mut mem);
                glog_once!("mali: no sample store of {} bytes: a 4x frame averages into its target", bytes);
                return None;
            }
            Some(SampleMem { mem, key: want })
        },
        free_sample_mem,
    )?;
    Some((slot.handle.mem.gpu, plane, slot.needs_load()))
}

/// The clear program: the two stages' records, compiled and linked at init.
#[derive(Clone, Copy)]
struct ClearProgram {
    built: bool,
    vs: ShcShader,
    fs: ShcShader,
    /// The GL location of `a_pos`.
    location: u8,
}

/// The longest preload program kept: Mesa's of one target is 7
/// instructions, padded to 16 words; that of three targets 25
/// (tools/mali/testdata/preload_mrt3.expect.json), each further target
/// eight more ([`MaliState::target_preload`]).
const PRELOAD_WORDS: usize = 64;

#[derive(Clone, Copy)]
struct PreloadProgram {
    /// 0: not built.
    n: usize,
    words: [u64; PRELOAD_WORDS],
    /// Its preloaded r48-r63.
    preload: u32,
}

const NO_PRELOAD_PROGRAM: PreloadProgram = PreloadProgram { n: 0, words: [0; PRELOAD_WORDS], preload: 0 };

/// Compile a preload program (once, at init) with its builder
/// (src/shaderc/online/mali/preload.rs): `what` names it in the log.
fn build_preload_program<F>(what: &str, build: F) -> PreloadProgram
where
    F: for<'s> FnOnce(
        &'s mut [u64],
        &crate::shaderc::online::arena::Arena<'_>,
    ) -> Result<
        crate::shaderc::online::mali::preload::Preload<'s>,
        crate::shaderc::online::mali::MaliError,
    >,
{
    let mut out = [0u64; PRELOAD_WORDS];
    let r = crate::shaderc::online::store::with_scratch(|s| build(&mut out, s).map(|p| (p.code.len(), p.preload)));
    match r {
        Some(Ok((n, preload))) => {
            glog!("mali: {} preload program built: {} bytes of code", what, 8 * n);
            PreloadProgram { n, words: out, preload: (preload >> 48) as u32 }
        }
        Some(Err(e)) => {
            glog!("mali: {} preload program did not build: {:?}", what, e);
            NO_PRELOAD_PROGRAM
        }
        None => {
            glog!("mali: {} preload program did not build: the compiler's scratch arena is held", what);
            NO_PRELOAD_PROGRAM
        }
    }
}

/// The longest blend shader kept: the longest of dEQP-GLES2's is 22
/// instructions (tools/mali/testdata/blend_deqp.words), padded to 32 words.
const BLEND_SHADER_WORDS: usize = 32;

/// The blend shaders compiled so far, one per equation (Mesa caches them on
/// the equation without its constants, pan_blend_cso.c:59-98: one serves
/// every glBlendColor).
const BLEND_SHADERS: usize = 8;

#[derive(Clone, Copy)]
struct BlendShaderProgram {
    eq: crate::shaderc::online::mali::blend::Key,
    /// 0: a free entry.
    n: usize,
    words: [u64; BLEND_SHADER_WORDS],
}

const NO_BLEND_SHADER: BlendShaderProgram = BlendShaderProgram {
    eq: {
        use crate::shaderc::online::mali::blend::{Base, Channel, Factor, Func, Key, Target};
        let zero = Factor { base: Base::One, invert: true };
        let c = Channel { func: Func::Add, src: zero, dst: zero };
        Key { rgb: c, alpha: c, mask: 0, samples: 0, colour_f32: false, target: Target::Rgba8, rt: 0 }
    },
    n: 0,
    words: [0; BLEND_SHADER_WORDS],
};

/// The blend shader of `eq`, from the cache or compiled now
/// (src/shaderc/online/mali/blend.rs); None when it does not compile, which
/// the frame builder then refuses by name.
fn blend_shader(g: &mut MaliState, eq: crate::shaderc::online::mali::blend::Key) -> Option<BlendShaderProgram> {
    if let Some(p) = g.blend_shaders.iter().find(|p| p.n != 0 && p.eq == eq) {
        return Some(*p);
    }
    let mut out = [0u64; 2 * BLEND_SHADER_WORDS];
    let r = crate::shaderc::online::store::with_scratch(|sc| {
        crate::shaderc::online::mali::blend::shader(&mut out, sc, eq, eq.target.conversion()).map(|b| b.code.len())
    });
    let n = match r {
        Some(Ok(n)) if n <= BLEND_SHADER_WORDS => n,
        Some(Ok(n)) => {
            glog!("mali: the blend shader of {:?} is {} words, more than the {} kept", eq, n, BLEND_SHADER_WORDS);
            return None;
        }
        Some(Err(e)) => {
            glog!("mali: the blend shader of {:?} did not build: {:?}", eq, e);
            return None;
        }
        None => {
            glog!("mali: the blend shader of {:?} did not build: the compiler's scratch arena is held", eq);
            return None;
        }
    };
    let mut p = BlendShaderProgram { eq, n, words: [0; BLEND_SHADER_WORDS] };
    p.words[..n].copy_from_slice(&out[..n]);
    /* Once, then counted (glog_once!): a blend row of dEQP builds one per
     * case, and the Key's Debug text made this a 300-byte line per case on
     * the NanoPC-T6's console (docs/notes/mali-t6-runner.md). The refusals
     * above stay one line each. */
    glog_once!("mali: blend shader of {:?} built: {} bytes of code (later builds are counted, not printed)", eq, 8 * n);
    /* a full table drops its oldest entry */
    g.blend_shaders.copy_within(0..BLEND_SHADERS - 1, 1);
    g.blend_shaders[0] = p;
    Some(p)
}

/// A draw's blend shader: the words [`blend_shader`] compiled.
#[derive(Clone, Copy)]
struct DrawBlendShader {
    n: usize,
    words: [u64; BLEND_SHADER_WORDS],
}

impl DrawBlendShader {
    fn of(words: &[u64]) -> DrawBlendShader {
        let mut s = DrawBlendShader { n: words.len(), words: [0; BLEND_SHADER_WORDS] };
        s.words[..words.len()].copy_from_slice(words);
        s
    }

    fn words(&self) -> &[u64] {
        &self.words[..self.n]
    }
}

/// The blend shader a draw needs (`blend::needs_shader`) and that is built
/// here (`blend::shader_key`: an RGBA8 target, 1x or 4x, the fragment
/// program's colour fp16 or fp32), compiled. None
/// for a draw that needs none, or one not built (the frame builder refuses
/// that draw by name).
fn draw_blend_shader(
    g: &mut MaliState,
    d: &GlesDraw,
    target: &frame::Target,
    colour_f16: bool,
) -> Result<Option<DrawBlendShader>, FrameError> {
    /* the mask `add_gl_draw` gives the frame */
    let mask = if d.color_write { target.format.draw_mask(d.color_mask, d.target_alpha_bits) } else { 0 };
    if !d.blend || mask == 0 || depth_only(d) {
        return Ok(None);
    }
    let b = blending(d)?;
    if !blend::needs_shader(&b, &d.blend_color) {
        return Ok(None);
    }
    let eq = blend::shader_key(&b, u32::from(mask), target.samples, target.format, colour_f16);
    Ok(eq.and_then(|eq| blend_shader(g, eq)).map(|p| DrawBlendShader::of(&p.words[..p.n])))
}

const NO_CLEAR_PROGRAM: ClearProgram =
    ClearProgram { built: false, vs: ShcShader::ZERO, fs: ShcShader::ZERO, location: 0 };

struct MaliState {
    up: bool,
    /// The GPU's model, found at init ([`super::model::model`]); `None`
    /// before init and after shutdown.
    model: Option<&'static super::model::Model>,
    /// The GPU's thread counts ([`OSAL_QUERY_MALI_THREADS`]), which size a
    /// frame's thread-local storage; `None` when the OSAL does not answer
    /// (a program that uses the storage is then refused,
    /// [`NOT_BUILT_THREAD_COUNTS`]).
    threads: Option<frame::GpuThreads>,
    user_regs: u32,
    ctx: Option<frame::Context>,
    context: OsalGpuMem,
    geometry: OsalGpuMem,
    init: OsalGpuMem,
    /// The occlusion counters ([`QUERY_BYTES`]): `query_begin` zeroes a
    /// handle's block, a counted draw names it (`OQ`), `query_result` sums it.
    queries: OsalGpuMem,
    slots: [Slot; SLOTS],
    /// The slot the next frame is built in (the open frame's, while one is
    /// open).
    next: usize,
    open: Option<OpenFrame>,
    /// The frames ended into a slot's stream and not submitted yet
    /// ([`Held`]); only while [`MaliState::hold`] is on, or was until the
    /// submit that follows it.
    held: Option<Held>,
    /// A frame that ends is held, not submitted: the next frame goes on in
    /// its stream, one kick for all of them ([`mipmap`]: the frame that
    /// rendered level 0 and the chain's levels).
    hold: bool,
    zsbufs: [ZsBuf; ds_retention::DS_SLOTS],
    planes: [PlaneEntry; PLANES],
    clear_program: ClearProgram,
    /// The mipmap quad's program ([`mipmap::MIP_VS`], [`mipmap::MIP_FS`]),
    /// compiled at init on arch 10: glGenerateMipmap draws each level with it.
    mip_program: ClearProgram,
    /// The kick that holds the newest GPU mipmap chain's last level (0: none
    /// yet), which [`mipmap::mali_return_mipmap_chain`] waits for.
    mip_kick: u32,
    /// The clear programs of a frame of 2, 3 and 4 render-target slots
    /// ([`CLEAR_FS_MRT`], index: slots - 2), compiled at init in a build
    /// that is not `report-es2`: a masked or scissored clear, or one after
    /// a draw, in a frame of several slots is a quad of the one of its
    /// slot count, its targets' blends off but for those it clears.
    clear_programs_mrt: [ClearProgram; DRAW_TARGETS - 1],
    /// The colour preload program's words (src/shaderc/online/mali/
    /// preload.rs), compiled at init: a frame without a colour clear draws
    /// the old image back with it.
    preload: PreloadProgram,
    /// The depth/stencil preload programs (`preload::zs`), for the depth
    /// alone, the stencil alone and both ([`zs_variant`]): a frame that
    /// uses depth or stencil a past frame drew draws them back with one.
    zs_preload: [PreloadProgram; 3],
    /// The per-sample depth/stencil preload programs (`preload::zs_samples`),
    /// as [`MaliState::zs_preload`]: a 4x frame whose depth/stencil keeps
    /// its samples draws them back with one. Not all built: no 4x pair
    /// keeps its depth/stencil samples ([`zs_sample_planes`]).
    zs_sample_preload: [PreloadProgram; 3],
    /// The per-sample colour preload program (`preload::colour_samples`),
    /// compiled at init: a 4x frame draws the samples of the sample store
    /// back with it, and so does the resolve after it. Not built: 4x frames
    /// keep no samples ([`sample_store`]).
    sample_preload: PreloadProgram,
    /// The colour preload programs of a frame of several targets
    /// (`preload::colour_targets`), compiled at init, one a mask of the
    /// targets it draws back (index: the mask, bit k target k; 0 is not
    /// built, 1 is [`MaliState::preload`]'s words): a frame of
    /// several that does not start from one whole clear draws back the
    /// targets it does not clear with the one of their mask.
    target_preload: [PreloadProgram; 1 << DRAW_TARGETS],
    /// The sample store, a slot a 4x target ([`SampleMem`]).
    samples: MsaaStore<SampleMem, SAMPLE_SLOTS>,
    /// The blend shaders compiled so far ([`blend_shader`]).
    blend_shaders: [BlendShaderProgram; BLEND_SHADERS],
    /// Kicks submitted, and waits made.
    kicks: u32,
    waits: u32,
    /// The most each region held in any frame, in bytes (desc, data, code,
    /// spds, cs), and the context arena.
    high_water: [usize; 6],
    /// The most depth/stencil buffers held at once.
    zs_high_water: usize,
    /// The compiler's table marks last logged ([`note_table_marks`]).
    table_high_water: [usize; Table::ALL.len()],
    /// Draws that sampled a copy of an imported image whose rows are not
    /// [`TEXTURE_ROW_ALIGN`] bytes ([`needs_copy`]). Printed with the
    /// arenas' high-water lines when a frame ends and the count has reached
    /// a new power of two (1, 2, 4, ...), and at shutdown: a product run
    /// shows whether the copy ever ran, and how often.
    row_copies: u32,
    /// The count last printed.
    row_copies_noted: u32,
    /// The state on an arch-7 GPU (src/mali/backend_jm.rs); `None` on
    /// arch 10, whose state is the fields above.
    jm: Option<jm_path::JmState>,
}

/// Frames ended into slot `slot`'s stream, one after the other as a 4x
/// frame's resolve follows it ([`frame::resolve_frame`]), and not submitted:
/// each one's batch end cleaned the caches its writes went through and
/// invalidated the texture caches the next one's reads go through, so a
/// frame samples what the one before it rendered. The next frame opens at
/// `tops` and `words` ([`open_frame`]); the submit is one kick
/// ([`submit_held`]).
#[derive(Clone, Copy)]
struct Held {
    slot: usize,
    tops: Tops,
    words: usize,
    /// The stream's first frame, whose sample stores and depth/stencil
    /// planes are noted when the kick is submitted. The frames after it are
    /// a mipmap chain's levels ([`mipmap`]), which have neither.
    first: OpenFrame,
}

const NO_SLOT: Slot = Slot {
    mem: [OsalGpuMem::ZERO; 5],
    data_chunks: [OsalGpuMem::ZERO; POOL_CHUNKS - 1],
    vary_chunks: [OsalGpuMem::ZERO; POOL_CHUNKS - 1],
    tls: OsalGpuMem::ZERO,
    in_flight: None,
};

static STATE: Global<MaliState> = Global::new(MaliState {
    up: false,
    model: None,
    threads: None,
    user_regs: 0,
    ctx: None,
    context: OsalGpuMem::ZERO,
    geometry: OsalGpuMem::ZERO,
    init: OsalGpuMem::ZERO,
    queries: OsalGpuMem::ZERO,
    slots: [NO_SLOT; SLOTS],
    next: 0,
    open: None,
    held: None,
    hold: false,
    zsbufs: [NO_ZSBUF; ds_retention::DS_SLOTS],
    planes: [NO_PLANE; PLANES],
    clear_program: NO_CLEAR_PROGRAM,
    mip_program: NO_CLEAR_PROGRAM,
    mip_kick: 0,
    clear_programs_mrt: [NO_CLEAR_PROGRAM; DRAW_TARGETS - 1],
    preload: NO_PRELOAD_PROGRAM,
    zs_preload: [NO_PRELOAD_PROGRAM; 3],
    zs_sample_preload: [NO_PRELOAD_PROGRAM; 3],
    sample_preload: NO_PRELOAD_PROGRAM,
    target_preload: [NO_PRELOAD_PROGRAM; 1 << DRAW_TARGETS],
    samples: MsaaStore::new(),
    blend_shaders: [NO_BLEND_SHADER; BLEND_SHADERS],
    kicks: 0,
    waits: 0,
    high_water: [0; 6],
    zs_high_water: 0,
    table_high_water: [0; Table::ALL.len()],
    row_copies: 0,
    row_copies_noted: 0,
    jm: None,
});

fn note_high_water(slot: &mut usize, label: &str, now: usize, capacity: usize) {
    if now > *slot {
        *slot = now;
        glog!("mali arena '{}': high-water {} of {} bytes", label, now, capacity);
    }
}

/// A line for each of the compiler's tables whose high-water mark
/// ([`crate::shaderc::online::mali::high_water`]) rose since the last call:
/// the compiles only raise the marks, the back end logs them with its
/// arenas' lines, at bring-up and at each frame's end.
fn note_table_marks(g: &mut MaliState) {
    for t in Table::ALL {
        let now = crate::shaderc::online::mali::high_water(t);
        let slot = &mut g.table_high_water[t as usize];
        if now > *slot {
            *slot = now;
            glog!("mali shaderc table '{}': high-water {} of {}", t.label(), now, t.capacity());
        }
    }
}

/// The first reason of the process's, whole. The log line of a refused
/// draw is cut at the OSAL's line limit (`OSAL_LOG_LINE_MAX`) and is
/// written for the first refusal only; a harness that groups by the reason
/// (tools/mali/panthor `panthor-gltest`) reads it here instead.
pub struct FirstRefusal {
    ptr: AtomicPtr<u8>,
    len: AtomicUsize,
}

impl FirstRefusal {
    pub const fn new() -> Self {
        FirstRefusal { ptr: AtomicPtr::new(core::ptr::null_mut()), len: AtomicUsize::new(0) }
    }

    /// Keep `why` when no reason is kept yet.
    pub fn note(&self, why: &'static str) {
        if self.ptr.load(Ordering::Acquire).is_null() {
            self.len.store(why.len(), Ordering::Relaxed);
            self.ptr.store(why.as_ptr().cast_mut(), Ordering::Release);
        }
    }

    /// Keep `why` in place of any reason kept.
    pub fn replace(&self, why: &'static str) {
        self.ptr.store(core::ptr::null_mut(), Ordering::Release);
        self.note(why);
    }

    pub fn get(&self) -> Option<&'static str> {
        let p = self.ptr.load(Ordering::Acquire);
        if p.is_null() {
            return None;
        }
        let n = self.len.load(Ordering::Relaxed);
        // SAFETY: `p` and `n` are a `&'static str`'s, stored by `note` (the
        // length before the pointer, read after it).
        Some(unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(p, n)) })
    }
}

impl Default for FirstRefusal {
    fn default() -> Self {
        Self::new()
    }
}

static FIRST_REFUSAL: FirstRefusal = FirstRefusal::new();

/// The reason of the first draw this backend refused in the process, whole.
pub fn first_refusal() -> Option<&'static str> {
    FIRST_REFUSAL.get()
}

/// The reason of the latest draw this backend refused in the process
/// (a host test that runs several scenes in one process reads each one's).
pub fn latest_refusal() -> Option<&'static str> {
    LATEST_REFUSAL.get()
}

static LATEST_REFUSAL: FirstRefusal = FirstRefusal::new();

fn refuse(why: &'static str) -> i32 {
    FIRST_REFUSAL.note(why);
    LATEST_REFUSAL.replace(why);
    backend::note_draw_refused(why, 0);
    refusal_line(why.as_ptr() as usize, -ENOTSUP, format_args!("{}", why));
    -ENOTSUP
}

/// What the last refusal line was about (a reason's address, or a small
/// errno), 0 after a draw was recorded: a run of draws refused for one
/// reason logs one line, the next case's first refusal logs another.
static LAST_REFUSAL: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Lines [`refusal_line`] wrote, for the host test.
#[cfg(test)]
pub(crate) static REFUSAL_LINES: std::sync::Mutex<std::vec::Vec<std::string::String>> =
    std::sync::Mutex::new(std::vec::Vec::new());

/// One line per refused draw, `yakogl-mali-refusal: <errno> <reason>`
/// (docs/notes/mali-frame-refusals.md, "The per-draw refusal line"), unless
/// the draw before it was refused for the same `key` with none recorded in
/// between.
fn refusal_line(key: usize, errno: i32, why: core::fmt::Arguments) {
    if LAST_REFUSAL.swap(key, Ordering::Relaxed) == key {
        return;
    }
    #[cfg(test)]
    REFUSAL_LINES.lock().unwrap_or_else(|e| e.into_inner()).push(std::format!(
        "yakogl-mali-refusal: {} {}",
        errno,
        why
    ));
    glog!("yakogl-mali-refusal: {} {}", errno, why);
}

/// Why a draw or a clear was not recorded: a frame error (its errno and log
/// line from [`frame_error`]), or an errno whose cause was counted and
/// logged where it happened (a lost slot, a depth/stencil buffer memory
/// could not give). The cause travels to the entry point, so a test reads
/// it whole.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fail {
    Frame(FrameError),
    Errno(i32),
}

impl From<FrameError> for Fail {
    fn from(e: FrameError) -> Self {
        Fail::Frame(e)
    }
}

fn fail_errno(f: Fail) -> i32 {
    match f {
        Fail::Frame(e) => frame_error(e),
        Fail::Errno(rc) => {
            refusal_line(rc.unsigned_abs() as usize, rc, format_args!("errno"));
            rc
        }
    }
}

fn frame_error(e: FrameError) -> i32 {
    match e {
        FrameError::NotBuilt(why) => refuse(why),
        FrameError::Arena(a) => {
            glog_once!("{}", a);
            refusal_line(ENOMEM as usize, -ENOMEM, format_args!("{}", a));
            -ENOMEM
        }
        /* a value the packer or the encoder refused, or an input outside the
         * hardware's range: a builder or caller defect, never masked */
        other => {
            glog_once!("{}", other);
            refusal_line(EINVAL as usize, -EINVAL, format_args!("{}", other));
            -EINVAL
        }
    }
}

/// One OSAL query into `out`.
fn query<T>(what: u32, out: &mut T) -> Result<(), i32> {
    let q = osal::ops().and_then(|o| o.query).ok_or(-ENODEV)?;
    // SAFETY: `out` is a valid exclusive reference of the size passed.
    let rc = unsafe { q(what, (out as *mut T).cast::<c_void>(), core::mem::size_of::<T>()) };
    if rc != 0 {
        glog!("{} (query {} returned {})", NO_MALI_OSAL, what, rc);
        return Err(-ENODEV);
    }
    Ok(())
}

/// The GPU's thread counts, or `None` when the OSAL does not answer
/// [`OSAL_QUERY_MALI_THREADS`] (an optional query: no line is logged) or
/// answers no thread or no core.
fn query_threads() -> Option<frame::GpuThreads> {
    let q = osal::ops().and_then(|o| o.query)?;
    let mut t = OsalMaliThreads::default();
    // SAFETY: `t` is a valid exclusive out-parameter of the size passed.
    let rc = unsafe {
        q(
            OSAL_QUERY_MALI_THREADS,
            (&mut t as *mut OsalMaliThreads).cast::<c_void>(),
            core::mem::size_of::<OsalMaliThreads>(),
        )
    };
    (rc == 0 && t.max_threads != 0 && t.shader_present != 0)
        .then(|| frame::GpuThreads::of(t.max_threads, t.shader_present))
}

/// A buffer of the OSAL's, with an 8-byte-aligned CPU mapping.
fn alloc(size: usize, flags: u32, out: &mut OsalGpuMem) -> Result<(), i32> {
    let rc = osal::gpu_alloc(0, size, flags, out);
    if rc != 0 {
        glog!("mali: the OSAL refused a buffer of {} bytes ({})", size, rc);
        return Err(if rc < 0 { rc } else { -ENOMEM });
    }
    if out.cpu.is_null() || !(out.cpu as usize).is_multiple_of(8) || out.size < size {
        glog!("{}", INVALID_OSAL_BUFFER);
        return Err(-EINVAL);
    }
    Ok(())
}

/// The bytes of a buffer the backend owns.
///
/// # Safety
/// `m` is a live allocation of this backend with a CPU mapping, and the GPU
/// does not read or write it while the slice is used.
unsafe fn bytes_of<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts_mut(m.cpu.cast::<u8>(), m.size) }
}

/// The words of a stream buffer.
///
/// # Safety
/// As [`bytes_of`]; `alloc` checked the mapping's alignment.
unsafe fn words_of<'a>(m: &OsalGpuMem) -> &'a mut [u64] {
    // SAFETY: the caller's contract; 8-byte aligned (checked by `alloc`).
    unsafe { core::slice::from_raw_parts_mut(m.cpu.cast::<u64>(), m.size / 8) }
}

/// Tell the OSAL whether a frame that may read GPU memory is being recorded
/// (`OSAL_QUERY_MALI_FRAME_OPEN`), as the GC7000's frame_open_to_osal and
/// the V3D's job_open_to_osal do: without one it holds a free only for the
/// last submitted kick instead of the next one, which does not exist until
/// something draws (dEQP texture.size on the NanoPC-T6: the 33.5 MB of one
/// case's 2048x2048 mip chain were still held when the next case uploaded
/// its own, in a carve-out of 64 MiB). An OSAL without the query keeps
/// holding for the next kick.
fn frame_open_to_osal(open: bool) {
    if let Some(q) = osal::ops().and_then(|o| o.query) {
        let mut v = open as u32;
        // SAFETY: a u32 in-parameter of the size passed.
        let _ = unsafe { q(OSAL_QUERY_MALI_FRAME_OPEN, (&mut v as *mut u32).cast::<c_void>(), 4) };
    }
}

fn submit(stream_gpu: u64, words: usize) -> Result<i64, i32> {
    let s = osal::ops().and_then(|o| o.submit).ok_or(-ENODEV)?;
    let kick = OsalMaliKick { stream_gpu, stream_bytes: (8 * words) as u32, reserved: 0 };
    // SAFETY: `kick` is a live OsalMaliKick of the size passed.
    let fence = unsafe { s((&kick as *const OsalMaliKick).cast::<c_void>(), core::mem::size_of::<OsalMaliKick>()) };
    if fence < 0 {
        glog_once!("mali: submit of {} words at {:#x} failed ({})", words, stream_gpu, fence);
        return Err(-EIO);
    }
    Ok(fence)
}

/// Why a frame slot could not be had: the errno and the line logged.
type SlotError = (i32, &'static str);

fn wait(g: &mut MaliState, kick: u32, fence: i64) -> Result<(), SlotError> {
    let w = osal::ops().and_then(|o| o.wait).ok_or((-ENODEV, NO_MALI_OSAL))?;
    // SAFETY: a wait on a fence the OSAL returned.
    let rc = unsafe { w(fence, WAIT_US) };
    g.waits += 1;
    if rc > 0 {
        glog_once!("{} (kick {}, fence {}, {} us)", WAIT_TIMED_OUT, kick, fence, WAIT_US);
        return Err((-EIO, WAIT_TIMED_OUT));
    }
    if rc < 0 {
        glog_once!("{} (kick {}, fence {}, OSAL wait {})", WAIT_FAILED, kick, fence, rc);
        return Err((rc, WAIT_FAILED));
    }
    Ok(())
}

/// The OSAL's last completed fence.
fn completed() -> Option<i64> {
    let c = osal::ops().and_then(|o| o.completed)?;
    // SAFETY: a plain query of the OSAL.
    Some(unsafe { c() })
}

/// Free slot `i` of the frame it holds, if any. The slot is free only when
/// the OSAL said that frame completed: a wait that returned 0, or, after a
/// wait for it failed, `completed` at or past its fence. A wait that times
/// out or fails keeps the slot in flight (the GPU may still read it) and
/// returns the wait's error; a slot whose wait failed before is not waited
/// for again and is `-EIO` ([`SLOT_STILL_IN_FLIGHT`]) until it completes.
fn wait_slot(g: &mut MaliState, i: usize) -> Result<(), SlotError> {
    let Some(f) = g.slots[i].in_flight else {
        return Ok(());
    };
    if f.wait_failed {
        if completed().is_some_and(|c| c >= f.fence) {
            g.slots[i].in_flight = None;
            return Ok(());
        }
        glog_once!("{} (kick {}, fence {})", SLOT_STILL_IN_FLIGHT, f.kick, f.fence);
        return Err((-EIO, SLOT_STILL_IN_FLIGHT));
    }
    match wait(g, f.kick, f.fence) {
        Ok(()) => {
            g.slots[i].in_flight = None;
            Ok(())
        }
        Err(e) => {
            g.slots[i].in_flight = Some(InFlight { wait_failed: true, ..f });
            Err(e)
        }
    }
}

/// The slots, the one of the oldest kick first, by the wrapping order of the
/// kick ids ([`kick_order`]). A slot with nothing in flight sorts among the
/// newest: there is nothing to wait for in it.
fn oldest_first(g: &MaliState) -> [usize; SLOTS] {
    let mut order: [usize; SLOTS] = core::array::from_fn(|i| i);
    order.sort_unstable_by_key(|&i| {
        core::cmp::Reverse(g.slots[i].in_flight.map_or(0, |f| kick_order::age(f.kick, g.kicks)))
    });
    order
}

/// Wait for every frame, oldest first; the first error.
fn wait_all(g: &mut MaliState) -> Result<(), SlotError> {
    let mut first = Ok(());
    for i in oldest_first(g) {
        let r = wait_slot(g, i);
        if first.is_ok() {
            first = r;
        }
    }
    first
}

fn bring_up(g: &mut MaliState) -> Result<(), i32> {
    let o = osal::ops();
    if !o.is_some_and(|o| {
        o.gpu_alloc.is_some() && o.submit.is_some() && o.wait.is_some() && o.completed.is_some() && o.query.is_some()
    }) {
        glog!("{}", NO_MALI_OSAL);
        return Err(-ENODEV);
    }
    let mut gpu = OsalMaliGpu::default();
    query(OSAL_QUERY_MALI_GPU, &mut gpu)?;
    /* the arch (`pan_arch`, GPU_ID bits 31:28): an arch-7 GPU is the job
     * manager's (src/mali/backend_jm.rs); every other is brought up as
     * arch 10, whose model lookup refuses what it has no row for */
    if ArchKind::of(gpu.gpu_id) == Some(ArchKind::Jm) {
        return jm_path::bring_up(g, &gpu);
    }
    let mut heap = OsalMaliHeap::default();
    query(OSAL_QUERY_MALI_TILER_HEAP, &mut heap)?;
    let Some(user_regs) = V10::user_regs(gpu.cs_reg_count, gpu.unpreserved_cs_reg_count) else {
        glog!(
            "{} (cs_reg_count {}, unpreserved {})",
            INVALID_OSAL_ANSWER,
            gpu.cs_reg_count,
            gpu.unpreserved_cs_reg_count
        );
        return Err(-EINVAL);
    };
    if heap.ctx_gpu == 0 || heap.first_chunk_gpu == 0 || heap.chunk_size <= 64 {
        glog!(
            "{} (heap ctx {:#x}, chunk {:#x} of {})",
            INVALID_OSAL_ANSWER,
            heap.ctx_gpu,
            heap.first_chunk_gpu,
            heap.chunk_size
        );
        return Err(-EINVAL);
    }
    /* the model, as Mesa's `pan_get_model` (pan_device.c): its tile
     * buffer sizes every frame's tile */
    let Some(model) = super::model::model(gpu.gpu_id, gpu.core_features) else {
        glog!("{} (gpu_id {:#010x}, core_features {:#x})", NOT_BUILT_GPU_MODEL, gpu.gpu_id, gpu.core_features);
        return Err(-ENODEV);
    };
    g.model = Some(model);
    g.user_regs = user_regs;
    /* the thread counts, optional: Mesa's `dev->thread_tls_alloc` and
     * `dev->core_id_range` (pan_props.c), read only to size the storage
     * of a program that uses thread-local storage */
    g.threads = query_threads();
    glog!(
        "mali: gpu_id {:#010x} ({}, core_features {:#x}), tiler_features {:#x}, {} user registers; tiler heap ctx {:#x}, first chunk {:#x}, chunk {:#x}",
        gpu.gpu_id,
        model.name,
        gpu.core_features,
        gpu.tiler_features,
        user_regs,
        heap.ctx_gpu,
        heap.first_chunk_gpu,
        heap.chunk_size
    );
    alloc(CONTEXT_BYTES, OSAL_MEM_DATA, &mut g.context)?;
    alloc(frame::GEOMETRY_BUFFER_BYTES as usize, OSAL_MEM_DATA, &mut g.geometry)?;
    alloc(8 * INIT_WORDS, OSAL_MEM_DATA, &mut g.init)?;
    for s in 0..SLOTS {
        for (r, &(_, size, flags)) in REGIONS.iter().enumerate() {
            alloc(size, flags, &mut g.slots[s].mem[r])?;
        }
    }
    alloc(QUERY_BYTES, OSAL_MEM_DATA, &mut g.queries)?;
    /* the per-context objects, once */
    // SAFETY: just allocated; nothing has been submitted.
    let mut ctx_arena = Arena::new("context", g.context.gpu, unsafe { bytes_of(&g.context) }).map_err(|e| {
        glog!("{}", e);
        -EINVAL
    })?;
    let ctx = V10::build_context(
        &mut ctx_arena,
        Heap { gpu: heap.first_chunk_gpu, chunk_size: heap.chunk_size, size: 0 },
        g.geometry.gpu,
        V10::tiler_max_levels(gpu.tiler_features),
        model.tile_budget(),
    )
    .map_err(frame_error)?;
    note_high_water(&mut g.high_water[5], "context", ctx_arena.high_water(), ctx_arena.capacity());
    g.ctx = Some(ctx);
    /* the queue-init stream: HEAP_SET of the OSAL's heap context */
    // SAFETY: as above.
    let mut init = Stream::new(unsafe { words_of(&g.init) }, user_regs);
    V10::queue_init(&mut init, heap.ctx_gpu).map_err(frame_error)?;
    let n = init.words().len();
    // SAFETY: both buffers are this backend's, written above.
    unsafe {
        osal::cache_flush(g.context.cpu, g.context.size);
        osal::cache_flush(g.init.cpu, 8 * n);
    }
    let fence = submit(g.init.gpu, n)?;
    g.kicks = kick_order::next(g.kicks);
    let kick = g.kicks;
    wait(g, kick, fence).map_err(|(rc, _)| rc)?;
    g.clear_program = build_clear_program(CLEAR_FS);
    g.mip_program = mipmap::build_program();
    /* GLSL ES 3.00, which a report-es2 build refuses; such a build never
     * has several draw buffers */
    #[cfg(not(feature = "report-es2"))]
    for (p, fs) in g.clear_programs_mrt.iter_mut().zip(CLEAR_FS_MRT) {
        *p = build_clear_program(fs);
    }
    g.preload = build_preload_program("colour", crate::shaderc::online::mali::preload::colour);
    for (k, (z, s, what)) in
        [(true, false, "depth"), (false, true, "stencil"), (true, true, "depth/stencil")].into_iter().enumerate()
    {
        g.zs_preload[k] =
            build_preload_program(what, |out, sc| crate::shaderc::online::mali::preload::zs(out, sc, z, s));
    }
    for (k, (z, s, what)) in [
        (true, false, "per-sample depth"),
        (false, true, "per-sample stencil"),
        (true, true, "per-sample depth/stencil"),
    ]
    .into_iter()
    .enumerate()
    {
        g.zs_sample_preload[k] =
            build_preload_program(what, |out, sc| crate::shaderc::online::mali::preload::zs_samples(out, sc, z, s));
    }
    g.sample_preload =
        build_preload_program("per-sample colour", crate::shaderc::online::mali::preload::colour_samples);
    for (mask, p) in g.target_preload.iter_mut().enumerate().skip(1) {
        *p = build_preload_program("several-target colour", |out, sc| {
            crate::shaderc::online::mali::preload::colour_targets(out, sc, mask as u8)
        });
    }
    note_table_marks(g);
    Ok(())
}

/// Give every buffer back (nothing may be in flight).
fn release(g: &mut MaliState) {
    for s in &mut g.slots {
        for m in
            s.mem.iter_mut().chain(&mut s.data_chunks).chain(&mut s.vary_chunks).chain(core::iter::once(&mut s.tls))
        {
            osal::gpu_free(m);
        }
        s.in_flight = None;
    }
    for m in [&mut g.context, &mut g.geometry, &mut g.init, &mut g.queries] {
        osal::gpu_free(m);
    }
    for z in &mut g.zsbufs {
        osal::gpu_free(&mut z.mem);
        *z = NO_ZSBUF;
    }
    g.samples.clear(free_sample_mem);
    if g.zs_high_water > 0 {
        glog!("mali: depth/stencil buffers: high-water {} of {}", g.zs_high_water, ds_retention::DS_SLOTS);
    }
    glog!("mali: draws that sampled a copy of an imported image's rows: {}", g.row_copies);
    (g.row_copies, g.row_copies_noted) = (0, 0);
    g.planes = [NO_PLANE; PLANES];
    (g.held, g.hold, g.mip_kick) = (None, false, 0);
    mipmap::reset();
    for p in [&mut g.clear_program, &mut g.mip_program].into_iter().chain(&mut g.clear_programs_mrt) {
        if p.built {
            crate::shaderc::release_shader(&p.vs);
            crate::shaderc::release_shader(&p.fs);
        }
        *p = NO_CLEAR_PROGRAM;
    }
    g.open = None;
    g.ctx = None;
    if let Some(j) = g.jm.take() {
        jm_path::leave(&j);
    }
    g.next = 0;
    g.model = None;
    g.threads = None;
}

/* ---- the clear program --------------------------------------------------- */

/// The clear quad's vertex shader: the position passes through (the quad's
/// vertices are in clip space, at the clear depth, [`clear_quad_vertices`]).
/// The V3D's and the GC7000's clear shader (src/v3d/backend.rs `CLEAR_VS`,
/// tools/shaders/internal/clear.vert), in GLSL ES 1.00.
pub const CLEAR_VS: &[u8] = b"attribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n\0";
/// The clear quad's fragment shader: the clear colour, from its one uniform.
pub const CLEAR_FS: &[u8] =
    b"precision mediump float;\nuniform vec4 u_color;\nvoid main() { gl_FragColor = u_color; }\n\0";
/// The clear quad's fragment shaders of a frame of 2, 3 and 4 render-target
/// slots: the clear colour into every output, as Mesa's clear shader
/// (`st_nir_make_clearcolor_shader`, st_nir_builtins.c:138-159, an fp32
/// uniform into FRAG_RESULT_COLOR) after panfrost's `nir_lower_fragcolor`
/// of `nr_cbufs` (pan_shader.c:320, 559) writes one output a slot. Highp,
/// as Mesa's colour is fp32. The targets the clear leaves alone have their
/// blends off ([`clear_quad_draw`]'s masks).
pub const CLEAR_FS_MRT: [&[u8]; DRAW_TARGETS - 1] = [
    b"#version 300 es\nprecision highp float;\nuniform vec4 u_color;\n\
      layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
      void main() { o0 = u_color; o1 = u_color; }\n\0",
    b"#version 300 es\nprecision highp float;\nuniform vec4 u_color;\n\
      layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
      layout(location = 2) out vec4 o2;\n\
      void main() { o0 = u_color; o1 = u_color; o2 = u_color; }\n\0",
    b"#version 300 es\nprecision highp float;\nuniform vec4 u_color;\n\
      layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
      layout(location = 2) out vec4 o2;\nlayout(location = 3) out vec4 o3;\n\
      void main() { o0 = u_color; o1 = u_color; o2 = u_color; o3 = u_color; }\n\0",
];

/// The text of a compiler log (NUL-terminated in `log`).
fn log_text(log: &[core::ffi::c_char]) -> &str {
    // SAFETY: c_char and u8 have the same size and alignment.
    let bytes = unsafe { core::slice::from_raw_parts(log.as_ptr().cast::<u8>(), log.len()) };
    let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..n]).unwrap_or("(the log is not UTF-8)")
}

/// Compile and link a clear program of fragment shader `fs` through the
/// shader back end, as the GL core does an application's, and say once
/// what happened.
fn build_clear_program(fs: &[u8]) -> ClearProgram {
    let mut log = [0 as core::ffi::c_char; 256];
    /* the quad hands the colour as the fragment stage's four uniform
     * dwords, so the program must read `u_color` from dwords 0..3 */
    let colour_at_zero = |fs: &ShcShader| {
        let at_zero =
            fs.uniform_table().iter().enumerate().any(|(k, u)| {
                crate::shaderc::uniform_row_name(fs, k) == b"u_color" && u.dword_off == 0 && u.dwords == 4
            });
        if at_zero {
            Ok(())
        } else {
            Err("u_color is not the fragment stage's dwords 0..3")
        }
    };
    match compile_quad_program(CLEAR_VS, fs, colour_at_zero, &mut log) {
        Ok(p) => {
            glog!("mali: clear program built: {} + {} bytes of code", 4 * p.vs.usc_dw, 4 * p.fs.usc_dw);
            p
        }
        Err(what) => {
            glog!("mali: clear program did not build: {}: {}", what, log_text(&log));
            NO_CLEAR_PROGRAM
        }
    }
}

/// Compile and link the program of an internal quad: `vs_source`, whose one
/// attribute is the quad's position, and `fs_source`; `fs_check` says
/// whether the linked fragment record is what the quad's draw hands it
/// (its uniforms).
fn compile_quad_program(
    vs_source: &[u8],
    fs_source: &[u8],
    fs_check: impl Fn(&ShcShader) -> Result<(), &'static str>,
    log: &mut [core::ffi::c_char; 256],
) -> Result<ClearProgram, &'static str> {
    use core::ffi::c_char;
    let be = crate::shaderc::backend().ok_or("no shader back end")?;
    let (compile, link) = match (be.compile, be.link) {
        (Some(c), Some(l)) => (c, l),
        _ => return Err("the shader back end cannot compile and link"),
    };
    let (mut vs, mut fs) = (ShcShader::ZERO, ShcShader::ZERO);
    // SAFETY: NUL-terminated sources, live out-parameters, a log of the size
    // given.
    let rc =
        unsafe { compile(SHC_STAGE_VERTEX, vs_source.as_ptr() as *const c_char, &mut vs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err("the vertex shader did not compile");
    }
    // SAFETY: as above.
    let rc = unsafe {
        compile(SHC_STAGE_FRAGMENT, fs_source.as_ptr() as *const c_char, &mut fs, log.as_mut_ptr(), log.len())
    };
    if rc != 0 {
        crate::shaderc::release_shader(&vs);
        return Err("the fragment shader did not compile");
    }
    /* a vertex shader whose compile left its attribute layout to the link
     * (`layout_at_link`: every arch-7 vertex shader, mod.rs
     * `arch7_record`) is made at the link's locations, as the GL core's
     * link makes an application's (gl/program.rs `link_attrib_layout`):
     * the active attributes in declaration order from location 0 */
    if vs.layout_at_link != 0 {
        let Some(relink) = be.compile_vs_linked else {
            crate::shaderc::release_shader(&vs);
            crate::shaderc::release_shader(&fs);
            return Err("the shader back end cannot lay out the vertex shader's attributes");
        };
        let mut map = crate::shaderc::ShcAttribMap::ZERO;
        let mut next = 0u8;
        for (d, s) in map.b.iter_mut().zip(crate::shaderc::declared(&vs)) {
            *d = *s;
            d.location = crate::shaderc::SHC_ATTRIB_NO_LOCATION;
            if s.active != 0 {
                d.location = next;
                next = next.saturating_add(s.columns.max(1));
            }
            map.count += 1;
        }
        let mut out = ShcShader::ZERO;
        // SAFETY: the NUL-terminated source; `map`, `fs` and `out` live
        // across the call; a log of the size given.
        let rc =
            unsafe { relink(vs_source.as_ptr() as *const c_char, &map, &fs, &mut out, log.as_mut_ptr(), log.len()) };
        crate::shaderc::release_shader(&vs);
        if rc != 0 {
            crate::shaderc::release_shader(&fs);
            return Err("the vertex shader did not compile at its attribute locations");
        }
        vs = out;
    }
    // SAFETY: two compiled shaders.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        log[0] = 0; /* what fails below is ours, not the compiler's */
    }
    let give_back = |vs: &ShcShader, fs: &ShcShader| {
        crate::shaderc::release_shader(vs);
        crate::shaderc::release_shader(fs);
    };
    if rc != 0 {
        give_back(&vs, &fs);
        return Err("the program did not link");
    }
    if let Err(why) = fs_check(&fs) {
        give_back(&vs, &fs);
        return Err(why);
    }
    /* an arch-7 program's attribute records are its own */
    let arch7 = MaliShader::of(&fs).and_then(|r| r.arch7).map(|p| (p.attribute_count(), p.attribute_location(0)));
    let location = match (arch7, MaliShader::of(&vs).map(|r| r.attributes)) {
        (Some((1, Some(loc))), _) => loc,
        (None, Some(&[(loc, 0)])) => loc,
        _ => {
            give_back(&vs, &fs);
            return Err("the vertex shader does not read one attribute as its record 0");
        }
    };
    Ok(ClearProgram { built: true, vs, fs, location })
}

/// The quad's six vertices (two triangles over the whole clip-space square),
/// every one at the clear depth: z = 2 * depth - 1 with the depth range
/// (0, 1), as st/mesa passes `ctx->Depth.Clear * 2.0f - 1.0f`
/// (st_cb_clear.c:309).
pub fn clear_quad_vertices(depth: f32) -> [[f32; 4]; 6] {
    let z = depth * 2.0 - 1.0;
    [
        [-1.0, -1.0, z, 1.0],
        [1.0, -1.0, z, 1.0],
        [1.0, 1.0, z, 1.0],
        [-1.0, -1.0, z, 1.0],
        [1.0, 1.0, z, 1.0],
        [-1.0, 1.0, z, 1.0],
    ]
}

/// Which buffers one clear quad writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadBuffers {
    pub colour: bool,
    pub depth: bool,
    pub stencil: bool,
}

/// A clear as a draw of the clear program, with the state of st/mesa's
/// `clear_with_quad` (st_cb_clear.c:194-309): the colour write mask the
/// clear's (or none when the quad does not clear colour); depth ALWAYS with
/// the write on when it clears depth; stencil ALWAYS, REPLACE on fail,
/// depth fail and pass, value mask 0xff, the clear's write mask and value,
/// on both faces; the viewport the whole target, depth range (0, 1), no
/// blend, no cull, no polygon offset. The quad covers the target and keeps
/// the clear's scissor (Mesa's covers the scissor rectangle, :300-308; the
/// pixels are the same), when the clear has one (`clear_quad`).
///
/// Only the target and the clear's values are taken from `d`; everything
/// else starts from zero, because `d` may be an application's draw. The
/// returned draw points at `p`, `vertices` and `colour`.
fn clear_quad_draw(
    d: &GlesDraw,
    b: QuadBuffers,
    p: &ClearProgram,
    vertices: &[[f32; 4]; 6],
    colour: &[f32; 4],
) -> GlesDraw {
    let mut q = GlesDraw::ZERO;
    (q.target_gpu, q.target_w, q.target_h, q.target_format) = (d.target_gpu, d.target_w, d.target_h, d.target_format);
    (q.target_alpha_bits, q.samples, q.num_targets, q.flip_y) =
        (d.target_alpha_bits, d.samples, d.num_targets, d.flip_y);
    q.targets = d.targets;
    (q.ds_id, q.depth_id, q.depth_gen, q.stencil_id, q.stencil_gen) =
        (d.ds_id, d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen);
    (q.ds_w, q.ds_h) = (d.ds_w, d.ds_h);
    q.prim = backend::GLES_PRIM_TRIANGLES;
    q.index_count = 6;
    /* one instance: the arch-10 draw reads 0 as 1, jm's draws nothing */
    q.instance_count = 1;
    (q.vs, q.fs) = (&p.vs, &p.fs);
    q.attribs[0] = GlesAttrib {
        vi_reg: p.location,
        components: 4,
        format: GLES_ATTRIBF_FLOAT32,
        stride: 16,
        cpu: vertices.as_ptr() as *const c_void,
        cpu_bytes: core::mem::size_of_val(vertices) as u32,
        ..GlesAttrib::ZERO
    };
    q.num_attribs = 1;
    q.fs_uniform_cpu = colour.as_ptr() as *const c_void;
    q.fs_uniform_dwords = 4;
    q.viewport = [0, 0, d.target_w as i32, d.target_h as i32];
    q.depth_range = [0.0, 1.0];
    q.line_width = 1.0;
    q.cull = backend::GLES_CULL_NONE;
    q.color_write = b.colour;
    q.color_mask = if b.colour { colour_clear_mask(d) } else { 0 };
    q.target_alpha_bits_rt = d.target_alpha_bits_rt;
    /* in a frame of several targets, the clear's mask on the draw buffers
     * it names (`clear_target_mask`, 0 = all) and 0 on the others
     * (st_cb_clear.c:224-240: `rt[i].colormask` of the cleared buffers
     * alone, independent blend); [`add_gl_draw`] turns them into the
     * frame's targets */
    if b.colour && d.num_targets > 1 {
        let n = usize::from(d.num_targets).min(DRAW_TARGETS);
        q.per_target_mask = true;
        for k in 0..n {
            let named = d.clear_target_mask == 0 || d.clear_target_mask >> k & 1 != 0;
            let stored = k == 0 || d.targets[k].gpu != 0;
            q.target_color_mask[k] = if named && stored { colour_clear_mask(d) } else { 0 };
        }
    }
    q.depth_test = b.depth;
    q.depth_write = b.depth;
    q.depth_func = backend::GLES_CMP_ALWAYS;
    q.stencil = b.stencil;
    if b.stencil {
        use backend::{GLES_CMP_ALWAYS, GLES_SOP_REPLACE};
        (q.stencil_func, q.stencil_back_func) = (GLES_CMP_ALWAYS, GLES_CMP_ALWAYS);
        (q.stencil_sfail, q.stencil_dpfail, q.stencil_dppass) = (GLES_SOP_REPLACE, GLES_SOP_REPLACE, GLES_SOP_REPLACE);
        (q.stencil_back_sfail, q.stencil_back_dpfail, q.stencil_back_dppass) =
            (GLES_SOP_REPLACE, GLES_SOP_REPLACE, GLES_SOP_REPLACE);
        (q.stencil_ref, q.stencil_back_ref) = (d.clear_stencil, d.clear_stencil);
        (q.stencil_cmp_mask, q.stencil_back_cmp_mask) = (0xff, 0xff);
        /* the glClear's own mask (`clear_stencil_write_mask`, 0 = not
         * given), on both faces (st_cb_clear.c:261-268) */
        let mask = if d.clear_stencil_write_mask != 0 { d.clear_stencil_write_mask } else { d.stencil_write_mask };
        (q.stencil_write_mask, q.stencil_back_write_mask) = (mask, mask);
    }
    if d.clear_quad {
        (q.scissor, q.scissor_rect) = (d.scissor, d.scissor_rect);
    }
    q
}

/// The channels the colour clear writes (`clear_color_mask`, 0 = all).
fn colour_clear_mask(d: &GlesDraw) -> u8 {
    if d.clear_color_mask == 0 {
        0xf
    } else {
        d.clear_color_mask & 0xf
    }
}

/* ---- the draw's state ---------------------------------------------------- */

/// The GL state this backend does not build, refused by name before any
/// memory is touched. A draw with no target is `Invalid`; the rest is
/// `NotBuilt`. A window (top-down) target is drawn by the frame builder
/// with the flipped viewport ([`frame::DrawCall::flip_y`]).
fn check(d: &GlesDraw) -> Result<(), FrameError> {
    let not_built = |why| Err(FrameError::NotBuilt(why));
    if d.target_gpu == 0 && !depth_only(d) {
        return Err(FrameError::Invalid(INVALID_NO_TARGET));
    }
    /* a depth-only draw has no colour target to check */
    if !depth_only(d) {
        /* glDrawBuffers({GL_NONE, ATT1}) and ({ATT0, GL_NONE, ATT2}): the
         * leading GL_NONE draw buffers and those between targets are empty
         * render-target slots of the frame (`frame::OpenFrame::empty_slots`,
         * [`TargetKey::empty`]), each target at its draw buffer's slot */
        if usize::from(d.targets[0].out_shift) + usize::from(d.num_targets.max(1)) > DRAW_TARGETS {
            return Err(FrameError::Invalid(INVALID_TARGET_COUNT));
        }
        target_format(d)?;
        if d.num_targets > 1 {
            check_targets(d)?;
        }
    }
    let touches_zs = d.index_count != 0 || d.do_clear_depth || d.do_clear_stencil;
    if touches_zs && (d.depth_id != 0 || d.stencil_id != 0) && (d.ds_w < d.target_w || d.ds_h < d.target_h) {
        return not_built(NOT_BUILT_ZS_SIZE);
    }
    if d.index_count == 0 {
        return Ok(());
    }
    topology(d.prim)?;
    if d.occlusion_query >= backend::GLES_QUERY_HANDLES {
        return Err(FrameError::Invalid(INVALID_QUERY_HANDLE));
    }
    cull(d.cull)?;
    Ok(())
}

/// A draw into a framebuffer with no colour attachment
/// ([`DRAWS_WITHOUT_COLOUR`]): no colour surface (`target_gpu` 0), and a
/// depth or stencil object, whose size is the draw's (`target_w`,
/// `target_h`).
fn depth_only(d: &GlesDraw) -> bool {
    d.target_gpu == 0 && (d.depth_id != 0 || d.stencil_id != 0)
}

/// What a draw of several colour targets must be ([`check`]): targets 1..
/// that store somewhere (a GL_NONE draw buffer between them is an empty
/// slot, [`TargetKey::empty`]) each of target 0's size and of a format the frame renders,
/// each with rows the GPU writes ([`NOT_BUILT_TARGETS_PITCH`]), and a colour
/// clear one whole clear of the draw buffers it names (one after a draw is
/// refused by [`record_in`]). A 4x draw keeps every target's samples
/// ([`open_frame`]).
fn check_targets(d: &GlesDraw) -> Result<(), FrameError> {
    let not_built = |why| Err(FrameError::NotBuilt(why));
    let n = usize::from(d.num_targets);
    if n > DRAW_TARGETS {
        return Err(FrameError::Invalid(INVALID_TARGET_COUNT));
    }
    /* a GL_NONE draw buffer between targets (`gpu` 0) is an empty slot
     * ([`TargetKey::empty`]): it has no surface to check */
    for t in d.targets[1..n].iter().filter(|t| t.gpu != 0) {
        if (t.w, t.h) != (d.target_w, d.target_h) {
            return not_built(NOT_BUILT_TARGET_SIZES);
        }
        surface_format(t.format)?;
    }
    for (k, t) in d.targets[..n].iter().enumerate().filter(|(_, t)| t.gpu != 0) {
        if !target_row_stride(d, k, surface_format(t.format)?)?.is_multiple_of(TEXTURE_ROW_ALIGN) {
            return not_built(NOT_BUILT_TARGETS_PITCH);
        }
    }
    /* glClearBuffer(GL_COLOR, n) names some draw buffers (bit k, target
     * k): a start value of those alone ([`start_clear`]), or a quad into
     * them ([`record_in`] decides). A report-es2 build has no clear
     * program of several outputs ([`MaliState::clear_programs_mrt`]) */
    if cfg!(feature = "report-es2") && d.do_clear && (d.clear_quad || colour_clear_mask(d) != 0xf) {
        return not_built(NOT_BUILT_TARGETS_CLEAR);
    }
    Ok(())
}

/// The row stride in bytes of colour target `k`'s storage: the pitch the
/// draw gives for it (`GlesDraw::target_pitch`, `target_pitches`; 0: the
/// pair-padded pitch of its width), whoever laid it out.
fn target_row_stride(d: &GlesDraw, k: usize, format: frame::TargetFormat) -> Result<u32, FrameError> {
    let pitch = match (k, d.target_pitches[k]) {
        (0, _) => backend::draw_pitch(d),
        (_, 0) => d.targets[k].w.wrapping_add(1) & !1,
        (_, pitch) => pitch,
    };
    pitch.checked_mul(format.bytes()).ok_or(FrameError::Invalid(INVALID_ROW_STRIDE))
}

/// The GL core's colour surface format (`GLES_SURF_*`) as the frame's
/// target format; the others are refused by name.
fn target_format(d: &GlesDraw) -> Result<frame::TargetFormat, FrameError> {
    surface_format(d.target_format)
}

fn surface_format(format: u8) -> Result<frame::TargetFormat, FrameError> {
    use frame::TargetFormat as F;
    match format {
        backend::GLES_SURF_RGBA8888 => Ok(F::Rgba8888),
        backend::GLES_SURF_XRGB8888 => Ok(F::Xrgb8888),
        backend::GLES_SURF_RGB565 => Ok(F::Rgb565),
        backend::GLES_SURF_SRGB8_A8 => Ok(F::Srgb8A8),
        backend::GLES_SURF_RGBA16F => Ok(F::Rgba16f),
        backend::GLES_SURF_RGBA32I => Ok(F::Rgba32i),
        backend::GLES_SURF_RGBA32UI => Ok(F::Rgba32ui),
        backend::GLES_SURF_RGB10_A2 => Ok(F::Rgb10A2),
        backend::GLES_SURF_R16F => Ok(F::Raw(frame::RawFormat { channels: 1, bits: 16, ty: frame::RawType::Float })),
        _ => match backend::gles_surf_int_layout(format) {
            Some(l) => Ok(F::Raw(frame::RawFormat {
                channels: l.channels,
                bits: l.bits,
                ty: if l.signed { frame::RawType::Int } else { frame::RawType::Uint },
            })),
            None => Err(FrameError::NotBuilt(NOT_BUILT_TARGET_FORMAT)),
        },
    }
}

/// The GL core's blend state (`shc_blend_factor` / `shc_blend_func` codes:
/// a base factor and the invert bit, gallium's own pair) as the frame's.
fn blending(d: &GlesDraw) -> Result<blend::Blending, FrameError> {
    use crate::shaderc as s;
    use blend::{Base, Channel, Factor, Func};
    let factor = |code: u8| {
        let code = u32::from(code);
        let base = match code & !s::SHC_BF_INVERT {
            s::SHC_BF_ONE => Base::One,
            s::SHC_BF_SRC_COLOR => Base::SrcColor,
            s::SHC_BF_SRC_ALPHA => Base::SrcAlpha,
            s::SHC_BF_DST_ALPHA => Base::DstAlpha,
            s::SHC_BF_DST_COLOR => Base::DstColor,
            s::SHC_BF_SRC_ALPHA_SATURATE => Base::SrcAlphaSaturate,
            s::SHC_BF_CONST_COLOR => Base::ConstColor,
            s::SHC_BF_CONST_ALPHA => Base::ConstAlpha,
            _ => return Err(FrameError::Invalid(INVALID_BLEND_CODE)),
        };
        Ok(Factor { base, invert: code & s::SHC_BF_INVERT != 0 })
    };
    let func = |code: u8| match u32::from(code) {
        s::SHC_BLEND_ADD => Ok(Func::Add),
        s::SHC_BLEND_SUBTRACT => Ok(Func::Subtract),
        s::SHC_BLEND_REVERSE_SUBTRACT => Ok(Func::ReverseSubtract),
        s::SHC_BLEND_MIN => Ok(Func::Min),
        s::SHC_BLEND_MAX => Ok(Func::Max),
        _ => Err(FrameError::Invalid(INVALID_BLEND_CODE)),
    };
    let b = blend::Blending {
        rgb: Channel { func: func(d.blend_eq_rgb)?, src: factor(d.blend_src_rgb)?, dst: factor(d.blend_dst_rgb)? },
        alpha: Channel {
            func: func(d.blend_eq_alpha)?,
            src: factor(d.blend_src_alpha)?,
            dst: factor(d.blend_dst_alpha)?,
        },
    };
    /* a surface without alpha (the default RGB565 or XRGB8888 one, a
     * single target): st/mesa's `fix_xrgb_alpha` */
    let no_alpha =
        matches!(surface_format(d.target_format), Ok(frame::TargetFormat::Rgb565 | frame::TargetFormat::Xrgb8888));
    Ok(if no_alpha && d.num_targets <= 1 { blend::without_dst_alpha(&b) } else { b })
}

/// The GL core's cull winding (`GLES_CULL_*`) as the frame's.
fn cull(c: backend::GlesCull) -> Result<frame::Cull, FrameError> {
    match c {
        backend::GLES_CULL_NONE => Ok(frame::Cull::None),
        backend::GLES_CULL_CW => Ok(frame::Cull::Cw),
        backend::GLES_CULL_CCW => Ok(frame::Cull::Ccw),
        _ => Err(FrameError::Invalid(INVALID_CULL)),
    }
}

/// The GL core's primitive code (`GLES_PRIM_*`) as the frame's topology.
fn topology(prim: backend::GlesPrim) -> Result<frame::Topology, FrameError> {
    use frame::Topology as T;
    Ok(match prim {
        backend::GLES_PRIM_TRIANGLES => T::Triangles,
        backend::GLES_PRIM_TRI_STRIP => T::TriangleStrip,
        backend::GLES_PRIM_TRI_FAN => T::TriangleFan,
        backend::GLES_PRIM_LINES => T::Lines,
        backend::GLES_PRIM_LINE_STRIP => T::LineStrip,
        backend::GLES_PRIM_LINE_LOOP => T::LineLoop,
        backend::GLES_PRIM_POINTS => T::Points,
        _ => return Err(FrameError::Invalid(INVALID_PRIMITIVE)),
    })
}

/// `pan_pipe_to_stencil_op` (Mesa 26.2.1 pan_cmdstream.c:4167-4190) from
/// the GL core's codes (`GLES_SOP_*`, the gallium order).
fn stencil_op(op: backend::GlesStencilOp) -> StencilOp {
    match op {
        backend::GLES_SOP_ZERO => StencilOp::ZERO,
        backend::GLES_SOP_REPLACE => StencilOp::REPLACE,
        backend::GLES_SOP_INCR_SAT => StencilOp::INCR_SAT,
        backend::GLES_SOP_DECR_SAT => StencilOp::DECR_SAT,
        backend::GLES_SOP_INVERT => StencilOp::INVERT,
        backend::GLES_SOP_INCR_WRAP => StencilOp::INCR_WRAP,
        backend::GLES_SOP_DECR_WRAP => StencilOp::DECR_WRAP,
        _ => StencilOp::KEEP,
    }
}

/// The depth and stencil state of a GL draw as Mesa builds it from st/mesa's
/// ZSA (`panfrost_create_depth_stencil_state`, Mesa 26.2.1
/// pan_cmdstream.c:4222-4296): the depth function ALWAYS and no write
/// without the test (ES 2.0 4.1.6), a disabled face all zero, and the
/// reference values as `panfrost_emit_depth_stencil` writes them (:879-882),
/// which st/mesa sets to 0 while the test is off and the write mask to 0 for
/// the depth function EQUAL.
/// GL's compare codes (`GLES_CMP_*`, NEVER .. ALWAYS) are the Mali's `Func`
/// values. The back face is GL's back state: st/mesa enables `stencil[1]`
/// only when the two differ, and Mesa then copies the front, which is the
/// same value.
fn depth_stencil_state(d: &GlesDraw) -> DepthStencilState {
    let face = |func, sfail, dpfail, dppass, vmask, wmask, reference| StencilFace {
        func: Func(func),
        fail: stencil_op(sfail),
        depth_fail: stencil_op(dpfail),
        depth_pass: stencil_op(dppass),
        value_mask: vmask,
        write_mask: wmask,
        reference,
    };
    let faces = if d.stencil {
        [
            face(
                d.stencil_func,
                d.stencil_sfail,
                d.stencil_dpfail,
                d.stencil_dppass,
                d.stencil_cmp_mask,
                d.stencil_write_mask,
                d.stencil_ref,
            ),
            face(
                d.stencil_back_func,
                d.stencil_back_sfail,
                d.stencil_back_dpfail,
                d.stencil_back_dppass,
                d.stencil_back_cmp_mask,
                d.stencil_back_write_mask,
                d.stencil_back_ref,
            ),
        ]
    } else {
        // st/mesa memsets the pipe_stencil_ref and fills it only with the
        // test on (st_atom_depth.c:83-84,108,119,125), so a disabled test
        // reaches the descriptor with reference 0, front and back.
        [StencilFace::off(0), StencilFace::off(0)]
    };
    DepthStencilState {
        depth_func: if d.depth_test { Func(d.depth_func) } else { Func::ALWAYS },
        // st/mesa leaves the write mask 0 for the function EQUAL
        // (st_atom_depth.c:88-90).
        depth_write: d.depth_test && d.depth_write && d.depth_func != backend::GLES_CMP_EQUAL,
        stencil_test: d.stencil,
        faces,
    }
}

/// Which planes a draw of this state writes: the depth with the test and
/// writes on, the stencil with the test on and a write mask on either face
/// (as `ds_retention::draw_writes`).
fn writes(zs: &DepthStencilState) -> [bool; 2] {
    [zs.depth_write, zs.stencil_test && zs.faces.iter().any(|f| f.write_mask != 0)]
}

/// The two stages' metas of a GL draw, from its shader records.
fn stage_metas(d: &GlesDraw) -> Result<(StageMeta, StageMeta), FrameError> {
    // SAFETY: the GL core's contract: null or the program's live records.
    let (vs, fs) = unsafe { (d.vs.as_ref(), d.fs.as_ref()) };
    let (Some(vs), Some(fs)) = (vs.and_then(MaliShader::of), fs.and_then(MaliShader::of)) else {
        return Err(FrameError::NotBuilt(NO_MALI_PROGRAM));
    };

    Ok((StageMeta::of(vs)?, StageMeta::of(fs)?))
}

/// CPU-side copies of the open frame's code and descriptor arenas
/// ([`Arena::with_copy`]). The open frame's program table
/// (`frame::upload_program_cached`) compares each draw's program with the
/// ones the frame uploaded, binary and descriptors byte for byte; read from
/// the slot's memory that is uncached loads on the boards, about 230 KB a
/// frame for the Slint rich UI of issue #25325 (host replay: 202 draws, 400
/// table hits a frame). The copies hold the open frame's bytes only: every
/// frame's arenas start at top 0 (`open_frame`) and every write to them goes
/// through its `Arena`, which writes the copy too, so below the top a copy
/// is what the slot's memory holds. One pair serves every slot, as only the
/// open frame's arenas are ever resumed. The arch-7 path's table
/// (`JmProgramCache`, `backend_jm.rs` `jm_arenas`) reads the same code copy:
/// a build drives one GPU, and it has no descriptors to compare. Both paths
/// compose a draw's descriptors in `stage` ([`Arena::with_stage`]).
struct ArenaCopies {
    code: [u8; CODE_BYTES],
    spds: [u8; SPD_BYTES],
    stage: StageRoom,
}

/// The stage's bytes from a cache line on: a packed descriptor then lies as
/// it will in the arena, and its copies are whole words.
#[repr(align(64))]
struct StageRoom([u8; STAGE_BYTES]);

/// The stage of the descriptor arena: the descriptors of a draw of a few
/// textures are at most 2 to 3 KiB (arch 7's), and a draw of more goes out
/// in pieces. A quarter of the L1 data cache of a Cortex-A53.
const STAGE_BYTES: usize = 8 * 1024;

static ARENA_COPIES: Global<ArenaCopies> = Global::zeroed();

/// The arenas of one slot, each at its buffer's GPU VA; the data pool
/// over the slot's data buffer and the chunks grown after it.
struct Arenas<'m> {
    desc: Arena<'m>,
    data: Pool<'m>,
    code: Arena<'m>,
    spds: Arena<'m>,
}

/// Where the arenas of a slot stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tops {
    desc: usize,
    data: PoolTop,
    code: usize,
    spds: usize,
}

/// Where arenas that are kept stand ([`Arenas::mark`]).
#[derive(Clone, Copy)]
struct ArenaMarks {
    desc: usize,
    data: PoolMark,
    code: usize,
    spds: usize,
}

impl Tops {
    const ZERO: Tops = Tops { desc: 0, data: PoolTop::ZERO, code: 0, spds: 0 };
}

impl Arenas<'_> {
    /// Where they stand, everything composed written out
    /// ([`Arena::commit`]): the blocks below the tops are in the slot's
    /// memory.
    fn tops(&mut self) -> Tops {
        self.desc.commit();
        Tops { desc: self.desc.top(), data: self.data.top(), code: self.code.top(), spds: self.spds.top() }
    }

    /// Where they stand, for [`Arenas::undo`]; what is composed stays where
    /// it is.
    fn mark(&self) -> ArenaMarks {
        ArenaMarks { desc: self.desc.top(), data: self.data.mark(), code: self.code.top(), spds: self.spds.top() }
    }

    /// Give back every block allocated after `at`.
    fn undo(&mut self, at: ArenaMarks) {
        self.desc.rewind(at.desc);
        self.data.undo(at.data);
        self.code.rewind(at.code);
        self.spds.rewind(at.spds);
    }

    fn rewind(&mut self, tops: Tops) {
        self.desc.rewind(tops.desc);
        self.data.rewind(tops.data);
        self.code.rewind(tops.code);
        self.spds.rewind(tops.spds);
    }
}

/// Region `r` of slot `slot` resumed at `top`, with `copy` as the CPU-side
/// copy its reads come from ([`ArenaCopies`]) and without its last `end`
/// bytes.
///
/// # Safety
/// As [`slot_arenas`].
unsafe fn copied_arena<'m>(
    slot: &Slot,
    r: usize,
    top: usize,
    end: usize,
    copy: &'m mut [u8],
) -> Result<Arena<'m>, ArenaError> {
    let m = &slot.mem[r];
    // SAFETY: the caller's contract.
    let mem = unsafe { bytes_of(m) };
    let n = mem.len().min(copy.len()) - end;
    Arena::resume(REGIONS[r].0, m.gpu, &mut mem[..n], top)?.with_copy(copy)
}

/// The arenas and the stream of slot `slot`, resumed at `tops` and `cs_len`.
///
/// # Safety
/// The slot is the open frame's (or a free one): the GPU does not read it.
unsafe fn slot_arenas<'m>(
    slot: &Slot,
    user_regs: u32,
    tops: Tops,
    cs_len: usize,
) -> Result<(Arenas<'m>, Stream<'m>), FrameError> {
    let mk = |r: usize, top: usize| {
        let m = &slot.mem[r];
        // SAFETY: the caller's contract.
        Arena::resume(REGIONS[r].0, m.gpu, unsafe { bytes_of(m) }, top)
    };
    /* the code and the descriptor arenas keep their CPU-side copies: the
     * program table reads them back on every draw (`ArenaCopies`) */
    // SAFETY: the caller's contract: no other reference to the copies is
    // live while the open frame's arenas are.
    let copies = unsafe { ARENA_COPIES.get() };
    let chunks = core::array::from_fn(|k| {
        let m = if k == 0 { &slot.mem[1] } else { &slot.data_chunks[k - 1] };
        // SAFETY: the caller's contract; a chunk not grown has no memory.
        (!m.cpu.is_null()).then(|| (m.gpu, unsafe { bytes_of(m) }))
    });
    let a = Arenas {
        /* a draw's descriptors and uniform words are composed in cached
         * memory and go out in one copy (`Arenas::tops`, before which
         * nothing of them is in the slot's memory) */
        desc: mk(0, tops.desc)?.with_stage(&mut copies.stage.0),
        data: Pool::resume(REGIONS[1].0, chunks, tops.data)?,
        // SAFETY: the caller's contract.
        code: unsafe { copied_arena(slot, 2, tops.code, 0, &mut copies.code) }?,
        // SAFETY: the caller's contract.
        spds: unsafe { copied_arena(slot, 3, tops.spds, 0, &mut copies.spds) }?,
    };
    // SAFETY: the caller's contract.
    let cs = Stream::resume(unsafe { words_of(&slot.mem[4]) }, cs_len, user_regs)
        .ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    Ok((a, cs))
}

/// Lap the draw's step timer, if the recording is timed: an application's
/// draw is ([`mali_draw`]); the passes of a mipmap chain and the unit tests
/// record through [`record_in`], without one. The steps are draw_steps.rs's.
fn lap(clock: &mut Option<Timer>, step: Step) {
    if let Some(c) = clock {
        c.lap(step);
    }
}

/// The frame builder's draw of a GL draw: its programs and attributes
/// uploaded into `a`. `shaders` are the draw's vertex and fragment
/// programs; `vs_attributes` the vertex shader's (GL location, record)
/// pairs; `occlusion` the counter of the query that counts it;
/// `blend_shader` the address of target 0's blend shader, when its blend
/// needs one; `views` the depth buffers its depth textures read in place
/// ([`depth_views`]).
#[allow(clippy::too_many_arguments)]
fn add_gl_draw(
    open: &mut frame::OpenFrame,
    d: &GlesDraw,
    shaders: (ShaderInput, ShaderInput),
    vs_attributes: &[(u8, u8)],
    ctx: &frame::Context,
    target: &frame::Target,
    has_zs: bool,
    occlusion: Option<u64>,
    blend_shader: Option<u64>,
    views: &DepthViews,
    a: &mut Arenas,
    cs: &mut Stream,
    clock: &mut Option<Timer>,
) -> Result<(), FrameError> {
    let mut attributes = [frame::VertexAttribute {
        buffer: frame::VertexBuffer { gpu: 0, size: 0 },
        offset: 0,
        stride: 0,
        components: 0,
        component: Default::default(),
        instance_divisor: 0,
    }; 16];
    let (vs, fs) = shaders;
    let n = vertex_attributes(d, vs_attributes, &mut a.data, &mut attributes)?;
    /* the data arena's order: the attributes, the indices, the fragment
     * textures, the vertex textures */
    let indices = indices(d, &mut a.data)?;
    lap(clock, Step::BackVertex);
    // SAFETY: the back end's single-threaded contract; the slices end with
    // this draw.
    let [fs_room, vs_room] = unsafe { STAGE_TEXTURES.get() };
    let fs_tex = stage_textures(d, false, views, None, &mut a.data, fs_room)?;
    let vs_tex = stage_textures(d, true, views, None, &mut a.data, vs_room)?;
    lap(clock, Step::BackTextures);
    let programs = (
        frame::Program {
            tls_size: vs.tls_size,
            ..V10::upload_program_cached(open, &mut a.code, &mut a.spds, vs.code, vs.meta)?
        },
        frame::Program {
            tls_size: fs.tls_size,
            ..V10::upload_program_cached(open, &mut a.code, &mut a.spds, fs.code, fs.meta)?
        },
    );
    lap(clock, Step::BackFrame);
    /* a true bool is ~0 in Mesa's upload (cause BW, mali-deqp-boolpix.md) */
    let mut vs_buf = None;
    let mut fs_buf = None;
    // SAFETY: the GL core's contract: null or the program's live records.
    let (vs_table, fs_table) = unsafe { (program::uniform_table(d.vs), program::uniform_table(d.fs)) };
    let vs_words = uniform_words(d.vs_uniform_cpu, d.vs_uniform_dwords);
    let fs_words = uniform_words(d.fs_uniform_cpu, d.fs_uniform_dwords);
    let vs_uniforms = program::mali_uniform_words(vs_table, vs_words, &mut vs_buf);
    let fs_uniforms = program::mali_uniform_words(fs_table, fs_words, &mut fs_buf);
    lap(clock, Step::BackUniforms);
    let draw = frame::DrawCall {
        vs: &programs.0,
        fs: &programs.1,
        primitive: topology(d.prim)?,
        first_vertex: 0,
        vertex_count: d.index_count,
        instance_count: d.instance_count,
        indices,
        attributes: &attributes[..n],
        viewport: frame::Viewport {
            x: d.viewport[0],
            y: d.viewport[1],
            width: d.viewport[2],
            height: d.viewport[3],
            near: d.depth_range[0],
            far: d.depth_range[1],
        },
        scissor: d.scissor.then_some(d.scissor_rect),
        line_width: d.line_width,
        flip_y: d.flip_y,
        blend_color: d.blend_color,
        blend: d.blend.then(|| blending(d)).transpose()?,
        polygon_offset: d.polygon_offset.then_some([d.polygon_offset_factor, d.polygon_offset_units]),
        sample_mask: d.sample_mask,
        vs_uniforms,
        fs_uniforms,
        zs: depth_stencil_state(d),
        /* a frame with no colour surface writes no colour, whatever the
         * mask (the GL core already sends 0); a GL format without alpha
         * in RGBA storage keeps its stored 1 (`TargetFormat::draw_mask`) */
        colour_mask: if d.color_write && !open.no_colour {
            target.format.draw_mask(d.color_mask, d.target_alpha_bits)
        } else {
            0
        },
        front_cw: d.front_cw,
        cull: cull(d.cull)?,
        textures: fs_tex,
        vs_textures: vs_tex,
        occlusion_query: occlusion,
        blend_shader,
        /* the GL core's state is already "on and the target multisampled"
         * (backend.h), st/mesa's condition (st_atom_blend.c:339-347) */
        alpha_to_coverage: d.alpha_to_coverage,
    };
    /* a mask a target (`per_target_mask`: the clear quad of some of a
     * frame's targets, [`clear_quad_draw`]): draw buffer k's
     * (`target_color_mask[k]`) as the frame's target of it, which counts
     * only the draw buffers with memory ([`dense_clear_mask`]), each
     * limited to its target's channels as `colour_mask` is */
    if d.per_target_mask && d.color_write && !open.no_colour {
        let mut masks = [0u8; frame::MAX_COLOUR_TARGETS];
        let n = usize::from(d.num_targets).clamp(1, DRAW_TARGETS);
        let stored = (0..n).filter(|&i| i == 0 || d.targets[i].gpu != 0);
        for (j, i) in stored.enumerate() {
            let format = if j == 0 { target.format } else { surface_format(d.targets[i].format)? };
            masks[j] = format.draw_mask(d.target_color_mask[i], d.target_alpha_bits_rt[i]);
        }
        return V10::add_draw_to_targets(open, &mut a.desc, cs, ctx, target, has_zs, &draw, &masks);
    }
    V10::add_draw(open, &mut a.desc, cs, ctx, target, has_zs, &draw, None)
}

/// The sampler bindings the draw's fragment shader (or, `vertex`, its
/// vertex shader) reads, in descriptor index order: a fragment shader's
/// [`MaliShader::samplers`] (binding `samplers[i]` at index i of its
/// texture and sampler tables), a vertex shader's alike (a record with no
/// list, its one [`MaliShader::sampler`]); empty for a shader that samples
/// nothing.
fn sampler_bindings(d: &GlesDraw, vertex: bool) -> &[u8] {
    /* an arch-7 program keeps both stages' in its fragment shader's
     * record */
    if let Some(p) = arch7_program(d) {
        return p.samplers(vertex).0;
    }
    let sh = if vertex { d.vs } else { d.fs };
    // SAFETY: the draw's records are null or live past the draw
    // (`programs`).
    let Some(r) = unsafe { sh.as_ref() }.and_then(MaliShader::of) else { return &[] };
    if r.samplers.is_empty() {
        r.sampler.as_slice()
    } else {
        r.samplers
    }
}

/// The program compiled for an arch-7 Mali at the draw's link: the one
/// its fragment shader's record holds (`MaliShader::arch7`); None on
/// arch 10, whose records hold their own code.
pub(super) fn arch7_program(d: &GlesDraw) -> Option<&Arch7Program<'_>> {
    // SAFETY: the draw's records are null or live past the draw
    // (`programs`).
    unsafe { d.fs.as_ref() }.and_then(MaliShader::of).and_then(|r| r.arch7)
}

/// The GL core's binding of sampler binding `binding` of the draw's
/// fragment shader (or, `vertex`, its vertex shader; `GlesTextureBind::unit`
/// is the sampler binding, the stage's own binds `textures` or
/// `vs_textures`): None when the GL core handed no texture for it (no
/// texture object's storage on the unit: GL's texture with no texels, the
/// backend's to bind).
fn sampled_bind(d: &GlesDraw, vertex: bool, binding: u8) -> Option<&backend::GlesTextureBind> {
    let (binds, n) = if vertex { (&d.vs_textures[..], d.num_vs_textures) } else { (&d.textures[..], d.num_textures) };
    let binds = &binds[..usize::from(n).min(binds.len())];
    binds.iter().find(|t| t.unit == binding)
}

/// The binds both stages read, the vertex stage's first.
fn sampled_binds(d: &GlesDraw) -> impl Iterator<Item = &backend::GlesTextureBind> {
    [true, false]
        .into_iter()
        .flat_map(move |v| sampler_bindings(d, v).iter().filter_map(move |&b| sampled_bind(d, v, b)))
}

/// How the texture unit reads one of the GL core's texel formats
/// (`pan_format.c`, Mesa 26.2.1: on Valhall a block format is the
/// interchange format in the texture descriptor and its compression in the
/// plane's clump format, :162-180, pan_texture.c:191-245).
#[derive(Clone, Copy)]
struct TexelFormat {
    /// The texture descriptor's format word (`MALI_PACK_FMT`: the format,
    /// the RGB component order, sRGB at bit 20).
    format: u32,
    /// How the texels are stored ([`frame::TexelLayout`]).
    layout: TexelLayout,
    /// The swizzle of the view (`pan_translate_swizzle_4` of the format's).
    swizzle: u32,
    /// 4x4 blocks of this many bytes; 0: texels of the layout's bytes
    /// (`backend::gles_texfmt_bytes`).
    block_bytes: u32,
}

/// The formats this backend samples, each in the format Mesa 26.2.1 gives
/// the pipe format of the same bytes (pan_format.c, one table for v7 and v10,
/// whose format numbers agree: jm/texture.rs `tests`); None for any other.
/// What a GPU's build of this back end is handed is the narrower
/// `gpu::mali::sampled_texfmts`.
fn texel_format(texfmt: u8) -> Option<TexelFormat> {
    use backend::*;
    use RgbComponentOrder as Order;
    const SRGB: u32 = 1 << 20;
    /* st/mesa's view of a texture whose GL base format is GL_RED or GL_RG
     * (main/teximage.c `compute_texture_format_swizzle`): the channels it
     * lacks read 0, 0, 1. Of one of four channels, or of GL_RGB, the
     * binding says what alpha reads ([`sampled`]) */
    const R: u32 = frame::swizzle4(0, 4, 4, 5);
    const RG: u32 = frame::swizzle4(0, 1, 4, 5);
    const ALL: u32 = frame::SWIZZLE_RGBA;
    let texels = |format: Format, order: Order, layout: TexelLayout, swizzle: u32| TexelFormat {
        format: format.0 << 12 | order.0,
        layout,
        swizzle,
        block_bytes: 0,
    };
    /* a block format's interchange format (RGBA8_UNORM for the ETC2 color
     * formats, :231-241); v7 writes the compressed format itself
     * (`jm::texture::format_word`) */
    let blocks = |order: Order, srgb: u32, layout: TexelLayout, swizzle: u32, block_bytes: u32| TexelFormat {
        format: Format::RGBA8_UNORM.0 << 12 | order.0 | srgb,
        layout,
        swizzle,
        block_bytes,
    };
    let srgb = |f: TexelFormat| TexelFormat { format: f.format | SRGB, ..f };
    /* the component orders R001 and RG01 are RGB1 from v7 on
     * (pan_format.h:306-307) */
    Some(match texfmt {
        GLES_TEXFMT_RGBA8 => texels(Format::RGBA8_UNORM, Order::RGBA, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_SRGB8_A8 => srgb(texels(Format::RGBA8_UNORM, Order::RGBA, TexelLayout::Texel32, ALL)),
        /* the GL core's storage of a depth texture (texture.rs: R32F
         * texels the CPU resolve writes, `mali_depth_resolve`; a float
         * depth's alone on arch 7), and ES 3.0's GL_R32F; a depth texture of the ES 2.0 surface reads (d, d,
         * d, 1) through [`frame::SWIZZLE_RRR1`] */
        GLES_TEXFMT_R32F => texels(Format::R32F, Order::RGB1, TexelLayout::Texel32, R),
        /* a fixed-point depth's words (`gpu::mali::SAMPLED_TEXFMTS_JM`), the
         * descriptor of a depth buffer sampled in place (`depth_texture`) */
        GLES_TEXFMT_Z24X8 => texels(Format::Z24X8_UNORM, Order::RGBA, TexelLayout::Texel32, R),
        GLES_TEXFMT_R16F => texels(Format::R16F, Order::RGB1, TexelLayout::Texel16, R),
        /* GL_RGB16F and GL_RG16F too, stored with the missing channels
         * filled (docs/notes/mali-float-textures.md section 2) */
        GLES_TEXFMT_RGBA16F => texels(Format::RGBA16F, Order::RGBA, TexelLayout::Texel64, ALL),
        GLES_TEXFMT_RGBA32F => texels(Format::RGBA32F, Order::RGBA, TexelLayout::Texel128, ALL),
        GLES_TEXFMT_R11G11B10F => texels(Format::R11F_G11F_B10F, Order::RGB1, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_RGB9E5 => texels(Format::R9F_G9F_B9F_E5F, Order::RGB1, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_RGB10A2 => texels(Format::RGB10_A2_UNORM, Order::RGBA, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_RGB10A2UI => texels(Format::RGB10_A2UI, Order::RGBA, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_R8_SNORM => texels(Format::R8_SNORM, Order::RGB1, TexelLayout::Texel8, R),
        GLES_TEXFMT_RG8_SNORM => texels(Format::RG8_SNORM, Order::RGB1, TexelLayout::Texel16, RG),
        GLES_TEXFMT_RGBA8_SNORM => texels(Format::RGBA8_SNORM, Order::RGBA, TexelLayout::Texel32, ALL),
        /* the integer classes, read unfiltered (an integer texture is
         * complete with NEAREST filters only, ES 3.0.6 3.8.13) by an
         * `isampler` / `usampler`; the three-channel formats are stored
         * with alpha 1 (src/gl/es3_formats.rs) */
        GLES_TEXFMT_R8UI => texels(Format::R8UI, Order::RGB1, TexelLayout::Texel8, R),
        GLES_TEXFMT_R8I => texels(Format::R8I, Order::RGB1, TexelLayout::Texel8, R),
        GLES_TEXFMT_RG8UI => texels(Format::RG8UI, Order::RGB1, TexelLayout::Texel16, RG),
        GLES_TEXFMT_RG8I => texels(Format::RG8I, Order::RGB1, TexelLayout::Texel16, RG),
        GLES_TEXFMT_RGBA8UI => texels(Format::RGBA8UI, Order::RGBA, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_RGBA8I => texels(Format::RGBA8I, Order::RGBA, TexelLayout::Texel32, ALL),
        GLES_TEXFMT_R16UI => texels(Format::R16UI, Order::RGB1, TexelLayout::Texel16, R),
        GLES_TEXFMT_R16I => texels(Format::R16I, Order::RGB1, TexelLayout::Texel16, R),
        GLES_TEXFMT_RG16UI => texels(Format::RG16UI, Order::RGB1, TexelLayout::Texel32, RG),
        GLES_TEXFMT_RG16I => texels(Format::RG16I, Order::RGB1, TexelLayout::Texel32, RG),
        GLES_TEXFMT_RGBA16UI => texels(Format::RGBA16UI, Order::RGBA, TexelLayout::Texel64, ALL),
        GLES_TEXFMT_RGBA16I => texels(Format::RGBA16I, Order::RGBA, TexelLayout::Texel64, ALL),
        GLES_TEXFMT_R32UI => texels(Format::R32UI, Order::RGB1, TexelLayout::Texel32, R),
        GLES_TEXFMT_R32I => texels(Format::R32I, Order::RGB1, TexelLayout::Texel32, R),
        GLES_TEXFMT_RG32UI => texels(Format::RG32UI, Order::RGB1, TexelLayout::Texel64, RG),
        GLES_TEXFMT_RG32I => texels(Format::RG32I, Order::RGB1, TexelLayout::Texel64, RG),
        GLES_TEXFMT_RGBA32UI => texels(Format::RGBA32UI, Order::RGBA, TexelLayout::Texel128, ALL),
        GLES_TEXFMT_RGBA32I => texels(Format::RGBA32I, Order::RGBA, TexelLayout::Texel128, ALL),
        /* ETC1 is ETC2 RGB8's subset: the GL core keeps its blocks
         * (`etc1_decoded_at_upload` false) */
        GLES_TEXFMT_ETC2_RGB => blocks(Order::RGB1, 0, TexelLayout::Etc2Rgb8, frame::SWIZZLE_RGB1, 8),
        GLES_TEXFMT_ETC2_SRGB_RGB => blocks(Order::RGB1, SRGB, TexelLayout::Etc2Rgb8, frame::SWIZZLE_RGB1, 8),
        GLES_TEXFMT_ETC2_RGBA => blocks(Order::RGBA, 0, TexelLayout::Etc2Rgba8, ALL, 16),
        GLES_TEXFMT_ETC2_SRGB_RGBA => blocks(Order::RGBA, SRGB, TexelLayout::Etc2Rgba8, ALL, 16),
        GLES_TEXFMT_ETC2_RGB_PT => blocks(Order::RGBA, 0, TexelLayout::Etc2Rgb8A1, ALL, 8),
        _ => return None,
    })
}

/// Where level `l` lies in the GL core's storage: its offset, its row pitch,
/// its rows (of texels, or of 4x4 blocks) per face and the bytes of one row
/// it uses. With the Mali's `mip_level_align` (64) the GL core lays a chain
/// out with every level on a 64-byte boundary and allocates the whole
/// chain: a power-of-two chain of texels with one row pitch, level 0's
/// (`chain_layout_npot`), a block chain as raster rows of its own blocks a
/// level (`compressed_blocks_in_rows`, `compressed_chain_layout`; src/gl/
/// texture.rs). A cube map's level is its six faces stacked, `rows` each,
/// on that pitch (level-major, face-minor: `chain_layout_npot`'s "level i
/// is `layers` faces", src/gl/texture.rs; docs/notes/mali-cube-textures.md
/// (c)), so a level takes `pitch * rows * layers` bytes.
#[derive(Clone, Copy)]
struct LevelAt {
    off: usize,
    pitch: usize,
    rows: usize,
    /// The bytes of a row the level's texels (or blocks) take.
    row_bytes: usize,
}

/// The images stacked in a binding: 6 for a cube, 1 otherwise.
fn layers_of(t: &backend::GlesTextureBind) -> usize {
    usize::from(t.layers.max(1))
}

fn level_at(t: &backend::GlesTextureBind, f: &TexelFormat, l: u32) -> Option<LevelAt> {
    let mut off = 0usize;
    let layers = layers_of(t);
    /* the GL core hands the stack as one image: `height` is every face's */
    let face_h = (t.height as usize).checked_div(layers)? as u32;
    for k in 0..=l {
        off = off.checked_next_multiple_of(MIP_LEVEL_ALIGN as usize)?;
        let (w, h) = ((t.width >> k).max(1) as usize, (face_h >> k).max(1) as usize);
        let at = if f.block_bytes == 0 {
            /* `stride_texels` is in texels of the storage format
             * (docs/notes/mali-float-textures.md section 4 step 3) */
            let texel = f.layout.texel_bytes() as usize;
            let pitch = (t.stride_texels as usize).checked_mul(texel)?;
            LevelAt { off, pitch, rows: h, row_bytes: w.checked_mul(texel)? }
        } else {
            /* the GL core's raster rows of blocks, each on the linear row
             * pitch (`block_grid`, src/gl/texture.rs) */
            let blocks = crate::gl::context::row_aligned(w.div_ceil(4) as u32, f.block_bytes, TEXTURE_ROW_ALIGN);
            let pitch = (blocks as usize).checked_mul(f.block_bytes as usize)?;
            let row_bytes = w.div_ceil(4).checked_mul(f.block_bytes as usize)?;
            LevelAt { off, pitch, rows: h.div_ceil(4), row_bytes }
        };
        if k == l {
            return Some(at);
        }
        off = off.checked_add(at.pitch.checked_mul(at.rows)?.checked_mul(layers)?)?;
    }
    None
}

/// A 3D texture as the GL core hands this backend one
/// (`native_layered_textures` false): level 0's `layers` slices tiled
/// `cols` across in one 2D image of `width` x `height` on the
/// `stride_texels` pitch (`texture_alloc_storage_3d`, `grid_cols_for`:
/// the least `cols` with `cols * cols >= depth`, src/gl/texture.rs; the
/// binding's sides are the grid's, src/gl/draw.rs). Slice `k` is at column
/// `k % cols`, row `k / cols` of slices `w` x `h` each. Each level after
/// it is a grid of its own slices in the same `cols` columns on the same
/// pitch ([`grid_level_at`]).
#[derive(Clone, Copy)]
struct SliceGrid {
    cols: u32,
    w: u32,
    h: u32,
}

/// The binding's [`SliceGrid`], None for one whose sides are not whole
/// slices.
fn slice_grid(t: &backend::GlesTextureBind) -> Option<SliceGrid> {
    let depth = u32::from(t.layers.max(1));
    let mut cols = 1u32;
    while cols * cols < depth {
        cols += 1;
    }
    let rows = depth.div_ceil(cols);
    (t.width.is_multiple_of(cols) && t.height.is_multiple_of(rows) && t.width != 0 && t.height != 0)
        .then(|| SliceGrid { cols, w: t.width / cols, h: t.height / rows })
}

/// A 3D binding: always copied, its slices stacked one under the other
/// ([`texture_of`]), since the texture unit steps from one slice to the
/// next by one slice stride and a grid's slices are not one stride apart.
fn is_volume(t: &backend::GlesTextureBind) -> bool {
    t.type_ == backend::GLES_TEXTYPE_3D
}

/// A format whose 3D textures this backend builds: texels, of any size, the
/// only ones [`grid_level_at`] and [`volume_of`] lay out. GL has no 3D
/// texture of ETC2 blocks (ES 3.0.6 3.8.6); one is refused as a type,
/// [`NOT_BUILT_TEXTURE_TYPE`].
fn is_volume_texel(f: &TexelFormat) -> bool {
    f.block_bytes == 0
}

/// The bytes of one texel of the binding's storage, None for blocks and for
/// a format this backend does not sample.
fn texel_bytes_of(t: &backend::GlesTextureBind) -> Option<usize> {
    texel_format(t.format).filter(is_volume_texel).map(|f| f.layout.texel_bytes() as usize)
}

/// The levels of a binding's chain up to the last one the draw may sample:
/// the base level's at least (a 3D texture without a mipmap filter comes
/// with one level, `native_vol::sampled_levels`).
fn levels_of(t: &backend::GlesTextureBind) -> u32 {
    u32::from(t.mip_levels.max(1)).max(u32::from(t.base_level) + 1)
}

/// Level `l` of a 3D binding's grid ([`SliceGrid`]) where the GL core keeps
/// it: its byte offset, its slices' sides and their count. Level 0 is the
/// grid itself; level l+1 starts on the next [`MIP_LEVEL_ALIGN`] bytes
/// after level l's `ceil(depth_l / cols)` rows of slices, every level on
/// level 0's pitch (`texture_alloc_storage_3d`: `chain_pitch`, `align`,
/// `lrows`, src/gl/texture.rs), each side and the depth halved down to 1
/// (`pot_level_side`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GridLevel {
    off: usize,
    w: u32,
    h: u32,
    depth: u32,
}

fn grid_level_at(t: &backend::GlesTextureBind, g: SliceGrid, l: u32) -> Option<GridLevel> {
    let pitch = (t.stride_texels as usize).checked_mul(texel_bytes_of(t)?)?;
    let depth = u32::from(t.layers.max(1));
    let mut off = 0usize;
    for k in 0..=l {
        let side = |s: u32| crate::gl::context::pot_level_side(s, k);
        let at = GridLevel { off, w: side(g.w), h: side(g.h), depth: side(depth) };
        if k == l {
            return Some(at);
        }
        let rows = (at.h as usize).checked_mul(at.depth.div_ceil(g.cols) as usize)?;
        off = off.checked_add(pitch.checked_mul(rows)?)?.checked_next_multiple_of(MIP_LEVEL_ALIGN as usize)?;
    }
    None
}

/// The levels a 3D texture's chain has: log2 of its largest side or its
/// depth, plus one (ES 3.0.6 3.8.14; `chain_levels_3d`, src/gl/texture.rs).
fn volume_chain_levels(g: SliceGrid, depth: u32) -> u32 {
    32 - g.w.max(g.h).max(depth).max(1).leading_zeros()
}

/// Whether the texture unit cannot read the texture's storage in place: a
/// level's rows are not a multiple of [`TEXTURE_ROW_ALIGN`] bytes, which
/// only an imported image's can be (the GL core lays its own storage out on
/// them). A format this backend does not sample is never copied (it is
/// refused).
fn needs_copy(t: &backend::GlesTextureBind) -> bool {
    if t.depth_id != 0 {
        return false;
    }
    let Some(f) = texel_format(t.format) else { return false };
    if is_volume(t) {
        return is_volume_texel(&f);
    }
    (0..levels_of(t)).any(|l| level_at(t, &f, l).is_none_or(|a| a.pitch % TEXTURE_ROW_ALIGN as usize != 0))
}

/// Whether a draw reads every texture of these bindings where it lies, or as
/// black: no draw copies one or asks for its depth.
fn read_in_place(binds: &[backend::GlesTextureBind], n: u8) -> bool {
    binds.iter().take(usize::from(n)).all(|t| t.incomplete != 0 || t.depth_id == 0 && !needs_copy(t))
}

/// Whether a job manager's GPU reads `t` through a compare as a float depth:
/// the GL core's R32F words of a DEPTH_COMPONENT32F texture, described in
/// place as Z32 (Mesa 26.2.1 pan_format.c:588), whose compare leaves the
/// reference as it is. A fixed-point depth, whose reference GL clamps to
/// [0, 1] (ES 3.0.6 3.8.15.1), is Z24X8 words from its upload or its render
/// on ([`backend::GLES_TEXFMT_Z24X8`]). Never on a command stream frontend's
/// GPU, whose R32F descriptors the board's traces pin (gl_test case 218).
fn compared_float_depth(t: &backend::GlesTextureBind) -> bool {
    yakogl_core::gpu::mali::job_manager() && t.format == backend::GLES_TEXFMT_R32F && compare_of(t).is_some()
}

/// The end of the storage a copy reads: the last level's (every face's).
fn storage_end(t: &backend::GlesTextureBind) -> Option<usize> {
    if is_volume(t) {
        /* the last level's grid: its rows of slices on the grid's pitch */
        let g = slice_grid(t)?;
        let a = grid_level_at(t, g, levels_of(t) - 1)?;
        let rows = (a.h as usize).checked_mul(a.depth.div_ceil(g.cols) as usize)?;
        return a.off.checked_add((t.stride_texels as usize).checked_mul(texel_bytes_of(t)?)?.checked_mul(rows)?);
    }
    let f = texel_format(t.format)?;
    let a = level_at(t, &f, levels_of(t) - 1)?;
    a.off.checked_add(a.pitch.checked_mul(a.rows)?.checked_mul(layers_of(t))?)
}

/// Before a texture is copied, the GPU is done writing it: a render into it
/// in a kick still running is waited for (the open frame's own target is a
/// feedback loop, refused), and the CPU's view is invalidated.
fn texture_ready(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    for t in sampled_binds(d).filter(|t| t.incomplete == 0 && needs_copy(t)) {
        texture_ready_one(g, t)?;
    }
    Ok(())
}

fn texture_ready_one(g: &mut MaliState, t: &backend::GlesTextureBind) -> Result<(), Fail> {
    if t.target_kick == 0 {
        return Ok(());
    }
    if t.target_kick == mali_kick_id() {
        return Err(FrameError::NotBuilt(NOT_BUILT_TEXTURE_FEEDBACK).into());
    }
    if let Some(i) = g.slots.iter().position(|s| s.in_flight.is_some_and(|f| f.kick == t.target_kick)) {
        wait_slot(g, i).map_err(|(rc, _)| Fail::Errno(rc))?;
    }
    /* the whole chain the copy reads (`sampled_texture`), level 0 at least */
    let end = storage_end(t).unwrap_or(0).max(t.bytes as usize);
    // SAFETY: the GL core's CPU view of the texture: level 0's `bytes` and
    // the chain laid out after it (`level_at`).
    unsafe { osal::cache_invd(t.cpu.cast_mut(), end) };
    Ok(())
}

/// GL's texture with no texels (ES 2.0 3.8.2: a sampler of an incomplete
/// texture, or of a unit with no texture object's storage, reads (0, 0, 0,
/// 1)): one opaque black texel this backend binds instead, as st/mesa binds
/// its own fallback texture.
const BLACK_TEXEL: [u8; 4] = [0, 0, 0, 0xff];

/// The textures the draw's fragment shader (or, `vertex`, its vertex
/// shader) reads, texture i of sampler binding [`MaliShader::samplers`]`[i]`
/// ([`stage_texture`]: a cube's own dimension and sampler, its black
/// fallback, at `black` or uploaded with each draw), in `room`; none for a
/// shader that samples nothing.
/// Both stages build one descriptor array a stage, texture i at index i
/// (`panfrost_emit_texture_descriptors` and
/// `panfrost_emit_sampler_descriptors`, Mesa 26.2.1
/// pan_cmdstream.c:1935-1985, 2024-2043, called per stage).
fn stage_textures<'r>(
    d: &GlesDraw,
    vertex: bool,
    views: &DepthViews,
    black: Option<u64>,
    data: &mut Pool,
    room: &'r mut StageTextures,
) -> Result<&'r [frame::SampledTexture], FrameError> {
    let bindings = sampler_bindings(d, vertex);
    let out = room.get_mut(..bindings.len()).ok_or(FrameError::NotBuilt(frame::NOT_BUILT_TEXTURE_SIZE))?;
    for (i, (slot, &b)) in out.iter_mut().zip(bindings).enumerate() {
        *slot = stage_texture(d, vertex, i, b, views, black, data)?;
    }
    Ok(out)
}

/// Room for one stage's textures ([`stage_textures`]).
type StageTextures = [frame::SampledTexture; frame::MAX_STAGE_TEXTURES];

/// The room of the draw being built, fragment stage first: 300 bytes a
/// texture and sixteen a stage, which a draw of one texture need not write.
static STAGE_TEXTURES: Global<[StageTextures; 2]> =
    Global::new([[frame::SampledTexture::EMPTY; frame::MAX_STAGE_TEXTURES]; 2]);

/// The texture at descriptor index `index` of the draw's fragment (or,
/// `vertex`, vertex) shader, sampler binding `binding` ([`texture_of`]).
/// A cube look-up on a unit with no texture, or an incomplete cube map,
/// reads a one-texel black cube of six faces, as Mesa's fallback texture of
/// the target's kind does (`_mesa_get_fallback_texture`, src/mesa/main/
/// texobj.c, Mesa 26.2.1), through the same cube descriptor as a complete
/// one ([`black_texture`]). A depth texture whose binding names its depth
/// object (`GlesTextureBind::depth_id`) reads the buffer that holds the
/// depth, `views`' entry for it ([`depth_texture`]).
fn stage_texture(
    d: &GlesDraw,
    vertex: bool,
    index: usize,
    binding: u8,
    views: &DepthViews,
    black: Option<u64>,
    data: &mut Pool,
) -> Result<frame::SampledTexture, FrameError> {
    let bind = sampled_bind(d, vertex, binding);
    if let Some(t) = bind.filter(|t| t.depth_id != 0 && t.incomplete == 0) {
        let v = views.of(t.depth_id).ok_or(FrameError::NotBuilt(NOT_BUILT_DEPTH_SAMPLE_GONE))?;
        return Ok(depth_texture(t, &v));
    }
    let sh = if vertex { d.vs } else { d.fs };
    // SAFETY: as in `sampler_bindings`.
    let (cubes, layered, volumes) = match arch7_program(d) {
        /* an arch-7 look-up reads a cube as a cube */
        Some(p) => {
            let (_, cubes, volumes) = p.samplers(vertex);
            (cubes, 0, volumes)
        }
        None => {
            unsafe { sh.as_ref() }.and_then(MaliShader::of).map_or((0, 0, 0), |r| (r.cube_samplers, r.cube_layers, 0))
        }
    };
    let bit = |m: u64| m.checked_shr(index as u32).is_some_and(|c| c & 1 != 0);
    let no_texels = bind.is_none_or(|t| t.incomplete != 0);
    let tex = if no_texels {
        let cube = bit(cubes);
        let tex = match black {
            Some(gpu) => black_at(bind, cube, gpu)?,
            None => black_texture(bind, cube, data)?,
        };
        /* the black texel as a 3D texture of one slice: a Bifrost look-up
         * names its dimension, which the descriptor's must be */
        frame::SampledTexture { volume: bit(volumes) && !cube, ..tex }
    } else {
        texture_of(bind, data)?
    };
    Ok(if bit(layered) { cube_as_layers(tex) } else { tex })
}

/// A cube map read by a look-up of [`MaliShader::cube_layers`]
/// (`TEX_SINGLE ... .2d.array_enable` at the face's layer: a vertex stage's
/// in a build that reports ES 2.0, docs/notes/mali-cube-noseam.md) as the 2D
/// array of its six faces: `Dimension = 2D`, `Array size` 6, the same
/// planes, which are already layer-major as a 2D array's are (face-major,
/// level-minor; [`frame::SampledTexture::array`]). Its sampler sets
/// `Seamless Cube Map` as for any texture that is not a cube
/// ([`frame::SampledTexture::sampler_with`]) and wraps inside the face:
///
/// - with a filter that can read past the face's edge (mag LINEAR, or min
///   LINEAR / LINEAR_MIPMAP_*), GL's wrap modes, so a LINEAR tap wraps in
///   the face as ES 2.0 3.7.5 has it;
/// - with NEAREST taps only (mag NEAREST and min NEAREST /
///   NEAREST_MIPMAP_*), clamp to edge on S and T: the texel of the selected
///   face, which is what the cube look-up reads whatever GL's wrap modes
///   are, so such a state reads what it read as a cube.
///
/// A texture that is not a cube's six faces is left as it is.
pub(super) fn cube_as_layers(t: frame::SampledTexture) -> frame::SampledTexture {
    if !t.is_cube() {
        return t;
    }
    let (wrap_s, wrap_t) = if t.min_nearest && t.mag_nearest {
        (WrapMode::CLAMP_TO_EDGE, WrapMode::CLAMP_TO_EDGE)
    } else {
        (t.wrap_s, t.wrap_t)
    };
    frame::SampledTexture { array: true, wrap_s, wrap_t, ..t }
}

/// Six faces of one [`BLACK_TEXEL`], stacked at the row pitch
/// ([`frame::SampledTexture::face_gpu`]).
const fn black_faces() -> [u8; 6 * TEXTURE_ROW_ALIGN as usize] {
    let mut texels = [0; 6 * TEXTURE_ROW_ALIGN as usize];
    let mut k = 0;
    while k < 6 * BLACK_TEXEL.len() {
        texels[k / 4 * TEXTURE_ROW_ALIGN as usize + k % 4] = BLACK_TEXEL[k % 4];
        k += 1;
    }
    texels
}

/// [`black_at`] a copy of the texels in `data`.
fn black_texture(
    bind: Option<&backend::GlesTextureBind>,
    cube: bool,
    data: &mut Pool,
) -> Result<frame::SampledTexture, FrameError> {
    let n = if cube { 6 } else { 1 } * TEXTURE_ROW_ALIGN as usize;
    let b = data.upload(&black_faces()[..n], u64::from(TEXTURE_ROW_ALIGN))?;
    black_at(bind, cube, b.gpu)
}

/// The texture of a sampler with no texels: one opaque black texel, as a 2D
/// image, or, `cube`, its six faces ([`black_faces`], at `gpu`), with the GL
/// state's wraps and filters when `bind` is an incomplete texture.
fn black_at(
    bind: Option<&backend::GlesTextureBind>,
    cube: bool,
    gpu: u64,
) -> Result<frame::SampledTexture, FrameError> {
    let mut level = [frame::TextureLevel::default(); frame::MAX_TEXTURE_LEVELS];
    level[0] = frame::TextureLevel { gpu, row_stride: TEXTURE_ROW_ALIGN };
    let f = texel_format(backend::GLES_TEXFMT_RGBA8).ok_or(FrameError::Invalid(INVALID_TEXTURE_STORAGE))?;
    Ok(frame::SampledTexture {
        width: 1,
        height: 1,
        level,
        levels: 1,
        faces: if cube { 6 } else { 1 },
        array: false,
        volume: false,
        format: f.format,
        layout: f.layout,
        block_bytes: 0,
        swizzle: f.swizzle,
        min_nearest: bind.is_none_or(|t| t.min_linear == 0),
        mag_nearest: bind.is_none_or(|t| t.linear_filter == 0),
        mipmap: MipmapMode::NONE,
        wrap_s: bind.map_or(WrapMode::REPEAT, |t| wrap_of(t.wrap_s)),
        wrap_t: bind.map_or(WrapMode::REPEAT, |t| wrap_of(t.wrap_t)),
        wrap_r: bind.map_or(WrapMode::REPEAT, |t| wrap_of(t.wrap_r)),
        lod_range: frame::DEFAULT_LOD_RANGE,
        compare: bind.and_then(compare_of),
    })
}

/// The texture a look-up of `bind` reads: its
/// levels in place, at the GL core's linear row pitch, or, for an imported
/// image whose rows are not [`TEXTURE_ROW_ALIGN`] bytes, each copied with
/// such rows into the frame's `data` arena ([`texture_ready`] made the
/// storage current); a sampler with no texels (`bind` None, or
/// incomplete) reads [`BLACK_TEXEL`]. What this backend does not sample
/// yet is refused by name.
pub(super) fn texture_of(
    bind: Option<&backend::GlesTextureBind>,
    data: &mut Pool,
) -> Result<frame::SampledTexture, FrameError> {
    let not_built = |why| Err(FrameError::NotBuilt(why));
    let t = match bind {
        Some(t) if t.incomplete == 0 => t,
        /* no texels: one black texel, the GL state's wraps and filters */
        _ => return black_texture(bind, false, data),
    };
    let levels = levels_of(t);
    /* a cube map is six faces stacked in one image, `height` every face's
     * (`native_layered_textures` is false here, src/gl/draw.rs), and a 2D
     * array its layers stacked the same way (level-major: a level's layers
     * on one pitch, `chain_layout_npot`), described as Mesa describes its
     * own (a plane a layer and level, `Array size` the layers; the shim's
     * texmore_46 and texmore_206_array traces); a 3D texture comes as a
     * grid of its slices a level ([`SliceGrid`], [`grid_level_at`]) and
     * each level is copied with its slices stacked, described as Mesa describes its own (one plane a
     * level, its slice stride one slice; the shim's texmore_48 and
     * texmore_206_vol traces) */
    let layers = layers_of(t);
    let cube = t.type_ == backend::GLES_TEXTYPE_CUBE && layers == 6;
    let array = t.type_ == backend::GLES_TEXTYPE_2D_ARRAY && layers as u32 <= frame::MAX_ARRAY_LAYERS;
    let f = texel_format(t.format);
    let volume = is_volume(t) && layers as u32 <= frame::MAX_3D_DEPTH && f.is_some_and(|f| is_volume_texel(&f));
    if volume {
        let f = f.ok_or(FrameError::NotBuilt(NOT_BUILT_TEXTURE_FORMAT))?;
        return volume_of(t, f, data);
    }
    let checks = [
        (!(t.type_ == backend::GLES_TEXTYPE_2D && layers == 1 || cube || array), NOT_BUILT_TEXTURE_TYPE),
        (f.is_none(), NOT_BUILT_TEXTURE_FORMAT),
        /* an NPOT chain is read in place by the floor rule, stacked faces
         * and layers too (`level_at`, docs/notes/mali-npot-mip.md) */
        (levels as usize > frame::MAX_TEXTURE_LEVELS, frame::NOT_BUILT_TEXTURE_SIZE),
    ];
    if let Some(&(_, why)) = checks.iter().find(|(on, _)| *on) {
        return not_built(why);
    }
    if t.height % layers as u32 != 0 {
        return Err(FrameError::Invalid(INVALID_TEXTURE_STORAGE));
    }
    let mut f = f.ok_or(FrameError::NotBuilt(NOT_BUILT_TEXTURE_FORMAT))?;
    if compared_float_depth(t) {
        f.format = Format::Z32.0 << 12 | RgbComponentOrder::RGBA.0;
    }
    let too_big = FrameError::NotBuilt(frame::NOT_BUILT_TEXTURE_SIZE);
    let mut level = [frame::TextureLevel::default(); frame::MAX_TEXTURE_LEVELS];
    if !needs_copy(t) {
        for (l, lv) in level.iter_mut().enumerate().take(levels as usize) {
            let a = level_at(t, &f, l as u32).ok_or(too_big)?;
            *lv = frame::TextureLevel { gpu: t.base_gpu + a.off as u64, row_stride: a.pitch as u32 };
        }
    } else {
        let end = storage_end(t).ok_or(too_big)?;
        /* level 0 is what `bytes` names; the levels after it are the chain
         * the GL core allocated with it (`level_at`) */
        let a0 = level_at(t, &f, 0).ok_or(too_big)?;
        if t.cpu.is_null() || (t.bytes as usize) < a0.pitch * a0.rows * layers || a0.row_bytes > a0.pitch {
            return Err(FrameError::Invalid(INVALID_TEXTURE_STORAGE));
        }
        // SAFETY: the GL core's CPU view of the storage: level 0's `bytes`
        // and, for a chain, the levels laid out after it in the same
        // allocation (`level_at`), live until the draw returns.
        let texels = unsafe { core::slice::from_raw_parts(t.cpu.cast::<u8>(), end) };
        for (l, lv) in level.iter_mut().enumerate().take(levels as usize) {
            let a = level_at(t, &f, l as u32).ok_or(too_big)?;
            let dst = a.row_bytes.next_multiple_of(TEXTURE_ROW_ALIGN as usize);
            /* the level's faces, each its `rows` on the new pitch, so a
             * face still starts at `face * rows` rows (`face_gpu`) */
            let rows = a.rows * layers;
            let b = data.alloc(dst * rows, u64::from(TEXTURE_ROW_ALIGN))?;
            for y in 0..rows {
                let at = a.off + y * a.pitch;
                data.write(b, y * dst, &texels[at..at + a.row_bytes])?;
            }
            *lv = frame::TextureLevel { gpu: b.gpu, row_stride: dst as u32 };
        }
    }
    Ok(from_base_level(t, sampled(t, &f, level)))
}

/// `tex`, every level of `t`'s chain, as the draw samples it: from
/// GL_TEXTURE_BASE_LEVEL ([`frame::SampledTexture::from_level`]).
fn from_base_level(t: &backend::GlesTextureBind, tex: frame::SampledTexture) -> frame::SampledTexture {
    tex.from_level(u32::from(t.base_level))
}

/// [`texture_of`] for a host test of `tests/`: on the host `mali_draw`
/// returns `-ENODEV` before it builds any texture, so a test that wants the
/// descriptor's levels asks for one binding here.
#[cfg(feature = "host-test")]
pub fn host_texture_of(bind: &backend::GlesTextureBind, data: &mut Pool) -> Result<frame::SampledTexture, FrameError> {
    texture_of(Some(bind), data)
}

/// GL's wrap mode as the sampler's.
fn wrap_of(w: backend::GlesWrap) -> WrapMode {
    match w {
        backend::GLES_WRAP_REPEAT => WrapMode::REPEAT,
        backend::GLES_WRAP_MIRRORED_REPEAT => WrapMode::MIRRORED_REPEAT,
        _ => WrapMode::CLAMP_TO_EDGE,
    }
}

/// The texture [`texture_of`] describes for `t`, a 2D image, cube map or 2D
/// array whose levels are `level`: its extent, levels and stack, and the
/// sampler state and swizzle the binding names. The levels are all of the
/// chain's; the caller's view starts at the base level ([`from_base_level`]).
fn sampled(
    t: &backend::GlesTextureBind,
    f: &TexelFormat,
    level: [frame::TextureLevel; frame::MAX_TEXTURE_LEVELS],
) -> frame::SampledTexture {
    let layers = layers_of(t);
    /* a view of storage without alpha, or in BGRA order, reads it through
     * the format's own swizzle composed with these; a depth texture of the
     * ES 2.0 surface reads (d, d, d, 1), GL_OES_depth_texture's luminance
     * form, which Mesa composes over .XXXX for a depth view (pan_cmdstream.c
     * `panfrost_create_sampler_view_bo`; the board's `Swizzle: 2560 (RRR1)`
     * for case 169, tools/mali/board-dump/dstex-2026-10-20.txt); a block
     * format, or a format whose own swizzle is not the identity (R16F's
     * R001), reads through its own */
    let own = t.depth_luminance == 0 && f.swizzle != frame::SWIZZLE_RGBA || f.block_bytes != 0;
    let view = match (own, t.depth_luminance != 0, t.bgra != 0, t.no_alpha != 0) {
        (true, _, _, _) => f.swizzle,
        (false, true, _, _) => frame::SWIZZLE_RRR1,
        (false, false, false, false) => frame::SWIZZLE_RGBA,
        (false, false, false, true) => frame::SWIZZLE_RGB1,
        (false, false, true, false) => frame::SWIZZLE_BGRA,
        (false, false, true, true) => frame::SWIZZLE_BGR1,
    };
    /* GL_TEXTURE_SWIZZLE_*, in terms of what the view above reads */
    let swizzle = frame::compose_swizzle(view, t.swizzle);
    let mipmap = match t.mip_filter {
        0 => MipmapMode::NONE,
        1 => MipmapMode::NEAREST,
        _ => MipmapMode::TRILINEAR,
    };
    frame::SampledTexture {
        width: t.width,
        height: t.height / layers as u32,
        level,
        levels: levels_of(t),
        faces: layers as u32,
        array: t.type_ == backend::GLES_TEXTYPE_2D_ARRAY,
        volume: false,
        format: f.format,
        layout: f.layout,
        block_bytes: f.block_bytes,
        swizzle,
        min_nearest: t.min_linear == 0,
        mag_nearest: t.linear_filter == 0,
        mipmap,
        wrap_s: wrap_of(t.wrap_s),
        wrap_t: wrap_of(t.wrap_t),
        wrap_r: wrap_of(t.wrap_r),
        lod_range: t.lod_range(),
        compare: compare_of(t),
    }
}

/// The compare function of `t`'s sampler in GL's order
/// ([`frame::SampledTexture::compare`]): `compare_op`'s bits 0-2 are GL's
/// code less GL_NEVER, which is the `Func` value; bit 4 is GL_NONE, no
/// compare (src/gl/draw.rs `compare_op`). Bit 3, a fixed-point depth whose
/// reference GL clamps to [0, 1], needs no reading: on a job manager's GPU
/// such a texture is Z24X8 UNORM words, whose compare clamps
/// ([`compared_float_depth`]); a command stream frontend's GPU compares
/// every depth texture's R32F texels, and no reference pins that clamp there
/// yet.
fn compare_of(t: &backend::GlesTextureBind) -> Option<Func> {
    (t.compare_op & 16 == 0).then_some(Func(u32::from(t.compare_op & 7)))
}

/// A 3D texture ([`SliceGrid`]) and the levels its binding names: each
/// level's slices copied from the GL core's grid of that level
/// ([`grid_level_at`]) into the frame's `data` arena one under the other,
/// each row on [`TEXTURE_ROW_ALIGN`] bytes, so slice `k` of level `l` is at
/// `k * h_l` rows of the level ([`frame::SampledTexture::face_gpu`]) and the
/// level's plane's slice stride is one of its slices (`emit_generic_plane`,
/// Mesa 26.2.1 pan_texture.c:410-416; docs/notes/mali-3d-levels.md;
/// [`texture_ready`] made the storage current).
fn volume_of(
    t: &backend::GlesTextureBind,
    f: TexelFormat,
    data: &mut Pool,
) -> Result<frame::SampledTexture, FrameError> {
    let invalid = FrameError::Invalid(INVALID_TEXTURE_STORAGE);
    let g = slice_grid(t).ok_or(invalid)?;
    let depth = u32::from(t.layers.max(1));
    let levels = levels_of(t);
    let too_big = FrameError::NotBuilt(frame::NOT_BUILT_TEXTURE_SIZE);
    /* no more levels than the chain has: the GL core keeps no others */
    if levels > volume_chain_levels(g, depth) || levels as usize > frame::MAX_TEXTURE_LEVELS {
        return Err(invalid);
    }
    let texel = f.layout.texel_bytes() as usize;
    let pitch = (t.stride_texels as usize).checked_mul(texel).ok_or(too_big)?;
    let end = storage_end(t).ok_or(too_big)?;
    /* level 0 is what `bytes` names; the levels after it are the chain the
     * GL core allocated with it (`grid_level_at`), as a 2D chain's are */
    let end0 = pitch.checked_mul(t.height as usize).ok_or(too_big)?;
    if t.cpu.is_null() || (t.bytes as usize) < end0 || (t.width as usize) * texel > pitch {
        return Err(invalid);
    }
    // SAFETY: the GL core's CPU view of the grid: level 0's `bytes`, which
    // hold `end0` (checked above), and the levels laid out after it in the
    // same allocation (`grid_level_at`, up to `end`), live until the draw
    // returns.
    let texels = unsafe { core::slice::from_raw_parts(t.cpu.cast::<u8>(), end) };
    let mut level = [frame::TextureLevel::default(); frame::MAX_TEXTURE_LEVELS];
    for (l, lv) in level.iter_mut().enumerate().take(levels as usize) {
        let a = grid_level_at(t, g, l as u32).ok_or(too_big)?;
        let row = a.w as usize * texel;
        let dst = row.next_multiple_of(TEXTURE_ROW_ALIGN as usize);
        let h = a.h as usize;
        let b = data.alloc(dst.checked_mul(h * a.depth as usize).ok_or(too_big)?, u64::from(TEXTURE_ROW_ALIGN))?;
        for k in 0..a.depth as usize {
            let (col, grid_row) = (k % g.cols as usize, k / g.cols as usize);
            for y in 0..h {
                let at = a.off + (grid_row * h + y) * pitch + col * row;
                data.write(b, (k * h + y) * dst, &texels[at..at + row])?;
            }
        }
        *lv = frame::TextureLevel { gpu: b.gpu, row_stride: dst as u32 };
    }
    let all =
        frame::SampledTexture { width: g.w, height: g.h, levels, faces: depth, volume: true, ..sampled(t, &f, level) };
    Ok(from_base_level(t, all))
}

/// An indexed draw's u16 or u32 indices where the frame reads them: the GL core's
/// staging copy (`index_cpu`, one scratch every draw reuses) copied into
/// the frame's data arena, as Mesa copies user indices into the batch's
/// pool (`panfrost_get_index_buffer`, Mesa 26.2.1 pan_helpers.c:92-99), or
/// an element buffer read in place (pan_helpers.c:88-91; the core keeps it
/// until the kick that reads it completes, `last_use`). None for a
/// non-indexed draw.
fn indices(d: &GlesDraw, data: &mut Pool) -> Result<Option<frame::Indices>, FrameError> {
    if d.index_buf_gpu == 0 && d.index_cpu.is_null() {
        return Ok(None);
    }
    let size = u32::from(d.index_size);
    if !matches!(size, 2 | 4) {
        return Err(FrameError::Invalid(INVALID_INDEX_SIZE));
    }
    if !d.index_cpu.is_null() {
        if u64::from(d.index_bytes) != u64::from(size) * u64::from(d.index_count) {
            return Err(FrameError::Invalid(INVALID_INDEX_SIZE));
        }
        // SAFETY: the GL core's contract for `index_cpu`: `index_bytes`
        // readable bytes that live until the draw returns.
        let bytes = unsafe { core::slice::from_raw_parts(d.index_cpu.cast::<u8>(), d.index_bytes as usize) };
        let b = data.upload(bytes, 16)?;
        return Ok(Some(frame::Indices { gpu: b.gpu, size }));
    }
    Ok(Some(frame::Indices { gpu: d.index_buf_gpu, size }))
}

/// One stage's GL uniform storage as the draw hands it: `dwords` words at
/// `cpu`, or none.
fn uniform_words<'a>(cpu: *const c_void, dwords: u16) -> &'a [u32] {
    if cpu.is_null() || dwords == 0 {
        return &[];
    }
    // SAFETY: the GL core's contract for the draw's uniform blocks:
    // `dwords` readable words that live until the draw returns.
    unsafe { core::slice::from_raw_parts(cpu.cast::<u32>(), usize::from(dwords)) }
}

/// The draw's attributes in the vertex shader's record order, float32
/// each: data the GL core staged for this draw (`GlesAttrib::cpu`), copied
/// into the frame's data arena; or a buffer object fetched in place, the
/// Buffer descriptor its whole store (`buffer_gpu`, `buffer_bytes`: Mesa's
/// address and `width0 - buffer_offset`, `panfrost_emit_vertex_buffers`,
/// Mesa 26.2.1 pan_cmdstream.c:869-900) and the attribute its offset in it
/// (the GL core folds the first vertex in). The OSAL keeps a deleted
/// buffer's store until the kick being recorded has completed
/// (`gpu_free`'s contract), so the frame may read it in place. Returns how
/// many: one past the highest record.
///
/// Every record gets an element, as every read input gets a vertex element
/// in Mesa (`st_setup_arrays` and `st_setup_current`, Mesa 26.2.1
/// mesa/state_tracker/st_atom_array.cpp:178-183, 371-385) and panfrost packs
/// one ATTRIBUTE per element (`panfrost_pack_attribute`,
/// gallium/drivers/panfrost/pan_cmdstream.c:4084-4117). A location the GL
/// core staged nothing for reads what Mesa's current-value element of an
/// attribute never given a value reads: GL's initial (0, 0, 0, 1), four
/// floats at stride 0 from a 16-byte Buffer. A record no location names (a
/// gap below the highest) takes the same element; no code fetches it. A
/// disabled array's value the core staged (stride 0) is that element too,
/// holding the staged floats ([`current_value_element`]).
pub(super) fn vertex_attributes(
    d: &GlesDraw,
    vs_attributes: &[(u8, u8)],
    data: &mut Pool,
    out: &mut [frame::VertexAttribute; 16],
) -> Result<usize, FrameError> {
    /* none is built: a vertex shader that reads no attribute (#11328) draws
     * with whatever arrays the core has enabled left unread, as Mesa's
     * vertex elements of such a shader are empty */
    let n = vs_attributes.iter().map(|&(_, r)| usize::from(r) + 1).max().unwrap_or(0);
    if n > out.len() {
        return Err(FrameError::NotBuilt(frame::NOT_BUILT_ATTRIBUTES));
    }
    let staged = &d.attribs[..usize::from(d.num_attribs).min(d.attribs.len())];
    /* the current-value element's 16 bytes, uploaded once for the draw */
    let mut current: Option<frame::VertexAttribute> = None;
    for rec in 0..n {
        /* record `rec` is read by at most one location */
        let mut it = vs_attributes.iter().filter(|(_, r)| usize::from(*r) == rec);
        let (first, None) = (it.next(), it.next()) else {
            return Err(FrameError::Invalid(INVALID_ATTRIBUTE_RECORDS));
        };
        let Some(a) = first.and_then(|&(loc, _)| staged.iter().find(|a| a.vi_reg == loc)) else {
            let c = match current {
                Some(c) => c,
                None => *current.insert(current_value_element(&[], data)?),
            };
            out[rec] = c;
            continue;
        };
        let component = component_type(a).ok_or(FrameError::NotBuilt(NOT_BUILT_ATTRIBUTE))?;
        if !a.cpu.is_null() && a.cpu_bytes != 0 && a.stride == 0 && a.per_instance == 0 {
            /* a disabled array's current value, staged by the core at
             * stride 0 with the shader input's component count (an RG32F
             * fetch for a vec2): Mesa's element is four floats whatever the
             * input's type (`st_setup_current`, R32G32B32A32_FLOAT, stride
             * 0), so it is built as RGBA32F from 16 bytes, any components
             * the core staged no bytes for GL's (0, 0, 0, 1). Arrays (a
             * non-zero stride, or per instance) stay as they are */
            // SAFETY: the GL core's contract for `cpu`: `cpu_bytes` readable
            // bytes that live until the draw returns.
            let bytes = unsafe { core::slice::from_raw_parts(a.cpu.cast::<u8>(), a.cpu_bytes as usize) };
            out[rec] = current_value_element(bytes, data)?;
            continue;
        }
        let (buffer, offset) = if !a.cpu.is_null() && a.cpu_bytes != 0 {
            // SAFETY: the GL core's contract for `cpu`: `cpu_bytes` readable
            // bytes that live until the draw returns.
            let bytes = unsafe { core::slice::from_raw_parts(a.cpu.cast::<u8>(), a.cpu_bytes as usize) };
            let b = data.upload(bytes, 16)?;
            (frame::VertexBuffer { gpu: b.gpu, size: a.cpu_bytes }, 0)
        } else if a.buffer_gpu != 0 && a.buffer_bytes != 0 {
            let size =
                u32::try_from(a.buffer_bytes).map_err(|_| FrameError::NotBuilt(NOT_BUILT_ATTRIBUTE_BUFFER_SIZE))?;
            (frame::VertexBuffer { gpu: a.buffer_gpu, size }, a.offset)
        } else {
            return Err(FrameError::NotBuilt(NOT_BUILT_ATTRIBUTE));
        };
        /* one element per `divisor` instances, 0 read as 1 (`GlesAttrib`);
         * the core hands every divisor over (`max_instance_divisor` is
         * `frame::MAX_INSTANCE_DIVISOR`, the u16's largest), which the frame
         * builds as Mesa's `1D POT Divisor` or `1D NPOT Divisor` */
        let instance_divisor = if a.per_instance != 0 { u32::from(a.divisor.max(1)) } else { 0 };
        out[rec] = frame::VertexAttribute {
            buffer,
            offset,
            stride: a.stride,
            components: u32::from(a.components),
            component,
            instance_divisor,
        };
    }
    Ok(n)
}

/// What an attribute's array is made of ([`V10_TABLE`]'s
/// `native_attrib_formats`); `None` for a format it does not name.
fn component_type(a: &GlesAttrib) -> Option<ComponentType> {
    let normalized = a.normalized != 0;
    Some(match a.format {
        GLES_ATTRIBF_FLOAT32 => ComponentType::Word32,
        GLES_ATTRIBF_HALF => ComponentType::Half,
        GLES_ATTRIBF_FIXED => ComponentType::Fixed,
        GLES_ATTRIBF_BYTE if normalized => ComponentType::Snorm8,
        GLES_ATTRIBF_UBYTE if normalized => ComponentType::Unorm8,
        GLES_ATTRIBF_SHORT if normalized => ComponentType::Snorm16,
        GLES_ATTRIBF_USHORT if normalized => ComponentType::Unorm16,
        GLES_ATTRIBF_BYTE | GLES_ATTRIBF_IBYTE => ComponentType::Sint8,
        GLES_ATTRIBF_UBYTE | GLES_ATTRIBF_IUBYTE => ComponentType::Uint8,
        GLES_ATTRIBF_SHORT | GLES_ATTRIBF_ISHORT => ComponentType::Sint16,
        GLES_ATTRIBF_USHORT | GLES_ATTRIBF_IUSHORT => ComponentType::Uint16,
        _ => return None,
    })
}

/// Mesa's current-value element: the first floats of `bytes` (at most four;
/// none for a location the core staged nothing for), the components it
/// leaves out GL's (0, 0, 0, 1), in four floats, as
/// `_mesa_draw_current_attrib` holds every generic attribute's current
/// value; RGBA32F at stride 0 from a 16-byte Buffer
/// (`panfrost_emit_vertex_buffers`, `panfrost_pack_attribute`, Mesa 26.2.1
/// pan_cmdstream.c:938-971, 4084-4117).
pub(super) fn current_value_element(bytes: &[u8], data: &mut Pool) -> Result<frame::VertexAttribute, FrameError> {
    let mut value = [0u8; 16];
    for (b, v) in value.as_chunks_mut::<4>().0.iter_mut().zip(INITIAL_CURRENT_VALUE) {
        *b = v.to_le_bytes();
    }
    let n = bytes.len().min(16);
    value[..n].copy_from_slice(&bytes[..n]);
    let b = data.upload(&value, 16)?;
    Ok(frame::VertexAttribute {
        buffer: frame::VertexBuffer { gpu: b.gpu, size: 16 },
        offset: 0,
        stride: 0,
        components: 4,
        component: Default::default(),
        instance_divisor: 0,
    })
}

/// A draw's two programs as the frame builder takes them, and the vertex
/// shader's (GL location, attribute record) pairs.
type Programs<'a> = ((ShaderInput<'a>, ShaderInput<'a>), &'a [(u8, u8)]);

/// The programs of a GL draw (or of the clear quad), from its shader records.
fn programs<'a>(d: &GlesDraw, metas: &'a mut Option<(StageMeta, StageMeta)>) -> Result<Programs<'a>, FrameError> {
    let (vm, fm) = metas.insert(stage_metas(d)?);
    // SAFETY: stage_metas found both records non-null; their code and
    // their records live in the compiler's keep arena while the program
    // holds them, which is past this draw.
    let (vc, fc, attrs) = unsafe {
        let attrs = MaliShader::of(&*d.vs).map_or(&[][..], |r| r.attributes);
        (program::code_bytes(&*d.vs)?, program::code_bytes(&*d.fs)?, attrs)
    };
    Ok((
        (
            ShaderInput { code: vc, meta: vm.meta(), tls_size: vm.tls_size() },
            ShaderInput { code: fc, meta: fm.meta(), tls_size: fm.tls_size() },
        ),
        attrs,
    ))
}

/* ---- depth/stencil buffers and planes ------------------------------------ */

/// Record what object `id`'s `aspect` plane holds. An undefined plane is
/// no entry. `Err` when every entry holds a plane GL keeps.
fn set_plane(
    g: &mut MaliState,
    id: u32,
    gen: u32,
    aspect: usize,
    plane: Plane,
    ds_id: u32,
    (w, h): (u32, u32),
) -> Result<(), ()> {
    let at = g.planes.iter().position(|p| p.id == id && p.aspect == aspect);
    if plane == Plane::UNDEFINED {
        if let Some(i) = at {
            g.planes[i] = NO_PLANE;
        }
        return Ok(());
    }
    let i = at.or_else(|| g.planes.iter().position(|p| p.id == 0)).ok_or(())?;
    g.planes[i] = PlaneEntry { id, gen, aspect, plane, ds_id, w, h };
    Ok(())
}

/// Where the plane of the object at attachment point `aspect` of `key`
/// starts in a frame.
fn start_of(g: &MaliState, key: &TargetKey, aspect: usize) -> Start {
    let (id, gen) = key.objects[aspect];
    if id == 0 {
        return Start::Absent;
    }
    let Some(e) = g.planes.iter().find(|p| p.id == id && p.aspect == aspect && p.gen == gen) else {
        return Start::Undefined;
    };
    match e.plane.cleared_value() {
        Some(v) => Start::Value(v),
        None if e.plane.is_live() && e.ds_id == key.ds_id => Start::Unloaded,
        None if e.plane.is_live() => Start::Elsewhere,
        None => Start::Undefined,
    }
}

/// The depth/stencil buffer of the attachment pair of `key`, made on first
/// use: `Err` is the draw's errno (`ds_retention`'s refusals, `-ENOMEM`).
fn zs_buffer(g: &mut MaliState, key: &TargetKey) -> Result<usize, Fail> {
    let planes = zs_sample_planes(g, key).unwrap_or(0);
    zs_buffer_of(g, key.ds_id, (key.ds_w, key.ds_h), planes, key.objects[0].0 | key.objects[1].0)
}

/// The bytes between the sample images of the depth/stencil buffer of a
/// 4x frame of `key` that keeps its depth and stencil samples: one image,
/// [`zs_pitch`] words a row, rounded up to 64 bytes (the frame's
/// [`frame::OpenFrame::zs_sample_planes`]). Every 4x frame with an
/// attachment does, as Mesa's multisampled depth/stencil of a 4x surface
/// keeps them, so that a frame after a flush starts from each sample's own
/// depth and stencil (dEQP-GLES2 multisample.stencil). None for a frame of
/// other than 4 samples, or when the per-sample Z/S preload programs did
/// not build at init (their line was logged): the buffer is then one image,
/// and a 4x frame keeps sample 0 alone.
fn zs_sample_planes(g: &MaliState, key: &TargetKey) -> Option<u32> {
    if key.samples != 4 || g.zs_sample_preload.iter().any(|p| p.n == 0) {
        return None;
    }
    let image = 4u32.checked_mul(zs_pitch(g, key.ds_w))?.checked_mul(key.ds_h)?;
    let stride = image.checked_next_multiple_of(64)?;
    stride.checked_mul(4)?;
    Some(stride)
}

/// Copy image 0 of a depth/stencil buffer of sample images
/// ([`ZsBuf::planes`]) into its other three, after the CPU wrote image 0:
/// each sample then holds what the CPU wrote, as each of a single image's
/// pixels is preloaded into all four samples. Nothing for a buffer of one
/// image. The caller waited for every frame (none writes the buffer).
fn spread_samples(z: &ZsBuf) {
    let image = z.words().saturating_mul(4);
    let stride = z.planes as usize;
    if stride == 0 || z.mem.cpu.is_null() || image > stride || 4 * stride > z.mem.size {
        return;
    }
    // SAFETY: a live, CPU-mapped allocation of at least four images
    // `stride` bytes apart (checked above), which no frame writes; image 0
    // and images 1..3 do not overlap (`image <= stride`).
    unsafe {
        let base = z.mem.cpu as *mut u8;
        for k in 1..4 {
            core::ptr::copy_nonoverlapping(base, base.add(k * stride), image);
        }
        osal::cache_flush(z.mem.cpu, 4 * stride);
    }
}

/// [`zs_buffer`] for pair `ds_id` of `ds_w` x `ds_h`, of one image
/// (`images` 0) or four `images` bytes apart ([`ZsBuf::planes`]), `who`
/// the object a refusal names.
fn zs_buffer_of(g: &mut MaliState, ds_id: u32, (ds_w, ds_h): (u32, u32), images: u32, who: u32) -> Result<usize, Fail> {
    if let Some(i) = g.zsbufs.iter().position(|z| z.ds_id == ds_id && z.w == ds_w && z.h == ds_h && z.planes == images)
    {
        return Ok(i);
    }
    let pitch = zs_pitch(g, ds_w);
    let bytes = if images == 0 { 4 * pitch as usize * ds_h as usize } else { 4 * images as usize };
    /* a free entry whose memory holds it, else one with none. An entry is
     * free when it holds nothing GL keeps (ds_retention): no live plane is
     * in its pair's buffer and the open frame does not use it, so a pair
     * whose objects are gone gives its buffer back */
    let open_pair = g.open.map(|o| o.key.ds_id);
    let planes = g.planes;
    let free = |z: &ZsBuf| {
        z.ds_id == 0 || (Some(z.ds_id) != open_pair && !planes.iter().any(|p| p.ds_id == z.ds_id && p.plane.is_live()))
    };
    let i = g
        .zsbufs
        .iter()
        .position(|z| free(z) && !z.mem.cpu.is_null() && z.mem.size >= bytes)
        .or_else(|| g.zsbufs.iter().position(|z| free(z) && z.mem.cpu.is_null()))
        .ok_or_else(|| Fail::Errno(ds_retention::refuse("mali", who, ds_retention::DS_SLOTS)))?;
    if g.zsbufs[i].mem.cpu.is_null() {
        let mut mem = OsalGpuMem::ZERO;
        if alloc(bytes, OSAL_MEM_DATA, &mut mem).is_err() {
            return Err(Fail::Errno(ds_retention::refuse_no_memory("mali", who, bytes)));
        }
        g.zsbufs[i].mem = mem;
    }
    /* the old pair, if the size changed, gives its entry up */
    for z in g.zsbufs.iter_mut().filter(|z| z.ds_id == ds_id) {
        z.ds_id = 0;
    }
    g.zsbufs[i] = ZsBuf { ds_id, w: ds_w, h: ds_h, pitch, planes: images, mem: g.zsbufs[i].mem };
    let held = g.zsbufs.iter().filter(|z| !free(z) || z.ds_id == ds_id).count();
    if held > g.zs_high_water {
        g.zs_high_water = held;
        glog!("mali: depth/stencil buffers: high-water {} of {}", held, ds_retention::DS_SLOTS);
    }
    ds_retention::admitted();
    Ok(i)
}

/// Write depth texels `t` (a draw's `GlesDraw::depth_texels`: the CPU wrote
/// the depth texture since its plane matched it) into the depth/stencil
/// buffer of `key`'s attachment pair, and record the depth plane as live
/// in it: the next frame of the pair preloads it (`Start::Unloaded`), so
/// the draw tests against the texels. No frame is open (the caller ended
/// it).
///
/// The layout is the one `mali_depth_resolve` reads, written the other
/// way: linear D24S8 at `ZsBuf::pitch` words a row, depth in the low 24 bits
/// ([`ds_retention::depth_unorm24`]), each word's stencil byte kept, row 0
/// at GL's y 0. Every submitted frame is waited for first: the pair may be
/// given a buffer whose earlier pair's frame is still writing it back
/// (`ZsBuf`: memory moves between pairs while frames are in flight).
///
/// `Err` is the draw's errno: the buffer's (`zs_buffer`), a wait that
/// failed, `-EINVAL` for a buffer shorter than `4 * pitch * h` bytes or with no
/// CPU view, or every plane entry holding a plane GL keeps.
fn seed_depth(g: &mut MaliState, key: &TargetKey, t: ds_retention::DepthTexels) -> Result<(), Fail> {
    let (id, gen) = key.objects[ds_retention::DEPTH];
    if let Err((rc, why)) = wait_all(g) {
        backend::note_work_lost(why, rc);
        return Err(Fail::Errno(rc));
    }
    let buf = zs_buffer(g, key)?;
    let z = g.zsbufs[buf];
    let bytes = z.words().saturating_mul(4);
    if z.mem.cpu.is_null() || bytes == 0 || bytes > z.mem.size {
        return Err(Fail::Errno(-EINVAL));
    }
    // SAFETY: a live, CPU-mapped allocation of at least `bytes` (checked
    // above), which no frame writes (every one was waited for, none open).
    let words = unsafe {
        osal::cache_invd(z.mem.cpu, bytes);
        core::slice::from_raw_parts_mut(z.mem.cpu as *mut u32, z.words())
    };
    let cols = (z.w as usize).min(t.w as usize);
    for (y, row) in words.chunks_exact_mut(z.pitch as usize).take(t.h as usize).enumerate() {
        for (x, w) in row[..cols].iter_mut().enumerate() {
            *w = (*w & 0xff00_0000) | t.unorm24(x as u32, y as u32);
        }
    }
    // SAFETY: the words just written, inside the allocation.
    unsafe { osal::cache_flush(z.mem.cpu, bytes) };
    spread_samples(&z);
    set_plane(g, id, gen, ds_retention::DEPTH, Plane::LIVE, key.ds_id, (key.ds_w, key.ds_h))
        .map_err(|()| Fail::Errno(ds_retention::refuse("mali", id, PLANES)))
}

/// Take plane `aspect` of the object at that attachment point of `key`,
/// which a past frame of another attachment pair drew (`Start::Elsewhere`:
/// the object is attached in two framebuffers, or the GL core named the pair
/// anew, as an orphaned renderbuffer's slot does), into this pair's buffer
/// `buf`, and record it live there: the frame then preloads it as any plane
/// its own pair drew (docs/notes/mali-zs-sharing.md).
///
/// Mesa keeps the depth and the stencil in the GL object's own resource, so
/// two framebuffers' batches name the same memory, and a batch that uses a
/// resource another batch wrote first submits that writer (Mesa 26.2.1,
/// src/gallium/drivers/panfrost/pan_job.c:41-52, 91, 243-265) and preloads what
/// it does not clear (pan_fb_preload.c:746-760). Here the memory is the
/// pair's ([`ZsBuf`]), so the plane moves to the pair that uses it: every
/// submitted frame is waited for (the writer and any frame still writing
/// this pair's buffer back, as [`seed_depth`] does), then the plane's bits
/// of each word are copied, the depth's low 24 or the stencil's high 8,
/// each word's other plane kept, over the rows and columns both buffers
/// have (the same linear D24S8 at `ZsBuf::pitch` words a row). The other pair's
/// buffer is left as it is: its entry no longer names the plane, so a later
/// frame of that pair takes the plane back the same way.
///
/// `Err`: [`NOT_BUILT_ZS_ELSEWHERE`] when no buffer holds the plane any more
/// (its pair's entry was given up), a wait's errno, `-EINVAL` for a buffer
/// shorter than its `4 * pitch * h` bytes or with no CPU view, or every plane
/// entry holding a plane GL keeps.
fn take_plane(g: &mut MaliState, key: &TargetKey, buf: usize, aspect: usize) -> Result<(), Fail> {
    let (id, gen) = key.objects[aspect];
    let from = g.planes.iter().find(|p| p.id == id && p.aspect == aspect && p.gen == gen && p.plane.is_live());
    let src = from
        .map(|p| p.ds_id)
        .filter(|&ds| ds != key.ds_id)
        .and_then(|ds| g.zsbufs.iter().position(|z| z.ds_id == ds && !z.mem.cpu.is_null()))
        .filter(|&s| s != buf)
        .ok_or(FrameError::NotBuilt(NOT_BUILT_ZS_ELSEWHERE))?;
    if let Err((rc, why)) = wait_all(g) {
        backend::note_work_lost(why, rc);
        return Err(Fail::Errno(rc));
    }
    let (s, d) = (g.zsbufs[src], g.zsbufs[buf]);
    let words = |z: &ZsBuf| z.words();
    for z in [&s, &d] {
        if z.mem.cpu.is_null() || words(z) == 0 || words(z).saturating_mul(4) > z.mem.size {
            return Err(Fail::Errno(-EINVAL));
        }
    }
    // SAFETY: two live, CPU-mapped allocations of different entries (`src`
    // is not `buf`), each of at least `4 * pitch * h` bytes (checked above),
    // which no frame writes: every submitted one was waited for, and the
    // open frame's write-back runs only after its submit.
    let (from, to) = unsafe {
        osal::cache_invd(s.mem.cpu, 4 * words(&s));
        osal::cache_invd(d.mem.cpu, 4 * words(&d));
        (
            core::slice::from_raw_parts(s.mem.cpu as *const u32, words(&s)),
            core::slice::from_raw_parts_mut(d.mem.cpu as *mut u32, words(&d)),
        )
    };
    let mask = if aspect == ds_retention::DEPTH { 0x00ff_ffff } else { 0xff00_0000 };
    let cols = (s.w as usize).min(d.w as usize);
    for (src_row, dst_row) in from.chunks_exact(s.pitch as usize).zip(to.chunks_exact_mut(d.pitch as usize)) {
        for (w, &v) in dst_row[..cols].iter_mut().zip(&src_row[..cols]) {
            *w = (*w & !mask) | (v & mask);
        }
    }
    // SAFETY: the words just written, inside the allocation.
    unsafe { osal::cache_flush(d.mem.cpu, 4 * words(&d)) };
    spread_samples(&d);
    set_plane(g, id, gen, aspect, Plane::LIVE, key.ds_id, (key.ds_w, key.ds_h))
        .map_err(|()| Fail::Errno(ds_retention::refuse("mali", id, PLANES)))
}

/* ---- the open frame ------------------------------------------------------ */

impl TargetKey {
    fn of(d: &GlesDraw, row_stride: u32, format: frame::TargetFormat) -> TargetKey {
        let mut more = [None; DRAW_TARGETS - 1];
        let mut more_ids = [(0, 0); DRAW_TARGETS - 1];
        /* a depth-only draw has no draw buffer */
        let lead = if d.target_gpu == 0 { 0 } else { d.targets[0].out_shift };
        let mut empty = ((1u32 << lead) - 1) as u8;
        let mut k = 0;
        for (i, t) in d.targets[..usize::from(d.num_targets).clamp(1, DRAW_TARGETS)].iter().enumerate().skip(1) {
            /* a GL_NONE draw buffer between targets: its slot is empty; the
             * GL core ends the list at the last target with memory */
            if t.gpu == 0 {
                empty |= 1 << (usize::from(lead) + i);
                continue;
            }
            /* `check` refused a format the frame does not render, and a
             * stride past 32 bits */
            let format = surface_format(t.format).unwrap_or(format);
            let row_stride = target_row_stride(d, i, format).unwrap_or(0);
            more[k] = Some(SampleKey { gpu: t.gpu, w: t.w, h: t.h, row_stride, format });
            more_ids[k] = (d.target_ids[i], d.target_gens[i]);
            k += 1;
        }
        /* a trailing GL_NONE draw buffer is no slot: its output goes past
         * the frame's slots, nowhere, as any output past them */
        empty &= ((1u32 << (usize::from(lead) + 1 + k)) - 1) as u8;
        TargetKey {
            gpu: d.target_gpu,
            w: d.target_w,
            h: d.target_h,
            row_stride,
            format,
            alpha_bits: d.target_alpha_bits,
            samples: d.samples.max(1),
            ds_id: d.ds_id,
            objects: [(d.depth_id, d.depth_gen), (d.stencil_id, d.stencil_gen)],
            ds_w: d.ds_w,
            ds_h: d.ds_h,
            more,
            id: d.target_id,
            gen: d.target_gen,
            more_ids,
            empty,
        }
    }

    /// Colour targets 1.. that are there, each with its layout and its
    /// sample store key ([`sample_id_of`]): `(k, layout, key)` for
    /// `more[k]`.
    fn more_keys(&self) -> impl Iterator<Item = (usize, SampleKey, (u64, u32))> + '_ {
        self.more
            .iter()
            .zip(&self.more_ids)
            .enumerate()
            .filter_map(|(k, (m, &(id, gen)))| m.map(|m| (k, m, sample_id_of(id, gen, m.gpu))))
    }

    /// Whether renderbuffer `id` is behind one of its colour targets.
    fn names_colour(&self, id: u32) -> bool {
        self.id == id || self.more_ids.iter().zip(&self.more).any(|(&(i, _), m)| m.is_some() && i == id)
    }

    fn has_zs(&self) -> bool {
        self.objects[0].0 != 0 || self.objects[1].0 != 0
    }

    /// Whether a colour target's rows share a byte with `[gpu, gpu + bytes)`.
    fn writes(&self, gpu: u64, bytes: u64) -> bool {
        core::iter::once(SampleKey::of(self)).chain(self.more.iter().flatten().copied()).any(|t| t.overlaps(gpu, bytes))
    }
}

/// The frame's colour targets 1.. ([`TargetKey::more`]) as the frame
/// builder takes them ([`frame::begin_frame_targets`]): at the draw's
/// sample count, each at its own row stride ([`target_row_stride`]).
/// Returns them and their count.
fn colour_targets(key: &TargetKey) -> ([frame::Target; DRAW_TARGETS - 1], usize) {
    let none =
        frame::Target { gpu: 0, width: 0, height: 0, row_stride: 0, format: frame::TargetFormat::Rgba8888, samples: 1 };
    let mut out = [none; DRAW_TARGETS - 1];
    let mut n = 0;
    for (o, m) in out.iter_mut().zip(key.more.iter().flatten()) {
        *o = frame::Target {
            gpu: m.gpu,
            width: m.w,
            height: m.h,
            row_stride: m.row_stride,
            format: m.format,
            samples: u32::from(key.samples),
        };
        n += 1;
    }
    (out, n)
}

/// The frame's empty render-target slots ([`frame::OpenFrame::empty_slots`])
/// for `key`: its GL_NONE draw buffers before the last target (bit s:
/// slot s).
fn empty_slots(key: &TargetKey) -> u8 {
    key.empty
}

/// The index in `MaliState::target_preload` of the program that draws back
/// every colour target of a frame for `key` with `n` targets 1..: their
/// slots (`frame::OpenFrame::slot_mask`), those of its slots that are not
/// empty.
fn every_slot(key: &TargetKey, n: usize) -> usize {
    let slots = n + 1 + key.empty.count_ones() as usize;
    ((1usize << slots) - 1) & !usize::from(key.empty)
}

/// The formats of the frame's colour targets in `reached` (bit k: target
/// k, [`TargetKey::more`]'s order after target 0 of `format`).
fn reached_formats(
    key: &TargetKey,
    format: frame::TargetFormat,
    reached: u8,
) -> impl Iterator<Item = frame::TargetFormat> + '_ {
    let formats = core::iter::once(format).chain(key.more.iter().flatten().map(|m| m.format));
    formats.enumerate().filter(move |&(k, _)| reached >> k & 1 != 0).map(|(_, f)| f)
}

/// A colour clear's draw buffers (`GlesDraw::clear_target_mask`, bit k:
/// `targets[k]`) as the frame's targets (bit k: target k, which counts
/// only those with memory, [`TargetKey::more`]): a GL_NONE draw buffer's
/// bit takes nothing.
fn dense_clear_mask(d: &GlesDraw, mask: u8) -> u8 {
    let n = usize::from(d.num_targets).clamp(1, DRAW_TARGETS);
    let stored = (0..n).filter(|&i| i == 0 || d.targets[i].gpu != 0);
    stored.enumerate().filter(|&(_, i)| mask >> i & 1 != 0).fold(0, |m, (k, _)| m | 1 << k)
}

/// The index in `MaliState::zs_preload` of the program that preloads the
/// depth (`z`), the stencil (`s`) or both; None for neither.
fn zs_variant(z: bool, s: bool) -> Option<usize> {
    match (z, s) {
        (true, false) => Some(0),
        (false, true) => Some(1),
        (true, true) => Some(2),
        (false, false) => None,
    }
}

/// A preload program in the frame's code arena, on 128 bytes as every
/// program starts. Returns its address.
fn upload_preload(code: &mut Arena, p: &PreloadProgram) -> Result<u64, FrameError> {
    let mut bytes = [0u8; 8 * PRELOAD_WORDS];
    for (k, w) in p.words[..p.n].iter().enumerate() {
        bytes[8 * k..8 * k + 8].copy_from_slice(&w.to_le_bytes());
    }
    Ok(code.upload(&bytes[..8 * p.n], 128)?.gpu)
}

/// Open a frame in the next slot for `target`: cleared to `clear`, or (None) starting from its
/// old image, which the colour preload program draws back.
///
/// A 4x frame keeps its samples in its target's slot of the sample store
/// ([`SampleMem`]) when it can ([`sample_store`]); it then starts from the
/// samples the slot holds, each drawn back by the per-sample preload, when
/// the slot holds some ([`msaa_hw::colour_preload_source`]), and otherwise
/// from the target's image in every sample.
///
/// A frame with no colour surface (`key.gpu` 0, a depth-only draw) has no
/// image to start from or keep: it is opened as Mesa's frame of no colour
/// buffer ([`frame::begin_frame_depth_only`]), whatever `clear` says.
fn open_frame(g: &mut MaliState, key: TargetKey, target: frame::Target, clear: Option<[f32; 4]>) -> Result<(), Fail> {
    let depth_only = key.gpu == 0;
    let clear = if depth_only { Some([0.0; 4]) } else { clear };
    let (more, n) = colour_targets(&key);
    /* a frame of several slots: several targets, or an empty slot before
     * target 0 */
    let several = n > 0 || key.empty != 0;
    if clear.is_none() && core::iter::once(&target).chain(&more[..n]).any(|m| m.format.is_integer()) {
        return Err(FrameError::NotBuilt(NOT_BUILT_INT_LOAD).into());
    }
    if clear.is_none() && several && target.samples != 1 {
        return Err(FrameError::NotBuilt(NOT_BUILT_TARGETS_PRELOAD).into());
    }
    /* the program that draws back every target: target 0's, or that of
     * every target of a frame of several slots, each at its slot (a whole
     * clear of some of them before any draw then takes them out,
     * [`start_clear`]) */
    let program = if several { g.target_preload[every_slot(&key, n)] } else { g.preload };
    if clear.is_none() && program.n == 0 {
        return Err(FrameError::NotBuilt(NOT_BUILT_PRELOAD_PROGRAM).into());
    }
    /* refused here, at the draw, rather than when the frame ends: each
     * target is read as a texture */
    let rows_ok = core::iter::once(&target).chain(&more[..n]).all(|m| m.row_stride.is_multiple_of(64));
    if clear.is_none() && !rows_ok {
        return Err(FrameError::NotBuilt(frame::NOT_BUILT_PRELOAD_STRIDE).into());
    }
    /* after the frames held in a slot's stream ([`Held`]), which the GPU
     * does not read before their submit; else in the next slot, from its
     * start */
    let (i, tops, cs_len) = match g.held {
        Some(h) => (h.slot, h.tops, h.words),
        None => {
            let i = g.next;
            if let Err((rc, why)) = wait_slot(g, i) {
                backend::note_work_lost(why, rc);
                return Err(Fail::Errno(rc));
            }
            (i, Tops::ZERO, 0)
        }
    };
    // SAFETY: the slot is free of the GPU since the wait above, or since
    // the wait before the first frame it holds.
    let (mut a, mut cs) = unsafe { slot_arenas(&g.slots[i], g.user_regs, tops, cs_len) }?;
    let mut f = if depth_only {
        V10::begin_frame_depth_only(&mut a.desc, &mut cs, &target)?
    } else {
        V10::begin_frame_slots(&mut a.desc, &mut cs, &target, clear, &more[..n], empty_slots(&key))?
    };
    f.alpha_bits = key.alpha_bits;
    let store = if target.samples == 4 && !depth_only {
        sample_store(g, SampleKey::of(&key), sample_id(&key), &target)
    } else {
        None
    };
    /* each of targets 1.. of a 4x frame of several keeps its samples in its
     * own slot; the frame starts cleared (`NOT_BUILT_TARGETS_PRELOAD`
     * above, and a clear of some of them before any draw changes only
     * their clear colours), so a slot is only written, never loaded */
    if target.samples == 4 {
        for (k, m, id) in key.more_keys() {
            if let Some((gpu, surface_stride, _)) = sample_store(g, m, id, &more[k]) {
                f.more_stores[k] = Some(frame::SampleStore { gpu, surface_stride, reload: false, resolve: false });
            }
        }
    }
    let mut kept = None;
    if store.is_some() || f.more_stores.iter().any(Option::is_some) {
        let bin = upload_preload(&mut a.code, &g.sample_preload)?;
        kept = Some(frame::FrameShader { binary: bin, preload: g.sample_preload.preload });
    }
    if let Some((gpu, surface_stride, needs_load)) = store {
        /* a whole clear loads nothing; otherwise the slot's samples when it
         * holds some, else the resolved target into every sample */
        let read = msaa_hw::colour_preload_source(clear.is_some(), Some(needs_load))
            .and_then(|src| msaa_hw::colour_preload(src, target.row_stride, target.height, false));
        let reload = read.is_some_and(|r| r.source_msaa == msaa_hw::MSAA_LAYERED && r.slice_stride == surface_stride);
        f.sample_store = Some(frame::SampleStore { gpu, surface_stride, reload, resolve: false });
        if reload {
            f.colour_preload = kept;
        }
    }
    if clear.is_none() && f.colour_preload.is_none() {
        let bin = upload_preload(&mut a.code, &program)?;
        f.colour_preload = Some(frame::FrameShader { binary: bin, preload: program.preload });
    }
    let clear = clear.unwrap_or([0.0; 4]);
    let zs = if key.has_zs() {
        Some(OpenZs { buf: usize::MAX, start: [start_of(g, &key, 0), start_of(g, &key, 1)], written: [false; 2] })
    } else {
        None
    };
    g.open =
        Some(OpenFrame { slot: i, tops: a.tops(), cs_len: cs.words().len(), frame: f, key, target, clear, zs, kept });
    frame_open_to_osal(true);
    Ok(())
}

/// A whole colour clear before any draw of the open frame: the start value
/// of the targets in `reached` (bit k: target k), each of which then
/// starts from `rgba` instead of its old image. A clear of every target is
/// the frame's start (nothing of the old images is kept, so nothing is
/// preloaded: `pan_preload_needed`, pan_fb_preload.c:746-760); one of some
/// targets of a frame of several (glClearBuffer of some draw buffers) sets
/// their clear colours alone (`fb->rts[k].clear_value`), and the colour
/// preload, if any, then draws back the others only, with the program of
/// their mask (`fb->rts[k].preload` off for a cleared target;
/// tools/mali/testdata/preload_mrt3_clear1.trace).
fn start_clear(g: &mut MaliState, reached: u8, rgba: [f32; 4]) -> Result<(), Fail> {
    let o = g.open.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    let n = o.frame.target_count() as usize;
    let every = ((1u32 << n) - 1) as u8;
    if reached & every == every {
        o.clear = rgba;
        o.frame.more_clears = [None; frame::MAX_COLOUR_TARGETS - 1];
        o.frame.colour_preload = None;
        return Ok(());
    }
    /* the targets not cleared now keep the colour they start from */
    let mut clear = o.clear;
    let mut more_clears = o.frame.more_clears;
    for c in more_clears.iter_mut().take(n - 1) {
        c.get_or_insert(clear);
    }
    for k in (0..n).filter(|k| reached >> k & 1 != 0) {
        match k {
            0 => clear = rgba,
            _ => more_clears[k - 1] = Some(rgba),
        }
    }
    let was = o.frame.preloaded();
    let kept = was & !reached;
    if kept != was && kept != 0 {
        /* the program of the targets still drawn back, into the frame's
         * code arena; refused, the frame is as it was */
        let program = g.target_preload[usize::from(o.frame.slot_mask(kept))];
        if program.n == 0 {
            return Err(FrameError::NotBuilt(NOT_BUILT_PRELOAD_PROGRAM).into());
        }
        with_open(g, |f, a, _| {
            let bin = upload_preload(&mut a.code, &program)?;
            f.colour_preload = Some(frame::FrameShader { binary: bin, preload: program.preload });
            f.preload_targets = kept;
            Ok(())
        })?;
    }
    let o = g.open.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    if kept == 0 {
        o.frame.colour_preload = None;
    }
    o.clear = clear;
    o.frame.more_clears = more_clears;
    Ok(())
}

/// End the open frame, if any, and submit it. A frame that cannot be ended
/// or submitted loses its draws (counted, [`FRAME_LOST`]).
fn end_open(g: &mut MaliState) -> i32 {
    if g.jm.is_some() {
        return jm_path::end_open(g);
    }
    if g.open.is_none() {
        /* the frames held ([`Held`]) go out once nothing holds them */
        let Some(h) = g.held.filter(|_| !g.hold) else {
            return 0;
        };
        g.held = None;
        let rc = submit_held(g, h);
        frame_open_to_osal(false);
        return rc;
    }
    let rc = submit_open(g);
    // submitted or lost: no kick being recorded reads what is freed from
    // now; held, its kick is still being recorded
    frame_open_to_osal(g.held.is_some());
    rc
}

/// [`end_open`]'s work on the open frame: its end is built into its slot's
/// stream, which is then submitted ([`submit_held`]) or, while
/// [`MaliState::hold`] is on, held for the next frame to go on in
/// ([`Held`]).
fn submit_open(g: &mut MaliState) -> i32 {
    let Some(mut o) = g.open.take() else {
        return 0;
    };
    let Some(ctx) = g.ctx else {
        return -ENODEV;
    };
    let lost = |rc: i32| {
        backend::note_work_lost(FRAME_LOST, rc);
        rc
    };
    let zs = match o.zs {
        Some(z) if o.frame.uses_zs => {
            let buf = &g.zsbufs[z.buf];
            /* a preloaded frame was never cleared: Mesa's batch clear
             * values stay 0 (the board's preload_zs.c dump: Z Clear 0, S
             * Clear 0) */
            let preloaded = o.frame.zs_preload.is_some();
            let value = |s: Start, default: u32| match s {
                Start::Value(v) => v,
                _ if preloaded => 0,
                _ => default,
            };
            /* a buffer of sample images keeps each sample of the 4x frame */
            o.frame.zs_sample_planes = (buf.planes != 0).then_some(buf.planes);
            Some(frame::ZsAttachment {
                gpu: buf.mem.gpu,
                row_stride: buf.row_stride(),
                clear_depth: f32::from_bits(value(z.start[0], 1.0f32.to_bits())),
                clear_stencil: value(z.start[1], 0) as u8,
            })
        }
        _ => None,
    };
    /* the draws' thread-local storage, in the slot's own buffer, before
     * the frame's end names it (Mesa allocates at the batch's submit) */
    if let Err(e) = thread_storage(g, &mut o) {
        return lost(frame_error(e));
    }
    let slot = g.slots[o.slot];
    /* no slot holds samples of a target this frame writes, until it is
     * submitted: its own slot, if it keeps its samples, then holds them */
    drop_samples(g, false, |h| o.key.writes(h.gpu, u64::from(h.row_stride) * u64::from(h.h)));
    // SAFETY: the open frame's slot, which the GPU does not read until the
    // submit below.
    let built = unsafe { slot_arenas(&slot, g.user_regs, o.tops, o.cs_len) }.and_then(|(mut a, mut cs)| {
        V10::end_frame(&mut o.frame, &mut a.desc, &mut cs, &ctx, &o.target, o.clear, zs)?;
        /* the kept samples averaged into the target, in the same kick: the
         * GL core reads the target once the kick completed */
        if let (Some(store), Some(p)) = (o.frame.sample_store, o.kept) {
            V10::resolve_frame(&mut a.desc, &mut cs, &ctx, &o.target, store, p)?;
        }
        /* and those of each of targets 1.. that keeps them, one resolve
         * frame a target, each averaging its own store into its memory */
        let (more, _) = colour_targets(&o.key);
        for (store, t) in o.frame.more_stores.iter().zip(&more) {
            if let (Some(store), Some(p)) = (*store, o.kept) {
                V10::resolve_frame(&mut a.desc, &mut cs, &ctx, t, store, p)?;
            }
        }
        Ok((a.tops(), cs.words().len()))
    });
    let (tops, words) = match built {
        Ok(t) => t,
        Err(e) => return lost(frame_error(e)),
    };
    /* the stream's first frame is the one held before this one, if any */
    let first = g.held.take().map_or(o, |h| h.first);
    let held = Held { slot: o.slot, tops, words, first };
    if g.hold {
        g.held = Some(held);
        return 0;
    }
    submit_held(g, held)
}

/// Submit the stream of the frames ended into a slot ([`Held`]; one frame,
/// unless [`MaliState::hold`] kept some): one kick. A stream that cannot be
/// submitted loses its draws (counted, [`FRAME_LOST`]).
fn submit_held(g: &mut MaliState, h: Held) -> i32 {
    let lost = |rc: i32| {
        backend::note_work_lost(FRAME_LOST, rc);
        rc
    };
    let (o, tops, words) = (h.first, h.tops, h.words);
    let slot = g.slots[h.slot];
    let used = [tops.desc, tops.data.tops[0], tops.code, tops.spds, 8 * words];
    if g.row_copies.is_power_of_two() && g.row_copies != g.row_copies_noted {
        g.row_copies_noted = g.row_copies;
        glog!("mali: draws that sampled a copy of an imported image's rows: {}", g.row_copies);
    }
    for (r, &(label, size, _)) in REGIONS.iter().enumerate() {
        /* the data region's line counts its grown chunks too */
        let (now, capacity) = match r {
            1 => (tops.data.used(), size + slot.data_chunks.iter().map(|m| m.size).sum::<usize>()),
            _ => (used[r], size),
        };
        note_high_water(&mut g.high_water[r], label, now, capacity);
        // SAFETY: the slot's buffer; `used` is within it.
        unsafe { osal::cache_flush(slot.mem[r].cpu, used[r]) };
    }
    note_table_marks(g);
    for (m, &n) in slot.data_chunks.iter().zip(&tops.data.tops[1..]) {
        if n != 0 {
            // SAFETY: a grown data chunk of the slot; its top is within it.
            unsafe { osal::cache_flush(m.cpu, n) };
        }
    }
    let fence = match submit(slot.mem[4].gpu, words) {
        Ok(f) => f,
        Err(rc) => return lost(rc),
    };
    g.kicks = kick_order::next(g.kicks);
    g.slots[h.slot].in_flight = Some(InFlight { kick: g.kicks, fence, wait_failed: false });
    g.next = (h.slot + 1) % SLOTS;
    if o.frame.sample_store.is_some() {
        if let Some(s) = g.samples.get(sample_id(&o.key).0).filter(|s| s.handle.key == SampleKey::of(&o.key)) {
            s.mark_stored();
        }
    }
    for (k, m, (id, _)) in o.key.more_keys() {
        if o.frame.more_stores[k].is_none() {
            continue;
        }
        if let Some(s) = g.samples.get(id).filter(|s| s.handle.key == m) {
            s.mark_stored();
        }
    }
    if let Some(z) = o.zs {
        note_planes(g, &o.key, &z);
    }
    0
}

/// What each plane of a submitted frame's attachment `z` holds after it:
/// drawn into, live; otherwise what it started from (a clear's value, or
/// nothing GL keeps).
fn note_planes(g: &mut MaliState, key: &TargetKey, z: &OpenZs) {
    for aspect in 0..2 {
        let (id, gen) = key.objects[aspect];
        let plane = match (z.written[aspect], z.start[aspect]) {
            (_, Start::Absent) | (false, Start::Elsewhere) => continue,
            (true, _) | (false, Start::Unloaded) => Plane::LIVE,
            (false, Start::Value(v)) => Plane::cleared(v),
            (false, Start::Undefined) => Plane::UNDEFINED,
        };
        if set_plane(g, id, gen, aspect, plane, key.ds_id, (key.ds_w, key.ds_h)).is_err() {
            /* the table is full of planes GL keeps: this one's contents are
             * in its buffer, but which frame may read them is no longer
             * known */
            glog_once!(
                "yakogl/mali: {} for object 0x{:x}: all {} plane entries hold contents GL keeps",
                ds_retention::REFUSED,
                id,
                PLANES
            );
        }
    }
}

/// Run `f` over the open frame's arenas and stream; a refusal or an error
/// puts every top back, so the frame is as it was.
fn with_open<R>(
    g: &mut MaliState,
    f: impl FnOnce(&mut frame::OpenFrame, &mut Arenas, &mut Stream) -> Result<R, FrameError>,
) -> Result<R, FrameError> {
    let o = g.open.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    let slot = g.slots[o.slot];
    // SAFETY: the open frame's slot: the GPU does not read it until it is
    // submitted.
    let (mut a, mut cs) = unsafe { slot_arenas(&slot, g.user_regs, o.tops, o.cs_len) }?;
    let mut fr = o.frame;
    match f(&mut fr, &mut a, &mut cs) {
        Ok(r) => {
            (o.tops, o.cs_len, o.frame) = (a.tops(), cs.words().len(), fr);
            Ok(r)
        }
        Err(e) => {
            a.rewind(o.tops);
            Err(e)
        }
    }
}

/// Add one GL draw (or a clear quad) to the open frame: its depth/stencil
/// needs first, then the draw. `prog` is [`programs`] of `d`, which the caller
/// makes once for the draw: a draw made again (below) takes the same.
fn add_to_open(
    g: &mut MaliState,
    d: &GlesDraw,
    prog: &Programs,
    ctx: &frame::Context,
    clock: &mut Option<Timer>,
) -> Result<(), Fail> {
    let &(shaders, vs_attributes) = prog;
    lap(clock, Step::BackRest);
    let zs = depth_stencil_state(d);
    let mut o = g.open.ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    /* the Z/S preload this draw starts, when it is the frame's first use of
     * an attachment a past frame drew */
    let mut zs_preload = None;
    if zs.uses_attachment() {
        let mut z = o.zs.ok_or(FrameError::Invalid(frame::INVALID_NO_ZS))?;
        /* the write-back writes both planes of the D24S8 buffer: neither may
         * hold contents the tile buffer did not load. A plane another pair's
         * buffer holds is copied into this pair's first, and is then
         * preloaded as any (`take_plane`) */
        if z.start.contains(&Start::Elsewhere) {
            if z.buf == usize::MAX {
                z.buf = zs_buffer(g, &o.key)?;
            }
            for aspect in 0..2 {
                if z.start[aspect] == Start::Elsewhere {
                    take_plane(g, &o.key, z.buf, aspect)?;
                    z.start[aspect] = Start::Unloaded;
                }
                /* each plane taken is recorded at once: its entry names
                 * this pair now, whatever the other plane does */
                o.zs = Some(z);
                if let Some(open) = g.open.as_mut() {
                    open.zs = o.zs;
                }
            }
        }
        if o.frame.zs_preload.is_none() {
            /* a plane a past frame drew is preloaded; one cleared for the
             * frame starts from its value, one GL keeps nothing of from
             * anything (Mesa preloads what the batch does not clear,
             * pan_fb_preload.c:746-760) */
            let [pz, ps] = z.start.map(|s| s == Start::Unloaded);
            if let Some(k) = zs_variant(pz, ps) {
                /* a buffer of sample images is read back a sample each */
                let programs = if zs_sample_planes(g, &o.key).is_some() { &g.zs_sample_preload } else { &g.zs_preload };
                if programs[k].n == 0 {
                    return Err(FrameError::NotBuilt(NOT_BUILT_ZS_PRELOAD).into());
                }
                let cleared = z.start.iter().any(|s| matches!(s, Start::Value(_)));
                zs_preload = Some((programs[k], pz, ps, cleared));
            }
        }
        if z.buf == usize::MAX {
            let buf = zs_buffer(g, &o.key)?;
            if let Some(oz) = g.open.as_mut().and_then(|o| o.zs.as_mut()) {
                oz.buf = buf;
            }
        }
    }
    /* a plane copied into this pair's buffer, and its wait, is here */
    lap(clock, Step::BackDs);
    let has_zs = o.zs.is_some();
    let target = o.target;
    /* `check` refused a handle past the counters */
    let occlusion = query_counter(g, d.occlusion_query);
    texture_ready(g, d)?;
    let mut room = core::mem::MaybeUninit::uninit();
    let views = depth_views(g, d, &o.key, &mut room)?;
    /* the wait for the kick that rendered a texture the draw copies is
     * here ([`texture_ready`]): the GL core and the other back ends count a
     * wait for a texture with the textures */
    lap(clock, Step::BackTextures);
    let copied = sampled_binds(d).any(|t| t.incomplete == 0 && needs_copy(t));
    /* the colour type the fragment program writes (Mesa's blend[0].type) */
    // SAFETY: `prog`'s maker found the fragment record non-null; it lives in
    // the compiler's keep arena past this draw.
    let colour_f16 = unsafe { MaliShader::of(&*d.fs) }.is_some_and(|r| r.colour_f16);
    let blend = draw_blend_shader(g, d, &target, colour_f16)?;
    let draw = |fr: &mut frame::OpenFrame, a: &mut Arenas, cs: &mut Stream| {
        /* with the draw, so that a refused draw leaves no preload behind */
        if let Some((p, z, s, cleared)) = zs_preload {
            let bin = upload_preload(&mut a.code, &p)?;
            fr.zs_preload = Some(frame::ZsPreload {
                shader: frame::FrameShader { binary: bin, preload: p.preload },
                z,
                s,
                cleared,
            });
        }
        /* the blend shader in the frame's code arena, with the draw: in
         * the fragment program's 4 GiB window, as the descriptor holds the
         * low 32 bits of its address */
        let blend_shader = match &blend {
            Some(b) => {
                let words = b.words();
                let mut bytes = [0u8; 8 * BLEND_SHADER_WORDS];
                for (k, w) in words.iter().enumerate() {
                    bytes[8 * k..8 * k + 8].copy_from_slice(&w.to_le_bytes());
                }
                Some(a.code.upload(&bytes[..8 * words.len()], 128)?.gpu)
            }
            None => None,
        };
        lap(clock, Step::BackFrame);
        add_gl_draw(fr, d, shaders, vs_attributes, ctx, &target, has_zs, occlusion, blend_shader, views, a, cs, clock)
    };
    let added = with_open(g, draw);
    /* the descriptors and the jobs, written out ([`Arenas::tops`]) */
    lap(clock, Step::BackEmit);
    match added {
        Ok(()) => {
            if copied {
                g.row_copies = g.row_copies.saturating_add(1);
            }
        }
        /* the draw's data does not fit the frame's data chunks: the pool
         * grows by one that holds the block, and the draw is made again
         * (every block of the frame stays where it is) */
        Err(FrameError::Arena(ArenaError::Full { label, need, align, .. }))
            if label == REGIONS[1].0 && grow_data(g, need, align) =>
        {
            lap(clock, Step::BackFrame);
            return add_to_open(g, d, prog, ctx, clock);
        }
        /* the frame's room is spent by its earlier draws: submit it and go
         * on in a second frame that starts from its image (the colour
         * preload); a draw that does not fit an empty frame is refused as
         * it is */
        Err(e) if o.frame.draws > 0 && no_room(&e) => {
            let rc = end_open(g);
            if rc != 0 {
                return Err(Fail::Errno(rc));
            }
            open_frame(g, o.key, target, None)?;
            lap(clock, Step::BackFrame);
            return add_to_open(g, d, prog, ctx, clock);
        }
        Err(e) => return Err(e.into()),
    }
    if let Some(z) = g.open.as_mut().and_then(|o| o.zs.as_mut()) {
        let w = writes(&zs);
        z.written = [z.written[0] || w[0], z.written[1] || w[1]];
    }
    Ok(())
}

/// Grow the open frame's data pool by a chunk that holds a block of `need`
/// bytes aligned to `align`: `ALIGN_POT(MAX2(slab_size, sz), 4096)` bytes,
/// as Mesa's pool takes a new BO (pan_mempool.c:162-164), the first data
/// chunk's size the slab. It takes the first place after the frame's
/// current chunk that has no chunk, or one smaller than that, which is then
/// given back: the places after the current chunk hold nothing of the frame
/// (the draw that did not fit was undone), and the GPU does not read the
/// open frame's slot. False when every place holds a chunk at least that
/// big (the frame's room is spent, [`no_room`]) or the OSAL gave no memory
/// (its line is logged by [`alloc`]).
fn grow_data(g: &mut MaliState, need: usize, align: u64) -> bool {
    let Some(o) = g.open else { return false };
    grow_chunks(
        &mut g.slots[o.slot].data_chunks,
        o.tops.data.chunk,
        "data",
        DATA_BYTES,
        need,
        align,
        o.frame.draws == 0,
    )
}

/// Grow a pool whose first chunk is its slot's region and whose later ones
/// are `chunks` (`chunks[k]` is the pool's chunk `k + 1`) by a chunk that
/// holds a block of `need` bytes aligned to `align`, the pool bumping chunk
/// `cur`: `ALIGN_POT(MAX2(slab, sz), 4096)` bytes ([`grow_data`]'s rule,
/// the pool's own slab), in the first place after `cur` that has no chunk
/// or one smaller than that. False when every place holds one at least
/// that big or the OSAL gave no memory. A frame with earlier draws is then
/// submitted and the draw goes on in the next; for the `first` draw of a
/// frame there is no such way out, and Mesa's pool has no most chunks, so
/// its slab is twice as big in each place as in the one before: what one
/// draw copies is not limited by [`POOL_CHUNKS`] (eight 3D textures of
/// 32x32x32 float texels, dEQP-GLES3 texture.units.8_units.only_3d).
fn grow_chunks(
    chunks: &mut [OsalGpuMem; POOL_CHUNKS - 1],
    cur: usize,
    label: &str,
    slab: usize,
    need: usize,
    align: u64,
    first: bool,
) -> bool {
    let len = usize::try_from(align)
        .ok()
        .and_then(|a| need.checked_add(a - 1))
        .and_then(|n| n.max(slab).checked_next_multiple_of(4096));
    let Some(len) = len else { return false };
    let len_at = |k: usize| if first { len.max(slab << k) } else { len };
    let place = chunks.iter_mut().enumerate().skip(cur).find(|(k, m)| m.cpu.is_null() || m.size < len_at(*k));
    let Some((k, m)) = place else { return false };
    let len = len_at(k);
    osal::gpu_free(m);
    if alloc(len, OSAL_MEM_DATA, m).is_err() {
        osal::gpu_free(m);
        return false;
    }
    glog!("mali arena '{}': a chunk of {} bytes for a block of {}", label, m.size, need);
    true
}

/// The open frame's thread-local storage (`frame::alloc_thread_storage`,
/// Mesa's `panfrost_batch_get_scratchpad` at the batch's submit): nothing
/// for a frame whose programs use none, which ends exactly as before.
/// Otherwise the slot's buffer ([`Slot::tls`]), made or grown to the
/// frame's [`frame::tls_total_bytes`] for the GPU's thread counts and a
/// page more (the storage is 4096-aligned in it), becomes the frame's.
/// The slot is the open frame's, which the GPU does not read, and its
/// earlier frames completed before it opened, so its buffer can be given
/// back and made again.
fn thread_storage(g: &mut MaliState, o: &mut OpenFrame) -> Result<(), FrameError> {
    let need = o.frame.tls_size;
    if need == 0 {
        return Ok(());
    }
    let threads = g.threads.ok_or(FrameError::NotBuilt(NOT_BUILT_THREAD_COUNTS))?;
    let bytes = V10::tls_total_bytes(need, threads)
        .and_then(|b| b.checked_add(4096))
        .ok_or(FrameError::NotBuilt(frame::NOT_BUILT_TLS_SIZE))?;
    let m = &mut g.slots[o.slot].tls;
    if m.cpu.is_null() || m.size < bytes {
        osal::gpu_free(m);
        if alloc(bytes, OSAL_MEM_DATA, m).is_err() {
            osal::gpu_free(m);
            return Err(FrameError::NotBuilt(frame::NOT_BUILT_TLS_SIZE));
        }
        glog!("mali: thread-local storage of {} bytes ({} a thread)", m.size, need);
    }
    // SAFETY: the slot's own buffer, which the GPU does not read (above).
    let mut arena = Arena::new("tls", m.gpu, unsafe { bytes_of(m) })?;
    V10::alloc_thread_storage(&mut o.frame, &mut arena, threads)
}

/// Whether a draw failed only for the open frame's room: an arena or the
/// stream full, as the frame builder or a program upload reports it.
fn no_room(e: &FrameError) -> bool {
    matches!(
        e,
        FrameError::NotBuilt(frame::NOT_BUILT_FRAME_ROOM)
            | FrameError::Arena(crate::mali::arena::ArenaError::Full { .. })
            | FrameError::Cs(crate::mali::cs::CsError::StreamFull { .. })
    )
}

/// Record one draw's or clear's part of the open frame (see the module
/// documentation), untimed.
fn record_in(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    record_timed(g, d, &mut None)
}

/// [`record_in`], its parts timed under their steps on `clock`.
fn record_timed(g: &mut MaliState, d: &GlesDraw, clock: &mut Option<Timer>) -> Result<(), Fail> {
    check(d)?;
    /* a draw's programs are checked before the frame is touched; a clear
     * has none */
    let mut metas = None;
    let drawn = if d.index_count != 0 { Some(programs(d, &mut metas)?) } else { None };
    /* a program that uses thread-local storage needs the GPU's thread counts
     * to size it at the frame's end */
    if drawn.as_ref().is_some_and(|((v, f), _)| v.tls_size.max(f.tls_size) != 0) && g.threads.is_none() {
        return Err(Fail::Frame(FrameError::NotBuilt(NOT_BUILT_THREAD_COUNTS)));
    }
    let Some(ctx) = g.ctx.filter(|_| g.up) else {
        glog_once!("{}", NO_MALI_OSAL);
        return Err(Fail::Errno(-ENODEV));
    };
    /* a depth-only draw's frame has no colour surface: its target is the
     * depth/stencil size at no address, no row stride, and RGBA8, the
     * format of Mesa's dummy render target (`frame::begin_frame_depth_only`) */
    let no_colour = depth_only(d);
    let format = if no_colour { frame::TargetFormat::Rgba8888 } else { target_format(d)? };
    let row_stride = if no_colour { 0 } else { target_row_stride(d, 0, format)? };
    let key = TargetKey::of(d, row_stride, format);
    lap(clock, Step::BackRest);
    /* ending a frame and opening the next, with the wait for the slot it
     * takes, are BackFrame, as the other back ends' submits and their waits
     * are: the lap after the frame is opened below */
    if g.open.is_some_and(|o| o.key != key) {
        let rc = end_open(g);
        if rc != 0 {
            return Err(Fail::Errno(rc));
        }
    }
    /* depth texels the CPU wrote go into the buffer before a frame
     * preloads it: the frame open now (if any) ends first */
    // SAFETY: the GL core's contract for the draw it hands over.
    if let Some(t) = unsafe { ds_retention::DepthTexels::of(d) } {
        let rc = end_open(g);
        if rc != 0 {
            return Err(Fail::Errno(rc));
        }
        lap(clock, Step::BackFrame);
        /* waits for every frame: the depth buffer's own wait, so BackDs,
         * where the PowerVR and the GC7000 wait for theirs */
        seed_depth(g, &key, t)?;
        lap(clock, Step::BackDs);
    }
    /* the clear's parts: a whole one is a start value while nothing of the
     * frame has used its buffer; any other is drawn */
    /* with no colour surface there is no colour to clear (the GL core sends
     * none, `do_clear` off) */
    /* the targets a colour clear reaches: every one, or in a frame of
     * several those of the draw buffers a glClearBuffer names (bit k:
     * target k) */
    let every = ((1u32 << (1 + key.more.iter().flatten().count())) - 1) as u8;
    let reached = match d.clear_target_mask {
        0 => every,
        _ if key.more[0].is_none() => every,
        m => dense_clear_mask(d, m) & every,
    };
    let do_clear = d.do_clear && !no_colour && reached != 0;
    let colour_whole = do_clear && !d.clear_quad && colour_clear_mask(d) == 0xf;
    let ds_whole = [d.do_clear_depth && !d.clear_quad, d.do_clear_stencil && !d.clear_quad];
    let values = [d.clear_depth.to_bits(), u32::from(d.clear_stencil)];
    let mut quad = QuadBuffers { colour: false, depth: false, stencil: false };
    if let Some(draws) = g.open.as_ref().map(|o| o.frame.draws) {
        if do_clear {
            if colour_whole && draws == 0 {
                start_clear(g, reached, d.clear_rgba)?;
            } else {
                quad.colour = true;
            }
        }
    } else if colour_whole && reached != every {
        /* a glClearBuffer of some draw buffers opens the frame: the
         * others start from their old images */
        let target = frame::Target {
            gpu: d.target_gpu,
            width: d.target_w,
            height: d.target_h,
            row_stride,
            format,
            samples: u32::from(d.samples.max(1)),
        };
        open_frame(g, key, target, None)?;
        start_clear(g, reached, d.clear_rgba)?;
    } else if colour_whole {
        let target = frame::Target {
            gpu: d.target_gpu,
            width: d.target_w,
            height: d.target_h,
            row_stride,
            format,
            /* `GlesDraw::samples` is 1 or 4; GlesDraw::ZERO's 0 is single
             * sampled, as every backend reads it */
            samples: u32::from(d.samples.max(1)),
        };
        open_frame(g, key, target, Some(d.clear_rgba))?;
    } else if d.index_count == 0 && !do_clear && !d.clear_quad {
        /* a whole depth/stencil clear and no frame: the plane's value */
        for (aspect, whole) in ds_whole.iter().enumerate() {
            let (id, gen) = key.objects[aspect];
            let size = (key.ds_w, key.ds_h);
            if *whole && id != 0 && set_plane(g, id, gen, aspect, Plane::cleared(values[aspect]), 0, size).is_err() {
                return Err(Fail::Errno(ds_retention::refuse("mali", id, PLANES)));
            }
        }
        return Ok(());
    } else {
        /* no whole colour clear: the frame starts from the old image (Mesa's
         * preload, pan_fb_preload.c), and a part clear is drawn into it */
        let target = frame::Target {
            gpu: d.target_gpu,
            width: d.target_w,
            height: d.target_h,
            row_stride,
            format,
            samples: u32::from(d.samples.max(1)),
        };
        open_frame(g, key, target, None)?;
        /* `do_clear` says whether the colour is cleared; `clear_quad` only
         * says how. A scissored depth or stencil clear that opens the frame
         * (one the GL core held past the frame of its draw, e.g. across
         * glDeleteRenderbuffers) writes no colour: its quad has colour
         * writes off, as st_cb_clear.c's blend state leaves every colormask
         * 0 when the quad clears no colour buffer (Mesa 26.2.1,
         * src/mesa/state_tracker/st_cb_clear.c:224-240) */
        quad.colour = !no_colour && d.do_clear;
    }
    /* the frame, opened above if the draw had none; the clear and the
     * depth/stencil that follow are BackDs */
    lap(clock, Step::BackFrame);
    /* the clear quad's program writes an fp32 colour, into every target
     * it reaches (the others' blends are off, [`clear_quad_draw`]) */
    if quad.colour && reached_formats(&key, format, reached).any(frame::TargetFormat::is_integer) {
        return Err(FrameError::NotBuilt(NOT_BUILT_INT_LOAD).into());
    }
    /* a frame of several slots: the clear program of its slot count, one
     * output a slot (with no such program, the one-output program would
     * write target 0 only, into slot 0, which is empty while draw buffer 0
     * is GL_NONE) */
    let slots = 1 + key.more.iter().flatten().count() + key.empty.count_ones() as usize;
    let mrt_program = (quad.colour && slots > 1).then(|| g.clear_programs_mrt[slots - 2]);
    if mrt_program.is_some_and(|p| !p.built) {
        let why = if key.empty & 1 != 0 { NOT_BUILT_SHIFTED_CLEAR } else { NOT_BUILT_TARGETS_CLEAR };
        return Err(FrameError::NotBuilt(why).into());
    }
    let o = g.open.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    for aspect in 0..2 {
        let cleared = [d.do_clear_depth, d.do_clear_stencil][aspect];
        let Some(z) = o.zs.as_mut().filter(|_| cleared && o.key.objects[aspect].0 != 0) else {
            continue;
        };
        if ds_whole[aspect] && !o.frame.uses_zs {
            z.start[aspect] = Start::Value(values[aspect]);
        } else if aspect == 0 {
            quad.depth = true;
        } else {
            quad.stencil = true;
        }
    }
    if quad.colour || quad.depth || quad.stencil {
        if !g.clear_program.built {
            return Err(FrameError::NotBuilt(NOT_BUILT_CLEAR_PROGRAM).into());
        }
        let vertices = clear_quad_vertices(d.clear_depth);
        let colour = d.clear_rgba;
        let p = mrt_program.unwrap_or(g.clear_program);
        let q = clear_quad_draw(d, quad, &p, &vertices, &colour);
        let mut quad_metas = None;
        add_to_open(g, &q, &programs(&q, &mut quad_metas)?, &ctx, clock)?;
    }
    if let Some(prog) = &drawn {
        add_to_open(g, d, prog, &ctx, clock)?;
    }
    Ok(())
}

/// Record one draw's or clear's part of the open frame (see
/// [`crate::backend::draw`] for the contract).
///
/// # Safety
/// `draw` is null or points at a valid `GlesDraw`.
pub unsafe extern "C" fn mali_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the caller's contract: null or a valid draw.
    let Some(d) = (unsafe { draw.as_ref() }) else {
        return -EINVAL;
    };
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    let recorded = if g.jm.is_some() {
        let mut clock = Timer::start();
        let r = jm_path::record_in(g, d);
        /* what `programs::draw` did not count under its own steps */
        clock.lap(Step::BackDs);
        r
    } else {
        let mut clock = Some(Timer::start());
        let r = record_timed(g, d, &mut clock);
        /* what no lap above named */
        lap(&mut clock, Step::BackRest);
        r
    };
    match recorded {
        Ok(()) => {
            LAST_REFUSAL.store(0, Ordering::Relaxed);
            0
        }
        Err(f) => fail_errno(f),
    }
}

/// Submit the open frame.
pub extern "C" fn mali_flush() -> i32 {
    // SAFETY: as in `mali_init`.
    end_open(unsafe { STATE.get() })
}

/// Submit the open frame and wait for every submitted one.
pub extern "C" fn mali_finish() -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    let rc = end_open(g);
    let waited = wait_all(g).err().map_or(0, |(rc, _)| rc);
    if rc != 0 {
        rc
    } else {
        waited
    }
}

/// Wait for the frame before the last submitted one.
pub extern "C" fn mali_finish_previous() -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    /* `next` is the slot after the last submitted one, which with two slots
     * is the one before it (or the open frame's, which holds nothing in
     * flight) */
    let i = g.next;
    wait_slot(g, i).err().map_or(0, |(rc, _)| rc)
}

/// Wait until kick `id` has completed, submitting nothing recorded after
/// it (`YakoglBackend::wait_kick`: the sync waits, and a window swap's wait
/// for its previous frame). The open frame's kick is submitted first. The
/// GPU runs the kicks in order, so the slots holding `id` and the kicks
/// before it are waited for, oldest first, and a slot holding a later kick
/// keeps running. A kick no slot holds was waited for when its slot was
/// taken again. Returns 0 or the first wait's error, as [`mali_finish`].
pub extern "C" fn mali_wait_kick(id: u32) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if id == 0 {
        return 0;
    }
    if kick_order::is_recording(id, g.kicks) {
        let rc = end_open(g);
        if rc != 0 {
            return rc;
        }
    }
    let mut first = 0;
    for i in oldest_first(g) {
        if !g.slots[i].in_flight.is_some_and(|f| kick_order::at_or_before(f.kick, id)) {
            continue;
        }
        let rc = wait_slot(g, i).err().map_or(0, |(rc, _)| rc);
        if first == 0 {
            first = rc;
        }
    }
    first
}

/// The kick being recorded: the open frame, or the next one (each frame is
/// one kick).
pub extern "C" fn mali_kick_id() -> u32 {
    // SAFETY: as in `mali_init`.
    kick_order::next(unsafe { STATE.get() }.kicks)
}

/// A test's counter, `last` the last kick submitted (nothing in flight and no
/// frame open).
#[cfg(feature = "host-test")]
pub fn set_last_kick(last: u32) {
    // SAFETY: as in `mali_init`.
    unsafe { STATE.get() }.kicks = last;
}

/// Whether kick `id` may still be running or is not submitted yet: the
/// kick being recorded, or one at or after a kick a slot holds that has not
/// completed (the kicks complete in order, and the GL core's id of the last
/// kick, `kick_id() - 1`, is 1 for `u32::MAX`: [`kick_order`]). A kick whose
/// slot was reused was waited for.
pub extern "C" fn mali_kick_pending(id: u32) -> bool {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if id == 0 {
        return false;
    }
    if kick_order::is_recording(id, g.kicks) {
        return true;
    }
    g.slots
        .iter()
        .filter_map(|s| s.in_flight)
        .any(|f| kick_order::at_or_before(f.kick, id) && completed().is_none_or(|c| c < f.fence))
}

/// Kicks submitted and waits made, for the GL core's counters.
///
/// # Safety
/// Each pointer is null or writable.
pub unsafe extern "C" fn mali_counters(kicks: *mut u32, waits: *mut u32) {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    // SAFETY: the caller's contract.
    unsafe {
        if let Some(k) = kicks.as_mut() {
            *k = g.kicks;
        }
        if let Some(w) = waits.as_mut() {
            *w = g.waits;
        }
    }
}

/// End the open frame so that its draws run: the GL core is about to free
/// something it draws into. The memory itself is the OSAL's to keep until
/// the kick that may read it has completed (`gpu_free`'s contract,
/// include/gles_osal.h; tools/mali/panthor's OSAL holds it to the kick
/// being recorded, as zephyr.c does), so nothing is waited for here, as
/// the V3D and the PowerVR do not wait (`v3d_attachment_gone`,
/// `pvr_backend_attachment_gone`). A frame that cannot be ended is lost
/// work (counted in `end_open`) and logged.
fn end_open_for(g: &mut MaliState, why: &str) {
    let rc = end_open(g);
    if rc != 0 {
        glog_once!("mali: the open frame did not submit before {} ({})", why, rc);
    }
}

/// A depth or stencil object is gone (deleted and held by no framebuffer,
/// or its storage specified again): its planes hold nothing GL keeps
/// (`ds_retention`). An open frame that uses it is ended first, so its
/// draws run and its planes are recorded before they are forgotten. The
/// same id names a colour renderbuffer (`GlesDraw::target_id`): the slot
/// of the sample store kept for it is freed ([`sample_store`]).
pub extern "C" fn mali_attachment_gone(id: u32) {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if id == 0 {
        return;
    }
    let surface = |h: &SampleKey| crate::gl::context::ds_window_id(h.gpu) == id;
    let open_surface = g.open.is_some_and(|o| o.kept.is_some() && surface(&SampleKey::of(&o.key)));
    if g.open.is_some_and(|o| o.key.objects.iter().any(|&(obj, _)| obj == id)) {
        end_open_for(g, "its depth/stencil object went");
    } else if open_surface {
        end_open_for(g, "its surface went");
    }
    /* a surface going names its own depth/stencil, `0x8000_0000 | page`
     * of its colour buffer (`backend::attachment_gone`): its samples go too
     * (a surface's memory EGL frees without `texture_released`) */
    drop_samples(g, true, surface);
    /* a colour renderbuffer going (`ds_object_id(serial, false)`, the
     * `GlesDraw::target_id` form) frees its slot: an open frame that keeps
     * its samples is ended first, so that its draws run into the slot before
     * it goes (the OSAL keeps the memory until that kick completed) */
    if g.open.is_some_and(|o| o.kept.is_some() && o.key.names_colour(id)) {
        end_open_for(g, "its renderbuffer went");
    }
    g.samples.gone(u64::from(id), free_sample_mem);
    for p in g.planes.iter_mut().filter(|p| p.id == id) {
        *p = NO_PLANE;
    }
}

/// Write the depth plane of GL object `id` (a depth texture) into `w` x `h`
/// floats at `dst`, `pitch` a row (`YakoglBackend::depth_resolve`; the GL
/// core calls it before a draw samples the texture or the CPU writes it,
/// after every kick that rendered the depth completed).
///
/// The plane is in the buffer of the attachment pair whose frame last drew
/// it (`PlaneEntry::ds_id`, its `ZsBuf`): the frame's Z/S write-back,
/// linear D24S8 at `ZsBuf::pitch` words a row, the depth in the low 24 bits of
/// each word and the stencil in the high byte (`frame::ZsAttachment`;
/// Mesa's buffer for case 169 has the same layout, `ZS Write Format: D24S8`,
/// `Row Stride: 256` for 64 wide, row 0 holding GL's bottom row,
/// 0dce654a8:tools/mali/board-ref/2026-10-20-mesa-refs/mesa/mesa-dstex.pandecode:3672-3690 and
/// 4963-4981; docs/notes/mali-texture-refusals.md (c)). The frame renders a
/// texture target unflipped, so buffer row `y` is texel row `y`. Each word
/// goes through [`ds_retention::unorm24_depth`]; a plane that holds a whole
/// clear only is that value everywhere; texels past the buffer are left.
/// The CPU's view is invalidated first (the GPU wrote the buffer).
///
/// 1 when nothing is held for `id` (never drawn, undefined, or drawn into a
/// buffer since given to another pair: the texels stay as they were);
/// -EBUSY when the open frame still draws into it (the GL core submits and
/// waits first, so this is a defect check); -EINVAL for a buffer shorter
/// than its pair's `4 * pitch * h` bytes. No sample count is involved: a depth
/// texture is a single-sampled attachment, and the 4x frame's Z/S is
/// written back averaged into the same single-sampled layout.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
pub unsafe extern "C" fn mali_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up || id == 0 || dst.is_null() || w > pitch {
        return 1;
    }
    if g.open.is_some_and(|o| o.key.objects[ds_retention::DEPTH].0 == id) {
        return -EBUSY;
    }
    let Some(e) = g.planes.iter().find(|p| p.id == id && p.aspect == ds_retention::DEPTH) else {
        return 1;
    };
    if let Some(v) = e.plane.cleared_value() {
        // SAFETY: the caller's contract.
        unsafe { ds_retention::write_depth_texels(dst, w, h, pitch, |_, _| Some(f32::from_bits(v))) };
        return 0;
    }
    if !e.plane.is_live() {
        return 1;
    }
    let Some(z) = g.zsbufs.iter().find(|z| z.ds_id == e.ds_id && !z.mem.cpu.is_null()) else {
        return 1;
    };
    let (zw, zh, zp) = (z.w as usize, z.h as usize, z.pitch as usize);
    let bytes = z.words().saturating_mul(4);
    if bytes == 0 || bytes > z.mem.size {
        return -EINVAL;
    }
    // SAFETY: a live, CPU-mapped allocation of at least `bytes` (checked
    // above), which no pending kick writes (the GL core waited).
    let words = unsafe {
        osal::cache_invd(z.mem.cpu, bytes);
        core::slice::from_raw_parts(z.mem.cpu as *const u32, z.words())
    };
    // SAFETY: the caller's contract.
    unsafe {
        ds_retention::write_depth_texels(dst, w, h, pitch, |x, y| {
            ((x as usize) < zw && (y as usize) < zh)
                .then(|| ds_retention::unorm24_depth(words[y as usize * zp + x as usize]))
        })
    };
    0
}

/// Write the stencil plane of GL object `id` into `w` x `h` bytes at `dst`,
/// `pitch` a row (`YakoglBackend::stencil_resolve`), as [`mali_depth_resolve`]
/// writes the depth: from the buffer of the attachment pair that holds the
/// plane (`PlaneEntry::ds_id`, its `ZsBuf`), the stencil being the high byte
/// of each linear D24S8 word (`(word >> 24) as u8`), buffer row `y` at GL's
/// row `y`; a plane that holds a whole clear only is that value everywhere;
/// bytes past the buffer are left. The return codes are
/// [`mali_depth_resolve`]'s: 1 when nothing is held for `id`, -EBUSY when
/// the open frame still draws into it, -EINVAL for a short buffer. The 4x
/// frame's Z/S write-back keeps sample 0 (`ZS.MSAA` SINGLE, mali-zs-sample0),
/// so a 4x stencil resolves to sample 0 of each pixel.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` bytes, `w <= pitch`.
pub unsafe extern "C" fn mali_stencil_resolve(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up || id == 0 || dst.is_null() || w > pitch {
        return 1;
    }
    if g.open.is_some_and(|o| o.key.objects[ds_retention::STENCIL].0 == id) {
        return -EBUSY;
    }
    let Some(e) = g.planes.iter().find(|p| p.id == id && p.aspect == ds_retention::STENCIL) else {
        return 1;
    };
    if !e.plane.is_live() && e.plane.cleared_value().is_none() {
        return 1;
    }
    if w == 0 || h == 0 {
        return 0;
    }
    let len = (h as usize - 1) * pitch as usize + w as usize;
    if let Some(v) = e.plane.cleared_value() {
        // SAFETY: the caller's contract: `h` rows of `pitch` bytes, the
        // last one `w` long at least.
        let out = unsafe { core::slice::from_raw_parts_mut(dst, len) };
        ds_retention::fill_stencil_rows(out, w, h, pitch, v as u8);
        return 0;
    }
    let Some(z) = g.zsbufs.iter().find(|z| z.ds_id == e.ds_id && !z.mem.cpu.is_null()) else {
        return 1;
    };
    let bytes = z.words().saturating_mul(4);
    if bytes == 0 || bytes > z.mem.size {
        return -EINVAL;
    }
    // SAFETY: a live, CPU-mapped allocation of at least `bytes` (checked
    // above), which no pending kick writes (the GL core waited); `dst` is
    // the caller's.
    let (words, out) = unsafe {
        osal::cache_invd(z.mem.cpu, bytes);
        (core::slice::from_raw_parts(z.mem.cpu as *const u32, z.words()), core::slice::from_raw_parts_mut(dst, len))
    };
    ds_retention::d24s8_stencil_rows(words, z.pitch as usize, 1, 1, z.w, z.h, out, w, h, pitch);
    0
}

/// Write the `w` x `h` rectangle at (`x`, `y`) of plane `plane` of GL object
/// `id` from `src`, `pitch` elements a row (`YakoglBackend::ds_write`; f32
/// depth or u8 stencil, the layout [`mali_depth_resolve`] and
/// [`mali_stencil_resolve`] read): row `j` of `src` goes into buffer row
/// `y + j`, unflipped, as those read it back.
///
/// The plane is where those read it:
/// - live in the buffer of the pair that holds it (`PlaneEntry::ds_id`): the
///   rectangle goes into the plane's bits of each word, the depth's low 24
///   ([`ds_retention::depth_unorm24`]) or the stencil's high 8, the other
///   plane's kept;
/// - a whole clear only (Cleared): a buffer of the plane's size
///   (`PlaneEntry::w`, `h`) is made under a pair of its own
///   ([`DS_WRITE_PAIR`], never a GL-core pair), filled with the clear and
///   then written, and the plane is recorded live there. The next frame of a
///   pair that uses the object finds it `Start::Elsewhere` and copies it into
///   its own buffer ([`take_plane`], docs/notes/mali-zs-sharing.md), as a
///   plane another framebuffer drew. A Z/S sample store across frames is not
///   kept: a 4x frame's write-back is single-sampled (sample 0) anyway.
///
/// Every submitted frame is waited for before a write (as [`seed_depth`]
/// does: the buffer may be one a frame in flight still writes back).
///
/// An empty rectangle is the GL core's probe (`gl/blit.rs` `dst_writable`):
/// 0 for a Live plane whose buffer is held or a Cleared one, 1 when nothing
/// holds it (never drawn, undefined, or its buffer went to another pair: the
/// GL core then clears it, `clear_undrawn_dst`). -EBUSY when the open frame
/// uses the object or the pair whose buffer holds the plane (the GL core
/// submits and waits first, so this is a defect check, as in
/// [`mali_depth_resolve`]); -EINVAL for a plane other than depth or stencil
/// or a rectangle past the plane, nothing written; a wait's or the buffer's
/// errno.
///
/// # Safety
/// `src` holds `h` rows of `pitch` elements of the plane's type, `w <= pitch`.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn mali_ds_write(
    id: u32,
    plane: u32,
    src: *const c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pitch: u32,
) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up || id == 0 {
        return 1;
    }
    let aspect = match plane {
        backend::DS_PLANE_DEPTH => ds_retention::DEPTH,
        backend::DS_PLANE_STENCIL => ds_retention::STENCIL,
        _ => return -EINVAL,
    };
    let Some(i) = g.planes.iter().position(|p| p.id == id && p.aspect == aspect) else {
        return 1;
    };
    let e = g.planes[i];
    /* a Cleared plane's `ds_id` names no buffer (0 for a clear without a
     * frame): only a live one's pair is compared */
    let open_pair = |o: &OpenFrame| e.plane.is_live() && o.key.ds_id == e.ds_id;
    if g.open.is_some_and(|o| o.key.objects.iter().any(|&(obj, _)| obj == id) || open_pair(&o)) {
        return -EBUSY;
    }
    let held = || g.zsbufs.iter().position(|z| z.ds_id == e.ds_id && !z.mem.cpu.is_null());
    let (live, cleared) = match (e.plane.is_live(), e.plane.cleared_value()) {
        (true, _) => match held() {
            Some(b) => (Some(b), None),
            None => return 1,
        },
        (false, Some(v)) if e.w != 0 && e.h != 0 => (None, Some(v)),
        _ => return 1,
    };
    let (pw, ph) = match live {
        Some(b) => (g.zsbufs[b].w, g.zsbufs[b].h),
        None => (e.w, e.h),
    };
    if x.checked_add(w).is_none_or(|r| r > pw) || y.checked_add(h).is_none_or(|b| b > ph) {
        return -EINVAL;
    }
    if w == 0 || h == 0 {
        return 0;
    }
    if src.is_null() || w > pitch {
        return -EINVAL;
    }
    if let Err((rc, why)) = wait_all(g) {
        backend::note_work_lost(why, rc);
        return rc;
    }
    let mask = if aspect == ds_retention::DEPTH { 0x00ff_ffff } else { 0xff00_0000 };
    let bits =
        |v: u32| if aspect == ds_retention::DEPTH { ds_retention::depth_unorm24(f32::from_bits(v)) } else { v << 24 };
    let (buf, pair) = match (live, cleared) {
        (Some(b), _) => (b, e.ds_id),
        (None, value) => {
            /* the object's other plane may already be live in a buffer of
             * its own of this size: both planes go into the one buffer */
            let sibling = g
                .planes
                .iter()
                .filter(|p| p.id == id && p.aspect != aspect && p.plane.is_live() && p.ds_id & !0x7fff == DS_WRITE_PAIR)
                .map(|p| p.ds_id)
                .find(|&ds| g.zsbufs.iter().any(|z| z.ds_id == ds && (z.w, z.h) == (pw, ph)));
            /* else a pair no live plane names */
            let named = |ds: u32| g.planes.iter().any(|p| p.ds_id == ds && p.plane.is_live());
            let Some(pair) = sibling.or_else(|| (0..PLANES as u32).map(|k| DS_WRITE_PAIR | k).find(|&ds| !named(ds)))
            else {
                return ds_retention::refuse("mali", id, PLANES);
            };
            let b = match zs_buffer_of(g, pair, (pw, ph), 0, id) {
                Ok(b) => b,
                Err(f) => return fail_errno(f),
            };
            let z = g.zsbufs[b];
            let n = z.words();
            if z.mem.cpu.is_null() || n == 0 || n.saturating_mul(4) > z.mem.size {
                return -EINVAL;
            }
            let fill = bits(value.unwrap_or(0)) & mask;
            // SAFETY: a live, CPU-mapped allocation of at least `4 * n`
            // bytes (checked above), which no frame writes (every one was
            // waited for, none uses this pair).
            let words = unsafe {
                osal::cache_invd(z.mem.cpu, 4 * n);
                core::slice::from_raw_parts_mut(z.mem.cpu as *mut u32, n)
            };
            for word in words.iter_mut() {
                *word = (*word & !mask) | fill;
            }
            (b, pair)
        }
    };
    let z = g.zsbufs[buf];
    let zw = z.pitch as usize;
    let n = z.words();
    if z.mem.cpu.is_null() || n == 0 || n.saturating_mul(4) > z.mem.size {
        return -EINVAL;
    }
    // SAFETY: as above: `4 * n` bytes of a CPU-mapped allocation no frame
    // writes now. `src` is the caller's: `h` rows of `pitch` elements.
    let words = unsafe {
        osal::cache_invd(z.mem.cpu, 4 * n);
        core::slice::from_raw_parts_mut(z.mem.cpu as *mut u32, n)
    };
    for j in 0..h as usize {
        let row = &mut words[(y as usize + j) * zw + x as usize..][..w as usize];
        for (i, word) in row.iter_mut().enumerate() {
            let at = j * pitch as usize + i;
            // SAFETY: inside the caller's rows (`at` < h * pitch, i < w).
            let v = unsafe {
                if aspect == ds_retention::DEPTH {
                    (src as *const f32).add(at).read_unaligned().to_bits()
                } else {
                    u32::from((src as *const u8).add(at).read())
                }
            };
            *word = (*word & !mask) | (bits(v) & mask);
        }
    }
    // SAFETY: the words just written, inside the allocation.
    unsafe { osal::cache_flush(z.mem.cpu, 4 * n) };
    spread_samples(&z);
    match set_plane(g, id, e.gen, aspect, Plane::LIVE, pair, (pw, ph)) {
        Ok(()) => 0,
        Err(()) => ds_retention::refuse("mali", id, PLANES),
    }
}

/// Where a depth texture's rendered depth is read in place: the linear
/// D24S8 buffer of the attachment pair whose frame stored it (`ZsBuf`,
/// `ZsBuf::pitch` words a row, the depth in the low 24 bits, row 0 at GL's y 0:
/// the layout [`mali_depth_resolve`] reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DepthView {
    /// The depth object (`GlesTextureBind::depth_id`).
    id: u32,
    /// The attachment pair whose buffer holds it.
    ds_id: u32,
    gpu: u64,
    row_stride: u32,
    w: u32,
    h: u32,
}

/// The depth views of one draw's bindings, at most one a binding.
struct DepthViews([Option<DepthView>; backend::GLES_MAX_TEX_BINDS + backend::GLES_MAX_VS_TEX_BINDS]);

static NO_DEPTH_VIEWS: DepthViews = DepthViews::NONE;

impl DepthViews {
    const NONE: DepthViews = DepthViews([None; backend::GLES_MAX_TEX_BINDS + backend::GLES_MAX_VS_TEX_BINDS]);

    fn of(&self, id: u32) -> Option<DepthView> {
        self.0.iter().flatten().find(|v| v.id == id).copied()
    }
}

/// The buffer that holds the depth of GL object `id`, `w` x `h`, as a
/// texture may read it: a live depth plane (a frame drew it; a plane that
/// holds a clear alone is resolved on the CPU, which writes one value) in
/// its pair's buffer of exactly that size, on a row stride the texture unit
/// reads ([`TEXTURE_ROW_ALIGN`]), and not drawn into by the frame of
/// `frame` (the open frame's: its write-back has not run,
/// [`mali_depth_resolve`]'s -EBUSY case).
fn depth_view(g: &MaliState, id: u32, w: u32, h: u32, frame: Option<&TargetKey>) -> Option<DepthView> {
    if !g.up || id == 0 {
        return None;
    }
    let e = g.planes.iter().find(|p| p.id == id && p.aspect == ds_retention::DEPTH && p.plane.is_live())?;
    if frame.is_some_and(|k| k.ds_id == e.ds_id || k.objects.iter().any(|&(obj, _)| obj == id)) {
        return None;
    }
    let z = g.zsbufs.iter().find(|z| z.ds_id == e.ds_id && !z.mem.cpu.is_null() && z.mem.gpu != 0)?;
    let row_stride = z.row_stride();
    let bytes = (row_stride as usize).checked_mul(h as usize)?;
    let fits = (z.w, z.h) == (w, h) && bytes != 0 && bytes <= z.mem.size;
    let aligned = row_stride % TEXTURE_ROW_ALIGN == 0 && z.mem.gpu % u64::from(TEXTURE_ROW_ALIGN) == 0;
    (fits && aligned).then_some(DepthView { id, ds_id: e.ds_id, gpu: z.mem.gpu, row_stride, w, h })
}

/// Will the next draw sample the depth GL object `id` (a depth texture's
/// `GlesDraw::depth_id` form, `w` x `h`) rendered from the buffer that
/// holds it, instead of the GL core's texels
/// (`crate::backend::samples_rendered_depth`)? True when [`depth_view`]
/// finds it: the GL core then neither waits for the depth pass nor runs
/// [`mali_depth_resolve`] (for glmark2's shadow and refract, a 1600x1200
/// map detiled on the CPU every frame), and the draw's texture reads the
/// buffer as Z24X8 UNORM ([`depth_texture`]). False, or with
/// [`DEPTH_IN_PLACE`] off: the GL core resolves on the CPU as before.
///
/// A reading of the planes, nothing more: the GL core has submitted the
/// frame that rendered the depth first (`backend::flush`), whose submit
/// recorded the plane live. The GPU runs kicks in order, so the kick that
/// samples the buffer reads it after the one that wrote it back; a CPU
/// write of the buffer ([`seed_depth`], [`take_plane`]) waits for every
/// frame first.
///
/// The GL core asks this through the `gpu-mali` case of
/// `crate::backend::samples_rendered_depth` (`gl::texture::depth_for_draw`);
/// tests/mali_depth_in_place.rs checks the whole path.
pub extern "C" fn mali_depth_sampled(id: u32, w: u32, h: u32) -> bool {
    if !DEPTH_IN_PLACE.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: as in `mali_init`; a read of the backend's state.
    let g = unsafe { STATE.get() };
    depth_view(g, id, w, h, g.open.as_ref().map(|o| &o.key)).is_some()
}

/// The depth views of draw `d`, drawn into the frame of `key`: one for each
/// binding the GL core gave a depth object (`GlesTextureBind::depth_id`,
/// after [`mali_depth_sampled`] answered yes for it). Refused
/// ([`NOT_BUILT_DEPTH_SAMPLE_GONE`]) when no buffer holds that depth any
/// more (its texels are stale), and as a feedback loop
/// ([`NOT_BUILT_TEXTURE_FEEDBACK`]) when the frame draws into the buffer
/// it would read.
///
/// Most draws have none ([`NO_DEPTH_VIEWS`]); `room` holds them otherwise.
fn depth_views<'v>(
    g: &MaliState,
    d: &GlesDraw,
    key: &TargetKey,
    room: &'v mut core::mem::MaybeUninit<DepthViews>,
) -> Result<&'v DepthViews, Fail> {
    /* most draws sample no depth: the bindings are not searched for one */
    let bound = |b: &[backend::GlesTextureBind], n: u8| b.iter().take(usize::from(n)).any(|t| t.depth_id != 0);
    if !bound(&d.textures, d.num_textures) && !bound(&d.vs_textures, d.num_vs_textures) {
        return Ok(&NO_DEPTH_VIEWS);
    }
    let views = room.write(DepthViews::NONE);
    let binds = sampled_binds(d).filter(|t| t.depth_id != 0 && t.incomplete == 0);
    for (slot, t) in views.0.iter_mut().zip(binds) {
        /* `key` is the open frame's, this draw's: a buffer it writes back
         * is a feedback loop, not a buffer gone */
        let v = depth_view(g, t.depth_id, t.width, t.height, None)
            .ok_or(FrameError::NotBuilt(NOT_BUILT_DEPTH_SAMPLE_GONE))?;
        if key.ds_id == v.ds_id || key.objects.iter().any(|&(obj, _)| obj == t.depth_id) {
            return Err(FrameError::NotBuilt(NOT_BUILT_TEXTURE_FEEDBACK).into());
        }
        *slot = Some(v);
    }
    Ok(views)
}

/// The texture a look-up of depth binding `t` reads from buffer `v`: one
/// level, the buffer's words as Z24X8 UNORM in RGBA order on a RAW32 clump,
/// the depth in the red channel; read (d, d, d, 1) on the ES 2.0 surface
/// (GL_OES_depth_texture's luminance) and (d, 0, 0, 1) otherwise (ES 3.0.6
/// 3.8.8). Mesa samples a depth resource this way (pan_format.c, Z24X8
/// UNORM; the board's case 169 trace, `frame_tex_tests::check_depth`), and
/// this backend's own depth preload reads the same buffer so
/// (`frame::zs_preload_dcd`). The binding's filters, wraps and compare
/// apply as to the texels.
fn depth_texture(t: &backend::GlesTextureBind, v: &DepthView) -> frame::SampledTexture {
    let f = TexelFormat {
        format: Format::Z24X8_UNORM.0 << 12 | RgbComponentOrder::RGBA.0,
        layout: TexelLayout::Texel32,
        swizzle: frame::SWIZZLE_RGBA,
        block_bytes: 0,
    };
    let mut level = [frame::TextureLevel::default(); frame::MAX_TEXTURE_LEVELS];
    level[0] = frame::TextureLevel { gpu: v.gpu, row_stride: v.row_stride };
    let view = if t.depth_luminance != 0 { frame::SWIZZLE_RRR1 } else { frame::swizzle4(0, 4, 4, 5) };
    let swizzle = frame::compose_swizzle(view, t.swizzle);
    frame::SampledTexture {
        width: v.w,
        height: v.h,
        levels: 1,
        faces: 1,
        array: false,
        mipmap: MipmapMode::NONE,
        swizzle,
        ..sampled(t, &f, level)
    }
}

/// The GL core is about to free the storage `[base_gpu, + bytes)` of a
/// texture or renderbuffer (`YakoglBackend::texture_released`): an open
/// frame that draws into it is ended, so its draws run (the OSAL then holds
/// the storage until that kick has completed). Anything else is not this
/// backend's: it keeps no copy of texel storage.
pub extern "C" fn mali_texture_released(base_gpu: u64, bytes: u64) {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    let end = base_gpu.saturating_add(bytes);
    if g.open.is_some_and(|o| o.key.writes(base_gpu, end - base_gpu)) {
        end_open_for(g, "its colour target was released");
    }
    /* the samples of an image that goes are nothing GL keeps: a
     * renderbuffer specified again at the same address and size starts
     * from its new storage, not from them */
    drop_samples(g, true, |h| h.overlaps(base_gpu, end - base_gpu));
}

/* ---- occlusion queries --------------------------------------------------- */

/// The GPU address of `handle`'s counter: None for 0 (no query) and past the
/// handles, or before init.
fn query_counter(g: &MaliState, handle: u32) -> Option<u64> {
    (g.up && handle != 0 && handle < backend::GLES_QUERY_HANDLES)
        .then(|| g.queries.gpu + (QUERY_BLOCK_BYTES as u64) * u64::from(handle))
}

/// The qwords of `handle`'s counter (checked by [`query_counter`]).
///
/// # Safety
/// No kick that may write the block is in flight (the GL core's contract
/// for `query_begin` and `query_result`).
unsafe fn query_block<'a>(g: &MaliState, handle: u32) -> &'a mut [u64] {
    let at = handle as usize * QUERY_BLOCK_BYTES / 8;
    // SAFETY: the caller's contract; `queries` is this backend's.
    unsafe { &mut words_of(&g.queries)[at..at + QUERY_BLOCK_BYTES / 8] }
}

/// An occlusion query starts counting on `handle`: its counter zeroed, as
/// Mesa's `panfrost_begin_query` writes zeroes into the query's buffer
/// (Mesa 26.2.1 pan_context.c:753-758). Nothing goes into the command
/// stream and the open frame goes on: a draw recorded from now on names the
/// counter (`GlesDraw::occlusion_query`).
pub extern "C" fn mali_query_begin(handle: u32) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up {
        return -ENODEV;
    }
    if query_counter(g, handle).is_none() {
        return -EINVAL;
    }
    // SAFETY: every kick that counted on the handle has completed (the GL
    // core waits before query_begin).
    let block = unsafe { query_block(g, handle) };
    block.fill(0);
    // SAFETY: the block lies in `queries`, this backend's mapping.
    unsafe { osal::cache_flush(block.as_mut_ptr().cast::<c_void>(), QUERY_BLOCK_BYTES) };
    0
}

/// The samples counted on `handle`: the sum of its counter's qwords. The
/// hardware sets the first qword to 1 in PREDICATE mode (the board's Mesa,
/// 0dce654a8:tools/mali/board-ref/2026-10-20-query); Mesa reads `result[0]` for a
/// predicate (pan_context.c:868), the sum of all of them is the same answer.
///
/// # Safety
/// `samples` is null or writable.
pub unsafe extern "C" fn mali_query_result(handle: u32, samples: *mut u64) -> i32 {
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up {
        return -ENODEV;
    }
    if query_counter(g, handle).is_none() {
        return -EINVAL;
    }
    // SAFETY: every kick holding a counted draw has completed (the GL core
    // calls it then).
    let block = unsafe { query_block(g, handle) };
    // SAFETY: as in `mali_query_begin`.
    unsafe { osal::cache_invd(block.as_mut_ptr().cast::<c_void>(), QUERY_BLOCK_BYTES) };
    let sum = block.iter().fold(0u64, |s, &w| s.saturating_add(u64::from_le(w)));
    // SAFETY: the caller's contract.
    if let Some(out) = unsafe { samples.as_mut() } {
        *out = sum;
    }
    0
}

/// The backend table of a `gpu-mali` build: arch 10's, which an arch-7
/// GPU's bring-up replaces with its own ([`jm_table`]).
pub static yakogl_backend_mali: YakoglBackend = V10_TABLE;

/// The table on an arch-7 GPU (the job manager's path, src/mali/jm/): `base`
/// (this back end's, or a copy a test's instrument wrapped) less what jm/
/// refuses at the draw, so that the GL core reports it as absent:
///
/// - no multisampled renderbuffer (`jm::frame::NOT_BUILT_TARGET`), in an
///   `msaa-fbo` build too;
/// - no GPU mipmap chain ([`mipmap`] draws arch 10's): glGenerateMipmap is
///   the GL core's CPU filter, as before the entry.
///
/// What is no entry of a table goes with it: one colour target a draw and no
/// integer one (`gpu::mali::set_job_manager`), no 4x window config
/// (hooks.rs `window_msaa`).
fn jm_table(base: YakoglBackend) -> YakoglBackend {
    YakoglBackend {
        name: c"Arm Mali Bifrost (arch 7)".as_ptr(),
        max_samples: 0,
        generate_mipmap: None,
        return_mipmap_chain: None,
        ..base
    }
}

/// [`jm_table`] of the table the bring-up found installed.
static JM_TABLE: Global<YakoglBackend> = Global::new(V10_TABLE);

/// Installs arch 7's table and its facts outside the table, at the bring-up;
/// the table it stands in for, for [`leave_jm_table`].
fn enter_jm_table() -> *const YakoglBackend {
    yakogl_core::gpu::mali::set_job_manager(true);
    // SAFETY: the backend entry points run one at a time (`mali_init`), and
    // no reference into JM_TABLE lives across a bring-up: `g_backend` names
    // it only until the shutdown before.
    unsafe {
        let base = backend::g_backend;
        if !base.is_null() {
            let t = JM_TABLE.as_ptr();
            t.write(jm_table(base.read()));
            backend::g_backend = t;
        }
        base
    }
}

/// Puts the table [`enter_jm_table`] replaced back, at the shutdown.
fn leave_jm_table(base: *const YakoglBackend) {
    yakogl_core::gpu::mali::set_job_manager(false);
    // SAFETY: as in `enter_jm_table`; `base` is the static it found.
    unsafe {
        if core::ptr::eq(backend::g_backend, JM_TABLE.as_ptr()) {
            backend::g_backend = base;
        }
    }
}

const V10_TABLE: YakoglBackend = YakoglBackend {
    /* no board and no model: the table serves every model of
     * `super::model::MODELS`, and the one at hand is GL_RENDERER's
     * ([`renderer`]) */
    name: c"Arm Mali Valhall (arch 10)".as_ptr(),
    /* every type of the pixel formats the attribute records name
     * (`component_type`); the GL core converts the packed and the
     * normalized or scaled 32-bit integers */
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_FLOAT32)
        | gles_attribf_bit(GLES_ATTRIBF_HALF)
        | gles_attribf_bit(GLES_ATTRIBF_FIXED)
        | gles_attribf_bit(GLES_ATTRIBF_BYTE)
        | gles_attribf_bit(GLES_ATTRIBF_UBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_SHORT)
        | gles_attribf_bit(GLES_ATTRIBF_USHORT)
        | gles_attribf_bit(GLES_ATTRIBF_IBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_IUBYTE)
        | gles_attribf_bit(GLES_ATTRIBF_ISHORT)
        | gles_attribf_bit(GLES_ATTRIBF_IUSHORT)
        | gles_attribf_bit(GLES_ATTRIBF_ALIGNED)
        /* an array narrower than its input: the Attribute's format is the
         * array's own and its component order RGB1, whose missing components
         * are (0, 0, 1), as Mesa's, which keys no shader on the array's
         * width (pan_format.c:451-453; on arch 7 jm/draw.rs
         * `attribute_tables`, on arch 10 frame.rs) */
        | gles_attribf_bit(GLES_ATTRIBF_NARROW)
        /* `indices` and `vertex_attributes` copy staged data into the frame's
         * data arena */
        | gles_attribf_bit(GLES_ATTRIBF_STAGED_ON_HEAP),
    rt_rgba8888_is_bgra: false,
    mip_level_align: MIP_LEVEL_ALIGN,
    /* a block format's level is raster rows of its 4x4 blocks: Mesa's
     * linear plane of ETC2 (the board's dump of fmt.c, a 16x8 ETC1 texture:
     * Clump format ETC2 RGB8, one row of blocks a row stride) */
    compressed_blocks_in_rows: true,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    /* the GPU reads ETC1 as ETC2 RGB8 (Mesa 26.2.1's src/panfrost/lib/pan_format.c:231; v10.xml
     * Format "ETC2 RGB8", :102), so the GL core keeps the blocks */
    etc1_decoded_at_upload: false,
    init: Some(mali_init),
    shutdown: Some(mali_shutdown),
    draw: Some(mali_draw),
    flush: Some(mali_flush),
    finish: Some(mali_finish),
    finish_previous: Some(mali_finish_previous),
    kick_id: Some(mali_kick_id),
    kick_pending: Some(mali_kick_pending),
    heap_base: None,
    counters: Some(mali_counters),
    texture_released: Some(mali_texture_released),
    surface_swapped: None,
    texture_uploaded: None,
    /* every divisor as one draw (`1D POT Divisor` or `1D NPOT Divisor`):
     * the core never draws an instanced draw instance by instance here */
    max_instance_divisor: frame::MAX_INSTANCE_DIVISOR,
    wait_kick: Some(mali_wait_kick),
    samples_texel_copies: false,
    attachment_gone: Some(mali_attachment_gone),
    depth_resolve: Some(mali_depth_resolve),
    query_begin: Some(mali_query_begin),
    /* Mesa's end only stops naming the buffer (pan_context.c:798-810) and
     * never ends the batch: on the board's Mesa, case 196's q4 (a quad
     * counted, then covered by a later draw of the same frame) reads 1
     * (0dce654a8:tools/mali/board-ref/2026-10-20-query) */
    query_end: None,
    query_result: Some(mali_query_result),
    /* each level a frame of one quad that samples the level above, in the
     * kick of the frame that rendered level 0 ([`mipmap`]); arch 7's table
     * has no entry ([`jm_table`]) */
    generate_mipmap: Some(mipmap::mali_generate_mipmap),
    return_mipmap_chain: Some(mipmap::mali_return_mipmap_chain),
    /* the texture unit samples a linear image only at a row stride that is a
     * multiple of 64 bytes (0dce654a8:tools/mali/board-ref/2026-10-19-texture), as
     * Mesa lays them out */
    linear_row_align: TEXTURE_ROW_ALIGN,
    /* both paths copy a draw's words from the host arrays (`uniform_words`
     * of `vs_uniform_cpu`, `fs_uniform_cpu`) into the frame's own memory;
     * nothing reads the program's GPU copy */
    uniforms_host_only: true,
    /* the depth/stencil blit's planes (src/gl/blit.rs): written into the
     * pair's linear D24S8 buffer, or one of their own for a plane that holds
     * a clear only, and the stencil read back from it */
    ds_write: Some(mali_ds_write),
    stencil_resolve: Some(mali_stencil_resolve),
    /* 4x framebuffer objects only with the `msaa-fbo` feature: a draw into
     * one keeps its samples in the sample store ([`SampleMem`]) and resolves
     * into the renderbuffer in the same kick (host-tested by
     * tests/es3_msaa_mali.rs; not run on the NanoPC-T6 yet) */
    #[cfg(feature = "msaa-fbo")]
    max_samples: msaa_hw::SAMPLES_4X,
    #[cfg(not(feature = "msaa-fbo"))]
    max_samples: 0,
    /* the tiler reads u32 indices: the flags override's index type U32 and
     * INDEX_BUFFER_SIZE 4 * count, as Mesa 26.2.1 writes them
     * (pan_cmdstream.h:189-197, pan_csf.c:1668, 1712-1714; frame::Indices).
     * BOARD-UNVERIFIED: no u32 draw has run on a Mali board yet */
    max_index_size: 4,
};

/// The back end on an arch-7 GPU.
#[path = "backend_jm.rs"]
mod jm_path;

/// glGenerateMipmap drawn by the GPU on arch 10.
#[path = "mipmap.rs"]
pub mod mipmap;

#[cfg(test)]
#[path = "backend_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "npot_mip_tests.rs"]
mod npot_mip_tests;

#[cfg(test)]
#[path = "frame_mrt_gap_tests.rs"]
mod mrt_gap_tests;

#[cfg(test)]
#[path = "frame_targets_clear_tests.rs"]
mod targets_clear_tests;
