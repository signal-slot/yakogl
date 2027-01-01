// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap drawn by the GPU on arch 10 (CSF, Valhall): each level
//! above 0 of a 2D RGBA8 chain is one frame of one quad that samples the
//! level above, into the GL core's own storage.
//!
//! The GL core box-filters a chain on the CPU (gl/texture.rs
//! glGenerateMipmap) unless the backend makes it
//! (`YakoglBackend::generate_mipmap`). Without this entry the call waited
//! for the GPU and read the whole chain from non-cacheable memory, which
//! glmark2's terrain does five times a frame and refract once: most of
//! those frames' CPU time on the NanoPC-T6 (issue #34069's sessions).
//!
//! A level's pass is an ordinary draw through [`record_in`], the path of a
//! render to a texture: a frame whose colour target is the level, at its
//! address in the chain and the chain's one row pitch ([`level_at`], the
//! layout the texture unit reads in place), opened by a whole clear so that
//! nothing is preloaded, holding one quad of [`MIP_VS`] and [`MIP_FS`] (our
//! online compiler's, built at init as the clear program is) with the level
//! above bound as a one-level LINEAR, CLAMP_TO_EDGE texture. The quad's
//! texture coordinate is the texel centre of the level drawn, so the sample
//! is the 2x2 box average where the level is half the one above (every
//! level of a power-of-two chain) and the bilinear sample between the
//! nearest four on a NPOT chain's odd steps (glmark2's 800x600 terrain:
//! 75 -> 37, 25 -> 12). That is the filter Mesa's Mali driver uses (st/mesa
//! `st_generate_mipmap` -> `util_gen_mipmap`: one PIPE_TEX_FILTER_LINEAR
//! blit a level, from the level above). Where a level is half the one above
//! it is the GL core's CPU box, to the rounding of a tie; on the odd steps
//! the CPU filter is a truncating box and this is the GPU's sample, as the
//! PowerVR's and the GC7000's chains are (gl/texture.rs
//! `mip_step_gpu_sample`; ES 3.0.6 3.8.9 leaves the filter open). The
//! channel order in memory does not matter to it: the level is read and
//! written R,G,B,A, which puts every byte where it was read from.
//!
//! Order. The frame open at the call (the one that rendered level 0, or
//! any other) is ended into its slot's stream and held, not submitted
//! ([`MaliState::hold`], [`Held`]); each level's frame goes on in the same
//! stream, behind the batch end of the frame before it, which cleans the
//! caches that frame's writes went through and invalidates the texture
//! caches the next one's reads go through: what a render to a texture
//! followed by a draw that samples it gets across two kicks, and what a 4x
//! frame's resolve gets in one ([`frame::resolve_frame`]). The stream is
//! then submitted: one kick holds the draws that wrote level 0 and the
//! whole chain, in that order, and a later draw that samples the texture is
//! in a later kick. Nothing is waited for, and no frame slot is taken for
//! the chain. A level that does not fit what is left of the stream's slot
//! submits the stream and goes on in the next slot.
//!
//! The answer is 1 (`MipChain::Whole`): the levels are in the storage, so
//! what the GL core asks back before it touches them on the CPU is a wait
//! for the chain's kick ([`mali_return_mipmap_chain`]).
//!
//! What this path does not take is left to the GL core's CPU filter, as
//! before, each cause by name ([`REFUSALS`]), counted ([`mip_chains`],
//! [`mali_backend_mip_chains`]) and logged when its count reaches a power of
//! two, so a board run tells which path ran.
//!
//! BOARD-UNVERIFIED: host-tested (tests/mali_generate_mipmap.rs); the
//! NanoPC-T6 run is plan #634's item t6-mip-run.

use super::*;
use crate::backend::{GlesDrawTarget, GlesTextureBind};
use core::sync::atomic::AtomicU32;

/// The quad's vertex shader: the position passes through, and the texture
/// coordinate is the position's place in the target, (0, 0) at its first
/// texel's corner. highp: a texel centre of a 2048-wide level is not a
/// mediump (fp16) value.
pub const MIP_VS: &[u8] = b"attribute vec4 a_pos;\nvarying highp vec2 v_uv;\n\
    void main() { gl_Position = a_pos; v_uv = a_pos.xy * 0.5 + 0.5; }\n\0";
/// The quad's fragment shader: one look-up of the level above.
pub const MIP_FS: &[u8] = b"precision highp float;\nuniform sampler2D u_tex;\nvarying highp vec2 v_uv;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n\0";

