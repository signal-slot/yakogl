// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 5 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_DUAL16_SH_CONFIG`, the test knob `gc_debug_set_lane_z_literals(5)`):
//! plan #443's dual16-study, hypothesis H2. On the ST row
//! (`GCNANOULTRA31_VIP2_ST`, GC8000 customer 0x15) the draw state sets the
//! dual16 bits Mesa etnaviv names and never sets: `SH_CONFIG` DUAL16 (0x4,
//! beside RTNE_ROUNDING 0x2) and `PS_INPUT_COUNT` DUAL16 (bit 16). A
//! diagnostic A/B mode, under which every gl_test case run on the DK failed,
//! with GPU resets (slice
//! tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab).
//!
//! Pinned here:
//!
//! - which (row, mode) pairs set the bits: mode 5 on the ST row only, in
//!   either build (`dual16_sh_config_for`), and mode 5 compiles as mode 0;
//! - the state words the built row writes for one draw's shader state and
//!   code pointers (`emit_shader_state`, `emit_shader_code`) and the
//!   `SH_CONFIG` word the context init writes (`shader::sh_config`): under
//!   modes 0-4 (and any other value) the same words as under mode 0, which
//!   are the words of before the knob (SH_CONFIG 0x2, PS_INPUT_COUNT bit 16
//!   clear); under mode 5 the ST build's stream differs from mode 0's in
//!   exactly those bits and the i.MX8MP build's not at all;
//! - the C setter accepts 5 and returns the previous mode (`test-knobs`);
//! - the knob switched between two draws of one stream: the shader and
//!   program state keys (`backend.rs` `shader_key`, `program_key`) hold it,
//!   so each draw has its mode's words. Real draws over the stand-in OSAL of
//!   tests/common/gc_msaa_model.rs, with `dedup::set_verify(false)`.
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_dual16_knob
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_dual16_knob
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

#[cfg(feature = "shaderc-online")]
#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;

use yakogl::backend::GlesDraw;
use yakogl::shaderc::ShcShader;
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::knobs_lane_z::{
    dual16_sh_config, dual16_sh_config_for, f20_literals_for, fs_zw_split_for, mode, s20_literals_for, set_mode,
    LANE_Z_DUAL16_SH_CONFIG, LANE_Z_FS_ZW_SPLIT, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_CONSTANT_FILE_INT,
    LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE,
};
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::regs::*;
use yakogl::vivante::shader::{emit_shader_code, emit_shader_state, ps_input_count_dual16, sh_config};
use yakogl::vivante::state::GcDraw;

/// Every mode that is not 5, the unknown values included.
const OTHER_MODES: [i32; 8] = [
    LANE_Z_LITERALS_PROFILE,
    LANE_Z_LITERALS_IMMEDIATE,
    LANE_Z_LITERALS_CONSTANT_FILE,
    LANE_Z_LITERALS_CONSTANT_FILE_INT,
    LANE_Z_FS_ZW_SPLIT,
    6,
    -1,
    i32::MAX,
];

/// The built row is the ST one (`vivante-st`).
const ST_BUILD: bool = cfg!(feature = "vivante-st");

/// Puts the thread's knob back to what it was, even when a test panics.
struct Knob(i32);
impl Knob {
    fn set(m: i32) -> Knob {
        Knob(set_mode(m))
    }
}
impl Drop for Knob {
    fn drop(&mut self) {
        set_mode(self.0);
    }
}

/// The state words one draw's shader state and code pointers write under
/// `m`: (register, value) pairs in stream order, from the LOAD_STATE
/// commands of the stream.
fn draw_states(m: i32) -> Vec<(u32, u32)> {
    let _k = Knob::set(m);
    // SAFETY: both are #[repr(C)] plain data (integers, raw pointers,
    // arrays of them), for which all-zero is a valid value: the
    // `memset(&d, 0, sizeof(d))` of `GcDraw::new`.
    let gl: GlesDraw = unsafe { core::mem::zeroed() };
    let mut vs: ShcShader = unsafe { core::mem::zeroed() };
    let mut fs: ShcShader = unsafe { core::mem::zeroed() };
    vs.usc_dw = 8;
    vs.temps = 2;
    fs.usc_dw = 12;
    fs.temps = 2;
    let mut d = GcDraw::new(&gl, &vs, &fs);
    d.vs_code_gpu = 0x1000;
    d.fs_code_gpu = 0x2000;

    let mut buf = vec![0u32; 1024];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
    assert!(emit_shader_state(&mut c, &d), "the zeroed draw's shader state is written");
    emit_shader_code(&mut c, &d);
    assert!(!c.overflow);
    let used = c.used as usize;
    load_states(&buf[..used])
}

