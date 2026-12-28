#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Generate the shader NIR's tables from Mesa's own Python files, in Rust.

    tools/mali/gen_nir_tables.py <mesa-26.2.1 tree> --out <dir> [--arch 10|7]

The shader NIR (src/shaderc/online/nir/, docs/notes/mali-shader-nir.md
section 3.3) runs Mesa's NIR passes; the Mali's own table, rules_bifrost.rs,
is the code generator's (src/shaderc/online/mali/snir/). This reads, from the Mesa tree given and
unmodified, nir_opcodes.py, nir_intrinsics.py, nir_algebraic.py,
nir_opt_algebraic.py and bifrost_nir_algebraic.py (imported, so Mesa's own
parser reads them), and the C headers that hold the compiler options of the
Mali-G610 and the enums those options and the rule conditions name. It
writes into <dir>:

  - opcodes.rs: `NirOp`, every opcode of nir_opcodes.py in Mesa's order, its
    info table (nir_opcodes_c.py's nir_op_info), the unsized conversions of
    nir_search, and `REACHABLE`: tools/mali/snir_ops.txt closed under the
    replacement of every algebraic transform that can fire on the G610;
  - intrinsics.rs: `NirIndex` (every const index) and `NirIntrinsic`, the
    intrinsics of INTRINSICS below, with nir_intrinsic_info's fields.

Rule conditions are evaluated, not looked up: `Cond` evaluates the C
expression of each condition against bifrost_compile.h's options for arch 10
and a GL shader's float controls (execution mode 0), once per stage, so a
condition on `info->stage` gives a stage mask. The generation fails (exit 1,
no file written) on what it cannot vouch for: a condition, an option or an
enum value it cannot evaluate, an opcode or intrinsic name Mesa does not
have, two Mesa names that give one Rust name.

The later parts of the note's generator (the rule tables, the constant
folds) are more entries of OUTPUTS: a function from the loaded `Mesa` to the
text of one file.

--arch 7 evaluates the conditions against the Mali-G31's options instead
(arch 7, Bifrost: pan_compiler.c:85-91 gives arch 6 and 7 the table
bifrost_nir_options_v6, which differs from the v9 one in
lower_int64_options and the has_*dot_4x8 flags, bifrost_compile.h:80-164),
and adds bifrost_nir_opt_boolean_bitwise to the passes whose replacements
close REACHABLE (bi_optimize_late runs it below arch 9 only,
bifrost_nir.c:346-348). The tables are written for arch 10, the default;
the gate row (tools/gate/rows/mali-snir-tables.sh) checks that the arch-7
run makes the same tables, so that one set serves both arches; only the
counts in a pass's header comment may differ.
"""

import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OPS_FILE = os.path.join(HERE, 'snir_ops.txt')

# The intrinsics the translation and the ported passes make (the note's
# sections 4.5, 5 and 6.2) and those of the blend shader (blend_nir.rs
# `Intr`). M2 to M4 add names.
INTRINSICS = [
    # the translation (section 4.5)
    'load_deref', 'store_deref', 'load_input', 'load_interpolated_input',
    'load_barycentric_pixel', 'load_barycentric_centroid', 'load_ubo', 'store_output',
    # vertex passes: nir_lower_viewport_transform, pan_nir_lower_vs_outputs,
    # the IDVS variants (sections 5.3, 5.5) and the vertex selection (6.2)
    'load_viewport_scale', 'load_viewport_offset', 'load_attribute_pan',
    'load_idvs_output_buf_index_pan', 'lea_buf_pan', 'store_global',
    'store_global_psiz_pan', 'load_shader_output_pan',
    # pan_nir_lower_noperspective_vs and its nir_inline_sysval (the
    # pipeline, step S7)
    'load_noperspective_varyings_pan',
    # fragment passes: pan_nir_lower_fs_inputs, pan_nir_lower_fs_outputs
    'load_var_pan', 'load_var_buf_pan', 'load_cumulative_coverage_pan',
    'atest_pan', 'load_blend_descriptor_pan', 'blend_pan',
    # the fragment selection (section 6.2, step S11d): what the fragment
    # NIR at selection holds besides the above (bi_emit_intrinsic,
    # bifrost_compile.c:1579-2225)
    'load_var_buf_flat_pan', 'load_var_special_pan', 'load_pixel_coord',
    'load_front_face', 'demote', 'demote_if', 'ddx', 'ddy',
    'load_scratch', 'store_scratch',
    # the texture look-ups of the fragment selection (step S14): a cube
    # look-up's coordinate (pan_nir_lower_tex.c:67-104 build_cube_coord2_face,
    # bi_emit_intrinsic, bifrost_compile.c:2109-2137)
    'cubeface_pan', 'cube_ssel_pan', 'cube_tsel_pan',
    # the variable passes of the pipeline (step S9c): the array copy
    # nir_opt_find_array_copies builds and nir_lower_var_copies lowers
    'copy_deref',
    # nir_lower_system_values (nir_lower_system_values.c:68-346, step S7y):
    # the loads of gl_VertexID, gl_InstanceID and gl_FragCoord
    # (nir_intrinsic_from_system_value, nir.c:2412-2600; gl_FrontFacing's
    # load_front_face is above)
    'load_vertex_id', 'load_instance_id', 'load_frag_coord',
    # nir_lower_frag_coord_to_pixel_coord (bifrost_nir.c:910): gl_FragCoord
    # as load_pixel_coord and these two (load_pixel_coord is above)
    'load_frag_coord_z', 'load_frag_coord_w',
    # gl_PointCoord: nir_lower_system_values makes load_point_coord
    # (nir.c:2446), pan_nir_lower_var_special_pan its load_var_special_pan
    # (pan_nir_lower_var_special.c:24-26, bifrost_nir.c:911)
    'load_point_coord',
    # the registers of the loop passes (step S7x): nir_opt_loop, nir_opt_if
    # and nir_opt_loop_unroll lower phis to them and back to SSA within one
    # pass (nir_from_ssa.c:1075-1200, nir_lower_reg_intrinsics_to_ssa.c)
    'decl_reg', 'load_reg', 'store_reg',
    # the blend shader (pan_blend.c)
    'load_blend_input_pan', 'load_sample_id', 'load_tile_pan', 'blend_return_pan',
    # arch 7 (Bifrost, the Mali-G31): pan_nir_lower_vs_outputs' descriptor
    # store (pan_nir_lower_vs_outputs.c:103-117 build_attr_desc_write),
    # pan_nir_lower_fs_inputs' LD_VAR loads (pan_nir_lower_fs_inputs.c:80-92)
    # and pan_nir_lower_tex's Bifrost look-ups (pan_nir_lower_tex.c:202-420)
    'lea_attr_pan', 'load_raw_vertex_id_pan', 'store_global_cvt_pan', 'load_var_flat_pan',
    'texs_2d_pan', 'texs_cube_pan', 'texc0_pan', 'texc1_pan', 'texc2_pan',
    # arch 7: pan_nir_lower_vertex_id's offset (pan_nir_lower_vertex_id.c:
    # 31-42, bifrost_nir.c:417-419), a sysval of panfrost_nir_lower_sysvals
    # (pan_nir_lower_sysvals.c:70-71)
    'load_raw_vertex_offset_pan',
    # arch 7: the depth/stencil preload's output (pan_fb_preload.c:375-575,
    # lowered by pan_nir_lower_fs_outputs.c:140-176), the frame shader that
    # loads a kept depth/stencil buffer (bifrost_compile.c:1647-1656)
    'zs_emit_pan',
]

# The Mali-G610 is arch 10; pan_compiler.c:94-97 gives arch 9 and 10 the
# table bifrost_nir_options_v9 (bifrost_compile.h DEFINE_OPTIONS), and
# :88-91 arch 6 and 7 (the Mali-G31) bifrost_nir_options_v6. --arch picks
# one; main sets these two.
OPTIONS_TABLES = {10: 'bifrost_nir_options_v9', 7: 'bifrost_nir_options_v6'}
GPU_ARCH = 10
OPTIONS_TABLE = OPTIONS_TABLES[GPU_ARCH]
# bifrost_nir_lower_algebraic_late's is_kraid is pan_use_kraid(), false in a
# build without WITH_PANFROST_RUST (pan_compiler.c:54-66).
IS_KRAID = 0
# A GL shader has no float controls: shader_info's
# float_controls_execution_mode is 0.
FLOAT_CONTROLS_MODE = 0
# The stages a GLSL ES 2 program has, and their bit in a stage mask.
STAGES = (('MESA_SHADER_VERTEX', 1), ('MESA_SHADER_FRAGMENT', 2))
ALL_STAGES = 3

# The C headers whose enums the options and the conditions name.
ENUM_HEADERS = [
    'src/compiler/shader_enums.h',
    'src/compiler/nir/nir_defines.h',
    'src/compiler/nir/nir_shader_compiler_options.h',
    'src/compiler/nir/nir.h',
]


class GenError(Exception):
    pass


# ---------------------------------------------------------------------------
# A small evaluator of C constant expressions: the operators of the rule
# conditions and of the option initialisers, integers, names from an
# environment and calls of the functions given.

_TOKEN = re.compile(r'\s*(?:(0[xX][0-9a-fA-F]+|\d+)[uUlL]*|([A-Za-z_]\w*)|'
                    r'(->|&&|\|\||==|!=|>=|<=|<<|>>|[!~&|^<>()?:,+\-*/%]))')
# binary operators by precedence, lowest first (C's order)
_BINARY = [
    ('||',), ('&&',), ('|',), ('^',), ('&',), ('==', '!='), ('<', '<=', '>', '>='),
    ('<<', '>>'), ('+', '-'), ('*', '/', '%'),
]


def _tokens(text):
    out = []
    pos = 0
    text = text.rstrip()
    while pos < len(text):
        m = _TOKEN.match(text, pos)
        if not m or m.end() == pos:
            raise GenError('cannot read %r at %r' % (text, text[pos:]))
        num, name, op = m.groups()
        if num is not None:
            out.append(('num', int(num, 0)))
        elif name is not None:
            out.append(('name', name))
        else:
            out.append(('op', op))
        pos = m.end()
    return out


class _Parser:
    """Recursive descent over the tokens; each operand is evaluated (all of
    them, with no short-circuit, so that every name is checked)."""

    def __init__(self, text, lookup, funcs):
        self.text = text
        self.toks = _tokens(text)
        self.k = 0
        self.lookup = lookup
        self.funcs = funcs

    def peek(self):
        return self.toks[self.k] if self.k < len(self.toks) else (None, None)

    def take(self, op):
        if self.peek() != ('op', op):
            raise GenError('%r: expected %r' % (self.text, op))
        self.k += 1

    def parse(self):
        v = self.ternary()
        if self.k != len(self.toks):
            raise GenError('%r: unread %r' % (self.text, self.toks[self.k:]))
        return v

    def ternary(self):
        c = self.binary(0)
        if self.peek() == ('op', '?'):
            self.k += 1
            a = self.ternary()
            self.take(':')
            b = self.ternary()
            return a if c else b
        return c

    def binary(self, level):
        if level == len(_BINARY):
            return self.unary()
        v = self.binary(level + 1)
        while self.peek()[0] == 'op' and self.peek()[1] in _BINARY[level]:
            op = self.peek()[1]
            self.k += 1
            w = self.binary(level + 1)
            v = _apply(op, v, w)
        return v

    def unary(self):
        kind, val = self.peek()
        if kind == 'op' and val in ('!', '~', '-', '+'):
            self.k += 1
            v = self.unary()
            return {'!': lambda x: int(not x), '~': lambda x: ~x, '-': lambda x: -x, '+': lambda x: x}[val](v)
        return self.primary()

    def primary(self):
        kind, val = self.peek()
        self.k += 1
        if kind == 'num':
            return val
        if kind == 'op' and val == '(':
            v = self.ternary()
            self.take(')')
            return v
        if kind != 'name':
            raise GenError('%r: unexpected %r' % (self.text, val))
        if self.peek() == ('op', '('):
            self.k += 1
            args = []
            if self.peek() != ('op', ')'):
                args.append(self.ternary())
                while self.peek() == ('op', ','):
                    self.k += 1
                    args.append(self.ternary())
            self.take(')')
            if val not in self.funcs:
                raise GenError('%r: unknown function %s' % (self.text, val))
            return int(self.funcs[val](*args))
        while self.peek() == ('op', '->'):
            self.k += 1
            kind2, member = self.peek()
            if kind2 != 'name':
                raise GenError('%r: a member name after ->' % self.text)
            self.k += 1
            val = val + '->' + member
        return int(self.lookup(val))


def _apply(op, a, b):
    if op == '||':
        return int(bool(a) or bool(b))
    if op == '&&':
        return int(bool(a) and bool(b))
    return {
        '|': lambda: a | b, '^': lambda: a ^ b, '&': lambda: a & b,
        '==': lambda: int(a == b), '!=': lambda: int(a != b),
        '<': lambda: int(a < b), '<=': lambda: int(a <= b),
        '>': lambda: int(a > b), '>=': lambda: int(a >= b),
        '<<': lambda: a << b, '>>': lambda: a >> b,
        '+': lambda: a + b, '-': lambda: a - b, '*': lambda: a * b,
        '/': lambda: int(a / b), '%': lambda: a % b,
    }[op]()


def c_eval(text, lookup, funcs=None):
    """The value of the C expression `text`; `lookup(name)` gives a name's
    value (a member chain such as `options->x` is one name) or raises."""
    return _Parser(text, lookup, funcs or {}).parse()


# util/macros.h
C_MACROS = {
    'BITFIELD_BIT': lambda b: 1 << b,
    'BITFIELD64_BIT': lambda b: 1 << b,
    'BITFIELD_MASK': lambda b: (1 << b) - 1,
}


def _read(*path):
    with open(os.path.join(*path)) as f:
        return f.read()


def _strip_comments(text):
    text = re.sub(r'/\*.*?\*/', ' ', text, flags=re.S)
    return re.sub(r'//[^\n]*', '', text)


def _split_top(text, sep=','):
    """`text` split at `sep` outside parentheses and braces."""
    out, depth, cur = [], 0, []
    for ch in text:
        if ch in '({':
            depth += 1
        elif ch in ')}':
            depth -= 1
        if ch == sep and depth == 0:
            out.append(''.join(cur))
            cur = []
        else:
            cur.append(ch)
    out.append(''.join(cur))
    return [s.strip() for s in out if s.strip()]


_UNKNOWN = object()


def c_enums(tree, headers):
    """Every enum constant and integer #define of the headers, by name. An enum with a
    preprocessor line inside, or a value the evaluator cannot read, gives
    unknown constants: naming one later stops the generation."""
    values = {}

    def lookup(name):
        v = values.get(name)
        if v is None or v is _UNKNOWN:
            raise GenError('enum value %s unknown' % name)
        return v

    for h in headers:
        text = _strip_comments(_read(tree, h))
        # an integer #define is a constant too (NIR_FP_MATH_CONTROL_BIT_COUNT)
        for m in re.finditer(r'^#define ([A-Za-z_]\w*)[ \t]+(0[xX][0-9a-fA-F]+|\d+)[uU]?[ \t]*$', text, re.M):
            values.setdefault(m.group(1), int(m.group(2), 0))
        for m in re.finditer(r'\benum\s*\w*\s*\{([^{}]*)\}', text):
            body = m.group(1)
            unknown = re.search(r'^\s*#', body, re.M) is not None
            nxt = 0
            for entry in _split_top(body):
                em = re.match(r'([A-Za-z_]\w*)\s*(?:=\s*(.*))?$', entry, re.S)
                if not em:
                    unknown = True
                    continue
                name, expr = em.group(1), em.group(2)
                val = _UNKNOWN
                if not unknown:
                    try:
                        val = c_eval(expr, lookup, C_MACROS) if expr is not None else nxt
                    except GenError:
                        val = _UNKNOWN
                values.setdefault(name, val)
                nxt = val + 1 if val is not _UNKNOWN else _UNKNOWN
                if nxt is _UNKNOWN:
                    unknown = True
    return values


def c_struct_fields(tree, header, struct):
    """The member names of `typedef struct <struct> { ... } <struct>;`."""
    text = _strip_comments(_read(tree, header))
    m = re.search(r'typedef struct %s \{(.*?)\n\} %s;' % (struct, struct), text, re.S)
    if not m:
        raise GenError('%s: no struct %s' % (header, struct))
    fields = set()
    for decl in m.group(1).split(';'):
        decl = ' '.join(decl.split())
        if not decl:
            continue
        fp = re.search(r'\(\s*\*\s*(\w+)\s*\)', decl)
        fm = fp or re.search(r'(\w+)\s*(?:\[[^\]]*\])?\s*(?::\s*\d+)?$', decl)
        if not fm:
            raise GenError('%s: cannot read the member %r' % (header, decl))
        fields.add(fm.group(1))
    return fields


def g610_options(tree, enums, fields):
    """bifrost_compile.h's DEFINE_OPTIONS(OPTIONS_TABLE, ...) as a dict:
    each member it sets, evaluated; a member it does not set is 0."""
    h = 'src/panfrost/compiler/bifrost/bifrost_compile.h'
    text = _read(tree, h).replace('\\\n', ' ')
    text = _strip_comments(text)
    dm = re.search(r'#define DEFINE_OPTIONS\(([^)]*)\)(.*)', text)
    im = re.search(r'\bDEFINE_OPTIONS\(%s,([^)]*)\);' % OPTIONS_TABLE, text)
    if not dm or not im:
        raise GenError('%s: no DEFINE_OPTIONS or no %s' % (h, OPTIONS_TABLE))
    params = [p.strip() for p in dm.group(1).split(',')][1:]
    body = dm.group(2)
    body = body[body.index('{') + 1:body.rindex('}')]

    def lookup(name):
        v = enums.get(name, _UNKNOWN)
        if v is _UNKNOWN:
            raise GenError('%s: %s unknown' % (h, name))
        return v

    env = {'true': 1, 'false': 0}
    args = [a.strip() for a in im.group(1).split(',')]
    if len(args) != len(params):
        raise GenError('%s: DEFINE_OPTIONS(%s) has %d arguments' % (h, OPTIONS_TABLE, len(args)))
    for p, a in zip(params, args):
        env[p] = c_eval(a, lambda n: env[n] if n in env else lookup(n), C_MACROS)
    opts = {}
    for init in _split_top(body):
        om = re.match(r'\.(\w+)\s*=\s*(.*)$', init, re.S)
        if not om:
            raise GenError('%s: cannot read %r' % (h, init))
        if om.group(1) not in fields:
            raise GenError('%s: %s is no member of nir_shader_compiler_options' % (h, om.group(1)))
        opts[om.group(1)] = c_eval(om.group(2), lambda n: env[n] if n in env else lookup(n), C_MACROS)
    return opts


class Cond:
    """The rule conditions of the algebraic passes on the G610.

    `mask(text)` is the set of stages (a STAGES bit mask) on which the C
    condition `text` holds, as the generated nir_algebraic C would evaluate
    it: `options` is the G610's table, `info` a GL shader's, `gpu_arch` and
    `is_kraid` bifrost_nir_lower_algebraic_late's parameters."""

    def __init__(self, enums, fields, options):
        self.enums = enums
        self.fields = fields
        self.options = options
        self.cache = {}

    def _value(self, name, stage):
        if name.startswith('options->'):
            f = name[len('options->'):]
            if f not in self.fields:
                raise GenError('%s is no member of nir_shader_compiler_options' % f)
            return self.options.get(f, 0)
        fixed = {
            'true': 1, 'false': 0, 'gpu_arch': GPU_ARCH, 'is_kraid': IS_KRAID,
            'info->stage': stage, 'info->float_controls_execution_mode': FLOAT_CONTROLS_MODE,
        }
        if name in fixed:
            return fixed[name]
        v = self.enums.get(name, _UNKNOWN)
        if v is _UNKNOWN:
            raise GenError('%s unknown' % name)
        return v

    @staticmethod
    def _float_controls(mode, bit_size):
        # nir.h:1371-1400: each tests a FLOAT_CONTROLS_* bit of the mode for
        # the bit size, so it is false for mode 0.
        if mode != 0:
            raise GenError('a float controls mode other than 0')
        return 0

    FUNCS = {
        'nir_is_denorm_flush_to_zero': _float_controls.__func__,
        'nir_is_denorm_preserve': _float_controls.__func__,
        'nir_is_rounding_mode_rtne': _float_controls.__func__,
        'nir_is_rounding_mode_rtz': _float_controls.__func__,
    }

    def mask(self, text):
        if text not in self.cache:
            m = 0
            for name, bit in STAGES:
                stage = self._value(name, 0)
                try:
                    v = c_eval(text, lambda n, s=stage: self._value(n, s), self.FUNCS)
                except GenError as e:
                    raise GenError('condition %r: %s' % (text, e))
                if v:
                    m |= bit
            self.cache[text] = m
        return self.cache[text]


