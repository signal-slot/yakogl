// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! OpenGL ES 3.0 transform feedback, the GL-layer half (`docs/es3/transform-feedback.md`
//! section 5): the transform feedback objects with their indexed buffer
//! bindings and begin/pause/resume state, the varyings a program is asked to
//! capture and what the link resolves them to, and the draw-time rules.
//!
//! The capture itself, the vertex shader run on the CPU and its varyings
//! written into the bound buffers, is `tf_capture.rs` (section 4);
//! [`pre_draw`] checks a draw against the rules of 2.15 and calls it, and
//! accounts for what it wrote (each binding's `written`, the
//! PRIMITIVES_WRITTEN query).
//!
//! Everything in this module is reached only when `crate::REPORT_ES2` is
//! false: an ES 2.0-reporting build keeps its old answers (the callers test
//! it), so the pools and tables here stay zero there. The exception is the
//! marks of the deleted buffers something still holds ([`on_buffer_delete`]
//! to [`orphan_moved`]), which every build keeps.
//!
//! The state lives in Rust-only statics, as the other ES 3.0 pools do
//! (`es3.rs`), so `GlContext`'s C layout does not change. The transform
//! feedback objects are per context (not shared); the generic
//! GL_TRANSFORM_FEEDBACK_BUFFER binding is `GlContext::bound_transform_feedback_buffer`.

use core::ffi::c_char;

use super::buffer_table::MAX_BUFFER_NAMES;
use super::consts::*;
use super::context::{
    self, obj_index, GlContext, MAX_CONTEXTS, MAX_PROGRAMS, MAX_SHARE_GROUPS, MAX_UNIFORM_BUFFER_BINDINGS,
};
use super::high_water::{self, Table};
use super::names::{self, Kind};
use super::types::*;
use crate::util::{self, Global};

/// GL_MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS (ES 3.0 minimum).
pub const TF_MAX_INTERLEAVED_COMPONENTS: u32 = 64;
/// GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS (ES 3.0 minimum); also the
/// number of indexed GL_TRANSFORM_FEEDBACK_BUFFER binding points.
pub const TF_MAX_SEPARATE_ATTRIBS: u32 = 4;
/// GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS: as many as the interleaved
/// limit, as Mesa's softpipe, llvmpipe and etnaviv report (ES 3.0 asks for
/// 4). The capture runs on the CPU (`tf_capture.rs`) and has no hardware
/// ceiling; with 4, dEQP's 207 `transform_feedback.*.separate` cases of a
/// matrix or an array varying are NotSupported. A vertex shader has 64
/// output components (MAX_VERTEX_OUTPUT_COMPONENTS), so no one varying can
/// pass this.
pub const TF_MAX_SEPARATE_COMPONENTS: u32 = 64;

/// Transform feedback objects of a context, the default object (name 0)
/// included. dEQP's lifetime group generates several.
pub(super) const MAX_FEEDBACKS: usize = 32;

const BINDINGS: usize = TF_MAX_SEPARATE_ATTRIBS as usize;
/// Rows a program keeps: one per captured varying; every row takes at least
/// one component and the interleaved limit is 64.
#[cfg(feature = "shaderc-online")]
const MAX_ROWS: usize = TF_MAX_INTERLEAVED_COMPONENTS as usize;

/* ------------------------------------------------------------------ objects */

/// One indexed GL_TRANSFORM_FEEDBACK_BUFFER binding point of an object:
/// the buffer's table slot, and the range (`size` 0 is "the whole buffer at
/// draw time", what glBindBufferBase records).
#[derive(Clone, Copy)]
struct TfBinding {
    buffer: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
}

impl TfBinding {
    const NONE: TfBinding = TfBinding { buffer: 0, offset: 0, size: 0 };
}

/// A transform feedback object. A name glGenTransformFeedbacks handed out
/// is an object (`isTransformFeedback`) only once it has been bound.
#[derive(Clone, Copy)]
struct TfObject {
    used: bool,
    bound: bool,
    active: bool,
    paused: bool,
    /// GL_POINTS / GL_LINES / GL_TRIANGLES given to glBeginTransformFeedback.
    prim_mode: GLenum,
    /// The program that was current at Begin (its handle).
    program: GLuint,
    bind: [TfBinding; BINDINGS],
    /// Bytes written since Begin, per binding: where the next captured
    /// vertex goes.
    written: [u32; BINDINGS],
}

impl TfObject {
    const FREE: TfObject = TfObject {
        used: false,
        bound: false,
        active: false,
        paused: false,
        prim_mode: 0,
        program: 0,
        bind: [TfBinding::NONE; BINDINGS],
        written: [0; BINDINGS],
    };
    const NEW: TfObject = TfObject { used: true, ..TfObject::FREE };
}

static OBJECTS: Global<[[TfObject; MAX_FEEDBACKS]; MAX_CONTEXTS]> = Global::zeroed();
static BOUND: Global<[GLuint; MAX_CONTEXTS]> = Global::zeroed();
/// Buffer slots of each share group whose name was deleted while something
/// still held them: another context of the group, by any binding, or a
/// transform feedback or vertex array object that was not current. The
/// storage lives until the last holder lets go (ES 3.0 D.1.2). A name bound
/// again moves its orphan to another slot (`buffer::move_orphan`,
/// [`orphan_moved`]). One bit per buffer slot.
static ORPHANS: Global<[Orphans; MAX_SHARE_GROUPS]> = Global::zeroed();
/// The live contexts that have bound or deleted a buffer, by context slot
/// (null: none): only these can hold one. [`context_joins`] and
/// [`context_gone`] keep it.
static CONTEXTS: Global<[Registered; MAX_CONTEXTS]> = Global::zeroed();
/// The orphans on the indexed uniform-buffer points of each context.
static ON_POINTS: Global<OnPoints> = Global::zeroed();

/// A context of [`CONTEXTS`] and its share group, which is asked without a
/// reference to the context.
#[derive(Clone, Copy)]
struct Registered {
    ctx: *mut GlContext,
    group: u8,
}

impl Registered {
    const NONE: Registered = Registered { ctx: core::ptr::null_mut(), group: 0 };
}

/// glBindBufferBase / glBindBufferRange replace an indexed uniform-buffer
/// point after their glBindBuffer and say nothing of the buffer that was
/// there. An orphan has no name to be bound by, so the points that hold one
/// are known when it is deleted: they are noted here, and [`release_points`]
/// lets go of the ones that have changed since.
struct OnPoints {
    /// The orphan's slot, 0 for a point that held none.
    slot: [[GLuint; MAX_UNIFORM_BUFFER_BINDINGS]; MAX_CONTEXTS],
    /// Entries that are not 0.
    n: usize,
}

