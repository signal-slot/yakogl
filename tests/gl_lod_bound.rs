// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The per-draw bound on the highest mipmap level a sampler can read
//! (`src/gl/lod_bound.rs`, candidate 1 of docs/notes/terrain-mip-usage.md)
//! on glmark2 terrain's five mip-sampled draws, on negative cases, and
//! against a brute-force evaluation of the LOD over the pixels of small
//! random draws.
//!
//! Neither module is declared in a `mod.rs` yet; this test reaches both
//! through `#[path]` and uses nothing of the crate (`lod_bound.rs` reads
//! the input types of `mag_proof.rs` through `super::mag_proof`).
//!
//! gate: test host-test,gpu-powervr
//!
//! Each program is encoded by hand from glmark2's shader text at the commit
//! the harness pins, `22c527cb0556f3a1ac4445aaa52cc532760928d5`
//! (tools/hostharness/glmark2/README.md, "GLMARK2_SRC"), as
//! tests/gl_mag_proof.rs does; citations are `GLMARK2_SRC`-relative.
//!
//! The draws (terrain-mip-usage.md, "The chains: per-chain table"), all
//! with the fullscreen quad, `uvOffset` (0, 0), `uvScale` (1, 1) and
//! `GL_LINEAR_MIPMAP_LINEAR`:
//!
//! | chain | texture, level 0 | reader | viewport | levels the note says are read | bound |
//! |---|---|---|---|---|---|
//! | [1] | terrain target 800x600 | bloom H blur | 256x256 | 1, 2 | 2 |
//! | [2] | bloom H 256x256 | bloom V blur | 256x256 | 0, 1 | 1 |
//! | [3] | bloom V 256x256 | overlay | 800x600 | 0 | 0 |
//! | [4] | terrain target 800x600 | tilt-shift H blur | 800x600 | 0, 1 | 1 |
//! | [5] | tilt-shift H 800x600 | tilt-shift V blur | 800x600 | 0, 1 | 1 |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr --test gl_lod_bound
//! ```

#[allow(dead_code)]
#[path = "../src/gl/mag_proof.rs"]
mod mag_proof;

// `log2_upper` is the library's `log2` without `std` only; this copy of the
// file has `std`, and tests/pvr_chain_levels.rs tests the function.
#[path = "../src/gl/lod_bound.rs"]
#[allow(dead_code)]
mod lod_bound;

use lod_bound::*;
use mag_proof::{
    AttribSource, DrawState, Expr, FragmentStage, Program, TextureSize, UniformValue, VertexStage, Viewport,
};
use std::collections::{BTreeMap, HashMap};

// ---- expression helpers ----

fn attr(name: &str, width: usize) -> Expr {
    Expr::Attribute(name.into(), width)
}
fn vary(name: &str) -> Expr {
    Expr::Varying(name.into())
}
fn uni(name: &str) -> Expr {
    Expr::Uniform(name.into())
}
fn k(v: &[f64]) -> Expr {
    Expr::Const(v.to_vec())
}
fn add(a: Expr, b: Expr) -> Expr {
    Expr::Add(Box::new(a), Box::new(b))
}
fn mul(a: Expr, b: Expr) -> Expr {
    Expr::Mul(Box::new(a), Box::new(b))
}
fn matvec(m: Expr, v: Expr) -> Expr {
    Expr::MatVec(Box::new(m), Box::new(v))
}
fn swz(a: Expr, idx: &[usize]) -> Expr {
    Expr::Swizzle(Box::new(a), idx.to_vec())
}
fn vec_of(parts: Vec<Expr>) -> Expr {
    Expr::Construct(parts)
}
fn tex(sampler: &str, coord: Expr) -> Expr {
    Expr::Texture2D { sampler: sampler.into(), coord: Box::new(coord), bias: None, lod: None }
}
fn other(label: &str, args: Vec<Expr>) -> Expr {
    Expr::Other(label.into(), args)
}
fn abs(a: Expr) -> Expr {
    other("abs", vec![a])
}

// ---- glmark2's terrain programs ----

/// data/shaders/terrain-texture.vert:10-11
/// `vUv = uvScale * (position.xy * 0.5 + 0.5) + uvOffset;`
/// `gl_Position = vec4( position, 1.0);` (`attribute vec3 position`, :4).
fn terrain_texture_vert() -> VertexStage {
    let pos = attr("position", 3);
    VertexStage {
        varyings: vec![(
            "vUv".into(),
            add(mul(uni("uvScale"), add(mul(swz(pos.clone(), &[0, 1]), k(&[0.5])), k(&[0.5]))), uni("uvOffset")),
        )],
        position: vec_of(vec![pos, k(&[1.0])]),
    }
}

/// data/shaders/terrain-overlay.frag:8-9
/// `vec4 texel = texture2D(tDiffuse, vUv);`
/// `gl_FragColor = opacity * texel;`
fn overlay_frag_with(fetch: Expr) -> FragmentStage {
    FragmentStage { outputs: vec![mul(uni("opacity"), fetch)] }
}

fn overlay_program() -> Program {
    Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", vary("vUv"))) }
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    H,
    V,
}

/// The Gaussian kernel of src/scene-terrain/blur-renderer.cpp:83-104.
fn kernel(radius: usize, sigma: f64) -> Vec<f64> {
    let sigma = sigma.max(1.0);
    let s2 = 2.0 * sigma * sigma;
    let values: Vec<f64> =
        (0..=radius).map(|i| 1.0 / (std::f64::consts::PI * s2).sqrt() * (-((i * i) as f64) / s2).exp()).collect();
    let mut sum: f64 = values.iter().sum();
    sum += sum - values[0];
    values.iter().map(|v| v / sum).collect()
}

/// data/shaders/terrain-blur.frag:7-12 with the `$CONVOLUTION$` text of
/// src/scene-terrain/blur-renderer.cpp:108-147.
///
/// `tilt_shift == 1.0` gives `const float stepX = TextureStepX;`; any
/// other value gives
/// `float stepX = TextureStepX * abs(TiltShift - TextureCoord.y) / abs(1.0 - TiltShift);`
/// (:116, :125). terrain uses 0.0 for bloom and 0.5 for tilt-shift
/// (src/scene-terrain.cpp:88-121). The division by the constant
/// `abs(1.0 - TiltShift)` is folded into a constant factor by hand.
///
/// Each tap (:133-135, :142-144) is
/// `texture2D(Texture0, TextureCoord + vec2(<o>.0 * stepX, 0.0)) * Kernel|o|`
/// (or `vec2(0.0, <o>.0 * stepY)`), summed, and
/// `gl_FragColor = vec4(result.xyz, 1.0)` (:12). `TextureCoord = vUv` (:8).
fn blur_frag(radius: usize, sigma: f64, dir: Dir, step: f64, tilt_shift: f64) -> FragmentStage {
    let coord = vary("vUv");
    let step_expr = if tilt_shift == 1.0 {
        k(&[step])
    } else {
        mul(
            k(&[step]),
            mul(
                abs(add(k(&[tilt_shift]), mul(k(&[-1.0]), swz(coord.clone(), &[1])))),
                k(&[1.0 / (1.0 - tilt_shift).abs()]),
            ),
        )
    };
    let kern = kernel(radius, sigma);
    let mut result = k(&[0.0]);
    for i in 0..(2 * radius + 1) {
        let o = i as f64 - radius as f64;
        let off = mul(k(&[o]), step_expr.clone());
        let delta = match dir {
            Dir::H => vec_of(vec![off, k(&[0.0])]),
            Dir::V => vec_of(vec![k(&[0.0]), off]),
        };
        let tap = mul(tex("Texture0", add(coord.clone(), delta)), k(&[kern[(o.abs()) as usize]]));
        result = add(tap, result);
    }
    FragmentStage { outputs: vec![vec_of(vec![swz(result, &[0, 1, 2]), k(&[1.0])])] }
}

