#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The rules about the text of src/, capi/, tests/ and the shell scripts that
# no compiler checks (no ES 3.1 multisample entry point, scratch paths named
# by process id, the global guard, one test per compiler-resetting binary, no
# printf or echo piped into a reader that may stop early, no cfg of the
# feature mali-shader-nir), as a row of their
# own rather than inside the whole-suite test rows, which every change under
# src/ and tests/ would then reach. Its self-test,
# tools/source_rules_selftest.py, is a row of its own.
# gate-row: row: tools   source rules: src/, capi/, tests/ and shell script text (tools/source_rules.py)
# gate-row: run: python3 -I tools/source_rules.py
"""Rules about the text of src/, capi/, tests/ and the shell scripts that no
compiler checks.

usage: tools/source_rules.py [--root <dir>]

Each rule reads source files as text and names every file (and test) that
breaks it. Exit 0 when none does, 1 when one does (one line per finding,
then what the rule protects), 2 when the tree cannot be read.

- es31-symbol: no file under src/ or capi/ names TexStorage2DMultisample.
  ES 3.1 multisample textures are not part of ES 3.0, and the library does
  not export glTexStorage2DMultisample at all, so there is no call for a
  test to pin (docs/notes/es3-msaa-renderbuffers.md; the ES 3.0 context's
  enums are pinned by tests/es3_msaa_gl_es31_absent.rs).
- scratch-path: a file of tests/ that names CARGO_TARGET_TMPDIR or
  temp_dir() also names process::id() (or tempfile). The gate runs the test
  rows of several feature sets at once, and all share one
  CARGO_TARGET_TMPDIR: a fixed path let one row rewrite the executable
  another row ran ("Text file busy", docs/ci.md section 3.9). Lexical: it
  stops the file that uses no unique name, which is how all three were
  written.
- global-guard: a #[test] under src/ that calls a function that mutates a
  library global (MUTATORS) takes the serialising guard (GUARDS). Without
  it the test runs beside the guarded tests that own that state; 4ab66f0
  did, and about one suite run in a hundred failed a different EGL test.
- compiler-reset: a file of tests/ that resets the compiler's keep arena
  (RESETTERS) holds one #[test], or serialises its compiles and the reads
  of their results (SERIALISERS). cargo runs one binary's tests on parallel
  threads, and a reset pulls the arena out from under the others' results:
  on 2026-09-22 two files reported numbers that changed from run to run
  while they passed.
- pipe-early-reader: no shell script under tools/ or driver/ pipes printf
  or echo into a reader that may stop before the end of its input (grep
  with -q, -m, -l or -L, head). When the reader stops, the writer is left
  writing to a closed pipe: "printf: write error: Broken pipe" on stderr,
  and a false status under pipefail. It turned a self-test that counted
  its stderr lines red (imx8mp-gles3-acceptance-selftest.sh, run
  48235520832) and flaked five pipefail self-tests (#25615, #25617). Give
  the text as a here-string in bash (grep -q PATTERN <<<"$text") and as a
  here-document in POSIX sh. Lexical, on the script with its comments,
  its quoted text (but not the commands substituted in it) and its
  here-document bodies blanked (shell_skeleton): a pipe written inside a
  single-quoted string (sh -c '...') or a here-document is not read.

- mali-snir-cfg: no Rust file under src/ or tests/ names the feature
  `mali-shader-nir` in a cfg (cfg, cfg_attr, cfg!). The Mali's shader NIR
  path is the default of a `gpu-mali` build (issue #11251): a build that
  does not name the feature takes the path too, and only `cfg(mali_snir)`
  (src/shaderc/mali_snir_cfg.rs) says whether the path is in the build. A
  cfg of the feature silently reads "off" in the default build, so a test
  of the path drops out of it and a pin of the old walks runs on the path.
  Write `mali_snir` (`not(mali_snir)` for the old walks alone). Lexical,
  on the code with comments blanked; the feature names in Cargo.toml and
  in gate-row lists are not code.

The two #[test] rules read code with comments and string literals blanked
(blank_noise), so a mention in a comment or a brace in a string is not
code.

These were cargo tests (src/test_rules.rs, tests/scratch_path_unique.rs,
and a test of tests/es3_msaa_gl_es31_absent.rs). In the whole-suite test
rows they read every file under src/ and tests/, so with the reads record
every change there reached every whole-suite row (#25328). This file is
the gate row `tools   source rules`, a few seconds, which the files it
reads reach. tools/source_rules_selftest.py plants a violation of each rule.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# es31-symbol: the name the library must not define or export
ES31_SYMBOL = "TexStorage2DMultisample"
ES31_DIRS = ("src", "capi")

# scratch-path: a shared scratch directory, and the ways to name a file in it uniquely
SCRATCH_USES = ("CARGO_TARGET_TMPDIR", "temp_dir()")
SCRATCH_UNIQUE = ("process::id()", "tempfile")

# global-guard: calls that mutate a library global. Not exhaustive by
# construction (it is the set that has bitten us): add to it when something
# new does. A library diagnostic a test reads (a process-wide "what the last
# call measured") is a second family no name list can find; vivante/alloc.rs
# made such an instrument per-thread instead, and a new one should be a
# thread-local or take the guard.
MUTATORS = ("reset_for_tests(", "osal_set_ops(", "g_backend =", "g_shaderc =")
# Ways a test takes the guard: testutil::TestGl::new and this suite's
# aliases for it (draw.rs calls it Gl, the back-end rigs Rig, and several
# modules wrap it in a local fresh()).
GUARDS = ("TestGl::new", "fresh()", "Gl::new", "Rig::new")

# compiler-reset: calls that throw away the state every ShcShader handed out
# depends on (forget_compiled() resets the keep arena; handles point into it)
RESETTERS = ("forget_compiled(",)
# How a file may hold more than one test in spite of that: online_oracle.rs
# takes a process-wide mutex for one compile and the reads of its result
# (its Compiled guard holds the lock), which is the shape to copy.
SERIALISERS = ("COMPILING.lock", "Compiled {", "one_at_a_time()")

# mali-snir-cfg: the feature that no cfg of src/ or tests/ may name (a
# Mali build takes the shader NIR path without it; cfg(mali_snir) says
# whether the path is in the build)
SNIR_FEATURE_CFG = re.compile(r'\bfeature\s*=\s*"mali-shader-nir"')

# pipe-early-reader: the directories that hold the shell scripts, and the
# directories of a walk that are build output, not scripts
SHELL_DIRS = ("tools", "driver")
SHELL_PRUNE = ("build", "target", ".git")

# A walk that finds next to nothing would pass having read no code at all.
MIN_SRC_RS = 11
MIN_TESTS_RS = 6
MIN_SHELL = 1


# Where blank_noise has something to do: a comment, a raw string (not after
# an identifier character), an ordinary string, a char literal. Between two
# of them the source is copied as it is.
NOISE = re.compile(rb"//|/\*|(?<![A-Za-z0-9_])b?r#*\"|\"|'[^\\]'", re.S)
COMMENT_EDGE = re.compile(rb"/\*|\*/")
STRING_BODY = re.compile(rb'(?:\\.|[^"\\])*', re.S)
STRING_BLANK = re.compile(rb"\\.|[^\n]", re.S)
# every byte but a line break to a space
SPACES = bytes(0x0A if c == 0x0A else 0x20 for c in range(256))
BRACE = re.compile(r"[{}]")


def blank_noise(src):
    """The source with comments and string literals blanked to spaces, so
    that a `{` in a format string cannot derail brace matching and a mention
    of `reset_for_tests()` in a comment is not read as a call. Lengths and
    line breaks are kept (an escaped line break in a string is two spaces);
    a blanked region is replaced whole, byte by byte, so the result is
    still UTF-8."""
    b = src.encode()
    n = len(b)
    out = bytearray()
    i = 0
    while True:
        m = NOISE.search(b, i)
        if not m:
            out += b[i:]
            break
        out += b[i:m.start()]
        i = m.start()
        tok = m.group()
        if tok == b"//":
            end = b.find(b"\n", i)
            end = n if end < 0 else end
            out += b[i:end].translate(SPACES)
            i = end
        elif tok == b"/*":
            # a block comment, which Rust allows to nest
            depth, j = 1, i + 2
            while depth > 0:
                e = COMMENT_EDGE.search(b, j)
                if not e:
                    j = n
                    break
                depth += 1 if e.group() == b"/*" else -1
                j = e.end()
            out += b[i:j].translate(SPACES)
            i = j
        elif tok == b'"':
            # an ordinary string, escapes and all
            body = STRING_BODY.match(b, i + 1)
            text_ = body.group()
            if b"\\\n" in text_:  # an escaped line break is two spaces
                text_ = STRING_BLANK.sub(lambda e: b" " * len(e.group()), text_)
            out += b'"' + text_.translate(SPACES)
            i = body.end()
            if i < n:
                # the closing quote, or a backslash that ends the file
                out += b'"' if b[i] == 0x22 else b" "
                i += 1
        elif tok[0] == 0x27:
            # a char literal, which may hold a brace (a lifetime has no closing quote)
            out += b"' '"
            i = m.end()
        else:
            # a raw string: r"..", r#".."#, br#".."#
            hashes = tok.count(b"#")
            out += tok
            close = b.find(b'"' + b"#" * hashes, m.end())
            if close < 0:
                out += b[m.end():].translate(SPACES)
                i = n
            else:
                out += b[m.end():close].translate(SPACES) + b" " * (hashes + 1)
                i = close + hashes + 1
    return out.decode()


def test_bodies(blanked):
    """(name, body) of every #[test] function in already-blanked source."""
    found = []
    pos = 0
    while True:
        at = blanked.find("#[test]", pos)
        if at < 0:
            break
        pos = at + len("#[test]")
        # more attributes may sit between #[test] and the fn: the next `fn` is the one
        f = blanked.find("fn ", pos)
        if f < 0:
            break
        name_at = f + len("fn ")
        k = name_at
        while k < len(blanked) and (blanked[k].isalnum() or blanked[k] == "_"):
            k += 1
        name = blanked[name_at:k]
        if not name:
            continue
        open_ = blanked.find("{", name_at)
        if open_ < 0:
            break
        depth, i = 0, len(blanked)
        for brace in BRACE.finditer(blanked, open_):
            depth += 1 if brace.group() == "{" else -1
            if depth == 0:
                i = brace.start()
                break
        found.append((name, blanked[open_:i]))
        pos = i
    return found


