// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Built-in constants and indices the front end folded, on the Mali's
//! shader NIR path (feature `mali-shader-nir`, issue #11251, plan #543
//! item snir-builtinconst): every dEQP-GLES2 `builtin_variable.max_*`
//! program, and every `indexing.tmp_array.*_const_write_static*` one, is
//! the path's in both stages and Mesa 26.2.1's words.
//!
//! Mesa reads a built-in constant as a `const` variable of its driver's
//! limit (builtin_variables.cpp `add_const`), which constant folding
//! resolves; the translation reads the variable the same way
//! (src/shaderc/online/mali/snir/from_ir/builtin_consts.rs), and the
//! front end gives each read a constant of its own that the origin table
//! names (lower.rs `builtin_constant`, `ir::Origin::BuiltinConstant`).
//!
//! `int i = 4; a[i++] = x;`: the front end writes the element its known
//! index names; GLSL copies `i` to `_post_incdec_tmp` before the step and
//! writes the element at the copy's read. The origin table records the
//! step's read (lower.rs `folded_index_origin`, `ir::Origin::FoldedIndex`)
//! and the translation makes the copy and the run-time index
//! (from_ir/folded_index.rs).
//!
//! The fixtures are `tests/fixtures/mali_snir_builtinconst/<name>.{vert,
//! frag,expect.json}`, each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_builtinconst/<name> --instrument
//! shim`; the case is named in each `.license`. A `tmp_array_*` pair is the
//! program of the dEQP-GLES2 harvest (tools/cts/deps.toml
//! `DEQP_ES2_PROGRAMS`, VK-GL-CTS 93bca01) verbatim. A built-in constant's
//! limit is each driver's own, and so is its program: dEQP writes the limit
//! it reads with `glGetIntegerv` into the source (`gl_MaxDrawBuffers ==
//! (<limit> + int(floor(v * 4.0) + 0.05))`). Such a fixture is the harvest's
//! program with Mesa's limit as the literal, the program dEQP writes for
//! Mesa's panfrost on the G610; ours is the same program with this
//! driver's limit as the literal (`reflect::builtin_constant`), what dEQP
//! writes for yakogl.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_builtinconst
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use std::path::PathBuf;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::reflect::builtin_constant;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// Each fixture and the built-in constant it reads (one per constant and
/// stage, the `dEQP-GLES2.functional.shaders.builtin_variable.max_*`
/// cases).
const FIXTURES: &[(&str, &str)] = &[
    ("vs_max_vertex_attribs", "gl_MaxVertexAttribs"),
    ("fs_max_vertex_attribs", "gl_MaxVertexAttribs"),
    ("vs_max_vertex_uniform_vectors", "gl_MaxVertexUniformVectors"),
    ("fs_max_vertex_uniform_vectors", "gl_MaxVertexUniformVectors"),
    ("vs_max_fragment_uniform_vectors", "gl_MaxFragmentUniformVectors"),
    ("fs_max_fragment_uniform_vectors", "gl_MaxFragmentUniformVectors"),
    ("vs_max_varying_vectors", "gl_MaxVaryingVectors"),
    ("fs_max_varying_vectors", "gl_MaxVaryingVectors"),
    ("vs_max_texture_image_units", "gl_MaxTextureImageUnits"),
    ("fs_max_texture_image_units", "gl_MaxTextureImageUnits"),
    ("vs_max_vertex_texture_image_units", "gl_MaxVertexTextureImageUnits"),
    ("fs_max_vertex_texture_image_units", "gl_MaxVertexTextureImageUnits"),
    ("vs_max_combined_texture_image_units", "gl_MaxCombinedTextureImageUnits"),
    ("fs_max_combined_texture_image_units", "gl_MaxCombinedTextureImageUnits"),
    ("vs_max_draw_buffers", "gl_MaxDrawBuffers"),
    ("fs_max_draw_buffers", "gl_MaxDrawBuffers"),
];

/// Fixture `name` of `tests/fixtures/mali_snir_builtinconst/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_builtinconst");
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

/// The program of `src` that dEQP writes for this driver: the literal
/// the constant `name` is compared with (`name == (<limit> + ...`) is this
/// driver's limit. A source that does not read `name` is itself.
fn ours(src: &str, name: &str) -> String {
    let Some(at) = src.find(&format!("{name} == (")) else { return src.to_string() };
    let from = at + name.len() + " == (".len();
    let to = from + src[from..].find(' ').expect("the literal ends");
    let limit = builtin_constant(name, false).expect("an ES 1.00 built-in constant");
    format!("{}{limit}{}", &src[..from], &src[to..])
}