fn blur_program(radius: usize, sigma: f64, dir: Dir, step: f64, tilt_shift: f64) -> Program {
    Program { vertex: terrain_texture_vert(), fragment: blur_frag(radius, sigma, dir, step, tilt_shift) }
}

/// The quad of src/mesh.cpp:612-634 for `make_grid(1, 1, 2.0, 2.0, 0)`,
/// drawn as ul, ll, ur, ll, lr, ur.
fn quad_vertices() -> Vec<Vec<f64>> {
    let (a, b, c, d) = (vec![-1.0, 1.0, 0.0], vec![-1.0, -1.0, 0.0], vec![1.0, 1.0, 0.0], vec![1.0, -1.0, 0.0]);
    vec![a, b.clone(), c.clone(), b, d, c]
}

fn draw(viewport: (u32, u32), texture: (u32, u32)) -> DrawState {
    let mut attributes = BTreeMap::new();
    attributes.insert("position".to_string(), AttribSource::Vertices(quad_vertices()));
    let mut uniforms = BTreeMap::new();
    uniforms.insert("uvOffset".to_string(), UniformValue::Vec(vec![0.0, 0.0]));
    uniforms.insert("uvScale".to_string(), UniformValue::Vec(vec![1.0, 1.0]));
    // src/scene-terrain.cpp:103 (OverlayRenderer opacity 0.6).
    uniforms.insert("opacity".to_string(), UniformValue::Vec(vec![0.6]));
    DrawState {
        viewport: Viewport { width: viewport.0, height: viewport.1 },
        attributes,
        uniforms,
        texture: TextureSize { width: texture.0, height: texture.1 },
    }
}

const TRILINEAR: MinFilter = MinFilter::LinearMipmapLinear;

fn es2() -> LodState {
    LodState::es2(TRILINEAR)
}

fn highest(b: LodBound) -> (u32, f64) {
    match b {
        LodBound::Highest { level, rho_bound } => (level, rho_bound),
        LodBound::Unknown(u) => panic!("expected a bound, got Unknown({u:?})"),
    }
}

fn unknown(b: LodBound) -> LodUnknown {
    match b {
        LodBound::Unknown(u) => u,
        LodBound::Highest { level, rho_bound } => panic!("expected Unknown, got level {level} (rho {rho_bound})"),
    }
}

// Screen and bloom sizes: src/scene-terrain.cpp:62-64 (screen_res is the
// canvas, 800x600 in the harness and on the boards).
const SCREEN: (u32, u32) = (800, 600);
const BLOOM: (u32, u32) = (256, 256);

// Blur parameters: src/scene-terrain.cpp:88-121. bloom: radius 2, sigma
// 4.0, tilt_shift 0.0; H step 1/screen_res.x, V step 1/bloom_res.y.
// tilt-shift: radius 4, sigma 2.7, tilt_shift 0.5, steps 1/screen_res.
fn bloom_h(screen: (u32, u32)) -> Program {
    blur_program(2, 4.0, Dir::H, 1.0 / screen.0 as f64, 0.0)
}
fn bloom_v() -> Program {
    blur_program(2, 4.0, Dir::V, 1.0 / BLOOM.1 as f64, 0.0)
}
fn tilt_h(screen: (u32, u32)) -> Program {
    blur_program(4, 2.7, Dir::H, 1.0 / screen.0 as f64, 0.5)
}
fn tilt_v(screen: (u32, u32)) -> Program {
    blur_program(4, 2.7, Dir::V, 1.0 / screen.1 as f64, 0.5)
}

/// One of terrain's five mip-sampled draws.
struct Chain {
    name: &'static str,
    program: Program,
    sampler: &'static str,
    draw: DrawState,
    /// The highest level terrain-mip-usage.md's table says the draw reads
    /// ("levels reachable").
    note_highest: u32,
    /// The rho the note's "lambda reachable" column gives at its upper end
    /// (the ideal rho, the larger screen axis' length).
    note_rho: f64,
}

fn terrain_chains(screen: (u32, u32)) -> Vec<Chain> {
    let (w, h) = (screen.0 as f64, screen.1 as f64);
    // lambda of chain [1] for the canvas: log2(max(W, H) / 256).
    let l1 = (w.max(h) / 256.0).log2();
    vec![
        Chain {
            name: "[1] terrain target, bloom H",
            program: bloom_h(screen),
            sampler: "Texture0",
            draw: draw(BLOOM, screen),
            note_highest: l1.floor() as u32 + 1,
            note_rho: w.max(h) / 256.0,
        },
        Chain {
            name: "[2] bloom H, bloom V",
            program: bloom_v(),
            sampler: "Texture0",
            draw: draw(BLOOM, BLOOM),
            note_highest: 1,
            // v tap = y (1 + k / 256), k <= 2.
            note_rho: 1.0 + 2.0 / 256.0,
        },
        Chain {
            name: "[3] bloom V, overlay",
            program: overlay_program(),
            sampler: "tDiffuse",
            draw: draw(screen, BLOOM),
            note_highest: 0,
            note_rho: (256.0 / w).max(256.0 / h),
        },
        Chain {
            name: "[4] terrain target, tilt-shift H",
            program: tilt_h(screen),
            sampler: "Texture0",
            draw: draw(screen, screen),
            note_highest: 1,
            // The tap offset adds 2k/H texel a pixel to du/dy, k = 4.
            note_rho: (1.0f64).hypot(8.0 / h),
        },
        Chain {
            name: "[5] tilt-shift H, tilt-shift V",
            program: tilt_v(screen),
            sampler: "Texture0",
            draw: draw(screen, screen),
            note_highest: 1,
            // v tap = y + 2k (y - 1/2) / H, k <= 4.
            note_rho: 1.0 + 8.0 / h,
        },
    ]
}

// ---- terrain's five chains ----

#[test]
fn terrain_five_chains_have_a_bound_not_below_the_levels_read() {
    let chains = terrain_chains(SCREEN);
    let mut bounds = Vec::new();
    for c in &chains {
        let (level, rho) = highest(bound_highest_level(&c.program, c.sampler, &c.draw, &es2()));
        println!("{}: highest level {level}, rho bound {rho:.5} (lambda {:.5})", c.name, rho.log2());
        assert!(level >= c.note_highest, "{}: bound {level} below level {} the note reads", c.name, c.note_highest);
        // The bound on rho is not below the note's.
        assert!(rho >= c.note_rho - 1e-9, "{}: rho {rho} below the note's {}", c.name, c.note_rho);
        bounds.push(level);
    }
    // The bounds are the note's levels exactly: 5 levels above 0 in all,
    // where the chains have 9 + 8 + 8 + 9 + 9.
    assert_eq!(bounds, vec![2, 1, 0, 1, 1]);
}

