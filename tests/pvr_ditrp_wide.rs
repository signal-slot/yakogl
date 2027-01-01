// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR compiler iterates the run of smooth varyings a fragment
//! program starts with by one `ditrp` (issue #1199,
//! `src/shaderc/online/powervr/fragment.rs` `widen_first_run`).
//!
//! Each shader is compiled twice in one process, a `ditrp` a varying and the
//! run sharing one (`fragment::set_wide`), and the two programs run on the
//! byte model (tests/usc_exec) over the same registers: every output must
//! hold the same bits, and the wide program has eight groups fewer for each
//! varying that joined and the same temporaries.
//!
//! * `TERRAIN`, a shader of ours with glmark2 terrain's five varyings (14
//!   components): one `ditrp`.
//! * Sixteen components are the most; a varying that does not fit whole
//!   starts no second run.
//! * gl_FragCoord.w, which the level of a mipmapped look-up reads too, is
//!   iterated before the run, which starts one temporary further on.
//! * What keeps a `ditrp` a varying: a program that reads gl_FragCoord.z or
//!   gl_PointCoord is the same words; a centroid or flat varying ends the
//!   run and is read as before, as is everything after it.
//!
//! glmark2's own shaders are GPL-3.0 texts and never committed:
//! `the_glmark2_programs` reads the corpus
//! `tools/hostharness/glmark2/run.sh "$GLMARK2_SRC"` writes
//! (`build/glmark2-host/shaders`, or `GLMARK2_CORPUS`). It is `#[ignore]`d
//! and fails where there is none; the gate's corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`) runs it. It checks terrain's
//! drawn program, and prints every fragment program's groups and temporaries
//! both ways.
//!
//! What this cannot check: the hardware. The model takes the count at its
//! face value; gl_test case 272 (tests/pvr_ditrp_wide_words.rs) ran the form
//! on the AM62P with 5, 8, 14 and 16 components, each from temporary 0.
//! HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_ditrp_wide -- --include-ignored --nocapture
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use std::collections::{BTreeMap, BTreeSet};

use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::fragment::{set_wide, GROUPS_PER_VARYING};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{compiler_constants, set_compile_lod_key, set_constants_appended, LodKey};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets, and
/// the switches are the process's.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One iteration: `ditrp` or `ditr`, its first temporary, its first
/// coefficient, its components, and whether it is at the centroid.
type Iteration = (&'static str, u32, u32, u32, bool);

#[derive(Debug)]
struct Program {
    image: Vec<u8>,
    groups: usize,
    temps: u16,
    iterations: Vec<Iteration>,
    samplers: usize,
    uniform_dwords: usize,
    consts: Vec<u32>,
}

/// `src` compiled with the run sharing one `ditrp` or not, for samplers of
/// which those in `mip_free` have no mipmap filter, with the compiler's
/// constants appended as a draw appends them.
fn compile(src: &str, mip_free: u32, wide: bool) -> Program {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Back(LodKey, bool, bool);
    impl Drop for Back {
        fn drop(&mut self) {
            set_compile_lod_key(self.0);
            set_constants_appended(self.1);
            set_wide(self.2);
        }
    }
    let _back =
        Back(set_compile_lod_key(LodKey { mip_free, ..LodKey::NONE }), set_constants_appended(true), set_wide(wide));
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, 0).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        let image: Vec<u8> = rec.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut iterations = Vec::new();
        let groups = for_each_group(&image, |_, g| {
            for (_, phase, r) in g.instrs() {
                let Some(op) = ops_for(r, phase).find(|o| matches!(o.name, "ditrp" | "ditr")) else { continue };
                let f = |name: &str| r.get(name).unwrap_or_else(|| panic!("{} has no {name}", op.name));
                iterations.push((op.name, f("dest"), f("coff"), f("count"), f("mode") == centroid()));
            }
            Ok(())
        })
        .expect("our own bytes decode");
        Program {
            image,
            groups,
            temps: rec.temps,
            iterations,
            samplers: rec.sampler_bindings().count(),
            uniform_dwords: usize::from(rec.uniform_dwords),
            consts: compiler_constants(&rec).to_vec(),
        }
    })
    .unwrap()
}

