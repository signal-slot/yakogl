// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 4.2 compiler's option `v3d-tail-order` (issue #1209): the work of
//! a fragment program that needs no result of its last look-up runs before
//! the last thread switch, where the thread takes the scoreboard
//! (`before_last_switch` in `src/shaderc/online/v3d/select.rs`, `fragment`
//! in `chain.rs`).
//!
//! Each program has one row: its words, its threads and its tail (the words
//! after the last thread switch) without the option and with it, and one
//! hash of what it computes. The file is built both ways and each build
//! checks its own side of the row, so the hash, which is the same constant
//! in both, says that the option moves no value. The rows themselves are
//! checked too: with the option no program has more words or fewer threads.
//! A scheduler or allocator change re-pins the counts of both builds from
//! the lines `--nocapture` prints; the hashes move only when a value does.
//!
//! The values are the interpreter's (`sim::run`, the host model of
//! `tests/v3d_sim_mesa.rs`): 16 runs of 16 lanes with fixed varyings,
//! uniforms and 5x5 LINEAR textures, every TLB word and every lane's
//! multisample flags hashed.
//!
//! Always run: shaders of this repository's own (two chained look-ups, the
//! same with a discard, one whose other order is longer and so is not kept,
//! one with nothing to move), and one of them on the V3D 7.1, whose program
//! is the same with and without the option.
//!
//! glmark2's refract, terrain draw and shadow programs are GPL-3.0 texts and
//! never committed: that test reads the corpus
//! `tools/hostharness/glmark2/run.sh "$GLMARK2_SRC"` writes
//! (`build/glmark2-host/shaders`, or `GLMARK2_CORPUS`). It is `#[ignore]`d
//! and fails where there is none; the gate's corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`) runs it in both builds.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,v3d-tail-order --test v3d_tail_order -- --include-ignored --nocapture
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,v3d-tail-order
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d"))]

use std::path::{Path, PathBuf};
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::texref::{Filter, MinFilter, Sampler, Texture, Wrap};
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, VARYING_SLOT_VAR0};
use yakogl::shaderc::online::v3d::chain71::compile_program71_keyed;
use yakogl::shaderc::online::v3d::isa::Instr;
use yakogl::shaderc::online::v3d::select::Uniform;
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
use yakogl::shaderc::online::{lower, sema};
use yakogl::shaderc::LodKey;

const ON: bool = cfg!(feature = "v3d-tail-order");
const TARGET: Target = Target { vpm_size: 65536 };
/// Runs of [`LANES`] lanes: lane = x, run = y.
const ROWS: usize = 16;

/// (words, threads, tail) of a fragment program.
type Shape = (usize, u32, usize);

struct Row {
    name: &'static str,
    off: Shape,
    on: Shape,
    values: u64,
}

