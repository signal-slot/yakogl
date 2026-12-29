// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on a uniform
//! array read at a run-time index inside a built-in's argument
//! (`distance(v, u[i].xy)`), held to Mesa 26.2.1's words for the Mali-G310.
//!
//! The fixtures are in tests/fixtures/mali_snir_argument_index/, each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_argument_index/<name> --instrument shim`.
use crate::mali_ref;

use std::path::Path;

/// Every program of the fixtures is taken by the shader NIR path, and is
/// Mesa's in every region: in either stage and precision, the index a
/// uniform, a sum, an attribute or a varying, or a loop's counter. A walk
/// that leaves the index out makes it after its reader, and the array is
/// read at an undefined element.
#[test]
fn an_index_inside_a_built_in_s_argument_is_evaluated_with_it() {
    let _one = yakogl::shaderc::online::store::test_lock();
    use yakogl::shaderc::online::mali::snir::product;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_argument_index");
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
            json: read("expect.json"),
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
