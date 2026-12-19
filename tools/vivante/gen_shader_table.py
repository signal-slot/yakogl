#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The shader-table generator's two guards, both of which exist because the
# table it writes SHIPS. One: a directory under tools/shaders/ it was never
# told about is a failure rather than rows nobody reviewed -- cts-runner's
# 13 GPU-hanging wedge probes lived there, and a regeneration would have
# shipped them. Two: the row comparison the rebuild refusal rests on,
# exercised against the committed table so that a parser which has drifted
# from the emitted shape fails here rather than reporting "nothing changed".
# gate-row: row: tools   shader-table generator guards
# gate-row: run: python3 tools/vivante/gen_shader_table.py --self-test
"""gen_shader_table.py - the offline shader table for the Vivante GC7000 backend.

Runs glsl2vivante.py's translation + etna_shc over every shader under
yakogl/tools/shaders and writes tests/reference/vivante_blobs.rs: the same table
type the PowerVR offline path uses (ShcBlob, looked up by the SHA-256 of the
GLSL source text), with the GC7000 instruction words and the register wiring
(ShcViv) in place of USC and its PowerVR metadata.

Two differences from the PowerVR table (tests/reference/blobs.rs, written by
`yakogl-tools glsl2usc`):
  - no blend variants: blending and colour masks are PE state on this GPU, so
    a fragment shader has one binary (blend_key 0), and a second one only if
    it reads gl_FrontFacing, which is compiled in here (see below);
  - the input list is the whole tools/shaders tree rather than a hand-kept
    order, because there is no variant matrix to keep deterministic.

It also writes tests/reference/gc_clear_shader.rs: etna's two internal
shaders for the backend's clear quad (tools/shaders/internal/clear.*), as
the same ShcShader the table holds -- reference material, which
tests/internal_programs.rs holds the backend's own pair to (our compiler's,
src/vivante/internal.rs, made by `yakogl-precompile --internal`).

This is the Rust port of the C generator this branch syncs from (upstream
tools/vivante/gen_shader_table.py, which wrote vivante_shader_blobs.c and
src/vivante/gc_clear_shader.h). The reflection half is unchanged; only the
emitters below the "Rust emitters" banner differ, and they follow the
conventions of the generated PowerVR table, tests/reference/blobs.rs.

Usage:
  ETNA_SHC=<mesa>/build-etnaviv/src/gallium/drivers/etnaviv/etna_shc \\
      python3 tools/vivante/gen_shader_table.py

The same rows for another GPU (`--st`, see GPU_ST and main_st): the
committed table's rows compiled for the STM32MP257F's ids, written to
tests/reference/vivante_blobs_st.rs; `--st --check` regenerates that file in
memory and compares it byte for byte (exit 2, a gap, when there is no
etna_shc: $ETNA_SHC, or $MESA_ETNA_TREE's build-etnaviv). The i.MX8MP table
is never written by `--st`.
"""
import os
import re
import sys
import json
import shutil
import hashlib
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import es100 as u            # noqa: E402  (GLSL type table, ES 1.00 helpers)
import glsl2vivante as v     # noqa: E402  (the translation + etna_shc driver)

SHADERS = os.path.join(HERE, "..", "shaders")

# Directories under tools/shaders/ whose shaders belong in the SHIPPED table,
# and the ones that are deliberately not table rows.
#
# An allowlist and not a denylist, because the failure it prevents is silent
# in both directions. The walk in main() takes every .vert and .frag it finds,
# so a directory added for some other purpose becomes rows in a table that
# ships in a product image, and nobody reviewing that directory would think to
# look here. cts-runner's wedge probes are exactly that: 13 shaders written to
# HANG A GPU (wedge_probe/steps/s08..s36.vert, a_many_temps,
# b_many_instructions, d60/d70_temps, consume_v_color) which a regeneration
# would have shipped. Found 2026-09-22 while the rebuild was being prepared,
# before any of them reached a table.
#
# So a new directory FAILS rather than being guessed either way. The
# allowlist is the `dir` lines of tools/shaders/precompiled.list, the source
# list every table generator reads: a directory with the `gc7000` role ships
# here; one with any other (`internal`: the clear shaders, compiled into the
# backend; `-`: offarm/, the PowerVR measurement series of gl_test 193, which
# the GC7000 runs in an online image only) is accounted for and not a row;
# one with no line fails, and the failure says to add it there.
SOURCE_LIST = os.path.join(SHADERS, "precompiled.list")


def parse_dirs(lines, where):
    """{directory: [roles]} from the `dir DIR ROLE...` lines among `lines`
    ("" for tools/shaders itself, which the list spells `.`). The list's
    syntax is at its head; its Rust reader (tools/precompile/src/list.rs)
    checks the rest of it."""
    out = {}
    for n, line in enumerate(lines, 1):
        fields = line.split("#", 1)[0].split()
        if not fields or fields[0] != "dir":
            continue
        if len(fields) < 3:
            raise SystemExit("%s:%d: `dir DIR ROLE...` needs a directory and a role" % (where, n))
        d = "" if fields[1] == "." else fields[1].rstrip("/")
        if d in out:
            raise SystemExit("%s:%d: dir '%s' is listed twice" % (where, n, fields[1]))
        out[d] = [r for r in fields[2:] if r != "-"]
    if not out:
        raise SystemExit("%s: no `dir` lines; the allowlist would be empty" % where)
    return out


def list_dirs(path=SOURCE_LIST):
    with open(path) as f:
        return parse_dirs(f, path)


_LIST_DIRS = list_dirs()
TABLE_DIRS = {d for d, roles in _LIST_DIRS.items() if "gc7000" in roles}
NOT_TABLE_DIRS = set(_LIST_DIRS) - TABLE_DIRS


def tool_identity():
    """Who compiled this table: the etna_shc binary and glslang's version.

    `etna_shc` is built from a Mesa tree and has no version string, so its
    identity is the digest of the binary. `glslangValidator` is a release and
    prints one.

    This exists because a regeneration on this host produced 339 rows and
    changed 308 of the 324 that already existed, and nothing in the table said
    which toolchain had built the committed one -- so "the reference" and "what
    my machine produces" were indistinguishable by reading the file.
    """
    ident = {}
    try:
        with open(v.ETNA_SHC, "rb") as f:
            ident["etna_shc"] = hashlib.sha256(f.read()).hexdigest()
    except OSError as e:
        ident["etna_shc"] = "unreadable (%s)" % e.__class__.__name__
    try:
        r = subprocess.run([v.GLSLANG, "--version"], capture_output=True, text=True)
        first = (r.stdout or r.stderr).strip().splitlines()
        ident["glslang"] = first[0][:80] if first else "no version line"
    except OSError as e:
        ident["glslang"] = "unreadable (%s)" % e.__class__.__name__
    return ident


# One row of the emitted table, for comparing a rebuild against the committed
# file row by row. The generator writes this shape, so parsing it back is
# reading its own output rather than guessing at someone else's.
#
# The pattern consumes no newline on either side. An earlier version anchored
# on `\n    ShcBlob {` and ended with `},\n`, which ate the newline the NEXT
# row needed to match -- so it found every other row, reported "changed []"
# for a table whose rows had changed, and the refusal below would never have
# fired. Caught by the sensitivity test rather than by reading it.
ROW_RE = re.compile(r"    ShcBlob \{\n(.*?)\n    \},", re.S)
ROW_NAME_RE = re.compile(r'name: "(.*?)\\0"')


# `static CODE_<n>: [u32; N] = [ ... ];` and the reference to it inside a row.
CODE_DEF_RE = re.compile(r"static (CODE_\d+|[A-Z_]*CODE_[A-Z0-9_]+): \[u32; \d+\] = \[(.*?)\];", re.S)
CODE_REF_RE = re.compile(r"(CODE_\d+|[A-Z_]*CODE_[A-Z0-9_]+)\.as_ptr\(\)")
# Every numbered array a row points at: its code, its constant file (CC_,
# CD_) and its uniform reflection (UNI_). A ShcUniform line holds no `];`.
SYM_DEF_RE = re.compile(r"static ((?:CODE|CC|CD|UNI)_[A-Z0-9_]+): \[[^;]*; \d+\] = \[(.*?)\];", re.S)
SYM_REF_RE = re.compile(r"((?:CODE|CC|CD|UNI)_[A-Z0-9_]+)\.as_ptr\(\)")


def rows_that_change(old_text, new_text):
    """(reproduced, changed, added, removed) between two emitted tables.

    Keyed by the row's name, so a reordering is not counted as a change and a
    row that moved is compared with itself.

    **A row's `CODE_<n>` symbol is resolved to the instruction words it names
    before comparing.** The index is positional: adding one source near the
    front renumbers every constant after it, so comparing the row text alone
    reported `color_uv.vert` as CHANGED when its only difference was
    `CODE_1` becoming `CODE_2` and its 4 words were identical. That read as
    "0 of 324 reproduced" -- a toolchain verdict drawn from the emitter's
    numbering. Measured 2026-09-22, and the third instrument of mine that day
    to name what it could see and treat the rest as one thing.

    The same for the row's other arrays (`UNI_<n>`, `CC_<n>`, `CD_<n>`):
    until 2026-11-07 only the code symbol was resolved, so the 95 rows the
    `--append` blocks left numbered from 330 up read as changed against a
    full emit that numbers them from 0, with every word and every uniform
    equal (found by `--st`, whose i.MX8MP compile remakes all 234 rows).
    """
    def rows(text):
        sym = {m.group(1): " ".join(m.group(2).split()) for m in SYM_DEF_RE.finditer(text)}
        out = {}
        for m in ROW_RE.finditer(text):
            body = m.group(1)
            n = ROW_NAME_RE.search(body)
            if not n:
                continue
            body = SYM_REF_RE.sub(lambda r: r.group(1).split("_")[0] + "[" + sym.get(r.group(1), "?") + "]", body)
            out[n.group(1)] = body
        return out

    old, new = rows(old_text), rows(new_text)
    same = sorted(k for k in old if k in new and old[k] == new[k])
    changed = sorted(k for k in old if k in new and old[k] != new[k])
    return same, changed, sorted(set(new) - set(old)), sorted(set(old) - set(new))


def stray_dirs(found):
    """Directories holding shaders that this generator was never told about.

    `found` maps a directory relative to tools/shaders ("" for the root) to
    the shader files in it. Separate from main() so that the check has a
    self-test: a scan that cannot fail says nothing when it passes.
    """
    return sorted(set(found) - TABLE_DIRS - NOT_TABLE_DIRS)


