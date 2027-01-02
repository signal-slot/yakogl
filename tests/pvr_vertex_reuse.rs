// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A non-indexed triangle list that repeats vertices is drawn with reused
//! indices (src/pvr/vertex_reuse.rs; the feature `pvr-vertex-reuse`, Kconfig
//! `YAKOGL_DRV_GPU_PVR_VERTEX_REUSE`, on by default for the AM62P,
//! tests/pvr_reuse_gang_default.rs; fix 2 of
//! docs/notes/pvr-terrain-heavy-kick.md).
//!
//! The index lists themselves ([`yakogl::pvr::vertex_reuse::build`]):
//!
//! - glmark2 terrain's grid (256x256 cells, six vertices a cell, walked by
//!   column), a list without repeats, and lists that cross a 16-bit piece:
//!   reading the vertices through the list gives the same bytes in the same
//!   order as `0..N-1`;
//! - a list is made in steps ([`yakogl::pvr::vertex_reuse::step`]): on
//!   terrain's grid every step reads at most `STEP_BYTES` source bytes, each
//!   byte once, in loads of four or eight bytes, and matches at most
//!   `STEP_VERTICES` vertices; the steps together give the list one pass
//!   over the vertices gives;
//! - arrays off a 4-byte boundary and a copy that is too small are refused;
//! - a reuse window of 11 entries on terrain's grid runs the vertex shader
//!   for about a third of the vertices.
//!
//! The path, on the real EGL, GL core and PowerVR back end over the recording
//! platform of tests/common/pvr_egl_rig.rs. Every frame of every case is
//! checked the same way: each index list of the frame's kicks, read with the
//! buffer's bytes of that moment, names the vertices `0..N-1` would.
//!
//! - a draw seen again with no write between gets a list, and keeps it;
//! - a draw longer than one 16-bit list gets one piece by piece;
//! - a draw of terrain's size gets its list over many frames: no draw does
//!   more than one step, the frames before the list is whole are drawn in
//!   order, and the list names the vertices `0..N-1` would;
//! - the buffer is written, re-specified or deleted while its list is being
//!   made: what was made is thrown away, no frame is drawn with it, and the
//!   next list is the new bytes';
//! - one list is made at a time: a second draw's waits, and takes its turn
//!   when the first draw has stopped coming (away for more than twice its
//!   longest pause and `AWAY` draws);
//! - draws that come more than once a frame (A, A, B, B; A, B, B; A, A, A,
//!   B; B, A, A; A, B, A, B; three meshes twice each) do not take the turn
//!   from each other: every list is made, each source byte read once; and
//!   a draw whose pause grows after its list was started loses the turn at
//!   most once;
//! - a long list without repeats is given up before its end;
//! - the buffer is written (glBufferSubData, glBufferData, a write mapping),
//!   deleted and made again: the next draw is drawn in order, and a later
//!   list is the new bytes';
//! - a buffer written every frame never gets a list, and a buffer with no
//!   repeats is tried once;
//! - left alone: small draws, a count that is not whole triangles, other
//!   modes, a vertex shader that reads gl_VertexID, active transform
//!   feedback, an instanced draw, an array with a divisor, client-memory
//!   arrays, a buffer with no CPU view (alone, or one of a draw's arrays);
//! - a non-float buffer array (normalized GL_UNSIGNED_BYTE, GL_FIXED) is
//!   fetched in place as raw words on this back end: it does not stop the
//!   list, and vertices equal in the float array alone stay apart;
//! - one list more than the slots takes the slot unused longest, and a list
//!   there is no memory for is not asked for again until a write.
//!
//! The checks one by one, where the GL core never hands the back end such a
//! draw or refuses it first (`vertex_reuse::arrays_compared` and `readable`,
//! the module's own checks behind a `host-test` door): every check on the
//! draw's shape (mode, the two bounds, whole triangles, each piece on its
//! boundary and of its length, a second index list, instances, gl_VertexID)
//! and on each array (divisor, staged data, no buffer, every format but
//! float and raw words, the component count); and a buffer that is mapped
//! (an ES 3.0 draw from it is GL_INVALID_OPERATION before the back end;
//! a report-es2 build draws it), holds other storage, is too short, or is
//! gone.
//! - without the feature every list is the sequential one, at one address,
//!   and the kicks of a frame repeat word for word.
//!
//! HOST-ONLY: whether the hardware skips a repeat is not seen here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vertex_reuse
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-vertex-reuse --test pvr_vertex_reuse
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-vertex-reuse
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::c_void;

use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;

/// One 16-bit piece of a long triangle list (`draw_chunked`).
const PIECE: usize = 0xFFFF;

type Vtx = [f32; 4];

/// `n` vertices of which 35 are distinct; `seed` gives other bytes.
fn repeating(n: usize, seed: u32) -> Vec<Vtx> {
    (0..n).map(|i| [(i % 7) as f32, (i / 7 % 5) as f32, seed as f32, 1.0]).collect()
}

/// `n` vertices, all distinct.
#[cfg(feature = "pvr-vertex-reuse")]
fn distinct(n: usize) -> Vec<Vtx> {
    (0..n).map(|i| [i as f32, 0.0, 0.0, 1.0]).collect()
}

fn bytes(v: &[Vtx]) -> (*const c_void, GLsizeiptr) {
    (v.as_ptr() as *const c_void, size_of_val(v) as GLsizeiptr)
}

fn buffer(v: &[Vtx]) -> GLuint {
    let mut b = 0;
    // SAFETY: plain GL calls; `v` is live for the upload.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, bytes(v).1, bytes(v).0, GL_STATIC_DRAW);
    }
    use_vertices(b);
    b
}

/// What one frame drew: each index list of its kicks that is an
/// application draw (the back end's own quads are 4 and 6 vertices), with
/// its address.
struct Frame {
    lists: Vec<(u64, Vec<u16>)>,
    #[cfg_attr(feature = "pvr-vertex-reuse", allow(dead_code))] // the option-off case compares them
    kicks: Vec<Kick>,
}

impl Frame {
    fn in_order(&self) -> bool {
        self.lists.iter().all(|(_, l)| l.iter().enumerate().all(|(i, &x)| usize::from(x) == i))
    }

    /// The lists name, piece by piece, the vertices `0..N-1` would: the
    /// same bytes in the same order.
    fn draws(&self, v: &[Vtx]) {
        let mut base = 0;
        for (_, l) in &self.lists {
            for (i, &x) in l.iter().enumerate() {
                let (want, got) = (v[base + i], v[base + usize::from(x)]);
                assert_eq!(want.map(f32::to_bits), got.map(f32::to_bits), "vertex {} through index {x}", base + i);
                assert!(usize::from(x) <= i, "an index names an earlier vertex of its piece");
            }
            base += l.len();
        }
        assert_eq!(
            base,
            v.len(),
            "the lists cover the draw: {:?}",
            self.lists.iter().map(|l| l.1.len()).collect::<Vec<_>>()
        );
    }
}

/// Clear, run `f` (the draw) and finish; the frame's lists.
fn frame_with(f: impl FnOnce()) -> Frame {
    forget();
    clear();
    f();
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let kicks = kicks();
    let lists = kicks
        .iter()
        .flat_map(index_lists)
        .filter(|&(_, n)| n > QUAD)
        .map(|(gpu, n)| (gpu, read_u16s(gpu, n as usize)))
        .collect();
    Frame { lists, kicks }
}

/// A frame that draws the first `n` vertices as triangles; checked against `v`.
fn frame(v: &[Vtx]) -> Frame {
    let f = frame_with(|| draw(v.len() as u32, PAGE));
    f.draws(v);
    f
}

