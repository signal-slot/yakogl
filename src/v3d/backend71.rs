// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

//! The V3D 7.1 (Raspberry Pi 5, BCM2712 D0, V3D 7.1.10) job assembly the 7.1
//! GL table calls (docs/notes/v3d71-gl-table.md sections 2 to 6): the init
//! identity check and, per frame, the admission, the clear plan, the
//! depth/stencil decision, the uniform streams, the D0 shader record and the
//! attribute records, then the C job builder `driver/src/v3d/v3d_job71.c`.
//!
//! Self-contained: no `crate::` path. The siblings are reached as
//! `super::{admit71, attr71, clearplan71, ffi71, fill71, ident71, record71,
//! rt71, uniform71, zskeep71}` (and, through admit71 and fill71, `format71`,
//! `limits71`, `draw71` and `prim71`):
//! the same names a test gives them when it includes the files with
//! `#[path]` at its crate root (tests/v3d71_backend71.rs). Nothing hooks this
//! module into `src/v3d/mod.rs` yet; that, the `gpu-v3d71` feature and the
//! table glue are the next item (backend71).
//!
//! # What it takes and what it leaves to others
//!
//! The GL frame and draw state arrive already mapped to the `ffi71`
//! descriptors (`V3dJob71Target`, `V3dJob71State`, the programs): that
//! mapping is `fill71`'s, not repeated here. Next to the descriptors the
//! caller gives the GL-level facts the pure modules decide on: the frame's
//! GL formats and buffer uses ([`admit71::Frame`]), the `glClear` that opens
//! the job ([`clearplan71::ClearIn`]), and the depth/stencil history and use
//! ([`ZsKeep71`]). [`assemble`] then
//!
//! 1. admits the frame (`admit71::admit_frame`: size, target count, formats,
//!    limits71's tile size) and checks the descriptor against it;
//! 2. plans the clear (`clearplan71::plan_clear`): a full clear is the
//!    tile-buffer clear (`Clear Render Targets`, packet 25) with each target's
//!    clear value packed by `rt71::clear_words71`; a masked or scissored
//!    clear (a clear draw) and a clear that must open a new job are refused by
//!    name on this path: they take the fill71 path below;
//! 3. decides the depth and stencil loads, stores and clear values
//!    (`zskeep71::decide`) into `V3dJob71Clear`;
//! 4. per draw: fills the three uniform streams (`uniform71::fill` with the
//!    program's uniform list, its GL uniform block and the viewport), plans the
//!    attribute records without a default-attribute BO (`attr71::plan` via
//!    `admit71::admit_draw`, the GFXH-930 dummy record at the indirect
//!    buffer's first byte) and describes the D0 draw-index record
//!    (`record71::describe` on the identity's revision);
//! 5. hands the descriptors to a [`Builder71`] (in the table the C builder
//!    through [`CBuilder71`]), and
//! 6. checks what the builder wrote against step 4: the tile size against
//!    limits71's, each uniform stream, each 32-byte record and each 16-byte
//!    attribute record byte for byte. A difference is a named refusal: the job
//!    must not be submitted.
//!
//! # fill71's jobs
//!
//! The GL table's own path is [`assemble_view`]: `fill71::fill_each` maps a
//! flush (its `glClear`s and draws in GL order) to one `JobView` per job,
//! handed to a sink, with the clear draws (Mesa's blitter clear: fill71's
//! clear quad) among the draws and a new job wherever a whole clear follows
//! queued draws. Inside the sink, `assemble_view` admits the framebuffer
//! again for limits71's tile size, turns each `DrawView` into a [`Draw71`]
//! ([`draw_of_view`]: arrays or 8, 16 or 32-bit indices; the rest is
//! refused by name, [`FILLED_REFUSALS`]) and runs steps 4 to 6 with fill71's
//! `V3dJob71Clear`.
//!
//! # Lent storage (no allocator)
//!
//! The product library has no allocator (docs/notes/v3d71-nostd.md, item
//! N6), so the job's storage is the caller's: a [`Lent71`] lends the stream
//! pool the predicted uniform streams are filled into ([`LentPlan71`]'s
//! [`Span71`]s index it), one plan slot and one layout slot per draw. The
//! builder ([`LentBuilder71`]) writes each draw's layout into its slot and
//! takes the draws as [`Draws71`] (the views themselves, nothing copied
//! into a list). Storage too small for a job is a named refusal
//! ([`LENT_REFUSALS`]); the caller flushes or refuses.
//!
//! The owned forms stay for the host tests (`host-test` only), with their
//! names and signatures: [`assemble`], [`assemble_filled`] (over a
//! `fill71::FilledJob`), [`plan_draw`], [`check_draw`], [`draw_of`],
//! [`DrawPlan71`], [`Built71`], [`Builder71`]. Each runs the lent core over
//! storage of the job's own size; [`Lend71`] runs a [`Builder71`] as a
//! [`LentBuilder71`]. The six gl_test shapes and the 4- and 8-target clears
//! assemble this way (tests/v3d71_backend71_shapes.rs against
//! tools/v3d/pi5/gl_*.clif); tests/v3d71_backend71_lent.rs checks that the
//! lent form writes the same bytes.
//!
//! Every refusal is an [`admit71::Refusal`] (module and reason), the
//! modules' own text where they have one; this module's own are tagged
//! `backend71`, the builder's `v3d_job71`.

use super::admit71::reason;
use super::{admit71, attr71, clearplan71, ffi71, fill71, ident71, limits71, record71, rt71, uniform71, zskeep71};

pub use admit71::Refusal;

/// The Pi 5 kernel's buffer granule: the tile allocation size is rounded up
/// to it (`v3d_job71_alloc_sizes`).
pub const PAGE_SIZE: u32 = 16 * 1024;

fn refuse(module: &'static str, why: impl core::fmt::Display) -> Refusal {
    Refusal { module, reason: reason(format_args!("{why}")) }
}

fn own(why: impl core::fmt::Display) -> Refusal {
    refuse("backend71", why)
}

// ---- init ------------------------------------------------------------------

/// What the table keeps from its init: the hub identity and the revision the
/// shader record is described for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table71 {
    pub ident: ident71::HubIdent,
    pub rev: record71::Revision,
}

/// The table's init: `HUB_IDENT1` and `HUB_IDENT3` as the OSAL read them.
/// Only 7.1 with IPREV >= 10 is served; anything else is ident71's named
/// refusal ("V3D 4.2: build gpu-v3d", "V3D 7.1.5: this table is 7.1.10
/// (BCM2712 D0) only", ...). The refusal's `to_string()` is the message the
/// table reports.
pub fn init(hub_ident1: u32, hub_ident3: u32) -> Result<Table71, Refusal> {
    let ident = admit71::admit_ident(hub_ident1, hub_ident3)?;
    let rev = record71::Revision { ver: ident.ver, rev: ident.iprev };
    if !record71::has_draw_index_record(rev) {
        // ident71 and record71 state the same rule; a disagreement is a bug
        // in one of them, never a guess here
        return Err(refuse("record71", record71::Refusal::NoDrawIndexRecord { ver: rev.ver, rev: rev.rev }));
    }
    Ok(Table71 { ident, rev })
}

// ---- the frame ---------------------------------------------------------------

/// The depth/stencil side of a job (zskeep71's inputs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZsKeep71 {
    pub target: zskeep71::Target71,
    pub z: zskeep71::Known71,
    pub s: zskeep71::Known71,
    pub job: zskeep71::Job71,
}

