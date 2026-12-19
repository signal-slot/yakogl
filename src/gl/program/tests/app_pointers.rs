// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! application pointers of any alignment.

use super::*;

/// A copy of `v` at an odd address, as the setters receive it from an application that cast a byte buffer.
fn misaligned<T: Copy>(buf: &mut [u8], v: &[T]) -> *const T {
    let n = core::mem::size_of_val(v);
    assert!(buf.len() > n);
    // SAFETY: buf holds n bytes from offset 1.
    unsafe { core::ptr::copy_nonoverlapping(v.as_ptr() as *const u8, buf.as_mut_ptr().add(1), n) };
    buf[1..].as_ptr() as *const T
}

#[test]
fn setters_and_getters_accept_misaligned_application_arrays() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut inbuf = [0u8; 80];
    let mut outbuf = [0u8; 80];
    let m: Vec<f32> = (0..16).map(|i| i as f32 + 1.0).collect();
    // SAFETY: the misaligned copies hold the values announced; the output holds 16 floats from offset 1.
    unsafe {
        glUniform4fv(loc(p, "v4"), 1, misaligned(&mut inbuf, &[1.5f32, 2.5, 3.5, 4.5]));
        assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&[1.5, 2.5, 3.5, 4.5]));
        glUniform4iv(loc(p, "i4"), 1, misaligned(&mut inbuf, &[-1i32, 2, -3, 4]));
        assert_eq!(vs_bits(&gl, p, 140, 4), [0xffff_ffff, 2, 0xffff_fffd, 4]);
        glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, misaligned(&mut inbuf, &m));
        assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&m));

        let out = outbuf.as_mut_ptr().add(1) as *mut GLfloat;
        glGetUniformfv(p, loc(p, "m4"), out);
        for (i, want) in m.iter().enumerate() {
            assert_eq!(f32::from_ne_bytes(outbuf[1 + i * 4..5 + i * 4].try_into().unwrap()), *want);
        }
        let iv = outbuf.as_mut_ptr().add(1) as *mut GLint;
        glGetUniformiv(p, loc(p, "i4"), iv);
        assert_eq!(GLint::from_ne_bytes(outbuf[1..5].try_into().unwrap()), -1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn program_queries_write_through_misaligned_pointers() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let mut buf = [0u8; 24];
    // SAFETY: the outputs are inside buf, at an odd offset.
    unsafe {
        glGetProgramiv(p, GL_ACTIVE_UNIFORMS, buf.as_mut_ptr().add(1) as *mut GLint);
        assert_eq!(GLint::from_ne_bytes(buf[1..5].try_into().unwrap()), 2);
        let mut name = [0u8; 16];
        glGetActiveUniform(
            p,
            0,
            16,
            buf.as_mut_ptr().add(5) as *mut GLsizei,
            buf.as_mut_ptr().add(9) as *mut GLint,
            buf.as_mut_ptr().add(13) as *mut GLenum,
            name.as_mut_ptr() as *mut GLchar,
        );
        assert_eq!(GLsizei::from_ne_bytes(buf[5..9].try_into().unwrap()), 8, "length of \"viewSize\"");
        assert_eq!(GLint::from_ne_bytes(buf[9..13].try_into().unwrap()), 1, "size");
        assert_eq!(GLenum::from_ne_bytes(buf[13..17].try_into().unwrap()), GL_FLOAT_VEC2, "type");
        let v = gl.ctx().objs().programs[obj_index(p)].vs;
        glGetAttachedShaders(p, 2, buf.as_mut_ptr().add(17) as *mut GLsizei, buf.as_mut_ptr().add(1) as *mut GLuint);
        assert_eq!(GLsizei::from_ne_bytes(buf[17..21].try_into().unwrap()), 2);
        assert_eq!(GLuint::from_ne_bytes(buf[1..5].try_into().unwrap()), v);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}