# ---------------------------------------------------------------------------
# Loading Mesa's Python.

class Pass:
    """nir_algebraic.AlgebraicPass's parse, without rendering C."""

    def __init__(self, na, rules):
        self.expression_cond = {}
        self.variable_cond = {}
        self.xforms = [na.SearchAndReplace(x, self) for x in rules]


class Mesa:
    """What the outputs are made from: Mesa's Python tables, the parsed
    algebraic passes, the condition evaluator and the reachable opcodes."""

    def __init__(self, tree):
        nir = os.path.join(tree, 'src/compiler/nir')
        bif = os.path.join(tree, 'src/panfrost/compiler/bifrost')
        sys.path.insert(0, nir)
        # the Mesa tree is read, never written (no __pycache__ in it)
        sys.dont_write_bytecode = True
        argv = sys.argv
        sys.argv = ['nir_opt_algebraic.py', '--out', os.devnull]
        src = _read(nir, 'nir_opt_algebraic.py')
        src = src[:src.index('parser = argparse.ArgumentParser()')]
        ns = {'__name__': 'nir_opt_algebraic'}
        exec(compile(src, 'nir_opt_algebraic.py', 'exec'), ns)
        bsrc = _read(bif, 'bifrost_nir_algebraic.py')
        bsrc = bsrc[:bsrc.index('def main')]
        bns = {'__name__': 'bifrost_nir_algebraic'}
        exec(compile(bsrc, 'bifrost_nir_algebraic.py', 'exec'), bns)
        sys.argv = argv
        import nir_algebraic
        import nir_intrinsics
        import nir_opcodes
        self.na = nir_algebraic
        self.opcodes = nir_opcodes.opcodes
        self.intrinsics = nir_intrinsics.INTR_OPCODES
        self.indices = nir_intrinsics.INTR_INDICES
        self.passes = [(name, Pass(nir_algebraic, rules)) for name, rules in (
            ('nir_opt_algebraic', ns['optimizations']),
            ('nir_opt_algebraic_late', ns['late_optimizations']),
            ('bifrost_nir_lower_algebraic_late', bns['algebraic_late']),
            ('bifrost_nir_opt_boolean_bitwise', bns['opt_bool_bitwise']))]
        self.enums = c_enums(tree, ENUM_HEADERS)
        fields = c_struct_fields(tree, 'src/compiler/nir/nir_shader_compiler_options.h',
                                 'nir_shader_compiler_options')
        self.options = g610_options(tree, self.enums, fields)
        self.cond = Cond(self.enums, fields, self.options)
        self.max_const_index = self._define(tree, 'src/compiler/nir/nir.h', 'NIR_INTRINSIC_MAX_CONST_INDEX')
        self.alu_type_masks = [self._define(tree, 'src/compiler/nir/nir_defines.h', 'NIR_ALU_TYPE_%s_MASK' % m)
                               for m in ('SIZE', 'BASE_TYPE')]
        self.search_convs = self._search_convs(tree)
        self.reachable = self._reachable()

    @staticmethod
    def _define(tree, header, name):
        m = re.search(r'^#define %s\s+(0x[0-9a-fA-F]+|\d+)$' % name, _read(tree, header), re.M)
        if not m:
            raise GenError('%s: no #define %s' % (header, name))
        return int(m.group(1), 0)

    def _search_convs(self, tree):
        """nir_search.c nir_op_matches_search_op: the unsized conversions
        nir_search matches, each with its sized opcodes."""
        text = _read(tree, 'src/compiler/nir/nir_search.c')
        body = text[text.index('nir_op_matches_search_op(nir_op nop'):]
        body = body[:body.index('#undef')]
        sizes = {'F': (16, 32, 64), 'I': (8, 16, 32, 64)}
        convs = []
        for kind, op in re.findall(r'^\s*MATCH_([FI])CONV_CASE\((\w+)\)$', body, re.M):
            sized = ['%s%d' % (op, b) for b in sizes[kind]]
            for s in sized:
                if s not in self.opcodes:
                    raise GenError('nir_search.c: %s has no opcode %s' % (op, s))
            convs.append((op, sized))
        if [c for c, _ in convs] != [c for c in self.na.conv_opcode_types if c in dict(convs)]:
            raise GenError('nir_search.c and nir_algebraic.py name other conversions')
        return convs

    def _expr_ops(self, v):
        if isinstance(v, self.na.Expression):
            yield v
            for s in v.sources:
                yield from self._expr_ops(s)

    def _reachable(self):
        """snir_ops.txt closed under the replacements of every transform
        that can fire: its condition holds on a stage and every opcode of its
        search is reachable (an unsized conversion when one of its sized
        opcodes is). An unsized conversion in a replacement adds its sized
        opcode, or all of them when the bit size is not fixed."""
        names = []
        for line in _read(OPS_FILE).splitlines():
            line = line.split('#', 1)[0].strip()
            if line:
                if line not in self.opcodes:
                    raise GenError('snir_ops.txt: %s is no opcode of nir_opcodes.py' % line)
                names.append(line)
        reach = set(names)
        convs = dict(self.search_convs)

        def matchable(op):
            return any(s in reach for s in convs[op]) if op in convs else op in reach

        xforms = [x for name, p in self.passes if name not in BIFROST_ONLY or GPU_ARCH < 9
                  for x in p.xforms]
        changed = True
        while changed:
            changed = False
            for x in xforms:
                if not self.cond.mask(x.condition):
                    continue
                if not all(matchable(e.opcode) for e in self._expr_ops(x.search)):
                    continue
                for e in self._expr_ops(x.replace):
                    if e.opcode in convs:
                        b = e.c_bit_size
                        new = ['%s%d' % (e.opcode, b)] if b > 0 else convs[e.opcode]
                    else:
                        new = [e.opcode]
                    for op in new:
                        if op not in self.opcodes:
                            raise GenError('a replacement builds %s, no opcode' % op)
                        if op not in reach:
                            reach.add(op)
                            changed = True
        return reach


# ---------------------------------------------------------------------------
# The outputs.

def rust_name(name):
    """A Mesa name in CamelCase: `pack_32_4x8_split` is `Pack32_4x8Split`
    (an underscore stays only between two digits)."""
    out = ''
    for part in name.split('_'):
        if out and out[-1].isdigit() and part[:1].isdigit():
            out += '_'
        out += part[:1].upper() + part[1:]
    return out


def rust_names(names, what):
    out = {}
    seen = {}
    for n in names:
        r = rust_name(n)
        if r in seen:
            raise GenError('%s %s and %s are both %s' % (what, seen[r], n, r))
        seen[r] = n
        out[n] = r
    return out


def header(out, sources, copyrights, doc):
    lines = ['// SPDX-License-Identifier: Apache-2.0 AND MIT',
             '// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.']
    lines += ['// SPDX-FileCopyrightText: %s' % c for c in copyrights]
    lines += ['//', '// %s - GENERATED by tools/mali/gen_nir_tables.py from Mesa 26.2.1\'s' % out]
    lines += ['// %s' % s for s in sources]
    lines += ['// (MIT; LICENSES/MIT.txt). DO NOT EDIT: regenerate it.', '//']
    lines += ['//! %s' % d if d else '//!' for d in doc]
    lines += ['// The layout is the generator\'s: regenerated, not formatted.',
              '#![cfg_attr(rustfmt, rustfmt_skip)]', '']
    return lines


def _type_value(mesa, t):
    v = mesa.enums.get('nir_type_' + t, _UNKNOWN)
    if v is _UNKNOWN:
        raise GenError('nir_type_%s unknown' % t)
    return v


def _flags(mesa, prefix, words):
    v = 0
    for w in words.split():
        f = mesa.enums.get(prefix + w, _UNKNOWN)
        if f is _UNKNOWN:
            raise GenError('%s%s unknown' % (prefix, w))
        v |= f
    return v


