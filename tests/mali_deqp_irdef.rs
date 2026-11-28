// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irdef_*` (plan #387, item
//! irdefect-design; `docs/notes/mali-irdef.md`): the dEQP-GLES2 shapes that
//! still end in `MaliError::Defect(Defect::IrIndex)` and had no reference
//! taken from dEQP's own program. The note names the six root causes R1 to
//! R6 with the function to fix for each; the shapes other references already
//! draw (`deqp_irindex*`, `deqp_highpfs_{l3,m4}_*`, `deqp_t4gap_*`) are not
//! drawn again.
//!
//! | reference | dEQP-GLES2.functional case | root cause |
//! |---|---|---|
//! | `m4_add_mat4`, `m4_sub_mat4` | `shaders.matrix.{add,sub}.dynamic_mediump_mat4_mat4_fragment` | R1 |
//! | `m4_addassign`, `m4_subassign` | `shaders.matrix.{add,sub}_assign.dynamic_mediump_mat4_fragment` | R1 |
//! | `m4_preinc`, `m4_predec` | `shaders.matrix.pre_{increment,decrement}.dynamic_mediump_mat4_fragment` | R1 |
//! | `intwide_combined_56` | `shaders.random.scalar_conversion.combined.56` | R4 |
//! | `loop_tex_discard`, `loop_tex_discard_fn` | `shaders.discard.{static_loop_texture,function_static_loop_texture}` | R5 |
//! | `chain_bool_mat4` | `uniform_api.random.99` | R6 |
//!
//! Every pair is verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! (HOST-ONLY, at 7183f671) and every reference was drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_irdef_<shape>
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`), its
//! `.nir.sha` with `tools/mali/nir_refs.sh 'deqp_irdef_*'`. `tests/mali_ref`
//! does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds its whole refusal text ([`REFUSED`]). The fix that lifts one moves it
//! to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other words than
//! Mesa's) in the same commit, drops its `#[ignore]` and updates the note.
//! [`MINIMAL`] holds, per root cause, the smallest shader that meets the
//! defect next to a neighbour that does not; `minimal_pairs` pins both, so a
//! root cause whose dEQP shapes other files draw (R2, R3) is pinned here too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irdef
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a fix made byte-equal, without the `deqp_irdef_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

const IR_INDEX: &str = "Valhall back end defect: an invariant of the pipeline did not hold (IrIndex)";

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("chain_bool_mat4", IR_INDEX),
    ("intwide_combined_56", IR_INDEX),
    ("loop_tex_discard", IR_INDEX),
    ("loop_tex_discard_fn", IR_INDEX),
    ("m4_add_mat4", IR_INDEX),
    ("m4_addassign", IR_INDEX),
    ("m4_predec", IR_INDEX),
    ("m4_preinc", IR_INDEX),
    ("m4_sub_mat4", IR_INDEX),
    ("m4_subassign", IR_INDEX),
];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("chain_bool_mat4", 10),
    ("intwide_combined_56", 12),
    ("loop_tex_discard", 17),
    ("loop_tex_discard_fn", 17),
    ("m4_add_mat4", 35),
    ("m4_addassign", 35),
    ("m4_predec", 38),
    ("m4_preinc", 38),
    ("m4_sub_mat4", 35),
    ("m4_subassign", 35),
];

/// R6: `v *= compare_bool(u, false); v *= compare_mat4(..)` in the vertex
/// shader (`vs_chain_step` drops the product's value from the order).
#[test]
#[ignore = "refused: Defect(IrIndex), R6; pinned by refusals_pinned"]
fn chain_bool_mat4() {
    mali_ref::assert_matches("deqp_irdef_chain_bool_mat4");
}

/// R4: `l - vec4(k, ..) - vec4(int(j), i, ..)` of two int uniforms, with
/// the vertex shader of the `combined` case (`op` makes no `IntWide`).
#[test]
#[ignore = "refused: Defect(IrIndex), R4; pinned by refusals_pinned"]
fn intwide_combined_56() {
    mali_ref::assert_matches("deqp_irdef_intwide_combined_56");
}

/// R5: a look-up with a computed coordinate inside an unrolled loop,
/// tested by a discard (`select` places the look-up before its coordinate).
#[test]
#[ignore = "refused: Defect(IrIndex), R5; pinned by refusals_pinned"]
fn loop_tex_discard() {
    mali_ref::assert_matches("deqp_irdef_loop_tex_discard");
}

/// R5: the same loop in a function `main` calls.
#[test]
#[ignore = "refused: Defect(IrIndex), R5; pinned by refusals_pinned"]
fn loop_tex_discard_fn() {
    mali_ref::assert_matches("deqp_irdef_loop_tex_discard_fn");
}

/// R1: `v_mat4 + u_in1`, the column sum `res[0].xyz + res[1].yzw + ..`
/// (`lane_tree` pairs a lane the colour reads with one it does not).
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_add_mat4() {
    mali_ref::assert_matches("deqp_irdef_m4_add_mat4");
}

/// R1: `res = v_mat4; res += u_in1;`.
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_addassign() {
    mali_ref::assert_matches("deqp_irdef_m4_addassign");
}

/// R1: `res = --m;` of the mat4 varying.
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_predec() {
    mali_ref::assert_matches("deqp_irdef_m4_predec");
}

/// R1: `res = ++m;` of the mat4 varying.
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_preinc() {
    mali_ref::assert_matches("deqp_irdef_m4_preinc");
}

/// R1: `v_mat4 - u_in1`.
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_sub_mat4() {
    mali_ref::assert_matches("deqp_irdef_m4_sub_mat4");
}

/// R1: `res = v_mat4; res -= u_in1;`.
#[test]
#[ignore = "refused: Defect(IrIndex), R1; pinned by refusals_pinned"]
fn m4_subassign() {
    mali_ref::assert_matches("deqp_irdef_m4_subassign");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_irdef_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<usize, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word")));
        }
        n += 1;
    }
    Some(Ok(n))
}

/// Every reference on disk parses: both shaders are there, the trace is the
/// reference's own (`deqp_ref.sh` names it after the prefix), `vs.position`
/// and `fs.fragment` have 64-bit hex words, `fs.fragment` has the count of
/// [`FS_WORDS`], and the `.license` files and the `.nir.sha` are beside it.
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_irdef_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_irdef_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_irdef_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_irdef_{name}.trace"));
        }
        for ext in ["vert.license", "frag.license", "nir.sha"] {
            if !std::path::Path::new(&format!("tools/mali/testdata/deqp_irdef_{name}.{ext}")).is_file() {
                bad.push(format!("{name}: no .{ext}"));
            }
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None if region == "vs.varying" => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "fs.fragment" && n != *fs_words {
                        bad.push(format!("{name}: fs.fragment has {n} words, FS_WORDS says {fs_words}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_irdef_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_irdef_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_irdef_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_irdef_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_irdef_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// A mediump vec4 varying `m`.
const VS_VEC4: &str = "attribute highp vec4 a_position;
attribute mediump vec4 a_m;
varying mediump vec4 m;
void main() { gl_Position = a_position; m = a_m; }
";

/// A mediump mat3 varying `m` (three loads once the link has packed it).
const VS_MAT3: &str = "attribute highp vec4 a_position;
attribute mediump vec3 a0;
attribute mediump vec3 a1;
attribute mediump vec3 a2;
varying mediump mat3 m;
void main() { gl_Position = a_position; m = mat3(a0, a1, a2); }
";

/// Two mediump vec4 varyings, `m` for the colour and `q` for a coordinate.
const VS_TWO: &str = "attribute highp vec4 a_position;
attribute highp vec4 a_c;
varying mediump vec4 m;
varying mediump vec4 q;
void main() { gl_Position = a_position; m = vec4(a_c.xyz, 1.0); q = a_c; }
";

/// The fragment shader of the vertex pairs (R6).
const FS_FLOAT: &str = "varying mediump float v;
void main() { gl_FragColor = vec4(v, v, v, 1.0); }
";

/// dEQP's uniform_api compare functions, as the R6 vertex shaders use them.
macro_rules! vs_chain {
    ($body:literal) => {
        concat!(
            "attribute highp vec4 a_position;\n",
            "varying mediump float v;\n",
            "uniform bool u_b;\n",
            "uniform mediump vec4 u_v;\n",
            "mediump float compare_float(mediump float a, mediump float b) { return abs(a - b) < 0.05 ? 1.0 : 0.0; }\n",
            "mediump float compare_vec4(mediump vec4 a, mediump vec4 b) { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }\n",
            "mediump float compare_bool(bool a, bool b) { return a == b ? 1.0 : 0.0; }\n",
            "void main() { gl_Position = a_position; ",
            $body,
            " }\n"
        )
    };
}

/// The outcome of a [`MINIMAL`] neighbour: it compiles, or it is refused
/// by name with exactly this text.
const COMPILES: Option<&str> = None;

const TEX_COORD: &str =
    "Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet";

/// A row of [`MINIMAL`]: (the root cause, the vertex and fragment shader
/// that meet `Defect(IrIndex)`, the neighbour pair, the neighbour's outcome).
type Minimal = (&'static str, [&'static str; 2], [&'static str; 2], Option<&'static str>);

/// Per root cause of `docs/notes/mali-irdef.md`, a program that meets the
/// defect and a neighbour that differs only in what the root cause needs.
const MINIMAL: &[Minimal] = &[
    (
        "R1 sum",
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m; uniform vec4 u;
             void main() { gl_FragColor = vec4((m + u).zwx, 1.0); }",
        ],
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m; uniform vec4 u;
             void main() { gl_FragColor = vec4((m + u).xyz, 1.0); }",
        ],
        COMPILES,
    ),
    (
        "R1 product",
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m; uniform vec4 u;
             void main() { gl_FragColor = vec4((m * u).zwx, 1.0); }",
        ],
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m; uniform vec4 u;
             void main() { gl_FragColor = vec4((m * u).xyz, 1.0); }",
        ],
        COMPILES,
    ),
    (
        "R2",
        [
            VS_MAT3,
            "precision mediump float; varying mat3 m; uniform mat3 r;
             void main() {
                 vec3 d = max(max(abs(m[0]-r[0]), abs(m[1]-r[1])), abs(m[2]-r[2]));
                 bool ok = all(lessThanEqual(d, vec3(0.05)));
                 gl_FragColor = vec4(ok, ok, ok, 1.0);
             }",
        ],
        [
            VS_MAT3,
            "precision mediump float; varying mat3 m; uniform vec3 r;
             void main() {
                 bool ok = all(lessThanEqual(abs(m[0]-r), vec3(0.05)));
                 gl_FragColor = vec4(ok, ok, ok, 1.0);
             }",
        ],
        COMPILES,
    ),
    (
        "R3",
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m;
             void main() { bool b = m.x > 0.0; bool c = m.y > 0.0; gl_FragColor = vec4(float(b), float(c), 0.0, 1.0); }",
        ],
        [
            VS_VEC4,
            "precision mediump float; varying vec4 m;
             void main() { bool b = m.x > 0.0; gl_FragColor = vec4(float(b), 0.0, 0.0, 1.0); }",
        ],
        COMPILES,
    ),
    (
        "R4",
        [
            VS_VEC4,
            "precision mediump float; uniform mediump int j; uniform mediump int i;
             void main() { gl_FragColor = vec4(1.0) - vec4(j, i, 0.0, 0.0); }",
        ],
        [
            VS_VEC4,
            "precision mediump float; uniform mediump int j; uniform mediump int i;
             void main() { gl_FragColor = vec4(1.0) + vec4(j, i, 0.0, 0.0); }",
        ],
        COMPILES,
    ),
    (
        "R5",
        [
            VS_TWO,
            "precision mediump float; varying vec4 m; varying vec4 q; uniform sampler2D t;
             void main() {
                 gl_FragColor = m;
                 for (int i = 0; i < 1; i++) { if (texture2D(t, q.xy*0.25+0.5).x < 0.7) discard; }
             }",
        ],
        [
            VS_TWO,
            "precision mediump float; varying vec4 m; varying vec4 q; uniform sampler2D t;
             void main() {
                 gl_FragColor = m;
                 if (texture2D(t, q.xy*0.25+0.5).x < 0.7) discard;
             }",
        ],
        Some(TEX_COORD),
    ),
    (
        "R6",
        [vs_chain!("v = 1.0; v *= compare_bool(u_b, false); v *= compare_vec4(u_v, vec4(0.0));"), FS_FLOAT],
        [vs_chain!("v = 1.0; v *= compare_bool(u_b, true); v *= compare_vec4(u_v, vec4(0.0));"), FS_FLOAT],
        COMPILES,
    ),
];

/// Each root cause's minimal pair: the first program meets exactly
/// `Defect(IrIndex)`, its neighbour has its pinned outcome. The fix of a
/// root cause flips its first program; the row then goes, or names what the
/// program meets next.
#[test]
fn minimal_pairs() {
    let mut changed = Vec::new();
    for (cause, defect, neighbour, outcome) in MINIMAL {
        match mali_ref::compile_pair(defect[0], defect[1]) {
            Ok(_) => changed.push(format!("{cause}: the program that met the defect now compiles")),
            Err(e) => {
                if e != IR_INDEX {
                    changed.push(format!("{cause}: the defect changed to {e:?}"));
                }
            }
        }
        match (mali_ref::compile_pair(neighbour[0], neighbour[1]), outcome) {
            (Ok(_), None) => {}
            (Ok(_), Some(text)) => changed.push(format!("{cause}: the neighbour now compiles (was {text:?})")),
            (Err(e), None) => changed.push(format!("{cause}: the neighbour is now refused: {e}")),
            (Err(e), Some(text)) => {
                if e != *text {
                    changed.push(format!("{cause}: the neighbour's refusal changed to {e:?}"));
                }
            }
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