fn load_states(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                out.push((base + 4 * k as u32, words[i + 1 + k]));
            }
            i += 1 + count;
            i += i & 1; /* the pad word of an even count */
        } else {
            i += 1;
        }
    }
    out
}

fn values_of(states: &[(u32, u32)], reg: u32) -> Vec<u32> {
    states.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

#[test]
fn mode_5_sets_the_dual16_bits_on_the_st_row_only() {
    assert_eq!(LANE_Z_DUAL16_SH_CONFIG, 5);
    assert!(dual16_sh_config_for(&GCNANOULTRA31_VIP2_ST, LANE_Z_DUAL16_SH_CONFIG));
    assert!(!dual16_sh_config_for(&GC7000UL_IMX8MP, LANE_Z_DUAL16_SH_CONFIG));
    for p in PROFILES {
        for m in OTHER_MODES {
            assert!(!dual16_sh_config_for(p, m), "{:?} mode {m}", p.name);
        }
    }
    /* the register bits are Mesa etnaviv's (state_3d.xml.h) */
    assert_eq!(GC_SH_CONFIG, 0x0001_5600);
    assert_eq!(GC_SH_CONFIG_DUAL16, 0x0000_0004);
    assert_eq!(GC_PS_INPUT_COUNT_DUAL16, 0x0001_0000);
}

#[test]
fn mode_5_compiles_as_mode_0() {
    let m = LANE_Z_DUAL16_SH_CONFIG;
    assert_eq!(f20_literals_for(m), f20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(s20_literals_for(m), s20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(fs_zw_split_for(m), fs_zw_split_for(LANE_Z_LITERALS_PROFILE));
}

/// `emit_shader_state` reads and writes what the back end says
/// GL_VARYING_COMPONENT_USE holds, which is process-global: the tests that
/// reach it run one at a time.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn the_state_words_follow_the_built_row_and_the_mode() {
    let _g = one_at_a_time();
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(ST_BUILD, *profile::ACTIVE == GCNANOULTRA31_VIP2_ST);

    /* mode 0: the words of before the knob, on either row */
    assert!(!dual16_sh_config());
    assert_eq!(sh_config(), GC_SH_CONFIG_RTNE_ROUNDING);
    assert_eq!(sh_config(), 0x2);
    assert_eq!(ps_input_count_dual16(), 0);
    let base = draw_states(LANE_Z_LITERALS_PROFILE);
    assert_eq!(values_of(&base, GC_SH_CONFIG), [0x2, 0x2], "SH_CONFIG at the VS and the PS code pointer");
    let inputs = values_of(&base, GC_PS_INPUT_COUNT);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0] & GC_PS_INPUT_COUNT_DUAL16, 0);

    /* modes 1-4 and unknown values: the same words as mode 0 */
    for m in OTHER_MODES {
        assert_eq!(draw_states(m), base, "mode {m}");
        let _k = Knob::set(m);
        assert_eq!(sh_config(), GC_SH_CONFIG_RTNE_ROUNDING, "mode {m}");
        assert_eq!(ps_input_count_dual16(), 0, "mode {m}");
    }

    /* mode 5: on the ST row the two bits and nothing else; elsewhere mode 0 */
    let dual16 = draw_states(LANE_Z_DUAL16_SH_CONFIG);
    {
        let _k = Knob::set(LANE_Z_DUAL16_SH_CONFIG);
        assert_eq!(dual16_sh_config(), ST_BUILD);
        if ST_BUILD {
            assert_eq!(sh_config(), 0x6);
            assert_eq!(ps_input_count_dual16(), 0x0001_0000);
        } else {
            assert_eq!(sh_config(), 0x2);
            assert_eq!(ps_input_count_dual16(), 0);
        }
    }
    if !ST_BUILD {
        assert_eq!(dual16, base, "the i.MX8MP row writes mode 0's words under mode 5");
        return;
    }
    assert_eq!(dual16.len(), base.len());
    for (k, (&(r5, v5), &(r0, v0))) in dual16.iter().zip(base.iter()).enumerate() {
        assert_eq!(r5, r0, "word {k}: the same register order");
        match r0 {
            GC_SH_CONFIG => assert_eq!(v5, v0 | GC_SH_CONFIG_DUAL16, "word {k}: SH_CONFIG"),
            GC_PS_INPUT_COUNT => assert_eq!(v5, v0 | GC_PS_INPUT_COUNT_DUAL16, "word {k}: PS_INPUT_COUNT"),
            _ => assert_eq!(v5, v0, "word {k}: register {r0:#x} unchanged"),
        }
    }
    assert_eq!(values_of(&dual16, GC_SH_CONFIG), [0x6, 0x6]);
}

