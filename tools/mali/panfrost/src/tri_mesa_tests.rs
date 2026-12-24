// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_tri`'s descriptors against Mesa 26.2.1's for the same program, field
//! by field. The constants below are the bytes Mesa's gallium driver wrote
//! for one draw of tri/pf_tri.vert and tri/pf_tri.frag on the drm-shim
//! presenting the board's G31 (tri_ref.sh's reference arm with
//! PAN_MESA_DEBUG=trace,dump: the first submit's buffer dump, at the GPU
//! VAs named). Each test unpacks Mesa's descriptor with the generated v7
//! packer, puts this frame's addresses (and the differences listed in
//! tri/tri_ref.allow, each named at its line below) in place of Mesa's,
//! and compares with this frame's descriptor unpacked: every other field
//! is Mesa's.
//!
//! Mesa drew six vertices (gl_ref.py), this frame three: the counts and the
//! sizes that follow from them are among the replaced fields.

use super::*;
use crate::tri_shaders::{self, hex};
use yakogl_mali_genxml::v7::{
    FragmentJobPayload, FramebufferParameters, JobHeader, RgbRenderTarget, TilerContext, TilerHeap,
};

include!("tri_mesa_consts.rs");

const ADDRS: Addrs = Addrs {
    desc: 0x4000_0000,
    code: 0x4100_0000,
    color: 0x4200_0000,
    heap: HeapRange { base: 0x4800_0000, size: HEAP_BYTES },
    tiler_features: 0x209,
};

/// The frame with Mesa's programs ([`Bundle::mesa_tri`], `pf_tri`'s
/// default).
fn frame() -> Frame {
    build(&ADDRS, &Bundle::mesa_tri()).unwrap()
}

/// The frame of the bundle yakogl's compile wrote for tri/pf_tri.* is the
/// frame of Mesa's programs, byte for byte: so every test here holds for it
/// too.
#[test]
fn the_compiler_s_bundle_builds_mesa_s_frame() {
    let b = Bundle::parse(include_str!("../tri/pf_tri.bundle")).unwrap();
    let (m, c) = (frame(), build(&ADDRS, &b).unwrap());
    assert_eq!(m.desc.regions, c.desc.regions);
    assert_eq!(m.desc.bytes, c.desc.bytes);
    assert_eq!(m.code.bytes, c.code.bytes);
    // and the code buffer is tri_shaders.rs's, Mesa's offsets
    assert_eq!(m.code.bytes, crate::tri_shaders::code());
}

fn mine<'a>(f: &'a Frame, name: &str) -> (u64, &'a [u8]) {
    f.desc.region(name).unwrap_or_else(|| panic!("no region {name}"))
}

fn arr<const N: usize>(b: &[u8]) -> [u8; N] {
    b[..N].try_into().expect("length")
}

fn at(f: &Frame, name: &str) -> u64 {
    mine(f, name).0
}

/// The union members a vertex Renderer State holds (v7.xml's paths).
const VS_ARM: &[&str] = &[
    "Preload.Vertex.PC",
    "Preload.Vertex.Position result address lo",
    "Preload.Vertex.Position result address hi",
    "Preload.Vertex.Vertex ID",
    "Preload.Vertex.Instance ID",
    "Secondary preload.Vertex.PC",
    "Secondary preload.Vertex.Position result address lo",
    "Secondary preload.Vertex.Position result address hi",
    "Secondary preload.Vertex.Vertex ID",
    "Secondary preload.Vertex.Instance ID",
    "Secondary shader",
];

/// The union members a fragment Renderer State holds.
const FS_ARM: &[&str] = &[
    "Preload.Fragment.PC",
    "Preload.Fragment.Coverage",
    "Preload.Fragment.Primitive ID",
    "Preload.Fragment.Primitive flags",
    "Preload.Fragment.Fragment position",
    "Preload.Fragment.Sample mask/ID",
    "Message Preload 1.Type",
    "Message Preload 1.LD_VAR.Varying Index",
    "Message Preload 1.LD_VAR.Register Format",
    "Message Preload 1.LD_VAR.Num Components",
    "Message Preload 2.Type",
    "Message Preload 2.LD_VAR.Varying Index",
    "Message Preload 2.LD_VAR.Register Format",
    "Message Preload 2.LD_VAR.Num Components",
];

fn rsd(b: &[u8], arm: &[&str]) -> RendererState {
    RendererState::unpack_as(&arr(b), arm).unwrap()
}

fn abuf(b: &[u8]) -> AttributeBuffer {
    AttributeBuffer::unpack_as(&arr(b), &["Divisor"]).unwrap()
}

#[test]
fn vertex_renderer_state() {
    let f = frame();
    let got = rsd(mine(&f, "vertex renderer state").1, VS_ARM);
    let mut want = rsd(&VS_RSD, VS_ARM);
    want.shader.shader = f.code.gpu;
    want.secondary_shader = f.code.gpu + tri_shaders::VS_VARYING_OFFSET;
    assert_eq!(got, want);
}

