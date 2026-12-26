// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the variable shapes the translation (src/shaderc/online/nir/from_ir/
//! vars.rs) refused in dEQP-GLES2, as snir-remeasure5 grouped them:
//!
//! - group 22, `shaders.fragdata.valid_*_index`: "an output other than
//!   gl_Position, gl_PointSize, gl_FragColor or a varying". GLSL's
//!   `gl_FragData` is an array of `gl_MaxDrawBuffers` vec4s at
//!   `FRAG_RESULT_DATA0`; `gl_FragData[0]` is now that output
//!   (vars.rs `Tx::frag_data_location`), which `nir_lower_fragcolor`
//!   leaves alone. At a run-time index (`gl_FragData[u_index]`,
//!   `gl_FragData[int(v_index)]`) Mesa stores the colour to each of its 8
//!   draw buffers and blends all 8 render targets; the front end folds
//!   the index onto element 0, and the path refuses it as a gap
//!   ([`REFUSED`]; compiled, it must give Mesa's words).
//! - group 26, `functions.overloading.array_size_*`: "a slot of an array
//!   read or written as a variable of its own". The shape is
//!   `x[2] = x[3] = 0.0;`, an assignment's value stored into an array's
//!   slot: GLSL's `assignment_tmp` (ast_to_hir.cpp `do_assignment`) and
//!   the slot's chain as the left-hand side (statements.rs
//!   `Tx::assign_tmp`, aggregates.rs `Tx::store_slot_deref`).
//! - group 31, `builtin_variable.depth_range_*`: "a struct or built-in
//!   uniform (gl_DepthRange)". Panfrost sets `PackedDriverUniformStorage`,
//!   so the state tracker does not run `st_nir_lower_builtin`
//!   (st_glsl_to_nir.cpp:280-286): `gl_DepthRange` stays glsl_to_nir's
//!   structure uniform, read field by field as any structure uniform
//!   (struct_uniforms.rs `DEPTH_RANGE`), its state parameter right after
//!   the application's uniforms, unpadded (io_link.rs `lower_uniforms`).
//!   Two shapes of our own pin that place: beside a mediump uniform and
//!   gl_FragCoord, and after a vec4 array read at a run-time index (its
//!   `LD_PKA` offset).
//! - group 6, `attribute_location.bind_aliasing.max_cond_*` and
//!   `max_inactive_*`: "an attribute past the 16 generic slots (aliased by
//!   its binding)". These declare attributes in pairs that dEQP binds to
//!   one location each (glsAttributeLocationTests.cpp:895-997); the
//!   sources alone take more than the 16 generic slots. Mesa refuses them
//!   too without the bindings (its link: "insufficient contiguous
//!   locations available for vertex shader input", the harvest's
//!   references), and the GL core compiles them only with the link's map
//!   (src/gl/program.rs `link_attrib_layout`): the path refuses the
//!   sources alone with that text, and with dEQP's bindings (the
//!   `.bind` fixtures) compiles them. Six of the 14 are pinned elsewhere
//!   (tests/mali_snir_snsr.rs, tests/mali_snir_snst.rs); [`BOUND`] are
//!   the others that give Mesa's words. [`BOUND_DIFFER`],
//!   `max_inactive_mat{2,3,4}`, compile with Mesa's instructions in
//!   another order (Mesa merges the `if (u_A != 0.0)` blocks around
//!   `vec4(a_k)` of a matrix attribute; the path does not), a difference
//!   of the matrix constructor's translation, not of the attributes.
//!
//! The fixtures are `tests/fixtures/mali_snir_vars/<name>.{vert,frag,
//! expect.json}` (and `.bind`): each dEQP pair verbatim from the
//! DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml; the case is named in
//! its `.license`), and the two shapes of our own, the `expect.json`
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument
//! shim` (with `--attrib-bindings` of the `.bind` file for group 6).
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vars
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The programs the path compiles from their sources to Mesa's words.
const LOWERED: &[&str] = &[
    "fragdata_valid_static_index",
    "overloading_array_size_fragment",
    "overloading_array_size_vertex",
    "depth_range_fragment",
    "depth_range_vertex",
    "depth_range_beside_uniforms",
    "depth_range_placement",
];

/// A program the path refuses, and its refusal when written (printed
/// only: a refusal must be a gap, its text is not compared).
struct Refused {
    name: &'static str,
    path: &'static str,
}

