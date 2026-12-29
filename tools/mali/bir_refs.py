#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mesa's BIR of the arch-7 reference programs, at the three points Mesa prints it.

    tools/mali/bir_refs.sh [--build-dir DIR] [--out-dir DIR] [--jobs N] [--scratch DIR] [NAME...]

NAME is a pair of tools/mali/testdata/v7 (a <name>.nir.sha there) or a glob
of them; default every one. For each pair the program is drawn on Mesa
26.2.1's drm-shim as the Mali-G31 (drm_shim_ref.sh run --gpu g31, which sets
BIFROST_MESA_DEBUG=shaders), with the option set tools/mali/nir_refs.py
draws its arch-7 references with (the first of its OPTION_SETS whose G610
draw gives the committed words). bifrost_compile.c's
bi_compile_variant_nir prints, per variant, after the NIR at selection
(:4409-4415):

  prera   bi_print_shader after selection, the pre-RA passes and
          bi_lower_branch (:4538-4539): SSA values, before the helper
          analysis, the dual-texture fusion, bi_lower_fau and the pre-RA
          schedulers.
  postra  bi_print_shader after register allocation and bi_opt_post_ra
          (:4584-4585): registers; before bi_opt_control_flow, bi_schedule
          and bi_assign_scoreboard (:4587-4600).
  sched   bi_print_shader after scheduling, the scoreboard,
          bi_analyze_helper_terminate and bi_mark_clauses_td (:4606-4607):
          clauses of tuples, the scoreboard state of each block.

then disassemble_bifrost of the program (:4617-4622). The pandecode trace
of the draw holds the program's bytes: each clause's quadwords as hex
(`# xxxxxxxx xxxxxxxx xxxxxxxx xxxxxxxx`, disassemble.c verbose, which
pandecode uses), next to the same disassembly. A trace program is the
variant's when its disassembly, the `#` lines left out, is the stderr's.