#[test]
fn terrain_rho_bounds_are_the_worked_values() {
    let chains = terrain_chains(SCREEN);
    let rho: Vec<f64> =
        chains.iter().map(|c| highest(bound_highest_level(&c.program, c.sampler, &c.draw, &es2())).1).collect();
    // [1]: 800 texels over 256 pixels in x (lambda 1.64); the y axis has
    // 600/256 plus the taps' 2/256.
    assert!((rho[0] - 800.0 / 256.0).abs() < 1e-9, "{}", rho[0]);
    // [2]: dv/dy = 1 + 2/256 (lambda 0.0113).
    assert!((rho[1] - (1.0 + 2.0 / 256.0)).abs() < 1e-9, "{}", rho[1]);
    // [3]: max(256/800, 256/600) (lambda -1.23).
    assert!((rho[2] - 256.0 / 600.0).abs() < 1e-9, "{}", rho[2]);
    // [4]: the y axis, |du/dy| + |dv/dy| = 8/600 + 1. The note's 0.00013 is
    // the length sqrt(1 + (8/600)^2); the axis sum is the bound.
    assert!((rho[3] - (1.0 + 8.0 / 600.0)).abs() < 1e-9, "{}", rho[3]);
    // [5]: dv/dy = 1 + 8/600 (lambda 0.0191).
    assert!((rho[4] - (1.0 + 8.0 / 600.0)).abs() < 1e-9, "{}", rho[4]);
}

#[test]
fn terrain_at_the_other_canvas_sizes_of_the_note() {
    // terrain-mip-usage.md, "At other sizes only the first row moves":
    // bloom H reads lambda = log2(W / 256).
    for screen in [(1024, 600), (1024, 768), (1280, 720), (1280, 800), (1920, 720)] {
        let chains = terrain_chains(screen);
        let mut bounds = Vec::new();
        for c in &chains {
            let (level, _) = highest(bound_highest_level(&c.program, c.sampler, &c.draw, &es2()));
            assert!(level >= c.note_highest, "{screen:?} {}: {level} < {}", c.name, c.note_highest);
            bounds.push(level);
        }
        assert_eq!(bounds, vec![3, 1, 0, 1, 1], "{screen:?}");
    }
}

#[test]
fn terrain_under_the_specifications_upper_rho() {
    // With rho = m_u + m_v a 1:1 pass may read lambda 1: one level more on
    // every chain but the magnified one, where 256/800 + 256/600 < 1.
    let state = LodState { rho_model: RhoModel::SpecUpper, ..es2() };
    let bounds: Vec<u32> = terrain_chains(SCREEN)
        .iter()
        .map(|c| highest(bound_highest_level(&c.program, c.sampler, &c.draw, &state)).0)
        .collect();
    assert_eq!(bounds, vec![3, 2, 0, 2, 2]);
}

#[test]
fn terrain_brute_force_over_the_draws_pixels() {
    // The same five draws, the LOD evaluated at a grid of their pixels.
    for c in terrain_chains(SCREEN) {
        let state = es2();
        let (level, _) = highest(bound_highest_level(&c.program, c.sampler, &c.draw, &state));
        let brute = brute_force(&c.program, c.sampler, &c.draw, &state, 7).expect("pixels");
        assert!(brute.level <= level, "{}: a pixel reads level {} above the bound {level}", c.name, brute.level);
        // And the bound is tight here: the brute-force level is the note's.
        assert_eq!(brute.level, c.note_highest, "{}", c.name);
    }
}

// ---- the level rule ----

#[test]
fn filters_without_mipmaps_read_level_zero() {
    for f in [MinFilter::Nearest, MinFilter::Linear] {
        // Even a minified draw, and even with constructs that are Unknown
        // under a mipmap filter.
        let b = bound_highest_level(&bloom_h(SCREEN), "Texture0", &draw(BLOOM, SCREEN), &LodState::es2(f));
        assert_eq!(b, LodBound::Highest { level: 0, rho_bound: 0.0 });
        let fetch = Expr::Texture2D {
            sampler: "tDiffuse".into(),
            coord: Box::new(vary("vUv")),
            bias: Some(Box::new(k(&[4.0]))),
            lod: None,
        };
        let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(fetch) };
        assert_eq!(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &LodState::es2(f)).level(), Some(0));
    }
}

#[test]
fn trilinear_covers_both_blended_levels() {
    // The overlay program, a 256x256 texture into an NxN viewport: rho is
    // 256 / N exactly.
    let level = |n: u32, f: MinFilter| {
        highest(bound_highest_level(&overlay_program(), "tDiffuse", &draw((n, n), BLOOM), &LodState::es2(f))).0
    };
    // lambda 1.41 (rho 2.67): levels 1 and 2.
    assert_eq!(level(96, TRILINEAR), 2);
    assert_eq!(level(96, MinFilter::NearestMipmapLinear), 2);
    // lambda 1.41 to the nearest level: 1.
    assert_eq!(level(96, MinFilter::LinearMipmapNearest), 1);
    assert_eq!(level(96, MinFilter::NearestMipmapNearest), 1);
    // lambda 1.68 (rho 3.2): nearest is 2, trilinear still 1 and 2.
    assert_eq!(level(80, MinFilter::LinearMipmapNearest), 2);
    assert_eq!(level(80, TRILINEAR), 2);
    // lambda exactly 2 (rho 4): levels 2 and, by the margin, 3.
    assert_eq!(level(64, TRILINEAR), 3);
    assert_eq!(level(64, MinFilter::NearestMipmapNearest), 2);
}

#[test]
fn the_margin_rounds_up_near_a_level() {
    // 1:1 (lambda 0): the margin makes it level 1, not 0.
    assert_eq!(level_for_rho(1.0, &es2(), 8), 1);
    // Just magnified, inside the margin: still level 1.
    assert_eq!(level_for_rho(2f64.powf(-LOD_MARGIN / 2.0), &es2(), 8), 1);
    // Magnified by more than the margin: level 0.
    assert_eq!(level_for_rho(2f64.powf(-LOD_MARGIN * 1.01), &es2(), 8), 0);
    assert_eq!(level_for_rho(0.0, &es2(), 8), 0);
    // Just under lambda 1, inside the margin: levels 1 and 2.
    assert_eq!(level_for_rho(2f64.powf(1.0 - LOD_MARGIN / 2.0), &es2(), 8), 2);
    assert_eq!(level_for_rho(2f64.powf(1.0 - LOD_MARGIN * 1.01), &es2(), 8), 1);
    // The nearest filters switch at lambda k + 0.5.
    let near = LodState::es2(MinFilter::LinearMipmapNearest);
    assert_eq!(level_for_rho(2f64.powf(0.5 - LOD_MARGIN / 2.0), &near, 8), 1);
    assert_eq!(level_for_rho(2f64.powf(0.5 - LOD_MARGIN * 1.01), &near, 8), 0);
    // Never above the chain's last level.
    assert_eq!(level_for_rho(1e9, &es2(), 8), 8);
    assert_eq!(level_for_rho(f64::INFINITY, &es2(), 8), 8);
    assert_eq!(level_for_rho(f64::NAN, &es2(), 8), 8);
}

#[test]
fn the_last_level_follows_the_larger_side_npot_included() {
    assert_eq!(last_level(800, 600), Some(9));
    assert_eq!(last_level(256, 256), Some(8));
    assert_eq!(last_level(1, 1), Some(0));
    assert_eq!(last_level(3, 1000), Some(9));
    assert_eq!(last_level(1023, 5), Some(9));
    assert_eq!(last_level(1024, 5), Some(10));
    assert_eq!(last_level(0, 5), None);
    // A 5x3 texture (levels 5x3, 2x1, 1x1) into a 1x1 viewport: rho 2.5 to
    // 5, lambda 2.3, but the chain ends at level 2.
    let (level, _) = highest(bound_highest_level(&overlay_program(), "tDiffuse", &draw((1, 1), (5, 3)), &es2()));
    assert_eq!(level, 2);
    // An NPOT texture at 1:1 and minified by 3: the base size is what
    // counts, 300/100 texels a pixel.
    let (level, rho) =
        highest(bound_highest_level(&overlay_program(), "tDiffuse", &draw((100, 100), (300, 200)), &es2()));
    assert!((rho - 3.0).abs() < 1e-9);
    assert_eq!(level, 2);
}

