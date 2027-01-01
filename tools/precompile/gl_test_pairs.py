#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The source list's gl_test programs (tools/shaders/precompiled.list, apps
# gl_test and gl_test_es100) are what gl_test.c links, read out of its text
# by glsl2v3d.py's reader: a case that links a new program and a list that
# was not told fail here, not as a miss on a board.
# gate-row: row: tools   precompiled.list gl_test pairs == what gl_test.c links
# gate-row: run: python3 tools/precompile/gl_test_pairs.py --check
"""The programs gl_test links, as the `pair` lines of tools/shaders/precompiled.list.

gl_test.c is the one sample whose programs can be read out of the repository
mechanically, and tools/v3d/glsl2v3d.py already does it (`gl_test_pairs`, its
pairing rule 1: every link site read by tools/v3d/gl_test_reader.py, and the
symbols mapped to files through gen_gl_test_shaders.py's ENTRIES). This
script reuses that reader rather than keeping a second one, and turns its
answer into the list's two gl_test apps:

  app gl_test         the default build: each program with the sources
                      gl_test_shaders.h carries (thirteen are #version 450,
                      which only the table images can serve);
  app gl_test_es100   the GL_TEST_ES100 build, which every image with the
                      in-process compiler takes (gl_test.c: CONFIG_YAKOGL_
                      SHADERC_ONLINE selects it): each program with its
                      sources swapped for their ES 1.00 twins (ES100_TWINS).

The list is a set of programs: its order says nothing, and --check does not
look at it. Printed, the pairs the list already has keep the list's order and
the new ones follow, so that a regenerated list differs from the old one only
where gl_test.c does.

  gl_test_pairs.py            print both apps' pair lines
  gl_test_pairs.py --check    exit 1 unless precompiled.list holds exactly them

The programs include those whose fragment shaders are handed to the linking
function in a table of structs (gl_test 193 and 194, offarm_run). A link site
with a half that is GLSL of gl_test.c's own (a buffer the case fills while it
runs, a string constant) is printed on stderr: no pair names that program and
none can, so an image with no shader compiler cannot build it at all. A site
the reader cannot read fails --check: a program nobody read is a program the
list may lack.

The generated headers are the only GLSL text gl_test compiles, and this
script says so: it stops if gl_test.c declares a GLSL literal of its own,
because a source the reader cannot see is a source no list can name. That is
how gl_test 181, 182, 183 and 188 to 192 came to have no precompiled row --
their sources were C strings inside gl_test.c until they became
tools/shaders/gltest/.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
LIST = os.path.join(REPO, "tools", "shaders", "precompiled.list")
sys.path.insert(0, os.path.join(REPO, "tools", "v3d"))
import glsl2v3d  # noqa: E402  (gl_test_pairs, gen_gl_test_tables)

APPS = ("gl_test", "gl_test_es100")


def derived():
    """{app: [(vs, fs)]} from gl_test.c, the sites with GLSL of its own, and
    the sites the reader cannot read."""
    _, twins = glsl2v3d.gen_gl_test_tables()
    pairs, arms, own, unresolved = glsl2v3d.gl_test_pairs()
    out = {a: [] for a in APPS}
    for vs, fs, how in pairs + arms:
        # gl_test_pairs lists each twin pair right after its original; the
        # GL_TEST_ES100 build is derived here from the originals instead, so
        # that a program with no twin appears in both apps.
        if how.endswith("GL_TEST_ES100 twins"):
            continue
        for app, p in (("gl_test", (vs, fs)), ("gl_test_es100", (twins.get(vs, vs), twins.get(fs, fs)))):
            if p not in out[app]:
                out[app].append(p)
    return out, own, unresolved


def listed():
    """{app: [(vs, fs)]} as precompiled.list has them."""
    out = {a: [] for a in APPS}
    app = None
    for line in open(LIST):
        f = line.split("#", 1)[0].split()
        if not f:
            continue
        if f[0] == "app":
            app = f[1]
        elif f[0] == "pair" and app in out:
            out[app].append((f[1], f[2]))
    return out


def inline_literals():
    """Symbols gl_test.c declares as its own GLSL string literal.

    A source written as a C literal is invisible to the reader, so it can
    never become a `pair` line: the cases whose sources were literals had no
    precompiled row, and a draw asked for a program the image never built.
    Every GLSL source gl_test compiles is in a generated header instead.
    """
    lines = open(glsl2v3d.GL_TEST_C).read().split("\n")
    out, i = [], 0
    while i < len(lines):
        m = re.match(r"^static const char \*?(\w*_src)\[\]\s*=\s*(.*)$", lines[i])
        if not m:
            i += 1
            continue
        body, j = m.group(2), i
        while not body.rstrip().endswith(";"):
            j += 1
            body += "\n" + lines[j]
        if '"' in body:
            out.append(m.group(1))
        i = j + 1
    return sorted(out)


def main():
    literals = inline_literals()
    if literals:
        print("gl_test_pairs: gl_test.c declares %d GLSL literal(s) of its own: %s; "
              "a source the reader cannot see is a source no list can name -- move it to "
              "tools/shaders/ and name it in gen_gl_test_shaders.py's ENTRIES"
              % (len(literals), ", ".join(literals[:6])), file=sys.stderr)
        return 1
    want, own, unresolved = derived()
    for x in own:
        print("gl_test_pairs: no pair: %s" % x, file=sys.stderr)
    for u in unresolved:
        print("gl_test_pairs: unresolved: %s" % u, file=sys.stderr)
    have = listed()
    if "--check" not in sys.argv[1:]:
        for app in APPS:
            print("app %s" % app)
            kept = [p for p in dict.fromkeys(have[app]) if p in want[app]]
            for vs, fs in kept + [p for p in want[app] if p not in kept]:
                print("pair %s %s" % (vs, fs))
        return 1 if unresolved else 0
    if unresolved:
        print("gl_test_pairs: %d link site(s) of gl_test.c are not read, so the list cannot be checked; "
              "write the site in a shape tools/v3d/gl_test_reader.py reads" % len(unresolved))
        return 1
    bad = [a for a in APPS if set(have[a]) != set(want[a]) or len(have[a]) != len(set(have[a]))]
    for app in bad:
        extra = [p for p in have[app] if p not in want[app]]
        missing = [p for p in want[app] if p not in have[app]]
        twice = [p for p in dict.fromkeys(have[app]) if have[app].count(p) > 1]
        print("gl_test_pairs: app %s: listed %d, gl_test.c links %d; not linked: %s; not listed: %s; listed twice: %s"
              % (app, len(have[app]), len(want[app]), extra[:4], missing[:4], twice[:4]))
    if bad:
        print("gl_test_pairs: precompiled.list is not what gl_test.c links; "
              "regenerate its gl_test apps with tools/precompile/gl_test_pairs.py")
        return 1
    print("gl_test_pairs: precompiled.list holds the %s pairs gl_test.c links (%s)"
          % ("+".join(str(len(want[a])) for a in APPS), ", ".join(APPS)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