impl ZsKeep71 {
    /// A framebuffer without depth or stencil.
    pub const NONE: ZsKeep71 = ZsKeep71 {
        target: zskeep71::Target71 { layout: zskeep71::Layout71::TileOnly, depth: false, stencil: false },
        z: zskeep71::Known71::Untouched,
        s: zskeep71::Known71::Untouched,
        job: zskeep71::Job71::NONE,
    };
}

/// One job's frame.
#[derive(Clone, Debug)]
pub struct Frame71<'a> {
    /// The GL formats, buffer uses and clear colours (admission).
    pub gl: admit71::Frame<'a>,
    /// fill71's target descriptor for the same frame.
    pub target: ffi71::V3dJob71Target,
    /// The `glClear` that opens the job, if any.
    pub clear: Option<clearplan71::ClearIn>,
    pub zs: ZsKeep71,
}

/// What the frame steps decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePlan71 {
    pub admitted: admit71::FrameAdmitted,
    /// The clear plan (`None`: the job has no `glClear`).
    pub clear_plan: Option<clearplan71::ClearPlan>,
    /// Bit n: render target n is cleared through the tile buffer.
    pub cleared_rts: u8,
    pub zs: zskeep71::FrameZs71,
    /// The builder's `struct v3d_job71_clear`.
    pub clear: ffi71::V3dJob71Clear,
}

/// Steps 1 to 3 of [`assemble`].
pub fn plan_frame(f: &Frame71<'_>) -> Result<FramePlan71, Refusal> {
    let admitted = admit71::admit_frame(&f.gl)?;
    let t = &f.target;
    if t.width != f.gl.width || t.height != f.gl.height || t.rts as usize != f.gl.colors.len() {
        return Err(own(format_args!(
            "the target descriptor ({}x{}, {} targets) is not the GL frame ({}x{}, {} targets)",
            t.width,
            t.height,
            t.rts,
            f.gl.width,
            f.gl.height,
            f.gl.colors.len()
        )));
    }

    let clear_plan = match &f.clear {
        Some(ci) => Some(clearplan71::plan_clear(ci).map_err(|e| refuse("clearplan71", e))?),
        None => None,
    };
    let (cleared_rts, plan_depth, plan_stencil) = match clear_plan {
        None | Some(clearplan71::ClearPlan::Nothing) => (0u8, false, false),
        Some(clearplan71::ClearPlan::TileClear { new_job: true, .. }) => {
            return Err(own(
                "a clear after queued draws opens a new job: the caller ends the open job first (fill71 splits the flush: assemble_filled)",
            ));
        }
        Some(clearplan71::ClearPlan::TileClear { targets, depth, stencil, new_job: false }) => {
            (targets, depth, stencil)
        }
        Some(clearplan71::ClearPlan::Draw(_)) => {
            return Err(own(
                "a masked, scissored or partial clear is a clear draw: Frame71 has no draw for it (fill71's clear quad: assemble_filled)",
            ));
        }
    };

    let mut clear = ffi71::V3dJob71Clear::default();
    for (i, c) in f.gl.colors.iter().enumerate() {
        if cleared_rts & (1 << i) != 0 {
            let color =
                c.clear_color.ok_or_else(|| own(format_args!("render target {i} is cleared without a colour")))?;
            let rt = rt71::rt_format71(c.gl_format).map_err(|e| refuse("rt71", e.as_str()))?;
            clear.color[i] = rt71::clear_words71(&rt, color).map_err(|e| refuse("rt71", e.as_str()))?.words;
        } else if c.uses.load {
            clear.load_rts |= 1 << i;
        }
    }

    let zs = &f.zs;
    if plan_depth != zs.job.z.tlb_clear.is_some() || plan_stencil != zs.job.s.tlb_clear.is_some() {
        return Err(own("the clear plan and the depth/stencil job disagree on what the tile buffer clears"));
    }
    let d = zskeep71::decide(&zs.target, zs.z, zs.s, &zs.job).map_err(|e| refuse("zskeep71", e))?;
    let fz = d.frame();
    clear.z = f32::from_bits(fz.z_clear_bits);
    clear.stencil = u32::from(fz.stencil_clear);
    clear.zs_load = fz.zs_load_z || fz.zs_load_s;
    clear.zs_store = fz.zs_store_z || fz.zs_store_s;
    let aspects = |z: bool, s: bool| {
        (if z { ffi71::V3D_JOB71_ZS_DEPTH } else { 0 }) | (if s { ffi71::V3D_JOB71_ZS_STENCIL } else { 0 })
    };
    clear.zs_load_aspects = aspects(fz.zs_load_z, fz.zs_load_s);
    clear.zs_store_aspects = aspects(fz.zs_store_z, fz.zs_store_s);
    clear.s_load = fz.stencil_load;
    clear.s_store = fz.stencil_store;
    clear.zs_cleared =
        matches!(d.z.start, zskeep71::Start71::Clear(_)) || matches!(d.s.start, zskeep71::Start71::Clear(_));
    if fz.zs_surface != (t.zs.address != 0) || fz.stencil_surface != (t.s.address != 0) {
        return Err(own("the depth/stencil decision and the target descriptor disagree on the buffers"));
    }
    Ok(FramePlan71 { admitted, clear_plan, cleared_rts, zs: fz, clear })
}

// ---- the draws ---------------------------------------------------------------

/// One draw, as fill71 and the program give it. The `uniforms` pointers of
/// the program structs are not read: the lists are the slices here.
#[derive(Clone, Copy, Debug)]
pub struct Draw71<'a> {
    pub st: ffi71::V3dJob71State,
    pub fs: ffi71::V3dFsProg,
    pub vs: ffi71::V3dVsProg,
    pub cs: ffi71::V3dVsProg,
    /// The number of instances: 0 or 1 is one (`VERTEX_ARRAY_PRIMS`), more
    /// is Mesa's `VERTEX_ARRAY_INSTANCED_PRIMS` with this count (v3d_job71's
    /// `instances`); the arrays' divisors are their `attrs` records'.
    pub instances: u32,
    /// The programs' uniform lists, `(contents, data)` in stream order.
    pub fs_uniforms: &'a [ffi71::V3dUniform],
    pub vs_uniforms: &'a [ffi71::V3dUniform],
    pub cs_uniforms: &'a [ffi71::V3dUniform],
    /// The GL uniform block words of the fragment and the vertex stages (the
    /// coordinate shader reads the vertex stage's).
    pub fs_gl: &'a [u32],
    pub vs_gl: &'a [u32],
    /// The vertex program writes gl_PointSize: the shader record's `Point
    /// size in shaded vertex data` (v3d_job71's `vs_writes_psiz`), as Mesa
    /// sets it for a GL_POINTS draw whose VS writes it. The fixed-function
    /// `POINT_SIZE` packet stays 1.0 and CFG_BITS has no point-size bit at
    /// 7.1 (tools/v3d/pi5/gl_prims.clif).
    pub vs_writes_psiz: bool,
    /// Vertex attribute arrays (float), record i is the programs'
    /// `vattr_sizes[i]`.
    pub attrs: &'a [ffi71::V3dVertexAttr],
    /// `V3D_PRIM_*`, vertex (or index) count and first vertex (arrays, one
    /// instance; 0 for an indexed draw).
    pub prim: u32,
    pub count: u32,
    pub first: u32,
    /// The index buffer of a `glDrawElements` (`None`: `glDrawArrays`).
    pub indices: Option<Indices71>,
}

