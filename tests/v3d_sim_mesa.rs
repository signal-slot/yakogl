// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The QPU interpreter (`src/shaderc/online/v3d/sim.rs`) validated on
//! MESA's code, before it is used to judge ours.
//!
//! For each real program pair of the corpus that Mesa compiles
//! (`tests/fixtures/v3d_mesa_programs.txt`, written by
//! `tools/v3d/sim_fixture.py`), and whose two GLSL sources our front end
//! lowers and `eval.rs` runs, Mesa's FS, VS and CS run on the interpreter
//! with inputs built from random values, and the IR evaluator runs the same
//! GLSL on the same values:
//!
//! * FS: the TLB colour writes (Mesa writes f16 pairs for RT0: `vfpack(r,
//!   g)`, `vfpack(b, a)`, `vir_emit_tlb_color_write`) against the IR's
//!   colour rounded to f16, and the discarded lanes.
//! * VS: the VPM rows (`v3d_nir_setup_vpm_layout_vs`: scaled x and y as
//!   `f2i32(ffloor(p * scale * rcp(w)))`, Zs, 1/Wc, then the point size when
//!   the program keeps it (ours do when the VS writes gl_PointSize; Mesa's
//!   fixtures, compiled for triangles, never), then the varyings in the FS's
//!   input order, 0 for one the VS does not write).
//! * CS: clip x, y, z, w, then the scaled x and y, then the point size when
//!   kept.
//!
//! Every pair lands in exactly one of: agree, disagree (first differing
//! stage, lane and value), unmodelled (the interpreter's reason), or not
//! tried (the front end, the evaluator or this harness could not run it,
//! with the reason). The population is pinned: tried == agree + disagree +
//! unmodelled, and each count.
//!
//! Comparisons are bit for bit, except where the program ran an SFU op
//! (RECIP, RSQRT, EXP, LOG, SIN), whose precision only the hardware knows:
//! then floats are compared to a relative 1e-5, f16 words to one ulp, and the
//! scaled coordinates to one unit.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2

// The V3D compiler exists only in a gpu-v3d build (tools/check.sh runs this
// file in the gpu-v3d rows).
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d"))]

use std::collections::BTreeMap;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::eval;
use yakogl::shaderc::online::ir::{IoDecl, IoKind, IoSlot, Module, TexDim};
use yakogl::shaderc::online::v3d::qpu_ffi::Gen;
use yakogl::shaderc::online::v3d::select::{
    QUNIFORM_FB_PNTC_Y_OFFSET, QUNIFORM_FB_PNTC_Y_SCALE, QUNIFORM_FB_WPOS_Y_OFFSET, QUNIFORM_FB_WPOS_Y_SCALE,
};
use yakogl::shaderc::online::v3d::sim::{self, FsInputs, Inputs, Varying, VsInputs, LANES};
use yakogl::shaderc::online::{lower, sema};

static FIXTURE: &str = include_str!("fixtures/v3d_mesa_programs.txt");
/// The same pairs compiled by Mesa for V3D 7.1 (`sim_fixture.py --device
/// 71`), for the 7.1 pass ([`the_interpreter_runs_mesas_7_1_code_as_the_ir_says`]).
static FIXTURE_71: &str = include_str!("fixtures/v3d_mesa_programs_71.txt");

// ---------------------------------------------------------------------------
// The fixture.
// ---------------------------------------------------------------------------

#[derive(Default, Debug, Clone)]
struct Stage {
    meta: BTreeMap<String, String>,
    inputs: Vec<(u32, u32)>,
    vattr: Vec<u32>,
    code: Vec<u64>,
    uniforms: Vec<(u32, u32)>,
}

/// (slot, vec4s, state) of one uniform in one stage.
type MesaUniform = (Option<u32>, u32, Option<String>);

#[derive(Default, Debug, Clone)]
struct Pair {
    vs_path: String,
    fs_path: String,
    /// (stage, dir) -> name -> location
    io: BTreeMap<(String, String), BTreeMap<String, u32>>,
    /// name, location, records
    attrs: Vec<(String, u32, Vec<Option<u32>>)>,
    /// (stage "frag"/"vert", name) -> every entry Mesa lists for it
    uniforms: BTreeMap<(String, String), Vec<MesaUniform>>,
    /// (stage, sampler name) -> Mesa's binding: the texture index its code
    /// carries in TMU config P0 (v3d_shc.c, uniform_names)
    bindings: BTreeMap<(String, String), u32>,
    fs: Stage,
    vs: Stage,
    cs: Stage,
    /// Built by OUR compiler (v3d::chain), not read from Mesa's fixture.
    ours: bool,
    /// A mutant of a fixture program (tmu_mutants): its stream may name a
    /// texture the fixture's bindings do not, on purpose.
    mutant: bool,
    /// V3D 7.1 words (FIXTURE_71), run through `sim::run_gen(Gen::V71, ..)`.
    v71: bool,
    /// The pair's own `v3d_shc` flags (the pin fixture's `flags` line: the
    /// return-size keys `--vs-ret32` / `--fs-ret32`); empty for the corpus.
    flags: Vec<String>,
}

impl Pair {
    fn gen(&self) -> Gen {
        if self.v71 {
            Gen::V71
        } else {
            Gen::V42
        }
    }
}

fn header(key: &str) -> usize {
    header_in(FIXTURE, key)
}

fn header_in(fixture: &str, key: &str) -> usize {
    let p = format!("# {key}: ");
    fixture
        .lines()
        .find_map(|l| l.strip_prefix(p.as_str()))
        .unwrap_or_else(|| panic!("no '{key}' header"))
        .parse()
        .expect("a number")
}

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or_else(|e| panic!("{s}: {e}"))
}

/// Every real pair of the corpus (the fixture's `real` lines), whether Mesa
/// compiles it or not.
fn real_pairs() -> Vec<(String, String)> {
    FIXTURE
        .lines()
        .filter_map(|l| l.strip_prefix("real "))
        .map(|l| {
            let (vs, fs) = l.split_once(' ').expect("real <vs> <fs>");
            (vs.to_string(), fs.to_string())
        })
        .collect()
}

fn parse() -> Vec<Pair> {
    parse_in(FIXTURE, false)
}

