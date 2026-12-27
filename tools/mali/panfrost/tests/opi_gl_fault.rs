// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The frames the Zephyr image `opi_gl_fault` has the GPU fail on
//! (tools/probes/orangepi_zero2w/opi_gl_fault/src/fault_scene.c, compiled by
//! build.rs) over the G31 mock: the programs that do not end compile, each
//! frame is one kick, and what the image changes in a kick (driver/rust's
//! board::orangepi_zero2w_osal::inject, the same file) is the pointer it names
//! and nothing else, by a walk of the descriptors.

use std::ffi::{c_char, CStr};

use yakogl::gl::egl::{GlesNativeWindow, GLES_NATIVE_FORMAT_RGBA8888};
use yakogl::osal::OsalGpuMem;
use yakogl_mali_panfrost::jm_walk::{walk_addresses, Memory};
use yakogl_mali_panfrost::mock_g31;

#[path = "../../../../driver/rust/src/board/orangepi_zero2w_osal/inject.rs"]
mod inject;
use inject::{apply, Inject, Words, SMALL_HEAP};

const BYTES: usize = 1280 * 720 * 4;
/// Nothing of the mock's is there, nor of the image's.
const UNMAPPED: u64 = 0x2000_0000_0000;

extern "C" {
    fn spin_scene_open(win: *const GlesNativeWindow, line: extern "C" fn(*const c_char), alive: extern "C" fn())
        -> i32;
    fn spin_scene_swap() -> i32;
    fn fault_scene_open(line: extern "C" fn(*const c_char), alive: extern "C" fn()) -> i32;
    fn fault_scene_draw(f: u32);
}
/// `enum fault_frame`.
const ORDINARY: u32 = 0;
const MANY: u32 = 1;
const FRAMES: u32 = 5;

extern "C" fn line(text: *const c_char) {
    // SAFETY: the scenes give a NUL-terminated line.
    println!("opi_gl_fault: {}", unsafe { CStr::from_ptr(text) }.to_string_lossy());
}
extern "C" fn alive() {}

/// The mock's buffers as [`Words`].
struct Bufs;

impl Words for Bufs {
    fn get(&mut self, va: u64) -> Option<u32> {
        mock_g31::with(|m| {
            m.bufs.iter().find_map(|(gpu, b, _)| {
                let at = usize::try_from(va.checked_sub(*gpu)?).ok()?;
                Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().unwrap()))
            })
        })
    }
    fn set(&mut self, va: u64, v: u32) {
        mock_g31::with(|m| {
            let (gpu, b, _) = m.bufs.iter_mut().find(|(g, b, _)| va >= *g && va < *g + b.len() as u64).unwrap();
            let at = (va - *gpu) as usize;
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        })
    }
}

/// The last kick's chains.
fn kick() -> (u64, u64) {
    mock_g31::with(|m| m.kicks.last().map(|k| (k.vertex_tiler, k.fragment)).unwrap())
}

/// What each address the last kick's descriptors name is, by path.
fn named(head: u64) -> Vec<(u64, String)> {
    let mem = mock_g31::with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        mem
    });
    walk_addresses(&[(head, &mem)]).1.into_iter().collect()
}

#[test]
fn every_change_is_the_pointer_it_names() {
    mock_g31::install_with_display();
    // SAFETY: the installed table's op, as include/gles_osal.h says; then the
    // program's calls in their order (spin_scene.h, fault_scene.h).
    unsafe {
        let mut w = OsalGpuMem::ZERO;
        assert_eq!((yakogl::osal::ops().unwrap().gpu_alloc.unwrap())(0, BYTES, 0, &mut w), 0);
        let win = GlesNativeWindow {
            phys: w.phys,
            width: 1280,
            height: 720,
            stride_bytes: 1280 * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        assert_eq!(spin_scene_open(&win, line, alive), 0);
        assert_eq!(fault_scene_open(line, alive), 0);
        for f in 0..FRAMES {
            let before = mock_g31::with(|m| m.kicks.len());
            fault_scene_draw(f);
            assert_eq!(spin_scene_swap(), 0);
            assert_eq!(mock_g31::with(|m| m.kicks.len()), before + 1, "frame {f} is one kick");
        }
        let new = |f| {
            fault_scene_draw(f);
            assert_eq!(spin_scene_swap(), 0);
            kick()
        };
        for (kind, path) in
            [(Inject::Fragment, "framebuffer"), (Inject::Tiler, "tiler/address"), (Inject::Vertex, "attribute_buffers")]
        {
            let (vt, frag) = new(ORDINARY);
            let head = if kind == Inject::Fragment { frag } else { vt };
            let was = named(head);
            let at = apply(kind, vt, frag, UNMAPPED, &mut Bufs).unwrap();
            let words = [Bufs.get(at).unwrap(), Bufs.get(at + 4).unwrap()];
            assert_eq!((words[0] & !0x3f, words[1]), (UNMAPPED as u32, (UNMAPPED >> 32) as u32));
            let now = named(head);
            let gone: Vec<_> = now.iter().filter(|n| n.0 & !0x3f == UNMAPPED).collect();
            println!("{kind:?}: {gone:?}, of {} addresses", was.len());
            assert!(gone.len() == 1 && gone[0].1.ends_with(path), "{kind:?}: {gone:?}");
            assert_eq!(apply(kind, vt, frag, UNMAPPED, &mut Bufs), Some(at), "twice is once");
        }
        assert_eq!(Inject::from_u32(4), Some(Inject::Heap));
        let (vt, frag) = new(MANY);
        let heap = apply(Inject::Heap, vt, frag, UNMAPPED, &mut Bufs).unwrap();
        let word = |n: u64| u64::from(Bufs.get(heap + 4 * n).unwrap());
        assert_eq!(
            (word(1), word(2), word(4), word(6)),
            (SMALL_HEAP, mock_g31::HEAP_GPU, word(2), word(2) + SMALL_HEAP)
        );
        // a frame that draws nothing has no such job, and is left alone
        assert_eq!(apply(Inject::Tiler, 0, frag, UNMAPPED, &mut Bufs), None);
    }
    assert_eq!((yakogl::backend::yakogl_gpu_work_lost(), yakogl::backend::yakogl_draws_refused()), (0, 0));
}
