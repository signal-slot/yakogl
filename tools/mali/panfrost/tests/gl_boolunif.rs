// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A true `bool` uniform reaches the G31's shaders as `~0`, a false one as
//! 0, as Mesa uploads them (`ctx->Const.UniformBooleanTrue`): the arch-7
//! twin of src/mali/frame_boolunif_tests.rs. The programs are drawn through
//! GL over the G31 mock OSAL, their uniforms set with glUniform*iv to 1 and
//! 0 (src/gl_scene.rs, `--uniform-values`: component c is true where c is
//! even), and the push words the frame's jobs name are read.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_boolunif`

use std::path::Path;

use yakogl_mali_panfrost::gl_scene;
use yakogl_mali_panfrost::jm_walk::{walk, Memory};
use yakogl_mali_panfrost::mock_g31;

/// A true bool, a false one, as the walk prints a push word.
const T: &str = "ffffffff";
const F: &str = "00000000";

/// The push words `stage`'s draw (`vertex_draw`, `fragment_draw`) names in
/// the frame of `vs` and `fs`, in order.
fn push_words(name: &str, stage: &str, vs: &str, fs: &str) -> Vec<String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for (ext, text) in [("vert", vs), ("frag", fs)] {
        std::fs::write(dir.join(format!("{name}.{ext}")), text).expect("the scene's source");
    }
    let text = format!("{name} {name}.vert {name}.frag --uniform-values");
    let k0 = mock_g31::with(|m| m.kicks.len());
    let r = gl_scene::run(dir, &gl_scene::scenes(&text)[0]).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!((r.error, r.lost, r.refused), (0, 0, 0), "{name}: {:?}", r.refusal);
    let lines = mock_g31::with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        let heads: Vec<u64> = m.kicks[k0..].iter().flat_map(|k| [k.vertex_tiler, k.fragment]).collect();
        walk(&heads.iter().filter(|h| **h != 0).map(|h| (*h, &mem)).collect::<Vec<_>>())
    });
    let of = format!("/{stage}/push_uniforms/words/");
    lines.iter().filter(|l| l.contains(&of)).filter_map(|l| Some(l.split_once(": ")?.1.to_string())).collect()
}

const FS_PLAIN: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
const VS_PLAIN: &str = "attribute highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

#[test]
fn a_true_bool_uniform_is_pushed_as_all_ones() {
    mock_g31::install();
    let programs = [
        (
            "bool_fs",
            "fragment_draw",
            VS_PLAIN,
            "precision mediump float;\nuniform bool b;\nuniform bvec4 v;\n\
             void main() { gl_FragColor = vec4(v) + vec4(b ? 0.5 : 0.25); }\n",
        ),
        (
            "bool_vs",
            "vertex_draw",
            "attribute highp vec4 a_position;\nuniform bool b;\nuniform bvec4 v;\n\
             void main() { gl_Position = a_position + vec4(v) + vec4(b ? 0.5 : 0.25); }\n",
            FS_PLAIN,
        ),
    ];
    for (name, stage, vs, fs) in programs {
        let words = push_words(name, stage, vs, fs);
        /* `b`, then `v` */
        assert!(words.windows(5).any(|w| w == [T, T, F, T, F]), "{name}: {words:?}");
        assert!(!words.iter().any(|w| w == "00000001"), "{name}: {words:?}");
    }
}
