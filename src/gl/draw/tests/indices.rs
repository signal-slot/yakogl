// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! indices.

use super::*;

/// A vector map's load (issue #29184): 7000 buffers alive at once, more
/// than `GlObjects::buffers` holds. A vertex buffer and an element buffer
/// past that table are read in place by the draw, at their own storage,
/// and stamped with its kick, as the ones in the table are.
#[test]
fn buffers_past_the_context_table_are_drawn_from() {
    use crate::gl::context::MAX_BUFFERS;
    const N: usize = 7000;
    let gl = Gl::new(16, 16);
    basic(&gl);
    let mut names = std::vec![0 as GLuint; N];
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: room for N names; the data pointers cover the sizes passed.
    unsafe {
        glGenBuffers(N as GLsizei, names.as_mut_ptr());
        for (i, &b) in names.iter().enumerate() {
            let (target, bytes) = if i % 2 == 0 {
                (GL_ARRAY_BUFFER, dword_bytes(&TRI))
            } else {
                (GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx))
            };
            glBindBuffer(target, b);
            glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(names.iter().enumerate().all(|(i, &b)| b == i as GLuint + 1), "the lowest names, in order");
    let (vbo, ib) = (names[N - 2], names[N - 1]);
    assert!(vbo as usize > MAX_BUFFERS && ib as usize > MAX_BUFFERS);
    let (vgpu, igpu) = (gl.ctx().buffer(vbo).unwrap().mem.gpu, gl.ctx().buffer(ib).unwrap().mem.gpu);
    assert!(vgpu != 0 && igpu != 0 && vgpu != igpu, "each buffer has storage of its own");
    // SAFETY: plain GL calls; the pointers are buffer offsets.
    unsafe {
        glFlush(); /* kick id 1 */
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.attribs[0].buffer_gpu, vgpu, "the vertex buffer is read in place");
    assert_eq!(d.draw.index_buf_gpu, igpu, "the element buffer is read in place");
    assert_eq!(gl.ctx().buffer(vbo).unwrap().last_use, 1);
    assert_eq!(gl.ctx().buffer(ib).unwrap().last_use, 1);
    // SAFETY: valid names.
    unsafe { glDeleteBuffers(N as GLsizei, names.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn u16_element_buffer_is_used_in_place() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 6] = [0, 1, 2, 2, 1, 0];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL calls.
    unsafe {
        glFlush(); /* kick id 1 */
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.prim, GLES_PRIM_TRIANGLES);
    assert_eq!(d.draw.index_count, 6);
    assert_eq!(d.draw.index_buf_gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu);
    assert!(d.draw.index_cpu.is_null());
    assert_eq!(d.draw.index_bytes, 0);
    assert!(d.index_data.is_empty());
    assert_eq!(gl.ctx().buffer_record(ib).unwrap().last_use, 1, "the kick reads the buffer in place");
    assert_eq!(d.draw.attribs[0].offset, 0, "indexed draws address vertices absolutely");
}

#[test]
fn u16_element_buffer_offset_is_added_to_the_gpu_address() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 6] = [0, 1, 2, 2, 1, 0];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLE_STRIP, 3, GL_UNSIGNED_SHORT, 4 as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl).draw;
    assert_eq!(d.index_buf_gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu + 4);
    assert_eq!(d.index_count, 3);
    assert_eq!(d.prim, GLES_PRIM_TRI_STRIP);
}

/// An element-buffer offset of 2 (a draw from an odd first index, as
/// Mapbox draws its segments): the u16 indices are read in place on
/// every GPU, nothing staged, no index read on the CPU (issue #29255:
/// the PowerVR copied them at every such draw).
#[test]
fn a_u16_element_buffer_at_offset_2_is_read_in_place() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 6] = [7, 0, 1, 2, 1, 0];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    let base = gl.ctx().buffer_record(ib).unwrap().mem.gpu;
    assert!(base.is_multiple_of(4), "the buffer itself is aligned: only the offset is 2");
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 2 as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.index_buf_gpu, base + 2, "in place");
    assert!(d.draw.index_cpu.is_null() && d.draw.index_bytes == 0, "not staged");
    assert_eq!((d.draw.index_count, d.draw.index_size), (3, 2));
}

