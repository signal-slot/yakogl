// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The online back end's arch-7 link (issue #31625): with the arch-7 GPU
//! set (`mali_codegen::set_arch7_gpu`, the Mali-G31), glLinkProgram compiles
//! both stages with the Bifrost compile into the fragment shader's record
//! (`backend.rs` `arch7_program`, mali/mod.rs `compile_arch7_program`).
//! The GPU is process-wide, so this is a test binary of its own, and its
//! tests run one at a time.
//!
//! - the fragment record carries `MaliShader::arch7`, with the sampler
//!   bindings of the program's fragment stage (a stage's own record, before
//!   the link, carries none);
//! - a second link of the same pair finds the record in the cache;
//! - a program the Bifrost compile refuses fails the link with -ENOTSUP,
//!   and the fragment shader stays the caller's;
//! - a zero list or a blend key on a stage gives `Arch7Variant`;
//! - the rules of the two sources fail the link with their message
//!   (-EINVAL), and a text changed after its compile does not matter;
//! - the 36 programs FemtoVG builds at start, with which Slint draws, link
//!   and are alive together in an image's keep region.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_arch7_link
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::c_char;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::codegen::{BackEndError, CompileError};
use yakogl::shaderc::online::mali::{compile_linked_blocks, Arch7Program, MaliShader};
use yakogl::shaderc::online::mali_codegen::{set_arch7_gpu, MaliError};
use yakogl::shaderc::online::{store, SHC_ONLINE};
use yakogl::shaderc::{
    declared, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_LOCATION, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX,
};

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;
/// A GPU_ID of another architecture (10): the Bifrost compile refuses every
/// program for it.
const ARCH10: u32 = 0xa867_0000;
const ENOTSUP: i32 = 95;
const EINVAL: i32 = 22;

fn jm_ref(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/panfrost/jm_ref").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Holds the process-wide arch-7 GPU for one test and puts the Valhall code
/// generator back after it.
struct Arch7(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

fn arch7() -> Arch7 {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|p| p.into_inner());
    set_arch7_gpu(G31);
    Arch7(g)
}

impl Drop for Arch7 {
    fn drop(&mut self) {
        set_arch7_gpu(0);
    }
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> ShcShader {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "stage {stage}: {}", text(&log));
    sh
}

/// glLinkProgram's steps: the attribute layout, which an arch-7 vertex
/// record leaves to the link (`layout_at_link`), decided here as the GL core
/// decides it with nothing bound (declaration order), and the vertex record
/// at it; the relink for the fragment shader (which an arch-7 GPU answers
/// with 1, the record stays); and the link. The program's records, or the
/// link's return code (the fragment shader released).
fn link(vs_src: &str, fs_src: &str) -> Result<(ShcShader, ShcShader), (i32, String)> {
    let compiled = compile(SHC_STAGE_VERTEX, vs_src);
    let fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    assert!(MaliShader::of(&fs).expect("a record").arch7.is_none(), "no program before the link");
    assert_ne!(compiled.layout_at_link, 0, "the link lays the attributes out");
    let mut map = ShcAttribMap::ZERO;
    let mut location = 0;
    for (e, d) in map.b.iter_mut().zip(declared(&compiled)) {
        *e = *d;
        e.location = SHC_ATTRIB_NO_LOCATION;
        if d.active != 0 {
            e.location = location;
            location += d.columns;
        }
        map.count += 1;
    }
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut vs = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, a map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the vertex record at the link's locations: {}", text(&log));
    release(&compiled);
    let mut out = ShcShader::ZERO;
    // SAFETY: as above, with no map.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 1, "an arch-7 link keeps the vertex record: {}", text(&log));
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&vs);
        release(&fs);
        return Err((rc, text(&log)));
    }
    Ok((vs, fs))
}

#[test]
fn the_fragment_record_carries_the_program_and_its_sampler_bindings() {
    let _g = arch7();
    let (vs, fs) = link(&jm_ref("../tri/pf_tri.vert"), &jm_ref("tex2d.frag")).expect("links");
    let m = MaliShader::of(&fs).expect("a Mali record");
    let p = m.arch7.expect("the program is in the fragment record");
    assert_eq!(p.gpu_id, G31);
    let (bound, cubes, volumes) = p.samplers(false);
    assert_eq!((bound.len(), cubes, volumes), (1, 0, 0), "tex2d.frag samples one 2D texture");
    assert_eq!(m.samplers, bound, "the record's bindings are the program's");
    assert_eq!(m.sampler, bound.first().copied());
    release(&vs);
    release(&fs);
}