def _self_test():
    """The allowlist catches a stray directory and spares the known ones."""
    allowed = {"": ["a.vert"], "es100": ["b.frag"], "internal": ["clear.vert"]}
    assert stray_dirs(allowed) == [], "a known directory was flagged"

    # The allowlist is read from the list: its two directories that are not
    # rows must be read as such (a list line that lost its role would ship
    # the clear shaders or the PowerVR-only series), and a synthetic list must
    # be read role by role.
    assert {"internal", "offarm"} <= NOT_TABLE_DIRS and not ({"internal", "offarm"} & TABLE_DIRS), \
        "the list's internal/ and offarm/ read as table directories: %r" % sorted(TABLE_DIRS)
    assert {"", "es100", "es300"} <= TABLE_DIRS, "the list's table directories read wrong: %r" % sorted(TABLE_DIRS)
    synth = ["dir . gc7000  # root", "dir a gc7000", "dir b -", "dir c internal", "src x.vert"]
    assert parse_dirs(synth, "synthetic") == {"": ["gc7000"], "a": ["gc7000"], "b": [], "c": ["internal"]}, \
        "a synthetic list's dir lines read wrong: %r" % parse_dirs(synth, "synthetic")

    with_probe = dict(allowed)
    with_probe["wedge_probe"] = ["a_many_temps.vert"]
    with_probe["wedge_probe/steps"] = ["s08.vert"]
    assert stray_dirs(with_probe) == ["wedge_probe", "wedge_probe/steps"], \
        "the shape that would have shipped 13 GPU-hanging shaders was not flagged"

    # And the real tree, which is the only check that stays true as the tree
    # changes: whatever is on disk today must be accounted for.
    on_disk = {}
    for d, _, files in os.walk(SHADERS):
        for f in files:
            if f.endswith((".vert", ".frag")):
                rel = os.path.relpath(d, SHADERS)
                on_disk.setdefault("" if rel == "." else rel, []).append(f)
    assert on_disk, "no shaders found under tools/shaders; this check would pass vacuously"
    real = stray_dirs(on_disk)
    if real:
        raise SystemExit("gen_shader_table --self-test: unaccounted directory(s) on disk: %s\n"
                         "The generator would refuse a rebuild. Give them a `dir` line in "
                         "tools/shaders/precompiled.list, or move test material out of tools/shaders/."
                         % ", ".join(real))
    print("gen_shader_table: allowlist self-test ok (%d directories accounted for)" % len(on_disk))

    # The row comparison the rebuild refusal rests on. Synthetic first, so the
    # check is shown to FAIL on a changed row -- an earlier pattern here found
    # every other row and reported "changed []" for a table whose rows had
    # changed, which would have made the refusal unreachable.
    a = ('\n    ShcBlob {\n        name: "a.vert\\0",\n        code: [1, 2],\n    },'
         '\n    ShcBlob {\n        name: "b.frag\\0",\n        code: [3],\n    },\n')
    b = ('\n    ShcBlob {\n        name: "a.vert\\0",\n        code: [1, 2],\n    },'
         '\n    ShcBlob {\n        name: "b.frag\\0",\n        code: [9],\n    },'
         '\n    ShcBlob {\n        name: "c.vert\\0",\n        code: [7],\n    },\n')
    same, changed, added, removed = rows_that_change(a, b)
    assert (same, changed, added, removed) == (["a.vert"], ["b.frag"], ["c.vert"], []), \
        "the row comparison does not see a changed row: %r" % ((same, changed, added, removed),)
    assert rows_that_change(b, a)[3] == ["c.vert"], "a removed row is not seen"

    # And on the real table, because a parser that stops matching the emitted
    # shape would report "0 rows, nothing changed" and pass.
    if os.path.exists(OUT_TABLE):
        with open(OUT_TABLE) as f:
            committed = f.read()
        same, changed, added, removed = rows_that_change(committed, committed)
        assert len(same) > 100, \
            "only %d rows parsed from the committed table; the emitted shape has moved" % len(same)
        assert not (changed or added or removed), "the committed table is not identical to itself"
        print("gen_shader_table: %d committed rows parse; row comparison ok" % len(same))
        # --remove on the real table: es300/ leaves, every other row stays.
        cut, dropped = remove_rows(committed, lambda n: n.startswith("es300/"))
        same2, changed2, added2, removed2 = rows_that_change(committed, cut)
        assert dropped and sorted(removed2) == sorted(dropped) and not (changed2 or added2), \
            "--remove changed other rows: %r" % ((changed2, added2, removed2, dropped),)
        assert len(same2) == len(same) - len(dropped) and "es300/" not in cut.split("pub static")[0], \
            "--remove left es300/ rows or header lines behind"
        print("gen_shader_table: --remove of es300/ keeps the other %d rows" % len(same2))
        # --st reads the committed rows back (committed_rows) and counts the
        # words that differ (words_that_differ) the way the test does; the
        # ST table, when it exists, holds exactly the i.MX8MP's rows.
        assert words_that_differ([1, 2, 3], [1, 9, 3, 4]) == 2 and words_that_differ([], [7]) == 1, \
            "words_that_differ does not count a changed word and a longer program as it should"
        rows = committed_rows(committed)
        assert len(rows) == len(same), \
            "committed_rows reads %d rows where rows_that_change sees %d" % (len(rows), len(same))
        assert all(len(r["sha256"]) == 32 and r["code"] for r in rows), "a committed row has no key or no code"
        assert all((r["key"] == KEY_FRONT_FLIPPED) == r["name"].endswith(" @front_cw") for r in rows), \
            "a row's blend key does not follow its @front_cw name"
        # The stored sources are the rows' texts: each hashes to its row's key
        # (what --st compiles from), and the literal decoder is exact.
        assert _unquote('a\\\\b\\"c\\nd') == 'a\\b"c\nd', "the string-literal decoder is wrong"
        srcs = committed_sources(committed)
        assert len(srcs) == len(rows), "%d source entries for %d rows" % (len(srcs), len(rows))
        # (a ` @front_cw` row stores the negated text under its base row's key)
        key_of = {r["name"]: hashlib.sha256(t.encode()).digest() for r, (_, t) in zip(rows, srcs)}
        stale = [r["name"] for r in rows
                 if key_of[r["name"].replace(" @front_cw", "")] != r["sha256"]]
        assert not stale, "source entries that do not hash to their row's key: %s" % stale
        if os.path.exists(OUT_TABLE_ST):
            with open(OUT_TABLE_ST) as f:
                st = committed_rows(f.read())
            assert [(r["name"], r["sha256"], r["key"]) for r in st] == \
                [(r["name"], r["sha256"], r["key"]) for r in rows], \
                "the ST table's rows are not the i.MX8MP table's (name, key, blend key, order)"
            print("gen_shader_table: the ST table holds the %d rows of the i.MX8MP's, %d with other "
                  "instruction words" % (len(st), sum(1 for a, b in zip(rows, st) if a["code"] != b["code"])))

    ident = tool_identity()
    print("gen_shader_table: this host's tools: etna_shc %s, %s"
          % (ident["etna_shc"][:16], ident["glslang"]))

# gl_FrontFacing: this GPU hands the fragment shader a raw 0.0/1.0 whose sense
# depends on glFrontFace, so Mesa compiles one binary per winding and picks the
# comparison with a shader key (etnaviv_nir.c, `ine` against `ieq`). We do the
# same in the offline table: a fragment shader that reads gl_FrontFacing gets a
# second entry under the same sha256, compiled from the source with the sense
# negated, and the GL core asks for it when the effective winding is reversed.
# Blending is PE state on this GPU, so the key space is otherwise unused here
# and 1 collides with nothing.
READS_FRONT_FACING = "gl_FrontFacing"
KEY_FRONT_FLIPPED = 1
OUT_TABLE = os.path.join(HERE, "..", "..", "tests", "reference", "vivante_blobs.rs")
OUT_CLEAR = os.path.join(HERE, "..", "..", "tests", "reference", "gc_clear_shader.rs")

# The GPUs etna_shc compiles for, as the five ids its hardware-database lookup
# matches (model, revision, product, eco, customer; etna_shc.c's usage line).
#
# The i.MX8MP's GC7000UL is the tool's default (no ids on the command line),
# and OUT_TABLE is its reference. The STM32MP257F's row is the one issue
# #1281 read on the board under ST's Linux (model 0x8000, revision 0x6205,
# product 0x80003, eco 0); the customer id was NOT read there, and 0x15 is
# what the etnaviv hwdb row with those four ids carries
# (tools/vivante/hwdb_compare.py, and the drm-shim entry of
# mesa-cs-golden.patch uses the same value). Mesa's lookup matches all five,
# so the row is not found without it.
GPU_IMX8MP = None
GPU_ST = ("0x8000", "0x6205", "0x80003", "0x0", "0x15")
OUT_TABLE_ST = os.path.join(HERE, "..", "..", "tests", "reference", "vivante_blobs_st.rs")

SHC_UNIFORM_NO_BLOCK = 0xffff
SHC_VIV_NO_REG = 0xff
SHC_VIV_MAX_IO = 16
MAX_ATTRIBS = 16

# Mesa slot bases (src/compiler/shader_enums.h).
VERT_ATTRIB_GENERIC0 = 15
VARYING_SLOT_POS = 0
VARYING_SLOT_PSIZ = 6
VARYING_SLOT_PNTC = 25
VARYING_SLOT_VAR0 = 32

# nir's enum glsl_interp_mode -> the hardware's VARYING_INTERPOLATION_MODE_*
# (what etna_link_shader writes into GL_HALTI5_SHADER_ATTRIBUTES).
INTERP_SMOOTH, INTERP_NONPERSPECTIVE, INTERP_FLAT = 0, 1, 2
NIR_INTERP = {0: INTERP_SMOOTH, 1: INTERP_SMOOTH, 2: INTERP_FLAT, 3: INTERP_NONPERSPECTIVE}

# enum shc_viv_const == Mesa's enum etna_uniform_contents, so the tool's
# numbers go into the table unchanged. Only these are expected here.
CONST_UNUSED, CONST_LITERAL, CONST_UNIFORM = 0, 1, 2
# Mesa's ETNA_UNIFORM_UBO0_ADDR == SHC_VIV_CONST_UBO_ADDR (src/core/shaderc.rs)
CONST_UBO_ADDR = 11
CONST_NAMES = {0: "UNUSED", 1: "LITERAL", 2: "UNIFORM", 3: "TEXRECT_SCALE_X",
               4: "TEXRECT_SCALE_Y", 5: "TEXTURE_WIDTH", 6: "TEXTURE_HEIGHT",
               7: "TEXTURE_DEPTH", 8: "SAMPLER_LOD_MIN", 9: "SAMPLER_LOD_MAX",
               10: "SAMPLER_LOD_BIAS", 11: "UBO_ADDR"}
# Contents whose data field is a sampler binding, not a uniform index.
CONST_SAMPLER_QUERY = {3, 4, 5, 6, 7, 8, 9, 10}


class Fail(Exception):
    pass


# ---- reflection out of the translated GLSL ---------------------------------