fn start() -> Rig {
    let r = rig(Setup::TODAY);
    page();
    r
}

/* ---- the option off --------------------------------------------------------------- */

#[cfg(not(feature = "pvr-vertex-reuse"))]
#[test]
fn without_the_option_every_list_is_the_sequential_one_and_the_kicks_repeat() {
    let _r = start();
    for n in [6000, PIECE + 6000] {
        let v = repeating(n, 0);
        buffer(&v);
        let f: Vec<Frame> = (0..4).map(|_| frame(&v)).collect();
        assert!(f.iter().all(Frame::in_order), "0..N-1 in every frame");
        assert_eq!(f[0].lists.len(), n.div_ceil(PIECE));
        for g in &f[1..] {
            /* the same list at the same address, and kicks of the same shape */
            assert_eq!(
                g.lists.iter().map(|l| l.0).collect::<Vec<_>>(),
                f[1].lists.iter().map(|l| l.0).collect::<Vec<_>>()
            );
            assert_eq!(
                g.kicks.iter().map(Kick::shape).collect::<Vec<_>>(),
                f[1].kicks.iter().map(Kick::shape).collect::<Vec<_>>()
            );
        }
        /* one block holds the list of every piece */
        assert!(
            f[1].lists.iter().all(|l| l.0 == f[1].lists[0].0),
            "{:x?}",
            f[1].lists.iter().map(|l| l.0).collect::<Vec<_>>()
        );
    }
}

/* ---- the option on ---------------------------------------------------------------- */

#[cfg(feature = "pvr-vertex-reuse")]
mod on {
    use super::*;
    use core::ffi::c_char;
    use yakogl::gl::draw::*;
    use yakogl::gl::es3::*;
    use yakogl::gl::program::*;
    use yakogl::gl::shader::*;
    use yakogl::gl::vertex::*;
    use yakogl::pvr::vertex_reuse::{self as vr, Stream};

    /* ---- the lists ---------------------------------------------------------------- */

    fn as_bytes<T>(v: &[T]) -> &[u8] {
        // SAFETY: plain floats, read as bytes.
        unsafe { core::slice::from_raw_parts(v.as_ptr() as *const u8, size_of_val(v)) }
    }

    fn list(streams: &[Stream], n: usize) -> (Vec<u16>, u32) {
        let mut out = vec![0xFFFFu16; n];
        let mut table = vec![0u16; vr::TABLE_SLOTS];
        let mut copy = vec![0u8; vr::copy_bytes(streams, n)];
        let distinct = vr::build(streams, &mut out, &mut table, &mut copy).expect("the streams hold the vertices");
        (out, distinct)
    }

    /// The list one pass over the vertices gives: for each vertex the first
    /// of its piece with the same bytes.
    fn first_seen(streams: &[Stream], n: usize) -> Vec<u16> {
        let mut l = Vec::with_capacity(n);
        let mut seen = std::collections::HashMap::new();
        for i in 0..n {
            let at = i % vr::PIECE as usize;
            if at == 0 {
                seen.clear();
            }
            let key: Vec<u8> =
                streams.iter().flat_map(|s| s.bytes[i * s.stride..i * s.stride + s.width].iter().copied()).collect();
            l.push(*seen.entry(key).or_insert(at as u16));
        }
        l
    }

    #[test]
    fn terrain_s_list_is_made_in_steps_that_each_read_a_bounded_number_of_bytes_once() {
        let (pos, uv) = grid(256);
        let n = pos.len();
        let streams = [
            Stream { bytes: as_bytes(&pos), stride: 12, width: 12 },
            Stream { bytes: as_bytes(&uv), stride: 8, width: 8 },
        ];
        let mut out = vec![0xFFFFu16; n];
        let mut table = vec![0u16; vr::TABLE_SLOTS];
        let mut copy = vec![0u8; vr::copy_bytes(&streams, n)];
        let (mut p, mut work) = (vr::Progress::default(), vr::Work::default());
        let mut steps = 0;
        loop {
            let (p0, w0) = (p, work);
            let whole = vr::step(&streams, &mut out, &mut table, &mut copy, &mut p, &mut work).expect("a step");
            steps += 1;
            /* the bound of one step, whatever the list's length */
            let vertices = p.done - p0.done;
            assert!(vertices <= vr::STEP_VERTICES, "step {steps}: {vertices} vertices");
            assert_eq!(work.bytes - w0.bytes, vertices as u64 * 20, "every byte of the step's vertices, once");
            assert!(work.bytes - w0.bytes <= vr::STEP_BYTES as u64, "step {steps}");
            assert!(work.loads - w0.loads <= vr::STEP_BYTES as u64 / 4, "step {steps}: loads of 4 or 8 bytes");
            assert!(work.stores - w0.stores <= vertices as u64, "step {steps}");
            assert_eq!(work.steps as usize, steps);
            /* what is done is final, what is not is untouched */
            assert!(out[p.done..].iter().all(|&x| x == 0xFFFF), "step {steps} wrote past its vertices");
            assert_eq!(whole, p.done == n);
            if whole {
                break;
            }
            assert!(vertices > 0, "a step that is not the last goes on");
        }
        assert_eq!(steps, n.div_ceil(vr::STEP_BYTES / 20), "as many steps as the bytes ask for");
        /* the whole source once; nearly all of it eight bytes a load */
        assert_eq!(work.bytes, n as u64 * 20);
        assert!(work.loads <= work.bytes / 8 + 4 * n.div_ceil(256) as u64, "{work:?}");
        assert!(work.stores <= n as u64 / 4 + 6 * n.div_ceil(256) as u64, "{work:?}");
        same_vertices(&streams, &out);
        assert_eq!(out, first_seen(&streams, n), "the list one pass gives");
        assert_eq!(out, list(&streams, n).0, "and `build`, which is the steps");
        /* a step after the end does nothing */
        let w = work;
        assert_eq!(vr::step(&streams, &mut out, &mut table, &mut copy, &mut p, &mut work), Some(true));
        assert_eq!(work, w);
    }

    #[test]
    fn interleaved_arrays_are_read_once_element_by_element() {
        /* 32 bytes a vertex: a vec3 at 0 and a vec2 at 20 */
        let n = 3 * 40_000;
        let v: Vec<[f32; 8]> =
            (0..n).map(|i| [(i % 9) as f32, 0.0, (i % 4) as f32, -1.0, -2.0, (i % 6) as f32, 1.0, -3.0]).collect();
        let b = as_bytes(&v);
        let streams = [Stream { bytes: b, stride: 32, width: 12 }, Stream { bytes: &b[20..], stride: 32, width: 8 }];
        let mut out = vec![0u16; n];
        let mut table = vec![0u16; vr::TABLE_SLOTS];
        let mut copy = vec![0u8; vr::copy_bytes(&streams, n)];
        let (mut p, mut work) = (vr::Progress::default(), vr::Work::default());
        while !vr::step(&streams, &mut out, &mut table, &mut copy, &mut p, &mut work).expect("a step") {}
        assert_eq!(work.bytes, n as u64 * 20, "the bytes of the two arrays, not the gaps");
        assert!(work.loads <= work.bytes / 4, "{work:?}");
        assert_eq!(p.distinct, 2 * 36, "lcm(9, 4, 6) distinct vertices a piece, two pieces");
        assert_eq!(out, first_seen(&streams, n));
    }

