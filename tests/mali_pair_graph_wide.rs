// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali fragment pair graph past 255 nodes (plan #508 pair-graph-u16):
//! a pair node is named by `nir_fs::NodeIx` (u16), no longer by a `u8`, and
//! the graph holds `MAX_PAIR_NODES` = 1024 nodes. glmark2 ideas fs 1aca
//! (gm2_ideas_3) needs more than 255 once its gl_FragColor lane is lowered
//! (docs/notes/mali-fragcolor-lane.md section 5).
//!
//! A chain of `t = t * b + a` steps of two varyings is the synthetic colour:
//! at 40 steps it took more than 255 pair nodes (refused with
//! `MaliError::FragmentTooLarge` at 255); it now passes the size check and
//! stops at the next gap, whatever that is. At 160 steps it takes more than
//! 1024 and is still refused by the cap, as a gap.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_pair_graph_wide
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::FragmentTooLarge`'s text, without its count.
const PAIR_NODES: &str = "a fragment colour of more than";
/// Its text when the cap was 255 nodes.
const PAIR_NODES_255: &str = "a fragment colour of more than 255 vectorised operations and operands";

const VS: &str = "attribute vec4 p; varying vec4 a; varying vec4 b; void main(){ a = p; b = p.yzwx; gl_Position = p; }";

/// A fragment shader whose colour is `steps` fused products of the
/// varyings.
fn chain(steps: usize) -> String {
    format!(
        "precision mediump float; varying vec4 a; varying vec4 b; void main(){{ vec4 t = a; {} gl_FragColor = t; }}",
        "t = t * b + a; ".repeat(steps)
    )
}

/// 40 steps take more than 255 pair nodes and fewer than 1024: past the
/// size check, refused (if at all) for another named gap.
#[test]
fn a_colour_of_more_than_255_pair_nodes_passes_the_size_check() {
    match mali_ref::compile_pair(VS, &chain(40)) {
        Ok(_) => println!("mali_pair_graph_wide: the 40-step chain compiles"),
        Err(e) => {
            assert!(!e.contains(PAIR_NODES_255), "refused at the 255-node limit: {e}");
            assert!(!e.contains(PAIR_NODES), "refused at the pair graph's cap: {e}");
            assert!(mali_ref::is_gap(&e), "refused with no gap's message: {e}");
            println!("mali_pair_graph_wide: the 40-step chain stops at: {e}");
        }
    }
}

/// 160 steps take more than 1024: the cap still holds, a named gap and no
/// overflow of a node index.
#[test]
fn a_colour_past_the_cap_is_refused_as_a_gap() {
    let e = mali_ref::compile_pair(VS, &chain(160)).err().expect("a 160-step chain past the cap compiles");
    assert!(e.contains(PAIR_NODES) && !e.contains(PAIR_NODES_255) && mali_ref::is_gap(&e), "{e}");
}
