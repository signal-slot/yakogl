// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Whether a GPU could run a kick's job chains, asked of the finished frame
//! in host memory: the G31 mock (src/mock_g31.rs) refuses a kick this
//! refuses, so every test on it asks. The builder's own checks see one draw
//! at a time; a job that a refused draw left behind in the chain, with other
//! descriptors written over it since, is seen only in the whole.
//!
//! [`check`] follows both chains and wants:
//!
//! - job headers as pan_jc.h writes them (Mesa 26.2.1, src/panfrost/lib/):
//!   the indices 1, 2, ... in the order of the chain, a job's own
//!   dependency an earlier job, a tiling job's second one the tiling job
//!   before it, no status yet;
//! - of the vertex/tiler chain vertex, tiler and indexed-vertex jobs alone,
//!   each over before the frame's framebuffer descriptor starts, and no two
//!   on the same bytes: the end of a frame is written after its draws;
//! - of the fragment chain one fragment job, the last thing the frame wrote
//!   in its descriptor buffer;
//! - every address in a Draw descriptor of a job or of a frame shader in a
//!   buffer, not past what the frame wrote, and the program of its Renderer
//!   State in an executable buffer;
//! - a job's indices at a multiple of their size: the G31 refuses a job
//!   whose u16 indices lie at an odd address (DATA_INVALID_FAULT, measured on
//!   the Orange Pi Zero 2W), and asked of the other sizes alike;
//! - each surface of a texture, its address and its rows, at a multiple of 64
//!   bytes, as Mesa lays them out (`pan_linear_or_tiled_row_align_req`,
//!   pan_layout.h:165-227): the G31 refuses a frame whose preload reads a
//!   surface 32 bytes past one (the same fault, issue #37636). A render
//!   target at such an address was written there right.

use yakogl::osal::mali::OsalMaliJobKick;
use yakogl::osal::OSAL_MEM_GPU_EXEC;
use yakogl_mali_genxml::v7::{
    ComputeJob, Draw, FragmentJob, FragmentJobPayload, FramebufferParameters, IndexType, IndexedVertexJob, JobHeader,
    JobType, PrePostFrameShaderMode, Primitive, SurfaceWithStride, Texture, TextureDimension, TilerJob, TilerPointer,
};

/// A buffer: its GPU address, its bytes and its OSAL flags.
pub type Buffer = (u64, &'static mut [u8], u32);

struct Frame<'a> {
    bufs: &'a [Buffer],
    /// The fragment job: nothing of the frame lies past it in its buffer.
    last: u64,
}

impl Frame<'_> {
    fn buffer(&self, gpu: u64, len: usize) -> Option<&Buffer> {
        self.bufs.iter().find(|(at, b, _)| gpu >= *at && gpu + len as u64 <= at + b.len() as u64)
    }

    fn read<const N: usize>(&self, gpu: u64) -> Result<[u8; N], String> {
        let (at, b, _) = self.buffer(gpu, N).ok_or_else(|| format!("{gpu:#x} is in no buffer"))?;
        let from = (gpu - at) as usize;
        Ok(b[from..from + N].try_into().expect("N bytes"))
    }

    fn header(&self, gpu: u64, index: u32, tiler_dep: u32) -> Result<JobHeader, String> {
        let h = JobHeader::unpack(&self.read(gpu)?).map_err(|e| e.to_string())?;
        let tiling = h.type_ == JobType::TILER || h.type_ == JobType::INDEXED_VERTEX;
        let fresh = h.exception_status == 0 && h.first_incomplete_task == 0 && h.fault_pointer == 0;
        let deps = h.dependency_1 < index && h.dependency_2 == if tiling { tiler_dep } else { 0 };
        if h.index == index && fresh && deps {
            Ok(h)
        } else {
            Err(format!("no header of job {index} (the last tiling job {tiler_dep}): {h:?}"))
        }
    }

    /// An address a descriptor holds: of something the frame can have.
    fn address(&self, name: &str, gpu: u64) -> Result<(), String> {
        let Some((at, b, _)) = self.buffer(gpu, 1) else {
            return Err(format!("{name} {gpu:#x} is in no buffer"));
        };
        if gpu >= self.last && self.last >= *at && self.last < at + b.len() as u64 {
            return Err(format!("{name} {gpu:#x} is past the frame's last descriptor"));
        }
        Ok(())
    }

    fn draw(&self, gpu: u64) -> Result<(), String> {
        let d = Draw::unpack(&self.read(gpu)?).map_err(|e| e.to_string())?;
        for (name, a) in [
            ("position", d.position),
            ("uniform_buffers", d.uniform_buffers),
            ("textures", d.textures),
            ("samplers", d.samplers),
            ("push_uniforms", d.push_uniforms),
            ("attribute_buffers", d.attribute_buffers),
            ("attributes", d.attributes),
            ("varying_buffers", d.varying_buffers),
            ("varyings", d.varyings),
            ("viewport", d.viewport),
            ("occlusion", d.occlusion),
        ] {
            if a != 0 {
                self.address(name, a)?;
            }
        }
        self.address("state", d.state)?;
        /* the Renderer State's texture count */
        let count = self.read::<12>(d.state)?;
        self.textures(d.textures, u16::from_le_bytes([count[10], count[11]]).into())?;
        self.address("thread_storage", d.thread_storage)?;
        /* the Renderer State's first field; the empty fragment shader is
         * none (its low bits are flags) */
        let shader = u64::from_le_bytes(self.read(d.state)?);
        let exec = |b: &Buffer| b.2 & OSAL_MEM_GPU_EXEC != 0;
        if shader >> 4 != 0 && !self.buffer(shader & !0xf, 16).is_some_and(exec) {
            return Err(format!("shader {shader:#x} is in no executable buffer"));
        }
        Ok(())
    }

    /// The surfaces of the `n` Texture descriptors at `gpu`.
    fn textures(&self, gpu: u64, n: u32) -> Result<(), String> {
        for k in 0..u64::from(n) {
            let t = Texture::unpack(&self.read(gpu + k * Texture::LENGTH as u64)?).map_err(|e| e.to_string())?;
            let faces = if t.dimension == TextureDimension::CUBE { 6 } else { 1 };
            for s in 0..u64::from(t.levels * t.array_size * faces) {
                let at = t.surfaces + s * SurfaceWithStride::LENGTH as u64;
                let s = SurfaceWithStride::unpack(&self.read(at)?).map_err(|e| e.to_string())?;
                self.address("surface", s.pointer)?;
                if !s.pointer.is_multiple_of(64) || s.row_stride % 64 != 0 {
                    return Err(format!("texture {k} has a surface at {:#x}, {} bytes a row", s.pointer, s.row_stride));
                }
            }
        }
        Ok(())
    }

    fn tiler(&self, gpu: u64) -> Result<(), String> {
        let t = TilerPointer::unpack(&self.read(gpu)?).map_err(|e| e.to_string())?;
        self.address("tiler", t.address)
    }

    /// The indices of a tiling job's Primitive.
    fn primitive(&self, gpu: u64) -> Result<(), String> {
        let p = Primitive::unpack(&self.read(gpu)?).map_err(|e| e.to_string())?;
        let size = match p.index_type {
            IndexType::UINT16 => 2,
            IndexType::UINT32 => 4,
            _ => 1,
        };
        if p.indices.is_multiple_of(size) {
            Ok(())
        } else {
            Err(format!("indices of {size} bytes at {:#x}", p.indices))
        }
    }

    /// One job of the vertex/tiler chain: its bytes.
    fn job(&self, at: u64, kind: JobType) -> Result<usize, String> {
        match kind {
            JobType::INDEXED_VERTEX => {
                self.tiler(at + IndexedVertexJob::TILER_OFFSET as u64)?;
                self.primitive(at + IndexedVertexJob::PRIMITIVE_OFFSET as u64)?;
                self.draw(at + IndexedVertexJob::FRAGMENT_DRAW_OFFSET as u64)?;
                self.draw(at + IndexedVertexJob::VERTEX_DRAW_OFFSET as u64)?;
                Ok(IndexedVertexJob::LENGTH)
            }
            JobType::TILER => {
                self.tiler(at + TilerJob::TILER_OFFSET as u64)?;
                self.primitive(at + TilerJob::PRIMITIVE_OFFSET as u64)?;
                self.draw(at + TilerJob::DRAW_OFFSET as u64)?;
                Ok(TilerJob::LENGTH)
            }
            JobType::VERTEX => {
                self.draw(at + ComputeJob::DRAW_OFFSET as u64)?;
                Ok(ComputeJob::LENGTH)
            }
            t => Err(format!("a {t:?} job in the vertex/tiler chain")),
        }
    }
}

