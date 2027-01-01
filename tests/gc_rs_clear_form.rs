// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000/GC8000: `gc_debug_set_rs_clear_form` (src/vivante/backend.rs), which
//! describes the resolve engine's clears of owned targets as Mesa does, for an
//! A/B on a board. Over glmark2's refract in the scene harness, whose distance
//! pass clears a 1600x1200 TILED colour and SUPER_TILED depth texture:
//!
//! * never set, set to 0 and put back to 0, every kick's words are the same,
//!   and every fill is the linear one;
//! * bit 0 changes RS_CONFIG and RS_DEST_STRIDE of the owned targets' fills,
//!   bit 1 the byte mask of the owned depth's, and no other word; the
//!   window's fills stay as they are;
//! * a depth and stencil image keeps its byte mask under bit 1;
//! * an unknown bit is refused and changes nothing.
//!
//! And through `rs_interp`: a fill by the real layout leaves the bytes the
//! linear fill leaves. tests/gc_rs_clear.rs compares the words with Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_rs_clear_form
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test gc_rs_clear_form
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use core::ffi::c_void;
use gc_scenes::{no_error, refract, run_full, texture, Gpu, Hooks, OSAL};
use std::sync::{Mutex, MutexGuard};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::{glClear, glViewport};
use yakogl::osal::{osal_set_ops, OsalOps};
use yakogl::vivante::backend::gc_debug_set_rs_clear_form;
use yakogl::vivante::kick::GcKick;
use yakogl::vivante::regs::*;
use yakogl::vivante::rs_clear::{self, *};
use yakogl::vivante::rs_interp::{Memory, RsInterp};

/* ---- the streams of a scene ---------------------------------------------- */

/// The knob and the records are process-global.
static TEST: Mutex<()> = Mutex::new(());
static KICKS: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
/// The CPU ranges flushed: `frame_submit` flushes the stream, then the
/// arena, then submits.
static FLUSHED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn flush(cpu: *mut c_void, n: usize) {
    FLUSHED.lock().unwrap().push((cpu as usize, n));
}

unsafe extern "C" fn submit(kick: *const c_void, len: usize) -> i64 {
    // SAFETY: the back end passes a live GcKick.
    let k = unsafe { *(kick as *const GcKick) };
    let flushed = std::mem::take(&mut *FLUSHED.lock().unwrap());
    let &(cpu, n) = flushed.iter().rev().nth(1).expect("the stream's flush, then the arena's");
    assert_eq!(n, k.stream_bytes as usize, "the flush before the arena's is the stream's");
    // SAFETY: the stream's own mapping, `n` bytes written, 8-byte aligned.
    KICKS.lock().unwrap().push(unsafe { core::slice::from_raw_parts(cpu as *const u32, n / 4) }.to_vec());
    // SAFETY: passed on as it came.
    unsafe { OSAL.submit.unwrap()(kick, len) }
}

static RECORDING: OsalOps = OsalOps { cache_flush: Some(flush), submit: Some(submit), ..OSAL };

/// One test's turn, the knob at its default before and after it.
struct Turn<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

impl Turn<'_> {
    fn take() -> Self {
        Turn(TEST.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        gc_debug_set_rs_clear_form(0);
    }
}

fn run(scene: fn() -> Box<dyn FnMut()>) -> Vec<Vec<u32>> {
    KICKS.lock().unwrap().clear();
    let hooks = Hooks {
        after_init: Some(Box::new(|| {
            FLUSHED.lock().unwrap().clear();
            // SAFETY: the harness is single-threaded here; the table is a static.
            unsafe { osal_set_ops(&RECORDING) };
        })),
        ..Hooks::default()
    };
    run_full(Gpu::Lag, scene, hooks);
    let kicks = std::mem::take(&mut *KICKS.lock().unwrap());
    assert!(kicks.len() >= 6, "the scene's kicks were recorded");
    kicks
}

/// The register each word of a stream is written to (0: not a state value).
fn registers(words: &[u32]) -> Vec<u32> {
    let mut regs = vec![0; words.len()];
    let mut i = 0;
    while i < words.len() {
        i += match words[i] & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = (words[i] >> 16 & 0x3ff) as usize;
                for k in 0..count {
                    regs[i + 1 + k] = (words[i] & 0xffff) * 4 + 4 * k as u32;
                }
                1 + count
            }
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    regs
}

/// One RS fill: (RS_WINDOW_SIZE, RS_CONFIG, RS_DEST_STRIDE, byte mask).
type Fill = (u32, u32, u32, u32);

