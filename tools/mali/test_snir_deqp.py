#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/snir_deqp.py: the dEQP measure of the shader NIR path, its
# verdicts and case classes i to iv on synthetic SNIRDEQP lines (no cargo, no
# Mesa). The row judges the exit status; it pins no test count.
# gate-row: row: tools   mali snir_deqp case-class self-test
# gate-row: run: python3 -I tools/mali/test_snir_deqp.py
"""Tests of snir_deqp.py that need no cargo, no board and no Mesa build.

    python3 -I tools/mali/test_snir_deqp.py

Synthetic SNIRDEQP lines (what the lib test prints per program) and a
results.tsv go through the script's own stages: the line parser (measure's
loop, with the test binary replaced), the stage verdicts, the program rows,
the case classes i to iv, and main's cases.tsv. No program, line or count of
the real corpus is used.
"""
import io
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import snir_deqp as s  # noqa: E402


def stage(words="equal", **over):
    """A stage's six fields, every step passing unless overridden."""
    f = dict(owns="ok", blockers="-", xlate="ok", nir="ok", select="ok", words=words)
    f.update(over)
    return [f[k] for k in s.STEPS]


def line(key, old, vs, fs):
    return "SNIRDEQP\t%s\t%s\t%s\n" % (key, old, "\t".join(vs + fs))


REFUSED = "refused|fs|-1|an integer or boolean value"
REJECTED = "refused|fs|%d|invalid GLSL" % s.EINVAL
EQ = stage()


class Verdicts(unittest.TestCase):
    def test_unbound_attribute_alias_is_a_harness_artefact(self):
        alias = "refused|an attribute aliased with another (bound to one location)"
        v, cls, _ = s.stage_reasons(stage(xlate=alias))
        self.assertEqual((v, cls), ("harness", [s.HARNESS_REASON]))
        other = stage(nir="refused|t (the other stage does not translate)")
        corpus = corpus_of({"c": ["k"]})
        raw = {"k": ["compiles"] + list(stage(xlate=alias)) + list(other)}
        row = s.program_rows(corpus, raw, None)["k"]
        self.assertEqual(row["new"], "harness")
        self.assertEqual(s.case_rows(corpus, {"k": dict(row, old="refused")}, ["c"])["c"],
                         ("iii", [s.HARNESS_REASON]))
        self.assertNotIn(s.HARNESS_REASON, "\n".join(s.blocker_table([("iii", [s.HARNESS_REASON])])).split("Left out")[0])

    def test_old(self):
        self.assertEqual(s.old_verdict("compiles"), ("compiles", ""))
        self.assertEqual(s.old_verdict(REFUSED), ("refused", "fs: an integer or boolean value"))
        self.assertEqual(s.old_verdict(REJECTED)[0], "rejected")
        # -EINVAL at a step other than a compile is a refusal
        self.assertEqual(s.old_verdict("refused|link|%d|x" % s.EINVAL)[0], "refused")
        self.assertEqual(s.old_verdict("error|-|-|died"), ("error", "died"))

    def test_stage(self):
        self.assertEqual(s.stage_reasons(EQ), ("equal", [], ""))
        self.assertEqual(s.stage_reasons(stage("nomesa"))[:2], ("nomesa", ["no Mesa words"]))
        self.assertEqual(s.stage_reasons(stage("differ|word 3")),
                         ("differ", ["words differ from Mesa"], "word 3"))
        v, cls, text = s.stage_reasons(stage(owns="refused|an int", blockers="IntValue + Loop"))
        self.assertEqual((v, cls, text), ("refused", ["IntValue", "Loop"], "an int"))
        _, cls, _ = s.stage_reasons(stage(owns="refused|odd"))
        self.assertEqual(cls, ["scope::owns, no blocker class: odd"])
        self.assertEqual(s.stage_reasons(stage(owns="refused|a panic in x"))[1], ["panic"])
        self.assertEqual(s.stage_reasons(stage(xlate="refused|t"))[1], ["translation (from_ir)"])
        self.assertEqual(s.stage_reasons(stage(nir="refused|t (the other stage does not translate)"))[1],
                         ["pass pipeline, other stage not translated"])
        self.assertEqual(s.stage_reasons(stage(select="refused|t"))[1], ["selection"])
        self.assertEqual(s.stage_reasons(stage(owns="error|died"))[0], "error")


def corpus_of(cases):
    c = s.Corpus()
    c.cases.update(cases)
    c.paths.update({k: ("v", "f") for ks in cases.values() for k in ks})
    return c


