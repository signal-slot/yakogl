#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Compile YakoGL's shader corpus (tools/shaders) for the Broadcom V3D 4.2 with
v3d_shc, one GL PROGRAM (a vertex shader and a fragment shader) at a time.

v3d_shc compiles the FS, then the VS keyed by the FS's inputs, then the CS (the
same VS for binning), so a stage is not a unit here; a pair is. The SPIR-V is
made exactly as tools/vivante/glsl2vivante.py makes it: this script imports its
translate_es100_gl / translate_es300_gl / translate_450_gl and es100's stage_of
and es_version, and runs `glslangValidator -G`.

Pairing rule. A fragment shader gets its REAL partners when the tree records
any, and only then the fallback:

  1. gl_test programs. Every program gl_test.c links, read out of its text
     one link call at a time (LinkSites): link_program(VS, FS), and
     glLinkProgram(prog) through the shaders attached to `prog`. Each half is
     followed to every source it can be there: a gl_test_*_vs_src / *_fs_src
     symbol, `p ? a : b`, a variable, an array, a table of structs, a
     parameter at its call sites. Symbols map to files through ENTRIES in
     driver/tools/pvrlab/gen_gl_test_shaders.py, and each program also gets its
     GL_TEST_ES100 form through that file's ES100_TWINS (the ES 1.00 header
     swaps the sources and keeps the symbols, so the same call links the twins).
     A half that is GLSL of gl_test.c's own, a buffer the case fills while it
     runs (`static char src[2048]`) or a string constant, is no tools/shaders
     file, so the site names no program. It is classified from the text
     ("half built at run time", "half inline GLSL"), printed and recorded in
     --json. A site with a half the reader cannot follow fails the run,
     whatever the other sites of the same function are; it is never dropped.
  2. The file-name convention of the directories that document one:
     `<name>.vert` + `<name>.frag`, and `<name>.batchable.vert` + `<name>.frag`
     (internal/clear.* and internal/fbload.*, which the backends draw with,
     follow it too). Applied in every directory.
  3. Fallback, only for an FS that neither rule pairs: every VS in the FS's
     own directory and in the top level whose output names cover all of the
     FS's user varying inputs (v3d_shc links varyings by name, built-ins
     excluded, so this is the rule the tool itself applies). The names are
     read from the translated text; for every source glslang accepts they are
     checked against the SPIR-V (spirv-dis), and a disagreement fails the run.

An FS with no partner under any rule is listed by name and is neither a pass
nor a fail. A VS that ends up in no pair is listed the same way. A pair that
includes a source in shaders/known-uncompilable.txt is compiled like any other
and marked as such.