def gen_opcodes(mesa):
    names = sorted(mesa.opcodes)
    rn = rust_names(names, 'opcodes')
    out = header('opcodes.rs', [
        'src/compiler/nir/nir_opcodes.py, the constants of src/compiler/nir/nir.h,',
        'nir_defines.h and nir_search.c',
    ], ['2014 Connor Abbott', '2014 Intel Corporation'], [
        'The NIR opcodes (`nir_op`): every opcode of nir_opcodes.py in Mesa\'s',
        'order (sorted by name, nir_opcodes_h.py), its `nir_op_info`',
        '(nir_opcodes_c.py), the unsized conversions nir_search matches',
        '(nir_search.c), and `REACHABLE`, the opcodes snir may build.',
    ])
    out.append('/// `nir_op`, in Mesa\'s order (the discriminant is Mesa\'s value).')
    out.append('#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]')
    out.append('#[repr(u16)]')
    out.append('pub enum NirOp {')
    out.extend('    %s,' % rn[n] for n in names)
    out.append('}')
    out.append('')
    out.append('/// Every opcode, by its value.')
    out.append('pub static ALL: [NirOp; %d] = [' % len(names))
    out.extend('    NirOp::%s,' % rn[n] for n in names)
    out.append('];')
    out.append('')
    out.append('/// `nir_alu_type` (nir_defines.h): a base type ORed with a bit size.')
    out.append('pub mod alu_type {')
    for t in ('invalid', 'int', 'uint', 'bool', 'float'):
        out.append('    pub const %s: u8 = %d;' % (t.upper(), _type_value(mesa, t)))
    out.append('    /// The bit size of a sized type (0 for an unsized one).')
    out.append('    pub const SIZE_MASK: u8 = %d;' % mesa.alu_type_masks[0])
    out.append('    pub const BASE_TYPE_MASK: u8 = %d;' % mesa.alu_type_masks[1])
    out.append('}')
    out.append('')
    out.append('/// `NIR_OP_IS_*` (nir.h), the bits of `NirOpInfo::algebraic_properties`.')
    out.append('pub mod op_is {')
    for p in ('2src_commutative', 'associative', 'selection', 'inexact_associative'):
        out.append('    pub const %s: u8 = %d;' % (('_' if p[0].isdigit() else '') + p.upper(),
                                                   _flags(mesa, 'NIR_OP_IS_', p.upper())))
    out.append('}')
    out.append('')
    out.append('/// `nir_fp_*` (nir.h), the bits of an ALU instruction\'s `fp_math_ctrl`.')
    out.append('pub mod fp {')
    fps = [n[len('nir_fp_'):] for n in mesa.enums if n.startswith('nir_fp_')]
    for p in fps:
        out.append('    pub const %s: u8 = %d;' % (p.upper(), _flags(mesa, 'nir_fp_', p)))
    out.append('}')
    out.append('')
    out.append('/// `nir_op_info` (nir.h), as nir_opcodes_c.py fills it.')
    out.append('#[derive(Debug)]')
    out.append('pub struct NirOpInfo {')
    out.append('    pub name: &\'static str,')
    out.append('    pub num_inputs: u8,')
    out.append('    /// 0: per component; else the fixed component count of the output.')
    out.append('    pub output_size: u8,')
    out.append('    pub output_type: u8,')
    out.append('    pub input_sizes: &\'static [u8],')
    out.append('    pub input_types: &\'static [u8],')
    out.append('    pub is_conversion: bool,')
    out.append('    /// `op_is` bits.')
    out.append('    pub algebraic_properties: u8,')
    out.append('    /// `fp` bits the opcode honours.')
    out.append('    pub valid_fp_math_ctrl: u8,')
    out.append('    /// In `REACHABLE`.')
    out.append('    pub reachable: bool,')
    out.append('}')
    out.append('')
    out.append('pub static NIR_OP_INFOS: [NirOpInfo; %d] = [' % len(names))
    for n in names:
        o = mesa.opcodes[n]
        out.append('    NirOpInfo { name: "%s", num_inputs: %d, output_size: %d, output_type: %d, '
                   'input_sizes: &[%s], input_types: &[%s], is_conversion: %s, algebraic_properties: %d, '
                   'valid_fp_math_ctrl: %d, reachable: %s },' % (
                       n, o.num_inputs, o.output_size, _type_value(mesa, o.output_type),
                       ', '.join(str(s) for s in o.input_sizes),
                       ', '.join(str(_type_value(mesa, t)) for t in o.input_types),
                       'true' if o.is_conversion else 'false',
                       _flags(mesa, 'NIR_OP_IS_', o.algebraic_properties.upper()),
                       _flags(mesa, 'nir_fp_', o.valid_fp_math_ctrl),
                       'true' if n in mesa.reachable else 'false'))
    out.append('];')
    out.append('')
    reach = [n for n in names if n in mesa.reachable]
    out.append('/// tools/mali/snir_ops.txt closed under the replacements of the algebraic')
    out.append('/// transforms that can fire on the Mali-G610 (gen_nir_tables.py `_reachable`):')
    out.append('/// the opcodes snir builds; any other one is a refusal.')
    out.append('pub static REACHABLE: [NirOp; %d] = [' % len(reach))
    out.extend('    NirOp::%s,' % rn[n] for n in reach)
    out.append('];')
    out.append('')
    out.append('/// nir_search\'s unsized conversions (`nir_search_op`, nir_search.h): a')
    out.append('/// search for one matches each of its sized opcodes.')
    out.append('#[derive(Clone, Copy, PartialEq, Eq, Debug)]')
    out.append('pub enum SearchConv {')
    out.extend('    %s,' % rust_name(c) for c, _ in mesa.search_convs)
    out.append('}')
    out.append('')
    out.append('impl SearchConv {')
    out.append('    pub const COUNT: usize = %d;' % len(mesa.search_convs))
    out.append('')
    out.append('    /// `nir_op_for_search_op`: the sized opcode, or None for a bit size it lacks.')
    out.append('    pub fn sized(self, bit_size: u8) -> Option<NirOp> {')
    out.append('        Some(match (self, bit_size) {')
    for c, sized in mesa.search_convs:
        for s in sized:
            out.append('            (SearchConv::%s, %s) => NirOp::%s,' % (rust_name(c), s[len(c):], rn[s]))
    out.append('            _ => return None,')
    out.append('        })')
    out.append('    }')
    out.append('}')
    out.append('')
    out.append('impl NirOp {')
    out.append('    pub const COUNT: usize = %d;' % len(names))
    out.append('')
    out.append('    pub fn info(self) -> &\'static NirOpInfo {')
    out.append('        &NIR_OP_INFOS[self as usize]')
    out.append('    }')
    out.append('')
    out.append('    /// Mesa\'s name (`nir_op_infos[op].name`).')
    out.append('    pub fn name(self) -> &\'static str {')
    out.append('        self.info().name')
    out.append('    }')
    out.append('')
    out.append('    pub fn is_reachable(self) -> bool {')
    out.append('        self.info().reachable')
    out.append('    }')
    out.append('')
    out.append('    /// The opcode of Mesa\'s value `v`.')
    out.append('    pub fn from_u16(v: u16) -> Option<NirOp> {')
    out.append('        ALL.get(v as usize).copied()')
    out.append('    }')
    out.append('')
    out.append('    /// The opcode named `name` (the table is sorted by name).')
    out.append('    pub fn from_name(name: &str) -> Option<NirOp> {')
    out.append('        let k = NIR_OP_INFOS.binary_search_by(|i| i.name.cmp(name)).ok()?;')
    out.append('        Self::from_u16(k as u16)')
    out.append('    }')
    out.append('')
    out.append('    /// `nir_search_op_for_nir_op`: the unsized conversion of a sized one.')
    out.append('    pub fn search_conv(self) -> Option<SearchConv> {')
    out.append('        Some(match self {')
    for c, sized in mesa.search_convs:
        out.append('            %s => SearchConv::%s,' % (' | '.join('NirOp::' + rn[s] for s in sized), rust_name(c)))
    out.append('            _ => return None,')
    out.append('        })')
    out.append('    }')
    out.append('}')
    return out


def gen_intrinsics(mesa):
    for n in INTRINSICS:
        if n not in mesa.intrinsics:
            raise GenError('INTRINSICS: %s is no intrinsic of nir_intrinsics.py' % n)
    names = sorted(INTRINSICS)
    rn = rust_names(names, 'intrinsics')
    idx_names = [i.name for i in mesa.indices]
    ri = rust_names(idx_names, 'indices')
    out = header('intrinsics.rs', [
        'src/compiler/nir/nir_intrinsics.py and the constants of src/compiler/nir/nir.h',
    ], ['2018 Red Hat', '2014 Intel Corporation'], [
        'The NIR intrinsics snir makes (gen_nir_tables.py `INTRINSICS`), with',
        '`nir_intrinsic_info`\'s fields (nir_intrinsics_c.py), and every const index',
        '(`nir_intrinsic_index_flag`). An intrinsic\'s const indices sit in the',
        'slots of its `indices`, in nir_intrinsics.py\'s order, as Mesa\'s',
        '`const_index` does, so the printer prints them in Mesa\'s order.',
    ])
    out.append('/// `NIR_INTRINSIC_MAX_CONST_INDEX` (nir.h): the const index slots of one')
    out.append('/// intrinsic instruction.')
    out.append('pub const MAX_CONST_INDEX: usize = %d;' % mesa.max_const_index)
    out.append('')
    out.append('/// `nir_intrinsic_semantic_flag` (nir.h), the bits of `NirIntrinsicInfo::flags`.')
    out.append('pub mod flags {')
    fl = [n for n in mesa.enums if n.startswith('NIR_INTRINSIC_') and n[len('NIR_INTRINSIC_'):] in
          ('CAN_ELIMINATE', 'CAN_REORDER', 'SUBGROUP', 'QUADGROUP')]
    for n in fl:
        out.append('    pub const %s: u8 = %d;' % (n[len('NIR_INTRINSIC_'):], _flags(mesa, '', n)))
    out.append('}')
    out.append('')
    out.append('/// `nir_intrinsic_index_flag`: every const index of nir_intrinsics.py, in')
    out.append('/// Mesa\'s order.')
    out.append('#[derive(Clone, Copy, PartialEq, Eq, Debug)]')
    out.append('pub enum NirIndex {')
    out.extend('    %s,' % ri[n] for n in idx_names)
    out.append('}')
    out.append('')
    out.append('/// An index\'s name (`nir_intrinsic_index_names`), its C type and its slots.')
    out.append('#[derive(Debug)]')
    out.append('pub struct NirIndexInfo {')
    out.append('    pub name: &\'static str,')
    out.append('    pub c_type: &\'static str,')
    out.append('    pub slots: u8,')
    out.append('}')
    out.append('')
    out.append('pub static NIR_INDEX_INFOS: [NirIndexInfo; %d] = [' % len(idx_names))
    for i in mesa.indices:
        out.append('    NirIndexInfo { name: "%s", c_type: "%s", slots: %d },' % (i.name, i.c_data_type, i.size))
    out.append('];')
    out.append('')
    out.append('impl NirIndex {')
    out.append('    pub fn info(self) -> &\'static NirIndexInfo {')
    out.append('        &NIR_INDEX_INFOS[self as usize]')
    out.append('    }')
    out.append('}')
    out.append('')
    out.append('/// The intrinsics of `INTRINSICS`, sorted by name as Mesa\'s `nir_intrinsic_op`.')
    out.append('#[derive(Clone, Copy, PartialEq, Eq, Debug)]')
    out.append('pub enum NirIntrinsic {')
    out.extend('    %s,' % rn[n] for n in names)
    out.append('}')
    out.append('')
    out.append('/// `nir_intrinsic_info` (nir.h). `src_components` and `dest_components`')
    out.append('/// 0 mean the instruction\'s `num_components`, a source\'s -1 any count;')
    out.append('/// `bit_size_src` -1 means `dest_bit_sizes` (a mask of bit sizes, 0 for')
    out.append('/// any) decides.')
    out.append('#[derive(Debug)]')
    out.append('pub struct NirIntrinsicInfo {')
    out.append('    pub name: &\'static str,')
    out.append('    pub src_components: &\'static [i8],')
    out.append('    pub has_dest: bool,')
    out.append('    pub dest_components: u8,')
    out.append('    pub dest_bit_sizes: u8,')
    out.append('    pub bit_size_src: i8,')
    out.append('    /// The const indices with their first slot, in nir_intrinsics.py\'s order.')
    out.append('    pub indices: &\'static [(NirIndex, u8)],')
    out.append('    pub num_index_slots: u8,')
    out.append('    /// `flags` bits.')
    out.append('    pub flags: u8,')
    out.append('    pub sysval: bool,')
    out.append('}')
    out.append('')
    out.append('pub static NIR_INTRINSIC_INFOS: [NirIntrinsicInfo; %d] = [' % len(names))
    for n in names:
        o = mesa.intrinsics[n]
        mask = 0
        for b in o.bit_sizes:
            mask |= b
        if mask > 255:
            raise GenError('%s: bit sizes %r' % (n, o.bit_sizes))
        flags = 0
        for f in o.flags:
            for w in f.split('|'):
                flags |= _flags(mesa, '', w.strip())
        idx = ', '.join('(NirIndex::%s, %d)' % (ri[i.name], slot - 1) for i, slot in zip(o.indices, o.index_map))
        out.append('    NirIntrinsicInfo { name: "%s", src_components: &[%s], has_dest: %s, dest_components: %d, '
                   'dest_bit_sizes: %d, bit_size_src: %d, indices: &[%s], num_index_slots: %d, flags: %d, '
                   'sysval: %s },' % (
                       n, ', '.join(str(c) for c in o.src_components), 'true' if o.has_dest else 'false',
                       max(o.dest_components, 0), mask, o.bit_size_src, idx, o.num_index_slots, flags,
                       'true' if o.sysval else 'false'))
    out.append('];')
    out.append('')
    out.append('impl NirIntrinsic {')
    out.append('    pub fn info(self) -> &\'static NirIntrinsicInfo {')
    out.append('        &NIR_INTRINSIC_INFOS[self as usize]')
    out.append('    }')
    out.append('')
    out.append('    /// Mesa\'s name (`nir_intrinsic_infos[op].name`).')
    out.append('    pub fn name(self) -> &\'static str {')
    out.append('        self.info().name')
    out.append('    }')
    out.append('')
    out.append('    /// The slot of the const index `idx`, if the intrinsic has it')
    out.append('    /// (`nir_intrinsic_info::index_map` less one).')
    out.append('    pub fn slot(self, idx: NirIndex) -> Option<usize> {')
    out.append('        self.info().indices.iter().find(|&&(i, _)| i == idx).map(|&(_, s)| s as usize)')
    out.append('    }')
    out.append('}')
    return out


# ---------------------------------------------------------------------------
# The algebraic rule tables (the note's section 3.3): rules.rs holds their
# types and the names of the search conditions, rules_<pass>.rs one pass each.