#[test]
fn min_lod_raises_the_bound() {
    // The magnified overlay with TEXTURE_MIN_LOD 2.5: levels 2 and 3.
    let state = LodState { min_lod: 2.5, ..es2() };
    assert_eq!(highest(bound_highest_level(&overlay_program(), "tDiffuse", &draw(SCREEN, BLOOM), &state)).0, 3);
    let state = LodState { min_lod: f64::NAN, ..es2() };
    assert!(matches!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &draw(SCREEN, BLOOM), &state)),
        LodUnknown::BadInput(_)
    ));
}

// ---- several taps, constant offsets, abs ----

#[test]
fn constant_tap_offsets_do_not_move_the_bound() {
    // Blur taps with a constant step (`tilt_shift` 1.0): every tap has the
    // gradient of vUv.
    let p = blur_program(4, 2.7, Dir::H, 1.0 / 800.0, 1.0);
    let (level, rho) = highest(bound_highest_level(&p, "Texture0", &draw(BLOOM, SCREEN), &es2()));
    assert!((rho - 800.0 / 256.0).abs() < 1e-9);
    assert_eq!(level, 2);
}

#[test]
fn the_widest_tap_sets_the_bound() {
    // Two taps of one sampler: vUv, and vUv with u scaled by 5.
    let wide = mul(vary("vUv"), k(&[5.0, 1.0]));
    let frag = FragmentStage { outputs: vec![add(tex("tDiffuse", vary("vUv")), tex("tDiffuse", wide))] };
    let p = Program { vertex: terrain_texture_vert(), fragment: frag };
    // 256 texels over 256 pixels: the plain tap is 1:1, the wide one 5:1
    // (lambda 2.32, levels 2 and 3).
    let (level, rho) = highest(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2()));
    assert!((rho - 5.0).abs() < 1e-9);
    assert_eq!(level, 3);
    // Another sampler's wide tap does not count.
    let wide = mul(vary("vUv"), k(&[5.0, 1.0]));
    let frag = FragmentStage { outputs: vec![add(tex("tDiffuse", vary("vUv")), tex("tOther", wide))] };
    let p = Program { vertex: terrain_texture_vert(), fragment: frag };
    assert_eq!(highest(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2())).0, 1);
    assert_eq!(highest(bound_highest_level(&p, "tOther", &draw(BLOOM, BLOOM), &es2())).0, 3);
}

#[test]
fn abs_counts_with_either_sign() {
    // u = vUv.x + 3 |0.5 - vUv.x| on a 256 texture at 1:1: du/dx is -2 or
    // 4 texels a pixel; the bound takes 1 + 3.
    let x = swz(vary("vUv"), &[0]);
    let u = add(x.clone(), mul(k(&[3.0]), abs(add(k(&[0.5]), mul(k(&[-1.0]), x)))));
    let coord = vec_of(vec![u, swz(vary("vUv"), &[1])]);
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    let (level, rho) = highest(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2()));
    assert!((rho - 4.0).abs() < 1e-9, "{rho}");
    assert_eq!(level, 3);
    // abs of abs, and abs of a vector.
    let coord = abs(add(abs(vary("vUv")), k(&[-0.25])));
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    let (_, rho) = highest(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2()));
    assert!((rho - 1.0).abs() < 1e-9, "{rho}");
    // abs of a constant is a constant factor.
    let coord = mul(vary("vUv"), abs(k(&[-2.0])));
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    let (_, rho) = highest(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2()));
    assert!((rho - 2.0).abs() < 1e-9, "{rho}");
    // A product of two abs terms is not followed.
    let coord = mul(abs(vary("vUv")), abs(vary("vUv")));
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(BLOOM, BLOOM), &es2())), LodUnknown::CoordNotAffine);
}

// ---- the constructs that answer Unknown ----

#[test]
fn bias_is_unknown() {
    let fetch = Expr::Texture2D {
        sampler: "tDiffuse".into(),
        coord: Box::new(vary("vUv")),
        bias: Some(Box::new(k(&[1.0]))),
        lod: None,
    };
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(fetch) };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())), LodUnknown::Bias);
}

#[test]
fn explicit_lod_is_unknown() {
    let fetch = Expr::Texture2D {
        sampler: "tDiffuse".into(),
        coord: Box::new(vary("vUv")),
        bias: None,
        lod: Some(Box::new(k(&[3.0]))),
    };
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(fetch) };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())), LodUnknown::Lod);
}

#[test]
fn vertex_stage_fetch_is_unknown() {
    // texture2DLod in the vertex stage, as terrain.vert:40 reads
    // tDisplacement; and a vertex-stage fetch alone.
    let vfetch = Expr::Texture2D {
        sampler: "tDiffuse".into(),
        coord: Box::new(swz(attr("position", 3), &[0, 1])),
        bias: None,
        lod: Some(Box::new(k(&[0.0]))),
    };
    let mut p = overlay_program();
    p.vertex.varyings.push(("vExtra".into(), vfetch.clone()));
    assert_eq!(
        unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())),
        LodUnknown::VertexStageFetch
    );
    let p = Program {
        vertex: VertexStage { varyings: vec![("vC".into(), vfetch)], position: terrain_texture_vert().position },
        fragment: FragmentStage { outputs: vec![vary("vC")] },
    };
    assert_eq!(
        unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())),
        LodUnknown::VertexStageFetch
    );
}

#[test]
fn dependent_coordinate_is_unknown() {
    let coord = swz(tex("tOffset", vary("vUv")), &[0, 1]);
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())), LodUnknown::DependentRead);
    // An affine coordinate plus a fetched offset (refract's shape).
    let coord = add(vary("vUv"), mul(k(&[0.001]), swz(tex("tOffset", vary("vUv")), &[0, 1])));
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", coord)) };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())), LodUnknown::DependentRead);
    // The inner fetch itself has an affine coordinate and a bound.
    assert_eq!(highest(bound_highest_level(&p, "tOffset", &draw(SCREEN, BLOOM), &es2())).0, 0);
}

#[test]
fn non_uniform_control_flow_is_unknown() {
    // `if (vUv.x > 0.5) c = texture2D(tDiffuse, vUv);`: the converter
    // encodes the branch as an Other node around the fetch.
    let branch = other("if", vec![swz(vary("vUv"), &[0]), tex("tDiffuse", vary("vUv"))]);
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(branch) };
    assert_eq!(
        unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())),
        LodUnknown::UnderOther("if".into())
    );
    // A loop, a call, and a fetch two levels down; the innermost label is
    // reported.
    for label in ["for", "call f", "discard-before"] {
        let e = other("outer", vec![add(k(&[0.0]), other(label, vec![tex("tDiffuse", vary("vUv"))]))]);
        let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(e) };
        assert_eq!(
            unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())),
            LodUnknown::UnderOther(label.into())
        );
    }
    // One tap under a branch spoils a sampler whose other tap is plain.
    let e = add(tex("tDiffuse", vary("vUv")), other("if", vec![tex("tDiffuse", vary("vUv"))]));
    let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(e) };
    assert!(matches!(
        unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())),
        LodUnknown::UnderOther(_)
    ));
}