Usage: glsl2v3d.py [--jobs N] [--json results.json] [--keep DIR]
"""
import argparse
import ast
import collections
import concurrent.futures
import functools
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
SHADERS = os.path.join(REPO, "tools", "shaders")
GL_TEST_C = os.path.join(REPO, "driver", "tools", "pvrlab", "gl_test.c")
GEN_GL_TEST = os.path.join(REPO, "driver", "tools", "pvrlab", "gen_gl_test_shaders.py")
KNOWN_BAD = os.path.join(SHADERS, "known-uncompilable.txt")

sys.path.insert(0, os.path.join(REPO, "tools", "vivante"))
import glsl2vivante as gv  # noqa: E402
from glsl2vivante import u  # noqa: E402  (es100: stage_of, es_version)

def _find_v3d_shc():
    """$V3D_SHC, else the first of the known build places that exists: the
    pvr-lab tree, or the deps cache's Mesa tree (the tree tools/v3d/README.md
    builds it in on a connected worker, $CONNECTED_DEPS_DIR/mesa-pan/...)."""
    if os.environ.get("V3D_SHC"):
        return os.environ["V3D_SHC"]
    rel = "mesa-26.2.1/build-v3d/src/broadcom/v3d_shc"
    places = [os.path.expanduser("~/pvr-lab/mesa-build/" + rel)]
    if os.environ.get("CONNECTED_DEPS_DIR"):
        places.append(os.path.join(os.environ["CONNECTED_DEPS_DIR"], "mesa-pan", rel))
    for p in places:
        if os.path.isfile(p):
            return p
    return places[0]


V3D_SHC = _find_v3d_shc()
GLSLANG = gv.GLSLANG
SPIRV_DIS = os.environ.get("SPIRV_DIS", "spirv-dis")
STAGES = ("fs", "vs", "cs")

# The known positive: this pair must be formed and must compile to exactly
# these instruction counts, or nothing else this script prints is believed.
KNOWN_POSITIVE = ("color_uv.vert", "color_uv.frag")
KNOWN_POSITIVE_COUNTS = {"fs": 12, "vs": 31, "cs": 22}  # for --device 42 only

# Extra v3d_shc arguments for the chosen device (--device 71 --rev N ...); empty
# for 4.2, so a 4.2 run is exactly what it was before the flag existed.
SHC_FLAGS = []


# --------------------------------------------------------------------------
# The corpus
# --------------------------------------------------------------------------

def corpus():
    """Every .vert/.frag under tools/shaders, as paths relative to it."""
    out = []
    for d, _, fs in os.walk(SHADERS):
        for f in fs:
            if f.endswith((".vert", ".frag")):
                out.append(os.path.relpath(os.path.join(d, f), SHADERS))
    return sorted(out)


def known_bad():
    out = set()
    for line in open(KNOWN_BAD):
        line = line.strip()
        if line and not line.startswith("#"):
            out.add(line)
    return out


# --------------------------------------------------------------------------
# Rule 1: gl_test programs
# --------------------------------------------------------------------------

SYM = r"gl_test_(?:\w+_)?[vf]s_src"


def gen_gl_test_tables():
    """ENTRIES and ES100_TWINS from gen_gl_test_shaders.py, read with ast
    (importing it would regenerate the headers)."""
    tree = ast.parse(open(GEN_GL_TEST).read())
    found = {}
    for node in tree.body:
        if isinstance(node, ast.Assign) and len(node.targets) == 1 \
                and isinstance(node.targets[0], ast.Name) \
                and node.targets[0].id in ("ENTRIES", "ES100_TWINS"):
            found[node.targets[0].id] = ast.literal_eval(node.value)
    sym2file = {e[0]: e[1] for e in found["ENTRIES"]}
    return sym2file, found["ES100_TWINS"]


def c_functions(text):
    """(name, params, body) for each top-level C function: a chunk ending at a
    '}' in column 0, named by the last `name(...)` line in column 0 before a
    '{' in column 0."""
    out = []
    for chunk in re.split(r"(?<=\n\})\n", text):
        m = None
        for m in re.finditer(r"^(?:static\s+)?[A-Za-z_][\w \t\*]*?\b(\w+)\s*\(([^;{]*?)\)\s*\n\{",
                             chunk, re.M):
            pass
        if m:
            out.append((m.group(1), m.group(2), chunk[m.start():]))
    return out


def c_code(text):
    """C text with its comments blanked and the contents of its string and
    character literals replaced, so that a bracket, a comma or a call in one
    of them is not read as code. Newlines stay."""
    def blank(m):
        s = m.group(0)
        if s[0] == "/":
            return " " + "\n" * s.count("\n")
        return s[0] + re.sub(r"[^\n]", "x", s[1:-1]) + s[-1]
    return re.sub(r"/\*.*?\*/|//[^\n]*|\"(?:\\.|[^\"\\])*\"|'(?:\\.|[^'\\\n])+'", blank, text, flags=re.S)


def balanced(text, at):
    """The text between the bracket at `at` and the one that closes it."""
    depth = 0
    for i in range(at, len(text)):
        depth += (text[i] in "([{") - (text[i] in ")]}")
        if not depth:
            return text[at + 1:i]
    return text[at + 1:]


def pieces(text, sep):
    """(position, piece) of `text` between the separators that are in no bracket."""
    out, depth, start = [], 0, 0
    for m in re.finditer(r"[][(){}]|" + re.escape(sep), text):
        c = m.group(0)
        if c == sep:
            if not depth:
                out.append((start, text[start:m.start()]))
                start = m.end()
        else:
            depth += 1 if c in "([{" else -1
    return out + [(start, text[start:])]


def split_top(text, sep=","):
    """`text` split at the separators that are in no bracket, stripped; an
    empty last piece (a trailing comma, no arguments) is left out."""
    out = [p.strip() for _, p in pieces(text, sep)]
    return out if out[-1] else out[:-1]


def call_sites(body, name):
    """(position, arguments) of each call of `name` (a pattern) in `body`."""
    return [(m.start(), split_top(balanced(body, m.end() - 1)))
            for m in re.finditer(r"\b(?:%s)\s*\(" % name, body)]


def ternary(expr):
    """(condition, a, b) of `condition ? a : b`, else None."""
    q = split_top(expr, "?")
    if len(q) < 2:
        return None
    rest = expr[expr.index("?", len(q[0])) + 1:]
    depth = 0
    for i, c in enumerate(rest):
        depth += (c in "([{?") - (c in ")]}")
        if c == ":":
            if not depth:
                return q[0], rest[:i].strip(), rest[i + 1:].strip()
            depth -= 1
    return None


RUN_TIME, INLINE, UNREAD = "half built at run time", "half inline GLSL", "not read"

# One value a half of a program can have. `kind` is "sym" (`name` is a
# gl_test_*_src symbol), RUN_TIME, INLINE or UNREAD; `via` is the function
# whose table of structs the value came from through a parameter, if any.
Source = collections.namedtuple("Source", "kind name via")

# A function: its name, its parameter list, its body, and the same body with
# the preprocessor lines blanked (`code`; the positions are the same).
Func = collections.namedtuple("Func", "name params body code")

# A declarator: where its name is, the text of its type, its `*`s and
# qualifiers, its `[...]`s, its initializer (None without one).
Decl = collections.namedtuple("Decl", "pos type stars dims init")

NO_TYPE = {"return", "goto", "else", "case", "do", "if", "for", "while", "switch", "typedef", "sizeof"}


def blank(text):
    return re.sub(r"[^\n]", " ", text)


def no_directives(text):
    return re.sub(r"^[ \t]*#(?:[^\n]*\\\n)*[^\n]*", lambda m: blank(m.group(0)), text, flags=re.M)


@functools.lru_cache(maxsize=None)
def in_scope(code, at):
    """code[:at] as seen from `at`: each block closed before it is blanked,
    and the brace that opens a block `at` is in reads as `;`, so that the
    declarations left are those in force. The braces of initializers and
    structs are no blocks and stay."""
    out, stack = list(code[:at]), []
    for m in re.finditer(r"[{}]", code[:at]):
        i = m.start()
        if m.group(0) == "{":
            head = code[max(0, i - 200):i].rstrip()
            block = not (stack and not stack[-1][1]) and not re.search(r"(?:[=,(]|\bstruct(?:\s+\w+)?)$", head)
            stack.append((i, block))
            if block:
                out[i] = ";"
        elif stack:
            start, block = stack.pop()
            if block:
                out[start:i + 1] = ";" + blank(code[start + 1:i]) + ";"
    return "".join(out)


@functools.lru_cache(maxsize=None)
def declarations(code, at):
    """{name: Decl} of the variables declared in force at `at`, innermost."""
    out, text = {}, in_scope(code, at)
    for start, stmt in pieces(text, ";"):
        m = re.match(r"(?:\s*(?:case\b[^:]*|\w+)\s*:)*\s*((?:(?:static|const|volatile|unsigned|signed)\s+)*)"
                     r"(struct\b\s*\w*\s*(?=\{)|struct\s+\w+|[A-Za-z_]\w*)", stmt)
        if not m or m.group(2) in NO_TYPE:
            continue
        end = m.end()
        if stmt[end:end + 1] == "{":
            end += len(balanced(stmt, end)) + 2
        if not re.match(r"[\s*]|$", stmt[end:]):
            continue
        for at_piece, piece in pieces(stmt[end:], ","):
            d = re.fullmatch(r"((?:\*|const\b|\s)*)(\w+)\s*((?:\[[^\]]*\]\s*)*)(?:=(?!=)(.*))?", piece, re.S)
            if d:
                out[d.group(2)] = Decl(start + end + at_piece + d.start(2), m.group(1) + stmt[m.start(2):end],
                                       d.group(1), d.group(3).strip(),
                                       None if d.group(4) is None else d.group(4).strip())
    return out


def after_statement(code, i):
    """The position after the statement that starts at `i`."""
    i += len(code[i:]) - len(code[i:].lstrip())
    if code[i:i + 1] == "{":
        return i + len(balanced(code, i)) + 2
    m = re.compile(r"(if|for|while|switch)\s*\(|(do)\b").match(code, i)
    if m and m.group(1):
        end = after_statement(code, m.end() + len(balanced(code, m.end() - 1)) + 1)
        other = re.compile(r"\s*else\b").match(code, end) if m.group(1) == "if" else None
        return after_statement(code, other.end()) if other else end
    if m:
        i = after_statement(code, m.end())
    depth = 0
    for j in range(i, len(code)):
        depth += (code[j] in "([{") - (code[j] in ")]}")
        if depth < 0 or (code[j] == ";" and not depth):
            return j + 1
    return len(code)


@functools.lru_cache(maxsize=None)
def loops(code):
    """(start, end) of each loop, one a `goto` back makes included."""
    out = [(m.start(), after_statement(code, m.start())) for m in re.finditer(r"\b(?:for|while|do)\b", code)]
    for g in re.finditer(r"\bgoto\s+(\w+)", code):
        out += [(m.start(), g.end()) for m in re.finditer(r"(?<![\w?])%s\s*:" % g.group(1), code[:g.start()])]
    return out


def loop_end(code, since, at):
    """The end of the outermost loop that starts after `since` and holds `at`."""
    return max([e for s, e in loops(code) if since <= s < at < e] or [at])


def always_runs(func, pos, at):
    """Whether the assignment at `pos` runs each time before `at` is reached
    from above it: a statement of its own in a block that holds `at`, with no
    label and no end of an #if branch between."""
    code = func.code
    i, depth = pos - 1, 0
    while i >= 0 and not (code[i] in ";{}" and not depth):
        depth += (code[i] in ")]") - (code[i] in "([")
        if depth < 0:
            return False
        i -= 1
    if re.search(r"\b(?:if|else|for|while|do|switch|case|default)\b|\?|&&|\|\|", code[i + 1:pos]):
        return False
    depth = 0
    for c in code[pos:at]:
        depth += (c == "{") - (c == "}")
        if depth < 0:
            return False
    gotos = set(re.findall(r"\bgoto\s+(\w+)", code))
    if any(m.group(1) in gotos | {"default"} or m.group(1).startswith("case")
           for m in re.finditer(r"\b(case\b[^:;]*|\w+)\s*:", code[pos:at])):
        return False
    return not in_other_branch(func, pos, at)