fn fnv(h: &mut u64, w: u32) {
    for b in w.to_le_bytes() {
        *h = (*h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}
const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// The words after the second word of the last pair of thread switches.
fn tail(instrs: &[Instr]) -> usize {
    let switch: Vec<bool> = instrs.iter().map(|i| matches!(i, Instr::Alu(w) if w.sig.thrsw)).collect();
    let pair = (1..switch.len()).rev().find(|&k| switch[k - 1] && switch[k]).expect("a pair of thread switches");
    instrs.len() - 1 - pair
}

/// Eight 5x5 textures whose texels name the unit, the column and the row,
/// each exact in f16.
fn textures() -> Vec<Texture> {
    (0..8u32)
        .map(|u| {
            let texels = (0..25u32)
                .map(|x| {
                    let (i, j) = (x % 5, x / 5);
                    [(u + 3 * i + j + 8) as f32 / 32.0, (u + i + 4 * j + 4) as f32 / 32.0, 0.75, (u + x) as f32 / 64.0]
                })
                .collect();
            Texture::flat(5, 5, texels)
        })
        .collect()
}

/// The uniform stream: a block word by its dword, in [0.21, 1), and `fixed`
/// (dword, value) in place of it.
fn stream(uniforms: &[Uniform], fixed: &[(u32, f32)]) -> Vec<u32> {
    let value = |d: u32| 0.21 + 0.79 * ((d.wrapping_mul(7919) % 997) as f32 / 997.0);
    uniforms
        .iter()
        .map(|u| match u.contents {
            0 | 40 | 41 => u.data,
            1 => fixed.iter().find(|f| f.0 == u.data).map_or_else(|| value(u.data), |f| f.1).to_bits(),
            c => panic!("uniform contents {c} not modelled by this test"),
        })
        .collect()
}

/// What the fragment program of `vs` + `fs` is and computes: its shape, the
/// hash of its outputs, the discarded pixels, and whether its colour
/// differs between pixels.
fn measure(vs: &str, fs: &str) -> (Shape, u64, usize, bool) {
    let mut mem = vec![0u8; 64 << 20];
    let a = Arena::new(&mut mem);
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, a.alloc_str(vs).expect("arena"))
        .unwrap_or_else(|e| panic!("the VS lowers: {}", e.msg));
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, a.alloc_str(fs).expect("arena"))
        .unwrap_or_else(|e| panic!("the FS lowers: {}", e.msg));
    let p = compile_program(&v.module, &f.module, Prim::Triangles, TARGET, &a).expect("the program compiles");
    let shape = (p.fs.code.words.len(), p.fs.threads, tail(p.fs.code.instrs));

    /* a point light reaches every pixel, or terrain's colour would not
     * depend on the light */
    let fixed: Vec<(u32, f32)> = f
        .reflection
        .uniforms
        .iter()
        .filter(|r| r.name.starts_with("pointLightDistance"))
        .map(|r| (u32::from(r.dword_off), 50.0))
        .collect();
    let location = |name: &str| f.module.inputs.iter().find(|d| d.name == name).map(|d| d.location);
    let facing = location("vertex_normal").zip(location("vertex_position"));
    let uniforms = stream(p.fs.code.uniforms, &fixed);
    let linear =
        Sampler { mag: Filter::Linear, min: MinFilter::Linear, wrap_s: Wrap::ClampToEdge, wrap_t: Wrap::ClampToEdge };
    let env = Env { threads: p.fs.threads, textures: textures(), samplers: vec![linear; 8], ..Env::default() };
    let (mut hash, mut discarded) = (FNV, 0);
    let mut seen = std::collections::BTreeSet::new();
    for y in 0..ROWS {
        /* component k of the input at `loc`: a plane over the pixels, its
         * slopes and offset from the slot */
        let plane = |loc: u8, comp: u8, x: usize| {
            let i = u32::from(loc) * 4 + u32::from(comp);
            let (du, dw) = (((i * 5 + 1) % 7) as f32 / 7.0 - 0.4, ((i * 3 + 2) % 7) as f32 / 7.0 - 0.4);
            0.45 + du * (x as f32 / 16.0) + dw * (y as f32 / 16.0) + 0.0137 * i as f32
        };
        /* refract's position lies towards its light and its normal faces the
         * eye: elsewhere its refract() takes the root of a negative number
         * or its highlight is a denormal, and the interpreter refuses both */
        let position = |loc, comp: u8, x| [0.3, 0.3, 0.6, 0.1][usize::from(comp)] + 0.03 * plane(loc, comp, x);
        let value = |loc: u8, comp: u8, x: usize| match facing {
            Some((_, pos)) if pos == loc => position(loc, comp, x),
            Some((normal, pos)) if normal == loc => 0.05 * plane(loc, comp, x) - position(pos, comp, x),
            _ => plane(loc, comp, x),
        };
        let varyings =
            p.fs.input_slots
                .iter()
                .map(|&(slot, comp)| Varying {
                    vary: core::array::from_fn(|x| value(slot - VARYING_SLOT_VAR0, comp, x).to_bits()),
                    c: [0; LANES],
                })
                .collect();
        let inputs = FsInputs {
            w: [1.0f32.to_bits(); LANES],
            w_centroid: [1.0f32.to_bits(); LANES],
            z: [0.5f32.to_bits(); LANES],
            x: core::array::from_fn(|x| (x as f32 + 0.5).to_bits()),
            y: [(y as f32 + 0.5).to_bits(); LANES],
            back_facing: [false; LANES],
            varyings,
        };
        let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(Box::new(inputs)), &env)
            .unwrap_or_else(|e| panic!("the fragment program runs: {e}"));
        for lane in 0..LANES {
            let words: Vec<u32> = o.tlb.iter().map(|w| w.value[lane].unwrap_or(0xdead_beef)).collect();
            words.iter().for_each(|&w| fnv(&mut hash, w));
            fnv(&mut hash, o.msf[lane]);
            discarded += usize::from(o.msf[lane] == 0);
            seen.insert(words);
        }
    }
    (shape, hash, discarded, seen.len() > ROWS)
}

