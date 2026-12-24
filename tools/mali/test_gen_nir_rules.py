#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tests of gen_nir_tables.py's rule tables on a Mesa 26.2.1 tree.

    MESA_PAN_TREE=<mesa-26.2.1 tree> python3 -I tools/mali/test_gen_nir_rules.py

The transforms a blend shader can meet must be those of blend_nir_rules.rs
(gen_blend_nir_rules.py's output), in the same order; the shared nodes must
give back each transform's values as Mesa's parser reads them; the counts in
the files' comments must add up; what the Rust side cannot hold must stop
the generation.
"""
import copy
import os
import re
import struct
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import gen_blend_nir_rules  # noqa: E402
import gen_nir_tables  # noqa: E402

TREE = os.environ.get('MESA_PAN_TREE', '')
BLEND_RULES = os.path.join(HERE, '../../src/shaderc/online/mali/blend_nir_rules.rs')
MESA = None


def mesa():
    global MESA
    if MESA is None:
        MESA = gen_nir_tables.Mesa(TREE)
    return MESA


def blend_indices():
    """The Mesa index of each rule of blend_nir_rules.rs, per table, from the
    `/* <index>: <search> -> <replace> */` line of each rule."""
    out = {}
    name = None
    with open(BLEND_RULES) as f:
        for line in f:
            m = re.match(r'pub\(super\) static (\w+): Pass', line)
            if m:
                name = m.group(1)
                out[name] = []
            m = re.match(r'\s+/\* (\d+): ', line)
            if m:
                out[name].append(int(m.group(1)))
    return out


@unittest.skipUnless(TREE, 'MESA_PAN_TREE is not set')
class Rules(unittest.TestCase):
    def test_the_blend_subset_is_blend_nir_rules(self):
        """A rule is a blend shader's when every expression of its search
        has a blend opcode as the automaton names it (digits stripped from a
        conversion) and it holds on a fragment shader."""
        fs = dict(gen_nir_tables.STAGES)['MESA_SHADER_FRAGMENT']
        convs = mesa().na.conv_opcode_types

        def blend(e):
            s = e.opcode.rstrip('0123456789')
            return (s if s in convs else e.opcode) in gen_blend_nir_rules.SHADER_OPS

        old = blend_indices()
        got = {}
        for (name, _, static), t in zip(gen_nir_tables.RULE_PASSES, gen_nir_tables.rule_tables(mesa())):
            # a pass Mesa runs on Bifrost only is no blend shader's on the G610
            if name in gen_nir_tables.BIFROST_ONLY:
                continue
            got[static] = [pt for pt, x, _, _, stages in t.rules
                           if stages & fs and all(blend(e) for e in mesa()._expr_ops(x.search))]
        self.assertEqual(got, old)
        self.assertEqual([len(old[k]) for k in ('OPT', 'LATE', 'BIFROST')], [179, 24, 4])

    def same(self, t, k, v):
        """Node `k` of `t` is Mesa's value `v`."""
        na = mesa().na
        n = t.nodes[k]
        if isinstance(v, na.Expression):
            self.assertEqual(n[0], 'expr')
            _, op, bits, swizzle, comm, _, cond, _, _, srcs = n
            self.assertEqual((op[1], bits, swizzle, comm, cond),
                             (v.opcode, v.c_bit_size, v.swizzle, v.comm_expr_idx, v.cond))
            self.assertEqual(len(srcs), len(v.sources))
            for s, w in zip(srcs, v.sources):
                self.same(t, s, w)
        elif isinstance(v, na.Variable):
            self.assertEqual(n[:3] + (n[4],), ('var', v.index, v.is_constant, v.c_bit_size))
        elif isinstance(v.value, bool):
            self.assertEqual(n, ('bool', v.c_bit_size, v.value))
        elif isinstance(v.value, float):
            self.assertEqual(n, ('float', v.c_bit_size, struct.unpack('<Q', struct.pack('<d', v.value))[0]))
        else:
            self.assertEqual(n[:2], ('int', v.c_bit_size))
            self.assertEqual(n[2] % (1 << 64), v.value % (1 << 64))

    def test_shared_nodes_give_back_every_value(self):
        for t in gen_nir_tables.rule_tables(mesa()):
            self.assertEqual(len(t.nodes), len(set(t.nodes)))
            for _, x, s, r, _ in t.rules:
                self.same(t, s, x.search)
                self.same(t, r, x.replace)

    def test_the_counts_add_up(self):
        want = {'nir_opt_algebraic': 506, 'nir_opt_algebraic_late': 232, 'bifrost_nir_lower_algebraic_late': 70,
                'bifrost_nir_opt_boolean_bitwise': 0}
        for t in gen_nir_tables.rule_tables(mesa()):
            p = dict(mesa().passes)[t.name]
            self.assertEqual(t.dropped_cond, want[t.name])
            self.assertEqual(t.dropped_cond, sum(1 for x in p.xforms if not mesa().cond.mask(x.condition)))
            self.assertEqual(t.dropped_cond + t.unmatchable + len(t.rules), t.n_xforms)
            self.assertEqual([pt for pt, _, _, _, _ in t.rules], sorted(pt for pt, _, _, _, _ in t.rules))

    def test_a_variable_index_past_the_limit_stops(self):
        # bifrost_nir_lower_algebraic_late's transforms use variables 0 and 1
        with self.assertRaises(gen_nir_tables.GenError):
            gen_nir_tables.RuleTable(mesa(), 'bifrost_nir_lower_algebraic_late', 1)

    def test_a_replacement_outside_reachable_stops(self):
        # nir_opt_algebraic_late fuses fadd and fmul into ffma
        m = copy.copy(mesa())
        m.reachable = mesa().reachable - {'ffma'}
        with self.assertRaises(gen_nir_tables.GenError):
            gen_nir_tables.RuleTable(m, 'nir_opt_algebraic_late', 24)


if __name__ == '__main__':
    unittest.main()
