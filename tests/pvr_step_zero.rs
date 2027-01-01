// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Three small folds of the PowerVR compiler, their values and their length:
//!
//! 1. `step(edge, x)` is one group (`scmp`, `powervr/select.rs` `step_of`),
//!    not a compare, a not and a conversion;
//! 2. a stored `floor(x)` is one group (`powervr/prepare.rs` `prepare_one`),
//!    not the floor and a copy of it;
//! 3. `x + 0.0` is x (`powervr/select.rs` `fold_zero_sums`) where x is never
//!    -0.0 or nothing sees the sign of the zero, and a colour output reads
//!    through copies (`forward_copies`).
//!
//! Values: each shader is compiled as written and in a form the compiler
//! cannot fold (the 0.0 a uniform that holds 0.0, the `step` a `?:`), and
//! both programs run on the byte model (tests/usc_exec) over every pair from
//! a set with zeros of both signs, equal operands and neighbours one bit
//! apart. An R32F target shows all 32 bits of the result, so a zero of the
//! other sign or a product fused into another sum fails. A NaN is not in the
//! set: `step` of one is undefined in GLSL ES.
//!
//! Lengths: against a shader that differs by the operation in question, so
//! nothing else's length is pinned.
//!
//! glmark2 terrain's own programs are GPL-3.0 text and not in the tree: the
//! ignored test reads them from the generated corpus (`GLMARK2_CORPUS`,
//! tools/gate/rows/tools-glmark2-corpus.sh). HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_step_zero
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F32};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// An R32F target: the pixel is the 32 bits of the colour's red.
const R32F: u32 = SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F32);
/// The default program, for an RGBA8 target.
const RGBA8: u32 = 0;

fn compile(src: &str, key: u32) -> Vec<u8> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        code.iter().flat_map(|w| w.to_le_bytes()).collect()
    })
    .unwrap()
}

fn groups(image: &[u8]) -> usize {
    for_each_group(image, |_, _| Ok(())).expect("our own bytes decode")
}

/// `body` as a fragment shader over the varying `v` and the uniform `zero`,
/// which every run holds at 0.0. Both programs of a pair read all of `v`, so
/// it sits in the same coefficients in both.
fn shader(decl: &str, body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform float zero;\n{decl}\
         layout(location = 0) out vec4 o;\nvoid main() {{ {body} }}\n"
    )
}

/// The first pixel output dword for `v`.
fn pixel(image: &[u8], v: [f32; 4]) -> u32 {
    let mut inp = usc_exec::sentinel_inputs(0.0);
    inp.coeff[0] = 1.0f32.to_bits();
    for (c, x) in v.iter().enumerate() {
        inp.coeff[4 + 4 * c] = x.to_bits();
    }
    let out = usc_exec::run_binary(image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}"));
    *out.get(&0).expect("pixel output 0")
}

/// Zeros of both signs, neighbours one bit apart, and ordinary values.
fn values() -> Vec<f32> {
    let next = |x: f32| f32::from_bits(x.to_bits() + 1);
    let mut s = vec![0.0f32, f32::MIN_POSITIVE, 0.3, 0.5, 1.0, next(1.0), 2.75, 289.0, 8_388_609.0];
    for k in 0..s.len() {
        s.push(-s[k]);
    }
    s
}

/// Every pair of [`values`] in `v.xy`, and `v.zw` from the same set.
fn points() -> Vec<[f32; 4]> {
    let s = values();
    let n = s.len();
    (0..n * n).map(|k| [s[k / n], s[k % n], s[(k * 7 + 3) % n], s[(k * 5 + 1) % n]]).collect()
}

/// `folded` and `plain` give the same pixel at every point.
fn same(what: &str, key: u32, folded: &str, plain: &str) {
    let (f, p) = (compile(folded, key), compile(plain, key));
    for v in points() {
        let (a, b) = (pixel(&f, v), pixel(&p, v));
        assert_eq!(a, b, "{what} at {v:?}: folded {a:08x}, plain {b:08x}\n{folded}");
    }
}

#[test]
fn step_is_the_select_it_is_defined_as() {
    let image = compile(&shader("", "o = vec4(step(v.y, v.x), v.zw, 1.0);"), R32F);
    for v in points() {
        let want: f32 = if v[0] < v[1] { 0.0 } else { 1.0 };
        assert_eq!(pixel(&image, v), want.to_bits(), "step({}, {})", v[1], v[0]);
    }
    /* operands with modifiers, constants and uniforms */
    for (edge, x) in [("abs(v.x)", "-v.y"), ("v.x", "0.0"), ("0.5", "v.y"), ("zero", "v.x"), ("-abs(v.x)", "zero")] {
        same(
            edge,
            R32F,
            &shader("", &format!("o = vec4(step({edge}, {x}) + v.z * 0.25);")),
            &shader("", &format!("o = vec4((({x}) < ({edge}) ? 0.0 : 1.0) + v.z * 0.25);")),
        );
    }
}

