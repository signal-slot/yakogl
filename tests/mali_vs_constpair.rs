// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn probe() {
    let dir = std::env::var("PROBE_DIR").unwrap();
    let list = std::env::var("PROBE_LIST").unwrap();
    for l in std::fs::read_to_string(list).unwrap().lines() {
        let (id, case) = l.split_once('\t').unwrap();
        let vs = std::fs::read_to_string(format!("{dir}/{id}.vert")).unwrap();
        let fs = std::fs::read_to_string(format!("{dir}/{id}.frag")).unwrap();
        match mali_ref::compile_pair(&vs, &fs) {
            Ok(_) => println!("OK\t{case}"),
            Err(e) => println!("REFUSED\t{case}\t{e}"),
        }
    }
}