/// Not an RGBA8 chain (the GL core offers no other; an RGB565 or RGB888
/// texture is RGBA8 storage on this back end and is taken).
pub const NOT_RGBA8: &str = "not RGBA8 storage";
/// A cube map, an array or a 3D texture.
pub const NOT_2D: &str = "not a 2D texture";
/// Fewer than two levels, more than a texture descriptor holds, a size of
/// 0, or rows narrower than the image.
pub const NOT_A_CHAIN: &str = "a chain this back end does not lay out";
/// Rows or a base that are not whole 64 bytes: an imported image, which a
/// draw samples through a copy ([`needs_copy`]) and no frame renders into.
pub const NOT_ALIGNED: &str = "a row pitch or an address off 64 bytes";
/// [`MIP_VS`] and [`MIP_FS`] did not build at init (its line says why).
pub const NO_PROGRAM: &str = "no mipmap program";
/// An arch-7 GPU (the job manager's path draws no chain). Its table has no
/// entry ([`jm_table`]), so only a table that kept arch 10's entry on such a
/// GPU reaches this.
pub const NOT_ARCH10: &str = "not an arch 10 GPU";
/// [`record_in`] refused a level's frame or quad, or its frame did not end;
/// the levels recorded before it were submitted and waited for.
pub const LEVEL_REFUSED: &str = "a level's draw was refused";
/// The stream that holds the chain did not submit.
pub const NOT_SUBMITTED: &str = "the chain's kick did not submit";

/// Every cause [`mali_generate_mipmap`] leaves a chain to the CPU for, in
/// the order of [`refusals`]' counts.
pub const REFUSALS: [&str; 8] =
    [NOT_RGBA8, NOT_2D, NOT_A_CHAIN, NOT_ALIGNED, NO_PROGRAM, NOT_ARCH10, LEVEL_REFUSED, NOT_SUBMITTED];

/// Chains drawn by the GPU since the back end started.
static MADE: AtomicU32 = AtomicU32::new(0);
/// Chains left to the CPU, by cause ([`REFUSALS`]).
static REFUSED: [AtomicU32; REFUSALS.len()] = [const { AtomicU32::new(0) }; REFUSALS.len()];

/// glGenerateMipmap calls this back end answered since it started: the
/// chains the GPU drew, and those left to the GL core's CPU filter.
pub fn mip_chains() -> (u32, u32) {
    (MADE.load(Ordering::Relaxed), REFUSED.iter().map(|c| c.load(Ordering::Relaxed)).sum())
}

/// The chains left to the CPU by cause, in [`REFUSALS`]' order.
pub fn refusals() -> [u32; REFUSALS.len()] {
    core::array::from_fn(|k| REFUSED[k].load(Ordering::Relaxed))
}

/// [`mip_chains`] for a harness's record (the GC7000's
/// `gc_backend_mip_chains`).
///
/// # Safety
/// `made` and `refused` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn mali_backend_mip_chains(made: *mut u32, refused: *mut u32) {
    let (m, r) = mip_chains();
    // SAFETY: null or valid, per the contract above.
    unsafe {
        if !made.is_null() {
            *made = m;
        }
        if !refused.is_null() {
            *refused = r;
        }
    }
}

/// Forget the counts ([`release`]: the back end stopped).
pub(super) fn reset() {
    MADE.store(0, Ordering::Relaxed);
    for c in &REFUSED {
        c.store(0, Ordering::Relaxed);
    }
}

/// Compile and link the quad's program through the shader back end, as the
/// clear program ([`build_clear_program`]), and say once what happened. The
/// fragment stage must read exactly one sampler: the draw binds the level
/// above to its binding.
pub(super) fn build_program() -> ClearProgram {
    let mut log = [0 as core::ffi::c_char; 256];
    let one_sampler = |fs: &ShcShader| match MaliShader::of(fs) {
        Some(r) if r.arch7.is_none() && (r.samplers.len() == 1 || r.samplers.is_empty() && r.sampler.is_some()) => {
            Ok(())
        }
        _ => Err("the fragment shader does not read one sampler"),
    };
    match compile_quad_program(MIP_VS, MIP_FS, one_sampler, &mut log) {
        Ok(p) => {
            glog!("mali: mipmap program built: {} + {} bytes of code", 4 * p.vs.usc_dw, 4 * p.fs.usc_dw);
            p
        }
        Err(what) => {
            glog!("mali: mipmap program did not build: {}: {}", what, log_text(&log));
            NO_CLEAR_PROGRAM
        }
    }
}

/// One level of the chain in the storage: its address, its extent and the
/// bytes its rows span.
#[derive(Clone, Copy)]
struct Level {
    gpu: u64,
    w: u32,
    h: u32,
    bytes: u32,
}

