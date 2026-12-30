// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The check the G31 mock makes of every kick (src/jm_check.rs) takes a
//! frame as the library builds it and refuses the same frame with one word
//! of it damaged: a chain that ends in a job another block is written over
//! (what a refused draw left behind when it was refused after its jobs were
//! linked), a job out of order, and addresses of nothing.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_check`

use std::path::Path;
use yakogl::osal::mali::OsalMaliJobKick;
use yakogl_mali_panfrost::gl_scene;
use yakogl_mali_panfrost::jm_check::check;
use yakogl_mali_panfrost::mock_g31::{self, Mock};

/// The 8 bytes at `at`.
fn word(m: &mut Mock, at: u64) -> &mut [u8; 8] {
    let (base, b, _) = m.bufs.iter_mut().find(|(a, b, _)| at >= *a && at < a + b.len() as u64).expect("a buffer");
    let from = (at - *base) as usize;
    (&mut b[from..from + 8]).try_into().unwrap()
}

/// What the check says of kick `k` with `value` at `at`; the word is put
/// back.
fn with_word(m: &mut Mock, k: &OsalMaliJobKick, at: u64, value: u64) -> String {
    let kept = std::mem::replace(word(m, at), value.to_le_bytes());
    let said = check(k, &m.bufs);
    *word(m, at) = kept;
    said.expect_err("a damaged frame")
}

#[test]
fn a_damaged_frame_is_refused() {
    mock_g31::install();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("jm_ref/gl");
    let text = std::fs::read_to_string(dir.join("scenes.txt")).expect("scenes.txt");
    let mut scene = gl_scene::scenes(&text).into_iter().find(|s| s.name == "flush_finish").expect("flush_finish");
    scene.args.extend(["--draws".to_string(), "3".to_string()]);
    let r = gl_scene::run(&dir, &scene).expect("the scene runs");
    assert_eq!((r.error, r.lost, r.refused), (0, 0, 0));
    mock_g31::with(|m| {
        let k = *m.kicks.last().expect("a kick");
        assert_eq!(check(&k, &m.bufs), Ok(()));
        /* `Next`, bytes 24..32 of a job's header */
        let mut jobs = vec![k.vertex_tiler];
        while let next @ 1.. = u64::from_le_bytes(*word(m, jobs[jobs.len() - 1] + 24)) {
            jobs.push(next);
        }
        assert!(jobs.len() >= 3, "{} jobs", jobs.len());
        let (first, last) = (jobs[0], jobs[jobs.len() - 1]);
        /* one job more, where the frame's end is */
        let said = with_word(m, &k, last + 24, k.fragment - 64);
        assert!(said.starts_with(&format!("job {} of the vertex/tiler chain", jobs.len() + 1)), "{said}");
        /* a job left out, and one twice */
        assert!(with_word(m, &k, first + 24, last).contains("no header of job 2"));
        assert!(with_word(m, &k, last + 24, first).contains("no header of job"));
        assert!(with_word(m, &k, last + 24, 0x10).contains("in no buffer"));
        /* the fragment job's framebuffer (its payload's second word) */
        assert!(with_word(m, &k, k.fragment + 32 + 8, 0x40).contains("framebuffer"));
        assert_eq!(check(&k, &m.bufs), Ok(()));
    });
}
