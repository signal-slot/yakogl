// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `struct shc_backend` for the in-process compiler: what the GL core calls.
//!
//! The front end ([`super::lexer`] and what follows it) turns GLSL into an
//! [`ir::Module`](super::ir::Module); [`super::codegen`] turns that into a
//! [`ShcShader`]. This file is everything around them — the three entry points
//! of the C ABI, the compiled-shader cache, the two buffers from
//! [`super::store`], and the selection that makes this `g_shaderc`.
//!
//! ```text
//!   glShaderSource + glCompileShader
//!     -> compile(stage, text)
//!          sha256(text) -> the cache          hit: hand back the ShcShader
//!          store::with_scratch                miss: front end -> ir::Module
//!                                                   -> code generator
//!                                                   -> ShcShader in store::keep
//!   glLinkProgram  -> link()  (shaderc::link, the same rule the others use)
//!   a draw with blending -> blend_variant(fs, key): the same source compiled
//!                           again with the blend state lowered into the FS
//! ```
//!
//! **The compiler itself is not finished.** `codegen.rs` reports which
//! milestone is missing; everything here is real, so that the seam is
//! exercised, reviewed and under `tools/check.sh` before the compiler arrives
//! rather than after.
//!
//! ## Selection
//!
//! `g_shaderc` starts as the table, or as this back end in a build without
//! one. [`select_once`] makes this back end the current one on the first
//! `shaderc::backend()` call: the feature is the selection. A `host-test`
//! build never auto-selects: its tests install their own back ends.

use core::ffi::{c_char, c_void};
use core::fmt::Write as _;

use super::codegen::{self, CompileError, Which};
use super::ir;
use super::store;
#[cfg(feature = "gpu-vivante")]
use super::vivante::wide128;
use crate::shaderc::sha256::sha256;
use crate::shaderc::viv_rows::VivRows;
use crate::shaderc::{
    IfLowering, LodKey, ShcBackend, ShcShader, UniKey, VtxKey, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, UNI_KEY_WORDS,
};
use crate::util::{cstr_bytes, CStrWriter, Global, EINVAL, ENOMEM, ENOSPC, ENOTSUP};

/// One compiled shader in the `keep` region, owning everything the
/// [`ShcShader`] handed out points at.
///
/// A `ShcShader` the GL core copied keeps raw pointers into this, and the C
/// ABI has nowhere to put a lifetime, so the record counts its holders
/// instead: the GL core takes a reference for every copy it keeps
/// ([`retain`], [`release`] -- the shader object, each program that linked
/// it, each blend variant) and the record's extent goes back to the region
/// when the last one is released. Until 2026-09-23 records were never freed,
/// and after about 200 compiles every compile in the process was refused.
///
/// `Copy` because the arena stores plain data — [`super::arena::Arena`] takes
/// `T: Copy` so that an allocation is never partly initialised.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Compiled {
    /// [`MAGIC`] while the record is live; cleared when it is freed, so a
    /// stale copy released twice is caught rather than freeing a stranger.
    magic: u32,
    /// Holders of a copy of `shader`. The cache is not one of them.
    refs: u32,
    /// Everything this record and its shader own in the keep region,
    /// the record included.
    extent: store::KeepExtent,
    sha: [u8; 32],
    stage: u32,
    blend_key: u32,
    /// [`switches_now`] when the record was compiled: the PowerVR's native
    /// 3D, 2D-array and cube switches and the Vivante's lane-z literal knob
    /// change the code, so they are part of the key.
    switches: u8,
    /// The source, kept because a blend variant is the same text compiled
    /// again for one blend state: what the preprocessor makes of the
    /// application's source ([`super::pp::compact`], issue #29125), which
    /// compiles to the same code in a fraction of the bytes. A record
    /// compiled again from another one (a variant, a program record) does
    /// not copy it: it points at that record's text, or at a precompiled
    /// row's in the image ([`Compiled::parent`]).
    source: &'static [u8],
    /// The record whose keep extent holds `source`, when it is not this
    /// one: held ([`Compiled::refs`]) until this record is freed, so the
    /// text outlives every record that points at it. Null when the record
    /// owns its text, or the text is a precompiled row's. Never a record
    /// with a parent itself ([`Base::of_record`]), so the chain is one
    /// link. Issue #29236: Streets' line shader is 12.6 KB of text, and
    /// each of its variants kept a copy.
    parent: *mut Compiled,
    /// The SHA-256 of the application's source `source` was made from: the
    /// first link of the key of every record compiled again from this one
    /// ([`record_key`]), so that key is the one a compile of the source
    /// itself, or the precompiled table, gives.
    source_sha: [u8; 32],
    /// A fragment shader compiled for a program whose vertex shader writes a
    /// constant W ([`link_online`], `shaderc::set_fs_w_constant`): its blend
    /// variants are compiled the same way.
    w_constant: bool,
    /// The sampler-state variant this record was compiled for
    /// ([`online_sampler_variant`]); its blend variants and its link keep
    /// it. [`LodKey::NONE`] for every other compile.
    lod_key: LodKey,
    /// The vertex-input variant this record was compiled for
    /// ([`online_vertex_variant`]); [`VtxKey::NONE`] for every other
    /// compile.
    vtx_key: VtxKey,
    /// The uniform values this record was compiled for
    /// ([`uniform_variant`]); [`UniKey::NONE`] for every other compile.
    uni_key: UniKey,
    /// The constant registers the GC7000 stage was compiled to take
    /// ([`Facts::const_regs`]); every record compiled again from this one
    /// keeps it.
    const_regs: u16,
    /// How the compile lowered an `if` with arithmetic arms (the user's
    /// switch when the source was compiled, `shaderc::if_lowering`); every
    /// record compiled again from this one keeps it.
    if_lowering: IfLowering,
    pub shader: ShcShader,
    /// The shader's uniform blocks, fragment outputs and the names its
    /// fixed fields cannot hold, in this record's keep extent
    /// ([`keep_blocks`]).
    blocks: crate::shaderc::ShcBlocks,
    /// A vertex shader compiled with the link's attribute locations
    /// ([`online_compile_vs_linked`]): the map, in this record's keep
    /// extent. The V3D builds a program's code at link from the sources
    /// ([`link_program`]), and a sampler-state variant of a vertex shader is
    /// compiled again with it ([`online_sampler_variant`]), so the map has
    /// to travel with the source.
    attrib_map: Option<&'static crate::shaderc::ShcAttribMap>,
    /// A program's vertex shader built for its fragment shader's reads
    /// ([`online_compile_vs_linked`] with the fragment record): the reads,
    /// their moved expressions' bytes in this record's keep extent.
    /// [`FsReads::NONE`] for every other compile.
    fs_reads: FsReads<'static>,
    /// A program's fragment shader compiled with its vertex shader's
    /// constant varying lanes folded in ([`link_by_sources`], the Mali's
    /// link): the lanes, at this shader's varying locations.
    /// [`LinkConsts::NONE`] for every other compile, and no bytes on any
    /// other GPU.
    consts: LinkConsts,
    /// A stage the Mali's shader NIR path compiled for a program: the
    /// other stage's record key ([`SnirPartner`]).
    snir: SnirPartner,
    /// A GC7000 fragment shader compiled with the link's row-per-varying
    /// plan ([`VivRows::of_link`] when the vertex shader keeps apart the
    /// varyings its own packing would share): its input list then shares no
    /// row, which [`VivRows::of_fragment`] reads back as NONE, the plan that
    /// lets a compile pack by itself. [`Base::of_record`] reads the written
    /// out plan back instead ([`VivRows::of_list`]), so a variant compiled
    /// again from this record keeps the layout the link checked. False for
    /// every other record and GPU.
    viv_rows_unshared: bool,
    /// What the code generator left in `ShcShader::priv_` before this
    /// record took the field (the Mali's `MaliShader`, in this record's
    /// keep extent, tagged by [`codegen_priv`]; null for the other GPUs):
    /// [`backend_priv`].
    backend_priv: *const c_void,
}

/// A shader's text as a compile reads it, and the SHA-256 of the
/// application's source it stands for ([`Compiled::source_sha`]): the
/// source itself, or a record's kept text.
#[derive(Clone, Copy)]
struct Glsl<'s> {
    text: &'s [u8],
    sha: [u8; 32],
    /// `text` is a record's kept text, made by [`super::pp::compact`]
    /// already ([`compact_into_keep`] leaves it as it is).
    compact: bool,
    /// A draw's variant of a record or a precompiled row
    /// ([`Base::variant_glsl`]): the record published from `text` points
    /// at it rather than keep a copy ([`publish_as`]).
    shared: Option<Shared>,
}

/// A text a record can point at instead of copying: a record's (held by
/// the new record) or a precompiled row's (in the image). Only a draw's
/// variant shares: the GL core holds it beside the program's own shader,
/// which holds the text anyway. A link's record replaces the shader it was
/// compiled from, so it keeps its own copy and that shader can go.
#[derive(Clone, Copy)]
struct Shared {
    text: &'static [u8],
    /// The record whose extent holds `text`; null for a row's.
    owner: *mut Compiled,
}

impl<'s> Glsl<'s> {
    /// The application's own source.
    fn of(text: &'s [u8]) -> Glsl<'s> {
        Glsl { text, sha: sha256(text), compact: false, shared: None }
    }
}

/// The text a record keeps of `source` ([`super::pp::compact`], issue
/// #29125), copied into the open keep arena: made at the start of the
/// compile, in its scratch, which is rewound before the compile uses it.
/// So it is part of the compile's run ([`store::with_scratch`] counts
/// runs), and the compile has the whole scratch. `None` when `source` is a
/// record's kept text already or a text the record points at
/// ([`Glsl::shared`]), when the text is no shorter, or when it does not
/// fit: the record keeps `source.text` then.
fn compact_into_keep(scratch: &super::arena::Arena<'_>, source: Glsl<'_>) -> Option<&'static [u8]> {
    if source.compact || source.shared.is_some() {
        return None;
    }
    let text = core::str::from_utf8(source.text).ok()?;
    let mark = scratch.used();
    let kept = (|| {
        let c = super::pp::compact(scratch, scratch.alloc_str(text).ok()?).ok()?;
        if c.len() >= text.len() {
            return None;
        }
        let k: &'static [u8] = store::keep().alloc_copy(c.as_bytes()).ok()?;
        Some(k)
    })();
    // SAFETY: nothing allocated after `mark` is read again: the text kept
    // was copied into the keep arena, and `c` and its tokens are dropped.
    unsafe { scratch.reset_to(mark) };
    kept
}

/// What a compile keeps in its record beside the shader: the block table,
/// the fragment outputs and the names the fixed fields cannot hold
/// ([`keep_blocks`]).
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Kept {
    blocks: crate::shaderc::ShcBlocks,
}

#[cfg(feature = "host-test")]
impl Kept {
    pub const EMPTY: Kept = Kept { blocks: crate::shaderc::ShcBlocks::EMPTY };
}

/// The tier marker of a code generator's own `priv_`: bit 0 of the pointer.
/// A code generator that leaves a record of its own in `priv_` tags it with
/// [`codegen_priv`], so the value itself says which tier made the shader:
/// a tagged `priv_` is the code generator's record (a shader that never went
/// through the cache), an aligned one in keep is the cache's [`Compiled`].
/// Without the mark, a freed cache record's `priv_` could not be told from a
/// code generator's record without reading memory a newer compile may have
/// taken.
const CODEGEN_PRIV_TAG: usize = 1;

/// `rec` (a code generator's own record in keep, at least 2-byte aligned)
/// as it goes into `ShcShader::priv_`, marked as the code generator's
/// ([`CODEGEN_PRIV_TAG`]).
pub fn codegen_priv(rec: *const c_void) -> *const c_void {
    debug_assert!(rec.align_offset(2) == 0, "a record pointer has bit 0 clear");
    rec.map_addr(|a| a | CODEGEN_PRIV_TAG)
}

/// The record behind a tagged `priv_`, or null for any other value.
fn untag(p: *const c_void) -> *const c_void {
    if p.addr() & CODEGEN_PRIV_TAG == 0 {
        return core::ptr::null();
    }
    let rec = p.map_addr(|a| a & !CODEGEN_PRIV_TAG);
    if store::in_keep(rec as *const u8) {
        rec
    } else {
        core::ptr::null()
    }
}

/// The code generator's own record of `sh` (see `Compiled::backend_priv`):
/// for a shader this back end published, the one its live record keeps; for
/// a shader that never went through the cache (a code generator called
/// directly, as the back ends' own tests do), its tagged `priv_`
/// ([`codegen_priv`]). Null for everything else: a freed record (its
/// `priv_` is the dead [`Compiled`]'s, never read as a code generator's
/// record), a record of another back end, a table row, a code generator that
/// left no record (every GPU but the Mali today).
pub fn backend_priv(sh: &ShcShader) -> *const c_void {
    match record_of(sh) {
        // SAFETY: a live record (record_of checked the magic).
        Some(r) => untag(unsafe { (*r).backend_priv }),
        None => untag(sh.priv_),
    }
}

/// The PowerVR online record's uniform-block record
/// (`powervr::chain::UboRecord`, docs/notes/pvr-ubo-memory-load.md §8.4,
/// §9): the address pairs the back end writes per draw and the flat array's
/// dwords the code reads. `None` for a stage that declares no uniform
/// block, a table row, and a record of another back end. The chain leaves
/// it behind the record's `priv_` until `ShcShader` carries the fields. A
/// stage with a record also reports `uniform_sh_dwords`: the prefix of its
/// flat array the shared registers hold.
#[cfg(all(feature = "gpu-powervr", not(feature = "gpu-mali")))]
pub fn pvr_ubo_record(sh: &ShcShader) -> Option<super::powervr::chain::UboRecord> {
    pvr_priv(sh).and_then(|r| r.ubo)
}

/// The numbers the PowerVR's code for `sh` reads right past its uniform
/// array (`powervr::chain::PrivRecord::consts`).
#[cfg(all(feature = "gpu-powervr", not(feature = "gpu-mali")))]
pub fn pvr_constants(sh: &ShcShader) -> &'static [u32] {
    pvr_priv(sh).map_or(&[], |r| r.consts)
}

/// What the PowerVR chain left behind `sh`'s `priv_`.
#[cfg(all(feature = "gpu-powervr", not(feature = "gpu-mali")))]
fn pvr_priv(sh: &ShcShader) -> Option<super::powervr::chain::PrivRecord> {
    let p = backend_priv(sh) as *const super::powervr::chain::PrivRecord;
    if p.is_null() {
        return None;
    }
    // SAFETY: on this build only the PowerVR chain leaves a code generator's
    // record, a `PrivRecord` in the record's keep extent (`backend_priv`
    // checked the tag and the region), live while `sh`'s record is.
    Some(unsafe { *p })
}

/// [`pvr_ubo_record`]'s `ubo_addr_off1`: the shared register of the stage's
/// first address pair plus one, absolute; 0 when there is no record.
#[cfg(all(feature = "gpu-powervr", not(feature = "gpu-mali")))]
pub fn pvr_ubo_addr_off1(sh: &ShcShader) -> u16 {
    pvr_ubo_record(sh).map_or(0, |r| r.ubo_addr_off1)
}

/// How many compiled shaders the cache indexes.
///
/// Overflow is not a failure: the compile still happens and the shader is
/// still right, only the next compile of the same text pays again. The counter
/// below records it, so that "the cache is too small" can be told from "the
/// compiler is slow".
const CACHE_SLOTS: usize = 128;

/// What a live [`Compiled`] carries in `magic`.
const MAGIC: u32 = 0x5348_434b; /* "SHCK" */

/// The cache indexes live records only: a record leaves it when its last
/// holder releases it, so a hit never hands back freed memory, and the next
/// compile of that text compiles again.
struct Cache {
    /// Raw pointers, not references: [`release`] writes the record's count
    /// while the record is indexed here.
    slots: [*const Compiled; CACHE_SLOTS],
    used: usize,
    /// Compiled shaders that did not fit a slot.
    overflowed: u32,
}

static CACHE: Global<Cache> = Global::new(Cache { slots: [core::ptr::null(); CACHE_SLOTS], used: 0, overflowed: 0 });

/// Cache and memory state, for a status line: slots used, compiles that did
/// not fit one, `keep` bytes handed out, and the most scratch any compile has
/// needed. The last two are what sizes `store`'s constants at M4.
pub fn stats() -> (usize, u32, usize, usize) {
    // SAFETY: single-threaded by contract, as everywhere in this crate.
    let c = unsafe { CACHE.get() };
    (c.used, c.overflowed, store::keep_used(), store::scratch_peak())
}

/// The size of one cache record, for a harness accounting for what the keep
/// arena holds.
///
/// `Compiled` stays private; only its size escapes, and it escapes because
/// the alternative was a measurement that could not close. The arena's growth
/// per compile is the source text, this record, the code, the uniform table
/// and the two constant-file arrays; a report that names four of those five
/// and calls the remainder "unaccounted" is how one measurement went looking
/// for reflection names that were not there.
#[cfg(feature = "host-test")]
pub const fn compiled_record_bytes() -> usize {
    core::mem::size_of::<Compiled>()
}

/// Drop every compiled shader and the memory it lives in.
///
/// For a harness measuring one shader at a time. **Every `ShcShader` this
/// module has returned is dangling afterwards**; the cache is cleared in the
/// same call so that a later lookup cannot hand one back.
#[cfg(feature = "host-test")]
pub fn forget_compiled() {
    // SAFETY: single-threaded by contract, as the rest of this cache is.
    let c = unsafe { CACHE.get() };
    c.slots = [core::ptr::null(); CACHE_SLOTS];
    c.used = 0;
    c.overflowed = 0;
    super::store::reset_keep();
}

/// The runtime switches the PowerVR instruction selection reads
/// (`pvr_native_3d` bit 0, `pvr_native_array` bit 1, `pvr_native_cube` bit
/// 2, `shaderc::constants_appended` bit 3); 0 without the PowerVR. With the
/// Vivante, bits 3-6 are the lane-z literal knob's mode
/// (`vivante::knobs_lane_z::mode`, 0 unless a test set it, so the key is what
/// it was without the knob), bit 7 the colour-output knob and bit 0 the
/// loop-guard knob (`select::loop_unguarded`); no build has both GPUs.
fn switches_now() -> u8 {
    #[cfg(feature = "gpu-powervr")]
    let pvr = u8::from(crate::shaderc::native_3d_enabled())
        | (u8::from(crate::shaderc::native_array_enabled()) << 1)
        | (u8::from(crate::shaderc::native_cube_enabled()) << 2)
        | (u8::from(crate::shaderc::constants_appended()) << 3);
    #[cfg(not(feature = "gpu-powervr"))]
    let pvr = 0u8;
    #[cfg(feature = "gpu-vivante")]
    let pvr = pvr | (lane_z_switch() << 3);
    /* Bit 7: the colour-output knob (`vivante::knob_colorout_t1`), off
     * unless a test or its setter turned it on. */
    #[cfg(feature = "gpu-vivante")]
    let pvr = pvr | (u8::from(crate::vivante::knob_colorout_t1::on()) << 7);
    #[cfg(feature = "gpu-vivante")]
    let pvr = pvr | u8::from(crate::shaderc::online::select::loop_unguarded::on());
    pvr
}

/// The lane-z literal knob as a cache-key field of four bits (bits 3-6 of
/// the switches; bit 7 is the colour-output knob's): 0 (the profile's), 1,
/// 2, 3, 4, 5 for mode 10 (`fs-dp-split`), 6 for mode 11 (`vs-zw-split`), 7
/// for mode 12 (`dp-mul-mad`) or 8 for mode 13 (`vs-out-split`); any other
/// mode compiles as the profile's and keys as 0.
#[cfg(feature = "gpu-vivante")]
fn lane_z_switch() -> u8 {
    use crate::vivante::knobs_lane_z as k;
    match k::mode() {
        /* mode 11 (`vs-zw-split`) */
        k::LANE_Z_VS_ZW_SPLIT => 6,
        k::LANE_Z_LITERALS_IMMEDIATE => 1,
        k::LANE_Z_LITERALS_CONSTANT_FILE => 2,
        k::LANE_Z_LITERALS_CONSTANT_FILE_INT => 3,
        k::LANE_Z_FS_ZW_SPLIT => 4,
        k::LANE_Z_FS_DP_SPLIT => 5,
        /* mode 12 (`dp-mul-mad`) */
        k::LANE_Z_DP_MUL_MAD => 7,
        /* mode 13 (`vs-out-split`): the field's fourth bit, bit 6 */
        k::LANE_Z_VS_OUT_SPLIT => 8,
        _ => 0,
    }
}

fn cache_find(sha: &[u8; 32], stage: u32, blend_key: u32) -> Option<&'static Compiled> {
    let switches = switches_now();
    // SAFETY: single-threaded by contract.
    let c = unsafe { CACHE.get() };
    c.slots[..c.used]
        .iter()
        .filter(|p| !p.is_null())
        // SAFETY: an indexed record is live (release takes it out first).
        .map(|&p| unsafe { &*p })
        .find(|r| r.stage == stage && r.blend_key == blend_key && r.switches == switches && &r.sha == sha)
}

/// Take a freed record out of the index, so that its slot is free again.
fn cache_remove(rec: *const Compiled) {
    // SAFETY: single-threaded by contract.
    let c = unsafe { CACHE.get() };
    if let Some(i) = c.slots[..c.used].iter().position(|&p| core::ptr::eq(p, rec)) {
        c.used -= 1;
        c.slots[i] = c.slots[c.used];
        c.slots[c.used] = core::ptr::null();
    }
}

fn cache_put(rec: *const Compiled) {
    // SAFETY: single-threaded by contract.
    let c = unsafe { CACHE.get() };
    if c.used == CACHE_SLOTS {
        c.overflowed += 1;
        return;
    }
    c.slots[c.used] = rec;
    c.used += 1;
}

/// Forget every cached shader. Tests only: the records themselves stay
/// where they are, owned by whoever holds them.
#[cfg(feature = "host-test")]
#[doc(hidden)]
pub fn cache_clear() {
    // SAFETY: single-threaded by contract.
    let c = unsafe { CACHE.get() };
    c.slots = [core::ptr::null(); CACHE_SLOTS];
    c.used = 0;
    c.overflowed = 0;
}

/// Put a compiled shader, and the source behind it, in the keep arena the
/// compile has open, and close that arena as the record's extent.
///
/// The record starts with one reference, the caller's. `None` when the arena
/// is full (the transaction is dropped, so the compile keeps nothing); the
/// caller turns that into the log line that names the constant to raise.
/* only the tests publish without saying (the V3D's program record says its
 * fragment stage's sampler-state key, `link_program`) */
#[cfg(feature = "host-test")]
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn publish(
    txn: store::KeepTxn,
    sha: [u8; 32],
    stage: u32,
    blend_key: u32,
    source: &[u8],
    map: Option<&crate::shaderc::ShcAttribMap>,
    shader: ShcShader,
    kept: Kept,
) -> Result<&'static Compiled, usize> {
    publish_as(txn, sha, stage, blend_key, Glsl::of(source), None, map, Facts::plain(), shader, kept)
}

/// What a compile was asked for beyond its source, stage, blend key, zero
/// list and attribute map: each is a record of its own, and a record
/// compiled again (a blend variant, a link's substitution) keeps them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Facts<'a> {
    /// For a program whose vertex shader writes a constant W
    /// (`Compiled::w_constant`).
    w_constant: bool,
    /// A sampler-state variant (`Compiled::lod_key`).
    lod_key: LodKey,
    /// A vertex-input variant (`Compiled::vtx_key`).
    vtx_key: VtxKey,
    /// A uniform-value variant (`Compiled::uni_key`).
    uni_key: UniKey,
    /// The GC7000 stage's share of the constant file the two stages hold
    /// together, as the link leaves it (`shaderc::compile_const_regs`,
    /// [`link_checked`], [`vs_for_constant_file`]);
    /// [`crate::shaderc::CONST_REGS_FILE`] for every other compile.
    const_regs: u16,
    /// The `if` lowering (`Compiled::if_lowering`).
    if_lowering: IfLowering,
    /// The fragment shader's reads a vertex shader is built for
    /// (`Compiled::fs_reads`).
    fs_reads: FsReads<'a>,
    /// The vertex shader's constant lanes a fragment shader is compiled
    /// with (`Compiled::consts`).
    consts: LinkConsts,
    /// The program a stage was compiled for by the Mali's shader NIR path
    /// (`Compiled::snir`).
    snir: SnirPartner,
    /// The GC7000's varying rows a fragment shader is compiled with at the
    /// link ([`crate::shaderc::viv_rows`]); read back from the record's
    /// input list, so it needs no field of its own.
    viv_rows: VivRows,
}

impl Facts<'_> {
    /// A shader compiled from its source alone: nothing beyond it but the
    /// user's `if` lowering switch as it stands now.
    fn plain() -> Facts<'static> {
        Facts {
            w_constant: false,
            lod_key: LodKey::NONE,
            vtx_key: VtxKey::NONE,
            uni_key: UniKey::NONE,
            const_regs: crate::shaderc::CONST_REGS_FILE,
            if_lowering: crate::shaderc::if_lowering(),
            fs_reads: FsReads::NONE,
            consts: LinkConsts::NONE,
            snir: SnirPartner::NONE,
            viv_rows: VivRows::NONE,
        }
    }

    /// The facts `rec` was compiled with.
    fn of(rec: &Base) -> Facts<'static> {
        Facts {
            w_constant: rec.w_constant,
            lod_key: rec.lod_key,
            vtx_key: rec.vtx_key,
            uni_key: rec.uni_key,
            const_regs: rec.const_regs,
            if_lowering: rec.if_lowering,
            fs_reads: rec.fs_reads,
            consts: rec.consts,
            snir: rec.snir,
            viv_rows: rec.viv_rows,
        }
    }
}

/// The varying rows a fragment shader's record was compiled with (GC7000,
/// [`VivRows::of_fragment`], or [`VivRows::of_list`] for a record compiled
/// with the link's row-per-varying plan, `unshared`,
/// [`Compiled::viv_rows_unshared`]); NONE for every other record and GPU.
fn viv_rows_of(stage: u32, sh: &ShcShader, unshared: bool) -> VivRows {
    #[cfg(feature = "gpu-vivante")]
    if stage == SHC_STAGE_FRAGMENT {
        return if unshared { VivRows::of_list(&sh.viv) } else { VivRows::of_fragment(&sh.viv) };
    }
    let _ = (stage, sh, unshared);
    VivRows::NONE
}

/// Whether a fragment shader compiled with the varying rows `plan` holds the
/// row-per-varying layout that [`VivRows::of_fragment`] cannot tell from the
/// one a compile alone packs by itself ([`Compiled::viv_rows_unshared`]).
fn viv_rows_unshared(stage: u32, plan: &VivRows, sh: &ShcShader) -> bool {
    #[cfg(feature = "gpu-vivante")]
    if stage == SHC_STAGE_FRAGMENT && !plan.is_none() {
        return VivRows::of_fragment(&sh.viv).is_none();
    }
    let _ = (stage, plan, sh);
    false
}

/// The program a stage was compiled for by the Mali's shader NIR path
/// (feature `mali-shader-nir`, or a `host-test` build's thread that turned
/// the route on: `mali_codegen::shader_nir_route`; mali/snir/product.rs):
/// the record key of
/// the program's other stage as the link knew it, the vertex shader's for
/// the fragment shader and the fragment shader object's for the vertex
/// shader ([`snir_program_stage`]). Chained into the record key, so such
/// a record is never an old path's; a record compiled again from it (a
/// variant) is not made. None for every other compile.
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SnirPartner(Option<[u8; 32]>);

