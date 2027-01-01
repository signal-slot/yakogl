// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Self-test of `tests/mali_ref/mod.rs`, the shared byte-compare of a Mali
//! program against an expect.json reference. Two references the compiler
//! already matches (`tools/mali/testdata/cases.txt`: `tri` and
//! `tri_varying`, every region `equal`), a changed shader that must differ,
//! one refused shape and the gap-or-compile check, that a refusal pin fails
//! on other words unless marked, the uniform words of
//! each GL type, and the struct member values of the `deqp_fclane2_*`
//! references against gl_ref.py's
//! (python3, a `GAP` without it) and against the words of their FAU, and
//! the stages compared of a reference whose vertex shader reads a cube map
//! (both stages; with `report-es2` the fragment stage and the layered form
//! of the vertex stage) beside an ordinary one's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_ref_selftest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn tri_matches_its_reference() {
    mali_ref::assert_matches("tri");
}

#[test]
fn tri_varying_matches_its_reference() {
    mali_ref::assert_matches("tri_varying");
}

#[test]
fn a_changed_shader_is_reported_with_a_word_diff() {
    let r = mali_ref::Reference::load("tri");
    let fs = r.fs.replace("vec4(1.0, 0.0, 0.0, 1.0)", "vec4(0.0, 1.0, 0.0, 1.0)");
    assert_ne!(fs, r.fs);
    let pair = mali_ref::compile_pair(&r.vs, &fs).expect("the changed pair compiles");
    let d = mali_ref::differences(&r, &pair);
    assert!(!d.is_empty(), "a different colour must differ from the reference");
    assert!(d.iter().any(|m| m.starts_with("fs.fragment")), "{d:?}");
    assert!(d.iter().all(|m| !m.starts_with("vs.")), "{d:?}");
}

/// An ordinary reference (no cube in its vertex shader) is compared in both
/// stages on every build.
#[test]
fn an_ordinary_reference_is_compared_in_both_stages() {
    let r = mali_ref::Reference::load("tri_varying");
    assert!(!mali_ref::layered_vertex_cube(&r));
    let mut pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    assert_eq!(mali_ref::differences(&r, &pair), Vec::<String>::new());
    pair.vs.code[0] ^= 1;
    pair.fs.code[0] ^= 1;
    let d = mali_ref::differences(&r, &pair);
    assert!(d.iter().any(|m| m.starts_with("vs.position")), "{d:?}");
    assert!(d.iter().any(|m| m.starts_with("fs.fragment")), "{d:?}");
}

/// A reference whose vertex shader reads a cube map. A build that reports
/// ES 2.0 reads that cube as six array layers: the fragment stage is
/// compared with Mesa's words, the vertex stage with the layered form. Any
/// other build compares both stages with Mesa's words.
#[test]
fn a_vertex_cube_reference_is_compared_by_the_build() {
    let es2 = cfg!(feature = "report-es2");
    let r = mali_ref::Reference::load("deqp_texcoord_uapi_struct_cube_both");
    assert_eq!(mali_ref::layered_vertex_cube(&r), es2);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    assert_eq!(mali_ref::differences_but_cap(&r, &pair), Vec::<String>::new());
    /* the layered form is what only the ES 2.0 build's vertex stage has */
    assert_eq!(mali_ref::unlayered(&pair.vs.code).is_none(), es2);
    let mut wrong = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    wrong.fs.code[0] ^= 1;
    let d = mali_ref::differences(&r, &wrong);
    assert!(d.iter().any(|m| m.starts_with("fs.fragment")), "a wrong fragment word: {d:?}");
    /* a vertex stage without the read is a difference on both builds */
    let tri = mali_ref::Reference::load("tri");
    let mut wrong = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    wrong.vs = mali_ref::compile_pair(&tri.vs, &tri.fs).expect("the pair compiles").vs;
    let d = mali_ref::differences(&r, &wrong);
    assert!(d.iter().any(|m| m.starts_with("vs")), "another vertex program: {d:?}");
}

/// A `textureCube` whose result is overwritten samples nothing: Mesa's
/// vertex words have no cube look-up, so both stages are compared with them
/// on every build.
#[test]
fn an_unread_vertex_cube_is_compared_in_both_stages() {
    let r = mali_ref::Reference::load("deqp_snir_texub_texv24");
    assert!(r.vs.contains("textureCube"));
    assert!(!mali_ref::layered_vertex_cube(&r));
}

