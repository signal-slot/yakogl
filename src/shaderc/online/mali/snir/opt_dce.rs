// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_dce.c (MIT; holder from
// that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_dce`: an instruction whose def nothing live reads goes.
//!
//! Panfrost runs it next to every `nir_opt_copy_prop` (bifrost_nir.c:231,
//! :256, :342, :369, :1287), in the IDVS variant loop (bifrost_compile.c:
//! 4395) and after the scratch lowering (bifrost_nir.c:987); the GLSL
//! linker in `gl_nir_opts` (docs/notes/mali-shader-nir.md 5.1 L3, 5.4,
//! 5.5).
//!
//! The walk is Mesa's `dce_cf_list`: the control-flow list from its end,
//! an `if`'s else list before its then list and its condition marked live
//! after both, each block's instructions from the last one. A live
//! instruction marks its sources live (one bit per def index, in the
//! scratch arena); a dead one is removed at once. A loop is refused by
//! name, before the shader changes: the loop part (`loop_state`, the
//! repeated marking, `pass_flags`) is milestone M4, and the core makes no
//! loops yet.

use super::super::MaliError;
use super::{intrinsics::flags, metadata, BlockId, CfKind, CfList, DefId, InstrId, Kind, PassError, Shader};

const PASS: &str = "nir_opt_dce";

/// The live defs, one bit per `nir_def::index` (`BITSET_WORD *defs_live`).
struct Live<'b> {
    bits: &'b mut [u32],
}

impl Live<'_> {
    /// `is_def_live` (nir_opt_dce.c:42-46).
    fn test(&self, sh: &Shader, d: DefId) -> bool {
        let n = sh.def(d).index as usize;
        self.bits[n / 32] & (1 << (n % 32)) != 0
    }

    /// `mark_src_live` (:48-57) on the def a source reads.
    fn set(&mut self, sh: &Shader, d: DefId) {
        let n = sh.def(d).index as usize;
        self.bits[n / 32] |= 1 << (n % 32);
    }
}

/// `is_live` (:66-107).
fn is_live(sh: &Shader, live: &Live, i: InstrId) -> bool {
    let ins = sh.instr(i);
    match ins.kind {
        Kind::Jump { .. } => true,
        Kind::Intrinsic { op, .. } => {
            let info = op.info();
            info.flags & flags::CAN_ELIMINATE == 0 || (info.has_dest && live.test(sh, ins.def))
        }
        _ => live.test(sh, ins.def),
    }
}

/// `dce_block` (:132-169) outside a loop.
fn dce_block(sh: &mut Shader, live: &mut Live, block: BlockId) -> bool {
    let mut progress = false;
    let mut i = sh.block_last_instr(block);
    while !i.is_none() {
        let prev = sh.instr_prev(i);
        if is_live(sh, live, i) {
            /* nir_foreach_src, phi sources included (no loop: the
             * preheader test does not apply). */
            for src in sh.instr_srcs(i) {
                live.set(sh, sh.src_def(src));
            }
        } else {
            sh.instr_remove(i);
            progress = true;
        }
        i = prev;
    }
    progress
}

/// `dce_cf_list` (:171-238) without the loop case.
fn dce_cf_list(sh: &mut Shader, live: &mut Live, list: CfList) -> bool {
    let mut progress = false;
    let mut c = list.last;
    while !c.is_none() {
        let prev = sh.cf(c).prev;
        match sh.cf(c).kind {
            CfKind::Block(b) => progress |= dce_block(sh, live, b),
            CfKind::If { cond, then_list, else_list, .. } => {
                progress |= dce_cf_list(sh, live, else_list);
                progress |= dce_cf_list(sh, live, then_list);
                live.set(sh, sh.src_def(cond));
            }
            CfKind::Loop { .. } => unreachable!("refused before the walk"),
        }
        c = prev;
    }
    progress
}

