// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! first part of tipmeasure-c1's contract F-CMPINT (plan #494, item
//! fix-c1-fcmpint-deadlane): `fragment_ops.interaction.basic_shader.91`
//! refused as `IntValue` in its fragment shader's own compile.
//!
//! Two forms stood in its way:
//!
//! - a compare of an integer's float with a varying's lane read as it is
//!   loaded, or with a varying's lane the link made a constant
//!   (`c == float(a)`). lower_precision lowers no compare one of whose
//!   operands is an integer's float, so Mesa compares the fp32 load, or the
//!   link's fp32 constant from the FAU, with `S32_TO_F32` of the integer
//!   (`nir_fs/instr_float.rs`);
//! - a reduction lane a constant decides (`iand(x, false)` of `vec4(c, o,
//!   c, n) == vec4(m, l, a, k)`) whose compare reads a varying's lane. The
//!   fold was refused, for Mesa's load stays as wide as the link left it
//!   (random.comparison_ops.fragment.27); it now folds where every varying
//!   lane the compare reads is read by another live instruction too, so
//!   the load is the same without it (`nir_fs/fs_bool.rs` `mask_op`,
//!   `lanes_read_twice`).
//!
//! basic_shader.91 then compiles; on the old walks its words differ from
//! Mesa's in the products that are the other two parts of the split (see
//! [`DIFFERS`]). The shader NIR path gives Mesa's words.
//!
//! The references are drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! <out> --instrument shim` (`--uniform-values`). `bs91` is the dEQP
//! program of the host run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-
//! da11eb6b/programs/08a634fda1921fc2`); `cvary` is the same with the
//! vertex shader's last `c = r - c` made `c = r - af`, so `c` is not a link
//! constant and the fragment shader's compile alone is the program's;
//! `rawcmp`, `linkcmp`, `deadlane` and `deadalone` are the forms alone.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcmpint_dead
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Every reference of this test.
const PREFIX: &str = "deqp_c1_fcmpdead_";

/// The references that compile byte-equal to Mesa's.
const LOWERED: &[&str] = &["rawcmp", "linkcmp", "deadlane"];

/// The references that compile and whose words on the old walks still
/// differ from Mesa's, first at:
///
/// - `bs91`: word 3, ours `FMA.v2f16 r3, 0x34000000.h11, r0.h00` (the
///   product `q * p` split per lane), Mesa's `FMA.v2f16 r0, u2.w1, r0^`;
///   then `d * gl_FragColor` with `d = vec4(b, -0.5, f, e)`, a constructor
///   of a computed lane, constants and a -0.0 lane, which Mesa builds as
///   `MKVEC.v2i16 r4, r4^.h0, u3.w1.h0` then `FMA.v2f16`. These are the
///   mixed-constructor products and the pairing-and-order parts of the
///   split, not this part.
/// - `cvary`: word 7, the same product (`FMA.v2f16 r3, 0x34000000.h11,
///   r2.h00` against Mesa's `FMA.v2f16 r2, u2.w1, r2^`).
const DIFFERS: &[&str] = &["bs91", "cvary"];

macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches(concat!("deqp_c1_fcmpdead_", $name));
            }
        )*
    };
}

pinned! {
    /// `if (c == float(a))`, `c` a varying: `S32_TO_F32` of the uniform,
    /// `FCMP_OR.f32.eq` with the fp32 load.
    raw_varying_compare => "rawcmp";
    /// The same, the vertex shader writing `c = 0.5`: the link's constant
    /// is the fp32 word in the FAU.
    link_constant_compare => "linkcmp";
    /// `vec2(c, 7) == vec2(float(a), 5.625)`, its second lane false: the
    /// `if` folds away, and `c` is still loaded for `int(c) == 1`.
    dead_lane_read_again => "deadlane";
}

/// The same dead lane with no other read of `c`: Mesa's load keeps the
/// lane the fold takes away, so the old walks' fold stays refused (as
/// tests/mali_controlflow2.rs `dropped_varying_lane`). The shader NIR path
/// is byte-equal.
#[test]
fn dead_lane_read_once_stays_a_gap() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("deqp_c1_fcmpdead_deadalone");
    } else {
        mali_ref::assert_gap_or_compiles_ref("deqp_c1_fcmpdead_deadalone", "control flow");
    }
}

/// The references of [`DIFFERS`] are byte-equal on the shader NIR path.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks' words differ; checked by contract")]
fn differs_of_the_old_walks() {
    for n in DIFFERS {
        mali_ref::assert_matches(&format!("{PREFIX}{n}"));
    }
}

/// basic_shader.91 and its non-constant `c` twin compile, and every
/// reference is byte-equal, compiles or is a gap.
#[test]
fn contract() {
    mali_ref::assert_contract(PREFIX, LOWERED, DIFFERS);
}