def mutates(body):
    return any(m in body for m in MUTATORS)


def takes_guard(body):
    return any(g in body for g in GUARDS)


def resets_unserialised(blanked):
    """True when blanked source resets the compiler and holds more than one
    #[test] with no serialiser: the compiler-reset rule's finding."""
    return (any(r in blanked for r in RESETTERS) and not any(s in blanked for s in SERIALISERS)
            and len(test_bodies(blanked)) > 1)


# A here-document's operator (not a here-string's <<<) and its delimiter.
HEREDOC = re.compile(r"<<(-?)[ \t]*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\2")
# printf or echo at the start of a command of the skeleton, piped (not ||)
# into grep or head at the start of the next; the reader's arguments follow.
EARLY_PIPE = re.compile(
    r"(?:^|(?<=[\n;&|(){}`!]))[ \t]*(?:(?:if|then|elif|else|do|while|until|time|!)[ \t]+)*"
    r"(?:[A-Za-z_][A-Za-z0-9_]*=[^ \t\n;&|()]*[ \t]+)*"
    r"(?:printf|echo)(?=[ \t])[^\n;&|()`]*(?<!\|)\|(?!\|)[ \t]*"
    r"(grep|head)(?=[ \t\n;&|)]|$)([^\n;&|()`]*)", re.M)
