// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The D24S8 surfaces the pixel engine tests and writes depth and stencil
//! in, one per (depth object, stencil object) pair, with the depth and the
//! stencil of each GL object followed plane by plane.
//!
//! GL gives every framebuffer its own depth and stencil buffers: two
//! framebuffers sharing a colour buffer keep separate depth (dEQP
//! fbo.render.shared_colorbuffer*), two sharing a depth renderbuffer share
//! it (shared_depthbuffer*), and a renderbuffer's contents persist across
//! framebuffer switches (ES 2.0 4.4.3). This part has no separate stencil
//! surface: the pixel engine reads and writes one D24S8 word a pixel, the
//! depth in bits 31..8 and the stencil in bits 7..0 (Mesa's resolve-engine
//! clear word for this part, `tools/vivante/README.md` "mode 8": 0xffffff00
//! is depth 1.0, stencil 0).
//!
//! So a surface is keyed by the pair the draw attaches ([`key_of`]: both
//! objects and their generations, and the multisample scale), and each of
//! its two planes says whether it holds its object's latest contents
//! ([`Plane`]). A depth object is attached with more than one stencil object
//! over time (or a stencil with more than one depth): its contents live in
//! exactly one surface at a time, and when a draw needs them in another
//! surface they are copied there, plane by plane, with a word mask on the
//! CPU (`copy_plane`): the GPU is idle for it and the surfaces have no
//! tile status (`emit_pe_state`: TS mode 0), so memory holds every pixel.
//! A plane that holds a whole clear's value only is written back by a clear
//! of that plane ([`Selected::restore`]), which the backend records before
//! the draw.
//!
//! A surface that holds a live plane is never given to another pair: with
//! every surface holding one, the draw is refused (src/core/ds_retention.rs).

use super::backend::{g, heap_data};
use super::depth_format::{self, PeDepthFormat};
use super::layout::{self, Layout};
use super::owned::SUPER_BASE_ALIGN;
use crate::backend::GlesDraw;
use crate::ds_retention::{self, Parked, Plane, DEPTH, STENCIL};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// Surfaces kept at once: the default framebuffer's and the FBOs'
/// ([`ds_retention::DS_SLOTS`], shared by every backend).
pub const ENTRIES: usize = ds_retention::DS_SLOTS;

/// Parked planes: two a surface.
const PARKED: usize = 2 * ENTRIES;

/// The D24S8 word's depth bits and stencil bits (see the module comment).
const PLANE_MASK: [u32; 2] = [0xffff_ff00, 0x0000_00ff];

/// Which depth/stencil storage a draw uses: a new value of any field is a
/// different surface (or the same one re-specified, whose contents are gone).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DsKey {
    pub depth_id: u32,
    pub depth_gen: u32,
    pub stencil_id: u32,
    pub stencil_gen: u32,
    /// 1, or 2 for a 4x draw through the scratch surface (its depth is
    /// twice the size on each axis).
    pub scale: u32,
}

/// One plane of one GL object: whose, which, at what scale. The unit the
/// contents follow from surface to surface.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct PlaneKey {
    id: u32,
    gen: u32,
    scale: u32,
    plane: u8,
}

/// `k` is the plane `pk` at any scale: the contents follow the object from a
/// 1x surface to a 4x one and back ([`copy_plane`]).
fn same_plane(k: Option<PlaneKey>, pk: PlaneKey) -> bool {
    k.is_some_and(|k| PlaneKey { scale: pk.scale, ..k } == pk)
}

impl DsKey {
    /// Plane `p`'s identity; `None` when that attachment point is empty.
    fn plane(&self, p: usize) -> Option<PlaneKey> {
        let (id, gen) = if p == DEPTH { (self.depth_id, self.depth_gen) } else { (self.stencil_id, self.stencil_gen) };
        (id != 0).then_some(PlaneKey { id, gen, scale: self.scale, plane: p as u8 })
    }
}

struct Surface {
    key: DsKey,
    mem: OsalGpuMem,
    /// Bytes a row, and rows: 64-pixel aligned both ways (a supertile).
    stride: u32,
    rows: u32,
    /// The kick that last used it: not freed until that one completed.
    used_by: u32,
    /// The kick that last wrote it (either plane; 0: none since it was
    /// allocated): what a CPU read of its words waits for
    /// ([`resolve_depth`]), and nothing after it.
    written_by: u32,
    stamp: u32,
    /// What each plane holds for its object: Live or a clear value when
    /// this surface has the object's latest contents, Undefined otherwise.
    planes: [Plane; 2],
    /// How the pixel engine lays the surface out: [`Layout::Linear`] (row
    /// after row, what every surface here has been) or [`Layout::SuperTiled`],
    /// which only a draw into a tiled colour shadow gives it
    /// ([`shadow_depth_tiled_ok`], `tiled_rt.rs`) or a depth-only pass
    /// ([`depth_only_tiled_ok`]). A live plane keeps its surface's
    /// layout ([`select_in`]); [`copy_plane`], [`seed_depth`] and
    /// [`resolve_depth`] read and write a `SuperTiled` one through
    /// `layout::depth_offset` and `depth_format` (W12a groundwork,
    /// docs/notes/gc-tiled-wire.md), the linear one as before; a
    /// whole-clear value is layout-free.
    layout: Layout,
}

impl Surface {
    /// Holds contents that exist nowhere else: never given to another pair.
    fn holds_contents(&self) -> bool {
        self.planes.iter().any(|p| p.is_live())
    }

    fn cleared_planes(&self) -> usize {
        self.planes.iter().filter(|p| p.cleared_value().is_some()).count()
    }
}

struct Cache {
    entries: [Option<Surface>; ENTRIES],
    clock: u32,
    /// Planes whose surface went to another pair while they held a clear
    /// value only (src/core/ds_retention.rs).
    parked: Parked<PlaneKey, Plane, PARKED>,
    /// For the line a run ends with ([`report`]); they survive
    /// [`release_all`], so a process-wide line counts the whole run.
    counts: Counts,
}

/// What [`report`] prints: the most surfaces and bytes held at once, the
/// surfaces given up for another pair's, and the draws refused.
#[derive(Clone, Copy)]
struct Counts {
    peak: u32,
    bytes_peak: usize,
    given_up: u32,
    /// Every surface held a live plane ([`Victim::AllLive`]).
    full: u32,
    /// No surface could be had for another reason: its memory was not
    /// there, or every one that could go was in use by a pending kick.
    no_surface: u32,
}

static CACHE: Global<Cache> = Global::new(Cache {
    entries: [const { None }; ENTRIES],
    clock: 0,
    parked: Parked::new(PlaneKey { id: 0, gen: 0, scale: 0, plane: 0 }, Plane::UNDEFINED),
    counts: Counts { peak: 0, bytes_peak: 0, given_up: 0, full: 0, no_surface: 0 },
});

/// After an allocation: the surfaces held now, against the peaks.
fn note_peak(c: &mut Cache) {
    let (n, bytes) = c.entries.iter().flatten().fold((0u32, 0usize), |(n, b), e| (n + 1, b.saturating_add(e.mem.size)));
    c.counts.peak = c.counts.peak.max(n);
    c.counts.bytes_peak = c.counts.bytes_peak.max(bytes);
}

/// The depth/stencil line a run ends with, the GC7000's counterpart of the
/// PowerVR's (`pvr_backend_ds_report`): the most surfaces held at once of
/// [`ENTRIES`], the most bytes, the surfaces given up for another pair's,
/// and the draws refused (all live: every surface held a plane GL keeps; no
/// surface: memory, or every candidate in use by a pending kick). A run
/// that never allocated a surface says so instead of a peak of 0.
pub fn report(out: &mut impl core::fmt::Write) -> core::fmt::Result {
    let k = cache().counts;
    if k.peak == 0 {
        out.write_str("ds surfaces: none allocated")?;
    } else {
        write!(out, "ds surfaces peak {}/{}, ds bytes peak {}", k.peak, ENTRIES, k.bytes_peak)?;
    }
    write!(
        out,
        ", ds given up {}, ds refused {} (all live {}, no surface {})",
        k.given_up,
        k.full.wrapping_add(k.no_surface),
        k.full,
        k.no_surface
    )
}

/// [`report`]'s line into `buf` (`cap` bytes, NUL-terminated, truncated to
/// fit), for the OSAL's record at close.
///
/// # Safety
/// `buf` is null or writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn gc_backend_ds_report(buf: *mut core::ffi::c_char, cap: usize) {
    // SAFETY: the caller's contract.
    let mut w = unsafe { crate::util::CStrWriter::new(buf, cap) };
    /* CStrWriter never fails: it truncates */
    let _ = report(&mut w);
}

/// The counts back to zero (tests that read the line from a clean start).
#[cfg(test)]
pub fn reset_counts() {
    cache().counts = Counts { peak: 0, bytes_peak: 0, given_up: 0, full: 0, no_surface: 0 };
}

fn cache() -> &'static mut Cache {
    // SAFETY: single-threaded by contract; each entry point takes it once.
    unsafe { CACHE.get() }
}