def in_other_branch(func, pos, at):
    """Whether an #if branch `pos` is in ends before `at`."""
    depth = 0
    for m in re.finditer(r"^[ \t]*#[ \t]*(if|else|elif|endif)", func.body[pos:at], re.M):
        if m.group(1) != "if" and not depth:
            return True
        depth += (m.group(1) == "if") - (m.group(1) == "endif")
    return False


class LinkSites:
    """Reads the programs of gl_test.c's text link site by link site: each
    half of a site is followed to every value it can have. What cannot be
    followed is UNREAD, and it is UNREAD at that site only and at that site
    always: nothing else in the function speaks for it, and neither do the
    values of the same half that can be followed."""

    def __init__(self, text):
        self.code = c_code(text)
        self.plain = no_directives(self.code)
        # the heading is no call of the function, so a body starts at its brace
        bodies = [(n, p, b[b.index("\n{"):]) for n, p, b in c_functions(self.code)]
        self.funcs = [Func(n, p, b, no_directives(b)) for n, p, b in bodies]
        self.file = Func("", "", self.code, self.plain)

    def sites(self, func):
        """[(how, [(vs Source, fs Source)])], one entry per link call."""
        out = []
        for pos, args in call_sites(func.code, "link_program|glLinkProgram"):
            if func.code.startswith("link_program", pos):
                halves = [((args[0], pos), (args[1], pos))] if len(args) == 2 else []
            else:
                halves = self.attached(func, args[0], pos) if len(args) == 1 else []
            how = "gl_test.c %s (by variable)" % func.name
            if len(args) == 2 and all(re.fullmatch(SYM, a) for a in args):
                how = "gl_test.c %s" % func.name
            elif halves and all(self.same_entry(v, f) for (v, _), (f, _) in halves):
                how = "gl_test.c %s (a table of programs)" % func.name
            unread = Source(UNREAD, ", ".join(args), None)
            out.append((how, [p for v, f in halves for p in self.programs(v, f, func)]
                        or [(unread, unread)]))
        return out

    @staticmethod
    def same_entry(vs, fs):
        """The table entry both halves are fields of (progs[p].vs, progs[p].fs),
        as (entry, vs field, fs field), else None."""
        v, f = (re.fullmatch(r"(\w+(?:\[[^\]]*\])?)\s*(?:->|\.)\s*(\w+)", x) for x in (vs, fs))
        return (v.group(1), v.group(2), f.group(2)) if v and f and v.group(1) == f.group(1) else None

    @staticmethod
    def params(func):
        return [(re.findall(r"\w+", re.sub(r"\[[^\]]*\]", "", p)) or [""])[-1] for p in split_top(func.params)]

    def assigned(self, lvalue, func, at):
        """(values, rest): (position, value) of each assignment to `lvalue`
        that can be the one in force at `at`, and what else can be: None
        (nothing: one of the assignments always runs before `at`, or the
        variable holds nothing before them), "param" (the value the caller
        gave) or "unknown"."""
        code = func.code
        var = re.match(r"\w*", lvalue).group(0)
        own = declarations(code, at).get(var)
        plain = lvalue == var

        def same(pos):
            mine = declarations(code, pos).get(var)
            return (mine and mine.pos) == (own and own.pos)

        found = []
        for m in re.finditer(r"(?<![\w.>\]])%s\s*([-+]?=)(?!=)\s*" % re.escape(lvalue), code):
            if same(m.end()):
                value = (split_top(code[m.end():after_statement(code, m.end()) - 1] + ",") or [""])[0]
                found.append((m.start(), value if m.group(1) == "=" else "%s %s" % (m.group(0), value)))
        if own and plain and re.search(r"\bstatic\b", own.type):    # holds what the last call left
            return found, None if found else "unknown"
        out, since, certain = [], own.pos if own else 0, False
        for pos, value in reversed([f for f in found if f[0] < at]):
            out.insert(0, (pos, value))
            if always_runs(func, pos, at):
                since, certain = pos, True
                break
        end = loop_end(code, since, at)
        out += [f for f in found if at < f[0] < end]
        if not plain:
            # an element or a field: nothing else may move it in between
            words = "|".join(set(re.findall(r"[A-Za-z_]\w*", lvalue)))
            moved = [m for m in re.finditer(r"(?<![\w.>])(?:(?:\+\+|--)\s*(?:%s)\b|(?:%s)\b(?:\s*\[[^\]]*\])*"
                                            r"\s*(?:\+\+|--|[-+]?=(?!=)))" % (words, words), code)
                     if since < m.start() < end and m.start() not in [p for p, _ in found]]
            return out, None if certain and not moved else "unknown"
        if not own and var not in self.params(func):    # the file's: another function may set it
            inside = [f for f in self.funcs if f.code != code and var not in self.params(f)
                      and any(var not in declarations(f.code, m.start()) for m in self.sets(var, f.code))]
            return out, None if certain and not inside else "unknown"
        if certain:
            return out, None
        if not own:
            return out, "param"
        return out, None if out and own.init is None else "unknown"

    @staticmethod
    def sets(var, code):
        return re.finditer(r"(?<![\w.>])%s\s*[-+]?=(?!=)" % var, code)

    def attached(self, func, prog, at):
        """[((vs expression, position), (fs expression, position))] of glLinkProgram(prog),
        which names no source: the shaders attached to `prog` since it was
        created. Empty when one of them cannot be followed."""
        code = func.code
        made, rest = self.assigned(prog, func, at)
        if len(made) != 1 or rest:
            return []
        since, value = made[0]
        # a shader attached or given its source after `at` counts when a loop
        # comes back to `at` with the program still there
        end = loop_end(code, since, at)
        attach = [(p, a) for p, a in call_sites(code, "glAttachShader") if since < p < end and a[:1] == [prog]]
        if any(since < p < end and a[:1] == [prog] for p, a in call_sites(code, "glDetachShader")):
            return []
        linked = call_sites(value, "link_program")
        if linked:                                  # linked again
            whole = re.fullmatch(r"link_program\s*\((.*)\)", value, re.S)
            if attach or len(linked[0][1]) != 2 or not whole or split_top(whole.group(1)) != linked[0][1]:
                return []
            return [tuple((x, since) for x in linked[0][1])]
        if not re.fullmatch(r"glCreateProgram\s*\(\s*\)", value):
            return []
        found = {"VERTEX": [], "FRAGMENT": []}
        for pos, a in attach:
            shaders, rest = self.assigned(a[1], func, pos) if len(a) == 2 else ([], "unknown")
            if not shaders or rest:
                return []
            for where, value in shaders:
                m = re.fullmatch(r"(compile|glCreateShader)\s*\(\s*GL_(VERTEX|FRAGMENT)_SHADER\s*(?:,(.*))?\)",
                                 value, re.S)
                if not m:
                    return []
                given = [(p, s) for p, s in call_sites(code, "glShaderSource")
                         if where < p < max(end, loop_end(code, where, at)) and s[:1] == [a[1]]]
                if any(len(s) != 4 or s[1] != "1" or not re.fullmatch(r"&\s*\w+", s[2]) for _, s in given):
                    return []
                if m.group(1) == "compile":
                    given.append((where, [None, None, m.group(3) or ""]))
                if not given:
                    return []
                found[m.group(2)] += [(s[2].strip().lstrip("& "), p) for p, s in given]
        return [(v, f) for v in found["VERTEX"] for f in found["FRAGMENT"]]

    def programs(self, vertex, fragment, func, depth=0):
        """[(vs Source, fs Source)] of a pair of halves, each an (expression,
        position). Halves that choose by the same condition or the same table
        entry choose together."""
        (vs, vat), (fs, fat) = vertex, fragment
        v, f = ternary(vs), ternary(fs)
        if v and f and v[0] == f[0] and vat == fat:
            return [p for i in (1, 2)
                    for p in self.programs((v[i], vat), (f[i], fat), func, depth)]
        entry = self.same_entry(vs, fs)
        if entry and vat == fat:
            rows = self.table(entry[0], entry[1:], func, vat, depth)
            if rows:
                return [p for row in rows
                        for p in self.programs((row.value(entry[1]), row.at), (row.value(entry[2]), row.at),
                                               row.func, depth + 1)]
        side = {"vs": self.read(vs, func, vat, depth), "fs": self.read(fs, func, fat, depth)}
        for k, found in side.items():
            side[k] = [s if s.kind != "sym" or s.name.endswith("_%s_src" % k)
                       else Source(UNREAD, s.name, None) for s in found]
        return [(a, b) for a in side["vs"] for b in side["fs"]]

    def read(self, expr, func, at, depth=0):
        """Every Source the expression can be at position `at` of `func`; an
        UNREAD one among them stands for the values that cannot be followed."""
        unread = [Source(UNREAD, " ".join(expr.split()) or "nothing", None)]
        if depth > 6:
            return unread
        choice = ternary(expr)
        if choice:
            return [s for x in choice[1:] for s in self.read(x, func, at, depth)]
        if re.fullmatch(SYM, expr):
            return [Source("sym", expr, None)]
        if re.fullmatch(r"(?:\"x*\"\s*)+", expr):
            return [Source(INLINE, "a literal", None)]
        m = re.fullmatch(r"(\w+(?:\[[^\]]*\])?)\s*(?:->|\.)\s*(\w+)", expr)
        if m:
            out = []
            for row in self.table(m.group(1), (m.group(2),), func, at, depth) or []:
                out += [s._replace(via=s.via or row.via)
                        for s in self.read(row.value(m.group(2)), row.func, row.at, depth + 1)]
            return out or unread
        m = re.fullmatch(r"(\w+)((?:\[[^\]]*\])*)", expr)
        if not m:
            return unread
        var, index = m.groups()
        # the function's own declaration, then a parameter, then the file's
        decl, owner = declarations(func.code, at).get(var), func
        if decl and in_other_branch(func, decl.pos, at):
            return unread
        if not decl and var not in self.params(func):
            owner = self.file
            decl = declarations(self.plain, len(self.plain)).get(var)
            if not decl:
                return unread
        if decl and decl.dims:
            return self.array(var, index, decl, owner, depth) or unread
        if decl and re.search(r"\bconst\b", decl.stars) and re.fullmatch(r"(?:\"x*\"\s*)+", decl.init or ""):
            return [Source(INLINE, var, None)]
        values, rest = self.assigned(var + index, func, at)
        out = [s for p, v in values for s in self.read(v, func, p, depth + 1)]
        if rest == "param":
            for caller, pos, a in self.callers(func.name):
                out += self.read(a[self.params(func).index(var)], caller, pos, depth + 1) \
                    if caller and len(a) == len(self.params(func)) else unread
        elif rest:
            out += unread
        return out or unread

    def array(self, var, index, decl, owner, depth):
        """The Sources of an array: a buffer, a string, or what an element of
        an array of pointers can be. None when it cannot be read."""
        if not re.search(r"\b(?:GL)?char\b", decl.type):
            return None
        if "*" not in decl.stars:
            if not re.search(r"\bconst\b", decl.type):
                return [Source(RUN_TIME, var, None)]
            return [Source(INLINE, var, None)] if re.match(r"\"", decl.init or "") else None
        if not index or not (decl.init or "").startswith("{"):
            return None
        out = [s for x in split_top(balanced(decl.init, 0)) for s in self.read(x, owner, decl.pos, depth + 1)]
        for m in re.finditer(r"(?<![\w.>])%s\s*(?=\[)" % var, owner.code):
            end = m.end() + len(balanced(owner.code, m.end())) + 2
            if m.start() != decl.pos and re.match(r"\s*[-+]?=(?!=)", owner.code[end:end + 20]):
                out.append(Source(UNREAD, "%s, set after its declaration" % var, None))
        return out

    def callers(self, name):
        """(function, position, arguments) of each call of `name`; an entry
        without a function stands for uses that are no call in a function the
        reader sees (a macro, a pointer to the function)."""
        out = [(f, pos, a) for f in self.funcs for pos, a in call_sites(f.code, name)]
        heads = re.findall(r"^(?:static\s+|const\s+|unsigned\s+|struct\s+)*\w+[\s*]+%s\s*\([^;{}()]*\)\s*[;{]" % name,
                           self.plain, re.M)
        if len(re.findall(r"\b%s\b" % name, self.code)) != len(out) + len(heads):
            out.append((None, 0, []))
        return out

    def table(self, entry, fields, func, at, depth=0):
        """The TableRows `entry` (arm[a], or a pointer to one) can be, for
        reading `fields` of it, else None."""
        var = re.match(r"\w+", entry).group(0)
        if depth > 6:
            return None
        for field in fields:
            if re.search(r"(?<![\w.>])%s\s*(?:\[[^\]]*\]\s*)?(?:->|\.)\s*%s\s*[-+]?=(?!=)" % (var, field), func.code):
                return None         # the entry is written to
        # the function's own table or a pointer to one, a parameter, the file's
        decl, owner = declarations(func.code, at).get(var), func
        if decl and in_other_branch(func, decl.pos, at):
            return None
        if not decl and var not in self.params(func):
            owner = self.file
            decl = declarations(self.plain, len(self.plain)).get(var)
            if not decl or not decl.dims:
                return None
        if decl and decl.dims:
            # a table that is not const can change anywhere
            if not (decl.init or "").startswith("{") or not re.search(r"\bconst\b", decl.type + decl.stars):
                return None
            return self.rows(decl, owner)
        values, rest = self.assigned(var, func, at)
        given = [(v, func, p, False) for p, v in values]
        if rest == "param":
            given += [(a[self.params(func).index(var)], caller, pos, True)
                      if caller and len(a) == len(self.params(func)) else ("", None, 0, True)
                      for caller, pos, a in self.callers(func.name)]
        elif rest:
            return None
        out = []
        for value, where, pos, through in given:
            to = re.fullmatch(r"&?\s*(\w+(?:\[[^\]]*\])?)", value)
            rows = self.table(to.group(1), fields, where, pos, depth + 1) if to else None
            if not rows:
                return None
            out += [r.through(where.name) for r in rows] if through else rows
        return out

    def rows(self, decl, func):
        """The rows of a table's initializer, rows a macro of the function
        writes (`OFFARMN(8)`) expanded."""
        fields = ""
        if "{" in decl.type:
            fields = balanced(decl.type, decl.type.index("{"))
        else:
            tag = re.search(r"\bstruct\s+(\w+)", decl.type)
            for scope in (in_scope(func.code, decl.pos), in_scope(self.plain, len(self.plain))) if tag else ():
                s = re.search(r"\bstruct\s+%s\s*\{" % tag.group(1), scope)
                if s:
                    fields = balanced(scope, s.end() - 1)
                    break
        names = [(re.findall(r"\w+", re.sub(r"\[[^\]]*\]", "", d)) or [""])[-1]
                 for decls in split_top(fields, ";") for d in split_top(decls)]
        out = []
        for row in split_top(balanced(decl.init, 0)):
            call = re.fullmatch(r"(\w+)\(([^(),]*)\)", row)
            mac = call and re.search(r"#define %s\((\w+)\)[ \t]*(\{[^\n]*\})" % call.group(1), func.body)
            if mac:
                row = re.sub(r"(?<!#)#%s\b" % mac.group(1), '"x"', mac.group(2))
                row = re.sub(r"\b%s\b" % mac.group(1), call.group(2).strip(), row).replace("##", "")
            cells = split_top(balanced(row, 0)) if row.startswith("{") else []
            out.append(TableRow(dict(zip(names, cells)), func, decl.pos, None))
        return out