fn parse_in(fixture: &str, v71: bool) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut p: Option<Pair> = None;
    for line in fixture.lines() {
        if line.starts_with('#') || line.is_empty() || line.starts_with("real ") {
            continue;
        }
        let w: Vec<&str> = line.split(' ').collect();
        if w[0] == "pair" {
            p = Some(Pair { vs_path: w[1].into(), fs_path: w[2].into(), v71, ..Default::default() });
            continue;
        }
        let cur = p.as_mut().unwrap_or_else(|| panic!("a line outside a pair: {line}"));
        match w[0] {
            "end" => out.push(p.take().unwrap()),
            "flags" => cur.flags = w[1..].iter().map(|s| s.to_string()).collect(),
            "io" => {
                cur.io.entry((w[1].into(), w[2].into())).or_default().insert(w[3].into(), w[4].parse().unwrap());
            }
            "attr" => {
                let recs = w[3].split(',').map(|r| if r == "-" { None } else { Some(r.parse().unwrap()) }).collect();
                cur.attrs.push((w[1].into(), w[2].parse().unwrap(), recs));
            }
            "uniform" => {
                let slot = w[3].strip_prefix("slot=").map(|s| s.parse().unwrap());
                if let Some(b) = w[3].strip_prefix("binding=") {
                    cur.bindings.insert((w[1].into(), w[2].into()), b.parse().unwrap());
                }
                cur.uniforms.entry((w[1].into(), w[2].into())).or_default().push((
                    slot,
                    w[4].parse().unwrap(),
                    w.get(5).map(|s| s.to_string()),
                ));
            }
            "fs" | "vs" | "cs" => {
                let st = match w[0] {
                    "fs" => &mut cur.fs,
                    "vs" => &mut cur.vs,
                    _ => &mut cur.cs,
                };
                match w[1] {
                    "meta" => {
                        for kv in &w[2..] {
                            let (k, v) = kv.split_once('=').expect("key=value");
                            st.meta.insert(k.into(), v.into());
                        }
                    }
                    "input" => st.inputs.push((w[2].parse().unwrap(), w[3].parse().unwrap())),
                    "vattr" => st.vattr = w[2].split(',').map(|x| x.parse().unwrap()).collect(),
                    "code" => st.code = w[2..].iter().filter(|s| !s.is_empty()).map(|s| hex(s)).collect(),
                    "uniforms" => {
                        st.uniforms = w[2..]
                            .iter()
                            .filter(|s| !s.is_empty())
                            .map(|s| {
                                let (c, d) = s.split_once(':').unwrap();
                                (c.parse().unwrap(), hex(d) as u32)
                            })
                            .collect()
                    }
                    k => panic!("unknown stage line {k}"),
                }
            }
            k => panic!("unknown line {k}"),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Inputs.
// ---------------------------------------------------------------------------

/// The generator, with two modes: `.1` positive inputs only (the retry, see
/// run_pair); `.2` special values ([`Rng::attr`]): half the attribute
/// components are 0 (a quarter) or one of {0.5, -0.5, 1, -1}, for the negative control's
/// extra draws ([`control`]). On the default draws no attribute is 0 and no
/// two are equal, so `all(uv == 0)` never holds and `|x| + |y| == 0` cannot
/// be told from `|y| - |x| == 0`. Never 0 in w, which would put W at 0 for
/// a position attribute, and never in a uniform.
struct Rng(u64, bool, bool);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    /// A float in [-2, 2] with |x| >= 0.25: no denormal, no near-zero W.
    fn float(&mut self) -> f32 {
        let x = (self.next() % 7001) as f32 / 4000.0 + 0.25;
        // The second field: positive inputs only (the retry for a program
        // whose operand domain the first draw left, see run_pair).
        if self.next() & 1 == 0 || self.1 {
            x
        } else {
            -x
        }
    }
    /// Attribute component `c`: [`Rng::float`], or in the special-values
    /// mode half the time one of a few values that repeat.
    fn attr(&mut self, c: usize) -> f32 {
        const SPECIAL: [f32; 4] = [0.5, -0.5, 1.0, -1.0];
        if self.2 && self.next().is_multiple_of(2) {
            // 0 half the time (so both of a vec2 are 0 in one lane in 16).
            if self.next().is_multiple_of(2) {
                if c < 3 {
                    return 0.0;
                }
            } else {
                return SPECIAL[self.next() as usize % SPECIAL.len()];
            }
        }
        self.float()
    }
    fn pos(&mut self) -> f32 {
        self.float().abs()
    }
}

/// A GL uniform's shape: (columns, rows, integer or bool).
fn shape(gl_type: u16) -> Option<(u32, u32, bool)> {
    Some(match gl_type {
        0x1406 => (1, 1, false),
        0x8b50 => (1, 2, false),
        0x8b51 => (1, 3, false),
        0x8b52 => (1, 4, false),
        // int, bool, and uint and uvecN (GL_UNSIGNED_INT 0x1405,
        // GL_UNSIGNED_INT_VEC2..4 0x8dc6..0x8dc8; drawn 1..4 below).
        0x1404 | 0x8b56 | 0x1405 => (1, 1, true),
        0x8b53 | 0x8b57 | 0x8dc6 => (1, 2, true),
        0x8b54 | 0x8b58 | 0x8dc7 => (1, 3, true),
        0x8b55 | 0x8b59 | 0x8dc8 => (1, 4, true),
        0x8b5a => (2, 2, false),
        0x8b5b => (3, 3, false),
        0x8b5c => (4, 4, false),
        _ => return None,
    })
}

/// The shift [`trig_undetermined`] gives sin/cos, relative to max(1, |x|):
/// 2^-20, past the f32 argument reduction's error that Mesa's sequence (and
/// ours) has (5.3e-6 at x = 91, measured for qtparticleshaders_21's hash;
/// the bound there is 8.7e-5), and far below anything a picture shows.
const TRIG_SHIFT: f32 = 1.0 / 1_048_576.0;

/// The message of an output the language does not fix, one string (a
/// histogram key).
const TRIG_UNDETERMINED: &str = "unmeasured: undefined-precision trig (ES 3.00 4.5.1)";

/// Whether the IR's output `pick` moves past `close` when every sin/cos
/// result is shifted by +-[`TRIG_SHIFT`]: then the exact-sin value the IR
/// gives is one the language leaves open, and a disagreement there is not a
/// verdict. Asked only at a disagreement, so a pair whose outputs do not
/// depend on the shift is judged as before (a real defect in a shader that
/// happens to use sin still shows). A program with no sin/cos answers no.
/// Only the stage being compared is shifted: a hash in a vertex shader
/// feeding a varying still reads as a disagreement at the FS (the
/// conservative side; none in the corpus today).
fn trig_undetermined(
    m: &Module<'_>,
    input: &eval::Inputs<'_>,
    tex: &[eval::Texture],
    want: u32,
    pick: &dyn Fn(&eval::Outcome) -> Option<u32>,
    close: &dyn Fn(u32, u32) -> bool,
) -> bool {
    use yakogl::shaderc::online::ir::{AluOp, Op};
    let trig = m.instrs.iter().any(|i| matches!(i, Op::Alu(AluOp::Fsin | AluOp::Fcos, _)));
    trig && [TRIG_SHIFT, -TRIG_SHIFT].iter().any(|&d| {
        eval::run_with_trig_error(m, input, tex, d).ok().and_then(|o| pick(&o)).is_some_and(|v| !close(want, v))
    })
}

/// [`trig_undetermined`] on one shader with three outputs: Qt Quick 3D's
/// hash `fract(sin(k * 12.9898) * 43758.5453)` moves past the f16 tolerance
/// under the shift (the language does not fix it), `sin(k)` itself does not
/// (a disagreement there stays a disagreement), and `k * 2.0` has no sin
/// behind it. k = 7: the argument is 90.93, where the f32 reduction was
/// measured 5.3e-6 off. Revert check: a TRIG_SHIFT of 0 makes the first
/// assertion fail.
#[test]
fn only_an_output_the_trig_shift_moves_is_undetermined() {
    let mut mem = vec![0u8; 4 << 20];
    let a = Arena::new(&mut mem);
    let src = a
        .alloc_str(
            "precision highp float;\nuniform float k;\n\
             void main() { gl_FragColor = vec4(fract(sin(k * 12.9898) * 43758.5453), sin(k), k * 2.0, 1.0); }\n",
        )
        .unwrap();
    let l = lower::compile_to_ir(&a, sema::Stage::Fragment, src).map_err(|e| e.msg).unwrap();
    let m = &l.module;
    let d = m.uniforms.iter().find(|d| d.name == "k").expect("k");
    let mut uniforms = vec![0u32; m.uniform_dwords as usize];
    uniforms[d.dword_off as usize] = 7.0f32.to_bits();
    let input = eval::Inputs { io: &[], uniforms: &uniforms };
    let exact = eval::run(m, &input).expect("runs").output(IoSlot::FragColor(0)).expect("stored");
    let close =
        |a: u32, b: u32| close_f16(sim::f32_to_half(f32::from_bits(a)), sim::f32_to_half(f32::from_bits(b)), true);
    let at = |k: usize| move |o: &eval::Outcome| o.output(IoSlot::FragColor(0)).map(|c| c[k]);
    assert!(trig_undetermined(m, &input, &[], exact[0], &at(0), &close), "the hash is not fixed by the language");
    assert!(!trig_undetermined(m, &input, &[], exact[1], &at(1), &close), "sin(k) itself stays within the tolerance");
    assert!(!trig_undetermined(m, &input, &[], exact[2], &at(2), &close), "k * 2.0 does not move");
}

/// Why a pair is not tried, or why a stage stops.
enum Skip {
    NotTried(String),
    Unmodelled(String),
}

/// The uniform values of both layouts, from one draw per (name, element,
/// column, row): the IR's std430 block, and Mesa's per-stage vec4 slots
/// (`QUNIFORM_UNIFORM` data is the dword offset slot * 4 + component, a
/// column or array element per slot; `uniform_names`' `vec4s` says so).
struct Uniforms {
    fs_block: Vec<u32>,
    vs_block: Vec<u32>,
    /// (stage "frag"/"vert", Mesa dword) -> value
    mesa: BTreeMap<(String, u32), u32>,
}

/// The reason for the dEQP loop entries of [`UNIFORM_OVERRIDES`].
const LOOP_VALUES: &str = "dEQP's values (es2fShaderLoopTests.cpp: ui_one..ui_three = 1..3); on random values \
     a uniform-bounded loop runs up to the unroller's pass bound, a count the dEQP case never draws";

/// The reason for the dEQP indexing entries of [`UNIFORM_OVERRIDES`].
const DYNIDX_VALUES: &str = "dEQP's values (es2fShaderIndexingTests.cpp: ui_zero..ui_three = 0..3, \
     ui_four = 4); any other value writes lanes the reads never see and leaves read lanes undefined, \
     or reads past the vector's end";

/// Uniform values the source restricts or the draw must hit: the draw
/// keeps inputs inside the program's defined behaviour, or on the path a
/// control must see, so that programs are compared on what matters. Each
/// entry: a stage source, the uniform, its element and component (0 for a
/// non-array or a scalar), the value's bits, and the reason.
const UNIFORM_OVERRIDES: &[(&str, &str, u32, u32, u32, &str)] = &[
    ("es100/dynidx.frag", "ui_zero", 0, 0, 0, DYNIDX_VALUES),
    ("es100/dynidx.frag", "ui_one", 0, 0, 1, DYNIDX_VALUES),
    ("es100/dynidx.frag", "ui_two", 0, 0, 2, DYNIDX_VALUES),
    ("es100/dynidx.frag", "ui_three", 0, 0, 3, DYNIDX_VALUES),
    ("es100/dynidx_loop.frag", "ui_four", 0, 0, 4, DYNIDX_VALUES),
    ("es100/loop_uniform.frag", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/ret_dynloop_never.frag", "ui_one", 0, 0, 1, LOOP_VALUES),
    ("es100/loop_uniform.dowhile.vert", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/loop_nested.frag", "ui_one", 0, 0, 1, LOOP_VALUES),
    ("es100/loop_nested.frag", "ui_two", 0, 0, 2, LOOP_VALUES),
    ("es100/loop_nested.frag", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/loop_nested.vert", "ui_two", 0, 0, 2, LOOP_VALUES),
    ("es100/loop_nested.vert", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/loop_nested.while.frag", "ui_one", 0, 0, 1, LOOP_VALUES),
    ("es100/loop_nested.while.frag", "ui_two", 0, 0, 2, LOOP_VALUES),
    ("es100/loop_nested.while.frag", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/loop_nested.dowhile.frag", "ui_one", 0, 0, 1, LOOP_VALUES),
    ("es100/loop_nested.dowhile.frag", "ui_two", 0, 0, 2, LOOP_VALUES),
    ("es100/loop_nested.dowhile.frag", "ui_three", 0, 0, 3, LOOP_VALUES),
    ("es100/discard_dynloop.frag", "ui_one", 0, 0, 1, LOOP_VALUES),
    ("es100/discard_dynloop.frag", "ui_two", 0, 0, 2, LOOP_VALUES),
    ("es100/tmparr_const.frag", "ui_zero", 0, 0, 0, DYNIDX_VALUES),
    ("es100/tmparr_const.frag", "ui_one", 0, 0, 1, DYNIDX_VALUES),
    ("es100/tmparr_const.frag", "ui_two", 0, 0, 2, DYNIDX_VALUES),
    ("es100/tmparr_const.frag", "ui_three", 0, 0, 3, DYNIDX_VALUES),
    ("es100/tmparr_const.vert", "ui_zero", 0, 0, 0, DYNIDX_VALUES),
    ("es100/tmparr_const.vert", "ui_one", 0, 0, 1, DYNIDX_VALUES),
    ("es100/tmparr_const.vert", "ui_two", 0, 0, 2, DYNIDX_VALUES),
    ("es100/tmparr_const.vert", "ui_three", 0, 0, 3, DYNIDX_VALUES),
    (
        "es100/matdyn.frag",
        "u_i",
        0,
        0,
        1,
        "arr[i], arr[i + 1] with float arr[3] and col[i - 1] with vec2 col are in \
         range only for i == 1; GLSL ES 1.00 r17 sections 4.1.9 and 5.5 make a \
         non-constant index out of range undefined behaviour, and on u_i = 0 the \
         IR read col[1] where Mesa's code read col[0]",
    ),
    (
        "femtovg/fill_image.glyph.frag",
        "frag",
        11,
        0,
        0x3fc0_0000, // 1.5: glyphTextureType = int(frag[11].x) = 1
        "glyphTextureType 1 (femtovg's alpha-only glyph atlas) is the only path \
         on which renderImage()'s texel reaches the colour (otherwise result is \
         set to vec4(1)); random draws never hit it, and the TMUT/TMUS piece \
         control of this pair survived until they did (caught with it, measured)",
    ),
    (
        "es300/vol.frag",
        "zz",
        0,
        0,
        0x3f00_0000, // 0.5
        "texelFetch(vol, ivec3(0, 0, int(zz * textureSize(vol, 0).z)), 0) is undefined outside the \
         harness volume's TEXTURE_LAYERS slices (GL ES 3.0 8.8) and refused by the interpreter and the \
         evaluator; 0.5 fetches slice 1 and samples it (w = 1.5, inside a slice)",
    ),
    (
        "es300/array.frag",
        "layer",
        0,
        0,
        0x3f80_0000, // 1.0
        "texelFetch(layers, ivec3(..., int(layer)), 0) is undefined outside the harness array's \
         TEXTURE_LAYERS layers and refused; 1.0 fetches and samples layer 1",
    ),
    (
        "es300/texfetch.frag",
        "lvl",
        0,
        0,
        0,
        "texelFetch(s, p, lvl) and (s, p + (1, 0), lvl) are undefined outside the texture and refused by \
         the interpreter and the evaluator: the index is read by fetches alone, so pair_textures gives it \
         the TEXTURE_LEVELS chain (7x7, 3x3, 1x1), and level 0 with p = (2, 1) keeps both fetches inside; \
         the TMUT <-> TMUB control then fetches (2, 0) of level 1, inside too, and is caught",
    ),
    ("es300/texfetch.frag", "p", 0, 0, 2, "see lvl"),
    ("es300/texfetch.frag", "p", 0, 1, 1, "see lvl"),
];

/// Attribute values the draw must keep inside a program's defined
/// behaviour, like [`UNIFORM_OVERRIDES`]: a stage source, the attribute, the
/// factor the drawn values ([`Rng::attr`]) are scaled by, and the reason.
/// Only the pairs whose source is named are scaled, so no other pair's draw
/// moves.
const ATTRIBUTE_SCALES: &[(&str, &str, f32, &str)] = &[(
    "es300/array.frag",
    "pos",
    0.4,
    "texelFetch(layers, ivec3(int(uv.x * sz.x), int(uv.y * sz.y), ...), 0) with uv = pos * 0.5 + 0.5 \
     names a texel outside the 5x5 harness level unless |pos| < 1 (undefined in GL, refused by the \
     interpreter and the evaluator); the drawn values are in [0.25, 2], so 0.4 keeps every lane's fetch \
     inside (|pos| <= 0.8)",
)];

/// The factor [`ATTRIBUTE_SCALES`] gives attribute `name` of pair `p`.
fn attribute_scale(p: &Pair, name: &str) -> f32 {
    ATTRIBUTE_SCALES
        .iter()
        .find(|(src, a, _, _)| (p.fs_path == *src || p.vs_path == *src) && *a == name)
        .map_or(1.0, |(_, _, s, _)| *s)
}

/// One uniform value a scenario sets: (uniform, element, component, bits).
type ScenarioValue = (&'static str, u32, u32, u32);

thread_local! {
    /// Uniform values a scenario of [`executed_instruction_counts_are_pinned`]
    /// sets in every pair it runs; they come before [`UNIFORM_OVERRIDES`].
    /// Empty everywhere else.
    static SCENARIO: core::cell::RefCell<Vec<ScenarioValue>> = const { core::cell::RefCell::new(Vec::new()) };
}

/// The value the running scenario, else [`UNIFORM_OVERRIDES`], gives element
/// `e`, component `r` of uniform `name` of pair `p`.
fn uniform_override(p: &Pair, name: &str, e: u32, r: u32) -> Option<u32> {
    if let Some(v) = SCENARIO.with(|s| s.borrow().iter().find(|x| x.0 == name && x.1 == e && x.2 == r).map(|x| x.3)) {
        return Some(v);
    }
    UNIFORM_OVERRIDES
        .iter()
        .find(|(src, u, oe, orr, _, _)| (p.fs_path == *src || p.vs_path == *src) && *u == name && *oe == e && *orr == r)
        .map(|(_, _, _, _, v, _)| *v)
}

fn build_uniforms(p: &Pair, fsm: &Module, vsm: &Module, rng: &mut Rng) -> Result<Uniforms, Skip> {
    let mut vals: BTreeMap<(String, u32, u32, u32), u32> = BTreeMap::new();
    let mut u = Uniforms {
        fs_block: vec![0; fsm.uniform_dwords as usize],
        vs_block: vec![0; vsm.uniform_dwords as usize],
        mesa: BTreeMap::new(),
    };
    for (st, m) in [("frag", fsm), ("vert", vsm)] {
        let slots = mesa_slots(p, st, m)?;
        for d in m.uniforms.iter() {
            if d.dword_off == yakogl::shaderc::SHC_UNIFORM_NO_BLOCK {
                continue;
            }
            let Some((cols, rows, int)) = shape(d.gl_type) else {
                return Err(Skip::NotTried(format!("uniform {} of GL type {:#x}", d.name, d.gl_type)));
            };
            let bool_ = matches!(d.gl_type, 0x8b56..=0x8b59);
            let unsigned = matches!(d.gl_type, 0x1405 | 0x8dc6..=0x8dc8);
            let len = d.array_len.max(1) as u32;
            let stride = d.dwords as u32 / len;
            let colstride = if cols == 2 { 2 } else { 4 };
            let mesa_slot = slots.get(d.name).copied();
            for e in 0..len {
                for c in 0..cols {
                    for r in 0..rows {
                        let v = *vals.entry((d.name.to_string(), e, c, r)).or_insert_with(|| {
                            if bool_ {
                                // Mesa's GL stores true as ~0 on a driver with
                                // native integers (st_extensions.c:1356); the
                                // IR reads any non-zero dword as true (I2b).
                                if rng.next() & 1 == 0 {
                                    0
                                } else {
                                    u32::MAX
                                }
                            } else if let Some(v) = uniform_override(p, d.name, e, c * rows + r) {
                                v
                            } else if unsigned {
                                // 1..4: the corpus's uints are counts that
                                // divide (Qt Quick 3D particles'
                                // qt_countPerSlice), and a division by zero
                                // is undefined, so the evaluator refuses it
                                1 + rng.next() % 4
                            } else if int {
                                rng.next() % 4
                            } else {
                                rng.float().to_bits()
                            }
                        });
                        let ir = (d.dword_off as u32 + e * stride + c * colstride + r) as usize;
                        let block = if st == "frag" { &mut u.fs_block } else { &mut u.vs_block };
                        if let Some(x) = block.get_mut(ir) {
                            *x = v;
                        }
                        if let Some(slot) = mesa_slot {
                            u.mesa.insert((st.to_string(), (slot + e * cols + c) * 4 + r), v);
                        }
                    }
                }
            }
        }
    }
    // Mesa's own state uniforms, which the IR does not have. The only one a
    // triangle draw reads is gl_FbWposYTransform (a gl_FragCoord read):
    // nir_lower_wpos_ytransform makes y' = (y + adjY) * T[base] + T[base + 1]
    // (nir_lower_wpos_ytransform.c:104-110), and with v3d's conventions
    // (origin upper left, pixel centre half-integer; v3d_shc.c:189-192) and
    // an ES shader's (lower left, half-integer) adjY is 0 and base is 0.
    // T[0], T[1] are the window transform the IR's gl_FragCoord.y is given
    // (WPOS_SCALE, WPOS_OFFSET, the ones our QUNIFORM_FB_WPOS_Y_SCALE/_OFFSET
    // reads); T[2], T[3], the other orientation, are not read.
    for ((st, _), entries) in p.uniforms.iter() {
        let Some((slot, _, state)) = entries.first() else { continue };
        match (state.as_deref(), slot) {
            (None, _) => {}
            (Some("FB_WPOS_Y_TRANSFORM"), Some(slot)) => {
                for (c, v) in [WPOS_SCALE, WPOS_OFFSET, 1.0, 0.0].iter().enumerate() {
                    u.mesa.insert((st.clone(), slot * 4 + c as u32), v.to_bits());
                }
            }
            (Some(other), _) => return Err(Skip::NotTried(format!("state uniform {other}"))),
        }
    }
    Ok(u)
}

/// Mesa's vec4 slot of each IR uniform row of one stage. A row Mesa names
/// itself has its slot. A struct uniform is one Mesa uniform (`ubuf`, 28
/// vec4s) and several IR rows (`ubuf.mvp`, ...): its members take vec4 slots
/// in declaration order, one per column or array element (the vec4 count
/// Mesa reports is checked against the sum).
fn mesa_slots<'m>(p: &Pair, st: &str, m: &Module<'m>) -> Result<BTreeMap<&'m str, u32>, Skip> {
    let mut out = BTreeMap::new();
    // struct -> (next slot, end)
    let mut next: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    // Mesa may list one name more than once (es300/cube: `axis` in the VS
    // twice, after its link step moved an FS expression into the VS). Which
    // entry a dword belongs to is then not something this mapping can tell.
    for ((s, name), v) in p.uniforms.iter() {
        if s == st && v.len() > 1 {
            return Err(Skip::NotTried(format!("Mesa lists {st} uniform {name} {} times", v.len())));
        }
    }
    let one = |k: (String, String)| p.uniforms.get(&k).and_then(|v| v.first());
    for d in m.uniforms.iter().filter(|d| d.dword_off != yakogl::shaderc::SHC_UNIFORM_NO_BLOCK) {
        if let Some((slot, _, _)) = one((st.to_string(), d.name.to_string())) {
            if let Some(s) = slot {
                out.insert(d.name, *s);
            }
            continue;
        }
        let Some((outer, _)) = d.name.split_once('.') else { continue };
        let Some((Some(base), vec4s, _)) = one((st.to_string(), outer.to_string())) else { continue };
        let (at, end) = next.entry(outer.to_string()).or_insert((*base, base + vec4s));
        let Some((cols, _, _)) = shape(d.gl_type) else {
            return Err(Skip::NotTried(format!("uniform {} of GL type {:#x}", d.name, d.gl_type)));
        };
        out.insert(d.name, *at);
        *at += cols * d.array_len.max(1) as u32;
        if *at > *end {
            return Err(Skip::NotTried(format!("struct uniform {outer}: members overrun its {vec4s} vec4s")));
        }
    }
    for (outer, (at, end)) in next {
        if at != end {
            return Err(Skip::NotTried(format!("struct uniform {outer}: members fill {at} of {end} vec4 slots")));
        }
    }
    Ok(out)
}

/// The system values a lane's vertex carries.
const INSTANCE_ID: u32 = 3;
/// The vertex ID of each lane: lane + 7, so an ID read as the lane number
/// shows, and past the small integers whose float bits' low halves are 0.
/// A vertex shader that indexes an array by the ID gets IDs inside it:
/// every such shader in the corpus is a Qt Quick 3D sprite particle that
/// draws a 4-vertex strip per instance and reads `const vec2 _252[4]` (or
/// its twins) at gl_VertexID, and an ID past 3 is an out-of-bounds read,
/// undefined; with lane + 7 there the corner carried nothing a draw could
/// vary, and a mutant on `texcoord.x * qt_spriteConfig.y` survived every
/// draw of qtparticleshaders_58 (2026-09-26). (lane + 3) % 4 still differs
/// from the lane number in every lane. The array length is checked, not
/// assumed: another length is refused as unmodelled.
fn vertex_ids(p: &Pair) -> Result<[u32; LANES], Skip> {
    let full = source_path(&p.vs_path);
    let text = std::fs::read_to_string(&full).map_err(|e| Skip::NotTried(format!("read {}: {e}", p.vs_path)))?;
    let indexed = ["[cornerIndex]", "[gl_VertexID]"].iter().find_map(|k| {
        let at = text.find(k)?;
        let name = text[..at].rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next()?;
        Some(name.to_string())
    });
    let Some(name) = indexed else {
        return Ok(core::array::from_fn(|l| l as u32 + 7));
    };
    if !text.contains(&format!("{name}[4] =")) {
        return Err(Skip::Unmodelled(format!("{}: {name} indexed by the vertex ID is not a [4] array", p.vs_path)));
    }
    Ok(core::array::from_fn(|l| (l as u32 + 3) % 4))
}

/// Where the harness puts a stage's uniform storage (Gallium's constant
/// buffer 0) for LDUNIFA: any address serves; this one is not 0, so an
/// address computed from nothing does not land in it.
const UNIFORM_BASE: u32 = 0x1000_0000;

/// The memory a stage's LDUNIFA may read: its uniform storage, the vec4
/// slots of `QUNIFORM_UNIFORM` (slot * 4 + component dwords), with padding
/// left undefined. Mesa's program is the only one that reads it: ours emits
/// no UBO address yet. And the textures, the same set for both stages. The
/// thread TIDX reads is the program's last one (`threads` - 1), so a spill
/// address's per-thread term is not 0.
fn env(u: &Uniforms, stage: &str, st: &Stage, texs: &[sim::Texture]) -> sim::Env {
    let dwords: Vec<(u32, u32)> = u.mesa.iter().filter(|((s, _), _)| s == stage).map(|((_, d), v)| (*d, *v)).collect();
    let n = dwords.iter().map(|(d, _)| *d as usize + 1).max().unwrap_or(0);
    let mut words = vec![None; n];
    for (d, v) in dwords {
        words[d as usize] = Some(v);
    }
    // The program's thread count, as its prog_data says: absent is passed as
    // 0, which the interpreter refuses at a TMU look-up rather than assume.
    let threads: Option<u32> = st.meta.get("threads").and_then(|t| t.parse().ok());
    sim::Env {
        memory: vec![sim::Region { base: UNIFORM_BASE, words }],
        textures: texs.to_vec(),
        // no sampler entries: NEAREST, the texture's minification filter,
        // CLAMP_TO_EDGE, as the harness textures were always sampled
        samplers: Vec::new(),
        thread: threads.map_or(0, |t| t.max(1) - 1),
        threads: threads.unwrap_or(0),
        // derivatives stay unmodelled: the corpus' pinned counts were
        // taken without a quad layout
        quads: false,
        // the corpus' textures are float ones
        integer_textures: 0,
        // no shadow sampler: a look-up that writes TMUDREF is unmodelled
        // here (the harness has no compare function to give both sides)
        compare: Vec::new(),
    }
}

/// The textures eval.rs samples for stage `st`, by the IR's sampler
/// binding, so that the IR reads the texels Mesa's program reads.
///
/// Mesa's code names a texture by its index in P0 (QUNIFORM_TMU_CONFIG_P0,
/// bits 24..31), which is the sampler's `data.binding` after
/// gl_nir_lower_samplers_as_deref.c:388; v3d_shc prints that binding per
/// sampler name, and element k of a sampler array is binding + k. The IR's
/// sampler with the same name reads the harness texture of that index. An
/// IR sampler Mesa does not list (it dropped an unused one) gets a texture
/// no index has (every texel -1), so a look-up through it cannot agree.
/// Our program's P0 names the IR's reflection binding itself (v3d-m5's
/// convention, v3d-backend.md). Every index in the stage's P0 words must be
/// one of the listed bindings, or the mapping is not believed and the pair
/// is not tried. (Our side is UNEXERCISED until our compiler selects a
/// texture look-up: chain.rs refuses every TMU access today.)
fn eval_textures(
    p: &Pair,
    st: &Stage,
    stage: &str,
    m: &Module,
    all: &[sim::Texture],
) -> Result<Vec<eval::Texture>, Skip> {
    // (A program with sampler uniforms and no look-up, es300/texsize.frag's
    // textureSize alone, has no P0 word: its samplers are bound all the
    // same, for the sizes.)
    let indices: std::collections::BTreeSet<u32> =
        st.uniforms.iter().filter(|(c, _)| *c == 40).map(|(_, d)| d >> 24).collect();
    // Of the sampler's kind, so a look-up through it reaches its texels
    // (and disagrees) rather than stopping on the kind.
    let unbound = |dim: TexDim| {
        let mut t = texture(0, dim, false);
        for l in &mut t.levels {
            for f in &mut l.faces {
                f.fill([-1.0; 4]);
            }
        }
        t
    };
    let mut listed = std::collections::BTreeSet::new();
    let mut out: Vec<eval::Texture> = Vec::new();
    for d in m.uniforms.iter().filter(|d| d.dword_off == yakogl::shaderc::SHC_UNIFORM_NO_BLOCK) {
        // The index the program's P0 names for this sampler: for Mesa's
        // program the binding v3d_shc printed; for ours the reflection
        // binding itself (v3d-backend.md, "Textures: the P0/P1 uniform
        // words": bits 24..31 name the sampler's binding, as Op::Tex does).
        let mesa = if p.ours {
            Some(u32::from(d.binding))
        } else {
            p.bindings.get(&(stage.to_string(), d.name.to_string())).copied()
        };
        let dim = sampler_dim(d.gl_type);
        for k in 0..u32::from(d.array_len.max(1)) {
            let b = usize::from(d.binding) + k as usize;
            while out.len() <= b {
                out.push(unbound(TexDim::D2));
            }
            out[b] = unbound(dim);
            if let Some(t) = mesa.and_then(|mb| all.get((mb + k) as usize)) {
                listed.insert(mesa.unwrap() + k);
                out[b] = t.clone();
            }
        }
    }
    if let Some(i) = indices.iter().find(|i| !listed.contains(i)).filter(|_| !p.mutant) {
        return Err(Skip::NotTried(format!(
            "{stage}: {} reads texture index {i}, which no IR sampler's binding names",
            who(p)
        )));
    }
    Ok(out)
}

/// How many textures the harness binds, by index: 16, every sampler binding
/// our compiler can emit (reflect.rs hands out 0..15; the GL core reports
/// GL_MAX_TEXTURE_IMAGE_UNITS = 16, context.rs CAP_TEXTURE_UNITS), so no
/// legal binding reads "not tried" for want of a texture.
const TEXTURE_UNITS: u32 = 16;
/// Odd, so that a coordinate of 0.5 (a gradient ramp sampled along its
/// middle row, vec2(t, 0.5): the Qt gradient shaders) lands on a texel
/// centre, 2.5, not on the edge 2.0 that a 4-texel side puts it on.
const TEXTURE_SIZE: u32 = 5;

/// What the texture model can and cannot vouch for (v3d-tex, from Mesa
/// 26.2.1 and our Slint path: femtovg 0.26 and Slint patched for no_std,
/// examples/nostd): every texture on the path is
/// RGBA8 (text is composed on the CPU into a premultiplied RGBA8 texture per
/// Text item), with a 16-bit return, one level and the swizzle in the texture
/// record (so the program always sees R, G, B, A). The sampler is the
/// driver's, and on this path it is LINEAR for text and images alike
/// (ImageRendering::Smooth, CLAMP_TO_EDGE; gradients REPEAT on T), which
/// neither the interpreter nor eval.rs models: they sample NEAREST. So an
/// agreement vouches for the compiled TMU sequence (the config words, the
/// coordinate writes, the result order and their piece controls), never for
/// the filtered values a board shows; that evidence is the board's, and it
/// exists: gl_test case 109 "texlinear" PASSed on the Pi 4 (build 27f7382c;
/// docs/online-shaderc/v3d-backend.md, "LINEAR on the board"): LINEAR with
/// CLAMP_TO_EDGE and with REPEAT, 1024 of 1024 pixels within dEQP's
/// sampleLinear2D threshold, the largest error 0.56 of a 1/255 step (dEQP
/// allows 3.98). The TMU's rounding of an 8-bit texel n/255 to f16 is a
/// board question too; these texels are exact.
///
/// The texture bound to unit `u` (2D, cube, 2D array or 3D by `dim`, one
/// level or TEXTURE_LEVELS, as [`pair_textures`] decides): one level is 5x5
/// RGBA, texel (i, j) of image f (0 for 2D; the GL face index for a cube;
/// the layer of a 2D array, TEXTURE_LAYERS of them at every level; the
/// slice of a 3D texture, TEXTURE_LAYERS at level 0 and minified with the
/// level) is
/// ((8u + i + 1)/128 + j/1024, (8u + j + 1)/128, (32u + i + 5j)/512 + f/4,
/// 1 - (32u + i + 5j)/1024); a mipmapped one is TEXTURE_MIP_SIZE wide (see
/// TEXTURE_LEVELS). Every value is exact in f16, so a 16-bit TMU result
/// carries it unrounded. EVERY channel names the unit (distinct across the
/// 16 at every texel), so a program that reads only one channel still sees
/// a wrong texture (a program reading only .x, as the Qt distance-field text
/// did while it was in the corpus, until #1509); red names the row as well
/// as the column, so two look-ups one row apart differ in .x too (the Qt
/// outlined text read .x at sampleCoord and one row up: with red
/// naming the column only, its first two results were equal and trading
/// their LDTMU destinations survived, 2026-09-29); blue names the face,
/// layer or slice and alpha the level, so a wrong image or level shows; and
/// none is symmetric in i and j, so a swapped coordinate shows.
fn texture(u: u32, dim: TexDim, mip: bool) -> sim::Texture {
    use yakogl::shaderc::online::texref::{Level, MinFilter};
    let levels = if mip { TEXTURE_LEVELS } else { 1 };
    let level = |k: u32| {
        let n = ((if mip { TEXTURE_MIP_SIZE } else { TEXTURE_SIZE }) >> k).max(1);
        let images = match dim {
            TexDim::D2 => 1,
            TexDim::Cube => 6,
            TexDim::D2Array => TEXTURE_LAYERS,
            TexDim::D3 => (TEXTURE_LAYERS >> k).max(1),
        };
        let face = |f: u32| -> Vec<[f32; 4]> {
            (0..n * n)
                .map(|x| {
                    let (i, j) = ((x % n) as f32, (x / n) as f32);
                    let (u, f, k) = (u as f32, f as f32, k as f32);
                    if mip {
                        let t = i + 7.0 * j;
                        [
                            (8.0 * u + i + 1.0) / 128.0 + j / 1024.0,
                            (8.0 * u + j + 1.0) / 128.0,
                            (64.0 * u + t) / 1024.0 + f / 8.0,
                            1.0 - (64.0 * u + t) / 2048.0 - k / 16.0,
                        ]
                    } else {
                        let t = i + 5.0 * j;
                        [
                            (8.0 * u + i + 1.0) / 128.0 + j / 1024.0,
                            (8.0 * u + j + 1.0) / 128.0,
                            (32.0 * u + t) / 512.0 + f / 4.0,
                            1.0 - (32.0 * u + t) / 1024.0 - k / 16.0,
                        ]
                    }
                })
                .collect()
        };
        Level { width: n, height: n, faces: (0..images).map(face).collect() }
    };
    sim::Texture {
        cube: dim == TexDim::Cube,
        min: if mip { MinFilter::NearestMipmapNearest } else { MinFilter::Nearest },
        levels: (0..levels).map(level).collect(),
    }
}

/// The layers of a harness 2D array, and the level-0 depth of a harness 3D
/// texture: three, so a layer or slice coordinate has an inside and two
/// clamped ends, and TEXTURE_SIZE's odd rule holds for the slices too (a
/// coordinate of 0.5 is slice 1's middle, not an edge).
const TEXTURE_LAYERS: u32 = 3;

/// The dimension of a sampler uniform's GL type: GL_SAMPLER_CUBE,
/// GL_SAMPLER_2D_ARRAY and its int/uint forms (0x8dc1, 0x8dcf, 0x8dd7),
/// GL_SAMPLER_3D and its int/uint forms (0x8b5f, 0x8dcb, 0x8dd3); the rest
/// are 2D.
fn sampler_dim(gl_type: u16) -> TexDim {
    match gl_type {
        GL_SAMPLER_CUBE => TexDim::Cube,
        0x8dc1 | 0x8dcf | 0x8dd7 => TexDim::D2Array,
        0x8b5f | 0x8dcb | 0x8dd3 => TexDim::D3,
        _ => TexDim::D2,
    }
}

/// The levels of a mipmapped harness texture: 7x7, 3x3, 1x1. Odd at every
/// level, as TEXTURE_SIZE is at its one, so a coordinate of 0.5 (a cube
/// face's centre, a ramp's middle row) is a texel centre on every level,
/// never an edge: from 5, level 1 would be 2x2, where 0.5 is the edge and
/// every such look-up is refused (measured: skybox_300's TMUB control read
/// "unmeasured" there). Its texels as [`texture`]'s, with 7 texels a row:
/// (8u + i + 1)/128 + j/1024, (8u + j + 1)/128, (64u + i + 7j)/1024 + f/8,
/// 1 - (64u + i + 7j)/2048 - k/16 for face f of level k; each exact in f16,
/// each channel still naming the unit.
const TEXTURE_LEVELS: u32 = 3;
const TEXTURE_MIP_SIZE: u32 = 7;

/// `GL_SAMPLER_CUBE`, a uniform's `gl_type` for a samplerCube.
const GL_SAMPLER_CUBE: u16 = 0x8b60;

/// The textures a pair's two programs read, by the index their P0 names:
/// for each index its kind and its levels, decided from the IR's look-ups
/// through it (both stages). The look-up's dimension is the texture's (a
/// cube, a 2D array of TEXTURE_LAYERS layers, a 3D texture TEXTURE_LAYERS
/// deep, else 2D); an index every look-up of which has an explicit level
/// of detail (`TexLod::Lod`, and every vertex look-up is one: the front
/// end makes an implicit one `Lod(0.0)`) gets TEXTURE_LEVELS levels and
/// NEAREST_MIPMAP_NEAREST, so the level a program asks for shows in the
/// value; every other index (a `texelFetch`'s included: its level is an
/// integer the draw must keep inside, UNIFORM_OVERRIDES) has one level,
/// read the same at any level of detail, so an implicit look-up (the
/// derivatives', which neither side models) stays comparable. An index
/// read as two dimensions is not tried. An index the programs do not read
/// takes the kind and levels of its neighbour `u ^ 1`, so the P0 control
/// (texture index bit 24 flipped, tmu_mutants) reads a texture of the kind
/// its look-up asks for, with other texels, and must disagree on the
/// values; of another kind, every draw would stop on the kind and the
/// control could only read "unmeasured".
fn pair_textures(p: &Pair, fsm: &Module, vsm: &Module) -> Result<Vec<sim::Texture>, Skip> {
    use yakogl::shaderc::online::ir::{Op, TexLod};
    let mut plan: BTreeMap<u32, (TexDim, bool)> = BTreeMap::new();
    for (stage, m) in [("frag", fsm), ("vert", vsm)] {
        for op in m.instrs {
            /* a textureSize names the index's dimension too (and no level
             * of detail: it leaves the mipmap choice to the look-ups) */
            let (dim, sampler, lod) = match *op {
                Op::Tex { dim, sampler, lod, .. } => (dim, sampler, Some(lod)),
                Op::TexSize { dim, sampler, .. } => (dim, sampler, None),
                _ => continue,
            };
            let Some((d, k)) =
                m.uniforms.iter().filter(|d| d.dword_off == yakogl::shaderc::SHC_UNIFORM_NO_BLOCK).find_map(|d| {
                    let k = u32::from(sampler).checked_sub(u32::from(d.binding))?;
                    (k < u32::from(d.array_len.max(1))).then_some((d, k))
                })
            else {
                continue;
            };
            let index = if p.ours {
                Some(u32::from(sampler))
            } else {
                p.bindings.get(&(stage.to_string(), d.name.to_string())).map(|b| b + k)
            };
            let Some(index) = index else { continue };
            let e = plan.entry(index).or_insert((dim, true));
            if e.0 != dim {
                return Err(Skip::NotTried(format!("texture index {index} is read as {:?} and as {dim:?}", e.0)));
            }
            if let Some(lod) = lod {
                /* a texelFetch's integer level is explicit too */
                e.1 &= matches!(lod, TexLod::Lod(_) | TexLod::Fetch(_));
            }
        }
    }
    Ok((0..TEXTURE_UNITS)
        .map(|u| {
            let (dim, mip) = plan.get(&u).or_else(|| plan.get(&(u ^ 1))).copied().unwrap_or((TexDim::D2, false));
            texture(u, dim, mip)
        })
        .collect())
}

/// Which lanes see a back-facing primitive: a third of them, so both
/// answers of gl_FrontFacing are in every run.
fn back_facing(lane: usize) -> bool {
    lane % 3 == 1
}

/// The spill buffer (QUNIFORM_SPILL_OFFSET) and its per-thread size
/// (QUNIFORM_SPILL_SIZE_PER_THREAD): any address serves that no other
/// region uses; the size only has to keep the threads apart.
const SPILL_BASE: u32 = 0x3000_0000;
const SPILL_SIZE_PER_THREAD: u32 = 0x1_0000;

const X_SCALE: f32 = 8192.0;
/// gl_FragCoord.y's window transform, y' = y * WPOS_SCALE + WPOS_OFFSET: a
/// window of height 64, the range the harness draws y from. Not the
/// identity, so a program that drops the transform, or swaps its two words,
/// computes a different y' from the IR's everywhere but y = 32.
const WPOS_SCALE: f32 = -1.0;
/// gl_PointCoord's y transform our QUNIFORM_FB_PNTC_Y_SCALE / _OFFSET carry:
/// a window target's (v3d-glue's job builder, Mesa's STATE_FB_PNTC_Y_TRANSFORM
/// with FlipY), so the flip is exercised.
const PNTC_SCALE: f32 = -1.0;
const PNTC_OFFSET: f32 = 1.0;
const WPOS_OFFSET: f32 = 64.0;
const Y_SCALE: f32 = -6144.0;
const Z_SCALE: f32 = 0.5;
const Z_OFFSET: f32 = 0.5;

/// Mesa's uniform stream for one stage, resolved to values. Contents that
/// feed an I/O path the interpreter does not model are named. `texs` are
/// the draw's textures by index ([`pair_textures`]), for the size words.
fn stream(st: &Stage, stage: &str, u: &Uniforms, ours: bool, texs: &[sim::Texture]) -> Result<Vec<u32>, Skip> {
    let mut out = Vec::new();
    for &(contents, data) in &st.uniforms {
        out.push(match contents {
            0 => data,
            // Our QUNIFORM_UNIFORM's `data` is the dword of the stage's
            // uniform block as the IR lays it out (select.rs QUNIFORM_UNIFORM),
            // the block eval.rs reads; Mesa's is a vec4-slot dword offset.
            1 if ours => {
                let block = if stage == "frag" { &u.fs_block } else { &u.vs_block };
                *block.get(data as usize).ok_or_else(|| {
                    Skip::NotTried(format!("{stage}: our QUNIFORM_UNIFORM dword {data} is past the block"))
                })?
            }
            1 => *u
                .mesa
                .get(&(stage.to_string(), data))
                .ok_or_else(|| Skip::NotTried(format!("{stage} QUNIFORM_UNIFORM dword {data} maps to no uniform")))?,
            // QUNIFORM_UBO_ADDR: v3d_unit_data_create(unit, offset)
            // (v3d_compiler.h:371); unit 0 is Gallium's constant buffer, the
            // stage's uniform storage, which the harness places at
            // UNIFORM_BASE (see env()).
            50 if data >> 24 == 0 => UNIFORM_BASE + (data & 0xff_ffff),
            50 => return Err(Skip::NotTried(format!("{stage}: a UBO address for buffer {}", data >> 24))),
            2 => X_SCALE.to_bits(),
            3 => Y_SCALE.to_bits(),
            4 => Z_OFFSET.to_bits(),
            5 => Z_SCALE.to_bits(),
            // QUNIFORM_TMU_CONFIG_P0/P1: the compiler's packed word with the
            // texture (P0) or sampler (P1) unit in bits 24..31
            // (v3d_tex.c:303-306), where the driver writes the texture or
            // sampler state address (v3d_uniforms.c:129-160). The interpreter
            // takes the unit, so the harness passes the value unrelocated.
            // Ours name the sampler's binding in bits 24..31 (v3d-backend.md,
            // "Textures: the P0/P1 uniform words"); the harness binds texture
            // k to binding k, so the word is passed as it is, like Mesa's.
            40 | 41 if data >> 24 < TEXTURE_UNITS => data,
            // Our QUNIFORM_FB_WPOS_Y_SCALE / _OFFSET (select.rs), data 0 as
            // the driver requires; Mesa's path has FB_WPOS_Y_TRANSFORM instead.
            c if ours && c == QUNIFORM_FB_WPOS_Y_SCALE && data == 0 => WPOS_SCALE.to_bits(),
            c if ours && c == QUNIFORM_FB_WPOS_Y_OFFSET && data == 0 => WPOS_OFFSET.to_bits(),
            c if ours && c == QUNIFORM_FB_PNTC_Y_SCALE && data == 0 => PNTC_SCALE.to_bits(),
            c if ours && c == QUNIFORM_FB_PNTC_Y_OFFSET && data == 0 => PNTC_OFFSET.to_bits(),
            40 | 41 => return Err(Skip::NotTried(format!("{stage}: TMU config for unit {}", data >> 24))),
            // QUNIFORM_TEXTURE_WIDTH/HEIGHT of unit `data` (v3d_uniforms.c:
            // 58-68, level 0): the unit's texture's (TEXTURE_SIZE, or
            // TEXTURE_MIP_SIZE when pair_textures gave it a chain).
            44 | 45 if data < TEXTURE_UNITS => texs
                .get(data as usize)
                .and_then(|t| t.levels.first())
                .map_or(TEXTURE_SIZE, |l| if contents == 44 { l.width } else { l.height }),
            // QUNIFORM_TEXTURE_DEPTH / _ARRAY_SIZE of unit `data`
            // (v3d_uniforms.c get_texture_size: depth0, or array_size): the
            // unit's level-0 image count, a 3D texture's slices or a 2D
            // array's layers (TEXTURE_LAYERS), 1 for a 2D texture.
            46 | 47 if data < TEXTURE_UNITS => {
                texs.get(data as usize).and_then(|t| t.levels.first()).map_or(1, |l| l.faces.len() as u32)
            }
            // QUNIFORM_SPILL_OFFSET / _SIZE_PER_THREAD (v3d_compiler.h;
            // vir_register_allocate.c:426-455: spill_base = TIDX * size +
            // EIDX * 4 + offset): the harness's scratch buffer, which the
            // interpreter keeps as memory the program writes (sim.rs, the
            // TMU general writes).
            65 if !ours => SPILL_BASE,
            66 if !ours => SPILL_SIZE_PER_THREAD,
            // v3d_compiler.h: 46..49 texture depth, array size, levels,
            // samples; 50 a UBO address.
            c => return Err(Skip::Unmodelled(format!("uniform contents {c} (texture/UBO/spill)"))),
        });
    }
    Ok(out)
}

/// Where a fixture path's source is: under tools/shaders, or, for a path
/// that starts with `tools/` (the pin fixture's, tools/v3d/pin-shaders),
/// under the repository root.
fn source_path(path: &str) -> String {
    if path.starts_with("tools/") {
        format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))
    } else {
        format!("{}/tools/shaders/{path}", env!("CARGO_MANIFEST_DIR"))
    }
}

fn compile<'a>(a: &Arena<'a>, stage: sema::Stage, path: &str) -> Result<lower::Lowered<'a>, Skip> {
    let full = source_path(path);
    let text = std::fs::read_to_string(&full).map_err(|e| Skip::NotTried(format!("read {path}: {e}")))?;
    let src = a.alloc_str(&text).map_err(|_| Skip::NotTried("arena".into()))?;
    lower::compile_to_ir(a, stage, src).map_err(|e| Skip::NotTried(format!("front end: {}", e.msg)))
}

// ---------------------------------------------------------------------------
// Comparison.
// ---------------------------------------------------------------------------

enum Verdict {
    Agree,
    Disagree(String),
    Unmodelled(String),
    NotTried(String),
}

thread_local! {
    /// Values compared by the current run (a pair that "agrees" having
    /// compared nothing would be a vacuous pass).
    static COMPARED: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

fn compared() {
    COMPARED.with(|c| c.set(c.get() + 1));
}

fn close_f32(want: u32, got: u32, approx: bool) -> bool {
    if want == got {
        return true;
    }
    if !approx {
        return false;
    }
    let (w, g) = (f32::from_bits(want), f32::from_bits(got));
    (w - g).abs() <= 1e-5 * w.abs().max(1.0)
}

fn close_f16(want: u16, got: u16, approx: bool) -> bool {
    want == got || (approx && (want as i32 - got as i32).abs() <= 1 && (want ^ got) & 0x8000 == 0)
}

fn close_int(want: u32, got: u32, approx: bool) -> bool {
    want == got || (approx && (want as i32).wrapping_sub(got as i32).abs() <= 1)
}

fn f(x: f32) -> u32 {
    x.to_bits()
}

/// `V3D_SIM_PAIR=<substring>`: run only the pairs whose name holds it, and
/// print what the run is built from.
fn debug() -> bool {
    std::env::var("V3D_SIM_PAIR").is_ok()
}

/// One pair's verdict, and whether it came from the positive-input retry.
/// A NaN stops the interpreter (its hardware treatment is unknown); when the
/// first draw produced one (a `log` or `rsqrt` of a negative operand), the
/// pair runs once more with positive inputs only, and the report counts it.
fn run_pair(p: &Pair, seed: u64) -> (Verdict, bool) {
    run_pair_draw(p, seed, false)
}

/// [`run_pair`], with special values among the attributes when `zeros`.
fn run_pair_draw(p: &Pair, seed: u64, zeros: bool) -> (Verdict, bool) {
    let first = run_pair_inner(p, seed, false, zeros);
    let nan = matches!(&first, Err(Skip::Unmodelled(w)) if w.contains("NaN"))
        || matches!(&first, Err(Skip::NotTried(w)) if w.contains("negative float converted"));
    let (r, retried) = if nan { (run_pair_inner(p, seed, true, zeros), true) } else { (first, false) };
    let v = match r {
        Ok(None) => Verdict::Agree,
        Ok(Some(d)) => Verdict::Disagree(d),
        Err(Skip::Unmodelled(w)) => Verdict::Unmodelled(w),
        Err(Skip::NotTried(w)) => Verdict::NotTried(w),
    };
    (v, retried)
}

/// Locations a VARYING declaration covers. The IR splits a matrix varying
/// into one declaration per column (`m`, `m[1]`, each still typed as the
/// matrix, as tests/backend_differential.rs notes), so a declaration with a
/// split sibling covers one; an unsplit matrix covers one per column.
fn varying_locations(d: &IoDecl, decls: &[IoDecl]) -> u8 {
    let base = d.name.split('[').next().unwrap_or(d.name);
    let split = decls.iter().filter(|o| o.kind == d.kind && o.name.split('[').next() == Some(base)).count() > 1;
    if split {
        1
    } else {
        locations(d.gl_type)
    }
}

/// Locations an attribute declaration covers (one per column).
fn locations(gl_type: u16) -> u8 {
    match gl_type {
        0x8b5a => 2,
        0x8b5b => 3,
        0x8b5c => 4,
        _ => 1,
    }
}

/// What one run of a program produced, for the comparison of two programs
/// (ours and Mesa's) on the same inputs.
#[derive(Default, Clone, Debug)]
struct Record {
    /// The colour TLB words (two f16 pairs for RT0).
    colour: Vec<[u32; LANES]>,
    discarded: [bool; LANES],
    /// VS rows 0..3 (scaled x, y, Zs, 1/Wc) and CS rows 0..5 (clip xyzw,
    /// scaled x, y): the layout both compilers share. The varying rows are
    /// not compared across compilers: their order is each compiler's FS
    /// input order, which Mesa's link step repacks.
    vs_rows: Vec<Option<[u32; LANES]>>,
    cs_rows: Vec<Option<[u32; LANES]>>,
    /// An SFU op ran (its precision is the hardware's).
    approx: bool,
    /// TMU look-ups the interpreter performed, all stages.
    tmu_lookups: usize,
    /// LDTMUs executed, and those that took a word requested with no thread
    /// switch since (sim::Outcome::ldtmus_without_switch), all stages.
    ldtmus: usize,
    ldtmus_without_switch: usize,
    /// The cube faces (bit n: texref::Face::ALL[n]) and the levels (bit k)
    /// the interpreter's look-ups read, all stages.
    cube_faces: u8,
    levels: u32,
    /// Instructions the interpreter ran, all stages (sim::Outcome::
    /// instructions): what shows a counted loop's early exit, which no value
    /// can (the unroller guards every pass after a break).
    instructions: usize,
    /// Of those, the fragment shader's.
    fs_instructions: usize,
}

thread_local! {
    static RECORD: core::cell::RefCell<Record> = core::cell::RefCell::new(Record::default());
}

/// What the negative control made of one mutant.
#[derive(Debug, PartialEq, Eq)]
enum Control {
    /// It disagreed on a draw on which the unmutated program agrees.
    Caught,
    /// It agreed on every draw on which it could be compared.
    Survived,
    /// No draw compared it: the unmutated program or the mutant stopped on
    /// each. Neither caught nor survived.
    Unmeasured,
}

/// Draws the control may use per mutant: the pair's own draw first, then
/// others, every second one with special values among the attributes.
const CONTROL_DRAWS: u64 = 16;

/// The negative control for mutant `q` of pair `p`: caught only by a real
/// disagreement, on a draw on which `p` itself agrees. A mutant that stops
/// the run (unmodelled) is not caught by that.
fn control(p: &Pair, q: &Pair, name: &str) -> Control {
    let mut measured = false;
    for k in 0..CONTROL_DRAWS {
        let (seed, zeros) = (seed_of(name).wrapping_add(k.wrapping_mul(0x9e37_79b9_7f4a_7c15)), k % 2 == 1);
        if !matches!(run_pair_draw(p, seed, zeros).0, Verdict::Agree) {
            continue;
        }
        match run_pair_draw(q, seed, zeros).0 {
            Verdict::Disagree(_) => return Control::Caught,
            // The mutant moved an output past the tolerance where the IR's
            // value is one sin/cos's undefined precision leaves open. On
            // this draw the unmutated program agreed, so the mutant is told
            // apart from it: a catch. (Counted as neither, the four OIT
            // qt_rand pairs' first mutants "survived", 2026-09-26.)
            Verdict::Unmodelled(w) if w == TRIG_UNDETERMINED => return Control::Caught,
            Verdict::Agree => measured = true,
            Verdict::Unmodelled(_) | Verdict::NotTried(_) => {}
        }
    }
    if measured {
        Control::Survived
    } else {
        Control::Unmeasured
    }
}

/// The negative control for one stage of pair `p`: the first mutant
/// ([`mutate`]) that some draw compares, and what the control made of it.
/// `None` when the stage has nothing to mutate. A mutant no draw compares
/// (it stops the run, e.g. with a NaN operand, on every draw) is listed in
/// the third field and the next one is tried; if none is compared the
/// result is [`Control::Unmeasured`].
fn control_stage(p: &Pair, stage: &str, name: &str) -> Option<(String, Control, Vec<String>)> {
    let code = if stage == "fs" { &p.fs.code } else { &p.vs.code };
    let mut skipped = Vec::new();
    for nth in 0.. {
        let Some((m, what)) = mutate(code, nth) else {
            return if nth == 0 {
                None
            } else {
                Some((skipped.pop().unwrap_or_default(), Control::Unmeasured, skipped))
            };
        };
        let mut q = p.clone();
        if stage == "fs" {
            q.fs.code = m;
        } else {
            q.vs.code = m;
        }
        let what = format!("{name} {stage} {what}");
        match control(p, &q, name) {
            Control::Unmeasured => skipped.push(what),
            c => return Some((what, c, skipped)),
        }
    }
    unreachable!("the range is unbounded")
}

/// A pair's seed, from its name (FNV-1a), so a pair's inputs do not move
/// when the fixture gains or loses another pair: an index-based seed moved
/// every later pair's inputs (and the pins) when utri was added.
fn seed_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Whose program `p` is, for the messages: the same run compares Mesa's and
/// ours with the IR, and a verdict must say which program it is about.
fn who(p: &Pair) -> &'static str {
    if p.ours {
        "our code"
    } else {
        "Mesa's code"
    }
}

fn run_pair_inner(p: &Pair, seed: u64, positive: bool, zeros: bool) -> Result<Option<String>, Skip> {
    RECORD.with(|r| *r.borrow_mut() = Record::default());
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let fsl = compile(&a, sema::Stage::Fragment, &p.fs_path)?;
    let vsl = compile(&a, sema::Stage::Vertex, &p.vs_path)?;
    let (fsm, vsm) = (&fsl.module, &vsl.module);
    if debug() {
        println!(
            "FS IR inputs: {:?}",
            fsm.inputs.iter().map(|d| (d.name, d.kind, d.location, d.gl_type)).collect::<Vec<_>>()
        );
        println!(
            "VS IR outputs: {:?}",
            vsm.outputs.iter().map(|d| (d.name, d.kind, d.location, d.gl_type)).collect::<Vec<_>>()
        );
        println!("Mesa FS input slots: {:?}; io {:?}", p.fs.inputs, p.io);
        for (st, m) in [("frag", fsm), ("vert", vsm)] {
            println!(
                "IR {st} uniforms: {:?}",
                m.uniforms.iter().map(|d| (d.name, d.dword_off, d.dwords, d.gl_type, d.array_len)).collect::<Vec<_>>()
            );
        }
        println!("Mesa uniforms: {:?}", p.uniforms);
        for (st, code) in [("fs", &p.fs.code), ("vs", &p.vs.code)] {
            println!("--- {} {st}", if p.ours { "ours" } else { "Mesa" });
            for (i, w) in code.iter().enumerate() {
                let t = if p.v71 {
                    yakogl::shaderc::online::v3d::codec71::decode71(*w).map(|i| {
                        let mut s = String::new();
                        yakogl::shaderc::online::v3d::listing71::write_instr71(&mut s, &i).unwrap();
                        s
                    })
                } else {
                    yakogl::shaderc::online::v3d::decode::decode(*w).map(|i| {
                        let mut s = String::new();
                        yakogl::shaderc::online::v3d::listing::write_instr(&mut s, &i).unwrap();
                        s
                    })
                };
                println!("{i:4} {t:?}");
            }
        }
    }
    let mut rng = Rng(seed, positive, zeros);
    let u = build_uniforms(p, fsm, vsm, &mut rng)?;
    let texs = pair_textures(p, fsm, vsm)?;
    let sim_err = |stage: &'static str| move |e: String| Skip::Unmodelled(format!("{stage}: {e}"));

    // ---------------- the IR, VS first: its outputs are the FS's varyings ----------------
    let mut attr_vals: BTreeMap<(String, u32, usize), [u32; 4]> = BTreeMap::new();
    let mut vs_io: Vec<Vec<(IoSlot, [u32; 4])>> = vec![Vec::new(); LANES];
    for d in vsm.inputs.iter().filter(|d| d.kind == IoKind::Attribute) {
        let scale = attribute_scale(p, d.name);
        for k in 0..locations(d.gl_type) {
            for (l, io) in vs_io.iter_mut().enumerate() {
                let v: [u32; 4] = core::array::from_fn(|c| f(rng.attr(c) * scale));
                attr_vals.insert((d.name.to_string(), k as u32, l), v);
                io.push((IoSlot::Attrib(d.location + k), v));
            }
        }
    }
    let vids = vertex_ids(p)?;
    for (l, io) in vs_io.iter_mut().enumerate() {
        io.push((IoSlot::VertexId, [vids[l]; 4]));
        io.push((IoSlot::InstanceId, [INSTANCE_ID; 4]));
    }
    let vs_tex = eval_textures(p, &p.vs, "vert", vsm, &texs)?;
    let vs_eval: Vec<eval::Outcome> = vs_io
        .iter()
        .map(|io| eval::run_with_textures(vsm, &eval::Inputs { io, uniforms: &u.vs_block }, &vs_tex))
        .collect::<Result<_, _>>()
        .map_err(|e| Skip::NotTried(format!("evaluator (VS): {e}")))?;

    // ---------------- Mesa's VS and CS on the interpreter ----------------
    let mut mesa_vs_rows: Vec<Option<[u32; LANES]>> = Vec::new();
    // Whether the VS keeps a gl_PointSize row: ours say so in their record;
    // Mesa's fixture programs were compiled for triangles (no
    // per_vertex_point_size), which never keep it.
    let psiz_row = |st: &Stage| -> Result<bool, Skip> {
        match st.meta.get("writes_psiz").map(String::as_str) {
            Some("True") => Ok(true),
            Some("False") => Ok(false),
            None if !p.ours => Ok(false),
            other => Err(Skip::NotTried(format!("our program's writes_psiz is {other:?}"))),
        }
    };
    let vs_psiz = psiz_row(&p.vs)?;
    for (stname, st) in [("VS", &p.vs), ("CS", &p.cs)] {
        let is_cs = stname == "CS";
        // VPM input rows: the system values first (instance id, then vertex
        // id; ntq_setup_vs_inputs), then each record's vattr_sizes
        // components, in record order (ntq_emit_load_input).
        let mut rows: Vec<[u32; LANES]> = Vec::new();
        if st.meta.get("uses_iid").map(String::as_str) == Some("True") {
            rows.push([INSTANCE_ID; LANES]);
        }
        let uses_vid = st.meta.get("uses_vid").map(String::as_str) == Some("True");
        if uses_vid {
            rows.push(vertex_ids(p)?);
        }
        // GFXH-1602: a coordinate shader that reads a builtin and none of
        // attribute 0 still has one row of attribute 0 loaded (the driver's
        // v3d_job.c attribute records; Mesa nir_to_vir.c:2907-2915 skips
        // it). Filled with a value no program should read.
        let reads_builtin = uses_vid || st.meta.get("uses_iid").map(String::as_str) == Some("True");
        if is_cs && reads_builtin && st.vattr.first() == Some(&0) {
            rows.push([f32::to_bits(-7777.0); LANES]);
        }
        for (rec, &size) in st.vattr.iter().enumerate() {
            if size == 0 {
                continue;
            }
            let found = p.attrs.iter().find_map(|(name, _, recs)| {
                recs.iter().position(|r| *r == Some(rec as u32)).map(|k| (name.clone(), k as u32))
            });
            let Some((name, k)) = found else {
                if p.ours {
                    // Our `attributes` lists (location, record) for a
                    // declaration's FIRST location only; a matrix's later
                    // columns have records (vattr_sizes) and no location.
                    return Err(Skip::NotTried(format!(
                        "{stname}: our VPM record {rec} is listed for no attribute location (a matrix column)"
                    )));
                }
                return Err(Skip::NotTried(format!("{stname}: VPM record {rec} has no attribute")));
            };
            for comp in 0..size as usize {
                let mut row = [0u32; LANES];
                for (l, r) in row.iter_mut().enumerate() {
                    let Some(v) = attr_vals.get(&(name.clone(), k, l)) else {
                        return Err(Skip::NotTried(format!("{stname}: attribute {name} is not an IR input")));
                    };
                    *r = v[comp];
                }
                rows.push(row);
            }
        }
        let s = stream(st, "vert", &u, p.ours, &texs)?;
        let got =
            sim::run_gen(p.gen(), &st.code, &s, &Inputs::Vertex(VsInputs { vpm: rows }), &env(&u, "vert", st, &texs))
                .map_err(sim_err(stname))?;
        let approx = !got.approximate.is_empty();
        let row = |r: usize| got.vpm_out.get(r).copied().flatten();
        RECORD.with(|rec| {
            let mut rec = rec.borrow_mut();
            rec.approx |= approx;
            rec.tmu_lookups += got.tmu_lookups;
            rec.cube_faces |= got.cube_faces;
            rec.levels |= got.levels;
            rec.ldtmus += got.ldtmus;
            rec.ldtmus_without_switch += got.ldtmus_without_switch;
            rec.instructions += got.instructions;
            let rows: Vec<_> = (0..if is_cs { 6 } else { 4 }).map(row).collect();
            if is_cs {
                rec.cs_rows = rows;
            } else {
                rec.vs_rows = rows;
            }
        });
        for (l, o) in vs_eval.iter().enumerate() {
            let Some(pos) = o.output(IoSlot::Position) else {
                return Err(Skip::NotTried("the VS writes no gl_Position".into()));
            };
            let pf = pos.map(f32::from_bits);
            let rcp = 1.0 / pf[3];
            // The scaled coordinates' rounding: ffloor on 4.2, fround_even
            // on 7.1 (v3d_nir_lower_io.c:529-543, the 4.2 double-rounding
            // quirk).
            let fixed = |x: f32| if p.v71 { x.round_ties_even() } else { x.floor() };
            let scaled = |c: usize, s: f32| fixed((pf[c] * s) * rcp);
            let (sx, sy) = (scaled(0, X_SCALE), scaled(1, Y_SCALE));
            if !(-2.0e9..2.0e9).contains(&sx) || !(-2.0e9..2.0e9).contains(&sy) {
                return Err(Skip::NotTried("scaled position out of the i32 range".into()));
            }
            let mut want: Vec<(usize, u32, &str)> = Vec::new();
            let base = if is_cs {
                for (c, v) in pos.iter().enumerate() {
                    want.push((c, *v, "clip position"));
                }
                4
            } else {
                0
            };
            want.push((base, sx as i32 as u32, "scaled x"));
            want.push((base + 1, sy as i32 as u32, "scaled y"));
            if !is_cs {
                want.push((2, f((pf[2] * Z_SCALE) * rcp + Z_OFFSET), "Zs"));
                want.push((3, f(rcp), "1/Wc"));
            }
            // The point size after the fixed-function rows (Mesa's
            // per_vertex_point_size layout, v3d_nir_lower_io.c:410-431).
            if psiz_row(st)? {
                let Some(ps) = o.output(IoSlot::PointSize) else {
                    return Ok(Some(format!("{stname}: a point-size row, and the IR writes no gl_PointSize")));
                };
                want.push((if is_cs { 6 } else { 4 }, ps[0], "point size"));
            }
            for (r, wv, what) in want {
                let Some(g) = row(r) else {
                    return Ok(Some(format!("{stname}: VPM row {r} ({what}) never written")));
                };
                let g = g[l];
                compared();
                let ok = if what.starts_with("scaled") { close_int(wv, g, approx) } else { close_f32(wv, g, approx) };
                if wv != eval::UNSET && !ok {
                    let input = eval::Inputs { io: &vs_io[l], uniforms: &u.vs_block };
                    let exact = wv;
                    let pick = |o: &eval::Outcome| -> Option<u32> {
                        /* the same row the IR gave, from the shifted run */
                        let pos = o.output(IoSlot::Position)?.map(f32::from_bits);
                        let rcp = 1.0 / pos[3];
                        Some(match (r, what) {
                            (_, "scaled x") => fixed((pos[0] * X_SCALE) * rcp) as i32 as u32,
                            (_, "scaled y") => fixed((pos[1] * Y_SCALE) * rcp) as i32 as u32,
                            (_, "Zs") => f((pos[2] * Z_SCALE) * rcp + Z_OFFSET),
                            (_, "1/Wc") => f(rcp),
                            (c, "clip position") => pos[c].to_bits(),
                            (_, "point size") => o.output(IoSlot::PointSize)?[0],
                            _ => return None,
                        })
                    };
                    let close = |a: u32, b: u32| {
                        if what.starts_with("scaled") {
                            close_int(a, b, approx)
                        } else {
                            close_f32(a, b, approx)
                        }
                    };
                    if trig_undetermined(vsm, &input, &vs_tex, exact, &pick, &close) {
                        return Err(Skip::Unmodelled(TRIG_UNDETERMINED.into()));
                    }
                    return Ok(Some(format!(
                        "{stname} lane {l} row {r} ({what}): the IR gives {} ({wv:#010x}), {} gives {} ({g:#010x})",
                        f32::from_bits(wv),
                        who(p),
                        f32::from_bits(g)
                    )));
                }
            }
        }
        if !is_cs {
            mesa_vs_rows = got.vpm_out.clone();
        }
    }

    // ---------------- FS ----------------
    let flag = |k: &str| u32::from_str_radix(p.fs.meta.get(k).map_or("0", |s| s.trim_start_matches("0x")), 16).unwrap();
    let (flat, noper, centroid) = (flag("flat_shade_flags"), flag("noperspective_flags"), flag("centroid_flags"));
    let mut w = [0u32; LANES];
    let mut wc = [0u32; LANES];
    let mut z = [0u32; LANES];
    let mut x = [0u32; LANES];
    let mut y = [0u32; LANES];
    // W and centroid W are powers of two, different ones, so that the
    // varying construction below is exact and a W/Wc mix-up still shows.
    let pow2 = [0.5f32, 1.0, 2.0, 4.0];
    for l in 0..LANES {
        let k = rng.next() as usize % 4;
        w[l] = f(pow2[k]);
        wc[l] = f(pow2[(k + 1 + rng.next() as usize % 3) % 4]);
        z[l] = f(rng.pos() / 2.0);
        x[l] = f((rng.next() % 64) as f32 + 0.5);
        y[l] = f((rng.next() % 64) as f32 + 0.5);
    }
    // The implicit point coordinates a points draw feeds the FS (x, y in
    // (0, 1), on 1/32 steps so their smooth construction is exact), for
    // our programs that read gl_PointCoord; the IR sees y through the
    // target's transform, as our program applies it.
    let implicit_point = p.fs.meta.get("implicit_point").map(String::as_str) == Some("True");
    let mut pc = [[0u32; LANES]; 2];
    for l in 0..LANES {
        for lane in pc.iter_mut() {
            lane[l] = f((rng.next() % 32) as f32 / 32.0 + 1.0 / 64.0);
        }
    }
    // The IR's FS reads what the IR's VS wrote, lane by lane, matched by the
    // IR's own names; 0 for a varying the VS does not write.
    let mut fs_io: Vec<Vec<(IoSlot, [u32; 4])>> = vec![Vec::new(); LANES];
    for (l, io) in fs_io.iter_mut().enumerate() {
        for d in fsm.inputs.iter().filter(|d| d.kind == IoKind::Varying) {
            let vd = vsm.outputs.iter().find(|o| o.kind == IoKind::Varying && o.name == d.name);
            for k in 0..varying_locations(d, fsm.inputs) {
                let v = vd.and_then(|vd| vs_eval[l].output(IoSlot::Varying(vd.location + k))).unwrap_or([0; 4]);
                io.push((IoSlot::Varying(d.location + k), v));
            }
        }
        let fw = 1.0 / f32::from_bits(w[l]);
        // gl_FragCoord: the interpreter's FXCD / FYCD are x[l] / y[l], the
        // IR sees y through the window transform both compilers are given.
        let wy = f32::from_bits(y[l]) * WPOS_SCALE + WPOS_OFFSET;
        io.push((IoSlot::FragCoord, [x[l], f(wy), z[l], f(fw)]));
        // gl_FrontFacing: true (~0, the IR's bool) where REVF reads 0.
        io.push((IoSlot::FrontFacing, [if back_facing(l) { 0 } else { u32::MAX }; 4]));
        let py = f32::from_bits(pc[1][l]) * PNTC_SCALE + PNTC_OFFSET;
        io.push((IoSlot::PointCoord, [pc[0][l], f(py), 0, 0]));
    }
    // Mesa's FS reads what Mesa's VS wrote: FS input i is VS VPM row 4 + i,
    // one row later when the VS keeps its point size
    // (v3d_nir_setup_vpm_layout_vs: the varyings follow the FS's input
    // order). Mesa's link step repacks varyings (the FS input slots are not
    // SPIR-V locations: matvary's v_m[0].x and v_m[1].y become VAR0.x and
    // VAR0.y), so the two programs are joined through Mesa's own contract,
    // never through a name. LDVARY's parts are chosen so that what the FS
    // computes from them (emit_smooth/noperspective/flat_varying) is exactly
    // the VS's value: C = v/2 and vary = (v/2)/W, W a power of two; flat: C
    // = v; noperspective: vary = C = v/2.
    let mut varyings = Vec::new();
    // Our gl_PointCoord program reads the two implicit point varyings first,
    // smooth (Mesa's emit_fragment_varying with no variable): vary = (v/2)/W,
    // C = v/2, which gives v back exactly for W a power of two.
    if implicit_point {
        for lane in pc {
            let mut v = Varying { vary: [0; LANES], c: [0; LANES] };
            for l in 0..LANES {
                let half = f32::from_bits(lane[l]) * 0.5;
                let (pv, cv) = (half / f32::from_bits(w[l]), half);
                assert_eq!((pv * f32::from_bits(w[l]) + cv).to_bits(), lane[l], "the point coordinate is not exact");
                v.vary[l] = f(pv);
                v.c[l] = f(cv);
            }
            varyings.push(v);
        }
    }
    for i in 0..p.fs.inputs.len() {
        // The flag words hold 32 inputs each, and the fixture and our JSON
        // carry the first word only: an input past it has no known
        // interpolation, so the draw is not judged (a shift by i >= 32
        // overflowed here once the chain compiled a 60-input shader).
        if i >= 32 {
            return Err(Skip::NotTried(format!("FS input {i}: past the 32 the flag words describe")));
        }
        let r = 4 + usize::from(vs_psiz) + i;
        let Some(Some(row)) = mesa_vs_rows.get(r) else {
            return Ok(Some(format!("VS: VPM row {r} (FS input {i}) never written")));
        };
        let mut v = Varying { vary: [0; LANES], c: [0; LANES] };
        if flat & (1 << i) != 0 {
            // Flat: C is the provoking vertex's word as it is, and the
            // ldvary result is noise the program must not read
            // (emit_flat_varying). The word is often an int or a uint (Qt
            // Quick 3D's `flat out uint instanceIndex`), so it is passed as
            // bits, never judged or rebuilt as a float.
            for vary in v.vary.iter_mut() {
                *vary = f(rng.float());
            }
            v.c = *row;
            varyings.push(v);
            continue;
        }
        for l in 0..LANES {
            let value = row[l];
            let vf = f32::from_bits(value);
            if !vf.is_finite() || (vf != 0.0 && vf.abs() < 1e-30) {
                return Err(Skip::NotTried(format!("the VS ({}) writes {vf} to FS input {i}", who(p))));
            }
            let half = vf * 0.5;
            let ww = f32::from_bits(if centroid & (1 << i) != 0 { wc[l] } else { w[l] });
            let (pv, cv) = if flat & (1 << i) != 0 {
                (rng.float(), vf)
            } else if noper & (1 << i) != 0 {
                (half, half)
            } else {
                (half / ww, half)
            };
            let back = if flat & (1 << i) != 0 {
                cv
            } else if noper & (1 << i) != 0 {
                pv + cv
            } else {
                pv * ww + cv
            };
            assert_eq!(back.to_bits(), value, "the varying construction is not exact for {vf}");
            v.vary[l] = f(pv);
            v.c[l] = f(cv);
        }
        varyings.push(v);
    }
    let fs_stream = stream(&p.fs, "frag", &u, p.ours, &texs)?;
    if debug() {
        println!("FS uniform stream: {:?}", fs_stream.iter().map(|x| f32::from_bits(*x)).collect::<Vec<_>>());
    }
    // The interpreter runs first so that a program the evaluator cannot
    // run still says how far the interpreter got (a texture program, while
    // eval.rs has no textures): that is not a validation, and it stays
    // "not tried", but it names the next refusal.
    let fs_inputs = FsInputs { w, w_centroid: wc, z, x, y, back_facing: core::array::from_fn(back_facing), varyings };
    let got = sim::run_gen(
        p.gen(),
        &p.fs.code,
        &fs_stream,
        &Inputs::Fragment(Box::new(fs_inputs)),
        &env(&u, "frag", &p.fs, &texs),
    );
    let fs_tex = eval_textures(p, &p.fs, "frag", fsm, &texs)?;
    let mut fs_want = Vec::new();
    for io in &fs_io {
        let o = eval::run_with_textures(fsm, &eval::Inputs { io, uniforms: &u.fs_block }, &fs_tex).map_err(|e| {
            let sim = match &got {
                Ok(_) => "ran to the end".to_string(),
                Err(e) => format!("stopped: {e}"),
            };
            Skip::NotTried(format!("evaluator (FS): {e} (the interpreter {sim})"))
        })?;
        fs_want.push(o);
    }
    if debug() {
        let c: Vec<_> = fs_want.iter().map(|o| o.output_f32(IoSlot::FragColor(0))).collect();
        println!("FS IR colour per lane: {c:?}");
    }
    let got = got.map_err(sim_err("FS"))?;
    let approx = !got.approximate.is_empty();
    // The TLB writes: a depth write (its specifier's type is 2 << 6,
    // nir_to_vir.c TLB_TYPE_DEPTH) is skipped; the colour writes are f16
    // pairs for RT0 under the default specifier 0xff.
    // A depth write whose specifier says "invariant" (TLB_V42_DEPTH_TYPE_
    // INVARIANT, bit 3 clear: the Z from FEP) carries a value the hardware
    // ignores, so it may be undefined; every other lane written must be
    // defined.
    // Colour words per render target: Mesa's config byte (vir_emit_tlb_color_
    // write, nir_to_vir.c:1953-1984) names the RT reversed ("7 = RT 0") in
    // bits 3..5, and a config holds until the next one; 0xff, the default,
    // is RT 0's f16 vec4. Any other type or size is unmodelled by name.
    let mut colour_rt: [Vec<[u32; LANES]>; 4] = Default::default();
    let mut spec = 0xffu32;
    for t in &got.tlb {
        if let Some(c) = t.config {
            spec = c & 0xff;
        }
        // An undefined lane matters only where the pixel is kept: a
        // discarded lane (multisample flags 0 at the end) shows nothing.
        let undefined = t.value.iter().zip(got.msf.iter()).any(|(v, m)| v.is_none() && *m != 0);
        if spec >> 6 == 2 {
            if undefined && spec & (1 << 3) != 0 {
                return Ok(Some(format!("FS: a per-pixel depth write of an undefined value (specifier {spec:#x})")));
            }
            spec = 0xff;
            continue;
        }
        let rt = 7 - ((spec >> 3) & 7) as usize;
        if spec >> 6 != 3 || spec & 0b111 != 0b111 || rt >= colour_rt.len() {
            return Err(Skip::Unmodelled(format!("FS: TLB specifier {spec:#x}")));
        }
        if undefined {
            return Ok(Some("FS: a colour TLB write of an undefined value".to_string()));
        }
        colour_rt[rt].push(t.value.map(|v| v.unwrap_or(0)));
    }
    // What the ours-vs-Mesa comparison reads: RT 0, the only one Mesa's
    // fixture programs write (they were compiled for one colour buffer).
    let colour: Vec<[u32; LANES]> = colour_rt[0].clone();
    RECORD.with(|rec| {
        let mut rec = rec.borrow_mut();
        rec.approx |= approx;
        rec.tmu_lookups += got.tmu_lookups;
        rec.cube_faces |= got.cube_faces;
        rec.levels |= got.levels;
        rec.ldtmus += got.ldtmus;
        rec.ldtmus_without_switch += got.ldtmus_without_switch;
        rec.instructions += got.instructions;
        rec.fs_instructions += got.instructions;
        rec.colour = colour.clone();
        rec.discarded = got.msf.map(|m| m == 0);
    });
    for (l, want) in fs_want.iter().enumerate() {
        let discarded = got.msf[l] == 0;
        if discarded != want.discarded {
            return Ok(Some(format!("FS lane {l}: discard {discarded}, the IR says {}", want.discarded)));
        }
        if discarded {
            continue;
        }
        for (rt, words) in colour_rt.iter().enumerate() {
            let Some(wc) = want.output(IoSlot::FragColor(rt as u8)) else {
                if !words.is_empty() {
                    return Ok(Some(format!("FS: RT {rt} written, and the IR writes no colour there")));
                }
                continue;
            };
            // Mesa's fixture programs were compiled for one colour buffer
            // (its fs_key cbufs), so an RT past 0 they leave unwritten is
            // that key, not a defect; ours must write every RT the IR does.
            if words.is_empty() && rt > 0 && !p.ours {
                continue;
            }
            if words.len() != 2 {
                return Ok(Some(format!("FS: RT {rt}: {} colour TLB writes, want 2", words.len())));
            }
            for (k, wv) in wc.iter().enumerate() {
                let word = words[k / 2][l];
                let g = if k % 2 == 0 { word as u16 } else { (word >> 16) as u16 };
                let wf = f32::from_bits(*wv);
                if !wf.is_finite() || *wv == eval::UNSET {
                    continue;
                }
                let wh = sim::f32_to_half(wf);
                compared();
                if !close_f16(wh, g, approx) {
                    let input = eval::Inputs { io: &fs_io[l], uniforms: &u.fs_block };
                    let pick = |o: &eval::Outcome| o.output(IoSlot::FragColor(rt as u8)).map(|c| c[k]);
                    let close = |a: u32, b: u32| {
                        close_f16(sim::f32_to_half(f32::from_bits(a)), sim::f32_to_half(f32::from_bits(b)), approx)
                    };
                    if trig_undetermined(fsm, &input, &fs_tex, *wv, &pick, &close) {
                        return Err(Skip::Unmodelled(TRIG_UNDETERMINED.into()));
                    }
                    return Ok(Some(format!(
                        "FS lane {l} RT {rt} colour[{k}]: the IR says {wf} (f16 {wh:#06x}), {} gives {} ({g:#06x})",
                        who(p),
                        sim::half_to_f32(g)
                    )));
                }
            }
        }
    }
    Ok(None)
}

/// A copy of `code` with one instruction changed so that it computes
/// something else on (nearly) any input: the first FADD made FSUB, or else
/// the first FMUL made to read its first operand's low half as an f16 (an
/// ABS would not do: most operands here are positive, and the first draft
/// of this control survived 27 times for exactly that reason). `None` when
/// the program has neither.
fn mutate(code: &[u64], nth: usize) -> Option<(Vec<u64>, String)> {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::encode::encode;
    use yakogl::shaderc::online::v3d::isa::{small_imm_value, AddOp, Instr, MulOp, Mux, Unpack};
    let mut seen = 0;
    for (i, &w) in code.iter().enumerate() {
        let Ok(Instr::Alu(mut a)) = decode(w) else { continue };
        // x + 0 made x - 0 computes the same value (up to the sign of a zero
        // result): an equivalent mutant, which no draw can catch. The
        // encoder orders FADD's operands, so the 0 is the SECOND operand of
        // the word even where the scheduler's listing shows it first
        // (es100/intlit's expanded loop computes 0.0 + 0.25, 2026-09-24).
        let adds_zero = a.add.b.mux == Mux::B && a.sig.small_imm_b && small_imm_value(a.raddr_b) == Some(0);
        let what = if a.add.op == AddOp::Fadd && !adds_zero {
            a.add.op = AddOp::Fsub;
            "fadd -> fsub"
        } else if a.mul.op == MulOp::Fmul && a.mul.a.unpack == Unpack::None {
            a.mul.a.unpack = Unpack::L;
            "fmul a -> a.l"
        } else {
            continue;
        };
        if let Ok(m) = encode(&Instr::Alu(a)) {
            seen += 1;
            if seen <= nth {
                continue;
            }
            let mut out = code.to_vec();
            out[i] = m;
            return Some((out, format!("instruction {i}: {what}")));
        }
    }
    None
}

/// Texture programs whose texture results no compared output can show,
/// with the reason, checked against the source: their piece controls are
/// their own outcome, never "caught" and never "survived".
/// Piece mutants that are the same program as the original, so no input
/// can tell them apart (an equivalent mutant is not a gap in the
/// instrument): (fragment source, piece, why). Their own outcome, never
/// "caught"; every entry must match a mutant, or the test fails.
const TMU_EQUIVALENT: &[(&str, &str, &str)] = &[
    (
        "es300/idxtex.frag",
        "TMUT <-> TMUS sources",
        "texture(ftex, vec2(0.75, 0.75)): s == t, so trading their sources \
         changes nothing",
    ),
    (
        "es300/vol.frag",
        "LDTMU destinations",
        "texture(vol, p).r and textureLod(vol, p, 0.0).r read the same texel of the harness volume, which \
         has one level (an implicit level of detail reads level 0 there), and Mesa's first two LDTMUs are \
         theirs, so trading their destinations changes nothing (ours order the texelFetch first and are \
         caught; measured 2026-11-07)",
    ),
];

/// Texture pieces of OUR code no control draw can compare: (pair, piece,
/// why), each established by printing every control draw's verdict. Their
/// own outcome, neither caught nor survived. Keyed by the pair ("vs + fs"):
/// a vertex-shader look-up's mutant depends on the vertex shader. Step (l)
/// (alloc.rs, the hoist-aware register choice, 2026-09-29): es100/cubelod's
/// TMUT <-> TMUS mutant left the list (now caught: the S value is written
/// before TMUT), and the two vtex_struct_sampler pairs came in; they left
/// again on 2026-11-27 (chain.rs `PAIRING`: the bias's uniform load goes to
/// r5 and no longer shares the TMUT write's register, so the traded TMUT
/// reads the bias and both mutants are caught).
const TMU_UNMEASURED: &[(&str, &str, &str)] = &[
    (
        "es300/cubelodf.vert + es300/cubelodf.frag",
        "TMUT <-> TMUS sources",
        "the traded cube direction lies within 1e-3 of a face edge on every one of the 16 control draws, \
         which the interpreter refuses (measured 2026-10-25)",
    ),
    (
        "es100/cubebias.vert + es100/cubebias.frag",
        "TMUT <-> TMUS sources",
        "our list scheduler's order (order.rs) writes TMUT before the S value's last write, so the traded \
         TMUT reads the unscaled x: every draw's direction lies within 1e-3 of a face edge, which the \
         interpreter refuses (measured 2026-09-26)",
    ),
    (
        "es300/cube.vert + es300/texfetch.frag",
        "TMUT <-> TMUB sources",
        "the level's uniform (lvl) is loaded after the TMUT write (a uniform lands at its first read, \
         select.rs Sel::val), so the traded TMUT reads a register nothing wrote yet: every one of the 16 \
         control draws stops with \"an undefined lane reaches a TMU write\" (measured 2026-11-07)",
    ),
    (
        "es300/cube.vert + es300/texoffset.frag",
        "TMUT <-> TMUS sources",
        "as texfetch's TMUB: the S coordinate's uniform (uv.x) is loaded after the TMUT write, so the \
         traded TMUT reads a register nothing wrote yet, \"an undefined lane reaches a TMU write\" on \
         every draw (measured 2026-11-07)",
    ),
];

/// Texture pieces of MESA's code no control draw can compare: (pair, piece,
/// why), established by printing every control draw's verdict (2026-10-25).
/// Their own outcome, neither caught nor survived.
const TMU_MESA_UNMEASURED: &[(&str, &str, &str)] = &[
    (
        "es100/cubelod.vert + es100/cubelod.frag",
        "TMUT <-> TMUB sources",
        "the vertex shader looks up a constant direction (1, 0, 0): the traded TMUT or TMUB source is a \
         register nothing wrote yet, so every one of the 16 draws stops with \"an undefined lane reaches \
         a TMU write\"",
    ),
    (
        "es100/cubelod.vert + es100/cubelod.frag",
        "TMUT <-> TMUS sources",
        "as TMUT <-> TMUB: the traded source is a register nothing wrote yet, \"an undefined lane reaches \
         a TMU write\" on every draw",
    ),
    (
        "es300/cube.vert + es300/texfetch.frag",
        "TMUT <-> TMUB sources",
        "Mesa's ldunif of the level (lvl) comes after its TMUT write, so the traded TMUT reads a register \
         nothing wrote yet: \"an undefined lane reaches a TMU write\" on every one of the 16 draws \
         (measured 2026-11-07; ours stops the same way, TMU_UNMEASURED)",
    ),
];

/// Mutants of Mesa's code that agreed on every control draw. They entered
/// the fixture when `sim_fixture.py` could pair the gl_test sources again
/// (2026-10-25); both pairs sample constant one-texel textures. Measured, not
/// diagnosed: no draw tells the `.l` read of that operand from the plain
/// one, so each is a gap in the control for that program, not proof that
/// the operand is dead. Open: find the instruction, then a draw that
/// separates it (or show it is equivalent).
const MESA_SURVIVORS: &[&str] = &[
    "es100/deriv.vert + es100/texbranch.frag fs instruction 55: fmul a -> a.l",
    "gltest/vtl_vs_const.vert + gltest/vtl_fs.frag fs instruction 13: fmul a -> a.l",
];

/// The same for OUR code: mutants that agreed on every control draw once
/// the gl_test pairs were back (2026-10-25). Measured, not diagnosed, as
/// [`MESA_SURVIVORS`]. es100/xlink's vertex shader joined on 2026-11-30
/// (plan #419 noise-fix2: its packing changed, order.rs `reorder_before`,
/// so the first mutable instruction is another one, which no draw tells
/// from the plain read).
const OUR_SURVIVORS: &[&str] = &[
    "es100/deriv.vert + es100/texbranch.frag fs instruction 49: fmul a -> a.l",
    "es100/xlink.vert + es100/xlink.frag vs instruction 6: fmul a -> a.l",
    "gl_test_es100/passthrough.vert + es100/uniidx_c.frag fs instruction 1: fmul a -> a.l",
];

const TMU_UNOBSERVABLE: &[(&str, &str)] = &[];

/// ldtmu_trade on the shape a tight schedule gives: the first LDTMU's word
/// read in the second LDTMU's own word (`fmul r4, r0, r0 ; ldtmu.r1`, as
/// femtovg filter_image's `fmul r4, r0.l, rf9 ; ldtmu.r1` since step (l)).
/// The destinations trade and that read follows the first word to r1; the
/// later `fadd r2, r0, r1` is untouched, so it reads the two words swapped.
/// Where the window reads the second destination's old value the mutant does
/// not apply, and says why. Revert check: without the redirect, the first
/// case is Err (the pre-step-(n) "a destination is read" refusal).
#[test]
fn the_ldtmu_mutant_redirects_a_read_made_before_the_second_result_lands() {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::encode::encode;
    use yakogl::shaderc::online::v3d::isa::{AddOp, Alu, Instr, MulOp, Mux};
    let ldtmu = |mut x: Alu, r: u8| {
        x.sig.ldtmu = true;
        (x.sig_addr, x.sig_magic) = (r, true);
        x
    };
    let fmul = |d: u8, a: Mux, b: Mux| {
        let mut x = Alu::nop();
        x.mul.op = MulOp::Fmul;
        (x.mul.a.mux, x.mul.b.mux, x.mul.waddr, x.mul.magic) = (a, b, d, true);
        x
    };
    let mut fadd = Alu::nop();
    fadd.add.op = AddOp::Fadd;
    (fadd.add.a.mux, fadd.add.b.mux, fadd.add.waddr, fadd.add.magic) = (Mux::R0, Mux::R1, 2, true);
    let enc = |xs: &[Alu]| xs.iter().map(|x| encode(&Instr::Alu(*x)).expect("encodes")).collect::<Vec<u64>>();
    let code = enc(&[ldtmu(Alu::nop(), 0), ldtmu(fmul(4, Mux::R0, Mux::R0), 1), fadd]);
    let want = enc(&[ldtmu(Alu::nop(), 1), ldtmu(fmul(4, Mux::R1, Mux::R1), 0), fadd]);
    let got = ldtmu_trade(&code).expect("applies: the early read is redirected");
    assert_eq!(
        got.iter().map(|w| decode(*w).ok()).collect::<Vec<_>>(),
        want.iter().map(|w| decode(*w).ok()).collect::<Vec<_>>(),
        "destinations traded, the early read follows the first word to r1"
    );
    /* the window reads r1's old value: the first word would land there first */
    let code = enc(&[ldtmu(Alu::nop(), 0), ldtmu(fmul(4, Mux::R1, Mux::R0), 1), fadd]);
    assert_eq!(ldtmu_trade(&code), Err("the second destination's old value is read before the second LDTMU"));
}

/// The LDTMU-destination mutant of `code`: its first two LDTMUs trade
/// destinations, so every read after the second one gets the other result
/// word (a compiler that put a texel's words in the wrong registers). A read
/// of the first destination between the two LDTMUs (the first word used
/// before the second lands, which a tight schedule does: Mesa's and ours
/// since step (l)) is redirected to the second destination's register, where
/// the first word now lands, so it keeps its value and the mutant stays a
/// valid program. Not applicable, with the reason: fewer than two LDTMUs,
/// one destination for both, a branch between them, a write of either
/// destination in their words or between them (it would clobber or race the
/// moved result), a read of the second destination's old value between them
/// (the first word would land there first), or a redirect the word cannot
/// encode (it needs a register-file port the word uses for another value).
fn ldtmu_trade(code: &[u64]) -> Result<Vec<u64>, &'static str> {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::encode::encode;
    use yakogl::shaderc::online::v3d::isa::{add_op_args, mul_op_args, num_src, AddOp, Alu, Instr, MulOp, Mux};
    let alu = |w: u64| match decode(w) {
        Ok(Instr::Alu(a)) => Some(a),
        _ => None,
    };
    let ld: Vec<usize> = (0..code.len()).filter(|&i| alu(code[i]).is_some_and(|a| a.sig.ldtmu)).take(2).collect();
    let [i, k] = *ld.as_slice() else { return Err("fewer than two LDTMUs") };
    let (mut first, mut second) = (alu(code[i]).ok_or("undecodable")?, alu(code[k]).ok_or("undecodable")?);
    let (da, db) = ((first.sig_addr, first.sig_magic), (second.sig_addr, second.sig_magic));
    if da == db {
        return Err("both LDTMUs write one register");
    }
    // The four operand slots: (mux, read by the operation).
    let slots = |x: &Alu| {
        [
            (x.add.a.mux, num_src(add_op_args(x.add.op)) >= 1),
            (x.add.b.mux, num_src(add_op_args(x.add.op)) >= 2),
            (x.mul.a.mux, num_src(mul_op_args(x.mul.op)) >= 1),
            (x.mul.b.mux, num_src(mul_op_args(x.mul.op)) >= 2),
        ]
    };
    let reads = |x: &Alu, m: Mux, d: (u8, bool)| match m {
        Mux::A => !d.1 && x.raddr_a == d.0,
        Mux::B => !d.1 && !x.sig.small_imm_b && x.raddr_b == d.0,
        acc => d.1 && acc as u8 == d.0,
    };
    let alu_writes = |x: &Alu, d: (u8, bool)| {
        (x.add.op != AddOp::Nop && (x.add.waddr, x.add.magic) == d)
            || (x.mul.op != MulOp::Nop && (x.mul.waddr, x.mul.magic) == d)
    };
    let mut out = code.to_vec();
    for w in i..=k {
        let mut x = if w == k { second } else { alu(code[w]).ok_or("a branch between the two LDTMUs")? };
        let sig_writes = |d: (u8, bool)| {
            (w != i && w != k && x.sig.writes_address() && (x.sig_addr, x.sig_magic) == d)
                || (d == (5, true) && (x.sig.ldvary || x.sig.ldunif))
        };
        if [da, db].iter().any(|&d| alu_writes(&x, d) || sig_writes(d)) {
            return Err("a destination is written in or between the two LDTMUs' words");
        }
        if w == i {
            continue; // its reads see the registers' old values either way
        }
        let used = slots(&x);
        if used.iter().any(|&(m, u)| u && reads(&x, m, db)) {
            return Err("the second destination's old value is read before the second LDTMU");
        }
        let redirect: Vec<usize> = (0..4).filter(|&n| used[n].1 && reads(&x, used[n].0, da)).collect();
        if redirect.is_empty() {
            continue;
        }
        let to = if db.1 {
            Mux::ALL[db.0 as usize]
        } else {
            // a register-file port no other operand of the word uses
            let free = |port: Mux| {
                (port == Mux::A || !x.sig.small_imm_b)
                    && used.iter().enumerate().all(|(n, &(m, u))| !u || m != port || redirect.contains(&n))
            };
            let port = [Mux::A, Mux::B]
                .into_iter()
                .find(|&p| free(p))
                .ok_or("the redirect needs a register-file port the word uses")?;
            if port == Mux::A {
                x.raddr_a = db.0;
            } else {
                x.raddr_b = db.0;
            }
            port
        };
        for n in redirect {
            match n {
                0 => x.add.a.mux = to,
                1 => x.add.b.mux = to,
                2 => x.mul.a.mux = to,
                _ => x.mul.b.mux = to,
            }
        }
        if w == k {
            second = x;
        } else {
            out[w] = encode(&Instr::Alu(x)).map_err(|_| "the redirect does not encode")?;
        }
    }
    core::mem::swap(&mut first.sig_addr, &mut second.sig_addr);
    core::mem::swap(&mut first.sig_magic, &mut second.sig_magic);
    out[i] = encode(&Instr::Alu(first)).map_err(|_| "the swap does not encode")?;
    out[k] = encode(&Instr::Alu(second)).map_err(|_| "the swap does not encode")?;
    Ok(out)
}

