// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A program's thread-local storage in the frame's local storage
//! descriptor (plan #494 item mali-tls-alloc).
//!
//! Mesa 26.2.1 keeps some constant-written local arrays that a loop counter
//! reads in thread-local storage (`STORE.i16`/`LOAD.i16` on
//! `thread_local_pointer`; docs/notes/mali-deqp-idxloc.md, IL-5). The
//! program then reports its bytes a thread (`info.tls_size`), and panfrost
//! sizes one buffer for every thread the GPU runs at once
//! (`panfrost_batch_get_scratchpad`, `pan_get_total_stack_size`) and names
//! it in the batch's Local Storage (`GENX(pan_emit_tls)`: the TLS Size
//! shift, packed addressing, the base pointer in 256-byte units).
//!
//! The frame here is one clear and one draw of two placeholder binaries
//! (the descriptors do not depend on the code). A program that reports 0
//! leaves every byte as before; one that reports a size gets a 4096-aligned
//! buffer of the GPU's thread count and the descriptor names it; a frame
//! whose program needs storage it was not given is refused before anything
//! is written.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_tls_alloc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "gpu-mali", not(feature = "report-es2")))]

use yakogl::mali::arena::Arena;
use yakogl::mali::cs::Stream;
use yakogl::mali::frame::*;
use yakogl::mali::genxml::v10::*;

const DESC: u64 = 0x1000_0000;
const CODE: u64 = 0x2000_0000;
const SPDS: u64 = 0x3000_0000;
const CTX: u64 = 0x4000_0000;
/// Not 4096-aligned, so the buffer's own alignment is what is checked.
const SCRATCH: u64 = 0x5000_0100;
const TARGET: u64 = 0x6000_0000;
const VERTICES: u64 = 0x7000_0000;

/// The OK3572-C's GPU: `THREAD_MAX_THREADS` 0x400, `SHADER_PRESENT` 0x1
/// (docs/notes/mali-g310-vs-g610.md).
const OK3572: GpuThreads = GpuThreads { per_core: 0x400, core_id_range: 1 };

const VS_SYSVALS: [Sysval; 2] = [Sysval::ViewportScale, Sysval::ViewportOffset];
const VS_PUSH: [PushWord; 4] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 1, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 1, component: 1 },
];

fn meta(stage: ShaderStage) -> ShaderMeta<'static> {
    let vertex = stage == ShaderStage::VERTEX;
    ShaderMeta {
        stage,
        register_allocation: ShaderRegisterAllocation::_32_PER_THREAD,
        preload: if vertex { 0x3800 } else { 0x3000 },
        secondary: None,
        info: StageInfo {
            sysvals: if vertex { &VS_SYSVALS } else { &[] },
            push: if vertex { &VS_PUSH } else { &[] },
            ubo: &[],
            varyings: 0,
            varying_bytes: 0,
            no_psiz_offset: None,
            colour_outputs: if vertex { 0 } else { 1 },
            samples_texture: false,
            requires_helper_threads: false,
            can_discard: false,
            writes_depth: false,
            writes_stencil: false,
            writes_coverage: false,
            writes_global: false,
            uses_flat_shading: false,
        },
    }
}

/// A frame built with programs of these TLS sizes.
struct Built {
    desc: Vec<u8>,
    words: Vec<u64>,
    /// `end_frame`'s answer.
    frame: Result<Frame, FrameError>,
    /// The open frame as `end_frame` took it.
    open: OpenFrame,
    /// The scratch arena's bytes taken.
    scratch_used: usize,
}