#[test]
fn non_affine_coordinate_is_unknown() {
    let d = draw(SCREEN, BLOOM);
    let p = Program {
        vertex: terrain_texture_vert(),
        fragment: overlay_frag_with(tex("tDiffuse", mul(vary("vUv"), vary("vUv")))),
    };
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::CoordNotAffine);
    // A function that is not abs, an "abs" of two arguments, and a
    // non-affine varying.
    for e in [other("fract", vec![vary("vUv")]), other("abs", vec![vary("vUv"), vary("vUv")])] {
        let p = Program { vertex: terrain_texture_vert(), fragment: overlay_frag_with(tex("tDiffuse", e)) };
        assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::CoordNotAffine);
    }
    let mut p = overlay_program();
    let pos = attr("position", 3);
    p.vertex.varyings[0].1 = mul(swz(pos.clone(), &[0, 1]), swz(pos, &[0, 1]));
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::CoordNotAffine);
}

#[test]
fn anisotropy_is_unknown() {
    let state = LodState { max_anisotropy: 2.0, ..es2() };
    assert_eq!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &draw(SCREEN, BLOOM), &state)),
        LodUnknown::Anisotropy
    );
    // 1.0 is "off".
    let state = LodState { max_anisotropy: 1.0, ..es2() };
    assert_eq!(bound_highest_level(&overlay_program(), "tDiffuse", &draw(SCREEN, BLOOM), &state).level(), Some(0));
}

#[test]
fn base_level_lines_and_points_are_unknown() {
    let d = draw(SCREEN, BLOOM);
    let state = LodState { base_level: 1, ..es2() };
    assert_eq!(unknown(bound_highest_level(&overlay_program(), "tDiffuse", &d, &state)), LodUnknown::BaseLevel);
    let state = LodState { triangles: false, ..es2() };
    assert_eq!(unknown(bound_highest_level(&overlay_program(), "tDiffuse", &d, &state)), LodUnknown::NotTriangles);
}

#[test]
fn perspective_and_displaced_positions_are_unknown() {
    // gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0)
    // (data/shaders/terrain.vert:27,43): the terrain draw itself, which
    // reads the once-built textures.
    let mut p = overlay_program();
    p.vertex.position =
        matvec(uni("projectionMatrix"), matvec(uni("modelViewMatrix"), vec_of(vec![attr("position", 3), k(&[1.0])])));
    let mut d = draw(SCREEN, BLOOM);
    d.attributes.insert("normal".into(), AttribSource::Range { min: vec![-1.0, -1.0, -1.0], max: vec![1.0, 1.0, 1.0] });
    d.attributes.insert("uv".into(), AttribSource::Range { min: vec![0.0, 0.0], max: vec![1.0, 1.0] });
    d.attributes
        .insert("position".into(), AttribSource::Range { min: vec![-1.0, -1.0, -1.0], max: vec![1.0, 1.0, 1.0] });
    #[rustfmt::skip]
    let ident = vec![1.0, 0.0, 0.0, 0.0,  0.0, 1.0, 0.0, 0.0,  0.0, 0.0, 1.0, 0.0,  0.0, 0.0, -5.0, 1.0];
    #[rustfmt::skip]
    let persp = vec![1.0, 0.0, 0.0, 0.0,  0.0, 1.0, 0.0, 0.0,  0.0, 0.0, -1.2, -1.0,  0.0, 0.0, -2.2, 0.0];
    d.uniforms.insert("modelViewMatrix".into(), UniformValue::Mat { n: 4, data: ident.clone() });
    d.uniforms.insert("projectionMatrix".into(), UniformValue::Mat { n: 4, data: persp });
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::WNotConstant);
    // terrain.vert:42-43 adds a displacement read from a texture.
    let mut p2 = p.clone();
    p2.vertex.position = matvec(
        uni("projectionMatrix"),
        add(
            vec_of(vec![mul(attr("normal", 3), swz(tex("tDisplacement", attr("uv", 2)), &[0])), k(&[0.0])]),
            matvec(uni("modelViewMatrix"), vec_of(vec![attr("position", 3), k(&[1.0])])),
        ),
    );
    assert_eq!(unknown(bound_highest_level(&p2, "tDiffuse", &d, &es2())), LodUnknown::PositionNotAffine);
    // A position through abs is not affine either.
    let mut p3 = overlay_program();
    p3.vertex.position = vec_of(vec![abs(attr("position", 3)), k(&[1.0])]);
    assert_eq!(unknown(bound_highest_level(&p3, "tDiffuse", &d, &es2())), LodUnknown::PositionNotAffine);
    // An orthographic projection through the same matrices is affine.
    let mut ortho = ident;
    ortho[14] = 0.0;
    d.uniforms.insert("modelViewMatrix".into(), UniformValue::Mat { n: 4, data: ortho.clone() });
    d.uniforms.insert("projectionMatrix".into(), UniformValue::Mat { n: 4, data: ortho });
    assert_eq!(bound_highest_level(&p, "tDiffuse", &d, &es2()).level(), Some(0));
}

#[test]
fn coordinate_from_an_unseen_attribute_direction_is_unknown() {
    // vUv reads position.z, which the window position does not see; also
    // inside an abs.
    let pos = attr("position", 3);
    let mut d = draw(SCREEN, BLOOM);
    d.attributes
        .insert("position".into(), AttribSource::Range { min: vec![-1.0, -1.0, -1.0], max: vec![1.0, 1.0, 1.0] });
    let mut p = overlay_program();
    p.vertex.varyings[0].1 = vec_of(vec![swz(pos.clone(), &[0]), swz(pos.clone(), &[2])]);
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::DependsOnPrimitive);
    let mut p = overlay_program();
    p.vertex.varyings.push(("vZ".into(), swz(pos, &[2])));
    p.fragment = overlay_frag_with(tex("tDiffuse", add(vary("vUv"), abs(vary("vZ")))));
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &d, &es2())), LodUnknown::DependsOnPrimitive);
    // With terrain's quad z is 0 at every vertex: a constant.
    assert_eq!(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2()).level(), Some(0));
}

/// `varying vec2 v; v = abs(p); gl_Position = vec4(p, 0.0, 1.0);` with
/// `texture2D(s, v + offset)`.
fn vertex_abs_program(offset: [f64; 2]) -> Program {
    let p = attr("p", 2);
    Program {
        vertex: VertexStage { varyings: vec![("v".into(), abs(p.clone()))], position: vec_of(vec![p, k(&[0.0, 1.0])]) },
        fragment: FragmentStage { outputs: vec![tex("s", add(vary("v"), k(&offset)))] },
    }
}

fn draw_of(attribute: &str, source: AttribSource, viewport: (u32, u32), texture: (u32, u32)) -> DrawState {
    let mut d = draw(viewport, texture);
    d.attributes.clear();
    d.attributes.insert(attribute.to_string(), source);
    d
}