/// A vertex shader that writes gl_PointSize is compared by its position
/// program without the store (the reference's draw is of triangles), with
/// the secondary offset counted from that program and Mesa's FAU table.
#[test]
fn a_point_size_shader_is_compared_by_its_no_psiz_program() {
    let r = mali_ref::Reference::load("deqp_varylink_va_multi3");
    assert!(r.vs.contains("gl_PointSize"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    assert!(pair.vs.no_psiz.is_some_and(|off| off > 0), "a no_psiz copy after the position program");
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{}", d.join("\n"));
}

/// A shape refused by construction: one local past the locals table's
/// 512 (nir.rs `MAX_LOCALS`), whatever the back end lowers.
#[test]
fn a_program_too_large_is_refused_as_a_gap() {
    let locals = mali_ref::too_large_expression("p");
    let vs = format!("attribute vec4 p; void main() {{ {locals} gl_Position = a499; }}");
    let fs = "precision mediump float; void main(){ gl_FragColor = vec4(1.0); }";
    let e = mali_ref::compile_pair(&vs, fs).err().expect("a program this large is refused");
    assert!(mali_ref::is_gap(&e), "refused with no gap's message: {e}");
}

/// A gap's shape passes [`mali_ref::assert_gap_or_compiles`] refused or
/// compiled: a vertex loop of a run-time bound that stores an output, and a
/// pair that compiles.
#[test]
fn a_gap_or_a_compile_both_pass() {
    let vs = "attribute vec2 pos; uniform int n; void main(){ for (int i = 0; i < n; i++) gl_Position = vec4(pos, 0.0, 1.0); }";
    let fs = "precision mediump float; void main(){ gl_FragColor = vec4(1.0); }";
    mali_ref::assert_gap_or_compiles(vs, fs, "a loop in a vertex shader");
    let r = mali_ref::Reference::load("tri");
    mali_ref::assert_gap_or_compiles(&r.vs, &r.fs, "anything");
    mali_ref::assert_gap_or_compiles_ref("tri", "anything");
}

/// A program that compiles to other words than its reference's fails
/// [`mali_ref::refusal_change`] (here through
/// [`mali_ref::reference_change`], with `tri`'s fragment shader changed)
/// unless it is marked as differing.
#[test]
fn other_words_fail_a_refusal_pin_unless_marked() {
    use mali_ref::Product;
    let mut r = mali_ref::Reference::load("tri");
    assert_eq!(mali_ref::reference_change(&r, "anything", Product::Equal), None);
    r.fs = "precision mediump float; void main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }".to_string();
    let m = mali_ref::reference_change(&r, "anything", Product::Equal).expect("other words fail");
    assert!(m.starts_with("tri: compiles to other words than its reference"), "{m}");
    assert_eq!(mali_ref::reference_change(&r, "anything", Product::Differs), None);
}

/// A `gm2_*` reference with uniforms that was drawn without
/// `--uniform-values` is compared as it was drawn: no difference.
#[test]
fn a_refusal_pin_compares_a_reference_as_it_was_drawn() {
    assert_eq!(mali_ref::refusal_change("gm2_fma_1", "anything"), None);
}

#[test]
#[should_panic(expected = "but the pair compiles")]
fn a_pair_that_compiles_is_not_refused() {
    let r = mali_ref::Reference::load("tri");
    mali_ref::assert_refused(&r.vs, &r.fs, "anything");
}

/// The word `gl_ref.py --uniform-values` leaves in a reference follows the
/// uniform's GL type, as Mesa uploads it (measured: the ivec3 of
/// `deqp_intval_reslib_mixed_fs` is `00000010 00000011 00000012`, the bvec3
/// of `deqp_intval_reslib_bvec_fs` is `ffffffff 00000000 ffffffff`).
#[test]
fn a_uniform_word_follows_its_gl_type() {
    use yakogl::gl::consts as gl;
    let ty = |t: u32| u16::try_from(t).expect("a GL type fits 16 bits");
    let names = ["u_f".to_string(), "u_i".to_string(), "u_b".to_string()];
    let rows = [
        ("u_f".to_string(), 0, 2, ty(gl::GL_FLOAT_VEC2)),
        ("u_i".to_string(), 2, 3, ty(gl::GL_INT_VEC3)),
        ("u_b".to_string(), 5, 3, ty(gl::GL_BOOL_VEC3)),
    ];
    let words: Vec<u32> = (0..8).map(|d| mali_ref::uniform_value(&names, &[], &rows, d)).collect();
    assert_eq!(words, [16f32.to_bits(), 17f32.to_bits(), 32, 33, 34, u32::MAX, 0, u32::MAX]);
}

/// The uniforms of GLSL ES 3.00: a `uint` or `uvecN` is its integer, and a
/// matrix of three rows is counted packed over its 4-dword columns, a
/// mat3x4 (12 dwords as a mat3) without a gap. The words are gl_ref.py's
/// (`uniform_settings()`; `GAP` without python3), and a member of a uniform
/// block, which it does not set, is 0 and takes no uniform's place.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_uniform_word_is_gl_refs() {
    let vs = "#version 300 es\nin vec4 p; void main() { gl_Position = p; }";
    let fs = "#version 300 es\nprecision highp float; precision highp int;\n\
              layout(std140) uniform B { uniform vec4 bv; mat4 bm; } b;\n\
              uniform uvec3 uv; uniform N { layout(row_major) mat2 n0, n1[2]; };\n\
              uniform uint us; uniform mat2x3 m23; uniform mat3x4 m34; uniform mat4x3 m43;\n\
              uniform mat3x2 m32; uniform mat3 m33;\n\
              layout(location = 0) out vec4 o;\n\
              void main() { o = b.bv + b.bm[1] + vec4(n0[0], n1[1][0]) + vec4(uv, us)\n\
              + vec4(m23[1], m43[3].x) + m34[2] + vec4(m32[2], m33[2].yz); }";
    let names: Vec<String> = mali_ref::uniform_leaves(vs, fs).into_iter().map(|l| l.0).collect();
    assert_eq!(names, ["uv", "us", "m23", "m34", "m43", "m32", "m33"]);
    let blocks = mali_ref::block_names(vs, fs);
    assert_eq!(blocks, ["b", "n0", "n1"]);
    let rows = fragment_rows(fs);
    /* the words of a row without the padding after a column of three */
    let words = |name: &str, column: u16, rows_of: u16| -> Vec<u32> {
        let row = rows.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("{name}: no row in {rows:?}"));
        (0..row.2)
            .filter(|d| d % column < rows_of)
            .map(|d| mali_ref::uniform_value(&names, &blocks, &rows, row.1 + d))
            .collect()
    };
    for block in ["b.bv", "b.bm", "n0", "n1"] {
        assert!(words(block, 1, 1).iter().all(|w| *w == 0), "{block}: a block's member is not set");
    }
    let float = |k: u32, n: u32| (0..n).map(|c| ((16 * (k + 1) + c) as f32).to_bits()).collect::<Vec<_>>();
    let ours = [
        words("uv", 4, 3),
        words("us", 1, 1),
        words("m23", 4, 3),
        words("m34", 4, 4),
        words("m43", 4, 3),
        words("m32", 2, 2),
        words("m33", 4, 3),
    ];
    assert_eq!(ours, [vec![16, 17, 18], vec![32], float(2, 6), float(3, 12), float(4, 12), float(5, 6), float(6, 9)]);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let id = std::process::id();
    let (v, f) = (dir.join(format!("mali_ref_es3.{id}.vert")), dir.join(format!("mali_ref_es3.{id}.frag")));
    std::fs::write(&v, vs).and_then(|()| std::fs::write(&f, fs)).expect("the test's directory takes the texts");
    let tools = format!("{}/tools/mali", env!("CARGO_MANIFEST_DIR"));
    let run = std::process::Command::new("python3").args(["-I", "-c", GL_REF_SETTINGS, &tools]).args([&v, &f]).output();
    for text in [v, f] {
        std::fs::remove_file(text).expect("the text is removed");
    }
    let out = match run {
        Ok(o) => o,
        Err(e) => {
            println!("GAP an_es3_uniform_word_is_gl_refs: python3 does not run ({e})");
            return;
        }
    };
    assert!(out.status.success(), "gl_ref.py: {}", String::from_utf8_lossy(&out.stderr));
    let theirs: Vec<Vec<u32>> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let float = !w[1].starts_with('u');
            let word = |v: &&str| {
                let v: f64 = v.parse().expect("a value");
                if float {
                    (v as f32).to_bits()
                } else {
                    v as u32
                }
            };
            w[2..].iter().map(word).collect()
        })
        .collect();
    assert_eq!(ours.to_vec(), theirs, "gl_ref.py's values");
}