/// Without the shader NIR path: nothing, in no bytes.
#[cfg(not(all(feature = "gpu-mali", any(feature = "host-test", mali_snir))))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SnirPartner;

impl SnirPartner {
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    const NONE: SnirPartner = SnirPartner(None);
    #[cfg(not(all(feature = "gpu-mali", any(feature = "host-test", mali_snir))))]
    const NONE: SnirPartner = SnirPartner;
}

/// The constant varying lanes of a program's vertex shader that its
/// fragment shader is compiled with (the Mali's link, Mesa's
/// nir_opt_varyings: `mali::fs_constants`, `mali::compile_fs_for_vs`), at
/// the fragment shader's varying locations: two vertex shaders that fold
/// the same lanes into one fragment shader share its record, whatever
/// order each declares its varyings in.
#[cfg(feature = "gpu-mali")]
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LinkConsts(super::mali_codegen::FsConsts);

/// The constant varyings of a program's vertex shader that its fragment
/// shader reads as constants (the PowerVR's link, Mesa's `pco_link_nir`:
/// [`pvr_vs_for_fragment`], `lower::constant_varyings`): each fragment
/// varying location and its bits, in the order the link found them.
#[cfg(feature = "gpu-powervr")]
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LinkConsts {
    at: [(u8, [u32; 4]); codegen::PVR_MAX_LINK_CONSTS],
    n: u8,
    /// The varyings the two stages pass fewer components of than they
    /// declare, at the fragment shader's locations: the vertex record's own
    /// masks ([`FsReads::at`], `powervr::dead_lanes`).
    lanes: [(u8, u8); MAX_FS_READS],
    nlanes: u8,
}

/// No other GPU folds a vertex shader's constants into the fragment shader:
/// nothing, in no bytes.
#[cfg(not(any(feature = "gpu-mali", feature = "gpu-powervr")))]
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LinkConsts;

impl LinkConsts {
    #[cfg(feature = "gpu-mali")]
    const NONE: LinkConsts = LinkConsts(super::mali_codegen::FsConsts::NONE);
    #[cfg(feature = "gpu-powervr")]
    const NONE: LinkConsts =
        LinkConsts { at: [(0, [0; 4]); codegen::PVR_MAX_LINK_CONSTS], n: 0, lanes: [(0, 0); MAX_FS_READS], nlanes: 0 };
    #[cfg(not(any(feature = "gpu-mali", feature = "gpu-powervr")))]
    const NONE: LinkConsts = LinkConsts;

    /// The fragment locations and their constants.
    #[cfg(feature = "gpu-powervr")]
    fn as_slice(&self) -> &[(u8, [u32; 4])] {
        &self.at[..self.n as usize]
    }

    #[cfg(feature = "gpu-powervr")]
    pub fn is_none(&self) -> bool {
        self.n == 0 && self.nlanes == 0
    }

    /// The fragment locations and the components they pass.
    #[cfg(feature = "gpu-powervr")]
    fn lanes(&self) -> &[(u8, u8)] {
        &self.lanes[..self.nlanes as usize]
    }

    /// The bytes the record key chains for them, apart from [`Self::key`]'s:
    /// each varying's location and mask. None when every varying is whole.
    #[cfg(feature = "gpu-powervr")]
    fn lanes_key(&self) -> Option<[u8; 2 * MAX_FS_READS]> {
        if self.nlanes == 0 {
            return None;
        }
        let mut k = [0u8; 2 * MAX_FS_READS];
        for (d, &(loc, mask)) in k.as_chunks_mut::<2>().0.iter_mut().zip(self.lanes()) {
            *d = [loc, mask];
        }
        Some(k)
    }

    /// The bytes the record key chains ([`record_key`]): each varying's
    /// fragment location and its four lanes' bits. None for none, so every
    /// other key is the one it was.
    #[cfg(feature = "gpu-powervr")]
    fn key(&self) -> Option<[u8; 17 * codegen::PVR_MAX_LINK_CONSTS]> {
        if self.n == 0 {
            return None;
        }
        let mut k = [0u8; 17 * codegen::PVR_MAX_LINK_CONSTS];
        for (d, &(loc, bits)) in k.as_chunks_mut::<17>().0.iter_mut().zip(self.as_slice()) {
            d[0] = loc;
            for (b, w) in d[1..].as_chunks_mut::<4>().0.iter_mut().zip(bits) {
                *b = w.to_le_bytes();
            }
        }
        Some(k)
    }

    #[cfg(feature = "gpu-mali")]
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }
    /* the V3D links a program record, never `link_substituted` */
    #[cfg(not(any(feature = "gpu-mali", feature = "gpu-powervr", feature = "gpu-v3d")))]
    fn is_none(&self) -> bool {
        true
    }

    /// The bytes the record key chains ([`record_key`]): each lane's
    /// fragment location, component and fp32 bits. None for no lanes, so every
    /// other key is the one it was.
    #[cfg(feature = "gpu-mali")]
    fn key(&self) -> Option<[u8; 6 * super::mali_codegen::MAX_CONSTS]> {
        if self.is_none() {
            return None;
        }
        let mut k = [0u8; 6 * super::mali_codegen::MAX_CONSTS];
        for (d, &(loc, comp, bits)) in k.as_chunks_mut::<6>().0.iter_mut().zip(self.0.as_slice()) {
            d[0] = loc;
            d[1] = comp;
            d[2..].copy_from_slice(&bits.to_le_bytes());
        }
        Some(k)
    }
}

/// The varyings a program's fragment shader reads, which its vertex shader
/// is built for (the Mali's link, [`vs_for_fragment`]: Mesa's
/// nir_opt_varyings stores only what the fragment shader reads): a
/// location and a component mask each, and the fragment shader's
/// expressions the link moves into the vertex shader, as the bytes the
/// back end encodes them in (`mali::motion`): a slice, empty for every
/// other compile, so a record of any other GPU carries no room for them.
/// On the PowerVR ([`pvr_vs_for_fragment`]) the reads are the vertex
/// varying locations the program's vertex shader stores (the components
/// the fragment shader can use, 0xf for all: `powervr::dead_lanes`), and
/// `moved` the constants the link moved the other way, into the fragment
/// shader: [`PVR_MOVED_BYTES`] each, the vertex location and the four
/// lanes' bits ([`pvr_link_consts`] reads them at link).
/// In a record the slice is in its keep extent ([`publish_as`] copies it
/// there, as it copies the attribute map); the facts of a compile borrow
/// the caller's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct FsReads<'a> {
    /// Built for a program's fragment shader: the vertex shader stores
    /// `reads` and nothing else, none when there are none. False for every
    /// other compile (the shader's own outputs, all of them).
    program: bool,
    at: [(u8, u8); MAX_FS_READS],
    n: u8,
    moved: &'a [u8],
}

/// The varyings a fragment shader may read (the compilers keep 16 varying
/// locations).
const MAX_FS_READS: usize = 16;

/* `vs_for_fragment` copies a program's reads into the vertex record's key:
 * every varying the Mali compiler keeps has a place */
#[cfg(feature = "gpu-mali")]
const _: () = assert!(MAX_FS_READS >= super::mali_codegen::MAX_VARYINGS);

impl FsReads<'_> {
    const NONE: FsReads<'static> = FsReads { program: false, at: [(0, 0); MAX_FS_READS], n: 0, moved: &[] };

    fn reads(&self) -> &[(u8, u8)] {
        &self.at[..self.n as usize]
    }

    /// The bytes the record key chains ([`record_key`]): the count, then
    /// each read's location and mask. None for a shader not built for a
    /// program (`program` false), so every other key is the one it was; a
    /// program's vertex shader for no reads has the count 0. The moved
    /// expressions' bytes are chained after them, as they are.
    fn key(&self) -> Option<[u8; 2 * MAX_FS_READS + 1]> {
        if !self.program {
            return None;
        }
        let mut k = [0u8; 2 * MAX_FS_READS + 1];
        k[0] = self.n;
        for (i, (loc, mask)) in self.reads().iter().enumerate() {
            k[1 + 2 * i] = *loc;
            k[2 + 2 * i] = *mask;
        }
        Some(k)
    }
}

/// [`publish`], saying what else the shader was compiled for ([`Facts`]).
#[allow(clippy::too_many_arguments)]
fn publish_as(
    txn: store::KeepTxn,
    sha: [u8; 32],
    stage: u32,
    blend_key: u32,
    source: Glsl<'_>,
    text_kept: Option<&'static [u8]>,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    mut shader: ShcShader,
    kept: Kept,
) -> Result<&'static Compiled, usize> {
    let keep = store::keep();
    /* The room the compile had, for a refusal: read while `txn` still holds
     * the arena open. Read after it closed, `store::keep()` would open an
     * arena of its own over the largest free run, and name that run's size
     * (and leave that arena open). */
    let full = || keep.left();
    /* What the open arena hands out is good until the extent it becomes is
     * freed, which is after the last holder of the record lets go. */
    /* the text the compile kept ([`compact_into_keep`]), the record's or
     * row's it was compiled again from (held below, once the record is
     * made), or the text as it came */
    let (src, parent): (&'static [u8], *mut Compiled) = match (text_kept, source.shared) {
        (Some(t), _) => (t, core::ptr::null_mut()),
        (None, Some(s)) => (s.text, s.owner),
        (None, None) => (keep.alloc_copy(source.text).map_err(|_| full())?, core::ptr::null_mut()),
    };
    let attrib_map: Option<&'static crate::shaderc::ShcAttribMap> = match map {
        Some(m) => Some(&keep.alloc_copy(core::slice::from_ref(m)).map_err(|_| full())?[0]),
        None => None,
    };
    /* the moved expressions' bytes travel with the record the same way */
    let moved: &'static [u8] = match facts.fs_reads.moved {
        [] => &[],
        m => keep.alloc_copy(m).map_err(|_| full())?,
    };
    let fs_reads = FsReads { moved, ..facts.fs_reads };
    let rec = keep
        .alloc_filled(
            1,
            Compiled {
                magic: MAGIC,
                refs: 1,
                extent: store::KeepExtent::EMPTY,
                sha,
                stage,
                blend_key,
                switches: switches_now(),
                source: src,
                parent,
                source_sha: source.sha,
                w_constant: facts.w_constant,
                lod_key: facts.lod_key,
                vtx_key: facts.vtx_key,
                uni_key: facts.uni_key,
                const_regs: facts.const_regs,
                if_lowering: facts.if_lowering,
                shader: ShcShader::ZERO,
                blocks: kept.blocks,
                attrib_map,
                fs_reads,
                consts: facts.consts,
                snir: facts.snir,
                viv_rows_unshared: viv_rows_unshared(stage, &facts.viv_rows, &shader),
                backend_priv: shader.priv_,
            },
        )
        .map_err(|_| full())?;
    let rec_ptr = rec.as_mut_ptr();
    shader.priv_ = rec_ptr as *const c_void;
    let extent = txn.commit();
    if !parent.is_null() {
        // SAFETY: the record `source` was read from, live: the caller holds
        // a shader of it (or of a record that holds it) for the call.
        unsafe { (*parent).refs += 1 };
    }
    // SAFETY: `rec_ptr` is the one-element allocation just made, initialised
    // by `alloc_filled`, inside the extent just committed; this is the only
    // reference to it.
    let published: &'static mut Compiled = unsafe { &mut *rec_ptr };
    published.shader = shader;
    published.extent = extent;
    let published: &'static Compiled = published;
    cache_put(published);
    Ok(published)
}

/// The reflection row table row `u` was copied from, when the row's name
/// field cannot hold its name and `r` may be it: `r`'s name begins with the
/// 63 bytes the field kept and is at least that long, and the two agree in
/// every other field `reflect::uniform_rows` copies. The layout fields tell
/// apart two rows the field cannot (`<1,023 a's>.x` and `<1,023 a's>.y` are
/// one 63-byte prefix and two dword offsets); a sampler row's binding is its
/// own.
fn cut_row_is(u: &crate::shaderc::ShcUniform, r: &super::reflect::UniformRow<'_>) -> bool {
    let stored = crate::util::name_bytes(&u.name);
    r.name.as_bytes().starts_with(stored)
        && u.dword_off == r.dword_off
        && u.dwords == r.dwords
        && u.gl_type == r.gl_type
        && u.array_len == r.array_len
        && u.binding == r.binding
        && u.inner == r.inner
}

/// A name `field` cannot hold whole: as long as the field's bytes before its
/// NUL, or longer (`util::set_name` keeps the last byte for the NUL).
fn exceeds(field: &[core::ffi::c_char], name: &str) -> bool {
    name.len() + 1 >= field.len()
}

/// The whole names of the uniform table rows of `sh` whose 64-byte field
/// cannot hold them, from the reflection rows the table was made from
/// (`rows`, one stage's: `reflect::uniform_rows` wrote the table from them,
/// and a back end's filter keeps a subset in order). Every row of one stage
/// differs from every other in its dword offset or, for a sampler, its
/// binding, so the reflection row a table row was copied from is the one
/// [`cut_row_is`] finds. Two would be a defect of this rule: the compile is
/// refused (a back-end refusal, not a GL error) rather than the name
/// guessed.
fn keep_uniform_names(
    sh: &ShcShader,
    rows: &[super::reflect::UniformRow<'_>],
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Result<&'static [crate::shaderc::ShcLongName], KeepError> {
    let table = sh.uniform_table();
    let whole_of = |k: usize| -> Result<Option<&str>, KeepError> {
        let u = &table[k];
        if crate::util::name_bytes(&u.name).len() + 1 < u.name.len() {
            return Ok(None); /* the field holds the name whole */
        }
        let mut found: Option<&str> = None;
        for r in rows.iter().filter(|r| cut_row_is(u, r)) {
            match found {
                None => found = Some(r.name),
                Some(f) if f == r.name => {}
                Some(_) => return Err(KeepError::Ambiguous),
            }
        }
        /* the table row was written from one of these rows, so one is there */
        found.map(Some).ok_or(KeepError::Ambiguous)
    };
    let mut n = 0;
    for k in 0..table.len() {
        n += usize::from(whole_of(k)?.is_some());
    }
    keep_long_names(
        keep,
        n,
        (0..table.len()).filter_map(|k| Some((k, crate::shaderc::SHC_ATTRIB_NO_DECL, whole_of(k).ok()??))),
    )
}

/// Why [`keep_blocks`] could not keep a compile's tables.
#[derive(Clone, Copy, Debug)]
enum KeepError {
    /// The keep arena ran out.
    Full,
    /// A row's whole name could not be told ([`keep_uniform_names`]).
    Ambiguous,
}

impl KeepError {
    fn compile_error(self) -> CompileError {
        match self {
            KeepError::Full => CompileError::OutOfMemory { which: Which::Keep, left: store::keep().left() },
            /* never seen: the rule's own defect, refused rather than guessed */
            KeepError::Ambiguous => CompileError::NotImplemented(codegen::Stage::Abi),
        }
    }
}

/// `n` names, each a row, its declaration index and its whole name,
/// copied into the keep region; no allocation when there are none.
fn keep_long_names<'n>(
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
    n: usize,
    names: impl Iterator<Item = (usize, u8, &'n str)>,
) -> Result<&'static [crate::shaderc::ShcLongName], KeepError> {
    use crate::shaderc::ShcLongName;
    if n == 0 {
        return Ok(&[]);
    }
    let out = keep
        .alloc_filled(n, ShcLongName { row: 0, decl: crate::shaderc::SHC_ATTRIB_NO_DECL, name: "" })
        .map_err(|_| KeepError::Full)?;
    for (d, (row, decl, name)) in out.iter_mut().zip(names) {
        *d = ShcLongName {
            row: u16::try_from(row).map_err(|_| KeepError::Full)?,
            decl,
            name: keep.alloc_str(name).map_err(|_| KeepError::Full)?,
        };
    }
    Ok(out)
}

/// The whole names of the io rows of `sh` whose 32-byte fields cannot hold
/// them, from the names the back end wrote them with ([`codegen::RowNames`]),
/// copied into the keep region. An attribute row also keeps its index in
/// the source's declarations (`attribs`), which the link's map names it by
/// (`ShcAttribBinding::decl`); a declared row's is its own index.
fn keep_io_names(
    sh: &ShcShader,
    io: &codegen::RowNames<'_>,
    attribs: &[super::reflect::AttribRow<'_>],
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Result<crate::shaderc::ShcNames, KeepError> {
    use codegen::RowKind;
    let declared = crate::shaderc::declared(sh);
    /* the row's C field, for a row the shader has */
    let field = |kind: RowKind, i: usize| -> Option<&[core::ffi::c_char]> {
        match kind {
            RowKind::Varying => sh.varyings[..usize::from(sh.num_varyings).min(16)].get(i).map(|v| &v.name[..]),
            RowKind::Attrib => sh.attribs[..usize::from(sh.num_attribs).min(16)].get(i).map(|a| &a.name[..]),
            RowKind::Declared => declared.get(i).map(|d| &d.name[..]),
            #[cfg(feature = "gpu-vivante")]
            RowKind::VivIn => {
                sh.viv.in_[..usize::from(sh.viv.num_in).min(crate::shaderc::SHC_VIV_MAX_IO)].get(i).map(|v| &v.name[..])
            }
            #[cfg(feature = "gpu-vivante")]
            RowKind::VivOut => sh.viv.out[..usize::from(sh.viv.num_out).min(crate::shaderc::SHC_VIV_MAX_IO)]
                .get(i)
                .map(|v| &v.name[..]),
            #[cfg(not(feature = "gpu-vivante"))]
            RowKind::VivIn | RowKind::VivOut => None,
        }
    };
    let one = |kind: RowKind| {
        let list = io.list(kind);
        let long = |i: usize| field(kind, i).is_some_and(|f| exceeds(f, list[i]));
        let decl = |i: usize| match kind {
            RowKind::Attrib => attribs.iter().position(|a| a.name == list[i]).and_then(|d| u8::try_from(d).ok()),
            RowKind::Declared => u8::try_from(i).ok(),
            _ => None,
        };
        let n = (0..list.len()).filter(|&i| long(i)).count();
        let rows = (0..list.len()).filter(|&i| long(i));
        keep_long_names(keep, n, rows.map(|i| (i, decl(i).unwrap_or(crate::shaderc::SHC_ATTRIB_NO_DECL), list[i])))
    };
    Ok(crate::shaderc::ShcNames {
        varyings: one(RowKind::Varying)?,
        attribs: one(RowKind::Attrib)?,
        declared: one(RowKind::Declared)?,
        uniforms: &[],
        viv_in: one(RowKind::VivIn)?,
        viv_out: one(RowKind::VivOut)?,
    })
}

/// A compile's block table copied into the keep region, each member's row
/// resolved against the finished shader's uniform table by name (a back end
/// may filter rows, so the reflection's index is not the table's), with the
/// whole names the fixed name fields cannot hold ([`keep_uniform_names`],
/// [`keep_io_names`]): a member whose qualified row name the field cut
/// still finds its row. And the fragment outputs ([`keep_outputs`]).
fn keep_blocks(
    sh: &ShcShader,
    b: codegen::Blocks<'_>,
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Result<Kept, CompileError> {
    keep_blocks_or(sh, b, keep).map_err(KeepError::compile_error)
}

fn keep_blocks_or(
    sh: &ShcShader,
    codegen::Blocks { blocks, members, rows, table: table_stage, outputs, attribs, io }: codegen::Blocks<'_>,
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Result<Kept, KeepError> {
    use crate::shaderc::{ShcBlock, ShcBlockMember, ShcBlocks, SHC_BLOCK_NO_ROW};
    let outputs = keep_outputs(outputs, keep).ok_or(KeepError::Full)?;
    let table = sh.uniform_table();
    let mut names = keep_io_names(sh, &io, attribs, keep)?;
    names.uniforms = keep_uniform_names(sh, rows.get(table_stage).copied().unwrap_or(&[]), keep)?;
    let name_of = |k: usize| match crate::shaderc::ShcNames::find(names.uniforms, k) {
        Some(n) => n.name.as_bytes(),
        None => crate::util::name_bytes(&table[k].name),
    };
    /* The table rows declared as arrays, by name as the members below (a
     * back end filters rows; the V3D program's table holds both stages'). */
    let is_array = |k: usize| rows.iter().flat_map(|r| r.iter()).any(|r| r.is_array && r.name.as_bytes() == name_of(k));
    let arrays = keep_rows(keep, table.len(), is_array).ok_or(KeepError::Full)?;
    /* The table rows no stage's reflection row of that name uses. Both
     * stages' rows are asked, so a V3D program's table, which is the
     * fragment stage's, calls a row used when either stage uses it: never
     * unused where it is used. A row no reflection row names stays used. */
    let unused = keep_rows(keep, table.len(), |k| {
        let mut named = rows.iter().flat_map(|r| r.iter()).filter(|r| r.name.as_bytes() == name_of(k)).peekable();
        named.peek().is_some() && named.all(|r| !r.used)
    })
    .ok_or(KeepError::Full)?;
    if blocks.is_empty() {
        return Ok(Kept { blocks: ShcBlocks { arrays, unused, outputs, names, ..ShcBlocks::EMPTY } });
    }
    let kb = keep
        .alloc_filled(blocks.len(), ShcBlock { name: "", data_size: 0, first_member: 0, num_members: 0 })
        .map_err(|_| KeepError::Full)?;
    for (d, s) in kb.iter_mut().zip(blocks) {
        *d = ShcBlock {
            name: keep.alloc_str(s.name).map_err(|_| KeepError::Full)?,
            data_size: s.data_size,
            first_member: s.first_member,
            num_members: s.num_members,
        };
    }
    let zero = ShcBlockMember {
        name: "",
        row: SHC_BLOCK_NO_ROW,
        offset: 0,
        array_stride: 0,
        matrix_stride: 0,
        row_major: false,
        gl_type: 0,
        array_size: 0,
    };
    let km = keep.alloc_filled(members.len(), zero).map_err(|_| KeepError::Full)?;
    for (d, s) in km.iter_mut().zip(members) {
        let row_name = s.row_name;
        let row = (0..table.len()).find(|&k| name_of(k) == row_name.as_bytes()).map_or(SHC_BLOCK_NO_ROW, |k| k as u16);
        *d = ShcBlockMember {
            name: keep.alloc_str(s.name).map_err(|_| KeepError::Full)?,
            row,
            offset: s.offset,
            array_stride: s.array_stride,
            matrix_stride: s.matrix_stride,
            row_major: s.row_major,
            gl_type: s.gl_type,
            array_size: s.array_size,
        };
    }
    let kb: &'static [ShcBlock] = kb;
    Ok(Kept { blocks: ShcBlocks { blocks: kb, members: km, arrays, unused, outputs, names } })
}

/// A fragment shader's outputs (`reflect::OutputRow`) copied into the keep
/// region, as glGetFragDataLocation reads them; no allocation when there
/// are none (a vertex shader, an ES 1.00 one).
fn keep_outputs(
    outputs: &[super::reflect::OutputRow<'_>],
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Option<&'static [crate::shaderc::ShcFragOutput]> {
    use crate::shaderc::ShcFragOutput;
    if outputs.is_empty() {
        return Some(&[]);
    }
    let out = keep.alloc_filled(outputs.len(), ShcFragOutput { name: "", location: 0, array_size: 0 }).ok()?;
    for (d, o) in out.iter_mut().zip(outputs) {
        *d = ShcFragOutput {
            name: keep.alloc_str(o.name).ok()?,
            location: o.location,
            array_size: if o.is_array { o.count } else { 0 },
        };
    }
    Some(out)
}

/// The indices below `n` for which `pick` holds, in the keep region; no
/// allocation when there are none.
fn keep_rows(
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
    n: usize,
    pick: impl Fn(usize) -> bool,
) -> Option<&'static [u16]> {
    let count = (0..n).filter(|&k| pick(k)).count();
    if count == 0 {
        return Some(&[]);
    }
    let out = keep.alloc_filled(count, 0u16).ok()?;
    for (d, k) in out.iter_mut().zip((0..n).filter(|&k| pick(k))) {
        *d = k as u16;
    }
    Some(out)
}

/// The uniform blocks behind a shader: the online back end's record's, or
/// none (a table shader, or no record).
///
/// The draw path asks for this once per uniform row and varying it names
/// (`shaderc::uniform_row_name`, `varying_name`), so it reads the one field
/// and never builds a whole [`Base`] (two copies of about 400 bytes each,
/// 37 times a draw of a Mapbox layer: issue #29257).
pub fn blocks_of(sh: &ShcShader) -> crate::shaderc::ShcBlocks {
    match record_of(sh) {
        // SAFETY: a live record is valid until its last holder releases it,
        // and the caller holds `sh`.
        Some(p) => unsafe { (*p).blocks },
        None => crate::shaderc::precompiled::view(sh).map_or(crate::shaderc::ShcBlocks::EMPTY, |r| r.blocks),
    }
}

/// Whether this back end made `sh`: a live record of ours behind it, or a
/// row of the precompiled table (our compiler made it at build time).
pub fn is_ours(sh: &ShcShader) -> bool {
    base_of(sh).is_some()
}

/// The live record behind a shader this back end handed out.
///
/// `None` for a null `priv`, for one another back end set (it does not point
/// into the keep region), and for a record already freed. The GL core calls
/// [`retain`] and [`release`] on every shader it holds whichever back end
/// compiled it, so this is the check that keeps a table shader's `priv` from
/// being read as a record.
fn record_of(sh: &ShcShader) -> Option<*mut Compiled> {
    let p = sh.priv_ as *mut Compiled;
    if !store::in_keep(p as *const u8) || p.align_offset(core::mem::align_of::<Compiled>()) != 0 {
        return None;
    }
    // SAFETY: an aligned pointer into the keep region, which is a static that
    // outlives the process; a stale one reads whatever is there, and the
    // magic says whether that is a live record.
    (unsafe { (*p).magic } == MAGIC).then_some(p)
}

/// What the back end reads of a shader it handed out, whichever tier made
/// it: a keep record ([`Compiled`]) or a row of the precompiled table
/// (`super::precompiled`). A variant, a link's substitution and a
/// sampler-state question are asked of either the same way: the record key,
/// the source, the facts and the blocks come from here. A copy; its
/// references live as long as the record (or, for a row, the image).
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Base {
    pub sha: [u8; 32],
    stage: u32,
    blend_key: u32,
    pub source: &'static [u8],
    /// [`Compiled::source_sha`]; `None` for a precompiled row, whose
    /// `source` is the application's source itself (hashed when asked).
    pub source_sha: Option<[u8; 32]>,
    /// The record whose keep extent holds `source` ([`Compiled::parent`]);
    /// null for a precompiled row.
    owner: *mut Compiled,
    w_constant: bool,
    lod_key: LodKey,
    vtx_key: VtxKey,
    uni_key: UniKey,
    const_regs: u16,
    if_lowering: IfLowering,
    attrib_map: Option<&'static crate::shaderc::ShcAttribMap>,
    fs_reads: FsReads<'static>,
    pub consts: LinkConsts,
    snir: SnirPartner,
    viv_rows: VivRows,
}

impl Base {
    /// The attribute map the record was compiled with (the link's
    /// glBindAttribLocation map, `compile_vs_mapped_blocks`), if any: what
    /// another compile of the same program (the arch-7 one,
    /// src/mali/backend_jm.rs) places the attributes by.
    pub fn attrib_map(&self) -> Option<&'static crate::shaderc::ShcAttribMap> {
        self.attrib_map
    }

    /// A precompiled row, read as a record.
    fn of_row(r: crate::shaderc::precompiled::RowView) -> Base {
        Base {
            sha: r.sha,
            stage: r.stage,
            blend_key: r.blend_key,
            source: r.source,
            source_sha: None,
            owner: core::ptr::null_mut(),
            w_constant: r.w_constant,
            lod_key: r.lod_key,
            /* the table has no vertex-input or uniform-value variant */
            vtx_key: VtxKey::NONE,
            uni_key: UniKey::NONE,
            /* the table's rows are compiled with the whole file */
            const_regs: crate::shaderc::CONST_REGS_FILE,
            if_lowering: r.if_lowering,
            attrib_map: r.attrib_map,
            /* the table has no program's vertex shader */
            fs_reads: FsReads::NONE,
            consts: LinkConsts::NONE,
            snir: SnirPartner::NONE,
            viv_rows: r.viv_rows,
        }
    }

    fn of_record(r: &Compiled) -> Base {
        Base {
            sha: r.sha,
            stage: r.stage,
            blend_key: r.blend_key,
            source: r.source,
            source_sha: Some(r.source_sha),
            /* the record that holds the text: this one, or the one it
             * points at (never two links) */
            owner: if r.parent.is_null() { r as *const Compiled as *mut Compiled } else { r.parent },
            w_constant: r.w_constant,
            lod_key: r.lod_key,
            vtx_key: r.vtx_key,
            uni_key: r.uni_key,
            const_regs: r.const_regs,
            if_lowering: r.if_lowering,
            attrib_map: r.attrib_map,
            fs_reads: r.fs_reads,
            consts: r.consts,
            snir: r.snir,
            viv_rows: viv_rows_of(r.stage, &r.shader, r.viv_rows_unshared),
        }
    }

    /// The text to compile this shader again from ([`Compiled::glsl`]).
    fn glsl(&self) -> Glsl<'static> {
        /* a precompiled row's source is the application's own */
        Glsl {
            text: self.source,
            sha: self.source_sha.unwrap_or_else(|| sha256(self.source)),
            compact: self.source_sha.is_some(),
            shared: None,
        }
    }

    /// [`Base::glsl`] for a draw's variant ([`variant_of`]): the variant's
    /// record points at this text rather than copy it ([`Glsl::shared`]).
    fn variant_glsl(&self) -> Glsl<'static> {
        Glsl { shared: Some(Shared { text: self.source, owner: self.owner }), ..self.glsl() }
    }
}

/// The record or precompiled row behind a shader this back end handed out.
#[doc(hidden)]
pub fn base_of(sh: &ShcShader) -> Option<Base> {
    // SAFETY: a live record is valid until its last holder releases it, and
    // the caller holds `sh`.
    record_of(sh)
        .map(|p| Base::of_record(unsafe { &*p }))
        .or_else(|| crate::shaderc::precompiled::view(sh).map(Base::of_row))
}

/// The vertex-input key `sh` was compiled for ([`online_vertex_variant`]):
/// [`VtxKey::NONE`] for every other shader, a precompiled row's and one this
/// back end did not compile included. For the GL core's host tests, which
/// check the variant a draw took.
pub fn vtx_key_of(sh: &ShcShader) -> VtxKey {
    // SAFETY: a live record is valid until its last holder releases it, and
    // the caller holds `sh`.
    record_of(sh).map_or(VtxKey::NONE, |p| unsafe { (*p).vtx_key })
}

/// The GL core keeps one more copy of `sh`.
///
/// Nothing for a shader this back end did not compile: the table's live in
/// the image.
pub fn retain(sh: &ShcShader) {
    /* test builds: serialised with every compile and release (store::KeepTxn) */
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    if let Some(p) = record_of(sh) {
        // SAFETY: a live record; single-threaded by contract.
        unsafe { (*p).refs += 1 };
    }
}

/// The GL core lets go of one copy of `sh`; the last one gives the shader's
/// memory back to the keep region, and takes it out of the cache.
///
/// Every copy of that shader is dangling afterwards, which is why only the
/// last holder gets here.
pub fn release(sh: &ShcShader) {
    /* test builds: a release frees keep, and a test that holds the lock
     * counts keep; the rig's v3d_shutdown released on a thread that took no
     * lock (store::KeepTxn) */
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    let Some(p) = record_of(sh) else {
        return;
    };
    drop_holder(p);
}

/// Take one holder off record `p`; the last one frees it, and then lets go
/// of the record whose text it pointed at ([`Compiled::parent`]).
fn drop_holder(p: *mut Compiled) {
    let mut p = p;
    while !p.is_null() {
        // SAFETY: a live record (its holder is letting go); single-threaded
        // by contract.
        let rec = unsafe { &mut *p };
        debug_assert!(rec.magic == MAGIC && rec.refs > 0, "a live record with no holders");
        rec.refs = rec.refs.saturating_sub(1);
        if rec.refs != 0 {
            return;
        }
        cache_remove(p);
        let (extent, parent) = (rec.extent, rec.parent);
        rec.magic = 0;
        store::free_keep(extent);
        p = parent;
    }
}

/// The bytes of the keep region the record behind `sh` owns: `None` when it
/// is not a live record. Host tests only: `gl::program`'s region test, which
/// runs where a whole program compiles (the GC7000 build).
#[cfg(all(feature = "host-test", feature = "gpu-vivante"))]
#[doc(hidden)]
pub fn owned_bytes(sh: &ShcShader) -> Option<usize> {
    // SAFETY: a live record.
    record_of(sh).map(|p| unsafe { (*p).extent.bytes() })
}

/// How many holders the record behind `sh` has: `None` when it is not a live
/// record. Host tests only.
#[cfg(feature = "host-test")]
#[doc(hidden)]
pub fn holders(sh: &ShcShader) -> Option<u32> {
    // SAFETY: a live record.
    record_of(sh).map(|p| unsafe { (*p).refs })
}

/// One record of the cache as the build-time precompiler reads it
/// (`tools/precompile`): what a precompiled row carries besides the shader
/// itself -- the cache key the record is found by, and the facts the compile
/// read that are not in its source.
///
/// A copy, not the record: [`Compiled`] stays private. The references in it
/// point into the record's keep extent, so they are good until its last
/// holder releases it, as the shader's own pointers are.
pub struct RecordView {
    /// The cache key: the source's SHA-256 chained with the zeroed varyings,
    /// the attribute map and the facts, the `if` lowering among them when it
    /// is not the default ([`record_key`]).
    pub key: [u8; 32],
    pub stage: u32,
    pub blend_key: u32,
    /// The text the record keeps, without its NUL: what the preprocessor
    /// made of the source ([`super::pp::compact`]), or the source.
    pub source: &'static [u8],
    /// `Compiled::source_sha`: the SHA-256 of the application's source,
    /// which names the source the record was compiled from.
    pub source_sha: [u8; 32],
    /// `Compiled::w_constant`.
    pub w_constant: bool,
    /// `Compiled::lod_key`.
    pub lod_key: LodKey,
    /// `Compiled::if_lowering`.
    pub if_lowering: IfLowering,
    /// `Compiled::attrib_map`.
    pub attrib_map: Option<&'static crate::shaderc::ShcAttribMap>,
    /// The shader as this back end hands it out (`priv_` points at the record).
    pub shader: ShcShader,
    pub blocks: crate::shaderc::ShcBlocks,
}

/// Every record the cache indexes now, in slot order (not the order they
/// were compiled in: a freed record's slot takes the last one).
///
/// For the precompiler, which drives the entry points as the GL core would
/// and then reads back what they made. The cache indexes [`CACHE_SLOTS`]
/// records at most; one that did not fit is counted in [`stats`] (the second
/// value) and is not visited, so a caller that must see every record checks
/// that count.
///
/// A vertex-input variant ([`online_vertex_variant`]) is not visited: the
/// precompiled table has no row for one (its key depends on the arrays a
/// draw binds, not on the program), and a precompiled image's draws convert
/// such arrays in the GL core. Nor is a uniform-value variant
/// ([`uniform_variant`]): its key is the values a draw has. Nor is a
/// fragment shader compiled without its discards ([`LodKey::no_kill`]) or
/// a blend variant of one: a draw asks for it from the shader's plan
/// ([`kill_guards`]), which needs the source and which the table does not
/// record.
pub fn each_record(mut f: impl FnMut(&RecordView)) {
    // SAFETY: single-threaded by contract.
    let c = unsafe { CACHE.get() };
    for &p in c.slots[..c.used].iter().filter(|p| !p.is_null()) {
        // SAFETY: an indexed record is live (release takes it out first).
        let r = unsafe { &*p };
        if !r.vtx_key.is_none() || !r.uni_key.is_none() || r.lod_key.no_kill() {
            continue;
        }
        f(&RecordView {
            key: r.sha,
            stage: r.stage,
            blend_key: r.blend_key,
            source: r.source,
            source_sha: r.source_sha,
            w_constant: r.w_constant,
            lod_key: r.lod_key,
            if_lowering: r.if_lowering,
            attrib_map: r.attrib_map,
            shader: r.shader,
            blocks: r.blocks,
        });
    }
}

fn stage_name(stage: u32) -> &'static str {
    if stage == SHC_STAGE_VERTEX {
        "vertex"
    } else {
        "fragment"
    }
}

