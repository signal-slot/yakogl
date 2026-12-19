// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! instanced draws.

use super::*;

fn per_instance_colour(divisor: GLuint) {
    // SAFETY: plain GL calls; COLOURS is a static.
    unsafe {
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, COLOURS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, divisor);
    }
}

#[test]
fn instanced_draw_is_issued_once_per_instance_with_the_instances_constant() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    per_instance_colour(1);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 3);
    for (i, d) in draws.iter().enumerate() {
        assert_eq!(d.draw.index_count, 3);
        assert_eq!(d.draw.attribs[1].stride, 0, "fed as a constant");
        assert_eq!(f32s(&d.attrib_data[1]), COLOURS[i * 4..i * 4 + 4], "instance {i}");
        assert_eq!(f32s(&d.attrib_data[0]), TRI, "per-vertex arrays are unaffected");
    }
}

#[test]
fn instanced_draw_restores_the_array_and_the_current_attribute() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    per_instance_colour(1);
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttrib4f(1, 0.5, 0.5, 0.5, 0.5);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert!(gl.ctx().attribs[1].enabled);
    assert_eq!(gl.ctx().current_attrib[1], [0.5, 0.5, 0.5, 0.5]);
}

#[test]
fn divisor_advances_the_attribute_every_n_instances() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(2);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 5) };
    let got: Vec<Vec<f32>> = gl.draws().iter().map(|d| f32s(&d.attrib_data[1])).collect();
    let want: Vec<Vec<f32>> = [0, 0, 1, 1, 2].iter().map(|e| COLOURS[e * 4..e * 4 + 4].to_vec()).collect();
    assert_eq!(got, want);
}

/// P1: a backend that takes divisors (max_instance_divisor 0xffff, as the
/// V3D) gets an instanced draw with a divisor-2 array as ONE draw: the
/// instance count, the array per instance with its divisor, and the
/// elements the instances read (5 instances at divisor 2: 3 elements).
/// The PowerVR-shaped mock (divisor 1 only) still gets one draw per
/// instance, as before. Revert check: `a.divisor > max_divisor` back to
/// `!= 1` makes the first half five draws.
#[test]
fn a_divisor_the_backend_takes_is_one_draw_carrying_the_divisor() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_divisors();
    basic(&gl);
    per_instance_colour(2);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 5) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 1, "one draw");
    let d = &draws[0];
    assert_eq!((d.draw.instance_count, d.draw.instance_id), (5, 0));
    let a = d.draw.attribs[1];
    assert_eq!((a.per_instance, a.divisor), (1, 2));
    assert_eq!(f32s(&d.attrib_data[1]), COLOURS[..12].to_vec(), "elements 0, 1, 2 of the colours");
    drop(draws);
    drop(gl); /* it holds the tests' lock: gone before the next Gl */
    /* the PowerVR-shaped mock: divisor 1 only, one draw per instance */
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(2);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 5) };
    assert_eq!(gl.draws().len(), 5);
}

/// P2: drawn instance by instance, each draw carries its instance as
/// GlesDraw::instance_id (gl_InstanceID's value), and a draw after the
/// instanced one carries 0 again. Before the field every looped draw
/// read gl_InstanceID as 0. Revert check: without the store in the loop
/// every instance_id is 0.
#[test]
fn a_draw_per_instance_carries_its_instance_id() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(2);
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 5);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let ids: Vec<u32> = gl.draws().iter().map(|d| d.draw.instance_id).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4, 0]);
}

#[test]
fn per_instance_attribute_is_read_from_a_vbo_with_conversion() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    buffer_with(GL_ARRAY_BUFFER, &[255, 0, 0, 255, 0, 51, 0, 255]);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 2);
    assert_eq!(f32s(&draws[0].attrib_data[1]), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(f32s(&draws[1].attrib_data[1]), [0.0, 0.2, 0.0, 1.0]);
}

#[test]
fn per_instance_vbo_running_out_stops_with_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    buffer_with(GL_ARRAY_BUFFER, &[255u8; 8]); /* two instances' worth */
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 4);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(gl.draws().len(), 2, "the instances that had data were drawn");
    assert!(gl.ctx().attribs[1].enabled, "state is restored on the error path too");
}

