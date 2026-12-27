// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame made to fail on the GPU, for the image that proves the recovery
//! (tools/probes/orangepi_zero2w/opi_gl_fault): one pointer of the frame's own
//! descriptors is changed between the back end's submit and the GPU, so the
//! failure is the one the pointer names and nothing else of the frame is
//! touched. Every descriptor changed is the frame's alone, written anew by the
//! next one. In no other image (the feature `h618-inject`).
//!
//! The layouts are arch 7's (third_party/mesa-26.2.1/src/panfrost/genxml/
//! v7.xml). This file names nothing of its crate: tools/mali/panfrost's
//! tests/opi_gl_fault.rs includes it and holds each change to a walk of a real
//! frame's descriptors.

/// What the next kick is made to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Inject {
    /// The fragment job's framebuffer descriptor lies where nothing is mapped.
    Fragment = 1,
    /// The first tiler job's tiler context does.
    Tiler = 2,
    /// The first vertex job's attribute buffers do.
    Vertex = 3,
    /// The tiler heap ends after its first page.
    Heap = 4,
}

impl Inject {
    pub fn from_u32(v: u32) -> Option<Inject> {
        [Inject::Fragment, Inject::Tiler, Inject::Vertex, Inject::Heap].into_iter().find(|k| *k as u32 == v)
    }
}

/// The bytes left of the tiler heap by [`Inject::Heap`].
pub const SMALL_HEAP: u64 = 4096;

const TYPE_VERTEX: u32 = 5;
const TYPE_TILER: u32 = 7;
const TYPE_INDEXED_VERTEX: u32 = 10;
/// Longer than any chain of the scenes this is used on.
const MAX_JOBS: u32 = 4096;

/// The 32-bit words of the frame's descriptors by their GPU address; `None`:
/// not the frame's memory.
pub trait Words {
    fn get(&mut self, va: u64) -> Option<u32>;
    fn set(&mut self, va: u64, v: u32);
}

fn get64(w: &mut impl Words, va: u64) -> Option<u64> {
    Some(u64::from(w.get(va)?) | u64::from(w.get(va + 4)?) << 32)
}

fn set64(w: &mut impl Words, va: u64, v: u64) {
    w.set(va, v as u32);
    w.set(va + 4, (v >> 32) as u32);
}

/// The first job of one of `types` in the chain at `head`, and its type.
fn job(w: &mut impl Words, head: u64, types: [u32; 2]) -> Option<(u64, u32)> {
    let mut at = head;
    for _ in 0..MAX_JOBS {
        if at == 0 {
            break;
        }
        let t = w.get(at + 16)? >> 1 & 0x7f;
        if types.contains(&t) {
            return Some((at, t));
        }
        at = get64(w, at + 24)?;
    }
    None
}

/// The frame of the two chains changed as `kind` says, `unmapped` being an
/// address the GPU has nothing at, 64-byte aligned. Doing it twice is doing it
/// once. The address of the pointer (or the heap descriptor) changed; `None`,
/// and nothing changed: the frame has no such job.
pub fn apply(kind: Inject, vertex_tiler: u64, fragment: u64, unmapped: u64, w: &mut impl Words) -> Option<u64> {
    let tiler_context = |w: &mut _| Some(job(w, vertex_tiler, [TYPE_TILER, TYPE_INDEXED_VERTEX])?.0 + 72);
    let at = match kind {
        // Fragment Job Payload (32), Framebuffer (word 2)
        Inject::Fragment => Some(fragment).filter(|f| *f != 0)? + 40,
        // Tiler Pointer
        Inject::Tiler => tiler_context(w)?,
        Inject::Vertex => {
            let (at, t) = job(w, vertex_tiler, [TYPE_VERTEX, TYPE_INDEXED_VERTEX])?;
            // Draw (64), or Vertex Draw (256); Attribute buffers (word 16)
            at + if t == TYPE_VERTEX { 64 } else { 256 } + 64
        }
        Inject::Heap => {
            // Tiler Context, Heap (word 6); Tiler Heap: Size (word 1), Base
            // (word 2), Bottom (word 4), Top (word 6)
            let context = tiler_context(w)?;
            let context = get64(w, context)?;
            let heap = get64(w, context + 24)?;
            let base = get64(w, heap + 8)?;
            w.set(heap + 4, SMALL_HEAP as u32);
            set64(w, heap + 24, base + SMALL_HEAP);
            return Some(heap);
        }
    };
    // the low bits are flags of the framebuffer's (Framebuffer pointer)
    let was = get64(w, at)?;
    set64(w, at, unmapped | was & 0x3f);
    Some(at)
}