class TableRow(collections.namedtuple("TableRow", "cells func at via")):
    """One row of a table of structs: its cells by field name, and the
    function and place its names are read in."""

    def value(self, field):
        # a designated cell (.fs = x) is not followed: it reads as "nothing"
        cell = self.cells.get(field, "")
        return "" if any(c.startswith(".") for c in self.cells.values()) else cell

    def through(self, caller):
        return self._replace(via=self.via or caller)


def gl_test_pairs(text=None):
    """(pairs, arms, own, unresolved): [(vs_file, fs_file, how)] twice, the
    second the programs whose fragment shaders come in a table of structs the
    linking function is handed (gl_test 193 and 194, offarm_run), then the
    link sites with GLSL of gl_test.c's own, and the sites not read.

    A program is named by the call that links it, and each call is read for
    itself (LinkSites). A half can be:
      - a source symbol;
      - a variable, an array or a table entry (fs[p], progs[p].fs): every
        source it can hold there;
      - a parameter: its values at the call sites;
      - GLSL of gl_test.c's own, a buffer the case fills at run time or a
        string constant: no tools/shaders file, so no pair, and the source
        beside it is not offered to another call -- an invented program is a
        build failure, not a spare row;
      - anything else: the site is unresolved, whatever the function's other
        sites are.
    """
    sym2file, twins = gen_gl_test_tables()
    reader = LinkSites(open(GL_TEST_C).read() if text is None else text)
    pairs, arms, own, unresolved = [], [], [], []

    def add(vs, fs, how, out):
        missing = [s for s in (vs, fs) if s not in sym2file]
        if missing:
            unresolved.append("%s: symbol not in gen_gl_test_shaders.py ENTRIES: %s" % (how, missing))
            return
        vf, ff = sym2file[vs], sym2file[fs]
        out.append((vf, ff, how))
        tv, tf = twins.get(vf, vf), twins.get(ff, ff)
        if (tv, tf) != (vf, ff):
            out.append((tv, tf, how + ", GL_TEST_ES100 twins"))

    for func in reader.funcs:
        name = func.name
        if name == "link_program":
            continue
        sites = reader.sites(func)
        # the sites that name both sources first, then the tables of programs
        # (the order precompiled.list has)
        rank = {"gl_test.c %s" % name: 0, "gl_test.c %s (a table of programs)" % name: 1}
        done = set()
        for how, programs in sorted(sites, key=lambda s: rank.get(s[0], 2)):
            if any(UNREAD in (v.kind, f.kind) for v, f in programs):
                continue
            found = [(v, f) for v, f in programs if v.kind == f.kind == "sym"]
            if how not in rank and not any(v.via or f.via for v, f in found):
                found.sort(key=lambda p: (p[0].name, p[1].name))
            for v, f in found:
                via = v.via or f.via
                if (v.name, f.name, via) in done:
                    continue
                done.add((v.name, f.name, via))
                if via:
                    add(v.name, f.name, "gl_test.c %s via %s (a table of arms)" % (via, name), arms)
                else:
                    add(v.name, f.name, how, pairs)
        classes = {RUN_TIME: [], INLINE: []}
        for n, (_, programs) in enumerate(sites, 1):
            halves = [s for p in programs for s in p]
            unread = [s.name for s in halves if s.kind == UNREAD]
            if unread:
                unresolved.append("%s: link site %d of %d: cannot read %s"
                                  % (name, n, len(sites), ", ".join(dict.fromkeys(unread))))
                continue
            for kind in classes:
                of_kind = [s.name for s in halves if s.kind == kind]
                if of_kind:
                    named = dict.fromkeys(s.name for s in halves if s.kind == "sym")
                    classes[kind].append("%s with %s" % (", ".join(named) or "no named half", of_kind[0]))
                    break
        for kind, found in classes.items():
            if found:
                own.append("%s: links %d, %s: %s" % (name, len(sites), kind, "; ".join(found)))
    inside = sum(len(call_sites(f.code, "link_program|glLinkProgram")) for f in reader.funcs)
    everywhere = len(re.findall(r"(?<!GLuint )\b(?:link_program|glLinkProgram)\b", reader.code))
    if everywhere != inside:
        unresolved.append("%d link sites are in no function the reader sees" % (everywhere - inside))
    return pairs, arms, own, unresolved


