// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A glGenerateMipmap chain that no draw can sample is not built (feature
//! `pvr-lazy-chain`, off by default, read only beside `pvr-tq-mipmap`;
//! Kconfig `YAKOGL_DRV_GPU_PVR_LAZY_CHAIN`; issue #1199,
//! docs/notes/lazy-mip-chain.md).
//!
//! glmark2's terrain makes five chains a frame. The one on the vertical
//! blur's output is only ever sampled magnified, so its levels 1.. are never
//! read. With this feature a chain the transfer queue would take
//! (`mip_chain_tq` in backend.rs) is recorded here as **pending** instead of
//! being queued, and the GL core is told the chain exists, as before.
//!
//! **Level 0 stays what it was at the call.** The frame open at the call is
//! submitted by it (as the eager chain submits it), and from then on no
//! kick that renders into the texture is submitted while its chain is
//! pending: such a frame's submit builds the chain first, behind the kicks
//! already out (`lazy_frame_submits`). So whenever the chain is built, the
//! blits read the level 0 of the call.
//!
//! **What builds a pending chain** (`lazy_build` in backend.rs):
//! - a draw that samples the texture, unless [`draw_needs`] finds every
//!   look-up of it in that draw proven magnified (`gl/mag_proof.rs`: such a
//!   look-up reads level 0 alone). A look-up in the vertex stage, a sampling
//!   state that is not the one the texture had at the call (a changed
//!   filter, wrap, base level or LOD range; a sampler object), a program
//!   whose source this file cannot express, and everything the proof
//!   answers Unknown for all build it. So does a draw of another context
//!   than the one that asked for the chain (a shared texture): the state
//!   here belongs to the back end, so that draw is seen like any other;
//! - the submit of a frame that renders into any level of the texture;
//! - the GL core's hand-back of the chain (`pvr_return_mipmap_chain`),
//!   which comes before every CPU read or write of the texture that keeps
//!   its storage: glTexImage2D, glTexSubImage2D, glCompressedTexImage2D,
//!   glCompressedTexSubImage2D, glCopyTexImage2D, glCopyTexSubImage2D,
//!   glReadPixels of an attached level. (A call that lays the texture out
//!   again in the storage it has hands the chain back before it does, so
//!   the blits run under the layout they were planned for; one that takes
//!   new storage releases the old, which drops the chain.)
//!
//! The hand-back is the texture object's. A CPU write through an EGLImage
//! sibling (another object over the same storage) does not build the
//! source's pending chain, so a chain built later filters the newer level
//! 0: a known limit of the option, for a mipmapped EGLImage source written
//! through its sibling and then sampled minified (creating the image hands
//! the chain back, so it takes a glGenerateMipmap on the source after it).
//!
//! **What drops it unbuilt:** the texture's next glGenerateMipmap
//! ([`superseded`]: nothing saw the levels and the call makes them all
//! again; a render into level 0 recorded but not yet submitted is the new
//! chain's source), and the release of its storage ([`released`]:
//! glDeleteTextures, or storage made anew).
//!
//! **The proof's input** ([`prove_draw`]) comes from the draw alone: the
//! text each stage was compiled from (the shader record's,
//! `shaderc::online::backend::base_of`), parsed by the compiler's own front
//! end and turned into `mag_proof`'s expressions ([`convert`]); the uniform
//! values in the draw's two blocks; the viewport; the size of the bound
//! texture. Attribute components the draw's arrays supply are taken as free
//! variables, which asks more of the proof than their real values would
//! (and needs no read of the vertex data); the components an array leaves
//! out are GL's constants. Only float and vector uniforms are given values:
//! a coordinate that goes through a matrix is Unknown.
//!
//! What the converter cannot express makes the whole draw Unknown: a second
//! function, a struct, control flow, `discard`, a nested block, an
//! assignment inside an expression, a look-up under `&&`, `||` or `?:`,
//! GLSL ES 3.00, and a stage past the converter's limits: a value whose
//! tree is deeper than [`MAX_DEPTH`] (a sum of more terms than that, or as
//! many statements that each add to one variable), which bounds the stack
//! of every walk of a tree; and more than [`STAGE_NODES`] nodes made for
//! the stage, copies counted, or an identifier longer than [`MAX_NAME`]
//! bytes, which together bound the heap (a node owns a copy of the name it
//! reads). The shader's text is the application's: no limit is one it can
//! get past. Inside an expression anything else becomes `Expr::Other`,
//! and a sampler named anywhere but as the first argument of `texture2D` or
//! `texture2DLod` becomes a look-up with an explicit LOD, which the proof
//! refuses.
//!
//! **The verdict is cached** under a key of everything the proof read (the
//! texture, both records' keys, both uniform blocks, the viewport, the
//! primitive class, the attribute layout, the texture bindings): a draw
//! that repeats it does not run the proof again, in this frame or a later
//! one, whichever way the verdict went ([`VERDICTS`] keys are kept). The
//! converted program of a pair of shader records is kept as well
//! ([`PROGRAMS`] pairs), so a draw whose uniforms move every frame parses
//! its sources once.
//!
//! Needs an allocator (`mag_proof` and the converter use `alloc`): the C
//! archive has one with this feature (capi/src/lib.rs).
//!
//! # Only the levels a draw can read (feature `pvr-chain-levels`)
//!
//! Off by default, read only beside this file's feature; Kconfig
//! `YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS`; issue #1199. With it a draw whose
//! look-ups of a pending texture are not all proven magnified asks
//! `gl/lod_bound.rs` for the highest level any of them can read, and
//! [`draw_needs`] answers that level: the back end builds levels up to it
//! and no further, and the chain **stays pending** with the level it is
//! built to ([`take`]). glmark2 terrain's five chains at 800x600 are then
//! built to levels 2, 1, 0, 1 and 1: five blits a frame, not 43.
//!
//! - Level 0 stays what it was at the call for as long as a level is
//!   missing, by the rule above: every missing level is made from the
//!   highest level built, which was made from the level 0 of the call.
//! - A later draw that can read a higher level builds the levels between.
//! - Every other use that builds a pending chain (the list above) builds
//!   all the levels still missing, and the chain is pending no more.
//! - The texture's next glGenerateMipmap drops the levels not built and
//!   starts again; so does the release of its storage.
//! - Unknown from the bound is every level, as an unproven draw is without
//!   the feature.
//!
//! The level is cached as the verdict is, under the same key and the
//! texture's filters. The bound reads the min filter of the draw's binding
//! (which is the call's: any other sampling state builds every level), no
//! anisotropy (the back end has none), and `lod_bound::RhoModel::AxisLength`
//! with its `LOD_MARGIN`: what that assumes of the GPU's LOD unit is not
//! shown by a host test, which is why the feature is off.
//!
//! With the feature the converter also keeps `abs` of a float value as the
//! one-argument `Expr::Other("abs", ..)` the bound sees through, with its
//! width, and turns a division by a constant expression (`abs(1.0 - c)`)
//! into a scale: glmark2's blur steps are written so. The magnification
//! proof still refuses a coordinate with an `abs` in it.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::mag_proof as mp;
use crate::backend::{GlesDraw, GlesTextureBind, GLES_PRIM_TRIANGLES, GLES_PRIM_TRI_FAN, GLES_PRIM_TRI_STRIP};
use crate::osal;
use crate::shaderc::ShcShader;
use crate::util::Global;

/// Chains pending at once. One more is not left pending: it is made at its
/// call, as without the feature.
pub const SLOTS: usize = 8;

/// Draws whose verdicts are kept, the oldest forgotten first.
pub const VERDICTS: usize = 16;

/// Pairs of shader records whose converted programs are kept, the oldest
/// forgotten first.
pub const PROGRAMS: usize = 8;

/// Every level of a chain: what a draw needs when nothing bounds the level
/// it reads, and what every other use of a pending chain asks for.
pub const ALL: u32 = u32::MAX;

