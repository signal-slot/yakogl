// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the channel order of a texture the pixel engine rendered into On a backend whose RGBA8888 target is B,G,R,A (the GC7000), a texture a draw rendered into holds B,G,R,A texels and one the CPU uploaded holds R,G,B,A. The GL core keeps which (`GlTexture::pe_order`, texture::take_pe_order) and the binding's `bgra` carries it. The GC7000 backend used to guess it from a ring of the last 8 render-target addresses, wrong three ways, all set by the order of the draws (dEQP fbo.render on the i.MX8MP, order-dependent at da80e725)..

use super::*;

/// Render one triangle into `tex` through a framebuffer of its own,
/// sampling `src` (never `tex` itself: no feedback loop).
fn render_into(tex: GLuint, src: GLuint) {
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls; TRI is a static.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindTexture(GL_TEXTURE_2D, src);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
}

/// Hazard 1: a texture rendered into is B,G,R,A for as long as nothing
/// re-specifies it, however many other targets are rendered after it.
#[test]
fn a_rendered_texture_stays_in_the_pixel_engines_order_after_other_targets() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let src = texture_rgba(8, 8);
    let t = texture_rgba(8, 8);
    render_into(t, src);
    for _ in 0..9 {
        render_into(texture_rgba(8, 8), src);
    }
    assert_eq!(sampled(&gl, t).bgra, 1, "B,G,R,A: the pixel engine wrote it");
    assert_eq!(sampled(&gl, src).bgra, 0, "R,G,B,A: only the CPU wrote it");
}

/// Hazard 3: glTexSubImage2D into a texture the pixel engine wrote puts
/// its texels in the same B,G,R,A order, so the whole texture has one
/// order (dEQP fbo.render.texsubimage.{after,between}_render_tex2d_*).
#[test]
fn a_sub_image_upload_into_a_rendered_texture_takes_its_order() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let src = texture_rgba(8, 8);
    let t = texture_rgba(8, 8);
    render_into(t, src);
    let texel = [0x11u8, 0x22, 0x33, 0x44];
    // SAFETY: a 1x1 RGBA image; plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let tex = &gl.ctx().objs().textures[t as usize];
    // SAFETY: level 0's first texel lies inside the live CPU mapping.
    let stored = unsafe { core::slice::from_raw_parts((tex.mem.cpu as *const u8).add(tex.level_off[0] as usize), 4) };
    assert_eq!(stored, &[0x33, 0x22, 0x11, 0x44], "stored B,G,R,A like the rest");
    assert_eq!(sampled(&gl, t).bgra, 1);
}

/// The first render converts every texel the CPU wrote, not only the
/// ones the draw covers: the pixel engine leaves the rest as they were,
/// so a flag alone would leave the texture half in each order.
#[test]
fn the_first_render_into_a_texture_converts_all_its_texels() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let src = texture_rgba(8, 8);
    let texels: Vec<u8> = (0..8 * 8).flat_map(|i| [i as u8, 0x80, 0xf0 - i as u8, 0x55]).collect();
    let t = texture_rgba(8, 8);
    // SAFETY: 8x8 RGBA texels; plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr() as *const c_void);
    }
    render_into(t, src);
    let tex = &gl.ctx().objs().textures[t as usize];
    assert!(tex.pe_order);
    // SAFETY: level 0 (8x8, pitch 8) lies inside the live CPU mapping.
    let stored =
        unsafe { core::slice::from_raw_parts((tex.mem.cpu as *const u8).add(tex.level_off[0] as usize), 8 * 8 * 4) };
    for i in 0..64usize {
        assert_eq!(&stored[i * 4..i * 4 + 4], &[0xf0 - i as u8, 0x80, i as u8, 0x55], "texel {i}: B,G,R,A");
    }
}

/// Not on a backend whose RGBA8888 target is R,G,B,A (the PowerVR): the
/// texels stay as the CPU wrote them and nothing is flagged.
#[test]
fn a_rendered_texture_keeps_the_cpus_order_where_the_target_is_rgba() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let src = texture_rgba(8, 8);
    let t = texture_rgba(8, 8);
    render_into(t, src);
    assert!(!gl.ctx().objs().textures[t as usize].pe_order);
    assert_eq!(sampled(&gl, t).bgra, 0);
}

