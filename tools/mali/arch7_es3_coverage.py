#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""How much of GLSL ES 3.00 the arch-7 Mali compile takes, by refusal.

    CTS=<VK-GL-CTS clone> python3 -I tools/mali/arch7_es3_coverage.py [--out DIR]
    python3 -I tools/mali/arch7_es3_coverage.py --tsv DIR/programs.tsv [--out DIR]

Runs tests/es3_mali_arch7_corpus.rs (its header says what a program and a
step are, and how single shaders are paired) over the .test files of dEQP's
data/gles3/shaders and ranks the refusals of the programs that must build:

- the refusal's text and the pass that raised it, with the file:line of the
  text in the compiler's sources (a text raised in several places gets each);
- where it lies: the front end, the GLSL to NIR translation, a NIR pass,
  instruction selection, register allocation, scheduling, packing, or the
  product's own checks around the compile;
- what kind of work it is: a 3.00 shape the translation does not take, an
  instruction or a pass the port lacks, or a spill;
- how many programs, of which dEQP groups;
- the stage of issue #34284 that work belongs to.

Only a program's first refusal is seen: a program counted under one row may
meet another when that one is gone.

DIR (default build/arch7-es3) gets programs.tsv (a line a program) and
ranked.md (the tables). It is generated: neither goes into the tree.
--tsv ranks an earlier run without running the test.

