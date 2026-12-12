// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_dead_cf.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir_opt_dead_cf.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_dead_cf` on the shapes the pipeline gives it.

extern crate std;
use super::super::opt_dead_cf;
use super::super::{parse, Builder, NirIntrinsic, NirOp, Stage};
use super::guards_tests::with_shader;

/// An `if` with nothing in it that has an effect goes
/// (`node_is_dead`, nir_opt_dead_cf.c:160-260): the blocks around it
/// become one.
#[test]
fn an_if_without_effect_goes() {
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let o = b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 1, 32, &[], &[]).unwrap();
        let z = b.imm(32, 0).unwrap();
        let c = b.alu(NirOp::Ine, &[o.into(), z.into()]).unwrap();
        let nif = b.push_if(c).unwrap();
        b.pop_if(nif);
        assert_eq!(opt_dead_cf::opt_dead_cf(sh), Ok(true));
        assert!(sh.one_block("test").is_ok());
    });
}

/// An `if` of a constant becomes the side it takes, the blocks before
/// and after it one block (the IDVS variant's `nir_opt_dead_cf`,
/// algfold_189_half).
#[test]
fn a_constant_if_becomes_its_side() {
    const BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = load_const (0xffffffff = -nan = -1 = 4294967295)
               // succs: b1 b2
    if %1 (0xffffffff) {
        block b1:  // preds: b0
        32    %2 = @load_idvs_output_buf_index_pan
        32    %3 = iadd %2, %0 (0x1)
                   // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %4 = load_const (0x00000002 = 0.000000)
               // succs: b4
    block b4:
}
";
    const AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = load_const (0xffffffff = -nan = -1 = 4294967295)
    32    %2 = @load_idvs_output_buf_index_pan
    32    %3 = iadd %2, %0 (0x1)
    32    %4 = load_const (0x00000002 = 0.000000)
               // succs: b1
    block b1:
}
";
    parse::check(Stage::Vertex, BEFORE, Some(AFTER), &mut opt_dead_cf::opt_dead_cf);
}