# Mesa's pass, its file and the name of its table.
RULE_PASSES = [
    ('nir_opt_algebraic', 'rules_opt.rs', 'OPT'),
    ('nir_opt_algebraic_late', 'rules_late.rs', 'LATE'),
    ('bifrost_nir_lower_algebraic_late', 'rules_bifrost.rs', 'BIFROST'),
    ('bifrost_nir_opt_boolean_bitwise', 'rules_bool_bitwise.rs', 'BOOL_BITWISE'),
]
# The passes Mesa runs below arch 9 only, and the GPU their header names
# (bi_optimize_late, bifrost_nir.c:346-348): they close REACHABLE only for
# --arch 7.
BIFROST_ONLY = {
    'bifrost_nir_opt_boolean_bitwise': 'on the Bifrost GPUs (arch below 9, bifrost_nir.c:346-348; the Mali-G31)',
}
RULE_SOURCES = [
    'src/compiler/nir/nir_opt_algebraic.py and',
    'src/panfrost/compiler/bifrost/bifrost_nir_algebraic.py, read with nir_algebraic.py',
]
RULE_COPYRIGHTS = ['2014, 2016 Intel Corporation', '2021 Collabora, Ltd.']


class RuleTable:
    """One algebraic pass as rules_<pass>.rs writes it.

    `kept` are the automaton items (nir_algebraic.py TreeAutomaton
    `_compute_items`) built only of opcodes snir can hold (REACHABLE, an
    unsized conversion when one of its sized opcodes is): an item with
    another opcode never matches. Item 0 is the wildcard, 1 a constant.
    `keys` are Mesa's (opcode, children) keys of the kept items, a
    commutative item under both source orders. Items stay whatever the
    conditions say: an instruction's state is the set of items it matches,
    and Mesa revisits the uses when that set changes, condition or not.

    `rules` are the transforms whose root is a kept item and whose condition
    holds on a stage, in Mesa's order (the index in the pass's list), each
    with its stage mask. `nodes` are their search and replace values, equal
    ones shared, as nir_algebraic.py's render cache shares them."""

    def __init__(self, mesa, name, max_vars):
        na = mesa.na
        self.name = name
        self.max_vars = max_vars
        p = dict(mesa.passes)[name]
        self.n_xforms = len(p.xforms)
        ta = na.TreeAutomaton.__new__(na.TreeAutomaton)
        ta.patterns = [x.search for x in p.xforms]
        ta._compute_items()
        convs = dict(mesa.search_convs)

        def matchable(op):
            return any(s in mesa.reachable for s in convs[op]) if op in convs else op in mesa.reachable

        kept = [ta.wildcard, ta.const]
        for it in dict.fromkeys(ta.items.values()):
            # an item comes after its children in the automaton's order
            if it not in kept and matchable(it.opcode) and all(c in kept for c in it.children):
                kept.append(it)
        if len(kept) > 0xffff:
            raise GenError('%s: %d items' % (name, len(kept)))
        self.kept = kept
        ids = {it: k for k, it in enumerate(kept)}
        self.keys = [(self._op(mesa, op), [ids[c] for c in ch], ids[it]) for (op, ch), it in ta.items.items()
                     if it in ids and op not in ('__wildcard', '__const')]
        self.dropped_cond = sum(1 for x in p.xforms if not mesa.cond.mask(x.condition))
        roots = sorted(pt for it in kept for pt in it.patterns)
        self.nodes = []
        self.node_index = {}
        self.rules = []
        self.dead = 0
        for pt in roots:
            x = p.xforms[pt]
            stages = mesa.cond.mask(x.condition)
            if not stages:
                continue
            if x.search.comm_exprs > 0xff:
                raise GenError('%s: %s has %d commutative expressions' % (name, x.search, x.search.comm_exprs))
            # An item holds a sized conversion as its unsized one (f2f32 as
            # f2f), so a kept root can be a search that never matches: no
            # instruction has f2f32 when it is not REACHABLE. The replacement
            # of such a rule may build what snir does not.
            live = all(matchable(e.opcode) for e in mesa._expr_ops(x.search))
            self.dead += not live
            s = self._node(mesa, x.search, True, live)
            r = self._node(mesa, x.replace, False, live)
            self.rules.append((pt, x, s, r, stages))
        # of the transforms whose condition holds, those whose root item is
        # not kept
        self.unmatchable = self.n_xforms - self.dropped_cond - len(self.rules)
        rule_of = {pt: k for k, (pt, _, _, _, _) in enumerate(self.rules)}
        self.item_rules = [[rule_of[pt] for pt in sorted(it.patterns) if pt in rule_of] for it in kept]
        if len(self.nodes) > 0xffff:
            raise GenError('%s: %d nodes' % (name, len(self.nodes)))

    def _add(self, node):
        if node not in self.node_index:
            self.node_index[node] = len(self.nodes)
            self.nodes.append(node)
        return self.node_index[node]

    def _op(self, mesa, op):
        if op in dict(mesa.search_convs):
            return ('conv', op)
        if op not in mesa.opcodes:
            raise GenError('%s: %s is no opcode' % (self.name, op))
        return ('op', op)

    def _node(self, mesa, v, search, live):
        """The index of the node of `v` (its sources first); the node is a
        tuple, rule_node_rust renders it."""
        na = mesa.na
        if isinstance(v, na.Expression):
            if len(v.sources) > 4:
                raise GenError('%s: %s has %d sources' % (self.name, v, len(v.sources)))
            exclude = _flags(mesa, '', v.fp_math_ctrl_exclude().replace('|', ' '))
            add = _flags(mesa, '', v.fp_math_ctrl_add().replace('|', ' '))
            if search and add:
                raise GenError('%s: the search %s adds fp_math_ctrl' % (self.name, v))
            if not search and v.cond is not None:
                raise GenError('%s: the replacement %s has a condition' % (self.name, v))
            if not search and live:
                convs = dict(mesa.search_convs)
                built = [v.opcode]
                if v.opcode in convs:
                    built = ['%s%d' % (v.opcode, v.c_bit_size)] if v.c_bit_size > 0 else convs[v.opcode]
                for op in built:
                    if op not in mesa.reachable:
                        raise GenError('%s: a replacement builds %s, outside REACHABLE' % (self.name, op))
            srcs = tuple(self._node(mesa, s, search, live) for s in v.sources)
            src1c = len(v.sources) > 1 and isinstance(v.sources[1], na.Constant)
            return self._add(('expr', self._op(mesa, v.opcode), v.c_bit_size, v.swizzle, v.comm_expr_idx,
                              src1c, v.cond, exclude, add, srcs))
        if isinstance(v, na.Variable):
            if v.index >= self.max_vars:
                raise GenError('%s: the variable index %d' % (self.name, v.index))
            if search and v.swiz:
                raise GenError('%s: the search variable %s has a swizzle' % (self.name, v))
            if not search and (v.cond or v.is_constant):
                raise GenError('%s: the replacement variable %s has a condition' % (self.name, v))
            swz = tuple(na.swizzles[c] for c in v.swiz[1:]) if v.swiz else ()
            cond = v.cond[1:-1] if v.cond else None
            return self._add(('var', v.index, v.is_constant, cond, v.c_bit_size, swz))
        if isinstance(v, na.Constant):
            import struct
            val = v.value
            if isinstance(val, bool):
                return self._add(('bool', v.c_bit_size, val))
            if isinstance(val, float):
                # by its bits: 0.0 and -0.0 are two nodes
                return self._add(('float', v.c_bit_size, struct.unpack('<Q', struct.pack('<d', val))[0]))
            if isinstance(val, int):
                # Mesa's data.i: 64 bits, a value of 2^63 or more wraps
                if not -(1 << 63) <= val < (1 << 64):
                    raise GenError('%s: the constant %d' % (self.name, val))
                return self._add(('int', v.c_bit_size, val - (1 << 64) if val >= (1 << 63) else val))
        raise GenError('%s: the value %r' % (self.name, v))


def _search_define(mesa, name, header):
    """An integer #define of nir_search.h or nir_search.c."""
    nir = os.path.dirname(os.path.abspath(mesa.na.__file__))
    m = re.search(r'^#define %s\s+(\d+)$' % name, _read(nir, header), re.M)
    if not m:
        raise GenError('%s: no #define %s' % (header, name))
    return int(m.group(1))


def rule_tables(mesa):
    """The RuleTable of each pass of RULE_PASSES, made once per `mesa`."""
    if getattr(mesa, 'rule_tables', None) is None:
        max_vars = _search_define(mesa, 'NIR_SEARCH_MAX_VARIABLES', 'nir_search.h')
        mesa.rule_tables = [RuleTable(mesa, name, max_vars) for name, _, _ in RULE_PASSES]
    return mesa.rule_tables


def _rule_conds(mesa):
    """The expression and the variable condition names the rules use, sorted."""
    ec, vc = set(), set()
    for t in rule_tables(mesa):
        for n in t.nodes:
            if n[0] == 'expr' and n[6]:
                ec.add(n[6])
            elif n[0] == 'var' and n[3]:
                vc.add(n[3])
    return sorted(ec), sorted(vc)


def _search_op_rust(op):
    kind, name = op
    return 'SearchOp::Op(NirOp::%s)' % rust_name(name) if kind == 'op' else 'SearchOp::Conv(SearchConv::%s)' % rust_name(name)


def _float_rust(bits):
    import math
    import struct
    v = struct.unpack('<d', struct.pack('<Q', bits))[0]
    if math.isnan(v):
        if bits != 0x7ff8000000000000:
            raise GenError('a NaN constant with the bits %#x' % bits)
        return 'f64::NAN'
    if math.isinf(v):
        return 'f64::INFINITY' if v > 0 else 'f64::NEG_INFINITY'
    return repr(v)


def rule_node_rust(n):
    kind = n[0]
    if kind == 'expr':
        _, op, bits, swizzle, comm, src1c, cond, exclude, add, srcs = n
        return ('Node::Expr { op: %s, bits: %d, swizzle: %d, comm: %d, src1_const: %s, cond: %s, '
                'exclude: %d, add: %d, n: %d, srcs: [%s] }' % (
                    _search_op_rust(op), bits, swizzle, comm, 'true' if src1c else 'false',
                    'Some(ExprCond::%s)' % rust_name(cond) if cond else 'None', exclude, add, len(srcs),
                    ', '.join(str(s) for s in list(srcs) + [0] * (4 - len(srcs)))))
    if kind == 'var':
        _, var, is_const, cond, bits, swz = n
        return 'Node::Var { var: %d, is_const: %s, cond: %s, bits: %d, swizzle: &[%s] }' % (
            var, 'true' if is_const else 'false', 'Some(VarCond::%s)' % rust_name(cond) if cond else 'None',
            bits, ', '.join(str(c) for c in swz))
    if kind == 'float':
        return 'Node::Float { bits: %d, value: %s }' % (n[1], _float_rust(n[2]))
    if kind == 'int':
        return 'Node::Int { bits: %d, value: %d }' % (n[1], n[2])
    return 'Node::Bool { bits: %d, value: %s }' % (n[1], 'true' if n[2] else 'false')


def gen_rule_types(mesa):
    ec, vc = _rule_conds(mesa)
    rust_names(ec, 'expression conditions')
    rust_names(vc, 'variable conditions')
    max_vars = _search_define(mesa, 'NIR_SEARCH_MAX_VARIABLES', 'nir_search.h')
    max_comm = _search_define(mesa, 'NIR_SEARCH_MAX_COMM_OPS', 'nir_search.c')
    if max_comm != mesa.na.nir_search_max_comm_ops:
        raise GenError('nir_search.c and nir_algebraic.py give two NIR_SEARCH_MAX_COMM_OPS')
    out = header('rules.rs', RULE_SOURCES + ['and the constants of src/compiler/nir/nir_search.h and nir_search.c'],
                 RULE_COPYRIGHTS, [
                     'The types of the algebraic rule tables (rules_opt.rs, rules_late.rs,',
                     'rules_bifrost.rs, one per pass), as nir_search.h holds a pass, and',
                     'the search conditions the rules name (nir_search_helpers.h, by name).',
                 ])
    out.append('use super::opcodes::{NirOp, SearchConv};')
    out.append('')
    out.append('/// `NIR_SEARCH_MAX_VARIABLES` (nir_search.h): every `Node::Var::var` is less.')
    out.append('pub const MAX_VARIABLES: usize = %d;' % max_vars)
    out.append('/// `NIR_SEARCH_MAX_COMM_OPS` (nir_search.c): a search tries')
    out.append('/// `1 << min(comm_exprs, MAX_COMM_OPS)` source orders, and an expression')
    out.append('/// whose `comm` is this or more is never swapped.')
    out.append('pub const MAX_COMM_OPS: u8 = %d;' % max_comm)
    out.append('')
    out.append('/// The bits of `Rule::stages`: the stages on which the rule\'s condition holds.')
    out.append('pub mod stage {')
    for name, bit in STAGES:
        out.append('    pub const %s: u8 = %d;' % (name[len('MESA_SHADER_'):], bit))
    out.append('}')
    out.append('')
    out.append('/// `nir_op` or `nir_search_op`: a sized opcode, or an unsized conversion')
    out.append('/// that matches each of its sized opcodes (built at the bit size the')
    out.append('/// replacement gives).')
    out.append('#[derive(Clone, Copy, PartialEq, Eq, Debug)]')
    out.append('pub enum SearchOp {')
    out.append('    Op(NirOp),')
    out.append('    Conv(SearchConv),')
    out.append('}')
    out.append('')
    for what, enum, names, doc in (
            ('expression', 'ExprCond', ec, ['`nir_search_expression_cond`: a function of the instruction.']),
            ('variable', 'VarCond', vc, ['`nir_search_variable_cond`: a function of the instruction, the',
                                         'source, its component count and swizzle (and the fp class analysis).'])):
        out.append('/// The %s conditions the rules name (nir_search_helpers.h),' % what)
        out.extend('/// %s' % d for d in doc)
        out.append('#[derive(Clone, Copy, PartialEq, Eq, Debug)]')
        out.append('pub enum %s {' % enum)
        out.extend('    %s,' % rust_name(n) for n in names)
        out.append('}')
        out.append('')
        out.append('impl %s {' % enum)
        out.append('    /// The function\'s name in nir_search_helpers.h.')
        out.append('    pub fn name(self) -> &\'static str {')
        out.append('        match self {')
        out.extend('            %s::%s => "%s",' % (enum, rust_name(n), n) for n in names)
        out.append('        }')
        out.append('    }')
        out.append('}')
        out.append('')
    out.extend([
        '/// An automaton item (nir_algebraic.py `TreeAutomaton.Item`): an opcode',
        '/// and the items its sources match (`n` of `children`). A commutative',
        '/// item is listed under both source orders with one `id`.',
        'pub struct Item {',
        '    pub op: SearchOp,',
        '    pub n: u8,',
        '    pub children: [u16; 4],',
        '    pub id: u16,',
        '}',
        '',
        '/// A search or replace value (`nir_search_value`). `bits` > 0 is a bit',
        '/// size; 0 any size (search) or the search root\'s (replace); < 0 the',
        '/// size of variable `-bits - 1` (replace).',
        'pub enum Node {',
        '    /// `nir_search_expression`: `swizzle` -1 or the one component the use',
        '    /// reads; `comm` the commutative expression index (-1 none);',
        '    /// `src1_const` the second source is a constant; `exclude` the',
        '    /// `fp` bits an instruction must not have to match; `add` the `fp`',
        '    /// bits a replacement adds; `srcs` the first `n` are the sources.',
        '    Expr {',
        '        op: SearchOp,',
        '        bits: i8,',
        '        swizzle: i8,',
        '        comm: i8,',
        '        src1_const: bool,',
        '        cond: Option<ExprCond>,',
        '        exclude: u8,',
        '        add: u8,',
        '        n: u8,',
        '        srcs: [u16; 4],',
        '    },',
        '    /// `nir_search_variable`: `is_const` matches only a constant. In a',
        '    /// replacement, `swizzle` lists the components read (Mesa\'s array,',
        '    /// zero after the list); empty is the identity.',
        '    Var { var: u8, is_const: bool, cond: Option<VarCond>, bits: i8, swizzle: &\'static [u8] },',
        '    /// `nir_search_constant` of `nir_type_float`.',
        '    Float { bits: i8, value: f64 },',
        '    /// `nir_search_constant` of `nir_type_int`: Mesa\'s 64-bit `data.i`.',
        '    Int { bits: i8, value: i64 },',
        '    /// `nir_search_constant` of `nir_type_bool` (NIR_TRUE or NIR_FALSE).',
        '    Bool { bits: i8, value: bool },',
        '}',
        '',
        '/// A transform (`struct transform`): `xform` is its index in Mesa\'s list,',
        '/// `stages` the `stage` bits on which its condition holds.',
        'pub struct Rule {',
        '    pub xform: u16,',
        '    pub search: u16,',
        '    pub replace: u16,',
        '    pub comm_exprs: u8,',
        '    pub stages: u8,',
        '}',
        '',
        '/// One algebraic pass. `item_rules[id]` are the rules whose search root',
        '/// is item `id`, in Mesa\'s order; the rules a state tries are those of',
        '/// its items, sorted (nir_algebraic.py `process_new_states`).',
        '///',
        '/// `key_groups[key_start[k]..key_start[k + 1]]` are the groups of the',
        '/// items whose operation has search key `k` (the opcode `NirOp as',
        '/// usize`, a conversion `NirOp::COUNT + SearchConv as usize`;',
        '/// `NirOp::COUNT + 1 + SearchConv::COUNT` entries in `key_start`), one',
        '/// group for each first child, by its item number. A group is that',
        '/// child and where its items start in `key_items`, the indices in',
        '/// `items`; they end where the next group\'s start (one more entry',
        '/// closes the list). The automaton passes over a whole group when its',
        '/// instruction\'s first source is not that child. Made with the table,',
        '/// as Mesa\'s tables are.',
        'pub struct Pass {',
        '    pub name: &\'static str,',
        '    pub n_items: usize,',
        '    pub items: &\'static [Item],',
        '    pub key_start: &\'static [u16],',
        '    pub key_groups: &\'static [(u16, u16)],',
        '    pub key_items: &\'static [u16],',
        '    pub item_rules: &\'static [&\'static [u16]],',
        '    pub rules: &\'static [Rule],',
        '    pub nodes: &\'static [Node],',
        '}',
    ])
    return out


