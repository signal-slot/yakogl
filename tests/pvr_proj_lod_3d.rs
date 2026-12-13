// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The exact level of `textureProj(sampler3D, p)` on the PowerVR online
//! compiler's native-3D arm (family pvr-3d-projected-lod, #1285 / #313;
//! docs/notes/pvr-tex-mipmap-es3.md M8 and section 6).
//!
//! `tests/pvr_3d_proj_lod.rs` pins the exact plane gradients of
//! `texture(sampler3D, v)` over a perspective varying (dEQP's
//! `texture.mipmap.3d.projected.*`). This pins the projective form: the
//! quotient u_k = p_k / p.w of two varyings is P_k / P_w, a ratio of two
//! planes, so the shader divides by q first and then takes
//!
//! ```text
//! du_k/dx = (A_k - u_k A_w) / (q Q)    du_k/dy = (B_k - u_k B_w) / (q Q)
//! ```
//!
//! for s, t and r (Q the W plane, A/B a plane's x/y coefficient), which the
//! TPU scales by the level's width, height and depth. The quotient is not
//! affine even when the vertex shader writes a constant W, so a constant W
//! keeps these gradients (it drops the plain look-up's).
//!
//! - the emitted words: `textureProj(sampler3D, vec4)` of a smooth varying
//!   compiles to one `smp` with `dmn` 3d and `lodm` gradients, and its six
//!   gradient words, run in the byte model, are the formula above in pco's
//!   order (d/dx, d/dy of u, then v, then w; pco_nir_tex.c:274-283);
//! - the formula against a reference: for a few projected triangles the
//!   level from the formula, scaled by a 32x16x8 volume's extents, matches
//!   the level ES 3.0 section 3.8.10 gives from numerical derivatives of
//!   p.xyz / p.w;
//! - mode 1, the grid of slices, a flat varying and a mip-free sampler
//!   keep the TPU's level;
//! - the plain `texture(sampler3D, v)` (this file's first form, from
//!   `6bca8839b`; its gradient words are pinned in `tests/pvr_3d_proj_lod.rs`):
//!   three SampleGrad pairs on the native arm at mode 2, and the grid's and
//!   a uniform coordinate's code the same in every mode.
//!
//! The host model draws no picture (a texture is a marker, the host OSAL
//! renders black): the board check is a native-3D image of the
//! `textureproj` sampler3d cases of shaders.texture_functions.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_proj_lod_3d
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::isa_tables::ENUMS;
use yakogl::shaderc::online::powervr::sel::SelOp;
use yakogl::shaderc::online::powervr::select::select;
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
    w_constant: bool,
}

const DEFAULTS: Switches = Switches { proj_lod: 2, native_3d: true, mip_free: false, w_constant: false };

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
    struct Back(LodKey, bool);
    impl Drop for Back {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_proj_lod(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
            yakogl::shaderc::set_fs_w_constant(self.1);
            set_compile_lod_key(self.0);
        }
    }
    let old = set_compile_lod_key(LodKey { mip_free: u32::from(sw.mip_free), ..LodKey::NONE });
    let old_w = yakogl::shaderc::set_fs_w_constant(sw.w_constant);
    let _back = Back(old, old_w);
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

/// dEQP's shaders.texture_functions fragment form of `textureProj` on a
/// sampler3D (GLSL 300 es), with the varying's qualifier and the look-up.
fn proj_fragment(qualifier: &str, lookup: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n\
         {qualifier}in highp vec4 v_texCoord;\nuniform highp sampler3D s;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n\
         void main (void)\n{{\n\to_color = vec4({lookup}) * u_scale + u_bias;\n}}\n"
    )
}

