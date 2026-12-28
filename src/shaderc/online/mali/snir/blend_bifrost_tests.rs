// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 blend shaders (blend_bifrost.rs) against Mesa 26.2.1's own on
//! the Mali-G31: tools/mali/testdata/v7/internal/blend_*, which
//! tools/mali/panfrost/internal_ref.py draws on the drm-shim
//! (`BIFROST_MESA_DEBUG=shaders,internal`), each a GL blend state the
//! fixed-function unit cannot run on v7.
//!
//! For each key: the NIR the arch-7 pipeline leaves ([`build_nir`]),
//! printed and normalised, is Mesa's print at selection (`<name>.fs.nir`);
//! the compile's three prints are Mesa's (`.fs.prera.bir`, `.fs.postra.bir`,
//! `.fs.sched.bir`) and its bytes Mesa's (`.fs.code`; the packer's zero
//! padding after them). The product's [`compile`] gives the same bytes.
//!
//! The run is: features host-test,gpu-mali,shaderc-online,no-shader-table
//! (`cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib blend_bifrost`).

extern crate std;
use std::format;
use std::string::String;
use std::vec::Vec;

use super::super::blend::{Key, RawTarget, RawType, Target};
use super::blend_bifrost::{build_nir, compile, options};
use super::compile_bifrost::compile_bifrost;
use super::from_ir_tests::normalise;
use super::parse;
use super::{Shader, Stage};
use crate::shaderc::online::arena::Arena;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

/// Each program of internal_ref.py's and its key, in the words of
/// `tests::blend_key` (colour, alpha, mask, samples), the target apart; into
/// render target 0.
const PROGRAMS: [(&str, &str, Target); 31] = [
    ("blend_const", "add const_color inv_const_color add const_color inv_const_color 15 1", Target::Rgba8),
    ("blend_const_alpha_mix", "add const_alpha inv_const_color add const_alpha inv_const_color 15 1", Target::Rgba8),
    ("blend_saturate", "add src_alpha_saturate one add src_alpha_saturate one 15 1", Target::Rgba8),
    ("blend_src_dst_alpha", "add src_alpha dst_alpha add src_alpha dst_alpha 15 1", Target::Rgba8),
    ("blend_const_mask", "add const_color inv_const_color add const_color inv_const_color 13 1", Target::Rgba8),
    ("blend_const_565", "add const_color inv_const_color add const_color inv_const_color 15 1", Target::Rgb565),
    ("blend_const_xrgb", "add const_color inv_const_color add const_color inv_const_color 15 1", Target::Xrgb8888),
    ("blend_const_srgb", "add const_color inv_const_color add const_color inv_const_color 15 1", Target::Srgb8A8),
    (
        "blend_alpha_rgba16f",
        "add src_alpha inv_src_alpha add src_alpha inv_src_alpha 15 1",
        raw(4, RawType::Float16, 0xdf000),
    ),
    (
        "blend_alpha_r16f",
        "add src_alpha inv_src_alpha add src_alpha inv_src_alpha 15 1",
        raw(1, RawType::Float16, 0xc7010),
    ),
    ("blend_dst_alpha_rg16f", "add dst_alpha one add dst_alpha one 15 1", raw(2, RawType::Float16, 0xcf010)),
    ("blend_mask_rgba16f", "add one zero add one zero 5 1", raw(4, RawType::Float16, 0xdf000)),
    ("blend_const_rgb10a2", "add const_color inv_const_color add const_color inv_const_color 15 1", Target::Rgb10A2),
    ("blend_mask_r8ui", "add one zero add one zero 14 1", raw(1, RawType::Uint16, 0x83010)),
    ("blend_mask_rg8i", "add one zero add one zero 13 1", raw(2, RawType::Int16, 0xcb010)),
    ("blend_mask_rgba8ui", "add one zero add one zero 5 1", raw(4, RawType::Uint16, 0x9b000)),
    ("blend_mask_rgba8i", "add one zero add one zero 10 1", raw(4, RawType::Int16, 0xdb000)),
    ("blend_mask_rg16ui", "add one zero add one zero 14 1", raw(2, RawType::Uint16, 0x8c010)),
    ("blend_mask_rgba16i", "add one zero add one zero 5 1", raw(4, RawType::Int16, 0xdc000)),
    ("blend_mask_r32ui", "add one zero add one zero 14 1", raw(1, RawType::Uint32, 0x85010)),
    ("blend_mask_rg32i", "add one zero add one zero 13 1", raw(2, RawType::Int32, 0xcd010)),
    ("blend_mask_rgba32ui", "add one zero add one zero 5 1", raw(4, RawType::Uint32, 0x9d000)),
    ("blend_mask_rgba32i", "add one zero add one zero 10 1", raw(4, RawType::Int32, 0xdd000)),
    ("blend_mask_rgb10a2ui", "add one zero add one zero 5 1", raw(4, RawType::Uint16, 0x47000)),
    ("blend_sub_alpha", "subtract src_alpha dst_alpha subtract src_alpha dst_alpha 15 1", Target::Rgba8),
    (
        "blend_rsub_const",
        "reverse_subtract const_color inv_const_color reverse_subtract const_color inv_const_color 15 1",
        Target::Rgba8,
    ),
    ("blend_separate_const", "add const_color inv_const_color add one zero 15 1", Target::Rgba8),
    (
        "blend_separate_equation",
        "reverse_subtract src_alpha_saturate inv_src_color subtract one one 15 1",
        Target::Rgba8,
    ),
    ("blend_min_add", "min one one add src_alpha inv_src_alpha 15 1", Target::Rgba8),
    ("blend_inv_dst_alpha", "add inv_dst_alpha inv_src_alpha add one zero 15 1", Target::Rgba8),
    ("blend_max", "max one one max one one 15 1", Target::Rgba8),
];

