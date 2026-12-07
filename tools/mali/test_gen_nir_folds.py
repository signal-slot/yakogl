#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tests of the fold part of gen_nir_tables.py (the C subset translator).

    MESA_PAN_TREE=<mesa-26.2.1 tree> python3 -I tools/mali/test_gen_nir_folds.py

The translator must type C as C does (integer promotions, the usual
arithmetic conversions, the type of a literal), fold the tests on the bit
size and on the float controls (execution mode 0) at translation, refuse
what it cannot read instead of guessing, and translate every opcode snir
may build (REACHABLE) at 16 and 32 bits. The folds' values are checked by
the Rust test fold_tests.rs against Mesa's own vectors.
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import gen_nir_tables as g  # noqa: E402

TREE = os.environ.get('MESA_PAN_TREE', '')
MESA = None


def mesa():
    global MESA
    if MESA is None:
        MESA = g.Mesa(TREE)
    return MESA


def emit(text, bit_size=32, **names):
    """The Rust code and C type of the expression `text`."""
    g._fold_helper_fns()
    em = g.FoldEmitter(bit_size, names, {})
    return em.expr(g._CParser(text).expr())


class Types(unittest.TestCase):
    def test_usual_arithmetic_conversions(self):
        self.assertEqual(g._common('u8', 'i8'), 'i32')
        self.assertEqual(g._common('u32', 'i32'), 'u32')
        self.assertEqual(g._common('u32', 'i64'), 'i64')
        self.assertEqual(g._common('u64', 'i64'), 'u64')
        self.assertEqual(g._common('i32', 'f32'), 'f32')
        self.assertEqual(g._common('f32', 'f64'), 'f64')
        self.assertEqual(g._common('bool', 'u16'), 'i32')

    def test_literals_take_c_s_types(self):
        lit = g.FoldEmitter.int_literal
        self.assertEqual(lit('7'), ('i32', 7))
        self.assertEqual(lit('2147483648'), ('i64', 2147483648))
        self.assertEqual(lit('0xffffffff'), ('u32', 0xffffffff))
        self.assertEqual(lit('0x80000000u'), ('u32', 0x80000000))
        self.assertEqual(lit('1ull'), ('u64', 1))
        self.assertEqual(lit('1.0'), (None, None))
        self.assertEqual(emit('1.0f')[1], 'f32')
        self.assertEqual(emit('1.0')[1], 'f64')
        self.assertEqual(emit('0x1Fu')[0], '31_u32')