/// The pieces of a texture request (sim.rs, "Texture reads"), each as a
/// mutant of the FS of `p`: what our compiler's texture path must get right,
/// shown to be visible to the instrument on Mesa's programs before ours
/// emit any. `None` for a piece the program has no instance of.
fn tmu_mutants(p: &Pair) -> Vec<(&'static str, Result<Pair, &'static str>)> {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::encode::encode;
    use yakogl::shaderc::online::v3d::isa::{add_op_args, num_src, Instr, Mux};
    // The stage whose look-ups are mutated: the fragment shader's, or the
    // vertex shader's where only it samples (a vertex-stage look-up).
    let in_fs = p.fs.uniforms.iter().any(|(c, _)| *c == 40) || !p.vs.uniforms.iter().any(|(c, _)| *c == 40);
    let src = if in_fs { &p.fs } else { &p.vs };
    let with_stream = |contents: u32, flip: u32| {
        let k = src.uniforms.iter().position(|(c, _)| *c == contents)?;
        let mut q = p.clone();
        let st = if in_fs { &mut q.fs } else { &mut q.vs };
        st.uniforms[k].1 ^= flip;
        q.mutant = true;
        Some(q)
    };
    let alu = |w: u64| match decode(w) {
        Ok(Instr::Alu(a)) => Some(a),
        _ => None,
    };
    let code = &src.code;
    // (c) The coordinates: the first TMUT write and the write to one of
    // `to` in the same request (the S write that retires it: TMUS, TMUSLOD
    // or a cube's TMUSCM; or the cube's TMUR; or TMUB, the level of
    // detail), both a MOV on the mul ALU, trade sources. The same request:
    // after the retiring write before the TMUT and up to the one after it,
    // in either order (Mesa's scheduler writes TMUB before TMUT in
    // skybox_300). A register-file source
    // moves with its read address; not applicable where the receiving
    // instruction's other operands use that port for something else, or
    // read a small immediate.
    let trade = |to: &[u8]| {
        use yakogl::shaderc::online::v3d::isa::{Alu, MulOp};
        let mov_to = |w: u64, targets: &[u8]| {
            alu(w).filter(|a| a.mul.op == MulOp::Mov && a.mul.magic && targets.contains(&a.mul.waddr))
        };
        const RETIRE: [u8; 4] = [33, 40, 41, 42];
        let i = code.iter().position(|w| mov_to(*w, &[34]).is_some())?;
        let start = code[..i].iter().rposition(|w| mov_to(*w, &RETIRE).is_some()).map_or(0, |r| r + 1);
        let end = i + 1 + code[i + 1..].iter().position(|w| mov_to(*w, &RETIRE).is_some())?;
        let k = start + code[start..=end].iter().position(|w| mov_to(*w, to).is_some())?;
        let (t, s) = (mov_to(code[i], &[34])?, mov_to(code[k], to)?);
        // A source: the mux, and the address it reads through that mux.
        let src = |x: &Alu| match x.mul.a.mux {
            Mux::A => Some((Mux::A, Some(x.raddr_a))),
            Mux::B if x.sig.small_imm_b => None,
            Mux::B => Some((Mux::B, Some(x.raddr_b))),
            acc => Some((acc, None)),
        };
        // Install `from` as `x`'s mul operand a, if its port is free.
        let install = |mut x: Alu, from: (Mux, Option<u8>)| -> Option<Alu> {
            let others = [
                (x.add.a.mux, num_src(add_op_args(x.add.op)) >= 1),
                (x.add.b.mux, num_src(add_op_args(x.add.op)) >= 2),
            ];
            let port_used = |m: Mux| others.iter().any(|(o, used)| *used && *o == m);
            match from {
                (Mux::A, Some(r)) => {
                    if port_used(Mux::A) && x.raddr_a != r {
                        return None;
                    }
                    x.raddr_a = r;
                }
                (Mux::B, Some(r)) => {
                    if x.sig.small_imm_b || (port_used(Mux::B) && x.raddr_b != r) {
                        return None;
                    }
                    x.raddr_b = r;
                }
                _ => {}
            }
            x.mul.a.mux = from.0;
            Some(x)
        };
        let (st, ss) = (src(&t)?, src(&s)?);
        if st == ss {
            return None;
        }
        let (t2, s2) = (install(t, ss)?, install(s, st)?);
        let mut q = p.clone();
        let st = if in_fs { &mut q.fs } else { &mut q.vs };
        st.code[i] = encode(&Instr::Alu(t2)).ok()?;
        st.code[k] = encode(&Instr::Alu(s2)).ok()?;
        q.mutant = true;
        Some(q)
    };
    // (d) The results: the first two LDTMUs trade destinations
    // (ldtmu_trade).
    let results = ldtmu_trade(code).map(|m| {
        let mut q = p.clone();
        let st = if in_fs { &mut q.fs } else { &mut q.vs };
        st.code = m;
        q.mutant = true;
        q
    });
    vec![
        // (a) P0's texture index, bits 24..31: the other texture of a pair.
        ("P0 texture index", with_stream(40, 1 << 24).ok_or("no P0 word")),
        // (b) P1's output type, bit 0: 32-bit words for f16 pairs.
        ("P1 output type", with_stream(41, 1).ok_or("no P1 word")),
        ("TMUT <-> TMUS sources", trade(&[33, 40, 42]).ok_or("no tradable TMUT / S pair")),
        // (e) A cube's R (its third coordinate: the face), and (f) TMUB (an
        // explicit level of detail, or a bias), each traded with T.
        ("TMUT <-> TMUR sources", trade(&[35]).ok_or("no tradable TMUT / R pair")),
        ("TMUT <-> TMUB sources", trade(&[37]).ok_or("no tradable TMUT / B pair")),
        ("LDTMU destinations", results),
    ]
}

