// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pieces of a job-manager (arch 7, Mali-G31) frame that do not depend
//! on the draw: the job chain, the tiler heap and context, the framebuffer
//! descriptor with its render target, and the fragment job. Each is a
//! function of plain inputs (sizes, addresses, the GPU's tiler features)
//! that returns a packed descriptor of the generated `genxml::v7` module, so
//! a later frame builder in `src/mali` can take them as they are.
//!
//! Every piece follows Mesa 26.2.1 (MIT), cited by file and line:
//! `pan_jc.h` and `pan_desc.c` are `src/panfrost/lib/`, `pan_jm.c`,
//! `pan_cmdstream.c` and `pan_job.c` are `src/gallium/drivers/panfrost/`.

use yakogl_mali_genxml::pack::PackError;
use yakogl_mali_genxml::v7::{
    BlockFormat, ColorBufferInternalFormat, ColorFormat, FragmentJobPayload, FramebufferParameters, FramebufferPointer,
    JobHeader, JobType, Msaa, PrePostFrameShaderMode, RenderTarget, RgbRenderTarget, RtBuffer, RtClear, SamplePattern,
    TieBreakRule, TilerContext, TilerHeap, ZInternalFormat,
};

/// A buffer being filled: its GPU address and its bytes, with a bump
/// allocator. Every descriptor is placed at an address the buffer already
/// has, so a pointer to it is known when the descriptor that holds the
/// pointer is packed (README.md, "Addresses are the kernel's").
#[derive(Debug, Clone)]
pub struct Layout {
    pub gpu: u64,
    pub bytes: Vec<u8>,
    capacity: usize,
    /// What was placed where: (name, GPU address, bytes), in order.
    pub regions: Vec<(&'static str, u64, usize)>,
}

impl Layout {
    pub fn new(gpu: u64, capacity: usize) -> Layout {
        Layout { gpu, bytes: Vec::new(), capacity, regions: Vec::new() }
    }

    /// A buffer already filled with `bytes`, full.
    pub fn filled(gpu: u64, bytes: Vec<u8>) -> Layout {
        let capacity = bytes.len();
        Layout { gpu, bytes, capacity, regions: Vec::new() }
    }

    /// `size` zero bytes named `name` at the next `align`-aligned offset;
    /// returns their GPU address. Panics when the buffer is full: the sizes
    /// are this crate's own constants.
    pub fn alloc(&mut self, name: &'static str, size: usize, align: usize) -> u64 {
        let off = self.bytes.len().next_multiple_of(align);
        assert!(off + size <= self.capacity, "layout at {:#x}: {name}'s {size} bytes do not fit", self.gpu);
        self.bytes.resize(off + size, 0);
        let gpu = self.gpu + off as u64;
        self.regions.push((name, gpu, size));
        gpu
    }

    /// Places `data` named `name` at the next `align`-aligned offset;
    /// returns its GPU address.
    pub fn put(&mut self, name: &'static str, data: &[u8], align: usize) -> u64 {
        let gpu = self.alloc(name, data.len(), align);
        self.write(gpu, data);
        gpu
    }

    /// The bytes of the region named `name`.
    pub fn region(&self, name: &str) -> Option<(u64, &[u8])> {
        let &(_, gpu, len) = self.regions.iter().find(|r| r.0 == name)?;
        let off = self.offset_of(gpu);
        Some((gpu, &self.bytes[off..off + len]))
    }

    pub fn offset_of(&self, gpu: u64) -> usize {
        (gpu - self.gpu) as usize
    }

