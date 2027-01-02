// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR compiler's option `pvr-fetch-gang` (issue #1199): a long
//! fragment program issues its texture fetches that do not depend on each
//! other together and waits for them once
//! (`src/shaderc/online/powervr/fetch_gang.rs`, `chain.rs`
//! `build_fragment_with`).
//!
//! The file is built both ways. Without the option every program here waits
//! after each fetch. With it, each shader is compiled twice in one process,
//! the pass off and on (`fetch_gang::set_enabled`):
//!
//! * `TERRAIN`, a shader of ours in the shape of glmark2 terrain's drawn
//!   fragment shader (five fetches, four of them at one computed coordinate
//!   and one at a varying, then lighting): five fetches and one wait, four
//!   groups fewer, as many pixel tasks in the store.
//! * What is left as it was, word for word: a short program, a program that
//!   discards (before its fetches or after), fetches in an `if` arm, a chain
//!   of fetches that each read the one before, and a program whose shared
//!   wait would leave room for fewer pixel tasks.
//! * A fetch whose coordinate another fetch's result gives keeps a wait of
//!   its own behind the shared one.
//! * Values: the two programs of a shader run on the byte model
//!   (tests/usc_exec) over the same registers, and every output must hold
//!   the same bits. The model computes a fetch from the words its block
//!   holds at the `smp`, and refuses a read of a result before the `wdf`.
//!
//! glmark2's own shaders are GPL-3.0 texts and never committed:
//! `the_glmark2_programs` reads the corpus
//! `tools/hostharness/glmark2/run.sh "$GLMARK2_SRC"` writes
//! (`build/glmark2-host/shaders`, or `GLMARK2_CORPUS`). It is `#[ignore]`d
//! and fails where there is none; the gate's corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`) runs it in both builds. It
//! checks terrain's drawn program as `TERRAIN` above, and prints for every
//! fragment program whether its fetches share a wait, and its groups and
//! temporaries both ways.
//!
//! What this cannot check: the hardware. gl_test case 274 ran five fetches
//! behind one wait on the AM62P, each with a coordinate block of its own;
//! terrain's four fetches at one coordinate read one block, which this file
//! cannot check (glmark2 terrain ran so on the AM62P,
//! docs/notes/pvr-terrain-heavy-kick.md). HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-fetch-gang --test pvr_fetch_gang -- --include-ignored --nocapture
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-fetch-gang
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use std::collections::BTreeMap;

use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{compiler_constants, set_compile_lod_key, set_constants_appended, LodKey};

mod usc_exec;

const ON: bool = cfg!(feature = "pvr-fetch-gang");

/// The compiler keeps its output in one arena that every compile resets, and
/// the switches are the process's.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The pass on or off, in a build that has it. Returns what it was.
fn set_pass(on: bool) -> bool {
    #[cfg(feature = "pvr-fetch-gang")]
    {
        yakogl::shaderc::online::powervr::fetch_gang::set_enabled(on)
    }
    #[cfg(not(feature = "pvr-fetch-gang"))]
    {
        let _ = on;
        true
    }
}

#[derive(Debug)]
struct Program {
    image: Vec<u8>,
    groups: usize,
    temps: u16,
    /// The fetches and the waits from the first fetch on, in order: `s` an
    /// `smp`, `w` a `wdf`.
    waits: String,
    /// The `if`s kept as branches (`cndst`).
    branches: usize,
    samplers: usize,
    uniform_dwords: usize,
    consts: Vec<u32>,
}