/// An odd element-buffer offset leaves the u16 indices off a whole
/// index ([`INDEX_ADDR_ALIGN`]): on the PowerVR and the Mali they are staged,
/// the three indices from byte 1 on, not read in place a byte early.
#[test]
fn a_u16_element_buffer_at_an_odd_offset_is_staged_where_the_gpu_needs_it() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    /* from byte 1: 0, 1, 2 (little-endian u16) */
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[9, 0, 0, 1, 0, 2, 0, 0]);
    let base = gl.ctx().buffer_record(ib).unwrap().mem.gpu;
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, std::ptr::dangling::<c_void>()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    if INDEX_ADDR_ALIGN == 1 {
        assert_eq!(d.draw.index_buf_gpu, base + 1, "in place on this GPU");
        return;
    }
    assert_ne!(d.draw.index_buf_gpu, base + 1, "not read in place from an odd address");
    assert!(!d.draw.index_cpu.is_null() && d.draw.index_bytes == 6, "staged");
    assert_eq!(u16s(&d.index_data), [0, 1, 2], "the indices from byte 1 on");
}

#[test]
fn u8_element_buffer_is_widened_into_staging() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[9, 9, 2, 1, 0, 255]);
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::without_provenance(2)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(u16s(&d.index_data), [2, 1, 0]);
    assert_eq!(d.draw.index_bytes, 6);
    assert_ne!(d.draw.index_buf_gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu + 2);
    assert_eq!(u16s(&gl.gpu_bytes(d.draw.index_buf_gpu, 6)), [2, 1, 0]);
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn u32_element_buffer_is_narrowed_into_staging() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u32; 4] = [7, 2, 0, 1];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_POINTS, 3, GL_UNSIGNED_INT, 4 as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(u16s(&d.index_data), [2, 0, 1]);
    assert_eq!(d.draw.index_count, 3);
    assert_eq!(d.draw.prim, GLES_PRIM_POINTS);
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn staged_indices_naming_vertices_past_the_vbo_are_refused() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u32; 3] = [2, 0, 0xffff];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_POINTS, 3, GL_UNSIGNED_INT, core::ptr::null()) };
    /* index 0xffff names a vertex the 3-vertex VBO does not have: the
     * staged range is known, so the GPU is not sent past the buffer */
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
}

/// On a backend that reads u16 indices only, an index above 0xffff has
/// no u16 form: the draw is refused and counted under its own cause
/// (`REF_INDEX_ABOVE_U16`), with no GL error, and nothing reaches the
/// backend. Until issue #29106 it was a GL_INVALID_OPERATION nothing
/// counted, while GL_MAX_ELEMENT_INDEX said 0xffffff.
#[test]
#[cfg(not(feature = "report-es2"))]
fn u32_index_beyond_16_bits_is_a_counted_refusal_on_a_u16_backend() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u32; 3] = [0, 0x1_0000, 1];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    let before = crate::backend::draws_refused();
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_INT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR, "a refusal is no GL error");
    assert!(gl.draws().is_empty(), "nothing reached the backend");
    assert_eq!(crate::backend::draws_refused().wrapping_sub(before), 1, "counted");
}