/// The entry points one at a time (the compiler's scratch and record
/// cache are process-wide; tests run on threads): every test that
/// compiles takes it, also around `mali_ref`'s route.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile`.
fn compile(stage: u32, src: &str) -> ShcShader {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the stage compiles: {}", text(&log));
    sh
}

/// The program key of the vertex and fragment records glLinkProgram's two
/// steps give (0: the old path's).
fn programs(vs_src: &str, fs_src: &str) -> (u64, u64) {
    let (vs, mut fs) = (compile(SHC_STAGE_VERTEX, vs_src), compile(SHC_STAGE_FRAGMENT, fs_src));
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut out = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    let vs = match rc {
        0 => {
            release(&vs);
            out
        }
        1 => vs,
        _ => panic!("the vertex shader for the fragment shader: {}", text(&log)),
    };
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the program links: {}", text(&log));
    let keys = (MaliShader::of(&vs).expect("a record").program, MaliShader::of(&fs).expect("a record").program);
    release(&vs);
    release(&fs);
    keys
}

/// The program each fixture stands for is Mesa's words in every region
/// (words, work registers, preload, FAU words, the varying program) and
/// the shader NIR path's in both stages.
#[test]
fn every_builtin_constant_program_is_mesa_s_words_on_the_new_path() {
    let _one = serial();
    for &(name, constant) in FIXTURES {
        let r = load(name);
        let (vs, fs) = (ours(&r.vs, constant), ours(&r.fs, constant));
        let pair = mali_ref::compile_pair(&vs, &fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        let (v, f) = programs(&vs, &fs);
        assert!(v != 0 && v == f, "{name}: the program is not the shader NIR path's ({v}, {f})");
    }
}

/// Each fixture's literal is Mesa's limit for its constant (the program
/// dEQP writes for Mesa's driver), and ours replaces exactly that literal.
#[test]
fn the_fixtures_are_the_programs_deqp_writes() {
    for &(name, constant) in FIXTURES {
        let r = load(name);
        let src = if name.starts_with("vs_") { &r.vs } else { &r.fs };
        assert!(src.contains(&format!("bool isOk = {constant} == (")), "{name}: reads {constant}");
        let limit = builtin_constant(constant, false).expect("an ES 1.00 built-in constant");
        assert!(ours(src, constant).contains(&format!("{constant} == ({limit} + int(")), "{name}");
    }
}

/// The `dEQP-GLES2.functional.shaders.indexing.tmp_array.*` programs that
/// write a local array at `i++` and read it at constant indices or in a
/// loop of constant bounds. (Those that read it at a run-time index wait
/// for the run-time read of a local array, not for the folded index.)
const FOLDED: &[&str] = &[
    "tmp_array_float_const_write_static_read_vertex",
    "tmp_array_float_const_write_static_read_fragment",
    "tmp_array_float_const_write_static_loop_read_vertex",
    "tmp_array_float_const_write_static_loop_read_fragment",
    "tmp_array_vec2_const_write_static_read_vertex",
    "tmp_array_vec2_const_write_static_read_fragment",
    "tmp_array_vec2_const_write_static_loop_read_vertex",
    "tmp_array_vec2_const_write_static_loop_read_fragment",
    "tmp_array_vec3_const_write_static_read_vertex",
    "tmp_array_vec3_const_write_static_read_fragment",
    "tmp_array_vec3_const_write_static_loop_read_vertex",
    "tmp_array_vec3_const_write_static_loop_read_fragment",
    "tmp_array_vec4_const_write_static_read_vertex",
    "tmp_array_vec4_const_write_static_read_fragment",
    "tmp_array_vec4_const_write_static_loop_read_vertex",
    "tmp_array_vec4_const_write_static_loop_read_fragment",
];

/// Each program that writes `a[i++]` with `i` known is Mesa's words in
/// every region and the shader NIR path's in both stages.
#[test]
fn every_folded_index_program_is_mesa_s_words_on_the_new_path() {
    let _one = serial();
    for &name in FOLDED {
        let r = load(name);
        assert!(r.vs.contains("[i++]") || r.fs.contains("[i++]"), "{name}: writes at i++");
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        let (v, f) = programs(&r.vs, &r.fs);
        assert!(v != 0 && v == f, "{name}: the program is not the shader NIR path's ({v}, {f})");
    }
}
