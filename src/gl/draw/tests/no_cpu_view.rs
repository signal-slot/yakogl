// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! no CPU view of GPU memory.

use super::*;

#[test]
fn an_element_buffer_without_a_cpu_view_is_read_through_gpu_read() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    gl.set_cpu_mapping(false);
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[2, 1, 0, 1, 0]);
    gl.set_cpu_mapping(true); /* the staging is mapped */
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 4, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(u16s(&one(&gl).index_data), [2, 1, 0, 1]);
    // SAFETY: as above.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::without_provenance(2)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(u16s(&one(&gl).index_data), [0, 1, 0], "read from the offset");
    assert!(gl.cache_ops().iter().all(|o| !matches!(o, CacheOp::Invd { .. })));
}

#[test]
fn a_failing_read_of_an_element_buffer_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    gl.set_cpu_mapping(false);
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[2, 1, 0]);
    gl.set_cpu_mapping(true);
    gl.fail_gpu_read_in(1);
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

#[test]
fn staged_indices_need_no_cpu_view() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    basic_vbo(&gl);
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[2, 1, 0]);
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl).draw;
    assert_eq!(u16s(&gl.gpu_bytes(d.index_buf_gpu, 6)), [2, 1, 0]);
}

#[test]
fn a_vbo_without_a_cpu_view_is_converted_through_gpu_read() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.set_cpu_mapping(false);
    buffer_with(GL_ARRAY_BUFFER, &[0, 0, 0, 0, 255, 0, 0, 255, 0, 51, 0, 255]);
    gl.set_cpu_mapping(true);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, 4 as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(f32s(&one(&gl).attrib_data[1]), [1.0, 0.0, 0.0, 1.0, 0.0, 0.2, 0.0, 1.0]);
    /* a failing read: the draw is refused */
    gl.fail_gpu_read_in(1); /* both vertices come with one read */
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 2) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

/// The converted array of attribute 1 after a 3-vertex draw, with the
/// buffer allocated with or without a CPU view (gpu_read or the mapping).
fn converted_attrib(
    mapped: bool,
    bytes: &[u8],
    ty: GLenum,
    size: GLint,
    norm: GLboolean,
    stride: GLsizei,
    offset: usize,
) -> Vec<f32> {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.set_cpu_mapping(mapped);
    buffer_with(GL_ARRAY_BUFFER, bytes);
    gl.set_cpu_mapping(true);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, size, ty, norm, stride, offset as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    f32s(&one(&gl).attrib_data[1])
}

#[test]
fn a_converted_vbo_reads_the_same_through_gpu_read_as_through_the_mapping() {
    let bytes: Vec<u8> = (0..96u32).map(|i| (i * 37 + 11) as u8).collect();
    // (type, components, normalized, stride, offset)
    let cases: [(GLenum, GLint, GLboolean, GLsizei, usize); 6] = [
        (GL_UNSIGNED_BYTE, 4, 1, 0, 0),
        (GL_UNSIGNED_BYTE, 3, 0, 5, 3),
        (GL_BYTE, 2, 1, 7, 1),
        (GL_SHORT, 4, 1, 0, 2),
        (GL_UNSIGNED_SHORT, 2, 0, 6, 4),
        (GL_FIXED, 3, 0, 16, 8),
    ];
    for (ty, size, norm, stride, offset) in cases {
        let cpu = converted_attrib(true, &bytes, ty, size, norm, stride, offset);
        let gpu = converted_attrib(false, &bytes, ty, size, norm, stride, offset);
        assert_eq!(cpu.len(), 12, "type {ty:#x}: three vec4 rows");
        assert_eq!(gpu, cpu, "type {ty:#x}, {size} components, stride {stride}, offset {offset}");
    }
}

#[test]
fn a_per_instance_vbo_without_a_cpu_view_is_read_through_gpu_read() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    gl.set_cpu_mapping(false);
    buffer_with(GL_ARRAY_BUFFER, &[255, 0, 0, 255, 0, 51, 0, 255]);
    gl.set_cpu_mapping(true);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(f32s(&draws[0].attrib_data[1]), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(f32s(&draws[1].attrib_data[1]), [0.0, 0.2, 0.0, 1.0]);
    gl.fail_gpu_read_in(2);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(gl.draws().len(), 1, "the first instance was drawn");
    assert!(gl.ctx().attribs[1].enabled, "state is restored");
}

