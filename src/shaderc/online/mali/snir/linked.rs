// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A program's two shaders translated and linked once, for all its
//! compiles. Mesa has one shader a stage from the link and the driver's
//! create, and each compile clones it (`panfrost_shader_compile`,
//! pan_shader.c:105); the vertex shader's compile clones it once more near
//! its end, where the position and the varying program part
//! (bifrost_compile.c:4374-4400). The fragment shader's compile takes the
//! vertex shader's varying layout alone. [`link`] is the steps up to the
//! compiles, [`Linked::lower_vertex`] the vertex shader's compile up to
//! that second clone, which is [`Linked::vertex`]; a shader's last compile
//! takes the shader itself.
//!
//! The front end's modules and the tables of the translation and the link
//! go before the compiles, which hold the two linked shaders and their own
//! copy: less than the link held.
//!
//! A stage's module is the largest thing the link holds beside the
//! shaders, and its translation rewrites it into tables of its own. So the
//! link holds no module: it takes each stage's interface first
//! (`product::interface`), which is all the link and the other stage's
//! translation read of a stage, and each stage goes through the front end
//! again right before its translation, which owns that module and packs
//! its rewrites over it (`product::at_ssa_owned`).

use super::io_link::VaryingLink;
use super::link_varyings::{Place, Placement};
use super::pipeline::{self, LinkedPair, Variant};
use super::product::{ahead_of_link, at_ssa_owned, front, interface, interface_of, precisions, Interface, Sources};
use super::{compact_linked, mode, PassError, Rows, Shader};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::Module;
use crate::shaderc::online::lower::Lowered;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

type R<T> = Result<T, PassError>;

fn oom<E>(_: E) -> PassError {
    PassError::Mali(super::super::MaliError::OutOfScratch)
}

/// A program linked once ([`link`]): its two shaders, which each compile
/// copies or, a shader's last one, takes, and what the compiles read
/// besides. The fragment shader has one compile and is the larger one of
/// most programs, so it goes first: its compile then holds the linked
/// vertex shader, and the vertex shader's hold nothing of it.
pub struct Linked<'a> {
    pub a: &'a Arena<'a>,
    /// Where the program starts in the arena, and where its fragment
    /// shader does, above all else.
    mark: usize,
    fs_mark: usize,
    /// None once their last compiles took them.
    vs: Option<Shader<'a, 'a>>,
    fs: Option<Shader<'a, 'a>>,
    pub pair: LinkedPair,
    /// The stages' uniform rows: all the compiles read of the front end's
    /// modules, which are gone.
    vs_rows: Rows<'a>,
    fs_rows: Rows<'a>,
    /// The vertex shader has IDVS ([`pipeline::vertex_common`]); None until
    /// [`Linked::lower_vertex`] ran.
    idvs: Option<bool>,
}

impl<'a> Linked<'a> {
    /// The fragment shader, for its compile, and the place in the arena
    /// above which that compile holds it and its own tables alone. Before
    /// the vertex shader's compiles.
    pub fn take_fragment(&mut self) -> R<(Shader<'a, 'a>, usize)> {
        Ok((self.fs.take().ok_or(GONE)?, self.fs_mark))
    }

    /// The fragment shader's compile is over: all it held goes.
    ///
    /// # Safety
    /// Nothing allocated in the arena since [`link`] is read again, nor the
    /// fragment shader.
    pub unsafe fn fragment_done(&mut self) -> R<()> {
        let vs = self.vs.as_mut().ok_or(GONE)?;
        // SAFETY: the caller's contract; the vertex shader and the rows are
        // all that is read of the program from here on.
        unsafe { compact_linked(self.a, &mut [vs], &mut [&mut self.vs_rows, &mut self.fs_rows], self.mark) }?;
        Ok(())
    }

    /// The vertex shader through its compiles' common part, once for all of
    /// them ([`pipeline::vertex_common`]); whether they are the two IDVS
    /// variants or the one program without. After
    /// [`Linked::fragment_done`], before the vertex shader's compiles.
    ///
    /// # Safety
    /// As [`Linked::fragment_done`].
    pub unsafe fn lower_vertex(&mut self) -> R<bool> {
        let vs = self.vs.as_mut().ok_or(GONE)?;
        vs.instrs_to_far_end()?;
        let idvs = pipeline::vertex_common(vs, &self.pair)?;
        /* the position variant's compile holds it, and copies it. The
         * variables stay: `pair`'s sampler bindings name them */
        vs.sweep_entries();
        vs.instrs_from_far_end()?;
        // SAFETY: the caller's contract; the vertex shader and the rows are
        // all that is read of the program from here on.
        unsafe { compact_linked(self.a, &mut [vs], &mut [&mut self.vs_rows, &mut self.fs_rows], self.mark) }?;
        self.idvs = Some(idvs);
        Ok(idvs)
    }

