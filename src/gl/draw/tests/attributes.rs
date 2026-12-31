// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attributes.

use super::*;

#[test]
fn float_vbo_attribute_is_fetched_in_place() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null()) };
    let d = draw_tri(&gl);
    let a = d.draw.attribs[0];
    assert_eq!(a.vi_reg, 0);
    assert_eq!(a.components, 4);
    assert_eq!(a.format, 0);
    assert_eq!(a.stride, 16, "stride 0 means tightly packed");
    assert_eq!(a.offset, 0);
    assert_eq!(a.buffer_gpu, gl.ctx().buffer_record(vbo).unwrap().mem.gpu);
    assert!(a.cpu.is_null());
    assert_eq!(a.cpu_bytes, 0);
    assert!(d.attrib_data[0].is_empty());
}

#[test]
fn in_place_attribute_folds_first_offset_and_stride() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    buffer_with(GL_ARRAY_BUFFER, &[0u8; 256]);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, 8 as *const c_void);
        glDrawArrays(GL_TRIANGLES, 2, 3);
    }
    let a = one(&gl).draw.attribs[0];
    assert_eq!(a.stride, 24);
    assert_eq!(a.offset, 8 + 2 * 24, "vertex `first` is the first one fetched");
}

#[test]
fn in_place_attribute_wider_than_the_input_fetches_only_the_inputs_components() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("main.vert", "fvgtest_discard.frag"); /* vec2 vertex @0, vec2 tcoord @1 */
    buffer_with(GL_ARRAY_BUFFER, &[0u8; 64]);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.attribs[0].components, 2);
    assert_eq!(d.draw.attribs[0].stride, 16, "the array's own stride");
    assert!(d.attrib_data[0].is_empty());
}

#[test]
fn vbo_attribute_use_is_stamped_with_the_kick_id() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glFlush(); /* nothing recorded: nothing submitted */
    }
    draw_tri(&gl);
    assert_eq!(gl.ctx().buffer_record(vbo).unwrap().last_use, 1);
    // SAFETY: plain GL call.
    unsafe { glFlush() }; /* kick 1 submitted, 2 is recorded next */
    draw_tri(&gl);
    assert_eq!(gl.ctx().buffer_record(vbo).unwrap().last_use, 2);
}

#[test]
fn client_float_array_is_staged() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let d = draw_tri(&gl);
    let a = d.draw.attribs[0];
    assert_eq!((a.vi_reg, a.components, a.format), (0, 4, 0));
    assert_eq!((a.stride, a.offset), (16, 0));
    assert_eq!(a.cpu_bytes, 3 * 16);
    assert!(a.buffer_gpu >= HEAP_DATA && a.buffer_gpu < HEAP_SHADER);
    assert_eq!(f32s(&d.attrib_data[0]), TRI);
    assert_eq!(f32s(&gl.gpu_bytes(a.buffer_gpu, 48)), TRI, "the staging is GPU memory too");
}

#[test]
fn client_array_staging_starts_at_first() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let verts: [f32; 20] = core::array::from_fn(|i| i as f32);
    // SAFETY: `verts` outlives the draw and holds vertices 0..4.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 2, 3);
    }
    let d = one(&gl);
    assert_eq!(d.draw.index_count, 3);
    assert_eq!(f32s(&d.attrib_data[0]), verts[8..20]);
    assert_eq!(d.draw.attribs[0].offset, 0);
}

#[test]
fn client_array_honours_its_stride() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    /* 4 floats of position then 2 of padding per vertex */
    let verts: [f32; 18] = core::array::from_fn(|i| i as f32);
    // SAFETY: `verts` outlives the draw: 3 vertices of 24 bytes.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, verts.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let d = one(&gl);
    assert_eq!(f32s(&d.attrib_data[0]), [0.0, 1.0, 2.0, 3.0, 6.0, 7.0, 8.0, 9.0, 12.0, 13.0, 14.0, 15.0]);
    assert_eq!(d.draw.attribs[0].stride, 16, "the staged copy is tightly packed");
}

#[test]
fn array_narrower_than_the_input_is_widened_with_0_0_0_1() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let xy: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    // SAFETY: `xy` outlives the draw: 3 vertices of 2 floats.
    unsafe {
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, xy.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let d = one(&gl);
    assert_eq!(d.draw.attribs[0].components, 4);
    assert_eq!(f32s(&d.attrib_data[0]), [1.0, 2.0, 0.0, 1.0, 3.0, 4.0, 0.0, 1.0, 5.0, 6.0, 0.0, 1.0]);
}

#[test]
fn narrow_float_vbo_array_is_converted_not_fetched_in_place() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let xy: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&xy));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe { glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, core::ptr::null()) };
    let d = draw_tri(&gl);
    assert_ne!(d.draw.attribs[0].buffer_gpu, gl.ctx().buffer_record(vbo).unwrap().mem.gpu);
    assert_eq!(f32s(&d.attrib_data[0]), [1.0, 2.0, 0.0, 1.0, 3.0, 4.0, 0.0, 1.0, 5.0, 6.0, 0.0, 1.0]);
}

