// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The exact projected level of a native 3D look-up on the PowerVR online
//! compiler (family pvr-3d-projected-lod, dEQP-GLES3
//! texture.mipmap.3d.projected.*, #1285; docs/notes/pvr-tex-mipmap-es3.md
//! M8 and section 6).
//!
//! dEQP's `COORDTYPE_PROJECTED` draws the quad with a per-vertex w and
//! samples `texture(u_sampler, v_texCoord)` of a perspective varying. The
//! TPU's implicit level takes one set of derivatives per 2x2 quad, which for
//! a perspective varying is not the pixel's, and the verifier rejects the
//! level of some pixels. `pvr_proj_lod` (mode 2, the default) gives the 2D
//! and the native cube look-up the exact per-pixel derivatives from the
//! iterator's planes; this pins that a native 3D look-up (`pvr_native_3d`,
//! on by default) takes them too, for all three coordinates:
//!
//! - `texture(sampler3D, v)` of a smooth `vec3` varying compiles to one `smp`
//!   with `dmn` 3d and `lodm` gradients, and its six gradient words, run in
//!   the byte model, are d/dx = (A_P - u A_Q) / Q and d/dy = (B_P - u B_Q) / Q
//!   per coordinate (P the component's plane, Q the W plane), in pco's order
//!   (d/dx, d/dy of u, then v, then w; pco_nir_tex.c:274-283), with every
//!   coefficient distinct so a slope from the wrong plane or a swap shows;
//! - mode 1 (2D only) and mode 0 keep the TPU's level, and so does the grid
//!   of slices (`pvr_native_3d` off), which has no gradient form for its
//!   two-slice mix;
//! - a flat varying, a coordinate computed from the varying, and a sampler
//!   variant with no mipmap filter (`LodKey::mip_free`) keep it too;
//! - `textureProj(sampler3D, vec4)` compiles to one native 3D `smp` with
//!   `lodm` gradients too, from the quotient's own planes: that form is
//!   pinned in `tests/pvr_proj_lod_3d.rs` (dEQP's projected mipmap cases do
//!   not call `textureProj`).
//!
//! The host model draws no picture (a texture is a marker, the host OSAL
//! renders black), so the result is the gradient words, not pixels; the
//! board check is `texture.mipmap.3d.projected.*` 12 of 12 (AM62P tree row
//! of `texture.mipmap.3d`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_3d_proj_lod
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::reflect::NO_BLOCK;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{set_compile_lod_key, LodKey};

mod usc_exec;

/// The compiler keeps its output in one arena and the switches are
/// process-wide: one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The switches of one compile.
#[derive(Clone, Copy)]
struct Switches {
    proj_lod: i32,
    native_3d: bool,
    mip_free: bool,
}

const DEFAULTS: Switches = Switches { proj_lod: 2, native_3d: true, mip_free: false };

/// What one compile gave, run once in the byte model.
struct Run {
    /// `(dmn, lodm)` of each `smp`.
    smps: Vec<(u32, u32)>,
    /// The gradient words of each gradient sample the model ran.
    grads: Vec<Vec<u32>>,
    /// The coefficient file the run read.
    coeff: Vec<u32>,
    /// The first varying's coefficient.
    at: usize,
    uses_z: bool,
}

fn enum_value(field: &str, name: &str) -> u32 {
    yakogl::shaderc::online::powervr::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == field)
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .unwrap_or_else(|| panic!("{field} has no value {name}"))
}

/// Compile `src` as a fragment shader under `sw` (the switches back at their
/// defaults after, panic or not) and run it once in the byte model with
/// distinct plane coefficients.
fn compile_and_run(src: &str, sw: Switches) -> Run {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Back(LodKey);
    impl Drop for Back {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_proj_lod(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
            set_compile_lod_key(self.0);
        }
    }
    let old = set_compile_lod_key(LodKey { mip_free: u32::from(sw.mip_free), ..LodKey::NONE });
    let _back = Back(old);
    yakogl::shaderc::pvr_set_proj_lod(sw.proj_lod);
    yakogl::shaderc::pvr_set_native_3d(i32::from(sw.native_3d));
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| e.msg).unwrap();
        let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut smps = Vec::new();
        let mut off = 0;
        while off < image.len() {
            let g = decode_group(&image, off).expect("decodes");
            for (_, ph, r) in g.instrs() {
                if ops_for(r, ph).any(|o| o.name == "smp") {
                    smps.push((r.get("dmn").unwrap_or(0), r.get("lodm").unwrap_or(0)));
                }
            }
            if g.total == 0 {
                break;
            }
            off += g.total;
        }
        /* the shared file as the driver fills it: one 20-dword descriptor per
         * sampler in binding order, its first word the model's marker */
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        let mut samplers: Vec<_> = rows.iter().filter(|u| u.dword_off == NO_BLOCK).collect();
        samplers.sort_by_key(|u| u.binding);
        for (i, _) in samplers.iter().enumerate() {
            let marker = usc_exec::named(7, "s", 99);
            inp.shared[20 * i..20 * i + 4].copy_from_slice(&usc_exec::tex_state(marker));
            inp.shared[20 * i + 4..20 * i + 7].copy_from_slice(&usc_exec::tex_meta(marker));
        }
        for (i, c) in inp.coeff.iter_mut().enumerate().take(64) {
            *c = (0.75 + 0.125 * i as f32 + 0.001 * (i * i) as f32).to_bits();
        }
        /* Z's four, then W's four when iterated, then the varyings */
        let at = 4 * usize::from(rec.uses_z != 0) + 4 * usize::from(rec.uses_w != 0);
        let _ = usc_exec::take_gradients();
        usc_exec::run_binary(&image, &inp, true).expect("runs");
        Run { smps, grads: usc_exec::take_gradients(), coeff: inp.coeff.clone(), at, uses_z: rec.uses_z != 0 }
    })
    .unwrap()
}