fn centroid() -> u32 {
    let modes = yakogl::shaderc::online::powervr::isa_tables::ENUMS.iter().find(|e| e.name == "iter_mode");
    modes.and_then(|e| e.elems.iter().find(|(_, n)| *n == "centroid")).expect("iter_mode centroid").0
}

/// A number in 0.05..0.95 for register `k` of run `seed`.
fn value(seed: u32, file: &str, k: u32) -> u32 {
    let h = usc_exec::named(seed, file, k) % 9001;
    (0.05 + h as f32 / 10_000.0).to_bits()
}

/// [`value`], of either sign: with positive normals and positions alone a
/// lit scene is mostly its ambient colour.
fn signed(seed: u32, file: &str, k: u32) -> u32 {
    value(seed, file, k) ^ ((usc_exec::named(seed, "sign", k) >> 7 & 1) << 31)
}

/// `p` run on the byte model with the registers of run `seed`: every plane
/// its own value, where an iteration reads it and where a flat varying's
/// move does, every uniform dword and each sampler's texture, then the
/// compiler's constants where a draw appends them.
fn run(p: &Program, seed: u32) -> BTreeMap<u32, u32> {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    for k in 0..inp.coeff.len() / 4 {
        inp.coeff[4 * k] = signed(seed, "coeff", k as u32);
        inp.coeff[4 * k + 2] = signed(seed, "flat", k as u32);
    }
    for i in 0..p.samplers {
        inp.shared[20 * i..20 * i + 4].copy_from_slice(&usc_exec::tex_state(usc_exec::named(7, "texture", i as u32)));
    }
    let base = 20 * p.samplers;
    for d in 0..p.uniform_dwords {
        inp.shared[base + d] = value(seed, "uniform", d as u32);
    }
    inp.shared[base + p.uniform_dwords..][..p.consts.len()].copy_from_slice(&p.consts);
    usc_exec::run_binary(&p.image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}"))
}

const SEEDS: u32 = 48;

/// `src` without the wide form and with it: the same registers and bits over
/// [`SEEDS`] runs, the same temporaries, and eight groups fewer for each
/// `ditrp` fewer. With how many different outputs the runs gave.
fn compare(src: &str, mip_free: u32) -> ([Program; 2], usize) {
    let [narrow, wide] = [false, true].map(|w| compile(src, mip_free, w));
    assert_eq!(
        (narrow.temps, narrow.samplers, narrow.uniform_dwords, &narrow.consts),
        (wide.temps, wide.samplers, wide.uniform_dwords, &wide.consts),
        "the temporaries, and the registers a draw fills\n{src}"
    );
    let joined = narrow.iterations.len() - wide.iterations.len();
    assert_eq!(wide.groups, narrow.groups - GROUPS_PER_VARYING * joined, "{src}");
    let mut seen = BTreeSet::new();
    for seed in 0..SEEDS {
        let want = run(&narrow, seed);
        assert!(!want.is_empty(), "no output\n{src}");
        assert_eq!(run(&wide, seed), want, "run {seed}\n{src}");
        seen.insert(want);
    }
    ([narrow, wide], seen.len())
}

/// [`compare`], over outputs that are not a few constants.
fn both(src: &str, mip_free: u32) -> [Program; 2] {
    let (programs, seen) = compare(src, mip_free);
    assert!(
        seen > SEEDS as usize / 2,
        "{seen} different outputs in {SEEDS} runs
{src}"
    );
    programs
}

/// A fragment shader of the inputs `ins` (qualifier, components) that sums
/// every component with a weight of its own, and `more`.
fn shader(ins: &[(&str, usize)], more: &str) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nout vec4 o;\n");
    let mut sum = String::new();
    let mut k = 0;
    for (i, (qualifier, n)) in ins.iter().enumerate() {
        s += &format!("{qualifier} in {} v{i};\n", ["float", "vec2", "vec3", "vec4"][n - 1]);
        for c in 0..*n {
            let lane = if *n == 1 { String::new() } else { format!(".{}", ["x", "y", "z", "w"][c]) };
            sum += &format!("s.{} += v{i}{lane} * {:?};\n", ["x", "y", "z", "w"][k % 4], 0.03125 * (k + 1) as f32);
            k += 1;
        }
    }
    s + &format!("void main() {{\nvec4 s = vec4(0.0);\n{sum}{more}o = s;\n}}\n")
}