    pub fn write(&mut self, gpu: u64, data: &[u8]) {
        let off = self.offset_of(gpu);
        self.bytes[off..off + data.len()].copy_from_slice(data);
    }
}

/// `job_uses_tiling` (pan_jc.h:113-127) for arch 7: the tiler and the
/// indexed-vertex (IDVS) job.
pub fn job_uses_tiling(t: JobType) -> bool {
    t == JobType::INDEXED_VERTEX || t == JobType::TILER
}

/// One job chain in a buffer: `struct pan_jc` and `pan_jc_add_job`
/// (pan_jc.h:138-212) for arch 6 and later (no Midgard write-value job, no
/// injection). Jobs run in the order their dependencies allow; `next`
/// only lists them.
#[derive(Debug, Default)]
pub struct Chain {
    /// The first job's address, the chain head SUBMIT takes; 0 while empty.
    pub first_job: u64,
    /// `job_index`: the last index given out (indices start at 1).
    pub job_index: u16,
    /// `tiler_dep`: the index of the last tiling job, which the next one
    /// waits for (the tiler is not re-entrant, pan_jc.h:93-98).
    pub tiler_dep: u16,
    prev_job: Option<u64>,
}

impl Chain {
    /// Packs the job header of the job at `job` (its other sections are
    /// already in `layout`), links the previous job's `next` to it and
    /// returns the job's index. `local_dep` is the index this job waits
    /// for (0: none).
    pub fn add_job(
        &mut self,
        layout: &mut Layout,
        job: u64,
        job_type: JobType,
        barrier: bool,
        local_dep: u16,
    ) -> Result<u16, PackError> {
        let mut global_dep = 0;
        if job_uses_tiling(job_type) && self.tiler_dep != 0 {
            global_dep = self.tiler_dep;
        }
        self.job_index += 1;
        let index = self.job_index;
        let header = JobHeader {
            type_: job_type,
            barrier,
            index: u32::from(index),
            dependency_1: u32::from(local_dep),
            dependency_2: u32::from(global_dep),
            ..JobHeader::default()
        };
        layout.write(job, &header.pack()?);
        if job_uses_tiling(job_type) {
            self.tiler_dep = index;
        }
        match self.prev_job {
            // pan_jc.h:193-200: the previous header's `Next`, words 6-7.
            Some(prev) => layout.write(prev + 24, &job.to_le_bytes()),
            None => self.first_job = job,
        }
        self.prev_job = Some(job);
        Ok(index)
    }
}

/// The GPU's tile buffer budget for colour, bytes: the model's tile buffer
/// halved, pipelining off, on arch 5 and 7 and later
/// (`pan_query_optimal_tib_size`, src/panfrost/lib/pan_props.h:46-58; the
/// G31's 8192, src/panfrost/model/pan_model.c:79; the driver takes it,
/// pan_job.c:472).
pub const G31_TIB_BUDGET: u32 = 8192 / 2;

/// `pan_select_tile_size` (pan_desc.c:606-648) for colour targets only
/// (no depth/stencil) on arch 7: the effective tile size in pixels and the
/// colour buffer allocation in bytes. `bytes_per_pixel` is the sum over the
/// targets of `pan_bytes_per_pixel_tib` (pan_desc.c:562-604).
pub fn tile_size(tib_budget: u32, bytes_per_pixel: u32) -> (u32, u32) {
    let mut tile = tib_budget >> bytes_per_pixel.next_power_of_two().trailing_zeros();
    // pan_desc.c:627-636: arch 7 may double a tile smaller than 4x4.
    if tile < 16 {
        tile *= 2;
    }
    // pan_desc.c:639, src/panfrost/lib/pan_props.h:83-93: 16x16 below
    // arch 10.
    tile = tile.min(16 * 16);
    (tile, (bytes_per_pixel * tile).next_multiple_of(1024))
}

/// `PAN_BIN_LEVEL_COUNT` (src/panfrost/lib/pan_desc.h).
const BIN_LEVELS: usize = 12;

/// `pan_calc_bins_pointer_size` (pan_desc.c:1704-1743) below arch 12.
pub fn bins_pointer_size(width: u32, height: u32, hierarchy_mask: u32) -> u64 {
    let mut bx = width.div_ceil(16);
    let mut by = height.div_ceil(16);
    let mut enabled = 0u64;
    for i in 0..BIN_LEVELS {
        if hierarchy_mask & (1 << i) != 0 {
            enabled += u64::from(bx) * u64::from(by);
        }
        bx = bx.div_ceil(2);
        by = by.div_ceil(2);
    }
    enabled.div_ceil(8) * 8 * 8
}

/// `pan_select_tiler_hierarchy_mask` (pan_desc.c:1745-1812) below arch 12,
/// with the tile size the job-manager driver passes, 0 (pan_jm.c:435-439).
/// `max_levels` is bits 11:8 of the GPU's TILER_FEATURES
/// (src/panfrost/lib/kmod/panfrost_kmod.c reads it so); `heap_size` is the
/// tiler heap's size, the budget the bins must fit in.
pub fn hierarchy_mask(width: u32, height: u32, max_levels: u32, heap_size: u64) -> u32 {
    let max_wh = width.max(height);
    let last_bit = 32 - max_wh.div_ceil(16).leading_zeros();
    let (mut mask, levels) = if max_levels < 8 {
        // "spread the bits out somewhat" (pan_desc.c:1763-1768)
        const DEFAULT: [u32; 8] = [0, 0x80, 0x82, 0xa2, 0xaa, 0xea, 0xee, 0xfe];
        (DEFAULT[max_levels as usize], 8)
    } else {
        ((1u32 << max_levels) - 1, max_levels)
    };
    if last_bit > levels {
        mask <<= last_bit - levels;
    }
    // Tile size 0: no level falls under it (pan_desc.c:1784-1789).
    let mut disabled = 0;
    while disabled < BIN_LEVELS as u32 {
        if bins_pointer_size(width, height, mask) < heap_size {
            break;
        }
        disabled += 1;
        mask &= !((1u32 << disabled) - 1);
    }
    mask
}

/// The tiler heap: one growable buffer (a HEAP buffer object: the kernel
/// maps pages on the tiler's faults).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapRange {
    pub base: u64,
    pub size: u64,
}

