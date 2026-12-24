// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The varying slots of a program of the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251), as the product's two records name
//! them (snir/product.rs `slot_varying`): each generic slot of the one
//! varying layout names the varying it holds by the location of that
//! varying's declaration in the record's own stage, the vertex record by
//! the vertex shader's, the fragment record by the fragment shader's, as
//! the old path's records do. The varying of a slot is the one whose final
//! place (`assign_final_varying_locations`) `nir_opt_varyings`'
//! compaction took the slot's first lane from.
//!
//! Each program goes through the back end's entry points in the GL core's
//! order (compile of each stage, `compile_vs_linked`, link) and must be
//! the shader NIR path's (`MaliShader::program`). For every generic slot
//! the fragment record lists, the vertex record has the slot at the same
//! offset with the same lanes under the vertex location of the varying of
//! the same name.
//!
//! - case 19's tex pair (vsfp16_19_tex): `Tint` and `TexCoord` declared in
//!   the other order in the two stages; also pinned whole by the library's
//!   `case_19_s_program_through_the_entry_points_is_byte_equal_to_mesa_26_2_1`;
//! - gm2snir_terrtex_varying_lanes: the read lanes of a `vec2` and a
//!   `vec3` varying packed into one slot by the compaction; also pinned
//!   byte-equal to Mesa 26.2.1's words on the product's route
//!   (`mali_ref::assert_matches`, as tools/mali/route.sh takes it). The old
//!   path refuses it. Its fragment shader's
//!   `(texture2D(m0, st) + texture2D(m1, st)) * vec4(v_n.xy, 1.0, 1.0)`:
//!   GLSL makes each look-up a statement of its own, then the
//!   constructor's, and grafts the look-ups' `texture_retval`s into the
//!   final statement, so Mesa's NIR has the whole constructor (its `v_n`
//!   read too) before both look-ups (from_ir glsl_ir.rs `defer_rhs`);
//! - [`CROSSED_VS`] with [`CROSSED_FS`]: three varyings declared in three
//!   orders, one not read.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_varying_lanes
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::online::mali::{MaliShader, Section};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const LOG: usize = 4096;

/// Three varyings, declared `v_c, v_a, v_b`; `v_b` is not read.
const CROSSED_VS: &str = "#version 100
attribute vec4 a_pos;
attribute vec4 a_c;
varying mediump vec2 v_c;
varying mediump vec4 v_a;
varying mediump float v_b;
void main()
{
    gl_Position = a_pos;
    v_c = a_c.zw;
    v_a = a_c;
    v_b = a_pos.x;
}
";

/// Declares `v_b, v_a, v_c`, reads `v_a` and `v_c`.
const CROSSED_FS: &str = "#version 100
precision mediump float;
varying float v_b;
varying vec4 v_a;
varying vec2 v_c;
void main()
{
    gl_FragColor = v_a * vec4(v_c, 1.0, 1.0);
}
";

/// The compiler's process-wide state takes one program at a time (the
/// test harness runs the tests on threads).
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn log_text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> ShcShader {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the shader does not compile: {}", log_text(&log));
    out
}

/// Both stages compiled, the vertex shader built again for the fragment
/// shader and the two linked, as glLinkProgram does: (vertex, fragment).
fn program(vs_src: &str, fs_src: &str) -> (ShcShader, ShcShader) {
    let vs = compile(SHC_STAGE_VERTEX, vs_src);
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    let mut log = [0 as c_char; LOG];
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let z = format!("{vs_src}\0");
    let mut out = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr() as *const c_char, core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), LOG) };
    let vs = match rc {
        0 => out,
        1 => vs,
        _ => panic!("compile_vs_linked refuses: {}", log_text(&log)),
    };
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), LOG) };
    assert_eq!(rc, 0, "the link refuses: {}", log_text(&log));
    (vs, fs)
}

/// The varying `location` of the shader's reflection: its name.
fn name_at(sh: &ShcShader, location: u8) -> String {
    let v = sh.varyings[..sh.num_varyings as usize]
        .iter()
        .find(|v| v.location == location)
        .unwrap_or_else(|| panic!("no varying at location {location}"));
    v.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The location of the varying `name` in the shader's reflection.
fn location_of(sh: &ShcShader, name: &str) -> u8 {
    sh.varyings[..sh.num_varyings as usize]
        .iter()
        .find(|v| v.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).eq(name.chars()))
        .unwrap_or_else(|| panic!("no varying {name}"))
        .location
}

/// Every generic slot of the fragment record is the vertex record's slot
/// at its offset with its lanes, named by each stage's own location of the
/// same varying; returns the fragment record's slots by name.
fn assert_named_by_each_stage(what: &str, vs_src: &str, fs_src: &str) -> Vec<(String, u16, u8)> {
    let _one = one_at_a_time();
    yakogl::shaderc::online::backend::forget_compiled();
    let (vs, fs) = program(vs_src, fs_src);
    let (vr, fr) = (MaliShader::of(&vs).expect("a Mali record"), MaliShader::of(&fs).expect("a Mali record"));
    assert!(vr.program != 0 && vr.program == fr.program, "{what}: not a program of the shader NIR path");
    let generic = |r: &MaliShader<'_>| -> Vec<_> {
        r.varyings.iter().filter(|s| s.section == Section::Generic && s.mask != 0).copied().collect()
    };
    let (vg, fg) = (generic(vr), generic(fr));
    assert_eq!(vg.len(), fg.len(), "{what}: the records' slots: vertex {vg:?}, fragment {fg:?}");
    let mut out = Vec::new();
    for s in &fg {
        let name = name_at(&fs, s.varying.expect("a generic slot names a varying"));
        let at = location_of(&vs, &name);
        assert!(
            vg.iter().any(|x| x.varying == Some(at) && x.offset == s.offset && x.mask == s.mask),
            "{what}: {name}: fragment slot {s:?}, vertex location {at}, vertex slots {vg:?}"
        );
        out.push((name, s.offset, s.mask));
    }
    out
}

#[test]
fn case_19_s_slots_are_named_by_each_stage() {
    let slots =
        assert_named_by_each_stage("vsfp16_19_tex", &testdata("vsfp16_19_tex.vert"), &testdata("vsfp16_19_tex.frag"));
    assert_eq!(slots, [("Tint".to_string(), 0, 0xf), ("TexCoord".to_string(), 16, 0x3)]);
}

#[test]
fn a_slot_of_packed_lanes_is_named_by_its_first_lane() {
    let slots = assert_named_by_each_stage(
        "gm2snir_terrtex_varying_lanes",
        &testdata("gm2snir_terrtex_varying_lanes.vert"),
        &testdata("gm2snir_terrtex_varying_lanes.frag"),
    );
    assert_eq!(slots[0], ("v_uv".to_string(), 0, 0xf), "v_uv.xy and v_n.xy in one slot: {slots:?}");
}

#[test]
fn crossed_declarations_are_named_by_each_stage() {
    let slots = assert_named_by_each_stage("crossed", CROSSED_VS, CROSSED_FS);
    assert!(slots.iter().all(|s| s.0 != "v_b"), "v_b is not read: {slots:?}");
}

/// gm2snir_terrtex_varying_lanes: both stages are Mesa's words.
#[test]
fn terrtex_varying_lanes_is_mesa_s_words() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2snir_terrtex_varying_lanes");
}