/// `alloc`: whether the caller gives the frame its thread-local storage
/// (`alloc_thread_storage`) before ending it.
fn build(vs_tls: u32, fs_tls: u32, alloc: bool) -> Built {
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x2000], vec![0u8; 0x400], vec![0u8; 0x100], vec![0u8; 0x400]);
    let mut scratch_m = vec![0u8; 0x90000];
    let mut words = vec![0u64; 128];
    let (frame, open, scratch_used);
    {
        let mut code = Arena::new("code", CODE, &mut code_m).expect("arena");
        let mut spds = Arena::new("spds", SPDS, &mut spd_m).expect("arena");
        let bin = [0x11u8; 56];
        let mut vs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::VERTEX)).expect("vs");
        let mut fs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::FRAGMENT)).expect("fs");
        assert_eq!((vs.tls_size, fs.tls_size), (0, 0), "an uploaded program reports no storage");
        vs.tls_size = vs_tls;
        fs.tls_size = fs_tls;
        let mut c = Arena::new("ctx", CTX, &mut ctx_m).expect("arena");
        let ctx = build_context(&mut c, 0x8000_0000, 2 << 20, 0x9000_0000, 8, TileBudget::G610).expect("context");
        let attributes = [VertexAttribute {
            buffer: VertexBuffer { gpu: VERTICES, size: 1 << 16 },
            offset: 0,
            stride: 8,
            components: 2,
            component: Default::default(),
            instance_divisor: 0,
        }];
        let t =
            Target { gpu: TARGET, width: 64, height: 64, row_stride: 256, format: TargetFormat::Rgba8888, samples: 1 };
        let d = DrawCall {
            zs: DepthStencilState::OFF,
            colour_mask: 0xf,
            front_cw: false,
            cull: Cull::None,
            textures: &[],
            vs_textures: &[],
            occlusion_query: None,
            alpha_to_coverage: false,
            blend_shader: None,
            vs: &vs,
            fs: &fs,
            primitive: Topology::Triangles,
            first_vertex: 0,
            vertex_count: 6,
            instance_count: 1,
            indices: None,
            attributes: &attributes,
            viewport: Viewport { x: 0, y: 0, width: 64, height: 64, near: 0.0, far: 1.0 },
            scissor: None,
            line_width: 1.0,
            flip_y: false,
            blend_color: [0.0; 4],
            blend: None,
            polygon_offset: None,
            sample_mask: 0xf,
            vs_uniforms: &[],
            fs_uniforms: &[],
        };
        let mut desc = Arena::new("desc", DESC, &mut desc_m).expect("arena");
        let mut cs = Stream::new(&mut words, 92);
        let mut o = begin_frame(&mut desc, &mut cs).expect("begin");
        add_draw(&mut o, &mut desc, &mut cs, &ctx, &t, false, &d).expect("draw");
        let mut scratch = Arena::new("scratch", SCRATCH, &mut scratch_m).expect("arena");
        if alloc {
            alloc_thread_storage(&mut o, &mut scratch, OK3572).expect("thread storage");
            /* a second call with the frame's storage already big enough takes nothing */
            let top = scratch.top();
            alloc_thread_storage(&mut o, &mut scratch, OK3572).expect("thread storage again");
            assert_eq!(scratch.top(), top, "the frame's storage is allocated once");
        }
        scratch_used = scratch.top();
        open = o;
        frame = end_frame(&o, &mut desc, &mut cs, &ctx, &t, [0.0, 0.0, 1.0, 1.0], None);
        let n = cs.words().len();
        words.truncate(n);
    }
    Built { desc: desc_m, words, frame, open, scratch_used }
}

fn local_storage_of(b: &Built) -> LocalStorage {
    let tls = b.open.layout.tls.expect("the frame's local storage");
    let at = (tls.gpu - DESC) as usize;
    LocalStorage::unpack(b.desc[at..at + 32].try_into().expect("32 bytes")).expect("unpacks")
}

#[test]
fn a_program_without_thread_storage_changes_nothing() {
    let plain = build(0, 0, false);
    let asked = build(0, 0, true);
    plain.frame.as_ref().expect("the frame builds");
    asked.frame.as_ref().expect("the frame builds");
    assert_eq!(asked.open.tls_size, 0);
    assert_eq!(asked.open.thread_storage, None, "no storage is bound");
    assert_eq!(asked.scratch_used, 0, "no storage is allocated");
    assert_eq!(local_storage_of(&asked), LocalStorage::default(), "Mesa's default descriptor");
    assert_eq!(plain.desc, asked.desc, "every descriptor byte is the same");
    assert_eq!(plain.words, asked.words, "every stream word is the same");
}

