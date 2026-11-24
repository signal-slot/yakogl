// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_constant_folding.c and
// nir.c (nir_function_impl_lower_instructions) (MIT; holder from those
// files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_constant_folding`: an ALU operation of constants becomes the
//! constant it computes, and an IO intrinsic's constant offset moves into
//! its base and location.
//!
//! Panfrost runs it in `bi_optimize_loop` (bifrost_nir.c:242), the late
//! loop (:340, :367), after `nir_lower_load_const_to_scalar` (:1283), after
//! `nir_lower_io` (pan_shader.c:577) and in the IDVS variant loop
//! (bifrost_compile.c:4394); the GLSL linker in `gl_nir_opts`
//! (docs/notes/mali-shader-nir.md 5.1 L3, 5.2 D3, 5.4, 5.5).
//!
//! The fold is [`fold::eval`], Mesa's `nir_eval_const_opcode` with a GL
//! shader's float controls. Mesa passes no poison mask
//! (`const_value_for_alu`, :50-52), so the mask `eval` gives is not read
//! (the note's question Q2). An operation of a constant and a `bcsel` of
//! two constants folds twice into a new `bcsel` (`nir_try_constant_fold_alu`,
//! :95-171).
//!
//! The walk is `nir_shader_lower_instructions` (nir.c:2308-2380), as in
//! `lower_alu_width`: blocks in program order, the replacement after the
//! instruction, the old uses moved to it in their order, the instruction
//! removed with the sources that die with it
//! ([`Shader::instr_free_and_dce`]), and the walk goes on with the first new
//! instruction.
//!
//! Refused by name, before the shader changes: an operation `eval` does
//! not have ([`fold::REFUSED`]) whose sources are all constants or ALU
//! results (it could become foldable during the walk), and a texture
//! instruction with a source the texture folds read (`txb`, `txd`, a
//! texture, sampler or texel offset; `try_fold_tex`, :573-594). A
//! `demote_if` of a constant goes (a `demote` in its place when it is
//! true). The other intrinsics the C folds (`terminate_if`, `load_constant`,
//! derivatives, votes, shuffles, ballots, the per-vertex and per-primitive
//! IO) are not in the generated table, and a `load_deref` folds only from a
//! `nir_var_mem_constant` variable, a mode the core has none of.

use super::super::MaliError;
use super::print::io_offset_src_number;
use super::{
    fold, metadata, op_is_vec, AluType, Builder, Cursor, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp,
    PassError, Shader, TexOp, TexSrcType,
};

const PASS: &str = "nir_opt_constant_folding";

type R<T> = Result<T, PassError>;

/// What folding an instruction gave.
enum Folded {
    /// A new def that takes the instruction's uses.
    Def(DefId),
    /// The instruction changed in place (`NIR_LOWER_INSTR_PROGRESS`).
    Progress,
    /// The instruction goes (`NIR_LOWER_INSTR_PROGRESS_REPLACE`).
    Replace,
    None,
}

/// The load_const behind a def, if it is one (`nir_src_as_load_const`).
fn as_load_const(sh: &Shader, d: DefId) -> Option<InstrId> {
    let i = sh.def_instr(d);
    matches!(sh.instr(i).kind, Kind::LoadConst { .. }).then_some(i)
}

/// `is_bcsel_with_two_constants` (:58-67).
fn is_bcsel_with_two_constants(sh: &Shader, d: DefId) -> bool {
    let i = sh.def_instr(d);
    let Kind::Alu { op: NirOp::Bcsel, .. } = sh.instr(i).kind else { return false };
    let cond = sh.instr_src(i, 0);
    sh.def(d).comps == 1
        && sh.src(cond).swizzle[0] == 0
        && sh.def(sh.src_def(cond)).comps == 1
        && as_load_const(sh, sh.src_def(sh.instr_src(i, 1))).is_some()
        && as_load_const(sh, sh.src_def(sh.instr_src(i, 2))).is_some()
}

