// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The driver render service's types (`pvr_render.h` in the powervr-bxs-am62p
//! repository): the private contract between the PowerVR backend and the
//! OSAL. `OsalOps::submit` takes a [`PvrRenderKick`]; `OsalOps::query`
//! (`OSAL_QUERY_RENDER_STATIC`) fills a [`PvrRenderStatic`]. The OSAL forwards
//! both to the driver and never interprets the registers.

/* enum pvr_render_heap */
pub const PVR_RENDER_HEAP_GENERAL: usize = 0;
pub const PVR_RENDER_HEAP_PDS: usize = 1;
pub const PVR_RENDER_HEAP_USC: usize = 2;

/// PDS-heap offset of the static EOT (pixel-event) PDS code the firmware runs.
pub const PVR_RENDER_EOT_PDS_CODE_OFF: u32 = 0x80;

/// Colour attachments one render may write. The hardware allows eight; four
/// is ES 3.0's `GL_MAX_DRAW_BUFFERS`. The driver's static end-of-tile PDS
/// program moves a fourth PBE state only when the driver was brought up for
/// it (`pvr_render_eot_four_rt`, driver/src/pvr_render.h); otherwise it moves
/// [`PVR_RENDER_EOT_PDS_PAIRS`].
pub const PVR_RENDER_MAX_RT: usize = 4;

/// Colour attachments the end-of-tile USC programs and the kick's PBE words
/// cover: as many as a render may write.
pub const PVR_RENDER_EOT_MAX_RT: usize = 4;

/// PBE states the driver's static end-of-tile PDS program moves by default
/// (three); `pvr_render_eot_four_rt` makes it [`PVR_RENDER_MAX_RT`].
pub const PVR_RENDER_EOT_PDS_PAIRS: usize = 3;

/// Tile buffers: one per colour attachment that does not fit the pixel's four
/// output registers. Three RGBA16F attachments (a Quick 3D G-buffer) spill
/// one; four of them spill up to three.
pub const PVR_RENDER_TILE_BUFFERS: usize = 3;

/// One tile's worth of spilled outputs: `tile_size_x` (16) * `tile_size_y`
/// (16) * `max_partitions` (16) * `usc_min_output_registers_per_pix` (2)
/// dwords, times the one cluster this core has (Mesa
/// `pvr_get_tile_buffer_size_per_core`). The driver allocates the buffers; the
/// backend only hands their addresses to the shader.
pub const PVR_TILE_BUFFER_BYTES: u32 = 8192 * 4;

/// `struct pvr_render_static`.
///
/// The `*_n` arrays are indexed by the colour-attachment count (1..=4): one
/// end-of-tile program per count, each emitting that many surfaces. The `_tb_`
/// pair is the same for a render whose LAST attachment comes from a tile
/// buffer (the shader stored it there because a pixel has only four output
/// registers, and the program loads it back before emitting it).
/// `eot_doutu_src0_tb4_k[k]` (k 1..=3) is the four-target program whose last
/// k attachments come from tile buffers 0..k-1.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PvrRenderStatic {
    pub eot_doutu_src0: u64,
    pub event_pixel_pds_info: u32,
    pub eot_doutu_src0_n: [u64; PVR_RENDER_EOT_MAX_RT + 1],
    pub event_pixel_pds_info_n: [u32; PVR_RENDER_EOT_MAX_RT + 1],
    pub eot_doutu_src0_tb_n: [u64; PVR_RENDER_EOT_MAX_RT + 1],
    pub event_pixel_pds_info_tb_n: [u32; PVR_RENDER_EOT_MAX_RT + 1],
    pub eot_doutu_src0_tb4_k: [u64; PVR_RENDER_TILE_BUFFERS + 1],
    /// Tile buffers the fragment shader may store outputs into; their
    /// addresses go to the shared registers the shader reads them from.
    pub tile_buffer_gpu: [u64; PVR_RENDER_TILE_BUFFERS],
    pub border_gpu: u64,
    pub heap_base: [u64; 3],
}

/// `struct pvr_render_geom_regs`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PvrRenderGeomRegs {
    pub vdm_ctrl_stream_base: u64,
    pub ppp_ctrl: u32,
    pub te_psg: u32,
}

