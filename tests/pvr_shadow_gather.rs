// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A depth-compare (`sampler2DShadow`) look-up with LINEAR filtering on the
//! PowerVR host path gathers its PCF footprint through the descriptor's
//! gather sampler (docs/notes/pvr-shadow-es3.md sections 3.2 and 4, G-POINT
//! and G-MIP; Mesa's `pvr_sampler_descriptor.gather_words`,
//! pvr_arch_sampler.c:220-232, read by pco's
//! `nir_load_smp_state_pco(.flags = tg4)`).
//!
//! The draw: the descriptor src/pvr/backend.rs `texture_descriptor` writes
//! for a 2D depth texture over five levels, placed in the shared file as the
//! back end places it (its sampler words 8..11, meta 12..13 and gather
//! sampler 16..19; the image words are the byte model's texture), and the
//! compiled fragment program run in the byte model (tests/usc_exec) for one
//! pixel. Each raw-data `smp` (a gather) is given to the TPU with the
//! sampler words it names; the only raw-data sampler Mesa drives -- and so
//! the only one this test trusts to return the 2x2 footprint at the level
//! the program replaces -- is LINEAR min and mag with `mipfilter` clear and
//! the bind's address modes and LOD clamp. Through the texture's own words
//! (dword 8) a LINEAR_MIPMAP_LINEAR bind hands the TPU its mipmap filter, and
//! the test fails: that was the code before the fix. The pixel is then
//! checked against the percentage-closer value of the gathered texels --
//! each tap compared, weighted by `fract(coord * size - 0.5)` at its level,
//! the two levels mixed by the fraction of the level of detail.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_shadow_gather
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::*;
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::isa_tables::ENUMS;
use yakogl::shaderc::online::powervr::operands::srcs;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets:
/// one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/* SAMPLER_WORD0's fields in its high dword (texstate.xml): magfilter
 * [36:37], minfilter [38:39], mipfilter [40]; FILTER_LINEAR is 1. */
const MAG: u32 = 3 << 4;
const MIN: u32 = 3 << 6;
const MIP: u32 = 1 << 8;
const LINEAR: u32 = 1 << 4 | 1 << 6;

/// The levels of the bind, and the top of the filter word's chain.
const LEVELS: u8 = 5;

/// A 2D depth texture (dEQP's DEPTH_COMPONENT32F, R32F on this back end)
/// with GL_TEXTURE_MAG_FILTER `mag`, GL_TEXTURE_MIN_FILTER's within-level
/// filter `min` and mipmap filter `mip` (0 none, 1 NEAREST, 2 LINEAR),
/// REPEAT both ways and the compare op `op` (bits less / equal / greater).
fn bind(mag: u8, min: u8, mip: u8, op: u8) -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_2D,
        base_gpu: 0x1_0000_0000,
        width: 16,
        height: 16,
        stride_texels: 16,
        layers: 1,
        bytes: 4 * 16 * 16 * 2,
        linear_filter: mag,
        min_linear: min,
        mip_filter: mip,
        mip_levels: if mip == 0 { 1 } else { LEVELS },
        wrap_s: GLES_WRAP_REPEAT,
        wrap_t: GLES_WRAP_REPEAT,
        compare_op: op,
        ..GlesTextureBind::ZERO
    }
}

/// One raw-data `smp` of a program: the shared register its sampler state
/// is read from, and the descriptor slot's image register.
#[derive(Debug)]
struct Gather {
    image: u32,
    state: u32,
}

/// The fragment program for `body`, its gathers, and the uniform rows the
/// caller fills: `(image, gathers, [(name, dword offset, dwords)])`.
type Program = (Vec<u8>, Vec<Gather>, Vec<(String, u16, u16)>);

fn compile(body: &str) -> Program {
    compile_for("sampler2DShadow", body)
}