class Expressions(unittest.TestCase):
    def test_float_operations_are_helpers(self):
        self.assertEqual(emit('src0 + src1', src0='f32', src1='f32'), ('h::add32(src0, src1)', 'f32'))
        code, t = emit('src0 * (1 - src2)', src0='f32', src2='f32')
        self.assertEqual(t, 'f32')
        self.assertIn('h::sub32((1_i32 as f32), src2)', code)

    def test_small_integers_are_promoted_and_wrap(self):
        code, t = emit('src0 + src1', src0='u8', src1='u8')
        self.assertEqual(t, 'i32')
        self.assertEqual(code, '(src0 as i32).wrapping_add((src1 as i32))')
        code, t = emit('src0 << src1', src0='u16', src1='u32')
        self.assertEqual((code, t), ('(src0 as i32).wrapping_shl(src1 as u32)', 'i32'))

    def test_commutative_operands_are_in_gcc_s_order(self):
        # evaluate_fdot2 in Mesa's -O0 object: mulss src0.y into src1.y's
        # register for the kept product, src1.x as the destination for the
        # last one, and the add into the last product's register
        g._fold_helper_fns()
        em = g.FoldEmitter(32, {}, {'src0': 'f32', 'src1': 'f32'})
        code, _ = em.expr(g._CParser('((src0.y * src1.y) + (src0.x * src1.x))').expr())
        self.assertEqual(code, 'h::add32(h::mul32(src1[0], src0[0]), h::mul32(src0[1], src1[1]))')
        # a variable right operand is a memory operand: the left one leads
        self.assertEqual(emit('src0 * (1 - src2) + src1 * src2', src0='f32', src1='f32', src2='f32')[0],
                         'h::add32(h::mul32(src1, src2), h::mul32(h::sub32((1_i32 as f32), src2), src0))')

    def test_commutative_calls_are_in_gcc_s_order(self):
        # the calls of Mesa's -O0 object (gcc_swaps): two conversions or two
        # vector components are passed swapped, variables of the parameter's
        # type as written, a constant last
        g._fold_helper_fns()
        self.assertEqual(emit('fma(src0, src1, src2)', 16, src0='f32', src1='f32', src2='f32')[0],
                         'h::fma64(h::f32_to_f64(src1), h::f32_to_f64(src0), h::f32_to_f64(src2))')
        self.assertEqual(emit('fmaf(src0, src1, src2)', src0='f32', src1='f32', src2='f32')[0],
                         'h::fma32(src0, src1, src2)')
        em = g.FoldEmitter(32, {'acc': 'f32'}, {'src0': 'f32', 'src1': 'f32'})
        self.assertEqual(em.expr(g._CParser('fmaf(src0.x, src1.x, acc)').expr())[0],
                         'h::fma32(src1[0], src0[0], acc)')
        self.assertEqual(emit('fmax(src0, 0.0)', src0='f32')[0], 'h::fmax64(h::f32_to_f64(src0), 0.0_f64)')
        self.assertEqual(emit('fmax(0.0, src0)', src0='f64')[0], 'h::fmax64(src0, 0.0_f64)')
        # a variable first and a temporary second stay; the other way swaps
        self.assertEqual(emit('fmin(src0, src1 * 2.0)', src0='f64', src1='f64')[0],
                         'h::fmin64(src0, h::mul64(2.0_f64, src1))')
        self.assertEqual(emit('fmin(src1 * 2.0, src0)', src0='f64', src1='f64')[0],
                         'h::fmin64(src0, h::mul64(2.0_f64, src1))')
        # copysign is not commutative
        self.assertEqual(emit('copysign(src1 * 2.0, src0)', src0='f64', src1='f64')[0],
                         'h::copysign64(h::mul64(2.0_f64, src1), src0)')

    def test_a_ternary_on_the_bit_size_is_folded_but_keeps_its_type(self):
        code, t = emit('bit_size == 64 ? floor(src0) : floorf(src0)', 32, src0='f32')
        self.assertEqual(t, 'f64')
        self.assertEqual(code, 'h::f32_to_f64(h::floor32(src0))')

    def test_float_controls_are_false(self):
        self.assertEqual(emit('nir_is_rounding_mode_rtz(execution_mode, 32) ? 1 : 2'), ('2_i32', 'i32'))

    def test_overflow_check_is_the_builtin_s(self):
        code, t = emit('util_add_check_overflow(uint8_t, src0, src1)', src0='u8', src1='u8')
        self.assertEqual(t, 'cmp')
        self.assertIn('!(0..=255).contains', code)

    def test_what_it_cannot_read_is_refused(self):
        for text, names in (('src0[1]', {'src0': 'u32'}), ('foo(src0)', {'src0': 'u32'}),
                            ('src0 = 1', {'src0': 'u32'}), ('src0 % src1', {'src0': 'f32', 'src1': 'f32'})):
            with self.assertRaises(g.FoldUnsupported, msg=text):
                emit(text, **names)

    def test_statements(self):
        g._fold_helper_fns()
        em = g.FoldEmitter(32, {'dst': 'u32', 'src0': 'u32'}, {})
        em.statement(g._CParser('dst = 0; for (unsigned bit = 0; bit < bit_size; bit++) '
                                '{ if ((src0 >> bit) & 1) dst++; }').program())
        text = '\n'.join(l.strip() for l in em.lines)
        self.assertIn('let mut bit: u32 = (0_i32 as u32);', text)
        self.assertIn('while (bit < 32_u32) {', text)
        self.assertIn('dst = dst.wrapping_add((1_i32 as u32));', text)


@unittest.skipUnless(TREE, 'MESA_PAN_TREE is not set')
class OnMesa(unittest.TestCase):
    def test_every_reachable_opcode_is_folded_at_16_and_32_bits(self):
        m = mesa()
        for name in sorted(m.reachable):
            op = m.opcodes[name]
            for bs in [b for b in (g.fold_op_bit_sizes(op) or [32]) if b in (1, 8, 16, 32)]:
                try:
                    g.fold_case(op, bs)
                except g.FoldUnsupported as e:
                    self.fail('%s at %d bits: %s' % (name, bs, e))

    def test_the_bit_sizes_are_nir_constant_expressions_py_s(self):
        ops = mesa().opcodes
        self.assertEqual(g.fold_op_bit_sizes(ops['fadd']), [16, 32, 64])
        self.assertEqual(g.fold_op_bit_sizes(ops['iadd']), [1, 8, 16, 32, 64])
        self.assertEqual(g.fold_op_bit_sizes(ops['b2f32']), [1, 32])
        self.assertIsNone(g.fold_op_bit_sizes(ops['pack_64_2x32']))

    def test_a_64_bit_libm_call_is_refused_by_name(self):
        with self.assertRaisesRegex(g.FoldUnsupported, 'sin64'):
            g.fold_case(mesa().opcodes['fsin'], 64)


if __name__ == '__main__':
    unittest.main()