DECL_IN = re.compile(r"layout\s*\(\s*location\s*=\s*(\d+)\s*\)\s*in\s+(\w+)\s+(\w+)\s*;")
DECL_OUT = re.compile(r"layout\s*\(\s*location\s*=\s*(\d+)\s*\)\s*out\s+(\w+)\s+(\w+)\s*;")
DECL_UNIFORM = re.compile(
    r"layout\s*\(\s*location\s*=\s*(\d+)\s*\)\s*uniform\s+(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;")
DECL_SAMPLER = re.compile(
    r"layout\s*\(\s*binding\s*=\s*(\d+)\s*\)\s*uniform\s+(sampler\w+)\s+(\w+)\s*;")


DECL_STRUCT = re.compile(r"struct\s+(\w+)\s*\{(.*?)\}\s*;", re.S)
STRUCT_MEMBER = re.compile(r"(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;")


def struct_types(translated):
    """Struct declarations, as {name: [(type, member, array size text)]}. Qt's
    scene-graph shaders declare one uniform of a struct type; GL reports its
    members individually ("_25.qt_Matrix"), and so does the GC7000 constant
    file, one vec4 slot at a time."""
    out = {}
    for m in DECL_STRUCT.finditer(translated):
        out[m.group(1)] = [(mm.group(1), mm.group(2), mm.group(3))
                           for mm in STRUCT_MEMBER.finditer(m.group(2))]
    return out


def block_uniforms(translated):
    """Every non-sampler uniform of the translated shader, in declaration order,
    at its std430 dword offset. That is the layout the GL core packs a
    glUniform* value with (src/gl/program.rs), so it is the layout the constant
    register file is mapped from. A uniform of a struct type expands into one
    entry per member, in the order the members take their vec4 slots."""
    defines = u._scan_defines(translated)
    structs = struct_types(translated)
    out, off = [], 0

    def add(name, typ, arr_text, slot_off):
        nonlocal off
        if typ not in u.GLSL_TYPES:
            raise Fail("unsupported uniform type '%s'" % typ)
        size, align, gl_type = u.GLSL_TYPES[typ]
        n = u._resolve_size(arr_text, defines) if arr_text else 1
        stride = (size + align - 1) // align * align if arr_text else size
        off = (off + align - 1) // align * align
        out.append({"name": name, "type": typ, "dword_off": off, "dwords": stride * n,
                    "gl_type": gl_type, "array_len": n, "binding": 0, "inner": 1,
                    "size": size, "align": align, "stride": stride,
                    "slot_off": slot_off})
        off += stride * n
        return elem_slots(typ) * n

    for m in DECL_UNIFORM.finditer(translated):
        typ, name, arr = m.group(2), m.group(3), m.group(4)
        if typ in structs:
            if arr:
                raise Fail("uniform '%s': arrays of structs are not reflected" % name)
            slot_off = 0
            for mtyp, mname, marr in structs[typ]:
                if mtyp in structs:
                    raise Fail("uniform '%s': nested structs are not reflected" % name)
                slot_off += add("%s.%s" % (name, mname), mtyp, marr, slot_off)
            continue
        add(name, typ, arr, 0)
    return out, off


def block_samplers(translated, js):
    """The samplers the compiled shader actually reads, each at the sampler
    register the compiler put it in.

    Two separate facts, from two places. The declaration gives the type and
    the GLSL binding; which samplers survived compilation only the compiler
    knows, and etna_shc reports that by listing a survivor in `uniform_names`
    with a "unit" key (a block uniform has a "slot" instead).

    Where each survivor ended up is the part with a trap in it, and the trap
    has been walked into twice.

    etna_shc's "unit" looks like the register and is not: the tool reports 0
    for every sampler it lists, so texture2.frag, which samples both of its
    declared samplers, comes back with u_tex0 and u_tex1 both claiming unit 0.

    The dense renumbering looks like the answer and is not either. It is true
    of `nir_lower_samplers` in general, and compact.frag -- which declares
    bindings 0 and 1 and samples only binding 1 -- is exactly the shader it
    should apply to. **This toolchain does not do it.** Read the instruction:

        texture.frag   (binding 0, sampled)   0x07811018
        compact.frag   (binding 1, sampled)   0x0f811018
        texture2.frag  (both sampled)         0x07821018 then 0x0f811018

    Bit 27 of the first word is the sampler index, and texture2.frag pins it
    down: its u_tex0 load has the bit clear and its u_tex1 load has it set.
    compact.frag's single load has it **set**. The surviving sampler still
    reads register 1, the number it was declared with, and a driver that puts
    its descriptor in slot 0 leaves the shader sampling an empty slot. On the
    GC7000UL that comes back black, which is what gl_test case 24 read.

    So the binding is simply the declared one. The only thing the compiler
    changes is *which* samplers are there: taking the declarations wholesale
    -- the code before all this -- named samplers the shader had dropped, so
    glGetUniformLocation answered for a uniform that is not in the binary."""
    types, declared = {}, {}
    for m in DECL_SAMPLER.finditer(translated):
        if m.group(2) not in u.SAMPLER_TYPES:
            raise Fail("unsupported sampler type '%s'" % m.group(2))
        types[m.group(3)] = u.SAMPLER_TYPES[m.group(2)]
        declared[m.group(3)] = int(m.group(1))
    out = []
    for un in js["uniform_names"]:
        if "unit" not in un:
            continue                   # a block uniform: it has a vec4 slot
        if un["name"] not in types:
            raise Fail("sampler '%s' has no declaration" % un["name"])
        out.append({"name": un["name"], "dword_off": SHC_UNIFORM_NO_BLOCK, "dwords": 1,
                    "gl_type": types[un["name"]], "array_len": 1,
                    "binding": declared[un["name"]], "inner": 1})
    out.sort(key=lambda s: s["binding"])
    return out


def elem_slots(typ):
    """vec4 slots one element of this type occupies, the way the GL state
    tracker counts them (glsl_count_vec4_slots): one per matrix column,
    one for anything else."""
    return {"mat2": 2, "mat3": 3, "mat4": 4}.get(typ, 1)


def uniform_index_to_block_dword(var, index):
    """Map a constant-file reference (Mesa's uniform index: vec4 slot * 4 +
    component) to the dword offset the GL core stores that component at."""
    cols = elem_slots(var["type"])
    rel = index - var["slot"] * 4
    elem, c = divmod(rel, cols * 4)
    if elem >= var["array_len"]:
        raise Fail("uniform '%s': constant file reads element %d of %d"
                   % (var["name"], elem, var["array_len"]))
    if cols > 1:                       # matrix: one column per vec4 slot
        col, row = divmod(c, 4)
        intra = col * var["align"] + row
    else:
        intra = c
    return var["dword_off"] + elem * var["stride"] + intra


# ---- one shader ------------------------------------------------------------

def compile_one(path, text=None, gpu=GPU_IMX8MP):
    stage = u.stage_of(path)
    if text is None:
        text = open(path).read()
    version = u.es_version(text)
    translated = (v.translate_es100_gl(text, stage) if version == 100 else
                  v.translate_es300_gl(text, stage) if version in (300, 310) else
                  v.translate_450_gl(text))
    js, err = v.compile_one(path, text, gpu)
    if err:
        raise Fail(err)
    return stage, text, translated, js


def io_list(entries, names_by_slot, what):
    out = []
    for e in entries:
        if len(out) >= SHC_VIV_MAX_IO:
            raise Fail("more than %d %s" % (SHC_VIV_MAX_IO, what))
        if not 0 <= e["reg"] <= 0xfe:
            raise Fail("%s register %d out of range" % (what, e["reg"]))
        out.append({"reg": e["reg"], "slot": e["slot"] & 0xff,
                    "components": e["num_components"] if "num_components" in e else e["components"],
                    "interp": NIR_INTERP.get(e.get("interp", 0), INTERP_SMOOTH),
                    "name": names_by_slot.get(e["slot"], "")})
    return out