/// GL_MAX_ELEMENT_INDEX: 0xffff on a u16-only backend (the GL core
/// narrows every index to u16 for it), 2^24 - 1 on one that reads u32.
#[test]
#[cfg(not(feature = "report-es2"))]
fn max_element_index_is_what_the_backend_reads() {
    let gl = Gl::new(16, 16);
    let get = || {
        let mut v: GLint = 0;
        // SAFETY: valid out pointer.
        unsafe { glGetIntegerv(GL_MAX_ELEMENT_INDEX, &mut v) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        v
    };
    assert_eq!(get(), 0xffff, "u16 only");
    gl.backend_takes_u32_indices();
    assert_eq!(get(), 0xff_ffff, "u32: ES 3.0's minimum");
}

/// `n` float vec4 vertices in a VBO, enough for indices above 0xffff,
/// fed to `basic`'s a_pos: an all-float, in-place stream, so nothing
/// needs the vertex range.
#[cfg(not(feature = "report-es2"))]
fn big_vbo(gl: &Gl, n: usize) {
    basic(gl);
    let verts: Vec<f32> = (0..n * 4).map(|i| (i % 7) as f32).collect();
    buffer_with(GL_ARRAY_BUFFER, dword_bytes(&verts));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
}

/// Its tests are ES 3.0's (32-bit indices), which a report-es2 build
/// leaves out.
#[cfg(not(feature = "report-es2"))]
fn u32s(b: &[u8]) -> Vec<u32> {
    b.as_chunks::<4>().0.iter().map(|c| u32::from_ne_bytes(*c)).collect()
}

/// A u32 element buffer on a backend that reads u32 indices is used in
/// place, as a u16 one is: no CPU pass over the indices, index_size 4,
/// the indices above 0xffff intact where the GPU reads them (the
/// three.js mesh of issue #29106 had 100,647 vertices).
#[test]
#[cfg(not(feature = "report-es2"))]
fn u32_element_buffer_is_used_in_place_on_a_u32_backend() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_u32_indices();
    big_vbo(&gl, 0x1_0002);
    let idx: [u32; 6] = [0, 0x1_0000, 1, 0x1_0001, 2, 0];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL calls.
    unsafe {
        glFlush(); /* kick id 1 */
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_INT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    let base = gl.ctx().buffer_record(ib).unwrap().mem.gpu;
    assert_eq!(d.draw.index_size, 4);
    assert_eq!(d.draw.index_count, 6);
    assert_eq!(d.draw.index_buf_gpu, base, "in place");
    assert!(d.draw.index_cpu.is_null() && d.index_data.is_empty(), "not staged");
    assert_eq!(gl.ctx().buffer_record(ib).unwrap().last_use, 1, "the kick reads the buffer in place");
    assert_eq!(u32s(&gl.gpu_bytes(d.draw.index_buf_gpu, 24)), idx);
}

/// Client-side u32 indices on a backend that reads u32 indices are
/// staged as u32 (index_size 4, 4 bytes an index), values intact.
#[test]
#[cfg(not(feature = "report-es2"))]
fn u32_client_indices_are_staged_as_u32_on_a_u32_backend() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_u32_indices();
    big_vbo(&gl, 0x1_0002);
    let idx: [u32; 3] = [0x1_0001, 0, 0x1_0000];
    // SAFETY: `idx` outlives the draw.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_INT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.index_size, 4);
    assert_eq!(d.draw.index_bytes, 12);
    assert_eq!(u32s(&d.index_data), idx);
    assert_eq!(u32s(&gl.gpu_bytes(d.draw.index_buf_gpu, 12)), idx);
}

/// A u32 element buffer whose offset is not a multiple of 4 is not read
/// in place: its indices are staged, still as u32.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_u32_element_buffer_off_4_byte_alignment_is_staged_as_u32() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_u32_indices();
    big_vbo(&gl, 0x1_0002);
    let idx: [u32; 3] = [2, 0x1_0001, 0];
    let mut bytes = std::vec![0u8, 0];
    bytes.extend_from_slice(dword_bytes(&idx));
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &bytes);
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_INT, 2 as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_ne!(d.draw.index_buf_gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu + 2);
    assert_eq!(d.draw.index_size, 4);
    assert_eq!(u32s(&d.index_data), idx);
}

/// The u16 element buffer and the u8 one keep their paths on a backend
/// that reads u32: u16 in place, u8 widened to u16 (index_size 2).
#[test]
fn u16_and_u8_indices_stay_u16_on_a_u32_backend() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_u32_indices();
    basic_vbo(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl).draw;
    assert_eq!((d.index_size, d.index_buf_gpu), (2, gl.ctx().buffer_record(ib).unwrap().mem.gpu));
    let small: [u8; 3] = [2, 1, 0];
    // SAFETY: plain GL calls; `small` outlives the draw.
    unsafe {
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, small.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.index_size, 2);
    assert_eq!(u16s(&d.index_data), [2, 1, 0]);
}