/// A bit per buffer slot (`buffer_table::MAX_BUFFER_NAMES` of them).
type Orphans = [u64; MAX_BUFFER_NAMES / 64];

/// Is bit `slot` set? Slots past the names have none.
fn orphan_bit(o: &Orphans, slot: GLuint) -> bool {
    o.get(slot as usize / 64).is_some_and(|w| w & (1 << (slot % 64)) != 0)
}

fn set_orphan_bit(o: &mut Orphans, slot: GLuint, on: bool) {
    if let Some(w) = o.get_mut(slot as usize / 64) {
        if on {
            *w |= 1 << (slot % 64);
        } else {
            *w &= !(1 << (slot % 64));
        }
    }
}

fn objects(index: u8) -> &'static mut [TfObject; MAX_FEEDBACKS] {
    // SAFETY: single-threaded by contract; callers keep no other reference to the pool live.
    unsafe { &mut OBJECTS.get()[index as usize % MAX_CONTEXTS] }
}

fn bound_name(index: u8) -> &'static mut GLuint {
    // SAFETY: as in `objects`.
    unsafe { &mut BOUND.get()[index as usize % MAX_CONTEXTS] }
}

fn orphans(group: u8) -> &'static mut Orphans {
    // SAFETY: as in `objects`.
    unsafe { &mut ORPHANS.get()[group as usize % MAX_SHARE_GROUPS] }
}

fn on_points() -> &'static mut OnPoints {
    // SAFETY: as in `objects`.
    unsafe { ON_POINTS.get() }
}

fn contexts() -> &'static mut [Registered; MAX_CONTEXTS] {
    // SAFETY: as in `objects`.
    unsafe { CONTEXTS.get() }
}

/// The contexts of share group `group` that may hold a buffer, but for the
/// one in slot `index`.
fn group_but(group: u8, index: u8) -> impl Iterator<Item = &'static mut GlContext> {
    let table = *contexts();
    table.into_iter().enumerate().filter(move |(i, r)| *i != usize::from(index) && r.group == group).filter_map(
        // SAFETY: single-threaded by contract; null, or a live context of the
        // pool (taken out when it goes, `context_gone`). The caller holds a
        // reference to the one in slot `index` only.
        |(_, r)| unsafe { r.ctx.as_mut() },
    )
}

/// The other contexts of `c`'s share group that may hold a buffer.
fn others(c: &GlContext) -> impl Iterator<Item = &'static mut GlContext> {
    group_but(c.group, c.index)
}

/// Does another context of `c`'s share group use buffers?
pub(super) fn group_is_shared(c: &GlContext) -> bool {
    others(c).next().is_some()
}

/// The current context `c` binds or deletes a buffer: from now on the
/// deletes of its share group ask it. The first time, the orphans whose last
/// holder went while no other context was registered are freed.
pub(super) fn context_joins(c: &mut GlContext) {
    let at = &mut contexts()[usize::from(c.index)];
    if at.ctx.is_null() {
        // SAFETY: single-threaded by contract; `gl_ctx` is the pointer `c`
        // came from (the current context), only copied here.
        *at = Registered { ctx: unsafe { context::gl_ctx }, group: c.group };
        release_unheld(c);
    }
}

/// The context in slot `index` goes, with all it holds: the orphans no other
/// context of its group holds are freed. The last context of a group leaves
/// them to the group's end, which frees every buffer. (Also called for a
/// slot no context is registered in, when a context starts there.)
pub(super) fn context_gone(index: u8) {
    let i = usize::from(index);
    let p = on_points();
    for s in p.slot[i].iter_mut().filter(|s| **s != 0) {
        *s = 0;
        p.n -= 1;
    }
    let gone = core::mem::replace(&mut contexts()[i], Registered::NONE);
    if !gone.ctx.is_null() {
        if let Some(c) = group_but(gone.group, index).next() {
            release_unheld(c);
        }
    }
}

/// Share group `group` ends, its buffers with it: no orphans.
pub(super) fn reset_group(group: u8) {
    *orphans(group) = [0; MAX_BUFFER_NAMES / 64];
}

/// The bound object of context `c`.
fn current(c: &GlContext) -> &'static mut TfObject {
    let b = *bound_name(c.index) as usize;
    &mut objects(c.index)[b.min(MAX_FEEDBACKS - 1)]
}

/// A new context slot starts with only the default object and nothing bound.
pub(super) fn reset_context(index: u8) {
    *objects(index) = [TfObject::FREE; MAX_FEEDBACKS];
    objects(index)[0] = TfObject::NEW;
    high_water::emptied(Table::Feedbacks, index);
    *bound_name(index) = 0;
}

/// The generated transform feedback names of context slot `index` in use
/// (the default object, name 0, is not one).
#[cfg(any(test, feature = "testutil"))]
pub(super) fn feedbacks_in_use(index: u8) -> usize {
    objects(index)[1..].iter().filter(|o| o.used).count()
}

/// Unit tests: empty everything, the default object included.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised.
    unsafe {
        for i in 0..MAX_CONTEXTS {
            reset_context(i as u8);
        }
        *ORPHANS.get() = [[0; MAX_BUFFER_NAMES / 64]; MAX_SHARE_GROUPS];
        *CONTEXTS.get() = [Registered::NONE; MAX_CONTEXTS];
        *ON_POINTS.get() = OnPoints { slot: [[0; MAX_UNIFORM_BUFFER_BINDINGS]; MAX_CONTEXTS], n: 0 };
        let progs = PROGS.get();
        for g in progs.iter_mut() {
            for p in g.iter_mut() {
                *p = TfProg::NONE;
            }
        }
    }
}

/// GL_TRANSFORM_FEEDBACK_BINDING.
pub(super) fn binding(c: &GlContext) -> GLuint {
    *bound_name(c.index)
}

/// The bound object is active (paused or not).
pub(super) fn is_active(c: &GlContext) -> bool {
    !crate::REPORT_ES2 && current(c).active
}

/// The current context's bound object is active (paused or not), for a back
/// end that draws differently then (the PowerVR's index reuse does not:
/// src/pvr/vertex_reuse.rs). False with no current context.
pub fn active_now() -> bool {
    // SAFETY: gl_ctx is null or points into the context pool; read only, and
    // the reference does not outlive this call.
    unsafe { super::context::gl_ctx.as_ref() }.is_some_and(is_active)
}

/// The bound object is paused (GL_TRANSFORM_FEEDBACK_PAUSED).
pub(super) fn is_paused(c: &GlContext) -> bool {
    !crate::REPORT_ES2 && current(c).paused
}