#[test]
fn step_is_one_group() {
    let len = |e: &str| groups(&compile(&shader("", &format!("o = vec4({e});")), RGBA8));
    assert_eq!(len("step(v.y, v.x)"), len("min(v.y, v.x)"));
    /* the same step twice is computed once */
    assert_eq!(len("step(v.y, v.x) * v.z + step(v.y, v.x)"), len("min(v.y, v.x) * v.z + min(v.y, v.x)"));
}

/// A product and the sum that reads it are one `fmad`, a `step` computed
/// between them or not: the `step` must not cost the fusion, which would
/// also round the sum differently.
#[test]
fn a_step_between_a_product_and_its_sum_leaves_them_fused() {
    let with = |s: &str| shader("", &format!("float p = v.x * v.y; float s = {s}; o = vec4(p + v.z, s, 0.5, 1.0);"));
    let (step, min) = (compile(&with("step(v.w, v.z)"), R32F), compile(&with("min(v.w, v.z)"), R32F));
    assert_eq!(groups(&step), groups(&min));
    for v in points() {
        assert_eq!(pixel(&step, v), pixel(&min, v), "{v:?}");
    }
}

#[test]
fn a_stored_floor_is_one_group_and_the_floor() {
    let of = |e: &str| compile(&shader("", &format!("float f = {e}; o = vec4(f, v.yz, 1.0);")), R32F);
    let floor = of("floor(v.x)");
    assert_eq!(groups(&floor), groups(&of("v.x * 0.37")));
    for v in points() {
        assert_eq!(pixel(&floor, v), v[0].floor().to_bits(), "floor({})", v[0]);
    }
    /* of a uniform, and under a negate and an abs */
    for e in ["floor(zero)", "-floor(v.x)", "abs(floor(v.x))"] {
        same(e, R32F, &shader("", &format!("float f = {e}; o = vec4(f, v);").replace("(f, v)", "(f, v.xyz)")), &{
            let plain = e.replace("floor(zero)", "(zero - fract(zero))").replace("floor(v.x)", "(floor(v.x) * u)");
            shader("", &format!("float u = 1.0 + zero; float f = {plain}; o = vec4(f, v.xyz);"))
        });
    }
}

/// Where the sign of the sum's zero shows, the folded program has it.
#[test]
fn a_zero_sum_keeps_every_bit_a_reader_sees() {
    for body in [
        /* the output itself, a reciprocal, the bits, an arc tangent */
        "o = vec4(v.x + Z);",
        "o = vec4(Z + v.x);",
        "o = vec4(1.0 / (v.x + Z));",
        "o = vec4((floatBitsToInt(v.x + Z) < 0) ? 1.0 : 2.0);",
        "o = vec4(atan(v.x + Z, v.y));",
        /* through a product, a select, a minimum and a stored copy */
        "float a = v.x + Z; o = vec4(a * 3.0);",
        "float a = v.x + Z; o = vec4(v.y < 1.0 ? a : v.z);",
        "float a = v.x + Z; o = vec4(min(a, v.y + Z));",
        /* two sums that each may be -0.0 once folded: neither is a ground
         * to fold the other */
        "o = vec4((v.x + Z) + (v.y + Z));",
        "o = vec4((v.x + Z) * v.z + (v.y + Z));",
        /* not seen: a nonzero sum, a compare, an abs */
        "o = vec4((v.x + Z) * 0.5 + 1.0);",
        "o = vec4(step(v.y, v.x + Z) + v.z);",
        "o = vec4(abs(v.x + Z) + v.y);",
        "o = vec4(abs(Z - v.x) * v.y);",
        "o = vec4((abs(v.x) + Z) * v.y);",
        /* a sum that starts at zero, its products fused as before */
        "float s = Z; s += v.x * v.y; s += v.z * v.w; o = vec4(s);",
        "float s = Z; s += v.x * 0.3; s += v.y * 0.7; s += v.z * 0.1; o = vec4(s + Z);",
        "float s = Z; s += abs(v.x * 0.3); s += 0.7 * abs(v.y); o = vec4(s);",
        /* a loop carries the sum round */
        "float s = Z; for (int i = 0; i < int(v.w); i++) { s = (s + Z) * v.x + v.y; } o = vec4(s + Z);",
    ] {
        same(body, R32F, &shader("", &body.replace('Z', "0.0")), &shader("", &body.replace('Z', "zero")));
    }
}