/// The distinct fills of `kicks`, sorted.
fn fills(kicks: &[Vec<u32>]) -> Vec<Fill> {
    let mut out = Vec::new();
    for k in kicks {
        let mut at = [0u32; 4];
        for (r, &v) in registers(k).into_iter().zip(k) {
            match r {
                GC_RS_WINDOW_SIZE => at[0] = v,
                GC_RS_CONFIG => at[1] = v,
                GC_RS_DEST_STRIDE => at[2] = v,
                GC_RS_CLEAR_CONTROL => at[3] = v,
                GC_RS_KICKER if at[3] & RS_CLEAR_MODE_ENABLED1 != 0 => {
                    out.push((at[0], at[1], at[2], at[3] & 0xffff));
                }
                _ => {}
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

const fn window(w: u32, h: u32) -> u32 {
    h << 16 | w
}

/// Refract's fills under `form`: the window's 800x600 colour and its depth,
/// then the distance target's 1600x1200 colour and its depth.
fn refract_fills(form: u32) -> Vec<Fill> {
    let (colour, depth) =
        if form & 1 != 0 { ((0x4606, 0x6400), (0x4606, 0x8800_6400)) } else { ((0x0606, 0x1900), (0x0606, 0x1900)) };
    let bits = if form & 2 != 0 { 0xffff } else { 0xeeee };
    let mut want = vec![
        (window(800, 600), 0x0606, 0x0c80, 0xffff),
        (window(832, 640), 0x0606, 0x0d00, 0xeeee),
        (window(1600, 1200), colour.0, colour.1, 0xffff),
        (window(1600, 1216), depth.0, depth.1, bits),
    ];
    want.sort_unstable();
    want
}

#[test]
fn form_0_changes_no_word() {
    let _t = Turn::take();
    let untouched = run(refract);
    assert_eq!(fills(&untouched), refract_fills(0), "today's words");
    assert_eq!(gc_debug_set_rs_clear_form(0), 0);
    assert!(untouched == run(refract), "0 is the default");
    assert_eq!(gc_debug_set_rs_clear_form(3), 0);
    assert!(untouched != run(refract));
    assert_eq!(gc_debug_set_rs_clear_form(0), 0);
    assert!(untouched == run(refract), "off again is off");
}

#[test]
fn each_bit_changes_its_own_words_of_the_owned_targets_fills() {
    let _t = Turn::take();
    let off = run(refract);
    for form in 1..=3 {
        assert_eq!(gc_debug_set_rs_clear_form(form), 0);
        let on = run(refract);
        assert_eq!(fills(&on), refract_fills(form), "form {form}");
        assert_eq!(on.len(), off.len());
        let mut changed = std::collections::BTreeSet::new();
        for (a, b) in on.iter().zip(&off) {
            assert_eq!(a.len(), b.len(), "form {form}: no word more or less");
            let regs = registers(b);
            changed.extend((0..a.len()).filter(|&i| a[i] != b[i]).map(|i| regs[i]));
        }
        let mut want = Vec::new();
        if form & 1 != 0 {
            want.extend([GC_RS_CONFIG, GC_RS_DEST_STRIDE]);
        }
        if form & 2 != 0 {
            want.push(GC_RS_CLEAR_CONTROL);
        }
        assert_eq!(changed.into_iter().collect::<Vec<_>>(), want, "form {form}");
    }
}

/// A 128x128 framebuffer object whose D24S8 renderbuffer is its depth and its
/// stencil: a clear of depth alone, then one of both.
fn packed_depth_stencil() -> Box<dyn FnMut()> {
    let colour = texture(128, 128, GL_LINEAR, None);
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 128, 128);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("the framebuffer");
    let mut frame = 0;
    Box::new(move || {
        frame += 1;
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glViewport(0, 0, 128, 128);
            glClear(if frame % 2 == 0 { GL_DEPTH_BUFFER_BIT } else { GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT });
        }
    })
}

#[test]
fn an_attached_stencil_keeps_the_byte_mask() {
    let _t = Turn::take();
    for (form, config, stride) in [(0, 0x0606, 0x200), (2, 0x0606, 0x200), (3, 0x4606, 0x8800_0800)] {
        assert_eq!(gc_debug_set_rs_clear_form(form), 0);
        let got: Vec<Fill> =
            fills(&run(packed_depth_stencil)).into_iter().filter(|f| f.0 == window(128, 128)).collect();
        let want = [0xeeee, 0xffff].map(|bits| (window(128, 128), config, stride, bits));
        assert_eq!(got, want, "form {form}");
    }
}

#[test]
fn an_unknown_bit_is_refused_and_changes_nothing() {
    let _t = Turn::take();
    assert_eq!(gc_debug_set_rs_clear_form(3), 0);
    for bits in [4, 7, 0x8000_0000, u32::MAX] {
        assert!(gc_debug_set_rs_clear_form(bits) < 0, "{bits:#x}");
    }
    assert_eq!(fills(&run(refract)), refract_fills(3));
}

/* ---- what the fills leave in memory --------------------------------------- */

const ADDR: u32 = 0x1000_0000;
/// Bytes kept on each side of the surface: a fill must not touch them.
const GUARD: usize = 4096;

/// A stale surface of `bytes` between its guards after the clear `c`.
fn after(c: &Clear, bytes: usize, depth: bool) -> Vec<u8> {
    let stale: Vec<u8> =
        (0..bytes + 2 * GUARD).map(|i| (i as u32).wrapping_mul(0x9e37_79b1).to_le_bytes()[3]).collect();
    let mut mem = Memory::new();
    mem.map(ADDR - GUARD as u32, stale.clone());
    let mut rs = RsInterp::new();
    if depth {
        rs.depth_surfaces.push(ADDR);
    }
    /* the fill reads no source, but the interpreter wants an address */
    rs.write(GC_RS_SOURCE_ADDR, ADDR, &mut mem);
    let writes: Vec<_> = rs_clear::state_writes(rs_clear(c).unwrap().as_slice()).collect();
    rs.run(&writes, &mut mem);
    assert_eq!(rs.jobs.len(), 1);
    let got = mem.region(ADDR - GUARD as u32);
    assert!(got[..GUARD] == stale[..GUARD] && got[GUARD + bytes..] == stale[GUARD + bytes..], "outside the surface");
    got[GUARD..GUARD + bytes].to_vec()
}

fn surface(w: u32, h: u32, layout: SurfaceLayout) -> Surface {
    Surface { addr: ADDR, padded_width: w, padded_height: h, bpp: 4, pitch: 0, layout }
}

#[test]
fn a_tiled_colour_fill_leaves_the_linear_fills_bytes() {
    for (w, h) in [(16, 4), (64, 64), (800, 600), (1600, 1200)] {
        let fill = |layout| {
            let colour = ColourClear { surface: surface(w, h, layout), pixel: 0x8040_20ff, write_mask: 0xf };
            let c = Clear { width: w, height: h, scissor: None, colour: Some(colour), depth_stencil: None };
            after(&c, (w * h * 4) as usize, false)
        };
        let linear = fill(SurfaceLayout::Linear);
        assert!(linear.chunks(4).all(|p| p == 0x8040_20ffu32.to_le_bytes()), "{w}x{h}: every pixel");
        assert!(linear == fill(SurfaceLayout::Tiled), "{w}x{h}");
    }
}

#[test]
fn a_super_tiled_depth_fill_leaves_the_linear_fills_bytes() {
    for (w, h) in [(64, 64), (128, 64), (1600, 1216)] {
        let fill = |layout, has_stencil, clear_stencil| {
            let ds = DepthStencilClear {
                surface: surface(w, h, layout),
                has_stencil,
                clear_depth: true,
                clear_stencil,
                depth: 0.3,
                stencil: 0x5a,
                depth_write: true,
                stencil_write_mask: 0xff,
            };
            let c = Clear { width: w, height: h, scissor: None, colour: None, depth_stencil: Some(ds) };
            after(&c, (w * h * 4) as usize, true)
        };
        /* depth alone by bytes, depth and stencil, depth alone by words */
        for (has_stencil, clear_stencil) in [(true, false), (true, true), (false, false)] {
            let linear = fill(SurfaceLayout::Linear, has_stencil, clear_stencil);
            assert!(
                linear == fill(SurfaceLayout::SuperTiled, has_stencil, clear_stencil),
                "{w}x{h}, stencil {has_stencil}, cleared {clear_stencil}"
            );
        }
        /* by words and by bytes: the depth is the same, the stencil byte is 0 */
        let (bytes, words) =
            (fill(SurfaceLayout::SuperTiled, true, false), fill(SurfaceLayout::SuperTiled, false, false));
        for (b, w) in bytes.chunks(4).zip(words.chunks(4)) {
            assert_eq!((&b[1..], 0), (&w[1..], w[0]));
        }
    }
}