/// Draws capture: the bound object is active and not paused.
pub(super) fn capturing(c: &GlContext) -> bool {
    !crate::REPORT_ES2 && current(c).active && !current(c).paused
}

/// glGenTransformFeedbacks.
///
/// # Safety
/// `ids` must be null or valid for writing `n` GLuints (any alignment).
pub(super) unsafe fn gen(c: &mut GlContext, n: GLsizei, ids: *mut GLuint) {
    if ids.is_null() {
        return;
    }
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, "glGenTransformFeedbacks");
        return;
    }
    let pool = objects(c.index);
    let mut made = 0usize;
    for (h, slot) in pool.iter_mut().enumerate().skip(1) {
        if made >= n as usize {
            break;
        }
        if !slot.used {
            *slot = TfObject::NEW;
            high_water::took(Table::Feedbacks, c.index);
            util::app_set(ids, made, h as GLuint);
            made += 1;
        }
    }
    for i in made..n as usize {
        util::app_set(ids, i, 0);
    }
}

/// glIsTransformFeedback.
pub(super) fn is(c: &GlContext, id: GLuint) -> bool {
    let h = id as usize;
    h != 0 && h < MAX_FEEDBACKS && objects(c.index)[h].bound
}

/// glBindTransformFeedback (ES 3.0 2.15.1): the target, then a bound object
/// that is active and not paused, then a name that was never generated.
pub(super) fn bind(c: &mut GlContext, target: GLenum, id: GLuint) {
    const FUNC: &str = "glBindTransformFeedback";
    if target != GL_TRANSFORM_FEEDBACK {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if capturing(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let h = id as usize;
    if h >= MAX_FEEDBACKS || (h != 0 && !objects(c.index)[h].used) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if h != 0 {
        objects(c.index)[h].bound = true;
    }
    *bound_name(c.index) = id;
}

/// glDeleteTransformFeedbacks (ES 3.0 2.15.1): an active object is an error
/// and survives. Mesa walks the names in order and stops at the first active
/// one, so those before it are already deleted (`transformfeedback.c`).
///
/// # Safety
/// `ids` must be null or valid for reading `n` GLuints (any alignment).
pub(super) unsafe fn delete(c: &mut GlContext, n: GLsizei, ids: *const GLuint) {
    const FUNC: &str = "glDeleteTransformFeedbacks";
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if ids.is_null() {
        return;
    }
    for i in 0..n as usize {
        let h = util::app_get(ids, i) as usize;
        if h == 0 || h >= MAX_FEEDBACKS || !objects(c.index)[h].used {
            continue;
        }
        if objects(c.index)[h].active {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
        let held = objects(c.index)[h].bind;
        objects(c.index)[h] = TfObject::FREE;
        high_water::gave(Table::Feedbacks, c.index);
        if *bound_name(c.index) as usize == h {
            *bound_name(c.index) = 0;
        }
        for b in held {
            release_slot(c, b.buffer);
        }
    }
}

/* ------------------------------------------------------------------ buffers */

/// glBindBufferBase / glBindBufferRange for GL_TRANSFORM_FEEDBACK_BUFFER
/// (ES 3.0 2.15.2): the indexed point of the bound object, and the generic
/// binding. `size` 0 is Base. The argument errors that need no state were
/// raised by the caller; a bound object that is active (paused or not)
/// comes before the index (Mesa, `transformfeedback.c`).
pub(super) fn bind_buffer(
    c: &mut GlContext,
    index: GLuint,
    buffer: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
    ranged: bool,
    func: &str,
) {
    if current(c).active {
        c.set_error(GL_INVALID_OPERATION, func);
        return;
    }
    if index as usize >= BINDINGS {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    if ranged && (offset % 4 != 0 || size % 4 != 0) {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    // SAFETY: a plain GL call; it records its own errors.
    unsafe { super::buffer::glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, buffer) };
    /* the binding holds the name's slot (gl/names.rs) */
    let slot = match (buffer, names::slot_of(c, Kind::Buffer, buffer)) {
        (0, _) => 0,
        (_, Some(s)) if c.bound_transform_feedback_buffer == s => s,
        /* glBindBuffer refused the name */
        _ => return,
    };
    let old = current(c).bind[index as usize];
    current(c).bind[index as usize] =
        if slot == 0 { TfBinding::NONE } else { TfBinding { buffer: slot, offset, size } };
    release_slot(c, old.buffer);
}

/// Bytes of the whole buffer slot `slot`, 0 when it is gone.
fn buffer_size(c: &GlContext, slot: GLuint) -> i64 {
    c.buffer_ref(slot).map_or(0, |b| b.size.max(0) as i64)
}

/// glGetIntegeri_v / glGetInteger64i_v of the indexed transform feedback
/// pnames, from the bound object. `Err(GL_INVALID_VALUE)` for an index past
/// the binding points.
pub(super) fn indexed_state(c: &GlContext, target: GLenum, index: GLuint) -> Result<GLint64, GLenum> {
    let Some(b) = current(c).bind.get(index as usize).copied() else {
        return Err(GL_INVALID_VALUE);
    };
    Ok(match target {
        GL_TRANSFORM_FEEDBACK_BUFFER_BINDING => GLint64::from(names::name_of(c, Kind::Buffer, b.buffer)),
        GL_TRANSFORM_FEEDBACK_BUFFER_START => b.offset as GLint64,
        _ => b.size as GLint64,
    })
}

/// A buffer slot is being deleted. The bindings of the bound object (and the
/// other ones of `c`, which the caller clears) revert to zero; another object
/// keeps its reference, so the storage must outlive the name (ES 3.0 D.1.2).
/// A vertex array object that is not bound keeps its attachments the same way
/// (`vao::holds_buffer`), and another context of the share group keeps all it
/// has, its bindings included.
/// Returns true when the storage has to be kept (`orphan`): the caller frees
/// it later through [`release_slot`].
pub(super) fn on_buffer_delete(c: &mut GlContext, slot: GLuint) -> bool {
    if !crate::REPORT_ES2 {
        for b in current(c).bind.iter_mut() {
            if b.buffer == slot {
                *b = TfBinding::NONE;
            }
        }
    }
    let held = is_held(c, slot);
    set_orphan_bit(orphans(c.group), slot, held);
    if held {
        let p = on_points();
        for o in others(c) {
            let noted = p.slot[usize::from(o.index)].iter_mut();
            for (s, _) in noted.zip(context::uniform_buffers(o).iter()).filter(|(_, u)| u.buffer == slot) {
                p.n += usize::from(*s == 0);
                *s = slot;
            }
        }
    }
    held
}

/// Does `c` or another context of its share group hold buffer slot `slot`, by
/// a binding or in an object?
fn is_held(c: &GlContext, slot: GLuint) -> bool {
    let holds = |c: &GlContext| {
        super::buffer::binds(c, slot)
            || objects(c.index).iter().any(|o| o.used && o.bind.iter().any(|b| b.buffer == slot))
            || super::vao::holds_buffer(c, slot)
    };
    holds(c) || others(c).any(|o| holds(o))
}

/// A binding or an object of `c` let go of `slot`: free an orphaned buffer
/// once nobody in the share group holds it.
pub(super) fn release_slot(c: &mut GlContext, slot: GLuint) {
    if !is_orphan(c, slot) || is_held(c, slot) {
        return;
    }
    set_orphan_bit(orphans(c.group), slot, false);
    super::buffer::free_orphan(c, slot);
}

/// Free the orphans of `c`'s share group that nobody holds.
fn release_unheld(c: &mut GlContext) {
    for w in 0..MAX_BUFFER_NAMES / 64 {
        let mut bits = orphans(c.group)[w];
        while bits != 0 {
            release_slot(c, (w * 64) as GLuint + bits.trailing_zeros());
            bits &= bits - 1;
        }
    }
}

/// The indexed uniform-buffer points of `c`'s share group that held an orphan
/// and hold something else now let go of it ([`OnPoints`]).
pub(super) fn release_points(c: &mut GlContext) {
    if on_points().n == 0 {
        return;
    }
    for i in 0..MAX_CONTEXTS {
        let Some(now) = registered_points(c, i) else { continue };
        for (k, u) in now.iter().enumerate() {
            let p = on_points();
            let slot = p.slot[i][k];
            if slot != 0 && u.buffer != slot {
                p.slot[i][k] = 0;
                p.n -= 1;
                release_slot(c, slot);
            }
        }
    }
}

/// The indexed uniform-buffer points of the context in slot `i`, when it is
/// `c` or another one of its share group.
fn registered_points(c: &GlContext, i: usize) -> Option<&'static [context::UboBinding; MAX_UNIFORM_BUFFER_BINDINGS]> {
    if i == usize::from(c.index) {
        return Some(context::uniform_buffers(c));
    }
    others(c).find(|o| usize::from(o.index) == i).map(|o| &*context::uniform_buffers(o))
}

/// Is buffer slot `slot` a deleted buffer's storage that something in the
/// share group still holds? The flag is the same for every kind of holder
/// ([`on_buffer_delete`]). `target == 0 && used` does not tell it apart: a
/// generated name that was never bound looks the same.
pub(super) fn is_orphan(c: &GlContext, slot: GLuint) -> bool {
    slot != 0 && orphan_bit(orphans(c.group), slot)
}

/// The orphan in buffer slot `from` moved to slot `to` (`buffer::move_orphan`):
/// every holder in the share group follows: the bindings, the vertex array
/// objects and the transform feedback objects, the bound one too (it may have
/// been bound again after the delete). `to` 0: the orphan was freed, and the
/// holders lose it.
pub(super) fn orphan_moved(c: &mut GlContext, from: GLuint, to: GLuint) {
    let follow = |c: &mut GlContext| {
        super::buffer::bindings_moved(c, from, to);
        super::vao::orphan_moved(c, from, to);
        for b in objects(c.index).iter_mut().filter(|o| o.used).flat_map(|o| o.bind.iter_mut()) {
            if b.buffer == from {
                *b = if to == 0 { TfBinding::NONE } else { TfBinding { buffer: to, ..*b } };
            }
        }
        let p = on_points();
        for s in p.slot[usize::from(c.index)].iter_mut().filter(|s| **s == from) {
            *s = to;
            p.n -= usize::from(to == 0);
        }
    };
    follow(c);
    others(c).for_each(follow);
    set_orphan_bit(orphans(c.group), from, false);
    if to != 0 {
        set_orphan_bit(orphans(c.group), to, true);
    }
}

/* ---------------------------------------------------------------- varyings */

/// What the link made of one requested name.
#[derive(Clone, Copy)]
pub(super) struct TfRow {
    /// The requested name, whole (no NUL): while the link resolves it, in
    /// the request; once linked, in the program's row block after the rows
    /// (`resolve_rows`), which lives as long as the row.
    name: *const u8,
    name_len: u32,
    /// glGetTransformFeedbackVarying's type and size (array elements).
    gl_type: GLenum,
    size: u32,
    /// Scalar components of one element.
    comps: u32,
    /// The first element captured (`v[1]`), 0 for a whole variable. Set and
    /// read by the link's resolution and the capture, which need the
    /// in-process compiler.
    #[cfg_attr(not(feature = "shaderc-online"), allow(dead_code))]
    first: u32,
    /// 0 a vertex output, 1 gl_Position, 2 gl_PointSize.
    #[cfg_attr(not(feature = "shaderc-online"), allow(dead_code))]
    builtin: u8,
}

impl TfRow {
    pub(super) fn name(&self) -> &[u8] {
        if self.name_len == 0 {
            return &[];
        }
        // SAFETY: `name` points at `name_len` bytes that outlive the row
        // (the field's doc).
        unsafe { core::slice::from_raw_parts(self.name, self.name_len as usize) }
    }
    /// Scalar components the row captures per vertex.
    pub(super) fn components(&self) -> u32 {
        self.comps * self.size
    }
    /// The first element captured (`v[1]`), 0 for a whole variable.
    #[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
    pub(super) fn first_element(&self) -> u32 {
        self.first
    }
    /// The name of the variable (without an element subscript).
    #[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
    pub(super) fn base_name(&self) -> &[u8] {
        if self.name().ends_with(b"]") && self.size == 1 && self.builtin == 0 {
            if let Some(lb) = self.name().iter().rposition(|&b| b == b'[') {
                return &self.name()[..lb];
            }
        }
        self.name()
    }
    /// 0 a vertex output, 1 gl_Position, 2 gl_PointSize.
    #[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
    pub(super) fn builtin(&self) -> u8 {
        self.builtin
    }
    /// The GL type of one element.
    #[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
    pub(super) fn gl_type(&self) -> GLenum {
        self.gl_type
    }
    /// Elements captured (1, or an array's length).
    #[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
    pub(super) fn elements(&self) -> u32 {
        self.size
    }
}

/// A program's transform feedback state. Heap blocks (`util::malloc`) hold
/// the variable-length parts; zero is a valid, empty value.
#[derive(Clone, Copy)]
struct TfProg {
    /// glTransformFeedbackVaryings's names, NUL-separated, applied by the
    /// next link and kept for the links after it.
    pending: *mut u8,
    pending_bytes: u32,
    pending_n: u32,
    pending_mode: GLenum,
    /// The last successful link's rows.
    rows: *mut TfRow,
    nrows: u32,
    mode: GLenum,
    /// The vertex shader's source as the link saw it, kept for the capture
    /// (`tf_capture.rs` lowers it again per captured draw; a later
    /// glShaderSource does not change the linked program, ES 3.0 2.11.3).
    /// Only a program with linked varyings keeps one.
    src: *mut u8,
    #[cfg_attr(
        not(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2")))),
        allow(dead_code)
    )]
    src_len: u32,
}

impl TfProg {
    const NONE: TfProg = TfProg {
        pending: core::ptr::null_mut(),
        pending_bytes: 0,
        pending_n: 0,
        pending_mode: 0,
        rows: core::ptr::null_mut(),
        nrows: 0,
        mode: 0,
        src: core::ptr::null_mut(),
        src_len: 0,
    };
}

static PROGS: Global<[[TfProg; MAX_PROGRAMS]; MAX_SHARE_GROUPS]> = Global::zeroed();

fn prog(group: u8, program: GLuint) -> &'static mut TfProg {
    // SAFETY: single-threaded by contract; callers keep no other reference live.
    unsafe { &mut PROGS.get()[group as usize % MAX_SHARE_GROUPS][obj_index(program) % MAX_PROGRAMS] }
}

fn free_block<T>(p: &mut *mut T) {
    if !p.is_null() {
        // SAFETY: a block this module took from util::malloc and has not freed.
        unsafe { util::free(*p as *mut core::ffi::c_void) };
        *p = core::ptr::null_mut();
    }
}

/// glCreateProgram / glDeleteProgram: nothing requested, nothing linked.
pub(super) fn program_reset(group: u8, program: GLuint) {
    let p = prog(group, program);
    free_block(&mut p.pending);
    free_block(&mut p.rows);
    free_block(&mut p.src);
    *p = TfProg::NONE;
}

/// glTransformFeedbackVaryings (ES 3.0 2.15.3 / 2.11.8): the names are copied
/// now and applied by the next link. The argument checks are the caller's.
///
/// # Safety
/// `varyings` must hold `count` NUL-terminated strings.
pub(super) unsafe fn set_varyings(
    c: &mut GlContext,
    program: GLuint,
    count: GLsizei,
    varyings: *const *const GLchar,
    mode: GLenum,
) {
    let p = prog(c.group, program);
    free_block(&mut p.pending);
    p.pending_bytes = 0;
    p.pending_n = 0;
    p.pending_mode = mode;
    if count <= 0 {
        return;
    }
    let mut total = 0usize;
    for i in 0..count as usize {
        let s = util::app_get(varyings, i);
        total += if s.is_null() { 1 } else { util::cstr_len(s) + 1 };
    }
    let block = util::malloc(total) as *mut u8;
    if block.is_null() {
        c.set_error(GL_OUT_OF_MEMORY, "glTransformFeedbackVaryings");
        return;
    }
    let mut at = 0usize;
    for i in 0..count as usize {
        let s = util::app_get(varyings, i);
        let n = if s.is_null() { 0 } else { util::cstr_len(s) };
        if n > 0 {
            core::ptr::copy_nonoverlapping(s.cast::<u8>(), block.add(at), n);
        }
        *block.add(at + n) = 0;
        at += n + 1;
    }
    p.pending = block;
    p.pending_bytes = total as u32;
    p.pending_n = count as u32;
}

/// A transform feedback request for a link: glTransformFeedbackVaryings's
/// names (NUL-separated), how many there are, and the buffer mode.
#[derive(Clone, Copy)]
pub(super) struct TfRequest<'a> {
    pub(super) names: &'a [u8],
    pub(super) count: u32,
    pub(super) mode: GLenum,
}