/// The six gradient words the one gradient sample must carry, computed as
/// the shader does (1/q, the quotients, then (A_k - u_k A_w) * (1/q)(1/Q))
/// from the model's coefficient file: the model hands every iterate the
/// plane's first coefficient, and its no-divide iterate of W is W's first.
fn proj_gradients(r: &Run) -> Vec<u32> {
    let f = |i: usize| f32::from_bits(r.coeff[i]);
    let w = if r.uses_z { 4 } else { 0 };
    let rq = 1.0 / f(w);
    let pw = r.at + 12;
    let rcp_q = 1.0 / f(pw);
    let rpw = rcp_q * rq;
    let mut want = Vec::new();
    for k in 0..3 {
        let p = r.at + 4 * k;
        let u = f(p) * rcp_q;
        want.push(((f(p) + -(u * f(pw))) * rpw).to_bits());
        want.push(((f(p + 1) + -(u * f(pw + 1))) * rpw).to_bits());
    }
    want
}

/// The words of the plain look-up's form (W's plane in place of q's): a
/// projective look-up that took them would be wrong.
fn plain_gradients(r: &Run) -> Vec<f32> {
    let f = |i: usize| f32::from_bits(r.coeff[i]);
    let w = if r.uses_z { 4 } else { 0 };
    let (q, wa, wb) = (f(w), f(w), f(w + 1));
    let mut want = Vec::new();
    for k in 0..3 {
        let p = r.at + 4 * k;
        let u = f(p);
        want.push((f(p) - u * wa) / q);
        want.push((f(p + 1) - u * wb) / q);
    }
    want
}

fn close(x: f32, y: f32) -> bool {
    (x - y).abs() <= 1e-5 * y.abs().max(1.0)
}

fn assert_proj_gradients(r: &Run, what: &str) {
    assert_eq!(r.smps, vec![(enum_value("dmn", "3d"), enum_value("lodm", "gradients"))], "{what}: one 3D gradient smp");
    assert_eq!(r.grads.len(), 1, "{what}: one gradient sample");
    let got: Vec<f32> = r.grads[0].iter().map(|x| f32::from_bits(*x)).collect();
    let want: Vec<f32> = proj_gradients(r).iter().map(|x| f32::from_bits(*x)).collect();
    assert!(
        got.len() == 6 && got.iter().zip(&want).all(|(g, w)| close(*g, *w)),
        "{what}: gradients {got:?}, want {want:?}"
    );
    /* the y terms tell q's plane from W's (the model's iterate equals the A
     * coefficient, so both forms' x terms vanish) */
    let plain = plain_gradients(r);
    assert!(
        [1, 3, 5].iter().all(|&i| !close(got[i], plain[i])),
        "{what}: the plain look-up's W-plane gradients {got:?}"
    );
}

/// `textureProj(sampler3D, v)` of a smooth vec4 varying at the defaults:
/// divided by q, then the quotient's exact gradients.
#[test]
fn texture_proj_on_a_native_volume_takes_the_quotients_gradients() {
    let r = compile_and_run(&proj_fragment("", "textureProj(s, v_texCoord)"), DEFAULTS);
    assert_proj_gradients(&r, "textureProj(sampler3D, v)");
}

/// A constant W leaves the quotient non-affine: the gradients stay.
#[test]
fn a_constant_w_keeps_the_projective_gradients() {
    let r =
        compile_and_run(&proj_fragment("", "textureProj(s, v_texCoord)"), Switches { w_constant: true, ..DEFAULTS });
    assert_proj_gradients(&r, "textureProj under a constant W");
}

/// Below mode 2, with the grid of slices, for a flat varying and for a
/// sampler variant with no mipmap filter, the TPU's level stays.
#[test]
fn the_tpu_level_is_kept_where_the_gradients_do_not_apply() {
    let plain = proj_fragment("", "textureProj(s, v_texCoord)");
    let cases: &[(&str, String, Switches, bool)] = &[
        ("mode 0", plain.clone(), Switches { proj_lod: 0, ..DEFAULTS }, true),
        ("mode 1 (2D only)", plain.clone(), Switches { proj_lod: 1, ..DEFAULTS }, true),
        ("no mipmap filter", plain.clone(), Switches { mip_free: true, ..DEFAULTS }, true),
        ("flat varying", proj_fragment("flat ", "textureProj(s, v_texCoord)"), DEFAULTS, true),
        ("computed coordinate", proj_fragment("", "textureProj(s, v_texCoord * 0.5)"), DEFAULTS, true),
        ("grid of slices", plain, Switches { native_3d: false, ..DEFAULTS }, false),
    ];
    let normal = enum_value("lodm", "normal");
    for (what, src, sw, native) in cases {
        let r = compile_and_run(src, *sw);
        assert!(r.grads.is_empty(), "{what}: gradients where the TPU's level was meant");
        assert!(r.smps.iter().all(|(_, l)| *l == normal), "{what}: lodm {:?}", r.smps);
        if *native {
            assert_eq!(r.smps.iter().map(|(d, _)| *d).collect::<Vec<_>>(), vec![enum_value("dmn", "3d")], "{what}");
        }
    }
}