/// An indexed draw's index buffer: what v3d_job71 writes as
/// `INDEX_BUFFER_SETUP` (address, size) and `INDEXED_PRIM_LIST` (index type,
/// `count` indices from `offset`), as Mesa's `v3d_draw_vbo` does at 7.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indices71 {
    /// `V3D_INDEX_TYPE_*` (the packet's `Index type`): 8, 16 or 32 bits;
    /// [`draw_of`] refuses any other value ([`REF_INDEX_TYPE`]).
    pub index_type: u32,
    /// GPU address of the index buffer's first byte.
    pub buffer: u32,
    /// Its size in bytes from `buffer` (`INDEX_BUFFER_SETUP`'s `Size`).
    pub buffer_bytes: u32,
    /// Byte offset of the first index in the buffer (`Index Offset`).
    pub offset: u32,
}

impl Draw71<'_> {
    /// `struct v3d_job71_draw`'s `indexed`, `index_type`, `index_buffer`,
    /// `index_buffer_bytes` and `index_offset`.
    pub fn index_fields(&self) -> (bool, u32, u32, u32, u32) {
        match self.indices {
            Some(i) => (true, i.index_type, i.buffer, i.buffer_bytes, i.offset),
            None => (false, 0, 0, 0, 0),
        }
    }
}

/// One uniform stream's words in the stream pool the caller lends:
/// `pool[start .. start + len]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span71 {
    pub start: usize,
    pub len: usize,
}

impl Span71 {
    /// The stream's words in `pool` (empty when the span is not in it).
    pub fn of<'p>(&self, pool: &'p [u32]) -> &'p [u32] {
        self.start.checked_add(self.len).and_then(|end| pool.get(self.start..end)).unwrap_or(&[])
    }
}

/// The words the caller lends for a job's predicted uniform streams, filled
/// from the start.
#[derive(Debug)]
pub struct StreamPool71<'p> {
    words: &'p mut [u32],
    used: usize,
}

impl<'p> StreamPool71<'p> {
    /// An empty pool over `words`.
    pub fn new(words: &'p mut [u32]) -> StreamPool71<'p> {
        StreamPool71 { words, used: 0 }
    }

    /// The number of words filled.
    pub fn used(&self) -> usize {
        self.used
    }

    /// The words filled, the streams' [`Span71`]s index into it.
    pub fn words(&self) -> &[u32] {
        &self.words[..self.used]
    }

    /// The next `n` words, or `None` when they do not fit.
    fn take(&mut self, n: usize) -> Option<(Span71, &mut [u32])> {
        let start = self.used;
        let end = start.checked_add(n).filter(|&e| e <= self.words.len())?;
        self.used = end;
        Some((Span71 { start, len: n }, &mut self.words[start..end]))
    }
}

/// What step 4 predicts the builder writes for one draw, its streams in the
/// caller's [`StreamPool71`] (the host-test [`DrawPlan71`] owns them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LentPlan71 {
    /// The FS, VS and CS uniform streams.
    pub streams: [Span71; 3],
    pub attrs: attr71::Plan71,
    /// The record's description, uniforms addresses 0 (the builder places
    /// the streams; [`check_lent`] fills them in).
    pub desc: record71::DrawDesc,
}

const NO_RECORD: attr71::Record71 = attr71::Record71 {
    address: 0,
    vec_size: 0,
    ty: 0,
    signed: false,
    normalized: false,
    read_as_int: false,
    cs_values: 0,
    vs_values: 0,
    divisor: 0,
    stride: 0,
    max_index: 0,
};

impl LentPlan71 {
    /// An unused plan slot.
    pub fn empty() -> LentPlan71 {
        LentPlan71 {
            streams: [Span71::default(); 3],
            attrs: attr71::Plan71 { records: [NO_RECORD; attr71::MAX_ATTRS], count: 0 },
            desc: record71::DrawDesc::default(),
        }
    }
}

impl Default for LentPlan71 {
    fn default() -> Self {
        LentPlan71::empty()
    }
}

/// What step 4 predicts the builder writes for one draw, owned (the
/// host-test form [`plan_draw`] returns).
#[cfg(feature = "host-test")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawPlan71 {
    /// The FS, VS and CS uniform streams.
    pub streams: [Vec<u32>; 3],
    pub attrs: attr71::Plan71,
    /// The record's description, uniforms addresses 0 (the builder places
    /// the streams; [`check_draw`] fills them in).
    pub desc: record71::DrawDesc,
}

#[cfg(feature = "host-test")]
impl DrawPlan71 {
    /// The owned copy of a lent plan whose streams are in `pool`.
    pub fn from_lent(p: &LentPlan71, pool: &[u32]) -> DrawPlan71 {
        DrawPlan71 { streams: core::array::from_fn(|s| p.streams[s].of(pool).to_vec()), attrs: p.attrs, desc: p.desc }
    }
}

/// The refusals of the lent form that this module names itself (module
/// `backend71`): the caller's storage is too small for the job.
pub const LENT_REFUSALS: [&str; 2] = [REF_STREAM_POOL, REF_LENT_DRAWS];

/// The job's predicted uniform streams do not fit the lent pool.
pub const REF_STREAM_POOL: &str = "the job's uniform streams do not fit the stream pool lent to backend71";
/// The job has more draws than the lent plan or layout slots.
pub const REF_LENT_DRAWS: &str = "the job has more draws than the plan and layout slots lent to backend71";

/// The uniform words a draw's three streams take in a [`StreamPool71`].
pub fn stream_words(d: &Draw71<'_>) -> usize {
    d.fs_uniforms.len() + d.vs_uniforms.len() + d.cs_uniforms.len()
}

/// The y transform a draw's streams are filled with: its job state's
/// `wpos`, the copy v3d_job71.c fills the `FB_*` words from (fill71 sets it
/// from the framebuffer). A zeroed one is absent and refuses those words.
pub fn draw_wpos(st: &ffi71::V3dJob71State) -> uniform71::Wpos {
    uniform71::Wpos { y_scale: st.wpos.y_scale, y_offset: st.wpos.y_offset }
}

fn stream(
    list: &[ffi71::V3dUniform],
    vp: &uniform71::Viewport,
    wpos: &uniform71::Wpos,
    gl: &[u32],
    pool: &mut StreamPool71<'_>,
) -> Result<Span71, Refusal> {
    let (span, out) = pool.take(list.len()).ok_or_else(|| own(REF_STREAM_POOL))?;
    for (o, u) in out.iter_mut().zip(list) {
        *o = uniform71::word_y(uniform71::Word { contents: u.contents, data: u.data }, vp, wpos, wpos.fb_height(), gl)
            .map_err(|e| refuse("uniform71", e))?;
    }
    Ok(span)
}

fn vertex_desc(p: &ffi71::V3dVsProg) -> record71::VertexDesc {
    record71::VertexDesc {
        prog: record71::ProgramDesc {
            code: p.code,
            uniforms: 0,
            threads: p.threads,
            single_seg: p.single_seg,
            propagate_nans: false,
        },
        vpm_input_size: p.vpm_input_size,
        vpm_output_size: p.vpm_output_size,
        // v3d_compute_vpm_config without a GS, as v3d_job71.c writes them
        min_input_segments: 1,
        min_output_segments: 0,
        uses_vid: p.uses_vid,
        uses_iid: p.uses_iid,
        uses_base_instance: p.uses_biid,
        uses_base_vertex: false,
        uses_draw_index: false,
    }
}