/// Those into another target (the last word): pandecode does not
/// disassemble them, so their bytes are not held, only the prints of what
/// they are packed from.
const OTHER_TARGETS: [(&str, &str, Target, u8); 2] = [
    ("blend_const_alpha_rt1", "add const_alpha inv_const_alpha add const_alpha inv_const_alpha 15 1", Target::Rgba8, 1),
    ("blend_mask_rgba8ui_rt3", "add one zero add one zero 5 1", raw(4, RawType::Uint16, 0x9b000), 3),
];

const fn raw(channels: u8, ty: RawType, memory_format: u32) -> Target {
    Target::Raw(RawTarget { channels, ty, memory_format })
}

fn key(words: &str, target: Target) -> Key {
    Key { target, ..crate::shaderc::online::mali::tests::blend_key(words) }
}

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
fn the_blend_shaders_are_mesa_s() {
    let mut failures = Vec::new();
    for (name, words, target, rt) in PROGRAMS.map(|(n, w, t)| (n, w, t, 0)).into_iter().chain(OTHER_TARGETS) {
        let key = Key { rt, ..key(words, target) };
        let mut buf = std::vec![0u8; 4 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        if let Err(e) = build_nir(&mut sh, key, None) {
            failures.push(format!("{name}: the pipeline refused: {e:?}"));
            continue;
        }
        let nir = normalise(&parse::printed(&mut sh));
        if nir != normalise(&parse::impl_of(&read(name, "fs.nir"))) {
            failures.push(format!("{name}: the NIR is not Mesa's:\n{nir}"));
            continue;
        }
        let mut opts = options(G31);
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
        if rt == 0 && !same_code(&c.code, &unhex(&read(name, "fs.code"))) {
            failures.push(format!("{name}: the bytes are not Mesa's"));
        }
        /* the product's compile, in a scratch of its own */
        let mut sbuf = std::vec![0u8; 4 << 20];
        let scratch = Arena::new(&mut sbuf);
        match compile(key, G31, &scratch) {
            Ok(p) if p.code == c.code && p.work_reg_count == c.work_reg_count => {}
            Ok(_) => failures.push(format!("{name}: the product's compile is not the compile's")),
            Err(e) => failures.push(format!("{name}: the product's compile refused: {e:?}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What is refused by name: a 4x key, a key that writes no channel, a GPU
/// that is not arch 7.
#[test]
fn the_blend_shaders_refused() {
    let mut sbuf = std::vec![0u8; 4 << 20];
    let scratch = Arena::new(&mut sbuf);
    let k = key(PROGRAMS[0].1, Target::Rgba8);
    assert!(compile(k, G31, &scratch).is_ok());
    assert!(compile(Key { samples: 4, ..k }, G31, &scratch).is_err());
    assert!(compile(Key { mask: 0, ..k }, G31, &scratch).is_err());
    assert!(compile(k, 0xa867_0000, &scratch).is_err());
}
