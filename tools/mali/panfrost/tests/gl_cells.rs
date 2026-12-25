// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_gl --cells` on the host (src/gl_tri.rs `GlScene::Cells`): one frame
//! of four draws of 64516 vertices each from client arrays, the shape of
//! dEQP-GLES2.functional.texture.vertex.*'s frames, over the G31 mock OSAL
//! (src/mock_g31.rs). A draw stages two 1 MiB attribute arrays and 189 KiB
//! of indices, a chunk of the frame's data pool each, so the pool's chunks
//! are spent at the third draw. The back end then submits the frame and
//! draws on in a second one that starts from its image
//! (src/mali/backend_jm.rs `add_draw`, as arch 10's `add_to_open`): every
//! draw is drawn, with no GL error, nothing refused and nothing lost.
//! Before it, the third and fourth draws were dropped with
//! GL_OUT_OF_MEMORY ("mali arena 'data' is full"), which is what the G31's
//! dEQP run read as the clear colour in half of every such picture.
//!
//! The mock runs no job, so the read-back is not checked here; on the
//! board `pf_gl --cells` checks it.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_cells`

use yakogl_mali_panfrost::gl_tri::{self, GlScene};
use yakogl_mali_panfrost::jm_walk::{walk, Memory};
use yakogl_mali_panfrost::mock_g31::{self, with};

#[test]
fn a_frame_whose_data_pool_is_spent_goes_on_in_a_second_one() {
    mock_g31::install();
    let r = gl_tri::run(GlScene::Cells).expect("the cells scene runs with no GL error");
    assert_eq!((r.lost, r.refused), (0, 0), "work lost, draws refused");
    let (mem, kicks) = with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        (mem, m.kicks.clone())
    });
    assert_eq!(kicks.len(), 2, "the frame and the one it goes on in");
    let lines: Vec<Vec<String>> = kicks.iter().map(|k| walk(&[(k.vertex_tiler, &mem), (k.fragment, &mem)])).collect();
    for (n, l) in lines.iter().enumerate() {
        /* two IDVS jobs on the vertex/tiler chain, each of a whole cell */
        let jobs: std::collections::BTreeSet<&str> =
            l.iter().filter_map(|s| s.strip_prefix("c0/")?.split('/').next()).collect();
        assert_eq!(jobs.into_iter().collect::<Vec<_>>(), ["j1", "j2"], "kick {n}: two jobs");
        for j in 1..=2 {
            let job = format!("c0/j{j}/header/type_: JobType(10)");
            assert!(l.contains(&job), "kick {n}: job {j} is an indexed vertex job");
            let indices = format!("c0/j{j}/primitive/index_count: 96774");
            assert!(l.contains(&indices), "kick {n}: job {j} draws the whole grid");
        }
    }
    /* the first frame starts from the clear, the second from its image:
     * the colour pre-frame shader (`PrePostFrameShaderMode(2)`, INTERSECT) */
    let mode = |l: &[String]| l.iter().find(|s| s.starts_with("c1/j1/payload/fbd/parameters/pre_frame_0: ")).cloned();
    assert_eq!(mode(&lines[0]).as_deref(), Some("c1/j1/payload/fbd/parameters/pre_frame_0: PrePostFrameShaderMode(0)"));
    assert_eq!(mode(&lines[1]).as_deref(), Some("c1/j1/payload/fbd/parameters/pre_frame_0: PrePostFrameShaderMode(2)"));
}
