#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mesa 26.2.1's programs for the G31 of the GLES2 pairs the product's
arch-7 compile is held to from their sources: those whose look-ups
bi_lower_tex makes a TEXC of (tools/mali/testdata/v7/texc/, the default),
or another directory of such pairs (--dir consts:
constant expressions as GLSL orders and folds them).

    python3 -I tools/mali/texc_refs.py [--dir NAME] [--build-dir DIR] [--scratch DIR] [NAME...]

Each pair <name>.vert and <name>.frag of the directory is
drawn once on Mesa's drm-shim as the Mali-G31 (drm_shim_ref.sh run --gpu
g31 --uniform-values, which sets BIFROST_MESA_DEBUG=shaders), and each
program's bytes are cut from the pandecode trace as tools/mali/bir_refs.py
cuts them (the variant whose disassembly the trace's program has):
<name>.<variant>.code, one line of hex (vs.position, vs.varying for an IDVS
vertex shader, fs), and <name>.textures, each stage's texture count
(Mesa's `texture_count`, the last bit of `textures_used` plus one,
pan_compiler.c:305-306) as the trace's Renderer State of the vertex job
and of the fragment job print it ("vs N", "fs N"). The pairs are the dEQP-GLES2 shaders named in each
file's first line, as dEQP's log printed them (vertex_*_lod_switch: with the
ES 2.0 magnification switch written in, which a keyed compile of
vertex_*_lod is held to); the product's arch-7 compile
of them (src/shaderc/online/mali/snir/product_bifrost.rs `compile_pair`) is
held to these bytes (product_bifrost_tests.rs). The shim is nir_refs.py's
(--build-dir, MESA_SHIM_WORK, $CONNECTED_DEPS_DIR/mesa-shim). One line per
pair (WROTE, SAME, ERROR); exit 1 on an ERROR.

--dir names another directory of tools/mali/testdata/v7 with pairs in this
form: `pairs`, programs whose link or draw the arch-7 path does something
for (gl_FragCoord.z and .w, a fragment uniform moved into the vertex
shader, gl_FragData at a run-time index).
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import bir_refs  # noqa: E402
import nir_refs  # noqa: E402

V7 = os.path.join(HERE, "testdata", "v7")


def texture_counts(trace):
    """'vs N\nfs N\n': the first Texture count after the trace's top-level
    `Vertex:` and `Fragment:` sections (the Renderer States of an IDVS job's
    two stages), or of its first and second `State:` (those of a vertex job
    and a tiler job: a vertex shader that writes gl_PointSize has no IDVS
    pair, bifrost_nir.c:1181-1184)."""
    got, stage = {}, None
    for line in open(trace, errors="replace"):
        line = line.rstrip("\n")
        if line in ("Vertex:", "Fragment:"):
            stage = "vs" if line == "Vertex:" else "fs"
        elif line == "State:":
            stage = "fs" if "vs" in got else "vs"
        elif stage and stage not in got and line.strip().startswith("Texture count: "):
            got[stage] = int(line.split(":")[1])
    if sorted(got) != ["fs", "vs"]:
        raise bir_refs.BirError("no texture count of both stages in the trace")
    return "vs %d\nfs %d\n" % (got["vs"], got["fs"])


def one(work, d, name, scratch):
    base = os.path.join(d, name)
    with tempfile.TemporaryDirectory(prefix="texc_refs.", dir=scratch) as tmp:
        out = os.path.join(tmp, "g")
        r = subprocess.run(["bash", os.path.join(HERE, "drm_shim_ref.sh"), "run", work, base + ".vert",
                            base + ".frag", out, "--uniform-values", "--gpu", "g31"],
                           capture_output=True, text=True)
        if r.returncode != 0:
            return "ERROR", "the g31 draw failed: " + r.stderr.strip()[-200:]
        with open(out + ".stderr", errors="replace") as f:
            lines = f.read().split("\n")
        files = {}
        for variant, chunk in bir_refs.variant_chunks(lines).items():
            disasm = bir_refs.cut_prints(chunk)[3]
            code = bir_refs.program_bytes(out + ".trace", disasm) if bir_refs.strip(disasm) else b""
            files["%s.code" % variant] = code.hex() + "\n"
        files["textures"] = texture_counts(out + ".trace")
    changed = False
    for suffix, new in files.items():
        path = "%s.%s" % (base, suffix)
        old = open(path).read() if os.path.isfile(path) else None
        if old != new:
            with open(path, "w") as f:
                f.write(new)
            changed = True
    return ("WROTE" if changed else "SAME"), ""


def main(argv):
    vals = {"--dir": "texc", "--build-dir": None, "--scratch": None}
    names = []
    it = iter(argv)
    for a in it:
        if a in vals:
            vals[a] = next(it, None)
        else:
            names.append(a)
    d = os.path.join(V7, vals["--dir"])
    if not names:
        names = sorted(f[:-len(".vert")] for f in os.listdir(d) if f.endswith(".vert"))
    work = nir_refs.shim_work(vals["--build-dir"])
    bad = 0
    for n in names:
        try:
            status, detail = one(work, d, n, vals["--scratch"])
        except bir_refs.BirError as e:
            status, detail = "ERROR", str(e)
        bad += status == "ERROR"
        print("%-7s %s %s" % (status, n, detail))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