/// `compile` for the shadow sampler type `sampler` (`s`; `c` is a vec4, `l`
/// a float).
fn compile_for(sampler: &str, body: &str) -> Program {
    let src = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nuniform vec4 c;\n\
         uniform float l;\nout vec4 o;\nvoid main() {{ {body} }}\n"
    );
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(&src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| e.msg).unwrap();
        let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("refused: {e:?}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name_of = |n: &[core::ffi::c_char]| -> String {
            n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
        };
        let no_block = yakogl::shaderc::online::reflect::NO_BLOCK;
        let uniforms = rows
            .iter()
            .filter(|u| u.dword_off != no_block)
            .map(|u| (name_of(&u.name), u.dword_off, u.dwords))
            .collect();
        let rawdata = ENUMS
            .iter()
            .find(|e| e.name == "sbmode")
            .and_then(|e| e.elems.iter().find(|(_, n)| *n == "rawdata"))
            .map(|(v, _)| *v)
            .expect("sbmode rawdata");
        let mut gathers = Vec::new();
        let mut off = 0usize;
        while off < image.len() {
            let g = decode_group(&image, off).expect("decodes");
            for (_, ph, r) in g.instrs() {
                if ops_for(r, ph).any(|o| o.name == "smp") && r.get("sbmode") == Some(rawdata) {
                    let lo = g.lower.as_ref().map(srcs).unwrap_or([None; 6]);
                    gathers.push(Gather {
                        image: lo[0].map_or(u32::MAX, |o| o.index),
                        state: lo[2].map_or(u32::MAX, |o| o.index),
                    });
                }
            }
            off += g.total;
        }
        (image, gathers, uniforms)
    })
    .unwrap()
}

/// The TPU's side of a gather: it returns the raw 2x2 footprint at the
/// replaced level only through Mesa's gather sampler -- LINEAR both ways, no
/// mipmap filter, the bind's address modes, LOD bias and clamp (dwords 8..9
/// with the three filter fields replaced). Anything else is a raw-data
/// sample through a sampler no driver this back end follows issues, whose
/// registers are not attested (G-POINT, G-MIP).
fn tpu_gather_sampler(desc: &[u32; 20], words: [u32; 2]) -> Result<(), String> {
    if words[1] & MIP != 0 {
        return Err(format!("a gather through a sampler with mipfilter set ({words:#x?})"));
    }
    if words[1] & (MAG | MIN) != LINEAR {
        return Err(format!("a gather through a POINT filter ({words:#x?})"));
    }
    if words[0] != desc[8] || words[1] & !(MAG | MIN | MIP) != desc[9] & !(MAG | MIN | MIP) {
        return Err(format!(
            "a gather whose address modes or LOD clamp are not the sampler's ({words:#x?} against {:#x?})",
            &desc[8..10]
        ));
    }
    Ok(())
}

/// Draws one pixel of `o = vec4(textureLod(s, c.xyz, l))` with the bind
/// `t`'s descriptor at coordinate `(u, v)`, reference `dref` and level of
/// detail `lambda`; returns the pixel's red byte, or why the TPU would not
/// return the footprint.
fn draw(t: &GlesTextureBind, u: f32, v: f32, dref: f32, lambda: f32, marker: u32) -> Result<u32, String> {
    let (image, gathers, uniforms) = compile("o = vec4(textureLod(s, c.xyz, l));");
    assert_eq!(gathers.len(), 2, "two gathers, one per level the filter may read: {gathers:?}");
    let desc = texture_descriptor(t);
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    /* the image: the byte model's texture (its sizes and texels) */
    inp.shared[0..4].copy_from_slice(&usc_exec::tex_state(marker));
    inp.shared[4..7].copy_from_slice(&usc_exec::tex_meta(marker));
    /* the sampler words, the sampler meta and the gather sampler: the back
     * end's */
    inp.shared[8..12].copy_from_slice(&desc[8..12]);
    inp.shared[12..14].copy_from_slice(&desc[12..14]);
    inp.shared[16..20].copy_from_slice(&desc[16..20]);
    usc_exec::set_smp_meta([desc[12], desc[13]]);
    for g in &gathers {
        assert_eq!(g.image, 0, "the one descriptor slot");
        let words = [inp.shared[g.state as usize], inp.shared[g.state as usize + 1]];
        tpu_gather_sampler(&desc, words).map_err(|e| format!("shared register {}: {e}", g.state))?;
    }
    let lanes = [u, v, dref, 1.0];
    for (name, off, dwords) in uniforms {
        for k in 0..u32::from(dwords) {
            inp.shared[20 + usize::from(off) + k as usize] = match name.as_str() {
                "c" => lanes[k as usize].to_bits(),
                "l" => lambda.to_bits(),
                _ => 0,
            };
        }
    }
    let px = *usc_exec::run_binary(&image, &inp, true)?.get(&0).ok_or("no pixel")?;
    Ok(px & 0xff)
}

