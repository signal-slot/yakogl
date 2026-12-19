// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Program objects: attach/link shaders, uniform storage.
//!
//! glLinkProgram snapshots the attached shaders' compiled `ShcShader` into
//! the program (rvs/rfs) and asks the back end to validate/resolve the VS<->FS
//! wiring (`shaderc::backend().link`). Uniforms are kept as one packed dword
//! block per stage in the program (`GlProgram::vs_uniforms` / `fs_uniforms`);
//! `draw` uploads them and points the VS/FS push-const at them.
//!
//! Uniform names come from the shader reflection the compiler table carries
//! ([`ShcUniform`]: block member offsets in the stage's push-constant block,
//! or a sampler's binding). glLinkProgram builds one location table for the
//! program: a name present in both stages gets one location that writes both
//! blocks. Samplers are not in a block; glUniform1i on one records the texture
//! unit the sampler reads (`draw` wires the bound texture of that unit).
#![allow(non_snake_case)]

use core::ffi::{c_char, c_ulong};
use core::fmt::Write as _;
use core::iter::Peekable;

use super::consts::*;
use super::context::{
    self, gl_trace, obj_index, obj_name, GlAttribBind, GlContext, GlProgram, CAP_COMBINED_TEXTURE_UNITS, CAP_SAMPLERS,
    CAP_TEXTURE_UNITS, MAX_ATTRIB_BINDS, MAX_CONTEXTS, MAX_PROGRAMS, MAX_UNIFORM_DWORDS, MAX_VERTEX_ATTRIBS,
    OBJ_PROGRAM,
};
use super::draw;
use super::heap_name::{self, HeapName};
use super::refusal::{self, Refused};
use super::shader::{self, copy_out_text, log_text, INFO_LOG_SIZE};
use super::types::*;
use crate::backend::GlesDraw;
use crate::shaderc::{
    self, packing, ShcAttribBinding, ShcAttribMap, ShcShader, ShcUniform, SHC_ATTRIB_NO_LOCATION,
    SHC_MAX_DECLARED_ATTRIBS, SHC_UNIFORM_NO_BLOCK,
};
use crate::util::{self, Bytes, CStrWriter, Global};

/// The most default-block locations one program can have: each takes at
/// least one dword of a stage's uniform block (`MAX_UNIFORM_DWORDS` each) or
/// is a sampler, so a program whose uniforms fit the blocks always fits
/// here. GL ES counts uniforms by storage, not by name: Qt Quick 3D's
/// PrincipledMaterial has 453 (its light arrays of structs, one location
/// per element member, #7106), past the byte this used to be.
const PROG_MAX_UNIFORMS: usize = 2 * MAX_UNIFORM_DWORDS + 2 * CAP_SAMPLERS;

/// The locations a context's programs hold between them: as many as 255
/// for each of `MAX_PROGRAMS`, the fixed per-program table this pool
/// replaced (the same memory), shared so that one program may hold far
/// more than 255.
const LOC_POOL: usize = MAX_PROGRAMS * 255;

/// A uniform location is `index | element << LOC_ELEM_SHIFT`: the index of
/// the program's location entry in the low 16 bits (`PROG_MAX_UNIFORMS`
/// fits), the array element in the 15 bits above, so a location is never
/// negative. Only a default-block uniform has a location, and its array is
/// at most `MAX_UNIFORM_DWORDS` elements long (an element is a dword at
/// least, and the link packs the stage's uniforms into that many); a
/// uniform block's member, whose array may be longer, has none.
const LOC_ELEM_SHIFT: u32 = 16;
const LOC_INDEX_MASK: u32 = (1 << LOC_ELEM_SHIFT) - 1;
const _: () = assert!(PROG_MAX_UNIFORMS <= LOC_INDEX_MASK as usize + 1);
const _: () = assert!(MAX_UNIFORM_DWORDS <= 1 << (31 - LOC_ELEM_SHIFT));

/// One uniform location: where the value lives in each stage's block.
#[derive(Clone, Copy)]
struct ProgLocation {
    /// The reflection entry of the uniform: `uniforms[ref_index]` of the
    /// program's VS copy (`ref_stage` 0, when the VS declares it) or FS copy (1).
    ref_stage: u8,
    ref_index: u16,
    /// Dword offsets, -1 = not in that stage.
    vs_off: i32,
    fs_off: i32,
    /// A fragment-shader sampler: value = texture unit.
    fs_sampler: bool,
    /// A vertex-stage sampler: its binding PLUS ONE (0: none). The vertex
    /// stage has descriptors of its own (Qt Quick 3D reads bone matrices and
    /// morph targets from a texture in the vertex shader).
    vs_binding1: u8,
    /// A member of an array of structs, which the offline table flattens into
    /// one array per member ("A.B[0].C", `inner` elements per struct): the
    /// array a location of it addresses is the member's own inner array.
    flattened: bool,
    /// A stage that declares the uniform uses it (`ShcBlocks::unused`).
    /// Only the link reads it: `build_locations` keeps the active entries.
    active: bool,
}

/// The table a link builds (`build_locations`), one per context: committed
/// into the context's [`LocPool`] when the link succeeds.
struct ProgLocTable {
    u: [ProgLocation; PROG_MAX_UNIFORMS],
    count: u16,
}

/// Where a linked program's locations are in its context's [`LocPool`].
#[derive(Clone, Copy)]
struct LocRange {
    start: u32,
    count: u16,
}

/// The locations of every program of a context, each program's a
/// contiguous range (`LocRange`), packed from the start: a program that
/// relinks or goes away gives its range back and the ranges after it move
/// down (`loc_release`). Links are rare; reads index a slice.
struct LocPool {
    u: [ProgLocation; LOC_POOL],
    used: u32,
}

/// Uniform blocks a program may have, both stages together: ES 3.0's
/// MAX_COMBINED_UNIFORM_BLOCKS minimum.
pub(super) const PROG_MAX_BLOCKS: usize = 24;

/// One active uniform block of a linked program: which block of each stage
/// it is (index + 1; 0 when the stage does not declare it) and the binding
/// point glUniformBlockBinding gave it (initially 0).
#[derive(Clone, Copy)]
pub(super) struct ProgBlock {
    pub vs: u8,
    pub fs: u8,
    pub binding: u8,
}

pub(super) struct ProgBlocks {
    pub b: [ProgBlock; PROG_MAX_BLOCKS],
    pub count: u8,
}

/// File-static state of this module, per context and program.
struct ProgState {
    /// Each program's range of its context's location pool.
    loc: [[LocRange; MAX_PROGRAMS]; MAX_CONTEXTS],
    pool: [LocPool; MAX_CONTEXTS],
    /// The table the link in progress builds.
    building: [ProgLocTable; MAX_CONTEXTS],
    /// The active uniform blocks of each program (glLinkProgram).
    blocks: [[ProgBlocks; MAX_PROGRAMS]; MAX_CONTEXTS],
    log: [[[u8; INFO_LOG_SIZE]; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// glDeleteProgram of the current program: flagged (DELETE_STATUS true,
    /// still a program) until it stops being current (GL ES 3.0 2.12.3).
    delete_pending: [[bool; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// What the last glValidateProgram decided (GL_VALIDATE_STATUS). GL says
    /// the initial value is GL_FALSE and that a link resets it: it is the
    /// answer of a command that was run, not a property of the program, so it
    /// cannot be derived from the link status.
    validated: [[bool; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// How many varyings glTransformFeedbackVaryings asked the next link
    /// to capture (interleaved). This GPU path captures none, so a link
    /// with any fails (`glLinkProgram`).
    tf_varyings: [[u32; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// GL_PROGRAM_BINARY_RETRIEVABLE_HINT as glProgramParameteri last set
    /// it (GL_FALSE at creation); only stored and answered, as no binary
    /// format exists to retrieve into.
    binary_retrievable: [[bool; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// The last link compiled the vertex shader again with the attribute
    /// layout (`attrib_layout`): its record has one row per active location,
    /// so an aliased name may have no row, and glGetAttribLocation answers
    /// a bound name from the bindings.
    relinked: [[bool; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// The last link's vertex shader says `#version 300 es`: its uniforms
    /// follow ES 3.0 2.12.6 to the letter (`setter_accepts`).
    es300: [[bool; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// With `relinked`: the program's own copy of the ACTIVE entries of the
    /// map the link decided (declared order, each with its location and
    /// declared type), from which GL_ACTIVE_ATTRIBUTES, glGetActiveAttrib,
    /// glGetAttribLocation and GL_ACTIVE_ATTRIBUTE_MAX_LENGTH answer: the
    /// record's rows are one per active location, so two names on one
    /// location have one row between them. A heap block (`util::malloc`),
    /// null when not relinked or when the compile did not describe its
    /// declared attributes (`gl_type` 0), in which case the rows answer.
    active_attribs: [[*mut ActiveAttribs; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// glBindAttribLocation's names the 32-byte `GlAttribBind::name` field
    /// cannot hold whole, by bind index ([`Binds`]): a heap block
    /// (`util::malloc`) of [`MAX_ATTRIB_BINDS`] names, null while the
    /// program has no such name.
    bind_longs: [[*mut [HeapName; MAX_ATTRIB_BINDS]; MAX_PROGRAMS]; MAX_CONTEXTS],
    /// Bring-up: names an application asked for that the program does not
    /// have, still to be logged (see [`glGetUniformLocation`]); `!started`
    /// means the budget has not been handed out yet.
    miss_log_left: u32,
    miss_log_started: bool,
}

static STATE: Global<ProgState> = Global::zeroed();

impl ProgState {
    /// The locations of `program` (index `h`) in context `ctx`.
    fn locs(&self, ctx: usize, h: usize) -> &[ProgLocation] {
        let r = self.loc[ctx][h];
        let start = r.start as usize;
        self.pool[ctx].u.get(start..start + r.count as usize).unwrap_or(&[])
    }

    /// Give program `h`'s range back: the ranges after it move down.
    fn loc_release(&mut self, ctx: usize, h: usize) {
        let LocRange { start, count } = self.loc[ctx][h];
        self.loc[ctx][h] = LocRange { start: 0, count: 0 };
        if count == 0 {
            return;
        }
        let pool = &mut self.pool[ctx];
        let (s, n, used) = (start as usize, count as usize, pool.used as usize);
        pool.u.copy_within(s + n..used, s);
        pool.used -= u32::from(count);
        for r in self.loc[ctx].iter_mut() {
            if r.count != 0 && r.start > start {
                r.start -= u32::from(count);
            }
        }
    }

    /// Commit context `ctx`'s built table as program `h`'s locations (its
    /// old range already given back). False when the pool cannot take it.
    fn loc_commit(&mut self, ctx: usize, h: usize) -> bool {
        let n = self.building[ctx].count as usize;
        let at = self.pool[ctx].used as usize;
        if at + n > LOC_POOL {
            return false;
        }
        let (pool, building) = (&mut self.pool[ctx], &self.building[ctx]);
        pool.u[at..at + n].copy_from_slice(&building.u[..n]);
        pool.used += n as u32;
        self.loc[ctx][h] = LocRange { start: at as u32, count: n as u16 };
        true
    }
}

/// The error for a name that is not a program object (GL ES 3.0 2.5):
/// GL_INVALID_OPERATION when it names a shader, else GL_INVALID_VALUE. The
/// two object kinds are numbered separately here, so a name can be both a
/// shader and nothing else; that case takes the shader rule.
pub(super) fn not_a_program(c: &GlContext, name: GLuint) -> GLenum {
    if c.shader_ref(name).is_some() {
        GL_INVALID_OPERATION
    } else {
        GL_INVALID_VALUE
    }
}

/// The error for a name that is not a shader object (mirror of
/// [`not_a_program`]).
pub(super) fn not_a_shader(c: &GlContext, name: GLuint) -> GLenum {
    if c.program_ref(name).is_some() {
        GL_INVALID_OPERATION
    } else {
        GL_INVALID_VALUE
    }
}

/// Whether any program of the context has `shader` attached.
pub(super) fn shader_is_attached(c: &GlContext, shader: GLuint) -> bool {
    shader != 0 && c.objs_ref().programs.iter().any(|p| p.used && (p.vs == shader || p.fs == shader))
}

/// An active uniform's GL name as the queries hand it out, kept as the
/// pieces it is made of instead of copied into a buffer: `head`, then
/// `index` in decimal (a struct array's element, [`active_uniform_name`]),
/// then `tail`, then "[0]" when `zero`. The pieces borrow the whole name
/// (the record's name pool, [`shaderc::uniform_row_name`], or a block
/// member's), which has no
/// length a buffer could be sized by: an identifier is up to 1,024
/// characters (GLSL ES 3.00 3.8) and a row name joins several. ES 3.0
/// 2.12.6 cuts a name only at the caller's `bufSize` ([`GlName::copy_out`]).
#[derive(Clone, Copy)]
struct GlName<'a> {
    head: &'a [u8],
    index: Option<u32>,
    tail: &'a [u8],
    zero: bool,
}

impl<'a> GlName<'a> {
    fn plain(name: &'a [u8], zero: bool) -> Self {
        GlName { head: name, index: None, tail: &[], zero }
    }

    /// `index`'s decimal digits, most significant first, and how many.
    fn digits(&self) -> ([u8; 10], usize) {
        let mut d = [0u8; 10];
        let Some(mut v) = self.index else { return (d, 0) };
        let mut n = 0usize;
        loop {
            d[n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        d[..n].reverse();
        (d, n)
    }

    fn bytes(&self) -> impl Iterator<Item = u8> + '_ {
        let (d, n) = self.digits();
        let zero: &[u8] = if self.zero { b"[0]" } else { b"" };
        self.head
            .iter()
            .copied()
            .chain(d.into_iter().take(n))
            .chain(self.tail.iter().copied())
            .chain(zero.iter().copied())
    }

    fn len(&self) -> usize {
        self.head.len() + self.digits().1 + self.tail.len() + if self.zero { 3 } else { 0 }
    }

    fn is(&self, s: &[u8]) -> bool {
        self.len() == s.len() && self.bytes().eq(s.iter().copied())
    }

    /// The name, or the name without the "[0]" it ends in: "a[0]" is also
    /// "a" (2.12.6).
    fn is_or_array_of(&self, s: &[u8]) -> bool {
        let n = self.len();
        self.is(s)
            || (n == s.len() + 3
                && self.bytes().skip(s.len()).eq(b"[0]".iter().copied())
                && self.bytes().take(s.len()).eq(s.iter().copied()))
    }

    /// `util::copy_out_str` of the name: at most `buf_size - 1` bytes and a
    /// NUL, `length` the bytes written without it.
    ///
    /// # Safety
    /// As `util::copy_out_str`'s.
    unsafe fn copy_out(&self, buf_size: GLsizei, length: *mut GLsizei, buf: *mut GLchar) {
        let mut n = 0usize;
        if !buf.is_null() && buf_size > 0 {
            for b in self.bytes().take(buf_size as usize - 1) {
                *buf.add(n) = b as c_char;
                n += 1;
            }
            *buf.add(n) = 0;
        }
        util::app_put(length, n as GLsizei);
    }
}

/// How many active uniforms one location-table entry stands for.
///
/// GL ES 2.0 2.10.4 flattens a struct: an array of structs is not itself a
/// uniform, and neither is one of its elements -- only the leaves are, one per
/// outer index. The offline table keeps ONE row per member (`A.B[0].C`,
/// `inner` leaves per index), so a row of a struct array stands for
/// `array_len / inner` active uniforms and everything else stands for one.
fn entry_active_count(p: &GlProgram, l: &ProgLocation) -> u32 {
    if !l.flattened {
        return 1;
    }
    let u = location_ref(p, l);
    let inner = (u.inner as u32).max(1);
    ((u.array_len as u32).max(1) / inner).max(1)
}

/// `(entry, outer index)` of the `index`-th active uniform, walking the table
/// in order and counting what each entry stands for.
fn active_uniform_nth<'a>(p: &GlProgram, tab: &'a [ProgLocation], index: u32) -> Option<(&'a ProgLocation, u32)> {
    let mut seen = 0u32;
    for l in tab {
        let n = entry_active_count(p, l);
        if index < seen + n {
            return Some((l, index - seen));
        }
        seen += n;
    }
    None
}

/// Every active uniform of the program outside its uniform blocks, as GL
/// counts them.
fn active_uniform_total(p: &GlProgram, tab: &[ProgLocation]) -> u32 {
    tab.iter().map(|l| entry_active_count(p, l)).sum()
}

/* ---- uniform blocks (ES 3.0 2.12.6) ----------------------------------------
 *
 * A linked program's blocks are its stages' (`shaderc::uniform_blocks`),
 * matched by name. Their members are active uniforms too: numbered after
 * the default-block ones, block by block, named as GL names them
 * (`Block.m`), with no location. */

/// The block table of the stage block `b` belongs to, and the block.
fn prog_block_desc(p: &GlProgram, b: &ProgBlock) -> Option<(shaderc::ShcBlocks, shaderc::ShcBlock)> {
    let (sh, k) = if b.vs != 0 { (&p.rvs, b.vs) } else { (&p.rfs, b.fs) };
    let t = shaderc::uniform_blocks(sh);
    t.blocks.get(usize::from(k).checked_sub(1)?).map(|d| (t, *d))
}

/// A block's name without an array element's index: `B[3]` is `B`.
fn block_base_name(n: &str) -> &str {
    match n.strip_suffix(']').and_then(|s| s.rfind('[').map(|i| &n[..i])) {
        Some(b) => b,
        None => n,
    }
}

/// The first element of the array of blocks block `k` belongs to; `k`
/// itself when it is no array's, or the first. The elements of an array of
/// blocks share their members' active uniforms (ES 3.0 2.12.6: each is
/// `B.m`, not `B[k].m`), which belong to the first element's block.
fn first_instance(p: &GlProgram, bl: &ProgBlocks, k: usize) -> usize {
    let Some((_, d)) = bl.b.get(k).and_then(|b| prog_block_desc(p, b)) else { return k };
    if !d.name.ends_with(']') {
        return k;
    }
    let base = block_base_name(d.name);
    bl.b[..k]
        .iter()
        .position(|b| {
            prog_block_desc(p, b).is_some_and(|(_, o)| o.name.ends_with(']') && block_base_name(o.name) == base)
        })
        .unwrap_or(k)
}

/// Every uniform-block member of the program, in active-uniform order: the
/// members of each block that is not a later element of an array of blocks.
fn block_members<'a>(
    p: &'a GlProgram,
    bl: &'a ProgBlocks,
) -> impl Iterator<Item = (usize, shaderc::ShcBlockMember)> + 'a {
    bl.b[..usize::from(bl.count)].iter().enumerate().flat_map(move |(i, b)| {
        let ms: &'static [shaderc::ShcBlockMember] = match prog_block_desc(p, b) {
            Some((t, d)) if first_instance(p, bl, i) == i => t.members_of(&d),
            _ => &[],
        };
        ms.iter().map(move |m| (i, *m))
    })
}

/// A block member's GL name as glGetActiveUniform hands it out: an array's
/// ends in "[0]", an array of one element's too (`float f[1]` is `B.f[0]`,
/// size 1; 30 cases of dEQP-GLES3 ubo.random). An array is the member with an
/// array stride, which std140 never makes 0.
fn block_member_name(m: &shaderc::ShcBlockMember) -> GlName<'static> {
    GlName::plain(m.name.as_bytes(), m.array_size > 1 || m.array_stride != 0)
}

/// Match the two stages' blocks by name: a block both declare must have the
/// same layout in both (ES 3.0 2.12.6.2, "... must match"), and a program
/// has at most [`PROG_MAX_BLOCKS`].
fn build_blocks(p: &GlProgram, out: &mut ProgBlocks, log: &mut [u8; INFO_LOG_SIZE]) -> i32 {
    out.count = 0;
    let (vs, fs) = (shaderc::uniform_blocks(&p.rvs), shaderc::uniform_blocks(&p.rfs));
    for (st, t) in [(0u8, vs), (1u8, fs)] {
        for (i, d) in t.blocks.iter().enumerate() {
            let found = out.b[..usize::from(out.count)]
                .iter()
                .position(|b| prog_block_desc(p, b).is_some_and(|(_, o)| o.name == d.name));
            let k = match found {
                Some(k) => {
                    let (ot, od) = prog_block_desc(p, &out.b[k]).expect("found by it");
                    let same = od.data_size == d.data_size
                        && ot.members_of(&od).len() == t.members_of(d).len()
                        && ot.members_of(&od).iter().zip(t.members_of(d)).all(|(a, b)| {
                            a.name == b.name
                                && a.offset == b.offset
                                && a.gl_type == b.gl_type
                                && a.array_size == b.array_size
                                && a.row_major == b.row_major
                        });
                    if !same {
                        write_log(
                            log,
                            format_args!(
                                "link error: uniform block '{}' is declared differently in the vertex and fragment shaders",
                                d.name
                            ),
                        );
                        return -1;
                    }
                    k
                }
                None => {
                    if usize::from(out.count) >= PROG_MAX_BLOCKS {
                        write_log(log, format_args!("link error: more than {PROG_MAX_BLOCKS} uniform blocks"));
                        return -1;
                    }
                    out.count += 1;
                    let k = usize::from(out.count) - 1;
                    out.b[k] = ProgBlock { vs: 0, fs: 0, binding: 0 };
                    k
                }
            };
            if st == 0 {
                out.b[k].vs = (i + 1) as u8;
            } else {
                out.b[k].fs = (i + 1) as u8;
            }
        }
    }
    0
}

/// The program's active uniform `index`: a default-block one (its table
/// entry and element) or a block member (its block and the member).
enum Active<'a> {
    Default(&'a ProgLocation, u32),
    Member(usize, shaderc::ShcBlockMember),
}

fn active_nth<'a>(p: &'a GlProgram, tab: &'a [ProgLocation], bl: &'a ProgBlocks, index: u32) -> Option<Active<'a>> {
    if let Some((l, k)) = active_uniform_nth(p, tab, index) {
        return Some(Active::Default(l, k));
    }
    let j = index.checked_sub(active_uniform_total(p, tab))?;
    block_members(p, bl).nth(j as usize).map(|(b, m)| Active::Member(b, m))
}

fn active_total(p: &GlProgram, tab: &[ProgLocation], bl: &ProgBlocks) -> u32 {
    active_uniform_total(p, tab) + block_members(p, bl).count() as u32
}

/// The GL name, size and type of an active uniform.
fn active_describe<'a>(p: &'a GlProgram, a: &Active<'_>) -> (GlName<'a>, GLint, GLenum) {
    match *a {
        Active::Default(l, k) => {
            let (n, size) = active_uniform_name(p, l, k);
            (n, size, location_ref(p, l).gl_type as GLenum)
        }
        Active::Member(_, m) => {
            let size = GLint::from(m.array_size.max(1));
            (block_member_name(&m), size, GLenum::from(m.gl_type))
        }
    }
}

/// The program's blocks and the location and block tables of `program` in
/// the current context, for the entry points below.
fn prog_tables(c: &GlContext, program: GLuint) -> (&'static [ProgLocation], &'static ProgBlocks) {
    // SAFETY: single-threaded by contract; read-only views of this module's
    // state, taken once per entry point.
    let st = unsafe { STATE.get() };
    (st.locs(c.group as usize, obj_index(program)), &st.blocks[c.group as usize][obj_index(program)])
}

/// glTransformFeedbackVaryings: remember how many varyings the next link of
/// `program` is asked to capture (0 clears the request).
pub(super) fn set_transform_feedback_varyings(group: u8, program: GLuint, count: u32) {
    // SAFETY: as in `prog_tables`; the only writer of this field.
    let st = unsafe { STATE.get() };
    st.tf_varyings[usize::from(group)][obj_index(program)] = count;
}

/// glProgramParameteri(GL_PROGRAM_BINARY_RETRIEVABLE_HINT): remember the
/// hint for glGetProgramiv.
pub(super) fn set_binary_retrievable_hint(group: u8, program: GLuint, hint: bool) {
    // SAFETY: as in `prog_tables`; the only writer of this field.
    let st = unsafe { STATE.get() };
    st.binary_retrievable[usize::from(group)][obj_index(program)] = hint;
}

/// The blocks of `program` and their binding points, for the draw-time fill.
pub(super) fn program_blocks(group: u8, program: GLuint) -> &'static ProgBlocks {
    // SAFETY: as in `prog_tables`.
    let st = unsafe { STATE.get() };
    &st.blocks[usize::from(group)][obj_index(program)]
}

#[no_mangle]
pub unsafe extern "C" fn glGetUniformBlockIndex(program: GLuint, uniformBlockName: *const GLchar) -> GLuint {
    gl_trace!(glGetUniformBlockIndex);
    const FUNC: &str = "glGetUniformBlockIndex";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return GL_INVALID_INDEX;
    };
    if program_or_error(c, program, FUNC).is_none() || uniformBlockName.is_null() {
        return GL_INVALID_INDEX;
    }
    let (_, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    // SAFETY: a NUL-terminated string (GL contract).
    let name = util::cstr_bytes(uniformBlockName);
    let named = |want: &[u8]| {
        bl.b[..usize::from(bl.count)]
            .iter()
            .position(|b| prog_block_desc(p, b).is_some_and(|(_, d)| d.name.as_bytes() == want))
    };
    /* an element of an array of blocks may be asked for without its "[0]" */
    let with0 = |want: &[u8]| {
        bl.b[..usize::from(bl.count)].iter().position(|b| {
            prog_block_desc(p, b).is_some_and(|(_, d)| d.name.as_bytes().strip_suffix(b"[0]") == Some(want))
        })
    };
    named(name).or_else(|| with0(name)).map_or(GL_INVALID_INDEX, |k| k as GLuint)
}

#[no_mangle]
pub unsafe extern "C" fn glGetUniformIndices(
    program: GLuint,
    uniformCount: GLsizei,
    uniformNames: *const *const GLchar,
    uniformIndices: *mut GLuint,
) {
    gl_trace!(glGetUniformIndices);
    const FUNC: &str = "glGetUniformIndices";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if uniformCount < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if uniformIndices.is_null() {
        return;
    }
    let (tab, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    let total = active_total(p, tab, bl);
    for i in 0..uniformCount as usize {
        // SAFETY: the application passes `uniformCount` names (GL contract).
        let np = if uniformNames.is_null() { core::ptr::null() } else { util::app_get(uniformNames, i) };
        let found = if np.is_null() {
            None
        } else {
            // SAFETY: a NUL-terminated string (GL contract).
            let want = util::cstr_bytes(np);
            (0..total)
                .find(|&k| active_nth(p, tab, bl, k).is_some_and(|a| active_describe(p, &a).0.is_or_array_of(want)))
        };
        // SAFETY: the application passes room for `uniformCount` indices.
        util::app_set(uniformIndices, i, found.unwrap_or(GL_INVALID_INDEX));
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetActiveUniformsiv(
    program: GLuint,
    uniformCount: GLsizei,
    uniformIndices: *const GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    gl_trace!(glGetActiveUniformsiv);
    const FUNC: &str = "glGetActiveUniformsiv";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if uniformCount < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let (tab, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    let total = active_total(p, tab, bl);
    /* Every index is checked before anything is written (2.12.6). */
    for i in 0..uniformCount as usize {
        // SAFETY: the application passes `uniformCount` indices.
        let k = if uniformIndices.is_null() { u32::MAX } else { util::app_get(uniformIndices, i) };
        if k >= total {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return;
        }
    }
    let known = matches!(
        pname,
        GL_UNIFORM_TYPE
            | GL_UNIFORM_SIZE
            | GL_UNIFORM_NAME_LENGTH
            | GL_UNIFORM_BLOCK_INDEX
            | GL_UNIFORM_OFFSET
            | GL_UNIFORM_ARRAY_STRIDE
            | GL_UNIFORM_MATRIX_STRIDE
            | GL_UNIFORM_IS_ROW_MAJOR
    );
    if !known {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if params.is_null() {
        return;
    }
    for i in 0..uniformCount as usize {
        // SAFETY: as above.
        let k = util::app_get(uniformIndices, i);
        let Some(a) = active_nth(p, tab, bl, k) else { continue };
        let (name, size, ty) = active_describe(p, &a);
        let v: GLint = match (pname, &a) {
            (GL_UNIFORM_TYPE, _) => ty as GLint,
            (GL_UNIFORM_SIZE, _) => size,
            (GL_UNIFORM_NAME_LENGTH, _) => name.len() as GLint + 1,
            (GL_UNIFORM_BLOCK_INDEX, Active::Member(b, _)) => *b as GLint,
            (GL_UNIFORM_OFFSET, Active::Member(_, m)) => m.offset as GLint,
            (GL_UNIFORM_ARRAY_STRIDE, Active::Member(_, m)) => m.array_stride as GLint,
            (GL_UNIFORM_MATRIX_STRIDE, Active::Member(_, m)) => m.matrix_stride as GLint,
            (GL_UNIFORM_IS_ROW_MAJOR, Active::Member(_, m)) => GLint::from(m.row_major),
            /* a default-block uniform: no block, no offset or strides */
            (GL_UNIFORM_IS_ROW_MAJOR, Active::Default(..)) => 0,
            _ => -1,
        };
        // SAFETY: room for `uniformCount` values (GL contract).
        util::app_set(params, i, v);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetActiveUniformBlockiv(
    program: GLuint,
    uniformBlockIndex: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    gl_trace!(glGetActiveUniformBlockiv);
    const FUNC: &str = "glGetActiveUniformBlockiv";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    let (tab, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    let k = uniformBlockIndex as usize;
    let Some((t, d)) = bl.b[..usize::from(bl.count)].get(k).and_then(|b| prog_block_desc(p, b)) else {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    };
    let b = bl.b[k];
    /* an element of an array of blocks lists the first element's members */
    let k0 = first_instance(p, bl, k);
    let first = active_uniform_total(p, tab)
        + (0..k0)
            .filter(|&i| first_instance(p, bl, i) == i)
            .filter_map(|i| prog_block_desc(p, &bl.b[i]))
            .map(|(t, d)| t.members_of(&d).len() as u32)
            .sum::<u32>();
    let n = t.members_of(&d).len();
    let v: GLint = match pname {
        GL_UNIFORM_BLOCK_BINDING => GLint::from(b.binding),
        GL_UNIFORM_BLOCK_DATA_SIZE => d.data_size as GLint,
        GL_UNIFORM_BLOCK_NAME_LENGTH => d.name.len() as GLint + 1,
        GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS => n as GLint,
        GL_UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER => GLint::from(b.vs != 0),
        GL_UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER => GLint::from(b.fs != 0),
        GL_UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES => {
            if !params.is_null() {
                for j in 0..n {
                    // SAFETY: room for GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS values.
                    util::app_set(params, j, (first + j as u32) as GLint);
                }
            }
            return;
        }
        _ => {
            c.set_error(GL_INVALID_ENUM, FUNC);
            return;
        }
    };
    // SAFETY: params is null or points at one GLint (GL contract).
    util::app_put(params, v);
}

#[no_mangle]
pub unsafe extern "C" fn glGetActiveUniformBlockName(
    program: GLuint,
    uniformBlockIndex: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    uniformBlockName: *mut GLchar,
) {
    gl_trace!(glGetActiveUniformBlockName);
    const FUNC: &str = "glGetActiveUniformBlockName";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if bufSize < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let (_, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    let Some((_, d)) =
        bl.b[..usize::from(bl.count)].get(uniformBlockIndex as usize).and_then(|b| prog_block_desc(p, b))
    else {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    };
    // SAFETY: name holds bufSize bytes, length one GLsizei, or null.
    util::copy_out_str(d.name.as_bytes(), bufSize, length, uniformBlockName);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformBlockBinding(
    program: GLuint,
    uniformBlockIndex: GLuint,
    uniformBlockBinding: GLuint,
) {
    gl_trace!(glUniformBlockBinding);
    const FUNC: &str = "glUniformBlockBinding";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    // SAFETY: single-threaded by contract; taken once in this entry point.
    let st = STATE.get();
    let bl = &mut st.blocks[c.group as usize][obj_index(program)];
    if uniformBlockIndex >= GLuint::from(bl.count)
        || uniformBlockBinding as usize >= context::MAX_UNIFORM_BUFFER_BINDINGS
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    bl.b[uniformBlockIndex as usize].binding = uniformBlockBinding as u8;
}

/// The range bound to binding point `binding` of `c`'s uniform buffers:
/// the buffer's slot, the range's first byte in its storage and its length
/// (the binding's size, or the buffer's from the offset for
/// glBindBufferBase, cut at the buffer's end). `None` when the binding
/// holds no buffer.
fn bound_range(c: &GlContext, binding: u8) -> Option<(usize, usize, usize)> {
    let bind = context::uniform_buffers(c)[usize::from(binding)];
    let buf = super::buffer_table::live(c.group, bind.buffer)?;
    let whole = buf.size.max(0) as usize;
    let start = (bind.offset.max(0) as usize).min(whole);
    let len = if bind.size > 0 { (bind.size as usize).min(whole - start) } else { whole - start };
    Some((bind.buffer as usize, start, len))
}

/// One dword of the vertex stage's uniform block `k` (its index in the
/// stage's block table) as the draw would read it: the 4 bytes at `byte`
/// of the range bound to the block's binding point, read from the buffer's
/// storage (a draw-time uniform-value key, `draw_uvar.rs`, issue #29236).
/// `None` when the block has no binding, the binding no buffer, the range
/// does not hold the 4 bytes whole, or the storage has no CPU view. No
/// allocation, no lock: a few table reads and one 4-byte load (uncached on
/// the AM62P, issue #29062).
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
pub(super) fn vertex_block_word(c: &GlContext, program: GLuint, k: u8, byte: u32) -> Option<u32> {
    let bl = program_blocks(c.group, program);
    let b = bl.b[..usize::from(bl.count)].iter().find(|b| b.vs == k.wrapping_add(1))?;
    let (bi, start, len) = bound_range(c, b.binding)?;
    let byte = byte as usize;
    if byte.checked_add(4)? > len {
        return None;
    }
    let buf = super::buffer_table::live(c.group, bi as GLuint)?;
    if buf.mem.cpu.is_null() {
        return None;
    }
    // SAFETY: `start + byte + 4` is inside the range `bound_range` cut at the
    // buffer's end, so inside its storage, which the CPU can read; an
    // unaligned read, as the range's offset may be any multiple of the
    // binding alignment.
    Some(unsafe { core::ptr::read_unaligned((buf.mem.cpu as *const u8).add(start + byte) as *const u32) })
}

/// Before a draw: each active uniform block of `program`, read from the
/// range bound to its binding point, into the block's rows in each stage's
/// default block -- element by element, column by column, a row-major
/// matrix transposed, as glUniform* would have written them. A block whose
/// binding point holds no buffer (or one the CPU cannot read) leaves its
/// rows as they are, and so does a member past the bound range.
///
/// Only the stages `fill` names (`[vertex, fragment]`): a stage whose code
/// reads its blocks in place gets the bound ranges instead
/// ([`bind_uniform_blocks`]), and copying them would be wasted work -- on
/// the AM62P an uncached read of every word at every draw (issue #29062).
pub(super) fn fill_uniform_blocks(c: &mut GlContext, program: GLuint, fill: [bool; 2]) {
    let bl = program_blocks(c.group, program);
    if bl.count == 0 || fill == [false, false] {
        return;
    }
    let o = context::objects(c.group);
    let p = &o.programs[obj_index(program)];
    let (vs_ptr, vs_cap) = (p.vs_uniforms, p.vs_uniform_cap as usize);
    let (fs_ptr, fs_cap) = (p.fs_uniforms, p.fs_uniform_cap as usize);
    for b in &bl.b[..usize::from(bl.count)] {
        let Some((bi, start, len)) = bound_range(c, b.binding) else { continue };
        let Some(buf) = super::buffer_table::live(c.group, bi as GLuint) else { continue };
        if buf.mem.cpu.is_null() {
            continue;
        }
        // SAFETY: the buffer's storage is `size` bytes the CPU can read, and
        // `start + len` is at most that (`bound_range`).
        let data = unsafe { core::slice::from_raw_parts((buf.mem.cpu as *const u8).add(start), len) };
        let stages = [(&p.rvs, b.vs, vs_ptr, vs_cap, fill[0]), (&p.rfs, b.fs, fs_ptr, fs_cap, fill[1])];
        for (sh, k, ptr, cap, wanted) in stages {
            if !wanted || k == 0 || ptr.is_null() {
                continue;
            }
            let t = shaderc::uniform_blocks(sh);
            let Some(d) = t.blocks.get(usize::from(k) - 1) else { continue };
            // SAFETY: the stage's block is `cap` dwords the program owns
            // (glLinkProgram), distinct from the other stage's.
            let block = unsafe { core::slice::from_raw_parts_mut(ptr as *mut u32, cap) };
            for m in t.members_of(d) {
                if let Some(row) = sh.uniform_table().get(usize::from(m.row)) {
                    copy_block_member(data, m, row, block);
                }
            }
        }
    }
}

/// Before a draw, for each stage whose code reads its uniform blocks in
/// place (`in_place`, `[vertex, fragment]`; docs/notes/pvr-ubo-memory-load.md
/// §9): the range bound to each of the stage's blocks into `d.vs_ubos` /
/// `d.fs_ubos`, at the block's place in the stage's block table, and every
/// buffer named there stamped with the draw's kick, as a vertex buffer is:
/// a write to it before the kick completes then moves the buffer to fresh
/// storage (`buffer::writable`), and the draw reads the bytes it was drawn
/// with. The other stages get no entry.
pub(super) fn bind_uniform_blocks(c: &mut GlContext, program: GLuint, d: &mut GlesDraw, in_place: [bool; 2]) {
    use crate::backend::{GlesUbo, GLES_MAX_STAGE_UBOS};
    d.vs_ubos = [GlesUbo::ZERO; GLES_MAX_STAGE_UBOS];
    d.fs_ubos = [GlesUbo::ZERO; GLES_MAX_STAGE_UBOS];
    d.num_vs_ubos = 0;
    d.num_fs_ubos = 0;
    if in_place == [false, false] {
        return;
    }
    let p = &context::objects(c.group).programs[obj_index(program)];
    let (vt, ft) = (shaderc::uniform_blocks(&p.rvs), shaderc::uniform_blocks(&p.rfs));
    /* every block of the stage, bound or not, with its size: the back end
     * reads an unbound one from zeros of that size (the chain refuses a
     * stage of more blocks than GLES_MAX_STAGE_UBOS) */
    for (t, ubos, n, wanted) in
        [(&vt, &mut d.vs_ubos, &mut d.num_vs_ubos, in_place[0]), (&ft, &mut d.fs_ubos, &mut d.num_fs_ubos, in_place[1])]
    {
        if wanted {
            *n = t.blocks.len().min(GLES_MAX_STAGE_UBOS) as u8;
            for (u, blk) in ubos.iter_mut().zip(t.blocks) {
                u.size = blk.data_size;
            }
        }
    }
    let bl = program_blocks(c.group, program);
    for b in &bl.b[..usize::from(bl.count)] {
        let Some((bi, start, len)) = bound_range(c, b.binding) else { continue };
        let group = c.group;
        let Some(buf) = super::buffer_table::live(group, bi as GLuint) else { continue };
        let mut named = false;
        for (k, t, ubos, wanted) in [(b.vs, &vt, &mut d.vs_ubos, in_place[0]), (b.fs, &ft, &mut d.fs_ubos, in_place[1])]
        {
            let Some(i) = usize::from(k).checked_sub(1).filter(|&i| wanted && i < GLES_MAX_STAGE_UBOS) else {
                continue;
            };
            let Some(blk) = t.blocks.get(i) else { continue };
            ubos[i] = GlesUbo {
                gpu: if buf.mem.gpu == 0 { 0 } else { buf.mem.gpu + start as u64 },
                cpu: if buf.mem.cpu.is_null() {
                    core::ptr::null()
                } else {
                    // SAFETY: `start` is inside the buffer's storage (`bound_range`).
                    unsafe { (buf.mem.cpu as *const u8).add(start) as *const core::ffi::c_void }
                },
                bytes: u32::try_from(len).unwrap_or(u32::MAX),
                size: blk.data_size,
            };
            named = true;
        }
        if named {
            buf.last_use = draw::draw_stamp(draw::StampAt::Buffer { group, bi: bi as u16 });
        }
    }
}

/// Words [`copy_block_member`] has written from a bound uniform buffer into
/// a stage's flat array since the library started (wrapping). Each one is a
/// CPU read of the buffer's storage at a draw; on the AM62P that storage is
/// mapped non-cacheable, so a stage whose code reads its block members in
/// place (`shaderc::block_reads_in_place`) must add none
/// (tests/pvr_ubo_draw_16k.rs, issue #29062).
static BLOCK_WORDS_COPIED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// [`BLOCK_WORDS_COPIED`].
pub fn block_words_copied() -> u32 {
    BLOCK_WORDS_COPIED.load(core::sync::atomic::Ordering::Relaxed)
}

/// One block member from its std140 place in `data` into its default-block
/// row: each dword of the row from the byte
/// [`ShcBlockMember::byte_of`](shaderc::ShcBlockMember::byte_of) names (an
/// element at the row's own stride, a column padded to its vector's
/// alignment, a row-major matrix transposed, as `reflect` lays rows out). A
/// dword the bound range does not hold whole is left as it is.
fn copy_block_member(data: &[u8], m: &shaderc::ShcBlockMember, row: &ShcUniform, block: &mut [u32]) {
    /* a bool is any non-zero word in the buffer, and 0 / [`UNIFORM_TRUE`]
     * in the block, as glUniform*i writes it */
    let boolean = matches!(u32::from(m.gl_type), GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4);
    for rel in 0..u32::from(row.dwords) {
        let Some(at) = m.byte_of(row.dwords, rel).map(|b| b as usize) else { continue };
        let Some(b) = data.get(at..).and_then(|d| d.get(..4)) else { continue };
        let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let v = if !boolean {
            v
        } else if v != 0 {
            UNIFORM_TRUE
        } else {
            0
        };
        if let Some(slot) = block.get_mut(usize::from(row.dword_off) + rel as usize) {
            *slot = v;
            BLOCK_WORDS_COPIED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
    }
}

pub(crate) use crate::shaderc::gl_type_shape;

/// The GL name and array size of one active uniform.
///
/// Two rules, both from 2.10.4 and both about the same "[0]":
///
///   - an array's GL name ends in "[0]" -- `u_v` declared `[4]` is reported as
///     `u_v[0]` with size 4, and dEQP builds exactly that name to look it up;
///   - a struct array's rows are named for element zero (`u_lights[0].atten`),
///     so element k is that name with the first bracketed index rewritten, and
///     its size is the member's OWN array (`inner`), not the flattened total.
fn active_uniform_name<'a>(p: &'a GlProgram, l: &ProgLocation, k: u32) -> (GlName<'a>, GLint) {
    let u = location_ref(p, l);
    let name = location_name(p, l);
    let (n, size) = if l.flattened {
        /* "A.B[0].C" -> "A.B[k].C": the first bracketed index is the outer one */
        let open = name.iter().position(|&b| b == b'[');
        let close = name.iter().position(|&b| b == b']');
        let n = match (open, close) {
            (Some(o), Some(c)) if c > o => GlName { head: &name[..=o], index: Some(k), tail: &name[c..], zero: false },
            /* no bracket to rewrite: the row is not shaped as advertised, so
             * report it as it stands rather than inventing a name */
            _ => GlName::plain(name, false),
        };
        (n, (u.inner as GLint).max(1))
    } else {
        (GlName::plain(name, false), (u.array_len as GLint).max(1))
    };

    /* An array's name ends in "[0]" whatever its length: `float f[1]` is
     * `f[0]` of size 1. A flattened member's array is its `inner` one. */
    let zero = if l.flattened { size > 1 } else { declared_array(p, l) };
    (GlName { zero, ..n }, size)
}

/// The whole name of the reflection entry a location refers to
/// ([`shaderc::uniform_row_name`]).
fn location_name<'a>(p: &'a GlProgram, l: &ProgLocation) -> &'a [u8] {
    shaderc::uniform_row_name(if l.ref_stage == 0 { &p.rvs } else { &p.rfs }, usize::from(l.ref_index))
}

/// The reflection entry a location refers to. A location table is built from
/// the very tables it indexes (glLinkProgram), so the entry is there; an
/// index that is not reads as an empty uniform rather than panicking.
fn location_ref<'a>(p: &'a GlProgram, l: &ProgLocation) -> &'a ShcUniform {
    static NO_UNIFORM: ShcUniform = ShcUniform::ZERO;
    let stage = if l.ref_stage == 0 { &p.rvs } else { &p.rfs };
    stage.uniform_table().get(l.ref_index as usize).unwrap_or(&NO_UNIFORM)
}

/// Is the (not flattened) row a location refers to declared as an array?
/// `array_len > 1` says so for every array but one of ONE element, which
/// `array_len` (1) cannot tell from a lone value; the online compiler's record
/// knows (`ShcBlocks::arrays`). A table shader's rows fall back to
/// `array_len > 1`. dEQP-GLES2 uniform_api.random 2 8 12 13 18 31 38 43 46
/// 47 90 99 failed on the Pi 4 and the i.MX8MP because `float f[1]` was
/// reported as `f`: dEQP names every array `f[0]`.
fn declared_array(p: &GlProgram, l: &ProgLocation) -> bool {
    let stage = if l.ref_stage == 0 { &p.rvs } else { &p.rfs };
    location_ref(p, l).array_len > 1 || shaderc::uniform_blocks(stage).is_array_row(l.ref_index as usize)
}

/// `snprintf` into an info log.
fn write_log(log: &mut [u8; INFO_LOG_SIZE], args: core::fmt::Arguments) {
    // SAFETY: the writer stays inside the INFO_LOG_SIZE bytes of `log`.
    let mut w = unsafe { CStrWriter::new(log.as_mut_ptr() as *mut c_char, INFO_LOG_SIZE) };
    let _ = w.write_fmt(args);
}

/// The program object `program`, or `None` after recording the GL error for
/// a name that is not one.
fn program_or_error<'a>(c: &'a mut GlContext, program: GLuint, func: &str) -> Option<&'a mut GlProgram> {
    if c.program_ref(program).is_none() {
        let e = not_a_program(c, program);
        c.set_error(e, func);
        return None;
    }
    c.program(program)
}
#[no_mangle]
pub unsafe extern "C" fn glCreateProgram() -> GLuint {
    gl_trace!(glCreateProgram);
    let Some(c) = context::current() else {
        return 0;
    };
    for h in 1..MAX_PROGRAMS {
        if !c.objs().programs[h].used {
            let p = &mut c.objs().programs[h];
            // SAFETY: every field of GlProgram is valid when all-zero.
            core::ptr::write_bytes(p as *mut GlProgram, 0, 1);
            p.used = true;
            // SAFETY: single-threaded by contract; taken once in this entry point.
            let st = STATE.get();
            st.loc_release(c.group as usize, h);
            st.blocks[c.group as usize][h].count = 0;
            st.log[c.group as usize][h][0] = 0;
            st.delete_pending[c.group as usize][h] = false;
            st.validated[c.group as usize][h] = false;
            st.tf_varyings[c.group as usize][h] = 0;
            st.binary_retrievable[c.group as usize][h] = false;
            drop_bind_longs(&mut st.bind_longs[c.group as usize][h]);
            super::tf::program_reset(c.group, obj_name(h, OBJ_PROGRAM));
            return obj_name(h, OBJ_PROGRAM);
        }
    }
    c.set_error(GL_OUT_OF_MEMORY, "glCreateProgram");
    0
}

#[no_mangle]
pub unsafe extern "C" fn glAttachShader(program: GLuint, shader: GLuint) {
    gl_trace!(glAttachShader);
    const FUNC: &str = "glAttachShader";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(type_) = c.shader_ref(shader).map(|s| s.type_) else {
        let e = not_a_shader(c, shader);
        c.set_error(e, FUNC);
        return;
    };
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };

    let slot = match type_ {
        GL_VERTEX_SHADER => &mut p.vs,
        GL_FRAGMENT_SHADER => &mut p.fs,
        _ => {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
    };
    if *slot != 0 {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    *slot = shader;
}

#[no_mangle]
pub unsafe extern "C" fn glDetachShader(program: GLuint, shader: GLuint) {
    gl_trace!(glDetachShader);
    const FUNC: &str = "glDetachShader";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    /* 0 is never a shader: without this check it matched an empty slot */
    if shader == 0 || c.shader_ref(shader).is_none() {
        let e = not_a_shader(c, shader);
        c.set_error(e, FUNC);
        return;
    }
    let p = &mut c.objs().programs[obj_index(program)];
    if p.vs == shader {
        p.vs = 0;
    } else if p.fs == shader {
        p.fs = 0;
    } else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* a shader glDeleteShader flagged goes with its last attachment */
    shader::release_if_orphaned(c, shader);
}

/* the draw wires a descriptor for every fragment sampler the link allows */
const _: () =
    assert!(CAP_TEXTURE_UNITS <= crate::backend::GLES_MAX_TEX_BINDS, "the draw wires every unit the link allows");

/// The link's sampler-count rule (OpenGL ES 2.0.25, section 2.10.4
/// "Samplers", and section 2.10.5 "Texture Access"):
///
/// ```text
/// The LinkProgram command will attempt to determine if the active samplers
/// in the shader(s) contained in the program object exceed the maximum
/// allowable limits. If it determines that the count of active samplers
/// exceeds the allowable limits, then the link fails (these limits can be
/// different for different types of shaders). Each active sampler variable
/// counts against the limit, even if multiple samplers refer to the same
/// texture image unit.
///
/// The maximum number of texture image units available to a vertex shader is
/// MAX_VERTEX_TEXTURE_IMAGE_UNITS; [...] The maximum number of texture image
/// units available to the fragment stage of the GL is MAX_TEXTURE_IMAGE_UNITS.
/// Both the vertex shader and fragment processing combined cannot use more
/// than MAX_COMBINED_TEXTURE_IMAGE_UNITS texture image units. If both the
/// vertex shader and the fragment processing stage access the same texture
/// image unit, then that counts as using two texture image units against the
/// MAX_COMBINED_TEXTURE_IMAGE_UNITS limit.
/// ```
///
/// A stage's active samplers are its [`ShcShader::sampler_bindings`], one per
/// sampler and per element of a sampler array. The combined count is the sum
/// of the two stages' counts, so a sampler both stages use counts twice.
/// Without this check a vertex stage with more samplers than
/// GLES_VS_TEX_UNITS reached the draw, which wires only that many
/// descriptors: on the AM62P the unwired ones hung the GPU.
///
/// With today's limits the combined rule never refuses a program the two
/// stage rules accepted: the vertex limit + CAP_TEXTURE_UNITS is 32 on the
/// V3D, the PowerVR and the GC7000, and CAP_COMBINED_TEXTURE_UNITS is 32. It
/// stays because the spec states it; the unit tests drive it with a smaller
/// combined limit ([`check_sampler_counts_against`]).
fn check_sampler_counts(vs: &ShcShader, fs: &ShcShader, log: &mut [u8; INFO_LOG_SIZE]) -> Result<(), ()> {
    check_sampler_counts_against(vs, fs, &SAMPLER_LIMITS, log)
}

/// The three limits the link's sampler-count rule applies.
struct SamplerLimits {
    /// GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS
    vertex: usize,
    /// GL_MAX_TEXTURE_IMAGE_UNITS
    fragment: usize,
    /// GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS
    combined: usize,
}

/// The limits the queries report: one constant per limit.
const SAMPLER_LIMITS: SamplerLimits = SamplerLimits {
    vertex: crate::backend::GLES_VS_TEX_UNITS,
    fragment: CAP_TEXTURE_UNITS,
    combined: CAP_COMBINED_TEXTURE_UNITS,
};

/// [`check_sampler_counts`] against the given limits.
fn check_sampler_counts_against(
    vs: &ShcShader,
    fs: &ShcShader,
    limits: &SamplerLimits,
    log: &mut [u8; INFO_LOG_SIZE],
) -> Result<(), ()> {
    let v = vs.sampler_bindings().count();
    let f = fs.sampler_bindings().count();
    let checks = [
        ("the vertex shader uses", v, limits.vertex, "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS"),
        ("the fragment shader uses", f, limits.fragment, "GL_MAX_TEXTURE_IMAGE_UNITS"),
        ("the vertex and fragment shaders use", v + f, limits.combined, "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS"),
    ];
    for (who, used, max, cap) in checks {
        if used > max {
            write_log(
                log,
                format_args!("link error: {who} {used} active samplers; this implementation exposes {max} ({cap})"),
            );
            return Err(());
        }
    }
    Ok(())
}

/// Whether uniform-table row `name` of `stage` is a flattened member of an
/// array of structs: the offline tables keep ONE row per member,
/// named "A.B[0].C", whose `array_len` counts that member in every element
/// and `inner` in one. The online compiler's rows can carry the same "[0]."
/// (`s[0].b[0].b`, a member's own array) and are never flattened. Read as
/// flattened, such a row's `inner` of 1 made it a scalar, and
/// glUniform2fv(s[0].b[0].b, 2, ..) was GL_INVALID_OPERATION until
/// 2026-09-24 (dEQP-GLES2 struct.uniform.nested_struct_array*, AM62P Zephyr).
fn row_is_flattened(stage: &ShcShader, name: &[u8]) -> bool {
    !shaderc::is_online(stage) && name.windows(4).any(|w| w == b"[0].")
}

/// The variables a stage's uniforms are for the Appendix A packing: one per
/// default-block row that has storage (a sampler has none: it is counted in
/// texture units, [`check_sampler_counts`]), with its GL type's kind and its
/// own array length. A flattened row ([`row_is_flattened`]) is that member
/// once per element of the outer array, each `inner` long -- the variables
/// glGetActiveUniform lists for it ([`entry_active_count`]).
///
/// A GL type the packing table does not know takes a full row per element,
/// the most one element can occupy, rather than nothing.
fn uniform_vars(stage: &ShcShader) -> impl Iterator<Item = packing::Var> + Clone + '_ {
    let blocks = shaderc::uniform_blocks(stage);
    stage.uniform_table().iter().enumerate().filter_map(move |(i, u)| {
        /* a uniform block's member is ES 3.00 buffer storage, not a
         * default-block uniform (as in build_locations) */
        if u.dword_off == SHC_UNIFORM_NO_BLOCK || blocks.members.iter().any(|m| usize::from(m.row) == i) {
            return None;
        }
        let kind = packing::Kind::of_gl_type(u32::from(u.gl_type)).unwrap_or(packing::Kind::Vec4);
        let all = u32::from(u.array_len).max(1);
        Some(if row_is_flattened(stage, shaderc::uniform_row_name(stage, i)) {
            let inner = u32::from(u.inner).max(1);
            packing::Var { kind, len: inner, count: (all / inner).max(1) }
        } else {
            packing::Var::new(kind, all)
        })
    })
}

/// The link's uniform budget, per stage: the GLSL ES 1.00 Appendix A
/// packing ([`packing`], which quotes it) of the stage's uniforms on a grid
/// of GL_MAX_VERTEX_UNIFORM_VECTORS / GL_MAX_FRAGMENT_UNIFORM_VECTORS rows,
/// the values glGetIntegerv answers with. OpenGL ES 2.0.25 sections 2.10.4
/// and 3.8.1: "A link error will be generated if an attempt is made to
/// utilize more than the space available".
///
/// The rows counted are those the back end's reflection lists, which is the
/// storage it gives them: the offline tables list what pco keeps,
/// the online compiler every declared uniform. Literal constants are not
/// counted, although the appendix counts them: its algorithm is the minimum
/// an implementation must support ("The implementation is allowed to support
/// more than the minimum"), so counting fewer only accepts more. Whether a
/// back end has room for what that accepts is its own bound, which this
/// check does not see: the GC7000 keeps literals in the same constant file
/// as the uniforms (`ShcViv::const_count`).
fn check_uniform_packing(vs: &ShcShader, fs: &ShcShader, log: &mut [u8; INFO_LOG_SIZE]) -> Result<(), ()> {
    for (stage, budget) in [(vs, packing::Budget::VertexUniforms), (fs, packing::Budget::FragmentUniforms)] {
        if let Err(unfit) = packing::check(budget, uniform_vars(stage)) {
            write_log(log, format_args!("link error: {unfit}"));
            return Err(());
        }
    }
    Ok(())
}

/// Merge the two stages' reflection into the program's location table. A
/// uniform declared in both stages must agree in type and size (GL link rule).
///
/// The table holds the ACTIVE uniforms only (ES 3.0 2.12.6: "actually
/// accessed when the executable code is executed"), here the ones a stage
/// that declares them uses ([`shaderc::ShcBlocks::unused`] says which rows
/// are not used). A uniform no stage uses has no location, no index and no
/// share of GL_ACTIVE_UNIFORM_MAX_LENGTH, and glGetUniformLocation answers
/// -1 for it. three.js sets every active uniform at every draw, and the
/// names it declares for code under `#if`s that are not taken cost it a
/// uniform call each (#29062). The rule checks above still see every
/// declared row: a type clash is a link error whether used or not.
fn build_locations(p: &mut GlProgram, tab: &mut ProgLocTable, log: &mut [u8; INFO_LOG_SIZE]) -> i32 {
    tab.count = 0;
    for st in 0..2u8 {
        let stage = if st == 0 { &p.rvs } else { &p.rfs };
        let blocks = shaderc::uniform_blocks(stage);
        for (i, u) in stage.uniform_table().iter().enumerate() {
            /* A uniform block's member is no default-block uniform: it has
             * no location, and is filled from the bound buffer at draw time
             * (`fill_uniform_blocks`). */
            if blocks.members.iter().any(|m| usize::from(m.row) == i) {
                continue;
            }
            let off = if u.dword_off == SHC_UNIFORM_NO_BLOCK { -1 } else { u.dword_off as i32 };
            let name = shaderc::uniform_row_name(stage, i);

            let found = tab.u[..tab.count as usize].iter().position(|l| uniform_name_eq(location_name(p, l), name));
            let k = match found {
                Some(k) => {
                    let r = location_ref(p, &tab.u[k]);
                    if r.gl_type != u.gl_type || r.dwords != u.dwords {
                        write_log(
                            log,
                            format_args!(
                                "link error: uniform '{}' is declared with different types in the vertex and fragment shaders",
                                Bytes(name)
                            ),
                        );
                        return -1;
                    }
                    k
                }
                None => {
                    if tab.count as usize >= PROG_MAX_UNIFORMS {
                        write_log(log, format_args!("link error: more than {} uniforms", PROG_MAX_UNIFORMS));
                        return -1;
                    }
                    let k = tab.count as usize;
                    tab.count += 1;
                    let l = &mut tab.u[k];
                    /* the slot may be left over from an earlier program with
                     * the same id: a stale fs_sampler turned a plain int/float
                     * uniform into a texture unit (glUniform1f(1.0) -> 0x501) */
                    l.fs_sampler = false;
                    l.vs_binding1 = 0;
                    l.flattened = row_is_flattened(stage, name);
                    l.ref_stage = st;
                    l.ref_index = i as u16;
                    l.vs_off = -1;
                    l.fs_off = -1;
                    l.active = false;
                    k
                }
            };
            let l = &mut tab.u[k];
            l.active |= !blocks.is_unused_row(i);
            if st == 0 {
                l.vs_off = off;
            } else {
                l.fs_off = off;
            }
            if st == 0 && u.dword_off == SHC_UNIFORM_NO_BLOCK {
                /* a sampler the VERTEX shader reads (Qt Quick 3D's bone and
                 * morph-target textures): its unit goes to the vertex
                 * stage's descriptors, not the fragment's */
                if u.binding as usize >= CAP_SAMPLERS {
                    write_log(
                        log,
                        format_args!(
                            "link error: sampler '{}' binding {} is beyond {}",
                            Bytes(name),
                            u.binding,
                            CAP_SAMPLERS
                        ),
                    );
                    return -1;
                }
                l.vs_binding1 = u.binding + 1;
            }
            if st == 1 && u.dword_off == SHC_UNIFORM_NO_BLOCK {
                if u.binding as usize >= CAP_SAMPLERS {
                    write_log(
                        log,
                        format_args!(
                            "link error: sampler '{}' binding {} is beyond {}",
                            Bytes(name),
                            u.binding,
                            CAP_SAMPLERS
                        ),
                    );
                    return -1;
                }
                l.fs_sampler = true;
                /* the FS entry carries the binding */
                l.ref_stage = st;
                l.ref_index = i as u16;
            }
        }
    }
    /* Keep the active entries, in order: the indices stay dense. */
    let mut kept = 0usize;
    for k in 0..tab.count as usize {
        if tab.u[k].active {
            tab.u[kept] = tab.u[k];
            kept += 1;
        }
    }
    tab.count = kept as u16;
    p.fs_sampler_unit = [0; CAP_SAMPLERS];
    p.vs_sampler_unit = [0; CAP_SAMPLERS];
    0
}

/// The name after the struct instance a SPIR-V translation invents. Qt Quick
/// 3D's shaders declare their uniform block as a struct instance whose name
/// the translation numbers per shader ("_69.qt_modelViewProjection" in the
/// vertex shader, "_661.qt_modelViewProjection" in the fragment shader of the
/// same program), and the application asks for whichever of the two its own
/// reflection carries. Only a leading `_<digits>.` counts as such an
/// instance, so "light.color" and "fog.color" stay different uniforms.
fn uniform_after_instance(n: &[u8]) -> &[u8] {
    let Some(rest) = n.strip_prefix(b"_") else {
        return n;
    };
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();

    if digits != 0 && rest.get(digits) == Some(&b'.') {
        &rest[digits + 1..]
    } else {
        n
    }
}

/// A GLSL matrix type, which is the only reason two VS inputs share a name.
fn is_matrix_type(gl_type: u16) -> bool {
    matches!(
        gl_type as GLenum,
        GL_FLOAT_MAT2
            | GL_FLOAT_MAT3
            | GL_FLOAT_MAT4
            | GL_FLOAT_MAT2x3
            | GL_FLOAT_MAT2x4
            | GL_FLOAT_MAT3x2
            | GL_FLOAT_MAT3x4
            | GL_FLOAT_MAT4x2
            | GL_FLOAT_MAT4x3
    )
}

/// Two reflection rows of the program's vertex shader, `i` and `j`, that are
/// columns of one matrix attribute: a matrix type, and one whole name
/// (`shaderc::attrib_name`).
fn same_matrix_attrib(p: &GlProgram, i: usize, j: usize) -> bool {
    let (a, b) = (&p.rvs.attribs[i], &p.rvs.attribs[j]);
    is_matrix_type(a.gl_type)
        && a.gl_type == b.gl_type
        && shaderc::attrib_name(&p.rvs, i) == shaderc::attrib_name(&p.rvs, j)
}

/// The lowest location among the reflection rows that are columns of `a`.
///
/// A matrix vertex attribute is **one** attribute occupying N consecutive
/// locations, one per column (GL ES 2.0 section 2.10.4). The shader front end
/// splits it into N inputs so the compiler never sees a matrix input, and each
/// of them reports the matrix's own name and type
/// (`tools/yakogl-tools/src/glsl.rs`, `MAT_ATTR_PREFIX`). So the reflection has
/// N rows where GL has one attribute: the one at the lowest location, and the
/// rest are its further columns. Every attribute of every other type is a
/// single row, for which this returns that row's own location.
fn attrib_base_location(p: &GlProgram, i: usize) -> u8 {
    let n = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
    let own = p.rvs.attribs[i].location;
    (0..n).filter(|&j| same_matrix_attrib(p, i, j)).map(|j| p.rvs.attribs[j].location).min().unwrap_or(own)
}

/// Which column of its attribute the reflection row `i` is: 0 for an ordinary
/// attribute and for a matrix's first column, 1.. for the rest.
fn attrib_column(p: &GlProgram, i: usize) -> u8 {
    p.rvs.attribs[i].location.saturating_sub(attrib_base_location(p, i))
}

/// Whether reflection row `i` is the attribute GL enumerates, rather than a
/// further column of one.
fn attrib_is_whole(p: &GlProgram, i: usize) -> bool {
    attrib_column(p, i) == 0
}

/// Two reflection names that are the same uniform.
fn uniform_name_eq(a: &[u8], b: &[u8]) -> bool {
    a == b || uniform_after_instance(a) == uniform_after_instance(b)
}

/// Log the attribute budget's refusal, worded as the packing's are
/// (`shaderc::packing::Unfit`). OpenGL ES 2.0.25 section 2.10.4 counts
/// attributes in generic attribute locations, not by the GLSL ES 1.00
/// Appendix A packing:
///
/// ```text
/// LinkProgram will fail if the assigned binding of an active attribute
/// variable would cause the GL to reference a non-existant generic attribute
/// (one greater than or equal to MAX_VERTEX_ATTRIBS). LinkProgram will fail
/// if the attribute bindings assigned by BindAttribLocation do not leave
/// enough space to assign a location for an active matrix attribute, which
/// requires multiple contiguous generic attributes.
/// ```
///
/// The same section's "A program object will fail to link if the number of
/// active vertex attributes exceeds MAX_VERTEX_ATTRIBS" is read as locations
/// too: aliasing puts two active attributes on one location, and dEQP's
/// `attribute_location.bind_aliasing.max_cond_*` binds 2 x MAX_VERTEX_ATTRIBS
/// of them and expects the program to link.
fn attribs_unfit(log: &mut [u8; INFO_LOG_SIZE], detail: core::fmt::Arguments<'_>) {
    write_log(
        log,
        format_args!(
            "link error: the vertex shader's attributes do not fit MAX_VERTEX_ATTRIBS = {} (OpenGL ES 2.0.25 section \
             2.10.4): {detail}",
            context::MAX_VERTEX_ATTRIBS
        ),
    );
}

/// The vertex inputs a vertex shader gives `layout(location = N)`, by name.
///
/// ES 3.0 section 2.12.3 and GLSL ES 3.00 section 4.3.8.1: such a location
/// wins over glBindAttribLocation, which is ignored for that name. The
/// compiler's reflection does not say whether a location was written or
/// counted on from the previous input, so the link reads the qualifier from
/// the source itself.
struct ExplicitAttribs {
    count: usize,
    /// Each input's name: the field, and the whole name on the heap when
    /// the field cannot hold it ([`heap_name::keep`]).
    name: [[c_char; 32]; SHC_MAX_DECLARED_ATTRIBS],
    long: [HeapName; SHC_MAX_DECLARED_ATTRIBS],
    location: [u8; SHC_MAX_DECLARED_ATTRIBS],
    /// A name the heap had no room to keep: the link fails rather than
    /// lose a qualifier.
    out_of_memory: bool,
}

impl ExplicitAttribs {
    const NONE: ExplicitAttribs = ExplicitAttribs {
        count: 0,
        name: [[0; 32]; SHC_MAX_DECLARED_ATTRIBS],
        long: [HeapName::NONE; SHC_MAX_DECLARED_ATTRIBS],
        location: [0; SHC_MAX_DECLARED_ATTRIBS],
        out_of_memory: false,
    };

    fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Input `i`'s whole name.
    fn name(&self, i: usize) -> &[u8] {
        heap_name::whole(&self.name[i], &self.long[i])
    }

    /// The qualifier's location for the input `name`, if it has one.
    fn get(&self, name: &[u8]) -> Option<u8> {
        (0..self.count).find(|&i| self.name(i) == name).map(|i| self.location[i])
    }

    fn push(&mut self, name: &[u8], location: u32) {
        if self.count < self.name.len() && location <= u8::MAX as u32 {
            match heap_name::keep(&mut self.name[self.count], name) {
                Ok(long) => self.long[self.count] = long,
                Err(()) => {
                    self.out_of_memory = true;
                    return;
                }
            }
            self.location[self.count] = location as u8;
            self.count += 1;
        }
    }

    /// Read `layout(location = N) in <type> name` declarations out of a
    /// vertex shader's NUL-terminated source, as the preprocessor leaves it
    /// ([`with_live_tokens`]). ES 2.0 has no layout qualifier, so nothing is
    /// read there and its answers cannot change.
    fn scan(src: *const c_char) -> ExplicitAttribs {
        if crate::REPORT_ES2 || src.is_null() {
            return ExplicitAttribs::NONE;
        }
        // SAFETY: the shader object's NUL-terminated copy of its source.
        let text = unsafe { util::cstr_bytes(src) };
        /* the rule is GLSL ES 3.00's: a `#version 450` source (the test
         * suite's SPIR-V-style fixtures) is not read */
        if !is_glsl_es300(text) {
            return ExplicitAttribs::NONE;
        }
        with_live_tokens(text, |toks| ExplicitAttribs::scan_tokens(&mut toks.peekable()))
    }

    fn scan_tokens<'t>(toks: &mut Peekable<impl Iterator<Item = &'t [u8]>>) -> ExplicitAttribs {
        let mut out = ExplicitAttribs::NONE;
        while let Some(location) = layout_location(toks) {
            /* the rest of the declaration: it is an input when `in` comes
             * before the type, and the first identifier after the type is
             * the name */
            let (mut is_in, mut seen_type) = (false, false);
            for t in toks.by_ref() {
                match t {
                    b";" | b"{" | b"=" | b"out" | b"uniform" => break,
                    b"in" => is_in = true,
                    b"flat" | b"smooth" | b"centroid" | b"highp" | b"mediump" | b"lowp" | b"invariant" => {}
                    id if is_ident(id) => {
                        if seen_type {
                            if let (true, Some(l)) = (is_in, location) {
                                out.push(id, l);
                            }
                            break;
                        }
                        seen_type = true;
                    }
                    _ => break,
                }
            }
        }
        out
    }
}

impl Drop for ExplicitAttribs {
    fn drop(&mut self) {
        for l in self.long.iter_mut() {
            l.free();
        }
    }
}

/// Advance `toks` past the next `layout( ... )` and give its `location = N`,
/// `Some(None)` when it has none; `None` when no layout qualifier is left.
fn layout_location<'t>(toks: &mut Peekable<impl Iterator<Item = &'t [u8]>>) -> Option<Option<u32>> {
    loop {
        if toks.next()? == b"layout" && toks.next_if_eq(&&b"("[..]).is_some() {
            break;
        }
    }
    let mut location = None;
    let mut depth = 1;
    while let Some(t) = toks.next() {
        match t {
            b"(" => depth += 1,
            b")" => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            b"location" if toks.next() == Some(&b"="[..]) => {
                location = toks.next().and_then(parse_decimal);
            }
            _ => {}
        }
    }
    Some(location)
}

/// Run `scan` over the token spellings of a GLSL ES 3.00 `text` that the
/// preprocessor keeps: the groups a conditional leaves out are not there and
/// a macro is expanded, so a location written through one is read.
///
/// That is the in-process compiler's own preprocessor ([`pp::preprocess`]),
/// run in its scratch. A build without it links only the fixed sources of
/// its offline table, and reads them raw ([`AttribTokens`]): comments and
/// directive lines are skipped, but both sides of a conditional are read and
/// a macro-written location is not seen. The raw reading is also what a
/// source the preprocessor refuses, or a link while the scratch is lent out,
/// gets.
///
/// [`pp::preprocess`]: crate::shaderc::online::pp::preprocess
fn with_live_tokens<R>(text: &[u8], mut scan: impl FnMut(&mut dyn Iterator<Item = &[u8]>) -> R) -> R {
    #[cfg(feature = "shaderc-online")]
    if let Some(r) = preprocessed(text, &mut scan) {
        return r;
    }
    scan(&mut AttribTokens { text, pos: 0 })
}

/// [`with_live_tokens`] through the preprocessor; `None` when it cannot run.
#[cfg(feature = "shaderc-online")]
fn preprocessed<R>(text: &[u8], scan: &mut impl FnMut(&mut dyn Iterator<Item = &[u8]>) -> R) -> Option<R> {
    use crate::shaderc::online::{lexer::Tok, pp, store};
    let src = core::str::from_utf8(text).ok()?;
    store::with_scratch(|a| {
        let src = a.alloc_str(src).ok()?;
        let p = pp::preprocess(a, src).ok()?;
        Some(scan(&mut p.tokens.iter().take_while(|t| t.kind != Tok::Eof).map(|t| t.text.as_bytes())))
    })?
}

/// Tokens of raw GLSL source for [`with_live_tokens`]: identifiers and
/// numbers whole, any other byte alone, no whitespace, comments or `#` lines.
struct AttribTokens<'a> {
    text: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for AttribTokens<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let t = self.text;
        loop {
            let c = *t.get(self.pos)?;
            if c.is_ascii_whitespace() {
                self.pos += 1;
            } else if c == b'/' && t.get(self.pos + 1) == Some(&b'/') {
                while t.get(self.pos).is_some_and(|&b| b != b'\n') {
                    self.pos += 1;
                }
            } else if c == b'/' && t.get(self.pos + 1) == Some(&b'*') {
                self.pos += 2;
                while self.pos < t.len() && !(t[self.pos] == b'*' && t.get(self.pos + 1) == Some(&b'/')) {
                    self.pos += 1;
                }
                self.pos = (self.pos + 2).min(t.len());
            } else if c == b'#' {
                /* a directive runs to its line's end, a backslash continuing it */
                while let Some(&b) = t.get(self.pos) {
                    if b == b'\n' && (self.pos == 0 || t[self.pos - 1] != b'\\') {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        let start = self.pos;
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        if word(t[start]) {
            while t.get(self.pos).is_some_and(|&b| word(b)) {
                self.pos += 1;
            }
        } else {
            self.pos += 1;
        }
        Some(&t[start..self.pos])
    }
}

/// Whether the source's `#version` line says `300 es`.
fn is_glsl_es300(text: &[u8]) -> bool {
    /* the tokenizer skips directives, so find the line by hand */
    let Some(at) = text.windows(8).position(|w| w == b"#version") else {
        return false;
    };
    let line = text[at + 8..].split(|&b| b == b'\n').next().unwrap_or(&[]);
    let mut toks = AttribTokens { text: line, pos: 0 };
    matches!((toks.next(), toks.next()), (Some(b"300"), Some(b"es")))
}

fn is_ident(t: &[u8]) -> bool {
    t.first().is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
}

fn parse_decimal(t: &[u8]) -> Option<u32> {
    let t = t.strip_suffix(b"u").unwrap_or(t);
    if t.is_empty() || !t.iter().all(u8::is_ascii_digit) {
        return None;
    }
    t.iter().try_fold(0u32, |a, &d| a.checked_mul(10)?.checked_add((d - b'0') as u32))
}

/// The locations an output of type `ty` takes: a matrix one per column.
fn output_type_slots(ty: &[u8]) -> u32 {
    let Some(rest) = ty.strip_prefix(b"mat") else {
        return 1;
    };
    match rest.first() {
        Some(&d @ b'2'..=b'4') => (d - b'0') as u32,
        _ => 1,
    }
}

/// ES 3.0 3.9.2 / GLSL ES 3.00 4.3.8.2: the fragment shader's explicit
/// `layout(location = N) out` declarations must not share a location and
/// must lie below GL_MAX_DRAW_BUFFERS (`backend::draw_targets()`). Read from
/// the source as the preprocessor leaves it ([`with_live_tokens`]), as the
/// vertex inputs' qualifiers are (the compile's record does not keep them).
/// Err: the log line. Outputs without a location are placed by the compiler
/// and not seen here; ES 2.0 has no such qualifier.
fn check_fragment_output_locations(src: *const c_char, log: &mut [u8; INFO_LOG_SIZE]) -> Result<(), ()> {
    if crate::REPORT_ES2 || src.is_null() {
        return Ok(());
    }
    // SAFETY: the shader object's NUL-terminated copy of its source.
    let text = unsafe { util::cstr_bytes(src) };
    if !is_glsl_es300(text) {
        return Ok(());
    }
    let limit = crate::backend::draw_targets() as u32;
    with_live_tokens(text, |toks| check_output_tokens(&mut toks.peekable(), limit, log))
}

fn check_output_tokens<'t>(
    toks: &mut Peekable<impl Iterator<Item = &'t [u8]>>,
    limit: u32,
    log: &mut [u8; INFO_LOG_SIZE],
) -> Result<(), ()> {
    let mut taken: [(u32, u32); 32] = [(0, 0); 32];
    let mut n = 0;
    while let Some(location) = layout_location(toks) {
        let (mut is_out, mut slots, mut seen_type) = (false, 1u32, false);
        let mut count = 1u32;
        while let Some(t) = toks.next() {
            match t {
                b";" | b"{" | b"=" | b"in" | b"uniform" => break,
                b"out" => is_out = true,
                b"flat" | b"smooth" | b"centroid" | b"highp" | b"mediump" | b"lowp" | b"invariant" => {}
                id if is_ident(id) && !seen_type => {
                    seen_type = true;
                    slots = output_type_slots(id);
                }
                id if is_ident(id) => {
                    /* the name; an array size follows it */
                    if toks.next_if_eq(&&b"["[..]).is_some() {
                        count = toks.next().and_then(parse_decimal).unwrap_or(1).max(1);
                    }
                    break;
                }
                _ => break,
            }
        }
        let (true, Some(loc)) = (is_out && seen_type, location) else {
            continue;
        };
        let (first, end) = (loc, loc.saturating_add(slots.saturating_mul(count)));
        if end > limit {
            write_log(
                log,
                format_args!(
                    "link error: fragment output at location {first} ends at {end}, beyond the {limit} draw buffers"
                ),
            );
            return Err(());
        }
        if let Some(&(f, _)) = taken[..n].iter().find(|&&(f, e)| first < e && f < end) {
            write_log(
                log,
                format_args!(
                    "link error: fragment outputs at location {first} and {f} overlap: one location, two outputs"
                ),
            );
            return Err(());
        }
        if n < taken.len() {
            taken[n] = (first, end);
            n += 1;
        }
    }
    Ok(())
}

/// Whether `map` puts an active attribute somewhere other than the compile's
/// reflection rows do, and every active attribute has a row to compare with.
///
/// The record keeps one row per location, so two inputs the compile placed on
/// one location (an unqualified input counted onto a qualified one's
/// location; reflect.rs) have one row between them. The map built from the
/// rows then lacks the other, and compiling again with it would be refused;
/// that shader keeps the placement the compile decided.
fn layout_differs(p: &GlProgram, layout: &Layout<'_>) -> bool {
    let n = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
    let base = |k: usize| {
        let name = layout.names[k];
        (0..n).filter(|&i| shaderc::attrib_name(&p.rvs, i) == name).map(|i| p.rvs.attribs[i].location).min()
    };
    let map = &layout.map;
    let mut active = (0..map.count as usize).filter(|&k| attrib_is_active(&map.b[k]));
    active.clone().all(|k| base(k).is_some()) && active.any(|k| base(k).is_some_and(|b| b != map.b[k].location))
}

/// The link's attribute layout ([`attrib_layout`]): the map, each entry's
/// whole name (`names[k]` names `map.b[k]`: the vertex shader's own, through
/// `shaderc::declared_name` / `attrib_name`), and whether two entries alias.
struct Layout<'v> {
    map: ShcAttribMap,
    names: [&'v [u8]; SHC_MAX_DECLARED_ATTRIBS],
    aliases: bool,
}

/// glBindAttribLocation's names of a program, whole: bind `i`'s name is the
/// `GlAttribBind::name` field, or `longs[i]` when the field cannot hold it
/// ([`ProgState::bind_longs`]).
pub(super) fn bind_name<'a>(binds: &'a [GlAttribBind], longs: &'a [HeapName], i: usize) -> &'a [u8] {
    heap_name::whole(&binds[i].name, longs.get(i).unwrap_or(&HeapName::NONE))
}

/// The index the last glBindAttribLocation of `name` gave, if any.
fn bound_index(p: &GlProgram, longs: &[HeapName], name: &[u8]) -> Option<u8> {
    let binds = &p.attrib_binds[..(p.num_attrib_binds as usize).min(MAX_ATTRIB_BINDS)];
    (0..binds.len()).rev().find(|&i| bind_name(binds, longs, i) == name).map(|i| binds[i].index)
}

/// The long bind names of `program` ([`ProgState::bind_longs`]); empty when
/// every name fits its field.
pub(super) fn bind_longs(group: usize, program: GLuint) -> &'static [HeapName] {
    // SAFETY: single-threaded by contract; a plain read of the slot.
    let b = unsafe { STATE.get() }.bind_longs[group][obj_index(program)];
    if b.is_null() {
        return &[];
    }
    // SAFETY: a live block owned by the slot until the program goes away.
    unsafe { &*b }
}

/// Free a program's long bind names.
fn drop_bind_longs(slot: &mut *mut [HeapName; MAX_ATTRIB_BINDS]) {
    let b = core::mem::replace(slot, core::ptr::null_mut());
    if !b.is_null() {
        // SAFETY: the block `set_bind_name` took from util::malloc, owned by
        // this slot only; each name is freed once, then the block.
        unsafe {
            for n in (*b).iter_mut() {
                n.free();
            }
            util::free(b as *mut core::ffi::c_void);
        }
    }
}

/// The long bind names of `program`, taken out of its slot (null when it
/// has none): a program binary's load links with the binary's bindings and
/// gives the program's own back with [`put_bind_longs`].
#[cfg(not(feature = "report-es2"))]
pub(super) fn take_bind_longs(group: usize, program: GLuint) -> *mut [HeapName; MAX_ATTRIB_BINDS] {
    // SAFETY: single-threaded by contract; taken for this call only.
    core::mem::replace(&mut unsafe { STATE.get() }.bind_longs[group][obj_index(program)], core::ptr::null_mut())
}

/// Give `program` back the long bind names [`take_bind_longs`] took; the
/// ones in the slot now are freed.
#[cfg(not(feature = "report-es2"))]
pub(super) fn put_bind_longs(group: usize, program: GLuint, longs: *mut [HeapName; MAX_ATTRIB_BINDS]) {
    // SAFETY: single-threaded by contract; taken for this call only.
    let slot = &mut unsafe { STATE.get() }.bind_longs[group][obj_index(program)];
    drop_bind_longs(slot);
    *slot = longs;
}

/// Bind `i` of `program` named `name`: the field, and the whole name on the
/// heap when the field cannot hold it. Err(()) when the heap has no room.
pub(super) fn set_bind_name(group: usize, program: GLuint, p: &mut GlProgram, i: usize, name: &[u8]) -> Result<(), ()> {
    // SAFETY: single-threaded by contract; taken for this call only.
    let slot = &mut unsafe { STATE.get() }.bind_longs[group][obj_index(program)];
    let mut long = heap_name::keep(&mut p.attrib_binds[i].name, name)?;
    if slot.is_null() && long.is_none() {
        return Ok(());
    }
    if slot.is_null() {
        // SAFETY: a plain heap block of MAX_ATTRIB_BINDS names, freed by
        // drop_bind_longs.
        let b = unsafe { util::malloc(core::mem::size_of::<[HeapName; MAX_ATTRIB_BINDS]>()) }
            as *mut [HeapName; MAX_ATTRIB_BINDS];
        if b.is_null() {
            long.free();
            return Err(());
        }
        // SAFETY: a fresh block of the array's size and alignment (malloc's).
        unsafe { b.write([HeapName::NONE; MAX_ATTRIB_BINDS]) };
        *slot = b;
    }
    // SAFETY: the slot's live block.
    let names = unsafe { &mut **slot };
    names[i].free();
    names[i] = long;
    Ok(())
}

/// Every attribute the vertex shader `vs` declares, with the location the link
/// gives it (`ShcAttribMap`), and whether two of them alias. A bound attribute
/// takes glBindAttribLocation's index (a matrix its columns from there), unless
/// the shader gives it `layout(location = N)`: that wins (`explicit`); an
/// unbound one the lowest run of free locations, in declaration order. Err
/// (with a log line) when an unbound attribute finds no room.
fn attrib_layout<'v>(
    p: &GlProgram,
    longs: &[HeapName],
    vs: &'v ShcShader,
    explicit: &ExplicitAttribs,
    log: &mut [u8; INFO_LOG_SIZE],
) -> Result<Layout<'v>, ()> {
    let mut map = ShcAttribMap::ZERO;
    let mut names: [&'v [u8]; SHC_MAX_DECLARED_ATTRIBS] = [&[]; SHC_MAX_DECLARED_ATTRIBS];
    /* the declared attributes: the compile's own list when it left the
     * layout to the link, else its rows (a matrix is one row per column,
     * all under its name); every name whole (`shaderc::declared_name`,
     * `attrib_name`), and an entry whose name its field cannot hold names
     * its declaration (`decl`), which the back end finds it by */
    let n = if vs.layout_at_link != 0 && !vs.declared.is_null() {
        let declared = shaderc::declared(vs);
        for (i, (d, s)) in map.b.iter_mut().zip(declared).enumerate() {
            *d = ShcAttribBinding { location: SHC_ATTRIB_NO_LOCATION, ..*s };
            names[i] = shaderc::declared_name(vs, i);
        }
        declared.len().min(SHC_MAX_DECLARED_ATTRIBS)
    } else {
        let rows = (vs.num_attribs as usize).min(vs.attribs.len());
        let mut n = 0;
        for i in 0..rows {
            let a = &vs.attribs[i];
            let name = shaderc::attrib_name(vs, i);
            if names[..n].contains(&name) {
                continue;
            }
            /* a back end that lists a matrix as one row (the Mali,
             * gl/draw.rs `vertex_inputs` splits it) has its columns in the
             * type: a mat2 bound to 1 takes 1 and 2, and a vec4 bound to 2
             * aliases its column 1 */
            let rows_of = (0..rows).filter(|&o| shaderc::attrib_name(vs, o) == name).count();
            let columns = rows_of.max(gl_type_shape(a.gl_type).0);
            /* a row is an attribute the shader reads */
            map.b[n] = ShcAttribBinding {
                name: a.name,
                location: SHC_ATTRIB_NO_LOCATION,
                columns: columns as u8,
                gl_type: a.gl_type,
                active: 1,
                decl: shaderc::attrib_decl(vs, i),
            };
            names[n] = name;
            n += 1;
        }
        n
    };
    map.count = n as u8;
    const LOCS: usize = context::MAX_VERTEX_ATTRIBS;
    let mut taken = [false; LOCS];
    let mut aliases = false;
    /* an attribute the shader never reads is not active (ES 2.0 2.10.4):
     * it takes no location and aliases nothing, bound or not */
    for (d, name) in map.b[..n].iter_mut().zip(names).filter(|(d, _)| attrib_is_active(d)) {
        if let Some(at) = explicit.get(name).or(bound_index(p, longs, name)) {
            d.location = at;
            let end = (at as usize + d.columns.max(1) as usize).min(LOCS);
            for t in taken.iter_mut().take(end).skip(at as usize) {
                aliases |= *t;
                *t = true;
            }
        }
    }
    for (d, name) in map.b[..n].iter_mut().zip(names) {
        if d.location != SHC_ATTRIB_NO_LOCATION || !attrib_is_active(d) {
            continue;
        }
        let cols = d.columns.max(1) as usize;
        let Some(l) = (0..=LOCS.saturating_sub(cols)).find(|&l| taken[l..l + cols].iter().all(|t| !t)) else {
            attribs_unfit(log, format_args!("no {cols} free location(s) left for '{}'", Bytes(name)));
            return Err(());
        };
        d.location = l as u8;
        taken[l..l + cols].iter_mut().for_each(|t| *t = true);
    }
    Ok(Layout { map, names, aliases })
}

/// A declared attribute the shader reads. One whose compile did not describe
/// it (`gl_type` 0, a back end from before the field) counts as read.
fn attrib_is_active(d: &ShcAttribBinding) -> bool {
    d.gl_type == 0 || d.active != 0
}

/// The link-time attribute layout (SHADERC_NOTES.md): when the vertex
/// shader's compile left its inputs to the link (`layout_at_link`) or the
/// bindings alias, compile it again with the layout and make that the
/// program's vertex shader. Ok(Some(its active attributes)) when it did; Err after writing the link
/// error (the compiler's own log included).
fn link_attrib_layout(
    group: usize,
    program: GLuint,
    p: &mut GlProgram,
    vs_src: *const c_char,
    explicit: &ExplicitAttribs,
    log: &mut [u8; INFO_LOG_SIZE],
) -> Result<Option<Option<ActiveAttribs>>, LinkFailure> {
    let deferred = p.rvs.layout_at_link != 0;
    if explicit.out_of_memory {
        write_log(log, format_args!("link error: out of memory for an attribute's name"));
        return Err(LinkFailure::Refused(-util::ENOMEM));
    }
    let longs = bind_longs(group, program);
    let layout = attrib_layout(p, longs, &p.rvs, explicit, log).map_err(|()| LinkFailure::Error)?;
    /* A shader with layout(location) qualifiers has its unqualified inputs
     * counted on from the qualified ones by the compiler, which may land on a
     * location a later qualifier or a binding takes: the layout is decided
     * here whenever it differs from what the compile placed. */
    let moved = !explicit.is_empty() && layout_differs(p, &layout);
    if !deferred && !layout.aliases && !moved {
        return Ok(None);
    }
    /* the active attributes with their whole names, kept before the relink
     * replaces the shader the names are read from */
    let kept = active_entries(&layout);
    let map = layout.map;
    let Some(relink) = shaderc::backend().and_then(|b| b.compile_vs_linked) else {
        if deferred {
            write_log(
                log,
                format_args!(
                    "link error: the vertex shader's attributes need their layout at link, which this shader compiler does not do"
                ),
            );
            /* a valid program this build cannot link */
            return Err(LinkFailure::Refused(-util::ENOTSUP));
        }
        return Ok(None); /* aliasing handled as before */
    };
    if vs_src.is_null() {
        write_log(log, format_args!("link error: the vertex shader's source is gone"));
        return Err(LinkFailure::Error);
    }
    let mut out = ShcShader::ZERO;
    let mut clog = [0u8; INFO_LOG_SIZE];
    let note = super::compile_note::start();
    // SAFETY: the source is the shader object's NUL-terminated copy; `map`
    // and `out` live across the call; the log buffer is INFO_LOG_SIZE bytes.
    let rc = super::draw::with_keep_room(|| unsafe {
        relink(vs_src, &map, &p.rfs, &mut out, clog.as_mut_ptr() as *mut c_char, INFO_LOG_SIZE)
    });
    note.done(super::compile_note::Kind::App, "glLinkProgram attributes", shaderc::SHC_STAGE_VERTEX, rc);
    if rc != 0 {
        write_log(
            log,
            format_args!(
                "link error: the vertex shader with the program's attribute locations: {}",
                Bytes(&clog[..clog.iter().position(|&b| b == 0).unwrap_or(clog.len())])
            ),
        );
        return Err(LinkFailure::of(rc));
    }
    /* ES 2.0 2.10.4: more active locations than GL_MAX_VERTEX_ATTRIBS is a
     * link error; the record has one row per active location */
    let rows = (out.num_attribs as usize).min(out.attribs.len());
    let mut active = [false; 256];
    for a in &out.attribs[..rows] {
        active[a.location as usize] = true;
    }
    let count = active.iter().filter(|a| **a).count();
    if count > context::MAX_VERTEX_ATTRIBS {
        attribs_unfit(log, format_args!("{count} active locations"));
        shaderc::release_shader(&out);
        return Err(LinkFailure::Error);
    }
    shaderc::release_shader(&p.rvs);
    p.rvs = out;
    Ok(Some(kept))
}

/// The program's vertex shader for its fragment shader: `compile_vs_linked`
/// with no map. A back end that builds one from the fragment shader's facts
/// (the Mali: Mesa's link keeps only the varyings and components the
/// fragment shader reads) hands it over, and it becomes the program's, as
/// the attribute relink's does (released when the program is linked again
/// or deleted). Ok when it builds none (1), or has no such path; Err after
/// writing the link error.
fn link_vs_for_fs(p: &mut GlProgram, vs_src: *const c_char, log: &mut [u8; INFO_LOG_SIZE]) -> Result<(), LinkFailure> {
    let Some(relink) = shaderc::backend().and_then(|b| b.compile_vs_linked) else {
        return Ok(());
    };
    if vs_src.is_null() {
        /* no source to build from: the shader's own is the program's, and
         * the back end's link rules say whether that pairs */
        return Ok(());
    }
    let mut out = ShcShader::ZERO;
    let mut clog = [0u8; INFO_LOG_SIZE];
    let note = super::compile_note::start();
    // SAFETY: the source is the shader object's NUL-terminated copy; the
    // fragment shader and `out` live across the call; the log buffer is
    // INFO_LOG_SIZE bytes.
    let rc = super::draw::with_keep_room(|| unsafe {
        relink(vs_src, core::ptr::null(), &p.rfs, &mut out, clog.as_mut_ptr() as *mut c_char, INFO_LOG_SIZE)
    });
    note.done(super::compile_note::Kind::App, "glLinkProgram vertex for fragment", shaderc::SHC_STAGE_VERTEX, rc);
    match rc {
        1 => Ok(()),
        0 => {
            shaderc::release_shader(&p.rvs);
            p.rvs = out;
            Ok(())
        }
        _ => {
            write_log(
                log,
                format_args!(
                    "link error: the vertex shader for the program's fragment shader: {}",
                    Bytes(&clog[..clog.iter().position(|&b| b == 0).unwrap_or(clog.len())])
                ),
            );
            Err(LinkFailure::of(rc))
        }
    }
}

/// The active attributes of a relinked program, in declaration order: the
/// link's map entries and each one's whole name, kept on the heap when its
/// 32-byte field cannot hold it.
pub(super) struct ActiveAttribs {
    pub map: ShcAttribMap,
    long: [HeapName; SHC_MAX_DECLARED_ATTRIBS],
}

impl ActiveAttribs {
    /// Entry `k`'s whole name.
    pub fn name(&self, k: usize) -> &[u8] {
        heap_name::whole(&self.map.b[k].name, &self.long[k])
    }

    pub fn len(&self) -> usize {
        (self.map.count as usize).min(self.map.b.len())
    }
}

impl Drop for ActiveAttribs {
    fn drop(&mut self) {
        for l in self.long.iter_mut() {
            l.free();
        }
    }
}

/// The active entries of a link's attribute layout, in declaration order, or
/// None when the compile did not describe its declared attributes (an entry
/// with no `gl_type`) or the heap has no room for a long name: then the
/// record's rows answer, as before the fields; they read whole names too
/// (`shaderc::attrib_name`).
fn active_entries(layout: &Layout<'_>) -> Option<ActiveAttribs> {
    let map = &layout.map;
    let all = &map.b[..(map.count as usize).min(map.b.len())];
    if all.iter().any(|d| d.gl_type == 0) {
        return None;
    }
    let mut out = ActiveAttribs { map: ShcAttribMap::ZERO, long: [HeapName::NONE; SHC_MAX_DECLARED_ATTRIBS] };
    for (d, name) in all.iter().zip(layout.names).filter(|(d, _)| d.active != 0) {
        let k = out.map.count as usize;
        out.map.b[k] = *d;
        out.long[k] = heap_name::keep(&mut out.map.b[k].name, name).ok()?;
        out.map.count += 1;
    }
    Some(out)
}

/// Keep `active` as the program's active attributes (`active_attribs`); when
/// the heap has no room the record's rows answer.
fn keep_active_attribs(slot: &mut *mut ActiveAttribs, active: ActiveAttribs) {
    // SAFETY: a plain heap block for one value, freed by drop_active_attribs.
    let m = unsafe { util::malloc(core::mem::size_of::<ActiveAttribs>()) } as *mut ActiveAttribs;
    if !m.is_null() {
        // SAFETY: m is a fresh block of the value's size and alignment (malloc's).
        unsafe { m.write(active) };
        *slot = m;
    }
}

/// Let go of a program's copy of its active attributes (`active_attribs`).
fn drop_active_attribs(slot: &mut *mut ActiveAttribs) {
    let m = core::mem::replace(slot, core::ptr::null_mut());
    if !m.is_null() {
        // SAFETY: from keep_active_attribs, owned by this slot only: its
        // names are freed by its Drop, then the block.
        unsafe {
            core::ptr::drop_in_place(m);
            util::free(m as *mut core::ffi::c_void);
        }
    }
}

/// The active attributes of a relinked program (`ProgState::active_attribs`).
fn relinked_attribs(group: usize, program: GLuint) -> Option<&'static ActiveAttribs> {
    // SAFETY: single-threaded by contract; a plain read of the slot.
    let m = unsafe { STATE.get() }.active_attribs[group][obj_index(program)];
    // SAFETY: a live block owned by the slot until the next link or delete.
    (!m.is_null()).then(|| unsafe { &*m })
}

/// Generic attribute index per VS input: the GLSL location, unless the app
/// bound the name to another index before the link (glBindAttribLocation).
/// An input with `layout(location = N)` (`explicit`) ignores the binding.
/// A VS input location beyond the 16-entry table fails the link: the C read
/// `attrib_app_index[location]` past the array for it.
fn build_attrib_indices(
    p: &mut GlProgram,
    longs: &[HeapName],
    explicit: &ExplicitAttribs,
    log: &mut [u8; INFO_LOG_SIZE],
) -> i32 {
    for (i, a) in p.attrib_app_index.iter_mut().enumerate() {
        *a = i as u8;
    }
    let num_attribs = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
    for i in 0..num_attribs {
        let a = p.rvs.attribs[i];
        let name = shaderc::attrib_name(&p.rvs, i);
        if a.location as usize >= p.attrib_app_index.len() {
            write_log(
                log,
                format_args!(
                    "link error: attribute '{}' has location {}, beyond the {} vertex inputs",
                    Bytes(name),
                    a.location,
                    p.attrib_app_index.len()
                ),
            );
            return -1;
        }
        let mut app = a.location;

        /* glBindAttribLocation names an attribute, and a matrix attribute is
         * N of these rows: binding it to index k puts its columns at
         * k..k+N-1, so each row takes the bound index plus its own column.
         * Giving every column the same index would make them collide with
         * each other and fail the link below. */
        let column = attrib_column(p, i);
        if explicit.get(name).is_none() {
            if let Some(index) = bound_index(p, longs, name) {
                app = index.saturating_add(column);
            }
        }
        if app as usize >= p.attrib_app_index.len() {
            write_log(
                log,
                format_args!(
                    "link error: attribute '{}' is bound to index {}, beyond the {} vertex inputs",
                    Bytes(name),
                    app,
                    p.attrib_app_index.len()
                ),
            );
            return -1;
        }
        p.attrib_app_index[a.location as usize] = app;
    }
    /* Two attributes on one index is ALIASING, and the GL allows it
     * (ES 2.0 2.10.4): it works when only one of them is active in the
     * executable, or when no path through the shader consumes more than one
     * of a set aliased together. A link error is permitted only when every
     * path consumes several, and "implementations are not required to
     * generate an error in this case" -- so refusing every alias, which this
     * used to do, refuses programs the GL says must link.
     *
     * dEQP holds us to it: `attribute_location.bind_aliasing.cond_*` and
     * `.max_cond_*` bind two names to one index behind a conditional that
     * reads one of them, and expect a linked program that draws.
     *
     * Nothing below needs protecting from it. `draw.rs` gives each input its
     * own staging from the one array the shared index names
     * (`two_inputs_bound_to_one_attribute_index_get_their_own_staging`), so
     * two inputs reading index 5 both read index 5, which is what aliasing
     * means. Detecting the every-path case would need the shader's control
     * flow, which the reflection does not carry, and the GL does not ask for
     * it. */
    0
}

/// Dwords of a stage's uniform block: the table's `uniform_dwords` (what the
/// shader reads and `draw` uploads), extended to the end of every member the
/// reflection places behind it. The reflection can lay a member out past
/// `uniform_dwords` (FemtoVG's discard fragment shaders: `frag[14]` spans
/// dwords 0..56 of a 52-dword block, `viewSize` sits at 56); a block sized to
/// `uniform_dwords` alone refused every write of those uniforms
/// (upstream bcef68b), so glUniform4fv(frag, 14, ..) never reached the GPU.
/// The upload size stays `uniform_dwords`: the dwords behind it are storage
/// the shader does not read. At most what a stage of this GPU carries,
/// default block and uniform blocks together
/// ([`context::MAX_STAGE_UNIFORM_DWORDS`]).
fn block_dwords(sh: &shaderc::ShcShader) -> usize {
    let layout_end = sh
        .uniform_table()
        .iter()
        .filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK)
        .map(|u| u.dword_off as usize + u.dwords as usize)
        .max()
        .unwrap_or(0);
    (sh.uniform_dwords as usize).max(layout_end).min(context::MAX_STAGE_UNIFORM_DWORDS)
}

#[no_mangle]
pub unsafe extern "C" fn glLinkProgram(program: GLuint) {
    gl_trace!(glLinkProgram);
    const FUNC: &str = "glLinkProgram";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some((vs, fs)) = program_or_error(c, program, FUNC).map(|p| (p.vs, p.fs)) else {
        return;
    };
    /* ES 3.0 2.11.7: a program an active transform feedback object uses
     * cannot be linked */
    if super::tf::program_in_use(c, program) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let linked = match link_inputs(c, program, vs, fs) {
        Ok(inputs) => {
            let ok = link_with(c, program, &inputs);
            #[cfg(not(feature = "report-es2"))]
            if ok.is_ok() {
                super::program_binary::capture(c, program, &inputs);
            }
            ok
        }
        Err((why, failure)) => {
            /* the old link is gone all the same */
            link_reset(c, program);
            // SAFETY: single-threaded by contract; link_reset holds no reference.
            write_log(&mut STATE.get().log[c.group as usize][obj_index(program)], format_args!("{why}"));
            Err(failure)
        }
    };
    /* A link that failed says why on the console, as a compile that failed
     * does (shader.rs): an application may never read the info log. A
     * refusal in the one form every refusal has (refusal.rs), a link error
     * in its own line. */
    // SAFETY: single-threaded by contract; the link holds no reference.
    let log = log_text(&STATE.get().log[c.group as usize][obj_index(program)]);
    if linked.is_err() {
        refusal::announce_form();
    }
    match linked {
        Ok(()) => {}
        Err(LinkFailure::Refused(errno)) => refusal::log_refusal(Refused::Link { program }, errno, log),
        Err(LinkFailure::Error) => {
            if crate::osal::ops().and_then(|o| o.log).is_some() {
                glog!("glLinkProgram({}): {}", program, Bytes(log));
            }
        }
    }
}

/// Why a link failed; the info log says it in words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum LinkFailure {
    /// The program is wrong: a link error the GL defines, or a back end's
    /// `-EINVAL`.
    Error,
    /// The program is valid and this library cannot link it: the errno
    /// (a back end's other than `-EINVAL`, [`refusal::is_refusal`]).
    Refused(i32),
}

impl LinkFailure {
    /// The failure a back end's return code `rc` (< 0) says.
    fn of(rc: i32) -> Self {
        if refusal::is_refusal(rc) {
            LinkFailure::Refused(rc)
        } else {
            LinkFailure::Error
        }
    }
}

/// What a program is linked from: the two stages' sources and compiles and
/// the transform feedback request. glLinkProgram takes them from the
/// attached shader objects.
pub(super) struct LinkInputs<'a> {
    /// The vertex shader's NUL-terminated source, or null.
    pub(super) vs_src: *const c_char,
    /// The fragment shader's NUL-terminated source, or null (read by the
    /// program binary's capture, G7, which a report-es2 build lacks).
    #[cfg_attr(feature = "report-es2", allow(dead_code))]
    pub(super) fs_src: *const c_char,
    pub(super) rvs: ShcShader,
    pub(super) rfs: ShcShader,
    pub(super) tf: super::tf::TfRequest<'a>,
}

/// glLinkProgram's inputs from the shader objects `vs` and `fs`. Err: the
/// link error for the info log.
fn link_inputs(
    c: &GlContext,
    program: GLuint,
    vs: GLuint,
    fs: GLuint,
) -> Result<LinkInputs<'static>, (&'static str, LinkFailure)> {
    /* A stage the offline table lacks reports COMPILE_STATUS true so the
     * application compiles the other stage too (its text is logged once),
     * but no program can be made of it (upstream 18692b4). */
    let missing = |h: GLuint| c.shader_ref(h).is_some_and(|s| s.missing);
    if c.shader_ref(vs).is_some() && c.shader_ref(fs).is_some() && (missing(vs) || missing(fs)) {
        /* a valid program the offline table cannot give: refused, as the
         * precompiled tier refuses a text it lacks (-ENOENT) */
        let why = if missing(vs) {
            "link error: the vertex shader is not in the offline table"
        } else {
            "link error: the fragment shader is not in the offline table"
        };
        return Err((why, LinkFailure::Refused(-util::ENOENT)));
    }
    let compiled = |h: GLuint| c.shader_ref(h).filter(|s| s.compiled).map(|s| s.compiled_shader);
    let (Some(rvs), Some(rfs)) = (compiled(vs), compiled(fs)) else {
        return Err(("link error: vertex and fragment shaders must be attached and compiled", LinkFailure::Error));
    };
    let source = |h: GLuint| c.shader_ref(h).map_or(core::ptr::null(), |s| s.source);
    Ok(LinkInputs { vs_src: source(vs), fs_src: source(fs), rvs, rfs, tf: super::tf::pending(c.group, program) })
}

/// A link starts: the previous result is gone, whatever happens next.
unsafe fn link_reset(c: &mut GlContext, program: GLuint) {
    let ctx = c.group as usize;
    // SAFETY: single-threaded by contract; the callers hold no other reference to STATE.
    let st = STATE.get();
    st.validated[ctx][obj_index(program)] = false; /* GL: a link resets it */
    #[cfg(not(feature = "report-es2"))]
    super::program_binary::forget(c.group, program);
    if !crate::REPORT_ES2 {
        super::tf::link_begin(c.group, program);
    }
    if let Some(p) = c.program(program) {
        p.linked = false;
        p.free_uniforms();
    }
    st.log[ctx][obj_index(program)][0] = 0;
    st.loc_release(ctx, obj_index(program));
    st.blocks[ctx][obj_index(program)].count = 0;
    draw::invalidate_program(c, program);
}

/// Link `program` from `inputs`: the link of ES 3.0 2.12.3 after the entry
/// point's checks. Ok when the program is linked; on a failure the info log
/// says why and the error whether it was refused.
///
/// # Safety
/// `inputs.vs_src` is null or a NUL-terminated string.
pub(super) unsafe fn link_with(c: &mut GlContext, program: GLuint, inputs: &LinkInputs) -> Result<(), LinkFailure> {
    const FUNC: &str = "glLinkProgram";
    let ctx = c.group as usize;
    link_reset(c, program);
    // SAFETY: single-threaded by contract; taken once here.
    let st = STATE.get();
    let tab = &mut st.building[ctx];
    let log = &mut st.log[ctx][obj_index(program)];
    let blocks = &mut st.blocks[ctx][obj_index(program)];
    let (rvs, rfs) = (inputs.rvs, inputs.rfs);
    /* ES 2.0 report: a link fails when the varyings to capture exceed
     * MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS, which is 0 there --
     * transform feedback is not implemented. */
    let tf = st.tf_varyings[ctx][obj_index(program)];
    if !crate::REPORT_ES2 {
        /* ES 3.0 2.11.8: the requested varyings are resolved against the
         * vertex shader's outputs; the link errors are the spec's (tf.rs) */
        if super::tf::link_resolve(c.group, program, inputs.vs_src, &inputs.tf, &mut |a| write_log(log, a)).is_err() {
            return Err(LinkFailure::Error);
        }
    } else if tf > 0 {
        write_log(
            log,
            format_args!(
                "link error: {tf} transform feedback varying(s) requested; MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS is 0 (transform feedback is not implemented)"
            ),
        );
        return Err(LinkFailure::Error);
    }

    if check_sampler_counts(&rvs, &rfs, log).is_err() {
        return Err(LinkFailure::Error);
    }
    if check_uniform_packing(&rvs, &rfs, log).is_err() {
        return Err(LinkFailure::Error);
    }
    if check_fragment_output_locations(inputs.fs_src, log).is_err() {
        return Err(LinkFailure::Error);
    }

    let p = &mut c.objs().programs[obj_index(program)];
    /* The program's own copies, held until it is linked again or deleted:
     * the shader objects may be recompiled or deleted meanwhile. Taken
     * before the old ones are let go, so a relink of the same shaders never
     * frees what it is about to keep. */
    shaderc::retain_shader(&rvs);
    shaderc::retain_shader(&rfs);
    shaderc::release_shader(&p.rvs);
    shaderc::release_shader(&p.rfs);
    p.rvs = rvs;
    p.rfs = rfs;
    st.relinked[ctx][obj_index(program)] = false;
    drop_active_attribs(&mut st.active_attribs[ctx][obj_index(program)]);
    /* The attribute layout, decided here from the bindings (SHADERC_NOTES.md,
     * "Attribute registers decided at link"): a vertex shader whose compile
     * left its inputs to the link, or whose bindings alias, is compiled
     * again with it. */
    let vs_src = inputs.vs_src;
    let p = &mut c.objs().programs[obj_index(program)];
    let explicit = ExplicitAttribs::scan(vs_src);
    // SAFETY: a shader object's NUL-terminated copy of its source, or null.
    st.es300[ctx][obj_index(program)] =
        !crate::REPORT_ES2 && !vs_src.is_null() && is_glsl_es300(unsafe { util::cstr_bytes(vs_src) });
    /* a program that captures varyings keeps every vertex output in its
     * vertex shader (`shaderc::set_link_captures`), put back on every way
     * out of the link */
    struct Captures(bool);
    impl Drop for Captures {
        fn drop(&mut self) {
            shaderc::set_link_captures(self.0);
        }
    }
    let captures = Captures(shaderc::set_link_captures(!crate::REPORT_ES2 && inputs.tf.count > 0));
    let relinked = link_attrib_layout(ctx, program, p, vs_src, &explicit, log).and_then(|r| match r {
        None => link_vs_for_fs(p, vs_src, log).map(|()| None),
        some => Ok(some),
    });
    drop(captures);
    match relinked? {
        /* the vertex shader for the fragment shader (with a map, the
         * attribute relink's call carried the fragment shader already):
         * done above */
        None => {}
        Some(active) => {
            st.relinked[ctx][obj_index(program)] = true;
            if let Some(active) = active {
                keep_active_attribs(&mut st.active_attribs[ctx][obj_index(program)], active);
            }
        }
    }
    /* the two blocks, as large as the stages' layouts */
    let vdw = block_dwords(&p.rvs);
    let fdw = block_dwords(&p.rfs);
    // SAFETY: plain C heap allocations (at least one dword each, like the C);
    // the program owns them until free_uniforms. Zeroed f32s are 0.0.
    unsafe {
        p.vs_uniforms = util::calloc(vdw.max(1), 4) as *mut f32;
        /* + BLEND_CONSTS_DWORDS: a blend variant's block is the shader's
         * uniforms followed by glBlendColor, and the backend snapshots the
         * whole variant block out of this array (see GlProgram). */
        p.fs_uniforms = util::calloc(fdw + context::BLEND_CONSTS_DWORDS, 4) as *mut f32;
    }
    if p.vs_uniforms.is_null() || p.fs_uniforms.is_null() {
        p.free_uniforms();
        write_log(log, format_args!("link error: out of memory for the uniform blocks"));
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return Err(LinkFailure::Refused(-util::ENOMEM));
    }
    p.vs_uniform_cap = vdw as u16;
    p.fs_uniform_cap = fdw as u16;
    p.fs_uniform_alloc = (fdw + context::BLEND_CONSTS_DWORDS) as u16;

    if let Some(link) = shaderc::backend().and_then(|b| b.link) {
        let note = super::compile_note::start();
        let (rvs, rfs) = (&p.rvs, &mut p.rfs);
        // SAFETY: both stages are valid ShcShader copies; the log buffer is
        // INFO_LOG_SIZE bytes.
        let rc = super::draw::with_keep_room(|| link(rvs, rfs, log.as_mut_ptr() as *mut c_char, INFO_LOG_SIZE));
        note.done(super::compile_note::Kind::App, "glLinkProgram", shaderc::SHC_STAGE_FRAGMENT, rc);
        if rc != 0 {
            return Err(LinkFailure::of(rc));
        }
    }
    if build_locations(p, tab, log) != 0 {
        return Err(LinkFailure::Error);
    }
    if build_blocks(p, blocks, log) != 0 {
        return Err(LinkFailure::Error);
    }
    if build_attrib_indices(p, bind_longs(ctx, program), &explicit, log) != 0 {
        return Err(LinkFailure::Error);
    }
    /* the built table becomes the program's range of the context's pool */
    if !st.loc_commit(ctx, obj_index(program)) {
        write_log(
            &mut st.log[ctx][obj_index(program)],
            format_args!(
                "link error: this context's programs hold more than {} uniform locations between them",
                LOC_POOL
            ),
        );
        /* a limit of this library, not of the program (GL's per-program
         * limits were checked above) */
        return Err(LinkFailure::Refused(-util::ENOSPC));
    }
    p.linked = true;
    Ok(())
}

/// Destroy a program object: its GPU state, location table and blocks.
unsafe fn destroy_program(c: &mut GlContext, program: GLuint) {
    draw::release_program(c, program);
    #[cfg(not(feature = "report-es2"))]
    super::program_binary::forget(c.group, program);
    // SAFETY: single-threaded by contract; the callers hold no other reference to STATE.
    let st = STATE.get();
    st.loc_release(c.group as usize, obj_index(program));
    st.blocks[c.group as usize][obj_index(program)].count = 0;
    st.delete_pending[c.group as usize][obj_index(program)] = false;
    st.validated[c.group as usize][obj_index(program)] = false;
    st.relinked[c.group as usize][obj_index(program)] = false;
    st.es300[c.group as usize][obj_index(program)] = false;
    drop_active_attribs(&mut st.active_attribs[c.group as usize][obj_index(program)]);
    drop_bind_longs(&mut st.bind_longs[c.group as usize][obj_index(program)]);
    super::tf::program_reset(c.group, program);
    let (vs, fs) = (c.objs().programs[obj_index(program)].vs, c.objs().programs[obj_index(program)].fs);
    c.objs().programs[obj_index(program)].free_uniforms();
    shaderc::release_shader(&c.objs().programs[obj_index(program)].rvs);
    shaderc::release_shader(&c.objs().programs[obj_index(program)].rfs);
    // SAFETY: every field of GlProgram is valid when all-zero.
    core::ptr::write_bytes(&mut c.objs().programs[obj_index(program)] as *mut GlProgram, 0, 1);
    /* destroying a program detaches its shaders: one glDeleteShader flagged may go now */
    for s in [vs, fs] {
        if s != 0 {
            shader::release_if_orphaned(c, s);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn glUseProgram(program: GLuint) {
    gl_trace!(glUseProgram);
    const FUNC: &str = "glUseProgram";
    let Some(c) = context::current() else {
        return;
    };
    if program != 0 {
        let Some(linked) = c.program_ref(program).map(|p| p.linked) else {
            let e = not_a_program(c, program);
            c.set_error(e, FUNC);
            return;
        };
        if !linked {
            /* GL ES 3.0 2.12.3: no executable to install */
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
    }
    /* ES 3.0 2.11.7: no program change while transform feedback is active
     * and not paused */
    if super::tf::capturing(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let prev = c.cur_program;
    c.cur_program = program;
    // SAFETY: single-threaded by contract; taken once in this entry point.
    if prev != program && prev != 0 && STATE.get().delete_pending[c.group as usize][obj_index(prev)] {
        /* glDeleteProgram flagged it while it was current */
        destroy_program(c, prev);
    }
}

/// `strtoul(s, NULL, 10)` on a string that starts with a digit: saturates at
/// the C `unsigned long` of the target.
fn parse_ulong(s: &[u8]) -> c_ulong {
    let mut v: c_ulong = 0;
    for &b in s.iter().take_while(|b| b.is_ascii_digit()) {
        v = v.saturating_mul(10).saturating_add((b - b'0') as c_ulong);
    }
    v
}

/// A trailing `[k]` array subscript: the name before it and k.
fn split_subscript(name: &[u8]) -> Option<(&[u8], c_ulong)> {
    let body = name.strip_suffix(b"]")?;
    let lb = body.iter().rposition(|&b| b == b'[')?;
    let digits = &body[lb + 1..];
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((&body[..lb], parse_ulong(digits)))
}

/// Look `name` up in the location table: the location index and the array
/// element it addresses (GL ES 3.0 2.12.6: every active array element has a
/// location). `None`: not an active uniform.
fn find_location(p: &GlProgram, locs: &[ProgLocation], name: &[u8]) -> Option<(usize, u32)> {
    /* the same uniform under either stage's struct instance name counts as a
     * match (see `uniform_name_eq`) */
    let exact = |n: &[u8]| locs.iter().position(|l| uniform_name_eq(location_name(p, l), n));
    if let Some(i) = exact(name) {
        return Some((i, 0));
    }
    /* a trailing "[k]": element k of an array (of a plain array, or of the
     * inner array of a flattened struct member) */
    let (base, sub) = match split_subscript(name) {
        Some((b, k)) if !b.is_empty() => (b, Some(k)),
        _ => (name, None),
    };
    let (i, mut elem) = match sub.and_then(|_| exact(base)) {
        Some(i) => (i, 0 as c_ulong),
        None => find_struct_member(p, locs, base)?,
    };
    let u = location_ref(p, &locs[i]);
    let array_len = (u.array_len as c_ulong).max(1);
    if let Some(k) = sub {
        /* "[0]" names the array itself (and, as before, any uniform) */
        let limit = if locs[i].flattened { (u.inner as c_ulong).max(1) } else { array_len };
        if k != 0 && k >= limit {
            return None;
        }
        elem += k;
    }
    if elem >= array_len {
        return None;
    }
    Some((i, elem as u32))
}

/// "A.B[k].C": element k of an array-of-structs member the offline table
/// flattened per member (its name is "A.B[0].C", `inner` elements per k).
fn find_struct_member(p: &GlProgram, locs: &[ProgLocation], name: &[u8]) -> Option<(usize, c_ulong)> {
    let head = name.iter().position(|&b| b == b'[')?;
    let after = &name[head + 1..];
    if !after.first().is_some_and(|b| b.is_ascii_digit()) {
        return None;
    }
    let k = parse_ulong(after);
    let rb = after.iter().position(|&b| b == b']')?;
    if after.get(rb + 1) != Some(&b'.') {
        return None;
    }
    let tail = &after[rb + 1..];
    /* the row's name: `name` with its first index rewritten to "[0]" */
    let is_key = |n: &[u8]| {
        n.len() == head + 3 + tail.len()
            && n[..head] == name[..head]
            && &n[head..head + 3] == b"[0]"
            && &n[head + 3..] == tail
    };

    let i = locs.iter().position(|l| is_key(location_name(p, l)))?;
    let u = location_ref(p, &locs[i]);
    /* checked: a saturated k must not wrap to a valid element */
    let elem = k.checked_mul((u.inner as c_ulong).max(1))?;
    Some((i, elem))
}

#[no_mangle]
pub unsafe extern "C" fn glGetUniformLocation(program: GLuint, name: *const GLchar) -> GLint {
    gl_trace!(glGetUniformLocation);
    const FUNC: &str = "glGetUniformLocation";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return -1;
    };
    let Some(p) = program_or_error(c, program, FUNC) else {
        return -1;
    };
    if !p.linked {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return -1;
    }
    if name.is_null() {
        return -1;
    }

    let p = &c.objs_ref().programs[obj_index(program)];
    // SAFETY: single-threaded by contract; taken once in this entry point.
    let tab = STATE.get().locs(c.group as usize, obj_index(program));
    // SAFETY: name is a NUL-terminated string (GL contract).
    let name = util::cstr_bytes(name);
    /* "If name starts with the reserved prefix "gl_", a value of -1 is
     * returned" (ES 3.0 section 2.12.6): the online compiler's
     * gl_DepthRange rows are the GL core's to fill, not the application's. */
    if name.starts_with(b"gl_") {
        return -1;
    }
    match find_location(p, tab, name) {
        /* the element rides in the bits above the 16-bit index */
        Some((i, elem)) => i as GLint | (elem << LOC_ELEM_SHIFT) as GLint,
        None => {
            log_missing_uniform(p, tab, program, name);
            -1 /* not an active uniform: no error (GL) */
        }
    }
}

/// Bring-up: a name the program does not have. An application that asks for
/// a uniform under a name the offline table does not carry leaves that
/// uniform at zero, which is invisible until the shader misbehaves. An array
/// element past what the shader declares (Qt asks for every light of its
/// fixed-size array) is ordinary, so those are skipped.
fn log_missing_uniform(p: &GlProgram, locs: &[ProgLocation], program: GLuint, name: &[u8]) {
    // SAFETY: single-threaded by contract; taken once here.
    let st = unsafe { STATE.get() };

    if !st.miss_log_started {
        st.miss_log_started = true;
        st.miss_log_left = MISS_LOG_BUDGET;
    }
    if st.miss_log_left == 0 {
        return;
    }
    let idx = (b'1'..=b'7').any(|d| name.windows(3).any(|w| w == [b'[', d, b']']));

    if idx || locs.iter().any(|l| uniform_name_eq(location_name(p, l), name)) {
        return;
    }
    st.miss_log_left -= 1;
    glog!("yakogl: program {} has no uniform '{}'", program, Bytes(name));
}

/// Lines `log_missing_uniform` prints per run.
const MISS_LOG_BUDGET: u32 = 200;

/* ---- uniform types and setters --------------------------------------------- */

/// The scalar kind of a uniform type.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Base {
    Float,
    Int,
    Uint,
    Bool,
    Sampler,
}

/// What one element of a uniform holds: `comps` values of `base`, laid out
/// as a `mat` x `mat` matrix when `mat` is not 0.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Class {
    base: Base,
    comps: u8,
    mat: u8,
}

/// The class of a GL uniform type; `None` for a type no setter can load
/// (the reflection only carries the ES types below).
fn uniform_class(t: u16) -> Option<Class> {
    let k = |base, comps, mat| Some(Class { base, comps, mat });
    match t as u32 {
        GL_FLOAT => k(Base::Float, 1, 0),
        GL_FLOAT_VEC2 => k(Base::Float, 2, 0),
        GL_FLOAT_VEC3 => k(Base::Float, 3, 0),
        GL_FLOAT_VEC4 => k(Base::Float, 4, 0),
        GL_FLOAT_MAT2 => k(Base::Float, 4, 2),
        GL_FLOAT_MAT3 => k(Base::Float, 9, 3),
        GL_FLOAT_MAT4 => k(Base::Float, 16, 4),
        /* ES 3.0's non-square matrices: matCxR is C columns of R rows, and
         * `comps` is their product (the row count is comps / mat) */
        GL_FLOAT_MAT2x3 => k(Base::Float, 6, 2),
        GL_FLOAT_MAT3x2 => k(Base::Float, 6, 3),
        GL_FLOAT_MAT2x4 => k(Base::Float, 8, 2),
        GL_FLOAT_MAT4x2 => k(Base::Float, 8, 4),
        GL_FLOAT_MAT3x4 => k(Base::Float, 12, 3),
        GL_FLOAT_MAT4x3 => k(Base::Float, 12, 4),
        GL_INT => k(Base::Int, 1, 0),
        GL_INT_VEC2 => k(Base::Int, 2, 0),
        GL_INT_VEC3 => k(Base::Int, 3, 0),
        GL_INT_VEC4 => k(Base::Int, 4, 0),
        GL_UNSIGNED_INT => k(Base::Uint, 1, 0),
        GL_UNSIGNED_INT_VEC2 => k(Base::Uint, 2, 0),
        GL_UNSIGNED_INT_VEC3 => k(Base::Uint, 3, 0),
        GL_UNSIGNED_INT_VEC4 => k(Base::Uint, 4, 0),
        GL_BOOL => k(Base::Bool, 1, 0),
        GL_BOOL_VEC2 => k(Base::Bool, 2, 0),
        GL_BOOL_VEC3 => k(Base::Bool, 3, 0),
        GL_BOOL_VEC4 => k(Base::Bool, 4, 0),
        /* every ES 3.0 sampler is set with glUniform1i */
        GL_SAMPLER_2D
        | GL_SAMPLER_CUBE
        | GL_SAMPLER_3D
        | GL_SAMPLER_2D_SHADOW
        | GL_SAMPLER_2D_ARRAY
        | GL_SAMPLER_2D_ARRAY_SHADOW
        | GL_SAMPLER_CUBE_SHADOW
        | GL_INT_SAMPLER_2D
        | GL_INT_SAMPLER_3D
        | GL_INT_SAMPLER_CUBE
        | GL_INT_SAMPLER_2D_ARRAY
        | GL_UNSIGNED_INT_SAMPLER_2D
        | GL_UNSIGNED_INT_SAMPLER_3D
        | GL_UNSIGNED_INT_SAMPLER_CUBE
        | GL_UNSIGNED_INT_SAMPLER_2D_ARRAY => k(Base::Sampler, 1, 0),
        _ => None,
    }
}

/// The command family of a glUniform* call.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Setter {
    /// glUniform{n}f[v]
    Float(u8),
    /// glUniform{n}i[v]
    Int(u8),
    /// glUniform{n}ui[v]
    Uint(u8),
    /// glUniformMatrix{cols}fv, or ES 3.0's glUniformMatrix{cols}x{rows}fv.
    Mat { cols: u8, rows: u8 },
}

/// Whether a setter may load a uniform of class `k` (GL ES 3.0 2.12.6: the
/// size must match; bools take any scalar kind; samplers only glUniform1i[v]).
///
/// Known, deliberate deviation, one way round: the UNSIGNED setter loads an
/// int uniform. Qt's RHI chooses the setter from the SPIR-V type (uint) even
/// when the GLSL ES 1.00 text declares the uniform int (Qt Quick 3D's light
/// counts); the bit patterns are the same. A GLSL ES 3.00 program (`es300`)
/// gets 2.12.6 to the letter instead: only uint, uvecN and bool take the
/// unsigned setter (dEQP-GLES3 negative_api.shader.uniformui[v]_incompatible_type).
/// The signed setter on a uint
/// uniform is what 2.12.6 says, GL_INVALID_OPERATION (dEQP-GLES3
/// negative_api.shader.uniformi[v]_incompatible_type); it was accepted too
/// until 2026-09-24.
fn setter_accepts(s: Setter, k: Class, es300: bool) -> bool {
    match s {
        Setter::Float(n) => k.mat == 0 && k.comps == n && matches!(k.base, Base::Float | Base::Bool),
        Setter::Int(n) => {
            (k.comps == n && matches!(k.base, Base::Int | Base::Bool)) || (n == 1 && k.base == Base::Sampler)
        }
        Setter::Uint(n) => {
            k.comps == n && (matches!(k.base, Base::Uint | Base::Bool) || (!es300 && k.base == Base::Int))
        }
        /* matCxR is C columns of R rows; `comps` is their product */
        Setter::Mat { cols, rows } => k.base == Base::Float && k.mat == cols && k.comps == cols * rows,
    }
}

/// A resolved uniform location: the location's offsets (moved to the
/// addressed array element) plus what the setters and getters need of the
/// reflection entry.
struct UniformEntry {
    class: Class,
    binding: u8,
    /// The array element the location addresses.
    elem: u32,
    /// Whether the uniform is an array (count > 1 is allowed).
    is_array: bool,
    /// Elements from `elem` to the end of the array (at least 1).
    elems: u32,
    /// Dwords per element in the block.
    stride: u32,
    vs_off: i32,
    fs_off: i32,
    fs_sampler: bool,
    /// A vertex-stage sampler: its binding plus one (0: none).
    vs_binding1: u8,
}

/// Resolve `location` on the linked program `program`. Returns the entry, or
/// `None` with GL_INVALID_OPERATION recorded (a location that is not one of
/// the program's, including -1: the setters skip -1 before calling this).
fn uniform_entry(c: &mut GlContext, st: &ProgState, program: GLuint, location: GLint) -> Option<UniformEntry> {
    const FUNC: &str = "uniform_entry";
    if !c.program_ref(program).is_some_and(|p| p.linked) || location < 0 {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    }

    let tab = st.locs(c.group as usize, obj_index(program));
    let index = (location as u32 & LOC_INDEX_MASK) as usize;
    let elem = location as u32 >> LOC_ELEM_SHIFT; /* the array element (glGetUniformLocation) */

    let Some(l) = tab.get(index) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    };
    let prog = &c.objs_ref().programs[obj_index(program)];
    let r = location_ref(prog, l);
    let declared = declared_array(prog, l);
    let array_len = (r.array_len as u32).max(1);
    let Some(class) = uniform_class(r.gl_type) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    };
    if elem >= array_len {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* a location past the array */
        return None;
    }
    let (is_array, elems) = if l.flattened {
        /* the array a flattened member's location addresses is the member's
         * own (inner) array, not the struct array around it */
        let inner = (r.inner as u32).max(1);
        (inner > 1, (inner - elem % inner).min(array_len - elem))
    } else {
        /* an array of one element is still an array: `is_array` is what
         * lets a count past one through, the elements beyond the array
         * ignored (the count check where the entry is used) */
        (declared, array_len - elem)
    };
    let stride = r.dwords as u32 / array_len;
    /* the element is inside the row, whose dwords are a u16: no overflow */
    let base = (elem * stride) as i32;
    Some(UniformEntry {
        class,
        binding: r.binding,
        elem,
        is_array,
        elems,
        stride,
        vs_off: element_off(l.vs_off, base),
        fs_off: element_off(l.fs_off, base),
        fs_sampler: l.fs_sampler,
        vs_binding1: l.vs_binding1,
    })
}

/// Copy `src` bit for bit into a stage's block at dword `off`, unless the
/// uniform is not in that stage (`off` < 0) or `bound` dwords from `off`
/// would not fit the block.
fn store_dwords(block: &mut [f32], off: i32, bound: u32, src: &[u32]) {
    if off >= 0 && (off as u64) + (bound as u64) <= block.len() as u64 && src.len() <= bound as usize {
        for (d, s) in block[off as usize..][..src.len()].iter_mut().zip(src) {
            *d = f32::from_bits(*s);
        }
    }
}

/// The word a true `bool` uniform is stored as in a stage's block: the word
/// the GPU's shader code reads as true. Mesa stores
/// `ctx->Const.UniformBooleanTrue`, all ones on a driver with native
/// integers (st_extensions.c:1356, uniform_query.cpp:1417, :1441). The
/// Mali-G610's code is Mesa's, and it reads the word as a mask:
/// `nir_lower_io` loads a bool uniform as 32 bits under a `b2b1`, which
/// `pan_nir_lower_bool_to_bitsize` makes a move (the compares take the word
/// or its low half as it is: deqp_audit_v1_swz_mediump_bvec2_grg_vs's
/// `ICMP_OR.v2u16.eq.m1 r1, r1^.h00, u3.w0.h00`). So a stored 1 is false
/// there. The other GPUs' compilers read the word 1.
pub(crate) const UNIFORM_TRUE: u32 = if cfg!(feature = "gpu-mali") { u32::MAX } else { 1 };

/// Offset of an array element `base` dwords into the uniform; a stage the
/// uniform is not in keeps its negative offset.
fn element_off(off: i32, base: i32) -> i32 {
    if off >= 0 {
        off.saturating_add(base)
    } else {
        off
    }
}

/// The application's values of a glUniform*v call (any alignment).
#[derive(Clone, Copy)]
enum Values {
    Floats(*const GLfloat),
    Ints(*const GLint),
}

impl Values {
    fn is_null(self) -> bool {
        match self {
            Values::Floats(p) => p.is_null(),
            Values::Ints(p) => p.is_null(),
        }
    }

    /// Value `i` bit for bit.
    ///
    /// # Safety
    /// The pointer must hold more than `i` values.
    unsafe fn bits(self, i: usize) -> u32 {
        match self {
            Values::Floats(p) => util::app_get(p, i).to_bits(),
            Values::Ints(p) => util::app_get(p, i) as u32,
        }
    }

    /// Value `i` as a GLSL bool (GL: 0 / 0.0 is false, anything else true).
    ///
    /// # Safety
    /// As [`Values::bits`].
    unsafe fn truth(self, i: usize) -> bool {
        match self {
            Values::Floats(p) => util::app_get(p, i) != 0.0,
            Values::Ints(p) => util::app_get(p, i) != 0,
        }
    }
}

/// The glUniform* body: `count` elements of `values` into the uniform at
/// `location` of the current program, with GL ES 3.0 2.12.6's checks.
///
/// # Safety
/// `values` must be null or hold `count` elements of the setter's size.
unsafe fn set_uniform(location: GLint, count: GLsizei, setter: Setter, values: Values, transpose: bool) {
    const FUNC: &str = "store_uniform";
    let Some(c) = context::current() else {
        return;
    };
    if count < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* ES 2.0 has no transposing upload at all: glUniformMatrix*fv takes
     * GL_FALSE and nothing else (2.10). ES 3.0 added it, so this follows the
     * version reported -- and it is an argument error, so it comes before
     * the program and location rules. */
    if crate::REPORT_ES2 && transpose {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* GL ES 2.0 2.10: with no current linked program the call is
     * GL_INVALID_OPERATION, and that outranks location -1 -- which is only
     * silently ignored *while a linked program is in use*. */
    if !c.program_ref(c.cur_program).is_some_and(|p| p.linked) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if location == -1 {
        return; /* GL: -1 is silently ignored */
    }
    // SAFETY: single-threaded by contract; taken once per entry point.
    let st = STATE.get();
    let cur = c.cur_program;
    let Some(e) = uniform_entry(c, st, cur, location) else {
        return;
    };
    if !setter_accepts(setter, e.class, st.es300[c.group as usize][obj_index(cur)]) {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* type or size mismatch */
        return;
    }
    if count > 1 && !e.is_array {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* elements beyond the array are ignored (GL) */
    let n = (count as u32).min(e.elems) as usize;
    if n == 0 || values.is_null() {
        return; /* a null array has no defined meaning: nothing is read */
    }
    let p = &mut c.objs().programs[obj_index(cur)];
    if e.fs_sampler || e.vs_binding1 != 0 {
        /* a sampler holds the texture unit it reads, not a block value; the
         * whole command fails if one unit is out of range */
        for i in 0..n {
            let unit = values.bits(i) as GLint;
            if unit < 0 || unit >= CAP_COMBINED_TEXTURE_UNITS as GLint {
                c.set_error(GL_INVALID_VALUE, FUNC);
                return;
            }
        }
        for i in 0..n {
            if e.fs_sampler {
                let b = e.binding as usize + e.elem as usize + i;
                if b < CAP_SAMPLERS {
                    p.fs_sampler_unit[b] = values.bits(i) as u8;
                }
            }
            if e.vs_binding1 != 0 {
                let b = e.vs_binding1 as usize - 1 + e.elem as usize + i;
                if b < CAP_SAMPLERS {
                    p.vs_sampler_unit[b] = values.bits(i) as u8;
                }
            }
        }
        return;
    }

    let k = e.class;
    let per = k.comps as usize;
    for i in 0..n {
        let mut tmp = [0u32; 16];
        let first = i * per;
        let len = if k.mat != 0 {
            /* column-major in the block (std430), columns strided (a mat3
             * column takes a vec4's 4 dwords); padding is written as 0.
             * matCxR is `mat` columns of `comps / mat` rows, so the square
             * forms are the case where the two are equal. */
            let cols = k.mat as usize;
            let rows = per / cols;
            let col_stride = e.stride as usize / cols;
            if col_stride < rows || cols * col_stride > tmp.len() {
                return; /* a layout this cannot be: store nothing */
            }
            for col in 0..cols {
                for r in 0..rows {
                    let src = if transpose { first + r * cols + col } else { first + col * rows + r };
                    tmp[col * col_stride + r] = values.bits(src);
                }
            }
            cols * col_stride
        } else {
            for (j, d) in tmp[..per].iter_mut().enumerate() {
                /* a bool holds 0 or [`UNIFORM_TRUE`] whatever setter loaded it */
                *d = if k.base != Base::Bool {
                    values.bits(first + j)
                } else if values.truth(first + j) {
                    UNIFORM_TRUE
                } else {
                    0
                };
            }
            per
        };
        let base = (i as u32 * e.stride) as i32;
        let (vb, fb) = p.blocks_mut();
        store_dwords(vb, element_off(e.vs_off, base), len as u32, &tmp[..len]);
        store_dwords(fb, element_off(e.fs_off, base), len as u32, &tmp[..len]);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glUniform1f(l: GLint, v0: GLfloat) {
    let v = [v0];
    set_uniform(l, 1, Setter::Float(1), Values::Floats(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2f(l: GLint, v0: GLfloat, v1: GLfloat) {
    let v = [v0, v1];
    set_uniform(l, 1, Setter::Float(2), Values::Floats(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3f(l: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat) {
    let v = [v0, v1, v2];
    set_uniform(l, 1, Setter::Float(3), Values::Floats(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4f(l: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat, v3: GLfloat) {
    let v = [v0, v1, v2, v3];
    set_uniform(l, 1, Setter::Float(4), Values::Floats(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform1fv(l: GLint, count: GLsizei, value: *const GLfloat) {
    set_uniform(l, count, Setter::Float(1), Values::Floats(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2fv(l: GLint, count: GLsizei, value: *const GLfloat) {
    set_uniform(l, count, Setter::Float(2), Values::Floats(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3fv(l: GLint, count: GLsizei, value: *const GLfloat) {
    set_uniform(l, count, Setter::Float(3), Values::Floats(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4fv(l: GLint, count: GLsizei, value: *const GLfloat) {
    set_uniform(l, count, Setter::Float(4), Values::Floats(value), false);
}

/* Integer uniforms (ints/bools/samplers) are stored bit-for-bit. For a sampler
 * the value is the texture unit the app binds its texture to. */
#[no_mangle]
pub unsafe extern "C" fn glUniform1i(location: GLint, v0: GLint) {
    let v = [v0];
    set_uniform(location, 1, Setter::Int(1), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2i(l: GLint, v0: GLint, v1: GLint) {
    let v = [v0, v1];
    set_uniform(l, 1, Setter::Int(2), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3i(l: GLint, v0: GLint, v1: GLint, v2: GLint) {
    let v = [v0, v1, v2];
    set_uniform(l, 1, Setter::Int(3), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4i(l: GLint, v0: GLint, v1: GLint, v2: GLint, v3: GLint) {
    let v = [v0, v1, v2, v3];
    set_uniform(l, 1, Setter::Int(4), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform1iv(location: GLint, count: GLsizei, value: *const GLint) {
    set_uniform(location, count, Setter::Int(1), Values::Ints(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2iv(l: GLint, count: GLsizei, value: *const GLint) {
    set_uniform(l, count, Setter::Int(2), Values::Ints(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3iv(l: GLint, count: GLsizei, value: *const GLint) {
    set_uniform(l, count, Setter::Int(3), Values::Ints(value), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4iv(l: GLint, count: GLsizei, value: *const GLint) {
    set_uniform(l, count, Setter::Int(4), Values::Ints(value), false);
}

/* Matrices are column-major in the block (std430), i.e. GL's natural order. */
#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix2fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 2, rows: 2 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix3fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 3, rows: 3 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix4fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 4, rows: 4 }, Values::Floats(value), transpose != 0);
}

/* OpenGL ES 3.0 matCxR: C columns of R rows. The column stride is the column
 * vector's own std430 alignment -- 2 dwords for a vec2 column, 4 for vec3 and
 * vec4 -- which is the rule the square forms above follow too, and which the
 * reflection's `stride` already carries. */
#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix2x3fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 2, rows: 3 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix3x2fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 3, rows: 2 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix2x4fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 2, rows: 4 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix4x2fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 4, rows: 2 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix3x4fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 3, rows: 4 }, Values::Floats(value), transpose != 0);
}

#[no_mangle]
pub unsafe extern "C" fn glUniformMatrix4x3fv(l: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat) {
    set_uniform(l, count, Setter::Mat { cols: 4, rows: 3 }, Values::Floats(value), transpose != 0);
}

/* OpenGL ES 3.0's unsigned setters (see setter_accepts for the int/uint
 * interchangeability). */
#[no_mangle]
pub unsafe extern "C" fn glUniform1ui(location: GLint, v0: GLuint) {
    let v = [v0 as GLint];
    set_uniform(location, 1, Setter::Uint(1), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2ui(location: GLint, v0: GLuint, v1: GLuint) {
    let v = [v0 as GLint, v1 as GLint];
    set_uniform(location, 1, Setter::Uint(2), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3ui(location: GLint, v0: GLuint, v1: GLuint, v2: GLuint) {
    let v = [v0 as GLint, v1 as GLint, v2 as GLint];
    set_uniform(location, 1, Setter::Uint(3), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4ui(location: GLint, v0: GLuint, v1: GLuint, v2: GLuint, v3: GLuint) {
    let v = [v0 as GLint, v1 as GLint, v2 as GLint, v3 as GLint];
    set_uniform(location, 1, Setter::Uint(4), Values::Ints(v.as_ptr()), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform1uiv(location: GLint, count: GLsizei, value: *const GLuint) {
    set_uniform(location, count, Setter::Uint(1), Values::Ints(value as *const GLint), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform2uiv(location: GLint, count: GLsizei, value: *const GLuint) {
    set_uniform(location, count, Setter::Uint(2), Values::Ints(value as *const GLint), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform3uiv(location: GLint, count: GLsizei, value: *const GLuint) {
    set_uniform(location, count, Setter::Uint(3), Values::Ints(value as *const GLint), false);
}

#[no_mangle]
pub unsafe extern "C" fn glUniform4uiv(location: GLint, count: GLsizei, value: *const GLuint) {
    set_uniform(location, count, Setter::Uint(4), Values::Ints(value as *const GLint), false);
}

#[no_mangle]
pub unsafe extern "C" fn glGetActiveUniform(
    program: GLuint,
    index: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    size: *mut GLint,
    type_: *mut GLenum,
    name: *mut GLchar,
) {
    gl_trace!(glGetActiveUniform);
    const FUNC: &str = "glGetActiveUniform";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if bufSize < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }

    let (tab, bl) = prog_tables(c, program);
    let p = &c.objs_ref().programs[obj_index(program)];
    let Some(a) = active_nth(p, tab, bl, index) else {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    };
    let (gl_name, gl_size, gl_type) = active_describe(p, &a);

    // SAFETY: size/type point at one value each, name at bufSize bytes, length
    // at one GLsizei, or they are null (GL contract); any alignment.
    util::app_put(size, gl_size);
    util::app_put(type_, gl_type);
    gl_name.copy_out(bufSize, length, name);
}

/// The application's output array of a glGetUniform*v call (any alignment).
#[derive(Clone, Copy)]
enum Out {
    Floats(*mut GLfloat),
    Ints(*mut GLint),
}

/// A uniform value of `base` (bit pattern `bits`) as the getter's type, with
/// GL ES 3.0 6.1.2's conversions: a float read as int is rounded to the
/// nearest integer, an unsigned value beyond INT_MAX clamps, a bool is 0 / 1.
///
/// # Safety
/// `out` must hold more than `i` values.
unsafe fn put_value(out: Out, i: usize, base: Base, bits: u32) {
    match out {
        Out::Floats(p) => {
            let f = match base {
                Base::Float => f32::from_bits(bits),
                Base::Int | Base::Sampler => bits as i32 as f32,
                Base::Uint => bits as f32,
                Base::Bool => (bits != 0) as u32 as f32,
            };
            util::app_set(p, i, f);
        }
        Out::Ints(p) => {
            let v = match base {
                /* rounded half away from zero, as the C did (no libm in
                 * no_std); `as` saturates and maps NaN to 0 */
                Base::Float => {
                    let f = f32::from_bits(bits);
                    (if f >= 0.0 { f + 0.5 } else { f - 0.5 }) as i32
                }
                Base::Int | Base::Sampler => bits as i32,
                Base::Uint => bits.min(i32::MAX as u32) as i32,
                Base::Bool => (bits != 0) as i32,
            };
            util::app_set(p, i, v);
        }
    }
}

/// glGetUniform*v: the value of the uniform element `location` addresses
/// (one element: `comps` values, a matrix column-major without the block's
/// column padding), converted to the getter's type.
unsafe fn get_uniform(program: GLuint, location: GLint, out: Out) {
    const FUNC: &str = "uniform_read_ptr";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };
    if !p.linked {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    // SAFETY: single-threaded by contract; taken once per entry point.
    let Some(e) = uniform_entry(c, STATE.get(), program, location) else {
        return;
    };
    let null = match out {
        Out::Floats(p) => p.is_null(),
        Out::Ints(p) => p.is_null(),
    };
    let p = &c.objs_ref().programs[obj_index(program)];
    let (block, off) = if e.fs_sampler || e.vs_binding1 != 0 {
        if !null {
            /* samplers read back their texture unit */
            let (units, b) = if e.fs_sampler {
                (&p.fs_sampler_unit, e.binding as usize + e.elem as usize)
            } else {
                (&p.vs_sampler_unit, e.vs_binding1 as usize - 1 + e.elem as usize)
            };
            let unit = units.get(b).copied().unwrap_or(0);
            put_value(out, 0, Base::Sampler, unit as u32);
        }
        return;
    } else if e.vs_off >= 0 {
        (p.vs_block(), e.vs_off as usize)
    } else if e.fs_off >= 0 {
        (p.fs_block(), e.fs_off as usize)
    } else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if null {
        return;
    }
    let k = e.class;
    /* matCxR is `mat` columns of `comps / mat` rows, each column strided as
     * `set_uniform` writes it (a column of 3 rows takes 4 dwords): a
     * non-square matrix's rows are not its columns (dEQP-GLES3
     * uniform_api.value.*.get_uniform.basic.mat2x3, mat2x4, mat3x4, mat4x3
     * read the wrong dwords until 2026-10-09) */
    let (rows, col_stride) = if k.mat != 0 {
        let rows = k.comps as usize / k.mat as usize;
        (rows, (e.stride as usize / k.mat as usize).max(rows))
    } else {
        (1, 1)
    };
    for i in 0..k.comps as usize {
        /* value i of a matrix is column i / rows, row i % rows */
        let dw = if k.mat != 0 { (i / rows) * col_stride + i % rows } else { i };
        /* the block covers the layout; a dword outside it reads as 0 */
        let bits = block.get(off + dw).map_or(0, |f| f.to_bits());
        put_value(out, i, k.base, bits);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetUniformfv(program: GLuint, location: GLint, params: *mut GLfloat) {
    gl_trace!(glGetUniformfv);
    get_uniform(program, location, Out::Floats(params));
}

#[no_mangle]
pub unsafe extern "C" fn glGetUniformiv(program: GLuint, location: GLint, params: *mut GLint) {
    gl_trace!(glGetUniformiv);
    get_uniform(program, location, Out::Ints(params));
}

#[no_mangle]
pub unsafe extern "C" fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetProgramiv);
    const FUNC: &str = "glGetProgramiv";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let (ctx, h) = (c.group as usize, obj_index(program));
    #[cfg(not(feature = "report-es2"))]
    let binary_length = super::program_binary::length(c, program);
    #[cfg(feature = "report-es2")]
    let binary_length = 0;
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };
    let p = &*p;
    /* a relinked program's own active attributes, read before STATE is taken */
    let rel = relinked_attribs(ctx, program);
    // SAFETY: single-threaded by contract; taken once in this entry point.
    let st = STATE.get();

    let v = match pname {
        GL_LINK_STATUS => (if p.linked { GL_TRUE } else { GL_FALSE }) as GLint,
        GL_DELETE_STATUS => st.delete_pending[ctx][h] as GLint,
        GL_VALIDATE_STATUS => (if st.validated[ctx][h] { GL_TRUE } else { GL_FALSE }) as GLint,
        /* no program binary format exists (GL_NUM_PROGRAM_BINARY_FORMATS 0),
         * so a binary has no length; dEQP's program_binary TCU_CHECKs the
         * query answered */
        GL_PROGRAM_BINARY_LENGTH
        | GL_PROGRAM_BINARY_RETRIEVABLE_HINT
        | GL_ACTIVE_UNIFORM_BLOCKS
        | GL_ACTIVE_UNIFORM_BLOCK_MAX_NAME_LENGTH
            if crate::REPORT_ES2 =>
        {
            /* ES 2.0 6.1.8 has the nine other pnames only */
            c.set_error(GL_INVALID_ENUM, FUNC);
            return;
        }
        GL_PROGRAM_BINARY_LENGTH => binary_length,
        GL_PROGRAM_BINARY_RETRIEVABLE_HINT => st.binary_retrievable[ctx][h] as GLint,
        GL_ATTACHED_SHADERS => (p.vs != 0) as GLint + (p.fs != 0) as GLint,
        GL_ACTIVE_UNIFORMS => active_total(p, st.locs(ctx, h), &st.blocks[ctx][h]) as GLint,
        GL_ACTIVE_UNIFORM_BLOCKS => GLint::from(st.blocks[ctx][h].count),
        GL_ACTIVE_UNIFORM_BLOCK_MAX_NAME_LENGTH => {
            let bl = &st.blocks[ctx][h];
            let longest = bl.b[..usize::from(bl.count)]
                .iter()
                .filter_map(|b| prog_block_desc(p, b))
                .map(|(_, d)| d.name.len())
                .max();
            longest.map_or(0, |n| n as GLint + 1)
        }
        GL_ACTIVE_ATTRIBUTES => {
            /* The columns of a matrix attribute are one attribute. */
            if let (true, Some(m)) = (p.linked, rel) {
                m.len() as GLint
            } else if p.linked {
                (0..(p.rvs.num_attribs as usize).min(p.rvs.attribs.len())).filter(|&i| attrib_is_whole(p, i)).count()
                    as GLint
            } else {
                0
            }
        }
        GL_INFO_LOG_LENGTH => {
            let n = log_text(&st.log[ctx][h]).len();
            if n != 0 {
                (n + 1) as GLint
            } else {
                0
            }
        }
        /* GL: the length of the LONGEST active name, including its NUL -- not
         * the size of the buffer this implementation keeps names in, which is
         * what both of these used to answer. A program with no active
         * uniforms or attributes (one that has not linked) reports 0. The
         * names are taken through the same path glGetActiveUniform and
         * glGetActiveAttrib hand out, so the answer cannot drift from them. */
        GL_ACTIVE_UNIFORM_MAX_LENGTH => {
            /* the names glGetActiveUniform HANDS OUT, which are not the
             * reflection's: an array's carries "[0]" and a struct array's
             * carries its element index, and both are longer */
            let (tab, bl) = (st.locs(ctx, h), &st.blocks[ctx][h]);
            let longest = (0..active_total(p, tab, bl))
                .filter_map(|i| active_nth(p, tab, bl, i))
                .map(|a| active_describe(p, &a).0.len())
                .max();
            longest.map_or(0, |n| n as GLint + 1)
        }
        GL_ACTIVE_ATTRIBUTE_MAX_LENGTH => {
            /* the whole names, as glGetActiveAttrib gives them */
            let longest = match (p.linked, rel) {
                (false, _) => None,
                (true, Some(m)) => (0..m.len()).map(|k| m.name(k).len()).max(),
                (true, None) => {
                    let n = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
                    (0..n).map(|i| shaderc::attrib_name(&p.rvs, i).len()).max()
                }
            };
            longest.map_or(0, |n| n as GLint + 1)
        }
        GL_TRANSFORM_FEEDBACK_BUFFER_MODE
        | GL_TRANSFORM_FEEDBACK_VARYINGS
        | GL_TRANSFORM_FEEDBACK_VARYING_MAX_LENGTH
            if !crate::REPORT_ES2 =>
        {
            super::tf::program_query(c.group, program, pname).unwrap_or(0)
        }
        _ => {
            c.set_error(GL_INVALID_ENUM, FUNC);
            return;
        }
    };
    // SAFETY: params is null or points at one GLint (GL contract), any alignment.
    util::app_put(params, v);
}

#[no_mangle]
pub unsafe extern "C" fn glGetProgramInfoLog(
    program: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    infoLog: *mut GLchar,
) {
    gl_trace!(glGetProgramInfoLog);
    const FUNC: &str = "glGetProgramInfoLog";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if bufSize < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    // SAFETY: single-threaded by contract; taken once in this entry point.
    let log = &STATE.get().log[c.group as usize][obj_index(program)];
    // SAFETY: infoLog holds bufSize bytes, length one GLsizei, or they are null.
    copy_out_text(log_text(log), bufSize, length, infoLog);
}

#[no_mangle]
pub unsafe extern "C" fn glGetAttribLocation(program: GLuint, name: *const GLchar) -> GLint {
    gl_trace!(glGetAttribLocation);
    const FUNC: &str = "glGetAttribLocation";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return -1;
    };
    let Some(p) = program_or_error(c, program, FUNC) else {
        return -1;
    };
    if !p.linked {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return -1;
    }
    if name.is_null() {
        return -1;
    }
    let p = &c.objs_ref().programs[obj_index(program)];
    // SAFETY: name is a NUL-terminated string (GL contract).
    let name = util::cstr_bytes(name);
    /* a relinked program: its active names at the locations the link
     * decided, whether or not the record kept a row for them */
    if let Some(m) = relinked_attribs(c.group as usize, program) {
        return (0..m.len()).find(|&k| m.name(k) == name).map_or(-1, |k| m.map.b[k].location as GLint);
    }
    for i in 0..(p.rvs.num_attribs as usize).min(p.rvs.attribs.len()) {
        if shaderc::attrib_name(&p.rvs, i) == name {
            /* A matrix attribute is several rows; GL says its location is the
             * first of them, and the application binds each column itself. */
            let base = attrib_base_location(p, i) as usize;
            if base < p.attrib_app_index.len() {
                return p.attrib_app_index[base] as GLint;
            }
        }
    }
    /* a relinked record has one row per active location: an aliased name
     * that shares its location's row is where it was bound */
    // SAFETY: single-threaded by contract; a plain read of the flag.
    if unsafe { STATE.get() }.relinked[c.group as usize][obj_index(program)] {
        if let Some(index) = bound_index(p, bind_longs(c.group as usize, program), name) {
            return index as GLint;
        }
    }
    -1
}

/// Takes effect at the next glLinkProgram (GL). The compiled location cannot
/// move, so the binding is a remap: `draw` sources the VS input from the
/// app's index.
#[no_mangle]
pub unsafe extern "C" fn glBindAttribLocation(program: GLuint, index: GLuint, name: *const GLchar) {
    gl_trace!(glBindAttribLocation);
    const FUNC: &str = "glBindAttribLocation";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if index >= MAX_VERTEX_ATTRIBS as GLuint || name.is_null() {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    // SAFETY: name is a NUL-terminated string (GL contract).
    let name = util::cstr_bytes(name);
    if name.starts_with(b"gl_") {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }

    let group = c.group as usize;
    let p = &mut c.objs().programs[obj_index(program)];
    let binds = (p.num_attrib_binds as usize).min(MAX_ATTRIB_BINDS);
    /* the whole name: a field holds 31 bytes, a longer name is kept on the
     * heap beside it (`set_bind_name`) */
    let longs = bind_longs(group, program);
    if let Some(i) = (0..binds).find(|&i| bind_name(&p.attrib_binds, longs, i) == name) {
        p.attrib_binds[i].index = index as u8;
        return;
    }
    /* a name beyond what can be kept: GL has no error for it, and none
     * can name an attribute a shader declares (SHC_MAX_DECLARED_ATTRIBS) */
    if binds >= MAX_ATTRIB_BINDS {
        return;
    }
    if set_bind_name(group, program, p, binds, name).is_err() {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let p = &mut c.objs().programs[obj_index(program)];
    p.attrib_binds[binds].index = index as u8;
    p.num_attrib_binds += 1;
}

#[no_mangle]
pub unsafe extern "C" fn glGetActiveAttrib(
    program: GLuint,
    index: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    size: *mut GLint,
    type_: *mut GLenum,
    name: *mut GLchar,
) {
    gl_trace!(glGetActiveAttrib);
    const FUNC: &str = "glGetActiveAttrib";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let group = c.group as usize;
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };
    let num_attribs = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
    if bufSize < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if let (true, Some(m)) = (p.linked, relinked_attribs(group, program)) {
        let k = index as usize;
        if k >= m.len() {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return;
        }
        // SAFETY: as below.
        util::app_put(size, 1);
        util::app_put(type_, m.map.b[k].gl_type as GLenum);
        util::copy_out_str(m.name(k), bufSize, length, name);
        return;
    }
    /* `index` counts attributes, and a matrix attribute is one of them
     * however many reflection rows its columns take. */
    let Some(row) = (0..num_attribs).filter(|&i| attrib_is_whole(p, i)).nth(index as usize) else {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    };

    let rvs = &c.objs_ref().programs[obj_index(program)].rvs;

    // SAFETY: size/type point at one value each, name at bufSize bytes, length
    // at one GLsizei, or they are null (GL contract); any alignment.
    util::app_put(size, 1);
    util::app_put(type_, rvs.attribs[row].gl_type as GLenum);
    util::copy_out_str(shaderc::attrib_name(rvs, row), bufSize, length, name);
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteProgram(program: GLuint) {
    gl_trace!(glDeleteProgram);
    const FUNC: &str = "glDeleteProgram";
    if program == 0 {
        return;
    }
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    };
    if program_or_error(c, program, FUNC).is_none() {
        return;
    }
    if c.cur_program == program {
        /* GL ES 3.0 2.12.3: flagged; it goes when it stops being current */
        // SAFETY: single-threaded by contract; taken once in this entry point.
        STATE.get().delete_pending[c.group as usize][obj_index(program)] = true;
        return;
    }
    destroy_program(c, program);
}

#[no_mangle]
pub unsafe extern "C" fn glIsProgram(program: GLuint) -> GLboolean {
    gl_trace!(glIsProgram);
    match context::current().and_then(|c| c.program(program)) {
        Some(_) => GL_TRUE_B,
        None => GL_FALSE_B,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glValidateProgram(program: GLuint) {
    gl_trace!(glValidateProgram);
    const FUNC: &str = "glValidateProgram";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    };
    /* GL_VALIDATE_STATUS is the answer of the command that was run, not a
     * property of the program: GL says it starts GL_FALSE and that a link
     * resets it, so it cannot be read off the link status. What this library
     * checks is the whole of what it can: a program that linked can execute,
     * because every draw state it needs was resolved at link time. */
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };
    let linked = p.linked;
    // SAFETY: single-threaded by contract; taken once in this entry point.
    STATE.get().validated[c.group as usize][obj_index(program)] = linked;
}

#[no_mangle]
pub unsafe extern "C" fn glGetAttachedShaders(
    program: GLuint,
    maxCount: GLsizei,
    count: *mut GLsizei,
    shaders: *mut GLuint,
) {
    gl_trace!(glGetAttachedShaders);
    const FUNC: &str = "glGetAttachedShaders";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    };
    let Some(p) = program_or_error(c, program, FUNC) else {
        return;
    };
    let attached = [p.vs, p.fs];
    if maxCount < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let mut n: GLsizei = 0;
    for h in attached {
        if h != 0 && n < maxCount && !shaders.is_null() {
            // SAFETY: shaders holds maxCount handles (GL contract), n < maxCount; any alignment.
            util::app_set(shaders, n as usize, h);
            n += 1;
        } else if h != 0 && shaders.is_null() {
            n += 1;
        }
    }
    // SAFETY: count is null or points at one GLsizei (GL contract), any alignment.
    util::app_put(count, if !shaders.is_null() { n } else { n.min(maxCount) });
}

/// Unit tests: clear the per-program location tables and info logs
/// (process-global; testutil::TestGl calls this when it is created and dropped).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised; every field is valid when all-zero.
    unsafe { core::ptr::write_bytes(STATE.as_ptr(), 0, 1) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl::context::MAX_UNIFORM_DWORDS;
    use crate::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
    use crate::shaderc::{ShcAttrib, SHC_ATTRIB_NO_DECL};
    use crate::testutil::{MemEvent, TestGl};
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicI32, Ordering};
    use std::boxed::Box;
    use std::ffi::CString;
    use std::string::String;
    use std::vec::Vec;

    /// ES 3.0 uniform blocks end to end on the in-process compiler: the
    /// program's blocks and their members as the queries report them, the
    /// members hidden from glGetUniformLocation, and a draw filling each
    /// stage's block from the range bound to the block's binding point -- a
    /// row-major matrix transposed, an array element at its std140 stride.
    ///
    /// Revert check: drop the `fill_uniform_blocks` call in `draw` and the
    /// recorded blocks hold zeros.
    #[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn uniform_blocks_are_queried_bound_and_filled_at_draw() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new(
            "#version 300 es\nlayout(std140) uniform Xf { mat4 mvp; } xf;\nin vec4 a_pos;\n\
             void main() { gl_Position = xf.mvp * a_pos; }\n",
        )
        .unwrap();
        let fs = CString::new(
            "#version 300 es\nprecision highp float;\n\
             layout(std140) uniform Colours { vec4 tint; layout(row_major) mat2 rm; float f[2]; bool on; } col;\n\
             layout(location = 0) out vec4 o;\n\
             void main() { o = col.on ? col.tint + vec4(col.rm[0], col.f[1], 0.0) : vec4(0.0); }\n",
        )
        .unwrap();
        let shader = |ty: GLenum, text: &CString| {
            // SAFETY: plain GL calls on a handle this test owns.
            unsafe {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                assert_eq!(ok, 1, "{:?} did not compile", text);
                s
            }
        };
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
        let iv = |p: GLuint, pname: GLenum| {
            let mut x: GLint = -9;
            // SAFETY: one GLint.
            unsafe { glGetProgramiv(p, pname, &mut x) };
            x
        };
        // SAFETY: plain GL calls on handles this test owns; every out pointer
        // has room for what is asked.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            assert_eq!(iv(p, GL_LINK_STATUS), 1);
            assert_eq!(iv(p, GL_ACTIVE_UNIFORM_BLOCKS), 2);
            assert_eq!(iv(p, GL_ACTIVE_UNIFORM_BLOCK_MAX_NAME_LENGTH), 8);
            assert_eq!(glGetUniformBlockIndex(p, c"Xf".as_ptr()), 0);
            assert_eq!(glGetUniformBlockIndex(p, c"Colours".as_ptr()), 1);
            assert_eq!(glGetUniformBlockIndex(p, c"col".as_ptr()), GL_INVALID_INDEX, "the instance names no block");
            let biv = |k: GLuint, pname: GLenum| {
                let mut x: GLint = -9;
                glGetActiveUniformBlockiv(p, k, pname, &mut x);
                x
            };
            assert_eq!(biv(0, GL_UNIFORM_BLOCK_DATA_SIZE), 64);
            assert_eq!(biv(1, GL_UNIFORM_BLOCK_DATA_SIZE), 96);
            assert_eq!(
                (
                    biv(0, GL_UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER),
                    biv(0, GL_UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER)
                ),
                (1, 0)
            );
            assert_eq!(biv(1, GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS), 4);
            let mut name = [0 as core::ffi::c_char; 16];
            let mut len: GLsizei = 0;
            glGetActiveUniformBlockName(p, 1, 16, &mut len, name.as_mut_ptr());
            assert_eq!(len, 7);
            assert_eq!(iv(p, GL_ACTIVE_UNIFORMS), 5);
            let names = [c"Colours.f".as_ptr(), c"Xf.mvp".as_ptr(), c"Colours.f[0]".as_ptr(), c"col.tint".as_ptr()];
            let mut idx = [0u32; 4];
            glGetUniformIndices(p, 4, names.as_ptr(), idx.as_mut_ptr());
            assert_eq!(idx, [3, 0, 3, GL_INVALID_INDEX]);
            let members = [1u32, 2, 3, 4];
            let uiv = |pname: GLenum| {
                let mut out = [-9 as GLint; 4];
                glGetActiveUniformsiv(p, 4, members.as_ptr(), pname, out.as_mut_ptr());
                out
            };
            assert_eq!(uiv(GL_UNIFORM_OFFSET), [0, 16, 48, 80]);
            assert_eq!(uiv(GL_UNIFORM_ARRAY_STRIDE), [0, 0, 16, 0]);
            assert_eq!(uiv(GL_UNIFORM_MATRIX_STRIDE), [0, 16, 0, 0]);
            assert_eq!(uiv(GL_UNIFORM_IS_ROW_MAJOR), [0, 1, 0, 0]);
            assert_eq!(uiv(GL_UNIFORM_BLOCK_INDEX), [1; 4]);
            assert_eq!(uiv(GL_UNIFORM_SIZE), [1, 1, 2, 1]);
            assert_eq!(glGetUniformLocation(p, c"col.tint".as_ptr()), -1, "a block member has no location");
            assert_eq!(glGetUniformLocation(p, c"Colours.tint".as_ptr()), -1);
            assert_eq!(gl.error(), GL_NO_ERROR);

            /* Colours at binding 3 through a range; Xf at the default 0. */
            glUniformBlockBinding(p, 1, 3);
            assert_eq!(biv(1, GL_UNIFORM_BLOCK_BINDING), 3);
            let mut colours = [0.0f32; 24 + 4];
            colours[4..8].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]); /* tint at byte 16 of the range */
            colours[8..10].copy_from_slice(&[5.0, 6.0]); /* rm row 0 */
            colours[12..14].copy_from_slice(&[7.0, 8.0]); /* rm row 1 */
            colours[16] = 9.0; /* f[0] */
            colours[20] = 10.0; /* f[1] */
            colours[24] = f32::from_bits(7); /* on: any non-zero word */
            let mut bufs = [0u32; 2];
            crate::gl::buffer::glGenBuffers(2, bufs.as_mut_ptr());
            crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[0]);
            crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 112, colours.as_ptr() as *const c_void, GL_STATIC_DRAW);
            crate::gl::es3::glBindBufferRange(GL_UNIFORM_BUFFER, 3, bufs[0], 16, 96);
            let mvp: [f32; 16] = core::array::from_fn(|k| k as f32 + 100.0);
            crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[1]);
            crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 64, mvp.as_ptr() as *const c_void, GL_STATIC_DRAW);
            crate::gl::es3::glBindBufferBase(GL_UNIFORM_BUFFER, 0, bufs[1]);
            let mut bound: GLint = 0;
            crate::gl::state::glGetIntegeri_v(GL_UNIFORM_BUFFER_BINDING, 3, &mut bound);
            assert_eq!(bound as u32, bufs[0]);
            let mut start: GLint64 = 0;
            crate::gl::state::glGetInteger64i_v(GL_UNIFORM_BUFFER_START, 3, &mut start);
            assert_eq!(start, 16);
            assert_eq!(gl.error(), GL_NO_ERROR);

            glUseProgram(p);
            static POS: [f32; 12] = [0.0; 12];
            crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            crate::gl::vertex::glEnableVertexAttribArray(0);
            crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let d = gl.draws().pop().expect("a draw");
            let prog = &gl.ctx().objs_ref().programs[obj_index(p)];
            let row = |sh: &crate::shaderc::ShcShader, n: &str| {
                let u = sh.uniform_table().iter().find(|u| util::name_bytes(&u.name) == n.as_bytes()).expect("row");
                usize::from(u.dword_off)
            };
            let fsb = |at: usize, n: usize| {
                d.fs_uniforms[at..at + n].iter().map(|b| f32::from_bits(*b)).collect::<std::vec::Vec<_>>()
            };
            assert_eq!(fsb(row(&prog.rfs, "col.tint"), 4), [1.0, 2.0, 3.0, 4.0]);
            /* row-major rows (5, 6), (7, 8): columns (5, 7) and (6, 8) */
            assert_eq!(fsb(row(&prog.rfs, "col.rm"), 4), [5.0, 7.0, 6.0, 8.0]);
            assert_eq!(fsb(row(&prog.rfs, "col.f"), 2), [9.0, 10.0]);
            assert_eq!(d.fs_uniforms[row(&prog.rfs, "col.on")], 1, "a bool is 0 / 1 in the block");
            let at = row(&prog.rvs, "xf.mvp");
            let vsb: std::vec::Vec<f32> = d.vs_uniforms[at..at + 16].iter().map(|b| f32::from_bits(*b)).collect();
            assert_eq!(vsb, mvp);
        }
    }

    /// An array of one element is still an array: glGetActiveUniform names
    /// `float f[1]` `f[0]` (size 1), as it names `f[4]` `f[0]` (size 4), and
    /// a struct member's `m[1]` is `s.m[0]`; a lone value keeps its name.
    /// `array_len` is 1 for both `float f[1]` and `float g`, so the online
    /// record carries which rows are declared arrays (`ShcBlocks::arrays`).
    /// dEQP-GLES2 uniform_api.random 2 8 12 13 18 31 38 43 46 47 90 99 failed
    /// "invalid non-built-in uniform name" on the Pi 4 and the i.MX8MP
    /// (host: dEQP's own generator and getActiveUniforms check over all 100
    /// seeds, 27 seeds carrying the shape before, 0 after).
    ///
    /// Revert check: append "[0]" by `size > 1` alone in
    /// `active_uniform_name` and the names below lose it.
    #[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
    #[test]
    fn an_array_of_one_element_is_named_as_an_array() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new("attribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
        let fs = CString::new(
            "precision mediump float;\n\
             struct S { vec2 m[1]; float k; };\n\
             uniform float f[1];\n\
             uniform float g;\n\
             uniform vec4 h[3];\n\
             uniform S s;\n\
             uniform sampler2D t[1];\n\
             void main() { gl_FragColor = vec4(f[0] + g + h[2].x + s.m[0].y + s.k) + texture2D(t[0], vec2(0.5)); }\n",
        )
        .unwrap();
        let shader = |ty: GLenum, text: &CString| {
            // SAFETY: plain GL calls on a handle this test owns.
            unsafe {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                assert_eq!(ok, 1, "{:?} did not compile", text);
                s
            }
        };
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
        // SAFETY: plain GL calls on handles this test owns; every out pointer
        // has room for what is asked.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut n: GLint = -9;
            glGetProgramiv(p, GL_LINK_STATUS, &mut n);
            assert_eq!(n, 1);
            glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n);
            let mut got: Vec<(String, GLint)> = Vec::new();
            for i in 0..n as u32 {
                let mut buf = [0 as core::ffi::c_char; 32];
                let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
                glGetActiveUniform(p, i, 32, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
                let name = core::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
                assert_eq!(name.len() as GLsizei, len, "{name}");
                got.push((name, size));
            }
            got.sort();
            let want = [("f[0]", 1), ("g", 1), ("h[0]", 3), ("s.k", 1), ("s.m[0]", 1), ("t[0]", 1)];
            let want: Vec<(String, GLint)> = want.iter().map(|&(n, s)| (String::from(n), s)).collect();
            assert_eq!(got, want);
            /* a count past the end of an array of one: the element is set
             * and the rest ignored, not an error (is_array) */
            let loc = glGetUniformLocation(p, c"f".as_ptr());
            assert!(loc >= 0);
            glUseProgram(p);
            let two = [1.5f32, 2.5];
            glUniform1fv(loc, 2, two.as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
            let mut back = 0.0f32;
            glGetUniformfv(p, loc, &mut back);
            assert_eq!(back, 1.5);
            /* and a lone value still refuses one */
            glUniform1fv(glGetUniformLocation(p, c"g".as_ptr()), 2, two.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    /// A uniform no stage uses is not active (ES 3.0 2.12.6, #29062): it is
    /// not counted, listed or measured, and its location is -1. One stage's
    /// use makes a uniform active even when the other stage declares it and
    /// does not use it. A use under an `#ifdef` that is not taken is no use:
    /// three.js declares `modelMatrix`, `viewMatrix` and others in every
    /// prefix and reads them only under such `#if`s, then sets every active
    /// uniform at every draw. A struct is active as a whole when its
    /// variable is used, and an array by its name.
    ///
    /// Revert check: make every location entry active in
    /// `build_locations` (`l.active = true`) and the count is 11, not 6,
    /// the dead names have locations, and the longest name is the unused
    /// one.
    #[cfg(feature = "shaderc-online")]
    #[test]
    fn a_uniform_no_stage_uses_is_not_active() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new(
            "attribute vec4 a_pos;\n\
             uniform mat4 u_mvp;\n\
             uniform mat4 u_model;\n\
             uniform vec4 u_tint;\n\
             uniform float u_ifdef;\n\
             void main() {\n\
             #ifdef NOT_DEFINED\n\
             gl_Position = a_pos * u_ifdef;\n\
             #else\n\
             gl_Position = u_mvp * a_pos;\n\
             #endif\n\
             }\n",
        )
        .unwrap();
        let fs = CString::new(
            "precision mediump float;\n\
             struct L { vec3 c; float k; };\n\
             uniform vec4 u_tint;\n\
             uniform vec4 u_declared_but_never_read;\n\
             uniform L u_light;\n\
             uniform L u_off;\n\
             uniform vec2 u_arr[3];\n\
             uniform sampler2D u_tex;\n\
             void main() { gl_FragColor = u_tint + vec4(u_light.c, u_light.k) + vec4(u_arr[1], 0.0, 0.0)\n\
             + texture2D(u_tex, vec2(0.5)); }\n",
        )
        .unwrap();
        let shader = |ty: GLenum, text: &CString| {
            // SAFETY: plain GL calls on a handle this test owns.
            unsafe {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                assert_eq!(ok, 1, "{:?} did not compile", text);
                s
            }
        };
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
        // SAFETY: plain GL calls on handles this test owns; every out pointer
        // has room for what is asked.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
            let n = get_iv(p, GL_ACTIVE_UNIFORMS);
            let mut got: Vec<String> = Vec::new();
            for i in 0..n as u32 {
                let mut buf = [0 as core::ffi::c_char; 64];
                let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
                glGetActiveUniform(p, i, 64, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
                assert_eq!(gl.error(), GL_NO_ERROR, "index {i} of {n}");
                got.push(core::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
            }
            got.sort();
            assert_eq!(got, ["u_arr[0]", "u_light.c", "u_light.k", "u_mvp", "u_tex", "u_tint"]);
            /* the indices are dense: the one past the last is out of range */
            let mut buf = [0 as core::ffi::c_char; 8];
            let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
            glGetActiveUniform(p, n as u32, 8, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            assert_eq!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH), "u_light.c".len() as GLint + 1);
            for dead in ["u_model", "u_ifdef", "u_declared_but_never_read", "u_off.c", "u_off.k"] {
                assert_eq!(loc(p, dead), -1, "{dead} is not active");
            }
            for live in ["u_mvp", "u_tint", "u_light.c", "u_light.k", "u_arr", "u_arr[2]", "u_tex"] {
                assert!(loc(p, live) >= 0, "{live} is active");
            }
            glUseProgram(p);
            /* -1 is ignored, as for any name the program does not have */
            glUniform4f(loc(p, "u_model"), 1.0, 2.0, 3.0, 4.0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            /* the used sampler still takes its unit */
            glUniform1i(loc(p, "u_tex"), 3);
            let mut unit: GLint = -1;
            glGetUniformiv(p, loc(p, "u_tex"), &mut unit);
            assert_eq!((unit, gl.error()), (3, GL_NO_ERROR));
            /* u_tint: declared by both stages, used by the fragment stage only */
            glUniform4f(loc(p, "u_tint"), 0.5, 0.25, 0.125, 1.0);
            let mut tint = [0.0f32; 4];
            glGetUniformfv(p, loc(p, "u_tint"), tint.as_mut_ptr());
            assert_eq!((tint, gl.error()), ([0.5, 0.25, 0.125, 1.0], GL_NO_ERROR));
        }
    }

    /// An array of blocks (ES 3.0 2.12.6): one block per element, `B[k]`,
    /// whose members are the same active uniforms, `B.m`, in the first
    /// element's block; every element lists them; each element is still
    /// filled from its own binding point. dEQP-GLES3 ubo's reference layout
    /// is exactly this, and 717 of its cases failed "Invalid layout" while
    /// the members were `B[k].m` (host run, 2026-09-24).
    ///
    /// Revert check: name the members from `gl_block` again in
    /// `reflect::block_table`, or drop the `first_instance` filter in
    /// `block_members`, and the counts and names below fail.
    #[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn an_array_of_blocks_shares_its_members() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new("#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
        let fs = CString::new(
            "#version 300 es\nprecision highp float;\n\
             uniform Solo { vec4 s; };\n\
             layout(std140) uniform Pal { vec4 c; float w; float one[1]; } pal[3];\n\
             layout(location = 0) out vec4 o;\n\
             void main() { o = s + pal[0].c + pal[1].c * pal[2].w; }\n",
        )
        .unwrap();
        let shader = |ty: GLenum, text: &CString| {
            // SAFETY: plain GL calls on a handle this test owns.
            unsafe {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                assert_eq!(ok, 1, "{:?} did not compile", text);
                s
            }
        };
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
        // SAFETY: plain GL calls on handles this test owns; every out pointer
        // has room for what is asked.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let iv = |pname: GLenum| {
                let mut x: GLint = -9;
                glGetProgramiv(p, pname, &mut x);
                x
            };
            assert_eq!(iv(GL_LINK_STATUS), 1);
            assert_eq!(iv(GL_ACTIVE_UNIFORM_BLOCKS), 4, "Solo, Pal[0], Pal[1], Pal[2]");
            assert_eq!(iv(GL_ACTIVE_UNIFORMS), 4, "s, Pal.c, Pal.w, Pal.one[0]: once, not once per element");
            assert_eq!(glGetUniformBlockIndex(p, c"Pal[1]".as_ptr()), 2);
            assert_eq!(glGetUniformBlockIndex(p, c"Pal".as_ptr()), 1, "the name alone is element 0");
            let mut idx = [0u32; 3];
            let names = [c"Pal.c".as_ptr(), c"Pal.w".as_ptr(), c"Pal[1].c".as_ptr()];
            glGetUniformIndices(p, 3, names.as_ptr(), idx.as_mut_ptr());
            assert_eq!(idx, [1, 2, GL_INVALID_INDEX]);
            let mut buf = [0 as core::ffi::c_char; 16];
            let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
            glGetActiveUniform(p, 2, 16, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
            assert_eq!(core::ffi::CStr::from_ptr(buf.as_ptr()).to_bytes(), b"Pal.w");
            /* An array of one element is still an array: `Pal.one[0]`, size
             * 1 (dEQP-GLES3 ubo.random). Revert check: name it by
             * `array_size > 1` alone in `block_member_name`. */
            glGetActiveUniform(p, 3, 16, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
            assert_eq!((core::ffi::CStr::from_ptr(buf.as_ptr()).to_bytes(), size), (&b"Pal.one[0]"[..], 1));
            let members = [1u32, 2];
            let mut blk = [-9 as GLint; 2];
            glGetActiveUniformsiv(p, 2, members.as_ptr(), GL_UNIFORM_BLOCK_INDEX, blk.as_mut_ptr());
            assert_eq!(blk, [1, 1], "the first element's block");
            let mut off = [-9 as GLint; 2];
            glGetActiveUniformsiv(p, 2, members.as_ptr(), GL_UNIFORM_OFFSET, off.as_mut_ptr());
            assert_eq!(off, [0, 16]);
            for k in 1..4u32 {
                let mut n: GLint = -9;
                glGetActiveUniformBlockiv(p, k, GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS, &mut n);
                assert_eq!(n, 3);
                let mut ix = [-9 as GLint; 3];
                glGetActiveUniformBlockiv(p, k, GL_UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES, ix.as_mut_ptr());
                assert_eq!(ix, [1, 2, 3], "Pal[{}] lists the shared members", k - 1);
            }
            assert_eq!(gl.error(), GL_NO_ERROR);

            /* each element from its own binding point */
            let mut bufs = [0u32; 3];
            crate::gl::buffer::glGenBuffers(3, bufs.as_mut_ptr());
            for k in 0..3u32 {
                let data: [f32; 8] = core::array::from_fn(|i| (10 * k + i as u32) as f32);
                crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[k as usize]);
                crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 32, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
                crate::gl::es3::glBindBufferBase(GL_UNIFORM_BUFFER, 5 + k, bufs[k as usize]);
                glUniformBlockBinding(p, 1 + k, 5 + k);
            }
            glUseProgram(p);
            static POS: [f32; 12] = [0.0; 12];
            crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            crate::gl::vertex::glEnableVertexAttribArray(0);
            crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let d = gl.draws().pop().expect("a draw");
            let prog = &gl.ctx().objs_ref().programs[obj_index(p)];
            let row = |n: &str| {
                let u = prog.rfs.uniform_table().iter().find(|u| util::name_bytes(&u.name) == n.as_bytes());
                usize::from(u.expect("row").dword_off)
            };
            let fsb =
                |at: usize, n: usize| d.fs_uniforms[at..at + n].iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>();
            assert_eq!(fsb(row("pal[1].c"), 4), [10.0, 11.0, 12.0, 13.0]);
            assert_eq!(fsb(row("pal[2].w"), 1), [24.0]);
        }
    }

    /// dEQP-GLES2 shaders.struct.uniform.nested_struct_array (and the loop
    /// variant) through the GL core, as dEQP drives it: every leaf set by
    /// glGetUniformLocation + glUniform*, `s[k].b[j].b` as ONE location with
    /// count 2, then a draw. The recorded fragment block is fed to the front
    /// end's own IR (the evaluator), whose colour must be the case's. Failed
    /// on the AM62P Zephyr run (2026-09-24); this pins everything above the
    /// PowerVR back end. HOST-ONLY.
    #[cfg(feature = "shaderc-online")]
    #[test]
    #[cfg_attr(
        feature = "gpu-mali",
        ignore = "Mali refuses a gl_FragColor lane other than the varying's own lane or a constant (not lowered yet)"
    )]
    fn nested_struct_array_uniforms_reach_the_shader_as_deqp_sets_them() {
        use crate::shaderc::online::{arena::Arena, eval, lower};
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let decl = "precision mediump float;\nuniform int ui_zero; uniform int ui_one; uniform int ui_two;\n\
                    struct T { mediump float a; mediump vec2 b[2]; };\n\
                    struct S { mediump float a; T b[3]; int c; };\nuniform S s[2];\nuniform mediump float uf_sixth;\n";
        let bodies = [
            /* nested_struct_array */
            "mediump float r = (s[0].b[1].b[0].x + s[1].b[2].b[1].y) * s[0].b[0].a;\n\
             mediump float g = s[1].b[0].b[0].y * s[0].b[2].a * s[1].b[2].a;\n\
             mediump float b = (s[0].b[2].b[1].y + s[0].b[1].b[0].y + s[1].a) * s[0].b[1].a;\n\
             mediump float a = float(s[0].c) + s[1].b[2].a - s[1].b[1].a;\n\
             gl_FragColor = vec4(r, g, b, a);",
            /* nested_struct_array_dynamic_index */
            "mediump float r = (s[0].b[ui_one].b[ui_one-1].x + s[ui_one].b[ui_two].b[ui_zero+1].y) * s[0].b[0].a;\n\
             mediump float g = s[ui_two-1].b[ui_two-2].b[ui_zero].y * s[0].b[ui_two].a * s[ui_one].b[2].a;\n\
             mediump float b = (s[0].b[ui_zero+2].b[1].y + s[0].b[ui_one].b[ui_zero].y + s[ui_one].a) * s[0].b[ui_two-ui_one].a;\n\
             mediump float a = float(s[0].c) + s[ui_one].b[2].a - s[ui_one].b[1].a;\n\
             gl_FragColor = vec4(r, g, b, a);",
            /* loop_nested_struct_array */
            "mediump float r = 0.0; mediump float g = 0.0; mediump float b = 0.0; mediump float a = 1.0;\n\
             for (int i = 0; i < 2; i++) { for (int j = 0; j < 3; j++) {\n\
             r += s[0].b[j].b[i].y; g += s[i].b[j].b[0].x; b += s[i].b[j].b[1].x; a *= s[i].b[j].a; } }\n\
             gl_FragColor = vec4(r*uf_sixth, g*uf_sixth, b*uf_sixth, a);",
        ];
        let (x, y, z, w) = (0.1f32, 0.3f32, 0.6f32, 0.9f32);
        /* the values, as dEQP's set-up body gives them: s[k].b[j].b as pairs */
        let pairs: [[[f32; 4]; 3]; 2] =
            [[[x, y, z, w], [z, w, x, y], [x, z, y, w]], [[x, x, y, y], [z, z, w, w], [y, x, w, z]]];
        let ta = [[0.5f32, 1.0 / 3.0, 0.25], [2.0, 3.0, 4.0]];
        let expect = [
            [(z + z) * 0.5, x * 0.25 * 4.0, (w + w + w) * (1.0 / 3.0), 0.0 + 4.0 - 3.0],
            [(z + z) * 0.5, x * 0.25 * 4.0, (w + w + w) * (1.0 / 3.0), 0.0 + 4.0 - 3.0],
            {
                let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 1.0f32);
                for i in 0..2 {
                    for j in 0..3 {
                        r += pairs[0][j][i * 2 + 1];
                        g += pairs[i][j][0];
                        b += pairs[i][j][2];
                        a *= ta[i][j];
                    }
                }
                [r / 6.0, g / 6.0, b / 6.0, a]
            },
        ];
        let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
        for (body, want) in bodies.iter().zip(expect) {
            let fs_src = std::format!("{decl}void main (void) {{\n{body}\n}}\n");
            let fs = CString::new(fs_src.clone()).unwrap();
            // SAFETY: plain GL calls on handles this test owns; every pointer
            // is valid for what is read or written.
            unsafe {
                let sh = |ty: GLenum, t: &CString| {
                    let s = glCreateShader(ty);
                    let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                    glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                    glCompileShader(s);
                    s
                };
                let p = glCreateProgram();
                glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
                glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
                glLinkProgram(p);
                let mut ok: GLint = 0;
                glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
                glUseProgram(p);
                /* a name the program does not use is location -1, which
                 * glUniform* ignores, as dEQP's set-up relies on */
                let loc = |n: &str| {
                    let c = CString::new(n).unwrap();
                    glGetUniformLocation(p, c.as_ptr())
                };
                let check = |what: &str| assert_eq!(gl.error(), GL_NO_ERROR, "{what}\n{fs_src}");
                glUniform1i(loc("ui_zero"), 0);
                glUniform1i(loc("ui_one"), 1);
                glUniform1i(loc("ui_two"), 2);
                glUniform1f(loc("uf_sixth"), 1.0 / 6.0);
                check("the scalars");
                for k in 0..2 {
                    glUniform1f(loc(&std::format!("s[{k}].a")), if k == 0 { x } else { w });
                    check(&std::format!("s[{k}].a"));
                    glUniform1i(loc(&std::format!("s[{k}].c")), k as GLint);
                    check(&std::format!("s[{k}].c"));
                    for j in 0..3 {
                        glUniform1f(loc(&std::format!("s[{k}].b[{j}].a")), ta[k][j]);
                        check(&std::format!("s[{k}].b[{j}].a"));
                        glUniform2fv(loc(&std::format!("s[{k}].b[{j}].b")), 2, pairs[k][j].as_ptr());
                        check(&std::format!("s[{k}].b[{j}].b, count 2"));
                    }
                }
                static POS: [f32; 12] = [0.0; 12];
                crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
                crate::gl::vertex::glEnableVertexAttribArray(0);
                crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
                assert_eq!(gl.error(), GL_NO_ERROR);
                let d = gl.draws().pop().expect("a draw");
                let mut buf = std::vec![0u8; 4 << 20];
                let a = Arena::new(&mut buf);
                let l = lower::compile_to_ir(&a, crate::shaderc::online::sema::Stage::Fragment, &fs_src)
                    .unwrap_or_else(|e| panic!("refused: {}", e.msg));
                let out = eval::run(&l.module, &eval::Inputs { io: &[], uniforms: &d.fs_uniforms }).expect("runs");
                let got = out.output_f32(crate::shaderc::online::ir::IoSlot::FragColor(0)).expect("colour");
                for c in 0..4 {
                    assert!((got[c] - want[c]).abs() < 1e-5, "{body}\n got {got:?}\nwant {want:?}");
                }
                glDeleteProgram(p);
            }
        }
    }

    /// dEQP-GLES2 uniform_api.value.assigned.by_pointer.render.
    /// {struct_in_array,array_in_struct}.sampler2D_samplerCube_both through
    /// the GL core, as dEQP drives it: every sampler leaf of a struct array
    /// (and of arrays inside a struct) set by glGetUniformLocation +
    /// glUniform1iv to its own unit, then a draw. Both failed on the i.MX8MP
    /// Zephyr run (2026-09-24). Here: every leaf has a location, the setter
    /// takes it, and the draw binds one texture per leaf on the unit it was
    /// given -- a 2D texture for a sampler2D, a cube map for a samplerCube.
    /// HOST-ONLY.
    #[cfg(feature = "shaderc-online")]
    #[test]
    #[cfg_attr(
        feature = "gpu-mali",
        ignore = "Mali refuses a texture coordinate other than a vec2 varying or two constants (not lowered yet)"
    )]
    fn sampler_leaves_of_struct_arrays_reach_the_draw_on_their_units() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
        /* (declaration, the leaves: name, is a cube map) */
        let cases: [(&str, std::vec::Vec<(std::string::String, bool)>); 2] = [
            (
                "struct S { mediump sampler2D m0; mediump samplerCube m1; };\nuniform S u_var[3];\n",
                (0..3).flat_map(|k| [(std::format!("u_var[{k}].m0"), false), (std::format!("u_var[{k}].m1"), true)]).collect(),
            ),
            (
                "struct S { mediump sampler2D m0; mediump samplerCube m1; mediump sampler2D m2[3]; mediump samplerCube m3[3]; };\n\
                 uniform S u_var;\n",
                [("u_var.m0".to_string(), false), ("u_var.m1".to_string(), true)]
                    .into_iter()
                    .chain((0..3).map(|j| (std::format!("u_var.m2[{j}]"), false)))
                    .chain((0..3).map(|j| (std::format!("u_var.m3[{j}]"), true)))
                    .collect(),
            ),
        ];
        for (decl, leaves) in &cases {
            let mut body = std::string::String::from("    mediump vec4 c = vec4(0.0);\n");
            for (name, cube) in leaves {
                if *cube {
                    body += &std::format!("    c += textureCube({name}, vec3(0.5, 0.5, 0.5));\n");
                } else {
                    body += &std::format!("    c += texture2D({name}, vec2(0.5, 0.5));\n");
                }
            }
            let fs_src =
                std::format!("precision mediump float;\n{decl}void main (void) {{\n{body}    gl_FragColor = c;\n}}\n");
            let fs = CString::new(fs_src.clone()).unwrap();
            let mut names: std::vec::Vec<GLuint> = std::vec::Vec::new();
            // SAFETY: plain GL calls on handles this test owns; every pointer
            // is valid for what is read or written.
            unsafe {
                let sh = |ty: GLenum, t: &CString| {
                    let s = glCreateShader(ty);
                    let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                    glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                    glCompileShader(s);
                    s
                };
                let p = glCreateProgram();
                glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
                glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
                glLinkProgram(p);
                let mut ok: GLint = 0;
                glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
                glUseProgram(p);
                /* leaf i: unit 2 + i, with a texture of its kind bound there */
                for (i, (name, cube)) in leaves.iter().enumerate() {
                    let unit = 2 + i as GLint;
                    let c = CString::new(name.as_str()).unwrap();
                    let loc = glGetUniformLocation(p, c.as_ptr());
                    assert!(loc >= 0, "{name} has no location\n{fs_src}");
                    glUniform1iv(loc, 1, &unit);
                    assert_eq!(gl.error(), GL_NO_ERROR, "{name}");
                    crate::gl::texture::glActiveTexture(GL_TEXTURE0 + unit as GLenum);
                    let mut t: GLuint = 0;
                    crate::gl::texture::glGenTextures(1, &mut t);
                    let texels = [0u8; 4 * 4 * 4];
                    if *cube {
                        crate::gl::texture::glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                        for f in 0..6 {
                            crate::gl::texture::glTexImage2D(
                                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                                0,
                                GL_RGBA as GLint,
                                4,
                                4,
                                0,
                                GL_RGBA,
                                GL_UNSIGNED_BYTE,
                                texels.as_ptr() as *const c_void,
                            );
                        }
                    } else {
                        crate::gl::texture::glBindTexture(GL_TEXTURE_2D, t);
                        crate::gl::texture::glTexImage2D(
                            GL_TEXTURE_2D,
                            0,
                            GL_RGBA as GLint,
                            4,
                            4,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            texels.as_ptr() as *const c_void,
                        );
                    }
                    names.push(t);
                }
                assert_eq!(gl.error(), GL_NO_ERROR);
                static POS: [f32; 12] = [0.0; 12];
                crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
                crate::gl::vertex::glEnableVertexAttribArray(0);
                crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
                assert_eq!(gl.error(), GL_NO_ERROR);
                let d = gl.draws().pop().expect("a draw").draw;
                assert_eq!(usize::from(d.num_textures), leaves.len(), "one binding per leaf\n{fs_src}");
                /* `GlesTextureBind::unit` is the shader's sampler BINDING (the
                 * descriptor the code reads), not the GL unit: leaf `name` is
                 * the row of that name, or element j of the row `name[j]`
                 * belongs to, at the row's binding + j. */
                let pr = &gl.ctx().objs().programs[obj_index(p)];
                let rows: std::vec::Vec<(std::string::String, u8, u16)> = pr
                    .rfs
                    .uniform_table()
                    .iter()
                    .filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK)
                    .map(|u| {
                        (core::str::from_utf8(util::name_bytes(&u.name)).unwrap().to_string(), u.binding, u.array_len)
                    })
                    .collect();
                let mut copies: std::vec::Vec<u64> = std::vec::Vec::new();
                for (i, (name, cube)) in leaves.iter().enumerate() {
                    let binding = rows.iter().find(|r| r.0 == *name).map(|r| r.1).or_else(|| {
                        let (base, j) = name.rsplit_once('[')?;
                        let j: u8 = j.trim_end_matches(']').parse().ok()?;
                        rows.iter().find(|r| r.0 == base && u16::from(j) < r.2).map(|r| r.1 + j)
                    });
                    let binding = binding.unwrap_or_else(|| panic!("{name}: no sampler row among {rows:?}"));
                    let want = gl.ctx().objs().textures[names[i] as usize].mem.gpu;
                    let bound: std::vec::Vec<_> =
                        d.textures[..usize::from(d.num_textures)].iter().filter(|t| t.unit == binding).collect();
                    assert_eq!(bound.len(), 1, "{name}: bound once on binding {binding}");
                    /* a cube leaf of a native-cube program (the PowerVR's
                     * default since step C) is bound as the TPU's twiddled
                     * copy of that texture (gl::native_cube), whose address
                     * is the copy's; the copies of different leaves differ */
                    if *cube && bound[0].type_ == crate::backend::GLES_TEXTYPE_CUBE_TWIDDLED_PROBE {
                        copies.push(bound[0].base_gpu);
                    } else {
                        assert_eq!(bound[0].base_gpu, want, "{name}: the texture on binding {binding}");
                    }
                    assert_eq!(bound[0].layers, if *cube { 6 } else { 1 }, "{name}: its kind");
                }
                let distinct: std::collections::BTreeSet<u64> = copies.iter().copied().collect();
                assert_eq!(distinct.len(), copies.len(), "one copy per cube leaf: {copies:x?}");
                glDeleteProgram(p);
                crate::gl::texture::glDeleteTextures(names.len() as GLsizei, names.as_ptr());
            }
        }
    }

    /// The signed integer setter does not load a uint uniform (ES 3.0
    /// 2.12.6; dEQP-GLES3 negative_api.shader.uniformi[v]_incompatible_type),
    /// while the unsigned one no longer loads an int uniform of a GLSL ES
    /// 3.00 program (negative_api.shader.uniformui[v]_incompatible_type; the
    /// ES 1.00 deviation Qt's RHI relies on is tests/es3_negapi_uniform.rs).
    #[cfg(feature = "shaderc-online")]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn an_int_setter_does_not_load_a_uint_uniform() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let vs = CString::new("#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
        let fs = CString::new(
            "#version 300 es\nprecision highp float;\nuniform uvec4 u;\nuniform ivec4 i;\n\
             layout(location = 0) out vec4 o;\nvoid main() { o = vec4(u) + vec4(i); }\n",
        )
        .unwrap();
        // SAFETY: plain GL calls on handles this test owns.
        unsafe {
            let sh = |t: GLenum, s: &CString| {
                let h = glCreateShader(t);
                let ptrs: [*const core::ffi::c_char; 1] = [s.as_ptr()];
                glShaderSource(h, 1, ptrs.as_ptr(), core::ptr::null());
                glCompileShader(h);
                h
            };
            let p = glCreateProgram();
            glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
            glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
            glLinkProgram(p);
            glUseProgram(p);
            let (lu, li) = (glGetUniformLocation(p, c"u".as_ptr()), glGetUniformLocation(p, c"i".as_ptr()));
            assert!(lu >= 0 && li >= 0);
            let v = [1i32; 4];
            glUniform4iv(lu, 1, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "int setter on a uint uniform");
            glUniform4uiv(lu, 1, v.as_ptr() as *const GLuint);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glUniform4uiv(li, 1, v.as_ptr() as *const GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "uint setter on an int uniform of an ES 3.00 program");
            glUniform4iv(li, 1, v.as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    /// dEQP-GLES2 shaders.indexing.uniform_array, every type and read access,
    /// through the GL core as dEQP drives it: `u_arr` set by ONE
    /// glUniform*fv of 4 elements at the location of "u_arr", the ints by
    /// glUniform1i, a draw, and the front end's IR evaluated on the recorded
    /// block. The i.MX8MP Zephyr run (99fc5c9d) fails the dynamic, dynamic
    /// loop and static loop reads (24) and passes the static one; this pins
    /// that everything above the back end is right for all four, so those
    /// failures are below it. HOST-ONLY.
    #[cfg(feature = "shaderc-online")]
    #[test]
    #[cfg_attr(
        feature = "gpu-mali",
        ignore = "Mali refuses a uniform read at a run-time index of this form (not lowered yet)"
    )]
    fn uniform_array_reads_reach_the_shader_as_deqp_sets_them() {
        use crate::shaderc::online::{arena::Arena, eval, lower};
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = TestGl::new(16, 16);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        let reads = [
            ("static", "res += u_arr[0]; res += u_arr[1]; res += u_arr[2]; res += u_arr[3];"),
            ("dynamic", "res += u_arr[ui_zero]; res += u_arr[ui_one]; res += u_arr[ui_two]; res += u_arr[ui_three];"),
            ("static_loop", "for (int i = 0; i < 4; i++) res += u_arr[i];"),
            ("dynamic_loop", "for (int i = 0; i < ui_four; i++) res += u_arr[i];"),
        ];
        let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
        let base = [0.25f32, 0.5, 0.75, 1.0];
        for (n, ty) in [(1usize, "float"), (2, "vec2"), (3, "vec3"), (4, "vec4")] {
            let pad = ["", ", 0.0, 0.0, 1.0", ", 0.0, 1.0", ", 1.0", ""][n];
            for (what, read) in reads {
                let fs_src = std::format!(
                    "precision mediump float;\nuniform mediump int ui_zero, ui_one, ui_two, ui_three, ui_four;\n\
                     uniform mediump {ty} u_arr[4];\n\
                     void main() {{ mediump {ty} res = {ty}(0.0); {read} gl_FragColor = vec4(res{pad}); }}\n"
                );
                let fs = CString::new(fs_src.clone()).unwrap();
                /* element k is base[..n] * 2^-k, as dEQP's halving */
                let mut vals = std::vec![0f32; 4 * n];
                for k in 0..4 {
                    for c in 0..n {
                        vals[k * n + c] = base[c] / (1 << k) as f32;
                    }
                }
                let mut want = [0f32, 0.0, 0.0, 1.0];
                for c in 0..n {
                    want[c] = (0..4).map(|k| vals[k * n + c]).sum();
                }
                // SAFETY: plain GL calls on handles this test owns; every
                // pointer is valid for what is read.
                unsafe {
                    let sh = |t: GLenum, s: &CString| {
                        let h = glCreateShader(t);
                        let p: [*const core::ffi::c_char; 1] = [s.as_ptr()];
                        glShaderSource(h, 1, p.as_ptr(), core::ptr::null());
                        glCompileShader(h);
                        h
                    };
                    let p = glCreateProgram();
                    glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
                    glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
                    glLinkProgram(p);
                    let mut ok: GLint = 0;
                    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                    assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
                    glUseProgram(p);
                    let loc = |s: &str| {
                        let c = CString::new(s).unwrap();
                        glGetUniformLocation(p, c.as_ptr())
                    };
                    for (i, u) in ["ui_zero", "ui_one", "ui_two", "ui_three", "ui_four"].iter().enumerate() {
                        glUniform1i(loc(u), if i == 4 { 4 } else { i as GLint });
                    }
                    let l = loc("u_arr");
                    assert!(l >= 0, "{ty} {what}: u_arr has no location");
                    match n {
                        1 => glUniform1fv(l, 4, vals.as_ptr()),
                        2 => glUniform2fv(l, 4, vals.as_ptr()),
                        3 => glUniform3fv(l, 4, vals.as_ptr()),
                        _ => glUniform4fv(l, 4, vals.as_ptr()),
                    }
                    assert_eq!(gl.error(), GL_NO_ERROR, "{ty} {what}");
                    static POS: [f32; 12] = [0.0; 12];
                    crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
                    crate::gl::vertex::glEnableVertexAttribArray(0);
                    crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
                    assert_eq!(gl.error(), GL_NO_ERROR);
                    let d = gl.draws().pop().expect("a draw");
                    let mut buf = std::vec![0u8; 4 << 20];
                    let a = Arena::new(&mut buf);
                    let lw = lower::compile_to_ir(&a, crate::shaderc::online::sema::Stage::Fragment, &fs_src)
                        .unwrap_or_else(|e| panic!("refused: {}", e.msg));
                    let out = eval::run(&lw.module, &eval::Inputs { io: &[], uniforms: &d.fs_uniforms }).expect("runs");
                    let got = out.output_f32(crate::shaderc::online::ir::IoSlot::FragColor(0)).expect("colour");
                    for c in 0..4 {
                        assert!((got[c] - want[c]).abs() < 1e-5, "{ty} {what}: got {got:?} want {want:?}");
                    }
                    glDeleteProgram(p);
                }
            }
        }
    }

    /// Deleting programs and shaders gives the compiler's keep region back.
    ///
    /// The in-process compiler keeps every compiled shader in a bounded
    /// region (`store::KEEP_BYTES`, 512 KiB of `.bss`) because a `ShcShader`
    /// the GL core holds points straight into it. Until 2026-09-23 nothing
    /// ever gave it back: an application that creates, links and deletes
    /// programs -- a UI as pages come and go, or dEQP, one program per case --
    /// walked up to the ceiling in about 192 cycles and then could not
    /// compile at all (`Abi(OutOfMemory { left: 0 })`).
    ///
    /// Now the GL core holds a reference for each copy it keeps (the shader
    /// object's, the program's snapshot at link) and the last release frees
    /// the shader. Pinned here, through the GL entry points an application
    /// calls:
    ///
    /// * 1,000 create / compile / link / delete cycles of distinct programs,
    ///   five times the old ceiling, each returning the region to exactly
    ///   where it was;
    /// * a program outlives the shader objects it was linked from (deleted
    ///   right after the link, as Qt does) and frees them when it goes;
    /// * a relink of the same shaders, and a recompile of the same text, cost
    ///   nothing.
    ///
    /// Checked: removing the `release_shader` calls from `destroy_program`
    /// fails the first cycle's equality, removing the one in `destroy_shader`
    /// does too, and removing the one in `glCompileShader` fails the first
    /// recompile.
    /* The region belongs to the in-process compiler, so this says nothing in
     * a build without one; and the PowerVR code generator does not build a
     * fragment shader that reads nothing yet everywhere, so the GC7000 is the
     * build where a whole program compiles. */
    #[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
    #[test]
    fn deleting_programs_and_shaders_gives_the_compilers_region_back() {
        use crate::shaderc::online::store::keep_in_use;

        /* The host build's back end is the offline table; an application on a
         * no-table image gets the in-process compiler, and that is the one
         * with a region. Restored on the way out INCLUDING through a panic --
         * a test that left the global pointing at another back end would make
         * the next test fail for a reason nothing in it explains. */
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }

        let gl = TestGl::new(64, 64);
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };

        let vs = CString::new("#version 100\nattribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
        let fs_text = |i: u32| {
            CString::new(std::format!(
                "#version 100\nprecision mediump float;\nvoid main() {{ gl_FragColor = vec4({i}.0/1000.0, 0.0, 0.0, 1.0); }}\n"
            ))
            .unwrap()
        };
        /* One shader object, compiled; its handle. */
        let shader = |ty: GLenum, text: &CString| {
            // SAFETY: plain GL calls on a handle this test owns.
            unsafe {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                assert_eq!(ok, 1, "{:?} did not compile", text);
                s
            }
        };
        let program = |v: GLuint, f: GLuint| {
            // SAFETY: plain GL calls on handles this test owns.
            unsafe {
                let p = glCreateProgram();
                glAttachShader(p, v);
                glAttachShader(p, f);
                glLinkProgram(p);
                let mut lk: GLint = 0;
                glGetProgramiv(p, GL_LINK_STATUS, &mut lk);
                assert_eq!(lk, 1, "program did not link");
                p
            }
        };

        let before = keep_in_use();
        for i in 0..1_000u32 {
            let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(i)));
            let p = program(v, f);
            assert!(keep_in_use() > before, "cycle {i}: the shaders are held");
            // SAFETY: plain GL calls on handles this test owns.
            unsafe {
                glDeleteProgram(p);
                crate::gl::shader::glDeleteShader(v);
                crate::gl::shader::glDeleteShader(f);
            }
            assert_eq!(keep_in_use(), before, "cycle {i}: the region is back where it started");
        }

        /* The program outlives the shader objects it was linked from. */
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(5000)));
        let p = program(v, f);
        let held = keep_in_use();
        // SAFETY: plain GL calls on handles this test owns.
        unsafe {
            crate::gl::shader::glDeleteShader(v);
            crate::gl::shader::glDeleteShader(f);
        }
        /* Deleting an attached shader only flags it (ES 2.0 2.10.3). Detach
         * them, so the shader objects really go and only the program's
         * snapshot is left. */
        // SAFETY: as above.
        unsafe {
            glDetachShader(p, v);
            glDetachShader(p, f);
        }
        assert_eq!(keep_in_use(), held, "the program still holds both shaders");
        let rfs = gl.ctx().objs_ref().programs[obj_index(p)].rfs;
        assert_eq!(crate::shaderc::online::backend::holders(&rfs), Some(1), "and is their only holder");

        /* A relink of the same shaders and a recompile of the same text cost
         * nothing: the second is the cache's answer, not a second copy. */
        let (v2, f2) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(5000)));
        assert_eq!(keep_in_use(), held, "a recompile of text the program holds is a cache hit");
        // SAFETY: as above.
        unsafe {
            glAttachShader(p, v2);
            glAttachShader(p, f2);
            for _ in 0..8 {
                glLinkProgram(p);
            }
        }
        assert_eq!(keep_in_use(), held, "relinks cost nothing");
        assert_eq!(crate::shaderc::online::backend::holders(&rfs), Some(2), "the object and the program");
        // SAFETY: as above.
        unsafe {
            glDeleteProgram(p);
            crate::gl::shader::glDeleteShader(v2);
            crate::gl::shader::glDeleteShader(f2);
        }
        assert_eq!(keep_in_use(), before, "and it all goes when the last holder does");

        /* A shader object compiled again lets go of what it compiled before:
         * after each recompile the region holds exactly the new shader.
         * (Its own size, not the first one's: two texts of one length need
         * not compile to one size -- after the merge with 63b50b3
         * `6001.0/1000.0` took a granule more than `6000.0/1000.0`.) */
        let s = shader(GL_FRAGMENT_SHADER, &fs_text(6000));
        let held = |gl: &TestGl| gl.ctx().objs_ref().shaders[obj_index(s)].compiled_shader;
        for i in 6001..6100 {
            let t = fs_text(i);
            // SAFETY: as above.
            unsafe {
                let tp: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                glShaderSource(s, 1, tp.as_ptr(), core::ptr::null());
                glCompileShader(s);
            }
            let now = held(&gl);
            assert_eq!(crate::shaderc::online::backend::holders(&now), Some(1), "recompile {i}: the object holds it");
            let own = crate::shaderc::online::backend::owned_bytes(&now).expect("a live record");
            assert_eq!(keep_in_use(), before + own, "recompile {i} holds one shader, not two");
        }
        // SAFETY: as above.
        unsafe { crate::gl::shader::glDeleteShader(s) };
        assert_eq!(keep_in_use(), before);
    }

    /* ---- helpers ---- */

    fn is_float_type(t: u16) -> bool {
        uniform_class(t).is_some_and(|k| k.base == Base::Float)
    }

    fn is_int_type(t: u16) -> bool {
        uniform_class(t).is_some_and(|k| k.base != Base::Float)
    }

    /// Value the uniform blocks are pre-filled with to see what a setter leaves alone (a normal float, so the
    /// bit pattern survives being moved around as `f32`).
    const SENTINEL: u32 = 0x1234_5678;

    fn fresh() -> TestGl {
        TestGl::new(16, 16)
    }

    /* ---- the program's vertex shader for its fragment shader (the Mali) --------------------------
     *
     * A fragment shader that reads part of a varying makes the Mali's link
     * keep only those components, so glLinkProgram builds the program's
     * vertex shader for them (`compile_vs_linked` with no map, frag.rs
     * `compact`). It lives as the attribute relink's does: the program
     * holds it, a relink replaces it, a delete lets it go. */

    /// One shader object compiled from `src`.
    #[cfg(feature = "gpu-mali")]
    fn compiled(ty: GLenum, src: &str) -> GLuint {
        // SAFETY: plain GL calls on the test's context; a NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let c = CString::new(src).unwrap();
            let p: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            assert_eq!(shader_iv(s, GL_COMPILE_STATUS), 1, "{src}");
            s
        }
    }

    #[cfg(feature = "gpu-mali")]
    #[test]
    #[ignore = "https://github.com/signal-slot/yakogl/issues/7073: the partial-varying link keeps the whole varying (mask 0b111), not only the lanes the fragment shader reads"]
    fn a_program_s_vertex_shader_is_built_for_a_fragment_shader_that_reads_part_of_a_varying() {
        use crate::shaderc::online::backend::holders;
        let gl = fresh();
        const VS: &str =
            "attribute vec2 pos; attribute vec3 col; varying vec3 vcol; void main(){ vcol = col; gl_Position = vec4(pos, 0.0, 1.0); }";
        const PART_FS: &str =
            "precision mediump float; varying vec3 vcol; void main(){ gl_FragColor = vec4(vcol.y, 0.5, 0.25, 1.0); }";
        const WHOLE_FS: &str =
            "precision mediump float; varying vec3 vcol; void main(){ gl_FragColor = vec4(vcol, 1.0); }";
        let (vs, part, whole) = (
            compiled(GL_VERTEX_SHADER, VS),
            compiled(GL_FRAGMENT_SHADER, PART_FS),
            compiled(GL_FRAGMENT_SHADER, WHOLE_FS),
        );
        let own = gl.ctx().objs_ref().shaders[obj_index(vs)].compiled_shader;
        // SAFETY: plain GL calls on the test's context.
        let p = unsafe {
            let p = glCreateProgram();
            glAttachShader(p, vs);
            glAttachShader(p, part);
            glLinkProgram(p);
            p
        };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        let built = gl.ctx().objs_ref().programs[obj_index(p)].rvs;
        assert_ne!(built.priv_, own.priv_, "the program's vertex shader is its own record");
        assert_eq!(holders(&built), Some(1), "held by the program alone");
        let slot = crate::shaderc::online::mali::MaliShader::of(&built).expect("a Mali record").varyings[1];
        assert_eq!((slot.varying, slot.offset, slot.mask), (Some(0), 0, 0b010), "vcol.y alone, at offset 0");
        /* a relink of the same pair takes the same record (the cache) */
        // SAFETY: as above.
        unsafe { glLinkProgram(p) };
        assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.priv_, built.priv_);
        assert_eq!(holders(&built), Some(1), "the relink let go of its old copy");
        /* a relink with a fragment shader that reads all of vcol: the
         * shader's own vertex code is the program's, the built one goes */
        // SAFETY: as above.
        unsafe {
            glDetachShader(p, part);
            glAttachShader(p, whole);
            glLinkProgram(p);
        }
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.priv_, own.priv_);
        assert_eq!(holders(&built), None, "the built vertex shader is freed");
        /* built again, then the program deleted: freed with it */
        // SAFETY: as above.
        unsafe {
            glDetachShader(p, whole);
            glAttachShader(p, part);
            glLinkProgram(p);
        }
        let again = gl.ctx().objs_ref().programs[obj_index(p)].rvs;
        assert_eq!(holders(&again), Some(1));
        // SAFETY: as above.
        unsafe { glDeleteProgram(p) };
        assert_eq!(holders(&again), None, "deleting the program frees its vertex shader");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- the link-time attribute layout (SHADERC_NOTES.md) -------------------------------------
     *
     * A fake back end stands in for the compilers' halves: its vertex
     * compile leaves the layout to the link when the source says so
     * ("LAYOUT_AT_LINK", with the declared list dEQP's max_* shapes have),
     * and its link-time compile records the map it is handed and answers
     * one row per active location. */

    /// dEQP bind_aliasing.max_cond_float: 17 floats a_0..a_16, a_0 and a_16
    /// bound to one location, the rest one each.
    fn declared_17() -> &'static [ShcAttribBinding] {
        static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
        D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, GL_FLOAT, 1)).collect())
    }

    /// declared_17 from a compile that does not describe its attributes
    /// (no gl_type, no active): the record's rows answer the queries.
    fn declared_17_bare() -> &'static [ShcAttribBinding] {
        static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
        D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, 0, 0)).collect())
    }

    /// dEQP max_inactive's shape: 17 declared, a_5 never read.
    fn declared_17_inactive() -> &'static [ShcAttribBinding] {
        static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
        D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, GL_FLOAT, (i != 5) as u8)).collect())
    }

    /// Aliased names of different types: v (vec4) and m (mat2) bound to one
    /// location, u (vec3) declared but not read.
    fn declared_typed() -> &'static [ShcAttribBinding] {
        static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
        D.get_or_init(|| {
            std::vec![decl("v", 1, GL_FLOAT_VEC4, 1), decl("u", 1, GL_FLOAT_VEC3, 0), decl("m", 2, GL_FLOAT_MAT2, 1)]
        })
    }

    fn decl(name: &str, columns: u8, gl_type: GLenum, active: u8) -> ShcAttribBinding {
        ShcAttribBinding {
            name: util::cname::<32>(name),
            location: SHC_ATTRIB_NO_LOCATION,
            columns,
            gl_type: gl_type as u16,
            active,
            decl: SHC_ATTRIB_NO_DECL,
        }
    }

    /// The map the last link-time compile was handed, and how many ran.
    static LAST_MAP: std::sync::Mutex<Option<(ShcAttribMap, u32)>> = std::sync::Mutex::new(None);

    unsafe extern "C" fn fake_compile(
        stage: u32,
        glsl: *const c_char,
        out: *mut ShcShader,
        _log: *mut c_char,
        _log_sz: usize,
    ) -> i32 {
        // SAFETY: the caller passes a NUL-terminated source and a writable out.
        let src = unsafe { util::cstr_bytes(glsl) };
        let mut sh = ShcShader::ZERO;
        if stage == shaderc::SHC_STAGE_VERTEX && src.windows(14).any(|w| w == b"LAYOUT_AT_LINK") {
            let has = |k: &[u8]| src.windows(k.len()).any(|w| w == k);
            let d = if has(b"BARE") {
                declared_17_bare()
            } else if has(b"INACTIVE") {
                declared_17_inactive()
            } else if has(b"TYPED") {
                declared_typed()
            } else {
                declared_17()
            };
            sh.layout_at_link = 1;
            sh.declared = d.as_ptr();
            sh.num_declared = d.len() as u8;
        } else if stage == shaderc::SHC_STAGE_VERTEX {
            /* two ordinary attributes */
            for (i, n) in ["p", "q"].iter().enumerate() {
                sh.attribs[i] = ShcAttrib {
                    location: i as u8,
                    components: 4,
                    name: util::cname::<32>(n),
                    gl_type: GL_FLOAT_VEC4 as u16,
                    ..ShcAttrib::ZERO
                };
            }
            sh.num_attribs = 2;
        }
        // SAFETY: as above.
        unsafe { *out = sh };
        0
    }

    unsafe extern "C" fn fake_relink(
        glsl: *const c_char,
        map: *const ShcAttribMap,
        _fs: *const ShcShader,
        out: *mut ShcShader,
        log: *mut c_char,
        log_sz: usize,
    ) -> i32 {
        /* the call for the fragment shader on every link: nothing to build */
        if map.is_null() {
            return 1;
        }
        // SAFETY: the caller passes a valid map, source, out and log.
        let (map, src) = unsafe { (*map, util::cstr_bytes(glsl)) };
        let mut last = LAST_MAP.lock().unwrap();
        let runs = last.map_or(0, |l| l.1) + 1;
        *last = Some((map, runs));
        if src.windows(13).any(|w| w == b"FAIL_AT_LINK_") {
            use core::fmt::Write as _;
            // SAFETY: as above.
            let mut w = unsafe { util::CStrWriter::new(log, log_sz) };
            let _ = write!(w, "VtxIn needed 65");
            return -util::EINVAL;
        }
        /* one row per active location, the first name there */
        let mut sh = ShcShader::ZERO;
        let mut n = 0;
        for d in map.b[..map.count as usize].iter().filter(|d| d.location != SHC_ATTRIB_NO_LOCATION) {
            if !sh.attribs[..n].iter().any(|a| a.location == d.location) && n < 16 {
                sh.attribs[n] = ShcAttrib { location: d.location, components: 1, name: d.name, ..ShcAttrib::ZERO };
                n += 1;
            }
        }
        sh.num_attribs = n as u8;
        // SAFETY: as above.
        unsafe { *out = sh };
        0
    }

    static FAKE_LAYOUT: shaderc::ShcBackend = shaderc::ShcBackend {
        compile: Some(fake_compile),
        link: None,
        blend_variant: None,
        compile_vs_linked: Some(fake_relink),
        lod_sensitivity: None,
        sampler_variant: None,
        vertex_variant: None,
    };

    /// Compile and link `vs` with the fake back end after `binds`; the
    /// program, its VS object, and the map the link-time compile got.
    fn link_with_layout(vs: &str, binds: &[(&str, GLuint)]) -> (GLuint, GLuint, Option<(ShcAttribMap, u32)>) {
        *LAST_MAP.lock().unwrap() = None;
        // SAFETY: TestGl serialises the tests; the back end is restored right after.
        unsafe {
            let saved = shaderc::g_shaderc;
            shaderc::g_shaderc = &FAKE_LAYOUT;
            let sh = |ty: GLenum, t: &str| {
                let s = glCreateShader(ty);
                let c = CString::new(t).unwrap();
                let p: [*const c_char; 1] = [c.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                s
            };
            let p = glCreateProgram();
            let v = sh(GL_VERTEX_SHADER, vs);
            glAttachShader(p, v);
            glAttachShader(p, sh(GL_FRAGMENT_SHADER, "void main() {}"));
            for (n, i) in binds {
                let c = CString::new(*n).unwrap();
                glBindAttribLocation(p, *i, c.as_ptr());
            }
            glLinkProgram(p);
            shaderc::g_shaderc = saved;
            (p, v, *LAST_MAP.lock().unwrap())
        }
    }

    /// max_cond_float: 17 declared floats, a_0 and a_16 on location 0, the
    /// rest bound one each. The compile reports COMPILE_STATUS true (dEQP
    /// reads vertexCompileOk: today's failure), the link hands the back end
    /// the map with the aliased pair on one location, and the program links
    /// with 16 active locations; the aliased name the record gave no row
    /// still answers glGetAttribLocation.
    #[test]
    fn a_vertex_shader_with_more_attributes_than_locations_links_with_the_bindings() {
        let gl = fresh();
        let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
        binds.push(("a_16".into(), 0));
        let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
        let (p, v, map) = link_with_layout("LAYOUT_AT_LINK", &b);
        assert_eq!(shader_iv(v, GL_COMPILE_STATUS), 1, "compiled for its reflection, laid out at link");
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        let (map, runs) = map.expect("the link-time compile ran");
        assert_eq!((map.count, runs), (17, 1));
        let loc_of = |n: &str| map.b[..17].iter().find(|d| util::name_bytes(&d.name) == n.as_bytes()).unwrap().location;
        assert_eq!((loc_of("a_0"), loc_of("a_16"), loc_of("a_15")), (0, 0, 15), "the aliased pair on one location");
        let name = CString::new("a_16").unwrap();
        // SAFETY: a NUL-terminated name.
        assert_eq!(unsafe { glGetAttribLocation(p, name.as_ptr()) }, 0);
        assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.num_attribs, 16, "one row per active location");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Unbound attributes take the lowest free locations around the bound
    /// ones; a failing link-time compile is a LINK error carrying the
    /// compiler's own log; a program with no alias and nothing deferred
    /// never reaches the link-time compile.
    #[test]
    fn the_link_time_layout_packs_unbound_attributes_and_reports_a_failed_recompile() {
        let _gl = fresh();
        /* a_3 and a_16 share 0, a_9 has 1: the other 14 fill 2..15 in order */
        let (_, _, map) = link_with_layout("LAYOUT_AT_LINK", &[("a_3", 0), ("a_16", 0), ("a_9", 1)]);
        let (map, _) = map.unwrap();
        let loc_of = |n: &str| map.b[..17].iter().find(|d| util::name_bytes(&d.name) == n.as_bytes()).unwrap().location;
        assert_eq!((loc_of("a_3"), loc_of("a_9"), loc_of("a_0"), loc_of("a_1")), (0, 1, 2, 3));
        /* 17 unaliased attributes cannot all have a location */
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK", &[]);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert_eq!(
            info_log(p),
            "link error: the vertex shader's attributes do not fit MAX_VERTEX_ATTRIBS = 16 \
             (OpenGL ES 2.0.25 section 2.10.4): no 1 free location(s) left for 'a_16'"
        );
        let mut b: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
        b.push(("a_16".into(), 3));
        let b: Vec<(&str, GLuint)> = b.iter().map(|(n, i)| (n.as_str(), *i)).collect();
        let (p, v, _) = link_with_layout("LAYOUT_AT_LINK FAIL_AT_LINK_", &b);
        assert_eq!(shader_iv(v, GL_COMPILE_STATUS), 1);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert!(info_log(p).contains("VtxIn needed 65"), "the compiler's log: {}", info_log(p));
        let (p, _, map) = link_with_layout("plain", &[]);
        assert_eq!((get_iv(p, GL_LINK_STATUS), map.is_none()), (1, true), "no alias, nothing deferred");
        let (p, _, map) = link_with_layout("plain", &[("p", 2), ("q", 2)]);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!(map.map(|m| m.1), Some(1), "two bound to one location: the layout is compiled in");
    }

    fn active_attrib(p: GLuint, i: GLuint) -> (String, GLenum, GLint, GLenum) {
        let (mut len, mut size, mut ty) = (0, 0, 0);
        let mut buf = [0 as c_char; 64];
        // SAFETY: out-params sized as glGetActiveAttrib writes them.
        unsafe { glGetActiveAttrib(p, i, buf.len() as GLsizei, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
        let name = String::from_utf8_lossy(util::name_bytes(&buf)).into_owned();
        (name, ty, size, unsafe { crate::gl::state::glGetError() })
    }

    /// max_cond_float: 17 active names over 16 locations. Every one is an
    /// active attribute (dEQP: "Active attribute a_16 wasn't returned by
    /// glGetActiveAttrib()"), at the location the link decided, though the
    /// record has one row per location.
    #[test]
    fn a_relinked_program_lists_every_active_name_though_two_share_a_location() {
        let gl = fresh();
        let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
        binds.push(("a_16".into(), 0));
        let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK", &b);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.num_attribs, 16, "one row per active location");
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 17);
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH), 5, "\"a_16\" and its NUL");
        let names: Vec<String> = (0..17).map(|i| active_attrib(p, i).0).collect();
        for i in 0..17 {
            assert!(names.contains(&std::format!("a_{i}")), "a_{i} is listed: {names:?}");
        }
        assert_eq!(active_attrib(p, 16), ("a_16".into(), GL_FLOAT, 1, GL_NO_ERROR));
        assert_eq!(active_attrib(p, 17).3, GL_INVALID_VALUE);
        assert_eq!((attrib_loc(p, "a_16"), attrib_loc(p, "a_0"), attrib_loc(p, "a_15")), (0, 0, 15));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A declared attribute the shader never reads is not active: not
    /// listed, no location, and it takes no location from the others.
    #[test]
    fn a_relinked_program_leaves_a_declared_but_unread_attribute_out() {
        let _gl = fresh();
        let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
        binds.push(("a_16".into(), 5));
        let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK INACTIVE", &b);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 16);
        assert!((0..16).all(|i| active_attrib(p, i).0 != "a_5"));
        assert_eq!((attrib_loc(p, "a_5"), attrib_loc(p, "a_16")), (-1, 5));
        /* unbound: the 16 read ones fit the 16 locations (max_inactive_*) */
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK INACTIVE", &[]);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!((attrib_loc(p, "a_4"), attrib_loc(p, "a_6"), attrib_loc(p, "a_16")), (4, 5, 15));
    }

    /// Two names of different types on one location: each is reported with
    /// its own declared type, the matrix as one attribute of size 1.
    #[test]
    fn aliased_names_keep_their_declared_types() {
        let _gl = fresh();
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK TYPED", &[("v", 3), ("m", 3)]);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
        assert_eq!(active_attrib(p, 0), ("v".into(), GL_FLOAT_VEC4, 1, GL_NO_ERROR));
        assert_eq!(active_attrib(p, 1), ("m".into(), GL_FLOAT_MAT2, 1, GL_NO_ERROR));
        assert_eq!((attrib_loc(p, "v"), attrib_loc(p, "m"), attrib_loc(p, "u")), (3, 3, -1));
    }

    /// A compile that does not describe its declared attributes (a back end
    /// from before gl_type/active): the queries answer from the rows, as
    /// before, and a relink without them does not lose an attribute.
    #[test]
    fn an_undescribed_declared_list_answers_from_the_rows() {
        let _gl = fresh();
        let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
        binds.push(("a_16".into(), 0));
        let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
        let (p, _, _) = link_with_layout("LAYOUT_AT_LINK BARE", &b);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 16, "the rows");
        assert_eq!(attrib_loc(p, "a_16"), 0, "the bindings, as before");
    }

    /// A relink with plain rows (bindings that alias, nothing deferred):
    /// the map built from the rows says what they said.
    #[test]
    fn a_map_built_from_rows_carries_their_types() {
        let _gl = fresh();
        let (p, _, map) = link_with_layout("plain", &[("p", 2), ("q", 2)]);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        let (map, _) = map.unwrap();
        assert!(map.b[..2].iter().all(|d| d.active == 1 && d.gl_type == GL_FLOAT_VEC4 as u16));
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
        assert_eq!((attrib_loc(p, "p"), attrib_loc(p, "q")), (2, 2));
    }

    fn uni(name: &str, dword_off: u16, dwords: u16, gl_type: u32, array_len: u16) -> ShcUniform {
        let mut u = ShcUniform { dword_off, dwords, gl_type: gl_type as u16, array_len, inner: 1, ..ShcUniform::ZERO };
        util::set_name(&mut u.name, name.as_bytes());
        u
    }

    fn sampler(name: &str, binding: u8) -> ShcUniform {
        let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, 1, GL_SAMPLER_2D, 1);
        u.binding = binding;
        u
    }

    /// Point a stage's reflection at a hand-built (leaked) table.
    fn set_table(stage: &mut crate::shaderc::ShcShader, table: Vec<ShcUniform>) {
        let table: &'static [ShcUniform] = Box::leak(table.into_boxed_slice());
        stage.uniforms = table.as_ptr();
        stage.num_uniforms = table.len() as u16;
    }

    /// A linked, current program whose uniform reflection is replaced by hand-built tables: the offline table has
    /// no ivec/mat2/bool uniforms and few arrays, and the setters only look at the reflection.
    fn fake_program(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> GLuint {
        fake_program_of(gl, vs, fs, false)
    }

    fn fake_program_of(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>, offline: bool) -> GLuint {
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        let c = gl.ctx();
        let p = &mut context::objects(c.group).programs[obj_index(prog)];
        if offline {
            gl.mark_stage_offline(&mut p.rvs);
            gl.mark_stage_offline(&mut p.rfs);
        }
        set_table(&mut p.rvs, vs);
        set_table(&mut p.rfs, fs);
        // SAFETY: TestGl serialises the tests; no other reference to STATE is live.
        let st = unsafe { STATE.get() };
        let mut log = [0u8; INFO_LOG_SIZE];
        let ctx = c.group as usize;
        assert_eq!(build_locations(p, &mut st.building[ctx], &mut log), 0);
        st.loc_release(ctx, obj_index(prog));
        assert!(st.loc_commit(ctx, obj_index(prog)), "the pool takes the hand-built table");
        /* the hand-built layouts reach further than the linked shaders' blocks */
        p.free_uniforms();
        // SAFETY: C heap blocks the program owns from here (freed with it).
        unsafe {
            p.vs_uniforms = util::calloc(MAX_UNIFORM_DWORDS, 4) as *mut f32;
            p.fs_uniforms = util::calloc(MAX_UNIFORM_DWORDS, 4) as *mut f32;
        }
        assert!(!p.vs_uniforms.is_null() && !p.fs_uniforms.is_null());
        (p.vs_uniform_cap, p.fs_uniform_cap) = (MAX_UNIFORM_DWORDS as u16, MAX_UNIFORM_DWORDS as u16);
        let (vb, fb) = p.blocks_mut();
        vb.fill(f32::from_bits(SENTINEL));
        fb.fill(f32::from_bits(SENTINEL));
        // SAFETY: plain GL call.
        unsafe { glUseProgram(prog) };
        prog
    }

    /// [`fake_program`] with both stages read as the offline table's: the
    /// reflection shape of `light_array_reflection` (flattened struct-array
    /// rows) is only read as that for an offline stage, which a
    /// `no-shader-table` build has none of until the stages are marked.
    fn fake_offline_program(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> GLuint {
        fake_program_of(gl, vs, fs, true)
    }

    #[test]
    fn every_es2_uniform_type_is_enumerated_and_reported_as_itself() {
        /* `dEQP-GLES2.functional.state_query.shader.program_active_uniform_types`,
         * the one survivor of the 8b5428a sweep ("got invalid value"). It
         * builds a program carrying one uniform of each ES 2.0 type and
         * compares what glGetActiveUniform reports, type for type. The two
         * opaque types are the suspects -- a sampler has no block offset, so
         * it reaches the enumeration by a different route than a float does --
         * which is what this pins. */
        let gl = fresh();
        let types: [(&str, u32, u16); 17] = [
            ("u_float", GL_FLOAT, 1),
            ("u_vec2", GL_FLOAT_VEC2, 2),
            ("u_vec3", GL_FLOAT_VEC3, 3),
            ("u_vec4", GL_FLOAT_VEC4, 4),
            ("u_int", GL_INT, 1),
            ("u_ivec2", GL_INT_VEC2, 2),
            ("u_ivec3", GL_INT_VEC3, 3),
            ("u_ivec4", GL_INT_VEC4, 4),
            ("u_bool", GL_BOOL, 1),
            ("u_bvec2", GL_BOOL_VEC2, 2),
            ("u_bvec3", GL_BOOL_VEC3, 3),
            ("u_bvec4", GL_BOOL_VEC4, 4),
            ("u_mat2", GL_FLOAT_MAT2, 4),
            ("u_mat3", GL_FLOAT_MAT3, 12),
            ("u_mat4", GL_FLOAT_MAT4, 16),
            ("u_sampler2D", GL_SAMPLER_2D, 1),
            ("u_samplerCube", GL_SAMPLER_CUBE, 1),
        ];
        let mut vs = std::vec::Vec::new();
        let mut off = 0u16;
        for (name, t, dwords) in types {
            if t == GL_SAMPLER_2D || t == GL_SAMPLER_CUBE {
                let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, 1, t, 1);
                u.binding = if t == GL_SAMPLER_2D { 0 } else { 1 };
                vs.push(u);
            } else {
                vs.push(uni(name, off, dwords, t, 1));
                off += dwords.max(4); /* vec4-strided, so nothing overlaps */
            }
        }
        let prog = fake_program(&gl, vs, std::vec![]);

        let mut count = 0 as GLint;
        // SAFETY: plain GL calls; one GLint out.
        unsafe { glGetProgramiv(prog, GL_ACTIVE_UNIFORMS, &mut count) };
        assert_eq!(count, types.len() as GLint, "every type is one active uniform");

        /* Collect what is reported, then compare as a set: the enumeration
         * order is ours to choose, the names and types are not. */
        let mut seen = std::vec::Vec::new();
        for i in 0..count {
            let (mut size, mut kind) = (0 as GLint, 0 as GLenum);
            let mut name = [0 as c_char; 64];
            // SAFETY: one GLint, one GLenum and 64 bytes of name.
            unsafe {
                glGetActiveUniform(
                    prog,
                    i as GLuint,
                    name.len() as GLsizei,
                    core::ptr::null_mut(),
                    &mut size,
                    &mut kind,
                    name.as_mut_ptr(),
                )
            };
            assert_eq!(gl.error(), GL_NO_ERROR, "index {i} of {count}");
            assert_eq!(size, 1, "none of these is an array");
            // SAFETY: the writer NUL-terminated it.
            let n = unsafe { util::cstr_bytes(name.as_ptr()) };
            seen.push((String::from_utf8(n.to_vec()).unwrap(), kind));
        }
        for (name, t, _) in types {
            let got = seen.iter().find(|(n, _)| n == name);
            let Some((_, kind)) = got else {
                panic!("{name} is missing from the enumeration: {seen:?}");
            };
            assert_eq!(*kind, t, "{name} is reported as 0x{kind:x}, not 0x{t:x}");
        }
    }

    /// The layout the setter tests run on. Offsets follow std430 as the compiler packs the block: vec3 arrays and
    /// mat3 columns are vec4-strided, everything else is tight.
    fn setter_program(gl: &TestGl) -> GLuint {
        let vs = std::vec![
            uni("f1", 0, 1, GL_FLOAT, 1),
            uni("v2", 2, 2, GL_FLOAT_VEC2, 1),
            uni("v3", 4, 3, GL_FLOAT_VEC3, 1),
            uni("v4", 8, 4, GL_FLOAT_VEC4, 1),
            uni("fa", 12, 4, GL_FLOAT, 4),
            uni("v2a", 16, 6, GL_FLOAT_VEC2, 3),
            uni("v3a", 24, 12, GL_FLOAT_VEC3, 3),
            uni("v4a", 36, 8, GL_FLOAT_VEC4, 2),
            uni("m2", 44, 4, GL_FLOAT_MAT2, 1),
            uni("m3", 48, 12, GL_FLOAT_MAT3, 1),
            uni("m4", 60, 16, GL_FLOAT_MAT4, 1),
            uni("m3a", 76, 24, GL_FLOAT_MAT3, 2),
            uni("m4a", 100, 32, GL_FLOAT_MAT4, 2),
            uni("i1", 132, 1, GL_INT, 1),
            uni("i2", 134, 2, GL_INT_VEC2, 1),
            uni("i3", 136, 3, GL_INT_VEC3, 1),
            uni("i4", 140, 4, GL_INT_VEC4, 1),
            uni("ia", 144, 3, GL_INT, 3),
            uni("i4a", 148, 8, GL_INT_VEC4, 2),
            uni("b1", 156, 1, GL_BOOL, 1),
        ];
        let fs = std::vec![
            uni("fonly", 0, 1, GL_FLOAT, 1),
            uni("v4", 20, 4, GL_FLOAT_VEC4, 1),
            sampler("tex", 3),
            sampler("tex7", 7)
        ];
        fake_program(gl, vs, fs)
    }

    fn loc(prog: GLuint, name: &str) -> GLint {
        let name = CString::new(name).unwrap();
        // SAFETY: a valid NUL-terminated name.
        unsafe { glGetUniformLocation(prog, name.as_ptr()) }
    }

    fn vs_bits(gl: &TestGl, prog: GLuint, off: usize, n: usize) -> Vec<u32> {
        gl.ctx().objs().programs[obj_index(prog)].vs_block()[off..off + n].iter().map(|f| f.to_bits()).collect()
    }

    fn fs_bits(gl: &TestGl, prog: GLuint, off: usize, n: usize) -> Vec<u32> {
        gl.ctx().objs().programs[obj_index(prog)].fs_block()[off..off + n].iter().map(|f| f.to_bits()).collect()
    }

    /// Bit patterns of floats, `None` standing for "left as it was".
    fn bits(v: &[Option<f32>]) -> Vec<u32> {
        v.iter().map(|f| f.map_or(SENTINEL, f32::to_bits)).collect()
    }

    fn fbits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|f| f.to_bits()).collect()
    }

    fn get_iv(prog: GLuint, pname: GLenum) -> GLint {
        let mut v: GLint = -12345;
        // SAFETY: v is one GLint.
        unsafe { glGetProgramiv(prog, pname, &mut v) };
        v
    }

    /// glGetShaderiv of one pname (the shader mirror of [`get_iv`]).
    fn shader_iv(sh: GLuint, pname: GLenum) -> GLint {
        let mut v: GLint = -12345;
        // SAFETY: v is one GLint.
        unsafe { shader::glGetShaderiv(sh, pname, &mut v) };
        v
    }

    fn info_log(prog: GLuint) -> String {
        let mut buf = [0x55u8; INFO_LOG_SIZE + 8];
        let mut len: GLsizei = -1;
        // SAFETY: buf holds the announced size.
        unsafe { glGetProgramInfoLog(prog, buf.len() as GLsizei, &mut len, buf.as_mut_ptr() as *mut GLchar) };
        assert_eq!(buf[len as usize], 0, "NUL right after the reported length");
        String::from_utf8(buf[..len as usize].to_vec()).unwrap()
    }

    /// Create a program with the two table shaders attached, not linked.
    fn attached(gl: &TestGl, vs: &str, fs: &str) -> (GLuint, GLuint, GLuint) {
        let v = gl.shader(GL_VERTEX_SHADER, vs);
        let f = gl.shader(GL_FRAGMENT_SHADER, fs);
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            (p, v, f)
        }
    }

    fn attrib_loc(prog: GLuint, name: &str) -> GLint {
        let name = CString::new(name).unwrap();
        // SAFETY: a valid NUL-terminated name.
        unsafe { glGetAttribLocation(prog, name.as_ptr()) }
    }

    fn bind_attrib(prog: GLuint, index: GLuint, name: &str) {
        let name = CString::new(name).unwrap();
        // SAFETY: a valid NUL-terminated name.
        unsafe { glBindAttribLocation(prog, index, name.as_ptr()) }
    }

    /* ---- layout(location) scan ---- */

    fn scan(src: &str) -> std::vec::Vec<(String, u8)> {
        let c = CString::new(src).unwrap();
        let e = ExplicitAttribs::scan(c.as_ptr());
        (0..e.count).map(|i| (String::from_utf8_lossy(e.name(i)).into_owned(), e.location[i])).collect()
    }

    #[test]
    fn scan_reads_qualified_inputs_of_an_es300_source() {
        if crate::REPORT_ES2 {
            return;
        }
        let src = "#version 300 es\n\
            // layout(location = 9) in vec4 hidden;\n\
            /* layout(location = 8) in vec4 hidden2; */\n\
            layout(location = 3) in highp vec4 a_0;\n\
            layout (location=0) in mat3 m;\n\
            layout(location = 2, component = 0) flat in ivec2 i_0;\n\
            in vec4 plain;\n\
            layout(location = 1) out vec4 not_an_input;\n";
        assert_eq!(scan(src), [("a_0".into(), 3), ("m".into(), 0), ("i_0".into(), 2)]);
    }

    #[test]
    fn scan_reads_nothing_from_other_versions() {
        let q = "layout(location = 1) in vec4 a;\n";
        assert!(scan(&format!("#version 450\n{q}")).is_empty());
        assert!(scan(&format!("#version 100\n{q}")).is_empty());
        assert!(scan(q).is_empty());
    }

    /// With the in-process preprocessor the scan reads what it keeps: the
    /// live group of a conditional, and a location a macro writes.
    #[test]
    #[cfg(feature = "shaderc-online")]
    fn scan_reads_the_preprocessed_source() {
        if crate::REPORT_ES2 {
            return;
        }
        let src = "#version 300 es\n\
            #define LOC 6\n\
            #ifdef NOT_DEFINED\n\
            layout(location = 1) in vec4 a_0;\n\
            #else\n\
            layout(location = 2) in vec4 a_0;\n\
            #endif\n\
            layout(location = LOC) in vec4 a_1;\n";
        assert_eq!(scan(src), [("a_0".into(), 2), ("a_1".into(), 6)]);
    }

    /// The fragment output check reads the live group only: one location in
    /// each alternative group passes, two in the live one fail.
    #[test]
    #[cfg(feature = "shaderc-online")]
    fn output_check_reads_the_live_group() {
        if crate::REPORT_ES2 {
            return;
        }
        let check = |outs: &str| {
            let src =
                CString::new(format!("#version 300 es\nprecision mediump float;\n{outs}\nvoid main() {{}}\n")).unwrap();
            let mut log = [0u8; INFO_LOG_SIZE];
            let r = check_fragment_output_locations(src.as_ptr(), &mut log);
            (r, String::from_utf8_lossy(log_text(&log)).into_owned())
        };
        let alternatives = "#ifdef DUAL_SOURCE_BLENDING\n\
            layout(location=0,index=0) out vec4 c;layout(location=0,index=1) out vec4 c1;\n\
            #else\n\
            layout(location=0) out vec4 c;\n\
            #endif";
        assert_eq!(check(alternatives).0, Ok(()));
        let (r, log) = check("#if 1\nlayout(location = 0) out vec4 a;\nlayout(location = 0) out vec4 b;\n#endif");
        assert_eq!(r, Err(()));
        assert_eq!(log, "link error: fragment outputs at location 0 and 0 overlap: one location, two outputs");
    }

    /* ---- pure helpers ---- */

    #[test]
    fn parse_ulong_reads_leading_digits() {
        assert_eq!(parse_ulong(b"0"), 0);
        assert_eq!(parse_ulong(b"12].x"), 12);
        assert_eq!(parse_ulong(b"007"), 7);
        assert_eq!(parse_ulong(b""), 0);
        assert_eq!(parse_ulong(b"x1"), 0);
    }

    #[test]
    fn parse_ulong_saturates_like_strtoul() {
        assert_eq!(parse_ulong(b"99999999999999999999999999999999]"), c_ulong::MAX);
    }

    #[test]
    fn float_and_int_type_classes() {
        for t in [GL_FLOAT, GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4, GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4] {
            assert!(is_float_type(t as u16) && !is_int_type(t as u16), "{t:#x}");
        }
        for t in [
            GL_INT,
            GL_INT_VEC2,
            GL_INT_VEC3,
            GL_INT_VEC4,
            GL_BOOL,
            GL_BOOL_VEC2,
            GL_BOOL_VEC3,
            GL_BOOL_VEC4,
            GL_SAMPLER_2D,
            GL_SAMPLER_CUBE,
        ] {
            assert!(is_int_type(t as u16) && !is_float_type(t as u16), "{t:#x}");
        }
        for t in [0, GL_UNSIGNED_BYTE, GL_TEXTURE_2D] {
            assert!(!is_int_type(t as u16) && !is_float_type(t as u16), "{t:#x}");
        }
    }

    #[test]
    fn store_dwords_copies_bit_patterns() {
        let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
        /* a NaN payload and an integer pattern must survive */
        store_dwords(&mut block, 3, 2, &[0xffff_ffff, 0x8000_0001]);
        assert_eq!(block[3].to_bits(), 0xffff_ffff);
        assert_eq!(block[4].to_bits(), 0x8000_0001);
        assert_eq!((block[2], block[5]), (0.0, 0.0));
    }

    #[test]
    fn store_dwords_skips_a_stage_without_the_uniform() {
        let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
        store_dwords(&mut block, -1, 1, &[1]);
        assert!(block.iter().all(|f| f.to_bits() == 0));
    }

    #[test]
    fn store_dwords_refuses_to_leave_the_block() {
        let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
        let last = MAX_UNIFORM_DWORDS as i32 - 2;
        store_dwords(&mut block, last, 2, &[1, 2]);
        assert_eq!(block[MAX_UNIFORM_DWORDS - 1].to_bits(), 2, "ending exactly at the block's end fits");
        store_dwords(&mut block, last + 1, 2, &[7, 7]);
        assert_eq!(block[MAX_UNIFORM_DWORDS - 1].to_bits(), 2, "nothing is written, not even the part that fits");
        store_dwords(&mut block, i32::MAX, 2, &[7, 7]);
    }

    #[test]
    fn element_off_keeps_absent_stages_absent() {
        assert_eq!(element_off(10, 8), 18);
        assert_eq!(element_off(0, 0), 0);
        assert_eq!(element_off(-1, 8), -1);
    }

    #[test]
    fn write_log_truncates_with_a_nul() {
        let mut log = [0x55u8; INFO_LOG_SIZE];
        write_log(&mut log, format_args!("{}", "y".repeat(400)));
        assert_eq!(log_text(&log).len(), INFO_LOG_SIZE - 1);
        write_log(&mut log, format_args!("short {}", 5));
        assert_eq!(log_text(&log), b"short 5");
    }

    /// A zeroed program/table pair for the link helpers.
    fn blank() -> (Box<GlProgram>, Box<ProgLocTable>, [u8; INFO_LOG_SIZE]) {
        // SAFETY: every field of both types is valid when all-zero (the library zero-fills them the same way).
        unsafe { (Box::new(core::mem::zeroed()), Box::new(core::mem::zeroed()), [0u8; INFO_LOG_SIZE]) }
    }

    #[test]
    fn build_locations_numbers_vs_uniforms_first_and_merges_shared_names() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![uni("a", 0, 4, GL_FLOAT_VEC4, 1), uni("shared", 4, 2, GL_FLOAT_VEC2, 1)]);
        set_table(
            &mut p.rfs,
            std::vec![uni("b", 0, 1, GL_FLOAT, 1), uni("shared", 9, 2, GL_FLOAT_VEC2, 1), sampler("s", 2)],
        );
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert_eq!(tab.count, 4);
        let got: Vec<_> = tab.u[..4]
            .iter()
            .map(|l| (util::name_bytes(&location_ref(&p, l).name).to_vec(), l.vs_off, l.fs_off, l.fs_sampler))
            .collect();
        assert_eq!(
            got,
            [
                (b"a".to_vec(), 0, -1, false),
                (b"shared".to_vec(), 4, 9, false),
                (b"b".to_vec(), -1, 0, false),
                (b"s".to_vec(), -1, -1, true),
            ]
        );
        assert_eq!(location_ref(&p, &tab.u[3]).binding, 2);
    }

    #[test]
    fn build_locations_rejects_a_uniform_with_two_types() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![uni("u_x", 0, 4, GL_FLOAT_VEC4, 1)]);
        set_table(&mut p.rfs, std::vec![uni("u_x", 0, 4, GL_INT_VEC4, 1)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
        let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
        assert!(text.contains("'u_x'") && text.contains("different types"), "{text}");
    }

    #[test]
    fn build_locations_rejects_a_uniform_with_two_sizes() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![uni("arr", 0, 4, GL_FLOAT, 4)]);
        set_table(&mut p.rfs, std::vec![uni("arr", 0, 8, GL_FLOAT, 8)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
        assert!(!log_text(&log).is_empty());
    }

    /// The table takes every uniform two full stage blocks can hold: one
    /// location per dword is the most a program can need (#7106: the byte it
    /// used to be refused Qt Quick 3D's PrincipledMaterial at 453).
    #[test]
    fn build_locations_takes_one_location_per_dword_of_both_blocks() {
        let (mut p, mut tab, mut log) = blank();
        let names = |prefix: &str, n: usize| -> Vec<ShcUniform> {
            (0..n).map(|i| uni(&std::format!("{prefix}{i}"), i as u16, 1, GL_FLOAT, 1)).collect()
        };
        set_table(&mut p.rvs, names("v", 300));
        set_table(&mut p.rfs, names("f", 453));
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert_eq!(tab.count, 753);
        assert_eq!(location_ref(&p, &tab.u[752]).dword_off, 452, "the last FS row, past index 255");

        set_table(&mut p.rvs, names("v", MAX_UNIFORM_DWORDS));
        set_table(&mut p.rfs, names("f", MAX_UNIFORM_DWORDS));
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0, "{}", Bytes(log_text(&log)));
        assert_eq!(tab.count as usize, 2 * MAX_UNIFORM_DWORDS);
    }

    #[test]
    fn build_locations_rejects_a_sampler_binding_beyond_the_sampler_count() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rfs, std::vec![sampler("ok", CAP_SAMPLERS as u8 - 1)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        set_table(&mut p.rfs, std::vec![sampler("far", CAP_SAMPLERS as u8)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
        let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
        assert!(text.contains("'far'") && text.contains(&std::format!("binding {CAP_SAMPLERS}")), "{text}");
    }

    #[test]
    fn build_locations_resets_the_sampler_units() {
        let (mut p, mut tab, mut log) = blank();
        p.fs_sampler_unit = [5; CAP_SAMPLERS];
        set_table(&mut p.rfs, std::vec![sampler("s", 0)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert_eq!(p.fs_sampler_unit, [0; CAP_SAMPLERS]);
    }

    /* ---- the uniform budget (GLSL ES 1.00 Appendix A 7; check_uniform_packing) ---- */

    /// Run the uniform budget on two hand-built stages; the log text on a
    /// refusal.
    fn packing_check(vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
        let (mut p, _, mut log) = blank();
        set_table(&mut p.rvs, vs);
        set_table(&mut p.rfs, fs);
        check_uniform_packing(&p.rvs, &p.rfs, &mut log)
            .map_err(|()| String::from_utf8(log_text(&log).to_vec()).unwrap())
    }

    /// `rows` vec4s in arrays of at most 255 elements.
    fn vec4_rows(rows: usize) -> Vec<ShcUniform> {
        (0..rows.div_ceil(255))
            .map(|k| {
                let n = (rows - k * 255).min(255);
                uni(&std::format!("v{k}"), 0, (4 * n) as u16, GL_FLOAT_VEC4, n as u16)
            })
            .collect()
    }

    const VS_ROWS: usize = context::MAX_VERTEX_UNIFORM_VECTORS;
    const FS_ROWS: usize = context::MAX_FRAGMENT_UNIFORM_VECTORS;

    fn over(stage: &str, name: &str, rows: usize) -> String {
        std::format!("link error: the {stage} shader's uniforms do not fit {name} = {rows} (Appendix A packing)")
    }

    #[test]
    fn uniforms_that_fill_each_stage_exactly_link() {
        assert_eq!(packing_check(vec4_rows(VS_ROWS), vec4_rows(FS_ROWS)), Ok(()));
    }

    #[test]
    fn one_uniform_over_the_vertex_limit_fails_the_link() {
        let mut vs = vec4_rows(VS_ROWS);
        vs.push(uni("one_more", 0, 1, GL_FLOAT, 1));
        assert_eq!(packing_check(vs, std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
    }

    #[test]
    fn one_uniform_over_the_fragment_limit_fails_the_link() {
        let mut fs = vec4_rows(FS_ROWS);
        fs.push(uni("one_more", 0, 2, GL_BOOL_VEC2, 1));
        assert_eq!(packing_check(std::vec![], fs), Err(over("fragment", "MAX_FRAGMENT_UNIFORM_VECTORS", FS_ROWS)));
    }

    /// Appendix A's mat3 rule: three columns of three rows each, the fourth
    /// column left to the floats. mat3[128] takes all 384 rows' x..z and two
    /// float arrays fill w; one float more has no cell.
    #[test]
    fn a_mat3_array_leaves_the_w_column_to_float_arrays() {
        assert_eq!(VS_ROWS, 384, "the vectors below are written for 384 rows");
        let mut vs = std::vec![
            uni("m", 0, 128 * 12, GL_FLOAT_MAT3, 128),
            uni("f", 0, 255, GL_FLOAT, 255),
            uni("g", 0, 129, GL_FLOAT, 129),
        ];
        assert_eq!(packing_check(vs.clone(), std::vec![]), Ok(()));
        vs.push(uni("h", 0, 1, GL_FLOAT, 1));
        assert_eq!(packing_check(vs, std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
    }

    /// Appendix A: "Elements of an array must be in different rows", so the
    /// last row of a grid takes four floats but not a float[4]; a table's
    /// flattened struct-array member (`s[0].f`, `inner` 1 of 4) is four
    /// variables of one element, not one array of four.
    #[test]
    fn an_array_takes_a_row_per_element_and_a_flattened_member_does_not() {
        let mut vs = vec4_rows(VS_ROWS - 1);
        vs.push(uni("f", 0, 4, GL_FLOAT, 4));
        assert_eq!(packing_check(vs.clone(), std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
        vs.pop();
        let mut member = uni("s[0].f", 0, 4, GL_FLOAT, 4);
        member.inner = 1;
        vs.push(member);
        assert_eq!(packing_check(vs, std::vec![]), Ok(()));
    }

    /// A sampler takes a texture unit, not uniform storage (counted by
    /// check_sampler_counts).
    #[test]
    fn samplers_take_no_uniform_rows() {
        let mut fs = vec4_rows(FS_ROWS);
        fs.push(samplers("s", 0, 4));
        assert_eq!(packing_check(std::vec![], fs), Ok(()));
    }

    /* ---- the sampler counts (ES 2.0.25 2.10.4, 2.10.5; check_sampler_counts) ---- */

    /// An array of `n` 2D samplers from `binding` on: `n` active samplers.
    fn samplers(name: &str, binding: u8, n: u8) -> ShcUniform {
        let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, u16::from(n), GL_SAMPLER_2D, u16::from(n));
        u.binding = binding;
        u
    }

    fn sampler_count_message(who: &str, used: usize, max: usize, cap: &str) -> String {
        std::format!("link error: {who} {used} active samplers; this implementation exposes {max} ({cap})")
    }

    /// Run the check on two hand-built stages; the log text on a refusal.
    fn sampler_check(vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
        sampler_check_against(&SAMPLER_LIMITS, vs, fs)
    }

    /// The same, against other limits.
    fn sampler_check_against(limits: &SamplerLimits, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
        let (mut p, _, mut log) = blank();
        set_table(&mut p.rvs, vs);
        set_table(&mut p.rfs, fs);
        check_sampler_counts_against(&p.rvs, &p.rfs, limits, &mut log)
            .map_err(|()| String::from_utf8(log_text(&log).to_vec()).unwrap())
    }

    /// The limits with the combined one at 16, its value before it became
    /// 32: the only way to reach the combined rule (see
    /// [`check_sampler_counts`]).
    const COMBINED_16: SamplerLimits = SamplerLimits { combined: 16, ..SAMPLER_LIMITS };

    #[test]
    fn sampler_counts_accept_each_stage_at_its_limit() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        assert_eq!(sampler_check(std::vec![samplers("v", 0, VS as u8)], std::vec![]), Ok(()));
        assert_eq!(sampler_check(std::vec![], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]), Ok(()));
        /* one sampler per row counts as one, like an array of one */
        let singles: Vec<ShcUniform> = (0..VS as u8).map(|i| sampler(&std::format!("v{i}"), i)).collect();
        assert_eq!(sampler_check(singles, std::vec![]), Ok(()));
    }

    /// Both stages at their own limits at once: 32 units on the V3D and the
    /// PowerVR and the GC7000, all within the combined limit (it was 16,
    /// and dEQP-GLES2 uniform_api's "18/20/28 combined units" cases were
    /// refused).
    #[test]
    fn sampler_counts_accept_both_stages_at_their_limits() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        const { assert!(VS + CAP_TEXTURE_UNITS <= CAP_COMBINED_TEXTURE_UNITS) };
        assert_eq!(
            sampler_check(std::vec![samplers("v", 0, VS as u8)], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]),
            Ok(())
        );
    }

    #[test]
    fn sampler_counts_refuse_a_vertex_shader_over_max_vertex_texture_image_units() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        assert_eq!(
            sampler_check(std::vec![samplers("v", 0, VS as u8 + 1)], std::vec![]),
            Err(sampler_count_message("the vertex shader uses", VS + 1, VS, "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS"))
        );
    }

    /// The GC7000 with sixteen vertex units: the link takes 9..16 vertex
    /// samplers, alone and beside sixteen fragment ones, and refuses the
    /// 17th with the limit it reports.
    #[test]
    #[cfg(feature = "gpu-vivante")]
    fn sampler_counts_take_sixteen_gc7000_vertex_samplers() {
        const V: &str = "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS";
        let results: Vec<_> = (9..=17u8).map(|n| sampler_check(std::vec![samplers("v", 0, n)], std::vec![])).collect();
        let both = sampler_check(std::vec![samplers("v", 0, 16)], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]);
        for (n, r) in (9..=16).zip(&results) {
            assert_eq!(*r, Ok(()), "{n} vertex samplers");
        }
        assert_eq!(results[8], Err(sampler_count_message("the vertex shader uses", 17, 16, V)));
        assert_eq!(both, Ok(()), "16 + 16 is within the combined 32");
    }

    #[test]
    fn sampler_counts_refuse_a_fragment_shader_over_max_texture_image_units() {
        let n = CAP_TEXTURE_UNITS + 1;
        /* two rows: the online compiler refuses more than 16 bindings in one stage, a table need not */
        let fs = std::vec![samplers("a", 0, 8), samplers("b", 8, (n - 8) as u8)];
        assert_eq!(
            sampler_check(std::vec![], fs),
            Err(sampler_count_message("the fragment shader uses", n, CAP_TEXTURE_UNITS, "GL_MAX_TEXTURE_IMAGE_UNITS"))
        );
    }

    #[test]
    fn sampler_counts_refuse_two_stages_over_max_combined_texture_image_units() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        const C: usize = COMBINED_16.combined;
        /* each stage within its own limit, the sum one over the combined one */
        let v = VS.min(C);
        let f = C + 1 - v;
        assert!(f <= CAP_TEXTURE_UNITS);
        /* at the limit; a row of zero elements would still count one (V3D: v = 16, f - 1 = 0) */
        let at_limit = if f > 1 { std::vec![samplers("f", 0, (f - 1) as u8)] } else { std::vec![] };
        assert_eq!(sampler_check_against(&COMBINED_16, std::vec![samplers("v", 0, v as u8)], at_limit), Ok(()));
        assert_eq!(
            sampler_check_against(
                &COMBINED_16,
                std::vec![samplers("v", 0, v as u8)],
                std::vec![samplers("f", 0, f as u8)]
            ),
            Err(sampler_count_message(
                "the vertex and fragment shaders use",
                C + 1,
                C,
                "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS"
            ))
        );
    }

    /// ES 2.0.25 2.10.5: a unit both stages access counts as two against the
    /// combined limit, so a sampler both stages declare and use counts once
    /// per stage.
    #[test]
    fn sampler_counts_count_a_sampler_both_stages_use_once_per_stage() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        const C: usize = COMBINED_16.combined;
        let a = VS.min(C);
        let b = (C + 1).saturating_sub(2 * a);
        let mut fs = std::vec![samplers("s", 0, a as u8)];
        if b > 0 {
            fs.push(samplers("t", a as u8, b as u8));
        }
        assert!(a + b <= C, "counted once, the program would fit: {a} + {b}");
        assert_eq!(
            sampler_check_against(&COMBINED_16, std::vec![samplers("s", 0, a as u8)], fs),
            Err(sampler_count_message(
                "the vertex and fragment shaders use",
                2 * a + b,
                C,
                "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS"
            ))
        );
    }

    /// Through glLinkProgram: the status stays false, the message is the
    /// program's info log, and no GL error is recorded (a failed link is no
    /// GL error).
    /// End to end through glLinkProgram; the shaders come from the offline
    /// table, which a `no-shader-table` build leaves out (the unit tests
    /// above cover that build through the fake reflection tables).
    #[cfg(not(feature = "no-shader-table"))]
    #[test]
    fn link_refuses_a_vertex_shader_over_max_vertex_texture_image_units() {
        use crate::backend::GLES_VS_TEX_UNITS as VS;
        let gl = fresh();
        let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        let c = gl.ctx();
        set_table(&mut c.shader(v).unwrap().compiled_shader, std::vec![samplers("v", 0, VS as u8 + 1)]);
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert_eq!(
            info_log(p),
            sampler_count_message("the vertex shader uses", VS + 1, VS, "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS")
        );
        assert_eq!(gl.error(), GL_NO_ERROR);

        set_table(&mut c.shader(v).unwrap().compiled_shader, std::vec![samplers("v", 0, VS as u8)]);
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    }

    /// A mat<N> attribute as the shader front end reflects it: N rows, one
    /// per column, every one carrying the matrix's own name and gl_type.
    fn matrix_attrib(p: &mut GlProgram, first: u8, columns: u8, name: &[u8], gl_type: u16) {
        for c in 0..columns {
            let i = (p.rvs.num_attribs + c) as usize;
            p.rvs.attribs[i].location = first + c;
            p.rvs.attribs[i].components = 4;
            p.rvs.attribs[i].gl_type = gl_type;
            util::set_name(&mut p.rvs.attribs[i].name, name);
        }
        p.rvs.num_attribs += columns;
    }

    #[test]
    fn a_matrix_attributes_columns_are_one_attribute() {
        /* GL ES 2.0 2.10.4: a mat4 attribute is ONE active attribute at the
         * first of the four locations it occupies. The reflection has four
         * rows because the front end splits the matrix so pco_shc never sees
         * a matrix input. */
        let (mut p, _, mut log) = blank();
        p.rvs.attribs[0].location = 0;
        util::set_name(&mut p.rvs.attribs[0].name, b"pos");
        p.rvs.num_attribs = 1;
        matrix_attrib(&mut p, 1, 4, b"xf", GL_FLOAT_MAT4 as u16);
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
        let whole: std::vec::Vec<usize> = (0..p.rvs.num_attribs as usize).filter(|&i| attrib_is_whole(&p, i)).collect();
        assert_eq!(whole, std::vec![0, 1], "pos and the matrix's first column, not its other three");
        assert_eq!(attrib_base_location(&p, 1), 1);
        assert_eq!((0..4).map(|c| attrib_column(&p, 1 + c)).collect::<std::vec::Vec<u8>>(), std::vec![0, 1, 2, 3]);
    }

    #[test]
    fn binding_a_matrix_attribute_moves_all_of_its_columns() {
        /* glBindAttribLocation("xf", 5) puts the mat4's columns at 5..8. The
         * columns share a name, so giving each of them the bound index would
         * make them collide with one another and fail the link. */
        let (mut p, _, mut log) = blank();
        p.rvs.attribs[0].location = 0;
        util::set_name(&mut p.rvs.attribs[0].name, b"pos");
        p.rvs.num_attribs = 1;
        matrix_attrib(&mut p, 1, 4, b"xf", GL_FLOAT_MAT4 as u16);
        util::set_name(&mut p.attrib_binds[0].name, b"xf");
        p.attrib_binds[0].index = 5;
        p.num_attrib_binds = 1;
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0, "{:?}", log_text(&log));
        assert_eq!(&p.attrib_app_index[1..5], &[5, 6, 7, 8]);
        assert_eq!(p.attrib_app_index[0], 0, "the other attribute is where it was");
    }

    #[test]
    fn binding_a_matrix_attribute_past_the_inputs_fails_the_link() {
        /* A mat4 bound to index 14 would need 14..17, and there are 16. */
        let (mut p, _, mut log) = blank();
        matrix_attrib(&mut p, 0, 4, b"xf", GL_FLOAT_MAT4 as u16);
        util::set_name(&mut p.attrib_binds[0].name, b"xf");
        p.attrib_binds[0].index = MAX_VERTEX_ATTRIBS as u8 - 2;
        p.num_attrib_binds = 1;
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), -1);
        let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
        assert!(text.contains("'xf'") && text.contains("beyond"), "{text}");
    }

    #[test]
    fn two_long_names_that_truncate_alike_are_still_two_attributes() {
        /* shc_attrib.name is 32 bytes, so these two differ only past its end
         * and read back as the same name. Grouping the columns of a matrix by
         * name alone would make the second a column of the first: one active
         * attribute instead of two, and a binding of that name would move
         * both. Only a matrix has columns, so the gl_type settles it. */
        let (mut p, _, mut log) = blank();
        let name = b"an_attribute_name_of_full_length";
        assert_eq!(name.len(), 32, "the name has to fill the field for this to bite");
        p.rvs.num_attribs = 2;
        for (i, a) in p.rvs.attribs.iter_mut().enumerate().take(2) {
            a.location = i as u8;
            a.components = 4;
            a.gl_type = GL_FLOAT_VEC4 as u16;
            util::set_name(&mut a.name, name);
        }
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
        assert_eq!(&p.attrib_app_index[..2], &[0, 1]);
        assert!(attrib_is_whole(&p, 0) && attrib_is_whole(&p, 1), "neither is a column of the other");
    }

    #[test]
    fn build_attrib_indices_defaults_to_the_glsl_location() {
        let (mut p, _, mut log) = blank();
        p.rvs.num_attribs = 2;
        p.rvs.attribs[0].location = 0;
        p.rvs.attribs[1].location = 3;
        util::set_name(&mut p.rvs.attribs[0].name, b"a");
        util::set_name(&mut p.rvs.attribs[1].name, b"b");
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
        let identity: [u8; 16] = core::array::from_fn(|i| i as u8);
        assert_eq!(p.attrib_app_index, identity);
    }

    #[test]
    fn build_attrib_indices_applies_binds_and_allows_aliasing() {
        let (mut p, _, mut log) = blank();
        p.rvs.num_attribs = 2;
        p.rvs.attribs[0].location = 0;
        p.rvs.attribs[1].location = 1;
        util::set_name(&mut p.rvs.attribs[0].name, b"a");
        util::set_name(&mut p.rvs.attribs[1].name, b"b");
        util::set_name(&mut p.attrib_binds[0].name, b"b");
        p.attrib_binds[0].index = 7;
        util::set_name(&mut p.attrib_binds[1].name, b"unused");
        p.attrib_binds[1].index = 0;
        p.num_attrib_binds = 2;
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
        assert_eq!(&p.attrib_app_index[..2], &[0, 7]);

        /* `b` onto 0, where `a` already is: aliasing, which the GL allows
         * (ES 2.0 2.10.4) and which this used to refuse. Both inputs then
         * read vertex attribute 0, and the draw path stages each separately.
         * dEQP's `bind_aliasing.cond_*` is this case. */
        p.attrib_binds[0].index = 0;
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0, "aliasing links");
        assert_eq!(&p.attrib_app_index[..2], &[0, 0], "both inputs read attribute 0");
        assert_eq!(log_text(&log), b"", "and a link that succeeds writes no error");
    }

    #[test]
    fn build_attrib_indices_accepts_location_15() {
        let (mut p, _, mut log) = blank();
        p.rvs.num_attribs = 2;
        p.rvs.attribs[0].location = 15;
        p.rvs.attribs[1].location = 0;
        util::set_name(&mut p.rvs.attribs[0].name, b"a");
        util::set_name(&mut p.rvs.attribs[1].name, b"b");
        util::set_name(&mut p.attrib_binds[0].name, b"a");
        p.attrib_binds[0].index = 3;
        p.num_attrib_binds = 1;
        assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
        assert_eq!((p.attrib_app_index[15], p.attrib_app_index[0]), (3, 0));
    }

    #[test]
    fn build_attrib_indices_rejects_locations_beyond_the_attribute_table() {
        let (mut p, _, mut log) = blank();
        p.rvs.num_attribs = 2;
        p.rvs.attribs[0].location = 16;
        p.rvs.attribs[1].location = 3;
        util::set_name(&mut p.rvs.attribs[0].name, b"a");
        util::set_name(&mut p.rvs.attribs[1].name, b"b");
        util::set_name(&mut p.attrib_binds[0].name, b"\x03"); /* what the emulated read finds for location 16 */
        p.num_attrib_binds = 1;
        assert_eq!(
            build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log),
            -1,
            "location 16 has no attribute index"
        );
        let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
        assert!(text.contains("location") && !text.contains("same index"), "{text}");
    }

    /* ---- task #46: struct and array-of-struct uniforms, from the spec side ----
     *
     * These say what GL answers for
     *
     *     struct Light { highp vec3 color; highp float atten[3]; };
     *     uniform Light u_lights[3];
     *
     * They are written from dEQP's expectations (es2fUniformApiTests.cpp,
     * `UniformCase::generateBasicUniforms`), not from the reflection the ES
     * 1.00 front end happens to produce, so that the reflection shape has to
     * meet them rather than the other way round. If that shape changes, the
     * ONE helper below changes and none of the assertions do.
     */

    /// The reflection task #46's contract describes: one flattened array per
    /// struct member, named for element zero, `array_len` counting every leaf
    /// and `inner` the stride within one outer index.
    fn light_array_reflection() -> Vec<ShcUniform> {
        /* dwords is the member's TOTAL, as the lit material's vec3[16] at 64
         * dwords shows: a vec3 element is padded to four, a float packed to
         * one. So color is 3 x 4 = 12 dwords at 0 and atten 9 x 1 = 9 at 12. */
        let mut color = uni("u_lights[0].color", 0, 12, GL_FLOAT_VEC3, 3);
        color.inner = 1;
        let mut atten = uni("u_lights[0].atten", 12, 9, GL_FLOAT, 9);
        atten.inner = 3;
        std::vec![color, atten]
    }

    /// `(name, size, type)` of every active uniform, in no particular order:
    /// GL does not fix the order, so a test that depended on it would be
    /// testing this implementation rather than the specification.
    fn active_uniforms(prog: GLuint) -> Vec<(String, GLint, GLenum)> {
        let mut out = Vec::new();
        for i in 0..get_iv(prog, GL_ACTIVE_UNIFORMS) as GLuint {
            let mut name = [0u8; 64];
            let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
            // SAFETY: name holds the announced bytes.
            unsafe {
                glGetActiveUniform(prog, i, 64, &mut len, &mut size, &mut ty, name.as_mut_ptr() as *mut GLchar);
            }
            out.push((String::from_utf8_lossy(&name[..len as usize]).into_owned(), size, ty));
        }
        out.sort();
        out
    }

    /* The three tests on `light_array_reflection` hand the GL core the
     * OFFLINE table's reflection shape (one flattened row per struct member)
     * on a program whose stages the build's back end compiled. build_locations
     * flattens only rows of an offline-compiled stage (`!shaderc::is_online`),
     * so they run on `fake_offline_program`, which marks the stages offline
     * (`TestGl::mark_stage_offline`): a `no-shader-table` build has no
     * offline stage of its own. The online shape of the same dEQP contract
     * is pinned by
     * `nested_struct_array_uniforms_reach_the_shader_as_deqp_sets_them`. */
    #[test]
    fn get_active_uniform_enumerates_one_entry_per_struct_array_element() {
        /* dEQP recurses per outer index for an array of structs and collapses
         * to a single "name[0]" entry ONLY where the element type is basic.
         * So `u_lights[3]` of a struct is six active uniforms, not two, and
         * `atten` reports the size of the INNER array (3), not of the nine
         * leaves the reflection flattens it into. */
        let gl = fresh();
        let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);
        let want: Vec<(String, GLint, GLenum)> = std::vec![
            ("u_lights[0].atten[0]".into(), 3, GL_FLOAT),
            ("u_lights[0].color".into(), 1, GL_FLOAT_VEC3),
            ("u_lights[1].atten[0]".into(), 3, GL_FLOAT),
            ("u_lights[1].color".into(), 1, GL_FLOAT_VEC3),
            ("u_lights[2].atten[0]".into(), 3, GL_FLOAT),
            ("u_lights[2].color".into(), 1, GL_FLOAT_VEC3),
        ];
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 6);
        assert_eq!(active_uniforms(p), want);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn active_uniform_max_length_spans_the_indexed_struct_names() {
        /* the longest is "u_lights[0].atten[0]", 20 characters, and GL counts
         * the NUL */
        let gl = fresh();
        let p = fake_program(&gl, light_array_reflection(), std::vec![]);
        let longest = active_uniforms(p).iter().map(|(n, _, _)| n.len()).max().unwrap();
        assert_eq!(longest, 20);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH), 21);
    }

    /// ES 3.0 section 2.12.6: a name with the reserved prefix `gl_` has no
    /// location, even when the program carries a row of that name (the
    /// online compiler's gl_DepthRange rows, which the GL core fills).
    ///
    /// Revert check: drop the prefix test in glGetUniformLocation and the
    /// row answers a location.
    #[test]
    fn a_gl_prefixed_name_has_no_location() {
        let gl = fresh();
        let p = fake_program(
            &gl,
            std::vec![],
            std::vec![uni("k", 0, 1, GL_FLOAT, 1), uni("gl_DepthRange.near", 1, 1, GL_FLOAT, 1)],
        );
        assert!(loc(p, "k") >= 0);
        assert_eq!(loc(p, "gl_DepthRange.near"), -1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn struct_array_uniform_locations_follow_the_gl_naming_rules() {
        let gl = fresh();
        let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);

        /* every element of the struct array has its own location */
        let l0 = loc(p, "u_lights[0].color");
        let l1 = loc(p, "u_lights[1].color");
        let l2 = loc(p, "u_lights[2].color");
        assert!(l0 >= 0 && l1 >= 0 && l2 >= 0, "{l0} {l1} {l2}");
        assert!(l0 != l1 && l1 != l2 && l0 != l2, "each element is its own uniform");

        /* ... and so does every element of a member's own array */
        assert!(loc(p, "u_lights[2].atten[1]") >= 0);
        assert_ne!(loc(p, "u_lights[2].atten[1]"), loc(p, "u_lights[2].atten[0]"));

        /* "[0]" of an array names the array itself (GL ES 2.0 2.10.4) */
        assert_eq!(loc(p, "u_lights[0].atten[0]"), loc(p, "u_lights[0].atten"));

        /* the struct array itself is not an active uniform, with or without
         * an index: only its leaves are */
        assert_eq!(loc(p, "u_lights"), -1, "the array of structs is not a uniform");
        assert_eq!(loc(p, "u_lights[0]"), -1, "nor is one of its structs");
        assert_eq!(loc(p, "u_lights[3].color"), -1, "past the end");
        assert_eq!(loc(p, "u_lights[0].atten[3]"), -1, "past the inner array");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn a_write_to_a_struct_members_array_stops_at_that_array() {
        /* GL ES 2.0 2.10.4: a count that runs past the end of the array is
         * clamped to the elements that remain -- and the array that bounds it
         * is `atten`'s own three, not the nine leaves the flattening makes of
         * it, so light 0's write must not spill into light 1's. */
        let gl = fresh();
        let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);
        let v = [7.0f32; 8];
        // SAFETY: v holds the eight elements announced.
        unsafe { glUniform1fv(loc(p, "u_lights[0].atten[1]"), 8, v.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);

        let block = vs_bits(&gl, p, 12, 9);
        assert_eq!(&block[1..3], &[7.0f32.to_bits(); 2], "atten[1] and atten[2] of light 0");
        assert_eq!(block[0], SENTINEL, "atten[0] was not in the range");
        assert_eq!(&block[3..9], &[SENTINEL; 6], "lights 1 and 2 are untouched");
    }

    /* ---- program objects: create / delete / is ---- */

    #[test]
    fn create_program_returns_distinct_nonzero_handles() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let (a, b) = (glCreateProgram(), glCreateProgram());
            assert!(a != 0 && b != 0 && a != b);
            assert_eq!(glIsProgram(a), GL_TRUE_B);
            assert_eq!(glIsProgram(0), GL_FALSE_B);
            assert_eq!(glIsProgram(b + 1), GL_FALSE_B);
            assert_eq!(glIsProgram(MAX_PROGRAMS as GLuint), GL_FALSE_B);
            assert_eq!(glIsProgram(GLuint::MAX), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn new_program_state() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
        assert_eq!(get_iv(p, GL_DELETE_STATUS), 0);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 0);
        assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
        assert_eq!(info_log(p), "");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn create_program_out_of_handles_is_out_of_memory() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let handles: Vec<GLuint> = (1..MAX_PROGRAMS).map(|_| glCreateProgram()).collect();
            assert!(handles.iter().all(|h| *h != 0));
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(glCreateProgram(), 0);
            assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
            glDeleteProgram(handles[5]);
            assert_eq!(glCreateProgram(), handles[5]);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn create_program_without_a_current_context_returns_zero() {
        let gl = fresh();
        // SAFETY: the context is made current again before any other GL call.
        unsafe {
            context::gl_context_set_current(core::ptr::null_mut());
            let p = glCreateProgram();
            context::gl_context_set_current(gl.ctx());
            assert_eq!(p, 0);
        }
    }

    #[test]
    fn delete_program_zero_is_ignored_and_unknown_is_invalid_value() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteProgram(0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDeleteProgram(3);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glDeleteProgram(GLuint::MAX);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            let p = glCreateProgram();
            glDeleteProgram(p);
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(glIsProgram(p), GL_FALSE_B);
            glDeleteProgram(p);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    #[test]
    fn deleted_program_handle_is_reused_with_clean_state() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
        bind_attrib(p, 4, "a_color");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p); /* fails: v_uv is not written */
            assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
            glDeleteProgram(p);
            assert_eq!(glCreateProgram(), p);
        }
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
        assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn delete_of_the_current_program_leaves_no_dangling_binding() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glDeleteProgram(p);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let c = gl.ctx();
            let cur = c.cur_program;
            assert!(cur == 0 || c.objs().programs[obj_index(cur)].used);
            glUseProgram(0);
            assert_eq!(glIsProgram(p), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn delete_of_the_current_program_is_deferred() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glDeleteProgram(p);
            assert_eq!(glIsProgram(p), GL_TRUE_B);
            assert_eq!(get_iv(p, GL_DELETE_STATUS), 1);
            glUniform4f(loc(p, "u_color"), 1.0, 2.0, 3.0, 4.0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glUseProgram(0);
            assert_eq!(glIsProgram(p), GL_FALSE_B);
        }
    }

    #[test]
    fn delete_program_releases_its_gpu_allocations() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "uniform_color.frag");
        let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        // SAFETY: plain GL calls; the client vertex array outlives the draw.
        unsafe {
            use crate::gl::{draw::glDrawArrays, vertex::*};
            glUseProgram(p);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let program_heap: Vec<u64> = gl
            .mem_events()
            .iter()
            .filter_map(|e| match e {
                MemEvent::Alloc { heap, gpu, .. } if *heap != crate::testutil::HEAP_DATA => Some(*gpu),
                _ => None,
            })
            .collect();
        assert!(!program_heap.is_empty(), "the draw uploaded the program's USC");
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteProgram(p);
            glUseProgram(0); /* the current program goes when it stops being current */
        }
        let freed: Vec<u64> = gl
            .mem_events()
            .iter()
            .filter_map(|e| match e {
                MemEvent::Free { gpu } => Some(*gpu),
                _ => None,
            })
            .collect();
        for gpu in program_heap {
            assert!(freed.contains(&gpu), "USC allocation {gpu:#x} is freed with the program");
        }
    }

    /* ---- attach / detach ---- */

    #[test]
    fn attach_and_detach_track_the_attached_shaders() {
        let gl = fresh();
        let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 2);
        // SAFETY: plain GL calls.
        unsafe {
            glDetachShader(p, v);
            assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
            glDetachShader(p, f);
            assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
            glAttachShader(p, f);
            assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn attach_needs_no_compiled_shader() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            let s = glCreateShader(GL_VERTEX_SHADER);
            glAttachShader(p, s);
            assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn attach_twice_or_a_second_shader_of_a_stage_is_invalid_operation() {
        let gl = fresh();
        let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        let v2 = gl.shader(GL_VERTEX_SHADER, "uv.vert");
        // SAFETY: plain GL calls.
        unsafe {
            glAttachShader(p, v);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "already attached");
            glAttachShader(p, v2);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "GL ES: one shader per stage");
            glAttachShader(p, f);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        let c = gl.ctx();
        assert_eq!((c.objs().programs[obj_index(p)].vs, c.objs().programs[obj_index(p)].fs), (v, f));
    }

    #[test]
    fn a_shader_can_be_attached_to_several_programs() {
        let gl = fresh();
        let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            let q = glCreateProgram();
            glAttachShader(q, v);
            assert_eq!(get_iv(q, GL_ATTACHED_SHADERS), 1);
        }
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn attach_and_detach_reject_unknown_names() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            let s = glCreateShader(GL_VERTEX_SHADER);
            glAttachShader(p, 99);
            assert_ne!(gl.error(), GL_NO_ERROR);
            glAttachShader(40, s);
            assert_ne!(gl.error(), GL_NO_ERROR);
            glDetachShader(40, s);
            assert_ne!(gl.error(), GL_NO_ERROR);
            assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
        }
    }

    #[test]
    fn detach_of_a_shader_that_is_not_attached_is_invalid_operation() {
        let gl = fresh();
        let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        let other = gl.shader(GL_VERTEX_SHADER, "uv.vert");
        // SAFETY: plain GL calls.
        unsafe {
            glDetachShader(p, other);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glDetachShader(p, v);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDetachShader(p, v);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "already detached");
        }
    }

    #[test]
    fn detach_of_shader_zero_is_an_error() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glDetachShader(p, 0);
        }
        assert_ne!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn detach_keeps_a_linked_program_linked() {
        let gl = fresh();
        let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            glDetachShader(p, v);
            glDetachShader(p, f);
        }
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "the executable is independent of the attachments");
        assert_eq!(loc(p, "u_color"), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_attached_shaders_lists_vs_then_fs() {
        let gl = fresh();
        let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: the output arrays hold maxCount handles.
        unsafe {
            let mut out = [0xffu32; 4];
            let mut n: GLsizei = -1;
            glGetAttachedShaders(p, 4, &mut n, out.as_mut_ptr());
            assert_eq!((n, out), (2, [v, f, 0xff, 0xff]));

            let mut out = [0xffu32; 4];
            glGetAttachedShaders(p, 1, &mut n, out.as_mut_ptr());
            assert_eq!((n, out), (1, [v, 0xff, 0xff, 0xff]), "maxCount limits what is written");

            glGetAttachedShaders(p, 0, &mut n, out.as_mut_ptr());
            assert_eq!(n, 0);

            glDetachShader(p, v);
            let mut out = [0xffu32; 4];
            glGetAttachedShaders(p, 4, &mut n, out.as_mut_ptr());
            assert_eq!((n, out), (1, [f, 0xff, 0xff, 0xff]));

            /* a null count is fine */
            glGetAttachedShaders(p, 4, core::ptr::null_mut(), out.as_mut_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    #[test]
    fn get_attached_shaders_errors() {
        let gl = fresh();
        // SAFETY: nothing may be written on error.
        unsafe {
            let p = glCreateProgram();
            let mut out = [0xffu32; 2];
            let mut n: GLsizei = -1;
            glGetAttachedShaders(p, -1, &mut n, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetAttachedShaders(p + 1, 2, &mut n, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            assert_eq!((n, out), (-1, [0xff; 2]));
        }
    }

    /* ---- link ---- */

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn link_success_sets_status_and_an_empty_log() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "main.vert", "fill_color.frag");
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        /* GL: the link does not validate. GL_VALIDATE_STATUS is what the last
         * glValidateProgram decided, and there has not been one. */
        assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
        assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2);
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn link_without_both_compiled_stages_fails_with_a_log() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glLinkProgram(p);
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "nothing attached");
            let log = info_log(p);
            assert!(log.contains("vertex and fragment shaders must be attached and compiled"), "{log}");
            assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), log.len() as GLint + 1);

            glAttachShader(p, gl.shader(GL_VERTEX_SHADER, "passthrough.vert"));
            glLinkProgram(p);
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "no fragment shader");

            let f = glCreateShader(GL_FRAGMENT_SHADER);
            /* not GLSL: the offline table lacks it and the online compiler
             * refuses it, so no back end gives a linkable fragment stage */
            let strings = [c"void main() { not glsl }".as_ptr()];
            glShaderSource(f, 1, strings.as_ptr(), core::ptr::null());
            glCompileShader(f);
            glAttachShader(p, f);
            glLinkProgram(p);
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "fragment shader failed to compile");
            assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "a link failure is not a GL error");
    }

    #[test]
    fn link_fails_when_the_vs_does_not_write_an_fs_varying() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        /* the vertex shader does not declare v_uv at all; each back end says
         * so in its own words (the online one: src/shaderc/online/v3d_abi.rs,
         * backend.rs `a_varying_the_vertex_shader_never_declares_is_not_declared`) */
        let want = if cfg!(feature = "no-shader-table") {
            "fragment varying 'v_uv' is not declared in the vertex shader"
        } else {
            "'v_uv' is not written by the vertex shader"
        };
        let log = info_log(p);
        assert!(log.contains(want), "{log}");
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
        assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- refusals on the console (refusal.rs, #25312) ---------------------
     *
     * A back end that cannot build a valid shader or program answers with an
     * errno other than -EINVAL; its info log need not say "refused". The
     * fake back end below answers by a word in the source. */

    /// The link the fake back end gives: 0, a refusal or a link error.
    static FAKE_LINK_RC: AtomicI32 = AtomicI32::new(0);
    const FAKE_LINK_REFUSAL: &str =
        "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('f')";
    const FAKE_LINK_ERROR: &str = "online shaderc: fragment varying 'f' is not written by the vertex shader";
    const FAKE_COMPILE_REFUSAL: &str =
        "online shaderc: cannot compile this fragment shader yet: a widget\nis not implemented";
    const FAKE_COMPILE_ERROR: &str = "0:1: 'widget' : syntax error";

    unsafe extern "C" fn fake_refusing_compile(
        _stage: u32,
        glsl: *const c_char,
        out: *mut ShcShader,
        log: *mut c_char,
        log_sz: usize,
    ) -> i32 {
        use core::fmt::Write as _;
        // SAFETY: the caller passes a NUL-terminated source, a writable out and log.
        let (src, mut w) = unsafe { (util::cstr_bytes(glsl), util::CStrWriter::new(log, log_sz)) };
        let has = |k: &[u8]| src.windows(k.len()).any(|x| x == k);
        if has(b"REFUSE") {
            let _ = w.write_str(FAKE_COMPILE_REFUSAL);
            return -util::ENOTSUP;
        }
        if has(b"WRONG") {
            let _ = w.write_str(FAKE_COMPILE_ERROR);
            return -util::EINVAL;
        }
        // SAFETY: as above.
        unsafe { *out = ShcShader::ZERO };
        0
    }

    unsafe extern "C" fn fake_refusing_link(
        _vs: *const ShcShader,
        _fs: *mut ShcShader,
        log: *mut c_char,
        log_sz: usize,
    ) -> i32 {
        use core::fmt::Write as _;
        let rc = FAKE_LINK_RC.load(Ordering::Relaxed);
        // SAFETY: the caller passes a log of log_sz bytes.
        let mut w = unsafe { util::CStrWriter::new(log, log_sz) };
        if rc == -util::ENOTSUP {
            let _ = w.write_str(FAKE_LINK_REFUSAL);
        } else if rc != 0 {
            let _ = w.write_str(FAKE_LINK_ERROR);
        }
        rc
    }

    static FAKE_REFUSING: shaderc::ShcBackend = shaderc::ShcBackend {
        compile: Some(fake_refusing_compile),
        link: Some(fake_refusing_link),
        blend_variant: None,
        compile_vs_linked: None,
        lod_sensitivity: None,
        sampler_variant: None,
        vertex_variant: None,
    };

    /// Runs `f` with the fake refusing back end in place.
    fn with_refusing_backend<R>(f: impl FnOnce() -> R) -> R {
        struct Restore(*const shaderc::ShcBackend);
        impl Drop for Restore {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { shaderc::g_shaderc = self.0 };
            }
        }
        // SAFETY: TestGl serialises the tests; Restore puts the back end back.
        let _r = Restore(unsafe { shaderc::g_shaderc });
        // SAFETY: as above; a static table.
        unsafe { shaderc::g_shaderc = &FAKE_REFUSING };
        f()
    }

    fn fake_shader(ty: GLenum, src: &str) -> GLuint {
        // SAFETY: plain GL calls; a NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let c = CString::new(src).unwrap();
            let p: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        }
    }

    /// A refused compile prints one `yakogl-refusal: compile` line, its
    /// fields before the info log, a newline in the log as `\n`; the same
    /// text compiled again (the remembered failure) prints the same line. A
    /// compile error keeps its `glCompileShader(N):` line.
    #[test]
    fn a_refused_compile_prints_the_refusal_line_and_an_error_its_own() {
        let gl = fresh();
        with_refusing_backend(|| {
            let _ = gl.logs();
            const SRC: &str = "void main() { REFUSE; }";
            let s = fake_shader(GL_FRAGMENT_SHADER, SRC);
            assert_eq!(shader_iv(s, GL_COMPILE_STATUS), 0);
            let want = std::format!(
                "yakogl-refusal: compile errno=-{} shader={s} stage=fragment bytes={}: {}",
                util::ENOTSUP,
                SRC.len(),
                FAKE_COMPILE_REFUSAL.replace('\n', "\\n")
            );
            assert_eq!(gl.logs(), std::vec![refusal::FORM_LINE.to_string(), want.clone()], "the form line first");
            // SAFETY: plain GL call.
            unsafe { glCompileShader(s) };
            assert_eq!(gl.logs(), std::vec![want], "the remembered failure is told the same way");
            let e = fake_shader(GL_VERTEX_SHADER, "WRONG");
            assert_eq!(
                gl.logs(),
                std::vec![std::format!("glCompileShader({e}): {FAKE_COMPILE_ERROR} [vertex stage, 5 bytes]")]
            );
        });
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// The link refusal of #25312, whose text has no word "refused": one
    /// `yakogl-refusal: link` line with the back end's errno; a link error
    /// of the back end (-EINVAL) keeps its `glLinkProgram(N):` line.
    #[test]
    fn a_refused_link_prints_the_refusal_line_and_a_link_error_its_own() {
        let gl = fresh();
        with_refusing_backend(|| {
            let v = fake_shader(GL_VERTEX_SHADER, "void main() {}");
            let f = fake_shader(GL_FRAGMENT_SHADER, "void main() {}");
            // SAFETY: plain GL calls.
            let p = unsafe {
                let p = glCreateProgram();
                glAttachShader(p, v);
                glAttachShader(p, f);
                p
            };
            for (rc, want) in [
                (
                    -util::ENOTSUP,
                    std::vec![
                        refusal::FORM_LINE.to_string(),
                        std::format!("yakogl-refusal: link errno=-{} program={p}: {FAKE_LINK_REFUSAL}", util::ENOTSUP),
                    ],
                ),
                (-util::EINVAL, std::vec![std::format!("glLinkProgram({p}): {FAKE_LINK_ERROR}")]),
            ] {
                FAKE_LINK_RC.store(rc, Ordering::Relaxed);
                let _ = gl.logs();
                // SAFETY: plain GL call.
                unsafe { glLinkProgram(p) };
                assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
                assert_eq!(gl.logs(), want);
            }
            FAKE_LINK_RC.store(0, Ordering::Relaxed);
            let _ = gl.logs();
            // SAFETY: plain GL call.
            unsafe { glLinkProgram(p) };
            assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
            assert_eq!(gl.logs(), Vec::<String>::new(), "a link that works prints nothing");
        });
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A link that fails says why on the console, once: the line is the
    /// program's info log, as glCompileShader's is the shader's. A link
    /// that works prints nothing, and a call that is a GL error only the
    /// error's own line.
    #[test]
    fn a_failed_link_prints_its_info_log_on_the_console() {
        let gl = fresh();
        /* nothing attached */
        // SAFETY: plain GL call.
        let empty = unsafe { glCreateProgram() };
        /* the vertex shader does not write the fragment shader's varying */
        let (unpaired, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
        let (good, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        let _ = gl.logs();
        for (i, p) in [empty, unpaired].into_iter().enumerate() {
            // SAFETY: plain GL call.
            unsafe { glLinkProgram(p) };
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
            let mut lines = gl.logs();
            /* the run's first link line comes after the refusal form line */
            if i == 0 {
                assert_eq!(lines.first().map(String::as_str), Some(refusal::FORM_LINE), "{lines:?}");
                lines.remove(0);
            }
            let [line] = lines.as_slice() else {
                panic!("one line for program {p}: {lines:?}");
            };
            let said = line.strip_prefix(&format!("glLinkProgram({p}): ")).unwrap_or_else(|| panic!("{line}"));
            let log = info_log(p);
            /* a line holds OSAL_LOG_LINE_MAX - 1 bytes: a longer log is cut there */
            assert!(!said.is_empty() && log.starts_with(said), "{line} / {log}");
            assert!(said == log || line.len() == crate::osal::OSAL_LOG_LINE_MAX - 1, "{line} / {log}");
        }
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(good) };
        assert_eq!(get_iv(good, GL_LINK_STATUS), 1);
        assert_eq!(gl.logs(), Vec::<String>::new());
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(good + 100) };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(gl.logs(), ["GL error 0x501 in glLinkProgram"]);
    }

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn link_patches_the_fs_inputs_to_the_vs_outputs_by_name() {
        let gl = fresh();
        let p = gl.program("xlink.vert", "xlink.frag");
        let c = gl.ctx();
        let pr = &c.objs_ref().programs[obj_index(p)];
        for fin in &pr.rfs.varyings[..pr.rfs.num_varyings as usize] {
            let out = pr.rvs.varyings[..pr.rvs.num_varyings as usize]
                .iter()
                .find(|o| util::name_bytes(&o.name) == util::name_bytes(&fin.name))
                .unwrap();
            assert_eq!(fin.vtxout_off, out.vtxout_off);
        }
    }

    #[test]
    fn link_snapshots_the_shaders_so_later_source_changes_do_not_matter() {
        let gl = fresh();
        let (p, _, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            let strings = [c"garbage".as_ptr()];
            glShaderSource(f, 1, strings.as_ptr(), core::ptr::null());
            glCompileShader(f);
        }
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!(loc(p, "u_color"), 0);
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "the relink sees the broken shader");
    }

    #[test]
    fn link_of_an_unknown_program_is_an_error() {
        let gl = fresh();
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(7) };
        assert_ne!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn relink_resets_uniform_values_and_sampler_units() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "uv.vert", "texture2.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            glUseProgram(p);
            glUniform1i(loc(p, "u_tex1"), 5);
            assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[1], 5);
            glLinkProgram(p);
        }
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit, [0; CAP_SAMPLERS]);

        let (q, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(q);
            glUseProgram(q);
            glUniform4f(loc(q, "u_color"), 1.0, 2.0, 3.0, 4.0);
            assert_eq!(fs_bits(&gl, q, 0, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
            glLinkProgram(q);
        }
        assert_eq!(fs_bits(&gl, q, 0, 4), [0; 4], "GL: a successful link initialises every uniform to 0");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn failed_relink_invalidates_the_locations() {
        let gl = fresh();
        let (p, _, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            glUseProgram(p);
            let l = loc(p, "u_color");
            assert_eq!(l, 0);
            glDetachShader(p, f);
            glLinkProgram(p);
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
            assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
            assert_eq!(gl.error(), GL_NO_ERROR);

            assert_eq!(loc(p, "u_color"), -1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "glGetUniformLocation on an unlinked program");
            glUniform4f(l, 1.0, 1.0, 1.0, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "the old location is dead");
            let mut out = [0f32; 4];
            glGetUniformfv(p, l, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn relink_with_other_shaders_renumbers_the_locations() {
        let gl = fresh();
        let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            assert_eq!(loc(p, "u_color"), 0);
            glDetachShader(p, v);
            glAttachShader(p, gl.shader(GL_VERTEX_SHADER, "mvp.vert"));
            glLinkProgram(p);
        }
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!(loc(p, "u_mvp"), 0, "vertex-stage uniforms come first");
        assert_eq!(loc(p, "u_color"), 1);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn uniform_after_handle_reuse_is_not_mistaken_for_a_sampler() {
        let gl = fresh();
        let textured = gl.program("uv.vert", "texture.frag"); /* u_tex: location 0, a sampler */
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteProgram(textured);
            let colored = gl.program("passthrough.vert", "uniform_color.frag");
            assert_eq!(colored, textured, "the handle is reused");
            glUseProgram(colored);
            glUniform4f(loc(colored, "u_color"), 0.25, 0.5, 0.75, 1.0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(fs_bits(&gl, colored, 0, 4), fbits(&[0.25, 0.5, 0.75, 1.0]));
        }
    }

    #[test]
    fn build_locations_clears_the_sampler_flag_of_a_reused_slot() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rfs, std::vec![sampler("s", 0)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert!(tab.u[0].fs_sampler);
        set_table(&mut p.rfs, std::vec![uni("f", 0, 1, GL_FLOAT, 1)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert!(!tab.u[0].fs_sampler);
    }

    /* ---- glUseProgram ---- */

    #[test]
    fn use_program_selects_the_target_of_the_uniform_setters() {
        let gl = fresh();
        let a = gl.program("passthrough.vert", "uniform_color.frag");
        let b = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(a);
            assert_eq!(gl.ctx().cur_program, a);
            glUniform4f(0, 1.0, 2.0, 3.0, 4.0);
            glUseProgram(b);
            glUniform4f(0, 5.0, 6.0, 7.0, 8.0);
            glUseProgram(0);
            assert_eq!(gl.ctx().cur_program, 0);
        }
        assert_eq!(fs_bits(&gl, a, 0, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
        assert_eq!(fs_bits(&gl, b, 0, 4), fbits(&[5.0, 6.0, 7.0, 8.0]));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn use_program_of_an_unknown_name_is_an_error_and_keeps_the_binding() {
        let gl = fresh();
        let a = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(a);
            glUseProgram(a + 1);
            assert_ne!(gl.error(), GL_NO_ERROR);
            glUseProgram(GLuint::MAX);
            assert_ne!(gl.error(), GL_NO_ERROR);
        }
        assert_eq!(gl.ctx().cur_program, a);
    }

    #[test]
    fn use_program_rejects_an_unlinked_program() {
        let gl = fresh();
        let a = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(a);
            let unlinked = glCreateProgram();
            glUseProgram(unlinked);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(gl.ctx().cur_program, a);
    }

    #[test]
    fn uniform_setter_on_an_unlinked_current_program_is_invalid_operation() {
        /* whether or not glUseProgram accepts it, nothing can be set on a program without an executable */
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let unlinked = glCreateProgram();
            glUseProgram(unlinked);
            let _ = gl.error();
            glUniform1f(0, 1.0);
        }
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn program_entry_points_raise_invalid_value_for_unknown_names() {
        let gl = fresh();
        let mut iv: GLint = 0;
        let mut buf = [0u8; 8];
        // SAFETY: plain GL calls; nothing is written for an unknown program.
        unsafe {
            let s = glCreateShader(GL_VERTEX_SHADER);
            glUseProgram(9);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glLinkProgram(9);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glAttachShader(9, s);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetProgramiv(9, GL_LINK_STATUS, &mut iv);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetProgramInfoLog(9, 8, core::ptr::null_mut(), buf.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetUniformLocation(9, c"x".as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetAttribLocation(9, c"x".as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glBindAttribLocation(9, 0, c"x".as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /* ---- uniform locations ---- */

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn locations_number_vs_uniforms_first_then_fs_only_names() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        /* main.vert: viewSize; fill_color.frag: frag[14], viewSize */
        assert_eq!(loc(p, "viewSize"), 0);
        assert_eq!(loc(p, "frag"), 1);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2, "a name in both stages is one uniform");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn location_of_array_element_zero_is_the_arrays_location() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        assert_eq!(loc(p, "frag[0]"), loc(p, "frag"));
        /* a non-array may not be addressed as [0]... but the offline reflection cannot tell; only pin arrays */
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn location_of_an_inactive_or_malformed_name_is_minus_one_without_error() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        for name in ["", "nope", "fra", "frag2", "frag[", "frag[x]", "frag[0", "[0]", "[0].x", "frag[14]", "frag[-1]"] {
            assert_eq!(loc(p, name), -1, "{name:?}");
        }
        // SAFETY: a null name is tolerated.
        assert_eq!(unsafe { glGetUniformLocation(p, core::ptr::null()) }, -1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn location_lookup_survives_an_over_long_name() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let long = std::format!("{}[3].{}", "a".repeat(40), "b".repeat(200));
        assert_eq!(loc(p, &long), -1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn location_on_an_unlinked_program_is_invalid_operation() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        assert_eq!(loc(p, "u_color"), -1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn location_of_a_plain_array_element() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let l = loc(p, "frag[3]");
        assert_ne!(l, -1);
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glUniform4f(l, 1.0, 2.0, 3.0, 4.0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 12, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
    }

    /* ---- array-of-structs members (flattened per member by the offline table) ---- */

    /// An offline table's rows for arrays of structs, as Mesa lays them out
    /// (pco's rows for such a shader): one row per member, flattened over the
    /// elements, member after member. The fragment stage:
    /// u_spots.spot[0].position vec3[16] @0 (64 dwords), .direction vec3[16]
    /// @64, .coneAngle float[16] @128, .pcfSamples int[16] @144, u_spots.count
    /// @160, u_suns.sun[0].matrices mat4[16] @164 with inner 4 (4 lights x 4
    /// matrices), .direction vec3[4] @420, .shadowBias float[4] @436,
    /// .dimensionsInverted vec4[4] @440, u_suns.count @456. The vertex stage:
    /// u_xf.mvp and u_xf.model mat4 @0 and @16, u_xf.normalMatrix mat3 @32.
    fn lit_program(gl: &TestGl) -> GLuint {
        let flat = |name: &str, off: u16, dwords: u16, ty: u32, len: u16, inner: u8| {
            let mut u = uni(name, off, dwords, ty, len);
            u.inner = inner;
            u
        };
        let vs = std::vec![
            uni("u_xf.mvp", 0, 16, GL_FLOAT_MAT4, 1),
            uni("u_xf.model", 16, 16, GL_FLOAT_MAT4, 1),
            uni("u_xf.normalMatrix", 32, 12, GL_FLOAT_MAT3, 1),
        ];
        let fs = std::vec![
            flat("u_spots.spot[0].position", 0, 64, GL_FLOAT_VEC3, 16, 1),
            flat("u_spots.spot[0].direction", 64, 64, GL_FLOAT_VEC3, 16, 1),
            flat("u_spots.spot[0].coneAngle", 128, 16, GL_FLOAT, 16, 1),
            flat("u_spots.spot[0].pcfSamples", 144, 16, GL_INT, 16, 1),
            uni("u_spots.count", 160, 1, GL_INT, 1),
            flat("u_suns.sun[0].matrices", 164, 256, GL_FLOAT_MAT4, 16, 4),
            flat("u_suns.sun[0].direction", 420, 16, GL_FLOAT_VEC3, 4, 1),
            flat("u_suns.sun[0].shadowBias", 436, 4, GL_FLOAT, 4, 1),
            flat("u_suns.sun[0].dimensionsInverted", 440, 16, GL_FLOAT_VEC4, 4, 1),
            uni("u_suns.count", 456, 1, GL_INT, 1),
        ];
        fake_program_of(gl, vs, fs, true)
    }

    #[test]
    fn struct_array_member_location_carries_the_element_in_the_upper_bits() {
        let gl = fresh();
        let p = lit_program(&gl);
        let base = loc(p, "u_spots.spot[0].position");
        assert!((0..1 << LOC_ELEM_SHIFT).contains(&base));
        assert_eq!(loc(p, "u_spots.spot[3].position"), base | (3 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_spots.spot[15].position"), base | (15 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_spots.spot[16].position"), -1, "beyond the array");
        assert_eq!(loc(p, "u_spots.spot[3].nothing"), -1);
        assert_eq!(loc(p, "u_spots.nope[3].position"), -1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn struct_array_member_with_an_inner_array_scales_the_element() {
        let gl = fresh();
        let p = lit_program(&gl);
        let base = loc(p, "u_suns.sun[0].matrices");
        assert!(base >= 0);
        /* each light holds 4 matrices: light 1 starts at element 4 */
        assert_eq!(loc(p, "u_suns.sun[1].matrices"), base | (4 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_suns.sun[3].matrices"), base | (12 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_suns.sun[4].matrices"), -1);
    }

    #[test]
    fn set_vec3_member_of_struct_array_element() {
        let gl = fresh();
        let p = lit_program(&gl);
        // SAFETY: plain GL calls.
        unsafe { glUniform3f(loc(p, "u_spots.spot[3].position"), 1.0, 2.0, 3.0) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* vec3 elements are vec4-strided: element 3 starts at 0 + 3 * 4 */
        assert_eq!(
            fs_bits(&gl, p, 11, 5),
            bits(&[None, Some(1.0), Some(2.0), Some(3.0), None]),
            "only the three components of element 3"
        );
    }

    #[test]
    fn set_scalar_members_of_struct_array_elements() {
        let gl = fresh();
        let p = lit_program(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glUniform1f(loc(p, "u_spots.spot[15].coneAngle"), 0.5);
            glUniform1i(loc(p, "u_spots.spot[2].pcfSamples"), -2);
            glUniform1f(loc(p, "u_suns.sun[3].shadowBias"), 8.0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 128 + 14, 2), bits(&[None, Some(0.5)]));
        assert_eq!(fs_bits(&gl, p, 144, 4), [SENTINEL, SENTINEL, (-2i32) as u32, SENTINEL]);
        assert_eq!(fs_bits(&gl, p, 436, 4), bits(&[None, None, None, Some(8.0)]));
    }

    #[test]
    fn set_matrices_of_one_struct_array_element() {
        let gl = fresh();
        let p = lit_program(&gl);
        let m: Vec<f32> = (0..64).map(|i| i as f32 + 0.5).collect();
        let l = loc(p, "u_suns.sun[1].matrices");
        // SAFETY: m holds the four matrices announced.
        unsafe { glUniformMatrix4fv(l, 4, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 164 + 64, 64), fbits(&m));
        assert_eq!(fs_bits(&gl, p, 164 + 63, 1), [SENTINEL]);
        assert_eq!(fs_bits(&gl, p, 164 + 128, 1), [SENTINEL]);
    }

    #[test]
    fn a_struct_member_that_is_not_an_array_takes_count_one_only() {
        /* This test used to expect the write to run on into the following structs' members. GL ES 3.0 2.12.6:
         * "u_spots.spot[14].position" is a vec3, not an array, so count > 1 is GL_INVALID_OPERATION; the
         * struct array around it is not the uniform's array. */
        let gl = fresh();
        let p = lit_program(&gl);
        let v: Vec<f32> = (0..15).map(|i| i as f32 + 1.0).collect();
        let ones = [1.0f32; 8];
        // SAFETY: the arrays hold the values announced.
        unsafe {
            glUniform3fv(loc(p, "u_spots.spot[14].position"), 5, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1fv(loc(p, "u_suns.sun[2].shadowBias"), 8, ones.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform3fv(loc(p, "u_spots.spot[14].position"), 1, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 56, 8), bits(&[Some(1.0), Some(2.0), Some(3.0), None, None, None, None, None]));
        assert_eq!(fs_bits(&gl, p, 436, 4), [SENTINEL; 4]);
    }

    #[test]
    fn an_inner_array_write_is_clamped_to_the_inner_array() {
        /* matrices is mat4[4] per light: the location of light k's matrices addresses a 4-element array */
        let gl = fresh();
        let p = lit_program(&gl);
        let m = [2.0f32; 16 * 8];
        // SAFETY: m holds the eight matrices announced.
        unsafe {
            glUniformMatrix4fv(loc(p, "u_suns.sun[3].matrices"), 8, TRANSPOSE_B, m.as_ptr());
            glUniformMatrix4fv(loc(p, "u_suns.sun[1].matrices"), 8, TRANSPOSE_B, m.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 164 + 192, 64), fbits(&[2.0; 64]));
        assert_eq!(fs_bits(&gl, p, 420, 2), [SENTINEL; 2], "direction, behind the matrices");
        assert_eq!(fs_bits(&gl, p, 164 + 64, 64), fbits(&[2.0; 64]));
        assert_eq!(fs_bits(&gl, p, 164 + 128, 64), [SENTINEL; 64], "light 2's matrices are not light 1's array");
    }

    #[test]
    fn an_inner_array_element_has_its_own_location() {
        let gl = fresh();
        let p = lit_program(&gl);
        let base = loc(p, "u_suns.sun[0].matrices");
        assert_eq!(loc(p, "u_suns.sun[1].matrices[2]"), base | (6 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_suns.sun[0].matrices[3]"), base | (3 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_suns.sun[0].matrices[4]"), -1, "past the inner array");
        assert_eq!(loc(p, "u_suns.sun[3].matrices[3]"), base | (15 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "u_spots.spot[2].position[1]"), -1, "position is not an array");
        assert_eq!(loc(p, "u_spots.spot[2].position[0]"), loc(p, "u_spots.spot[2].position"));
        let big = std::format!("u_suns.sun[{}].matrices", u64::MAX / 2);
        assert_eq!(loc(p, &big), -1, "a huge index does not wrap to a valid element");
        let m: Vec<f32> = (0..32).map(|i| i as f32).collect();
        // SAFETY: m holds the two matrices announced.
        unsafe { glUniformMatrix4fv(loc(p, "u_suns.sun[1].matrices[2]"), 2, 0, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, p, 164 + 6 * 16, 32), fbits(&m));
        assert_eq!(fs_bits(&gl, p, 164 + 8 * 16, 1), [SENTINEL]);
    }

    #[test]
    fn element_bits_beyond_the_array_write_nothing() {
        let gl = fresh();
        let p = lit_program(&gl);
        let l = loc(p, "u_suns.sun[0].shadowBias") | (4 << LOC_ELEM_SHIFT);
        // SAFETY: plain GL call.
        unsafe { glUniform1f(l, 9.0) };
        assert_eq!(fs_bits(&gl, p, 436, 8), [SENTINEL; 8]);
    }

    #[test]
    fn get_uniform_reads_the_element_the_location_addresses() {
        let gl = fresh();
        let p = lit_program(&gl);
        let l = loc(p, "u_suns.sun[2].shadowBias");
        let mut out = [0f32; 8];
        // SAFETY: plain GL calls; out is larger than the four floats of the member.
        unsafe {
            glUniform1f(loc(p, "u_suns.sun[0].shadowBias"), 3.0);
            glUniform1f(l, 7.0);
            glGetUniformfv(p, l, out.as_mut_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(out, [7.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "one float, element 2");
    }

    /* ---- float setters ---- */

    #[test]
    fn uniform_1f_to_4f_store_their_components() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glUniform1f(loc(p, "f1"), 1.5);
            glUniform2f(loc(p, "v2"), 2.5, -0.0);
            glUniform3f(loc(p, "v3"), 3.5, 4.5, 5.5);
            glUniform4f(loc(p, "v4"), 6.5, 7.5, 8.5, f32::INFINITY);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(
            vs_bits(&gl, p, 0, 12),
            bits(&[
                Some(1.5),
                None,
                Some(2.5),
                Some(-0.0),
                Some(3.5),
                Some(4.5),
                Some(5.5),
                None,
                Some(6.5),
                Some(7.5),
                Some(8.5),
                Some(f32::INFINITY),
            ])
        );
    }

    #[test]
    fn uniform_in_both_stages_is_written_to_both_blocks() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glUniform4f(loc(p, "v4"), 1.0, 2.0, 3.0, 4.0);
            glUniform1f(loc(p, "fonly"), 9.0);
            glUniform1f(loc(p, "f1"), 8.0);
        }
        assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
        assert_eq!(fs_bits(&gl, p, 20, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
        /* single-stage uniforms stay out of the other block: fonly is FS dword 0, f1 VS dword 0 */
        assert_eq!(fs_bits(&gl, p, 0, 1), fbits(&[9.0]));
        assert_eq!(vs_bits(&gl, p, 0, 1), fbits(&[8.0]));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn real_shared_uniform_lands_at_each_stages_own_offset() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
        }
        /* blobs.rs: viewSize is VS dword 0 and FS dword 56 (behind frag[14]); the table reports a 52-dword FS
         * block, the block sized at link time reaches the end of the layout (58) */
        assert_eq!(vs_bits(&gl, p, 0, 2), fbits(&[640.0, 480.0]));
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_block().len(), 58);
        assert_eq!(fs_bits(&gl, p, 56, 2), fbits(&[640.0, 480.0]));
    }

    /* ---- uniform blocks sized at link time (upstream bcef68b) --------------------------------------- */

    #[test]
    #[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the PowerVR table's own values */
    fn link_sizes_each_block_to_its_stage() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
        assert_eq!((pr.rvs.uniform_dwords, pr.rfs.uniform_dwords), (2, 52));
        /* the FS layout ends at 58 (viewSize behind frag[14]), past the table's 52 */
        assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (2, 58));
        assert_eq!((pr.vs_block().len(), pr.fs_block().len()), (2, 58));
        assert!(pr.vs_block().iter().chain(pr.fs_block()).all(|f| f.to_bits() == 0), "zeroed");
    }

    #[test]
    fn a_stage_without_uniforms_gets_an_empty_block() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "interp_color.frag");
        let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
        assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (0, 0));
        /* calloc(1): a live allocation even for no dwords, as in the C */
        assert!(!pr.vs_uniforms.is_null() && !pr.fs_uniforms.is_null());
        assert!(pr.vs_block().is_empty() && pr.fs_block().is_empty());
    }

    #[test]
    fn a_failed_link_leaves_no_blocks() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        assert!(!gl.ctx().objs().programs[obj_index(p)].fs_uniforms.is_null());
        let fs = gl.ctx().objs().programs[obj_index(p)].fs;
        // SAFETY: plain GL calls.
        unsafe {
            glDetachShader(p, fs);
            glLinkProgram(p);
        }
        let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
        assert!(!pr.linked);
        assert!(pr.vs_uniforms.is_null() && pr.fs_uniforms.is_null());
        assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (0, 0));
    }

    #[test]
    fn relink_and_delete_release_the_blocks() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
            glLinkProgram(p);
        }
        let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
        assert!(pr.linked && pr.fs_block().len() == 58);
        assert_eq!(vs_bits(&gl, p, 0, 2), [0, 0], "a fresh block after the relink");
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteProgram(p);
            glUseProgram(0); /* the current program goes when it stops being current */
        }
        let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
        assert!(pr.vs_uniforms.is_null() && pr.fs_uniforms.is_null() && !pr.used);
    }

    #[test]
    fn the_program_pool_has_512_slots() {
        let gl = fresh();
        assert_eq!(MAX_PROGRAMS, 512);
        // SAFETY: plain GL calls.
        unsafe {
            let handles: Vec<GLuint> = (1..MAX_PROGRAMS).map(|_| glCreateProgram()).collect();
            /* names carry the object kind in the low bit, so program slot i is
             * name 2i: 0 and 1 are never handed out (one name space, 2.10) */
            assert_eq!(handles, (1..MAX_PROGRAMS).map(|i| obj_name(i, OBJ_PROGRAM)).collect::<Vec<_>>());
            assert_eq!(glCreateProgram(), 0, "slot 0 is never handed out");
        }
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    }

    #[test]
    fn uniforms_the_reflection_places_past_uniform_dwords_are_stored() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let frag = [0.5f32; 56];
        // SAFETY: plain GL calls; frag holds 14 vec4.
        unsafe {
            glUseProgram(p);
            glUniform4fv(loc(p, "frag"), 14, frag.as_ptr());
            glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
        }
        assert_eq!(fs_bits(&gl, p, 0, 1), fbits(&[0.5]));
        assert_eq!(fs_bits(&gl, p, 56, 2), fbits(&[640.0, 480.0]));
    }

    #[test]
    fn block_dwords_covers_the_layout_and_the_table_size() {
        let (mut p, _, _) = blank();
        p.rvs.uniform_dwords = 8;
        set_table(&mut p.rvs, std::vec![uni("a", 0, 4, GL_FLOAT_VEC4, 1), sampler("s", 0)]);
        assert_eq!(block_dwords(&p.rvs), 8, "a table size beyond the layout is kept");
        set_table(&mut p.rvs, std::vec![uni("a", 4, 16, GL_FLOAT_VEC4, 4)]);
        assert_eq!(block_dwords(&p.rvs), 20, "a member past uniform_dwords extends the block");
        p.rvs.uniform_dwords = 0;
        set_table(&mut p.rvs, std::vec![sampler("s", 0)]);
        assert_eq!(block_dwords(&p.rvs), 0, "samplers take no block storage");
        set_table(&mut p.rvs, std::vec![uni("far", 0xfff0, 8, GL_FLOAT_VEC4, 2)]);
        assert_eq!(block_dwords(&p.rvs), context::MAX_STAGE_UNIFORM_DWORDS, "capped");
    }

    #[test]
    #[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the PowerVR table's own values */
    fn femtovg_frag_array_reaches_the_draw_and_the_upload_keeps_the_table_size() {
        /* the Slint UI on the device: FemtoVG's fill shaders set frag[14] with one glUniform4fv; the upload is the
         * 52 dwords the shader reads, now holding the application's values */
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let frag: Vec<f32> = (1..=56).map(|i| i as f32).collect();
        let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        // SAFETY: plain GL calls; the client arrays outlive the draw.
        unsafe {
            use crate::gl::{draw::glDrawArrays, vertex::*};
            glUseProgram(p);
            glUniform4fv(loc(p, "frag"), 14, frag.as_ptr());
            glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let draws = gl.draws();
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].draw.fs_uniform_dwords, 52);
        assert_eq!(draws[0].fs_uniforms, fbits(&frag[..52]));
        assert_eq!(draws[0].vs_uniforms, fbits(&[640.0, 480.0]));
    }

    #[test]
    fn uniform_fv_with_count_one_matches_the_scalar_forms() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v = [1.0f32, 2.0, 3.0, 4.0];
        // SAFETY: v holds four floats.
        unsafe {
            glUniform1fv(loc(p, "f1"), 1, v.as_ptr());
            glUniform2fv(loc(p, "v2"), 1, v.as_ptr());
            glUniform3fv(loc(p, "v3"), 1, v.as_ptr());
            glUniform4fv(loc(p, "v4"), 1, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 0, 2), bits(&[Some(1.0), None]));
        assert_eq!(vs_bits(&gl, p, 2, 2), fbits(&[1.0, 2.0]));
        assert_eq!(vs_bits(&gl, p, 4, 4), bits(&[Some(1.0), Some(2.0), Some(3.0), None]));
        assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&v));
    }

    #[test]
    fn uniform_1fv_array_is_tight_and_count_is_clamped() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v: Vec<f32> = (1..=9).map(|i| i as f32).collect();
        // SAFETY: v holds the floats announced.
        unsafe {
            glUniform1fv(loc(p, "fa"), 2, v.as_ptr());
            assert_eq!(vs_bits(&gl, p, 12, 4), bits(&[Some(1.0), Some(2.0), None, None]));
            glUniform1fv(loc(p, "fa"), 9, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "GL: elements beyond the array are ignored");
        assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), None]));
    }

    #[test]
    fn uniform_2fv_and_4fv_arrays_are_tight_and_clamped() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v: Vec<f32> = (1..=16).map(|i| i as f32).collect();
        // SAFETY: v holds the floats announced.
        unsafe {
            glUniform2fv(loc(p, "v2a[0]"), 8, v.as_ptr());
            glUniform4fv(loc(p, "v4a"), 4, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(
            vs_bits(&gl, p, 16, 8),
            bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), Some(5.0), Some(6.0), None, None])
        );
        assert_eq!(vs_bits(&gl, p, 36, 8), fbits(&v[..8]));
        assert_eq!(vs_bits(&gl, p, 44, 1), [SENTINEL], "m2 behind v4a is untouched");
    }

    #[test]
    fn uniform_3fv_array_uses_vec4_strides() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v: Vec<f32> = (1..=15).map(|i| i as f32).collect();
        // SAFETY: v holds the floats announced.
        unsafe {
            glUniform3fv(loc(p, "v3a"), 2, v.as_ptr());
            assert_eq!(
                vs_bits(&gl, p, 24, 12),
                bits(&[
                    Some(1.0),
                    Some(2.0),
                    Some(3.0),
                    None,
                    Some(4.0),
                    Some(5.0),
                    Some(6.0),
                    None,
                    None,
                    None,
                    None,
                    None
                ])
            );
            glUniform3fv(loc(p, "v3a"), 5, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(
            vs_bits(&gl, p, 32, 5),
            bits(&[Some(7.0), Some(8.0), Some(9.0), None, None]),
            "clamped to 3 elements"
        );
    }

    #[test]
    fn uniform_fv_ignores_zero_count_and_null_values() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v = [1.0f32; 16];
        // SAFETY: nothing is read for count 0 or a null pointer.
        unsafe {
            glUniform1fv(loc(p, "fa"), 0, v.as_ptr());
            glUniform3fv(loc(p, "v3a"), 0, v.as_ptr());
            glUniform4fv(loc(p, "v4"), 1, core::ptr::null());
            glUniform1iv(loc(p, "ia"), 0, v.as_ptr() as *const GLint);
            glUniform1iv(loc(p, "ia"), 1, core::ptr::null());
            glUniformMatrix4fv(loc(p, "m4"), 0, GL_FALSE_B, v.as_ptr());
            glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, core::ptr::null());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL));
    }

    #[test]
    fn uniform_negative_count_is_invalid_value() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v = [1.0f32; 16];
        // SAFETY: nothing is read for a negative count.
        unsafe {
            glUniform1fv(loc(p, "fa"), -1, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glUniform1iv(loc(p, "ia"), -1, v.as_ptr() as *const GLint);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glUniformMatrix4fv(loc(p, "m4"), -1, GL_FALSE_B, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /* ---- matrices ---- */

    #[test]
    fn matrix4_is_stored_column_major_as_given() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&m));
        assert_eq!(vs_bits(&gl, p, 59, 1), [SENTINEL]);
        assert_eq!(vs_bits(&gl, p, 76, 1), [SENTINEL]);
    }

    #[test]
    #[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
    fn matrix4_transpose_flag_swaps_rows_and_columns() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_TRUE_B, m.as_ptr()) };
        /* row-major input: block[col * 4 + row] = m[row * 4 + col] */
        let want: Vec<f32> = (0..16).map(|i| ((i % 4) * 4 + i / 4) as f32).collect();
        assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&want));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn matrix3_columns_are_vec4_strided_in_the_block() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix3fv(loc(p, "m3"), 1, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let got = vs_bits(&gl, p, 48, 12);
        for col in 0..3 {
            assert_eq!(&got[col * 4..col * 4 + 3], &fbits(&m[col * 3..col * 3 + 3])[..], "column {col}");
        }
        assert_eq!(vs_bits(&gl, p, 47, 1), [SENTINEL]);
        assert_eq!(vs_bits(&gl, p, 60, 1), [SENTINEL], "m4 behind it is untouched");
    }

    #[test]
    #[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
    fn matrix3_transposed() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix3fv(loc(p, "m3"), 1, GL_TRUE_B, m.as_ptr()) };
        let got = vs_bits(&gl, p, 48, 12);
        assert_eq!(&got[0..3], &fbits(&[1.0, 4.0, 7.0])[..]);
        assert_eq!(&got[4..7], &fbits(&[2.0, 5.0, 8.0])[..]);
        assert_eq!(&got[8..11], &fbits(&[3.0, 6.0, 9.0])[..]);
    }

    #[test]
    fn real_normal_matrix_is_strided_in_the_vs_block() {
        let gl = fresh();
        let p = lit_program(&gl);
        let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix3fv(loc(p, "u_xf.normalMatrix"), 1, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* u_xf.normalMatrix mat3 @32, 12 dwords: a column in each of three rows */
        let got = vs_bits(&gl, p, 32, 12);
        assert_eq!(&got[0..3], &fbits(&[1.0, 2.0, 3.0])[..]);
        assert_eq!(&got[4..7], &fbits(&[4.0, 5.0, 6.0])[..]);
        assert_eq!(&got[8..11], &fbits(&[7.0, 8.0, 9.0])[..]);
    }

    #[test]
    #[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
    fn matrix2_plain_and_transposed() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
        // SAFETY: m holds one matrix.
        unsafe {
            glUniformMatrix2fv(loc(p, "m2"), 1, GL_FALSE_B, m.as_ptr());
            assert_eq!(vs_bits(&gl, p, 44, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
            glUniformMatrix2fv(loc(p, "m2"), 1, GL_TRUE_B, m.as_ptr());
            assert_eq!(vs_bits(&gl, p, 44, 4), fbits(&[1.0, 3.0, 2.0, 4.0]));
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    #[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
    fn matrix_arrays_are_clamped_to_the_array_length() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: Vec<f32> = (0..48).map(|i| i as f32).collect();
        // SAFETY: m holds the three matrices announced.
        unsafe { glUniformMatrix4fv(loc(p, "m4a"), 3, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(vs_bits(&gl, p, 100, 32), fbits(&m[..32]));
        assert_eq!(vs_bits(&gl, p, 132, 1), [SENTINEL], "i1 behind the array is untouched");

        // SAFETY: as above.
        unsafe { glUniformMatrix4fv(loc(p, "m4a"), 3, GL_TRUE_B, m.as_ptr()) };
        let got = vs_bits(&gl, p, 100, 32);
        assert_eq!(got[1], 4.0f32.to_bits(), "matrix 0: row 1, column 0 of the row-major input");
        assert_eq!(got[16 + 1], 20.0f32.to_bits(), "matrix 1");
        assert_eq!(vs_bits(&gl, p, 132, 1), [SENTINEL]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn matrix3_array_elements_are_twelve_dwords_apart() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: Vec<f32> = (1..=27).map(|i| i as f32).collect();
        // SAFETY: m holds the three matrices announced (one more than the array).
        unsafe { glUniformMatrix3fv(loc(p, "m3a"), 3, GL_FALSE_B, m.as_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let got = vs_bits(&gl, p, 76, 24);
        assert_eq!(&got[0..3], &fbits(&[1.0, 2.0, 3.0])[..]);
        assert_eq!(&got[8..11], &fbits(&[7.0, 8.0, 9.0])[..]);
        assert_eq!(&got[12..15], &fbits(&[10.0, 11.0, 12.0])[..]);
        assert_eq!(&got[20..23], &fbits(&[16.0, 17.0, 18.0])[..]);
        assert_eq!(vs_bits(&gl, p, 100, 1), [SENTINEL], "m4a behind the array is untouched");
    }

    #[test]
    fn matrix_setter_on_an_int_uniform_is_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m = [1.0f32; 16];
        // SAFETY: m holds one matrix.
        unsafe {
            glUniformMatrix4fv(loc(p, "i4"), 1, GL_FALSE_B, m.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix4fv(loc(p, "i4"), 1, TRANSPOSE_B, m.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix3fv(loc(p, "i4"), 1, GL_FALSE_B, m.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(vs_bits(&gl, p, 140, 4), [SENTINEL; 4]);
    }

    /// The transpose flag the matrix setters take in this build. ES 3.0
    /// accepts GL_TRUE; ES 2.0 has no transposing upload at all and answers
    /// GL_INVALID_VALUE, so a test whose subject is some *other* error asks
    /// for the flag this build takes rather than pinning GL_TRUE.
    const TRANSPOSE_B: GLboolean = if crate::REPORT_ES2 { GL_FALSE_B } else { GL_TRUE_B };

    /* ---- int / uint setters ---- */

    #[test]
    fn uniform_1i_to_4i_store_raw_bit_patterns() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glUniform1i(loc(p, "i1"), -1);
            glUniform2i(loc(p, "i2"), 1, GLint::MIN);
            glUniform3i(loc(p, "i3"), 2, 3, GLint::MAX);
            glUniform4i(loc(p, "i4"), 4, 5, 6, -7);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(
            vs_bits(&gl, p, 132, 12),
            [0xffff_ffff, SENTINEL, 1, 0x8000_0000, 2, 3, 0x7fff_ffff, SENTINEL, 4, 5, 6, 0xffff_fff9]
        );
    }

    #[test]
    fn uniform_iv_forms_store_arrays_and_clamp_the_count() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v: [GLint; 12] = [10, -11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21];
        // SAFETY: v holds the ints announced.
        unsafe {
            glUniform1iv(loc(p, "ia"), 5, v.as_ptr());
            glUniform4iv(loc(p, "i4a"), 3, v.as_ptr());
            glUniform2iv(loc(p, "i2"), 1, v.as_ptr());
            glUniform3iv(loc(p, "i3"), 1, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 144, 4), [10, (-11i32) as u32, 12, SENTINEL]);
        assert_eq!(vs_bits(&gl, p, 148, 9), [10, (-11i32) as u32, 12, 13, 14, 15, 16, 17, SENTINEL]);
        assert_eq!(vs_bits(&gl, p, 134, 2), [10, (-11i32) as u32]);
        assert_eq!(vs_bits(&gl, p, 136, 4), [10, (-11i32) as u32, 12, SENTINEL]);
    }

    #[test]
    fn unsigned_setters_store_the_same_bits_through_the_int_path() {
        /* Known, commented deviation: the ES 3.0 unsigned setters are accepted on int uniforms (Qt's RHI picks
         * them from the SPIR-V type); the bit patterns are identical. */
        let gl = fresh();
        let p = setter_program(&gl);
        let v: [GLuint; 8] = [0xffff_ffff, 0x8000_0000, 3, 4, 5, 6, 7, 8];
        // SAFETY: v holds the values announced.
        unsafe {
            glUniform1ui(loc(p, "i1"), 0xdead_beef);
            glUniform2ui(loc(p, "i2"), 0xffff_fffe, 2);
            glUniform3ui(loc(p, "i3"), 1, 0x8000_0001, 3);
            glUniform4ui(loc(p, "i4"), 1, 2, 3, 0xf000_0000);
            assert_eq!(
                vs_bits(&gl, p, 132, 12),
                [0xdead_beef, SENTINEL, 0xffff_fffe, 2, 1, 0x8000_0001, 3, SENTINEL, 1, 2, 3, 0xf000_0000]
            );
            glUniform1uiv(loc(p, "ia"), 3, v.as_ptr());
            glUniform4uiv(loc(p, "i4a"), 2, v.as_ptr());
            glUniform2uiv(loc(p, "i2"), 1, v.as_ptr());
            glUniform3uiv(loc(p, "i3"), 1, v.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 144, 3), [0xffff_ffff, 0x8000_0000, 3]);
        assert_eq!(vs_bits(&gl, p, 148, 8), v);
        assert_eq!(vs_bits(&gl, p, 134, 2), [0xffff_ffff, 0x8000_0000]);
        assert_eq!(vs_bits(&gl, p, 136, 3), [0xffff_ffff, 0x8000_0000, 3]);
    }

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn real_int_uniform_in_both_stages() {
        let gl = fresh();
        let p = gl.program("sharedint.vert", "sharedint.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glUniform1i(loc(p, "u_p.mode"), -3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* blobs.rs: u_p.mode int @37 in both stages */
        assert_eq!(vs_bits(&gl, p, 36, 2), [0, (-3i32) as u32]);
        assert_eq!(fs_bits(&gl, p, 36, 2), [0, (-3i32) as u32]);
    }

    #[test]
    fn bool_uniform_takes_the_int_setter() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL call.
        unsafe { glUniform1i(loc(p, "b1"), 1) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 156, 1), [UNIFORM_TRUE]);
    }

    #[test]
    fn bool_uniform_takes_the_float_setter() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL call.
        unsafe { glUniform1f(loc(p, "b1"), 2.0) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 156, 1), [UNIFORM_TRUE], "any non-zero float is the GPU's true word");
    }

    /* ---- setter errors ---- */

    #[test]
    fn float_setter_on_int_and_int_setter_on_float_are_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let fv = [1.0f32; 4];
        let iv = [1 as GLint; 4];
        // SAFETY: the arrays hold the values announced.
        unsafe {
            glUniform1f(loc(p, "i1"), 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform4fv(loc(p, "i4"), 1, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1i(loc(p, "f1"), 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform4iv(loc(p, "v4"), 1, iv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1ui(loc(p, "f1"), 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1f(loc(p, "tex"), 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "samplers are set with glUniform1i only");
        }
        assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL), "nothing was stored");
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit, [0; CAP_SAMPLERS]);
    }

    #[test]
    fn location_minus_one_is_silently_ignored_by_every_setter() {
        let gl = fresh();
        let p = setter_program(&gl);
        let fv = [1.0f32; 16];
        let iv = [1 as GLint; 4];
        // SAFETY: the arrays hold the values announced.
        unsafe {
            glUniform1f(-1, 1.0);
            glUniform2f(-1, 1.0, 1.0);
            glUniform3f(-1, 1.0, 1.0, 1.0);
            glUniform4f(-1, 1.0, 1.0, 1.0, 1.0);
            glUniform1fv(-1, 1, fv.as_ptr());
            glUniform3fv(-1, 2, fv.as_ptr());
            glUniform1i(-1, 1);
            glUniform4i(-1, 1, 1, 1, 1);
            glUniform4iv(-1, 1, iv.as_ptr());
            glUniform1ui(-1, 1);
            glUniformMatrix4fv(-1, 1, GL_FALSE_B, fv.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL));

        /* Without a current program the call is GL_INVALID_OPERATION, and
         * that outranks location -1: -1 is ignored only while a linked
         * program is in use (dEQP negative_api.shader.uniformf_invalid_program). */
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(0);
            glUniform1f(-1, 1.0);
        }
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    /// The same, entry point by entry point: dEQP asks it of the four scalar
    /// setters, the four vector ones and glUniformMatrix*fv.
    #[test]
    fn a_uniform_setter_with_no_current_program_is_invalid_operation() {
        let gl = fresh();
        setter_program(&gl);
        let fv = [1.0f32; 16];
        let iv = [1 as GLint; 4];
        // SAFETY: the arrays hold the values announced.
        unsafe { glUseProgram(0) };
        let calls: [(&str, &dyn Fn()); 10] = [
            ("glUniform1f", &|| unsafe { glUniform1f(-1, 0.0) }),
            ("glUniform2f", &|| unsafe { glUniform2f(-1, 0.0, 0.0) }),
            ("glUniform3f", &|| unsafe { glUniform3f(-1, 0.0, 0.0, 0.0) }),
            ("glUniform4f", &|| unsafe { glUniform4f(-1, 0.0, 0.0, 0.0, 0.0) }),
            ("glUniform1fv", &|| unsafe { glUniform1fv(-1, 1, fv.as_ptr()) }),
            ("glUniform4fv", &|| unsafe { glUniform4fv(-1, 1, fv.as_ptr()) }),
            ("glUniform1i", &|| unsafe { glUniform1i(-1, 0) }),
            ("glUniform4i", &|| unsafe { glUniform4i(-1, 0, 0, 0, 0) }),
            ("glUniform1iv", &|| unsafe { glUniform1iv(-1, 1, iv.as_ptr()) }),
            ("glUniformMatrix4fv", &|| unsafe { glUniformMatrix4fv(-1, 1, GL_FALSE_B, fv.as_ptr()) }),
        ];
        for (name, call) in calls {
            call();
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}");
        }
    }

    #[test]
    fn invalid_location_is_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let count = get_iv(p, GL_ACTIVE_UNIFORMS);
        let fv = [1.0f32; 16];
        // SAFETY: fv holds the values announced.
        unsafe {
            glUniform1f(count, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1i(200, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform3fv(count, 2, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix4fv(count, 1, TRANSPOSE_B, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1f(-2, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "only -1 is exempt");
        }
    }

    #[test]
    fn setters_without_a_current_program_are_invalid_operation() {
        let gl = fresh();
        let fv = [1.0f32; 16];
        // SAFETY: fv holds the values announced.
        unsafe {
            glUniform1f(0, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1i(0, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform3fv(0, 2, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix4fv(0, 1, TRANSPOSE_B, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn setter_size_mismatch_is_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let fv = [1.0f32; 16];
        // SAFETY: fv holds the values announced.
        unsafe {
            glUniform1f(loc(p, "v4"), 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform4f(loc(p, "f1"), 1.0, 1.0, 1.0, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix2fv(loc(p, "v4"), 1, GL_FALSE_B, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform2f(loc(p, "m4"), 1.0, 1.0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform2i(loc(p, "i4"), 1, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform2i(loc(p, "tex"), 1, 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL), "nothing was stored");
    }

    #[test]
    fn count_above_one_on_a_non_array_is_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let fv = [1.0f32; 32];
        // SAFETY: fv holds the values announced.
        unsafe {
            glUniform4fv(loc(p, "v4"), 2, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniformMatrix4fv(loc(p, "m4"), 2, GL_FALSE_B, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn uniform_3fv_array_path_checks_the_type() {
        let gl = fresh();
        let p = setter_program(&gl);
        let fv = [1.0f32; 6];
        // SAFETY: fv holds the two vec3 announced.
        unsafe {
            glUniform3fv(loc(p, "i4a"), 2, fv.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(vs_bits(&gl, p, 148, 8), [SENTINEL; 8]);
    }

    /* ---- samplers ---- */

    #[test]
    fn sampler_uniform_records_the_texture_unit_per_binding() {
        let gl = fresh();
        let p = setter_program(&gl);
        let seven: [GLint; 1] = [7];
        // SAFETY: plain GL calls.
        unsafe {
            glUniform1i(loc(p, "tex"), 5);
            glUniform1iv(loc(p, "tex7"), 1, seven.as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* tex has binding 3, tex7 binding 7 */
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[..8], [0, 0, 0, 5, 0, 0, 0, 7]);
        assert!(fs_bits(&gl, p, 0, 64).iter().all(|b| *b == SENTINEL), "a sampler has no block storage");
    }

    #[test]
    fn real_sampler_uniforms_map_to_their_bindings() {
        let gl = fresh();
        let p = gl.program("uv.vert", "texture2.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(p);
            glUniform1i(loc(p, "u_tex0"), 2);
            glUniform1i(loc(p, "u_tex1"), 6);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(&gl.ctx().objs_ref().programs[obj_index(p)].fs_sampler_unit[..2], &[2, 6]);
    }

    #[test]
    fn sampler_unit_out_of_range_is_invalid_value() {
        let gl = fresh();
        let p = setter_program(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glUniform1i(loc(p, "tex"), 4);
            glUniform1i(loc(p, "tex"), CAP_COMBINED_TEXTURE_UNITS as GLint);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glUniform1i(loc(p, "tex"), -1);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glUniform1i(loc(p, "tex"), CAP_COMBINED_TEXTURE_UNITS as GLint - 1);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], CAP_COMBINED_TEXTURE_UNITS as u8 - 1);
    }

    /* ---- glGetUniform ---- */

    #[test]
    fn get_uniformfv_reads_back_what_was_set() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut out = [-1.0f32; 6];
        // SAFETY: out is larger than the vec4 read.
        unsafe {
            glUniform4f(loc(p, "v4"), 0.25, 0.5, 0.75, 1.0);
            glUseProgram(0); /* the query names its program */
            glGetUniformfv(p, loc(p, "v4"), out.as_mut_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(out, [0.25, 0.5, 0.75, 1.0, -1.0, -1.0]);
    }

    #[test]
    fn get_uniformfv_reads_an_fs_only_uniform_and_a_matrix() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
        let mut one = [-1.0f32; 2];
        let mut mat = [-1.0f32; 17];
        // SAFETY: the outputs are larger than the values read.
        unsafe {
            glUniform1f(loc(p, "fonly"), 42.0);
            glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, m.as_ptr());
            glGetUniformfv(p, loc(p, "fonly"), one.as_mut_ptr());
            glGetUniformfv(p, loc(p, "m4"), mat.as_mut_ptr());
        }
        assert_eq!(one, [42.0, -1.0]);
        assert_eq!(&mat[..16], &m[..]);
        assert_eq!(mat[16], -1.0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_uniformiv_reads_ints_and_sampler_units() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut iv = [-99 as GLint; 5];
        let mut unit = [-99 as GLint; 2];
        // SAFETY: the outputs are larger than the values read.
        unsafe {
            glUniform4i(loc(p, "i4"), -1, 2, -3, 4);
            glUniform1i(loc(p, "tex7"), 6);
            glGetUniformiv(p, loc(p, "i4"), iv.as_mut_ptr());
            glGetUniformiv(p, loc(p, "tex7"), unit.as_mut_ptr());
        }
        assert_eq!(iv, [-1, 2, -3, 4, -99]);
        assert_eq!(unit, [6, -99]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_uniform_errors() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut out = [-1.0f32; 4];
        // SAFETY: nothing is written on error; a null output is tolerated.
        unsafe {
            glGetUniformfv(p, get_iv(p, GL_ACTIVE_UNIFORMS), out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "location beyond the table");
            let unlinked = glCreateProgram();
            glGetUniformfv(unlinked, 0, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not linked");
            glGetUniformiv(60, 0, out.as_mut_ptr() as *mut GLint);
            assert_ne!(gl.error(), GL_NO_ERROR, "no such program");
            glGetUniformfv(p, loc(p, "v4"), core::ptr::null_mut());
            glGetUniformiv(p, loc(p, "tex"), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
        assert_eq!(out, [-1.0; 4]);
    }

    #[test]
    fn get_uniformfv_on_an_array_returns_one_element() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let v: Vec<f32> = (1..=56).map(|i| i as f32).collect();
        let mut out = [-1.0f32; 64];
        // SAFETY: out is large enough even for the whole array.
        unsafe {
            glUseProgram(p);
            glUniform4fv(loc(p, "frag"), 14, v.as_ptr());
            glGetUniformfv(p, loc(p, "frag"), out.as_mut_ptr());
        }
        assert_eq!(&out[..4], &[1.0, 2.0, 3.0, 4.0]);
        assert!(out[4..].iter().all(|f| *f == -1.0), "nothing behind the first vec4 is written");
    }

    #[test]
    fn get_uniformfv_on_a_mat3_returns_nine_floats() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let mut out = [-1.0f32; 12];
        // SAFETY: out is large enough even for the strided copy.
        unsafe {
            glUniformMatrix3fv(loc(p, "m3"), 1, GL_FALSE_B, m.as_ptr());
            glGetUniformfv(p, loc(p, "m3"), out.as_mut_ptr());
        }
        assert_eq!(&out[..9], &m[..]);
        assert_eq!(&out[9..], &[-1.0; 3]);
    }

    #[test]
    fn get_uniform_converts_between_float_and_int() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut i: GLint = 0;
        let mut f: GLfloat = 0.0;
        // SAFETY: one value each.
        unsafe {
            glUniform1f(loc(p, "f1"), 3.0);
            glUniform1i(loc(p, "i1"), 5);
            glGetUniformiv(p, loc(p, "f1"), &mut i);
            glGetUniformfv(p, loc(p, "i1"), &mut f);
        }
        assert_eq!((i, f), (3, 5.0));
    }

    /* ---- application pointers of any alignment ---- */

    /// A copy of `v` at an odd address, as the setters receive it from an application that cast a byte buffer.
    fn misaligned<T: Copy>(buf: &mut [u8], v: &[T]) -> *const T {
        let n = core::mem::size_of_val(v);
        assert!(buf.len() > n);
        // SAFETY: buf holds n bytes from offset 1.
        unsafe { core::ptr::copy_nonoverlapping(v.as_ptr() as *const u8, buf.as_mut_ptr().add(1), n) };
        buf[1..].as_ptr() as *const T
    }

    #[test]
    fn setters_and_getters_accept_misaligned_application_arrays() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut inbuf = [0u8; 80];
        let mut outbuf = [0u8; 80];
        let m: Vec<f32> = (0..16).map(|i| i as f32 + 1.0).collect();
        // SAFETY: the misaligned copies hold the values announced; the output holds 16 floats from offset 1.
        unsafe {
            glUniform4fv(loc(p, "v4"), 1, misaligned(&mut inbuf, &[1.5f32, 2.5, 3.5, 4.5]));
            assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&[1.5, 2.5, 3.5, 4.5]));
            glUniform4iv(loc(p, "i4"), 1, misaligned(&mut inbuf, &[-1i32, 2, -3, 4]));
            assert_eq!(vs_bits(&gl, p, 140, 4), [0xffff_ffff, 2, 0xffff_fffd, 4]);
            glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, misaligned(&mut inbuf, &m));
            assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&m));

            let out = outbuf.as_mut_ptr().add(1) as *mut GLfloat;
            glGetUniformfv(p, loc(p, "m4"), out);
            for (i, want) in m.iter().enumerate() {
                assert_eq!(f32::from_ne_bytes(outbuf[1 + i * 4..5 + i * 4].try_into().unwrap()), *want);
            }
            let iv = outbuf.as_mut_ptr().add(1) as *mut GLint;
            glGetUniformiv(p, loc(p, "i4"), iv);
            assert_eq!(GLint::from_ne_bytes(outbuf[1..5].try_into().unwrap()), -1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn program_queries_write_through_misaligned_pointers() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let mut buf = [0u8; 24];
        // SAFETY: the outputs are inside buf, at an odd offset.
        unsafe {
            glGetProgramiv(p, GL_ACTIVE_UNIFORMS, buf.as_mut_ptr().add(1) as *mut GLint);
            assert_eq!(GLint::from_ne_bytes(buf[1..5].try_into().unwrap()), 2);
            let mut name = [0u8; 16];
            glGetActiveUniform(
                p,
                0,
                16,
                buf.as_mut_ptr().add(5) as *mut GLsizei,
                buf.as_mut_ptr().add(9) as *mut GLint,
                buf.as_mut_ptr().add(13) as *mut GLenum,
                name.as_mut_ptr() as *mut GLchar,
            );
            assert_eq!(GLsizei::from_ne_bytes(buf[5..9].try_into().unwrap()), 8, "length of \"viewSize\"");
            assert_eq!(GLint::from_ne_bytes(buf[9..13].try_into().unwrap()), 1, "size");
            assert_eq!(GLenum::from_ne_bytes(buf[13..17].try_into().unwrap()), GL_FLOAT_VEC2, "type");
            let v = gl.ctx().objs().programs[obj_index(p)].vs;
            glGetAttachedShaders(
                p,
                2,
                buf.as_mut_ptr().add(17) as *mut GLsizei,
                buf.as_mut_ptr().add(1) as *mut GLuint,
            );
            assert_eq!(GLsizei::from_ne_bytes(buf[17..21].try_into().unwrap()), 2);
            assert_eq!(GLuint::from_ne_bytes(buf[1..5].try_into().unwrap()), v);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- glGetUniform conversions and single elements ---- */

    #[test]
    fn get_uniformfv_on_an_array_element_reads_that_element() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let v: Vec<f32> = (1..=56).map(|i| i as f32).collect();
        let mut out = [-1.0f32; 8];
        // SAFETY: out is larger than the vec4 read.
        unsafe {
            glUseProgram(p);
            glUniform4fv(loc(p, "frag"), 14, v.as_ptr());
            glGetUniformfv(p, loc(p, "frag[3]"), out.as_mut_ptr());
        }
        assert_eq!(out, [13.0, 14.0, 15.0, 16.0, -1.0, -1.0, -1.0, -1.0]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_uniform_of_bools_and_unsigned_values() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut i: GLint = -7;
        let mut f: GLfloat = -7.0;
        // SAFETY: one value each.
        unsafe {
            glUniform1f(loc(p, "b1"), -0.5); /* any non-zero float is true */
            glGetUniformiv(p, loc(p, "b1"), &mut i);
            assert_eq!(i, 1);
            glGetUniformfv(p, loc(p, "b1"), &mut f);
            assert_eq!(f, 1.0);
            glUniform1i(loc(p, "b1"), 0);
            glGetUniformiv(p, loc(p, "b1"), &mut i);
            assert_eq!((i, vs_bits(&gl, p, 156, 1)), (0, std::vec![0]), "a bool holds 0 or 1");
            glUniform1f(loc(p, "f1"), -2.5);
            glGetUniformiv(p, loc(p, "f1"), &mut i);
            assert_eq!(i, -3, "rounded to the nearest integer (ES 3.0 6.1.2)");
            glUniform1f(loc(p, "f1"), f32::NAN);
            glGetUniformiv(p, loc(p, "f1"), &mut i);
            assert_eq!(i, 0, "NaN has no integer value");
            glUniform1ui(loc(p, "i1"), 0xffff_ffff);
            glGetUniformiv(p, loc(p, "i1"), &mut i);
            assert_eq!(i, -1, "an int uniform keeps its bits");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_uniform_of_a_location_that_is_not_one_is_invalid_operation() {
        let gl = fresh();
        let p = setter_program(&gl);
        let mut out = [-1.0f32; 4];
        // SAFETY: nothing is written on error.
        unsafe {
            glGetUniformfv(p, -1, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "-1 is not a location of the program");
            glGetUniformfv(p, -2, out.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(out, [-1.0; 4]);
    }

    /* ---- setter checks ---- */

    #[test]
    fn a_sampler_takes_glUniform1i_only() {
        let gl = fresh();
        let p = setter_program(&gl);
        let one: [GLuint; 1] = [1];
        // SAFETY: the array holds the value announced.
        unsafe {
            glUniform1ui(loc(p, "tex"), 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "ES 3.0: samplers are set with the signed setter");
            glUniform1uiv(loc(p, "tex"), 1, one.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1fv(loc(p, "tex"), 1, [1.0f32].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glUniform1i(loc(p, "tex"), 1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], 1);
    }

    #[test]
    fn a_sampler_unit_out_of_range_changes_nothing() {
        let gl = fresh();
        let p = setter_program(&gl);
        let units: [GLint; 2] = [1, CAP_COMBINED_TEXTURE_UNITS as GLint];
        // SAFETY: the array holds the two values announced.
        unsafe {
            glUniform1i(loc(p, "tex"), 2);
            glUniform1iv(loc(p, "tex"), 1, units.as_ptr().add(1));
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], 2, "a failing command has no effect");
    }

    #[test]
    fn count_zero_after_a_failed_check_still_reports_the_error() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v = [1.0f32; 4];
        // SAFETY: v holds the values announced.
        unsafe {
            glUniform1fv(loc(p, "i1"), 0, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "the type is wrong whatever the count");
            glUniform4fv(loc(p, "v4"), -3, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE, "a negative count is checked first");
        }
    }

    #[test]
    fn array_setters_take_a_count_beyond_the_array_but_not_a_non_array() {
        let gl = fresh();
        let p = setter_program(&gl);
        let v: Vec<f32> = (1..=16).map(|i| i as f32).collect();
        // SAFETY: v holds the values announced.
        unsafe {
            glUniform1fv(loc(p, "fa"), 6, v.as_ptr()); /* 4 elements: the rest is ignored */
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), None]));
            glUniform1fv(loc(p, "fa[2]"), 6, v.as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(1.0), Some(2.0), None]));
            glUniform1fv(loc(p, "f1"), 2, v.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "f1 is not an array");
        }
    }

    #[test]
    fn plain_array_elements_have_their_own_locations() {
        let gl = fresh();
        let p = setter_program(&gl);
        let l = loc(p, "v3a[2]");
        assert_eq!(l, loc(p, "v3a") | (2 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "v3a[3]"), -1, "past the array");
        assert_eq!(loc(p, "v2a[1]"), loc(p, "v2a") | (1 << LOC_ELEM_SHIFT));
        assert_eq!(loc(p, "m3a[1]"), loc(p, "m3a") | (1 << LOC_ELEM_SHIFT));
        // SAFETY: plain GL calls.
        unsafe {
            glUniform3f(l, 7.0, 8.0, 9.0);
            /* v3a: 3 vec3 at dword 24, vec4-strided */
            assert_eq!(vs_bits(&gl, p, 32, 4), bits(&[Some(7.0), Some(8.0), Some(9.0), None]));
            glUniformMatrix3fv(loc(p, "m3a[1]"), 1, GL_FALSE_B, [1.0f32; 9].as_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 88, 3), fbits(&[1.0, 1.0, 1.0]), "m3a element 1 is 12 dwords in");
        assert_eq!(vs_bits(&gl, p, 76, 1), [SENTINEL], "element 0 untouched");
    }

    /* ---- glGetActiveUniform / glGetActiveAttrib ---- */

    #[test]
    fn get_active_uniform_reports_name_type_and_array_size() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let mut name = [0x55u8; 32];
        let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0);
        // SAFETY: name holds the announced 32 bytes.
        unsafe {
            glGetActiveUniform(p, 0, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!((&name[..9], len, size, type_), (&b"viewSize\0"[..], 8, 1, GL_FLOAT_VEC2));
            /* `frag` is declared vec4[14], and GL reports an ARRAY by the name
             * of its element zero. This used to answer "frag", which dEQP
             * fails on an exact string compare against the `name + "[0]"` it
             * builds (es2fUniformApiTests.cpp, "invalid non-built-in uniform
             * name reported") -- and every array uniform was reported that
             * way, not only the struct-array ones task #46 is about. */
            glGetActiveUniform(p, 1, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!((len, size, type_), (7, 14, GL_FLOAT_VEC4));
            assert_eq!(&name[..8], b"frag[0]\0");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_active_uniform_reports_samplers() {
        let gl = fresh();
        let p = gl.program("uv.vert", "texture.frag");
        let mut name = [0x55u8; 32];
        let (mut size, mut type_): (GLint, GLenum) = (-1, 0);
        // SAFETY: name holds the announced 32 bytes; a null length is allowed.
        unsafe {
            glGetActiveUniform(p, 0, 32, core::ptr::null_mut(), &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar)
        };
        assert_eq!((&name[..6], size, type_), (&b"u_tex\0"[..], 1, GL_SAMPLER_2D));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_active_uniform_truncates_the_name() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let mut name = [0x55u8; 8];
        let mut len: GLsizei = -1;
        // SAFETY: only the announced bytes may be written; null size/type are allowed.
        unsafe {
            glGetActiveUniform(
                p,
                0,
                5,
                &mut len,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                name.as_mut_ptr() as *mut GLchar,
            );
            assert_eq!((len, &name[..6]), (4, &b"view\0\x55"[..]));
            let mut name = [0x55u8; 8];
            glGetActiveUniform(
                p,
                0,
                0,
                &mut len,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                name.as_mut_ptr() as *mut GLchar,
            );
            assert_eq!((len, name), (0, [0x55; 8]));
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
    fn get_active_uniform_errors() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let mut name = [0x55u8; 8];
        let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0x55);
        // SAFETY: nothing is written on error.
        unsafe {
            glGetActiveUniform(p, 2, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "index == ACTIVE_UNIFORMS");
            glGetActiveUniform(p, 0, -1, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "negative bufSize");
            glGetActiveUniform(p + 1, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_ne!(gl.error(), GL_NO_ERROR, "no such program");
            let unlinked = glCreateProgram();
            glGetActiveUniform(unlinked, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "an unlinked program has no active uniforms");
        }
        assert_eq!((len, size, type_, name), (-1, -1, 0x55, [0x55; 8]));
    }

    #[test]
    fn get_active_attrib_reports_name_type_and_size_one() {
        let gl = fresh();
        let p = gl.program("uv.vert", "texture.frag");
        let mut name = [0x55u8; 32];
        let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0);
        // SAFETY: name holds the announced bytes.
        unsafe {
            glGetActiveAttrib(p, 0, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!((&name[..6], len, size, type_), (&b"a_pos\0"[..], 5, 1, GL_FLOAT_VEC4));
            glGetActiveAttrib(p, 1, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!((&name[..5], len, size, type_), (&b"a_uv\0"[..], 4, 1, GL_FLOAT_VEC2));
            /* truncation */
            let mut name = [0x55u8; 8];
            glGetActiveAttrib(
                p,
                0,
                3,
                &mut len,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                name.as_mut_ptr() as *mut GLchar,
            );
            assert_eq!((len, &name[..4]), (2, &b"a_\0\x55"[..]));
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_active_attrib_errors() {
        let gl = fresh();
        let p = gl.program("uv.vert", "texture.frag");
        let mut name = [0x55u8; 8];
        let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0x55);
        // SAFETY: nothing is written on error.
        unsafe {
            glGetActiveAttrib(p, 2, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetActiveAttrib(p, 0, -1, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetActiveAttrib(p + 1, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
            assert_ne!(gl.error(), GL_NO_ERROR);
        }
        assert_eq!((len, size, type_, name), (-1, -1, 0x55, [0x55; 8]));
    }

    /* ---- attribute locations ---- */

    #[test]
    fn attrib_location_defaults_to_the_compiled_location() {
        let gl = fresh();
        let p = gl.program("color_uv.vert", "color_uv.frag");
        assert_eq!(attrib_loc(p, "a_pos"), 0);
        assert_eq!(attrib_loc(p, "a_color"), 1);
        assert_eq!(attrib_loc(p, "a_uv"), 2);
        assert_eq!(attrib_loc(p, "a_u"), -1);
        assert_eq!(attrib_loc(p, "a_uvw"), -1);
        assert_eq!(attrib_loc(p, ""), -1);
        // SAFETY: a null name is tolerated.
        assert_eq!(unsafe { glGetAttribLocation(p, core::ptr::null()) }, -1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn attrib_location_on_an_unlinked_program_is_invalid_operation() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        assert_eq!(attrib_loc(p, "a_pos"), -1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn bind_attrib_location_takes_effect_at_the_next_link() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            bind_attrib(p, 5, "a_color");
            assert_eq!(attrib_loc(p, "a_color"), 1, "not before the relink");
            glLinkProgram(p);
        }
        assert_eq!(attrib_loc(p, "a_color"), 5);
        assert_eq!(attrib_loc(p, "a_pos"), 0);
        assert_eq!(
            gl.ctx().objs().programs[obj_index(p)].attrib_app_index[1],
            5,
            "VS input 1 is fed from generic attribute 5"
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_attrib_location_can_swap_two_attributes() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        bind_attrib(p, 1, "a_pos");
        bind_attrib(p, 0, "a_color");
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (1, 0));
    }

    #[test]
    fn rebinding_a_name_replaces_the_earlier_binding() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        bind_attrib(p, 5, "a_color");
        bind_attrib(p, 9, "a_color");
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 1);
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(attrib_loc(p, "a_color"), 9);
    }

    #[test]
    fn binding_a_name_the_shader_does_not_have_is_harmless() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        bind_attrib(p, 0, "not_in_the_shader");
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (0, 1));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn two_attributes_bound_to_one_index_alias_and_link() {
        /* ES 2.0 2.10.4 allows aliasing, and a link error is permitted only
         * when EVERY path through the shader consumes several of a set bound
         * together -- which an implementation "is not required" to detect,
         * and which this one cannot: the reflection carries no control flow.
         * This used to fail the link, which refused programs the GL says must
         * link; `attribute_location.bind_aliasing.cond_*` is dEQP holding us
         * to it.
         *
         * Both names then report the index they were bound to, and both
         * inputs read that one vertex attribute. */
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        bind_attrib(p, 3, "a_pos");
        bind_attrib(p, 3, "a_color");
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(info_log(p), "", "a link that succeeds writes no error");
        assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (3, 3));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn rebinding_and_relinking_moves_the_attributes_and_leaves_a_hole() {
        /* `dEQP-GLES2.functional.attribute_location.bind_relink_hole.*` from
         * the 8b5428a sweep. A binding takes effect at the NEXT link, and the
         * one before it must leave nothing behind: the case binds, links,
         * draws, then rebinds so a different index goes unused ("the hole"),
         * relinks and draws again. A location cached from the first link is
         * what it is built to catch. */
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        bind_attrib(p, 0, "a_pos");
        bind_attrib(p, 2, "a_color"); /* 1 is the hole */
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (0, 2));

        /* the binding changes; the linked program does NOT, until it relinks */
        bind_attrib(p, 3, "a_pos");
        bind_attrib(p, 1, "a_color"); /* 0 and 2 are the holes now */
        assert_eq!(
            (attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")),
            (0, 2),
            "glBindAttribLocation takes effect at the next link, not at the call"
        );

        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(
            (attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")),
            (3, 1),
            "the relink moves both, and nothing is left at the old indices"
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_attrib_location_errors() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls; a null name is rejected.
        unsafe {
            bind_attrib(p, MAX_VERTEX_ATTRIBS as GLuint, "a_pos");
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            bind_attrib(p, 0, "gl_Vertex");
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "the gl_ prefix is reserved");
            glBindAttribLocation(p, 0, core::ptr::null());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            bind_attrib(p + 1, 0, "a_pos");
            assert_ne!(gl.error(), GL_NO_ERROR);
        }
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 0);
        bind_attrib(p, MAX_VERTEX_ATTRIBS as GLuint - 1, "a_pos");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn one_binding_per_vertex_attribute_is_accepted() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        for i in 0..MAX_VERTEX_ATTRIBS {
            bind_attrib(p, i as GLuint, &std::format!("attr{i}"));
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds as usize, MAX_VERTEX_ATTRIBS);
    }

    /* ---- glGetProgramiv / glGetProgramInfoLog / glValidateProgram ---- */

    #[test]
    fn get_programiv_max_lengths_cover_the_longest_names() {
        let gl = fresh();
        let p = lit_program(&gl);
        let longest_uniform = "u_suns.sun[0].dimensionsInverted".len() as GLint;
        assert!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH) > longest_uniform, "includes the NUL");
        let p = gl.program("xlink.vert", "xlink.frag");
        assert!(get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH) > "a_pos".len() as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn get_programiv_unknown_pname_is_invalid_enum() {
        let gl = fresh();
        // SAFETY: plain GL calls; a null params is tolerated.
        unsafe {
            let p = glCreateProgram();
            let mut v: GLint = -7;
            glGetProgramiv(p, GL_COMPILE_STATUS, &mut v);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert_eq!(v, -7);
            glGetProgramiv(p, GL_LINK_STATUS, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR);
            glGetProgramiv(p + 1, GL_LINK_STATUS, &mut v);
            assert_ne!(gl.error(), GL_NO_ERROR);
            assert_eq!(v, -7);
        }
    }

    #[test]
    fn program_info_log_buffer_semantics() {
        let gl = fresh();
        // SAFETY: buf holds the announced sizes.
        unsafe {
            let p = glCreateProgram();
            glLinkProgram(p);
            let full = info_log(p);
            assert!(full.starts_with("link error: "), "{full}");

            let mut buf = [0x55u8; 16];
            let mut len: GLsizei = -1;
            glGetProgramInfoLog(p, 5, &mut len, buf.as_mut_ptr() as *mut GLchar);
            assert_eq!((len, &buf[..6]), (4, &b"link\0\x55"[..]));

            let mut buf = [0x55u8; 4];
            glGetProgramInfoLog(p, 0, &mut len, buf.as_mut_ptr() as *mut GLchar);
            assert_eq!((len, buf), (0, [0x55; 4]));

            glGetProgramInfoLog(p, 4, core::ptr::null_mut(), buf.as_mut_ptr() as *mut GLchar);
            assert_eq!(&buf, b"lin\0");
            assert_eq!(gl.error(), GL_NO_ERROR);

            len = -1;
            glGetProgramInfoLog(p, -1, &mut len, buf.as_mut_ptr() as *mut GLchar);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            assert_eq!(len, -1);
        }
    }

    #[test]
    fn successful_relink_clears_the_info_log() {
        let gl = fresh();
        let (p, _, f) = attached(&gl, "passthrough.vert", "texture.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glLinkProgram(p);
            assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
            glDetachShader(p, f);
            glAttachShader(p, gl.shader(GL_FRAGMENT_SHADER, "interp_color.frag"));
            glLinkProgram(p);
        }
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
        assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
        assert_eq!(info_log(p), "");
    }

    #[test]
    fn validate_status_follows_the_link_status() {
        let gl = fresh();
        let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls.
        unsafe {
            glValidateProgram(p);
            assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
            glLinkProgram(p);
            glValidateProgram(p);
            assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 1);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glValidateProgram(p + 100);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glValidateProgram(p + 1); /* a shader's name */
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    /* ---- the draw sees the blocks ---- */

    #[test]
    fn draw_receives_both_stage_blocks() {
        let gl = fresh();
        let p = gl.program("mvp.vert", "uniform_color.frag");
        let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        let m: Vec<f32> = (0..16).map(|i| i as f32 * 0.5).collect();
        // SAFETY: plain GL calls; the client vertex array outlives the draw.
        unsafe {
            use crate::gl::{draw::glDrawArrays, vertex::*};
            glUseProgram(p);
            glUniformMatrix4fv(loc(p, "u_mvp"), 1, GL_FALSE_B, m.as_ptr());
            glUniform4f(loc(p, "u_color"), 0.25, 0.5, 0.75, 1.0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let draws = gl.draws();
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].vs_uniforms, fbits(&m));
        assert_eq!(draws[0].fs_uniforms, fbits(&[0.25, 0.5, 0.75, 1.0]));
    }
    /* ---- upstream 7e76640 -------------------------------------------------------------------------- */

    #[test]
    fn every_es3_sampler_type_and_the_unsigned_types_take_integers() {
        for t in [
            GL_SAMPLER_3D,
            GL_SAMPLER_2D_SHADOW,
            GL_SAMPLER_2D_ARRAY,
            GL_SAMPLER_2D_ARRAY_SHADOW,
            GL_SAMPLER_CUBE_SHADOW,
            /* the integer samplers, set with glUniform1i like the others
             * (ES 3.0 2.11.5) */
            GL_INT_SAMPLER_2D,
            GL_INT_SAMPLER_3D,
            GL_INT_SAMPLER_CUBE,
            GL_INT_SAMPLER_2D_ARRAY,
            GL_UNSIGNED_INT_SAMPLER_2D,
            GL_UNSIGNED_INT_SAMPLER_3D,
            GL_UNSIGNED_INT_SAMPLER_CUBE,
            GL_UNSIGNED_INT_SAMPLER_2D_ARRAY,
            GL_UNSIGNED_INT,
            GL_UNSIGNED_INT_VEC2,
            GL_UNSIGNED_INT_VEC3,
            GL_UNSIGNED_INT_VEC4,
        ] {
            assert!(is_int_type(t as u16), "0x{t:x}");
        }
        assert!(!is_int_type(GL_FLOAT as u16));
    }

    /* ---- the sync to upstream e6c449c ------------------------------------ */

    #[test]
    fn a_uniform_under_either_stages_struct_instance_name_is_one_location() {
        /* upstream e0e804c: Qt Quick 3D's shaders declare their uniform block
         * as a struct instance the SPIR-V translation numbers per shader. */
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![uni("_69.qt_mvp", 0, 16, GL_FLOAT_MAT4, 1)]);
        set_table(&mut p.rfs, std::vec![uni("_661.qt_mvp", 0, 16, GL_FLOAT_MAT4, 1)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        assert_eq!(tab.count, 1, "one uniform, not two");
        assert_eq!((tab.u[0].vs_off, tab.u[0].fs_off), (0, 0));
        /* either name finds it, and so does the bare one */
        let locs = &tab.u[..tab.count as usize];
        for n in [&b"_69.qt_mvp"[..], b"_661.qt_mvp", b"qt_mvp"] {
            assert_eq!(find_location(&p, locs, n).map(|(i, _)| i), Some(0), "{}", Bytes(n));
        }
    }

    #[test]
    fn only_a_leading_underscore_digits_dot_counts_as_a_struct_instance() {
        assert_eq!(uniform_after_instance(b"_69.color"), b"color");
        assert_eq!(uniform_after_instance(b"light.color"), b"light.color");
        assert_eq!(uniform_after_instance(b"_x.color"), b"_x.color");
        assert_eq!(uniform_after_instance(b"_69color"), b"_69color");
        assert_eq!(uniform_after_instance(b"color"), b"color");
        assert!(!uniform_name_eq(b"light.color", b"fog.color"));
        assert!(uniform_name_eq(b"_1.a", b"_22.a"));
    }

    #[test]
    fn a_vertex_stage_sampler_keeps_its_own_unit() {
        /* upstream 0a57cc6: the unit a glUniform1i names for a vertex-only
         * sampler used to be dropped at link time. */
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![sampler("boneTex", 2)]);
        set_table(&mut p.rfs, std::vec![sampler("baseColor", 0)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
        let vs_loc = tab.u[..tab.count as usize]
            .iter()
            .position(|l| util::name_bytes(&location_ref(&p, l).name) == b"boneTex")
            .expect("the vertex sampler has a location");
        assert_eq!(tab.u[vs_loc].vs_binding1, 3, "binding 2 plus one");
        assert!(!tab.u[vs_loc].fs_sampler);
    }

    #[test]
    fn a_vertex_sampler_binding_beyond_the_sampler_count_fails_the_link() {
        let (mut p, mut tab, mut log) = blank();
        set_table(&mut p.rvs, std::vec![sampler("far", CAP_SAMPLERS as u8)]);
        assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
        let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
        assert!(text.contains("'far'"), "{text}");
    }

    /* ---- one name space for shader and program objects (GL ES 2.0 2.10),
     * as dEQP's negative_api.shader.* and negative_api.state.* ask for it. -- */

    /// A name nothing created is GL_INVALID_VALUE; a name of the other kind is
    /// GL_INVALID_OPERATION. Both errors have to exist, so the two kinds
    /// cannot be numbered from 1 each.
    #[test]
    fn a_shader_name_and_a_program_name_are_never_the_same_number() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        let (sh, pr) = unsafe { (glCreateShader(GL_VERTEX_SHADER), glCreateProgram()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_ne!(sh, pr);
        assert!(sh > 1 && pr > 1, "0 and 1 are never handed out: {sh}, {pr}");
        let c = gl.ctx();
        assert!(c.shader_ref(sh).is_some() && c.program_ref(sh).is_none());
        assert!(c.program_ref(pr).is_some() && c.shader_ref(pr).is_none());
    }

    /// The program entry points: a shader name is GL_INVALID_OPERATION, a name
    /// nothing created GL_INVALID_VALUE.
    #[test]
    fn the_program_entry_points_tell_a_shader_name_from_an_unknown_one() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        let sh = unsafe { glCreateShader(GL_VERTEX_SHADER) };
        let unknown = obj_name(MAX_PROGRAMS - 1, OBJ_PROGRAM); /* in range, never created */
        let calls: [(&str, &dyn Fn(GLuint)); 7] = [
            ("glLinkProgram", &|n| unsafe { glLinkProgram(n) }),
            ("glUseProgram", &|n| unsafe { glUseProgram(n) }),
            ("glValidateProgram", &|n| unsafe { glValidateProgram(n) }),
            ("glGetProgramiv", &|n| unsafe {
                let mut iv: GLint = 0;
                glGetProgramiv(n, GL_LINK_STATUS, &mut iv)
            }),
            ("glGetProgramInfoLog", &|n| unsafe {
                let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
                glGetProgramInfoLog(n, 32, &mut len, buf.as_mut_ptr())
            }),
            ("glAttachShader", &|n| unsafe { glAttachShader(n, sh) }),
            ("glBindAttribLocation", &|n| unsafe { glBindAttribLocation(n, 0, c"a".as_ptr()) }),
        ];
        for (name, call) in calls {
            call(sh);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name} of a shader name");
            call(unknown);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "{name} of a name nothing created");
        }
    }

    /// The mirror: the shader entry points on a program name.
    #[test]
    fn the_shader_entry_points_tell_a_program_name_from_an_unknown_one() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        let pr = unsafe { glCreateProgram() };
        let unknown = obj_name(super::super::context::MAX_SHADERS - 1, super::super::context::OBJ_SHADER);
        let src = c"void main(){}".as_ptr();
        let calls: [(&str, &dyn Fn(GLuint)); 5] = [
            ("glShaderSource", &|n| unsafe { shader::glShaderSource(n, 1, &src, core::ptr::null()) }),
            ("glCompileShader", &|n| unsafe { shader::glCompileShader(n) }),
            ("glGetShaderiv", &|n| unsafe {
                let mut iv: GLint = 0;
                shader::glGetShaderiv(n, GL_COMPILE_STATUS, &mut iv)
            }),
            ("glGetShaderInfoLog", &|n| unsafe {
                let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
                shader::glGetShaderInfoLog(n, 32, &mut len, buf.as_mut_ptr())
            }),
            ("glGetShaderSource", &|n| unsafe {
                let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
                shader::glGetShaderSource(n, 32, &mut len, buf.as_mut_ptr())
            }),
        ];
        for (name, call) in calls {
            call(pr);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name} of a program name");
            call(unknown);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "{name} of a name nothing created");
        }
    }

    /// `uniform_matrixfv_invalid_transpose`: ES 2.0 has no transposing upload
    /// at all, and the argument error comes before the program and location
    /// rules. ES 3.0 added it, so this is what the build reports.
    #[test]
    fn the_matrix_setters_take_transpose_only_where_the_version_has_it() {
        let gl = fresh();
        let p = setter_program(&gl);
        let m = [1.0f32; 16];
        // SAFETY: m holds one matrix.
        unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_TRUE_B, m.as_ptr()) };
        let want = if crate::REPORT_ES2 { GL_INVALID_VALUE } else { GL_NO_ERROR };
        assert_eq!(gl.error(), want);

        /* and it outranks the program: with none current, ES 2.0 still says
         * GL_INVALID_VALUE for the flag it cannot take */
        // SAFETY: plain GL calls; m holds one matrix.
        unsafe {
            glUseProgram(0);
            glUniformMatrix4fv(0, 1, GL_TRUE_B, m.as_ptr());
        }
        let want = if crate::REPORT_ES2 { GL_INVALID_VALUE } else { GL_INVALID_OPERATION };
        assert_eq!(gl.error(), want);
    }

    /* ---- dEQP-GLES2 state_query.shader.*: the object status queries ------- */

    /// `delete_status`: glDeleteShader / glDeleteProgram of an object that is
    /// still in use only FLAGS it (ES 3.0 2.12.1, 2.12.3). The object stays
    /// queryable, and GL_DELETE_STATUS reads GL_TRUE.
    #[test]
    fn a_deleted_but_still_used_object_stays_queryable_and_says_so() {
        let gl = fresh();
        let vs = gl.shader(GL_VERTEX_SHADER, "passthrough.vert");
        let fs = gl.shader(GL_FRAGMENT_SHADER, "uniform_color.frag");
        // SAFETY: plain GL calls on live handles.
        let prog = unsafe {
            let p = glCreateProgram();
            glAttachShader(p, vs);
            glAttachShader(p, fs);
            glLinkProgram(p);
            p
        };
        assert_eq!(get_iv(prog, GL_LINK_STATUS), GL_TRUE as GLint);
        assert_eq!(shader_iv(vs, GL_DELETE_STATUS), GL_FALSE as GLint);
        assert_eq!(shader_iv(fs, GL_DELETE_STATUS), GL_FALSE as GLint);
        assert_eq!(get_iv(prog, GL_DELETE_STATUS), GL_FALSE as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);

        // SAFETY: plain GL calls on live handles.
        unsafe {
            glUseProgram(prog);
            shader::glDeleteShader(vs);
            shader::glDeleteShader(fs);
            glDeleteProgram(prog);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "deleting an object in use is not an error");
        assert_eq!(shader_iv(vs, GL_DELETE_STATUS), GL_TRUE as GLint, "the vertex shader is still attached");
        assert_eq!(shader_iv(fs, GL_DELETE_STATUS), GL_TRUE as GLint, "the fragment shader is still attached");
        assert_eq!(get_iv(prog, GL_DELETE_STATUS), GL_TRUE as GLint, "the program is still current");
        assert_eq!(gl.error(), GL_NO_ERROR, "all three are still queryable");
    }

    /// `program_validate_status`: GL_VALIDATE_STATUS is what the LAST
    /// glValidateProgram decided, and GL_FALSE until one is called at all
    /// (ES 2.0 2.10 / table 6.20). It is not the link status.
    #[test]
    fn validate_status_is_what_gl_validate_program_decided() {
        let gl = fresh();
        let prog = gl.program("passthrough.vert", "uniform_color.frag");
        assert_eq!(get_iv(prog, GL_LINK_STATUS), GL_TRUE as GLint);
        assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_FALSE as GLint, "nothing has validated it yet");

        // SAFETY: plain GL call on a live program.
        unsafe { glValidateProgram(prog) };
        assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_TRUE as GLint, "a linked program validates");
        assert_eq!(gl.error(), GL_NO_ERROR);

        /* a program that never linked cannot validate */
        // SAFETY: plain GL calls.
        let empty = unsafe {
            let p = glCreateProgram();
            glValidateProgram(p);
            p
        };
        assert_eq!(get_iv(empty, GL_VALIDATE_STATUS), GL_FALSE as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);

        /* relinking clears it again: the new program was never validated */
        // SAFETY: plain GL call on a live program.
        unsafe { glLinkProgram(prog) };
        assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_FALSE as GLint, "a relink undoes the validation");
    }

    /// `active_attributes` / the uniform half of the same group:
    /// GL_ACTIVE_ATTRIBUTE_MAX_LENGTH and GL_ACTIVE_UNIFORM_MAX_LENGTH are the
    /// length of the longest name the program actually has, INCLUDING the NUL
    /// -- not the size of the buffer this implementation keeps names in. dEQP
    /// compares them against the names it declared, exactly.
    #[test]
    #[cfg(feature = "gpu-powervr")] /* the PowerVR table's own shaders */
    fn the_max_name_lengths_are_the_longest_name_not_the_buffer() {
        let gl = fresh();
        let p = gl.program("main.vert", "fill_color.frag");
        let mut buf = [0 as GLchar; 128];
        let (mut len, mut size, mut ty) = (0 as GLsizei, 0 as GLint, 0 as GLenum);

        let n_attr = get_iv(p, GL_ACTIVE_ATTRIBUTES);
        let n_unif = get_iv(p, GL_ACTIVE_UNIFORMS);
        assert!(n_attr > 0 && n_unif > 0, "the fixture program has both");

        let mut longest_attr = 0usize;
        for i in 0..n_attr as GLuint {
            // SAFETY: buf holds 128 chars; the out pointers are one value each.
            unsafe { glGetActiveAttrib(p, i, 128, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            longest_attr = longest_attr.max(len as usize);
        }
        let mut longest_unif = 0usize;
        for i in 0..n_unif as GLuint {
            // SAFETY: as above.
            unsafe { glGetActiveUniform(p, i, 128, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            longest_unif = longest_unif.max(len as usize);
        }
        assert!(longest_attr > 0 && longest_unif > 0, "the names are not empty");

        assert_eq!(
            get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH),
            longest_attr as GLint + 1,
            "the longest attribute name plus its NUL"
        );
        assert_eq!(
            get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH),
            longest_unif as GLint + 1,
            "the longest uniform name plus its NUL"
        );

        /* a program that has not linked has no active anything, so both are 0 */
        // SAFETY: plain GL call.
        let empty = unsafe { glCreateProgram() };
        assert_eq!(get_iv(empty, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH), 0);
        assert_eq!(get_iv(empty, GL_ACTIVE_UNIFORM_MAX_LENGTH), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// dEQP `negative_api.shader.get_uniform_location`, the check the board
    /// still fails: a program name that was never generated is
    /// GL_INVALID_VALUE, not GL_INVALID_OPERATION. dEQP passes -2, which
    /// arrives as 0xFFFFFFFE.
    #[test]
    fn a_program_name_never_generated_is_invalid_value_everywhere() {
        let gl = fresh();
        /* -2 as dEQP passes it, and -1, which is the other kind's low bit */
        for name in [0xFFFF_FFFEu32, 0xFFFF_FFFFu32, 12345, 4242] {
            // SAFETY: plain GL calls; the out pointers hold one value each.
            unsafe { glGetUniformLocation(name, c"test".as_ptr()) };
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetUniformLocation({name:#x})");

            // SAFETY: as above.
            unsafe { glGetAttribLocation(name, c"test".as_ptr()) };
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetAttribLocation({name:#x})");

            let mut v: GLfloat = 0.0;
            // SAFETY: `v` holds one value.
            unsafe { glGetUniformfv(name, 0, &mut v) };
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetUniformfv({name:#x})");
        }

        /* and the contrast: a name that IS a live object of the other kind is
         * GL_INVALID_OPERATION, which is the distinction dEQP is checking */
        // SAFETY: plain GL calls.
        let sh = unsafe { crate::gl::shader::glCreateShader(GL_VERTEX_SHADER) };
        // SAFETY: as above.
        unsafe { glGetUniformLocation(sh, c"test".as_ptr()) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a shader name is the other kind");

        /* an existing program that has not linked is GL_INVALID_OPERATION too */
        // SAFETY: plain GL calls.
        let empty = unsafe { glCreateProgram() };
        // SAFETY: as above.
        unsafe { glGetUniformLocation(empty, c"test".as_ptr()) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a program that has not linked");
    }

    /// The whole object-name rule, over every entry point that takes one.
    ///
    /// GL ES 2.0 2.10 splits two errors that are easy to collapse into each
    /// other: a name that was NEVER GENERATED is GL_INVALID_VALUE, while a
    /// generated name of the WRONG KIND is GL_INVALID_OPERATION. dEQP checks
    /// the difference on nearly every one of these, so this is the net.
    #[test]
    fn every_object_name_entry_point_splits_invalid_value_from_invalid_operation() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        let (sh, pr) = unsafe { (shader::glCreateShader(GL_VERTEX_SHADER), glCreateProgram()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* in range but never generated, of each kind, plus dEQP's own -2/-1 */
        let unknown_prog = obj_name(MAX_PROGRAMS - 1, OBJ_PROGRAM);
        let unknown_shad = obj_name(super::super::context::MAX_SHADERS - 1, super::super::context::OBJ_SHADER);
        let src = c"void main(){}".as_ptr();

        /* takes a PROGRAM: a shader name is the wrong kind, an ungenerated
         * name of either kind was never an object at all */
        let prog_calls: [(&str, &dyn Fn(GLuint)); 12] = [
            ("glLinkProgram", &|n| unsafe { glLinkProgram(n) }),
            ("glUseProgram", &|n| unsafe { glUseProgram(n) }),
            ("glValidateProgram", &|n| unsafe { glValidateProgram(n) }),
            ("glDeleteProgram", &|n| unsafe { glDeleteProgram(n) }),
            ("glGetProgramiv", &|n| unsafe {
                let mut v: GLint = 0;
                glGetProgramiv(n, GL_LINK_STATUS, &mut v)
            }),
            ("glGetProgramInfoLog", &|n| unsafe {
                let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
                glGetProgramInfoLog(n, 32, &mut l, b.as_mut_ptr())
            }),
            ("glBindAttribLocation", &|n| unsafe { glBindAttribLocation(n, 0, c"a".as_ptr()) }),
            ("glGetAttribLocation", &|n| unsafe {
                glGetAttribLocation(n, c"a".as_ptr());
            }),
            ("glGetUniformLocation", &|n| unsafe {
                glGetUniformLocation(n, c"u".as_ptr());
            }),
            ("glGetActiveAttrib", &|n| unsafe {
                let (mut l, mut sz, mut ty, mut b) = (0 as GLsizei, 0 as GLint, 0 as GLenum, [0 as GLchar; 32]);
                glGetActiveAttrib(n, 0, 32, &mut l, &mut sz, &mut ty, b.as_mut_ptr())
            }),
            ("glGetAttachedShaders", &|n| unsafe {
                let (mut c_, mut out) = (0 as GLsizei, [0 as GLuint; 4]);
                glGetAttachedShaders(n, 4, &mut c_, out.as_mut_ptr())
            }),
            ("glGetUniformfv", &|n| unsafe {
                let mut v: GLfloat = 0.0;
                glGetUniformfv(n, 0, &mut v)
            }),
        ];
        for (name, call) in prog_calls {
            call(sh);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}: a live shader name is the wrong kind");
            for bad in [unknown_prog, unknown_shad, 0xFFFF_FFFE, 0xFFFF_FFFF, 4242] {
                call(bad);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "{name}({bad:#x}): never generated");
            }
        }

        /* takes a SHADER: the mirror */
        let shad_calls: [(&str, &dyn Fn(GLuint)); 6] = [
            ("glShaderSource", &|n| unsafe { shader::glShaderSource(n, 1, &src, core::ptr::null()) }),
            ("glCompileShader", &|n| unsafe { shader::glCompileShader(n) }),
            ("glDeleteShader", &|n| unsafe { shader::glDeleteShader(n) }),
            ("glGetShaderiv", &|n| unsafe {
                let mut v: GLint = 0;
                shader::glGetShaderiv(n, GL_COMPILE_STATUS, &mut v)
            }),
            ("glGetShaderInfoLog", &|n| unsafe {
                let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
                shader::glGetShaderInfoLog(n, 32, &mut l, b.as_mut_ptr())
            }),
            ("glGetShaderSource", &|n| unsafe {
                let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
                shader::glGetShaderSource(n, 32, &mut l, b.as_mut_ptr())
            }),
        ];
        for (name, call) in shad_calls {
            call(pr);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}: a live program name is the wrong kind");
            for bad in [unknown_prog, unknown_shad, 0xFFFF_FFFE, 0xFFFF_FFFF, 4242] {
                call(bad);
                assert_eq!(gl.error(), GL_INVALID_VALUE, "{name}({bad:#x}): never generated");
            }
        }

        /* the two that take BOTH, one argument at a time */
        // SAFETY: plain GL calls.
        unsafe {
            glAttachShader(unknown_prog, sh);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glAttachShader: the program was never generated");
            glAttachShader(pr, unknown_shad);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glAttachShader: the shader was never generated");
            glAttachShader(sh, sh);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "glAttachShader: a shader name where a program goes");
            glDetachShader(unknown_prog, sh);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glDetachShader: the program was never generated");
            glDetachShader(pr, unknown_shad);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "glDetachShader: the shader was never generated");
        }

        /* glIs* never raise: they answer false for anything that is not one */
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsProgram(unknown_prog), GL_FALSE_B);
            assert_eq!(glIsProgram(sh), GL_FALSE_B, "a shader is not a program");
            assert_eq!(shader::glIsShader(unknown_shad), GL_FALSE_B);
            assert_eq!(shader::glIsShader(pr), GL_FALSE_B, "a program is not a shader");
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "glIs* raise nothing");
    }
}
