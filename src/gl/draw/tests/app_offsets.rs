// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! application offsets and sizes (fix round 2).

use super::*;

#[test]
fn a_negative_element_buffer_offset_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[0u16, 1, 2]));
    for off in [usize::MAX - 1, usize::MAX, usize::MAX - 5] {
        for (t, n) in [(GL_UNSIGNED_SHORT, 3), (GL_UNSIGNED_BYTE, 3), (GL_UNSIGNED_INT, 1)] {
            if crate::REPORT_ES2 && t == GL_UNSIGNED_INT {
                continue; /* GL_INVALID_ENUM there, see es2_error_rules_draw */
            }
            // SAFETY: plain GL call; the pointer is a (hostile) buffer offset.
            unsafe { glDrawElements(GL_TRIANGLES, n, t, core::ptr::without_provenance(off)) };
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "offset 0x{off:x} type 0x{t:x}");
        }
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn an_in_place_vbo_range_past_the_buffer_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl); /* 3 float vertices */
    let vbo = gl.ctx().attribs[0].buffer;
    // SAFETY: plain GL calls; the pointers are (hostile) buffer offsets.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 1, 3);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "one vertex too many");
        glDrawArrays(GL_TRIANGLES, i32::MAX - 1, 2);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "first far past the buffer");
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        for off in [usize::MAX - 3, 1usize << 40, 33] {
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::without_provenance(off));
            glDrawArrays(GL_TRIANGLES, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "offset 0x{off:x}");
        }
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, i32::MAX, core::ptr::null());
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a huge stride");
    }
    assert!(gl.draws().is_empty());
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, 4 as *const c_void);
        glDrawArrays(GL_TRIANGLES, 1, 1); /* bytes 20..36 of 48: fits */
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(one(&gl).draw.attribs[0].offset, 20);
}

#[test]
fn a_converted_vbo_offset_that_would_wrap_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    buffer_with(GL_ARRAY_BUFFER, &[0u8; 64]);
    for (off, stride) in [(usize::MAX - 2, 0), (usize::MAX / 2, 0), (8, i32::MAX), (usize::MAX - 30, 16)] {
        // SAFETY: plain GL calls; the pointer is a (hostile) buffer offset.
        unsafe {
            glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, stride, core::ptr::without_provenance(off));
            glEnableVertexAttribArray(1);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "offset 0x{off:x} stride {stride}");
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn a_per_instance_offset_that_would_wrap_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    buffer_with(GL_ARRAY_BUFFER, &[0u8; 16]);
    // SAFETY: plain GL calls; the pointer is a (hostile) buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::without_provenance(usize::MAX - 1));
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, i32::MAX, 8 as *const c_void);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the second instance is far past the buffer");
    }
    assert_eq!(gl.draws().len(), 1, "the first instance was drawn");
}