#[test]
fn the_interpreter_runs_mesas_code_as_the_ir_says() {
    let pairs = parse();
    assert_eq!(pairs.len(), header("compiled"), "the fixture holds as many pairs as its header says");
    let (mut agree, mut disagree) = (Vec::new(), Vec::new());
    let mut unmodelled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut not_tried: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut retried = Vec::new();
    // Agreeing pairs in which the interpreter performed a TMU look-up: what
    // vouches for the texture model, counted where the look-up ran.
    let mut sampled: Vec<String> = Vec::new();
    // Their LDTMUs, and the pairs with one that took a word requested with
    // no thread switch since (legal: it stalls; counted for the A/B on it).
    let mut ldtmus = 0usize;
    let mut without_switch: Vec<String> = Vec::new();
    // Per cube face (+X, -X, +Y, -Y, +Z, -Z) and per level: how many of
    // those pairs read it. Counted per item, not unioned, so a face one pair
    // reads and a face none reads are not one row.
    let (mut face_pairs, mut level_pairs) = ([0usize; 6], [0usize; 3]);
    for p in pairs.iter() {
        let name = format!("{} + {}", p.vs_path, p.fs_path);
        if let Ok(only) = std::env::var("V3D_SIM_PAIR") {
            if !name.contains(&only) {
                continue;
            }
        }
        let (verdict, positive) = run_pair(p, seed_of(&name));
        if positive {
            retried.push(name.clone());
        }
        if matches!(verdict, Verdict::Agree) && RECORD.with(|r| r.borrow().tmu_lookups) > 0 {
            sampled.push(name.clone());
            let (faces, levels) = RECORD.with(|r| (r.borrow().cube_faces, r.borrow().levels));
            for (f, n) in face_pairs.iter_mut().enumerate() {
                *n += usize::from(faces & (1 << f) != 0);
            }
            for (k, n) in level_pairs.iter_mut().enumerate() {
                *n += usize::from(levels & (1 << k) != 0);
            }
            let (n, w) = RECORD.with(|r| (r.borrow().ldtmus, r.borrow().ldtmus_without_switch));
            ldtmus += n;
            if w > 0 {
                without_switch.push(format!("{name}: {w} of {n}"));
            }
        }
        match verdict {
            Verdict::Agree => agree.push(name),
            Verdict::Disagree(d) => disagree.push(format!("{name}: {d}")),
            Verdict::Unmodelled(w) => unmodelled.entry(w).or_default().push(name),
            Verdict::NotTried(w) => not_tried.entry(w).or_default().push(name),
        }
    }
    let n_un: usize = unmodelled.values().map(Vec::len).sum();
    let n_nt: usize = not_tried.values().map(Vec::len).sum();
    let tried = agree.len() + disagree.len() + n_un;
    println!(
        "v3d interpreter on Mesa's code: {} pairs; {tried} tried: {} agree, {} disagree, {n_un} unmodelled; {n_nt} not tried",
        pairs.len(),
        agree.len(),
        disagree.len()
    );
    println!("  decided on the positive-input retry: {} {retried:?}", retried.len());
    for d in &disagree {
        println!("  DISAGREE {d}");
    }
    for (w, ps) in &unmodelled {
        println!("  unmodelled {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    for (w, ps) in &not_tried {
        println!("  not tried {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    if debug() {
        return;
    }
    // Every agreeing pair compared something.
    let mut total = 0usize;
    for p in pairs.iter() {
        let name = format!("{} + {}", p.vs_path, p.fs_path);
        if !agree.contains(&name) {
            continue;
        }
        COMPARED.with(|c| c.set(0));
        let _ = run_pair(p, seed_of(&name));
        let n = COMPARED.with(|c| c.get());
        assert!(n > 0, "{name} agrees having compared nothing");
        total += n;
    }
    println!("  values compared over the agreeing pairs: {total}");

    // Negative control: each agreeing pair with one instruction of Mesa's FS
    // or VS changed must stop agreeing. A mutant that still agrees is either
    // an instrument that cannot see the change or a change that cannot show
    // on these inputs; each is printed.
    let (mut caught, mut survived, mut none, mut unmeasured) = (0usize, Vec::new(), 0usize, Vec::new());
    let mut skipped: Vec<String> = Vec::new();
    for p in pairs.iter() {
        let name = format!("{} + {}", p.vs_path, p.fs_path);
        if !agree.contains(&name) {
            continue;
        }
        for stage in ["fs", "vs"] {
            let Some((what, c, skip)) = control_stage(p, stage, &name) else {
                none += 1;
                continue;
            };
            skipped.extend(skip);
            match c {
                Control::Caught => caught += 1,
                Control::Survived => survived.push(what),
                Control::Unmeasured => unmeasured.push(what),
            }
        }
    }
    println!(
        "  negative control: {} mutants, {caught} caught, {} survived, {} unmeasured, {none} programs with nothing to mutate",
        caught + survived.len() + unmeasured.len(),
        survived.len(),
        unmeasured.len()
    );
    for s in &survived {
        println!("    survived: {s}");
    }
    for s in &unmeasured {
        println!("    unmeasured: {s}");
    }
    for s in &skipped {
        println!("    no draw compared (the next mutant was used): {s}");
    }

    assert_eq!(tried + n_nt, pairs.len());
    assert!(disagree.is_empty(), "{} pairs disagree", disagree.len());
    // The populations, pinned (origin/main b96e77df plus the spill/scratch
    // TMU model, flags kept across a thread switch, matdyn's u_i override
    // and the texture piece controls; es100/utri's Mesa side is not tried:
    // Mesa lists u_scale/u_bias once per component. The front end decides
    // what is tried, so its growth moves these on purpose). A texture
    // program is tried only where the fixture proves which texture each
    // sampler reads (see eval_textures).
    // A build that reports ES 2.0 (report-es2, every dEQP-GLES2 online image)
    // refuses the corpus's GLSL ES 3.00 sources in the front end (pp.rs
    // out_of_scope), so fewer pairs are tried there; each build has its own
    // pins, both measured (2026-09-24, origin/main b96e77df plus this change).
    // 2026-10-04 (work/online-only, ES 3 build): es300/texsize.frag now
    // declares its sampler2DArray's precision (GLSL ES 3.00 4.5.4), so the
    // front end takes it: tried +1, as unmodelled (uniform contents 47,
    // Mesa's texture size), not tried -1. 2026-11-07 (2D-array and 3D
    // look-ups and their Mesa pins, ES 3 build; the ES 2 build refuses the
    // new sources in the front end and keeps its pins): the fixture carries
    // two more pairs (sim_fixture.py EXTRA_REAL: es300/cube.vert +
    // texfetch.frag, texoffset.frag), 240 -> 242; the stream gives contents
    // 44..47 from the draw's textures (a 2D array of TEXTURE_LAYERS layers
    // or a 3D texture that deep for a sampler of that kind), and the
    // interpreter and the evaluator sample both (texref), so Mesa's
    // es300/array.frag, texsize.frag and vol.frag and the two new pairs are
    // tried and agree: tried 179 -> 184, agree 178 -> 183, unmodelled 3 ->
    // 1 (gltest/intrt.frag's denormal stays), not tried 61 -> 58.
    let es2 = cfg!(feature = "report-es2");
    assert_eq!(
        (pairs.len(), tried, agree.len(), n_un, n_nt),
        if es2 { (242, 161, 161, 0, 81) } else { (242, 184, 183, 1, 58) },
        "the population moved; re-derive the pins"
    );
    assert_eq!(retried.len(), if es2 { 2 } else { 4 }, "the positive-input retries moved: {retried:?}");
    assert_eq!(total, if es2 { 35_766 } else { 40_694 }, "the compared values moved");
    println!("  agreeing pairs that sampled a texture: {sampled:?}");
    // 2026-11-07: es300/array.frag, vol.frag, texfetch.frag and texoffset.frag
    // sample (51 -> 55), all on level 0; texsize.frag reads sizes alone.
    assert_eq!(sampled.len(), if es2 { 47 } else { 55 }, "the texture pairs moved: {sampled:?}");
    println!("  their LDTMUs: {ldtmus}; pairs reading with no switch since the request: {without_switch:?}");
    println!(
        "  pairs that read each cube face (+X -X +Y -Y +Z -Z): {face_pairs:?}; each level (0 1 2): {level_pairs:?}"
    );
    // Pinned. Since #1509 took the Qt cube and skybox programs out, the own
    // cube sources (es100/cubelod, cubebias, es300/cube*) carry this: every
    // face and level 1 are read by an agreeing pair of Mesa's (level 2 by
    // none).
    assert_eq!(
        (face_pairs, level_pairs),
        if es2 { ([4, 2, 4, 4, 3, 3], [46, 1, 0]) } else { ([6, 2, 6, 6, 5, 5], [54, 1, 0]) },
        "the cube faces and levels Mesa's agreeing pairs read moved"
    );
    // Pinned, measured on f44e20fe: Mesa switches threads between every
    // request and its LDTMUs (ntq_flush_tmu), so none reads without one.
    // The same counter read every one of ours before e1165634, so it can
    // see both.
    // 2026-11-07: 124 -> 142 with array.frag (4 words of 2 look-ups),
    // vol.frag (4: three look-ups of one word, plus one), texfetch.frag (4)
    // and texoffset.frag (8: four look-ups of two words).
    assert_eq!(ldtmus, if es2 { 116 } else { 142 }, "the LDTMUs of Mesa's texture pairs moved");
    assert!(without_switch.is_empty(), "Mesa read a TMU word with no switch since its request: {without_switch:?}");
    // The texture pieces, each mutated in every pair that sampled: each
    // must be caught (a disagreement on a draw on which the pair agrees).
    let mut pieces: BTreeMap<&str, (usize, usize, Vec<String>)> = BTreeMap::new(); // caught, n/a, other
    let mut unobservable = Vec::new();
    let mut equivalent: Vec<String> = Vec::new();
    let mut mesa_unmeasured: Vec<String> = Vec::new();
    let mut not_applicable: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for name in &sampled {
        let p = pairs.iter().find(|p| format!("{} + {}", p.vs_path, p.fs_path) == *name).expect("a sampled pair");
        if let Some((_, why)) = TMU_UNOBSERVABLE.iter().find(|(src, _)| p.fs_path == *src) {
            unobservable.push(format!("{name}: {why}"));
            continue;
        }
        for (piece, q) in tmu_mutants(p) {
            if let Some((_, _, why)) = TMU_EQUIVALENT.iter().find(|(src, pc, _)| p.fs_path == *src && *pc == piece) {
                equivalent.push(format!("{name} {piece}: {why}"));
                continue;
            }
            let e = pieces.entry(piece).or_default();
            match q.map(|q| control(p, &q, name)) {
                Ok(Control::Caught) => e.0 += 1,
                Err(why) => {
                    e.1 += 1;
                    *not_applicable.entry((piece, why)).or_default() += 1;
                }
                Ok(Control::Unmeasured)
                    if TMU_MESA_UNMEASURED.iter().any(|(pair, pc, _)| name == *pair && *pc == piece) =>
                {
                    mesa_unmeasured.push(format!("{name} {piece}"))
                }
                Ok(c) => e.2.push(format!("{name}: {c:?}")),
            }
        }
    }
    assert_eq!(
        mesa_unmeasured.len(),
        // GLSL ES 3.00 pairs are not tried by a report-es2 build.
        TMU_MESA_UNMEASURED.iter().filter(|(pair, _, _)| !(es2 && pair.starts_with("es300/"))).count(),
        "Mesa's texture pieces no draw compares moved: {mesa_unmeasured:?}"
    );
    for (piece, (c, na, other)) in &pieces {
        println!("  texture piece {piece}: {c} caught, {na} not applicable, {} not caught {other:?}", other.len());
    }
    for ((piece, why), n) in &not_applicable {
        println!("  texture piece {piece} not applicable: {why}: {n}");
    }
    for u in &unobservable {
        println!("  texture pieces unobservable in {u}");
    }
    assert_eq!(unobservable.len(), TMU_UNOBSERVABLE.len(), "a TMU_UNOBSERVABLE entry moved");
    for e in &equivalent {
        println!("  texture piece equivalent (the same program), {e}");
    }
    // idxtex is ES 3.00: a report-es2 build does not try it.
    assert_eq!(equivalent.len(), if es2 { 0 } else { TMU_EQUIVALENT.len() }, "a TMU_EQUIVALENT entry moved");
    let counts: Vec<(&str, usize, usize)> = pieces.iter().map(|(k, (c, na, _))| (*k, *c, *na)).collect();
    assert_eq!(
        counts,
        if es2 {
            [
                /* 4 -> 26 caught when the mutant redirects a read of the
                 * first LDTMU's word made before the second lands (step
                 * (n), ldtmu_trade): Mesa reads it early in 22 of 26 */
                ("LDTMU destinations", 47, 0),
                ("P0 texture index", 47, 0),
                ("P1 output type", 47, 0),
                ("TMUT <-> TMUB sources", 2, 44),
                ("TMUT <-> TMUR sources", 5, 42),
                ("TMUT <-> TMUS sources", 25, 21),
            ]
        } else {
            [
                /* the one left has one LDTMU; the own cube programs (bias,
                 * lod) make the TMUB and TMUR swaps observable in 4 and 7.
                 * 2026-11-07: array.frag, vol.frag, texfetch.frag and
                 * texoffset.frag sample (+4 on P0 and P1; vol.frag's LDTMU
                 * trade is TMU_EQUIVALENT, texfetch's TMUB trade
                 * TMU_MESA_UNMEASURED, and texfetch.frag has no P1 word:
                 * a fetch takes the 16-bit default); vol.frag's TMUR trade
                 * (a 3D look-up's r) is caught, +1 */
                ("LDTMU destinations", 53, 1),
                ("P0 texture index", 55, 0),
                ("P1 output type", 54, 1),
                ("TMUT <-> TMUB sources", 4, 49),
                ("TMUT <-> TMUR sources", 8, 47),
                ("TMUT <-> TMUS sources", 31, 22),
            ]
        },
        "the texture piece controls moved"
    );
    assert!(pieces.values().all(|(_, _, o)| o.is_empty()), "a texture piece was not caught: {pieces:?}");
    // Every mutant is caught by a disagreement. The four that survived the
    // pair's own draw alone (anyall fs 1 and vs 6: all(a_uv == 0) never
    // held with |x| >= 0.25; boolany fs 26: u_b was false; loopcarry fs 3:
    // u_k.x < 0, so no trip) are caught on the control's other draws.
    assert_eq!(survived, MESA_SURVIVORS, "the mutants of Mesa's code that survived every draw moved");
    assert!(unmeasured.is_empty(), "a mutant of Mesa's code was never compared: {unmeasured:?}");
    assert_eq!((caught, none), if es2 { (284, 36) } else { (323, 41) }, "the negative control moved");
    /* The two mutants no draw could compare are in ES 3.00 pairs, which a
     * report-es2 build does not try: array.frag's first FMUL (uv = v_xy *
     * 0.5, read as its low f16 half) puts its texelFetch outside the 5x5
     * harness level on every draw, which the interpreter refuses (GL leaves
     * it undefined); the next mutant is caught. */
    let want_skipped: &[&str] = if es2 {
        &[]
    } else {
        &[
            "es300/cube.vert + es300/array.frag fs instruction 1: fmul a -> a.l",
            "es300/flatlast.vert + es300/flatlast.frag vs instruction 3: fmul a -> a.l",
        ]
    };
    assert_eq!(skipped, want_skipped, "the mutants no draw could compare moved (each stops the run on every draw)");
}

/// The 7.1 pass: the same comparison as
/// [`the_interpreter_runs_mesas_code_as_the_ir_says`] on the same pairs as
/// Mesa compiles them for V3D 7.1 (FIXTURE_71), run through
/// `sim::run_gen(Gen::V71, ..)` (sim71.rs). The negative and texture
/// controls stay with the 4.2 pass: their mutants are 4.2 words.
#[test]
fn the_interpreter_runs_mesas_7_1_code_as_the_ir_says() {
    let pairs = parse_in(FIXTURE_71, true);
    assert_eq!(
        pairs.len(),
        header_in(FIXTURE_71, "compiled"),
        "the 7.1 fixture holds as many pairs as its header says"
    );
    assert_eq!(header_in(FIXTURE_71, "device"), 71, "the 7.1 fixture says it is 7.1 code");
    assert_eq!(
        FIXTURE_71.lines().filter(|l| l.starts_with("real ")).collect::<Vec<_>>(),
        FIXTURE.lines().filter(|l| l.starts_with("real ")).collect::<Vec<_>>(),
        "the 7.1 fixture lists the 4.2 fixture's real pairs"
    );
    let (mut agree, mut disagree) = (Vec::new(), Vec::new());
    let mut unmodelled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut not_tried: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut retried, mut sampled) = (Vec::new(), Vec::new());
    let mut total = 0usize;
    for p in pairs.iter() {
        let name = format!("{} + {}", p.vs_path, p.fs_path);
        if let Ok(only) = std::env::var("V3D_SIM_PAIR") {
            if !name.contains(&only) {
                continue;
            }
        }
        COMPARED.with(|c| c.set(0));
        let (verdict, positive) = run_pair(p, seed_of(&name));
        if positive {
            retried.push(name.clone());
        }
        match verdict {
            Verdict::Agree => {
                let n = COMPARED.with(|c| c.get());
                assert!(n > 0, "{name} agrees having compared nothing");
                total += n;
                if RECORD.with(|r| r.borrow().tmu_lookups) > 0 {
                    sampled.push(name.clone());
                }
                agree.push(name)
            }
            Verdict::Disagree(d) => disagree.push(format!("{name}: {d}")),
            Verdict::Unmodelled(w) => unmodelled.entry(w).or_default().push(name),
            Verdict::NotTried(w) => not_tried.entry(w).or_default().push(name),
        }
    }
    let n_un: usize = unmodelled.values().map(Vec::len).sum();
    let n_nt: usize = not_tried.values().map(Vec::len).sum();
    let tried = agree.len() + disagree.len() + n_un;
    println!(
        "v3d interpreter on Mesa's 7.1 code: {} pairs; {tried} tried: {} agree, {} disagree, {n_un} unmodelled; {n_nt} not tried",
        pairs.len(),
        agree.len(),
        disagree.len()
    );
    println!("  decided on the positive-input retry: {} {retried:?}", retried.len());
    println!("  values compared over the agreeing pairs: {total}");
    println!("  agreeing pairs that sampled a texture: {}", sampled.len());
    for d in &disagree {
        println!("  DISAGREE {d}");
    }
    for (w, ps) in &unmodelled {
        println!("  unmodelled {} x {w}  {ps:?}", ps.len());
    }
    for (w, ps) in &not_tried {
        println!("  not tried {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    if debug() {
        return;
    }
    assert_eq!(tried + n_nt, pairs.len());
    assert!(disagree.is_empty(), "{} 7.1 pairs disagree", disagree.len());
    let es2 = cfg!(feature = "report-es2");
    // Pinned, measured 2026-11-21 on 5cb80624 with the fixture of Mesa
    // 26.2.1's v3d_shc --device 71 (rev 7), once sim71 reads Mesa's thread
    // end (`stvpmv ; thrsw`, an op with no destination) as Mesa's validator
    // does. Before, every tried pair stopped there (191, 164 in report-es2).
    // The pairs that now reach their FS stop only on SIM71_UNMODELLED; the
    // 8 (4) that moved to "not tried" are the harness's (SIM71_NOT_TRIED).
    // Re-derived 2026-11-21 once sim71 runs 7.1's clamp unpacks (Sat, Nsat,
    // Max0) on the mul ALU's FMOV as on the add's: the 46 (44) pairs that
    // stopped there now run and agree (136 -> 182, 116 -> 160 in report-es2).
    assert_eq!(
        (pairs.len(), tried, agree.len(), n_un, n_nt),
        if es2 { (242, 160, 160, 0, 82) } else { (242, 183, 182, 1, 59) },
        "the 7.1 population moved; re-derive the pins"
    );
    assert_eq!(retried.len(), if es2 { 2 } else { 4 }, "the 7.1 positive-input retries moved: {retried:?}");
    assert_eq!(
        (total, sampled.len()),
        if es2 { (35542, 47) } else { (40470, 55) },
        "the 7.1 compared values or texture pairs moved"
    );
    let unmodelled_by = by_reason(&unmodelled);
    let want: Vec<(String, usize)> = SIM71_UNMODELLED
        .iter()
        .map(|(w, n, n_es2, _)| (w.to_string(), if es2 { *n_es2 } else { *n }))
        .filter(|(_, n)| *n > 0)
        .collect();
    assert_eq!(unmodelled_by, want, "the 7.1 pairs the interpreter stops on moved (SIM71_UNMODELLED)");
    assert_eq!(
        by_reason(&not_tried),
        if es2 { SIM71_NOT_TRIED_ES2 } else { SIM71_NOT_TRIED }
            .iter()
            .map(|(w, n)| (w.to_string(), *n))
            .collect::<Vec<_>>(),
        "the 7.1 pairs the harness does not try moved"
    );
}

/// A verdict map with each reason's instruction index dropped
/// ("VS: instruction 12: x" -> "VS: x"), so a reason stays one row when
/// Mesa's code moves by an instruction: (reason, pairs), sorted.
fn by_reason(m: &BTreeMap<String, Vec<String>>) -> Vec<(String, usize)> {
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    for (w, ps) in m {
        let key = match w.split_once(": instruction ") {
            Some((stage, rest)) => match rest.split_once(": ") {
                Some((n, why)) if n.bytes().all(|b| b.is_ascii_digit()) => format!("{stage}: {why}"),
                _ => w.clone(),
            },
            None => w.clone(),
        };
        *out.entry(key).or_default() += ps.len();
    }
    out.into_iter().collect()
}

/// Where the interpreter stops on Mesa's 7.1 code: (reason without the
/// instruction index, pairs, pairs in a report-es2 build, why). Not fixed
/// here (sim71.rs is another item's); each is a skip with its cause. The
/// thread end's `stvpmv ; thrsw` (every VS and CS) is no longer one: sim71
/// asks whether an op has a destination (add_op_args & ARG_D), as
/// qpu_validate.c:373-421 and verify71 do. The mul ALU's FMOV with 7.1's
/// clamp unpacks (Sat, Nsat, Max0; 46 pairs, 44 in report-es2) is no longer
/// one either: sim71 runs them on both ALUs.
const SIM71_UNMODELLED: &[(&str, usize, usize, &str)] = &[(
    "FS: add Vfpack: a denormal operand",
    1,
    0,
    "gltest/intrt.frag (a GLSL ES 3.00 pair): a VFPACK operand is a denormal, which sim.rs f32_unpack \
     refuses as unmodelled",
)];

/// The 7.1 pairs this harness does not try, by reason (as for 4.2: the
/// front end, the fixture's uniform lists, the streams the harness builds
/// and what the IR evaluator cannot judge; nothing here is sim71's).
const SIM71_NOT_TRIED: &[(&str, usize)] = &[
    ("Mesa lists frag uniform u_fade 2 times", 1),
    ("Mesa lists frag uniform u_q 2 times", 1),
    ("Mesa lists vert uniform axis 2 times", 1),
    ("Mesa lists vert uniform u_bias 4 times", 1),
    (
        "evaluator (FS): a loop ran 10000 iterations: it does not terminate \
         (the interpreter stopped: did not end in 1,000,000 instructions)",
        1,
    ),
    (
        "evaluator (FS): the evaluator has no derivatives \
         (the interpreter stopped: add Fdx: the quad lane layout is not modelled (Env::quads))",
        1,
    ),
    (
        "evaluator (FS): the evaluator samples only a float texture (no shadow or integer sampler) \
         (the interpreter ran to the end)",
        2,
    ),
    ("frag QUNIFORM_UNIFORM dword 0 maps to no uniform", 3),
    ("frag QUNIFORM_UNIFORM dword 4 maps to no uniform", 1),
    ("front end: desktop GLSL source; this is an OpenGL ES compiler", 44),
    ("state uniform FB_PNTC_Y_TRANSFORM", 2),
    ("vert QUNIFORM_UNIFORM dword 4 maps to no uniform", 1),
];
const SIM71_NOT_TRIED_ES2: &[(&str, usize)] = &[
    ("Mesa lists frag uniform u_fade 2 times", 1),
    ("Mesa lists frag uniform u_q 2 times", 1),
    ("Mesa lists vert uniform u_bias 4 times", 1),
    (
        "evaluator (FS): the evaluator has no derivatives \
         (the interpreter stopped: add Fdx: the quad lane layout is not modelled (Env::quads))",
        1,
    ),
    ("frag QUNIFORM_UNIFORM dword 0 maps to no uniform", 3),
    ("front end: GLSL ES 3.00 source; this build reports OpenGL ES 2.0", 28),
    ("front end: desktop GLSL source; this is an OpenGL ES compiler", 44),
    ("state uniform FB_PNTC_Y_TRANSFORM", 2),
    ("vert QUNIFORM_UNIFORM dword 4 maps to no uniform", 1),
];

// ---------------------------------------------------------------------------
// The three-way check (docs/online-shaderc/v3d-backend.md, "How it is
// checked without a board", step 3): OUR compiler's program (a) against the
// IR (b), and against Mesa's program (c) where Mesa compiles the pair.
// ---------------------------------------------------------------------------

use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, V3dError};
use yakogl::shaderc::LodKey;

/// The VPM of the Raspberry Pi 4's V3D 4.2, measured on the board
/// (2026-09-24): the target every program here is compiled for.
const TARGET: Target = Target { vpm_size: 65536 };

/// The pin programs (tools/v3d/pin-shaders/README.md): Mesa's code for the
/// ES 3.0 look-up forms, written by `sim_fixture.py --pins`.
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00 sources
static FIXTURE_PINS: &str = include_str!("fixtures/v3d_mesa_pins.txt");

/// The return-size keys a pin's `flags` line asks for.
#[cfg(not(feature = "report-es2"))]
fn pin_keys(flags: &[String]) -> (LodKey, LodKey) {
    let mask = |name: &str| {
        flags
            .iter()
            .position(|f| f == name)
            .and_then(|i| flags.get(i + 1))
            .map_or(0, |m| u32::from_str_radix(m.trim_start_matches("0x"), 16).expect("a mask"))
    };
    (LodKey { ret32: mask("--vs-ret32"), ..LodKey::NONE }, LodKey { ret32: mask("--fs-ret32"), ..LodKey::NONE })
}

/// Magic writes to TMUDREF (waddr 38, a shadow look-up's reference) in
/// `code`.
#[cfg(not(feature = "report-es2"))]
fn dref_writes(code: &[u64]) -> usize {
    use yakogl::shaderc::online::v3d::decode::decode;
    use yakogl::shaderc::online::v3d::isa::Instr;
    code.iter()
        .filter(|w| {
            matches!(decode(**w), Ok(Instr::Alu(a)) if (a.add.magic && a.add.waddr == 38) || (a.mul.magic && a.mul.waddr == 38))
        })
        .count()
}

/// The pin programs: the shadow look-ups, textureGrad (2D, cube, 3D with an
/// offset), the 3D texel offset and the vertex-stage 32-bit look-ups, Mesa's
/// code against ours.
///
/// Mesa's words are the reference the compiler was written to
/// (docs/notes/v3d-shadow.md, v3d-qpu-grad.md, v3d-vs-ret32.md): every
/// shadow pin writes TMUDREF and no other pin does; a keyed stage's P1
/// carries the 32-bit output bit (0x5) and a 16-bit one's does not (0x4);
/// the five-write shadow look-ups (a cube's or an array's textureGrad: T, R
/// or I, B, DREF, S) run at 2 threads. OUR compiler takes every pin (none is
/// a NotYet), under the pin's keys, with the same TMUDREF writes, P1 words
/// and thread counts; the word counts are printed side by side and pinned
/// (ours never more than Mesa's plus the margin below). Mesa's code runs on
/// the interpreter against the IR evaluator as the corpus does
/// (`run_pair`); the 3D-offset pin and the float vertex 32-bit pins agree,
/// the rest are not tried (PIN_POPULATION says why); the population is
/// pinned.
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00 sources
#[test]
fn the_pin_pairs_are_mesas_forms_and_ours_compiles_them() {
    let pins = parse_in(FIXTURE_PINS, false);
    assert_eq!(pins.len(), header_in(FIXTURE_PINS, "pin pairs"), "every pin compiled (sim_fixture.py --pins)");
    assert_eq!(pins.len(), header_in(FIXTURE_PINS, "compiled"));
    assert_eq!(pins.len(), 16, "the pin list moved; re-derive the pins");
    let p1_of = |st: &Stage| -> Vec<u32> { st.uniforms.iter().filter(|(c, _)| *c == 41).map(|(_, d)| *d).collect() };
    let mut verdicts: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut counts: Vec<(String, [usize; 3], [usize; 3])> = Vec::new();
    for p in &pins {
        let short = |s: &str| s.rsplit('/').next().unwrap_or(s).to_string();
        let name = format!("{} + {}", short(&p.vs_path), short(&p.fs_path));
        let shadow = name.contains("shadow");
        let (vk, fk) = pin_keys(&p.flags);
        // Mesa's side.
        let mesa_dref = dref_writes(&p.fs.code) + dref_writes(&p.vs.code) + dref_writes(&p.cs.code);
        assert_eq!(mesa_dref > 0, shadow, "{name}: Mesa writes TMUDREF in the shadow pins alone ({mesa_dref})");
        let mesa_fs_p1 = p1_of(&p.fs);
        let mesa_vs_p1 = p1_of(&p.vs);
        for w in &mesa_fs_p1 {
            assert_eq!(w & 1, u32::from(fk.ret32 & (1 << (w >> 24)) != 0), "{name}: Mesa's FS P1 {w:#x} and the key");
        }
        for w in &mesa_vs_p1 {
            assert_eq!(w & 1, u32::from(vk.ret32 & (1 << (w >> 24)) != 0), "{name}: Mesa's VS P1 {w:#x} and the key");
        }
        let mesa_threads = |st: &Stage| st.meta.get("threads").and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
        let five = name.contains("shadowcube_grad") || name.contains("shadowarr_grad");
        assert_eq!(mesa_threads(&p.fs), if five { 2 } else { 4 }, "{name}: Mesa's FS thread count");
        // The interpreter on Mesa's code against the IR.
        let (verdict, _) = run_pair(p, seed_of(&name));
        let (kind, why) = match verdict {
            Verdict::Agree => ("agree", String::new()),
            Verdict::Disagree(w) => ("disagree", w),
            Verdict::Unmodelled(w) => ("unmodelled", w),
            Verdict::NotTried(w) => ("not tried", w),
        };
        println!("pin {name}: {kind} {why}");
        verdicts.entry(kind).or_default().push(name.clone());
        // Ours, under the same keys.
        let o = ours_pair_keyed(&p.vs_path, &p.fs_path, vk, fk).unwrap_or_else(|e| {
            let why = match e {
                Ours::FrontEnd(w) | Ours::Other(w) => w,
                Ours::NotYet(w) => w.to_string(),
            };
            panic!("{name}: our compiler refuses a pin program: {why}")
        });
        let our_dref = dref_writes(&o.fs.code) + dref_writes(&o.vs.code) + dref_writes(&o.cs.code);
        assert_eq!(our_dref > 0, shadow, "{name}: ours writes TMUDREF in the shadow pins alone ({our_dref})");
        // A texelFetch binds no sampler in Mesa, whose P1 is then a plain
        // constant (contents 0; vsret32i); ours keeps contents 41 for every
        // look-up (the driver reads the 32-bit mask off it), so the words
        // are compared where Mesa has the sampler word, and the key bit
        // alone where it has not.
        for (stage, ours, mesa, key) in [("FS", p1_of(&o.fs), mesa_fs_p1, fk), ("VS", p1_of(&o.vs), mesa_vs_p1, vk)] {
            if mesa.is_empty() {
                for w in &ours {
                    assert_eq!(w & 1, u32::from(key.ret32 & (1 << (w >> 24)) != 0), "{name}: our {stage} P1 {w:#x}");
                }
            } else {
                assert_eq!(ours, mesa, "{name}: our {stage} P1 words are Mesa's");
            }
        }
        let our_fs_threads = o.fs.meta.get("threads").and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
        assert_eq!(our_fs_threads, mesa_threads(&p.fs), "{name}: our FS thread count is Mesa's");
        counts.push((
            name,
            [o.fs.code.len(), o.vs.code.len(), o.cs.code.len()],
            [p.fs.code.len(), p.vs.code.len(), p.cs.code.len()],
        ));
    }
    println!("pin word counts, ours / Mesa (fs, vs, cs):");
    for (name, ours, mesa) in &counts {
        println!("  {name}: {} / {}, {} / {}, {} / {}", ours[0], mesa[0], ours[1], mesa[1], ours[2], mesa[2]);
    }
    assert!(verdicts.get("disagree").is_none_or(Vec::is_empty), "pins disagree: {:?}", verdicts.get("disagree"));
    let n = |k: &str| verdicts.get(k).map_or(0, Vec::len);
    println!("pins: {} agree, {} unmodelled, {} not tried", n("agree"), n("unmodelled"), n("not tried"));
    // The population, pinned (PIN_POPULATION says who is where and why).
    assert_eq!((n("agree"), n("unmodelled"), n("not tried")), PIN_POPULATION, "the pin population moved");
    // Our word counts beside Mesa's, pinned per pin and stage (PIN_WORDS):
    // a change on either side is a decision, not a drift.
    let got: Vec<(&str, [usize; 3], [usize; 3])> = counts.iter().map(|(n, o, m)| (n.as_str(), *o, *m)).collect();
    assert_eq!(got, PIN_WORDS.to_vec(), "the pin word counts moved; re-derive PIN_WORDS from the table above");
}

/// (agree, unmodelled, not tried) of the pin pairs on the interpreter,
/// measured 2026-11-11: vol_offset and the three float vertex 32-bit pins
/// agree; the shadow pins and vsret32i stop in the evaluator (no shadow or
/// integer sampler on its texture path; the interpreter had already stopped
/// on the shadow look-up, the harness giving no compare function), the
/// gradient pins in the evaluator (no explicit gradients there), and the
/// three cube pins on Mesa's split of their `dir` uniform.
#[cfg(not(feature = "report-es2"))]
const PIN_POPULATION: (usize, usize, usize) = (4, 0, 12);

/// Words per pin, ours then Mesa's, (fs, vs, cs), measured 2026-11-11 with
/// the keys of pairs.txt; ours again 2026-11-27 (chain.rs `PAIRING`: every
/// coordinate shader 21 -> 20, the 32-bit vertex shaders 1 to 6 fewer,
/// shadow2d_proj 18 -> 16; none longer) and 2026-11-30 (order.rs
/// `reorder_before`, plan #419 noise-fix2: every coordinate shader 20 ->
/// 19, shadowarr_grad 31 -> 28, grad2d 32 -> 29, grad3d_offset 38 -> 34;
/// none longer). The vertex and coordinate shaders
/// of the quad pairs are the same program (20 / 21 and 19 / 18: ours loads
/// the attributes at the top, Mesa's layout). The fragment shaders: a shadow
/// look-up is Mesa's sequence plus our f16 pack of the one result and the
/// `v_xy * 0.5 + 0.5` kept as two ops (+4); the gradient forms compute the
/// level from the size words with one LOG where Mesa uses a LOG and the
/// RSQRT/RECIP pairs (2D: 29 / 31, 3D with the offset: 34 / 39); the cube
/// gradient forms pay for the per-lane major-axis select of the face
/// (84 / 71, 83 / 71); vol_offset's two look-ups are serialised by the
/// output FIFO rule where Mesa queues them (29 / 21).
#[cfg(not(feature = "report-es2"))]
const PIN_WORDS: [(&str, [usize; 3], [usize; 3]); 16] = [
    ("quad.vert + shadow2d.frag", [14, 20, 19], [10, 21, 18]),
    ("quad.vert + shadow2d_lod_offset.frag", [23, 20, 19], [15, 21, 18]),
    ("quad.vert + shadow2d_proj.frag", [16, 20, 19], [15, 21, 18]),
    ("quad.vert + shadowcube.frag", [21, 20, 19], [17, 22, 18]),
    ("quad.vert + shadowcube_grad.frag", [83, 20, 19], [71, 22, 18]),
    ("quad.vert + shadowarr.frag", [15, 20, 19], [11, 21, 18]),
    ("quad.vert + shadowarr_grad.frag", [28, 20, 19], [31, 21, 18]),
    ("quad.vert + grad2d.frag", [29, 20, 19], [31, 21, 18]),
    ("quad.vert + gradcube.frag", [84, 20, 19], [71, 22, 18]),
    ("quad.vert + grad3d_offset.frag", [34, 20, 19], [39, 21, 18]),
    ("quad.vert + vol_offset.frag", [29, 20, 19], [21, 21, 18]),
    ("vsret32.vert + passcol.frag", [9, 28, 19], [8, 23, 18]),
    ("vsret32v4.vert + passcol.frag", [9, 29, 19], [9, 27, 18]),
    ("vsret32i.vert + passcol.frag", [9, 32, 19], [9, 31, 18]),
    ("vsmixed.vert + passcol.frag", [9, 40, 19], [9, 36, 18]),
    ("vsshadow.vert + passcol.frag", [9, 30, 19], [6, 25, 18]),
];

/// Why our compiler did not produce a program.
enum Ours {
    /// The front end refused a source (not our back end's business); the
    /// reason is printed with the count.
    FrontEnd(String),
    /// A named construct the back end does not compile yet: coverage.
    NotYet(&'static str),
    /// Any other refusal: to be looked at (a defect, or a missing NotYet).
    Other(String),
}

/// OUR program for a pair, as a [`Pair`] the harness runs like Mesa's.
fn ours_pair(vs_path: &str, fs_path: &str) -> Result<Pair, Ours> {
    ours_pair_keyed(vs_path, fs_path, LodKey::NONE, LodKey::NONE)
}

/// [`ours_pair`] compiled with the vertex and fragment keys (the return-size
/// masks a draw of 32-bit textures carries; the pin fixture's flags).
fn ours_pair_keyed(vs_path: &str, fs_path: &str, vs_key: LodKey, fs_key: LodKey) -> Result<Pair, Ours> {
    use yakogl::shaderc::online::v3d::chain::compile_program_keyed;
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let fe = |e: Skip| match e {
        Skip::NotTried(w) | Skip::Unmodelled(w) => Ours::FrontEnd(w),
    };
    let fsl = compile(&a, sema::Stage::Fragment, fs_path).map_err(fe)?;
    let vsl = compile(&a, sema::Stage::Vertex, vs_path).map_err(fe)?;
    let (fsm, vsm) = (&fsl.module, &vsl.module);
    // Each stage's key is its argument: nothing here writes the compile key
    // the tests of this binary share (issue #10540).
    let prog = compile_program_keyed(vsm, fsm, Prim::Triangles, TARGET, vs_key, fs_key, &a);
    let prog = prog.map_err(|e| match e {
        V3dError::NotYet(what) => Ours::NotYet(what),
        e => Ours::Other(format!("{e:?}")),
    })?;
    if debug() {
        println!(
            "ours {vs_path} + {fs_path}: attributes {:?}, vs vattr {:?}, cs vattr {:?}, fs input_slots {:?}",
            prog.attributes, prog.vs.vattr_sizes, prog.cs.vattr_sizes, prog.fs.input_slots
        );
        println!(
            "IR VS inputs: {:?}",
            vsm.inputs.iter().map(|d| (d.name, d.kind, d.location, d.gl_type)).collect::<Vec<_>>()
        );
    }
    let hex = |x: u32| format!("0x{x:08x}");
    let tf = |b: bool| if b { "True" } else { "False" }.to_string();
    let code = |c: &yakogl::shaderc::online::v3d::chain::Code| -> (Vec<u64>, Vec<(u32, u32)>) {
        (c.words.to_vec(), c.uniforms.iter().map(|u| (u.contents, u.data)).collect())
    };
    let mut p = Pair { vs_path: vs_path.into(), fs_path: fs_path.into(), ours: true, ..Default::default() };
    (p.fs.code, p.fs.uniforms) = code(&prog.fs.code);
    p.fs.inputs = prog.fs.input_slots.iter().map(|&(s, c)| (s as u32, c as u32)).collect();
    // The thread count each program was compiled for, as Mesa's prog_data
    // gives the fixture's: TIDX and the TMU output FIFO bound read it.
    p.fs.meta.insert("threads".into(), prog.fs.threads.to_string());
    p.fs.meta.insert("flat_shade_flags".into(), hex(prog.fs.flat_shade_flags));
    p.fs.meta.insert("noperspective_flags".into(), hex(prog.fs.noperspective_flags));
    p.fs.meta.insert("centroid_flags".into(), hex(prog.fs.centroid_flags));
    p.fs.meta.insert("implicit_point".into(), tf(prog.fs.uses_implicit_point_line_varyings));
    for (st, vp) in [(&mut p.vs, &prog.vs), (&mut p.cs, &prog.cs)] {
        (st.code, st.uniforms) = code(&vp.code);
        st.vattr = vp.vattr_sizes.iter().map(|&x| x as u32).collect();
        st.meta.insert("threads".into(), vp.threads.to_string());
        st.meta.insert("uses_vid".into(), tf(vp.uses_vid));
        st.meta.insert("uses_iid".into(), tf(vp.uses_iid || vp.uses_biid));
        st.meta.insert("writes_psiz".into(), tf(vp.writes_psiz));
    }
    // (location, record) per attribute location, to Mesa's shape: per IR
    // attribute declaration, the record of each of its columns.
    for d in vsm.inputs.iter().filter(|d| d.kind == IoKind::Attribute) {
        let recs = (0..locations(d.gl_type))
            .map(|k| prog.attributes.iter().find(|(loc, _)| *loc == d.location + k).and_then(|(_, r)| r.map(u32::from)))
            .collect();
        p.attrs.push((d.name.to_string(), d.location as u32, recs));
    }
    Ok(p)
}

/// Two programs' outputs on the same inputs, compared: the colour, the
/// discards, and the rows both compilers lay out the same way.
fn compare_records(a: &Record, c: &Record) -> Option<String> {
    let approx = a.approx || c.approx;
    if a.discarded != c.discarded {
        return Some(format!("discards: ours {:?}, Mesa's {:?}", a.discarded, c.discarded));
    }
    if a.colour.len() != c.colour.len() {
        return Some(format!("{} colour TLB writes, Mesa's {}", a.colour.len(), c.colour.len()));
    }
    for (k, (x, y)) in a.colour.iter().zip(&c.colour).enumerate() {
        for l in (0..LANES).filter(|&l| !a.discarded[l]) {
            for h in 0..2 {
                let (p, q) = ((x[l] >> (16 * h)) as u16, (y[l] >> (16 * h)) as u16);
                if !close_f16(q, p, approx) {
                    return Some(format!("colour word {k} half {h} lane {l}: ours {p:#06x}, Mesa's {q:#06x}"));
                }
            }
        }
    }
    for (what, xs, ys) in [("VS", &a.vs_rows, &c.vs_rows), ("CS", &a.cs_rows, &c.cs_rows)] {
        for (r, (x, y)) in xs.iter().zip(ys.iter()).enumerate() {
            let (Some(x), Some(y)) = (x, y) else {
                return Some(format!("{what} row {r}: written by one program only"));
            };
            let scaled = (what == "VS" && r < 2) || (what == "CS" && (4..6).contains(&r));
            for l in 0..LANES {
                let ok = if scaled { close_int(y[l], x[l], approx) } else { close_f32(y[l], x[l], approx) };
                if !ok {
                    return Some(format!("{what} row {r} lane {l}: ours {:#010x}, Mesa's {:#010x}", x[l], y[l]));
                }
            }
        }
    }
    None
}

/// Programs the back end's own tests compile that the corpus pairing does
/// not form (chain.rs: passthrough_and_interp_color), run here too.
const EXTRA_PAIRS: &[(&str, &str)] = &[
    // dEQP-GLES2 conditionals.if.{sequence,complex}_condition's fragment
    // cases (a constant bool in a condition), compared with the IR only.
    ("gl_test_es100/passthrough.vert", "es100/cond_sequence.frag"),
    ("gl_test_es100/passthrough.vert", "es100/cond_complex.frag"),
    // Ilt / Ile on data: no corpus program compiled here executes one.
    ("gl_test_es100/passthrough.vert", "es100/int_compare.frag"),
    // dEQP-GLES2 light_amount (2 directional + 2 omni lights): two expanded
    // loops, a vertex shader at 2 threads.
    ("es100/light_amount_2_2.vert", "es100/light_amount.frag"),
    // 16 lights: fits once the constant index folds and each uniform is
    // loaded at its first read (prepare.rs fold, select.rs Sel::val).
    ("es100/light_amount_0_16.vert", "es100/light_amount.frag"),
    // Nested loops with uniform bounds (data exits), both stages: dEQP's
    // nested, nested_sequence and nested_tricky_dataflow shapes.
    ("es100/dynidx.vert", "es100/loop_nested.frag"),
    ("es100/loop_nested.vert", "es100/va.frag"),
    ("es100/dynidx.vert", "es100/loop_nested.while.frag"),
    ("es100/dynidx.vert", "es100/loop_nested.dowhile.frag"),
    // One loop with a uniform bound, not nested: dEQP's for_uniform_iterations
    // fragment and do_while_uniform_iterations vertex basic cases.
    ("es100/dynidx.vert", "es100/loop_uniform.frag"),
    ("es100/loop_uniform.dowhile.vert", "es100/va.frag"),
    // dEQP return_in_dynamic_loop_never_fragment: two swapped pairs carried.
    ("es100/dynidx.vert", "es100/ret_dynloop_never.frag"),
    // gl_FrontFacing, from REVF.
    ("es100/dynidx.vert", "es100/frontfacing.frag"),
    // dEQP functions.control_flow.return_in_nested_loop, both stages.
    ("es100/dynidx.vert", "es100/ret_nested.frag"),
    ("es100/ret_nested.vert", "es100/va.frag"),
    // A texture look-up in the vertex shader (explicit level 0, TMUSLOD,
    // and the last thread switch before the VPM writes), through a sampler
    // in a uniform struct and in a struct array (binding 1).
    ("es100/vtex_struct_sampler.vert", "es100/va.frag"),
    ("es100/vtex_struct_sampler_array.vert", "es100/va.frag"),
    // dEQP-GLES2 vertex_arrays (a gl_PointSize write, dropped for triangles).
    ("es100/va_vec2.vert", "es100/va.frag"),
    ("es100/va_vec4x2.vert", "es100/va.frag"),
    // dEQP-GLES2 attribute_location: sixteen vec4 attributes summed (the
    // lazy attribute reads, chain.rs vertex) and a float in a hole.
    ("es100/attrib_max_vec4.vert", "es100/attrib.frag"),
    ("es100/attrib_hole_float.vert", "es100/attrib.frag"),
    // float -> bool on data (F2b), -0.0 included.
    ("gl_test_es100/passthrough.vert", "es100/f2b.frag"),
    // Integer division and remainder on data (nir_lower_idiv's sequence).
    ("gl_test_es100/passthrough.vert", "es100/int_div.frag"),
    // The counted loop: a kept loop that runs its whole count on most lanes,
    // and a loop with a run-time bound that must leave by its exit flag.
    ("gl_test_es100/passthrough.vert", "es100/loop_full.frag"),
    // A uniform array at a run-time index, past both ends (the clamp).
    ("gl_test_es100/passthrough.vert", "es100/uniform_idx.frag"),
    ("es100/dynidx.vert", "es100/dynidx_loop.frag"),
    // gl_PointSize written in both arms of an if: the merged value in the
    // point-size row every program that writes it keeps.
    ("es100/psiz_if.vert", "es100/va.frag"),
    // dEQP shaders.indexing.tmp_array: 40 constants read at run-time
    // indices, which fit only with each constant loaded at its read
    // (select.rs Pressure::Remat), in either stage.
    ("es100/dynidx.vert", "es100/tmparr_const.frag"),
    ("es100/tmparr_const.vert", "es100/va.frag"),
];

#[test]
fn our_programs_agree_with_the_ir_and_with_mesa() {
    let mut reals = real_pairs();
    assert_eq!(reals.len(), header("real pairs"), "the fixture lists as many real pairs as its header says");
    for (vs, fs) in EXTRA_PAIRS {
        assert!(
            !reals.iter().any(|(a, b)| a == vs && b == fs),
            "{vs} + {fs} is a real pair now; drop it from EXTRA_PAIRS"
        );
        reals.push((vs.to_string(), fs.to_string()));
    }
    let mesa: BTreeMap<(String, String), Pair> =
        parse().into_iter().map(|p| ((p.vs_path.clone(), p.fs_path.clone()), p)).collect();

    let mut front_end = 0usize;
    let mut not_yet: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut other: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut compiled = Vec::new();
    // (a) against the IR
    let (mut agree, mut disagree) = (Vec::new(), Vec::new());
    let mut unmodelled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut not_tried: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // (a) against (c)
    let (mut vs_mesa_agree, mut vs_mesa_disagree, mut vs_mesa_absent) = (Vec::new(), Vec::new(), Vec::new());
    let mut vs_mesa_skipped: Vec<String> = Vec::new();
    let (mut compared_total, mut mutants_caught, mut mutants_none) = (0usize, 0usize, 0usize);
    let mut mutants_survived: Vec<String> = Vec::new();
    let mut mutants_unmeasured: Vec<String> = Vec::new();
    let mut mutants_skipped: Vec<String> = Vec::new();
    // Our texture programs' piece controls: caught, not applicable, other.
    let mut ours_pieces: BTreeMap<&str, (usize, usize, Vec<String>)> = BTreeMap::new();
    let (mut ours_sampled, mut ours_equivalent) = (Vec::new(), Vec::new());
    let mut ours_unmeasured: Vec<String> = Vec::new();
    // Per piece and reason, our pairs where the mutant does not apply.
    let mut ours_not_applicable: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    let (mut ours_ldtmus, mut ours_without_total, mut ours_without_switch) = (0usize, 0usize, Vec::new());
    // Per cube face (+X -X +Y -Y +Z -Z) and per level: how many of our
    // texture pairs read it (the same count as Mesa's, per item).
    let (mut ours_face_pairs, mut ours_level_pairs) = ([0usize; 6], [0usize; 3]);
    for (vs, fs) in reals.iter() {
        let name = format!("{vs} + {fs}");
        let ours = match ours_pair(vs, fs) {
            Ok(p) => p,
            Err(Ours::FrontEnd(w)) => {
                front_end += 1;
                if debug() {
                    println!("{name}: front end: {w}");
                }
                continue;
            }
            Err(Ours::NotYet(w)) => {
                if debug() {
                    println!("{name}: NotYet {w}");
                }
                *not_yet.entry(w).or_default() += 1;
                continue;
            }
            Err(Ours::Other(w)) => {
                other.entry(w).or_default().push(name);
                continue;
            }
        };
        compiled.push(name.clone());
        let seed = seed_of(&name);
        COMPARED.with(|c| c.set(0));
        let (va, ra) = run_pair(&ours, seed);
        // The counted loop's early exit (es300/loop_exit: bounds 0..5 read at
        // run time, a cap of 4096 passes). No value can show it: the unroller
        // guards every pass after a break. Measured 2026-09-24: 276
        // instructions with the exit, 118,862 with it ignored.
        if name == "es300/loop_exit.vert + es300/loop_exit.frag" && matches!(va, Verdict::Agree) {
            let n = RECORD.with(|r| r.borrow().instructions);
            assert!(n <= 1000, "{name}: {n} instructions: the counted loop did not leave by its exit flag");
        }
        // Nested counted loops (es100/loop_nested: bounds 1..3 read at run
        // time, a cap of 4096 passes each). An inner loop must also leave on
        // its outer loops' break flags: a lane whose outer loop has broken
        // can never set the inner flag (the store is guarded). No value can
        // show it. Measured 2026-09-24: 4,199 (FS) and 3,759 (VS)
        // instructions with the outer flags; 953,799 (VS) and past the
        // interpreter's 1,000,000 (FS) without them.
        if name.contains("es100/loop_nested.") && matches!(va, Verdict::Agree) {
            let n = RECORD.with(|r| r.borrow().instructions);
            assert!(n <= 10_000, "{name}: {n} instructions: a nested loop did not leave by its outer loop's flag");
        }
        let rec_a = RECORD.with(|r| r.borrow().clone());
        let ours_ran = matches!(va, Verdict::Agree | Verdict::Disagree(_));
        if matches!(va, Verdict::Agree) {
            let n = COMPARED.with(|c| c.get());
            assert!(n > 0, "{name}: ours agrees having compared nothing");
            compared_total += n;
            // Negative control: our program with one instruction changed in
            // the FS, then in the VS, must stop agreeing.
            for stage in ["fs", "vs"] {
                let Some((what, c, skip)) = control_stage(&ours, stage, &name) else {
                    mutants_none += 1;
                    continue;
                };
                mutants_skipped.extend(skip);
                match c {
                    Control::Caught => mutants_caught += 1,
                    Control::Survived => mutants_survived.push(what),
                    Control::Unmeasured => mutants_unmeasured.push(what),
                }
            }
            // The texture pieces of OUR program (the same four as Mesa's,
            // tmu_mutants), where its own draw performed a TMU look-up.
            if rec_a.tmu_lookups > 0 {
                ours_sampled.push(name.clone());
                for (f, n) in ours_face_pairs.iter_mut().enumerate() {
                    *n += usize::from(rec_a.cube_faces & (1 << f) != 0);
                }
                for (k, n) in ours_level_pairs.iter_mut().enumerate() {
                    *n += usize::from(rec_a.levels & (1 << k) != 0);
                }
                ours_ldtmus += rec_a.ldtmus;
                ours_without_total += rec_a.ldtmus_without_switch;
                if rec_a.ldtmus_without_switch > 0 {
                    ours_without_switch.push(format!("{name}: {} of {}", rec_a.ldtmus_without_switch, rec_a.ldtmus));
                }
                // TMU_UNOBSERVABLE is about Mesa's fixture program (render target
                // 0 alone); ours writes every target and is compared on each.
                for (piece, q) in tmu_mutants(&ours) {
                    if let Some((_, _, why)) = TMU_EQUIVALENT.iter().find(|(src, pc, _)| *fs == *src && *pc == piece) {
                        ours_equivalent.push(format!("{name} {piece}: {why}"));
                        continue;
                    }
                    let e = ours_pieces.entry(piece).or_default();
                    match q.map(|q| control(&ours, &q, &name)) {
                        Ok(Control::Caught) => e.0 += 1,
                        Err(why) => {
                            e.1 += 1;
                            ours_not_applicable.entry((piece, why)).or_default().push(name.clone());
                        }
                        Ok(Control::Unmeasured)
                            if TMU_UNMEASURED.iter().any(|(pair, pc, _)| name == *pair && *pc == piece) =>
                        {
                            ours_unmeasured.push(format!("{name} {piece}"))
                        }
                        Ok(c) => e.2.push(format!("{name}: {c:?}")),
                    }
                }
            }
        }
        match va {
            Verdict::Agree => agree.push(name.clone()),
            Verdict::Disagree(d) => disagree.push(format!("{name}: {d}")),
            Verdict::Unmodelled(w) => unmodelled.entry(w).or_default().push(name.clone()),
            Verdict::NotTried(w) => not_tried.entry(w).or_default().push(name.clone()),
        }
        match mesa.get(&(vs.clone(), fs.clone())) {
            None => vs_mesa_absent.push(name),
            Some(m) => {
                let (vc, rc) = run_pair(m, seed);
                let rec_c = RECORD.with(|r| r.borrow().clone());
                let ran = |v: &Verdict| matches!(v, Verdict::Agree | Verdict::Disagree(_));
                // Both runs must have finished: a run that stopped part way
                // leaves a partial record (a VS but no FS), which is not an
                // output to compare with.
                if !ours_ran || !ran(&vc) || ra != rc {
                    vs_mesa_skipped.push(name);
                } else {
                    match compare_records(&rec_a, &rec_c) {
                        None => vs_mesa_agree.push(name),
                        Some(d) => vs_mesa_disagree.push(format!("{name}: {d}")),
                    }
                }
            }
        }
    }
    let n_un: usize = unmodelled.values().map(Vec::len).sum();
    let n_nt: usize = not_tried.values().map(Vec::len).sum();
    let tried = agree.len() + disagree.len() + n_un;
    let n_other: usize = other.values().map(Vec::len).sum();
    let n_not_yet: usize = not_yet.values().sum();
    println!(
        "our compiler on {} pairs ({} real, {} extra): {front_end} refused by the front end, {n_not_yet} NotYet, \
         {n_other} other refusals, {} compiled",
        reals.len(),
        reals.len() - EXTRA_PAIRS.len(),
        EXTRA_PAIRS.len(),
        compiled.len()
    );
    for (w, n) in &not_yet {
        println!("  NotYet {n} x {w}");
    }
    for (w, ps) in &other {
        println!("  OTHER {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    println!(
        "(a) ours vs (b) the IR: {tried} tried: {} agree, {} disagree, {n_un} unmodelled; {n_nt} not tried",
        agree.len(),
        disagree.len()
    );
    for d in &disagree {
        println!("  DISAGREE {d}");
    }
    for (w, ps) in &unmodelled {
        println!("  unmodelled {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    // The undefined-precision bucket, every pair by name: none of them is
    // agree or disagree, and which pairs they are is pinned below.
    let trig: Vec<&str> =
        unmodelled.get(TRIG_UNDETERMINED).map(|v| v.iter().map(String::as_str).collect()).unwrap_or_default();
    println!("  {} x {TRIG_UNDETERMINED}: {trig:?}", trig.len());
    for (w, ps) in &not_tried {
        println!("  not tried {} x {w}  (e.g. {})", ps.len(), ps[0]);
    }
    println!(
        "(a) ours vs (c) Mesa's: {} agree, {} disagree, {} not compared (either run stopped), {} with no Mesa program",
        vs_mesa_agree.len(),
        vs_mesa_disagree.len(),
        vs_mesa_skipped.len(),
        vs_mesa_absent.len()
    );
    for d in &vs_mesa_disagree {
        println!("  DISAGREE WITH MESA {d}");
    }
    println!("  no Mesa program: {vs_mesa_absent:?}");
    println!("  not compared: {vs_mesa_skipped:?}");
    println!("  compiled: {compiled:?}");
    println!("  values compared, (a) vs (b): {compared_total}");
    println!(
        "  negative control on our programs: {} mutants, {mutants_caught} caught, {} survived, {} unmeasured, {mutants_none} with nothing to mutate",
        mutants_caught + mutants_survived.len() + mutants_unmeasured.len(),
        mutants_survived.len(),
        mutants_unmeasured.len()
    );
    for m in &mutants_survived {
        println!("    survived: {m}");
    }
    for m in &mutants_unmeasured {
        println!("    unmeasured: {m}");
    }
    for m in &mutants_skipped {
        println!("    no draw compared (the next mutant was used): {m}");
    }
    assert_eq!(tried + n_nt, compiled.len());
    assert_eq!(
        vs_mesa_agree.len() + vs_mesa_disagree.len() + vs_mesa_skipped.len() + vs_mesa_absent.len(),
        compiled.len()
    );
    if debug() {
        return;
    }
    assert_eq!(front_end + n_not_yet + n_other + compiled.len(), reals.len());
    assert!(disagree.is_empty(), "{} of our programs compute something other than their IR", disagree.len());
    assert!(vs_mesa_disagree.is_empty(), "{} of our programs differ from Mesa's", vs_mesa_disagree.len());
    assert_eq!(mutants_survived, OUR_SURVIVORS, "the mutants of our code that survived every draw moved");
    assert!(mutants_unmeasured.is_empty(), "a mutant of our code was never compared: {mutants_unmeasured:?}");
    // The populations, pinned (HEAD 10c11d0a with v3d-m5's uncommitted back
    // end of 2026-09-24, which emits QUNIFORM_UNIFORM). They move when the back end compiles more, which is
    // the point: re-derive them then, deliberately.
    // A build that reports ES 2.0 (report-es2, every dEQP-GLES2 online image)
    // refuses the corpus's GLSL ES 3.00 sources in the front end (pp.rs
    // out_of_scope), so fewer pairs are tried there; each build has its own
    // pins, both measured (2026-09-24, origin/main 657eb8cb).
    // 2026-09-24 (frontend3, ES 3 build only): front end 65 -> 64, not yet
    // 147 -> 148. ES 3.00 gl_FragDepth is declared now, so qt3d/grid_300
    // passes the front end and stops in this back end instead (a population
    // change, not a new failure). With v3d-m5's discard commit (rebased on
    // 2fb2d8f2): 45 / 48 compiled; grid_300 stops here on "uniform
    // u_buf.gridFlags of GL type 0x1405".
    // 2026-09-26 (v3d-m5, gl_VertexID, ES 3 build only): not yet 50 -> 46,
    // compiled 206 -> 210, (a) tried 202 -> 206 and agree 191 -> 195: the
    // four es300/vid.vert pairs (vcolor, dynidx, facing, uniloop), each
    // run with the ID row (lane + 7) ahead of the attributes; (c) agree
    // 88 -> 92: all four agree with Mesa's own programs as well; controls
    // compared 43126 -> 44022, 8 new mutants (4 pairs x FS, VS): 7 caught,
    // 1 with nothing to mutate (19 -> 20).
    // 2026-09-26 (v3d-m5, gl_InstanceID, ES 3 build only): not yet 46 -> 37,
    // compiled 210 -> 219: the nine pairs that read gl_InstanceID (the
    // es300/inst pair and eight Qt Quick 3D particle pairs). All nine are
    // compared: (a) 206/195 -> 215/204, (c) 92 -> 93 agree (only inst has a
    // Mesa program), controls 44022/370 -> 46198/388, every mutant caught.
    // Three instrument fixes came with them, each measured: uint uniforms are
    // drawn (1..4; the harness skipped GL type 0x1405); the evaluator judges
    // an undefined division or shift on the lanes the result defines, not on
    // a scalar's spare lanes (eval.rs; 8 pairs were "unsigned division by
    // zero" on block padding); and a vertex shader that indexes an array by
    // gl_VertexID gets IDs inside it (vertex_ids; a mutant on the sprite
    // particles' texcoord survived on out-of-bounds corners).
    // 2026-09-26 (v3d-m5, flat varyings, ES 3 build only): not yet 37 -> 28,
    // compiled 219 -> 228 (es300/flatlast and eight particle pairs; eight
    // more flat ones stop at gl_FragData[n > 0], 10 -> 18). (a) 224 tried:
    // 209 agree, 0 disagree, 15 unmodelled, of which 4 are the new
    // TRIG_UNDETERMINED bucket (particles _21 _38 _73 _78, whose qt_rand
    // hash amplifies sin's reduction error; ES 3.00 4.5.1 leaves trig
    // precision undefined). (c) 93 -> 94 (flatlast agrees with Mesa too).
    // Controls 47478 compared, 398 caught. A flat input is fed as bits.
    // 2026-09-26 (v3d-m5, multiple render targets, ES 3 build only): not
    // yet 24 -> 6, compiled 232 -> 250 (the 18 pairs that write an output
    // past location 0), (a) 242 tried / 222 agree / 0 disagree / 20
    // unmodelled (the trig bucket 4 -> 8, all qt_rand; lightmapuvraster_300
    // a NaN), (c) 95 agree (clear_mrt_300 agrees with Mesa on RT 0, the one
    // Mesa's fixture program writes), controls 52342 compared, 423 of 423
    // caught, level-0 readers 104, LDTMUs 748, texture pairs 106. The FS
    // comparison now reads each RT from Mesa's TLB config byte, and a
    // mutant whose difference lands in the trig bucket on a draw where the
    // unmutated program agreed counts as caught (it is told apart from the
    // program; four OIT mutants "survived" before).
    // 2026-09-26 (v3d-m5, derivatives, both builds): not yet -4, compiled +4
    // (the Qt wireframe pairs; grid_300 stops at gl_FragDepth), and all four
    // "not tried": the evaluator has no derivatives and the interpreter
    // stops at FDX (the quad lane layout is not modelled), so they are the
    // board's to measure. No Mesa program for them.
    // 2026-09-26 (v3d-m5, look-ups in uniform-branch arms, ES 3 build): (a)
    // 223 -> 224 agree, 20 -> 19 unmodelled: lightmapuvraster_300's NaN
    // (a normalize in the arm its uniform flag leaves untaken) is no longer
    // computed, as its three `if (flag) { texture(...) }` are branches now;
    // it agrees with Mesa too ((c) 96 -> 97).
    // 2026-09-30 (v3d/loops-regression, both builds): +3 pairs, all
    // compiled: es100/loop_uniform (one for loop, uniform bound, FS),
    // loop_uniform.dowhile (one do-while, uniform bound, VS), dEQP's
    // shaders.loops basic cases, and ret_dynloop_never (dEQP
    // return_in_dynamic_loop_never_fragment). All three disagreed with the IR before the
    // loop end's copies became one parallel copy (select.rs phi_copies).
    // 2026-10-04 (work/online-only, ES 3 build): es300/texsize.frag's
    // precision fix moves it from the front end's refusals to NotYet
    // ("textureSize of a 3D or array sampler", the V3D's own gap).
    // 2026-11-03 (texelFetch / offsets, ES 3 build only): NotYet 4 -> 3,
    // compiled 221 -> 222: gltest/isamp.frag (texelFetch on an isampler2D)
    // compiles. The evaluator samples only a float 2D or cube texture, so
    // the pair is not tried (5 -> 6) and not compared with Mesa's program
    // (15 -> 16); nothing else moves (the 192 pairs compiled before keep
    // their words: chain.rs compiled_corpus_words_are_pinned).
    // 2026-11-07 (2D-array and 3D look-ups and their Mesa pins, ES 3 build
    // only; the ES 2 build refuses the new sources in the front end, 70 ->
    // 72, and keeps its other pins): the fixture carries two more real
    // pairs (sim_fixture.py EXTRA_REAL: es300/cube.vert + texfetch.frag,
    // texoffset.frag), 271 -> 273; NotYet 3 -> 0, compiled 222 -> 227:
    // es300/array.frag, texsize.frag, vol.frag, texfetch.frag and
    // texoffset.frag. All five are tried and agree with the IR (216/215 ->
    // 221/220; the harness binds a 2D array of TEXTURE_LAYERS layers or a
    // 3D texture that deep to a sampler of that kind, the evaluator and the
    // interpreter sample both through texref, and vol.frag's zz, array.frag's
    // layer and pos and texfetch.frag's lvl are kept inside the texture:
    // UNIFORM_OVERRIDES, ATTRIBUTE_SCALES) and with Mesa's programs (177 ->
    // 182): the 2D-array and 3D look-ups, their textureSize, texelFetch,
    // textureOffset and textureLodOffset are pinned against Mesa's own code
    // on the same draws. gltest/isamp.frag and usamp.frag (integer samplers)
    // stay not tried (the evaluator samples float textures); not tried
    // 9 -> 6, not compared 19 -> 16.
    let es2 = cfg!(feature = "report-es2");
    assert_eq!(
        (reals.len(), front_end, n_not_yet, n_other, compiled.len()),
        if es2 { (273, 72, 0, 2, 199) } else { (273, 44, 0, 2, 227) },
        "our compiler's coverage moved; re-derive the pins"
    );
    assert_eq!(
        (tried, agree.len(), n_un, n_nt),
        if es2 { (197, 197, 0, 2) } else { (221, 220, 1, 6) },
        "(a) vs (b) moved"
    );
    // The pairs whose output the language does not fix (a pseudo-random
    // fract(sin(dot(co, k)) * 43758.5)): none since the Qt particle pairs
    // left (#1509). A pair entering this bucket is re-measured, never
    // re-pinned on sight.
    let trig_want: &[&str] = &[];
    let mut trig_sorted = trig.clone();
    trig_sorted.sort_unstable();
    assert_eq!(trig_sorted, trig_want, "the undefined-precision trig bucket moved");
    assert_eq!(
        (vs_mesa_agree.len(), vs_mesa_skipped.len(), vs_mesa_absent.len()),
        if es2 { (160, 10, 29) } else { (182, 16, 29) },
        "(a) vs (c) moved"
    );
    assert_eq!(
        (compared_total, mutants_caught, mutants_none),
        /* 2026-11-30 (plan #419 noise-fix2): one mutant fewer caught in
         * each build, es100/xlink's vertex shader (OUR_SURVIVORS). */
        if es2 { (44_182, 364, 27) } else { (49_526, 407, 30) },
        "the controls moved"
    );
    // A mutant no draw could compare is a blind spot, so each pair that has
    // any is listed with its count and the measured reason, and anything else
    // fails: another pair's skip, or a count that moved.
    for m in &mutants_skipped {
        assert!(
            MUTANTS_SKIPPED.iter().any(|(pair, _, _)| m.starts_with(pair)),
            "a mutant of our code no draw could compare: {m}"
        );
    }
    for (pair, n, why) in MUTANTS_SKIPPED {
        let got = mutants_skipped.iter().filter(|m| m.starts_with(pair)).count();
        assert_eq!(got, *n, "{pair}: mutants no draw could compare moved ({why})");
    }
    // Our texture programs: each piece caught by a disagreement, as on Mesa's.
    println!("  our pairs that sampled a texture: {} {ours_sampled:?}", ours_sampled.len());
    println!(
        "  our pairs that read each cube face (+X -X +Y -Y +Z -Z): {ours_face_pairs:?}; each level (0 1 2): {ours_level_pairs:?}"
    );
    // Pinned (measured 2026-10-25): every cube face, -X included, is read by
    // an agreeing pair of ours -- es100/cubebias and cubelod, es300/cube* --
    // and level 1 by cubelod (an explicit level, TMUSLOD / P2
    // disable_autolod); level 2 by none, so the level choice past the first
    // mipmap is pinned by texref's C fixture alone. (The Qt cube programs
    // were the readers of -X until #1509; the own es300/cube sources took
    // over once the fixture could pair them.) A change that stops our cube
    // code reaching a face, or reaching it with the right values, moves this.
    assert_eq!(
        (ours_face_pairs, ours_level_pairs),
        if es2 { ([4, 2, 4, 4, 3, 3], [49, 1, 0]) } else { ([6, 2, 6, 6, 5, 5], [57, 1, 0]) },
        "the cube faces and levels our agreeing pairs read moved"
    );
    println!(
        "  their LDTMUs: {ours_ldtmus}; pairs reading with no switch since the request: {} {ours_without_switch:?}",
        ours_without_switch.len()
    );
    // Pinned. Since e1165634 our code switches threads between a request
    // and its LDTMUs, as Mesa does; without the switch the board hung
    // (sim::NO_SWITCH_HANG), and the interpreter now refuses such a read in
    // a threaded program, so the last two numbers can only move with one
    // thread. Measured 2026-10-25 (602 / 192 while the Qt pairs were in the
    // fixture, until #1509).
    assert_eq!(
        (ours_ldtmus, ours_without_total, ours_without_switch.len()),
        if es2 { (124, 0, 0) } else { (150, 0, 0) },
        "our LDTMUs read with no switch since their request moved: {ours_without_switch:?}"
    );
    for (piece, (c, na, other)) in &ours_pieces {
        println!("  our texture piece {piece}: {c} caught, {na} not applicable, {} not caught {other:?}", other.len());
    }
    for u in &ours_equivalent {
        println!("  our texture piece not counted: {u}");
    }
    for u in &ours_unmeasured {
        println!("  our texture piece unmeasured: {u}");
    }
    for ((piece, why), names) in &ours_not_applicable {
        println!("  our texture piece {piece} not applicable: {why}: {} {names:?}", names.len());
    }
    // Every TMU_UNMEASURED entry is reached, and unmeasured: one that
    // becomes measurable is caught or survives, and leaves the list.
    assert_eq!(
        ours_unmeasured.len(),
        // GLSL ES 3.00 pairs are not compiled by a report-es2 build.
        TMU_UNMEASURED.iter().filter(|(pair, _, _)| !(es2 && pair.starts_with("es300/"))).count(),
        "our texture pieces no draw compares moved: {ours_unmeasured:?}"
    );
    assert!(
        ours_pieces.values().all(|(_, _, o)| o.is_empty()),
        "a texture piece of our code was not caught: {ours_pieces:?}"
    );
    let ours_counts: Vec<(&str, usize, usize)> = ours_pieces.iter().map(|(k, (c, na, _))| (*k, *c, *na)).collect();
    // Pinned, measured 2026-10-24 (108 / 76 while the Qt pairs were in the
    // fixture, until #1509).
    // 2026-11-07: es300/array.frag, vol.frag, texfetch.frag and texoffset.frag
    // sample (54 -> 58), like Mesa's.
    assert_eq!(ours_sampled.len(), if es2 { 50 } else { 58 }, "our texture pairs moved: {ours_sampled:?}");
    // TMU_EQUIVALENT's entries, ES 3.00: es300/idxtex's s == t, reached by
    // ours since its vertex shader's textureLod compiles; es300/vol's two
    // look-ups of one texel (Mesa's first two LDTMUs; ours are caught, but
    // the entry is keyed by the source and counts for both).
    assert_eq!(
        ours_equivalent.iter().map(|e| e.split(':').next().unwrap_or("")).collect::<Vec<_>>(),
        if es2 {
            Vec::<&str>::new()
        } else {
            std::vec![
                "es300/cube.vert + es300/vol.frag LDTMU destinations",
                "es300/idxtex.vert + es300/idxtex.frag TMUT <-> TMUS sources"
            ]
        },
        "our texture pieces a draw cannot tell apart moved"
    );
    /* Measured 2026-10-24 (the Qt pairs left the fixture with #1509). The
     * LDTMU trades not applicable are pairs with one LDTMU. 2026-11-07:
     * array.frag, vol.frag, texfetch.frag and texoffset.frag sample (+4 on
     * P0 and P1, +3 LDTMU trades with vol.frag's TMU_EQUIVALENT; vol.frag's
     * TMUR trade, a 3D look-up's r, is caught, +1; texfetch's TMUB and
     * texoffset's TMUS trades are TMU_UNMEASURED). 2026-11-27 (chain.rs
     * `PAIRING`, plan #419 sched-pair; ES 3 build): the two
     * vtex_struct_sampler TMUB trades are caught (+2, they left
     * TMU_UNMEASURED), and three LDTMU trades are not applicable where the
     * new register choice gives them nothing to trade (femtovg's
     * fill_color.glyph: a destination is written between the two LDTMUs;
     * fill_image_gradient.glyph and its nodiscard form: the second
     * destination's old value is read before the second LDTMU).
     * 2026-11-30 (order.rs `reorder_before`, plan #419 noise-fix2; both
     * builds): two more LDTMU trades are not applicable for that last
     * reason, femtovg's fill_image_gradient and its nodiscard form. */
    assert_eq!(
        ours_counts,
        if es2 {
            [
                ("LDTMU destinations", 44, 6),
                ("P0 texture index", 50, 0),
                ("P1 output type", 50, 0),
                ("TMUT <-> TMUB sources", 5, 45),
                ("TMUT <-> TMUR sources", 5, 45),
                ("TMUT <-> TMUS sources", 28, 21),
            ]
        } else {
            [
                ("LDTMU destinations", 50, 7),
                ("P0 texture index", 58, 0),
                ("P1 output type", 58, 0),
                ("TMUT <-> TMUB sources", 7, 50),
                ("TMUT <-> TMUR sources", 8, 50),
                ("TMUT <-> TMUS sources", 32, 22),
            ]
        },
        "our texture piece controls moved"
    );
}

/// The pairs whose mutants of our code no draw can compare: (pair, count,
/// why). Each entry was established by printing every control draw's verdict,
/// never assumed.
// A new blind spot is added here with its count and its measured reason.
const MUTANTS_SKIPPED: &[(&str, usize, &str)] = &[
    (
        "es300/flatlast.vert + es300/flatlast.frag",
        /* GLSL ES 3.00: not compiled by a report-es2 build */
        if cfg!(feature = "report-es2") { 0 } else { 1 },
        "the VS's first mutant reads col.a as its low f16 half, so uint(col.a * 4.0 + 0.5) converts a negative \
         float or a NaN, undefined in ES 3.00, and the interpreter stops every draw (Ftouz out of the u32 range, \
         or a NaN operand; measured 2026-09-26); the next mutant is caught",
    ),
    (
        "es300/cube.vert + es300/array.frag",
        if cfg!(feature = "report-es2") { 0 } else { 1 },
        "the FS's first mutant reads v_xy as its low f16 half in uv = v_xy * 0.5 + 0.5, so the texelFetch at \
         int(uv * textureSize) names a texel outside the 5x5 harness level on every draw, undefined in GL ES \
         3.0 8.8 and refused by the interpreter (measured 2026-11-07); the next mutant is caught",
    ),
];

/// Our instruction counts, pinned, beside Mesa's for the same pairs (the
/// fixture's programs): the compiler-performance work (docs, "Code size
/// against Mesa") must lower these and never raise them. Every femtovg
/// fragment program is pinned by name (the Slint cluster's shaders: the
/// FillImage ones are the backdrop's and the rings', 9.2-9.5 ns/px on the
/// Pi 4); the totals cover every pair both compilers compile, per build.
/// A change is a deliberate re-pin with the reason, never a silent one.
#[test]
fn our_instruction_counts_are_pinned() {
    let es2 = cfg!(feature = "report-es2");
    let (mut ours_t, mut mesa_t, mut n) = ([0usize; 3], [0usize; 3], 0usize);
    let mut femtovg: Vec<(String, usize, usize)> = Vec::new();
    for m in parse() {
        let Ok(o) = ours_pair(&m.vs_path, &m.fs_path) else { continue };
        n += 1;
        for (k, (a, b)) in [(&o.fs, &m.fs), (&o.vs, &m.vs), (&o.cs, &m.cs)].into_iter().enumerate() {
            ours_t[k] += a.code.len();
            mesa_t[k] += b.code.len();
        }
        if m.fs_path.starts_with("femtovg/") {
            let f = m.fs_path.trim_start_matches("femtovg/").to_string();
            femtovg.push((f, o.fs.code.len(), m.fs.code.len()));
        }
    }
    femtovg.sort();
    println!("our instruction counts on {n} pairs (fs, vs, cs): ours {ours_t:?}, Mesa {mesa_t:?}");
    for (f, o, m) in &femtovg {
        println!("  femtovg/{f}: fs ours {o}, Mesa {m} ({:.2}x)", *o as f64 / *m as f64);
    }
    let got: Vec<(&str, usize)> = femtovg.iter().map(|(f, o, _)| (f.as_str(), *o)).collect();
    assert_eq!(got, FEMTOVG_FS_COUNTS, "a femtovg fragment program's length moved: re-pin with the reason");
    assert_eq!((n, ours_t), if es2 { OURS_TOTALS_ES2 } else { OURS_TOTALS }, "our instruction totals moved");
}

/// Loop exits taken by two branches in a row: in a counted loop's body,
/// two forward branches with the same target and no other branch between
/// them (the loop's own test, then a uniform `break`, each with its own
/// three delay slots), where Mesa merges the two terminators into one if
/// (nir_opt_loop.c opt_loop_merge_terminators :649-712). Counted over every
/// pair we compile, per stage, the programs printed by name. 4 before step
/// (p) in both builds (femtovg filter_image and its nodiscard form, es100
/// deadloop and loopcarry); 0 since select.rs merge_exits.
#[test]
fn back_to_back_loop_exits_are_counted() {
    let mut pairs_found: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (vs, fs) in real_pairs() {
        let mut mem = vec![0u8; 16 << 20];
        let a = Arena::new(&mut mem);
        let (Ok(fsl), Ok(vsl)) = (compile(&a, sema::Stage::Fragment, &fs), compile(&a, sema::Stage::Vertex, &vs))
        else {
            continue;
        };
        let Ok(prog) = compile_program(&vsl.module, &fsl.module, Prim::Triangles, TARGET, &a) else { continue };
        for (st, c) in [("fs", &prog.fs.code), ("vs", &prog.vs.code), ("cs", &prog.cs.code)] {
            let mut n = 0;
            for &(edge, head) in c.back_edges {
                let mut fwd: Vec<(u32, u32)> =
                    c.fwd_branches.iter().copied().filter(|&(b, _)| b >= head && b < edge).collect();
                fwd.sort_unstable();
                n += fwd.windows(2).filter(|w| w[0].1 == w[1].1).count();
            }
            if n > 0 {
                total += n;
                pairs_found.push(format!("{vs} + {fs} {st}: {n}"));
            }
        }
    }
    println!("back-to-back loop exits: {total}");
    for p in &pairs_found {
        println!("  two exits in a row: {p}");
    }
    assert_eq!(total, 0, "two exits in a row, not merged: {pairs_found:#?}");
}

/// How often sched.rs hoist's 32-word window stops a move short of an
/// earlier legal word (Scheduled::window_cuts), against the moves hoist
/// makes (Scheduled::hoists), over every pair we compile, per stage. The
/// allocator's register choice (alloc.rs, step (l)) plans a move back to
/// `earliest` by operation index; a cut is where the window, not a
/// register, ended it. Measured 2026-09-29 (step (o), 68a83016): 292 cuts in
/// the ES 3 build (fs 73, vs 88, cs 131) in 19 programs, printed by name
/// (the Qt particle vertex shaders, es100 varyings15, femtovg's conic
/// gradients 4-5 each); the window removed, they cost one word in all
/// (es300 divnest 131 -> 130, ES 3 only; no executed run moves) and 37%
/// more test time, so the window stays. Since the Qt pairs left the fixture
/// (#1509, 2026-10-24): 51 cuts, all in fragment shaders. 2026-11-03,
/// texelFetch (TMUSF), ES 3 build: gltest/isamp.frag compiles and adds its
/// hoists (fs 5, vs 2, cs 6, no cut); the pairs compiled before keep theirs.
/// 2026-11-07, 2D-array and 3D look-ups, ES 3 build: es300/array.frag,
/// texsize.frag and vol.frag add theirs (fs 7, vs 2, cs 18, no cut), and
/// the fixture's two EXTRA_REAL pairs (texfetch.frag, texoffset.frag) vs 4
/// and cs 12 (their fragment shaders hoist nothing). 2026-11-27 (chain.rs
/// `PAIRING`, plan #419 sched-pair): where the packing of the list order
/// allocated again is kept, the order already has the operations where
/// hoist would move them, so fewer moves and fewer cuts are counted
/// ([1153, 2412, 260] with 59 cuts -> [880, 2365, 226] with 12; ES 2 build
/// [1074, 2227, 166] with 48 -> [817, 2192, 222] with 1). Plan #419
/// noise-fix1 (select.rs `step_compare`: step() is one comparison and a
/// select): fs hoists 880 -> 875, ES 2 build 817 -> 812. Plan #419
/// noise-fix2 (order.rs `reorder_before`: where the packing of an order
/// made before allocation is kept, a vertex or coordinate shader's loads
/// are already beside their readers, so hoist moves far fewer):
/// [875, 2365, 226] with 12 cuts -> [984, 1078, 56] with 23; ES 2 build
/// [812, 2192, 222] with 1 -> [917, 890, 56] with 3. 2026-12-07, #7104:
/// the fragment programs that lose a kept loop's dead copies
/// (our_instruction_counts_are_pinned) hoist fs 984 -> 985 with one cut
/// fewer (14 -> 13) in the ES 3 build; the ES 2 build's counts do not move.
/// Pinned: a change to hoist or to what reaches it moves these.
#[test]
fn the_hoist_windows_cuts_are_counted() {
    let es2 = cfg!(feature = "report-es2");
    let (mut hoists, mut cuts) = ([0u32; 3], [0u32; 3]);
    let mut cut_programs: Vec<String> = Vec::new();
    for (vs, fs) in real_pairs() {
        let mut mem = vec![0u8; 16 << 20];
        let a = Arena::new(&mut mem);
        let (Ok(fsl), Ok(vsl)) = (compile(&a, sema::Stage::Fragment, &fs), compile(&a, sema::Stage::Vertex, &vs))
        else {
            continue;
        };
        let Ok(prog) = compile_program(&vsl.module, &fsl.module, Prim::Triangles, TARGET, &a) else { continue };
        for (k, (st, c)) in
            [("fs", &prog.fs.code), ("vs", &prog.vs.code), ("cs", &prog.cs.code)].into_iter().enumerate()
        {
            hoists[k] += c.hoists;
            cuts[k] += c.window_cuts;
            if c.window_cuts > 0 {
                cut_programs.push(format!("{vs} + {fs} {st}: {} of {} hoists", c.window_cuts, c.hoists));
            }
        }
    }
    println!("hoists (fs, vs, cs): {hoists:?}; cut by the window: {cuts:?}");
    for p in &cut_programs {
        println!("  window cut: {p}");
    }
    assert_eq!(
        (hoists, cuts),
        if es2 { ([917, 890, 56], [3, 0, 0]) } else { ([985, 1078, 56], [13, 9, 0]) },
        "the hoist counts moved"
    );
}

/// Executed fragment-shader instructions per femtovg pair, ours and
/// Mesa's, in the interpreter: what a fragment costs, which the program
/// length does not say once a branch skips code. Two scenarios set the
/// uniforms that choose femtovg's paths (the rest are the pair's usual
/// random draw): "cluster" is the Slint cluster's trace (scissorRadius 0,
/// texType 0; records/pi4/glcount_c510dbae_trace_frame300.txt), "rounded"
/// takes scissorMask's rounded-rectangle arm (scissorRadius 1). Every run
/// must agree with the IR, or its count means nothing; a pair that does not
/// is a failure here, not a skipped row. Ours are pinned; a change is a
/// deliberate re-pin with the reason.
#[test]
fn executed_instruction_counts_are_pinned() {
    let scenarios: [(&str, [ScenarioValue; 2]); 2] = [
        ("cluster", [("frag", 12, 3, 0f32.to_bits()), ("frag", 10, 2, 0f32.to_bits())]),
        ("rounded", [("frag", 12, 3, 1f32.to_bits()), ("frag", 10, 2, 0f32.to_bits())]),
    ];
    let mut rows: Vec<(String, usize, usize)> = Vec::new();
    let mut not_agreeing: Vec<String> = Vec::new();
    for (scenario, set) in scenarios {
        SCENARIO.with(|s| *s.borrow_mut() = set.to_vec());
        for m in parse().into_iter().filter(|m| m.fs_path.starts_with("femtovg/") && !m.ours) {
            let name = format!("{} + {}", m.vs_path, m.fs_path);
            let Ok(o) = ours_pair(&m.vs_path, &m.fs_path) else {
                not_agreeing.push(format!("{scenario} {name}: ours does not compile"));
                continue;
            };
            let mut n = [0usize; 2];
            for (k, p) in [&o, &m].into_iter().enumerate() {
                let (v, _) = run_pair(p, seed_of(&name));
                let why = match v {
                    Verdict::Agree => None,
                    Verdict::Disagree(w) => Some(format!("disagrees: {w}")),
                    Verdict::Unmodelled(w) => Some(format!("unmodelled: {w}")),
                    Verdict::NotTried(w) => Some(format!("not tried: {w}")),
                };
                if let Some(w) = why {
                    not_agreeing.push(format!("{scenario} {name} ({}): {w}", who(p)));
                }
                n[k] = RECORD.with(|r| r.borrow().fs_instructions);
            }
            let f = m.fs_path.trim_start_matches("femtovg/");
            rows.push((format!("{scenario} {f}"), n[0], n[1]));
        }
    }
    SCENARIO.with(|s| s.borrow_mut().clear());
    rows.sort();
    let (mut ours_t, mut mesa_t) = (0usize, 0usize);
    for (f, o, m) in &rows {
        println!("  executed {f}: fs ours {o}, Mesa {m} ({:.2}x)", *o as f64 / *m as f64);
        ours_t += o;
        mesa_t += m;
    }
    println!("executed fs instructions, {} runs: ours {ours_t}, Mesa {mesa_t}", rows.len());
    assert_eq!(not_agreeing, Vec::<String>::new(), "every counted run agrees with the IR");
    assert_eq!(rows.len(), 2 * FEMTOVG_FS_COUNTS.len(), "every femtovg pair, in both scenarios");
    let got: Vec<(&str, usize)> = rows.iter().map(|(f, o, _)| (f.as_str(), *o)).collect();
    assert_eq!(got, EXECUTED_FS_COUNTS, "a femtovg fragment's executed count moved: re-pin with the reason");
}

/// Our executed fragment instructions per femtovg pair and scenario
/// ([`executed_instruction_counts_are_pinned`]). Measured 2026-09-26 on
/// a0b4b403, both builds (ours 16962 over the 58 runs; cluster
/// fill_image.nodiscard 104); since the uniform branch round scissorMask's
/// arms (60b90e4a: 16516; 85); after one word per varying (e3f7e123:
/// 16360; 82); after the scheduler's hoist (edb7728a: 15182; 80); since
/// round-robin loads and x + 0.0 (7a7c2b89: 15168; 79); after the arms'
/// common work before the branch (690d3c9a: 15062; 79); after plain
/// ldunif into r5 (2f4e8ea3: 14922; 76); after a Copy's source written
/// into its destination register (30922372: 14898; 75); since abs() from a
/// select's result (777064fa: 14874; 75); after no r5 right after the
/// varyings (e417b782: 14836; 75); after the list scheduler's order
/// (order.rs, 26eca726: 14494; 74); after a counted loop leaves on its
/// uniform break (unroll.rs, 17347264: filter_image 2289 -> 156, Mesa 65;
/// 5962; 74); after a kept loop's uniform break guard is a branch and its
/// pass-start guard is gone (prepare.rs uniform_locals,
/// clear_at_pass_start, 54759e30: filter_image 156 -> 143; 5910; 74);
/// since a uniform `if` with a look-up in an arm is a branch (prepare.rs
/// arms_cost, select.rs last_thrsw, alloc.rs holes: filter_image 143 ->
/// 110, nodiscard 132 -> 99; 5778; 74); since a kept loop's uniform
/// `break` is a branch to its exit (prepare.rs uniform_break, SOp::LoopBreak:
/// filter_image 110 -> 74, nodiscard 99 -> 63: the pass that breaks jumps
/// out, the guards round the rest of a pass are gone and the back edge
/// tests the counter alone) (5634; 74); since a look-up lane that only
/// FMUL, FADD, FSUB, FMIN or FMAX read is read through their own L/H input
/// unpack with no FMOV (select.rs folded_unpacks, step (f): the glyph
/// programs 1 to 5 fewer, filter_image 74 -> 72, nodiscard 63 -> 61; no
/// row rises) (5564; 74); since a branch takes the words before it that
/// may run in its delay slots (sched.rs branch_back, Mesa's emit_branch,
/// qpu_schedule.c:2445-2502; step (g), with the counter's one `sub c, c, 1`
/// and hoist's flag rule): every rounded run 3 or 4 fewer (the uniform
/// `if`s' slots), the cluster's conic ones 1 fewer, the rest and
/// filter_image 72 (no pass runs) unchanged; no row rises, as below
/// (5486; 72); since a value the scheduler may hoist takes the free
/// register that lets it move furthest (alloc.rs, step (l)): 23 cluster and
/// 25 rounded runs fewer, 1 to 8 each (filter_image 72 -> 68: its prologue),
/// none longer (5311; 68); since a MOV into the register file puts its
/// source there (alloc.rs), a loop's uniforms defined before it are loaded
/// before its head (select.rs) and a conditional branch's flag push ranks
/// above work its delay slots can take (order.rs; step (m)): filter_image
/// 68 -> 62 (its prologue), fill_color 45 -> 44, none longer
/// (5271; 62); since the loop's test and a break take one branch
/// (select.rs merge_exits, step (p)): filter_image 62 -> 58 and nodiscard
/// 53 -> 49 (its path out at once), none longer (5255; 58); since the
/// chain keeps the shorter of that packing and the one with the
/// accumulators kept for short-lived values, allocated again on the list
/// order (chain.rs `PAIRING`, plan #419 sched-pair, 2026-11-27): 58 of the
/// 70 runs 1 to 11 fewer, none longer (the 70 pinned here 5997 -> 5674;
/// filter_image 58, its nodiscard form 49 -> 47); since a B2f of a
/// comparison, or of a Bnot of one (step()), pushes the comparison's flag
/// itself and selects 1.0 or 0.0 (select.rs `step_compare`, plan #419
/// noise-fix1): the 20 conic runs 2 or 3 fewer (5674 -> 5628), the rest
/// unchanged; since the chain also keeps a shorter packing allocated on a
/// list order made before allocation (order.rs `reorder_before`, plan #419
/// noise-fix2): 42 of the 70 runs fewer, none longer (5628 -> 5450;
/// filter_image 58 -> 57, its nodiscard form 47). Mesa's
/// for the same runs, printed by the test:
/// cluster fill_image.nodiscard 68, rounded 78; filter_image 65 (ours 2574
/// on a0b4b403, when the counted loop always ran its 25 passes: the
/// unroller gave no exit flag for a constant head test; since unroll.rs's
/// early exit it leaves at the break, as Mesa does). Totals ours 16962 on
/// a0b4b403, Mesa 5216 over the 58 runs.
const EXECUTED_FS_COUNTS: &[(&str, usize)] = &[
    ("cluster fill_color.frag", 42),
    ("cluster fill_color.glyph.frag", 66),
    ("cluster fill_color.glyph.nodiscard.frag", 58),
    ("cluster fill_color.nodiscard.frag", 39),
    ("cluster fill_color.nodiscard.noscissor.frag", 16),
    ("cluster fill_gradient.frag", 79),
    ("cluster fill_gradient.glyph.frag", 103),
    ("cluster fill_gradient.glyph.nodiscard.frag", 96),
    ("cluster fill_gradient.nodiscard.frag", 77),
    ("cluster fill_gradient.nodiscard.noscissor.frag", 55),
    ("cluster fill_gradient_conic.frag", 104),
    ("cluster fill_gradient_conic.glyph.frag", 125),
    ("cluster fill_gradient_conic.glyph.nodiscard.frag", 123),
    ("cluster fill_gradient_conic.nodiscard.frag", 102),
    ("cluster fill_gradient_conic.nodiscard.noscissor.frag", 80),
    ("cluster fill_image.frag", 67),
    ("cluster fill_image.glyph.frag", 91),
    ("cluster fill_image.glyph.nodiscard.frag", 84),
    ("cluster fill_image.nodiscard.frag", 66),
    ("cluster fill_image.nodiscard.noscissor.frag", 45),
    ("cluster fill_image_gradient.frag", 77),
    ("cluster fill_image_gradient.glyph.frag", 103),
    ("cluster fill_image_gradient.glyph.nodiscard.frag", 97),
    ("cluster fill_image_gradient.nodiscard.frag", 76),
    ("cluster fill_image_gradient.nodiscard.noscissor.frag", 56),
    ("cluster fill_image_gradient_conic.frag", 103),
    ("cluster fill_image_gradient_conic.glyph.frag", 128),
    ("cluster fill_image_gradient_conic.glyph.nodiscard.frag", 121),
    ("cluster fill_image_gradient_conic.nodiscard.frag", 102),
    ("cluster fill_image_gradient_conic.nodiscard.noscissor.frag", 81),
    ("cluster filter_image.frag", 57),
    ("cluster filter_image.nodiscard.frag", 47),
    ("cluster stencil.frag", 17),
    ("cluster stencil.nodiscard.frag", 8),
    ("cluster texture_copy_unclipped.frag", 26),
    ("rounded fill_color.frag", 51),
    ("rounded fill_color.glyph.frag", 75),
    ("rounded fill_color.glyph.nodiscard.frag", 67),
    ("rounded fill_color.nodiscard.frag", 48),
    ("rounded fill_color.nodiscard.noscissor.frag", 16),
    ("rounded fill_gradient.frag", 88),
    ("rounded fill_gradient.glyph.frag", 112),
    ("rounded fill_gradient.glyph.nodiscard.frag", 105),
    ("rounded fill_gradient.nodiscard.frag", 86),
    ("rounded fill_gradient.nodiscard.noscissor.frag", 55),
    ("rounded fill_gradient_conic.frag", 113),
    ("rounded fill_gradient_conic.glyph.frag", 134),
    ("rounded fill_gradient_conic.glyph.nodiscard.frag", 132),
    ("rounded fill_gradient_conic.nodiscard.frag", 111),
    ("rounded fill_gradient_conic.nodiscard.noscissor.frag", 80),
    ("rounded fill_image.frag", 76),
    ("rounded fill_image.glyph.frag", 100),
    ("rounded fill_image.glyph.nodiscard.frag", 93),
    ("rounded fill_image.nodiscard.frag", 75),
    ("rounded fill_image.nodiscard.noscissor.frag", 45),
    ("rounded fill_image_gradient.frag", 86),
    ("rounded fill_image_gradient.glyph.frag", 112),
    ("rounded fill_image_gradient.glyph.nodiscard.frag", 106),
    ("rounded fill_image_gradient.nodiscard.frag", 85),
    ("rounded fill_image_gradient.nodiscard.noscissor.frag", 56),
    ("rounded fill_image_gradient_conic.frag", 112),
    ("rounded fill_image_gradient_conic.glyph.frag", 137),
    ("rounded fill_image_gradient_conic.glyph.nodiscard.frag", 130),
    ("rounded fill_image_gradient_conic.nodiscard.frag", 111),
    ("rounded fill_image_gradient_conic.nodiscard.noscissor.frag", 81),
    ("rounded filter_image.frag", 57),
    ("rounded filter_image.nodiscard.frag", 47),
    ("rounded stencil.frag", 17),
    ("rounded stencil.nodiscard.frag", 8),
    ("rounded texture_copy_unclipped.frag", 26),
];

/// Our femtovg fragment program lengths (instructions). Measured 2026-09-26
/// on 17c5645a (fill_image 151, fill_color 98, totals [8339, 4072, 3128] /
/// ES2 [7106, 3066, 2486]); after prepare's exact algebraic rewrites
/// (1b07d92d: fill_image 130, fill_color 78, [7635, 3995, 3058]); since
/// common-subexpression reuse (2a728298: fill_image 120, fill_color 75,
/// [7402, 3913, 3058]); since one flag push per condition and no
/// same-register moves (fb0ca9cb: fill_image 115, fill_color 74,
/// [7024, 3901, 3058]); after abs() as the reader's input unpack and
/// max(x, x) as x (7df939df: fill_image 114, fill_color 73,
/// [6895, 3901, 3058]); after the look-up's switch as the last pair and a
/// THRSW merged back onto placed words (a0b4b403: fill_image 107,
/// fill_color 70, [6524, 3898, 3058]); after the uniform branch round
/// scissorMask's arms (60b90e4a: fill_image 124, fill_color 88,
/// [7017, 3898, 3058]; a program is longer by the branch and the work both
/// arms repeat, and executes less, EXECUTED_FS_COUNTS); after one word per
/// varying (ldvary moved back, an ldvary's accumulator round-robin) and
/// textureSize (2c741f3e: fill_image 121, fill_color 85, [7252, 3926,
/// 3082]); after operations hoisted into earlier free units (edb7728a:
/// fill_image 118, fill_color 80, [6884, 3860, 2991]); after uniform loads
/// take accumulators round-robin and x + 0.0 is x (7a7c2b89: fill_image
/// 117, fill_color 80, [6872, 3561, 2884]); after the work both arms of a
/// uniform branch share goes before it and a register-file load is
/// round-robin (690d3c9a: fill_image 108, fill_color 73, [6600, 3551,
/// 2884]); after a fragment shader's short loads take r5 as a plain
/// ldunif (2f4e8ea3: fill_image 105, fill_color 73, [6502, 3551, 2884]);
/// after a Copy that ends its source writes it into the destination's
/// register (30922372: fill_image 104, fill_color 72, [6477, 3551,
/// 2884]); after abs() folds from a select's result too (777064fa:
/// fill_image 104, fill_color 72, [6465, 3551, 2884]); after no r5 for a
/// load right after the varyings (e417b782: fill_image 104, fill_color 71,
/// [6441, 3551, 2884]); after the list scheduler's order, kept where it
/// packs shorter (order.rs, 26eca726: fill_image 102, fill_color 71,
/// [6294, 3522, 2804]); since a counted loop leaves on its uniform break
/// (unroll.rs: filter_image 153 -> 156, the flag test on its back edge),
/// then its uniform break guard a branch and its pass-start guard gone
/// (prepare.rs: filter_image 156 -> 143), then a uniform `if` with a
/// look-up in an arm a branch (filter_image 143 -> 160, nodiscard 132 ->
/// 149: the look-ups' arm, its merges and a new last-switch pair after
/// it; executed 143 -> 110), then a kept loop's uniform `break` a branch
/// to its exit (prepare.rs uniform_break: filter_image 160 -> 119,
/// nodiscard 149 -> 108; executed 110 -> 74 / 99 -> 63), then a pass's two
/// look-ups under one thread switch (select.rs issue_order and
/// Sel::flush_tmu: filter_image 119 -> 117, nodiscard 108 -> 106; the
/// executed pins do not move, their runs take no pass), then a look-up
/// lane that only FMUL, FADD, FSUB, FMIN or FMAX read is read through their
/// own L/H input unpack, with no FMOV (select.rs folded_unpacks, step (f):
/// filter_image 117 -> 106, nodiscard 106 -> 95 (executed with a blur,
/// chain.rs: 63 + 54 -> 61 + 45 a pass), the glyph programs 1 to 5 fewer;
/// fill_image_gradient and its conic form, each with and without discard,
/// 1 MORE: in the gradient arm the uniform FMIN reads now takes the
/// register of the RSQRT -> RECIP chain, so the FMIN no longer fills the
/// SFU gap and a NOP does; no executed pin of theirs moves), then a branch
/// takes the words before it that may run in its delay slots (sched.rs
/// branch_back, Mesa's emit_branch, qpu_schedule.c:2445-2502; step (g), with
/// the counter's one `sub c, c, 1` and hoist's flag rule): every program 3
/// fewer (work in its uniform branches' delay slots), the conic ones 3 or
/// 4, filter_image 106 -> 102 and nodiscard
/// 95 -> 91 (the loop's branches too; executed with a blur, chain.rs: 61 +
/// 45 -> 61 + 41 a pass, Mesa's 41), then a value the scheduler may hoist
/// takes the free register that lets it move furthest (alloc.rs, step (l);
/// it undoes the gradient arm's +1 above): every program but four 1 to 8
/// fewer (fill_image_gradient 113 -> 108, fill_image 99 -> 93, filter_image
/// 102 -> 98; executed 61 + 41 -> 59 + 41), none longer, then step (m)
/// (alloc.rs MOV-source class, select.rs loop-invariant uniforms, order.rs
/// the back edge's push): filter_image 98 -> 91 and nodiscard 89 -> 82
/// (executed with a blur, chain.rs: 53 + 40 a pass, Mesa's 57 + 41), the
/// glyph programs 1 fewer, fill_color 1 fewer, none longer, then step (p)
/// (select.rs merge_exits: the loop's test and the break in one branch):
/// filter_image 91 -> 87 and nodiscard 82 -> 78 (executed with a blur:
/// 49 + 36 a pass), none longer, then the shorter of that packing and
/// the one with the accumulators kept for short-lived values, allocated
/// again on the list order (chain.rs `PAIRING`, plan #419 sched-pair,
/// 2026-11-27): 30 of the 35 programs 1 to 14 fewer (3455 -> 3263 words:
/// fill_color 67 -> 62, fill_image 93 -> 88, fill_image_gradient 108 ->
/// 102, filter_image 87 -> 85 and nodiscard 78 -> 74; executed with a
/// blur, chain.rs: 47 + 34 a pass), none longer, then a B2f of a
/// comparison, or of a Bnot of one (step()), pushes the comparison's flag
/// itself and selects 1.0 or 0.0 (select.rs `step_compare`, plan #419
/// noise-fix1): the 10 conic programs 2 or 3 fewer (3263 -> 3240), none
/// longer, then a shorter packing allocated on a list order made before
/// allocation kept (order.rs `reorder_before`, plan #419 noise-fix2): 21
/// of the 35 programs fewer (3240 -> 3151: fill_gradient 105 -> 99,
/// fill_image 88 -> 87, fill_image_gradient 102 -> 97, filter_image 85 ->
/// 84), none longer, as below.
/// Mesa's
/// for the same programs: fill_image 94, fill_color 67.
const FEMTOVG_FS_COUNTS: &[(&str, usize)] = &[
    ("fill_color.frag", 62),
    ("fill_color.glyph.frag", 86),
    ("fill_color.glyph.nodiscard.frag", 78),
    ("fill_color.nodiscard.frag", 59),
    ("fill_color.nodiscard.noscissor.frag", 16),
    ("fill_gradient.frag", 99),
    ("fill_gradient.glyph.frag", 123),
    ("fill_gradient.glyph.nodiscard.frag", 116),
    ("fill_gradient.nodiscard.frag", 97),
    ("fill_gradient.nodiscard.noscissor.frag", 55),
    ("fill_gradient_conic.frag", 124),
    ("fill_gradient_conic.glyph.frag", 145),
    ("fill_gradient_conic.glyph.nodiscard.frag", 143),
    ("fill_gradient_conic.nodiscard.frag", 122),
    ("fill_gradient_conic.nodiscard.noscissor.frag", 80),
    ("fill_image.frag", 87),
    ("fill_image.glyph.frag", 111),
    ("fill_image.glyph.nodiscard.frag", 104),
    ("fill_image.nodiscard.frag", 86),
    ("fill_image.nodiscard.noscissor.frag", 45),
    ("fill_image_gradient.frag", 97),
    ("fill_image_gradient.glyph.frag", 123),
    ("fill_image_gradient.glyph.nodiscard.frag", 117),
    ("fill_image_gradient.nodiscard.frag", 96),
    ("fill_image_gradient.nodiscard.noscissor.frag", 56),
    ("fill_image_gradient_conic.frag", 123),
    ("fill_image_gradient_conic.glyph.frag", 148),
    ("fill_image_gradient_conic.glyph.nodiscard.frag", 141),
    ("fill_image_gradient_conic.nodiscard.frag", 122),
    ("fill_image_gradient_conic.nodiscard.noscissor.frag", 81),
    ("filter_image.frag", 84),
    ("filter_image.nodiscard.frag", 74),
    ("stencil.frag", 17),
    ("stencil.nodiscard.frag", 8),
    ("texture_copy_unclipped.frag", 26),
];
/// (pairs, [fs, vs, cs] instruction totals), both builds.
/// ES3 build: 103 pairs since textureSize (qt3d/lightmapdilate_300 joins;
/// the totals grew by 419, 28 and 24 to [7252, 3926, 3082]; the femtovg
/// rows did not move), then the scheduler's hoist (edb7728a: [6884, 3860,
/// 2991] / ES2 [5576, 2915, 2360]), then round-robin loads and x + 0.0
/// (7a7c2b89: [6872, 3561, 2884] / ES2 [5568, 2653, 2276]), then the arms'
/// common work before the branch (690d3c9a: [6600, 3551, 2884] / ES2
/// [5297, 2653, 2276]), then plain ldunif into r5 (2f4e8ea3: [6502, 3551,
/// 2884] / ES2 [5212, 2653, 2276]), then the Copy coalescing (30922372:
/// [6477, 3551, 2884] / ES2 [5186, 2653, 2276]), then abs() from a select
/// (777064fa: [6465, 3551, 2884] / ES2 [5174, 2653, 2276]), then no r5
/// right after the varyings (e417b782: [6441, 3551, 2884] / ES2 [5151,
/// 2653, 2276]), then the list scheduler's order (order.rs, 26eca726:
/// [6294, 3522, 2804] / ES2 [5059, 2637, 2204]), then a counted loop
/// leaving on its uniform break (unroll.rs: +14 / +14, the flag test), then
/// a kept loop's uniform break guard a branch and its pass-start guard gone
/// (prepare.rs: [6267, 3522, 2804] / ES2 [5033, 2637, 2204]; per program,
/// fs words / executed on the interpreter: filter_image 156 -> 143, es300
/// dynidx 130 -> 134 / 481 -> 382, uniloop 53 -> 48 / 79 -> 69, deadloop
/// 52 -> 45 / 196 -> 161, loopcarry 53 -> 46 / 53 -> 46), then a uniform
/// `if` with a look-up in an arm a branch ([6340, 3522, 2804] / ES2 [5067,
/// 2637, 2204]; per program, fs words / executed: filter_image 143 -> 160
/// / 143 -> 110, nodiscard 132 -> 149 / 132 -> 99, and, ES 3 only, qt3d
/// lightmapuvraster_300 129 -> 168, which now agrees (executed 112; it was
/// unmodelled on a NaN in an untaken arm); no other program moves), then a
/// kept loop's uniform `break` a branch to its exit (prepare.rs
/// uniform_break, SOp::LoopBreak: [6211, 3522, 2804] / ES2 [4967, 2637,
/// 2204]; per program, fs words: filter_image 160 -> 119, nodiscard 149 ->
/// 108, es100 deadloop 45 -> 36, loopcarry 46 -> 37, and, ES 3 only, es300
/// dynidx 134 -> 112, uniloop 48 -> 41; each a loop whose bound or break is
/// uniform, and all agree with the IR; measured against origin/main
/// 6ced5426 per pair; no other program moves), then independent look-ups
/// of one straight-line stretch under one thread switch (select.rs
/// issue_order and Sel::flush_tmu: [6136, 3522, 2804] / ES2 [4961, 2637,
/// 2204]; per program, fs words: filter_image 119 -> 117, nodiscard 108 ->
/// 106 (a pass's two look-ups), gl_test_es100 texture2 28 -> 26 (its two
/// samplers' look-ups), and, ES 3 only, qt3d lightmapdilate_300 386 -> 317
/// (its nine look-ups, the per-lane `if`s round them flattened, two of 2
/// words to a switch); all agree with the IR;
/// measured against 2951fef9 per pair; no other program moves), then a
/// look-up lane that only FMUL, FADD, FSUB, FMIN or FMAX read is read through
/// their own L/H input unpack, with no FMOV (select.rs folded_unpacks,
/// step (f): [6058, 3522, 2804] / ES2 [4896, 2637, 2204]; per program, fs
/// words, beside the femtovg ones in FEMTOVG_FS_COUNTS: es100 hdrscale
/// 18 -> 14, textured 25 -> 21, gl_test_es100 texture2 26 -> 20, and, ES 3
/// only, es300 hdrsample 21 -> 17, idxtex 32 -> 31, qt3d
/// lightmapuvraster_300 168 -> 161, oitcomposite_weightedblended_300 23 ->
/// 22; all agree with the IR; measured against 6168fbd3 per pair; no
/// other program moves), then a lane every reader of which takes the L/H
/// unpack by encode.rs's table, FCMP, VFPACK, FFLOOR/FCEIL and FMOV now
/// included, has no FMOV (select.rs fold_unpacks, which replaced
/// folded_unpacks, step (h): [6048, 3522, 2804] / ES2 [4892, 2637, 2204];
/// per program, fs words: gl_test_es100 texture 13 -> 11 and compact 13 ->
/// 11 (the colour written straight from the look-up, VFPACK reading .l /
/// .h), and, ES 3 only, es300 cube 27 -> 25, qt3d skyboxcube_300 22 -> 20,
/// skybox_300 29 -> 28, cubeMapToHemisphere_300 31 -> 30; all agree with
/// the IR; measured against 8472118d per pair; no other program moves, no
/// femtovg program either: each of their remaining lane FMOVs feeds a
/// select), then a branch takes the words before it that may run in its
/// delay slots (sched.rs branch_back, Mesa's emit_branch, qpu_schedule.c:
/// 2445-2502), a counted loop counts with one `sub c, c, 1` (select.rs
/// SOp::LoopEnd: the flag push reads c after the Copy) and a flag push is
/// hoisted where no flag use is in between (sched.rs hoist; step (g):
/// [5928, 3522, 2804] / ES2 [4794, 2637, 2204]; per program, fs words,
/// beside the femtovg ones in FEMTOVG_FS_COUNTS (3 or 4 fewer each; the
/// fvgtest cover and discard programs 3 fewer): es100 loopcarry 37 -> 32,
/// deadloop 36 -> 32, and, ES 3 only, qt3d lightmapuvraster_300 161 -> 149,
/// es300 divnest 163 -> 160, dynidx 112 -> 109, uniloop 41 -> 38, divloop
/// 57 -> 56; all agree with the IR; measured against defeaa73 per pair, 35
/// / 30 programs fall; no program rises; vertex shaders have no branch
/// here and do not move); since a value the scheduler may hoist takes the
/// free register that lets it move furthest (alloc.rs, step (l)):
/// [5723, 3287, 2623] / ES2 [4632, 2458, 2055], every stage shorter (idiv
/// 210 -> 201; vertex shaders' uniform loads and SFU results move into
/// earlier words); measured against 5fff6d69 per pair, no program rises;
/// step (m): [5653, 3287, 2623] / ES2 [4599, 2458, 2055] (filter_image -7,
/// qt3d lightmapdilate_300 302 -> 279, es300 divloop 55 -> 52, divnest
/// 135 -> 131, es100 databreak 65 -> 63; per pair against 435e6a94, no
/// program rises); step (p), two loop exits in one branch: [5637, 3287,
/// 2623] / ES2 [4583, 2458, 2055] (filter_image both forms, es100 deadloop
/// and loopcarry 4 fewer each; nothing else moves); the Qt pairs left the
/// fixture (#1509, 2026-10-24): 91 programs [5025, 2781, 2225] / ES2 79
/// [4569, 2370, 1965], the per-program words above of the Qt programs gone
/// with them. 2026-11-03, texelFetch (TMUSF): gltest/isamp.frag compiles,
/// 193 programs [10939, 5537, 4530], the new pair's own words (fs 119, vs
/// 18, cs 21; ES 3 build only); no other program moves. 2026-11-07,
/// 2D-array and 3D look-ups and their textureSize: es300/array.frag,
/// texsize.frag and vol.frag compile, and the fixture carries the two
/// EXTRA_REAL pairs es300/cube.vert + texfetch.frag and texoffset.frag
/// (sim_fixture.py): 198 programs [11063, 5631, 4635], the five pairs' own
/// words (fs 29 + 16 + 29 + 21 + 45, vs 94, cs 105; ES 3 build only); no
/// other program moves (chain.rs compiled_corpus_words_are_pinned).
/// 2026-11-27, the add and mul halves paired through the register choice
/// (plan #419 sched-pair; chain.rs `PAIRING`: the shorter of the packing
/// before and the one with the accumulators kept for short-lived values,
/// a vertex shader's short uniform loads in r5, allocated again on the
/// list order): [10577, 5394, 4369] / ES2 [9384, 4654, 3801], no stage of any
/// program longer (the choice keeps the packing before when it is as
/// short); all agree with the IR. Plan #419 noise-fix1, a B2f of a
/// comparison or of a Bnot of one (step()) one comparison and a select
/// (select.rs `step_compare`): fs 10577 -> 10549 / ES2 9384 -> 9356 (the
/// femtovg conic programs 23 of it), vs and cs unchanged; all agree with
/// the IR. Plan #419 noise-fix2, the shorter of that packing and the ones
/// allocated on a list order made before allocation (order.rs
/// `reorder_before`, chain.rs `shortest_before`: one limit and one round
/// at 4 threads, three limits at 2): [10549, 5394, 4369] -> [10431, 5314,
/// 4279] / ES2 [9356, 4654, 3801] -> [9255, 4577, 3725], no stage of any
/// program longer and none at another thread count; all agree with the IR.
/// 2026-12-07, #7104: a kept loop carries only the local lanes live at its
/// head or after it (prepare.rs counted_loop), and the fragment programs
/// with a kept loop lose the copies of the others: fs 10431 -> 10402, and
/// 9255 -> 9248 in the ES 2 build; no vertex or coordinate total moves.
const OURS_TOTALS: (usize, [usize; 3]) = (198, [10402, 5314, 4279]);
const OURS_TOTALS_ES2: (usize, [usize; 3]) = (170, [9248, 4577, 3725]);

// ---------------------------------------------------------------------------
// Four colour targets (RC14).
// ---------------------------------------------------------------------------

/// Four draw buffers through our compiler and the interpreter: a 16x16 FBO
/// of four colour attachments (4x RGBA8, then 3x RGBA8 + RGBA16F), each
/// cleared to its own colour (glClearBufferfv), and one triangle whose
/// fragment shader writes a different colour to each of `o0`..`o3`, with
/// `backend::HOST_DRAW_TARGETS` = 4 (what DRAW_TARGETS = 4 would report).
/// Every pixel of every attachment is then read back: inside the triangle
/// the output's colour in the attachment's format, outside the clear
/// colour.
///
/// What is real and what is a model. This harness runs QPU programs, not
/// control lists: there is no binner, rasteriser, tile buffer or RCL here
/// (sim.rs models one QPU), so the clear, the coverage and the tile store
/// are the test's model, and no control list is exercised. Real are: our
/// VS and FS (`chain::compile_program`), run on the interpreter; the
/// triangle's edges come from the VS's VPM rows (the scaled x and y, in
/// 1/256 pixel, as the clipper takes them); the colour of each covered
/// pixel of each attachment comes from the FS's TLB writes, routed by the
/// render target number in each write's TLB config (Mesa
/// vir_emit_tlb_color_write, nir_to_vir.c:1953-1984: "7 - rt" in bits
/// 3..5; a config holds until the next TLBU), and narrowed as the tile
/// buffer's internal type would: an RGBA8 target to unorm8 (clamped), an
/// RGBA16F one kept as the f16 written. The expected pixels are computed
/// from the GL colours and the triangle's NDC vertices alone, never from
/// the interpreter.
#[cfg(all(feature = "host-test", not(feature = "report-es2")))] // GLSL ES 3.00 sources
mod four_targets {
    use super::*;
    use std::sync::atomic::Ordering;
    use yakogl::backend;
    use yakogl::shaderc::online::v3d::select::Uniform;

    const VS: &str = "#version 300 es
in vec4 a_pos;
void main() { gl_Position = a_pos; }
";
    /// One program for both cases: the V3D program is not keyed by the
    /// target's float class (select.rs `tlb_config_32b`), so RT 3 writes the
    /// same f16 pair to an RGBA8 and to an RGBA16F target; the out-of-range
    /// channels of `o3` show the one clamped and the other not.
    const FS: &str = "#version 300 es
precision highp float;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
layout(location = 2) out vec4 o2;
layout(location = 3) out vec4 o3;
void main() {
    o0 = vec4(1.0, 0.0, 0.0, 1.0);
    o1 = vec4(0.0, 1.0, 0.0, 1.0);
    o2 = vec4(0.0, 0.0, 0.25, 0.75);
    o3 = vec4(3.25, -0.5, 0.375, 1.0);
}
";
    const OUT: [[f32; 4]; 4] =
        [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 0.25, 0.75], [3.25, -0.5, 0.375, 1.0]];
    const CLEARS: [[f32; 4]; 4] =
        [[0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 1.0, 0.0], [0.25, 0.75, 0.0, 1.0], [0.75, 0.25, 0.25, 0.75]];

    /// The FBO: 16x16, four 4x4 lane blocks a row.
    const W: usize = 16;
    const H: usize = 16;
    /// The viewport transform Mesa's v3d writes for a W x H viewport
    /// (QUNIFORM_VIEWPORT_X/Y_SCALE: half the size times 256, 1/256 pixel
    /// on V3D 4.2); the clipper adds the viewport's centre.
    const VP_X_SCALE: f32 = (W as f32 / 2.0) * 256.0;
    const VP_Y_SCALE: f32 = (H as f32 / 2.0) * 256.0;
    const VP_Z_SCALE: f32 = 0.5;
    const VP_Z_OFFSET: f32 = 0.5;
    /// The triangle, in NDC (w = 1). No pixel centre lies on an edge: in
    /// window coordinates the edges are x = 0.8, y = 0.8 and 8x + 9y =
    /// 128.8, and the centres give 8i + 9j + 8.5, never 128.8; the nearest
    /// is 0.025 pixel away, the VS's 1/256-pixel floor 0.004.
    const TRI: [[f32; 2]; 3] = [[-0.9, -0.9], [0.9, -0.9], [-0.9, 0.7]];

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Format {
        Rgba8,
        Rgba16f,
    }

    /// One pixel of an attachment as glReadPixels returns it for the
    /// format: four unorm8 bytes, or four f16 words.
    fn store(f: Format, c: [f32; 4]) -> [u16; 4] {
        match f {
            Format::Rgba8 => c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u16),
            Format::Rgba16f => c.map(sim::f32_to_half),
        }
    }

    /// The same from the TLB's f16 words: the tile buffer narrows them to
    /// the target's internal type.
    fn store_f16(f: Format, h: [u16; 4]) -> [u16; 4] {
        match f {
            Format::Rgba8 => h.map(|x| (sim::half_to_f32(x).clamp(0.0, 1.0) * 255.0).round() as u16),
            Format::Rgba16f => h,
        }
    }

    fn edge_test(v: [(f64, f64); 3], p: (f64, f64)) -> bool {
        let e = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let (e0, e1, e2) = (e(v[0], v[1]), e(v[1], v[2]), e(v[2], v[0]));
        (e0 > 0.0 && e1 > 0.0 && e2 > 0.0) || (e0 < 0.0 && e1 < 0.0 && e2 < 0.0)
    }

    /// Whether the centre of pixel (i, j) is inside [`TRI`], from the NDC
    /// vertices alone (the expected side).
    fn inside_ndc(i: usize, j: usize) -> bool {
        let v = TRI.map(|[x, y]| ((x as f64 + 1.0) * W as f64 / 2.0, (y as f64 + 1.0) * H as f64 / 2.0));
        edge_test(v, (i as f64 + 0.5, j as f64 + 0.5))
    }

    /// Our uniform stream resolved: constants and the viewport words, and
    /// nothing else (this program reads no other).
    fn resolve(stage: &str, us: &[Uniform]) -> Vec<u32> {
        us.iter()
            .map(|u| match u.contents {
                0 => u.data,
                2 => VP_X_SCALE.to_bits(),
                3 => VP_Y_SCALE.to_bits(),
                4 => VP_Z_OFFSET.to_bits(),
                5 => VP_Z_SCALE.to_bits(),
                c => panic!("{stage}: uniform contents {c} (data {:#x}) is not modelled here", u.data),
            })
            .collect()
    }

    fn run_env(threads: u32) -> sim::Env {
        sim::Env { thread: threads.max(1) - 1, threads, ..Default::default() }
    }

    /// The pixels of the four attachments after the clear and the draw.
    type Frame = [[[u16; 4]; W * H]; 4];

    /// The TLB colour words of one FS run per render target, as the config
    /// of each write routes them; and the config of every write (`None`
    /// for a write without TLBU).
    type ByRt = [Vec<[u32; LANES]>; 4];
    fn tlb_by_rt(o: &sim::Outcome) -> (ByRt, Vec<Option<u32>>) {
        let mut by_rt: ByRt = Default::default();
        let mut spec = 0xffu32;
        for t in &o.tlb {
            if let Some(c) = t.config {
                spec = c & 0xff;
            }
            // f16 colour (type 3 << 6), per pixel, half swap, vec4
            assert_eq!(spec & 0b1100_0111, 0b1100_0111, "TLB specifier {spec:#x}: not an f16 vec4 colour write");
            let rt = 7 - ((spec >> 3) & 7) as usize;
            assert!(rt < backend::draw_targets(), "RT {rt} past the draw's {} targets", backend::draw_targets());
            by_rt[rt].push(t.value.map(|v| v.expect("a defined colour word")));
        }
        (by_rt, o.tlb.iter().map(|t| t.config).collect())
    }

    /// Compiles the program, clears the four attachments, draws the
    /// triangle; returns the frame, the TLB configs of one FS run and the
    /// pixels the triangle covered.
    fn draw(formats: [Format; 4], clears: [[f32; 4]; 4]) -> (Frame, Vec<Option<u32>>, usize) {
        let mut mem = vec![0u8; 16 << 20];
        let a = Arena::new(&mut mem);
        let fs_src = a.alloc_str(FS).unwrap();
        let vs_src = a.alloc_str(VS).unwrap();
        let fsl = lower::compile_to_ir(&a, sema::Stage::Fragment, fs_src).unwrap_or_else(|e| panic!("FS: {}", e.msg));
        let vsl = lower::compile_to_ir(&a, sema::Stage::Vertex, vs_src).unwrap_or_else(|e| panic!("VS: {}", e.msg));
        let prog = compile_program(&vsl.module, &fsl.module, Prim::Triangles, TARGET, &a)
            .unwrap_or_else(|e| panic!("our compiler refused the four-output program: {e:?}"));
        assert_eq!(prog.fs.rt_mask, 0b1111, "the FS writes RT 0..3");
        assert!(prog.fs.input_slots.is_empty(), "the FS reads no varying");

        // The VS: a_pos, one record of four rows; vertex k in lane k.
        assert!(!prog.vs.uses_vid && !prog.vs.uses_iid, "the VS reads no vertex or instance id");
        assert_eq!(prog.attributes, &[(0, Some(0))], "a_pos at location 0, record 0");
        assert_eq!(prog.vs.vattr_sizes[0], 4, "a_pos is fetched whole");
        assert!(prog.vs.vattr_sizes[1..].iter().all(|&s| s == 0), "one attribute record");
        let pos = |l: usize| {
            let [x, y] = TRI[l.min(2)];
            [x, y, 0.0, 1.0]
        };
        let rows: Vec<[u32; LANES]> = (0..4).map(|c| core::array::from_fn(|l| pos(l)[c].to_bits())).collect();
        let vs_stream = resolve("VS", prog.vs.code.uniforms);
        let vs_inputs = Inputs::Vertex(VsInputs { vpm: rows });
        let vo = sim::run(prog.vs.code.words, &vs_stream, &vs_inputs, &run_env(prog.vs.threads))
            .unwrap_or_else(|e| panic!("VS: {e}"));
        let row =
            |r: usize| vo.vpm_out.get(r).copied().flatten().unwrap_or_else(|| panic!("VS: VPM row {r} unwritten"));
        let (sx, sy) = (row(0), row(1));
        // The clipper's window coordinates: the scaled value in 1/256
        // pixel plus the viewport's centre (VIEWPORT_OFFSET).
        let v: [(f64, f64); 3] = core::array::from_fn(|k| {
            (sx[k] as i32 as f64 / 256.0 + W as f64 / 2.0, sy[k] as i32 as f64 / 256.0 + H as f64 / 2.0)
        });

        // The clear: each attachment its own colour.
        let mut frame: Frame = core::array::from_fn(|rt| [store(formats[rt], clears[rt]); W * H]);

        // The draw: one FS run per 4x4 block, lane l at pixel (l % 4, l / 4)
        // of the block (the model's lane order); a covered lane writes each
        // RT its TLB writes are routed to.
        let fs_stream = resolve("FS", prog.fs.code.uniforms);
        let mut configs = None;
        let mut covered = 0;
        for by in 0..H / 4 {
            for bx in 0..W / 4 {
                let px = |l: usize| (bx * 4 + l % 4, by * 4 + l / 4);
                let cov: [bool; LANES] = core::array::from_fn(|l| {
                    let (i, j) = px(l);
                    edge_test(v, (i as f64 + 0.5, j as f64 + 0.5))
                });
                if !cov.contains(&true) {
                    continue;
                }
                let inputs = FsInputs {
                    w: [1f32.to_bits(); LANES],
                    w_centroid: [1f32.to_bits(); LANES],
                    z: [0.5f32.to_bits(); LANES],
                    x: core::array::from_fn(|l| (px(l).0 as f32).to_bits()),
                    y: core::array::from_fn(|l| (px(l).1 as f32).to_bits()),
                    back_facing: [false; LANES],
                    varyings: Vec::new(),
                };
                let fs_inputs = Inputs::Fragment(Box::new(inputs));
                let fo = sim::run(prog.fs.code.words, &fs_stream, &fs_inputs, &run_env(prog.fs.threads))
                    .unwrap_or_else(|e| panic!("FS: {e}"));
                assert!(fo.msf.iter().all(|&m| m != 0), "the FS discards nothing");
                let (by_rt, conf) = tlb_by_rt(&fo);
                configs.get_or_insert(conf);
                for (rt, words) in by_rt.iter().enumerate() {
                    assert_eq!(words.len(), 2, "RT {rt}: two f16 pair words");
                    for l in (0..LANES).filter(|&l| cov[l]) {
                        // r g in word 0, b a in word 1, low half first
                        // (VFPACK), as the harness reads RT 0 above
                        let h = |k: usize| (words[k / 2][l] >> (16 * (k % 2))) as u16;
                        let (i, j) = px(l);
                        frame[rt][j * W + i] = store_f16(formats[rt], core::array::from_fn(h));
                    }
                }
                covered += cov.iter().filter(|&&c| c).count();
            }
        }
        (frame, configs.expect("the triangle covers a block"), covered)
    }

    /// Every pixel of every attachment: the output's colour inside the
    /// triangle, the clear colour outside.
    fn check(name: &str, formats: [Format; 4], clears: [[f32; 4]; 4]) {
        // The two tests set and reset the one static: one at a time.
        static KNOB: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _knob = KNOB.lock().unwrap_or_else(|e| e.into_inner());
        backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
        assert_eq!(backend::draw_targets(), 4, "HOST_DRAW_TARGETS stands in for DRAW_TARGETS = 4");
        let (frame, configs, covered) = draw(formats, clears);
        backend::HOST_DRAW_TARGETS.store(0, Ordering::Relaxed);
        // The TLB writes: RT 0 under the default config (no TLBU), RT 1..3
        // each through TLBU with "7 - rt" in bits 3..5, f16 vec4, per pixel,
        // half swap (0xf7, 0xef, 0xe7), in RT order, two words each.
        assert_eq!(
            configs,
            [None, None, Some(0xffff_fff7), None, Some(0xffff_ffef), None, Some(0xffff_ffe7), None],
            "{name}: the FS's TLB writes"
        );
        let inside = (0..W * H).filter(|&p| inside_ndc(p % W, p / W)).count();
        assert_eq!(covered, inside, "{name}: covered pixels");
        assert!(inside > 0 && inside < W * H, "{name}: both sides of the triangle are checked");
        for rt in 0..4 {
            let (ins, outs) = (store(formats[rt], OUT[rt]), store(formats[rt], clears[rt]));
            assert_ne!(ins, outs, "{name}: RT {rt}'s output and clear must differ to tell them apart");
            for j in 0..H {
                for i in 0..W {
                    let inside = inside_ndc(i, j);
                    assert_eq!(
                        frame[rt][j * W + i],
                        if inside { ins } else { outs },
                        "{name}: attachment {rt} ({:?}) pixel ({i}, {j}), {}",
                        formats[rt],
                        if inside { "inside" } else { "outside" }
                    );
                }
            }
        }
    }

    #[test]
    fn four_rgba8_targets_are_cleared_and_drawn() {
        check("4x RGBA8", [Format::Rgba8; 4], CLEARS);
        // RT 3's out-of-range channels clamp in an RGBA8 target.
        assert_eq!(store(Format::Rgba8, OUT[3]), [255, 0, 96, 255]);
    }

    #[test]
    fn three_rgba8_targets_and_an_rgba16f_one_are_cleared_and_drawn() {
        let mut clears = CLEARS;
        clears[3] = [2.5, -1.0, 0.125, 1.0];
        check("3x RGBA8 + RGBA16F", [Format::Rgba8, Format::Rgba8, Format::Rgba8, Format::Rgba16f], clears);
        // RT 3 keeps the f16 the FS wrote, unclamped.
        assert_eq!(store(Format::Rgba16f, OUT[3]).map(sim::half_to_f32), OUT[3]);
    }
}
