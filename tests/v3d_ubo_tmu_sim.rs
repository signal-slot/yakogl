// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A uniform array too long to select from, indexed per lane, read through
//! the TMU (issue #29117).
//!
//! `prepare.rs` selects an indexed uniform array element from plain uniform
//! loads when it holds at most 256 components; a longer one is read from a
//! copy of its uniform storage words that the driver makes for the draw:
//! the stream word `QUNIFORM_STORAGE_ADDR` (data = start | len << 16) is the
//! copy's address, and each lane reads its element with TMU general reads
//! (Mesa's `ntq_emit_tmu_general` for a `load_ubo` whose offset differs
//! between lanes). Mapbox GL JS lines read `properties[base + offset]` from
//! a std140 block of `vec4[1024]` with an index from an attribute.
//!
//! Each case compiles a program at 4.2 and at 7.1 and runs it in the QPU
//! interpreter. The stream's `QUNIFORM_STORAGE_ADDR` words get a copy of
//! the words they name, each at an address of its own in `Env::memory`,
//! with unmapped space between copies: a read outside its copy stops the
//! run. Every lane has its own index. The result is checked against the
//! IR evaluator on the same inputs, and against the element the index
//! names after ir.md's clamp (element 0 for i <= 0, the last for
//! i >= len - 1), from block dwords that each hold a distinct value.
//!
//! A board run is not part of this test.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_ubo_tmu_sim
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use std::sync::Mutex;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::eval;
use yakogl::shaderc::online::ir::{IoKind, IoSlot};
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target};
use yakogl::shaderc::online::v3d::chain71::{compile_program71, TARGET71};
use yakogl::shaderc::online::v3d::prepare::HELPER_LOAD;
use yakogl::shaderc::online::v3d::qpu_ffi::Gen;
use yakogl::shaderc::online::v3d::select::{
    QUNIFORM_CONSTANT, QUNIFORM_STORAGE_ADDR, QUNIFORM_UNIFORM, TLB_Z_PER_PIXEL, WADDR_TMUA,
};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Region, Varying, VsInputs, LANES};
use yakogl::shaderc::online::{lower, sema};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

const TARGET: Target = Target { vpm_size: 65536 };

/// Mesa's VARYING_SLOT_VAR0, the first slot of a declared varying
/// (chain.rs FsProg::input_slots).
const VARYING_SLOT_VAR0: u8 = 32;

/// Where the first copy goes, and the distance between two copies: more
/// than any copy's bytes (4096 dwords), so copies never touch.
const COPY_BASE: u32 = 0x0100_0000;
const COPY_STEP: u32 = 0x0002_0000;

/// The distinct value of uniform block dword `k`, exact in f32.
fn value(k: usize) -> f32 {
    k as f32 + 0.5
}

/// One stage of a compiled program, either generation.
struct StageCode {
    words: Vec<u64>,
    uniforms: Vec<(u32, u32)>,
    threads: u32,
    /// Whether some instruction writes TMUA (a general read).
    tmua: bool,
}

/// The compiled program's vertex stage, fragment stage and the facts the
/// inputs need.
struct Program {
    vs: StageCode,
    fs: StageCode,
    vattr_sizes: [u8; 16],
    /// (location, record) of each attribute location.
    attributes: Vec<(u8, Option<u8>)>,
    /// The FS's varying slots in LDVARY order (VARYING_SLOT_VAR0 + location,
    /// component).
    input_slots: Vec<(u8, u8)>,
    /// The block the GL core fills for each stage, each dword `value(k)`.
    vs_dwords: usize,
    fs_dwords: usize,
    /// The location of the vertex shader's `a` and the fragment shader's
    /// `f`.
    a_loc: Option<u8>,
    f_loc: Option<u8>,
}