#[cfg(test)]
static KEY_OVERRIDE: Global<Option<DsKey>> = Global::new(None);

/// The key the tests draw with, in place of the GL core's.
#[cfg(test)]
pub fn set_key_override(k: Option<DsKey>) {
    // SAFETY: tests are serialised by the TestGl guard.
    unsafe { *KEY_OVERRIDE.get() = k };
}

/// The draw's depth/stencil pair (`GlesDraw::depth_id` and friends): id 0 is
/// "no attachment", 0x8000_0000 | page the window surface's (on both
/// points), otherwise the object's serial. A draw with neither attachment
/// has no surface (the pixel engine is given `DEPTH_MODE_NONE`,
/// backend.rs `no_depth`): key 0 is never selected.
///
/// Both objects are in the key. Keying by the depth object alone (the rule
/// until 2026-09-29) carried a separate stencil renderbuffer's bits over to
/// the object that replaced it, and split a stencil shared by two depth
/// objects between their surfaces; keying by both without moving the
/// planes (bf6a0136) lost a shared depth (dEQP shared_depthbuffer.*_
/// depth_component16_stencil_index8). The planes now follow their objects
/// ([`select`]).
pub fn key_of(gl: &GlesDraw, scale: u32) -> DsKey {
    #[cfg(test)]
    {
        // SAFETY: as above.
        if let Some(k) = unsafe { *KEY_OVERRIDE.get() } {
            return DsKey { scale, ..k };
        }
    }
    DsKey {
        depth_id: gl.depth_id,
        depth_gen: gl.depth_gen,
        stencil_id: gl.stencil_id,
        stencil_gen: gl.stencil_gen,
        scale,
    }
}

const fn align64(v: u32) -> u32 {
    (v + 63) & !63
}

/// Is `key`'s surface free to be `layout`: it has none in another layout, or
/// that one holds no contents ([`select_in`] would change it)?
pub fn layout_free(key: DsKey, layout: Layout) -> bool {
    cache().entries.iter().flatten().all(|e| e.key != key || e.layout == layout || !e.holds_contents())
}

/// The layout of `key`'s surface, `Linear` while it has none.
pub fn layout_of(key: DsKey) -> Layout {
    cache().entries.iter().flatten().find(|e| e.key == key).map_or(Layout::Linear, |e| e.layout)
}

/// Is the depth/stencil of this draw read by nothing but the pixel engine?
/// No plane is a texture's (bit 30 of the object id, `ds_object_id`), none is
/// the window's (bit 31), scale 1, and the CPU has no texels for it
/// (`depth_texels`). Only such a surface may leave `Linear`: a depth
/// renderbuffer, which no CPU path reads (`gc-tiled-wire.md` W3).
pub fn pe_private(gl: &GlesDraw, scale: u32) -> bool {
    const TEXTURE: u32 = 1 << 30;
    const WINDOW: u32 = 1 << 31;
    scale == 1
        && gl.depth_id != 0
        && gl.depth_texels.is_null()
        && [gl.depth_id, gl.stencil_id].iter().all(|id| id & (TEXTURE | WINDOW) == 0)
}

/// May the depth buffer of this draw, a depth-only pass, be laid out
/// `SuperTiled` (W12a's no-colour arm, docs/notes/gc-tiled-wire.md; glmark2
/// shadow's depth pass)? No colour surface (`target_gpu` 0: the pixel engine
/// is given the dummy surface with no components, `ensure_no_colour_surface`
/// in backend.rs), scale 1, a depth plane, neither plane the window's (bit
/// 31), and no stencil plane but the depth object's own.
///
/// Unlike [`pe_private`] (which stays as it is), a depth texture (bit 30) and depth texels the CPU
/// wrote are allowed: every CPU path reads and writes a `SuperTiled` surface
/// through `layout::depth_offset` ([`seed_depth`], [`resolve_depth`],
/// [`copy_plane`]), and the texture unit samples it super-tiled
/// (depth_sample.rs, [`depth_view_layout`]). The backend asks this only with
/// `gc_tiled_rt` on (`backend::depth_only_tiled`).
pub fn depth_only_tiled_ok(gl: &GlesDraw, scale: u32) -> bool {
    gl.target_gpu == 0 && depth_texture_tiled_ok(gl, scale)
}

/// May the depth buffer of a draw into a tiled colour shadow be laid out
/// `SuperTiled` (W12a, docs/notes/gc-tiled-wire.md: "its draws are shadow
/// draws")? A [`pe_private`] one, or one a CPU path may read or the texture
/// unit sample ([`depth_texture_tiled_ok`]: a depth texture, or depth texels
/// the CPU wrote). The backend asks this only with `gc_tiled_rt` on
/// (`backend::tiled_rt_spec`).
pub fn shadow_depth_tiled_ok(gl: &GlesDraw, scale: u32) -> bool {
    pe_private(gl, scale) || depth_texture_tiled_ok(gl, scale)
}

/// May the depth/stencil surface beside an owned TILED colour level be laid
/// out `SuperTiled`? What [`shadow_depth_tiled_ok`] allows, and a stencil-only
/// plane (no depth attachment, an ES 2.0 GL_STENCIL_INDEX8 renderbuffer) that
/// only the pixel engine reads: scale 1, neither the window's (bit 31) nor a
/// texture's (bit 30). Mesa's etnaviv has no S8 surface: such a plane is a
/// Z24S8 resource, tiled like every depth/stencil resource beside a TILED
/// colour target (etnaviv_resource.c, `etna_resource_create`); the surface
/// here is D24S8 with its depth never tested or written. Asked only for an
/// owned target (`backend::draw_one`).
pub fn owned_ds_tiled_ok(gl: &GlesDraw, scale: u32) -> bool {
    const TEXTURE: u32 = 1 << 30;
    const WINDOW: u32 = 1 << 31;
    shadow_depth_tiled_ok(gl, scale)
        || (scale == 1 && gl.depth_id == 0 && gl.stencil_id != 0 && gl.stencil_id & (TEXTURE | WINDOW) == 0)
}

/// The rule W12a's two arms share ([`depth_only_tiled_ok`],
/// [`shadow_depth_tiled_ok`]): scale 1, a depth plane, neither plane the
/// window's (bit 31), and no stencil plane but the depth object's own. A
/// depth texture (bit 30) and depth texels the CPU wrote are allowed.
fn depth_texture_tiled_ok(gl: &GlesDraw, scale: u32) -> bool {
    const WINDOW: u32 = 1 << 31;
    scale == 1
        && gl.depth_id != 0
        && (gl.stencil_id == 0 || gl.stencil_id == gl.depth_id)
        && [gl.depth_id, gl.stencil_id].iter().all(|id| id & WINDOW == 0)
}

/// What [`select`] made current.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selected {
    /// The surface was (re)allocated: its memory holds nothing yet.
    pub fresh: bool,
    /// Planes that come back from a whole clear's value only (depth as `f32`
    /// bits, stencil as the value): the backend records a clear of just
    /// those planes before the draw.
    pub restore: [Option<u32>; 2],
}

/// The surface for `key`, at least `w` x `h` pixels, made current: the
/// backend's `depth` / `depth_stride` / `depth_h` mirror it (the depth-guard
/// canary reads the buffer through them), with each of the pair's planes
/// holding its object's latest contents: copied from the surface that had
/// them, or to be restored from a clear value.
///
/// A new pair takes an empty slot, or the least recently used surface that
/// holds no live plane and that no pending kick uses (its clear values
/// parked). `Err(-ENOMEM)` when every surface holds a live plane: the draw
/// is refused ([`ds_retention::refuse`]). `Err(-1)` when the memory is not
/// there, or every surface that could go is still in use by a pending kick.
/// `finish` submits the open frame and waits for every kick: called before
/// a plane is copied.
///
/// `seed`: depth texels the draw carries (`GlesDraw::depth_texels`): they
/// become the surface's depth plane (`seed_depth`), and no depth is
/// restored from a clear value.
#[allow(clippy::too_many_arguments)]
pub fn select(
    key: DsKey,
    w: u32,
    h: u32,
    guard: usize,
    kick: u32,
    seed: Option<ds_retention::DepthTexels>,
    pending: impl Fn(u32) -> bool,
    finish: impl FnMut() -> i32,
) -> Result<Selected, i32> {
    select_in(Layout::Linear, key, w, h, guard, kick, seed, pending, finish)
}

