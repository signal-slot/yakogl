// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame whose room is spent goes on in a fresh frame of the same target
//! (src/mali/backend_jm.rs `add_draw`), as arch 10 does and as
//! `backend::draw`'s contract asks: a draw that does not fit the open frame
//! is never an error. dEQP-GLES2 flush_finish.*'s draw
//! (jm_ref/gl/flush_finish.*) made 10001 times into one frame on the G31
//! mock OSAL: every draw recorded, no GL error, the frame split. Before,
//! the draws past the descriptor arena's room were not recorded and gave
//! GL_OUT_OF_MEMORY (`mali arena 'desc' is full`), counted nowhere.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_split`

use std::path::Path;
use yakogl_mali_panfrost::gl_scene::{self, Scene};
use yakogl_mali_panfrost::mock_g31;

fn kicks_of(draws: u32) -> usize {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("jm_ref/gl");
    let text = std::fs::read_to_string(dir.join("scenes.txt")).expect("scenes.txt");
    let mut scene: Scene =
        gl_scene::scenes(&text).into_iter().find(|s| s.name == "flush_finish").expect("the flush_finish scene");
    scene.args.extend(["--draws".to_string(), draws.to_string()]);
    let k0 = mock_g31::with(|m| m.kicks.len());
    let r = gl_scene::run(&dir, &scene).expect("the scene runs");
    assert_eq!((r.error, r.lost, r.refused), (0, 0, 0), "{draws} draws: GL error, work lost, draws refused");
    mock_g31::with(|m| m.kicks.len()) - k0
}

#[test]
fn a_frame_whose_room_is_spent_goes_on_in_a_fresh_one() {
    mock_g31::install();
    assert_eq!(kicks_of(100), 1, "100 draws: one frame");
    let k = kicks_of(10001);
    assert!(k > 1, "10001 draws: the frame split ({k} kicks)");
}
