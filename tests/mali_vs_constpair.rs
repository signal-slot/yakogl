// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn probe() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let n = e.unwrap().file_name().into_string().unwrap();
        n.strip_suffix(".expect.json").map(str::to_string)
    }).filter(|n| dir.join(format!("{n}.vert")).exists() && dir.join(format!("{n}.frag")).exists()).collect();
    names.sort();
    for n in names {
        let r = std::panic::catch_unwind(|| {
            let r = mali_ref::Reference::load(&n);
            match mali_ref::compile_pair(&r.vs, &r.fs) {
                Ok(p) => format!("OK {}", p.digest()),
                Err(e) => format!("REFUSED {e}"),
            }
        }).unwrap_or_else(|_| "PANIC".to_string());
        println!("SWEEP\t{n}\t{r}");
    }
}
