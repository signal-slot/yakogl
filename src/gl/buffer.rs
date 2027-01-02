// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex/index buffer objects (VBO/IBO).
//!
//! Each GL buffer is backed by one GPU-resident allocation (the OSAL's
//! gpu_alloc). glBufferData (re)sizes it and copies the initial data in;
//! glBufferSubData updates a sub-range. The GPU allocation is the store; a
//! buffer that is written while a kick still reads it also has a cached copy
//! of its bytes on the C heap, so that no write reads the store back
//! ("Cached copies" below).
#![allow(non_snake_case)]

use core::cmp::Reverse;
use core::ffi::c_void;
use core::fmt::Write as _;

use super::buffer_table::{self, MAX_BUFFER_NAMES};
use super::consts::*;
use super::context::{self, gl_trace, heap_data, GlBuffer, GlContext};
use super::names::{self, Kind};
use super::types::*;
use crate::backend;
use crate::draw_steps::{self, Step};
use crate::kick_order;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::{self, FmtBuf, Global};

/// One recorded binding event. op: 1 bind elem, 2 delete, 3 bind vao, 4 bind array.
#[derive(Clone, Copy)]
struct BindHistEntry {
    op: u8,
    h: u32,
}

const BIND_HIST_LEN: usize = 48;

/// File-level state: the binding history ring and the "out of names" latch.
struct BufferState {
    hist: [BindHistEntry; BIND_HIST_LEN],
    hist_n: u32,
    /// glGenBuffers has already reported running out of names.
    warned: bool,
}

static STATE: Global<BufferState> = Global::zeroed();

/// The record of buffer slot `i`, which this call found live (a binding's
/// lookup) or made (glGenBuffers, glBindBuffer). Such a slot always has a
/// record (`buffer_table::record`), so a miss is a bug in this file and
/// panics, as an index past the end of the old fixed table did.
fn rec(c: &GlContext, i: usize) -> &'static mut GlBuffer {
    buffer_table::record(c.group, i as GLuint).expect("a buffer slot found live in this call has a record")
}

/// Resolve a buffer *target* enum to the currently bound buffer handle.
fn binding_for_target(c: &mut GlContext, target: GLenum) -> Option<&mut GLuint> {
    match target {
        GL_ARRAY_BUFFER => Some(&mut c.bound_array_buffer),
        GL_ELEMENT_ARRAY_BUFFER => Some(&mut c.bound_element_buffer),
        /* ES 2.0 2.9 names only the two targets above */
        _ if crate::REPORT_ES2 => None,
        GL_PIXEL_PACK_BUFFER => Some(&mut c.bound_pixel_pack_buffer),
        GL_PIXEL_UNPACK_BUFFER => Some(&mut c.bound_pixel_unpack_buffer),
        GL_COPY_READ_BUFFER => Some(&mut c.bound_copy_read_buffer),
        GL_COPY_WRITE_BUFFER => Some(&mut c.bound_copy_write_buffer),
        GL_UNIFORM_BUFFER => Some(&mut c.bound_uniform_buffer),
        GL_TRANSFORM_FEEDBACK_BUFFER => Some(&mut c.bound_transform_feedback_buffer),
        _ => None,
    }
}

/// Every buffer binding point of a context, for the unbind glDeleteBuffers
/// owes a deleted name (ES 3.0 2.9).
fn all_bindings(c: &mut GlContext) -> [&mut GLuint; 8] {
    [
        &mut c.bound_array_buffer,
        &mut c.bound_element_buffer,
        &mut c.bound_pixel_pack_buffer,
        &mut c.bound_pixel_unpack_buffer,
        &mut c.bound_copy_read_buffer,
        &mut c.bound_copy_write_buffer,
        &mut c.bound_uniform_buffer,
        &mut c.bound_transform_feedback_buffer,
    ]
}

/// Is buffer slot `h` on a binding point of context `c`, indexed
/// uniform-buffer points included? The vertex array and transform feedback
/// objects are `vao.rs`'s and `tf.rs`'s.
pub(super) fn binds(c: &GlContext, h: GLuint) -> bool {
    [
        c.bound_array_buffer,
        c.bound_element_buffer,
        c.bound_pixel_pack_buffer,
        c.bound_pixel_unpack_buffer,
        c.bound_copy_read_buffer,
        c.bound_copy_write_buffer,
        c.bound_uniform_buffer,
        c.bound_transform_feedback_buffer,
    ]
    .contains(&h)
        || context::uniform_buffers(c).iter().any(|u| u.buffer == h)
}

/// The binding points of `c` that have buffer slot `from` have slot `to`, or
/// nothing when `to` is 0 (`tf::orphan_moved`).
pub(super) fn bindings_moved(c: &mut GlContext, from: GLuint, to: GLuint) {
    for bind in all_bindings(c).into_iter().filter(|b| **b == from) {
        *bind = to;
    }
    for u in context::uniform_buffers(c).iter_mut().filter(|u| u.buffer == from) {
        *u = if to == 0 { context::UboBinding::default() } else { context::UboBinding { buffer: to, ..*u } };
    }
}

/// The table index of the buffer bound to `target`: `Err(())` for a target
/// that is not a buffer target, `Ok(None)` when nothing (or a stale name) is
/// bound.
fn bound_buffer_for_target(c: &mut GlContext, target: GLenum) -> Result<Option<usize>, ()> {
    let h = *binding_for_target(c, target).ok_or(())?;
    Ok(c.buffer_ref(h).map(|_| h as usize))
}

/// Copy CPU data into a GPU allocation (CPU-mapped or via the OSAL bulk path),
/// then flush so the GPU sees it.
///
/// # Safety
/// `src` must be valid for `n` bytes and `off + n` must lie inside `mem`.
unsafe fn upload(mem: &mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    if !mem.cpu.is_null() {
        let dst = (mem.cpu as *mut u8).add(off);
        core::ptr::copy_nonoverlapping(src as *const u8, dst, n);
        osal::cache_flush(dst as *mut c_void, n);
        return 0;
    }
    match osal::ops().and_then(|o| o.gpu_write) {
        Some(f) => f(mem, off, src, n),
        None => -1,
    }
}

/// Fill a fresh allocation with zero (CPU-mapped or through the OSAL), so
/// that whatever the pool held before does not reach the application or the
/// GPU. GL leaves the contents of glBufferData(NULL) undefined, but the
/// Zephyr and bare-metal pools are not zeroed and a mapped buffer hands the
/// pages straight to the application. The cost is one memset (or one
/// gpu_write) of the allocation per *new* allocation; storage that is reused
/// keeps its bytes, and data passed to glBufferData overwrites them anyway.
///
/// The whole allocation is cleared, not just the object's size: an allocator
/// that rounds up would otherwise leave the previous user's bytes in the
/// tail (the C clears `out->size` too).
fn clear_storage(mem: &mut OsalGpuMem) -> i32 {
    let n = mem.size;

    if !mem.cpu.is_null() {
        // SAFETY: `n` is the size of the allocation `mem` describes.
        unsafe {
            core::ptr::write_bytes(mem.cpu as *mut u8, 0, n);
            osal::cache_flush(mem.cpu, n);
        }
        return 0;
    }
    let Some(f) = osal::ops().and_then(|o| o.gpu_write) else {
        return -1;
    };
    let zero = [0u8; 256];
    let mut off = 0usize;
    while off < n {
        let k = (n - off).min(zero.len());
        // SAFETY: `mem` is a live allocation of at least `n` bytes.
        if unsafe { f(mem, off, zero.as_ptr() as *const c_void, k) } != 0 {
            return -1;
        }
        off += k;
    }
    0
}

/// End buffer `i`'s mapping, if it has one: what glUnmapBuffer does, and
/// glBufferData to a mapped buffer (ES 3.0 2.10.2) and glDeleteBuffers.
fn unmap_buffer(c: &mut GlContext, i: usize) {
    let b = rec(c, i);
    if b.mapped.is_null() {
        return;
    }
    if b.map_access & GL_MAP_WRITE_BIT != 0 && b.map_access & GL_MAP_FLUSH_EXPLICIT_BIT == 0 {
        publish_mapped(c, i, 0, b.map_len as usize);
    }
    let b = rec(c, i);
    b.mapped = core::ptr::null_mut();
    b.map_off = 0;
    b.map_len = 0;
    b.map_access = 0;
}

/// Bytes `[lo, hi)` of buffer `i`'s write mapping (offsets from the start of
/// the mapping) reach the GPU: a flush when the mapping is the storage
/// itself, a copy into the storage when it is the buffer's cached copy.
fn publish_mapped(c: &mut GlContext, i: usize, lo: usize, hi: usize) {
    let (group, h) = (c.group, i as GLuint);
    let Some(copy) = cached_copy(group, h) else {
        // SAFETY: the range lies inside the buffer's live CPU mapping.
        unsafe { osal::cache_flush((rec(c, i).mapped as *mut u8).add(lo) as *mut c_void, hi - lo) };
        return;
    };
    /* An ES 2.0 report draws from a mapped buffer (`draw_reads_a_mapped_buffer`),
     * so a kick may read the storage again. When the move fails (no memory)
     * the bytes land in place, as a write through a mapped storage does. */
    let _ = detach_from_pending_kick(c, i);
    let off = rec(c, i).map_off as usize;
    note_write(group, h, off + lo, off + hi);
    // SAFETY: the copy and the CPU-mapped storage both hold the whole
    // buffer, which the mapping lies inside.
    unsafe { carry(Source::copy(copy), &rec(c, i).mem, off + lo, off + hi) };
}

/// Move buffer `i` to other pages holding its bytes when a kick that has
/// not completed still reads its storage (copy on write), so that a CPU
/// write that follows reaches only the new pages: the kick keeps the bytes
/// it was recorded with. The pages are a retired storage of the buffer whose
/// kicks are done, which needs only the ranges written since it was retired
/// (`take_retired`), else fresh pages holding a copy of every byte. The old
/// storage is retired for a later write (or, without a CPU view, released
/// once its kicks are done: deferred free). The bytes come from the buffer's
/// cached copy (`carry_source`), not from the old storage. False when the copy could not be
/// made (no memory, or no way to carry the contents over); the buffer then
/// keeps its storage.
fn detach_from_pending_kick(c: &mut GlContext, i: usize) -> bool {
    let kick = rec(c, i).last_use;
    if !backend::kick_pending(kick) {
        return true;
    }
    let (group, h) = (c.group, i as GLuint);
    let bytes = rec(c, i).size as usize;

    if !rec(c, i).mem.cpu.is_null() {
        if let Some((next, dirty)) = take_retired(group, h, bytes) {
            let from = carry_source(c, i);
            let b = rec(c, i);
            // SAFETY: the source and `next` are live, distinct, CPU mapped and
            // hold at least `bytes`; the dirty ranges lie inside the buffer.
            unsafe { carry_dirty(from, &next, &dirty, 0, 0) };
            retire(group, h, kick, &mut b.mem);
            b.mem = next;
            b.last_use = 0;
            return true;
        }
    }
    let mut fresh = OsalGpuMem::ZERO;
    if osal::gpu_alloc(heap_data(), bytes, OSAL_MEM_DATA, &mut fresh) != 0 {
        return false;
    }
    let from = (!rec(c, i).mem.cpu.is_null() && !fresh.cpu.is_null()).then(|| carry_source(c, i));
    let b = rec(c, i);
    let bounce = osal::ops().and_then(|o| o.gpu_read.zip(o.gpu_write));
    let mut rc = 0;
    if let Some(from) = from {
        /* the carried bytes reach the GPU only with carry's flush: the write
         * that follows publishes its own range, this one the rest */
        // SAFETY: the source and `fresh` are live, distinct, CPU mapped and
        // hold at least `bytes`.
        unsafe { carry(from, &fresh, 0, bytes) };
    } else if let Some((gpu_read, gpu_write)) = bounce {
        /* platforms without a CPU view: bounce through the stack in chunks */
        let mut tmp = [0u8; 512];
        let mut o = 0usize;

        while o < bytes {
            let n = (bytes - o).min(tmp.len());

            // SAFETY: `tmp` holds `n` bytes; `o + n` lies inside both allocations.
            unsafe {
                rc |= gpu_read(&mut b.mem, o, tmp.as_mut_ptr() as *mut c_void, n);
                rc |= gpu_write(&mut fresh, o, tmp.as_ptr() as *const c_void, n);
            }
            o += n;
        }
    } else {
        rc = -1; /* no way to carry the contents over */
    }
    if rc != 0 {
        /* the copy failed: keep the old storage (the kick in flight
         * still reads it) and report, rather than moving the buffer to
         * pages holding garbage */
        osal::gpu_free(&mut fresh);
        return false;
    }
    if from.is_some() {
        retire(group, h, kick, &mut b.mem); /* for the next write while busy */
    } else {
        osal::gpu_free(&mut b.mem); /* deferred until the kicks are done */
    }
    b.mem = fresh;
    b.last_use = 0;
    true
}

/// Application arrays of GLuint carry no alignment guarantee: the names are
/// read and written one by one, unaligned.
///
/// # Safety
/// `p` must be valid for reading `i + 1` GLuints.
unsafe fn name_at(p: *const GLuint, i: usize) -> GLuint {
    p.wrapping_add(i).read_unaligned()
}

/// glBufferData's `usage` hints (ES 2.0's three plus the ES 3.0 six). They
/// are recorded for the query and otherwise ignored: the store is always
/// GPU-resident.
fn is_buffer_usage(usage: GLenum) -> bool {
    if crate::REPORT_ES2 {
        return matches!(usage, GL_STREAM_DRAW | GL_STATIC_DRAW | GL_DYNAMIC_DRAW);
    }
    matches!(
        usage,
        GL_STREAM_DRAW
            | GL_STATIC_DRAW
            | GL_DYNAMIC_DRAW
            | GL_STREAM_READ
            | GL_STREAM_COPY
            | GL_STATIC_READ
            | GL_STATIC_COPY
            | GL_DYNAMIC_READ
            | GL_DYNAMIC_COPY
    )
}

/* --------------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn glGenBuffers(n: GLsizei, buffers: *mut GLuint) {
    gl_trace!(glGenBuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glGenBuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if buffers.is_null() {
        return;
    }
    let n = n as usize;
    let mut made = 0usize;
    while made < n {
        /* the lowest free slot; the name is reserved, the storage comes
         * with the first glBufferData. A slot past GlObjects::buffers may
         * need its heap chunk first (buffer_table::create). */
        let Some(h) = buffer_table::lowest_free(c.group) else { break };
        if buffer_table::create(c.group, h).is_none() {
            break;
        }
        // SAFETY: the application passes room for `n` names (n >= 0
        // checked above); written unaligned (see name_at).
        buffers.wrapping_add(made).write_unaligned(h);
        made += 1;
    }
    /* Out of names, or no heap for the next chunk: the rest are 0. A
     * client binding name 0 then draws from client memory it does not have
     * (Qt: indexed draws with buffer offsets), so say so once and report
     * an error. */
    if made < n {
        // SAFETY: single-threaded by contract; the only reference to STATE here.
        let st = STATE.get();
        if !st.warned && osal::ops().is_some_and(|o| o.log.is_some()) {
            st.warned = true;
            glog!("glGenBuffers: out of buffer names ({} names, or no heap for more)", MAX_BUFFER_NAMES);
        }
        c.set_error(GL_OUT_OF_MEMORY, "glGenBuffers");
    }
    for i in made..n {
        // SAFETY: as above.
        buffers.wrapping_add(i).write_unaligned(0);
    }
}

/* Debug: the last binding-related calls (ELEMENT_ARRAY_BUFFER binds, buffer
 * deletes, VAO binds), dumped by glDrawElements when it finds no element
 * buffer bound for what looks like a buffer offset. */

/// Bring-up debug: record a buffer bind/delete event (op 1 = bind element, 2 = delete, 3 = bind VAO, 4 = bind other).
pub fn debug_bind_hist(op: i32, h: u32) {
    // SAFETY: single-threaded by contract; no other reference to STATE is live.
    let st = unsafe { STATE.get() };
    st.hist[st.hist_n as usize % BIND_HIST_LEN] = BindHistEntry { op: op as u8, h };
    st.hist_n = st.hist_n.wrapping_add(1);
}

pub fn debug_dump_bind_hist() {
    const NAMES: [&str; 5] = ["?", "bind-elem", "delete", "bind-vao", "bind-array"];

    if osal::ops().is_none_or(|o| o.log.is_none()) {
        return;
    }
    // SAFETY: single-threaded by contract; no other reference to STATE is live.
    let st = unsafe { STATE.get() };
    let mut line = FmtBuf::<160>::new();
    let start = st.hist_n.saturating_sub(BIND_HIST_LEN as u32);
    for i in start..st.hist_n {
        let e = &st.hist[i as usize % BIND_HIST_LEN];
        let _ = write!(line, " {}:{}", NAMES[if e.op < 5 { e.op as usize } else { 0 }], e.h);
        if line.as_bytes().len() > 120 {
            glog!("  hist:{}", crate::util::Bytes(line.as_bytes()));
            line = FmtBuf::new();
        }
    }
    if !line.as_bytes().is_empty() {
        glog!("  hist:{}", crate::util::Bytes(line.as_bytes()));
    }
}

#[no_mangle]
pub extern "C" fn gl_debug_bind_hist(op: i32, h: u32) {
    debug_bind_hist(op, h);
}

#[no_mangle]
pub extern "C" fn gl_debug_dump_bind_hist() {
    debug_dump_bind_hist();
}

#[no_mangle]
pub unsafe extern "C" fn glBindBuffer(target: GLenum, buffer: GLuint) {
    gl_trace!(glBindBuffer);
    let Some(c) = context::current() else { return };
    if binding_for_target(c, target).is_none() {
        c.set_error(GL_INVALID_ENUM, "glBindBuffer");
        return;
    }
    debug_bind_hist(if target == GL_ELEMENT_ARRAY_BUFFER { 1 } else { 4 }, buffer);

    /* the slot the name lives in; a name past the pool borrows one */
    let group = c.group;
    let Some(buffer) = names::bind_slot(c, Kind::Buffer, buffer, |s| buffer_table::free_at_hand(group, s as GLuint))
    else {
        c.set_error(GL_OUT_OF_MEMORY, "glBindBuffer");
        return;
    };
    if super::tf::is_orphan(c, buffer) {
        move_orphan(c, buffer);
    }
    if buffer != 0 {
        /* first bind creates the name; a slot past GlObjects::buffers may
         * need its heap chunk first */
        let b = match buffer_table::live(group, buffer) {
            Some(b) => b,
            None => match buffer_table::create(group, buffer) {
                Some(b) => b,
                None => {
                    c.set_error(GL_OUT_OF_MEMORY, "glBindBuffer");
                    return;
                }
            },
        };
        b.target = target;
    }
    if let Some(bind) = binding_for_target(c, target) {
        let old = core::mem::replace(bind, buffer);
        /* a buffer deleted in another context of the group, or (the element
         * array binding is the bound vertex array object's) while that
         * object was not bound: freed now if only this binding held it */
        super::tf::release_slot(c, old);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBufferData(target: GLenum, size: GLsizeiptr, data: *const c_void, usage: GLenum) {
    gl_trace!(glBufferData);
    let Some(c) = context::current() else { return };
    let _step = draw_steps::Call::start(Step::GlBufferData);
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, "glBufferData");
        return;
    };
    if !is_buffer_usage(usage) {
        c.set_error(GL_INVALID_ENUM, "glBufferData");
        return;
    }
    if size < 0 {
        c.set_error(GL_INVALID_VALUE, "glBufferData");
        return;
    }

    let Some(i) = bound else {
        c.set_error(GL_INVALID_OPERATION, "glBufferData"); /* no buffer bound */
        return;
    };
    let b = rec(c, i);
    b.usage = usage; /* the usage is a hint; kept for the query */
    unmap_buffer(c, i); /* ES 3.0 2.10.2: the store goes, so does the mapping */
    release_retired(c.group, Some(i as GLuint)); /* and the old stores and the copy kept for writes */
    let b = rec(c, i);

    /* (Re)allocate GPU storage if the existing allocation can't hold `size`,
     * or if a kick that has not completed may still read it (the frame being
     * recorded, or one in flight): the old storage is released once those
     * kicks are done (deferred free), the new data goes into fresh pages. */
    let mut fresh = false;
    if b.mem.size < size as usize || b.mem.impl_.is_null() || backend::kick_pending(b.last_use) {
        if !b.mem.impl_.is_null() {
            osal::gpu_free(&mut b.mem);
        }
        b.mem = OsalGpuMem::ZERO;
        b.last_use = 0; /* no kick reads what comes next */
        if size > 0 && osal::gpu_alloc(heap_data(), size as usize, OSAL_MEM_DATA, &mut b.mem) != 0 {
            b.size = 0;
            c.set_error(GL_OUT_OF_MEMORY, "glBufferData");
            return;
        }
        fresh = !b.mem.impl_.is_null();
    }
    b.size = size;

    let rc = if !data.is_null() && size > 0 && !b.mem.impl_.is_null() {
        // SAFETY: the application passes `size` bytes at `data`; the allocation holds at least `size`.
        unsafe { upload(&mut b.mem, 0, data, size as usize) }
    } else if fresh {
        /* no data: the fresh pages must not show what the pool held */
        clear_storage(&mut b.mem)
    } else {
        0
    };
    if rc != 0 {
        /* the store could not be filled: leave no buffer rather than one
         * holding stale bytes the application never wrote */
        osal::gpu_free(&mut b.mem);
        b.mem = OsalGpuMem::ZERO;
        b.size = 0;
        c.set_error(GL_OUT_OF_MEMORY, "glBufferData");
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBufferSubData(target: GLenum, offset: GLintptr, size: GLsizeiptr, data: *const c_void) {
    gl_trace!(glBufferSubData);
    let Some(c) = context::current() else { return };
    let _step = draw_steps::Call::start(Step::GlBufferData);
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, "glBufferSubData");
        return;
    };
    if offset < 0 || size < 0 {
        c.set_error(GL_INVALID_VALUE, "glBufferSubData");
        return;
    }

    /* ES 3.0 2.10.2: not on a mapped buffer */
    let Some(i) = bound.filter(|&i| !rec(c, i).mem.impl_.is_null() && rec(c, i).mapped.is_null()) else {
        c.set_error(GL_INVALID_OPERATION, "glBufferSubData");
        return;
    };
    /* range check without the sum (offset + size can wrap) */
    if offset > rec(c, i).size || size > rec(c, i).size - offset {
        c.set_error(GL_INVALID_VALUE, "glBufferSubData");
        return;
    }
    if data.is_null() || size == 0 {
        return;
    }
    if !writable(c, i, "glBufferSubData") {
        return;
    }
    // SAFETY: the application passes `size` bytes at `data`; offset + size <= the buffer's size (checked above).
    if store_at(c, i, offset as usize, data, size as usize) != 0 {
        c.set_error(GL_OUT_OF_MEMORY, "glBufferSubData");
    }
}

