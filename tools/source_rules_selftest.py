#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/source_rules.py: the blanking and the #[test] finder
on samples, then the tool on a small stand-in tree under TMPDIR: green as
made, red with the rule and the file named for each planted violation, and
exit 2 on a tree with too few files. It never reads this checkout's src/ or
tests/ (the gate row `tools   source rules` does). No row names this file:
the gate runs it as one of the self-tests tools/check_selftests.py lists.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import source_rules as rules  # noqa: E402

TOOL = os.path.join(HERE, "source_rules.py")
fails = 0
checks = 0


def check(label, ok, detail=""):
    global fails, checks
    checks += 1
    if not ok:
        fails += 1
        print("FAIL %s%s" % (label, (": " + detail) if detail else ""))


# ---- the blanking and the #[test] finder --------------------------------

# One guarded call, one unguarded call, and two shapes that must not be read
# as either: a mention in a comment, and a brace inside a string.
SAMPLE = r'''
    #[test]
    fn guarded() {
        let gl = TestGl::new(8, 8);
        crate::gl::egl::reset_for_tests();
    }
    #[test]
    #[cfg(not(feature = "gpu-vivante"))]
    fn unguarded() {
        crate::gl::egl::reset_for_tests();
    }
    #[test]
    fn only_mentions_it() {
        /* reset_for_tests() is what the guarded ones call */
        let s = "reset_for_tests( with a brace { that must not derail us";
        let r = r#"a raw { string"#;
        let c = '{';
        assert!(!s.is_empty());
    }
'''
bodies = rules.test_bodies(rules.blank_noise(SAMPLE))
names = [n for n, _ in bodies]
check("every test body is found, whole", names == ["guarded", "unguarded", "only_mentions_it"], repr(names))
flagged = [n for n, b in bodies if rules.mutates(b) and not rules.takes_guard(b)]
check("exactly the unguarded call is flagged", flagged == ["unguarded"], repr(flagged))

blanked = rules.blank_noise(SAMPLE)
check("blanking keeps the length", len(blanked.encode()) == len(SAMPLE.encode()))
check("blanking keeps the line breaks", blanked.count("\n") == SAMPLE.count("\n"))
check("a nested block comment is blanked whole",
      rules.blank_noise("a /* b /* c */ d */ e") == "a " + " " * len("/* b /* c */ d */") + " e")
check("a raw string with hashes is blanked to its end",
      rules.blank_noise('x r#"q"{"# y') == 'x r#"' + "   " + "  " + " y")
check("an identifier ending in r is not a raw string",
      rules.blank_noise('fr"{"') == 'fr" "')
check("a lifetime is not a char literal", rules.blank_noise("&'a T { '}' }") == "&'a T { ' ' }")
check("non-ASCII text in a comment is one space a byte",
      rules.blank_noise("// \u00e9\nx") == " " * len("// \u00e9".encode()) + "\nx")

OFFENDER = """
    fn compile() { backend::forget_compiled(); }
    #[test]
    fn one() { compile(); }
    #[test]
    fn two() { compile(); }
"""
SERIALISED = OFFENDER.replace("{ backend::", "{ let _g = COMPILING.lock(); backend::")
SINGLE = """
    fn compile() { backend::forget_compiled(); }
    #[test]
    fn only() { compile(); }
"""
INNOCENT = """
    // forget_compiled() is not called here
    #[test]
    fn one() { assert!(true); }
    #[test]
    fn two() { assert!(true); }
"""
for label, src, want in [("the shape that cost a day", OFFENDER, True),
                         ("a serialised binary", SERIALISED, False),
                         ("a one-test binary", SINGLE, False),
                         ("a binary that only mentions the reset", INNOCENT, False)]:
    got = rules.resets_unserialised(rules.blank_noise(src))
    check("compiler-reset: %s is %s" % (label, "flagged" if want else "not flagged"), got == want)

# ---- the tool on a stand-in tree ----------------------------------------

