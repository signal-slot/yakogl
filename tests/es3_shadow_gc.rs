// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! GC7000UL (i.MX8MP), HOST-ONLY: the online compiler selects a shadow
//! sampler's look-up (docs/notes/gc-shadow-compare.md 4.2, 4.4 and cases
//! 7-10 of its section 5).
//!
//! The texture engine compares (SAMP_CTRL0 carries the function per draw,
//! src/vivante/texture.rs); the shader's half is the instruction: one
//! `texld` with the reference value in SRC2, or one `texldlpcf` with
//! `textureLod`'s level in SRC1 beside it, the coordinate whole in SRC0 and
//! one lane written. Until this every `sampler*Shadow` look-up was refused at
//! compile, which is what dEQP-GLES3 functional.texture.shadow showed on the
//! host and on the Armadillo-X2.
//!
//! - the shaders dEQP builds for texture.shadow (glsTextureTestUtil.cpp,
//!   PROGRAM_2D_SHADOW / CUBE_SHADOW / 2D_ARRAY_SHADOW) compile and link
//!   through the GL core on the Vivante back end;
//! - the instruction of each sampler kind, `texture` and `textureLod`,
//!   decoded from the compiled words: opcode, unit, the reference lane in
//!   SRC2, the level in SRC1, one destination lane taking x;
//! - the same fields decoded from the reference compiler's words (Mesa
//!   26.2.1 etnaviv through tools/vivante/etna_shc.c, listed in the note's
//!   4.4) say the same;
//! - a bias, a projective coordinate, an offset and explicit gradients on a
//!   shadow sampler, and a shadow look-up on a 128-bit binding, are refused,
//!   each by its name;
//! - a plain look-up compiles to the words it had (SRC2 unused), a shadow
//!   and a plain sampler get a unit each, and a shadow look-up does not make
//!   its binding 128-bit sensitive.
//!
//! What it cannot see: the GPU. Whether the texture engine compares the
//! R32F texels this back end samples depth as, and what it returns, is the
//! board's (the note's board checks).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_shadow_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::select::{
    SHADOW_BIAS_REFUSED, SHADOW_GRAD_REFUSED, SHADOW_OFFSET_REFUSED, SHADOW_PROJ_REFUSED,
};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{
    release_shader, wide128_sensitivity, wide128_variant, LodKey, ShcShader, Wide128Planes, SHC_STAGE_FRAGMENT,
    SHC_STAGE_VERTEX,
};

/// Serialises the tests: the compiler's keep arena (which `forget_compiled`
/// resets), the OSAL pointer, the back end and `g_backend` are
/// process-global. Each test holds this lock over its compiles and the reads
/// of their results (`tools/source_rules.py`, rule `compiler-reset`).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|e| e.into_inner())
}

/* ---- the compiler, as the GL core calls it ------------------------------ */

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The shader object's compile of `src`, or the refusal's log.
fn try_compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let src = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, src.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(sh)
    } else {
        Err(text(&log))
    }
}

fn compile(stage: u32, src: &str) -> ShcShader {
    try_compile(stage, src).unwrap_or_else(|log| panic!("does not compile: {log}\n{src}"))
}

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect()
}

/// The look-ups of `words`, in program order.
fn lookups(words: &[u32]) -> Vec<Instr> {
    decoded(words).into_iter().filter(|i| i.op().name.starts_with("tex") || i.op().name == "txf").collect()
}

/// The fields of one look-up this test reads. The positions are the ISA
/// table's (`isa_tables.rs`, from Mesa's etnaviv.xml): `DST` is the
/// addressing mode (3 bits), the register (7) and the write mask (4);
/// an `#instruction-src` is the swizzle (8 bits, two per lane), negate and
/// absolute.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Lookup {
    name: &'static str,
    unit: u32,
    /// The destination's write mask, bit 0 = x.
    dst_mask: u32,
    /// `TEX_SWIZ`, the sampled lane each destination lane takes.
    tex_swiz: [u32; 4],
    /// (register group, register, swizzle) of SRC0, the coordinate.
    src0: (u32, u32, [u32; 4]),
    /// The same of SRC1 when the instruction reads one.
    src1: Option<(u32, u32, [u32; 4])>,
    /// The same of SRC2 when the instruction reads one, with its negate and
    /// absolute bits.
    src2: Option<(u32, u32, [u32; 4], u32)>,
}

fn lanes(sw: u32) -> [u32; 4] {
    [sw & 3, (sw >> 2) & 3, (sw >> 4) & 3, (sw >> 6) & 3]
}

