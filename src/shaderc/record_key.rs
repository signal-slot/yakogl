// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The record key: how a compiled shader is found, by the in-process
//! compiler's cache and by the precompiled table alike.
//!
//! The source's SHA-256, chained with everything else a compile reads: the
//! varyings a link reads as 0, the attribute locations a link laid a vertex
//! shader out with, the constant W, the sampler-state key and an `if`
//! lowering other than the default. The stage and the blend key are the
//! look-up's other two keys. One definition, because the two look-ups must
//! agree byte for byte: a row the generator made under one key is found at
//! run time only under the same one -- by an image with the compiler
//! (`online::backend`) and by one without it (`precompiled`).

use super::sha256::sha256;
use super::{IfLowering, LodKey, ShcAttribMap, SHC_MAX_DECLARED_ATTRIBS};

/// The bytes of a link's attribute map that decide the compile: each
/// binding's name, location and column count, in order.
pub fn map_key(map: &ShcAttribMap) -> [u8; SHC_MAX_DECLARED_ATTRIBS * 34 + 1] {
    let mut k = [0u8; SHC_MAX_DECLARED_ATTRIBS * 34 + 1];
    k[0] = map.count;
    for (i, b) in map.b[..(map.count as usize).min(map.b.len())].iter().enumerate() {
        let at = 1 + 34 * i;
        for (d, c) in k[at..at + 32].iter_mut().zip(b.name.iter()) {
            *d = u8::from_ne_bytes(c.to_ne_bytes());
        }
        k[at + 32] = b.location;
        k[at + 33] = b.columns;
    }
    k
}

/// The record key of `glsl` compiled with the zeroed varyings `zero` (the
/// SHA-256 of their whole names, each with a NUL; `None` for none), the attribute map `map`, the
/// facts, `fs_reads`: the bytes of the fragment shader's reads a program's
/// vertex shader is built for (`None` for none), and `fs_moved`: the bytes
/// of the fragment shader's expressions that vertex shader computes for it
/// (the Mali link's code motion; `None` for none).
#[allow(clippy::too_many_arguments)]
pub fn record_key(
    glsl: &[u8],
    zero: Option<[u8; 32]>,
    map: Option<&ShcAttribMap>,
    w_constant: bool,
    lod_key: LodKey,
    if_lowering: IfLowering,
    fs_reads: Option<&[u8]>,
    fs_moved: Option<&[u8]>,
) -> [u8; 32] {
    record_key_of(sha256(glsl), zero, map, w_constant, lod_key, if_lowering, fs_reads, fs_moved)
}

/// [`record_key`] from the SHA-256 of the source instead of the source: a
/// kept record holds a shorter text than the application's source (the
/// online compiler's `pp::compact`) and that source's hash, and the key of
/// a record compiled again from it is still the source's.
#[allow(clippy::too_many_arguments)]
pub fn record_key_of(
    source_sha: [u8; 32],
    zero: Option<[u8; 32]>,
    map: Option<&ShcAttribMap>,
    w_constant: bool,
    lod_key: LodKey,
    if_lowering: IfLowering,
    fs_reads: Option<&[u8]>,
    fs_moved: Option<&[u8]>,
) -> [u8; 32] {
    let mut sha = source_sha;
    let mut chain_sha = |extra: [u8; 32]| {
        let mut both = [0u8; 64];
        both[..32].copy_from_slice(&sha);
        both[32..].copy_from_slice(&extra);
        sha = sha256(&both);
    };
    if let Some(zero) = zero {
        chain_sha(zero);
    }
    let mut chain = |extra: &[u8]| chain_sha(sha256(extra));
    if let Some(map) = map {
        chain(&map_key(map));
    }
    if w_constant {
        chain(b"w-constant");
    }
    if !lod_key.is_none() {
        let mut k = *b"lod-key:        ";
        k[8..].copy_from_slice(&lod_key.bits().to_le_bytes());
        chain(&k);
    }
    /* the key's second word, chained apart so that every key without it
     * keeps the record key it had before the word existed */
    if lod_key.compare_func != 0 {
        let mut k = *b"lod-compare:            ";
        k[16..].copy_from_slice(&lod_key.compare_func.to_le_bytes());
        chain(&k);
    }
    if if_lowering != IfLowering::Default {
        let mut k = *b"if-lowering:    ";
        k[12..].copy_from_slice(&if_lowering.as_u32().to_le_bytes());
        chain(&k);
    }
    if let Some(reads) = fs_reads {
        chain(b"fs-reads");
        chain(reads);
    }
    if let Some(moved) = fs_moved {
        chain(b"fs-moved");
        chain(moved);
    }
    sha
}

/// `sha` with a fragment shader's GC7000 varying rows chained
/// ([`crate::shaderc::viv_rows::VivRows`]): `sha` itself without them, so
/// every other record keeps its key. One function for the online back end
/// and the precompiled table's variants, which must agree.
pub fn chain_viv_rows(sha: [u8; 32], rows: &crate::shaderc::viv_rows::VivRows) -> [u8; 32] {
    if rows.is_none() {
        return sha;
    }
    let mut bytes = [0u8; 1 + 2 * crate::shaderc::viv_rows::MAX_PLACES];
    let n = rows.key_bytes(&mut bytes);
    let mut sha = sha;
    for extra in [&b"viv-rows"[..], &bytes[..n]] {
        let mut both = [0u8; 64];
        both[..32].copy_from_slice(&sha);
        both[32..].copy_from_slice(&sha256(extra));
        sha = sha256(&both);
    }
    sha
}