/// The `deqp_fclane2_*` references, drawn with their struct members set.
const STRUCT_SHAPES: &[&str] = &[
    "deqp_fclane2_struct_basic_float",
    "deqp_fclane2_struct_basic_int",
    "deqp_fclane2_struct_basic_bool",
    "deqp_fclane2_struct_arrmember_float",
    "deqp_fclane2_struct_array_float",
    "deqp_fclane2_struct_nested_float",
];

/// The fragment shader's uniform rows as the front end reflects them
/// (name, first dword, dwords, GL type), the rows the code generator's
/// record carries: the code generator refuses these shapes, so this asks
/// the front end (`reflect::interface`).
fn fragment_rows(fs: &str) -> Vec<(String, u16, u16, u16)> {
    use yakogl::shaderc::online::{arena::Arena, reflect, sema::Stage};
    let mut buf = vec![0u8; 4 << 20];
    let a = Arena::new(&mut buf);
    let i = reflect::interface(&a, Stage::Fragment, fs).unwrap_or_else(|e| panic!("the front end reads it: {e:?}"));
    i.reflection
        .uniforms
        .iter()
        .filter(|u| u.dword_off != reflect::NO_BLOCK)
        .map(|u| (u.name.to_string(), u.dword_off, u.dwords, u.gl_type))
        .collect()
}