fn writes_tmua42(words: &[u64]) -> bool {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::isa::Instr;
    words.iter().any(|w| match decode(*w) {
        Ok(Instr::Alu(a)) => (a.add.magic && a.add.waddr == WADDR_TMUA) || (a.mul.magic && a.mul.waddr == WADDR_TMUA),
        _ => false,
    })
}

fn writes_tmua71(words: &[u64]) -> bool {
    use yakogl::shaderc::online::v3d::codec71::decode71;
    use yakogl::shaderc::online::v3d::isa71::Instr71;
    words.iter().any(|w| match decode71(*w) {
        Ok(Instr71::Alu(a)) => (a.add.magic && a.add.waddr == WADDR_TMUA) || (a.mul.magic && a.mul.waddr == WADDR_TMUA),
        _ => false,
    })
}

/// Compiles `vs` and `fs` for `gen`, or the compiler's refusal as text.
fn compile(gen: Gen, vs: &str, fs: &str) -> Result<Program, String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let mut mem = vec![0u8; 64 << 20];
    let a = Arena::new(&mut mem);
    let vs_ = a.alloc_str(vs).expect("arena");
    let fs_ = a.alloc_str(fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs_).map_err(|e| format!("lower VS: {}", e.msg))?;
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, fs_).map_err(|e| format!("lower FS: {}", e.msg))?;
    let loc = |m: &yakogl::shaderc::online::ir::Module<'_>, kind: IoKind, name: &str| {
        m.inputs.iter().find(|d| d.kind == kind && d.name == name).map(|d| d.location)
    };
    let a_loc = loc(&v.module, IoKind::Attribute, "a");
    let f_loc = loc(&f.module, IoKind::Varying, "f");
    let (vs_dwords, fs_dwords) = (usize::from(v.reflection.uniform_dwords), usize::from(f.reflection.uniform_dwords));
    let unis = |u: &[yakogl::shaderc::online::v3d::select::Uniform]| u.iter().map(|u| (u.contents, u.data)).collect();
    Ok(match gen {
        Gen::V42 => {
            let p = compile_program(&v.module, &f.module, Prim::Triangles, TARGET, &a)
                .map_err(|e| format!("compile 4.2: {e:?}"))?;
            Program {
                vs: StageCode {
                    words: p.vs.code.words.to_vec(),
                    uniforms: unis(p.vs.code.uniforms),
                    threads: p.vs.threads,
                    tmua: writes_tmua42(p.vs.code.words),
                },
                fs: StageCode {
                    words: p.fs.code.words.to_vec(),
                    uniforms: unis(p.fs.code.uniforms),
                    threads: p.fs.threads,
                    tmua: writes_tmua42(p.fs.code.words),
                },
                vattr_sizes: p.vs.vattr_sizes,
                attributes: p.attributes.to_vec(),
                input_slots: p.fs.input_slots.to_vec(),
                vs_dwords,
                fs_dwords,
                a_loc,
                f_loc,
            }
        }
        Gen::V71 => {
            let p = compile_program71(&v.module, &f.module, Prim::Triangles, TARGET71, &a)
                .map_err(|e| format!("compile 7.1: {e:?}"))?;
            Program {
                vs: StageCode {
                    words: p.vs.code.words.to_vec(),
                    uniforms: unis(p.vs.code.uniforms),
                    threads: p.vs.threads,
                    tmua: writes_tmua71(p.vs.code.words),
                },
                fs: StageCode {
                    words: p.fs.code.words.to_vec(),
                    uniforms: unis(p.fs.code.uniforms),
                    threads: p.fs.threads,
                    tmua: writes_tmua71(p.fs.code.words),
                },
                vattr_sizes: p.vs.vattr_sizes,
                attributes: p.attributes.to_vec(),
                input_slots: p.fs.input_slots.to_vec(),
                vs_dwords,
                fs_dwords,
                a_loc,
                f_loc,
            }
        }
    })
}

/// The block of `dwords` dwords, dword k holding `value(k)`.
fn block(dwords: usize) -> Vec<u32> {
    (0..dwords).map(|k| value(k).to_bits()).collect()
}