/// On a backend whose fetch fills the components an array lacks
/// (`GLES_ATTRIBF_NARROW`: the GC7000, Mali) the same narrow array is fetched in
/// place with its own two components: nothing converted, no vertex range.
/// An integer array (glVertexAttribIPointer) narrower than its input is
/// still widened here, with the integer 1 in `w`.
#[test]
fn narrow_vbo_array_is_fetched_in_place_where_the_fetch_fills_the_rest() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    basic(&gl);
    let xy: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&xy));
    let gpu = gl.ctx().buffer_record(vbo).unwrap().mem.gpu;
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe { glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, core::ptr::null()) };
    let d = draw_tri(&gl);
    let a = d.draw.attribs[0];
    assert_eq!((a.buffer_gpu, a.components, a.format, a.stride), (gpu, 2, GLES_ATTRIBF_FLOAT32, 8));
    assert!(d.attrib_data[0].is_empty(), "nothing converted");

    let ints: [i32; 6] = [1, 2, 3, 4, 5, 6];
    let ivbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&ints));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe { glVertexAttribIPointer(0, 2, GL_INT, 0, core::ptr::null()) };
    let d = draw_tri(&gl);
    assert_ne!(d.draw.attribs[0].buffer_gpu, gl.ctx().buffer_record(ivbo).unwrap().mem.gpu, "converted");
    assert_eq!(d.draw.attribs[0].components, 4);
    let rows: Vec<u32> = d.attrib_data[0].chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
    assert_eq!(rows, [1, 2, 0, 1, 3, 4, 0, 1, 5, 6, 0, 1], "w is the integer 1");
}

/// No vertex element is fetched past the memory behind it. A record that
/// claims more components than an element can hold -- etna_shc's
/// 16-component mat4 before per-column expansion -- is refused with
/// GL_INVALID_OPERATION on every sourcing path, and nothing reaches the
/// backend.
#[test]
fn an_attribute_that_would_be_fetched_out_of_range_is_refused() {
    for path in ["client array", "vbo", "no array"] {
        let gl = Gl::new(16, 16);
        let prog = basic(&gl);
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        p.rvs.attribs[0].components = 16;
        keep_vertex_inputs(p);
        let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
        // SAFETY: plain GL calls; TRI is a static.
        unsafe {
            match path {
                "vbo" => glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null()),
                "no array" => glDisableVertexAttribArray(0),
                _ => {
                    glBindBuffer(GL_ARRAY_BUFFER, 0);
                    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void)
                }
            }
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        let _ = vbo;
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{path}");
        assert!(gl.draws().is_empty(), "{path}: nothing may reach the backend");
    }
}

#[test]
fn a_fetch_fits_exactly_to_its_last_byte() {
    let pa = |components: u8, stride: u32| GlesAttrib { components, stride, ..GlesAttrib::ZERO };
    assert!(fetch_fits(&pa(4, 16), 3, 16, 48), "three packed vec4s in 48 bytes");
    assert!(!fetch_fits(&pa(4, 16), 3, 16, 47), "one byte short");
    assert!(!fetch_fits(&pa(16, 64), 3, 64, 48), "gl_test 63's mat4: a 64-byte stride over 16-byte rows");
    assert!(!fetch_fits(&pa(0, 16), 3, 0, 48), "no components is not an element");
    assert!(fetch_fits(&pa(4, 0), 1000, 16, 16), "a zero stride reads one element");
}

/// A mat4 attribute is four vertex inputs, one per column, each four
/// wide, into registers vi_reg .. vi_reg + 3, each staged from its own
/// location's array: gl_test 63 (matattr) and the case whose etna_shc
/// program left the GPU drawing garbage for later clients. The table
/// (etna_shc) records it as 16 components, the in-process compiler as 4;
/// whichever built the program, the elements must be these.
#[cfg(feature = "gpu-vivante")] /* the PowerVR table has no matattr */
#[test]
fn a_matrix_attribute_is_one_input_per_column() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("matattr4.vert", "matattr.frag");
    let tri: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    /* column k of vertex v holds 100k + 4v + (0..4) */
    let cols: [[f32; 12]; 4] =
        core::array::from_fn(|k| core::array::from_fn(|i| (100 * k + (i / 4) * 4 + i % 4) as f32));
    // SAFETY: plain GL calls; the arrays outlive the draw.
    unsafe {
        glUseProgram(prog);
        assert_eq!(glGetAttribLocation(prog, c"a_xf".as_ptr()), 1);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        for (k, col) in cols.iter().enumerate() {
            glVertexAttribPointer(1 + k as GLuint, 4, GL_FLOAT, 0, 0, col.as_ptr() as *const c_void);
            glEnableVertexAttribArray(1 + k as GLuint);
        }
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.num_attribs, 5, "a_pos and four columns");
    for (k, col) in cols.iter().enumerate() {
        let a = d.draw.attribs[1 + k];
        assert_eq!((a.vi_reg, a.components, a.stride), (1 + k as u8, 4, 16), "column {k}");
        assert_eq!(a.cpu_bytes, 3 * 16, "column {k}: the copy covers what the stride walks");
        assert_eq!(f32s(&d.attrib_data[1 + k]), col, "column {k} is staged from its own location");
    }
}