/// Write `n` bytes at `src` into buffer slot `i` at byte `off`: its storage,
/// flushed for the GPU, its cached copy when it has one, and the lists that
/// follow every write (`note_write`). Non-zero when the OSAL could not write.
///
/// # Safety
/// `src` must be valid for `n` bytes and `off + n` lie inside the buffer; the
/// storage must be [`writable`].
unsafe fn store_at(c: &mut GlContext, i: usize, off: usize, src: *const c_void, n: usize) -> i32 {
    let (group, h) = (c.group, i as GLuint);
    note_write(group, h, off, off + n);
    if let Some(copy) = cached_copy(group, h) {
        core::ptr::copy_nonoverlapping(src as *const u8, copy.add(off), n);
    }
    upload(&mut rec(c, i).mem, off, src, n)
}

/// Make buffer slot `i`'s storage safe for the CPU to write: when a kick
/// still pending reads it, the contents move to fresh storage (copy on
/// write, `detach_from_pending_kick`). False, with GL_OUT_OF_MEMORY on
/// `func`, when that copy cannot be made; the buffer is then unchanged.
/// glBufferSubData and the transform-feedback capture (`tf_capture.rs`)
/// write through it.
pub(super) fn writable(c: &mut GlContext, i: usize, func: &str) -> bool {
    if detach_from_pending_kick(c, i) {
        return true;
    }
    c.set_error(GL_OUT_OF_MEMORY, func);
    false
}