/// The uniform stream of `st` for `block`, and the memory its
/// `QUNIFORM_STORAGE_ADDR` words point at: one copy per distinct range, as
/// the driver makes them (driver/src/v3d/v3d_frame.c,
/// v3d_storage_address). Also the ranges, in stream order.
fn stream(st: &StageCode, block: &[u32]) -> (Vec<u32>, Vec<Region>, Vec<(usize, usize)>) {
    let (mut out, mut mem, mut ranges) = (Vec::new(), Vec::<Region>::new(), Vec::new());
    let mut copies: Vec<(u32, u32)> = Vec::new();
    for &(contents, data) in &st.uniforms {
        out.push(match contents {
            QUNIFORM_CONSTANT => data,
            QUNIFORM_UNIFORM => block[data as usize],
            2..=5 => 1.0f32.to_bits(),
            QUNIFORM_STORAGE_ADDR => {
                let (start, len) = ((data & 0xffff) as usize, (data >> 16) as usize);
                assert!(len > 0 && start + len <= block.len(), "copy [{start}, {}) past the block", start + len);
                ranges.push((start, len));
                match copies.iter().find(|c| c.0 == data) {
                    Some(c) => c.1,
                    None => {
                        let base = COPY_BASE + copies.len() as u32 * COPY_STEP;
                        copies.push((data, base));
                        mem.push(Region { base, words: block[start..start + len].iter().map(|&w| Some(w)).collect() });
                        base
                    }
                }
            }
            c => panic!("uniform contents {c:#x} (data {data:#x}) is not modelled here"),
        });
    }
    (out, mem, ranges)
}

/// What `v` (the only varying) holds per lane after the vertex stage of
/// `p`, with attribute `a` = `a_vals[lane]` (x; y, z 0, w 1), and the
/// stream's copy ranges.
fn run_vs(gen: Gen, p: &Program, a_vals: &[f32; LANES]) -> (Vec<[u32; 4]>, Vec<(usize, usize)>) {
    let blk = block(p.vs_dwords);
    let (s, memory, ranges) = stream(&p.vs, &blk);
    let a_loc = p.a_loc.expect("the VS reads `a`");
    let mut rows: Vec<[u32; LANES]> = Vec::new();
    let mut recs: Vec<(u8, u8)> = p.attributes.iter().filter_map(|&(loc, r)| r.map(|r| (r, loc))).collect();
    recs.sort_unstable();
    for (rec, loc) in recs {
        for c in 0..p.vattr_sizes[rec as usize] as usize {
            rows.push(core::array::from_fn(|l| {
                let v = if loc == a_loc { [a_vals[l], 0.0, 0.0, 1.0] } else { [0.0, 0.0, 0.0, 1.0] };
                v[c.min(3)].to_bits()
            }));
        }
    }
    let env = Env { threads: p.vs.threads, memory, ..Env::default() };
    let o = sim::run_gen(gen, &p.vs.words, &s, &Inputs::Vertex(VsInputs { vpm: rows }), &env)
        .unwrap_or_else(|e| panic!("{gen:?} VS: {e}"));
    let out: Vec<[u32; LANES]> = o.vpm_out.iter().map(|r| r.expect("every output row written")).collect();
    let v = &out[out.len() - 4..];
    ((0..LANES).map(|l| core::array::from_fn(|c| v[c][l])).collect(), ranges)
}

/// The IR evaluator's `v` for the vertex shader `vs` with `a` = `x`.
fn eval_vs(vs: &str, x: f32) -> [u32; 4] {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, a.alloc_str(vs).unwrap()).expect("lowers");
    let m = &v.module;
    let blk = block(usize::from(m.uniform_dwords));
    let mut io = Vec::new();
    for d in m.inputs.iter().filter(|d| d.kind == IoKind::Attribute) {
        let val = if d.name == "a" { [x, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 0.0, 1.0] };
        io.push((IoSlot::Attrib(d.location), val.map(f32::to_bits)));
    }
    let o = eval::run(m, &eval::Inputs { io: &io, uniforms: &blk }).expect("evaluates");
    let loc = m.outputs.iter().find(|d| d.name == "v").expect("v").location;
    o.output(IoSlot::Varying(loc)).expect("v stored")
}

