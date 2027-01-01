// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a draw has in common with the draw before it in the frame: the
//! descriptors made for that one, which this one names again. An
//! application that draws many things with one program changes a viewport, a
//! uniform or a range between two draws; the program's Renderer States, its
//! varying records, the arrays and the textures stay, and making them again
//! was most of a draw's CPU time (issue #33058). Mesa makes them again when
//! a dirty bit says so (Mesa 26.2.1 `panfrost_update_state_3d` and
//! `panfrost_update_shader_state`, src/gallium/drivers/panfrost/
//! pan_cmdstream.c); a draw arrives here as its whole state, so what a
//! descriptor is made of is compared instead.
//!
//! A frame's descriptors stay as they are until the GPU has run the frame,
//! so a block of an earlier draw is as good as a new one with the same
//! bytes. A refused draw takes its blocks with it, and with them what is
//! kept here ([`super::frame::OpenFrame::undo`]).

use super::super::arena::Block;
use super::super::blend::Blending;
use super::super::draw::{DepthStencilState, DrawCall, PushWord, SampledTexture, VertexAttribute};
use super::super::genxml::v7::{AttributeBuffer, IndexedVertexJob};
use super::program::Program;

/// The attributes and the textures a stage has are kept up to these many: a
/// draw with more makes its tables.
const MAX_ATTRIBUTES: usize = 8;
const MAX_TEXTURES: usize = 4;

/// The two programs of a draw: their link ([`Program::serial`]), which says
/// all that [`super::program::ProgramInfo`] does, and where they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Programs {
    serial: core::num::NonZeroU32,
    binaries: [u64; 2],
    /// The words the uniform storage has, a stage: how far a program's
    /// words may reach.
    uniforms: [usize; 2],
}

impl Programs {
    /// None for programs without a link of their own.
    pub fn of(d: &DrawCall<'_, Program<'_>>) -> Option<Self> {
        let serial = d.vs.serial.filter(|s| d.fs.serial == Some(*s))?;
        Some(Programs {
            serial,
            binaries: [d.vs.binary, d.fs.binary],
            uniforms: [d.vs_uniforms.len(), d.fs_uniforms.len()],
        })
    }
}

/// The attribute buffers and records, for the programs, these arrays and
/// this numbering of the vertices (`numbering` in draw.rs).
#[derive(Clone, Copy, Debug)]
pub struct AttributeBlocks {
    n: usize,
    attributes: [VertexAttribute; MAX_ATTRIBUTES],
    numbering: Option<(u32, i32)>,
    pub buffers: Block,
    pub records: Option<Block>,
}

impl AttributeBlocks {
    pub fn new(
        attributes: &[VertexAttribute],
        numbering: Option<(u32, i32)>,
        buffers: Block,
        records: Option<Block>,
    ) -> Option<Self> {
        let none = VertexAttribute {
            buffer: Default::default(),
            offset: 0,
            stride: 0,
            components: 0,
            component: Default::default(),
            instance_divisor: 0,
        };
        let mut kept = [none; MAX_ATTRIBUTES];
        kept.get_mut(..attributes.len())?.copy_from_slice(attributes);
        Some(AttributeBlocks { n: attributes.len(), attributes: kept, numbering, buffers, records })
    }

    pub fn are(&self, attributes: &[VertexAttribute], numbering: Option<(u32, i32)>) -> bool {
        self.numbering == numbering && self.attributes[..self.n] == *attributes
    }
}

/// A stage's texture and sampler tables, for these textures.
#[derive(Clone, Copy, Debug)]
pub struct TextureBlocks {
    n: usize,
    textures: [Option<SampledTexture>; MAX_TEXTURES],
    pub tables: (Option<Block>, Block),
}

impl TextureBlocks {
    pub fn new(textures: &[SampledTexture], tables: (Option<Block>, Block)) -> Option<Self> {
        let mut kept = [None; MAX_TEXTURES];
        for (k, t) in kept.get_mut(..textures.len())?.iter_mut().zip(textures) {
            *k = Some(*t);
        }
        Some(TextureBlocks { n: textures.len(), textures: kept, tables })
    }