/// The request glTransformFeedbackVaryings stored for `program`'s next link.
/// The names stay valid until the next glTransformFeedbackVaryings or the
/// program's reset.
pub(super) fn pending(group: u8, program: GLuint) -> TfRequest<'static> {
    let p = prog(group, program);
    let names: &'static [u8] = if p.pending.is_null() {
        &[]
    } else {
        // SAFETY: `pending` is the block `set_varyings` filled with `pending_bytes` bytes.
        unsafe { core::slice::from_raw_parts(p.pending, p.pending_bytes as usize) }
    };
    TfRequest { names, count: p.pending_n, mode: p.pending_mode }
}

/// Is `program` the program of an active transform feedback object (any
/// object of any context of `c`'s share group, bound or not, paused or not)?
/// glLinkProgram and glProgramBinary then fail.
pub(super) fn program_in_use(c: &GlContext, program: GLuint) -> bool {
    let uses = |index: u8| objects(index).iter().any(|o| o.used && o.active && o.program == program);
    !crate::REPORT_ES2 && (uses(c.index) || context::contexts_of(c.group, Some(c.index)).any(|other| uses(other.index)))
}

/// A link starts: the previous result is gone, whatever happens next.
pub(super) fn link_begin(group: u8, program: GLuint) {
    let p = prog(group, program);
    free_block(&mut p.rows);
    p.nrows = 0;
    free_block(&mut p.src);
    p.src_len = 0;
}