/// Register group 7 is an immediate: its "swizzle" bits are the value's.
const RGROUP_TEMP: u32 = 0;
const RGROUP_UNIFORM: u32 = 2;
const RGROUP_IMMED: u32 = 7;

fn lookup(i: &Instr) -> Lookup {
    let f = |n: &str| i.get(n).unwrap_or_else(|| panic!("{} has no {n}", i.op().name));
    /* `texldlpcf` and `texldl` pin their USE bits in the opcode's own bits
     * (no field); `texld` has SRC2_USE as a field and no SRC1 at all */
    let src1 = match i.op().name {
        "texld" => None,
        _ => Some((f("SRC1_RGROUP"), f("SRC1_REG"), lanes(f("SRC1") & 0xff))),
    };
    let src2_used = match i.op().name {
        "texldlpcf" => true,
        "texldl" => false,
        _ => i.get("SRC2_USE") == Some(1),
    };
    Lookup {
        name: i.op().name,
        unit: f("TEX_ID"),
        dst_mask: (f("DST") >> 10) & 0xf,
        tex_swiz: lanes(f("TEX_SWIZ")),
        src0: (f("SRC0_RGROUP"), f("SRC0_REG"), lanes(f("SRC0") & 0xff)),
        src1,
        src2: src2_used.then(|| (f("SRC2_RGROUP"), f("SRC2_REG"), lanes(f("SRC2") & 0xff), f("SRC2") >> 8)),
    }
}

/// The one look-up of a compiled stage.
fn the_lookup(sh: &ShcShader) -> Lookup {
    let l = lookups(sh.usc_words());
    assert_eq!(l.len(), 1, "one look-up: {:?}", l.iter().map(|i| i.op().name).collect::<Vec<_>>());
    lookup(&l[0])
}

fn fs(decl: &str, body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nin vec3 uv;\nuniform highp float u_ref;\nuniform highp float u_lod;\n\
         {decl}\nout highp vec4 o;\nvoid main() {{ {body} }}\n"
    )
}

/// What every selected shadow look-up has, whatever the registers: SRC2 in
/// use and reading ONE lane without a modifier (the reference, broadcast,
/// so it is SRC2's first lane, where the reference compiler puts it), one
/// destination lane, and that lane taking x of what the texture engine
/// returns.
fn is_a_shadow_lookup(l: &Lookup, what: &str) {
    let (group, _, sw, modifiers) = l.src2.unwrap_or_else(|| panic!("{what}: the reference is in SRC2: {l:?}"));
    assert_ne!(group, RGROUP_IMMED, "{what}: a register here (the test's reference is a uniform)");
    assert!(sw.iter().all(|c| *c == sw[0]), "{what}: SRC2 reads one lane, broadcast: {l:?}");
    assert_eq!(modifiers, 0, "{what}: no negate, no absolute on the reference");
    assert_eq!(l.dst_mask.count_ones(), 1, "{what}: one lane written: {l:?}");
    let lane = l.dst_mask.trailing_zeros() as usize;
    assert_eq!(l.tex_swiz[lane], 0, "{what}: the written lane takes x: {l:?}");
}

/// (sampler, the look-up's coordinate, the reference's lane, what SRC0 must
/// still carry beside it)
const KINDS: [(&str, &str, usize, usize); 3] = [
    ("sampler2DShadow", "vec3(uv.xy, u_ref)", 2, 2),
    ("samplerCubeShadow", "vec4(uv, u_ref)", 3, 3),
    ("sampler2DArrayShadow", "vec4(uv, u_ref)", 3, 3),
];

/// Case 7: `texture()` on each shadow sampler is one `texld` on the
/// sampler's unit with the reference lane of the coordinate in SRC2; the
/// coordinate stays whole in SRC0 (a cube's three lanes, an array's layer).
#[test]
fn texture_is_one_texld_with_the_reference_lane_in_src2() {
    let _g = one_at_a_time();
    forget_compiled();
    for (sampler, coord, ref_lane, coord_lanes) in KINDS {
        let sh = compile(
            SHC_STAGE_FRAGMENT,
            &fs(&format!("uniform highp {sampler} s;"), &format!("o = vec4(texture(s, {coord}));")),
        );
        let l = the_lookup(&sh);
        assert_eq!(l.name, "texld", "{sampler}");
        assert_eq!(l.unit, 0, "{sampler}: TEX_ID is the sampler's unit");
        assert_eq!(l.src1, None, "{sampler}: texld has no SRC1");
        is_a_shadow_lookup(&l, sampler);
        /* the coordinate was built in one register: SRC0 reads its lanes in
         * order and SRC2 the lane after them, of the same register */
        let (g0, r0, sw0) = l.src0;
        let (g2, r2, sw2, _) = l.src2.unwrap();
        assert_eq!((g2, r2), (g0, r0), "{sampler}: the reference is a lane of the coordinate's register: {l:?}");
        assert_eq!(sw2, [sw0[ref_lane]; 4], "{sampler}: lane {ref_lane} of the coordinate: {l:?}");
        for c in 0..coord_lanes {
            assert_ne!(sw0[c], sw0[ref_lane], "{sampler}: coordinate lane {c} is not the reference's: {l:?}");
        }
        release_shader(&sh);
    }
}

