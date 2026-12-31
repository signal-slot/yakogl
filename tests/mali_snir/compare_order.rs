// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on comparisons
//! in an `if`'s condition whose operands are 32-bit reads of 16-bit
//! variables (`int(n) > int(m)`), held to Mesa 26.2.1's words for the
//! Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/compare_order/, beside Mesa's
//! words for the G31, which product_bifrost_tests.rs reads; the G310's
//! references are in tools/mali/testdata/g310/compare_order/, each drawn
//! with `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument
//! shim`.
use crate::mali_ref;

use std::path::Path;

/// Every program of `dir` is taken by the shader NIR path, and is Mesa's in
/// every region, a kept loop's pass counter left out
/// (`mali_ref::differences_but_cap`).
pub(crate) fn programs_are_mesa_s(dir: &str) {
    use yakogl::shaderc::online::mali::snir::product;
    /* the compiler's scratch and record cache are process-wide */
    let _one = yakogl::shaderc::online::store::test_lock();
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let (g310, dir) = (testdata.join("g310").join(dir), testdata.join("v7").join(dir));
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
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences_members_but_cap(&r, &pair, true);
                if !d.is_empty() {
                    bad += &format!("{name}: {}\n", d.join("\n"));
                }
            }
            Err(e) => bad += &format!("{name}: {e}\n"),
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// `v.x > texture2D(s, ua[n].zy).x`: the look-up is a statement ahead of the
/// comparison, and so is the load of its index (issue #36030; the programs
/// of testdata/g310/look_up_index).
#[test]
fn a_look_up_beside_a_comparison_keeps_its_index() {
    programs_are_mesa_s("look_up_index");
}

/// The same with the look-ups of GLSL ES 3.00.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_look_up_of_es3_beside_a_comparison_keeps_its_index() {
    programs_are_mesa_s("look_up_index_es3");
}

/// `v.x > u[n]` of a 16-bit array and a 32-bit `v`: the element's 32-bit
/// temporary is assigned ahead of the comparison, its index with it.
#[test]
fn an_index_goes_with_the_element_into_its_temporary() {
    programs_are_mesa_s("index_lowerp");
}

/// GLSL's operand order of `a > b` and `a <= b` is `b`, `a`, and the
/// 32-bit temporaries of the operands are assigned in it, each before it is
/// read: `int(n) > int(m)` compared `n` with an undefined value.
#[test]
fn the_operands_of_a_comparison_keep_their_temporaries() {
    programs_are_mesa_s("compare_order");
}