/// Scalar components of a GLSL type given by its GL token.
#[cfg(feature = "shaderc-online")]
fn type_components(t: GLenum) -> u32 {
    match t {
        GL_FLOAT | GL_INT | GL_UNSIGNED_INT => 1,
        GL_FLOAT_VEC2 | GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 => 2,
        GL_FLOAT_VEC3 | GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 => 3,
        GL_FLOAT_VEC4 | GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 | GL_FLOAT_MAT2 => 4,
        GL_FLOAT_MAT2x3 | GL_FLOAT_MAT3x2 => 6,
        GL_FLOAT_MAT2x4 | GL_FLOAT_MAT4x2 => 8,
        GL_FLOAT_MAT3 => 9,
        GL_FLOAT_MAT3x4 | GL_FLOAT_MAT4x3 => 12,
        GL_FLOAT_MAT4 => 16,
        _ => 0,
    }
}

/// `v[3]`: the name before the subscript and the index.
#[cfg(feature = "shaderc-online")]
fn split_element(name: &[u8]) -> Option<(&[u8], u32)> {
    let body = name.strip_suffix(b"]")?;
    let lb = body.iter().rposition(|&b| b == b'[')?;
    let digits = &body[lb + 1..];
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut v: u32 = 0;
    for d in digits {
        v = v.saturating_mul(10).saturating_add(u32::from(d - b'0'));
    }
    Some((&body[..lb], v))
}

/// Why a link of requested varyings failed, as the info log says it.
type Say<'a> = &'a mut dyn FnMut(core::fmt::Arguments);