Written to tools/mali/testdata/v7 (--out-dir names another), per variant
(vs.position, vs.varying for an IDVS vertex shader, fs):
<name>.<variant>.<point>.bir, each print as Mesa wrote it (nothing is
normalised: the BIR printer in src/shaderc/online/mali/bi_ir must write the
same bytes), and <name>.<variant>.code, the program's bytes in hex, one
line (the clauses, no prefetch padding). A pair's select NIR must be the
committed one (<name>.<variant>.nir, nir_refs.py normalise), so the BIR is
of the program the arch-7 NIR references are; else the pair is an ERROR.
One line per pair (WROTE, SAME, NO-DRAW, ERROR), then a count line; exit 1
on NO-DRAW or ERROR. The shim is nir_refs.py's (--build-dir, MESA_SHIM_WORK,
$CONNECTED_DEPS_DIR/mesa-shim); it is not built here (drm_shim_ref.sh build).
"""
import concurrent.futures
import fnmatch
import glob
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import nir_refs  # noqa: E402

V7_DIR = nir_refs.V7_DIR
POINTS = ["prera", "postra", "sched"]
SHADER = re.compile(r"^Shader 0x[0-9a-f]+ \(GPU VA ([0-9a-f]+)\) sz \d+$")
QUAD = re.compile(r"^# ([0-9a-f]{8}) ([0-9a-f]{8}) ([0-9a-f]{8}) ([0-9a-f]{8}) $")
SCOREBOARD = re.compile(r"^slot \d+ (reads|writes):( r\d+)+$")


class BirError(Exception):
    pass


def variant_chunks(stderr_lines):
    """{variant: lines from its `shader:` line to the next}: the order of
    nir_refs.select_dumps (position then varying for an IDVS vertex shader)."""
    starts = [i for i, l in enumerate(stderr_lines) if l.startswith("shader: MESA_SHADER_")]
    vs, fs = [], []
    for k, s in enumerate(starts):
        end = starts[k + 1] if k + 1 < len(starts) else len(stderr_lines)
        stage = stderr_lines[s][len("shader: "):].strip()
        chunk = stderr_lines[s:end]
        if stage == "MESA_SHADER_VERTEX":
            vs.append(chunk)
        elif stage == "MESA_SHADER_FRAGMENT":
            fs.append(chunk)
        else:
            raise BirError("a %s print" % stage)
    if len(vs) not in (1, 2) or len(fs) != 1:
        raise BirError("%d vertex and %d fragment prints, 1 or 2 and 1 expected" % (len(vs), len(fs)))
    out = {"vs.position": vs[0], "fs": fs[0]}
    if len(vs) == 2:
        out["vs.varying"] = vs[1]
    return out


def cut_prints(chunk):
    """(prera, postra, sched, disassembly lines) of one variant's chunk.

    Each print starts with its entry block, block0 (bi_compile_variant_nir
    numbers the blocks in list order, :4433-4435; bi_opt_control_flow never
    removes the entry). A print ends with the blank line of its last block
    (bi_print.c print_block); the scheduled one starts with the entry
    block's scoreboard lines and a blank line (print_block) when it is
    scheduled. The disassembly starts at clause_0; an empty program has none, and the
    shader-db line follows its print."""
    b0 = [i for i, l in enumerate(chunk) if l == "block0 {"]
    if len(b0) != 3:
        raise BirError("%d BIR prints, 3 expected" % len(b0))
    dis = [i for i, l in enumerate(chunk) if l == "clause_0:"]
    if not dis:
        # an empty program (an IDVS varying variant with no varying):
        # nothing to disassemble, the shader-db line follows the print
        dis = [i for i, l in enumerate(chunk) if l.startswith("MESA_SHADER_") and i > b0[2]][:1]
    if len(dis) != 1 or dis[0] < b0[2]:
        raise BirError("no disassembly after the BIR prints")
    # A scheduled print starts with the entry's scoreboard lines and a blank
    # line after the blank line that ends the print before it. A block with
    # no instruction is never marked scheduled (bi_schedule_block returns
    # before, bifrost/bi_schedule.c:2001-2004), and prints without them: the
    # entry of an empty program.
    j = b0[2]
    if chunk[j - 1] == "" and (chunk[j - 2] == "" or SCOREBOARD.match(chunk[j - 2])):
        j -= 1
        while SCOREBOARD.match(chunk[j - 1]):
            j -= 1
    end = dis[0]
    disasm = []
    for line in chunk[end:]:
        if line.startswith("MESA_SHADER_") or line.startswith("shader: "):
            break
        disasm.append(line)
    texts = [chunk[b0[0]:b0[1]], chunk[b0[1]:j], chunk[j:end]]
    return ["\n".join(t) + "\n" for t in texts] + [disasm]


def trace_blocks(path):
    """The lines of each program block of the trace: from its `Shader 0x...`
    line to the next one (the descriptors pandecode prints after it
    included)."""
    out = []
    for line in open(path, errors="replace"):
        line = line.rstrip("\n")
        if SHADER.match(line):
            out.append([])
        elif out:
            out[-1].append(line)
    return out


def strip(lines):
    while lines and lines[-1] == "":
        lines = lines[:-1]
    return lines


def block_program(block, want):
    """The bytes of a trace block whose disassembly, the `#` lines left out,
    starts with the lines `want`; None for another program."""
    got, quads = [], bytearray()
    for line in block:
        if len(got) == len(want):
            break
        m = QUAD.match(line)
        if m:
            # words[3] first: "low bit on the right" (disassemble.c dump_clause)
            for w in reversed(m.groups()):
                quads.extend(int(w, 16).to_bytes(4, "little"))
        elif not line.lstrip().startswith("#"):
            if line != want[len(got)]:
                return None
            got.append(line)
    return bytes(quads) if len(got) == len(want) else None


def program_bytes(trace, disasm):
    want = strip(disasm)
    found = [b for b in (block_program(blk, want) for blk in trace_blocks(trace)) if b is not None]
    if not found:
        raise BirError("no program of the trace has the variant's disassembly")
    if any(f != found[0] for f in found):
        raise BirError("two programs of the trace with the variant's disassembly differ")
    return found[0]


def one(work, name, out_dir, scratch):
    base = os.path.join(nir_refs.DATA, name)
    with open(base + ".expect.json") as f:
        committed = json.load(f)
    extra = nir_refs.bindings(base)
    with tempfile.TemporaryDirectory(prefix="bir_refs.", dir=scratch) as tmp:
        for k, opts in enumerate(nir_refs.OPTION_SETS):
            vs = nir_refs.draw(work, base, os.path.join(tmp, "v%d" % k), opts + extra, "vs")
            if vs is not None and nir_refs.words_equal(vs[2], committed):
                break
        else:
            return "NO-DRAW", "no option set gives the reference's words"
        out = os.path.join(tmp, "g")
        r = subprocess.run(["bash", os.path.join(HERE, "drm_shim_ref.sh"), "run", work,
                            base + ".vert", base + ".frag", out] + opts + extra + ["--gpu", "g31"],
                           capture_output=True, text=True)
        if r.returncode != 0:
            return "ERROR", "the g31 draw failed"
        with open(out + ".stderr", errors="replace") as f:
            lines = f.read().split("\n")
        select = nir_refs.select_dumps(lines)
        files = {}
        for variant, chunk in variant_chunks(lines).items():
            committed_nir = os.path.join(V7_DIR, "%s.%s.nir" % (name, variant))
            if not os.path.isfile(committed_nir):
                raise BirError("%s: no committed NIR for %s" % (name, variant))
            with open(committed_nir) as f:
                if nir_refs.normalise(select[variant]) != f.read():
                    raise BirError("%s: the select NIR is not the committed one" % variant)
            prera, postra, sched, disasm = cut_prints(chunk)
            for p, t in zip(POINTS, (prera, postra, sched)):
                files["%s.%s.bir" % (variant, p)] = t
            code = program_bytes(out + ".trace", disasm) if strip(disasm) else b""
            files["%s.code" % variant] = code.hex() + "\n"
    changed = False
    for suffix, new in files.items():
        path = os.path.join(out_dir, "%s.%s" % (name, suffix))
        old = open(path).read() if os.path.isfile(path) else None
        if old != new:
            with open(path, "w") as f:
                f.write(new)
            changed = True
    return ("WROTE" if changed else "SAME"), " ".join(opts)


def select(args):
    names = sorted(os.path.basename(p)[:-len(".nir.sha")] for p in glob.glob(os.path.join(V7_DIR, "*.nir.sha")))
    if not args:
        return names
    return [n for n in names if any(fnmatch.fnmatchcase(n, a) for a in args)]


def main(argv):
    if "-h" in argv or "--help" in argv:
        print(__doc__)
        return 0
    vals = {"--build-dir": None, "--out-dir": None, "--jobs": "4", "--scratch": None}
    args = []
    i = 0
    while i < len(argv):
        if argv[i] in vals:
            if i + 1 >= len(argv):
                print(__doc__, file=sys.stderr)
                return 2
            vals[argv[i]] = argv[i + 1]
            i += 2
        else:
            args.append(argv[i])
            i += 1
    names = select(args)
    if not names:
        print("bir_refs: no pair selected", file=sys.stderr)
        return 2
    work = nir_refs.shim_work(vals["--build-dir"])
    out_dir = os.path.abspath(vals["--out-dir"]) if vals["--out-dir"] else V7_DIR
    os.makedirs(out_dir, exist_ok=True)

    def job(name):
        try:
            return one(work, name, out_dir, vals["--scratch"])
        except (OSError, ValueError, BirError, nir_refs.DumpError, subprocess.SubprocessError) as e:
            return "ERROR", str(e)
    counts = {"WROTE": 0, "SAME": 0, "NO-DRAW": 0, "ERROR": 0}
    with concurrent.futures.ThreadPoolExecutor(int(vals["--jobs"])) as pool:
        for name, (status, detail) in zip(names, pool.map(job, names)):
            counts[status] += 1
            print("%s %s%s" % (status, name, " " + detail if detail else ""), flush=True)
    print("%d written, %d unchanged, %d no draw, %d errors"
          % (counts["WROTE"], counts["SAME"], counts["NO-DRAW"], counts["ERROR"]))
    return 1 if counts["NO-DRAW"] or counts["ERROR"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