    pub fn are(&self, textures: &[SampledTexture]) -> bool {
        self.n == textures.len() && self.textures.iter().zip(textures).all(|(k, t)| k.as_ref() == Some(t))
    }
}

/// What the fragment Renderer State and its Blend descriptors are made of
/// beside the programs and the frame's target. The floats are their bits:
/// a zero's sign is in the descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FragmentState {
    zs: DepthStencilState,
    polygon_offset: Option<[u32; 2]>,
    flip_y: bool,
    colour_mask: u8,
    blend: Option<Blending>,
    blend_color: [u32; 4],
    blend_shader: Option<u64>,
    counts_samples: bool,
    alpha_to_coverage: bool,
}

impl FragmentState {
    pub fn of(d: &DrawCall<'_, Program<'_>>) -> Self {
        FragmentState {
            zs: d.zs,
            polygon_offset: d.polygon_offset.map(|o| o.map(f32::to_bits)),
            flip_y: d.flip_y,
            colour_mask: d.colour_mask,
            blend: d.blend,
            blend_color: d.blend_color.map(f32::to_bits),
            blend_shader: d.blend_shader,
            counts_samples: d.occlusion_query.is_some(),
            alpha_to_coverage: d.alpha_to_coverage,
        }
    }
}

/// What a draw's sysvals are made of beside the programs and the frame's
/// target, the floats as their bits. A texture's size
/// ([`Sysval::TextureSize`](crate::mali::draw::Sysval)) is not here: the
/// sysvals of programs that ask for one are made for every draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SysvalState {
    viewport: [i32; 4],
    depth_range: [u32; 2],
    flip_y: bool,
    blend_color: [u32; 4],
}

impl SysvalState {
    pub fn of(d: &DrawCall<'_, Program<'_>>) -> Self {
        let v = &d.viewport;
        SysvalState {
            viewport: [v.x, v.y, v.width, v.height],
            depth_range: [v.near.to_bits(), v.far.to_bits()],
            flip_y: d.flip_y,
            blend_color: d.blend_color.map(f32::to_bits),
        }
    }
}

/// The sysvals of a stage whose values are kept: as many as a program has
/// today and some more; the values of others are made for each push word
/// that names them.
pub const SYSVALS_KEPT: usize = 4;

/// A stage's sysval block and its values, and the uniform buffer table of a
/// stage whose only buffer the sysvals are.
#[derive(Clone, Copy, Debug, Default)]
pub struct StageConstants {
    pub block: Option<Block>,
    pub values: [[u32; 4]; SYSVALS_KEPT],
    pub table: Option<Block>,
}

/// The runs of a stage's push words that are kept.
const MAX_RUNS: usize = 24;

/// Push words that follow one another in the push block and where they come
/// from: `len` dwords from `from` on, of the uniform storage or of
/// [`StageConstants::values`].
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    sysvals: bool,
    from: u16,
    len: u16,
}

/// Where a stage's push words come from. They are walked at every draw, and
/// a matrix or an array of vectors is one run of them.
#[derive(Clone, Copy, Debug, Default)]
pub struct PushSources {
    /// How many words the runs give; 0 for words they cannot.
    words: usize,
    n: usize,
    runs: [Run; MAX_RUNS],
}

impl PushSources {
    /// The sources of `push`; none for words of another kind, or of too
    /// many runs.
    fn set(&mut self, push: &[PushWord]) {
        (self.words, self.n) = (0, 0);
        for w in push {
            let (sysvals, at) = match *w {
                PushWord::Uniform { dword } => (false, dword),
                PushWord::Sysval { sysval, component } if sysval < SYSVALS_KEPT && component < 4 => {
                    (true, 4 * sysval + component)
                }
                _ => return,
            };
            let Ok(at) = u16::try_from(at) else { return };
            if let Some(r) = self.n.checked_sub(1).and_then(|k| self.runs.get_mut(k)) {
                if r.sysvals == sysvals && r.from.checked_add(r.len) == Some(at) {
                    r.len += 1;
                    continue;
                }
            }
            let Some(r) = self.runs.get_mut(self.n) else { return };
            *r = Run { sysvals, from: at, len: 1 };
            self.n += 1;
        }
        self.words = push.len();
    }