/// Copy `src` into buffer slot `i` at byte `off` (CPU-mapped or through the
/// OSAL) and flush it for the GPU; the caller checked the range and made the
/// storage [`writable`]. False when the OSAL could not write.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
pub(super) fn write_at(c: &mut GlContext, i: usize, off: usize, src: &[u8]) -> bool {
    // SAFETY: `src` is a live slice; the caller keeps off + len inside the buffer.
    unsafe { store_at(c, i, off, src.as_ptr() as *const c_void, src.len()) == 0 }
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteBuffers(n: GLsizei, buffers: *const GLuint) {
    gl_trace!(glDeleteBuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glDeleteBuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if buffers.is_null() {
        return;
    }
    for i in 0..n as usize {
        // SAFETY: the application passes `n` names (n >= 0 checked above).
        let Some(h) = names::slot_of(c, Kind::Buffer, name_at(buffers, i)) else {
            continue;
        };
        if c.buffer(h).is_none() {
            continue;
        }
        /* Deleted already, and held: the name is gone for the whole group, so
         * this names nothing and takes no binding from a context that holds
         * the object. */
        if super::tf::is_orphan(c, h) && super::tf::group_is_shared(c) {
            continue;
        }
        /* Unbind from every binding point (ES 3.0 2.9: deleting a buffer
         * reverts each binding it holds to zero). Missing the ES 3.0 points
         * left a deleted name bound to PIXEL_UNPACK_BUFFER, and the next
         * pixel transfer resolved its offset against a buffer that no
         * longer existed. */
        for bind in all_bindings(c) {
            if *bind == h {
                *bind = 0;
            }
        }
        /* ES 2.0.25 2.9: "If a buffer object is deleted while it is bound,
         * all bindings to that object in the current context ... are reset
         * to zero", and a vertex array's buffer binding
         * (VERTEX_ATTRIB_ARRAY_BUFFER_BINDING) is one of them. `c.attribs`
         * is the bound vertex array object's live state (vao.rs), so this
         * covers the default VAO and a bound one; ES 3.0 D.1.2 leaves the
         * attachments of an unbound VAO alone. Before, the attribute kept
         * the deleted slot: the next draw failed, and after glGenBuffers
         * reused the slot it read an unrelated buffer. */
        for a in c.attribs.iter_mut() {
            if a.buffer == h {
                a.buffer = 0;
            }
        }
        /* The indexed points too (a uniform block would otherwise read a
         * buffer that no longer exists). */
        for u in super::context::uniform_buffers(c).iter_mut() {
            if u.buffer == h {
                *u = super::context::UboBinding::default();
            }
        }
        debug_bind_hist(2, h);
        names::forget(c, Kind::Buffer, h);
        /* A transform feedback object or a vertex array object that is not
         * current keeps its reference, and so does another context of the
         * share group (ES 3.0 D.1.2): the name is gone, the storage lives on
         * until the last of them lets go (`tf::release_slot` ->
         * `free_orphan`). */
        if super::tf::on_buffer_delete(c, h) {
            /* no name is left to unmap it by: what was written through the
             * mapping belongs to the storage the holder keeps */
            unmap_buffer(c, h as usize);
            rec(c, h as usize).target = 0; /* glIsBuffer: false */
            continue;
        }
        free_buffer_storage(c.group, h);
    }
}

/// Give a deleted buffer's storage back and free its slot.
fn free_buffer_storage(group: u8, h: GLuint) {
    release_retired(group, Some(h));
    if let Some(b) = buffer_table::record(group, h).filter(|b| !b.mem.impl_.is_null()) {
        osal::gpu_free(&mut b.mem);
    }
    buffer_table::free(group, h);
}

/// The deleted name `h` is bound again while something still holds its
/// storage (`tf::on_buffer_delete`): binding an unused name creates a new
/// buffer under it (ES 3.0 2.9), unrelated to the deleted one, which the
/// holders keep (D.1.2). The orphan's record and its retired storages move to
/// a free slot and its holders follow in every context of the group (bindings,
/// transform feedback objects, vertex array objects), so the slot of the name
/// is free for the new buffer. With no free slot the orphan is freed and the
/// holders lose it, as glBindTexture does with a texture orphan.
fn move_orphan(c: &mut GlContext, h: GLuint) {
    /* a free slot no far name borrows (names.rs), whose record is at hand:
     * an orphan takes no heap chunk of its own */
    let free = buffer_table::highest_free_at_hand(c.group, |s| names::name_of(c, Kind::Buffer, s) == s);
    let to = match free {
        Some(to) => {
            buffer_table::move_record(c.group, h, to);
            retired_moved(c.group, h, to);
            to
        }
        None => {
            glog!("buffer {}: no free slot for its orphan; the objects holding it lose it", h);
            free_buffer_storage(c.group, h);
            0
        }
    };
    super::tf::orphan_moved(c, h, to);
}

/// The last holder of a deleted buffer of share group `group` let go of it.
pub(super) fn free_orphan(group: u8, h: GLuint) {
    if buffer_table::live(group, h).is_some() {
        free_buffer_storage(group, h);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glIsBuffer(buffer: GLuint) -> GLboolean {
    gl_trace!(glIsBuffer);
    /* ES 3.0 6.1.4: a name glGenBuffers returned is a buffer object only
     * once it has been bound; `target` is 0 until then. */
    match context::current() {
        Some(c)
            if names::slot_of(c, Kind::Buffer, buffer).and_then(|s| c.buffer_ref(s)).is_some_and(|b| b.target != 0) =>
        {
            GL_TRUE_B
        }
        _ => GL_FALSE_B,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetBufferParameteriv(target: GLenum, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetBufferParameteriv);
    let Some(c) = context::current() else { return };
    if params.is_null() {
        return;
    }
    if let Some(v) = buffer_parameter(c, target, pname, "glGetBufferParameteriv") {
        // SAFETY: non-null (checked above), room for one value; GLint* carries
        // no alignment guarantee.
        params.write_unaligned(v.clamp(0, GLint::MAX as i64) as GLint);
    }
}

/// glGetBufferParameteri{v,64v}'s value: `None` with the error set (the
/// caller's `params` stays as it was). A size or a mapped range comes back
/// whole; glGetBufferParameteriv clamps it to a GLint.
pub(super) fn buffer_parameter(c: &mut GlContext, target: GLenum, pname: GLenum, func: &'static str) -> Option<i64> {
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, func);
        return None;
    };
    let Some(i) = bound else {
        c.set_error(GL_INVALID_OPERATION, func);
        return None;
    };
    let b = rec(c, i);
    Some(match pname {
        GL_BUFFER_SIZE => b.size as i64,
        GL_BUFFER_USAGE => (if b.usage != 0 { b.usage } else { GL_STATIC_DRAW }) as i64,
        /* ES 3.0 6.1.9: the mapping state */
        GL_BUFFER_MAPPED => !b.mapped.is_null() as i64,
        GL_BUFFER_ACCESS_FLAGS | GL_BUFFER_MAP_OFFSET | GL_BUFFER_MAP_LENGTH if crate::REPORT_ES2 => {
            c.set_error(GL_INVALID_ENUM, func);
            return None;
        }
        GL_BUFFER_ACCESS_FLAGS => b.map_access as i64,
        GL_BUFFER_MAP_OFFSET => b.map_off as i64,
        GL_BUFFER_MAP_LENGTH => b.map_len as i64,
        /* GL_OES_mapbuffer: its one access value, the initial state too */
        GL_BUFFER_ACCESS_OES => GL_WRITE_ONLY_OES as i64,
        _ => {
            c.set_error(GL_INVALID_ENUM, func);
            return None;
        }
    })
}

/// `gl_pixel_buffer_resolve()`: a pixel transfer with PIXEL_UNPACK_BUFFER
/// (or PIXEL_PACK_BUFFER, for a read) bound takes its pointer argument as a
/// byte offset into that buffer instead of a client address (ES 3.0 3.7.1,
/// 4.3.1). Resolving it once, here, lets every transfer path go on working
/// with a plain pointer; the paths used to read the offset as a pointer and
/// dereference it.
///
/// Returns the pointer to use, or `None` when the binding cannot be honoured
/// (the error is set). `ptr` comes back unchanged when no buffer is bound.
/// `bytes` is what the transfer will touch, so that an offset past the end of
/// the buffer is caught rather than walked off.
pub fn pixel_buffer_resolve(
    c: &mut GlContext,
    pack: bool,
    ptr: *const c_void,
    bytes: usize,
    whom: &str,
) -> Option<*const c_void> {
    let name = if pack { c.bound_pixel_pack_buffer } else { c.bound_pixel_unpack_buffer };

    if name == 0 {
        return Some(ptr);
    }
    let bad = |c: &mut GlContext| {
        c.set_error(GL_INVALID_OPERATION, whom);
        None
    };
    let Some(b) = c.buffer_ref(name) else { return bad(c) };
    /* A mapped buffer may not be the source or the target of a transfer. */
    if b.mem.cpu.is_null() || !b.mapped.is_null() {
        return bad(c);
    }
    let size = b.size.max(0) as usize;
    let off = ptr as usize;

    if off > size || bytes > size - off {
        return bad(c);
    }
    let cpu = b.mem.cpu;
    if pack {
        /* glReadPixels writes the range through the pointer, past the
         * cached copy: the copy goes, the next busy write makes a new one */
        note_write(c.group, name, off, off + bytes);
        drop_copies(c.group, Some(name));
    }
    // SAFETY: `off` lies inside the allocation (checked just above).
    Some(unsafe { (cpu as *const u8).add(off) } as *const c_void)
}

/// Does a draw read a mapped buffer? ES 3.0 2.9.4: "Most, but not all GL
/// commands will detect attempts to read data from a mapped buffer object.
/// When such an attempt is detected, an INVALID_OPERATION error will be
/// generated." A draw detects it for the buffers it fetches from: every
/// enabled array's and, when it is indexed, the element array buffer (Mesa's
/// rule, `_mesa_all_buffers_are_unmapped`). It drew from the storage the
/// application was still writing through the mapping, whose bytes had not
/// been flushed, so the GPU read whatever the memory held. The ES 2.0 report
/// keeps drawing: GL_OES_mapbuffer, its only mapping, states no such error.
pub fn draw_reads_a_mapped_buffer(c: &GlContext, indexed: bool) -> bool {
    if crate::REPORT_ES2 {
        return false;
    }
    let mapped = |h: GLuint| h != 0 && c.buffer_ref(h).is_some_and(|b| !b.mapped.is_null());
    c.attribs.iter().any(|a| a.enabled && mapped(a.buffer)) || (indexed && mapped(c.bound_element_buffer))
}

/// OpenGL ES 3.0: the pointer a mapped buffer handed out.
#[no_mangle]
pub unsafe extern "C" fn glGetBufferPointerv(target: GLenum, pname: GLenum, params: *mut *mut c_void) {
    gl_trace!(glGetBufferPointerv);
    let Some(c) = context::current() else { return };
    buffer_pointer(c, target, pname, params, "glGetBufferPointerv");
}

/// glGetBufferPointerv's body, for it and glGetBufferPointervOES
/// (GL_BUFFER_MAP_POINTER_OES is GL_BUFFER_MAP_POINTER, 0x88BD).
fn buffer_pointer(c: &mut GlContext, target: GLenum, pname: GLenum, params: *mut *mut c_void, func: &'static str) {
    if params.is_null() {
        return;
    }
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, func);
        return;
    };
    if pname != GL_BUFFER_MAP_POINTER {
        c.set_error(GL_INVALID_ENUM, func);
        return;
    }
    let Some(i) = bound else {
        c.set_error(GL_INVALID_OPERATION, func);
        return;
    };
    let mapped = rec(c, i).mapped;
    // SAFETY: non-null (checked above), room for one pointer, any alignment.
    unsafe { params.write_unaligned(mapped) };
}

/// OpenGL ES 3.0: a copy between two buffers that never goes through the
/// application.
#[no_mangle]
pub unsafe extern "C" fn glCopyBufferSubData(
    readTarget: GLenum,
    writeTarget: GLenum,
    readOffset: GLintptr,
    writeOffset: GLintptr,
    size: GLsizeiptr,
) {
    gl_trace!(glCopyBufferSubData);
    let Some(c) = context::current() else { return };
    let (Ok(r), Ok(w)) = (bound_buffer_for_target(c, readTarget), bound_buffer_for_target(c, writeTarget)) else {
        c.set_error(GL_INVALID_ENUM, "glCopyBufferSubData");
        return;
    };
    let (Some(ri), Some(wi)) = (r, w) else {
        c.set_error(GL_INVALID_OPERATION, "glCopyBufferSubData");
        return;
    };
    if !rec(c, ri).mapped.is_null() || !rec(c, wi).mapped.is_null() {
        c.set_error(GL_INVALID_OPERATION, "glCopyBufferSubData");
        return;
    }
    if readOffset < 0
        || writeOffset < 0
        || size < 0
        || readOffset.saturating_add(size) > rec(c, ri).size
        || writeOffset.saturating_add(size) > rec(c, wi).size
    {
        c.set_error(GL_INVALID_VALUE, "glCopyBufferSubData");
        return;
    }
    /* The same buffer may be both source and destination as long as the
     * ranges do not overlap (ES 3.0 2.9.5). */
    if ri == wi && readOffset < writeOffset + size && writeOffset < readOffset + size {
        c.set_error(GL_INVALID_VALUE, "glCopyBufferSubData");
        return;
    }
    if size == 0 {
        return;
    }
    /* A kick that has not run yet may read the destination: the copy goes
     * into fresh pages, as glBufferSubData's write does. It was written over
     * the storage in flight until 2026-10-10, so a draw recorded before the
     * copy fetched the copied bytes. */
    if !detach_from_pending_kick(c, wi) {
        c.set_error(GL_OUT_OF_MEMORY, "glCopyBufferSubData");
        return;
    }
    note_write(c.group, wi as GLuint, writeOffset as usize, (writeOffset + size) as usize);
    let (src, dst) = (rec(c, ri).mem.cpu, rec(c, wi).mem.cpu);
    if !src.is_null() && !dst.is_null() {
        /* read from the source's cached copy when it has one, and write the
         * destination's too */
        let src = cached_copy(c.group, ri as GLuint).unwrap_or(src as *mut u8);
        let copy = cached_copy(c.group, wi as GLuint);
        // SAFETY: both ranges lie inside their allocation, and inside the
        // copies, which hold the whole buffer (checked above); they are in
        // different buffers unless they do not overlap.
        unsafe {
            let dst = (dst as *mut u8).offset(writeOffset);
            let mut src = (src as *const u8).offset(readOffset);
            if let Some(copy) = copy {
                let at = copy.offset(writeOffset);
                core::ptr::copy(src, at, size as usize);
                src = at;
            }
            core::ptr::copy(src, dst, size as usize);
            osal::cache_flush(dst as *mut c_void, size as usize);
        }
        return;
    }
    /* No CPU view of one of them: through the OSAL in chunks. It copied
     * nothing and said nothing until 2026-10-10. The chunks pass a cached
     * copy of the destination by, so it goes. */
    drop_copies(c.group, Some(wi as GLuint));
    let Some((gpu_read, gpu_write)) = osal::ops().and_then(|o| o.gpu_read.zip(o.gpu_write)) else {
        c.set_error(GL_OUT_OF_MEMORY, "glCopyBufferSubData");
        return;
    };
    let mut tmp = [0u8; 512];
    let (mut done, total) = (0usize, size as usize);
    while done < total {
        let n = (total - done).min(tmp.len());
        let (r, w) = (readOffset as usize + done, writeOffset as usize + done);
        let mut src_mem = rec(c, ri).mem;
        // SAFETY: `tmp` holds `n` bytes; both ranges lie inside their
        // allocation (checked above).
        let ok = unsafe {
            gpu_read(&mut src_mem, r, tmp.as_mut_ptr() as *mut c_void, n) == 0
                && gpu_write(&mut rec(c, wi).mem, w, tmp.as_ptr() as *const c_void, n) == 0
        };
        if !ok {
            c.set_error(GL_OUT_OF_MEMORY, "glCopyBufferSubData");
            return;
        }
        done += n;
    }
}

/* ---- Retired storages ------------------------------------------------------
 * A write map of a buffer that a pending kick reads moves the buffer to other
 * pages (copy on write, below). The storage it moves off is kept here,
 * instead of being freed, until the kicks that read it are done; the next
 * such map of the same buffer takes it back instead of a new gpu_alloc.
 * glmark2's buffer scene maps its buffer after the draw of the same frame, so
 * every map is one of these: with the window's one frame in flight (the swap
 * waits for all but the last kick, egl.rs) the buffer cycles through three
 * storages, and the maps make no allocation once all three exist.
 *
 * A slot is keyed by the share group and the buffer name, so a storage only
 * ever goes back to the buffer it came from. Its bytes are that buffer's own
 * older contents, which is why a map into it needs no clearing. The slots of
 * a buffer go when its store does: glBufferData, glDeleteBuffers and the
 * group's end free them (deferred, as any storage a kick may still read).
 *
 * glBufferSubData, glCopyBufferSubData and the transform-feedback capture
 * write a busy buffer the same way (`detach_from_pending_kick`).
 *
 * Each slot also keeps the ranges of the buffer written since the storage was
 * retired (`Retired::dirty`): every write to the buffer, busy or not, adds
 * its range to each of the buffer's slots (`note_write`). Outside those
 * ranges a retired storage holds the buffer's current bytes, so taking it
 * back copies only the ranges (glmark2: the ranges of the last two frames,
 * about half of the buffer) instead of every byte. A list that runs out of
 * entries merges its two closest ranges: it may grow to cover bytes that did
 * not change, never shrink to miss one. */

/// Retired storages kept for all buffers together.
const RETIRED_SLOTS: usize = 16;
/// Retired storages kept for one buffer: one for the kick being recorded and
/// one for the kick in flight, so the third map finds the first one done.
const RETIRED_PER_BUFFER: usize = 2;
/// Ranges a retired storage's dirty list keeps apart (glmark2's buffer scene
/// writes about 10 ranges a buffer a frame, the same ones every frame).
const DIRTY_RANGES: usize = 16;

/// Byte ranges `[lo, hi)` of a buffer, sorted, disjoint and not touching.
#[derive(Clone, Copy)]
struct Dirty {
    n: usize,
    r: [(usize, usize); DIRTY_RANGES],
}

impl Dirty {
    /// Add `[lo, hi)`, merged with the ranges it overlaps or touches. Past
    /// [`DIRTY_RANGES`] the two ranges with the smallest gap become one.
    fn add(&mut self, lo: usize, hi: usize) {
        if lo >= hi {
            return;
        }
        let (mut lo, mut hi) = (lo, hi);
        let mut out = [(0usize, 0usize); DIRTY_RANGES + 1];
        let (mut k, mut placed) = (0, false);
        for &(a, b) in &self.r[..self.n] {
            if b < lo {
                out[k] = (a, b);
                k += 1;
            } else if a > hi {
                if !placed {
                    out[k] = (lo, hi);
                    k += 1;
                    placed = true;
                }
                out[k] = (a, b);
                k += 1;
            } else {
                lo = lo.min(a);
                hi = hi.max(b);
            }
        }
        if !placed {
            out[k] = (lo, hi);
            k += 1;
        }
        if k > DIRTY_RANGES {
            let j = (1..k).min_by_key(|&j| out[j].0 - out[j - 1].1).unwrap_or(1);
            out[j - 1].1 = out[j].1;
            out.copy_within(j + 1..k, j);
            k -= 1;
        }
        self.r[..k].copy_from_slice(&out[..k]);
        self.n = k;
    }

    fn ranges(&self) -> &[(usize, usize)] {
        &self.r[..self.n]
    }
}

#[derive(Clone, Copy)]
struct Retired {
    group: u8,
    /// The buffer's name; 0 (never a buffer) marks a free slot.
    buffer: GLuint,
    /// Kick id of the last draw that read the storage (`GlBuffer::last_use`).
    kick: u32,
    mem: OsalGpuMem,
    /// The ranges of the buffer written since this storage was retired:
    /// where it may differ from the buffer's current bytes.
    dirty: Dirty,
}

static RETIRED: Global<[Retired; RETIRED_SLOTS]> = Global::zeroed();

/// A write to bytes `[lo, hi)` of buffer `h` of `group`: the retired
/// storages of the buffer no longer hold those bytes. Every CPU write to a
/// buffer's storage calls this (glBufferSubData, a write map,
/// glCopyBufferSubData, glReadPixels into a pack buffer, the transform
/// feedback capture); glBufferData releases the slots instead.
fn note_write(group: u8, h: GLuint, lo: usize, hi: usize) {
    /* and the bounds of the indices there (`index_bounds`) */
    super::index_bounds::written(group, h, lo, hi);
    // SAFETY: single-threaded by contract.
    let slots = unsafe { RETIRED.get() };
    for r in slots.iter_mut().filter(|r| r.buffer == h && r.group == group && h != 0) {
        r.dirty.add(lo, hi);
    }
}

/// A retired storage of buffer `h` that no pending kick reads and that holds
/// `bytes`, taken out of its slot, with the ranges it lacks (`Retired::dirty`).
fn take_retired(group: u8, h: GLuint, bytes: usize) -> Option<(OsalGpuMem, Dirty)> {
    // SAFETY: single-threaded by contract.
    let slots = unsafe { RETIRED.get() };
    let r = slots.iter_mut().find(|r| {
        r.buffer == h
            && r.group == group
            && r.mem.size >= bytes
            && !r.mem.cpu.is_null()
            && !backend::kick_pending(r.kick)
    })?;
    let got = (r.mem, r.dirty);
    r.buffer = 0;
    r.mem = OsalGpuMem::ZERO;
    Some(got)
}

/// Keep `mem`, the storage buffer `h` moved off, for a later write to it;
/// it holds the buffer's current bytes, so its dirty list starts empty. When
/// the buffer already keeps [`RETIRED_PER_BUFFER`] storages, or every slot is
/// taken, the oldest one (its kick the furthest before the one being
/// recorded: `kick_order::age`) is freed to make room.
fn retire(group: u8, h: GLuint, kick: u32, mem: &mut OsalGpuMem) {
    // SAFETY: single-threaded by contract.
    let slots = unsafe { RETIRED.get() };
    let own = slots.iter().filter(|r| r.buffer == h && r.group == group).count();
    /* every id here was taken from `kick_id` earlier, so none is after it */
    let now = backend::kick_id();
    let age = |r: &Retired| kick_order::age(r.kick, now);
    let pick = if own >= RETIRED_PER_BUFFER {
        slots.iter().enumerate().filter(|(_, r)| r.buffer == h && r.group == group).min_by_key(|(_, r)| Reverse(age(r)))
    } else {
        slots
            .iter()
            .enumerate()
            .find(|(_, r)| r.buffer == 0)
            .or_else(|| slots.iter().enumerate().min_by_key(|(_, r)| Reverse(age(r))))
    };
    let i = pick.map_or(0, |(i, _)| i);
    let r = &mut slots[i];
    if r.buffer != 0 {
        osal::gpu_free(&mut r.mem); /* deferred until the kicks are done */
    }
    *r = Retired { group, buffer: h, kick, mem: *mem, dirty: Dirty { n: 0, r: [(0, 0); DIRTY_RANGES] } };
    *mem = OsalGpuMem::ZERO;
}

/// Buffer `from` of `group` moved to slot `to` (`move_orphan`): its retired
/// storages, their dirty ranges and its cached copy go with it.
fn retired_moved(group: u8, from: GLuint, to: GLuint) {
    /* the index bounds kept by name are not carried (`index_bounds`) */
    super::index_bounds::forget(group, Some(from));
    super::index_bounds::forget(group, Some(to));
    // SAFETY: single-threaded by contract.
    let slots = unsafe { RETIRED.get() };
    for r in slots.iter_mut().filter(|r| r.buffer == from && r.group == group && from != 0) {
        r.buffer = to;
    }
    // SAFETY: as above.
    let copies = unsafe { COPIES.get() };
    for k in copies.slots.iter_mut().filter(|k| k.buffer == from && k.group == group && from != 0) {
        k.buffer = to;
    }
}

/// Free the retired storages and the cached copy of buffer `h` of `group`, or
/// of every buffer of the group when `h` is `None` (the group's end).
pub(super) fn release_retired(group: u8, h: Option<GLuint>) {
    /* the buffer's storage is respecified or gone: so are the bounds of
     * its indices (`index_bounds`) */
    super::index_bounds::forget(group, h);
    if h.is_none() {
        super::tf::reset_group(group);
    }
    drop_copies(group, h);
    // SAFETY: single-threaded by contract.
    let slots = unsafe { RETIRED.get() };
    for r in slots.iter_mut().filter(|r| r.buffer != 0 && r.group == group && h.is_none_or(|h| r.buffer == h)) {
        osal::gpu_free(&mut r.mem); /* deferred until the kicks are done */
        r.buffer = 0;
        r.mem = OsalGpuMem::ZERO;
    }
}

/* ---- Cached copies ----------------------------------------------------------
 * GPU memory is mapped Normal non-cacheable on several boards (both Vivante
 * ones: driver/src/vivante/gc_render.c, map_carveout), where every load goes
 * to DRAM. Carrying a buffer's bytes from its old storage into the next one
 * was such a read, every frame. So a buffer written while a kick reads it
 * gets a copy of its bytes on the C heap, and the carry reads the copy.
 *
 * The rule: while a buffer has a copy, the copy holds the buffer's current
 * bytes, all `size` of them. Every write goes to both (`store_at`,
 * glCopyBufferSubData), or to the copy first and from there to the storage
 * (a mapping: `publish_mapped`), or drops the copy (glReadPixels into a pack
 * buffer, a copy through the OSAL).
 *
 * - Made at the first busy write that keeps any byte (`carry_source`): the
 *   one time the storage is read. No copy is made for a map that gives up
 *   every byte, nor while the buffer is mapped.
 * - While it exists every map hands it out, a read map and a map of an idle
 *   buffer too: writes through the storage would leave it stale. The pointer
 *   stays valid until the unmap, since nothing takes a mapped buffer's copy
 *   but the end of the mapping itself (glBufferData, glDeleteBuffers).
 * - Freed with the buffer's store: glBufferData, glDeleteBuffers, the share
 *   group's end (`release_retired`).
 * - The memory is one copy of the buffer's size a buffer, for at most
 *   COPY_SLOTS buffers. A buffer past those takes the slot of the copy
 *   used longest ago once COPY_IDLE busy writes went by without it; until
 *   then, and when the heap has no room, the bytes are read from the storage
 *   as before. That is slower, never an error.
 *
 * The OSAL does not say whether its GPU memory is cached for the CPU, so the
 * copy is kept on every platform, also where it gains nothing. */

/// Buffers that may have a cached copy at one time.
const COPY_SLOTS: usize = 16;
/// Busy writes (of all buffers) a copy may sit out before another buffer may
/// take its slot. Well above COPY_SLOTS, so that buffers written in turn do
/// not take each other's copies, each at the price of a whole read.
const COPY_IDLE: u32 = 256;

#[derive(Clone, Copy)]
struct CachedCopy {
    group: u8,
    /// The buffer's name; 0 (never a buffer) marks a free slot.
    buffer: GLuint,
    /// `Copies::clock` at the last busy write that read it.
    used: u32,
    /// `GlBuffer::size` bytes of `util::malloc`.
    bytes: *mut u8,
}

struct Copies {
    slots: [CachedCopy; COPY_SLOTS],
    clock: u32,
}

static COPIES: Global<Copies> = Global::zeroed();

/// The cached copy of buffer `h` of `group`, if it has one.
fn cached_copy(group: u8, h: GLuint) -> Option<*mut u8> {
    // SAFETY: single-threaded by contract.
    let copies = unsafe { COPIES.get() };
    copies.slots.iter().find(|k| k.buffer == h && k.group == group && h != 0).map(|k| k.bytes)
}

/// Free the cached copy of buffer `h` of `group`, or of every buffer of the
/// group when `h` is `None`.
fn drop_copies(group: u8, h: Option<GLuint>) {
    // SAFETY: single-threaded by contract.
    let copies = unsafe { COPIES.get() };
    for k in copies.slots.iter_mut().filter(|k| k.buffer != 0 && k.group == group && h.is_none_or(|h| k.buffer == h)) {
        free_copy(k);
    }
}

fn free_copy(k: &mut CachedCopy) {
    // SAFETY: a block of util::malloc (or null), freed once: the slot is
    // cleared with it.
    unsafe { util::free(k.bytes as *mut c_void) };
    k.bytes = core::ptr::null_mut();
    k.buffer = 0;
}

/// Where a busy write to buffer `i`, whose storage has a CPU view, reads the
/// bytes it carries: the buffer's cached copy, made here when it has none,
/// or the storage when there can be none.
fn carry_source(c: &mut GlContext, i: usize) -> Source {
    let (group, h) = (c.group, i as GLuint);
    let b = rec(c, i);
    let storage = Source { cpu: b.mem.cpu as *const u8, storage: true };
    // SAFETY: single-threaded by contract.
    let copies = unsafe { COPIES.get() };
    copies.clock = copies.clock.wrapping_add(1);
    let now = copies.clock;
    if let Some(k) = copies.slots.iter_mut().find(|k| k.buffer == h && k.group == group) {
        k.used = now;
        return Source::copy(k.bytes);
    }
    if !b.mapped.is_null() {
        return storage; /* the application writes the storage itself */
    }
    let mapped = |k: &CachedCopy| buffer_table::record(k.group, k.buffer).is_some_and(|b| !b.mapped.is_null());
    let slot = match copies.slots.iter().position(|k| k.buffer == 0) {
        Some(s) => s,
        None => {
            let idle = |k: &CachedCopy| now.wrapping_sub(k.used);
            let oldest = (0..COPY_SLOTS)
                .filter(|&s| idle(&copies.slots[s]) > COPY_IDLE && !mapped(&copies.slots[s]))
                .max_by_key(|&s| idle(&copies.slots[s]));
            let Some(s) = oldest else { return storage };
            free_copy(&mut copies.slots[s]);
            s
        }
    };
    let n = b.size as usize;
    // SAFETY: the new block and the storage's CPU view both hold `n` bytes.
    unsafe {
        let bytes = util::malloc(n) as *mut u8;
        if bytes.is_null() {
            return storage;
        }
        osal::cache_invd(b.mem.cpu, n);
        core::ptr::copy_nonoverlapping(b.mem.cpu as *const u8, bytes, n);
        copies.slots[slot] = CachedCopy { group, buffer: h, used: now, bytes };
        Source::copy(bytes)
    }
}

/// The bytes of a whole buffer, for [`carry`].
#[derive(Clone, Copy)]
struct Source {
    cpu: *const u8,
    /// GPU storage, whose cache lines may be stale, not a cached copy.
    storage: bool,
}

impl Source {
    fn copy(bytes: *mut u8) -> Self {
        Source { cpu: bytes, storage: false }
    }
}

/// Copy bytes `[lo, hi)` of `from` into `to` at the same offsets and flush
/// them for the GPU; nothing when `lo >= hi`.
///
/// # Safety
/// Both must be live, distinct, CPU mapped and hold at least `hi` bytes.
unsafe fn carry(from: Source, to: &OsalGpuMem, lo: usize, hi: usize) {
    if lo >= hi {
        return;
    }
    let src = from.cpu.add(lo);
    let dst = (to.cpu as *mut u8).add(lo);
    if from.storage {
        osal::cache_invd(src as *mut c_void, hi - lo);
    }
    core::ptr::copy_nonoverlapping(src, dst, hi - lo);
    osal::cache_flush(dst as *mut c_void, hi - lo);
}

/// [`carry`] the `dirty` ranges of `from` into `to`, leaving out
/// `[skip_lo, skip_hi)` (a range the caller gives up or writes itself later;
/// empty when equal).
///
/// # Safety
/// As [`carry`], with every dirty range inside both.
unsafe fn carry_dirty(from: Source, to: &OsalGpuMem, dirty: &Dirty, skip_lo: usize, skip_hi: usize) {
    for &(a, b) in dirty.ranges() {
        if skip_lo >= skip_hi {
            carry(from, to, a, b);
        } else {
            carry(from, to, a, b.min(skip_lo));
            carry(from, to, a.max(skip_hi), b);
        }
    }
}

/* --------------------------------------------------------------------------- */
/* OpenGL ES 3.0 buffer mapping. The GPU allocation is the store, so a map
 * hands out its CPU view: a buffer no pending kick reads is mapped in place,
 * with no allocation and no copy. (A buffer with a cached copy is mapped
 * there instead, busy or not; the last paragraph.) A write into storage a pending kick still
 * reads gets other pages first (copy on write, as glBufferSubData): a retired
 * storage of the same buffer whose kicks are done (above), else a new
 * allocation. Only the bytes the caller keeps are copied there: none with
 * INVALIDATE_BUFFER, all but the mapped range with INVALIDATE_RANGE, all of
 * them otherwise; into a retired storage, only those of them its dirty list
 * names. A read needs no wait: the GPU never writes a buffer, only the cache
 * lines may be stale.
 *
 * glMapBufferOES is the last case: OES_mapbuffer keeps every byte the caller
 * does not write, and the GL cannot know which bytes those are, so a busy
 * OES map carries every byte the new pages lack (the whole buffer into fresh
 * pages, the dirty ranges into a retired storage). The other way, waiting for the kick and
 * mapping in place, would stall glmark2 on every frame: its map comes after
 * the draw of the same frame (MainLoop::draw: scene draw, then scene
 * update), so the kick it waits for is the one still being recorded.
 *
 * With a cached copy ("Cached copies" above) the carried bytes come from it
 * and the caller gets a pointer into it. The mapped range reaches the new
 * storage at the unmap, all of it, so the map leaves it out of the carry;
 * with FLUSH_EXPLICIT only the flushed ranges are written, each at its
 * glFlushMappedBufferRange, so there the map carries the mapped range too.
 * The copy keeps every byte, so the INVALIDATE bits change nothing then, and
 * UNSYNCHRONIZED is taken as a synchronized map on every path. Until the
 * unmap the storage may hold older bytes of this buffer in the mapped range,
 * never another user's: fresh pages get every byte at the map. */
#[no_mangle]
pub unsafe extern "C" fn glMapBufferRange(
    target: GLenum,
    offset: GLintptr,
    length: GLsizeiptr,
    access: GLbitfield,
) -> *mut c_void {
    gl_trace!(glMapBufferRange);
    let Some(c) = context::current() else { return core::ptr::null_mut() };
    map_range(c, target, offset, length, access, "glMapBufferRange")
}

/// glMapBufferRange's body, for it and glMapBufferOES: `func` names the entry
/// point in the error it sets.
unsafe fn map_range(
    c: &mut GlContext,
    target: GLenum,
    offset: GLintptr,
    length: GLsizeiptr,
    access: GLbitfield,
    func: &'static str,
) -> *mut c_void {
    let _step = draw_steps::Call::start(Step::GlMapBuffer);
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, func);
        return core::ptr::null_mut();
    };
    let Some(i) = bound.filter(|&i| !rec(c, i).mem.impl_.is_null()) else {
        c.set_error(GL_INVALID_OPERATION, func);
        return core::ptr::null_mut();
    };
    /* ES 3.0 2.10.3. GL_INVALID_VALUE: a negative offset or length, a range
     * that leaves the buffer (checked without the sum, which can wrap),
     * access bits that are not defined. */
    if offset < 0 || length < 0 || offset > rec(c, i).size || length > rec(c, i).size - offset {
        c.set_error(GL_INVALID_VALUE, func);
        return core::ptr::null_mut();
    }
    const MAP_ACCESS_BITS: GLbitfield = GL_MAP_READ_BIT
        | GL_MAP_WRITE_BIT
        | GL_MAP_INVALIDATE_RANGE_BIT
        | GL_MAP_INVALIDATE_BUFFER_BIT
        | GL_MAP_FLUSH_EXPLICIT_BIT
        | GL_MAP_UNSYNCHRONIZED_BIT;
    if access & !MAP_ACCESS_BITS != 0 {
        c.set_error(GL_INVALID_VALUE, func);
        return core::ptr::null_mut();
    }
    /* GL_INVALID_OPERATION: zero length, an already mapped buffer, neither
     * READ nor WRITE, a read mapping with a write-only flag, FLUSH_EXPLICIT
     * without WRITE. */
    let bad_access = access & (GL_MAP_READ_BIT | GL_MAP_WRITE_BIT) == 0
        || (access & GL_MAP_READ_BIT != 0
            && access & (GL_MAP_INVALIDATE_RANGE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT | GL_MAP_UNSYNCHRONIZED_BIT) != 0)
        || (access & GL_MAP_FLUSH_EXPLICIT_BIT != 0 && access & GL_MAP_WRITE_BIT == 0);
    if length == 0 || !rec(c, i).mapped.is_null() || bad_access {
        c.set_error(GL_INVALID_OPERATION, func);
        return core::ptr::null_mut();
    }
    if rec(c, i).mem.cpu.is_null() {
        /* no CPU view of GPU memory on this platform: nothing to hand out */
        c.set_error(GL_OUT_OF_MEMORY, func);
        return core::ptr::null_mut();
    }
    if access & GL_MAP_WRITE_BIT != 0 && backend::kick_pending(rec(c, i).last_use) {
        let (group, h) = (c.group, i as GLuint);
        let bytes = rec(c, i).size as usize;
        /* new pages hold what the pool held before: whatever of them the
         * caller does not get carried over must not show (see
         * clear_storage). A retired storage holds this buffer's own bytes,
         * current but for its dirty ranges. */
        let (mut next, dirty) = match take_retired(group, h, bytes) {
            Some((mem, dirty)) => (mem, Some(dirty)),
            None => {
                let mut fresh = OsalGpuMem::ZERO;
                if osal::gpu_alloc(heap_data(), bytes, OSAL_MEM_DATA, &mut fresh) != 0 || fresh.cpu.is_null() {
                    /* no CPU view of the fresh pages: they are of no use here */
                    osal::gpu_free(&mut fresh);
                    c.set_error(GL_OUT_OF_MEMORY, func);
                    return core::ptr::null_mut();
                }
                (fresh, None)
            }
        };
        let from_pool = dirty.is_none();
        let whole = length == rec(c, i).size;
        let keeps_bytes =
            access & GL_MAP_INVALIDATE_BUFFER_BIT == 0 && !(whole && access & GL_MAP_INVALIDATE_RANGE_BIT != 0);
        let from = if keeps_bytes || cached_copy(group, h).is_some() {
            carry_source(c, i)
        } else {
            Source { cpu: rec(c, i).mem.cpu as *const u8, storage: true }
        };
        let b = rec(c, i);
        if !from.storage {
            let (lo, hi) = if access & GL_MAP_FLUSH_EXPLICIT_BIT != 0 {
                (0, 0)
            } else {
                (offset as usize, (offset + length) as usize)
            };
            // SAFETY: the copy and `next` are live, distinct, CPU mapped and
            // hold at least `bytes`; the dirty ranges lie inside the buffer.
            match &dirty {
                Some(d) => carry_dirty(from, &next, d, lo, hi),
                None => carry(from, &next, 0, bytes),
            }
        } else if access & GL_MAP_INVALIDATE_BUFFER_BIT != 0 {
            /* the contents are undefined after INVALIDATE_BUFFER */
            if from_pool {
                /* cannot fail: a fresh `next` without a CPU view was refused
                 * above, and with one `clear_storage` writes it directly */
                let _ = clear_storage(&mut next);
            }
        } else {
            /* the bytes the caller keeps move: all of them, or with
             * INVALIDATE_RANGE all but the mapped range, which is undefined */
            let (lo, hi) = if access & GL_MAP_INVALIDATE_RANGE_BIT != 0 {
                (offset as usize, (offset + length) as usize)
            } else {
                (0, 0)
            };
            // SAFETY: both allocations are live, distinct, CPU mapped and
            // hold at least `bytes`; lo <= hi <= bytes (checked above), and
            // the dirty ranges lie inside the buffer.
            match &dirty {
                /* a retired storage lacks only the ranges written since */
                Some(d) => carry_dirty(from, &next, d, lo, hi),
                None => {
                    carry(from, &next, 0, lo);
                    carry(from, &next, hi, bytes);
                }
            }
            if hi > lo && from_pool {
                let dst = (next.cpu as *mut u8).add(lo);
                core::ptr::write_bytes(dst, 0, hi - lo);
                osal::cache_flush(dst as *mut c_void, hi - lo);
            }
        }
        let kick = b.last_use;
        retire(group, h, kick, &mut b.mem);
        b.mem = next;
        b.last_use = 0;
    }
    let copy = cached_copy(c.group, i as GLuint);
    if access & GL_MAP_WRITE_BIT != 0 && copy.is_none() {
        /* the caller may write anywhere in the mapping; INVALIDATE_BUFFER
         * leaves the rest of the store undefined too. A write through the
         * copy is noted when it reaches the storage (`publish_mapped`) */
        let (lo, hi) = if access & GL_MAP_INVALIDATE_BUFFER_BIT != 0 {
            (0, rec(c, i).size as usize)
        } else {
            (offset as usize, (offset + length) as usize)
        };
        note_write(c.group, i as GLuint, lo, hi);
    }
    let b = rec(c, i);
    // SAFETY: offset + length <= the buffer's size (checked above), inside the
    // copy or the CPU mapping.
    let mapped = copy.unwrap_or(b.mem.cpu as *mut u8).add(offset as usize) as *mut c_void;
    if access & GL_MAP_READ_BIT != 0 && copy.is_none() {
        osal::cache_invd(mapped, length as usize);
    }
    b.mapped = mapped;
    b.map_off = offset;
    b.map_len = length;
    b.map_access = access;
    b.mapped
}

