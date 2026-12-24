#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mesa 26.2.1's arch-7 internal programs, drawn on the G31 drm-shim.

    tools/mali/panfrost/internal_ref.py <shim work dir> [--out DIR] [NAME...]

The frame shaders the arch-7 GL path builds with yakogl's own Bifrost
compile (src/shaderc/online/mali/snir/preload_bifrost.rs) are Mesa's NIR,
not GLSL: `pan_preload_get_shader` (src/gallium/drivers/panfrost/
pan_fb_preload.c:375-575) builds each and compiles it with `is_blit`. Mesa
prints them only with BIFROST_MESA_DEBUG=shaders,internal. For each program
of PROGRAMS this draws a scene that makes Mesa compile it
(tools/mali/gl_ref.py on the `--gpu g31` shim, PAN_GPU_ID=7093, as
tools/mali/panfrost/jm_ref.sh draws), finds the print whose `name:` line is
the program's, and writes, as tools/mali/bir_refs.py writes a pair's:

  <name>.fs.nir         the NIR at selection, tools/mali/nir_refs.py normalise
  <name>.fs.prera.bir   bi_print_shader after selection and the pre-RA passes
  <name>.fs.postra.bir  after register allocation
  <name>.fs.sched.bir   after scheduling
  <name>.fs.code        the program's bytes in hex, one line (no padding),
                        from the pandecode trace's program of that
                        disassembly

into tools/mali/testdata/v7/internal (or --out). The shim is a tree
`tools/mali/drm_shim_ref.sh build` made with tools/mali/mesa-drm-shim-g31.patch.
One line per program (WROTE, SAME, ERROR); exit 1 on an error, 3 on a
missing shim tree.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "tools", "mali"))
import bir_refs  # noqa: E402
import nir_refs  # noqa: E402

OUT = os.path.join(ROOT, "tools", "mali", "testdata", "v7", "internal")
TRI = [os.path.join(HERE, "tri", "pf_tri.vert"), os.path.join(HERE, "tri", "pf_tri.frag")]

# name: (Mesa's program name, the scene's gl_ref.py arguments)
PROGRAMS = {
    "preload_colour": ("pan_preload([FRAG_RESULT_DATA0;float;2D;samples=1])", ["--second-frame"]),
    # the second frame clears one plane, so Mesa preloads (and the trace
    # holds) only the other one's program
    "preload_depth": (
        "pan_preload([FRAG_RESULT_DEPTH;float;2D;samples=1])",
        ["--second-frame", "--depth-stencil", "--second-clear", "stencil"],
    ),
    "preload_stencil": (
        "pan_preload([FRAG_RESULT_STENCIL;uint;2D;samples=1])",
        ["--second-frame", "--depth-stencil", "--second-clear", "depth"],
    ),
    "preload_zs": (
        "pan_preload([FRAG_RESULT_DEPTH;float;2D;samples=1],[FRAG_RESULT_STENCIL;uint;2D;samples=1])",
        ["--second-frame", "--depth-stencil"],
    ),
}


class RefError(Exception):
    pass


def lib_dir(work):
    for d in (os.path.join(work, "inst", "lib64"),):
        if os.path.isfile(os.path.join(d, "libpanfrost_noop_drm_shim.so")):
            return d
    arch = subprocess.run(["gcc", "-dumpmachine"], capture_output=True, text=True).stdout.strip()
    d = os.path.join(work, "inst", "lib", arch)
    return d if os.path.isfile(os.path.join(d, "libpanfrost_noop_drm_shim.so")) else None


