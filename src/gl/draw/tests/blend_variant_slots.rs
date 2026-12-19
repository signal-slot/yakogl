// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! blend-variant slots: least recently used, and what a refusal means.

use super::*;

#[cfg(feature = "gpu-powervr")]
/// The blend keys the fake back end was asked for, in order.
static FAKE_CALLS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
#[cfg(feature = "gpu-powervr")]
/// Calls left that the fake answers with VARIANT_NO_ROOM.
static FAKE_NO_ROOM: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "gpu-powervr")]
/// A key the fake refuses for good (-ENOENT); 0 = none.
static FAKE_REFUSED: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "gpu-powervr")]
/// A blend variant that is the program's own fragment shader marked with
/// the key, or the refusal the statics above script.
unsafe extern "C" fn fake_blend_variant(
    fs: *const ShcShader,
    key: u32,
    out: *mut ShcShader,
    log: *mut core::ffi::c_char,
    log_sz: usize,
) -> i32 {
    FAKE_CALLS.lock().unwrap().push(key);
    // SAFETY: the caller's log, valid for log_sz bytes.
    let mut w = unsafe { util::CStrWriter::new(log, log_sz) };
    if FAKE_NO_ROOM.load(Ordering::Relaxed) != 0 {
        FAKE_NO_ROOM.fetch_sub(1, Ordering::Relaxed);
        let _ = w.write_str("fake: keep full");
        return VARIANT_NO_ROOM;
    }
    if key == FAKE_REFUSED.load(Ordering::Relaxed) {
        let _ = w.write_str("fake: refused for good");
        return -util::ENOENT;
    }
    // SAFETY: both point at shc_shaders the caller holds.
    unsafe {
        let mut v = fs.read();
        v.blend_key = key;
        out.write(v);
    }
    0
}

/// Put the fake in as the shader back end's blend variants for one test
/// (the back end in place compiles and links); put it back on drop.
#[cfg(feature = "gpu-powervr")]
struct FakeVariants(*const ShcBackend);
#[cfg(feature = "gpu-powervr")]
impl FakeVariants {
    fn install() -> Self {
        FAKE_CALLS.lock().unwrap().clear();
        FAKE_NO_ROOM.store(0, Ordering::Relaxed);
        FAKE_REFUSED.store(0, Ordering::Relaxed);
        // SAFETY: the tests are serialised; the back end in place is a static.
        unsafe {
            let prev = crate::shaderc::g_shaderc;
            let fake: &'static ShcBackend =
                Box::leak(Box::new(ShcBackend { blend_variant: Some(fake_blend_variant), ..*prev }));
            crate::shaderc::g_shaderc = fake;
            FakeVariants(prev)
        }
    }
    fn calls(&self) -> Vec<u32> {
        FAKE_CALLS.lock().unwrap().clone()
    }
}
#[cfg(feature = "gpu-powervr")]
impl Drop for FakeVariants {
    fn drop(&mut self) {
        // SAFETY: as in install.
        unsafe { crate::shaderc::g_shaderc = self.0 };
    }
}

#[cfg(feature = "gpu-powervr")]
/// Five blend states with five different keys.
const FIVE_BLENDS: [(GLenum, GLenum); 5] = [
    (GL_ONE, GL_ONE),
    (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA),
    (GL_ONE, GL_ONE_MINUS_SRC_ALPHA),
    (GL_ZERO, GL_SRC_COLOR),
    (GL_DST_COLOR, GL_ZERO),
];

#[cfg(feature = "gpu-powervr")]
/// Draw with blend state `i` of [`FIVE_BLENDS`]; the draw, or None when
/// it was refused.
fn draw_blended(gl: &Gl, i: usize) -> Option<RecordedDraw> {
    // SAFETY: plain GL calls; the arrays basic() set up are statics.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(FIVE_BLENDS[i].0, FIVE_BLENDS[i].1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.draws().pop()
}

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the offline table's blend variants */
fn a_fifth_blend_state_evicts_the_least_recently_used_variant() {
    let gl = Gl::new(16, 16);
    let fake = FakeVariants::install();
    basic(&gl);
    assert_eq!(PROG_MAX_FS_VARIANTS, 4, "the test fills the slots with four keys");
    for i in 0..4 {
        assert!(draw_blended(&gl, i).is_some());
    }
    let keys = fake.calls();
    assert_eq!(keys.len(), 4);
    assert!(keys.iter().all(|&k| k != 0) && keys.windows(2).all(|w| w[0] != w[1]), "{keys:x?}");
    assert!(draw_blended(&gl, 0).is_some(), "state 0 used again: state 1 is now the oldest");
    assert_eq!(fake.calls().len(), 4, "a cached variant is not asked for again");
    let d = draw_blended(&gl, 4).expect("the fifth state draws");
    // SAFETY: the variant lives in the draw path's cache.
    assert_eq!(unsafe { (*d.draw.fs).blend_key }, fake.calls()[4]);
    for i in [0, 2, 3] {
        assert!(draw_blended(&gl, i).is_some());
    }
    assert_eq!(fake.calls().len(), 5, "states 0, 2 and 3 kept their variants: {:x?}", fake.calls());
    assert!(draw_blended(&gl, 1).is_some());
    assert_eq!(fake.calls()[5], keys[1], "state 1 was the one evicted");
}

#[test]
#[cfg(feature = "gpu-powervr")]
fn a_variant_refused_for_room_is_asked_for_again_by_the_next_draw() {
    let gl = Gl::new(16, 16);
    let fake = FakeVariants::install();
    basic(&gl);
    FAKE_NO_ROOM.store(1, Ordering::Relaxed);
    gl.logs();
    assert!(draw_blended(&gl, 0).is_none(), "no room: the draw is refused");
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("no room for the blend key") && l.contains("fake: keep full")), "{logs:?}");
    let d = draw_blended(&gl, 0).expect("room again: the next draw asks again and draws");
    let calls = fake.calls();
    assert_eq!(calls.len(), 2, "{calls:x?}");
    assert_eq!(calls[0], calls[1]);
    // SAFETY: the variant lives in the draw path's cache.
    assert_eq!(unsafe { (*d.draw.fs).blend_key }, calls[0]);
}

#[test]
#[cfg(feature = "gpu-powervr")]
fn a_variant_refused_for_good_is_not_asked_for_again_and_says_why() {
    let gl = Gl::new(16, 16);
    let fake = FakeVariants::install();
    basic(&gl);
    assert!(draw_blended(&gl, 1).is_some());
    let key = fake.calls()[0];
    /* a second program, so its slot table starts empty */
    basic(&gl);
    FAKE_REFUSED.store(key, Ordering::Relaxed);
    gl.logs();
    assert!(draw_blended(&gl, 1).is_none());
    let logs = gl.logs();
    let want = format!("no fragment shader variant for blend key {key:#x} (fake: refused for good)");
    assert!(logs.iter().any(|l| l.contains(&want)), "{want} not in {logs:?}");
    assert!(draw_blended(&gl, 1).is_none());
    assert_eq!(fake.calls().len(), 2, "remembered: {:x?}", fake.calls());
}