GREEN = {
    # 11 .rs files under src/: one with a guarded test, one that only names a mutator
    "src/lib.rs": "pub mod gl;\n",
    "src/gl/mod.rs": "#[test]\nfn guarded() { let _g = TestGl::new(8, 8); reset_for_tests(); }\n",
    "src/gl/note.rs": "// reset_for_tests() needs the guard\n#[test]\nfn plain() { let s = \"g_backend = x\"; }\n",
    "src/backend.h": "/* glTexStorage2D is ES 3.0; nothing else here */\n",
    "capi/lib.c": "int yakogl(void) { return 0; }\n",
    # 8 .rs files under tests/: one resetting single-test binary, one serialised,
    # one that writes scratch files by process id
    "tests/reset_one.rs": "fn c() { forget_compiled(); }\n#[test]\nfn only() { c(); }\n",
    "tests/reset_serial.rs": "fn c() { let _g = COMPILING.lock(); forget_compiled(); }\n"
                             "#[test]\nfn a() { c(); }\n#[test]\nfn b() { c(); }\n",
    "tests/scratch.rs": "fn p() -> String { format!(\"{}/x-{}\", env!(\"CARGO_TARGET_TMPDIR\"), "
                        "std::process::id()) }\n",
    "tests/common/mod.rs": "pub fn helper() {}\n",
    "tests/plain.rs": "#[test]\nfn a() {}\n#[test]\nfn b() {}\n",
    "tests/temp.rs": "use tempfile;\nfn t() { let d = std::env::temp_dir(); }\n",
}
# shell scripts: text given as a here-string or a here-document, readers
# that read to the end (grep -c, tail), and pipes that are only text:
# quoted, in a comment, in a here-document's body
GREEN["tools/ok.sh"] = r"""#!/bin/bash
if grep -q ok <<<"$out"; then :; fi
n=$(printf '%s\n' "$out" | grep -c ok)
echo "printf x | head -1 is what not to write"
# printf '%s\n' "$out" | grep -q ok
cat > run.sh <<'EOF'
echo "$1" | head -1
EOF
last=$(printf '%s\n' "$out" | tail -n 1)
"""
GREEN["driver/x/ok.sh"] = r"""#!/bin/sh
grep_text() { _t=$1; shift; grep "$@" <<E
$_t
E
}
grep_text "$out" -qx ok || exit 1
"""
for k in range(8):
    GREEN["src/m%d.rs" % k] = "pub fn f%d() {}\n" % k
for k in range(2):
    GREEN["tests/t%d.rs" % k] = "#[test]\nfn t%d() {}\n" % k

