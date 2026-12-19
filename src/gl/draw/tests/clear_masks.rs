// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glClear with the write masks and the scissor box GL applies to a clear the same state it applies to a draw. These pin what reaches the backend; what the pixels end up as needs the GPU..

use super::*;

/// A buffer whose write mask is entirely off is not cleared at all.
/// `glDepthMask(GL_FALSE); glClear(GL_DEPTH_BUFFER_BIT);` changes nothing.
#[test]
fn a_clear_of_a_fully_masked_buffer_does_nothing() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glDepthMask(GL_FALSE_B);
        crate::gl::state::glStencilMask(0);
        crate::gl::state::glColorMask(GL_FALSE_B, GL_FALSE_B, GL_FALSE_B, GL_FALSE_B);
        crate::gl::state::glClearDepthf(0.5);
        crate::gl::state::glClearStencil(3);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(gl.draws().len(), 0, "nothing at all reaches the backend");
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* and the clear does not turn up behind a later draw either */
    let d = draw_tri(&gl).draw;
    assert!(!d.do_clear && !d.do_clear_depth && !d.do_clear_stencil);
}

/// Each mask is read on its own: a masked depth buffer does not stop the
/// colour clear.
#[test]
fn a_clear_masks_each_buffer_separately() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glDepthMask(GL_FALSE_B);
        crate::gl::state::glClearColor(0.25, 0.5, 0.75, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    let d = one(&gl).draw;
    assert!(d.do_clear, "the colour clear still happens");
    assert_eq!(d.clear_rgba, [0.25, 0.5, 0.75, 1.0]);
    assert!(!d.do_clear_depth, "the depth mask is off");
    assert!(!d.clear_quad, "no scissor: the background object is the cheap path");
}

/// The stencil-mask idiom: clear, write the mask with colour writes off,
/// then draw through it. The clear was issued with the colour mask on, so
/// turning the mask off for the pass that follows must not cancel it.
///
/// This is the exact shape of board cases 9 (stencil) and 13 (zls) on the
/// i.MX8MP, and of every stencil-then-cover program: the clear is fused
/// into the first draw, and the mask is read there instead of at glClear.
#[test]
fn a_clear_fused_into_a_draw_keeps_the_mask_it_was_called_with() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glClearColor(0.0, 0.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        /* the mask belongs to the stencil pass, not to the clear above */
        crate::gl::state::glColorMask(0, 0, 0, 0);
    }
    let d = draw_tri(&gl).draw;
    assert!(
        d.do_clear,
        "the colour clear was issued with every channel writable; the mask set afterwards \
         for the stencil pass must not cancel it, or every pixel the draws do not cover \
         keeps whatever the target held"
    );
    assert_eq!(d.clear_rgba, [0.0, 0.0, 0.0, 1.0]);
}

/// The audit, at the GL core: every piece of state a glClear depends on
/// is changed between the glClear and the draw it is fused into, and the
/// draw still carries the clear as it was issued -- the colour, depth and
/// stencil values, the colour mask, the stencil write mask, and the depth
/// mask's say on whether depth is cleared at all (on at the glClear, off
/// before the draw: it is cleared).
#[test]
fn a_fused_clear_carries_its_glclear_state_whatever_changes_before_the_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glEnable(GL_STENCIL_TEST);
        crate::gl::state::glClearColor(0.25, 0.5, 0.75, 1.0);
        crate::gl::state::glClearDepthf(0.5);
        crate::gl::state::glClearStencil(7);
        crate::gl::state::glColorMask(1, 0, 1, 0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        /* everything the clear used, changed before the draw */
        crate::gl::state::glClearColor(1.0, 0.0, 0.0, 0.0);
        crate::gl::state::glClearDepthf(1.0);
        crate::gl::state::glClearStencil(0);
        crate::gl::state::glColorMask(1, 1, 1, 1);
        crate::gl::state::glStencilMask(0x0f);
        crate::gl::state::glDepthMask(0);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.do_clear && d.do_clear_depth && d.do_clear_stencil, "all three fused into the draw");
    assert_eq!(d.clear_rgba, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(d.clear_depth, 0.5);
    assert_eq!(d.clear_stencil, 7);
    assert_eq!(d.clear_color_mask, 0b0101);
    assert_eq!(d.clear_stencil_write_mask, 0xff);
    assert_eq!((d.color_mask, d.stencil_write_mask), (0xf, 0x0f), "the draw's own masks are the draw's");
}