/// One level of a chain for [`filter_cpu`]: its byte offset in the storage,
/// its size and its row pitch in texels.
#[derive(Clone, Copy, Default)]
pub struct Level {
    pub off: u32,
    pub w: u32,
    pub h: u32,
    pub pitch: u32,
}

/// What happened to the chains since the back end started (or [`reset`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Chains left pending at their glGenerateMipmap.
    pub recorded: u32,
    /// Pending chains built after all.
    pub built: u32,
    /// Pending chains dropped unbuilt (the next glGenerateMipmap, or the
    /// storage released).
    pub dropped: u32,
    /// Draws that sampled a pending texture and left its chain pending.
    pub draws_proven: u32,
    /// Times the proof ran (every other draw that sampled a pending texture
    /// under its call's state took a cached verdict).
    pub proofs: u32,
}

impl Counters {
    const ZERO: Counters = Counters { recorded: 0, built: 0, dropped: 0, draws_proven: 0, proofs: 0 };
}

struct Chain {
    /// The texture as glGenerateMipmap was given it.
    bind: GlesTextureBind,
    levels: u32,
    /// The context that asked for the chain (`gl::context::current_id`).
    ctx: u32,
    /// The highest level built so far (0: none). Above 0 only with
    /// `pvr-chain-levels`: without it a chain built is pending no more.
    built: u32,
}

struct State {
    chains: Vec<Chain>,
    /// The verdicts of the draws asked about the texture at an address, by
    /// their keys ([`draw_key`]): the highest level a look-up of it can read
    /// (0: level 0 alone; [`ALL`]: not known).
    verdicts: Vec<(u64, Vec<u8>, u32)>,
    /// The programs converted, by their two record keys (`None`: a program
    /// [`convert`] cannot express).
    programs: Vec<([u8; 32], [u8; 32], Option<mp::Program>)>,
    /// The transfer queue has taken a chain: the platform has one.
    tq_seen: bool,
    counters: Counters,
    /// Levels above 0 given out to be built ([`take`]).
    levels: u32,
}

static STATE: Global<State> = Global::new(State {
    chains: Vec::new(),
    verdicts: Vec::new(),
    programs: Vec::new(),
    tq_seen: false,
    counters: Counters::ZERO,
    levels: 0,
});

fn state() -> &'static mut State {
    // SAFETY: single-threaded by contract; no reference is kept across a
    // call into the back end.
    unsafe { STATE.get() }
}

/// The storage a chain's texture occupies.
fn range(t: &GlesTextureBind) -> (u64, u64) {
    (t.base_gpu, t.base_gpu.saturating_add(u64::from(t.bytes.max(1))))
}

/// The transfer queue took a chain (`mip_chain_tq`).
pub fn tq_took() {
    state().tq_seen = true;
}

/// Has the transfer queue taken a chain since the back end started?
pub fn tq_seen() -> bool {
    state().tq_seen
}

/// Is any chain pending?
pub fn any() -> bool {
    !state().chains.is_empty()
}

/// The counters.
pub fn counters() -> Counters {
    state().counters
}

/// Chains pending now.
pub fn pending() -> usize {
    state().chains.len()
}

/// Levels above 0 given out to be built since the back end started (or
/// [`reset`]): every level of each chain built without `pvr-chain-levels`.
pub fn levels_built() -> u32 {
    state().levels
}

/// Forget everything (the back end stops).
pub fn reset() {
    *state() = State {
        chains: Vec::new(),
        verdicts: Vec::new(),
        programs: Vec::new(),
        tq_seen: false,
        counters: Counters::default(),
        levels: 0,
    };
}

/// glGenerateMipmap on the texture at `base_gpu` again: a chain of it still
/// pending is dropped.
pub fn superseded(base_gpu: u64) {
    let st = state();
    let before = st.chains.len();
    st.chains.retain(|c| c.bind.base_gpu != base_gpu);
    st.counters.dropped = st.counters.dropped.wrapping_add((before - st.chains.len()) as u32);
}

/// The storage `[base, end)` is released: the chains pending on it are
/// dropped.
pub fn released(base: u64, end: u64) {
    let st = state();
    let before = st.chains.len();
    st.chains.retain(|c| {
        let (b, e) = range(&c.bind);
        e <= base || b >= end
    });
    st.counters.dropped = st.counters.dropped.wrapping_add((before - st.chains.len()) as u32);
    st.verdicts.retain(|(b, _, _)| !(base..end).contains(b));
}

/// Leave the chain of `levels` levels of `t` pending. False when there is
/// no room ([`SLOTS`]): the caller makes it now.
pub fn record(t: &GlesTextureBind, levels: u32) -> bool {
    let st = state();
    if st.chains.len() >= SLOTS || t.base_gpu == 0 {
        return false;
    }
    st.chains.push(Chain { bind: *t, levels, ctx: crate::gl::context::current_id(), built: 0 });
    st.counters.recorded = st.counters.recorded.wrapping_add(1);
    true
}

/// Levels of the pending chain of the texture whose storage holds `gpu`
/// are to be built, up to level `upto` ([`ALL`]: every one): the texture as
/// its glGenerateMipmap had it, its levels, the highest level built before
/// (`from`, the source of the first new one) and the highest to build now
/// (`to`, above `from`). With its last level the chain is taken out;
/// before that it stays pending, built to `to`. `None`: no chain is pending
/// there, or it is built that far already.
pub fn take(gpu: u64, upto: u32) -> Option<(GlesTextureBind, u32, u32, u32)> {
    let st = state();
    let i = st.chains.iter().position(|c| {
        let (b, e) = range(&c.bind);
        (b..e).contains(&gpu)
    })?;
    let c = &mut st.chains[i];
    let (bind, levels, from) = (c.bind, c.levels, c.built);
    let last = levels.saturating_sub(1);
    let to = upto.min(last);
    if to >= last {
        st.chains.remove(i);
        st.counters.built = st.counters.built.wrapping_add(1);
    } else if to > from {
        c.built = to;
    }
    if to <= from {
        return None;
    }
    st.levels = st.levels.wrapping_add(to - from);
    Some((bind, levels, from, to))
}

/// The chain of the texture at `base_gpu` that [`take`] left pending is
/// made whole after all (the transfer queue refused the levels asked, and
/// the back end makes every missing one another way): it is pending no
/// more. `more` is how many levels that adds to the `to` [`take`] gave.
pub fn finish(base_gpu: u64, more: u32) {
    let st = state();
    let before = st.chains.len();
    st.chains.retain(|c| c.bind.base_gpu != base_gpu);
    if st.chains.len() != before {
        st.counters.built = st.counters.built.wrapping_add(1);
        st.levels = st.levels.wrapping_add(more);
    }
}

/// The draw `d` arrives. The address of a texture whose pending chain must
/// be built before it is recorded and the level to build it to ([`ALL`]
/// without `pvr-chain-levels`, or when nothing bounds the level), or
/// `None`: it samples no pending texture, or only in look-ups proven to
/// read no level that is not built (level 0 alone, without the feature).
/// The caller builds the levels ([`take`]) and asks again.
pub fn draw_needs(d: &GlesDraw) -> Option<(u64, u32)> {
    let st = state();
    if st.chains.is_empty() {
        return None;
    }
    let nv = (d.num_vs_textures as usize).min(d.vs_textures.len());
    let nf = (d.num_textures as usize).min(d.textures.len());
    let mut key: Option<Option<Vec<u8>>> = None;
    for c in &st.chains {
        let (base, end) = range(&c.bind);
        let hit = |t: &GlesTextureBind| (base..end).contains(&t.base_gpu);
        /* a look-up in the vertex stage has no derivative: an explicit LOD */
        if d.vs_textures[..nv].iter().any(hit) {
            return Some((base, ALL));
        }
        let mut uses = d.textures[..nf].iter().filter(|t| hit(t)).peekable();
        if uses.peek().is_none() {
            continue;
        }
        /* the sampling state the chain was asked under, in the context
         * that asked, and no other */
        if c.ctx != crate::gl::context::current_id() || uses.any(|t| !same_sampling(t, &c.bind)) {
            return Some((base, ALL));
        }
        let Some(k) = key.get_or_insert_with(|| draw_key(d)) else {
            return Some((base, ALL));
        };
        let known = st.verdicts.iter().find(|(b, v, _)| *b == base && v == k).map(|v| v.2);
        let level = match known {
            Some(v) => v,
            None => {
                st.counters.proofs = st.counters.proofs.wrapping_add(1);
                let v = prove_draw(&mut st.programs, d, base, end);
                if st.verdicts.len() >= VERDICTS {
                    st.verdicts.remove(0);
                }
                st.verdicts.push((base, k.clone(), v));
                v
            }
        };
        if level > c.built {
            return Some((base, level));
        }
        st.counters.draws_proven = st.counters.draws_proven.wrapping_add(1);
    }
    None
}