/// A projected triangle in window space: each of s, t, r, q is c / Q with
/// c and Q affine in (x, y) (perspective-correct interpolation).
struct Tri {
    /// `[a, b, c]` of s, t, r, q's numerators: a x + b y + c.
    planes: [[f64; 3]; 4],
    /// The W plane `[a, b, c]`.
    w: [f64; 3],
}

impl Tri {
    fn at(p: &[f64; 3], x: f64, y: f64) -> f64 {
        p[0] * x + p[1] * y + p[2]
    }
    /// The iterated vec4 at (x, y).
    fn iterate(&self, x: f64, y: f64) -> [f64; 4] {
        let q = Self::at(&self.w, x, y);
        self.planes.map(|p| Self::at(&p, x, y) / q)
    }
    /// textureProj's coordinate p.xyz / p.w at (x, y).
    fn quotient(&self, x: f64, y: f64) -> [f64; 3] {
        let v = self.iterate(x, y);
        [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
    }
}

/// ES 3.0 3.8.10: lambda = log2(rho), rho the larger length of the scaled
/// x and y derivative vectors.
fn lod_of(dx: [f64; 3], dy: [f64; 3], size: [f64; 3]) -> f64 {
    let len = |d: [f64; 3]| ((d[0] * size[0]).powi(2) + (d[1] * size[1]).powi(2) + (d[2] * size[2]).powi(2)).sqrt();
    len(dx).max(len(dy)).log2()
}

/// The reference: central differences of the quotient at the pixel.
fn reference_lod(t: &Tri, x: f64, y: f64, size: [f64; 3]) -> f64 {
    let h = 1e-4;
    let (xp, xm, yp, ym) = (t.quotient(x + h, y), t.quotient(x - h, y), t.quotient(x, y + h), t.quotient(x, y - h));
    let dx = core::array::from_fn(|k| (xp[k] - xm[k]) / (2.0 * h));
    let dy = core::array::from_fn(|k| (yp[k] - ym[k]) / (2.0 * h));
    lod_of(dx, dy, size)
}

/// The shader's formula from what it has at the pixel: the iterated vec4,
/// the planes' a and b, and Q iterated with no divide.
fn formula_lod(t: &Tri, x: f64, y: f64, size: [f64; 3]) -> f64 {
    let v = t.iterate(x, y);
    let big_q = Tri::at(&t.w, x, y);
    let r = 1.0 / v[3];
    let rpw = r / big_q;
    let pw = t.planes[3];
    let mut dx = [0.0; 3];
    let mut dy = [0.0; 3];
    for k in 0..3 {
        let u = v[k] * r;
        dx[k] = (t.planes[k][0] - u * pw[0]) * rpw;
        dy[k] = (t.planes[k][1] - u * pw[1]) * rpw;
    }
    lod_of(dx, dy, size)
}

/// The formula the shader emits gives the reference level within dEQP's
/// 6 LOD bits (1/64) at a few pixels of a few projected triangles, with
/// both a varying W (a perspective quad) and a constant one.
#[test]
fn the_projected_3d_formula_matches_the_reference_level() {
    let size = [32.0, 16.0, 8.0];
    let tris = [
        /* dEQP-like: quad positions times w in 0.7..1.2, q varying too */
        Tri {
            planes: [[0.004, 0.001, 0.1], [-0.002, 0.006, 0.3], [0.003, 0.003, 0.05], [0.002, -0.001, 0.9]],
            w: [0.003, -0.002, 1.0],
        },
        /* a constant W: the quotient alone is not affine */
        Tri {
            planes: [[0.01, 0.0, 0.0], [0.0, 0.012, 0.0], [0.002, 0.004, 0.25], [0.005, 0.003, 1.2]],
            w: [0.0, 0.0, 1.0],
        },
        /* steep: q close to zero on one side */
        Tri {
            planes: [[0.02, -0.01, 0.5], [0.001, 0.03, -0.2], [-0.01, 0.002, 0.7], [-0.004, -0.003, 0.6]],
            w: [-0.001, 0.002, 0.8],
        },
    ];
    let pixels = [(0.5, 0.5), (17.5, 3.5), (40.5, 60.5), (63.5, 63.5)];
    for (i, t) in tris.iter().enumerate() {
        for &(x, y) in &pixels {
            let (want, got) = (reference_lod(t, x, y, size), formula_lod(t, x, y, size));
            assert!((want - got).abs() < 1.0 / 64.0, "triangle {i} at ({x}, {y}): formula {got}, reference {want}");
        }
    }
}

/* ---- the plain look-up (the first form of this file, 6bca8839b) ---- */

/// `f` with the switches set, and back at their defaults after it.
fn with<T>(native_3d: i32, proj_lod: i32, f: impl FnOnce() -> T) -> T {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
            yakogl::shaderc::pvr_set_proj_lod(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
        }
    }
    let _r = Reset;
    yakogl::shaderc::pvr_set_native_3d(native_3d);
    yakogl::shaderc::pvr_set_proj_lod(proj_lod);
    f()
}