/// Case 7, the explicit level: `textureLod` is one `texldlpcf`, the level in
/// SRC1 and the reference in SRC2. ES 3.00 has `textureLod` for
/// `sampler2DShadow` only. A vertex stage's `texture()` is the same
/// instruction at level 0 (no derivatives there: ES 3.00 section 8.8).
#[test]
fn texture_lod_is_one_texldlpcf_with_the_level_in_src1() {
    let _g = one_at_a_time();
    forget_compiled();
    let sh = compile(
        SHC_STAGE_FRAGMENT,
        &fs("uniform highp sampler2DShadow s;", "o = vec4(textureLod(s, vec3(uv.xy, u_ref), u_lod));"),
    );
    let l = the_lookup(&sh);
    assert_eq!(l.name, "texldlpcf");
    assert_eq!(l.unit, 0);
    is_a_shadow_lookup(&l, "textureLod");
    /* a look-up's operands are temporaries on this compiler
     * (`legalise_operands`): the level is copied into a register of its
     * own, which is not the coordinate's */
    let ((g0, r0, sw0), (g2, r2, sw2, _)) = (l.src0, l.src2.unwrap());
    let (g1, r1, _) = l.src1.expect("the level");
    assert_eq!(g1, RGROUP_TEMP, "the level is in a temporary: {l:?}");
    assert_ne!(r1, r0, "and not in the coordinate's: {l:?}");
    assert_eq!((g2, r2, sw2), (g0, r0, [sw0[2]; 4]), "the reference is lane 2 of the coordinate: {l:?}");
    release_shader(&sh);

    let vs = "#version 300 es\nin highp vec4 a;\nuniform highp float u_ref;\nuniform highp sampler2DShadow s;\n\
              out highp float v;\nvoid main() { v = texture(s, vec3(a.xy, u_ref)); gl_Position = a; }\n";
    let sh = compile(SHC_STAGE_VERTEX, vs);
    let l = the_lookup(&sh);
    assert_eq!(l.name, "texldlpcf", "a vertex stage's texture() is the base level");
    is_a_shadow_lookup(&l, "vertex texture()");
    release_shader(&sh);
}

/// The reference compiler's words for the note's probe shaders (4.4: Mesa
/// 26.2.1's etnaviv for the GC7000UL, through tools/vivante/etna_shc.c):
/// `out float o = texture(s, vec3(uv, u_ref))` and
/// `textureLod(s, vec3(uv, u_ref), 0.0)` on a `sampler2DShadow`, and the
/// look-up (the third instruction) of `texture(s, vec4(uv, 0.3, u_ref))` on a
/// `samplerCubeShadow`, where `u_ref` shares its constant register with 0.3
/// and is its y. Decoded with the same table: the reference is the FIRST lane
/// of SRC2 (`u0.xxxx`, `u0.yxxx`), the level of `texldlpcf` is in SRC1,
/// `TEX_SWIZ` is the identity. The reference writes all four lanes of the
/// register whose x it reads; this compiler writes the lane that is read.
const REF_TEXLD: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x20000008];
const REF_TEXLDLPCF: [u32; 4] = [0x0781102f, 0x39001f20, 0x00010040, 0x2000000f];
const REF_CUBE_TEXLD: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x20004008];