/// The element `i` names in an array of `len`, after ir.md's clamp.
fn clamp(i: i64, len: usize) -> usize {
    i.clamp(0, len as i64 - 1) as usize
}

/// A vertex shader with `decl` (an array `p` of `len` vec4 at block dword
/// 0), `in float a` and `v = p[<index of a>]`.
fn vs_src(decl: &str, index: &str) -> String {
    format!(
        "#version 300 es\n{decl}\nlayout(location = 0) in highp vec4 a_position;\n\
         layout(location = 1) in highp float a;\nout highp vec4 v;\n\
         void main (void)\n{{\n    gl_Position = a_position;\n    v = p[{index}];\n}}\n"
    )
}

const FS_V: &str = "#version 300 es\nprecision highp float;\nin highp vec4 v;\nout highp vec4 o;\n\
                    void main (void)\n{\n    o = v;\n}\n";

/// Runs `v = p[index(a)]` at both generations for the per-lane `a_vals`,
/// and checks every lane against the clamped element and the evaluator.
/// `tmu`: whether the array is long enough that the program must read it
/// through the TMU (else the select, with no copy).
fn check_vs(decl: &str, index: &str, len: usize, a_vals: [f32; LANES], tmu: bool) {
    let vs = vs_src(decl, index);
    for gen in [Gen::V42, Gen::V71] {
        let p = compile(gen, &vs, FS_V).unwrap_or_else(|e| panic!("{gen:?}: {e}\n{vs}"));
        assert_eq!(p.vs.tmua, tmu, "{gen:?}: a TMUA write in the VS\n{vs}");
        let (got, ranges) = run_vs(gen, &p, &a_vals);
        if tmu {
            assert_eq!(ranges, [(0, len * 4)], "{gen:?}: one copy of the whole array\n{vs}");
        } else {
            assert!(ranges.is_empty(), "{gen:?}: a copy for a short array\n{vs}");
        }
        for (l, &x) in a_vals.iter().enumerate() {
            let e = clamp(x as i64, len);
            let want: [u32; 4] = core::array::from_fn(|c| value(e * 4 + c).to_bits());
            assert_eq!(got[l], want, "{gen:?} lane {l}: a = {x}, element {e}\n{vs}");
            assert_eq!(got[l], eval_vs(&vs, x), "{gen:?} lane {l}: the evaluator disagrees\n{vs}");
        }
    }
}

/// In-range indices, a different one in every lane: the ends and spread
/// between them.
fn spread(len: usize) -> [f32; LANES] {
    core::array::from_fn(|l| match l {
        0 => 0.0,
        1 => (len - 1) as f32,
        _ => ((l * 61 + 7) % len) as f32,
    })
}

/// Out-of-range indices next to in-range ones: below 0 and at or past the
/// end, which ir.md clamps to the first and last element.
fn clamped(len: usize) -> [f32; LANES] {
    let n = len as f32;
    [-1.0, -7.0, -100000.0, 0.0, 1.0, n - 2.0, n - 1.0, n, n + 1.0, n + 500.0, 100000.0, 3.0, n / 2.0, 2.0, -2.0, 5.0]
}

const BLOCK_256: &str = "layout(std140) uniform B { highp vec4 p[256]; };";
const BLOCK_1024: &str = "layout(std140) uniform B { highp vec4 p[1024]; };";
const PLAIN_256: &str = "uniform highp vec4 p[256];";

#[test]
fn block_vec4_256_uint_index_per_lane() {
    check_vs(BLOCK_256, "uint(a)", 256, spread(256), true);
}