/// `should_fold_bcsel` (:69-93).
fn should_fold_bcsel(sh: &Shader, alu: InstrId, op: NirOp) -> bool {
    if sh.def(sh.instr(alu).def).bits > 32 {
        return false;
    }
    if matches!(op, NirOp::U2u8 | NirOp::I2i8 | NirOp::U2u16 | NirOp::I2i16 | NirOp::U2u32 | NirOp::I2i32) {
        return false;
    }
    if op == NirOp::Mov || op_is_vec(op) {
        return false;
    }
    op != NirOp::Fneg
}

/// The bit size `nir_try_constant_fold_alu` gives the fold (:98-123,
/// :142-143).
fn fold_bit_size(sh: &Shader, alu: InstrId, op: NirOp) -> u32 {
    let info = op.info();
    let mut bit_size = 0;
    if AluType(info.output_type).size() == 0 {
        bit_size = sh.def(sh.instr(alu).def).bits as u32;
    }
    for n in 0..info.num_inputs as usize {
        if bit_size == 0 && AluType(info.input_types[n]).size() == 0 {
            bit_size = sh.def(sh.src_def(sh.instr_src(alu, n as u32))).bits as u32;
        }
    }
    if bit_size == 0 {
        32
    } else {
        bit_size
    }
}

/// `const_value_for_alu` (:39-56): the fold, as a new load_const at the
/// builder.
fn const_value_for_alu(b: &mut Builder, alu: InstrId, op: NirOp, bit_size: u32, src: &[[u64; 16]]) -> R<DefId> {
    let d = *b.sh.def(b.sh.instr(alu).def);
    let mut dest = [0u64; 16];
    /* None is refused before the walk (`check`). */
    fold::eval(op, d.comps as usize, bit_size, src, &mut dest)
        .ok_or(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex)))?;
    Ok(b.load_const(d.bits, &dest[..d.comps as usize])?)
}

/// The values a source of `alu` reads from the load_const `lc` through
/// `swz` (`load_const->value[swizzle[j]]`).
fn read(sh: &Shader, alu: InstrId, n: u32, lc: InstrId, swz: impl Fn(usize) -> u8) -> [u64; 16] {
    let mut v = [0u64; 16];
    for (j, x) in v.iter_mut().enumerate().take(sh.ssa_alu_instr_src_components(alu, n) as usize) {
        *x = sh.const_values(lc)[swz(j) as usize];
    }
    v
}

/// `nir_try_constant_fold_alu` (:95-171).
fn try_fold_alu(sh: &mut Shader, alu: InstrId, op: NirOp) -> R<Folded> {
    let info = op.info();
    let num_inputs = info.num_inputs as usize;
    let mut src = [[0u64; 16]; 4];
    let mut bcsel = DefId::NONE;
    for n in 0..num_inputs {
        let s = sh.instr_src(alu, n as u32);
        let (d, swz) = (sh.src_def(s), sh.src(s).swizzle);
        if let Some(lc) = as_load_const(sh, d) {
            src[n] = read(sh, alu, n as u32, lc, |j| swz[j]);
            continue;
        }
        /* A bcsel of two constants. */
        if should_fold_bcsel(sh, alu, op) && is_bcsel_with_two_constants(sh, d) {
            let bi = sh.def_instr(d);
            let cond = sh.src_def(sh.instr_src(bi, 0));
            /* More than one bcsel source: the same condition. */
            if !bcsel.is_none() && cond != bcsel {
                return Ok(Folded::None);
            }
            bcsel = cond;
            let then_src = sh.instr_src(bi, 1);
            let (lc, bswz) = (sh.def_instr(sh.src_def(then_src)), sh.src(then_src).swizzle);
            src[n] = read(sh, alu, n as u32, lc, |j| bswz[swz[j] as usize]);
        } else {
            return Ok(Folded::None);
        }
    }
    let bit_size = fold_bit_size(sh, alu, op);
    let mut b = Builder::at(sh, Cursor::AfterInstr(alu));
    if bcsel.is_none() {
        return const_value_for_alu(&mut b, alu, op, bit_size, &src[..num_inputs]).map(Folded::Def);
    }
    let then_const = const_value_for_alu(&mut b, alu, op, bit_size, &src[..num_inputs])?;
    /* The second constant of every bcsel source. */
    for (n, sv) in src.iter_mut().enumerate().take(num_inputs) {
        let s = b.sh.instr_src(alu, n as u32);
        let (d, swz) = (b.sh.src_def(s), b.sh.src(s).swizzle);
        let bi = b.sh.def_instr(d);
        if !matches!(b.sh.instr(bi).kind, Kind::Alu { .. }) {
            continue;
        }
        let else_src = b.sh.instr_src(bi, 2);
        let (lc, bswz) = (b.sh.def_instr(b.sh.src_def(else_src)), b.sh.src(else_src).swizzle);
        *sv = read(b.sh, alu, n as u32, lc, |j| bswz[swz[j] as usize]);
    }
    let else_const = const_value_for_alu(&mut b, alu, op, bit_size, &src[..num_inputs])?;
    Ok(Folded::Def(b.alu(NirOp::Bcsel, &[bcsel.into(), then_const.into(), else_const.into()])?))
}