/// Resolve the requested names (`req`) against the vertex shader's declared
/// outputs (ES 3.0 2.11.8) and keep the rows. `vs_src` is the vertex shader's
/// NUL-terminated source. Err: the log has been written.
pub(super) fn link_resolve(
    group: u8,
    program: GLuint,
    vs_src: *const c_char,
    req: &TfRequest,
    say: Say,
) -> Result<(), ()> {
    let p = prog(group, program);
    p.mode = req.mode;
    if req.count == 0 {
        return Ok(());
    }
    if req.names.is_empty() {
        say(format_args!("link error: out of memory for the transform feedback varyings"));
        return Err(());
    }
    resolve_rows(p, req.count as usize, req.names, vs_src, say)
}

#[cfg(not(feature = "shaderc-online"))]
fn resolve_rows(_p: &mut TfProg, _n: usize, _names: &[u8], _vs: *const c_char, say: Say) -> Result<(), ()> {
    say(format_args!(
        "link error: transform feedback varyings need the in-process shader compiler to find the vertex outputs, which this build does not have"
    ));
    Err(())
}

#[cfg(feature = "shaderc-online")]
fn resolve_rows(p: &mut TfProg, n: usize, names: &[u8], vs_src: *const c_char, say: Say) -> Result<(), ()> {
    use crate::shaderc::online::{sema::Stage, store};

    if vs_src.is_null() {
        say(format_args!("link error: the vertex shader's source is gone"));
        return Err(());
    }
    // SAFETY: the shader object's NUL-terminated copy of its source.
    let src = unsafe { core::slice::from_raw_parts(vs_src.cast::<u8>(), util::cstr_len(vs_src)) };
    let Ok(src) = core::str::from_utf8(src) else {
        say(format_args!("link error: the vertex shader's source is not text"));
        return Err(());
    };
    let none = TfRow { name: core::ptr::null(), name_len: 0, gl_type: 0, size: 0, comps: 0, first: 0, builtin: 0 };
    let mut rows = [none; MAX_ROWS];
    let mut count = 0usize;
    let mut failure: Option<()> = None;
    let ran = store::with_scratch(|a| {
        let Ok(text) = a.alloc_str(src) else {
            say(format_args!("link error: out of scratch memory for the transform feedback varyings"));
            failure = Some(());
            return;
        };
        let Ok(iface) = crate::shaderc::online::reflect::interface(a, Stage::Vertex, text) else {
            say(format_args!(
                "link error: the vertex shader does not compile again for its transform feedback varyings"
            ));
            failure = Some(());
            return;
        };
        let outs = iface.reflection.varyings;
        let mut rest = names;
        for _ in 0..n {
            let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            let name = &rest[..end];
            rest = rest.get(end + 1..).unwrap_or(&[]);
            let shown = core::str::from_utf8(name).unwrap_or("?");
            /* the whole name: it points into the request until the rows are
             * kept below */
            let Ok(name_len) = u32::try_from(name.len()) else {
                say(format_args!("link error: Transform feedback varying {shown} undeclared."));
                failure = Some(());
                return;
            };
            let mut row = TfRow { name: name.as_ptr(), name_len, gl_type: 0, size: 1, comps: 0, first: 0, builtin: 0 };
            match name {
                b"gl_Position" => (row.gl_type, row.comps, row.builtin) = (GL_FLOAT_VEC4, 4, 1),
                b"gl_PointSize" => (row.gl_type, row.comps, row.builtin) = (GL_FLOAT, 1, 2),
                _ => {
                    let whole = outs.iter().find(|v| v.name.as_bytes() == name);
                    let elem = split_element(name)
                        .and_then(|(base, k)| outs.iter().find(|v| v.name.as_bytes() == base).map(|v| (v, k)));
                    match (whole, elem) {
                        (Some(v), _) => {
                            row.gl_type = GLenum::from(v.gl_type);
                            row.comps = type_components(row.gl_type);
                            row.size = u32::from(v.count).max(1);
                        }
                        (None, Some((v, k))) => {
                            if k >= u32::from(v.count).max(1) {
                                say(format_args!(
                                    "link error: Transform feedback varying {shown}: element {k} is outside the array of {}.",
                                    v.count
                                ));
                                failure = Some(());
                                return;
                            }
                            row.gl_type = GLenum::from(v.gl_type);
                            row.comps = type_components(row.gl_type);
                            row.first = k;
                        }
                        (None, None) => {
                            say(format_args!("link error: Transform feedback varying {shown} undeclared."));
                            failure = Some(());
                            return;
                        }
                    }
                    if row.comps == 0 {
                        say(format_args!(
                            "link error: Transform feedback varying {shown} has a type that cannot be captured."
                        ));
                        failure = Some(());
                        return;
                    }
                }
            }
            /* the same variable and the same element twice (Mesa reads the
             * rule so that the elements of one array can be captured apart) */
            fn key(r: &TfRow) -> (u8, &[u8], u32, bool) {
                let name = r.name();
                let base = split_element(name).map_or(name, |(b, _)| b);
                (r.builtin, base, r.first, name.ends_with(b"]"))
            }
            if rows[..count].iter().any(|r| key(r) == key(&row)) {
                say(format_args!("link error: Transform feedback varying {shown} specified more than once."));
                failure = Some(());
                return;
            }
            rows[count] = row;
            count += 1;
        }
    });
    if ran.is_none() {
        say(format_args!("link error: the shader compiler is busy; cannot resolve the transform feedback varyings"));
        return Err(());
    }
    if failure.is_some() {
        return Err(());
    }
    /* the limits (ES 3.0 2.11.8) */
    if p.mode == GL_SEPARATE_ATTRIBS {
        if let Some(r) = rows[..count].iter().find(|r| r.components() > TF_MAX_SEPARATE_COMPONENTS) {
            say(format_args!(
                "link error: Transform feedback varying {} exceeds MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS.",
                core::str::from_utf8(r.name()).unwrap_or("?")
            ));
            return Err(());
        }
    } else if rows[..count].iter().map(TfRow::components).sum::<u32>() > TF_MAX_INTERLEAVED_COMPONENTS {
        say(format_args!("link error: The MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS limit has been exceeded."));
        return Err(());
    }
    /* one block: the rows, then their names, which the rows point at from
     * here on (the request may change before the next link) */
    let row_bytes = count * core::mem::size_of::<TfRow>();
    let name_bytes: usize = rows[..count].iter().map(|r| r.name().len()).sum();
    // SAFETY: a plain heap block, freed by `link_begin` / `program_reset`.
    let block = unsafe { util::malloc(row_bytes + name_bytes) } as *mut TfRow;
    if block.is_null() {
        say(format_args!("link error: out of memory for the transform feedback varyings"));
        return Err(());
    }
    // SAFETY: `block` holds `count` rows and then `name_bytes` bytes;
    // `rows` has `count` initialised rows whose names are live (`names`).
    unsafe {
        let mut at = block.cast::<u8>().add(row_bytes);
        for (i, r) in rows[..count].iter().enumerate() {
            let name = r.name();
            core::ptr::copy_nonoverlapping(name.as_ptr(), at, name.len());
            block.add(i).write(TfRow { name: at, ..*r });
            at = at.add(name.len());
        }
    }
    /* the source the capture lowers again (section 4.2) */
    // SAFETY: a plain heap block, freed by `link_begin` / `program_reset`.
    let text = unsafe { util::malloc(src.len().max(1)) } as *mut u8;
    if text.is_null() {
        // SAFETY: the row block taken just above.
        unsafe { util::free(block as *mut core::ffi::c_void) };
        say(format_args!("link error: out of memory for the transform feedback varyings"));
        return Err(());
    }
    // SAFETY: `text` holds `src.len()` bytes.
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), text, src.len()) };
    p.rows = block;
    p.nrows = count as u32;
    p.src = text;
    p.src_len = src.len() as u32;
    Ok(())
}