/// dEQP-GLES2 default_vertex_attrib.mat{2,3,4}.vertex_attrib_* as dEQP
/// drives it, through the in-process compiler: the arrays stay disabled,
/// glVertexAttrib* loads column 1 (the base location + 1) and the shader
/// reads `a_value[1]`. Every one of the 16 failed on the i.MX8MP Zephyr
/// run (2026-09-24). The GL core's part: the draw stages one zero-stride
/// constant per column, column 1 carrying the value and the others their
/// untouched (0, 0, 0, 1), on consecutive input registers. HOST-ONLY:
/// what the back end reads from those registers is not covered here.
///
/// It was ignored while the GC7000 code generator dropped a matrix
/// attribute read only through a column past the first (`select.rs`
/// decided an input was used by the exact slot of a `LoadInput`, so
/// `a_value` left the attribute table and glGetAttribLocation answered
/// -1); f318bd77 made any column's read keep the whole matrix.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[test]
fn a_matrix_default_attribute_stages_the_set_column_and_the_defaults() {
    use std::ffi::CString;
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = Gl::new(32, 32);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let fs = CString::new("varying highp vec4 v_color;\nvoid main (void) { gl_FragColor = v_color; }\n").unwrap();
    let value = [0.1f32, 0.7, 1.0, 0.6]; /* dEQP's second test value */
    for (cols, ty, colour) in [
        (2usize, "mat2", "vec4(v.xy, 0.0, 1.0)"),
        (3, "mat3", "vec4(v.xyz, 1.0)"),
        (4, "mat4", "vec4((v.xy + v.zz) / 2.0, v.w, 1.0)"),
    ] {
        let vs_src = std::format!(
            "attribute highp vec4 a_position;\nattribute highp {ty} a_value;\nvarying highp vec4 v_color;\n\
             void main (void)\n{{\n    gl_Position = a_position;\n    highp vec{cols} v = a_value[1];\n    \
             v_color = {colour};\n}}\n"
        );
        let vs = CString::new(vs_src.clone()).unwrap();
        // SAFETY: plain GL calls on handles this test owns; TRI is a static.
        let (pos, val) = unsafe {
            let sh = |kind: GLenum, t: &CString| {
                use crate::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
                let s = glCreateShader(kind);
                let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                s
            };
            let p = glCreateProgram();
            glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
            glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{vs_src}");
            glUseProgram(p);
            let pos = glGetAttribLocation(p, c"a_position".as_ptr());
            let val = glGetAttribLocation(p, c"a_value".as_ptr());
            assert!(pos >= 0 && val >= 0, "{ty}: locations {pos} {val}");
            for i in 0..MAX_VERTEX_ATTRIBS as GLuint {
                glDisableVertexAttribArray(i);
                glVertexAttrib4f(i, 0.0, 0.0, 0.0, 1.0);
            }
            glVertexAttribPointer(pos as GLuint, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
            glEnableVertexAttribArray(pos as GLuint);
            glVertexAttrib4f(val as GLuint + 1, value[0], value[1], value[2], value[3]);
            (pos as GLuint, val as GLuint)
        };
        let d = draw_tri(&gl);
        let n = usize::from(d.draw.num_attribs);
        assert_eq!(n, 1 + cols, "{ty}: a_position and one input per column");
        /* the columns: every zero-stride constant of the draw, by register */
        let mut columns: Vec<(u8, Vec<f32>)> = (0..n)
            .filter(|&i| d.draw.attribs[i].stride == 0)
            .map(|i| (d.draw.attribs[i].vi_reg, f32s(&d.attrib_data[i])))
            .collect();
        columns.sort_by_key(|c| c.0);
        assert_eq!(columns.len(), cols, "{ty}: one constant per column (pos {pos}, value {val})");
        let base = columns[0].0;
        for (k, (reg, data)) in columns.iter().enumerate() {
            assert_eq!(*reg, base + k as u8, "{ty}: column {k} on the next register");
            let want: &[f32] = if k == 1 { &value[..cols] } else { &[0.0, 0.0, 0.0, 1.0][..cols] };
            assert_eq!(&data[..cols], want, "{ty}: column {k}");
        }
    }
}
