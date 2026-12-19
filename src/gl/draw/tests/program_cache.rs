// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! per-program GPU cache.

use super::*;

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn usc_is_uploaded_to_the_shader_heap_on_the_first_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.mem_events();
    let d = draw_tri(&gl).draw;
    let ev = gl.mem_events();
    /* passthrough.vert is 8 USC dwords, uniform_color.frag 16 */
    assert_eq!(shader_allocs(&ev), [32, 64]);
    assert!(
        ev.contains(&MemEvent::Alloc { heap: HEAP_DATA, size: MAX_UNIFORM_DWORDS * 4 * 2 + 16, gpu: d.fs_uniform_gpu }),
        "one uniform buffer for both stages: {ev:?}"
    );
    assert!(ev.contains(&MemEvent::Alloc { heap: HEAP_SHADER, size: 32, gpu: d.vs_usc_gpu }));
    assert!(ev.contains(&MemEvent::Alloc { heap: HEAP_SHADER, size: 64, gpu: d.fs_usc_gpu }));
    // SAFETY: the shaders are the linked program's.
    let (vs, fs) = unsafe { (&*d.vs, &*d.fs) };
    assert_eq!(gl.gpu_bytes(d.vs_usc_gpu, 32), dword_bytes(vs.usc_words()));
    assert_eq!(gl.gpu_bytes(d.fs_usc_gpu, 64), dword_bytes(fs.usc_words()));
}

#[test]
fn usc_is_uploaded_once_per_link() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let first = draw_tri(&gl).draw;
    gl.mem_events();
    let second = draw_tri(&gl).draw;
    assert!(shader_allocs(&gl.mem_events()).is_empty());
    assert_eq!((first.vs_usc_gpu, first.fs_usc_gpu), (second.vs_usc_gpu, second.fs_usc_gpu));
    assert_eq!(first.fs_uniform_gpu, second.fs_uniform_gpu);
}

#[test]
fn each_program_has_its_own_usc() {
    let gl = Gl::new(16, 16);
    let a = basic(&gl);
    let da = draw_tri(&gl).draw;
    let b = gl.program("passthrough.vert", "interp_color.frag");
    // SAFETY: plain GL call.
    unsafe { glUseProgram(b) };
    let db = draw_tri(&gl).draw;
    assert_ne!(da.fs_usc_gpu, db.fs_usc_gpu);
    if VS_HAS_OWN_CODE {
        assert_ne!(da.vs_usc_gpu, db.vs_usc_gpu);
    } else {
        assert_eq!((da.vs_usc_gpu, db.vs_usc_gpu), (0, 0), "a V3D VS has no code of its own");
    }
    // SAFETY: plain GL call.
    unsafe { glUseProgram(a) };
    gl.mem_events();
    assert_eq!(draw_tri(&gl).draw.fs_usc_gpu, da.fs_usc_gpu);
    assert!(gl.mem_events().iter().all(|e| !matches!(e, MemEvent::Alloc { heap: HEAP_SHADER, .. })));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn relink_frees_the_cached_uploads_and_the_next_draw_uploads_again() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    let before = draw_tri(&gl).draw;
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_BLEND) };
    let plain = draw_tri(&gl).draw;
    gl.mem_events();
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(prog) };
    let mut freed = frees(&gl.mem_events());
    freed.sort_unstable();
    let mut want = std::vec![plain.vs_usc_gpu, plain.fs_usc_gpu, plain.fs_uniform_gpu, before.fs_usc_gpu];
    want.sort_unstable();
    assert_eq!(freed, want, "VS USC, FS USC, the uniform buffer and the blend variant");
    draw_tri(&gl);
    assert_eq!(shader_allocs(&gl.mem_events()), [32, 64]);
}

#[test]
fn delete_program_releases_its_gpu_side() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    let d = draw_tri(&gl).draw;
    gl.mem_events();
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(prog);
        /* the current program is only flagged (GL ES 3.0 2.12.3); it goes when it stops being current */
        glUseProgram(0);
    }
    let freed = frees(&gl.mem_events());
    let mut owned = std::vec![d.fs_usc_gpu, d.fs_uniform_gpu];
    if VS_HAS_OWN_CODE {
        owned.push(d.vs_usc_gpu);
    } else {
        assert_eq!(d.vs_usc_gpu, 0, "a V3D VS has no code of its own");
    }
    for gpu in owned {
        assert!(freed.contains(&gpu), "0x{gpu:x} not freed: {freed:x?}");
    }
}

#[test]
fn c_invalidate_and_release_entry_points_free_the_cache() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    draw_tri(&gl);
    gl.mem_events();
    /* the VS code, the FS code and the uniform buffer (no VS code on the V3D) */
    let blocks = if VS_HAS_OWN_CODE { 3 } else { 2 };
    // SAFETY: plain calls on the current context.
    unsafe { gl_draw_invalidate_program(prog) };
    assert_eq!(frees(&gl.mem_events()).len(), blocks);
    draw_tri(&gl);
    gl.mem_events();
    // SAFETY: as above.
    unsafe {
        gl_draw_release_program(prog);
        assert_eq!(frees(&gl.mem_events()).len(), blocks);
        gl_draw_release_program(prog); /* nothing left: no double free */
        /* out of range: ignored. It has to be built as a NAME -- the raw
         * number MAX_PROGRAMS decodes to slot 256, which is in range. */
        gl_draw_invalidate_program(context::obj_name(MAX_PROGRAMS, context::OBJ_PROGRAM));
        gl_draw_invalidate_program(u32::MAX);
    }
    assert!(gl.mem_events().is_empty());
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn debug_usc_reports_the_uploads_of_a_drawn_program() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain calls on the current context.
    unsafe {
        assert!(gl_draw_debug_usc(prog, 0).is_null(), "nothing uploaded before the first draw");
        assert!(gl_draw_debug_usc(context::obj_name(MAX_PROGRAMS, context::OBJ_PROGRAM), 0).is_null());
    }
    let d = draw_tri(&gl).draw;
    // SAFETY: non-null results point into the draw path's static cache.
    unsafe {
        assert_eq!((*gl_draw_debug_usc(prog, 0)).gpu, d.vs_usc_gpu);
        assert_eq!((*gl_draw_debug_usc(prog, 1)).gpu, d.fs_usc_gpu);
        assert_eq!((*gl_draw_debug_usc(prog, 0)).size, 32);
    }
}

#[test]
fn usc_allocation_failure_is_out_of_memory_and_a_later_draw_recovers() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.fail_alloc_in(1);
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
    assert_eq!(draw_tri(&gl).draw.index_count, 3);
}

#[test]
fn partial_usc_upload_failure_does_not_leak() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    let baseline = gl.live_allocs();
    gl.fail_alloc_in(2); /* VS USC succeeds, FS USC fails */
    // SAFETY: plain GL calls.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    draw_tri(&gl);
    /* GL ES 3.0 2.12.3: a program deleted while current is destroyed when
     * it stops being current */
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(prog);
        glUseProgram(0);
    }
    /* what is left: the two attribute scratch buffers of the draw */
    assert_eq!(gl.live_allocs(), baseline + 2);
}
