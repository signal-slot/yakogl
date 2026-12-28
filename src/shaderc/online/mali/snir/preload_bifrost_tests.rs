// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 frame shaders (preload_bifrost.rs) against Mesa 26.2.1's own
//! on the Mali-G31: tools/mali/testdata/v7/internal, drawn on the drm-shim
//! (`BIFROST_MESA_DEBUG=shaders,internal`) by tools/mali/panfrost/internal_ref.py,
//! which is not in this tree: it comes with the driver half, with the row
//! that draws the directory both ways.
//!
//! For each program: the NIR [`build_nir`] makes, printed and normalised,
//! is Mesa's print at selection (`<name>.fs.nir`); the compile's three
//! prints are Mesa's (`.fs.prera.bir`, `.fs.postra.bir`, `.fs.sched.bir`)
//! and its bytes Mesa's (`.fs.code`; the packer's zero padding after
//! them). The product's [`compile`] gives the same bytes.
//!
//! The run is: features host-test,gpu-mali,shaderc-online,no-shader-table
//! (`cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib preload_bifrost`).

extern crate std;
use std::format;
use std::string::String;
use std::vec::Vec;

use yakogl_mali_bi_ir::early::FauLayout;

use super::compile_bifrost::compile_bifrost;
use super::from_ir_tests::normalise;
use super::parse;
use super::preload_bifrost::{build_nir, compile, outputs_written, ColourType as T, Kept};
use super::select_bifrost::{Idvs, Options};
use super::{Shader, Stage};
use crate::shaderc::online::arena::Arena;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

const FLOAT: Kept = Kept::Colour([Some(T::Float), None, None, None]);

const PROGRAMS: [(&str, Kept); 10] = [
    ("preload_colour", FLOAT),
    ("preload_colour_uint", Kept::Colour([Some(T::Uint), None, None, None])),
    ("preload_colour_int", Kept::Colour([Some(T::Int), None, None, None])),
    ("preload_mrt2", Kept::Colour([Some(T::Float), Some(T::Float), None, None])),
    ("preload_mrt4", Kept::Colour([Some(T::Float); 4])),
    ("preload_mrt_gap", Kept::Colour([Some(T::Float), None, Some(T::Float), None])),
    ("preload_mrt_types", Kept::Colour([Some(T::Uint), Some(T::Float), Some(T::Int), Some(T::Uint)])),
    ("preload_depth", Kept::DepthStencil { z: true, s: false }),
    ("preload_stencil", Kept::DepthStencil { z: false, s: true }),
    ("preload_zs", Kept::DepthStencil { z: true, s: true }),
];

fn read(name: &str, ext: &str) -> String {
    let path = format!("{}/tools/mali/testdata/v7/internal/{name}.{ext}", repo_root!());
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn unhex(s: &str) -> Vec<u8> {
    let s = s.trim();
    (0..s.len()).step_by(2).map(|k| u8::from_str_radix(&s[k..k + 2], 16).unwrap()).collect()
}

/// `got` is Mesa's `want` followed by zero padding only.
fn same_code(got: &[u8], want: &[u8]) -> bool {
    got.len() >= want.len() && got[..want.len()] == *want && got[want.len()..].iter().all(|&b| b == 0)
}

#[test]
fn the_frame_shaders_are_mesa_s() {
    let mut failures = Vec::new();
    for (name, kept) in PROGRAMS {
        let mut buf = std::vec![0u8; 4 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        build_nir(&mut sh, kept).unwrap();
        let nir = normalise(&parse::printed(&mut sh));
        if nir != normalise(&parse::impl_of(&read(name, "fs.nir"))) {
            failures.push(format!("{name}: the NIR is not Mesa's:\n{nir}"));
            continue;
        }
        let mut opts = Options {
            gpu_id: G31,
            idvs: Idvs::None,
            outputs_written: outputs_written(kept),
            fau: FauLayout::default(),
            is_blend: false,
        };
        let mut prints = Vec::new();
        let c = match compile_bifrost(&mut sh, &mut opts, Some(&mut prints)) {
            Ok(c) => c,
            Err(e) => {
                failures.push(format!("{name}: the compile refused: {e:?}"));
                continue;
            }
        };
        for (k, point) in ["prera", "postra", "sched"].iter().enumerate() {
            let want = read(name, &format!("fs.{point}.bir"));
            if prints.get(k) != Some(&want) {
                failures.push(format!("{name}: the {point} print is not Mesa's:\n{}", prints.get(k).unwrap()));
            }
        }
        let want = unhex(&read(name, "fs.code"));
        if !same_code(&c.code, &want) {
            failures.push(format!("{name}: the bytes are not Mesa's"));
        }
        /* the product's compile, in a scratch of its own */
        let mut sbuf = std::vec![0u8; 4 << 20];
        let scratch = Arena::new(&mut sbuf);
        match compile(kept, G31, &scratch) {
            Ok(p) if same_code(&p.code, &want) && p.code == c.code => {}
            Ok(_) => failures.push(format!("{name}: the product's bytes are not the compile's")),
            Err(e) => failures.push(format!("{name}: the product's compile refused: {e:?}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What the frame builder reads of each program: the coordinate as one
/// LD_VAR message of two fp32 components (Mesa's Renderer States of the
/// preload frames, the driver half's tools/mali/panfrost/tests/jm_programs.rs), no ATEST
/// wait for the colour one, the textures it reads.
#[test]
fn the_frame_shaders_facts() {
    let mut sbuf = std::vec![0u8; 4 << 20];
    let scratch = Arena::new(&mut sbuf);
    for (name, kept) in PROGRAMS {
        let p = compile(kept, G31, &scratch).unwrap();
        let m = p.messages[0];
        assert!(m.enabled && !m.texture && !m.fp16 && m.varying_index == 0 && m.num_components == 2, "{name}");
        assert!(!p.messages[1].enabled, "{name}");
        let textures = match kept {
            Kept::Colour(t) => t.iter().flatten().count() as u32,
            Kept::DepthStencil { z, s } => u32::from(z) + u32::from(s),
        };
        assert_eq!(p.textures, textures, "{name}");
        assert!(p.work_reg_count <= 32, "{name}");
    }
    assert!(compile(Kept::DepthStencil { z: false, s: false }, G31, &scratch).is_err());
    assert!(compile(Kept::Colour([None; 4]), G31, &scratch).is_err());
    assert!(compile(FLOAT, 0xa867_0000, &scratch).is_err());
}