#[test]
fn block_vec4_1024_uint_index_per_lane() {
    check_vs(BLOCK_1024, "uint(a)", 1024, spread(1024), true);
}

#[test]
fn plain_uniform_vec4_256_uint_index_per_lane() {
    check_vs(PLAIN_256, "uint(a)", 256, spread(256), true);
}

#[test]
fn block_vec4_1024_index_clamped_both_ends() {
    check_vs(BLOCK_1024, "int(a)", 1024, clamped(1024), true);
}

#[test]
fn plain_uniform_vec4_256_index_clamped_both_ends() {
    check_vs(PLAIN_256, "int(a)", 256, clamped(256), true);
}

/// 64 vec4 (256 components) is the longest array the select takes: no copy,
/// no TMU read, the code as before.
#[test]
fn block_vec4_64_stays_a_select() {
    check_vs("layout(std140) uniform B { highp vec4 p[64]; };", "int(a)", 64, clamped(64), false);
}

/// 65 vec4 (260 components): the first length read through the TMU.
#[test]
fn block_vec4_65_is_read_through_the_tmu() {
    check_vs("layout(std140) uniform B { highp vec4 p[65]; };", "int(a)", 65, clamped(65), true);
}

/// Two long arrays of one block, each at its own index: two copies, each
/// read inside its own range (`q` starts at dword 400).
#[test]
fn two_arrays_two_copies() {
    let vs = "#version 300 es\nlayout(std140) uniform B { highp vec4 p[100]; highp vec4 q[100]; };\n\
              layout(location = 0) in highp vec4 a_position;\nlayout(location = 1) in highp float a;\n\
              out highp vec4 v;\nvoid main (void)\n{\n    gl_Position = a_position;\n\
              v = vec4(p[int(a)].x, q[int(a) + 3].y, p[int(a)].z, q[int(a) + 3].w);\n}\n";
    let a_vals = clamped(100);
    for gen in [Gen::V42, Gen::V71] {
        let p = compile(gen, vs, FS_V).unwrap_or_else(|e| panic!("{gen:?}: {e}"));
        let (got, ranges) = run_vs(gen, &p, &a_vals);
        let mut distinct = ranges.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct, [(0, 400), (400, 400)], "{gen:?}: the two copies");
        for (l, &x) in a_vals.iter().enumerate() {
            let (i, j) = (clamp(x as i64, 100), clamp(x as i64 + 3, 100));
            let want = [value(i * 4).to_bits(), value(400 + j * 4 + 1).to_bits(), value(i * 4 + 2).to_bits(), {
                value(400 + j * 4 + 3).to_bits()
            }];
            assert_eq!(got[l], want, "{gen:?} lane {l}: a = {x}");
            assert_eq!(got[l], eval_vs(vs, x), "{gen:?} lane {l}: the evaluator disagrees");
        }
    }
}

/// A float array of 300 (one component each, 300 > 256): its stride and
/// its single component.
#[test]
fn plain_float_300() {
    let vs = "#version 300 es\nuniform highp float p[300];\n\
              layout(location = 0) in highp vec4 a_position;\nlayout(location = 1) in highp float a;\n\
              out highp vec4 v;\nvoid main (void)\n{\n    gl_Position = a_position;\n\
              v = vec4(p[int(a)], 0.0, 0.0, 1.0);\n}\n";
    let a_vals = clamped(300);
    for gen in [Gen::V42, Gen::V71] {
        let p = compile(gen, vs, FS_V).unwrap_or_else(|e| panic!("{gen:?}: {e}"));
        assert!(p.vs.tmua, "{gen:?}: read through the TMU");
        let (got, _) = run_vs(gen, &p, &a_vals);
        for (l, &x) in a_vals.iter().enumerate() {
            assert_eq!(got[l], eval_vs(vs, x), "{gen:?} lane {l}: a = {x}");
        }
    }
}