Environment: CTS (default: the dependency layout's clone,
tools/cts/deps-env.sh --layout); cargo's own.
"""

import argparse
import collections
import os
import pathlib
import re
import subprocess
import sys

REPO = pathlib.Path(__file__).resolve().parents[2]
SOURCES = ["src/shaderc/online/nir", "src/shaderc/online/mali", "src/shaderc/online"]
FEATURES = "host-test,gpu-mali,shaderc-online,no-shader-table"
LITERAL = re.compile(r'"((?:[^"\\]|\\.|\\\n)*)"', re.S)


def run_corpus(tsv):
    cts = os.environ.get("CTS")
    if not cts:
        layout = subprocess.run([REPO / "tools/cts/deps-env.sh", "--layout"],
                                check=True, capture_output=True, text=True).stdout.strip()
        cts = os.path.join(layout, "VK-GL-CTS")
    data = pathlib.Path(cts).resolve() / "data/gles3/shaders"
    if not data.is_dir():
        sys.exit(f"arch7_es3_coverage: no {data}: CTS= names a VK-GL-CTS clone")
    env = dict(os.environ, DEQP_GLES3_TEST_DIR=str(data), MALI_ARCH7_REPORT=str(tsv))
    subprocess.run(["cargo", "test", "--release", "--no-default-features", "--features", FEATURES,
                    "--test", "es3_mali_arch7_corpus", "corpus", "--", "--exact", "--nocapture"],
                   cwd=REPO, env=env, check=True)


def literals():
    """Text of a string literal -> the places it is written at."""
    at = collections.defaultdict(list)
    seen = set()
    for d in SOURCES:
        for p in sorted((REPO / d).rglob("*.rs")):
            if p in seen or p.name.endswith("tests.rs"):
                continue
            seen.add(p)
            src = p.read_text(encoding="utf-8")
            for m in LITERAL.finditer(src):
                text = " ".join(re.sub(r"\\\n\s*", "", m.group(1)).split())
                if len(text) > 8:
                    at[text].append(f"{p.relative_to(REPO)}:{src.count(chr(10), 0, m.start()) + 1}")
    return at


# The layer a refusal lies in, by the pass that raised it. The first that
# matches; a pass of none of these is a NIR pass.
LAYERS = [
    (r"^(scope::owns|glsl_to_nir|glsl_const|gl_nir_link_)", "translation"),
    (r"^bi_should_idvs", "product"),
    (r"^bi_", "instruction selection"),
    (r"^(the product's|the arch-7)", "product"),
    (r"^PANIC", "a panic of the compiler"),
    (r"^MaliError", "Mali back end (no pass kept)"),
]
# product_bifrost.rs `compile_error`'s one pass for the steps after selection.
AFTER_SELECTION = [
    ("needs spilling", "register allocation (spill)"),
    ("scheduler refused", "scheduling"),
    ("packer refused", "packing"),
]

# The stage of issue #34284 a refusal's work belongs to, by its text: the
# issue's stage table read against the shape named. The first that matches;
# the rest of the translation is stage 2 ("the remaining built-ins,
# matrices, indexing").
STAGES = [
    (r"needs spilling", "- (risk 2)"),
    (r"output at a location above 0", "6"),
    (r"uint |integer operation|int input|flat|derivative|FragDepth|switch statement|output other than|fragment output", "1"),
    (r"VertexID|InstanceID|integer attribute", "4"),
    (r"uniform block", "3"),
    (r"look-up|sampler|textureSize|texel", "5"),
]


def layer(name, why):
    for mark, what in AFTER_SELECTION:
        if mark in why:
            return what
    for rx, what in LAYERS:
        if re.match(rx, name):
            return what
    return "NIR pass"


def kind(where_):
    if where_ == "translation":
        return "shape not translated"
    if "spill" in where_:
        return "spill"
    return "port lacks a pass or instruction"


def stage(why):
    for rx, s in STAGES:
        if re.search(rx, why):
            return s
    return "2"


def group(case):
    """dEQP-GLES3.functional.shaders.arrays.x.y -> shaders.arrays."""
    return ".".join(case.split(".")[2:4])


def table(head, rows):
    out = ["| " + " | ".join(head) + " |", "|" + " --- |" * len(head)]
    out += ["| " + " | ".join(str(c).replace("|", "\\|") for c in r) + " |" for r in rows]
    return out


def listed(counter):
    return ", ".join(f"{k} {n}" for k, n in counter.most_common())


def ranked(tsv):
    rows = [line.rstrip("\n").split("\t") for line in tsv.read_text(encoding="utf-8").splitlines()]
    must = [r for r in rows if r[1] == "Pass"]
    if not must:
        sys.exit(f"arch7_es3_coverage: {tsv} holds no program that must build")
    built = [r for r in must if r[2] == "built"]
    mustpass = (REPO / "tools/cts/gles3-mustpass.txt").read_text(encoding="utf-8").split()
    in_list = set(mustpass)
    listed_must = [r for r in must if r[0] in in_list]
    listed_built = sum(1 for r in listed_must if r[2] == "built")
    size = collections.Counter(group(c) for c in mustpass if c.startswith("dEQP-GLES3.functional."))
    at = literals()

    out = ["# GLSL ES 3.00 through the arch-7 Mali compile", "",
           "Generated by tools/mali/arch7_es3_coverage.py; only a program's first refusal is counted.", "",
           f"{len(rows)} programs, {len(must)} must build: {len(built)} build "
           f"({100 * len(built) / len(must):.1f} %), {len(must) - len(built)} are refused. "
           f"Of the {len(listed_must)} that are cases of tools/cts/gles3-mustpass.txt, {listed_built} build.", ""]
    wrong = [r for r in rows if r[1] != "Pass" and r[2] == "built"]
    out += [f"Programs that must not build and do: {len(wrong)}"
            + (" (" + ", ".join(sorted(r[0] for r in wrong)[:10]) + ")" if wrong else "") + ".", ""]

    why = collections.defaultdict(list)
    for r in must:
        if r[2] != "built":
            why[(r[2], r[3], r[4])].append(r[0])
    ranks = sorted(why.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    body = []
    for (step, name, text), cases in ranks:
        lay = {"front": "front end", "link": "link rules"}.get(step) or layer(name, text)
        body.append([len(cases), text, name or "-", "; ".join(at.get(text, [])) or "-", lay,
                     kind(lay) if step == "compile" else "-", listed(collections.Counter(map(group, cases))), stage(text)])
    out += ["## Refusals, ranked", ""]
    out += table(["programs", "refusal", "pass", "raised at", "layer", "kind", "groups", "stage of #34284"], body)

    for title, col in (("layer", 4), ("kind", 5), ("stage of #34284", 7)):
        n = collections.Counter()
        for b in body:
            n[b[col]] += b[0]
        out += ["", f"## By {title}", ""] + table([title, "programs"], n.most_common())

    per = collections.defaultdict(lambda: [0, 0])
    for r in must:
        per[group(r[0])][0] += 1
        per[group(r[0])][1] += r[2] == "built"
    out += ["", "## By group", "",
            "The case count is the whole group's in gles3-mustpass.txt, with the cases that must not build and "
            "those dEQP makes in C++, which are no part of this corpus.", ""]
    out += table(["group", "must build", "build", "cases in the mustpass list"],
                 [[g, m, b, size[g]] for g, (m, b) in sorted(per.items())])
    unseen = {g: n for g, n in size.items() if g.startswith("shaders.") and g not in {group(r[0]) for r in rows}}
    out += ["", "Shader groups of the mustpass list with no program in the corpus (made in C++; not measured here): "
            + listed(collections.Counter(unseen)) + "."]
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=pathlib.Path, default=REPO / "build/arch7-es3")
    ap.add_argument("--tsv", type=pathlib.Path, help="rank this run's programs.tsv; run nothing")
    a = ap.parse_args()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    tsv = a.tsv
    if tsv is None:
        tsv = out / "programs.tsv"
        run_corpus(tsv)
    text = ranked(tsv)
    (out / "ranked.md").write_text(text, encoding="utf-8")
    print(text, end="")
    print(f"arch7_es3_coverage: {tsv}, {out / 'ranked.md'}", file=sys.stderr)


if __name__ == "__main__":
    main()
