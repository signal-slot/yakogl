// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which passes a loop leaves out ([`Settled`]).

extern crate std;
use std::cell::RefCell;
use std::vec;
use std::vec::Vec;

use super::super::{parse, Shader, Stage};
use super::{Run, Settled, Trace};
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

/// The runs of the passes `script` names in a loop's order, each with its
/// options and the progress it makes, and the answers the loop got.
fn runs(script: &[(&'static str, u8, bool)]) -> (Vec<usize>, Vec<bool>) {
    let mut buf = vec![0u8; 4 << 20];
    let a = Arena::new(&mut buf);
    let mut sh = parse::shader(&a, Stage::Vertex, SHADER);
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, 10);
    let (mut settled, ran) = (Settled::default(), RefCell::new(Vec::new()));
    let answers = script
        .iter()
        .enumerate()
        .map(|(i, &(name, options, progress))| {
            let f = |_: &mut Shader| {
                ran.borrow_mut().push(i);
                Ok(progress)
            };
            settled.pass_with(&mut run, &mut sh, name, options, f).expect("no refusal")
        })
        .collect();
    (ran.into_inner(), answers)
}

/// A pass is left out only after a run of its own without progress, with
/// the same options, and none of any pass with progress since. A build with
/// debug assertions makes the run all the same.
#[test]
fn a_settled_pass_is_left_out_until_there_is_progress() {
    let script = [
        ("a", 0, false),
        ("b", 0, true), /* a is open again, and b, which made it */
        ("a", 0, false),
        ("b", 0, false),
        ("a", 1, false), /* other options: another pass */
        ("a", 0, false), /* left out */
        ("b", 0, false), /* left out */
        ("c", 0, true),
        ("a", 0, false),
        ("b", 0, false),
    ];
    let (ran, answers) = runs(&script);
    assert_eq!(answers, script.map(|(_, _, p)| p));
    let left_out: &[usize] = if cfg!(debug_assertions) { &[] } else { &[5, 6] };
    assert_eq!(ran, (0..script.len()).filter(|i| !left_out.contains(i)).collect::<Vec<_>>());
}

/// The run left out is checked where debug assertions are on.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "a made progress on a shader it had found nothing in")]
fn a_settled_pass_that_finds_something_is_a_bug() {
    runs(&[("a", 0, false), ("a", 0, true)]);
}

/// More passes than a loop has places for: the ones past them always run.
#[test]
fn a_pass_past_the_last_place_runs() {
    let names: Vec<&'static str> =
        (0..Settled::MOST + 1).map(|i| &*std::boxed::Box::leak(std::format!("p{i}").into_boxed_str())).collect();
    let round = names.iter().map(|&n| (n, 0, false));
    let (ran, _) = runs(&round.clone().chain(round).collect::<Vec<_>>());
    assert_eq!(ran.last(), Some(&(2 * Settled::MOST + 1)));
}