/// `is_dual_slot_io` (:248-261).
fn is_dual_slot_io(sh: &Shader, i: InstrId, op: NirIntrinsic) -> bool {
    let d = if op == NirIntrinsic::StoreOutput { sh.src_def(sh.instr_src(i, 0)) } else { sh.instr(i).def };
    sh.def(d).bits == 64 && sh.def(d).comps >= 3
}

/// The IO case of `try_fold_intrinsic` (:411-464) for the IO intrinsics
/// of the table (`load_input`, `load_interpolated_input`,
/// `store_output`); panfrost sets neither `disable_*_offset_src_constant_folding`
/// and the stages are vertex and fragment.
fn try_fold_io(sh: &mut Shader, i: InstrId, op: NirIntrinsic) -> R<Folded> {
    let Some(mut sem) = sh.io_semantics(i) else { return Ok(Folded::None) };
    let Some(n) = io_offset_src_number(op.name()) else { return Ok(Folded::None) };
    let offset = sh.instr_src(i, n);
    let Some(lc) = as_load_const(sh, sh.src_def(offset)) else { return Ok(Folded::None) };
    if sem.per_view {
        return Ok(Folded::None);
    }
    /* nir_src_as_uint of a one-component source. */
    let off = sh.const_values(lc)[0] as u32;
    let mut progress = false;
    if off != 0 {
        let base = sh.index(i, NirIndex::Base).unwrap_or(0);
        sh.set_index(i, NirIndex::Base, base.wrapping_add(off as i32));
        sem.location = sem.location.wrapping_add(off as u8);
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let zero = b.imm(32, 0)?;
        sh.src_rewrite(offset, zero);
        progress = true;
    }
    /* Non-indirect indexing reduces num_slots. */
    sem.num_slots = if is_dual_slot_io(sh, i, op) { 2 } else { 1 };
    let original = sh.io_semantics(i).unwrap_or(sem);
    progress |= original != sem;
    sh.set_io_semantics(i, sem);
    Ok(if progress { Folded::Progress } else { Folded::None })
}

/// The `demote_if` case of `try_fold_intrinsic` (:268-289): of a constant
/// condition it goes, a `demote` after it when the condition is true.
fn try_fold_demote_if(sh: &mut Shader, i: InstrId) -> R<Folded> {
    let Some(c) = as_load_const(sh, sh.src_def(sh.instr_src(i, 0))) else { return Ok(Folded::None) };
    if sh.const_values(c)[0] != 0 {
        Builder::at(sh, Cursor::AfterInstr(i)).intrinsic(NirIntrinsic::Demote, 0, 0, &[], &[])?;
    }
    Ok(Folded::Replace)
}