#[test]
fn the_reference_compilers_words_decode_to_the_same_fields() {
    let _g = one_at_a_time();
    forget_compiled();
    for (what, words, name, ref_lane) in [
        ("2D", REF_TEXLD, "texld", 0),
        ("2D, level", REF_TEXLDLPCF, "texldlpcf", 0),
        ("cube", REF_CUBE_TEXLD, "texld", 1),
    ] {
        let r = lookup(&decode_instr(&words).expect("decodes"));
        assert_eq!(r.name, name, "{what}");
        assert_eq!(r.unit, 0, "{what}");
        assert_eq!(r.tex_swiz, [0, 1, 2, 3], "{what}: TEX_SWIZ is the identity");
        assert_eq!(r.dst_mask, 0xf, "{what}: the reference writes the whole register");
        assert_eq!(r.src0.2, [0, 1, 2, 3], "{what}: the coordinate whole");
        let (group, reg, sw, modifiers) = r.src2.unwrap_or_else(|| panic!("{what}: SRC2 in use"));
        assert_eq!((group, reg, modifiers), (RGROUP_UNIFORM, 0, 0), "{what}: u_ref's register, unmodified");
        assert_eq!(sw[0], ref_lane, "{what}: the reference is SRC2's first lane: {sw:?}");
    }
    assert_eq!(lookup(&decode_instr(&REF_TEXLDLPCF).unwrap()).src1.map(|s| s.0), Some(RGROUP_IMMED), "the level 0.0");

    /* ours, for the same source as the first: the same opcode, unit, SRC2
     * shape and the x lane; the lanes nothing reads are not written */
    let src = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform highp float u_ref;\n\
               uniform highp sampler2DShadow s;\nout highp float o;\nvoid main() { o = texture(s, vec3(uv, u_ref)); }\n";
    let sh = compile(SHC_STAGE_FRAGMENT, src);
    let (ours, r) = (the_lookup(&sh), lookup(&decode_instr(&REF_TEXLD).unwrap()));
    assert_eq!((ours.name, ours.unit), (r.name, r.unit));
    is_a_shadow_lookup(&ours, "ours");
    assert_eq!(ours.dst_mask & r.dst_mask, ours.dst_mask, "a lane the reference writes too");
    release_shader(&sh);
}

/// Case 8: the forms that stay refused, each by its name.
#[test]
fn a_bias_a_projection_an_offset_and_gradients_stay_refused_by_name() {
    let _g = one_at_a_time();
    forget_compiled();
    let d2 = "uniform highp sampler2DShadow s;";
    for (what, decl, body, name) in [
        ("bias", d2, "o = vec4(texture(s, vec3(uv.xy, u_ref), 1.0));", SHADOW_BIAS_REFUSED),
        (
            "cube bias",
            "uniform highp samplerCubeShadow s;",
            "o = vec4(texture(s, vec4(uv, u_ref), 1.0));",
            SHADOW_BIAS_REFUSED,
        ),
        ("textureProj", d2, "o = vec4(textureProj(s, vec4(uv, u_ref)));", SHADOW_PROJ_REFUSED),
        ("textureProjLod", d2, "o = vec4(textureProjLod(s, vec4(uv, u_ref), 0.0));", SHADOW_PROJ_REFUSED),
        ("textureOffset", d2, "o = vec4(textureOffset(s, vec3(uv.xy, u_ref), ivec2(1, 0)));", SHADOW_OFFSET_REFUSED),
        (
            "textureLodOffset",
            d2,
            "o = vec4(textureLodOffset(s, vec3(uv.xy, u_ref), 0.0, ivec2(1, 0)));",
            SHADOW_OFFSET_REFUSED,
        ),
        ("textureGrad", d2, "o = vec4(textureGrad(s, vec3(uv.xy, u_ref), vec2(0.1), vec2(0.1)));", SHADOW_GRAD_REFUSED),
        (
            "textureGrad, array",
            "uniform highp sampler2DArrayShadow s;",
            "o = vec4(textureGrad(s, vec4(uv, u_ref), vec2(0.1), vec2(0.1)));",
            SHADOW_GRAD_REFUSED,
        ),
    ] {
        let log = try_compile(SHC_STAGE_FRAGMENT, &fs(decl, body)).err().unwrap_or_else(|| panic!("{what} compiled"));
        assert!(log.contains(name), "{what}: {log}");
        assert!(log.contains("the code generator refused this fragment shader"), "{what}: {log}");
    }
    assert_eq!(SHADOW_BIAS_REFUSED, "a shadow look-up with a bias is not selected yet");
    assert_eq!(SHADOW_PROJ_REFUSED, "a projective shadow look-up is not selected yet");
    assert_eq!(SHADOW_OFFSET_REFUSED, "a shadow look-up with an offset is not selected yet");
    assert_eq!(SHADOW_GRAD_REFUSED, "a shadow look-up with explicit gradients is not selected yet");
}

