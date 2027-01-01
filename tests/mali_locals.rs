// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! More than 32 locals on the Mali (the LOCALS family of plan #367: glmark2
//! effect2d fs ba8e's 5x3 box kernel, terrain fs 1637's noise), against the
//! Mesa 26.2.1 drm-shim references `tools/mali/testdata/gm2_locals_*`,
//! byte for byte (docs/notes/mali-local-arrays.md section 7). Mesa has no
//! count of locals (they are SSA values by then); the walk keeps lanes for
//! up to `MAX_LOCALS` = 512 of them, and the copies of those lanes it nests
//! per `if` and per `break` are in the scratch arena, so the stack a compile
//! takes does not grow with the cap (the survey below).
//!
//! Each pair is built as glCompileShader and glLinkProgram build it
//! (`tests/mali_ref/mod.rs`) and compared in every region. The references
//! were drawn without `--uniform-values`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_locals
//! ```
//!
//! The second gate row runs the same tests with the shader NIR path in the
//! product (feature `mali-shader-nir`): the stack bound of a whole compile
//! and link with the path in it.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// 41 scalar locals of a vertex shader (40 products and the sum): the
/// count alone stood in the way; the 123 words of the varying program are
/// Mesa's.
#[test]
fn gm2_locals_scalar_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_locals_scalar");
}

/// terrain's noise reduced (36 locals of a highp fragment shader): past the
/// count, two of Mesa's rules the shape meets first: `abs(x2 - x1)` of `x2
/// = x1 + x0` is `abs(x0)` (nir_opt_algebraic.py:271-272,
/// `fadd(fneg(a), fadd(a, b))`), and `m - vec4(dot(x0, x0), ..)` is the
/// negated dot product's chain ending in `m` (:4004-4005, `FMA.f32 r4,
/// r4^.neg, r4^, u3.w0`; the `max(.., 0.0)` the last one's
/// `.clamp_0_inf`). 157 words.
#[test]
fn gm2_locals_noise_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_locals_noise");
}

/// The other two references are past the count: vsum is byte-equal, and the
/// box kernel is on the shader NIR path. The old walks' stops at the next
/// family were the box kernel's 15 look-ups with mediump computed coordinates
/// (TEX_MULTI, plan #367 lower-fma; the box kernel still stops there) and
/// the 144 uniform words of vsum's 36 `vec4` products (Mesa loads past the
/// FAU's 128 words from the UBO).
#[test]
fn gm2_locals_box_and_vsum_stop_at_their_next_family() {
    mali_ref::assert_matches_unset("gm2_locals_vsum");
    if cfg!(mali_snir) {
        mali_ref::assert_matches_unset("gm2_locals_box");
    } else {
        let moved = mali_ref::refusal_change("gm2_locals_box", "a fragment shader texture look-up beside another");
        assert!(moved.is_none(), "{}", moved.unwrap_or_default());
    }
}

/// A chain of `n` float locals, each the one before, in either stage.
fn chain(n: usize, first: &str) -> String {
    (0..n)
        .map(|i| if i == 0 { format!("float a0 = {first}; ") } else { format!("float a{i} = a{}; ", i - 1) })
        .collect()
}

/// 512 locals compile in both stages. The 513th is the old walks' refusal,
/// their table's limit; the shader NIR path has no such table (its text
/// still names 256, the board logs' and tools/cts/mali-family-refusals.txt's
/// key; plan #377 lower-irvalues raised the cap for uniform_api.random.79).
#[test]
fn the_cap_is_512_locals_in_both_stages() {
    let vs =
        |n: usize| format!("attribute vec4 p; void main() {{ {} gl_Position = vec4(a{}); }}", chain(n, "p.x"), n - 1);
    let fs = |n: usize| {
        format!(
            "precision highp float; varying float v; void main() {{ {} gl_FragColor = vec4(a{}); }}",
            chain(n, "v"),
            n - 1
        )
    };
    const VS: &str = "attribute vec4 p; varying float v; void main() { v = p.x; gl_Position = p; }";
    const FS: &str = "precision highp float; void main() { gl_FragColor = vec4(1.0); }";
    mali_ref::compile_pair(&vs(512), FS).unwrap_or_else(|e| panic!("512 vertex locals: {e}"));
    mali_ref::compile_pair(VS, &fs(512)).unwrap_or_else(|e| panic!("512 fragment locals: {e}"));
    #[cfg(not(mali_snir))]
    {
        let text = "a shader with more than 256 local variables";
        mali_ref::assert_refused(&vs(513), FS, text);
        mali_ref::assert_refused(VS, &fs(513), text);
    }
}

/// `src` with `n` locals no one reads declared first in `main`.
fn padded(src: &str, n: usize) -> String {
    let at = src.find("void main(").expect("main");
    let open = at + src[at..].find('{').expect("main's body") + 1;
    let pads: String = (0..n).map(|i| format!(" float zpad{i} = {i}.0;")).collect();
    format!("{}{pads}{}", &src[..open], &src[open..])
}