NEG_TEST = """
case good
    values { output float out0 = 1.0; }
    vertex ""
        ${VERTEX_DECLARATIONS}
        void main() { ${VERTEX_OUTPUT} }
    ""
    fragment ""
        ${FRAGMENT_DECLARATIONS}
        void main() { ${FRAGMENT_OUTPUT} }
    ""
end
case bad_link
    expect link_fail
    values { output float out0 = 1.0; }
    vertex ""
        ${VERTEX_DECLARATIONS}
        void main() { ${VERTEX_OUTPUT} }
    ""
    fragment ""
        ${FRAGMENT_DECLARATIONS}
        void main() { ${FRAGMENT_OUTPUT} }
    ""
end
"""


class Classes(unittest.TestCase):
    def classes(self, spec, cases):
        res = {k: [o] + vs + fs for k, (o, vs, fs) in spec.items()}
        corpus = corpus_of(cases)
        rows = s.program_rows(corpus, res, None)
        return s.case_rows(corpus, rows, list(cases) + ["no.data"])

    def test_i_to_iv(self):
        spec = {
            "a": ("compiles", EQ, EQ),
            "b": (REFUSED, EQ, EQ),
            "c": (REFUSED, stage(owns="refused|x", blockers="IntValue"), EQ),
            "d": (REJECTED, stage(owns="refused|the front end refuses the stage"), EQ),
            "e": (REFUSED, EQ, stage("differ|w")),
            "f": (REFUSED, stage("nomesa"), EQ),
        }
        cases = {"ci": ["a"], "cii": ["a", "b"], "ciii": ["b", "c"], "crej": ["d"],
                 "cdiff": ["e"], "cnomesa": ["f"], "cdup": ["c", "c", "b"]}
        got = s.case_rows(corpus_of(cases), s.program_rows(
            corpus_of(cases), {k: [o] + vs + fs for k, (o, vs, fs) in spec.items()}, None),
            list(cases) + ["nodata"])
        self.assertEqual(got["ci"], ("i", []))
        self.assertEqual(got["cii"], ("ii", []))
        self.assertEqual(got["ciii"], ("iii", ["IntValue"]))
        self.assertEqual(got["crej"], ("i", []))  # a rejected program is no refusal
        self.assertEqual(got["cdiff"], ("iii", ["words differ from Mesa"]))
        self.assertEqual(got["cnomesa"], ("iii", ["no Mesa words"]))
        self.assertEqual(got["cdup"], ("iii", ["IntValue"]))
        self.assertEqual(got["nodata"], ("iv", []))

    def test_expected_failures_are_not_refusal_sites(self):
        spec = {
            "n": (REFUSED, stage(owns="refused|x", blockers="IntValue"), EQ),
            "m": (REFUSED, stage(owns="refused|x", blockers="IntValue"), EQ),
            "p": (REFUSED, EQ, EQ),
        }
        cases = {"neg": ["n", "m"], "pos": ["m"], "neg2": ["p"]}
        corpus = corpus_of(cases)
        corpus.negative = {"neg", "neg2"}
        res = {k: [o] + vs + fs for k, (o, vs, fs) in spec.items()}
        rows = s.program_rows(corpus, res, None)
        self.assertEqual(rows["n"]["new"], "negative")
        self.assertEqual(rows["m"]["new"], "refused")  # a positive case uses it too
        self.assertEqual(rows["p"]["new"], "negative")
        got = s.case_rows(corpus, rows, list(cases))
        self.assertEqual(got["neg"], ("n", []))
        self.assertEqual(got["neg2"], ("n", []))
        self.assertEqual(got["pos"], ("iii", ["IntValue"]))

    def test_negative_cases_from_a_test_file(self):
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "linkage.test"), "w") as f:
                f.write(NEG_TEST)
            got = s.negative_cases(d)
            self.assertEqual(os.path.normpath(s.find_tests_dir(d)), d)
        self.assertIn("dEQP-GLES2.functional.shaders.linkage.bad_link", got)
        self.assertNotIn("dEQP-GLES2.functional.shaders.linkage.good", got)

    def test_a_builtin_limit_program_is_not_a_difference(self):
        with tempfile.TemporaryDirectory() as d:
            src = {}
            for k, body in (("lim", "bool ok = gl_MaxDrawBuffers == (1 + int(floor(v.x * 4.0) + 0.05));\n"),
                            ("other", "bool ok = gl_MaxDrawBuffers == 4;\n")):
                for ext in ("vert", "frag"):
                    path = os.path.join(d, "%s.%s" % (k, ext))
                    with open(path, "w", encoding="utf-8") as f:
                        f.write(body if ext == "frag" else "void main() {}\n")
                src[k] = (os.path.join(d, k + ".vert"), os.path.join(d, k + ".frag"))
            corpus = corpus_of({"c1": ["lim"], "c2": ["other"]})
            corpus.paths.update(src)
            res = {k: ["compiles"] + EQ + stage("differ|w") for k in src}
            rows = s.program_rows(corpus, res, None)
        self.assertEqual(rows["lim"]["new"], "limit")
        self.assertEqual(rows["lim"]["reasons"], [s.LIMIT_REASON])
        self.assertEqual(rows["other"]["new"], "differ")

    def test_error_is_refusal_and_reasons_merge(self):
        spec = {"x": ("error|-|-|died", stage(owns="refused|t", blockers="A"), stage(xlate="refused|t")),
                "y": (REFUSED, stage(nir="refused|t"), EQ)}
        got = self.classes(spec, {"c": ["x", "y"]})
        self.assertEqual(got["c"], ("iii", ["A", "pass pipeline", "translation (from_ir)"]))

    def test_tables(self):
        cases = [("iii", ["A", "B"]), ("iii", ["A"]), ("ii", []), ("iv", [])]
        t = s.blocker_table(cases)
        self.assertIn("| A | 1 | 2 |", t)
        self.assertIn("| B | 0 | 1 |", t)
        sp = s.split_table("T", cases)
        self.assertEqual(sp[0], "T: 4 cases")
        self.assertTrue(any(l.startswith("| (iii)") and l.endswith("| 2 |") for l in sp))