    #[test]
    fn arrays_off_a_word_boundary_and_a_short_copy_are_refused() {
        let v = repeating(100, 0);
        let b = as_bytes(&v);
        let mut out = vec![0u16; 99];
        let mut table = vec![0u16; vr::TABLE_SLOTS];
        let mut copy = vec![0u8; 99 * 16];
        let mut go = |streams: &[Stream], copy: &mut [u8], table: &mut [u16]| {
            let (mut p, mut work) = (vr::Progress::default(), vr::Work::default());
            let r = vr::step(streams, &mut out, table, copy, &mut p, &mut work);
            assert!(r.is_some() || work == vr::Work::default(), "a refused list reads nothing");
            r
        };
        let ok = Stream { bytes: b, stride: 16, width: 16 };
        assert_eq!(go(&[ok], &mut copy, &mut table), Some(true));
        for (what, s) in [
            ("an address", Stream { bytes: &b[2..], stride: 16, width: 8 }),
            ("a stride", Stream { bytes: b, stride: 14, width: 8 }),
            ("a width", Stream { bytes: b, stride: 16, width: 6 }),
            ("no width", Stream { bytes: b, stride: 16, width: 0 }),
        ] {
            assert_eq!(go(&[s], &mut copy, &mut table), None, "{what} off a 4-byte boundary");
        }
        assert_eq!(go(&[ok], &mut copy[..99 * 16 - 1], &mut table), None, "a copy one byte short");
        assert_eq!(go(&[ok], &mut copy, &mut table[..vr::TABLE_SLOTS / 2]), None, "a table too small");
    }

    /// Reading `n` vertices through `l` gives the bytes `0..N-1` gives.
    fn same_vertices(streams: &[Stream], l: &[u16]) {
        for (i, &x) in l.iter().enumerate() {
            let base = i - i % vr::PIECE as usize;
            let j = base + usize::from(x);
            assert!(j <= i, "vertex {i} names a later vertex, or one of another piece");
            for s in streams {
                assert_eq!(
                    s.bytes[i * s.stride..i * s.stride + s.width],
                    s.bytes[j * s.stride..j * s.stride + s.width],
                    "vertex {i}"
                );
            }
        }
    }

    /// glmark2 terrain's grid: `cells` x `cells` cells walked by column, two
    /// triangles a cell, a position (vec3) and a texture coordinate (vec2) in
    /// two arrays.
    fn grid(cells: usize) -> (Vec<[f32; 3]>, Vec<[f32; 2]>) {
        let (mut pos, mut uv) = (Vec::new(), Vec::new());
        for x in 0..cells {
            for y in 0..cells {
                for (dx, dy) in [(0, 0), (0, 1), (1, 0), (0, 1), (1, 1), (1, 0)] {
                    let (gx, gy) = ((x + dx) as f32, (y + dy) as f32);
                    pos.push([gx - cells as f32 / 2.0, 0.0, gy - cells as f32 / 2.0]);
                    uv.push([gx / cells as f32, 1.0 - gy / cells as f32]);
                }
            }
        }
        (pos, uv)
    }

    /// Vertex shader runs with a reuse window of `window` indices, first in
    /// first out, over pieces that each start with an empty window.
    fn runs(l: &[u16], window: usize) -> usize {
        let mut runs = 0;
        for piece in l.chunks(vr::PIECE as usize) {
            let mut seen = std::collections::VecDeque::new();
            for &x in piece {
                if !seen.contains(&x) {
                    runs += 1;
                    seen.push_back(x);
                    if seen.len() > window {
                        seen.pop_front();
                    }
                }
            }
        }
        runs
    }

    #[test]
    fn terrain_s_grid_reads_the_same_vertices_and_runs_about_a_third() {
        let (pos, uv) = grid(256);
        let n = pos.len();
        assert_eq!(n, 256 * 256 * 6);
        let streams = [
            Stream { bytes: as_bytes(&pos), stride: 12, width: 12 },
            Stream { bytes: as_bytes(&uv), stride: 8, width: 8 },
        ];
        let (l, distinct) = list(&streams, n);
        same_vertices(&streams, &l);
        assert!(vr::worth_keeping(n as u32, distinct));
        assert!((distinct as usize) < n / 4, "{distinct} distinct of {n}");
        /* in order, every vertex runs; with one index a distinct vertex
         * and the hardware's window of 11, about a third */
        let sequential: Vec<u16> = (0..n).map(|i| (i % vr::PIECE as usize) as u16).collect();
        assert_eq!(runs(&sequential, 11), n);
        let r = runs(&l, 11);
        assert!((30..=37).contains(&(r * 100 / n)), "{r} runs of {n}");
    }

    #[test]
    fn a_list_without_repeats_is_the_sequential_one_and_is_not_worth_keeping() {
        let v = distinct(9000);
        let streams = [Stream { bytes: as_bytes(&v), stride: 16, width: 16 }];
        let (l, k) = list(&streams, v.len());
        assert!(l.iter().enumerate().all(|(i, &x)| usize::from(x) == i));
        assert_eq!(k as usize, v.len());
        assert!(!vr::worth_keeping(v.len() as u32, k));
        same_vertices(&streams, &l);
    }

    #[test]
    fn lists_that_cross_a_16_bit_piece_match_inside_their_piece_only() {
        for n in [vr::PIECE as usize + 3, 2 * vr::PIECE as usize + 600, 3 * vr::PIECE as usize] {
            /* an interleaved array read at an offset, and a second array
             * that tells some of its repeats apart */
            let a = repeating(n, 3);
            let b: Vec<f32> = (0..n).map(|i| (i % 2) as f32).collect();
            let streams = [
                Stream { bytes: &as_bytes(&a)[4..], stride: 16, width: 8 },
                Stream { bytes: as_bytes(&b), stride: 4, width: 4 },
            ];
            let (l, k) = list(&streams, n);
            same_vertices(&streams, &l);
            /* the distinct vertices, counted piece by piece the slow way */
            let key = |i: usize| (a[i][1].to_bits(), a[i][2].to_bits(), b[i].to_bits());
            let want: usize = (0..n)
                .collect::<Vec<_>>()
                .chunks(vr::PIECE as usize)
                .map(|p| p.iter().map(|&i| key(i)).collect::<std::collections::HashSet<_>>().len())
                .sum();
            assert_eq!(k as usize, want, "{n}");
            /* the first vertex of each piece is its own */
            assert!(l.chunks(vr::PIECE as usize).all(|p| p[0] == 0));
        }
        /* a stream shorter than the vertices is refused */
        let v = repeating(100, 0);
        let mut out = vec![0u16; 101];
        let mut table = vec![0u16; vr::TABLE_SLOTS];
        let mut copy = vec![0u8; 101 * 16];
        let short = [Stream { bytes: as_bytes(&v), stride: 16, width: 16 }];
        assert_eq!(vr::build(&short, &mut out, &mut table, &mut copy), None);
    }

    /* ---- the cache ---------------------------------------------------------------- */

    /// Frames of `v` until one is drawn with a list (the second at the
    /// earliest); how many it took.
    fn until_reused(v: &[Vtx]) -> usize {
        for k in 1..=8 {
            if !frame(v).in_order() {
                return k;
            }
        }
        panic!("no list after 8 frames: {:?}", vr::counters());
    }

    /// The steps a list of `n` vertices of 16 bytes takes.
    fn steps_of(n: usize) -> usize {
        n.div_ceil(vr::STEP_VERTICES.min(vr::STEP_BYTES / 16))
    }

    /// One frame of `v`, which does at most one bounded step of a list.
    /// Returns the frame and whether it did a step.
    fn bounded_frame(v: &[Vtx]) -> (Frame, bool) {
        let w0 = vr::work();
        let f = frame(v);
        let w = vr::work();
        assert!(w.steps - w0.steps <= 1, "one step a draw");
        assert!(w.bytes - w0.bytes <= vr::STEP_BYTES as u64, "{} bytes in one draw", w.bytes - w0.bytes);
        assert!(w.loads - w0.loads <= vr::STEP_BYTES as u64 / 4, "{} loads in one draw", w.loads - w0.loads);
        assert!(w.stores - w0.stores <= vr::STEP_VERTICES as u64, "{} stores in one draw", w.stores - w0.stores);
        (f, w.steps != w0.steps)
    }