/// Every block dword of the fragment rows, in row order, as
/// `mali_ref::uniform_value` gives it for the reference's draw.
fn member_words(r: &mali_ref::Reference) -> Vec<u32> {
    let names: Vec<String> = mali_ref::uniform_leaves(&r.vs, &r.fs).into_iter().map(|l| l.0).collect();
    let rows = fragment_rows(&r.fs);
    assert!(rows.iter().all(|r| r.0.contains('.')), "{}: struct-member rows only: {rows:?}", r.name);
    rows.iter().flat_map(|row| row.1..row.1 + row.2).map(|d| mali_ref::uniform_value(&names, &[], &rows, d)).collect()
}

/// The fragment program's FAU words of a reference's expect.json.
fn fragment_fau(r: &mali_ref::Reference) -> Vec<u32> {
    let fs = &r.json[r.json.find("\"fs.fragment\"").expect("an fs.fragment region")..];
    let fau = &fs[fs.find("\"fau\": [").expect("a fau list") + 8..];
    fau[..fau.find(']').expect("the end of the fau list")]
        .split(',')
        .map(|w| w.trim().trim_matches('"'))
        .filter(|w| !w.is_empty())
        .map(|w| u32::from_str_radix(w, 16).expect("a hex FAU word"))
        .collect()
}

/// The struct-member values of every `deqp_fclane2_*` shape are the words
/// Mesa uploaded in its draw: the member words, in declaration order, are
/// one run of the reference's fragment FAU (16.0, 32.0, ... as fp32 for a
/// mediump float member, 16, 32, ... for an int). Of `_basic_bool` Mesa
/// pushes the same five words in another order (its program reads `m0`
/// negated, `.not`), so there the run holds the same words. The references
/// are not in `DRAWN_WITHOUT_MEMBERS`, so `differences` compares with these
/// values.
#[test]
fn struct_member_values_are_mesas_fau_words() {
    let sorted = |w: &[u32]| {
        let mut w = w.to_vec();
        w.sort_unstable();
        w
    };
    for name in STRUCT_SHAPES {
        assert!(!mali_ref::DRAWN_WITHOUT_MEMBERS.contains(name), "{name}: in DRAWN_WITHOUT_MEMBERS");
        let r = mali_ref::Reference::load(name);
        let ours = member_words(&r);
        let fau = fragment_fau(&r);
        let found = fau.windows(ours.len()).any(|w| {
            if name.ends_with("_bool") {
                sorted(w) == sorted(&ours)
            } else {
                w == ours.as_slice()
            }
        });
        assert!(found, "{name}: the member words {ours:08x?} are not a run of the reference's FAU {fau:08x?}");
    }
}