#[test]
fn fragment_renderer_state_and_blend() {
    let f = frame();
    let (_, b) = mine(&f, "fragment renderer state");
    let got = rsd(b, FS_ARM);
    let mut want = rsd(&FS_RSD, FS_ARM);
    want.shader.shader = f.code.gpu + tri_shaders::FS_OFFSET;
    assert_eq!(got, want);
    // The blend descriptor holds no address: Mesa's bytes.
    assert_eq!(&b[64..80], &BLEND);
}

#[test]
fn attribute_and_varying_records() {
    let f = frame();
    let got = mine(&f, "attributes").1;
    for i in 0..2 {
        let g = Attribute::unpack(&arr(&got[8 * i..])).unwrap();
        let mut w = Attribute::unpack(&arr(&ATTRS[8 * i..])).unwrap();
        // tri_ref.allow "Offset": Mesa moves the buffer base down to 64
        // bytes and the rest into the record; this frame's data is aligned.
        w.offset = 0;
        assert_eq!(g, w, "attribute {i}");
    }
    assert_eq!(mine(&f, "vertex varyings").1, &VS_VARYINGS);
    assert_eq!(mine(&f, "fragment varyings").1, &FS_VARYINGS);
}

#[test]
fn attribute_and_varying_buffers() {
    let f = frame();
    let n = 3u32;
    let got = mine(&f, "attribute buffers").1;
    let data = [at(&f, "pos data"), at(&f, "col data")];
    for i in 0..2 {
        let g = abuf(&got[16 * i..]);
        let mut w = abuf(&ATTR_BUFS[16 * i..]);
        w.pointer = data[i];
        // tri_ref.allow "Size": Mesa gives the rest of its upload buffer,
        // this frame the vertices' bytes.
        w.size = 16 * n;
        assert_eq!(g, w, "attribute buffer {i}");
    }
    assert_eq!(&got[32..48], &ATTR_BUFS[32..48]);
    let got = mine(&f, "varying buffers").1;
    let data = [at(&f, "general varyings"), at(&f, "positions")];
    for i in 0..2 {
        let g = abuf(&got[16 * i..]);
        let mut w = abuf(&VARY_BUFS[16 * i..]);
        w.pointer = data[i];
        w.size = 16 * n;
        assert_eq!(g, w, "varying buffer {i}");
    }
    assert_eq!(&got[32..48], &VARY_BUFS[32..48]);
}

#[test]
fn uniforms_samplers_storage_viewport() {
    let f = frame();
    for (name, mesa, sysvals) in [
        ("vertex uniform buffers", &VS_UBOS, "vertex sysvals"),
        ("fragment uniform buffers", &FS_UBOS, "fragment sysvals"),
    ] {
        let got = mine(&f, name).1;
        assert_eq!(&got[..8], &mesa[..8], "{name}: UBO 0");
        let g = UniformBuffer::unpack(&arr(&got[8..])).unwrap();
        let mut w = UniformBuffer::unpack(&arr(&mesa[8..])).unwrap();
        w.pointer = at(&f, sysvals);
        assert_eq!(g, w, "{name}: UBO 1");
    }
    assert_eq!(mine(&f, "vertex push uniforms").1, &VS_PUSH);
    assert_eq!(mine(&f, "fragment push uniforms").1, &FS_PUSH);
    assert_eq!(mine(&f, "vertex sampler").1, &SAMPLER);
    assert_eq!(mine(&f, "fragment sampler").1, &SAMPLER);
    assert_eq!(mine(&f, "local storage").1, &TLS);
    assert_eq!(mine(&f, "viewport").1, &VIEWPORT);
}

#[test]
fn tiler_heap_and_context() {
    let f = frame();
    let g = TilerHeap::unpack(&arr(mine(&f, "tiler heap").1)).unwrap();
    let mut w = TilerHeap::unpack(&TILER_HEAP).unwrap();
    (w.base, w.bottom, w.top) = (0x4800_0000, 0x4800_0000, 0x4800_0000 + HEAP_BYTES);
    assert_eq!(g, w);
    let g = TilerContext::unpack(&arr(mine(&f, "tiler context").1)).unwrap();
    let mut w = TilerContext::unpack(&TILER_CTX).unwrap();
    w.heap = at(&f, "tiler heap");
    assert_eq!(g, w);
}

