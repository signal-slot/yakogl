#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   glsl2v3d_selftest.py (the reader of gl_test's link sites on C fixtures)
# gate-row: run: python3 -I tools/v3d/glsl2v3d_selftest.py
"""Self-test of the gl_test reader of tools/v3d/glsl2v3d.py (LinkSites).

Run: python3 -I tools/v3d/glsl2v3d_selftest.py

Each case is a piece of C and what the reader must say of it: the programs it
names, and whether a site is left unresolved. The point of most of them is a
value that can reach the link call and is easy to miss: it must be one of the
programs, or the site must be unresolved. Nothing of gl_test.c is read.
In the fixtures V, W are vertex sources, F, G, H fragment sources.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glsl2v3d as g  # noqa: E402

NAMES = {"V": "gl_test_v_vs_src", "W": "gl_test_w_vs_src",
         "F": "gl_test_f_fs_src", "G": "gl_test_g_fs_src", "H": "gl_test_h_fs_src"}
READ, UNRESOLVED, OWN = "read", "unresolved", "own"
ARM = "struct arm { const char *vs; const char *fs; };\n"


def fn(body, params="void", name="zz"):
    return "static void %s(%s)\n{\n%s\n}\n" % (name, params, body)


def taking(body, *given):
    """zz(const char *fs) with `body`, and a caller for each of `given`."""
    return fn(body, "const char *fs") + "".join(
        fn("zz(%s);" % x, name="caller%d" % n) for n, x in enumerate(given))


def program(body):
    return fn("GLuint p = glCreateProgram();\nGLuint v = compile(GL_VERTEX_SHADER, V);\n"
              "GLuint f = compile(GL_FRAGMENT_SHADER, F);\n" + body)


ATTACH = "glAttachShader(p, v); glAttachShader(p, f);\n"

# (what the case is, the C text, READ / UNRESOLVED / OWN, the programs)
CASES = [
    # a parameter
    ("both sources named", fn("link_program(V, F);"), READ, "VF"),
    ("a parameter, its callers", taking("link_program(V, fs);", "F", "G"), READ, "VF VG"),
    ("a parameter with a default", taking("if (!fs) fs = F;\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("a default, a caller not followed", taking("if (!fs) fs = F;\nlink_program(V, fs);", "load()"), UNRESOLVED, ""),
    ("set under if, a caller not followed", taking("if (c) fs = F;\nlink_program(V, fs);", "load()"), UNRESOLVED, ""),
    ("set in a block", taking("if (c) { x(); fs = F; }\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("set in the body of a for", taking("for (i = 0; i < n; i++) fs = F;\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("set behind &&", taking("c && (fs = F);\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("set in one case of a switch", taking("switch (c) { case 0: x(); fs = F; break;\ncase 1: link_program(V, fs); }", "G"),
     READ, "VF VG"),
    ("set after a goto past it", taking("if (c) goto out;\nfs = F;\nout:\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("set in an #if branch", taking("#ifdef X\nfs = F;\n#endif\nlink_program(V, fs);", "G"), READ, "VF VG"),
    ("always set", taking("fs = F;\nlink_program(V, fs);", "load()"), READ, "VF"),
    ("set further down the loop", taking("while (c) { link_program(V, fs); fs = F; }", "G"), READ, "VF VG"),
    ("a second loop after a first", taking("for (;;) x();\nfs = F;\nwhile (c) { link_program(V, fs); fs = G; }", "load()"),
     READ, "VF VG"),
    ("a loop without braces", taking("while (c) if (d) { link_program(V, fs); fs = F; }", "G"), READ, "VF VG"),
    ("a loop made by goto", taking("again:\nlink_program(V, fs);\nfs = F;\nif (c) goto again;", "G"), READ, "VF VG"),
    ("no caller", taking("link_program(V, fs);"), UNRESOLVED, ""),
    ("a caller in a macro", "#define RUN(x) zz(x)\n" + taking("link_program(V, fs);", "F"), UNRESOLVED, ""),
    ("called through a pointer", taking("link_program(V, fs);", "F") + fn("run(zz);", name="other"), UNRESOLVED, ""),
    ("a caller on one line", taking("link_program(V, fs);", "F")
     + "static void one(void) { zz(load()); }\n" + fn("x();", name="last"), UNRESOLVED, ""),
    ("a prototype is no caller", "static void zz(const char *fs);\n" + taking("link_program(V, fs);", "F"), READ, "VF"),
    # a local
    ("an initializer and an if", fn("const char *fs = F;\nif (c) fs = G;\nlink_program(V, fs);"), READ, "VF VG"),
    ("an initializer not followed", fn("const char *fs = load();\nif (c) fs = G;\nlink_program(V, fs);"), UNRESOLVED, ""),
    ("if and else", fn("const char *fs;\nif (c) fs = F; else fs = G;\nlink_program(V, fs);"), READ, "VF VG"),
    ("never set", fn("const char *fs;\nlink_program(V, fs);"), UNRESOLVED, ""),
    ("static, set after the link", fn("static const char *fs = F;\nlink_program(V, fs);\nfs = G;"), READ, "VF VG"),
    ("a buffer of a closed block", fn("{ static char fs[99]; fill(fs); }\n{ const char *fs = F; link_program(V, fs); }"),
     READ, "VF"),
    ("a block's own name over a buffer", fn("static char fs[99];\n{ const char *fs = F; link_program(V, fs); }"), READ, "VF"),
    ("moved on", fn("const char *fs = F;\nfs += 9;\nlink_program(V, fs);"), UNRESOLVED, ""),
    ("a variable of the file", "static const char *fs = F;\n" + fn("if (c) fs = G;\nlink_program(V, fs);"), UNRESOLVED, ""),
    # arrays
    ("an array", fn("static const char *const fs[] = { F, G };\nlink_program(V, fs[i]);"), READ, "VF VG"),
    ("an element set later", fn("const char *fs[] = { F, G };\nfs[1] = H;\nlink_program(V, fs[i]);"), UNRESOLVED, ""),
    ("an element set down the loop", fn("const char *fs[] = { F, G };\nwhile (c) { link_program(V, fs[i]); fs[k[0]] = H; }"),
     UNRESOLVED, ""),
    ("an element, another index", fn("const char *fs[2];\nfs[i] = F;\nfs[j] = G;\nlink_program(V, fs[i]);"), UNRESOLVED, ""),
    # tables of structs
    ("a table of programs", ARM + fn("static const struct arm t[] = { { V, F }, { W, G } };\nlink_program(t[i].vs, t[i].fs);"),
     READ, "VF WG"),
    ("a pointer with a default", ARM + "static const struct arm d[] = { { V, F } };\n"
     + fn("if (!a) a = d;\nlink_program(V, a->fs);", "const struct arm *a")
     + fn("static const struct arm e[] = { { V, G } };\nzz(e);", name="caller"), READ, "VF VG"),
    ("a default, a table not followed", ARM + "static const struct arm d[] = { { V, F } };\n"
     + fn("if (!a) a = d;\nlink_program(V, a->fs);", "const struct arm *a")
     + fn("static const struct arm e[] = { { V, load() } };\nzz(e);", name="caller"), UNRESOLVED, ""),
    ("a table of another function", ARM + fn("static const struct arm t[] = { { V, F } };", name="other")
     + fn("link_program(V, t[i].fs);"), UNRESOLVED, ""),
    ("an entry written to", ARM + "static const struct arm d[] = { { V, F } };\n"
     + fn("struct arm a = d[0];\na.fs = load();\nlink_program(V, a.fs);"), UNRESOLVED, ""),
    ("a table that is not const", ARM + fn("struct arm t[] = { { V, F } };\nfill(t);\nlink_program(V, t[0].fs);"),
     UNRESOLVED, ""),
    # glLinkProgram
    ("attached shaders", program(ATTACH + "glLinkProgram(p);"), READ, "VF"),
    ("another shader under if", program("if (c) f = compile(GL_FRAGMENT_SHADER, G);\n" + ATTACH + "glLinkProgram(p);"),
     READ, "VF VG"),
    ("a source given to a compiled shader", program("glShaderSource(f, 1, &s, 0);\n" + ATTACH + "glLinkProgram(p);"),
     UNRESOLVED, ""),
    ("a shader attached down the loop", program(ATTACH + "while (c) { glLinkProgram(p); glDetachShader(p, f);\n"
                                                "f = compile(GL_FRAGMENT_SHADER, G); glAttachShader(p, f); }"), UNRESOLVED, ""),
    ("a program of the caller's under if", fn("if (c) p = glCreateProgram();\nglAttachShader(p, compile_v());\n"
                                              "glLinkProgram(p);", "GLuint p"), UNRESOLVED, ""),
    ("a program linked again", fn("GLuint p = link_program(V, F);\nglLinkProgram(p);"), READ, "VF"),
    ("one of two programs linked again", fn("GLuint p = c ? link_program(V, F) : link_program(V, G);\nglLinkProgram(p);"),
     UNRESOLVED, "VF VG"),
    ("another shader, then linked again", fn("GLuint p = link_program(V, F);\nglAttachShader(p, f);\nglLinkProgram(p);"),
     UNRESOLVED, "VF"),
    # GLSL of gl_test.c's own, and one site beside another
    ("a run-time buffer", fn("static char fs[99];\nlink_program(V, fs);"), OWN, ""),
    ("a literal", fn("static const char *const fs = \"void\";\nlink_program(V, fs);"), OWN, ""),
    ("a source or a literal", fn("link_program(V, c ? F : \"void\");"), OWN, "VF"),
    ("an unread site beside read ones", fn("link_program(V, F);\nlink_program(V, load());"), UNRESOLVED, "VF"),
    ("a link outside any function", "#define L link_program(V, F)\n" + fn("x();"), UNRESOLVED, ""),
]


def main():
    g.gen_gl_test_tables = lambda: ({s: k for k, s in NAMES.items()}, {})
    bad = 0
    for what, text, state, programs in CASES:
        # the letters stand for symbols where they are a word of their own
        text = re.sub(r"(?<!#define )\b([VWFGH])\b", lambda m: NAMES[m.group(1)], text)
        pairs, arms, own, unresolved = g.gl_test_pairs(text)
        got = (UNRESOLVED if unresolved else OWN if own else READ, sorted({v + f for v, f, _ in pairs + arms}))
        if got != (state, programs.split()):
            bad += 1
            print("glsl2v3d_selftest: FAIL: %s: want %s %s, got %s %s %s"
                  % (what, state, programs.split(), got[0], got[1], unresolved))
    if bad:
        return 1
    print("glsl2v3d_selftest: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