/// Cases 8 and 10: a shadow look-up does not make its binding 128-bit
/// sensitive (a shadow sampler reads a depth texture), so no draw keys it;
/// a key on it all the same is refused by name, not split.
#[test]
fn a_shadow_lookup_is_not_wide128_sensitive_and_is_not_split() {
    let _g = one_at_a_time();
    forget_compiled();
    let alone = compile(
        SHC_STAGE_FRAGMENT,
        &fs("uniform highp sampler2DShadow d;", "o = vec4(texture(d, vec3(uv.xy, u_ref)));"),
    );
    assert_eq!(wide128_sensitivity(&alone), 0, "a shadow sampler is not reported");

    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let rc = wide128_variant(&alone, Wide128Planes::NONE.with(0, 7), LodKey::NONE, &mut out, &mut log);
    assert!(rc < 0, "{rc}");
    let log = text(&log);
    assert!(log.contains("a shadow look-up on a 128-bit sampler is not split into its two planes"), "{log}");
    release_shader(&alone);
}

/// Case 9: a shadow and a plain sampler get a unit each, and the plain
/// look-up is what it was: no SRC2.
#[test]
fn a_shadow_and_a_plain_sampler_bind_each_to_its_own_unit() {
    let _g = one_at_a_time();
    forget_compiled();
    let mixed = compile(
        SHC_STAGE_FRAGMENT,
        &fs(
            "uniform highp sampler2DShadow d;\nuniform highp sampler2D c;",
            "o = texture(c, uv.xy) * texture(d, vec3(uv.xy, u_ref));",
        ),
    );
    let l: Vec<Lookup> = lookups(mixed.usc_words()).iter().map(lookup).collect();
    assert_eq!(l.len(), 2, "{l:?}");
    let shadow = l.iter().find(|l| l.src2.is_some()).expect("the shadow look-up");
    let plain = l.iter().find(|l| l.src2.is_none()).expect("the plain look-up");
    assert_eq!((shadow.name, plain.name), ("texld", "texld"));
    assert_ne!(shadow.unit, plain.unit, "a unit each");
    is_a_shadow_lookup(shadow, "mixed");
    let sense = wide128_sensitivity(&mixed);
    assert_eq!(sense, 1 << plain.unit, "the 2D sampler only, not the shadow one: {sense:#b}");
    release_shader(&mixed);
}

/// Case 9: a plain look-up alone compiles to the words it had before the
/// shadow arm (a `texld` with SRC2 unused, the bytes pinned).
#[test]
fn a_plain_lookup_keeps_its_words() {
    let _g = one_at_a_time();
    forget_compiled();
    let src = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform highp sampler2D s;\n\
               out highp vec4 o;\nvoid main() { o = texture(s, uv); }\n";
    let sh = compile(SHC_STAGE_FRAGMENT, src);
    let l = the_lookup(&sh);
    assert_eq!((l.name, l.src2, l.dst_mask, l.tex_swiz), ("texld", None, 0xf, [0, 1, 2, 3]));
    assert_eq!(sh.usc_words(), PLAIN_WORDS, "{:08x?}", sh.usc_words());
    release_shader(&sh);
}

/// `o = texture(s, uv)` as main compiled it before the shadow arm.
const PLAIN_WORDS: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x00000000];