/// What the PCF of a LINEAR-within-level filter reads at `lambda` over the
/// model's texture `marker`: the four taps of each level the filter reads
/// compared against `dref` by `op`, weighted bilinearly at that level's size,
/// the two levels mixed by the fraction of the level of detail
/// (`*_MIPMAP_LINEAR`) or the nearest level alone (`*_MIPMAP_NEAREST`) or
/// level 0 (no mipmap filter). ES 3.0.6 3.8.15 with dEQP's
/// percentage-closer reference.
fn want(mip: u8, marker: u32, op: u8, u: f32, v: f32, dref: f32, lambda: f32) -> f32 {
    let state = usc_exec::tex_state(marker);
    let top = f32::from(LEVELS - 1);
    let cmp = |x: f32| {
        let holds = (op & 1 != 0 && dref < x) || (op & 2 != 0 && dref == x) || (op & 4 != 0 && x < dref);
        if holds {
            1.0f32
        } else {
            0.0
        }
    };
    let level = |d: u32| {
        let m = usc_exec::marker_at_level(marker, (d as f32).to_bits());
        let taps = usc_exec::gather_model(m, u.to_bits(), v.to_bits(), [0, 0]).map(|x| cmp(f32::from_bits(x)));
        let [w, h] = usc_exec::tex_size_2d(state, d);
        let fr = |x: f32, n: u32| {
            let s = x * n as f32 - 0.5;
            s - s.floor()
        };
        let (fu, fv) = (fr(u, w), fr(v, h));
        let row = |a: f32, b: f32| a + (b - a) * fu;
        let (r0, r1) = (row(taps[0], taps[1]), row(taps[2], taps[3]));
        r0 + (r1 - r0) * fv
    };
    let lambda = lambda.clamp(0.0, top);
    match mip {
        0 => level(0),
        1 => level((lambda + 0.5).ceil().max(1.0) as u32 - 1),
        _ => {
            let d = lambda.floor();
            let t = lambda - d;
            let (a, b) = (level(d as u32), level((d + 1.0).min(top) as u32));
            a + (b - a) * t
        }
    }
}

/// The 2D shadow look-up with LINEAR filtering -- GL_LINEAR, and
/// GL_LINEAR_MIPMAP_NEAREST and GL_LINEAR_MIPMAP_LINEAR over five levels,
/// GL_LINEAR magnification -- gathers through the gather sampler and returns
/// the percentage-closer value, for LEQUAL and GREATER, at levels of detail
/// between and inside the levels.
#[test]
fn a_linear_shadow_look_up_gathers_through_the_gather_sampler() {
    let marker = usc_exec::named(7, "s", 99);
    let (u, v) = (0.3137f32, 0.7712f32);
    let mut runs = 0;
    for mip in [0u8, 1, 2] {
        for op in [3u8, 4] {
            for lambda in [0.2f32, 1.3, 2.6] {
                let t = bind(1, 1, mip, op);
                /* a reference between the middle depths of the first level
                 * read, so some taps pass and some do not */
                let first = if mip == 0 { 0 } else { lambda.floor() as u32 };
                let m = usc_exec::marker_at_level(marker, (first as f32).to_bits());
                let mut sorted = usc_exec::gather_model(m, u.to_bits(), v.to_bits(), [0, 0]).map(f32::from_bits);
                sorted.sort_by(f32::total_cmp);
                let dref = (sorted[1] + sorted[2]) * 0.5;
                let what = format!("mip {mip} op {op} lambda {lambda}");
                let got = draw(&t, u, v, dref, lambda, marker).unwrap_or_else(|e| panic!("{what}: {e}"));
                let w = want(mip, marker, op, u, v, dref, lambda);
                let w8 = (w.clamp(0.0, 1.0) * 255.0).round() as u32;
                assert!(got.abs_diff(w8) <= 1, "{what}: the pixel {got}, the PCF {w8} ({w})");
                runs += 1;
            }
        }
    }
    assert_eq!(runs, 18);
}