/// Is `t` the texture `was` with the filters, wraps and layout it had at
/// its glGenerateMipmap, level 0 its base and no LOD clamp above level 0?
/// (The depth compare is not looked at: the texture is RGBA8.)
fn same_sampling(t: &GlesTextureBind, was: &GlesTextureBind) -> bool {
    t.base_gpu == was.base_gpu
        && t.format == was.format
        && t.type_ == was.type_
        && t.layers == was.layers
        && t.owned == was.owned
        && t.width == was.width
        && t.height == was.height
        && t.stride_texels == was.stride_texels
        && t.linear_filter == was.linear_filter
        && t.min_linear == was.min_linear
        && t.mip_filter == was.mip_filter
        && t.mip_levels == was.mip_levels
        && t.wrap_s == was.wrap_s
        && t.wrap_t == was.wrap_t
        && t.bgra == was.bgra
        && t.swizzle == was.swizzle
        && t.incomplete == 0
        && t.depth_id == 0
        && t.base_level == 0
        && was.base_level == 0
        /* GL_TEXTURE_MIN_LOD below 0 (GL's default is): a magnified
         * look-up is not clamped up to a level above 0. A draw's binding
         * always carries the range; the call's does not. */
        && t.lod_range().0 < 0.0
}

/// A uniform block of `dwords` dwords at `cpu`, as bytes.
fn block_bytes(cpu: *const core::ffi::c_void, dwords: u16) -> Option<&'static [u8]> {
    if dwords == 0 {
        return Some(&[]);
    }
    if cpu.is_null() {
        return None;
    }
    // SAFETY: a draw's uniform block is `dwords` dwords at `cpu`, alive for
    // the draw call this runs in.
    Some(unsafe { core::slice::from_raw_parts(cpu as *const u8, usize::from(dwords) * 4) })
}

/// The record key of the text `sh` was compiled from, and the text.
#[cfg(feature = "shaderc-online")]
fn text_of(sh: &ShcShader) -> Option<([u8; 32], &'static [u8])> {
    crate::shaderc::online::backend::base_of(sh).map(|b| (b.sha, b.source))
}

#[cfg(not(feature = "shaderc-online"))]
fn text_of(_sh: &ShcShader) -> Option<([u8; 32], &'static [u8])> {
    None
}

/// Everything [`prove_draw`] reads of `d`, as bytes: two draws with the
/// same key get the same verdict. `None`: a draw the proof cannot read (no
/// shader record, a uniform block with no CPU view).
fn draw_key(d: &GlesDraw) -> Option<Vec<u8>> {
    // SAFETY: a draw's shaders are null or descriptors that outlive it.
    let (vs, fs) = unsafe { (d.vs.as_ref()?, d.fs.as_ref()?) };
    let (vk, fk) = (text_of(vs)?.0, text_of(fs)?.0);
    let vb = block_bytes(d.vs_uniform_cpu, d.vs_uniform_dwords)?;
    let fb = block_bytes(d.fs_uniform_cpu, d.fs_uniform_dwords)?;
    let mut k = Vec::with_capacity(96 + vb.len() + fb.len() + 16 * 4 + 16 * 20);
    k.extend_from_slice(&vk);
    k.extend_from_slice(&fk);
    k.push(d.prim as u8);
    k.extend_from_slice(&d.viewport[2].to_le_bytes());
    k.extend_from_slice(&d.viewport[3].to_le_bytes());
    k.extend_from_slice(&(vb.len() as u32).to_le_bytes());
    k.extend_from_slice(vb);
    k.extend_from_slice(&(fb.len() as u32).to_le_bytes());
    k.extend_from_slice(fb);
    let na = (d.num_attribs as usize).min(d.attribs.len());
    k.push(na as u8);
    for a in &d.attribs[..na] {
        k.extend_from_slice(&[a.vi_reg, a.components]);
    }
    let nf = (d.num_textures as usize).min(d.textures.len());
    k.push(nf as u8);
    for t in &d.textures[..nf] {
        k.push(t.unit);
        k.push(t.incomplete);
        k.extend_from_slice(&t.base_gpu.to_le_bytes());
        k.extend_from_slice(&t.width.to_le_bytes());
        k.extend_from_slice(&t.height.to_le_bytes());
        /* the level bound reads the min filter too */
        if cfg!(feature = "pvr-chain-levels") {
            k.extend_from_slice(&[t.min_linear, t.mip_filter]);
        }
    }
    Some(k)
}

const GL_FLOAT: u16 = 0x1406;
const GL_FLOAT_VEC2: u16 = 0x8B50;
const GL_FLOAT_VEC4: u16 = 0x8B52;
const GL_SAMPLER_2D: u16 = 0x8B5E;

/// A row's name as the source has it.
fn name_of(bytes: &[u8]) -> Option<String> {
    let s = core::str::from_utf8(bytes).ok()?;
    (!s.is_empty()).then(|| String::from(s))
}

/// The float and vector uniforms of `sh` with their values in the draw's
/// block, by name.
fn uniforms_into(
    out: &mut BTreeMap<String, mp::UniformValue>,
    sh: &ShcShader,
    cpu: *const core::ffi::c_void,
    dwords: u16,
) {
    let Some(block) = block_bytes(cpu, dwords) else {
        return;
    };
    for (k, u) in sh.uniform_table().iter().enumerate() {
        if !(GL_FLOAT == u.gl_type || (GL_FLOAT_VEC2..=GL_FLOAT_VEC4).contains(&u.gl_type)) || u.array_len > 1 {
            continue;
        }
        let n = if u.gl_type == GL_FLOAT { 1 } else { usize::from(u.gl_type - GL_FLOAT_VEC2) + 2 };
        let at = usize::from(u.dword_off) * 4;
        if usize::from(u.dwords) != n || at + n * 4 > block.len() {
            continue;
        }
        let Some(name) = name_of(crate::shaderc::uniform_row_name(sh, k)) else {
            continue;
        };
        let v = (0..n)
            .map(|i| {
                let b = &block[at + i * 4..at + i * 4 + 4];
                f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            })
            .collect();
        out.insert(name, mp::UniformValue::Vec(v));
    }
}

/// The highest level a look-up of `sampler` in `program` can read over the
/// draw `state` describes, with the filters of the binding `t`
/// (`gl/lod_bound.rs`; feature `pvr-chain-levels`), or [`ALL`]. The caller
/// found the binding's sampling state to be the call's: level 0 its base,
/// no LOD clamp above level 0. The back end has no anisotropic filter.
#[cfg(feature = "pvr-chain-levels")]
fn highest_level(program: &mp::Program, sampler: &str, state: &mp::DrawState, t: &GlesTextureBind) -> u32 {
    use super::lod_bound::{bound_highest_level, LodState, MinFilter, RhoModel};
    let min_filter = match (t.mip_filter, t.min_linear != 0) {
        (0, false) => MinFilter::Nearest,
        (0, true) => MinFilter::Linear,
        (1, false) => MinFilter::NearestMipmapNearest,
        (1, true) => MinFilter::LinearMipmapNearest,
        (_, false) => MinFilter::NearestMipmapLinear,
        (_, true) => MinFilter::LinearMipmapLinear,
    };
    let lod = LodState {
        min_filter,
        max_anisotropy: 1.0,
        base_level: u32::from(t.base_level),
        min_lod: f64::from(t.lod_range().0),
        rho_model: RhoModel::AxisLength,
        triangles: true,
    };
    bound_highest_level(program, sampler, state, &lod).level().unwrap_or(ALL)
}