/// A stencil clear under glStencilMask(0) changes no bit, so it reaches
/// the backend as no stencil clear at all: `GlesDraw` uses
/// `clear_stencil_write_mask == 0` for "not given" (the backend then
/// falls back to the draw's mask), which is sound only because the GL
/// core never sends a stencil clear with an empty mask. Pinned here, the
/// producer's half of that contract (2026-09-24).
#[test]
fn a_stencil_clear_under_an_empty_mask_is_no_stencil_clear() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    /* the control: the same clear under 0xff does arrive, so the target
     * has stencil and a missing clear below is the mask's doing */
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glClearStencil(7);
        crate::gl::state::glClear(GL_STENCIL_BUFFER_BIT);
    }
    let c = draw_tri(&gl).draw;
    assert!(c.do_clear_stencil && c.clear_stencil_write_mask == 0xff, "the control clear arrives");
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glStencilMask(0);
        crate::gl::state::glClear(GL_STENCIL_BUFFER_BIT);
        crate::gl::state::glStencilMask(0xff);
    }
    let d = draw_tri(&gl).draw;
    assert!(!d.do_clear_stencil, "glStencilMask(0) + glClear(STENCIL) must write nothing");
    assert_eq!(d.clear_stencil_write_mask, 0, "and carries no mask the backend could take for one");
}

/// A stencil clear fused into the next draw carries the stencil write
/// mask of its own glClear, not the draw's: gl_test 9 frame 5 clears
/// under 0xff, sets glStencilMask(0xfe) and draws, and a clear taking the
/// draw's 0xfe left bit 0 of the previous frame's stencil standing (the
/// board read 0xff00ffff where the case wants 0xff000000, on Zephyr and
/// Linux alike).
#[test]
fn a_stencil_clear_fused_into_a_draw_keeps_its_own_write_mask() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glEnable(GL_STENCIL_TEST);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        crate::gl::state::glStencilMask(0xfe);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.do_clear_stencil, "the clear is fused into the draw");
    assert_eq!(d.clear_stencil_write_mask, 0xff, "the clear's mask, as glStencilMask had it at the glClear");
    assert_eq!((d.stencil_write_mask, d.stencil_back_write_mask), (0xfe, 0xfe), "the draw's own mask");
}

/// A clear carries the colour mask of its own glClear to the backend, in
/// `clear_color_mask` and not `color_mask`: fused into a draw, the draw's
/// mask is whatever was set afterwards. dEQP's color_clear masked_* cases
/// clear with a random partial mask and check every channel an earlier
/// clear wrote; a clear that writes all four fails them.
#[test]
fn a_clear_carries_the_colour_mask_of_its_own_glclear() {
    /* on its own (glFlush): a clear-only kick */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glColorMask(1, 0, 0, 1);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        let d = one(&gl).draw;
        assert!(d.do_clear);
        assert_eq!(d.clear_color_mask, 0b1001, "R and A, as glColorMask had them at the glClear");
    }
    /* fused into the next draw, with the mask changed in between */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glColorMask(0, 1, 1, 0);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glColorMask(1, 1, 1, 1);
        }
        let d = draw_tri(&gl).draw;
        assert!(d.do_clear);
        assert_eq!(d.clear_color_mask, 0b0110, "the clear's own mask");
        assert_eq!(d.color_mask, 0xf, "the draw's mask is the draw's");
    }
    /* every channel */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        let d = one(&gl).draw;
        assert_eq!(d.clear_color_mask, 0xf);
        assert!(d.do_clear && !d.clear_quad, "the full mask keeps the unchanged path: the background object");
    }
    /* an empty mask clears no colour: alone, nothing is kicked at all */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glColorMask(0, 0, 0, 0);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.draws().is_empty(), "a colour clear with every channel masked off does nothing");
    }
    /* ... and beside a depth clear, only the depth is cleared */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glColorMask(0, 0, 0, 0);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        let d = one(&gl).draw;
        assert!(!d.do_clear && d.do_clear_depth, "depth only");
        assert_eq!(d.clear_color_mask, 0, "no colour clear, so no channel");
    }
}

