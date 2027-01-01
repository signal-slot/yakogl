// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vertex varying lane that is constant on only some paths, a nested `if`
//! choosing between a computed value and a constant, and that the fragment
//! shader does not read (plan #494 item nc-vconst-vary, tipmeasure-s3d
//! NC-VCONST-VARY). Mesa's link removes such a varying with its selects
//! (`remove_dead_varyings`), so the nested-`if` refusal of the vertex walk
//! (nir/walk.rs, the selects of an `if` under another) looks only at the
//! lanes the build stores. Before, the link's constant walk (no lane read)
//! refused the shader, no constant reached the fragment shader, and the
//! program's vertex shader was asked to store the constant lane `b`
//! (`VaryingNotFromAttribute`).
//!
//! References, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_vconstvary_<name> --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`), the sources verbatim
//! from the program set of tools/cts/deqp-es2-programs.sh:
//!
//! - `deqp_vconstvary_cc15`: `shaders.random.conditionals.combined.15`.
//!   `h` is `o + 4.0` or 1.0, unread; `b` (1.0) is folded into the
//!   fragment shader. The old walks' next refusal is the fragment shader's
//!   `f != 1.0` (a mediump uniform against the link's constant), which Mesa
//!   compiles as `FCMP_OR.v2f16.ne u2.w0.h00, 0x3C000000.h11`; the shader
//!   NIR path is byte-equal.
//! - `deqp_vconstvary_cc19`: `shaders.random.conditionals.combined.19`,
//!   byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vconst_varying::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
fn conditionals_combined_15_refuses_at_the_fragment_fne_of_a_uniform() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("deqp_vconstvary_cc15");
    } else {
        mali_ref::assert_gap_or_compiles_ref("deqp_vconstvary_cc15", "arithmetic other than");
    }
    let r = mali_ref::Reference::load("deqp_vconstvary_cc15");
    let route = mali_ref::route(&r.vs, &r.fs);
    assert!(route.vs.is_ok() && route.fs.is_ok(), "both shaders compile alone");
    if let Err(e) = &route.program {
        assert!(
            !e.log.contains("varying lane computed from no attribute"),
            "the unread varying lane is refused again: {}",
            e.log
        );
    }
}

#[test]
fn conditionals_combined_19() {
    mali_ref::assert_matches("deqp_vconstvary_cc19");
}
