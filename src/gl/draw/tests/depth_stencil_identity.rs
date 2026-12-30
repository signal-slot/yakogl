// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! depth/stencil identity and the clear's targets on the draw record.

use super::*;

fn ds_fields(d: &GlesDraw) -> (u32, u32, u32, u32, u32, u32) {
    (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen, d.ds_w, d.ds_h)
}

/// (a) two FBOs sharing a colour buffer, each with its own depth
/// renderbuffer, draw with different depth ids (the i.MX8MP
/// shared_colorbuffer family); (b) two FBOs sharing one depth
/// renderbuffer draw with the same one.
#[test]
fn the_depth_id_names_the_attached_object() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (_, colour) = fbo_8x8();
    let (d1, d2) = (renderbuffer_8x8(GL_DEPTH_COMPONENT16), renderbuffer_8x8(GL_DEPTH_COMPONENT16));
    // SAFETY: plain GL calls.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, d1) };
    let a = draw_tri(&gl).draw;
    let (_, _) = fbo_8x8();
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, d2);
    }
    let b = draw_tri(&gl).draw;
    assert!(a.depth_id != 0 && b.depth_id != 0 && a.depth_id != b.depth_id, "(a) own depth buffers");
    assert_eq!((a.stencil_id, a.ds_w, a.ds_h), (0, 8, 8));
    assert_eq!(a.depth_id & 0xc000_0000, 0, "a renderbuffer: neither the surface bit nor the texture bit");
    // SAFETY: plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, d1) };
    assert_eq!(ds_fields(&draw_tri(&gl).draw), ds_fields(&a), "(b) one shared depth buffer");
}

/// (c) a D24S8 on both points is one object: stencil_id == depth_id;
/// (d) specifying its storage again changes the generation, not the id.
#[cfg(not(feature = "report-es2"))]
#[test]
fn one_packed_depth_stencil_object_and_its_generation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let ds = renderbuffer_8x8(GL_DEPTH24_STENCIL8);
    // SAFETY: plain GL calls.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds) };
    let a = draw_tri(&gl).draw;
    assert!(a.depth_id != 0 && a.depth_id == a.stencil_id && a.depth_gen == a.stencil_gen, "(c)");
    // SAFETY: plain GL calls; the renderbuffer is still bound.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 8, 8) };
    let b = draw_tri(&gl).draw;
    assert_eq!(b.depth_id, a.depth_id, "(d) the same object");
    assert_ne!(b.depth_gen, a.depth_gen, "(d) new storage");
}

/// A depth-stencil TEXTURE (GL_OES_packed_depth_stencil) on both points
/// is one object too: the backends' packed D24S8, keyed by the texture
/// (the texture bit); another one on the stencil point is another object.
#[test]
fn one_depth_stencil_texture_on_both_points_is_one_object() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let tex = |w: GLsizei| {
        let mut t: GLuint = 0;
        // SAFETY: room for one name; null pixels only allocate.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                (if crate::REPORT_ES2 { GL_DEPTH_STENCIL } else { GL_DEPTH24_STENCIL8 }) as GLint,
                w,
                w,
                0,
                GL_DEPTH_STENCIL,
                GL_UNSIGNED_INT_24_8,
                core::ptr::null(),
            );
        }
        t
    };
    let (ds, other) = (tex(8), tex(8));
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, ds, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_TEXTURE_2D, ds, 0);
    }
    let a = draw_tri(&gl).draw;
    assert!(a.depth_id != 0 && a.depth_id == a.stencil_id && a.depth_gen == a.stencil_gen);
    assert_ne!(a.depth_id & 0x4000_0000, 0, "the texture bit");
    assert_eq!((a.ds_w, a.ds_h), (8, 8));
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_TEXTURE_2D, other, 0) };
    if !(crate::REPORT_ES2 && crate::backend::SEPARATE_DEPTH_STENCIL) {
        /* two images on the points are unsupported in ES 3.0 (4.4.4.2), and
         * in ES 2.0 where the GPU renders no separate ones */
        // SAFETY: plain GL call.
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_UNSUPPORTED);
        return;
    }
    let b = draw_tri(&gl).draw;
    assert_eq!(b.depth_id, a.depth_id);
    assert!(b.stencil_id != 0 && b.stencil_id != b.depth_id, "two objects");
}

/// `ds_id` tells a texture from a renderbuffer of the same name number: a
/// depth-stencil texture on both points of one framebuffer and a D24S8
/// renderbuffer on both points of another are two packed buffers, not one
/// (the PowerVR's DS_PACKED key is this id). Both ids keep bit 31 clear,
/// the window surface's.
#[test]
fn a_depth_stencil_texture_and_a_renderbuffer_of_one_name_have_two_ds_ids() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (fb_tex, _) = fbo_8x8();
    let mut ds: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut ds);
        glBindTexture(GL_TEXTURE_2D, ds);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            (if crate::REPORT_ES2 { GL_DEPTH_STENCIL } else { GL_DEPTH24_STENCIL8 }) as GLint,
            8,
            8,
            0,
            GL_DEPTH_STENCIL,
            GL_UNSIGNED_INT_24_8,
            core::ptr::null(),
        );
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, ds, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_TEXTURE_2D, ds, 0);
    }
    let a = draw_tri(&gl).draw;
    /* a renderbuffer with the texture's name number */
    let mut rb: GLuint = 0;
    while rb < ds {
        // SAFETY: room for one name.
        unsafe { glGenRenderbuffers(1, &mut rb) };
    }
    assert_eq!(rb, ds, "the renderbuffer names reach the texture's number");
    let (fb_rb, _) = fbo_8x8();
    assert_ne!(fb_rb, fb_tex);
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 8, 8);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let b = draw_tri(&gl).draw;
    assert!(a.ds_persist && b.ds_persist);
    assert_ne!(a.ds_id, b.ds_id, "one name number, two objects");
    assert_eq!(b.ds_id, (rb << 16) | rb, "a renderbuffer pair keeps the plain names");
    assert_eq!(a.ds_id, ((ds | 0x4000) << 16) | ds | 0x4000, "a texture's halves carry bit 14");
    assert_eq!((a.ds_id | b.ds_id) & 0x8000_0000, 0);
}

