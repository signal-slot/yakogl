// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! small helpers.

use super::*;

#[test]
fn live_buffer_and_texture_reject_zero_unused_and_out_of_range_handles() {
    let gl = Gl::new(8, 8);
    let b = buffer_with(GL_ARRAY_BUFFER, &[0u8; 4]);
    let t = texture_rgba(1, 1);
    let c = gl.ctx();
    use crate::gl::buffer_table::MAX_BUFFER_NAMES;
    use crate::gl::context::MAX_BUFFERS;
    let g = c.group;
    assert!(buffer_table::live(g, b).is_some());
    assert!(buffer_table::live(g, 0).is_none());
    assert!(buffer_table::live(g, b + 1).is_none(), "never generated");
    assert!(buffer_table::live(g, MAX_BUFFERS as GLuint).is_none(), "no record past the table yet");
    assert!(buffer_table::live(g, MAX_BUFFER_NAMES as GLuint).is_none());
    assert!(buffer_table::live(g, u32::MAX).is_none());
    assert!(live_texture(&mut c.objs().textures, t as usize).is_some());
    assert!(live_texture(&mut c.objs().textures, 0).is_none());
    assert!(live_texture(&mut c.objs().textures, t as usize + 1).is_none());
    assert!(live_texture(&mut c.objs().textures, MAX_TEXTURES).is_none(), "a default object never bound");
    assert!(live_texture(&mut c.objs().textures, TEXTURE_SLOTS).is_none());
}

#[test]
fn scratch_reserve_reuses_a_large_enough_block_and_replaces_a_small_one() {
    let gl = Gl::new(8, 8);
    let mut m = OsalGpuMem::ZERO;
    assert_eq!(scratch_reserve(&mut m, 100), 0);
    let first = m.gpu;
    assert_eq!(m.size, 100);
    gl.mem_events();
    assert_eq!(scratch_reserve(&mut m, 100), 0);
    assert_eq!(scratch_reserve(&mut m, 1), 0);
    assert!(gl.mem_events().is_empty());
    assert_eq!(scratch_reserve(&mut m, 101), 0);
    let ev = gl.mem_events();
    assert_eq!(frees(&ev), [first]);
    assert_eq!(m.size, 101);
    gl.fail_alloc_in(1);
    assert_ne!(scratch_reserve(&mut m, 500), 0);
    assert!(m.impl_.is_null(), "a failed growth leaves no dangling descriptor");
    osal::gpu_free(&mut m);
}

#[test]
fn put_copies_at_the_offset() {
    let gl = Gl::new(8, 8);
    let mut m = OsalGpuMem::ZERO;
    assert_eq!(scratch_reserve(&mut m, 8), 0);
    assert_eq!(put(&mut m, 0, &[1, 2, 3, 4, 5, 6, 7, 8]), 0);
    assert_eq!(put(&mut m, 4, &[9, 10]), 0);
    assert_eq!(gl.gpu_bytes(m.gpu, 8), [1, 2, 3, 4, 9, 10, 7, 8]);
    osal::gpu_free(&mut m);
}

#[test]
fn put_goes_through_the_osal_when_the_block_has_no_cpu_mapping() {
    let gl = Gl::new(8, 8);
    let mut m = OsalGpuMem::ZERO;
    assert_eq!(scratch_reserve(&mut m, 8), 0);
    let mut unmapped = m;
    unmapped.cpu = core::ptr::null_mut();
    assert_eq!(put(&mut unmapped, 2, &[1, 2]), 0);
    assert_eq!(gl.gpu_bytes(m.gpu, 4), [FILL, FILL, 1, 2]);
    assert!(gl.cache_ops().is_empty(), "gpu_write needs no flush");
    /* a failing gpu_write: the error is passed on */
    gl.fail_gpu_write_in(1);
    assert_ne!(put(&mut unmapped, 0, &[3, 4]), 0);
    assert_eq!(gl.gpu_bytes(m.gpu, 2), [FILL, FILL]);
    osal::gpu_free(&mut m);
}