/// The Tiler Heap descriptor (`jm_emit_tiler_desc`, pan_jm.c:421-428): the
/// whole buffer, bottom at its base, top at its end.
pub fn tiler_heap(heap: HeapRange) -> TilerHeap {
    TilerHeap { size: heap.size as u32, base: heap.base, bottom: heap.base, top: heap.base + heap.size }
}

/// The Bifrost Tiler Context (`jm_emit_tiler_desc`, pan_jm.c:430-457):
/// the polygon list stays 0 (the tiler takes it from the heap), single
/// sampled. `heap_desc` is the address of [`tiler_heap`]'s descriptor.
pub fn tiler_context(width: u32, height: u32, max_levels: u32, heap: HeapRange, heap_desc: u64) -> TilerContext {
    TilerContext {
        hierarchy_mask: hierarchy_mask(width, height, max_levels, heap.size),
        sample_pattern: SamplePattern::SINGLE_SAMPLED,
        fb_width: width,
        fb_height: height,
        heap: heap_desc,
        ..TilerContext::default()
    }
}

/// `sample_position_lut[MALI_SAMPLE_PATTERN_SINGLE_SAMPLED]`
/// (src/panfrost/lib/pan_samples.c:27-35): one `struct
/// mali_sample_positions` of 256 bytes, position 0 and the origin at the
/// pixel centre (128, 128 in 1/256 pixel). The framebuffer's `Sample
/// Locations` points at it (pan_desc.c:1389; the driver's buffer,
/// src/gallium/drivers/panfrost/pan_device.c:110-115).
pub fn single_sample_positions() -> [u8; 256] {
    let mut b = [0u8; 256];
    for at in [0usize, 32 * 4] {
        b[at..at + 2].copy_from_slice(&128u16.to_le_bytes());
        b[at + 2..at + 4].copy_from_slice(&128u16.to_le_bytes());
    }
    b
}

/// One colour target: a linear RGBA8 image (`pan_emit_linear_color_attachment`,
/// pan_desc.c:820-843).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearRgba8 {
    pub base: u64,
    pub width: u32,
    pub height: u32,
    pub row_stride: u32,
}

/// What the framebuffer descriptor needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FbInfo {
    pub target: LinearRgba8,
    /// The clear colour as the RGBA8 bytes it writes (R, G, B, A).
    pub clear_rgba8: [u8; 4],
    pub tiler_context: u64,
    pub sample_positions: u64,
    pub tib_budget: u32,
}