# --------------------------------------------------------------------------
# Rule 2: the file-name convention
# --------------------------------------------------------------------------

def name_pairs(files):
    fset = set(files)
    out = []
    for f in files:
        if not f.endswith(".frag"):
            continue
        base = f[:-len(".frag")]
        for vs in (base + ".vert", base + ".batchable.vert"):
            if vs in fset:
                out.append((vs, f, "name convention"))
    return out


# --------------------------------------------------------------------------
# SPIR-V and varying names
# --------------------------------------------------------------------------

def translate(rel, base=SHADERS):
    """The GLSL 4.60 text glsl2vivante.compile_one would hand glslang.
    `base` is the directory `rel` is under: tools/shaders, or another
    source directory (sim_fixture.py's pin programs)."""
    path = os.path.join(base, rel)
    stage = u.stage_of(path)
    text = open(path).read()
    version = u.es_version(text)
    if version == 100:
        return gv.translate_es100_gl(text, stage)
    if version in (300, 310):
        return gv.translate_es300_gl(text, stage)
    return gv.translate_450_gl(text)


# layout() and the interpolation qualifiers come in either order: the ES 3.00
# rewrite writes "flat layout(location = N) in ..." (es300/flatlast.frag).
IO_DECL = re.compile(r"^\s*(?:layout\s*\([^)]*\)\s*|"
                     r"(?:invariant|flat|smooth|noperspective|centroid)\s+)*"
                     r"(in|out)\s+(?:(?:highp|mediump|lowp)\s+)?\w+\s+(\w+)\s*(?:\[[^\]]*\])?\s*;\s*$",
                     re.S)