    /// Frames of `v`, each bounded and in order, while its list is being
    /// made; then the first frame drawn with the list. Returns how many
    /// frames did a step.
    fn made_over_frames(v: &[Vtx]) -> usize {
        let mut steps = 0;
        for _ in 0..steps_of(v.len()) + 8 {
            let (f, stepped) = bounded_frame(v);
            steps += usize::from(stepped);
            if !f.in_order() {
                return steps;
            }
        }
        panic!("no list: {:?} {:?}", vr::counters(), vr::work());
    }

    /// glmark2 terrain's vertex count (256 x 256 cells, six vertices a cell)
    /// and 600 more: terrain's own last piece is six vertices, which the
    /// rig's reading of a frame takes for a quad of the back end.
    const TERRAIN: usize = 256 * 256 * 6 + 600;

    #[test]
    fn a_terrain_sized_list_is_made_over_many_frames_one_bounded_step_a_draw() {
        let _r = start();
        let v = repeating(TERRAIN, 0);
        buffer(&v);
        assert!(frame(&v).in_order(), "the first draw");
        assert_eq!(vr::work(), vr::Work::default(), "which makes nothing");
        assert_eq!(made_over_frames(&v), steps_of(TERRAIN), "a step every frame until the list is whole");
        assert!(steps_of(TERRAIN) >= 24, "many frames");
        let c = vr::counters();
        assert_eq!((c.builds, c.rejected, c.dropped), (1, 0, 0));
        assert_eq!(c.pieces as usize, TERRAIN.div_ceil(PIECE), "only the frame with the whole list counts pieces");
        let w = vr::work();
        assert_eq!(w.bytes, TERRAIN as u64 * 16, "every source byte was read once");
        /* the finished list is kept, and costs nothing more */
        let f = frame(&v);
        assert!(f.lists.iter().all(|(_, l)| l.iter().all(|&x| x < 35)), "every piece has its own 35");
        assert_eq!(f.lists.len(), TERRAIN.div_ceil(PIECE));
        assert_eq!(vr::work(), w);
        assert_eq!(vr::counters().builds, 1);
    }

