// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! The 100 cases of dEQP-GLES3.functional.fragment_out.random on the V3D
//! host back end (fix-fragout-random, plan #428). HOST-ONLY: nothing here
//! ran on a board.
//!
//! The case generator is ported from VK-GL-CTS commit
//! 93bca01861b0e3ef3c387027a9791e6d065f900c (tools/cts/deps.toml's),
//! modules/gles3/functional/es3fFragmentOutputTests.cpp, read verbatim:
//! `createRandomCase` (seed n for case n, 2-4 targets of 128x64, each output
//! a 30 % chance of an array, the output type, precision and format lists)
//! and `createProgram` (the two shaders), with de::Random as
//! tests/mali_fragment_random_cases.rs ports it (deRandom.c, deRandom.hpp).
//! Those sources are Copyright 2014 The Android Open Source Project, under
//! the Apache License 2.0, as this file is.
//!
//! The Pi 4 board run at 87881c78 (image FR2,
//! tools/cts/log/2026-11-pi4-gles3-87881c78-fbo/FR2.console.txt) has 31 Fail
//! and 19 NotSupported random cases. The generator splits them exactly
//! (`the_board_split_is_the_generators`):
//!
//! - 26 Fail "Compile failed": four targets. glLinkProgram refuses an
//!   output that ends at location 4, past the V3D's 3 draw buffers
//!   (`DRAW_TARGETS`): RC14, plan #368's. Not fixed here.
//! - 19 NotSupported: a target of RGBA32F, RG32F, R32F or R11F_G11F_B10F,
//!   which the default build does not claim (GL_EXT_color_buffer_float).
//! - 5 Fail "Image comparison failed": seeds 11, 27, 31, 43 and 64. Each has
//!   an attachment 0 without alpha (RG32I, RG8I or RG8UI) and an RGBA
//!   attachment past it whose output writes all four channels. The job
//!   state cleared the alpha bit of attachment 0's mask (its alpha rule,
//!   `target_alpha_bits` 0), and with no mask of their own COLOR_WRITE_MASKS
//!   gives RT 1..3 RT 0's nibble (driver/src/v3d/v3d_job.c), so the alpha
//!   of the RGBA target was never written. Fixed in src/v3d/state.rs
//!   `job_state`: RT 1..3 keep the application's mask. Seed 47 had the same
//!   defect (an R16F attachment 0, an RGB10_A2UI attachment 1 written as
//!   `uvec4`) and passed by chance: dEQP's alpha values for it are all 0,
//!   what the unwritten store held.
//!
//! Three tests pin the 55 cases the V3D draws (two or three targets, no
//! unclaimed format), the five included:
//!
//! - the compiler: both shaders of each case compile, and the fragment
//!   program run on the QPU interpreter writes each output to its render
//!   target as the TLB takes it (an integer one as 32-bit words with
//!   `tlb_config_32b`, a float one as f16 pairs with `tlb_config_f16`);
//! - the job state: the case drawn through the GL core as dEQP draws it
//!   (renderbuffers, glDrawBuffers, flat integer and smooth float
//!   attributes, glDrawElements) into a stand-in back end that runs the
//!   V3D's own `state::refusal` and `state::job_state`. Every render target
//!   writes every channel dEQP compares in it (the output's components, of
//!   the channels the format has), as COLOR_WRITE_MASKS is packed from the
//!   job state.
//!
//! The host cannot show the images (the LINUX OSAL reads black); the TLB
//! writes and the write masks are what decide them.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fragout_random_v3d
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, GLES_MAX_TARGETS};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{
    glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, VARYING_SLOT_VAR0};
use yakogl::shaderc::online::v3d::select::{tlb_config_32b, tlb_config_f16};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
use yakogl::shaderc::online::{lower, sema};
use yakogl::v3d::ffi::V3dJobState;
use yakogl::v3d::state;

/// The compiler and the GL context are process-wide; the tests take turns.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/* ---- de::Random (deRandom.c, deRandom.hpp) -------------------------------- */

