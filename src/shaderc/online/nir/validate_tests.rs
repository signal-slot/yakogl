// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! validate.rs finds a value read before it is computed, and takes the
//! reads that only look like it.

use super::validate::read_before_computed;
use super::{AluSrc, Builder, Cursor, JumpKind, NirOp, Shader, Stage};
use crate::shaderc::online::arena::Arena;

fn with(f: impl FnOnce(&mut Shader)) -> Option<String> {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    f(&mut sh);
    sh.index_ssa_defs();
    read_before_computed(&sh)
}

fn at_end<'s, 'r, 'a>(sh: &'s mut Shader<'r, 'a>) -> Builder<'s, 'r, 'a> {
    let end = sh.after_impl();
    Builder::at(sh, end)
}

#[test]
fn a_value_moved_below_its_reader_is_found() {
    let shader = |moved: bool| {
        with(|sh| {
            let mut b = at_end(sh);
            let x = b.imm_f32(1.0).unwrap();
            let y = b.alu(NirOp::Fneg, &[AluSrc::from(x)]).unwrap();
            if moved {
                let (x, y) = (sh.def(x).instr, sh.def(y).instr);
                assert!(sh.instr_move(Cursor::AfterInstr(y), x).unwrap());
            }
        })
    };
    assert_eq!(shader(false), None);
    assert!(shader(true).is_some());
}

/// The check a product build makes (order.rs) finds the same, for an
/// operand and for an `if`'s condition.
#[test]
fn a_value_moved_below_its_reader_is_out_of_order() {
    let ordered = |moved: bool, condition: bool| {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let mut b = at_end(&mut sh);
        let x = b.imm(1, 1).unwrap();
        if condition {
            let nif = b.push_if(x).unwrap();
            let y = b.imm_f32(1.0).unwrap();
            b.pop_if(nif);
            if moved {
                let (x, y) = (sh.def(x).instr, sh.def(y).instr);
                assert!(sh.instr_move(Cursor::AfterInstr(y), x).unwrap());
            }
        } else {
            let y = b.alu(NirOp::Inot, &[AluSrc::from(x)]).unwrap();
            if moved {
                let (x, y) = (sh.def(x).instr, sh.def(y).instr);
                assert!(sh.instr_move(Cursor::AfterInstr(y), x).unwrap());
            }
        }
        sh.computed_in_order()
    };
    for condition in [false, true] {
        assert!(ordered(false, condition));
        assert!(!ordered(true, condition));
    }
}

/// The order check (order.rs) keeps another pass's mark in `pass_flags`
/// (lower_vars_to_ssa.rs's pieces), and neither that mark nor a stale bit of
/// its own stands for an instruction it has passed.
#[test]
fn the_order_check_keeps_the_marks_of_other_passes() {
    for marks in [0x80u8, 0x81] {
        for moved in [false, true] {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
            let mut b = at_end(&mut sh);
            let x = b.imm_f32(1.0).unwrap();
            let y = b.alu(NirOp::Fneg, &[AluSrc::from(x)]).unwrap();
            let (x, y) = (sh.def(x).instr, sh.def(y).instr);
            if moved {
                assert!(sh.instr_move(Cursor::AfterInstr(y), x).unwrap());
            }
            sh.instr_mut(x).pass_flags = marks;
            sh.instr_mut(y).pass_flags = marks;
            assert_eq!(sh.computed_in_order(), !moved);
            assert_eq!(sh.instr(x).pass_flags, 0x80);
            assert_eq!(sh.instr(y).pass_flags, 0x80);
        }
    }
}

/// A temporary's store moved below its read (order.rs); a variable of the
/// source can be stored after a read.
#[test]
fn a_temporary_read_ahead_of_its_store_is_out_of_order() {
    let ordered = |moved: bool, declared: bool| {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let t = super::tests::var(&mut sh, super::mode::FUNCTION_TEMP, 1, 1, "tmp");
        let mut b = at_end(&mut sh);
        let x = b.imm_f32(1.0).unwrap();
        let d = b.deref_var(t).unwrap();
        let d = sh.def_instr(d);
        let mut b = at_end(&mut sh);
        super::deref::build_store(&mut b, d, x, 1).unwrap();
        let end = b.cursor;
        let read = super::deref::build_load(&mut b, d).unwrap();
        if moved {
            let Cursor::AfterInstr(store) = end else { panic!("no store") };
            let read = sh.def_instr(read);
            assert!(sh.instr_move(Cursor::AfterInstr(read), store).unwrap());
        }
        sh.temporaries_in_order(|name| declared && name == "tmp").unwrap()
    };
    assert!(ordered(false, false));
    assert!(!ordered(true, false));
    assert!(ordered(true, true));
}

/// A temporary stored again after a read is in order (a loop's flag), a lane
/// stored for the first time after it is not.
#[test]
fn a_second_store_of_a_temporary_is_in_order() {
    let ordered = |second: u32| {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let t = super::tests::var(&mut sh, super::mode::FUNCTION_TEMP, 2, 1, "tmp");
        let mut b = at_end(&mut sh);
        let x = b.imm_f32(1.0).unwrap();
        let x = b.alu(NirOp::Vec2, &[x.into(), x.into()]).unwrap();
        let d = b.deref_var(t).unwrap();
        let d = sh.def_instr(d);
        let mut b = at_end(&mut sh);
        super::deref::build_store(&mut b, d, x, 1).unwrap();
        super::deref::build_load(&mut b, d).unwrap();
        super::deref::build_store(&mut b, d, x, second).unwrap();
        sh.temporaries_in_order(|_| false).unwrap()
    };
    assert!(ordered(1));
    assert!(!ordered(2));
}

/// A value of one side of an `if`, read after it: not computed when the
/// other side ran, unless that side left the loop.
#[test]
fn a_value_of_one_side_is_found_unless_the_other_side_leaves() {
    let shader = |leaves: bool| {
        with(|sh| {
            let mut b = at_end(sh);
            let lp = b.push_loop().unwrap();
            let c = b.imm(1, 1).unwrap();
            let nif = b.push_if(c).unwrap();
            let x = b.imm_f32(1.0).unwrap();
            b.push_else(nif);
            if leaves {
                b.jump(JumpKind::Break).unwrap();
            }
            b.pop_if(nif);
            b.alu(NirOp::Fneg, &[AluSrc::from(x)]).unwrap();
            b.jump(JumpKind::Break).unwrap();
            b.pop_loop(lp);
        })
    };
    assert_eq!(shader(true), None);
    assert!(shader(false).is_some());
}

/// An `if`'s condition is read in the block before it.
#[test]
fn a_condition_computed_inside_its_if_is_found() {
    let shader = |inside: bool| {
        with(|sh| {
            let mut b = at_end(sh);
            let c = b.imm(1, 1).unwrap();
            let nif = b.push_if(c).unwrap();
            let x = b.imm_f32(1.0).unwrap();
            b.pop_if(nif);
            if inside {
                let (c, x) = (sh.def(c).instr, sh.def(x).instr);
                assert!(sh.instr_move(Cursor::AfterInstr(x), c).unwrap());
            }
        })
    };
    assert_eq!(shader(false), None);
    assert!(shader(true).is_some());
}