/// [`select`] for a draw that wants the surface in `layout`. A surface of
/// that key in another layout changes layout when no plane of it holds
/// contents (`Undefined`, or a whole clear's value, which is the same in
/// every layout); with a live plane `Err(-ENOTSUP)`, named once in the log:
/// the contents are not remapped. [`layout_free`] asks first.
#[allow(clippy::too_many_arguments)]
pub fn select_in(
    layout: Layout,
    key: DsKey,
    w: u32,
    h: u32,
    guard: usize,
    kick: u32,
    seed: Option<ds_retention::DepthTexels>,
    pending: impl Fn(u32) -> bool,
    mut finish: impl FnMut() -> i32,
) -> Result<Selected, i32> {
    let c = cache();
    c.clock = c.clock.wrapping_add(1);
    let clock = c.clock;
    let stride = align64(w) * 4;
    let rows = align64(h);

    let mut fresh = false;
    let slot = match c.entries.iter().position(|e| e.as_ref().is_some_and(|e| e.key == key)) {
        Some(i) => {
            let e = c.entries[i].as_mut().expect("found above");
            if e.layout != layout {
                if e.holds_contents() {
                    crate::glog_once!(
                        "vivante: the depth/stencil of object 0x{:x} is live in a {:?} surface and this draw wants \
                         it {:?}: the draw is refused (gc_tiled_rt)",
                        if key.depth_id != 0 { key.depth_id } else { key.stencil_id },
                        e.layout,
                        layout
                    );
                    return Err(-crate::util::ENOTSUP);
                }
                e.layout = layout;
            }
            if stride > e.stride || rows > e.rows {
                /* grown: the old contents cannot be kept at a new stride */
                let (s, r) = (stride.max(e.stride), rows.max(e.rows));
                osal::gpu_free(&mut e.mem);
                if alloc(&mut e.mem, s, r, guard) != 0 {
                    c.entries[i] = None;
                    c.counts.no_surface = c.counts.no_surface.wrapping_add(1);
                    return Err(-1);
                }
                (e.stride, e.rows, e.planes) = (s, r, [Plane::UNDEFINED; 2]);
                note_peak(c);
                fresh = true;
            }
            i
        }
        None => {
            let i = match victim(c, &pending) {
                Victim::Slot(i) => i,
                Victim::AllPending => {
                    crate::glog_once!("vivante: every depth/stencil surface is in use by a pending kick");
                    c.counts.no_surface = c.counts.no_surface.wrapping_add(1);
                    return Err(-1);
                }
                Victim::AllLive => {
                    let who = if key.depth_id != 0 { key.depth_id } else { key.stencil_id };
                    c.counts.full = c.counts.full.wrapping_add(1);
                    return Err(ds_retention::refuse("vivante", who, ENTRIES));
                }
            };
            if let Some(mut old) = c.entries[i].take() {
                park(&mut c.parked, &old);
                osal::gpu_free(&mut old.mem);
                c.counts.given_up = c.counts.given_up.wrapping_add(1);
            }
            let mut mem = OsalGpuMem::ZERO;
            if alloc(&mut mem, stride, rows, guard) != 0 {
                c.counts.no_surface = c.counts.no_surface.wrapping_add(1);
                return Err(-1);
            }
            c.entries[i] = Some(Surface {
                key,
                mem,
                stride,
                rows,
                used_by: 0,
                written_by: 0,
                stamp: 0,
                planes: [Plane::UNDEFINED; 2],
                layout,
            });
            note_peak(c);
            fresh = true;
            i
        }
    };
    let mut restore = [None; 2];
    for p in [DEPTH, STENCIL] {
        let Some(pk) = key.plane(p) else { continue };
        if p == DEPTH && seed.is_some() {
            /* the texels replace the depth wherever it is: nothing is
             * copied or restored (a copy from a surface of another stride
             * would even refuse the draw), and no other surface or parked
             * entry holds it any more */
            for (j, e) in c.entries.iter_mut().enumerate() {
                if let Some(e) = e.as_mut().filter(|e| j != slot && same_plane(e.key.plane(p), pk)) {
                    e.planes[p] = Plane::UNDEFINED;
                }
            }
            let _ = take_parked(&mut c.parked, pk);
            continue;
        }
        if c.entries[slot].as_ref().is_some_and(|e| e.planes[p] != Plane::UNDEFINED) {
            continue; /* this surface has the latest contents */
        }
        let holder = (0..ENTRIES).find(|&j| {
            j != slot
                && c.entries[j]
                    .as_ref()
                    .is_some_and(|e| same_plane(e.key.plane(p), pk) && e.planes[p] != Plane::UNDEFINED)
        });
        let now = match holder {
            Some(j) => {
                let from = c.entries[j].as_ref().map_or(Plane::UNDEFINED, |e| e.planes[p]);
                if from.is_live() {
                    copy_plane(c, j, slot, p, guard, &mut finish)?;
                } else {
                    restore[p] = from.cleared_value();
                }
                if let Some(e) = c.entries[j].as_mut() {
                    e.planes[p] = Plane::UNDEFINED;
                }
                from
            }
            /* parked at any scale: the clear is restored at this surface's */
            None => match take_parked(&mut c.parked, pk) {
                Some([parked, _]) => {
                    restore[p] = parked.cleared_value();
                    parked
                }
                None => Plane::UNDEFINED,
            },
        };
        if let Some(e) = c.entries[slot].as_mut() {
            e.planes[p] = now;
        }
    }
    if let Some(t) = seed {
        seed_depth(c, slot, t, guard, &pending, &mut finish)?;
        restore[DEPTH] = None;
    }
    ds_retention::admitted();
    let Some(e) = c.entries[slot].as_mut() else { return Err(-1) };
    e.used_by = kick;
    e.stamp = clock;
    let g = g();
    g.depth = e.mem;
    g.depth_stride = e.stride;
    g.depth_layout = e.layout;
    g.depth_w = w;
    g.depth_h = e.rows;
    g.depth_surface_off = guard as u32;
    Ok(Selected { fresh, restore })
}

/// What a recorded draw left in the planes of `key`'s surface: its whole
/// clears (before its geometry) and what its state let it write.
///
/// `kick` is the kick the draw WAS recorded in, read after it was recorded
/// (`gc_kick_id`), not the one [`select`] was given: a new target, a full
/// stream or arena, or `select`'s own `finish` (a plane copied or seeded)
/// submit the frame that was open, and the draw goes into the next kick. The
/// surface's `used_by` and, for a draw that writes or clears a plane (or
/// was recorded behind a clear restoring one, `restored`:
/// [`Selected::restore`]), its `written_by` move to that kick.
pub fn drawn(key: DsKey, kick: u32, restored: bool, writes: [bool; 2], clears: [Option<u32>; 2]) {
    let c = cache();
    let Some(e) = c.entries.iter_mut().flatten().find(|e| e.key == key) else { return };
    e.used_by = kick;
    if restored {
        e.written_by = kick;
    }
    for p in [DEPTH, STENCIL] {
        if key.plane(p).is_some() {
            e.planes[p] = e.planes[p].after(clears[p], writes[p]);
            if writes[p] || clears[p].is_some() {
                e.written_by = kick;
            }
        }
    }
}

/// The contents of GL object `id` are gone (`attachment_gone`): its planes
/// are Undefined everywhere and its parked clear values forgotten. A
/// surface of it left holding nothing, that no pending kick uses, is freed.
pub fn gone(id: u32, pending: impl Fn(u32) -> bool) {
    let c = cache();
    c.parked.forget(id);
    for slot in c.entries.iter_mut() {
        let Some(e) = slot.as_mut() else { continue };
        for p in [DEPTH, STENCIL] {
            if e.key.plane(p).is_some_and(|pk| pk.id == id) {
                e.planes[p] = Plane::UNDEFINED;
            }
        }
        let names = [e.key.depth_id, e.key.stencil_id].contains(&id);
        if names && e.planes == [Plane::UNDEFINED; 2] && (e.used_by == 0 || !pending(e.used_by)) {
            if let Some(mut old) = slot.take() {
                osal::gpu_free(&mut old.mem);
            }
        }
    }
}