/// The draw of level `dst` from level `src`, rows `stride` texels apart: a
/// RGBA8888 target at the level's address and the chain's pitch, started by
/// a whole clear (no preload of what the level held), one quad over it with
/// no depth, stencil, blend or cull and every channel written, `src` bound
/// to the program's sampler as a one-level LINEAR, CLAMP_TO_EDGE 2D texture.
/// It points at `p` and `vertices`.
fn level_draw(p: &ClearProgram, vertices: &[[f32; 4]; 6], stride: u32, src: &Level, dst: &Level) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    (d.target_gpu, d.target_w, d.target_h, d.target_format) = (dst.gpu, dst.w, dst.h, backend::GLES_SURF_RGBA8888);
    /* the sampled alpha, as the CPU filter averages it */
    d.target_alpha_bits = 8;
    d.target_pitch = stride;
    d.targets[0] =
        GlesDrawTarget { gpu: dst.gpu, w: dst.w, h: dst.h, format: backend::GLES_SURF_RGBA8888, out_shift: 0 };
    (d.num_targets, d.samples) = (1, 1);
    (d.do_clear, d.clear_rgba) = (true, [0.0; 4]);
    d.prim = backend::GLES_PRIM_TRIANGLES;
    (d.index_count, d.instance_count) = (6, 1);
    (d.vs, d.fs) = (&p.vs, &p.fs);
    d.attribs[0] = GlesAttrib {
        vi_reg: p.location,
        components: 4,
        format: GLES_ATTRIBF_FLOAT32,
        stride: 16,
        cpu: vertices.as_ptr() as *const c_void,
        cpu_bytes: core::mem::size_of_val(vertices) as u32,
        ..GlesAttrib::ZERO
    };
    d.num_attribs = 1;
    let unit = sampler_bindings(&d, false).first().copied().unwrap_or(0);
    d.textures[0] = GlesTextureBind {
        unit,
        format: backend::GLES_TEXFMT_RGBA8,
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: src.gpu,
        width: src.w,
        height: src.h,
        stride_texels: stride,
        bytes: src.bytes,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 0,
        mip_levels: 1,
        wrap_s: backend::GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: backend::GLES_WRAP_CLAMP_TO_EDGE,
        ..GlesTextureBind::ZERO
    };
    d.num_textures = 1;
    d.viewport = [0, 0, dst.w as i32, dst.h as i32];
    d.depth_range = [0.0, 1.0];
    d.depth_func = backend::GLES_CMP_ALWAYS;
    d.cull = backend::GLES_CULL_NONE;
    (d.color_write, d.color_mask) = (true, 0xf);
    d.line_width = 1.0;
    d
}

/// Forget the frame a refused level opened (cleared, no draw): the stream
/// it would have gone on in is as the frames held left it.
fn abandon_open(g: &mut MaliState) {
    if g.open.take().is_some() {
        frame_open_to_osal(g.held.is_some());
    }
}

/// Submit what the stream holds, with nothing held after it.
fn submit_stream(g: &mut MaliState) -> i32 {
    g.hold = false;
    end_open(g)
}

/// Record level `dst` from `src` as the next frame of the held stream, and
/// end it into the stream.
fn record_level(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    record_in(g, d)?;
    match end_open(g) {
        0 => Ok(()),
        rc => Err(Fail::Errno(rc)),
    }
}