def text_io(text):
    """Top-level user `in` and `out` names of translated text."""
    ins, outs = set(), set()
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        if not top or kind != "stmt":
            continue
        m = IO_DECL.match(chunk)
        if m:
            (ins if m.group(1) == "in" else outs).add(m.group(2))
    return ins, outs


def spirv_io(spv):
    """User (non-BuiltIn) Input and Output variable names of a SPIR-V module."""
    r = subprocess.run([SPIRV_DIS, "--raw-id", spv], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit("glsl2v3d: spirv-dis failed on %s: %s" % (spv, r.stderr))
    names, builtin, pointee, vars_, builtin_blocks = {}, set(), {}, [], set()
    for line in r.stdout.splitlines():
        m = re.match(r'\s*OpName %(\d+) "([^"]*)"', line)
        if m:
            names[m.group(1)] = m.group(2)
        m = re.match(r"\s*OpDecorate %(\d+) BuiltIn", line)
        if m:
            builtin.add(m.group(1))
        m = re.match(r"\s*OpMemberDecorate %(\d+) \d+ BuiltIn", line)
        if m:
            builtin_blocks.add(m.group(1))
        m = re.match(r"\s*%(\d+) = OpTypePointer (?:Input|Output) %(\d+)", line)
        if m:
            pointee[m.group(1)] = m.group(2)
        m = re.match(r"\s*%(\d+) = OpVariable %(\d+) (Input|Output)", line)
        if m:
            vars_.append((m.group(1), m.group(2), m.group(3)))
    ins, outs = set(), set()
    for vid, ptr, sc in vars_:
        if vid in builtin or pointee.get(ptr) in builtin_blocks:
            continue
        (ins if sc == "Input" else outs).add(names.get(vid, "<unnamed %%%s>" % vid))
    return ins, outs


def prepare(rel, work, base=SHADERS):
    """Translate and assemble one source. Returns a dict with spv (or None),
    error (the full glslang/translator message, or None), and the in/out
    names from the text and from the SPIR-V (None when not known). `base`
    as translate()'s."""
    stage = u.stage_of(rel)
    rec = {"rel": rel, "stage": stage, "spv": None, "error": None,
           "ins": None, "outs": None, "spirv_ins": None, "spirv_outs": None}
    try:
        text = translate(rel, base)
    except SystemExit as e:
        rec["error"] = "translate: %s" % e
        return rec
    rec["ins"], rec["outs"] = text_io(text)
    stem = re.sub(r"[^\w.]", "_", rel)
    src = os.path.join(work, stem + (".vert" if stage == "vs" else ".frag"))
    spv = os.path.join(work, stem + ".spv")
    with open(src, "w") as f:
        f.write(text)
    r = subprocess.run([GLSLANG, "-G", src, "-o", spv], capture_output=True, text=True)
    if r.returncode != 0:
        tag = "<%s>" % stage
        msg = (r.stdout + r.stderr).replace(src, tag)
        lines = [ln for ln in msg.splitlines() if ln.strip() and ln.strip() != tag]
        rec["error"] = "\n".join(lines) if lines else "(glslang exit %d, no output)" % r.returncode
        return rec
    rec["spv"] = spv
    rec["spirv_ins"], rec["spirv_outs"] = spirv_io(spv)
    return rec


# --------------------------------------------------------------------------
# One program through v3d_shc
# --------------------------------------------------------------------------

DISASM = re.compile(r"^(--- \w+: \d+ instructions$|\s*\d+ 0x[0-9a-f]{16} )")


def run_pair(vs, fs, recs, keep):
    rv, rf = recs[vs], recs[fs]
    res = {"vs": vs, "fs": fs, "status": None, "stage": None, "message": None, "stats": None}
    if rv["spv"] is None:
        res.update(status="fail", stage="glslang vs", message=rv["error"])
        return res
    if rf["spv"] is None:
        res.update(status="fail", stage="glslang fs", message=rf["error"])
        return res
    r = subprocess.run([V3D_SHC, rv["spv"], rf["spv"]] + SHC_FLAGS, capture_output=True, text=True)
    stderr = r.stderr.replace(rv["spv"], "<vs.spv>").replace(rf["spv"], "<fs.spv>")
    err = "\n".join(ln for ln in stderr.splitlines() if not DISASM.match(ln))
    if keep:
        d = os.path.join(keep, re.sub(r"[^\w.]", "_", vs) + "__" + re.sub(r"[^\w.]", "_", fs))
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, "out.json"), "w") as f:
            f.write(r.stdout)
        with open(os.path.join(d, "disasm.txt"), "w") as f:
            f.write(r.stderr)
    if r.returncode != 0:
        if r.returncode < 0:
            stage = "v3d_shc killed by signal %d" % -r.returncode
        elif "link: FS input" in err:
            stage = "link"
        elif "v3d_compile FS failed" in err:
            stage = "v3d FS"
        elif "v3d_compile VS failed" in err:
            stage = "v3d VS"
        elif "v3d_compile CS failed" in err:
            stage = "v3d CS"
        elif "<vs.spv>: spirv_to_nir failed" in err:
            stage = "spirv_to_nir vs"
        elif "<fs.spv>: spirv_to_nir failed" in err:
            stage = "spirv_to_nir fs"
        else:
            stage = "v3d_shc exit %d" % r.returncode
        res.update(status="fail", stage=stage,
                   message=err if err else "(no stderr besides disassembly)")
        return res
    try:
        js = json.loads(r.stdout)
    except ValueError as e:
        res.update(status="fail", stage="v3d_shc output",
                   message="exit 0 but stdout is not JSON: %s" % e)
        return res
    res["status"] = "ok"
    res["stats"] = {}
    for st in STAGES:
        s = js.get(st)
        res["stats"][st] = None if s is None else {
            "instructions": len(s["code"]) if "code" in s else None,
            "threads": s.get("threads"),
            "spill_size": s.get("spill_size"),
        }
    return res