/// A smooth `ditrp` at temporary `dest` of `count` components, in a program
/// whose varyings' planes start at coefficient 4.
fn smooth(dest: u32, count: u32) -> Iteration {
    ("ditrp", dest, 4 + 4 * dest, count, false)
}

/* ---- the run -------------------------------------------------------------- */

/// glmark2 terrain's five varyings, in its order.
const TERRAIN: &str = "precision highp float;\n\
    varying vec3 vNormal;\nvarying vec3 vTangent;\nvarying vec3 vBinormal;\nvarying vec2 vUv;\nvarying vec3 vView;\n\
    uniform sampler2D tBump;\nuniform vec2 uRepeat;\nuniform vec3 uLight;\n\
    void main() {\nvec3 bump = texture2D(tBump, vUv * uRepeat).xyz;\n\
    vec3 N = normalize(vTangent * bump.x + vBinormal * bump.y + vNormal * bump.z);\n\
    gl_FragColor = vec4(vec3(max(dot(N, normalize(uLight + vView)), 0.0)) + bump * 0.25, vUv.x);\n}\n";

#[test]
fn terrains_five_varyings_are_one_iteration() {
    let [narrow, wide] = both(TERRAIN, 0);
    assert_eq!(narrow.iterations, [smooth(0, 3), smooth(3, 3), smooth(6, 3), smooth(9, 2), smooth(11, 3)]);
    assert_eq!(wide.iterations, [smooth(0, 14)]);
    assert_eq!(wide.groups, narrow.groups - 32);
}

#[test]
fn a_run_holds_whole_varyings_up_to_sixteen_components() {
    let s = |widths: &[usize]| -> Vec<Iteration> {
        let ins: Vec<_> = widths.iter().map(|n| ("smooth", *n)).collect();
        let [narrow, wide] = both(&shader(&ins, ""), 0);
        assert_eq!(narrow.iterations.len(), widths.len());
        wide.iterations
    };
    assert_eq!(s(&[2, 3]), [smooth(0, 5)]);
    assert_eq!(s(&[1, 3, 2, 4, 3, 1]), [smooth(0, 14)]);
    assert_eq!(s(&[4, 4, 4, 4]), [smooth(0, 16)]);
    /* the fifth does not fit; no run starts after the first varying */
    assert_eq!(s(&[4, 4, 4, 3, 2, 2]), [smooth(0, 15), smooth(15, 2), smooth(17, 2)]);
    assert_eq!(s(&[3]), [smooth(0, 3)]);
}

/// W's plane is where the run divides by it, and the varyings' planes where
/// they are without it; only the temporaries move up by one.
#[test]
fn a_run_follows_frag_coord_w() {
    let w = ("ditr", 0, 0, 1, false);
    let [narrow, wide] = both(&shader(&TWO, "s.x += gl_FragCoord.w;\n"), 0);
    assert_eq!(narrow.iterations, [w, ("ditrp", 1, 4, 3, false), ("ditrp", 4, 16, 2, false)]);
    assert_eq!(wide.iterations, [w, ("ditrp", 1, 4, 5, false)]);
}

/* ---- what keeps the narrow form ------------------------------------------- */

/// The program is the same words either way, with these iterations.
fn left_alone(src: &str, iterations: &[Iteration]) {
    let [narrow, wide] = both(src, 0);
    assert_eq!(wide.image, narrow.image, "{src}");
    assert_eq!(wide.iterations, iterations, "{src}");
}

const TWO: [(&str, usize); 2] = [("smooth", 3), ("smooth", 2)];

#[test]
fn a_program_that_reads_frag_coord_z_is_left_alone() {
    left_alone(
        &shader(&TWO, "s.x += gl_FragCoord.z;\n"),
        &[("ditr", 0, 0, 1, false), ("ditrp", 1, 8, 3, false), ("ditrp", 4, 20, 2, false)],
    );
    left_alone(
        &shader(&TWO, "s.x += gl_FragCoord.z * gl_FragCoord.w;\n"),
        &[("ditr", 0, 0, 1, false), ("ditr", 1, 4, 1, false), ("ditrp", 2, 8, 3, false), ("ditrp", 5, 20, 2, false)],
    );
}