def reflect(path, text=None, sha_text=None, gpu=GPU_IMX8MP):
    """Reflect one shader. `text` compiles something other than the file (a
    variant); `sha_text` is what the table is keyed by, which for a variant is
    still the original source, because that is what the application hands
    glShaderSource and what the lookup hashes. `gpu` is one of the id tuples
    above (GPU_IMX8MP, the default, or GPU_ST)."""
    stage, text, translated, js = compile_one(path, text, gpu)
    vs = stage == "vs"

    # names, by the slot the compiler reports
    in_names, out_names = {}, {}
    for m in DECL_IN.finditer(translated):
        loc, name = int(m.group(1)), m.group(3)
        in_names[(VERT_ATTRIB_GENERIC0 if vs else VARYING_SLOT_VAR0) + loc] = name
        if vs:
            in_names.setdefault(loc, name)   # sources the compiler numbers rawly
    for m in DECL_OUT.finditer(translated):
        out_names[VARYING_SLOT_VAR0 + int(m.group(1))] = m.group(3)
    in_types = {int(m.group(1)): m.group(2) for m in DECL_IN.finditer(translated)}
    if not vs:
        # etna_shc makes gl_PointCoord a fragment input at VARYING_SLOT_PNTC
        # (as the GL state tracker does). The link and the driver find that
        # row by this name (SHC_VIV_POINT_COORD), not by a vertex output.
        in_names[VARYING_SLOT_PNTC] = "gl_PointCoord"

    sh = {"name": os.path.relpath(path, SHADERS), "stage": stage,
          "code": [int(w, 16) for w in js["code"]], "temps": js["num_temps"],
          "uses_discard": 1 if js["uses_discard"] else 0,
          # The hardware's gl_FrontFacing is 0.0/1.0 with no sense of its own,
          # so a shader that reads it needs one binary per winding and the GL
          # core has to know to ask for the second. See FRONT_FACING below.
          "reads_front_facing": 1 if READS_FRONT_FACING in text else 0,
          "key": 0}

    # the GC7000 halves
    viv = {
        "in": io_list(js["inputs"], in_names, "shader inputs"),
        "out": io_list(js["outputs"], out_names, "shader outputs"),
        "vs_pos_out_reg": js["vs_pos_out_reg"],
        "vs_pointsize_out_reg": js["vs_pointsize_out_reg"],
        "vs_id_in_reg": js["vs_id_in_reg"],
        "ps_color_out_reg": js["ps_color_out_reg"],
        "ps_depth_out_reg": js["ps_depth_out_reg"],
        "vs_load_balancing": int(js["vs_load_balancing"], 16),
        "input_count_unk8": js["input_count_unk8"],
    }
    if not vs:
        # the compiler places fragment varyings in registers 1..N; the backend
        # counts on that (the varying index is the register minus one)
        for i, e in enumerate(viv["in"]):
            if e["reg"] != i + 1:
                raise Fail("fragment input %d is in register %d, expected %d"
                           % (i, e["reg"], i + 1))

    # attributes (vertex only): the GL core's glGetAttribLocation reflection
    attribs = []
    if vs:
        for e in viv["in"]:
            # the compiler reports gl_vert_attrib for a GL shader; some sources
            # come through with the raw layout location instead, so fall back
            # to it and let the declaration below confirm which it was
            loc = e["slot"] - VERT_ATTRIB_GENERIC0
            if loc < 0 or loc not in in_types:
                loc = e["slot"]
            if loc >= MAX_ATTRIBS:
                raise Fail("vertex input slot %d is not a generic attribute" % e["slot"])
            typ = in_types.get(loc)
            if typ is None or typ not in u.GLSL_TYPES:
                raise Fail("attribute at location %d has no declaration" % loc)
            attribs.append({"location": loc, "components": e["components"],
                            "vi_reg": e["reg"], "format": 0, "name": e["name"],
                            "gl_type": u.GLSL_TYPES[typ][2]})

    # uniforms: the std430 block the GL core writes, plus the samplers
    blk, block_dw = block_uniforms(translated)
    samplers = block_samplers(translated, js)
    for un in js["uniform_names"]:
        if "slot" not in un:
            continue                   # a sampler: it has a texture unit, not a slot
        members = [b for b in blk
                   if b["name"] == un["name"] or b["name"].startswith(un["name"] + ".")]
        want = 0
        for b in members:
            b["slot"] = un["slot"] + b["slot_off"]
            want += elem_slots(b["type"]) * b["array_len"]
        if members and un["vec4s"] != want:
            raise Fail("uniform '%s': tool reports %d vec4 slots, the declaration needs %d"
                       % (un["name"], un["vec4s"], want))
    by_slot = sorted((b for b in blk if "slot" in b), key=lambda b: b["slot"])

    # the constant register file, with every uniform reference rewritten from
    # the tool's vec4-slot index space into the block the GL core writes
    contents, data = [], []
    for i, c in enumerate(js["uniforms"]):
        kind, raw = c["contents"], int(c["data"], 16)
        if kind == CONST_UNIFORM:
            var = None
            for b in by_slot:
                if b["slot"] * 4 <= raw < (b["slot"] + elem_slots(b["type"]) * b["array_len"]) * 4:
                    var = b
                    break
            if var is None:
                raise Fail("constant register %d reads uniform index %d, "
                           "which no declared uniform covers" % (i, raw))
            raw = uniform_index_to_block_dword(var, raw)
        elif kind == CONST_UBO_ADDR:
            raw = 0  # the backend writes the address of the stage's block copy
        elif kind not in (CONST_UNUSED, CONST_LITERAL) and kind not in CONST_SAMPLER_QUERY:
            raise Fail("constant register %d has unsupported contents %s"
                       % (i, CONST_NAMES.get(kind, kind)))
        contents.append(kind)
        data.append(raw)
    if CONST_UBO_ADDR in contents:
        # A run-time index is a LOAD from the stage's uniform block in memory
        # (etna_shc lowers uniforms to UBO 0, as the GL state tracker does),
        # at Mesa's offsets: the array's vec4 slot * 16 + index * 16 per
        # slot. The backend copies the GL core's block there
        # (src/vivante/backend.rs, reads_ubo), so every array must sit in
        # that block exactly where Mesa's offsets point.
        for b in by_slot:
            if b["array_len"] <= 1:
                continue
            per = elem_slots(b["type"])
            if b["dword_off"] != b["slot"] * 4 or b["stride"] != per * 4 or (per > 1 and b["align"] != 4):
                raise Fail("uniform array '%s' reads by a run-time index from block dword %d "
                           "(stride %d) where Mesa's offsets point at %d (stride %d)"
                           % (b["name"], b["dword_off"], b["stride"], b["slot"] * 4, per * 4))

    sh["attribs"] = attribs
    sh["uniforms"] = blk + samplers
    sh["uniform_dwords"] = block_dw
    sh["const_contents"] = contents
    sh["const_data"] = data
    sh["viv"] = viv
    sh["sha256"] = hashlib.sha256((sha_text if sha_text is not None else text).encode()).digest()
    sh["text"] = text
    return sh


# ---- Rust emitters ---------------------------------------------------------
#
# The shape of tests/reference/blobs.rs, the generated PowerVR table: `static`
# arrays per shader, one ShcBlob per table row with every field written out,
# names through `cname()`, source texts as a `concat!` of one line each with a
# trailing NUL. Fields the C table left to its zero initialiser are written
# here as that zero, so the two tables hold the same bytes.

# The field widths of the C ABI, so a name that would be truncated is a
# failure here rather than a silently shortened name at run time.
SHC_UNIFORM_NAME_MAX = 64
SHC_NAME_MAX = 32


def rs_name(s, field_max, what):
    """`cname("...")`, checked against the array it is copied into: cname()
    keeps field_max - 1 bytes and a NUL, as a C string initialiser does."""
    if len(s) > field_max - 1:
        raise Fail("%s name '%s' does not fit %d bytes plus a NUL"
                   % (what, s, field_max - 1))
    return 'cname("%s")' % s


def rs_words(name, words, typ="u32", per_line=8, fmt="0x%08x"):
    out = ["static %s: [%s; %d] = [" % (name, typ, len(words))]
    for i in range(0, len(words), per_line):
        out.append("    " + " ".join((fmt + ",") % w for w in words[i:i + per_line]))
    out.append("];")
    return "\n".join(out)


def rs_string(text, ind):
    """The GLSL text as a `concat!` of one literal per line, NUL-terminated:
    what `gles_offline_shader_source` hands an application back."""
    out = []
    for line in text.splitlines(True):
        esc = line.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
        out.append('%s"%s",' % (ind, esc))
    out.append('%s"\\0",' % ind)
    return "\n".join(out)


def rs_io(e):
    return ('ShcVivIo { reg: %d, slot: %d, components: %d, interp: %d, name: %s }'
            % (e["reg"], e["slot"], e["components"], e["interp"],
               rs_name(e["name"], SHC_NAME_MAX, "register")))


def rs_uniform(un):
    return ('ShcUniform { name: %s, dword_off: %d, dwords: %d, gl_type: 0x%04x, '
            'array_len: %d, binding: %d, inner: %d }'
            % (rs_name(un["name"], SHC_UNIFORM_NAME_MAX, "uniform"), un["dword_off"],
               un["dwords"], un["gl_type"], un["array_len"], un["binding"], un["inner"]))


def rs_attrib(a):
    return ('ShcAttrib { location: %d, components: %d, vi_reg: %d, format: %d, '
            'name: %s, gl_type: 0x%04x }'
            % (a["location"], a["components"], a["vi_reg"], a["format"],
               rs_name(a["name"], SHC_NAME_MAX, "attribute"), a["gl_type"]))


def reg(x):
    return SHC_VIV_NO_REG if x is None or x < 0 else x


def rs_padded(items, render, pad_fn, zero, ind):
    """A fixed-size ShcShader/ShcViv array: `[X::ZERO; N]` when the shader has
    none, else the generated entries through the padding helper."""
    if not items:
        return zero
    out = ["%s([" % pad_fn]
    for it in items:
        out.append("%s    %s," % (ind, render(it)))
    out.append("%s])" % ind)
    return "\n".join(out)


def emit_shader(out, sh, tag, ind):
    """The `static` arrays of one shader, then its ShcShader body as a string
    whose fields are indented by `ind`."""
    up = tag.upper()
    out.append(rs_words("CODE_%s" % up, sh["code"]))
    if sh["const_contents"]:
        out.append(rs_words("CC_%s" % up, sh["const_contents"], "u8", 16, "%u"))
        out.append(rs_words("CD_%s" % up, sh["const_data"]))
    if sh["uniforms"]:
        out.append("static UNI_%s: [ShcUniform; %d] = [" % (up, len(sh["uniforms"])))
        for un in sh["uniforms"]:
            out.append("    %s," % rs_uniform(un))
        out.append("];")

    viv = sh["viv"]
    b = []
    b.append("%susc: CODE_%s.as_ptr()," % (ind, up))
    b.append("%susc_dw: %d," % (ind, len(sh["code"])))
    b.append("%stemps: %d," % (ind, sh["temps"]))
    # PowerVR reflection: this GPU's backend reads the register wiring in
    # `viv` instead, and the C table leaves these zero.
    b.append("%svaryings: [ShcVarying::ZERO; 16]," % ind)
    b.append("%snum_varyings: 0," % ind)
    b.append("%suses_w: 0," % ind)
    b.append("%suses_discard: %d," % (ind, sh["uses_discard"]))
    b.append("%sreads_front_facing: %d," % (ind, sh["reads_front_facing"]))
    b.append("%smeta_off: 0," % ind)
    b.append("%sfs_front_face_off1: 0," % ind)
    b.append("%snum_outputs: 0," % ind)
    b.append("%snum_tile_buffers: 0," % ind)
    b.append("%stile_buffer_sh: 0," % ind)
    b.append("%sattribs: %s," % (ind, rs_padded(sh["attribs"], rs_attrib, "pad_attribs",
                                                "[ShcAttrib::ZERO; 16]", ind)))
    b.append("%snum_attribs: %d," % (ind, len(sh["attribs"])))
    b.append("%svs_output_size: 0," % ind)
    b.append("%svs_psize_off: 0," % ind)
    b.append("%svs_vertex_id_reg1: 0," % ind)
    b.append("%svs_instance_id_reg1: 0," % ind)
    b.append("%suniform_dwords: %d," % (ind, sh["uniform_dwords"]))
    b.append("%suniform_sh_dwords: 0," % ind)
    if sh["uniforms"]:
        b.append("%suniforms: UNI_%s.as_ptr()," % (ind, up))
    else:
        b.append("%suniforms: core::ptr::null()," % ind)
    b.append("%snum_uniforms: %d," % (ind, len(sh["uniforms"])))
    b.append("%sblend_key: 0," % ind)
    b.append("%suses_fbfetch: 0," % ind)
    # This GPU has no blend-constant shader variant: glBlendColor goes into
    # PE_ALPHA_BLEND_COLOR as hardware state, so no shader here reserves four
    # dwords of its uniform block for it. Saying so is not optional. Left at
    # 0, the field does not read as "none" -- it reads as "the blend constants
    # are at dword 0", and the GL core then writes glBlendColor over the first
    # four dwords of every fragment uniform block on every draw. That is what
    # made a fragment uniform never reach its shader while a vertex one always
    # did.
    b.append("%sblend_consts_off: SHC_NO_BLEND_CONSTS," % ind)
    # PowerVR fields: no GC7000 program iterates a point sprite, a Z plane
    # or carries a gl_FragCoord y pair.
    b.append("%suses_pntc: 0," % ind)
    b.append("%suses_z: 0," % ind)
    b.append("%sfragcoord_ytf_off1: 0," % ind)
    b.append("%snative_cube: 0," % ind)
    # the fields f7b8a221 (the vertex attribute layout decided at link) added
    # to ShcShader, with the values it gave every committed row
    b.append("%slayout_at_link: 0," % ind)
    b.append("%sdeclared: core::ptr::null()," % ind)
    b.append("%snum_declared: 0," % ind)
    # PowerVR: no GC7000 program feeds a depth back to the ISP
    b.append("%swrites_depth: 0," % ind)
    b.append("%sviv: ShcViv {" % ind)
    vi = ind + "    "
    b.append("%sin_: %s," % (vi, rs_padded(viv["in"], rs_io, "pad_io",
                                           "[ShcVivIo::ZERO; SHC_VIV_MAX_IO]", vi)))
    b.append("%snum_in: %d," % (vi, len(viv["in"])))
    b.append("%sout: %s," % (vi, rs_padded(viv["out"], rs_io, "pad_io",
                                           "[ShcVivIo::ZERO; SHC_VIV_MAX_IO]", vi)))
    b.append("%snum_out: %d," % (vi, len(viv["out"])))
    # link() fills every entry the backend reads (one per fragment input), so
    # the table's value is never used. The C table leaves it zero-initialised;
    # keep that, so the two tables hold the same bytes.
    b.append("%svs_reg_of_in: [0; SHC_VIV_MAX_IO]," % vi)
    b.append("%svs_pos_out_reg: %d," % (vi, reg(viv["vs_pos_out_reg"])))
    b.append("%svs_pointsize_out_reg: %d," % (vi, reg(viv["vs_pointsize_out_reg"])))
    b.append("%svs_id_in_reg: %d," % (vi, reg(viv["vs_id_in_reg"])))
    b.append("%sps_color_out_reg: %d," % (vi, reg(viv["ps_color_out_reg"])))
    b.append("%sps_depth_out_reg: %d," % (vi, reg(viv["ps_depth_out_reg"])))
    b.append("%svs_load_balancing: 0x%08x," % (vi, viv["vs_load_balancing"]))
    b.append("%sinput_count_unk8: %d," % (vi, viv["input_count_unk8"]))
    if sh["const_contents"]:
        b.append("%sconst_contents: CC_%s.as_ptr()," % (vi, up))
        b.append("%sconst_data: CD_%s.as_ptr()," % (vi, up))
    else:
        b.append("%sconst_contents: core::ptr::null()," % vi)
        b.append("%sconst_data: core::ptr::null()," % vi)
    b.append("%sconst_count: %d," % (vi, len(sh["const_contents"])))
    b.append("%s}," % ind)
    b.append("%spriv_: core::ptr::null()," % ind)
    return "\n".join(b)