/// What `gl_ref.uniform_settings()` (gl_ref.py's `--uniform-values`) sets:
/// one line per uniform, its GL name, type and values.
const GL_REF_SETTINGS: &str = r#"
import sys
sys.path.insert(0, sys.argv[1])
import gl_ref
vs, fs = open(sys.argv[2]).read(), open(sys.argv[3]).read()
for leaf, ty, floats, values in gl_ref.uniform_settings(vs, fs):
    print(leaf, ty, " ".join(str(v) for v in values))
"#;

/// The member values the module computes are gl_ref.py's: for each
/// `deqp_fclane2_*` shape, `gl_ref.uniform_settings()` gives the same GL
/// names and types in the same order as `mali_ref::uniform_leaves`, and its
/// values, as Mesa uploads them (fp32 bits, the integer, a true bool all
/// ones), are the words `mali_ref::uniform_value` gives the front end's
/// rows. Without python3 this prints `GAP` and checks nothing (a gap, not
/// a pass); `struct_member_values_are_mesas_fau_words` checks the values
/// against the references' words without it.
#[test]
fn struct_member_values_match_gl_ref() {
    let root = env!("CARGO_MANIFEST_DIR");
    for name in STRUCT_SHAPES {
        let p = format!("{root}/tools/mali/testdata/{name}");
        let tools = format!("{root}/tools/mali");
        let (vert, frag) = (format!("{p}.vert"), format!("{p}.frag"));
        let out = match std::process::Command::new("python3")
            .args(["-I", "-c", GL_REF_SETTINGS, &tools, &vert, &frag])
            .output()
        {
            Ok(o) => o,
            Err(e) => {
                println!("GAP struct_member_values_match_gl_ref: python3 does not run ({e})");
                return;
            }
        };
        assert!(out.status.success(), "{name}: gl_ref.py: {}", String::from_utf8_lossy(&out.stderr));
        let theirs: Vec<(String, String, Vec<f64>)> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                (w[0].to_string(), w[1].to_string(), w[2..].iter().map(|v| v.parse().expect("a value")).collect())
            })
            .collect();
        let r = mali_ref::Reference::load(name);
        let names: Vec<(String, String)> = theirs.iter().map(|t| (t.0.clone(), t.1.clone())).collect();
        assert_eq!(mali_ref::uniform_leaves(&r.vs, &r.fs), names, "{name}: the members and their order");
        let want: Vec<u32> = theirs
            .iter()
            .flat_map(|(_, ty, values)| {
                let float = matches!(ty.as_str(), "float" | "vec2" | "vec3" | "vec4" | "mat2" | "mat3" | "mat4");
                let boolean = ty.starts_with("bool") || ty.starts_with("bvec");
                values.iter().map(move |&v| match (float, boolean) {
                    (true, _) => (v as f32).to_bits(),
                    (_, true) if v != 0.0 => u32::MAX,
                    (_, true) => 0,
                    _ => v as i64 as u32,
                })
            })
            .collect();
        assert_eq!(member_words(&r), want, "{name}: the member words");
    }
}

/// A reference in `DRAWN_WITHOUT_MEMBERS` was drawn without its members'
/// values and keeps every uniform word 0:
/// `deqp_unitype_vsstruct_partial` compiles and matches that way.
#[test]
fn an_older_struct_reference_keeps_zero_uniforms() {
    let r = mali_ref::Reference::load("deqp_unitype_vsstruct_partial");
    assert!(mali_ref::DRAWN_WITHOUT_MEMBERS.contains(&r.name.as_str()));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    assert!(pair.vs.uniforms.iter().any(|u| u.0.contains('.')), "a struct-member row");
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{}", d.join("\n"));
}

