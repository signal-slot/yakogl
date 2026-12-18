// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex-input variants (`ShcBackend::vertex_variant`, issue #29188): a
//! child of `gl::draw`, in a `gpu-powervr` build only.
//!
//! A back end whose vertex fetch moves dwords as they lie
//! (`GLES_ATTRIBF_RAW`, the PowerVR) reads a byte, short, half, fixed,
//! 32-bit integer or packed array in place when the vertex shader decodes
//! it: the program's vertex shader compiled for the draw's vertex-input key.
//! The key is worked out at every draw from the bound arrays
//! ([`draw_vtx_key`]) and the variant kept per key, like the sampler-state
//! variants. A draw with no such array (every float draw) costs one look at
//! its arrays.
//!
//! A program's variants live in a heap block taken at its first draw that
//! needs one, not in the draw path's static (`DrawState`): a `ShcShader` by
//! value per slot, times every program of every context, was 2.8 MB of RAM
//! that most programs never use. A program that never draws a keyed array
//! holds a null pointer; the block goes with the program
//! (`invalidate_program_in`: glDeleteProgram, a relink, and the share
//! group's last holder letting go). The other GPUs build none of this.

use super::*;

/// Vertex-input variants a program keeps: one covers a program drawn from
/// one array layout (a map's line layer), two one drawn from two in turn. A
/// third layout takes the least recently used slot and is compiled again.
const SLOTS: usize = 2;

/// One vertex-input variant: the program's vertex shader compiled for the
/// draw's vertex-input key and the vertex half of its sampler-state key, its
/// USC uploaded once. Its draws hand the keyed arrays to the back end as
/// raw words in place, and the shader decodes them; the interface
/// (varyings, uniforms, samplers) is the program's, so the fragment shader
/// the draw takes is the one it takes without the key.
struct Variant {
    used: bool,
    /// The vertex stage's `shaderc::LodKey` (`vertex_lod_key`).
    lod: shaderc::LodKey,
    /// The array formats, by location ([`draw_vtx_key`]); never
    /// `VtxKey::NONE` in a used slot.
    vtx: shaderc::VtxKey,
    /// Asked for and not available (the compile or the upload failed): its
    /// draws convert the arrays in the GL core, as every draw did before.
    missing: bool,
    /// [`Block::clock`] at its last use.
    stamp: u32,
    /// [`super::variant_tick`] at its last use: its age among every
    /// program's variants, for [`super::room`].
    used_at: u32,
    vs: ShcShader,
    usc: OsalGpuMem,
}

/// A program's variants, one `util::calloc` block (all-zero is empty).
struct Block {
    var: [Variant; SLOTS],
    /// Draws that asked for a variant: the variants' age.
    clock: u32,
}

/// The vertex-input variants of one program: null until its first draw
/// that needs one. All-zero (null) is valid, as `ProgGpu` requires.
pub(super) struct Variants(*mut Block);

/// Blocks taken and not yet given back, for the host tests: a program that
/// never draws a keyed array takes none, and a deleted program leaves none.
static LIVE_BLOCKS: AtomicU32 = AtomicU32::new(0);

/// The vertex-input variant blocks programs hold now.
#[cfg(feature = "host-test")]
pub fn live_variant_blocks() -> u32 {
    LIVE_BLOCKS.load(Ordering::Relaxed)
}

impl Variants {
    fn block(&mut self) -> Option<&mut Block> {
        // SAFETY: null, or the block `take` allocated, owned by this
        // program's `ProgGpu` alone (single-threaded by contract).
        unsafe { self.0.as_mut() }
    }

    /// The block, allocated now if the program has none; `None` when the
    /// heap is out (the draw then converts its arrays).
    fn take(&mut self) -> Option<&mut Block> {
        if self.0.is_null() {
            // SAFETY: calloc has no preconditions; all-zero is an empty Block.
            let b = unsafe { util::calloc(1, core::mem::size_of::<Block>()) } as *mut Block;
            if b.is_null() {
                return None;
            }
            LIVE_BLOCKS.fetch_add(1, Ordering::Relaxed);
            self.0 = b;
        }
        self.block()
    }