TABLE_HEADER = """// SPDX-License-Identifier: Apache-2.0
//
// vivante_blobs.rs - GENERATED by tools/vivante/gen_shader_table.py. DO NOT EDIT.
// Re-run the generator (see tools/vivante/README.md).
//
// The offline shader table of a Vivante GC7000 (i.MX8MP) build: one entry per
// shader under yakogl/tools/shaders, holding the GC7000 instruction words and
// the register wiring (ShcViv), found by the SHA-256 of the GLSL text an
// application passes to glShaderSource. Exactly one GPU's table is compiled
// into a build; blobs.rs is the PowerVR one.
//
// Blending and colour masks are PE state on this GPU, not shader variants, so
// every fragment shader appears once with blend_key 0. A shader that reads
// gl_FrontFacing appears a second time under the same sha256 with blend_key
// SHC_VIV_KEY_FRONT_FLIPPED: the hardware value carries no sense, so the
// comparison is compiled in and there is one binary per winding.
//"""

TABLE_PRELUDE = """#![allow(clippy::all)]
#![cfg_attr(rustfmt, rustfmt_skip)]

#[allow(unused_imports)]
use super::{
    pad_attribs, pad_io, ShcAttrib, ShcBlob, ShcShader, ShcSource, ShcUniform, ShcVarying, ShcViv,
    ShcVivIo, SHC_NO_BLEND_CONSTS, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_VIV_MAX_IO,
};
#[allow(unused_imports)]
use crate::util::cname;

/// Pad a generated register list to the fixed array of [`ShcViv`], the way
/// `pad_varyings`/`pad_attribs` do for [`ShcShader`].
"""

CLEAR_HEADER = """// SPDX-License-Identifier: Apache-2.0
//
// gc_clear_shader.rs - GENERATED by tools/vivante/gen_shader_table.py. DO NOT EDIT.
// Re-run the generator (see tools/vivante/README.md).
//
// Etna's two shaders for the Vivante backend's clear quad (tools/shaders/
// internal/clear.vert and clear.frag): reference material, compiled only
// under cfg(mesa_reference) as `vivante::mesa_clear_shader`. The backend
// draws with our compiler's pair (src/vivante/internal.rs), which
// tests/internal_programs.rs holds to these: the vertex shader passes the
// quad position through, the fragment shader writes one uniform vec4.

#![allow(clippy::all)]
#![cfg_attr(rustfmt, rustfmt_skip)]

#[allow(unused_imports)]
use crate::shaderc::pad_io;
#[allow(unused_imports)]
use crate::shaderc::{
    pad_attribs, pad_io, ShcAttrib, ShcShader, ShcUniform, ShcVarying, ShcViv, ShcVivIo,
    SHC_NO_BLEND_CONSTS, SHC_VIV_MAX_IO,
};
#[allow(unused_imports)]
use crate::util::cname;

/// One of the two shaders below. [`ShcShader`] holds raw pointers -- into the
/// `static` arrays of this module -- so it is not `Sync` on its own, exactly
/// as the offline table's `ShcBlob` is not; `shaderc` marks that one `Sync`
/// for the same reason this marks these.
#[repr(transparent)]
pub struct ClearShader(pub ShcShader);

// SAFETY: the pointers point at the immutable statics of this module.
unsafe impl Sync for ClearShader {}
"""


ST_TABLE_HEADER = """// SPDX-License-Identifier: Apache-2.0
//
// vivante_blobs_st.rs - GENERATED by tools/vivante/gen_shader_table.py --st. DO NOT EDIT.
// Re-run the generator (see tools/vivante/README.md); `--st --check`
// regenerates this file in memory and compares it byte for byte.
//
// The rows of vivante_blobs.rs (the i.MX8MP's Mesa reference table: the same
// sources, keys, blend keys and order) compiled by the same etna_shc for the
// STM32MP257F's GPU: model 0x8000, revision 0x6205, product 0x80003, eco 0
// (issue #1281, Q1) and customer 0x15 (the etnaviv hwdb row's; not read on
// the board). Reference material for tests/gc_st_blobs.rs, which pins
// how many rows and instruction words the ids move (the hwdb row's
// SH_NO_ONECONST_LIMIT lets one instruction read two uniforms). No product
// build compiles it and nothing under src/ names it: the `use` lines below
// take the types through the crate, so a test includes it with `#[path]`.
//
// toolchain: etna_shc built from tools/vivante/etna_shc.c of this tree in
// Mesa 26.2.1 (tools/vivante/README.md, "Set up once"), fed glslangValidator
// -G output. The host's binary digest and glslang version are printed by the
// generator and not written here, so that --check is a byte comparison
// across hosts; a host whose tools make other words fails it by name."""

ST_TABLE_PRELUDE = """#![allow(clippy::all)]
#![cfg_attr(rustfmt, rustfmt_skip)]

#[allow(unused_imports)]
use yakogl::shaderc::{
    pad_attribs, pad_io, ShcAttrib, ShcBlob, ShcShader, ShcSource, ShcUniform, ShcVarying, ShcViv,
    ShcVivIo, SHC_NO_BLEND_CONSTS, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_VIV_MAX_IO,
};
#[allow(unused_imports)]
use yakogl::util::cname;
"""


def stage_const(stage):
    return "SHC_STAGE_VERTEX" if stage == "vs" else "SHC_STAGE_FRAGMENT"


def emit_table(shaders, gpu=GPU_IMX8MP):
    """The whole of tests/reference/vivante_blobs.rs, as text (or, for
    GPU_ST, of vivante_blobs_st.rs: the same rows under the ST header and a
    prelude that reaches the types through the crate)."""
    if gpu is GPU_ST:
        out = [ST_TABLE_HEADER]
    else:
        out = [TABLE_HEADER]
        # Which toolchain built these bytes, in the same shape the PowerVR
        # generator records (`// toolchain: pco_shc=... glslang=...`). The
        # committed table predates this line and therefore carries none, which is
        # itself the fact worth having: an unlabelled table is one whose origin
        # nobody can check.
        ident = tool_identity()
        out.append("// toolchain: etna_shc=%s glslang=%s" % (ident["etna_shc"], ident["glslang"]))
    out.append("// Shaders in this table:")
    for sh in shaders:
        out.append("//   %-20s %-2s  sha256=%s"
                   % (sh["name"], sh["stage"], sh["sha256"].hex()))
    out.append(ST_TABLE_PRELUDE if gpu is GPU_ST else TABLE_PRELUDE)

    bodies = []
    for i, sh in enumerate(shaders):
        bodies.append(emit_shader(out, sh, str(i), " " * 12))
        out.append("")
    out.append("pub static SHC_BLOB_TABLE: [ShcBlob; %d] = [" % len(shaders))
    for sh, body in zip(shaders, bodies):
        out.append("    ShcBlob {")
        out.append("        sha256: [%s],"
                   % ", ".join("0x%02x" % b for b in sh["sha256"]))
        out.append('        name: "%s\\0",' % sh["name"])
        out.append("        stage: %s," % stage_const(sh["stage"]))
        out.append("        blend_key: %d," % sh["key"])
        out.append("        shader: ShcShader {")
        out.append(body)
        out.append("        },")
        out.append("    },")
    out.append("];")
    out.append("")
    out.append("pub static SHC_SOURCE_TABLE: [ShcSource; %d] = [" % len(shaders))
    for sh in shaders:
        out.append("    ShcSource {")
        out.append('        name: "%s",' % os.path.basename(sh["name"]))
        out.append("        text: concat!(")
        out.append(rs_string(sh["text"], " " * 12))
        out.append("        ),")
        out.append("    },")
    out.append("];")
    return "\n".join(out) + "\n"


def emit_clear(clear):
    """The whole of tests/reference/gc_clear_shader.rs, as text."""
    out = [CLEAR_HEADER]
    for base, tag in (("clear.vert", "vs"), ("clear.frag", "ps")):
        body = emit_shader(out, clear[base], "clear_" + tag, " " * 4)
        out.append("pub static GC_CLEAR_%s: ClearShader = ClearShader(ShcShader {" % tag.upper())
        out.append(body)
        out.append("});")
        out.append("")
    return "\n".join(out)


