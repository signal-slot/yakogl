// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex-shader non-finite constant refusal of the Verdin iMX95
//! (Mali-G310) dEQP-GLES2 run of 2026-11-25 (`MaliError::ConstantFold`, "a
//! constant operation on or to a value that is not a finite normal float";
//! 199 vertex lines in the consoles of `tools/cts/log/2026-11-2*-imx95-*`).
//! Plan #387, item `nonfinite-design`; the design is
//! `docs/notes/mali-nonfin-lowering.md`. Every
//! `tools/mali/testdata/deqp_nonfin_*` reference is Mesa 26.2.1 on drm-shim
//! (G610; `tools/mali/g310_check.sh` gives the same words on the G310v2),
//! drawn from a case whose Mesa program keeps a real non-finite constant:
//! `nir_opt_undef`'s fp16 NaN `0x7e00` for an array element the dynamic
//! read loop reaches and no write set, FAU word `7e007e00` read by a
//! `MUX.v2i16`.
//!
//! HOST-ONLY at 8133663c, the 199 cases refused at an integer or boolean
//! constant op (`inot`, `ieq`, `iabs`), not at a real infinity or NaN. All
//! seven are byte-equal on the shader NIR path ([`SNIR_LOWERED`]); their tests
//! are `#[ignore]`d on the old walks only. `contract` checks every
//! `deqp_nonfin_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`MATCHED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. [`references_load`] checks each reference's regions and its NaN word
//! ([`NAN_STAGE`]).
//!
//! On the old walks the scalar chain `coords = coords * 0.5` is fp16, each pass's
//! constants folded (nir.rs `vs_chain16`, docs/notes/mali-deqp-constop.md
//! section 17): `tmp_float_static_dynread` compiles with its dynamic read
//! loop kept, where Mesa unrolls it by the guessed trip count ([`DIFFERS`]),
//! and `varying_float_static_dynread` stops in its fragment shader.
//!
//! | Reference | dEQP case (`shaders.indexing.`) | Mesa: where `7e007e00` is read |
//! |---|---|---|
//! | `tmp_float_static_dynread` | `tmp_array.float_static_loop_write_dynamic_loop_read_vertex` | VS u6.w1, 1 `MUX.v2i16` |
//! | `tmp_vec3_static_dynread` | `tmp_array.vec3_static_loop_write_dynamic_loop_read_vertex` | VS u6.w1 |
//! | `tmp_vec4_dyn` | `tmp_array.vec4_dynamic_loop_write_dynamic_loop_read_vertex` | VS u6.w1, 2 `MUX.v2i16` |
//! | `matrix_mat3_dyn` | `matrix_subscript.mat3_dynamic_loop_write_dynamic_loop_read_vertex` | VS u6.w0, 2 `MUX.v2i16` |
//! | `matrix_mat4_static_dynread` | `matrix_subscript.mat4_static_loop_write_dynamic_loop_read_vertex` | VS u6.w1 |
//! | `varying_float_static_dynread` | `varying_array.float_static_loop_write_dynamic_loop_read` | FS u2.w1, 1 `MUX.v2i16` |
//! | `varying_vec4_dyn` | `varying_array.vec4_dynamic_loop_write_dynamic_loop_read` | FS u2.w1, 2 `MUX.v2i16` |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_nonfin::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Mesa's fp16 NaN in both halves of one FAU word (`nir_opt_undef`).
const NAN16_PAIR: &str = "7e007e00";

/// The references both paths make byte-equal. None yet.
const MATCHED: &[&str] = &[];

/// Byte-equal on the shader NIR path only; the old walks refuse them or keep
/// a loop Mesa unrolls.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "tmp_float_static_dynread",
    "tmp_vec3_static_dynread",
    "tmp_vec4_dyn",
    "matrix_mat3_dyn",
    "matrix_mat4_static_dynread",
    "varying_float_static_dynread",
    "varying_vec4_dyn",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The references the old walks compile with other words than Mesa's:
/// `tmp_float_static_dynread` keeps its read loop to `ui_four` (no NaN
/// element, no `MUX.v2i16`).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["tmp_float_static_dynread"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Every reference with the stage whose FAU holds the NaN word.
const NAN_STAGE: &[(&str, &str)] = &[
    ("tmp_float_static_dynread", "vs"),
    ("tmp_vec3_static_dynread", "vs"),
    ("tmp_vec4_dyn", "vs"),
    ("matrix_mat3_dyn", "vs"),
    ("matrix_mat4_static_dynread", "vs"),
    ("varying_float_static_dynread", "fs"),
    ("varying_vec4_dyn", "fs"),
];

/// The FAU words of one region of an expect.json, found by text: the
/// region's `"fau": [...]` list after its name.
fn region_fau(json: &str, region: &str) -> Option<Vec<String>> {
    let at = json.find(&format!("\"{region}\""))?;
    let rest = &json[at..];
    let f = rest.find("\"fau\"")?;
    let open = f + rest[f..].find('[')?;
    let close = open + rest[open..].find(']')?;
    Some(rest[open + 1..close].split(',').map(|w| w.trim().trim_matches('"').to_string()).collect())
}

#[test]
fn references_load() {
    for (name, stage) in NAN_STAGE {
        let r = mali_ref::Reference::load(&format!("deqp_nonfin_{name}"));
        assert!(r.vs.contains("void main()") && r.fs.contains("void main()"), "{name}: shader sources");
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            assert!(r.json.contains(&format!("\"{region}\"")), "{name}: no {region} region");
        }
        let region = if *stage == "vs" { "vs.varying" } else { "fs.fragment" };
        let fau = region_fau(&r.json, region).unwrap_or_else(|| panic!("{name}: no FAU list in {region}"));
        assert!(fau.iter().any(|w| w == NAN16_PAIR), "{name}: {region} FAU has no {NAN16_PAIR}: {fau:?}");
        assert!(r.json.contains("MUX.v2i16"), "{name}: no MUX.v2i16 selects the NaN");
    }
}

/// The contract of every `deqp_nonfin_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_nonfin_", &[MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}

/// Mesa unrolls the static write loop and the dynamic read loop by the trip
/// count it guesses from `arr[4]`: one `ICMP_OR.s32.lt` against `ui_four`
/// and one `MUX.v2i16` per element. The element past the written ones is
/// the undef that `nir_opt_undef` makes fp16 NaN, FAU u6.w1 = `7e007e00`,
/// beside `30003000` (0.125 twice) of `coords * 0.5` folded.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "differs: the dynamic read loop is kept, Mesa unrolls it by its guessed trip count"
)]
fn tmp_float_static_dynread() {
    mali_ref::assert_matches("deqp_nonfin_tmp_float_static_dynread");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn tmp_vec3_static_dynread() {
    mali_ref::assert_matches("deqp_nonfin_tmp_vec3_static_dynread");
}

/// vec4 elements: the NaN pair is read by two `MUX.v2i16` (lanes xy, zw).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn tmp_vec4_dyn() {
    mali_ref::assert_matches("deqp_nonfin_tmp_vec4_dyn");
}

/// A mat3 column read at a dynamic index: FAU u6.w0 = `7e007e00`, u6.w1 0.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn matrix_mat3_dyn() {
    mali_ref::assert_matches("deqp_nonfin_matrix_mat3_dyn");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn matrix_mat4_static_dynread() {
    mali_ref::assert_matches("deqp_nonfin_matrix_mat4_static_dynread");
}

/// The NaN is the fragment shader's: the VS writes the varyings, the FS
/// sums them under `ICMP_OR.s32.lt` of `ui_four` (FAU u2.w0 = 16) with fp16
/// NaN u2.w1 = `7e007e00` for the unwritten one.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn varying_float_static_dynread() {
    mali_ref::assert_matches("deqp_nonfin_varying_float_static_dynread");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn varying_vec4_dyn() {
    mali_ref::assert_matches("deqp_nonfin_varying_vec4_dyn");
}