/// Check `vs` + `fs` against `row`; the number of discarded pixels.
fn check(row: &Row, vs: &str, fs: &str) -> usize {
    let (shape, values, discarded, varied) = measure(vs, fs);
    println!("{} (option {}): {shape:?}, values {values:#018x}, {discarded} discarded", row.name, ON);
    assert!(varied, "{}: the colour hardly depends on the pixel, so the hash says little", row.name);
    assert_eq!(shape, if ON { row.on } else { row.off }, "{}: (words, threads, tail), option {ON}", row.name);
    assert_eq!(values, row.values, "{}: a value moved", row.name);
    let ((w0, t0, l0), (w1, t1, l1)) = (row.off, row.on);
    assert!(w1 <= w0 && t1 >= t0 && l1 <= l0, "{}: the option's program is worse", row.name);
    discarded
}

// ---- this repository's own shaders -----------------------------------------------

const VS: &str =
    "attribute vec4 p; varying vec4 v; varying vec4 n;\nvoid main() { v = p; n = p.yzwx; gl_Position = p; }\n";

/// A look-up, and lighting that does not read it.
const LIT: &str = "precision mediump float;\nvarying vec4 v; varying vec4 n;\nuniform sampler2D t; uniform vec4 l; uniform vec4 c;\n\
    void main() {\n  vec4 texel = texture2D(t, v.xy);\n  vec3 m = normalize(n.xyz);\n  vec3 d = normalize(l.xyz - v.xyz);\n\
      float k = max(dot(m, d), 0.0);\n  float s = k * k * l.w + 0.1;\n  vec3 r = (c.rgb * k + s) * (v.w + n.w * k);\n\
      gl_FragColor = vec4(r + texel.rgb, texel.a);\n}\n";

/// The second look-up's coordinate reads the first's result, as in refract.
const CHAINED: &str = "precision mediump float;\nvarying vec4 v; varying vec4 n;\nuniform sampler2D t; uniform sampler2D u; uniform vec4 l;\n\
    void main() {\n  vec4 first = texture2D(t, v.xy);\n  vec4 second = texture2D(u, n.xy * 0.5 + first.xy * 0.25);\n\
      vec3 m = normalize(n.xyz);\n  float k = max(dot(m, l.xyz), 0.0);\n  vec3 r = m * k + v.xyz * (k * k + l.w);\n\
      gl_FragColor = vec4(r * first.z + second.rgb, second.a * first.a);\n}\n";

/// A discard on the second of two chained look-ups, and work beside them.
const DISCARD: &str = "precision mediump float;\nvarying vec4 v; varying vec4 n;\nuniform sampler2D t; uniform sampler2D u; uniform vec4 l;\n\
    void main() {\n  vec4 first = texture2D(t, v.xy);\n  vec4 second = texture2D(u, n.xy * 0.5 + first.xy * 0.25);\n\
      if (second.x < 0.4) discard;\n  vec3 m = normalize(n.xyz);\n  float k = max(dot(m, l.xyz), 0.0);\n\
      vec3 r = m * k + v.xyz * (k * k + l.w);\n  r = r * r + n.w * first.z;\n\
      gl_FragColor = vec4(r + second.rgb, 1.0);\n}\n";

/// Nothing after the switch is independent of the look-up.
const PLAIN: &str = "precision mediump float;\nvarying vec4 v; varying vec4 n;\nuniform sampler2D t;\n\
    void main() { gl_FragColor = texture2D(t, v.xy + n.xy * 0.25); }\n";