/// The C setter takes mode 5 like any other and hands the previous mode
/// back; what the state does under it is the test above.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_5() {
    use yakogl::vivante::knobs_lane_z::gc_debug_set_lane_z_literals;
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_DUAL16_SH_CONFIG), LANE_Z_LITERALS_PROFILE);
    assert_eq!(mode(), LANE_Z_DUAL16_SH_CONFIG);
    assert_eq!(dual16_sh_config(), ST_BUILD);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_PROFILE), LANE_Z_DUAL16_SH_CONFIG);
    assert!(!dual16_sh_config());
}

/// `SH_CONFIG` and `PS_INPUT_COUNT`'s DUAL16 bit as the stream has loaded
/// them at each DRAW_INSTANCED.
#[cfg(feature = "shaderc-online")]
fn dual16_at_draws(words: &[u32]) -> Vec<(u32, u32)> {
    let (sh, inputs) = (core::cell::Cell::new(0), core::cell::Cell::new(0));
    let mut out = Vec::new();
    gc_msaa_model::walk(
        words,
        |r, v| match r {
            GC_SH_CONFIG => sh.set(v),
            GC_PS_INPUT_COUNT => inputs.set(v & GC_PS_INPUT_COUNT_DUAL16),
            _ => {}
        },
        || out.push((sh.get(), inputs.get())),
    );
    out
}

#[cfg(feature = "shaderc-online")]
#[test]
fn a_knob_switch_inside_one_stream_writes_the_new_words() {
    use yakogl::gl::consts::*;
    use yakogl::gl::draw::glDrawArrays;
    use yakogl::gl::program::{
        glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
    };
    use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
    use yakogl::gl::state::{glFinish, glGetError};
    use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
    use yakogl::vivante::dedup;

    static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    const VS: &core::ffi::CStr = c"attribute vec2 p;\nvoid main() { gl_Position = vec4(p, 0.0, 1.0); }\n";
    const FS: &core::ffi::CStr = c"void main() { gl_FragColor = vec4(1.0); }\n";

    let _g = one_at_a_time();
    gc_msaa_model::on_gc7000(|| {
        let draw = || {
            // SAFETY: a plain GL call; the attribute reads the static QUAD.
            unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
        };
        // SAFETY: plain GL calls; NUL-terminated sources, a static array.
        unsafe {
            let p = glCreateProgram();
            for (ty, text) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
                let s = glCreateShader(ty);
                glShaderSource(s, 1, [text.as_ptr()].as_ptr(), core::ptr::null());
                glCompileShader(s);
                glAttachShader(p, s);
            }
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glLinkProgram(p);
            let mut ok = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            glUseProgram(p);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, QUAD.as_ptr().cast());
        }
        /* the process's first draw also writes GL_VARYING_COMPONENT_USE,
         * which changes the next draw's shader state key: not measured */
        draw();
        let mark = gc_msaa_model::kicked();

        dedup::set_verify(false);
        draw();
        {
            let _k = Knob::set(LANE_Z_DUAL16_SH_CONFIG);
            draw();
        }
        draw();
        dedup::set_verify(true);
        // SAFETY: plain GL calls.
        unsafe {
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR);
        }

        let kicks = gc_msaa_model::with_platform(|p| p.kicks[mark..].to_vec());
        assert_eq!(kicks.len(), 1, "one stream");
        let off = (GC_SH_CONFIG_RTNE_ROUNDING, 0);
        let on = if ST_BUILD { (off.0 | GC_SH_CONFIG_DUAL16, GC_PS_INPUT_COUNT_DUAL16) } else { off };
        assert_eq!(dual16_at_draws(&kicks[0]), [off, on, off], "(SH_CONFIG, PS_INPUT_COUNT DUAL16) at each draw");
    });
}