/* ---- GL_OES_mapbuffer ------------------------------------------------------
 * The whole data store mapped write-only. The extension (OES_mapbuffer.txt)
 * refers to OpenGL 2.0 for how the calls work, with one departure: the access
 * must be GL_WRITE_ONLY_OES; and "any portion of a mapped buffer that is not
 * written will retain its original contents". ES 3.0's mapping above is that
 * behaviour with offset 0, the store's size and GL_MAP_WRITE_BIT alone (no
 * invalidation, so unwritten bytes keep their contents, copy on write
 * included): one mapping state, so glBufferData, glBufferSubData, the copies
 * and glUnmapBuffer treat an OES mapping as any other. The targets are the
 * ones the extension was written against (ES 1.1 / 2.0 vertex buffer objects:
 * GL_ARRAY_BUFFER and GL_ELEMENT_ARRAY_BUFFER); any other is GL_INVALID_ENUM
 * -- except for glUnmapBufferOES and glGetBufferPointervOES in an ES 3.0
 * build, which take every target (`oes_unmap_target`).
 * A zero-sized store maps as ES 3.0's zero-length range does:
 * GL_INVALID_OPERATION and NULL (OpenGL 2.0 states no rule for it). */

fn oes_target(target: GLenum) -> bool {
    matches!(target, GL_ARRAY_BUFFER | GL_ELEMENT_ARRAY_BUFFER)
}

/// The targets glUnmapBufferOES and glGetBufferPointervOES take. An ES 2.0
/// report: the extension's two. An ES 3.0 build: every target, as the core
/// calls do -- they are the same commands there (Mesa dispatches both names
/// to one function), and a client may call either: dEQP's loader replaces
/// glUnmapBuffer and glGetBufferPointerv with the OES names whenever
/// GL_OES_mapbuffer is listed (glwInitExtES.inl), so dEQP-GLES3
/// state_query.buffer_object.buffer_mapped_* and friends unmapped a
/// GL_COPY_READ_BUFFER through glUnmapBufferOES and read GL_INVALID_ENUM.
/// glMapBufferOES keeps the two either way (its access enum is the
/// extension's own). An unknown target stays GL_INVALID_ENUM below.
fn oes_unmap_target(target: GLenum) -> bool {
    !crate::REPORT_ES2 || oes_target(target)
}

#[no_mangle]
pub unsafe extern "C" fn glMapBufferOES(target: GLenum, access: GLenum) -> *mut c_void {
    gl_trace!(glMapBufferOES);
    const FUNC: &str = "glMapBufferOES";
    let Some(c) = context::current() else { return core::ptr::null_mut() };
    if !oes_target(target) || access != GL_WRITE_ONLY_OES {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return core::ptr::null_mut();
    }
    let size = match bound_buffer_for_target(c, target) {
        Ok(Some(i)) => rec(c, i).size,
        _ => 0, /* nothing bound: map_range sets GL_INVALID_OPERATION */
    };
    map_range(c, target, 0, size, GL_MAP_WRITE_BIT, FUNC)
}

#[no_mangle]
pub unsafe extern "C" fn glUnmapBufferOES(target: GLenum) -> GLboolean {
    gl_trace!(glUnmapBufferOES);
    let Some(c) = context::current() else { return GL_FALSE_B };
    if !oes_unmap_target(target) {
        c.set_error(GL_INVALID_ENUM, "glUnmapBufferOES");
        return GL_FALSE_B;
    }
    unmap_target(c, target, "glUnmapBufferOES")
}

#[no_mangle]
pub unsafe extern "C" fn glGetBufferPointervOES(target: GLenum, pname: GLenum, params: *mut *mut c_void) {
    gl_trace!(glGetBufferPointervOES);
    let Some(c) = context::current() else { return };
    if !oes_unmap_target(target) {
        c.set_error(GL_INVALID_ENUM, "glGetBufferPointervOES");
        return;
    }
    buffer_pointer(c, target, pname, params, "glGetBufferPointervOES");
}