/// Why the GPU could not run kick `k`, whose memory is `bufs`.
pub fn check(k: &OsalMaliJobKick, bufs: &[Buffer]) -> Result<(), String> {
    let f = Frame { bufs, last: if k.fragment == 0 { u64::MAX } else { k.fragment } };
    let mut end = u64::MAX;
    if k.fragment != 0 {
        let what = |e: String| format!("the fragment job at {:#x}: {e}", k.fragment);
        let h = f.header(k.fragment, 1, 0).map_err(what)?;
        if h.type_ != JobType::FRAGMENT || h.next != 0 {
            return Err(what(format!("{h:?}")));
        }
        let p = FragmentJobPayload::unpack(&f.read(k.fragment + FragmentJob::PAYLOAD_OFFSET as u64).map_err(what)?)
            .map_err(|e| what(e.to_string()))?;
        /* the low bits are the tag of what follows the descriptor */
        end = p.framebuffer & !63;
        f.address("framebuffer", end).map_err(what)?;
        let p = FramebufferParameters::unpack(&f.read(end).map_err(what)?).map_err(|e| what(e.to_string()))?;
        for (i, m) in [p.pre_frame_0, p.pre_frame_1, p.post_frame].into_iter().enumerate() {
            if m != PrePostFrameShaderMode::NEVER {
                let at = p.frame_shader_dcds + (Draw::LENGTH * i) as u64;
                f.draw(at).map_err(|e| what(format!("frame shader {i}: {e}")))?;
                end = end.min(p.frame_shader_dcds);
            }
        }
    }
    let same_buffer = |a: u64, b: u64| f.buffer(a, 1).is_some_and(|x| b >= x.0 && b - x.0 < x.1.len() as u64);
    let (mut at, mut index, mut tiler_dep) = (k.vertex_tiler, 0, 0);
    let mut jobs = Vec::new();
    while at != 0 {
        index += 1;
        let what = |e: String| format!("job {index} of the vertex/tiler chain at {at:#x}: {e}");
        let h = f.header(at, index, tiler_dep).map_err(what)?;
        let len = f.job(at, h.type_).map_err(what)?;
        if same_buffer(at, end) && at + len as u64 > end {
            return Err(what(format!("the frame's end, from {end:#x}, is written over it")));
        }
        if h.type_ != JobType::VERTEX {
            tiler_dep = index;
        }
        jobs.push((at, len));
        at = h.next;
    }
    jobs.sort_unstable();
    match jobs.windows(2).find(|w| w[0].0 + w[0].1 as u64 > w[1].0) {
        Some(w) => Err(format!("two jobs share memory: {:#x} and {:#x}", w[0].0, w[1].0)),
        None => Ok(()),
    }
}