/// Copy plane `p` of surface `from` into surface `to`, leaving `to`'s other
/// plane as it is: a masked word copy on the CPU, after `finish` has made
/// the GPU idle. Two surfaces of one row stride and one layout lay their
/// pixels out alike (rows and supertiles both 64-pixel aligned, `align64`),
/// so the shorter one's rows are copied word for word. Another stride is a
/// layout this code does not remap: the draw is refused with -ENOTSUP and a
/// line naming it.
///
/// One stride and two layouts (`Linear` and `SuperTiled`, W12a groundwork):
/// each pixel of the shorter one's rows is copied from its place in one to
/// its place in the other (`layout::depth_offset`), with the same mask. Reached
/// only with `gc_tiled_rt` on: no surface leaves `Linear` without it (the
/// one caller that asks for `SuperTiled` is src/vivante/backend.rs:3374,
/// behind `tiled_rt_spec`'s `tiled_rt_on()` at src/vivante/backend.rs:744).
/// With the knob on, a depth renderbuffer live in a super-tiled surface and
/// then attached with another stencil object to a draw drawn linear comes
/// here; until W12a that draw was refused.
fn copy_plane(
    c: &mut Cache,
    from: usize,
    to: usize,
    p: usize,
    guard: usize,
    finish: &mut impl FnMut() -> i32,
) -> Result<(), i32> {
    let (Some(s), Some(d)) = (c.entries[from].as_ref(), c.entries[to].as_ref()) else { return Err(-1) };
    let cpu_layout = |l: Layout| matches!(l, Layout::Linear | Layout::SuperTiled);
    if s.layout != d.layout && !(cpu_layout(s.layout) && cpu_layout(d.layout)) {
        crate::glog_once!(
            "vivante: the {} of object 0x{:x} is in a {:?} surface and the draw wants a {:?} one: not copied, the \
             draw is refused",
            if p == DEPTH { "depth" } else { "stencil" },
            if p == DEPTH { d.key.depth_id } else { d.key.stencil_id },
            s.layout,
            d.layout
        );
        return Err(-crate::util::ENOTSUP);
    }
    let (ss, ds) = (s.key.scale.max(1) as usize, d.key.scale.max(1) as usize);
    if ss != ds {
        return convert_plane(c, from, to, p, guard, finish);
    }
    if s.stride != d.stride {
        crate::glog_once!(
            "vivante: the {} of object 0x{:x} is in a surface of another row stride ({} against {} bytes): not \
             copied, the draw is refused",
            if p == DEPTH { "depth" } else { "stencil" },
            if p == DEPTH { d.key.depth_id } else { d.key.stencil_id },
            s.stride,
            d.stride
        );
        return Err(-crate::util::ENOTSUP);
    }
    let (src, dst) = (s.mem, d.mem);
    let bytes = s.stride as usize * s.rows.min(d.rows) as usize;
    let remap = (s.layout != d.layout).then_some((s.layout, d.layout, s.stride, s.rows.min(d.rows)));
    let rc = finish();
    if rc != 0 {
        return Err(rc);
    }
    // SAFETY: two live allocations of this cache (distinct surfaces), each
    // guard + stride * rows + guard bytes; the GPU is idle (finish above).
    let (Some(sb), Some(db)) = (unsafe { src.bytes_mut() }, unsafe { dst.bytes_mut() }) else {
        crate::glog_once!("vivante: a depth/stencil surface has no CPU mapping: the plane is not copied");
        return Err(-1);
    };
    // SAFETY: the whole CPU mappings, as above.
    unsafe {
        osal::cache_invd(src.cpu, src.size);
        osal::cache_invd(dst.cpu, dst.size);
    }
    let mask = PLANE_MASK[p];
    let (sb, db) = (&sb[guard..guard + bytes], &mut db[guard..guard + bytes]);
    if let Some((sl, dl, stride, rows)) = remap {
        for y in 0..rows {
            for x in 0..stride / 4 {
                let (sa, da) = (layout::depth_offset(sl, x, y, 4, stride), layout::depth_offset(dl, x, y, 4, stride));
                let (Some(sw), Some(dw)) = (sb.get(sa..sa + 4), db.get_mut(da..da + 4)) else { continue };
                let sv = u32::from_ne_bytes([sw[0], sw[1], sw[2], sw[3]]);
                let dv = u32::from_ne_bytes([dw[0], dw[1], dw[2], dw[3]]);
                dw.copy_from_slice(&((dv & !mask) | (sv & mask)).to_ne_bytes());
            }
        }
        // SAFETY: as above.
        unsafe { osal::cache_flush(dst.cpu, dst.size) };
        return Ok(());
    }
    for (sw, dw) in sb.as_chunks::<4>().0.iter().zip(db.as_chunks_mut::<4>().0.iter_mut()) {
        let (sv, dv) = (u32::from_ne_bytes(*sw), u32::from_ne_bytes(*dw));
        *dw = ((dv & !mask) | (sv & mask)).to_ne_bytes();
    }
    // SAFETY: as above.
    unsafe { osal::cache_flush(dst.cpu, dst.size) };
    Ok(())
}

/// [`copy_plane`] between surfaces of another scale (a 1x one and a 4x one,
/// the 4x one twice as wide and high, each `Linear` or `SuperTiled`): going
/// 2 to 1 pixel (x, y) takes the word (2x, 2y) of the source's grid, sample
/// 0 as [`resolve_plane`] reads it; going 1 to 2 gives all four words of the
/// 2x2 block the source's pixel, as colour's `SampleLoad::Broadcast` does;
/// every word at its place in its surface's layout ([`sample_offset`]). The
/// pixels both surfaces have are converted, the destination's other plane's
/// bits are kept, and the source is left as it is. Another layout, or a
/// scale that is neither 1 nor 2, is `-ENOTSUP`.
fn convert_plane(
    c: &mut Cache,
    from: usize,
    to: usize,
    p: usize,
    guard: usize,
    finish: &mut impl FnMut() -> i32,
) -> Result<(), i32> {
    let (Some(s), Some(d)) = (c.entries[from].as_ref(), c.entries[to].as_ref()) else { return Err(-1) };
    let (ss, ds) = (s.key.scale as usize, d.key.scale as usize);
    let cpu = |e: &Surface| cpu_writable(e.key.scale, e.layout);
    if !cpu(s) || !cpu(d) || !matches!((ss, ds), (1, 2) | (2, 1)) {
        crate::glog_once!(
            "vivante: the {} of object 0x{:x} moves between scale {} and {} surfaces ({:?} to {:?}): not \
             converted, the draw is refused",
            if p == DEPTH { "depth" } else { "stencil" },
            if p == DEPTH { d.key.depth_id } else { d.key.stencil_id },
            ss,
            ds,
            s.layout,
            d.layout
        );
        return Err(-crate::util::ENOTSUP);
    }
    let (sstr, dstr) = (s.stride as usize, d.stride as usize);
    let cols = (sstr / 4 / ss).min(dstr / 4 / ds);
    let rows = (s.rows as usize / ss).min(d.rows as usize / ds);
    let (src, dst) = (s.mem, d.mem);
    let (sbytes, dbytes) = (sstr * s.rows as usize, dstr * d.rows as usize);
    let (sl, dl) = (s.layout, d.layout);
    let rc = finish();
    if rc != 0 {
        return Err(rc);
    }
    // SAFETY: two live allocations of this cache (distinct surfaces); the
    // GPU is idle (finish above).
    let (Some(sb), Some(db)) = (unsafe { src.bytes_mut() }, unsafe { dst.bytes_mut() }) else {
        crate::glog_once!("vivante: a depth/stencil surface has no CPU mapping: the plane is not copied");
        return Err(-1);
    };
    // SAFETY: the whole CPU mappings.
    unsafe {
        osal::cache_invd(src.cpu, src.size);
        osal::cache_invd(dst.cpu, dst.size);
    }
    let mask = PLANE_MASK[p];
    let (Some(sb), Some(db)) = (sb.get(guard..guard + sbytes), db.get_mut(guard..guard + dbytes)) else {
        return Err(-crate::util::EINVAL);
    };
    let rd = |b: &[u8], at: usize| b.get(at..at + 4).map(|w| u32::from_ne_bytes([w[0], w[1], w[2], w[3]]));
    for y in 0..rows as u32 {
        for x in 0..cols as u32 {
            let Some(sv) = rd(sb, sample_offset(sl, sstr as u32, ss as u32, x, y, 0, 0)) else { continue };
            let sv = sv & mask;
            for (dy, dx) in (0..ds as u32).flat_map(|dy| (0..ds as u32).map(move |dx| (dy, dx))) {
                let at = sample_offset(dl, dstr as u32, ds as u32, x, y, dx, dy);
                let Some(dv) = rd(db, at) else { continue };
                db[at..at + 4].copy_from_slice(&((dv & !mask) | sv).to_ne_bytes());
            }
        }
    }
    // SAFETY: as above.
    unsafe { osal::cache_flush(dst.cpu, dst.size) };
    Ok(())
}

/// The planes parked for `pk` at any scale, removed from the table: a clear
/// value parked from a 1x surface is the same value in a 4x one (and the
/// other way), restored by a clear of the surface it is selected into.
fn take_parked(parked: &mut Parked<PlaneKey, Plane, PARKED>, pk: PlaneKey) -> Option<[Plane; 2]> {
    let k = parked.iter().find(|q| same_plane(Some(q.key), pk))?.key;
    parked.take(k)
}

/// Can the CPU read and write a plane of a surface at `scale` in `layout`?
/// `Linear` or `SuperTiled` at scale 1 and at scale 2 (a 4x FBO, whose
/// surface the back end makes `SuperTiled`: [`sample_offset`]).
fn cpu_writable(scale: u32, layout: Layout) -> bool {
    matches!((scale, layout), (1 | 2, Layout::Linear | Layout::SuperTiled))
}

/// Where sample (`dx`, `dy`) of pixel (`x`, `y`) is in a surface of `stride`
/// bytes a row in `l` at `scale`: the word at (`x * scale + dx`,
/// `y * scale + dy`) of the surface's own grid, at its
/// `layout::depth_offset`. A 4x surface (scale 2) is twice as wide and high
/// and a pixel's four samples are a 2x2 block of that grid, whatever the
/// layout.
///
/// Measured on the Armadillo-X2 (GC7000UL, 2026-12-30, dEQP-GLES3
/// fbo.invalidate.whole.unbind_blit_msaa_* with the surface's words printed,
/// a depth ramp along x + y): with `PE_DEPTH_CONFIG_SUPER_TILED` every word
/// of the 256 x 256 surface of a 128 x 128 4x target held the ramp at its
/// super-tiled place in that grid, the block's top-left word the pixel's
/// first sample; without the bit the same grid was 4x4 TILED, never
/// row-linear, beside the 4x draw's super-tiled colour surface. Scale 1 is
/// [`layout::depth_offset`] itself.
fn sample_offset(l: Layout, stride: u32, scale: u32, x: u32, y: u32, dx: u32, dy: u32) -> usize {
    layout::depth_offset(l, x * scale + dx, y * scale + dy, 4, stride)
}