struct Random {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl Random {
    /// deRandom_init.
    fn new(seed: u32) -> Self {
        Random {
            x: ((seed as i32).wrapping_neg() as u32) ^ 123456789,
            y: 362436069u32.wrapping_mul(seed),
            z: 521288629 ^ (seed >> 7),
            w: 88675123 ^ (seed << 3),
        }
    }
    /// deRandom_getUint32.
    fn get_u32(&mut self) -> u32 {
        let w = self.w;
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = w;
        self.w = (w ^ (w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }
    /// deRandom_getFloat: [0, 1[.
    fn get_float(&mut self) -> f32 {
        (self.get_u32() & 0x0FFF_FFFF) as f32 / (0x0FFF_FFFFu32 + 1) as f32
    }
    /// de::Random::getInt: [min, max].
    fn get_int(&mut self, min: i32, max: i32) -> i32 {
        min.wrapping_add((self.get_u32() % ((max as u32).wrapping_sub(min as u32).wrapping_add(1))) as i32)
    }
    /// de::Random::choose<T>(first, last): reservoir sampling of one item.
    fn choose<T: Copy>(&mut self, items: &[T]) -> T {
        let mut val = items[0];
        for (ndx, item) in items.iter().enumerate().skip(1) {
            if self.get_int(0, ndx as i32) < 1 {
                val = *item;
            }
        }
        val
    }
}

/* ---- createRandomCase and createProgram ----------------------------------- */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Float,
    Int,
    Uint,
}

/// `outputTypes`: (GLSL name, class, components).
const TYPES: [(&str, Class, u32); 12] = [
    ("float", Class::Float, 1),
    ("vec2", Class::Float, 2),
    ("vec3", Class::Float, 3),
    ("vec4", Class::Float, 4),
    ("int", Class::Int, 1),
    ("ivec2", Class::Int, 2),
    ("ivec3", Class::Int, 3),
    ("ivec4", Class::Int, 4),
    ("uint", Class::Uint, 1),
    ("uvec2", Class::Uint, 2),
    ("uvec3", Class::Uint, 3),
    ("uvec4", Class::Uint, 4),
];
const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];
const FLOAT_FORMATS: [GLenum; 16] = [
    GL_RGBA32F,
    GL_RGBA16F,
    GL_R11F_G11F_B10F,
    GL_RG32F,
    GL_RG16F,
    GL_R32F,
    GL_R16F,
    GL_RGBA8,
    GL_SRGB8_ALPHA8,
    GL_RGB10_A2,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGB8,
    GL_RGB565,
    GL_RG8,
    GL_R8,
];
const INT_FORMATS: [GLenum; 9] =
    [GL_RGBA32I, GL_RGBA16I, GL_RGBA8I, GL_RG32I, GL_RG16I, GL_RG8I, GL_R32I, GL_R16I, GL_R8I];
const UINT_FORMATS: [GLenum; 10] =
    [GL_RGBA32UI, GL_RGBA16UI, GL_RGBA8UI, GL_RGB10_A2UI, GL_RG32UI, GL_RG16UI, GL_RG8UI, GL_R32UI, GL_R16UI, GL_R8UI];

/// The formats of GL_EXT_color_buffer_float, which the default build does
/// not claim: a case with one is NotSupported.
const UNCLAIMED: [GLenum; 4] = [GL_RGBA32F, GL_RG32F, GL_R32F, GL_R11F_G11F_B10F];

/// The channels a colour format has (R, RG, RGB or RGBA).
fn channels(f: GLenum) -> u32 {
    match f {
        GL_R8 | GL_R16F | GL_R32F | GL_R8I | GL_R16I | GL_R32I | GL_R8UI | GL_R16UI | GL_R32UI => 1,
        GL_RG8 | GL_RG16F | GL_RG32F | GL_RG8I | GL_RG16I | GL_RG32I | GL_RG8UI | GL_RG16UI | GL_RG32UI => 2,
        GL_RGB8 | GL_RGB565 | GL_R11F_G11F_B10F => 3,
        _ => 4,
    }
}

/// `FragmentOutput`: one `out` of the fragment shader.
#[derive(Clone, Debug)]
struct Output {
    ty: usize,
    precision: &'static str,
    location: u32,
    /// 0: not an array.
    array_len: u32,
}

impl Output {
    fn vectors(&self) -> u32 {
        self.array_len.max(1)
    }
    fn class(&self) -> Class {
        TYPES[self.ty].1
    }
    fn components(&self) -> u32 {
        TYPES[self.ty].2
    }
}

#[derive(Clone, Debug)]
struct Case {
    seed: u32,
    outputs: Vec<Output>,
    /// One per colour attachment, attachment n at location n.
    formats: Vec<GLenum>,
}

impl Case {
    /// The output vector at each location, in location order: (output,
    /// element).
    fn locations(&self) -> Vec<(usize, u32)> {
        self.outputs.iter().enumerate().flat_map(|(n, o)| (0..o.vectors()).map(move |e| (n, e))).collect()
    }
    /// The V3D drew it at the board run: two or three targets (DRAW_TARGETS
    /// was 3 then; it is 4 since plan #505, and the four-target seeds are
    /// tests/es3_mrt4_fragout_random_v3d.rs's) and no format of
    /// GL_EXT_color_buffer_float.
    fn drawn(&self) -> bool {
        !self.rc14() && !self.not_supported()
    }
    fn rc14(&self) -> bool {
        self.formats.len() == 4
    }
    fn not_supported(&self) -> bool {
        self.formats.iter().any(|f| UNCLAIMED.contains(f))
    }
}

/// createRandomCase(context, 2, 4, seed).
fn random_case(seed: u32) -> Case {
    let mut rnd = Random::new(seed);
    let num_targets = rnd.get_int(2, 4) as u32;
    let types: Vec<usize> = (0..TYPES.len()).collect();
    let mut outputs = Vec::new();
    let mut out_types = Vec::new();
    let mut cur = 0;
    while cur < num_targets {
        let use_array = rnd.get_float() < 0.3;
        let array_len = if use_array { rnd.get_int(1, (num_targets - cur) as i32) as u32 } else { 0 };
        let ty = rnd.choose(&types);
        let precision = rnd.choose(&PRECISIONS);
        let o = Output { ty, precision, location: cur, array_len };
        cur += o.vectors();
        out_types.extend((0..o.vectors()).map(|_| ty));
        outputs.push(o);
    }
    let formats = out_types
        .iter()
        .map(|&t| match TYPES[t].1 {
            Class::Float => rnd.choose(&FLOAT_FORMATS),
            Class::Int => rnd.choose(&INT_FORMATS),
            Class::Uint => rnd.choose(&UINT_FORMATS),
        })
        .collect();
    Case { seed, outputs, formats }
}

/// createProgram: (vertex, fragment) sources. Attribute `in<n>` or
/// `in<n>_<e>` feeds varying `var<n>[_<e>]`, flat for an integer type.
fn sources(c: &Case) -> (String, String) {
    let mut vtx = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut frag = String::from("#version 300 es\n");
    for (n, o) in c.outputs.iter().enumerate() {
        let name = TYPES[o.ty].0;
        let float = o.class() == Class::Float;
        let interp = if float { "smooth" } else { "flat" };
        let ip = if float { "highp" } else { o.precision };
        if o.array_len > 0 {
            for e in 0..o.array_len {
                vtx += &format!("in {ip} {name} in{n}_{e};\n{interp} out {ip} {name} var{n}_{e};\n");
                frag += &format!("{interp} in {ip} {name} var{n}_{e};\n");
            }
            frag += &format!("layout(location = {}) out {} {name} out{n}[{}];\n", o.location, o.precision, o.array_len);
        } else {
            vtx += &format!("in {ip} {name} in{n};\n{interp} out {ip} {name} var{n};\n");
            frag += &format!(
                "{interp} in {ip} {name} var{n};\nlayout(location = {}) out {} {name} out{n};\n",
                o.location, o.precision
            );
        }
    }
    vtx += "\nvoid main()\n{\n    gl_Position = a_position;\n";
    frag += "\nvoid main()\n{\n";
    for (n, o) in c.outputs.iter().enumerate() {
        if o.array_len > 0 {
            for e in 0..o.array_len {
                vtx += &format!("\tvar{n}_{e} = in{n}_{e};\n");
                frag += &format!("\tout{n}[{e}] = var{n}_{e};\n");
            }
        } else {
            vtx += &format!("\tvar{n} = in{n};\n");
            frag += &format!("\tout{n} = var{n};\n");
        }
    }
    vtx += "}\n";
    frag += "}\n";
    (vtx, frag)
}

/// Attribute name of location `loc`'s input vector.
fn input_name(c: &Case, loc: usize) -> String {
    let (n, e) = c.locations()[loc];
    if c.outputs[n].array_len > 0 {
        format!("in{n}_{e}")
    } else {
        format!("in{n}")
    }
}

/* ---- the board's split ---------------------------------------------------- */

/// FR2 at 87881c78: the 26 "Compile failed" seeds (link log "fragment output
/// at location N ends at 4, beyond the 3 draw buffers").
const BOARD_COMPILE_FAILED: [u32; 26] =
    [0, 8, 17, 21, 24, 25, 29, 33, 41, 45, 55, 56, 66, 67, 70, 71, 72, 75, 78, 79, 82, 86, 88, 90, 94, 96];
/// FR2 at 87881c78: the 5 "Image comparison failed" seeds.
const BOARD_IMAGE_FAILED: [u32; 5] = [11, 27, 31, 43, 64];
/// FR2 at 87881c78: the 19 NotSupported seeds.
const BOARD_NOT_SUPPORTED: [u32; 19] = [5, 7, 26, 28, 32, 37, 39, 40, 46, 48, 51, 59, 63, 73, 74, 76, 80, 81, 95];

/// The generator gives the board's three lists: four targets are exactly
/// the 26 compile failures (RC14, plan #368: an output past location 2), an
/// unclaimed float format exactly the 19 NotSupported, and the 5 image
/// failures are among the 55 cases the V3D draws. The NotSupported check
/// comes first in dEQP's `init`, so a four-target case with an unclaimed
/// format is NotSupported, not RC14.
#[test]
fn the_board_split_is_the_generators() {
    let cases: Vec<Case> = (0..100).map(random_case).collect();
    let ns: Vec<u32> = cases.iter().filter(|c| c.not_supported()).map(|c| c.seed).collect();
    let rc14: Vec<u32> = cases.iter().filter(|c| c.rc14() && !c.not_supported()).map(|c| c.seed).collect();
    let drawn: Vec<u32> = cases.iter().filter(|c| c.drawn()).map(|c| c.seed).collect();
    let mut want_ns = BOARD_NOT_SUPPORTED.to_vec();
    want_ns.sort();
    assert_eq!(ns, want_ns, "NotSupported");
    assert_eq!(rc14, BOARD_COMPILE_FAILED.to_vec(), "four targets: RC14");
    assert_eq!(drawn.len(), 55);
    for s in BOARD_IMAGE_FAILED {
        assert!(drawn.contains(&s), "image failure {s} is drawn");
    }
    for c in cases.iter().filter(|c| c.rc14() && !c.not_supported()) {
        let last = c.outputs.last().unwrap();
        assert_eq!(last.location + last.vectors(), 4, "seed {}: an output ends at location 4", c.seed);
    }
}

/// The five image failures: attachment 0 has no alpha (an RG integer
/// format), and an attachment past it has alpha and an output that writes
/// all four channels, which dEQP compares.
#[test]
fn the_image_failures_have_an_alpha_less_attachment_0_and_an_rgba_one_past_it() {
    for s in BOARD_IMAGE_FAILED {
        let c = random_case(s);
        assert!(channels(c.formats[0]) < 4, "seed {s}: attachment 0 {:#x}", c.formats[0]);
        let locs = c.locations();
        assert!(
            (1..c.formats.len()).any(|k| channels(c.formats[k]) == 4 && c.outputs[locs[k].0].components() == 4),
            "seed {s}: an RGBA attachment past 0 written in four channels"
        );
    }
}

/* ---- the compiler: the TLB writes on the QPU interpreter ------------------ */

/// The value fed to input slot (location, component): an integer for a flat
/// input, the same number as a float (exact in f16) for a smooth one.
fn input_value(loc: u8, comp: u8) -> u32 {
    1000 + 16 * u32::from(loc) + u32::from(comp)
}

/// Both shaders of every drawn case compile, and the fragment program writes
/// each location's output to render target `loc` in RT order: an integer
/// output as one 32-bit word a component (config `tlb_config_32b`, the
/// first through TLBU), a float one as f16 pairs (config `tlb_config_f16`,
/// through TLBU unless it is the TLB's default), each word the flat or
/// interpolated input as it came.
#[test]
fn every_drawn_case_writes_each_output_to_its_render_target() {
    let _g = lock();
    for c in (0..100).map(random_case).filter(Case::drawn) {
        let seed = c.seed;
        let (vs, fs) = sources(&c);
        let mut mem = vec![0u8; 16 << 20];
        let a = Arena::new(&mut mem);
        let vs = a.alloc_str(&vs).expect("arena");
        let fs = a.alloc_str(&fs).expect("arena");
        let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs)
            .unwrap_or_else(|e| panic!("seed {seed}: the VS lowers: {}", e.msg));
        let f = lower::compile_to_ir(&a, sema::Stage::Fragment, fs)
            .unwrap_or_else(|e| panic!("seed {seed}: the FS lowers: {}", e.msg));
        let p = compile_program(&v.module, &f.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
            .unwrap_or_else(|e| panic!("seed {seed}: the program compiles: {e:?}"));
        let n = c.formats.len();
        assert_eq!(p.fs.rt_mask, (1 << n) - 1, "seed {seed}: rt_mask");
        let flat = u64::from(p.fs.flat_shade_flags) | u64::from(p.fs.flat_shade_flags_hi) << 32;
        let varyings =
            p.fs.input_slots
                .iter()
                .enumerate()
                .map(|(i, &(slot, comp))| {
                    let x = input_value(slot - VARYING_SLOT_VAR0, comp);
                    if flat & (1 << i) != 0 {
                        /* a flat input's value is in C (Mesa emit_flat_varying) */
                        Varying { vary: [0xdead_beef; LANES], c: [x; LANES] }
                    } else {
                        Varying { vary: [(x as f32).to_bits(); LANES], c: [0; LANES] }
                    }
                })
                .collect();
        let inputs = FsInputs {
            w: [1.0f32.to_bits(); LANES],
            w_centroid: [1.0f32.to_bits(); LANES],
            z: [0; LANES],
            x: [0; LANES],
            y: [0; LANES],
            back_facing: [false; LANES],
            varyings,
        };
        let uniforms: Vec<u32> =
            p.fs.code
                .uniforms
                .iter()
                .map(|u| match u.contents {
                    0 => u.data,
                    k => panic!("seed {seed}: uniform contents {k} not modelled here"),
                })
                .collect();
        let env = Env { threads: p.fs.threads, ..Env::default() };
        let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(Box::new(inputs)), &env)
            .unwrap_or_else(|e| panic!("seed {seed}: the fragment program runs: {e}"));
        let got: Vec<(Option<u32>, u32)> =
            o.tlb.iter().map(|w| (w.config, w.value[0].expect("a defined colour word"))).collect();
        let mut want = Vec::new();
        for (rt, &(out, _)) in c.locations().iter().enumerate() {
            let o = &c.outputs[out];
            let comps = o.components();
            /* the varyings are linked in declaration order: location rt */
            let x = |k: u32| input_value(rt as u8, k as u8);
            if o.class() == Class::Float {
                let h = |k: u32| if k < comps { u32::from(sim::f32_to_half(x(k) as f32)) } else { 0 };
                let conf = tlb_config_f16(rt as u32, comps);
                want.push(((conf != !0).then_some(conf), h(0) | h(1) << 16));
                if comps >= 3 {
                    want.push((None, h(2) | h(3) << 16));
                }
            } else {
                for k in 0..comps {
                    want.push(((k == 0).then(|| tlb_config_32b(rt as u32, comps)), x(k)));
                }
            }
        }
        assert_eq!(got, want, "seed {seed}: {:?} into {:#x?}", c.outputs, c.formats);
    }
}