/// With primitive restart on, the rewritten list (built as u32 for
/// every type) is staged at the application's width on a backend that
/// takes u32: u16 for a u16 list, u32 for a u32 one, whose indices
/// above 0xffff stay intact.
///
/// Revert check: stage by the rewritten list's width (`esz` after the
/// rewrite) and the u16 list is staged as u32 (tests/gc_divisor_restart.rs
/// found it on the GC7000).
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_restart_rewrite_keeps_the_applications_index_width_on_a_u32_backend() {
    let gl = Gl::new(16, 16);
    gl.backend_takes_u32_indices();
    big_vbo(&gl, 0x1_0003);
    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glEnable(GL_PRIMITIVE_RESTART_FIXED_INDEX) };
    let idx: [u16; 7] = [0, 1, 2, 0xffff, 2, 1, 0];
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElements(GL_TRIANGLE_STRIP, 7, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.index_size, 2, "a u16 list stays u16");
    assert_eq!(u16s(&d.index_data), [0, 1, 2, 2, 1, 0]);

    let idx: [u32; 7] = [0, 1, 0x1_0002, 0xffff_ffff, 2, 1, 0x1_0000];
    // SAFETY: as above.
    unsafe { glDrawElements(GL_TRIANGLE_STRIP, 7, GL_UNSIGNED_INT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.index_size, 4, "a u32 list stays u32");
    assert_eq!(u32s(&d.index_data), [0, 1, 0x1_0002, 2, 1, 0x1_0000]);
}

#[test]
fn element_range_past_the_buffer_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glDrawElements(GL_TRIANGLES, 4, GL_UNSIGNED_SHORT, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 2 as *const c_void);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(gl.draws().len(), 1);
}

#[test]
fn element_buffer_without_storage_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let mut ib: GLuint = 0;
    // SAFETY: valid out pointer; plain GL calls.
    unsafe {
        glGenBuffers(1, &mut ib);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
}

#[test]
fn client_memory_indices_are_staged() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [2, 0, 1];
    // SAFETY: `idx` outlives the draw.
    unsafe { glDrawElements(GL_TRIANGLE_FAN, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(u16s(&d.index_data), [2, 0, 1]);
    assert_eq!(d.draw.prim, GLES_PRIM_TRI_FAN);
    assert!(d.draw.index_buf_gpu >= HEAP_DATA);
}

#[test]
fn client_vertex_arrays_are_staged_up_to_the_largest_index() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let verts: [f32; 24] = core::array::from_fn(|i| i as f32);
    let idx: [u8; 3] = [4, 0, 2];
    // SAFETY: `verts` (6 vertices) and `idx` outlive the draw.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, idx.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(f32s(&d.attrib_data[0]), verts[..20], "vertices 0..=4");
    assert_eq!(u16s(&d.index_data), [4, 0, 2]);
}

#[test]
fn u16_element_buffer_is_staged_when_the_vertex_range_is_needed() {
    /* a client-side vertex array is converted for exactly 0..=max index,
     * so the indices must be read: they go out staged, not in place */
    let gl = Gl::new(16, 16);
    basic(&gl);
    let idx: [u16; 3] = [1, 2, 0];
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(u16s(&d.index_data), [1, 2, 0]);
    assert_ne!(d.draw.index_buf_gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu);
    assert_eq!(f32s(&d.attrib_data[0]), TRI);
}