#[test]
fn staging_without_a_cpu_view_is_written_through_gpu_write() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 0.5, 0.25, 1.0, 1.0);
        glVertexAttrib4f(1, 0.1, 0.2, 0.3, 0.4);
    }
    let d = draw_tri(&gl);
    let (a0, a1) = (d.draw.attribs[0], d.draw.attribs[1]);
    assert!(a0.cpu.is_null() && a0.cpu_bytes == 0, "no CPU copy for the backend");
    assert_eq!(f32s(&gl.gpu_bytes(a0.buffer_gpu, 48)), TRI);
    assert_eq!(f32s(&gl.gpu_bytes(a1.buffer_gpu, 16)), [0.1, 0.2, 0.3, 0.4]);
    /* the uniform snapshot comes from the program's own arrays, which
     * exist whether or not the GPU buffer has a CPU view (upstream
     * 98f7331) */
    assert!(!d.draw.fs_uniform_cpu.is_null(), "the fragment block comes from the program's array");
    assert!(d.draw.vs_uniform_cpu.is_null(), "this vertex shader has no uniforms");
    assert_eq!(f32s(&gl.gpu_bytes(d.draw.fs_uniform_gpu, 16)), [0.5, 0.25, 1.0, 1.0]);
    // SAFETY: the program is alive.
    let vs_dw = unsafe { (*d.draw.vs).usc_dw } as usize;
    // SAFETY: as above.
    let vs_code = unsafe { dword_bytes((*d.draw.vs).usc_words()).to_vec() };
    if VS_HAS_OWN_CODE {
        assert_eq!(gl.gpu_bytes(d.draw.vs_usc_gpu, vs_dw * 4), vs_code);
    } else {
        assert_eq!((d.draw.vs_usc_gpu, vs_dw), (0, 0), "a V3D VS has no code of its own");
    }
    /* the code this build does upload: the FS record's (all three programs on the V3D) */
    // SAFETY: as above.
    let (fs_dw, fs_code) = unsafe { ((*d.draw.fs).usc_dw as usize, dword_bytes((*d.draw.fs).usc_words()).to_vec()) };
    assert!(fs_dw > 0);
    assert_eq!(gl.gpu_bytes(d.draw.fs_usc_gpu, fs_dw * 4), fs_code, "written through gpu_write");
    assert!(gl.cache_ops().is_empty());
    // SAFETY: plain GL call.
    unsafe { glFinish() }; /* the kick read what the draw staged */
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn a_failing_write_of_a_converted_array_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    basic(&gl);
    draw_tri(&gl);
    /* the FS uniform block is written first, then the rows of a_pos */
    gl.fail_gpu_write_in(2);
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

#[test]
fn a_failing_staging_write_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    basic(&gl);
    draw_tri(&gl);
    gl.set_gpu_io_fails(true);
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

#[test]
fn staging_without_a_cpu_view_is_not_overwritten_by_the_next_draw_of_the_frame() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    let prog = basic(&gl);
    // SAFETY: a NUL-terminated name.
    let loc = unsafe { glGetUniformLocation(prog, c"u_color".as_ptr()) };
    let other: [f32; 12] = [0.0; 12];
    // SAFETY: plain GL calls; the client arrays outlive the draws.
    unsafe {
        glUniform4f(loc, 1.0, 0.0, 0.0, 1.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glUniform4f(loc, 0.0, 1.0, 0.0, 1.0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, other.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    /* the mock reports "... changed between the draw and kick 1" */
    assert_eq!(gl.draws().len(), 2);
}

#[test]
fn a_failing_uniform_upload_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    gl.set_cpu_mapping(false);
    let prog = basic_vbo(&gl);
    // SAFETY: a NUL-terminated name.
    let loc = unsafe { glGetUniformLocation(prog, c"u_color".as_ptr()) };
    let vbo = gl.ctx().attribs[0].buffer;
    // SAFETY: plain GL calls; both VS inputs read the VBO in place.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glUniform4f(loc, 1.0, 0.0, 0.0, 1.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.draws();
    gl.set_gpu_io_fails(true);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform4f(loc, 0.0, 1.0, 0.0, 1.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}
