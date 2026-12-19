// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! INTVAL I2, step A (plan #435, item intval-i2-ubo): the vertex uniforms of
//! `dEQP-GLES2.functional.uniform_api.random.3` and `.random.79` do not fit
//! the FAU's 128 words, and Mesa 26.2.1 loads the rest from uniform buffer 0
//! (`bi_opt_push_ubo`: `LD_PKA.i128` at every 16 bytes from the first word
//! not pushed, `tools/mali/testdata/deqp_ivtex_rand3*`, `deqp_ivtex_rand79*`).
//! The back end's fallback is `src/shaderc/online/mali/fau.rs` `push_ubo`
//! and `keep_loads`; each kept load's byte offset is an immediate of its
//! own, and `random.3`'s varying program has 295 distinct ones (86 of them
//! load offsets), past the 64 the constant histogram held. The histogram
//! now follows Mesa's `hash_table_u64` up to its 512-entry row
//! (`fau.rs` `MAX_CONSTANTS`).
//!
//! The two cases themselves are still refused before the back end, at the
//! vertex NIR's node table (`nir/nodes.rs` `MAX_NODES`, the "more than 2048
//! IR values" text; pinned in `tests/mali_deqp_intval_i1.rs`), and behind
//! it at the chain of more than 32 compare factors (`nir/mask_chain.rs`):
//! step B. So no whole reference is compared here. What is compared is the
//! uniform-load part, on shapes that reach it:
//!
//! * The reference's vertex shader cut down to its first statements, each
//!   statement's uniform operand read whole by a tree of dot products (no
//!   compare chain, no look-up): the uniform words read are the reference's
//!   up to there, so the words pushed are the same and the loads past the
//!   FAU are the reference's first ones (`LD_PKA` width and byte offset,
//!   one for one).
//! * 96 highp `vec4`s, 67 of them loaded: more than 64 distinct load
//!   offsets, which the old histogram refused ("more than 64 distinct
//!   immediates").
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intval_i2_ubo
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::fau::FauWord;
use yakogl::shaderc::online::mali::isa;

/// A fragment shader that reads the cases' varying and nothing else.
const PLAIN_FS: &str = "varying mediump float v_vtxOut;\n\
    void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";

/// One `LD_PKA` of uniform buffer 0: (32-bit words, byte offset).
type Load = (u32, u32);

fn text(w: u64) -> String {
    let mut s = String::new();
    isa::describe_word(w, &mut s).unwrap_or_else(|e| panic!("{w:016x}: {e:?}"));
    s
}

/// The `LD_PKA`s of a program, in program order: each one's width and the
/// byte offset its address source holds, an `IADD_IMM.i32`'s immediate or
/// a FAU word (`fau`, the word's value).
fn loads(code: &[u64], fau: &dyn Fn(usize) -> Option<u32>) -> Vec<Load> {
    let mut out = Vec::new();
    let mut imm = std::collections::HashMap::new();
    for &w in code {
        let t = text(w);
        let ops: Vec<&str> = t.split_whitespace().collect();
        if t.starts_with("IADD_IMM.i32") {
            let dest = ops[1].trim_end_matches(',').to_string();
            let v = ops.last().and_then(|v| v.strip_prefix("#0x")).expect("an immediate");
            imm.insert(dest, u32::from_str_radix(v, 16).expect("hex"));
        }
        let Some(rest) = t.strip_prefix("LD_PKA.i") else { continue };
        let bits: u32 = rest.split('.').next().and_then(|b| b.parse().ok()).expect("LD_PKA's width");
        let src = ops[2].trim_end_matches(',').trim_end_matches('^');
        let offset = match src.strip_prefix('u') {
            Some(u) => {
                let (slot, word) = u.split_once(".w").expect("a FAU word");
                let at = 2 * slot.parse::<usize>().expect("slot") + word.parse::<usize>().expect("word");
                fau(at).unwrap_or_else(|| panic!("{t}: FAU word {at} is not a constant"))
            }
            None => *imm.get(src).unwrap_or_else(|| panic!("{t}: no IADD_IMM.i32 sets {src}")),
        };
        out.push((bits / 32, offset));
    }
    out
}