/// The measure of tools/mali/route.sh ([`mali_ref::measure_list`]): with YAKOGL_MALI_MEASURE_LIST naming a
/// list file, one row per line on stdout (YAKOGL_MALI_MEASURE_SHARD=k/n
/// takes the k-th of n shares). Without it, the self-test of the rows.
#[test]
fn the_measure_reads_a_list() {
    if let Some(list) = std::env::var_os("YAKOGL_MALI_MEASURE_LIST") {
        let shard = std::env::var("YAKOGL_MALI_MEASURE_SHARD")
            .ok()
            .and_then(|s| s.split_once('/').and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?))))
            .unwrap_or((0, 1));
        mali_ref::measure_list(std::path::Path::new(&list), shard);
        return;
    }
    use mali_ref::{measure, measure_row, Rule, StageVerdict};
    let tri = mali_ref::Reference::load("tri");
    let m = measure(&tri.vs, &tri.fs, Some(&tri.json), Rule::Either);
    assert_eq!((m.verdict, &m.vs, &m.fs), ("EQUAL", &StageVerdict::Equal, &StageVerdict::Equal));
    let digest = m.digest.clone().expect("a digest");
    assert_eq!(measure_row("tri", &m), format!("tri\tEQUAL\t{digest}\t-\tEQUAL\t-\tEQUAL\t-"));
    /* the same program against another program's reference: one digest */
    let other = mali_ref::Reference::load("tri_varying");
    let m = measure(&tri.vs, &tri.fs, Some(&other.json), Rule::Values);
    assert_eq!(m.verdict, "DIFFER", "{}", m.detail);
    assert_eq!(m.digest.as_deref(), Some(digest.as_str()));
    assert!(m.detail.starts_with("vs: vs.varying: 0 words ours, 11 reference, first at word 0"), "{}", m.detail);
    let m = measure(&tri.vs, &tri.fs, None, Rule::Values);
    assert_eq!((m.verdict, &m.vs, &m.fs), ("NOREF", &StageVerdict::NoRef, &StageVerdict::NoRef));
    /* a refused vertex shader (`mali_ref::too_large_expression`): its
     * stage REFUSED with the log, the other stage compiled and BLOCKED. The
     * step is glCompileShader's on the old walks; with `mali-shader-nir` the
     * vertex shader's record waits for its program and the old walks refuse
     * it at glLinkProgram (`vs_linked`) */
    let locals = mali_ref::too_large_expression("p");
    let vs = format!("attribute vec4 p; void main() {{ {locals} gl_Position = a499; }}");
    let m = measure(&vs, &tri.fs, Some(&tri.json), Rule::Values);
    assert_eq!(m.verdict, "REFUSED", "{}", m.detail);
    let step = if m.detail.starts_with("vs_linked (") { "vs_linked (" } else { "vs (" };
    assert!(m.detail.starts_with(step), "{}", m.detail);
    assert!(matches!(&m.vs, StageVerdict::Refused(d) if d == &m.detail), "{:?}", m.vs);
    assert_eq!(m.fs, StageVerdict::Blocked);
    let row = measure_row("x", &m);
    assert!(row.starts_with(&format!("x\tREFUSED\t-\t{step}")), "{row}");
    assert_eq!(row.matches('\t').count(), 7, "eight fields: {row}");
}

/// Issue #8783: the measure reads each uniform word by the rule
/// [`mali_ref::differences`] uses (an `int` is its integer, a `bool` all
/// ones or 0, `gl_DepthRange` near, far, diff are 0, 1, 1, a mat3 is
/// counted packed over its 4-dword columns), so these references, which
/// their own tests assert byte-equal, measure EQUAL under both rules.
#[test]
fn the_measure_reads_uniform_words_as_the_tests_do() {
    for name in [
        "deqp_misc_cmp_ine0_hp",
        "deqp_unitype_depthrange_vs",
        "deqp_unitype_vsmat3_highp",
        "deqp_unitype_vsmat3_mediump",
        "deqp_intval_reslib_bvec_fs",
        "deqp_intval_uniapi_bool_vs",
    ] {
        let r = mali_ref::Reference::load(name);
        for rule in [mali_ref::Rule::Values, mali_ref::Rule::Either] {
            let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), rule);
            assert_eq!(m.verdict, "EQUAL", "{name} ({rule:?}): {}", m.detail);
        }
    }
}

/// A `null` entry in a reference's FAU list keeps its position (pan_shc
/// writes `null` for the words the driver fills): `fau_list` returns it as
/// `None`, so the words after it stay aligned.
#[test]
fn a_null_fau_entry_keeps_its_position() {
    let l = mali_ref::fau_list("[\"3f800000\", null, \"00000010\", null]").expect("a list");
    assert_eq!(l, vec![Some(0x3f80_0000), None, Some(0x10), None]);
    assert_eq!(mali_ref::fau_list("null"), None);
    /* the reference of deqp_res_algebraic_rewrite holds nulls and matches */
    mali_ref::assert_matches("deqp_res_algebraic_rewrite");
}