#[cfg(not(feature = "pvr-chain-levels"))]
fn highest_level(_: &mp::Program, _: &str, _: &mp::DrawState, _: &GlesTextureBind) -> u32 {
    ALL
}

/// The highest level a look-up of the texture at `[base, end)` in the draw
/// `d` can read: 0 when every one is proven to read level 0 alone, a level
/// the bound gives (with `pvr-chain-levels`), else [`ALL`]. The caller
/// found no look-up of it in the vertex stage and the sampling state
/// unchanged.
fn prove_draw(programs: &mut Vec<([u8; 32], [u8; 32], Option<mp::Program>)>, d: &GlesDraw, base: u64, end: u64) -> u32 {
    if ![GLES_PRIM_TRIANGLES, GLES_PRIM_TRI_STRIP, GLES_PRIM_TRI_FAN].contains(&d.prim) {
        return ALL; /* a line's or a point's derivatives are another rule */
    }
    // SAFETY: a draw's shaders are null or descriptors that outlive it.
    let (Some(vs), Some(fs)) = (unsafe { d.vs.as_ref() }, unsafe { d.fs.as_ref() }) else {
        return ALL;
    };
    let (Some((vk, vtext)), Some((fk, ftext))) = (text_of(vs), text_of(fs)) else {
        return ALL;
    };
    let at = match programs.iter().position(|p| p.0 == vk && p.1 == fk) {
        Some(i) => i,
        None => {
            if programs.len() >= PROGRAMS {
                programs.remove(0);
            }
            programs.push((vk, fk, convert(vtext, ftext)));
            programs.len() - 1
        }
    };
    let Some(program) = &programs[at].2 else {
        return ALL;
    };
    let (Ok(vw), Ok(vh)) = (u32::try_from(d.viewport[2]), u32::try_from(d.viewport[3])) else {
        return ALL;
    };
    let mut state = mp::DrawState {
        viewport: mp::Viewport { width: vw, height: vh },
        attributes: BTreeMap::new(),
        uniforms: BTreeMap::new(),
        texture: mp::TextureSize { width: 0, height: 0 },
    };
    /* each attribute: the components its array supplies are free */
    let na = (d.num_attribs as usize).min(d.attribs.len());
    for (i, a) in vs.attribs[..usize::from(vs.num_attribs).min(vs.attribs.len())].iter().enumerate() {
        let Some(name) = name_of(crate::shaderc::attrib_name(vs, i)) else {
            continue;
        };
        let Some(src) = d.attribs[..na].iter().find(|s| s.vi_reg == a.vi_reg) else {
            continue;
        };
        let n = usize::from(src.components).clamp(1, 4);
        state.attributes.insert(name, mp::AttribSource::Range { min: vec![-1.0; n], max: vec![1.0; n] });
    }
    uniforms_into(&mut state.uniforms, vs, d.vs_uniform_cpu, d.vs_uniform_dwords);
    uniforms_into(&mut state.uniforms, fs, d.fs_uniform_cpu, d.fs_uniform_dwords);

    /* every sampler of the fragment stage that reads the texture */
    let nf = (d.num_textures as usize).min(d.textures.len());
    let mut highest = None;
    for (k, u) in fs.uniform_table().iter().enumerate() {
        if u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK {
            continue;
        }
        for e in 0..u.array_len.max(1) {
            let binding = u.binding.saturating_add(u8::try_from(e).unwrap_or(u8::MAX));
            /* the texture the back end binds there (`build_desc_block`) */
            let Some(t) = d.textures[..nf].iter().rev().find(|t| t.unit == binding && t.incomplete == 0) else {
                continue;
            };
            if !(base..end).contains(&t.base_gpu) {
                continue;
            }
            if u.array_len > 1 || u.gl_type != GL_SAMPLER_2D {
                return ALL;
            }
            let Some(name) = name_of(crate::shaderc::uniform_row_name(fs, k)) else {
                return ALL;
            };
            state.texture = mp::TextureSize { width: t.width, height: t.height };
            let level = if mp::prove_magnified(program, &name, &state).is_proven() {
                0
            } else {
                highest_level(program, &name, &state, t)
            };
            if level == ALL {
                return ALL;
            }
            highest = Some(highest.unwrap_or(0).max(level));
        }
    }
    highest.unwrap_or(ALL)
}

/* ---- GLSL to the proof's expressions ---------------------------------------- */

/// Bytes the front end gets to preprocess and parse one stage.
#[cfg(feature = "shaderc-online")]
const SCRATCH: usize = 512 << 10;

/// Expression nodes one stage may make, copies counted (a read of a variable
/// copies its value, a look-up is kept twice, the stage's results are copies
/// of its variables): a straight-line program that squares a value again
/// and again doubles its tree each time, and one that reads such a value
/// many times copies it each time. A stage that would go past it is one
/// [`convert`] cannot express, so its chains are built.
///
/// With [`MAX_NAME`] it bounds the heap a conversion takes and the heap a
/// kept program holds: the node count alone does not, since a node owns a
/// copy of the name it reads (a uniform, an attribute, a varying, a sampler,
/// a called function) and GLSL ES 1.00 sets no limit on an identifier's
/// length. A node is a `mag_proof::Expr` in a box or a list, about a
/// hundred bytes of heap, and a name of at most [`MAX_NAME`] bytes: one
/// stage is then at most about 100 KiB of nodes and 128 KiB of names (above
/// the [`SCRATCH`] its parse takes and gives back), and the [`PROGRAMS`]
/// pairs kept hold at most two such stages each, under 4 MiB together if
/// every one of them were at both limits. A nine-tap blur makes about 200
/// nodes.
#[cfg(feature = "shaderc-online")]
pub const STAGE_NODES: u32 = 1024;

/// The longest identifier a stage [`convert`] expresses may have, in bytes.
/// Every node that reads a name owns a copy of it, so the heap a stage
/// takes is its nodes times this ([`STAGE_NODES`]). GLSL ES 1.00 has no
/// limit of its own (the lexer's 1024 is ES 3.00's), so a stage with a
/// longer identifier anywhere in its preprocessed text is one the converter
/// does not express and its chains are built. The names of real shaders
/// are a few tens of bytes.
#[cfg(feature = "shaderc-online")]
pub const MAX_NAME: usize = 128;

/// How deep a value's tree may be. Every walk of a tree calls itself for
/// each level (`mag_proof`'s, this file's, the tree's own clone and drop),
/// and the grammar nests `a + b + c + ...` to the left without a limit, as
/// do statements that each add to one variable. A deeper value makes the
/// stage one [`convert`] cannot express.
#[cfg(feature = "shaderc-online")]
pub const MAX_DEPTH: u16 = 64;

/// The two stages' texts as the proof's program, or `None` for a program
/// this file cannot express (the module's list).
#[cfg(feature = "shaderc-online")]
pub fn convert(vs: &[u8], fs: &[u8]) -> Option<mp::Program> {
    let v = glsl::stage(vs, true)?;
    let f = glsl::stage(fs, false)?;
    let position = v.position?;
    Some(mp::Program {
        vertex: mp::VertexStage { varyings: v.varyings, position },
        fragment: mp::FragmentStage { outputs: f.outputs },
    })
}

#[cfg(not(feature = "shaderc-online"))]
pub fn convert(_vs: &[u8], _fs: &[u8]) -> Option<mp::Program> {
    None
}

#[cfg(feature = "shaderc-online")]
mod glsl {
    use super::*;
    use crate::shaderc::online::arena::Arena;
    use crate::shaderc::online::ast::{
        Ast, BaseType, BinOp, Decl, Expr, ExprId, SamplerDim, SamplerRet, Stmt, StorageQualifier, UnOp,
    };
    use crate::shaderc::online::lexer::Tok;
    use crate::shaderc::online::{parser, pp};
    use alloc::boxed::Box;
    use alloc::format;