#[test]
fn a_second_link_of_the_same_pair_hits_the_cache() {
    let _g = arch7();
    let (v, f) = (jm_ref("../tri/pf_tri.vert"), jm_ref("../tri/pf_tri.frag"));
    let (vs1, fs1) = link(&v, &f).expect("links");
    let first = MaliShader::of(&fs1).expect("a record") as *const MaliShader<'_>;
    let (vs2, fs2) = link(&v, &f).expect("links again");
    let second = MaliShader::of(&fs2).expect("a record") as *const MaliShader<'_>;
    assert_eq!(first, second, "the program's record is the cached one");
    assert!(MaliShader::of(&fs2).expect("a record").arch7.is_some());
    /* the cached record outlives the first program's release */
    release(&vs1);
    release(&fs1);
    assert!(MaliShader::of(&fs2).expect("a record").arch7.is_some());
    release(&vs2);
    release(&fs2);
}

#[test]
fn a_program_the_bifrost_compile_refuses_fails_the_link_with_enotsup() {
    let _g = arch7();
    /* refused for its GPU, not for a shape the compile may take later */
    set_arch7_gpu(ARCH10);
    let Err((rc, log)) = link(&jm_ref("../tri/pf_tri.vert"), &jm_ref("../tri/pf_tri.frag")) else {
        panic!("the link is refused")
    };
    assert_eq!(rc, -ENOTSUP, "{log}");
    assert!(log.contains("arch-7 compile refused"), "{log}");
}

#[test]
fn a_zero_list_or_a_blend_key_is_an_arch7_variant() {
    let _g = arch7();
    let _k = store::test_keep();
    let mut buf = vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let src = jm_ref("../tri/pf_tri.frag");
    let variant = |blend: u32, zero: &[&str]| {
        compile_linked_blocks(SHC_STAGE_FRAGMENT, src.as_bytes(), blend, zero, &arena, store::keep()).map(|_| ())
    };
    let want = Err(CompileError::BackEnd(BackEndError::Mali(MaliError::Arch7Variant)));
    assert_eq!(variant(1, &[]), want);
    assert_eq!(variant(0, &["v_col"]), want);
    assert_eq!(variant(0, &[]), Ok(()), "the plain stage is its reflection");
}

/// A pair of `#version 300 es` sources: `v` and `f` before each `main`,
/// which uses what the pair declares. A `report-es2` build refuses the
/// version at the compile.
#[cfg(not(feature = "report-es2"))]
fn es3_pair(v: &str, vm: &str, f: &str, fm: &str) -> (String, String) {
    (
        format!("#version 300 es\nin vec4 a_pos;\n{v}\nvoid main() {{ gl_Position = a_pos; {vm} }}\n"),
        format!("#version 300 es\nprecision mediump float;\nout vec4 o_col;\n{f}\nvoid main() {{ {fm} }}\n"),
    )
}

/// [`es3_pair`] in GLSL ES 1.00.
fn es2_pair(v: &str, vm: &str, f: &str, fm: &str) -> (String, String) {
    (
        format!("attribute vec4 a_pos;\n{v}\nvoid main() {{ gl_Position = a_pos; {vm} }}\n"),
        format!("precision mediump float;\n{f}\nvoid main() {{ {fm} }}\n"),
    )
}

