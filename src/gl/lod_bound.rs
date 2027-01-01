// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A per-draw upper bound on the mipmap level one sampler of a program can
//! read.
//!
//! The question: over a whole draw, which is the highest level index that
//! any fetch of a sampler can read? `mag_proof.rs` answers the first step
//! (is the sampler magnified everywhere, so that it reads level 0 only);
//! this is the next one, candidate 1 of `docs/notes/terrain-mip-usage.md`
//! ("Candidate 1, the bound and the order of work"): with the bound a later
//! change can build only the levels of a `glGenerateMipmap` chain that a
//! draw can reach (`docs/notes/lazy-mip-chain.md`).
//!
//! Like `mag_proof.rs` the module depends on `alloc` only and is declared
//! in no `mod.rs` of the GL front end. It reads that module's input types
//! (`Expr`, `Program`, `DrawState`, ...) through `super::mag_proof`, so
//! whoever declares it declares `mag_proof` beside it (the test does so with
//! `#[path]`, and so does the PowerVR back end, whose option
//! `pvr-chain-levels` is the one caller: src/pvr/mod.rs, lazy_chain.rs).
//! Without `std` the two float functions the level needs are this file's
//! own ([`log2_upper`], [`floor`]); with it they are the library's, so a
//! host answer is what it was.
//!
//! # The answer
//!
//! [`bound_highest_level`] answers [`LodBound::Highest`] with a level index
//! `L` (0 is the base level): no fetch of the sampler in the draw reads a
//! level above `L`. With a `*_MIPMAP_LINEAR` filter `L` covers both levels
//! the filter blends. Anything the proof cannot show is
//! [`LodBound::Unknown`] with the reason, and the caller keeps every level.
//!
//! # What is proven, and how
//!
//! With a min filter that is not a mipmap filter every fetch reads the base
//! level, whatever the shader does: the answer is 0.
//!
//! With a mipmap filter the proof needs all of these, else it is Unknown:
//!
//! - the draw is made of triangles ([`LodState::triangles`]);
//! - the sampler is fetched in the fragment stage only, by `texture2D`
//!   with no bias and no explicit LOD, and no fetch of it sits under an
//!   `Expr::Other` node (where a converter puts branches, loops and calls:
//!   under non-uniform control flow a fetch's derivatives are undefined);
//! - no fetch's coordinate reads another fetch;
//! - `gl_Position` is an affine function of attributes with a constant,
//!   positive `w`, so interpolation is linear in window space;
//! - each coordinate is built from varyings (each an affine function of
//!   attributes, uniforms and constants), uniforms and constants by
//!   addition, multiplication by a constant, swizzles, constructors and,
//!   in the fragment stage only, `abs` (below);
//! - every gradient of the coordinate factors through the window position,
//!   so it does not depend on the primitive or the vertex data;
//! - anisotropy is off and the base level is 0.
//!
//! `abs` is the one non-affine function seen through, and in the fragment
//! stage only, because glmark2 terrain's blur taps use it there
//! (`TextureStepX * abs(TiltShift - TextureCoord.y)`): an `Expr::Other`
//! whose label is exactly `"abs"` with one argument is GLSL's
//! component-wise `abs`. A converter must use that label for nothing else.
//!
//! In the vertex stage `abs` of anything but an exact constant is Unknown
//! ([`LodUnknown::CoordNotAffine`] for a varying a coordinate reads,
//! [`LodUnknown::PositionNotAffine`] for `gl_Position`). There `abs` is
//! taken at the vertices only and the results are interpolated linearly,
//! so over a triangle that straddles the kink the varying's gradient is
//! not `+-grad f`: it is the plane through three folded values, which can
//! slope along a screen axis where `f` does not change at all, and a thin
//! triangle makes it as large as one likes. (`v = abs(p)`,
//! `gl_Position = vec4(p, 0, 1)`, vertices (-1, 0), (1, 0), (0, 0.02): `u`
//! is 1 on the whole base edge and 0 at the apex, 0.02 away.)
//!
//! In the fragment stage `abs` is applied per pixel to a value that is
//! affine in the window position. `abs` is 1-Lipschitz, so the gradient of
//! `abs(f)` lies between `-grad f` and `+grad f` wherever the kink is; the
//! proof keeps an exact affine part and a list of such "either sign" parts
//! and bounds each screen-axis derivative by the sum of their magnitudes.
//! The bound therefore holds over the whole draw and for each tap of a blur
//! by itself (the taps differ by a constant offset and by the factor on the
//! `abs` term); the answer is the largest over the sampler's fetches.
//!
//! A GPU takes its derivatives as differences over a 2x2 pixel quad, also
//! at helper pixels outside the primitive. For a coordinate of this class a
//! difference over one pixel is the mean of the derivative along that
//! pixel, so it lies in the same interval as the derivative: the bound on
//! the gradient is a bound on the quad differences too.
//!
//! # rho
//!
//! GL ES 2.0.25 3.7.7 and ES 3.0.6 3.8.11: with `u`, `v` the coordinate in
//! texels of the base level, the ideal scale factor is
//! `rho = max(|(du/dx, dv/dx)|, |(du/dy, dv/dy)|)` and an implementation
//! may use any `f` with `max(m_u, m_v) <= f <= m_u + m_v`, where
//! `m_u = max(|du/dx|, |du/dy|)` and `m_v` likewise.
//!
//! [`RhoModel::AxisLength`] bounds rho by the larger of the two screen
//! axes' `|du| + |dv|`. That is at least the ideal rho and at least any
//! per-axis length approximation `a * max(|du|, |dv|) + b * min(|du|,
//! |dv|)` with `a, b <= 1`, which is what hardware uses; it is what the
//! notes' figures assume. It is **not** the top of the interval the
//! specification allows: for an axis-aligned 1:1 quad `m_u + m_v` is 2
//! (lambda 1). [`RhoModel::SpecUpper`] bounds rho by `m_u + m_v` and holds
//! for every conforming implementation; it costs one level on a 1:1 pass.
//! The caller chooses by what its GPU is known to do.
//!
//! # From rho to the level
//!
//! `lambda = log2(rho_bound) + LOD_MARGIN`, raised to the sampler's
//! `TEXTURE_MIN_LOD` when that is higher (`TEXTURE_MAX_LOD` and
//! `TEXTURE_MAX_LEVEL` only lower the level and are left out). Then, with
//! `q = floor(log2(max(width, height)))` the last level of a full chain:
//!
//! - `*_MIPMAP_LINEAR`: the fetch is magnified and reads level 0 when
//!   `lambda <= 0`; otherwise it blends levels `floor(lambda)` and
//!   `floor(lambda) + 1`. The answer is `min(q, floor(lambda) + 1)`, and 0
//!   for `lambda <= 0`. (The switch-over point c of the specification is 0
//!   or 0.5; taking 0 is the conservative one.)
//! - `*_MIPMAP_NEAREST`: ES 2.0 reads level `ceil(lambda + 0.5) - 1`, ES 3.0
//!   also allows `floor(lambda + 0.5)`. The answer is the larger,
//!   `min(q, floor(lambda + 0.5))`, and 0 for `lambda <= 0`.
//!
//! # The margin
//!
//! [`LOD_MARGIN`] is 1/16 of a level, added to lambda before the level is
//! taken. What it is for: a GPU does not compute `log2(rho)` exactly. It
//! holds the LOD in fixed point and rounds it, and its derivatives carry
//! the rounding of the interpolated coordinates. A bound that lands just
//! under an integer (or just under 0) could be rounded past it by the
//! hardware and read one level more than the exact arithmetic says. The
//! budget: half of it (1/32) covers round-to-nearest of a LOD held with 4
//! fractional bits or more; the other half covers the relative error of
//! rho (1/32 of a level is a factor of 1.022, far above the float32
//! rounding of a coordinate difference at texture sizes up to 4096 with
//! coordinates near [0, 1]). A `log2` taken by a piecewise-linear
//! approximation under-estimates (`log2(1 + m) >= m` on [0, 1]) and needs
//! no margin. The same reasoning with 1/256 is `mag_proof::RHO_LIMIT`; the
//! margin here is wider because the answer is used to leave levels unbuilt
//! well above level 0, where nothing else catches a miss. Neither note
//! settles the LOD precision of the TPU or the TMU
//! (`terrain-mip-usage.md`, "What this study does not decide"): a GPU with
//! fewer than 4 fractional LOD bits needs a wider margin, and the first
//! board use of the bound has to check that.
//!
//! The margin makes the answer never lower: a 1:1 pass (lambda 0) answers
//! level 1, not 0.
//!
//! # Not covered (Unknown)
//!
//! Anisotropic filtering ([`LodState::max_anisotropy`] above 1) answers
//! Unknown: the extension leaves the LOD of an anisotropic fetch to the
//! implementation. A base level other than 0 answers Unknown. A
//! non-power-of-two size is covered: the LOD is computed from the base
//! level's size whatever it is, level `k` is `max(1, floor(size / 2^k))`,
//! and `q` above is the last level of that chain.