/// `src` compiled with the pass `pass` (without the option: as it is), for
/// samplers of which those in `mip_free` have no mipmap filter, with the
/// compiler's constants appended as a draw appends them.
fn compile(src: &str, mip_free: u32, pass: bool) -> Program {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Back(LodKey, bool, bool);
    impl Drop for Back {
        fn drop(&mut self) {
            set_compile_lod_key(self.0);
            set_constants_appended(self.1);
            set_pass(self.2);
        }
    }
    let _back =
        Back(set_compile_lod_key(LodKey { mip_free, ..LodKey::NONE }), set_constants_appended(true), set_pass(pass));
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, 0).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        let image: Vec<u8> = rec.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let (mut waits, mut branches) = (String::new(), 0);
        /* fetches issued and not yet waited for */
        let mut issued = false;
        let groups = for_each_group(&image, |_, g| {
            for (_, phase, r) in g.instrs() {
                let is = |name: &str| ops_for(r, phase).any(|o| o.name == name);
                if is("smp") {
                    waits.push('s');
                    issued = true;
                } else if is("wdf") && issued {
                    waits.push('w');
                    issued = false;
                }
                branches += usize::from(is("cndst"));
            }
            Ok(())
        })
        .expect("our own bytes decode");
        Program {
            image,
            groups,
            temps: rec.temps,
            waits,
            branches,
            samplers: rec.sampler_bindings().count(),
            uniform_dwords: usize::from(rec.uniform_dwords),
            consts: compiler_constants(&rec).to_vec(),
        }
    })
    .unwrap()
}

/// A number in 0.05..0.95 for register `k` of run `seed`.
fn value(seed: u32, file: &str, k: u32) -> u32 {
    let h = usc_exec::named(seed, file, k) % 9001;
    (0.05 + h as f32 / 10_000.0).to_bits()
}

