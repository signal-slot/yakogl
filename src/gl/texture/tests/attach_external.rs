// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! texture_attach_external.

use super::*;

#[test]
fn attach_external_rgba_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 8 * 4 * 4];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 8, 4, backend::GLES_SURF_RGBA8888), 0);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(t.external && !t.bgra);
    assert_eq!((t.mem.gpu, t.mem.size), (mem.gpu, mem.size));
    assert_eq!((t.width, t.height, t.format, t.type_), (8, 4, GL_RGBA, GL_UNSIGNED_BYTE));
    assert_eq!(t.texfmt, GLES_TEXFMT_RGBA8);
    /* a single 2D buffer: no chain even though 8x4 is a power of two */
    assert_eq!((t.chain_levels, t.levels, t.level_off[0]), (1, 1, 0));
    assert_eq!(gl.mem_events(), []);
}

#[test]
fn attach_external_xrgb_image_is_flagged_bgra() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_XRGB8888), 0);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(t.bgra);
    assert_eq!((t.texfmt, t.format, t.type_), (GLES_TEXFMT_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE));
}

#[test]
fn attach_external_rgb565_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 32];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_RGB565), 0);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(t.external && !t.bgra);
    assert_eq!((t.texfmt, t.format, t.type_), (GLES_TEXFMT_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5));
}

#[test]
fn attach_external_frees_owned_storage_but_not_a_previous_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let owned = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.mem_events();
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    assert_eq!(gl.mem_events(), [MemEvent::Free { gpu: owned }]);
    let mut backing2 = vec![0u8; 64];
    let mem2 = external_mem_at(&mut backing2, 0x5678_0000);
    assert_eq!(texture_attach_external(gl.ctx(), &mem2, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    assert_eq!(gl.mem_events(), []);
    assert_eq!(gl.ctx().objs().textures[name as usize].mem.gpu, 0x5678_0000);
}

#[test]
fn attach_external_over_a_compressed_texture_clears_the_block_layout() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.texfmt, t.block_w, t.block_h, t.block_bytes), (GLES_TEXFMT_RGBA8, 0, 0, 0));
}

#[test]
fn attach_external_fails_without_texture_or_with_empty_size() {
    let gl = TestGl::new(4, 4);
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    /* nothing bound is the default texture object, which takes an image
     * like any other (ES 3.0 3.8); an empty size is still refused */
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    assert!(gl.ctx().objs().textures[MAX_TEXTURES].external);
    let name = new_tex();
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 0, 4, backend::GLES_SURF_RGBA8888), -1);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 0, backend::GLES_SURF_RGBA8888), -1);
    assert!(!gl.ctx().objs().textures[name as usize].external);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attach_external_c_entry_point() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    // SAFETY: null or a valid descriptor.
    unsafe {
        assert_eq!(gl_texture_attach_external(core::ptr::null(), 4, 4, 0, core::ptr::null_mut()), -1);
        assert_eq!(gl_texture_attach_external(&mem, 4, 4, backend::GLES_SURF_RGBA8888, core::ptr::null_mut()), 0);
    }
    assert!(gl.ctx().objs().textures[name as usize].external);
}

#[test]
fn generate_mipmap_takes_the_texture_off_an_external_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0x11u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    gl.mem_events();
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(!t.external && t.mem.gpu != mem.gpu, "storage of its own");
    assert_eq!((t.levels, t.level_defined), (3, 0b111));
    assert!(!gl.mem_events().iter().any(|e| matches!(e, MemEvent::Free { .. })), "the image is the caller's");
    assert_eq!(backing, vec![0x11u8; 64]);
}

/// No filter takes RGB565 texels: the texture stays on the image.
#[test]
fn generate_mipmap_on_an_external_rgb565_image_is_a_no_op() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0x11u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_RGB565), 0);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].levels, 1);
    assert_eq!(backing, vec![0x11u8; 64]);
}