    /// `variant` of the vertex shader `sh`, which [`Linked::vertex`] or
    /// [`Linked::take_vertex`] gave after [`Linked::lower_vertex`].
    pub fn vertex_variant(&self, sh: &mut Shader, variant: Variant) -> R<()> {
        pipeline::vertex_of(sh, &self.pair, self.idvs.ok_or(NOT_LOWERED)?, variant)
    }

    /// A copy of the vertex shader, for a compile that is not its last, and
    /// the place in the arena as [`Linked::take_fragment`] gives it.
    pub fn vertex(&self) -> R<(Shader<'a, 'a>, usize)> {
        let at = self.a.used();
        Ok((self.vs.as_ref().ok_or(GONE)?.duplicate()?, at))
    }

    /// The vertex shader, for the program's last compile, and the place in
    /// the arena as [`Linked::take_fragment`] gives it once the compile has
    /// read the rows ([`Linked::vs_module`]).
    pub fn take_vertex(&mut self) -> R<(Shader<'a, 'a>, usize)> {
        let mut vs = self.vs.take().ok_or(GONE)?;
        vs.instrs_to_far_end()?;
        Ok((vs, self.mark))
    }

    pub fn vs_module(&self) -> Module<'_> {
        Module { uniforms: self.vs_rows.as_slice(), ..Module::empty(SHC_STAGE_VERTEX) }
    }

    pub fn fs_module(&self) -> Module<'_> {
        Module { uniforms: self.fs_rows.as_slice(), ..Module::empty(SHC_STAGE_FRAGMENT) }
    }
}

/// A vertex variant asked for before [`Linked::lower_vertex`].
const NOT_LOWERED: PassError =
    PassError::Refused { pass: "a linked program", shape: "a vertex variant before the vertex shader's common part" };

/// A compile asked for a shader after its last one.
const GONE: PassError = PassError::Refused { pass: "a linked program", shape: "a shader its last compile took" };

/// What [`link`] shows its caller of the stages before their interfaces
/// go.
pub struct Facts<'l, 'a> {
    /// The stages' interfaces (`product::Interface::m`): no instruction.
    pub vm: &'l Module<'a>,
    pub fm: &'l Module<'a>,
    /// The sampler bindings whose look-ups a sampler-state variant would
    /// remap, of both stages (`product::Interface::mag_sensitivity`).
    pub mag_sensitivity: u32,
    pub placement: &'l Placement<'a>,
    pub places: &'l [Place],
    pub pair: &'l LinkedPair,
}

/// What [`link`] shows its caller: the arena and the two stages, the
/// vertex shader's first, as the front end reads them. `'f` bounds what the
/// closure borrows.
type Read<'f, 'a> = dyn FnMut(&Arena<'a>, &Lowered<'a>, &Lowered<'a>) -> R<()> + 'f;

/// The two stages' interfaces, each packed down to where its stage
/// started, the vertex shader's first; `read` is shown the two stages as
/// the front end reads them ([`link`]).
///
/// With a `read`, both modules are whole at once, for it alone. The vertex
/// shader's interface is then taken of the module `read` saw; the fragment
/// shader's module lies above it and cannot be packed below it
/// (`lower::relocate_with` moves one module), so it goes, and the stage
/// goes through the front end once more for its interface.
fn interfaces<'a>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    read: Option<&mut Read<'_, 'a>>,
) -> R<(Interface<'a>, Interface<'a>)> {
    let Some(read) = read else {
        let vi = interface(SHC_STAGE_VERTEX, src.vs, src.map, a)?;
        return Ok((vi, interface(SHC_STAGE_FRAGMENT, src.fs, None, a)?));
    };
    let mark = a.used();
    let (vl, bound) = front(SHC_STAGE_VERTEX, src.vs, src.map, a)?;
    let vertex = a.used();
    let (fl, _) = front(SHC_STAGE_FRAGMENT, src.fs, None, a)?;
    read(a, &vl, &fl)?;
    // SAFETY: `read` keeps nothing of the arena, and `fl` is not read
    // again.
    unsafe { a.reset_to(vertex) };
    // SAFETY: `vl` and `bound` were made from `mark` on, and nothing else
    // made since is read again.
    let vi = unsafe { interface_of(vl, bound, mark, a) }?;
    Ok((vi, interface(SHC_STAGE_FRAGMENT, src.fs, None, a)?))
}