#[test]
fn a_program_that_reads_point_coord_is_left_alone() {
    left_alone(
        &shader(&TWO, "s.xy += gl_PointCoord;\n"),
        &[("ditr", 0, 4, 2, false), ("ditrp", 2, 12, 3, false), ("ditrp", 5, 24, 2, false)],
    );
    left_alone(
        &shader(&TWO, "s.xy += gl_PointCoord * gl_FragCoord.w;\n"),
        &[("ditr", 0, 0, 1, false), ("ditr", 1, 4, 2, false), ("ditrp", 3, 12, 3, false), ("ditrp", 6, 24, 2, false)],
    );
}

#[test]
fn a_centroid_varying_ends_the_run() {
    let centroid = |dest: u32, count: u32| ("ditrp", dest, 4 + 4 * dest, count, true);
    let (s, c) = (("smooth", 2), ("centroid", 3));
    left_alone(&shader(&[c, s, s], ""), &[centroid(0, 3), smooth(3, 2), smooth(5, 2)]);
    left_alone(&shader(&[s, c, s], ""), &[smooth(0, 2), centroid(2, 3), smooth(5, 2)]);
    left_alone(&shader(&[c, c], ""), &[centroid(0, 3), centroid(3, 3)]);
    let [_, wide] = both(&shader(&[s, s, c, s, s], ""), 0);
    assert_eq!(wide.iterations, [smooth(0, 4), centroid(4, 3), smooth(7, 2), smooth(9, 2)]);
}

#[test]
fn a_flat_varying_ends_the_run() {
    let (s, f) = (("smooth", 2), ("flat", 3));
    left_alone(&shader(&[f, s, s], ""), &[smooth(3, 2), smooth(5, 2)]);
    left_alone(&shader(&[s, f, s], ""), &[smooth(0, 2), smooth(5, 2)]);
    left_alone(&shader(&[f, f], ""), &[]);
    let [_, wide] = both(&shader(&[s, s, f, s, s], ""), 0);
    assert_eq!(wide.iterations, [smooth(0, 4), smooth(7, 2), smooth(9, 2)]);
}

/* ---- glmark2's own -------------------------------------------------------- */

/// glmark2 terrain's drawn fragment shader, by the corpus's name, and the
/// sampler that has no mipmap filter when it is drawn (`tDisplacement`,
/// binding 5: docs/notes/pvr-terrain-heavy-kick.md, "Our shader").
const TERRAIN_DRAWN: (&str, u32) = ("terrain-4d266cda76461dc0.frag.glsl", 1 << 5);

#[test]
#[ignore = "needs the glmark2 corpus: GLMARK2_CORPUS (tools/hostharness/glmark2/run.sh)"]
fn the_glmark2_programs() {
    let dir = std::env::var("GLMARK2_CORPUS").unwrap_or_else(|_| "build/glmark2-host/shaders".into());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|f| f.expect("an entry").path())
        .filter(|p| p.to_string_lossy().ends_with(".frag.glsl"))
        .collect();
    files.sort();
    let mut drawn = false;
    for f in files {
        let name = f.file_name().expect("a file").to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&f).expect("a text");
        /* as a plain compile gives it, and terrain's as it is drawn */
        let keys: &[u32] = if name == TERRAIN_DRAWN.0 { &[0, TERRAIN_DRAWN.1] } else { &[0] };
        for &mip_free in keys {
            let [narrow, wide] = [false, true].map(|w| compile(&src, mip_free, w));
            println!(
                "powervr: {name} mip_free {mip_free:#x}: iterations {:?} -> {:?}, groups {} -> {}, temporaries {} -> {}",
                narrow.iterations,
                wide.iterations,
                narrow.groups,
                wide.groups,
                narrow.temps,
                wide.temps
            );
            assert!(wide.temps <= narrow.temps, "{name}");
            if wide.image != narrow.image {
                /* a cel shader has three colours, and terrain many */
                let (_, seen) = compare(&src, mip_free);
                assert!(seen > 1, "{name}: one output in {SEEDS} runs");
            }
            if (name.as_str(), mip_free) == TERRAIN_DRAWN {
                drawn = true;
                both(&src, mip_free);
                assert_eq!(narrow.iterations.len(), 5, "{name}");
                assert_eq!(wide.iterations, [smooth(0, 14)], "{name}");
            }
        }
    }
    assert!(drawn, "{dir} has no {}", TERRAIN_DRAWN.0);
}
