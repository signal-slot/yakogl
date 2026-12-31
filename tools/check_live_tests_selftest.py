#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/check_live_tests.py and of the arguments tools/check.sh
makes from it (live_test_targets): stand-in trees under TMPDIR for the tool,
and `tools/check.sh --live-test-args` on this tree for the gate, neither of
which builds. The proof of the empty targets (--prove, and cargo_test's use of
it) is run on a stand-in package of a few lines with no dependency.
No row names this file: the gate runs it as one of the self-tests
tools/check_selftests.py lists.
"""
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import check_live_tests as live  # noqa: E402
import check_reads  # noqa: E402

fails = 0
checks = 0


def check(label, got, want):
    global fails, checks
    checks += 1
    if got != want:
        fails += 1
        print("FAIL %s: got %r, expected %r" % (label, got, want))


MANIFEST = """[package]
name = "x"
[features]
default = ["osal"]
osal = []
a = []
b = []
both = ["a", "b"]
"""

# file text -> is it empty for the features {a}, for {b}, for {a, b}
CASES = {
    "plain": ("fn f() {}\n", (False, False, False)),
    "feature_a": ('#![cfg(feature = "a")]\nfn f() {}\n', (False, True, False)),
    "not_a": ('#![cfg(not(feature = "a"))]\n', (True, False, True)),
    "all_ab": ('#![cfg(all(feature = "a", feature = "b"))]\n', (True, True, False)),
    "any_ab": ('#![cfg(any(feature = "a", feature = "b"))]\n', (False, False, False)),
    "a_not_b": ('#![cfg(all(feature = "a", not(feature = "b")))]\n', (False, True, True)),
    # comments, a licence header, other inner attributes and a doc comment first
    "after_head": ('// SPDX\n//! doc\n/* a /* nested */ block */\n#![allow(dead_code)]\n\n'
                   '#![cfg(feature = "a")]\nuse x::y;\n', (False, True, False)),
    "multi_line": ('#![cfg(all(\n    feature = "a",\n    not(feature = "b"),\n    target_os = "linux",\n))]\n',
                   (False, True, True)),
    # two attributes: empty when either is false
    "two_attrs": ('#![cfg(feature = "a")]\n#![cfg(feature = "b")]\n', (True, True, False)),
    # the host decides, the tool does not: built unless the features alone say no
    "host_only": ('#![cfg(target_os = "linux")]\n', (False, False, False)),
    "host_and_a": ('#![cfg(all(unix, feature = "a"))]\n', (False, True, False)),
    "host_or_a": ('#![cfg(any(windows, feature = "a"))]\n', (False, False, False)),
    "not_host": ('#![cfg(not(all(feature = "a", debug_assertions)))]\n', (False, False, False)),
    # never seen: an item first, a cfg in a module, in a comment, in a string, a cfg_attr
    "after_item": ('use x::y;\n#![cfg(feature = "b")]\n', (False, False, False)),
    "in_module": ('mod m {\n    #![cfg(feature = "b")]\n}\n', (False, False, False)),
    "in_comment": ('// #![cfg(feature = "b")]\n/* #![cfg(feature = "b")] */\nfn f() {}\n', (False, False, False)),
    "in_string": ('const S: &str = "\n#![cfg(feature = \\"b\\")]\n";\n', (False, False, False)),
    "cfg_attr": ('#![cfg_attr(feature = "b", allow(unused))]\n', (False, False, False)),
    "outer_attr": ('#[cfg(feature = "b")]\nfn f() {}\n', (False, False, False)),
    # not a predicate the tool reads: built
    "garbled": ('#![cfg(feature = )]\n', (False, False, False)),
    "two_preds": ('#![cfg(feature = "b", feature = "b")]\n', (False, False, False)),
    "unclosed": ('#![cfg(feature = "b")\nfn f() {}\n', (False, False, False)),
    "unclosed_comment": ('/* never closed\n#![cfg(feature = "b")]\n', (False, False, False)),
    # a feature that turns others on
    "wants_b": ('#![cfg(feature = "b")]\n', (True, False, False)),
    # the default feature, with and without --no-default-features
    "wants_osal": ('#![cfg(feature = "osal")]\n', (True, True, True)),
}


def tree(tmp, manifest=MANIFEST, extra=()):
    root = tempfile.mkdtemp(dir=tmp)
    os.makedirs(os.path.join(root, "tests", "common"))
    os.makedirs(os.path.join(root, "src"))
    with open(os.path.join(root, "Cargo.toml"), "w") as f:
        f.write(manifest)
    for name, (text, _) in CASES.items():
        with open(os.path.join(root, "tests", name + ".rs"), "w") as f:
            f.write(text)
    # a module of the tests, not a target
    with open(os.path.join(root, "tests", "common", "mod.rs"), "w") as f:
        f.write('#![cfg(feature = "b")]\n')
    for rel in extra:
        os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
        open(os.path.join(root, rel), "w").close()
    return root


def empty_of(root, features, default=False):
    return live.split(root, features, default)[1]


with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR") or None) as tmp:
    root = tree(tmp)
    for col, feats in enumerate(("a", "b", "a,b")):
        got = set(empty_of(root, feats))
        for name, (_, want) in CASES.items():
            check("%s with %s: empty" % (name, feats), name in got, want[col])
    check("the targets are the root files", sorted(live.targets(root)), sorted(CASES))
    live_names, gone = live.split(root, "a", False)
    check("every target is live or empty, once", sorted(live_names + gone), sorted(CASES))
    # `both` turns a and b on
    check("a feature that names others", sorted(empty_of(root, "both")), sorted(empty_of(root, "a,b")))
    # the default features are on unless the row says --no-default-features
    check("wants_osal with the defaults", "wants_osal" in empty_of(root, "a", default=True), False)
    check("wants_osal without them", "wants_osal" in empty_of(root, "a", default=False), True)
    # cannot tell: every target is built
    check("a feature Cargo.toml lacks", empty_of(root, "a,nosuch"), [])
    check("a dependency's feature, no [dependencies]", empty_of(tree(tmp, MANIFEST + 'dep = ["x/y"]\n'), "dep"), [])
    check("`x?/y`, no [dependencies]", empty_of(tree(tmp, MANIFEST + 'dep = ["x?/y"]\n'), "dep"), [])
    # `x/y` on a dependency every build has turns on no feature here: `dep`
    # is `a` and nothing else, whichever way the dependency is written
    for spec in ('x = "1"', 'x = { path = "x" }', 'x = { path = "x", optional = false }'):
        root_dep = tree(tmp, MANIFEST + 'dep = ["a", "x/y"]\n[dependencies]\n' + spec + '\n')
        check("a feature of a dependency that is not optional (%s)" % spec,
              sorted(empty_of(root_dep, "dep")), sorted(empty_of(root, "a")))
    # on an optional one it also turns the dependency on: cannot be told
    check("a feature of an optional dependency",
          empty_of(tree(tmp, MANIFEST + 'dep = ["a", "x/y"]\n[dependencies]\nx = { path = "x", optional = true }\n'),
                   "dep"), [])
    # the same beside `dep:x`, which switches x on by itself: cargo builds the
    # same with or without the `?`, but the tool reads only `x?/y`. Without it
    # every target of the set is built (issue #36049: the root's gpu-mali)
    opt = '[dependencies]\nx = { path = "x", optional = true }\n'
    check("`x/y` without `?` beside `dep:x`",
          empty_of(tree(tmp, MANIFEST + 'dep = ["a", "dep:x", "x/y"]\n' + opt), "dep"), [])
    check("`x?/y` beside `dep:x`",
          sorted(empty_of(tree(tmp, MANIFEST + 'dep = ["a", "dep:x", "x?/y"]\n' + opt), "dep")),
          sorted(empty_of(root, "a")))
    # `x?/y` turns on y in x if the build has x, and never x: `dep` is `a`
    # and nothing else, whether x is optional or not
    for spec in ('x = "1"', 'x = { path = "x", optional = true }'):
        root_dep = tree(tmp, MANIFEST + 'dep = ["a", "x?/y"]\n[dependencies]\n' + spec + '\n')
        check("`x?/y` on a dependency (%s)" % spec, sorted(empty_of(root_dep, "dep")), sorted(empty_of(root, "a")))
    check("`x?/y` on a dependency [dependencies] lacks",
          empty_of(tree(tmp, MANIFEST + 'dep = ["a", "z?/y"]\n[dependencies]\nx = "1"\n'), "dep"), [])
    check("a feature of a dependency [dependencies] lacks",
          empty_of(tree(tmp, MANIFEST + 'dep = ["a", "z/y"]\n[dependencies]\nx = "1"\n'), "dep"), [])
    # the dependency's feature is not this package's feature of that name:
    # `x/b` leaves `b` off
    check("a dependency's feature named as one of this package",
          sorted(empty_of(tree(tmp, MANIFEST + 'xb = ["x/b"]\n[dependencies]\nx = "1"\n'), "xb")),
          sorted(empty_of(root, "")))
    # `dep:x` turns on a dependency and no feature: `dep` is `a` and nothing else
    check("a feature that turns on a dependency",
          sorted(empty_of(tree(tmp, MANIFEST + 'dep = ["a", "dep:x"]\n'), "dep")), sorted(empty_of(root, "a")))
    check("no Cargo.toml", empty_of(tree(tmp, "not toml ["), "a"), [])
    check("a [[test]] table", empty_of(tree(tmp, MANIFEST + '[[test]]\nname = "t"\n'), "a"), [])
    check("a [[bin]] table", empty_of(tree(tmp, MANIFEST + '[[bin]]\nname = "t"\n'), "a"), [])
    check("autotests", empty_of(tree(tmp, MANIFEST.replace('name = "x"', 'name = "x"\nautotests = false')), "a"), [])
    for rel in ("src/main.rs", "src/bin/t.rs", "examples/e.rs", "examples/e/main.rs"):
        check("another target, %s" % rel, empty_of(tree(tmp, extra=[rel]), "a"), [])
    # a target of several modules, tests/<name>/main.rs: a target like the
    # root files, read at its main.rs; its modules are not targets
    dir_root = tree(tmp)
    os.makedirs(os.path.join(dir_root, "tests", "multi"))
    with open(os.path.join(dir_root, "tests", "multi", "main.rs"), "w") as f:
        f.write('//! doc\n#![cfg(feature = "b")]\nmod part;\n')
    with open(os.path.join(dir_root, "tests", "multi", "part.rs"), "w") as f:
        f.write('#![cfg(feature = "a")]\n')
    check("a tests/<name>/main.rs is a target, its module is not", sorted(live.targets(dir_root)),
          sorted(list(CASES) + ["multi"]))
    check("a tests/<name>/main.rs whose cfg is false is empty", "multi" in empty_of(dir_root, "a"), True)
    check("a tests/<name>/main.rs whose cfg is true is live", "multi" in empty_of(dir_root, "b"), False)
    check("the root files beside a tests/<name>/main.rs are still read",
          sorted(t for t in empty_of(dir_root, "a") if t != "multi"), sorted(empty_of(root, "a")))
    # the same name as tests/<name>.rs and tests/<name>/main.rs: cargo
    # refuses it, the tool cannot tell which is the root and builds all
    check("a target both as tests/<name>.rs and tests/<name>/main.rs",
          empty_of(tree(tmp, extra=["tests/plain/main.rs"]), "a"), [])
    # the control: the same tree without them does leave targets out
    check("the control leaves targets out", len(empty_of(root, "a")) > 0, True)

    # a comment inside #![cfg(...)] is refused, naming the file; a "//" in a
    # string, or a comment outside the attribute, is not one
    for label, text in (("line comment", '#![cfg(all(\n    feature = "a", // why\n    feature = "b",\n))]\n'),
                        ("block comment", '#![cfg(feature = "a" /* why */)]\n')):
        bad_root = tree(tmp)
        with open(os.path.join(bad_root, "tests", "zz_comment.rs"), "w") as f:
            f.write(text)
        out = subprocess.run([sys.executable, "-I", os.path.join(HERE, "check_live_tests.py"), "--split", "a"],
                             env=dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=bad_root), capture_output=True, text=True)
        check("%s in a cfg: exit" % label, out.returncode, 2)
        check("%s in a cfg: nothing on stdout" % label, out.stdout, "")
        check("%s in a cfg: names the file and the fix" % label,
              "zz_comment.rs" in out.stderr and "move the comment outside the attribute" in out.stderr, True)
    ok_root = tree(tmp)
    with open(os.path.join(ok_root, "tests", "zz_fine.rs"), "w") as f:
        f.write('// why\n#![cfg(feature = "a")] // after\n// "x" //\n')
    check("a comment outside the cfg is read", "zz_fine" in empty_of(ok_root, "b"), True)

    # the command line
    env = dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=root)
    tool = [sys.executable, "-I", os.path.join(HERE, "check_live_tests.py")]
    out = subprocess.run(tool + ["--split", "--no-default-features", "a"], env=env, capture_output=True, text=True)
    lines = out.stdout.split("\n")
    check("--split: exit", out.returncode, 0)
    check("--split: one line per target", len([x for x in lines if x]), len(CASES))
    check("--split: an empty target", "empty wants_b" in lines, True)
    check("--split: a live target", "live feature_a" in lines, True)
    out = subprocess.run(tool + ["--count", "--no-default-features", "a", "b"], env=env, capture_output=True, text=True)
    check("--count: one line per feature set", out.stdout.count("\n"), 2)
    for bad in ([], ["a"], ["--split"], ["--split", "a", "b"], ["--split", "--count", "a"], ["--nosuch", "a"],
                ["--same", "a,b"], ["--same", "--split", "a"]):
        check("usage error for %r" % bad, subprocess.run(tool + bad, env=env, capture_output=True).returncode, 2)

    # --same: the targets whose code no feature set changes. Each case is a
    # tests/ file and the other files of its tree; True when it is the same.
    SAME_MANIFEST = (MANIFEST + '[dependencies]\ndep-crate = "1"\n'
                     '[dev-dependencies]\nren = { package = "real-name", version = "1" }\n'
                     '[build-dependencies]\nbuild-dep = "1"\n')
    SAME = {
        "plain": ({"tests/t.rs": "fn f() {}\n"}, True),
        "a_feature": ({"tests/t.rs": '#[cfg(feature = "a")]\nfn f() {}\n'}, False),
        "cfg_macro": ({"tests/t.rs": 'fn f() -> bool { cfg!(feature = "a") }\n'}, False),
        "head_cfg_host": ({"tests/t.rs": '#![cfg(unix)]\nfn f() {}\n'}, True),
        "build_cfg": ({"tests/t.rs": "#[cfg(mesa_reference)]\nfn f() {}\n"}, False),
        "the_package": ({"tests/t.rs": "use x::y;\n"}, False),
        "a_dependency": ({"tests/t.rs": "use dep_crate::y;\n"}, False),
        "a_renamed_dependency": ({"tests/t.rs": "use ren::y;\n"}, False),
        "its_package_name": ({"tests/t.rs": "use real_name::y;\n"}, False),
        "named_in_a_comment": ({"tests/t.rs": "// x::y is the library's copy\n/// dep_crate too\nfn f() {}\n"}, True),
        "named_in_a_trailing_comment": ({"tests/t.rs": "fn f() {} // x::y\n"}, False),
        "manifest_dir": ({"tests/t.rs": 'const R: &str = env!("CARGO_MANIFEST_DIR");\n'}, True),
        "another_env": ({"tests/t.rs": 'const R: &str = env!("CARGO_TARGET_TMPDIR");\n'}, False),
        "runtime_env": ({"tests/t.rs": 'fn f() { let _ = std::env::var("A"); }\n'}, False),
        "include": ({"tests/t.rs": 'include!("../src/m.rs");\n', "src/m.rs": "fn g() {}\n"}, False),
        "include_str": ({"tests/t.rs": 'const S: &str = include_str!("../src/m.rs");\n',
                         "src/m.rs": '#[cfg(feature = "a")]\nfn g() {}\n'}, True),
        "out_dir": ({"tests/t.rs": 'const S: &str = include_str!(concat!("/", "OUT_DIR"));\n'}, False),
        "extern_crate": ({"tests/t.rs": "extern crate alloc;\n"}, False),
        "path_module": ({"tests/t.rs": '#[path = "../src/m.rs"]\n#[allow(dead_code)]\nmod m;\n',
                         "src/m.rs": "pub fn g() {}\n"}, True),
        "path_module_feature": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n',
                                 "src/m.rs": '#[cfg(feature = "a")]\npub fn g() {}\n'}, False),
        "path_module_library": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n',
                                 "src/m.rs": "use dep_crate::z;\n"}, False),
        # a module's own #[path] reads from its file's directory
        "path_in_path": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n',
                          "src/m.rs": '#[path = "n.rs"]\nmod n;\n', "src/n.rs": '#[cfg(feature = "a")]\nfn g() {}\n'},
                         False),
        "path_in_path_plain": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n',
                                "src/m.rs": '#[path = "n.rs"]\nmod n;\n', "src/n.rs": "fn g() {}\n"}, True),
        "path_missing": ({"tests/t.rs": '#[path = "../src/nosuch.rs"]\nmod m;\n'}, False),
        "path_outside": ({"tests/t.rs": '#[path = "../../outside.rs"]\nmod m;\n'}, False),
        "path_lost_by_a_line": ({"tests/t.rs": '#[path = "../src/m.rs"]\nfn f() {}\nmod m;\n',
                                 "src/m.rs": "pub fn g() {}\n"}, False),
        "path_indented": ({"tests/t.rs": 'mod a {\n    #[path = "../src/m.rs"]\n    mod m;\n}\n',
                           "src/m.rs": "pub fn g() {}\n"}, False),
        "root_mod_file": ({"tests/t.rs": "mod helper;\n", "tests/helper.rs": "pub fn g() {}\n"}, True),
        "root_mod_dir": ({"tests/t.rs": "mod helper;\n", "tests/helper/mod.rs": '#[cfg(feature = "b")]\nfn g() {}\n'},
                         False),
        "root_mod_missing": ({"tests/t.rs": "mod helper;\n"}, False),
        # a target of several modules: its main.rs's `mod` reads beside it
        "dir_target": ({"tests/t/main.rs": "mod part;\n", "tests/t/part.rs": "fn g() {}\n"}, True),
        "dir_target_module_feature": ({"tests/t/main.rs": "mod part;\n",
                                       "tests/t/part.rs": '#[cfg(feature = "b")]\nfn g() {}\n'}, False),
        "dir_target_module_not_beside": ({"tests/t/main.rs": "mod helper;\n", "tests/helper.rs": "fn g() {}\n"},
                                         False),
        "root_mod_both": ({"tests/t.rs": "mod helper;\n", "tests/helper.rs": "", "tests/helper/mod.rs": ""}, False),
        "a_build_dependency": ({"tests/t.rs": "fn f() { let build_dep = 1; let _ = build_dep; }\n"}, True),
        "mod_in_a_module": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n', "src/m.rs": "mod n;\n",
                             "src/n.rs": "fn g() {}\n", "src/m/n.rs": "fn g() {}\n"}, False),
    }

    def same_tree(files, manifest=SAME_MANIFEST):
        r = tempfile.mkdtemp(dir=tmp)
        os.makedirs(os.path.join(r, "tests"))
        with open(os.path.join(r, "Cargo.toml"), "w") as f:
            f.write(manifest)
        for rel, text in files.items():
            os.makedirs(os.path.dirname(os.path.join(r, rel)), exist_ok=True)
            with open(os.path.join(r, rel), "w") as f:
                f.write(text)
        return r

    for name, (files, want) in SAME.items():
        r = same_tree(files)
        check("--same, %s" % name, "t" in live.same(r), want)
    # a feature every row turns on: named after --same, it changes no text
    ALWAYS = {
        "the_feature": ({"tests/t.rs": '#[cfg(feature = "a")]\nfn f() {}\n'}, ["a"], True),
        "not_the_feature": ({"tests/t.rs": '#[cfg(not(feature = "a"))]\nfn f() {}\n'}, ["a"], True),
        "in_a_path_module": ({"tests/t.rs": '#[path = "../src/m.rs"]\nmod m;\n',
                              "src/m.rs": '#[cfg(feature = "a")]\npub fn g() {}\n'}, ["a"], True),
        "another_feature": ({"tests/t.rs": '#[cfg(feature = "b")]\nfn f() {}\n'}, ["a"], False),
        "both_features": ({"tests/t.rs": '#[cfg(all(feature = "a", feature = "b"))]\nfn f() {}\n'}, ["a"], False),
        "a_longer_name": ({"tests/t.rs": '#[cfg(feature = "a-b")]\nfn f() {}\n'}, ["a"], False),
        "not_written_so": ({"tests/t.rs": '#[cfg(feature = r"a")]\nfn f() {}\n'}, ["a"], False),
        "two_given": ({"tests/t.rs": '#[cfg(all(feature = "a", feature = "b"))]\nfn f() {}\n'}, ["a", "b"], True),
    }
    for name, (files, always, want) in ALWAYS.items():
        check("--same %s, %s" % (" ".join(always), name), "t" in live.same(same_tree(files), always), want)
    r = same_tree({"tests/t.rs": '#[cfg(feature = "a")]\nfn f() {}\n', "tests/u.rs": "fn f() {}\n"})
    out = subprocess.run(tool + ["--same", "a"], env=dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=r),
                         capture_output=True, text=True)
    check("--same a: the feature given is not counted", (out.returncode, out.stdout), (0, "same t\nsame u\n"))
    check("--same, no Cargo.toml: nothing", live.same(same_tree({"tests/t.rs": "fn f() {}\n"}, "not toml [")), [])
    check("--same, another target kind: nothing",
          live.same(same_tree({"tests/t.rs": "fn f() {}\n", "src/main.rs": "fn main() {}\n"})), [])
    r = same_tree({"tests/t.rs": "fn f() {}\n", "tests/u.rs": "use x::y;\n"})
    out = subprocess.run(tool + ["--same"], env=dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=r),
                         capture_output=True, text=True)
    check("--same: exit", out.returncode, 0)
    check("--same: one line per target that is the same", out.stdout, "same t\n")


# The gate's arguments, on this tree (nothing is built).
def gate_args(*args, mode=None):
    env = dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=GATE_ROOT)
    env.pop("YAKOGL_CHECK_EMPTY_TARGETS", None)
    if mode:
        env["YAKOGL_CHECK_EMPTY_TARGETS"] = mode
    out = subprocess.run([os.path.join(HERE, "check.sh"), "--live-test-args"] + list(args),
                         env=env, capture_output=True, text=True)
    lines = [x for x in out.stdout.split("\n") if x and not x.startswith("check.sh: ")]
    return out.returncode, lines


# The tree check.sh reads is a fixture (tools/testdata/check_live_tests/): the
# live tests/ grows by itself, and a test added there must not move this check.
GATE_ROOT = os.path.join(HERE, "testdata", "check_live_tests")
real = sorted(live.targets(GATE_ROOT))
for feats in ("host-test,gpu-vivante,shaderc-online", "host-test,gpu-powervr"):
    names, gone = live.split(GATE_ROOT, feats, False)
    head = ["--no-default-features", "--features", feats]
    rc, got = gate_args(*head)
    want = head + ["--lib"] + [x for t in names for x in ("--test", t)]
    check("check.sh, a whole-suite row of %s: exit" % feats, rc, 0)
    check("check.sh, a whole-suite row of %s: the library and the live targets" % feats, got, want if gone else head)
    rc, got = gate_args(*head, "--tests")
    check("check.sh, --tests of %s: the live targets in its place" % feats, got,
          head + [x for t in names for x in ("--test", t)] if gone else head + ["--tests"])
    rc, got = gate_args(*head, mode="prove")
    # on main: the live targets are built, the empty ones are for the one crate
    check("check.sh, prove: the library and the live targets, and the empty ones named", got,
          want + ["one crate: " + " ".join(gone) + " "] if gone else head)
    check("live and empty are the targets of the fixture tests/", sorted(names + gone), real)
    # --leave: the targets an earlier row runs are not built, the others are
    for left in names:
        rc, got = gate_args("--leave", left + " nosuch", *head)
        check("check.sh, a whole-suite row of %s leaving %s" % (feats, left), got,
              head + ["--lib"] + [x for t in names if t != left for x in ("--test", t)])
    rc, got = gate_args("--leave", " ".join(names), *head, mode="prove")
    check("check.sh, prove: no live target is left out", got[:len(want)], want if gone else head)
    rc, got = gate_args("--leave", "", *head)
    check("check.sh, an empty --leave", got, want if gone else head)
# This tree has feature-gated tests: a reading that left none out would pass
# every check above while the rows built everything.
check("fixture tree: a GPU's row leaves targets out",
      len(live.split(GATE_ROOT, "host-test,gpu-powervr", False)[1]) > 0, True)
# The proof of the empty targets, through cargo_test itself: a stand-in
# package whose tools/ is this tree's, with a check_live_tests.py that calls
# the targets of MISCALL empty whatever their cfg says (the wrong reading).
PROOF_MANIFEST = """[package]
name = "x"
version = "0.0.0"
edition = "2021"
[features]
a = []
b = []
wide = ["a"]
[workspace]
"""
PROOF_FILES = {
    "Cargo.toml": PROOF_MANIFEST,
    "src/lib.rs": "pub fn f() {}\n",
    "tests/live_a.rs": '#![cfg(feature = "a")]\n#[test]\nfn runs() {}\n',
    # empty without b: what the crate may take in as a module, code that
    # would not compile here included
    "tests/empty_plain.rs": '//! doc\n#![allow(dead_code)]\n#![cfg(feature = "b")]\n#[test]\nfn t() {}\n',
    "tests/empty_mods.rs": '#![cfg(feature = "b")]\nmod helper;\nmod gone;\nuse nosuch::y;\n#[test]\nfn t() {}\n',
    "tests/empty_dir/main.rs": '#![cfg(feature = "b")]\nmod part;\n',
    "tests/empty_dir/part.rs": "#[test]\nfn t() {}\n",
    # empty without b, and no module: built as targets of their own
    "tests/alone_attr.rs": '#![cfg(feature = "b")]\n#![recursion_limit = "200"]\n#[test]\nfn t() {}\n',
    "tests/alone_main.rs": '#![cfg(feature = "b")]\nfn main() {}\n',
    "tests/helper/mod.rs": "pub fn h() {}\n",
    "tests/broken/mod.rs": "pub fn h() { nosuch::y() }\n",
}
MISCALLING = """import os, sys
sys.path.insert(0, %r)
import check_live_tests as live
dead = live.dead
miscall = os.environ.get("MISCALL", "").split()
live.dead = lambda path, feats: os.path.basename(path)[:-3] in miscall or dead(path, feats)
sys.exit(live.main(sys.argv))
""" % HERE
# cargo_test alone, with keys that no cache is asked for
PROOF_ROW = """set -u
TEST_RUN=build/run READS_DIR=${READS_DIR-} ORDER_TARGETS= ORDER_ONE=1 ORDER_THREADS=1
mkdir -p build
. tools/gate/cargo.sh
. tools/gate/tests.sh
test_env_key() { printf '%064d\\n' 0; }
test_tree_key() { printf '%064d\\n' 0; }
cargo_test "$@"
"""


def proof_row(tmp, files=None, miscall="", features="a", reads=False):
    """cargo_test in the prove mode on the stand-in package: (exit, output,
    the package's directory)."""
    root = os.path.realpath(tempfile.mkdtemp(dir=tmp))
    for rel, text in dict(PROOF_FILES, **(files or {}), **{"tools/check_live_tests.py": MISCALLING}).items():
        os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
        with open(os.path.join(root, rel), "w") as f:
            f.write(text)
    os.makedirs(os.path.join(root, "tools", "gate"))
    for part in ("cargo.sh", "tests.sh"):
        shutil.copy(os.path.join(HERE, "gate", part), os.path.join(root, "tools", "gate"))
    e = dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=root, YAKOGL_CHECK_EMPTY_TARGETS="prove", MISCALL=miscall,
             CARGO_TARGET_DIR=os.path.join(root, "target"), YAKOGL_TEST_OK=os.path.join(root, "ok"),
             YAKOGL_CHECK_NEXTEST="0", GIT_CEILING_DIRECTORIES=os.path.dirname(root), CARGO_NET_OFFLINE="true")
    for name in ("YAKOGL_CHECK_RECORD", "ROW_SEQ", "ROWS_ABS", "READS_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        e.pop(name, None)
    if reads:
        os.makedirs(os.path.join(root, "reads", "deps"))
        e.update(READS_DIR=os.path.join(root, "reads"), ROW_SEQ="7", ROWS_ABS=root)
    out = subprocess.run(["bash", "-c", PROOF_ROW, "row", "--no-default-features", "--features", features],
                         cwd=root, env=e, capture_output=True, text=True)
    return out.returncode, out.stdout + out.stderr, root


def failed_of(out):
    return sorted(x.split()[2] for x in out.split("\n") if x.startswith("  FAILED binary "))


# name -> (proof_row's arguments, the targets the row must fail for)
PROOFS = {
    "every target called empty is": (dict(reads=True), []),
    "a live file": (dict(miscall="live_a"), ["live_a"]),
    # `wide` turns `a` on: cargo says so, the row's words do not
    "a live file, by a feature another turns on": (dict(miscall="live_a", features="wide"), ["live_a"]),
    "a live file that uses the library": (
        dict(miscall="uses_lib", files={"tests/uses_lib.rs": "#[test]\nfn t() { x::f() }\n"}), ["uses_lib"]),
    "a live file whose helper alone does not compile": (
        dict(miscall="by_helper", files={"tests/by_helper.rs": "mod broken;\n#[test]\nfn t() {}\n"}), ["by_helper"]),
    "two live files": (
        dict(miscall="live_a live_c", files={"tests/live_c.rs": "mod helper;\n#[test]\n#[ignore]\nfn t() {}\n"}),
        ["live_a", "live_c"]),
    "a live file that cannot be a module": (
        dict(miscall="live_main", files={"tests/live_main.rs": "#[test]\nfn t() {}\nfn main() {}\n"}), ["live_main"]),
}
with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR") or None) as tmp:
    with ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        runs = {k: pool.submit(proof_row, tmp, **kw) for k, (kw, _) in PROOFS.items()}
    for label, (_, want) in PROOFS.items():
        rc, out, root = runs[label].result()
        check("proof, %s: exit (%s)" % (label, out if rc != bool(want) else ""), rc, 1 if want else 0)
        check("proof, %s: the targets that fail the row" % label, failed_of(out), want)
        check("proof, %s: a file that cannot be a module is a target of its own" % label,
              all("Running %s (test)" % t in out for t in ("alone_attr", "alone_main")), True)
        check("proof, %s: an empty file that can is not" % label,
              any("Running %s (test)" % t in out for t in ("empty_plain", "empty_mods", "empty_dir")), False)
        check("proof, %s: nothing is written into tests/" % label, sorted(os.listdir(os.path.join(root, "tests"))),
              sorted({f.split("/")[1] for f in {**PROOF_FILES, **(PROOFS[label][0].get("files") or {})}
                      if f.startswith("tests/")}))
    # the reads record is given the files the proof read, by its dep-info
    root = runs["every target called empty is"].result()[2]
    sources = check_reads.depinfo(os.path.join(root, "reads", "deps", "7"), root)[0]
    for rel in ("tests/empty_plain.rs", "tests/empty_mods.rs", "tests/empty_dir/main.rs", "tests/alone_attr.rs"):
        check("proof: the reads record has %s" % rel, os.path.join(root, rel) in sources, True)
    # a proof that cannot be made is exit 2, never a pass
    prove = [sys.executable, "-I", os.path.join(HERE, "check_live_tests.py"), "--prove", os.path.join(root, "p")]
    unit = ('{"reason": "compiler-artifact", "package_id": "x", "manifest_path": "%s/Cargo.toml", "features": ["a"],'
            ' "target": {"edition": "2021"}, "profile": {"test": true, "debug_assertions": true}}\n' % root)
    for label, given, rustc, want in (("cargo's messages name no test unit", "", None, 2),
                                      ("no rustc", unit, os.path.join(root, "nosuch"), 2),
                                      ("a rustc that fails", unit, "false", 2),
                                      ("the control", unit, None, 0)):
        e = dict(os.environ, YAKOGL_LIVE_TESTS_ROOT=root)
        e.pop("RUSTC", None)
        if rustc:
            e["RUSTC"] = rustc
        got = subprocess.run(prove + ["empty_plain"], input=given, env=e, capture_output=True, text=True)
        check("--prove, %s: exit (%s)" % (label, got.stderr), got.returncode, want)
for attr, want in (('cfg(feature = "a")', True), ("allow(dead_code)", True), ('doc = "x"', True),
                   ('cfg_attr(feature = "a", allow(dead_code), expect(unused))', True),
                   ('cfg_attr(feature = "a", no_std)', False), ("no_std", False), ("feature(test)", False),
                   ("cfg_attr(", False)):
    check("#![%s] may head a module" % attr, live.module_attr(attr), want)

# a row that names its package, its targets or every feature is left alone
for row in (["-p", "yakogl-tools"],
            ["--no-default-features", "--features", "host-test,gpu-powervr", "--test", "sha256"],
            ["--no-default-features", "--features", "host-test,gpu-powervr", "--lib"],
            ["--no-default-features", "--features", "host-test,gpu-powervr", "--lib", "--tests"],
            ["--no-default-features", "--features=host-test,gpu-powervr"],
            ["--all-features"],
            ["-p", "yakogl-drivers", "--all-features"]):
    rc, got = gate_args(*row)
    check("check.sh leaves %r as it is" % row, (rc, got), (0, row))

print("check_live_tests_selftest: %d checks run, %d failed" % (checks, fails))
sys.exit(1 if fails else 0)