/* ---- the job state: the case through the GL core --------------------------- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the V3D made of one application draw.
#[derive(Clone, Debug)]
struct Seen {
    refused: Option<&'static str>,
    job: Result<V3dJobState, &'static str>,
    num_targets: usize,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The stand-in back end's draw: the V3D's own refusals and job state of
/// what the GL core handed it.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let refused = state::refusal(d).or_else(|| state::unsupported(d));
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen { refused, job: state::job_state(d), num_targets: n });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-fragout-random".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = lock();
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    SEEN.lock().unwrap().clear();
    g
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// The case drawn as dEQP's `init` and `iterate` draw it (a 2x2 grid, the
/// smallest dEQP's index pattern makes, is enough for the job state).
fn draw_case(c: &Case) -> Seen {
    const W: GLsizei = 128;
    const H: GLsizei = 64;
    let seed = c.seed;
    let (vs, fs) = sources(c);
    let n = c.formats.len();
    let mut rbs = vec![0; n];
    let mut fb: GLuint = 0;
    let program;
    /* a 2x2 grid: 4 vertices, 2 triangles, dEQP's index order */
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 2, 1, 2, 3, 1];
    let data: Vec<u32> = (0..16).map(|i| 3 * i + 1).collect();
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; every pointer outlives the draw (glFinish).
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glGenRenderbuffers(n as GLsizei, rbs.as_mut_ptr());
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, (&f, &rb)) in c.formats.iter().zip(&rbs).enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, f, W, H);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "seed {seed}: after framebuffer setup");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "seed {seed}");

        program = glCreateProgram();
        glAttachShader(program, shader(GL_VERTEX_SHADER, &vs));
        glAttachShader(program, shader(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(program);
        let mut ok: GLint = 0;
        glGetProgramiv(program, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "seed {seed}: the program links");
        glUseProgram(program);
        glViewport(0, 0, W, H);
        let bufs: Vec<GLenum> = (0..n).map(|i| GL_COLOR_ATTACHMENT0 + i as GLenum).collect();
        glDrawBuffers(n as GLsizei, bufs.as_ptr());
        glDisable(GL_DITHER);
        assert_eq!(glGetError(), GL_NO_ERROR, "seed {seed}: after program setup");

        let mut enabled = Vec::new();
        for (loc, &(out, _)) in c.locations().iter().enumerate() {
            let o = &c.outputs[out];
            let name = CString::new(input_name(c, loc)).unwrap();
            let a = glGetAttribLocation(program, name.as_ptr());
            assert!(a >= 0, "seed {seed}: attribute {name:?}");
            let a = a as GLuint;
            glEnableVertexAttribArray(a);
            let size = o.components() as GLint;
            let p = data.as_ptr() as *const c_void;
            match o.class() {
                Class::Float => {
                    static F: [f32; 16] = [0.5; 16];
                    glVertexAttribPointer(a, size, GL_FLOAT, 0, 0, F.as_ptr() as *const c_void)
                }
                Class::Int => glVertexAttribIPointer(a, size, GL_INT, 0, p),
                Class::Uint => glVertexAttribIPointer(a, size, GL_UNSIGNED_INT, 0, p),
            }
            enabled.push(a);
        }
        let name = CString::new("a_position").unwrap();
        let pos = glGetAttribLocation(program, name.as_ptr());
        assert!(pos >= 0);
        glEnableVertexAttribArray(pos as GLuint);
        glVertexAttribPointer(pos as GLuint, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        enabled.push(pos as GLuint);
        assert_eq!(glGetError(), GL_NO_ERROR, "seed {seed}: after attribute setup");

        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "seed {seed}: glDrawElements");
        glFinish();

        for a in enabled {
            glDisableVertexAttribArray(a);
        }
        glUseProgram(0);
        glDeleteProgram(program);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(n as GLsizei, rbs.as_ptr());
    }
    let mut s = core::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(s.len(), 1, "seed {seed}: one draw reached the back end");
    s.pop().unwrap()
}