#[test]
fn instanced_draw_without_per_instance_attributes_is_one_gpu_instanced_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.logs();
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 7);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 7);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 2, "one draw per call");
    assert!(draws.iter().all(|d| d.draw.instance_count == 7), "the instance count reaches the backend");
    assert!(draws.iter().all(|d| d.draw.attribs[..2].iter().all(|a| a.per_instance == 0)));
    assert!(gl.logs().is_empty(), "nothing to warn about any more");
}

#[test]
fn divisor_one_arrays_become_per_instance_streams_of_one_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(1);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!((d.draw.instance_count, d.draw.index_count), (3, 3));
    let (pos, col) = (d.draw.attribs[0], d.draw.attribs[1]);
    assert_eq!((pos.per_instance, col.per_instance), (0, 1));
    assert_eq!((col.stride, col.offset, col.cpu_bytes), (16, 0, 3 * 16), "one element per instance");
    assert_eq!(f32s(&d.attrib_data[1]), COLOURS, "every instance's element, converted from the client array");
    assert_eq!(f32s(&d.attrib_data[0]), TRI, "per-vertex arrays are unaffected");
    /* the next plain draw is one instance again */
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    let d = one(&gl);
    assert_eq!(d.draw.instance_count, 1);
    assert_eq!(d.draw.attribs[1].per_instance, 1, "a divisor array stays per instance");
    assert_eq!(f32s(&d.attrib_data[1]), COLOURS[..4], "one instance: element 0");
}

#[test]
fn divisor_one_instanced_elements_are_one_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(1);
    let idx: [u16; 3] = [2, 1, 0];
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElementsInstanced(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.instance_count, 2);
    assert_eq!(u16s(&d.index_data), [2, 1, 0]);
    assert_eq!(f32s(&d.attrib_data[1]), COLOURS[..8]);
}

#[test]
fn a_single_instance_is_a_plain_draw_even_with_other_divisors() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    per_instance_colour(3);
    // SAFETY: plain GL call.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 1, 2, 1) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!((d.draw.instance_count, d.draw.attribs[1].per_instance), (1, 1));
    assert_eq!(f32s(&d.attrib_data[1]), COLOURS[..4], "element 0, whatever the first vertex");
}

#[test]
fn a_per_instance_float_vbo_is_fetched_in_place_from_its_first_element() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let vb = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&COLOURS));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, 4 as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glDrawArraysInstanced(GL_TRIANGLES, 1, 2, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    let a = d.draw.attribs[1];
    assert_eq!((a.per_instance, a.stride, a.offset), (1, 16, 4), "not advanced by the first vertex");
    assert_eq!(a.buffer_gpu, gl.ctx().buffer_record(vb).unwrap().mem.gpu);
    assert!(a.cpu.is_null() && d.attrib_data[1].is_empty(), "no staging for an in-place stream");
}

#[test]
fn a_per_instance_vbo_too_short_for_the_instances_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    buffer_with(GL_ARRAY_BUFFER, &[255u8; 8]); /* two instances' worth */
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribDivisor(1, 1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(gl.draws().len(), 1, "only the draw that fitted");
    /* the instance count does not leak into the next draw after the failure */
    // SAFETY: plain GL calls.
    unsafe {
        glDisableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(one(&gl).draw.instance_count, 1);
}

#[test]
fn instance_count_zero_draws_nothing_and_negative_is_invalid_value() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn instanced_elements_draw_each_instance_with_the_same_indices() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    force_per_draw_instances();
    per_instance_colour(1);
    let idx: [u16; 3] = [2, 1, 0];
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElementsInstanced(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 2);
    for (i, d) in draws.iter().enumerate() {
        assert_eq!(u16s(&d.index_data), [2, 1, 0]);
        assert_eq!(f32s(&d.attrib_data[1]), COLOURS[i * 4..i * 4 + 4]);
    }
}

#[test]
fn instanced_elements_reject_a_bad_index_type() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let idx: [u16; 3] = [2, 1, 0];
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElementsInstanced(GL_TRIANGLES, 3, GL_FLOAT, idx.as_ptr() as *const c_void, 2) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    /* type 0 must not fall through to the non-indexed path */
    // SAFETY: as above.
    unsafe { glDrawElementsInstanced(GL_TRIANGLES, 3, 0, idx.as_ptr() as *const c_void, 2) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert!(gl.draws().is_empty());
}