/// `try_fold_instr` (:596-610).
fn try_fold_instr(sh: &mut Shader, i: InstrId) -> R<Folded> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => try_fold_alu(sh, i, op),
        Kind::Intrinsic { op, .. } => match op {
            NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::StoreOutput => {
                try_fold_io(sh, i, op)
            }
            NirIntrinsic::DemoteIf => try_fold_demote_if(sh, i),
            _ => Ok(Folded::None),
        },
        /* Refused by `check` when a texture fold could apply. */
        _ => Ok(Folded::None),
    }
}

/// Whether a def is a constant or an ALU result.
fn may_be_constant(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. } | Kind::Alu { .. })
}

/// The refusals, before any change.
fn check(sh: &Shader) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Alu { op, .. } => {
                    let bits = fold_bit_size(sh, i, op);
                    if let Some(&(_, _, why)) = fold::REFUSED.iter().find(|r| r.0 == op && r.1 == bits) {
                        if sh.instr_srcs(i).all(|s| may_be_constant(sh, sh.src_def(s))) {
                            return Err(PassError::Refused { pass: PASS, shape: why });
                        }
                    }
                }
                Kind::Tex(n) => {
                    let folds = matches!(sh.tex(n).op, TexOp::Txb | TexOp::Txd)
                        || sh.instr_srcs(i).any(|s| {
                            matches!(
                                sh.src(s).tex_src_type,
                                TexSrcType::TextureOffset | TexSrcType::SamplerOffset | TexSrcType::Offset
                            )
                        });
                    if folds {
                        return Err(PassError::Refused {
                            pass: PASS,
                            shape: "a texture fold (txb, txd, a texture, sampler or texel offset)",
                        });
                    }
                }
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// The next instruction in program order from `i` on (`cursor_next_instr`
/// of `nir_before_instr`), `NONE` past the last block; `block` is `i`'s
/// block when `i` is `NONE`.
fn next_from(sh: &Shader, i: InstrId, block: super::BlockId) -> InstrId {
    if !i.is_none() {
        return i;
    }
    let mut b = sh.block_cf_tree_next(block);
    while !b.is_none() {
        let first = sh.block_first_instr(b);
        if !first.is_none() {
            return first;
        }
        b = sh.block_cf_tree_next(b);
    }
    InstrId::NONE
}