/// Step 4 of [`assemble`] for one draw, its streams filled into `pool`.
/// `dummy_addr` is the indirect buffer's first byte (the GFXH-930 dummy
/// record's address at 7.1). On a refusal the pool is as it was.
pub fn plan_lent(
    table: &Table71,
    d: &Draw71<'_>,
    dummy_addr: u32,
    pool: &mut StreamPool71<'_>,
) -> Result<LentPlan71, Refusal> {
    let mark = pool.used;
    let r = plan_core(table, d, dummy_addr, pool);
    if r.is_err() {
        pool.used = mark;
    }
    r
}

fn plan_core(
    table: &Table71,
    d: &Draw71<'_>,
    dummy_addr: u32,
    pool: &mut StreamPool71<'_>,
) -> Result<LentPlan71, Refusal> {
    let vp = uniform71::Viewport { scale: d.st.vp.scale, translate: d.st.vp.translate };
    let wpos = draw_wpos(&d.st);
    let streams = [
        stream(d.fs_uniforms, &vp, &wpos, d.fs_gl, pool)?,
        stream(d.vs_uniforms, &vp, &wpos, d.vs_gl, pool)?,
        stream(d.cs_uniforms, &vp, &wpos, d.vs_gl, pool)?,
    ];
    if d.vs.uses_biid || d.cs.uses_biid {
        return Err(own("a program reads the base instance, which v3d_job71 does not write"));
    }
    let mut attrs = [attr71::Attr::disabled(); attr71::MAX_ATTRS];
    if d.attrs.len() > attrs.len() {
        // admit71::admit_draw's first two rules, in its order, on a list
        // the array cannot hold
        let sep = d.vs.separate_segments || d.cs.separate_segments;
        attr71::vpm_input_size(sep).map_err(|e| refuse("attr71", e.message()))?;
        return Err(refuse("attr71", attr71::Refusal71::TooManyAttributes(d.attrs.len()).message()));
    }
    for (a, v) in attrs.iter_mut().zip(d.attrs) {
        *a = attr71::Attr {
            enabled: true,
            components: v.components,
            gl_type: attr71::GL_FLOAT,
            stride: u64::from(v.stride),
            buffer_addr: v.address,
            divisor: v.divisor,
            ..attr71::Attr::disabled()
        };
    }
    let (plan, desc) = admit_attrs(table, d, &attrs[..d.attrs.len()], dummy_addr)?;
    Ok(LentPlan71 { streams, attrs: plan, desc })
}

fn admit_attrs(
    table: &Table71,
    d: &Draw71<'_>,
    attrs: &[attr71::Attr],
    dummy_addr: u32,
) -> Result<(attr71::Plan71, record71::DrawDesc), Refusal> {
    let desc = record71::DrawDesc {
        fs: record71::FragmentDesc {
            prog: record71::ProgramDesc {
                code: d.fs.code,
                uniforms: 0,
                threads: d.fs.threads,
                single_seg: d.fs.single_seg,
                propagate_nans: false,
            },
            writes_z: d.fs.writes_z,
            disable_ez: d.fs.disable_ez,
            num_varyings: d.fs.num_inputs,
            uses_center_w: d.fs.uses_center_w,
            uses_pid: d.fs.uses_pid,
            lock_scoreboard_on_first_thrsw: d.fs.lock_scoreboard_on_first_thrsw,
            uses_implicit_point_line_varyings: d.fs.uses_implicit_point_line_varyings,
            sample_rate_shading: false,
        },
        vs: vertex_desc(&d.vs),
        cs: vertex_desc(&d.cs),
        point_size: d.vs_writes_psiz,
    };
    let admitted = admit71::admit_draw(
        table.rev,
        &admit71::Draw {
            attrs,
            cs_reads: d.cs.vattr_sizes,
            vs_reads: d.vs.vattr_sizes,
            cs_builtins: d.cs.uses_vid || d.cs.uses_iid,
            dummy_addr,
            separate_segments: d.vs.separate_segments || d.cs.separate_segments,
            programs: desc,
        },
    )?;
    Ok((admitted.attrs, desc))
}

/// Step 4 of [`assemble`] for one draw, owned: [`plan_lent`] over a pool of
/// the draw's own size.
#[cfg(feature = "host-test")]
pub fn plan_draw(table: &Table71, d: &Draw71<'_>, dummy_addr: u32) -> Result<DrawPlan71, Refusal> {
    let mut words = vec![0u32; stream_words(d)];
    let mut pool = StreamPool71::new(&mut words);
    let p = plan_lent(table, d, dummy_addr, &mut pool)?;
    Ok(DrawPlan71::from_lent(&p, pool.words()))
}

// ---- the builder -------------------------------------------------------------

/// The three control lists of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List71 {
    /// The binning list.
    Bcl,
    /// The render list.
    Rcl,
    /// The indirect buffer: uniform streams, records, the generic tile list.
    Ind,
}

/// Where the builder put one draw's data (`struct v3d_job71_draw_layout`'s
/// addresses).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawLayout71 {
    pub fs_uniforms: u32,
    pub vs_uniforms: u32,
    pub cs_uniforms: u32,
    pub record: u32,
    pub attr_records: u32,
}

/// What the builder hands back for a recorded job; its draws' layouts are
/// the first `draws` of the slots the caller lent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finish71 {
    pub tiling: ffi71::V3dTiling,
    /// The number of draws recorded.
    pub draws: usize,
    /// The generic tile list in the indirect buffer, `[start, end)`.
    pub tile_list: (u32, u32),
    pub tile_alloc_size: u32,
    pub tile_state_size: u32,
}

/// What the builder hands back for a recorded job, owned (the host-test
/// [`Builder71`]'s form).
#[cfg(feature = "host-test")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built71 {
    pub tiling: ffi71::V3dTiling,
    pub layouts: Vec<DrawLayout71>,
    /// The generic tile list in the indirect buffer, `[start, end)`.
    pub tile_list: (u32, u32),
    pub tile_alloc_size: u32,
    pub tile_state_size: u32,
}

#[cfg(feature = "host-test")]
impl Built71 {
    /// The owned form of a lent result and its layouts.
    pub fn from_finish(f: &Finish71, layouts: &[DrawLayout71]) -> Built71 {
        Built71 {
            tiling: f.tiling,
            layouts: layouts.to_vec(),
            tile_list: f.tile_list,
            tile_alloc_size: f.tile_alloc_size,
            tile_state_size: f.tile_state_size,
        }
    }
}

/// Why the builder did not record the job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError71 {
    /// `v3d_job71_begin` refused the target (or a list overflowed).
    Begin,
    /// `v3d_job71_draw` returned `code` (`V3D_JOB71_FULL`, `_REFUSED`) for
    /// draw `index`.
    Draw { index: usize, code: i32 },
    /// `v3d_job71_end` refused the job.
    End,
}

impl core::fmt::Display for BuildError71 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            BuildError71::Begin => write!(f, "v3d_job71_begin refused the target"),
            BuildError71::Draw { index, code: ffi71::V3D_JOB71_FULL } => {
                write!(f, "draw {index}: a control list is full (end the job, draw into a new one)")
            }
            BuildError71::Draw { index, code } => write!(f, "draw {index}: v3d_job71_draw refused it ({code})"),
            BuildError71::End => write!(f, "v3d_job71_end refused the job"),
        }
    }
}