extern crate alloc;

use super::mag_proof::{AttribSource, DrawState, Expr, Program, UniformValue};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// The margin added to lambda, in levels (see the module comment, "The
/// margin").
pub const LOD_MARGIN: f64 = 1.0 / 16.0;

/// The min filter in force for the fetch (`TEXTURE_MIN_FILTER` of the
/// texture, or of the sampler object bound to the unit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinFilter {
    Nearest,
    Linear,
    NearestMipmapNearest,
    LinearMipmapNearest,
    NearestMipmapLinear,
    LinearMipmapLinear,
}

impl MinFilter {
    fn mipmapped(self) -> bool {
        !matches!(self, MinFilter::Nearest | MinFilter::Linear)
    }

    fn between_levels(self) -> bool {
        matches!(self, MinFilter::NearestMipmapLinear | MinFilter::LinearMipmapLinear)
    }
}

/// Which bound on rho the answer uses (see the module comment, "rho").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RhoModel {
    /// The larger screen axis' `|du| + |dv|`: holds for the ideal rho and
    /// for per-axis length approximations.
    AxisLength,
    /// `m_u + m_v`: holds for every implementation the specification
    /// allows.
    SpecUpper,
}

/// The sampling state the bound reads, beside `mag_proof`'s `DrawState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodState {
    pub min_filter: MinFilter,
    /// `TEXTURE_MAX_ANISOTROPY_EXT`; 1.0 when the extension is absent or
    /// unused.
    pub max_anisotropy: f64,
    /// `TEXTURE_BASE_LEVEL`; 0 in ES 2.0. `DrawState::texture` is the size
    /// of this level.
    pub base_level: u32,
    /// `TEXTURE_MIN_LOD`; -1000.0 by default, and in ES 2.0.
    pub min_lod: f64,
    pub rho_model: RhoModel,
    /// The draw's mode is `TRIANGLES`, `TRIANGLE_STRIP` or `TRIANGLE_FAN`.
    /// Lines and points interpolate otherwise and are not covered.
    pub triangles: bool,
}

