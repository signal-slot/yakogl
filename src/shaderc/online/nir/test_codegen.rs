// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali code generator's table (`online::mali_codegen`) in this crate's
//! test binary, which has no code generator.
//!
//! `yakogl-shaderc` declares the table and the code generator's crate
//! (`yakogl-shaderc-mali`, mali/entry.rs) defines it. The front end reads
//! one entry of it while it lowers a shader: the C library of the constant
//! folds (`libm`), which is this crate's [`fold_libm`](super::nir::fold_libm).
//! So this table has that entry, the same functions as mali/entry.rs gives
//! it, and every other entry stops the test with the sentence below: a test
//! that compiles or links a shader for the Mali belongs to
//! `yakogl-shaderc-mali`.

use super::nir::fold_libm as c;
use yakogl_shaderc::shaderc::online::mali_codegen::{FoldLibm, MaliCodegen};

fn no_code_generator() -> ! {
    panic!(
        "yakogl-shaderc-nir's unit tests hold no Mali code generator: a test that compiles or links a shader belongs to yakogl-shaderc-mali (src/shaderc/online/mali/lib.rs)"
    )
}

/// The symbol `yakogl-shaderc` reads (`mali_codegen::codegen`).
#[no_mangle]
static yakogl_shaderc_mali_codegen: MaliCodegen = MaliCodegen {
    compile_linked_blocks: |_, _, _, _, _, _| no_code_generator(),
    compile_vs_for_reads: |_, _, _, _, _| no_code_generator(),
    vs_constants: |_, _| no_code_generator(),
    fs_constants: |_, _, _| no_code_generator(),
    compile_fs_for_vs: |_, _, _, _| no_code_generator(),
    compile_vs_mapped_blocks: |_, _, _, _, _, _| no_code_generator(),
    link: |_, _, _, _, _| no_code_generator(),
    fragment_reads: |_| no_code_generator(),
    program_reads: |_, _| no_code_generator(),
    reads_at_vertex_locations: |_, _, _, _| no_code_generator(),
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    compile_program_stage: |_, _, _, _, _| no_code_generator(),
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    awaits_program: |_| no_code_generator(),
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    compile_arch7_program: |_, _, _, _| no_code_generator(),
    libm: FoldLibm {
        expf: c::expf,
        logf: c::logf,
        exp2f: c::exp2f,
        log2f: c::log2f,
        sinf: c::sinf,
        cosf: c::cosf,
        asinf: c::asinf,
        acosf: c::acosf,
        atanf: c::atanf,
        powf: c::powf,
        atan2f: c::atan2f,
    },
};