/// A job's draws as the builder takes them: [`Draw71`]s, or the
/// [`fill71::DrawView`]s of a job [`fill71::fill_each`] hands out, each
/// turned into a [`Draw71`] on the way ([`draw_of_view`]).
#[derive(Clone, Copy, Debug)]
pub enum Draws71<'s, 'a> {
    Draws(&'s [Draw71<'a>]),
    Views(&'s [fill71::DrawView<'a>]),
}

impl<'s> Draws71<'s, '_> {
    pub fn len(&self) -> usize {
        match self {
            Draws71::Draws(d) => d.len(),
            Draws71::Views(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Draw `i` (`None` past the end), or its refusal ([`draw_of_view`]).
    pub fn get(&self, i: usize) -> Option<Result<Draw71<'s>, Refusal>> {
        match *self {
            Draws71::Draws(d) => d.get(i).map(|d| Ok(*d)),
            Draws71::Views(v) => v.get(i).map(draw_of_view),
        }
    }
}

/// The C job builder's three calls, over memory the implementation owns,
/// writing each draw's layout into the slots the caller lends.
/// [`CBuilder71`] is the in-process FFI; a host test runs the same C file in
/// a child process.
pub trait LentBuilder71 {
    /// The GPU address of a list's first byte.
    fn list_gpu(&self, l: List71) -> u32;
    /// `v3d_job71_begin`, one `v3d_job71_draw` per draw (draw `i`'s layout
    /// into `layouts[i]`), `v3d_job71_end` and `v3d_job71_alloc_sizes`.
    fn build_into(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: Draws71<'_, '_>,
        clear: &ffi71::V3dJob71Clear,
        layouts: &mut [DrawLayout71],
    ) -> Result<Finish71, BuildError71>;
    /// The bytes the last [`LentBuilder71::build_into`] wrote into a list.
    fn list_bytes(&self, l: List71) -> &[u8];
}

/// The C job builder's three calls, the layouts collected (the host-test
/// form; [`Lend71`] runs one under the lent core).
#[cfg(feature = "host-test")]
pub trait Builder71 {
    /// The GPU address of a list's first byte.
    fn gpu(&self, l: List71) -> u32;
    /// `v3d_job71_begin`, one `v3d_job71_draw` per draw, `v3d_job71_end`
    /// and `v3d_job71_alloc_sizes`.
    fn build(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: &[Draw71<'_>],
        clear: &ffi71::V3dJob71Clear,
    ) -> Result<Built71, BuildError71>;
    /// The bytes the last [`Builder71::build`] wrote into a list.
    fn bytes(&self, l: List71) -> &[u8];
}

/// A [`Builder71`] as a [`LentBuilder71`]: its layouts copied into the
/// lent slots (host-test).
#[cfg(feature = "host-test")]
pub struct Lend71<'b, B: Builder71 + ?Sized>(pub &'b mut B);

#[cfg(feature = "host-test")]
impl<B: Builder71 + ?Sized> LentBuilder71 for Lend71<'_, B> {
    fn list_gpu(&self, l: List71) -> u32 {
        self.0.gpu(l)
    }

    fn build_into(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: Draws71<'_, '_>,
        clear: &ffi71::V3dJob71Clear,
        layouts: &mut [DrawLayout71],
    ) -> Result<Finish71, BuildError71> {
        let mut ds = Vec::with_capacity(draws.len());
        for index in 0..draws.len() {
            match draws.get(index) {
                Some(Ok(d)) => ds.push(d),
                _ => return Err(BuildError71::Draw { index, code: ffi71::V3D_JOB71_REFUSED }),
            }
        }
        let b = self.0.build(target, &ds, clear)?;
        let n = b.layouts.len().min(layouts.len());
        layouts[..n].copy_from_slice(&b.layouts[..n]);
        Ok(Finish71 {
            tiling: b.tiling,
            draws: b.layouts.len(),
            tile_list: b.tile_list,
            tile_alloc_size: b.tile_alloc_size,
            tile_state_size: b.tile_state_size,
        })
    }

    fn list_bytes(&self, l: List71) -> &[u8] {
        self.0.bytes(l)
    }
}

/// The in-process C builder over three caller-owned CPU mappings of GPU
/// memory. Not exercised by the host test (which cannot link C into a test
/// binary without a build script); the table's hook links it.
pub struct CBuilder71<'m> {
    mem: [&'m mut [u8]; 3],
    gpu: [u32; 3],
    used: [u32; 3],
    page_size: u32,
}

impl<'m> CBuilder71<'m> {
    /// `bcl`, `rcl`, `ind`: CPU views and their GPU addresses. `page_size`:
    /// the tile allocation granule ([`PAGE_SIZE`] on the Pi 5's kernel).
    pub fn new(
        bcl: (&'m mut [u8], u32),
        rcl: (&'m mut [u8], u32),
        ind: (&'m mut [u8], u32),
        page_size: u32,
    ) -> CBuilder71<'m> {
        CBuilder71 { gpu: [bcl.1, rcl.1, ind.1], mem: [bcl.0, rcl.0, ind.0], used: [0; 3], page_size }
    }
}

fn ix(l: List71) -> usize {
    match l {
        List71::Bcl => 0,
        List71::Rcl => 1,
        List71::Ind => 2,
    }
}

impl LentBuilder71 for CBuilder71<'_> {
    fn list_gpu(&self, l: List71) -> u32 {
        self.gpu[ix(l)]
    }

    fn build_into(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: Draws71<'_, '_>,
        clear: &ffi71::V3dJob71Clear,
        layouts: &mut [DrawLayout71],
    ) -> Result<Finish71, BuildError71> {
        let mut cls: [ffi71::V3dCl; 3] = core::array::from_fn(|i| {
            ffi71::V3dCl::new(self.mem[i].as_mut_ptr(), self.gpu[i], self.mem[i].len() as u32)
        });
        let [bcl, rcl, ind] = &mut cls;
        let mut j = ffi71::V3dJob71::ZERO;
        self.used = [0; 3];
        // SAFETY: every pointer is to a live local or to the caller's
        // mappings, which outlive the calls; the builder writes only within
        // each list's `size`.
        if !unsafe { ffi71::v3d_job71_begin(&mut j, target, bcl, rcl, ind) } {
            return Err(BuildError71::Begin);
        }
        for index in 0..draws.len() {
            let d = match draws.get(index) {
                Some(Ok(d)) => d,
                _ => return Err(BuildError71::Draw { index, code: ffi71::V3D_JOB71_REFUSED }),
            };
            let slot = layouts.get_mut(index).ok_or(BuildError71::Draw { index, code: ffi71::V3D_JOB71_FULL })?;
            let mut fs = d.fs;
            fs.uniforms = d.fs_uniforms.as_ptr();
            fs.num_uniforms = d.fs_uniforms.len() as u32;
            let mut vs = d.vs;
            vs.uniforms = d.vs_uniforms.as_ptr();
            vs.num_uniforms = d.vs_uniforms.len() as u32;
            let mut cs = d.cs;
            cs.uniforms = d.cs_uniforms.as_ptr();
            cs.num_uniforms = d.cs_uniforms.len() as u32;
            let (indexed, index_type, index_buffer, index_buffer_bytes, index_offset) = d.index_fields();
            let draw = ffi71::V3dJob71Draw {
                st: &d.st,
                fs: &fs,
                vs: &vs,
                cs: &cs,
                vs_storage: ffi71::V3dUniformStorage { words: d.vs_gl.as_ptr(), count: d.vs_gl.len() as u32 },
                fs_storage: ffi71::V3dUniformStorage { words: d.fs_gl.as_ptr(), count: d.fs_gl.len() as u32 },
                attrs: d.attrs.as_ptr(),
                num_attrs: d.attrs.len() as u32,
                prim: d.prim,
                count: d.count,
                first: d.first,
                indexed,
                index_type,
                index_buffer,
                index_buffer_bytes,
                index_offset,
                tmu: core::ptr::null(),
                num_tmu: 0,
                vs_tmu: core::ptr::null(),
                num_vs_tmu: 0,
                vs_writes_psiz: d.vs_writes_psiz,
                instances: d.instances,
            };
            let mut lo = ffi71::V3dJob71DrawLayout::ZERO;
            // SAFETY: as above; `draw` and what it points to live past the call.
            let code = unsafe { ffi71::v3d_job71_draw(&mut j, &draw, &mut lo) };
            if code != ffi71::V3D_JOB71_OK {
                return Err(BuildError71::Draw { index, code });
            }
            *slot = DrawLayout71 {
                fs_uniforms: lo.fs_uniforms,
                vs_uniforms: lo.vs_uniforms,
                cs_uniforms: lo.cs_uniforms,
                record: lo.record,
                attr_records: lo.attr_records,
            };
        }
        let (mut ls, mut le) = (0u32, 0u32);
        // SAFETY: as above.
        if !unsafe { ffi71::v3d_job71_end(&mut j, clear, &mut ls, &mut le) } {
            return Err(BuildError71::End);
        }
        let (mut qms, mut qts) = (0u32, 0u32);
        // SAFETY: `j` is the job just ended.
        unsafe { ffi71::v3d_job71_alloc_sizes(&j, self.page_size, &mut qms, &mut qts) };
        self.used = [cls[0].used, cls[1].used, cls[2].used];
        Ok(Finish71 {
            tiling: j.tiling,
            draws: draws.len(),
            tile_list: (ls, le),
            tile_alloc_size: qms,
            tile_state_size: qts,
        })
    }

    fn list_bytes(&self, l: List71) -> &[u8] {
        &self.mem[ix(l)][..self.used[ix(l)] as usize]
    }
}

#[cfg(feature = "host-test")]
impl Builder71 for CBuilder71<'_> {
    fn gpu(&self, l: List71) -> u32 {
        self.list_gpu(l)
    }