#[test]
fn a_per_instance_array_without_a_pointer_reads_0_0_0_1() {
    /* hostile.instanced_attrib_without_pointer: enabled with a divisor,
     * never given glVertexAttribPointer (size 0, no buffer, address 0) */
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    // SAFETY: plain GL calls.
    unsafe {
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 2);
    for d in &draws {
        assert_eq!(f32s(&d.attrib_data[1]), [0.0, 0.0, 0.0, 1.0]);
    }
    /* the GPU instancing path: the same array as a per-instance stream */
    // SAFETY: plain GL calls.
    unsafe {
        glDisableVertexAttribArray(7);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(f32s(&one(&gl).attrib_data[1]), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    /* a client array at address 0 with a real size is refused, not read */
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(7);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
}

#[test]
fn two_inputs_bound_to_one_attribute_index_get_their_own_staging() {
    /* Aliasing: two inputs on one attribute index, which the linker
     * accepts (ES 2.0 2.10.4) and dEQP's `bind_aliasing.cond_*` needs.
     * The table is built by hand here so the case is pinned whatever the
     * linker does. */
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    {
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        let (l0, l1) = (p.rvs.attribs[0].location as usize, p.rvs.attribs[1].location as usize);
        p.attrib_app_index[l0] = 5;
        p.attrib_app_index[l1] = 5;
        p.rvs.attribs[1].components = 2; /* the inputs read index 5 with different widths */
        keep_vertex_inputs(p);
    }
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glVertexAttribPointer(5, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(5);
    }
    let d = draw_tri(&gl);
    assert_eq!(d.draw.num_attribs, 2);
    let (a0, a1) = (d.draw.attribs[0], d.draw.attribs[1]);
    assert_ne!(a0.buffer_gpu, a1.buffer_gpu, "one buffer each");
    let rows = |n: usize| -> Vec<f32> { TRI.chunks(4).flat_map(|v| v[..n].to_vec()).collect() };
    let w0 = a0.components as usize;
    let w1 = a1.components as usize;
    assert_eq!(f32s(&gl.gpu_bytes(a0.buffer_gpu, 12 * w0)), rows(w0));
    assert_eq!(f32s(&gl.gpu_bytes(a1.buffer_gpu, 12 * w1)), rows(w1));
    assert_eq!(f32s(&d.attrib_data[0]), rows(w0));
    assert_eq!(f32s(&d.attrib_data[1]), rows(w1));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn a_blend_variant_that_failed_to_upload_is_retried() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    draw_tri(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    gl.logs();
    gl.fail_alloc_in(1);
    assert_eq!(refused_tri(&gl), 1, "this draw is refused");
    gl.fail_alloc_in(1);
    assert_eq!(refused_tri(&gl), 1);
    let logs = gl.logs();
    assert_eq!(logs.iter().filter(|l| l.contains("out of memory for the blend key")).count(), 1, "{logs:?}");
    let d = draw_tri(&gl).draw;
    assert!(!core::ptr::eq(d.fs, &gl.ctx().objs_ref().programs[obj_index(prog)].rfs), "memory is back: blended again");
    // SAFETY: the variant lives in the draw path's static cache.
    assert_ne!(unsafe { (*d.fs).blend_key }, 0);
}

#[test]
fn a_clear_pending_for_a_framebuffer_is_emitted_before_another_is_cleared_or_drawn() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (fbo, tex) = fbo_8x8();
    /* the clear below is a depth one, so the framebuffer needs a depth
     * buffer: without one GL clears nothing (ES 2.0 4.2.3) */
    let depth = renderbuffer_8x8(GL_DEPTH_COMPONENT16);
    // SAFETY: plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth) };
    let surface = gl.ctx().default_surface.gpu;
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_DEPTH_BUFFER_BIT); /* the FBO's: a depth-only clear waits for a draw */
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClear(GL_COLOR_BUFFER_BIT); /* the window's */
    }
    let draws = gl.draws();
    assert_eq!(draws.len(), 1, "the FBO's clear went out on its own");
    assert_eq!(draws[0].draw.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert!(draws[0].draw.do_clear_depth && !draws[0].draw.do_clear);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, 0); /* back where the clear was made */
    }
    let d = draw_tri(&gl).draw;
    assert!(d.do_clear && !d.do_clear_depth && d.target_gpu == surface);
    /* a clear of a framebuffer deleted before anything used it still
     * reaches its texture, which lives on */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glClear(GL_COLOR_BUFFER_BIT);
        glDeleteFramebuffers(1, &fbo);
        glFlush();
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].draw.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert!(draws[0].draw.do_clear);
    assert!(!pending_clear().color);
    /* a clear of an incomplete framebuffer is refused at the call
     * (ES 2.0 4.4.5, ES 3.0 4.4.4.4) and nothing is recorded for it;
     * until 2026-11-16 it was recorded and reported when the
     * application moved on */
    let mut empty: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut empty);
        glBindFramebuffer(GL_FRAMEBUFFER, empty); /* no attachments */
        glClear(GL_COLOR_BUFFER_BIT);
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION, "refused at the call");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.draws().is_empty());
    assert!(pending_clear().color, "the window's clear is pending");
}

#[test]
fn attrib_component_converts_the_es3_types() {
    assert_eq!(comp(&0x3c00u16.to_ne_bytes(), GL_HALF_FLOAT, false), 1.0);
    assert_eq!(comp(&0xc000u16.to_ne_bytes(), GL_HALF_FLOAT, true), -2.0, "never normalised");
    assert_eq!(comp(&0x3555u16.to_ne_bytes(), GL_HALF_FLOAT, false), 0.333_251_95);
    assert_eq!(comp(&0x0001u16.to_ne_bytes(), GL_HALF_FLOAT, false), 2.0f32.powi(-24), "subnormal");
    assert_eq!(comp(&0x03ffu16.to_ne_bytes(), GL_HALF_FLOAT, false), 1023.0 * 2.0f32.powi(-24));
    assert_eq!(comp(&0x7c00u16.to_ne_bytes(), GL_HALF_FLOAT, false), f32::INFINITY);
    assert!(comp(&0x7e00u16.to_ne_bytes(), GL_HALF_FLOAT, false).is_nan());
    assert_eq!(comp(&0x8000u16.to_ne_bytes(), GL_HALF_FLOAT, false).to_bits(), 0x8000_0000);
    assert_eq!(attrib_type_size(GL_HALF_FLOAT), 2);
}

