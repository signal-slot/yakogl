// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! what the draw carries for a backend with fixed-function state.

use super::*;

#[test]
#[cfg(not(feature = "gpu-powervr"))] /* a PowerVR build refuses a draw whose variant it lacks */
fn the_draw_carries_the_blend_state_and_the_colour_mask() {
    /* The PowerVR blends in the fragment shader variant and reads none of
     * this; a GPU that blends in hardware (the Vivante PE) needs the
     * factors, the equations, the blend colour and the mask. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ZERO);
        glBlendEquationSeparate(GL_FUNC_SUBTRACT, GL_FUNC_ADD);
        glBlendColor(0.25, 0.5, 0.75, 1.0);
        glColorMask(1, 0, 1, 0);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.blend);
    assert_eq!(
        (d.blend_src_rgb as u32, d.blend_dst_rgb as u32),
        (map_blend_factor(GL_SRC_ALPHA), map_blend_factor(GL_ONE_MINUS_SRC_ALPHA))
    );
    assert_eq!(
        (d.blend_src_alpha as u32, d.blend_dst_alpha as u32),
        (map_blend_factor(GL_ONE), map_blend_factor(GL_ZERO))
    );
    assert_eq!(d.blend_eq_rgb as u32, SHC_BLEND_SUBTRACT);
    assert_eq!(d.blend_eq_alpha as u32, SHC_BLEND_ADD);
    assert_eq!(d.blend_color, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(d.color_mask, 0b0101, "bit 0 R, 1 G, 2 B, 3 A");
}

/// Each section of the GL core's draw is counted under its step
/// (draw_steps.rs) and the build is reported to the OSAL once: with a
/// clock that moves 1000 ns a read, each section's one lap is 1000 ns,
/// the textures' two (the sampled depth's resolve, then the samplers),
/// and the mock backend times nothing.
#[test]
fn a_draw_reports_each_gl_core_section_under_its_step() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.set_clock(Some((1_000_000, 1000)));
    gl.draw_stats_taken();
    let _ = draw_tri(&gl);
    let got = gl.draw_stats_taken();
    assert_eq!(got.len(), 1, "one report for one draw: {got:?}");
    for s in [Step::GlProgram, Step::GlUniforms, Step::GlAttribs, Step::GlState] {
        assert_eq!(got[0].ns[s as usize], 1000, "{s:?}: {got:?}");
    }
    assert_eq!(got[0].ns[Step::GlTextures as usize], 2000, "the depth resolve's lap and the samplers': {got:?}");
    assert_eq!(got[0].ns.iter().sum::<u64>(), 6000, "the mock backend times nothing: {got:?}");
    assert_eq!(got[0].untimed, 0);
    gl.set_clock(None);
}

/// With a PMU the OSAL reads, each section's counts go under its step
/// as its time does, in one report next to the times: a fake PMU whose
/// counter c moves 100 * (c + 1) a read gives each one-lap section that
/// count, the textures' two laps twice it. The event counters start just
/// below 2^32, so the laps cross their wrap.
#[test]
fn a_draw_reports_each_gl_core_sections_pmu_counts_under_its_step() {
    use crate::draw_steps::PMU_COUNTERS;
    use crate::testutil::FakePmu;
    let gl = Gl::new(16, 16);
    basic(&gl);
    let mut now = [0xFFFF_FF00u64; PMU_COUNTERS];
    now[0] = u64::MAX - 150;
    gl.set_pmu(Some((1_000_000, 1000)), Some(FakePmu { now, step: 100, cpu: 2, flip: false }));
    gl.draw_stats_taken();
    gl.draw_pmu_taken();
    let _ = draw_tri(&gl);
    let stats = gl.draw_stats_taken();
    let got = gl.draw_pmu_taken();
    assert_eq!((stats.len(), got.len()), (1, 1), "one report of each for one draw: {stats:?} {got:?}");
    assert_eq!(stats[0].ns[Step::GlProgram as usize], 1000, "the times are as without the PMU: {stats:?}");
    for c in 0..PMU_COUNTERS {
        let one = 100 * (c as u64 + 1);
        for s in [Step::GlProgram, Step::GlUniforms, Step::GlAttribs, Step::GlState] {
            assert_eq!(got[0].count[s as usize][c], one, "{s:?} counter {c}: {got:?}");
        }
        assert_eq!(got[0].count[Step::GlTextures as usize][c], 2 * one, "counter {c}: {got:?}");
        assert_eq!(got[0].count.iter().map(|r| r[c]).sum::<u64>(), 6 * one, "counter {c}: {got:?}");
    }
    assert_eq!((got[0].unread, got[0].event), (0, [0; PMU_COUNTERS]), "the OSAL fills in the events");
    gl.set_pmu(None, None);
}

/// A lap whose two PMU reads are of different CPUs keeps no counts: it
/// is `unread`, never zero. And an OSAL with a clock but no PMU gets no
/// PMU report at all.
#[test]
fn a_lap_across_two_cpus_is_unread_and_no_pmu_no_report() {
    use crate::draw_steps::PMU_COUNTERS;
    use crate::testutil::FakePmu;
    let gl = Gl::new(16, 16);
    basic(&gl);
    let fake = FakePmu { now: [0; PMU_COUNTERS], step: 10, cpu: 0, flip: true };
    gl.set_pmu(Some((1_000_000, 1000)), Some(fake));
    gl.draw_pmu_taken();
    let _ = draw_tri(&gl);
    let got = gl.draw_pmu_taken();
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].unread, 6, "every one of the six laps: {got:?}");
    assert!(got[0].count.iter().flatten().all(|&v| v == 0), "{got:?}");
    gl.set_clock(Some((1_000_000, 1000)));
    gl.draw_stats_taken();
    let _ = draw_tri(&gl);
    assert_eq!(gl.draw_stats_taken().len(), 1, "the times are still reported");
    assert_eq!(gl.draw_pmu_taken(), [], "no PMU, no PMU report");
    gl.set_clock(None);
}

#[test]
fn a_clear_only_kick_writes_every_channel() {
    let gl = Gl::new(16, 16);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    let d = one(&gl).draw;
    assert!(d.do_clear && d.color_write);
    assert_eq!(d.color_mask, 0xf);
}

#[test]
fn the_draw_says_how_wide_an_index_is() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    assert_eq!(draw_tri(&gl).draw.index_size, 0, "a sequential draw has no index buffer");
    let idx: [u16; 3] = [0, 1, 2];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0]);
    // SAFETY: the bound index buffer holds three u16 indices.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(one(&gl).draw.index_size, 2);
    /* a u8 array is widened to u16 by the GL core, so it stays 2 */
    // SAFETY: `idx` outlives the draw; three u8 indices.
    unsafe {
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        let bytes: [u8; 3] = [0, 1, 2];
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, bytes.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(one(&gl).draw.index_size, 2);
    let _ = idx;
}

#[test]
fn a_short_array_reaches_a_backend_that_fetches_it_untouched() {
    /* The GL core converts an array to float32 only when the backend
     * cannot read its source format (native_attrib_formats). */
    let gl = Gl::new(16, 16);
    let prog = gl.program("passthrough.vert", "uniform_color.frag");
    /* three vertices of four normalised shorts */
    let verts: [i16; 12] = [-32767, -32767, 0, 32767, 32767, -32767, 0, 32767, 0, 32767, 0, 32767];
    let bytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
    let vbo = buffer_with(GL_ARRAY_BUFFER, &bytes);
    // SAFETY: plain GL calls; the VBO holds the three vertices.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_SHORT, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
    }
    /* the mock takes float32 only: the array is converted into staging */
    let a = draw_tri(&gl).draw.attribs[0];
    assert_eq!(a.format, GLES_ATTRIBF_FLOAT32);
    assert_eq!((a.normalized, a.stride), (0, 16));
    assert_ne!(a.cpu, core::ptr::null(), "converted into the core's staging");

    gl.backend_like_gc7000();
    /* The buffer holds exactly three tightly packed elements of eight
     * bytes. Upstream's range check sizes the last element in float32
     * whatever the source format, so it refuses this draw; here the
     * element is the source format's (see build_common). */
    let a = draw_tri(&gl).draw.attribs[0];
    assert_eq!(a.format, GLES_ATTRIBF_SHORT, "read where it lies");
    assert_eq!((a.normalized, a.stride), (1, 8), "four shorts, tightly packed");
    assert_eq!(a.cpu, core::ptr::null(), "nothing was staged");
    assert_eq!(a.buffer_gpu, gl.ctx().buffer_record(vbo).unwrap().mem.gpu);
}