/// The `Framebuffer` aggregate and its one render target, packed: what
/// `GENX(pan_emit_fbd)` writes (pan_desc.c:1369-1514) for one colour target,
/// no depth/stencil and no CRC (so no ZS/CRC extension), single sampled,
/// cleared, no preload. Returns the 192 bytes (parameters, padding, render
/// target) and the tag `pan_emit_fbd` returns, which the fragment job ORs
/// into the descriptor's address.
pub fn framebuffer(fb: &FbInfo) -> Result<(Vec<u8>, u64), PackError> {
    let t = fb.target;
    let (tile, cbuf) = tile_size(fb.tib_budget, 4);
    let params = FramebufferParameters {
        sample_locations: fb.sample_positions,
        pre_frame_0: PrePostFrameShaderMode::NEVER,
        pre_frame_1: PrePostFrameShaderMode::NEVER,
        post_frame: PrePostFrameShaderMode::NEVER,
        tiler: fb.tiler_context,
        width: t.width,
        height: t.height,
        bound_min_x: 0,
        bound_min_y: 0,
        bound_max_x: t.width - 1,
        bound_max_y: t.height - 1,
        effective_tile_size: tile,
        tie_break_rule: TieBreakRule::MINUS_180_IN_0_OUT,
        render_target_count: 1,
        z_internal_format: ZInternalFormat::D24,
        color_buffer_allocation: cbuf,
        sample_count: 1,
        sample_pattern: SamplePattern::SINGLE_SAMPLED,
        has_zs_crc_extension: false,
        ..FramebufferParameters::default()
    };
    // The clear colour: an RGBA8 tile-buffer word, repeated in all four
    // words (pan_pack_color_32, src/panfrost/lib/pan_clear.c:31-35, as the
    // RGBA8 path takes it).
    let c = u32::from_le_bytes(fb.clear_rgba8);
    let rt = RenderTarget {
        rgb: RgbRenderTarget {
            // pan_emit_rt (pan_desc.c:1025-1059): one target at offset 0,
            // dithering on, clean tiles written (the clear reaches tiles no
            // primitive covers).
            internal_buffer_offset: 0,
            clean_tile_write_enable: true,
            dithering_enable: true,
            internal_format: ColorBufferInternalFormat::R8G8B8A8,
            write_enable: true,
            writeback_format: ColorFormat::R8G8B8A8,
            writeback_block_format: BlockFormat::LINEAR,
            writeback_msaa: Msaa::SINGLE,
            // RGBA: Mesa's swizzle for PIPE_FORMAT_R8G8B8A8_UNORM (the
            // trace's "1672 (RGBA)").
            swizzle: 0x688,
            writeback_buffer: RtBuffer {
                base: t.base,
                row_stride: t.row_stride,
                surface_stride: t.row_stride * t.height,
            },
            clear: RtClear { color_0: c, color_1: c, color_2: c, color_3: c },
            ..RgbRenderTarget::default()
        },
        ..RenderTarget::default()
    };
    let mut out = Vec::with_capacity(192);
    out.extend_from_slice(&params.pack()?);
    out.extend_from_slice(&[0u8; 64]); // the Framebuffer's Padding section
    out.extend_from_slice(&rt.rgb.pack()?);
    // pan_desc.c:1507-1512: the tag in the low bits of the pointer.
    let tag = FramebufferPointer {
        zs_crc_extension_present: false,
        render_target_count: 1,
        pointer: 0,
        ..FramebufferPointer::default()
    }
    .pack()?;
    Ok((out, u64::from_le_bytes(tag)))
}

/// `MALI_TILE_SHIFT` (src/panfrost/genxml/pan_pack_helpers.h:177).
pub const TILE_SHIFT: u32 = 4;

/// The Fragment Job's payload (`GENX(pan_emit_fragment_job_payload)`,
/// pan_desc.c:1681-1701): every tile of the frame, the tagged framebuffer.
pub fn fragment_job_payload(width: u32, height: u32, fbd_tagged: u64) -> FragmentJobPayload {
    FragmentJobPayload {
        bound_min_x: 0,
        bound_min_y: 0,
        bound_max_x: (width - 1) >> TILE_SHIFT,
        bound_max_y: (height - 1) >> TILE_SHIFT,
        framebuffer: fbd_tagged,
        ..FragmentJobPayload::default()
    }
}

