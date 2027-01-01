#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   gl_test_reader_selftest.py (the reader of gl_test.c's link sites, on C fixtures)
# gate-row: run: python3 -I tools/v3d/gl_test_reader_selftest.py
"""Self-test of tools/v3d/gl_test_reader.py on pieces of C. Nothing of
gl_test.c is read.

Run: python3 -I tools/v3d/gl_test_reader_selftest.py

Each case is a piece of C and what the reader must say of it. READ cases give
the programs (in the fixtures V, W are vertex sources and F, G, H fragment
sources, so "VF WG" is two programs) and, with OWN, that a site has GLSL of
the file's own. UNRESOLVED cases are the point of the file: in each, a value
can reach the link call that the text does not show, and the reader must say
"not read" for that site instead of naming the programs it does see.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gl_test_reader as r  # noqa: E402

NAMES = {"V": "gl_test_v_vs_src", "W": "gl_test_w_vs_src",
         "F": "gl_test_f_fs_src", "G": "gl_test_g_fs_src", "H": "gl_test_h_fs_src"}
LETTER = {v: k for k, v in NAMES.items()}

HELPERS = """
static GLuint compile(GLenum type, const char *src)
{
	GLuint s = glCreateShader(type);
	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	return s;
}
static GLuint link_program(const char *vs_src, const char *fs_src)
{
	GLuint vs = compile(GL_VERTEX_SHADER, vs_src);
	GLuint fs = compile(GL_FRAGMENT_SHADER, fs_src);
	GLuint prog;
	if (!vs || !fs)
		return 0;
	prog = glCreateProgram();
	glAttachShader(prog, vs);
	glAttachShader(prog, fs);
	glLinkProgram(prog);
	return prog;
}
"""
ARM = "struct arm { const char *name, *vs, *fs; int n; };\n"
TABLE = 'struct arm t[] = { { "a", V, F, 1 }, { "b", W, G, 2 } };\n'


def fn(body, params="void", name="zz"):
    return "static int %s(%s)\n{\n%s\n\treturn 0;\n}\n" % (name, params, body)


def attach(vs="GLuint v = compile(GL_VERTEX_SHADER, V);", fs="GLuint f = compile(GL_FRAGMENT_SHADER, F);", more=""):
    return fn("GLuint p = glCreateProgram();\n%s\n%s\n%s\nglAttachShader(p, v);\nglAttachShader(p, f);\n"
              "glLinkProgram(p);\nglUseProgram(p);" % (vs, fs, more))


READ = [
    ("two symbols", fn("link_program(V, F);"), "VF"),
    ("a ternary", fn("link_program(V, p ? F : G);"), "VF VG"),
    ("two ternaries on one plain condition choose together",
     fn("link_program(p ? V : W, p ? F : G);"), "VF WG"),
    ("two ternaries on two conditions do not", fn("link_program(p ? V : W, q ? F : G);"), "VF VG WF WG"),
    ("an array of sources", fn("const char *const fs[2] = { F, G };\nlink_program(V, fs[p]);"), "VF VG"),
    ("a table of programs, its struct written in place",
     fn('struct { const char *name, *vs, *fs; } t[] = { { "a", V, F }, { "b", W, G } };\n'
        "for (int p = 0; p < (int)(sizeof(t) / sizeof(t[0])); p++)\n\tlink_program(t[p].vs, t[p].fs);"), "VF WG"),
    ("a table of programs, its struct declared apart",
     ARM + fn("static const " + TABLE + "link_program(t[p].vs, t[p].fs);"), "VF WG"),
    ("one member of a table", ARM + fn("static const " + TABLE + "link_program(V, t[p].fs);"), "VF VG"),
    ("a pointer to a row", ARM + fn("static const " + TABLE + "const struct arm *a = &t[p];\n"
                                     "link_program(a->vs, a->fs);\nuse(a->n);"), "VF WG"),
    ("another member of the table is written",
     ARM + fn(TABLE + "t[0].n = 3;\nlink_program(t[p].vs, t[p].fs);"), "VF WG"),
    ("a table handed to a function of the file that only reads it",
     ARM + fn("return p[0].n;", "const struct arm *p", "peek") + fn(TABLE + "peek(t);\nlink_program(V, t[p].fs);"),
     "VF VG"),
    ("a parameter, at its calls", fn("link_program(V, fs);", "const char *fs") + fn("zz(F);\nzz(G);", name="a"), "VF VG"),
    ("two parameters of one call choose together",
     fn("return link_program(v, f);", "const char *v, const char *f", "mk") + fn("mk(V, F);\nmk(W, G);"), "VF WG"),
    ("a table handed in through a parameter, a row written by a macro",
     ARM + fn("GLuint v = compile(GL_VERTEX_SHADER, V);\nfor (int a = 0; a < n; a++) {\n"
              "\tGLuint f = compile(GL_FRAGMENT_SHADER, arm[a].fs);\n\tGLuint p;\n\tp = glCreateProgram();\n"
              "\tglAttachShader(p, v);\n\tglAttachShader(p, f);\n\tglLinkProgram(p);\n}", "const struct arm *arm, int n", "run")
     + "#define ROW(x) { #x, gl_test_##x##_vs_src, gl_test_##x##_fs_src, 0 }\n"
     + fn("static const struct arm arm[] = { { \"f\", V, F, 0 }, ROW(g) };\n"
          "return run(arm, (int)(sizeof(arm) / sizeof(arm[0])));", name="a"), "VF VG"),
    ("glLinkProgram, through the shaders attached", attach(), "VF"),
    ("a shader given its source by glShaderSource",
     attach(fs="const char *src = G;\nGLuint f = glCreateShader(GL_FRAGMENT_SHADER);\nglShaderSource(f, 1, &src, NULL);"),
     "VG"),
    ("a shader compiled from a ternary", attach(fs="GLuint f = compile(GL_FRAGMENT_SHADER, k ? F : G);"), "VF VG"),
    ("a variable set in two places has both values, whichever runs",
     fn("const char *fs = F;\nif (x)\n\tfs = G;\nlink_program(V, fs);"), "VF VG"),
    ("a variable set after the call, in a loop, counts",
     fn("const char *fs = F;\nfor (;;) {\n\tlink_program(V, fs);\n\tfs = G;\n}"), "VF VG"),
    ("a variable of the file, set in another function",
     "static const char *cur = F;\n" + fn("cur = G;", name="set") + fn("link_program(V, cur);"), "VF VG"),
    ("a function printed by another name of printk",
     "#define pr_info printk\n" + ARM + fn(TABLE + "pr_info(\"%s\", t[0].name);\nlink_program(V, t[p].fs);"), "VF VG"),
]

OWN = [
    ("a buffer the case fills", fn("static char src[64];\nfill(src, sizeof(src));\nlink_program(V, src);"), ""),
    ("a string constant", fn("static const char *const fs = \"void main() {}\";\nlink_program(V, fs);"), ""),
    ("an array of char of the file", "static const char own_fs[] = \"void main() {}\";\n" + fn("link_program(V, own_fs);"), ""),
    ("a buffer or a symbol", fn("static char src[64];\nlink_program(V, n > 0 ? src : F);"), "VF"),
    ("a table of strings", fn('struct { const char *vs, *fs; } t[] = { { "a", "b" } };\nlink_program(t[0].vs, t[0].fs);'), ""),
]

UNRESOLVED = [
    ("a table handed to a function the file does not define",
     fn("struct { const char *vs; const char *fs; } t[] = { { V, F } };\nfill(t);\nlink_program(V, t[0].fs);")),
    ("the same, the struct with a tag written in place",
     fn("struct a { const char *vs; const char *fs; } t[] = { { V, F } };\nfill(t);\nlink_program(V, t[0].fs);")),
    ("a member written through a nested index",
     fn("struct { const char *vs; const char *fs; } t[] = { { V, F } };\nt[k[0]].fs = load();\nlink_program(V, t[0].fs);")),
    ("a table handed to a function of the file that writes it",
     ARM + fn("p[0].fs = G;", "struct arm *p", "fill") + fn(TABLE + "fill(t);\nlink_program(V, t[p].fs);")),
    ("a table written through a pointer to a row",
     ARM + fn(TABLE + "struct arm *a = &t[1];\na->fs = H;\nlink_program(V, t[p].fs);")),
    ("a row replaced as a whole", ARM + fn(TABLE + "t[0] = other;\nlink_program(V, t[p].fs);")),
    ("a row replaced through a pointer", ARM + fn(TABLE + "struct arm *a = t;\n*a = other;\nlink_program(V, t[p].fs);")),
    ("a table handed to memcpy", ARM + fn(TABLE + "memcpy(t, other, sizeof(t));\nlink_program(V, t[p].fs);")),
    ("a table whose rows name their members",
     ARM + fn("struct arm t[] = { { .fs = F, .vs = V } };\nlink_program(t[p].vs, t[p].fs);")),
    ("a table with an array before the member, whose rows may leave out its braces",
     fn("struct { const char *alt[2]; const char *fs; } t[] = { { G, H, F } };\nlink_program(V, t[p].fs);")),
    ("a table a function returns a pointer to",
     ARM + "static " + TABLE + "static struct arm *rows(void)\n{\n\treturn t;\n}\n" + fn("link_program(V, t[p].fs);")),
    ("a table another table points to", ARM + fn(TABLE + "struct arm *all[] = { t };\nlink_program(V, t[p].fs);")),
    ("a table written through arithmetic on its name", ARM + fn(TABLE + "(t + 1)->fs = H;\nlink_program(V, t[p].fs);")),
    ("a table kept in a variable of the file that another function writes through",
     ARM + "static struct arm *cur;\n" + fn("cur->fs = H;", name="poke") + fn(TABLE + "cur = t;\nlink_program(V, t[p].fs);")),
    ("a source in a member set after the declaration",
     fn("struct { const char *fs; } one;\none.fs = F;\nlink_program(V, one.fs);")),
    ("an array of sources handed to a function the file does not define",
     fn("const char *fs[2] = { F, G };\nshuffle(fs);\nlink_program(V, fs[p]);")),
    ("an array of sources with an element written", fn("const char *fs[2] = { F, G };\nfs[1] = load();\nlink_program(V, fs[p]);")),
    ("an array of sources written through a pointer",
     fn("const char *fs[2] = { F, G };\nconst char **q = fs;\nq[0] = load();\nlink_program(V, fs[p]);")),
    ("a variable whose address is taken", fn("const char *fs = F;\nget(&fs);\nlink_program(V, fs);")),
    ("a variable that is stepped", fn("const char *fs = F;\nfs++;\nlink_program(V, fs);")),
    ("a variable with one value the reader follows and one it does not",
     fn("const char *fs = F;\nif (x)\n\tfs = load();\nlink_program(V, fs);")),
    ("a variable of the file set to something not read in another function",
     "static const char *cur = F;\n" + fn("cur = load();", name="set") + fn("link_program(V, cur);")),
    ("a variable of the file declared through parentheses, set in another function",
     "static const char *(cur) = F;\n" + fn("cur = load();", name="set") + fn("link_program(V, cur);")),
    ("a variable a macro of the function can set",
     "#define SWAP() (fs = load())\n" + fn("const char *fs = F;\nSWAP();\nlink_program(V, fs);")),
    ("a variable handed to a macro", "#define TAKE(x) ((x) = load())\n" + fn("const char *fs = F;\nTAKE(fs);\nlink_program(V, fs);")),
    ("a value that comes through a macro", "#define PICK(a) (a)\n" + fn("link_program(V, PICK(F));")),
    ("a value a call returns", fn("link_program(V, pick());")),
    ("a parameter one caller gives something not read",
     fn("link_program(V, fs);", "const char *fs") + fn("zz(F);\nzz(load());", name="a")),
    ("a parameter of a function that is also used as a pointer",
     fn("link_program(V, fs);", "const char *fs") + fn("zz(F);\ncb = zz;", name="a")),
    ("a parameter of a function a macro calls",
     "#define CALL(x) zz(x)\n" + fn("link_program(V, fs);", "const char *fs") + fn("zz(F);\nCALL(G);", name="a")),
    ("a parameter that is also set in the function",
     fn("if (x)\n\tfs = load();\nlink_program(V, fs);", "const char *fs") + fn("zz(F);", name="a")),
    ("a shader handed to a function", attach(more="tweak(f);")),
    ("a shader whose handle is copied", attach(more="GLuint g = f;\nglShaderSource(g, 1, &other, NULL);")),
    ("a shader given a source in a form not followed", attach(more="glShaderSource(f, 2, parts, NULL);")),
    ("a shader given a second source the reader cannot read",
     attach(more="const char *s2 = load();\nglShaderSource(f, 1, &s2, NULL);")),
    ("a program whose handle is copied", attach(more="GLuint q = p;\nglAttachShader(q, extra);")),
    ("a program handed to a function", attach(more="add_shaders(p);")),
    ("a program that is a parameter",
     fn("glAttachShader(p, compile(GL_VERTEX_SHADER, V));\nglLinkProgram(p);", "GLuint p")),
    ("a program linked again after link_program", fn("GLuint p = link_program(V, F);\nglLinkProgram(p);")),
    ("a program with a shader detached", attach(more="glDetachShader(p, f);")),
    ("a shader attached through an expression", attach(more="glAttachShader(p, k ? f : other);")),
    ("a link in a macro", "#define LINK() link_program(V, F)\n" + fn("LINK();")),
    ("link_program used as a pointer", fn("make = link_program;\nmake(V, F);")),
    ("a link call with one argument too many", fn("link_program(V, F, G);")),
    ("a fragment source linked as the vertex shader", fn("link_program(F, V);")),
    ("a symbol the file declares itself", "static const char gl_test_f_fs_src[] = \"x\";\n" + fn("link_program(V, F);")),
    ("a bracket that is never closed", fn("link_program(V, F);\nif (x) {")),
    ("a function defined twice, its parameter read",
     fn("link_program(V, fs);", "const char *fs") + fn("link_program(V, fs);", "const char *fs") + fn("zz(F);", name="a")),
]


def say(text):
    """(programs as "VF WG", sites with GLSL of the file's own, sites not
    read plus the problems of the text as a whole)."""
    for k, v in NAMES.items():
        text = r.re.sub(r"(?<![\w\"])%s(?![\w\"])" % k, v, text)
    sites, problems = r.read(HELPERS + text)
    progs, own, unread = set(), 0, len(problems)
    for s in sites:
        kinds = {v.kind for p in s.programs for v in p}
        if kinds - {"sym", "own"}:
            unread += 1
            continue
        own += "own" in kinds
        progs |= {LETTER[a.name] + LETTER[b.name] for a, b in s.programs if a.kind == b.kind == "sym"}
    return " ".join(sorted(progs)), own, unread


def main():
    bad = []
    for title, text, want in READ:
        got = say(text)
        if got != (want, 0, 0):
            bad.append("read: %s: programs %r, own %d, not read %d; want %r, 0, 0" % ((title,) + got + (want,)))
    for title, text, want in OWN:
        got = say(text)
        if got[0] != want or not got[1] or got[2]:
            bad.append("own: %s: programs %r, own %d, not read %d; want %r, own, 0" % ((title,) + got + (want,)))
    for title, text in UNRESOLVED:
        got = say(text)
        if not got[2]:
            bad.append("unresolved: %s: read as programs %r, own %d; want a site not read" % ((title,) + got[:2]))
    # a site not read is that site only: the one beside it is still read, and
    # what the function's other sites are does not speak for it
    got = say(fn("static char src[64];\nlink_program(V, src);\nlink_program(V, load());\nlink_program(W, G);"))
    if got != ("WG", 1, 1):
        bad.append("three sites, one of each kind: got %r, want ('WG', 1, 1)" % (got,))
    # the helpers are checked, not believed: link_program with its halves swapped
    swapped = HELPERS.replace("compile(GL_VERTEX_SHADER, vs_src)", "compile(GL_VERTEX_SHADER, fs_src)")
    if not r.read(swapped + fn("link_program(gl_test_v_vs_src, gl_test_f_fs_src);"))[1]:
        bad.append("a link_program that compiles its second argument as the vertex shader is taken as read")
    for b in bad:
        print("gl_test_reader_selftest: FAIL: %s" % b)
    if not bad:
        print("gl_test_reader_selftest: ok")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