/// `p` run on the byte model with the registers of run `seed`: every
/// varying component, every uniform dword and each sampler's texture, then
/// the compiler's constants where a draw appends them.
fn run(p: &Program, seed: u32) -> BTreeMap<u32, u32> {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    /* W's plane, then four coefficients a component: the model reads each
     * iterated value from its plane's first */
    inp.coeff[0] = 1.0f32.to_bits();
    for k in 1..inp.coeff.len() / 4 {
        inp.coeff[4 * k] = value(seed, "coeff", k as u32);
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

/// `src` with the pass off and on. The two programs compute the same bits
/// in every output over [`SEEDS`] runs, and the outputs differ from run to
/// run, so the comparison is not of a constant.
fn both(src: &str, mip_free: u32) -> [Program; 2] {
    let [off, on] = [false, true].map(|pass| compile(src, mip_free, pass));
    assert_eq!(
        (off.samplers, off.uniform_dwords, &off.consts),
        (on.samplers, on.uniform_dwords, &on.consts),
        "the registers a draw fills\n{src}"
    );
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..SEEDS {
        let want = run(&off, seed);
        assert!(!want.is_empty(), "no output\n{src}");
        assert_eq!(run(&on, seed), want, "run {seed}\n{src}");
        seen.insert(want);
    }
    assert!(seen.len() > SEEDS as usize / 2, "{} different outputs in {SEEDS} runs\n{src}", seen.len());
    [off, on]
}

/// A wait after every fetch.
fn each(fetches: usize) -> String {
    "sw".repeat(fetches)
}

/// The program is the same words with the pass and without, a wait after
/// each of its `fetches`.
fn left_alone(src: &str, fetches: usize) {
    let [off, on] = both(src, 0);
    assert_eq!(off.waits, each(fetches), "{src}");
    assert_eq!(on.image, off.image, "the pass changed the program\n{src}");
}

/// Pixel tasks in the store at once (`fetch_gang::resident_tasks`): 1792
/// temporaries an instance slot, two instance groups a task, a program's
/// count in steps of 8, 64 slots.
fn tasks(temps: u16) -> u32 {
    (1792 / (2 * (u32::from(temps).max(1).div_ceil(8) * 8))).min(64)
}

/* ---- the shaders ---------------------------------------------------------- */

const HEAD: &str = "precision highp float;\n\
    varying vec3 vNormal;\nvarying vec3 vTangent;\nvarying vec3 vBinormal;\nvarying vec2 vUv;\nvarying vec3 vView;\n\
    uniform sampler2D tBaseA;\nuniform sampler2D tBaseB;\nuniform sampler2D tBump;\nuniform sampler2D tGloss;\n\
    uniform sampler2D tBlend;\n\
    uniform vec2 uRepeat;\nuniform vec2 uShift;\nuniform vec3 uAmbient;\nuniform vec3 uLightPos[3];\n\
    uniform vec3 uLightColour[3];\nuniform float uShine;\nuniform float uCut;\n";

/// The lighting of three lights, unrolled: what makes the program long.
/// `N` is the surface normal, `V` the view direction.
const LIGHTS: &str = "vec3 diffuse = uAmbient;\nvec3 specular = vec3(0.0);\n\
    vec3 L0 = normalize(uLightPos[0] + vView);\nvec3 H0 = normalize(L0 + V);\n\
    diffuse += uLightColour[0] * max(dot(N, L0), 0.0);\n\
    specular += uLightColour[0] * pow(max(dot(N, H0), 0.0), uShine);\n\
    vec3 L1 = normalize(uLightPos[1] + vView);\nvec3 H1 = normalize(L1 + V);\n\
    diffuse += uLightColour[1] * max(dot(N, L1), 0.0);\n\
    specular += uLightColour[1] * pow(max(dot(N, H1), 0.0), uShine);\n\
    vec3 L2 = normalize(uLightPos[2] + vView);\nvec3 H2 = normalize(L2 + V);\n\
    diffuse += uLightColour[2] * max(dot(N, L2), 0.0);\n\
    specular += uLightColour[2] * pow(max(dot(N, H2), 0.0), uShine);\n";

/// A fragment shader of `HEAD`'s interface: `fetches` gives `bump` (vec3),
/// `base` (vec4) and `gloss` (vec3), and `end` follows the colour.
fn shader(fetches: &str, end: &str) -> String {
    format!(
        "{HEAD}void main() {{\nvec2 uv = vUv * uRepeat + uShift;\n{fetches}\
         vec3 N = normalize(vTangent * bump.x + vBinormal * bump.y + vNormal * bump.z);\n\
         vec3 V = normalize(vView);\n{LIGHTS}\
         gl_FragColor = vec4(base.xyz * diffuse + gloss * specular, base.w);\n{end}}}\n"
    )
}

/// glmark2 terrain's five fetches, in its order: a normal from a map at the
/// repeated coordinate, two colours there mixed by a map at the varying,
/// and a gloss map at the repeated coordinate again.
const FETCHES: &str = "vec3 bump = normalize(texture2D(tBump, uv).xyz * 2.0 - 1.0);\n\
    vec4 colA = texture2D(tBaseA, uv);\nvec4 colB = texture2D(tBaseB, uv);\n\
    vec4 base = mix(colA, colB, 1.0 - texture2D(tBlend, vUv));\n\
    vec3 gloss = texture2D(tGloss, uv).xyz;\n";

/// `tBlend`, the fifth sampler, has no mipmap filter, as terrain's
/// displacement map has none: its fetch reads the varying's registers.
const BLEND_MIP_FREE: u32 = 1 << 4;

/* ---- the tests ------------------------------------------------------------ */

#[test]
fn a_terrain_shaped_program_waits_once_for_its_five_fetches() {
    let [off, on] = both(&shader(FETCHES, ""), BLEND_MIP_FREE);
    println!(
        "powervr: terrain-shaped: groups {} -> {}, temporaries {} -> {}, pixel tasks {} -> {}, waits {} -> {}",
        off.groups,
        on.groups,
        off.temps,
        on.temps,
        tasks(off.temps),
        tasks(on.temps),
        off.waits,
        on.waits
    );
    assert_eq!(off.waits, each(5));
    if ON {
        assert_eq!(on.waits, "sssssw");
        assert_eq!(on.groups, off.groups - 4, "the four waits and nothing else");
        assert!(tasks(on.temps) >= tasks(off.temps), "temporaries {} -> {}", off.temps, on.temps);
    } else {
        assert_eq!(on.image, off.image);
    }
}

#[test]
fn a_short_program_is_left_alone() {
    let src = format!(
        "{HEAD}void main() {{\nvec2 uv = vUv * uRepeat + uShift;\n{FETCHES}\
         gl_FragColor = vec4(base.xyz * bump + gloss, base.w);\n}}\n"
    );
    left_alone(&src, 5);
}

/// The stream does not say where the flag is written, so a program that
/// discards is never changed: neither a fetch after the `discard` nor one
/// before it shares a wait.
#[test]
fn a_program_that_discards_is_left_alone() {
    let before = shader(&format!("if (vUv.x * uRepeat.x < uCut) discard;\n{FETCHES}"), "");
    left_alone(&before, 5);
    let after = shader(FETCHES, "if (base.w < uCut) discard;\n");
    left_alone(&after, 5);
}

#[test]
fn fetches_in_a_branch_are_left_alone() {
    let fetches = format!(
        "vec3 bump = vec3(0.0, 0.0, 1.0);\nvec4 base = vec4(0.5);\nvec3 gloss = vec3(0.25);\n\
         if (uCut < 0.5) {{\n{}}}\n",
        FETCHES.replace("vec3 bump =", "bump =").replace("vec4 base =", "base =").replace("vec3 gloss =", "gloss =")
    );
    let src = shader(&fetches, "");
    assert!(compile(&src, 0, true).branches > 0, "the `if` is a branch");
    left_alone(&src, 5);
}

/// Four fetches before an `if` and two in its arm: the four share a wait,
/// the two in the arm keep their own. (An arm of one fetch and nothing else
/// is not a branch in the program: the compiler fetches before the select,
/// and that fetch is one like the others.)
#[test]
fn fetches_in_a_branch_do_not_join_the_fetches_before_it() {
    let arm = |body: &str| {
        let fetches = FETCHES.replace(
            "vec3 gloss = texture2D(tGloss, uv).xyz;",
            &format!("vec3 gloss = vec3(0.25);\nif (uCut < 0.5) {{ {body} }}"),
        );
        assert_ne!(fetches, FETCHES);
        both(&shader(&fetches, ""), BLEND_MIP_FREE)
    };
    let [off, on] = arm("gloss = texture2D(tGloss, uv).xyz; gloss *= texture2D(tBaseA, uv * 0.5).xyz;");
    assert!(off.branches > 0 && on.branches == off.branches, "the `if` is a branch");
    assert_eq!(off.waits, each(6));
    assert_eq!(on.waits, if ON { "sssswswsw" } else { "swswswswswsw" });
    let [off, on] = arm("gloss = texture2D(tGloss, uv).xyz;");
    assert_eq!((off.branches, on.branches), (0, 0), "no branch: the fetch is before a select");
    assert_eq!(on.waits, if ON { "sssssw" } else { "swswswswsw" });
}

/// The second colour is fetched where the first one says: it waits for the
/// first, and the other four share a wait in front of it.
#[test]
fn a_fetch_that_depends_on_another_keeps_its_own_wait() {
    let fetches = FETCHES.replace("texture2D(tBaseB, uv)", "texture2D(tBaseB, uv + colA.xy * 0.125)");
    assert_ne!(fetches, FETCHES);
    let [off, on] = both(&shader(&fetches, ""), BLEND_MIP_FREE);
    assert_eq!(off.waits, each(5));
    assert_eq!(on.waits, if ON { "sssswsw" } else { "swswswswsw" });
    if ON {
        assert_eq!(on.groups, off.groups - 3);
    }
}

/// Each fetch reads where the one before it says: no two can share a wait.
#[test]
fn a_chain_of_dependent_fetches_is_left_alone() {
    let fetches = "vec4 colA = texture2D(tBaseA, uv);\nvec4 colB = texture2D(tBaseB, uv + colA.xy * 0.125);\n\
        vec4 mixed = texture2D(tBlend, uv + colB.zw * 0.125);\n\
        vec3 bump = normalize(texture2D(tBump, uv + mixed.xy * 0.125).xyz * 2.0 - 1.0);\n\
        vec3 gloss = texture2D(tGloss, uv + bump.xy * 0.125).xyz;\nvec4 base = mix(colA, colB, mixed);\n";
    left_alone(&shader(fetches, ""), 5);
}

/// Eight fetches whose results are all read after the last: behind one wait
/// they hold 32 registers at once, and fewer pixel tasks fit the store. The
/// program is kept as it was.
#[test]
fn a_shared_wait_that_costs_pixel_tasks_is_not_kept() {
    let fetches = "vec4 f0 = texture2D(tBaseA, uv);\nvec4 f1 = texture2D(tBaseB, uv * 0.5);\n\
        vec4 f2 = texture2D(tBump, uv * 0.25);\nvec4 f3 = texture2D(tGloss, uv * 0.125);\n\
        vec4 f4 = texture2D(tBlend, uv + 0.5);\nvec4 f5 = texture2D(tBaseA, uv * 0.5 + 0.25);\n\
        vec4 f6 = texture2D(tBaseB, uv * 0.25 + 0.125);\nvec4 f7 = texture2D(tBump, uv * 0.125 + 0.0625);\n\
        vec3 bump = normalize((f0 * f1).xyz + (f2 * f3).xyz - 0.5);\nvec4 base = f4 * f5;\nvec3 gloss = (f6 * f7).xyz;\n";
    let [off, on] = both(&shader(fetches, ""), 0);
    assert_eq!(off.waits, each(8));
    assert_eq!(on.image, off.image, "temporaries {}", off.temps);
    /* and it is the store that refused it: the pass alone takes all eight */
    assert!(tasks(off.temps + 28) < tasks(off.temps), "temporaries {}", off.temps);
}

#[cfg(feature = "pvr-fetch-gang")]
#[test]
fn the_pixel_tasks_that_fit_the_store() {
    use yakogl::shaderc::online::powervr::fetch_gang::resident_tasks;
    for temps in [0, 1, 8, 24, 33, 40, 41, 63, 64, 248, 252] {
        assert_eq!(resident_tasks(temps), tasks(temps), "{temps}");
    }
    /* docs/notes/am62p-streets-60fps.md: 14 tasks at 63 temporaries */
    assert_eq!((resident_tasks(63), resident_tasks(33), resident_tasks(40), resident_tasks(41)), (14, 22, 22, 18));
    assert_eq!((resident_tasks(8), resident_tasks(250)), (64, 3));
}

/// The wait checker (`verify::check_ld_waits`), on hand-written groups: with
/// the option two fetches may read one block before one wait; a write to
/// that block, another group's read of it and a read of a result are
/// refused either way.
#[test]
fn the_wait_checker_lets_fetches_share_a_block_and_nothing_else() {
    use yakogl::shaderc::online::powervr::sel::{Bank, Mods, OpType, SelDst, SelGroup, SelOp, SelSrc, SmpLod, VReg};
    use yakogl::shaderc::online::powervr::verify::{check_ld_waits, LdWait};
    let v = |n| Some(SelSrc::Virtual { v: VReg(n), mods: Mods::default() });
    let sh = |reg| Some(SelSrc::Fixed { bank: Bank::Shared, reg, mods: Mods::default() });
    /* a fetch from descriptor `slot` at the block `data`, results at `dst` */
    let smp = |slot: u16, data: u32, dst: u32| SelGroup {
        op: SelOp::Sample {
            binding: slot as u8,
            proj: false,
            lod: SmpLod::Implicit,
            fetch: false,
            offset: None,
            cube: false,
            layer: false,
            gather: false,
            ms: false,
        },
        ty: OpType::F32,
        dst: Some(SelDst::Virtual(VReg(dst))),
        srcs: [sh(20 * slot), v(data), sh(20 * slot + 8)],
    };
    let copy = |dst: u32, src: u32| SelGroup {
        op: SelOp::Copy,
        ty: OpType::F32,
        dst: Some(SelDst::Virtual(VReg(dst))),
        srcs: [v(src), None, None],
    };
    let wdf = SelGroup { op: SelOp::WaitData, ty: OpType::F32, dst: None, srcs: [None; 3] };
    /* blocks of their own: in order with and without the option */
    assert_eq!(check_ld_waits(&[smp(0, 0, 10), smp(1, 2, 14), wdf, copy(20, 10), copy(21, 14)]), Ok(()));
    /* one block, at either of its words */
    let shared = check_ld_waits(&[smp(0, 0, 10), smp(1, 0, 14), wdf, copy(20, 10), copy(21, 14)]);
    assert_eq!(shared, if ON { Ok(()) } else { Err(LdWait::Early { ld: 0, at: 1 }) });
    let overlap = check_ld_waits(&[smp(0, 0, 10), smp(1, 1, 14), wdf]);
    assert_eq!(overlap, if ON { Ok(()) } else { Err(LdWait::Early { ld: 0, at: 1 }) });
    /* the block written or read by another group, a result read, a result
     * given to the second fetch as its block, and no wait at all */
    for (k, g) in [copy(1, 30), copy(30, 0), copy(30, 11), smp(1, 12, 14)].into_iter().enumerate() {
        assert!(check_ld_waits(&[smp(0, 0, 10), smp(1, 0, 14), g, wdf]).is_err(), "case {k} with a shared block");
        assert_eq!(check_ld_waits(&[smp(0, 0, 10), g, wdf]), Err(LdWait::Early { ld: 0, at: 1 }), "case {k}");
    }
    assert_eq!(check_ld_waits(&[smp(0, 0, 10), smp(1, 2, 14)]), Err(LdWait::NoWait { ld: 0 }));
}

/* ---- glmark2's own ---------------------------------------------------------- */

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
    assert!(!files.is_empty(), "{dir} holds no fragment shader");
    let mut drawn = false;
    for f in files {
        let name = f.file_name().expect("a file").to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&f).expect("a text");
        /* as a plain compile gives it, and terrain's as it is drawn */
        let keys: &[u32] = if name == TERRAIN_DRAWN.0 { &[0, TERRAIN_DRAWN.1] } else { &[0] };
        for &mip_free in keys {
            let [off, on] = [false, true].map(|pass| compile(&src, mip_free, pass));
            let fetches = off.waits.matches('s').count();
            assert_eq!(off.waits, each(fetches), "{name}");
            let shared = on.image != off.image;
            println!(
                "powervr: {name} mip_free {mip_free:#x}: {}: fetches {fetches}, groups {} -> {}, \
                 temporaries {} -> {}, pixel tasks {} -> {}, waits {}",
                if shared { "shared wait" } else { "as it was" },
                off.groups,
                on.groups,
                off.temps,
                on.temps,
                tasks(off.temps),
                tasks(on.temps),
                on.waits
            );
            assert!(ON || !shared, "{name}: changed without the option");
            if shared {
                /* the same bits in every output */
                both(&src, mip_free);
                assert!(on.groups < off.groups && tasks(on.temps) >= tasks(off.temps), "{name}");
            }
            if (name.as_str(), mip_free) == TERRAIN_DRAWN {
                drawn = true;
                if ON {
                    assert_eq!(on.waits, "sssssw", "{name}");
                    assert_eq!(on.groups, off.groups - 4, "{name}");
                }
            }
        }
    }
    assert!(drawn, "{dir} has no {}", TERRAIN_DRAWN.0);
}