def append_rows(old_text, shaders):
    """`old_text` (the committed table) with `shaders` added after its rows.

    Every existing row, symbol and source entry stays byte for byte: the new
    rows' arrays are numbered after the last existing one, the two tables
    grow by len(shaders), and the header lists the new shaders under a line
    naming the toolchain that compiled them. This is how a shader is added
    without a NEW REFERENCE (see main()): a host whose etna_shc cannot
    reproduce the committed rows can still compile rows of its own.
    """
    blob_part = old_text.split("pub static SHC_BLOB_TABLE", 1)[1].split("pub static SHC_SOURCE_TABLE", 1)[0]
    n_old = len(ROW_NAME_RE.findall(blob_part))
    blob_hdr = "pub static SHC_BLOB_TABLE: [ShcBlob; %d] = [" % n_old
    src_hdr = "pub static SHC_SOURCE_TABLE: [ShcSource; %d] = [" % n_old
    if old_text.count(blob_hdr) != 1 or old_text.count(src_hdr) != 1:
        raise SystemExit("gen_shader_table --append: the committed table is not one this can extend")
    defs, bodies = [], []
    for i, sh in enumerate(shaders):
        bodies.append(emit_shader(defs, sh, str(n_old + i), " " * 12))
        defs.append("")
    rows, sources = [], []
    for sh, body in zip(shaders, bodies):
        rows += ["    ShcBlob {",
                 "        sha256: [%s]," % ", ".join("0x%02x" % b for b in sh["sha256"]),
                 '        name: "%s\\0",' % sh["name"],
                 "        stage: %s," % stage_const(sh["stage"]),
                 "        blend_key: %d," % sh["key"],
                 "        shader: ShcShader {", body, "        },", "    },"]
        sources += ["    ShcSource {", '        name: "%s",' % os.path.basename(sh["name"]),
                    "        text: concat!(", rs_string(sh["text"], " " * 12), "        ),", "    },"]
    ident = tool_identity()
    listing = ["// Appended rows (--append), compiled by etna_shc=%s glslang=%s:"
               % (ident["etna_shc"], ident["glslang"])]
    listing += ["//   %-20s %-2s  sha256=%s" % (sh["name"], sh["stage"], sh["sha256"].hex()) for sh in shaders]
    # after the header's comment block (the committed table's prelude may be
    # an older generator's, so it is not looked for)
    lines = old_text.split("\n")
    end = next(i for i, line in enumerate(lines) if not line.startswith("//"))
    text = "\n".join(lines[:end] + listing + lines[end:])
    blob_at = text.index(blob_hdr)
    text = text[:blob_at] + "\n".join(defs) + "\n" + text[blob_at:]
    blob_at = text.index(blob_hdr)
    blob_end = text.index("\n];\n", blob_at)
    text = text[:blob_end] + "\n" + "\n".join(rows) + text[blob_end:]
    src_at = text.index(src_hdr)
    src_end = text.index("\n];\n", src_at)
    text = text[:src_end] + "\n" + "\n".join(sources) + text[src_end:]
    n_new = n_old + len(shaders)
    text = text.replace(blob_hdr, "pub static SHC_BLOB_TABLE: [ShcBlob; %d] = [" % n_new)
    text = text.replace(src_hdr, "pub static SHC_SOURCE_TABLE: [ShcSource; %d] = [" % n_new)
    return text


def front_flipped(p, sh, gpu=GPU_IMX8MP):
    """The second binary of a fragment shader that reads gl_FrontFacing:
    compiled from the source with the sense negated and keyed under the
    ORIGINAL source's sha256, so the runtime finds it from the shader the
    application actually compiled."""
    text = open(p).read()
    var = reflect(p, text.replace(READS_FRONT_FACING, "(!%s)" % READS_FRONT_FACING),
                  sha_text=text, gpu=gpu)
    var["key"] = KEY_FRONT_FLIPPED
    var["name"] = sh["name"] + " @front_cw"
    return var


def main_append(rels):
    """`--append <path under tools/shaders>...`: compile those shaders and add
    them to the committed table (append_rows), refusing any already in it.
    A fragment shader that reads gl_FrontFacing brings its second row
    (front_flipped) right after its first, as a full run places it."""
    with open(OUT_TABLE) as f:
        old_text = f.read()
    shaders = []
    for rel in rels:
        p = os.path.join(SHADERS, rel)
        try:
            sh = reflect(p)
            two = [sh]
            if sh["stage"] == "fs" and sh["reads_front_facing"]:
                two.append(front_flipped(p, sh))
        except (Fail, SystemExit) as e:
            raise SystemExit("gen_shader_table --append: %s did not compile: %s" % (rel, e))
        if ('name: "%s\\0"' % sh["name"]) in old_text:
            raise SystemExit("gen_shader_table --append: %s is already in the table" % rel)
        shaders += two
    new_text = append_rows(old_text, shaders)
    same, changed, added, removed = rows_that_change(old_text, new_text)
    if changed or removed or len(added) != len(shaders):
        raise SystemExit("gen_shader_table --append: the splice changed existing rows "
                         "(%d changed, %d removed, %d added)" % (len(changed), len(removed), len(added)))
    with open(OUT_TABLE, "w") as f:
        f.write(new_text)
    print("kept %d committed rows byte for byte, appended %d" % (len(same), len(added)))
    return 0


def replace_source_entry(text, index, sh):
    """`text` with the index-th ShcSource entry holding `sh`'s current source."""
    at = text.index("pub static SHC_SOURCE_TABLE")
    entries = list(re.finditer(r"    ShcSource \{\n        name: \"(.*?)\",\n        text: concat!\(\n.*?\n        \),\n    \},",
                               text[at:], re.S))
    if index >= len(entries) or entries[index].group(1) != os.path.basename(sh["name"]):
        raise SystemExit("gen_shader_table --replace: %s: source entry %d is not %s"
                         % (sh["name"], index, os.path.basename(sh["name"])))
    m = entries[index]
    entry = ("    ShcSource {\n        name: \"%s\",\n        text: concat!(\n%s\n        ),\n    },"
             % (os.path.basename(sh["name"]), rs_string(sh["text"], " " * 12)))
    return text[:at + m.start()] + entry + text[at + m.end():]


def replace_rows(old_text, shaders):
    """`old_text` with the rows of `shaders` (already in it, by name)
    recompiled in place: each row keeps its position, its symbol number and
    its source entry; its `static` arrays and its ShcShader body are the new
    compile's. Every other row stays byte for byte, and the header lists the
    replaced shaders under a line naming the toolchain that compiled them.
    This is how a fix in the toolchain reaches the rows it changes on a host
    whose etna_shc cannot reproduce the committed table (see append_rows).
    """
    text = old_text
    for sh in shaders:
        rows = [m for m in ROW_RE.finditer(text)
                if ROW_NAME_RE.search(m.group(1)) and ROW_NAME_RE.search(m.group(1)).group(1) == sh["name"]]
        if len(rows) != 1:
            raise SystemExit("gen_shader_table --replace: %s has %d rows, not one" % (sh["name"], len(rows)))
        row = rows[0]
        tag = re.search(r"usc: CODE_(\d+)\.as_ptr\(\)", row.group(1))
        if not tag:
            raise SystemExit("gen_shader_table --replace: %s has no numbered CODE array" % sh["name"])
        tag = tag.group(1)
        defs = []
        body = emit_shader(defs, sh, tag, " " * 12)
        head, sep, _ = row.group(1).partition("\n        shader: ShcShader {\n")
        if not sep:
            raise SystemExit("gen_shader_table --replace: %s: the row has no ShcShader body" % sh["name"])
        # The row is found by its name, so the source it was compiled from may
        # have changed since: the key (sha256 of the text the application
        # passes) and the stored text follow the file, or the runtime would
        # look up a digest nobody computes any more (es300/texsize.frag, whose
        # precision line was added after its row).
        head, n_sha = re.subn(r"(        sha256: \[)[^\]]*(\],)",
                              lambda m: m.group(1) + ", ".join("0x%02x" % b for b in sh["sha256"]) + m.group(2),
                              head, count=1)
        if n_sha != 1:
            raise SystemExit("gen_shader_table --replace: %s: the row has no sha256 line" % sh["name"])
        new_row = "    ShcBlob {\n" + head + sep + body + "\n        },\n    },"
        # the source table runs in the blob table's order (emit_table, append_rows)
        index = sum(1 for m in ROW_RE.finditer(text) if m.start() < row.start())
        text = text[:row.start()] + new_row + text[row.end():]
        text = replace_source_entry(text, index, sh)
        # the old arrays of that number, then the new ones where CODE was
        sym = re.compile(r"static (?:CODE|CC|CD|UNI)_%s: \[[^\]]*\] = \[.*?\n\];\n\n?" % tag, re.S)
        olds = list(sym.finditer(text))
        if not olds or not olds[0].group(0).startswith("static CODE_%s:" % tag):
            raise SystemExit("gen_shader_table --replace: %s: CODE_%s not found" % (sh["name"], tag))
        at = olds[0].start()
        for m in reversed(olds):
            text = text[:m.start()] + text[m.end():]
        text = text[:at] + "\n".join(defs) + "\n\n" + text[at:]
    ident = tool_identity()
    listing = ["// Replaced rows (--replace), compiled by etna_shc=%s glslang=%s:"
               % (ident["etna_shc"], ident["glslang"])]
    listing += ["//   %-20s %-2s  sha256=%s" % (sh["name"], sh["stage"], sh["sha256"].hex()) for sh in shaders]
    lines = text.split("\n")
    end = next(i for i, line in enumerate(lines) if not line.startswith("//"))
    return "\n".join(lines[:end] + listing + lines[end:])


def main_replace(rels):
    """`--replace <path under tools/shaders>...`: recompile those rows of the
    committed table in place (replace_rows), refusing a shader that is not
    in it, and refusing the result if any OTHER row changed."""
    with open(OUT_TABLE) as f:
        old_text = f.read()
    shaders = []
    for rel in rels:
        try:
            sh = reflect(os.path.join(SHADERS, rel))
        except (Fail, SystemExit) as e:
            raise SystemExit("gen_shader_table --replace: %s did not compile: %s" % (rel, e))
        if sh["stage"] == "fs" and sh["reads_front_facing"]:
            raise SystemExit("gen_shader_table --replace: %s reads gl_FrontFacing (two rows); "
                             "regenerate the table instead" % rel)
        if ('name: "%s\\0"' % sh["name"]) not in old_text:
            raise SystemExit("gen_shader_table --replace: %s is not in the table" % rel)
        shaders.append(sh)
    new_text = replace_rows(old_text, shaders)
    same, changed, added, removed = rows_that_change(old_text, new_text)
    want = sorted(sh["name"] for sh in shaders)
    if not (changed or added or removed):
        # The toolchain remakes the committed rows byte for byte. Writing would
        # only add a header that names a toolchain which changed nothing.
        print("all %d asked rows already match the committed table; not written: %s"
              % (len(want), ", ".join(want)))
        return 0
    # An asked row that came out the same is not another row; only a change
    # outside `want` is.
    if added or removed or not set(changed) <= set(want):
        raise SystemExit("gen_shader_table --replace: the splice changed other rows "
                         "(changed %s, added %s, removed %s; asked for %s)" % (changed, added, removed, want))
    with open(OUT_TABLE, "w") as f:
        f.write(new_text)
    print("kept %d committed rows byte for byte, replaced %d: %s" % (len(same), len(changed), ", ".join(changed)))
    return 0