/// Write `err` into the compile log and give the errno it maps to.
///
/// The failures are kept apart on purpose. `-ENOTSUP` says the compiler cannot
/// do this yet; `-ENOMEM` says the keep region had no room now and
/// `-ENOSPC` that the program does not fit the scratch arena, each with the
/// constant to raise; and `-EINVAL` says the shader is wrong. An application, and a conformance
/// run, act differently on each; a build that reported all three the same way
/// would make "not implemented" indistinguishable from "your source is
/// invalid".
fn report(log: &mut CStrWriter, stage: u32, err: CompileError) -> i32 {
    match err {
        CompileError::NotImplemented(part) => {
            let _ = write!(
                log,
                "online shaderc: cannot compile this {} shader yet: {} is not implemented",
                stage_name(stage),
                part.describe()
            );
            -ENOTSUP
        }
        /* The keep region holds every compiled shader until it is deleted:
         * full now, it may have room once something is freed (-ENOMEM). The
         * scratch arena is reset for every compile, so a program that does not
         * fit it never will (-ENOSPC). */
        CompileError::OutOfMemory { which: Which::Keep, left } => {
            let _ = write!(
                log,
                "online shaderc: keep full on this {} shader: {} bytes free in its largest run, {} of {} bytes in use; raise {}",
                stage_name(stage),
                left,
                store::keep_in_use(),
                store::keep_size(),
                Which::Keep.knob()
            );
            -ENOMEM
        }
        CompileError::OutOfMemory { which: Which::Scratch, left } => {
            let _ = write!(
                log,
                "online shaderc: this {} shader does not fit the scratch arena ({} bytes left); raise {}",
                stage_name(stage),
                left,
                Which::Scratch.knob()
            );
            -ENOSPC
        }
        CompileError::Reentered => {
            let _ = log.write_str(
                "online shaderc: a compile was started inside a compile; the scratch arena is not reentrant",
            );
            -EINVAL
        }
        /* The front end's own diagnostic, in the shape an application that
         * scrapes `glGetShaderInfoLog` already expects and glslang itself
         * emits: `0:LINE: 'TOKEN' : message`. The token is what makes a log
         * bucketable -- without it every refusal of a kind is the same
         * string, and 1,841 of them were in one dEQP run. */
        CompileError::Rejected { line, tok, msg } => {
            let _ = write!(log, "0:{line}: '{}' : {msg}", tok.as_str());
            -EINVAL
        }
        /* A stage of the back half refused. This is a compiler defect, not a
         * shader defect, so it is -ENOTSUP with the stage and the reason named
         * rather than -EINVAL: telling an application its source is invalid
         * when the code generator could not express it would send the report
         * to the wrong place entirely. The Debug form carries which stage. */
        CompileError::BackEnd(e) => {
            let _ =
                write!(log, "online shaderc: the code generator refused this {} shader: {:?}", stage_name(stage), e);
            -ENOTSUP
        }
        CompileError::BadStage(s) => {
            let _ = write!(
                log,
                "online shaderc: stage {s} is neither vertex ({SHC_STAGE_VERTEX}) nor fragment ({SHC_STAGE_FRAGMENT})"
            );
            -EINVAL
        }
    }
}

/// The keep arena for one compile, at `end`; a refusal is reported in `log`
/// and returned as the errno.
fn open_keep(end: store::KeepEnd, stage: u32, log: &mut CStrWriter) -> Result<store::KeepTxn, i32> {
    match store::begin_keep_at(end) {
        Ok(t) => Ok(t),
        Err(store::KeepRefused::Open) => Err(report(log, stage, CompileError::Reentered)),
        Err(store::KeepRefused::NotLent) => {
            let _ = log.write_str(
                "online shaderc: no keep region: the image has not lent one (shc_online_lend_keep, sized by CONFIG_YAKOGL_SHADERC_KEEP_BYTES)",
            );
            Err(-ENOMEM)
        }
    }
}

/// Compile `glsl` for `stage` and `blend_key`, and cache the result, at
/// `end` of the keep region's largest free run (see [`store::KeepEnd`]).
fn compile_and_publish(
    stage: u32,
    glsl: Glsl<'_>,
    blend_key: u32,
    end: store::KeepEnd,
    log: &mut CStrWriter,
) -> Result<ShcShader, i32> {
    compile_and_publish_linked(stage, glsl, blend_key, &ZeroList::EMPTY, None, Facts::plain(), end, log)
}

/// [`compile_and_publish`] with the varyings in `zero` read as 0 (see
/// [`link_online`]), or a vertex shader with the attribute locations in
/// `map` ([`online_compile_vs_linked`]). The cache key covers the list and
/// the map, so the substituted shader and the plain one are two records.
/// `facts.w_constant`: a fragment shader for a program whose vertex shader
/// writes a constant W, compiled without exact gradients
/// (`shaderc::fs_w_constant`); `facts.lod_key`: a sampler-state variant
/// (`shaderc::compile_lod_key`). Each a record of its own too.
#[allow(clippy::too_many_arguments)]
fn compile_and_publish_linked(
    stage: u32,
    glsl: Glsl<'_>,
    blend_key: u32,
    zero: &ZeroList,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    end: store::KeepEnd,
    log: &mut CStrWriter,
) -> Result<ShcShader, i32> {
    let sha = record_key(glsl, zero, map, facts);
    if let Some(hit) = cached_or_precompiled(&sha, stage, blend_key) {
        return Ok(hit);
    }
    compile_and_publish_keyed(sha, stage, glsl, blend_key, zero, map, facts, end, log).map(|rec| rec.shader)
}

/// The look-up in front of every compile, in order: the keep cache (a copy
/// the caller holds, so it is retained), then the precompiled table (a row,
/// which nobody holds).
fn cached_or_precompiled(sha: &[u8; 32], stage: u32, blend_key: u32) -> Option<ShcShader> {
    if let Some(hit) = cache_find(sha, stage, blend_key) {
        /* The caller gets a copy, so it is a holder like any other. */
        retain(&hit.shader);
        return Some(hit.shader);
    }
    crate::shaderc::precompiled::find(sha, stage, blend_key)
}