    fn build(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: &[Draw71<'_>],
        clear: &ffi71::V3dJob71Clear,
    ) -> Result<Built71, BuildError71> {
        let mut layouts = vec![DrawLayout71::default(); draws.len()];
        let f = self.build_into(target, Draws71::Draws(draws), clear, &mut layouts)?;
        Ok(Built71::from_finish(&f, &layouts[..f.draws.min(layouts.len())]))
    }

    fn bytes(&self, l: List71) -> &[u8] {
        self.list_bytes(l)
    }
}

// ---- the job -----------------------------------------------------------------

/// The storage a job's assembly borrows from its caller: the stream pool
/// (every draw's three predicted streams), one plan slot and one layout
/// slot per draw. After an assembly the first [`LentJob71::draws`] plans
/// and layouts are the job's, their streams in `pool`; the next assembly
/// overwrites them.
#[derive(Debug)]
pub struct Lent71<'l> {
    pub pool: &'l mut [u32],
    pub plans: &'l mut [LentPlan71],
    pub layouts: &'l mut [DrawLayout71],
}

/// An assembled job in the lent form: the admission, the builder's result,
/// and the stream pool's words used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LentJob71 {
    pub admitted: admit71::FrameAdmitted,
    pub built: Finish71,
    /// The words of the lent pool the draws' streams take.
    pub words: usize,
}

impl LentJob71 {
    /// The number of draws recorded.
    pub fn draws(&self) -> usize {
        self.built.draws
    }
}

/// An assembled job: the decisions and the builder's result (host-test).
#[cfg(feature = "host-test")]
#[derive(Clone, Debug, PartialEq)]
pub struct Assembled71 {
    pub frame: FramePlan71,
    pub draws: Vec<DrawPlan71>,
    pub built: Built71,
}

fn at(ind: &[u8], base: u32, addr: u32, len: usize) -> Option<&[u8]> {
    let off = addr.checked_sub(base)? as usize;
    ind.get(off..off + len)
}

/// Step 6 for one draw: the builder's streams, record and attribute records
/// against the plan. `ind` is the indirect buffer from `ind_gpu`.
#[allow(clippy::too_many_arguments)]
fn check_core(
    table: &Table71,
    index: usize,
    streams: [&[u32]; 3],
    attrs: &attr71::Plan71,
    desc: &record71::DrawDesc,
    lo: &DrawLayout71,
    ind: &[u8],
    ind_gpu: u32,
) -> Result<(), Refusal> {
    let names = ["fragment", "vertex", "coordinate"];
    let addrs = [lo.fs_uniforms, lo.vs_uniforms, lo.cs_uniforms];
    for s in 0..3 {
        let want = streams[s];
        // Compared as bytes, a slice comparison: the C library's memcmp, not
        // a load per word of the non-cacheable buffer. The builder stores
        // little-endian words.
        const { assert!(cfg!(target_endian = "little")) };
        // SAFETY: `want`'s own bytes: a u32 has no padding and u8 no alignment.
        let want_bytes = unsafe { core::slice::from_raw_parts(want.as_ptr().cast::<u8>(), size_of_val(want)) };
        if at(ind, ind_gpu, addrs[s], want_bytes.len()) != Some(want_bytes) {
            return Err(own(format_args!(
                "draw {index}: v3d_job71 wrote a {} uniform stream other than uniform71's",
                names[s]
            )));
        }
    }
    let mut desc = *desc;
    desc.fs.prog.uniforms = lo.fs_uniforms;
    desc.vs.prog.uniforms = lo.vs_uniforms;
    desc.cs.prog.uniforms = lo.cs_uniforms;
    let rec = record71::pack_draw(table.rev, &desc).map_err(|e| refuse("record71", e))?;
    if at(ind, ind_gpu, lo.record, record71::RECORD_SIZE) != Some(&rec[..]) {
        return Err(own(format_args!("draw {index}: v3d_job71 wrote a shader record other than record71's")));
    }
    for (i, record) in attrs.records.iter().take(attrs.count).enumerate() {
        let want = attr71::pack(record);
        let addr = lo.attr_records + (i * attr71::RECORD_BYTES) as u32;
        if at(ind, ind_gpu, addr, attr71::RECORD_BYTES) != Some(&want[..]) {
            return Err(own(format_args!("draw {index}: v3d_job71 wrote attribute record {i} other than attr71's")));
        }
    }
    Ok(())
}

/// Step 6 for one draw of the lent form: `plan`'s streams are in `pool`.
pub fn check_lent(
    table: &Table71,
    index: usize,
    plan: &LentPlan71,
    pool: &[u32],
    lo: &DrawLayout71,
    ind: &[u8],
    ind_gpu: u32,
) -> Result<(), Refusal> {
    let streams = [plan.streams[0].of(pool), plan.streams[1].of(pool), plan.streams[2].of(pool)];
    check_core(table, index, streams, &plan.attrs, &plan.desc, lo, ind, ind_gpu)
}