def _item_index(mesa, keys):
    """A pass's items by search key and first child (rules.rs
    `Pass::key_start`, `key_groups`, `key_items`): a key is the opcode's place in opcodes.rs's `NirOp`
    (sorted by name), or a conversion's after every opcode, in `SearchConv`'s
    order; each key's groups by first child, a group's items in the order of
    `items`."""
    ops = sorted(mesa.opcodes)
    op_key = {n: k for k, n in enumerate(ops)}
    conv_key = {c: len(ops) + k for k, (c, _) in enumerate(mesa.search_convs)}
    n_keys = len(ops) + len(mesa.search_convs)
    of_key = [[] for _ in range(n_keys)]
    for n, (op, children, _) in enumerate(keys):
        kind, name = op
        of_key[op_key[name] if kind == 'op' else conv_key[name]].append((children[0], n))
    key_start, key_groups, key_items = [0], [], []
    for items in of_key:
        last = None
        for first, n in sorted(items):
            if first != last:
                key_groups.append((first, len(key_items)))
                last = first
            key_items.append(n)
        key_start.append(len(key_groups))
    key_groups.append((0, len(key_items)))
    if len(key_items) > 0xffff:
        raise GenError('%d items do not fit the u16 index' % len(key_items))
    return key_start, key_groups, key_items


def gen_rule_pass(mesa, k):
    name, fname, static = RULE_PASSES[k]
    t = rule_tables(mesa)[k]
    lines = [rule_node_rust(n) for n in t.nodes]
    body = '\n'.join(lines)
    used = ['Item', 'Node', 'Pass', 'Rule', 'SearchOp']
    used += [u for u in ('ExprCond', 'VarCond') if u + '::' in body]
    out = header(fname, RULE_SOURCES, RULE_COPYRIGHTS, [
        'The algebraic pass %s %s (rules.rs has the' % (name, BIFROST_ONLY.get(name, 'on the Mali-G610')),
        'types): the automaton items built of REACHABLE opcodes (item 0 the',
        'wildcard, 1 a constant), the transforms whose root is one of them and',
        'whose condition holds on a stage, in Mesa\'s order, and their values.',
        '',
        'Of Mesa\'s %d transforms, %d have a condition false on both stages. Of' % (t.n_xforms, t.dropped_cond),
        'the other %d, %d are left out (an item of their search has an opcode' % (
            t.n_xforms - t.dropped_cond, t.unmatchable),
        'outside REACHABLE) and %d are here. %d of these never match either: a' % (len(t.rules), t.dead),
        'sized conversion outside REACHABLE (an item holds it as its unsized',
        'one). Their replacements may build opcodes outside REACHABLE.',
    ])
    out.append('use super::opcodes::{NirOp%s};' % (', SearchConv' if 'SearchConv::' in body or
                                                     any(op[0] == 'conv' for op, _, _ in t.keys) else ''))
    out.append('use super::rules::{%s};' % ', '.join(sorted(used)))
    out.append('')
    out.append('/// %s: %d items, %d transforms, %d nodes.' % (name, len(t.kept), len(t.rules), len(t.nodes)))
    out.append('pub static %s: Pass = Pass {' % static)
    out.append('    name: "%s",' % name)
    out.append('    n_items: %d,' % len(t.kept))
    out.append('    items: &[')
    for op, ch, i in t.keys:
        out.append('        Item { op: %s, n: %d, children: [%s], id: %d },' % (
            _search_op_rust(op), len(ch), ', '.join(str(c) for c in ch + [0] * (4 - len(ch))), i))
    out.append('    ],')
    key_start, key_groups, key_items = _item_index(mesa, t.keys)
    out.append('    key_start: &[')
    out.extend('        %s,' % ', '.join(str(v) for v in key_start[n:n + 16]) for n in range(0, len(key_start), 16))
    out.append('    ],')
    out.append('    key_groups: &[')
    out.extend('        %s,' % ', '.join('(%d, %d)' % g for g in key_groups[n:n + 8]) for n in range(0, len(key_groups), 8))
    out.append('    ],')
    out.append('    key_items: &[')
    out.extend('        %s,' % ', '.join(str(v) for v in key_items[n:n + 16]) for n in range(0, len(key_items), 16))
    out.append('    ],')
    out.append('    item_rules: &[')
    out.extend('        &[%s],' % ', '.join(str(r) for r in rs) for rs in t.item_rules)
    out.append('    ],')
    out.append('    rules: &[')
    for pt, x, s, r, stages in t.rules:
        out.append('        /* %d: %s -> %s */' % (pt, str(x.search).replace('*/', '* /'),
                                                   str(x.replace).replace('*/', '* /')))
        out.append('        Rule { xform: %d, search: %d, replace: %d, comm_exprs: %d, stages: %d },' % (
            pt, s, r, x.search.comm_exprs, stages))
    out.append('    ],')
    out.append('    nodes: &[')
    out.extend('        %s,' % ln for ln in lines)
    out.append('    ],')
    out.append('};')
    return out


def gen_rules_opt(mesa):
    return gen_rule_pass(mesa, 0)


def gen_rules_late(mesa):
    return gen_rule_pass(mesa, 1)


def gen_rules_bifrost(mesa):
    return gen_rule_pass(mesa, 2)


def gen_rules_bool_bitwise(mesa):
    return gen_rule_pass(mesa, 3)


# ---------------------------------------------------------------------------
# The constant folds (fold.rs): nir_opcodes.py's const_expr, a small subset
# of C, translated to Rust the way nir_constant_expressions.py renders it to
# C (per bit size, per component or as a whole vector, typed sources, the
# store of each destination type), with C's typing made explicit: integer
# promotions and the usual arithmetic conversions, wrapping integer
# arithmetic and masked shift counts (what x86-64 does at -O0 where C leaves
# it undefined), and every float operation, conversion and library call a
# function of fold_helpers.rs, which gives the reference build's bits (NaN
# payloads included). GL's execution mode 0 is folded in: the
# nir_is_rounding_mode_* and nir_is_denorm_* tests are false.
#
# An expression the translator cannot read or a function fold_helpers.rs
# does not have leaves that opcode at that bit size out (`eval` gives None,
# the shader is refused); FOLD_REFUSED lists each with its reason.

class FoldUnsupported(Exception):
    pass


_C_TOKEN = re.compile(r'\s*(?:(0[xX][0-9a-fA-F]+[uUlL]*|(?:\d+\.\d*|\.\d+|\d+)(?:[eE][+-]?\d+)?[fFuUlL]*)|'
                      r'([A-Za-z_]\w*)|'
                      r'(<<=|>>=|->|\+\+|--|<<|>>|<=|>=|==|!=|&&|\|\||[-+*/%&|^]=|[-+*/%&|^~!<>=?:;,.(){}\[\]]))')

# C type names of the const expressions and the template, as Rust types
# ('cv' is a nir_const_value, its raw bits)
C_TYPES = {
    'bool': 'bool', 'bool1_t': 'bool', 'bool32_t': 'bool',
    'int1_t': 'i8', 'uint1_t': 'u8', 'int8_t': 'i8', 'uint8_t': 'u8',
    'int16_t': 'i16', 'uint16_t': 'u16', 'int': 'i32', 'int32_t': 'i32',
    'unsigned': 'u32', 'uint32_t': 'u32', 'int64_t': 'i64', 'uint64_t': 'u64',
    'size_t': 'u64', 'float': 'f32', 'float16_t': 'f32', 'float32_t': 'f32',
    'double': 'f64', 'float64_t': 'f64', 'nir_const_value': 'cv',
}
_INT_BITS = {'i8': 8, 'u8': 8, 'i16': 16, 'u16': 16, 'i32': 32, 'u32': 32, 'i64': 64, 'u64': 64}
_RUST_KEYWORDS = {'ref', 'type', 'match', 'loop', 'in', 'fn', 'mod', 'move', 'box', 'use', 'where',
                  'self', 'super', 'let', 'mut', 'impl', 'trait', 'pub', 'crate', 'as', 'dyn', 'priv'}
C_CONSTANTS = {
    'INT32_MAX': ('i32', 0x7fffffff), 'INT32_MIN': ('i32', -0x80000000),
    'UINT32_MAX': ('u32', 0xffffffff), 'INT64_MAX': ('i64', 0x7fffffffffffffff),
    'UINT64_MAX': ('u64', 0xffffffffffffffff),
}