#[test]
fn abs_in_the_vertex_stage_is_unknown() {
    // abs is taken at the vertices and the results are interpolated. The
    // triangle straddles the kink of abs(p.x): u is 1 at both base vertices
    // and 0 at the apex, 0.02 (2.56 pixels) above the base, so u changes by
    // 100 texels a pixel along y, where p.x does not change at all. The
    // fragment-stage rule (the gradient of abs(f) is at most f's) would
    // answer rho 2 here.
    let thin = vec![vec![-1.0, 0.0], vec![1.0, 0.0], vec![0.0, 0.02]];
    let p = vertex_abs_program([0.0, 0.0]);
    let d = draw_of("p", AttribSource::Vertices(thin.clone()), BLOOM, BLOOM);
    assert_eq!(unknown(bound_highest_level(&p, "s", &d, &es2())), LodUnknown::CoordNotAffine);
    // What the draw reads: far above the level that rule would give.
    let brute = brute_force(&p, "s", &d, &es2(), 1).expect("the triangle covers pixels");
    assert!(brute.lambda > 6.0 && brute.level > 2, "lambda {} level {}", brute.lambda, brute.level);

    // The same for every way the varying can reach a coordinate, for a
    // range instead of vertices, for each filter that uses the levels and
    // for both rho models.
    let range = AttribSource::Range { min: vec![-1.0, 0.0], max: vec![1.0, 0.02] };
    for source in [AttribSource::Vertices(thin.clone()), range] {
        let d = draw_of("p", source, BLOOM, BLOOM);
        for filter in [
            MinFilter::NearestMipmapNearest,
            MinFilter::LinearMipmapNearest,
            MinFilter::NearestMipmapLinear,
            MinFilter::LinearMipmapLinear,
        ] {
            for rho_model in [RhoModel::AxisLength, RhoModel::SpecUpper] {
                let state = LodState { rho_model, ..LodState::es2(filter) };
                for program in [
                    vertex_abs_program([0.0, 0.0]),
                    vertex_abs_program([0.25, -0.5]),
                    // One component only, scaled, under a fragment-stage abs.
                    {
                        let mut q = vertex_abs_program([0.0, 0.0]);
                        q.fragment.outputs[0] =
                            tex("s", abs(mul(k(&[0.5]), vec_of(vec![swz(vary("v"), &[1]), swz(vary("v"), &[0])]))));
                        q
                    },
                    // abs of an affine function of the attribute, nested
                    // in a sum, in the vertex stage.
                    {
                        let mut q = vertex_abs_program([0.0, 0.0]);
                        let p = attr("p", 2);
                        q.vertex.varyings[0].1 = add(p.clone(), mul(k(&[0.5]), abs(add(p, k(&[-0.25])))));
                        q
                    },
                ] {
                    assert_eq!(
                        unknown(bound_highest_level(&program, "s", &d, &state)),
                        LodUnknown::CoordNotAffine,
                        "{filter:?} {rho_model:?} {program:?}"
                    );
                }
            }
        }
    }

    // A filter that is not a mipmap filter still reads the base level.
    assert_eq!(bound_highest_level(&p, "s", &d, &LodState::es2(MinFilter::Linear)).level(), Some(0));

    // A vertex-stage abs varying that no coordinate of the sampler reads
    // does not matter.
    let mut q = overlay_program();
    q.vertex.varyings.push(("vFold".into(), abs(attr("position", 3))));
    assert_eq!(bound_highest_level(&q, "tDiffuse", &draw(SCREEN, BLOOM), &es2()).level(), Some(0));

    // abs of an exact constant in the vertex stage is that constant: a
    // uniform, and an attribute component that is the same at every vertex
    // (terrain's quad has z = 0).
    let mut q = overlay_program();
    q.vertex.varyings[0].1 = mul(q.vertex.varyings[0].1.clone(), abs(k(&[-2.0])));
    assert_eq!(highest(bound_highest_level(&q, "tDiffuse", &draw(BLOOM, BLOOM), &es2())), (2, 2.0));
    let mut q = overlay_program();
    q.vertex.varyings[0].1 = add(q.vertex.varyings[0].1.clone(), abs(swz(attr("position", 3), &[2])));
    assert_eq!(highest(bound_highest_level(&q, "tDiffuse", &draw(BLOOM, BLOOM), &es2())).1, 1.0);

    // The same abs moved to the fragment stage is followed: there it is
    // applied per pixel to a value that is affine in the window position.
    let p2 = attr("p", 2);
    let frag = Program {
        vertex: VertexStage { varyings: vec![("v".into(), p2.clone())], position: vec_of(vec![p2, k(&[0.0, 1.0])]) },
        fragment: FragmentStage { outputs: vec![tex("s", abs(vary("v")))] },
    };
    let (level, rho) = highest(bound_highest_level(&frag, "s", &d, &es2()));
    let brute = brute_force(&frag, "s", &d, &es2(), 1).expect("the triangle covers pixels");
    assert!(
        brute.level <= level && brute.lambda <= rho.log2() + 1e-6,
        "level {} lambda {} above {level} ({rho})",
        brute.level,
        brute.lambda
    );
}

#[test]
fn missing_and_degenerate_inputs_are_unknown() {
    let mut d = draw(SCREEN, BLOOM);
    d.uniforms.remove("uvScale");
    assert!(matches!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &d, &es2())),
        LodUnknown::BadInput(_)
    ));
    let mut d = draw(SCREEN, BLOOM);
    d.attributes.clear();
    assert!(matches!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &d, &es2())),
        LodUnknown::BadInput(_)
    ));
    assert!(matches!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &draw(SCREEN, (0, 4)), &es2())),
        LodUnknown::BadInput(_)
    ));
    assert_eq!(
        unknown(bound_highest_level(&overlay_program(), "tDiffuse", &draw((0, 600), BLOOM), &es2())),
        LodUnknown::Degenerate
    );
    // A position that spans one dimension only.
    let mut p = overlay_program();
    let x = swz(attr("position", 3), &[0]);
    p.vertex.position = vec_of(vec![x.clone(), x, k(&[0.0, 1.0])]);
    assert_eq!(unknown(bound_highest_level(&p, "tDiffuse", &draw(SCREEN, BLOOM), &es2())), LodUnknown::Degenerate);
    // A sampler the program does not fetch.
    assert_eq!(
        unknown(bound_highest_level(&overlay_program(), "tOther", &draw(SCREEN, BLOOM), &es2())),
        LodUnknown::NoFetch
    );
}

// ---- brute force ----

/// Evaluates an expression to numbers. `attrs` is one vertex's attributes
/// (vertex stage) and `varyings` one fragment's (fragment stage).
fn eval(e: &Expr, attrs: &HashMap<String, Vec<f64>>, varyings: &HashMap<String, Vec<f64>>, d: &DrawState) -> Vec<f64> {
    let zip = |a: Vec<f64>, b: Vec<f64>, f: fn(f64, f64) -> f64| -> Vec<f64> {
        let n = a.len().max(b.len());
        (0..n).map(|i| f(a[if a.len() == 1 { 0 } else { i }], b[if b.len() == 1 { 0 } else { i }])).collect()
    };
    match e {
        Expr::Attribute(name, width) => {
            let v = &attrs[name];
            let defaults = [0.0, 0.0, 0.0, 1.0];
            (0..*width).map(|i| v.get(i).copied().unwrap_or(defaults[i])).collect()
        }
        Expr::Varying(name) => varyings[name].clone(),
        Expr::Uniform(name) => match &d.uniforms[name] {
            UniformValue::Vec(v) => v.clone(),
            UniformValue::Mat { .. } => panic!("matrix uniform read as a vector"),
        },
        Expr::Const(v) => v.clone(),
        Expr::Add(a, b) => zip(eval(a, attrs, varyings, d), eval(b, attrs, varyings, d), |x, y| x + y),
        Expr::Mul(a, b) => zip(eval(a, attrs, varyings, d), eval(b, attrs, varyings, d), |x, y| x * y),
        Expr::MatVec(m, v) => {
            let Expr::Uniform(name) = m.as_ref() else { panic!("matrix") };
            let UniformValue::Mat { n, data } = &d.uniforms[name] else { panic!("matrix") };
            let v = eval(v, attrs, varyings, d);
            (0..*n).map(|row| (0..*n).map(|col| data[col * n + row] * v[col]).sum()).collect()
        }
        Expr::Swizzle(a, idx) => {
            let a = eval(a, attrs, varyings, d);
            idx.iter().map(|&i| a[i]).collect()
        }
        Expr::Construct(parts) => parts.iter().flat_map(|p| eval(p, attrs, varyings, d)).collect(),
        Expr::Other(label, args) if label == "abs" && args.len() == 1 => {
            eval(&args[0], attrs, varyings, d).iter().map(|x| x.abs()).collect()
        }
        Expr::Texture2D { .. } | Expr::Other(..) => panic!("the brute force does not evaluate {e:?}"),
    }
}