/// glReadPixels of a texture target gives back the texels as GL holds
/// them whichever order they are stored in: R,G,B,A as the CPU wrote them
/// before any render (it used to swap them, taking every RGBA8888 target
/// on this backend for B,G,R,A), and the same after the first render
/// converted the storage.
#[test]
fn reading_a_texture_target_back_is_right_before_and_after_the_first_render() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let texels: Vec<u8> = (0..8 * 8).flat_map(|i| [i as u8, 0x80, 0xf0 - i as u8, 0x55]).collect();
    let t = texture_rgba(8, 8);
    // SAFETY: 8x8 RGBA texels; plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr() as *const c_void);
    }
    let read = || {
        let mut fbo: GLuint = 0;
        let mut out = std::vec![0u8; 8 * 8 * 4];
        // SAFETY: plain GL calls; `out` holds 8x8 RGBA.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
            glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
        }
        out
    };
    assert_eq!(read(), texels, "never rendered: as uploaded");
    let src = texture_rgba(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls; a triangle into t that the mock never rasterises.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        glBindTexture(GL_TEXTURE_2D, src);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    assert!(gl.ctx().objs().textures[t as usize].pe_order);
    assert_eq!(read(), texels, "rendered (converted): the same texels");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// Storage the CPU never wrote (glTexImage2D with no data: a render
/// target) is not converted at the first render -- its texels are
/// undefined, and a pass over a 1080p target costs 10-100 ms -- only
/// flagged (frontend4's review of ee1d5894).
#[test]
fn a_render_target_the_cpu_never_wrote_is_flagged_without_a_pass() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let src = texture_rgba(8, 8);
    let mut t: GLuint = 0;
    // SAFETY: valid out pointer; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    let (cpu, off) = {
        let tex = &gl.ctx().objs().textures[t as usize];
        assert!(!tex.cpu_wrote, "allocated and cleared, nothing written");
        (tex.mem.cpu as *mut u8, tex.level_off[0] as usize)
    };
    /* what an undefined texel might hold: a pass would swap it */
    // SAFETY: level 0's first texel inside the live CPU mapping.
    unsafe {
        core::ptr::copy_nonoverlapping([1u8, 2, 3, 4].as_ptr(), cpu.add(off), 4);
        crate::osal::cache_flush(cpu.add(off) as *mut c_void, 4);
    }
    render_into(t, src);
    let tex = &gl.ctx().objs().textures[t as usize];
    assert!(tex.pe_order);
    // SAFETY: as above.
    assert_eq!(unsafe { core::slice::from_raw_parts(cpu.add(off), 4) }, &[1, 2, 3, 4], "no pass over it");
}

/// A level kept through a re-layout (levels uploaded before level 0,
/// relayout_keeping_levels) keeps the texture's channel order with its
/// bytes (frontend4's must-fix on ee1d5894): texels in the pixel engine's
/// order, then a level 0 of a chain shape that keeps level 1 -- level 1's
/// texels are still B,G,R,A and the texture says so. The state is set up
/// by hand: a render into level 1 while level 0 is undefined is an
/// incomplete framebuffer here, but an image's storage can arrive so.
#[test]
fn a_level_kept_through_a_relayout_keeps_the_channel_order() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    /* level 2 first, 1x2: the chain it implies has a 4x8 level 0; then
     * a 2x8 level 0, whose level 2 is 1x2 too (clamped to one texel
     * wide), so the re-layout keeps it */
    let l2: [u8; 8] = [0x10, 0x40, 0xc0, 0x77, 0x11, 0x41, 0xc1, 0x78];
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; `l2` is a 1x2 RGBA image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            2,
            GL_RGBA as GLint,
            1,
            2,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            l2.as_ptr() as *const c_void,
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    {
        /* as texture::take_pe_order leaves it: every texel B,G,R,A */
        let tex = &mut gl.ctx().objs().textures[t as usize];
        // SAFETY: the texture's whole CPU mapping.
        unsafe {
            let b = core::slice::from_raw_parts_mut(tex.mem.cpu as *mut u8, tex.mem.size & !3);
            for px in b.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            crate::osal::cache_flush(tex.mem.cpu, tex.mem.size);
        }
        tex.pe_order = true;
    }
    let l0 = std::vec![0u8; 2 * 8 * 4];
    // SAFETY: a 2x8 RGBA image.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            2,
            8,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            l0.as_ptr() as *const c_void,
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let tex = &gl.ctx().objs().textures[t as usize];
    assert!(tex.level_defined & 0b100 != 0, "level 2 was kept");
    assert!(tex.pe_order, "the kept level's bytes are still B,G,R,A");
    let pitch = tex.level_pitch(1) as usize * 4;
    let at = tex.level_off[2] as usize;
    // SAFETY: level 2's two rows inside the live CPU mapping.
    let lv = unsafe { core::slice::from_raw_parts((tex.mem.cpu as *const u8).add(at), pitch + 4) };
    assert_eq!(&lv[..4], &[0xc0, 0x40, 0x10, 0x77], "level 2 row 0");
    assert_eq!(&lv[pitch..pitch + 4], &[0xc1, 0x41, 0x11, 0x78], "level 2 row 1");
    assert_eq!(sampled(&gl, t).bgra, 1, "and the binding says so");
}

/// Hazard 2, the GL core's half (it holds today; the backend's half is
/// vivante backend_tests' a_cpu_upload_at_a_rendered_address_...): a
/// texture the CPU uploaded is R,G,B,A even when its storage is a block a
/// rendered texture freed. Whether the block is reused is the heap's
/// business; the test says which it saw.
#[test]
fn a_new_upload_is_in_the_cpus_order_whatever_storage_it_reuses() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    textured(&gl);
    let src = texture_rgba(8, 8);
    let t = texture_rgba(8, 8);
    render_into(t, src);
    let old = gl.ctx().objs().textures[t as usize].mem.gpu;
    // SAFETY: a live name.
    unsafe { glDeleteTextures(1, &t) };
    let u = texture_rgba(8, 8);
    let b = sampled(&gl, u);
    std::println!("reused the rendered texture's storage: {}", b.base_gpu == old);
    assert_eq!(b.bgra, 0, "R,G,B,A: the CPU wrote it");
}