    /// The stage's `words` push words into `out`, or false when the runs do
    /// not give them: from its uniform storage and its sysvals' values,
    /// against which the words were checked at the program's first draw.
    pub fn fill(&self, out: &mut [[u8; 4]], uniforms: &[u32], values: &[[u32; 4]; SYSVALS_KEPT], words: usize) -> bool {
        if self.words != words {
            return false;
        }
        let mut rest = out;
        for r in &self.runs[..self.n] {
            let of = if r.sysvals { values.as_flattened() } else { uniforms };
            let (from, len) = (usize::from(r.from), usize::from(r.len));
            let (Some(from), Some((to, more))) = (of.get(from..from + len), rest.split_at_mut_checked(len)) else {
                return false;
            };
            for (o, w) in to.iter_mut().zip(from) {
                *o = w.to_le_bytes();
            }
            rest = more;
        }
        true
    }
}

/// What the frame's last draw leaves for the same draw again beside its
/// job ([`Repeat::job`]).
#[derive(Clone, Copy, Debug)]
pub struct LastJob {
    /// The bytes of a vertex's varyings.
    pub varying_bytes: u32,
    /// Each stage's push words.
    pub push: [usize; 2],
}

/// An Indexed Vertex Job, packed.
#[derive(Clone, Copy, Debug)]
pub struct JobBytes(pub [u8; IndexedVertexJob::LENGTH]);

impl Default for JobBytes {
    fn default() -> Self {
        JobBytes([0; IndexedVertexJob::LENGTH])
    }
}

/// The blocks of the frame's last draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct Repeat {
    /// The programs everything here but the textures is of.
    of: Option<Programs>,
    /// The varying records of the vertex and of the fragment stage.
    pub varyings: Option<(Option<Block>, Option<Block>)>,
    /// The vertex Renderer State.
    pub vertex_state: Option<Block>,
    pub attributes: Option<AttributeBlocks>,
    pub fragment: Option<(FragmentState, Block)>,
    pub vertex_textures: Option<TextureBlocks>,
    pub fragment_textures: Option<TextureBlocks>,
    /// What [`Repeat::constants`] are of.
    pub sysvals: Option<SysvalState>,
    /// The vertex and the fragment stage's.
    pub constants: [StageConstants; 2],
    pub push: [PushSources; 2],
    /// The Viewport, and what it is made of: the depth range's bits and the
    /// box.
    pub viewport: Option<([u32; 6], Block)>,
    /// The last draw's job, its header zero, and the varying buffers it
    /// names (the general one, the positions', the zeroed one after them),
    /// for a draw that [`Repeat::last`] says may have them.
    pub job: JobBytes,
    pub varying_buffers: [[u8; AttributeBuffer::LENGTH]; 3],
    /// None once a draw begins, until it has recorded such a job: one that
    /// leaves no pixel, or is refused, records none.
    pub last: Option<LastJob>,
}

impl Repeat {
    /// A draw of `programs` begins: whether the last one had them. If not,
    /// what was of its programs is gone.
    pub fn begin(&mut self, programs: Option<Programs>) -> bool {
        if programs.is_some() && self.of == programs {
            return true;
        }
        self.of = programs;
        (self.varyings, self.vertex_state, self.attributes, self.fragment) = (None, None, None, None);
        self.sysvals = None;
        false
    }

    /// The push words of the draw's two stages, once they are checked.
    pub fn push_of(&mut self, vertex: &[PushWord], fragment: &[PushWord]) {
        self.push[0].set(vertex);
        self.push[1].set(fragment);
    }

    /// The last draw may be drawn again from its job: a draw of one
    /// instance, whose uniforms are push words that [`PushSources`] gives
    /// and whose every other block is kept here.
    pub fn whole(&self, push: [usize; 2]) -> bool {
        self.keeps()
            && self.sysvals.is_some()
            && self.constants.iter().all(|c| c.table.is_some())
            && self.push.iter().zip(push).all(|(p, n)| p.words == n)
    }

    /// Whether what is made for this draw may be kept.
    pub fn keeps(&self) -> bool {
        self.of.is_some()
    }
}