/// The link rules that need the two sources (`backend.rs` `link_rules`), on
/// the arch-7 link: each link error with its whole message, the first one of
/// a pair with two, and again when the pair is linked again.
#[test]
fn the_rules_of_the_sources_fail_the_link_with_their_message() {
    let _g = arch7();
    let types = "online shaderc: uniform 'u' has another type or precision in each stage (GLSL ES 1.00 \
                 sections 4.3.4, 4.5.3): vertex 'vec4', fragment 'vec3'";
    let varying = |what: &str| {
        format!(
            "online shaderc: fragment varying 'v' is {what} in the vertex shader; GLSL ES 1.00 section 4.3.5: a \
             varying the fragment shader uses must be declared by the vertex shader, with the same type"
        )
    };
    let nine = |io: &str| (0..9).map(|k| format!("{io} vec4 v{k};\n")).collect::<String>();
    let writes = (0..9).map(|k| format!("v{k} = a_pos; ")).collect::<String>();
    let reads = format!("gl_FragColor = {};", (0..9).map(|k| format!("v{k}")).collect::<Vec<_>>().join(" + "));
    let cases = [
        (
            es2_pair("uniform mediump vec4 u;", "gl_Position += u;", "uniform vec3 u;", "gl_FragColor = u.xyzz;"),
            types.to_string(),
        ),
        (
            es2_pair("uniform vec4 u;", "gl_Position += u;", "uniform vec4 u;", "gl_FragColor = u;"),
            "online shaderc: uniform 'u' has another precision in each stage (GLSL ES 1.00 section 4.3.4): vertex \
             High, fragment Medium"
                .to_string(),
        ),
        (es2_pair("", "", "varying vec4 v;", "gl_FragColor = v;"), varying("not declared")),
        (
            /* a read never taken is a use */
            es2_pair(
                "varying vec2 v;",
                "v = a_pos.xy;",
                "varying vec4 v;",
                "gl_FragColor = vec4(1.0); if (false) { gl_FragColor = v; }",
            ),
            varying("declared with another type"),
        ),
        (
            es2_pair(&nine("varying"), &writes, &nine("varying"), &reads),
            format!(
                "online shaderc: link error: {}",
                yakogl::shaderc::packing::Unfit {
                    budget: yakogl::shaderc::packing::Budget::Varyings,
                    rows: yakogl::gl::context::MAX_VARYING_VECTORS,
                }
            ),
        ),
        #[cfg(not(feature = "report-es2"))]
        (
            es3_pair("flat out vec4 v;", "v = a_pos;", "in vec4 v;", "o_col = v;"),
            "online shaderc: varying 'v' has different interpolation qualifiers in the vertex and fragment shaders \
             (GLSL ES 3.00 section 4.3.9)"
                .to_string(),
        ),
        #[cfg(not(feature = "report-es2"))]
        (
            es3_pair(
                "uniform B { mediump vec4 x; };",
                "gl_Position += x;",
                "uniform B { mediump vec4 x; mediump vec4 y; };",
                "o_col = x + y;",
            ),
            "online shaderc: uniform block 'B' is declared differently in the vertex and fragment shaders (GLSL ES \
             3.00 section 4.3.7)"
                .to_string(),
        ),
        (
            /* the uniforms before the varyings */
            es2_pair(
                "uniform mediump vec4 u;",
                "gl_Position += u;",
                "uniform vec3 u; varying vec4 v;",
                "gl_FragColor = u.xyzz + v;",
            ),
            types.to_string(),
        ),
    ];
    for ((v, f), want) in &cases {
        for time in ["the first time", "again"] {
            match link(v, f) {
                Err((rc, log)) => {
                    assert_eq!((rc, log.as_str()), (-EINVAL, want.as_str()), "{time}:\n{v}{f}")
                }
                Ok(_) => panic!("{time}, no link error for:\n{v}{f}"),
            }
        }
    }
}

/// What the rules let through links: a uniform of another precision that one
/// stage does not use, and a varying declared and never written.
#[test]
fn a_pair_within_the_rules_of_the_sources_links() {
    let _g = arch7();
    let pairs = [
        es2_pair("uniform vec4 u;", "", "uniform vec4 u;", "gl_FragColor = u;"),
        es2_pair("varying vec4 v;", "", "uniform vec4 u; varying vec4 v;", "gl_FragColor = vec4(v.x, u.yzw);"),
    ];
    for (v, f) in &pairs {
        let (vs, fs) = link(v, f).unwrap_or_else(|(rc, log)| panic!("{rc} {log}:\n{v}{f}"));
        assert!(MaliShader::of(&fs).expect("a record").arch7.is_some());
        release(&vs);
        release(&fs);
    }
}

