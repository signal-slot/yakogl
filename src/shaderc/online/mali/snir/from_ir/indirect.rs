// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Indirect access (#25321): what the run-time index of aggregates.rs
//! meets inside control flow, and the helpers it shares.

use crate::shaderc::online::ir::{Module, Node, ValueId};

/// The list of statements that holds the instruction `v`: `main`'s body
/// or the list of an `if`'s arm or of a loop's body, at any depth. A
/// write at a run-time index (aggregates.rs `write`) is one statement of
/// GLSL wherever it stands, and the front end puts its stores together in
/// the list the statement is in (lower.rs `store_among`).
pub(super) fn list_holding<'a>(m: &Module<'a>, v: ValueId) -> Option<&'a [Node]> {
    fn find<'a>(m: &Module<'a>, nodes: &'a [Node], v: ValueId, depth: u32) -> Option<&'a [Node]> {
        if depth > 64 {
            return None;
        }
        for n in nodes {
            match *n {
                Node::Instr(x) if x.0 == v.0 => return Some(nodes),
                Node::If { then_, else_, .. } => {
                    if let Some(l) = find(m, m.nodes_of(then_), v, depth + 1) {
                        return Some(l);
                    }
                    if let Some(l) = find(m, m.nodes_of(else_), v, depth + 1) {
                        return Some(l);
                    }
                }
                Node::Loop { body, .. } => {
                    if let Some(l) = find(m, m.nodes_of(body), v, depth + 1) {
                        return Some(l);
                    }
                }
                _ => {}
            }
        }
        None
    }
    find(m, m.nodes_of(m.body), v, 0)
}