fn shader(coord: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nuniform highp sampler3D s;\nuniform vec3 u;\nin vec3 v;\n\
         out vec4 o;\nvoid main() {{ o = texture(s, {coord}); }}\n"
    )
}

/// The code image, the `smp` `lodm` values, and the number of SampleGrad
/// groups before the sample.
fn compile(src: &str) -> (Vec<u8>, Vec<u32>, usize) {
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| e.msg).unwrap();
        let grads = select(&l.module, a)
            .unwrap_or_else(|e| panic!("select refused: {e:?}"))
            .groups
            .iter()
            .filter(|g| g.op == SelOp::SampleGrad)
            .count();
        let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut lodm = Vec::new();
        let mut off = 0;
        while off < image.len() {
            let g = decode_group(&image, off).expect("decodes");
            for (_, ph, r) in g.instrs() {
                if ops_for(r, ph).any(|o| o.name == "smp") {
                    lodm.push(r.get("lodm").unwrap_or(0));
                }
            }
            off += g.total;
        }
        (image, lodm, grads)
    })
    .unwrap()
}

fn lodm(name: &str) -> u32 {
    ENUMS
        .iter()
        .find(|e| e.name == "lodm")
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .unwrap()
}

#[test]
fn a_native_volume_of_a_varying_samples_with_plane_gradients() {
    let (_, l, grads) = with(1, 2, || compile(&shader("v")));
    assert_eq!(l, [lodm("gradients")], "one smp, explicit gradients");
    assert_eq!(grads, 3, "d/dx and d/dy of u, v and w");
}

#[test]
fn the_grid_and_the_lower_modes_keep_the_tpus_level() {
    let src = shader("v");
    let (grid2, l, g) = with(0, 2, || compile(&src));
    assert!(l.iter().all(|m| *m == lodm("normal")), "{l:?}");
    assert_eq!(g, 0);
    let (grid0, _, _) = with(0, 0, || compile(&src));
    assert_eq!(grid2, grid0, "the grid's code does not depend on pvr_proj_lod");
    let (n1, l, g) = with(1, 1, || compile(&src));
    let (n0, _, _) = with(1, 0, || compile(&src));
    assert_eq!((l, g), (vec![lodm("normal")], 0));
    assert_eq!(n1, n0, "mode 1 is 2D only");
}

#[test]
fn a_uniform_coordinate_keeps_the_tpus_level() {
    let src = shader("u");
    let (on, l, g) = with(1, 2, || compile(&src));
    let (off, _, _) = with(1, 0, || compile(&src));
    assert_eq!((l, g), (vec![lodm("normal")], 0));
    assert_eq!(on, off);
}