    /// Count the variants' code in the program's owner tally.
    pub(super) fn tally(&self, t: &mut crate::osal::OwnerTally) {
        // SAFETY: as in `block`; read only.
        if let Some(b) = unsafe { self.0.as_ref() } {
            for v in &b.var {
                t.add(&v.usc);
            }
        }
    }

    /// The least recently used variant that holds a compiled shader, as
    /// (its [`super::variant_tick`] stamp, its slot); `None` when none does.
    #[cfg(feature = "shaderc-online")]
    pub(super) fn oldest(&self, now: u32) -> Option<(u32, usize)> {
        // SAFETY: as in `block`; read only.
        let b = unsafe { self.0.as_ref() }?;
        b.var
            .iter()
            .enumerate()
            .filter(|(_, v)| v.used && !v.missing)
            .max_by_key(|(_, v)| now.wrapping_sub(v.used_at))
            .map(|(i, v)| (v.used_at, i))
    }

    /// Give variant `slot` back ([`super::room`]): a later draw with its key
    /// compiles it again.
    #[cfg(feature = "shaderc-online")]
    pub(super) fn evict(&mut self, slot: usize) {
        if let Some(v) = self.block().and_then(|b| b.var.get_mut(slot)) {
            free_variant(v);
        }
    }

    /// Give everything back: each variant's upload and shader, then the
    /// block. The program has no variant afterwards.
    pub(super) fn free(&mut self) {
        let Some(b) = self.block() else {
            return;
        };
        for v in b.var.iter_mut() {
            free_variant(v);
        }
        // SAFETY: the block `take` allocated with util::calloc, freed once
        // (the pointer is cleared below).
        unsafe { util::free(self.0 as *mut c_void) };
        self.0 = core::ptr::null_mut();
        LIVE_BLOCKS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The array's source format as a vertex-input key names it
/// (`shaderc::VtxFormat`); `None` for a type no array has.
fn vtx_format_of(ga: &GlVertexAttrib) -> Option<shaderc::VtxFormat> {
    use shaderc::{VtxFormat, VTX_BYTE, VTX_FIXED, VTX_FLOAT, VTX_HALF, VTX_INT, VTX_SHORT, VTX_UBYTE, VTX_UINT};
    use shaderc::{VTX_INT_2_10_10_10, VTX_UINT_2_10_10_10, VTX_USHORT};
    let kind = match ga.type_ {
        GL_BYTE => VTX_BYTE,
        GL_UNSIGNED_BYTE => VTX_UBYTE,
        GL_SHORT => VTX_SHORT,
        GL_UNSIGNED_SHORT => VTX_USHORT,
        GL_INT => VTX_INT,
        GL_UNSIGNED_INT => VTX_UINT,
        GL_FIXED => VTX_FIXED,
        GL_HALF_FLOAT => VTX_HALF,
        GL_FLOAT => VTX_FLOAT,
        GL_INT_2_10_10_10_REV => VTX_INT_2_10_10_10,
        GL_UNSIGNED_INT_2_10_10_10_REV => VTX_UINT_2_10_10_10,
        _ => return None,
    };
    /* glVertexAttribIPointer has no normalized flag */
    let normalized = ga.normalized != 0 && !ga.integer;
    Some(VtxFormat::new(kind, ga.size.clamp(1, 4) as u8, normalized, ga.integer))
}

/// The source format the vertex shader decodes array `ga` (feeding an input
/// of `input` components) from, when the draw hands it to the back end as
/// raw words in place (`GLES_ATTRIBF_RAW`): a buffer array the fetch does
/// not read as it lies ([`super::attrib_format_is_native`], or narrower than the
/// input), on a back end that claims raw words and a shader back end that
/// compiles the decoding variant. `None`: the array is fetched in place as
/// it lies, or converted by [`super::convert_attrib`] (a client array, any array on
/// another back end).
///
/// The fetch moves whole dwords, so the last element of the array may be
/// read up to three bytes past its end ([`shaderc::VtxFormat::dwords`]):
/// those bytes must lie in the buffer's allocation, which is rounded up
/// (osal), or the array is converted. The draw's range check holds the
/// element itself to the data store.
fn raw_attrib_format(c: &GlContext, ga: &GlVertexAttrib, input: u8) -> Option<shaderc::VtxFormat> {
    if !ga.enabled || ga.buffer == 0 {
        return None;
    }
    if attrib_in_place_layout(ga)
        && attrib_format_is_native(map_attrib_format(ga.type_, ga.integer))
        && ga.size as u8 >= input
    {
        return None; /* fetched as it lies */
    }
    let f = vtx_format_of(ga)?;
    let vb = buffer_table::live(c.group, ga.buffer).filter(|b| !b.mem.impl_.is_null())?;
    let over = u64::from(f.dwords() * 4 - f.element_bytes());
    (vb.size as u64 + over <= vb.mem.size as u64).then_some(f)
}

/// The draw's vertex-input key: the source format of each input whose array
/// is handed over as raw words ([`raw_attrib_format`]), by the input's
/// location, the inputs [`super::build_common`] fetches. `VtxKey::NONE` on a back
/// end without `GLES_ATTRIBF_RAW` or a shader back end without
/// `vertex_variant`.
fn draw_vtx_key(c: &GlContext, p: &GlProgram) -> shaderc::VtxKey {
    VTX_KEYS.fetch_add(1, Ordering::Relaxed);
    let mut key = shaderc::VtxKey::NONE;
    if backend::native_attrib_formats() & gles_attribf_bit(GLES_ATTRIBF_RAW) == 0
        || shaderc::backend().and_then(|b| b.vertex_variant).is_none()
    {
        return key;
    }
    let (inputs, num_inputs) = vertex_inputs(&p.rvs);
    for sa in &inputs[..num_inputs] {
        if sa.location >= 16 {
            continue;
        }
        let app = p.attrib_app_index[sa.location as usize] as usize;
        if app >= MAX_VERTEX_ATTRIBS {
            continue;
        }
        if let Some(f) = raw_attrib_format(c, &c.attribs[app], sa.components) {
            key.set(sa.location, f);
        }
    }
    key
}

/// How many times [`draw_vtx_key`] ran, for the host tests: once a draw
/// (tests/pvr_raw_attribs.rs).
static VTX_KEYS: AtomicU32 = AtomicU32::new(0);

/// [`VTX_KEYS`].
#[cfg(feature = "host-test")]
pub fn vertex_keys_computed() -> u32 {
    VTX_KEYS.load(Ordering::Relaxed)
}

/// Logged once: a vertex-input variant a draw asked for could not be had.
static VTX_VARIANT_LOGGED: AtomicBool = AtomicBool::new(false);

/// Empty variant slot `v`: its upload freed, its shader released.
fn free_variant(v: &mut Variant) {
    if !v.used {
        return;
    }
    if !v.usc.impl_.is_null() {
        osal::gpu_free(&mut v.usc);
    }
    shaderc::release_shader(&v.vs);
    // SAFETY: every field of Variant is valid when all-zero.
    unsafe { core::ptr::write_bytes(v as *mut Variant, 0, 1) };
}

/// The variant slot of block `b` for (`lod`, `vtx`), `vtx` not
/// `VtxKey::NONE`: found, or compiled into a free or the least recently used
/// slot. `None` when it cannot be had -- no such back end entry, a compile
/// or upload failure: the draw then converts the arrays in the GL core,
/// which is what every draw did before, never a refusal. A failure is
/// remembered in the slot, so it is not retried every draw, except a compile
/// refused for want of room (`VARIANT_NO_ROOM`), which frees the slot so a
/// later draw asks again.
fn variant_for(b: &mut Block, rvs: &ShcShader, lod: shaderc::LodKey, vtx: shaderc::VtxKey) -> Option<usize> {
    b.clock = b.clock.wrapping_add(1);
    let now = b.clock;
    if let Some(i) = b.var.iter().position(|v| v.used && v.lod == lod && v.vtx == vtx) {
        b.var[i].stamp = now;
        b.var[i].used_at = super::variant_tick();
        return (!b.var[i].missing).then_some(i);
    }
    let slot = b
        .var
        .iter()
        .position(|v| !v.used)
        .unwrap_or_else(|| (0..SLOTS).max_by_key(|&i| now.wrapping_sub(b.var[i].stamp)).unwrap_or(0));
    let v = &mut b.var[slot];
    free_variant(v);
    v.used = true;
    v.lod = lod;
    v.vtx = vtx;
    v.stamp = now;
    v.used_at = super::variant_tick();
    let mut log = [0 as core::ffi::c_char; 192];
    let fail = |v: &mut Variant, why: &str, log: &[core::ffi::c_char], rc: i32| -> Option<usize> {
        if !VTX_VARIANT_LOGGED.swap(true, Ordering::Relaxed) {
            let [lo, hi] = v.vtx.words();
            glog!(
                "yakogl: no vertex-input variant for key {:#x}:{:#x} ({}: {}); its draws convert the arrays",
                lo,
                hi,
                why,
                log_text(log)
            );
        }
        if rc == VARIANT_NO_ROOM {
            /* not a property of the key: the slot is free again */
            free_variant(v);
        } else {
            if !v.usc.impl_.is_null() {
                osal::gpu_free(&mut v.usc);
            }
            shaderc::release_shader(&v.vs);
            v.vs = ShcShader::ZERO;
            v.missing = true;
        }
        None
    };
    let Some(variant) = shaderc::backend().and_then(|b| b.vertex_variant) else {
        return fail(v, "the shader back end has none", &log, -util::ENOENT);
    };
    let [lo, hi] = vtx.words();
    let note = compile_note::start();
    // SAFETY: the program's vertex shader and the slot's output, both valid;
    // the log is as long as said.
    let rc = unsafe { variant(rvs, lod.bits(), lod.compare_func, lo, hi, &mut v.vs, log.as_mut_ptr(), log.len()) };
    note.done(compile_note::Kind::Variant, "vertex-input", SHC_STAGE_VERTEX, rc);
    if rc != 0 {
        return fail(v, "the vertex shader does not compile", &log, rc);
    }
    if v.vs.usc_dw != 0 && !v.vs.usc.is_null() {
        let sh = v.vs;
        if osal::gpu_alloc(backend::heap_base(GLES_HEAP_SHADER), sh.usc_dw as usize * 4, OSAL_MEM_DATA, &mut v.usc) != 0
            || put(&mut v.usc, 0, dword_bytes(sh.usc_words())) != 0
        {
            return fail(v, "out of shader memory", &[0], -util::ENOMEM);
        }
    }
    Some(slot)
}

/// The draw's vertex shader when it is a variant (`build_common`): its
/// vertex-input key, its shader and the GPU address of its code, for the
/// vertex half `lod` of the draw's sampler-state key. A uniform-value
/// variant (`draw_uvar.rs`, issue #29236) when the program keys a uniform
/// word and its variant can be had, compiled for the arrays' key too;
/// otherwise the vertex-input variant. `None`: neither, and the draw takes
/// the program's shader (converting its keyed arrays).
/// `known`: the vertex-input key already worked out for this draw
/// ([`ready`], and `draw_elements` after it), so it is not worked out
/// again; `None` works it out.
pub(super) fn for_draw(
    c: &GlContext,
    pg: &mut ProgGpu,
    p: &GlProgram,
    program: GLuint,
    lod: shaderc::LodKey,
    known: Option<shaderc::VtxKey>,
) -> Option<(shaderc::VtxKey, *const ShcShader, u64)> {
    let key = known.unwrap_or_else(|| draw_vtx_key(c, p));
    #[cfg(feature = "shaderc-online")]
    if let Some((vs, usc)) = super::uvar::for_draw(c, pg, p, program, lod, key) {
        return Some((key, vs, usc));
    }
    #[cfg(not(feature = "shaderc-online"))]
    let _ = program;
    if key.is_none() {
        return None;
    }
    let b = pg.vtx.take()?;
    let i = variant_for(b, &p.rvs, lod, key)?;
    let v = &b.var[i];
    Some((key, &v.vs, v.usc.gpu))
}

/// The draw's vertex-input key, asked for ahead of the draw
/// (`draw_elements`, which uses the element buffer in place only when every
/// array is read in place): `VtxKey::NONE` when no array is keyed or no
/// variant that decodes them can be had. `build_common` then finds the same
/// slot ([`for_draw`]).
pub(super) fn ready(c: &GlContext, pg: &mut ProgGpu, p: &GlProgram, program: GLuint) -> shaderc::VtxKey {
    let key = draw_vtx_key(c, p);
    if key.is_none() {
        return key;
    }
    let lod = vertex_lod_key(c, pg, p);
    match for_draw(c, pg, p, program, lod, Some(key)) {
        Some(_) => key,
        None => shaderc::VtxKey::NONE,
    }
}