#[test]
fn packed_2_10_10_10_arrays_unpack_per_field() {
    let word = |x: u32, y: u32, z: u32, w: u32| (x | (y << 10) | (z << 20) | (w << 30)).to_ne_bytes();
    let row = |b: [u8; 4], t: GLenum, norm: bool| -> Vec<f32> {
        let mut ga = attrib(t, 4, norm, false);
        ga.size = 4;
        attrib_row(&b, &ga, 4, attrib_type_size(t), 4).iter().map(|v| f32::from_bits(*v)).collect()
    };
    assert_eq!(row(word(1023, 0, 511, 3), GL_UNSIGNED_INT_2_10_10_10_REV, false), [1023.0, 0.0, 511.0, 3.0]);
    assert_eq!(row(word(1023, 0, 1023, 3), GL_UNSIGNED_INT_2_10_10_10_REV, true), [1.0, 0.0, 1.0, 1.0]);
    /* signed: 0x200 is -512, 0x3ff is -1, w 2 is -2 */
    assert_eq!(row(word(0x200, 0x3ff, 511, 2), GL_INT_2_10_10_10_REV, false), [-512.0, -1.0, 511.0, -2.0]);
    assert_eq!(row(word(0x200, 0x3ff, 511, 1), GL_INT_2_10_10_10_REV, true), [-1.0, -1.0 / 511.0, 1.0, 1.0]);
    assert_eq!(row(word(0, 0, 0, 2), GL_INT_2_10_10_10_REV, true)[3], -1.0);
    let ga = attrib(GL_INT_2_10_10_10_REV, 4, false, false);
    assert_eq!((attrib_elem_bytes(&ga), attrib_stride(&ga)), (4, 4), "one word per element");
    /* an input narrower than 4 reads the first fields */
    let mut ga = attrib(GL_UNSIGNED_INT_2_10_10_10_REV, 4, false, false);
    ga.size = 4;
    assert_eq!(attrib_row(&word(5, 6, 7, 1), &ga, 4, 4, 2)[..2], [5.0f32.to_bits(), 6.0f32.to_bits()]);
}

#[cfg(not(feature = "report-es2"))] // ES 3.0 array types; report-es2 refuses them
#[test]
fn half_float_and_packed_arrays_reach_the_shader_as_floats() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let half: [u16; 12] = [0x3c00, 0, 0, 0x3c00, 0, 0x3800, 0, 0x3c00, 0xbc00, 0, 0, 0x3c00];
    let packed: [u32; 3] = [1023 | (3 << 30), 1023 << 10 | (3 << 30), 1023 << 20];
    // SAFETY: plain GL calls; the arrays outlive the draws.
    unsafe {
        glVertexAttribPointer(1, 4, GL_HALF_FLOAT, 0, 0, half.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
    }
    let d = draw_tri(&gl);
    assert_eq!(f32s(&d.attrib_data[1]), [1.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0]);
    // SAFETY: as above.
    unsafe { glVertexAttribPointer(1, 4, GL_UNSIGNED_INT_2_10_10_10_REV, 1, 0, packed.as_ptr() as *const c_void) };
    let d = draw_tri(&gl);
    assert_eq!(f32s(&d.attrib_data[1]), [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0]);
}

#[cfg(not(feature = "report-es2"))] // GL_INT is an ES 3.0 array type; report-es2 refuses it
#[test]
fn int_arrays_of_glvertexattribpointer_reach_the_shader_as_floats() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let ints: [i32; 12] = [1, -2, 3, 4, i32::MAX, 0, 0, 1, -5, 0, 0, 1];
    // SAFETY: plain GL calls; the array outlives the draw.
    unsafe {
        glVertexAttribPointer(1, 4, GL_INT, 0, 0, ints.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
    }
    let d = draw_tri(&gl);
    assert_eq!(f32s(&d.attrib_data[1]), [1.0, -2.0, 3.0, 4.0, 2147483647.0, 0.0, 0.0, 1.0, -5.0, 0.0, 0.0, 1.0]);
}
