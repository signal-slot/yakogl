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
    CAP_TEXTURE_UNITS, MAX_ATTRIB_BINDS, MAX_CONTEXTS, MAX_PROGRAMS, MAX_SHARE_GROUPS, MAX_UNIFORM_DWORDS,
    MAX_VERTEX_ATTRIBS, OBJ_PROGRAM,
};
use super::draw;
use super::heap_name::{self, HeapName};
use super::high_water::{self, Table};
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
/// more than 255. A build with a short program table (`YAKOGL_MAX_PROGRAMS`)
/// still holds the most one program can have, so a program alone always
/// links.
const LOC_POOL: usize = if MAX_PROGRAMS * 255 > PROG_MAX_UNIFORMS { MAX_PROGRAMS * 255 } else { PROG_MAX_UNIFORMS };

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

/// File-static state of this module, per share group and program.
struct ProgState {
    /// Each program's range of its context's location pool.
    loc: [[LocRange; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    pool: [LocPool; MAX_SHARE_GROUPS],
    /// The table the link in progress builds.
    building: [ProgLocTable; MAX_SHARE_GROUPS],
    /// The active uniform blocks of each program (glLinkProgram).
    blocks: [[ProgBlocks; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    log: [[[u8; INFO_LOG_SIZE]; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// glDeleteProgram of a program that is current in a context of the
    /// group: flagged (DELETE_STATUS true, still a program) until no context
    /// has it current and no active transform feedback object uses it
    /// (GL ES 3.0 2.12.3 and 2.15.2, [`in_use`]).
    delete_pending: [[bool; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// What the last glValidateProgram decided (GL_VALIDATE_STATUS). GL says
    /// the initial value is GL_FALSE and that a link resets it: it is the
    /// answer of a command that was run, not a property of the program, so it
    /// cannot be derived from the link status.
    validated: [[bool; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// How many varyings glTransformFeedbackVaryings asked the next link
    /// to capture (interleaved). This GPU path captures none, so a link
    /// with any fails (`glLinkProgram`).
    tf_varyings: [[u32; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// GL_PROGRAM_BINARY_RETRIEVABLE_HINT as glProgramParameteri last set
    /// it (GL_FALSE at creation); only stored and answered, as no binary
    /// format exists to retrieve into.
    binary_retrievable: [[bool; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// The last link compiled the vertex shader again with the attribute
    /// layout (`attrib_layout`): its record has one row per active location,
    /// so an aliased name may have no row, and glGetAttribLocation answers
    /// a bound name from the bindings.
    relinked: [[bool; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// The last link's vertex shader says `#version 300 es`: its uniforms
    /// follow ES 3.0 2.12.6 to the letter (`setter_accepts`).
    es300: [[bool; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// With `relinked`: the program's own copy of the ACTIVE entries of the
    /// map the link decided (declared order, each with its location and
    /// declared type), from which GL_ACTIVE_ATTRIBUTES, glGetActiveAttrib,
    /// glGetAttribLocation and GL_ACTIVE_ATTRIBUTE_MAX_LENGTH answer: the
    /// record's rows are one per active location, so two names on one
    /// location have one row between them. A heap block (`util::malloc`),
    /// null when not relinked or when the compile did not describe its
    /// declared attributes (`gl_type` 0), in which case the rows answer.
    active_attribs: [[*mut ActiveAttribs; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
    /// glBindAttribLocation's names the 32-byte `GlAttribBind::name` field
    /// cannot hold whole, by bind index ([`Binds`]): a heap block
    /// (`util::malloc`) of [`MAX_ATTRIB_BINDS`] names, null while the
    /// program has no such name.
    bind_longs: [[*mut [HeapName; MAX_ATTRIB_BINDS]; MAX_PROGRAMS]; MAX_SHARE_GROUPS],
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
            buf.last_use =
                draw::stamp_over(buf.last_use, draw::draw_stamp(draw::StampAt::Buffer { group, bi: bi as u16 }));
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
/// Give back everything this file and `tf` keep for program slot `h` of
/// `group` outside its `GlProgram`: its range of the location pool, its
/// heap blocks (the active attribute list of a relink, the long bind names,
/// the transform feedback names and rows) and every per-program answer
/// (info log, flags, counts). The slot then reads as one never used.
///
/// The one place a program's side state ends: glCreateProgram takes a slot
/// through it, a destroyed program leaves through it, and so does every
/// live program of a share group whose last context goes
/// (`context::group_release_with`). Until issue #31259 each of the three
/// had its own list; the group's had none, so its blocks stayed on the heap
/// and the next group at the index found the old flags and lists.
pub(super) fn slot_state_release(group: u8, h: usize) {
    let g = group as usize;
    // SAFETY: single-threaded by contract; no caller holds a reference to STATE.
    let st = unsafe { STATE.get() };
    st.loc_release(g, h);
    st.blocks[g][h].count = 0;
    st.log[g][h][0] = 0;
    st.delete_pending[g][h] = false;
    st.validated[g][h] = false;
    st.tf_varyings[g][h] = 0;
    st.binary_retrievable[g][h] = false;
    st.relinked[g][h] = false;
    st.es300[g][h] = false;
    drop_active_attribs(&mut st.active_attribs[g][h]);
    drop_bind_longs(&mut st.bind_longs[g][h]);
    super::tf::program_reset(group, obj_name(h, OBJ_PROGRAM));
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
            high_water::took(Table::Programs, c.group);
            slot_state_release(c.group, h);
            return obj_name(h, OBJ_PROGRAM);
        }
    }
    /* Every slot is a program. GL_OUT_OF_MEMORY alone reads as "the heap is
     * full", so the log names the limit and the build option that sets it
     * (as eglCreateContext does for contexts). */
    glog!(
        "glCreateProgram: all {} programs are in use (the build option YAKOGL_MAX_PROGRAMS is {}; slot 0 is never a program): GL_OUT_OF_MEMORY",
        MAX_PROGRAMS - 1,
        MAX_PROGRAMS
    );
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

/// The map of a link whose bindings reorder the active attributes, for the
/// Mali; None when nothing moved out of order (or the layout cannot be
/// told without a compile).
///
/// The Mali numbers the vertex inputs it loads (`LD_ATTR_IMM`) by their
/// rank among the locations read, as Mesa's `st_nir_assign_vs_in_locations`
/// does: a move that keeps the order keeps the numbers (the draw finds the
/// buffers through `attrib_app_index`), a reorder does not. The map places
/// each active attribute where the GL places it without a compile
/// ([`build_attrib_indices`]): a bound one at its binding, an unbound one
/// at the compile's location. Then every location the GL reports stays as
/// it was, and only the numbering of the loads follows the locations. None
/// as well when that placement overlaps (an unbound attribute on a bound
/// one's location: aliasing the draw already serves) or an attribute has
/// no row of the compile ([`layout_differs`]' reason). At most 16 x 16
/// comparisons of the rows the link already walked; no compile.
fn reorder_map(
    p: &GlProgram,
    longs: &[HeapName],
    explicit: &ExplicitAttribs,
    layout: &Layout<'_>,
) -> Option<ShcAttribMap> {
    let n = (p.rvs.num_attribs as usize).min(p.rvs.attribs.len());
    let base = |name: &[u8]| {
        (0..n).filter(|&i| shaderc::attrib_name(&p.rvs, i) == name).map(|i| p.rvs.attribs[i].location).min()
    };
    let mut map = layout.map;
    const LOCS: usize = context::MAX_VERTEX_ATTRIBS;
    let mut taken = [false; LOCS];
    let mut placed = [(0u8, 0u8); SHC_MAX_DECLARED_ATTRIBS];
    let mut m = 0;
    let count = (map.count as usize).min(map.b.len());
    for (d, name) in map.b[..count].iter_mut().zip(layout.names).filter(|(d, _)| attrib_is_active(d)) {
        let b = base(name)?;
        let at = explicit.get(name).or(bound_index(p, longs, name)).unwrap_or(b);
        let end = at as usize + d.columns.max(1) as usize;
        if end > LOCS || taken[at as usize..end].iter().any(|t| *t) {
            return None;
        }
        taken[at as usize..end].iter_mut().for_each(|t| *t = true);
        d.location = at;
        placed[m] = (b, at);
        m += 1;
    }
    let placed = &placed[..m];
    placed.iter().any(|&(b1, l1)| placed.iter().any(|&(b2, l2)| b1 < b2 && l1 > l2)).then_some(map)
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
/// shader's compile left its inputs to the link (`layout_at_link`), the
/// bindings alias, or (the Mali) they reorder the attributes, compile it
/// again with the layout and make that the program's vertex shader.
/// Ok(Some(its active attributes)) when it did; Err after writing the link
/// error (the compiler's own log included). A reorder alone is never a link
/// error: when that compile fails the compile's own shader stays.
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
    let mut layout = attrib_layout(p, longs, &p.rvs, explicit, log).map_err(|()| LinkFailure::Error)?;
    /* A shader with layout(location) qualifiers has its unqualified inputs
     * counted on from the qualified ones by the compiler, which may land on a
     * location a later qualifier or a binding takes: the layout is decided
     * here whenever it differs from what the compile placed. */
    let moved = !explicit.is_empty() && layout_differs(p, &layout);
    /* the Mali numbers its attribute loads by location order
     * ([`reorder_map`]); Mesa's link compiles with the bound locations, so
     * a binding that reorders the attributes compiles the vertex shader
     * again, at the locations the GL already reports. A binding that keeps
     * the order costs only the comparison. The other back ends answer the
     * draw through `attrib_app_index` and keep the compile's shader. */
    let must = deferred || layout.aliases || moved;
    if !must {
        match cfg!(feature = "gpu-mali").then(|| reorder_map(p, longs, explicit, &layout)).flatten() {
            Some(map) => layout.map = map,
            None => return Ok(None),
        }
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
        if !must {
            return Ok(None);
        }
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
    if rc != 0 && !must {
        /* a reorder alone: the compile's shader draws right with its own
         * numbering, so a map the back end does not take (it lists only
         * the read attributes, and the source declares more:
         * dEQP bind_aliasing.max_inactive_*) keeps it, as before */
        return Ok(None);
    }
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
///
/// The record it builds fetches what its code reads, and a varying the
/// fragment shader does not read takes the attributes only it read out of
/// the code (the PowerVR's link, #29942). Those stay active attributes of
/// the program (ES 2.0 2.10.4, #31408): then Ok(Some(the shader's own
/// active attributes)), kept by the caller as the program's
/// (`active_attribs`), and the GL answers from them.
fn link_vs_for_fs(
    p: &mut GlProgram,
    longs: &[HeapName],
    explicit: &ExplicitAttribs,
    vs_src: *const c_char,
    log: &mut [u8; INFO_LOG_SIZE],
) -> Result<Option<ActiveAttribs>, LinkFailure> {
    let Some(relink) = shaderc::backend().and_then(|b| b.compile_vs_linked) else {
        return Ok(None);
    };
    if vs_src.is_null() {
        /* no source to build from: the shader's own is the program's, and
         * the back end's link rules say whether that pairs */
        return Ok(None);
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
        1 => Ok(None),
        0 => {
            /* read from the shader's own record before it goes */
            let own = dropped_attribs(&p.rvs, &out).then(|| own_active_attribs(p, longs, explicit)).flatten();
            shaderc::release_shader(&p.rvs);
            p.rvs = out;
            Ok(own)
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

/// Does the program's vertex shader `linked` lack an attribute the shader's
/// own record `own` has a row for (by whole name)?
fn dropped_attribs(own: &ShcShader, linked: &ShcShader) -> bool {
    let rows = |sh: &ShcShader| (sh.num_attribs as usize).min(sh.attribs.len());
    (0..rows(own)).any(|i| {
        let name = shaderc::attrib_name(own, i);
        !(0..rows(linked)).any(|j| shaderc::attrib_name(linked, j) == name)
    })
}

/// The active attributes of the shader's own record (`p.rvs`, compiled
/// with no link), one entry per attribute in row order (a matrix's further
/// columns are no entry), each at the generic index glGetAttribLocation
/// gives a record row ([`build_attrib_indices`]): its binding unless the
/// shader places it (`explicit`), else its own location. None when a row
/// carries no `gl_type` or the heap has no room for a long name: then the
/// record's rows answer, as before.
fn own_active_attribs(p: &GlProgram, longs: &[HeapName], explicit: &ExplicitAttribs) -> Option<ActiveAttribs> {
    let rvs = &p.rvs;
    let rows = (rvs.num_attribs as usize).min(rvs.attribs.len());
    let mut out = ActiveAttribs { map: ShcAttribMap::ZERO, long: [HeapName::NONE; SHC_MAX_DECLARED_ATTRIBS] };
    for i in (0..rows).filter(|&i| attrib_is_whole(p, i)) {
        let a = &rvs.attribs[i];
        if a.gl_type == 0 {
            return None;
        }
        let name = shaderc::attrib_name(rvs, i);
        let location =
            if explicit.get(name).is_some() { a.location } else { bound_index(p, longs, name).unwrap_or(a.location) };
        let k = out.map.count as usize;
        let d = out.map.b.get_mut(k)?;
        *d = ShcAttribBinding {
            name: a.name,
            location,
            columns: gl_type_shape(a.gl_type).0.max(1) as u8,
            gl_type: a.gl_type,
            active: 1,
            decl: shaderc::attrib_decl(rvs, i),
        };
        out.long[k] = heap_name::keep(&mut d.name, name).ok()?;
        out.map.count += 1;
    }
    Some(out)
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
        p.num_vertex_inputs = 0;
        p.free_uniforms();
    }
    st.log[ctx][obj_index(program)][0] = 0;
    st.loc_release(ctx, obj_index(program));
    st.blocks[ctx][obj_index(program)].count = 0;
    draw::invalidate_program(c, program);
}

/// A load of a program binary that was refused (`glProgramBinary`): the
/// program is unlinked as a failed link leaves it, and the info log holds
/// `why`. No link runs.
///
/// # Safety
/// Called from a GL entry point with `c` the current context.
#[cfg(not(feature = "report-es2"))] // only the program binary's load calls it, which a report-es2 build lacks
pub(super) unsafe fn link_refused(c: &mut GlContext, program: GLuint, why: &str) {
    link_reset(c, program);
    // SAFETY: single-threaded by contract; taken once here.
    let st = STATE.get();
    write_log(&mut st.log[c.group as usize][obj_index(program)], format_args!("link error: {}", why));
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
    let mut for_fs = None;
    let relinked = link_attrib_layout(ctx, program, p, vs_src, &explicit, log).and_then(|r| match r {
        None => link_vs_for_fs(p, bind_longs(ctx, program), &explicit, vs_src, log).map(|own| {
            for_fs = own;
            None
        }),
        some => Ok(some),
    });
    drop(captures);
    match relinked? {
        /* the vertex shader for the fragment shader (with a map, the
         * attribute relink's call carried the fragment shader already):
         * done above; when its code dropped an attribute the shader reads,
         * the shader's own active attributes are the program's */
        None => {
            if let Some(own) = for_fs {
                keep_active_attribs(&mut st.active_attribs[ctx][obj_index(program)], own);
            }
        }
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
    let fs_tail = context::BLEND_CONSTS_DWORDS + shaderc::COMPILER_CONSTANTS_MAX;
    // SAFETY: plain C heap allocations (at least one dword each, like the C);
    // the program owns them until free_uniforms. Zeroed f32s are 0.0.
    unsafe {
        /* + COMPILER_CONSTANTS_MAX: GlProgram::append_constants */
        p.vs_uniforms = util::calloc(vdw.max(1) + shaderc::COMPILER_CONSTANTS_MAX, 4) as *mut f32;
        /* + BLEND_CONSTS_DWORDS: a blend variant's block is the shader's
         * uniforms followed by glBlendColor, and the backend snapshots the
         * whole variant block out of this array (see GlProgram). */
        p.fs_uniforms = util::calloc(fdw + fs_tail, 4) as *mut f32;
    }
    if p.vs_uniforms.is_null() || p.fs_uniforms.is_null() {
        p.free_uniforms();
        write_log(log, format_args!("link error: out of memory for the uniform blocks"));
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return Err(LinkFailure::Refused(-util::ENOMEM));
    }
    p.vs_uniform_cap = vdw as u16;
    p.fs_uniform_cap = fdw as u16;
    p.fs_uniform_alloc = (fdw + fs_tail) as u16;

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
                "link error: this context's programs hold more than {} uniform locations between them (the build option YAKOGL_MAX_PROGRAMS sizes this pool)",
                LOC_POOL
            ),
        );
        /* a limit of this library, not of the program (GL's per-program
         * limits were checked above) */
        return Err(LinkFailure::Refused(-util::ENOSPC));
    }
    draw::keep_vertex_inputs(p);
    draw::keep_sampler_facts(p);
    p.linked = true;
    Ok(())
}

/// Destroy a program object: its GPU state, location table and blocks.
unsafe fn destroy_program(c: &mut GlContext, program: GLuint) {
    draw::release_program(c, program);
    #[cfg(not(feature = "report-es2"))]
    super::program_binary::forget(c.group, program);
    slot_state_release(c.group, obj_index(program));
    let (vs, fs) = (c.objs().programs[obj_index(program)].vs, c.objs().programs[obj_index(program)].fs);
    c.objs().programs[obj_index(program)].free_uniforms();
    shaderc::release_shader(&c.objs().programs[obj_index(program)].rvs);
    shaderc::release_shader(&c.objs().programs[obj_index(program)].rfs);
    // SAFETY: every field of GlProgram is valid when all-zero.
    core::ptr::write_bytes(&mut c.objs().programs[obj_index(program)] as *mut GlProgram, 0, 1);
    high_water::gave(Table::Programs, c.group);
    /* destroying a program detaches its shaders: one glDeleteShader flagged may go now */
    for s in [vs, fs] {
        if s != 0 {
            shader::release_if_orphaned(c, s);
        }
    }
}

/// Whether `program` is current in any live context of `c`'s share group, or
/// is the program of an active transform feedback object of one: a resumed
/// capture needs it (ES 3.0 2.15.2). A walk of the context pool: for the
/// calls that delete or leave a program, not for a draw.
fn in_use(c: &GlContext, program: GLuint) -> bool {
    c.cur_program == program
        || (0..MAX_CONTEXTS as u8)
            .filter(|&i| i != c.index)
            .filter_map(context::pool_context)
            .any(|o| o.group == c.group && o.cur_program == program)
        || super::tf::program_in_use(c, program)
}

/// `c` has ended a use of `program` (0: none): it goes now when
/// glDeleteProgram flagged it and that was the last use ([`in_use`]).
pub(super) fn release_flagged(c: &mut GlContext, program: GLuint) {
    if program == 0 {
        return;
    }
    // SAFETY: single-threaded by contract; the callers hold no reference to STATE.
    let flagged = unsafe { STATE.get() }.delete_pending[c.group as usize][obj_index(program)];
    if flagged && !in_use(c, program) {
        // SAFETY: a live program of the group: one that is in use is only flagged.
        unsafe { destroy_program(c, program) };
    }
}

/// Make `next` (0: none) the current program of `c`, and release the one it
/// leaves ([`release_flagged`]). glUseProgram, and a context that is destroyed
/// (`context::destroy_with`).
pub(super) fn set_current(c: &mut GlContext, next: GLuint) {
    let prev = core::mem::replace(&mut c.cur_program, next);
    if prev != next {
        release_flagged(c, prev);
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
    set_current(c, program);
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

    /// The values' bytes.
    fn bytes(self) -> *const u8 {
        match self {
            Values::Floats(p) => p.cast(),
            Values::Ints(p) => p.cast(),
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
    /* elements that are stored as they come and lie one after the other (an
     * array of vec4, a scalar): one copy a stage */
    if k.mat == 0 && k.base != Base::Bool && (n == 1 || e.stride as usize == per) {
        let words = n * per;
        let (vb, fb) = p.blocks_mut();
        let fits = |b: &[f32], off: i32| off < 0 || off as usize + words <= b.len();
        if fits(vb, e.vs_off) && fits(fb, e.fs_off) {
            for (b, off) in [(vb, e.vs_off), (fb, e.fs_off)] {
                if off >= 0 {
                    let to = b[off as usize..][..words].as_mut_ptr().cast::<u8>();
                    // SAFETY: `words` words of the block, just sliced; the
                    // caller's `count` elements are at least the `n` read, and
                    // the program's block is not the application's memory.
                    core::ptr::copy_nonoverlapping(values.bytes(), to, 4 * words);
                }
            }
            return;
        }
    }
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
    if in_use(c, program) {
        /* GL ES 3.0 2.12.3: flagged; it goes with its last use */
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
mod tests;
