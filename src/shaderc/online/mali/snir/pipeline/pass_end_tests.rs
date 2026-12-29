// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The end of a pass ([`Run::kept`]): what a pass that changed nothing
//! leaves of the arena and of the shader.

extern crate std;
use std::string::String;
use std::vec;

use super::super::{parse, print, Shader, Stage};
use super::{Run, Trace, R};
use crate::shaderc::online::arena::Arena;

const SHADER: &str = "decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)
               @store_deref (%0, %1) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

fn text(sh: &mut Shader) -> String {
    let mut s = String::new();
    print::print_shader(sh, &mut s).expect("prints");
    s
}

/// A pass without progress gives back all it allocated, in a guard, before
/// the first pack of the run and after it, and the shader stays.
#[test]
fn a_pass_without_progress_leaves_no_byte() {
    let mut buf = vec![0u8; 4 << 20];
    let a = Arena::new(&mut buf);
    let mut sh = parse::shader(&a, Stage::Vertex, SHADER);
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, 10);
    let want = text(&mut sh);
    fn check(sh: &Shader, _: &'static str) -> R<()> {
        sh.arena.alloc_filled(1000, 0xa5u8).expect("room");
        Ok(())
    }
    let work = |sh: &mut Shader, progress: bool| {
        sh.arena.alloc_filled(1000, 0xa5u8).expect("room");
        Ok(progress)
    };
    assert_eq!(run.pass(&mut sh, "a pass with progress", |sh| work(sh, true)), Ok(true));
    let packed = a.used();
    for _ in 0..3 {
        assert_eq!(run.pass(&mut sh, "a pass", |sh| work(sh, false)), Ok(false));
        assert_eq!(a.used(), packed);
        assert_eq!(run.guard(&mut sh, "a guard", check), Ok(false));
        assert_eq!(a.used(), packed);
    }
    assert_eq!(text(&mut sh), want);
}

/// A pass that says it changed nothing and made instructions is swept as one with
/// progress: those in no block go, once they are half of all
/// ([`Shader::sweep`]).
#[test]
fn instructions_made_without_progress_are_swept() {
    let mut buf = vec![0u8; 4 << 20];
    let a = Arena::new(&mut buf);
    let mut sh = parse::shader(&a, Stage::Vertex, SHADER);
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, 10);
    assert_eq!(run.pass(&mut sh, "a pass", |_| Ok(true)), Ok(true));
    let (want, n) = (text(&mut sh), sh.num_instrs());
    let made = run.pass(&mut sh, "a pass", |sh| {
        for _ in 0..n {
            sh.load_const_create(32, &[7])?;
        }
        Ok(false)
    });
    assert_eq!(made, Ok(false));
    assert_eq!((text(&mut sh), sh.num_instrs()), (want, n));
}