/// The coordinates of every fetch of `sampler` in the fragment stage.
fn fetch_coords<'e>(e: &'e Expr, sampler: &str, out: &mut Vec<&'e Expr>) {
    match e {
        Expr::Attribute(..) | Expr::Varying(_) | Expr::Uniform(_) | Expr::Const(_) => {}
        Expr::Add(a, b) | Expr::Mul(a, b) | Expr::MatVec(a, b) => {
            fetch_coords(a, sampler, out);
            fetch_coords(b, sampler, out);
        }
        Expr::Swizzle(a, _) => fetch_coords(a, sampler, out),
        Expr::Construct(v) | Expr::Other(_, v) => v.iter().for_each(|a| fetch_coords(a, sampler, out)),
        Expr::Texture2D { sampler: s, coord, .. } => {
            if s == sampler {
                out.push(coord);
            }
        }
    }
}

struct Brute {
    /// The highest level any evaluated fragment reads.
    level: u32,
    /// The largest lambda of any evaluated fragment.
    lambda: f64,
}

/// The levels a fetch at `lambda` reads, by the specification's rule with
/// no margin: the highest of them.
fn spec_level(lambda: f64, state: &LodState, last: u32) -> u32 {
    let lambda = lambda.max(state.min_lod);
    if !state.min_filter_is_mipmapped() || lambda <= 0.0 {
        return 0;
    }
    let l = match state.min_filter {
        // Levels floor(lambda) and floor(lambda) + 1; at an integer the
        // second has weight 0.
        MinFilter::NearestMipmapLinear | MinFilter::LinearMipmapLinear => lambda.ceil(),
        // ES 2.0's ceil(lambda + 0.5) - 1 or ES 3.0's floor(lambda + 0.5).
        _ => ((lambda + 0.5).ceil() - 1.0).max((lambda + 0.5).floor()),
    };
    (l as u32).min(last)
}

trait Mipmapped {
    fn min_filter_is_mipmapped(&self) -> bool;
}
impl Mipmapped for LodState {
    fn min_filter_is_mipmapped(&self) -> bool {
        !matches!(self.min_filter, MinFilter::Nearest | MinFilter::Linear)
    }
}

/// Rasterises the draw's triangles (every three vertices of the attribute
/// arrays) and evaluates, at every `stride`-th covered pixel, each fetch's
/// coordinate at the four pixels of its 2x2 quad. The derivatives are the
/// quad's differences, as a GPU takes them, and rho is the model's exact
/// form (the axis lengths, or m_u + m_v), in every pairing of the quad's
/// two rows and two columns. Returns `None` when no pixel is covered.
fn brute_force(p: &Program, sampler: &str, d: &DrawState, state: &LodState, stride: usize) -> Option<Brute> {
    let mut coords = Vec::new();
    for e in &p.fragment.outputs {
        fetch_coords(e, sampler, &mut coords);
    }
    assert!(!coords.is_empty());
    let n = d
        .attributes
        .values()
        .map(|s| match s {
            AttribSource::Vertices(v) => v.len(),
            AttribSource::Range { .. } => panic!("the brute force needs vertices"),
        })
        .min()
        .unwrap();
    let (vw, vh) = (d.viewport.width as f64, d.viewport.height as f64);
    let (tw, th) = (d.texture.width as f64, d.texture.height as f64);
    let last = last_level(d.texture.width, d.texture.height).unwrap();
    let none = HashMap::new();
    let mut best: Option<Brute> = None;
    for t in 0..n / 3 {
        // The three vertices: window position and varyings.
        let mut win = Vec::new();
        let mut vars: Vec<HashMap<String, Vec<f64>>> = Vec::new();
        for i in 0..3 {
            let attrs: HashMap<String, Vec<f64>> = d
                .attributes
                .iter()
                .map(|(name, s)| {
                    let AttribSource::Vertices(v) = s else { unreachable!() };
                    (name.clone(), v[t * 3 + i].clone())
                })
                .collect();
            let pos = eval(&p.vertex.position, &attrs, &none, d);
            win.push(((pos[0] / pos[3] + 1.0) * vw / 2.0, (pos[1] / pos[3] + 1.0) * vh / 2.0));
            vars.push(p.vertex.varyings.iter().map(|(name, e)| (name.clone(), eval(e, &attrs, &none, d))).collect());
        }
        let area = (win[1].0 - win[0].0) * (win[2].1 - win[0].1) - (win[2].0 - win[0].0) * (win[1].1 - win[0].1);
        if area.abs() < 1e-9 {
            continue;
        }
        // Barycentric weights of a window point (they extrapolate outside
        // the triangle, as a helper pixel's varyings do).
        let bary = |x: f64, y: f64| {
            let b1 = ((x - win[0].0) * (win[2].1 - win[0].1) - (win[2].0 - win[0].0) * (y - win[0].1)) / area;
            let b2 = ((win[1].0 - win[0].0) * (y - win[0].1) - (x - win[0].0) * (win[1].1 - win[0].1)) / area;
            [1.0 - b1 - b2, b1, b2]
        };
        let varyings_at = |x: f64, y: f64| -> HashMap<String, Vec<f64>> {
            let b = bary(x, y);
            vars[0]
                .iter()
                .map(|(name, v0)| {
                    let (v1, v2) = (&vars[1][name], &vars[2][name]);
                    (name.clone(), (0..v0.len()).map(|c| b[0] * v0[c] + b[1] * v1[c] + b[2] * v2[c]).collect())
                })
                .collect()
        };
        let mut count = 0usize;
        for j in 0..d.viewport.height as usize {
            for i in 0..d.viewport.width as usize {
                let b = bary(i as f64 + 0.5, j as f64 + 0.5);
                if b.iter().any(|&w| w < 0.0) {
                    continue;
                }
                count += 1;
                if !(count - 1).is_multiple_of(stride) {
                    continue;
                }
                // The 2x2 quad the pixel is in.
                let (qx, qy) = ((i & !1) as f64 + 0.5, (j & !1) as f64 + 0.5);
                let at = [
                    varyings_at(qx, qy),
                    varyings_at(qx + 1.0, qy),
                    varyings_at(qx, qy + 1.0),
                    varyings_at(qx + 1.0, qy + 1.0),
                ];
                for coord in &coords {
                    let uv: Vec<Vec<f64>> = at.iter().map(|v| eval(coord, &none, v, d)).collect();
                    // d/dx along the two rows, d/dy along the two columns,
                    // in texels.
                    let dx = [(0, 1), (2, 3)].map(|(a, b)| ((uv[b][0] - uv[a][0]) * tw, (uv[b][1] - uv[a][1]) * th));
                    let dy = [(0, 2), (1, 3)].map(|(a, b)| ((uv[b][0] - uv[a][0]) * tw, (uv[b][1] - uv[a][1]) * th));
                    for (ux, vx) in dx {
                        for (uy, vy) in dy {
                            let rho = match state.rho_model {
                                RhoModel::AxisLength => ux.hypot(vx).max(uy.hypot(vy)),
                                RhoModel::SpecUpper => ux.abs().max(uy.abs()) + vx.abs().max(vy.abs()),
                            };
                            let lambda = rho.log2();
                            let level = spec_level(lambda, state, last);
                            let b = best.get_or_insert(Brute { level, lambda });
                            b.level = b.level.max(level);
                            b.lambda = b.lambda.max(lambda);
                        }
                    }
                }
            }
        }
    }
    best
}