/// The fragment chain: one Fragment job with index 1 (`jm_emit_fragment_job`,
/// pan_jm.c:280-297). Returns its address, the chain head.
pub fn fragment_job(layout: &mut Layout, width: u32, height: u32, fbd_tagged: u64) -> Result<u64, PackError> {
    let job = layout.alloc("fragment job", yakogl_mali_genxml::v7::FragmentJob::LENGTH, 64);
    layout.write(job + 32, &fragment_job_payload(width, height, fbd_tagged).pack()?);
    let mut chain = Chain::default();
    chain.add_job(layout, job, JobType::FRAGMENT, false, 0)?;
    Ok(chain.first_job)
}

/// The name of a job's exception code (bits 7:0 of a Job Header's
/// Exception Status after the run), for the diagnostics. The codes are the
/// hardware's, as Linux v6.18 lists them (drivers/gpu/drm/panfrost/
/// panfrost_device.h:249-315, `enum drm_panfrost_exception_type`); the
/// kernel prints the same names in its "js fault" line.
pub fn exception_name(code: u32) -> &'static str {
    match code {
        0x00 => "OK (not run)",
        0x01 => "DONE",
        0x02 => "INTERRUPTED",
        0x03 => "STOPPED",
        0x04 => "TERMINATED",
        0x08 => "ACTIVE",
        0x40 => "JOB_CONFIG_FAULT",
        0x41 => "JOB_POWER_FAULT",
        0x42 => "JOB_READ_FAULT",
        0x43 => "JOB_WRITE_FAULT",
        0x44 => "JOB_AFFINITY_FAULT",
        0x48 => "JOB_BUS_FAULT",
        0x50 => "INSTR_INVALID_PC",
        0x51 => "INSTR_INVALID_ENC",
        0x52 => "INSTR_TYPE_MISMATCH",
        0x53 => "INSTR_OPERAND_FAULT",
        0x54 => "INSTR_TLS_FAULT",
        0x55 => "INSTR_BARRIER_FAULT",
        0x56 => "INSTR_ALIGN_FAULT",
        0x58 => "DATA_INVALID_FAULT",
        0x59 => "TILE_RANGE_FAULT",
        0x5a => "ADDR_RANGE_FAULT",
        0x5b => "IMPRECISE_FAULT",
        0x60 => "OOM",
        0x61 => "OOM_AFBC",
        0x7f => "UNKNOWN",
        0x80 => "DELAYED_BUS_FAULT",
        0x88 => "GPU_SHAREABILITY_FAULT",
        0x89 => "SYS_SHAREABILITY_FAULT",
        0x8a => "GPU_CACHEABILITY_FAULT",
        0xc0..=0xc4 | 0xc7 => "TRANSLATION_FAULT",
        0xc8..=0xcb => "PERM_FAULT",
        0xd0..=0xd3 => "TRANSTAB_BUS_FAULT",
        0xd8..=0xdb => "ACCESS_FLAG",
        0xe0..=0xe7 => "ADDR_SIZE_FAULT",
        0xe8..=0xeb => "MEM_ATTR_FAULT",
        0xec..=0xef => "MEM_ATTR_NONCACHE",
        _ => "unlisted",
    }
}