/// The descriptor of every texture type carries Mesa's gather sampler in
/// dwords 16..19: SAMPLER_WORD0 with LINEAR min and mag and no mipmap
/// filter, every other field the sampler's; SAMPLER_WORD1 copied. The
/// sampler's own words keep the bind's filters.
#[test]
fn every_descriptor_carries_the_gather_sampler() {
    let types = [
        GLES_TEXTYPE_2D,
        GLES_TEXTYPE_CUBE,
        GLES_TEXTYPE_2D_ARRAY,
        GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
        GLES_TEXTYPE_3D_TWIDDLED,
    ];
    for type_ in types {
        for (mag, min, mip) in
            (0..2u8).flat_map(|mag| (0..2u8).flat_map(move |min| (0..3u8).map(move |mip| (mag, min, mip))))
        {
            let t = GlesTextureBind {
                type_,
                layers: if type_ == GLES_TEXTYPE_2D { 1 } else { 4 },
                ..bind(mag, min, mip, 3)
            };
            let w = texture_descriptor(&t);
            let what = format!("type {type_} mag {mag} min {min} mip {mip}");
            assert_eq!(w[16], w[8], "{what}: dadjust, minlod and maxlod's low bits are the sampler's");
            assert_eq!(w[17], (w[9] & !(MAG | MIN | MIP)) | LINEAR, "{what}: LINEAR both ways, no mipmap filter");
            assert_eq!(w[18..20], w[10..12], "{what}: SAMPLER_WORD1 copied");
            assert_eq!((w[9] & MAG) >> 4, u32::from(mag), "{what}: the sampler's magfilter");
            assert_eq!((w[9] & MIN) >> 6, u32::from(min), "{what}: the sampler's minfilter");
            assert_eq!(w[9] & MIP != 0, mip == 2, "{what}: the sampler's mipfilter");
        }
    }
}

/// ES 3.0 has no `sampler3DShadow`: a 3D texture has no depth compare, so
/// there is no 3D shadow gather to draw and 3D is left out of the two tests
/// below (the 3D descriptor's gather words are checked in
/// `every_descriptor_carries_the_gather_sampler`).
///
/// A native cube or 2D-array (both on by default) shadow look-up under
/// `bind`'s filters, compiled as `sampler` with `expr` and drawn in the byte
/// model for one pixel: every gather of the program names the descriptor's
/// gather sampler (dword 16 after its image, chain.rs GATHER_SAMPLER_DWORD),
/// the descriptor `texture_descriptor` emits carries Mesa's gather words
/// there, the TPU accepts each gather through them, and the pixel is the
/// compare's all-pass (reference far above every texel) or all-fail
/// (far below) value whatever the footprint.
fn draw_shadow_type(sampler: &str, expr: &str, type_: u8, mag: u8, min: u8, mip: u8) -> usize {
    let t = GlesTextureBind { type_, layers: 4, ..bind(mag, min, mip, 4) };
    let what = format!("{sampler} {expr} type {type_} mag {mag} min {min} mip {mip}");
    let (image, gathers, uniforms) = compile_for(sampler, &format!("o = vec4({expr});"));
    assert!(!gathers.is_empty(), "{what}: the program gathers");
    let desc = texture_descriptor(&t);
    /* the descriptor's gather words: LINEAR both ways, no mipmap filter */
    assert_eq!(desc[16], desc[8], "{what}: gather word 0 is the sampler's");
    assert_eq!(desc[17], (desc[9] & !(MAG | MIN | MIP)) | LINEAR, "{what}: gather word 1 is LINEAR, no mipmap");
    assert_eq!(desc[18..20], desc[10..12], "{what}: SAMPLER_WORD1 copied");
    let marker = usc_exec::named(7, "s", 99);
    for (dref, pass) in [(1.0e6f32, 255u32), (-1.0e6, 0)] {
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        inp.shared[0..4].copy_from_slice(&usc_exec::tex_state(marker));
        inp.shared[4..7].copy_from_slice(&usc_exec::tex_meta(marker));
        inp.shared[8..12].copy_from_slice(&desc[8..12]);
        inp.shared[12..14].copy_from_slice(&desc[12..14]);
        inp.shared[16..20].copy_from_slice(&desc[16..20]);
        usc_exec::set_smp_meta([desc[12], desc[13]]);
        for g in &gathers {
            assert_eq!(g.image, 0, "{what}: the one descriptor slot");
            assert_eq!(g.state, g.image + 16, "{what}: a gather reads the descriptor's gather sampler dword");
            let words = [inp.shared[g.state as usize], inp.shared[g.state as usize + 1]];
            tpu_gather_sampler(&desc, words).unwrap_or_else(|e| panic!("{what}: shared register {}: {e}", g.state));
        }
        /* a texel inside the face / layer, the layer 1 of 4 for an array */
        let lanes = if type_ == GLES_TEXTYPE_CUBE { [0.3f32, 0.2, 0.9, dref] } else { [0.3137, 0.7712, 1.0, dref] };
        for (name, off, dwords) in &uniforms {
            for k in 0..u32::from(*dwords) {
                inp.shared[20 + usize::from(*off) + k as usize] = match name.as_str() {
                    "c" => lanes[k as usize].to_bits(),
                    n if n.starts_with("pvr_layers_") => 4f32.to_bits(),
                    _ => 0,
                };
            }
        }
        let px = *usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("{what}: {e}")).get(&0).unwrap();
        assert_eq!(px & 0xff, pass, "{what}: reference {dref} against every texel");
    }
    gathers.len()
}