/// Put `v` (plane bits only, `mask`) into pixel (`x`, `y`) of a surface of
/// `stride` bytes a row in `l` at `scale`: at scale 1 the word at its
/// `layout::depth_offset`; at scale 2 every word of its 2x2 block
/// ([`sample_offset`]), all four samples, the broadcast [`convert_plane`]
/// makes going 1 to 2. The
/// other plane's bits are kept; a word past `px` is left alone.
fn put_pixel(px: &mut [u8], l: Layout, stride: u32, scale: u32, x: u32, y: u32, mask: u32, v: u32) {
    let mut put = |at: usize| {
        let Some(word) = px.get_mut(at..at + 4) else { return };
        let old = u32::from_ne_bytes([word[0], word[1], word[2], word[3]]);
        word.copy_from_slice(&((old & !mask) | (v & mask)).to_ne_bytes());
    };
    if scale == 1 {
        put(layout::depth_offset(l, x, y, 4, stride));
        return;
    }
    for dy in 0..scale {
        for dx in 0..scale {
            put(sample_offset(l, stride, scale, x, y, dx, dy));
        }
    }
}

/// Make texels `t` the depth plane of surface `slot` (a draw's
/// `GlesDraw::depth_texels`: the CPU wrote the depth texture since the
/// plane matched it), the reverse of [`resolve_depth`]: each word's bits
/// 31..8 take the texel's 24-bit depth ([`ds_retention::depth_unorm24`]),
/// row-linear at the row stride, row 0 at GL's y 0, its stencil bits kept.
/// Pixels past the texels keep what they held. The plane is then contents
/// GL keeps. A pending kick that used the surface is waited for first
/// (`finish`; the GL core waited for every kick that used the plane, so
/// this is a guard). No tile status (TS mode 0): the pixel engine reads
/// memory, so the next draw tests against the texels.
///
/// A 4x surface (scale 2) takes texel (x, y) in all four words of pixel
/// (x, y)'s 2x2 block (`put_pixel`): every sample holds it.
/// `Err(-ENOTSUP)`, named once in the log, for a surface with no CPU view:
/// the draw is refused rather than tested against depth the texels no
/// longer hold.
///
/// A `SuperTiled` surface (W12a groundwork) takes each texel at its place
/// there (`layout::depth_offset`, the offsets `depth_format::write_super_tiled`
/// writes, with the same rounding: `depth_unorm24`). Texels come only with
/// `GlesDraw::depth_texels`, which a `pe_private` draw (above) never carries;
/// with `gc_tiled_rt` on, a draw into a depth texture, a depth-only pass
/// ([`depth_only_tiled_ok`]) or one under a tiled colour shadow
/// ([`shadow_depth_tiled_ok`]), can bring them to a `SuperTiled` surface.
fn seed_depth(
    c: &mut Cache,
    slot: usize,
    t: ds_retention::DepthTexels,
    guard: usize,
    pending: &impl Fn(u32) -> bool,
    finish: &mut impl FnMut() -> i32,
) -> Result<(), i32> {
    let Some(e) = c.entries[slot].as_ref() else { return Err(-1) };
    let busy = e.used_by != 0 && pending(e.used_by);
    let (scale, id) = (e.key.scale, e.key.depth_id);
    if !matches!(e.layout, Layout::Linear | Layout::SuperTiled) {
        crate::glog_once!(
            "vivante: draw refused: the depth the CPU wrote into object 0x{:x} cannot go into a {:?} surface",
            id,
            e.layout
        );
        return Err(-crate::util::ENOTSUP);
    }
    if busy {
        let rc = finish();
        if rc != 0 {
            return Err(rc);
        }
    }
    let Some(e) = c.entries[slot].as_mut() else { return Err(-1) };
    let bytes = e.stride as usize * e.rows as usize;
    // SAFETY: a live allocation of this cache, guard + stride * rows + guard
    // bytes, which no kick uses (waited for above).
    let all = if cpu_writable(scale, e.layout) { unsafe { e.mem.bytes_mut() } } else { None };
    let Some(px) = all.and_then(|a| a.get_mut(guard..guard + bytes)) else {
        crate::glog_once!(
            "vivante: draw refused: the depth the CPU wrote into object 0x{:x} cannot go into its surface \
             (scale {}, or no CPU view)",
            id,
            scale
        );
        return Err(-crate::util::ENOTSUP);
    };
    // SAFETY: the whole CPU mapping.
    unsafe { osal::cache_invd(e.mem.cpu, e.mem.size) };
    let stride = e.stride as usize;
    if scale == 2 {
        /* every sample of a pixel takes its texel */
        let (cols, rows) = ((t.w as usize).min(stride / 8), (t.h as usize).min(e.rows as usize / 2));
        for y in 0..rows as u32 {
            for x in 0..cols as u32 {
                put_pixel(px, e.layout, e.stride, 2, x, y, PLANE_MASK[DEPTH], t.unorm24(x, y) << 8);
            }
        }
        // SAFETY: as above.
        unsafe { osal::cache_flush(e.mem.cpu, e.mem.size) };
        e.planes[DEPTH] = Plane::LIVE;
        return Ok(());
    }
    let (cols, rows) = ((t.w as usize).min(stride / 4), (t.h as usize).min(e.rows as usize));
    if e.layout == Layout::SuperTiled {
        for y in 0..rows as u32 {
            for x in 0..cols as u32 {
                let at = layout::depth_offset(Layout::SuperTiled, x, y, 4, e.stride);
                let Some(word) = px.get_mut(at..at + 4) else { continue };
                let old = u32::from_ne_bytes([word[0], word[1], word[2], word[3]]);
                word.copy_from_slice(&((old & PLANE_MASK[STENCIL]) | t.unorm24(x, y) << 8).to_ne_bytes());
            }
        }
        // SAFETY: as above.
        unsafe { osal::cache_flush(e.mem.cpu, e.mem.size) };
        e.planes[DEPTH] = Plane::LIVE;
        return Ok(());
    }
    for y in 0..rows {
        for (x, word) in px[y * stride..y * stride + cols * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let old = u32::from_ne_bytes(*word);
            let depth = t.unorm24(x as u32, y as u32) << 8;
            *word = ((old & PLANE_MASK[STENCIL]) | depth).to_ne_bytes();
        }
    }
    // SAFETY: as above.
    unsafe { osal::cache_flush(e.mem.cpu, e.mem.size) };
    e.planes[DEPTH] = Plane::LIVE;
    Ok(())
}

/// Write the depth plane of GL object `id` (a depth texture) into `w` x `h`
/// floats at `dst`, `pitch` a row (`YakoglBackend::depth_resolve`):
/// [`resolve_plane`] with [`PlaneOut::Depth`].
///
/// Live: the surface's D24S8 words (depth in bits 31..8), ROW-LINEAR at the
/// surface's row stride, row 0 at GL's y 0. Measured on the i.MX8MP
/// (2026-09-30, gl_test 169 on the gcgpu Linux path with the words dumped):
/// every word of a 64x64 surface held (x + y + 1) / 128 at x + y * 64, the
/// ramp the case draws. The first reading here was etnaviv's 4x4 TILED one
/// (PE_DEPTH_CONFIG carries no SUPER_TILED here), and it put check 10 of
/// case 169 at another pixel's depth. No tile status (TS mode 0), so memory
/// holds every pixel. A plane that holds a whole clear only (here or
/// parked) is that value everywhere. 1 when nothing holds it. A 4x plane
/// (scale 2) gives each pixel's sample 0 ([`resolve_plane`]).
///
/// Before the words are read, `wait_kick` waits for the kick that last
/// wrote the surface (`written_by`, [`drawn`]) and for nothing after it
/// (`kick::wait_kick`): a kick that only tests against the depth, or renders
/// elsewhere, keeps running. This used to answer -EBUSY while any pending
/// kick used the surface, and the GL core finished every kick slot first
/// (docs/notes/gc-depth-resolve.md). A failed wait is its return code.
///
/// A `SuperTiled` surface (W12a groundwork) is read through
/// `depth_format::read_super_tiled`: the same floats, bit for bit, as the
/// linear read of the same words (tests/gc_depth_resolve.rs). A surface
/// leaves `Linear` only behind `tiled_rt_on()`: one under a tiled colour
/// shadow ([`shadow_depth_tiled_ok`]), or a depth-only pass's
/// ([`depth_only_tiled_ok`]);
/// with `gc_tiled_rt` off no surface reaches this path.
/// With it on, a depth texture's resolve (`ds_object_id(.., true)` at
/// src/gl/texture.rs:738, bit 30) does when a depth-only pass drew it
/// super-tiled ([`depth_only_tiled_ok`]); an ES 3.0 depth blit
/// from a renderbuffer (src/gl/blit.rs:1035, bit 30 clear) does, and until
/// W12a was answered 1 (nothing read). Any other layout answers 1.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
pub unsafe fn resolve_depth(
    id: u32,
    dst: *mut f32,
    w: u32,
    h: u32,
    pitch: u32,
    guard: usize,
    wait_kick: impl Fn(u32) -> i32,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { resolve_plane(id, PlaneOut::Depth(dst), w, h, pitch, guard, wait_kick) }
}

