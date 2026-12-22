// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL core's resolved draw ([`GlesDraw`]) in gallium's terms
//! ([`V3dJobState`]), and the draws this backend refuses.
//!
//! The job builder (`driver/src/v3d/v3d_job.c`) transcribes Mesa's v3d
//! driver, which takes gallium state; this file is the part of Mesa's
//! state tracker (st/mesa) that turns GL state into it, for what a
//! [`GlesDraw`] carries. Each rule names the st/mesa function it follows. It
//! is pure (no OS, no GPU), so every rule has a host test.
//!
//! What the M6 first cut does not draw is refused here by name, never drawn
//! another way (docs/online-shaderc/v3d-backend.md, "M6"). Each refusal is its
//! own message, because the backend's log is how a board run says which
//! gl_test case stopped at which missing feature.

use super::ffi::*;
use crate::backend::*;
use crate::shaderc::*;

/// Why a draw is not drawn. The string is the log line's reason, one per
/// cause (a histogram of refusals is keyed on it).
pub type Refusal = &'static str;

/// The draws the M6 first cut does not draw, checked before anything is
/// recorded.
pub fn refusal(d: &GlesDraw) -> Option<Refusal> {
    /* one reason per format: the log names the value it saw. The ES 2.0
     * three and every ES 3.0 colour format with a row in `rt_format` are
     * drawn (int-rt-v3d), the sRGB surface among them (docs/es3/srgb.md
     * 5.1). */
    match d.target_format {
        GLES_SURF_RGBA8888 | GLES_SURF_XRGB8888 | GLES_SURF_RGB565 => {}
        f if rt_format(f).is_some() => {}
        _ => return Some("a colour target of a format the backend does not know"),
    }
    /* 4x multisampling (docs/online-shaderc/v3d-backend.md
     * "Multisampling"): the V3D's one multisampled mode (V3D_MAX_SAMPLES 4,
     * Mesa's v3d_limits.h) */
    if d.samples > 1 && d.samples != 4 {
        return Some("a sample count other than 1 and 4");
    }
    /* several colour attachments: the backend's extra_targets and its
     * attachment-slot check (multiple render targets) */
    None
}

/// The draws whose GL state is legal but that this backend cannot render
/// yet. The backend refuses them with `-ENOTSUP`, not `-EINVAL`. `-EINVAL`
/// says the draw table is malformed or the core has a bug; `-ENOTSUP` says
/// the backend has a gap (src/core/backend.rs `draw`, its return contract).
/// Checked after [`refusal`].
pub fn unsupported(d: &GlesDraw) -> Option<Refusal> {
    /* Alpha-to-coverage (ES 2.0.25 4.1.3) on a 4x target. The V3D 4.2 has
     * no control-list bit for it (CFG_BITS, v3d_packet.xml:831-847,
     * mesa-26.2.1). Mesa computes the coverage in the fragment shader:
     * SETMSF(MSF & FTOC(alpha)) at the end of the shader
     * (nir_to_vir.c:2054-2063). That is MSAA step 4, parked. Drawing
     * without it is not an option: dEQP's constancy_alpha_to_coverage would
     * then pass (the red quad covers the green one fully) while nothing was
     * computed. */
    if d.alpha_to_coverage {
        return Some("alpha-to-coverage is not implemented");
    }
    /* glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) (ES 3.0 4.2.1,
     * review R-09) is not refused: the back end's `draw_call` puts the
     * job's RTs in draw-buffer order first ([`draw_buffer_order`]), so the
     * shader's output i reaches draw buffer i. */
    /* the GL core's second index list of one draw (`index_count2`): not
     * recorded here; a clear has none */
    if d.index_count != 0 && d.index_count2 != 0 {
        return Some("a second index list in one draw is not implemented");
    }
    None
}

/* ---- draw-buffer order ------------------------------------------------------ */

/// `d` with its colour targets in draw-buffer order, for a list whose draw
/// buffer 0 is GL_NONE (review R-09); `None` when there is nothing to move
/// (`targets[0].out_shift` 0).
///
/// The GL core hands the list from the first draw buffer that writes:
/// target `k` takes fragment output `k + s`, `s` = `targets[0].out_shift`
/// (`GlesDrawTarget`). The V3D compiler writes output `L` to RT `L` (Mesa's
/// mapping, docs/notes/v3d-fragment-out.md), so the job's RT `n` must be
/// draw buffer `n`: RT 0..s have no colour buffer (address 0: configured,
/// never loaded or stored, write mask 0 by `rt_masks`) and RT `s + k` is
/// `targets[k]`. The answer says so in the terms the job already takes:
///
/// - `target_gpu` 0 with `num_targets` past 1: RT 0 is configured with no
///   address (driver/src/v3d/v3d_job.c skips its load and store, `rt0`).
///   `target_w/h`, `target_format` and `target_alpha_bits` stay the first
///   written attachment's, so the frame's size is unchanged and RT 0's tile
///   format is a valid one;
/// - `targets[s + k]` = `targets[k]` (shift cleared), `targets[0..s]` zero,
///   `num_targets` + `s`;
/// - `clear_target_mask` (bit k = target k) moves up by `s`; 0 (every draw
///   buffer) and bit 7 (none of them) stay;
/// - `target_color_mask` (per target) moves up by `s`, the dropped slots 0.
///
/// The GL core never lists more than [`GLES_MAX_TARGETS`] draw buffers, so
/// `num_targets + s` fits; a malformed draw past it is returned unchanged
/// for [`refusal`] and the back end to answer.
pub fn draw_buffer_order(d: &GlesDraw) -> Option<GlesDraw> {
    let s = d.targets[0].out_shift as usize;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    if s == 0 || n + s > GLES_MAX_TARGETS {
        return None;
    }
    let mut r = *d;
    r.target_gpu = 0;
    r.targets = [GlesDrawTarget::ZERO; GLES_MAX_TARGETS];
    for k in 0..n {
        r.targets[s + k] = GlesDrawTarget { out_shift: 0, ..d.targets[k] };
    }
    r.num_targets = (n + s) as u8;
    if d.clear_target_mask != 0 && d.clear_target_mask != 0x80 {
        r.clear_target_mask = d.clear_target_mask << s;
    }
    r.target_color_mask = [0; GLES_MAX_TARGETS];
    r.target_color_mask[s..s + n].copy_from_slice(&d.target_color_mask[..n]);
    Some(r)
}

/* ---- the clear quad -------------------------------------------------------- */

/// Does this clear's colour need the quad? The TLB clear (the RCL's
/// CLEAR_TILE_BUFFERS) writes whole tiles and every channel, so a clear the
/// GL core marked `clear_quad` (scissored, or a partial stencil mask) and a
/// colour clear whose mask leaves channels out are drawn instead, as Mesa's
/// st does for a screen without `clear_scissored` / `clear_masked`
/// (st_cb_clear.c:440-471, mesa-26.2.1).
pub fn colour_needs_quad(d: &GlesDraw) -> bool {
    d.do_clear && (d.clear_quad || d.clear_color_mask & 0xf != 0xf)
}

/// The backend's clear program, as a draw uses it.
#[derive(Clone, Copy)]
pub struct ClearProg<'a> {
    /// The linked program (the fragment shader record the V3D draws with).
    pub fs: &'a ShcShader,
    /// Where its code was uploaded.
    pub code_gpu: u64,
    /// The GL location of `a_pos`.
    pub location: u8,
}

/// Which buffers one clear quad writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadBuffers {
    pub colour: bool,
    pub depth: bool,
    pub stencil: bool,
}

/// The quad's six vertices (two triangles over the whole clip-space square),
/// every one at the clear depth: z = 2 * depth - 1 with the depth range
/// (0, 1), as st_cb_clear.c:309 passes `ctx->Depth.Clear * 2.0f - 1.0f`.
pub fn clear_quad_vertices(depth: f32) -> [[f32; 4]; 6] {
    let z = depth * 2.0 - 1.0;
    [
        [-1.0, -1.0, z, 1.0],
        [1.0, -1.0, z, 1.0],
        [1.0, 1.0, z, 1.0],
        [-1.0, -1.0, z, 1.0],
        [1.0, 1.0, z, 1.0],
        [-1.0, 1.0, z, 1.0],
    ]
}

/// A clear as an ordinary draw of the clear program, with the state of
/// Mesa's `clear_with_quad` (st_cb_clear.c:194-309, mesa-26.2.1):
///
/// - colour: the write mask is the clear's (`clear_color_mask`, :239), or 0
///   when the quad does not clear colour;
/// - depth: test ALWAYS with the write on when it clears depth (:254-255),
///   otherwise off;
/// - stencil: ALWAYS, REPLACE on fail, depth-fail and pass, value mask 0xff,
///   the clear's write mask and its value as the reference, both faces
///   (:261-268), otherwise off;
/// - the viewport the whole target and the depth range (0, 1) (:284-285),
///   no blend, no cull, no polygon offset.
///
/// One difference: Mesa's quad covers the scissor rectangle (:300-308); this
/// one covers the target and keeps the clear's scissor, whose translation
/// (the y flip included) every draw already goes through. `scissored` says
/// whether the clear's own scissor box applies: a `clear_quad` carries it, a
/// masked background clear has none (the GL core would have made it a
/// `clear_quad` otherwise), and a fused draw's scissor is the draw's.
///
/// `p` is the float clear program, or for a quad that writes an integer
/// colour target the integer one (`backend.rs: CLEAR_FS_INT`); either reads
/// `colour` as the four dwords of its fragment block, which for an integer
/// target are glClearBuffer{i,ui}v's raw words, handed over as bits.
///
/// Only the target and the clear's values are taken from `d`; everything
/// else starts from zero, because `d` may be an application's draw.
pub fn clear_quad_draw(
    d: &GlesDraw,
    b: QuadBuffers,
    scissored: bool,
    p: &ClearProg<'_>,
    vertices: &[[f32; 4]; 6],
    colour: &[f32; 4],
) -> GlesDraw {
    let mut q = GlesDraw::ZERO;
    (q.target_gpu, q.target_w, q.target_h) = (d.target_gpu, d.target_w, d.target_h);
    (q.target_format, q.target_alpha_bits) = (d.target_format, d.target_alpha_bits);
    /* each target's alpha width: `rt_masks` keeps the alpha bit of an
     * alpha-less RT 1..3 (GL_RGB8) off for the quad as for a draw */
    q.target_alpha_bits_rt = d.target_alpha_bits_rt;
    (q.samples, q.num_targets, q.flip_y) = (d.samples, d.num_targets, d.flip_y);
    /* RT 1..3 have a colour buffer: without the list `rt_masks` took them for
     * absent and zeroed their write masks, so the quad skipped them (case 245). */
    q.targets = d.targets;
    q.prim = GLES_PRIM_TRIANGLES;
    q.index_count = 6;
    q.fs = p.fs;
    q.fs_usc_gpu = p.code_gpu;
    q.attribs[0] = GlesAttrib {
        vi_reg: p.location,
        components: 4,
        format: GLES_ATTRIBF_FLOAT32,
        stride: 16,
        cpu: vertices.as_ptr() as *const core::ffi::c_void,
        cpu_bytes: core::mem::size_of_val(vertices) as u32,
        ..GlesAttrib::ZERO
    };
    q.num_attribs = 1;
    q.fs_uniform_cpu = colour.as_ptr() as *const core::ffi::c_void;
    q.fs_uniform_dwords = 4;
    q.viewport = [0, 0, d.target_w as i32, d.target_h as i32];
    q.depth_range = [0.0, 1.0];
    q.line_width = 1.0;
    q.cull = GLES_CULL_NONE;
    q.color_write = b.colour;
    q.color_mask = if b.colour { d.clear_color_mask & 0xf } else { 0 };
    q.depth_test = b.depth;
    q.depth_write = b.depth;
    q.depth_func = GLES_CMP_ALWAYS;
    q.stencil = b.stencil;
    if b.stencil {
        (q.stencil_func, q.stencil_back_func) = (GLES_CMP_ALWAYS, GLES_CMP_ALWAYS);
        (q.stencil_sfail, q.stencil_dpfail, q.stencil_dppass) = (GLES_SOP_REPLACE, GLES_SOP_REPLACE, GLES_SOP_REPLACE);
        (q.stencil_back_sfail, q.stencil_back_dpfail, q.stencil_back_dppass) =
            (GLES_SOP_REPLACE, GLES_SOP_REPLACE, GLES_SOP_REPLACE);
        (q.stencil_ref, q.stencil_back_ref) = (d.clear_stencil, d.clear_stencil);
        (q.stencil_cmp_mask, q.stencil_back_cmp_mask) = (0xff, 0xff);
        /* the glClear's mask, not the draw's: a clear fused into a draw
         * carries its own (GlesDraw::clear_stencil_write_mask, 0 = not
         * given), and Mesa's clear_with_quad writes both faces with the one
         * front write mask (st_cb_clear.c:261-268). Taking the draw's
         * (glStencilMask(0xfe) after the clear) kept bit 0 of the cleared
         * stencil: gl_test 9 check 9 on the Pi 4, 2026-09-24. */
        let mask = if d.clear_stencil_write_mask != 0 { d.clear_stencil_write_mask } else { d.stencil_write_mask };
        (q.stencil_write_mask, q.stencil_back_write_mask) = (mask, mask);
    }
    if scissored {
        (q.scissor, q.scissor_rect) = (d.scissor, d.scissor_rect);
    }
    q
}