# an option of grep that lets it stop at a match: -q, -m, -l, -L in any cluster
EARLY_GREP_OPT = re.compile(r"^(-[A-Za-z0-9]*[qlLm]|--(quiet|silent|max-count|files-with))")


def shell_skeleton(src):
    """The shell source with its comments, the text inside its quotes and
    its here-document bodies blanked to `_` (line breaks kept, an escaped
    line break two spaces), so that only the commands are left: a `|`
    quoted or in a comment is not a pipe. A command substituted inside
    double quotes ("$(...)", "`...`") is kept as code."""
    out = []
    n = len(src)
    i = 0
    stack = [("code", None, 0)]  # (kind, closer, paren depth)
    heredocs = []  # (strip tabs, delimiter) whose bodies start at the next line
    while i < n:
        kind, closer, depth = stack[-1]
        c = src[i]
        if kind == "dq":
            if c == "\\" and i + 1 < n:
                out.append("_" + ("\n" if src[i + 1] == "\n" else "_"))
                i += 2
            elif c == '"':
                stack.pop()
                out.append(c)
                i += 1
            elif src.startswith("$(", i):
                stack.append(("code", ")", 1))
                out.append("$(")
                i += 2
            elif c == "`":
                stack.append(("code", "`", 0))
                out.append(c)
                i += 1
            else:
                out.append("\n" if c == "\n" else "_")
                i += 1
            continue
        if c == "\\" and i + 1 < n:
            out.append("  " if src[i + 1] == "\n" else "__")
            i += 2
        elif c == "'" or src.startswith("$'", i):
            j = i + (2 if c == "$" else 1)
            while j < n and src[j] != "'":
                j += 2 if (c == "$" and src[j] == "\\") else 1
            j = min(j, n - 1)
            out.append(src[i:j + 1] if j <= i + 1 else
                       src[i] + "".join("\n" if ch == "\n" else "_" for ch in src[i + 1:j]) + src[j])
            i = j + 1
        elif c == '"':
            stack.append(("dq", None, 0))
            out.append(c)
            i += 1
        elif src.startswith("$(", i):
            stack.append(("code", ")", 1))
            out.append("$(")
            i += 2
        elif c == "`":
            if closer == "`":
                stack.pop()
            else:
                stack.append(("code", "`", 0))
            out.append(c)
            i += 1
        elif c == "(" and closer == ")":
            stack[-1] = (kind, closer, depth + 1)
            out.append(c)
            i += 1
        elif c == ")" and closer == ")":
            if depth == 1:
                stack.pop()
            else:
                stack[-1] = (kind, closer, depth - 1)
            out.append(c)
            i += 1
        elif c == "#" and (i == 0 or src[i - 1] in " \t\n;&|()"):
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append("_" * (j - i))
            i = j
        elif src.startswith("<<<", i):
            out.append("<<<")
            i += 3
        elif src.startswith("<<", i) and HEREDOC.match(src, i):
            m = HEREDOC.match(src, i)
            heredocs.append((m.group(1) == "-", m.group(3)))
            out.append(m.group())
            i = m.end()
        elif c == "\n":
            out.append(c)
            i += 1
            for strip, delim in heredocs:
                while i < n:
                    j = src.find("\n", i)
                    j = n if j < 0 else j
                    line = src[i:j]
                    out.append("_" * len(line) + ("\n" if j < n else ""))
                    i = j + 1
                    if (line.lstrip("\t") if strip else line) == delim:
                        break
            heredocs = []
        else:
            out.append(c)
            i += 1
    return "".join(out)