# The functions the expressions call: C name -> (Rust function in
# fold_helpers.rs, parameter types, result type). The arguments are
# converted to the parameter types as C converts them.
FOLD_HELPERS = {
    # libm (glibc, x86-64)
    'fabs': ('fabs64', ['f64'], 'f64'), 'fabsf': ('fabs32', ['f32'], 'f32'),
    'copysign': ('copysign64', ['f64', 'f64'], 'f64'), 'copysignf': ('copysign32', ['f32', 'f32'], 'f32'),
    'floor': ('floor64', ['f64'], 'f64'), 'floorf': ('floor32', ['f32'], 'f32'),
    'ceil': ('ceil64', ['f64'], 'f64'), 'ceilf': ('ceil32', ['f32'], 'f32'),
    'trunc': ('trunc64', ['f64'], 'f64'), 'truncf': ('trunc32', ['f32'], 'f32'),
    'sqrt': ('sqrt64', ['f64'], 'f64'), 'sqrtf': ('sqrt32', ['f32'], 'f32'),
    'fma': ('fma64', ['f64', 'f64', 'f64'], 'f64'), 'fmaf': ('fma32', ['f32', 'f32', 'f32'], 'f32'),
    'fmin': ('fmin64', ['f64', 'f64'], 'f64'), 'fmax': ('fmax64', ['f64', 'f64'], 'f64'),
    'ldexp': ('ldexp64', ['f64', 'i32'], 'f64'), 'ldexpf': ('ldexp32', ['f32', 'i32'], 'f32'),
    'frexp': ('frexp64', ['f64', '&i32'], 'f64'),
    'sinf': ('sinf', ['f32'], 'f32'), 'cosf': ('cosf', ['f32'], 'f32'),
    'exp2f': ('exp2f', ['f32'], 'f32'), 'log2f': ('log2f', ['f32'], 'f32'),
    'powf': ('powf', ['f32', 'f32'], 'f32'),
    # glibc's double sin, cos and pow are not ported: their callers' 64-bit
    # cases are refused (the 16- and 32-bit ones call the float functions)
    'sin': ('sin64', ['f64'], 'f64'), 'cos': ('cos64', ['f64'], 'f64'),
    'pow': ('pow64', ['f64', 'f64'], 'f64'),
    # util/
    'util_min_num': ('util_min_num', ['f64', 'f64'], 'f64'),
    'util_max_num': ('util_max_num', ['f64', 'f64'], 'f64'),
    'u_intN_min': ('u_intn_min', ['u32'], 'i64'), 'u_intN_max': ('u_intn_max', ['u32'], 'i64'),
    'u_uintN_max': ('u_uintn_max', ['u32'], 'u64'),
    'util_mask_sign_extend': ('util_mask_sign_extend', ['u64', 'u32'], 'i64'),
    '_mesa_roundevenf': ('roundeven32', ['f32'], 'f32'), '_mesa_roundeven': ('roundeven64', ['f64'], 'f64'),
    '_mesa_half_to_float': ('half_to_float', ['u16'], 'f32'),
    '_mesa_float_to_half': ('float_to_half', ['f32'], 'u16'),
    '_mesa_float_to_float16_rtne': ('float_to_half', ['f32'], 'u16'),
    '_mesa_float_to_float16_rtz': ('float_to_half_rtz', ['f32'], 'u16'),
    '_mesa_float_to_float16_ru': ('float_to_half_ru', ['f32'], 'u16'),
    '_mesa_float_to_float16_rd': ('float_to_half_rd', ['f32'], 'u16'),
    '_mesa_double_to_float16_rtne': ('double_to_half', ['f64'], 'u16'),
    '_mesa_double_to_float16_rtz': ('double_to_half_rtz', ['f64'], 'u16'),
    '_mesa_double_to_float_rtz': ('double_to_float_rtz', ['f64'], 'f32'),
    '_mesa_signed_to_signed': ('signed_to_signed', ['i32', 'u32'], 'i32'),
    '_mesa_unsigned_to_unsigned': ('unsigned_to_unsigned', ['u32', 'u32'], 'u32'),
    '_mesa_snorm_to_float': ('snorm_to_float', ['i32', 'u32'], 'f32'),
    '_mesa_unorm_to_float': ('unorm_to_float', ['u32', 'u32'], 'f32'),
    '_mesa_half_to_snorm': ('half_to_snorm', ['u16', 'u32'], 'i32'),
    '_mesa_half_to_unorm': ('half_to_unorm', ['u16', 'u32'], 'u32'),
    # nir_constant_expressions.py's template and nir.h
    'pack_snorm_1x8': ('pack_snorm_1x8', ['f32'], 'u8'), 'pack_snorm_1x16': ('pack_snorm_1x16', ['f32'], 'u16'),
    'pack_unorm_1x8': ('pack_unorm_1x8', ['f32'], 'u8'), 'pack_unorm_1x16': ('pack_unorm_1x16', ['f32'], 'u16'),
    'unpack_snorm_1x8': ('unpack_snorm_1x8', ['u8'], 'f32'),
    'unpack_snorm_1x16': ('unpack_snorm_1x16', ['u16'], 'f32'),
    'unpack_unorm_1x8': ('unpack_unorm_1x8', ['u8'], 'f32'),
    'unpack_unorm_1x16': ('unpack_unorm_1x16', ['u16'], 'f32'),
    'pack_half_1x16': ('float_to_half', ['f32'], 'u16'),
    'pack_half_1x16_rtz': ('float_to_half_rtz', ['f32'], 'u16'),
    'unpack_half_1x16': ('unpack_half_1x16', ['u16', 'bool'], 'f32'),
    '_mesa_float_to_snorm16': ('float_bits_to_snorm16', ['u32'], 'u16'),
    '_mesa_float_to_unorm16': ('float_bits_to_unorm16', ['u32'], 'u16'),
    'msad': ('msad', ['u32', 'u32', 'u32'], 'u32'),
    'nir_const_value_for_raw_uint': ('const_value_for_raw_uint', ['u64', 'u32'], 'cv'),
    'get_float_source': ('get_float_source', ['cv', 'u32', 'u32'], 'f64'),
    'handle_intermediate_float_result': ('handle_intermediate_float_result', ['f64', 'u32', 'u32'], 'f64'),
    '_mesa_bfloat16_bits_to_float': ('bfloat16_bits_to_float', ['u16'], 'f32'),
    '_mesa_float_to_bfloat16_bits_rte': ('float_to_bfloat16_bits_rte', ['f32'], 'u16'),
}
# The C library functions whose first two arguments GCC treats as
# commutative: Mesa's build passes them in GCC's canonical order
# (FoldEmitter.gcc_swaps), which decides the NaN of two NaN arguments.
FOLD_GCC_COMMUTATIVE = {'fma', 'fmaf', 'fmin', 'fmax'}
# type-generic macros of math.h: a float or double argument, an int result
FOLD_CLASSIFY = {'isnan': 'is_nan', 'isinf': 'is_inf', 'isfinite': 'is_finite', 'isnormal': 'is_normal'}
# the execution mode is 0 (GL): every float control test is false
FOLD_FALSE = {'nir_is_rounding_mode_rtz', 'nir_is_rounding_mode_rtne', 'nir_is_denorm_flush_to_zero',
              'nir_is_denorm_preserve'}


def _c_tokens(text):
    text = re.sub(r'/\*.*?\*/', ' ', text, flags=re.S)
    text = re.sub(r'//[^\n]*', '', text)
    out, pos = [], 0
    text = text.rstrip()
    while pos < len(text):
        m = _C_TOKEN.match(text, pos)
        if not m or m.end() == pos:
            raise FoldUnsupported('cannot read %r' % text[pos:pos + 20])
        num, name, op = m.groups()
        out.append(('num', num) if num else ('name', name) if name else ('op', op))
        pos = m.end()
    return out


class _CParser:
    """Statements and expressions of the C subset, as tuples."""

    def __init__(self, text):
        self.toks = _c_tokens(text)
        self.k = 0

    def peek(self, d=0):
        k = self.k + d
        return self.toks[k] if k < len(self.toks) else (None, None)

    def take(self, op=None):
        t = self.peek()
        if op is not None and t != ('op', op):
            raise FoldUnsupported('expected %r, found %r' % (op, t[1]))
        self.k += 1
        return t

    def at(self, op):
        return self.peek() == ('op', op)

    def is_type(self, d=0):
        t = self.peek(d)
        return t[0] == 'name' and (t[1] in C_TYPES or t[1] == 'const')

    def program(self):
        out = []
        while self.k < len(self.toks):
            out.append(self.statement())
        return ('block', out)

    def ctype(self):
        while self.peek() == ('name', 'const'):
            self.k += 1
        t = self.take()[1]
        if t == 'unsigned' and self.peek() == ('name', 'int'):
            self.k += 1
        return C_TYPES[t]

    def declaration(self):
        t = self.ctype()
        decls = []
        while True:
            kind, name = self.take()
            if kind != 'name':
                raise FoldUnsupported('a declaration of %r' % name)
            array = False
            if self.at('['):
                # read, refused when translated (a dead branch may hold one)
                self.k += 1
                self.expr()
                self.take(']')
                array = True
            init = None
            if self.at('=') and array:
                self.k += 1
                self.take('{')
                while not self.at('}'):
                    self.assign()
                    if self.at(','):
                        self.k += 1
                self.k += 1
            elif self.at('='):
                self.k += 1
                init = self.assign()
            decls.append((name, ('array',) if array else init))
            if not self.at(','):
                break
            self.k += 1
        return ('decl', t, decls)

    def statement(self):
        kind, val = self.peek()
        if (kind, val) == ('op', '{'):
            self.k += 1
            body = []
            while not self.at('}'):
                body.append(self.statement())
            self.k += 1
            return ('block', body)
        if (kind, val) == ('op', ';'):
            self.k += 1
            return ('block', [])
        if kind == 'name' and val == 'if':
            self.k += 1
            self.take('(')
            c = self.expr()
            self.take(')')
            a = self.statement()
            b = None
            if self.peek() == ('name', 'else'):
                self.k += 1
                b = self.statement()
            return ('if', c, a, b)
        if kind == 'name' and val == 'for':
            self.k += 1
            self.take('(')
            init = None
            if self.is_type():
                init = self.declaration()
            elif not self.at(';'):
                init = ('expr', self.expr())
            self.take(';')
            cond = None if self.at(';') else self.expr()
            self.take(';')
            step = None if self.at(')') else self.expr()
            self.take(')')
            return ('for', init, cond, step, self.statement())
        if kind == 'name' and val == 'while':
            self.k += 1
            self.take('(')
            c = self.expr()
            self.take(')')
            return ('while', c, self.statement())
        if kind == 'name' and val == 'break':
            self.k += 1
            self.take(';')
            return ('break',)
        if kind == 'name' and val in ('continue', 'return', 'goto', 'switch', 'do'):
            raise FoldUnsupported('the statement %s' % val)
        if self.is_type():
            d = self.declaration()
            self.take(';')
            return d
        e = self.expr()
        self.take(';')
        return ('expr', e)

    def expr(self):
        e = self.assign()
        if self.at(','):
            raise FoldUnsupported('the comma operator')
        return e

    def assign(self):
        lhs = self.ternary()
        t = self.peek()
        if t[0] == 'op' and t[1] in ('=', '+=', '-=', '*=', '/=', '%=', '&=', '|=', '^=', '<<=', '>>='):
            self.k += 1
            return ('assign', t[1], lhs, self.assign())
        return lhs

    def ternary(self):
        c = self.binary(0)
        if self.at('?'):
            self.k += 1
            a = self.assign()
            self.take(':')
            b = self.ternary()
            return ('cond', c, a, b)
        return c

    _LEVELS = [('||',), ('&&',), ('|',), ('^',), ('&',), ('==', '!='), ('<', '<=', '>', '>='),
               ('<<', '>>'), ('+', '-'), ('*', '/', '%')]

    def binary(self, level):
        if level == len(self._LEVELS):
            return self.unary()
        v = self.binary(level + 1)
        while self.peek()[0] == 'op' and self.peek()[1] in self._LEVELS[level]:
            op = self.take()[1]
            v = ('bin', op, v, self.binary(level + 1))
        return v

    def unary(self):
        kind, val = self.peek()
        if kind == 'op' and val in ('-', '+', '!', '~'):
            self.k += 1
            return ('un', val, self.unary())
        if kind == 'op' and val in ('++', '--'):
            self.k += 1
            return ('inc', val, self.unary())
        if kind == 'op' and val == '&':
            self.k += 1
            return ('addr', self.unary())
        if kind == 'op' and val == '(' and self.is_type(1):
            self.k += 1
            t = self.ctype()
            self.take(')')
            return ('cast', t, self.unary())
        return self.postfix()

    def postfix(self):
        e = self.primary()
        while True:
            if self.at('.'):
                self.k += 1
                e = ('member', e, self.take()[1])
            elif self.at('++') or self.at('--'):
                e = ('inc', self.take()[1], e)
            elif self.at('['):
                self.k += 1
                e = ('index', e, self.expr())
                self.take(']')
            elif self.at('->'):
                raise FoldUnsupported('a pointer')
            else:
                return e

    def primary(self):
        kind, val = self.take()
        if kind == 'num':
            return ('num', val)
        if (kind, val) == ('op', '('):
            e = self.expr()
            self.take(')')
            return e
        if kind != 'name':
            raise FoldUnsupported('unexpected %r' % val)
        if self.at('('):
            self.k += 1
            args = []
            while not self.at(')'):
                if self.is_type() and self.peek(1) == ('op', ','):
                    args.append(('type', self.ctype()))
                else:
                    args.append(self.assign())
                if self.at(','):
                    self.k += 1
            self.k += 1
            return ('call', val, args)
        return ('name', val)


def _is_int(t):
    return t in _INT_BITS


def _is_float(t):
    return t in ('f32', 'f64')


def _promote(t):
    if t in ('bool', 'cmp', 'i8', 'u8', 'i16', 'u16'):
        return 'i32'
    return t


def _common(a, b):
    """C's usual arithmetic conversions."""
    if 'f64' in (a, b):
        return 'f64'
    if 'f32' in (a, b):
        return 'f32'
    a, b = _promote(a), _promote(b)
    if a == b:
        return a
    sa, sb = a[0] == 'i', b[0] == 'i'
    ra, rb = _INT_BITS[a], _INT_BITS[b]
    if sa == sb:
        return a if ra >= rb else b
    u, s = (a, b) if not sa else (b, a)
    if _INT_BITS[u] >= _INT_BITS[s]:
        return u
    return s  # the signed type holds every value of the unsigned one


def _int_range(t):
    bits = _INT_BITS[t]
    return (-(1 << (bits - 1)), (1 << (bits - 1)) - 1) if t[0] == 'i' else (0, (1 << bits) - 1)


def _float_literal(value, t):
    import struct
    if t == 'f32':
        bits = struct.unpack('<I', struct.pack('<f', value))[0]
        if struct.unpack('<f', struct.pack('<I', bits))[0] == value and value == int(value) and abs(value) < 2 ** 24:
            return '%d.0_f32' % value
        return 'f32::from_bits(0x%08x)' % bits
    if value == int(value) and abs(value) < 2 ** 53:
        return '%d.0_f64' % value
    return 'f64::from_bits(0x%016x)' % struct.unpack('<Q', struct.pack('<d', value))[0]