/// Limit a clear quad's colour write masks to the channels each target's
/// GL format has. `absent[k]` is the channels (bit 0 R .. bit 3 A) the GL
/// format behind `targets[k]` lacks (`[0]` the frame target's): 0xe for
/// GL_R8, 0xc for GL_RG8, 0x8 for GL_RGB8, 0 for a format with all four
/// (`gl::framebuffer::bound_target_absent_channels`, asked by address: the
/// draw carries only the store's surface class, RGBA8888 for all of them).
///
/// Every such target is kept as four channels, so a quad writing the GL's
/// mask would put the clear colour into channels the format does not have
/// (and, in alpha, where it must read 1). Mesa's st `clear_with_quad` sets
/// the one mask on every RT (st_cb_clear.c:239) and v3d stores each RT in
/// its own format, which has no such channel. Here RT 0 takes its own
/// limit in `color_mask`; with several targets every RT takes its own in
/// `target_color_mask` under `per_target_mask` (COLOR_WRITE_MASKS, one
/// nibble per RT, `job_state`), a target with no colour buffer 0. One
/// target keeps the single state.
pub fn limit_quad_channels(q: &mut GlesDraw, absent: &[u8; GLES_MAX_TARGETS]) {
    if !q.color_write {
        return;
    }
    let n = (q.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let mask = q.color_mask & 0xf;
    q.color_mask = mask & !absent[0];
    if n < 2 || absent[..n].iter().all(|&a| a & 0xf == 0) {
        return;
    }
    q.per_target_mask = true;
    q.target_color_mask = [0; GLES_MAX_TARGETS];
    q.target_color_mask[0] = q.color_mask;
    for k in 1..n {
        if q.targets[k].gpu != 0 {
            q.target_color_mask[k] = mask & !absent[k];
        }
    }
}

/// `GlesPrim` to the V3D's primitive code. Points map too (the job builder
/// refuses them again); `None` for a value that is no primitive.
pub fn prim(p: GlesPrim) -> Option<u32> {
    Some(match p {
        GLES_PRIM_TRIANGLES => V3D_PRIM_TRIANGLES,
        GLES_PRIM_TRI_STRIP => V3D_PRIM_TRIANGLE_STRIP,
        GLES_PRIM_TRI_FAN => V3D_PRIM_TRIANGLE_FAN,
        GLES_PRIM_LINES => V3D_PRIM_LINES,
        GLES_PRIM_LINE_STRIP => V3D_PRIM_LINE_STRIP,
        GLES_PRIM_LINE_LOOP => V3D_PRIM_LINE_LOOP,
        GLES_PRIM_POINTS => V3D_PRIM_POINTS,
        _ => return None,
    })
}

/// `_mesa_get_viewport_xform` for `glViewport` and `glDepthRangef`
/// (main/viewport.c:538-556, GL_LOWER_LEFT, GL_NEGATIVE_ONE_TO_ONE), and
/// `st_update_viewport`'s flip for a window whose first row in memory is the
/// top of the picture (st_atom_viewport.c:55-70). The same arithmetic as
/// `v3d_viewport_gl()` in `driver/src/v3d/v3d_frame.c`, which drew M5 on the
/// board; the test below holds this to that function's numbers.
pub fn viewport(d: &GlesDraw) -> V3dViewport {
    let [x, y, w, h] = d.viewport;
    let (n, f) = (d.depth_range[0] as f64, d.depth_range[1] as f64);
    let (half_w, half_h) = (0.5 * w as f32, 0.5 * h as f32);
    let mut vp = V3dViewport {
        scale: [half_w, half_h, (0.5 * (f - n)) as f32],
        translate: [half_w + x as f32, half_h + y as f32, (0.5 * (n + f)) as f32],
    };
    if d.flip_y {
        vp.scale[1] = -vp.scale[1];
        vp.translate[1] = d.target_h as f32 - vp.translate[1];
    }
    vp
}

/// gl_FragCoord.y's transform: `STATE_FB_WPOS_Y_TRANSFORM`'s XY pair
/// (prog_statevars.c:736-751) with `flip_y` for the draw buffer's `FlipY`,
/// the same flip and height the viewport takes, so the two cannot disagree.
/// The same numbers as `v3d_wpos_gl()` in `driver/src/v3d/v3d_frame.c`; the
/// uniform writer refuses any other pair for the job's target.
pub fn wpos(d: &GlesDraw) -> V3dWpos {
    if d.flip_y {
        V3dWpos { y_scale: -1.0, y_offset: d.target_h as f32 }
    } else {
        V3dWpos { y_scale: 1.0, y_offset: 0.0 }
    }
}

/// `st_update_scissor` (st_atom_scissor.c:55-95): the box clipped to the
/// framebuffer, an empty box as all zero, and flipped for a window. `None`
/// when the scissor test is off.
pub fn scissor(d: &GlesDraw) -> Option<[u32; 4]> {
    if !d.scissor {
        return None;
    }
    let (fw, fh) = (d.target_w as i64, d.target_h as i64);
    let [x, y, w, h] = d.scissor_rect.map(|v| v as i64);
    let (mut minx, mut miny, mut maxx, mut maxy) = (0i64, 0i64, fw, fh);
    let xmax = (x + w).max(0);
    let ymax = (y + h).max(0);
    if x > minx {
        minx = x;
    }
    if y > miny {
        miny = y;
    }
    if xmax < maxx {
        maxx = xmax;
    }
    if ymax < maxy {
        maxy = ymax;
    }
    if minx >= maxx || miny >= maxy {
        (minx, miny, maxx, maxy) = (0, 0, 0, 0);
    }
    if d.flip_y {
        (miny, maxy) = (fh - maxy, fh - miny);
    }
    /* every value is now within 0..=the target size, which is a u32 */
    Some([minx as u32, miny as u32, maxx as u32, maxy as u32])
}

/// `GlesStencilOp` (the ISP's order) to the V3D's "Stencil Op", which puts
/// ZERO first and KEEP second.
pub fn stencil_op(op: GlesStencilOp) -> Option<u32> {
    Some(match op {
        GLES_SOP_KEEP => V3D_STENCIL_OP_KEEP,
        GLES_SOP_ZERO => V3D_STENCIL_OP_ZERO,
        GLES_SOP_REPLACE => V3D_STENCIL_OP_REPLACE,
        GLES_SOP_INCR_SAT => V3D_STENCIL_OP_INCR,
        GLES_SOP_DECR_SAT => V3D_STENCIL_OP_DECR,
        GLES_SOP_INVERT => V3D_STENCIL_OP_INVERT,
        GLES_SOP_INCR_WRAP => V3D_STENCIL_OP_INCWRAP,
        GLES_SOP_DECR_WRAP => V3D_STENCIL_OP_DECWRAP,
        _ => return None,
    })
}

/// `v3d_factor()` (v3dx_emit.c) for the `shc_blend_factor` codes, which are
/// gallium's `pipe_blendfactor`. `dst_alpha_one`: the target has no alpha, so
/// its alpha reads 1.
pub fn blend_factor(f: u32, dst_alpha_one: bool) -> Option<u32> {
    Some(match f {
        SHC_BF_ZERO => V3D_BLEND_FACTOR_ZERO,
        SHC_BF_ONE => V3D_BLEND_FACTOR_ONE,
        SHC_BF_SRC_COLOR => V3D_BLEND_FACTOR_SRC_COLOR,
        SHC_BF_INV_SRC_COLOR => V3D_BLEND_FACTOR_INV_SRC_COLOR,
        SHC_BF_DST_COLOR => V3D_BLEND_FACTOR_DST_COLOR,
        SHC_BF_INV_DST_COLOR => V3D_BLEND_FACTOR_INV_DST_COLOR,
        SHC_BF_SRC_ALPHA => V3D_BLEND_FACTOR_SRC_ALPHA,
        SHC_BF_INV_SRC_ALPHA => V3D_BLEND_FACTOR_INV_SRC_ALPHA,
        SHC_BF_DST_ALPHA if dst_alpha_one => V3D_BLEND_FACTOR_ONE,
        SHC_BF_DST_ALPHA => V3D_BLEND_FACTOR_DST_ALPHA,
        SHC_BF_INV_DST_ALPHA if dst_alpha_one => V3D_BLEND_FACTOR_ZERO,
        SHC_BF_INV_DST_ALPHA => V3D_BLEND_FACTOR_INV_DST_ALPHA,
        SHC_BF_CONST_COLOR => V3D_BLEND_FACTOR_CONST_COLOR,
        SHC_BF_INV_CONST_COLOR => V3D_BLEND_FACTOR_INV_CONST_COLOR,
        SHC_BF_CONST_ALPHA => V3D_BLEND_FACTOR_CONST_ALPHA,
        SHC_BF_INV_CONST_ALPHA => V3D_BLEND_FACTOR_INV_CONST_ALPHA,
        SHC_BF_SRC_ALPHA_SATURATE if dst_alpha_one => V3D_BLEND_FACTOR_ZERO,
        SHC_BF_SRC_ALPHA_SATURATE => V3D_BLEND_FACTOR_SRC_ALPHA_SATURATE,
        _ => return None,
    })
}

/// A float as an IEEE half, rounded to nearest even: what Mesa's
/// `_mesa_float_to_half` gives for `v3d_set_blend_color`'s `hf[]`
/// (util/half_float.c), including subnormal results, overflow to infinity
/// and NaN.
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0xff {
        /* infinity, or a NaN kept a (quiet) NaN */
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 };
    }
    /* the value is (1.man) * 2^(exp - 127); a half has 10 mantissa bits and
     * exponents -14..15 (normal), down to 2^-24 (subnormal) */
    let e = exp - 127;
    if e > 15 {
        return sign | 0x7c00;
    }
    /* the significand with its implicit bit, 24 bits */
    let sig = if exp == 0 { man } else { man | 0x80_0000 };
    /* how far to shift it right to land at the half's precision: 13 for a
     * normal half, more for a subnormal one */
    let shift = if e >= -14 { 13 } else { 13 + (-14 - e) } as u32;
    if shift > 24 {
        return sign; /* below half of the smallest subnormal */
    }
    let kept = sig >> shift;
    let rest = sig & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    let rounded = kept + u32::from(rest > half || (rest == half && kept & 1 == 1));
    if e >= -14 {
        /* normal: the exponent field, then the 10 mantissa bits; a round
         * that carries out of the mantissa bumps the exponent, which is
         * exactly the next representable value (up to infinity) */
        let field = (((e + 15) as u32) << 10) + (rounded - 0x400);
        sign | field.min(0x7c00) as u16
    } else {
        /* subnormal: the mantissa field alone (a carry to 0x400 is the
         * smallest normal, which the same bits encode) */
        sign | rounded as u16
    }
}

