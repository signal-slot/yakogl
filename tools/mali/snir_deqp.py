#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The new compile path (the shader NIR line, issue #11251) on the
dEQP-GLES2 programs, program by program and case by case (issue #25298).
HOST-ONLY: no board.

    python3 -I tools/mali/snir_deqp.py <out> [--programs DIR] [--deqp-run RUN]
        [--mesa-cache DIR | --no-mesa] [--slice DIR]... [--mustpass FILE]
        [--cases-tsv DIR|FILE [--all-rows] [--list]] [--jobs N]
        [--dump-words DIR]

The programs (both read, joined by their text):

  --programs DIR   the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml;
                   default $DEQP_ES2_PROGRAMS): programs/<id>.vert and .frag,
                   index.tsv (the first case of each program only) and
                   cases-without-program.txt
  --deqp-run RUN   a tools/mali/deqp-host-measure.sh run directory (with
                   --cases tools/cts/gles2-mustpass.txt for the whole tree):
                   programs.tsv maps EVERY case to every program it logs.
                   The case map is the union of both: the run's, and the
                   first case of each harvest program (index.tsv names one
                   case per program; without a run the per-case tables are
                   partial, and the output says so).

Mesa's words: --mesa-cache DIR (default $SNIR_DEQP_MESA, else the path
tools/cts/deps-env.sh --present prints for SNIR_DEQP_MESA; --programs
resolves DEQP_ES2_PROGRAMS the same way): the reference
cache of tools/mali/corpus_diff.py (<key>.expect.json, <key>.noref with
Mesa's reason, <key>.zero-uniforms), keyed by corpus_diff.py's program key.
Fill it with corpus_diff.py's gather and ref stages, for example

    python3 -I tools/mali/corpus_diff.py <dir> --pairs $DEQP_ES2_PROGRAMS/programs \\
        --stage gather
    python3 -I tools/mali/corpus_diff.py <dir> --stage ref --ref-cache <cache> --jobs 32

Without a usable cache the run exits 2 and prints the build command
(tools/cts/deps-env.sh --build SNIR_DEQP_MESA). --no-mesa runs without
references anyway: every program the new path selects is `nomesa`, and the
report header says so.

Ours: src/shaderc/online/mali/snir/deqp_measure_tests.rs (the lib test
`the_new_path_on_the_deqp_programs`, built once, run in --jobs processes on
shares of the programs): per program the old path's verdict (the product's
entry points: compiles, or refused at a step with its log) and per stage
the new path's, step by step (the front end and scope::owns with every
blocker class, the translation, the pass pipeline, the selection, the words
against Mesa's).

The cases: --mustpass (default tools/cts/gles2-mustpass.txt), and the board
slices (--slice, any number; a tools/cts/log/<date>-<board>-gles2-* directory
with results.tsv, else cases.tsv) for the cases that do not pass on the board. Each case is

  i    no program of it is refused on the old path (a program the front end
       rejects as invalid GLSL, a negative case, is not a refusal)
  ii   the old path refuses a program of it, and every such program
       compiles on the new path to Mesa's words in both stages
  iii  the old path refuses a program of it and the new path does not
       give Mesa's words for every such program: the reasons, all of them
  iv   no program data for the case

--cases-tsv DIR|FILE  takes the case list from a board slice instead of
the mustpass list: DIR is a tools/cts/log/<slice> directory (its cases.tsv,
else its results.tsv), FILE a cases.tsv (tools/cts/log/README.md). Only the
rows whose status is not Pass are taken; --all-rows takes every row. The
board column of the output comes from those rows. --list prints the case
names it would take, one per line, and exits (no programs, no cargo).
--cases-tsv and --slice may be given several times: the statuses are joined, and
a case with different statuses in two of them is an error naming both.
--slice and --mustpass keep working as before; a --slice directory with
only cases.tsv gives its not-pass cases as the case list, as --cases-tsv does.

--dump-words DIR  for each program whose words differ from Mesa's, writes
into DIR (the lib test, SNIR_DEQP_DUMP): <program>.<region>.ours.words and
.ref.words (one hex word per line), <program>.<region>.ours.txt and
.ref.txt (Mesa's Valhall disassembly, tools/mali/va_disasm_ref.sh's, one
instruction per line) and <program>.<region>.first-diff.txt (the first
differing instruction, both sides). <region> is the first differing region
(vs.position, vs.varying or fs.fragment). It needs python3 with mako and a
C compiler (tools/mali/va_disasm_ref.sh). The other output is unchanged.