/// A u16 element buffer with 16- and 8-bit vertex arrays (a vector map's
/// SHORT positions and UNSIGNED_BYTE data) on a backend whose fetch reads
/// those formats (the GC7000): the arrays are fetched in place, so the draw
/// needs no vertex range, and the indices are read in place too. No CPU
/// pass over them, no staged copy. Until 2026-12-20 only float32 arrays
/// counted as fetched in place here, so every such draw read all its
/// indices on the CPU from the buffer's non-cacheable mapping, a cost in
/// proportion to the index count. On a backend that converts those
/// formats on the CPU the indices are still read, for the vertex range.
#[test]
fn u16_indices_stay_in_place_when_short_and_byte_arrays_are_fetched_in_place() {
    for (gc7000, ty, normalized) in
        [(true, GL_SHORT, 0), (true, GL_UNSIGNED_BYTE, 1), (true, GL_BYTE, 0), (false, GL_SHORT, 0)]
    {
        let gl = Gl::new(16, 16);
        if gc7000 {
            gl.backend_like_gc7000();
        }
        basic(&gl);
        let idx: [u16; 6] = [0, 1, 2, 2, 1, 0];
        let vb = buffer_with(GL_ARRAY_BUFFER, &[1u8; 48]);
        let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&idx));
        let (vgpu, igpu) = (gl.ctx().buffer_record(vb).unwrap().mem.gpu, gl.ctx().buffer_record(ib).unwrap().mem.gpu);
        gl.cache_ops();
        // SAFETY: plain GL calls; the pointers are buffer offsets.
        unsafe {
            glVertexAttribPointer(0, 4, ty, normalized, 0, core::ptr::null());
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{ty:x}");
        /* the CPU's read of the element buffer: its range made visible */
        let read = gl.cache_ops().contains(&CacheOp::Invd { gpu: igpu, off: 0, len: 12 });
        let d = one(&gl);
        if gc7000 {
            assert_eq!(d.draw.attribs[0].buffer_gpu, vgpu, "0x{ty:x}: the array is fetched in place");
            assert_eq!(d.draw.attribs[0].format, map_attrib_format(ty, false));
            assert_eq!(d.draw.index_buf_gpu, igpu, "0x{ty:x}: the indices are read in place");
            assert!(d.draw.index_cpu.is_null() && d.draw.index_bytes == 0, "0x{ty:x}: not staged");
            assert!(d.index_data.is_empty(), "0x{ty:x}: no index copied");
            assert!(!read, "0x{ty:x}: the CPU does not read the indices");
        } else {
            assert_ne!(d.draw.attribs[0].buffer_gpu, vgpu, "converted on the CPU");
            assert_ne!(d.draw.index_buf_gpu, igpu, "the indices are read for the vertex range");
            assert_eq!(u16s(&d.index_data), idx);
            assert!(read, "the CPU reads the indices");
        }
    }
}

#[test]
fn small_indices_pointer_without_an_element_buffer_is_reported() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    gl.logs();
    for _ in 0..5 {
        // SAFETY: the pointer is never dereferenced (that is the point).
        unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 12 as *const c_void) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    // SAFETY: as above.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
    let reports = gl.logs().iter().filter(|l| l.contains("with no ELEMENT_ARRAY_BUFFER bound")).count();
    assert_eq!(reports, 3, "only the first three are logged");
}

#[test]
fn null_indices_report_prints_nil() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    gl.logs();
    // SAFETY: the pointer is never dereferenced.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("glDrawElements: indices (nil) with no ELEMENT_ARRAY_BUFFER")), "{logs:?}");
}

#[test]
fn draw_elements_rejects_other_index_types() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    for type_ in [GL_FLOAT, GL_SHORT, GL_BYTE, GL_INT, 0] {
        // SAFETY: `idx` outlives the call.
        unsafe { glDrawElements(GL_TRIANGLES, 3, type_, idx.as_ptr() as *const c_void) };
        assert_eq!(gl.error(), GL_INVALID_ENUM, "type 0x{type_:x}");
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn index_staging_failure_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    gl.fail_alloc_in(1);
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

#[test]
fn attrib_dump_logs_the_staged_indices() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [2, 0, 1];
    let _dump = AttribDump::on();
    gl.logs();
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void) };
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("indices: 2 0 1 (count 3, max 2, mode 0x4)")), "{logs:?}");
}

#[test]
fn the_attrib_dump_shows_a_few_texels_of_every_bound_texture() {
    /* a texture that renders flat is either flat in memory or sampled
     * wrongly, and nothing else in the log tells the two apart */
    let gl = Gl::new(16, 16);
    textured(&gl);
    let px: Vec<u8> = (0..4 * 4 * 4).map(|i| i as u8).collect();
    // SAFETY: plain GL calls; `px` holds the 4x4 image.
    unsafe {
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
    let _dump = AttribDump::on();
    gl.logs();
    draw_tri(&gl);
    let logs = gl.logs();
    /* (1,1) is texel 5 of the row-major image: bytes 20..24 */
    assert!(logs.iter().any(|l| l.contains("tex unit 0 (4x4 fmt 0):") && l.contains("(1,1)=14151617")), "{logs:?}");
}

#[test]
fn the_attrib_dump_measures_a_glyph_atlas_alpha_box() {
    /* a glyph atlas that samples flat is either empty or holds its
     * glyphs somewhere other than where the text looks */
    let gl = Gl::new(16, 16);
    textured(&gl);
    let (w, h) = (1024usize, 64usize);
    let mut px = std::vec![0u8; w * h * 4];
    for y in 10..12 {
        for x in 100..104 {
            px[(y * w + x) * 4 + 3] = 0xff; /* eight opaque texels */
        }
    }
    // SAFETY: plain GL calls; `px` holds the image.
    unsafe {
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
    let _dump = AttribDump::on();
    gl.logs();
    draw_tri(&gl);
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("tex unit 0 alpha: 8 of 65536 texels, box 100,10..103,11")), "{logs:?}");
}