/// The other order of this one is two words longer (48, with a tail of 7), so
/// the plain program is kept.
#[test]
fn an_order_that_costs_words_is_not_kept() {
    check(&Row { name: "lit", off: (46, 4, 35), on: (46, 4, 35), values: 0x8e7e_6fbe_1717_6474 }, VS, LIT);
}

#[test]
fn chained_lookups_have_a_shorter_tail() {
    check(&Row { name: "chained", off: (45, 4, 28), on: (44, 4, 7), values: 0x4da0_0f13_a9bf_99e4 }, VS, CHAINED);
}

#[test]
fn a_discard_drops_the_same_pixels() {
    let n =
        check(&Row { name: "discard", off: (50, 4, 32), on: (50, 4, 9), values: 0xd236_9b48_a568_0fe2 }, VS, DISCARD);
    assert!(n > 0 && n < ROWS * LANES, "some pixels are discarded and some are not: {n}");
}

#[test]
fn a_program_with_nothing_to_move_is_the_same() {
    check(&Row { name: "plain", off: (14, 4, 5), on: (14, 4, 5), values: 0xa93b_d2ff_0973_06fb }, VS, PLAIN);
}

/// The V3D 7.1 chain selects with the same code and does not ask for the
/// order: one hash of the words and uniforms of [`CHAINED`], which the option
/// changes on 4.2, the same in both builds.
#[test]
fn a_v3d71_program_does_not_change() {
    let mut mem = vec![0u8; 64 << 20];
    let a = Arena::new(&mut mem);
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, VS).unwrap_or_else(|e| panic!("{}", e.msg));
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, CHAINED).unwrap_or_else(|e| panic!("{}", e.msg));
    let p = compile_program71_keyed(&v.module, &f.module, Prim::Triangles, TARGET, LodKey::NONE, LodKey::NONE, &a)
        .expect("the program compiles for V3D 7.1");
    let mut hash = FNV;
    for w in p.fs.code.words {
        fnv(&mut hash, *w as u32);
        fnv(&mut hash, (*w >> 32) as u32);
    }
    for u in p.fs.code.uniforms {
        fnv(&mut hash, u.contents);
        fnv(&mut hash, u.data);
    }
    let got = (p.fs.code.words.len(), p.fs.threads, hash);
    println!("chained, V3D 7.1 (option {ON}): {got:#x?}");
    assert_eq!(got, (54, 4, 0xa79e_660b_79fd_6174), "(words, threads, hash) on V3D 7.1");
}

// ---- glmark2 -----------------------------------------------------------------------

#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn glmark2_refract_terrain_and_shadow() {
    let dir = match std::env::var_os("GLMARK2_CORPUS") {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"),
    };
    let read = |n: &str| {
        std::fs::read_to_string(dir.join(n)).unwrap_or_else(|e| {
            panic!(
                "no {n} in the glmark2 corpus at {} ({e}): run tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", \
                 or name the corpus with GLMARK2_CORPUS",
                dir.display()
            )
        })
    };
    let rows = [
        (
            Row { name: "refract", off: (124, 4, 39), on: (116, 4, 8), values: 0xf528_aee1_2292_d002 },
            "refract-7215f4f5052a383c.vert.glsl",
            "refract-3fae89c9ab969ea3.frag.glsl",
        ),
        (
            Row { name: "terrain draw", off: (140, 4, 83), on: (140, 4, 13), values: 0x895e_d405_92a6_29c5 },
            "terrain-18bca803a331552c.vert.glsl",
            "terrain-4d266cda76461dc0.frag.glsl",
        ),
        (
            Row { name: "shadow", off: (28, 4, 13), on: (27, 4, 11), values: 0xb9c6_add5_5743_c6ee },
            "shadow-b9d18073e5979540.vert.glsl",
            "shadow-cf4bf899d84af04d.frag.glsl",
        ),
    ];
    for (row, vs, fs) in &rows {
        check(row, &read(vs), &read(fs));
        assert!(row.on.2 < row.off.2, "{}: the tail is shorter with the option", row.name);
    }
}