/// `struct pvr_render_frag_regs`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PvrRenderFragRegs {
    pub usc_pixel_output_ctrl: u32,
    pub usc_clear_register: [u32; 4],
    pub isp_bgobjdepth: u32,
    pub isp_bgobjvals: u32,
    pub isp_aa: u32,
    pub isp_ctl: u32,
    pub event_pixel_pds_info: u32,
    pub event_pixel_pds_data: u32,
    /// PBE REG_WORD0/1 per colour attachment (the firmware's 3D registers hold
    /// `pbe_word[8][3]`; this driver fills the first two words of the first
    /// [`PVR_RENDER_EOT_MAX_RT`]). `num_rt` 0 means one.
    pub pbe_word: [[u64; 2]; PVR_RENDER_EOT_MAX_RT],
    pub num_rt: u32,
    pub pds_bgnd: [u64; 3],
    /// CR_ISP_SCISSOR_BASE: the scissor table (2 dwords per entry).
    pub isp_scissor_base: u64,
    pub isp_dbias_base: u64,
    pub isp_zlsctl: u64,
    pub isp_zload_store_base: u64,
    pub isp_stencil_load_store_base: u64,
    /// RGXFWIF_CMD3D.flags (FRAG_FLAGS_DEPTHBUFFER/STENCILBUFFER, and
    /// GETVISRESULTS 0x20 when an object of the render tests visibility).
    pub cmd_flags: u32,
    /// Not a fragment register: the newest earlier kick (its fence) whose
    /// fragment phase must have completed before this kick's GEOMETRY
    /// starts; 0: none. For a kick with a vertex shader that samples what
    /// that kick writes. The driver queues the geometry command behind a
    /// FENCE while that kick is in flight; the CPU does not wait. It fills
    /// what was padding before `isp_oclqry_base`: no offset moved.
    pub geom_after: u32,
    /// CR_ISP_OCLQRY_BASE: the buffer the ISP's visibility test counts into
    /// (one dword per TA_STATE_ISPCTL.visreg), 0 when no object tests.
    pub isp_oclqry_base: u64,
}

/// `struct pvr_render_frag_pr`: what the firmware's partial-render fragment
/// command (the 3D_PR) differs in from the frame's 3D command, Mesa's
/// `pr_pbe_reg_words` / `pr_pds_pixel_event_data_offset` / `pds_pr_bgnd`
/// (docs/notes/pvr-render-pool.md "Design: the firmware's partial render",
/// part 2; docs/notes/pvr-pr-eot.md 3.3-3.6; docs/notes/pvr-pr-bgload.md 4).
///
/// All zero means "no partial-render state for this frame": the backend hands
/// the block out zeroed and the driver does not read it yet, so every firmware
/// word is today's. Fixed-width fields with explicit padding, so the C and the
/// Rust layouts agree without compiler help.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PvrRenderFragPr {
    /// The SPM colour scratch the PR EOT stores the tiles to and the
    /// background load reads them back from: its device address (0: none)
    /// and its size in bytes (Mesa `pvr_arch_spm_scratch_buffer_calc_required_size`:
    /// align(width, 2) x height x 4 x samples x output dwords x (1 + tile
    /// buffers)).
    pub spm_scratch_gpu: u64,
    pub spm_scratch_bytes: u32,
    /// Padding, zero.
    pub reserved: u32,
    /// PBE REG_WORD0/1 per slot of the PR command, written whole (Mesa copies
    /// the whole array): slot 0 the scratch's pair (identity swizzle, LINEAR,
    /// the scratch's own stride, no downscale), the other slots zero.
    pub pbe_word: [[u64; 2]; PVR_RENDER_EOT_MAX_RT],
    /// The PR EOT program: the PDS-heap offset of its DATA segment (what the
    /// PR command's `CR_EVENT_PIXEL_PDS_DATA` names; the CODE and the info
    /// word are the frame's) and that segment's size in bytes.
    pub eot_pds_data: u32,
    pub eot_pds_data_bytes: u32,
    /// The PR background-object PDS (`CR_PDS_PR_BGRND0/1/3`, next to the 3D
    /// command's `pds_bgnd`): the program that loads the scratch back.
    pub pds_pr_bgnd: [u64; 3],
    /// The 3D_PR's CR_ISP_ZLSCTL: the frame's word with the depth/stencil
    /// stores on (`pr_zs_words`, src/pvr/pr_zs.rs; docs/notes/pvr-pr-zs.md),
    /// so a frame whose 3D drops the stores at a swap still keeps its depth
    /// across the partial render. 0: the 3D_PR keeps the 3D command's word
    /// (a frame with no depth/stencil buffer).
    pub isp_zlsctl: u64,
}

/// `struct pvr_render_kick`: one GEOM kick + one FRAG kick on one HWRT dataset.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PvrRenderKick {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    /// The GL context that submits the kick, as a number that stays the same
    /// while the context lives (`gl::context::current_id`; 0: none named).
    /// The driver keeps it beside the kick's post time, and its HWPerf drain
    /// prints it on each kick line, so the GPU time splits by context. It
    /// fills what was padding before `geom`: no offset moved.
    pub ctx: u32,
    pub geom: PvrRenderGeomRegs,
    pub frag: PvrRenderFragRegs,
    /// The partial-render block (zero today: nothing fills or reads it).
    pub frag_pr: PvrRenderFragPr,
    /// The transfer queue's fence the kick's FRAGMENT commands wait for on
    /// the GPU (0: none): the last blit of the newest mipmap chain queued
    /// before the kick ([`crate::osal::OsalPvrTqChain`]'s `fence`). The
    /// driver tests it with a FENCE; the CPU does not wait. Filled with the
    /// feature `pvr-tq-fence` only.
    pub tq_after: u32,
    /// Not 0: the kick's GEOMETRY waits for `tq_after` too (a vertex shader
    /// of the kick samples a chain still on the transfer queue).
    pub tq_geom: u32,
}