    #[test]
    fn a_source_written_respecified_or_freed_while_its_list_is_made_discards_it() {
        let _r = start();
        let mut v = repeating(TERRAIN, 0);
        let b = buffer(&v);
        /* `k` frames into a list: nothing is finished, nothing is drawn with it */
        let partly = |v: &[Vtx], k: usize| {
            let (builds, steps) = (vr::counters().builds, vr::work().steps);
            let mut first = 0;
            while vr::work().steps == steps {
                assert!(bounded_frame(v).0.in_order());
                first += 1;
                assert!(first <= 64, "the list is started: {:?}", vr::counters());
            }
            for _ in 1..k {
                assert!(bounded_frame(v).0.in_order(), "a list that is not whole is not drawn with");
            }
            assert_eq!(vr::work().steps as usize, steps as usize + k);
            assert_eq!(vr::counters().builds, builds, "not whole yet");
        };
        let dropped = || vr::counters().dropped;

        /* written: glBufferSubData of vertices the steps have already read */
        partly(&v, 5);
        v[300..600].copy_from_slice(&distinct(300));
        // SAFETY: plain GL calls; the slice is live for the upload.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 300 * 16, 300 * 16, v[300..].as_ptr() as *const c_void) };
        let steps = vr::work().steps;
        assert!(bounded_frame(&v).0.in_order(), "the draw after the write");
        assert_eq!((dropped(), vr::work().steps), (1, steps), "the part made is dropped, and no step follows it");
        /* the next list starts again from the first vertex, and is the new
         * bytes' (`frame` compares every vertex through it) */
        assert_eq!(made_over_frames(&v), steps_of(TERRAIN), "a whole list again, from its start");
        assert_eq!(vr::counters().builds, 1);

        /* written in vertices the steps have not reached yet, by a mapping */
        // SAFETY: plain GL calls; the vertex is live for the upload.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 16, v.as_ptr() as *const c_void) };
        assert!(frame(&v).in_order());
        assert_eq!(dropped(), 2, "the finished list");
        partly(&v, 3);
        let last = TERRAIN - 1;
        // SAFETY: plain GL calls; the mapping holds the last vertex.
        unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, (last * 16) as GLintptr, 16, GL_MAP_WRITE_BIT) as *mut Vtx;
            assert!(!p.is_null(), "{:?}", logs());
            v[last] = [9.0, 9.0, 9.0, 9.0];
            p.write_unaligned(v[last]);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), 1);
        }
        assert!(bounded_frame(&v).0.in_order());
        assert_eq!(dropped(), 3);

        /* re-specified: glBufferData with other bytes */
        partly(&v, 4);
        let v = repeating(TERRAIN, 7);
        // SAFETY: as above.
        unsafe { glBufferData(GL_ARRAY_BUFFER, bytes(&v).1, bytes(&v).0, GL_STATIC_DRAW) };
        assert!(bounded_frame(&v).0.in_order());
        assert_eq!(dropped(), 4);

        /* freed, and another buffer made in its place */
        partly(&v, 2);
        // SAFETY: plain GL calls.
        unsafe { glDeleteBuffers(1, &b) };
        let v = repeating(TERRAIN, 11);
        buffer(&v);
        let steps = vr::work().steps;
        assert!(bounded_frame(&v).0.in_order(), "the new buffer's first draw");
        assert_eq!(vr::work().steps, steps, "nothing goes on from the freed buffer's part");
        made_over_frames(&v);
        assert!(!frame(&v).in_order(), "the new buffer's list is kept");
        assert_eq!(gl_error(), GL_NO_ERROR);
    }

    #[test]
    fn one_list_is_made_at_a_time_and_a_waiting_draw_takes_its_turn() {
        let _r = start();
        let (va, vb) = (repeating(TERRAIN, 1), repeating(TERRAIN, 2));
        let (a, b) = (buffer(&va), buffer(&vb));
        /* a frame of both draws */
        let both = || {
            let w0 = vr::work();
            forget();
            clear();
            use_vertices(a);
            super::draw(TERRAIN as u32, PAGE);
            use_vertices(b);
            super::draw(TERRAIN as u32, PAGE);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            let w = vr::work();
            assert!(w.steps - w0.steps <= 1, "one step a frame of two draws that both want a list");
            assert!(w.bytes - w0.bytes <= vr::STEP_BYTES as u64);
        };
        for _ in 0..6 {
            both();
        }
        assert_eq!(vr::work().steps, 5, "the first draw's list, a step a frame from the second frame on");
        /* the first draw stops coming. Its longest pause was the second
         * draw's pieces and one more; the second draw waits twice that and
         * AWAY of its own pieces, then its list takes the turn, whole and
         * from its start */
        use_vertices(b);
        let steps = vr::work().steps;
        let pieces = TERRAIN.div_ceil(PIECE);
        let waited = (2 * (pieces + 1) + vr::AWAY as usize) / pieces;
        for k in 0..waited {
            assert!(bounded_frame(&vb).0.in_order());
            assert_eq!(vr::work().steps, steps, "frame {k}: the first draw is not yet taken for gone");
        }
        assert_eq!(made_over_frames(&vb), steps_of(TERRAIN));
        assert_eq!(vr::work().steps as usize, steps as usize + steps_of(TERRAIN));
        assert_eq!(vr::work().bytes, (5 * vr::STEP_VERTICES + TERRAIN) as u64 * 16, "from its first vertex");
        let c = vr::counters();
        assert_eq!((c.builds, c.rejected, c.dropped), (1, 0, 0), "a turn taken is not a drop");
        /* and the first draw, when it comes back, gets its own */
        use_vertices(a);
        made_over_frames(&va);
        assert_eq!(vr::counters().builds, 2);
        use_vertices(b);
        assert!(!frame(&vb).in_order(), "the second draw kept its list");
    }

    /// Frames that draw `pattern` (indices into `meshes`) until every mesh
    /// has its list, `limit` frames at most; no draw does more than one
    /// step. Returns the frames drawn. Then each mesh alone: its list is
    /// kept, and names the vertices `0..N-1` would.
    fn frames_of(meshes: &[(GLuint, Vec<Vtx>)], pattern: &[usize], limit: usize) -> usize {
        let mut frames = 0;
        while (vr::counters().builds as usize) < meshes.len() {
            assert!(frames < limit, "no list in {limit} frames of {pattern:?}: {:?} {:?}", vr::counters(), vr::work());
            forget();
            clear();
            for &m in pattern {
                let w0 = vr::work();
                use_vertices(meshes[m].0);
                super::draw(meshes[m].1.len() as u32, PAGE);
                let w = vr::work();
                assert!(w.steps - w0.steps <= 1, "one step a draw");
                assert!(w.bytes - w0.bytes <= vr::STEP_BYTES as u64);
            }
            assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            frames += 1;
        }
        for (b, v) in meshes {
            use_vertices(*b);
            assert!(!frame(v).in_order(), "each mesh is drawn with its list");
        }
        frames
    }

    /// The review's case (two meshes, each drawn twice in a row, every
    /// frame) and its relatives. While its draw keeps coming the list being
    /// made keeps its turn: every list is finished, in the frames its steps
    /// take, and each source byte is read once (nothing made is thrown
    /// away).
    #[test]
    fn draws_repeated_inside_a_frame_do_not_take_the_turn_from_each_other() {
        const N: usize = 2 * PIECE + 6000;
        let patterns: [(&[usize], usize, usize); 7] = [
            (&[0, 0, 1, 1], 2, TERRAIN),
            (&[0, 0, 1, 1], 2, N),
            (&[0, 1, 1], 2, N),
            (&[0, 0, 0, 1], 2, N),
            (&[1, 0, 0], 2, N),
            (&[0, 1, 0, 1], 2, N),
            (&[0, 0, 1, 1, 2, 2], 3, N),
        ];
        for (pattern, meshes, n) in patterns {
            let _r = start();
            let meshes: Vec<_> = (0..meshes)
                .map(|m| {
                    let v = repeating(n, m as u32 + 1);
                    (buffer(&v), v)
                })
                .collect();
            /* a step a draw at best, so a step a frame is the bound that
             * holds for every pattern; two frames more for the first sights */
            let frames = frames_of(&meshes, pattern, meshes.len() * steps_of(n) + 2);
            let (c, w) = (vr::counters(), vr::work());
            assert_eq!((c.rejected, c.dropped), (0, 0), "{pattern:?}");
            assert_eq!(
                w.steps as usize,
                meshes.len() * steps_of(n),
                "{pattern:?}: no step done twice, in {frames} frames"
            );
            assert_eq!(w.bytes, (meshes.len() * n * 16) as u64, "{pattern:?}: each source byte read once");
        }
    }

    /// The pause of a draw is known only from the draws seen: a mesh drawn
    /// twice in a row whose list is started at the second draw has a pause
    /// of one, and a frame of more than `2 + AWAY` other draws then looks
    /// like its end. It loses the turn once; its pause is the frame's from
    /// then on, and every list is made.
    #[test]
    fn a_draw_whose_pause_grows_loses_its_turn_at_most_once() {
        const N: usize = 3 * 16384; /* one piece, three steps */
        let _r = start();
        let meshes: Vec<_> = (0..3u32)
            .map(|m| {
                let v = repeating(N, m + 1);
                (buffer(&v), v)
            })
            .collect();
        let mut pattern = vec![0, 0, 1, 1];
        pattern.resize(4 + 2 * vr::AWAY as usize, 2);
        let frames = frames_of(&meshes, &pattern, 4 * steps_of(N));
        let (c, w) = (vr::counters(), vr::work());
        assert_eq!((c.builds, c.rejected, c.dropped), (3, 0, 0), "in {frames} frames");
        let whole = (3 * N * 16) as u64;
        assert!(w.bytes > whole, "the turn was lost once");
        assert!(
            w.bytes - whole < (N * 16) as u64,
            "less than one list is made twice: {} bytes over, {} steps",
            w.bytes - whole,
            w.steps
        );
    }

    #[test]
    fn a_long_list_without_repeats_is_given_up_before_its_end() {
        let _r = start();
        let v = distinct(TERRAIN);
        buffer(&v);
        for _ in 0..steps_of(TERRAIN) + 4 {
            assert!(bounded_frame(&v).0.in_order());
        }
        let c = vr::counters();
        assert_eq!((c.builds, c.rejected, c.pieces), (1, 1, 0));
        /* given up at the step that passes three quarters of the vertices */
        assert_eq!(vr::work().steps as usize, steps_of(TERRAIN * 3 / 4 + 1));
    }

    #[test]
    fn a_draw_seen_again_with_no_write_between_gets_a_list_and_keeps_it() {
        let _r = start();
        let v = repeating(6000, 0);
        buffer(&v);
        assert!(frame(&v).in_order(), "the first draw is drawn as before");
        let f = frame(&v);
        assert!(!f.in_order(), "the second has the list");
        assert!(f.lists[0].1.iter().all(|&x| x < 35), "35 distinct vertices");
        let g = frame(&v);
        assert_eq!((g.lists[0].0, &g.lists[0].1), (f.lists[0].0, &f.lists[0].1), "the same list again");
        let c = vr::counters();
        assert_eq!((c.builds, c.rejected, c.dropped, c.pieces), (1, 0, 0, 2));
    }

    #[test]
    fn a_draw_longer_than_one_16_bit_list_gets_its_list_piece_by_piece() {
        let _r = start();
        let v = repeating(2 * PIECE + 6000, 0);
        buffer(&v);
        assert!(frame(&v).in_order());
        assert_eq!(made_over_frames(&v), steps_of(v.len()));
        let f = frame(&v);
        assert_eq!(f.lists.iter().map(|l| l.1.len()).collect::<Vec<_>>(), [PIECE, PIECE, 6000]);
        assert!(f.lists.iter().all(|(_, l)| l.iter().all(|&x| x < 35)), "every piece has its own 35");
        assert_eq!(f.lists[1].0, f.lists[0].0 + 2 * PIECE as u64, "one block, a piece after the other");
        assert_eq!(vr::counters().builds, 1);
    }

    #[test]
    fn a_written_buffer_is_drawn_in_order_and_its_next_list_is_the_new_bytes() {
        let _r = start();
        let mut v = repeating(6000, 0);
        let b = buffer(&v);
        assert_eq!(until_reused(&v), 2);

        /* glBufferSubData of a part */
        v[300..600].copy_from_slice(&distinct(300));
        // SAFETY: plain GL calls; the slice is live for the upload.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 300 * 16, 300 * 16, v[300..].as_ptr() as *const c_void) };
        assert!(frame(&v).in_order(), "the draw after the write");
        assert_eq!(vr::counters().dropped, 1);
        /* after a drop two unwritten draws are asked for */
        assert_eq!(until_reused(&v), 2);

        /* glBufferData of the same size: the storage may be the same */
        let v = repeating(6000, 7);
        // SAFETY: as above.
        unsafe { glBufferData(GL_ARRAY_BUFFER, bytes(&v).1, bytes(&v).0, GL_STATIC_DRAW) };
        assert!(frame(&v).in_order());
        until_reused(&v);

        /* a write mapping */
        let mut v = v;
        // SAFETY: plain GL calls; the mapping holds vertex 0.
        unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, 0, 16, GL_MAP_WRITE_BIT) as *mut Vtx;
            assert!(!p.is_null(), "{:?}", logs());
            v[0] = [9.0, 9.0, 9.0, 9.0];
            p.write_unaligned(v[0]);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), 1);
        }
        assert!(frame(&v).in_order());
        until_reused(&v);

        /* deleted, and made again with other bytes */
        // SAFETY: plain GL calls.
        unsafe { glDeleteBuffers(1, &b) };
        let v = repeating(6000, 11);
        buffer(&v);
        assert!(frame(&v).in_order(), "a new buffer's first draw");
        until_reused(&v);
        assert_eq!(gl_error(), GL_NO_ERROR);
    }

    #[test]
    fn a_buffer_written_every_frame_never_gets_a_list() {
        let _r = start();
        let mut v = repeating(6000, 0);
        buffer(&v);
        for k in 0..12 {
            v[0][2] = k as f32;
            // SAFETY: plain GL calls; the vertex is live for the upload.
            unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 16, v.as_ptr() as *const c_void) };
            assert!(frame(&v).in_order(), "frame {k}");
        }
        assert_eq!(vr::counters(), vr::Counters::default(), "nothing was made");
    }

    #[test]
    fn a_buffer_with_no_repeats_is_tried_once() {
        let _r = start();
        let v = distinct(6000);
        buffer(&v);
        for _ in 0..5 {
            assert!(frame(&v).in_order());
        }
        let c = vr::counters();
        assert_eq!((c.builds, c.rejected, c.pieces), (1, 1, 0));
    }

    /* ---- draws left alone ----------------------------------------------------------- */

    #[test]
    fn small_draws_ragged_counts_and_other_modes_are_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        buffer(&v);
        for n in [300, vr::MIN_VERTICES as usize - 3, 5999] {
            for _ in 0..3 {
                assert!(frame(&v[..n]).in_order(), "{n} vertices");
            }
        }
        assert_eq!(vr::counters(), vr::Counters::default());
        assert_eq!(until_reused(&v), 2);
        for mode in [GL_TRIANGLE_STRIP, GL_LINES, GL_POINTS] {
            // SAFETY: a plain GL call.
            let f = frame_with(|| unsafe { glDrawArrays(mode, 0, 6000) });
            assert!(!f.lists.is_empty() && f.in_order(), "mode {mode:#x}");
        }
        assert!(!frame(&v).in_order(), "triangles still have the list");
    }

    fn shader(ty: GLenum, text: &str) -> GLuint {
        let c = std::ffi::CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text:?} did not compile: {:?}", logs());
            s
        }
    }

    const FS3: &str = "#version 300 es\nprecision mediump float;\nin vec2 uv;\nout vec4 c;\n\
        void main() { c = vec4(uv, 0.5, 1.0); }\n";

    /// An ES 3.00 program of attribute `p` (location 0) and, when the
    /// source has it, `q` (location 1); `capture`: `uv` is a transform
    /// feedback varying.
    fn program3(vs: &str, capture: bool) -> GLuint {
        let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, FS3));
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glBindAttribLocation(p, 1, c"q".as_ptr());
            if capture {
                let names = [c"uv".as_ptr()];
                glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
            }
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "the program links: {:?}", logs());
            p
        }
    }

    const VS3: &str = "#version 300 es\nin vec4 p;\nout vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";

    #[test]
    fn a_vertex_shader_that_reads_gl_vertexid_is_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        buffer(&v);
        let plain = program3(VS3, false);
        let id = program3(
            "#version 300 es\nin vec4 p;\nout vec2 uv;\n\
             void main() { uv = p.xy + float(gl_VertexID); gl_Position = p; }\n",
            false,
        );
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(plain) };
        assert_eq!(until_reused(&v), 2);
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(id) };
        for _ in 0..3 {
            assert!(frame(&v).in_order(), "gl_VertexID tells a repeat apart");
        }
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(plain) };
        assert!(!frame(&v).in_order());
    }

    #[test]
    fn active_transform_feedback_is_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        let vbo = buffer(&v);
        let prog = program3(VS3, true);
        let mut tf = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(prog);
            glGenBuffers(1, &mut tf);
            glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, tf);
            glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 6000 * 8, core::ptr::null(), GL_DYNAMIC_COPY);
        }
        use_vertices(vbo);
        assert_eq!(until_reused(&v), 2);
        for _ in 0..3 {
            let f = frame_with(|| {
                // SAFETY: plain GL calls.
                unsafe {
                    glBeginTransformFeedback(GL_TRIANGLES);
                    glDrawArrays(GL_TRIANGLES, 0, 6000);
                    glEndTransformFeedback();
                }
            });
            assert!(f.lists.iter().any(|l| l.1.len() == 6000), "the draw is there");
            assert!(f.in_order(), "while transform feedback is active");
        }
        assert!(!frame(&v).in_order(), "and with a list again after it");
    }

    #[test]
    fn instanced_draws_and_arrays_with_a_divisor_are_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        let vbo = buffer(&v);
        let prog = program3(
            "#version 300 es\nin vec4 p;\nin vec4 q;\nout vec2 uv;\n\
             void main() { uv = p.xy + q.xy; gl_Position = p; }\n",
            false,
        );
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(prog);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glEnableVertexAttribArray(1);
        }
        /* 32 bytes a vertex */
        assert_eq!(until_reused(&v), 1 + 6000usize.div_ceil(vr::STEP_BYTES / 32));
        for _ in 0..3 {
            // SAFETY: a plain GL call.
            let f = frame_with(|| unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 6000, 2) });
            assert!(!f.lists.is_empty() && f.in_order(), "two instances");
        }
        assert!(!frame(&v).in_order());
        // SAFETY: a plain GL call.
        unsafe { glVertexAttribDivisor(1, 1) };
        for _ in 0..3 {
            assert!(frame(&v).in_order(), "an array with a divisor");
        }
        // SAFETY: a plain GL call.
        unsafe { glVertexAttribDivisor(1, 0) };
        assert_eq!(until_reused(&v), 1, "the list was kept");
    }

    #[test]
    fn client_memory_arrays_are_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        // SAFETY: plain GL calls; `v` outlives the draws.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, v.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
        }
        for _ in 0..4 {
            assert!(frame(&v).in_order());
        }
        assert_eq!(vr::counters(), vr::Counters::default());
    }

    /// A second array for input `q` (location 1) of `comps` components of
    /// type `ty`, `stride` bytes an element, from a buffer of its own.
    fn second_array(ty: GLenum, normalized: bool, comps: GLint, stride: GLsizei, data: &[u8]) -> GLuint {
        let mut b = 0;
        // SAFETY: plain GL calls; `data` is live for the upload.
        unsafe {
            glGenBuffers(1, &mut b);
            glBindBuffer(GL_ARRAY_BUFFER, b);
            glBufferData(GL_ARRAY_BUFFER, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
            glVertexAttribPointer(1, comps, ty, normalized as GLboolean, stride, core::ptr::null());
            glEnableVertexAttribArray(1);
        }
        b
    }

    const VS3_PQ: &str = "#version 300 es\nin vec4 p;\nin vec4 q;\nout vec2 uv;\n\
        void main() { uv = p.xy + q.xy; gl_Position = p; }\n";

    /// The PowerVR's fetch reads a non-float buffer array in place as raw
    /// words that the vertex shader decodes (GLES_ATTRIBF_RAW), so such an
    /// array is one of the arrays a list is made from: two vertices are one
    /// only when its words are equal too.
    #[test]
    fn a_non_float_array_fetched_in_place_tells_vertices_apart_by_its_words() {
        const N: usize = 6000;
        /* one element of each array a vertex: a normalized GL_UNSIGNED_BYTE
         * vec4 and a GL_FIXED vec4 */
        let ubyte = |f: &dyn Fn(usize) -> u32| (0..N).flat_map(|i| f(i).to_le_bytes()).collect::<Vec<u8>>();
        let fixed = |f: &dyn Fn(usize) -> u32| {
            (0..N).flat_map(|i| [f(i) << 16, 0, 0, 1 << 16]).flat_map(u32::to_le_bytes).collect::<Vec<u8>>()
        };
        type Make = dyn Fn(&dyn Fn(usize) -> u32) -> Vec<u8>;
        let cases: [(&str, GLenum, bool, GLsizei, &Make); 2] =
            [("GL_UNSIGNED_BYTE", GL_UNSIGNED_BYTE, true, 4, &ubyte), ("GL_FIXED", GL_FIXED, false, 16, &fixed)];
        for (name, ty, normalized, stride, make) in cases {
            let _r = start();
            let v = repeating(N, 0);
            let vbo = buffer(&v);
            // SAFETY: a plain GL call.
            unsafe { glUseProgram(program3(VS3_PQ, false)) };
            /* `p` repeats every 35 vertices, `q` every 2: 70 distinct */
            let q = make(&|i| (i % 2) as u32);
            let qbo = second_array(ty, normalized, 4, stride, &q);
            use_vertices(vbo);
            assert!(frame(&v).in_order(), "{name}: the first draw");
            until_reused(&v);
            let f = frame(&v);
            assert!(!f.in_order(), "{name}: an array in place does not stop the list: {:?}", vr::counters());
            let l = &f.lists[0].1;
            let elem = |i: usize| &q[i * stride as usize..(i + 1) * stride as usize];
            for (i, &x) in l.iter().enumerate() {
                assert_eq!(elem(i), elem(usize::from(x)), "{name}: vertex {i} through index {x}");
            }
            assert_eq!((l[35], l[70]), (35, 0), "{name}: equal in `p` alone is not equal");

            /* every element of `q` its own: the list is dropped, and the
             * next one repeats nothing and is not kept */
            let q = make(&|i| i as u32);
            // SAFETY: plain GL calls; `q` is live for the upload.
            unsafe {
                glBindBuffer(GL_ARRAY_BUFFER, qbo);
                glBufferSubData(GL_ARRAY_BUFFER, 0, q.len() as GLsizeiptr, q.as_ptr() as *const c_void);
            }
            for _ in 0..5 {
                assert!(frame(&v).in_order(), "{name}: no two vertices are equal now");
            }
            let c = vr::counters();
            assert_eq!((c.builds, c.rejected, c.dropped), (2, 1, 1), "{name}");
        }
    }

    /* ---- the checks one by one ------------------------------------------------------- */

    use yakogl::backend::*;
    use yakogl::shaderc::ShcShader;

    /// A draw the module takes: 6000 vertices as triangles from two arrays
    /// in buffer objects, a float vec4 and two raw words at an offset.
    fn taken(total: u32) -> GlesDraw {
        let mut d = GlesDraw::ZERO;
        d.prim = GLES_PRIM_TRIANGLES;
        d.index_count = total;
        d.instance_count = 1;
        d.num_attribs = 2;
        let bytes = u64::from(total) * 16;
        d.attribs[0] = GlesAttrib {
            components: 4,
            format: GLES_ATTRIBF_FLOAT32,
            stride: 16,
            buffer_gpu: 0x10_0000,
            buffer_bytes: bytes,
            ..GlesAttrib::ZERO
        };
        d.attribs[1] = GlesAttrib {
            vi_reg: 4,
            components: 2,
            format: GLES_ATTRIBF_RAW,
            stride: 16,
            offset: 4,
            buffer_gpu: 0x90_0000,
            buffer_bytes: bytes,
            ..GlesAttrib::ZERO
        };
        d
    }

    fn compared(d: &GlesDraw, first: u32, count: u32) -> Option<Vec<(u32, u32)>> {
        vr::arrays_compared(d, &ShcShader::ZERO, first, count)
    }

    /// `taken(6000)` after `change` is left alone.
    fn left_alone(what: &str, change: impl FnOnce(&mut GlesDraw)) {
        let mut d = taken(6000);
        change(&mut d);
        assert_eq!(compared(&d, 0, d.index_count.min(vr::PIECE)), None, "{what}");
    }

    #[test]
    fn each_check_on_the_draw_leaves_it_alone() {
        /* a context is current, with no transform feedback, as at a draw */
        let _r = start();
        const P: u32 = vr::PIECE;
        assert_eq!(compared(&taken(6000), 0, 6000), Some(vec![(16, 16), (16, 8)]), "the draw the cases change");

        for prim in (0..16).filter(|&p| p != GLES_PRIM_TRIANGLES) {
            left_alone("not a triangle list", |d| d.prim = prim);
        }

        /* the bounds: whole triangles from MIN_VERTICES to MAX_VERTICES */
        let smallest = vr::MIN_VERTICES;
        let largest = vr::MAX_VERTICES - vr::MAX_VERTICES % 3;
        assert!(compared(&taken(smallest), 0, smallest).is_some());
        assert_eq!(compared(&taken(smallest - 3), 0, smallest - 3), None, "under MIN_VERTICES");
        assert!(compared(&taken(largest), 0, P).is_some());
        let last = largest - largest % P;
        assert!(compared(&taken(largest), last, largest - last).is_some(), "the last piece of the longest draw");
        assert_eq!(compared(&taken(largest + 3), 0, P), None, "over MAX_VERTICES");
        for ragged in [6001, 6002] {
            assert_eq!(compared(&taken(ragged), 0, ragged), None, "{ragged} vertices are not whole triangles");
        }

        /* the pieces of a long draw: each starts on a PIECE boundary and
         * runs to the next one or to the draw's end */
        let long = taken(2 * P + 6000);
        for (first, count) in [(0, P), (P, P), (2 * P, 6000)] {
            assert!(compared(&long, first, count).is_some(), "piece {first}+{count}");
        }
        for (first, count, what) in [
            (3, P, "starts off a boundary"),
            (P - 3, P, "starts off a boundary"),
            (P + 3, P, "starts off a boundary"),
            (2 * P + 3, 5997, "starts off a boundary"),
            (3 * P, 6000, "starts past the draw"),
            (2 * P + 6000, 0, "starts at the draw's end"),
            (0, 6000, "is not a whole piece"),
            (0, P - 3, "is not a whole piece"),
            (2 * P, P, "runs past the draw"),
            (2 * P, 5997, "stops before the draw's end"),
        ] {
            assert_eq!(compared(&long, first, count), None, "a piece {first}+{count} {what}");
        }
        assert_eq!(compared(&taken(6000), 0, 5997), None, "a part of a short draw");

        left_alone("a second index list", |d| d.index_count2 = 3);
        left_alone("two instances", |d| d.instance_count = 2);
        let mut id = ShcShader::ZERO;
        id.vs_vertex_id_reg1 = 1;
        assert_eq!(vr::arrays_compared(&taken(6000), &id, 0, 6000), None, "the vertex shader reads gl_VertexID");
        left_alone("more arrays than the draw can hold", |d| d.num_attribs = d.attribs.len() as u8 + 1);

        /* the arrays, each check on the first and on the last one */
        for k in 0..2 {
            left_alone("one element an instance", |d| d.attribs[k].per_instance = 1);
            left_alone("a divisor", |d| d.attribs[k].divisor = 1);
            let staged = [0f32; 4];
            left_alone("staged for the draw", |d| d.attribs[k].cpu = staged.as_ptr() as *const c_void);
            left_alone("staged bytes", |d| d.attribs[k].cpu_bytes = 16);
            left_alone("no buffer", |d| d.attribs[k].buffer_gpu = 0);
            left_alone("no data store", |d| d.attribs[k].buffer_bytes = 0);
            left_alone("no components", |d| d.attribs[k].components = 0);
            left_alone("five components", |d| d.attribs[k].components = 5);
            /* every format but float words and raw words: a source format
             * another back end's fetch converts, and the bits that are no
             * format at all */
            let others = (0..=u8::MAX).filter(|&f| f != GLES_ATTRIBF_FLOAT32 && f != GLES_ATTRIBF_RAW);
            for format in others {
                left_alone("a format the fetch does not move as words", |d| d.attribs[k].format = format);
            }
        }

        /* an array with one value for every vertex tells none apart: it is
         * not compared, and a draw of such arrays alone has nothing to go by */
        let mut d = taken(6000);
        d.attribs[0].stride = 0;
        assert_eq!(compared(&d, 0, 6000), Some(vec![(16, 8)]));
        d.attribs[1].stride = 0;
        assert_eq!(compared(&d, 0, 6000), None, "no array differs from vertex to vertex");
    }

    fn record(b: GLuint) -> &'static yakogl::gl::context::GlBuffer {
        // SAFETY: the rig's context is current on this thread.
        let group = unsafe { (*yakogl::gl::context::gl_ctx).group };
        yakogl::gl::buffer_table::live(group, b).expect("the buffer's record")
    }

    #[test]
    fn a_buffer_that_is_mapped_moved_too_short_or_gone_is_not_read() {
        let _r = start();
        let v = repeating(6000, 0);
        let b = buffer(&v);
        let (gpu, room) = (record(b).mem.gpu, record(b).mem.size as u32);
        assert!(vr::readable(b, gpu, 0, 16, 16, 6000), "the buffer as the draws use it");

        /* the elements lie inside the storage */
        let fit = room / 16;
        assert!(vr::readable(b, gpu, 0, 16, 16, fit));
        assert!(!vr::readable(b, gpu, 0, 16, 16, fit + 1), "one element more than the storage holds");
        assert!(!vr::readable(b, gpu, room - 16 * fit + 1, 16, 16, fit), "the last element ends past it");
        assert!(vr::readable(b, gpu, 4, 16, 12, fit), "a narrower last element fits");

        /* another storage, or no buffer at the slot */
        assert!(!vr::readable(b, gpu + 0x1000, 0, 16, 16, 6000), "the slot holds other storage");
        assert!(!vr::readable(b + 1, gpu, 0, 16, 16, 6000), "a slot that is no buffer");
        assert!(!vr::readable(0, gpu, 0, 16, 16, 6000));

        /* mapped, whatever the access and the range; the draw itself is an
         * error in ES 3.0 and is drawn by a report-es2 build */
        for access in [GL_MAP_READ_BIT, GL_MAP_WRITE_BIT] {
            // SAFETY: plain GL calls.
            unsafe {
                assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 16, 16, access).is_null(), "{:?}", logs());
            }
            assert!(!record(b).mapped.is_null());
            assert!(!vr::readable(b, gpu, 0, 16, 16, 6000), "mapped with access {access:#x}");
            // SAFETY: a plain GL call.
            assert_eq!(unsafe { glUnmapBuffer(GL_ARRAY_BUFFER) }, 1);
            assert!(vr::readable(b, gpu, 0, 16, 16, 6000), "and unmapped again");
        }

        // SAFETY: a plain GL call.
        unsafe { glDeleteBuffers(1, &b) };
        assert!(!vr::readable(b, gpu, 0, 16, 16, 6000), "deleted");
        assert_eq!(gl_error(), GL_NO_ERROR);
    }

    #[test]
    fn a_buffer_with_no_cpu_view_is_left_alone() {
        let _r = start();
        let v = repeating(6000, 0);
        /* the storage of this size is made without a view */
        blind_alloc(bytes(&v).1 as usize);
        let blind = buffer(&v);
        let m = record(blind).mem;
        assert!(m.cpu.is_null() && !m.impl_.is_null(), "the buffer has storage and no view of it");
        assert!(!vr::readable(blind, m.gpu, 0, 16, 16, 6000));
        for _ in 0..4 {
            assert!(frame(&v).in_order(), "its bytes cannot be compared");
        }
        /* written through the platform, and drawn again: still nothing */
        // SAFETY: plain GL calls; the vertex is live for the upload.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 16, v.as_ptr() as *const c_void) };
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
        for _ in 0..3 {
            assert!(frame(&v).in_order());
        }
        assert_eq!(vr::counters(), vr::Counters::default(), "nothing was made");

        /* a buffer of the same bytes with a view gets its list */
        let seen = buffer(&v);
        assert!(!record(seen).mem.cpu.is_null());
        assert_eq!(until_reused(&v), 2);
        /* and one array without a view among a draw's arrays stops it */
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(program3(VS3_PQ, false));
            glBindBuffer(GL_ARRAY_BUFFER, blind);
            glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glEnableVertexAttribArray(1);
        }
        use_vertices(seen);
        for _ in 0..4 {
            assert!(frame(&v).in_order(), "one of the two arrays has no view");
        }
        assert_eq!(vr::counters().builds, 1);
    }

    /* ---- the bounds of the cache ------------------------------------------------------ */

    #[test]
    fn one_list_more_than_the_slots_takes_the_slot_unused_longest() {
        let _r = start();
        let all: Vec<(Vec<Vtx>, GLuint)> = (0..vr::SLOTS as u32 + 1)
            .map(|k| {
                let v = repeating(6000, k);
                let b = buffer(&v);
                (v, b)
            })
            .collect();
        for (v, b) in &all {
            use_vertices(*b);
            assert_eq!(until_reused(v), 2);
        }
        /* the last ones still have theirs */
        for (v, b) in &all[1..] {
            use_vertices(*b);
            assert!(!frame(v).in_order());
        }
        /* the first one's slot was taken: it is seen as new, and gets a
         * list again */
        let (v, b) = &all[0];
        use_vertices(*b);
        assert_eq!(until_reused(v), 2);
        assert_eq!(vr::counters().builds as usize, vr::SLOTS + 2);
        assert_eq!(vr::counters().dropped, 0, "taking a slot is not a write");
    }

    #[test]
    fn a_list_there_is_no_memory_for_is_not_asked_for_again_until_a_write() {
        let _r = start();
        let v = repeating(6000, 0);
        buffer(&v);
        assert!(frame(&v).in_order());
        refuse_alloc(6000 * 2);
        for _ in 0..4 {
            assert!(frame(&v).in_order(), "no memory for the list");
        }
        assert_eq!(allocation_refusals_left(), 0, "the list's allocation was the one refused");
        assert_eq!(vr::counters().builds, 0);
        // SAFETY: plain GL calls; the vertex is live for the upload.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 16, v.as_ptr() as *const c_void) };
        assert!(frame(&v).in_order(), "the draw after the write");
        assert_eq!(until_reused(&v), 2, "and the list once there is memory");
    }
}