/* ---- through the GL core, on the Vivante back end ----------------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

/// The stand-in OSAL of tests/es3_tex_units_gc.rs, without the stream
/// capture: nothing is drawn here.
static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = one_at_a_time();
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/// Compile both stages and link them through the GL API. `Err` is the
/// compile or link log.
fn links(vs: &str, fs: &str) -> Result<(), String> {
    let (vs, fs) = (CString::new(vs).unwrap(), CString::new(fs).unwrap());
    // SAFETY: plain GL calls; NUL-terminated sources, log buffers of the size announced.
    unsafe {
        let mk = |ty: GLenum, t: &CString| {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [t.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            let mut buf = [0 as c_char; 1024];
            let mut len: GLsizei = 0;
            glGetShaderInfoLog(s, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
            (s, ok == 1, CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
        };
        let (v, vok, vlog) = mk(GL_VERTEX_SHADER, &vs);
        let (f, fok, flog) = mk(GL_FRAGMENT_SHADER, &fs);
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut buf = [0 as c_char; 1024];
        let mut len: GLsizei = 0;
        glGetProgramInfoLog(p, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
        let plog = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        let sampler = glGetUniformLocation(p, c"u_sampler".as_ptr());
        glDeleteShader(v);
        glDeleteShader(f);
        glDeleteProgram(p);
        while glGetError() != GL_NO_ERROR {}
        if !vok {
            return Err(format!("vertex compile: {vlog}"));
        }
        if !fok {
            return Err(format!("fragment compile: {flog}"));
        }
        if ok != 1 {
            return Err(format!("link: {plog}"));
        }
        assert!(sampler >= 0, "u_sampler is an active uniform of the linked program");
        Ok(())
    }
}

/// The program dEQP-GLES3 functional.texture.shadow draws with
/// (glsTextureTestUtil.cpp, `ProgramLibrary::getProgram`: the template's
/// `${TEXCOORD_TYPE}`, `${SAMPLER_TYPE}` and `${LOOKUP}` for
/// PROGRAM_2D_SHADOW, PROGRAM_CUBE_SHADOW and PROGRAM_2D_ARRAY_SHADOW).
fn deqp(precision: &str, coord_type: &str, sampler: &str, lookup: &str) -> (String, String) {
    let vs = format!(
        "#version 300 es\nin highp vec4 a_position;\nin {precision} {coord_type} a_texCoord;\n\
         out {precision} {coord_type} v_texCoord;\n\nvoid main (void)\n{{\n\tgl_Position = a_position;\n\
         \tv_texCoord = a_texCoord;\n}}\n"
    );
    let fs = format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
         in {precision} {coord_type} v_texCoord;\nuniform {precision} float u_bias;\n\
         uniform {precision} float u_ref;\nuniform {precision} vec4 u_colorScale;\n\
         uniform {precision} vec4 u_colorBias;\nuniform {precision} {sampler} u_sampler;\n\n\
         void main (void)\n{{\n\tdEQP_FragColor = vec4({lookup}, 0.0, 0.0, 1.0) * u_colorScale + u_colorBias;\n}}\n"
    );
    (vs, fs)
}

/// (name, coordinate type, sampler, look-up): the three programs of the
/// group, and the explicit-level form of the first.
const DEQP: [(&str, &str, &str, &str); 4] = [
    ("2d", "vec2", "sampler2DShadow", "texture(u_sampler, vec3(v_texCoord, u_ref))"),
    ("cube", "vec3", "samplerCubeShadow", "texture(u_sampler, vec4(v_texCoord, u_ref))"),
    ("2d_array", "vec3", "sampler2DArrayShadow", "texture(u_sampler, vec4(v_texCoord, u_ref))"),
    ("2d, textureLod", "vec2", "sampler2DShadow", "textureLod(u_sampler, vec3(v_texCoord, u_ref), u_bias)"),
];

/// The group's programs compile and link through the GL core on the Vivante
/// back end, at the precisions dEQP uses.
#[test]
fn the_deqp_shadow_programs_compile_and_link_through_the_gl_core() {
    on_gc7000(|| {
        for precision in ["lowp", "mediump", "highp"] {
            for (name, coord_type, sampler, lookup) in DEQP {
                let (vs, fs) = deqp(precision, coord_type, sampler, lookup);
                if let Err(log) = links(&vs, &fs) {
                    panic!("{name} ({precision}) does not link: {log}");
                }
            }
        }
    });
}

/// The same programs' fragment stages, decoded: one look-up each, the
/// reference in SRC2.
#[test]
fn the_deqp_shadow_fragment_shaders_select_the_shadow_instruction() {
    let _g = one_at_a_time();
    forget_compiled();
    for (name, coord_type, sampler, lookup) in DEQP {
        let (_, fs) = deqp("mediump", coord_type, sampler, lookup);
        let sh = compile(SHC_STAGE_FRAGMENT, &fs);
        let l = the_lookup(&sh);
        assert_eq!(l.name, if lookup.starts_with("textureLod") { "texldlpcf" } else { "texld" }, "{name}");
        is_a_shadow_lookup(&l, name);
        release_shader(&sh);
    }
}

/// Through the GL core as well, a form that stays refused does not link and
/// the shader's log names it.
#[test]
fn a_refused_form_fails_the_compile_through_the_gl_core_with_its_name() {
    on_gc7000(|| {
        let (vs, fs) =
            deqp("mediump", "vec2", "sampler2DShadow", "texture(u_sampler, vec3(v_texCoord, u_ref), u_bias)");
        let log = links(&vs, &fs).expect_err("a biased shadow look-up is not selected");
        assert!(log.contains(SHADOW_BIAS_REFUSED), "{log}");
    });
}