#[test]
fn a_program_with_thread_storage_gets_a_buffer_of_the_gpu_s_threads() {
    let plain = build(0, 0, false);
    /* 80 bytes a thread: 5 units of 16, rounded up to 8 (shift 3), 128
     * bytes a thread for 1024 threads of one core */
    let b = build(0, 80, true);
    b.frame.as_ref().expect("the frame builds");
    assert_eq!(b.open.tls_size, 80, "the frame takes the program's size");
    let s = b.open.thread_storage.expect("the frame's storage");
    assert_eq!(s.tls_size, 80);
    assert!(s.gpu.is_multiple_of(4096), "4096-aligned: {:#x}", s.gpu);
    assert!(s.gpu >= SCRATCH, "in the caller's arena");
    let end = (s.gpu - SCRATCH) as usize + 128 * 1024;
    assert_eq!(b.scratch_used, end, "the buffer is 128 bytes x 1024 threads x 1 core");
    let ls = local_storage_of(&b);
    assert_eq!(ls.tls_size, 3, "TLS Size: log2 of 16-byte units");
    assert_eq!(ls.tls_address_mode, AddressMode::PACKED);
    assert_eq!(ls.tls_base_pointer, s.gpu >> 8, "the base in 256-byte units");
    assert_eq!(ls.tls_base_pointer << 8, s.gpu);
    assert_eq!(ls.wls_instances, LocalStorage::NO_WORKGROUP_MEM, "no workgroup memory");
    assert_eq!(ls.wls_base_pointer, 0);
    /* nothing else moves: the descriptor is the only difference */
    let tls = (b.open.layout.tls.expect("tls").gpu - DESC) as usize;
    let mut want = plain.desc.clone();
    want[tls..tls + 32].copy_from_slice(&ls.pack().expect("packs"));
    assert_eq!(b.desc, want, "only the local storage descriptor differs");
    assert_eq!(b.words, plain.words, "every stream word is the same");
}

#[test]
fn the_frame_takes_the_largest_of_its_programs() {
    let b = build(300, 40, true);
    b.frame.as_ref().expect("the frame builds");
    assert_eq!(b.open.tls_size, 300);
    /* 300 bytes: 19 units, shift 5, 512 bytes a thread */
    assert_eq!(local_storage_of(&b).tls_size, 5);
    let s = b.open.thread_storage.expect("storage");
    assert_eq!(b.scratch_used, (s.gpu - SCRATCH) as usize + 512 * 1024);
}

#[test]
fn a_frame_not_given_its_thread_storage_is_refused() {
    let b = build(16, 0, false);
    assert_eq!(b.frame.err(), Some(FrameError::Invalid(INVALID_THREAD_STORAGE)));
    /* nor storage too small for the frame's programs, nor unaligned */
    let small = ThreadStorage { gpu: 0x10_0000, tls_size: 16 };
    assert_eq!(local_storage(32, Some(small)).err(), Some(FrameError::Invalid(INVALID_THREAD_STORAGE)));
    let unaligned = ThreadStorage { gpu: 0x10_0100, tls_size: 64 };
    assert_eq!(local_storage(32, Some(unaligned)).err(), Some(FrameError::Invalid(INVALID_THREAD_STORAGE)));
    assert_eq!(local_storage(0, None), Ok(LocalStorage::default()));
}

#[test]
fn the_sizes_are_mesa_s() {
    /* pan_get_stack_shift: log2(ceil(s / 16)), rounded up */
    for (bytes, shift) in [(0, 0), (1, 0), (16, 0), (17, 1), (32, 1), (33, 2), (80, 3), (128, 3), (129, 4)] {
        assert_eq!(tls_stack_shift(bytes), shift, "{bytes} bytes");
    }
    /* the T6's G610: SHADER_PRESENT 0x50005 is core ids 0..18, 2048 threads */
    let t6 = GpuThreads::of(2048, 0x50005);
    assert_eq!(t6, GpuThreads { per_core: 2048, core_id_range: 19 });
    assert_eq!(GpuThreads::of(0x400, 0x1), OK3572);
    /* pan_get_total_stack_size: ALIGN(s, 16) to a power of two */
    assert_eq!(tls_total_bytes(0, t6), Some(0));
    assert_eq!(tls_total_bytes(80, t6), Some(128 * 2048 * 19));
    assert_eq!(tls_total_bytes(48, OK3572), Some(64 * 1024));
    assert_eq!(tls_total_bytes(64, OK3572), Some(64 * 1024));
}