impl LodState {
    /// ES 2.0's state for a texture with the given min filter, drawn with
    /// triangles: no anisotropy, base level 0, no LOD clamp.
    pub fn es2(min_filter: MinFilter) -> LodState {
        LodState {
            min_filter,
            max_anisotropy: 1.0,
            base_level: 0,
            min_lod: -1000.0,
            rho_model: RhoModel::AxisLength,
            triangles: true,
        }
    }
}

/// Why no bound could be given.
#[derive(Clone, Debug, PartialEq)]
pub enum LodUnknown {
    /// The program never fetches the sampler.
    NoFetch,
    /// A fetch in the vertex stage.
    VertexStageFetch,
    /// A fetch with a `bias` argument.
    Bias,
    /// A fetch with an explicit LOD.
    Lod,
    /// A fetch whose coordinate reads another fetch.
    DependentRead,
    /// A fetch under an `Expr::Other` node (its label): a branch, a loop, a
    /// call, or anything the converter could not express.
    UnderOther(String),
    /// A fetch whose coordinate is outside the class the proof follows (a
    /// product of two non-constant terms, an `Expr::Other` that is not
    /// `abs`, an `abs` of a non-constant in the vertex stage).
    CoordNotAffine,
    /// `gl_Position` is not affine in the attributes.
    PositionNotAffine,
    /// `gl_Position.w` is not a positive constant over the draw.
    WNotConstant,
    /// The coordinate's gradient depends on the primitive (it reads an
    /// attribute direction the window position does not see).
    DependsOnPrimitive,
    /// The window position does not span two dimensions, or a value is not
    /// finite.
    Degenerate,
    /// Anisotropic filtering is on.
    Anisotropy,
    /// The base level is not 0.
    BaseLevel,
    /// The draw is not made of triangles.
    NotTriangles,
    /// An input is missing or malformed (a uniform, an attribute, a
    /// varying, a mismatched width, a size of 0).
    BadInput(String),
}

/// The answer for one sampler of one draw.
#[derive(Clone, Debug, PartialEq)]
pub enum LodBound {
    /// No fetch of the sampler in the draw reads a level above `level`.
    Highest {
        level: u32,
        /// The bound on rho (texels a pixel) the level was taken from,
        /// before the margin; 0.0 when the filter is not a mipmap filter.
        rho_bound: f64,
    },
    Unknown(LodUnknown),
}

impl LodBound {
    /// The level, if there is a bound.
    pub fn level(&self) -> Option<u32> {
        match self {
            LodBound::Highest { level, .. } => Some(*level),
            LodBound::Unknown(_) => None,
        }
    }
}