/// The run-time gl_FragData index: Mesa blends its 8 render targets.
const REFUSED: &[Refused] = &[
    Refused { name: "fragdata_valid_uniform_index", path: FRAG_DATA_DYNAMIC },
    Refused { name: "fragdata_valid_dynamic_index", path: FRAG_DATA_DYNAMIC },
];

const FRAG_DATA_DYNAMIC: &str =
    "glsl_to_nir: a gl_FragData element at a run-time index (Mesa stores each of its 8 draw buffers' colours)";

/// The refusal of the sources alone of a bind_aliasing program.
const PAST_THE_SLOTS: &str = "glsl_to_nir: an attribute past the 16 generic slots (aliased by its binding)";

/// The bind_aliasing programs that give Mesa's words with dEQP's bindings,
/// on the path and in the product.
const BOUND: &[&str] = &[
    "bind_aliasing_max_cond_float",
    "bind_aliasing_max_cond_mat4",
    "bind_aliasing_max_inactive_float",
    "bind_aliasing_max_inactive_vec2",
    "bind_aliasing_max_inactive_vec3",
];

/// The bind_aliasing programs that compile with dEQP's bindings, in
/// another order than Mesa's (the module's comment).
const BOUND_DIFFER: &[&str] =
    &["bind_aliasing_max_inactive_mat2", "bind_aliasing_max_inactive_mat3", "bind_aliasing_max_inactive_mat4"];

/// Fixture `name` of `tests/fixtures/mali_snir_vars/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_vars");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

use core::ffi::c_char;
use yakogl::shaderc::online::mali::snir::product;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    ShcAttribBinding, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_DECL, SHC_MAX_DECLARED_ATTRIBS, SHC_STAGE_FRAGMENT,
    SHC_STAGE_VERTEX,
};
const LOG: usize = 4096;

/// The `.bind` file of fixture `name`: (attribute, location) per line,
/// `#` lines left out; two names at one location alias.
fn bindings(name: &str) -> Vec<(String, u8)> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/mali_snir_vars/{name}.bind"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split_whitespace();
            (w.next().unwrap().to_string(), w.next().unwrap().parse().unwrap())
        })
        .collect()
}
/// The map `src/gl/program.rs` (`attrib_layout`) builds for these bindings:
/// every declared attribute bound and read, with the GL type and the columns
/// its declaration in `vs_src` gives (tests/mali_deqp_misc3.rs `attrib_map`).
fn attrib_map(vs_src: &str, binds: &[(String, u8)]) -> ShcAttribMap {
    assert!(binds.len() <= SHC_MAX_DECLARED_ATTRIBS);
    let mut map = ShcAttribMap::ZERO;
    for (d, (n, loc)) in map.b.iter_mut().zip(binds) {
        let mut name = [0 as c_char; 32];
        for (c, b) in name.iter_mut().zip(n.bytes()) {
            *c = b as c_char;
        }
        let (gl_type, columns) = declared_type(vs_src, n);
        *d = ShcAttribBinding { name, location: *loc, columns, gl_type, active: 1, decl: SHC_ATTRIB_NO_DECL };
    }
    map.count = binds.len() as u8;
    map
}

/// (GL type, columns) of the attribute `name` as `vs_src` declares it.
fn declared_type(vs_src: &str, name: &str) -> (u16, u8) {
    let ty = vs_src
        .lines()
        .find_map(|l| {
            let w: Vec<&str> = l.trim().trim_end_matches(';').split_whitespace().collect();
            (w.len() == 4 && w[0] == "attribute" && w[3] == name).then(|| w[2].to_string())
        })
        .unwrap_or_else(|| panic!("no `attribute` declaration of {name}"));
    match ty.as_str() {
        "float" => (0x1406, 1),
        "vec2" => (0x8B50, 1),
        "vec3" => (0x8B51, 1),
        "vec4" => (0x8B52, 1),
        "mat2" => (0x8B5A, 2),
        "mat3" => (0x8B5B, 3),
        "mat4" => (0x8B5C, 4),
        _ => panic!("{name}: type {ty}"),
    }
}

/// The path's program of `vs` and `fs` at the attribute locations of
/// `map` (None: the sources alone), or its refusal's text.
fn program(vs: &str, fs: &str, map: Option<&ShcAttribMap>) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(e) => return Err(mali_ref::path_refusal(e)),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(log_text(&log))
    }
}

