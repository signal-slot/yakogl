// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A non-indexed triangle list that repeats vertices is drawn with reused
//! indices (src/pvr/vertex_reuse.rs; the feature `pvr-vertex-reuse`, Kconfig
//! `YAKOGL_DRV_GPU_PVR_VERTEX_REUSE`, off by default; fix 2 of
//! docs/notes/pvr-terrain-heavy-kick.md).
//!
//! The index lists themselves ([`yakogl::pvr::vertex_reuse::build`]):
//!
//! - glmark2 terrain's grid (256x256 cells, six vertices a cell, walked by
//!   column), a list without repeats, and lists that cross a 16-bit piece:
//!   reading the vertices through the list gives the same bytes in the same
//!   order as `0..N-1`;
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
//! - the buffer is written (glBufferSubData, glBufferData, a write mapping),
//!   deleted and made again: the next draw is drawn in order, and a later
//!   list is the new bytes';
//! - a buffer written every frame never gets a list, and a buffer with no
//!   repeats is tried once;
//! - left alone: small draws, a count that is not whole triangles, other
//!   modes, a vertex shader that reads gl_VertexID, active transform
//!   feedback, an instanced draw, an array with a divisor, client-memory
//!   arrays;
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
        let distinct = vr::build(streams, &mut out, &mut table).expect("the streams hold the vertices");
        (out, distinct)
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
        assert_eq!(vr::build(&[Stream { bytes: as_bytes(&v), stride: 16, width: 16 }], &mut out, &mut table), None);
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
        assert_eq!(until_reused(&v), 2);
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
}