/* ---- the percentage-closer value of the cube and 2D-array draws ----------- */

/* The cube arithmetic below is tests/es3_pvr_pcf_cube.rs's (`pcf_levels`,
 * `cube_face`, `face_direction`, `lambda_of`, `level_taps` and `cube_model`,
 * copied: that file is a test of its own and shares no module). */

/// mix(a, b, t) as the program computes it: t * (b - a) + a.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    t * (b + -a) + a
}

/// The level(s) at level of detail `lambda` under the sampler meta word
/// `word` (src/pvr/backend.rs `shadow_filter_word`), the blend weight and
/// whether the filter within the level is NEAREST.
fn pcf_levels(word: u32, lambda: f32) -> ([f32; 2], f32, bool) {
    let bit = |b: u32| word & b != 0;
    let minified = 0.0 < lambda;
    let nearest = if minified { bit(4) } else { bit(2) };
    let top = ((word >> 8) & 15) as f32;
    let clamped = lambda.max(0.0).min(top);
    let first = clamped.floor();
    let fraction = clamped + -first;
    let second = (first + 1.0).min(top);
    let q = -lambda + -0.5;
    let ceil = -q.floor();
    let nearest_level = (ceil + -1.0).max(0.0).min(top);
    let blend = minified && bit(16);
    let one = if bit(8) { nearest_level } else { 0.0 };
    let pick = if bit(16) { first } else { one };
    let d1 = if minified { pick } else { 0.0 };
    let d2 = if blend { second } else { d1 };
    ([d1, d2], if blend { fraction } else { 0.0 }, nearest)
}

/// The face (0..5) and (s, t) of direction `d`, with the gradients
/// `[[ds/dx, dt/dx], [ds/dy, dt/dy]]` of `dd` (d/dx and d/dy of `d`).
fn cube_face(d: [f32; 3], dd: Option<[[f32; 3]; 2]>) -> (f32, [f32; 2], Option<[[f32; 2]; 2]>) {
    let a = d.map(f32::abs);
    let x_major = a[1] <= a[0] && a[2] <= a[0];
    let y_major = a[2] <= a[1];
    let pos = d.map(|x| 0.0 < x);
    let choose = |x: f32, y: f32, z: f32| {
        if x_major {
            x
        } else if y_major {
            y
        } else {
            z
        }
    };
    let pick = |c: bool, x: f32, y: f32| if c { x } else { y };
    let face = choose(pick(pos[0], 0.0, 1.0), pick(pos[1], 2.0, 3.0), pick(pos[2], 4.0, 5.0));
    let sc = choose(pick(pos[0], -d[2], d[2]), d[0], pick(pos[2], d[0], -d[0]));
    let tc = choose(-d[1], pick(pos[1], d[2], -d[2]), -d[1]);
    let r = 1.0 / choose(a[0], a[1], a[2]);
    let q = [sc * r, tc * r];
    let st = q.map(|q| q * 0.5 + 0.5);
    let grads = dd.map(|dd| {
        let half_r = r * 0.5;
        dd.map(|v| {
            let dsc = choose(pick(pos[0], -v[2], v[2]), v[0], pick(pos[2], v[0], -v[0]));
            let dtc = choose(-v[1], pick(pos[1], v[2], -v[2]), -v[1]);
            let dm = choose(pick(pos[0], v[0], -v[0]), pick(pos[1], v[1], -v[1]), pick(pos[2], v[2], -v[2]));
            [0, 1].map(|axis| (-q[axis] * dm + [dsc, dtc][axis]) * half_r)
        })
    });
    (face, st, grads)
}

/// The direction of (sc, tc) on face `face`'s plane.
fn face_direction(face: f32, sc: f32, tc: f32) -> [f32; 3] {
    match face as u32 {
        0 => [1.0, -tc, -sc],
        1 => [-1.0, -tc, sc],
        2 => [sc, 1.0, tc],
        3 => [sc, -1.0, -tc],
        4 => [sc, -tc, 1.0],
        _ => [-sc, -tc, -1.0],
    }
}