/// The fragment stage: `gl_FragDepth = p[int(f)].<comp>`, `f` a varying
/// that differs per lane. No derivative, so the per-pixel read is right.
#[test]
fn fragment_block_vec4_1024_per_lane() {
    let vs = "#version 300 es\nlayout(location = 0) in highp vec4 a_position;\n\
              layout(location = 1) in highp float a;\nout highp float f;\n\
              void main (void)\n{\n    gl_Position = a_position;\n    f = a;\n}\n";
    let f_vals = clamped(1024);
    for (c, comp) in "xyzw".chars().enumerate() {
        let fs = format!(
            "#version 300 es\nlayout(std140) uniform B {{ highp vec4 p[1024]; }};\nin highp float f;\n\
             layout(location = 0) out mediump vec4 o;\n\
             void main (void)\n{{\n    o = vec4(1.0);\n    gl_FragDepth = p[int(f)].{comp};\n}}\n"
        );
        for gen in [Gen::V42, Gen::V71] {
            let p = compile(gen, vs, &fs).unwrap_or_else(|e| panic!("{gen:?}: {e}\n{fs}"));
            assert!(p.fs.tmua, "{gen:?}: read through the TMU\n{fs}");
            let blk = block(p.fs_dwords);
            let (s, memory, ranges) = stream(&p.fs, &blk);
            assert_eq!(ranges, [(0, 1024 * 4)], "{gen:?}\n{fs}");
            let f_loc = p.f_loc.expect("the FS reads f");
            let one = [1.0f32.to_bits(); LANES];
            let varyings = p
                .input_slots
                .iter()
                .map(|&(loc, _)| Varying {
                    vary: if loc == VARYING_SLOT_VAR0 + f_loc { f_vals.map(f32::to_bits) } else { [0; LANES] },
                    c: [0; LANES],
                })
                .collect();
            let inputs = FsInputs {
                w: one,
                w_centroid: one,
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, memory, ..Env::default() };
            let o = sim::run_gen(gen, &p.fs.words, &s, &Inputs::Fragment(Box::new(inputs)), &env)
                .unwrap_or_else(|e| panic!("{gen:?} FS: {e}\n{fs}"));
            let w = o.tlb.iter().find(|w| w.config == Some(TLB_Z_PER_PIXEL)).expect("a depth write");
            for (l, &x) in f_vals.iter().enumerate() {
                let e = clamp(x as i64, 1024);
                assert_eq!(w.value[l], Some(value(e * 4 + c).to_bits()), "{gen:?} lane {l}: f = {x}\n{fs}");
            }
        }
    }
}

/// A fragment shader that also takes a derivative is refused by name: its
/// per-pixel read gives no word in a helper lane (prepare.rs
/// refuse_helper_loads). So is one with a look-up at an implicit level.
#[test]
fn fragment_with_a_derivative_is_refused() {
    let vs = "#version 300 es\nlayout(location = 0) in highp vec4 a_position;\n\
              layout(location = 1) in highp float a;\nout highp float f;\n\
              void main (void)\n{\n    gl_Position = a_position;\n    f = a;\n}\n";
    let body = ["o = p[int(f)] + vec4(dFdx(f));", "o = p[int(f)] * texture(t, vec2(f));"];
    for b in body {
        let fs = format!(
            "#version 300 es\nlayout(std140) uniform B {{ highp vec4 p[1024]; }};\nuniform highp sampler2D t;\n\
             in highp float f;\nlayout(location = 0) out highp vec4 o;\nvoid main (void)\n{{\n    {b}\n}}\n"
        );
        for gen in [Gen::V42, Gen::V71] {
            let e = compile(gen, vs, &fs).err().unwrap_or_else(|| panic!("{gen:?}: compiles\n{fs}"));
            assert!(e.contains(HELPER_LOAD), "{gen:?}: {e}\n{fs}");
        }
    }
}