def draw(inst, args, tmp):
    """(stderr lines, trace path) of one scene."""
    trace = os.path.join(tmp, "t.trace")
    env = dict(os.environ, LD_PRELOAD=os.path.join(inst, "libpanfrost_noop_drm_shim.so"), LD_LIBRARY_PATH=inst,
               PAN_GPU_ID="7093", MESA_LOADER_DRIVER_OVERRIDE="panfrost", MESA_SHADER_CACHE_DISABLE="true",
               BIFROST_MESA_DEBUG="shaders,internal", PAN_MESA_DEBUG="linear,nocrc,trace,dump",
               PANDECODE_DUMP_FILE=trace)
    r = subprocess.run(["python3", "-I", "-u", os.path.join(ROOT, "tools", "mali", "gl_ref.py"), inst] + TRI + args,
                       capture_output=True, text=True, env=env, cwd=tmp)
    if r.returncode != 0:
        raise RefError("the draw %s failed: %s" % (" ".join(args), r.stderr.strip().split("\n")[-1]))
    parts = sorted(p for p in os.listdir(tmp) if p.startswith("t.trace."))
    if not parts:
        raise RefError("the draw %s wrote no trace" % " ".join(args))
    whole = os.path.join(tmp, "whole.trace")
    with open(whole, "w") as out:
        for p in parts:
            with open(os.path.join(tmp, p), errors="replace") as f:
                out.write(f.read())
    return r.stderr.split("\n"), whole


def chunk_of(lines, program):
    """The lines of the print of `program` (its `shader:` line to the next),
    without Mesa's own `MESA: ` log lines (the trace file's name, printed
    when a program compiled at a draw is followed by the draw's dump)."""
    lines = [l for l in lines if not l.startswith("MESA: ")]
    starts = [i for i, l in enumerate(lines) if l.startswith("shader: MESA_SHADER_")]
    found = []
    for k, s in enumerate(starts):
        end = starts[k + 1] if k + 1 < len(starts) else len(lines)
        if "name: %s" % program in lines[s:s + 3]:
            found.append(lines[s:end])
    if len(found) != 1:
        raise RefError("%d prints of %s, 1 expected" % (len(found), program))
    return found[0]


def files_of(chunk, trace):
    dumps = nir_refs.cut_dumps(chunk)
    if len(dumps) != 1:
        raise RefError("%d NIR prints in the program's chunk" % len(dumps))
    prera, postra, sched, disasm = bir_refs.cut_prints(chunk)
    code = bir_refs.program_bytes(trace, disasm)
    return {
        "fs.nir": nir_refs.normalise(dumps[0][1]),
        "fs.prera.bir": prera,
        "fs.postra.bir": postra,
        "fs.sched.bir": sched,
        "fs.code": code.hex() + "\n",
    }


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if argv else 2
    work, rest = argv[0], argv[1:]
    out_dir = OUT
    if rest[:1] == ["--out"]:
        if len(rest) < 2:
            print(__doc__, file=sys.stderr)
            return 2
        out_dir, rest = os.path.abspath(rest[1]), rest[2:]
    names = rest or list(PROGRAMS)
    if any(n not in PROGRAMS for n in names):
        print("internal_ref: no program %s" % [n for n in names if n not in PROGRAMS][0], file=sys.stderr)
        return 2
    inst = lib_dir(work)
    if inst is None:
        print("internal_ref: MISSING shim tree: %s has no drm-shim build" % work)
        return 3
    os.makedirs(out_dir, exist_ok=True)
    fail = 0
    scenes = {}
    with tempfile.TemporaryDirectory(prefix="internal_ref.", dir=os.path.join(ROOT, "build")) as tmp:
        for name in names:
            program, args = PROGRAMS[name]
            try:
                key = tuple(args)
                if key not in scenes:
                    d = os.path.join(tmp, "s%d" % len(scenes))
                    os.makedirs(d)
                    scenes[key] = draw(inst, args, d)
                lines, trace = scenes[key]
                files = files_of(chunk_of(lines, program), trace)
            except (RefError, bir_refs.BirError, nir_refs.DumpError, OSError) as e:
                print("ERROR %s %s" % (name, e))
                fail = 1
                continue
            changed = False
            for suffix, text in files.items():
                path = os.path.join(out_dir, "%s.%s" % (name, suffix))
                old = open(path).read() if os.path.isfile(path) else None
                if old != text:
                    with open(path, "w") as f:
                        f.write(text)
                    changed = True
            print("%s %s" % ("WROTE" if changed else "SAME", name))
    return fail


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
