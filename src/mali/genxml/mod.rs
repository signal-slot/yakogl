// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#![cfg_attr(not(test), no_std)]
//! The Mali-G610's descriptors and command-stream instructions, packed: the
//! crate `yakogl-mali-genxml`, which the library re-exports as
//! `yakogl::mali::genxml` in a `gpu-mali` build.
//!
//! | module | what it is |
//! | --- | --- |
//! | [`v10`] | GENERATED from Mesa's v10.xml by tools/mali/gen_pack_rs.py |
//! | [`pack`] | the bit packer the generated code calls, and its refusals |
//!
//! The tests compare every struct with Mesa's own packers on the same values
//! (`mesa_tests`, over the generated `v10_cases`), pin each refusal and its
//! message (`tests`). The test that packs descriptors decoded from a board
//! trace back to the trace's bytes reads the library's trace decoder, so it
//! is the library's (src/mali/genxml_board_tests.rs).

pub mod pack;
pub mod v10;

#[cfg(test)]
mod mesa_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod v10_cases;

/// The repository's root, which the tests read the vendored v10.xml and run
/// the generator from: this crate is its src/mali/genxml/.
#[cfg(test)]
fn repo_root() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors().nth(3).expect("src/mali/genxml has three parents").to_path_buf()
}