/// Whether `list` holds a loop at any depth.
fn has_loop(sh: &Shader, list: CfList) -> bool {
    let mut c = list.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(_) => {}
            CfKind::If { then_list, else_list, .. } => {
                if has_loop(sh, then_list) || has_loop(sh, else_list) {
                    return true;
                }
            }
            CfKind::Loop { .. } => return true,
        }
        c = sh.cf(c).next;
    }
    false
}

/// `nir_opt_dce` (:240-271): true when an instruction was removed.
pub fn opt_dce(sh: &mut Shader) -> Result<bool, PassError> {
    if has_loop(sh, sh.imp.body) {
        return Err(PassError::Refused { pass: PASS, shape: "a loop" });
    }
    let words = (sh.imp.ssa_alloc as usize).div_ceil(32).max(1);
    let bits = sh.arena.alloc_filled(words, 0u32).map_err(|_| MaliError::OutOfScratch)?;
    let mut live = Live { bits };
    let progress = dce_cf_list(sh, &mut live, sh.imp.body);
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_dce;

    /// A constant nothing reads goes. deqp_arith_other_ball_vs_none
    /// (fragment), the 7th nir_opt_dce of the stream.
    #[test]
    fn an_unread_constant_goes() {
        check(Stage::Fragment, BALL_BEFORE, Some(BALL_AFTER), &mut opt_dce);
    }

    /// Three unread `undef`s before an `if` go; the `if`'s condition and
    /// what it reads stay. deqp_posvary_unwritten_declared_dead_read
    /// (fragment), the 5th nir_opt_dce.
    #[test]
    fn unread_defs_before_an_if_go() {
        check(Stage::Fragment, DEAD_READ_BEFORE, Some(DEAD_READ_AFTER), &mut opt_dce);
    }

    /// Everything is read: no progress, as Mesa printed no NIR after the
    /// 19th nir_opt_dce of algfold_negneg (fragment).
    #[test]
    fn a_live_shader_stays() {
        check(Stage::Fragment, NEGNEG_SAME, None, &mut opt_dce);
    }

    const BALL_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x3f000000, 0x00000000, 0x3f000000, 0x3f800000) = (0.500000, 0.000000, 0.500000, 1.000000)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%2, %0 (0.500000, 0.000000, 0.500000, 1.000000)) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const BALL_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x3f000000, 0x00000000, 0x3f000000, 0x3f800000) = (0.500000, 0.000000, 0.500000, 1.000000)
    32    %1 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%1, %0 (0.500000, 0.000000, 0.500000, 1.000000)) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const DEAD_READ_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none bool u_false (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x4  %0 = undefined
    32    %1 = undefined
    32    %2 = undefined
    32x4  %3 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32    %4 = deref_var &u_false (uniform bool)
    1     %5 = @load_deref (%4) (access=none)
               // succs: b1 b2
    if %5 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %6 = load_const (0x00000000)
               @store_output (%3 (1.000000, 1.000000, 1.000000, 1.000000), %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b4
    block b4:
}
";
    const DEAD_READ_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32    %1 = deref_var &u_false (uniform bool)
    1     %2 = @load_deref (%1) (access=none)
               // succs: b1 b2
    if %2 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %3 = load_const (0x00000000)
               @store_output (%0 (1.000000, 1.000000, 1.000000, 1.000000), %3 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b4
    block b4:
}
";

    const NEGNEG_SAME: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %2 = f2f16 %1
    32    %3 = @load_cumulative_coverage_pan
    16    %4 = load_const (0x3c00 = 1.000000)
    32    %5 = @atest_pan (%3, %4 (1.000000))
    64    %6 = @load_blend_descriptor_pan (base=0)
    16    %7 = load_const (0x0000 = 0.000000)
    16x4  %8 = vec4 %2.x, %2.y, %7 (0x0), %4 (0x3c00)
               @blend_pan (%5, %6, %8) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               // succs: b1
    block b1:
}
";
}
