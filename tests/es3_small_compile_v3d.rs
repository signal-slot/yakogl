// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! The Pi 4's small dEQP-GLES3 compile and link families (plan #428, item
//! fix-small-compile): eight families the board refused at glCompileShader or
//! glLinkProgram at b1b5b845 (the Pi 4 slices, `slices.py state --board pi4 --set gles3`; the consoles under
//! tools/cts/log/2026-11-pi4-gles3-b1b5b845-*), each pinned here on the
//! V3D's online compiler through `SHC_ONLINE` (what glCompileShader and
//! glLinkProgram reach), with the commit that changed its verdict.
//! HOST-ONLY: compile and link outcomes, nothing drawn.
//! `tools/cts/host-deqp-run.sh --gpu=v3d --module=gles3 <group>` at e4c06487
//! agrees: every program of the eight groups compiles and links, but for
//! variant_3 and uniform_api.random.83 (the host library has the 4 MiB
//! default).
//!
//! | family (board image, cases) | board refusal at b1b5b845 | now |
//! |---|---|---|
//! | `shaders.fragdepth` (S10, 15) | `NotYet("gl_FragDepth")` | links since 8a5da05e (uniform break: de737051) |
//! | `samplers.single_tex_3d` (R1, 7) | `NotYet("a texture look-up other than 2D or cube")` | links since 8ae0a44b |
//! | `samplers.multi_tex_3d` (R1, 7) | the same | links since 8ae0a44b |
//! | `ubo.single_struct_array` (UB3, 4) | fragment "does not fit the scratch arena" at 4 MiB | links at the default 4 MiB since 23edacff |
//! | `ubo.random` (UB2, 1) | the same | links at the default 4 MiB since 23edacff |
//! | `uniform_api.random` (UA1, 1) | `Program(Select(OutOfScratch))` | links in the Pi 4 image's 8 MiB (f2fb64c9) |
//! | `shaders.metamorphic` (S16, 1) | `Program(Select(OutOfScratch))` | links in the Pi 4 image's 8 MiB (f2fb64c9) |
//! | `shaders.uniform_block` (S32d, 2) | link: name "as long as the reflection's 64-byte name field" | links since 06840143 |
//!
//! The two `OutOfScratch` families still need more than the compiler's default
//! region (`store::SCRATCH_BYTES`, 4 MiB, the Kconfig default): only the
//! Pi 4's dEQP images lend 8 MiB (`driver/samples/zephyr/deqp/boards/rpi_4b.conf`).
//! At 4 MiB they are refused, and that is pinned too, so the test says when
//! the compiler's own use falls under the default (plan #365, issue #1261:
//! `prepare` keeps a copy of every local per `if` arm, and selection,
//! allocation and scheduling of a 5,000-operation stage take about 4 MB).
//! `metamorphic.synthetic.variant_3` and `uniform_api.random.83` are the
//! programs `tests/es3_v3d_out_of_scratch.rs` holds verbatim; this test
//! reads them from that file rather than keeping a second copy.
//!
//! The fragdepth, samplers and uniform_block shader texts are dEQP-GLES3's
//! (VK-GL-CTS 93bca01: es3fFragDepthTests.cpp, glsSamplerObjectTest.cpp,
//! data/gles3/shaders/uniform_block.test), Apache-2.0, Copyright 2014 The
//! Android Open Source Project.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_small_compile_v3d
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

#[derive(Debug, PartialEq)]
enum Outcome {
    Linked,
    CompileFail(String),
    LinkFail(String),
}

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(text_of(&log))
    }
}

/// The scratch the Pi 4's dEQP images lend the compiler, read from their
/// board file so this follows it.
fn pi4_image_scratch() -> usize {
    let conf = include_str!("../driver/samples/zephyr/deqp/boards/rpi_4b.conf");
    let line = conf
        .lines()
        .find_map(|l| l.strip_prefix("CONFIG_YAKOGL_SHADERC_SCRATCH_BYTES="))
        .expect("rpi_4b.conf sets the compiler scratch");
    line.trim().parse().expect("a byte count")
}

/// Lend the compiler a zeroed region of `bytes` (one leaked region a size).
/// Called under [`COMPILING`], so no compile runs in a region another lent.
fn lend(bytes: usize) {
    static REGIONS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    let mut regions = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    let at = match regions.iter().find(|r| r.0 == bytes) {
        Some(r) => r.1,
        None => {
            let at = Box::leak(vec![0u8; bytes].into_boxed_slice()).as_mut_ptr() as usize;
            regions.push((bytes, at));
            at
        }
    };
    // SAFETY: a leaked region of `bytes` that only the compiler, serialized
    // by COMPILING, ever touches.
    let rc = unsafe { yakogl::shaderc::online::store::shc_online_lend_scratch(at as *mut u8, bytes) };
    assert_eq!(rc, 0, "lend {bytes} bytes of scratch");
}

/// glCompileShader on both stages, then glLinkProgram, at the compiler's
/// default scratch (4 MiB).
fn build(vs: &str, fs: &str) -> Outcome {
    build_in(yakogl::shaderc::online::store::SCRATCH_BYTES, vs, fs)
}

/// [`build`] with `scratch` bytes lent to the compiler.
fn build_in(scratch: usize, vs: &str, fs: &str) -> Outcome {
    let _one = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    lend(scratch);
    yakogl::shaderc::online::backend::forget_compiled();
    let vso = match compile(SHC_STAGE_VERTEX, vs) {
        Ok(o) => o,
        Err(m) => return Outcome::CompileFail(format!("vertex: {m}")),
    };
    let mut fso = match compile(SHC_STAGE_FRAGMENT, fs) {
        Ok(o) => o,
        Err(m) => return Outcome::CompileFail(format!("fragment: {m}")),
    };
    let link = yakogl::shaderc::online::SHC_ONLINE.link.expect("the V3D back end links");
    let mut log = [0 as c_char; 1024];
    // SAFETY: two distinct compiled shaders and a log of the size announced.
    let rc = unsafe { link(&vso, &mut fso, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Outcome::Linked
    } else {
        Outcome::LinkFail(text_of(&log))
    }
}

/// Whether `o` is a refusal for want of scratch, at compile or at link.
fn out_of_scratch(o: &Outcome) -> bool {
    match o {
        Outcome::Linked => false,
        Outcome::CompileFail(m) | Outcome::LinkFail(m) => {
            m.contains("OutOfScratch") || m.contains("does not fit the scratch arena")
        }
    }
}

// ---------------------------------------------------------------------------
// shaders.fragdepth (S10, 15 cases): NotYet("gl_FragDepth") at b1b5b845.
// Links since 8a5da05e (gl_FragDepth is a per-pixel TLB Z write); a depth
// written before a uniform break since de737051. The written values are
// pinned on the QPU interpreter by tests/es3_fragdepth_v3d_sim.rs.

/// es3fFragDepthTests.cpp s_vertexShaderSrc.
const FRAGDEPTH_VS: &str = "#version 300 es\n\
in highp vec4 a_position;\n\
in highp vec2 a_coord;\n\
out highp vec2 v_coord;\n\
void main (void)\n\
{\n\
    gl_Position = a_position;\n\
    v_coord = a_coord;\n\
}\n";

/// The eight writers of `fragdepth.write.*` and `.compare.*` (`no_write`
/// links on every commit and is left out), as es3fFragDepthTests.cpp has
/// them.
const FRAGDEPTH_FS: [(&str, &str); 8] = [
    (
        "const",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    gl_FragDepth = 0.5;\n\
}\n",
    ),
    (
        "uniform",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
uniform highp float uf_half;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    gl_FragDepth = uf_half;\n\
}\n",
    ),
    (
        "dynamic",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
in highp vec2 v_coord;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    gl_FragDepth = (v_coord.x+v_coord.y)*0.5;\n\
}\n",
    ),
    (
        "fragcoord_z",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    gl_FragDepth = gl_FragCoord.z;\n\
}\n",
    ),
    (
        "uniform_conditional_write",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
uniform bool ub_true;\n\
in highp vec2 v_coord;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    if (ub_true)\n\
        gl_FragDepth = (v_coord.x+v_coord.y)*0.5;\n\
}\n",
    ),
    (
        "dynamic_conditional_write",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
uniform bool ub_true;\n\
in highp vec2 v_coord;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    mediump float d = (v_coord.x+v_coord.y)*0.5f;\n\
    if (v_coord.y < 0.5)\n\
        gl_FragDepth = d;\n\
    else\n\
        gl_FragDepth = 1.0 - d;\n\
}\n",
    ),
    (
        "uniform_loop_write",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
uniform int ui_two;\n\
uniform highp float uf_fourth;\n\
in highp vec2 v_coord;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    gl_FragDepth = 0.0;\n\
    for (int i = 0; i < ui_two; i++)\n\
        gl_FragDepth += uf_fourth;\n\
}\n",
    ),
    (
        "write_in_function",
        "#version 300 es\n\
uniform highp vec4 u_color;\n\
uniform highp float uf_half;\n\
in highp vec2 v_coord;\n\
layout(location = 0) out mediump vec4 o_color;\n\
void myfunc (highp vec2 coord)\n\
{\n\
    gl_FragDepth = (coord.x+coord.y)*0.5;\n\
}\n\
void main (void)\n\
{\n\
    o_color = u_color;\n\
    myfunc(v_coord);\n\
}\n",
    ),
];