/// The last level of a full chain below a `width` x `height` base level:
/// `floor(log2(max(width, height)))`. `None` for a size of 0.
pub fn last_level(width: u32, height: u32) -> Option<u32> {
    let m = width.max(height);
    if width == 0 || height == 0 {
        None
    } else {
        Some(31 - m.leading_zeros())
    }
}

/// The highest level index a fetch with the given rho bound can read, for a
/// mipmap filter, the margin included (see the module comment, "From rho to
/// the level"). `last` is the chain's last level.
pub fn level_for_rho(rho_bound: f64, state: &LodState, last: u32) -> u32 {
    // f64::max drops a NaN operand: look at both before it.
    if rho_bound.is_nan() || state.min_lod.is_nan() {
        return last;
    }
    let lambda = (log2(rho_bound) + LOD_MARGIN).max(state.min_lod);
    if lambda <= 0.0 {
        return 0;
    }
    let l = if state.min_filter.between_levels() { floor(lambda) + 1.0 } else { floor(lambda + 0.5) };
    if l >= last as f64 {
        last
    } else {
        l as u32
    }
}

/// `log2(x)` and `floor(x)`: the library's where there is one (a host
/// build), so the answers there are what they always were.
#[cfg(all(feature = "host-test", not(target_os = "none")))]
fn log2(x: f64) -> f64 {
    x.log2()
}

#[cfg(all(feature = "host-test", not(target_os = "none")))]
fn floor(x: f64) -> f64 {
    x.floor()
}

/// Without `std` there is no `f64::log2`: [`log2_upper`], which is never
/// below it, so the level is never lower than the exact one.
#[cfg(not(all(feature = "host-test", not(target_os = "none"))))]
fn log2(x: f64) -> f64 {
    log2_upper(x)
}

/// Without `std` there is no `f64::floor`. A lambda is within a few
/// thousand levels of 0 (or infinite, or not a number, which stay).
#[cfg(not(all(feature = "host-test", not(target_os = "none"))))]
fn floor(x: f64) -> f64 {
    if x.is_nan() || x.abs() >= 9.0e15 {
        return x;
    }
    let i = x as i64 as f64;
    if i > x {
        i - 1.0
    } else {
        i
    }
}

/// `log2(x)` with core arithmetic alone, never below the exact value and at
/// most 2^-38 above it: the exponent from the bits, then the mantissa in
/// [1, 2) squared 40 times for 40 bits of the fraction (each squaring
/// doubles the logarithm; its rounding, 2^-53 of the mantissa, weighs half
/// as much in every later bit, under 2^-51 together), then 2^-39 added over
/// the 2^-40 the truncation leaves out. 0 gives -inf, +inf itself, a
/// negative number or a NaN a NaN, as `f64::log2` does.
pub fn log2_upper(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return x;
    }
    /* a subnormal is scaled into the normal range first */
    let (x, bias) = if x < f64::MIN_POSITIVE { (x * 18_014_398_509_481_984.0, 54) } else { (x, 0) };
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i64 - 1023 - bias;
    let mut m = f64::from_bits((bits & ((1 << 52) - 1)) | (1023 << 52));
    let mut frac = 0u64;
    for _ in 0..40 {
        m *= m;
        frac <<= 1;
        if m >= 2.0 {
            m *= 0.5;
            frac |= 1;
        }
    }
    const ONE: f64 = (1u64 << 40) as f64;
    e as f64 + (frac as f64 + 2.0) / ONE
}

/// Bounds the highest mipmap level any fetch of `sampler` in `program` can
/// read over the whole draw described by `draw` and `state`.
pub fn bound_highest_level(program: &Program, sampler: &str, draw: &DrawState, state: &LodState) -> LodBound {
    match bound(program, sampler, draw, state) {
        Ok((level, rho_bound)) => LodBound::Highest { level, rho_bound },
        Err(why) => LodBound::Unknown(why),
    }
}

/// The input variable of the affine forms: one attribute component.
type Var = (String, usize);

/// An affine scalar: sum of coefficient * attribute component, plus a
/// constant.
#[derive(Clone, Debug, Default, PartialEq)]
struct Lin {
    coeffs: BTreeMap<Var, f64>,
    c: f64,
}

impl Lin {
    fn constant(c: f64) -> Lin {
        Lin { coeffs: BTreeMap::new(), c }
    }

    fn is_const(&self) -> bool {
        self.coeffs.values().all(|&k| k == 0.0)
    }

    fn add(&self, o: &Lin) -> Lin {
        let mut r = self.clone();
        for (v, k) in &o.coeffs {
            *r.coeffs.entry(v.clone()).or_insert(0.0) += k;
        }
        r.c += o.c;
        r
    }