/// Step 6 for one draw: the builder's streams, record and attribute records
/// against the plan. `ind` is the indirect buffer from `ind_gpu`.
#[cfg(feature = "host-test")]
pub fn check_draw(
    table: &Table71,
    index: usize,
    plan: &DrawPlan71,
    lo: &DrawLayout71,
    ind: &[u8],
    ind_gpu: u32,
) -> Result<(), Refusal> {
    let streams = [&plan.streams[0][..], &plan.streams[1][..], &plan.streams[2][..]];
    check_core(table, index, streams, &plan.attrs, &plan.desc, lo, ind, ind_gpu)
}

/// Steps 4 to 6 for a job whose frame is decided, in the lent storage: plan
/// every draw, build, check the tile size and every draw's data. Returns the
/// builder's result and the pool words used.
fn build_lent(
    table: &Table71,
    tile: (u32, u32),
    target: &ffi71::V3dJob71Target,
    draws: Draws71<'_, '_>,
    clear: &ffi71::V3dJob71Clear,
    builder: &mut dyn LentBuilder71,
    lent: &mut Lent71<'_>,
) -> Result<(Finish71, usize), Refusal> {
    let n = draws.len();
    // every draw's own refusal first (draw_of_view), then the plans
    for i in 0..n {
        if let Some(Err(e)) = draws.get(i) {
            return Err(e);
        }
    }
    if n > lent.plans.len() || n > lent.layouts.len() {
        return Err(own(REF_LENT_DRAWS));
    }
    let ind_gpu = builder.list_gpu(List71::Ind);
    let mut pool = StreamPool71::new(&mut *lent.pool);
    for (i, plan) in lent.plans.iter_mut().take(n).enumerate() {
        let Some(Ok(d)) = draws.get(i) else { return Err(own(REF_LENT_DRAWS)) };
        *plan = plan_lent(table, &d, ind_gpu, &mut pool)?;
    }
    let words = pool.used();
    let built = builder.build_into(target, draws, clear, &mut *lent.layouts).map_err(|e| refuse("v3d_job71", e))?;
    let got = (built.tiling.tile_w, built.tiling.tile_h);
    if got != tile {
        return Err(own(format_args!("v3d_job71 chose a {}x{} tile, limits71 {}x{}", got.0, got.1, tile.0, tile.1)));
    }
    if built.draws != n {
        return Err(own("v3d_job71 recorded another number of draws"));
    }
    let ind = builder.list_bytes(List71::Ind);
    let pool = &lent.pool[..words];
    for (i, (p, lo)) in lent.plans[..n].iter().zip(&lent.layouts[..n]).enumerate() {
        check_lent(table, i, p, pool, lo, ind, ind_gpu)?;
    }
    Ok((built, words))
}

/// [`build_lent`] over storage of the job's own size, the plans and the
/// layouts collected (host-test).
#[cfg(feature = "host-test")]
fn build_checked(
    table: &Table71,
    tile: (u32, u32),
    target: &ffi71::V3dJob71Target,
    draws: &[Draw71<'_>],
    clear: &ffi71::V3dJob71Clear,
    builder: &mut dyn Builder71,
) -> Result<(Vec<DrawPlan71>, Built71), Refusal> {
    let mut pool = vec![0u32; draws.iter().map(stream_words).sum()];
    let mut plans = vec![LentPlan71::empty(); draws.len()];
    let mut layouts = vec![DrawLayout71::default(); draws.len()];
    let mut lent = Lent71 { pool: &mut pool, plans: &mut plans, layouts: &mut layouts };
    let (built, _) = build_lent(table, tile, target, Draws71::Draws(draws), clear, &mut Lend71(builder), &mut lent)?;
    let plans = plans.iter().map(|p| DrawPlan71::from_lent(p, &pool)).collect();
    Ok((plans, Built71::from_finish(&built, &layouts)))
}

/// One job: the frame, its draws in order, through `builder`. Steps 1 to 6
/// of the module docs; the first refusal ends it (nothing may then be
/// submitted).
#[cfg(feature = "host-test")]
pub fn assemble(
    table: &Table71,
    frame: &Frame71<'_>,
    draws: &[Draw71<'_>],
    builder: &mut dyn Builder71,
) -> Result<Assembled71, Refusal> {
    let fp = plan_frame(frame)?;
    let (plans, built) = build_checked(table, fp.admitted.tile, &frame.target, draws, &fp.clear, builder)?;
    Ok(Assembled71 { frame: fp, draws: plans, built })
}

// ---- fill71's jobs -----------------------------------------------------------

/// The refusals of the fill71 path that this module names itself (module
/// `backend71`): what fill71 can describe but [`Draw71`] (and so the
/// [`LentBuilder71`] calls) does not carry yet.
pub const FILLED_REFUSALS: [&str; 2] = [REF_INDEX_TYPE, REF_TARGET];

/// An indexed draw whose index type is none of the packet's three. The
/// `Index type` field of `INDEXED_PRIM_LIST` and `INDEXED_INSTANCED_PRIM_LIST`
/// takes 8, 16 and 32 bits at every V3D version (Mesa 26.2.1
/// src/broadcom/cle/v3d_packet.xml:562-605, no version bound; v3dx_draw.c:
/// 1312, 1324 writes `ffs(index_size) - 1`), and v3d_job71.c refuses a type
/// above `V3D_INDEX_TYPE_32` itself. The GL core hands over 16 and 32 bits
/// only, so only a GlesDraw that bypasses it reaches this.
pub const REF_INDEX_TYPE: &str = "an indexed draw whose index type is not 8, 16 or 32 bits (the packet's Index type)";
const REF_TARGET: &str = "fill71's target descriptor is not the framebuffer's (size or render target count)";

/* fill71 lends a program's uniform list as `&[uniform71::Word]`; `Draw71`
 * carries `&[ffi71::V3dUniform]`. They are the same two u32 at the same
 * offsets (fill71 asserts it too), so the list is read in place. */
const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<uniform71::Word>() == size_of::<ffi71::V3dUniform>());
    assert!(align_of::<uniform71::Word>() == align_of::<ffi71::V3dUniform>());
    assert!(offset_of!(uniform71::Word, contents) == offset_of!(ffi71::V3dUniform, contents));
    assert!(offset_of!(uniform71::Word, data) == offset_of!(ffi71::V3dUniform, data));
};

fn ffi_list(list: &[uniform71::Word]) -> &[ffi71::V3dUniform] {
    // SAFETY: `Word` and `V3dUniform` have the same size, alignment and
    // field offsets (asserted above), both are two plain u32, and the slice
    // keeps the borrow of `list`.
    unsafe { core::slice::from_raw_parts(list.as_ptr().cast::<ffi71::V3dUniform>(), list.len()) }
}

fn indices_of(indexed: bool, index_type: u32, buffer: u32, buffer_bytes: u32, offset: u32) -> Option<Indices71> {
    indexed.then_some(Indices71 { index_type, buffer, buffer_bytes, offset })
}