/// The walk's copies of the locals (an `if`'s sides, a kept loop's
/// `break`s, a guarded pass) hold every local of the module: references
/// with nested `if`s, kept loops with `break`s and unrolled guarded passes
/// compile to the same words with 190 more locals declared (each table
/// then 190 entries wider), so the copies are whole at any width.
/// `intloop_divnest` is GLSL ES 3.00, which a `report-es2` build refuses
/// at the front end: that build checks the other four.
#[test]
fn many_locals_leave_branches_and_loops_as_they_were() {
    for name in ["case87_databreak", "intloop_divnest", "cflow_148_texbranch", "fvg_filter_image", "gm2_locals_noise"] {
        let r = mali_ref::Reference::load_unset(name);
        if cfg!(feature = "report-es2") && r.vs.starts_with("#version 300 es") {
            continue;
        }
        let a = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: {e}"));
        let b = mali_ref::compile_pair(&padded(&r.vs, 190), &padded(&r.fs, 190))
            .unwrap_or_else(|e| panic!("{name} with 190 more locals: {e}"));
        for (stage, x, y) in [("vs", &a.vs, &b.vs), ("fs", &a.fs, &b.fs)] {
            assert_eq!(x.code, y.code, "{name} {stage}: the words moved with 190 more locals");
            assert_eq!(x.work_reg_count, y.work_reg_count, "{name} {stage}: registers");
            assert_eq!(x.secondary, y.secondary, "{name} {stage}: the varying program");
        }
    }
}

/// The measuring window of the painted stack (tests/stack_survey.rs's
/// instrument, which leaves the `no-shader-table` Mali build out).
const WINDOW: usize = 4 << 20;
const PAINT: u8 = 0xa5;
/// [`PAINT`] in every byte of the word the window is painted and scanned in.
const PAINT_WORD: u64 = u64::from_ne_bytes([PAINT; 8]);

#[inline(never)]
fn paint() -> (usize, usize) {
    let mut buf = [0u64; WINDOW / 8];
    for w in buf.iter_mut() {
        // SAFETY: a word of a live local array.
        unsafe { core::ptr::write_volatile(w, PAINT_WORD) };
    }
    let lo = buf.as_ptr() as usize;
    core::hint::black_box(&buf);
    (lo, lo + WINDOW)
}

/// Run `f` and say how many bytes of stack below this frame it touched.
#[inline(never)]
fn depth_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let (lo, hi) = paint();
    let r = core::hint::black_box(f());
    let mut p = lo;
    // SAFETY: [lo, hi) is this thread's stack, mapped for the thread's life,
    // and `lo` is aligned for a word.
    while p < hi && unsafe { core::ptr::read_volatile(p as *const u64) } == PAINT_WORD {
        p += 8;
    }
    // the first word touched, byte by byte: the depth is to the byte.
    // SAFETY: as above.
    while p < hi && unsafe { core::ptr::read_volatile(p as *const u8) } == PAINT {
        p += 1;
    }
    (r, hi - p)
}

/// Every name of `names` whose sources (beside it in `sources`) are `pair`,
/// for a failure's text: the survey compiles each distinct pair once.
fn holders(names: &[String], sources: &[(String, String)], pair: &(String, String)) -> String {
    let of_pair = names.iter().zip(sources).filter(|(_, s)| *s == pair);
    of_pair.map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
}

/// The deepest stack any reference pair's compile and link takes stays
/// under 240 KiB with the cap at 512 locals and 4608 IR values. HOST-ONLY,
/// x86_64, this profile: measured 215 KiB (gm2_hpmulti_2; 217 KiB with
/// `mali-shader-nir`) once the instruction forms left the frame of the
/// fragment walk's `walk_nodes` (`walk_instr`), which nests once per level
/// of fvg_filter_image's 24 guarded passes: 240 KiB there before, of which
/// 2400 bytes per level were `walk_nodes`'s; 228 KiB with those caps (plan #377
/// lower-irvalues, fvg_filter_image; 236 KiB at 256 and 2048 just before,
/// deqp_loops2_vs_do_dyn_conditional_continue: the guarded passes' graft
/// table and both walks' tables of the locals moved to the scratch arena);
/// 220 KiB on 152eebf4c (deqp_loops2_vs_for_dyn_nested; it was 172 KiB
/// at fvg_filter_image, its 24 guarded passes
/// nested), where the walk with its copies on the stack took 282 KiB at 32
/// locals and 1187 KiB at 256 (docs/notes/mali-local-arrays.md section 7).
/// The 256 KiB a compiling thread is given (zephyr/Kconfig) is the bound
/// this guards. Each distinct pair of sources is compiled once: the two
/// sources are all [`mali_ref::compile_pair`] takes (it forgets the record
/// cache first, and the features are the build's), and a failure names
/// every reference that holds the pair.
#[test]
fn the_stack_of_a_compile_does_not_grow_with_the_cap() {
    let (names, sources, worst) = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(|| {
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .expect("testdata")
                .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".expect.json").map(String::from))
                .filter(|n| dir.join(format!("{n}.vert")).exists() && dir.join(format!("{n}.frag")).exists())
                .collect();
            names.sort();
            let sources: Vec<(String, String)> =
                names.iter().map(|n| mali_ref::Reference::load(n)).map(|r| (r.vs, r.fs)).collect();
            let mut seen = std::collections::HashSet::new();
            let mut worst = (0, String::new());
            for (n, pair) in names.iter().zip(&sources) {
                if !seen.insert(pair) {
                    continue;
                }
                let (_, d) = std::panic::catch_unwind(|| depth_of(|| mali_ref::compile_pair(&pair.0, &pair.1).is_ok()))
                    .unwrap_or_else(|_| panic!("{}: the compile panicked", holders(&names, &sources, pair)));
                if d > worst.0 {
                    worst = (d, n.clone());
                }
            }
            (names, sources, worst)
        })
        .expect("the survey thread")
        .join()
        .expect("the survey");
    println!("mali_locals: deepest stack {} KiB ({})", worst.0 / 1024, worst.1);
    let (depth, at) = worst;
    let pair = || &sources[names.iter().position(|n| *n == at).expect("the deepest")];
    assert!(depth <= 240 << 10, "{} takes {} KiB of stack", holders(&names, &sources, pair()), depth / 1024);
}
