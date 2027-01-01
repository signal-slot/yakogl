#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The programs a C file links, read out of its text (gl_test.c).

A program is named by the call that links it: link_program(vs, fs), or
glLinkProgram(prog) through the shaders attached to prog. Each half of each
call is one of

  a source symbol    gl_test_*_vs_src / gl_test_*_fs_src (a generated header);
  the file's own     a string literal or a char array the file declares: GLSL
                     no tools/shaders file holds, so no pair names the program;
  not read           the site is unresolved.

The rule that makes this safe. The reader does not follow the order in which
the C runs. A name has every value any assignment in its scope gives it (a
parameter: also every argument of every call), and a name is read only when
EVERY place its name is written in that scope is one the reader understands.
One it does not understand (an address taken, a write through an index, a
macro, a call that could keep the pointer) makes the name "not read" and with
it every site that depends on it. So a value is never left out because a
write was missed: there is no list of writes to miss, only a list of uses
that are known not to write. What follows is what C allows:

  - a variable changes only where its name is assigned, incremented or has
    its address taken;
  - an array or a table of structs changes only through its name or a pointer
    made from its name; each such pointer (an argument of a function of this
    file, a variable it is assigned to) is held to the same rule;
  - a GL program or shader object changes only in a GL call that is given its
    handle, so a handle that reaches anything but a GL call is not read.

The price is that the reader says "not read" for code it could have followed
with more work, and that a name used for two things in one function has both
values at both places. A site that is not read fails the tools that use this
reader; write the site in a shape gl_test_reader_selftest.py lists as read.

What the reader takes as given, because the text cannot show it: a name the
text neither defines nor declares is a function (C hands it values, not
variables); compile(stage, source) and link_program(vs, fs) are the two
helpers of gl_test.c, and their bodies are checked to be that; a file
included from another directory links nothing. Both branches of an #if are
read, as if each were compiled.