/// The rows a program's last link resolved and the buffer mode (zero rows
/// before any link or after a failed one).
pub(super) fn rows(group: u8, program: GLuint) -> (&'static [TfRow], GLenum) {
    let p = prog(group, program);
    let mode = if p.mode == GL_SEPARATE_ATTRIBS { GL_SEPARATE_ATTRIBS } else { GL_INTERLEAVED_ATTRIBS };
    if p.rows.is_null() || p.nrows == 0 {
        return (&[], mode);
    }
    // SAFETY: `rows` is a live block of `nrows` rows written by `resolve_rows`.
    (unsafe { core::slice::from_raw_parts(p.rows, p.nrows as usize) }, mode)
}

/// glGetProgramiv's transform feedback pnames. None for any other pname.
pub(super) fn program_query(group: u8, program: GLuint, pname: GLenum) -> Option<GLint> {
    let (rows, mode) = rows(group, program);
    match pname {
        GL_TRANSFORM_FEEDBACK_BUFFER_MODE => Some(mode as GLint),
        GL_TRANSFORM_FEEDBACK_VARYINGS => Some(rows.len() as GLint),
        GL_TRANSFORM_FEEDBACK_VARYING_MAX_LENGTH => {
            Some(rows.iter().map(|r| r.name().len() + 1).max().unwrap_or(0) as GLint)
        }
        _ => None,
    }
}

/// glGetTransformFeedbackVarying.
///
/// # Safety
/// The out pointers are null or valid for their element counts (any alignment).
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn get_varying(
    c: &mut GlContext,
    program: GLuint,
    index: GLuint,
    buf_size: GLsizei,
    length: *mut GLsizei,
    size: *mut GLsizei,
    type_: *mut GLenum,
    name: *mut GLchar,
) {
    const FUNC: &str = "glGetTransformFeedbackVarying";
    if c.program_ref(program).is_none() {
        let e = super::program::not_a_program(c, program);
        c.set_error(e, FUNC);
        return;
    }
    if buf_size < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let (rows, _) = rows(c.group, program);
    let Some(r) = rows.get(index as usize) else {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    };
    util::app_put(size, r.size as GLsizei);
    util::app_put(type_, r.gl_type);
    let n = if buf_size == 0 { 0 } else { r.name().len().min(buf_size as usize - 1) };
    util::app_put(length, n as GLsizei);
    if !name.is_null() && buf_size != 0 {
        for (i, b) in r.name()[..n].iter().enumerate() {
            util::app_set(name, i, *b as GLchar);
        }
        util::app_set(name, n, 0);
    }
}

/* ------------------------------------------------------------ begin and end */

/// Bytes one vertex takes in binding `i` for the program's rows.
fn stride(rows: &[TfRow], mode: GLenum, i: usize) -> u32 {
    if mode == GL_SEPARATE_ATTRIBS {
        rows.get(i).map_or(0, |r| r.components() * 4)
    } else if i == 0 {
        rows.iter().map(|r| r.components() * 4).sum()
    } else {
        0
    }
}

