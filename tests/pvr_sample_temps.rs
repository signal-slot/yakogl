// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! How many temporaries a PowerVR fragment shader that samples needs,
//! against pco's program for the same text (the reference table, Mesa
//! 26.2.1). Issue #29205.
//!
//! pco's `smp` reads a data block holding only the words its flags name
//! (`pco_emit_nir_smp` pads the vector with undefined values, which its
//! allocator gives no register) and writes its four results where its
//! allocator likes: on hdrsample.frag the coordinate goes from the `fmad`s
//! straight into t2, t3 and the results into t4..t7, 8 temporaries in all.
//! The chain put every sample's data block (16 words, 14 of them zeroed by
//! `mbyp`s before each sample) and result block (4) in fixed temporaries
//! reserved for the whole program, and moved the coordinate in and the
//! results out: 32 temporaries for hdrsample.frag, and on the 31 fragment
//! shaders of the table that sample, 17.3 more than pco's on average
//! (femtovg's filter_image: 30 and 57).
//!
//! HOST-ONLY: the counts come from the compiler; nothing is drawn. That the
//! programs still compute what the IR says is the sampling tests' part
//! (es3_pvr_*, usc_limits).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_sample_temps
//! ```

// Most of the shaders are ES 3.00: a build that reports ES 2.0 refuses them.
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

use std::ffi::CString;
use std::sync::Mutex;
use yakogl::shaderc::mesa_reference::{SHC_BLOB_TABLE, SHC_SOURCE_TABLE};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::listing::group_text;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

/// The compiler's state (its keep region and cache) is one per process.
static COMPILING: Mutex<()> = Mutex::new(());

/// The groups of the 31 programs in all, ours: the count with the data blocks
/// allocated (it was 5,202 with the fixed blocks), so that a change
/// that buys temporaries with instructions is seen. 4,487 since the front
/// end folds constant branches and integer constants (`dead_branch`, issue
/// #29232); it was 4,501.
const GROUPS_PIN: usize = 4487;

/// How many groups a program holds.
fn groups_of(words: &[u32]) -> usize {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    for_each_group(&bytes, |_, _| Ok(())).expect("decodes")
}

/// How many `smp` a program holds.
fn samples(words: &[u32]) -> usize {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut n = 0;
    for_each_group(&bytes, |off, g| {
        let mut t = String::new();
        group_text(&mut t, off, g).expect("lists");
        n += t
            .lines()
            .filter(|l| l.trim_start().starts_with("phase") && l.split_whitespace().nth(1) == Some("smp"))
            .count();
        Ok(())
    })
    .expect("decodes");
    n
}

/// Our record for a fragment shader's text, or the compiler's log.
fn compile(text: &str) -> Result<ShcShader, String> {
    yakogl::shaderc::online::backend::forget_compiled();
    let c = CString::new(text).expect("no NUL");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as core::ffi::c_char; 256];
    // SAFETY: the pointers are live for the call; the lock serialises the
    // compiler.
    let rc = unsafe {
        SHC_ONLINE.compile.expect("compile")(SHC_STAGE_FRAGMENT, c.as_ptr(), &mut sh, log.as_mut_ptr(), log.len())
    };
    match rc {
        0 => Ok(sh),
        // SAFETY: the compiler NUL-terminates its log.
        _ => Err(unsafe { std::ffi::CStr::from_ptr(log.as_ptr()) }.to_string_lossy().into_owned()),
    }
}

/// pco's base record (no blend variant) for a source of the table.
fn pco(text: &str) -> Option<&'static ShcShader> {
    let sha = yakogl::shaderc::sha256::sha256(text.as_bytes());
    SHC_BLOB_TABLE.iter().find(|r| r.sha256 == sha && r.blend_key == 0).map(|r| &r.shader)
}

fn words(sh: &ShcShader) -> &[u32] {
    // SAFETY: a record's code is `usc_dw` dwords at `usc` (the table's are
    // statics, ours live in the keep region until the next compile).
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }
}

/// hdrsample.frag (`texture(hdr, v_xy * 0.5 + 0.5) * 0.25`): pco's 8
/// temporaries, ours 9 (the colour is packed from a run of its own). It
/// was 32.
#[test]
fn hdrsample_samples_in_about_pcos_temporaries() {
    let _l = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let text = include_str!("../tools/shaders/es300/hdrsample.frag");
    let theirs = pco(text).expect("hdrsample.frag is in the reference table");
    let ours = compile(text).expect("compiles");
    assert_eq!((samples(words(theirs)), samples(ours.usc_words())), (1, 1));
    assert_eq!(theirs.temps, 8, "pco's program");
    assert!(ours.temps <= 9, "hdrsample.frag: {} temporaries, pco's 8", ours.temps);
}

/// Every fragment shader of the reference table that samples, ours
/// against pco's: in all, at most 6 temporaries more than pco's over the
/// 31 (0.2 a shader; it was 535, 17.3 a shader, and 8 before
/// `dead_branch`), and none more than 16 over (array.frag, whose
/// `textureSize` and `texelFetch` integer work is not the sample's). Printed with `--nocapture`.
#[test]
fn sampling_fragment_shaders_need_about_pcos_temporaries() {
    let _l = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows = Vec::new();
    let mut groups = 0;
    for src in SHC_SOURCE_TABLE.iter().filter(|r| r.name.ends_with(".frag")) {
        let text = src.text.trim_end_matches('\0');
        let Some(theirs) = pco(text) else { continue };
        if samples(words(theirs)) == 0 {
            continue;
        }
        /* the table also holds desktop GLSL, which an ES compiler refuses */
        let Ok(ours) = compile(text) else { continue };
        rows.push((src.name, theirs.temps as i32, ours.temps as i32));
        groups += groups_of(ours.usc_words());
    }
    rows.sort_by_key(|r| r.1 - r.2);
    for (name, theirs, ours) in &rows {
        println!("{:+4} {name:48} pco {theirs:3} ours {ours:3}", ours - theirs);
    }
    let excess: i32 = rows.iter().map(|(_, theirs, ours)| ours - theirs).sum();
    println!("{} shaders, {excess} temporaries over pco's in all, {groups} groups", rows.len());
    assert_eq!(rows.len(), 31, "the reference table's sampling fragment shaders");
    /* 6 since `dead_branch` (issue #29232); it was 8 */
    assert!(excess <= 6, "{excess} temporaries over pco's");
    for (name, theirs, ours) in &rows {
        assert!(ours - theirs <= 16, "{name}: {ours} temporaries, pco's {theirs}");
    }
    /* fewer temporaries must not cost instructions: GROUPS_PIN groups */
    assert!(groups <= GROUPS_PIN, "{groups} groups, over {GROUPS_PIN}");
}
