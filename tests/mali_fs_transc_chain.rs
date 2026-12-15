// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 `functional.flush_finish.{finish,finish_wait,flush,
//! flush_wait,wait}` on the Mali online compiler: their one program's
//! fragment shader is a chain of fp32 transcendentals,
//!
//! ```glsl
//! highp vec4 color = v_coord;   // a mediump varying
//! for (int i = 0; i < 10; i++)
//!     color = sin(color);
//! gl_FragColor = color;
//! ```
//!
//! Unrolled it is `sin(sin(..sin(v_coord)..))`: the first `sin` reads the
//! varying's lane, the nine after it a computed fp32 value. The default
//! path (no `mali-shader-nir`) refused the second as
//! `MaliError::Arithmetic` (the OK3572-C slice
//! tools/cts/log/2026-12-14-ok3572-gles2-S1a-02d37ba7/: "Compile failed at
//! es2fFlushFinishTests.cpp:201"; issue #28397).
//!
//! nir_fs.rs `walk_instr`'s `sin` / `cos` / `log2` arm: lower_precision leaves every `sin` at fp32 (its operand is the highp
//! local), so a mediump varying's lane a highp local took
//! (`Fs::hp_root`) or fp32 arithmetic of that island is the operand of
//! an fp32 `sin` / `cos`, the kernel on the value itself; the colour
//! narrows each lane where it takes it (`FADD.f32 rN.h0, rN^, 0x0.neg`).
//! `log2` keeps its refusal: the walk has no reference of a lone fp32
//! `log2` (nir_fs.rs `walk`'s `lone_log`).
//!
//! The fixture is `tools/mali/testdata/deqp_flush_finish.{vert,frag}`, its
//! Mesa 26.2.1 reference `deqp_flush_finish.expect.json`
//! (`tools/mali/deqp_ref.sh`, the drm-shim instrument, drawn again for this
//! test: its words, FAU words and `.nir.sha` are those of the older
//! `deqp_arith_other_fsin_fs_none`, the same pair); every region is
//! byte-compared. The same arm lifted the highp `sin` / `cos` / `tan`
//! references of tests/mali_deqp_arith.rs, mali_deqp_highpfs.rs and
//! mali_deqp_mixres.rs, byte-equal there.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_transc_chain
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The flush_finish pair compiles, links and is Mesa's words.
#[test]
fn flush_finish_matches_mesa() {
    mali_ref::assert_matches("deqp_flush_finish");
}