    fn scale(&self, s: f64) -> Lin {
        Lin { coeffs: self.coeffs.iter().map(|(v, k)| (v.clone(), k * s)).collect(), c: self.c * s }
    }
}

/// A scalar whose gradient is known up to signs: the gradient of `base`
/// plus, for each entry of `either`, that entry's gradient times some
/// factor in [-1, 1] (which may differ from pixel to pixel). With `either`
/// empty the value is `base` exactly; otherwise `base.c` means nothing.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    base: Lin,
    either: Vec<Lin>,
}

impl Form {
    fn exact(base: Lin) -> Form {
        Form { base, either: Vec::new() }
    }

    /// An exactly known constant.
    fn as_const(&self) -> Option<f64> {
        if self.either.is_empty() && self.base.is_const() {
            Some(self.base.c)
        } else {
            None
        }
    }

    fn add(&self, o: &Form) -> Form {
        let mut either = self.either.clone();
        either.extend(o.either.iter().cloned());
        Form { base: self.base.add(&o.base), either }
    }

    fn scale(&self, s: f64) -> Form {
        Form {
            base: self.base.scale(s),
            either: self.either.iter().map(|l| l.scale(s)).filter(|l| !l.is_const()).collect(),
        }
    }

    fn mul(&self, o: &Form) -> Result<Form, LodUnknown> {
        if let Some(c) = o.as_const() {
            Ok(self.scale(c))
        } else if let Some(c) = self.as_const() {
            Ok(o.scale(c))
        } else {
            Err(LodUnknown::CoordNotAffine)
        }
    }

    /// `abs(self)` taken per pixel (the fragment stage): 1-Lipschitz, so
    /// its gradient is the argument's times a factor in [-1, 1]. Not valid
    /// for a vertex-stage `abs`, whose result is interpolated (`forms`).
    fn abs(&self) -> Form {
        if let Some(c) = self.as_const() {
            return Form::exact(Lin::constant(c.abs()));
        }
        let mut either = self.either.clone();
        if !self.base.is_const() {
            either.push(self.base.clone());
        }
        Form { base: Lin::constant(0.0), either }
    }
}

type Forms = Vec<Form>;

/// What a stage's names resolve to while building the forms.
enum Stage<'a> {
    /// Attributes resolve through the draw's sources.
    Vertex,
    /// Varyings resolve to their vertex-stage forms.
    Fragment(&'a BTreeMap<String, Result<Forms, LodUnknown>>),
}