/// The cache key of a record: the source's SHA-256, chained with everything
/// else the compile reads (the zeroed varyings, the attribute map, the
/// constant W, the sampler-state key, an `if` lowering other than the
/// default, the fragment shader's reads and moved expressions). The blend
/// key and the stage are the cache's other two keys. A record for an
/// arch-7 Mali (`mali_codegen::arch7_gpu`) is chained with that GPU too,
/// so it is never a Valhall record's (and every Valhall record keeps the
/// key it had).
fn record_key(
    glsl: Glsl<'_>,
    zero: &ZeroList,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
) -> [u8; 32] {
    let sha = record_key_of_facts(glsl, zero, map, facts);
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    if let Some(gpu) = super::mali_codegen::arch7_gpu() {
        let mut sha = sha;
        for extra in [&b"mali-arch7"[..], &gpu.to_le_bytes()[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        return sha;
    }
    sha
}

/// [`record_key`] of every build's facts.
fn record_key_of_facts(
    glsl: Glsl<'_>,
    zero: &ZeroList,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
) -> [u8; 32] {
    let reads_key = facts.fs_reads.key();
    let moved = facts.fs_reads.moved;
    let sha = crate::shaderc::record_key::record_key_of(
        glsl.sha,
        (zero.n != 0).then(|| zero.key()),
        map,
        facts.w_constant,
        facts.lod_key,
        facts.if_lowering,
        reads_key.as_ref().map(|k| &k[..]),
        (!moved.is_empty()).then_some(moved),
    );
    /* a vertex-input variant: chained as the facts below are, and only
     * when keyed, so every other record keeps the key it had (the
     * precompiled table's rows among them) */
    let sha = if facts.vtx_key.is_none() {
        sha
    } else {
        let mut words = [0u8; 16];
        let [lo, hi] = facts.vtx_key.words();
        words[..8].copy_from_slice(&lo.to_le_bytes());
        words[8..].copy_from_slice(&hi.to_le_bytes());
        let mut sha = sha;
        for extra in [&b"vtx-key"[..], &words[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        sha
    };
    /* a uniform-value variant: chained the same way, only when keyed */
    let sha = if facts.uni_key.is_none() {
        sha
    } else {
        let mut sha = sha;
        for extra in [&b"uni-key"[..], &facts.uni_key.bytes()[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        sha
    };
    /* a constant register budget the link gave a GC7000 stage: chained the
     * same way, only when given, so every other record keeps its key */
    let sha = if facts.const_regs == crate::shaderc::CONST_REGS_FILE {
        sha
    } else {
        let mut sha = sha;
        for extra in [&b"const-regs"[..], &facts.const_regs.to_le_bytes()[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        sha
    };
    /* a fragment shader compiled with the vertex shader's varying rows
     * (GC7000): chained only when it has them, as the precompiled table's
     * variants chain them (`record_key::chain_viv_rows`) */
    let sha = crate::shaderc::record_key::chain_viv_rows(sha, &facts.viv_rows);
    /* the components the link left in the varyings, chained the same way */
    #[cfg(feature = "gpu-powervr")]
    let sha = if let Some(k) = facts.consts.lanes_key() {
        let mut sha = sha;
        for extra in [&b"vs-lanes"[..], &k[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        sha
    } else {
        sha
    };
    /* the vertex shader's constant lanes a fragment shader is compiled with,
     * chained as record_key chains its facts: a fragment shader compiled for
     * one vertex shader is never the record of another */
    #[cfg(any(feature = "gpu-mali", feature = "gpu-powervr"))]
    if let Some(k) = facts.consts.key() {
        let mut sha = sha;
        for extra in [&b"vs-consts"[..], &k[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        return sha;
    }
    /* a stage of the shader NIR path's program: chained with its partner's
     * key, so it is never the record of the old path or of another program */
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    if let SnirPartner(Some(k)) = facts.snir {
        let mut sha = sha;
        for extra in [&b"snir-program"[..], &k[..]] {
            let mut both = [0u8; 64];
            both[..32].copy_from_slice(&sha);
            both[32..].copy_from_slice(&sha256(extra));
            sha = sha256(&both);
        }
        return sha;
    }
    sha
}

/// [`compile_and_publish_linked`] past its cache look-up, for the key
/// [`record_key`] gave.
#[allow(clippy::too_many_arguments)]
fn compile_and_publish_keyed(
    sha: [u8; 32],
    stage: u32,
    source: Glsl<'_>,
    blend_key: u32,
    zero: &ZeroList,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    end: store::KeepEnd,
    log: &mut CStrWriter,
) -> Result<&'static Compiled, i32> {
    /* The compile's keep arena. Dropped on every failure below, which gives
     * back whatever the code generator had already put in it. */
    let txn = open_keep(end, stage, log)?;
    let glsl = source.text;
    let names = zero.names();
    /* the switches the code generator reads, put back after the compile */
    struct Restore(bool, LodKey, IfLowering, VtxKey, UniKey, VivRows);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_fs_w_constant(self.0);
            crate::shaderc::set_compile_lod_key(self.1);
            crate::shaderc::set_compile_if_lowering(self.2);
            crate::shaderc::set_compile_vtx_key(self.3);
            crate::shaderc::set_compile_uni_key(self.4);
            crate::shaderc::set_compile_viv_rows(self.5);
        }
    }
    let _restore = Restore(
        crate::shaderc::set_fs_w_constant(facts.w_constant),
        crate::shaderc::set_compile_lod_key(facts.lod_key),
        crate::shaderc::set_compile_if_lowering(facts.if_lowering),
        crate::shaderc::set_compile_vtx_key(facts.vtx_key),
        crate::shaderc::set_compile_uni_key(facts.uni_key),
        crate::shaderc::set_compile_viv_rows(if stage == SHC_STAGE_FRAGMENT { facts.viv_rows } else { VivRows::NONE }),
    );
    /* the constant register budget the selection reads, put back too */
    struct RestoreRegs(u16);
    impl Drop for RestoreRegs {
        fn drop(&mut self) {
            crate::shaderc::set_compile_const_regs(self.0);
        }
    }
    let _restore_regs = RestoreRegs(crate::shaderc::set_compile_const_regs(facts.const_regs));
    let mut text_kept = None;
    let built = store::with_scratch(|scratch| {
        text_kept = compact_into_keep(scratch, source);
        /* a stage of a shader NIR program is made only with its program
         * ([`snir_program_stage`]); the old path does not compile it again */
        #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
        if facts.snir != SnirPartner::NONE {
            return Err(CompileError::BackEnd(codegen::BackEndError::Mali(
                super::mali_codegen::MaliError::ProgramVariant,
            )));
        }
        let compiled = match map {
            /* the Mali's vertex shader for a fragment shader's reads
             * (`vs_for_fragment`); the PowerVR's is below */
            #[cfg(feature = "gpu-mali")]
            None if facts.fs_reads.program => codegen::compile_vs_for_reads(
                glsl,
                facts.fs_reads.reads(),
                facts.fs_reads.moved,
                scratch,
                store::keep(),
            ),
            /* the Mali's link: a program's fragment shader with its vertex
             * shader's constant lanes folded in (`link_by_sources`). Never
             * with a zero list or a varying order (`mali::link`), which the
             * link does not ask for with the lanes */
            #[cfg(feature = "gpu-mali")]
            None if !facts.consts.is_none() => {
                if stage == SHC_STAGE_FRAGMENT && blend_key == 0 && names.is_empty() {
                    codegen::compile_fs_for_vs(glsl, facts.consts.0, scratch, store::keep())
                } else {
                    Err(constant_lanes_refused())
                }
            }
            /* the PowerVR's link: a program's vertex shader storing only
             * what its fragment shader reads, or that fragment shader with
             * the vertex shader's constants (`pvr_vs_for_fragment`); a draw's
             * variant of either keeps them (`Facts::of`) */
            #[cfg(feature = "gpu-powervr")]
            None if facts.fs_reads.program || !facts.consts.is_none() => {
                pvr_program_stage(stage, glsl, blend_key, names, None, facts, scratch)
            }
            None => {
                let plain = codegen::compile_linked_blocks(stage, glsl, blend_key, names, scratch, store::keep());
                #[cfg(feature = "gpu-mali")]
                let plain = or_without_consts(stage, glsl, plain, scratch);
                plain
            }
            /* the Mali's at the link's locations is built for the fragment
             * shader's reads as well (`vs_for_fragment` with the map) */
            #[cfg(feature = "gpu-mali")]
            Some(map) => {
                let reads = facts.fs_reads.program.then(|| facts.fs_reads.reads());
                codegen::compile_vs_mapped_blocks(glsl, map, reads, facts.fs_reads.moved, scratch, store::keep())
            }
            /* the PowerVR's at the link's locations, for the fragment
             * shader's reads as well (`pvr_vs_for_fragment` with the map) */
            #[cfg(feature = "gpu-powervr")]
            Some(map) => pvr_program_stage(stage, glsl, blend_key, names, Some(map), facts, scratch),
            #[cfg(not(any(feature = "gpu-mali", feature = "gpu-powervr")))]
            Some(map) => codegen::compile_vs_mapped_blocks(glsl, map, scratch, store::keep()),
        };
        compiled.and_then(|(sh, b)| {
            /* Copied out of the scratch while it is still lent. */
            let kept = keep_blocks(&sh, b, store::keep())?;
            Ok((sh, kept))
        })
    });
    let (shader, kept) = match built {
        Some(Ok(sb)) => sb,
        Some(Err(e)) => return Err(report(log, stage, e)),
        None => return Err(report(log, stage, CompileError::Reentered)),
    };
    match publish_as(txn, sha, stage, blend_key, source, text_kept, map, facts, shader, kept) {
        Ok(rec) => Ok(rec),
        Err(left) => Err(report(log, stage, CompileError::OutOfMemory { which: Which::Keep, left })),
    }
}

/// A PowerVR program's stage as `facts` say the link left it
/// ([`codegen::PvrLink`]): a vertex shader built for a fragment shader
/// stores the varying locations of `facts.fs_reads` and no other; a
/// fragment shader reads `facts.consts` as constants. Both pass the
/// components of the link's masks.
#[cfg(feature = "gpu-powervr")]
fn pvr_program_stage<'s>(
    stage: u32,
    glsl: &[u8],
    blend_key: u32,
    zero: &[&str],
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    scratch: &super::arena::Arena<'s>,
) -> Result<(ShcShader, codegen::Blocks<'s>), CompileError> {
    let mut keep = [false; 256];
    for &(loc, _) in facts.fs_reads.reads() {
        keep[loc as usize] = true;
    }
    let link = codegen::PvrLink {
        keep: (stage == SHC_STAGE_VERTEX && facts.fs_reads.program).then_some(&keep),
        consts: if stage == SHC_STAGE_FRAGMENT { facts.consts.as_slice() } else { &[] },
        lanes: if stage == SHC_STAGE_FRAGMENT { facts.consts.lanes() } else { facts.fs_reads.reads() },
    };
    codegen::compile_pvr_program_stage(stage, glsl, blend_key, zero, map, link, scratch, store::keep())
}

/// The Mali's refusal of a varying lane computed from no attribute, the
/// one the link's constant lanes answer.
#[cfg(feature = "gpu-mali")]
fn constant_lanes_refused() -> CompileError {
    CompileError::BackEnd(codegen::BackEndError::Mali(super::mali_codegen::MaliError::VaryingNotFromAttribute))
}

/// A vertex shader's own compile, `compiled`, on the Mali: refused for the
/// constant lanes it stores, or for two lanes of equal value, it is built
/// without them instead (`codegen::compile_vs_without_consts`), the layout
/// the link's fragment shader reads once they are folded into it
/// (`link_by_sources`; Mesa's link keeps the first of equal lanes,
/// `deduplicate_outputs`). The record only answers glCompileShader: the
/// program's vertex shader is built at link for the fragment shader's
/// reads ([`vs_for_fragment`]). The refusal stands when the shader has no
/// such lane; a shader refused without them too is refused by that name,
/// the form that is in the way once the lanes are not. Every other compile
/// is `compiled` itself.
#[cfg(feature = "gpu-mali")]
fn or_without_consts<'s>(
    stage: u32,
    glsl: &[u8],
    compiled: Result<(ShcShader, codegen::Blocks<'s>), CompileError>,
    scratch: &super::arena::Arena<'s>,
) -> Result<(ShcShader, codegen::Blocks<'s>), CompileError> {
    let link_lanes = |e: &CompileError| {
        *e == constant_lanes_refused()
            || *e
                == CompileError::BackEnd(codegen::BackEndError::Mali(super::mali_codegen::MaliError::VaryingDuplicate))
    };
    if stage != SHC_STAGE_VERTEX || !matches!(compiled, Err(ref e) if link_lanes(e)) {
        return compiled;
    }
    match codegen::vs_constants(glsl, scratch) {
        Ok(c) if !c.as_slice().is_empty() => codegen::compile_vs_without_consts(glsl, c, scratch, store::keep()),
        Ok(_) => compiled,
        Err(e) => Err(e),
    }
}

/// The constant varying lanes of vertex shader `vs` that the Mali's link
/// folds into the program's fragment shader `fs`, at `fs`'s varying
/// locations (`codegen::fs_constants`, Mesa's nir_opt_varyings):
/// [`LinkConsts::NONE`] when `fs` declares none of the varyings `vs`
/// stores them in. None when `vs` stores no such lane, or when the front
/// end cannot run here (the plain link then decides).
#[cfg(feature = "gpu-mali")]
fn link_consts_of(vs: &[u8], fs: &[u8]) -> Option<LinkConsts> {
    match store::with_scratch(|a| codegen::fs_constants(vs, fs, a)) {
        Some(Ok(c)) => c.map(LinkConsts),
        _ => None,
    }
}

/* ---- the three entry points of `struct shc_backend` ---------------------- */

#[doc(hidden)]
pub unsafe extern "C" fn online_compile(
    stage: u32,
    glsl: *const c_char,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    /* test builds: the cache is read before any keep transaction opens, so
     * the whole entry is serialised (store::KeepTxn) */
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: the caller passes a null log, or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if glsl.is_null() || out.is_null() {
        let _ = log.write_str("online shaderc: NULL source or output");
        return -EINVAL;
    }
    // SAFETY: glsl is a non-null NUL-terminated string (the GL layer's copy of
    // the application's source).
    let text = unsafe { cstr_bytes(glsl) };
    /* A shader object's record: the top of the region (store::KeepEnd). */
    match compile_and_publish(stage, Glsl::of(text), 0, store::KeepEnd::High, &mut log) {
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

/// The keep-free count ([`store::keep_frees`]) at which a draw's variant was
/// last refused for want of keep room. While the count has not moved,
/// nothing has been given back and the same compile would be refused again,
/// so a variant compile is refused at once instead of compiled in full on
/// every draw that asks for it.
static VARIANT_NO_ROOM_AT: Global<Option<u64>> = Global::new(None);

/// A draw's variant of `base` (at the program's end of the keep region),
/// whose record points at `base`'s text ([`Base::variant_glsl`]): from the
/// cache, or compiled, or refused at once with
/// [`crate::shaderc::VARIANT_NO_ROOM`] while the keep region is known to be
/// full (see [`VARIANT_NO_ROOM_AT`]).
fn variant_of(
    stage: u32,
    base: &Base,
    blend_key: u32,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    log: &mut CStrWriter,
) -> Result<ShcShader, i32> {
    let sha = record_key(base.glsl(), &ZeroList::EMPTY, map, facts);
    variant_keyed(sha, stage, base, blend_key, map, facts, log)
}

/// The part of the keep region a variant that only makes a draw faster
/// leaves free: the region's size divided by this (64 KiB of the board's
/// 1 MiB). A vertex-input variant ([`online_vertex_variant`]) or a
/// uniform-value one ([`uniform_variant`]) is refused with
/// [`crate::shaderc::VARIANT_NO_ROOM`] when it would leave less, and the
/// draw takes the program's own shader. The application's compiles get
/// that room back from the GL core, which gives such variants back when
/// one is refused (`gl::draw::with_keep_room`); the reserve is for the
/// compiles a draw cannot go without and that cannot wait for that (a
/// blend variant). Issue #29236: on the board, three uniform-value
/// variants of Streets' line shader filled the region and the next
/// application shader was refused.
pub const SPEED_VARIANT_RESERVE_DIV: usize = 16;

/// The keep-free count ([`store::keep_frees`]) at which a speed variant
/// was last refused for the reserve: until something is freed, the same
/// variant would be refused again, so it is refused at once.
static SPEED_NO_ROOM_AT: Global<Option<u64>> = Global::new(None);

/// A variant that only makes a draw faster ([`SPEED_VARIANT_RESERVE_DIV`]).
fn is_speed_variant(facts: &Facts<'_>) -> bool {
    !facts.vtx_key.is_none() || !facts.uni_key.is_none()
}

/// The keep bytes free now, against the reserve a speed variant leaves.
fn speed_reserve_left() -> bool {
    store::keep_size().saturating_sub(store::keep_in_use()) >= store::keep_size() / SPEED_VARIANT_RESERVE_DIV
}

/// [`variant_of`] for the record key `sha` its caller made.
fn variant_keyed(
    sha: [u8; 32],
    stage: u32,
    base: &Base,
    blend_key: u32,
    map: Option<&crate::shaderc::ShcAttribMap>,
    facts: Facts<'_>,
    log: &mut CStrWriter,
) -> Result<ShcShader, i32> {
    if let Some(hit) = cached_or_precompiled(&sha, stage, blend_key) {
        return Ok(hit);
    }
    let frees = store::keep_frees();
    let speed = is_speed_variant(&facts);
    // SAFETY: single-threaded by contract.
    let speed_no_room_at = unsafe { SPEED_NO_ROOM_AT.get() };
    if speed && (*speed_no_room_at == Some(frees) || !speed_reserve_left()) {
        let _ = write!(
            log,
            "online shaderc: a variant that only speeds a draw up leaves 1/{} of the keep region free ({} of {} bytes in use)",
            SPEED_VARIANT_RESERVE_DIV,
            store::keep_in_use(),
            store::keep_size()
        );
        return Err(crate::shaderc::VARIANT_NO_ROOM);
    }
    // SAFETY: single-threaded by contract.
    let no_room_at = unsafe { VARIANT_NO_ROOM_AT.get() };
    if *no_room_at == Some(frees) {
        let _ = write!(
            log,
            "online shaderc: keep full: nothing freed since a variant was last refused for room ({} of {} bytes in use); raise {}",
            store::keep_in_use(),
            store::keep_size(),
            Which::Keep.knob()
        );
        return Err(crate::shaderc::VARIANT_NO_ROOM);
    }
    let glsl = base.variant_glsl();
    let r =
        compile_and_publish_keyed(sha, stage, glsl, blend_key, &ZeroList::EMPTY, map, facts, store::KeepEnd::Low, log);
    if r.as_ref().err() == Some(&crate::shaderc::VARIANT_NO_ROOM) {
        *no_room_at = Some(frees);
    }
    let rec = r?;
    if speed && !speed_reserve_left() {
        /* it fitted, into the reserve: given back, and the draw takes the
         * program's own shader */
        release(&rec.shader);
        *speed_no_room_at = Some(store::keep_frees());
        let _ = write!(
            log,
            "online shaderc: a variant that only speeds a draw up leaves 1/{} of the keep region free ({} of {} bytes in use)",
            SPEED_VARIANT_RESERVE_DIV,
            store::keep_in_use(),
            store::keep_size()
        );
        return Err(crate::shaderc::VARIANT_NO_ROOM);
    }
    Ok(rec.shader)
}

/// The variant of a compiled fragment shader for one blend state.
///
/// Blending and colour masks are lowered into the fragment shader on this GPU,
/// so a blend state is a different binary from the same source — which is what
/// the offline table's `blend` list precompiles, one variant per state named
/// ahead of time whether a draw ever asks for it or not. Here there is no
/// list: the source is still in the `keep` arena, so whatever key a draw
/// actually asks for is compiled on demand and cached under that key.
#[doc(hidden)]
pub unsafe extern "C" fn online_blend_variant(
    fs: *const ShcShader,
    blend_key: u32,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    /* test builds: the cache is read before any keep transaction opens, so
     * the whole entry is serialised (store::KeepTxn) */
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: the caller passes a null log, or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if fs.is_null() || out.is_null() {
        let _ = log.write_str("online shaderc: NULL shader or output");
        return -EINVAL;
    }
    // SAFETY: fs is non-null and points at a shc_shader; read by value because
    // `out` may be the same object.
    let fs = unsafe { fs.read() };
    if blend_key == 0 {
        /* A copy the caller will release like any variant. */
        retain(&fs);
        // SAFETY: out is non-null and points at the caller's shc_shader.
        unsafe { out.write(fs) };
        return 0;
    }
    let Some(base) = base_of(&fs) else {
        let _ = log.write_str("online shaderc: a blend variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.stage != SHC_STAGE_FRAGMENT {
        let _ = log.write_str("online shaderc: a blend variant of a vertex shader");
        return -EINVAL;
    }
    match variant_of(SHC_STAGE_FRAGMENT, &base, blend_key, None, Facts::of(&base), &mut log) {
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

#[doc(hidden)]
pub unsafe extern "C" fn online_link(vs: *const ShcShader, fs: *mut ShcShader, log: *mut c_char, log_sz: usize) -> i32 {
    /* test builds: the cache is read before any keep transaction opens, so
     * the whole entry is serialised (store::KeepTxn) */
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    /* The V3D links a PROGRAM: the table-level rules first (they read the
     * two stages' reflection, which the program record replaces), then the
     * source-level rules and the program compile in `link_online`. */
    #[cfg(feature = "gpu-v3d")]
    {
        if vs.is_null() || fs.is_null() {
            // SAFETY: the caller passes a null log or one valid for log_sz bytes.
            let _ = unsafe { CStrWriter::new(log, log_sz) }.write_str("online shaderc: NULL shader to link");
            return -EINVAL;
        }
        // SAFETY: the caller's contract, passed straight through.
        let rc = unsafe { crate::shaderc::link::link_shaders_v3d(vs, fs, log, log_sz, "online shaderc") };
        if rc != 0 {
            return rc;
        }
        // SAFETY: as below.
        unsafe { link_online(&*vs, &mut *fs, &mut CStrWriter::new(log, log_sz)) }
    }
    #[cfg(not(feature = "gpu-v3d"))]
    if !vs.is_null() && !fs.is_null() {
        // SAFETY: the caller passes a null log or one valid for log_sz bytes;
        // `vs` and `fs` are distinct valid shaders (the struct's contract).
        let rc = unsafe { link_online(&*vs, &mut *fs, &mut CStrWriter::new(log, log_sz)) };
        if rc != 0 {
            return rc;
        }
    }
    // SAFETY: the caller's contract, passed straight through.
    #[cfg(feature = "gpu-powervr")]
    return unsafe { crate::shaderc::link::link_shaders(vs, fs, log, log_sz, "online shaderc") };
    // SAFETY: as above.
    #[cfg(feature = "gpu-vivante")]
    return unsafe { crate::shaderc::link::link_shaders_viv(vs, fs, log, log_sz, "online shaderc") };
    /* the Mali pairs the two stages' varying layouts (mali/link.rs
     * `link_shaders_mali`) */
    // SAFETY: as above.
    #[cfg(feature = "gpu-mali")]
    return unsafe { (super::mali_codegen::codegen().link)(vs, fs, log, log_sz, "online shaderc") };
}

/* ---- the link rules only the sources can answer ------------------------ */

/// The most varyings one link substitutes: one per fragment input.
const MAX_ZERO: usize = 16;

/// Fragment varyings to read as 0, by their whole names. Each name is the
/// fragment shader's own (`shaderc::varying_name`), borrowed from the
/// shader the link holds for as long as the list lives (`'f`): the front
/// end's copy is in a scratch arena that is gone before the substituted
/// compile starts.
struct ZeroList<'f> {
    names: [&'f str; MAX_ZERO],
    n: usize,
}

impl<'f> ZeroList<'f> {
    const EMPTY: ZeroList<'static> = ZeroList { names: [""; MAX_ZERO], n: 0 };

    fn push(&mut self, name: &'f str) -> bool {
        if self.n == MAX_ZERO {
            return false;
        }
        self.names[self.n] = name;
        self.n += 1;
        true
    }

    /// The names.
    fn names(&self) -> &[&'f str] {
        &self.names[..self.n]
    }

    /// The list for the cache key: the SHA-256 of each name and a NUL.
    fn key(&self) -> [u8; 32] {
        let mut h = crate::shaderc::sha256::Sha256::new();
        for name in self.names() {
            h.update(name.as_bytes());
            h.update(&[0]);
        }
        h.finalize()
    }
}

/// Every fragment input's varying name, whole (`shaderc::varying_name`,
/// `viv_in_name`), whether fed or not.
fn each_input<'f>(fs: &'f ShcShader, mut f: impl FnMut(&'f [u8])) {
    #[cfg(feature = "gpu-vivante")]
    for i in 0..usize::from(fs.viv.num_in).min(crate::shaderc::SHC_VIV_MAX_IO) {
        f(base_name(crate::shaderc::viv_in_name(fs, i)));
    }
    #[cfg(not(feature = "gpu-vivante"))]
    for i in 0..usize::from(fs.num_varyings).min(fs.varyings.len()) {
        f(base_name(crate::shaderc::varying_name(fs, i)));
    }
}

/// `m[1]` -> `m`: the varying a per-column input belongs to.
fn base_name(name: &[u8]) -> &[u8] {
    match (name.last(), name.iter().rposition(|&b| b == b'[')) {
        (Some(b']'), Some(i)) => &name[..i],
        _ => name,
    }
}

/// The link rules that need the two SOURCES, which only this back end has
/// (the compiled tables say what a stage writes and reads, not what it
/// declares). Runs before the table-level pairing in `shaderc::link`, on the
/// fragment shader the program holds; 0, or -EINVAL (a link error) or
/// -ENOTSUP (a refusal) with the log written.
///
/// * **Section 4.3.5.** A varying the fragment shader reads must be DECLARED
///   by the vertex shader, with the same type. Declared and never written is
///   legal: the fragment shader is recompiled with that varying read as 0
///   ([`super::lower::zero_varyings`]) and `*fs` becomes that shader -- the
///   caller's reference to the old one is released and it holds the new.
///   Never declared is the link error, and the log says "not declared".
/// * **Section 4.3.4** (one uniform name space: the same name must have the
///   same type in both stages) **and 4.5.3** (the same uniform must have the
///   same precision). A struct uniform's type is its whole declaration --
///   every member's name, type and resolved precision, used or not -- so a
///   member one stage lacks, or declares `lowp` where the other has
///   `mediump`, is a mismatch even when no stage reads it. For a plain
///   uniform the precision is compared when BOTH stages use it, which is
///   the rule Mesa applies to GLSL ES 1.00: a vertex shader's default
///   `highp` against a fragment shader's `mediump` for an idle uniform is
///   too common in shipping ES 2.0 code to refuse.
///
/// A shader this back end did not compile (no record) is left to the table
/// rules alone.
fn link_online(vs: &ShcShader, fs: &mut ShcShader, log: &mut CStrWriter) -> i32 {
    let (Some(vr), Some(fr)) = (base_of(vs), base_of(fs)) else {
        /* On the V3D the program's code exists only if this back end builds
         * it from the two sources; with no record there is nothing to build
         * from, and a program without code must not link. */
        #[cfg(feature = "gpu-v3d")]
        {
            let _ =
                log.write_str("online shaderc: a shader of this program was not compiled by the in-process compiler");
            /* a valid program this back end cannot build: a refusal */
            return -ENOTSUP;
        }
        #[cfg(not(feature = "gpu-v3d"))]
        return 0;
    };
    /* The verdict the precompiled table recorded for this link, when it has
     * one: what the source-level rules below decided when the generator ran
     * them on the same two records, and the fragment shader the link left
     * in the program. The table-level rules still run (shaderc::link). */
    #[cfg(not(feature = "gpu-v3d"))]
    if let Some(linked) = crate::shaderc::precompiled::linked(&vr.sha, &fr.sha, fr.blend_key) {
        if linked != fr.sha {
            match crate::shaderc::precompiled::find(&linked, SHC_STAGE_FRAGMENT, fr.blend_key) {
                Some(sh) => {
                    let old = *fs;
                    *fs = sh;
                    release(&old);
                }
                /* a verdict whose row is gone: decide it again below */
                None => return link_by_sources(vs, &vr, &fr, fs, log),
            }
        }
        /* a pair whose two constant files do not fit: decided again from
         * the sources, whose zero list the fragment shader's budgeted
         * compile needs ([`link_checked`]) */
        #[cfg(feature = "gpu-vivante")]
        if crate::vivante::shader::constant_files_fit(vs, fs).is_err() {
            return link_by_sources(vs, &vr, &fr, fs, log);
        }
        return link_checked(vs, fs, &ZeroList::EMPTY, log);
    }
    link_by_sources(vs, &vr, &fr, fs, log)
}

/// The name of a uniform block both stages declare, but not alike (GLSL ES
/// 3.00 section 4.3.7): another packing, another block-level matrix layout,
/// or members that differ in count, order, name, type, array size, an
/// explicit precision, or (for a matrix or struct) the effective
/// `row_major`. The instance name may differ. A block only one stage
/// declares is fine. None when the blocks agree or a source does not parse
/// (the front end already accepted both, so that is scratch exhaustion).
fn block_mismatch<'a>(a: &super::arena::Arena<'a>, texts: [&[u8]; 2]) -> Option<&'a str> {
    use super::ast::{Ast, BaseType, Expr, Member, TypeSpec};
    let parse = |src: &[u8]| -> Option<Ast<'a>> {
        let src = a.alloc_str(core::str::from_utf8(src).ok()?).ok()?;
        let pre = super::pp::preprocess(a, src).ok()?;
        super::parser::parse(a, pre.tokens).ok()
    };
    let (va, fa) = (parse(texts[0])?, parse(texts[1])?);
    let len = |ast: &Ast<'_>, t: &TypeSpec<'_>| match t.array_len.map(|e| ast.expr(e)) {
        Some(Expr::IntLit(n)) => Some(*n),
        _ => None,
    };
    for vb in va.blocks {
        let Some(fb) = fa.blocks.iter().find(|b| b.name == vb.name) else {
            continue;
        };
        let (vm, fm): (&[Member<'_>], &[Member<'_>]) =
            (&va.members[vb.members.indices()], &fa.members[fb.members.indices()]);
        let mut differs = vb.packing != fb.packing || vb.row_major != fb.row_major || vm.len() != fm.len();
        for (x, y) in vm.iter().zip(fm) {
            let layout = matches!(x.ty.base, BaseType::Mat(..) | BaseType::Struct(_));
            differs |= x.name != y.name
                || x.ty.base != y.ty.base
                || x.ty.is_array() != y.ty.is_array()
                || len(&va, &x.ty) != len(&fa, &y.ty)
                || (x.ty.precision != y.ty.precision
                    && x.ty.precision != super::ast::Precision::Default
                    && y.ty.precision != super::ast::Precision::Default)
                || (layout && x.row_major.unwrap_or(vb.row_major) != y.row_major.unwrap_or(fb.row_major));
        }
        if differs {
            return Some(vb.name);
        }
    }
    None
}

/// The link rules decided from the two sources: the uniforms' types and
/// precisions, the varyings', the uniform blocks' and the varying budget
/// ([`link_online`] has them). `vi` and `fi` are the stages' reflections with
/// the uniforms as declared, of the records `vr` and `fr`, `module` a stage's IR
/// (None: the scratch ran out, and the table rules still apply), and `fs`
/// the program's fragment shader. The varyings that shader reads as 0,
/// whether every varying is affine, and the constants it takes; Err: the
/// link's return code, with the log written.
fn link_rules<'a, 'f>(
    a: &super::arena::Arena<'a>,
    [vi, fi]: [&super::reflect::Reflection<'a>; 2],
    [vr, fr]: [&Base; 2],
    module: &dyn Fn(super::sema::Stage) -> Option<ir::Module<'a>>,
    fs: &'f ShcShader,
    log: &mut CStrWriter,
) -> Result<(ZeroList<'f>, bool, LinkConsts), i32> {
    use super::sema::Stage;
    for fu in fi.declared {
        let Some(vu) = vi.declared.iter().find(|v| v.name == fu.name) else {
            continue;
        };
        if vu.ty != fu.ty {
            let _ = write!(
                log,
                "online shaderc: uniform '{}' has another type or precision in each stage (GLSL ES 1.00 \
                 sections 4.3.4, 4.5.3): vertex '{}', fragment '{}'",
                fu.name, vu.ty, fu.ty
            );
            return Err(-EINVAL);
        }
        if vu.precision != fu.precision && vu.used && fu.used {
            let _ = write!(
                log,
                "online shaderc: uniform '{}' has another precision in each stage (GLSL ES 1.00 section \
                 4.3.4): vertex {:?}, fragment {:?}",
                fu.name, vu.precision, fu.precision
            );
            return Err(-EINVAL);
        }
    }

    /* GLSL ES 3.00 sections 4.3.9 and 4.3.7: a varying keeps its
     * interpolation qualifier across the stages (`flat` against none is
     * a mismatch; `smooth` is the default, so it equals none), and a
     * uniform block of one name is declared alike in both. ES 1.00 has
     * neither, so only an ES 3.00 pair is looked at. */
    if vi.es3 && fi.es3 {
        for fv in fi.varyings {
            let Some(vv) = vi.varyings.iter().find(|v| v.name == fv.name) else {
                continue;
            };
            if (vv.interp == ir::INTERP_FLAT) != (fv.interp == ir::INTERP_FLAT) {
                let _ = write!(
                    log,
                    "online shaderc: varying '{}' has different interpolation qualifiers in the vertex and \
                     fragment shaders (GLSL ES 3.00 section 4.3.9)",
                    fv.name
                );
                return Err(-EINVAL);
            }
        }
        let blocks = !vi.blocks.is_empty() && !fi.blocks.is_empty();
        if let Some(name) = blocks.then(|| block_mismatch(a, [vr.source, fr.source])).flatten() {
            let _ = write!(
                log,
                "online shaderc: uniform block '{name}' is declared differently in the vertex and fragment \
                 shaders (GLSL ES 3.00 section 4.3.7)"
            );
            return Err(-EINVAL);
        }
    }

    let mut zero = ZeroList::EMPTY;
    /* Uses means STATICALLY uses: a load of one of its locations
     * anywhere in the fragment IR, taken or not. Decided from the IR
     * the front end gives, because the compiled shader does not keep a
     * read under a constant false condition (`dead_branch`): dEQP
     * `linkage.varying_type_mismatch_1` reads its varying only under
     * `if (false)`. A varying the record lists counts too. */
    let Some(fl) = module(Stage::Fragment) else {
        return Ok((ZeroList::EMPTY, false, LinkConsts::NONE));
    };
    let statically_read = |name: &str| {
        fl.inputs
            .iter()
            .filter(|d| d.kind == ir::IoKind::Varying && base_name(d.name.as_bytes()) == name.as_bytes())
            .any(|d| {
                fl.instrs
                    .iter()
                    .any(|op| matches!(op, ir::Op::LoadInput { slot: ir::IoSlot::Varying(l), .. } if *l == d.location))
            })
    };
    let listed = |name: &str| {
        let mut found = false;
        each_input(fs, |n| found |= n == name.as_bytes());
        found
    };
    let mut bad: Option<(&str, bool)> = None;
    for fv in fi.varyings.iter().filter(|v| statically_read(v.name) || listed(v.name)) {
        match vi.varyings.iter().find(|v| v.name == fv.name) {
            None => bad = Some((fv.name, true)),
            Some(vv) if vv.gl_type != fv.gl_type || vv.count != fv.count => bad = Some((fv.name, false)),
            Some(_) => continue,
        }
        break;
    }
    if let Some((name, undeclared)) = bad {
        let _ = write!(
            log,
            "online shaderc: fragment varying '{}' is {}; GLSL ES 1.00 section 4.3.5: a varying the \
             fragment shader uses must be declared by the vertex shader, with the same type",
            name,
            if undeclared {
                "not declared in the vertex shader"
            } else {
                "declared with another type in the vertex shader"
            }
        );
        return Err(-EINVAL);
    }
    /* The varying budget (GLSL ES 1.00 Appendix A 7), against the
     * MAX_VARYING_VECTORS the GL reports. Only the sources know the
     * varyings' types: the compiled tables list components per
     * location, and a mat2 and a vec2[2] read the same there. */
    if let Err(unfit) = super::reflect::varying_budget(vi, fi, crate::gl::context::MAX_VARYING_VECTORS) {
        let _ = write!(log, "online shaderc: link error: {unfit}");
        return Err(-EINVAL);
    }

    /* Written means STATICALLY written: some store to one of its
     * locations anywhere in the vertex IR, taken or not. Decided from
     * the IR and not from the compiled tables, because the tables differ
     * by GPU -- the PowerVR lists a declared, unwritten varying as an
     * output (its register is never written, so the fragment shader
     * would read whatever was there), the GC7000 omits it. */
    let Some(vl) = module(Stage::Vertex) else {
        return Ok((ZeroList::EMPTY, false, LinkConsts::NONE));
    };
    /* A constant W (the vertex shader's gl_Position.w, strictly: see
     * ir::Module::constant_position_w) makes every varying affine: the
     * fragment shader is then compiled without exact gradients, when it
     * has any (PowerVR, shaderc::pvr_proj_lod). */
    #[cfg(feature = "gpu-powervr")]
    let affine = vl.constant_position_w().is_some() && super::powervr::select::samples_with_plane_gradients(&fl);
    #[cfg(not(feature = "gpu-powervr"))]
    let affine = false;
    /* the constants the program's vertex shader no longer stores
     * (`pvr_vs_for_fragment`), at the fragment shader's locations */
    #[cfg(feature = "gpu-powervr")]
    let consts = pvr_link_consts(vr, &vl, &fl);
    #[cfg(not(feature = "gpu-powervr"))]
    let consts = LinkConsts::NONE;
    let written = |name: &str| {
        vl.outputs
            .iter()
            .filter(|o| o.kind == ir::IoKind::Varying && base_name(o.name.as_bytes()) == name.as_bytes())
            .any(|o| {
                vl.instrs.iter().any(
                    |op| matches!(op, ir::Op::StoreOutput { slot: ir::IoSlot::Varying(l), .. } if *l == o.location),
                )
            })
    };
    let mut full = false;
    each_input(fs, |name| {
        let Some(fv) = fi.varyings.iter().find(|v| v.name.as_bytes() == name) else {
            return;
        };
        /* Declared (checked above) and never written: read as 0. The
         * list keeps the shader's own copy of the name (the record's),
         * which outlives this scratch; it is `fv.name`, so UTF-8. */
        if !written(fv.name) {
            let Ok(name) = core::str::from_utf8(name) else { return };
            if !zero.names().contains(&name) && !zero.push(name) {
                full = true;
            }
        }
    });
    if full {
        /* More than the table can hold: leave it to the table rules,
         * which refuse it by name rather than half-substitute. */
        return Ok((ZeroList::EMPTY, affine, consts));
    }
    Ok((zero, affine, consts))
}

/// The front end run on the two sources of the records `vr` and `fr`, and
/// [`link_rules`] on what it gives. None: the scratch arena is taken.
fn source_verdict<'f>(
    vr: &Base,
    fr: &Base,
    fs: &'f ShcShader,
    log: &mut CStrWriter,
) -> Option<Result<(ZeroList<'f>, bool, LinkConsts), i32>> {
    store::with_scratch(|a| {
        let text = |t: &[u8]| core::str::from_utf8(t).ok().and_then(|s| a.alloc_str(s).ok());
        use super::sema::Stage;
        /* Both sources compiled, so neither can fail here short of running
         * out of scratch -- and then the table rules still apply. */
        let read = |stage, src: &[u8]| super::reflect::interface(a, stage, text(src)?).ok();
        let (Some(vi), Some(fi)) = (read(Stage::Vertex, vr.source), read(Stage::Fragment, fr.source)) else {
            return Ok((ZeroList::EMPTY, false, LinkConsts::NONE));
        };
        let module = |stage| {
            let i = if stage == Stage::Vertex { &vi } else { &fi };
            i.lowered(a).ok().map(|l| l.module)
        };
        link_rules(a, [&vi.reflection, &fi.reflection], [vr, fr], &module, fs, log)
    })
}

/// [`link_online`] past the precompiled verdict: the rules decided from the
/// two sources (the front end runs).
fn link_by_sources(vs: &ShcShader, vr: &Base, fr: &Base, fs: &mut ShcShader, log: &mut CStrWriter) -> i32 {
    /* an arch-7 Mali: the program compiled for the GPU here, from the two
     * sources (Mesa's link runs nir_opt_varyings on them, which the
     * Bifrost compile's pipeline does); its undefs are the varyings the
     * zero list has elsewhere */
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    if let Some(gpu) = super::mali_codegen::arch7_gpu() {
        return arch7_program(vs, vr, fr, gpu, fs, log);
    }
    /* the V3D's program link reads the two records, not the shaders */
    #[cfg(feature = "gpu-v3d")]
    let _ = vs;
    #[cfg(feature = "gpu-mali")]
    let (vsrc, fsrc) = (vr.source, fr.source);
    let fs_copy = *fs;
    let verdict = source_verdict(vr, fr, &fs_copy, log);
    let (zero, affine, consts) = match verdict {
        Some(Ok(z)) => z,
        Some(Err(rc)) => return rc,
        /* A compile inside a compile. Elsewhere the table rules still apply
         * and the link goes on; on the V3D the program cannot be built, so
         * the link fails with the reason. */
        #[cfg(feature = "gpu-v3d")]
        None => return report(log, SHC_STAGE_FRAGMENT, CompileError::Reentered),
        #[cfg(not(feature = "gpu-v3d"))]
        None => return 0,
    };
    #[cfg(feature = "gpu-v3d")]
    {
        let _ = (affine, consts);
        link_program(vr, fr, &zero, fs, log)
    }
    #[cfg(not(feature = "gpu-v3d"))]
    {
        /* The Mali's link (Mesa's nir_opt_varyings): the vertex shader's
         * constant lanes are folded into the fragment shader, which then
         * reads the lanes left; the program's vertex shader was built for
         * that fragment shader's reads (`vs_for_fragment`). Not with a zero
         * list: a vertex shader that leaves a varying unwritten is refused
         * at its compile on this GPU. The PowerVR's (Mesa's pco_link_nir)
         * folds the constant varyings its program's vertex shader no longer
         * stores (`consts`, from the closure above), beside a zero list. */
        /* a program whose vertex shader the shader NIR path built for this
         * fragment shader ([`vs_for_fragment`]): its fragment shader is the
         * same program's */
        #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
        if super::mali_codegen::shader_nir_route() && vr.snir == SnirPartner(Some(fr.sha)) {
            let src = super::mali_codegen::Sources { vs: vsrc, fs: fsrc, map: vr.attrib_map };
            let mut why = None;
            return match snir_program_stage(SHC_STAGE_FRAGMENT, src, fr.glsl(), vr.sha, fr.sha, &mut why, log) {
                Some(Ok(sh)) => {
                    let old = *fs;
                    *fs = sh;
                    release(&old);
                    link_checked(vs, fs, &ZeroList::EMPTY, log)
                }
                Some(Err(rc)) => rc,
                None => report(
                    log,
                    SHC_STAGE_FRAGMENT,
                    CompileError::BackEnd(codegen::BackEndError::Mali(
                        why.unwrap_or(super::mali_codegen::MaliError::ProgramMixed),
                    )),
                ),
            };
        }
        #[cfg(feature = "gpu-mali")]
        let consts = if zero.n == 0 { link_consts_of(vsrc, fsrc) } else { None }.unwrap_or(consts);
        /* The GC7000's varying rows: the fragment shader reads its varyings
         * in the rows and lanes the vertex shader writes them in
         * (docs/notes/gc-varying-packing.md). */
        #[cfg(feature = "gpu-vivante")]
        let viv_rows = VivRows::of_link(vs, &fs_copy);
        #[cfg(not(feature = "gpu-vivante"))]
        let viv_rows = VivRows::NONE;
        let rc = link_substituted(fr, &zero, affine, consts, viv_rows, fs, log);
        if rc != 0 {
            return rc;
        }
        link_checked(vs, fs, &zero, log)
    }
}

/// The program-level check after the fragment shader is final: the GC7000's
/// two stages share one constant file, and the literals a stage folds into
/// it count as well as its uniforms, so a program whose two files do not fit
/// would draw with registers missing.
///
/// Before it refuses, the fragment shader is compiled again (with the link's
/// zero list `zero`) to take only the registers the vertex stage leaves it:
/// the end of its default block is then read from memory, as a stage over
/// the whole file is (select.rs `select_from`). A pair that fits is left as
/// it is. Refused only when the fragment stage's literals and driver slots
/// alone pass what is left; [`vs_for_constant_file`] has made the vertex
/// stage leave room for them when it could (docs/notes/gc-uniform-budget.md).
#[cfg(not(feature = "gpu-v3d"))]
fn link_checked(vs: &ShcShader, fs: &mut ShcShader, zero: &ZeroList, log: &mut CStrWriter) -> i32 {
    #[cfg(feature = "gpu-vivante")]
    if let Err((v, _)) = crate::vivante::shader::constant_files_fit(vs, fs) {
        let room = crate::vivante::regs::GC_NUM_CONSTANTS.saturating_sub(v) as u16;
        if let Some(fr) = base_of(fs).filter(|fr| fr.stage == SHC_STAGE_FRAGMENT && fr.const_regs != room) {
            let facts = Facts { const_regs: room, ..Facts::of(&fr) };
            match compile_and_publish_linked(
                SHC_STAGE_FRAGMENT,
                fr.glsl(),
                fr.blend_key,
                zero,
                None,
                facts,
                store::KeepEnd::Low,
                log,
            ) {
                Ok(sh) => {
                    let old = *fs;
                    *fs = sh;
                    release(&old);
                }
                Err(rc) => return rc,
            }
        }
    }
    #[cfg(feature = "gpu-vivante")]
    if let Err((v, f)) = crate::vivante::shader::constant_files_fit(vs, fs) {
        let _ = write!(
            log,
            "online shaderc: link error: the constant registers the two stages need (vertex {v}, \
             fragment {f}: uniforms and literals) exceed the {} this GPU has",
            crate::vivante::regs::GC_NUM_CONSTANTS
        );
        return -EINVAL;
    }
    let _ = (vs, &fs, zero, &log);
    0
}

/// The program's vertex shader `vs` (a copy the caller holds, handed over),
/// compiled again when its constant file leaves the fragment shader `fs`
/// fewer registers than the fragment stage's literals and driver slots need
/// even with its whole default block read from memory: the vertex stage then
/// takes only what is left after them, and reads the end of its own default
/// block from memory (docs/notes/gc-uniform-budget.md). The GL core asks for
/// the program's vertex shader before it calls the link
/// ([`online_compile_vs_linked`]), which then fits the fragment shader into
/// the rest ([`link_checked`]). `vs` itself when the pair fits, when the
/// fragment shader alone fits beside it, when a stage is not this back end's
/// record, or when nothing would fit; the link then decides.
#[cfg(feature = "gpu-vivante")]
fn vs_for_constant_file(vs: ShcShader, fs: &ShcShader, log: &mut CStrWriter) -> Result<ShcShader, i32> {
    use crate::vivante::regs::GC_NUM_CONSTANTS as FILE;
    use crate::vivante::shader::{constant_files_fit, constant_registers};
    if constant_files_fit(&vs, fs).is_ok() {
        return Ok(vs);
    }
    let (Some(vr), Some(fr)) = (base_of(&vs), base_of(fs)) else {
        return Ok(vs);
    };
    if vr.stage != SHC_STAGE_VERTEX || fr.stage != SHC_STAGE_FRAGMENT {
        return Ok(vs);
    }
    let v = constant_registers(&vs);
    /* the fragment stage in what the vertex stage leaves: its floor when
     * that is too little (select_from spills until nothing is left) */
    let room = FILE.saturating_sub(v) as u16;
    let floor = match compile_and_publish_linked(
        SHC_STAGE_FRAGMENT,
        fr.glsl(),
        fr.blend_key,
        &ZeroList::EMPTY,
        None,
        Facts { const_regs: room, ..Facts::of(&fr) },
        store::KeepEnd::Low,
        log,
    ) {
        Ok(sh) => {
            let f = constant_registers(&sh);
            release(&sh);
            f
        }
        /* the link compiles it again and reports what refused it */
        Err(_) => return Ok(vs),
    };
    if v + floor <= FILE || floor >= FILE {
        return Ok(vs);
    }
    let facts = Facts { const_regs: (FILE - floor) as u16, ..Facts::of(&vr) };
    let rebuilt = compile_and_publish_linked(
        SHC_STAGE_VERTEX,
        vr.glsl(),
        0,
        &ZeroList::EMPTY,
        vr.attrib_map,
        facts,
        store::KeepEnd::Low,
        log,
    );
    release(&vs);
    rebuilt
}

/// The fragment shader recompiled with the varyings in `zero` read as 0,
/// without exact gradients when `w_constant`, and with the vertex shader's
/// constant lanes `consts` folded in (the Mali; on the PowerVR its constant
/// varyings, [`pvr_link_consts`]), in place of `*fs` (see
/// [`link_online`]). Not on the V3D, where the program compile applies the
/// list.
#[cfg(not(feature = "gpu-v3d"))]
fn link_substituted(
    fr: &Base,
    zero: &ZeroList,
    w_constant: bool,
    consts: LinkConsts,
    viv_rows: VivRows,
    fs: &mut ShcShader,
    log: &mut CStrWriter,
) -> i32 {
    /* a sampler-state variant stays one (`Compiled::lod_key`) */
    let facts = Facts { w_constant, consts, viv_rows, ..Facts::of(fr) };
    if zero.n == 0 && !w_constant && consts.is_none() && viv_rows == fr.viv_rows {
        return 0;
    }
    match compile_and_publish_linked(
        SHC_STAGE_FRAGMENT,
        fr.glsl(),
        fr.blend_key,
        zero,
        None,
        facts,
        store::KeepEnd::Low,
        log,
    ) {
        Ok(sh) => {
            let old = *fs;
            *fs = sh;
            release(&old);
            0
        }
        Err(rc) => rc,
    }
}

/// The cache key and `Compiled::blend_key` of a V3D program record: never a
/// blend key (the V3D has no blend variants, `codegen::compile_linked` refuses
/// every non-zero one), so a program record can never be taken for a stage.
#[cfg(feature = "gpu-v3d")]
const V3D_PROGRAM_KEY: u32 = u32::MAX;

/// Build (or find) the V3D program of `vr` + `fr` and make it the program's
/// fragment shader (docs/online-shaderc/v3d-backend.md, "M6").
///
/// The record is a `Compiled` like any other: one extent of keep, counted
/// holders, freed when the last holder lets go. The caller's copy of the
/// fragment stage is released and replaced by a reference to the program,
/// exactly as the zero-varying recompile above replaces it.
///
/// The key: the two sources' hashes (the vertex one covers the link's attribute
/// map when it has one), the zero list, and the two inputs of the
/// compile that are not in the sources (the primitive class and the VPM
/// size). The compiler's own version is not in it: the cache lives in RAM and
/// starts empty in every process, so every record in it was built by the
/// compiler of this binary.
#[cfg(feature = "gpu-v3d")]
fn link_program(vr: &Base, fr: &Base, zero: &ZeroList, fs: &mut ShcShader, log: &mut CStrWriter) -> i32 {
    let mut key = [0u8; 32 * 3 + 8 + 8 + 8];
    key[..32].copy_from_slice(&vr.sha);
    key[32..64].copy_from_slice(&fr.sha);
    key[64..96].copy_from_slice(&zero.key());
    key[96..100].copy_from_slice(&u32::from(crate::shaderc::SHC_V3D_PRIM_TRIANGLES).to_le_bytes());
    key[100..104].copy_from_slice(&codegen::V3D_VPM_BYTES.to_le_bytes());
    /* the fragment record's sampler-state key (online_sampler_variant):
     * the program compiled with it (`fr.sha` covers it too; kept here so the
     * record's own key says it) */
    key[104..112].copy_from_slice(&fr.lod_key.bits().to_le_bytes());
    /* and the vertex record's (`cube_noseam`, `mag_switch`: its own look-ups) */
    key[112..120].copy_from_slice(&vr.lod_key.bits().to_le_bytes());
    /* `vr.sha` of a vertex shader compiled with the link's attribute
     * locations covers the map too (compile_and_publish_linked chains
     * map_key into it), so two layouts of one source are two programs. */
    let mut sha = sha256(&key);
    /* a draw-time variant for 32-bit float render targets
     * (`v3d_rt_variant`): the plain program's key chained with the
     * targets, so the plain program keeps the key it always had */
    let rt_f32 = crate::shaderc::compile_rt_f32();
    if rt_f32 != 0 {
        let mut both = [0u8; 64];
        both[..32].copy_from_slice(&sha);
        both[32..].copy_from_slice(&sha256(&[b'f', b'3', b'2', b'-', b'r', b't', rt_f32]));
        sha = sha256(&both);
    }
    /* and with the render targets it drops (`v3d_rt_variant`), chained the
     * same way under its own tag */
    let rt_drop = crate::shaderc::compile_rt_drop();
    if rt_drop != 0 {
        let mut both = [0u8; 64];
        both[..32].copy_from_slice(&sha);
        both[32..].copy_from_slice(&sha256(&[b'd', b'r', b'o', b'p', b'-', b'r', b't', rt_drop]));
        sha = sha256(&both);
    }
    /* and with alpha to coverage on a 4x target (`v3d_rt_variant`), under
     * its own tag */
    if crate::shaderc::compile_a2c() {
        let mut both = [0u8; 64];
        both[..32].copy_from_slice(&sha);
        both[32..].copy_from_slice(&sha256(b"a2c-rt0"));
        sha = sha256(&both);
    }

    let rec = if let Some(hit) = cache_find(&sha, SHC_STAGE_FRAGMENT, V3D_PROGRAM_KEY) {
        retain(&hit.shader);
        hit
    } else {
        /* The program's record: the bottom of the region (store::KeepEnd). */
        let txn = match open_keep(store::KeepEnd::Low, SHC_STAGE_FRAGMENT, log) {
            Ok(t) => t,
            Err(rc) => return rc,
        };
        let names = zero.names();
        struct Restore(LodKey);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::shaderc::set_compile_lod_key(self.0);
            }
        }
        let _restore = Restore(crate::shaderc::set_compile_lod_key(fr.lod_key));
        /* A gpu-v3d71 build links through the 7.1 chain (link71), every other
         * build through codegen's, as before. */
        #[cfg(feature = "gpu-v3d71")]
        let link_sources = crate::shaderc::online::v3d::link71::link_sources71;
        #[cfg(not(feature = "gpu-v3d71"))]
        let link_sources = codegen::link_sources;
        let built = store::with_scratch(|a| {
            link_sources(vr.source, vr.attrib_map, vr.lod_key, fr.source, names, a, store::keep()).and_then(
                |(sh, b)| {
                    /* Copied out of the scratch while it is still lent, as in
                     * `compile_and_publish_linked`. */
                    let kept = keep_blocks(&sh, b, store::keep())?;
                    Ok((sh, kept))
                },
            )
        });
        let (shader, kept) = match built {
            Some(Ok(sb)) => sb,
            /* The V3D compiles the program, not a stage: a refusal here may
             * be the vertex shader's as well as the fragment shader's, and
             * `report` would name the fragment stage (the program takes its
             * place). Say "program"; the error's Debug form names the part
             * that refused when it carries one. */
            Some(Err(CompileError::BackEnd(e))) => {
                let _ =
                    write!(log, "online shaderc: the code generator refused this program (vertex + fragment): {:?}", e);
                return -ENOTSUP;
            }
            Some(Err(e)) => return report(log, SHC_STAGE_FRAGMENT, e),
            None => return report(log, SHC_STAGE_FRAGMENT, CompileError::Reentered),
        };
        /* the record keeps the fragment stage's sampler-state key: a
         * draw-time variant of this program (`v3d_rt_variant`) is
         * compiled with the same one */
        let facts = Facts { lod_key: fr.lod_key, ..Facts::plain() };
        match publish_as(txn, sha, SHC_STAGE_FRAGMENT, V3D_PROGRAM_KEY, fr.glsl(), None, None, facts, shader, kept) {
            Ok(rec) => rec,
            Err(left) => {
                return report(log, SHC_STAGE_FRAGMENT, CompileError::OutOfMemory { which: Which::Keep, left });
            }
        }
    };
    let old = *fs;
    *fs = rec.shader;
    /* this link's own number, also when the record is one another link built */
    fs.v3d.serial = super::v3d_abi::next_serial();
    release(&old);
    0
}

/// The V3D program `prog` (a linked program's record, `vs` its vertex
/// shader) built again for a draw with two render-target keys.
///
/// `rt_f32` (bit n: render target n): the draw's colour attachments there
/// are 32-bit float targets, R32F, RG32F, RGBA32F. Its fragment shader
/// writes a float output to those targets as 32-bit TLB words, where the
/// plain program writes f16 pairs (Mesa keys the fragment shader the same
/// way: `f32_color_rb`, v3d_program.c:683-686, read in
/// nir_to_vir.c:1953-2037).
///
/// `rt_drop` (bit n: render target n): the draw has no attachment slot
/// there, and the fragment shader leaves that output out: no TLB write, and
/// none of the code only it needed (ES 3.0 4.2.1 drops such a write; Mesa's
/// `fs_key->cbufs`, v3d_program.c:635-644, nir_to_vir.c
/// `vir_emit_tlb_color_write`).
///
/// `a2c`: the draw is into a 4x target with GL_SAMPLE_ALPHA_TO_COVERAGE on.
/// The fragment shader ends with `SETMSF(MSF & FTOC(alpha))`, render target
/// 0's alpha turned into a coverage mask and ANDed into the multisample
/// flags, and runs with late Z/stencil tests (Mesa's
/// `fs_key->sample_alpha_to_coverage`, nir_to_vir.c emit_frag_end:
/// 2054-2063, 2067-2078). The V3D 4.2 has no control-list bit for it.
///
/// Everything else is as `prog` was linked: the two sources, the vertex
/// shader's attribute map and key, the fragment stage's sampler-state key
/// (kept in the record), the varyings read as 0.
///
/// The V3D back end asks for it at draw time, from the draw's targets
/// (src/v3d/backend.rs `f32_rt_program`); the GL core does not know of it.
/// 0 and `*out` a reference the caller releases (`shaderc::release_shader`);
/// cached like any program record, so asking again while a holder is alive
/// compiles nothing. < 0 and the log otherwise.
#[cfg(feature = "gpu-v3d")]
pub fn v3d_rt_variant(
    vs: &ShcShader,
    prog: &ShcShader,
    rt_f32: u8,
    rt_drop: u8,
    a2c: bool,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: a live buffer of the length given.
    let mut log = unsafe { CStrWriter::new(log.as_mut_ptr(), log.len()) };
    let (Some(vr), Some(pr)) = (base_of(vs), base_of(prog)) else {
        let _ = log.write_str("online shaderc: a render-target variant of a program this back end did not link");
        return -EINVAL;
    };
    if pr.blend_key != V3D_PROGRAM_KEY || pr.stage != SHC_STAGE_FRAGMENT || vr.stage != SHC_STAGE_VERTEX {
        let _ = log.write_str("online shaderc: a render-target variant of something that is not a V3D program");
        return -EINVAL;
    }
    /* The fragment stage as the program's link had it: the same source, key
     * and `if` lowering, so the stage's own record when it is still held (a
     * cache hit), and its reflection compiled again otherwise. */
    let facts = Facts {
        w_constant: false,
        lod_key: pr.lod_key,
        vtx_key: VtxKey::NONE,
        uni_key: UniKey::NONE,
        const_regs: crate::shaderc::CONST_REGS_FILE,
        if_lowering: pr.if_lowering,
        fs_reads: FsReads::NONE,
        consts: LinkConsts::NONE,
        snir: SnirPartner::NONE,
        viv_rows: VivRows::NONE,
    };
    let mut fs = match variant_of(SHC_STAGE_FRAGMENT, &pr, 0, None, facts, &mut log) {
        Ok(sh) => sh,
        Err(rc) => return rc,
    };
    let Some(fr) = base_of(&fs) else {
        release(&fs);
        return -EINVAL;
    };
    /* The link's source-level rules again (the varyings read as 0), then the
     * program with the key set: `link_program` chains it into the record's
     * key and `codegen::compile_program` hands it to the chain. */
    struct Restore(u8, u8, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_compile_rt_f32(self.0);
            crate::shaderc::set_compile_rt_drop(self.1);
            crate::shaderc::set_compile_a2c(self.2);
        }
    }
    let _restore = Restore(
        crate::shaderc::set_compile_rt_f32(rt_f32),
        crate::shaderc::set_compile_rt_drop(rt_drop),
        crate::shaderc::set_compile_a2c(a2c),
    );
    let rc = link_by_sources(vs, &vr, &fr, &mut fs, &mut log);
    if rc != 0 || fs.v3d.linked != 1 {
        release(&fs);
        return if rc != 0 { rc } else { -EINVAL };
    }
    *out = fs;
    0
}

/// `compile_vs_linked`: the vertex shader again for the program
/// glLinkProgram is linking. With a `map`, at the attribute locations the
/// link decided (SHADERC_NOTES.md, "Attribute registers decided at link").
/// With no map, for the program's fragment shader `fs`: on the Mali, the
/// vertex shader storing only the components `fs` reads
/// ([`vs_for_fragment`], Mesa's nir_opt_varyings), on the PowerVR only the
/// varyings `fs` reads and does not get as constants
/// ([`pvr_vs_for_fragment`], Mesa's pco_link_nir); 1, and `*out`
/// untouched, when there is nothing to build (the shader's own vertex code
/// is the program's, on every other GPU always). With a map the Mali and
/// the PowerVR read `fs` too: the program's vertex shader is built for `fs`
/// at the map's locations (#11388); the other GPUs do not read it then.
/// A program's copy, so at the program's end of the keep region, and cached
/// under the source and the map or the reads.
#[doc(hidden)]
pub unsafe extern "C" fn online_compile_vs_linked(
    glsl: *const c_char,
    map: *const crate::shaderc::ShcAttribMap,
    fs: *const ShcShader,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: the caller passes a null log, or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if glsl.is_null() || out.is_null() || (map.is_null() && fs.is_null()) {
        let _ = log.write_str("online shaderc: NULL source, output, or both map and fragment shader");
        return -EINVAL;
    }
    if map.is_null() {
        // SAFETY: a NUL-terminated source; `fs` is the program's fragment
        // shader, valid across the call.
        let (text, fs) = unsafe { (cstr_bytes(glsl), &*fs) };
        let rc = vs_for_fragment(text, None, fs, out, &mut log);
        /* the GC7000: the shader's own vertex code, unless its constant file
         * leaves the fragment stage too little ([`vs_for_constant_file`]) */
        #[cfg(feature = "gpu-vivante")]
        if rc == 1 {
            let Ok(own) = compile_and_publish(SHC_STAGE_VERTEX, Glsl::of(text), 0, store::KeepEnd::Low, &mut log)
            else {
                /* the object's compile reported it; its own code stays */
                return 1;
            };
            return match vs_for_constant_file(own, fs, &mut log) {
                Ok(sh) if sh.usc == own.usc && sh.priv_ == own.priv_ => {
                    release(&sh);
                    1
                }
                Ok(sh) => {
                    // SAFETY: out is non-null and points at the caller's shc_shader.
                    unsafe { out.write(sh) };
                    0
                }
                Err(rc) => rc,
            };
        }
        return rc;
    }
    // SAFETY: a NUL-terminated source (the shader object's copy) and a map
    // the caller holds across the call.
    let (text, map) = unsafe { (cstr_bytes(glsl), &*map) };
    /* the Mali's and the PowerVR's program vertex shader is built for the
     * fragment shader's reads at the link's locations too; 1 when there is
     * nothing to build for `fs`, and then the shader stores every output it
     * writes */
    #[cfg(any(feature = "gpu-mali", feature = "gpu-powervr"))]
    if !fs.is_null() {
        // SAFETY: `fs` is the program's fragment shader, valid across the call.
        match vs_for_fragment(text, Some(map), unsafe { &*fs }, out, &mut log) {
            1 => {}
            rc => return rc,
        }
    }
    match compile_and_publish_linked(
        SHC_STAGE_VERTEX,
        Glsl::of(text),
        0,
        &ZeroList::EMPTY,
        Some(map),
        Facts::plain(),
        store::KeepEnd::Low,
        &mut log,
    ) {
        /* the GC7000: refitted to the program's fragment shader when it
         * carried one ([`vs_for_constant_file`]) */
        #[cfg(feature = "gpu-vivante")]
        // SAFETY: a non-null `fs` is the program's fragment shader, valid
        // across the call.
        Ok(sh) if !fs.is_null() => match vs_for_constant_file(sh, unsafe { &*fs }, &mut log) {
            Ok(sh) => {
                // SAFETY: out is non-null and points at the caller's shc_shader.
                unsafe { out.write(sh) };
                0
            }
            Err(rc) => rc,
        },
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

/// Stage `stage` of program `src` through the Mali's shader NIR path
/// (mali/snir/product.rs), as a record of its own: keyed by its source,
/// the map and `partner` (the record key of the program's other stage as
/// the link knows it: the fragment shader object's for the vertex shader,
/// the program's vertex shader's for the fragment shader,
/// [`SnirPartner`]), so the link finds the fragment shader of the program
/// its vertex shader was made for. Both records carry one program key
/// (`MaliShader::program`), made of the vertex record's key and
/// `fs_object` (the fragment shader object's record key, which both
/// compiles know), which the link's pairing reads (mali/link.rs).
/// None when the path does not take the program: the old path compiles
/// it as before. `Some(Err)`: the path took it and the record could not be
/// kept (the log written).
/// Never inlined: its frame is not on the stack while the old path that
/// follows it compiles (tests/mali_locals.rs bounds that stack).
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
#[inline(never)]
fn snir_program_stage(
    stage: u32,
    src: super::mali_codegen::Sources<'_>,
    stage_glsl: Glsl<'_>,
    partner: [u8; 32],
    fs_object: [u8; 32],
    why: &mut Option<super::mali_codegen::MaliError>,
    log: &mut CStrWriter,
) -> Option<Result<ShcShader, i32>> {
    /* `stage_glsl`: this stage's text of `src`, with its source's hash */
    let map = if stage == SHC_STAGE_VERTEX { src.map } else { None };
    let glsl = stage_glsl;
    let facts = Facts { snir: SnirPartner(Some(partner)), ..Facts::plain() };
    let sha = record_key(glsl, &ZeroList::EMPTY, map, facts);
    if let Some(hit) = cached_or_precompiled(&sha, stage, 0) {
        return Some(Ok(hit));
    }
    let vs_key = if stage == SHC_STAGE_VERTEX { sha } else { partner };
    let mut both = [0u8; 64];
    both[..32].copy_from_slice(&vs_key);
    both[32..].copy_from_slice(&fs_object);
    let k = sha256(&both);
    let program = u64::from_le_bytes([k[0], k[1], k[2], k[3], k[4], k[5], k[6], k[7]]).max(1);
    let txn = match open_keep(store::KeepEnd::Low, stage, log) {
        Ok(t) => t,
        Err(rc) => return Some(Err(rc)),
    };
    let mut text_kept = None;
    let built = store::with_scratch(|scratch| {
        text_kept = compact_into_keep(scratch, glsl);
        match (super::mali_codegen::codegen().compile_program_stage)(stage, src, program, scratch, store::keep()) {
            Ok((sh, b)) => {
                /* copied out of the scratch while it is still lent; a
                 * record that cannot be kept is not taken, as before */
                keep_blocks(&sh, b, store::keep()).ok().map(|kept| (sh, kept))
            }
            Err(e) => {
                *why = e;
                None
            }
        }
    });
    let (shader, kept) = built.flatten()?;
    match publish_as(txn, sha, stage, 0, glsl, text_kept, map, facts, shader, kept) {
        Ok(rec) => Some(Ok(rec.shader)),
        Err(left) => Some(Err(report(log, stage, CompileError::OutOfMemory { which: Which::Keep, left }))),
    }
}

/// What the arch-7 program's compile asks of the link
/// ([`super::mali_codegen::Arch7Link`]).
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
struct Arch7Hooks<'l> {
    records: [&'l Base; 2],
    /// The program's fragment shader before the link.
    fs: ShcShader,
    log: &'l mut CStrWriter,
    /// The rules' link error, its log written; 0 when they pass.
    rc: i32,
    /// The record's tables in the keep region, once it has them.
    kept: Option<Result<Kept, CompileError>>,
}

#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
impl super::mali_codegen::Arch7Link for Arch7Hooks<'_> {
    fn rules<'a>(
        &mut self,
        a: &super::arena::Arena<'a>,
        vs: &super::lower::Lowered<'a>,
        fs: &super::lower::Lowered<'a>,
    ) -> bool {
        let module = |stage| Some(if stage == super::sema::Stage::Vertex { vs.module } else { fs.module });
        let r = link_rules(a, [&vs.reflection, &fs.reflection], self.records, &module, &self.fs, self.log);
        self.rc = r.map_or_else(|rc| rc, |_| 0);
        self.rc == 0
    }

    fn keep(&mut self, sh: &ShcShader, b: codegen::Blocks<'_>) -> bool {
        self.kept = Some(keep_blocks(sh, b, store::keep()));
        matches!(self.kept, Some(Ok(_)))
    }
}

/// The program of `vs` and `fs` for the arch-7 GPU `gpu`, compiled at
/// glLinkProgram by the Bifrost compile (`MaliCodegen::compile_arch7_program`)
/// as the record of the program's fragment shader, which replaces `*fs`
/// (the old copy released): the front end's reflection of the fragment
/// source and the program for the GPU beside it (`MaliShader::arch7`).
/// Kept in the record cache under the fragment source's key chained with
/// the vertex record's ([`SnirPartner`], as the shader NIR path keys its
/// program's fragment shader), so a link of the same pair finds it again,
/// and freed with the last program that holds it. A refusal of the compile
/// is the link's, by its name (-ENOTSUP), as a refusal of the Valhall code
/// generator is on arch 10.
///
/// The link rules ([`link_rules`]) are decided on what that compile reads of
/// the two sources, before it goes on ([`Arch7Hooks`]). A record found in
/// the cache was published after they passed, and they read the sources
/// alone, which its key names: they pass again.
///
/// The program of a vertex record of a sampler-state variant
/// (`Compiled::lod_key`: a draw's, gl/draw.rs `lod_variant_for`) is
/// compiled with that key, as the V3D's is ([`link_program`]); the vertex
/// record's key, in this one's, tells the two programs apart.
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
#[inline(never)]
fn arch7_program(vs: &ShcShader, vr: &Base, fr: &Base, gpu: u32, fs: &mut ShcShader, log: &mut CStrWriter) -> i32 {
    let glsl = fr.glsl();
    let facts = Facts { snir: SnirPartner(Some(vr.sha)), ..Facts::plain() };
    let sha = record_key(glsl, &ZeroList::EMPTY, None, facts);
    let rec = match cached_or_precompiled(&sha, SHC_STAGE_FRAGMENT, 0) {
        Some(hit) => hit,
        None => {
            let txn = match open_keep(store::KeepEnd::Low, SHC_STAGE_FRAGMENT, log) {
                Ok(t) => t,
                Err(rc) => return rc,
            };
            let src = super::mali_codegen::Sources { vs: vr.source, fs: fr.source, map: vr.attrib_map };
            let mut text_kept = None;
            let mut hooks = Arch7Hooks { records: [vr, fr], fs: *fs, log, rc: 0, kept: None };
            struct Restore(LodKey);
            impl Drop for Restore {
                fn drop(&mut self) {
                    crate::shaderc::set_compile_lod_key(self.0);
                }
            }
            let _restore = Restore(crate::shaderc::set_compile_lod_key(vr.lod_key));
            let built = store::with_scratch(|scratch| {
                text_kept = compact_into_keep(scratch, glsl);
                (super::mali_codegen::codegen().compile_arch7_program)(src, gpu, &mut hooks, scratch, store::keep())
            });
            let Arch7Hooks { rc, kept, .. } = hooks;
            let (shader, kept) = match (built, kept) {
                /* a link error, with the log written */
                (Some(_), _) if rc != 0 => return rc,
                (Some(_), Some(Err(e))) => return report(log, SHC_STAGE_FRAGMENT, e),
                (Some(Ok(sh)), Some(Ok(kept))) => (sh, kept),
                (Some(Ok(_)), None) => {
                    let e = super::mali_codegen::MaliError::Defect(super::mali_codegen::Defect::IrIndex);
                    return report(log, SHC_STAGE_FRAGMENT, CompileError::BackEnd(codegen::BackEndError::Mali(e)));
                }
                (Some(Err(why)), _) => {
                    let _ = write!(log, "online shaderc: the arch-7 compile refused the program: {why}");
                    /* a valid program this back end cannot build */
                    return -ENOTSUP;
                }
                (None, _) => return report(log, SHC_STAGE_FRAGMENT, CompileError::Reentered),
            };
            match publish_as(txn, sha, SHC_STAGE_FRAGMENT, 0, glsl, text_kept, None, facts, shader, kept) {
                Ok(rec) => rec.shader,
                Err(left) => {
                    return report(log, SHC_STAGE_FRAGMENT, CompileError::OutOfMemory { which: Which::Keep, left })
                }
            }
        }
    };
    let old = *fs;
    *fs = rec;
    release(&old);
    link_checked(vs, fs, &ZeroList::EMPTY, log)
}

/// The refusal of a stage that waits for its program
/// (`MaliShader::awaits_program`) when the shader NIR path did not take
/// the program: the old path's refusal of that stage alone, as its
/// glCompileShader would have reported it. The fragment shader is the
/// program's `fs`; the vertex shader's is its object's record, the one
/// glCompileShader published (a cache hit; compiled again as the object
/// was when the cache no longer holds it). None when neither waits.
///
/// A pair the link rules reject ([`link_rules`]: a varying the fragment
/// shader uses and the vertex shader never declares) is that link error
/// instead: the GL core asks for the vertex shader before it calls the
/// link, and an invalid program is not a gap of this compiler.
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
#[inline(never)]
fn awaiting_refusal(
    vs_text: &[u8],
    fs: &ShcShader,
    why: Option<super::mali_codegen::MaliError>,
    log: &mut CStrWriter,
) -> Option<i32> {
    let mali = |e| CompileError::BackEnd(codegen::BackEndError::Mali(e));
    let vs = compile_and_publish(SHC_STAGE_VERTEX, Glsl::of(vs_text), 0, store::KeepEnd::High, log).ok();
    let awaits = super::mali_codegen::codegen().awaits_program;
    let refused = match vs.as_ref().and_then(awaits) {
        Some(e) => Some((SHC_STAGE_VERTEX, e)),
        None => awaits(fs).map(|e| (SHC_STAGE_FRAGMENT, e)),
    };
    let link_error = match (refused, vs.as_ref().and_then(base_of), base_of(fs)) {
        (Some(_), Some(vr), Some(fr)) => source_verdict(&vr, &fr, fs, log).and_then(Result::err),
        _ => None,
    };
    if let Some(vs) = vs {
        release(&vs);
    }
    /* with `mali-shader-nir`, the shader NIR path's own refusal */
    link_error.or_else(|| refused.map(|(stage, e)| report(log, stage, mali(why.map_or(e, |w| w.after(e))))))
}

/// The link error [`link_rules`] give the pair of the vertex source
/// `vs_text` and the fragment shader `fs`, its log written; None when they
/// pass, or when there is no record to decide them from. For
/// [`vs_for_fragment`], which the GL core calls before the link: whatever
/// it would refuse an invalid pair with, the link error is the answer.
#[cfg(feature = "gpu-mali")]
#[inline(never)]
fn link_rules_error(vs_text: &[u8], fs: &ShcShader, log: &mut CStrWriter) -> Option<i32> {
    /* the vertex shader object's record, a cache hit */
    let vs = compile_and_publish(SHC_STAGE_VERTEX, Glsl::of(vs_text), 0, store::KeepEnd::High, log).ok()?;
    let err = match (base_of(&vs), base_of(fs)) {
        (Some(vr), Some(fr)) => source_verdict(&vr, &fr, fs, log).and_then(Result::err),
        _ => None,
    };
    release(&vs);
    err
}

/// [`online_compile_vs_linked`]'s vertex shader for the program's fragment
/// shader `fs`, at the attribute locations of `map` when the link decided
/// them (`mali::compile_vs_mapped_blocks`), or 1 when its own code is the
/// program's.
///
/// On the Mali the program's vertex shader is always built for what `fs`
/// reads (`mali::fragment_reads`), as Mesa's link leaves it: gl_nir_link_
/// varyings runs gl_nir_lower_optimize_varyings, whose nir_opt_varyings
/// removes every output the fragment shader does not load
/// (`remove_dead_varyings`, nir_opt_varyings.c) and compacts the rest. A
/// varying `fs` does not read, or does not read whole, is not stored; when
/// `fs` reads none, the program has no varying program. The shader's own
/// compile stores every output it writes, so it is never the program's
/// (docs/notes/mali-product-route.md). 1 only when `fs` is not this back
/// end's record.
///
/// On the Mali, a vertex shader that stores constant lanes is built for the
/// fragment shader the link makes of `fs`, with those lanes folded in
/// ([`link_by_sources`]): the GL core asks for the program's vertex shader
/// before it calls the link, so that fragment shader is compiled here first,
/// under the record key the link's compile finds again. The vertex shader
/// stores what that fragment shader still reads and nothing else: none when
/// the fold leaves no read, as Mesa's link then keeps no varying program.
fn vs_for_fragment(
    text: &[u8],
    map: Option<&crate::shaderc::ShcAttribMap>,
    fs: &ShcShader,
    out: *mut ShcShader,
    log: &mut CStrWriter,
) -> i32 {
    #[cfg(feature = "gpu-powervr")]
    return pvr_vs_for_fragment(text, map, fs, out, log);
    /* an arch-7 Mali: the shader's own record (the front end's reflection,
     * at the map's locations when the link decided them) is the program's;
     * the link compiles the program for the GPU ([`arch7_program`]) */
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    if super::mali_codegen::arch7_gpu().is_some() {
        let _ = (text, map, fs, out, log);
        return 1;
    }
    /* the shader NIR path first: the program through it when it takes
     * both stages; else a stage that waits for the program has the old
     * path's refusal, and the old path builds the vertex shader below */
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    let snir_fs = base_of(fs).filter(|fr| fr.stage == SHC_STAGE_FRAGMENT);
    #[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir)))]
    if let Some(fr) = snir_fs.filter(|_| super::mali_codegen::shader_nir_route()) {
        let src = super::mali_codegen::Sources { vs: text, fs: fr.source, map };
        let mut why = None;
        match snir_program_stage(SHC_STAGE_VERTEX, src, Glsl::of(text), fr.sha, fr.sha, &mut why, log) {
            Some(Ok(sh)) => {
                // SAFETY: out is non-null and points at the caller's shc_shader.
                unsafe { out.write(sh) };
                return 0;
            }
            Some(Err(rc)) => return rc,
            None => {}
        }
        if let Some(rc) = awaiting_refusal(text, fs, why, log) {
            return rc;
        }
    }
    #[cfg(feature = "gpu-mali")]
    let linked = base_of(fs).map(|fr| (link_consts_of(text, fr.source).filter(|c| !c.is_none()), fr));
    #[cfg(feature = "gpu-mali")]
    let reads = match linked {
        Some((Some(consts), fr)) => {
            /* the recompile may be refused, and the GL core does not call
             * the link after that: an invalid pair is decided first */
            if let Some(rc) = link_rules_error(text, fs, log) {
                return rc;
            }
            let facts = Facts { consts, ..Facts::of(&fr) };
            let linked = match compile_and_publish_linked(
                SHC_STAGE_FRAGMENT,
                fr.glsl(),
                fr.blend_key,
                &ZeroList::EMPTY,
                None,
                facts,
                store::KeepEnd::Low,
                log,
            ) {
                Ok(sh) => sh,
                Err(rc) => return rc,
            };
            let mali = |e| CompileError::BackEnd(codegen::BackEndError::Mali(e));
            let pr = (super::mali_codegen::codegen().fragment_reads)(&linked).map(|r| r.map_err(mali));
            release(&linked);
            pr
        }
        /* no lane reaches `fs` (the vertex shader stores no constant lane,
         * or `fs` declares none of the varyings that hold one): its own
         * record is the program's, and the link still removes the varyings
         * `fs` does not load */
        Some((None, fr)) => (super::mali_codegen::codegen().program_reads)(fs, fr.source),
        None => None,
    };
    #[cfg(feature = "gpu-mali")]
    if let Some(pr) = reads {
        /* the GL core does not call the link after a refusal: each one
         * below asks the link rules first. A vertex shader that is built
         * costs no second front-end run */
        let refuse = |e, log: &mut CStrWriter| {
            link_rules_error(text, fs, log).unwrap_or_else(|| report(log, SHC_STAGE_VERTEX, e))
        };
        let pr = match pr {
            Ok(pr) => pr,
            /* the fragment shader's refusal waited for the link, the
             * record's moved expressions do not encode (the back end's
             * defect), or its source does not lower again: reported, never
             * the plain vertex shader */
            Err(e) => return refuse(e, log),
        };
        /* the record's reads are at the fragment shader's varying
         * locations; the vertex shader is built at its own, paired by name
         * (`mali::reads_at_vertex_locations`, case 19) */
        let at = base_of(fs).and_then(|fr| {
            store::with_scratch(|a| (super::mali_codegen::codegen().reads_at_vertex_locations)(&pr, fr.source, text, a))
        });
        let pr = match at {
            Some(Ok(Some(pr))) => pr,
            /* a read the vertex shader does not write: the link refuses it */
            Some(Ok(None)) => return 1,
            Some(Err(e)) => return refuse(e, log),
            /* another compile took the scratch arena since the reads were
             * made: reported, never a vertex shader built at the fragment
             * shader's locations */
            None => return refuse(CompileError::Reentered, log),
        };
        /* the moved bytes are borrowed from `pr` for the compile; the record
         * gets its own copy (`publish_as`) */
        let mut reads = FsReads { program: true, moved: pr.moved(), ..FsReads::NONE };
        for (r, a) in reads.at.iter_mut().zip(pr.reads()) {
            *r = *a;
        }
        reads.n = pr.n.min(MAX_FS_READS) as u8;
        let facts = Facts { fs_reads: reads, ..Facts::plain() };
        return match compile_and_publish_linked(
            SHC_STAGE_VERTEX,
            Glsl::of(text),
            0,
            &ZeroList::EMPTY,
            map,
            facts,
            store::KeepEnd::Low,
            log,
        ) {
            Ok(sh) => {
                // SAFETY: out is non-null and points at the caller's shc_shader.
                unsafe { out.write(sh) };
                0
            }
            /* the refused compile has written its text already: a link
             * error takes its place. A writer of no buffer asks first */
            Err(rc) => {
                // SAFETY: a null buffer is written nowhere.
                let mut none = unsafe { CStrWriter::new(core::ptr::null_mut(), 0) };
                if link_rules_error(text, fs, &mut none).is_none() {
                    return rc;
                }
                log.clear();
                link_rules_error(text, fs, log).unwrap_or(rc)
            }
        };
    }
    #[cfg(not(feature = "gpu-powervr"))]
    {
        let _ = (text, map, fs, out, log);
        1
    }
}

/// The bytes one moved constant takes in [`FsReads::moved`] on the
/// PowerVR: the vertex varying location, then its four lanes' bits.
#[cfg(feature = "gpu-powervr")]
const PVR_MOVED_BYTES: usize = 17;

/// [`vs_for_fragment`] on the PowerVR: the program's vertex shader built
/// as Mesa's link leaves it (`pco_link_nir`, pco_nir.c, before either stage
/// is compiled): a varying `fs` does not read is not stored
/// (`nir_remove_unused_varyings`), and one the vertex shader writes as a
/// constant on every path is not stored either: the link compiles the
/// fragment shader with the constant in its place (`nir_link_opt_varyings`;
/// [`pvr_link_consts`], `lower::constant_varyings`). The rest are packed as
/// before (`assemble::vertex_output_offsets`), so the vertex output is
/// smaller by every varying taken out, and by every component of a varying
/// that `fs` can never use (`powervr::dead_lanes`).
///
/// The record is keyed by the varyings kept and the constants moved
/// ([`FsReads::key`]): a vertex shader built for one fragment shader is the
/// record of another only when that one reads the same varyings, and then
/// it is that program's vertex shader too. A draw's variant of it (vertex
/// input, uniform values, sampler state) keeps both (`Facts::of`).
///
/// Constants move only into a fragment shader this back end compiled (it is
/// compiled again at link). 1, and `*out` untouched, when the program
/// needs every varying the shader stores, or captures varyings by transform
/// feedback (`shaderc::link_captures`): its own record is the program's.
#[cfg(feature = "gpu-powervr")]
fn pvr_vs_for_fragment(
    text: &[u8],
    map: Option<&crate::shaderc::ShcAttribMap>,
    fs: &ShcShader,
    out: *mut ShcShader,
    log: &mut CStrWriter,
) -> i32 {
    /* a program that captures varyings keeps every one
     * (`shaderc::link_captures`) */
    if crate::shaderc::link_captures() {
        return 1;
    }
    let fr = base_of(fs).filter(|fr| fr.stage == SHC_STAGE_FRAGMENT);
    let n = (fs.num_varyings as usize).min(fs.varyings.len());
    /* the fragment record lists the varyings it reads (a matrix's later
     * columns unnamed); a vertex output pairs by its base name */
    let reads = |name: &[u8]| {
        (0..n).map(|i| crate::shaderc::varying_name(fs, i)).any(|v| !v.is_empty() && base_name(v) == base_name(name))
    };
    let plan = match store::with_scratch(|a| {
        codegen::pvr_vs_plan(text, &reads, fr.is_some(), fr.as_ref().map(|r| r.source), a)
    }) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return report(log, SHC_STAGE_VERTEX, e),
        None => return report(log, SHC_STAGE_VERTEX, CompileError::Reentered),
    };
    if !plan.changed {
        return 1;
    }
    let mut reads = FsReads { program: true, ..FsReads::NONE };
    for loc in (0..=255u8).filter(|&l| plan.keep[l as usize]) {
        let Some(r) = reads.at.get_mut(reads.n as usize) else {
            /* more varyings than a record holds: the shader's own compile
             * refused them already */
            return 1;
        };
        *r = (loc, plan.lanes[loc as usize]);
        reads.n += 1;
    }
    let mut moved = [0u8; PVR_MOVED_BYTES * codegen::PVR_MAX_LINK_CONSTS];
    for (d, &(loc, bits)) in moved.as_chunks_mut::<PVR_MOVED_BYTES>().0.iter_mut().zip(&plan.consts[..plan.nconsts]) {
        d[0] = loc;
        for (b, w) in d[1..].as_chunks_mut::<4>().0.iter_mut().zip(bits) {
            *b = w.to_le_bytes();
        }
    }
    reads.moved = &moved[..PVR_MOVED_BYTES * plan.nconsts];
    let facts = Facts { fs_reads: reads, ..Facts::plain() };
    match compile_and_publish_linked(
        SHC_STAGE_VERTEX,
        Glsl::of(text),
        0,
        &ZeroList::EMPTY,
        map,
        facts,
        store::KeepEnd::Low,
        log,
    ) {
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

/// The constants a PowerVR program's vertex shader `vr` no longer stores
/// ([`pvr_vs_for_fragment`]), at the fragment shader's varying locations:
/// each paired by name through the two stages' IR (`vs` the vertex
/// shader's, `fs` the fragment shader's). None for a vertex shader not
/// built for a program, or one that moved nothing. And the components the
/// two stages pass of each varying the link narrowed.
#[cfg(feature = "gpu-powervr")]
fn pvr_link_consts(vr: &Base, vs: &ir::Module<'_>, fs: &ir::Module<'_>) -> LinkConsts {
    let mut out = LinkConsts::NONE;
    if !vr.fs_reads.program {
        return out;
    }
    let varying = |io: &&ir::IoDecl<'_>| io.kind == ir::IoKind::Varying;
    /* the fragment location of the varying the vertex shader has at `loc` */
    let paired = |loc: u8| {
        let name = vs.outputs.iter().filter(varying).find(|io| io.location == loc)?.name;
        Some(fs.inputs.iter().filter(varying).find(|io| io.name == name)?.location)
    };
    for &(loc, mask) in vr.fs_reads.reads().iter().filter(|r| r.1 != super::powervr::dead_lanes::WHOLE) {
        let Some(loc) = paired(loc) else { continue };
        let Some(slot) = out.lanes.get_mut(out.nlanes as usize) else { break };
        *slot = (loc, mask);
        out.nlanes += 1;
    }
    for c in vr.fs_reads.moved.as_chunks::<PVR_MOVED_BYTES>().0 {
        let Some(loc) = paired(c[0]) else { continue };
        let Some(slot) = out.at.get_mut(out.n as usize) else { break };
        let mut bits = [0u32; 4];
        for (w, b) in bits.iter_mut().zip(c[1..].as_chunks::<4>().0) {
            *w = u32::from_le_bytes(*b);
        }
        *slot = (loc, bits);
        out.n += 1;
    }
    out
}

/* ---- sampler-state variants (shaderc::LodKey) ----------------------------- */

/// Does this build's compiler honour [`LodKey::sample_kill`]? The PowerVR's
/// does (`powervr::select`); the GC7000 and the V3D take the sample state as
/// pipeline state and never ask for the variant.
#[doc(hidden)]
pub const SAMPLE_KILL_VARIANTS: bool = !cfg!(not(feature = "gpu-powervr"));

/// The [`LodKey`] sensitivity of a compiled record: its source through the
/// front end again, and the look-ups whose code the key would change --
/// explicit levels that can fall in (0, 0.5] (`lodkey::mag_switch_
/// sensitivity`, switch (b), in a build that reports ES 2.0 only), and on the PowerVR the fragment look-ups that
/// take exact gradients (`powervr::select::gradients_for`, switch (a)) or
/// compare per texel at the level(s) the filter reads
/// (`powervr::select::pcf_reads_levels`, switch (a) too; those also to
/// their filter within the level, [`LodKey::shadow_linear`]).
/// On the PowerVR a fragment shader with no `discard` of its own is also
/// sensitive to the draw's sample state ([`LodKey::sample_kill`]), whatever
/// the two switches say.
/// On the V3D a program record ([`link_program`]) is sensitive to the
/// format of every fragment binding below 16 a look-up reads
/// ([`LodKey::ret32`]: an R32F texture needs the 32-bit TMU output), a
/// vertex record likewise to its own bindings (docs/notes/v3d-vs-ret32.md),
/// and in a build that reports ES 2.0 both
/// stages to their cube bindings ([`LodKey::cube_noseam`]) and the vertex
/// stage's explicit-level cube look-ups to the c = 0.5 switch
/// ([`LodKey::mag_switch`]); either stage also to the depth format of every
/// binding below 16 a shadow look-up reads ([`LodKey::fixed_depth`]: a
/// fixed-point depth clamps the reference). [`LodKey::NONE`] for a source
/// the front end cannot run again here.
fn sensitivity_of(rec: &Base) -> LodKey {
    #[cfg(feature = "gpu-v3d")]
    if rec.blend_key == V3D_PROGRAM_KEY && rec.stage == SHC_STAGE_FRAGMENT {
        return v3d_sensitivity(rec.source, super::sema::Stage::Fragment);
    }
    #[cfg(feature = "gpu-v3d")]
    if rec.blend_key == 0 && rec.stage == SHC_STAGE_VERTEX {
        return v3d_sensitivity(rec.source, super::sema::Stage::Vertex);
    }
    let (mip, switch) = crate::shaderc::lod_variants_enabled();
    let kill = SAMPLE_KILL_VARIANTS && rec.stage == SHC_STAGE_FRAGMENT;
    if cfg!(feature = "gpu-v3d") || !(mip || switch || kill) {
        return LodKey::NONE;
    }
    /* the gradients the record's own compile asked about: its constant W,
     * and no key */
    struct Restore(bool, LodKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_fs_w_constant(self.0);
            crate::shaderc::set_compile_lod_key(self.1);
        }
    }
    let _restore =
        Restore(crate::shaderc::set_fs_w_constant(rec.w_constant), crate::shaderc::set_compile_lod_key(LodKey::NONE));
    let stage = match rec.stage {
        SHC_STAGE_VERTEX => super::sema::Stage::Vertex,
        SHC_STAGE_FRAGMENT => super::sema::Stage::Fragment,
        _ => return LodKey::NONE,
    };
    store::with_scratch(|a| {
        let Some(text) = core::str::from_utf8(rec.source).ok().and_then(|s| a.alloc_str(s).ok()) else {
            return LodKey::NONE;
        };
        let Ok(l) = super::lower::compile_to_ir(a, stage, text) else {
            return LodKey::NONE;
        };
        let m = &l.module;
        /* only a context that reports ES 2.0: dEQP judges an ES 3-capable
         * context against its seamless reference, whose switch is at 0 (the
         * hardware's own), and the remap would fail those cases */
        let mag_switch = if switch && crate::REPORT_ES2 { super::lodkey::mag_switch_sensitivity(m) } else { 0 };
        #[cfg(feature = "gpu-powervr")]
        let mip_free = if mip && rec.stage == SHC_STAGE_FRAGMENT {
            m.instrs.iter().fold(0u32, |acc, op| match *op {
                ir::Op::Tex { sampler, .. }
                    if sampler < 32
                        && (super::powervr::select::gradients_for(m, op).is_some()
                            || super::powervr::select::pcf_reads_levels(op)) =>
                {
                    acc | 1 << sampler
                }
                _ => acc,
            })
        } else {
            0
        };
        /* of those, the shadow look-ups: the filter within the level picks
         * the one look-up the variant compiles (`LodKey::shadow_linear`) */
        #[cfg(feature = "gpu-powervr")]
        let shadow_linear = if mip && rec.stage == SHC_STAGE_FRAGMENT {
            m.instrs.iter().fold(0u32, |acc, op| match *op {
                ir::Op::Tex { sampler, .. } if sampler < 32 && super::powervr::select::pcf_reads_levels(op) => {
                    acc | 1 << sampler
                }
                _ => acc,
            })
        } else {
            0
        };
        #[cfg(not(feature = "gpu-powervr"))]
        let (mip_free, shadow_linear) = (0, 0);
        let sample_kill = kill && !m.instrs.iter().any(|op| matches!(op, ir::Op::Discard));
        LodKey {
            mip_free,
            shadow_linear,
            mag_switch,
            sample_kill,
            ret32: 0,
            cube_noseam: 0,
            fixed_depth: 0,
            compare_func: 0,
        }
    })
    .unwrap_or(LodKey::NONE)
}

/// A V3D stage's [`LodKey`] sensitivity (see [`sensitivity_of`]): of
/// either stage, the bindings below 16 it reads with a look-up
/// ([`LodKey::ret32`]), those of them it reads with a shadow look-up
/// ([`LodKey::fixed_depth`]), and in an ES 2.0 build the cube bindings below 15
/// ([`LodKey::cube_noseam`]); of the vertex stage also those cube bindings
/// read at an explicit level ([`LodKey::mag_switch`]).
#[cfg(feature = "gpu-v3d")]
fn v3d_sensitivity(source: &[u8], stage: super::sema::Stage) -> LodKey {
    struct Restore(LodKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_compile_lod_key(self.0);
        }
    }
    let _restore = Restore(crate::shaderc::set_compile_lod_key(LodKey::NONE));
    let fragment = stage == super::sema::Stage::Fragment;
    let (_, switch) = crate::shaderc::lod_variants_enabled();
    store::with_scratch(|a| {
        let Some(text) = core::str::from_utf8(source).ok().and_then(|s| a.alloc_str(s).ok()) else {
            return LodKey::NONE;
        };
        let Ok(l) = super::lower::compile_to_ir(a, stage, text) else {
            return LodKey::NONE;
        };
        let (mut ret32, mut cube, mut fixed_depth) = (0u32, 0u32, 0u32);
        for op in l.module.instrs.iter() {
            if let ir::Op::Tex { sampler, dim, shadow, .. } = *op {
                if sampler < 16 {
                    ret32 |= 1 << sampler;
                    if shadow {
                        fixed_depth |= 1 << sampler;
                    }
                }
                if dim == ir::TexDim::Cube && sampler < 15 && crate::REPORT_ES2 {
                    cube |= 1 << sampler;
                }
            }
        }
        let mag_switch = if !fragment && switch { super::lodkey::mag_switch_sensitivity(&l.module) & cube } else { 0 };
        LodKey { ret32, cube_noseam: cube, mag_switch, fixed_depth, ..LodKey::NONE }
    })
    .unwrap_or(LodKey::NONE)
}

/* ---- 128-bit plane-join variants (GC7000, vivante::wide128) --------------- */

/// The GC7000 bindings of `sh` whose look-ups a 128-bit plane split would
/// change (`vivante::wide128::split_planes`): bit `b` set when the stage
/// samples binding `b` (the stage-relative sampler number the compiler gives
/// the look-up, its `TEX_ID`, below [`wide128::UNITS`]) with a look-up that
/// is not a shadow comparison. A shadow sampler reads a depth texture, never
/// an RGBA32F/UI/I one, so it is not reported; a gradient or offset look-up
/// is (the split refuses it by name rather than sampling one plane), and a
/// `textureSize` alone is not (it reads the primary unit, the split leaves
/// it). 0 for a shader with no such look-up, a shader this back end did not
/// compile, or a source the front end cannot run again here.
///
/// The sibling of [`online_lod_sensitivity`] for the per-draw 128-bit key,
/// asked of the same record (the shader's source through the front end
/// again, a compiler run) and, like it, once per linked program: the GL core
/// keeps the answer next to `ProgGpu::lod_sense`. A program whose two stages
/// answer 0 never needs a plane key and costs one compare a draw. The
/// [`LodKey`] the record reports is not changed by this query.
///
/// The call contract (wide128-shader):
/// 1. after a link, `wide128_sensitivity(&p.rvs)` and `(&p.rfs)`, kept;
/// 2. at each draw, for each stage whose answer is not 0, the per-binding
///    facts of the textures bound NOW, `companion[b] = Some(c)` when binding
///    `b`'s texture is sampled as two G32R32 planes (RGBA32F/UI/I in
///    `sampled_texfmts()`) and its B,A plane has a companion slot `c`, the
///    slot as the stage's `TEX_ID` numbers it (the GC7000 back end's
///    absolute slot minus `VS_SAMPLER_BASE` for the vertex stage); `None`
///    otherwise, including a 128-bit binding with no companion slot (past
///    slot 31: the back end samples it black, and the shader must not
///    split);
/// 3. [`wide128_planes`]`(sense, &companion)`: an empty key (the program's
///    own shaders, as before) or the stage's [`wide128::Planes`];
/// 4. the stage compiled under that key, `wide128::set_compile_planes(key)`
///    around the compile and the previous key put back after it, panic or
///    not (as `set_compile_lod_key` is, `Restore`). The key is not in
///    [`Facts`] or the record key, so the caller keeps the variant per key
///    itself, and a plain compile never runs with a key set. The GL core's
///    entry for this step is `shaderc::wide128_variant` ([`wide128_variant`]).
#[cfg(feature = "gpu-vivante")]
pub fn wide128_sensitivity(sh: &ShcShader) -> u32 {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    /* a row of the precompiled table carries the answer the generator got
     * from the lines below: no front end at a table-made program's first
     * draw */
    if let Some(bits) = crate::shaderc::precompiled::wide128(sh) {
        return bits;
    }
    base_of(sh).map_or(0, |rec| wide128_sensitivity_of(rec.stage, rec.source))
}

/// [`wide128_sensitivity`] of a record's stage and source.
#[cfg(feature = "gpu-vivante")]
fn wide128_sensitivity_of(stage: u32, source: &[u8]) -> u32 {
    let stage = match stage {
        SHC_STAGE_VERTEX => super::sema::Stage::Vertex,
        SHC_STAGE_FRAGMENT => super::sema::Stage::Fragment,
        _ => return 0,
    };
    struct Restore(LodKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_compile_lod_key(self.0);
        }
    }
    let _restore = Restore(crate::shaderc::set_compile_lod_key(LodKey::NONE));
    store::with_scratch(|a| {
        let Some(text) = core::str::from_utf8(source).ok().and_then(|s| a.alloc_str(s).ok()) else {
            return 0;
        };
        let Ok(l) = super::lower::compile_to_ir(a, stage, text) else {
            return 0;
        };
        l.module.instrs.iter().fold(0u32, |acc, op| match *op {
            ir::Op::Tex { sampler, shadow: false, .. } if (sampler as usize) < wide128::UNITS => acc | 1 << sampler,
            _ => acc,
        })
    })
    .unwrap_or(0)
}

/// The stage's [`wide128::Planes`] key for one draw: of the bindings in
/// `sense` (the stage's [`wide128_sensitivity`]), those whose `companion`
/// fact is `Some(c)` (binding `b`'s texture is two planes, its B,A plane at
/// slot `c`; see the call contract there), each with its companion. A
/// binding outside `sense` or past `companion` is not keyed, so a draw that
/// binds a 128-bit texture to a binding the shader never samples builds no
/// variant. [`wide128::Planes::NONE`] when nothing is keyed.
#[cfg(feature = "gpu-vivante")]
pub fn wide128_planes(sense: u32, companion: &[Option<u8>]) -> wide128::Planes {
    /* One key, changed in place. A fold that passed the key (about 170
     * bytes) by value copied it twice a unit, 32 units a stage: 128 copies
     * at every draw of a program that samples a texture (issue #30666). */
    let mut p = wide128::Planes::NONE;
    for (b, c) in companion.iter().take(wide128::UNITS).enumerate() {
        if let Some(c) = *c {
            if sense & 1 << b != 0 {
                p = p.with(b as u8, c);
            }
        }
    }
    p
}

/// [`wide128_planes`], each keyed unit `b` also reading the lane sources
/// `sources[b]` (the GL texture swizzle composed onto the binding,
/// [`wide128::Planes::swizzle`]). The sources of a unit that is not keyed
/// are ignored.
#[cfg(feature = "gpu-vivante")]
pub fn wide128_planes_swizzled(
    sense: u32,
    companion: &[Option<u8>],
    sources: &[[u8; 4]; wide128::UNITS],
) -> wide128::Planes {
    /* in place, as `wide128_planes` */
    let mut p = wide128::Planes::NONE;
    for (b, c) in companion.iter().take(wide128::UNITS).enumerate() {
        if let Some(c) = *c {
            if sense & 1 << b != 0 {
                p = p.with_swizzle(b as u8, c, sources[b]);
            }
        }
    }
    p
}

/// `sha` chained with `extra` as [`record_key`] chains its facts.
#[cfg(feature = "gpu-vivante")]
fn chain_key(sha: [u8; 32], extra: &[u8]) -> [u8; 32] {
    let mut both = [0u8; 64];
    both[..32].copy_from_slice(&sha);
    both[32..].copy_from_slice(&sha256(extra));
    sha256(&both)
}

/// [`wide128_variant`]'s record key: `sha` chained with `"wide128-planes"`
/// and the plane key (only the units in the mask and their companions), then,
/// when a keyed unit is not the identity, `"wide128-swizzle"` and the lane
/// sources of the keyed units; then, when a unit compares its shadow
/// look-ups in the shader ([`wide128::Planes::cmp_mask`]), `"shadow-cmp"`
/// and the mask with each unit's function. A key with every unit the
/// identity and no compare unit is the one it always was.
#[cfg(feature = "gpu-vivante")]
fn planes_record_key(sha: [u8; 32], planes: wide128::Planes) -> [u8; 32] {
    let mut key = [0u8; 8 + wide128::UNITS];
    key[..4].copy_from_slice(&planes.mask.to_le_bytes());
    key[4..8].copy_from_slice(&(planes.mask & planes.no_alpha).to_le_bytes());
    for (u, k) in key[8..].iter_mut().enumerate() {
        *k = planes.companion_of(u as u8).unwrap_or(0);
    }
    let mut sha = chain_key(chain_key(sha, b"wide128-planes"), &key);
    let mut sw = [0u8; 4 * wide128::UNITS];
    let mut swizzled = false;
    for u in 0..wide128::UNITS {
        if planes.mask & 1 << u != 0 && planes.swizzle_of(u as u8) != wide128::IDENTITY {
            sw[4 * u..4 * u + 4].copy_from_slice(&planes.swizzle_of(u as u8));
            swizzled = true;
        }
    }
    if swizzled {
        sha = chain_key(chain_key(sha, b"wide128-swizzle"), &sw);
    }
    /* the units whose shadow look-ups compare in the shader, and each one's
     * function: only when there is one, so a 128-bit key is the one it
     * always was */
    if planes.cmp_mask != 0 {
        let mut cmp = [0u8; 4 + wide128::UNITS];
        cmp[..4].copy_from_slice(&planes.cmp_mask.to_le_bytes());
        for (u, k) in cmp[4..].iter_mut().enumerate() {
            *k = planes.compare_of(u as u8).unwrap_or(0xff);
        }
        sha = chain_key(chain_key(sha, b"shadow-cmp"), &cmp);
    }
    sha
}

/// [`rt_planes_variant`]'s record key: `sha` chained with `"wide128-rt"` and
/// the target mask.
#[cfg(feature = "gpu-vivante")]
fn rt_record_key(sha: [u8; 32], rt: super::vivante::wide128_rt::RtPlanes) -> [u8; 32] {
    chain_key(chain_key(sha, b"wide128-rt"), &[rt.mask])
}

/// Step 4 of [`wide128_sensitivity`]'s call contract: `sh` compiled again
/// with its look-ups on the units of `planes` split into their two plane
/// look-ups (`wide128::split_planes`) and for the sampler-state key `lod`
/// (as `sampler_variant` compiles it), with the attribute map and the
/// constant W it was compiled with. 0 and `*out` filled, which the caller
/// releases (`shaderc::release_shader`) like a sampler variant, or < 0 and
/// a log ([`crate::shaderc::VARIANT_NO_ROOM`] as for every draw's variant).
/// An empty `planes` is `sampler_variant(sh, lod)` exactly: `lod` 0 copies
/// the input.
///
/// The key is set around the compile only and the previous one put back
/// after it, panic or not (as `set_compile_lod_key` is). It is not in
/// [`Facts`], so the record is keyed apart instead: its record key is the
/// one [`record_key`] gives, chained with the plane key, so a plain compile
/// of the same source never finds the split record, nor this one the plain.
/// A fragment result is linked by the caller (`link`) as a sampler
/// variant is. Its blend variants (`blend_variant`) do not inherit the
/// plane key: they are compiled from the source and the [`Facts`] alone.
#[cfg(feature = "gpu-vivante")]
pub fn wide128_variant(
    sh: &ShcShader,
    planes: wide128::Planes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    if planes.is_empty() {
        // SAFETY: a real shader and output, and a log of the size announced.
        return unsafe { online_sampler_variant(sh, lod.bits(), lod.compare_func, out, log.as_mut_ptr(), log.len()) };
    }
    // SAFETY: a log valid for its length.
    let mut log = unsafe { CStrWriter::new(log.as_mut_ptr(), log.len()) };
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    let Some(base) = base_of(sh) else {
        let _ = log.write_str("online shaderc: a 128-bit plane variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.blend_key != 0 || !(base.stage == SHC_STAGE_VERTEX || base.stage == SHC_STAGE_FRAGMENT) {
        let _ = log.write_str("online shaderc: a 128-bit plane variant of a blend variant");
        return -EINVAL; /* a variant of the plain shader only; blending comes after */
    }
    let facts = Facts { lod_key: lod, ..Facts::of(&base) };
    let sha = planes_record_key(record_key(base.glsl(), &ZeroList::EMPTY, base.attrib_map, facts), planes);
    struct Restore(wide128::Planes);
    impl Drop for Restore {
        fn drop(&mut self) {
            wide128::set_compile_planes(self.0);
        }
    }
    let _restore = Restore(wide128::set_compile_planes(planes));
    match variant_keyed(sha, base.stage, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(v) => {
            *out = v;
            0
        }
        Err(rc) => rc,
    }
}

/// `sh` compiled again with the colour outputs on the targets of `rt` split
/// into their two plane stores (`wide128_rt::split_outputs`; docs/notes/
/// gc-128bit-rt-shader.md), for the sampler-state key `lod`. Results as
/// [`wide128_variant`]: 0 and `*out` filled, released by the caller, or < 0
/// and a log. An empty `rt` is `sampler_variant(sh, lod)` exactly, record key
/// and bytes (`lod` 0 copies the input), so no existing entry moves.
///
/// The key is set around the compile only and the previous one put back, panic
/// or not. The record key is [`record_key`] chained with `"wide128-rt"` and
/// the mask, so a plain compile of the same source never finds the keyed
/// record, nor this one the plain, and two masks keep two records. A fragment
/// variant of the plain shader only. The GL core reaches it through
/// [`wide128_rt_variant`]. The
/// code generator reads the key (`wide128_rt::split_outputs`): a keyed output
/// that the shader stores is refused (-ENOTSUP) until its second plane has a
/// register.
#[cfg(feature = "gpu-vivante")]
pub fn rt_planes_variant(
    sh: &ShcShader,
    rt: super::vivante::wide128_rt::RtPlanes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    use super::vivante::wide128_rt as rtp;
    if rt.is_empty() {
        // SAFETY: a real shader and output, and a log of the size announced.
        return unsafe { online_sampler_variant(sh, lod.bits(), lod.compare_func, out, log.as_mut_ptr(), log.len()) };
    }
    // SAFETY: a log valid for its length.
    let mut log = unsafe { CStrWriter::new(log.as_mut_ptr(), log.len()) };
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    let Some(base) = base_of(sh) else {
        let _ =
            log.write_str("online shaderc: a render-target plane variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.blend_key != 0 || base.stage != SHC_STAGE_FRAGMENT {
        let _ = log.write_str("online shaderc: a render-target plane variant of a non-fragment or blend variant");
        return -EINVAL;
    }
    let facts = Facts { lod_key: lod, ..Facts::of(&base) };
    let sha = rt_record_key(record_key(base.glsl(), &ZeroList::EMPTY, base.attrib_map, facts), rt);
    struct Restore(rtp::RtPlanes);
    impl Drop for Restore {
        fn drop(&mut self) {
            rtp::set_compile_rt_planes(self.0);
        }
    }
    let _restore = Restore(rtp::set_compile_rt_planes(rt));
    match variant_keyed(sha, base.stage, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(v) => {
            *out = v;
            0
        }
        Err(rc) => rc,
    }
}

/// A fragment shader keyed by both a sampler plane key `planes` (its look-ups
/// on 128-bit textures split, as [`wide128_variant`]) and a render-target key
/// `rt` (its colour outputs on 128-bit targets split, as
/// [`rt_planes_variant`]), compiled with both keys set around one compile
/// (docs/notes/gc-128bit-render-targets.md, "One variant for both keys").
/// Results as [`wide128_variant`]. An empty `rt` is `wide128_variant(sh,
/// planes, lod)` exactly and an empty `planes` is `rt_planes_variant(sh, rt,
/// lod)` exactly, record keys and bytes, so no existing entry moves. With both
/// keys the record key is [`record_key`] chained with the plane key (as
/// [`wide128_variant`] chains it, swizzle included), then with `"wide128-rt"`
/// and the mask: a record of neither single entry. A fragment variant of the
/// plain shader only.
#[cfg(feature = "gpu-vivante")]
pub fn wide128_rt_variant(
    sh: &ShcShader,
    planes: wide128::Planes,
    rt: super::vivante::wide128_rt::RtPlanes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    use super::vivante::wide128_rt as rtp;
    if rt.is_empty() {
        return wide128_variant(sh, planes, lod, out, log);
    }
    if planes.is_empty() {
        return rt_planes_variant(sh, rt, lod, out, log);
    }
    // SAFETY: a log valid for its length.
    let mut log = unsafe { CStrWriter::new(log.as_mut_ptr(), log.len()) };
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    let Some(base) = base_of(sh) else {
        let _ = log
            .write_str("online shaderc: a 128-bit plane and target variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.blend_key != 0 || base.stage != SHC_STAGE_FRAGMENT {
        let _ = log.write_str("online shaderc: a 128-bit plane and target variant of a non-fragment or blend variant");
        return -EINVAL;
    }
    let facts = Facts { lod_key: lod, ..Facts::of(&base) };
    let sha =
        rt_record_key(planes_record_key(record_key(base.glsl(), &ZeroList::EMPTY, base.attrib_map, facts), planes), rt);
    struct Restore(wide128::Planes, rtp::RtPlanes);
    impl Drop for Restore {
        fn drop(&mut self) {
            wide128::set_compile_planes(self.0);
            rtp::set_compile_rt_planes(self.1);
        }
    }
    let _restore = Restore(wide128::set_compile_planes(planes), rtp::set_compile_rt_planes(rt));
    match variant_keyed(sha, base.stage, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(v) => {
            *out = v;
            0
        }
        Err(rc) => rc,
    }
}

/// `lod_sensitivity`: which bindings' filter state `sh`'s code depends on
/// ([`LodKey::bits`]); 0 for a shader this back end did not compile.
#[doc(hidden)]
pub unsafe extern "C" fn online_lod_sensitivity(sh: *const ShcShader) -> u64 {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    if sh.is_null() {
        return 0;
    }
    // SAFETY: sh is non-null and points at a shc_shader.
    let sh = unsafe { sh.read() };
    /* a precompiled row's was recorded with it (the front end need not run) */
    if let Some(bits) = crate::shaderc::precompiled::sensitivity(&sh) {
        return bits;
    }
    base_of(&sh).map_or(0, |rec| sensitivity_of(&rec).bits())
}

/// The V3D programs' draw-time sampler variants asked for, built and
/// refused, since boot: each one is a fragment compile (or a cache hit) and
/// a whole-program link at draw time. The GL core keeps a program's
/// variants (`lod_variant_for`), so a steady scene stops asking; a count
/// that grows every frame is a program re-linking every frame. The V3D
/// back end prints it with its arena high-water lines.
#[cfg(feature = "gpu-v3d")]
static V3D_VARIANTS_BUILT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "gpu-v3d")]
static V3D_VARIANTS_REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// `(built, refused)`: the V3D programs' draw-time sampler variants since
/// boot ([`V3D_VARIANTS_BUILT`]).
#[cfg(feature = "gpu-v3d")]
pub fn v3d_sampler_variants() -> (u32, u32) {
    use core::sync::atomic::Ordering::Relaxed;
    (V3D_VARIANTS_BUILT.load(Relaxed), V3D_VARIANTS_REFUSED.load(Relaxed))
}

/// Host tests of the V3D back end's print: the counts moved as a draw-time
/// variant would move them (the counting itself is
/// `a_v3d_program_has_a_ret32_variant`'s). Under `store::test_lock`. Its
/// one user is the 4.2 table's tests (src/v3d/backend_tests.rs), which a
/// gpu-v3d71 build does not have.
#[cfg(all(feature = "host-test", feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
#[doc(hidden)]
pub fn v3d_sampler_variants_add(built: u32, refused: u32) {
    use core::sync::atomic::Ordering::Relaxed;
    V3D_VARIANTS_BUILT.fetch_add(built, Relaxed);
    V3D_VARIANTS_REFUSED.fetch_add(refused, Relaxed);
}

/// `sampler_variant`: `sh` compiled again for the key whose two words are
/// `key` ([`LodKey::bits`]) and `compare_func` ([`LodKey::compare_func`]),
/// with the attribute map and the constant W it was compiled with. A draw's
/// variant, so at the program's end of the keep region; cached under the
/// source and the key like a blend variant. The caller links a fragment
/// result (`link`), which keeps the key.
#[doc(hidden)]
pub unsafe extern "C" fn online_sampler_variant(
    sh: *const ShcShader,
    key: u64,
    compare_func: u64,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: the caller passes a null log, or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if sh.is_null() || out.is_null() {
        let _ = log.write_str("online shaderc: NULL shader or output");
        return -EINVAL;
    }
    // SAFETY: sh is non-null and points at a shc_shader; read by value
    // because `out` may be the same object.
    let sh = unsafe { sh.read() };
    let lod_key = LodKey::from_words(key, compare_func);
    if lod_key.is_none() {
        retain(&sh);
        // SAFETY: out is non-null and points at the caller's shc_shader.
        unsafe { out.write(sh) };
        return 0;
    }
    let Some(base) = base_of(&sh) else {
        let _ = log.write_str("online shaderc: a sampler-state variant of a shader this back end did not compile");
        return -EINVAL;
    };
    /* The V3D: the program record's variant is its fragment stage compiled
     * with the key, which the caller links to the vertex shader as any
     * fragment variant (lod_variant_for); the link builds the program with
     * the stage's key (`link_program`). `ret32` and `fixed_depth` are its
     * keys (`mip_free` shares `fixed_depth`'s bits, LodKey::bits). */
    #[cfg(feature = "gpu-v3d")]
    if base.blend_key == V3D_PROGRAM_KEY {
        use core::sync::atomic::Ordering::Relaxed;
        let k = lod_key;
        if k.mip_free != 0 || k.mag_switch != 0 || k.sample_kill || k.compare_func != 0 {
            V3D_VARIANTS_REFUSED.fetch_add(1, Relaxed);
            let _ =
                write!(log, "online shaderc: the V3D has no sampler-state variant for key {key:#x}/{compare_func:#x}");
            return -EINVAL;
        }
        let facts = Facts {
            w_constant: false,
            lod_key: k,
            vtx_key: VtxKey::NONE,
            uni_key: UniKey::NONE,
            const_regs: crate::shaderc::CONST_REGS_FILE,
            if_lowering: base.if_lowering,
            fs_reads: FsReads::NONE,
            consts: LinkConsts::NONE,
            snir: SnirPartner::NONE,
            viv_rows: VivRows::NONE,
        };
        return match variant_of(SHC_STAGE_FRAGMENT, &base, 0, None, facts, &mut log) {
            Ok(sh) => {
                V3D_VARIANTS_BUILT.fetch_add(1, Relaxed);
                // SAFETY: out is non-null and points at the caller's shc_shader.
                unsafe { out.write(sh) };
                0
            }
            Err(rc) => {
                V3D_VARIANTS_REFUSED.fetch_add(1, Relaxed);
                rc
            }
        };
    }
    if base.blend_key != 0 || !(base.stage == SHC_STAGE_VERTEX || base.stage == SHC_STAGE_FRAGMENT) {
        let _ = log.write_str("online shaderc: a sampler-state variant of a blend variant");
        return -EINVAL; /* a variant of the plain shader only; blending comes after */
    }
    let facts = Facts { lod_key, ..Facts::of(&base) };
    match variant_of(base.stage, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

/// `vertex_variant`: the vertex shader `sh` compiled again for a vertex-input
/// key (`vtx_lo`, `vtx_hi`: [`VtxKey::words`]) and the sampler-state key
/// of its stage (`key`, `compare_func`, as [`online_sampler_variant`]
/// takes them), everything else as `sh` was compiled (the attribute map
/// among it). The keyed locations read the raw words of their array's
/// source format and decode them (`vtxfmt`). A key of no location is
/// [`online_sampler_variant`]. Only the PowerVR's code generator decodes;
/// another GPU's build refuses a key with `-ENOTSUP`, and its draws keep
/// the GL core's conversion.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn online_vertex_variant(
    sh: *const ShcShader,
    key: u64,
    compare_func: u64,
    vtx_lo: u64,
    vtx_hi: u64,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    let vtx_key = VtxKey::from_words(vtx_lo, vtx_hi);
    if vtx_key.is_none() {
        // SAFETY: the caller's contract, passed straight through.
        return unsafe { online_sampler_variant(sh, key, compare_func, out, log, log_sz) };
    }
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: the caller passes a null log, or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if sh.is_null() || out.is_null() {
        let _ = log.write_str("online shaderc: NULL shader or output");
        return -EINVAL;
    }
    if !cfg!(feature = "gpu-powervr") {
        let _ = log.write_str("online shaderc: only the PowerVR's vertex stage decodes its inputs");
        return -ENOTSUP;
    }
    // SAFETY: sh is non-null and points at a shc_shader; read by value
    // because `out` may be the same object.
    let sh = unsafe { sh.read() };
    let Some(base) = base_of(&sh) else {
        let _ = log.write_str("online shaderc: a vertex-input variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.blend_key != 0 || base.stage != SHC_STAGE_VERTEX {
        let _ = log.write_str("online shaderc: a vertex-input variant of a fragment shader");
        return -EINVAL;
    }
    let facts = Facts { lod_key: LodKey::from_words(key, compare_func), vtx_key, ..Facts::of(&base) };
    match variant_of(SHC_STAGE_VERTEX, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(sh) => {
            // SAFETY: out is non-null and points at the caller's shc_shader.
            unsafe { out.write(sh) };
            0
        }
        Err(rc) => rc,
    }
}

/* ---- uniform-value variants (shaderc::UniKey, issue #29236) ---------------- */

/// How much of what a stage runs one keyed word must save, in eighths
/// ([`uniform_sensitivity`]): a word whose branches hold less is left to
/// the general program. Mapbox's line vertex shader: its mask word saves
/// 606 of the 1,104 IR instructions the front end leaves (folded with no
/// key), its `u_has_dash` 77 and `u_has_border` 34; only the mask clears an
/// eighth (138). Keying the two bools too would multiply the variants a
/// scene asks for by four for a tenth of the saving.
pub const UNI_MIN_SAVED_EIGHTHS: u8 = 1;

/// `sh`'s uniform words that decide a branch worth a variant: at most
/// [`UNI_KEY_WORDS`] dword offsets of its flat uniform array, written to
/// `out`, the largest saving first; how many. A word qualifies when it is
/// an integer or bool word (a default-block uniform or a block member) read
/// at a fixed offset, a branch's condition can depend on it, and reading it
/// as a constant removes at least [`UNI_MIN_SAVED_EIGHTHS`] of the stage's
/// IR instructions (`dead_branch::branch_words`). 0 for a shader this back
/// end did not compile, a fragment shader (the GL core keys the vertex
/// stage only), a build whose GPU has no such variant
/// ([`uniform_variant`]), and a source the front end cannot run again.
///
/// One front-end run, then three folds for each word a condition can
/// depend on; asked once per program, at its first draw (3.3 ms on the host
/// for Mapbox's line shader, issue #29236).
pub fn uniform_sensitivity(sh: &ShcShader, out: &mut [u16; UNI_KEY_WORDS]) -> usize {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    if !cfg!(feature = "gpu-powervr") {
        return 0;
    }
    let Some(rec) = base_of(sh) else { return 0 };
    if rec.stage != SHC_STAGE_VERTEX || rec.blend_key != 0 {
        return 0;
    }
    struct Restore(LodKey, UniKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_compile_lod_key(self.0);
            crate::shaderc::set_compile_uni_key(self.1);
        }
    }
    let _restore =
        Restore(crate::shaderc::set_compile_lod_key(LodKey::NONE), crate::shaderc::set_compile_uni_key(UniKey::NONE));
    store::with_scratch(|a| {
        let Some(text) = core::str::from_utf8(rec.source).ok().and_then(|s| a.alloc_str(s).ok()) else {
            return 0;
        };
        let Ok(l) = super::lower::compile_to_ir(a, super::sema::Stage::Vertex, text) else {
            return 0;
        };
        let mut words = [super::dead_branch::BranchWord::default(); UNI_KEY_WORDS];
        let min = super::dead_branch::MinSaved::Eighths(UNI_MIN_SAVED_EIGHTHS);
        let n = super::dead_branch::branch_words(a, &l.module, min, &mut words).unwrap_or(0);
        for (o, w) in out.iter_mut().zip(&words[..n]) {
            *o = w.dword;
        }
        n
    })
    .unwrap_or(0)
}

/// The vertex shader `sh` compiled again with the words of `uni` read as
/// their values (`dead_branch::fold_module_with`: a branch on them folds,
/// with the reads only the other side used), for the vertex-input key
/// `vtx` and the sampler-state key `lod` as [`online_vertex_variant`]
/// takes them, everything else as `sh` was compiled. The interface is
/// `sh`'s: the same uniforms, blocks, attributes and varyings, so the
/// program's fragment shader and its uniform arrays serve it. 0 and `*out`
/// filled (the caller releases it like a vertex-input variant), or < 0 and
/// a log ([`crate::shaderc::VARIANT_NO_ROOM`] as for every draw's
/// variant). An empty `uni` is [`online_vertex_variant`]. Cached under the
/// source and the three keys. Only the PowerVR's build makes one;
/// another's refuses with `-ENOTSUP`.
pub fn uniform_variant(
    sh: &ShcShader,
    lod: LodKey,
    vtx: VtxKey,
    uni: UniKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    if uni.is_none() {
        let [lo, hi] = vtx.words();
        // SAFETY: a real shader and output, and a log of the size announced.
        return unsafe {
            online_vertex_variant(sh, lod.bits(), lod.compare_func, lo, hi, out, log.as_mut_ptr(), log.len())
        };
    }
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    // SAFETY: a log valid for its length.
    let mut log = unsafe { CStrWriter::new(log.as_mut_ptr(), log.len()) };
    if !cfg!(feature = "gpu-powervr") {
        let _ = log.write_str("online shaderc: only the PowerVR's draws take uniform-value variants");
        return -ENOTSUP;
    }
    if usize::from(uni.n) > UNI_KEY_WORDS {
        let _ = log.write_str("online shaderc: a uniform-value key this back end cannot compile");
        return -EINVAL;
    }
    let Some(base) = base_of(sh) else {
        let _ = log.write_str("online shaderc: a uniform-value variant of a shader this back end did not compile");
        return -EINVAL;
    };
    if base.blend_key != 0 || base.stage != SHC_STAGE_VERTEX {
        let _ = log.write_str("online shaderc: a uniform-value variant of a fragment shader");
        return -EINVAL;
    }
    let facts = Facts { lod_key: lod, vtx_key: vtx, uni_key: uni, ..Facts::of(&base) };
    /* The attribute registers are `sh`'s: the draw fetches by the program's
     * table (`gl::draw` `vertex_inputs(&p.rvs)`), and folding the keyed
     * branch can leave an attribute only its dropped arm read, which would
     * rank every later one four registers early (dEQP-GLES3
     * shaders.random.all_features.vertex.28). Every location `sh` places is
     * placed in the variant too (`abi::set_compile_placed_floor`). The
     * floor follows from the source and the map, which the cache key
     * already holds. */
    struct Floor(u32);
    impl Drop for Floor {
        fn drop(&mut self) {
            super::powervr::abi::set_compile_placed_floor(self.0);
        }
    }
    let _floor = Floor(super::powervr::abi::set_compile_placed_floor(placed_locations(sh)));
    match variant_of(SHC_STAGE_VERTEX, &base, 0, base.attrib_map, facts, &mut log) {
        Ok(v) => {
            *out = v;
            0
        }
        Err(rc) => rc,
    }
}

/// The attribute locations `sh`'s record gives registers: one bit per row
/// of its attribute table (a matrix has a row per column), the table the
/// draw fetches by.
fn placed_locations(sh: &ShcShader) -> u32 {
    let rows = &sh.attribs[..(sh.num_attribs as usize).min(sh.attribs.len())];
    rows.iter().filter(|r| r.location < 32).fold(0u32, |m, r| m | 1 << r.location)
}

/// The uniform key `sh` was compiled for ([`uniform_variant`]):
/// [`UniKey::NONE`] for every other shader. For the GL core's host tests.
pub fn uni_key_of(sh: &ShcShader) -> UniKey {
    // SAFETY: a live record is valid until its last holder releases it, and
    // the caller holds `sh`.
    record_of(sh).map_or(UniKey::NONE, |p| unsafe { (*p).uni_key })
}

/* ---- discards that only uniforms decide (kill_guard, issue #31633) -------- */

/// The plan of fragment shader `sh`'s discards
/// ([`super::kill_guard::KillGuards`]): the conditions around them that
/// only uniforms decide, for a draw to ask with the values it has. The
/// words it names are dwords of `sh`'s flat uniform array. `None` for a
/// shader this back end did not compile (a precompiled row's too), a
/// vertex shader, a variant, a shader with no discard, one whose discards no draw can know about (the
/// module's rules), and a source the front end cannot run again.
///
/// A draw whose plan says [`super::kill_guard::Fate::NoKill`] takes the
/// shader compiled without its discards: the sampler-state variant
/// ([`online_sampler_variant`]) of a key with [`LodKey::no_kill`].
///
/// One front-end run; asked once per program, at its first draw. The plan
/// is of the source alone, as [`uniform_sensitivity`]'s answer is: what the
/// link folds into the stage (a varying its vertex shader writes a
/// constant to) can only make a condition the plan left out decidable,
/// never one it took wrong.
pub fn kill_guards(sh: &ShcShader) -> Option<super::kill_guard::KillGuards> {
    #[cfg(feature = "host-test")]
    let _serial = store::test_lock();
    if sh.uses_discard == 0 {
        return None;
    }
    /* a record of this back end's own: the precompiled table has no row
     * for the variant a plan asks for, so its shaders get no plan */
    // SAFETY: a live record is valid until its last holder releases it, and
    // the caller holds `sh`.
    let rec = record_of(sh).map(|p| Base::of_record(unsafe { &*p }))?;
    if rec.stage != SHC_STAGE_FRAGMENT || rec.blend_key != 0 || !rec.lod_key.is_none() {
        return None;
    }
    struct Restore(LodKey, UniKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::shaderc::set_compile_lod_key(self.0);
            crate::shaderc::set_compile_uni_key(self.1);
        }
    }
    let _restore =
        Restore(crate::shaderc::set_compile_lod_key(LodKey::NONE), crate::shaderc::set_compile_uni_key(UniKey::NONE));
    store::with_scratch(|a| {
        let text = core::str::from_utf8(rec.source).ok().and_then(|s| a.alloc_str(s).ok())?;
        let l = super::lower::compile_to_ir(a, super::sema::Stage::Fragment, text).ok()?;
        /* constant conditions first, as every compile folds them */
        let m = super::dead_branch::fold_module(a, &l.module).ok()?;
        super::kill_guard::KillGuards::of(a, &m).ok()?
    })
    .flatten()
}

/* ---- registration -------------------------------------------------------- */

/// The in-process back end.
pub static SHC_ONLINE: ShcBackend = ShcBackend {
    compile: Some(online_compile),
    link: Some(online_link),
    blend_variant: Some(online_blend_variant),
    compile_vs_linked: Some(online_compile_vs_linked),
    lod_sensitivity: Some(online_lod_sensitivity),
    sampler_variant: Some(online_sampler_variant),
    vertex_variant: Some(online_vertex_variant),
};

/// `shc_online_register()`: make this the current back end.
///
/// # Safety
/// Single-threaded by contract, like the other back ends' registration hooks.
#[no_mangle]
pub unsafe extern "C" fn shc_online_register() -> *const ShcBackend {
    selection_made();
    // SAFETY: a plain store; no reference to the static is formed.
    unsafe { crate::shaderc::g_shaderc = &SHC_ONLINE };
    &SHC_ONLINE
}

/// Set once a back end is in place: by the first `shaderc::backend()` call
/// ([`select_once`]), or by an explicit registration before it.
static SELECTED: Global<bool> = Global::new(false);

/// An explicit registration (`shc_online_register`, `shc_offline_register`)
/// is the selection: the first `shaderc::backend()` call keeps it instead of
/// installing this back end over it (gles_shaderc.h: "select a backend
/// explicitly, before the first GL call").
pub fn selection_made() {
    // SAFETY: single-threaded by contract.
    *unsafe { SELECTED.get() } = true;
}

/// Apply the selection once, on the first `shaderc::backend()` call.
///
/// See the module note: the feature is the selection, and a `host-test`
/// build never auto-selects.
pub fn select_once() {
    select(wanted());
}

/// [`select_once`] with the build's answer to "install this back end?"
/// passed in, so a test can run the product's path.
fn select(install: bool) {
    // SAFETY: single-threaded by contract.
    let done = unsafe { SELECTED.get() };
    if *done {
        return;
    }
    *done = true;
    if install {
        // SAFETY: a plain store; no reference to the static is formed.
        unsafe { crate::shaderc::g_shaderc = &SHC_ONLINE };
    }
}

/// Whether to install this back end: always, except in a `host-test` build,
/// whose tests install their own back ends.
fn wanted() -> bool {
    !cfg!(feature = "host-test")
}

/// The cache's own test, on a record made by hand: it compiles nothing, so
/// it is this crate's on every GPU.
#[cfg(test)]
mod cache_tests {
    use super::store::test_lock;
    use super::*;

    #[test]
    fn the_cache_reports_its_overflow_instead_of_evicting_silently() {
        let _serial = test_lock();
        let _keep = store::begin_keep().expect("no compile is open"); /* the fake record's memory */
        /* The cache is a bounded array; when it is full the compile still
         * works, and the count says how often that happened -- so "slow" can
         * be told from "too small". */
        cache_clear();
        // SAFETY: single-threaded by contract.
        let c = unsafe { CACHE.get() };
        c.used = CACHE_SLOTS;
        let rec = store::keep()
            .alloc_filled(
                1,
                Compiled {
                    magic: MAGIC,
                    refs: 1,
                    extent: store::KeepExtent::EMPTY,
                    sha: [0; 32],
                    stage: SHC_STAGE_VERTEX,
                    blend_key: 0,
                    switches: 0,
                    source: b"",
                    parent: core::ptr::null_mut(),
                    source_sha: [0; 32],
                    w_constant: false,
                    lod_key: LodKey::NONE,
                    vtx_key: VtxKey::NONE,
                    uni_key: UniKey::NONE,
                    const_regs: crate::shaderc::CONST_REGS_FILE,
                    if_lowering: IfLowering::Default,
                    shader: ShcShader::ZERO,
                    blocks: crate::shaderc::ShcBlocks::EMPTY,
                    attrib_map: None,
                    fs_reads: FsReads::NONE,
                    consts: LinkConsts::NONE,
                    snir: SnirPartner::NONE,
                    viv_rows_unshared: false,
                    backend_priv: core::ptr::null(),
                },
            )
            .expect("the keep arena has room for one record");
        let ptr = rec.as_ptr();
        // SAFETY: an ambient keep arena's allocations are kept for the process.
        cache_put(unsafe { &*ptr });
        let (used, overflowed, _, _) = stats();
        assert_eq!((used, overflowed), (CACHE_SLOTS, 1));
        cache_clear();
    }
}

/// This back end's tests (backend_tests.rs): they compile shaders, so they
/// are a file of their own, which the binary that has the build's code
/// generator compiles: this crate's, but on the Mali, whose code generator
/// is a crate above this one (mali/lib.rs declares them there, under the
/// same path).
#[cfg(all(test, not(feature = "gpu-mali")))]
#[path = "backend_tests.rs"]
mod tests;

/* The GC7000's 128-bit sensitivity, and ES 3.00 sources (the integer
 * samplers), which a report-es2 build refuses. */
#[cfg(all(test, feature = "gpu-vivante", not(feature = "report-es2")))]
mod wide128_tests {
    use super::*;
    use std::format;
    use std::string::String;

    /// `src` compiled for `stage` through the entry point, as the GL core does.
    fn compiled(stage: u32, src: &str) -> ShcShader {
        let text = format!("{src}\0");
        let mut sh = ShcShader::ZERO;
        let mut log = [0u8; 256];
        // SAFETY: a NUL-terminated source, a real output and log.
        let rc =
            unsafe { online_compile(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr().cast(), 256) };
        assert_eq!(rc, 0, "{src}: {}", String::from_utf8_lossy(&log));
        sh
    }

    fn fs(decl: &str, body: &str) -> String {
        format!("#version 300 es\nprecision highp float;\nin vec2 v_uv;\n{decl}\nout vec4 o;\nvoid main() {{ {body} }}")
    }

    /// Float, signed and unsigned samplers each name their binding.
    #[test]
    fn a_fragment_lookup_of_each_sampler_type_names_its_binding() {
        let _serial = store::test_lock();
        for (decl, body) in [
            ("uniform highp sampler2D s;", "o = texture(s, v_uv);"),
            ("uniform highp isampler2D s;", "o = vec4(texture(s, v_uv));"),
            ("uniform highp usampler2D s;", "o = vec4(texture(s, v_uv));"),
            ("uniform highp usampler2D s;", "o = vec4(texelFetch(s, ivec2(v_uv), 0));"),
        ] {
            let sh = compiled(SHC_STAGE_FRAGMENT, &fs(decl, body));
            assert_eq!(wide128_sensitivity(&sh), 1, "{decl} {body}");
            release(&sh);
        }
        let three = "uniform highp sampler2D a;\nuniform highp isampler2D b;\nuniform highp usampler2D c;";
        let sh = compiled(
            SHC_STAGE_FRAGMENT,
            &fs(three, "o = texture(a, v_uv) + vec4(texture(b, v_uv)) + vec4(texture(c, v_uv));"),
        );
        assert_eq!(wide128_sensitivity(&sh), 0b111, "three bindings, each its own bit");
        release(&sh);
    }

    /// Nothing sampled, only a size asked, or only a shadow comparison:
    /// no binding a plane split would change.
    #[test]
    fn no_sampler_a_size_or_a_shadow_lookup_reports_none() {
        let _serial = store::test_lock();
        let none = compiled(SHC_STAGE_FRAGMENT, &fs("", "o = vec4(v_uv, 0.0, 1.0);"));
        assert_eq!(wide128_sensitivity(&none), 0);
        let size =
            compiled(SHC_STAGE_FRAGMENT, &fs("uniform highp sampler2D s;", "o = vec4(textureSize(s, 0), 0, 1);"));
        assert_eq!(wide128_sensitivity(&size), 0, "textureSize reads the primary unit");
        for sh in [&none, &size] {
            release(sh);
        }
        /* the GC7000 selects a shadow look-up (select/tex_shadow.rs), so
         * its record is asked, and its source too: the two agree */
        let shadow = "uniform highp sampler2DShadow d;\nuniform highp sampler2D s;";
        let mixed = fs(shadow, "o = texture(s, v_uv) * texture(d, vec3(v_uv, 0.5));");
        let sense = wide128_sensitivity_of(SHC_STAGE_FRAGMENT, mixed.as_bytes());
        assert_eq!(sense.count_ones(), 1, "the 2D sampler only, not the shadow one: {sense:#b}");
        let mixed_sh = compiled(SHC_STAGE_FRAGMENT, &mixed);
        assert_eq!(wide128_sensitivity(&mixed_sh), sense, "the record answers as its source");
        let alone = fs("uniform highp sampler2DShadow d;", "o = vec4(texture(d, vec3(v_uv, 0.5)));");
        assert_eq!(wide128_sensitivity_of(SHC_STAGE_FRAGMENT, alone.as_bytes()), 0, "a shadow sampler is not reported");
        let alone_sh = compiled(SHC_STAGE_FRAGMENT, &alone);
        assert_eq!(wide128_sensitivity(&alone_sh), 0, "a shadow sampler's record reports none");
        for sh in [&mixed_sh, &alone_sh] {
            release(sh);
        }
        assert_eq!(wide128_sensitivity(&ShcShader::ZERO), 0, "a shader this back end did not compile");
    }

    /// The vertex stage's look-ups are reported too, and the record's
    /// LodKey answer is the one it gave before.
    #[test]
    fn a_vertex_lookup_is_reported_and_the_lod_answer_is_unchanged() {
        let _serial = store::test_lock();
        let vs = "#version 300 es\nin vec4 a;\nuniform highp sampler2D s;\nout vec4 v;\n\
                  void main() { v = textureLod(s, a.xy, 0.0); gl_Position = a; }";
        let sh = compiled(SHC_STAGE_VERTEX, vs);
        // SAFETY: a shader this back end compiled.
        let lod = unsafe { online_lod_sensitivity(&sh) };
        assert_eq!(wide128_sensitivity(&sh), 1);
        // SAFETY: as above.
        assert_eq!(unsafe { online_lod_sensitivity(&sh) }, lod);
        release(&sh);
    }

    /// The draw's key: the sensitive bindings whose texture is two planes,
    /// each with its companion; nothing else.
    #[test]
    fn the_planes_key_is_the_sensitive_bindings_with_a_companion() {
        assert_eq!(wide128_planes(0, &[Some(4), Some(5)]), wide128::Planes::NONE, "nothing sensitive");
        assert_eq!(wide128_planes(0b11, &[None, None]), wide128::Planes::NONE, "no 128-bit texture bound");
        assert_eq!(wide128_planes(0b11, &[]), wide128::Planes::NONE, "no facts");
        let p = wide128_planes(0b101, &[Some(3), Some(4), Some(5)]);
        assert_eq!(p, wide128::Planes::NONE.with(0, 3).with(2, 5), "binding 1 is not sampled");
        assert_eq!(p.companion_of(1), None);
        let p = wide128_planes(0b11, &[None, Some(7)]);
        assert_eq!(p, wide128::Planes::NONE.with(1, 7), "binding 0 holds no 128-bit texture");
        let mut wide = [None; 40];
        wide[31] = Some(1);
        wide[35] = Some(2);
        assert_eq!(wide128_planes(u32::MAX, &wide), wide128::Planes::NONE.with(31, 1), "units past 31 are not keyed");
    }

    /// The swizzled key keys the same units as the plain one and carries
    /// the sources of the keyed ones only.
    #[test]
    fn the_swizzled_key_carries_the_sources_of_keyed_units() {
        let mut src = [wide128::IDENTITY; wide128::UNITS];
        src[0] = [2, 1, 0, 3];
        src[1] = [3, 3, 3, 3];
        let p = wide128_planes_swizzled(0b01, &[Some(3), Some(4)], &src);
        assert_eq!(p, wide128::Planes::NONE.with_swizzle(0, 3, [2, 1, 0, 3]), "binding 1 is not sampled");
        assert_eq!(p.swizzle_of(1), wide128::IDENTITY);
        let ident = [wide128::IDENTITY; wide128::UNITS];
        assert_eq!(wide128_planes_swizzled(0b11, &[Some(3), None], &ident), wide128_planes(0b11, &[Some(3), None]));
    }

    /// The render-target entry: an empty key is today's variant, two masks are
    /// two records, and the keyed record is not the plain one.
    #[test]
    fn rt_planes_variant_keys_its_record_and_an_empty_key_is_todays() {
        use super::super::vivante::wide128_rt::{compile_rt_planes, RtPlanes};
        let _serial = store::test_lock();
        let src = fs("uniform sampler2D s;", "o = texture(s, v_uv);");
        let sh = compiled(SHC_STAGE_FRAGMENT, &src);
        let mut log = [0 as c_char; 256];
        let mut run = |rt: RtPlanes| {
            let mut out = ShcShader::ZERO;
            let rc = rt_planes_variant(&sh, rt, LodKey::NONE, &mut out, &mut log);
            assert_eq!(rc, 0);
            out
        };
        let empty = run(RtPlanes::NONE);
        let (be, bs) = (base_of(&empty).unwrap(), base_of(&sh).unwrap());
        assert_eq!(be.sha, bs.sha, "an empty key is the plain record key");
        assert_eq!(empty.priv_, sh.priv_, "and the same record");
        let a = run(RtPlanes::NONE.with(1));
        let b = run(RtPlanes::NONE.with(2));
        let (ba, bb) = (base_of(&a).unwrap(), base_of(&b).unwrap());
        assert_ne!(ba.sha, bs.sha, "a keyed record is not the plain one");
        assert_ne!(ba.sha, bb.sha, "two masks, two record keys");
        assert_ne!(a.priv_, b.priv_, "two masks, two records");
        assert_eq!(run(RtPlanes::NONE.with(1)).priv_, a.priv_, "the same key finds its record");
        // the output the shader stores: the code generator reads the key,
        // and output 0's B,A half is the companion output 4, row slot 4 + 4
        let mut out = ShcShader::ZERO;
        let rc = rt_planes_variant(&sh, RtPlanes::NONE.with(0), LodKey::NONE, &mut out, &mut log);
        // SAFETY: the entry point ends the log it wrote with a NUL.
        let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
        assert_eq!(rc, 0, "{text}");
        let rows = &out.viv.out[..out.viv.num_out as usize];
        let slots: Vec<_> = rows.iter().map(|o| o.slot).collect();
        assert!(slots.contains(&(4 + 4)), "the B,A plane's row: slots {slots:?}");
        assert_eq!(compile_rt_planes(), RtPlanes::NONE, "key put back");
    }

    /// The entry of both keys: either key empty is the single entry's record,
    /// both keys chain the plane key and then the target key into a record
    /// of neither single entry, and the code generator reads both.
    #[test]
    fn wide128_rt_variant_chains_both_keys_and_an_empty_key_is_the_single_entry() {
        use super::super::vivante::wide128_rt::{compile_rt_planes, RtPlanes};
        let _serial = store::test_lock();
        let src = fs("uniform highp sampler2D s;", "o = texture(s, v_uv);");
        let sh = compiled(SHC_STAGE_FRAGMENT, &src);
        let mut log = [0 as c_char; 256];
        let planes = wide128::Planes::NONE.with(0, 1);
        let rt = RtPlanes::NONE.with(0);
        let mut run = |f: &mut dyn FnMut(&mut ShcShader, &mut [c_char]) -> i32| {
            let mut out = ShcShader::ZERO;
            let rc = f(&mut out, &mut log);
            // SAFETY: the entry point ends the log it wrote with a NUL.
            let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
            assert_eq!(rc, 0, "{text}");
            out
        };
        let lod = LodKey::NONE;
        let w = run(&mut |o, l| wide128_variant(&sh, planes, lod, o, l));
        let r = run(&mut |o, l| rt_planes_variant(&sh, rt, lod, o, l));
        let wn = run(&mut |o, l| wide128_rt_variant(&sh, planes, RtPlanes::NONE, lod, o, l));
        let rn = run(&mut |o, l| wide128_rt_variant(&sh, wide128::Planes::NONE, rt, lod, o, l));
        let plain = run(&mut |o, l| wide128_rt_variant(&sh, wide128::Planes::NONE, RtPlanes::NONE, lod, o, l));
        assert_eq!(wn.priv_, w.priv_, "an empty target key is wide128_variant's record");
        assert_eq!(rn.priv_, r.priv_, "an empty plane key is rt_planes_variant's record");
        assert_eq!(plain.priv_, sh.priv_, "both empty: the plain record");
        let both = run(&mut |o, l| wide128_rt_variant(&sh, planes, rt, lod, o, l));
        let bs = base_of(&sh).unwrap();
        let facts = Facts { lod_key: lod, ..Facts::of(&bs) };
        let chained =
            rt_record_key(planes_record_key(record_key(bs.glsl(), &ZeroList::EMPTY, bs.attrib_map, facts), planes), rt);
        let bb = base_of(&both).unwrap();
        assert_eq!(bb.sha, chained, "the plane key, then the target key");
        for (single, what) in [(&w, "wide128_variant"), (&r, "rt_planes_variant"), (&sh, "the plain")] {
            assert_ne!(bb.sha, base_of(single).unwrap().sha, "not {what}'s record key");
            assert_ne!(both.priv_, single.priv_, "not {what}'s record");
        }
        let other = run(&mut |o, l| wide128_rt_variant(&sh, planes, RtPlanes::NONE.with(1), lod, o, l));
        assert_ne!(other.priv_, both.priv_, "two target masks, two records");
        assert_eq!(run(&mut |o, l| wide128_rt_variant(&sh, planes, rt, lod, o, l)).priv_, both.priv_, "found again");
        /* both splits are in the code: the target's B,A store on output 4, and
         * the companion unit sampled beside unit 0 */
        let rows = &both.viv.out[..both.viv.num_out as usize];
        let slots: Vec<_> = rows.iter().map(|o| o.slot).collect();
        assert!(slots.contains(&(4 + 4)), "the B,A plane's row: slots {slots:?}");
        let w_rows = &w.viv.out[..w.viv.num_out as usize];
        assert!(!w_rows.iter().any(|o| o.slot == 4 + 4), "the plane key alone stores no B,A plane");
        assert_ne!(both.usc_words(), r.usc_words(), "the look-up is split too");
        assert_eq!(compile_rt_planes(), RtPlanes::NONE, "target key put back");
        assert_eq!(wide128::compile_planes(), wide128::Planes::NONE, "plane key put back");
    }
}