/// glBeginTransformFeedback (ES 3.0 2.15.2). The primitive mode first (as
/// this library always did), then the object, program and bindings.
pub(super) fn begin(c: &mut GlContext, mode: GLenum) {
    const FUNC: &str = "glBeginTransformFeedback";
    if !matches!(mode, GL_POINTS | GL_LINES | GL_TRIANGLES) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if current(c).active {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let program = c.cur_program;
    if program == 0 || !c.program_ref(program).is_some_and(|p| p.linked) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let (rows, buffer_mode) = rows(c.group, program);
    if rows.is_empty() {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let needed = if buffer_mode == GL_SEPARATE_ATTRIBS { rows.len() } else { 1 };
    let o = current(c);
    if o.bind[..needed].iter().any(|b| b.buffer == 0) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    o.active = true;
    o.paused = false;
    o.prim_mode = mode;
    o.program = program;
    o.written = [0; BINDINGS];
}

/// glEndTransformFeedback.
pub(super) fn end(c: &mut GlContext) {
    let o = current(c);
    if !o.active {
        c.set_error(GL_INVALID_OPERATION, "glEndTransformFeedback");
        return;
    }
    o.active = false;
    o.paused = false;
}

/// glPauseTransformFeedback.
pub(super) fn pause(c: &mut GlContext) {
    let o = current(c);
    if !o.active || o.paused {
        c.set_error(GL_INVALID_OPERATION, "glPauseTransformFeedback");
        return;
    }
    o.paused = true;
}

/// glResumeTransformFeedback: the program must still be the one Begin saw.
pub(super) fn resume(c: &mut GlContext) {
    const FUNC: &str = "glResumeTransformFeedback";
    let o = current(c);
    if !o.active || !o.paused || c.cur_program != o.program {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    o.paused = false;
}

/* -------------------------------------------------------------------- draws */

/// Whether a draw mode feeds the primitive type Begin named (ES 3.0 2.15.2).
fn mode_matches(prim_mode: GLenum, draw: GLenum) -> bool {
    match prim_mode {
        GL_POINTS => draw == GL_POINTS,
        GL_LINES => matches!(draw, GL_LINES | GL_LINE_LOOP | GL_LINE_STRIP),
        _ => matches!(draw, GL_TRIANGLES | GL_TRIANGLE_STRIP | GL_TRIANGLE_FAN),
    }
}

/// Vertices a draw of `count` vertices in `mode` captures, per instance:
/// the primitives it assembles times the vertices of Begin's primitive type.
pub(super) fn captured_vertices(mode: GLenum, count: u32) -> u64 {
    let (prims, per) = match mode {
        GL_POINTS => (count, 1),
        GL_LINES => (count / 2, 2),
        GL_LINE_STRIP => (count.saturating_sub(1), 2),
        GL_LINE_LOOP => (if count >= 2 { count } else { 0 }, 2),
        GL_TRIANGLES => (count / 3, 3),
        _ => (count.saturating_sub(2), 3),
    };
    u64::from(prims) * per
}

/// Whether the capture of `instances` instances of a `count`-vertex draw in
/// `mode` fits every buffer the program writes (ES 3.0 2.15.2: "the
/// transform feedback buffers ... do not have enough space" is
/// GL_INVALID_OPERATION, and nothing is captured or drawn). True when
/// nothing is being captured. Sets the error and logs which binding is short.
pub(super) fn fits(c: &mut GlContext, mode: GLenum, count: GLsizei, instances: u32, func: &str) -> bool {
    if !capturing(c) {
        return true;
    }
    let o = *current(c);
    let (rows, buffer_mode) = rows(c.group, o.program);
    let vertices = captured_vertices(mode, count.max(0) as u32) * u64::from(instances.max(1));
    let used = if buffer_mode == GL_SEPARATE_ATTRIBS { rows.len() } else { 1 };
    for i in 0..used {
        let b = o.bind[i];
        /* a range is cut to the buffer as it is now (it may have been
         * respecified smaller since the bind), as Mesa's
         * compute_transform_feedback_buffer_sizes cuts it */
        let left = buffer_size(c, b.buffer) - b.offset as i64;
        let avail = if b.size > 0 { left.min(b.size as i64) } else { left };
        let need = vertices as i64 * i64::from(stride(rows, buffer_mode, i)) + i64::from(o.written[i]);
        if need > avail {
            glog!(
                "{func}: transform feedback buffer {i} is too small for the draw ({need} bytes needed, {avail} bound)"
            );
            c.set_error(GL_INVALID_OPERATION, func);
            return false;
        }
    }
    true
}

/// The rules every draw meets while capture is on (ES 3.0 2.15.2, 2.8.3),
/// then the capture itself: an indexed draw, a mode that does not match
/// Begin's primitive, a bound buffer that is mapped, and a capture that
/// does not fit the buffers are GL_INVALID_OPERATION. A draw that passes is
/// captured here (`tf_capture.rs`), the bytes written and the primitives
/// counted, before the caller draws it (or, under rasterizer discard, does
/// not). Returns whether the draw may go on.
pub(super) fn pre_draw(
    c: &mut GlContext,
    mode: GLenum,
    indexed: bool,
    first: GLint,
    count: GLsizei,
    instances: u32,
    func: &str,
) -> bool {
    if !capturing(c) {
        return true;
    }
    let o = *current(c);
    if indexed {
        c.set_error(GL_INVALID_OPERATION, func);
        return false;
    }
    if !mode_matches(o.prim_mode, mode) {
        c.set_error(GL_INVALID_OPERATION, func);
        return false;
    }
    let (rows, buffer_mode) = rows(c.group, o.program);
    let used = if buffer_mode == GL_SEPARATE_ATTRIBS { rows.len() } else { 1 };
    /* ES 3.0 2.10.3: a buffer a command writes may not be mapped */
    let mapped = |c: &GlContext, slot: GLuint| c.buffer_ref(slot).is_some_and(|b| !b.mapped.is_null());
    if o.bind[..used].iter().any(|b| mapped(c, b.buffer)) {
        glog!("{func}: a transform feedback buffer is mapped");
        c.set_error(GL_INVALID_OPERATION, func);
        return false;
    }
    if !fits(c, mode, count, instances, func) {
        return false;
    }
    if count <= 0 || first < 0 {
        return true; /* nothing to capture; the caller's own checks run */
    }
    capture(c, mode, first as u32, count as u32, instances.max(1), func)
}

/// Capture one draw into the bound buffers (`tf_capture.rs`) and account
/// for it: each binding's `written` advances by what the draw wrote, the
/// active PRIMITIVES_WRITTEN query counts its primitives. False, with
/// GL_INVALID_OPERATION and the reason in the log, when the vertex shader
/// cannot be evaluated: nothing is then counted or drawn.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
fn capture(c: &mut GlContext, mode: GLenum, first: u32, count: u32, instances: u32, func: &str) -> bool {
    let o = *current(c);
    let (rows, buffer_mode) = rows(c.group, o.program);
    let p = prog(c.group, o.program);
    if p.src.is_null() {
        glog!("{func}: transform feedback capture: the vertex shader's source was not kept at link");
        c.set_error(GL_INVALID_OPERATION, func);
        return false;
    }
    // SAFETY: the heap block `link_resolve` copied the source into, `src_len` bytes.
    let src = unsafe { core::slice::from_raw_parts(p.src, p.src_len as usize) };
    let used = if buffer_mode == GL_SEPARATE_ATTRIBS { rows.len() } else { 1 };
    let mut targets = [super::tf_capture::Target::NONE; BINDINGS];
    for (i, t) in targets.iter_mut().enumerate().take(used) {
        let b = o.bind[i];
        *t = super::tf_capture::Target {
            slot: b.buffer,
            at: b.offset as usize + o.written[i] as usize,
            stride: stride(rows, buffer_mode, i),
        };
    }
    let draw = super::tf_capture::Draw {
        program: o.program,
        mode,
        first,
        count,
        instances,
        first_instance: super::draw::draw_instance_id(),
    };
    match super::tf_capture::capture(c, rows, buffer_mode == GL_SEPARATE_ATTRIBS, src, &targets[..used], &draw) {
        Ok(prims) => {
            let vertices = captured_vertices(mode, count) * u64::from(instances);
            let o = current(c);
            for i in 0..used {
                o.written[i] += (vertices * u64::from(targets[i].stride)) as u32;
            }
            super::es3::add_primitives_written(c, prims);
            true
        }
        Err(why) => {
            glog!("{func}: transform feedback capture: {why}");
            c.set_error(why.error(), func);
            false
        }
    }
}

/// Without the evaluator no program can have linked varyings
/// (`resolve_rows` refuses them), so no draw gets here; refused all the same.
#[cfg(not(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2")))))]
fn capture(c: &mut GlContext, _mode: GLenum, _first: u32, _count: u32, _instances: u32, func: &str) -> bool {
    glog!("{func}: transform feedback capture needs the in-process shader compiler");
    c.set_error(GL_INVALID_OPERATION, func);
    false
}