/// The quoted hex strings of `key` in region `region` of an expect.json.
fn hexes(json: &str, region: &str, key: &str) -> Vec<String> {
    let r = &json[json.find(&format!("\"{region}\"")).expect("the region")..];
    let k = &r[r.find(&format!("\"{key}\"")).expect("the key")..];
    let body = &k[k.find('[').expect("a list") + 1..k.find(']').expect("a list")];
    body.split(',').map(|s| s.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty()).collect()
}

/// Mesa's `LD_PKA`s in the reference's position and varying programs.
fn reference_loads(r: &mali_ref::Reference) -> Vec<Load> {
    let mut all = Vec::new();
    for region in ["vs.position", "vs.varying"] {
        let code: Vec<u64> =
            hexes(&r.json, region, "words").iter().map(|h| u64::from_str_radix(h, 16).expect("hex")).collect();
        let fau: Vec<u32> =
            hexes(&r.json, region, "fau").iter().map(|h| u32::from_str_radix(h, 16).expect("hex")).collect();
        all.extend(loads(&code, &|i| fau.get(i).copied()));
    }
    all
}

/// Our `LD_PKA`s of a compiled vertex shader, by byte offset.
fn our_loads(vs: &str) -> Result<Vec<Load>, String> {
    let pair = mali_ref::compile_pair(vs, PLAIN_FS)?;
    let fau = |i: usize| match pair.vs.fau.get(i) {
        Some(FauWord::Constant(c)) => Some(*c),
        _ => None,
    };
    let mut l = loads(&pair.vs.code, &fau);
    l.sort_by_key(|x| x.1);
    Ok(l)
}

fn ones(n: usize) -> String {
    if n == 1 {
        "1.0".into()
    } else {
        format!("vec{n}(1.0)")
    }
}

/// A tree of dot products over the floats `v`: every one read, no chain of
/// additions (which GLSL rebalances) and no compare.
fn dot_tree(mut v: Vec<String>) -> String {
    while v.len() > 1 {
        v = v
            .chunks(4)
            .map(|c| match c {
                [one] => one.clone(),
                _ => format!("dot(vec{}({}), {})", c.len(), c.join(", "), ones(c.len())),
            })
            .collect();
    }
    v.pop().expect("a term")
}

/// Every component of `e`, of GLSL type `ty`, read into one float.
fn read_whole(e: &str, ty: &str) -> String {
    let vec = |n: usize, e: String| if n == 1 { e } else { format!("dot({e}, {})", ones(n)) };
    match ty {
        "float" => e.into(),
        "int" | "bool" => format!("float({e})"),
        "vec2" | "vec3" | "vec4" => vec(ty[3..].parse().expect("n"), e.into()),
        "ivec2" | "ivec3" | "ivec4" | "bvec2" | "bvec3" | "bvec4" => {
            let n: usize = ty[4..].parse().expect("n");
            vec(n, format!("vec{n}({e})"))
        }
        "mat2" | "mat3" | "mat4" => {
            let n: usize = ty[3..].parse().expect("n");
            dot_tree((0..n).map(|c| vec(n, format!("{e}[{c}]"))).collect())
        }
        _ => panic!("compare_{ty}: no reading of it"),
    }
}

/// The first operand of a `compare_<type>(.., ..)` call's argument list
/// (`args`, after the opening parenthesis).
fn first_operand(args: &str) -> &str {
    let mut depth = 0;
    for (i, c) in args.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => return &args[..i],
            _ => {}
        }
    }
    panic!("{args}: no second operand")
}

/// A uniform_api reference's vertex shader with its look-ups dropped and
/// its first `k` statements' uniform operands read whole by one tree of
/// dot products into `v_vtxOut`.
fn cut_down(vs: &str, k: usize) -> String {
    let at = vs.find("void main").expect("main");
    let terms: Vec<String> = vs[at..]
        .lines()
        .filter_map(|l| l.trim().strip_prefix("v_vtxOut *= "))
        .filter(|s| !s.contains("texture"))
        .take(k)
        .map(|s| {
            let open = s.find('(').expect("a call");
            let ty = s[..open].trim().strip_prefix("compare_").expect("a compare_ call");
            read_whole(first_operand(&s[open + 1..]), ty)
        })
        .collect();
    assert_eq!(terms.len(), k, "fewer statements than {k}");
    format!(
        "{}void main (void)\n{{\n    gl_Position = a_position;\n    v_vtxOut = {};\n}}\n",
        &vs[..at],
        dot_tree(terms)
    )
}