# --------------------------------------------------------------------------

def stat(r, st, key):
    s = (r["stats"] or {}).get(st)
    v = None if s is None else s.get(key)
    return "absent" if v is None else str(v)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    ap.add_argument("--json", help="write every pair's record here")
    ap.add_argument("--keep", help="keep each pair's out.json and disasm.txt under this directory")
    ap.add_argument("--device", choices=("42", "71"), default="42",
                    help="V3D generation v3d_shc compiles for (default 42)")
    ap.add_argument("--rev", type=int, help="V3D 7.1 hardware revision (v3d_shc --rev)")
    ap.add_argument("--compat-rev", type=int, help="V3D 7.1 compat revision (v3d_shc --compat-rev)")
    args = ap.parse_args()
    if args.device == "71":
        SHC_FLAGS.extend(["--device", "71"])
        if args.rev is not None:
            SHC_FLAGS.extend(["--rev", str(args.rev)])
        if args.compat_rev is not None:
            SHC_FLAGS.extend(["--compat-rev", str(args.compat_rev)])
    elif args.rev is not None or args.compat_rev is not None:
        raise SystemExit("glsl2v3d: --rev and --compat-rev need --device 71")

    if not os.path.isfile(V3D_SHC):
        raise SystemExit("glsl2v3d: %s not found (set V3D_SHC)" % V3D_SHC)

    files = corpus()
    fset = set(files)
    bad = known_bad()
    fss = [f for f in files if f.endswith(".frag")]
    vss = [f for f in files if f.endswith(".vert")]

    # ---- pairing, rules 1 and 2
    real = []
    gl_pairs, arms, own, unresolved = gl_test_pairs()
    for vs, fs, how in gl_pairs:
        for f in (vs, fs):
            if f not in fset:
                unresolved.append("%s names %s, which is not in tools/shaders" % (how, f))
        if vs in fset and fs in fset:
            real.append((vs, fs, how))
    real += name_pairs(files)
    print("gl_test sites with GLSL of gl_test.c's own (no pair to compile): %d" % len(own))
    for x in own:
        print("  " + x)
    # Read, not compiled: qpu_counts_*.tsv and the corpora were made without them.
    print("gl_test programs of a table of arms (not compiled here): %d" % len(arms))
    if unresolved:
        print("gl_test pairing could not resolve:")
        for x in unresolved:
            print("  " + x)
        raise SystemExit("glsl2v3d: FAIL: a gl_test program site is unresolved")

    work = tempfile.mkdtemp(prefix="glsl2v3d-")
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as ex:
        recs = dict(zip(files, ex.map(lambda f: prepare(f, work), files)))

    # the varying-name instrument: a known positive, then the SPIR-V
    if recs[KNOWN_POSITIVE[1]]["ins"] != {"v_color", "v_uv"} \
            or recs[KNOWN_POSITIVE[0]]["outs"] != {"v_color", "v_uv"}:
        raise SystemExit("glsl2v3d: FAIL: known positive varyings read as %s / %s"
                         % (recs[KNOWN_POSITIVE[0]]["outs"], recs[KNOWN_POSITIVE[1]]["ins"]))
    checked, mismatch = 0, []
    for f, r in sorted(recs.items()):
        if r["spv"] is None:
            continue
        checked += 1
        key = "ins" if r["stage"] == "fs" else "outs"
        if r[key] != r["spirv_" + key]:
            mismatch.append("%s: text %s, SPIR-V %s"
                            % (f, sorted(r[key]), sorted(r["spirv_" + key])))
    if mismatch:
        print("varying names from the text disagree with the SPIR-V:")
        for x in mismatch:
            print("  " + x)
        raise SystemExit("glsl2v3d: FAIL: the pairing instrument is wrong for %d of %d sources"
                         % (len(mismatch), checked))

    # ---- rule 3, the fallback
    pairs = {}
    for vs, fs, how in real:
        pairs.setdefault((vs, fs), [])
        if how not in pairs[(vs, fs)]:
            pairs[(vs, fs)].append(how)
    paired_fs = {fs for _, fs in pairs}
    fs_unreadable = []
    for fs in fss:
        if fs in paired_fs:
            continue
        ins = recs[fs]["ins"]
        if ins is None:
            fs_unreadable.append((fs, recs[fs]["error"]))
            continue
        d = os.path.dirname(fs)
        for vs in vss:
            outs = recs[vs]["outs"]
            if os.path.dirname(vs) in (d, "") and outs is not None and ins <= outs:
                pairs.setdefault((vs, fs), []).append("varying cover")
    paired_fs = {fs for _, fs in pairs}
    no_partner = sorted(fs for fs in fss if fs not in paired_fs
                        and fs not in {f for f, _ in fs_unreadable})
    unpaired_vs = sorted(set(vss) - {v for v, _ in pairs})

    if KNOWN_POSITIVE not in pairs:
        raise SystemExit("glsl2v3d: FAIL: known positive %s + %s was not paired" % KNOWN_POSITIVE)

    # ---- compile
    order = sorted(pairs)
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as ex:
        results = list(ex.map(lambda p: run_pair(p[0], p[1], recs, args.keep), order))
    for (vs, fs), r in zip(order, results):
        r["how"] = pairs[(vs, fs)]
        r["known_uncompilable"] = sorted(x for x in (vs, fs) if x in bad)

    if not order or len(results) != len(order) \
            or any(r["status"] not in ("ok", "fail") for r in results):
        raise SystemExit("glsl2v3d: FAIL: formed %d pairs, processed %d"
                         % (len(order), len(results)))

    kpr = results[order.index(KNOWN_POSITIVE)]
    got = {st: (kpr["stats"] or {}).get(st, {}).get("instructions") for st in STAGES} \
        if kpr["stats"] else None
    # The pinned counts are the 4.2 ones; a 7.1 run only requires the pair to compile.
    if kpr["status"] != "ok" or (args.device == "42" and got != KNOWN_POSITIVE_COUNTS):
        raise SystemExit("glsl2v3d: FAIL: known positive %s + %s: %s %s (want %s)"
                         % (KNOWN_POSITIVE + (kpr["status"], kpr["message"] or got,
                                              KNOWN_POSITIVE_COUNTS)))

    # ---- report
    print("build: v3d_shc %s" % V3D_SHC)
    for r in results:
        name = "%s + %s" % (r["vs"], r["fs"])
        kb = "  [known-uncompilable: %s]" % ", ".join(r["known_uncompilable"]) \
            if r["known_uncompilable"] else ""
        if r["status"] == "ok":
            print("ok   %-66s %s" % (name, "  ".join(
                "%s %s/%s/%s" % (st.upper(), stat(r, st, "instructions"), stat(r, st, "threads"),
                                 stat(r, st, "spill_size")) for st in STAGES)) + kb)
        else:
            print("FAIL %-66s %s%s" % (name, r["stage"], kb))
    print("(ok rows: instructions/threads/spill_size per stage)")

    fails = [r for r in results if r["status"] == "fail"]
    hist = {}
    for r in fails:
        hist.setdefault((r["stage"], r["message"]), []).append(r)
    print()
    print("=== failures keyed by stage and whole message: %d distinct ===" % len(hist))
    for (stage, msg), rs in sorted(hist.items(), key=lambda kv: (-len(kv[1]), kv[0])):
        kb = sum(1 for r in rs if r["known_uncompilable"])
        print("--- %d x [%s]%s  e.g. %s + %s" % (
            len(rs), stage, " (%d with a known-uncompilable source)" % kb if kb else "",
            rs[0]["vs"], rs[0]["fs"]))
        for ln in msg.splitlines():
            print("    " + ln)

    # A second view, derived from the first and labelled as such: the same
    # messages with every digit run masked, so that rows differing only in an
    # SSA index or a line number can be read together. The rows above remain
    # the measurement; this never replaces them.
    masked = {}
    for (stage, msg), rs in hist.items():
        masked.setdefault((stage, re.sub(r"\d+", "N", msg)), []).append(rs)
    print()
    print("=== derived: the rows above with digit runs masked: %d groups ===" % len(masked))
    for (stage, msg), groups in sorted(masked.items(), key=lambda kv: -sum(map(len, kv[1]))):
        rs = [r for g in groups for r in g]
        side = {"glslang vs": "vs", "glslang fs": "fs"}.get(stage)
        srcs = len({r[side] for r in rs}) if side else None
        print("--- %d pairs, %d distinct messages%s [%s]  e.g. %s + %s" % (
            len(rs), len(groups),
            ", %d distinct %s sources" % (srcs, side.upper()) if side else "",
            stage, rs[0]["vs"], rs[0]["fs"]))
        for ln in msg.splitlines():
            print("    " + ln)

    def rule_of(r):
        return "gl_test" if r["how"][0].startswith("gl_test") else r["how"][0]
    rule = collections.Counter(rule_of(r) for r in results)
    rule_ok = collections.Counter(rule_of(r) for r in results if r["status"] == "ok")
    stages = collections.Counter(r["stage"] for r in fails)
    ok = len(results) - len(fails)
    print()
    print("=== summary ===")
    print("corpus: %d sources (%d FS, %d VS); varying names checked against SPIR-V for %d"
          % (len(files), len(fss), len(vss), checked))
    print("pairs formed: %d (by first rule, ok/formed: %s)" % (
        len(order), ", ".join("%s %d/%d" % (k, rule_ok[k], n) for k, n in sorted(rule.items()))))
    print("pairs processed: %d" % len(results))
    print("pairs ok: %d" % ok)
    print("pairs failed: %d (%s)" % (len(fails), ", ".join(
        "%s %d" % kv for kv in sorted(stages.items()))))
    print("FS with no VS partner under any rule: %d" % len(no_partner))
    for f in no_partner:
        print("    " + f + ("  [known-uncompilable]" if f in bad else ""))
    print("FS whose inputs could not be read (translator refused; not paired): %d"
          % len(fs_unreadable))
    for f, e in fs_unreadable:
        print("    %s: %s" % (f, e))
    print("VS in no pair: %d" % len(unpaired_vs))
    for f in unpaired_vs:
        print("    " + f + ("  [known-uncompilable]" if f in bad else ""))

    if args.json:
        with open(args.json, "w") as f:
            json.dump({"v3d_shc": V3D_SHC, "device": args.device, "shc_flags": SHC_FLAGS,
                       "pairs": results, "no_partner_fs": no_partner,
                       "fs_inputs_unreadable": fs_unreadable, "unpaired_vs": unpaired_vs,
                       "own_glsl_sites": own},
                      f, indent=1)


if __name__ == "__main__":
    main()