/// dEQP's TextureRenderer 3D fragment program (GLSL 300 es, highp), with
/// the varying's qualifier and the look-up given.
fn deqp_fragment(qualifier: &str, ty: &str, lookup: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
         {qualifier}in highp {ty} v_texCoord;\nuniform highp sampler3D s;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n\
         void main (void)\n{{\n\tdEQP_FragColor = vec4({lookup}) * u_scale + u_bias;\n}}\n"
    )
}

/// The six gradient words a run's one gradient sample must carry: d/dx and
/// d/dy of each of the three coordinates from the varying's planes.
fn plane_gradients(r: &Run) -> Vec<u32> {
    let f = |i: usize| f32::from_bits(r.coeff[i]);
    /* W's plane straight after Z's; the model's no-divide iterate of it is
     * its first coefficient */
    let w = if r.uses_z { 4 } else { 0 };
    let (q, wa, wb) = (f(w), f(w), f(w + 1));
    let rq = 1.0 / q;
    let mut want = Vec::new();
    for k in 0..3 {
        let p = r.at + 4 * k;
        let u = f(p);
        want.push(((f(p) + -(u * wa)) * rq).to_bits());
        want.push(((f(p + 1) + -(u * wb)) * rq).to_bits());
    }
    want
}

fn assert_plane_gradients(r: &Run, what: &str) {
    assert_eq!(r.grads.len(), 1, "{what}: one gradient sample");
    let want = plane_gradients(r);
    let close =
        |x: u32, y: u32| (f32::from_bits(x) - f32::from_bits(y)).abs() <= 1e-5 * f32::from_bits(y).abs().max(1.0);
    assert!(
        r.grads[0].len() == want.len() && r.grads[0].iter().zip(&want).all(|(g, w)| close(*g, *w)),
        "{what}: gradients {:?}, want {:?}",
        r.grads[0].iter().map(|x| f32::from_bits(*x)).collect::<Vec<_>>(),
        want.iter().map(|x| f32::from_bits(*x)).collect::<Vec<_>>()
    );
}

/// The projected mipmap case's program at the defaults: one native 3D `smp`
/// with `lodm` gradients, and the six words are the planes' derivatives.
#[test]
fn a_native_3d_lookup_of_a_perspective_varying_takes_its_plane_gradients() {
    let src = deqp_fragment("", "vec3", "texture(s, v_texCoord)");
    let r = compile_and_run(&src, DEFAULTS);
    assert_eq!(r.smps, vec![(enum_value("dmn", "3d"), enum_value("lodm", "gradients"))], "one 3D gradient smp");
    assert_plane_gradients(&r, "texture(sampler3D, v)");
}

/// Below mode 2, with the grid of slices, or where the level cannot change
/// a texel or the coordinate is not the varying as read, the look-up keeps
/// the TPU's own level: no gradient sample.
#[test]
fn the_tpu_level_is_kept_where_the_gradients_do_not_apply() {
    let plain = deqp_fragment("", "vec3", "texture(s, v_texCoord)");
    let cases: &[(&str, String, Switches, Option<u32>)] = &[
        ("mode 0", plain.clone(), Switches { proj_lod: 0, ..DEFAULTS }, Some(enum_value("dmn", "3d"))),
        ("mode 1 (2D only)", plain.clone(), Switches { proj_lod: 1, ..DEFAULTS }, Some(enum_value("dmn", "3d"))),
        ("no mipmap filter", plain.clone(), Switches { mip_free: true, ..DEFAULTS }, Some(enum_value("dmn", "3d"))),
        (
            "flat varying",
            deqp_fragment("flat ", "vec3", "texture(s, v_texCoord)"),
            DEFAULTS,
            Some(enum_value("dmn", "3d")),
        ),
        (
            "computed coordinate",
            deqp_fragment("", "vec3", "texture(s, v_texCoord * 0.5)"),
            DEFAULTS,
            Some(enum_value("dmn", "3d")),
        ),
        /* the grid of slices: two 2D samples, no gradient form */
        ("grid of slices", plain, Switches { native_3d: false, ..DEFAULTS }, None),
    ];
    let normal = enum_value("lodm", "normal");
    for (what, src, sw, dmn) in cases {
        let r = compile_and_run(src, *sw);
        assert!(r.grads.is_empty(), "{what}: gradients where the TPU's level was meant");
        assert!(r.smps.iter().all(|(_, l)| *l == normal), "{what}: lodm {:?}", r.smps);
        match dmn {
            Some(d) => assert_eq!(r.smps.iter().map(|(d, _)| *d).collect::<Vec<_>>(), vec![*d], "{what}"),
            None => assert!(r.smps.len() == 2 && r.smps.iter().all(|(d, _)| *d == enum_value("dmn", "2d")), "{what}"),
        }
    }
}

/// `textureProj(sampler3D, vec4)` of a perspective varying: one native 3D
/// `smp` with gradients (their words: `tests/pvr_proj_lod_3d.rs`).
#[test]
fn texture_proj_on_a_volume_takes_gradients() {
    let src = deqp_fragment("", "vec4", "textureProj(s, v_texCoord)");
    let r = compile_and_run(&src, DEFAULTS);
    assert_eq!(r.grads.len(), 1, "textureProj: one gradient sample");
    assert_eq!(r.smps, vec![(enum_value("dmn", "3d"), enum_value("lodm", "gradients"))], "one 3D gradient smp");
}