class Files(unittest.TestCase):
    def test_board_status_joins_and_refuses_conflict(self):
        with tempfile.TemporaryDirectory() as d:
            for name, body in (("a", "case\tstatus\nx\tFail\ny\tPass\n"), ("b", "case\tstatus\nx\tFail\nz\n")):
                os.makedirs(os.path.join(d, name))
                with open(os.path.join(d, name, "results.tsv"), "w") as f:
                    f.write(body)
            got = s.board_status([os.path.join(d, "a"), os.path.join(d, "b")])
            self.assertEqual(got, {"x": "Fail", "y": "Pass"})
            with open(os.path.join(d, "b", "results.tsv"), "w") as f:
                f.write("case\tstatus\nx\tPass\n")
            with self.assertRaises(SystemExit) as e:
                s.board_status([os.path.join(d, "a"), os.path.join(d, "b")])
        self.assertIn("x is Fail in", str(e.exception))

    def test_slice_with_cases_tsv_only(self):
        with tempfile.TemporaryDirectory() as d:
            sl = os.path.join(d, "s")
            os.makedirs(sl)
            with open(os.path.join(sl, "cases.tsv"), "w") as f:
                sls = s._slices_module()
                f.write("\n".join(list(sls.LICENCE) + ["# t", sls.CASES_HEADER,
                                                      "x\tFail\t-\t-", "y\tPass\t-\t-"]) + "\n")
            self.assertEqual(s.board_status([sl]), {"x": "Fail", "y": "Pass"})
            self.assertEqual(s.slice_rows(sl), [("x", "Fail"), ("y", "Pass")])

    def test_program_key_and_newline(self):
        self.assertEqual(s.program_key("a", "b"), s.program_key("a\n", "b\n"))
        self.assertEqual(len(s.program_key("a", "b")), 16)

    def test_measure_parses_lines_and_restarts_after_a_death(self):
        corpus = corpus_of({"c": ["k1", "k2", "k3"]})
        calls = []

        def fake_run(cmd, **kw):
            lst = kw["env"]["SNIR_DEQP_LIST"]
            with open(lst, encoding="utf-8") as f:
                keys = [l.split("\t")[0] for l in f]
            calls.append(keys)
            out = ""
            for k in keys:
                if k == "k2" and len(calls) == 1:
                    return subprocess.CompletedProcess(cmd, 101, out, "boom\nlast")
                out += "test x ... " + line(k, "compiles", EQ, EQ)
            return subprocess.CompletedProcess(cmd, 0, out, "")

        with mock.patch.object(s.subprocess, "run", fake_run), tempfile.TemporaryDirectory() as tmp:
            res = s.measure("exe", corpus, None, 1, tmp)
        self.assertEqual(res["k1"][0], "compiles")
        self.assertTrue(res["k2"][0].startswith("error|"))
        self.assertIn("exit 101", res["k2"][1])
        self.assertEqual(res["k3"][0], "compiles")
        self.assertEqual(calls[1], ["k3"])


