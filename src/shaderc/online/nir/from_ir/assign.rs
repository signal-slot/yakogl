// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An assignment: its left-hand side's `deref_var` first, then the
//! right-hand side, then `store_deref` ([`Tx::store`]); where a statement
//! starts and ends; a constructor's constant lanes
//! ([`Tx::ctor_constants`]).

/* the scope this code had in the one file: the parent's imports and items */
use super::*;

impl<'a> Tx<'_, '_, '_, 'a> {
    /// `deref_var`, then the value (glsl_to_nir.cpp:1921-1947: the
    /// right-hand side, packed, then spread over the written lanes), then
    /// `store_deref`.
    pub(super) fn store(&mut self, var: VarId, comps: u8, src: Src, mask: u8, swizzled: bool) -> Result<(), PassError> {
        self.store_of(None, var, comps, src, mask, swizzled)
    }

    /// [`Tx::store`] of the IR's store `v`, if any (an initializer's
    /// right-hand side goes through its `assignment_tmp`, precision.rs
    /// [`Tx::init_tmp`]).
    pub(super) fn store_of(
        &mut self,
        v: Option<ValueId>,
        var: VarId,
        comps: u8,
        src: Src,
        mask: u8,
        swizzled: bool,
    ) -> Result<(), PassError> {
        /* `m[j] = v`, `m[j][k] = x` of a matrix local (locals.rs) */
        let deref = match v.and_then(|v| super::locals::column_store(self.m, v)) {
            Some(x) => self.column_lhs(x)?,
            None => self.lhs(var)?,
        };
        let want = self.var_bits(var);
        self.store_to(v, deref, want, comps, src, mask, swizzled)
    }

    /// [`Tx::store_of`] to the left-hand side `deref`, made already, of a
    /// value of `want` bits.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn store_to(
        &mut self,
        v: Option<ValueId>,
        deref: DefId,
        want: u8,
        comps: u8,
        src: Src,
        mask: u8,
        swizzled: bool,
    ) -> Result<(), PassError> {
        let full = (1u8 << comps) - 1;
        let (def, swz) = self.lanes(src, comps, mask)?;
        let value = if mask == full {
            let rhs = self.rhs(src.val, def, &swz[..comps as usize])?;
            let rhs = self.init_tmp(v, src.val, rhs)?;
            self.convert_rhs(rhs, want)?
        } else {
            /* the packed right-hand side: the IR's lanes for the written
             * lanes, in order */
            let mut packed = [0u8; 4];
            let mut n = 0;
            for c in 0..comps as usize {
                if mask >> c & 1 != 0 {
                    packed[n] = swz[c];
                    n += 1;
                }
            }
            let mut rhs = self.rhs(src.val, def, &packed[..n])?;
            let mut spread = [0u8; 4];
            let mut k = 0;
            for (c, l) in spread.iter_mut().enumerate().take(comps as usize) {
                if mask >> c & 1 != 0 {
                    *l = k;
                    k += 1;
                }
            }
            if swizzled {
                /* ir_assignment::set_lhs (ir.cpp:68-120) moves the
                 * left-hand side's swizzle onto the right-hand side: a
                 * swizzle to the variable's width, then one back to the
                 * written lanes. The IR does not keep the order of the
                 * left-hand side's lanes (`t.zx = v` is `t.xz = v.yx`);
                 * they are taken in ascending order. */
                let wide = self.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?;
                let mut written = [0u8; 4];
                let mut k = 0;
                for c in 0..comps {
                    if mask >> c & 1 != 0 {
                        written[k] = c;
                        k += 1;
                    }
                }
                rhs = self.swizzle(AluSrc::swz(wide, &written[..n]), n as u8)?;
            }
            /* the conversion of the whole right-hand side (precision.rs) */
            rhs = self.init_tmp(v, src.val, rhs)?;
            rhs = self.convert_rhs(rhs, want)?;
            self.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?
        };
        self.store_deref(deref, value, comps, mask)?;
        self.end_statement()
    }

    /// The deref of an assignment's left-hand side, made first
    /// (glsl_to_nir.cpp:1918-1919 visits it before the right-hand side;
    /// nir_lower_var_copies builds a copy's destination deref first too):
    /// before the instructions of this assignment, which are those since
    /// the previous one.
    pub(super) fn lhs(&mut self, var: VarId) -> Result<DefId, PassError> {
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| Ok(t.b.deref_var(var)?))?;
        Ok(deref)
    }

    /// Where the current assignment starts: after the previous one, or at
    /// the start of the block (cf.rs `Tx::enter`).
    pub(super) fn statement_start(&self) -> Cursor {
        if self.last_store.is_none() {
            Cursor::BeforeBlock(self.block)
        } else {
            Cursor::AfterInstr(self.last_store)
        }
    }

    /// A constructor's constant lanes, as emit_inline_vector_constructor
    /// (ast_function.cpp:1534-1597) assigns them: one constant of all the
    /// constant lanes, in lane order, stored first, ahead of the
    /// constructor's other arguments, and so its `const_temp` is read
    /// before the constants those arguments read.
    pub(super) fn ctor_constants(&mut self, l: usize) -> Result<(), PassError> {
        let m = self.m;
        let mut values = [0u64; 4];
        let mut lanes = [None; 4];
        let mut base = BaseType::Float;
        for op in m.instrs.iter() {
            let Op::StoreLocal { local, src, write_mask, index: None } = *op else { continue };
            if local.0 as usize != l {
                continue;
            }
            /* a float's, an int's or a bool's (int_bool.rs) */
            let Some((b, _, bits)) = super::int_bool::konst(m, src.val) else { continue };
            base = b;
            for (c, lane) in lanes.iter_mut().enumerate() {
                if write_mask >> c & 1 != 0 {
                    *lane = Some(bits[src.swizzle[c] as usize & 3]);
                }
            }
        }
        let mut n = 0;
        let mut mask = 0u8;
        for (c, lane) in lanes.iter().enumerate() {
            if let Some(b) = lane {
                values[n] = *b;
                n += 1;
                mask |= 1 << c;
            }
        }
        let var = self.local_var(l)?;
        let comps = self.b.sh.var(var).ty.vec;
        let k = self.const_temp(base, &values[..n])?;
        let at = self.statement_start();
        let ((), store) = self.at(at, |t| {
            let deref = t.b.deref_var(var)?;
            let d = t.b.deref_var(k)?;
            let rhs = t.load_deref(d, n as u8)?;
            /* a 16-bit temporary's constants through `f2fmp` (precision.rs) */
            let rhs = t.convert_rhs(rhs, t.var_bits(var))?;
            let mut spread = [0u8; 4];
            let mut i = 0;
            for (c, x) in spread.iter_mut().enumerate().take(comps as usize) {
                if mask >> c & 1 != 0 {
                    *x = i;
                    i += 1;
                }
            }
            let value = t.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?;
            t.store_deref(deref, value, comps, mask)
        })?;
        self.last_store = store;
        Ok(())
    }

    /// The assignment just stored ends: the next one starts after it.
    pub(super) fn end_statement(&mut self) -> Result<(), PassError> {
        let Cursor::AfterInstr(store) = self.b.cursor else { return Err(shape("nothing built")) };
        self.last_store = store;
        Ok(())
    }
}