fn bound(program: &Program, sampler: &str, draw: &DrawState, state: &LodState) -> Result<(u32, f64), LodUnknown> {
    // 1. Where the sampler is fetched.
    let mut vertex_fetches = Vec::new();
    for (_, e) in &program.vertex.varyings {
        collect_fetches(e, sampler, None, &mut vertex_fetches);
    }
    collect_fetches(&program.vertex.position, sampler, None, &mut vertex_fetches);
    let mut fetches = Vec::new();
    for e in &program.fragment.outputs {
        collect_fetches(e, sampler, None, &mut fetches);
    }
    if fetches.is_empty() && vertex_fetches.is_empty() {
        return Err(LodUnknown::NoFetch);
    }
    let last = last_level(draw.texture.width, draw.texture.height)
        .ok_or_else(|| LodUnknown::BadInput("texture size 0".into()))?;
    if state.base_level != 0 {
        return Err(LodUnknown::BaseLevel);
    }

    // 2. Not a mipmap filter: the base level, whatever the shader asks.
    if !state.min_filter.mipmapped() {
        return Ok((0, 0.0));
    }

    // 3. The state and the fetches' form.
    if state.min_lod.is_nan() || state.max_anisotropy.is_nan() {
        return Err(LodUnknown::BadInput("sampling state is not a number".into()));
    }
    if state.max_anisotropy > 1.0 {
        return Err(LodUnknown::Anisotropy);
    }
    if !vertex_fetches.is_empty() {
        return Err(LodUnknown::VertexStageFetch);
    }
    for (f, under) in &fetches {
        let Expr::Texture2D { bias, lod, coord, .. } = f else { unreachable!() };
        if lod.is_some() {
            return Err(LodUnknown::Lod);
        }
        if bias.is_some() {
            return Err(LodUnknown::Bias);
        }
        if let Some(label) = under {
            return Err(LodUnknown::UnderOther((*label).to_string()));
        }
        if contains_fetch(coord) {
            return Err(LodUnknown::DependentRead);
        }
    }
    if !state.triangles {
        return Err(LodUnknown::NotTriangles);
    }
    if draw.viewport.width == 0 || draw.viewport.height == 0 {
        return Err(LodUnknown::Degenerate);
    }

    // 4. gl_Position: affine, constant positive w.
    let pos = forms(&program.vertex.position, &Stage::Vertex, draw).map_err(|e| match e {
        LodUnknown::CoordNotAffine | LodUnknown::DependentRead => LodUnknown::PositionNotAffine,
        other => other,
    })?;
    if pos.len() != 4 {
        return Err(LodUnknown::BadInput("gl_Position is not a vec4".into()));
    }
    if pos.iter().any(|f| !f.either.is_empty()) {
        return Err(LodUnknown::PositionNotAffine);
    }
    let w = &pos[3].base;
    if !w.is_const() || !w.c.is_finite() || w.c <= 0.0 {
        return Err(LodUnknown::WNotConstant);
    }
    // Window x, y per unit of each attribute component:
    // x_win = (x_clip / w + 1) * width / 2 + x0.
    let px = pos[0].base.scale(draw.viewport.width as f64 / 2.0 / w.c);
    let py = pos[1].base.scale(draw.viewport.height as f64 / 2.0 / w.c);

    // 5. The varyings' vertex-stage forms (an error is kept and reported
    //    only if a coordinate reads that varying).
    let mut varyings = BTreeMap::new();
    for (name, e) in &program.vertex.varyings {
        varyings.insert(name.clone(), forms(e, &Stage::Vertex, draw));
    }

    // 6. Each fetch: the largest derivative magnitudes over the draw, in
    //    texels a window pixel.
    let tw = draw.texture.width as f64;
    let th = draw.texture.height as f64;
    let mut worst = 0.0f64;
    for (f, _) in &fetches {
        let Expr::Texture2D { coord, .. } = f else { unreachable!() };
        let uv = forms(coord, &Stage::Fragment(&varyings), draw)?;
        if uv.len() != 2 {
            return Err(LodUnknown::BadInput("texture2D coordinate is not a vec2".into()));
        }
        let (ux, uy) = gradient_bound(&uv[0], &px, &py)?;
        let (vx, vy) = gradient_bound(&uv[1], &px, &py)?;
        let (ux, uy, vx, vy) = (ux * tw, uy * tw, vx * th, vy * th);
        let rho = match state.rho_model {
            RhoModel::AxisLength => (ux + vx).max(uy + vy),
            RhoModel::SpecUpper => ux.max(uy) + vx.max(vy),
        };
        if !rho.is_finite() {
            return Err(LodUnknown::Degenerate);
        }
        worst = worst.max(rho);
    }
    Ok((level_for_rho(worst, state, last), worst))
}

/// Every fetch of `sampler` in `e`, each with the label of the innermost
/// enclosing `Expr::Other`, if any.
fn collect_fetches<'e>(e: &'e Expr, sampler: &str, under: Option<&'e str>, out: &mut Vec<(&'e Expr, Option<&'e str>)>) {
    match e {
        Expr::Attribute(..) | Expr::Varying(_) | Expr::Uniform(_) | Expr::Const(_) => {}
        Expr::Add(a, b) | Expr::Mul(a, b) | Expr::MatVec(a, b) => {
            collect_fetches(a, sampler, under, out);
            collect_fetches(b, sampler, under, out);
        }
        Expr::Swizzle(a, _) => collect_fetches(a, sampler, under, out),
        Expr::Construct(v) => {
            for a in v {
                collect_fetches(a, sampler, under, out);
            }
        }
        Expr::Other(label, v) => {
            for a in v {
                collect_fetches(a, sampler, Some(label.as_str()), out);
            }
        }
        Expr::Texture2D { sampler: s, coord, bias, lod } => {
            if s == sampler {
                out.push((e, under));
            }
            collect_fetches(coord, sampler, under, out);
            if let Some(b) = bias {
                collect_fetches(b, sampler, under, out);
            }
            if let Some(l) = lod {
                collect_fetches(l, sampler, under, out);
            }
        }
    }
}

fn contains_fetch(e: &Expr) -> bool {
    match e {
        Expr::Attribute(..) | Expr::Varying(_) | Expr::Uniform(_) | Expr::Const(_) => false,
        Expr::Add(a, b) | Expr::Mul(a, b) | Expr::MatVec(a, b) => contains_fetch(a) || contains_fetch(b),
        Expr::Swizzle(a, _) => contains_fetch(a),
        Expr::Construct(v) | Expr::Other(_, v) => v.iter().any(contains_fetch),
        Expr::Texture2D { .. } => true,
    }
}

fn broadcast(a: Forms, b: Forms) -> Result<(Forms, Forms), LodUnknown> {
    match (a.len(), b.len()) {
        (x, y) if x == y => Ok((a, b)),
        (1, n) => Ok((vec![a[0].clone(); n], b)),
        (n, 1) => {
            let bb = vec![b[0].clone(); n];
            Ok((a, bb))
        }
        _ => Err(LodUnknown::BadInput("operand widths differ".into())),
    }
}