# (label, files to add or replace, files to remove, expected exit, expected lines)
PLANTS = [
    ("a C file of capi/ names the ES 3.1 entry point",
     {"capi/ms.c": "void glTexStorage2DMultisample(void) {}\n"}, [], 1, ["es31-symbol: capi/ms.c"]),
    ("a Rust file of src/ defines it",
     {"src/gl/ms.rs": "#[no_mangle]\npub extern \"C\" fn glTexStorage2DMultisample() {}\n"}, [], 1,
     ["es31-symbol: src/gl/ms.rs"]),
    ("a header of src/ declares it only in a comment",
     {"src/backend.h": "/* glTexStorage2DMultisample is ES 3.1 */\n"}, [], 1, ["es31-symbol: src/backend.h"]),
    ("a test writes a fixed path under CARGO_TARGET_TMPDIR",
     {"tests/fixed.rs": "fn p() -> String { format!(\"{}/v3d71_cube\", env!(\"CARGO_TARGET_TMPDIR\")) }\n"},
     [], 1, ["scratch-path: tests/fixed.rs"]),
    ("a test module under tests/ writes a fixed path under temp_dir()",
     {"tests/sub/mod.rs": "fn p() { let d = std::env::temp_dir().join(\"x\"); }\n"}, [], 1,
     ["scratch-path: tests/sub/mod.rs"]),
    ("a test of src/ resets the EGL display without the guard",
     {"src/gl/bad.rs": "#[test]\nfn unguarded() { crate::gl::egl::reset_for_tests(); }\n"}, [], 1,
     ["global-guard: src/gl/bad.rs: unguarded"]),
    ("a test of src/ swaps the back end without the guard",
     {"src/gl/bad2.rs": "#[test]\n#[should_panic]\nfn swaps() { unsafe { g_backend = &X; } }\n"}, [], 1,
     ["global-guard: src/gl/bad2.rs: swaps"]),
    ("a binary that resets the compiler holds two tests",
     {"tests/reset_two.rs": "fn c() { forget_compiled(); }\n#[test]\nfn a() { c(); }\n#[test]\nfn b() { c(); }\n"},
     [], 1, ["compiler-reset: tests/reset_two.rs: 2 tests"]),
    ("no file resets the compiler (the name was changed)",
     {}, ["tests/reset_one.rs", "tests/reset_serial.rs"], 1,
     ["compiler-reset: no file of tests/ calls forget_compiled(: has it been renamed?"]),
    ("a test of tests/ gates on the feature mali-shader-nir",
     {"tests/snir.rs": "//! gate: test host-test,gpu-mali,mali-shader-nir\n"
                       "// a comment that names feature = \"mali-shader-nir\" is not code\n"
                       "#[test]\n#[cfg_attr(not(feature = \"mali-shader-nir\"), ignore)]\nfn t() {}\n"},
     [], 1, ["mali-snir-cfg: tests/snir.rs:4"]),
    ("a file of src/ asks for it in cfg!, across a line break",
     {"src/snir.rs": "fn f() -> bool {\n    cfg!(feature =\n        \"mali-shader-nir\")\n}\n"}, [], 1,
     ["mali-snir-cfg: src/snir.rs:2"]),
    ("a test gated on mali_snir is clean",
     {"tests/snir.rs": "#[test]\n#[cfg(not(mali_snir))]\nfn t() { let _ = \"mali-shader-nir\"; }\n"},
     [], 0, []),
    ("a bash script pipes printf into grep -q",
     {"tools/bad.sh": "#!/bin/bash\nif printf '%s\\n' \"$out\" | grep -q ok; then :; fi\n"}, [], 1,
     ["pipe-early-reader: tools/bad.sh:2"]),
    ("a script under driver/ pipes echo into head",
     {"driver/x/bad.sh": "#!/bin/sh\nset -u\nfirst=$(echo \"$v\" | head -1)\n"}, [], 1,
     ["pipe-early-reader: driver/x/bad.sh:3"]),
    ("printf after && into grep -m1, its option after the pattern",
     {"tools/bad.sh": "#!/bin/bash\n[ -n \"$v\" ] && printf '%s\\n' \"$v\" | grep x -m1\n"}, [], 1,
     ["pipe-early-reader: tools/bad.sh:2"]),
    ("a pipe into head substituted inside double quotes",
     {"tools/bad.sh": "#!/bin/bash\n# a note\necho \"first: $(printf '%s\\n' \"$v\" | head -n 1)\"\n"}, [], 1,
     ["pipe-early-reader: tools/bad.sh:3"]),
    ("a tree with no shell script is not read as clean",
     {}, ["tools/ok.sh", "driver/x/ok.sh"], 2, []),
    ("a tree with too few files is not read as clean",
     {}, ["src/m%d.rs" % k for k in range(8)], 2, []),
]


def make(root, files):
    for rel, body in files.items():
        p = os.path.join(root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(body)


def run(root):
    out = subprocess.run([sys.executable, "-I", TOOL, "--root", root], capture_output=True, text=True)
    return out.returncode, out.stdout + out.stderr


with tempfile.TemporaryDirectory(prefix="source_rules_selftest.") as tmp:
    base = os.path.join(tmp, "green")
    make(base, GREEN)
    rc, out = run(base)
    check("the stand-in tree is green", rc == 0 and out == "", "exit %d:\n%s" % (rc, out))
    for n, (label, add, remove, want_rc, want_lines) in enumerate(PLANTS):
        root = os.path.join(tmp, "plant%d" % n)
        shutil.copytree(base, root)
        make(root, add)
        for rel in remove:
            os.remove(os.path.join(root, rel))
        rc, out = run(root)
        findings = [line for line in out.splitlines() if not line.startswith(" ")]
        ok = rc == want_rc and (want_rc == 2 or findings == want_lines)
        check("%s: exit %d, %s" % (label, want_rc, want_lines or "no finding"), ok,
              "exit %d:\n%s" % (rc, out))

print("source_rules_selftest: %d checks, %d failed" % (checks, fails))
sys.exit(1 if fails else 0)
