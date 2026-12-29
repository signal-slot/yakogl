#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Generate the Mali-G31 (Bifrost, arch 7) instruction table in Rust.

    tools/mali/gen_bifrost_isa_rs.py <bifrost dir> > src/shaderc/online/mali/bifrost_isa/table.rs

<bifrost dir> is Mesa 26.2.1's src/panfrost/compiler/bifrost/, vendored
unmodified under third_party/mesa-26.2.1/ (MIT). The table is Mesa's own
reading of bifrost/ISA.xml: the generator imports the vendored bifrost_isa.py
and takes what its parse_instructions() returns, with the arguments Mesa's
disassembler generator gen_disasm.py passes (the unused instructions in, the
IR-only pseudo instructions, sources, modifiers and immediates out). That
parser is where the XML's semantics live: the encodings an instruction has
(one per <encoding>, its condition on the modifiers and its exact bits), the
derived fields of each, the <copy> that moves a modifier in one encoding,
the modifier option lists padded to their field with "reserved", the
defaults, the sources' positions and allowed selectors, the staging register
string ("r=2", "w=format", ...) split into its direction and count, and the
<swap> rules. Nothing here re-reads the XML's meaning; the XML itself is
read only for each <ins>'s line number.

What the generator adds is the form the Rust packer needs: names resolved to
indices (a condition's modifier to its index in the instruction, an option
name to its index in that modifier's list), the conditions as a tree, and
each instruction's pair on the other unit. It fails (no output, exit 1) on
anything that the Rust side would have to guess at: a condition naming a
modifier or an option the instruction lacks, an option named twice in one
list, two modifiers compared with each other whose option lists differ (Mesa's
packer compares their indices, its disassembler their names: the two agree
only on equal lists), a modifier without a position that no condition of an
encoding reads (it could not be encoded), a field past the unit's word
(23 bits on FMA, 20 on ADD), exact bits outside their mask, an instruction
with more than one encoding where one has no condition, a swap whose
per-source modifiers or rewritten modifier are missing, and an ordering test
other than the five Mesa's packer compiles (bi_packer.c.py compile_s_expr).
"""

import importlib.util
import os
import re
import sys

UNIT_BITS = {'*': 23, '+': 20}
# bi_packer.c.py compile_s_expr: the ordering tests it compiles, as
# (src0 OP src1).
ORDERINGS = {
    ('eq', '#gt'): 'Gt',
    ('neq', '#lt'): 'Ge',
    ('neq', '#gt'): 'Le',
    ('eq', '#lt'): 'Lt',
    ('eq', '#eq'): 'Eq',
}


class GenError(Exception):
    pass


def check(cond, msg):
    if not cond:
        raise GenError(msg)


def rust_str(s):
    return '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'


def camel(s):
    return ''.join(p[0].upper() + p[1:] for p in s.split('_') if p)


def load_bifrost_isa(dirpath):
    # No __pycache__ under third_party/.
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location('bifrost_isa', os.path.join(dirpath, 'bifrost_isa.py'))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Op:
    def __init__(self, tagged, variants, line):
        self.tagged = tagged
        self.unit = tagged[0]
        self.name = tagged[1:]
        self.line = line
        self.bits = UNIT_BITS[self.unit]
        common = variants[0][1]
        self.desc = common
        # What does not vary between encodings (bifrost_isa.py deep-copies
        # one parse per <encoding>; only the modifiers' positions, the exact
        # bits and the derived fields differ).
        for _, d in variants:
            for k in ('srcs', 'immediates', 'swaps', 'staging', 'staging_count', 'dests', 'message', 'last',
                      'table', 'unused'):
                check(d[k] == common[k], f'{tagged}: {k} differs between encodings')
            check([m[0][0] for m in d['modifiers']] == [m[0][0] for m in common['modifiers']],
                  f'{tagged}: the modifiers differ between encodings')
            check([m[1:] for m in d['modifiers']] == [m[1:] for m in common['modifiers']],
                  f'{tagged}: the option lists differ between encodings')
        check(len(variants) == 1 or all(c is not None for c, _ in variants),
              f'{tagged}: an encoding without a condition among several')
        self.mods = [m[0][0] for m in common['modifiers']]
        self.mod_index = {n: i for i, n in enumerate(self.mods)}
        check(len(self.mod_index) == len(self.mods), f'{tagged}: a modifier named twice')
        self.mod_size = [m[0][2] for m in common['modifiers']]
        self.mod_opts = [m[2] for m in common['modifiers']]
        self.mod_default = []
        for (name, _, size), default, opts in common['modifiers']:
            check(len(opts) == 1 << int(size), f'{tagged}: {name}: {len(opts)} options for {size} bits')
            named = [o for o in opts if o != 'reserved']
            check(len(set(named)) == len(named), f'{tagged}: {name}: an option named twice')
            check(default is None or default in opts, f'{tagged}: {name}: default {default} is not an option')
            self.mod_default.append(None if default is None else opts.index(default))
        self.srcs = common['srcs']
        for i, (pos, mask) in enumerate(self.srcs):
            check(0 <= pos and pos + 3 <= self.bits, f'{tagged}: a source at {pos} past the word')
            check(0 < mask <= 0xff, f'{tagged}: source mask {mask:#x}')
            # bi_packer.c.py pack_sources asserts it: FMA's first two sources
            # never read selector 2.
            check(self.unit == '+' or i >= 2 or mask & ~0xfb == 0, f'{tagged}: source {i} allows selector 2 on FMA')
        self.imms = common['immediates']
        for name, pos, size in self.imms:
            check(pos is not None, f'{tagged}: immediate {name} without a position')
            check(pos + size <= self.bits, f'{tagged}: immediate {name} past the word')
        self.states = []
        for cond, d in variants:
            mask, exact = d['exact']
            check(exact & ~mask == 0, f'{tagged}: exact bits {exact:#x} outside the mask {mask:#x}')
            check(mask < 1 << self.bits, f'{tagged}: mask {mask:#x} past the word')
            pos = []
            for (name, start, size), _, _ in d['modifiers']:
                start = None if start is None else int(start)
                check(start is None or start + int(size) <= self.bits, f'{tagged}: {name} past the word')
                pos.append(start)
            derived = []
            for (dpos, dsize), opts in d['derived']:
                check(dpos + dsize <= self.bits, f'{tagged}: a derived field at {dpos} past the word')
                check(len(opts) == 1 << dsize, f'{tagged}: derived at {dpos}: not {1 << dsize} options')
                derived.append((dpos, dsize, opts))
            self.states.append((cond, mask, exact, pos, derived))
            # A modifier that has no position here is encoded through the
            # derived fields alone: some condition of this encoding must read it.
            read = set()
            for c in [cond] + [o for _, _, opts in derived for o in opts]:
                read |= cond_names(c)
            for i, p in enumerate(pos):
                check(p is not None or self.mods[i] in read,
                      f'{tagged}: encoding {len(self.states) - 1}: {self.mods[i]} has no position and no condition reads it')
        self.swaps = common['swaps']
        self.other = None

    def opt(self, mod, value):
        check(value.startswith('#'), f'{self.tagged}: {mod} compared with {value}, not a literal')
        v = value[1:]
        opts = self.mod_opts[self.mod_index[mod]]
        check(v in opts and v != 'reserved', f'{self.tagged}: {mod} has no option {v}')
        return opts.index(v)

    def mod(self, name):
        check(name in self.mod_index, f'{self.tagged}: no modifier {name}')
        return self.mod_index[name]

    def cond(self, c):
        """A parsed condition (bifrost_isa.py parse_cond) as Rust."""
        if c is None:
            return 'Cond::Reserved'
        if c == []:
            return 'Cond::Always'
        tag = c[0]
        if tag == 'alias':
            return f'Cond::Alias(&{self.cond(c[1])})'
        if tag in ('and', 'or'):
            check(len(c) > 1, f'{self.tagged}: an empty <{tag}>')
            return f'Cond::{camel(tag)}(&[{", ".join(self.cond(x) for x in c[1:])}])'
        check(tag in ('eq', 'neq') and len(c) == 3, f'{self.tagged}: condition {c}')
        left, right = c[1], c[2]
        if left == 'ordering':
            check((tag, right) in ORDERINGS, f'{self.tagged}: ordering test {tag} {right}')
            check(len(self.srcs) >= 2, f'{self.tagged}: an ordering test with fewer than two sources')
            return f'Cond::Order(Order::{ORDERINGS[(tag, right)]})'
        m = self.mod(left)
        if right.startswith('#'):
            return f'Cond::{"Is" if tag == "eq" else "IsNot"}({m}, {self.opt(left, right)})'
        r = self.mod(right)
        check(self.mod_opts[m] == self.mod_opts[r], f'{self.tagged}: {left} and {right} compared, their options differ')
        return f'Cond::{"Same" if tag == "eq" else "Differ"}({m}, {r})'


def cond_names(c):
    if c is None or c == []:
        return set()
    if c[0] == 'alias':
        return cond_names(c[1])
    if c[0] in ('and', 'or'):
        out = set()
        for x in c[1:]:
            out |= cond_names(x)
        return out
    return {x for x in c[1:] if not x.startswith('#') and x != 'ordering'}


STAGING_COUNT = {'0': 'SrCount::Fixed(0)', '1': 'SrCount::Fixed(1)', '2': 'SrCount::Fixed(2)',
                 '3': 'SrCount::Fixed(3)', '4': 'SrCount::Fixed(4)', 'format': 'SrCount::Format',
                 'sr_count': 'SrCount::Immediate'}


def generate(bifrost_dir):
    bi = load_bifrost_isa(bifrost_dir)
    xml_path = os.path.join(bifrost_dir, 'bifrost', 'ISA.xml')
    text = open(xml_path, encoding='utf-8').read()
    # Each top-level <ins>'s line, for the table's comments: bifrost_isa.py
    # reads them in file order (ET findall), the same order as here.
    ins_lines = []
    for n, l in enumerate(text.split('\n'), 1):
        m = re.match(r'^  <ins name="([^"]+)"(.*)', l)
        if m:
            u = re.search(r'unit="(fma|add)"', m.group(2))
            check(u is not None, f'ISA.xml:{n}: an <ins> without its unit on its line')
            ins_lines.append(('*' if u.group(1) == 'fma' else '+') + m.group(1))
            ins_lines.append(n)
    line_of = {}
    for i in range(0, len(ins_lines), 2):
        check(ins_lines[i] not in line_of, f'{ins_lines[i]}: two <ins>')
        line_of[ins_lines[i]] = ins_lines[i + 1]
    check(text.count('<ins ') == len(line_of), 'an <ins> tag that does not start its line')
    check('<group' not in text, 'a <group> (Valhall form) in the Bifrost ISA.xml')
    total_ins = len(line_of)

    parsed = bi.parse_instructions(xml_path, include_unused=True)
    ops = [Op(k, v, line_of[k]) for k, v in parsed.items()]
    by_name = {o.tagged: o for o in ops}
    for o in ops:
        other = ('+' if o.unit == '*' else '*') + o.name
        if other in by_name:
            o.other = ops.index(by_name[other])
    # Swaps: their per-source modifiers and rewrites resolve.
    for o in ops:
        for (a, b), c, rewrites in o.swaps:
            check(a < len(o.srcs) and b < len(o.srcs), f'{o.tagged}: swap of sources {a} and {b}')
            for m in o.mods:
                if m[-1] == str(a):
                    check(m[:-1] + str(b) in o.mod_index, f'{o.tagged}: swap: {m} has no {m[:-1]}{b}')
            for name, maps in rewrites.items():
                o.mod(name)
                for f, t in maps.items():
                    o.opt(name, '#' + f)
                    o.opt(name, '#' + t)

    out = []
    w = out.append
    w('// SPDX-License-Identifier: Apache-2.0 AND MIT')
    w('// SPDX-FileCopyrightText: 2020 Collabora, Ltd.')
    w('//')
    w("// table.rs - GENERATED by tools/mali/gen_bifrost_isa_rs.py from Mesa 26.2.1's")
    w('// src/panfrost/compiler/bifrost/bifrost/ISA.xml through bifrost_isa.py')
    w('// (parse_instructions, as gen_disasm.py calls it), third_party/mesa-26.2.1/,')
    w('// unmodified.')
    w('// DO NOT EDIT: tools/check.sh regenerates it and requires these bytes.')
    w('//')
    w('//! The Bifrost (arch 7) instruction table: one [`Op`] per `<ins>` of')
    w("//! ISA.xml that Mesa's disassembler knows (the IR-only pseudo")
    w('//! instructions are not here). The code that reads it is `super`')
    w('//! (bifrost_isa/lib.rs).')
    w("// The layout is the generator's: regenerated, not formatted.")
    w('#![cfg_attr(rustfmt, rustfmt_skip)]')
    w('')
    w('use super::{Cond, Derived, Imm, Mod, Op, Order, SrCount, Src, Staging, State, Swap, Unit};')
    w('')
    n_fma = sum(1 for o in ops if o.unit == '*')
    w(f'/// The `<ins>` elements of ISA.xml, pseudo instructions included.')
    w(f'pub const XML_INS: usize = {total_ins};')
    w(f'/// The instructions here: {n_fma} on FMA, {len(ops) - n_fma} on ADD.')
    w(f'pub const OPS_FMA: usize = {n_fma};')
    w(f'pub const OPS_ADD: usize = {len(ops) - n_fma};')
    w(f'/// The encodings (`<encoding>`, or the instruction itself when it has none).')
    w(f'pub const STATES: usize = {sum(len(o.states) for o in ops)};')
    w(f'/// The most modifiers one instruction has.')
    w(f'pub const MAX_MODS: usize = {max(len(o.mods) for o in ops)};')
    w(f'/// The most sources one instruction has.')
    w(f'pub const MAX_SRCS: usize = {max(len(o.srcs) for o in ops)};')
    w(f'/// The most immediates one instruction has.')
    w(f'pub const MAX_IMMS: usize = {max(len(o.imms) for o in ops)};')
    w('')
    messages = sorted(set(o.desc['message'] for o in ops))
    check('none' in messages, 'no message "none"')
    w("/// The clause's message type an instruction sends (`message=`; Mesa's")
    w('/// `enum bifrost_message_type` by the same names).')
    w('#[derive(Clone, Copy, Debug, PartialEq, Eq)]')
    w('pub enum Message {')
    for m in messages:
        w(f'    {camel(m)},')
    w('}')
    w('')
    w('pub static OPS: [Op; ' + str(len(ops)) + '] = [')
    for o in ops:
        d = o.desc
        mods = [
            f'Mod {{ name: {rust_str(n)}, size: {s}, default: {"None" if df is None else f"Some({df})"}, '
            f'opts: &[{", ".join(rust_str(x) for x in opts)}] }}'
            for n, s, df, opts in zip(o.mods, o.mod_size, o.mod_default, o.mod_opts)]
        srcs = ', '.join(f'Src {{ pos: {p}, mask: {m:#04x} }}' for p, m in o.srcs)
        imms = ', '.join(f'Imm {{ name: {rust_str(n)}, pos: {p}, size: {s} }}' for n, p, s in o.imms)
        states = []
        for cond, mask, exact, pos, derived in o.states:
            ders = ', '.join(f'Derived {{ pos: {p}, size: {s}, opts: &[{", ".join(o.cond(x) for x in opts)}] }}'
                             for p, s, opts in derived)
            poss = ', '.join('None' if p is None else f'Some({p})' for p in pos)
            states.append(f'State {{ cond: {o.cond(cond if cond is not None else [])}, mask: {mask:#08x}, '
                          f'exact: {exact:#08x}, pos: &[{poss}], derived: &[{ders}] }}')
        swaps = []
        for (a, b), c, rewrites in o.swaps:
            rws = ', '.join(
                f'({o.mod(n)}, &[{", ".join(f"({o.opt(n, chr(35) + f)}, {o.opt(n, chr(35) + t)})" for f, t in maps.items())}])'
                for n, maps in rewrites.items())
            swaps.append(f'Swap {{ a: {a}, b: {b}, cond: {o.cond(c)}, rewrite: &[{rws}] }}')
        st = d['staging']
        check(st in ('', 'r', 'w', 'rw'), f'{o.tagged}: staging {st}')
        check(d['staging_count'] in STAGING_COUNT, f'{o.tagged}: staging count {d["staging_count"]}')
        check((st == '') == (d['staging_count'] == '0'), f'{o.tagged}: staging {st} with count {d["staging_count"]}')
        staging = (f'Staging {{ read: {"true" if "r" in st else "false"}, write: {"true" if "w" in st else "false"}, '
                   f'count: {STAGING_COUNT[d["staging_count"]]} }}')
        check(d['dests'] in (0, 1, 2), f'{o.tagged}: dests {d["dests"]}')
        w(f'    // ISA.xml:{o.line}')
        w(f'    Op {{')
        w(f'        name: {rust_str(o.name)}, unit: Unit::{"Fma" if o.unit == "*" else "Add"}, line: {o.line},')
        w(f'        staging: {staging}, dests: {d["dests"]}, message: Message::{camel(d["message"])},')
        w(f'        last: {"true" if d["last"] else "false"}, table: {"true" if d["table"] else "false"}, '
          f'unused: {"true" if d["unused"] else "false"}, other_unit: {"None" if o.other is None else f"Some({o.other})"},')
        w(f'        srcs: &[{srcs}],')
        w(f'        imms: &[{imms}],')
        if mods:
            w('        mods: &[')
            for m in mods:
                w(f'            {m},')
            w('        ],')
        else:
            w('        mods: &[],')
        w('        states: &[')
        for x in states:
            w(f'            {x},')
        w('        ],')
        if swaps:
            w('        swaps: &[')
            for x in swaps:
                w(f'            {x},')
            w('        ],')
        else:
            w('        swaps: &[],')
        w('    },')
    w('];')
    # The decoder's order (gen_disasm.py decode_op): per unit, every
    # encoding (expand_states' order), sorted by exact mask, the numerically
    # greater first (Python's sort is stable: ties keep that order). A word
    # is the first entry whose exact bits match and whose derived fields hold
    # no reserved value.
    states = bi.expand_states(parsed)
    index = {o.tagged: i for i, o in enumerate(ops)}
    for unit, uname in (('*', 'FMA'), ('+', 'ADD')):
        names = [n for n in states if (n[0] == '*') == (unit == '*')]
        max_mask = (1 << UNIT_BITS[unit]) - 1
        names.sort(key=lambda n: max_mask ^ states[n][2]['exact'][0])
        entries = []
        for n in names:
            tagged, _, desc = states[n]
            o = ops[index[tagged]]
            k = [i for i, (_, d) in enumerate(parsed[tagged]) if d is desc]
            check(len(k) == 1, f'{n}: not one encoding of {tagged}')
            check(o.states[k[0]][2] == desc['exact'][1], f'{n}: exact bits differ from the table')
            entries.append(f'({index[tagged]}, {k[0]})')
        w('')
        w(f'/// The order Mesa\'s disassembler tries the {uname} encodings in (gen_disasm.py')
        w('/// decode_op): (op, encoding), the greater exact mask first.')
        w(f'pub static DECODE_{uname}: [(u16, u8); {len(entries)}] = [')
        for i in range(0, len(entries), 8):
            w('    ' + ', '.join(entries[i:i + 8]) + ',')
        w('];')
    return '\n'.join(out) + '\n'


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        sys.stdout.write(generate(argv[1]))
    except GenError as e:
        print(f'gen_bifrost_isa_rs.py: {e}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