/// Every fragdepth writer links at the default scratch.
#[test]
fn fragdepth_writers_link() {
    for (name, fs) in FRAGDEPTH_FS {
        assert_eq!(build(FRAGDEPTH_VS, fs), Outcome::Linked, "fragdepth {name}");
    }
}

// ---------------------------------------------------------------------------
// samplers.single_tex_3d and multi_tex_3d (R1, 7 + 7 cases):
// NotYet("a texture look-up other than 2D or cube") at b1b5b845. Links since
// 8ae0a44b (2D-array and 3D look-ups). Every case of each group draws with
// the same program; the sampler state is what differs.

/// glsSamplerObjectTest.cpp, the GL_TEXTURE_3D vertex shader of both test
/// classes, with the ES 3.00 parameters.
const SAMPLER3D_VS: &str = "#version 300 es\n\
in highp vec3 a_position;\n\
uniform highp float u_posScale;\n\
out mediump vec3 v_texCoord;\n\
void main (void)\n\
{\n\
\tv_texCoord = a_position;\n\
\tgl_Position = vec4(u_posScale * a_position.xy, 0.0, 1.0);\n\
}";

/// TextureSamplerTest::selectFragmentShader(GL_TEXTURE_3D).
const SINGLE_TEX_3D_FS: &str = "#version 300 es\n\
layout(location = 0) out mediump vec4 o_color;\n\
uniform lowp sampler3D u_sampler;\n\
in mediump vec3 v_texCoord;\n\
void main (void)\n\
{\n\
\to_color = texture(u_sampler, v_texCoord);\n\
}";

/// MultiTextureSamplerTest::selectFragmentShader(GL_TEXTURE_3D).
const MULTI_TEX_3D_FS: &str = "#version 300 es\n\
layout(location = 0) out mediump vec4 o_color;\n\
uniform lowp sampler3D u_sampler1;\n\
uniform lowp sampler3D u_sampler2;\n\
in mediump vec3 v_texCoord;\n\
void main (void)\n\
{\n\
\to_color = vec4(0.75, 0.75, 0.75, 1.0) * (texture(u_sampler1, v_texCoord) + texture(u_sampler2, v_texCoord));\n\
}";

#[test]
fn samplers_single_tex_3d_links() {
    assert_eq!(build(SAMPLER3D_VS, SINGLE_TEX_3D_FS), Outcome::Linked);
}

#[test]
fn samplers_multi_tex_3d_links() {
    assert_eq!(build(SAMPLER3D_VS, MULTI_TEX_3D_FS), Outcome::Linked);
}

// ---------------------------------------------------------------------------
// shaders.uniform_block.valid.long_instance_name_{vertex,fragment} (S32d, 2
// cases): the link refused a block member's row name "as long as the
// reflection's 64-byte name field" at b1b5b845. Links since 06840143 (the
// record's name pool keeps the whole row name; 83644bb2 reports it whole).

/// uniform_block.test `long_instance_name_vertex`: the block behind a
/// 1,024-character instance name, read in the vertex shader.
fn long_instance_name_vertex() -> (String, String) {
    let name = "a".repeat(1024);
    let vs = format!(
        "#version 300 es\nprecision highp float;\n\n\n\nuniform UniformBlock\n{{\n    vec4 uniformMember;\n}} {name};\n\
         // Total of 1024 characters\n\nvoid main()\n{{\n    gl_Position = {name}.uniformMember;\n}}\n"
    );
    let fs = "#version 300 es\nprecision highp float;\n\nlayout(location=0) out vec4 o_color;\n\n\
              void main()\n{\n    o_color = vec4(1.0);\n}\n"
        .to_string();
    (vs, fs)
}

/// uniform_block.test `long_instance_name_fragment`: the same block read in
/// the fragment shader.
fn long_instance_name_fragment() -> (String, String) {
    let name = "a".repeat(1024);
    let vs = "#version 300 es\nprecision highp float;\n\nin vec4 a_pos;\n\n\
              void main()\n{\n    gl_Position = a_pos;\n}\n"
        .to_string();
    let fs = format!(
        "#version 300 es\nprecision highp float;\n\nlayout(location=0) out vec4 o_color;\n\n\
         uniform UniformBlock\n{{\n    vec4 uniformMember;\n}} {name};\n\
         // Total of 1024 characters\n\nvoid main()\n{{\n    o_color = {name}.uniformMember;\n}}\n"
    );
    (vs, fs)
}

#[test]
fn uniform_block_long_instance_name_vertex_links() {
    let (vs, fs) = long_instance_name_vertex();
    assert_eq!(build(&vs, &fs), Outcome::Linked);
}

#[test]
fn uniform_block_long_instance_name_fragment_links() {
    let (vs, fs) = long_instance_name_fragment();
    assert_eq!(build(&vs, &fs), Outcome::Linked);
}

// ---------------------------------------------------------------------------
// ubo.single_struct_array.{single_buffer,per_block_buffer}.{std140,shared}_instance_array_both
// (UB3, 4 cases) and ubo.random.all_per_block_buffers.28 (UB2, 1 case): the
// fragment shader "does not fit the scratch arena (0 bytes left)" at
// b1b5b845's 4 MiB. Compiles and links at the default 4 MiB since 23edacff
// (order::reorder gives its dependency tables back: the single_struct_array
// programs had peaked 5,568 bytes past 4 MiB). The shader texts are
// dEQP's generated output, as the host run's .qpa logs them (VK-GL-CTS
// 93bca01, es3fUniformBlockTests / glsUniformBlockCase); single_buffer and
// per_block_buffer draw with the same program, and the shared layout
// differs from std140 only in the block's layout qualifier.

/// single_struct_array std140_instance_array_both, vertex shader.
const UBO_SSA_VS: &str = r####"#version 300 es
in highp vec4 a_position;
out mediump float v_vtxResult;

