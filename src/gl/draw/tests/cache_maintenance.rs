// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cache maintenance around a draw.

use super::*;

/// Some flush covers the `len` bytes at device address `addr`.
fn flushed(ops: &[CacheOp], addr: u64, len: usize) -> bool {
    ops.iter().any(|o| match *o {
        CacheOp::Flush { gpu, off, len: n } => gpu + off as u64 <= addr && addr + len as u64 <= gpu + (off + n) as u64,
        CacheOp::Invd { .. } => false,
    })
}

#[test]
fn everything_a_draw_uploads_is_flushed_before_the_backend_gets_it() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 0.5, 0.25, 1.0, 1.0) };
    gl.cache_ops();
    let d = draw_tri(&gl);
    let ops = gl.cache_ops();
    let dr = d.draw;
    // SAFETY: the program (and so its shaders) is alive.
    let (vs_dw, fs_dw) = unsafe { ((*dr.vs).usc_dw as usize, (*dr.fs).usc_dw as usize) };
    if VS_HAS_OWN_CODE {
        assert!(flushed(&ops, dr.vs_usc_gpu, vs_dw * 4), "the VS code: {ops:?}");
    } else {
        assert_eq!((dr.vs_usc_gpu, vs_dw), (0, 0), "a V3D VS has no code of its own");
    }
    assert!(flushed(&ops, dr.fs_usc_gpu, fs_dw * 4), "the FS code: {ops:?}");
    /* staged data: the backend copies it from the CPU side, and the core publishes it all the same */
    let (a0, a1) = (dr.attribs[0], dr.attribs[1]);
    assert!(flushed(&ops, a0.buffer_gpu, 48), "the converted client array: {ops:?}");
    assert!(flushed(&ops, a1.buffer_gpu, 16), "the disabled attribute's constant: {ops:?}");
    assert!(flushed(&ops, dr.fs_uniform_gpu, 16), "the FS uniforms: {ops:?}");
    assert!(!ops.iter().any(|o| matches!(o, CacheOp::Invd { .. })), "nothing is read back: {ops:?}");
}

#[test]
fn staged_indices_are_flushed() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.cache_ops();
    // SAFETY: the client index array outlives the call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, [0u8, 1, 2].as_ptr() as *const c_void) };
    let d = one(&gl);
    let ops = gl.cache_ops();
    let staged = ops.iter().find_map(|o| match *o {
        CacheOp::Flush { gpu, off: 0, len: 6 } => Some(gpu),
        _ => None,
    });
    assert!(staged.is_some(), "{ops:?}");
    assert_eq!(u16s(&gl.gpu_bytes(staged.unwrap(), 6)), [0, 1, 2]);
    assert_eq!(u16s(&d.index_data), [0, 1, 2]);
}

#[test]
fn a_widened_element_buffer_is_invalidated_before_it_is_read() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[9, 2, 1, 0]);
    let gpu = gl.ctx().buffer_record(ib).unwrap().mem.gpu;
    gl.cache_ops();
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::without_provenance(1)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let ops = gl.cache_ops();
    assert_eq!(ops[0], CacheOp::Invd { gpu, off: 1, len: 3 }, "{ops:?}");
    assert_eq!(u16s(&one(&gl).index_data), [2, 1, 0]);
}

#[test]
fn an_element_buffer_used_in_place_is_not_read_back() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[0u16, 1, 2]));
    let gpu = gl.ctx().buffer_record(ib).unwrap().mem.gpu;
    gl.cache_ops();
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(!gl.cache_ops().iter().any(|o| matches!(*o, CacheOp::Invd { gpu: g, .. } if g == gpu)));
    assert_eq!(one(&gl).draw.index_buf_gpu, gpu);
}

#[test]
fn a_converted_vbo_and_a_per_instance_vbo_are_invalidated_before_they_are_read() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    let vb = buffer_with(GL_ARRAY_BUFFER, &[255, 0, 0, 255, 0, 51, 0, 255]);
    let gpu = gl.ctx().buffer_record(vb).unwrap().mem.gpu;
    gl.cache_ops();
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let ops = gl.cache_ops();
    assert!(ops.contains(&CacheOp::Invd { gpu, off: 0, len: 4 }), "{ops:?}");
    assert!(ops.contains(&CacheOp::Invd { gpu, off: 4, len: 4 }), "{ops:?}");
    gl.draws();
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribDivisor(1, 0);
        glDrawArrays(GL_TRIANGLES, 0, 2); /* two vertices of normalised bytes, converted */
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* (the per-vertex conversion reads the CPU view without an invalidate, unlike the
     * two paths above; the GPU never writes a buffer, so that view is current) */
    assert_eq!(f32s(&one(&gl).attrib_data[1]), [1.0, 0.0, 0.0, 1.0, 0.0, 0.2, 0.0, 1.0]);
}

#[test]
fn a_fresh_uniform_block_reaches_the_gpu_for_every_draw() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: a NUL-terminated name.
    let loc = unsafe { glGetUniformLocation(prog, c"u_color".as_ptr()) };
    for v in [0.25f32, 0.75] {
        // SAFETY: plain GL call.
        unsafe { glUniform4f(loc, v, v, v, v) };
        let d = draw_tri(&gl);
        assert_eq!(f32s(&gl.gpu_bytes(d.draw.fs_uniform_gpu, 16)), [v; 4]);
    }
}