def remove_rows(old_text, gone):
    """`old_text` without the rows `gone(name)` is true for: each such row,
    its numbered arrays, its source entry and its header listing lines go;
    every other row, symbol and source entry stays byte for byte (the
    symbol numbers of the rows that stay are not renumbered). The two
    tables shrink by the rows removed. Needs no compiler."""
    text = old_text
    blob_at = text.index("pub static SHC_BLOB_TABLE")
    src_at = text.index("pub static SHC_SOURCE_TABLE")
    rows = [m for m in ROW_RE.finditer(text) if blob_at < m.start() < src_at]
    sources = list(re.finditer(r"    ShcSource \{\n        name: \"(.*?)\",\n        text: concat!\(\n.*?\n        \),\n    \},\n",
                               text[src_at:], re.S))
    if len(rows) != len(sources):
        raise SystemExit("gen_shader_table --remove: %d rows but %d source entries" % (len(rows), len(sources)))
    names = [ROW_NAME_RE.search(m.group(1)).group(1) for m in rows]
    drop = [i for i, n in enumerate(names) if gone(n)]
    tags = []
    for i in drop:
        tag = re.search(r"usc: CODE_(\d+)\.as_ptr\(\)", rows[i].group(1))
        if not tag:
            raise SystemExit("gen_shader_table --remove: %s has no numbered CODE array" % names[i])
        tags.append(tag.group(1))
        if sources[i].group(1) != os.path.basename(names[i]):
            raise SystemExit("gen_shader_table --remove: source entry %d is %s, not %s"
                             % (i, sources[i].group(1), names[i]))
    # From the end, so that the earlier offsets hold.
    for i in reversed(drop):
        m = sources[i]
        text = text[:src_at + m.start()] + text[src_at + m.end():]
    for i in reversed(drop):
        m = rows[i]
        end = m.end() + 1 if text[m.end()] == "\n" else m.end()
        text = text[:m.start()] + text[end:]
    for tag in tags:
        sym = re.compile(r"static (?:CODE|CC|CD|UNI)_%s: \[[^\]]*\] = \[.*?\n\];\n\n?" % tag, re.S)
        for m in reversed(list(sym.finditer(text))):
            text = text[:m.start()] + text[m.end():]
    n_old, n_new = len(rows), len(rows) - len(drop)
    for table, typ in (("SHC_BLOB_TABLE", "ShcBlob"), ("SHC_SOURCE_TABLE", "ShcSource")):
        hdr = "pub static %s: [%s; %d] = [" % (table, typ, n_old)
        if text.count(hdr) != 1:
            raise SystemExit("gen_shader_table --remove: no single `%s`" % hdr)
        text = text.replace(hdr, "pub static %s: [%s; %d] = [" % (table, typ, n_new))
    # The header: the listing lines of the removed rows, then any
    # "Appended/Replaced rows" line left with no listing under it.
    lines = text.split("\n")
    end = next(i for i, line in enumerate(lines) if not line.startswith("//"))
    head = [l for l in lines[:end]
            if not (l.startswith("//   ") and gone(l[5:].split()[0]))]
    keep = []
    for i, l in enumerate(head):
        if re.match(r"// (Appended|Replaced) rows ", l) and not (i + 1 < len(head) and head[i + 1].startswith("//   ")):
            continue
        keep.append(l)
    return "\n".join(keep + lines[end:]), [names[i] for i in drop]


def main_remove(dirs):
    """`--remove <directory under tools/shaders>...`: drop every row of those
    directories from the committed table (remove_rows), refusing the result
    if any other row changed. The way a directory leaves the tree."""
    dirs = [d.rstrip("/") + "/" for d in dirs]
    with open(OUT_TABLE) as f:
        old_text = f.read()
    new_text, dropped = remove_rows(old_text, lambda n: any(n.startswith(d) for d in dirs))
    same, changed, added, removed = rows_that_change(old_text, new_text)
    if changed or added or sorted(removed) != sorted(dropped) or not dropped:
        raise SystemExit("gen_shader_table --remove: the splice changed other rows "
                         "(changed %d, added %d, removed %d of %d asked)"
                         % (len(changed), len(added), len(removed), len(dropped)))
    with open(OUT_TABLE, "w") as f:
        f.write(new_text)
    print("kept %d committed rows byte for byte, removed %d (%s)" % (len(same), len(removed), ", ".join(dirs)))
    return 0


# ---- the same rows for the STM32MP257F (--st) ------------------------------

def committed_rows(text):
    """The rows of an emitted table in order: name, key (sha256 bytes),
    blend key and instruction words. Read back from the generator's own
    output (ROW_RE), as rows_that_change does."""
    code = {m.group(1): [int(w, 16) for w in m.group(2).replace(",", " ").split()]
            for m in CODE_DEF_RE.finditer(text)}
    blob_at = text.index("pub static SHC_BLOB_TABLE")
    src_at = text.index("pub static SHC_SOURCE_TABLE")
    out = []
    for m in ROW_RE.finditer(text):
        if not blob_at < m.start() < src_at:
            continue
        body = m.group(1)
        name = ROW_NAME_RE.search(body)
        sha = re.search(r"sha256: \[([^\]]*)\]", body)
        # the row's blend_key (8 spaces), not the ShcShader's (12)
        key = re.search(r"\n        blend_key: (\d+),", body)
        ref = CODE_REF_RE.search(body)
        if not (name and sha and key and ref and ref.group(1) in code):
            raise SystemExit("gen_shader_table: a committed row does not parse: %s" % body[:80])
        out.append({"name": name.group(1), "key": int(key.group(1)),
                    "sha256": bytes(int(x, 16) for x in sha.group(1).split(", ")),
                    "code": code[ref.group(1)]})
    return out


SRC_ENTRY_RE = re.compile(r'    ShcSource \{\n        name: "(.*?)",\n        text: concat!\(\n(.*?)\n        \),\n    \},', re.S)


def _unquote(lit):
    """The text of a Rust string literal rs_string wrote (it escapes only the
    backslash, the quote and the newline, and ends the source with `\\0`)."""
    out, i = [], 0
    while i < len(lit):
        if lit[i] == "\\":
            out.append({"\\": "\\", '"': '"', "n": "\n", "0": "\0"}[lit[i + 1]])
            i += 2
        else:
            out.append(lit[i])
            i += 1
    return "".join(out)


def committed_sources(text):
    """The source entries of an emitted table in order: (name, text), the
    text being what each row was compiled from and keyed by. The source table
    runs in the blob table's order (emit_table, append_rows, replace_rows)."""
    at = text.index("pub static SHC_SOURCE_TABLE")
    out = []
    for m in SRC_ENTRY_RE.finditer(text[at:]):
        parts = []
        for line in m.group(2).split("\n"):
            line = line.strip()
            if not (line.startswith('"') and line.endswith('",')):
                raise SystemExit("gen_shader_table: a source entry line does not parse: %r" % line[:80])
            parts.append(_unquote(line[1:-2]))
        s = "".join(parts)
        if not s.endswith("\0"):
            raise SystemExit("gen_shader_table: source entry %s does not end with a NUL" % m.group(1))
        out.append((m.group(1), s[:-1]))
    return out


def words_that_differ(a, b):
    """Instruction words of `b` that are not `a`'s: the positions that differ
    over the common length, plus the words one program has beyond the
    other's. tests/gc_st_blobs.rs counts the same way."""
    n = min(len(a), len(b))
    return sum(1 for i in range(n) if a[i] != b[i]) + abs(len(a) - len(b))


def st_tool():
    """The etna_shc the ST table is made with: $ETNA_SHC, else the build
    tools/vivante/README.md makes under $MESA_ETNA_TREE, else glsl2vivante's
    default path. None when none of them is an executable (or there is no
    glslangValidator): the gate's row is a gap then, never a pass."""
    cands = []
    if os.environ.get("ETNA_SHC"):
        cands.append(os.environ["ETNA_SHC"])
    if os.environ.get("MESA_ETNA_TREE"):
        cands.append(os.path.join(os.environ["MESA_ETNA_TREE"], "build-etnaviv", "src", "gallium",
                                  "drivers", "etnaviv", "etna_shc"))
    cands.append(v.ETNA_SHC)
    if shutil.which(v.GLSLANG) is None:
        return None
    for c in cands:
        if os.path.isfile(c) and os.access(c, os.X_OK):
            return c
    return None


def st_rows(rows, sources, gpu, what):
    """`rows` (committed_rows of the i.MX8MP table) compiled for `gpu`, in
    order, from the source text the table stores for each (committed_sources:
    the text the row was keyed by, which is the row whether or not the file
    under tools/shaders has moved since), with the same variant
    (` @front_cw`). Stops if any row cannot be made: the ST table holds
    every row of the i.MX8MP's or it is not that table."""
    if len(sources) != len(rows):
        raise SystemExit("gen_shader_table --st: %d rows but %d source entries" % (len(rows), len(sources)))
    out, failed = [], []
    text_of = {}
    for r, (sname, stext) in zip(rows, sources):
        flipped = r["name"].endswith(" @front_cw")
        base = r["name"][:-len(" @front_cw")] if flipped else r["name"]
        # A ` @front_cw` row stores the text it was compiled from (the sense
        # negated) under its base row's key (front_flipped); the base row
        # comes first.
        key_text = text_of.get(base) if flipped else stext
        if os.path.basename(r["name"]) != sname or key_text is None or \
                hashlib.sha256(key_text.encode()).digest() != r["sha256"] or \
                (flipped and stext != key_text.replace(READS_FRONT_FACING, "(!%s)" % READS_FRONT_FACING)):
            raise SystemExit("gen_shader_table --st: %s: the source entry (%s) is not the row's "
                             "text (its SHA-256 is not the row's key)" % (r["name"], sname))
        text_of[r["name"]] = stext
        p = os.path.join(SHADERS, base)
        try:
            if flipped:
                sh = reflect(p, stext, sha_text=key_text, gpu=gpu)
                sh["key"] = KEY_FRONT_FLIPPED
                sh["name"] = r["name"]
            else:
                sh = reflect(p, stext, gpu=gpu)
        except (Fail, SystemExit) as e:
            failed.append((r["name"], str(e)))
            continue
        if sh["key"] != r["key"]:
            failed.append((r["name"], "blend key %d, the committed row has %d" % (sh["key"], r["key"])))
            continue
        out.append(sh)
    for rel, why in failed:
        print("FAIL %-52s %s" % (rel, why))
    if failed:
        raise SystemExit("gen_shader_table --st: %d of %d committed rows cannot be made for the %s ids"
                         % (len(failed), len(rows), what))
    return out