/// `round` ends in `+ 0.0` so that a zero result is +0.0 (builtin_call.rs).
#[test]
fn round_of_a_small_negative_is_positive_zero() {
    for f in ["round", "roundEven"] {
        let image = compile(&shader("", &format!("o = vec4({f}(v.x), v.yz, 1.0);")), R32F);
        for x in [-0.0f32, -0.3, 0.0, 0.3] {
            assert_eq!(pixel(&image, [x, 1.0, 1.0, 1.0]), 0, "{f}({x})");
        }
    }
}

/// An RGBA8 pixel holds no sign: the sum goes, and the pixel is the same.
/// An output declared invariant keeps the sum.
#[test]
fn an_unorm_colour_costs_no_zero_sum() {
    /* a blur's weighted sum, as glmark2 writes it: `... + 0.0` */
    let sum = |z: &str| shader("", &format!("o = vec4(v.x * 0.2 + v.y * v.w + v.z * 0.3{z});"));
    let blur = |z: &str| shader("", &format!("vec3 r = v.xyz * v.w + v.yzx * 0.3{z}; o = vec4(r, 1.0);"));
    same("sum", RGBA8, &sum(" + 0.0"), &sum(" + zero"));
    same("blur", RGBA8, &blur(" + 0.0"), &blur(" + zero"));
    let len = |s: &str, key| groups(&compile(s, key));
    assert_eq!(len(&sum(" + 0.0"), RGBA8), len(&sum(""), RGBA8));
    assert!(len(&blur(" + 0.0"), RGBA8) <= len(&blur(" + zero"), RGBA8));
    let invariant = |s: &str| s.replace("void main", "invariant o;\nvoid main");
    assert!(len(&invariant(&sum(" + 0.0")), RGBA8) > len(&invariant(&sum("")), RGBA8));
    assert!(len(&sum(" + 0.0"), R32F) > len(&sum(""), R32F), "a float target keeps the sign");
    /* an integer output may hold a float's bits (dEQP's shader executor) */
    let bits = |z: &str| {
        let s = shader("", &format!("o = uvec4(floatBitsToUint(v.x * 0.2 + v.y * v.w + v.z * 0.3{z}));"));
        s.replace("out vec4 o", "out uvec4 o")
    };
    assert!(len(&bits(" + 0.0"), RGBA8) > len(&bits(""), RGBA8), "an integer output keeps the bits");
}

/// A value in several lanes, and a constant alpha, are read where they are:
/// the output costs the tail's four moves and no copy before them.
#[test]
fn a_colour_output_reads_through_copies() {
    let len = |body: &str| groups(&compile(&shader("", body), RGBA8));
    let bare = len("o = vec4(v.x * v.y);");
    assert_eq!(len("float n = v.x * v.y; vec4 c = vec4(vec3(n), 1.0); o = c;"), bare);
    let copies = shader("", "vec3 c = vec3(v.x * v.y); vec4 r = vec4(c, 1.0); o = r;");
    let plain = shader("", "vec3 c = vec3(v.x * v.y); vec4 r = vec4(c, 1.0 + zero); o = r;");
    same("copies", RGBA8, &copies, &plain);
}

/// glmark2 terrain's fragment programs the folds were made for, by the
/// corpus's names, and the most groups each may take: what it took when the
/// folds landed, less the moves before the pack since a colour is built in
/// its place (tests/pvr_output_placement.rs).
const TERRAIN: [(&str, &str, usize); 7] = [
    ("noise", "terrain-1637be2eef2e8a5e.frag.glsl", 1231),
    ("bloom h", "terrain-e043e1e89bacfac4.frag.glsl", 53),
    ("bloom v", "terrain-bdfd8dd627aa0bf2.frag.glsl", 53),
    ("tilt-shift h", "terrain-bbba1ac2cdc22b1a.frag.glsl", 88),
    ("tilt-shift v", "terrain-8c8662245addb598.frag.glsl", 88),
    ("normal map", "terrain-c549a79aadfd095b.frag.glsl", 63),
    ("overlay", "terrain-895a73bccb0398fc.frag.glsl", 42),
];

#[test]
#[ignore = "needs the glmark2 corpus: GLMARK2_CORPUS (tools/hostharness/glmark2/run.sh)"]
fn terrain_programs_are_no_longer_than_the_folds_left_them() {
    let dir = std::env::var("GLMARK2_CORPUS").unwrap_or_else(|_| "build/glmark2-host/shaders".into());
    let mut over = Vec::new();
    for (name, file, most) in TERRAIN {
        let path = std::path::Path::new(&dir).join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let n = groups(&compile(&text, RGBA8));
        println!("powervr: terrain {name}: {n} groups");
        if n > most {
            over.push(format!("{name}: {n} groups, over {most}"));
        }
    }
    assert!(over.is_empty(), "{over:?}");
}