def early_reader_pipes(src):
    """The line numbers of the shell source where printf or echo is piped
    into a reader that may stop early: the pipe-early-reader rule's findings."""
    skel = shell_skeleton(src)
    lines = []
    for m in EARLY_PIPE.finditer(skel):
        reader, args = m.group(1), m.group(2).split()
        if reader == "grep":
            opts = args[:args.index("--")] if "--" in args else args
            if not any(EARLY_GREP_OPT.match(a) for a in opts):
                continue
        # the skeleton keeps every offset, but an escaped line break is blanked
        lines.append(src.count("\n", 0, m.start() + len(m.group()) - len(m.group().lstrip())) + 1)
    return lines


def walk(root, top, suffix=None):
    """The files under root/top (paths relative to root, sorted), or those
    ending in suffix."""
    out = []
    for d, dirs, files in os.walk(os.path.join(root, top)):
        dirs.sort()
        dirs[:] = [x for x in dirs if x not in SHELL_PRUNE] if suffix == ".sh" else dirs
        for f in files:
            if suffix is None or f.endswith(suffix):
                out.append(os.path.relpath(os.path.join(d, f), root))
    return sorted(out)


def text(root, rel):
    """The file as UTF-8 text, or None when it is not."""
    with open(os.path.join(root, rel), "rb") as f:
        data = f.read()
    try:
        return data.decode()
    except UnicodeDecodeError:
        return None