#[test]
fn draw_range_elements_treats_the_range_as_a_hint() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: `idx` outlives the calls.
    unsafe {
        glDrawRangeElements(GL_TRIANGLES, 5, 4, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "end < start");
        assert!(gl.draws().is_empty());
        glDrawRangeElements(GL_TRIANGLES, 0, 2, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(u16s(&one(&gl).index_data), [0, 1, 2]);
}

/// A back end that asks for an in-place draw's index bounds
/// (`hooks::index_bounds`, the Mali's arch-7 path) for the test's length,
/// and 64 vertices in a vertex buffer, so that every draw below is read in
/// place.
fn bounds_rig() -> (Gl, GLuint) {
    let gl = Gl::new(16, 16);
    crate::gl::hooks::stand_in::set_index_bounds(true);
    let prog = basic(&gl);
    let verts: Vec<f32> = (0..64 * 4).map(|i| (i % 7) as f32).collect();
    buffer_with(GL_ARRAY_BUFFER, dword_bytes(&verts));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    (gl, prog)
}

/// Draw `count` u16 indices from byte `off` of the bound element buffer and
/// give back the draw's bounds (None when it carries none) and the CPU
/// passes made so far.
fn bounded(gl: &Gl, count: GLsizei, off: usize) -> (Option<[u32; 2]>, u32) {
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, count, GL_UNSIGNED_SHORT, core::ptr::without_provenance(off)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(gl);
    assert!(d.draw.index_cpu.is_null(), "read in place");
    let b = d.draw.index_bounds_valid.then_some([d.draw.index_min, d.draw.index_max]);
    (b, crate::gl::index_bounds::passes())
}

/// No back end but the one that asks gets index bounds, or pays a pass
/// over the indices for them: the default stand-in (every GPU's table but
/// the Mali's arch-7 path) leaves the draw as it was.
#[test]
fn a_back_end_that_does_not_ask_gets_no_index_bounds() {
    let gl = Gl::new(16, 16);
    basic_vbo(&gl);
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[0u16, 1, 2]));
    // SAFETY: plain GL call.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
    let d = one(&gl);
    assert!(d.draw.index_cpu.is_null(), "read in place");
    assert!(!d.draw.index_bounds_valid);
    assert_eq!(crate::gl::index_bounds::passes(), 0, "no pass over the indices");
}

/// Mesa's cache (`panfrost_get_index_buffer_bounded`): the first draw of a
/// range reads its indices once, the same draw again does not, another
/// range of the buffer has its own entry, and a write that leaves the
/// indices alone keeps them.
#[test]
fn in_place_index_bounds_are_read_once_per_range() {
    let (gl, _) = bounds_rig();
    /* bytes 6..18: 9, 12, 7, 7, 12, 20 */
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[63u16, 0, 63, 9, 12, 7, 7, 12, 20, 1]));
    assert_eq!(bounded(&gl, 6, 6), (Some([7, 20]), 1), "min index above 0, non-zero offset");
    assert_eq!(bounded(&gl, 6, 6), (Some([7, 20]), 1), "the same range: a hit");
    assert_eq!(bounded(&gl, 3, 6), (Some([7, 12]), 2), "a sub-range: its own entry");
    assert_eq!(bounded(&gl, 3, 0), (Some([0, 63]), 3));
    // SAFETY: the data covers the size passed.
    unsafe { glBufferSubData(GL_ELEMENT_ARRAY_BUFFER, 18, 2, [5u16].as_ptr() as *const c_void) };
    assert_eq!(bounded(&gl, 6, 6), (Some([7, 20]), 3), "a write past the range keeps it");
    assert_eq!(bounded(&gl, 3, 0), (Some([0, 63]), 3));
    let _ = ib;
}