/// A draw [`fill71::fill_each`] lends, as the builder takes it. The views
/// point into `v` and the lists and blocks it borrows.
pub fn draw_of_view<'v>(v: &'v fill71::DrawView<'_>) -> Result<Draw71<'v>, Refusal> {
    if v.indexed && v.index_type > ffi71::V3D_INDEX_TYPE_32 {
        return Err(own(REF_INDEX_TYPE));
    }
    Ok(Draw71 {
        st: v.state,
        fs: v.fs,
        vs: v.vs,
        cs: v.cs,
        instances: v.instances,
        fs_uniforms: ffi_list(v.fs_uniforms),
        vs_uniforms: ffi_list(v.vs_uniforms),
        cs_uniforms: ffi_list(v.cs_uniforms),
        fs_gl: v.fs_block(),
        vs_gl: v.vs_words,
        vs_writes_psiz: v.vs_writes_psiz,
        attrs: v.attrs(),
        prim: v.prim,
        count: v.count,
        first: v.first,
        indices: indices_of(v.indexed, v.index_type, v.index_buffer, v.index_buffer_bytes, v.index_offset),
    })
}

/// A fill71 draw as the builder takes it. The views point into `fd`
/// (host-test: [`fill71::FilledDraw`] is the owned form).
#[cfg(feature = "host-test")]
pub fn draw_of(fd: &fill71::FilledDraw) -> Result<Draw71<'_>, Refusal> {
    if fd.indexed && fd.index_type > ffi71::V3D_INDEX_TYPE_32 {
        return Err(own(REF_INDEX_TYPE));
    }
    Ok(Draw71 {
        st: fd.state,
        fs: fd.fs,
        vs: fd.vs,
        cs: fd.cs,
        instances: fd.instances,
        fs_uniforms: &fd.fs_uniforms,
        vs_uniforms: &fd.vs_uniforms,
        cs_uniforms: &fd.cs_uniforms,
        fs_gl: &fd.fs_words,
        vs_gl: &fd.vs_words,
        vs_writes_psiz: fd.vs_writes_psiz,
        attrs: &fd.attrs,
        prim: fd.prim,
        count: fd.count,
        first: fd.first,
        indices: indices_of(fd.indexed, fd.index_type, fd.index_buffer, fd.index_buffer_bytes, fd.index_offset),
    })
}

/// The framebuffer's admission as fill71 asks it (formats, size, target
/// count; limits71's tile size). fill71 has already admitted the same
/// framebuffer: this is the tile size the builder must choose.
///
/// The tile size counts the colour slots that have a buffer only: a
/// `GL_NONE` slot (address 0) keeps its place in the target count but takes
/// no tile-buffer bytes, as Mesa 26.2.1's `v3d_get_tile_buffer_size`
/// (v3d_context.c) sums `cbufs[i].texture` slots only and `v3d_job71_begin`
/// sums the render targets with an address. Draw buffers {NONE, ATT1} of two
/// RGBA8 attachments are 4 bytes a pixel: 64x64, not the 64x32 of two
/// targets (gl_test 163 drawbuf0).
pub fn admit_framebuffer(fb: &fill71::Framebuffer<'_>) -> Result<admit71::FrameAdmitted, Refusal> {
    let unused =
        admit71::ColorTarget { gl_format: 0, uses: admit71::BufferUse::default(), clear_color: None, sampled: false };
    let mut colors = [unused; ffi71::V3D_JOB71_MAX_RTS];
    let n = fb.colors.len();
    if n > colors.len() {
        // admit_frame's first two rules, in its order, on a list the array
        // cannot hold
        rt71::check_size(fb.width, fb.height).map_err(|e| refuse("rt71", e.as_str()))?;
        rt71::check_targets(n as u32).map_err(|e| refuse("rt71", e.as_str()))?;
        return Err(refuse("rt71", rt71::Refusal71::TooManyTargets.as_str()));
    }
    for (c, b) in colors.iter_mut().zip(fb.colors) {
        c.gl_format = b.gl_format;
    }
    let ds = fb.ds.map(|d| admit71::DepthStencil {
        gl_format: d.gl_format,
        depth: admit71::BufferUse::default(),
        stencil: admit71::BufferUse::default(),
    });
    admit71::admit_frame(&admit71::Frame {
        width: fb.width,
        height: fb.height,
        colors: &colors[..n],
        depth_stencil: ds,
        msaa: false,
        double_buffer: false,
    })?;
    let mut color_bytes = 0;
    for b in fb.colors.iter().filter(|b| b.address != 0) {
        // admit_frame has accepted every slot's format
        let rt = rt71::rt_format71(b.gl_format).map_err(|e| refuse("rt71", e.as_str()))?;
        color_bytes += 4 * rt71::bpp_words(rt.bpp);
    }
    let tile = limits71::choose_tile_size71_total(color_bytes, false, false)
        .ok_or_else(|| refuse("limits71", format_args!("no tile size fits {color_bytes} colour bytes per pixel")))?;
    Ok(admit71::FrameAdmitted { tile, color_bytes })
}

fn target_is(t: &ffi71::V3dJob71Target, fb: &fill71::Framebuffer<'_>) -> Result<(), Refusal> {
    if t.width != fb.width || t.height != fb.height || t.rts as usize != fb.colors.len() {
        return Err(own(REF_TARGET));
    }
    Ok(())
}

/// One job [`fill71::fill_each`] hands its sink, through `builder`, in the
/// storage `lent` gives: the clear draws (clearplan71's `Draw`, fill71's
/// clear quads) included. The frame decisions (loads, stores, clear values)
/// are fill71's `JobView::clear`; steps 4 to 6 of the module docs check
/// every draw. Call it inside the sink: the view's draws are valid there
/// only. A clear quad's caller writes its `DrawView::quad` where the quad's
/// attribute reads before the job runs; that is not checked here.
pub fn assemble_view(
    table: &Table71,
    fb: &fill71::Framebuffer<'_>,
    job: &fill71::JobView<'_, '_>,
    builder: &mut dyn LentBuilder71,
    lent: &mut Lent71<'_>,
) -> Result<LentJob71, Refusal> {
    let admitted = admit_framebuffer(fb)?;
    target_is(&job.target, fb)?;
    let (built, words) =
        build_lent(table, admitted.tile, &job.target, Draws71::Views(job.draws), &job.clear, builder, lent)?;
    Ok(LentJob71 { admitted, built, words })
}

/// An assembled fill71 job: the admission, the draws' predictions and the
/// builder's result (host-test).
#[cfg(feature = "host-test")]
#[derive(Clone, Debug, PartialEq)]
pub struct AssembledJob71 {
    pub admitted: admit71::FrameAdmitted,
    pub draws: Vec<DrawPlan71>,
    pub built: Built71,
}

/// One of fill71's jobs ([`fill71::fill`] on `fb`) through `builder`: the
/// host-test form of [`assemble_view`], over storage of the job's own size.
/// The clear draws (clearplan71's `Draw`, fill71's clear quads) and the jobs
/// a clear after queued draws opens (one [`fill71::FilledJob`] each) are
/// included. The frame decisions (loads, stores, clear values) are fill71's
/// `FilledJob::clear`; steps 4 to 6 of the module docs check every draw.
/// A clear quad's caller writes its `FilledDraw::quad` where the quad's
/// attribute reads before the job runs; that is not checked here.
#[cfg(feature = "host-test")]
pub fn assemble_filled(
    table: &Table71,
    fb: &fill71::Framebuffer<'_>,
    job: &fill71::FilledJob,
    builder: &mut dyn Builder71,
) -> Result<AssembledJob71, Refusal> {
    let admitted = admit_framebuffer(fb)?;
    target_is(&job.target, fb)?;
    let draws = job.draws.iter().map(draw_of).collect::<Result<Vec<_>, _>>()?;
    let (plans, built) = build_checked(table, admitted.tile, &job.target, &draws, &job.clear, builder)?;
    Ok(AssembledJob71 { admitted, draws: plans, built })
}
