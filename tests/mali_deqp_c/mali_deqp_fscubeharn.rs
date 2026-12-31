// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_fscubeharn_*` (plan #435, items
//! fscubeharn-refs and fscubeharn-lower): the cube-harness fragment colour
//! pair of the T6 GLES2 not-pass cases, refused where `vectorise`'s colour
//! pair match ends (`MaliError::ColourForm`). The pairs are verbatim from
//! the `.qpa` of `tools/mali/deqp-host-measure.sh` at VK-GL-CTS 93bca01
//! (`tools/mali/testdata/deqp_shapes/fscubeharn_*`); every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's
//! G610 drm-shim). `tests/mali_ref` does the compare.
//!
//! The shader NIR path (`cfg(mali_snir)`, the default build) compiles them
//! (tests/mali_snir/cubeharn.rs holds its words), so no refusal is pinned
//! there. What follows is the old fragment walk's: it lowers `rtex86` to
//! Mesa's words and no other one. The owner's rule of 2026-12-20 (issue
//! #11251) sends a new shape to the shader NIR path
//! (`src/shaderc/online/mali/snir/`), and Mesa's words for the eight
//! uniform_api shapes are not a colour pair away from ours: Mesa folds the
//! whole `compare_float` product into one chain of `FMAX.v2f16` of
//! `|texel - k|`, one `FCMP_OR.v2f16.lt` and one `MUX` of `v_vtxOut`, where
//! the walk keeps a compare and a select per `compare_vecN` (measured with
//! the colour pair `vec2(result, 1.0)` admitted: uapi51 66 words against
//! Mesa's 49, the struct shapes then refused at the look-up beside a cube
//! look-up). Each refused reference is pinned in [`REFUSED`] with its whole
//! `MaliError` message (`mali_ref::refusal_change` prints a refusal that
//! moves, or a compile with its verdict against the reference).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_fscubeharn::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Every reference, without the `deqp_fscubeharn_` prefix.
const NAMES: &[&str] = &[
    "rtex139",
    "rtex24",
    "rtex86",
    "sbasic_both",
    "sbasic_frag",
    "snest_both",
    "snest_frag",
    "ssia_both",
    "ssia_frag",
    "uapi48",
    "uapi51",
];

/// Each reference the old walks refuse, with its whole `MaliError` message.
#[cfg(not(mali_snir))]
const REFUSED: &[(&str, &str)] = &[
    /* random.texture.*: a constant before a negated lane (`6 - i` of the
     * first colour), the colour of a cube look-up beside texture2DProj */
    ("rtex139", TEXT_COLOUR),
    /* `vec4(1, 1, e, int)`: a varying's lane before an `I2f` lane */
    ("rtex24", TEXT_COLOUR),
    /* uniform_api: `vec4(result, result, result, 1.0)`, `result` the
     * `Bcsel` of the compare chain beside the constant 1.0 */
    ("sbasic_both", TEXT_COLOUR),
    ("sbasic_frag", TEXT_COLOUR),
    ("snest_both", TEXT_COLOUR),
    ("snest_frag", TEXT_COLOUR),
    ("ssia_both", TEXT_COLOUR),
    ("ssia_frag", TEXT_COLOUR),
    ("uapi48", TEXT_COLOUR),
    ("uapi51", TEXT_COLOUR),
];

#[cfg(not(mali_snir))]
const TEXT_COLOUR: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fscubeharn_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// Every `deqp_fscubeharn_*` reference has an outcome here, its trace is
/// its own and its pair is the `deqp_shapes/fscubeharn_*` pair; on the old
/// walks each of [`REFUSED`] is refused with its text.
#[test]
fn refusals_pinned() {
    let mut listed = NAMES.to_vec();
    listed.sort_unstable();
    assert_eq!(on_disk(), listed, "a deqp_fscubeharn_* reference has no outcome here");
    let mut bad = Vec::new();
    for name in &listed {
        let r = mali_ref::Reference::load(&format!("deqp_fscubeharn_{name}"));
        if !r.json.contains(&format!("\"trace\": \"deqp_fscubeharn_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fscubeharn_{name}.trace"));
        }
        for (src, ext) in [(&r.vs, "vert"), (&r.fs, "frag")] {
            let p = format!("tools/mali/testdata/deqp_shapes/fscubeharn_{name}.{ext}");
            match std::fs::read_to_string(&p) {
                Ok(s) if s == *src => {}
                Ok(_) => bad.push(format!("{name}: {p} is not the reference's {ext}")),
                Err(e) => bad.push(format!("{p}: {e}")),
            }
        }
    }
    #[cfg(not(mali_snir))]
    for (name, text) in REFUSED {
        bad.extend(mali_ref::refusal_change(&format!("deqp_fscubeharn_{name}"), text));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
