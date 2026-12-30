// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000: glGenerateMipmap on storage nobody has written leaves its texels
//! unwritten (issue #35149). glmark2's terrain asks for the chain of two
//! empty 800x600 targets at setup; marked CPU-written, each had its first
//! render swap red and blue of every texel in uncached memory
//! (`texture::take_pe_order`).
//!
//! The real GL core and Vivante back end over the stand-in OSAL of
//! `gc_scene_kicks.rs`, whose GPU writes no texel: what the storage holds is
//! what the CPU left there. New allocations are filled with 0xa5, so a zero
//! read back is the library's clear. A texel written into the mapping behind
//! the library's back tells whether a pass ran over it: the conversion swaps
//! its red and blue, the CPU's mipmap filter averages it into level 1.
//!
//! The gate's row is the ES 3.0 report's, which has 3D textures. The board's
//! glmark2 image reports ES 2.0; the other cases run under that set too:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mipmap_unwritten
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_mipmap_unwritten
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::framebuffer::{glBindFramebuffer, glFramebufferTexture2D, glGenFramebuffers};
use yakogl::gl::state::{glClear, glClearColor};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

const MARK: [u8; 4] = [0x10, 0x40, 0xc0, 0x80];
const SWAPPED: [u8; 4] = [0xc0, 0x40, 0x10, 0x80];

unsafe extern "C" fn dirty_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    let alloc = OSAL.gpu_alloc.expect("the stand-in allocates");
    // SAFETY: the library's arguments, handed on; a successful allocation
    // maps `size` bytes.
    unsafe {
        let rc = alloc(heap, size, flags, out);
        if rc == 0 {
            core::ptr::write_bytes((*out).cpu as *mut u8, 0xa5, size);
        }
        rc
    }
}

static DIRTY: OsalOps = OsalOps { gpu_alloc: Some(dirty_alloc), ..OSAL };

/// `body` with the back end up, on the board's default storage and on owned
/// storage.
fn on_both_storages(body: fn()) {
    for owned in [false, true] {
        let after_init = Box::new(move || {
            // SAFETY: the run holds the harness's lock; the table is a static.
            unsafe { osal_set_ops(&DIRTY) };
            yakogl::vivante::owned::set_enabled(owned);
        });
        run_with(
            Gpu::Done,
            || {
                body();
                Box::new(|| {})
            },
            Hooks { after_init: Some(after_init), ..Hooks::default() },
        );
    }
}

fn record(name: GLuint) -> &'static GlTexture {
    &context::current().expect("a context").objs().textures[name as usize]
}

/// The whole allocation of texture `name`.
fn storage(name: GLuint) -> &'static mut [u8] {
    let t = record(name);
    // SAFETY: the texture's live CPU mapping; the stand-in GPU never writes it.
    unsafe { core::slice::from_raw_parts_mut(t.mem.cpu as *mut u8, t.mem.size) }
}

fn level_1_on(name: GLuint) -> &'static [u8] {
    &storage(name)[record(name).level_off[1] as usize..]
}

/// Draw into level `level` of `name`, sampling another texture.
fn render_into(name: GLuint, level: GLint) {
    let prog = program(QUAD_VS, TEX_FS, &[("t", 0)]);
    let quad = quad_vbo();
    let src = texture(4, 4, GL_LINEAR, Some(&[0xff; 64]));
    let mut fb: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, level);
    }
    bind(GL_TEXTURE0, src);
    draw(prog, quad, GL_TRIANGLES, 3);
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    no_error("the render into the texture");
}

fn empty(w: u32, h: u32) -> GLuint {
    texture(w, h, GL_LINEAR_MIPMAP_LINEAR, None)
}

fn uploaded(w: u32, h: u32) -> GLuint {
    texture(w, h, GL_LINEAR_MIPMAP_LINEAR, Some(&MARK.repeat((w * h) as usize)))
}