fn attribute(name: &str, width: usize, draw: &DrawState) -> Result<Forms, LodUnknown> {
    let src =
        draw.attributes.get(name).ok_or_else(|| LodUnknown::BadInput(format!("attribute {name} has no source")))?;
    let (min, max) = match src {
        AttribSource::Range { min, max } => {
            if min.len() != max.len() {
                return Err(LodUnknown::BadInput(format!("attribute {name} range widths")));
            }
            (min.clone(), max.clone())
        }
        AttribSource::Vertices(vs) => {
            let n = vs.first().map_or(0, |v| v.len());
            if n == 0 || vs.iter().any(|v| v.len() != n) {
                return Err(LodUnknown::BadInput(format!("attribute {name} vertex widths")));
            }
            let mut min = vec![f64::INFINITY; n];
            let mut max = vec![f64::NEG_INFINITY; n];
            for v in vs {
                for i in 0..n {
                    min[i] = min[i].min(v[i]);
                    max[i] = max[i].max(v[i]);
                }
            }
            (min, max)
        }
    };
    if !(1..=4).contains(&width) || min.len() > 4 || min.iter().chain(&max).any(|x| !x.is_finite()) {
        return Err(LodUnknown::BadInput(format!("attribute {name} values")));
    }
    // The declared width; GL fills the components the array leaves out
    // with (0, 0, 0, 1). A component that is the same at every vertex is a
    // constant.
    let defaults = [0.0, 0.0, 0.0, 1.0];
    Ok((0..width)
        .map(|i| {
            if i >= min.len() {
                Form::exact(Lin::constant(defaults[i]))
            } else if min[i] == max[i] {
                Form::exact(Lin::constant(min[i]))
            } else {
                let mut l = Lin::default();
                l.coeffs.insert((name.to_string(), i), 1.0);
                Form::exact(l)
            }
        })
        .collect())
}

fn forms(e: &Expr, stage: &Stage, draw: &DrawState) -> Result<Forms, LodUnknown> {
    match e {
        Expr::Attribute(name, width) => match stage {
            Stage::Vertex => attribute(name, *width, draw),
            Stage::Fragment(_) => Err(LodUnknown::BadInput(format!("attribute {name} read in the fragment stage"))),
        },
        Expr::Varying(name) => match stage {
            Stage::Vertex => Err(LodUnknown::BadInput(format!("varying {name} read in the vertex stage"))),
            Stage::Fragment(vs) => match vs.get(name) {
                Some(r) => r.clone(),
                None => Err(LodUnknown::BadInput(format!("varying {name} is not written"))),
            },
        },
        Expr::Uniform(name) => match draw.uniforms.get(name) {
            Some(UniformValue::Vec(v)) if !v.is_empty() && v.len() <= 4 => {
                Ok(v.iter().map(|&c| Form::exact(Lin::constant(c))).collect())
            }
            Some(_) => Err(LodUnknown::BadInput(format!("uniform {name} is not a vector"))),
            None => Err(LodUnknown::BadInput(format!("uniform {name} has no value"))),
        },
        Expr::Const(v) => {
            if v.is_empty() || v.len() > 4 {
                return Err(LodUnknown::BadInput("constant width".into()));
            }
            Ok(v.iter().map(|&c| Form::exact(Lin::constant(c))).collect())
        }
        Expr::Add(a, b) => {
            let (a, b) = broadcast(forms(a, stage, draw)?, forms(b, stage, draw)?)?;
            Ok(a.iter().zip(&b).map(|(x, y)| x.add(y)).collect())
        }
        Expr::Mul(a, b) => {
            let (a, b) = broadcast(forms(a, stage, draw)?, forms(b, stage, draw)?)?;
            a.iter().zip(&b).map(|(x, y)| x.mul(y)).collect()
        }
        Expr::MatVec(m, v) => {
            let Expr::Uniform(name) = m.as_ref() else {
                return Err(LodUnknown::CoordNotAffine);
            };
            let Some(UniformValue::Mat { n, data }) = draw.uniforms.get(name) else {
                return Err(LodUnknown::BadInput(format!("uniform {name} is not a matrix")));
            };
            let n = *n;
            if !(2..=4).contains(&n) || data.len() != n * n {
                return Err(LodUnknown::BadInput(format!("matrix {name} size")));
            }
            let v = forms(v, stage, draw)?;
            if v.len() != n {
                return Err(LodUnknown::BadInput(format!("matrix {name} times a vec{}", v.len())));
            }
            Ok((0..n)
                .map(|row| {
                    (0..n).fold(Form::exact(Lin::constant(0.0)), |acc, col| acc.add(&v[col].scale(data[col * n + row])))
                })
                .collect())
        }
        Expr::Swizzle(a, idx) => {
            let a = forms(a, stage, draw)?;
            if idx.is_empty() || idx.len() > 4 {
                return Err(LodUnknown::BadInput("swizzle width".into()));
            }
            idx.iter()
                .map(|&i| a.get(i).cloned().ok_or_else(|| LodUnknown::BadInput("swizzle out of range".into())))
                .collect()
        }
        Expr::Construct(parts) => {
            let mut out = Vec::new();
            for p in parts {
                out.extend(forms(p, stage, draw)?);
            }
            if out.is_empty() || out.len() > 4 {
                return Err(LodUnknown::BadInput("constructor width".into()));
            }
            Ok(out)
        }
        Expr::Texture2D { .. } => Err(LodUnknown::DependentRead),
        // GLSL's abs, component-wise: the one function seen through, per
        // pixel only. In the vertex stage its result is interpolated
        // linearly between the vertices, so its gradient over a triangle
        // that straddles the kink is not bounded by the argument's (module
        // comment); only an exact constant is folded there.
        Expr::Other(label, args) if label == "abs" && args.len() == 1 => {
            let arg = forms(&args[0], stage, draw)?;
            match stage {
                Stage::Fragment(_) => Ok(arg.iter().map(Form::abs).collect()),
                Stage::Vertex => arg
                    .iter()
                    .map(|f| {
                        f.as_const().map(|c| Form::exact(Lin::constant(c.abs()))).ok_or(LodUnknown::CoordNotAffine)
                    })
                    .collect(),
            }
        }
        Expr::Other(..) => Err(LodUnknown::CoordNotAffine),
    }
}

