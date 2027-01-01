// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on built-ins
//! whose body is several statements, and on loops copied out of a loop,
//! held to Mesa 26.2.1's words for the
//! Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/, beside Mesa's words for the
//! G31 of them, which src/shaderc/online/mali/snir/builtin_order_tests.rs
//! reads. Their references for the G310 are in tools/mali/testdata/g310/, as
//! a directory of v7/ holds what texc_refs.py draws and no more
//! (tools/gate/rows/mali-texc-refs-v7.sh). Each `expect.json` is drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`.
use crate::mali_ref;

use std::path::Path;

/// Every program of `dir` is taken by the shader NIR path, and is Mesa's in
/// every region without the pass counter the product adds to a loop
/// (snir/loop_cap.rs).
fn programs_are_mesa_s(dir: &str) {
    use yakogl::shaderc::online::mali::snir::{loop_cap, product};
    /* the compiler's scratch and record cache are process-wide */
    let _one = yakogl::shaderc::online::store::test_lock();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let (g310, dir) = (data.join("g310").join(dir), data.join("v7").join(dir));
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().unwrap().strip_suffix(".vert").map(String::from))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut bad = String::new();
    for name in names {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).unwrap();
        let r = mali_ref::Reference {
            name: name.clone(),
            vs: read("vert"),
            fs: read("frag"),
            json: std::fs::read_to_string(g310.join(format!("{name}.expect.json"))).unwrap(),
            uniform_values: true,
        };
        {
            let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
            let mut buf = vec![0u8; 16 << 20];
            let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
            let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
            if let Err(e) = product::compile_program(src, &a) {
                bad += &format!("{name}: {e:?}\n");
                continue;
            }
        }
        match loop_cap::without(|| mali_ref::compile_pair(&r.vs, &r.fs)) {
            Ok(pair) => {
                let d = mali_ref::differences_members(&r, &pair, true);
                if !d.is_empty() {
                    bad += &format!("{name}: {}\n", d.join("\n"));
                }
            }
            Err(e) => bad += &format!("{name}: {e}\n"),
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// A function that returns a swizzle, called as an argument of a built-in:
/// the variable of the call's value holds the lanes in their new order, and
/// the built-in reads them in place.
#[test]
fn a_built_in_reads_a_returned_swizzle_once() {
    programs_are_mesa_s("call_lanes");
}

/// `refract` and `faceforward` in the first statement of `main`, in the
/// condition of its first `if`, as an argument, and (as before) in a
/// branch: the statement goes on after the `if` of their body. Out of
/// place, `normalize(refract(..))` was a constant NaN.
#[test]
fn a_statement_goes_on_after_the_if_of_its_built_in() {
    programs_are_mesa_s("builtin_if");
}

/// `faceforward(m * v, i, nref)`: the product is made ahead of the `if`.
#[test]
fn a_matrix_product_is_made_ahead_of_the_if_of_its_built_in() {
    programs_are_mesa_s("product_if");
}

/// A constant argument with one value in every lane is a vector where the
/// built-in has no overload with a float there (`pow(v, vec3(2.2))`).
#[test]
fn a_vector_constant_of_one_value_is_read_as_a_vector() {
    programs_are_mesa_s("builtin_konst");
}

/// One, two and three iterations of a loop with an inner loop, which has an
/// empty block before it: after a `discard`, or first in a branch.
#[test]
fn a_loop_copied_with_its_outer_loop_keeps_its_phis() {
    programs_are_mesa_s("loop_copy");
}

/// `step(x, x + y)` compares the sum: for `x = 1.0` and `y = -1e-9` the sum
/// is 1.0 and the step 1.0, which `y >= 0.0` is not.
#[test]
fn a_comparison_of_a_built_in_preserves_infinities() {
    programs_are_mesa_s("builtin_cmp");
}

/// A function whose body starts with a loop, called first in the block of an
/// `if` or of an outer loop: what follows the call stays after the loop, also
/// where it reads what the loop wrote.
#[test]
fn what_follows_a_call_that_starts_with_a_loop_stays_after_it() {
    programs_are_mesa_s("call_first");
}

/// A function whose body starts with a loop, called where the block has no
/// instruction yet: an operand of `&&` or `||`, a side of `?:`, after an
/// `if`, first in a branch. In the last two the body ends with a loop as well
/// and statements follow the call.
#[test]
fn a_call_that_starts_with_a_loop_keeps_its_place() {
    programs_are_mesa_s("call_loop");
}

/// `m * u[i]`: the element is read for each term of the product, its index with
/// it where the index is a variable. In the `half_` pairs the element is 16
/// bits wide and the product 32 or 16.
///
/// Revert check: `half_vector` (nir/from_ir/matrix.rs) without
/// `LoadUniformIdx`, and the `half_` pairs are refused.
#[test]
fn a_product_reads_an_element_at_an_index_for_each_term() {
    programs_are_mesa_s("matrix_index");
}

/// `distance`, `refract` and `faceforward` with a constant argument; a constant
/// `eta` goes through reassociate_constant.
#[test]
fn constant_arguments_of_the_geometric_built_ins() {
    programs_are_mesa_s("builtin_konst_arg");
}

/// `refract` by a constant ratio, its value the coordinate of one of two
/// look-ups: in two lanes, in a `max`, and beside a `pow` or a `normalize`
/// that no coordinate reads.
#[test]
fn a_refract_by_a_constant_in_a_coordinate() {
    programs_are_mesa_s("refract_look_up");
}