struct S
{
	highp ivec3 a; // unused in both shaders
	mediump mat3 b[4];
	highp vec4 c;
};
layout(std140) uniform Block
{
	lowp uint u;
	S s[3];
	mediump vec4 v;
} block[3];

mediump float compare_float    (highp float a, highp float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (highp vec3 a, highp vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (highp vec4 a, highp vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat3     (highp mat3 a, highp mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec3    (highp ivec3 a, highp ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uint     (highp uint a, highp uint b)    { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    mediump float result = 1.0;
	result *= compare_uint(block[0].u, 0u);
	result *= compare_mat3(block[0].s[0].b[0], mat3(-6.0, 5.0, 5.0, 8.0, 0.0, -2.0, 0.0, 2.0, 9.0));
	result *= compare_mat3(block[0].s[0].b[1], mat3(-1.0, -4.0, -9.0, 6.0, 2.0, -8.0, -2.0, 3.0, 7.0));
	result *= compare_mat3(block[0].s[0].b[2], mat3(2.0, 3.0, 5.0, 3.0, -7.0, -8.0, -4.0, -5.0, 5.0));
	result *= compare_mat3(block[0].s[0].b[3], mat3(1.0, 2.0, -2.0, -9.0, -8.0, 8.0, 0.0, 1.0, -7.0));
	result *= compare_vec4(block[0].s[0].c, vec4(4.0, 6.0, 1.0, -4.0));
	result *= compare_mat3(block[0].s[1].b[0], mat3(-3.0, -5.0, 9.0, 2.0, 4.0, -3.0, -4.0, 2.0, -1.0));
	result *= compare_mat3(block[0].s[1].b[1], mat3(-9.0, -5.0, -1.0, 0.0, -4.0, 7.0, -3.0, -9.0, -8.0));
	result *= compare_mat3(block[0].s[1].b[2], mat3(6.0, -4.0, 1.0, -9.0, 1.0, 5.0, 5.0, -1.0, -9.0));
	result *= compare_mat3(block[0].s[1].b[3], mat3(-7.0, -2.0, -7.0, 0.0, 8.0, -9.0, 3.0, -2.0, 8.0));
	result *= compare_vec4(block[0].s[1].c, vec4(4.0, 4.0, -8.0, 5.0));
	result *= compare_mat3(block[0].s[2].b[0], mat3(-3.0, -4.0, 4.0, 5.0, 1.0, 6.0, 4.0, -7.0, 2.0));
	result *= compare_mat3(block[0].s[2].b[1], mat3(0.0, 9.0, 7.0, 1.0, 2.0, -3.0, -4.0, -1.0, -8.0));
	result *= compare_mat3(block[0].s[2].b[2], mat3(-4.0, -7.0, -8.0, -1.0, -8.0, 9.0, -2.0, -4.0, 2.0));
	result *= compare_mat3(block[0].s[2].b[3], mat3(1.0, 7.0, 3.0, 3.0, -7.0, 4.0, -4.0, -9.0, -7.0));
	result *= compare_vec4(block[0].s[2].c, vec4(0.0, 6.0, 7.0, 0.0));
	result *= compare_vec4(block[0].v, vec4(6.0, 6.0, -8.0, 8.0));
	result *= compare_uint(block[1].u, 8u);
	result *= compare_mat3(block[1].s[0].b[0], mat3(8.0, -5.0, 4.0, -4.0, -7.0, -9.0, 4.0, -4.0, 9.0));
	result *= compare_mat3(block[1].s[0].b[1], mat3(-8.0, 5.0, -5.0, 7.0, 3.0, 1.0, 5.0, 8.0, 0.0));
	result *= compare_mat3(block[1].s[0].b[2], mat3(2.0, -3.0, 6.0, -3.0, 1.0, 1.0, -4.0, -5.0, 9.0));
	result *= compare_mat3(block[1].s[0].b[3], mat3(1.0, 6.0, -2.0, -5.0, 3.0, 9.0, 5.0, -7.0, 9.0));
	result *= compare_vec4(block[1].s[0].c, vec4(-2.0, 1.0, -1.0, -7.0));
	result *= compare_mat3(block[1].s[1].b[0], mat3(3.0, -2.0, 2.0, -1.0, -4.0, 4.0, 4.0, -6.0, -5.0));
	result *= compare_mat3(block[1].s[1].b[1], mat3(3.0, 1.0, -7.0, 7.0, 1.0, 1.0, 4.0, -4.0, -8.0));
	result *= compare_mat3(block[1].s[1].b[2], mat3(3.0, -6.0, 6.0, -3.0, -8.0, -2.0, 1.0, -9.0, 9.0));
	result *= compare_mat3(block[1].s[1].b[3], mat3(-5.0, 0.0, 7.0, -2.0, 9.0, 3.0, -7.0, 7.0, 5.0));
	result *= compare_vec4(block[1].s[1].c, vec4(9.0, 8.0, -5.0, 0.0));
	result *= compare_mat3(block[1].s[2].b[0], mat3(4.0, 5.0, 2.0, 2.0, 5.0, 9.0, -1.0, 5.0, -5.0));
	result *= compare_mat3(block[1].s[2].b[1], mat3(-4.0, 8.0, -6.0, 6.0, -8.0, 7.0, -9.0, 5.0, 4.0));
	result *= compare_mat3(block[1].s[2].b[2], mat3(4.0, 1.0, 5.0, -4.0, -5.0, -7.0, -8.0, -1.0, 1.0));
	result *= compare_mat3(block[1].s[2].b[3], mat3(-2.0, 7.0, 3.0, 4.0, 6.0, -9.0, 5.0, -6.0, 0.0));
	result *= compare_vec4(block[1].s[2].c, vec4(-8.0, -8.0, 8.0, 4.0));
	result *= compare_vec4(block[1].v, vec4(-9.0, 5.0, 2.0, -5.0));
	result *= compare_uint(block[2].u, 3u);
	result *= compare_mat3(block[2].s[0].b[0], mat3(-9.0, -6.0, -4.0, -5.0, -2.0, 3.0, -5.0, 6.0, 1.0));
	result *= compare_mat3(block[2].s[0].b[1], mat3(8.0, -9.0, 6.0, 1.0, 2.0, -7.0, -8.0, 7.0, -5.0));
	result *= compare_mat3(block[2].s[0].b[2], mat3(3.0, -7.0, -1.0, 1.0, -5.0, 3.0, 7.0, -6.0, -5.0));
	result *= compare_mat3(block[2].s[0].b[3], mat3(-8.0, -3.0, 4.0, 9.0, 6.0, 1.0, 8.0, -2.0, 3.0));
	result *= compare_vec4(block[2].s[0].c, vec4(-3.0, -2.0, -1.0, -6.0));
	result *= compare_mat3(block[2].s[1].b[0], mat3(-1.0, -8.0, -9.0, -8.0, 1.0, -8.0, -1.0, -8.0, 4.0));
	result *= compare_mat3(block[2].s[1].b[1], mat3(4.0, -2.0, -4.0, 7.0, -5.0, 7.0, -2.0, -2.0, 8.0));
	result *= compare_mat3(block[2].s[1].b[2], mat3(-6.0, 8.0, -9.0, -2.0, -9.0, 7.0, -1.0, -1.0, -4.0));
	result *= compare_mat3(block[2].s[1].b[3], mat3(2.0, -6.0, -1.0, 5.0, 9.0, 9.0, 3.0, 4.0, -1.0));
	result *= compare_vec4(block[2].s[1].c, vec4(-4.0, 5.0, 6.0, -3.0));
	result *= compare_mat3(block[2].s[2].b[0], mat3(-3.0, 6.0, 1.0, 4.0, -1.0, 8.0, 7.0, 4.0, 1.0));
	result *= compare_mat3(block[2].s[2].b[1], mat3(7.0, 0.0, 9.0, 8.0, 7.0, -5.0, 6.0, -3.0, 0.0));
	result *= compare_mat3(block[2].s[2].b[2], mat3(-2.0, 6.0, 2.0, -9.0, -8.0, 8.0, -5.0, -7.0, -1.0));
	result *= compare_mat3(block[2].s[2].b[3], mat3(-4.0, -1.0, -8.0, -7.0, -9.0, 0.0, -4.0, 9.0, -3.0));
	result *= compare_vec4(block[2].s[2].c, vec4(4.0, -2.0, 1.0, -3.0));
	result *= compare_vec4(block[2].v, vec4(-1.0, -3.0, 4.0, 8.0));
    v_vtxResult = result;
}
"####;

/// single_struct_array std140_instance_array_both, fragment shader.
const UBO_SSA_FS: &str = r####"#version 300 es
in mediump float v_vtxResult;
layout(location = 0) out mediump vec4 dEQP_FragColor;

struct S
{
	highp ivec3 a; // unused in both shaders
	mediump mat3 b[4];
	highp vec4 c;
};
layout(std140) uniform Block
{
	lowp uint u;
	S s[3];
	mediump vec4 v;
} block[3];

mediump float compare_float    (highp float a, highp float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (highp vec3 a, highp vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (highp vec4 a, highp vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat3     (highp mat3 a, highp mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec3    (highp ivec3 a, highp ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uint     (highp uint a, highp uint b)    { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = 1.0;
	result *= compare_uint(block[0].u, 0u);
	result *= compare_mat3(block[0].s[0].b[0], mat3(-6.0, 5.0, 5.0, 8.0, 0.0, -2.0, 0.0, 2.0, 9.0));
	result *= compare_mat3(block[0].s[0].b[1], mat3(-1.0, -4.0, -9.0, 6.0, 2.0, -8.0, -2.0, 3.0, 7.0));
	result *= compare_mat3(block[0].s[0].b[2], mat3(2.0, 3.0, 5.0, 3.0, -7.0, -8.0, -4.0, -5.0, 5.0));
	result *= compare_mat3(block[0].s[0].b[3], mat3(1.0, 2.0, -2.0, -9.0, -8.0, 8.0, 0.0, 1.0, -7.0));
	result *= compare_vec4(block[0].s[0].c, vec4(4.0, 6.0, 1.0, -4.0));
	result *= compare_mat3(block[0].s[1].b[0], mat3(-3.0, -5.0, 9.0, 2.0, 4.0, -3.0, -4.0, 2.0, -1.0));
	result *= compare_mat3(block[0].s[1].b[1], mat3(-9.0, -5.0, -1.0, 0.0, -4.0, 7.0, -3.0, -9.0, -8.0));
	result *= compare_mat3(block[0].s[1].b[2], mat3(6.0, -4.0, 1.0, -9.0, 1.0, 5.0, 5.0, -1.0, -9.0));
	result *= compare_mat3(block[0].s[1].b[3], mat3(-7.0, -2.0, -7.0, 0.0, 8.0, -9.0, 3.0, -2.0, 8.0));
	result *= compare_vec4(block[0].s[1].c, vec4(4.0, 4.0, -8.0, 5.0));
	result *= compare_mat3(block[0].s[2].b[0], mat3(-3.0, -4.0, 4.0, 5.0, 1.0, 6.0, 4.0, -7.0, 2.0));
	result *= compare_mat3(block[0].s[2].b[1], mat3(0.0, 9.0, 7.0, 1.0, 2.0, -3.0, -4.0, -1.0, -8.0));
	result *= compare_mat3(block[0].s[2].b[2], mat3(-4.0, -7.0, -8.0, -1.0, -8.0, 9.0, -2.0, -4.0, 2.0));
	result *= compare_mat3(block[0].s[2].b[3], mat3(1.0, 7.0, 3.0, 3.0, -7.0, 4.0, -4.0, -9.0, -7.0));
	result *= compare_vec4(block[0].s[2].c, vec4(0.0, 6.0, 7.0, 0.0));
	result *= compare_vec4(block[0].v, vec4(6.0, 6.0, -8.0, 8.0));
	result *= compare_uint(block[1].u, 8u);
	result *= compare_mat3(block[1].s[0].b[0], mat3(8.0, -5.0, 4.0, -4.0, -7.0, -9.0, 4.0, -4.0, 9.0));
	result *= compare_mat3(block[1].s[0].b[1], mat3(-8.0, 5.0, -5.0, 7.0, 3.0, 1.0, 5.0, 8.0, 0.0));
	result *= compare_mat3(block[1].s[0].b[2], mat3(2.0, -3.0, 6.0, -3.0, 1.0, 1.0, -4.0, -5.0, 9.0));
	result *= compare_mat3(block[1].s[0].b[3], mat3(1.0, 6.0, -2.0, -5.0, 3.0, 9.0, 5.0, -7.0, 9.0));
	result *= compare_vec4(block[1].s[0].c, vec4(-2.0, 1.0, -1.0, -7.0));
	result *= compare_mat3(block[1].s[1].b[0], mat3(3.0, -2.0, 2.0, -1.0, -4.0, 4.0, 4.0, -6.0, -5.0));
	result *= compare_mat3(block[1].s[1].b[1], mat3(3.0, 1.0, -7.0, 7.0, 1.0, 1.0, 4.0, -4.0, -8.0));
	result *= compare_mat3(block[1].s[1].b[2], mat3(3.0, -6.0, 6.0, -3.0, -8.0, -2.0, 1.0, -9.0, 9.0));
	result *= compare_mat3(block[1].s[1].b[3], mat3(-5.0, 0.0, 7.0, -2.0, 9.0, 3.0, -7.0, 7.0, 5.0));
	result *= compare_vec4(block[1].s[1].c, vec4(9.0, 8.0, -5.0, 0.0));
	result *= compare_mat3(block[1].s[2].b[0], mat3(4.0, 5.0, 2.0, 2.0, 5.0, 9.0, -1.0, 5.0, -5.0));
	result *= compare_mat3(block[1].s[2].b[1], mat3(-4.0, 8.0, -6.0, 6.0, -8.0, 7.0, -9.0, 5.0, 4.0));
	result *= compare_mat3(block[1].s[2].b[2], mat3(4.0, 1.0, 5.0, -4.0, -5.0, -7.0, -8.0, -1.0, 1.0));
	result *= compare_mat3(block[1].s[2].b[3], mat3(-2.0, 7.0, 3.0, 4.0, 6.0, -9.0, 5.0, -6.0, 0.0));
	result *= compare_vec4(block[1].s[2].c, vec4(-8.0, -8.0, 8.0, 4.0));
	result *= compare_vec4(block[1].v, vec4(-9.0, 5.0, 2.0, -5.0));
	result *= compare_uint(block[2].u, 3u);
	result *= compare_mat3(block[2].s[0].b[0], mat3(-9.0, -6.0, -4.0, -5.0, -2.0, 3.0, -5.0, 6.0, 1.0));
	result *= compare_mat3(block[2].s[0].b[1], mat3(8.0, -9.0, 6.0, 1.0, 2.0, -7.0, -8.0, 7.0, -5.0));
	result *= compare_mat3(block[2].s[0].b[2], mat3(3.0, -7.0, -1.0, 1.0, -5.0, 3.0, 7.0, -6.0, -5.0));
	result *= compare_mat3(block[2].s[0].b[3], mat3(-8.0, -3.0, 4.0, 9.0, 6.0, 1.0, 8.0, -2.0, 3.0));
	result *= compare_vec4(block[2].s[0].c, vec4(-3.0, -2.0, -1.0, -6.0));
	result *= compare_mat3(block[2].s[1].b[0], mat3(-1.0, -8.0, -9.0, -8.0, 1.0, -8.0, -1.0, -8.0, 4.0));
	result *= compare_mat3(block[2].s[1].b[1], mat3(4.0, -2.0, -4.0, 7.0, -5.0, 7.0, -2.0, -2.0, 8.0));
	result *= compare_mat3(block[2].s[1].b[2], mat3(-6.0, 8.0, -9.0, -2.0, -9.0, 7.0, -1.0, -1.0, -4.0));
	result *= compare_mat3(block[2].s[1].b[3], mat3(2.0, -6.0, -1.0, 5.0, 9.0, 9.0, 3.0, 4.0, -1.0));
	result *= compare_vec4(block[2].s[1].c, vec4(-4.0, 5.0, 6.0, -3.0));
	result *= compare_mat3(block[2].s[2].b[0], mat3(-3.0, 6.0, 1.0, 4.0, -1.0, 8.0, 7.0, 4.0, 1.0));
	result *= compare_mat3(block[2].s[2].b[1], mat3(7.0, 0.0, 9.0, 8.0, 7.0, -5.0, 6.0, -3.0, 0.0));
	result *= compare_mat3(block[2].s[2].b[2], mat3(-2.0, 6.0, 2.0, -9.0, -8.0, 8.0, -5.0, -7.0, -1.0));
	result *= compare_mat3(block[2].s[2].b[3], mat3(-4.0, -1.0, -8.0, -7.0, -9.0, 0.0, -4.0, 9.0, -3.0));
	result *= compare_vec4(block[2].s[2].c, vec4(4.0, -2.0, 1.0, -3.0));
	result *= compare_vec4(block[2].v, vec4(-1.0, -3.0, 4.0, 8.0));
    dEQP_FragColor = vec4(1.0, v_vtxResult, result, 1.0);
}
"####;

/// ubo.random.all_per_block_buffers.28, vertex shader.
const UBO_RANDOM_28_VS: &str = r####"#version 300 es
in highp vec4 a_position;
out mediump float v_vtxResult;

struct sA
{
	lowp vec4 mA;
	mediump mat4 mB; // unused in fragment shader
	highp ivec3 mC;
};
struct sB
{
	highp uint mA;
	highp mat3 mB[3];
	highp uvec2 mC;
	sA mD[3];
};
struct sC
{
	mediump mat2 mA;
	highp mat3 mB; // unused in vertex shader
	bvec4 mC; // unused in vertex shader
};
layout(shared, row_major) uniform BlockB
{
	highp mat2 a[7];
	highp float b;
	mediump vec3 c;
	mediump uvec4 d;
	sB e;
} blockB[3];
layout(column_major) uniform BlockC
{
	lowp mat4x3 f;
	bvec3 g;
	highp uvec2 h;
	highp ivec3 i[2];
	lowp uint j;
};
layout(row_major) uniform BlockD
{
	mediump vec4 k; // unused in fragment shader
	highp mat3x4 l;
};

mediump float compare_float    (highp float a, highp float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (highp vec2 a, highp vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (highp vec3 a, highp vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (highp vec4 a, highp vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (highp mat2 a, highp mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat2x3   (highp mat2x3 a, highp mat2x3 b){ return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1]); }
mediump float compare_mat3x2   (highp mat3x2 a, highp mat3x2 b){ return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1])*compare_vec2(a[2], b[2]); }
mediump float compare_mat3     (highp mat3 a, highp mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_mat3x4   (highp mat3x4 a, highp mat3x4 b){ return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2]); }
mediump float compare_mat4x3   (highp mat4x3 a, highp mat4x3 b){ return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2])*compare_vec3(a[3], b[3]); }
mediump float compare_mat4     (highp mat4 a, highp mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (highp ivec2 a, highp ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (highp ivec3 a, highp ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uint     (highp uint a, highp uint b)    { return a == b ? 1.0 : 0.0; }
mediump float compare_uvec2    (highp uvec2 a, highp uvec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uvec4    (highp uvec4 a, highp uvec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)              { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)              { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    mediump float result = 1.0;
	result *= compare_mat2(blockB[0].a[0], mat2(2.0, 6.0, 0.0, 5.0));
	result *= compare_mat2(blockB[0].a[1], mat2(-6.0, 5.0, 5.0, 8.0));
	result *= compare_mat2(blockB[0].a[2], mat2(0.0, 0.0, -2.0, 2.0));
	result *= compare_mat2(blockB[0].a[3], mat2(9.0, -4.0, -1.0, -9.0));
	result *= compare_mat2(blockB[0].a[4], mat2(6.0, -8.0, 2.0, -2.0));
	result *= compare_mat2(blockB[0].a[5], mat2(3.0, 2.0, 7.0, 3.0));
	result *= compare_mat2(blockB[0].a[6], mat2(5.0, -7.0, 3.0, -8.0));
	result *= compare_float(blockB[0].b, -4.0);
	result *= compare_vec3(blockB[0].c, vec3(-5.0, 5.0, 1.0));
	result *= compare_uvec4(blockB[0].d, uvec4(7u, 4u, 9u, 9u));
	result *= compare_uint(blockB[0].e.mA, 0u);
	result *= compare_mat3(blockB[0].e.mB[0], mat3(0.0, 4.0, -4.0, 1.0, 6.0, 4.0, -7.0, 1.0, 9.0));
	result *= compare_mat3(blockB[0].e.mB[1], mat3(-5.0, 9.0, -3.0, -3.0, 2.0, -4.0, -5.0, 4.0, 2.0));
	result *= compare_mat3(blockB[0].e.mB[2], mat3(-1.0, -1.0, 7.0, -9.0, 0.0, -3.0, -5.0, -4.0, -9.0));
	result *= compare_uvec2(blockB[0].e.mC, uvec2(9u, 3u));
	result *= compare_vec4(blockB[0].e.mD[0].mA, vec4(-4.0, 1.0, -9.0, 1.0));
	result *= compare_mat4(blockB[0].e.mD[0].mB, mat4(5.0, -7.0, 8.0, 8.0, 5.0, -2.0, -9.0, 4.0, -1.0, -7.0, 3.0, 4.0, -9.0, 0.0, -2.0, -8.0));
	result *= compare_ivec3(blockB[0].e.mD[0].mC, ivec3(5, 1, -8));
	result *= compare_vec4(blockB[0].e.mD[1].mA, vec4(1.0, -3.0, -4.0, 4.0));
	result *= compare_mat4(blockB[0].e.mD[1].mB, mat4(5.0, -7.0, 7.0, -4.0, 1.0, 2.0, 1.0, -1.0, 6.0, 0.0, 2.0, -8.0, 4.0, 9.0, -3.0, -4.0));
	result *= compare_ivec3(blockB[0].e.mD[1].mC, ivec3(-7, -8, -1));
	result *= compare_vec4(blockB[0].e.mD[2].mA, vec4(-8.0, 9.0, -2.0, -4.0));
	result *= compare_mat4(blockB[0].e.mD[2].mB, mat4(2.0, 3.0, -9.0, 7.0, 1.0, -7.0, -7.0, 0.0, 7.0, 4.0, 0.0, 6.0, 3.0, -4.0, 6.0, 6.0));
	result *= compare_ivec3(blockB[0].e.mD[2].mC, ivec3(-8, 8, -3));
	result *= compare_mat2(blockB[1].a[0], mat2(3.0, -2.0, 9.0, 8.0));
	result *= compare_mat2(blockB[1].a[1], mat2(-5.0, -4.0, 4.0, -7.0));
	result *= compare_mat2(blockB[1].a[2], mat2(-9.0, -4.0, 4.0, 9.0));
	result *= compare_mat2(blockB[1].a[3], mat2(-8.0, -5.0, 5.0, 7.0));
	result *= compare_mat2(blockB[1].a[4], mat2(3.0, 5.0, 1.0, 8.0));
	result *= compare_mat2(blockB[1].a[5], mat2(0.0, -3.0, 2.0, 6.0));
	result *= compare_mat2(blockB[1].a[6], mat2(-3.0, 1.0, 1.0, -4.0));
	result *= compare_float(blockB[1].b, -5.0);
	result *= compare_vec3(blockB[1].c, vec3(9.0, 1.0, 6.0));
	result *= compare_uvec4(blockB[1].d, uvec4(0u, 7u, 9u, 7u));
	result *= compare_uint(blockB[1].e.mA, 9u);
	result *= compare_mat3(blockB[1].e.mB[0], mat3(-7.0, 1.0, 3.0, 9.0, -1.0, 1.0, -2.0, -7.0, 9.0));
	result *= compare_mat3(blockB[1].e.mB[1], mat3(3.0, -1.0, 4.0, -2.0, -4.0, -6.0, 2.0, 4.0, -5.0));
	result *= compare_mat3(blockB[1].e.mB[2], mat3(3.0, 7.0, 4.0, 1.0, 1.0, -4.0, -7.0, 1.0, -8.0));
	result *= compare_uvec2(blockB[1].e.mC, uvec2(4u, 8u));
	result *= compare_vec4(blockB[1].e.mD[0].mA, vec4(6.0, -3.0, -8.0, -2.0));
	result *= compare_mat4(blockB[1].e.mD[0].mB, mat4(1.0, 0.0, 3.0, 9.0, -9.0, 7.0, -7.0, 8.0, 9.0, -2.0, 7.0, -5.0, -5.0, 9.0, 5.0, 0.0));
	result *= compare_ivec3(blockB[1].e.mD[0].mC, ivec3(-3, -2, 8));
	result *= compare_vec4(blockB[1].e.mD[1].mA, vec4(4.0, 5.0, 2.0, 2.0));
	result *= compare_mat4(blockB[1].e.mD[1].mB, mat4(5.0, -5.0, 6.0, 5.0, 9.0, -4.0, -8.0, 4.0, -1.0, 8.0, 7.0, 4.0, 5.0, -6.0, -9.0, 1.0));
	result *= compare_ivec3(blockB[1].e.mD[1].mC, ivec3(5, -4, -5));
	result *= compare_vec4(blockB[1].e.mD[2].mA, vec4(-7.0, -8.0, -1.0, 1.0));
	result *= compare_mat4(blockB[1].e.mD[2].mB, mat4(-2.0, 6.0, 0.0, 4.0, 7.0, -9.0, -8.0, -9.0, 3.0, 5.0, -8.0, 5.0, 4.0, -6.0, 8.0, 2.0));
	result *= compare_ivec3(blockB[1].e.mD[2].mC, ivec3(-5, 9, -3));
	result *= compare_mat2(blockB[2].a[0], mat2(-3.0, -9.0, -9.0, -6.0));
	result *= compare_mat2(blockB[2].a[1], mat2(-4.0, -2.0, -5.0, 3.0));
	result *= compare_mat2(blockB[2].a[2], mat2(-5.0, 1.0, 6.0, 8.0));
	result *= compare_mat2(blockB[2].a[3], mat2(-9.0, 1.0, 6.0, 2.0));
	result *= compare_mat2(blockB[2].a[4], mat2(-7.0, 7.0, -8.0, -5.0));
	result *= compare_mat2(blockB[2].a[5], mat2(3.0, -1.0, -7.0, 1.0));
	result *= compare_mat2(blockB[2].a[6], mat2(-5.0, 7.0, 3.0, -6.0));
	result *= compare_float(blockB[2].b, -5.0);
	result *= compare_vec3(blockB[2].c, vec3(-8.0, -3.0, 4.0));
	result *= compare_uvec4(blockB[2].d, uvec4(4u, 2u, 5u, 2u));
	result *= compare_uint(blockB[2].e.mA, 7u);
	result *= compare_mat3(blockB[2].e.mB[0], mat3(3.0, -1.0, -8.0, -3.0, -6.0, -3.0, -2.0, 8.0, -1.0));
	result *= compare_mat3(blockB[2].e.mB[1], mat3(-8.0, 1.0, -8.0, -9.0, -8.0, 4.0, -8.0, -1.0, 4.0));
	result *= compare_mat3(blockB[2].e.mB[2], mat3(-2.0, -5.0, -2.0, -4.0, 7.0, 8.0, 7.0, -2.0, -6.0));
	result *= compare_uvec2(blockB[2].e.mC, uvec2(3u, 4u));
	result *= compare_vec4(blockB[2].e.mD[0].mA, vec4(-2.0, -9.0, 7.0, -1.0));
	result *= compare_mat4(blockB[2].e.mD[0].mB, mat4(-1.0, -1.0, 3.0, 5.0, -4.0, 5.0, 4.0, 6.0, 2.0, 9.0, -1.0, -3.0, -6.0, 9.0, -4.0, 3.0));
	result *= compare_ivec3(blockB[2].e.mD[0].mC, ivec3(-3, -6, -3));
	result *= compare_vec4(blockB[2].e.mD[1].mA, vec4(6.0, 1.0, 4.0, -1.0));
	result *= compare_mat4(blockB[2].e.mD[1].mB, mat4(8.0, 7.0, 7.0, 0.0, 7.0, 0.0, -5.0, -2.0, 4.0, 9.0, 6.0, 6.0, 1.0, 8.0, -3.0, 2.0));
	result *= compare_ivec3(blockB[2].e.mD[1].mC, ivec3(-9, -8, 8));
	result *= compare_vec4(blockB[2].e.mD[2].mA, vec4(-5.0, -7.0, -1.0, -4.0));
	result *= compare_mat4(blockB[2].e.mD[2].mB, mat4(-1.0, 0.0, 4.0, -1.0, -8.0, -4.0, -2.0, -3.0, -7.0, 9.0, 1.0, 4.0, -9.0, -3.0, -3.0, 8.0));
	result *= compare_ivec3(blockB[2].e.mD[2].mC, ivec3(2, -4, -1));
	result *= compare_mat4x3(f, mat4x3(-6.0, 4.0, -2.0, -7.0, -2.0, -1.0, -7.0, 0.0, 6.0, -7.0, 9.0, -9.0));
	result *= compare_bvec3(g, bvec3(true, false, false));
	result *= compare_uvec2(h, uvec2(9u, 8u));
	result *= compare_ivec3(i[0], ivec3(-5, 4, -7));
	result *= compare_ivec3(i[1], ivec3(-2, 9, -9));
	result *= compare_uint(j, 8u);
	result *= compare_vec4(k, vec4(9.0, 8.0, 7.0, 1.0));
	result *= compare_mat3x4(l, mat3x4(2.0, -9.0, 7.0, -1.0, 5.0, 8.0, -9.0, 9.0, -8.0, -8.0, -1.0, 4.0));
    v_vtxResult = result;
}
"####;

/// ubo.random.all_per_block_buffers.28, fragment shader.
const UBO_RANDOM_28_FS: &str = r####"#version 300 es
in mediump float v_vtxResult;
layout(location = 0) out mediump vec4 dEQP_FragColor;

struct sA
{
	lowp vec4 mA;
	mediump mat4 mB; // unused in fragment shader
	highp ivec3 mC;
};
struct sB
{
	highp uint mA;
	highp mat3 mB[3];
	highp uvec2 mC;
	sA mD[3];
};
struct sC
{
	mediump mat2 mA;
	highp mat3 mB; // unused in vertex shader
	bvec4 mC; // unused in vertex shader
};
layout(shared, row_major) uniform BlockB
{
	highp mat2 a[7];
	highp float b;
	mediump vec3 c;
	mediump uvec4 d;
	sB e;
} blockB[3];
layout(column_major) uniform BlockC
{
	lowp mat4x3 f;
	bvec3 g;
	highp uvec2 h;
	highp ivec3 i[2];
	lowp uint j;
};
layout(packed) uniform BlockE
{
	highp vec3 m;
	highp mat4x3 n;
} blockE[2];
layout(shared, row_major) uniform BlockF
{
	lowp ivec2 o;
	mediump mat3x2 p;
	highp mat2x3 q;
	sC r; // unused in vertex shader
	highp mat4x3 s[4];
};

mediump float compare_float    (highp float a, highp float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (highp vec2 a, highp vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (highp vec3 a, highp vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (highp vec4 a, highp vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (highp mat2 a, highp mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat2x3   (highp mat2x3 a, highp mat2x3 b){ return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1]); }
mediump float compare_mat3x2   (highp mat3x2 a, highp mat3x2 b){ return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1])*compare_vec2(a[2], b[2]); }
mediump float compare_mat3     (highp mat3 a, highp mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_mat3x4   (highp mat3x4 a, highp mat3x4 b){ return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2]); }
mediump float compare_mat4x3   (highp mat4x3 a, highp mat4x3 b){ return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2])*compare_vec3(a[3], b[3]); }
mediump float compare_mat4     (highp mat4 a, highp mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (highp ivec2 a, highp ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (highp ivec3 a, highp ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uint     (highp uint a, highp uint b)    { return a == b ? 1.0 : 0.0; }
mediump float compare_uvec2    (highp uvec2 a, highp uvec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_uvec4    (highp uvec4 a, highp uvec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)              { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)              { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = 1.0;
	result *= compare_mat2(blockB[0].a[0], mat2(2.0, 6.0, 0.0, 5.0));
	result *= compare_mat2(blockB[0].a[1], mat2(-6.0, 5.0, 5.0, 8.0));
	result *= compare_mat2(blockB[0].a[2], mat2(0.0, 0.0, -2.0, 2.0));
	result *= compare_mat2(blockB[0].a[3], mat2(9.0, -4.0, -1.0, -9.0));
	result *= compare_mat2(blockB[0].a[4], mat2(6.0, -8.0, 2.0, -2.0));
	result *= compare_mat2(blockB[0].a[5], mat2(3.0, 2.0, 7.0, 3.0));
	result *= compare_mat2(blockB[0].a[6], mat2(5.0, -7.0, 3.0, -8.0));
	result *= compare_float(blockB[0].b, -4.0);
	result *= compare_vec3(blockB[0].c, vec3(-5.0, 5.0, 1.0));
	result *= compare_uvec4(blockB[0].d, uvec4(7u, 4u, 9u, 9u));
	result *= compare_uint(blockB[0].e.mA, 0u);
	result *= compare_mat3(blockB[0].e.mB[0], mat3(0.0, 4.0, -4.0, 1.0, 6.0, 4.0, -7.0, 1.0, 9.0));
	result *= compare_mat3(blockB[0].e.mB[1], mat3(-5.0, 9.0, -3.0, -3.0, 2.0, -4.0, -5.0, 4.0, 2.0));
	result *= compare_mat3(blockB[0].e.mB[2], mat3(-1.0, -1.0, 7.0, -9.0, 0.0, -3.0, -5.0, -4.0, -9.0));
	result *= compare_uvec2(blockB[0].e.mC, uvec2(9u, 3u));
	result *= compare_vec4(blockB[0].e.mD[0].mA, vec4(-4.0, 1.0, -9.0, 1.0));
	result *= compare_ivec3(blockB[0].e.mD[0].mC, ivec3(5, 1, -8));
	result *= compare_vec4(blockB[0].e.mD[1].mA, vec4(1.0, -3.0, -4.0, 4.0));
	result *= compare_ivec3(blockB[0].e.mD[1].mC, ivec3(-7, -8, -1));
	result *= compare_vec4(blockB[0].e.mD[2].mA, vec4(-8.0, 9.0, -2.0, -4.0));
	result *= compare_ivec3(blockB[0].e.mD[2].mC, ivec3(-8, 8, -3));
	result *= compare_mat2(blockB[1].a[0], mat2(3.0, -2.0, 9.0, 8.0));
	result *= compare_mat2(blockB[1].a[1], mat2(-5.0, -4.0, 4.0, -7.0));
	result *= compare_mat2(blockB[1].a[2], mat2(-9.0, -4.0, 4.0, 9.0));
	result *= compare_mat2(blockB[1].a[3], mat2(-8.0, -5.0, 5.0, 7.0));
	result *= compare_mat2(blockB[1].a[4], mat2(3.0, 5.0, 1.0, 8.0));
	result *= compare_mat2(blockB[1].a[5], mat2(0.0, -3.0, 2.0, 6.0));
	result *= compare_mat2(blockB[1].a[6], mat2(-3.0, 1.0, 1.0, -4.0));
	result *= compare_float(blockB[1].b, -5.0);
	result *= compare_vec3(blockB[1].c, vec3(9.0, 1.0, 6.0));
	result *= compare_uvec4(blockB[1].d, uvec4(0u, 7u, 9u, 7u));
	result *= compare_uint(blockB[1].e.mA, 9u);
	result *= compare_mat3(blockB[1].e.mB[0], mat3(-7.0, 1.0, 3.0, 9.0, -1.0, 1.0, -2.0, -7.0, 9.0));
	result *= compare_mat3(blockB[1].e.mB[1], mat3(3.0, -1.0, 4.0, -2.0, -4.0, -6.0, 2.0, 4.0, -5.0));
	result *= compare_mat3(blockB[1].e.mB[2], mat3(3.0, 7.0, 4.0, 1.0, 1.0, -4.0, -7.0, 1.0, -8.0));
	result *= compare_uvec2(blockB[1].e.mC, uvec2(4u, 8u));
	result *= compare_vec4(blockB[1].e.mD[0].mA, vec4(6.0, -3.0, -8.0, -2.0));
	result *= compare_ivec3(blockB[1].e.mD[0].mC, ivec3(-3, -2, 8));
	result *= compare_vec4(blockB[1].e.mD[1].mA, vec4(4.0, 5.0, 2.0, 2.0));
	result *= compare_ivec3(blockB[1].e.mD[1].mC, ivec3(5, -4, -5));
	result *= compare_vec4(blockB[1].e.mD[2].mA, vec4(-7.0, -8.0, -1.0, 1.0));
	result *= compare_ivec3(blockB[1].e.mD[2].mC, ivec3(-5, 9, -3));
	result *= compare_mat2(blockB[2].a[0], mat2(-3.0, -9.0, -9.0, -6.0));
	result *= compare_mat2(blockB[2].a[1], mat2(-4.0, -2.0, -5.0, 3.0));
	result *= compare_mat2(blockB[2].a[2], mat2(-5.0, 1.0, 6.0, 8.0));
	result *= compare_mat2(blockB[2].a[3], mat2(-9.0, 1.0, 6.0, 2.0));
	result *= compare_mat2(blockB[2].a[4], mat2(-7.0, 7.0, -8.0, -5.0));
	result *= compare_mat2(blockB[2].a[5], mat2(3.0, -1.0, -7.0, 1.0));
	result *= compare_mat2(blockB[2].a[6], mat2(-5.0, 7.0, 3.0, -6.0));
	result *= compare_float(blockB[2].b, -5.0);
	result *= compare_vec3(blockB[2].c, vec3(-8.0, -3.0, 4.0));
	result *= compare_uvec4(blockB[2].d, uvec4(4u, 2u, 5u, 2u));
	result *= compare_uint(blockB[2].e.mA, 7u);
	result *= compare_mat3(blockB[2].e.mB[0], mat3(3.0, -1.0, -8.0, -3.0, -6.0, -3.0, -2.0, 8.0, -1.0));
	result *= compare_mat3(blockB[2].e.mB[1], mat3(-8.0, 1.0, -8.0, -9.0, -8.0, 4.0, -8.0, -1.0, 4.0));
	result *= compare_mat3(blockB[2].e.mB[2], mat3(-2.0, -5.0, -2.0, -4.0, 7.0, 8.0, 7.0, -2.0, -6.0));
	result *= compare_uvec2(blockB[2].e.mC, uvec2(3u, 4u));
	result *= compare_vec4(blockB[2].e.mD[0].mA, vec4(-2.0, -9.0, 7.0, -1.0));
	result *= compare_ivec3(blockB[2].e.mD[0].mC, ivec3(-3, -6, -3));
	result *= compare_vec4(blockB[2].e.mD[1].mA, vec4(6.0, 1.0, 4.0, -1.0));
	result *= compare_ivec3(blockB[2].e.mD[1].mC, ivec3(-9, -8, 8));
	result *= compare_vec4(blockB[2].e.mD[2].mA, vec4(-5.0, -7.0, -1.0, -4.0));
	result *= compare_ivec3(blockB[2].e.mD[2].mC, ivec3(2, -4, -1));
	result *= compare_mat4x3(f, mat4x3(-6.0, 4.0, -2.0, -7.0, -2.0, -1.0, -7.0, 0.0, 6.0, -7.0, 9.0, -9.0));
	result *= compare_bvec3(g, bvec3(true, false, false));
	result *= compare_uvec2(h, uvec2(9u, 8u));
	result *= compare_ivec3(i[0], ivec3(-5, 4, -7));
	result *= compare_ivec3(i[1], ivec3(-2, 9, -9));
	result *= compare_uint(j, 8u);
	result *= compare_vec3(blockE[0].m, vec3(-3.0, -7.0, 9.0));
	result *= compare_mat4x3(blockE[0].n, mat4x3(-5.0, 0.0, 4.0, 9.0, -7.0, -3.0, -3.0, 5.0, 0.0, -8.0, 7.0, -1.0));
	result *= compare_vec3(blockE[1].m, vec3(8.0, 2.0, -3.0));
	result *= compare_mat4x3(blockE[1].n, mat4x3(4.0, 6.0, 3.0, -2.0, 0.0, -3.0, -9.0, 3.0, 5.0, 7.0, 8.0, -3.0));
	result *= compare_ivec2(o, ivec2(-7, -2));
	result *= compare_mat3x2(p, mat3x2(-1.0, -7.0, -1.0, -3.0, -1.0, -7.0));
	result *= compare_mat2x3(q, mat2x3(-1.0, -1.0, 4.0, 0.0, 5.0, -9.0));
	result *= compare_mat2(r.mA, mat2(1.0, 3.0, -6.0, -1.0));
	result *= compare_mat3(r.mB, mat3(8.0, 4.0, 3.0, 9.0, 0.0, -4.0, 0.0, -9.0, 3.0));
	result *= compare_bvec4(r.mC, bvec4(false, false, false, false));
	result *= compare_mat4x3(s[0], mat4x3(-1.0, -1.0, -4.0, -6.0, -2.0, -7.0, 4.0, -3.0, -5.0, -9.0, -4.0, 5.0));
	result *= compare_mat4x3(s[1], mat4x3(-8.0, 3.0, 0.0, -8.0, 7.0, 6.0, 9.0, 4.0, -1.0, 3.0, 1.0, 5.0));
	result *= compare_mat4x3(s[2], mat4x3(-7.0, -5.0, -6.0, 3.0, -9.0, 4.0, 1.0, -5.0, 2.0, 5.0, 1.0, -8.0));
	result *= compare_mat4x3(s[3], mat4x3(-9.0, 8.0, 7.0, -7.0, -5.0, 5.0, -8.0, 4.0, -1.0, 6.0, 9.0, -3.0));
    dEQP_FragColor = vec4(1.0, v_vtxResult, result, 1.0);
}
"####;

#[test]
fn ubo_single_struct_array_instance_array_both_links() {
    assert_eq!(build(UBO_SSA_VS, UBO_SSA_FS), Outcome::Linked, "std140");
    let shared = |s: &str| s.replace("layout(std140) uniform Block", "layout(shared) uniform Block");
    assert_eq!(build(&shared(UBO_SSA_VS), &shared(UBO_SSA_FS)), Outcome::Linked, "shared");
}

#[test]
fn ubo_random_28_links() {
    assert_eq!(build(UBO_RANDOM_28_VS, UBO_RANDOM_28_FS), Outcome::Linked);
}

// ---------------------------------------------------------------------------
// shaders.metamorphic.synthetic.variant_3 (S16) and uniform_api.random.83
// (UA1): Program(Select(OutOfScratch)) at b1b5b845's 4 MiB. The programs are
// tests/es3_v3d_out_of_scratch.rs's (verbatim dEQP text); read from there.

const OUT_OF_SCRATCH_TEST: &str = include_str!("es3_v3d_out_of_scratch.rs");

/// The raw string constant `name` of tests/es3_v3d_out_of_scratch.rs.
fn held(name: &str) -> &'static str {
    let open = format!("const {name}: &str = r####\"");
    let at = OUT_OF_SCRATCH_TEST.find(&open).unwrap_or_else(|| panic!("es3_v3d_out_of_scratch.rs holds {name}"))
        + open.len();
    let len = OUT_OF_SCRATCH_TEST[at..].find("\"####;").expect("the constant ends");
    &OUT_OF_SCRATCH_TEST[at..at + len]
}

/// The Pi 4's dEQP images lend twice the default (f2fb64c9).
#[test]
fn the_pi4_images_lend_8_mib() {
    assert_eq!(pi4_image_scratch(), 8 << 20);
    assert_eq!(yakogl::shaderc::online::store::SCRATCH_BYTES, 4 << 20);
}

#[test]
fn metamorphic_variant_3_links_in_the_pi4_images_scratch() {
    assert_eq!(build_in(pi4_image_scratch(), held("VERTEX"), held("VARIANT_3")), Outcome::Linked);
}

#[test]
fn uniform_api_random_83_links_in_the_pi4_images_scratch() {
    assert_eq!(build_in(pi4_image_scratch(), held("RANDOM_83_VERTEX"), held("RANDOM_83_FRAGMENT")), Outcome::Linked);
}

/// Left (plan #365): at the default 4 MiB both are still refused for want of
/// scratch (variant_3 needs about 5.1 MB, random.83 about 5.8 MB, HOST-ONLY,
/// e4c06487). When the compiler's own use falls under the default this
/// fails: drop the 8 MiB from rpi_4b.conf's reasons then.
#[test]
fn metamorphic_and_uniform_api_still_need_more_than_the_default_scratch() {
    let v3 = build(held("VERTEX"), held("VARIANT_3"));
    assert!(out_of_scratch(&v3), "variant_3 at 4 MiB: {v3:?}");
    let r83 = build(held("RANDOM_83_VERTEX"), held("RANDOM_83_FRAGMENT"));
    assert!(out_of_scratch(&r83), "random.83 at 4 MiB: {r83:?}");
}