/// A host dump of a frame for `pf_decode` (pf_decode.c says the format):
/// the GPU id, the chain heads in submit order and the buffers by GPU
/// address, so Mesa's pandecode can decode the chains without a GPU.
pub fn dump(gpu_id: u64, heads: &[u64], regions: &[(&str, u64, &[u8])]) -> Vec<u8> {
    let mut d = b"PFDUMP01".to_vec();
    d.extend_from_slice(&gpu_id.to_le_bytes());
    d.extend_from_slice(&(regions.len() as u32).to_le_bytes());
    d.extend_from_slice(&(heads.len() as u32).to_le_bytes());
    for h in heads {
        d.extend_from_slice(&h.to_le_bytes());
    }
    for (name, gpu, bytes) in regions {
        d.extend_from_slice(&gpu.to_le_bytes());
        d.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        let mut n = [0u8; 32];
        let len = name.len().min(31);
        n[..len].copy_from_slice(&name.as_bytes()[..len]);
        d.extend_from_slice(&n);
        d.extend_from_slice(bytes);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_size_is_mesas_for_rgba8() {
        // The trace of tools/mali/panfrost/tri: "Effective Tile Size: 256",
        // "Color Buffer Allocation: 1024".
        assert_eq!(tile_size(G31_TIB_BUDGET, 4), (256, 1024));
    }

    #[test]
    fn hierarchy_mask_is_mesas() {
        // TILER_FEATURES 0x209 (the board): two levels, 0x82 for 64x64 with
        // the 128 MiB heap, as the trace's "Hierarchy Mask: 130".
        assert_eq!(hierarchy_mask(64, 64, 2, 128 << 20), 0x82);
        // A frame wider than 8 levels cover moves the mask up.
        assert_eq!(hierarchy_mask(4096, 16, 2, 128 << 20), 0x82 << 1);
        // Eight levels or more: all of them, as long as the bins fit.
        assert_eq!(hierarchy_mask(64, 64, 8, 128 << 20), 0xff);
        // A heap too small for the finer levels' bins drops them
        // (64x64: 16 + 4 + 1 + ... bins; 8 pointers of 8 bytes per 8 bins).
        assert_eq!(bins_pointer_size(64, 64, 0xff), 4 * 64);
        assert_eq!(hierarchy_mask(64, 64, 8, 4 * 64), 0xfe);
    }

    #[test]
    fn chain_links_and_numbers_like_pan_jc() {
        let mut l = Layout::new(0x1000_0000, 4096);
        let a = l.alloc("a", 128, 64);
        let b = l.alloc("b", 128, 64);
        let mut c = Chain::default();
        assert_eq!(c.add_job(&mut l, a, JobType::VERTEX, false, 0).unwrap(), 1);
        assert_eq!(c.add_job(&mut l, b, JobType::TILER, false, 1).unwrap(), 2);
        assert_eq!(c.first_job, a);
        let h = JobHeader::unpack(l.bytes[0..32].try_into().unwrap()).unwrap();
        assert_eq!((h.index, h.next), (1, b));
        let h = JobHeader::unpack(l.bytes[128..160].try_into().unwrap()).unwrap();
        assert_eq!((h.index, h.dependency_1, h.dependency_2, h.next), (2, 1, 0, 0));
    }

    #[test]
    fn a_second_tiling_job_waits_for_the_first() {
        let mut l = Layout::new(0x1000_0000, 4096);
        let a = l.alloc("a", 128, 64);
        let b = l.alloc("b", 128, 64);
        let mut c = Chain::default();
        c.add_job(&mut l, a, JobType::INDEXED_VERTEX, false, 0).unwrap();
        c.add_job(&mut l, b, JobType::INDEXED_VERTEX, false, 0).unwrap();
        let h = JobHeader::unpack(l.bytes[128..160].try_into().unwrap()).unwrap();
        assert_eq!(h.dependency_2, 1);
    }

    #[test]
    fn dump_layout_is_pf_decodes() {
        let d = dump(0x7093_0000, &[0x40, 0x80], &[("a", 0x1000, &[1, 2, 3])]);
        assert_eq!(&d[..8], b"PFDUMP01");
        assert_eq!(u64::from_le_bytes(d[8..16].try_into().unwrap()), 0x7093_0000);
        assert_eq!(&d[16..24], &[1, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(u64::from_le_bytes(d[32..40].try_into().unwrap()), 0x80);
        assert_eq!(u64::from_le_bytes(d[40..48].try_into().unwrap()), 0x1000);
        assert_eq!(u64::from_le_bytes(d[48..56].try_into().unwrap()), 3);
        assert_eq!(&d[56..58], b"a\0");
        assert_eq!(&d[88..], &[1, 2, 3]);
    }

    #[test]
    fn sample_positions_decode_as_the_trace() {
        // pandecode prints each position minus 128: "(0, 0)" for the first
        // and the origin, "(-128, -128)" for the rest.
        let b = single_sample_positions();
        assert_eq!(&b[0..4], &[128, 0, 128, 0]);
        assert_eq!(&b[128..132], &[128, 0, 128, 0]);
        assert!(b[4..128].iter().all(|&x| x == 0));
    }
}