    /// One converted stage.
    pub struct Stage {
        pub varyings: Vec<(String, mp::Expr)>,
        pub position: Option<mp::Expr>,
        pub outputs: Vec<mp::Expr>,
    }

    /// A global name.
    #[derive(Clone, Copy)]
    enum Global {
        /// A float or vector uniform of this many components.
        Uniform(u8),
        /// A square matrix uniform of this size.
        Matrix(u8),
        /// A `sampler2D`, not an array.
        Sampler,
        /// Any other sampler: every use of it is a look-up the proof refuses.
        SamplerOther,
        Attribute(u8),
        /// A varying the fragment stage reads.
        VaryingIn(u8),
        /// Anything else the stage cannot write (a struct, an array, an
        /// integer uniform).
        Opaque,
    }

    /// A value: its expression, its float components (0: not a float
    /// vector, or not known), whether it is an integer constant or a matrix
    /// uniform, the nodes of its tree and the tree's depth. Not `Clone`: a
    /// copy is paid for ([`Cx::copy`]).
    struct Val {
        e: mp::Expr,
        w: u8,
        int: bool,
        mat: u8,
        n: u32,
        d: u16,
    }

    /// The stage cannot be expressed.
    struct No;
    type R<T> = Result<T, No>;

    fn has_fetch(e: &mp::Expr) -> bool {
        match e {
            mp::Expr::Attribute(..) | mp::Expr::Varying(_) | mp::Expr::Uniform(_) | mp::Expr::Const(_) => false,
            mp::Expr::Add(a, b) | mp::Expr::Mul(a, b) | mp::Expr::MatVec(a, b) => has_fetch(a) || has_fetch(b),
            mp::Expr::Swizzle(a, _) => has_fetch(a),
            mp::Expr::Construct(v) | mp::Expr::Other(_, v) => v.iter().any(has_fetch),
            mp::Expr::Texture2D { .. } => true,
        }
    }

    /// The value of an expression made of constants alone (sums, products,
    /// swizzles, constructors, `abs`), component by component; `None` for
    /// anything else. For a divisor (`Cx::arith`, with `pvr-chain-levels`);
    /// the tree is no deeper than [`MAX_DEPTH`].
    fn constant(e: &mp::Expr) -> Option<Vec<f64>> {
        let both = |a: &mp::Expr, b: &mp::Expr, f: fn(f64, f64) -> f64| -> Option<Vec<f64>> {
            let (a, b) = (constant(a)?, constant(b)?);
            match (a.len(), b.len()) {
                (x, y) if x == y => Some(a.iter().zip(&b).map(|(p, q)| f(*p, *q)).collect()),
                (1, _) => Some(b.iter().map(|q| f(a[0], *q)).collect()),
                (_, 1) => Some(a.iter().map(|p| f(*p, b[0])).collect()),
                _ => None,
            }
        };
        match e {
            mp::Expr::Const(c) => Some(c.clone()),
            mp::Expr::Add(a, b) => both(a, b, |p, q| p + q),
            mp::Expr::Mul(a, b) => both(a, b, |p, q| p * q),
            mp::Expr::Swizzle(a, idx) => {
                let a = constant(a)?;
                idx.iter().map(|&i| a.get(i).copied()).collect()
            }
            mp::Expr::Construct(v) => {
                let mut out = Vec::new();
                for p in v {
                    out.extend(constant(p)?);
                }
                Some(out)
            }
            mp::Expr::Other(label, v) if label == "abs" && v.len() == 1 => {
                Some(constant(&v[0])?.into_iter().map(f64::abs).collect())
            }
            _ => None,
        }
    }

    struct Cx<'t, 'a> {
        ast: &'t Ast<'a>,
        vertex: bool,
        globals: BTreeMap<&'a str, Global>,
        /// The variables the stage writes, with their values: locals, plain
        /// and const globals, the vertex stage's varyings, `gl_Position`,
        /// `gl_FragColor`.
        env: BTreeMap<&'a str, Val>,
        /// The float components each variable was declared with (0: another
        /// type).
        width: BTreeMap<&'a str, u8>,
        /// Every look-up made, in order: a look-up whose result reaches no
        /// output is still one.
        fetches: Vec<mp::Expr>,
        /// What `gl_FragData[i]` was assigned.
        data: Vec<mp::Expr>,
        /// Nodes the stage may still make ([`STAGE_NODES`]).
        left: u32,
        /// How deep in the text's own nesting [`Cx::expr`] is.
        nest: u32,
    }

    /// The float components of a type (0: not a float or a float vector).
    fn float_width(base: &BaseType<'_>) -> u8 {
        match base {
            BaseType::Float => 1,
            BaseType::Vec(n) => *n,
            _ => 0,
        }
    }

    impl<'t, 'a> Cx<'t, 'a> {
        /// Pay for `n` nodes before they are made.
        fn pay(&mut self, n: u32) -> R<()> {
            self.left = self.left.checked_sub(n).ok_or(No)?;
            Ok(())
        }

        /// A node made of `kids`, `own` nodes of its own and `steps` levels
        /// above the deepest of them: its node count and its depth, paid
        /// for and inside [`MAX_DEPTH`].
        fn grown<'v>(&mut self, kids: impl Iterator<Item = &'v Val> + Clone, own: u32, steps: u16) -> R<(u32, u16)> {
            let d = kids.clone().map(|k| k.d).max().unwrap_or(0).saturating_add(steps);
            if d > MAX_DEPTH {
                return Err(No);
            }
            self.pay(own)?;
            Ok((kids.map(|k| k.n).fold(own, u32::saturating_add), d))
        }

        /// Something the proof does not see through.
        fn other(&mut self, label: &str, args: Vec<Val>) -> R<Val> {
            let (n, d) = self.grown(args.iter(), 1, 1)?;
            Ok(Val {
                e: mp::Expr::Other(String::from(label), args.into_iter().map(|a| a.e).collect()),
                w: 0,
                int: false,
                mat: 0,
                n,
                d,
            })
        }

        fn konst(&mut self, v: f64) -> R<Val> {
            self.pay(1)?;
            Ok(Val { e: mp::Expr::Const(vec![v]), w: 1, int: false, mat: 0, n: 1, d: 1 })
        }

        fn unset(&mut self) -> R<Val> {
            self.other("unset", Vec::new())
        }

        /// A copy of the value the variable `name` holds, paid for (unset:
        /// it was never written).
        fn held(&mut self, name: &str) -> R<Val> {
            let Some(n) = self.env.get(name).map(|v| v.n) else {
                return self.unset();
            };
            self.pay(n)?;
            let v = &self.env[name];
            Ok(Val { e: v.e.clone(), w: v.w, int: v.int, mat: v.mat, n: v.n, d: v.d })
        }

        /// The value the variable `name` holds, taken out: the caller puts
        /// the next one in, or gives the stage up.
        fn taken(&mut self, name: &str) -> R<Val> {
            match self.env.remove(name) {
                Some(v) => Ok(v),
                None => self.unset(),
            }
        }

        /// A look-up of `sampler` the proof refuses (an explicit LOD of
        /// something it cannot see through).
        fn refused_fetch(&mut self, sampler: &str) -> R<Val> {
            self.pay(6)?; /* three nodes, kept twice */
            let opaque = || Box::new(mp::Expr::Other(String::from("sampler"), Vec::new()));
            let e = mp::Expr::Texture2D {
                sampler: String::from(sampler),
                coord: opaque(),
                bias: None,
                lod: Some(opaque()),
            };
            self.fetches.push(e.clone());
            Ok(Val { e, w: 0, int: false, mat: 0, n: 3, d: 2 })
        }