/// Each way the GL writes an element buffer drops the bounds of the
/// indices it wrote: glBufferSubData, glBufferData (new storage), a map
/// for writing and glCopyBufferSubData (ES 3.0); the next draw reads them
/// again and sees the new indices.
#[test]
fn every_write_to_the_indices_drops_their_bounds() {
    let (gl, _) = bounds_rig();
    let ib = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[3u16, 4, 5, 6]));
    assert_eq!(bounded(&gl, 3, 2), (Some([4, 6]), 1));
    // SAFETY: the data covers the size passed.
    unsafe { glBufferSubData(GL_ELEMENT_ARRAY_BUFFER, 6, 2, [40u16].as_ptr() as *const c_void) };
    assert_eq!(bounded(&gl, 3, 2), (Some([4, 40]), 2), "glBufferSubData");
    let new = dword_bytes(&[3u16, 2, 5, 6]);
    // SAFETY: as above.
    unsafe { glBufferData(GL_ELEMENT_ARRAY_BUFFER, 8, new.as_ptr() as *const c_void, GL_STATIC_DRAW) };
    assert_eq!(bounded(&gl, 3, 2), (Some([2, 6]), 3), "glBufferData");
    #[cfg(not(feature = "report-es2"))]
    {
        // SAFETY: a write map of bytes 2..4 of the 8-byte buffer, written
        // within it, then unmapped.
        unsafe {
            let p = glMapBufferRange(GL_ELEMENT_ARRAY_BUFFER, 2, 2, GL_MAP_WRITE_BIT) as *mut u16;
            assert!(!p.is_null());
            p.write_unaligned(30);
            assert_eq!(glUnmapBuffer(GL_ELEMENT_ARRAY_BUFFER), GL_TRUE_B);
        }
        assert_eq!(bounded(&gl, 3, 2), (Some([5, 30]), 4), "a write map");
        let src = buffer_with(GL_COPY_READ_BUFFER, dword_bytes(&[1u16]));
        // SAFETY: plain GL calls on two bound buffers.
        unsafe {
            glBindBuffer(GL_COPY_WRITE_BUFFER, ib);
            glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, 0, 4, 2);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(bounded(&gl, 3, 2), (Some([1, 30]), 5), "glCopyBufferSubData");
        let _ = src;
    }
    /* a deleted buffer's name, made again, starts with nothing kept */
    // SAFETY: a valid name.
    unsafe { glDeleteBuffers(1, &ib) };
    let ib2 = buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[3u16, 50, 51, 52]));
    let before = crate::gl::index_bounds::passes();
    assert_eq!(bounded(&gl, 3, 2), (Some([50, 52]), before + 1), "a new buffer is read");
    let _ = ib2;
}

/// Only an in-place draw carries bounds: u8 indices (widened into staging)
/// and client-memory indices go with their staged copy, and the arrays
/// draw after an indexed one carries none.
#[test]
fn staged_indices_carry_no_bounds() {
    let (gl, _) = bounds_rig();
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[9, 9, 2, 1, 3]);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, core::ptr::without_provenance(2)) };
    let d = one(&gl);
    assert!(!d.draw.index_cpu.is_null() && !d.draw.index_bounds_valid, "u8: staged");
    // SAFETY: plain GL calls.
    unsafe {
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert!(!one(&gl).draw.index_bounds_valid, "an arrays draw");
    assert_eq!(crate::gl::index_bounds::passes(), 0);
}

/// Primitive restart (ES 3.0) reads the indices on the CPU and stages them:
/// the draw never reaches the in-place path, so it carries no bounds.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_primitive_restart_draw_carries_no_bounds() {
    let (gl, _) = bounds_rig();
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, dword_bytes(&[0u16, 1, 2, 0xffff, 2, 1, 3]));
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::state::glEnable(GL_PRIMITIVE_RESTART_FIXED_INDEX);
        glDrawElements(GL_TRIANGLE_STRIP, 7, GL_UNSIGNED_SHORT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert!(!d.draw.index_cpu.is_null() && !d.draw.index_bounds_valid, "staged, no bounds");
    assert_eq!(crate::gl::index_bounds::passes(), 0);
}