/// An empty scissor box clears nothing; a box that holds the whole target
/// is the same as no scissor and keeps the background object.
#[test]
fn a_clear_scissor_box_decides_between_nothing_the_background_and_a_quad() {
    /* empty */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glEnable(GL_SCISSOR_TEST);
            crate::gl::state::glScissor(2, 2, 0, 4);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        assert_eq!(gl.draws().len(), 0, "an empty box clears nothing");
    }
    /* the whole target */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glEnable(GL_SCISSOR_TEST);
            crate::gl::state::glScissor(0, 0, 16, 16);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        let d = one(&gl).draw;
        assert!(d.do_clear && !d.clear_quad, "the background object covers it");
    }
    /* narrower */
    {
        let gl = Gl::new(16, 16);
        basic(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            crate::gl::state::glEnable(GL_SCISSOR_TEST);
            crate::gl::state::glScissor(2, 3, 4, 5);
            crate::gl::state::glClearColor(1.0, 0.0, 0.0, 1.0);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glFlush();
        }
        let d = one(&gl).draw;
        assert!(d.clear_quad, "the background object has no scissor");
        assert!(d.scissor);
        assert_eq!(d.scissor_rect, [2, 3, 4, 5]);
        assert_eq!(d.clear_rgba, [1.0, 0.0, 0.0, 1.0]);
        assert!(d.color_write && d.do_clear);
        assert_eq!(d.index_count, 0, "the backend supplies the quad's geometry");
    }
}

/// `plan_clear` over depth mask x stencil write mask x scissor x
/// {D, S, D+S}: a depth/stencil clear changes only the buffers whose mask
/// is open, an empty box clears nothing, and it is a quad exactly when the
/// box is narrower than the target or only some stencil bits may change.
#[test]
fn plan_clear_depth_stencil_table() {
    const W: u32 = 16;
    const H: u32 = 16;
    let boxes: [Option<[GLint; 4]>; 7] = [
        None,
        Some([0, 0, 16, 16]),
        Some([-4, -4, 40, 40]),
        Some([2, 3, 4, 5]),
        Some([0, 0, 15, 16]),
        Some([5, 5, 0, 3]),
        Some([5, 5, 3, -1]),
    ];
    let mut seed = 0x2545_f491u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 16
    };
    let mut cases = 0;
    for round in 0..16 {
        for &scissor in &boxes {
            for bits in 1..4u8 {
                let (clear_d, clear_s) = (bits & 1 != 0, bits & 2 != 0);
                /* round 0 and 1 pin the open and the closed corners */
                let (depth_mask, swm) = match round {
                    0 => (true, 0xff),
                    1 => (false, 0),
                    _ => (rnd() & 1 != 0, [0u8, 0xff, rnd() as u8][(rnd() % 3) as usize]),
                };
                let pc = PendingClear {
                    depth: clear_d,
                    stencil: clear_s,
                    state: ClearState { color_mask: 0xf, depth_mask, stencil_write_mask: swm, scissor, target_mask: 0 },
                    ..PendingClear::NONE
                };
                let what =
                    format!("round {round} D={clear_d} S={clear_s} dmask={depth_mask} smask={swm:#x} box={scissor:?}");
                let want_d = clear_d && depth_mask;
                let want_s = clear_s && swm != 0;
                let empty = scissor.is_some_and(|b| b[2] <= 0 || b[3] <= 0);
                let plan = plan_clear(&pc, (W, H, true), true, true);
                if (!want_d && !want_s) || empty {
                    assert!(plan.is_none(), "{what}: nothing to clear");
                    cases += 1;
                    continue;
                }
                let cp = plan.unwrap_or_else(|| panic!("{what}: a clear was lost"));
                assert_eq!((cp.depth, cp.stencil, cp.color), (want_d, want_s, false), "{what}");
                let covers = scissor
                    .is_none_or(|b| b[0] <= 0 && b[1] <= 0 && b[0] + b[2] >= W as GLint && b[1] + b[3] >= H as GLint);
                assert_eq!(cp.scissor, !covers, "{what}: scissor");
                assert_eq!(cp.quad, !covers || (want_s && swm != 0xff), "{what}: quad");
                if cp.stencil {
                    assert_eq!(cp.stencil_write_mask, swm, "{what}");
                }
                cases += 1;
                /* a target without the buffer takes no clear of it */
                assert!(plan_clear(&pc, (W, H, true), false, false).is_none(), "{what}: no D/S buffer");
            }
        }
    }
    assert_eq!(cases, 16 * 7 * 3);
}