        fn ident(&mut self, name: &'a str) -> R<Val> {
            if self.env.contains_key(name) {
                return self.held(name);
            }
            let g = self.globals.get(name).copied();
            let e = match g {
                Some(Global::Uniform(_) | Global::Matrix(_)) => mp::Expr::Uniform(String::from(name)),
                Some(Global::Attribute(w)) => mp::Expr::Attribute(String::from(name), usize::from(w)),
                Some(Global::VaryingIn(_)) => mp::Expr::Varying(String::from(name)),
                Some(Global::Sampler | Global::SamplerOther) => return self.refused_fetch(name),
                Some(Global::Opaque) | None => return self.other(name, Vec::new()),
            };
            self.pay(1)?;
            let (w, mat) = match g {
                Some(Global::Uniform(w) | Global::Attribute(w) | Global::VaryingIn(w)) => (w, 0),
                Some(Global::Matrix(m)) => (0, m),
                _ => (0, 0),
            };
            Ok(Val { e, w, int: false, mat, n: 1, d: 1 })
        }

        /// `name` as the sampler of a look-up: a `sampler2D` uniform that no
        /// local hides.
        fn sampler_arg(&self, e: ExprId) -> Option<&'a str> {
            match *self.ast.expr(e) {
                Expr::Ident(name)
                    if !self.env.contains_key(name) && matches!(self.globals.get(name), Some(Global::Sampler)) =>
                {
                    Some(name)
                }
                _ => None,
            }
        }

        fn arith(&mut self, op: BinOp, a: Val, b: Val) -> R<Val> {
            let label = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                _ => "/",
            };
            if a.int || b.int {
                /* integer arithmetic is not the proof's */
                return self.other(label, vec![a, b]);
            }
            if a.mat != 0 || b.mat != 0 {
                /* a matrix uniform times a vector of its size */
                if op == BinOp::Mul && a.mat != 0 && b.mat == 0 && b.w == a.mat {
                    let w = b.w;
                    let (n, d) = self.grown([&a, &b].into_iter(), 1, 1)?;
                    return Ok(Val { e: mp::Expr::MatVec(Box::new(a.e), Box::new(b.e)), w, int: false, mat: 0, n, d });
                }
                return self.other(label, vec![a, b]);
            }
            let w = match (a.w, b.w) {
                (0, _) | (_, 0) => return self.other(label, vec![a, b]),
                (x, y) if x == y => x,
                (1, y) => y,
                (x, 1) => x,
                _ => return self.other(label, vec![a, b]),
            };
            /* a division by a constant that is not 0 is a scale */
            let divisor = match (op, &b.e) {
                (BinOp::Add | BinOp::Sub | BinOp::Mul, _) => None,
                (_, mp::Expr::Const(c)) => Some(c.clone()),
                (_, e) if cfg!(feature = "pvr-chain-levels") => constant(e),
                _ => None,
            };
            let inv = match (op, divisor) {
                (BinOp::Add | BinOp::Sub | BinOp::Mul, _) => None,
                (_, Some(c)) if c.iter().all(|x| *x != 0.0 && x.is_finite()) => {
                    Some(mp::Expr::Const(c.iter().map(|x| 1.0 / x).collect()))
                }
                _ => return self.other(label, vec![a, b]),
            };
            /* a difference is a sum with the right side times -1: two more
             * nodes and one more level */
            let (own, steps) = if op == BinOp::Sub { (3, 2) } else { (1, 1) };
            let (n, d) = self.grown([&a, &b].into_iter(), own, steps)?;
            let e = match op {
                BinOp::Add => mp::Expr::Add(Box::new(a.e), Box::new(b.e)),
                BinOp::Sub => {
                    let neg = mp::Expr::Mul(Box::new(mp::Expr::Const(vec![-1.0])), Box::new(b.e));
                    mp::Expr::Add(Box::new(a.e), Box::new(neg))
                }
                _ => mp::Expr::Mul(Box::new(a.e), Box::new(inv.unwrap_or(b.e))),
            };
            Ok(Val { e, w, int: false, mat: 0, n, d })
        }

        /// `vecN(args)` or `float(args)`.
        fn construct(&mut self, n: u8, args: Vec<Val>) -> R<Val> {
            /* an integer constant becomes the float it converts to */
            let args: Vec<Val> = args.into_iter().map(|a| Val { int: false, ..a }).collect();
            if args.iter().any(|a| a.w == 0) {
                return self.other("vec", args);
            }
            let total: u32 = args.iter().map(|a| u32::from(a.w)).sum();
            if args.len() == 1 && args[0].w == 1 {
                /* one scalar fills every component: the argument and a
                 * copy of it for each of the others */
                let copies = args[0].n.saturating_mul(u32::from(n.saturating_sub(1)));
                let (nodes, d) = self.grown(args.iter(), copies.saturating_add(1), 1)?;
                let e = mp::Expr::Construct(vec![args[0].e.clone(); usize::from(n)]);
                return Ok(Val { e, w: n, int: false, mat: 0, n: nodes, d });
            }
            if args.len() == 1 && args[0].w > n {
                /* a longer vector gives its first components */
                let (nodes, d) = self.grown(args.iter(), 1, 1)?;
                let a = args.into_iter().next().ok_or(No)?;
                let e = mp::Expr::Swizzle(Box::new(a.e), (0..usize::from(n)).collect());
                return Ok(Val { e, w: n, int: false, mat: 0, n: nodes, d });
            }
            if total == u32::from(n) {
                let (nodes, d) = self.grown(args.iter(), 1, 1)?;
                let e = mp::Expr::Construct(args.into_iter().map(|a| a.e).collect());
                return Ok(Val { e, w: n, int: false, mat: 0, n: nodes, d });
            }
            self.other("vec", args)
        }

        fn call(&mut self, name: &'a str, ids: &[ExprId]) -> R<Val> {
            /* the two look-ups the proof knows */
            if (name == "texture2D" && (ids.len() == 2 || ids.len() == 3)) || (name == "texture2DLod" && ids.len() == 3)
            {
                if let Some(sampler) = self.sampler_arg(ids[0]) {
                    let coord = self.expr(ids[1])?;
                    let third = match ids.get(2) {
                        Some(&e) => Some(self.expr(e)?),
                        None => None,
                    };
                    let (n, d) = self.grown(core::iter::once(&coord).chain(third.iter()), 1, 1)?;
                    self.pay(n)?; /* kept twice: the value, and the list of look-ups */
                    let third = third.map(|t| Box::new(t.e));
                    let (bias, lod) = if name == "texture2D" { (third, None) } else { (None, third) };
                    let e = mp::Expr::Texture2D { sampler: String::from(sampler), coord: Box::new(coord.e), bias, lod };
                    self.fetches.push(e.clone());
                    return Ok(Val { e, w: 4, int: false, mat: 0, n, d });
                }
            }
            /* a sampler among the arguments becomes a refused look-up */
            let mut args = Vec::with_capacity(ids.len());
            for &e in ids {
                args.push(self.expr(e)?);
            }
            /* GLSL's abs of a float value, component by component: the one
             * function the level bound sees through, under this label and
             * with one argument (`lod_bound.rs`; no other function can have
             * the name: a stage that declares one is not expressed) */
            if cfg!(feature = "pvr-chain-levels")
                && name == "abs"
                && args.len() == 1
                && args[0].w != 0
                && !args[0].int
                && args[0].mat == 0
            {
                let w = args[0].w;
                let (n, d) = self.grown(args.iter(), 1, 1)?;
                let e = mp::Expr::Other(String::from("abs"), args.into_iter().map(|a| a.e).collect());
                return Ok(Val { e, w, int: false, mat: 0, n, d });
            }
            match name {
                "float" => self.construct(1, args),
                "vec2" => self.construct(2, args),
                "vec3" => self.construct(3, args),
                "vec4" => self.construct(4, args),
                _ => self.other(name, args),
            }
        }

        /// The value of the expression `id`. What nests in the text costs
        /// a call each, so it is counted (the parser bounds it too,
        /// `parser::MAX_NEST`); a chain of binary operators down the left
        /// side costs none ([`Cx::chain`]).
        fn expr(&mut self, id: ExprId) -> R<Val> {
            if self.nest >= u32::from(MAX_DEPTH) {
                return Err(No);
            }
            self.nest += 1;
            let v = self.chain(id);
            self.nest -= 1;
            v
        }

        /// `id` with the binary operators down its left side taken in a
        /// loop, from the lowest up (`Ast::spine`): the grammar nests
        /// `a + b + c + ...` to the left without a limit. The value's depth
        /// ends a chain that is too long ([`MAX_DEPTH`]).
        fn chain(&mut self, id: ExprId) -> R<Val> {
            let ast = self.ast;
            let mut spine = ast.spine(id, |_| true);
            let mut left: Option<Val> = None;
            while let Some(x) = spine.next(ast) {
                let Expr::Binary(op, a, b) = *ast.expr(x) else {
                    return Err(No);
                };
                let a = match left.take() {
                    Some(v) => v,
                    None => self.expr(a)?,
                };
                let b = self.expr(b)?;
                left = Some(self.binary(op, a, b)?);
            }
            match left {
                Some(v) => Ok(v),
                None => self.leaf(id),
            }
        }

        fn binary(&mut self, op: BinOp, a: Val, b: Val) -> R<Val> {
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => self.arith(op, a, b),
                /* the right side runs for some fragments only */
                BinOp::AndAnd | BinOp::OrOr | BinOp::XorXor if has_fetch(&a.e) || has_fetch(&b.e) => Err(No),
                _ => self.other("binary", vec![a, b]),
            }
        }

        /// An expression that is not a binary operator.
        fn leaf(&mut self, id: ExprId) -> R<Val> {
            match *self.ast.expr(id) {
                Expr::IntLit(v) => Ok(Val { int: true, ..self.konst(f64::from(v))? }),
                Expr::FloatLit(f) => self.konst(f64::from(f)),
                Expr::UintLit(_) | Expr::BoolLit(_) => self.other("literal", Vec::new()),
                Expr::Ident(name) => self.ident(name),
                Expr::Unary(op, x) => {
                    let x = self.expr(x)?;
                    match op {
                        UnOp::Plus => Ok(x),
                        UnOp::Minus if x.int => match &x.e {
                            mp::Expr::Const(c) => Ok(Val { int: true, ..self.konst(-c[0])? }),
                            _ => self.other("-", vec![x]),
                        },
                        UnOp::Minus if x.w != 0 => {
                            let w = x.w;
                            let (n, d) = self.grown(core::iter::once(&x), 2, 1)?;
                            let e = mp::Expr::Mul(Box::new(mp::Expr::Const(vec![-1.0])), Box::new(x.e));
                            Ok(Val { e, w, int: false, mat: 0, n, d })
                        }
                        UnOp::Minus | UnOp::Not | UnOp::BitNot => self.other("unary", vec![x]),
                        /* a write inside an expression */
                        UnOp::PreInc | UnOp::PreDec | UnOp::PostInc | UnOp::PostDec => Err(No),
                    }
                }
                /* not reached: `chain` takes every one */
                Expr::Binary(..) => Err(No),
                Expr::Select(c, t, f) => {
                    let (c, t, f) = (self.expr(c)?, self.expr(t)?, self.expr(f)?);
                    if has_fetch(&c.e) || has_fetch(&t.e) || has_fetch(&f.e) {
                        return Err(No);
                    }
                    self.other("?:", vec![c, t, f])
                }
                Expr::Index(a, i) => {
                    let (a, i) = (self.expr(a)?, self.expr(i)?);
                    self.other("[]", vec![a, i])
                }
                Expr::Field(x, name) => {
                    let x = self.expr(x)?;
                    let sets = ["xyzw", "rgba", "stpq"];
                    let idx: Option<Vec<usize>> = sets
                        .iter()
                        .find(|s| name.chars().all(|c| s.contains(c)))
                        .and_then(|s| name.chars().map(|c| s.find(c)).collect());
                    match idx {
                        Some(idx)
                            if x.w != 0
                                && !x.int
                                && (1..=4).contains(&idx.len())
                                && idx.iter().all(|&i| i < usize::from(x.w)) =>
                        {
                            let w = idx.len() as u8;
                            let (n, d) = self.grown(core::iter::once(&x), 1, 1)?;
                            Ok(Val { e: mp::Expr::Swizzle(Box::new(x.e), idx), w, int: false, mat: 0, n, d })
                        }
                        _ => self.other("field", vec![x]),
                    }
                }
                Expr::Call { name, args } => {
                    let ids: Vec<ExprId> = self.ast.expr_ids[args.indices()].to_vec();
                    self.call(name, &ids)
                }
                Expr::ArrayCtor { args, .. } => {
                    let ids: Vec<ExprId> = self.ast.expr_ids[args.indices()].to_vec();
                    let mut vals = Vec::with_capacity(ids.len());
                    for e in ids {
                        vals.push(self.expr(e)?);
                    }
                    self.other("array", vals)
                }
                Expr::Length(x) => {
                    let x = self.expr(x)?;
                    self.other("length", vec![x])
                }
                /* a write inside an expression, or two in one statement */
                Expr::Assign(..) | Expr::Comma(..) => Err(No),
            }
        }

        /// `v` as the value of a variable declared with `w` float
        /// components (0: another type).
        fn stored(&mut self, w: u8, v: Val) -> R<Val> {
            /* a float value of the declared width, or an integer constant
             * in an integer variable */
            if (w != 0 && v.w == w && !v.int && v.mat == 0) || (w == 0 && v.int) {
                Ok(v)
            } else {
                self.other("stored", vec![v])
            }
        }

        fn declare(&mut self, d: &Decl<'a>) -> R<()> {
            match *d {
                Decl::Var { ty, name, init, .. } => {
                    let w = if ty.is_array() { 0 } else { float_width(&ty.base) };
                    let v = match init {
                        Some(e) => {
                            let v = self.expr(e)?;
                            self.stored(w, v)?
                        }
                        None => self.unset()?,
                    };
                    self.width.insert(name, w);
                    self.env.insert(name, v);
                    Ok(())
                }
                Decl::Precision { .. } | Decl::Invariant { .. } => Ok(()),
                Decl::Struct { .. } | Decl::Function { .. } => Err(No),
            }
        }

        fn assign(&mut self, op: Option<BinOp>, lhs: ExprId, rhs: ExprId) -> R<()> {
            let r = self.expr(rhs)?;
            match *self.ast.expr(lhs) {
                Expr::Ident(name) => {
                    if self.globals.contains_key(name) && !self.env.contains_key(name) {
                        return Err(No); /* a write to something the stage cannot write */
                    }
                    let v = match op {
                        None => r,
                        Some(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)) => {
                            let old = self.taken(name)?;
                            self.arith(op, old, r)?
                        }
                        Some(_) => return Err(No),
                    };
                    let w = match self.width.get(name) {
                        Some(&w) => w,
                        /* a built-in the stage writes */
                        None if name == "gl_Position" || name == "gl_FragColor" => 4,
                        None => 0,
                    };
                    let v = self.stored(w, v)?;
                    self.env.insert(name, v);
                    Ok(())
                }
                /* some components of a variable: the rest stay */
                Expr::Field(x, _) => match *self.ast.expr(x) {
                    Expr::Ident(name) if !self.globals.contains_key(name) || self.env.contains_key(name) => {
                        let old = self.taken(name)?;
                        let v = self.other("partial", vec![old, r])?;
                        self.env.insert(name, v);
                        Ok(())
                    }
                    _ => Err(No),
                },
                Expr::Index(x, _) => match *self.ast.expr(x) {
                    Expr::Ident("gl_FragData") if !self.vertex => {
                        self.data.push(r.e);
                        Ok(())
                    }
                    _ => Err(No),
                },
                _ => Err(No),
            }
        }

        fn statement(&mut self, s: &Stmt) -> R<()> {
            match *s {
                Stmt::Expr(None) => Ok(()),
                Stmt::Expr(Some(e)) => match *self.ast.expr(e) {
                    Expr::Assign(op, lhs, rhs) => self.assign(op, lhs, rhs),
                    /* a value nobody keeps: its look-ups are noted */
                    _ => self.expr(e).map(|_| ()),
                },
                Stmt::Decl(r) => {
                    let decls: Vec<Decl<'a>> = self.ast.decls_of(r).copied().collect();
                    decls.iter().try_for_each(|d| self.declare(d))
                }
                _ => Err(No),
            }
        }
    }

    /// One stage's text as the proof's expressions.
    pub fn stage(text: &[u8], vertex: bool) -> Option<Stage> {
        let text = core::str::from_utf8(text).ok()?.trim_end_matches('\0');
        let mut scratch = vec![0u8; SCRATCH];
        let arena = Arena::new(&mut scratch);
        let pre = pp::preprocess(&arena, text).ok()?;
        /* every name a node copies is one of these tokens' texts (a macro's
         * expansion included): none longer than MAX_NAME bounds the bytes
         * of the copies, as STAGE_NODES bounds their number */
        if pre.tokens.iter().any(|t| t.kind == Tok::Ident && t.text.len() > MAX_NAME) {
            return None;
        }
        let ast = parser::parse(&arena, pre.tokens).ok()?;
        if ast.es3 {
            return None;
        }
        let mut cx = Cx {
            ast: &ast,
            vertex,
            globals: BTreeMap::new(),
            env: BTreeMap::new(),
            width: BTreeMap::new(),
            fetches: Vec::new(),
            data: Vec::new(),
            left: STAGE_NODES,
            nest: 0,
        };
        let mut varyings: Vec<&str> = Vec::new();
        let mut body = None;
        for d in ast.top_level() {
            match *d {
                Decl::Var { storage, ty, name, .. } => {
                    let w = if ty.is_array() { 0 } else { float_width(&ty.base) };
                    let global = |g: Global| if w == 0 { Global::Opaque } else { g };
                    match storage {
                        StorageQualifier::Uniform => {
                            let g = match ty.base {
                                BaseType::Sampler(s)
                                    if !ty.is_array()
                                        && s.dim == SamplerDim::D2
                                        && s.ret == SamplerRet::Float
                                        && !s.shadow =>
                                {
                                    Global::Sampler
                                }
                                BaseType::Sampler(_) => Global::SamplerOther,
                                BaseType::Mat(c, r) if !ty.is_array() && c == r => Global::Matrix(c),
                                _ => global(Global::Uniform(w)),
                            };
                            cx.globals.insert(name, g);
                        }
                        StorageQualifier::Attribute if vertex => {
                            cx.globals.insert(name, global(Global::Attribute(w)));
                        }
                        StorageQualifier::Varying if vertex => {
                            /* the vertex stage writes it */
                            if varyings.contains(&name) {
                                return None;
                            }
                            cx.width.insert(name, w);
                            let unset = cx.unset().ok()?;
                            cx.env.insert(name, unset);
                            varyings.push(name);
                        }
                        StorageQualifier::Varying => {
                            cx.globals.insert(name, global(Global::VaryingIn(w)));
                        }
                        StorageQualifier::None | StorageQualifier::Const => cx.declare(d).ok()?,
                        _ => return None,
                    }
                }
                Decl::Precision { .. } | Decl::Invariant { .. } => {}
                Decl::Function { name: "main", body: Some(b), .. } if body.is_none() => body = Some(b),
                Decl::Function { .. } | Decl::Struct { .. } => return None,
            }
        }
        let Stmt::Block(r) = *ast.stmt(body?) else {
            return None;
        };
        let stmts: Vec<Stmt> = ast.stmts_of(r).copied().collect();
        for s in &stmts {
            cx.statement(s).ok()?;
        }
        /* the results are the variables' values themselves, and the
         * look-ups: every node of them was paid for */
        let Cx { mut env, fetches, data, .. } = cx;
        let mut value = |name: &str| env.remove(name).map(|v| v.e);
        if vertex {
            let mut out: Vec<(String, mp::Expr)> =
                varyings.iter().filter_map(|n| value(n).map(|e| (String::from(*n), e))).collect();
            /* a look-up that reaches no varying is still a look-up */
            out.extend(fetches.into_iter().enumerate().map(|(i, e)| (format!("#fetch{i}"), e)));
            Some(Stage { varyings: out, position: value("gl_Position"), outputs: Vec::new() })
        } else {
            let mut outputs: Vec<mp::Expr> = value("gl_FragColor").into_iter().collect();
            outputs.extend(data);
            outputs.extend(fetches);
            Some(Stage { varyings: Vec::new(), position: None, outputs })
        }
    }
}

