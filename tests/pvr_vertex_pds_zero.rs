// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: the vertex PDS generator (`pvr_pds_render_vertex_program_ids_base`,
//! driver/src/pvr_pds_render_gen.c) zeroes only what Mesa's generator reads:
//! the fields before the streams, the streams the draw uses, and the words
//! of the two segments. It zeroed the whole program struct (32 stream
//! slots, about 14 KB) and its 2 KB staging at every draw that generated
//! one (issue #29264). tests/pvr_vertex_pds_zero.c counts the bytes and
//! checks that the words are the same whatever the stack held before.
//!
//! Revert check: zero `sizeof(program)` and `sizeof(staging)` again and
//! the zeroed bytes are 15,968 for one stream and for two, not 588 and
//! 1,068.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr --test pvr_vertex_pds_zero
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    not(feature = "no-shader-table"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

#[test]
fn the_vertex_program_zeroes_only_what_the_generator_reads() {
    let root = env!("CARGO_MANIFEST_DIR");
    let drv = "driver";
    let mesa = "third_party/mesa-26.2.1";
    let imagination = format!("{mesa}/src/imagination");
    let dirs = [
        format!("{drv}/src"),
        format!("{drv}/compat"),
        format!("{drv}/src/pvr/generated"),
        format!("{mesa}/include"),
        format!("{mesa}/src"),
        imagination.clone(),
        format!("{imagination}/include"),
        format!("{imagination}/common"),
        format!("{imagination}/vulkan"),
        format!("{imagination}/vulkan/pds"),
        format!("{imagination}/vulkan/pds/pvr_pds_programs"),
    ];
    let dir = std::env::temp_dir().join(format!("yakogl-vtxzero-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("vtx_zero");
    /* every memset goes to the test's counter; no fortify wrappers, which
     * would define memset inline under the new name */
    let cc = std::process::Command::new("cc")
        .args(["-std=c11", "-O1", "-U_FORTIFY_SOURCE", "-D_FORTIFY_SOURCE=0", "-Dmemset=count_memset"])
        .args(dirs.iter().map(|d| format!("-I{root}/{d}")))
        .arg(format!("{root}/tests/pvr_vertex_pds_zero.c"))
        .arg(format!("{root}/{drv}/src/pvr_pds_render_gen.c"))
        .arg(format!("{root}/{drv}/compat/pvr_mesa_pds.c"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("cc");
    assert!(cc.status.success(), "{}", String::from_utf8_lossy(&cc.stderr));
    let out = std::process::Command::new(&exe).output().expect("vtx_zero");
    let _ = std::fs::remove_dir_all(&dir);
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(out.status.success(), "{line}");
    let field = |k: &str| -> Vec<usize> {
        let v = line.split(' ').find_map(|f| f.strip_prefix(k)).expect(&line);
        v.split(',').map(|n| n.parse().unwrap()).collect()
    };
    assert_eq!(field("zeroed="), field("expect="), "{line}");
    assert!(line.ends_with(" same=1"), "the words depend on what was not zeroed: {line}");
}