/// The cut-down of reference `name` to `k` statements compiles, keeps
/// loads past the FAU, and they are the reference's first loads, one for
/// one, but the last: it holds the words of the last statement that fall
/// in Mesa's load, so it starts where Mesa's does and is no wider.
fn assert_loads_are_mesa_s(name: &str, k: usize) {
    let r = mali_ref::Reference::load(name);
    let theirs = reference_loads(&r);
    let ours = our_loads(&cut_down(&r.vs, k)).unwrap_or_else(|e| panic!("{name} cut to {k} statements: {e}"));
    let (last, rest) = ours.split_last().unwrap_or_else(|| panic!("{name} cut to {k} statements loads nothing"));
    let n = rest.len();
    assert!(theirs.len() > n, "{name} cut to {k}: {} loads, Mesa's whole program {}", ours.len(), theirs.len());
    assert_eq!(rest, &theirs[..n], "{name} cut to {k}: the loads (words, byte offset) differ from Mesa's");
    assert!(
        last.1 == theirs[n].1 && last.0 <= theirs[n].0,
        "{name} cut to {k}: the last load {last:x?}, Mesa's {:x?}",
        theirs[n]
    );
}

/// `uniform_api.random.79`: one struct uniform of 311 words; Mesa pushes
/// its first 116 and loads the rest as `LD_PKA.i128` at 0x1d0, 0x1e0, ..
/// and `.i96` at 0x4d0. Cut to 37 statements, the 17 loads are Mesa's
/// first 17 exactly; with all 55 (one block of the scheduler, whose DAG
/// has no block limit since `sched.rs` keeps a child row per node), its
/// first 48 and the start of the 49th, the last.
#[test]
fn rand79_loads_past_the_fau_are_mesa_s() {
    for k in [28, 37, 55] {
        assert_loads_are_mesa_s("deqp_ivtex_rand79", k);
    }
}

/// `uniform_api.random.3`: five uniforms, three of them structs, 458 words;
/// Mesa loads from 0x1d0 as `random.79` does, 86 loads. Cut to 111
/// statements, its first 68 and the start of the 69th; at 112 the register
/// allocator's table (`ra.rs`, the nodes squared) outgrows the scratch
/// arena, which the scheduler no longer reaches first.
#[test]
fn rand3_loads_past_the_fau_are_mesa_s() {
    for k in [36, 40, 111] {
        assert_loads_are_mesa_s("deqp_ivtex_rand3", k);
    }
}

/// 96 highp `vec4`s read in pairs by dot products: the FAU takes the first
/// ones and every other element is an `LD_PKA.i128` of its own at its 16
/// bytes, up to the last at 0x5f0. Their offsets are more than 64 distinct
/// immediates, which the constant histogram refused before it followed
/// Mesa's table past 64 entries ("more than 64 distinct immediates").
#[test]
fn more_than_64_load_offsets_compile() {
    const N: usize = 96;
    let terms: Vec<String> = (0..N / 2).map(|i| format!("dot(u[{}], u[{}])", 2 * i, 2 * i + 1)).collect();
    let vs = format!(
        "attribute highp vec4 a_position;\nvarying mediump float v_vtxOut;\nuniform highp vec4 u[{N}];\n\
         void main (void)\n{{\n    gl_Position = a_position;\n    v_vtxOut = {};\n}}\n",
        dot_tree(terms)
    );
    let ours = our_loads(&vs).unwrap_or_else(|e| panic!("{N} vec4s: {e}"));
    assert!(ours.len() > 64, "{N} vec4s: {} loads, not past 64", ours.len());
    let end = (16 * N) as u32;
    let want: Vec<Load> = (0..ours.len() as u32).map(|i| (4, end - 16 * (ours.len() as u32 - i))).collect();
    assert_eq!(ours, want, "{N} vec4s: each element past the FAU an LD_PKA.i128 at its offset");
}