/// terrain's setup: a new NPOT target, its chain asked for, then rendered
/// into. No pass over its texels, and the chain reads the cleared value.
#[test]
fn an_empty_texture_with_a_chain_is_not_converted() {
    on_both_storages(|| {
        let t = empty(800, 600);
        generate_mipmap(t);
        no_error("glGenerateMipmap");
        assert!(record(t).chain_levels > 1, "the chain was grown");
        assert!(!record(t).cpu_wrote, "nothing wrote the texels");
        assert!(storage(t).iter().all(|&b| b == 0), "level 0 and the chain read the cleared value");

        storage(t)[..4].copy_from_slice(&MARK);
        render_into(t, 0);
        assert!(record(t).pe_order, "rendered into: in the pixel engine's order");
        assert_eq!(storage(t)[..4], MARK, "no conversion pass");

        /* the draw that samples the chain */
        let prog = program(QUAD_VS, TEX_FS, &[("t", 0)]);
        bind(GL_TEXTURE0, t);
        draw(prog, quad_vbo(), GL_TRIANGLES, 3);
        no_error("sampling the chain");
        assert!(level_1_on(t).iter().all(|&b| b == 0), "the chain still reads the cleared value");
    });
}

#[test]
fn an_uploaded_texture_with_a_chain_is_still_converted() {
    on_both_storages(|| {
        let t = uploaded(800, 600);
        generate_mipmap(t);
        no_error("glGenerateMipmap");
        assert!(record(t).cpu_wrote);
        assert_eq!(storage(t)[..4], MARK, "level 0 was kept by the growth");
        render_into(t, 0);
        assert!(record(t).pe_order);
        assert_eq!(storage(t)[..4], SWAPPED, "converted to the pixel engine's order");
    });
}

/// A chain with a level attached to a framebuffer is the CPU's to filter
/// (the back end is not offered it): skipped for unwritten texels, made for
/// uploaded ones.
#[test]
fn the_cpu_filter_runs_for_written_texels_only() {
    on_both_storages(|| {
        for written in [false, true] {
            let t = if written { uploaded(100, 60) } else { empty(100, 60) };
            generate_mipmap(t);
            let mut fb: GLuint = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 1);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
            }
            no_error("level 1 attached");
            /* not through the library: a filter would carry it to level 1 */
            storage(t)[..4].copy_from_slice(&[0xff; 4]);
            let calls = gl_mip_cpu_counters().2;
            generate_mipmap(t);
            no_error("glGenerateMipmap");
            assert_eq!(record(t).cpu_wrote, written);
            /* owned storage has its own filter, which counts no call */
            if !written {
                assert_eq!(gl_mip_cpu_counters().2, calls, "nothing filtered");
                assert!(level_1_on(t).iter().all(|&b| b == 0), "level 1 reads the cleared value");
            } else {
                assert!(level_1_on(t).iter().any(|&b| b != 0), "level 1 was filtered");
            }
        }
    });
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn an_empty_3d_texture_stays_unwritten() {
    on_both_storages(|| {
        let mut t: GLuint = 0;
        // SAFETY: plain GL calls; no pixels only allocates.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_3D, t);
            glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA as GLint, 8, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        }
        no_error("glTexImage3D");
        storage(t)[..4].copy_from_slice(&[0xff; 4]);
        // SAFETY: a plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_3D) };
        no_error("glGenerateMipmap");
        assert!(!record(t).cpu_wrote);
        assert!(storage(t)[4..].iter().all(|&b| b == 0), "no level was filtered from level 0");
    });
}

/// Texels a job wrote are defined: the chain is made as it always was.
#[test]
fn a_rendered_or_cleared_texture_is_not_taken_for_unwritten() {
    on_both_storages(|| {
        let rendered = empty(64, 64);
        render_into(rendered, 0);
        generate_mipmap(rendered);
        assert!(record(rendered).cpu_wrote && record(rendered).pe_order);

        let cleared = empty(64, 64);
        let mut fb: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, cleared, 0);
            glClearColor(1.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        generate_mipmap(cleared);
        no_error("glGenerateMipmap");
        assert!(record(cleared).cpu_wrote, "a clear is a write");
    });
}
