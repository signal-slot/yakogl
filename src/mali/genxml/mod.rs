// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#![cfg_attr(not(test), no_std)]
//! The Mali descriptors, packed: the Mali-G610's (Valhall, arch 10:
//! descriptors and command-stream instructions) and the Mali-G31's (Bifrost,
//! arch 7: descriptors and jobs). The crate `yakogl-mali-genxml`, which the
//! library re-exports as `yakogl::mali::genxml` in a `gpu-mali` build.
//!
//! | module | what it is |
//! | --- | --- |
//! | [`v10`] | GENERATED from Mesa's v10.xml by tools/mali/gen_pack_rs.py |
//! | [`v7`] | GENERATED from Mesa's v7.xml by tools/mali/gen_pack_rs.py |
//! | [`shared`] | GENERATED: what v7.xml and v10.xml state identically, once; both re-export it |
//! | [`pack`] | the bit packer the generated code calls, and its refusals |
//!
//! The tests compare every struct with Mesa's own packers on the same values
//! (`mesa_tests`, over the generated `v10_cases` and `v7_cases`), pin each refusal and its
//! message (`tests`). The test that packs descriptors decoded from a board
//! trace back to the trace's bytes reads the library's trace decoder, so it
//! is the library's (src/mali/genxml_board_tests.rs).

pub mod pack;
pub mod shared;
pub mod v10;
pub mod v7;

#[cfg(test)]
mod mesa_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod v10_cases;
#[cfg(test)]
mod v7_cases;

/// The repository's root, which the tests read the vendored v10.xml and run
/// the generator from: this crate is its src/mali/genxml/.
#[cfg(test)]
fn repo_root() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors().nth(3).expect("src/mali/genxml has three parents").to_path_buf()
}