class Main(unittest.TestCase):
    def test_cases_tsv(self):
        with tempfile.TemporaryDirectory() as d:
            progs = os.path.join(d, "p")
            os.makedirs(os.path.join(progs, "programs"))
            srcs = {"p1": ("v1", "f1"), "p2": ("v2", "f2"), "p3": ("v3", "f3")}
            with open(os.path.join(progs, "index.tsv"), "w") as f:
                f.write("id\tcase\n")
                for pid, case in (("p1", "g.i"), ("p2", "g.ii"), ("p3", "g.iii")):
                    f.write("%s\t%s\n" % (pid, case))
                    for ext, t in zip((".vert", ".frag"), srcs[pid]):
                        with open(os.path.join(progs, "programs", pid + ext), "w") as g:
                            g.write(t + "\n")
            keys = {pid: s.program_key(*(t + "\n" for t in srcs[pid])) for pid in srcs}
            lines = (line(keys["p1"], "compiles", EQ, EQ)
                     + "noise\n"
                     + line(keys["p2"], REFUSED, EQ, EQ)
                     + line(keys["p3"], REFUSED, stage(owns="refused|x", blockers="IntValue"), EQ))
            mp = os.path.join(d, "mustpass.txt")
            with open(mp, "w") as f:
                f.write("g.i\ng.ii\ng.iii\ng.none\n\n")
            sl = os.path.join(d, "slice")
            os.makedirs(sl)
            with open(os.path.join(sl, "results.tsv"), "w") as f:
                f.write("case\tstatus\ng.iii\tFail\ng.i\tPass\n")
            out = os.path.join(d, "out")

            def fake_run(cmd, **kw):
                return subprocess.CompletedProcess(cmd, 0, "test x ... " + lines, "")

            with mock.patch.object(s, "test_binary", lambda: "exe"), \
                    mock.patch.object(s.subprocess, "run", fake_run), \
                    mock.patch("sys.stdout"):
                s.main([out, "--programs", progs, "--mustpass", mp, "--slice", sl, "--jobs", "1", "--no-mesa"])
            with open(os.path.join(out, "cases.tsv")) as f:
                rows = [l.rstrip("\n").split("\t") for l in f]
            self.assertEqual(rows[0], ["case", "class", "board", "reasons"])
            self.assertEqual(rows[1:], [["g.i", "i", "Pass", "-"], ["g.ii", "ii", "-", "-"],
                                        ["g.iii", "iii", "Fail", "IntValue"], ["g.none", "iv", "-", "-"]])
            with open(os.path.join(out, "programs.tsv")) as f:
                self.assertEqual(len(f.readlines()), 4)
            self.assertTrue(os.path.exists(os.path.join(out, "summary.md")))