def findings(root):
    """[(rule, where)] of the tree at root; raises SystemExit(2) when the
    walks find too few files to have read the code."""
    found = []

    # es31-symbol: every file under src/ and capi/, text or not
    for top in ES31_DIRS:
        for rel in walk(root, top):
            s = text(root, rel)
            if s is not None and ES31_SYMBOL in s:
                found.append(("es31-symbol", rel))

    src_rs = walk(root, "src", ".rs")
    tests_rs = walk(root, "tests", ".rs")
    if len(src_rs) < MIN_SRC_RS or len(tests_rs) < MIN_TESTS_RS:
        print("source_rules.py: only %d .rs files under %s/src and %d under %s/tests: not this tree"
              % (len(src_rs), root, len(tests_rs), root))
        raise SystemExit(2)

    # pipe-early-reader: every shell script under tools/ and driver/
    shell = [rel for top in SHELL_DIRS for rel in walk(root, top, ".sh")]
    if len(shell) < MIN_SHELL:
        print("source_rules.py: no shell script under %s: not this tree"
              % " or ".join("%s/%s" % (root, top) for top in SHELL_DIRS))
        raise SystemExit(2)
    for rel in shell:
        s = text(root, rel)
        if s is None:
            continue
        for line in early_reader_pipes(s):
            found.append(("pipe-early-reader", "%s:%d" % (rel, line)))

    # global-guard: the #[test]s under src/
    for rel in src_rs:
        s = text(root, rel)
        if s is None:
            continue
        blanked = blank_noise(s)
        if not mutates(blanked):
            continue  # no test body of the file can mutate
        for name, body in test_bodies(blanked):
            if mutates(body) and not takes_guard(body):
                found.append(("global-guard", "%s: %s" % (rel, name)))

    # mali-snir-cfg: code (not a comment) of every Rust file of src/ and tests/
    for rel in src_rs + tests_rs:
        s = text(root, rel)
        if s is None or "mali-shader-nir" not in s:
            continue
        blanked = blank_noise(s)
        for m in SNIR_FEATURE_CFG.finditer(s):
            if blanked[m.start():m.start() + len("feature")] == "feature":
                found.append(("mali-snir-cfg", "%s:%d" % (rel, s.count("\n", 0, m.start()) + 1)))

    # scratch-path (raw text) and compiler-reset (blanked) over tests/
    resetting = 0
    for rel in tests_rs:
        s = text(root, rel)
        if s is None:
            found.append(("scratch-path", "%s: not UTF-8" % rel))
            continue
        if any(u in s for u in SCRATCH_USES) and not any(u in s for u in SCRATCH_UNIQUE):
            found.append(("scratch-path", rel))
        blanked = blank_noise(s)
        if any(r in blanked for r in RESETTERS):
            resetting += 1
            if resets_unserialised(blanked):
                found.append(("compiler-reset", "%s: %d tests" % (rel, len(test_bodies(blanked)))))
    # a scan that found no resetting file would pass having checked nothing;
    # forget_compiled being renamed is how that would happen quietly
    if resetting == 0:
        found.append(("compiler-reset", "no file of tests/ calls %s: has it been renamed?" % RESETTERS[0]))
    return found


WHY = {
    "es31-symbol": "names %s: ES 3.0 has no multisample textures, and the library exports no such entry point"
                   % ES31_SYMBOL,
    "scratch-path": "writes under a directory every test row shares and does not name the path by "
                    "std::process::id() (or tempfile)",
    "global-guard": "mutates a library global without taking the guard (TestGl::new or an alias), so it "
                    "runs beside the tests that own that state",
    "compiler-reset": "resets the compiler's keep arena and holds more than one #[test] with no serialiser, "
                      "so its tests race over each other's results",
    "mali-snir-cfg": "names the feature mali-shader-nir in a cfg, which reads \"off\" in a gpu-mali build "
                     "that takes the shader NIR path by default: use mali_snir (not(mali_snir) for the old "
                     "walks alone, src/shaderc/mali_snir_cfg.rs)",
    "pipe-early-reader": "pipes printf or echo into a reader that may stop early (grep -q/-m/-l/-L, head), "
                         "which leaves the writer on a closed pipe (\"write error: Broken pipe\" on stderr, "
                         "a false status under pipefail): give the text as a here-string (bash) or a "
                         "here-document (POSIX sh)",
}


def main(argv):
    root = ROOT
    if argv[:1] == ["--root"] and len(argv) == 2:
        root = os.path.abspath(argv[1])
    elif argv:
        print(__doc__.strip().split("\n\n")[1])
        return 2
    found = findings(root)
    for rule, where in found:
        print("%s: %s" % (rule, where))
    for rule in sorted({r for r, _ in found}):
        print("  %s: %s" % (rule, WHY[rule]))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