/// A stencil clear that may change only some bits cannot be the frame's
/// background object either, and the quad carries the write mask.
#[test]
fn a_stencil_clear_with_a_partial_write_mask_becomes_a_quad() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glStencilMask(0x0f);
        crate::gl::state::glClearStencil(7);
        crate::gl::state::glClear(GL_STENCIL_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    let d = one(&gl).draw;
    assert!(d.clear_quad);
    assert!(d.do_clear_stencil);
    assert_eq!(d.clear_stencil, 7);
    assert_eq!(d.stencil_write_mask, 0x0f);
    assert_eq!(d.stencil_back_write_mask, 0x0f);
    assert!(!d.do_clear, "colour is untouched");
}

/// A scissored clear in the middle of a frame is an object like any
/// other: it is recorded where GL put it, ahead of the draw that follows,
/// and does not force a flush.
#[test]
fn a_scissored_clear_is_recorded_before_the_draw_that_follows_it() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: the arrays the fixture set up are statics.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        crate::gl::state::glEnable(GL_SCISSOR_TEST);
        crate::gl::state::glScissor(1, 1, 2, 2);
        crate::gl::state::glClearColor(0.0, 1.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let v = gl.draws();
    assert_eq!(v.len(), 3, "draw, clear quad, draw");
    assert!(!v[0].draw.clear_quad && v[0].draw.index_count != 0);
    assert!(v[1].draw.clear_quad, "the clear sits between the two draws");
    assert_eq!(v[1].draw.scissor_rect, [1, 1, 2, 2]);
    assert!(!v[2].draw.clear_quad && v[2].draw.index_count != 0);
    assert!(!v[2].draw.do_clear, "the clear was not also fused into the draw");
}

#[test]
fn a_sequence_of_scissored_clears_keeps_every_one_of_them() {
    /* dEQP-EGL's colour-clear op, verbatim: disable dither, scissor to a
     * rectangle, set the colour, clear, and turn the scissor off again --
     * repeated with different rectangles and colours, with no draw
     * between, and then read back. The reference applies them in order,
     * so every one of them has to reach the surface. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    let ops = [
        ([1, 1, 4, 4], [1.0, 0.0, 0.0, 1.0]),
        ([2, 2, 8, 8], [0.0, 1.0, 0.0, 1.0]),
        ([0, 6, 16, 3], [0.0, 0.0, 1.0, 1.0]),
    ];
    // SAFETY: plain GL calls.
    unsafe {
        for (r, c) in ops {
            crate::gl::state::glDisable(GL_DITHER);
            crate::gl::state::glEnable(GL_SCISSOR_TEST);
            crate::gl::state::glScissor(r[0], r[1], r[2], r[3]);
            crate::gl::state::glClearColor(c[0], c[1], c[2], c[3]);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
            crate::gl::state::glDisable(GL_SCISSOR_TEST);
        }
        /* glReadPixels is what follows in dEQP; it has to settle them */
        gl_flush_pending_clear();
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let v = gl.draws();
    let clears: std::vec::Vec<_> = v.iter().filter(|d| d.draw.clear_quad || d.draw.do_clear).collect();
    assert_eq!(clears.len(), ops.len(), "one clear reached the surface per glClear, in order");
    for (i, (r, _)) in ops.iter().enumerate() {
        assert_eq!(clears[i].draw.scissor_rect, *r, "clear {i}");
    }
}
