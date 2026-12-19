// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! storage reallocation.

use super::*;

#[test]
fn respecifying_same_or_smaller_size_reuses_the_storage() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let gpu = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.mem_events();
    tex_image(0, 8, 8, GL_RGB, GL_UNSIGNED_BYTE, &[]);
    tex_image(0, 3, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(9));
    assert_eq!(gl.mem_events(), []);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.mem.gpu, t.width, t.height, t.chain_levels), (gpu, 3, 3, 1));
    assert_eq!(storage(&gl, name)[16..28], ramp(9)[12..24], "row 1 at the new pitch");
}

#[test]
fn respecifying_larger_size_frees_and_reallocates() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let old = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.mem_events();
    tex_image(0, 6, 6, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let new = gl.ctx().objs().textures[name as usize].mem.gpu;
    assert_eq!(
        gl.mem_events(),
        [MemEvent::Free { gpu: old }, MemEvent::Alloc { heap: HEAP_DATA, size: 144, gpu: new }]
    );
    assert_eq!(gl.live_allocs(), 2);
}

#[test]
fn respecifying_while_a_kick_samples_it_gets_fresh_storage() {
    /* copy-on-write: the pending kick still samples the old texels */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let old = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.ctx().objs().textures[name as usize].last_use = 7;
    gl.set_kick_pending(7, true);
    gl.mem_events();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    let new = gl.ctx().objs().textures[name as usize].mem.gpu;
    assert_ne!(new, old);
    let ev = gl.mem_events();
    assert!(ev.contains(&MemEvent::Free { gpu: old }));
    assert!(ev.iter().any(|e| matches!(e, MemEvent::Alloc { gpu, .. } if *gpu == new)));
    assert_eq!(storage(&gl, name)[..64], ramp(16)[..]);
}

#[test]
fn respecifying_after_the_kick_completed_reuses_the_storage() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    gl.ctx().objs().textures[name as usize].last_use = 7;
    gl.set_kick_pending(8, true); /* another kick */
    gl.mem_events();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    assert_eq!(gl.mem_events(), []);
}

#[test]
fn tex_image_over_external_storage_allocates_its_own() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0x77u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_XRGB8888), 0);
    gl.mem_events();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(!t.external && !t.bgra);
    assert_ne!(t.mem.gpu, mem.gpu);
    let ev = gl.mem_events();
    assert_eq!(ev.len(), 1, "the image is not freed: {ev:?}");
    assert!(matches!(ev[0], MemEvent::Alloc { .. }));
    assert_eq!(backing, vec![0x77u8; 64], "the image is not written");
}

#[test]
fn tex_image_over_compressed_storage_reallocates_as_rgba8() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let blocks = [0u8; 16 * 16];
    // SAFETY: 16 blocks of 16 bytes.
    unsafe {
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGBA8_ETC2_EAC, 16, 16, 0, 256, ptr(&blocks));
    }
    let old = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.mem_events();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(t.texfmt, GLES_TEXFMT_RGBA8);
    assert!(gl.mem_events().contains(&MemEvent::Free { gpu: old }));
}
