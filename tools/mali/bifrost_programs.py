#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The Bifrost programs Mesa 26.2.1 compiles for the Mali-G31 (pan_shc, arch 7),
one line per program region, for the clause packer's repack test
(src/shaderc/online/mali/bifrost_isa/clause_tests.rs, layer 3).

    bifrost_programs.py lines <pan_shc json>...      print the regions' lines
    bifrost_programs.py run <pan_shc> <stem>...      compile tools/mali/testdata/<stem>.{vert,frag}
                                                      with glsl2pan.py --gpu-id 70930000 and print
                                                      their lines
    bifrost_programs.py blend <pan_shc> <key>...       compile the blend shaders of the keys
                                                      (pan_shc --blend --gpu-id 70930000; a key is
                                                      the 8 words of a pan_shc --blend line joined
                                                      by commas) and print their lines

    bifrost_programs.py check <pan_shc> <fixture>      compile every program of a fixture again and
                                                      require its line, byte for byte (the gate row
                                                      tools/gate/rows/mali-bifrost-programs-ref.sh)

A line: "<stem> <stage> <region> <wait_6><wait_7> <blend return offsets, comma
separated, or -> <the region's bytes in hex>". The region is the program's bytes
up to the next region (bi_pack_clauses' output: the clauses, then zeros for the
prefetcher). A stem's json is the stdout of glsl2pan.py (its first line is
pan_shc's build line). A blend shader's line is "<key> blend blend 00 - <hex>".
Which lines are committed is the repack test's choice
(YAKOGL_BIFROST_PROGRAMS_PICK in clause_tests.rs).
"""

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def lines_of(stem, text):
    """The lines of one pan_shc json output."""
    j = json.loads(text[text.index("{"):])
    out = []
    for st in ("vs", "fs"):
        x = j[st]
        code = b"".join(int(w, 16).to_bytes(8, "little") for w in x["code"])
        for r in x["regions"]:
            b = code[r["offset"]:r["offset"] + r["size"]]
            waits = "%d%d" % (bool(x.get("wait_6")), bool(x.get("wait_7")))
            blend = ",".join(str(bb["return_offset"]) for bb in x.get("blend", [])) or "-"
            out.append("%s %s %s %s %s %s" % (stem, st, r["name"], waits, blend, b.hex()))
    return out


def run(pan_shc, stem):
    d = os.path.join(ROOT, "tools/mali/testdata")
    env = dict(os.environ, PAN_SHC=pan_shc)
    p = subprocess.run(
        [sys.executable, "-I", os.path.join(ROOT, "tools/mali/glsl2pan.py"),
         os.path.join(d, stem + ".vert"), os.path.join(d, stem + ".frag"), "--gpu-id", "70930000"],
        env=env, capture_output=True, text=True)
    if p.returncode != 0:
        sys.stderr.write("bifrost_programs.py: %s: pan_shc failed: %s\n"
                         % (stem, (p.stderr.strip().splitlines() or ["?"])[-1]))
        sys.exit(1)
    return lines_of(stem, p.stdout)


def blend(pan_shc, keys):
    p = subprocess.run([pan_shc, "--blend", "--gpu-id", "70930000"],
                       input="".join(k.replace(",", " ") + "\n" for k in keys),
                       capture_output=True, text=True)
    if p.returncode != 0:
        sys.stderr.write("bifrost_programs.py: pan_shc --blend failed: %s\n" % p.stderr[-300:])
        sys.exit(1)
    text = p.stdout[p.stdout.index("{"):]
    dec = json.JSONDecoder()
    out = []
    i = 0
    while i < len(text):
        while i < len(text) and text[i].isspace():
            i += 1
        if i == len(text):
            break
        j, i = dec.raw_decode(text, i)
        code = b"".join(int(w, 16).to_bytes(8, "little") for w in j["words"])
        out.append("%s blend blend 00 - %s" % (j["equation"].replace(" ", ","), code.hex()))
    if len(out) != len(keys):
        sys.stderr.write("bifrost_programs.py: %d blend shaders for %d keys\n" % (len(out), len(keys)))
        sys.exit(1)
    return out


def check(pan_shc, fixture):
    with open(fixture) as fp:
        want = [ln.rstrip("\n") for ln in fp if ln.strip() and not ln.startswith("#")]
    stems, keys = [], []
    for ln in want:
        f = ln.split(" ")
        if len(f) != 6:
            sys.stderr.write("bifrost_programs.py: not a program line: %s\n" % ln[:80])
            return 1
        (keys if f[1] == "blend" else stems).append(f[0])
    got = {}
    for stem in dict.fromkeys(stems):
        for ln in run(pan_shc, stem):
            got[tuple(ln.split(" ")[:3])] = ln
    if keys:
        for ln in blend(pan_shc, keys):
            got[tuple(ln.split(" ")[:3])] = ln
    bad = [ln for ln in want if got.get(tuple(ln.split(" ")[:3])) != ln]
    for ln in bad:
        print("%s: not what pan_shc makes now" % " ".join(ln.split(" ")[:3]))
    if bad:
        return 1
    print("%d programs as pan_shc makes them" % len(want))
    return 0


def main(argv):
    if len(argv) >= 2 and argv[0] == "lines":
        for p in argv[1:]:
            stem = os.path.basename(p)[:-len(".json")]
            with open(p) as fp:
                print("\n".join(lines_of(stem, fp.read())))
        return 0
    if len(argv) >= 3 and argv[0] == "run":
        for stem in argv[2:]:
            print("\n".join(run(argv[1], stem)))
        return 0
    if len(argv) >= 3 and argv[0] == "blend":
        print("\n".join(blend(argv[1], argv[2:])))
        return 0
    if len(argv) == 3 and argv[0] == "check":
        return check(argv[1], argv[2])
    sys.stderr.write(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