/// Where [`resolve_plane`] writes, and which plane it reads: depth as `f32`
/// in 0..=1, or stencil as bytes. `pitch` counts elements of that type.
#[derive(Clone, Copy, Debug)]
pub enum PlaneOut {
    Depth(*mut f32),
    Stencil(*mut u8),
}

/// Read plane `out` of GL object `id` into `w` x `h` elements, `pitch` a row
/// (`YakoglBackend::depth_resolve` and `stencil_resolve`).
///
/// The plane is found by object id in the surface where it is not
/// Undefined, at either scale: a plane lives in one surface at a time
/// ([`select_in`] moves it). A whole clear's value (in that surface, or
/// parked) fills every element. A live plane is read from the surface's
/// D24S8 words, depth `unorm24_depth(word >> 8)` and stencil `word & 0xff`
/// ([`PLANE_MASK`]):
///
/// - scale 1: pixel (x, y) is word (y, x), row-linear at the row stride, or
///   at its `layout::depth_offset` in a `SuperTiled` surface;
/// - scale 2 (a 4x FBO, the surface twice as wide and high): pixel (x, y)'s
///   four samples are the 2x2 block of words at row 2y, column 2x of the
///   surface's grid, each at its place in the surface's layout
///   ([`sample_offset`]: `SuperTiled` as the back end makes a 4x surface,
///   measured on the Armadillo-X2); the top-left one is taken as sample 0,
///   which is what ES 3.0 lets a depth/stencil resolve give (docs/notes/
///   es3-msaa-renderbuffers.md).
///
/// Elements past the surface are left as they were. 1 when no surface and
/// no parked entry holds the plane, `id` is 0, `dst` is null, `w > pitch`,
/// or the layout has no CPU reading. `wait_kick(written_by)` first, as
/// [`resolve_depth`] says; a failed wait is its return code.
///
/// # Safety
/// `out`'s pointer holds `h` rows of `pitch` elements, `w <= pitch`.
pub unsafe fn resolve_plane(
    id: u32,
    out: PlaneOut,
    w: u32,
    h: u32,
    pitch: u32,
    guard: usize,
    wait_kick: impl Fn(u32) -> i32,
) -> i32 {
    let (p, null) = match out {
        PlaneOut::Depth(d) => (DEPTH, d.is_null()),
        PlaneOut::Stencil(d) => (STENCIL, d.is_null()),
    };
    if id == 0 || null || w > pitch {
        return 1;
    }
    let c = cache();
    let fill = |v: u32| {
        match out {
            // SAFETY: the caller's contract.
            PlaneOut::Depth(d) => unsafe {
                ds_retention::write_depth_texels(d, w, h, pitch, |_, _| Some(f32::from_bits(v)))
            },
            PlaneOut::Stencil(d) => {
                for y in 0..h as usize {
                    // SAFETY: the caller's contract: `h` rows of `pitch` bytes, `w <= pitch`.
                    unsafe { core::ptr::write_bytes(d.add(y * pitch as usize), v as u8, w as usize) };
                }
            }
        }
        0
    };
    let mine = |k: Option<PlaneKey>| k.is_some_and(|k| k.id == id && k.plane == p as u8);
    let held = c.entries.iter().flatten().find(|e| mine(e.key.plane(p)) && e.planes[p] != Plane::UNDEFINED);
    let Some(e) = held else {
        /* a clear value parked when its surface went to another pair */
        let parked = c.parked.iter().find(|q| mine(Some(q.key))).and_then(|q| q.planes[0].cleared_value());
        return parked.map_or(1, fill);
    };
    if let Some(v) = e.planes[p].cleared_value() {
        return fill(v);
    }
    let scale = e.key.scale;
    if !cpu_writable(scale, e.layout) {
        return 1; /* no CPU reading of this layout or scale */
    }
    /* the wait may submit the open frame: nothing in the cache moves */
    let rc = wait_kick(e.written_by);
    if rc != 0 {
        return rc;
    }
    let bytes = e.stride as usize * e.rows as usize;
    // SAFETY: a live allocation of this cache, guard + stride * rows + guard
    // bytes, which no pending kick writes (waited for above).
    let Some(all) = (unsafe { e.mem.bytes_mut() }) else { return 1 };
    // SAFETY: the whole CPU mapping.
    unsafe { osal::cache_invd(e.mem.cpu, e.mem.size) };
    let Some(px) = all.get(guard..guard + bytes) else { return -crate::util::EINVAL };
    let depth = |w: u32| ds_retention::unorm24_depth(w >> 8);
    let stencil = |w: u32| (w & PLANE_MASK[STENCIL]) as u8;
    if e.layout == Layout::SuperTiled && scale == 2 {
        /* a 4x surface: each pixel's sample 0, the word at (2x, 2y) of the
         * super-tiled grid */
        let (cols, rows) = (w.min(e.stride / 8), h.min(e.rows / 2));
        for y in 0..rows {
            for x in 0..cols {
                let at = sample_offset(Layout::SuperTiled, e.stride, 2, x, y, 0, 0);
                let Some(s) = px.get(at..at + 4) else { continue };
                let v = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
                let to = y as usize * pitch as usize + x as usize;
                // SAFETY: the caller's contract, `x < w <= pitch`, `y < h`.
                unsafe {
                    match out {
                        PlaneOut::Depth(d) => *d.add(to) = depth(v),
                        PlaneOut::Stencil(d) => *d.add(to) = stencil(v),
                    }
                }
            }
        }
        count_resolve_bytes(rows as u64 * cols as u64 * 4);
        return 0;
    }
    if e.layout == Layout::SuperTiled {
        match out {
            PlaneOut::Depth(d) => {
                // SAFETY: the caller's contract: `h` rows of `pitch` floats.
                let out = unsafe { core::slice::from_raw_parts_mut(d, h as usize * pitch as usize) };
                depth_format::read_super_tiled(PeDepthFormat::D24S8, px, e.stride, w, h, out, pitch);
            }
            PlaneOut::Stencil(d) => {
                let (cols, rows) = (w.min(e.stride / 4), h.min(e.rows));
                for y in 0..rows {
                    for x in 0..cols {
                        let at = layout::depth_offset(Layout::SuperTiled, x, y, 4, e.stride);
                        let Some(s) = px.get(at..at + 4) else { continue };
                        // SAFETY: the caller's contract, `x < w <= pitch`, `y < h`.
                        unsafe {
                            *d.add(y as usize * pitch as usize + x as usize) =
                                stencil(u32::from_ne_bytes([s[0], s[1], s[2], s[3]]))
                        };
                    }
                }
            }
        }
        count_resolve_bytes(w as u64 * h as u64 * 4);
        return 0;
    }
    /* a row at a time on plain slices: no closure call left after inlining,
     * no checked index per texel (the per-texel form cost ~2 ms a 1024 x
     * 1024 resolve on the i.MX8MP, docs/notes/gc-depth-resolve.md). A texel
     * past the surface is left as it is. A 4x surface's row y of pixels is
     * its word row 2y, every other word of it. */
    let stride = e.stride as usize;
    let s = scale as usize;
    let (cols, rows) = ((w as usize).min(stride / 4 / s), (h as usize).min(e.rows as usize / s));
    for y in 0..rows {
        let row = y * s * stride;
        let src = &px[row..row + cols * 4 * s];
        let at = y * pitch as usize;
        match out {
            PlaneOut::Depth(d) => {
                // SAFETY: the caller's contract: `h` rows of `pitch` floats, `cols <= w <= pitch`.
                let o = unsafe { core::slice::from_raw_parts_mut(d.add(at), cols) };
                if s == 1 {
                    resolve_row(src, o, depth)
                } else {
                    resolve_row_x2(src, o, depth)
                }
            }
            PlaneOut::Stencil(d) => {
                // SAFETY: as above, bytes.
                let o = unsafe { core::slice::from_raw_parts_mut(d.add(at), cols) };
                if s == 1 {
                    resolve_row(src, o, stencil)
                } else {
                    resolve_row_x2(src, o, stencil)
                }
            }
        }
    }
    count_resolve_bytes(rows as u64 * cols as u64 * 4);
    0
}