#[test]
fn a_none_draw_buffer_on_the_window_writes_and_clears_no_colour() {
    /* ES 3.0 4.2.1: "Specifying NONE as the draw buffer for a fragment
     * color will inhibit that fragment color from being written." The
     * window's glDrawBuffers({GL_NONE}) was accepted and ignored (review
     * R-22). Depth is still cleared and written. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls; one readable enum.
    unsafe {
        glDrawBuffers(1, [GL_NONE].as_ptr());
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    let d = draw_tri(&gl).draw;
    assert!(!d.color_write && d.color_mask == 0, "no colour written");
    assert!(!d.do_clear, "the colour buffer is not cleared");
    assert!(d.do_clear_depth, "the depth buffer is");
    // SAFETY: one readable enum.
    unsafe { glDrawBuffers(1, [GL_BACK].as_ptr()) };
    let d = draw_tri(&gl).draw;
    assert!(d.color_write && d.color_mask == 0xf, "GL_BACK writes again");
}

/// A clear is a command of the context that issued it (review R-04).
/// The pending clear was one process-wide record, and the C API's
/// gl_context_set_current did not flush it: context B's next draw took
/// context A's clear (A's colour in B's target) and A lost it. Now each
/// context has its own, and a switch through the C API flushes the
/// outgoing context's clear as eglMakeCurrent does; destroying the
/// current context carries its clear out; destroying another context
/// leaves the current one's pending clear alone.
#[test]
fn a_pending_clear_stays_with_the_context_that_issued_it() {
    let gl = Gl::new(8, 8);
    let a: *mut GlContext = gl.ctx();
    let a_surface = gl.ctx().default_surface.gpu;
    let clear = |rgba: [f32; 4]| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
            crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        }
    };
    let kick = |gl: &Gl| {
        let d = one(gl).draw;
        assert!(d.do_clear, "a clear-only kick");
        (d.clear_rgba, d.target_gpu)
    };
    clear([1.0, 0.0, 0.0, 1.0]);
    assert!(gl.draws().is_empty(), "A's clear is pending");

    /* gl_context_create makes B current: A's clear goes into A */
    // SAFETY: plain C API call; the pool has a free slot.
    let b = unsafe { context::gl_context_create(8, 8) };
    assert!(!b.is_null());
    // SAFETY: b is live.
    let b_surface = unsafe { (*b).default_surface.gpu };
    assert_ne!(a_surface, b_surface);
    assert_eq!(kick(&gl), ([1.0, 0.0, 0.0, 1.0], a_surface), "A's clear, into A's surface");
    basic(&gl); /* B's own program */
    let d = draw_tri(&gl).draw;
    assert!(!d.do_clear && d.target_gpu == b_surface, "B's draw takes no clear of A's");

    /* B clears blue; the C API switch back to A carries it out in B */
    clear([0.0, 0.0, 1.0, 1.0]);
    // SAFETY: a is live.
    unsafe { context::gl_context_set_current(a) };
    assert_eq!(kick(&gl), ([0.0, 0.0, 1.0, 1.0], b_surface), "B's clear, into B's surface");
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert!(!d.do_clear && d.target_gpu == a_surface, "A's draw takes no clear of B's");

    /* destroying B leaves A's pending clear alone */
    clear([0.0, 1.0, 0.0, 1.0]);
    // SAFETY: b is live and not current.
    unsafe { context::gl_context_destroy(b) };
    assert!(gl.draws().is_empty() && pending_clear().color, "A's clear still pending");
    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glFlush() };
    assert_eq!(kick(&gl), ([0.0, 1.0, 0.0, 1.0], a_surface), "and not lost");

    /* destroying the current context carries its clear out first */
    // SAFETY: plain C API call; B's slot is free again.
    let b = unsafe { context::gl_context_create(8, 8) };
    // SAFETY: b is live.
    let b_surface = unsafe { (*b).default_surface.gpu };
    clear([1.0, 1.0, 0.0, 1.0]);
    let finishes = gl.finishes();
    // SAFETY: b is live and current.
    unsafe { context::gl_context_destroy(b) };
    assert_eq!(kick(&gl), ([1.0, 1.0, 0.0, 1.0], b_surface), "B's last clear is executed");
    assert!(gl.finishes() > finishes, "and finished before its surface is freed");
    // SAFETY: a is live.
    unsafe { context::gl_context_set_current(a) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn deleting_a_bound_attribute_buffer_resets_the_attribute_binding() {
    /* ES 2.0.25 2.9: "If a buffer object is deleted while it is bound,
     * all bindings to that object in the current context ... are reset
     * to zero." The attribute kept the deleted slot (review R-24): the
     * binding query answered the dead name, and once glGenBuffers reused
     * the slot the attribute read an unrelated buffer without an error. */
    let gl = Gl::new(16, 16);
    let prog = gl.program("passthrough.vert", "uniform_color.frag");
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL calls; the VBO holds the three vertices.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
    }
    draw_tri(&gl);
    let binding = || {
        let mut v: GLint = -1;
        // SAFETY: one GLint out.
        unsafe { crate::gl::vertex::glGetVertexAttribiv(0, GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, &mut v) };
        v
    };
    assert_eq!(binding(), vbo as GLint);
    // SAFETY: one valid name.
    unsafe { glDeleteBuffers(1, &vbo) };
    assert_eq!(binding(), 0, "the attribute's buffer binding is reset to zero");
    assert_eq!(gl.ctx().bound_array_buffer, 0);

    /* A zero binding sources the array from client memory at its pointer
     * (2.9), and the pointer is the old offset 0: refused by name, not
     * read at address 0. */
    let refused = |gl: &Gl| {
        // SAFETY: the draw is refused before any array is read.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        assert!(gl.draws().is_empty(), "nothing reached the backend");
    };
    refused(&gl);
    assert!(gl.logs().iter().any(|l| l.contains("attribute 0 is a client array at 0x0")), "{:?}", gl.logs());

    /* the slot comes back to glGenBuffers: the attribute does not follow it */
    let other = buffer_with(GL_ARRAY_BUFFER, &[0u8; 64]);
    assert_eq!(other, vbo, "the name is reused (else this step proves nothing)");
    refused(&gl);
    assert_eq!(binding(), 0);

    /* a real client pointer draws */
    // SAFETY: TRI is a static that outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
    }
    assert!(!draw_tri(&gl).draw.attribs[0].cpu.is_null(), "staged from the client array");
}

/// A draw works out once whether glColorMask turns channels off
/// (`disabled_channels`: the blend key, the stencil-only test and the
/// colour write read it), and looks each colour attachment up once
/// (`framebuffer::fb_target_n`, in `resolve_targets` and
/// `frame_attachment`): the blend key takes "more than one target" from
/// the draw's own `num_targets` instead of looking them up again. The next
/// draw into the same framebuffer looks none up: it takes the kept record
/// (`TargetRecord`), until the target stamp moves.
#[test]
fn a_draw_works_its_target_facts_out_once() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let _ = draw_tri(&gl);
    /* resolve_targets: attachments 1..GLES_MAX_TARGETS, once each */
    for looked_up in [0, GLES_MAX_TARGETS as u32 - 1, 0] {
        if looked_up != 0 {
            context::targets_changed();
        }
        let _ = call_count::take();
        let _ = draw_tri(&gl);
        let n = call_count::take();
        assert_eq!(n.disabled_channels, 1, "{n:?}");
        assert_eq!(n.fb_target_n, looked_up, "{n:?}");
    }
}