A program whose words differ and whose source compares a gl_Max* built-in
with a literal (dEQP-GLES2's builtin_variable.max_*) is `limit`, not
`differ`: dEQP writes the limit of the driver it runs on into the source,
so the harvest's program is the harvesting driver's, and neither Mesa's nor
ours (tests/mali_snir_builtinconst.rs compares those). summary.md lists
them apart.

--deqp-tests DIR  the dEQP-GLES2 data/gles2/shaders directory (default
$DEQP_GLES2_TEST_DIR, else $CONNECTED_DEPS_DIR/VK-GL-CTS-gles2-data): the
cases whose .test file says `expect compile_fail` or `link_fail` (negative
cases: dEQP wants the program refused) are class (n), and a program only such
cases use is `negative`: listed apart in summary.md, never ranked as a
refusal site.

Output, in <out> (nothing is written in the tree): programs.tsv (one row per
program), cases.tsv (one row per case), summary.md (the tables; also
printed). Standard library only (and cargo). It pins no count.
"""
import argparse
import collections
import concurrent.futures
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
FEATURES = "host-test,gpu-mali,shaderc-online,no-shader-table"
TEST = "shaderc::online::mali::snir::deqp_measure_tests::the_new_path_on_the_deqp_programs"
EINVAL = -22
STEPS = ("owns", "blockers", "xlate", "nir", "select", "words")
CLASSES = ("i", "ii", "iii", "iv", "n")
NEGATIVE_REASON = "dEQP expects this program to fail to compile or link: a refusal is the right answer"


def nl(text):
    return text if text.endswith("\n") else text + "\n"


def program_key(vs, fs):
    """corpus_diff.py's program_key: its reference cache's name."""
    return hashlib.sha256((nl(vs) + "\0" + nl(fs)).encode()).hexdigest()[:16]


def read(path):
    with open(path, encoding="utf-8", newline="") as f:
        return f.read()


# ---- the programs and the cases -------------------------------------------------

class Corpus:
    """The programs by key (vertex and fragment source paths) and each case's
    program keys."""

    def __init__(self):
        self.paths = {}
        self.cases = collections.OrderedDict()
        self.complete_map = False
        self.notes = []
        self.negative = set()  # cases whose dEQP .test says compile_fail / link_fail

    def add(self, base):
        vs, fs = read(base + ".vert"), read(base + ".frag")
        key = program_key(vs, fs)
        self.paths.setdefault(key, (base + ".vert", base + ".frag"))
        return key

    def harvest(self, d):
        index = os.path.join(d, "index.tsv")
        if not os.path.exists(index):
            raise SystemExit("snir_deqp: %s has no index.tsv (tools/cts/deps-env.sh --build DEQP_ES2_PROGRAMS)" % d)
        n = 0
        with open(index, encoding="utf-8") as f:
            head = next(f).rstrip("\n").split("\t")
            for line in f:
                row = dict(zip(head, line.rstrip("\n").split("\t")))
                key = self.add(os.path.join(d, "programs", row["id"]))
                n += 1
                # the first case of each program: with a host run's map too,
                # for a program that run did not log (a case can stop at
                # the first program the old path refuses)
                keys = self.cases.setdefault(row["case"], [])
                if key not in keys:
                    keys.append(key)
        self.notes.append("harvest %s: %d programs" % (d, n))

    def host_run(self, run):
        tsv = os.path.join(run, "programs.tsv")
        if not os.path.exists(tsv):
            raise SystemExit("snir_deqp: %s has no programs.tsv (tools/mali/deqp-host-measure.sh --cases ...)" % run)
        self.complete_map = True
        keys = {}
        with open(tsv, encoding="utf-8") as f:
            next(f)
            for line in f:
                pid, case = line.rstrip("\n").split("\t")
                if pid not in keys:
                    keys[pid] = self.add(os.path.join(run, "programs", pid))
                if keys[pid] not in self.cases.setdefault(case, []):
                    self.cases[case].append(keys[pid])
        self.notes.append("deqp-host-measure run %s: %d programs, %d cases" % (run, len(keys), len(self.cases)))


def negative_cases(shaders):
    """The dEQP-GLES2 cases (full names) whose .test file expects the
    program to fail: `expect compile_fail`, `link_fail`, `compile_link_fail`.
    SHADERS is the data/gles2/shaders directory of VK-GL-CTS (tools/cts/deps.toml,
    VK-GL-CTS-gles2-data). A case with one body for both stages (dEQP's
    `both`) is two cases, _vertex and _fragment."""
    sys.path.insert(0, os.path.join(ROOT, "tools"))
    import es100_oracle as o
    out = set()
    for fn in sorted(os.listdir(shaders)):
        if not fn.endswith(".test"):
            continue
        with open(os.path.join(shaders, fn), encoding="utf-8") as f:
            text = f.read()
        for c in o.Parser(o.tokenize(text), fn).parse():
            if c.expect in ("pass", "build_successful", "validation_fail"):
                continue
            base = "dEQP-GLES2.functional.shaders.%s.%s" % (fn[:-len(".test")], c.name)
            out.add(base)
            if c.both is not None:
                out.update((base + "_vertex", base + "_fragment"))
    return out


def find_tests_dir(arg):
    """The shaders directory with the dEQP .test files: --deqp-tests, then
    $DEQP_GLES2_TEST_DIR, then $CONNECTED_DEPS_DIR/VK-GL-CTS-gles2-data."""
    cands = [arg, os.environ.get("DEQP_GLES2_TEST_DIR")]
    if os.environ.get("CONNECTED_DEPS_DIR"):
        cands.append(os.path.join(os.environ["CONNECTED_DEPS_DIR"], "VK-GL-CTS-gles2-data"))
    for c in cands:
        for sub in ("", "data/gles2/shaders"):
            if c and os.path.isfile(os.path.join(c, sub, "linkage.test")):
                return os.path.join(c, sub)
    return None


def negative_programs(corpus):
    """Keys of the programs only negative cases use."""
    users = collections.defaultdict(list)
    for case, keys in corpus.cases.items():
        for k in keys:
            users[k].append(case)
    return set(k for k, cs in users.items() if all(c in corpus.negative for c in cs))


def _slices_module():
    """tools/cts/slices.py, loaded by path (its readers parse a slice)."""
    import importlib.util
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "cts", "slices.py")
    spec = importlib.util.spec_from_file_location("slices", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def board_status(slices):
    """{case: status} of the slices' cases.tsv (else results.tsv), joined.

    Two slices naming one case with different statuses are an error naming both."""
    sl = _slices_module()
    out = {}
    where = {}

    def put(c, st, d):
        if c in out and out[c] != st:
            raise SystemExit("snir_deqp: %s is %s in %s but %s in %s" % (c, out[c], where[c], st, d))
        out[c] = st
        where.setdefault(c, d)

    for d in slices:
        cases = os.path.join(d, "cases.tsv")
        if os.path.exists(cases):
            rows, _ = sl.read_cases(cases, want_value=True)
            for c, (st, _v, _d) in rows.items():
                put(c, st, d)
        elif os.path.exists(os.path.join(d, "results.tsv")):
            for c, (st, _v, _d) in sl.from_mali_results(os.path.join(d, "results.tsv")).items():
                put(c, st, d)
        else:
            raise SystemExit("snir_deqp: %s has no cases.tsv or results.tsv" % d)
    return out


def slices_rows(paths):
    """[(case, status)] of several slices joined; a case with two statuses is an error."""
    out = {}
    where = {}
    for p in paths:
        for c, st in slice_rows(p):
            if c in out and out[c] != st:
                raise SystemExit("snir_deqp: %s is %s in %s but %s in %s" % (c, out[c], where[c], st, p))
            out.setdefault(c, st)
            where.setdefault(c, p)
    return list(out.items())


def slice_rows(path):
    """[(case, status)] of a slice directory (cases.tsv, else results.tsv) or a tsv file."""
    if os.path.isdir(path):
        for n in ("cases.tsv", "results.tsv"):
            if os.path.exists(os.path.join(path, n)):
                path = os.path.join(path, n)
                break
        else:
            raise SystemExit("snir_deqp: %s has no cases.tsv or results.tsv" % path)
    out = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            c = line.rstrip("\n").split("\t")
            if len(c) >= 2 and c[0] != "case":
                out.append((c[0], c[1]))
    return out


# ---- ours ----------------------------------------------------------------------

def test_binary():
    """The lib test executable, built once."""
    cmd = ["cargo", "test", "-p", "yakogl-shaderc-mali", "--features", FEATURES, "--lib", "--no-run",
           "--message-format=json"]
    r = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if r.returncode != 0:
        raise SystemExit("snir_deqp: the lib tests do not build")
    exe = [json.loads(l).get("executable") for l in r.stdout.splitlines() if l.startswith("{")]
    exe = [e for e in exe if e]
    if len(exe) != 1:
        raise SystemExit("snir_deqp: %d test executables, one expected" % len(exe))
    return exe[0]


def build_disasm(tmp):
    """Mesa's Valhall disassembler (tools/mali/va_disasm_ref.sh's build), in
    tmp; its path."""
    va = os.path.join(ROOT, "third_party", "mesa-26.2.1", "src", "panfrost", "compiler", "bifrost", "valhall")
    src = os.path.join(tmp, "valhall_disasm.c")
    r = subprocess.run([sys.executable, os.path.join(va, "disasm.py"), "--xml", os.path.join(va, "ISA.xml")],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"))
    if r.returncode != 0:
        raise SystemExit("snir_deqp: --dump-words: disasm.py failed: " + r.stderr[-500:])
    with open(src, "w", encoding="utf-8") as f:
        f.write(r.stdout)
    exe = os.path.join(tmp, "va_disasm_ref")
    r = subprocess.run(["cc", "-std=gnu11", "-O1", "-I" + va, "-o", exe, src,
                        os.path.join(ROOT, "tools", "mali", "va_disasm_ref.c")],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if r.returncode != 0:
        raise SystemExit("snir_deqp: --dump-words: the disassembler does not build: " + r.stderr[-500:])
    return exe


def disassemble(exe, words):
    """Mesa's text of each 64-bit word (hex strings), one line each."""
    lines = []
    for w in words:
        b = bytes.fromhex(w)[::-1]
        lines.append(" ".join("%02x" % x for x in b) + "    \n")
    r = subprocess.run([exe], input="".join(lines), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if r.returncode != 0:
        raise SystemExit("snir_deqp: --dump-words: the disassembler failed: " + r.stderr[-300:])
    return [l[27:].strip() for l in r.stdout.splitlines()]


def dump_disassembly(dump, tmp):
    """Next to each <p>.<region>.ours.words and .ref.words of dump: the two
    disassemblies and the first differing instruction. The names written."""
    exe = build_disasm(tmp)
    done = []
    for n in sorted(os.listdir(dump)):
        if not n.endswith(".ours.words"):
            continue
        base = n[:-len(".ours.words")]
        side = {}
        for k in ("ours", "ref"):
            with open(os.path.join(dump, "%s.%s.words" % (base, k)), encoding="utf-8") as f:
                side[k] = [l.strip() for l in f if l.strip()]
        text = {k: disassemble(exe, side[k]) for k in side}
        for k in text:
            with open(os.path.join(dump, "%s.%s.txt" % (base, k)), "w", encoding="utf-8") as f:
                f.write("".join("%3d  %s  %s\n" % (i, side[k][i], t) for i, t in enumerate(text[k])))
        first = next((i for i in range(min(len(side["ours"]), len(side["ref"]))) if side["ours"][i] != side["ref"][i]),
                     min(len(side["ours"]), len(side["ref"])))
        with open(os.path.join(dump, base + ".first-diff.txt"), "w", encoding="utf-8") as f:
            f.write("first differing instruction: %d (%d ours, %d reference)\n" % (first, len(side["ours"]), len(side["ref"])))
            for k, label in (("ours", "ours"), ("ref", "reference")):
                at = text[k][first] if first < len(text[k]) else "(none: the program ends)"
                f.write("%-10s %s\n" % (label + ":", at))
        done.append(base)
    return done


def measure(exe, corpus, cache, jobs, tmp, dump=None):
    """{key: [old, vs fields..., fs fields...]} of the test over every
    program, in `jobs` processes at once. A process that dies leaves the
    rest of its share: the program after its last line is an error, the rest
    run again."""
    def ref(key):
        p = os.path.join(cache, key + ".expect.json") if cache else ""
        return p if p and os.path.exists(p) else "-"

    results = {}
    pending = sorted(corpus.paths)
    rnd = 0
    while pending:
        shares = [pending[k::jobs] for k in range(jobs) if pending[k::jobs]]

        def run(k, share):
            lst = os.path.join(tmp, "list.%d.%d" % (rnd, k))
            with open(lst, "w", encoding="utf-8") as f:
                for key in share:
                    v, fr = corpus.paths[key]
                    f.write("%s\t%s\t%s\t%s\n" % (key, v, fr, ref(key)))
            env = dict(os.environ, SNIR_DEQP_LIST=lst)
            if dump:
                env["SNIR_DEQP_DUMP"] = dump
            r = subprocess.run([exe, TEST, "--exact", "--nocapture", "--test-threads", "1"], cwd=ROOT, env=env,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, errors="replace")
            return share, r

        with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
            done = list(ex.map(lambda x: run(*x), enumerate(shares)))
        pending = []
        for share, r in done:
            for line in r.stdout.splitlines():
                # the harness writes `test <name> ... ` before the first line
                f = line[max(line.find("SNIRDEQP\t"), 0):].split("\t")
                if f[0] == "SNIRDEQP" and len(f) == 3 + 2 * len(STEPS):
                    results[f[1]] = f[2:]
            left = [k for k in share if k not in results]
            if left:
                tail = " / ".join(r.stderr.splitlines()[-2:])[:200]
                dead = "error|the process died in this program (exit %d): %s" % (r.returncode, tail)
                results[left[0]] = ["error|-|-|-"] + [dead] + ["-"] * (2 * len(STEPS) - 1)
                pending += left[1:]
            elif r.returncode != 0:
                raise SystemExit("snir_deqp: the test exit %d:\n%s" % (r.returncode, r.stderr[-2000:]))
        rnd += 1
    return results


# ---- verdicts -------------------------------------------------------------------

def old_verdict(old):
    """compiles | rejected (the front end refuses a stage as invalid GLSL:
    -EINVAL at a compile) | refused | error, and the text."""
    if old == "compiles":
        return "compiles", ""
    word, step, rc, text = (old.split("|", 3) + ["", "", ""])[:4]
    if word != "refused":
        return "error", text
    if step in ("vs", "fs") and rc == str(EINVAL):
        return "rejected", "%s: %s" % (step, text)
    return "refused", "%s: %s" % (step, text)


def stage_reasons(fields):
    """The new path's verdict of a stage: 'equal', 'nomesa' or 'differ',
    else 'refused'; and the reasons it does not give Mesa's words (classes,
    for the case table), with the first refusing text."""
    s = dict(zip(STEPS, fields))
    owns, blockers = s["owns"], s["blockers"]
    for step in ("owns", "xlate"):
        if s[step].startswith("refused|") and ALIAS_TEXT in s[step]:
            return "harness", [HARNESS_REASON], s[step].split("|", 1)[1]
    if owns.startswith("error|"):
        return "error", ["the measure's process died"], owns.split("|", 1)[1]
    if owns.startswith("refused|"):
        text = owns.split("|", 1)[1]
        if text.startswith("a panic"):
            return "refused", ["panic"], text
        if text == "the front end refuses the stage":
            return "refused", ["front end (new path)"], text
        classes = blockers.split(" + ") if blockers != "-" else ["scope::owns, no blocker class: " + text]
        return "refused", classes, text
    if s["xlate"].startswith("refused|"):
        return "refused", ["translation (from_ir)"], s["xlate"].split("|", 1)[1]
    if s["nir"].startswith("refused|"):
        text = s["nir"].split("|", 1)[1]
        alone = text.endswith("(the other stage does not translate)")
        return "refused", ["pass pipeline" + (", other stage not translated" if alone else "")], text
    if s["select"].startswith("refused|"):
        return "refused", ["selection"], s["select"].split("|", 1)[1]
    w = s["words"]
    if w == "equal":
        return "equal", [], ""
    if w == "nomesa":
        return "nomesa", ["no Mesa words"], ""
    if w.startswith("differ|"):
        return "differ", ["words differ from Mesa"], w.split("|", 1)[1]
    text = w.split("|", 1)[-1]
    return "refused", ["Mesa's words: " + text], text


# The lib test translates without attribute bindings (NO_BINDS), so two
# attributes the program leaves to the linker's order read as bound to one
# location and the translation refuses them. dEQP binds them (glBindAttribLocation
# or the linker's own order); the refusal is the measure's, not a missing
# lowering. Such a stage is `harness`, listed apart and never ranked.
ALIAS_TEXT = "an attribute aliased with another"
HARNESS_REASON = "harness: attributes unbound (NO_BINDS), not a refusal site"
OTHER_NOT_TRANSLATED = "other stage not translated"

# dEQP-GLES2's builtin_variable.max_* programs: dEQP writes the limit it
# reads with glGetIntegerv into the source (`gl_MaxDrawBuffers == (<limit> +
# int(floor(v * 4.0) + 0.05))`), so each driver gets its own program. The
# harvest's literal is the harvesting driver's (V3D's), while each compiler
# folds the built-in to its own limit: the pair here is no program dEQP
# writes for either. tests/mali_snir_builtinconst.rs compares the programs
# dEQP writes for each driver.
LIMIT_PROGRAM = re.compile(r"\bgl_Max\w+\s*==\s*\(\s*\d+\s*\+")
LIMIT_REASON = "each driver's own program (a built-in limit's literal; tests/mali_snir_builtinconst.rs)"


def limit_program(paths):
    """True when a stage's source compares a gl_Max* built-in with the
    literal dEQP wrote for the harvesting driver."""
    for p in paths:
        try:
            if LIMIT_PROGRAM.search(read(p)):
                return True
        except OSError:
            pass
    return False


def program_rows(corpus, results, cache):
    rows = {}
    n = len(STEPS)
    negative = negative_programs(corpus)
    for key in sorted(corpus.paths):
        r = results[key]
        old, old_text = old_verdict(r[0])
        st = [stage_reasons(r[1:1 + n]), stage_reasons(r[1 + n:1 + 2 * n])]
        verdicts = [v for v, _, _ in st]
        if "harness" in verdicts:
            # the other stage, stopped only because this one did not translate
            st = [(v, cs, t) if not (v == "refused" and cs == ["pass pipeline, " + OTHER_NOT_TRANSLATED])
                  else ("harness", [HARNESS_REASON], t) for v, cs, t in st]
            verdicts = [v for v, _, _ in st]
        if verdicts == ["equal", "equal"]:
            new = "equal"
        elif "differ" in verdicts:
            new = "differ"
        elif "error" in verdicts:
            new = "error"
        elif "refused" in verdicts:
            new = "refused"
        elif "harness" in verdicts:
            new = "harness"
        else:
            new = "nomesa"
        if key in negative:
            # dEQP expects the program to fail: its refusal is the right answer
            new = "negative"
            st = [(v, cs, t) if v in ("equal", "nomesa") else ("negative", [NEGATIVE_REASON], t)
                  for v, cs, t in st]
        if new == "differ" and limit_program(corpus.paths[key]):
            new = "limit"
            st = [(v, cs, t) if v != "differ" else ("limit", [LIMIT_REASON], t) for v, cs, t in st]
        noref = ""
        if cache and os.path.exists(os.path.join(cache, key + ".noref")):
            noref = read(os.path.join(cache, key + ".noref")).strip()
        rows[key] = dict(old=old, old_text=old_text, new=new, stages=st, raw=r, noref=noref,
                         reasons=sorted(set(c for _, cs, _ in st for c in cs)))
    return rows


def case_rows(corpus, rows, mustpass):
    out = collections.OrderedDict()
    for case in mustpass:
        keys = corpus.cases.get(case)
        if case in corpus.negative:
            out[case] = ("n", [])
            continue
        if not keys:
            out[case] = ("iv", [])
            continue
        refused = [k for k in dict.fromkeys(keys) if rows[k]["old"] in ("refused", "error")]
        if not refused:
            out[case] = ("i", [])
            continue
        left = [k for k in refused if rows[k]["new"] != "equal"]
        if not left:
            out[case] = ("ii", [])
        else:
            out[case] = ("iii", sorted(set(c for k in left for c in rows[k]["reasons"])))
    return out


# ---- the tables -------------------------------------------------------------------

def blocker_table(cases):
    alone, among = collections.Counter(), collections.Counter()
    for cls, reasons in cases:
        if cls != "iii":
            continue
        for r in reasons:
            if r == HARNESS_REASON:
                continue
            among[r] += 1
        if len(reasons) == 1 and reasons[0] != HARNESS_REASON:
            alone[reasons[0]] += 1
    lines = ["| Class | only reason | one of the reasons |", "|---|--:|--:|"]
    for r, n in sorted(among.items(), key=lambda x: (-x[1], x[0])):
        lines.append("| %s | %d | %d |" % (r, alone[r], n))
    nh = sum(1 for cls, reasons in cases if cls == "iii" and HARNESS_REASON in reasons)
    if nh:
        lines += ["", "Left out of the ranking: %d cases with a stage the measure could not translate (%s)." % (nh, HARNESS_REASON)]
    return lines


def split_table(title, cases):
    c = collections.Counter(cls for cls, _ in cases)
    names = {"i": "(i) compiles on the old path (no refusal; a negative case's front-end rejection is none)", "ii": "(ii) refused today, every refused program Mesa's words on the new path",
             "iii": "(iii) refused today, still refused or not Mesa's on the new path", "iv": "(iv) no program data",
             "n": "(n) dEQP expects a compile or link failure (negative case), listed apart, not ranked"}
    lines = ["%s: %d cases" % (title, len(cases)), "", "| | cases |", "|---|--:|"]
    lines += ["| %s | %d |" % (names[k], c[k]) for k in CLASSES]
    return lines


def norm(text):
    return re.sub(r"\d+", "N", text)


def summarise(corpus, rows, cases, status, cache, out, seconds, no_mesa=False):
    md = ["# The new compile path on the dEQP-GLES2 programs (HOST-ONLY)", ""]
    md += ["- " + n for n in corpus.notes]
    if not corpus.complete_map:
        md.append("- the case map is the harvest's index.tsv (one case per program): the case tables are PARTIAL")
    if no_mesa:
        md.append("- RUN WITHOUT MESA REFERENCES (--no-mesa): nothing is compared with Mesa")
    md.append("- Mesa words: %s" % (cache or "none (every selected program is nomesa)"))
    md.append("- measure time: %.0f s" % seconds)
    md += ["", "## Programs", ""]
    old = collections.Counter(r["old"] for r in rows.values())
    new = collections.Counter(r["new"] for r in rows.values())
    md += ["%d programs. Old path: %s. New path: %s." % (
        len(rows), ", ".join("%s %d" % kv for kv in sorted(old.items())),
        ", ".join("%s %d" % kv for kv in sorted(new.items())))]
    both = collections.Counter((r["old"], r["new"]) for r in rows.values())
    md += ["", "| old \\ new | " + " | ".join(sorted(new)) + " |", "|---|" + "--:|" * len(new)]
    for o in sorted(old):
        md.append("| %s | %s |" % (o, " | ".join(str(both[(o, n)]) for n in sorted(new))))
    # per stage, the step each stage stops at
    md += ["", "Per stage, where the new path stops:", "", "| step | vertex | fragment |", "|---|--:|--:|"]
    steps = collections.Counter()
    texts = collections.Counter()
    for r in rows.values():
        if r["old"] == "rejected" or r["new"] in ("harness", "negative"):
            continue
        for k in range(2):
            raw = r["raw"][1 + k * len(STEPS):1 + (k + 1) * len(STEPS)]
            s = dict(zip(STEPS, raw))
            at = next((x for x in ("owns", "xlate", "nir", "select") if s[x].startswith("refused|")), None)
            if at:
                texts[(at, ("vs", "fs")[k], s[at].split("|", 1)[1])] += 1
            at = at or {"equal": "words equal", "nomesa": "words, no Mesa words"}.get(s["words"]) or (
                "words differ" if s["words"].startswith("differ|") else "words not compared")
            steps[(at, k)] += 1
    for at in sorted(set(a for a, _ in steps)):
        md.append("| %s | %d | %d |" % (at, steps[(at, 0)], steps[(at, 1)]))
    md += ["", "(programs the front end rejects as invalid GLSL, and the harness and negative ones listed apart below, left out)", "",
           "The refusal texts of the steps after owns, and owns' first texts (stages):", "",
           "| step | stage | stages | text |", "|---|---|--:|---|"]
    for at in ("xlate", "nir", "select", "owns"):
        ranked = sorted(((n, st, t) for (a, st, t), n in texts.items() if a == at), key=lambda x: (-x[0], x[1], x[2]))
        md += ["| %s | %s | %d | %s |" % (at, st, n, t) for n, st, t in ranked[:12]]
    # the cases
    md += ["", "## Cases", ""]
    all_cases = list(cases.values())
    md += split_table("The must-pass list", all_cases)
    if status:
        failing = [cases[c] for c in cases if status.get(c, "Pass") != "Pass" and c in status]
        md += [""] + split_table("The cases not passing on the board (the slices' results.tsv)", failing)
        missing = sum(1 for c in cases if c not in status)
        if missing:
            md.append("(%d must-pass cases are in no slice)" % missing)
    md += ["", "Class (iii): what keeps the cases out, over the old-refused programs of each case that do not give "
           "Mesa's words (a case counts under every reason of any such program):", ""]
    md += blocker_table(all_cases)
    if status:
        md += ["", "The same, the cases not passing on the board:", ""]
        md += blocker_table([cases[c] for c in cases if c in status and status[c] != "Pass"])
    # differ
    differ = [(k, r) for k, r in rows.items() if r["new"] == "differ"]
    uses = collections.Counter(k for ks in corpus.cases.values() for k in dict.fromkeys(ks))
    first = {}
    for case, ks in corpus.cases.items():
        for k in ks:
            first.setdefault(k, case)
    md += ["", "## Programs whose new-path words differ from Mesa's (%d)" % len(differ), ""]
    kinds = collections.Counter()
    for k, r in differ:
        for s, (v, _, text) in zip(("vs", "fs"), r["stages"]):
            if v == "differ":
                kinds[(s, norm(text))] += 1
    md += ["| stage | first difference | programs |", "|---|---|--:|"]
    md += ["| %s | %s | %d |" % (s, t, n) for (s, t), n in sorted(kinds.items(), key=lambda x: (-x[1], x[0]))]
    md += ["", "| program | old | stage | difference | cases | a case |", "|---|---|---|---|--:|---|"]
    for k, r in sorted(differ, key=lambda x: (-uses[x[0]], x[0])):
        for s, (v, _, text) in zip(("vs", "fs"), r["stages"]):
            if v == "differ":
                md.append("| %s | %s | %s | %s | %d | %s |" % (k, r["old"], s, text, uses[k], first.get(k, "-")))
    limit = sorted(k for k, r in rows.items() if r["new"] == "limit")
    negative = sorted(k for k, r in rows.items() if r["new"] == "negative")
    md += ["", "## Programs dEQP expects to fail compiling or linking (%d)" % len(negative), "",
           "Not refusal sites: " + NEGATIVE_REASON + ".", ""]
    md += ["- %s %s" % (k, first.get(k, "-")) for k in negative]
    harness = sorted(k for k, r in rows.items() if r["new"] == "harness")
    md += ["", "## Programs the measure could not translate: attributes unbound (%d)" % len(harness), "",
           "Not refusal sites: " + HARNESS_REASON + ".", ""]
    md += ["- %s %s" % (k, first.get(k, "-")) for k in harness]
    md += ["", "## Programs of a built-in limit, words not Mesa's (%d)" % len(limit), "",
           "Not counted as differing: " + LIMIT_REASON + ".", ""]
    md += ["- %s %s" % (k, first.get(k, "-")) for k in limit]
    # missing
    nomesa = [k for k, r in rows.items() if not (cache and os.path.exists(os.path.join(cache, k + ".expect.json")))]
    rejected = sum(1 for k in nomesa if rows[k]["old"] == "rejected")
    md += ["", "## Missing", "", "%d programs without Mesa words; %d of them our front end rejects as invalid "
           "GLSL (negative cases); the others' reasons:" % (len(nomesa), rejected), ""]
    whynot = collections.Counter(rows[k]["noref"] or "not drawn" for k in nomesa if rows[k]["old"] != "rejected")
    md += ["- %d: %s" % (n, w) for w, n in sorted(whynot.items(), key=lambda x: (-x[1], x[0]))]
    ncases = sum(1 for cls, _ in all_cases if cls == "iv")
    md += ["", "%d must-pass cases without program data (class iv)." % ncases]
    text = "\n".join(md) + "\n"
    with open(os.path.join(out, "summary.md"), "w", encoding="utf-8") as f:
        f.write(text)
    return text


DEPS_ENV = os.path.join(ROOT, "tools", "cts", "deps-env.sh")
BUILD_CMD = "tools/cts/deps-env.sh --build SNIR_DEQP_MESA"


def resolve(arg, name):
    """A dependency's path: the argument, then $name, then the line
    `name=path` of deps-env.sh --present (None when the tree is absent)."""
    if arg:
        return arg
    if os.environ.get(name):
        return os.environ[name]
    try:
        r = subprocess.run(["bash", DEPS_ENV, "--present"], cwd=ROOT, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, text=True)
    except OSError:
        return None
    if r.returncode != 0:
        return None
    for l in (r.stdout or "").splitlines():
        k, _, v = l.partition("=")
        if k.strip() == name and v.strip():
            return v.strip()
    return None


def usable_cache(d):
    """A finished cache (corpus_diff.py's ref stage writes `complete`) or
    a hand-filled one with at least one reference."""
    if not d or not os.path.isdir(d):
        return False
    if os.path.exists(os.path.join(d, "complete")):
        return True
    return any(n.endswith(".expect.json") for n in os.listdir(d))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("out", nargs="?")
    ap.add_argument("--programs")
    ap.add_argument("--deqp-run")
    ap.add_argument("--mesa-cache")
    ap.add_argument("--no-mesa", action="store_true", help="run without Mesa references (every program is nomesa)")
    ap.add_argument("--slice", action="append", default=[])
    ap.add_argument("--mustpass", default=os.path.join(ROOT, "tools", "cts", "gles2-mustpass.txt"))
    ap.add_argument("--cases-tsv", metavar="DIR|FILE", action="append", default=[],
                    help="case list from a board slice directory or cases.tsv (not-pass rows only)")
    ap.add_argument("--all-rows", action="store_true", help="with --cases-tsv: every row, passes too")
    ap.add_argument("--list", action="store_true", help="with --cases-tsv: print the case names and exit")
    ap.add_argument("--deqp-tests", metavar="DIR",
                    help="the dEQP-GLES2 data/gles2/shaders directory (*.test), for the cases that expect a compile or link failure")
    ap.add_argument("--dump-words", metavar="DIR",
                    help="for each program whose words differ from Mesa's: both words and disassemblies, and the first differing instruction")
    ap.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) - 1))
    a = ap.parse_args(argv)
    if a.no_mesa and a.mesa_cache:
        ap.error("--no-mesa and --mesa-cache exclude each other")
    if a.dump_words and a.no_mesa:
        ap.error("--dump-words needs Mesa's references")
    if (a.all_rows or a.list) and not a.cases_tsv:
        ap.error("--all-rows and --list need --cases-tsv")
    if not a.out and not a.list:
        ap.error("the following arguments are required: out")
    given = None
    if a.cases_tsv:
        given = [(c, st) for c, st in slices_rows(a.cases_tsv) if a.all_rows or st != "Pass"]
        if a.list:
            for c, _ in given:
                print(c)
            return 0
    a.programs = resolve(a.programs, "DEQP_ES2_PROGRAMS")
    if not a.programs and not a.deqp_run:
        ap.error("no programs: --programs, DEQP_ES2_PROGRAMS, deps-env.sh or --deqp-run")
    cache = None
    if not a.no_mesa:
        cache = resolve(a.mesa_cache, "SNIR_DEQP_MESA")
        if not usable_cache(cache):
            sys.stderr.write("snir_deqp: no usable Mesa reference cache (%s).\nBuild it with: %s\n"
                             "or pass --no-mesa to run without references.\n"
                             % (cache or "SNIR_DEQP_MESA not found", BUILD_CMD))
            return 2
        cache = os.path.abspath(cache)
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    corpus = Corpus()
    if a.deqp_run:
        corpus.host_run(a.deqp_run)
    if a.programs:
        corpus.harvest(a.programs)
    if given is not None:
        mustpass = [c for c, _ in given]
    else:
        with open(a.mustpass, encoding="utf-8") as f:
            mustpass = [l.strip() for l in f if l.strip()]
    tests = find_tests_dir(a.deqp_tests)
    if tests:
        corpus.negative = negative_cases(tests)
        corpus.notes.append("negative cases (expect compile_fail/link_fail) from %s: %d" % (tests, len(corpus.negative)))
    else:
        corpus.notes.append("NO dEQP .test files (--deqp-tests, DEQP_GLES2_TEST_DIR): negative cases are not told apart")
    status = board_status(a.slice)
    if given is None:
        # a slice with cases.tsv only: its not-pass cases are the case list, as --cases-tsv does
        only = [d for d in a.slice if not os.path.exists(os.path.join(d, "results.tsv"))]
        if only:
            given = [(c, st) for c, st in slices_rows(only) if st != "Pass"]
            mustpass = [c for c, _ in given]
    if given is not None:
        status.update(dict(given))
    exe = test_binary()
    t0 = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="snir_deqp.", dir=out) as tmp:
        dump = os.path.abspath(a.dump_words) if a.dump_words else None
        if dump:
            os.makedirs(dump, exist_ok=True)
        results = measure(exe, corpus, cache, a.jobs, tmp, dump)
        if dump:
            dump_disassembly(dump, tmp)
    seconds = time.monotonic() - t0
    rows = program_rows(corpus, results, cache)
    cases = case_rows(corpus, rows, mustpass)
    with open(os.path.join(out, "programs.tsv"), "w", encoding="utf-8") as f:
        f.write("program\told\told_text\tnew\treasons\tvs_" + "\tvs_".join(STEPS) + "\tfs_" + "\tfs_".join(STEPS) + "\n")
        for k, r in rows.items():
            f.write("\t".join([k, r["old"], r["old_text"], r["new"], " + ".join(r["reasons"]) or "-"] + r["raw"][1:])
                    + "\n")
    with open(os.path.join(out, "cases.tsv"), "w", encoding="utf-8") as f:
        f.write("case\tclass\tboard\treasons\n")
        for c, (cls, reasons) in cases.items():
            f.write("%s\t%s\t%s\t%s\n" % (c, cls, status.get(c, "-"), " + ".join(reasons) or "-"))
    sys.stdout.write(summarise(corpus, rows, cases, status, cache, out, seconds, a.no_mesa))


if __name__ == "__main__":
    sys.exit(main())