/// Write the `w` x `h` rectangle at (`x`, `y`) of plane `p` ([`DEPTH`]: `f32`
/// depth at `src`; [`STENCIL`]: bytes) of GL object `id`, `pitch` elements a
/// row, into the surface that holds the plane (`YakoglBackend::ds_write`,
/// the reverse of [`resolve_plane`]). Rows are top-down at GL's y, as
/// [`seed_depth`] writes them: pixel (x, y) is word (y, x), row-linear at
/// the row stride, or at its `layout::depth_offset` in a `SuperTiled` surface. A
/// depth element becomes bits 31..8 of the word
/// ([`ds_retention::depth_unorm24`]), a stencil one bits 7..0; the other
/// plane's bits are kept ([`PLANE_MASK`]). A 4x surface (scale 2)
/// takes each element in all four words of its pixel's 2x2 block, every
/// sample (`put_pixel`); `x`, `y`, `w` and `h` are in pixels there too.
///
/// The plane is found as [`resolve_plane`] finds it: the surface where it is
/// not Undefined. A plane that holds a whole clear's value only is first
/// filled with it over the whole surface, then the rectangle is written. The
/// plane is then Live, and `written_by` moves to the surface's `used_by` (the
/// last kick that used it, completed: a pending one is waited for first with
/// `finish`, as [`seed_depth`] does; the GL core waited already, so this is a
/// guard).
///
/// An empty rectangle (`w` or `h` 0) is the GL core's probe: it writes
/// nothing and answers 0 when a write could be made (the plane is Live or
/// Cleared in a surface), 1 when no surface holds it (Undefined: never
/// drawn, or its contents gone; also a clear value parked when its surface
/// went to another pair, which has no surface to write into). The answers
/// in full: 0 written; 1 as the probe's; `-ENOTSUP` for a scale and layout
/// with no CPU writing (a `Tiled` surface, or any scale but 1 and
/// 2; ES 3.0 forbids a multisample blit destination, so the GL core's blit
/// does not ask for a 4x one); `-EINVAL` for a plane other than the two, a null `src`,
/// `w > pitch` or a rectangle past the surface; a failed `finish`'s code.
///
/// # Safety
/// `src` holds `h` rows of `pitch` elements of the plane's type, `w <= pitch`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn write_plane(
    id: u32,
    p: usize,
    src: *const core::ffi::c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pitch: u32,
    guard: usize,
    pending: impl Fn(u32) -> bool,
    mut finish: impl FnMut() -> i32,
) -> i32 {
    if p != DEPTH && p != STENCIL {
        return -crate::util::EINVAL;
    }
    if id == 0 {
        return 1;
    }
    let c = cache();
    let mine = |k: Option<PlaneKey>| k.is_some_and(|k| k.id == id && k.plane == p as u8);
    let Some(slot) = (0..ENTRIES)
        .find(|&j| c.entries[j].as_ref().is_some_and(|e| mine(e.key.plane(p)) && e.planes[p] != Plane::UNDEFINED))
    else {
        return 1;
    };
    let Some(e) = c.entries[slot].as_ref() else { return 1 };
    let scale = e.key.scale;
    if !cpu_writable(scale, e.layout) {
        crate::glog_once!(
            "vivante: a depth/stencil write into the plane of object 0x{:x} is refused: no CPU writing of a \
             scale {} {:?} surface",
            id,
            scale,
            e.layout
        );
        return -crate::util::ENOTSUP;
    }
    if w == 0 || h == 0 {
        return 0;
    }
    if src.is_null() || w > pitch {
        return -crate::util::EINVAL;
    }
    /* the rectangle is in pixels: a 4x surface has `scale` words a pixel
     * on each axis */
    if x as u64 + w as u64 > (e.stride / 4 / scale) as u64 || y as u64 + h as u64 > (e.rows / scale) as u64 {
        return -crate::util::EINVAL;
    }
    if e.used_by != 0 && pending(e.used_by) {
        let rc = finish();
        if rc != 0 {
            return rc;
        }
    }
    let Some(e) = c.entries[slot].as_mut() else { return -1 };
    let bytes = e.stride as usize * e.rows as usize;
    // SAFETY: a live allocation of this cache, guard + stride * rows + guard
    // bytes, which no kick uses (waited for above).
    let Some(px) = (unsafe { e.mem.bytes_mut() }).and_then(|a| a.get_mut(guard..guard + bytes)) else {
        crate::glog_once!("vivante: a depth/stencil surface has no CPU mapping: the plane is not written");
        return -crate::util::ENOTSUP;
    };
    // SAFETY: the whole CPU mapping.
    unsafe { osal::cache_invd(e.mem.cpu, e.mem.size) };
    let mask = PLANE_MASK[p];
    let bits = |v: u32| if p == DEPTH { v << 8 } else { v & mask };
    if let Some(v) = e.planes[p].cleared_value() {
        /* the clear's value over the whole plane first: the rectangle is
         * all that changes */
        let v = bits(if p == DEPTH { ds_retention::depth_unorm24(f32::from_bits(v)) } else { v });
        for word in px.as_chunks_mut::<4>().0.iter_mut() {
            *word = ((u32::from_ne_bytes(*word) & !mask) | v).to_ne_bytes();
        }
    }
    let (stride, l) = (e.stride, e.layout);
    for r in 0..h {
        for col in 0..w {
            let at = r as usize * pitch as usize + col as usize;
            // SAFETY: the caller's contract: (col, r) is inside `src`'s rows.
            let v = bits(unsafe {
                if p == DEPTH {
                    ds_retention::depth_unorm24((src as *const f32).add(at).read())
                } else {
                    u32::from((src as *const u8).add(at).read())
                }
            });
            put_pixel(px, l, stride, scale, x + col, y + r, mask, v);
        }
    }
    // SAFETY: as above.
    unsafe { osal::cache_flush(e.mem.cpu, e.mem.size) };
    e.planes[p] = Plane::LIVE;
    if e.used_by != 0 {
        e.written_by = e.used_by;
    }
    0
}

/// PERF page 4 v3's counter (`mipmap::FallbackCounters::carveout_cpu_bytes`)
/// gets the bytes a CPU depth resolve READS from the carve-out surface: 4
/// bytes (one D24S8 word) a resolved texel, `w * h * 4` for a whole plane
/// (the floats written to the texture's own storage are not added). One add a
/// resolve, not a texel. A resolve that fills a clear value reads no surface
/// and adds nothing.
fn count_resolve_bytes(n: u64) {
    super::mipmap::fallback_counters().carveout_cpu_bytes.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
}

/// One row of D24S8 words at `src` into `out`, `f` turning a word into an
/// element (depth or stencil), `src` holding `4 * out.len()` bytes. The
/// surface lives in the non-cacheable carve-out: every load is a bus read,
/// and `as_chunks::<4>` with `u32::from_ne_bytes` came out as four `ldrb` a
/// word on aarch64-unknown-none (about 5.76 M uncached loads a shadow or
/// refract frame, docs/notes/gc-slow-shadow-refract.md). The 16-byte aligned
/// middle of the row is read with one volatile `u128` load (`ldp`) per four
/// words, volatile so that the compiler cannot split it back into narrow
/// loads; the head and tail around it, three words at most each, take one
/// volatile `u32` load a word. A row that is not 4-byte aligned (no surface
/// of this cache is) takes the old byte-wise loop. The depth values are the
/// old loop's, bit for bit (tests/gc_depth_resolve.rs).
fn resolve_row<T>(src: &[u8], out: &mut [T], f: impl Fn(u32) -> T) {
    let n = out.len().min(src.len() / 4);
    let (src, out) = (&src[..n * 4], &mut out[..n]);
    // SAFETY: every bit pattern is a valid u32 and u128.
    let ((pre, words, post), (head, mid, tail)) = unsafe { (src.align_to::<u32>(), src.align_to::<u128>()) };
    if !pre.is_empty() || !post.is_empty() {
        for (o, s) in out.iter_mut().zip(src.as_chunks::<4>().0) {
            *o = f(u32::from_ne_bytes(*s));
        }
        return;
    }
    let (head, tail) = (&words[..head.len() / 4], &words[words.len() - tail.len() / 4..]);
    let (out_head, rest) = out.split_at_mut(head.len());
    let (out_mid, out_tail) = rest.split_at_mut(mid.len() * 4);
    let narrow = |out: &mut [T], words: &[u32]| {
        for (o, w) in out.iter_mut().zip(words) {
            // SAFETY: `w` is an aligned, live word of the row.
            *o = f(unsafe { core::ptr::read_volatile(w) });
        }
    };
    narrow(out_head, head);
    for (o, q) in out_mid.as_chunks_mut::<4>().0.iter_mut().zip(mid) {
        // SAFETY: `q` is an aligned, live u128 of the row.
        let v = unsafe { core::ptr::read_volatile(q) }.to_ne_bytes();
        for (o, s) in o.iter_mut().zip(v.as_chunks::<4>().0) {
            *o = f(u32::from_ne_bytes(*s));
        }
    }
    narrow(out_tail, tail);
}