/// [`mali_generate_mipmap`]: the chain, or why it is left to the GL core.
fn chain(g: &mut MaliState, t: &GlesTextureBind, levels: u32) -> Result<(), &'static str> {
    if g.jm.is_some() {
        return Err(NOT_ARCH10);
    }
    if t.format != backend::GLES_TEXFMT_RGBA8 {
        return Err(NOT_RGBA8);
    }
    if t.type_ != backend::GLES_TEXTYPE_2D || t.layers > 1 {
        return Err(NOT_2D);
    }
    let sized = t.width != 0 && t.height != 0 && t.stride_texels >= t.width;
    if levels < 2 || levels as usize > frame::MAX_TEXTURE_LEVELS || !sized {
        return Err(NOT_A_CHAIN);
    }
    let f = texel_format(t.format).ok_or(NOT_RGBA8)?;
    let mut lv = [Level { gpu: 0, w: 0, h: 0, bytes: 0 }; frame::MAX_TEXTURE_LEVELS];
    for (l, out) in lv.iter_mut().enumerate().take(levels as usize) {
        let a = level_at(t, &f, l as u32).ok_or(NOT_A_CHAIN)?;
        let bytes = a.pitch.checked_mul(a.rows).and_then(|b| u32::try_from(b).ok()).ok_or(NOT_A_CHAIN)?;
        let gpu = t.base_gpu + a.off as u64;
        if !a.pitch.is_multiple_of(TEXTURE_ROW_ALIGN as usize) || !gpu.is_multiple_of(64) || t.base_gpu == 0 {
            return Err(NOT_ALIGNED);
        }
        *out = Level { gpu, w: (t.width >> l).max(1), h: a.rows as u32, bytes };
    }
    let p = g.mip_program;
    if !p.built {
        return Err(NO_PROGRAM);
    }
    /* the frame open now ends into its stream and stays there: the levels
     * go on behind it (the module's note) */
    g.hold = true;
    /* a frame that cannot be ended is lost here as it would be at the next
     * flush (counted, [`FRAME_LOST`]); the chain is then that of the level
     * 0 the storage holds, as the CPU filter's would be */
    let _ = end_open(g);
    let vertices = clear_quad_vertices(0.5);
    for l in 1..levels as usize {
        let d = level_draw(&p, &vertices, t.stride_texels, &lv[l - 1], &lv[l]);
        let mut r = record_level(g, &d);
        /* what is left of the stream's slot does not hold the level: the
         * stream goes out as it is, and the level opens the next slot */
        if matches!(&r, Err(Fail::Frame(e)) if no_room(e)) && g.held.is_some() {
            abandon_open(g);
            if submit_stream(g) != 0 {
                let _ = wait_all(g);
                return Err(NOT_SUBMITTED);
            }
            g.hold = true;
            r = record_level(g, &d);
        }
        if r.is_err() {
            abandon_open(g);
            /* the levels recorded so far go out, and the CPU filter is
             * about to rewrite them: they are waited for first */
            let _ = submit_stream(g);
            let _ = wait_all(g);
            return Err(LEVEL_REFUSED);
        }
    }
    let kick = kick_order::next(g.kicks);
    if submit_stream(g) != 0 {
        let _ = wait_all(g);
        return Err(NOT_SUBMITTED);
    }
    g.mip_kick = kick;
    Ok(())
}

/// glGenerateMipmap on the 2D texture `b` describes, whose storage holds a
/// chain of `levels` levels (`YakoglBackend::generate_mipmap`): a 2D RGBA8
/// chain the texture unit reads in place gets its levels 1.. drawn by the
/// GPU, in the kick of the frame open at the call ([`chain`]; nothing is
/// waited for), and the answer is 1: the GL core filters nothing. 0 -- the
/// GL core's CPU filter, as before -- for anything else ([`REFUSALS`]), each
/// cause counted and logged when its count reaches a power of two; after a
/// level's draw or the kick was refused, the kicks submitted so far are
/// waited for first, since the CPU filter rewrites their levels. 0 without a
/// count from a back end that is not running.
///
/// # Safety
/// `b` is null or points at a binding that outlives the call.
pub unsafe extern "C" fn mali_generate_mipmap(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: the caller's contract.
    let Some(t) = (unsafe { b.as_ref() }) else { return 0 };
    // SAFETY: as in `mali_init`.
    let g = unsafe { STATE.get() };
    if !g.up {
        return 0;
    }
    match chain(g, t, levels) {
        Ok(()) => {
            let n = MADE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            if n.is_power_of_two() {
                glog!(
                    "mali: mipmap chains drawn by the GPU: {} (the last: {} levels of {}x{}, in kick {})",
                    n,
                    levels,
                    t.width,
                    t.height,
                    g.mip_kick
                );
            }
            1
        }
        Err(why) => {
            let k = REFUSALS.iter().position(|r| *r == why).unwrap_or(0);
            let n = REFUSED[k].fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            if n.is_power_of_two() {
                glog!(
                    "mali: mipmap chains left to the CPU filter: {} for '{}' (the last: {} levels of {}x{}, format {}, type {})",
                    n,
                    why,
                    levels,
                    t.width,
                    t.height,
                    t.format,
                    t.type_
                );
            }
            0
        }
    }
}

/// The GL core is about to read or write the texels of a texture whose last
/// glGenerateMipmap this backend made (`YakoglBackend::return_mipmap_chain`):
/// the levels are in the storage already, written by the chain's kick, so
/// the wait for the newest chain's kick is all there is ([`mali_wait_kick`]:
/// the kicks complete in order, so it covers every chain before it; a kick
/// whose slot was taken again was waited for then).
///
/// # Safety
/// None needed: the binding is not read.
pub unsafe extern "C" fn mali_return_mipmap_chain(_b: *const GlesTextureBind, _levels: u32) {
    let kick = {
        // SAFETY: as in `mali_init`; the state is let go before the calls
        // below take it.
        let g = unsafe { STATE.get() };
        if !g.up || g.jm.is_some() {
            return;
        }
        g.mip_kick
    };
    if kick == 0 || !mali_kick_pending(kick) {
        return;
    }
    if mali_wait_kick(kick) != 0 {
        glog_once!("mali: the kick that made a mipmap chain did not complete: the CPU reads what it left");
    }
}