class FoldEmitter:
    """One (opcode, bit size): the Rust statements of its body."""

    def __init__(self, bit_size, scalars, vectors):
        self.bit_size = bit_size
        self.scopes = [dict(scalars)]
        self.vectors = dict(vectors)
        self.lines = []
        self.depth = 3
        # the value being made is the final one of its expression (GCC's
        # operand order, `commutative_first`)
        self.final = True

    # names

    def lookup(self, name):
        for s in reversed(self.scopes):
            if name in s:
                return s[name]
        return None

    @staticmethod
    def rust_var(name):
        return name + '_' if name in _RUST_KEYWORDS else name

    def out(self, line):
        self.lines.append('    ' * self.depth + line)

    # constants known when translating (bit_size, the float controls)

    def const(self, e):
        k = e[0]
        if k == 'num':
            t, v = self.int_literal(e[1])
            return v
        if k == 'name' and e[1] == 'bit_size':
            return self.bit_size
        if k == 'call' and e[1] in FOLD_FALSE:
            return 0
        if k == 'un' and e[1] == '!':
            v = self.const(e[2])
            return None if v is None else int(not v)
        if k == 'bin' and e[1] in ('==', '!=', '<', '>', '<=', '>=', '&&', '||'):
            a, b = self.const(e[2]), self.const(e[3])
            if e[1] == '&&' and (a == 0 or b == 0):
                return 0
            if e[1] == '||' and ((a is not None and a != 0) or (b is not None and b != 0)):
                return 1
            if a is None or b is None:
                return None
            return int({'==': a == b, '!=': a != b, '<': a < b, '>': a > b, '<=': a <= b,
                        '>=': a >= b, '&&': bool(a and b), '||': bool(a or b)}[e[1]])
        return None

    @staticmethod
    def int_literal(text):
        if not text.lower().startswith('0x') and (re.search(r'[.eE]', text) or text[-1] in 'fF'):
            return None, None
        m = re.match(r'(0[xX][0-9a-fA-F]+|\d+)([uUlL]*)$', text)
        if not m:
            raise FoldUnsupported('the literal %s' % text)
        v = int(m.group(1), 16) if m.group(1)[:2] in ('0x', '0X') else int(m.group(1), 8 if m.group(1)[0] == '0' and len(m.group(1)) > 1 else 10)
        suf = m.group(2).lower()
        hexoct = m.group(1)[0] == '0' and len(m.group(1)) > 1
        if 'u' in suf:
            cands = ['u32', 'u64'] if 'l' not in suf else ['u64']
        elif 'l' in suf:
            cands = ['i64', 'u64'] if hexoct else ['i64']
        else:
            cands = ['i32', 'u32', 'i64', 'u64'] if hexoct else ['i32', 'i64']
        for c in cands:
            lo, hi = _int_range(c)
            if lo <= v <= hi:
                return c, v
        raise FoldUnsupported('the literal %s' % text)

    # conversions

    def conv(self, code, f, t):
        if f == t or (f == 'cmp' and t == 'bool'):
            return code
        if t == 'bool':
            if f in ('cmp', 'bool'):
                return code
            return '(%s != %s)' % (code, '0.0' if _is_float(f) else '0')
        if t == 'cmp':
            return self.conv(code, f, 'bool')
        if f in ('bool', 'cmp'):
            if _is_float(t):
                return '(%s as i32 as %s)' % (code, t)
            return '(%s as %s)' % (code, t)
        if _is_int(f) and _is_int(t):
            return '(%s as %s)' % (code, t)
        if _is_int(f) and _is_float(t):
            return '(%s as %s)' % (code, t)
        if _is_float(f) and _is_float(t):
            return 'h::%s_to_%s(%s)' % (f, t, code)
        if _is_float(f) and _is_int(t):
            return 'h::%s_to_%s(%s)' % (f, t, code)
        if f == 'cv' or t == 'cv':
            raise FoldUnsupported('a nir_const_value converted to %s' % t)
        raise FoldUnsupported('a conversion of %s to %s' % (f, t))

    def truth(self, e):
        code, t = self.expr(e)
        return self.conv(code, t, 'bool')

    # expressions: (Rust code, C type); 'cmp' is a C int that is 0 or 1,
    # held as a Rust bool

    def expr(self, e, emit=True):
        k = e[0]
        if k == 'num':
            t, v = self.int_literal(e[1])
            if t is None:
                text = e[1]
                ft = 'f32' if text[-1] in 'fF' else 'f64'
                return _float_literal(float(text.rstrip('fF')), ft), ft
            return ('%d_%s' % (v, t) if v >= 0 else '(%d_%s)' % (v, t)), t
        if k == 'name':
            n = e[1]
            if n == 'bit_size':
                return '%d_u32' % self.bit_size, 'u32'
            if n == 'execution_mode':
                return '0_u32', 'u32'
            if n in ('true', 'false'):
                return n, 'cmp'
            if n in C_CONSTANTS:
                t, v = C_CONSTANTS[n]
                return ('%d_%s' % (v, t) if v >= 0 else '(%d_%s)' % (v, t)), t
            t = self.lookup(n)
            if t is None:
                raise FoldUnsupported('the name %s' % n)
            return self.rust_var(n), t
        if k == 'member':
            base = e[1]
            if base[0] != 'name' or base[1] not in self.vectors:
                raise FoldUnsupported('a member of %r' % (base,))
            idx = 'xyzwefghijklmnop'.index(e[2])
            return '%s[%d]' % (self.rust_var(base[1]), idx), self.vectors[base[1]]
        if k == 'un':
            op = e[1]
            if op == '!':
                return '(!%s)' % self.truth(e[2]), 'cmp'
            code, t = self.expr(e[2], emit)
            if t.startswith('vec') or t == 'cv':
                raise FoldUnsupported('%s of a %s' % (op, t))
            if _is_float(t):
                if op == '~':
                    raise FoldUnsupported('~ of a float')
                return ('(-%s)' % code if op == '-' else code), t
            p = _promote(t)
            code = self.conv(code, t, p)
            if op == '-':
                return '%s.wrapping_neg()' % code, p
            if op == '~':
                return '(!%s)' % code, p
            return code, p
        if k == 'cast':
            code, t = self.expr(e[2], emit)
            return self.conv(code, t, e[1]), e[1]
        if k == 'bin':
            return self.binary(e[1], e[2], e[3], emit)
        if k == 'cond':
            c = self.const(e[1])
            ca, ta = self.expr(e[2], emit and c != 0)
            cb, tb = self.expr(e[3], emit and c != 1)
            if ta == tb:
                t = ta
            elif all(x in _INT_BITS or x in ('f32', 'f64', 'bool', 'cmp') for x in (ta, tb)):
                t = _common(ta, tb)
            else:
                raise FoldUnsupported('?: of %s and %s' % (ta, tb))
            if c is not None:
                return (self.conv(ca, ta, t) if c else self.conv(cb, tb, t)), t
            return 'if %s { %s } else { %s }' % (self.truth(e[1]), self.conv(ca, ta, t), self.conv(cb, tb, t)), t
        if k == 'call':
            return self.call(e[1], e[2], emit)
        if k in ('assign', 'inc'):
            raise FoldUnsupported('an assignment inside an expression')
        if k == 'index':
            raise FoldUnsupported('an array')
        raise FoldUnsupported('the expression %r' % (k,))

    def binary(self, op, a, b, emit):
        if op in ('&&', '||'):
            c = self.const(('bin', op, a, b))
            if c is not None:
                return ('true' if c else 'false'), 'cmp'
            return '(%s %s %s)' % (self.truth(a), op, self.truth(b)), 'cmp'
        # GCC -O0's operand order, which decides the NaN of two NaN operands
        # (SSE gives the first one's): see `commutative_first`
        # (a left operand is kept in a register unless the right one is a
        # memory operand; the right one is evaluated last)
        final = self.final
        self.final = self.is_mem(b)
        ca, ta = self.expr(a, emit)
        self.final = True
        cb, tb = self.expr(b, emit)
        self.final = final
        for t in (ta, tb):
            if t.startswith('vec') or t == 'cv':
                raise FoldUnsupported('%s on a %s' % (op, t))
        if op in ('<<', '>>'):
            if not (_is_int(_promote(ta)) and _is_int(_promote(tb))):
                raise FoldUnsupported('a shift of a float')
            t = _promote(ta)
            amount = self.conv(cb, tb, _promote(tb))
            return '%s.wrapping_%s(%s as u32)' % (self.conv(ca, ta, t), 'shl' if op == '<<' else 'shr', amount), t
        t = _common(ta, tb)
        x, y = self.conv(ca, ta, t), self.conv(cb, tb, t)
        if op in ('==', '!=', '<', '>', '<=', '>='):
            return '(%s %s %s)' % (x, op, y), 'cmp'
        if _is_float(t):
            if op not in ('+', '-', '*', '/'):
                raise FoldUnsupported('%s on a float' % op)
            name = {'+': 'add', '-': 'sub', '*': 'mul', '/': 'div'}[op]
            if op in ('+', '*') and not self.commutative_first(a, ta, b, tb, t, final):
                x, y = y, x
            return 'h::%s%s(%s, %s)' % (name, t[1:], x, y), t
        if op in ('&', '|', '^'):
            return '(%s %s %s)' % (x, op, y), t
        name = {'+': 'wrapping_add', '-': 'wrapping_sub', '*': 'wrapping_mul', '/': 'wrapping_div',
                '%': 'wrapping_rem'}[op]
        return '%s.%s(%s)' % (x, name, y), t

    def is_mem(self, e):
        """A scalar variable, which GCC -O0 reads as a memory operand."""
        return e[0] == 'name' and self.lookup(e[1]) in ('f32', 'f64')

    def commutative_first(self, a, ta, b, tb, t, final):
        """Is `a` the destination (first) operand of the SSE instruction GCC
        -O0 makes for the float `a + b` or `a * b`? Read from the
        disassembly of Mesa's nir_constant_expressions.c.o (evaluate_fadd,
        evaluate_flrp, evaluate_fdot*): a variable `b` of the type is a
        memory operand, so `a` is in the register; a variable `a` with a
        computed `b` is swapped to the same form; with both in registers the
        destination is the register the result goes to: the left one when
        the result is kept for a later operation or is a call's argument,
        the right one (evaluated last, in xmm0) when it is the final value or
        a right operand."""
        if self.is_mem(b) and tb == t:
            return True
        if self.is_mem(a) and ta == t:
            return False
        return not final

    def gcc_operand(self, e, t):
        """What GCC -O0 has for the argument `e` of a parameter of type `t`
        when it orders a commutative built-in's arguments: 'const' (a
        literal), 'var' (a variable of the parameter's type: a declaration
        until the SSA pass) or 'temp' (anything else: a conversion, a vector
        component, a call, an operation, each an SSA temporary)."""
        if self.is_literal(e):
            return 'const'
        if e[0] == 'cast' and e[1] == t:
            e = e[2]  # a cast to the variable's own type is no conversion
        if e[0] == 'name' and self.lookup(e[1]) == t:
            return 'var'
        return 'temp'

    def is_literal(self, e):
        """A number, signed or cast: a constant GCC folds."""
        if e[0] == 'num' or e[0] == 'name' and e[1] in C_CONSTANTS:
            return True
        if e[0] == 'un' and e[1] in ('-', '+') or e[0] == 'cast':
            return self.is_literal(e[2])
        return False

    def gcc_swaps(self, a, b, t):
        """Does Mesa's build pass the first two arguments of `fma`, `fmaf`,
        `fmin` or `fmax` swapped? GCC -O0 (the reference build, GCC 16.2.1)
        puts them in canonical order in its `lower` pass, as
        tree_swap_operands_p orders a commutative pair: a constant last,
        then an SSA temporary last, a variable before it. The temporaries of
        a call's arguments are made last argument first, so of two
        temporaries the first argument's is the later one and goes last.
        Seen in the reference build's nir_constant_expressions.c.o:
        `fma(src0, src1, src2)` of float variables at ffma 16 (two
        conversions) and `fmaf(src0.x, src1.x, acc)` at f16dot2_fadd (two
        components) are called with the factors swapped, `fmaf(src0, src1,
        src2)` and `fmaf(a, b, c)` of variables as written, and so is
        `fmin(fmax(src0, 0.0), (double)u_uintN_max(16))` swapped. Which NaN
        comes out of two NaN arguments depends on it (the C library takes
        the second argument's first): tools/mali/testdata/nir_fold_vectors.txt
        holds a pair of NaNs at each pair of sources (issue #25377)."""
        ka, kb = self.gcc_operand(a, t), self.gcc_operand(b, t)
        if kb == 'const':
            return False
        return ka in ('const', 'temp')

    def call(self, name, args, emit):
        if name in FOLD_FALSE:
            return 'false', 'cmp'
        if name in FOLD_CLASSIFY:
            if len(args) != 1:
                raise FoldUnsupported('%s with %d arguments' % (name, len(args)))
            code, t = self.expr(args[0], emit)
            if not _is_float(t):
                raise FoldUnsupported('%s of a %s' % (name, t))
            if emit and FOLD_CLASSIFY[name] not in FOLD_HELPER_FNS:
                raise FoldUnsupported('%s (fold_helpers.rs has no %s)' % (name, FOLD_CLASSIFY[name]))
            return 'h::%s(%s)' % (FOLD_CLASSIFY[name], code), 'cmp'
        if name in ('MIN2', 'MAX2'):
            return self.expr(('cond', ('bin', '<' if name == 'MIN2' else '>', args[0], args[1]),
                              args[0], args[1]), emit)
        if name == 'BITFIELD_MASK':
            b = args[0]
            return self.expr(('cond', ('bin', '==', b, ('num', '32')), ('un', '~', ('num', '0u')),
                              ('bin', '-', ('bin', '<<', ('num', '1u'), ('bin', '&', b, ('num', '31'))),
                               ('num', '1'))), emit)
        if name == 'sizeof':
            if len(args) != 1 or args[0][0] != 'name':
                raise FoldUnsupported('sizeof of an expression')
            t = self.lookup(args[0][1])
            if t not in _INT_BITS and t not in ('f32', 'f64'):
                raise FoldUnsupported('sizeof of a %s' % t)
            return '%d_u64' % ((_INT_BITS.get(t) or int(t[1:])) // 8), 'u64'
        if name in ('util_add_check_overflow', 'util_sub_check_overflow'):
            # __builtin_add_overflow_p / __builtin_sub_overflow_p
            # (HAVE___BUILTIN_*_OVERFLOW_P): does the exact sum fit the type?
            if len(args) != 3 or args[0][0] != 'type' or not _is_int(args[0][1]):
                raise FoldUnsupported('%s without an integer type' % name)
            lo, hi = _int_range(args[0][1])
            ca, ta = self.expr(args[1], emit)
            cb, tb = self.expr(args[2], emit)
            if not (_is_int(_promote(ta)) and _is_int(_promote(tb))):
                raise FoldUnsupported('%s of a float' % name)
            op = '+' if 'add' in name else '-'
            return '!(%d..=%d).contains(&(%s as i128 %s %s as i128))' % (
                lo, hi, self.conv(ca, ta, _promote(ta)), op, self.conv(cb, tb, _promote(tb))), 'cmp'
        if name not in FOLD_HELPERS:
            raise FoldUnsupported('the function %s' % name)
        fn, params, ret = FOLD_HELPERS[name]
        if emit and fn not in FOLD_HELPER_FNS:
            raise FoldUnsupported('the function %s (fold_helpers.rs has no %s)' % (name, fn))
        if len(args) != len(params):
            raise FoldUnsupported('%s with %d arguments' % (name, len(args)))
        if name in FOLD_GCC_COMMUTATIVE and self.gcc_swaps(args[0], args[1], params[0]):
            args = [args[1], args[0]] + list(args[2:])
        codes = []
        for a, p in zip(args, params):
            if p.startswith('&'):
                if a[0] != 'addr' or a[1][0] != 'name' or self.lookup(a[1][1]) != p[1:]:
                    raise FoldUnsupported('%s: the address of a %s' % (name, p[1:]))
                codes.append('&mut %s' % self.rust_var(a[1][1]))
                continue
            # an argument is made in a register and moved (GCC -O0)
            final, self.final = self.final, False
            code, t = self.expr(a, emit)
            self.final = final
            if p == 'cv' or t == 'cv':
                if t != p:
                    raise FoldUnsupported('%s: a %s for a %s' % (name, t, p))
                codes.append(code)
                continue
            codes.append(self.conv(code, t, p))
        return 'h::%s(%s)' % (fn, ', '.join(codes)), ret

    # statements

    def lvalue(self, e):
        if e[0] == 'name':
            t = self.lookup(e[1])
            if t is None or t.startswith('vec'):
                raise FoldUnsupported('an assignment to %s' % e[1])
            return self.rust_var(e[1]), t
        if e[0] == 'member':
            return self.expr(e)
        raise FoldUnsupported('an assignment to %r' % (e[0],))

    def assign(self, e):
        """An assignment (or a chain a = b = c) or ++/-- as a statement."""
        if e[0] == 'inc':
            return self.assign(('assign', '+=' if e[1] == '++' else '-=', e[2], ('num', '1')))
        op, lhs, rhs = e[1], e[2], e[3]
        code, t = self.lvalue(lhs)
        if rhs[0] == 'assign':
            self.assign(rhs)
            rhs = rhs[2]
        if op == '=':
            rc, rt = self.expr(rhs)
            if t == 'cv' or rt == 'cv':
                if t != rt:
                    raise FoldUnsupported('a %s assigned to a %s' % (rt, t))
                self.out('%s = %s;' % (code, rc))
                return
            self.out('%s = %s;' % (code, self.conv(rc, rt, t)))
            return
        vc, vt = self.binary(op[:-1], lhs, rhs, True)
        self.out('%s = %s;' % (code, self.conv(vc, vt, t)))

    def statement(self, s):
        k = s[0]
        if k == 'block':
            self.scopes.append({})
            for x in s[1]:
                self.statement(x)
            self.scopes.pop()
        elif k == 'expr':
            e = s[1]
            if e[0] in ('assign', 'inc'):
                self.assign(e)
            elif e[0] == 'call':
                code, _ = self.expr(e)
                self.out('%s;' % code)
            else:
                raise FoldUnsupported('an expression statement %r' % (e[0],))
        elif k == 'decl':
            t = s[1]
            for name, init in s[2]:
                if init == ('array',):
                    raise FoldUnsupported('an array')
                if init is None:
                    self.out('let mut %s: %s = %s;' % (self.rust_var(name), self.rust_type(t), self.zero(t)))
                else:
                    c, it = self.expr(init)
                    if t == 'cv' or it == 'cv':
                        if t != it:
                            raise FoldUnsupported('a %s initialised by a %s' % (t, it))
                    else:
                        c = self.conv(c, it, t)
                    self.out('let mut %s: %s = %s;' % (self.rust_var(name), self.rust_type(t), c))
                self.scopes[-1][name] = t
        elif k == 'if':
            c = self.const(s[1])
            if c is not None:
                if c:
                    self.statement(s[2])
                elif s[3] is not None:
                    self.statement(s[3])
                return
            self.out('if %s {' % self.truth(s[1]))
            self.nested(s[2])
            if s[3] is not None:
                self.out('} else {')
                self.nested(s[3])
            self.out('}')
        elif k in ('for', 'while'):
            if k == 'for':
                init, cond, step, body = s[1], s[2], s[3], s[4]
            else:
                init, cond, step, body = None, s[1], None, s[2]
            self.out('{')
            self.depth += 1
            self.scopes.append({})
            if init is not None:
                self.statement(init)
            self.out('while %s {' % (self.truth(cond) if cond is not None else 'true'))
            self.nested(body)
            if step is not None:
                self.depth += 1
                if step[0] not in ('assign', 'inc'):
                    raise FoldUnsupported('a for step %r' % (step[0],))
                self.assign(step)
                self.depth -= 1
            self.out('}')
            self.scopes.pop()
            self.depth -= 1
            self.out('}')
        elif k == 'break':
            self.out('break;')
        else:
            raise FoldUnsupported('the statement %r' % (k,))

    def nested(self, s):
        self.depth += 1
        self.statement(s if s[0] == 'block' else ('block', [s]))
        self.depth -= 1

    @staticmethod
    def rust_type(t):
        return 'u64' if t == 'cv' else t

    @staticmethod
    def zero(t):
        return {'bool': 'false', 'f32': '0.0', 'f64': '0.0'}.get(t, '0')


def _type_add_size(t, bit_size):
    return t if re.search(r'\d', t) else t + str(bit_size)


def _c_type_of(t):
    """A nir_constant_expressions.py type name (float32, int1, bool1, ...)
    as its C type, here the Rust one."""
    m = re.match(r'(int|uint|float|bool)(\d+)$', t)
    base, bits = m.group(1), int(m.group(2))
    if base == 'bool':
        return 'bool'
    if base == 'float':
        return 'f64' if bits == 64 else 'f32'
    if bits == 1:
        return 'i8' if base == 'int' else 'u8'
    return ('i' if base == 'int' else 'u') + str(bits)


def _load(t, raw):
    """The template's read of one source component of type t from its raw
    bits (`_src[j][k]`, get_float_source for a float)."""
    m = re.match(r'(int|uint|float|bool)(\d+)$', t)
    base, bits = m.group(1), int(m.group(2))
    if base == 'float':
        if bits == 64:
            return 'h::get_float_source_64(%s)' % raw
        return 'h::f64_to_f32(h::get_float_source_%d(%s))' % (bits, raw)
    if base == 'bool':
        return '(%s & 1 != 0)' % raw if bits == 1 else '(%s as u32 != 0)' % raw
    if bits == 1:
        return '(-((%s & 1) as i8))' % raw if base == 'int' else '((%s & 1) as u8)' % raw
    return '(%s as %s)' % (raw, _c_type_of(t))


def _store(t, val):
    """The template's store of one destination component of type t, as raw
    bits."""
    m = re.match(r'(int|uint|float|bool)(\d+)$', t)
    base, bits = m.group(1), int(m.group(2))
    if base == 'float':
        if bits == 16:
            return 'u64::from(h::float_to_half(%s))' % val
        return 'u64::from(%s.to_bits())' % val
    if base == 'bool':
        return 'u64::from(%s)' % val if bits == 1 else 'u64::from((%s as i32).wrapping_neg() as u32)' % val
    if bits == 1:
        return 'u64::from(%s & 1 != 0)' % val
    return 'u64::from(%s as u%d)' % (val, bits)


def fold_op_bit_sizes(op):
    """nir_constant_expressions.py op_bit_sizes, None when every type is
    sized (the generated code then gets 32, nir_try_constant_fold_alu's
    default)."""
    na = sys.modules['nir_opcodes']
    sizes = None
    for t in [op.output_type] + list(op.input_types):
        if not na.type_has_size(t):
            s = set(na.type_sizes(t))
            sizes = s if sizes is None else sizes & s
    return sorted(sizes) if sizes is not None else None


def fold_case(op, bit_size):
    """The Rust body of evaluate_<op> for one bit size (the template's
    evaluate_op), or FoldUnsupported."""
    output_type = _type_add_size(op.output_type, bit_size)
    input_types = [_type_add_size(t, bit_size) for t in op.input_types]
    scalars, vectors = {}, {}
    for j, t in enumerate(input_types):
        if op.input_sizes[j]:
            vectors['src%d' % j] = _c_type_of(t)
        else:
            scalars['src%d' % j] = _c_type_of(t)
    ot = _c_type_of(output_type)
    expr = op.render(output_type + '_t')
    writes_dst = 'dst' in op.const_expr
    if op.output_size:
        vectors['dst'] = ot
    else:
        scalars['dst'] = ot
    scalars['poison'] = 'bool'
    em = FoldEmitter(bit_size, scalars, vectors)
    for j, t in enumerate(input_types):
        if op.input_sizes[j]:
            # the template's struct: 16 members, those past the size 0
            ct = _c_type_of(t)
            vals = [_load(t, '_src[%d][%d]' % (j, k)) for k in range(op.input_sizes[j])]
            vals += [FoldEmitter.zero(ct)] * (16 - len(vals))
            em.out('let src%d: [%s; 16] = [%s];' % (j, ct, ', '.join(vals)))
    if op.output_size == 0:
        em.out('for _i in 0..num_components {')
        em.depth += 1
        em.out('let mut poison = false;')
        for j, t in enumerate(input_types):
            if not op.input_sizes[j]:
                em.out('let src%d: %s = %s;' % (j, _c_type_of(t), _load(t, '_src[%d][_i]' % j)))
        em.out('let mut dst: %s = %s;' % (ot, em.zero(ot)))
        if writes_dst:
            em.statement(_CParser(expr).program())
        else:
            em.statement(('expr', ('assign', '=', ('name', 'dst'), _CParser(expr).expr())))
        em.out('_dst[_i] = %s;' % _store(output_type, 'dst'))
        em.out('if poison {')
        em.out('    poison_mask |= 1 << _i;')
        em.out('}')
        em.depth -= 1
        em.out('}')
    else:
        em.out('let mut dst: [%s; 16] = [%s; 16];' % (ot, em.zero(ot)))
        em.out('let mut poison = false;')
        if writes_dst:
            em.statement(_CParser(expr).program())
        else:
            e = _CParser(expr).expr()
            for f in 'wzyx':
                e = ('assign', '=', ('member', ('name', 'dst'), f), e)
            em.statement(('expr', e))
        for k in range(op.output_size):
            em.out('_dst[%d] = %s;' % (k, _store(output_type, 'dst[%d]' % k)))
    return em.lines


# The functions fold_helpers.rs defines (read from the file, so a call of a
# function it lacks is a refusal, not a build failure).
FOLD_HELPERS_FILE = os.path.join(HERE, '..', '..', 'src', 'shaderc', 'online', 'nir', 'fold_helpers.rs')
FOLD_HELPER_FNS = set()


def _fold_helper_fns():
    if not FOLD_HELPER_FNS:
        FOLD_HELPER_FNS.update(re.findall(r'^pub\(super\) fn (\w+)', _read(FOLD_HELPERS_FILE), re.M))
    return FOLD_HELPER_FNS


def gen_folds(mesa):
    _fold_helper_fns()
    names = sorted(mesa.opcodes)
    rn = rust_names(names, 'opcodes')
    out = header('fold.rs', [
        'src/compiler/nir/nir_opcodes.py (the const_expr of each opcode), rendered',
        'as src/compiler/nir/nir_constant_expressions.py renders them in C',
    ], ['2014 Connor Abbott', '2014 Intel Corporation'], [
        'The constant folds: `eval` is Mesa\'s `nir_eval_const_opcode` with the',
        'float controls of a GL shader (execution mode 0). Each opcode\'s C',
        'expression is translated per bit size with C\'s types made explicit;',
        'the float operations, conversions and library calls are the functions',
        'of fold_helpers.rs, which give the bits of Mesa\'s x86-64 build.',
        '`REFUSED` lists what the translator left out: there `eval` gives None.',
    ])
    out.insert(out.index('#![cfg_attr(rustfmt, rustfmt_skip)]') + 1,
               '#![allow(unused_mut, unused_variables, unused_assignments, unused_parens, unreachable_code, non_snake_case, '
               'clippy::all)]')
    out.append('use super::fold_helpers as h;')
    out.append('use super::opcodes::NirOp;')
    out.append('')
    refused = []
    bodies = []
    for n in names:
        op = mesa.opcodes[n]
        sizes = fold_op_bit_sizes(op)
        fixed = sizes is None
        arms = []
        for bs in (sizes or [32]):
            try:
                arms.append((bs, fold_case(op, bs)))
            except FoldUnsupported as e:
                refused.append((n, bs, str(e)))
        if not arms:
            continue
        bodies.append((n, fixed, arms))
    out.append('/// `nir_eval_const_opcode`: the `num_components` components of `op` at')
    out.append('/// `bit_size` from the sources\' raw bits (`_src[j][k]`, as')
    out.append('/// `nir_const_value`: the value in the low bits, a 1-bit value 0 or 1)')
    out.append('/// into `_dst`; the poison mask. `bit_size` is the one')
    out.append('/// `nir_try_constant_fold_alu` passes (an opcode whose types are all sized')
    out.append('/// ignores it). None: `op` at `bit_size` is not translated (`REFUSED`).')
    out.append('pub fn eval(op: NirOp, num_components: usize, bit_size: u32, _src: &[[u64; 16]], _dst: &mut [u64; 16]) -> Option<u16> {')
    out.append('    match op {')
    for n, _, _ in bodies:
        out.append('        NirOp::%s => %s(num_components, bit_size, _src, _dst),' % (rn[n], 'evaluate_' + n))
    out.append('        _ => None,')
    out.append('    }')
    out.append('}')
    for n, fixed, arms in bodies:
        out.append('')
        out.append('fn evaluate_%s(num_components: usize, bit_size: u32, _src: &[[u64; 16]], _dst: &mut [u64; 16]) -> Option<u16> {' % n)
        out.append('    let mut poison_mask = 0u16;')
        if fixed:
            out.append('    {')
            out.extend(arms[0][1])
            out.append('    }')
        else:
            out.append('    match bit_size {')
            for bs, lines in arms:
                out.append('        %d => {' % bs)
                out.extend(lines)
                out.append('        }')
            out.append('        _ => return None,')
            out.append('    }')
        out.append('    Some(poison_mask)')
        out.append('}')
    out.append('')
    out.append('/// The opcodes and bit sizes `eval` refuses, with the translator\'s reason.')
    out.append('pub static REFUSED: [(NirOp, u32, &str); %d] = [' % len(refused))
    for n, bs, why in refused:
        out.append('    (NirOp::%s, %d, "%s"),' % (rn[n], bs, why.replace('\\', '\\\\').replace('"', '\\"')))
    out.append('];')
    return out


# One entry per generated file: its name in snir/ and the function that
# makes its lines.
OUTPUTS = [
    ('opcodes.rs', gen_opcodes),
    ('intrinsics.rs', gen_intrinsics),
    ('rules.rs', gen_rule_types),
    ('rules_opt.rs', gen_rules_opt),
    ('rules_late.rs', gen_rules_late),
    ('rules_bifrost.rs', gen_rules_bifrost),
    ('rules_bool_bitwise.rs', gen_rules_bool_bitwise),
    ('fold.rs', gen_folds),
]


def summary(mesa):
    """One line per pass: transforms, distinct condition strings and how
    many of them the evaluator decides (all, or the generation failed)."""
    lines = ['gen_nir_tables: %d opcodes, %d reachable from tools/mali/snir_ops.txt' % (
        len(mesa.opcodes), len(mesa.reachable))]
    for name, p in mesa.passes:
        conds = sorted(set(x.condition for x in p.xforms))
        on = sum(1 for x in p.xforms if mesa.cond.mask(x.condition))
        lines.append('gen_nir_tables: %s: %d transforms, %d condition strings decided, %d transforms enabled' % (
            name, len(p.xforms), len(conds), on))
    return lines


def main(argv):
    global GPU_ARCH, OPTIONS_TABLE
    if len(argv) == 6 and argv[4] == '--arch' and argv[5].isdigit() and int(argv[5]) in OPTIONS_TABLES:
        GPU_ARCH = int(argv[5])
        OPTIONS_TABLE = OPTIONS_TABLES[GPU_ARCH]
        argv = argv[:4]
    if len(argv) != 4 or argv[2] != '--out':
        print(__doc__, file=sys.stderr)
        return 2
    try:
        mesa = Mesa(argv[1])
        files = [(name, '\n'.join(fn(mesa)).rstrip('\n') + '\n') for name, fn in OUTPUTS]
        lines = summary(mesa)
    except GenError as e:
        print('gen_nir_tables: %s' % e, file=sys.stderr)
        return 1
    os.makedirs(argv[3], exist_ok=True)
    for name, text in files:
        with open(os.path.join(argv[3], name), 'w') as f:
            f.write(text)
    print('\n'.join(lines))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