/// The level of detail of the face gradients `g`, level 0's face `n0` wide.
fn lambda_of(g: [[f32; 2]; 2], n0: u32) -> f32 {
    let nf = n0 as i32 as f32;
    let len = |[du, dv]: [f32; 2]| {
        let (a, b) = (du * nf, dv * nf);
        b * b + a * a
    };
    len(g[0]).max(len(g[1])).log2() * 0.5
}

/// One tap a level's footprint reads: the face and the point a quarter
/// texel past the texel's centre (in [0, 1] on that face), and whether the
/// tap is past a corner of the look-up's face.
#[derive(Clone, Copy, Debug)]
struct Tap {
    face: f32,
    at: [f32; 2],
    corner: bool,
}

/// The four taps at a level whose face is `n` texels wide, in footprint
/// order (i0, j0), (i1, j0), (i0, j1), (i1, j1).
fn level_taps(face: f32, st: [f32; 2], n: u32) -> [Tap; 4] {
    let nf = n as i32 as f32;
    let rn = 1.0 / nf;
    let last = nf + -1.0;
    let two_rn = rn + rn;
    let centre0 = rn + -1.0;
    let per_axis = |s: f32| {
        let i0 = (s * nf + -0.5).floor();
        [i0, i0 + 1.0].map(|i| (i < 0.0 || nf <= i, i * two_rn + centre0))
    };
    let (u, v) = (per_axis(st[0]), per_axis(st[1]));
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| {
        let p = face_direction(face, u[a].1, v[b].1);
        let (tap_face, tap_st, _) = cube_face(p, None);
        let at = tap_st.map(|x| ((x * nf).floor().max(0.0).min(last) + 0.75) * rn);
        Tap { face: tap_face, at, corner: u[a].0 && v[b].0 }
    })
}

/// The bilinear weights of a footprint at (s, t) over a level `w x h`: NEAREST
/// within the level takes the nearer texel alone.
fn weights(st: [f32; 2], size: [u32; 2], nearest: bool) -> [f32; 2] {
    let w = |x: f32, n: u32| {
        let s = x * n as i32 as f32 + -0.5;
        let fract = s + -s.floor();
        match (nearest, 0.5 <= fract) {
            (false, _) => fract,
            (true, true) => 1.0,
            (true, false) => 0.0,
        }
    };
    [w(st[0], size[0]), w(st[1], size[1])]
}

/// What the program returns for a cube look-up at `face`/`st`: at the
/// level(s) `word` reads at `lambda`, the taps' compares (`compared`), a
/// corner tap the mean of the other three, weighted per `weights`, the two
/// levels mixed.
fn cube_model(
    word: u32,
    lambda: f32,
    face: f32,
    st: [f32; 2],
    size: impl Fn(u32) -> u32,
    compared: impl Fn(u32, &Tap) -> f32,
) -> f32 {
    let ([d1, d2], t, nearest) = pcf_levels(word, lambda);
    let at = |d: f32| {
        let n = size(d as u32);
        let taps = level_taps(face, st, n);
        let mut c = taps.map(|tap| compared(d as u32, &tap));
        let sum = (c[0] + c[1]) + (c[2] + c[3]);
        for (cj, tap) in c.iter_mut().zip(taps) {
            if tap.corner {
                *cj = (sum + -*cj) * (1.0 / 3.0);
            }
        }
        let w = weights(st, [n, n], nearest);
        mix(mix(c[0], c[1], w[0]), mix(c[2], c[3], w[0]), w[1])
    };
    mix(at(d1), at(d2), t)
}

/// The compare of a texel of depth `x` against `dref` under `op` (bits
/// less / equal / greater, as the 2D test's `want`).
fn compare(op: u8, dref: f32, x: f32) -> f32 {
    let holds = (op & 1 != 0 && dref < x) || (op & 2 != 0 && dref == x) || (op & 4 != 0 && x < dref);
    if holds {
        1.0
    } else {
        0.0
    }
}

/// The texel-by-texel percentage-closer draw of `sampler` (`samplerCubeShadow`
/// or `sampler2DArrayShadow`) as `texture(s, c)`: the byte model runs the
/// program with the descriptor's own sampler words, a reference between the
/// middle depths of the first level's footprint so some taps pass and some
/// do not, and each pixel is compared with the host model of the
/// percentage-closer value (the taps of every level the filter reads
/// compared, weighted, the levels mixed), within one in 255 as the 2D test.
/// Returns the pixels' model values.
fn draw_shadow_pcf(sampler: &str, type_: u8, mag: u8, min: u8, mip: u8) -> Vec<f32> {
    draw_shadow_pcf_at(sampler, type_, mag, min, mip, [0.31, -0.42, 0.9])
}

