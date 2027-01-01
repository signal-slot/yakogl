#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tests of g310_check.py that need no Mesa build.

    python3 tools/mali/test_g310_check.py

The option-set selection, the summary and diff-ref parsing, and the choice of
references are checked with stand-in extracts; no shim is drawn. What a failed
tool does is checked with stand-in pan_shc and glslangValidator scripts and a
stand-in draw.
"""
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import g310_check as g  # noqa: E402


def ref(words="aa", fau="bb", trace="x.trace"):
    return {"trace": trace, "secondary_offset": 8,
            "regions": {"fs.fragment": {"va": "0x1", "words": [words], "fau": [fau],
                                        "work_reg_count": 4, "preload": "0x0"}}}


class PickOptionSet(unittest.TestCase):
    def pick(self, results, committed):
        calls = []

        def extract_for(opts):
            calls.append(opts)
            return results.get(tuple(opts))
        return g.pick_option_set(extract_for, committed), calls

    def test_first_match_wins_and_stops(self):
        want = ref()
        got, calls = self.pick({("--uniform-values",): ref(trace="other")}, want)
        self.assertEqual(got, ["--uniform-values"])
        self.assertEqual(calls, [["--uniform-values"]])

    def test_later_set(self):
        want = ref()
        res = {("--uniform-values",): ref(words="zz"), (): ref(),
               ("--prim", "points"): ref()}
        got, calls = self.pick(res, want)
        self.assertEqual(got, [])
        self.assertEqual(len(calls), 2)

    def test_points_sets_tried_in_order(self):
        res = {("--prim", "points", "--uniform-values"): ref()}
        got, _ = self.pick(res, ref())
        self.assertEqual(got, ["--prim", "points", "--uniform-values"])

    def test_failed_draw_is_skipped_not_fatal(self):
        got, calls = self.pick({(): ref()}, ref())
        self.assertEqual(got, [])
        self.assertEqual(len(calls), 2)

    def test_none_matches(self):
        got, calls = self.pick({}, ref())
        self.assertIsNone(got)
        self.assertEqual(calls, g.OPTION_SETS)


class Diff(unittest.TestCase):
    def test_identical_ignores_trace(self):
        self.assertEqual(g.diff_fields(ref(trace="a"), ref(trace="b")), [])

    def test_fields_named(self):
        self.assertEqual(g.diff_fields(ref(), ref(words="cc", fau="dd")),
                         ["fs.fragment.words", "fs.fragment.fau"])

    def test_region_and_secondary(self):
        a, b = ref(), ref()
        b["regions"]["vs.position"] = a["regions"]["fs.fragment"]
        b["secondary_offset"] = 16
        self.assertEqual(g.diff_fields(a, b), ["vs.position(region)", "secondary_offset"])


class Parsing(unittest.TestCase):
    def test_diffref(self):
        text = "fs.fragment vs 0x1: byte-equal\npan_ref_diff: 2 region(s) compared, 1 differ or missing\n"
        self.assertEqual(g.parse_diffref(text), (2, 1))
        self.assertIsNone(g.parse_diffref("nothing"))

    def test_summary_round_trip(self):
        results = {"a": ("IDENTICAL", ""), "b": ("IDENTICAL", ""), "c": ("DIFFERS", "x"),
                   "d": ("NO-OPTION-SET", "no pair")}
        line = g.format_summary(results)
        self.assertEqual(line, "2 identical, 1 differ, 1 skipped")
        self.assertEqual(g.parse_summary("noise\n" + line + "\n"), (2, 1, 1))
        self.assertIsNone(g.parse_summary("2 identical, 1 differ"))

    def test_lines(self):
        self.assertEqual(g.format_line("n", "IDENTICAL", "--uniform-values"), "IDENTICAL n")
        self.assertEqual(g.format_line("n", "DIFFERS", "a b"), "DIFFERS n a b")
        self.assertEqual(g.format_line("n", "NO-OPTION-SET", ""), "NO-OPTION-SET n")


class PanShcTools(unittest.TestCase):
    """A whole run over one pan_shc reference with stand-in tools."""

    NAME = "deqp_rest2_fau_light10omni"
    # a run of pan_shc that works and reproduces no reference
    EMPTY = ("pan_shc: build stub\n"
             '{"vs": {"draw_position_region": "position", "code": [], "fau": {"words": []},'
             ' "regions": []}, "fs": {"code": [], "fau": {"words": []}, "regions": []}}')

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        lib = os.path.join(self.tmp, "inst", "lib64")
        os.makedirs(lib)
        open(os.path.join(lib, "libpanfrost_noop_drm_shim.so"), "w").close()
        self.glslang = self.script("glslang", 'while [ $# -gt 0 ]; do [ "$1" = -o ] && : > "$2"; shift; done')

    def script(self, name, body):
        path = os.path.join(self.tmp, name)
        with open(path, "w") as f:
            f.write("#!/bin/sh\n" + body + "\n")
        os.chmod(path, 0o755)
        return path

    def run_check(self, pan_shc, glslang, *args):
        env = dict(os.environ, PAN_SHC=pan_shc, GLSLANG=glslang)
        return subprocess.run([sys.executable, "-I", os.path.join(HERE, "g310_check.py"),
                               "--build-dir", self.tmp] + list(args),
                              capture_output=True, text=True, env=env)

    def test_pan_shc_error_fails_the_run(self):
        pan_shc = self.script("pan_shc", "echo 'pan_shc: VS compile made no binary' >&2; exit 1")
        r = self.run_check(pan_shc, self.glslang, self.NAME)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("ERROR " + self.NAME, r.stdout)
        self.assertIn("command: env PAN_SHC=" + pan_shc, r.stdout)
        self.assertIn("glsl2pan.py", r.stdout)
        self.assertIn("pan_shc: VS compile made no binary", r.stdout)
        self.assertNotIn("NO-OPTION-SET", r.stdout)

    def test_pan_shc_unreadable_output_fails_the_run(self):
        r = self.run_check(self.script("pan_shc", "echo nothing"), self.glslang, self.NAME)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("ERROR " + self.NAME, r.stdout)

    def test_true_no_option_set_is_a_skip(self):
        pan_shc = self.script("pan_shc", "cat <<'EOF'\n%s\nEOF" % self.EMPTY)
        r = self.run_check(pan_shc, self.glslang, self.NAME)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("NO-OPTION-SET " + self.NAME, r.stdout)
        self.assertIn("0 identical, 0 differ, 1 skipped", r.stdout)

    def test_missing_glslang(self):
        pan_shc = self.script("pan_shc", "exit 0")
        gone = os.path.join(self.tmp, "no-glslangValidator")
        for args in (["--probe"], [self.NAME]):
            r = self.run_check(pan_shc, gone, *args)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("no " + gone, r.stdout + r.stderr)
        self.assertEqual(self.run_check(pan_shc, self.glslang, "--probe").returncode, 0)


class Draw(unittest.TestCase):
    """Which failed draws are a refusal of an option set and which a failure."""

    def draw(self, stdout="", stderr=""):
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "d1")

            def run(cmd, **kw):
                for ext, text in ((".stdout", stdout), (".stderr", stderr)):
                    with open(out + ext, "w") as f:
                        f.write(text)
                return subprocess.CompletedProcess(cmd, 1, "", "drm_shim_ref: the draw failed\n")

            with mock.patch.object(g.subprocess, "run", run):
                return g.draw(tmp, "a.vert", "a.frag", out, "g610", [])

    def test_link_failure_is_a_refusal(self):
        got = self.draw(stderr="gl_ref: link failed: error: too many inputs\nMesa: more\n")
        self.assertIsInstance(got, g.Refused)
        self.assertIn("too many inputs", got)

    def test_gl_error_is_a_refusal(self):
        got = self.draw(stdout="gl_ref: attributes a, framebuffer 64x64, glGetError 0x501\n")
        self.assertIsInstance(got, g.Refused)

    def test_anything_else_is_a_failure(self):
        for stdout, stderr in (("", "Segmentation fault\n"),
                               ("gl_ref: attributes a, glGetError 0x0\n", "abort\n"),
                               ("gl_ref: attributes a, glGetError 0x505\n", "")):
            with self.assertRaises(g.ToolError) as c:
                self.draw(stdout, stderr)
            self.assertIn("drm_shim_ref.sh", str(c.exception))
            self.assertIn("the draw failed", str(c.exception))

    def test_every_set_refused_is_an_error(self):
        ref_path = g.select(["deqp_arith_constexpr_ball_fs_highp"])[0]
        with mock.patch.object(g, "draw", lambda *a: g.Refused("gl_ref: link failed: no")):
            status, detail = g.check_one("work", ref_path, "tmp")
        self.assertEqual(status, "ERROR")
        self.assertIn("link failed: no", detail)


class Select(unittest.TestCase):
    def test_default_is_every_deqp_reference(self):
        refs = g.select([])
        self.assertTrue(refs)
        self.assertTrue(all(os.path.basename(r).startswith("deqp_") for r in refs))

    def test_name_and_glob(self):
        one = g.select(["deqp_arith_constexpr_ball_fs_highp"])
        self.assertEqual([os.path.basename(r) for r in one],
                         ["deqp_arith_constexpr_ball_fs_highp.expect.json"])
        self.assertGreater(len(g.select(["deqp_arith_constexpr_*"])), 1)

    def test_since_keeps_changed_only(self):
        changed = ["tools/mali/testdata/deqp_arith_constexpr_ball_fs_highp.expect.json"]
        one = g.select([], "REV", changed)
        self.assertEqual([os.path.basename(r) for r in one],
                         ["deqp_arith_constexpr_ball_fs_highp.expect.json"])
        self.assertEqual(g.select([], "REV", []), [])

    def test_args(self):
        self.assertEqual(g.parse_args(["--since", "r", "x"]), ("r", None, None, ["x"]))
        self.assertIsNone(g.parse_args(["--since"]))


if __name__ == "__main__":
    unittest.main()
