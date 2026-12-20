// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 programs of the OK3572-C 02d37ba7 slices'
//! not-pass cases that the old walk compiles to words different from Mesa's
//! and that the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/mali-shader-nir.md)
//! compiles to Mesa 26.2.1's words (plan #494 item snir-pin-fsplit-b: the
//! class B of snir-map-fsplit, the group E of snir-map-s2, the group Z of
//! snir-map-s1). Programs another tests/mali_snir_*.rs already pins are not
//! repeated. Each program is a reference pair
//! (`tools/mali/testdata/deqp_snir_fsplitb_*.expect.json`, drawn by
//! tools/mali/deqp_ref.sh). The test pins the path's words byte for byte;
//! the FAU words are the product's record's, made after the path, and are
//! not compared. A program the path stops giving Mesa's words for fails.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsplit_b
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_snir_fsplitb_0004cbe58a128087",
    "deqp_snir_fsplitb_053ee33279be8945",
    "deqp_snir_fsplitb_063209cd7c577d19",
    "deqp_snir_fsplitb_0a6d1a063a8de615",
    "deqp_snir_fsplitb_0fc3bcca69dfcadd",
    "deqp_snir_fsplitb_1029e8dadc4cf0ce",
    "deqp_snir_fsplitb_120ab9ff302153dd",
    "deqp_snir_fsplitb_160092e07318248c",
    "deqp_snir_fsplitb_18f53b36bcd6263f",
    "deqp_snir_fsplitb_1b46f71f70a8772e",
    "deqp_snir_fsplitb_1b98ef5356b5a153",
    "deqp_snir_fsplitb_24347799b704d2ac",
    "deqp_snir_fsplitb_25d0bd931d141e70",
    "deqp_snir_fsplitb_29949b87b2417a29",
    "deqp_snir_fsplitb_2df2e6d60ab6634a",
    "deqp_snir_fsplitb_31192d88db56237c",
    "deqp_snir_fsplitb_329e0674b45747bb",
    "deqp_snir_fsplitb_34f14837f63ef41d",
    "deqp_snir_fsplitb_353c8d1f64b6fd19",
    "deqp_snir_fsplitb_38524e40863a09d4",
    "deqp_snir_fsplitb_38d755819b80218e",
    "deqp_snir_fsplitb_3ecb77bfc3d8bce9",
    "deqp_snir_fsplitb_4618f8549009b5eb",
    "deqp_snir_fsplitb_4f8cc312b759e2bd",
    "deqp_snir_fsplitb_502acb5a42f4d5c2",
    "deqp_snir_fsplitb_530c823a35b67af7",
    "deqp_snir_fsplitb_5522cb35be2eec50",
    "deqp_snir_fsplitb_5ee0933de8dff390",
    "deqp_snir_fsplitb_60324fb80cf588e8",
    "deqp_snir_fsplitb_6b205b7bc0161861",
    "deqp_snir_fsplitb_6dde3471b65dc65c",
    "deqp_snir_fsplitb_72b76f0dc223fe19",
    "deqp_snir_fsplitb_7aea11b7b1ea4605",
    "deqp_snir_fsplitb_7d2ef76649991e9d",
    "deqp_snir_fsplitb_7d9b61dd5ec0d9ed",
    "deqp_snir_fsplitb_7dd5b1b6c94925a8",
    "deqp_snir_fsplitb_84ce1b16119b1bc7",
    "deqp_snir_fsplitb_90403fb04ea7d02a",
    "deqp_snir_fsplitb_96576f59b1df7c47",
    "deqp_snir_fsplitb_9a80f0a09c8c7017",
    "deqp_snir_fsplitb_9aba8f9c0694dbd2",
    "deqp_snir_fsplitb_9c0163864a0f83b0",
    "deqp_snir_fsplitb_a152782142054bc9",
    "deqp_snir_fsplitb_a75a6c66366c96da",
    "deqp_snir_fsplitb_a7709fb1fb18db36",
    "deqp_snir_fsplitb_af04be87d1c6d7c8",
    "deqp_snir_fsplitb_b5ab69f6dc273628",
    "deqp_snir_fsplitb_b8ecf0bb385a08d1",
    "deqp_snir_fsplitb_baabf7579ae78929",
    "deqp_snir_fsplitb_bb98eb7abbeb657d",
    "deqp_snir_fsplitb_bda1e7b84f927c33",
    "deqp_snir_fsplitb_bdda91c8c920d118",
    "deqp_snir_fsplitb_be19b048bb9cc18b",
    "deqp_snir_fsplitb_c78b2490bfdd22fd",
    "deqp_snir_fsplitb_c8d5be3e96524ced",
    "deqp_snir_fsplitb_ce756c9f3bdcc6d0",
    "deqp_snir_fsplitb_d50053ca670516c2",
    "deqp_snir_fsplitb_d84bdc6043bb794f",
    "deqp_snir_fsplitb_d903ed3c7379397c",
    "deqp_snir_fsplitb_e5edc2b3bf613729",
    "deqp_snir_fsplitb_ed70ee1a44a69f82",
    "deqp_snir_fsplitb_ef4ab9fe7e15826f",
    "deqp_snir_fsplitb_f43c3e3e41d1d04b",
    "deqp_snir_fsplitb_fb9207a8d94019db",
    "deqp_snir_fsplitb_ff25a0e5fcce7369",
];

fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_pinned_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED.iter() {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
