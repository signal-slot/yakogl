// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `libyakogl.a`: the YakoGL C ABI as a static library.
//!
//! The library crate `yakogl` carries every `#[no_mangle]` entry point; this
//! crate only links it into a staticlib and owns the one thing a staticlib
//! needs that a library must not have: the panic handler. Keeping the handler
//! here lets a Rust application depend on `yakogl` directly and provide its
//! own (a Rust image has exactly one).
//!
//! The Rust runtime symbols the staticlib defines (the panic entry point,
//! compiler_builtins' `memcpy`, `sin`, ...) are made local afterwards by
//! `capi/assemble.cmake`, so the archive links next to other Rust staticlibs
//! and leaves the platform's libc/libm in charge.
#![no_std]

// Linked for its `#[no_mangle]` exports.
use yakogl as _;
// The gl_test runner's (gl_test_set_list, gl_test_runner, ...), for an
// archive a gl_test image links.
#[cfg(feature = "gl-test-runner")]
use yakogl_gltest_runner as _;

const _: () = assert!(!yakogl::HOST_TEST, "libyakogl.a must not be built with the yakogl host-test feature");

/// The global allocator, for the parts of the library that allocate: the
/// Bifrost compile (feature `mali-bifrost`) and the PowerVR back end's lazy
/// mipmap chain (feature `pvr-lazy-chain`). It is the platform's C heap, and
/// it is here for the panic handler's reason: a Rust image has exactly one.
/// An allocation that fails is a panic (`alloc::alloc::handle_alloc_error`).
#[cfg(any(feature = "mali-bifrost", feature = "pvr-lazy-chain"))]
mod heap {
    use core::alloc::{GlobalAlloc, Layout};
    use core::ffi::c_void;

    extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn aligned_alloc(align: usize, size: usize) -> *mut c_void;
        fn realloc(p: *mut c_void, size: usize) -> *mut c_void;
        fn free(p: *mut c_void);
    }

    /// What malloc aligns to on the 64-bit targets.
    const MALLOC_ALIGN: usize = 16;

    struct CHeap;

    // SAFETY: the C allocator's contract is this one, with the alignment
    // above; a larger one goes to aligned_alloc, whose size C11 wants a
    // multiple of it.
    unsafe impl GlobalAlloc for CHeap {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            // SAFETY: the caller gives a size that is not 0.
            unsafe {
                if l.align() <= MALLOC_ALIGN {
                    malloc(l.size()).cast()
                } else {
                    aligned_alloc(l.align(), l.pad_to_align().size()).cast()
                }
            }
        }
        unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
            // SAFETY: `p` came from `alloc` or `realloc`.
            unsafe { free(p.cast()) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
            if l.align() <= MALLOC_ALIGN {
                // SAFETY: as above; realloc keeps malloc's alignment.
                return unsafe { realloc(p.cast(), size).cast() };
            }
            // SAFETY: the caller's layout with a size that is not 0; the two
            // blocks are apart.
            unsafe {
                let n = self.alloc(Layout::from_size_align_unchecked(size, l.align()));
                if !n.is_null() {
                    n.copy_from_nonoverlapping(p, l.size().min(size));
                    self.dealloc(p, l);
                }
                n
            }
        }
    }

    #[global_allocator]
    static HEAP: CHeap = CHeap;
}

/// Every panic is fatal (panic = "abort"): log it through the OSAL's log hook
/// and call the platform's `abort()`.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    yakogl::glog!("yakogl: panic: {}", info);
    extern "C" {
        fn abort() -> !;
    }
    // SAFETY: abort() has no preconditions.
    unsafe { abort() }
}