/// [`resolve_row`] for a 4x surface's word row: `out[x]` from word `2x` of
/// `src` (each pixel's sample 0, the left word of its pair), `src` holding
/// `8 * out.len()` bytes. The same loads: one volatile `u128` per two
/// pixels in the 16-byte aligned middle, one volatile `u32` a pixel around
/// it, the byte-wise loop for a row that is not 4-byte aligned. A head of an
/// odd word count would put the pairs out of step with the `u128`s: that row
/// takes one volatile `u32` a pixel (no surface here has one: rows start at
/// a 256-byte multiple past a page-aligned guard).
fn resolve_row_x2<T>(src: &[u8], out: &mut [T], f: impl Fn(u32) -> T) {
    let n = out.len().min(src.len() / 8);
    let (src, out) = (&src[..n * 8], &mut out[..n]);
    // SAFETY: every bit pattern is a valid u32 and u128.
    let ((pre, words, post), (head, mid, _)) = unsafe { (src.align_to::<u32>(), src.align_to::<u128>()) };
    if !pre.is_empty() || !post.is_empty() {
        for (o, s) in out.iter_mut().zip(src.as_chunks::<8>().0) {
            *o = f(u32::from_ne_bytes([s[0], s[1], s[2], s[3]]));
        }
        return;
    }
    let narrow = |out: &mut [T], words: &[u32]| {
        for (o, w) in out.iter_mut().zip(words.iter().step_by(2)) {
            // SAFETY: `w` is an aligned, live word of the row.
            *o = f(unsafe { core::ptr::read_volatile(w) });
        }
    };
    let hw = head.len() / 4;
    if hw % 2 != 0 {
        narrow(out, words);
        return;
    }
    let (out_head, rest) = out.split_at_mut(hw / 2);
    let (out_mid, out_tail) = rest.split_at_mut(mid.len() * 2);
    narrow(out_head, &words[..hw]);
    for (o, q) in out_mid.as_chunks_mut::<2>().0.iter_mut().zip(mid) {
        // SAFETY: `q` is an aligned, live u128 of the row.
        let v = unsafe { core::ptr::read_volatile(q) }.to_ne_bytes();
        let (a, b) = (&v[0..4], &v[8..12]);
        o[0] = f(u32::from_ne_bytes([a[0], a[1], a[2], a[3]]));
        o[1] = f(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
    }
    narrow(out_tail, &words[hw + mid.len() * 4..]);
}

/// The surface of GL object `id`'s depth plane, for the depth-sampling
/// experiment (depth_sample.rs): its GPU address past `guard`, its row
/// stride in bytes and its rows. `None` unless the plane is Live here (not a
/// clear value, parked or undefined) and single-sampled (`resolve_depth`'s
/// `mine`). `kick` != 0 is a draw that samples it: the surface is not given
/// away until that kick completed. No wait and no CPU access. A surface
/// that is not `Linear` (super-tiled with `gc_tiled_rt`) is refused: the
/// view is described linear.
pub fn depth_view(id: u32, guard: usize, kick: u32) -> Option<(u64, u32, u32)> {
    depth_view_gen(id, guard, kick).map(|(gpu, stride, rows, _)| (gpu, stride, rows))
}

/// [`depth_view`] with the depth plane's generation (`DsKey::depth_gen`)
/// fourth, so a caller can tell a respecified texture's new contents from
/// its old ones.
pub fn depth_view_gen(id: u32, guard: usize, kick: u32) -> Option<(u64, u32, u32, u32)> {
    let mine = |k: Option<PlaneKey>| k.is_some_and(|k| k.id == id && k.scale == 1 && k.plane == DEPTH as u8);
    let e = cache()
        .entries
        .iter_mut()
        .flatten()
        .find(|e| id != 0 && mine(e.key.plane(DEPTH)) && e.planes[DEPTH].is_live())?;
    if e.layout != Layout::Linear {
        return None;
    }
    if kick != 0 {
        e.used_by = kick;
    }
    Some((e.mem.gpu + guard as u64, e.stride, e.rows, e.key.depth_gen))
}

/// [`depth_view`] in either layout the texture unit can sample, with the
/// layout last: `Linear` (what [`depth_view`] answers) or `SuperTiled` (a
/// depth-only pass's surface with `gc_tiled_rt` on, [`depth_only_tiled_ok`]).
/// `None` for no live single-sampled depth plane of `id`, or another layout.
pub fn depth_view_layout(id: u32, guard: usize, kick: u32) -> Option<(u64, u32, u32, Layout)> {
    let mine = |k: Option<PlaneKey>| k.is_some_and(|k| k.id == id && k.scale == 1 && k.plane == DEPTH as u8);
    let e = cache()
        .entries
        .iter_mut()
        .flatten()
        .find(|e| id != 0 && mine(e.key.plane(DEPTH)) && e.planes[DEPTH].is_live())?;
    if !matches!(e.layout, Layout::Linear | Layout::SuperTiled) {
        return None;
    }
    if kick != 0 {
        e.used_by = kick;
    }
    Some((e.mem.gpu + guard as u64, e.stride, e.rows, e.layout))
}

/// Keep the clear values of a surface that is let go.
fn park(parked: &mut Parked<PlaneKey, Plane, PARKED>, e: &Surface) {
    for p in [DEPTH, STENCIL] {
        if let (Some(pk), Some(_)) = (e.key.plane(p), e.planes[p].cleared_value()) {
            parked.park(pk, [pk.id, 0], [e.planes[p], Plane::UNDEFINED]);
        }
    }
}

/// A surface's memory, `guard + stride * rows + guard` bytes, with the address
/// the hardware gets (past the guard) on [`SUPER_BASE_ALIGN`], as an owned
/// depth image's is: off it the rasteriser's early depth and the pixel
/// engine's late stage place a pixel of a super-tiled surface at different
/// bytes. A linear one too: a surface may change layout in place
/// ([`select_in`]). Non-zero, with nothing kept, when there is no memory or
/// the OSAL's block is off the alignment.
fn alloc(mem: &mut OsalGpuMem, stride: u32, rows: u32, guard: usize) -> i32 {
    let bytes = stride as usize * rows as usize + 2 * guard;
    let rc = osal::gpu_alloc_aligned(heap_data(), bytes, SUPER_BASE_ALIGN, OSAL_MEM_DATA, mem);
    if rc == 0 && !(mem.gpu + guard as u64).is_multiple_of(u64::from(SUPER_BASE_ALIGN)) {
        crate::glog_once!("vivante: a depth/stencil surface off its base alignment: refused");
        osal::gpu_free(mem);
        return -crate::util::ENOMEM;
    }
    rc
}

/// The guard is whole pages, so an aligned block has an aligned surface.
const _: () = assert!(super::backend::GC_DEPTH_GUARD_BYTES.is_multiple_of(SUPER_BASE_ALIGN as usize));

enum Victim {
    Slot(usize),
    /// Every surface holds a live plane: the draw is refused.
    AllLive,
    /// Some hold none, but a pending kick still uses each of those.
    AllPending,
}

/// An empty slot, or the least recently used surface that holds no live
/// plane, whose clear values fit the parked table, and that no pending
/// kick uses.
fn victim(c: &Cache, pending: &impl Fn(u32) -> bool) -> Victim {
    if let Some(i) = c.entries.iter().position(|e| e.is_none()) {
        return Victim::Slot(i);
    }
    let room = c.parked.room();
    let may_go = |e: &Surface| !e.holds_contents() && e.cleared_planes() <= room;
    if !c.entries.iter().flatten().any(may_go) {
        return Victim::AllLive;
    }
    c.entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.as_ref().map(|e| (i, e)))
        .filter(|(_, e)| may_go(e) && (e.used_by == 0 || !pending(e.used_by)))
        .min_by_key(|(_, e)| e.stamp)
        .map_or(Victim::AllPending, |(i, _)| Victim::Slot(i))
}

/// Free every surface (backend shutdown) and forget the parked planes. The
/// backend's mirror is cleared with them: it never owned the memory.
pub fn release_all() {
    let c = cache();
    for e in c.entries.iter_mut() {
        if let Some(mut old) = e.take() {
            osal::gpu_free(&mut old.mem);
        }
    }
    c.parked.clear();
    let g = g();
    g.depth = OsalGpuMem::ZERO;
    g.depth_stride = 0;
    g.depth_w = 0;
    g.depth_h = 0;
}

/// The planes of `key`'s surface (unit and host tests).
#[cfg(any(test, feature = "host-test"))]
pub fn planes_of(key: DsKey) -> Option<[Plane; 2]> {
    cache().entries.iter().flatten().find(|e| e.key == key).map(|e| e.planes)
}

/// `key`'s surface: its memory and the bytes of its pixels past the guard
/// (unit and host tests).
#[cfg(any(test, feature = "host-test"))]
pub fn memory_of(key: DsKey) -> Option<(OsalGpuMem, usize)> {
    cache().entries.iter().flatten().find(|e| e.key == key).map(|e| (e.mem, (e.stride * e.rows) as usize))
}

/// `key`'s surface's row stride in bytes (unit and host tests).
#[cfg(any(test, feature = "host-test"))]
pub fn stride_of(key: DsKey) -> Option<u32> {
    cache().entries.iter().flatten().find(|e| e.key == key).map(|e| e.stride)
}

/// Planes parked now (unit and host tests).
#[cfg(any(test, feature = "host-test"))]
pub fn parked_len() -> usize {
    cache().parked.len()
}