/// (e) the default framebuffer: the surface's id for both, the surface's size.
#[test]
fn the_default_framebuffer_has_the_surface_depth_stencil() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert_eq!(d.depth_id, 0x8000_0000 | (d.target_gpu >> 12) as u32);
    assert_eq!((d.stencil_id, d.ds_w, d.ds_h), (d.depth_id, 16, 16));
}

/// (g) the orphan rule moves a deleted-but-attached depth renderbuffer to
/// another slot when its name is bound again; the framebuffer's
/// depth_id and gen stay those of the kept image.
#[test]
fn the_depth_id_survives_the_orphan_move() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (fbo, _) = fbo_8x8();
    let rb = renderbuffer_8x8(GL_DEPTH_COMPONENT16);
    // SAFETY: plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb) };
    let before = draw_tri(&gl).draw;
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(1, &rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb); /* a new object under the old name */
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 8, 8);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    }
    let after = draw_tri(&gl).draw;
    assert_eq!((after.depth_id, after.depth_gen), (before.depth_id, before.depth_gen));
}

/// (f) glClearBuffer(GL_COLOR, n) clears draw buffer n alone (it was
/// dropped for n > 0). Draw buffer n names a real attachment here:
/// ES 3.0 4.2.3 makes a clear of a GL_NONE draw buffer no effect and no
/// error (src/gl/es3.rs, 2026-11-26; pinned by tests/v3d_clear_mrt4.rs
/// and tests/es3_mrt4_clear_pvr.rs), so an unattached draw buffer would
/// record no clear at all.
#[test]
fn clear_buffer_names_its_one_target() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let red = [1.0f32, 0.0, 0.0, 1.0];
    let m = context::max_draw_buffers() as u32;
    let n = (m - 1).min(2);
    /* attachments and draw buffers 0..m, every draw buffer naming a real
     * image, so the clear below has an image to clear (m is 3 on every
     * GPU today, and 1 with GL_MAX_DRAW_BUFFERS of 1) */
    let tex: Vec<GLuint> = (1..m).map(|_| texture_rgba(8, 8)).collect();
    let bufs: Vec<GLenum> = (0..m).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
    // SAFETY: plain GL calls; `bufs` holds m enums, `tex` m - 1 textures.
    unsafe {
        for (i, t) in tex.iter().enumerate() {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1 + i as GLuint, GL_TEXTURE_2D, *t, 0);
        }
        glDrawBuffers(m as GLsizei, bufs.as_ptr());
    }
    // SAFETY: four readable floats; plain GL calls.
    unsafe {
        /* the last draw buffer this GPU has (2 on the PowerVR, 0 where
         * GL_MAX_DRAW_BUFFERS is 1) */
        crate::gl::es3::glClearBufferfv(GL_COLOR, n as GLint, red.as_ptr());
        crate::gl::state::glClearColor(0.0, 1.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let masks: Vec<(bool, u8)> = gl.draws().iter().map(|d| (d.draw.do_clear, d.draw.clear_target_mask)).collect();
    /* glClear clears the m draw buffers it names and no other (a
     * draw buffer past m is GL_NONE): the mask is 0 -- all -- only when
     * every slot of the list names an image, else one bit per named
     * slot (`clear_target_mask`) */
    let all_mask: u8 = if m as usize >= crate::backend::GLES_MAX_TARGETS { 0 } else { (1u8 << m) - 1 };
    assert_eq!(masks, [(true, 1 << n), (true, all_mask)], "the draw buffer's clear kept apart from the glClear");
}

/// glClear clears only the draw buffers that are not GL_NONE.
#[test]
fn clear_skips_the_draw_buffers_set_to_none() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    // SAFETY: one readable enum; plain GL calls.
    unsafe {
        glDrawBuffers(1, [GL_NONE].as_ptr());
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = &gl.draws()[0].draw;
    /* no draw buffer: no colour is cleared or written, on every backend
     * (the PowerVR does not read clear_target_mask) */
    assert!(!d.do_clear && !d.color_write, "no draw buffer: the clear touches nothing");
    assert_eq!(d.targets[0].gpu, d.target_gpu, "slot 0 stays the frame's target under a zero mask");
}

#[test]
fn incomplete_fbo_draw_is_invalid_framebuffer_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(gl.draws().is_empty());
    // SAFETY: TRI covers the 3 indices' vertices.
    unsafe {
        let idx: [u16; 3] = [0, 1, 2];
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(gl.draws().is_empty());
}

#[test]
fn missing_default_surface_is_invalid_framebuffer_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.ctx().default_surface_valid = false;
    // SAFETY: plain GL call.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    gl.ctx().default_surface_valid = true; /* the guard frees it */
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(gl.draws().is_empty());
}