/// `draw_shadow_pcf` for a cube look-up along `dir`.
fn draw_shadow_pcf_at(sampler: &str, type_: u8, mag: u8, min: u8, mip: u8, dir: [f32; 3]) -> Vec<f32> {
    let cube = type_ == GLES_TEXTYPE_CUBE;
    let op = 4u8;
    let t = GlesTextureBind { type_, layers: 4, ..bind(mag, min, mip, op) };
    let what = format!("{sampler} type {type_} mag {mag} min {min} mip {mip}");
    let (image, gathers, uniforms) = compile_for(sampler, "o = vec4(texture(s, c));");
    let desc = texture_descriptor(&t);
    /* the sampler meta word 13: bit 0 is the compare per texel */
    let word = desc[13];
    let marker = usc_exec::named(7, "s", 99);
    let state = usc_exec::tex_state(marker);
    let size = |d: u32| usc_exec::tex_size_2d(state, d);
    let (w0, h0) = (size(0)[0], size(0)[1]);
    let quad = |x: f32, op: &str| f32::from_bits(usc_exec::alu(op, &[x.to_bits()]).unwrap());
    /* the look-up: a cube direction inside a face, off its centre, and its
     * level of detail from the quad's derivatives; an array's layer 1 */
    let layer = 1u32.min(usc_exec::tex_depth(marker));
    let (c3, st, lambda) = if cube {
        let dd = [dir.map(|x| quad(x, "fdsx")), dir.map(|x| quad(x, "fdsy"))];
        let (face, st, grads) = cube_face(dir, Some(dd));
        (dir, (face, st), lambda_of(grads.unwrap(), w0))
    } else {
        let (u, v) = (0.3137f32, 0.7712f32);
        let len = |op: &str| {
            let (a, b) = (quad(u, op) * w0 as i32 as f32, quad(v, op) * h0 as i32 as f32);
            b * b + a * a
        };
        ([u, v, layer as f32], (0.0, [u, v]), len("fdsx").max(len("fdsy")).log2() * 0.5)
    };
    let (face, st) = st;
    /* the texel the gather reads at level `d` for a tap (a cube) or the
     * look-up (an array) in the byte model */
    let texel = |d: u32, tap: &Tap| -> f32 {
        let level = d as f32;
        let m = usc_exec::marker_at_level(marker, level.to_bits());
        let (u, v) = {
            let [sc, tc] = tap.at.map(|a| a * 2.0 + -1.0);
            usc_exec::cube_uv(state, face_direction(tap.face, sc, tc).map(f32::to_bits), Some(level.to_bits()))
        };
        f32::from_bits(usc_exec::gather_model(m, u, v, [0, 0])[0])
    };
    let array_taps = |d: u32| -> [f32; 4] {
        let m = usc_exec::marker_at_layer(usc_exec::marker_at_level(marker, (d as f32).to_bits()), layer);
        usc_exec::gather_model(m, st[0].to_bits(), st[1].to_bits(), [0, 0]).map(f32::from_bits)
    };
    let ([d1, _], _, _) = pcf_levels(word, lambda);
    let mut sorted = if cube {
        level_taps(face, st, size(d1 as u32)[0]).map(|tap| texel(d1 as u32, &tap))
    } else {
        array_taps(d1 as u32)
    };
    sorted.sort_by(f32::total_cmp);
    let dref = (sorted[1] + sorted[2]) * 0.5;
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    inp.shared[0..4].copy_from_slice(&usc_exec::tex_state(marker));
    inp.shared[4..7].copy_from_slice(&usc_exec::tex_meta(marker));
    inp.shared[8..12].copy_from_slice(&desc[8..12]);
    inp.shared[12..14].copy_from_slice(&desc[12..14]);
    inp.shared[16..20].copy_from_slice(&desc[16..20]);
    usc_exec::set_smp_meta([desc[12], desc[13]]);
    for g in &gathers {
        let words = [inp.shared[g.state as usize], inp.shared[g.state as usize + 1]];
        tpu_gather_sampler(&desc, words).unwrap_or_else(|e| panic!("{what}: shared register {}: {e}", g.state));
    }
    let lanes = [c3[0], c3[1], c3[2], dref];
    for (name, off, dwords) in &uniforms {
        for k in 0..u32::from(*dwords) {
            inp.shared[20 + usize::from(*off) + k as usize] = match name.as_str() {
                "c" => lanes[k as usize].to_bits(),
                n if n.starts_with("pvr_layers_") => 4f32.to_bits(),
                _ => 0,
            };
        }
    }
    let px = *usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("{what}: {e}")).get(&0).unwrap();
    if word & 1 == 0 {
        /* the compare is the TPU's, not per texel: no host model */
        return Vec::new();
    }
    let want = if cube {
        cube_model(word, lambda, face, st, |d| size(d)[0], |d, tap| compare(op, dref, texel(d, tap)))
    } else {
        let ([d1, d2], t, nearest) = pcf_levels(word, lambda);
        let at = |d: f32| {
            let c = array_taps(d as u32).map(|x| compare(op, dref, x));
            let w = weights(st, size(d as u32), nearest);
            mix(mix(c[0], c[1], w[0]), mix(c[2], c[3], w[0]), w[1])
        };
        mix(at(d1), at(d2), t)
    };
    let w8 = (want.clamp(0.0, 1.0) * 255.0).round() as u32;
    assert!(
        (px & 0xff).abs_diff(w8) <= 1,
        "{what} word {word:#x} lambda {lambda}: the pixel {}, the percentage-closer value {w8} ({want})",
        px & 0xff
    );
    vec![want]
}