/* ---- the last resort: the levels on the CPU --------------------------------- */

/// Levels 1.. of the chain `lv` of the RGBA8 texture `t`, filtered on the
/// CPU from level 0 as the storage holds it now, each from the level above
/// with a bilinear look-up at the texel's centre (the GPU chain's filter,
/// in integers; a 2x2 box where a level halves exactly). For a pending
/// chain whose level 0 is about to be rendered again when the transfer
/// queue no longer takes chains. False without a CPU view of the storage.
///
/// The caller has waited for every kick submitted, so the storage holds
/// level 0, and nothing else reads or writes it during the call. `lv` is
/// the layout of the chain glGenerateMipmap was given for `t`, whose storage
/// holds every level of it (`YakoglBackend::generate_mipmap`'s contract,
/// the one the blits and the render kicks write the levels under; the
/// binding's own `bytes` is level 0's alone) and is still the texture's: a
/// release drops the chain ([`released`]).
pub fn filter_cpu(t: &GlesTextureBind, lv: &[Level]) -> bool {
    const BPP: usize = 4;
    if lv.is_empty() || t.cpu.is_null() || lv.iter().any(|l| l.w == 0 || l.h == 0 || l.pitch < l.w) {
        return false;
    }
    /* to the last texel of the level that ends last */
    let bytes = lv
        .iter()
        .map(|l| l.off as usize + ((l.h as usize - 1) * l.pitch as usize + l.w as usize) * BPP)
        .max()
        .unwrap_or(0);
    // SAFETY: the storage's CPU view holds the chain's levels (`bytes`, to
    // the last texel of the level that ends last: the caller's contract),
    // and nothing else touches it during this call.
    let mem = unsafe {
        osal::cache_invd(t.cpu as *mut core::ffi::c_void, bytes);
        core::slice::from_raw_parts_mut(t.cpu as *mut u8, bytes)
    };
    /* the position of dst texel `i` in the source, in 1/256 texels */
    let at = |i: u32, src: u32, dst: u32| -> (usize, usize, u32) {
        let num = (2 * u64::from(i) + 1) * u64::from(src);
        let den = 2 * u64::from(dst);
        let fx = (num.saturating_sub(u64::from(dst)) * 256 / den) as u32;
        let i0 = (fx >> 8).min(src - 1);
        ((i0 as usize), ((i0 + 1).min(src - 1) as usize), fx & 255)
    };
    for pair in lv.windows(2) {
        let (s, d) = (pair[0], pair[1]);
        for y in 0..d.h {
            let (y0, y1, fy) = at(y, s.h, d.h);
            for x in 0..d.w {
                let (x0, x1, fx) = at(x, s.w, d.w);
                let at = |xx: usize, yy: usize| s.off as usize + (yy * s.pitch as usize + xx) * BPP;
                let (a, b, c0, e) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
                for c in 0..BPP {
                    let texel = |i: usize| u32::from(mem[i + c]);
                    let top = texel(a) * (256 - fx) + texel(b) * fx;
                    let bottom = texel(c0) * (256 - fx) + texel(e) * fx;
                    let v = (top * (256 - fy) + bottom * fy + (1 << 15)) >> 16;
                    mem[d.off as usize + (y as usize * d.pitch as usize + x as usize) * BPP + c] = v as u8;
                }
            }
        }
    }
    // SAFETY: the same view.
    unsafe { osal::cache_flush(t.cpu as *mut core::ffi::c_void, bytes) };
    true
}