class MesaCache(unittest.TestCase):
    """The three paths: a cache found, none found (refusal), --no-mesa."""

    def run_main(self, d, extra, env=None):
        progs = os.path.join(d, "p")
        os.makedirs(os.path.join(progs, "programs"), exist_ok=True)
        with open(os.path.join(progs, "index.tsv"), "w") as f:
            f.write("id\tcase\n")
        mp = os.path.join(d, "mp.txt")
        with open(mp, "w") as f:
            f.write("g.x\n")
        out = os.path.join(d, "out")

        def fake_run(cmd, **kw):
            return subprocess.CompletedProcess(cmd, 0, "", "")

        err = io.StringIO()
        with mock.patch.object(s, "test_binary", lambda: "exe"), \
                mock.patch.object(s.subprocess, "run", fake_run), \
                mock.patch.dict(os.environ, env or {}), \
                mock.patch("sys.stdout", io.StringIO()) as so, mock.patch("sys.stderr", err):
            os.environ.pop("SNIR_DEQP_MESA", None) if not env else None
            rc = s.main([out, "--programs", progs, "--mustpass", mp, "--jobs", "1"] + extra)
        return rc, err.getvalue(), so.getvalue()

    def cache(self, d, name="c"):
        c = os.path.join(d, name)
        os.makedirs(c)
        with open(os.path.join(c, "complete"), "w"):
            pass
        return c

    def pick(self, arg, env, deps):
        def fake_run(cmd, **kw):
            return subprocess.CompletedProcess(cmd, 0, deps, "")

        with mock.patch.object(s.subprocess, "run", fake_run), mock.patch.dict(os.environ, env):
            if "SNIR_DEQP_MESA" not in env:
                os.environ.pop("SNIR_DEQP_MESA", None)
            return s.resolve(arg, "SNIR_DEQP_MESA")

    def test_resolution_order(self):
        deps = "OTHER=/x\nSNIR_DEQP_MESA=/from/deps\n"
        self.assertEqual(self.pick("/arg", {"SNIR_DEQP_MESA": "/env"}, deps), "/arg")
        self.assertEqual(self.pick(None, {"SNIR_DEQP_MESA": "/env"}, deps), "/env")
        self.assertEqual(self.pick(None, {}, deps), "/from/deps")
        self.assertIsNone(self.pick(None, {}, "OTHER=/x\n"))

    def test_cache_found_runs(self):
        with tempfile.TemporaryDirectory() as d:
            c = self.cache(d)
            rc, _, so = self.run_main(d, [], env={"SNIR_DEQP_MESA": c})
            self.assertIsNone(rc)
            self.assertIn(c, so)
            self.assertNotIn("WITHOUT MESA", so)

    def test_no_cache_refuses_with_build_command(self):
        with tempfile.TemporaryDirectory() as d:
            with mock.patch.object(s, "resolve", lambda arg, name: arg if name == "SNIR_DEQP_MESA" else "x"):
                rc, err, so = self.run_main(d, [])
            self.assertEqual(rc, 2)
            self.assertIn("--build SNIR_DEQP_MESA", err)
            self.assertEqual(so, "")
            self.assertFalse(os.path.exists(os.path.join(d, "out", "summary.md")))
            os.makedirs(os.path.join(d, "empty"))  # an empty directory is no cache
            rc, err, _ = self.run_main(d, ["--mesa-cache", os.path.join(d, "empty")])
            self.assertEqual(rc, 2)
            self.assertIn("--build SNIR_DEQP_MESA", err)

    def test_no_mesa_runs_and_says_so(self):
        with tempfile.TemporaryDirectory() as d:
            rc, _, so = self.run_main(d, ["--no-mesa"])
            self.assertIsNone(rc)
            self.assertIn("WITHOUT MESA REFERENCES", so)
            with open(os.path.join(d, "out", "summary.md")) as f:
                self.assertIn("WITHOUT MESA REFERENCES", f.read())


class TestBinary(unittest.TestCase):
    def test_cargo_command_line(self):
        seen = []

        def fake_run(cmd, **kw):
            seen.append(cmd)
            out = '{"reason":"compiler-artifact","executable":"/x/exe"}\n'
            return subprocess.CompletedProcess(cmd, 0, out, "")

        with mock.patch.object(s.subprocess, "run", fake_run):
            self.assertEqual(s.test_binary(), "/x/exe")
        cmd = seen[0]
        self.assertEqual(cmd[:2], ["cargo", "test"])
        self.assertEqual(cmd[cmd.index("-p") + 1], "yakogl-shaderc-mali")
        self.assertEqual(cmd[cmd.index("--features") + 1], s.FEATURES)
        self.assertNotIn("--no-default-features", cmd)
        for flag in ("--lib", "--no-run", "--message-format=json"):
            self.assertIn(flag, cmd)


class DumpWords(unittest.TestCase):
    """--dump-words: the two disassemblies and the first differing
    instruction, on two words of the committed board fixture (needs the
    vendored Valhall ISA, python3 with mako and a C compiler)."""

    def test_first_difference(self):
        a, b, c = "0866800412017d7c", "00b2c00000008180", "00b2c10000008382"
        with tempfile.TemporaryDirectory() as d:
            for k, w in (("ours", [a, b]), ("ref", [a, c])):
                with open(os.path.join(d, "p.fs.fragment.%s.words" % k), "w") as f:
                    f.write("".join(x + "\n" for x in w))
            self.assertEqual(s.dump_disassembly(d, d), ["p.fs.fragment"])
            first = open(os.path.join(d, "p.fs.fragment.first-diff.txt")).read()
            self.assertIn("first differing instruction: 1 ", first)
            ours = open(os.path.join(d, "p.fs.fragment.ours.txt")).read().splitlines()
            ref = open(os.path.join(d, "p.fs.fragment.ref.txt")).read().splitlines()
            self.assertIn("LD_ATTR_IMM", ours[0])
            self.assertEqual(ours[0], ref[0])
            self.assertNotEqual(ours[1], ref[1])
            self.assertIn(ours[1].split(None, 2)[2], first)
            self.assertIn(ref[1].split(None, 2)[2], first)


if __name__ == "__main__":
    unittest.main()