`read(text)` returns the sites and the problems that belong to no site.
"""
import bisect
import collections
import os
import re

SYM = r"gl_test_(?:\w+_)?[vf]s_src"
IDENT = re.compile(r"[A-Za-z_]\w*\Z")
TOKEN = re.compile(r"""\s+|(?P<tok>"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])+'|[A-Za-z_]\w*
    |\.?\d(?:[eEpP][-+]|[\w.])*|->|\+\+|--|<<=|>>=|[-+*/%&|^!=<>]=|&&|\|\||<<|>>|\#\#|.)""", re.S | re.X)
ASSIGN_OPS = {"=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>="}
KEYWORDS = {"if", "while", "for", "switch", "return", "sizeof", "do", "else", "case", "goto"}
CHAR_WORDS = {"static", "const", "volatile", "unsigned", "signed", "char", "GLchar"}
SCALAR_WORDS = {"const", "volatile", "unsigned", "signed", "char", "short", "int", "long", "float", "double", "bool",
                "size_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "int8_t", "int16_t", "int32_t", "int64_t",
                "GLuint", "GLint", "GLenum", "GLfloat", "GLsizei", "GLboolean"}
STAGES = {"GL_VERTEX_SHADER": "vs", "GL_FRAGMENT_SHADER": "fs"}
OPEN, CLOSE = {"(": ")", "[": "]", "{": "}"}, {")", "]", "}"}

# One value a half of a program can have: kind "sym" (name: the symbol), "own"
# (name: what it is), "unk" (name: why it is not read), or a pointer to an
# aggregate, "tab" / "arr" (name: where its declaration is). `via` is the
# function a table of structs was handed in from, through a parameter.
V = collections.namedtuple("V", "kind name via")
# A function: its name, where the name is, its parameters' names, its body.
Func = collections.namedtuple("Func", "idx name at params lo hi")
# A link site: the function, "direct" / "table" / "variable", the argument
# text, and every (vs V, fs V) it can link.
Site = collections.namedtuple("Site", "func how args programs")


class Unreadable(Exception):
    """The text as a whole cannot be read (its brackets do not pair up)."""


def unk(why):
    return V("unk", why, None)


def is_ident(t):
    return bool(IDENT.match(t)) and t not in KEYWORDS


def tokens(text):
    return [m.group("tok") for m in TOKEN.finditer(text) if m.group("tok")]


def groups(toks):
    """{open: close, close: open} of the brackets of a token list."""
    out, stack = {}, []
    for i, t in enumerate(toks):
        if t in OPEN:
            stack.append(i)
        elif t in CLOSE:
            if not stack or OPEN[toks[stack[-1]]] != t:
                raise Unreadable("a `%s` closes nothing, token %d" % (t, i))
            o = stack.pop()
            out[o], out[i] = i, o
    if stack:
        raise Unreadable("a `%s` is not closed" % toks[stack[-1]])
    return out


def split_top(toks, sep=","):
    """The token list cut at the separators that are in no bracket; an empty
    last piece (a trailing comma, no arguments) is left out."""
    out, cur, depth = [], [], 0
    for t in toks:
        depth += (t in OPEN) - (t in CLOSE)
        if t == sep and not depth:
            out.append(cur)
            cur = []
        else:
            cur.append(t)
    return out + [cur] if cur else out


def unparen(e):
    while len(e) >= 2 and e[0] == "(" and groups(e).get(0) == len(e) - 1:
        e = e[1:-1]
    return e


def ternary(e):
    """(condition, a, b) of `condition ? a : b` at the top of `e`, else None."""
    depth, q, inner = 0, None, 0
    for i, t in enumerate(e):
        depth += (t in OPEN) - (t in CLOSE)
        if depth:
            continue
        if t == "?":
            if q is None:
                q = i
            else:
                inner += 1
        elif t == ":" and q is not None:
            if not inner:
                return e[:q], e[q + 1:i], e[i + 1:]
            inner -= 1
    return None


def entry(e):
    """(base, field) of `t[i].f`, `t[i]->f`, `p->f` or `s.f`, where the index is
    one name or number, else None."""
    if len(e) >= 3 and is_ident(e[0]) and e[-2] in (".", "->") and is_ident(e[-1]):
        mid = e[1:-2]
        if not mid or (len(mid) == 3 and mid[0] == "[" and mid[2] == "]" and re.match(r"\w+\Z", mid[1])):
            return tuple(e[:-2]), e[-1]
    return None


class Reader:
    def __init__(self, text):
        text = re.sub(r"/\*.*?\*/|//[^\n]*|\"(?:\\.|[^\"\\\n])*\"|'(?:\\.|[^'\\\n])+'",
                      lambda m: " " if m.group(0)[0] == "/" else m.group(0), text, flags=re.S)
        code, self.macros = [], {}
        for line in text.replace("\\\n", " ").split("\n"):
            if not line.lstrip().startswith("#"):
                code.append(line)
                continue
            d = tokens(line.lstrip()[1:])
            if d[:1] == ["define"] and len(d) > 1:
                self.define(line, d)
        self.toks = tokens("\n".join(code))
        self.match = groups(self.toks)
        n = len(self.toks)
        self.parent, stack = [-1] * n, []
        for i, t in enumerate(self.toks):
            if t in CLOSE:
                stack.pop()
            self.parent[i] = stack[-1] if stack else -1
            if t in OPEN:
                stack.append(i)
        self.index = collections.defaultdict(list)
        for i, t in enumerate(self.toks):
            if IDENT.match(t):
                self.index[t].append(i)
        self.funcs, self.file_vars = [], set()
        for i, t in enumerate(self.toks):
            a = self.parent[i]
            if a != -1:
                # `(*name)` at file level declares a variable too
                if is_ident(t) and self.toks[a] == "(" and self.parent[a] == -1 and self.toks[a + 1] == "*":
                    self.file_vars.add(t)
                continue
            if t == "{" and i and self.toks[i - 1] == ")":
                po = self.match[i - 1]
                if po and is_ident(self.toks[po - 1]):
                    params = [([x for x in self.flat(p) if is_ident(x)] or [""])[-1]
                              for p in split_top(self.toks[po + 1:i - 1])]
                    self.funcs.append(Func(len(self.funcs), self.toks[po - 1], po - 1, params, i, self.match[i]))
            elif is_ident(t) and i + 1 < n and self.toks[i + 1] != "(" \
                    and self.toks[i - 1] not in ("struct", "union", "enum"):
                # every name written at file level that is no function and no
                # tag: the variables of the file, and the words of their types
                self.file_vars.add(t)
        self.starts = [f.lo for f in self.funcs]
        self.by_name = collections.defaultdict(list)
        for f in self.funcs:
            self.by_name[f.name].append(f)
        self.busy = []

    # ---- the text

    def define(self, line, d):
        """#define NAME body / #define NAME(params) body -> macros[NAME] gets
        (params or None, body tokens); a name defined twice has both."""
        name, rest, params = d[1], d[2:], None
        if rest[:1] == ["("] and re.match(r"\s*#\s*define\s+\w+\(", line):
            close = rest.index(")") if ")" in rest else 0
            params, rest = [t for t in rest[1:close] if t != ","], rest[close + 1:]
        if (params, rest) not in self.macros.setdefault(name, []):
            self.macros[name].append((params, rest))

    def macro_words(self, name, seen=None):
        """Every name the macro's text can bring in, the macros it uses followed."""
        seen = set() if seen is None else seen
        if name in seen:
            return set()
        seen.add(name)
        out = {t for params, body in self.macros[name] for t in body if IDENT.match(t) and t not in (params or ())}
        for t in list(out):
            if t in self.macros:
                out |= self.macro_words(t, seen)
        return out

    def size_macro(self, name):
        """A macro that only measures its one argument: UIP_N(a) =
        ((uint32_t)(sizeof(a) / sizeof((a)[0])))."""
        def measures(params, body):
            words = {t for t in body if IDENT.match(t)}
            return bool(params) and len(params) == 1 and "sizeof" in words \
                and words <= {"sizeof", params[0], "uint32_t", "size_t", "int", "unsigned"} \
                and not any(t in ASSIGN_OPS or t in ("++", "--", "&") for t in body)
        return name in self.macros and all(measures(p, b) for p, b in self.macros[name])

    def other_name(self, name):
        """A macro that is only another name of a function the file does not
        define: #define pr_err printk. A call of it is a call of that function."""
        return name in self.macros and all(
            p is None and len(b) == 1 and is_ident(b[0]) and b[0] not in self.macros and b[0] not in self.by_name
            for p, b in self.macros[name])

    def flat(self, toks):
        """The tokens outside any bracket group of the list."""
        out, depth = [], 0
        for t in toks:
            depth -= t in CLOSE
            if not depth and t not in OPEN:
                out.append(t)
            depth += t in OPEN
        return out

    def func_at(self, i):
        k = bisect.bisect_right(self.starts, i) - 1
        return self.funcs[k] if k >= 0 and i <= self.funcs[k].hi else None

    def scope(self, name, f):
        """("p", f): a parameter of f. ("g", None): a variable of the file.
        ("l", f): a variable of f."""
        if f and name in f.params:
            return ("p", f)
        if name in self.file_vars or not f:
            return ("g", None)
        return ("l", f)

    def places(self, name, scope):
        """Where the name is written in its scope, a member's name left out
        (`x.name`, `x->name`, `.name = 1`, its declaration in a struct). A
        variable of the file is looked for everywhere a parameter does not
        hide it; a variable of a function in the whole function, whichever
        block declares it."""
        out = []
        for i in self.index.get(name, ()):
            if self.toks[i - 1] in (".", "->", "struct", "union", "enum") or self.member(i):
                continue                # a member or a tag of that name
            f = self.func_at(i)
            if scope[0] == "g":
                if not (f and name in f.params):
                    out.append(i)
            elif f is scope[1]:
                out.append(i)
        return out

    def member(self, i):
        """Whether the token at i is in the body of a struct or a union: a
        member's declaration, no use of a variable."""
        a = self.parent[i]
        return a > 1 and self.toks[a] == "{" and ("struct" in self.toks[a - 2:a] or "union" in self.toks[a - 2:a])

    def hidden(self, name, scope):
        """Why the text of the scope does not show every use of the name: it
        is a macro, or a macro used there brings the name in."""
        if name in self.macros:
            return "%s is a macro" % name
        for m in self.macros:
            if name in self.macro_words(m) and any(
                    scope[0] == "g" or self.func_at(i) is scope[1] for i in self.index.get(m, ())):
                return "the macro %s uses %s" % (m, name)
        return None

    def chain(self, i):
        """The `[..]`, `.f`, `->f` after the name at i: ([("[", open) or
        (".", field)], the place after them)."""
        out, q = [], i + 1
        while q < len(self.toks):
            if self.toks[q] == "[":
                out.append(("[", q))
                q = self.match[q] + 1
            elif self.toks[q] in (".", "->") and IDENT.match(self.toks[q + 1]):
                out.append((".", self.toks[q + 1]))
                q += 2
            else:
                break
        return out, q

    def in_macro(self, i):
        """Whether the token is in the arguments of a macro whose text decides
        what happens to it: not a size macro, not another name of a function."""
        a = self.parent[i]
        while a != -1:
            m = self.toks[a - 1]
            if self.toks[a] == "(" and m in self.macros and not self.size_macro(m) and not self.other_name(m):
                return True
            a = self.parent[a]
        return False

    def rhs(self, eq):
        """The tokens assigned at the `=` at eq: up to the `;` or `,` of its
        own level, or the bracket that closes around it."""
        q = eq + 1
        while q < len(self.toks) and self.toks[q] not in (";", ",") and self.toks[q] not in CLOSE:
            q = self.match[q] + 1 if self.toks[q] in OPEN else q + 1
        return self.toks[eq + 1:q]

    def statement(self, i):
        """Where the statement or declaration that holds the token at i starts."""
        s = i
        while s - 1 > self.parent[i] and self.toks[s - 1] not in (";", "}", ":"):
            s = self.match[s - 1] if self.toks[s - 1] in CLOSE else s - 1
        return s

    def char_array(self, i):
        """Whether the name at i is declared there as an array of char:
        `static char a[64], b[2][64];`, `const char s[] = "..."`. Storage of
        the file's own, whatever is written into it."""
        if self.toks[i + 1] != "[" or self.toks[i - 1] == "*":
            return False
        s = self.statement(i)
        e = s
        while e < i and self.toks[e] in CHAR_WORDS:
            e += 1
        if not {"char", "GLchar"} & set(self.toks[s:e]):
            return False
        return e == i or self.toks[i - 1] == ","

    # ---- a name's values

    def var(self, name, f):
        """Every value the name can have in function f (None: at file level)."""
        scope = self.scope(name, f)
        key = (name, scope[0], scope[1] and scope[1].idx)
        if key in self.busy:
            return set()            # what this name gives itself adds nothing
        why = self.hidden(name, scope)
        if why:
            return {unk(why)}
        self.busy.append(key)
        try:
            out = set()
            if scope[0] == "p":
                out |= self.given(name, scope[1])
            for i in self.places(name, scope):
                out |= self.place_values(name, i)
            return out or {unk("no value of %s is seen" % name)}
        finally:
            self.busy.pop()

    def place_values(self, name, i):
        """What the name's occurrence at i adds to its values: nothing for a
        read, the right side for an assignment, "not read" for anything that
        can change the variable in a way the reader does not follow."""
        toks = self.toks
        links, q = self.chain(i)
        prev, nxt = toks[i - 1], toks[q] if q < len(toks) else ""
        if self.char_array(i):
            return {V("own", "the array %s" % name, None)}
        if self.in_macro(i):
            return {unk("%s is handed to a macro" % name)}
        if nxt == "=" and len(links) == 1 and links[0][0] == "[" and toks[q + 1] == "{":
            rows = split_top(toks[q + 2:self.match[q + 1]])
            table = rows and all(r[0] == "{" or self.row_macro(r) for r in rows)
            return {V("tab" if table else "arr", i, None)}
        if links:
            # an element or a member: the name itself keeps its value, and
            # whether what it points to is written is untouched()'s question
            return set()
        if prev in ("++", "--") or nxt in ("++", "--"):
            return {unk("%s is stepped" % name)}
        if nxt in ASSIGN_OPS:
            if nxt == "=":
                return self.ev(self.rhs(q), self.func_at(i))
            return {unk("%s is changed by `%s`" % (name, nxt))}
        if prev == "&" and not links and not self.shader_source_arg(i):
            return {unk("the address of %s is taken" % name)}
        return set()

    def shader_source_arg(self, i):
        """Whether `&name` at i - 1 is the third argument of
        glShaderSource(shader, 1, &name, NULL), which only reads it."""
        a = self.parent[i]
        if a < 1 or self.toks[a] != "(" or self.toks[a - 1] != "glShaderSource":
            return False
        args = split_top(self.toks[a + 1:self.match[a]])
        return len(args) == 4 and args[1] == ["1"] and args[2] == ["&", self.toks[i]] and self.toks[i - 2] == ","

    def given(self, name, f):
        """The values the callers give f's parameter `name`."""
        if len(self.by_name[f.name]) != 1:
            return {unk("%s is defined more than once" % f.name)}
        if f.name in self.macros or any(f.name in self.macro_words(m) for m in self.macros):
            return {unk("a macro uses %s" % f.name)}
        out, j = set(), f.params.index(name)
        for c in self.index[f.name]:
            caller = self.func_at(c)
            if c == f.at:
                continue
            if self.toks[c + 1] != "(" or self.toks[c - 1] in (".", "->"):
                return {unk("%s is used without being called" % f.name)}
            if not caller:
                if self.parent[c] == -1 and self.toks[self.match[c + 1] + 1] == ";":
                    continue            # its prototype
                return {unk("%s is called outside a function" % f.name)}
            args = split_top(self.toks[c + 2:self.match[c + 1]])
            if len(args) != len(f.params):
                return {unk("a call of %s does not have its %d arguments" % (f.name, len(f.params)))}
            out |= {v._replace(via=v.via or caller.name) if v.kind == "tab" else v
                    for v in self.ev(args[j], caller)}
        return out or {unk("%s is never called" % f.name)}

    # ---- expressions

    def ev(self, e, f):
        """Every value the expression (a token list) can have in function f."""
        e = unparen(e)
        text = " ".join(e)
        if not e:
            return {unk("an empty expression")}
        if all(t[0] == '"' for t in e):
            return {V("own", "a string literal", None)}
        choice = ternary(e)
        if choice:
            return self.ev(choice[1], f) | self.ev(choice[2], f)
        if e[0] == "&":         # a pointer to a row: &t[i]
            if len(e) >= 2 and is_ident(e[1]) and (len(e) == 2 or (e[2] == "[" and groups(e).get(2) == len(e) - 1)):
                return {v if v.kind == "tab" else unk(text) for v in self.var(e[1], f)}
            return {unk(text)}
        if not is_ident(e[0]):
            return {unk(text)}
        if len(e) == 1:
            if re.fullmatch(SYM, e[0]) and self.scope(e[0], f)[0] != "p":
                # a name of a generated header, unless this file makes it a variable of its own
                if self.hidden(e[0], ("g", None)) or any(self.place_values(e[0], i)
                                                         for i in self.places(e[0], ("g", None))):
                    return {unk("%s is declared or written in this file" % e[0])}
                return {V("sym", e[0], None)}
            return self.var(e[0], f)
        field = entry(e)
        if field:
            out = set()
            for v in self.var(e[0], f):
                out |= self.column(v, field[1]) if v.kind == "tab" else {v if v.kind == "unk" else unk(text)}
            return out
        if e[1] == "[" and groups(e).get(1) == len(e) - 1:
            out = set()
            for v in self.var(e[0], f):
                if v.kind == "arr":
                    out |= self.elements(v)
                else:
                    out.add(v if v.kind in ("own", "unk") else unk(text))
            return out
        return {unk(text)}

    def elements(self, arr):
        """The values of the elements of an array of pointers."""
        name, q = self.toks[arr.name], self.chain(arr.name)[1]
        why = self.frozen(arr, None)
        if why:
            return {unk(why)}
        out = set()
        for item in split_top(self.toks[q + 2:self.match[q + 1]]):
            out |= self.ev(item, self.func_at(arr.name))
        return out or {unk("%s has no elements" % name)}

    def column(self, tab, field):
        """The values of one member over the rows of a table of structs."""
        cells = self.rows(tab, (field,))
        if isinstance(cells, str):
            return {unk(cells)}
        out = set()
        for (cell,) in cells:
            out |= {v._replace(via=tab.via) if v.kind == "sym" else v for v in self.ev(cell, self.func_at(tab.name))}
        return out

    # ---- tables of structs

    def row_macro(self, row):
        """The row a macro writes, `OFFARMN(8)` for #define OFFARMN(n) { n,
        "..." #n ".frag", gl_test_offarm##n##_fs_src }, as tokens; else None."""
        if len(row) < 3 or row[1] != "(" or row[-1] != ")" or row[0] not in self.macros:
            return None
        if len(self.macros[row[0]]) != 1:
            return None
        params, body = self.macros[row[0]][0]
        args = split_top(row[2:-1])
        if params is None or len(args) != len(params) or body[:1] != ["{"] \
                or any(len(a) != 1 or not re.match(r"\w+\Z", a[0]) for a in args):
            return None
        given, out, i = dict(zip(params, (a[0] for a in args))), [], 0
        while i < len(body):
            t = body[i]
            if t == "#" and i + 1 < len(body) and body[i + 1] in given:
                out.append('"%s"' % given[body[i + 1]])
                i += 2
                continue
            t = given.get(t, t)
            while i + 2 < len(body) and body[i + 1] == "##":
                t += given.get(body[i + 2], body[i + 2])
                i += 2
            out.append(t)
            i += 1
        try:
            return out if groups(out).get(0) == len(out) - 1 else None
        except Unreadable:
            return None

    def members(self, at):
        """[(member name, whether it takes one cell of a row)], in order, of
        the struct the table declared at `at` is an array of; a string says
        why they are not read."""
        toks = self.toks
        if toks[at - 1] == "}":
            body = toks[self.match[at - 1] + 1:at - 1]
            if toks[self.match[at - 1] - 1] != "struct" and toks[self.match[at - 1] - 2] != "struct":
                return "%s is not an array of a struct" % toks[at]
        elif toks[at - 2] == "struct":
            found = [i for i in self.index.get(toks[at - 1], ()) if toks[i - 1] == "struct" and toks[i + 1] == "{"]
            bodies = {tuple(toks[i + 2:self.match[i + 1]]) for i in found}
            if len(bodies) != 1:
                return "struct %s is declared %d times" % (toks[at - 1], len(bodies))
            body = list(bodies.pop())
        else:
            return "the type of %s is not a struct named beside it" % toks[at]
        out = []
        for decl in split_top(body, ";"):
            if "(" in decl or ":" in decl:
                return "a member of the struct of %s is not plain" % toks[at]
            pieces = split_top(decl)
            base = set(pieces[0][:-1]) - {"*"} if pieces and "*" not in pieces[0] else set()
            for piece in pieces:
                names = [t for t in self.flat(piece) if is_ident(t)]
                if not names:
                    return "a member of the struct of %s has no name" % toks[at]
                # one cell of a row: a pointer, or a number of a type C names
                one = "[" not in piece and "{" not in piece and ("*" in piece or base <= SCALAR_WORDS)
                out.append((names[-1], one))
        return out

    def rows(self, tab, fields):
        """[(cell tokens per field)] of the table's rows; a string says why
        the table is not read."""
        at = tab.name
        name, q = self.toks[at], self.chain(at)[1]
        members = self.members(at)
        if isinstance(members, str):
            return members
        names = [m for m, _ in members]
        if any(names.count(x) != 1 for x in fields):
            return "%s has no one member %s" % (name, " / ".join(fields))
        last = max(names.index(x) for x in fields)
        if not all(one for _, one in members[:last + 1]):
            # C lets a row leave out the braces of an array or a struct in it,
            # and then the cells after it are not where the members say
            return "a member of %s before %s is an array or a struct" % (name, " / ".join(fields))
        for x in fields:
            why = self.frozen(tab, x)
            if why:
                return why
        out = []
        for row in split_top(self.toks[q + 2:self.match[q + 1]]):
            row = self.row_macro(row) or row
            cells = split_top(row[1:-1]) if row[0] == "{" and groups(row).get(0) == len(row) - 1 else None
            if cells is None or any(c[0] in (".", "[") for c in cells):
                return "a row of %s is not a plain list of cells" % name
            if last >= len(cells):
                return "a row of %s gives no %s" % (name, " / ".join(fields))
            out.append(tuple(cells[names.index(x)] for x in fields))
        return out or "%s has no rows" % name

    def frozen(self, agg, field):
        """None when nothing can write the aggregate (its member `field`, for
        a table) after its initializer, else why not."""
        at = agg.name
        if len(self.chain(at)[0]) != 1:
            return "%s has more than one dimension" % self.toks[at]
        return self.untouched(self.toks[at], self.func_at(at), field, set())

    def untouched(self, name, f, field, seen):
        """None when no use of the name (an aggregate, or a pointer into one)
        in its scope can write what it points to, else why. A use that hands
        the pointer on is followed: to a parameter of a function of this
        file, to a variable."""
        scope = self.scope(name, f)
        key = (name, scope[0], scope[1] and scope[1].idx)
        if key in seen:
            return None
        seen.add(key)
        why = self.hidden(name, scope)
        if why:
            return why
        toks = self.toks
        for i in self.places(name, scope):
            links, q = self.chain(i)
            prev, nxt = toks[i - 1], toks[q]
            start = i - 1 if prev == "&" else i
            before = toks[start - 1]
            first = next((x for kind, x in links if kind == "."), None)
            other = field is not None and first is not None and first != field
            bad = "%s can be written through (`%s`)" % (name, " ".join(toks[max(start - 2, 0):q + 2]))
            if self.in_macro(i):
                return bad
            if prev in ("++", "--") or nxt in ("++", "--"):
                return bad
            if prev == "*" and not (is_ident(toks[i - 2]) or toks[i - 2] in ("const", "*")):
                return bad              # `*p`, not the declarator `const struct x *p`
            if nxt in ASSIGN_OPS:
                if nxt == "=" and (not links or (len(links) == 1 and links[0][0] == "[" and toks[q + 1] == "{")):
                    continue            # the pointer itself is set, or the initializer
                if other:
                    continue            # another member is written
                return bad
            if links and prev != "&":
                continue                # an element or a member is read
            if prev == "&" and first is not None:
                if other:
                    continue            # a pointer to another member
                return bad
            if not links and prev != "&" and self.declarator(i):
                continue
            # the whole aggregate, or a pointer to a row, goes somewhere
            a = self.parent[start]
            opener = toks[a - 1] if a > 0 else ""
            if a != -1 and toks[a] == "(" and opener == "sizeof" and before == "(" and nxt == ")":
                continue
            if before == "sizeof":
                continue
            if a != -1 and toks[a] == "(" and before in ("(", ",") and nxt in (",", ")") and is_ident(opener):
                if self.size_macro(opener):
                    continue
                callee = self.by_name.get(opener, [])
                if len(callee) != 1:
                    return "%s is handed to %s, which this file does not define once" % (name, opener)
                n = len(split_top(toks[a + 1:start]))
                if n >= len(callee[0].params) or not callee[0].params[n]:
                    return bad
                why = self.untouched(callee[0].params[n], callee[0], field, seen)
                if why:
                    return why
                continue
            if before == "=" and nxt in (";", ",") and is_ident(toks[start - 2]) \
                    and toks[start - 3] not in (".", "->", "]"):
                why = self.untouched(toks[start - 2], self.func_at(start), field, seen)
                if why:
                    return why
                continue
            if prev != "&" and not links and before in ("!", "&&", "||", "(", "==", "!=") \
                    and nxt in ("&&", "||", ")", "==", "!=", "?") \
                    and not (before == "(" and nxt == ")" and opener not in ("if", "while")):
                continue                # a test of the pointer
            return bad
        return None

    def declarator(self, i):
        """Whether the bare name at i is being declared there without an
        initializer: `const struct arm *p;`, a parameter in a prototype."""
        nxt, prev = self.toks[i + 1], self.toks[i - 1]
        return nxt in (";", ",", ")") and (prev == "*" or is_ident(prev)) \
            and prev not in KEYWORDS and (nxt != ")" or self.func_at(i) is None)

    # ---- GL objects

    def calls(self, name, f):
        """(place, arguments) of each call of `name` in f's body."""
        return [(i, split_top(self.toks[i + 2:self.match[i + 1]]))
                for i in self.index.get(name, ()) if self.func_at(i) is f and self.toks[i + 1] == "("]

    def handle(self, name, f):
        """None when the GL object `name` holds in f can be changed only by
        the GL calls of f that are given it, else why not: it is a variable of
        f, and each use is an assignment, an argument of a GL call (never its
        address), a test, a return or its declaration."""
        scope = self.scope(name, f)
        if scope[0] != "l":
            return "%s is not a variable of %s" % (name, f.name)
        why = self.hidden(name, scope)
        if why:
            return why
        toks = self.toks
        for i in self.places(name, scope):
            prev, nxt, a = toks[i - 1], toks[i + 1], self.parent[i]
            opener = toks[a - 1]
            bad = "the handle %s goes where the reader does not follow (`%s`)" \
                % (name, " ".join(toks[max(i - 3, 0):i + 3]))
            if self.in_macro(i) or prev in ("&", "*", "++", "--") or nxt in ("[", ".", "->", "++", "--"):
                return bad
            if nxt in ASSIGN_OPS:
                if nxt != "=":
                    return bad
            elif toks[a] == "(" and re.match(r"gl[A-Z]\w*\Z", opener):
                pass
            elif toks[a] == "(" and opener in ("if", "while"):
                if prev not in ("!", "(", "&&", "||") or nxt not in (")", "&&", "||", "==", "!="):
                    return bad
            elif self.block(a):
                s = self.statement(i)
                declared = nxt in (",", ";") and s < i and is_ident(toks[s]) and (prev == "," or is_ident(prev)) \
                    and (s + 1 == i or is_ident(toks[s + 1]) or toks[s + 1] == "*")
                if not (declared or (prev == "return" and nxt == ";")):
                    return bad
            else:
                return bad
        return None

    def block(self, a):
        """Whether the bracket at a is the brace of a block of statements (no
        initializer, no struct body)."""
        if a == -1 or self.toks[a] != "{":
            return False
        before = self.toks[a - 1]
        return before in (")", ";", "}", "else", "do") or (before == "{" and self.block(a - 1))

    def assigned(self, name, f):
        """The right sides of the assignments to the variable `name` of f."""
        return [self.rhs(i + 1) for i in self.places(name, ("l", f)) if self.toks[i + 1] == "="]

    def shader(self, name, f):
        """(stage, values) of the shader object `name` of f: every source any
        glShaderSource or compile() of f gives it; a string says why not."""
        why = self.handle(name, f)
        if why:
            return why
        stages, values = set(), set()
        made = self.assigned(name, f)
        for e in made:
            args = split_top(e[2:-1]) if len(e) > 3 and e[1] == "(" and groups(e).get(1) == len(e) - 1 else []
            if e[0] == "compile" and self.compile_ok() and len(args) == 2 and len(args[0]) == 1 and args[0][0] in STAGES:
                stages.add(STAGES[args[0][0]])
                values |= self.ev(args[1], f)
            elif e[0] == "glCreateShader" and len(args) == 1 and len(args[0]) == 1 and args[0][0] in STAGES:
                stages.add(STAGES[args[0][0]])
            elif e != ["0"]:            # 0 is no shader
                return "the shader %s is made by `%s`" % (name, " ".join(e))
        for _, args in self.calls("glShaderSource", f):
            if name not in [t for a in args for t in a]:
                continue
            if len(args) != 4 or args[0] != [name] or args[1] != ["1"] or len(args[2]) != 2 \
                    or args[2][0] != "&" or not is_ident(args[2][1]):
                return "the source of the shader %s is given in a form the reader does not follow" % name
            values |= self.var(args[2][1], f)
        if len(stages) != 1:
            return "the shader %s is %s" % (name, "never made" if not stages else "made for both stages")
        return stages.pop(), values or {unk("the shader %s is given no source" % name)}

    def program(self, name, f):
        """{"vs": values, "fs": values} of the program object `name` of f: the
        sources of every shader any glAttachShader of f attaches to it; a
        string says why not."""
        why = self.handle(name, f)
        if why:
            return why
        made = self.assigned(name, f)
        if ["glCreateProgram", "(", ")"] not in made or any(e not in (["glCreateProgram", "(", ")"], ["0"]) for e in made):
            return "the program %s is not only made by glCreateProgram()" % name     # 0 is no program
        if any(name in [t for a in args for t in a] for _, args in self.calls("glDetachShader", f)):
            return "a shader is detached from the program %s" % name
        out = {"vs": set(), "fs": set()}
        for _, args in self.calls("glAttachShader", f):
            if name not in [t for a in args for t in a]:
                continue
            if len(args) != 2 or args[0] != [name] or len(args[1]) != 1 or not is_ident(args[1][0]):
                return "a shader is attached to %s in a form the reader does not follow" % name
            got = self.shader(args[1][0], f)
            if isinstance(got, str):
                return got
            out[got[0]] |= got[1]
        for stage, word in (("vs", "vertex"), ("fs", "fragment")):
            if not out[stage]:
                return "no %s shader is attached to the program %s" % (word, name)
        return out

    # ---- link sites

    def programs(self, vs, fs, f):
        """((vs V, fs V) of link_program(vs, fs) in f, whether they are the
        rows of a table). Halves that choose by the same plain condition, the
        same table entry or the same call of f choose together."""
        vs, fs = unparen(vs), unparen(fs)
        a, b = ternary(vs), ternary(fs)
        if a and b and a[0] == b[0] and all(t not in self.macros and (
                IDENT.match(t) or re.match(r"\d+\Z", t) or t in ("==", "!=", "<", ">", "!")) for t in a[0]):
            return [p for k in (1, 2) for p in self.programs(a[k], b[k], f)[0]], False
        a, b = entry(vs), entry(fs)
        if a and b and a[0] == b[0] and a[1] != b[1] and not any(t in self.macros for t in a[0]):
            out = []
            for v in self.var(vs[0], f):
                cells = self.rows(v, (a[1], b[1])) if v.kind == "tab" else (v.name if v.kind == "unk" else " ".join(vs))
                if isinstance(cells, str):
                    out.append((unk(cells), unk(cells)))
                    continue
                where = self.func_at(v.name)
                out += [(x, y) for cv, cf in cells for x in self.ev(cv, where) for y in self.ev(cf, where)]
            return out, True
        if len(vs) == 1 and len(fs) == 1 and vs != fs and vs[0] in f.params and fs[0] in f.params \
                and self.only_given(vs[0], f) and self.only_given(fs[0], f):
            calls = [(c, args) for c, args in ((c, split_top(self.toks[c + 2:self.match[c + 1]]))
                                               for c in self.index[f.name] if self.func_at(c) and c != f.at)
                     if len(args) == len(f.params)]
            if not any(v.kind == "unk" for v in self.given(vs[0], f) | self.given(fs[0], f)) \
                    and (f.name, f.idx) not in self.busy:
                self.busy.append((f.name, f.idx))
                try:
                    return [p for c, args in calls
                            for p in self.programs(args[f.params.index(vs[0])], args[f.params.index(fs[0])],
                                                   self.func_at(c))[0]], False
                finally:
                    self.busy.pop()
        return [(x, y) for x in self.ev(vs, f) for y in self.ev(fs, f)], False

    def compile_ok(self):
        """Whether compile(stage, source) is the one function of that name and
        makes a shader of `stage` from `source` alone."""
        fs = self.by_name.get("compile", [])
        if len(fs) != 1 or len(fs[0].params) != 2:
            return False
        c = fs[0]
        made = [a for _, a in self.calls("glCreateShader", c)]
        src = [a for _, a in self.calls("glShaderSource", c)]
        return made == [[[c.params[0]]]] and len(src) == 1 and len(src[0]) == 4 and src[0][1] == ["1"] \
            and src[0][2] == ["&", c.params[1]] and self.only_given(c.params[0], c) and self.only_given(c.params[1], c)

    def wrapper_ok(self, w):
        """Whether link_program(a, b)'s body links compile(GL_VERTEX_SHADER, a)
        with compile(GL_FRAGMENT_SHADER, b) and nothing else."""
        links = [a for _, a in self.calls("glLinkProgram", w)]
        if len(w.params) != 2 or len(links) != 1 or len(links[0]) != 1 or len(links[0][0]) != 1 \
                or not self.compile_ok() or not all(self.only_given(p, w) for p in w.params):
            return False
        prog = links[0][0][0]
        if self.handle(prog, w) or self.assigned(prog, w) != [["glCreateProgram", "(", ")"]]:
            return False
        want = [["compile", "(", "GL_VERTEX_SHADER", ",", w.params[0], ")"],
                ["compile", "(", "GL_FRAGMENT_SHADER", ",", w.params[1], ")"]]
        got = []
        for _, args in self.calls("glAttachShader", w):
            if len(args) != 2 or args[0] != [prog] or len(args[1]) != 1 or self.handle(args[1][0], w):
                return False
            got += self.assigned(args[1][0], w)
        return sorted(got) == sorted(want) and not self.calls("glShaderSource", w) \
            and not self.calls("glDetachShader", w)

    def only_given(self, name, f):
        """Whether f's parameter has only the values its callers give it."""
        return not self.hidden(name, ("p", f)) and not any(self.place_values(name, i)
                                                           for i in self.places(name, ("p", f)))

    def sites(self):
        """(sites, problems): every link call of the file as a Site, and what
        makes the reading as a whole unsafe."""
        sites, problems = [], []
        for word in ("link_program", "glLinkProgram", "glAttachShader", "glShaderSource", "compile"):
            if word in self.macros or any(word in self.macro_words(m) for m in self.macros):
                problems.append("a macro or a preprocessor line uses %s: the reader does not see what it links" % word)
        wrapper = self.by_name.get("link_program", [])
        if len(wrapper) != 1 and "link_program" in self.index:
            problems.append("link_program is defined %d times in this text" % len(wrapper))
        if wrapper and not self.wrapper_ok(wrapper[0]):
            problems.append("link_program(a, b) is not read as linking the vertex shader a with the "
                            "fragment shader b: its body is not the one the reader knows")
        for word in ("link_program", "glLinkProgram"):
            for i in self.index.get(word, ()):
                f = self.func_at(i)
                head = any(i == w.at for w in wrapper) or (self.parent[i] == -1 and self.toks[i + 1] == "(")
                if self.toks[i - 1] in (".", "->") or head:
                    continue
                if not f or self.toks[i + 1] != "(":
                    problems.append("%s is used where the reader sees no call%s"
                                    % (word, " (in %s)" % f.name if f else ""))
                    continue
                if f.name == "link_program":
                    continue
                args = split_top(self.toks[i + 2:self.match[i + 1]])
                text = ", ".join(" ".join(a) for a in args)
                how = "variable"
                if word == "glLinkProgram":
                    got = self.program(args[0][0], f) if len(args) == 1 and len(args[0]) == 1 \
                        else "glLinkProgram(%s)" % text
                    progs = [(unk(got), unk(got))] if isinstance(got, str) \
                        else [(x, y) for x in got["vs"] for y in got["fs"]]
                elif len(args) != 2:
                    progs = [(unk("link_program(%s)" % text),) * 2]
                else:
                    progs, table = self.programs(args[0], args[1], f)
                    if all(len(a) == 1 and re.fullmatch(SYM, a[0]) for a in args):
                        how = "direct"
                    elif table:
                        how = "table"
                if not progs:
                    progs = [(unk("nothing reaches link site (%s)" % text),) * 2]
                # a symbol names its stage; one in the other half is no program a pair can name
                progs = [tuple(unk("%s is linked as the %s shader" % (v.name, word))
                               if v.kind == "sym" and not v.name.endswith(end) else v
                               for v, word, end in ((x, "vertex", "_vs_src"), (y, "fragment", "_fs_src")))
                         for x, y in progs]
                sites.append((i, Site(f.name, how, text, sorted(set(progs), key=str))))
        return [s for _, s in sorted(sites, key=lambda x: x[0])], problems


def read(text):
    """(sites, problems) of a C text: see Reader.sites. A text whose brackets
    do not pair up has no sites and one problem."""
    try:
        return Reader(text).sites()
    except Unreadable as e:
        return [], ["the C text is not read: %s" % e]


def source(path, seen=None):
    """The text of a C file with the files it includes from its own directory
    in place of their #include lines: a link call in an included file is a
    link site like any other. A file that declares the generated sources and
    links nothing is left out (the reader takes a symbol by its name, and
    reads a symbol the text declares as the text's own array)."""
    seen = set() if seen is None else seen
    seen.add(os.path.realpath(path))
    out = []
    for line in open(path, encoding="utf-8").read().split("\n"):
        m = re.match(r'\s*#\s*include\s*"([^"]+)"', line)
        inc = os.path.join(os.path.dirname(path), m.group(1)) if m else None
        if inc and os.path.isfile(inc) and os.path.realpath(inc) not in seen:
            text = source(inc, seen)
            if not re.search(r"\b%s\s*\[\s*\]\s*=" % SYM, text) \
                    or re.search(r"\b(?:link_program|glLinkProgram|glAttachShader)\b", text):
                out.append(text)
                continue
        out.append(line)
    return "\n".join(out)