/// `samplerCubeShadow` through the gather sampler, NEAREST and the LINEAR
/// and `*_MIPMAP_LINEAR` filters of the bind.
#[test]
fn a_cube_shadow_look_up_gathers_through_the_gather_sampler() {
    let mut runs = 0;
    let mut fractions = Vec::new();
    for (mag, min, mip) in [(0u8, 0u8, 0u8), (0, 0, 2), (1, 1, 0), (1, 1, 2)] {
        draw_shadow_type("samplerCubeShadow", "texture(s, c)", GLES_TEXTYPE_CUBE, mag, min, mip);
        fractions.extend(draw_shadow_pcf("samplerCubeShadow", GLES_TEXTYPE_CUBE, mag, min, mip));
        runs += 1;
    }
    assert_eq!(runs, 4);
    assert!(fractions.iter().any(|f| 0.0 < *f && *f < 1.0), "no fractional percentage-closer value: {fractions:?}");
}

/// `sampler2DArrayShadow` through the gather sampler, as above.
#[test]
fn a_2d_array_shadow_look_up_gathers_through_the_gather_sampler() {
    let mut runs = 0;
    let mut fractions = Vec::new();
    for (mag, min, mip) in [(0u8, 0u8, 0u8), (0, 0, 2), (1, 1, 0), (1, 1, 2)] {
        draw_shadow_type("sampler2DArrayShadow", "texture(s, c)", GLES_TEXTYPE_2D_ARRAY, mag, min, mip);
        fractions.extend(draw_shadow_pcf("sampler2DArrayShadow", GLES_TEXTYPE_2D_ARRAY, mag, min, mip));
        runs += 1;
    }
    assert_eq!(runs, 4);
    assert!(fractions.iter().any(|f| 0.0 < *f && *f < 1.0), "no fractional percentage-closer value: {fractions:?}");
}

/// A cube look-up whose 2x2 footprint crosses a face edge (+Z face, s near
/// one) and one that crosses a corner (s and t both near one), NEAREST and
/// LINEAR within the level and with and without mipmaps, each pixel checked
/// against the cube model (an edge tap on the neighbour face, a corner tap
/// the mean of the other three). The NEAREST within-level filter (mag 0,
/// min 0) is among the binds.
#[test]
fn a_cube_shadow_look_up_across_a_face_edge_and_a_corner_gathers_per_texel() {
    let mut fractions = Vec::new();
    for dir in [[0.97f32, -0.1, 1.0], [-0.98, 0.2, 1.0], [0.2, 0.97, 1.0], [0.98, 0.97, 1.0], [-0.97, -0.98, 1.0]] {
        for (mag, min, mip) in [(0u8, 0u8, 0u8), (0, 0, 2), (1, 1, 0), (1, 1, 2)] {
            fractions.extend(draw_shadow_pcf_at("samplerCubeShadow", GLES_TEXTYPE_CUBE, mag, min, mip, dir));
        }
    }
    assert!(fractions.iter().any(|f| 0.0 < *f && *f < 1.0), "no fractional percentage-closer value: {fractions:?}");
}