/// `util_pack_color` for R8G8B8A8_UNORM (`_mesa_float_to_unorm(f, 8)`,
/// which rounds half to even), R in bits 0..7: the clear colour
/// `v3d_tlb_clear` writes.
pub fn pack_rgba8(c: [f32; 4]) -> u32 {
    let mut out = 0u32;
    for (i, v) in c.iter().enumerate() {
        let x = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) } * 255.0;
        /* round half to even, as Mesa's lroundevenf does; x is in 0..=255,
         * where truncation is the floor (core has no f32::floor: no libm) */
        let fl = (x as u32) as f32;
        let frac = x - fl;
        let r = if frac > 0.5 || (frac == 0.5 && (fl as u32) & 1 == 1) { fl + 1.0 } else { fl };
        out |= (r as u32 & 0xff) << (8 * i);
    }
    out
}

/* ---- ES 3.0 colour formats (int-rt-v3d) ----------------------------------- */

/// What the tile buffer and the colour load and store make of one
/// `GLES_SURF_*` colour surface this backend renders: Mesa's row for the
/// surface's pipe format in `v3dx_format_table.c` (the `rt` column of
/// `FORMAT(...)`: RGBA8 :65, RGB10_A2 :71, RGB10_A2UI :75, BGR565 :81, R16F
/// :90, R32F :91, RGBA16F :100, the integer rows :118-137), the tile buffer
/// internal type and bpp `v3dX(get_internal_type_bpp_for_output_format)`
/// gives that output format (:220-341) and the clamp
/// `clamp_for_format_and_type` gives it (v3dx_rcl.c:396-407, V3D 4.2: INT
/// for a pure integer format, NORM for sRGB, NONE for the rest drawn here;
/// docs/notes/v3d-rgb10a2.md (b) for RGB10_A2). The numbers are
/// the packet enums (`ffi.rs`, pinned against Mesa's generated packer by
/// `ffi_layout_check.c`); the job builder (`driver/src/v3d/v3d_job.c`
/// `rt_internal`) holds the same rows keyed by the output format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RtFormat {
    /// `V3D_OUTPUT_IMAGE_FORMAT_*`: the load's input and the store's output
    /// image format (`v3d_job_target::rt_format`).
    pub output: u32,
    /// `V3D_INTERNAL_TYPE_*`: what the tile buffer holds.
    pub internal_type: u32,
    /// `V3D_INTERNAL_BPP_*` (0: 32, 1: 64, 2: 128): with the RT count, the
    /// job's tile size (`v3d_frame_tiling_bpp`).
    pub internal_bpp: u32,
    /// `V3D_RENDER_TARGET_CLAMP_*`.
    pub clamp: u32,
    /// Bytes a pixel in memory, the raster row's unit: the GL core's
    /// `gles_surf_bytes_per_pixel` (a test pins the two agree).
    pub bytes: u32,
}

/// The RGBA8 row: the ES 2.0 default, and what an unknown surface falls
/// back to in [`rt_row`].
pub const RGBA8_ROW: RtFormat = RtFormat {
    output: V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
    internal_type: V3D_INTERNAL_TYPE_8,
    internal_bpp: V3D_INTERNAL_BPP_32,
    clamp: V3D_RENDER_TARGET_CLAMP_NONE,
    bytes: 4,
};

/// The row of a colour surface; `None` for one this backend does not render
/// (a value it does not know).
pub const fn rt_format(surf: u8) -> Option<RtFormat> {
    const fn row(output: u32, internal_type: u32, internal_bpp: u32, clamp: u32, bytes: u32) -> Option<RtFormat> {
        Some(RtFormat { output, internal_type, internal_bpp, clamp, bytes })
    }
    const NONE: u32 = V3D_RENDER_TARGET_CLAMP_NONE;
    const INT: u32 = V3D_RENDER_TARGET_CLAMP_INT;
    const NORM: u32 = V3D_RENDER_TARGET_CLAMP_NORM;
    const B32: u32 = V3D_INTERNAL_BPP_32;
    const B64: u32 = V3D_INTERNAL_BPP_64;
    const B128: u32 = V3D_INTERNAL_BPP_128;
    match surf {
        GLES_SURF_RGBA8888 | GLES_SURF_XRGB8888 => Some(RGBA8_ROW),
        GLES_SURF_RGB565 => row(V3D_OUTPUT_IMAGE_FORMAT_BGR565, V3D_INTERNAL_TYPE_8, B32, NONE, 2),
        /* the 16F rows take 64 bpp, R16F included ("to make sure the TLB
         * doesn't throw away the alpha channel before alpha test happens",
         * v3dx_format_table.c:266-268) */
        /* sRGB: the tile buffer is 16F linear at 64 bpp, the TLB converts at
         * load and store (v3dx_format_table.c:250-259), clamped to [0, 1] */
        GLES_SURF_SRGB8_A8 => row(V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8, V3D_INTERNAL_TYPE_16F, B64, NORM, 4),
        /* RGB10_A2: the same 16F case as sRGB and RGBA16F
         * (v3dx_format_table.c:250-259, the row :71), the TLB packing the
         * halves to the 10/10/10/2 word at the store; neither an integer
         * nor an sRGB format, so clamp NONE (v3dx_rcl.c:396-407) */
        GLES_SURF_RGB10_A2 => row(V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2, V3D_INTERNAL_TYPE_16F, B64, NONE, 4),
        GLES_SURF_RGBA16F => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA16F, V3D_INTERNAL_TYPE_16F, B64, NONE, 8),
        GLES_SURF_R16F => row(V3D_OUTPUT_IMAGE_FORMAT_R16F, V3D_INTERNAL_TYPE_16F, B64, NONE, 2),
        GLES_SURF_R32F => row(V3D_OUTPUT_IMAGE_FORMAT_R32F, V3D_INTERNAL_TYPE_32F, B32, NONE, 4),
        /* GL_EXT_color_buffer_float's surfaces (plan #360): RG32F and
         * RGBA32F are the 32F tile buffer at 64 and 128 bpp (the rows :96
         * and :101, the type and bpp :319-326); R11F_G11F_B10F (:146) is
         * the 16F tile buffer at 64 bpp like RGBA16F (:253-262), the TLB
         * packing the halves to the 11/11/10 word at the store. None is an
         * integer or sRGB format: clamp NONE. */
        GLES_SURF_RG32F => row(V3D_OUTPUT_IMAGE_FORMAT_RG32F, V3D_INTERNAL_TYPE_32F, B64, NONE, 8),
        GLES_SURF_RGBA32F => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA32F, V3D_INTERNAL_TYPE_32F, B128, NONE, 16),
        GLES_SURF_R11F_G11F_B10F => row(V3D_OUTPUT_IMAGE_FORMAT_R11F_G11F_B10F, V3D_INTERNAL_TYPE_16F, B64, NONE, 4),
        GLES_SURF_R8I => row(V3D_OUTPUT_IMAGE_FORMAT_R8I, V3D_INTERNAL_TYPE_8I, B32, INT, 1),
        GLES_SURF_R8UI => row(V3D_OUTPUT_IMAGE_FORMAT_R8UI, V3D_INTERNAL_TYPE_8UI, B32, INT, 1),
        GLES_SURF_R16I => row(V3D_OUTPUT_IMAGE_FORMAT_R16I, V3D_INTERNAL_TYPE_16I, B32, INT, 2),
        GLES_SURF_R16UI => row(V3D_OUTPUT_IMAGE_FORMAT_R16UI, V3D_INTERNAL_TYPE_16UI, B32, INT, 2),
        GLES_SURF_R32I => row(V3D_OUTPUT_IMAGE_FORMAT_R32I, V3D_INTERNAL_TYPE_32I, B32, INT, 4),
        GLES_SURF_R32UI => row(V3D_OUTPUT_IMAGE_FORMAT_R32UI, V3D_INTERNAL_TYPE_32UI, B32, INT, 4),
        GLES_SURF_RG8I => row(V3D_OUTPUT_IMAGE_FORMAT_RG8I, V3D_INTERNAL_TYPE_8I, B32, INT, 2),
        GLES_SURF_RG8UI => row(V3D_OUTPUT_IMAGE_FORMAT_RG8UI, V3D_INTERNAL_TYPE_8UI, B32, INT, 2),
        GLES_SURF_RG16I => row(V3D_OUTPUT_IMAGE_FORMAT_RG16I, V3D_INTERNAL_TYPE_16I, B32, INT, 4),
        GLES_SURF_RG16UI => row(V3D_OUTPUT_IMAGE_FORMAT_RG16UI, V3D_INTERNAL_TYPE_16UI, B32, INT, 4),
        GLES_SURF_RG32I => row(V3D_OUTPUT_IMAGE_FORMAT_RG32I, V3D_INTERNAL_TYPE_32I, B64, INT, 8),
        GLES_SURF_RG32UI => row(V3D_OUTPUT_IMAGE_FORMAT_RG32UI, V3D_INTERNAL_TYPE_32UI, B64, INT, 8),
        GLES_SURF_RGBA8I => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA8I, V3D_INTERNAL_TYPE_8I, B32, INT, 4),
        GLES_SURF_RGBA8UI => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA8UI, V3D_INTERNAL_TYPE_8UI, B32, INT, 4),
        GLES_SURF_RGBA16I => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA16I, V3D_INTERNAL_TYPE_16I, B64, INT, 8),
        GLES_SURF_RGBA16UI => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA16UI, V3D_INTERNAL_TYPE_16UI, B64, INT, 8),
        GLES_SURF_RGBA32I => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA32I, V3D_INTERNAL_TYPE_32I, B128, INT, 16),
        GLES_SURF_RGBA32UI => row(V3D_OUTPUT_IMAGE_FORMAT_RGBA32UI, V3D_INTERNAL_TYPE_32UI, B128, INT, 16),
        /* 16UI in the tile buffer, packed to 10/10/10/2 at the store (:282-285) */
        GLES_SURF_RGB10_A2UI => row(V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2UI, V3D_INTERNAL_TYPE_16UI, B64, INT, 4),
        _ => None,
    }
}

/// [`rt_format`], the RGBA8 row for a surface without one (a draw into such
/// a surface never gets this far: [`refusal`]).
pub const fn rt_row(surf: u8) -> RtFormat {
    match rt_format(surf) {
        Some(r) => r,
        None => RGBA8_ROW,
    }
}

/// Is the surface one the job builder takes as a typed render target
/// (`v3d_job_target::typed`)? Every colour format but the ES 2.0 three,
/// whose jobs stay untyped, byte for byte as before.
pub const fn typed(surf: u8) -> bool {
    !matches!(surf, GLES_SURF_RGBA8888 | GLES_SURF_XRGB8888 | GLES_SURF_RGB565)
}

/// The clear colour of a surface as the tile buffer holds it, packed per
/// internal type the way `v3d_tlb_clear` packs `job->clear_color`
/// (v3dx_draw.c:1706-1769): type 8 one R8G8B8A8_UNORM word ([`pack_rgba8`];
/// an RGB565 target is cleared through the same 8-bit tile buffer); 8I and
/// 8UI the low byte of each of the four raw words in one word; 16F each
/// channel as a half, two a word; 16I and 16UI the low 16 bits of each raw
/// word, two a word; 32I and 32UI the four words as they are; 32F the
/// floats' bits, in a `color-buffer-float` build ([`F32_CLEAR_AS_MESA`])
/// with the words past the pixel's 0 as Mesa leaves them. For an
/// integer surface `c` holds the raw integers glClearBuffer{i,ui}v gave as
/// bit patterns (`GlesDraw::clear_rgba`). Word 0 alone reaches a 32-bpp
/// tile buffer, two words a 64-bpp one, four a 128-bpp one (v3d_job.c, the
/// CLEAR_COLORS packets). A surface without a row packs as RGBA8.
/// Are a 32F surface's clear words Mesa's, the words past the tile buffer's
/// pixel 0 (`clear_mrt::clear_color_words`)? In the build that draws the
/// 32F targets of GL_EXT_color_buffer_float. Elsewhere R32F, the one 32F
/// surface there, keeps the four raw words it always had (only word 0
/// reaches its 32-bpp tile buffer either way; tests/es3_half_float_rt_v3d.rs
/// and tests/es3_int_rt_v3d.rs pin them).
pub const F32_CLEAR_AS_MESA: bool = cfg!(feature = "color-buffer-float");