fn stage_of(sh: &ShcShader) -> mali_ref::Stage {
    let code = sh.usc_words().chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
    let uniforms = if sh.uniforms.is_null() {
        Vec::new()
    } else {
        // SAFETY: the rows live in the record's keep memory, as long as `sh`.
        let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
        rows.iter()
            .map(|u| {
                let b: Vec<u8> = u.name.iter().map(|&b| b as u8).take_while(|&b| b != 0).collect();
                (String::from_utf8_lossy(&b).into_owned(), u.dword_off, u.dwords, u.gl_type)
            })
            .collect()
    };
    let m = MaliShader::of(sh).expect("a Mali record");
    mali_ref::Stage {
        code,
        work_reg_count: m.work_reg_count,
        preload: m.preload,
        secondary: m.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: m.no_psiz_offset,
        fau: m.fau.to_vec(),
        uniforms,
    }
}

/// The product's pair as the GL core builds it with aliasing bindings
/// (`src/gl/program.rs`; tests/mali_deqp_misc3.rs `compile_bound`): both
/// shaders compile, the vertex shader is compiled again with the
/// program's attribute map and the fragment shader, then the link. Err is
/// the first failure's log.
fn compile_bound(vs_src: &str, fs_src: &str, binds: &[(String, u8)]) -> Result<mali_ref::Pair, String> {
    yakogl::shaderc::online::backend::forget_compiled();
    compile(SHC_STAGE_VERTEX, vs_src)?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src)?;
    let map = attrib_map(vs_src, binds);
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    // SAFETY: a NUL-terminated source, a map and a fragment shader that live
    // across the call, a real output and a log of the size announced.
    let rc = unsafe { relink(vs_z.as_ptr() as *const c_char, &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    Ok(mali_ref::Pair { vs: stage_of(&vs), fs: stage_of(&fs) })
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_lowered_program_is_mesa_s_words() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = load(name);
        if let Err(e) = program(&r.vs, &r.fs, None) {
            bad.push(format!("{name}: the path refuses: {e}"));
            continue;
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: differs from its reference:\n{}", d.join("\n")));
                }
            }
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_run_time_gl_frag_data_index_is_refused_as_a_gap_or_mesa_s_words() {
    let _one = one_at_a_time();
    for r in REFUSED {
        let f = load(r.name);
        let got = program(&f.vs, &f.fs, None)
            .map(|p| mali_ref::differences(&f, &p).into_iter().filter(|d| !d.contains(": FAU words ours")).collect());
        /* compiled, it must be Mesa's words, which blend its 8 render targets */
        mali_ref::assert_unlowered(r.name, &got, mali_ref::Product::Equal, r.path);
        /* the reference stores the colour to each render target */
        let blends = f.json.matches("BLEND.").count();
        assert!(blends > 1, "{}: the reference has {blends} BLEND", r.name);
    }
}

#[test]
fn each_bound_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &name in BOUND {
        let r = load(name);
        let b = bindings(name);
        let map = attrib_map(&r.vs, &b);
        /* the FAU words the product's record fills after the path */
        match program(&r.vs, &r.fs, Some(&map)) {
            Ok(p) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &p).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match compile_bound(&r.vs, &r.fs, &b) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                if !d.is_empty() {
                    bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_matrix_bound_programs_compile_with_their_bindings() {
    let _one = one_at_a_time();
    for &name in BOUND_DIFFER {
        let r = load(name);
        let map = attrib_map(&r.vs, &bindings(name));
        if let Err(e) = program(&r.vs, &r.fs, Some(&map)) {
            panic!("{name}: the path refuses with dEQP's bindings: {e}");
        }
    }
}

/// Without dEQP's bindings each bind_aliasing program takes more than the
/// 16 generic slots, which Mesa's link refuses too.
#[test]
fn the_bind_aliasing_sources_alone_are_refused_past_the_generic_slots() {
    let _one = one_at_a_time();
    for &name in BOUND.iter().chain(BOUND_DIFFER) {
        let r = load(name);
        match program(&r.vs, &r.fs, None) {
            Err(e) => {
                assert_eq!(e, format!("{PAST_THE_SLOTS} {}", mali_ref::GAP_SUFFIX), "{name}: refused with another text")
            }
            Ok(_) => panic!("{name}: compiled without its bindings"),
        }
    }
}

/// The tables name every fixture of the directory once.
#[test]
fn the_tables_name_every_fixture_once() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_vars");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = LOWERED
        .iter()
        .chain(REFUSED.iter().map(|r| &r.name))
        .chain(BOUND)
        .chain(BOUND_DIFFER)
        .map(|n| n.to_string())
        .collect();
    named.sort();
    assert_eq!(named, on_disk, "the tables name each fixture once");
}