/// The link reads the text a shader was compiled from, which the record
/// keeps, not the caller's: a text changed after the compile (glShaderSource)
/// links as the compiled one: every word and fact of the two programs. Only
/// the serial differs, which every record has its own of.
#[test]
fn a_text_changed_after_the_compile_links_as_the_compiled_one() {
    let _g = arch7();
    let (v, f) = es2_pair("varying vec4 v;", "v = a_pos * 0.25;", "varying vec4 v;", "gl_FragColor = v.wzyx;");
    /* no `..`: a field added to the program does not compile until it is
     * compared or left out here */
    let program = |fs: &ShcShader| {
        let p = MaliShader::of(fs).expect("a record").arch7.expect("a program");
        let Arch7Program { serial, gpu_id, vs, fs } = *p;
        (serial, format!("{:?}", (gpu_id, vs, fs)))
    };
    let (vs, fs) = link(&v, &f).expect("links");
    let (first, want) = program(&fs);
    /* the last holder's release takes the record out of the cache: the
     * second link compiles the program again */
    release(&vs);
    release(&fs);

    let vs = compile(SHC_STAGE_VERTEX, &v);
    let mut text = format!("{f}\0").into_bytes();
    let mut fs = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let c = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { c(SHC_STAGE_FRAGMENT, text.as_ptr().cast(), &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", crate::text(&log));
    text.fill(b'?');
    let mut map = ShcAttribMap::ZERO;
    map.b[0] = declared(&vs)[0];
    map.b[0].location = 0;
    map.count = 1;
    let z = format!("{v}\0");
    let mut placed = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: as in `link`.
    let rc = unsafe { relink(z.as_ptr().cast(), &map, &fs, &mut placed, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", crate::text(&log));
    drop(z);
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&placed, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", crate::text(&log));
    let (second, got) = program(&fs);
    assert_ne!(second, first, "the second link made its own record");
    assert_eq!(got, want);
    release(&vs);
    release(&placed);
    release(&fs);
}

/// The programs FemtoVG's OpenGL renderer builds when it starts
/// (`OpenGl::new`, src/renderer/opengl.rs), in its order: each fragment
/// shader of tools/mali/testdata/ (its `main-fs.glsl` with the defines of
/// the variant) with the one vertex shader. It makes the program of the
/// unclipped texture copy twice, and does not start when one of the first
/// 30 fails to link.
const FEMTOVG: [&str; 36] = [
    "fvg_fill_gradient_glyph",
    "fvg_fill_image_glyph",
    "fvg_fill_image_gradient_glyph",
    "fvg_fill_color_glyph",
    "fvg_fill_gradient_conic_glyph",
    "fvg_fill_image_gradient_conic_glyph",
    "fvg_fill_gradient",
    "fvg_fill_image",
    "fvg_stencil",
    "fvg_fill_image_gradient",
    "fvg_filter_image",
    "fvg_fill_color",
    "fvg_texture_copy_unclipped",
    "fvg_fill_gradient_conic",
    "fvg_fill_image_gradient_conic",
    "fvg_fill_gradient_glyph_nodiscard",
    "fvg_fill_image_glyph_nodiscard",
    "fvg_fill_image_gradient_glyph_nodiscard",
    "fvg_fill_color_glyph_nodiscard",
    "fvg_fill_gradient_conic_glyph_nodiscard",
    "fvg_fill_image_gradient_conic_glyph_nodiscard",
    "fvg_fill_gradient_nodiscard",
    "fvg_fill_image_nodiscard",
    "fvg_stencil_nodiscard",
    "fvg_fill_image_gradient_nodiscard",
    "fvg_filter_image_nodiscard",
    "fvg_fill_color_nodiscard",
    "fvg_texture_copy_unclipped",
    "fvg_fill_gradient_conic_nodiscard",
    "fvg_fill_image_gradient_conic_nodiscard",
    "fvg_fill_gradient_nodiscard_noscissor",
    "fvg_fill_image_nodiscard_noscissor",
    "fvg_fill_image_gradient_nodiscard_noscissor",
    "fvg_fill_color_nodiscard_noscissor",
    "fvg_fill_gradient_conic_nodiscard_noscissor",
    "fvg_fill_image_gradient_conic_nodiscard_noscissor",
];

/// `CONFIG_YAKOGL_SHADERC_KEEP_BYTES`' default (zephyr/Kconfig): the keep
/// region an image has.
const IMAGE_KEEP: usize = 1024 * 1024;

/// Every program FemtoVG makes links, and all of them are held at once, as
/// the renderer holds them, in a keep region of an image's default size.
#[test]
fn the_programs_femtovg_starts_with_link_and_stay_alive_together() {
    let _g = arch7();
    let region: &'static mut [u64] = Box::leak(vec![0u64; IMAGE_KEEP / 8].into_boxed_slice());
    // SAFETY: leaked, so it outlives every compiled shader; only the
    // compiler touches it.
    let rc = unsafe { store::shc_online_lend_keep(region.as_mut_ptr().cast(), IMAGE_KEEP) };
    assert_eq!(rc, 0, "every other test released what it compiled");
    let vs = jm_ref("../../testdata/fvg_fill_color.vert");
    let mut alive = Vec::new();
    let mut refused = Vec::new();
    for name in FEMTOVG {
        match link(&vs, &jm_ref(&format!("../../testdata/{name}.frag"))) {
            Ok(program) => alive.push(program),
            Err((rc, log)) => refused.push(format!("{name}: {rc} {log}")),
        }
    }
    println!("{} programs alive: {} bytes of {IMAGE_KEEP}", alive.len(), store::keep_used());
    assert!(refused.is_empty(), "{} refused:\n{}", refused.len(), refused.join("\n"));
    for (vs, fs) in &alive {
        assert!(MaliShader::of(fs).expect("a record").arch7.is_some());
        release(vs);
        release(fs);
    }
}