def main_st(check):
    """`--st [--check]`: the committed i.MX8MP table's rows compiled for
    GPU_ST, written to OUT_TABLE_ST, or (--check) regenerated in memory and
    compared with the committed OUT_TABLE_ST byte for byte.

    The i.MX8MP table is never written here. What is printed: how many rows
    and instruction words the ST table differs from the committed i.MX8MP
    table by (the number tests/gc_st_blobs.rs pins), and, when writing,
    how many committed i.MX8MP rows this host's etna_shc remakes byte for
    byte with the i.MX8MP ids in the same run -- a row it does not remake
    would differ in the ST table for a reason other than the ids, so that
    count is the drift the comparison carries.

    Exit 2 with a `gap:` line when there is no etna_shc (st_tool): the
    gate's row is a gap then. Exit 1 when --check finds other bytes."""
    tool = st_tool()
    if tool is None:
        print("gap: no etna_shc (set ETNA_SHC, or MESA_ETNA_TREE with the build-etnaviv of "
              "tools/vivante/README.md) or no %s" % v.GLSLANG, file=sys.stderr)
        return 2
    v.ETNA_SHC = tool
    ident = tool_identity()
    print("gen_shader_table --st: etna_shc %s (%s), %s; ids %s"
          % (ident["etna_shc"][:16], tool, ident["glslang"], " ".join(GPU_ST)))
    with open(OUT_TABLE) as f:
        mx_text = f.read()
    rows = committed_rows(mx_text)
    sources = committed_sources(mx_text)
    if len(rows) < 100:
        raise SystemExit("gen_shader_table --st: only %d rows parsed from %s" % (len(rows), OUT_TABLE))
    new_text = emit_table(st_rows(rows, sources, GPU_ST, "ST"), GPU_ST)
    st = committed_rows(new_text)
    same, changed, added, removed = rows_that_change(mx_text, new_text)
    if added or removed or len(st) != len(rows):
        raise SystemExit("gen_shader_table --st: the ST table does not hold the i.MX8MP rows "
                         "(%d added, %d removed)" % (len(added), len(removed)))
    code_rows = sum(1 for a, b in zip(rows, st) if a["code"] != b["code"])
    words = sum(words_that_differ(a["code"], b["code"]) for a, b in zip(rows, st))
    print("ST table: %d rows; %d rows differ from the committed i.MX8MP table (%d in their "
          "instruction words, %d words); the other %d rows are byte for byte the i.MX8MP's"
          % (len(st), len(changed), code_rows, words, len(same)))
    for n in changed:
        print("    differs: %s" % n)

    if check:
        if not os.path.exists(OUT_TABLE_ST):
            print("gen_shader_table --st --check: %s does not exist; run --st to make it"
                  % os.path.relpath(OUT_TABLE_ST, os.path.join(HERE, "..", "..")))
            return 1
        with open(OUT_TABLE_ST) as f:
            old_text = f.read()
        if old_text == new_text:
            print("vivante_blobs_st.rs: regenerated byte for byte (%d rows)" % len(st))
            return 0
        same2, changed2, added2, removed2 = rows_that_change(old_text, new_text)
        print("vivante_blobs_st.rs: this host regenerates %d of %d committed rows byte for byte; "
              "%d changed, %d added, %d removed" % (len(same2), len(same2) + len(changed2) + len(removed2),
                                                  len(changed2), len(added2), len(removed2)))
        for n in changed2[:10]:
            print("    changed: %s" % n)
        old_lines, new_lines = old_text.split("\n"), new_text.split("\n")
        first = next((i for i, (a, b) in enumerate(zip(old_lines, new_lines)) if a != b),
                     min(len(old_lines), len(new_lines)))
        print("    first differing line %d: committed %r, regenerated %r"
              % (first + 1, (old_lines[first:first + 1] or [""])[0][:100],
                 (new_lines[first:first + 1] or [""])[0][:100]))
        print("    this host's tools: etna_shc %s, %s" % (ident["etna_shc"][:16], ident["glslang"]))
        return 1

    # The drift: this host's i.MX8MP compile against the committed rows.
    mx_today = emit_table(st_rows(rows, sources, GPU_IMX8MP, "i.MX8MP"))
    same_mx, changed_mx, _, _ = rows_that_change(mx_text, mx_today)
    print("this host's etna_shc remakes %d of %d committed i.MX8MP rows byte for byte with the "
          "i.MX8MP ids%s" % (len(same_mx), len(rows),
                              "" if not changed_mx else "; the ST table's difference carries %d rows of "
                              "toolchain drift: %s" % (len(changed_mx), ", ".join(changed_mx[:10]))))
    with open(OUT_TABLE_ST, "w") as f:
        f.write(new_text)
    print("wrote %s (%d rows)" % (os.path.relpath(OUT_TABLE_ST, os.path.join(HERE, "..", "..")), len(st)))
    return 0


def main():
    if "--st" in sys.argv[1:]:
        extra = [a for a in sys.argv[1:] if a not in ("--st", "--check")]
        if extra:
            raise SystemExit("gen_shader_table --st takes only --check, not %s" % " ".join(extra))
        return main_st("--check" in sys.argv[1:])
    if "--append" in sys.argv[1:]:
        return main_append(sys.argv[sys.argv.index("--append") + 1:])
    if "--replace" in sys.argv[1:]:
        return main_replace(sys.argv[sys.argv.index("--replace") + 1:])
    if "--remove" in sys.argv[1:]:
        return main_remove(sys.argv[sys.argv.index("--remove") + 1:])
    for need, where in (("GLSL_TYPES", u), ("SAMPLER_TYPES", u), ("stage_of", u),
                        ("es_version", u), ("_scan_defines", u), ("_resolve_size", u),
                        ("translate_es100_gl", v), ("translate_es300_gl", v),
                        ("translate_450_gl", v), ("compile_one", v)):
        if not hasattr(where, need):
            raise SystemExit("gen_shader_table: %s.%s is missing; this generator needs the "
                             "upstream version of that module" % (where.__name__, need))

    paths = []
    found_dirs = {}
    for d, _, files in os.walk(SHADERS):
        for f in sorted(files):
            if f.endswith((".vert", ".frag")):
                paths.append(os.path.join(d, f))
                rel = os.path.relpath(d, SHADERS)
                rel = "" if rel == "." else rel
                found_dirs.setdefault(rel, []).append(f)
    paths.sort()

    # A directory this generator has never been told about is a failure, not a
    # guess. See TABLE_DIRS: everything it walks becomes rows in a table that
    # ships, and the 13 wedge probes are what happens when it does not ask.
    stray = stray_dirs(found_dirs)
    if stray:
        lines = ["gen_shader_table: %d directory(s) under tools/shaders/ that this "
                 "generator has no instruction about:" % len(stray)]
        for s in stray:
            names = found_dirs[s]
            lines.append("    %-24s %d shader(s), e.g. %s" % (s + "/", len(names), names[0]))
        lines.append("")
        lines.append("Everything walked here becomes a row in the SHIPPED table. Give the")
        lines.append("directory a `dir` line in tools/shaders/precompiled.list: role gc7000")
        lines.append("to ship its shaders here, another role if no GC7000 table row should")
        lines.append("come of it. If it holds test material, it does not belong under")
        lines.append("tools/shaders/ at all.")
        raise SystemExit("\n".join(lines))
    internal = [p for p in paths if os.path.basename(os.path.dirname(p)) == "internal"]
    paths = [p for p in paths if p not in internal]

    shaders, failed = [], []
    for p in paths:
        try:
            sh = reflect(p)
            shaders.append(sh)
        except (Fail, SystemExit) as e:
            # glsl2vivante's ES 1.00 parser exits on a declarator it cannot
            # read (es100/light_amount_*.vert: `u_lights[0 + 16]`); that is a
            # shader left out, as README.md says, not the end of the table.
            failed.append((os.path.relpath(p, SHADERS), str(e)))
            continue
        # A fragment shader that reads gl_FrontFacing gets its second binary.
        if sh["stage"] == "fs" and sh["reads_front_facing"]:
            try:
                shaders.append(front_flipped(p, sh))
            except Fail as e:
                failed.append((os.path.relpath(p, SHADERS),
                               "front-facing variant: %s" % e))
                continue
    for rel, why in failed:
        print("FAIL %-52s %s" % (rel, why))

    # THE COMMITTED TABLE IS THE REFERENCE.
    #
    # Regenerating on this host produces 339 rows and changes 308 of the 324
    # that already exist -- a different etna_shc and a different glslang, not
    # a different compiler on our side. Overwriting silently would replace the
    # reference every downstream number is measured against (the twin-draw
    # partition, the chain score, "the reference wedges at temps 40") without
    # anybody choosing to.
    #
    # So a rebuild that changes an existing row REFUSES, reports how many rows
    # it did reproduce, and says what to pass to mean it.
    new_text = emit_table(shaders)
    if os.path.exists(OUT_TABLE) and "--new-reference" not in sys.argv[1:]:
        with open(OUT_TABLE) as f:
            old_text = f.read()
        same, changed, added, removed = rows_that_change(old_text, new_text)
        total = len(same) + len(changed) + len(removed)
        if changed or removed:
            ident = tool_identity()
            print("reproduced %d of %d committed rows byte for byte" % (len(same), total))
            print("  changed %d, removed %d, added %d" % (len(changed), len(removed), len(added)))
            for n in changed[:5]:
                print("    changed: %s" % n)
            for n in removed[:5]:
                print("    removed: %s" % n)
            print("  this host's tools: etna_shc %s" % ident["etna_shc"][:16])
            print("                     %s" % ident["glslang"])
            raise SystemExit(
                "gen_shader_table: REFUSING to overwrite %s.\n"
                "A rebuild that changes committed rows is a NEW REFERENCE, not a\n"
                "regeneration: every number measured against the old table has to be\n"
                "re-derived in the same commit. Pass --new-reference to mean that, and\n"
                "record the tool identities above in the commit message."
                % os.path.relpath(OUT_TABLE, os.path.join(HERE, "..", "..")))
        print("reproduced %d of %d committed rows byte for byte%s"
              % (len(same), total, "" if not added else ", %d new" % len(added)))

    with open(OUT_TABLE, "w") as f:
        f.write(new_text)

    clear = {}
    for p in internal:
        base = os.path.basename(p)
        if base in ("clear.vert", "clear.frag"):
            clear[base] = reflect(p)
    if len(clear) == 2:
        with open(OUT_CLEAR, "w") as f:
            f.write(emit_clear(clear))
    else:
        print("note: tools/shaders/internal/clear.{vert,frag} missing; %s not written"
              % os.path.relpath(OUT_CLEAR, os.path.join(HERE, "..", "..")))

    print("%d/%d shaders in the table%s" % (len(shaders), len(shaders) + len(failed),
                                            "" if not failed else " (%d failed)" % len(failed)))
    return 1 if failed else 0


if __name__ == "__main__":
    if "--self-test" in sys.argv[1:]:
        _self_test()
        sys.exit(0)
    sys.exit(main())