#[test]
fn idvs_job() {
    let f = frame();
    let (job, b) = mine(&f, "idvs job");
    assert_eq!(job, f.idvs_job);
    assert_eq!(JobHeader::unpack(&arr(b)).unwrap(), JobHeader::unpack(&arr(&IDVS_JOB)).unwrap());
    let sec = |bytes: &[u8], off: usize| bytes[off..].to_vec();
    let g = Invocation::unpack(&arr(&sec(b, IndexedVertexJob::INVOCATION_OFFSET))).unwrap();
    let mut w = Invocation::unpack(&arr(&sec(&IDVS_JOB, IndexedVertexJob::INVOCATION_OFFSET))).unwrap();
    w.invocations = 2; // three vertices, not six
    assert_eq!(g, w);
    let g = Primitive::unpack(&arr(&sec(b, IndexedVertexJob::PRIMITIVE_OFFSET))).unwrap();
    let mut w = Primitive::unpack(&arr(&sec(&IDVS_JOB, IndexedVertexJob::PRIMITIVE_OFFSET))).unwrap();
    w.index_count = 3;
    assert_eq!(g, w);
    let ps = IndexedVertexJob::PRIMITIVE_SIZE_OFFSET;
    assert_eq!(&b[ps..ps + 8], &IDVS_JOB[ps..ps + 8]);
    let t = IndexedVertexJob::TILER_OFFSET;
    assert_eq!(u64::from_le_bytes(arr(&b[t..])), at(&f, "tiler context"));
    let p = IndexedVertexJob::PADDING_OFFSET;
    assert_eq!(&b[p..p + 48], &IDVS_JOB[p..p + 48]);

    let g = Draw::unpack(&arr(&sec(b, IndexedVertexJob::FRAGMENT_DRAW_OFFSET))).unwrap();
    let mut w = Draw::unpack(&arr(&sec(&IDVS_JOB, IndexedVertexJob::FRAGMENT_DRAW_OFFSET))).unwrap();
    w.position = at(&f, "positions");
    w.uniform_buffers = at(&f, "fragment uniform buffers");
    w.samplers = at(&f, "fragment sampler");
    w.push_uniforms = at(&f, "fragment push uniforms");
    w.state = at(&f, "fragment renderer state");
    w.varying_buffers = at(&f, "varying buffers");
    w.varyings = at(&f, "fragment varyings");
    w.viewport = at(&f, "viewport");
    w.thread_storage = at(&f, "local storage");
    assert_eq!(g, w);
    let g = Draw::unpack(&arr(&sec(b, IndexedVertexJob::VERTEX_DRAW_OFFSET))).unwrap();
    let mut w = Draw::unpack(&arr(&sec(&IDVS_JOB, IndexedVertexJob::VERTEX_DRAW_OFFSET))).unwrap();
    w.uniform_buffers = at(&f, "vertex uniform buffers");
    w.samplers = at(&f, "vertex sampler");
    w.push_uniforms = at(&f, "vertex push uniforms");
    w.state = at(&f, "vertex renderer state");
    w.attribute_buffers = at(&f, "attribute buffers");
    w.attributes = at(&f, "attributes");
    w.varying_buffers = at(&f, "varying buffers");
    w.varyings = at(&f, "vertex varyings");
    w.thread_storage = at(&f, "local storage");
    assert_eq!(g, w);
}

#[test]
fn framebuffer_and_render_target() {
    let f = frame();
    let (fbd, b) = mine(&f, "framebuffer");
    let g = FramebufferParameters::unpack(&arr(b)).unwrap();
    let mut w = FramebufferParameters::unpack(&FBD_PARAMS).unwrap();
    w.sample_locations = at(&f, "sample positions");
    w.tiler = at(&f, "tiler context");
    // tri_ref.allow "CRC": Mesa's texture has a CRC buffer (transaction
    // elimination), so its frame has the ZS/CRC extension and writes the
    // CRCs (and reads them when the buffer's CRCs are valid: this dump's
    // run read them); this frame's target has none.
    w.has_zs_crc_extension = false;
    w.crc_write_enable = false;
    w.empty_tile_write_enable = false;
    w.crc_read_enable = false;
    w.empty_tile_read_enable = false;
    assert_eq!(g, w);
    assert_eq!(&b[64..128], &[0u8; 64][..], "the Framebuffer's padding");
    let g = RgbRenderTarget::unpack(&arr(&b[128..])).unwrap();
    let mut w = RgbRenderTarget::unpack(&RT).unwrap();
    // tri_ref.allow "Writeback": Mesa's texture is u-interleaved tiled
    // (row stride per row of 16x16 tiles); this frame's target is linear,
    // read back row by row.
    w.writeback_block_format = yakogl_mali_genxml::v7::BlockFormat::LINEAR;
    w.writeback_buffer = yakogl_mali_genxml::v7::RtBuffer {
        base: 0x4200_0000,
        row_stride: ROW_STRIDE,
        surface_stride: ROW_STRIDE * HEIGHT,
    };
    // tri_ref.allow "Clear": gl_ref.py clears to blue, this frame to CLEAR.
    let c = u32::from_le_bytes(CLEAR);
    w.clear = yakogl_mali_genxml::v7::RtClear { color_0: c, color_1: c, color_2: c, color_3: c };
    assert_eq!(g, w);

    let (job, b) = mine(&f, "fragment job");
    assert_eq!(job, f.fragment_job);
    assert_eq!(JobHeader::unpack(&arr(b)).unwrap(), JobHeader::unpack(&arr(&FRAG_JOB)).unwrap());
    let g = FragmentJobPayload::unpack(&arr(&b[32..])).unwrap();
    let mut w = FragmentJobPayload::unpack(&arr(&FRAG_JOB[32..])).unwrap();
    // The tag: type 1, no ZS/CRC extension (Mesa: 3, with it).
    w.framebuffer = fbd | 1;
    assert_eq!(g, w);
}