#[no_mangle]
pub unsafe extern "C" fn glFlushMappedBufferRange(target: GLenum, offset: GLintptr, length: GLsizeiptr) {
    gl_trace!(glFlushMappedBufferRange);
    let Some(c) = context::current() else { return };
    let _step = draw_steps::Call::start(Step::GlUnmapBuffer);
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, "glFlushMappedBufferRange");
        return;
    };
    let Some(i) =
        bound.filter(|&i| !rec(c, i).mapped.is_null() && rec(c, i).map_access & GL_MAP_FLUSH_EXPLICIT_BIT != 0)
    else {
        c.set_error(GL_INVALID_OPERATION, "glFlushMappedBufferRange");
        return;
    };
    if offset < 0 || length < 0 || offset > rec(c, i).map_len || length > rec(c, i).map_len - offset {
        c.set_error(GL_INVALID_VALUE, "glFlushMappedBufferRange");
        return;
    }
    if length != 0 {
        publish_mapped(c, i, offset as usize, (offset + length) as usize);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glUnmapBuffer(target: GLenum) -> GLboolean {
    gl_trace!(glUnmapBuffer);
    let Some(c) = context::current() else { return GL_FALSE_B };
    unmap_target(c, target, "glUnmapBuffer")
}

/// glUnmapBuffer's body, for it and glUnmapBufferOES.
fn unmap_target(c: &mut GlContext, target: GLenum, func: &'static str) -> GLboolean {
    let _step = draw_steps::Call::start(Step::GlUnmapBuffer);
    let Ok(bound) = bound_buffer_for_target(c, target) else {
        c.set_error(GL_INVALID_ENUM, func);
        return GL_FALSE_B;
    };
    let Some(i) = bound.filter(|&i| !rec(c, i).mapped.is_null()) else {
        c.set_error(GL_INVALID_OPERATION, func);
        return GL_FALSE_B;
    };
    unmap_buffer(c, i);
    GL_TRUE_B
}

/// Unit tests: forget the binding history, the out-of-names latch and the
/// retired storages (process-global; testutil::TestGl calls this when it is
/// created and dropped). The retired storages are dropped, not freed: the
/// share groups they belong to are reset without freeing either, and the
/// mock's memory goes with the test. The cached copies are freed.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised; every field is valid when all-zero.
    unsafe {
        core::ptr::write_bytes(STATE.as_ptr(), 0, 1);
        core::ptr::write_bytes(RETIRED.as_ptr(), 0, 1);
        COPIES.get().slots.iter_mut().for_each(free_copy);
    }
    super::index_bounds::reset_for_tests();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl::context::MAX_BUFFERS;
    use crate::testutil::{CacheOp, MemEvent, TestGl, HEAP_DATA};
    use std::string::String;
    use std::vec::Vec;

    fn gen1() -> GLuint {
        let mut h = 0;
        // SAFETY: room for one name.
        unsafe { glGenBuffers(1, &mut h) };
        assert_ne!(h, 0);
        h
    }

    /// Generate a buffer, bind it to `target` and give it `data`.
    fn buffer_with(target: GLenum, data: &[u8]) -> GLuint {
        let h = gen1();
        // SAFETY: `data` is valid for its length.
        unsafe {
            glBindBuffer(target, h);
            glBufferData(target, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
        h
    }

    fn sub_data(target: GLenum, offset: GLintptr, data: &[u8]) {
        // SAFETY: `data` is valid for its length.
        unsafe { glBufferSubData(target, offset, data.len() as GLsizeiptr, data.as_ptr() as *const c_void) };
    }

    fn param(target: GLenum, pname: GLenum) -> GLint {
        let mut v = -1;
        // SAFETY: room for one value.
        unsafe { glGetBufferParameteriv(target, pname, &mut v) };
        v
    }

    /// The buffer's storage as the "GPU" sees it.
    fn contents(gl: &TestGl, h: GLuint) -> Vec<u8> {
        let b = gl.ctx().buffer_record(h).unwrap();
        gl.gpu_bytes(b.mem.gpu, b.size as usize)
    }

    /// Mark the buffer as read by kick `id`, still running.
    fn make_busy(gl: &TestGl, h: GLuint, id: u32) {
        gl.ctx().buffer_record(h).unwrap().last_use = id;
        gl.set_kick_pending(id, true);
    }

    /* ---- helpers ------------------------------------------------------------- */

    /* ---- the ES 3.0 binding points, copies and pixel buffers ----------------- */

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn every_es3_buffer_target_has_a_binding_point() {
        /* ES 3.0 has eight. Binding zero to GL_PIXEL_PACK_BUFFER, which a
         * conformance run does between cases, used to be an error. */
        let gl = TestGl::new(8, 8);
        let targets = [
            GL_ARRAY_BUFFER,
            GL_ELEMENT_ARRAY_BUFFER,
            GL_PIXEL_PACK_BUFFER,
            GL_PIXEL_UNPACK_BUFFER,
            GL_COPY_READ_BUFFER,
            GL_COPY_WRITE_BUFFER,
            GL_UNIFORM_BUFFER,
            GL_TRANSFORM_FEEDBACK_BUFFER,
        ];
        for t in targets {
            let h = buffer_with(t, &[0; 16]);
            assert_eq!(gl.error(), GL_NO_ERROR, "0x{t:x}");
            assert_eq!(binding_for_target(gl.ctx(), t).copied(), Some(h), "0x{t:x}");
            // SAFETY: plain GL call.
            unsafe { glBindBuffer(t, 0) };
            assert_eq!(gl.error(), GL_NO_ERROR, "unbinding 0x{t:x}");
        }
    }

    #[test]
    fn deleting_a_buffer_unbinds_it_from_every_binding_point() {
        /* A deleted name left bound to PIXEL_UNPACK_BUFFER made the next
         * pixel transfer resolve its offset against a buffer that was gone. */
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        // SAFETY: plain GL calls; room for one name.
        unsafe {
            for t in [GL_PIXEL_PACK_BUFFER, GL_PIXEL_UNPACK_BUFFER, GL_COPY_READ_BUFFER, GL_UNIFORM_BUFFER] {
                glBindBuffer(t, h);
            }
            glDeleteBuffers(1, &h);
        }
        let c = gl.ctx();
        for b in all_bindings(c) {
            assert_eq!(*b, 0);
        }
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn copy_buffer_sub_data_copies_between_two_buffers() {
        let gl = TestGl::new(8, 8);
        let src = buffer_with(GL_COPY_READ_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let dst = buffer_with(GL_COPY_WRITE_BUFFER, &[0; 8]);
        // SAFETY: plain GL call.
        unsafe { glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, 2, 4, 3) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(contents(&gl, dst), [0, 0, 0, 0, 3, 4, 5, 0]);
        assert_eq!(contents(&gl, src), [1, 2, 3, 4, 5, 6, 7, 8], "the source is untouched");
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn copy_buffer_sub_data_refuses_what_the_spec_refuses() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_COPY_READ_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        buffer_with(GL_COPY_WRITE_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls.
        unsafe {
            glCopyBufferSubData(GL_TEXTURE_2D, GL_COPY_WRITE_BUFFER, 0, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "not a buffer target");
            glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, -1, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "a negative offset");
            glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, 6, 0, 4);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "past the end of the source");
            /* the same buffer, ranges that overlap (ES 3.0 2.9.5) */
            glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_READ_BUFFER, 0, 2, 4);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_READ_BUFFER, 0, 4, 4);
            assert_eq!(gl.error(), GL_NO_ERROR, "the same buffer, ranges that do not");
        }
    }

    #[test]
    fn get_buffer_pointerv_answers_the_map_pointer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        let mut sentinel = 0u8;
        let mut p: *mut c_void = &mut sentinel as *mut u8 as *mut c_void;
        // SAFETY: room for one pointer.
        unsafe {
            glGetBufferPointerv(GL_ARRAY_BUFFER, GL_BUFFER_MAP_POINTER, &mut p);
            assert!(p.is_null(), "not mapped");
            let m = glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT);
            assert!(!m.is_null());
            glGetBufferPointerv(GL_ARRAY_BUFFER, GL_BUFFER_MAP_POINTER, &mut p);
            assert_eq!(p, m);
            glGetBufferPointerv(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, &mut p);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "not a pointer query");
            glUnmapBuffer(GL_ARRAY_BUFFER);
        }
        assert_eq!(gl.ctx().buffer_record(h).unwrap().mapped, core::ptr::null_mut());
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_pixel_transfer_takes_its_pointer_as_an_offset_into_a_bound_buffer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_PIXEL_UNPACK_BUFFER, &[0; 64]);
        let base = gl.ctx().buffer_record(h).unwrap().mem.cpu;
        let c = gl.ctx();
        assert_eq!(
            pixel_buffer_resolve(c, false, 16 as *const c_void, 8, "test"),
            // SAFETY: inside the 64-byte allocation.
            Some(unsafe { (base as *const u8).add(16) } as *const c_void)
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* an offset past the end is caught here rather than walked off */
        assert_eq!(pixel_buffer_resolve(gl.ctx(), false, 60 as *const c_void, 8, "test"), None);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        assert_eq!(pixel_buffer_resolve(gl.ctx(), false, 65 as *const c_void, 0, "test"), None);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        /* the pack binding is a different one, and it is unbound */
        let p = 123 as *const c_void;
        assert_eq!(pixel_buffer_resolve(gl.ctx(), true, p, 8, "test"), Some(p), "no buffer: a client address");
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_mapped_buffer_is_not_a_pixel_transfer_source() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_PIXEL_UNPACK_BUFFER, &[0; 64]);
        // SAFETY: plain GL call.
        assert!(!unsafe { glMapBufferRange(GL_PIXEL_UNPACK_BUFFER, 0, 8, GL_MAP_WRITE_BIT) }.is_null());
        assert_eq!(pixel_buffer_resolve(gl.ctx(), false, core::ptr::null(), 0, "test"), None);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        // SAFETY: plain GL call.
        unsafe { glUnmapBuffer(GL_PIXEL_UNPACK_BUFFER) };
    }

    #[test]
    fn binding_for_target_maps_the_two_buffer_targets() {
        let gl = TestGl::new(8, 8);
        let c = gl.ctx();
        c.bound_array_buffer = 11;
        c.bound_element_buffer = 22;
        assert_eq!(binding_for_target(c, GL_ARRAY_BUFFER).copied(), Some(11));
        assert_eq!(binding_for_target(c, GL_ELEMENT_ARRAY_BUFFER).copied(), Some(22));
        assert!(binding_for_target(c, GL_TEXTURE_2D).is_none());
        assert!(binding_for_target(c, 0).is_none());
        c.bound_array_buffer = 0;
        c.bound_element_buffer = 0;
    }

    #[test]
    fn bound_buffer_for_target_ignores_stale_names() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        let c = gl.ctx();
        assert_eq!(bound_buffer_for_target(c, GL_ARRAY_BUFFER), Ok(None), "nothing bound");
        c.bound_array_buffer = h;
        assert_eq!(bound_buffer_for_target(c, GL_ARRAY_BUFFER), Ok(Some(h as usize)));
        c.bound_array_buffer = h + 1; /* a name that is not a buffer */
        assert_eq!(bound_buffer_for_target(c, GL_ARRAY_BUFFER), Ok(None));
        assert_eq!(bound_buffer_for_target(c, GL_FRAMEBUFFER), Err(()));
        c.bound_array_buffer = 0;
    }

    /* ---- gen / bind / is / delete -------------------------------------------- */

    #[test]
    fn gen_returns_distinct_nonzero_names() {
        let gl = TestGl::new(8, 8);
        let mut names = [0; 5];
        // SAFETY: room for five names.
        unsafe { glGenBuffers(5, names.as_mut_ptr()) };
        for (i, a) in names.iter().enumerate() {
            assert_ne!(*a, 0);
            assert!(!names[..i].contains(a), "{names:?}");
        }
        let more = gen1();
        assert!(!names.contains(&more), "an unbound generated name stays reserved");
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.mem_events().is_empty(), "no storage before glBufferData");
    }

    #[test]
    fn gen_negative_count_is_invalid_value() {
        let gl = TestGl::new(8, 8);
        let mut name = 77;
        // SAFETY: nothing is written for n < 0.
        unsafe { glGenBuffers(-1, &mut name) };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(name, 77);
    }

    #[test]
    fn gen_zero_names_or_null_pointer_is_a_no_op() {
        let gl = TestGl::new(8, 8);
        let mut name = 77;
        // SAFETY: nothing is written for n = 0; null is tolerated.
        unsafe {
            glGenBuffers(0, &mut name);
            glGenBuffers(3, core::ptr::null_mut());
        }
        assert_eq!(name, 77);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(buffer_table::live_slots(gl.ctx().group).count(), 0);
    }

    /// Past the last name glGenBuffers writes 0 for each name it could not
    /// make and raises GL_OUT_OF_MEMORY; the names it made are valid, the
    /// lowest first, past `GlObjects::buffers` too.
    #[test]
    fn gen_runs_out_of_names_with_out_of_memory() {
        let gl = TestGl::new(8, 8);
        let mut names = std::vec![0 as GLuint; MAX_BUFFER_NAMES + 1];
        // SAFETY: room for every name asked for.
        unsafe { glGenBuffers(names.len() as GLsizei, names.as_mut_ptr()) };
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        /* name 0 is never handed out, so MAX_BUFFER_NAMES - 1 names exist */
        let (made, rest) = names.split_at(MAX_BUFFER_NAMES - 1);
        assert!(made.iter().enumerate().all(|(i, &h)| h == i as GLuint + 1), "lowest names first");
        assert_eq!(rest, [0, 0], "names that could not be made are 0");

        /* deleting one makes exactly that name available again, in the
         * context's table and on the heap alike */
        for victim in [made[100], made[9000]] {
            let mut again = [0; 2];
            // SAFETY: valid name arrays.
            unsafe {
                glDeleteBuffers(1, &victim);
                glGenBuffers(1, again.as_mut_ptr());
            }
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(again[0], victim);
            // SAFETY: room for one name.
            unsafe { glGenBuffers(1, &mut again[1]) };
            assert_eq!(again[1], 0);
            assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        }
    }

    /// A name past `GlObjects::buffers` that is deleted gives its storage
    /// back and is the next one made, as a new buffer: no storage, no data,
    /// not a buffer object until it is bound.
    #[test]
    fn a_deleted_heap_name_is_reused_as_a_new_buffer() {
        let gl = TestGl::new(8, 8);
        let mut names = std::vec![0 as GLuint; 2 * MAX_BUFFERS];
        // SAFETY: room for every name.
        unsafe { glGenBuffers(names.len() as GLsizei, names.as_mut_ptr()) };
        let h = names[MAX_BUFFERS + 100];
        assert!(h as usize > MAX_BUFFERS);
        // SAFETY: plain GL calls; 8 bytes of data.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 8, [5u8; 8].as_ptr().cast(), GL_STATIC_DRAW);
        }
        let gpu = gl.ctx().buffer(h).unwrap().mem.gpu;
        gl.mem_events();
        // SAFETY: one valid name.
        unsafe { glDeleteBuffers(1, &h) };
        assert_eq!(gl.mem_events(), [MemEvent::Free { gpu }]);
        assert_eq!(gl.ctx().bound_array_buffer, 0);
        // SAFETY: plain GL call.
        unsafe { assert_eq!(glIsBuffer(h), GL_FALSE_B) };
        assert_eq!(gen1(), h, "the lowest free name");
        let b = gl.ctx().buffer(h).unwrap();
        assert!(b.mem.impl_.is_null() && b.size == 0 && b.target == 0, "a new buffer");
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsBuffer(h), GL_FALSE_B, "not a buffer object until bound");
            glBindBuffer(GL_ARRAY_BUFFER, h);
            assert_eq!(glIsBuffer(h), GL_TRUE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Binding a name nobody generated creates the buffer (ES 2.0 2.9), a
    /// name past `GlObjects::buffers` too: its heap chunk is taken then.
    #[test]
    fn binding_an_ungenerated_heap_name_creates_the_buffer() {
        let gl = TestGl::new(8, 8);
        let h = 3000;
        assert_eq!(buffer_table::heap_chunks(gl.ctx().group), 0);
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsBuffer(h), GL_FALSE_B);
            glBindBuffer(GL_ARRAY_BUFFER, h);
            assert_eq!(glIsBuffer(h), GL_TRUE_B);
            glBufferData(GL_ARRAY_BUFFER, 4, [1u8, 2, 3, 4].as_ptr().cast(), GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().bound_array_buffer, h, "the name is its own slot, not a far name");
        assert_eq!(buffer_table::heap_chunks(gl.ctx().group), 1);
        assert_eq!(contents(&gl, h), [1, 2, 3, 4]);
        assert_eq!(gen1(), 1, "glGenBuffers still hands out the lowest name");
    }

    /// A deleted buffer past `GlObjects::buffers` that an unbound vertex
    /// array still attaches keeps its storage (ES 3.0 D.1.2); its name bound
    /// again is a new buffer, the orphan moves to a free slot whose record is
    /// at hand, and deleting the array frees it.
    #[test]
    fn a_heap_buffer_lives_on_for_the_vertex_array_that_attaches_it() {
        use crate::gl::vao::{glBindVertexArray, glDeleteVertexArrays, glGenVertexArrays};
        use crate::gl::vertex::glVertexAttribPointer;
        let gl = TestGl::new(8, 8);
        let mut names = std::vec![0 as GLuint; MAX_BUFFERS + 64];
        let mut v = 0;
        // SAFETY: room for every name; plain GL calls; 16 bytes of data.
        unsafe {
            glGenBuffers(names.len() as GLsizei, names.as_mut_ptr());
            glGenVertexArrays(1, &mut v);
        }
        let h = names[names.len() - 1];
        assert!(h as usize > MAX_BUFFERS);
        let chunks = buffer_table::heap_chunks(gl.ctx().group);
        // SAFETY: as above.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 16, [3u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            glBindVertexArray(v);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glBindVertexArray(0);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
        }
        let (gpu, allocs) = (gl.ctx().buffer(h).unwrap().mem.gpu, gl.live_allocs());
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteBuffers(1, &h);
            assert_eq!(gl.live_allocs(), allocs, "kept for the array");
            assert_eq!(glIsBuffer(h), GL_FALSE_B);
            glBindBuffer(GL_ARRAY_BUFFER, h); /* a new buffer under the old name */
        }
        assert!(gl.ctx().buffer(h).unwrap().mem.impl_.is_null(), "the new buffer has no storage");
        assert_eq!(buffer_table::heap_chunks(gl.ctx().group), chunks, "the orphan took no chunk");
        // SAFETY: plain GL calls.
        unsafe { glBindVertexArray(v) };
        let moved = gl.ctx().attribs[0].buffer;
        assert!(moved != h && moved != 0, "the array follows its orphan");
        assert_eq!(gl.ctx().buffer_record(moved).unwrap().mem.gpu, gpu);
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArray(0);
            glDeleteVertexArrays(1, &v);
        }
        assert_eq!(gl.live_allocs(), allocs - 1, "the last holder let go");
        assert!(gl.ctx().buffer(moved).is_none());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Deleted while mapped through its cached copy, with a vertex array still
    /// holding it: no name is left to unmap, so the deletion writes what the
    /// mapping holds to the storage the array keeps.
    #[test]
    fn deleting_a_mapped_buffer_keeps_its_bytes_for_the_vertex_array() {
        use crate::gl::vao::{glBindVertexArray, glDeleteVertexArrays, glGenVertexArrays};
        use crate::gl::vertex::glVertexAttribPointer;
        let gl = TestGl::new(8, 8);
        let mut v = 0;
        let h = buffer_with(GL_ARRAY_BUFFER, &[3; 16]);
        // SAFETY: plain GL calls; the mapping holds 16 bytes.
        unsafe {
            glGenVertexArrays(1, &mut v);
            glBindVertexArray(v);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glBindVertexArray(0);
            make_busy(&gl, h, 3);
            map(0, 16, GL_MAP_WRITE_BIT)[4..8].fill(9);
            glDeleteBuffers(1, &h);
        }
        assert!(cached_copy(gl.ctx().group, h).is_some(), "kept with the orphan");
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
        assert_eq!(contents(&gl, h), [3, 3, 3, 3, 9, 9, 9, 9, 3, 3, 3, 3, 3, 3, 3, 3]);
        // SAFETY: plain GL calls.
        unsafe { glDeleteVertexArrays(1, &v) };
        assert!(cached_copy(gl.ctx().group, h).is_none(), "freed with the storage");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn is_buffer_is_false_until_the_name_is_first_bound() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsBuffer(h), GL_FALSE_B);
            glBindBuffer(GL_ARRAY_BUFFER, h);
            assert_eq!(glIsBuffer(h), GL_TRUE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn is_buffer_for_bound_deleted_zero_and_out_of_range_names() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            assert_eq!(glIsBuffer(h), GL_TRUE_B);
            assert_eq!(glIsBuffer(0), GL_FALSE_B);
            assert_eq!(glIsBuffer(h + 1), GL_FALSE_B);
            assert_eq!(glIsBuffer(MAX_BUFFERS as GLuint), GL_FALSE_B);
            assert_eq!(glIsBuffer(MAX_BUFFER_NAMES as GLuint), GL_FALSE_B);
            assert_eq!(glIsBuffer(GLuint::MAX), GL_FALSE_B);
            glDeleteBuffers(1, &h);
            assert_eq!(glIsBuffer(h), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_records_the_binding_per_target() {
        let gl = TestGl::new(8, 8);
        let (a, e) = (gen1(), gen1());
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, a);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, e);
        }
        let c = gl.ctx();
        assert_eq!((c.bound_array_buffer, c.bound_element_buffer), (a, e));
        assert_eq!(
            (c.buffer_record(a).unwrap().target, c.buffer_record(e).unwrap().target),
            (GL_ARRAY_BUFFER, GL_ELEMENT_ARRAY_BUFFER)
        );
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_ARRAY_BUFFER, 0) };
        let c = gl.ctx();
        assert_eq!((c.bound_array_buffer, c.bound_element_buffer), (0, e));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_creates_a_name_that_was_not_generated() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsBuffer(40), GL_FALSE_B);
            glBindBuffer(GL_ARRAY_BUFFER, 40);
            assert_eq!(glIsBuffer(40), GL_TRUE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().bound_array_buffer, 40);
        assert_ne!(gen1(), 40, "glGenBuffers skips a name in use");
    }

    #[test]
    fn bind_invalid_target_is_invalid_enum() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_TEXTURE_2D, h) };
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        let c = gl.ctx();
        assert_eq!((c.bound_array_buffer, c.bound_element_buffer), (0, 0));
    }

    #[test]
    fn bind_name_beyond_the_names_is_a_far_name_in_its_own_slot() {
        /* ES 2.0 binds names nobody generated (gl/names.rs): the first name
         * past the names borrows the top free slot whose record is at hand
         * (the top of GlObjects::buffers while no heap chunk is taken), not
         * the generated one */
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBindBuffer(GL_ARRAY_BUFFER, MAX_BUFFER_NAMES as GLuint);
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(glIsBuffer(MAX_BUFFER_NAMES as GLuint), GL_TRUE_B);
        }
        assert_eq!(gl.ctx().bound_array_buffer, (MAX_BUFFERS - 1) as GLuint);
        assert_eq!(buffer_table::heap_chunks(gl.ctx().group), 0, "a far name takes no heap chunk");
        assert!(gl.ctx().buffer_record(h).unwrap().used, "the generated buffer is untouched");
    }

    #[test]
    fn delete_frees_storage_unbinds_and_releases_the_name() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4]);
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, h) };
        let gpu = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        let live = gl.live_allocs();
        gl.mem_events();
        // SAFETY: one valid name.
        unsafe { glDeleteBuffers(1, &h) };
        assert_eq!(gl.mem_events(), [MemEvent::Free { gpu }]);
        assert_eq!(gl.live_allocs(), live - 1);
        let c = gl.ctx();
        assert_eq!((c.bound_array_buffer, c.bound_element_buffer), (0, 0), "bindings revert to 0");
        assert!(!c.buffer_record(h).unwrap().used);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gen1(), h, "the name is free again");
    }

    #[test]
    fn delete_leaves_other_bindings_alone() {
        let gl = TestGl::new(8, 8);
        let a = buffer_with(GL_ARRAY_BUFFER, &[1]);
        let e = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[2]);
        // SAFETY: one valid name.
        unsafe { glDeleteBuffers(1, &a) };
        let c = gl.ctx();
        assert_eq!((c.bound_array_buffer, c.bound_element_buffer), (0, e));
        assert_eq!(contents(&gl, e), [2]);
    }

    #[test]
    fn delete_ignores_zero_unknown_and_repeated_names() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[9; 16]);
        let names = [0, h, h, 300, MAX_BUFFERS as GLuint, MAX_BUFFER_NAMES as GLuint, GLuint::MAX];
        gl.mem_events();
        // SAFETY: `names` holds the seven names passed.
        unsafe { glDeleteBuffers(names.len() as GLsizei, names.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.mem_events().len(), 1, "freed exactly once");
    }

    #[test]
    fn delete_negative_count_is_invalid_value() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: nothing is read for n < 0; null is tolerated.
        unsafe {
            glDeleteBuffers(-1, &h);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glDeleteBuffers(1, core::ptr::null());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.ctx().buffer_record(h).unwrap().used);
    }

    #[test]
    fn delete_of_a_buffer_without_storage_frees_nothing() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: one valid name.
        unsafe { glDeleteBuffers(1, &h) };
        assert!(gl.mem_events().is_empty());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- glBufferData -------------------------------------------------------- */

    #[test]
    fn buffer_data_allocates_in_the_data_heap_and_uploads() {
        let gl = TestGl::new(8, 8);
        let data: Vec<u8> = (0..23).collect();
        gl.mem_events();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        let gpu = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 23, gpu }]);
        assert_eq!(gl.gpu_bytes(gpu, 23), data);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 23);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn buffer_data_through_the_element_target() {
        let gl = TestGl::new(8, 8);
        let idx: [u16; 3] = [0, 1, 0x0102];
        let bytes: Vec<u8> = idx.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let h = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &bytes);
        assert_eq!(contents(&gl, h), bytes);
        assert_eq!(gl.ctx().bound_array_buffer, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn buffer_data_null_allocates_without_uploading() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: null data is allowed.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 64, core::ptr::null(), GL_DYNAMIC_DRAW);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let b = gl.ctx().buffer_record(h).unwrap();
        assert_eq!((b.size, b.mem.size), (64, 64));
        assert_ne!(b.mem.gpu, 0);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 64);
    }

    #[test]
    fn buffer_data_null_keeps_the_old_bytes_when_the_storage_is_reused() {
        /* orphaning is only done when a kick still reads the storage */
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[5; 8]);
        gl.mem_events();
        // SAFETY: null data is allowed.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 8, core::ptr::null(), GL_STATIC_DRAW) };
        assert!(gl.mem_events().is_empty());
        assert_eq!(contents(&gl, h), [5; 8]);
    }

    #[test]
    fn buffer_data_size_zero_has_no_storage() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        gl.mem_events();
        // SAFETY: nothing is read for size 0.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 0, [1u8].as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.mem_events().is_empty());
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 0);
        assert!(gl.ctx().buffer_record(h).unwrap().mem.impl_.is_null());
    }

    #[test]
    fn buffer_data_usage_is_recorded_and_queried() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_ARRAY_BUFFER, h) };
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_USAGE), GL_STATIC_DRAW as GLint, "the initial usage");
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 0);
        for u in [GL_STREAM_DRAW, GL_DYNAMIC_DRAW, GL_STATIC_DRAW] {
            // SAFETY: null data is allowed.
            unsafe { glBufferData(GL_ARRAY_BUFFER, 4, core::ptr::null(), u) };
            assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_USAGE), u as GLint);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn buffer_data_invalid_usage_is_invalid_enum_and_keeps_the_store() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3]);
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 1, [9u8].as_ptr() as *const c_void, GL_ARRAY_BUFFER) };
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        assert_eq!(contents(&gl, h), [1, 2, 3]);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_USAGE), GL_STATIC_DRAW as GLint);
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn buffer_data_accepts_the_es3_usages() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_ARRAY_BUFFER, h) };
        for u in [GL_STREAM_READ, GL_STREAM_COPY, GL_STATIC_READ, GL_STATIC_COPY, GL_DYNAMIC_READ, GL_DYNAMIC_COPY] {
            // SAFETY: null data is allowed.
            unsafe { glBufferData(GL_ARRAY_BUFFER, 4, core::ptr::null(), u) };
            assert_eq!(gl.error(), GL_NO_ERROR, "usage 0x{u:x}");
            assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_USAGE), u as GLint);
        }
    }

    #[test]
    fn buffer_data_argument_errors() {
        let gl = TestGl::new(8, 8);
        // SAFETY: null data is allowed.
        unsafe {
            glBufferData(GL_ARRAY_BUFFER, 4, core::ptr::null(), GL_STATIC_DRAW);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "no buffer bound");
            glBufferData(GL_TEXTURE_2D, 4, core::ptr::null(), GL_STATIC_DRAW);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "not a buffer target");
        }
        let h = buffer_with(GL_ARRAY_BUFFER, &[7; 4]);
        // SAFETY: null data is allowed.
        unsafe { glBufferData(GL_ARRAY_BUFFER, -1, core::ptr::null(), GL_STATIC_DRAW) };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(contents(&gl, h), [7; 4]);
    }

    #[test]
    fn buffer_data_smaller_reuses_the_allocation() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 32]);
        let gpu = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        gl.mem_events();
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 4, [2u8; 4].as_ptr() as *const c_void, GL_STATIC_DRAW) };
        assert!(gl.mem_events().is_empty());
        assert_eq!(gl.ctx().buffer_record(h).unwrap().mem.gpu, gpu);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 4, "the GL size shrinks all the same");
        assert_eq!(contents(&gl, h), [2; 4]);
        /* and the GL size, not the allocation, bounds glBufferSubData */
        sub_data(GL_ARRAY_BUFFER, 4, &[3]);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }

    #[test]
    fn buffer_data_larger_frees_and_reallocates() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        gl.mem_events();
        let data: Vec<u8> = (100..150).collect();
        // SAFETY: `data` holds the 50 bytes named.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 50, data.as_ptr() as *const c_void, GL_STATIC_DRAW) };
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_eq!(
            gl.mem_events(),
            [MemEvent::Free { gpu: old }, MemEvent::Alloc { heap: HEAP_DATA, size: 50, gpu: new }]
        );
        assert_eq!(contents(&gl, h), data);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn buffer_data_gets_fresh_pages_while_a_kick_still_reads_the_old_ones() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 7);
        gl.mem_events();
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 8, [2u8; 8].as_ptr() as *const c_void, GL_STATIC_DRAW) };
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_ne!(new, old, "same size, but the in-flight frame keeps its bytes");
        assert_eq!(
            gl.mem_events(),
            [MemEvent::Free { gpu: old }, MemEvent::Alloc { heap: HEAP_DATA, size: 8, gpu: new }]
        );
        assert_eq!(contents(&gl, h), [2; 8]);
    }

    #[test]
    fn buffer_data_reuses_storage_once_the_kick_is_done() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        make_busy(&gl, h, 7);
        gl.set_kick_pending(7, false);
        gl.mem_events();
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 8, [2u8; 8].as_ptr() as *const c_void, GL_STATIC_DRAW) };
        assert!(gl.mem_events().is_empty());
        assert_eq!(contents(&gl, h), [2; 8]);
    }

    #[test]
    fn buffer_data_allocation_failure_is_out_of_memory() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        gl.fail_alloc_in(1);
        // SAFETY: valid data pointer.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 8, [1u8; 8].as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_SIZE), 0);
        assert!(gl.ctx().buffer_record(h).unwrap().mem.impl_.is_null());
        /* the buffer is still usable afterwards */
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 2, [3u8; 2].as_ptr() as *const c_void, GL_STATIC_DRAW) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(contents(&gl, h), [3, 3]);
    }

    #[test]
    fn a_failed_regrow_leaves_an_empty_buffer_not_a_dangling_one() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        let live = gl.live_allocs();
        gl.fail_alloc_in(1);
        // SAFETY: null data is allowed.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 4096, core::ptr::null(), GL_STATIC_DRAW) };
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gl.live_allocs(), live - 1);
        let b = gl.ctx().buffer_record(h).unwrap();
        assert_eq!((b.size, b.mem.gpu, b.mem.size), (0, 0, 0));
        sub_data(GL_ARRAY_BUFFER, 0, &[1]);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    /* ---- glBufferSubData ----------------------------------------------------- */

    #[test]
    fn sub_data_updates_only_its_range() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0, 1, 2, 3, 4, 5, 6, 7]);
        gl.mem_events();
        sub_data(GL_ARRAY_BUFFER, 3, &[0xA0, 0xA1]);
        assert_eq!(contents(&gl, h), [0, 1, 2, 0xA0, 0xA1, 5, 6, 7]);
        sub_data(GL_ARRAY_BUFFER, 0, &[0xB0]);
        sub_data(GL_ARRAY_BUFFER, 7, &[0xB7]);
        assert_eq!(contents(&gl, h), [0xB0, 1, 2, 0xA0, 0xA1, 5, 6, 0xB7]);
        assert!(gl.mem_events().is_empty(), "updated in place");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sub_data_range_errors_are_invalid_value() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[7; 8]);
        let one = [1u8; 16];
        let p = one.as_ptr() as *const c_void;
        for (off, size) in [(-1, 1), (0, -1), (8, 1), (0, 9), (5, 4), (9, 0)] {
            // SAFETY: `one` holds every size passed.
            unsafe { glBufferSubData(GL_ARRAY_BUFFER, off, size, p) };
            assert_eq!(gl.error(), GL_INVALID_VALUE, "offset {off} size {size}");
        }
        assert_eq!(contents(&gl, h), [7; 8]);
    }

    #[test]
    /* a BUG test until upstream fixed it (7e76640) */
    fn sub_data_offset_plus_size_overflow_is_invalid_value() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[7; 8]);
        /* null data: the call must fail on the range alone, and cannot write anywhere if it does not */
        // SAFETY: null data is never dereferenced.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, GLintptr::MAX, 1, core::ptr::null()) };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }

    #[test]
    fn sub_data_of_the_whole_buffer_and_of_nothing() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[7; 4]);
        sub_data(GL_ARRAY_BUFFER, 0, &[1, 2, 3, 4]);
        sub_data(GL_ARRAY_BUFFER, 4, &[]); /* zero bytes at the end are in range */
        // SAFETY: null data is tolerated.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 4, core::ptr::null()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(contents(&gl, h), [1, 2, 3, 4]);
    }

    #[test]
    fn sub_data_target_and_binding_errors() {
        let gl = TestGl::new(8, 8);
        sub_data(GL_TEXTURE_2D, 0, &[1]);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        sub_data(GL_ARRAY_BUFFER, 0, &[1]);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing bound");
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_ARRAY_BUFFER, h) };
        sub_data(GL_ARRAY_BUFFER, 0, &[1]);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no data store yet");
    }

    #[test]
    fn sub_data_copies_on_write_while_a_kick_reads_the_buffer() {
        let gl = TestGl::new(8, 8);
        let data: Vec<u8> = (0..600).map(|i| (i % 251) as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 3);
        gl.mem_events();

        sub_data(GL_ARRAY_BUFFER, 10, &[0xEE; 5]);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_ne!(new, old);
        /* the old storage is retired for the next busy write, not freed */
        assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 600, gpu: new }]);
        let mut want = data.clone();
        want[10..15].fill(0xEE);
        /* the CPU view: the carried bytes reach the GPU only with a flush,
         * see sub_data_copy_on_write_flushes_the_carried_bytes */
        assert_eq!(gl.cpu_view(new, 600), want, "the untouched bytes moved with the buffer");
        assert_eq!(gl.gpu_bytes(new + 10, 5), [0xEE; 5]);
        assert_eq!(gl.ctx().buffer_record(h).unwrap().last_use, 0, "the fresh pages are not in use");

        /* the next update goes in place */
        sub_data(GL_ARRAY_BUFFER, 0, &[1]);
        assert!(gl.mem_events().is_empty());
    }

    #[test]
    fn sub_data_copy_on_write_flushes_the_carried_bytes() {
        let gl = TestGl::new(8, 8);
        let data: Vec<u8> = (0..600).map(|i| (i % 251) as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        make_busy(&gl, h, 3);
        sub_data(GL_ARRAY_BUFFER, 10, &[0xEE; 5]);
        let mut want = data.clone();
        want[10..15].fill(0xEE);
        assert_eq!(contents(&gl, h), want, "what the GPU reads");
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_eq!(gl.unflushed(new, 600), None);
    }

    #[test]
    fn sub_data_copy_on_write_allocation_failure_is_out_of_memory() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[4; 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 3);
        gl.fail_alloc_in(1);
        sub_data(GL_ARRAY_BUFFER, 0, &[9; 8]);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gl.ctx().buffer_record(h).unwrap().mem.gpu, old);
        assert_eq!(contents(&gl, h), [4; 8], "the frame in flight still sees its data");
    }

    #[test]
    fn a_draw_stamps_the_vertex_buffer_with_the_current_kick() {
        let gl = TestGl::new(16, 16);
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        let bytes: Vec<u8> = verts.iter().flat_map(|f| f.to_ne_bytes()).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &bytes);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        // SAFETY: plain GL calls; the attribute reads the bound buffer.
        unsafe {
            use crate::gl::{draw::*, program::*, state::*, vertex::*};
            glFlush(); /* the mock's kick ids start at 0 = "never used" */
            glUseProgram(prog);
            for i in 0..2 {
                /* both VS inputs read the VBO, so nothing is staged in draw.rs' scratch */
                glVertexAttribPointer(i, 4, GL_FLOAT, 0, 0, core::ptr::null());
                glEnableVertexAttribArray(i);
            }
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let draws = gl.draws();
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].draw.attribs[0].buffer_gpu, old, "fetched in place");
        assert_eq!(gl.ctx().buffer_record(h).unwrap().last_use, 1);

        /* while that kick runs, an update must not touch the bytes it reads */
        gl.set_kick_pending(1, true);
        sub_data(GL_ARRAY_BUFFER, 0, &[0; 4]);
        assert_ne!(gl.ctx().buffer_record(h).unwrap().mem.gpu, old);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- glGetBufferParameteriv ---------------------------------------------- */

    #[test]
    fn get_buffer_parameter_errors() {
        let gl = TestGl::new(8, 8);
        assert_eq!(param(GL_TEXTURE_2D, GL_BUFFER_SIZE), -1);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        assert_eq!(param(GL_ELEMENT_ARRAY_BUFFER, GL_BUFFER_SIZE), -1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing bound");
        buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[1, 2]);
        assert_eq!(param(GL_ELEMENT_ARRAY_BUFFER, GL_BUFFER_SIZE), 2);
        assert_eq!(param(GL_ELEMENT_ARRAY_BUFFER, GL_VIEWPORT), -1);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "unknown pname");
        // SAFETY: null is tolerated.
        unsafe { glGetBufferParameteriv(GL_ELEMENT_ARRAY_BUFFER, GL_BUFFER_SIZE, core::ptr::null_mut()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn get_buffer_parameter_reports_the_mapping() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAPPED), 0);
        // SAFETY: plain GL calls.
        unsafe { glMapBufferRange(GL_ARRAY_BUFFER, 4, 8, GL_MAP_WRITE_BIT) };
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAPPED), 1);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_ACCESS_FLAGS), GL_MAP_WRITE_BIT as GLint);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAP_OFFSET), 4);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAP_LENGTH), 8);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- mapping ------------------------------------------------------------- */

    #[test]
    fn map_write_unmap_writes_through_to_the_store() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0, 1, 2, 3, 4, 5, 6, 7]);
        // SAFETY: the mapping is valid for the 4 bytes asked for until glUnmapBuffer.
        unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, 2, 4, GL_MAP_WRITE_BIT) as *mut u8;
            assert!(!p.is_null());
            core::slice::from_raw_parts_mut(p, 4).copy_from_slice(&[0xC2, 0xC3, 0xC4, 0xC5]);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
        }
        assert_eq!(contents(&gl, h), [0, 1, 0xC2, 0xC3, 0xC4, 0xC5, 6, 7]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn map_read_sees_the_buffer_contents_at_the_offset() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[10, 11, 12, 13, 14]);
        // SAFETY: the mapping is valid for the 3 bytes asked for until glUnmapBuffer.
        unsafe {
            let p = glMapBufferRange(GL_ELEMENT_ARRAY_BUFFER, 1, 3, GL_MAP_READ_BIT) as *const u8;
            assert!(!p.is_null());
            assert_eq!(core::slice::from_raw_parts(p, 3), [11, 12, 13]);
            assert_eq!(glUnmapBuffer(GL_ELEMENT_ARRAY_BUFFER), GL_TRUE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn map_records_and_unmap_clears_the_mapping_state() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        let access = GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_RANGE_BIT;
        // SAFETY: plain GL calls.
        let p = unsafe { glMapBufferRange(GL_ARRAY_BUFFER, 4, 12, access) };
        let b = gl.ctx().buffer_record(h).unwrap();
        assert_eq!(b.mapped, p);
        assert_eq!(p as usize, b.mem.cpu as usize + 4);
        assert_eq!((b.map_off, b.map_len, b.map_access), (4, 12, access));
        // SAFETY: plain GL calls.
        unsafe { glUnmapBuffer(GL_ARRAY_BUFFER) };
        let b = gl.ctx().buffer_record(h).unwrap();
        assert!(b.mapped.is_null());
        assert_eq!((b.map_off, b.map_len, b.map_access), (0, 0, 0));
    }

    #[test]
    fn map_range_errors_are_invalid_value() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        for (off, len) in [(-1, 4), (0, -1), (0, 9), (8, 1), (5, 4)] {
            // SAFETY: plain GL calls.
            let p = unsafe { glMapBufferRange(GL_ARRAY_BUFFER, off, len, GL_MAP_READ_BIT) };
            assert!(p.is_null(), "offset {off} length {len}");
            assert_eq!(gl.error(), GL_INVALID_VALUE, "offset {off} length {len}");
        }
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
    }

    #[test]
    fn map_of_zero_length_is_invalid_operation() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 0, GL_MAP_READ_BIT).is_null()) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn map_access_flag_combinations_are_validated() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        for access in [
            0,
            GL_MAP_INVALIDATE_RANGE_BIT,
            GL_MAP_READ_BIT | GL_MAP_INVALIDATE_RANGE_BIT,
            GL_MAP_READ_BIT | GL_MAP_INVALIDATE_BUFFER_BIT,
            GL_MAP_READ_BIT | GL_MAP_UNSYNCHRONIZED_BIT,
            GL_MAP_READ_BIT | GL_MAP_FLUSH_EXPLICIT_BIT,
        ] {
            // SAFETY: plain GL calls.
            unsafe {
                let p = glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, access);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "access 0x{access:x}");
                assert!(p.is_null(), "access 0x{access:x}");
            }
        }
        // SAFETY: plain GL calls.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT | 0x8000).is_null()) };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "unknown access bits");
    }

    #[test]
    fn map_without_read_or_write_fails() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_UNSYNCHRONIZED_BIT).is_null()) };
        assert_ne!(gl.error(), GL_NO_ERROR);
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
    }

    #[test]
    fn map_target_binding_and_state_errors() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls.
        unsafe {
            assert!(glMapBufferRange(GL_TEXTURE_2D, 0, 1, GL_MAP_READ_BIT).is_null());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 1, GL_MAP_READ_BIT).is_null());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing bound");
        }
        buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls.
        unsafe {
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 4, GL_MAP_READ_BIT).is_null());
            assert!(glMapBufferRange(GL_ARRAY_BUFFER, 4, 4, GL_MAP_READ_BIT).is_null());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "already mapped");
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 4, 4, GL_MAP_READ_BIT).is_null(), "mappable again");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn map_for_write_copies_on_write_while_a_kick_reads_the_buffer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 5);
        gl.mem_events();
        // SAFETY: the mapping is valid for the 2 bytes asked for until glUnmapBuffer.
        unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, 6, 2, GL_MAP_WRITE_BIT) as *mut u8;
            assert!(!p.is_null());
            *p = 0x77;
            glUnmapBuffer(GL_ARRAY_BUFFER);
        }
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_ne!(new, old);
        /* the old storage is kept for a later map, not freed */
        assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 8, gpu: new }]);
        assert_eq!(contents(&gl, h), [1, 2, 3, 4, 5, 6, 0x77, 8]);
        assert_eq!(gl.ctx().buffer_record(h).unwrap().last_use, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        // SAFETY: plain GL call.
        unsafe { glDeleteBuffers(1, &h) };
        assert_eq!(
            gl.mem_events(),
            [MemEvent::Free { gpu: old }, MemEvent::Free { gpu: new }],
            "both go with the buffer"
        );
    }

    #[test]
    fn map_with_invalidate_buffer_skips_the_copy() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[9; 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 5);
        // SAFETY: plain GL calls.
        unsafe {
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT).is_null());
            glUnmapBuffer(GL_ARRAY_BUFFER);
        }
        assert_ne!(gl.ctx().buffer_record(h).unwrap().mem.gpu, old);
        /* the contents are undefined: only that nothing was copied is checked */
        assert!(!gl.cache_ops().iter().any(|o| matches!(*o, CacheOp::Invd { gpu, .. } if gpu == old)));
        assert_ne!(contents(&gl, h), [9; 8], "old bytes not carried over");
    }

    #[test]
    fn map_for_read_never_moves_a_busy_buffer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[9; 8]);
        make_busy(&gl, h, 5);
        gl.mem_events();
        // SAFETY: plain GL calls.
        unsafe {
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_READ_BIT).is_null());
            glUnmapBuffer(GL_ARRAY_BUFFER);
        }
        assert!(gl.mem_events().is_empty());
        assert_eq!(gl.ctx().buffer_record(h).unwrap().last_use, 5);
    }

    #[test]
    fn map_copy_on_write_allocation_failure_is_out_of_memory() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[9; 8]);
        make_busy(&gl, h, 5);
        gl.fail_alloc_in(1);
        // SAFETY: plain GL calls.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT).is_null()) };
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
        assert_eq!(contents(&gl, h), [9; 8]);
    }

    #[test]
    fn flush_mapped_range_needs_an_explicit_flush_mapping() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        // SAFETY: plain GL calls.
        unsafe {
            glFlushMappedBufferRange(GL_TEXTURE_2D, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not mapped");
            glMapBufferRange(GL_ARRAY_BUFFER, 0, 16, GL_MAP_WRITE_BIT);
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 0, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "mapped without FLUSH_EXPLICIT");
        }
    }

    #[test]
    fn flush_mapped_range_is_relative_to_the_mapping() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        // SAFETY: plain GL calls.
        unsafe {
            glMapBufferRange(GL_ARRAY_BUFFER, 8, 8, GL_MAP_WRITE_BIT | GL_MAP_FLUSH_EXPLICIT_BIT);
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 0, 8);
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 7, 1);
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 8, 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            for (off, len) in [(-1, 1), (0, -1), (0, 9), (8, 1), (4, 5)] {
                glFlushMappedBufferRange(GL_ARRAY_BUFFER, off, len);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "offset {off} length {len}");
            }
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
        }
    }

    #[test]
    fn unmap_errors() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glUnmapBuffer(GL_TEXTURE_2D), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing bound");
        }
        buffer_with(GL_ARRAY_BUFFER, &[0; 4]);
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not mapped");
            glMapBufferRange(GL_ARRAY_BUFFER, 0, 4, GL_MAP_READ_BIT);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "unmapped twice");
        }
    }

    #[test]
    fn buffer_data_unmaps_a_mapped_buffer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls; the stale mapping is never dereferenced.
        unsafe {
            glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT);
            glBufferData(GL_ARRAY_BUFFER, 4096, core::ptr::null(), GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
        // SAFETY: plain GL calls.
        unsafe { assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT).is_null()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sub_data_on_a_mapped_buffer_is_invalid_operation() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls.
        unsafe { glMapBufferRange(GL_ARRAY_BUFFER, 0, 4, GL_MAP_READ_BIT) };
        sub_data(GL_ARRAY_BUFFER, 4, &[1; 4]);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        assert_eq!(contents(&gl, h), [0; 8]);
    }

    #[test]
    fn delete_of_a_mapped_buffer_releases_it() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        let live = gl.live_allocs();
        // SAFETY: plain GL calls; the mapping is not used after the delete.
        unsafe {
            glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT);
            glDeleteBuffers(1, &h);
        }
        assert_eq!(gl.live_allocs(), live - 1);
        assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null(), "the slot is reset for the next owner");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- hostile offsets, unaligned pointers (fix round 2) ------------------- */

    #[test]
    fn sub_data_map_and_flush_offsets_that_would_wrap_are_refused() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 32]);
        let huge = [GLintptr::MAX, GLintptr::MAX - 8, -1, GLintptr::MIN];
        for off in huge {
            sub_data(GL_ARRAY_BUFFER, off, &[9; 8]);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "sub_data offset {off}");
            // SAFETY: plain GL calls; nothing is read for a refused range.
            unsafe {
                glBufferSubData(GL_ARRAY_BUFFER, 8, off, [0u8; 8].as_ptr() as *const c_void);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "sub_data size {off}");
                assert!(glMapBufferRange(GL_ARRAY_BUFFER, off, 8, GL_MAP_READ_BIT).is_null());
                assert_eq!(gl.error(), GL_INVALID_VALUE, "map offset {off}");
                assert!(glMapBufferRange(GL_ARRAY_BUFFER, 8, off, GL_MAP_READ_BIT).is_null());
                assert_ne!(gl.error(), GL_NO_ERROR, "map length {off}");
            }
        }
        // SAFETY: plain GL calls.
        unsafe { glMapBufferRange(GL_ARRAY_BUFFER, 0, 32, GL_MAP_WRITE_BIT | GL_MAP_FLUSH_EXPLICIT_BIT) };
        for off in huge {
            // SAFETY: plain GL calls.
            unsafe {
                glFlushMappedBufferRange(GL_ARRAY_BUFFER, off, 8);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "flush offset {off}");
                glFlushMappedBufferRange(GL_ARRAY_BUFFER, 8, off);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "flush length {off}");
            }
        }
        // SAFETY: plain GL call.
        unsafe { glUnmapBuffer(GL_ARRAY_BUFFER) };
        assert_eq!(contents(&gl, h), [1; 32], "nothing was written");
        assert!(gl.take_faults().is_empty());
    }

    #[test]
    fn names_and_parameters_take_misaligned_pointers() {
        let gl = TestGl::new(8, 8);
        let mut buf = [0u8; 1 + 2 * 4];
        let p = buf[1..].as_mut_ptr() as *mut GLuint;
        // SAFETY: `p` has room for two names (unaligned).
        unsafe { glGenBuffers(2, p) };
        let a = u32::from_ne_bytes(buf[1..5].try_into().unwrap());
        let b = u32::from_ne_bytes(buf[5..9].try_into().unwrap());
        assert!(a != 0 && b != 0 && a != b);
        // SAFETY: as above.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, a);
            glBufferData(GL_ARRAY_BUFFER, 8, core::ptr::null(), GL_STATIC_DRAW);
            glGetBufferParameteriv(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, buf[1..].as_mut_ptr() as *mut GLint);
        }
        assert_eq!(i32::from_ne_bytes(buf[1..5].try_into().unwrap()), 8);
        // SAFETY: `p` holds the two names again.
        unsafe {
            buf[1..5].copy_from_slice(&a.to_ne_bytes());
            buf[5..9].copy_from_slice(&b.to_ne_bytes());
            glDeleteBuffers(2, p as *const GLuint);
            assert_eq!(glIsBuffer(a), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn buffer_data_reports_a_failing_clear_of_fresh_storage() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let h = gen1();
        gl.fail_gpu_write_in(1);
        // SAFETY: null data is allowed.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 16, core::ptr::null(), GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        let b = gl.ctx().buffer_record(h).unwrap();
        assert!(b.mem.impl_.is_null() && b.size == 0, "no store rather than one full of pool leftovers");
    }

    #[test]
    fn a_map_with_invalidate_buffer_hands_out_cleared_pages() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[9; 8]);
        make_busy(&gl, h, 5);
        // SAFETY: the mapping is valid for the 8 bytes asked for.
        let m = unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT);
            assert!(!p.is_null());
            core::slice::from_raw_parts(p as *const u8, 8)
        };
        assert_eq!(m, [0; 8], "no pool leftovers");
        // SAFETY: plain GL call.
        unsafe { glUnmapBuffer(GL_ARRAY_BUFFER) };
    }

    /* ---- the binding history (bring-up debug) -------------------------------- */

    fn dumped_history(gl: &TestGl) -> String {
        gl.logs();
        gl_debug_dump_bind_hist();
        let lines = gl.logs();
        assert!(lines.iter().all(|l| l.starts_with("  hist:")), "{lines:?}");
        lines.iter().map(|l| l.trim_start_matches("  hist:")).collect()
    }

    #[test]
    fn bind_history_records_binds_and_deletes_in_order() {
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, h);
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glDeleteBuffers(1, &h);
        }
        gl_debug_bind_hist(3, 2);
        gl_debug_bind_hist(9, 1); /* an unknown op prints as "?" */
        let hist = dumped_history(&gl);
        let want = std::format!(" bind-elem:{h} bind-array:{h} delete:{h} bind-vao:2 ?:1");
        assert!(hist.ends_with(&want), "{hist}");
    }

    #[test]
    fn bind_history_keeps_the_last_48_events() {
        let gl = TestGl::new(8, 8);
        for i in 0..60 {
            gl_debug_bind_hist(4, 1000 + i);
        }
        let hist = dumped_history(&gl);
        let entries: Vec<&str> = hist.split_whitespace().collect();
        assert_eq!(entries.len(), BIND_HIST_LEN);
        assert_eq!(entries[0], "bind-array:1012", "the oldest 12 were overwritten");
        assert_eq!(entries[BIND_HIST_LEN - 1], "bind-array:1059");
    }

    #[test]
    fn an_invalid_bind_target_is_not_recorded() {
        let gl = TestGl::new(8, 8);
        gl_debug_bind_hist(4, 4242);
        // SAFETY: plain GL calls.
        unsafe { glBindBuffer(GL_TEXTURE_2D, 17) };
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        assert!(dumped_history(&gl).ends_with(" bind-array:4242"));
    }

    /* ---- cache maintenance: what the GPU reads is flushed, what the CPU reads is invalidated ---- */

    fn gpu_of(gl: &TestGl, h: GLuint) -> u64 {
        gl.ctx().buffer_record(h).unwrap().mem.gpu
    }

    /// Map `[offset, offset + length)` of the buffer bound to GL_ARRAY_BUFFER.
    fn map(offset: GLintptr, length: GLsizeiptr, access: GLbitfield) -> &'static mut [u8] {
        // SAFETY: plain GL call; a successful map hands out `length` bytes.
        unsafe {
            let p = glMapBufferRange(GL_ARRAY_BUFFER, offset, length, access);
            assert!(!p.is_null(), "map {offset} {length} 0x{access:x}");
            core::slice::from_raw_parts_mut(p as *mut u8, length as usize)
        }
    }

    fn unmap() {
        // SAFETY: plain GL call.
        assert_eq!(unsafe { glUnmapBuffer(GL_ARRAY_BUFFER) }, GL_TRUE_B);
    }

    #[test]
    fn buffer_data_flushes_exactly_the_uploaded_bytes() {
        let gl = TestGl::new(8, 8);
        let data: Vec<u8> = (1..=23).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        let gpu = gpu_of(&gl, h);
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 23 }]);
        assert_eq!(gl.unflushed(gpu, 23), None);
        /* reusing the storage: the new bytes are flushed too */
        // SAFETY: valid data pointer.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 4, [7u8; 4].as_ptr() as *const c_void, GL_STATIC_DRAW) };
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 4 }]);
        assert_eq!(contents(&gl, h), [7; 4]);
    }

    #[test]
    fn buffer_data_without_data_clears_fresh_storage_and_publishes_it() {
        /* GL leaves the contents undefined, but they must not be what the
         * pool held before (the Zephyr / bare-metal pools are not zeroed) */
        let gl = TestGl::new(8, 8);
        let h = gen1();
        // SAFETY: null data is allowed.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 16, core::ptr::null(), GL_STATIC_DRAW);
        }
        let gpu = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 16 }]);
        assert_eq!(contents(&gl, h), [0; 16], "no pool leftovers");
        assert_eq!(gl.unflushed(gpu, 16), None);
        /* storage that is reused keeps the buffer's own bytes (no memset) */
        sub_data(GL_ARRAY_BUFFER, 0, &[7; 16]);
        gl.cache_ops();
        // SAFETY: null data is allowed.
        unsafe { glBufferData(GL_ARRAY_BUFFER, 8, core::ptr::null(), GL_STATIC_DRAW) };
        assert!(gl.cache_ops().is_empty());
        assert_eq!(contents(&gl, h), [7; 8]);
    }

    #[test]
    fn buffer_data_without_a_cpu_view_clears_fresh_storage_too() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let h = gen1();
        // SAFETY: null data is allowed.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 700, core::ptr::null(), GL_STATIC_DRAW);
            /* three chunks */
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(contents(&gl, h), std::vec![0u8; 700]);
    }

    #[test]
    fn sub_data_flushes_exactly_the_updated_range() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        let gpu = gpu_of(&gl, h);
        gl.cache_ops();
        sub_data(GL_ARRAY_BUFFER, 5, &[1, 2, 3]);
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 5, len: 3 }]);
        assert_eq!(contents(&gl, h)[4..9], [0, 1, 2, 3, 0], "the GPU sees the update");
    }

    #[test]
    fn map_for_read_invalidates_the_mapped_range_first() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let gpu = gpu_of(&gl, h);
        gl.cache_ops();
        assert_eq!(map(2, 4, GL_MAP_READ_BIT), [3, 4, 5, 6]);
        assert_eq!(gl.cache_ops(), [CacheOp::Invd { gpu, off: 2, len: 4 }]);
        unmap();
        assert!(gl.cache_ops().is_empty(), "a read mapping publishes nothing");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn map_for_write_leaves_the_cache_alone_until_the_unmap_flushes_the_range() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        let gpu = gpu_of(&gl, h);
        gl.cache_ops();
        map(2, 4, GL_MAP_WRITE_BIT).copy_from_slice(&[9, 8, 7, 6]);
        assert!(gl.cache_ops().is_empty(), "a write-only mapping is not invalidated");
        assert_eq!(gl.unflushed(gpu, 8), Some(2), "written, not yet published");
        unmap();
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 2, len: 4 }]);
        assert_eq!(contents(&gl, h), [0, 0, 9, 8, 7, 6, 0, 0]);
    }

    #[test]
    fn map_for_read_and_write_invalidates_then_flushes() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[5; 8]);
        let gpu = gpu_of(&gl, h);
        gl.cache_ops();
        let m = map(0, 8, GL_MAP_READ_BIT | GL_MAP_WRITE_BIT);
        m[7] = m[0] + 1;
        unmap();
        assert_eq!(gl.cache_ops(), [CacheOp::Invd { gpu, off: 0, len: 8 }, CacheOp::Flush { gpu, off: 0, len: 8 }]);
        assert_eq!(contents(&gl, h), [5, 5, 5, 5, 5, 5, 5, 6]);
    }

    #[test]
    fn explicit_flushes_publish_only_the_flushed_ranges() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 16]);
        let gpu = gpu_of(&gl, h);
        gl.cache_ops();
        map(4, 8, GL_MAP_WRITE_BIT | GL_MAP_FLUSH_EXPLICIT_BIT).fill(0xCC);
        // SAFETY: plain GL calls.
        unsafe {
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 1, 2); /* relative to the mapping */
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 0, 0); /* nothing */
        }
        assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 5, len: 2 }]);
        unmap();
        assert!(gl.cache_ops().is_empty(), "the unmap of an explicit-flush mapping publishes nothing more");
        let want: Vec<u8> = (0..16).map(|i| if (5..7).contains(&i) { 0xCC } else { 0 }).collect();
        assert_eq!(contents(&gl, h), want, "only the flushed bytes reach the GPU");
        assert_eq!(gl.unflushed(gpu, 16), Some(4), "the rest stays unpublished (undefined in GL)");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn map_copy_on_write_invalidates_the_old_pages_and_flushes_the_fresh_ones() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let old = gpu_of(&gl, h);
        make_busy(&gl, h, 5);
        gl.cache_ops();
        let m = map(0, 8, GL_MAP_WRITE_BIT);
        let new = gpu_of(&gl, h);
        assert_ne!(new, old);
        assert_eq!(
            gl.cache_ops(),
            [CacheOp::Invd { gpu: old, off: 0, len: 8 }, CacheOp::Flush { gpu: new, off: 0, len: 8 }]
        );
        assert_eq!(contents(&gl, h), [1, 2, 3, 4, 5, 6, 7, 8], "the carried bytes are published");
        m[0] = 0x10;
        unmap();
        assert_eq!(contents(&gl, h)[0], 0x10);
        assert_eq!(gl.gpu_bytes(old, 8), [1, 2, 3, 4, 5, 6, 7, 8], "the kick in flight keeps its bytes");
    }

    #[test]
    fn a_draw_between_updates_sees_each_update_published() {
        let gl = TestGl::new(16, 16);
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        let bytes: Vec<u8> = verts.iter().flat_map(|f| f.to_ne_bytes()).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &bytes);
        // SAFETY: plain GL calls; the attributes read the bound buffer.
        unsafe {
            use crate::gl::{draw::*, program::*, state::*, vertex::*};
            glUseProgram(prog);
            for i in 0..2 {
                glVertexAttribPointer(i, 4, GL_FLOAT, 0, 0, core::ptr::null());
                glEnableVertexAttribArray(i);
            }
            glDrawArrays(GL_TRIANGLES, 0, 3);
            /* the frame being recorded reads the buffer: the update moves it
             * (the whole buffer, see sub_data_copy_on_write_flushes_the_carried_bytes) */
            let mut next = bytes.clone();
            next[..4].copy_from_slice(&2.0f32.to_ne_bytes());
            sub_data(GL_ARRAY_BUFFER, 0, &next);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glFinish();
        }
        /* the mock checked both draws' vertices for unflushed bytes and for changes before the kick ran */
        let draws = gl.draws();
        assert_eq!(draws.len(), 2);
        assert_ne!(draws[0].draw.attribs[0].buffer_gpu, draws[1].draw.attribs[0].buffer_gpu);
        assert_eq!(gl.gpu_bytes(draws[1].draw.attribs[0].buffer_gpu, 4), 2.0f32.to_ne_bytes());
        assert_eq!(gl.gpu_bytes(draws[0].draw.attribs[0].buffer_gpu, 4), (-1.0f32).to_ne_bytes());
        assert_eq!(gl.ctx().buffer_record(h).unwrap().last_use, 1, "the second draw stamped the fresh pages");
    }

    /* ---- platforms without a CPU view of GPU memory ---- */

    #[test]
    fn buffer_data_without_a_cpu_view_uploads_through_gpu_write() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let data: Vec<u8> = (10..40).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        assert!(gl.ctx().buffer_record(h).unwrap().mem.cpu.is_null());
        assert_eq!(contents(&gl, h), data);
        sub_data(GL_ARRAY_BUFFER, 28, &[1, 2]);
        assert_eq!(contents(&gl, h)[26..], [36, 37, 1, 2]);
        assert!(gl.cache_ops().is_empty(), "no mapping, nothing to flush");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sub_data_copy_on_write_without_a_cpu_view_bounces_every_chunk() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        /* three chunks of the 512-byte bounce buffer, the last one partial */
        let data: Vec<u8> = (0..1300).map(|i| (i % 253) as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        let old = gpu_of(&gl, h);
        make_busy(&gl, h, 3);
        sub_data(GL_ARRAY_BUFFER, 1290, &[0xEE; 5]);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_ne!(gpu_of(&gl, h), old);
        let mut want = data.clone();
        want[1290..1295].fill(0xEE);
        assert_eq!(contents(&gl, h), want);
        assert_eq!(gl.gpu_bytes(old, 1300), data, "the kick in flight keeps its bytes");
    }

    #[test]
    fn sub_data_copy_on_write_into_unmapped_fresh_pages_bounces_too() {
        let gl = TestGl::new(8, 8);
        let data: Vec<u8> = (0..600).map(|i| (i % 7) as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data); /* mapped */
        make_busy(&gl, h, 3);
        gl.set_cpu_mapping(false); /* the fresh pages are not */
        sub_data(GL_ARRAY_BUFFER, 0, &[0xEE]);
        assert!(gl.ctx().buffer_record(h).unwrap().mem.cpu.is_null());
        let mut want = data.clone();
        want[0] = 0xEE;
        assert_eq!(contents(&gl, h), want);
    }

    #[test]
    fn map_without_a_cpu_view_is_out_of_memory() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        // SAFETY: plain GL calls.
        unsafe {
            assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_READ_BIT).is_null());
            assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
            assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null());
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn map_copy_on_write_needs_mapped_fresh_pages() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        let old = gpu_of(&gl, h);
        make_busy(&gl, h, 3);
        gl.set_cpu_mapping(false);
        // SAFETY: plain GL call.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT).is_null()) };
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gpu_of(&gl, h), old, "the buffer keeps its storage");
    }

    #[test]
    fn a_refused_map_copy_on_write_releases_the_fresh_pages() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[1; 8]);
        make_busy(&gl, 1, 3);
        gl.set_cpu_mapping(false);
        let live = gl.live_allocs();
        // SAFETY: plain GL call.
        unsafe { assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 8, GL_MAP_WRITE_BIT).is_null()) };
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gl.live_allocs(), live);
    }

    #[test]
    fn a_failing_upload_is_reported() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let h = gen1();
        gl.fail_gpu_write_in(1);
        // SAFETY: valid data pointer.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glBufferData(GL_ARRAY_BUFFER, 4, [1u8; 4].as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glBufferData");
        buffer_with(GL_ARRAY_BUFFER, &[1; 4]);
        gl.fail_gpu_write_in(1);
        sub_data(GL_ARRAY_BUFFER, 0, &[2; 4]);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glBufferSubData");
    }

    #[test]
    fn a_failing_copy_on_write_bounce_is_reported_and_keeps_the_old_storage() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let data: Vec<u8> = (0..1300).map(|i| i as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &data);
        let old = gpu_of(&gl, h);
        make_busy(&gl, h, 3);
        gl.fail_gpu_read_in(2); /* the second chunk */
        sub_data(GL_ARRAY_BUFFER, 0, &[0xEE]);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gpu_of(&gl, h), old);
        assert_eq!(contents(&gl, h), data);
    }

    /* ---- GL_OES_mapbuffer -------------------------------------------------- */

    fn oes_pointer(target: GLenum) -> *mut c_void {
        let mut p = core::ptr::dangling_mut::<c_void>(); /* not null, so a call that writes nothing shows */
        // SAFETY: room for one pointer.
        unsafe { glGetBufferPointervOES(target, GL_BUFFER_MAP_POINTER_OES, &mut p) };
        p
    }

    #[test]
    fn oes_map_hands_out_the_whole_store_and_unwritten_bytes_keep_their_contents() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[0, 1, 2, 3, 4, 5, 6, 7]);
        // SAFETY: the mapping covers the whole 8-byte store until glUnmapBufferOES.
        unsafe {
            let p = glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut u8;
            assert!(!p.is_null());
            assert_eq!(p as usize, gl.ctx().buffer_record(h).unwrap().mem.cpu as usize, "offset 0");
            assert_eq!(gl.ctx().buffer_record(h).unwrap().map_len, 8, "the whole store");
            *p.add(1) = 0xA1;
            *p.add(6) = 0xA6;
            assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B);
        }
        /* OES_mapbuffer: "any portion of a mapped buffer that is not written
         * will retain its original contents" */
        assert_eq!(contents(&gl, h), [0, 0xA1, 2, 3, 4, 5, 0xA6, 7]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn oes_map_works_on_the_element_array_buffer_too() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[9, 9, 9, 9]);
        // SAFETY: the mapping covers the 4-byte store until glUnmapBufferOES.
        unsafe {
            let p = glMapBufferOES(GL_ELEMENT_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut u8;
            assert!(!p.is_null());
            *p = 1;
            assert_eq!(glUnmapBufferOES(GL_ELEMENT_ARRAY_BUFFER), GL_TRUE_B);
        }
        assert_eq!(contents(&gl, h), [1, 9, 9, 9]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn oes_map_errors() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls; no mapping is dereferenced.
        unsafe {
            assert!(glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing bound");
        }
        let h = buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls; no mapping is dereferenced.
        unsafe {
            /* the one access value; GL_MAP_WRITE_BIT and GL 2.0's READ_ONLY /
             * READ_WRITE (0x88B8, 0x88BA) are other values */
            for access in [GL_MAP_WRITE_BIT, 0x88b8, 0x88ba, 0] {
                assert!(glMapBufferOES(GL_ARRAY_BUFFER, access).is_null(), "access {access:#x}");
                assert_eq!(gl.error(), GL_INVALID_ENUM, "access {access:#x}");
            }
            /* the ES 2.0 targets only: an ES 3.0 target and a non-target */
            for target in [GL_PIXEL_UNPACK_BUFFER, GL_TEXTURE_2D] {
                assert!(glMapBufferOES(target, GL_WRITE_ONLY_OES).is_null(), "target {target:#x}");
                assert_eq!(gl.error(), GL_INVALID_ENUM, "target {target:#x}");
            }
            assert!(gl.ctx().buffer_record(h).unwrap().mapped.is_null(), "no error maps");
            assert!(!glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            assert!(glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "mapped twice");
            assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B);
        }
    }

    #[test]
    fn oes_map_of_a_zero_sized_store_is_invalid_operation() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[]);
        // SAFETY: plain GL calls.
        unsafe { assert!(glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null()) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "as ES 3.0's zero-length range");
    }

    #[test]
    fn oes_state_queries_follow_the_mapping() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        /* the extension's initial state: WRITE_ONLY_OES, FALSE, NULL */
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_ACCESS_OES), GL_WRITE_ONLY_OES as GLint);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAPPED_OES), 0);
        assert!(oes_pointer(GL_ARRAY_BUFFER).is_null());
        // SAFETY: plain GL calls.
        let p = unsafe { glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) };
        assert!(!p.is_null());
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_ACCESS_OES), GL_WRITE_ONLY_OES as GLint);
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAPPED_OES), 1);
        assert_eq!(oes_pointer(GL_ARRAY_BUFFER), p);
        // SAFETY: plain GL calls.
        unsafe { assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B) };
        assert_eq!(param(GL_ARRAY_BUFFER, GL_BUFFER_MAPPED_OES), 0);
        assert!(oes_pointer(GL_ARRAY_BUFFER).is_null());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn oes_pointer_and_unmap_errors() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 4]);
        let mut p = core::ptr::dangling_mut::<c_void>();
        // SAFETY: plain GL calls; room for one pointer.
        unsafe {
            glGetBufferPointervOES(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, &mut p);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "pname");
            /* an ES 3.0 target: refused in an ES 2.0 report; an ES 3.0 build
             * takes it as glGetBufferPointerv / glUnmapBuffer would, and
             * nothing is bound to it here (oes_unmap_target) */
            let want = if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION };
            glGetBufferPointervOES(GL_PIXEL_UNPACK_BUFFER, GL_BUFFER_MAP_POINTER_OES, &mut p);
            assert_eq!(gl.error(), want, "an ES 3.0 target");
            assert_eq!(p, core::ptr::dangling_mut::<c_void>(), "nothing written on an error");
            assert_eq!(glUnmapBufferOES(GL_PIXEL_UNPACK_BUFFER), GL_FALSE_B);
            assert_eq!(gl.error(), want, "an ES 3.0 target");
            assert_eq!(glUnmapBufferOES(0x1234), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "no target at all");
            assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_FALSE_B);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not mapped");
        }
    }

    #[test]
    fn oes_and_core_calls_share_one_mapping_state() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_ARRAY_BUFFER, &[0; 8]);
        // SAFETY: plain GL calls; no mapping is dereferenced.
        unsafe {
            assert!(!glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            assert!(glMapBufferRange(GL_ARRAY_BUFFER, 0, 4, GL_MAP_WRITE_BIT).is_null());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "an OES mapping is a mapping");
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B, "the core call unmaps it");
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 4, GL_MAP_WRITE_BIT).is_null());
            assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B, "and the OES call a range mapping");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn oes_map_copies_on_write_while_a_kick_reads_the_buffer() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let old = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 5);
        gl.mem_events();
        // SAFETY: the mapping covers the 8-byte store until glUnmapBufferOES.
        unsafe {
            let p = glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut u8;
            assert!(!p.is_null());
            *p.add(2) = 0x33;
            glUnmapBufferOES(GL_ARRAY_BUFFER);
        }
        let new = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        assert_ne!(new, old, "the kick still reads the old pages");
        /* the old storage is kept for a later map, not freed */
        assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 8, gpu: new }]);
        /* the fresh pages start as a copy: unwritten bytes keep their contents */
        assert_eq!(contents(&gl, h), [1, 2, 0x33, 4, 5, 6, 7, 8]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// The storage a busy map moved off comes back at a later busy map once
    /// its kick is done, holding the buffer's old bytes: no allocation, and
    /// the map still carries the current bytes over.
    #[test]
    fn a_busy_map_takes_back_a_storage_whose_kick_is_done() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_ARRAY_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let first = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        let oes_write = |at: usize, v: u8| {
            // SAFETY: the mapping covers the 8-byte store until glUnmapBufferOES.
            unsafe {
                let p = glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut u8;
                assert!(!p.is_null());
                *p.add(at) = v;
                glUnmapBufferOES(GL_ARRAY_BUFFER);
            }
        };
        make_busy(&gl, h, 5);
        oes_write(0, 0x10);
        let second = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        gl.set_kick_pending(5, false);
        make_busy(&gl, h, 6);
        gl.mem_events();
        oes_write(1, 0x20);
        assert!(gl.mem_events().is_empty(), "no allocation and no free");
        assert_eq!(gl.ctx().buffer_record(h).unwrap().mem.gpu, first, "kick 5 is done: its storage is back");
        assert_eq!(contents(&gl, h), [0x10, 0x20, 3, 4, 5, 6, 7, 8]);
        assert_ne!(second, first);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A dirty list merges what overlaps or touches, keeps the rest apart in
    /// order, and past its capacity closes the smallest gap: it only grows.
    /// The transform-feedback capture's writer (`writable` + `write_at`), once
    /// busy and once idle: the cached copy holds what it wrote.
    #[cfg(feature = "shaderc-online")]
    #[test]
    fn a_capture_write_reaches_the_cached_copy() {
        let gl = TestGl::new(8, 8);
        let mut want: Vec<u8> = (0..600).map(|i| (i % 251) as u8).collect();
        let h = buffer_with(GL_ARRAY_BUFFER, &want);
        make_busy(&gl, h, 3);
        assert!(writable(gl.ctx(), h as usize, "test"));
        assert!(write_at(gl.ctx(), h as usize, 40, &[0xAB; 20]));
        assert!(write_at(gl.ctx(), h as usize, 300, &[0xCD; 20]));
        want[40..60].fill(0xAB);
        want[300..320].fill(0xCD);
        let copy = cached_copy(gl.ctx().group, h).expect("a busy write makes the copy");
        // SAFETY: the copy holds the buffer's 600 bytes.
        assert_eq!(unsafe { core::slice::from_raw_parts(copy, 600) }, want);
        assert_eq!(contents(&gl, h), want);
    }

    /// The copy's slots: a buffer past COPY_SLOTS gets one only from a buffer
    /// that sat out COPY_IDLE busy writes and is not mapped.
    #[test]
    fn a_copy_gives_its_slot_up_only_when_idle_and_unmapped() {
        let gl = TestGl::new(8, 8);
        let names: Vec<GLuint> = (0..COPY_SLOTS + 1).map(|_| buffer_with(GL_ARRAY_BUFFER, &[7; 64])).collect();
        let group = gl.ctx().group;
        for &h in &names {
            carry_source(gl.ctx(), h as usize);
        }
        let (first, second, last) = (names[0], names[1], names[COPY_SLOTS]);
        assert!(cached_copy(group, first).is_some());
        assert!(cached_copy(group, last).is_none(), "no slot: the storage is read");

        // SAFETY: plain GL calls; the mapping is written inside its range.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, first);
            let p = map(0, 64, GL_MAP_WRITE_BIT);
            for _ in 0..COPY_IDLE {
                carry_source(gl.ctx(), names[2] as usize);
            }
            carry_source(gl.ctx(), last as usize);
            assert!(cached_copy(group, first).is_some(), "mapped: its pointer stays valid");
            assert!(cached_copy(group, second).is_none(), "the oldest unmapped one goes");
            assert!(cached_copy(group, last).is_some());
            p[3] = 9;
            unmap();
        }
        assert_eq!(contents(&gl, first)[3], 9);
    }

    #[test]
    fn a_dirty_list_merges_and_never_loses_a_byte() {
        let mut d = Dirty { n: 0, r: [(0, 0); DIRTY_RANGES] };
        d.add(10, 20);
        d.add(30, 40);
        d.add(5, 5); /* empty */
        d.add(20, 25); /* touches the first */
        assert_eq!(d.ranges(), [(10, 25), (30, 40)]);
        d.add(0, 2);
        d.add(24, 31); /* bridges two */
        assert_eq!(d.ranges(), [(0, 2), (10, 40)]);
        let mut e = Dirty { n: 0, r: [(0, 0); DIRTY_RANGES] };
        for k in 0..DIRTY_RANGES {
            e.add(k * 100, k * 100 + 10);
        }
        e.add(1000 + 13, 1000 + 14); /* one too many: the 3-byte gap closes */
        assert_eq!(e.n, DIRTY_RANGES);
        assert_eq!(e.ranges()[0], (0, 10));
        assert!(e.ranges().contains(&(1000, 1014)), "{:?}", e.ranges());
    }

    /// glReadPixels into a pack buffer writes through the pointer
    /// `pixel_buffer_resolve` hands out: the range reaches the dirty lists,
    /// so a storage the buffer takes back later carries it.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_pack_buffer_write_is_carried_into_a_retired_storage() {
        let gl = TestGl::new(8, 8);
        let h = buffer_with(GL_PIXEL_PACK_BUFFER, &[1; 64]);
        let first = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(&gl, h, 5);
        sub_data(GL_PIXEL_PACK_BUFFER, 0, &[2]);
        assert_ne!(gl.ctx().buffer_record(h).unwrap().mem.gpu, first, "moved off kick 5's storage");
        gl.set_kick_pending(5, false);
        let p = pixel_buffer_resolve(gl.ctx(), true, 8 as *const c_void, 4, "test").unwrap() as *mut u8;
        // SAFETY: bytes 8..12 of the 64-byte store, as glReadPixels writes them.
        unsafe {
            core::ptr::write_bytes(p, 9, 4);
            osal::cache_flush(p as *mut c_void, 4);
        }
        make_busy(&gl, h, 6);
        sub_data(GL_PIXEL_PACK_BUFFER, 40, &[3]);
        assert_eq!(gl.ctx().buffer_record(h).unwrap().mem.gpu, first, "kick 5 is done: its storage is back");
        let mut want = [1u8; 64];
        want[0] = 2;
        want[8..12].fill(9);
        want[40] = 3;
        assert_eq!(contents(&gl, h), want);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A write to buffer `h`, which running kick `id` reads: its storage is
    /// retired. The storage's address, and the addresses freed for it.
    fn retire_at(gl: &TestGl, h: GLuint, id: u32) -> (u64, Vec<u64>) {
        let gpu = gl.ctx().buffer_record(h).unwrap().mem.gpu;
        make_busy(gl, h, id);
        gl.mem_events();
        // SAFETY: a plain GL call.
        unsafe { glBindBuffer(GL_ARRAY_BUFFER, h) };
        sub_data(GL_ARRAY_BUFFER, 0, &[id as u8]);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_ne!(gl.ctx().buffer_record(h).unwrap().mem.gpu, gpu, "moved off kick {id}'s storage");
        let freed = gl.mem_events().into_iter().filter_map(|e| match e {
            MemEvent::Free { gpu } => Some(gpu),
            MemEvent::Alloc { .. } => None,
        });
        (gpu, freed.collect())
    }

    /// A buffer past its share of retired storages gives up the one of the
    /// oldest kick, also when the kick ids wrapped in between (issue #29208).
    #[test]
    fn a_buffer_gives_up_its_oldest_retired_storage_across_the_wrap() {
        /* no kick has id 0, nor 1 after the wrap (`kick_order`) */
        for ids in [[5, 6, 7, 8], [u32::MAX - 1, u32::MAX, 2, 3], [u32::MAX, 2, 3, 4]] {
            let gl = TestGl::new(8, 8);
            let h = buffer_with(GL_ARRAY_BUFFER, &[1; 64]);
            let mut kept = Vec::new();
            for id in ids {
                gl.set_last_kick(id.wrapping_sub(1));
                let (gpu, freed) = retire_at(&gl, h, id);
                let want: Vec<u64> = if kept.len() == RETIRED_PER_BUFFER { [kept.remove(0)].into() } else { [].into() };
                assert_eq!(freed, want, "{ids:?}: the storage retired at kick {id}");
                kept.push(gpu);
            }
        }
    }

    /// With every slot taken, the oldest storage of all buffers goes, those
    /// retired before the wrap first.
    #[test]
    fn the_oldest_of_all_retired_storages_goes_first_across_the_wrap() {
        let gl = TestGl::new(8, 8);
        let half = RETIRED_SLOTS as u32 / 2;
        /* the newer half first, so that no slot order gives the answer */
        let ids = (2..2 + half).chain(u32::MAX - (half - 1)..=u32::MAX);
        gl.set_last_kick(1 + half);
        let mut kept: Vec<(u32, u64)> = Vec::new();
        for id in ids {
            let (gpu, freed) = retire_at(&gl, buffer_with(GL_ARRAY_BUFFER, &[1; 64]), id);
            assert!(freed.is_empty(), "a slot is free for kick {id}");
            kept.push((id, gpu));
        }
        kept.rotate_left(half as usize); /* by age */
        for (i, (old, gpu)) in kept.into_iter().enumerate() {
            let id = 2 + half + i as u32;
            gl.set_last_kick(id - 1);
            let (_, freed) = retire_at(&gl, buffer_with(GL_ARRAY_BUFFER, &[1; 64]), id);
            assert_eq!(freed, [gpu], "the storage of kick {old} goes for kick {id}'s");
        }
    }

    /* ---- dEQP-GLES3 buffer.map: every target, then a draw reads the result ---- */

    /// The eight ES 3.0 buffer targets dEQP maps (es3fBufferMapTests).
    const MAP_TARGETS: [GLenum; 8] = [
        GL_ARRAY_BUFFER,
        GL_ELEMENT_ARRAY_BUFFER,
        GL_COPY_READ_BUFFER,
        GL_COPY_WRITE_BUFFER,
        GL_PIXEL_PACK_BUFFER,
        GL_PIXEL_UNPACK_BUFFER,
        GL_TRANSFORM_FEEDBACK_BUFFER,
        GL_UNIFORM_BUFFER,
    ];

    /// Three vec4 positions as bytes, distinct per `seed`.
    fn vertices(seed: u8) -> Vec<u8> {
        (0..12).flat_map(|i| (f32::from(seed) + i as f32 * 0.25).to_le_bytes()).collect()
    }

    /// Draw one triangle with attribute 0 fetched from buffer `h` (bound to
    /// GL_ARRAY_BUFFER for it, as dEQP's VertexArrayVerifier does) and return
    /// the bytes the GPU reads there, with the first unflushed offset.
    fn draw_from(gl: &TestGl, h: GLuint) -> (Vec<u8>, Option<usize>) {
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        gl.clear_recordings();
        // SAFETY: plain GL calls; the array is an offset into buffer `h`.
        unsafe {
            use crate::gl::{draw::*, program::*, vertex::*};
            glBindBuffer(GL_ARRAY_BUFFER, h);
            glUseProgram(prog);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glDisableVertexAttribArray(0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let d = gl.draws();
        assert_eq!(d.len(), 1, "one draw recorded");
        let a = d[0].draw.attribs.iter().find(|a| a.buffer_gpu != 0).expect("an attribute fetched from the buffer");
        let at = a.buffer_gpu + u64::from(a.offset);
        (gl.gpu_bytes(at, 48), gl.unflushed(at, 48))
    }

    /// es3fBufferMapTests' write, read_write and explicit_flush cases on each
    /// target, unmapped through glUnmapBufferOES as dEQP's loader does when
    /// GL_OES_mapbuffer is listed: the bytes written through the mapping are
    /// what a draw then fetches, published (the mock memory is not
    /// coherent: an unflushed byte reads as what the device held).
    ///
    /// Revert check: drop the flush from `unmap_buffer` and every case reads
    /// the cleared store; restrict `oes_unmap_target` to the extension's two
    /// targets again and six of the eight read GL_INVALID_ENUM (the AM62P's
    /// 300 buffer.map failures of c4ccc966).
    #[test]
    fn every_target_maps_writes_and_a_draw_reads_what_was_written() {
        if crate::REPORT_ES2 {
            return; /* the ES 3.0 targets and glMapBufferRange are not on the ES 2.0 surface */
        }
        let gl = TestGl::new(8, 8);
        for (k, &target) in MAP_TARGETS.iter().enumerate() {
            let data = vertices(k as u8 + 1);
            let n = data.len() as GLsizeiptr;
            for access in [
                GL_MAP_WRITE_BIT,
                GL_MAP_READ_BIT | GL_MAP_WRITE_BIT,
                GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_RANGE_BIT,
                GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT,
                GL_MAP_WRITE_BIT | GL_MAP_FLUSH_EXPLICIT_BIT,
            ] {
                let h = gen1();
                // SAFETY: plain GL calls; the mapping covers `n` bytes until the unmap.
                unsafe {
                    glBindBuffer(target, h);
                    glBufferData(target, n, core::ptr::null(), GL_DYNAMIC_DRAW);
                    let p = glMapBufferRange(target, 0, n, access) as *mut u8;
                    assert!(!p.is_null(), "target 0x{target:x} access 0x{access:x}");
                    core::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                    if access & GL_MAP_FLUSH_EXPLICIT_BIT != 0 {
                        glFlushMappedBufferRange(target, 0, 20);
                        glFlushMappedBufferRange(target, 20, n - 20);
                    }
                    assert_eq!(glUnmapBufferOES(target), GL_TRUE_B, "target 0x{target:x}");
                }
                assert_eq!(gl.error(), GL_NO_ERROR, "target 0x{target:x} access 0x{access:x}");
                assert_eq!(draw_from(&gl, h), (data.clone(), None), "target 0x{target:x} access 0x{access:x}");
                // SAFETY: plain GL call.
                unsafe { glDeleteBuffers(1, &h) };
            }
        }
    }

    /// es3fBufferMapTests' read cases on each target: written by
    /// glBufferSubData or by a write mapping, read back through a read
    /// mapping at an offset (the partial cases).
    #[test]
    fn every_target_reads_back_what_was_written() {
        if crate::REPORT_ES2 {
            return; /* the ES 3.0 targets and glMapBufferRange are not on the ES 2.0 surface */
        }
        let gl = TestGl::new(8, 8);
        for &target in &MAP_TARGETS {
            let data: Vec<u8> = (0..200u32).map(|i| (i * 7 + 3) as u8).collect();
            for by_map in [false, true] {
                let h = gen1();
                // SAFETY: plain GL calls; the mappings cover what they are given.
                unsafe {
                    glBindBuffer(target, h);
                    glBufferData(target, 200, core::ptr::null(), GL_STREAM_READ);
                    if by_map {
                        let p = glMapBufferRange(target, 0, 200, GL_MAP_WRITE_BIT) as *mut u8;
                        core::ptr::copy_nonoverlapping(data.as_ptr(), p, 200);
                        glUnmapBufferOES(target);
                    } else {
                        glBufferSubData(target, 0, 200, data.as_ptr() as *const c_void);
                    }
                    let p = glMapBufferRange(target, 17, 101, GL_MAP_READ_BIT) as *const u8;
                    assert!(!p.is_null());
                    assert_eq!(core::slice::from_raw_parts(p, 101), &data[17..118], "target 0x{target:x}");
                    assert_eq!(glUnmapBufferOES(target), GL_TRUE_B);
                    glDeleteBuffers(1, &h);
                }
                assert_eq!(gl.error(), GL_NO_ERROR);
            }
        }
    }

    /// ES 3.0 2.9.4: a draw that would fetch from a mapped buffer is
    /// GL_INVALID_OPERATION and reaches no back end. It drew from the store
    /// the application was still writing (nothing flushed yet). An ES 2.0
    /// report keeps drawing: GL_OES_mapbuffer states no such error.
    ///
    /// Revert check: drop `draw_reads_a_mapped_buffer` from draw_arrays /
    /// draw_elements and both mapped draws are recorded with no error.
    #[test]
    fn a_draw_that_fetches_from_a_mapped_buffer_is_refused() {
        let gl = TestGl::new(8, 8);
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        let vbo = buffer_with(GL_ARRAY_BUFFER, &vertices(1));
        buffer_with(GL_ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0]);
        let refused = if crate::REPORT_ES2 { GL_NO_ERROR } else { GL_INVALID_OPERATION };
        // SAFETY: plain GL calls; the arrays are offsets into the buffers.
        unsafe {
            use crate::gl::{draw::*, program::*, vertex::*};
            glUseProgram(prog);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glEnableVertexAttribArray(0);
            gl.clear_recordings();
            assert!(!glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), refused, "the vertex array's buffer is mapped");
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
            assert_eq!(gl.error(), refused);
            glUnmapBufferOES(GL_ARRAY_BUFFER);
            assert_eq!(gl.draws().len(), if crate::REPORT_ES2 { 2 } else { 0 });
            gl.clear_recordings();
            assert!(!glMapBufferOES(GL_ELEMENT_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), GL_NO_ERROR, "a non-indexed draw does not read the index buffer");
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
            assert_eq!(gl.error(), refused, "the index buffer is mapped");
            glUnmapBufferOES(GL_ELEMENT_ARRAY_BUFFER);
            assert_eq!(gl.draws().len(), if crate::REPORT_ES2 { 2 } else { 1 });
            /* a mapped buffer no enabled array uses is no obstacle */
            glDisableVertexAttribArray(0);
            assert!(!glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
            assert_eq!(gl.error(), GL_NO_ERROR);
            glUnmapBufferOES(GL_ARRAY_BUFFER);
        }
    }

    /// glCopyBufferSubData into a buffer a pending kick reads moves the
    /// destination to fresh pages first, as glBufferSubData does: the kick
    /// keeps the bytes it was recorded with.
    ///
    /// Revert check: drop `detach_from_pending_kick` from
    /// glCopyBufferSubData and the old pages read the copied bytes.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_copy_into_a_buffer_a_kick_reads_copies_on_write() {
        let gl = TestGl::new(8, 8);
        buffer_with(GL_COPY_READ_BUFFER, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let dst = buffer_with(GL_COPY_WRITE_BUFFER, &[0; 8]);
        let old = gpu_of(&gl, dst);
        make_busy(&gl, dst, 5);
        // SAFETY: plain GL call.
        unsafe { glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, 2, 4, 3) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_ne!(gpu_of(&gl, dst), old, "fresh pages");
        assert_eq!(contents(&gl, dst), [0, 0, 0, 0, 3, 4, 5, 0]);
        assert_eq!(gl.unflushed(gpu_of(&gl, dst), 8), None, "carried and copied bytes published");
        assert_eq!(gl.gpu_bytes(old, 8), [0; 8], "the kick in flight keeps its bytes");
        /* a copy within one busy buffer reads the carried bytes */
        let src = gen1();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_COPY_READ_BUFFER, src);
            glBufferData(GL_COPY_READ_BUFFER, 8, [9u8, 8, 7, 6, 0, 0, 0, 0].as_ptr() as *const c_void, GL_STATIC_DRAW);
        }
        make_busy(&gl, src, 6);
        // SAFETY: plain GL call.
        unsafe { glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_READ_BUFFER, 0, 4, 4) };
        assert_eq!((gl.error(), contents(&gl, src)), (GL_NO_ERROR, std::vec![9, 8, 7, 6, 9, 8, 7, 6]));
    }

    /// Without a CPU view of GPU memory the copy goes through the OSAL. It
    /// copied nothing and reported nothing.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_copy_without_a_cpu_view_goes_through_the_osal() {
        let gl = TestGl::new(8, 8);
        gl.set_cpu_mapping(false);
        let data: Vec<u8> = (0..1500u32).map(|i| (i % 251) as u8).collect();
        buffer_with(GL_COPY_READ_BUFFER, &data);
        let dst = buffer_with(GL_COPY_WRITE_BUFFER, &std::vec![0u8; 1500]);
        // SAFETY: plain GL call.
        unsafe { glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER, 3, 1, 1400) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let got = contents(&gl, dst);
        assert_eq!((got[0], &got[1..1401], got[1401]), (0, &data[3..1403], 0), "three chunks");
    }

    /* ---- the upload calls' steps (draw_steps.rs `Call`) ----------------
     * Each entry point is one report under its own step and no other. */

    /// With the mock clock moving 1000 ns a read, `call` makes one report, of
    /// no draw: 1000 ns under `step`, nothing anywhere else.
    #[track_caller]
    fn counts_under(gl: &TestGl, step: Step, name: &str, call: impl FnOnce()) {
        gl.draw_stats_taken();
        call();
        let got = gl.draw_stats_taken();
        assert_eq!(got.len(), 1, "{name}: one report: {got:?}");
        let mut want = [0u64; crate::draw_steps::STEPS];
        want[step as usize] = 1000;
        assert_eq!(got[0].ns, want, "{name}");
        assert_eq!((got[0].untimed, got[0].upload), (0, 1), "{name}");
    }

    #[test]
    fn each_upload_call_is_counted_under_its_own_step() {
        use Step::{GlBufferData, GlMapBuffer, GlUnmapBuffer};
        let gl = TestGl::new(16, 16);
        let mut b = 0;
        // SAFETY: room for one name.
        unsafe {
            glGenBuffers(1, &mut b);
            glBindBuffer(GL_ARRAY_BUFFER, b);
        }
        gl.set_clock(Some((1_000_000, 1000)));
        let data = [7u8; 64];
        // SAFETY: (all blocks below) `data` holds the 64 bytes the calls read,
        // and nothing is written through a mapped pointer.
        counts_under(&gl, GlBufferData, "glBufferData", || unsafe {
            glBufferData(GL_ARRAY_BUFFER, 64, data.as_ptr().cast(), GL_DYNAMIC_DRAW)
        });
        counts_under(&gl, GlBufferData, "glBufferSubData", || unsafe {
            glBufferSubData(GL_ARRAY_BUFFER, 8, 16, data.as_ptr().cast())
        });
        counts_under(&gl, GlMapBuffer, "glMapBufferRange", || unsafe {
            let access = GL_MAP_WRITE_BIT | GL_MAP_FLUSH_EXPLICIT_BIT;
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 64, access).is_null());
        });
        counts_under(&gl, GlUnmapBuffer, "glFlushMappedBufferRange", || unsafe {
            glFlushMappedBufferRange(GL_ARRAY_BUFFER, 0, 16)
        });
        counts_under(&gl, GlUnmapBuffer, "glUnmapBuffer", || unsafe {
            assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
        });
        counts_under(&gl, GlMapBuffer, "glMapBufferOES", || unsafe {
            assert!(!glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES).is_null());
        });
        counts_under(&gl, GlUnmapBuffer, "glUnmapBufferOES", || unsafe {
            assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B);
        });
        /* a call that returns early with an error is still its own step */
        counts_under(&gl, GlBufferData, "glBufferSubData out of range", || unsafe {
            glBufferSubData(GL_ARRAY_BUFFER, 60, 16, data.as_ptr().cast())
        });
        gl.set_clock(None);
        // SAFETY: plain GL call.
        unsafe { glDeleteBuffers(1, &b) };
    }
}