pub fn clear_words(surf: u8, c: [f32; 4]) -> [u32; 4] {
    let u = c.map(f32::to_bits);
    let row = rt_format(surf);
    match row.map(|f| f.internal_type) {
        Some(V3D_INTERNAL_TYPE_8I) | Some(V3D_INTERNAL_TYPE_8UI) => {
            [(u[0] & 0xff) | (u[1] & 0xff) << 8 | (u[2] & 0xff) << 16 | (u[3] & 0xff) << 24, 0, 0, 0]
        }
        Some(V3D_INTERNAL_TYPE_16F) => {
            /* the TLB clamps a colour entering the tile buffer, not the
             * clear (v3dx_draw.c:1705-1710); the clear of a fixed-point
             * surface over the 16F tile buffer (sRGB, RGB10_A2) is clamped
             * to [0, 1] here (NaN to 0), as ES 3.0 4.2.3 clamps the clear
             * colour of a fixed-point buffer and as the PowerVR's is. A
             * float surface's (R16F, RGBA16F, R11F_G11F_B10F) is not. */
            let fixed = surf == GLES_SURF_SRGB8_A8 || surf == GLES_SURF_RGB10_A2;
            let c = if fixed { c.map(|x| if x > 0.0 { x.min(1.0) } else { 0.0 }) } else { c };
            super::clear_mrt::clear_color_words(V3D_INTERNAL_TYPE_16F, V3D_INTERNAL_BPP_64, c)
        }
        Some(V3D_INTERNAL_TYPE_16I) | Some(V3D_INTERNAL_TYPE_16UI) => {
            [(u[0] & 0xffff) | u[1] << 16, (u[2] & 0xffff) | u[3] << 16, 0, 0]
        }
        Some(V3D_INTERNAL_TYPE_32I) | Some(V3D_INTERNAL_TYPE_32UI) => u,
        /* the floats' bits, as many words as the tile buffer's pixel has
         * (R32F one, RG32F two, RGBA32F four) and 0 past them, as Mesa
         * copies `internal_size` bytes into a zeroed job
         * (`clear_mrt::clear_color_words`) */
        Some(V3D_INTERNAL_TYPE_32F) if F32_CLEAR_AS_MESA => super::clear_mrt::clear_color_words(
            V3D_INTERNAL_TYPE_32F,
            row.map_or(V3D_INTERNAL_BPP_32, |f| f.internal_bpp),
            c,
        ),
        Some(V3D_INTERNAL_TYPE_32F) => u,
        _ => [pack_rgba8(c), 0, 0, 0],
    }
}

/// The whole state of one draw, or why it cannot be expressed.
pub fn job_state(d: &GlesDraw) -> Result<V3dJobState, Refusal> {
    /* sample_mask: glSampleCoverage as the GL core made it (0xf on a
     * single-sampled target; the job builder writes it only in a 4x job) */
    let mut st = V3dJobState {
        vp: viewport(d),
        wpos: wpos(d),
        line_width: d.line_width,
        sample_mask: u32::from(d.sample_mask),
        ..V3dJobState::default()
    };

    if let Some([minx, miny, maxx, maxy]) = scissor(d) {
        st.scissor = true;
        (st.scissor_minx, st.scissor_miny, st.scissor_maxx, st.scissor_maxy) = (minx, miny, maxx, maxy);
    }

    /* st_update_rasterizer (st_atom_rasterizer.c:77-92): glFrontFace ==
     * GL_CCW, inverted for an FBO (Y_0_BOTTOM, not flip_y) and not for a
     * window, whose viewport carries the flip instead. !front_cw ^ !flip_y */
    st.front_ccw = d.front_cw ^ d.flip_y;
    /* which face the culled winding is: the GL core names the winding it
     * culls (draw.rs map_cull); the front face's winding is glFrontFace's */
    match d.cull {
        GLES_CULL_NONE => {}
        GLES_CULL_CW | GLES_CULL_CCW => {
            let culls_cw = d.cull == GLES_CULL_CW;
            if culls_cw == d.front_cw {
                st.cull_front = true;
            } else {
                st.cull_back = true;
            }
        }
        _ => return Err("an unknown cull mode"),
    }
    /* offset_units, offset_scale and offset_clamp are GL's own
     * (st_atom_rasterizer.c:161-163) */
    if d.polygon_offset {
        st.offset_tri = true;
        st.offset_units = d.polygon_offset_units;
        st.offset_scale = d.polygon_offset_factor;
        st.offset_clamp = 0.0;
    }

    /* st_update_depth_stencil_alpha: GLES_CMP_* is the V3D's compare order
     * (pinned in ffi_layout_check.c) */
    if d.depth_func > V3D_COMPARE_FUNC_ALWAYS
        || d.stencil_func > V3D_COMPARE_FUNC_ALWAYS
        || d.stencil_back_func > V3D_COMPARE_FUNC_ALWAYS
    {
        return Err("an unknown compare function");
    }
    st.depth_func = V3D_COMPARE_FUNC_ALWAYS;
    if d.depth_test {
        st.depth_enabled = true;
        st.depth_writemask = d.depth_write;
        st.depth_func = d.depth_func;
    }
    if d.stencil {
        let face = |func, sfail, zfail, zpass, ref_: u8, mask: u8, wmask: u8| -> Result<V3dJobStencilFace, Refusal> {
            Ok(V3dJobStencilFace {
                func,
                sfail_op: stencil_op(sfail).ok_or("an unknown stencil op")?,
                zfail_op: stencil_op(zfail).ok_or("an unknown stencil op")?,
                zpass_op: stencil_op(zpass).ok_or("an unknown stencil op")?,
                ref_: ref_ as u32,
                value_mask: mask as u32,
                write_mask: wmask as u32,
            })
        };
        st.stencil_enabled = true;
        st.stencil_front = face(
            d.stencil_func,
            d.stencil_sfail,
            d.stencil_dpfail,
            d.stencil_dppass,
            d.stencil_ref,
            d.stencil_cmp_mask,
            d.stencil_write_mask,
        )?;
        let back = face(
            d.stencil_back_func,
            d.stencil_back_sfail,
            d.stencil_back_dpfail,
            d.stencil_back_dppass,
            d.stencil_back_ref,
            d.stencil_back_cmp_mask,
            d.stencil_back_write_mask,
        )?;
        /* st/mesa enables the back state only when the two faces differ
         * (ctx->Stencil._TestTwoSide); v3d then emits one STENCIL_CFG that
         * configures both */
        if back != st.stencil_front {
            st.stencil_back_enabled = true;
            st.stencil_back = back;
        }
    }

    if d.blend {
        /* `target_alpha_bits` is target 0's. A target 0 that does not blend
         * (an integer one beside a blended target: draw.rs
         * `draw_blends_a_target`) says nothing of the alpha the one
         * BLEND_CFG's DST_ALPHA factors read in the RTs that blend, and the
         * job state carries no other target's alpha width: such factors are
         * refused by name, the others need none. */
        let rt0_blends = rt_blendable(d, 0);
        let reads_dst_alpha = |x: u8| blend_factor(x as u32, true) != blend_factor(x as u32, false);
        if !rt0_blends
            && [d.blend_src_rgb, d.blend_dst_rgb, d.blend_src_alpha, d.blend_dst_alpha].into_iter().any(reads_dst_alpha)
        {
            return Err("a blend factor reading the destination alpha with target 0 not blending (its alpha \
                        width is target 0's, not the blended targets')");
        }
        /* The RTs that blend and have no alpha (`target_alpha_bits_rt`: 0 is
         * none) read the destination alpha as 1 (Mesa's dst_alpha_one). When
         * they are all of the blending RTs the one BLEND_CFG takes the mapped
         * factors; when only some are, `rt_alpha_one_mask` names them and the
         * back end emits a second BLEND_CFG for them. */
        let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
        let bits = |k: usize| if k == 0 { d.target_alpha_bits } else { d.target_alpha_bits_rt[k] };
        let blending = (0..n).filter(|&k| rt_blendable(d, k)).fold(0u32, |m, k| m | 1 << k);
        let no_alpha = (0..n).filter(|&k| rt_blendable(d, k) && bits(k) == 0).fold(0u32, |m, k| m | 1 << k);
        let dst_alpha_one = rt0_blends && no_alpha == blending;
        if no_alpha != 0 && no_alpha != blending {
            st.rt_alpha_one_mask = no_alpha;
        }
        let f = |x: u8| blend_factor(x as u32, dst_alpha_one).ok_or("an unknown blend factor");
        if d.blend_eq_rgb as u32 > SHC_BLEND_MAX || d.blend_eq_alpha as u32 > SHC_BLEND_MAX {
            return Err("an unknown blend equation");
        }
        st.blend_enabled = true;
        /* shc_blend_func is pipe_blend_func, the V3D's "Blend Mode" order
         * for the five of them (pinned in ffi_layout_check.c) */
        st.rgb_func = d.blend_eq_rgb as u32;
        st.rgb_src = f(d.blend_src_rgb)?;
        st.rgb_dst = f(d.blend_dst_rgb)?;
        st.alpha_func = d.blend_eq_alpha as u32;
        st.alpha_src = f(d.blend_src_alpha)?;
        st.alpha_dst = f(d.blend_dst_alpha)?;
    }
    st.colormask = if d.color_write { (d.color_mask & 0xf) as u32 } else { 0 };
    let app_mask = st.colormask;
    /* A format with no alpha (GL_RGB, GL_RGB565) is stored as RGBA8 and reads
     * alpha 1 (ES 2.0 4.3.1); the GL core samples and reads that storage
     * as RGBA8, so the stored alpha must BE 1. The job loads it as 1
     * (V3dJobClear::force_alpha_1) and no draw writes it. Mesa's v3d need
     * not mask it (its X8 formats read through a SWIZ_XYZ1 view). A format
     * with 1 or 4 alpha bits (RGB5_A1, RGBA4) is rendered as RGBA8, as the
     * PowerVR does; the GL core quantises its clear. */
    if d.target_alpha_bits == 0 {
        st.colormask &= 0x7;
    }
    /* A mask per render target (COLOR_WRITE_MASKS, 4 bits per RT,
     * v3dx_emit.c:571-585): the GL core gives them where the targets'
     * masks differ (`GlesDraw::per_target_mask`: an R or RG integer texture
     * drawn as its four-channel store beside a target with more channels).
     * RT k is `targets[k]` (a draw's list never starts past attachment 0,
     * `refusal` above); RT 0 keeps `colormask`, alpha rule included. */
    if d.per_target_mask && d.color_write {
        st.rt_colormask_own = true;
        st.rt_colormask = (1..GLES_MAX_TARGETS)
            .map(|k| u32::from(d.target_color_mask[k] & 0xf) << (4 * (k - 1)))
            .fold(0, |a, m| a | m);
    } else if st.colormask != app_mask && d.num_targets >= 2 {
        /* The alpha rule above is target 0's: `target_alpha_bits` is its
         * width, not the other targets'. Without a mask of their own
         * COLOR_WRITE_MASKS gives RT 1..3 RT 0's nibble (v3d_job.c), so an
         * RG32I or RG8I target 0 used to take the alpha writes of an RGBA
         * target 1..3 away too (dEQP-GLES3 fragment_out.random.11, 27, 31,
         * 43, 64: "Image comparison failed" on the Pi 4). RT 1..3 keep the
         * application's mask, as the per-target masks above do. */
        st.rt_colormask_own = true;
        st.rt_colormask = (1..GLES_MAX_TARGETS).fold(0, |a, k| a | app_mask << (4 * (k - 1)));
    }
    rt_masks(d, &mut st);
    st.blend_color_f16 = d.blend_color.map(f32_to_f16);
    Ok(st)
}

