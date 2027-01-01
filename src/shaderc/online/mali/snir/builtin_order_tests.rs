// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Built-ins with a body of several statements, and loops copied out of a
//! loop, held to Mesa 26.2.1's words for the G31 (`tools/mali/testdata/v7/<dir>/`, drawn by
//! tools/mali/texc_refs.py --dir <dir>). The bodies are made in the
//! translation that both architectures use (nir/from_ir/call.rs).
//!
//! `cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib builtin_order`

extern crate std;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::product_bifrost::compile_pair;
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::mali_codegen::Sources;
use crate::shaderc::online::store;

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;

/// Whether `code` is the hex text `want`, zeros after it aside.
fn same(code: &[u8], want: &str) -> bool {
    let hex: Vec<u8> = want.bytes().filter(u8::is_ascii_hexdigit).collect();
    let byte = |p: &[u8]| u8::from_str_radix(core::str::from_utf8(p).unwrap(), 16).unwrap();
    let want: Vec<u8> = hex.chunks(2).map(byte).collect();
    code.len() >= want.len() && code[..want.len()] == want[..] && code[want.len()..].iter().all(|&b| b == 0)
}

fn pairs_are_mesa_s(dir: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7").join(dir);
    let read = |n: &str, ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".vert").map(String::from))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut bad = String::new();
    for n in &names {
        let (vs, fs) = (read(n, "vert"), read(n, "frag"));
        let _k = store::test_keep();
        let mut buf = vec![0u8; 64 << 20];
        let arena = Arena::new(&mut buf);
        let src = Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        let p = match super::loop_cap::without(|| compile_pair(src, G31, &arena)) {
            Ok(p) => p,
            Err(e) => {
                bad += &format!("{n}: {e:?}\n");
                continue;
            }
        };
        /* none where the fragment shader reads no varying */
        let position = p.vs.secondary.map_or(p.vs.stage.code.len(), |s| s.0 as usize);
        let (position, varying) = p.vs.stage.code.split_at(position);
        for (code, what) in [(&p.fs.stage.code[..], "fs"), (position, "vs.position"), (varying, "vs.varying")] {
            if !same(code, &read(n, &format!("{what}.code"))) {
                bad += &format!("{n}: {what} is not Mesa's\n");
            }
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// A function that returns a swizzle, called as an argument of a built-in:
/// the variable of the call's value holds the lanes in their new order, and
/// the built-in reads them in place.
///
/// Revert check: keep the recorded argument's own lanes in `Emit::instr`
/// (nir/from_ir/user_calls.rs); the swizzle is then applied twice.
#[test]
fn a_built_in_reads_a_returned_swizzle_once() {
    pairs_are_mesa_s("call_lanes");
}

/// `refract` and `faceforward`, whose bodies have an `if`, in the first
/// statement of `main`: the statement goes on after the `if`.
///
/// Revert check: compare the two cursors in `same_place` (nir/from_ir/
/// mod.rs) as they are; most pairs are then refused or have other bytes.
#[test]
fn a_statement_goes_on_after_the_if_of_its_built_in() {
    pairs_are_mesa_s("builtin_if");
}

/// A matrix product as the first argument of `faceforward`, whose body has an
/// `if`: both branches return it. GLSL makes it in each branch; we make it
/// once ahead of them, which gives these programs the same words.
///
/// Revert check: make the product where it is first read (without
/// `held_products`, nir/from_ir/matrix.rs); one branch then reads what the
/// other has made.
#[test]
fn a_matrix_product_is_made_ahead_of_the_if_of_its_built_in() {
    pairs_are_mesa_s("product_if");
}

/// A constant argument with one value in every lane is a vector where the
/// built-in has no overload with a float there (`pow(v, vec3(2.2))`).
#[test]
fn a_vector_constant_of_one_value_is_read_as_a_vector() {
    pairs_are_mesa_s("builtin_konst");
}

/// A loop inside one whose iterations are copied out, with an empty block
/// before it: after a `discard`, or first in a branch.
///
/// Revert check: leave `map_block_before` (nir/clone.rs) out; the copied
/// loop's phis then name a block that does not lead to it, and the pairs of
/// one and two iterations fail.
#[test]
fn a_loop_copied_with_its_outer_loop_keeps_its_phis() {
    pairs_are_mesa_s("loop_copy");
}

/// The comparison in the body of `step` preserves infinities, so
/// `step(x, x + y)` stays a comparison of the sum.
#[test]
fn a_comparison_of_a_built_in_preserves_infinities() {
    pairs_are_mesa_s("builtin_cmp");
}

/// A function whose body starts with a loop, called first in the block of an
/// `if` or of an outer loop: what follows the call stays after the loop, also
/// where it reads what the loop wrote.
///
/// Revert check: compare with the place the body started at before its loop
/// moved it (nir/from_ir/user_calls.rs `call_body`); the statements after the
/// call are then in front of the loop.
#[test]
fn what_follows_a_call_that_starts_with_a_loop_stays_after_it() {
    pairs_are_mesa_s("call_first");
}

/// A function whose body starts with a loop, called where the block has no
/// instruction yet: an operand of `&&` or `||`, a side of `?:`, after an
/// `if`, first in a branch.
///
/// Revert check: `moved` (nir/from_ir/user_calls.rs) giving `top` back, and
/// the pairs are refused; `call_body` comparing `after` with `top` instead
/// of `at`, and the statements after a call whose body also ends with a loop
/// (`after_if`, `bounds`, `branch`) come out in front of it.
#[test]
fn a_call_that_starts_with_a_loop_keeps_its_place() {
    pairs_are_mesa_s("call_loop");
}

/// `m * u[i]`: the element is read for each term of the product, its index with
/// it where the index is a variable. In the `half_` pairs the element is 16
/// bits wide and the product 32 or 16.
///
/// Revert check: `half_vector` (nir/from_ir/matrix.rs) without
/// `LoadUniformIdx`, and the `half_` pairs are refused.
#[test]
fn a_product_reads_an_element_at_an_index_for_each_term() {
    pairs_are_mesa_s("matrix_index");
}

/// `distance`, `refract` and `faceforward` with a constant argument; a constant
/// `eta` goes through reassociate_constant.
#[test]
fn constant_arguments_of_the_geometric_built_ins() {
    pairs_are_mesa_s("builtin_konst_arg");
}

/// `refract` by a constant ratio, its value the coordinate of one of two
/// look-ups: in two lanes, in a `max`, and beside a `pow` or a `normalize`
/// that no coordinate reads.
#[test]
fn a_refract_by_a_constant_in_a_coordinate() {
    pairs_are_mesa_s("refract_look_up");
}