/// Program `src` through the front end, the translation and the link in the
/// arena `a`, for `arch`: of what it allocates, the [`Linked`] alone stays,
/// at the arena's top. `mag_switch` is the vertex shader's
/// (`product::at_ssa_owned`).
///
/// `read` is shown the two stages as the front end reads them, first: what
/// else a caller needs of the sources, it takes there. A caller that needs
/// nothing gives none, and the link then never holds a whole module beside
/// the other stage's ([`interfaces`]).
///
/// The vertex shader comes first and runs its passes ahead of the link
/// ([`ahead_of_link`]), so that the fragment shader's translation, the
/// deepest step, works above a small shader. Under a stage's translation
/// lie the two interfaces, the link's small tables, the source's copy and,
/// for the fragment shader, that vertex shader; no module. `facts` reads
/// what the record takes of the interfaces, and holds no reference to them
/// after.
pub fn link<'a>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    arch: u32,
    mag_switch: u32,
    read: Option<&mut Read<'_, 'a>>,
    facts: &mut dyn FnMut(Facts<'_, 'a>) -> R<()>,
) -> R<Linked<'a>> {
    let mark = a.used();
    let (vi, fi) = interfaces(a, src, read)?;
    let look_up = vi.es3_look_up.or(fi.es3_look_up);
    if let Some(shape) = look_up.filter(|_| arch != 7) {
        return Err(PassError::Refused { pass: super::scope::PASS, shape });
    }
    let (vm, fm) = (&vi.m, &fi.m);
    let placement = Placement::of(vm, fm, a)?;
    let places: &[Place] = placement.places(fm, a)?;
    /* the uniform rows and the room of the precision lists come before the
     * shaders */
    let mut vs_rows = Rows::new();
    vs_rows.extend_from_slice(a, vm.uniforms).map_err(oom)?;
    let mut fs_rows = Rows::new();
    fs_rows.extend_from_slice(a, fm.uniforms).map_err(oom)?;
    let vs_room = a.alloc_filled(vm.outputs.len(), (0u8, 0u8, 0u8)).map_err(oom)?;
    let fs_room = a.alloc_filled(fm.inputs.len(), (0u8, 0u8, 0u8)).map_err(oom)?;
    let fs_prec = a.alloc_filled(fm.inputs.len(), (0u8, 0u8)).map_err(oom)?;
    let shaders = a.used();
    let mut vs = at_ssa_owned(SHC_STAGE_VERTEX, src.vs, placement, &vi.fp16, vi.bound, mag_switch, a)?;
    let vs_prec = precisions(&vs, mode::SHADER_OUT, vs_room, a)?;
    ahead_of_link(&mut vs, arch)?;
    let mut fs = at_ssa_owned(SHC_STAGE_FRAGMENT, src.fs, placement, &fi.fp16, None, 0, a)?;
    let fs_prec3 = precisions(&fs, mode::SHADER_IN, fs_room, a)?;
    let fs_prec = &mut fs_prec[..fs_prec3.len()];
    for (o, x) in fs_prec.iter_mut().zip(fs_prec3) {
        *o = (x.0, x.2);
    }
    let link = VaryingLink { fs_precision: Some(fs_prec), vs_precision: Some(vs_prec), places: Some(places) };
    // SAFETY: the interfaces, the places and the precisions lie below
    // `shaders`; above it only the two shaders are read again, and their
    // names in the sources' copies through them.
    let pair = unsafe { pipeline::link_pair(&mut vs, &mut fs, arch, &link, shaders) }?;
    let mag_sensitivity = vi.mag_sensitivity | fi.mag_sensitivity;
    facts(Facts { vm, fm, mag_sensitivity, placement: &placement, places, pair: &pair })?;
    /* the compiles hold the vertex shader, or copy it: without the entries
     * the link's passes left dead (not the variables: `pair`'s sampler
     * bindings name them) */
    vs.sweep_entries();
    fs.sweep_entries();
    // SAFETY: what this function allocated above `mark` is not read again
    // but for the two shaders, the rows and the rows' names: `pair` holds
    // no reference, and nothing else is returned.
    let mut pack =
        |vs: &mut _, fs: &mut _| unsafe { compact_linked(a, &mut [vs, fs], &mut [&mut vs_rows, &mut fs_rows], mark) };
    let fs_mark = match pack(&mut vs, &mut fs)? {
        Some(at) => at,
        /* a table of the vertex shader that grew in the link lies above one
         * of the fragment shader's: this one moves up whole */
        None => {
            fs.instrs_from_far_end()?;
            fs = fs.duplicate()?;
            pack(&mut vs, &mut fs)?.ok_or_else(|| oom(()))?
        }
    };
    Ok(Linked { a, mark, fs_mark, vs: Some(vs), fs: Some(fs), pair, vs_rows, fs_rows, idvs: None })
}