/// Can render target `k` of `d` blend: it has a colour buffer (target 0
/// always: `targets[0]` mirrors `target_*`, and a draw with blending has
/// target 0), and its format is blendable on the V3D — neither integer
/// (ES 3.0 4.1.8) nor 32-bit float (`v3d_format_supports_tlb_resolve_and_blend`,
/// v3d_formats.c:148-163: st/mesa drops the blend of a target without
/// PIPE_BIND_BLENDABLE).
fn rt_blendable(d: &GlesDraw, k: usize) -> bool {
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let format = match k {
        0 => d.target_format,
        _ if k < n && d.targets[k].gpu != 0 => d.targets[k].format,
        _ => return false,
    };
    !gles_surf_is_integer(format) && !matches!(format, GLES_SURF_R32F | GLES_SURF_RG32F | GLES_SURF_RGBA32F)
}

/// The per-RT halves of the blend and colour-mask state of a draw of
/// several targets (Mesa 26.2.1 v3dx_emit.c:525-585 over an independent
/// blend state):
///
/// - BLEND_ENABLES (`rt_blend_own`, `rt_blend_mask`): a bit for each RT that
///   blends, so an integer or 32F target beside blended ones, and an RT with
///   no colour buffer, are left out. BLEND_CFG stays one state over all RTs.
/// - COLOR_WRITE_MASKS (`rt_colormask_own`, `rt_colormask`): an RT 1..3 with
///   no colour buffer (a GL_NONE draw buffer, an attachment without storage,
///   or past `num_targets`) has every channel disabled; the others keep the
///   masks set above.
///
/// A draw of one target keeps the single state (BLEND_ENABLES 0xf, every
/// RT's nibble RT 0's), as Mesa's non-independent blend state, so ES 2.0
/// draws emit what they did.
fn rt_masks(d: &GlesDraw, st: &mut V3dJobState) {
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    if n < 2 {
        return;
    }
    if st.blend_enabled {
        st.rt_blend_own = true;
        st.rt_blend_mask = (0..GLES_MAX_TARGETS).filter(|&k| rt_blendable(d, k)).fold(0, |m, k| m | 1 << k);
    }
    let absent = |k: usize| k >= n || d.targets[k].gpu == 0;
    /* An alpha-less target 1..3 (GL_RGB8, GL_RGB565: stored as RGBA8, reads
     * alpha 1) keeps the alpha bit of its own COLOR_WRITE_MASKS nibble clear,
     * as target 0 does above (`target_alpha_bits_rt[k]`). */
    let alphaless = |k: usize| !absent(k) && d.target_alpha_bits_rt[k] == 0;
    if (1..GLES_MAX_TARGETS).any(alphaless) {
        if !st.rt_colormask_own {
            st.rt_colormask_own = true;
            st.rt_colormask = (1..GLES_MAX_TARGETS).fold(0, |a, k| a | (st.colormask & 0xf) << (4 * (k - 1)));
        }
        for k in (1..GLES_MAX_TARGETS).filter(|&k| alphaless(k)) {
            st.rt_colormask &= !(0x8 << (4 * (k - 1)));
        }
    }
    if (1..GLES_MAX_TARGETS).any(absent) {
        if !st.rt_colormask_own {
            st.rt_colormask_own = true;
            st.rt_colormask = (1..GLES_MAX_TARGETS).fold(0, |a, k| a | (st.colormask & 0xf) << (4 * (k - 1)));
        }
        for k in (1..GLES_MAX_TARGETS).filter(|&k| absent(k)) {
            st.rt_colormask &= !(0xf << (4 * (k - 1)));
        }
    }
}