/// The channels render target `rt` writes, bit 0 R .. bit 3 A: the
/// complement of its COLOR_WRITE_MASKS nibble as driver/src/v3d/v3d_job.c
/// packs it (a set bit disables; RT 0 from `colormask`, RT 1..3 from
/// `rt_colormask` with `rt_colormask_own`, else RT 0's nibble).
fn written(j: &V3dJobState, rt: usize) -> u32 {
    if rt > 0 && j.rt_colormask_own {
        (j.rt_colormask >> (4 * (rt - 1))) & 0xf
    } else {
        j.colormask & 0xf
    }
}

/// Every drawn case reaches the V3D's job state, and every render target
/// writes each channel dEQP compares in it: the output's components, of the
/// channels the attachment's format has (dEQP's `cmpMask`; a channel the
/// format lacks reads 0 or 1 whatever is stored). Seeds 11, 27, 31, 43 and
/// 64 wrote no alpha into their RGBA attachment past 0 before
/// `state::job_state` kept attachment 0's alpha rule to RT 0.
#[test]
fn every_render_target_writes_the_channels_deqp_compares() {
    let _g = context();
    let mut bad = Vec::new();
    for c in (0..100).map(random_case).filter(Case::drawn) {
        let s = draw_case(&c);
        assert_eq!(s.refused, None, "seed {}: refused", c.seed);
        assert_eq!(s.num_targets, c.formats.len(), "seed {}: targets", c.seed);
        let j = s.job.unwrap_or_else(|e| panic!("seed {}: job_state: {e}", c.seed));
        for (rt, &(out, _)) in c.locations().iter().enumerate() {
            let comps = c.outputs[out].components().min(channels(c.formats[rt]));
            let compared = (1u32 << comps) - 1;
            if written(&j, rt) & compared != compared {
                bad.push((c.seed, rt, written(&j, rt)));
            }
        }
    }
    assert_eq!(bad, [], "(seed, RT, channels written)");
}

/// The five image failures, one by one: RT 0 keeps its alpha rule (its
/// format has no alpha, so the stored alpha is not written), and every RT
/// past it writes all four channels, except one without an alpha channel (alpha bits 0)
/// one, which keeps its own alpha bit masked as RT 0 does.
#[test]
fn the_image_failures_write_alpha_past_attachment_0() {
    let _g = context();
    for seed in BOARD_IMAGE_FAILED {
        let c = random_case(seed);
        let j = draw_case(&c).job.unwrap_or_else(|e| panic!("seed {seed}: job_state: {e}"));
        assert_eq!(written(&j, 0), 0x7, "seed {seed}: RT 0 without alpha");
        assert!(j.rt_colormask_own, "seed {seed}: RT 1..3 have their own masks");
        for (rt, &format) in c.formats.iter().enumerate().skip(1) {
            let want = if channels(format) < 4 { 0x7 } else { 0xf };
            assert_eq!(written(&j, rt), want, "seed {seed}: RT {rt}");
        }
        for rt in c.formats.len()..GLES_MAX_TARGETS {
            assert_eq!(written(&j, rt), 0, "seed {seed}: RT {rt} has no colour buffer");
        }
    }
}