/// The largest |d/dx_win| and |d/dy_win| of `f` over the draw.
fn gradient_bound(f: &Form, px: &Lin, py: &Lin) -> Result<(f64, f64), LodUnknown> {
    let (gx, gy) = window_gradient(&f.base, px, py)?;
    let (mut gx, mut gy) = (gx.abs(), gy.abs());
    for l in &f.either {
        let (a, b) = window_gradient(l, px, py)?;
        gx += a.abs();
        gy += b.abs();
    }
    Ok((gx, gy))
}

/// The gradient (d/dx_win, d/dy_win) of `f`, if `f`'s attribute part is a
/// linear combination of the window position's (`px`, `py`). Then it is the
/// same for every non-degenerate primitive. Otherwise the gradient depends
/// on the primitive's plane in attribute space and the answer is Unknown.
fn window_gradient(f: &Lin, px: &Lin, py: &Lin) -> Result<(f64, f64), LodUnknown> {
    let mut vars: Vec<&Var> = px.coeffs.keys().chain(py.coeffs.keys()).collect();
    vars.extend(f.coeffs.keys());
    vars.sort();
    vars.dedup();
    let get = |l: &Lin, v: &Var| l.coeffs.get(v).copied().unwrap_or(0.0);
    let x: Vec<f64> = vars.iter().map(|v| get(px, v)).collect();
    let y: Vec<f64> = vars.iter().map(|v| get(py, v)).collect();
    let g: Vec<f64> = vars.iter().map(|v| get(f, v)).collect();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(p, q)| p * q).sum::<f64>();
    // Solve g = a x + b y in the least-squares sense, then check the rest.
    let (xx, xy, yy) = (dot(&x, &x), dot(&x, &y), dot(&y, &y));
    let det = xx * yy - xy * xy;
    // A NaN anywhere makes det NaN, which is_finite refuses.
    if !det.is_finite() || det <= 1e-12 * xx.max(1e-300) * yy.max(1e-300) {
        return Err(LodUnknown::Degenerate);
    }
    let (gx, gy) = (dot(&g, &x), dot(&g, &y));
    let a = (gx * yy - gy * xy) / det;
    let b = (gy * xx - gx * xy) / det;
    let rest: f64 = g.iter().zip(x.iter().zip(&y)).map(|(gi, (xi, yi))| (gi - a * xi - b * yi).abs()).sum();
    let scale: f64 = g.iter().map(|v| v.abs()).sum::<f64>().max(1e-300);
    if rest > 1e-9 * scale {
        return Err(LodUnknown::DependsOnPrimitive);
    }
    // f = a * x_win + b * y_win + const, with x_win and y_win independent
    // window coordinates: df/dx_win = a, df/dy_win = b.
    Ok((a, b))
}