/// What a draw does with the depth and the stencil the tile buffer holds:
/// (reads depth, reads stencil, writes depth, writes stencil).
pub fn zs_use(d: &GlesDraw) -> (bool, bool, bool, bool) {
    let reads_z = d.depth_test;
    let reads_s = d.stencil;
    let writes_z = d.depth_test && d.depth_write;
    let writes_s = d.stencil && (d.stencil_write_mask != 0 || d.stencil_back_write_mask != 0);
    (reads_z, reads_s, writes_z, writes_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw() -> GlesDraw {
        GlesDraw {
            target_gpu: 0x0100_0000,
            target_w: 64,
            target_h: 64,
            target_format: GLES_SURF_RGBA8888,
            target_alpha_bits: 8,
            samples: 1,
            prim: GLES_PRIM_TRIANGLES,
            index_count: 3,
            line_width: 1.0,
            viewport: [0, 0, 64, 64],
            depth_range: [0.0, 1.0],
            flip_y: true,
            color_mask: 0xf,
            color_write: true,
            depth_func: GLES_CMP_LESS,
            ..GlesDraw::ZERO
        }
    }

    /// The viewport is `v3d_viewport_gl()`'s: M5 drew with (0, 0, 1280, 360),
    /// depth (0, 1), y0_top, on a 360-row target. These are the numbers that
    /// function's arithmetic gives (v3d_frame.c: half sizes, the y negated
    /// and measured from the bottom row).
    #[test]
    fn the_viewport_is_the_m5_frames() {
        let mut d = draw();
        (d.target_w, d.target_h, d.viewport) = (1280, 360, [0, 0, 1280, 360]);
        let vp = viewport(&d);
        assert_eq!(vp.scale, [640.0, -180.0, 0.5]);
        assert_eq!(vp.translate, [640.0, 180.0, 0.5]);
        /* an FBO (no flip) keeps GL's orientation */
        d.flip_y = false;
        let vp = viewport(&d);
        assert_eq!((vp.scale[1], vp.translate[1]), (180.0, 180.0));
        /* glDepthRangef(0.25, 0.75) and an offset viewport */
        (d.depth_range, d.viewport) = ([0.25, 0.75], [10, 20, 100, 50]);
        let vp = viewport(&d);
        assert_eq!(vp.scale, [50.0, 25.0, 0.25]);
        assert_eq!(vp.translate, [60.0, 45.0, 0.5]);
    }

    /// gl_FragCoord.y's transform: a window (flip_y, first row in memory at
    /// the top) gets (-1, the target's height), an FBO (1, 0); the job state
    /// carries the same pair. The height is the target's, not the viewport's.
    #[test]
    fn a_flipped_target_gets_minus_one_and_its_height_and_an_fbo_gets_one_and_zero() {
        let mut d = draw();
        (d.target_w, d.target_h, d.viewport) = (1280, 360, [10, 20, 100, 50]);
        assert_eq!(wpos(&d), V3dWpos { y_scale: -1.0, y_offset: 360.0 });
        assert_eq!(job_state(&d).unwrap().wpos, V3dWpos { y_scale: -1.0, y_offset: 360.0 });
        d.flip_y = false;
        assert_eq!(wpos(&d), V3dWpos { y_scale: 1.0, y_offset: 0.0 });
        assert_eq!(job_state(&d).unwrap().wpos, V3dWpos { y_scale: 1.0, y_offset: 0.0 });
        /* on a pixel centre: memory row 0 of a window is the top one, where
         * GL's y is height - 0.5 */
        d.flip_y = true;
        let w = wpos(&d);
        assert_eq!(0.5 * w.y_scale + w.y_offset, 359.5);
    }

    #[test]
    fn the_scissor_is_clipped_emptied_and_flipped_as_st_mesa_does() {
        let mut d = draw();
        assert_eq!(scissor(&d), None, "off");
        d.scissor = true;
        (d.flip_y, d.scissor_rect) = (false, [8, 4, 16, 20]);
        assert_eq!(scissor(&d), Some([8, 4, 24, 24]));
        /* a window: rows counted from the top */
        d.flip_y = true;
        assert_eq!(scissor(&d), Some([8, 40, 24, 60]));
        /* clipped to the target; a negative origin */
        d.scissor_rect = [-10, -10, 100, 30];
        assert_eq!(scissor(&d), Some([0, 44, 64, 64]));
        /* empty: all zero; st/mesa flips the empty box too */
        (d.flip_y, d.scissor_rect) = (false, [16, 16, 0, 32]);
        assert_eq!(scissor(&d), Some([0, 0, 0, 0]));
        d.flip_y = true;
        assert_eq!(scissor(&d), Some([0, 64, 0, 64]));
    }

    /// glFrontFace and the flip compose as st/mesa composes them
    /// (st_atom_rasterizer.c:77-92): front_ccw is glFrontFace == GL_CCW,
    /// inverted for an FBO (Y_0_BOTTOM: "Drawing to an FBO. The viewport will
    /// be inverted.") and NOT for a window (Y_0_TOP, whose viewport is the
    /// flipped one, st_atom_viewport.c:65-68). The table had the window and
    /// the FBO the other way round until gl_test 12 on the Pi 4 showed both
    /// faces swapped on both (2026-09-24). The culled winding names a face.
    #[test]
    fn front_face_and_culling_follow_st_mesa() {
        let mut d = draw();
        /* (glFrontFace is CW, a window (flip_y), gallium front_ccw) */
        for (front_cw, flip, ccw) in
            [(false, true, true), (true, true, false), (false, false, false), (true, false, true)]
        {
            (d.front_cw, d.flip_y) = (front_cw, flip);
            assert_eq!(job_state(&d).unwrap().front_ccw, ccw, "front_cw {front_cw} flip {flip}");
        }
        d.flip_y = false;
        /* glCullFace(GL_BACK) with a CCW front: the GL core culls CW */
        (d.front_cw, d.cull) = (false, GLES_CULL_CW);
        let st = job_state(&d).unwrap();
        assert!(st.cull_back && !st.cull_front);
        /* glCullFace(GL_FRONT), CCW front: culls CCW, the front */
        d.cull = GLES_CULL_CCW;
        let st = job_state(&d).unwrap();
        assert!(st.cull_front && !st.cull_back);
        /* a CW front, culling CW: the front */
        (d.front_cw, d.cull) = (true, GLES_CULL_CW);
        let st = job_state(&d).unwrap();
        assert!(st.cull_front && !st.cull_back);
        d.cull = GLES_CULL_NONE;
        let st = job_state(&d).unwrap();
        assert!(!st.cull_front && !st.cull_back);
    }

    #[test]
    fn every_stencil_op_maps_and_keep_is_not_zero() {
        let want = [
            (GLES_SOP_KEEP, V3D_STENCIL_OP_KEEP),
            (GLES_SOP_ZERO, V3D_STENCIL_OP_ZERO),
            (GLES_SOP_REPLACE, V3D_STENCIL_OP_REPLACE),
            (GLES_SOP_INCR_SAT, V3D_STENCIL_OP_INCR),
            (GLES_SOP_DECR_SAT, V3D_STENCIL_OP_DECR),
            (GLES_SOP_INVERT, V3D_STENCIL_OP_INVERT),
            (GLES_SOP_INCR_WRAP, V3D_STENCIL_OP_INCWRAP),
            (GLES_SOP_DECR_WRAP, V3D_STENCIL_OP_DECWRAP),
        ];
        for (gl, v3d) in want {
            assert_eq!(stencil_op(gl), Some(v3d), "op {gl}");
        }
        assert_eq!(stencil_op(8), None);
        assert_ne!(V3D_STENCIL_OP_KEEP, GLES_SOP_KEEP, "the two orders differ: the map is not the identity");
    }

    #[test]
    fn stencil_is_one_sided_until_the_faces_differ() {
        let mut d = draw();
        d.stencil = true;
        (d.stencil_func, d.stencil_back_func) = (GLES_CMP_EQUAL, GLES_CMP_EQUAL);
        (d.stencil_ref, d.stencil_back_ref) = (3, 3);
        (d.stencil_cmp_mask, d.stencil_back_cmp_mask) = (0xff, 0xff);
        (d.stencil_write_mask, d.stencil_back_write_mask) = (0xff, 0xff);
        d.stencil_dppass = GLES_SOP_REPLACE;
        d.stencil_back_dppass = GLES_SOP_REPLACE;
        let st = job_state(&d).unwrap();
        assert!(st.stencil_enabled && !st.stencil_back_enabled);
        assert_eq!(st.stencil_front.zpass_op, V3D_STENCIL_OP_REPLACE);
        assert_eq!(st.stencil_front.sfail_op, V3D_STENCIL_OP_KEEP, "GLES_SOP_KEEP is 0 and must not read as ZERO");
        assert_eq!(st.stencil_front.ref_, 3);
        assert_eq!(st.stencil_back, V3dJobStencilFace::default(), "no back state when it is the front's");
        d.stencil_back_ref = 4;
        let st = job_state(&d).unwrap();
        assert!(st.stencil_back_enabled);
        assert_eq!(st.stencil_back.ref_, 4);
    }

    #[test]
    fn blend_factors_are_v3d_factor() {
        let pairs = [
            (SHC_BF_ZERO, V3D_BLEND_FACTOR_ZERO),
            (SHC_BF_ONE, V3D_BLEND_FACTOR_ONE),
            (SHC_BF_SRC_COLOR, V3D_BLEND_FACTOR_SRC_COLOR),
            (SHC_BF_INV_SRC_COLOR, V3D_BLEND_FACTOR_INV_SRC_COLOR),
            (SHC_BF_DST_COLOR, V3D_BLEND_FACTOR_DST_COLOR),
            (SHC_BF_INV_DST_COLOR, V3D_BLEND_FACTOR_INV_DST_COLOR),
            (SHC_BF_SRC_ALPHA, V3D_BLEND_FACTOR_SRC_ALPHA),
            (SHC_BF_INV_SRC_ALPHA, V3D_BLEND_FACTOR_INV_SRC_ALPHA),
            (SHC_BF_DST_ALPHA, V3D_BLEND_FACTOR_DST_ALPHA),
            (SHC_BF_INV_DST_ALPHA, V3D_BLEND_FACTOR_INV_DST_ALPHA),
            (SHC_BF_CONST_COLOR, V3D_BLEND_FACTOR_CONST_COLOR),
            (SHC_BF_INV_CONST_COLOR, V3D_BLEND_FACTOR_INV_CONST_COLOR),
            (SHC_BF_CONST_ALPHA, V3D_BLEND_FACTOR_CONST_ALPHA),
            (SHC_BF_INV_CONST_ALPHA, V3D_BLEND_FACTOR_INV_CONST_ALPHA),
            (SHC_BF_SRC_ALPHA_SATURATE, V3D_BLEND_FACTOR_SRC_ALPHA_SATURATE),
        ];
        for (shc, v3d) in pairs {
            assert_eq!(blend_factor(shc, false), Some(v3d), "factor {shc:#x}");
        }
        /* no alpha in the target: its alpha reads 1 */
        assert_eq!(blend_factor(SHC_BF_DST_ALPHA, true), Some(V3D_BLEND_FACTOR_ONE));
        assert_eq!(blend_factor(SHC_BF_INV_DST_ALPHA, true), Some(V3D_BLEND_FACTOR_ZERO));
        assert_eq!(blend_factor(SHC_BF_SRC_ALPHA_SATURATE, true), Some(V3D_BLEND_FACTOR_ZERO));
        assert_eq!(blend_factor(0, false), None, "0 is no factor while blending is on");
        assert_eq!(blend_factor(0x16, false), None, "no ES 2.0 factor has this code");
    }

    #[test]
    fn halves_round_to_nearest_even() {
        let cases: [(f32, u16); 14] = [
            (0.0, 0x0000),
            (-0.0, 0x8000),
            (1.0, 0x3c00),
            (0.5, 0x3800),
            (-2.0, 0xc000),
            (65504.0, 0x7bff),
            (65520.0, 0x7c00), /* halfway to the next: to even, which is infinity */
            (65519.0, 0x7bff),
            (f32::INFINITY, 0x7c00),
            (6.103_515_6e-5, 0x0400),     /* the smallest normal */
            (5.960_464_5e-8, 0x0001),     /* the smallest subnormal */
            (2.980_232_2e-8, 0x0000),     /* half of it: to even, zero */
            (1.0 + 1.0 / 2048.0, 0x3c00), /* halfway between 1 and the next: even */
            (1.0 + 3.0 / 2048.0, 0x3c02), /* halfway, odd below: up */
        ];
        for (v, h) in cases {
            assert_eq!(f32_to_f16(v), h, "{v}");
        }
        assert_eq!(f32_to_f16(f32::NAN) & 0x7c00, 0x7c00);
        assert_ne!(f32_to_f16(f32::NAN) & 0x3ff, 0, "a NaN stays a NaN");
    }

    #[test]
    fn the_clear_colour_rounds_like_util_pack_color() {
        assert_eq!(pack_rgba8([1.0, 0.0, 0.0, 1.0]), 0xff00_00ff);
        assert_eq!(pack_rgba8([0.0, 1.0, 0.0, 0.5]), 0x8000_ff00, "0.5 * 255 = 127.5: to even, 128");
        assert_eq!(pack_rgba8([2.0, -1.0, f32::NAN, 0.25]), 0x4000_00ff, "clamped; 63.75 rounds to 64");
        assert_eq!(pack_rgba8([0.125, 0.125, 0.125, 1.0]), 0xff20_2020, "31.875 -> 32");
    }

    #[test]
    fn a_colour_mask_and_a_colour_write_off() {
        let mut d = draw();
        d.color_mask = 0x7;
        assert_eq!(job_state(&d).unwrap().colormask, 0x7);
        d.color_write = false;
        assert_eq!(job_state(&d).unwrap().colormask, 0);
    }

    /// The per-RT blend enables and write masks (`rt_masks`): one target
    /// keeps the single state; several leave integer, 32F and absent RTs out
    /// of BLEND_ENABLES and mask every channel of an absent RT.
    #[test]
    fn per_rt_blend_enables_and_write_masks() {
        let mut d = draw();
        d.blend = true;
        (d.blend_src_rgb, d.blend_dst_rgb, d.blend_src_alpha, d.blend_dst_alpha) = (1, 1, 1, 1);
        let st = job_state(&d).unwrap();
        assert!(st.blend_enabled && !st.rt_blend_own && !st.rt_colormask_own, "one target: as before");
        let t = |gpu, format| GlesDrawTarget { gpu, w: 64, h: 64, format, out_shift: 0 };
        d.targets[0] = t(d.target_gpu, d.target_format);
        d.targets[1] = t(0x0200_0000, GLES_SURF_RGBA32F);
        d.targets[2] = t(0x0300_0000, GLES_SURF_RGBA8UI);
        d.targets[3] = t(0x0400_0000, GLES_SURF_RGBA16F);
        d.num_targets = 4;
        let st = job_state(&d).unwrap();
        assert_eq!((st.rt_blend_own, st.rt_blend_mask), (true, 0b1001), "32F RT 1 and integer RT 2 do not blend");
        assert!(!st.rt_colormask_own, "every RT has a colour buffer");
        /* glDrawBuffers(ATT0, NONE, ATT2): RT 1 a gap, RT 3 past the list */
        d.targets[1] = GlesDrawTarget::ZERO;
        d.targets[2] = t(0x0300_0000, GLES_SURF_RGBA8888);
        d.targets[3] = GlesDrawTarget::ZERO;
        d.num_targets = 3;
        d.color_mask = 0b0101;
        let st = job_state(&d).unwrap();
        assert_eq!(st.rt_blend_mask, 0b0101);
        assert_eq!(
            (st.rt_colormask_own, st.rt_colormask),
            (true, 0b0101 << 4),
            "RT 2 writes R and B; RTs 1 and 3 nothing"
        );
        d.blend = false;
        let st = job_state(&d).unwrap();
        assert!(!st.blend_enabled && !st.rt_blend_own);
    }

    /// An integer target 0 beside a blended RGBA8 target 1 (draw.rs
    /// `draw_blends_a_target`): RT 1 alone blends; a factor reading the
    /// destination alpha is refused by name (target 0's alpha width is not
    /// the blended target's).
    #[test]
    fn an_integer_target_0_leaves_target_1_blending() {
        let mut d = draw();
        d.blend = true;
        (d.blend_src_rgb, d.blend_dst_rgb, d.blend_src_alpha, d.blend_dst_alpha) =
            (SHC_BF_SRC_ALPHA as u8, SHC_BF_INV_SRC_ALPHA as u8, 1, 1);
        d.target_format = GLES_SURF_RGBA8I;
        d.target_alpha_bits = 0;
        let t = |gpu, format| GlesDrawTarget { gpu, w: 64, h: 64, format, out_shift: 0 };
        d.targets[0] = t(d.target_gpu, d.target_format);
        d.targets[1] = t(0x0200_0000, GLES_SURF_RGBA8888);
        d.num_targets = 2;
        let st = job_state(&d).unwrap();
        assert!(st.blend_enabled);
        assert_eq!((st.rt_blend_own, st.rt_blend_mask), (true, 0b0010), "RT 1 blends, integer RT 0 does not");
        assert_eq!((st.rgb_src, st.rgb_dst), (V3D_BLEND_FACTOR_SRC_ALPHA, V3D_BLEND_FACTOR_INV_SRC_ALPHA));
        for f in [SHC_BF_DST_ALPHA, SHC_BF_INV_DST_ALPHA, SHC_BF_SRC_ALPHA_SATURATE] {
            d.blend_src_rgb = f as u8;
            assert!(job_state(&d).is_err(), "factor {f:#x} reads RT 1's alpha: refused");
        }
    }

    #[test]
    fn depth_off_is_always_and_no_write() {
        let mut d = draw();
        d.depth_write = true;
        let st = job_state(&d).unwrap();
        assert!(!st.depth_enabled && !st.depth_writemask);
        assert_eq!(st.depth_func, V3D_COMPARE_FUNC_ALWAYS);
        d.depth_test = true;
        let st = job_state(&d).unwrap();
        assert!(st.depth_enabled && st.depth_writemask);
        assert_eq!(st.depth_func, GLES_CMP_LESS);
    }

    /// A colour format with fewer than 8 alpha bits is drawn (dEQP lifetime's
    /// RGBA4 renderbuffer, gl_test 67's RGB texture). With none (GL_RGB,
    /// GL_RGB565) no draw writes alpha, whatever the GL mask, so the stored
    /// alpha stays the 1 the job loads; with 1 or 4 the GL mask is kept.
    #[test]
    fn a_format_with_fewer_alpha_bits_is_drawn_and_one_with_none_keeps_alpha() {
        for (bits, mask, want) in
            [(8u8, 0xfu8, 0xfu32), (4, 0xf, 0xf), (1, 0xf, 0xf), (0, 0xf, 0x7), (0, 0b1001, 0b0001), (0, 0b1000, 0)]
        {
            let mut d = draw();
            d.target_alpha_bits = bits;
            d.color_mask = mask;
            assert_eq!(refusal(&d), None, "{bits} alpha bits");
            assert_eq!(job_state(&d).unwrap().colormask, want, "{bits} alpha bits, GL mask {mask:#b}");
        }
    }

    /// An XRGB8888 target (a window or EGLImage whose bytes are B,G,R,X) is
    /// drawn: the job swaps R and B at the TLB's load and store (backend.rs),
    /// and with no alpha (the GL core reports 0 bits) nothing writes alpha.
    #[test]
    fn an_xrgb_target_is_drawn_without_alpha_writes() {
        let mut d = draw();
        (d.target_format, d.target_alpha_bits) = (GLES_SURF_XRGB8888, 0);
        assert_eq!(refusal(&d), None);
        assert_eq!(job_state(&d).unwrap().colormask, 0x7);
    }

    /// One distinct reason per refusal: they are what the board run's log
    /// is bucketed on.
    #[test]
    fn every_refusal_has_its_own_reason() {
        /* each case: how to break the plain draw, and a word its reason names */
        type Case = (fn(&mut GlesDraw), &'static str);
        let cases: [Case; 2] = [(|d| d.target_format = 99, "does not know"), (|d| d.samples = 2, "sample count")];
        let mut seen: std::vec::Vec<&str> = std::vec::Vec::new();
        assert_eq!(refusal(&draw()), None, "the plain draw is drawn");
        for (make, word) in cases {
            let mut d = draw();
            make(&mut d);
            let r = refusal(&d).expect("refused");
            assert!(r.contains(word), "{r}");
            assert!(!seen.contains(&r), "{r} twice");
            seen.push(r);
        }
        /* a clear is not refused for what only a draw needs */
        let mut d = draw();
        (d.index_count, d.prim, d.num_textures) = (0, GLES_PRIM_POINTS, 1);
        assert_eq!(refusal(&d), None);
    }

    /// glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) (review R-09): the GL
    /// core's list starts at attachment 1 (`out_shift` 1). Neither the draw
    /// nor a clear of it is refused: the back end draws it in draw-buffer
    /// order ([`draw_buffer_order`]), which is not refused either.
    #[test]
    fn a_draw_whose_draw_buffer_0_is_none_is_supported() {
        let mut d = GlesDraw::ZERO;
        d.target_gpu = 0x2000;
        d.num_targets = 1;
        d.index_count = 3;
        d.targets[0] = GlesDrawTarget { gpu: 0x2000, w: 8, h: 8, format: GLES_SURF_RGBA8888, out_shift: 1 };
        assert_eq!(unsupported(&d), None, "a shifted draw is drawn");
        d.targets[0].out_shift = 0;
        assert_eq!(unsupported(&d), None);
        (d.targets[0].out_shift, d.index_count, d.do_clear) = (1, 0, true);
        assert_eq!(unsupported(&d), None, "a shifted clear is drawn");
        /* the same draw in draw-buffer order */
        (d.targets[0].out_shift, d.index_count, d.do_clear) = (1, 3, false);
        let r = draw_buffer_order(&d).expect("a shifted list moves");
        assert_eq!((refusal(&r), unsupported(&r)), (None, None));
    }

    /// [`draw_buffer_order`]: RT n is draw buffer n. {NONE, ATT1, NONE,
    /// ATT3} comes as targets [ATT1, gap, ATT3] with out_shift 1, and leaves
    /// as RT 0 none, RT 1 ATT1, RT 2 none, RT 3 ATT3; the frame's size and
    /// RT 0's format stay; the clear and per-target masks move with the
    /// targets. An unshifted list, and one past four targets, do not move.
    #[test]
    fn draw_buffer_order_puts_rt_n_at_draw_buffer_n() {
        let t = |gpu, format, out_shift| GlesDrawTarget { gpu, w: 24, h: 16, format, out_shift };
        let mut d = GlesDraw::ZERO;
        (d.target_gpu, d.target_w, d.target_h, d.target_format) = (0x1000, 24, 16, GLES_SURF_RGBA16F);
        d.target_alpha_bits = 8;
        d.targets[0] = t(0x1000, GLES_SURF_RGBA16F, 1);
        d.targets[2] = t(0x3000, GLES_SURF_RGBA8UI, 0);
        d.num_targets = 3;
        d.index_count = 6;
        d.per_target_mask = true;
        d.target_color_mask = [0xf, 0, 0x3, 0];
        d.clear_target_mask = 0b100;
        assert_eq!(unsupported(&d), None, "the back end orders it, not refuses it");

        let r = draw_buffer_order(&d).expect("a shifted list moves");
        let gpus: Vec<u64> = r.targets.iter().map(|t| t.gpu).collect();
        assert_eq!((r.target_gpu, r.num_targets, gpus), (0, 4, vec![0, 0x1000, 0, 0x3000]));
        assert!(r.targets.iter().all(|t| t.out_shift == 0), "nothing left to shift");
        assert_eq!((r.targets[1].format, r.targets[3].format), (GLES_SURF_RGBA16F, GLES_SURF_RGBA8UI));
        assert_eq!(
            (r.target_w, r.target_h, r.target_format, r.target_alpha_bits),
            (24, 16, GLES_SURF_RGBA16F, 8),
            "the frame and RT 0's format are the first written attachment's"
        );
        assert_eq!(r.clear_target_mask, 0b1000, "target 2 is draw buffer 3");
        assert_eq!(r.target_color_mask, [0, 0xf, 0, 0x3]);
        assert_eq!(refusal(&r), None);
        assert_eq!(unsupported(&r), None);
        /* RT 0 and RT 2 have no colour buffer: every channel masked off */
        let st = job_state(&GlesDraw { blend: false, color_write: true, color_mask: 0xf, ..r }).unwrap();
        assert!(st.rt_colormask_own);
        assert_eq!(st.rt_colormask & 0xf0, 0, "RT 2's nibble");

        /* glClear (mask 0, every draw buffer) and a clear of a dropped draw
         * buffer only (bit 7) keep their meaning */
        for m in [0, 0x80] {
            assert_eq!(draw_buffer_order(&GlesDraw { clear_target_mask: m, ..d }).unwrap().clear_target_mask, m);
        }
        /* {NONE, NONE, NONE, ATT3}: one target, shift 3 */
        let mut e = GlesDraw::ZERO;
        (e.target_gpu, e.target_w, e.target_h) = (0x4000, 24, 16);
        e.targets[0] = t(0x4000, GLES_SURF_RGBA8888, 3);
        e.num_targets = 1;
        let r = draw_buffer_order(&e).unwrap();
        assert_eq!((r.num_targets, r.targets[3].gpu, r.targets[0].gpu), (4, 0x4000, 0));

        /* nothing to move; a malformed list past four targets is left to the refusals */
        d.targets[0].out_shift = 0;
        assert!(draw_buffer_order(&d).is_none());
        d.targets[0].out_shift = 2;
        assert!(draw_buffer_order(&d).is_none(), "3 targets + shift 2 is past four");
    }

    /// Alpha-to-coverage is legal GL state the backend cannot render yet:
    /// it is refused by [`unsupported`] (the backend returns -ENOTSUP), not
    /// by [`refusal`] (-EINVAL, a malformed draw or a core bug). Its reason
    /// is its own string, apart from every [`refusal`] reason.
    #[test]
    fn alpha_to_coverage_is_a_gap_not_a_malformed_draw() {
        assert_eq!(unsupported(&draw()), None, "the plain draw is drawn");
        let mut d = draw();
        (d.samples, d.alpha_to_coverage) = (4, true);
        assert_eq!(refusal(&d), None, "not a malformed draw");
        assert_eq!(unsupported(&d), Some("alpha-to-coverage is not implemented"));
        /* its reason is none of the refusal reasons */
        let mut other = draw();
        other.target_format = 99;
        assert_ne!(refusal(&other), unsupported(&d));
    }

    /// The GL core's second index list in one draw is legal state the
    /// backend does not record yet: [`unsupported`], not [`refusal`]; a clear
    /// (no indices) is not refused for it.
    #[test]
    fn a_second_index_list_is_a_gap_not_a_malformed_draw() {
        let mut d = draw();
        d.index_count2 = 3;
        assert_eq!(refusal(&d), None, "not a malformed draw");
        assert_eq!(unsupported(&d), Some("a second index list in one draw is not implemented"));
        d.index_count = 0;
        assert_eq!(unsupported(&d), None, "a clear");
    }

    /// Every ES 3.0 colour surface the backend renders (int-rt-v3d) has
    /// Mesa's row (`rt_format`'s citations of v3dx_format_table.c and
    /// v3dx_rcl.c): the output image format, the internal type and bpp, the
    /// INT clamp on the integer rows and NONE on the rest, and bytes a
    /// pixel equal to the GL core's; a draw into any of them is not refused.
    /// The sRGB surface's row is the TLB's SRGB8_ALPHA8 over a 16F tile
    /// buffer at 64 bpp, clamped NORM (v3dx_format_table.c:250-259,
    /// v3dx_rcl.c:400-401); a draw into it is not refused. RGB10_A2's is
    /// the TLB's RGB10_A2 (3) over the same 16F tile buffer, clamped NONE
    /// (v3dx_format_table.c:71, :250-259; docs/notes/v3d-rgb10a2.md (b)).
    #[test]
    fn every_colour_surface_has_mesas_row() {
        /* (surface, output image format, internal type, bpp, clamp) */
        let rows: [(u8, u32, u32, u32, u32); 30] = [
            (GLES_SURF_RGBA8888, 27, 2, 0, 0),
            (GLES_SURF_XRGB8888, 27, 2, 0, 0),
            (GLES_SURF_RGB565, 7, 2, 0, 0),
            (GLES_SURF_RGBA16F, 18, 6, 1, 0),
            (GLES_SURF_R16F, 20, 6, 1, 0),
            (GLES_SURF_R32F, 11, 10, 0, 0),
            (GLES_SURF_R8I, 33, 0, 0, 3),
            (GLES_SURF_R8UI, 36, 1, 0, 3),
            (GLES_SURF_R16I, 23, 4, 0, 3),
            (GLES_SURF_R16UI, 26, 5, 0, 3),
            (GLES_SURF_R32I, 14, 8, 0, 3),
            (GLES_SURF_R32UI, 17, 9, 0, 3),
            (GLES_SURF_RG8I, 32, 0, 0, 3),
            (GLES_SURF_RG8UI, 35, 1, 0, 3),
            (GLES_SURF_RG16I, 22, 4, 0, 3),
            (GLES_SURF_RG16UI, 25, 5, 0, 3),
            (GLES_SURF_RG32I, 13, 8, 1, 3),
            (GLES_SURF_RG32UI, 16, 9, 1, 3),
            (GLES_SURF_RGBA8I, 31, 0, 0, 3),
            (GLES_SURF_RGBA8UI, 34, 1, 0, 3),
            (GLES_SURF_RGBA16I, 21, 4, 1, 3),
            (GLES_SURF_RGBA16UI, 24, 5, 1, 3),
            (GLES_SURF_RGBA32I, 12, 8, 2, 3),
            (GLES_SURF_RGBA32UI, 15, 9, 2, 3),
            (GLES_SURF_RGB10_A2UI, 2, 5, 1, 3),
            (GLES_SURF_SRGB8_A8, 0, 6, 1, 1),
            (GLES_SURF_RGB10_A2, 3, 6, 1, 0),
            /* v3dx_format_table.c:96, :101, :146; the type and bpp :253-262, :319-326 */
            (GLES_SURF_RG32F, 10, 10, 1, 0),
            (GLES_SURF_RGBA32F, 9, 10, 2, 0),
            (GLES_SURF_R11F_G11F_B10F, 8, 6, 1, 0),
        ];
        for (surf, output, ty, bpp, clamp) in rows {
            let name = gles_surf_name(surf);
            let r = rt_format(surf).unwrap_or_else(|| panic!("{name}: a row"));
            assert_eq!((r.output, r.internal_type, r.internal_bpp, r.clamp), (output, ty, bpp, clamp), "{name}");
            assert_eq!(r.bytes, gles_surf_bytes_per_pixel(surf), "{name}: bytes a pixel");
            assert_eq!(r.clamp == V3D_RENDER_TARGET_CLAMP_INT, gles_surf_is_integer(surf), "{name}: INT clamp");
            assert_eq!(r.clamp == V3D_RENDER_TARGET_CLAMP_NORM, gles_surf_is_srgb(surf), "{name}: NORM clamp");
            assert_eq!(refusal(&GlesDraw { target_format: surf, ..draw() }), None, "{name}: drawn");
            assert_eq!(typed(surf), surf > GLES_SURF_RGB565, "{name}: typed");
        }
        assert_eq!(rt_format(99), None);
        assert_eq!(rt_row(99), RGBA8_ROW);
    }

    /// The clear words of each internal type, as v3d_tlb_clear packs them
    /// (`clear_words`): an integer clear is raw bits narrowed to the
    /// channel, a float one halves or floats, the ES 2.0 formats their one
    /// RGBA8 word.
    #[test]
    fn clear_words_pack_as_the_tlb_clear_does() {
        let ints = [1u32, -2i32 as u32, 0x1_0003, 0xffff_fff4].map(f32::from_bits);
        assert_eq!(clear_words(GLES_SURF_RGBA8I, ints), [0xf403_fe01, 0, 0, 0], "a byte a channel");
        assert_eq!(clear_words(GLES_SURF_R8UI, ints), [0xf403_fe01, 0, 0, 0], "the same packing, one channel read");
        assert_eq!(clear_words(GLES_SURF_RGBA16UI, ints), [0xfffe_0001, 0xfff4_0003, 0, 0], "16 bits a channel");
        assert_eq!(clear_words(GLES_SURF_RG16I, ints), [0xfffe_0001, 0xfff4_0003, 0, 0]);
        assert_eq!(
            clear_words(GLES_SURF_RGB10_A2UI, ints),
            [0xfffe_0001, 0xfff4_0003, 0, 0],
            "16UI in the tile buffer"
        );
        assert_eq!(clear_words(GLES_SURF_RGBA32I, ints), ints.map(f32::to_bits), "the words as they are");
        assert_eq!(clear_words(GLES_SURF_R32UI, ints), ints.map(f32::to_bits));
        let f = [1.0f32, 0.5, -2.0, 0.0];
        assert_eq!(clear_words(GLES_SURF_RGBA16F, f), [0x3800_3c00, 0x0000_c000, 0, 0], "halves, two a word");
        /* the sRGB surface: the same halves of the linear colour, clamped to [0, 1] (the TLB encodes at the store) */
        assert_eq!(clear_words(GLES_SURF_SRGB8_A8, f), [0x3800_3c00, 0x0000_0000, 0, 0], "linear halves, clamped");
        assert_eq!(clear_words(GLES_SURF_SRGB8_A8, [f32::NAN, 0.5, 2.0, 1.0]), [0x3800_0000, 0x3c00_3c00, 0, 0]);
        /* RGB10_A2: halves over the same 16F tile buffer, clamped to [0, 1]
         * like the sRGB surface's (a fixed-point buffer, ES 3.0 4.2.3); the
         * store packs them to 10/10/10/2 */
        assert_eq!(clear_words(GLES_SURF_RGB10_A2, f), [0x3800_3c00, 0x0000_0000, 0, 0], "fixed point, clamped");
        assert_eq!(
            clear_words(GLES_SURF_RGB10_A2, [1.5, -0.25, 0.75, f32::NAN]),
            [0x0000_3c00, 0x0000_3a00, 0, 0],
            "out of range: 1.5 to 1, -0.25 to 0, 0.75 kept, NaN to 0"
        );
        assert_eq!(clear_words(GLES_SURF_RGB10_A2, [0.0, 0.5, 1.0, 1.0]), [0x3800_0000, 0x3c00_3c00, 0, 0]);
        assert_eq!(clear_words(GLES_SURF_R16F, f), [0x3800_3c00, 0x0000_c000, 0, 0]);
        /* 32F: the floats' bits; in a color-buffer-float build one word a
         * channel the pixel has, elsewhere the four raw words */
        let b = f.map(f32::to_bits);
        if F32_CLEAR_AS_MESA {
            assert_eq!(clear_words(GLES_SURF_R32F, f), [b[0], 0, 0, 0]);
            assert_eq!(clear_words(GLES_SURF_RG32F, f), [b[0], b[1], 0, 0]);
        } else {
            assert_eq!(clear_words(GLES_SURF_R32F, f), b);
            assert_eq!(clear_words(GLES_SURF_RG32F, f), b);
        }
        assert_eq!(clear_words(GLES_SURF_RGBA32F, f), b);
        /* R11F_G11F_B10F: four halves like RGBA16F, not clamped; the store packs them */
        assert_eq!(clear_words(GLES_SURF_R11F_G11F_B10F, f), [0x3800_3c00, 0x0000_c000, 0, 0]);
        let rgba = [1.0f32, 0.0, 0.0, 1.0];
        assert_eq!(clear_words(GLES_SURF_RGBA8888, rgba), [0xff00_00ff, 0, 0, 0], "the ES 2.0 word");
        assert_eq!(clear_words(GLES_SURF_RGB565, rgba), [0xff00_00ff, 0, 0, 0]);
        assert_eq!(clear_words(99, rgba), [0xff00_00ff, 0, 0, 0]);
    }

    /// The quad takes the target and the clear's values from the draw it
    /// comes with and nothing else: that draw may be an application's, with
    /// its own blend, cull, textures, arrays and scissor.
    #[test]
    fn the_clear_quad_takes_nothing_from_an_applications_draw() {
        let mut d = draw();
        d.blend = true;
        d.cull = GLES_CULL_CW;
        d.polygon_offset = true;
        d.num_textures = 3;
        d.num_attribs = 5;
        d.index_cpu = 8 as *const core::ffi::c_void;
        (d.scissor, d.scissor_rect) = (true, [1, 2, 3, 4]);
        (d.depth_test, d.depth_write, d.depth_func) = (true, true, GLES_CMP_LESS);
        d.viewport = [5, 6, 7, 8];
        d.clear_color_mask = 0b0110;
        let fs = ShcShader::ZERO;
        let p = ClearProg { fs: &fs, code_gpu: 0x4000, location: 2 };
        let (v, c) = (clear_quad_vertices(0.5), [0.1, 0.2, 0.3, 0.4]);
        let b = QuadBuffers { colour: true, depth: false, stencil: false };
        let q = clear_quad_draw(&d, b, false, &p, &v, &c);
        assert!(!q.blend && q.cull == GLES_CULL_NONE && !q.polygon_offset);
        assert_eq!((q.num_textures, q.num_attribs, q.attribs[0].vi_reg), (0, 1, 2));
        assert!(q.index_cpu.is_null() && q.index_buf_gpu == 0);
        assert!(!q.scissor, "a fused draw's scissor is not the clear's");
        assert!(!q.depth_test && !q.depth_write && !q.stencil);
        assert_eq!(q.viewport, [0, 0, 64, 64], "the whole target");
        assert_eq!((q.color_write, q.color_mask), (true, 0b0110));
        assert_eq!((q.fs, q.fs_usc_gpu), (&fs as *const ShcShader, 0x4000));
        assert_eq!((q.target_gpu, q.target_w, q.target_h, q.flip_y), (d.target_gpu, 64, 64, true));
        assert!(!q.do_clear && !q.clear_quad, "the quad is a draw, not a clear");
        let st = job_state(&q).expect("the quad's state translates");
        assert!(!st.blend_enabled && !st.scissor && !st.depth_enabled);
        /* scissored: the clear's own box */
        let q = clear_quad_draw(&d, b, true, &p, &v, &c);
        assert_eq!((q.scissor, q.scissor_rect), (true, [1, 2, 3, 4]));
    }

    /// A stencil clear drawn by the quad writes under the glClear's write
    /// mask, on both faces, not under the mask of the draw it is fused into:
    /// gl_test 9 frame 5 clears with 0xff, then draws with glStencilMask(0xfe),
    /// and the quad took 0xfe and kept bit 0 (the Pi 4, 2026-09-24). 0 means
    /// "not given" and falls back to the draw's (src/backend.h).
    #[test]
    fn a_fused_stencil_clear_uses_the_clears_write_mask() {
        let mut d = draw();
        (d.stencil, d.stencil_write_mask, d.stencil_back_write_mask) = (true, 0xfe, 0xfe);
        (d.do_clear_stencil, d.clear_stencil, d.clear_stencil_write_mask) = (true, 0, 0xff);
        let fs = ShcShader::ZERO;
        let p = ClearProg { fs: &fs, code_gpu: 0x4000, location: 2 };
        let (v, c) = (clear_quad_vertices(1.0), [0.0; 4]);
        let b = QuadBuffers { colour: false, depth: false, stencil: true };
        let q = clear_quad_draw(&d, b, false, &p, &v, &c);
        assert_eq!((q.stencil_write_mask, q.stencil_back_write_mask), (0xff, 0xff), "the clear's mask");
        assert_eq!((q.stencil_ref, q.stencil_dppass), (0, GLES_SOP_REPLACE));
        d.clear_stencil_write_mask = 0;
        let q = clear_quad_draw(&d, b, false, &p, &v, &c);
        assert_eq!((q.stencil_write_mask, q.stencil_back_write_mask), (0xfe, 0xfe), "0: not given");
    }

    /// The clear quad's masks follow each target's channels: RT 0 in
    /// `color_mask`, RT 1..3 in their own nibbles, an RT with no colour
    /// buffer 0; one target or a quad with every channel keeps the single
    /// state, and a quad that writes no colour is left alone.
    #[test]
    fn a_clear_quad_writes_only_each_targets_channels() {
        let mut d = draw();
        d.num_targets = 4;
        for k in 0..4 {
            d.targets[k] =
                GlesDrawTarget { gpu: 0x0100_0000 + 0x1_0000 * k as u64, w: 64, h: 64, ..GlesDrawTarget::ZERO };
        }
        d.targets[2].gpu = 0;
        d.target_alpha_bits_rt = [8, 0, 8, 0];
        d.clear_color_mask = 0b1101;
        let fs = ShcShader::ZERO;
        let p = ClearProg { fs: &fs, code_gpu: 0x4000, location: 2 };
        let (v, c) = (clear_quad_vertices(0.5), [0.1, 0.2, 0.3, 0.4]);
        let b = QuadBuffers { colour: true, depth: false, stencil: false };
        let q0 = clear_quad_draw(&d, b, true, &p, &v, &c);
        assert_eq!(q0.target_alpha_bits_rt, [8, 0, 8, 0], "the quad keeps each target's alpha width");
        /* RGBA8, R8, (GL_NONE), RG8 */
        let mut q = q0;
        limit_quad_channels(&mut q, &[0, 0xe, 0, 0xc]);
        assert_eq!(q.color_mask, 0b1101);
        assert!(q.per_target_mask);
        assert_eq!(q.target_color_mask, [0b1101, 0b0001, 0, 0b0001]);
        let st = job_state(&q).expect("the quad's state translates");
        assert!(st.rt_colormask_own);
        assert_eq!(st.rt_colormask, 0b0001_0000_0001, "RT 1 R, RT 2 nothing, RT 3 R of its R and G");
        /* an R8 frame target */
        let mut q = q0;
        limit_quad_channels(&mut q, &[0xe, 0, 0, 0]);
        assert_eq!((q.color_mask, q.target_color_mask), (0b0001, [0b0001, 0b1101, 0, 0b1101]));
        /* every channel there: unchanged */
        let mut q = q0;
        limit_quad_channels(&mut q, &[0; 4]);
        assert!(!q.per_target_mask && q.color_mask == 0b1101);
        /* one target: RT 0 alone, the single state */
        let mut one = q0;
        one.num_targets = 1;
        limit_quad_channels(&mut one, &[0x8, 0xe, 0, 0]);
        assert!(!one.per_target_mask && one.color_mask == 0b0101);
        /* no colour: nothing */
        let mut z = clear_quad_draw(&d, QuadBuffers { colour: false, depth: true, stencil: false }, true, &p, &v, &c);
        limit_quad_channels(&mut z, &[0xe; 4]);
        assert!(!z.per_target_mask && z.color_mask == 0);
    }

    /// z = 2 * depth - 1 (st_cb_clear.c:309), so the depth range (0, 1)
    /// gives the clear depth back.
    #[test]
    fn the_quad_sits_at_the_clear_depth() {
        for (depth, z) in [(0.0, -1.0), (0.5, 0.0), (1.0, 1.0), (0.25, -0.5)] {
            assert!(clear_quad_vertices(depth).iter().all(|v| v[2] == z && v[3] == 1.0), "{depth}");
        }
        let v = clear_quad_vertices(0.5);
        let (xs, ys): (std::vec::Vec<f32>, std::vec::Vec<f32>) = v.iter().map(|v| (v[0], v[1])).unzip();
        assert!(xs.iter().all(|x| x.abs() == 1.0) && ys.iter().all(|y| y.abs() == 1.0), "the clip-space square");
    }

    #[test]
    fn zs_use_separates_reading_from_writing() {
        let mut d = draw();
        assert_eq!(zs_use(&d), (false, false, false, false));
        d.depth_test = true;
        assert_eq!(zs_use(&d), (true, false, false, false));
        d.depth_write = true;
        assert_eq!(zs_use(&d), (true, false, true, false));
        d.stencil = true;
        assert_eq!(zs_use(&d), (true, true, true, false), "a zero write mask writes no stencil");
        d.stencil_back_write_mask = 1;
        assert_eq!(zs_use(&d), (true, true, true, true));
    }
}
