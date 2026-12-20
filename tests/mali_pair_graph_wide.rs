// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali fragment pair graph past 255 nodes (plan #508 pair-graph-u16,
//! docs/notes/mali-pair-graph-wide.md). A pair node, one two-lane operation
//! or operand of a mediump fragment colour, was named by a `u8`, so the
//! 256th was refused (`MaliError::FragmentTooLarge`). It is a `PairId` now
//! (`nir_fs/pairs.rs`, a `u16`), the graph's tables are in the scratch
//! arena, and the cap is `MAX_PAIR_NODES`.
//!
//! The shader here is synthetic and has no Mesa reference: a chain of fused
//! multiply-adds, three nodes a step and colour word, long enough to pass
//! the old limit. The test checks the size check alone: the graph takes
//! more than 255 nodes, and the pair is not refused for its size. It may
//! compile, or be refused as another named gap. The shaders that met the
//! old limit and have a reference are gm2_ideas_3 and gm2_ideaslane_5
//! (tests/mali_gm2_ideas_lane.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_pair_graph_wide
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;
use yakogl::shaderc::online::mali::{high_water, Table};

/// The pair graph's nodes while a node was a `u8`.
const OLD_NODES: usize = 255;
/// `MaliError::FragmentTooLarge`'s text, without the cap's number.
const TOO_LARGE: &str = "vectorised operations and operands";

const VS: &str = "attribute vec4 p; varying vec4 a; varying vec4 b; \
                  void main(){ a = p; b = p.yzwx; gl_Position = p; }";

/// `steps` fused multiply-adds of two varyings, one after the other.
fn chain(steps: usize) -> String {
    format!(
        "precision mediump float; varying vec4 a; varying vec4 b; void main(){{ vec4 t = a; {} gl_FragColor = t; }}",
        "t = t * b + a; ".repeat(steps)
    )
}

/// A colour of more than 255 pair nodes passes the size check: the graph
/// holds them (the table's high-water mark, which a refused compile
/// publishes too), and no refusal names the colour's size.
#[test]
fn a_colour_of_more_than_255_pair_nodes_passes_the_size_check() {
    /* three nodes a step and colour word: twice the old limit's steps */
    let fs = chain(2 * OLD_NODES / 6 + 6);
    match mali_ref::compile_pair(VS, &fs) {
        Ok(_) => println!("mali_pair_graph_wide: the chain compiles"),
        Err(e) => {
            assert!(!e.contains(TOO_LARGE), "refused for the colour's size: {e}");
            assert!(mali_ref::is_gap(&e), "refused, not as a gap: {e}");
            println!("mali_pair_graph_wide: the chain is refused past the size check: {e}");
        }
    }
    let nodes = high_water(Table::FragPairNodes);
    println!("mali_pair_graph_wide: {nodes} pair nodes");
    assert!(nodes > OLD_NODES, "the chain took {nodes} pair nodes, not more than {OLD_NODES}");
}