/// `nir_opt_constant_folding` (:612-633): true when something folded.
pub fn opt_constant_folding(sh: &mut Shader) -> R<bool> {
    check(sh)?;
    let mut progress = false;
    let start = sh.start_block();
    let mut i = next_from(sh, sh.block_first_instr(start), start);
    while !i.is_none() {
        let block = sh.instr(i).block;
        match try_fold_instr(sh, i)? {
            Folded::Def(new_def) => {
                let old = sh.instr(i).def;
                sh.def_rewrite_uses(old, new_def);
                /* The walk goes on with the first new instruction. */
                let next = sh.instr_next(i);
                sh.instr_free_and_dce(i);
                progress = true;
                i = next_from(sh, next, block);
            }
            Folded::Progress => {
                progress = true;
                i = next_from(sh, sh.instr_next(i), block);
            }
            Folded::Replace => {
                let next = sh.instr_next(i);
                sh.instr_free_and_dce(i);
                progress = true;
                i = next_from(sh, next, block);
            }
            Folded::None => i = next_from(sh, sh.instr_next(i), block),
        }
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::super::parse::{check, run};
    use super::super::{AluType, Builder, PassError, SamplerDim, Shader, Stage, Tex, TexOp, TexSrcType};
    use super::opt_constant_folding;
    use crate::shaderc::online::arena::Arena;

    /// A conversion of a constant vector becomes the converted constant,
    /// and the old constant goes with it. gm2_locals_scalar (fragment), the
    /// 2nd nir_opt_constant_folding of the stream.
    #[test]
    fn a_conversion_of_a_constant_folds() {
        check(Stage::Fragment, LOCALS_BEFORE, Some(LOCALS_AFTER), &mut opt_constant_folding);
    }

    /// An input load at a constant offset (a mat2's second column): the
    /// `iadd` folds, then the offset moves into base and location and the
    /// load takes one slot; the comment stays the variable's name.
    /// vsattr_matcol (vertex), the 4th nir_opt_constant_folding.
    #[test]
    fn a_constant_io_offset_moves_into_the_base() {
        check(Stage::Vertex, MATCOL_BEFORE, Some(MATCOL_AFTER), &mut opt_constant_folding);
    }

    /// Folds in the blocks of an `if` and after it.
    /// deqp_intrnd_bool_uniform_select_comb (fragment), the 2nd
    /// nir_opt_constant_folding.
    #[test]
    fn folds_in_every_block() {
        check(Stage::Fragment, SELECT_BEFORE, Some(SELECT_AFTER), &mut opt_constant_folding);
    }

    /// Nothing to fold: no progress, as Mesa printed no NIR after the 3rd
    /// nir_opt_constant_folding of alu_flatlast (fragment).
    #[test]
    fn nothing_to_fold() {
        check(Stage::Fragment, FLATLAST_SAME, None, &mut opt_constant_folding);
    }

    /// A 64-bit `fsin` of a constant: fold.rs has no 64-bit sine, so the
    /// shader is refused before it changes (a hand-made shader).
    #[test]
    fn a_fold_eval_does_not_have_is_refused() {
        const FSIN64: &str = r"impl main {
    block b0:  // preds:
    64    %0 = load_const (0x3ff0000000000000)
    64    %1 = fsin %0 (0x3ff0000000000000)
               // succs: b1
    block b1:
}
";
        assert_eq!(
            run(Stage::Vertex, FSIN64, &mut opt_constant_folding),
            Err(PassError::Refused {
                pass: "nir_opt_constant_folding",
                shape: "the function sin (fold_helpers.rs has no sin64)"
            })
        );
    }

    /// A `txb` is refused (the texture folds are not ported).
    #[test]
    fn a_texture_fold_is_refused() {
        let mut buf = std::vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let coord = b.load_const(32, &[0, 0]).unwrap();
        let bias = b.imm_f32(0.0).unwrap();
        let tex = Tex {
            op: TexOp::Txb,
            dim: SamplerDim::D2,
            dest_type: AluType::FLOAT32,
            coord_components: 2,
            is_array: false,
            is_shadow: false,
            is_new_style_shadow: false,
            is_sparse: false,
            component: 0,
            array_is_lowered_cube: false,
            is_gather_implicit_lod: false,
            skip_helpers: false,
            tg4_offsets: [[0; 2]; 4],
            texture_non_uniform: false,
            sampler_non_uniform: false,
            embedded_sampler: false,
            offset_non_uniform: false,
            can_speculate: false,
            texture_index: 0,
            sampler_index: 0,
            backend_flags: 0,
        };
        let i = b.sh.tex_create(tex, &[(TexSrcType::Coord, coord), (TexSrcType::Bias, bias)], 4, 32).unwrap();
        b.insert(i).unwrap();
        assert_eq!(
            opt_constant_folding(&mut sh),
            Err(PassError::Refused {
                pass: "nir_opt_constant_folding",
                shape: "a texture fold (txb, txd, a texture, sampler or texel offset)"
            })
        );
    }

    const LOCALS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump float v (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    16x3  %1 = f2fmp %0 (0.000000, 0.000000, 1.000000)
    32    %2 = deref_var &v (shader_in mediump float)
    32    %3 = @load_deref (%2) (access=none)
    16    %4 = f2fmp %3
    32    %5 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %6 = vec4 %4, %1.x, %1.y, %1.z
    32x4  %7 = f2f32 %6
               @store_deref (%5, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const LOCALS_AFTER: &str = r"impl main {
    block b0:  // preds:
    16x3  %0 = load_const (0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 1.000000)
    32    %1 = deref_var &v (shader_in mediump float)
    32    %2 = @load_deref (%1) (access=none)
    16    %3 = f2fmp %2
    32    %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %5 = vec4 %3, %0 (0x0, 0x0, 0x3c00).x, %0 (0x0, 0x0, 0x3c00).y, %0 (0x0, 0x0, 0x3c00).z
    32x4  %6 = f2f32 %5
               @store_deref (%4, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const MATCOL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp mat2 m (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
    block b0:   // preds:
    32     %0 = load_const (0x00000001)
    32     %1 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32     %3 = load_const (0x00000000)
    32x4   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
                @store_deref (%1, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &m (shader_in highp mat2)
    32     %6 = deref_array &(*%5)[1] (shader_in highp vec2)  // &m[1]
    32     %7 = load_const (0x00000000)
    32     %8 = iadd %7 (0x0), %0 (0x1)
    32x2   %9 = @load_input (%8) (base=0, range=2, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=2)  // m
    32    %10 = deref_var &b (shader_in highp vec4)
    32    %11 = load_const (0x00000000)
    32x4  %12 = @load_input (%11 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // b
    32    %13 = deref_var &out@v-temp (function_temp mediump vec4)
    32x4  %14 = vec4 %9.x, %9.y, %12.x, %12.y
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %17 = @load_deref (%15) (access=none)
    32    %18 = load_const (0x00000000)
                @store_output (%17, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %19 = deref_var &out@v-temp (function_temp mediump vec4)
    32    %20 = deref_var &v (shader_out mediump vec4)
    32x4  %21 = @load_deref (%19) (access=none)
    32    %22 = load_const (0x00000000)
                @store_output (%21, %22 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v
                // succs: b1
    block b1:
}
";
    const MATCOL_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32     %3 = load_const (0x00000000)
    32x4   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
                @store_deref (%1, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &m (shader_in highp mat2)
    32     %6 = deref_array &(*%5)[1] (shader_in highp vec2)  // &m[1]
    32     %7 = load_const (0x00000001 = 0.000000)
    32     %8 = load_const (0x00000000)
    32x2   %9 = @load_input (%8 (0x0)) (base=1, range=2, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // m
    32    %10 = deref_var &b (shader_in highp vec4)
    32    %11 = load_const (0x00000000)
    32x4  %12 = @load_input (%11 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // b
    32    %13 = deref_var &out@v-temp (function_temp mediump vec4)
    32x4  %14 = vec4 %9.x, %9.y, %12.x, %12.y
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %16 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %17 = @load_deref (%15) (access=none)
    32    %18 = load_const (0x00000000)
                @store_output (%17, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %19 = deref_var &out@v-temp (function_temp mediump vec4)
    32    %20 = deref_var &v (shader_out mediump vec4)
    32x4  %21 = @load_deref (%19) (access=none)
    32    %22 = load_const (0x00000000)
                @store_output (%21, %22 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v
                // succs: b1
    block b1:
}
";
    const SELECT_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump float16_t i (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float a (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float e (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x3   %0 = load_const (0xc0c00000, 0xbfc00000, 0x40000000) = (-6.000000, -1.500000, 2.000000)
    32x4   %1 = load_const (0x40d00000, 0x3fe00000, 0xbf800000, 0x40600000) = (6.500000, 1.750000, -1.000000, 3.500000)
    32x4   %2 = load_const (0x3f600000, 0x00000000, 0x3f400000, 0x3e800000) = (0.875000, 0.000000, 0.750000, 0.250000)
    16x4   %3 = f2fmp %1 (6.500000, 1.750000, -1.000000, 3.500000)
    16x4   %4 = f2fmp %2 (0.875000, 0.000000, 0.750000, 0.250000)
    32     %5 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4   %6 = mov %2 (0x3f600000, 0x0, 0x3f400000, 0x3e800000).xzwy
                @store_deref (%5, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &i (uniform mediump float16_t)
    16     %8 = @load_deref (%7) (access=none)
    16     %9 = load_const (0x0000 = 0.000000)
    1     %10 = fneu %8, %9 (0.000000)
    1     %11 = feq %8, %9 (0.000000)
    32    %12 = deref_var &e (shader_in mediump float)
    32    %13 = @load_deref (%12) (access=none)
    16    %14 = f2fmp %13
    1     %15 = fneu %14, %9 (0.000000)
    1     %16 = iand %15, %11
                // succs: b1 b2
    if %16 {
        block b1:   // preds: b0
        16x3  %17 = f2fmp %0 (-6.000000, -1.500000, 2.000000)
        32    %18 = deref_var &a (shader_in mediump float)
        32    %19 = @load_deref (%18) (access=none)
        16    %20 = f2fmp %19
        16x4  %21 = vec4 %17.x, %17.y, %17.z, %20
        16x4  %22 = fadd %3, %21
        32x4  %23 = f2f32 %22
                    @store_deref (%5, %23) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
    const SELECT_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x4   %0 = load_const (0x4680, 0x3f00, 0xbc00, 0x4300) = (6.500000, 1.750000, -1.000000, 3.500000)
    16x4   %1 = load_const (0x3b00, 0x0000, 0x3a00, 0x3400) = (0.875000, 0.000000, 0.750000, 0.250000) = (15104, 0, 14848, 13312)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4   %3 = load_const (0x3f600000, 0x3f400000, 0x3e800000, 0x00000000) = (0.875000, 0.750000, 0.250000, 0.000000)
                @store_deref (%2, %3 (0.875000, 0.750000, 0.250000, 0.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &i (uniform mediump float16_t)
    16     %5 = @load_deref (%4) (access=none)
    16     %6 = load_const (0x0000 = 0.000000)
    1      %7 = fneu %5, %6 (0.000000)
    1      %8 = feq %5, %6 (0.000000)
    32     %9 = deref_var &e (shader_in mediump float)
    32    %10 = @load_deref (%9) (access=none)
    16    %11 = f2fmp %10
    1     %12 = fneu %11, %6 (0.000000)
    1     %13 = iand %12, %8
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        16x3  %14 = load_const (0xc600, 0xbe00, 0x4000) = (-6.000000, -1.500000, 2.000000)
        32    %15 = deref_var &a (shader_in mediump float)
        32    %16 = @load_deref (%15) (access=none)
        16    %17 = f2fmp %16
        16x4  %18 = vec4 %14 (0xc600, 0xbe00, 0x4000).x, %14 (0xc600, 0xbe00, 0x4000).y, %14 (0xc600, 0xbe00, 0x4000).z, %17
        16x4  %19 = fadd %0 (6.500000, 1.750000, -1.000000, 3.500000), %18
        32x4  %20 = f2f32 %19
                    @store_deref (%2, %20) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
    const FLATLAST_SAME: &str = r"decl_var shader_in INTERP_MODE_FLAT none mediump vec4 v_flat (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_FLAT none mediump uint v_idx (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &v_flat (shader_in mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = deref_var &v_idx (shader_in mediump uint)
    32    %3 = @load_deref (%2) (access=none)
    32    %4 = u2f32 %3
    32    %5 = load_const (0x3e800000 = 0.250000)
    32    %6 = fmul %4, %5 (0.250000)
    32    %7 = deref_var &fragColor (shader_out mediump vec4)
    32x4  %8 = vec4 %1.x, %1.y, %1.z, %6
               @store_deref (%7, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
}