/// xorshift64*, so the cases are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// A value in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// A random affine scalar of `p` (a vec2 expression): a * p.x + b * p.y + c.
fn random_affine(rng: &mut Rng, p: &Expr, scale: f64) -> Expr {
    let (a, b, c) = (rng.range(-scale, scale), rng.range(-scale, scale), rng.range(-1.0, 1.0));
    // Sometimes one axis only, as a screen-aligned pass has.
    let (a, b) = match rng.below(4) {
        0 => (a, 0.0),
        1 => (0.0, b),
        _ => (a, b),
    };
    add(add(mul(k(&[a]), swz(p.clone(), &[0])), mul(k(&[b]), swz(p.clone(), &[1]))), k(&[c]))
}

/// A random draw inside the class the proof follows: a few triangles with
/// random vertices, an affine position with a constant w, an affine varying
/// scaled by a uniform, and one to four taps of one sampler, each the
/// varying plus a constant offset and sometimes an `abs` term (as
/// terrain's tilt-shift step), a nested `abs`, or a per-tap scale.
fn random_case(rng: &mut Rng) -> (Program, DrawState, LodState) {
    let pos = attr("position", 3);
    let xy = swz(pos.clone(), &[0, 1]);
    // gl_Position: a well-conditioned affine map of position.xy.
    let (m, w) = loop {
        let m = [rng.range(-1.2, 1.2), rng.range(-1.2, 1.2), rng.range(-1.2, 1.2), rng.range(-1.2, 1.2)];
        if (m[0] * m[3] - m[1] * m[2]).abs() > 0.3 {
            break (m, rng.pick(&[1.0, 1.0, 0.5, 2.0, 3.0]));
        }
    };
    let (tx, ty) = (rng.range(-0.3, 0.3), rng.range(-0.3, 0.3));
    let px = add(add(mul(k(&[m[0]]), swz(xy.clone(), &[0])), mul(k(&[m[1]]), swz(xy.clone(), &[1]))), k(&[tx]));
    let py = add(add(mul(k(&[m[2]]), swz(xy.clone(), &[0])), mul(k(&[m[3]]), swz(xy.clone(), &[1]))), k(&[ty]));
    let position = vec_of(vec![mul(px, k(&[w])), mul(py, k(&[w])), swz(pos, &[2]), k(&[w])]);
    let uv_scale = rng.pick(&[0.25, 0.5, 1.0, 1.0, 2.0]);
    let v_uv = mul(uni("uvScale"), vec_of(vec![random_affine(rng, &xy, uv_scale), random_affine(rng, &xy, uv_scale)]));

    let mut result = k(&[0.0]);
    for _ in 0..1 + rng.below(4) {
        let base = vary("vUv");
        let mut coord = add(base.clone(), k(&[rng.range(-0.1, 0.1), rng.range(-0.1, 0.1)]));
        match rng.below(5) {
            0 => {}
            1 => {
                // terrain's tilt step: o * step * |t - vUv.y| on one axis.
                let term = mul(
                    k(&[rng.range(-0.5, 0.5)]),
                    abs(add(k(&[rng.range(0.0, 1.0)]), mul(k(&[-1.0]), swz(base.clone(), &[1])))),
                );
                let delta =
                    if rng.below(2) == 0 { vec_of(vec![term, k(&[0.0])]) } else { vec_of(vec![k(&[0.0]), term]) };
                coord = add(coord, delta);
            }
            2 => {
                // A nested abs of the whole coordinate.
                coord = abs(add(abs(coord), k(&[rng.range(-0.6, 0.0)])));
            }
            3 => coord = mul(coord, k(&[rng.range(-2.0, 2.0), rng.range(-2.0, 2.0)])),
            _ => {
                // abs on both axes, each with its own kink and factor.
                let kink = k(&[rng.range(0.0, 1.0), rng.range(0.0, 1.0)]);
                let term = mul(k(&[rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)]), abs(add(base, mul(k(&[-1.0]), kink))));
                coord = add(coord, swz(term, &[1, 0]));
            }
        }
        result = add(mul(tex("s", coord), k(&[0.25])), result);
    }
    let program = Program {
        vertex: VertexStage { varyings: vec![("vUv".into(), v_uv)], position },
        fragment: FragmentStage { outputs: vec![result] },
    };

    // Two to four triangles with random vertices and one z.
    let z = rng.range(-1.0, 1.0);
    let vertices: Vec<Vec<f64>> =
        (0..3 * (2 + rng.below(3))).map(|_| vec![rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), z]).collect();
    let mut attributes = BTreeMap::new();
    attributes.insert("position".to_string(), AttribSource::Vertices(vertices));
    let side = |rng: &mut Rng| {
        let bits = rng.below(9);
        1 + rng.below(1 << bits) as u32
    };
    let mut uniforms = BTreeMap::new();
    uniforms.insert("uvScale".to_string(), UniformValue::Vec(vec![rng.range(0.2, 3.0), rng.range(0.2, 3.0)]));
    let draw = DrawState {
        viewport: Viewport { width: 4 + rng.below(20) as u32, height: 4 + rng.below(20) as u32 },
        attributes,
        uniforms,
        // Power-of-two and not, square and not, 1 to 256 texels a side.
        texture: TextureSize { width: side(rng), height: side(rng) },
    };
    let state = LodState {
        min_filter: rng.pick(&[
            MinFilter::Nearest,
            MinFilter::Linear,
            MinFilter::NearestMipmapNearest,
            MinFilter::LinearMipmapNearest,
            MinFilter::NearestMipmapLinear,
            MinFilter::LinearMipmapLinear,
            MinFilter::LinearMipmapLinear,
            MinFilter::LinearMipmapLinear,
        ]),
        min_lod: rng.pick(&[-1000.0, -1000.0, -1000.0, 0.0, 0.75, 2.0]),
        rho_model: rng.pick(&[RhoModel::AxisLength, RhoModel::AxisLength, RhoModel::SpecUpper]),
        ..LodState::es2(MinFilter::Linear)
    };
    (program, draw, state)
}

#[test]
fn random_draws_never_read_above_the_bound() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    // How often the bound is the brute-force level itself, and how often it
    // is below the chain's last level: the comparison must not pass only
    // because the bound is always "every level".
    let (mut compared, mut tight, mut below_last) = (0u32, 0u32, 0u32);
    for case in 0..4000 {
        let (program, draw, state) = random_case(&mut rng);
        let (level, rho) = highest(bound_highest_level(&program, "s", &draw, &state));
        let Some(brute) = brute_force(&program, "s", &draw, &state, 1) else {
            continue;
        };
        assert!(
            brute.level <= level,
            "case {case}: a pixel reads level {} (lambda {}), above the bound {level} (rho bound {rho})\n\
             {program:?}\n{draw:?}\n{state:?}",
            brute.level,
            brute.lambda
        );
        if !matches!(state.min_filter, MinFilter::Nearest | MinFilter::Linear) {
            // The bound on rho holds for every pixel's lambda too (a
            // rounding allowance on the brute-force side).
            assert!(
                brute.lambda <= rho.log2() + 1e-6,
                "case {case}: lambda {} above log2 of the rho bound {rho}",
                brute.lambda
            );
        }
        compared += 1;
        tight += (brute.level == level) as u32;
        below_last += (level < last_level(draw.texture.width, draw.texture.height).unwrap()) as u32;
    }
    println!(
        "compared {compared} draws; bound equal to the brute force in {tight}, below the last level in {below_last}"
    );
    assert!(compared > 0 && tight > 0 && below_last > 0);
}
