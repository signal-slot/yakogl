#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""NOTICE's per-file provenance, made from the files' own headers.

usage: tools/notice.py [--root DIR] [--no-git] [--list | --release | --released]

A file that carries upstream text says where the text comes from in its
header comment, one fact per line:

    // SPDX-License-Identifier: Apache-2.0 AND MIT
    // SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
    // SPDX-FileCopyrightText: 2023 Valve Corporation
    // Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_loop.c
    // Upstream-Copyright: Copyright 2023 Valve Corporation (nir_opt_loop.c)
    // Upstream-License: MIT

    Upstream:            an upstream file: project, version, path, and what
                         of it the file takes, in brackets (one or more)
    Upstream-Copyright:  a copyright line of the upstream files, as they
                         write it (one or more)
    Upstream-License:    the licence of the upstream part, an SPDX
                         expression the SPDX-License-Identifier line names
                         (exactly one)
    Upstream-Note:       a sentence NOTICE must carry about the file (any)

The lines are in the comment at the top of the file (`//` in .rs, .c and .h
files, `#` in .py and .sh files), before any code or `//!` text. A long
value goes on over the next lines, each indented by three spaces or more
after the comment marker:

    // Upstream: Mesa 26.2.1 src/compiler/nir/nir_loop_analyze.h
    //    (contains_other_jump, nir_is_trivial_loop_if)

NOTICE's per-file part, between the line BEGIN and the line END below, holds
one entry per such file, sorted by path, made from those lines. The
repository's NOTICE does not write the entries out: between BEGIN and END it
holds the fixed POINTER text, which says that the provenance is in each
file's header and how to list it, so a change that adds or changes such a
header touches that file only. A released tree's NOTICE holds the entries:
the release tooling (tools/release/make-snapshot.py) writes them with
--release and proves them with --released.

Modes:

    (none)      the check below; NOTICE's part may be the pointer (the
                repository) or the entries as the headers make them (a
                released tree)
    --list      print the per-file part with its entries (exit 1 and the
                reasons on stderr when the check refuses the headers)
    --release   write the entries into NOTICE in place of the pointer (a
                released tree); writes nothing when the check refuses
    --released  the check, and NOTICE's part must be the entries

The check refuses (exit 1, every reason on stderr, each naming its file):

- a file under one of DOMAINS whose SPDX line names MIT and whose header has
  no Upstream: line, unless it is generated (its header says GENERATED or
  DO NOT EDIT) or listed in HAND_WRITTEN; such a file must be named in the
  hand-written part of NOTICE instead;
- a header whose lines break the rules above (no Upstream:, no
  Upstream-Copyright:, not one Upstream-License:, an Upstream-License: the
  SPDX line does not name, an empty value, an unknown Upstream-* key, or an
  Upstream line below the header comment);
- a file with Upstream: lines that the hand-written part of NOTICE names too
  (its provenance is stated twice);
- NOTICE without exactly one BEGIN and one END line;
- a per-file part that is neither the pointer nor the entries the headers
  make (an entry whose file is gone or has no Upstream: lines, a file with
  no entry, any other difference); with --released, one that is not the
  entries.
"""
import argparse
import difflib
import os
import re
import subprocess
import sys
import textwrap

# Where a file with upstream text (its SPDX line names MIT) must state its
# provenance in its header. A file elsewhere may carry the lines too; it is
# listed all the same.
DOMAINS = ("src/shaderc/online/mali/", "src/shaderc/online/nir/")
# Files under DOMAINS whose provenance NOTICE's hand-written part states:
# path -> where.
HAND_WRITTEN = {
    "src/shaderc/online/nir/fold_libm.rs": "entry 15 (Arm optimized-routines and CORE-MATH)",
}
NOTICE = "NOTICE"
BEGIN = "==== Per-file provenance (tools/notice.py makes this part; do not edit) ===="
END = "==== End of the per-file provenance ===="
# The repository's per-file part: it names no file, so no change to a
# header changes it.
POINTER = """\
Files that carry upstream text say so in their own header: the upstream
files (Upstream:), their copyright lines (Upstream-Copyright:), the licence
of the upstream part (Upstream-License:) and any note NOTICE must carry
(Upstream-Note:). This part of NOTICE is made from those headers, one entry
per file; in this repository it is not written out. To list it, run

    python3 -I tools/notice.py --list

A released tree's NOTICE holds the entries here (tools/release/
make-snapshot.py writes them with python3 -I tools/notice.py --release).
The upstream part of each file stays under its licence; our changes are
Apache-2.0."""
# The head of the released per-file part, before its entries.
INTRO = """\
Each file below carries upstream text. Its header names the upstream files
(Upstream:), their copyright lines (Upstream-Copyright:) and the licence of
the upstream part (Upstream-License:); each entry is made from those lines.
To change an entry, change the file's header.
The upstream part stays under its licence; our changes are Apache-2.0."""

COMMENT = {".rs": "//", ".c": "//", ".h": "//", ".py": "#", ".sh": "#"}
HEADER_LINES = 80
KEY_RE = re.compile(r"^\s*(Upstream(?:-[A-Za-z]+)?):(.*)$")
KEYS = ("Upstream", "Upstream-Copyright", "Upstream-License", "Upstream-Note")
SPDX_RE = re.compile(r"SPDX-License-Identifier:\s*(.*?)\s*$")
GENERATED_RE = re.compile(r"\bGENERATED\b|\bDO NOT EDIT\b")
ID_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9.+-]*")
OPERATORS = {"AND", "OR", "WITH"}


def spdx_ids(expr):
    return {t for t in ID_RE.findall(expr) if t not in OPERATORS}


def tracked(root, use_git):
    if use_git:
        out = subprocess.run(["git", "-C", root, "ls-files", "-z"], check=True,
                             capture_output=True).stdout.decode("utf-8", "surrogateescape")
        names = [n for n in out.split("\0") if n]
    else:
        names = []
        for d, _, fs in os.walk(root):
            for f in fs:
                names.append(os.path.relpath(os.path.join(d, f), root).replace(os.sep, "/"))
    return sorted(n for n in names if os.path.splitext(n)[1] in COMMENT
                  and os.path.isfile(os.path.join(root, n)))


def read_header(root, rel):
    """(leading comment lines as (line number, text after the marker),
    the other lines of the first HEADER_LINES as (number, raw text))."""
    mark = COMMENT[os.path.splitext(rel)[1]]
    try:
        with open(os.path.join(root, rel), encoding="utf-8", errors="replace") as f:
            lines = [ln.rstrip("\n") for _, ln in zip(range(HEADER_LINES), f)]
    except OSError:
        return [], []
    head, rest, in_head = [], [], True
    for n, ln in enumerate(lines, 1):
        if n == 1 and ln.startswith("#!"):
            continue
        is_comment = ln.startswith(mark) and not (mark == "//" and ln[2:3] in ("/", "!"))
        if in_head and is_comment:
            head.append((n, ln[len(mark):]))
        else:
            in_head = False
            rest.append((n, ln))
    return head, rest


def parse(root, rel):
    """The header's facts: a dict with spdx, generated, lines (key, value,
    line number) and the reasons it breaks the rules."""
    head, rest = read_header(root, rel)
    info = {"spdx": None, "generated": False, "lines": [], "bad": []}
    going = False   # the last line was a key line or its continuation
    for n, text in head:
        m = SPDX_RE.search(text)
        if m and info["spdx"] is None:
            info["spdx"] = m.group(1)
        if GENERATED_RE.search(text):
            info["generated"] = True
        k = KEY_RE.match(text)
        if not k:
            if going and text.startswith("   ") and text.strip():
                key, value, first = info["lines"][-1]
                info["lines"][-1] = (key, value + " " + text.strip(), first)
            else:
                going = False
            continue
        going = False
        key, value = k.group(1), k.group(2).strip()
        if key not in KEYS:
            info["bad"].append("%s:%d: unknown key %s: (the keys are %s)" % (rel, n, key, ", ".join(KEYS)))
        elif not value:
            info["bad"].append("%s:%d: %s: with no value" % (rel, n, key))
        else:
            info["lines"].append((key, value, n))
            going = True
    mark = COMMENT[os.path.splitext(rel)[1]]
    for n, ln in rest:
        body = ln.lstrip()
        if body.startswith(mark):
            k = KEY_RE.match(body.lstrip("/#!"))
            if k and k.group(1) in KEYS:
                info["bad"].append("%s:%d: %s: below the header comment (it must be in the comment at the top, "
                                   "before code and %s! text)" % (rel, n, k.group(1), mark))
    keys = [k for k, _, _ in info["lines"]]
    if keys:
        if "Upstream" not in keys:
            info["bad"].append("%s: Upstream-* lines but no Upstream: line (the upstream files)" % rel)
        if "Upstream-Copyright" not in keys:
            info["bad"].append("%s: no Upstream-Copyright: line (the upstream copyright lines)" % rel)
        lic = [v for k, v, _ in info["lines"] if k == "Upstream-License"]
        if len(lic) != 1:
            info["bad"].append("%s: %d Upstream-License: lines, not 1" % (rel, len(lic)))
        elif info["spdx"] is None:
            info["bad"].append("%s: Upstream lines but no SPDX-License-Identifier line" % rel)
        else:
            missing = spdx_ids(lic[0]) - spdx_ids(info["spdx"])
            if missing:
                info["bad"].append("%s: Upstream-License: %s names %s, which its SPDX line (%s) does not"
                                   % (rel, lic[0], ", ".join(sorted(missing)), info["spdx"]))
    return info


def wrap(text):
    return textwrap.wrap(text, width=78, initial_indent="      ", subsequent_indent="        ",
                         break_long_words=False, break_on_hyphens=False)


def entry(rel, info):
    """The entry of one file: its path, its upstream files, their copyright
    lines, the notes and the licence, each wrapped on its own."""
    out = ["   %s (%s)" % (rel, info["spdx"])]
    for want, fmt in (("Upstream", "%s"), ("Upstream-Copyright", "%s"), ("Upstream-Note", "Note: %s"),
                      ("Upstream-License", "Licence of the upstream part: %s")):
        for k, v, _ in info["lines"]:
            if k == want:
                out += wrap(fmt % v)
    return out


def names(text, rel):
    """Does the text name the path (not as a part of a longer path)?"""
    return re.search(r"(?<![\w/.-])%s(?![\w/-])(?!\.\w)" % re.escape(rel), text) is not None


def generated_part(blocks):
    """The per-file part with its entries (a released tree's)."""
    out = [BEGIN, ""] + INTRO.splitlines()
    for rel in sorted(blocks):
        out += [""] + entry(rel, blocks[rel])
    return out + ["", END]


def pointer_part():
    """The per-file part of the repository's NOTICE."""
    return [BEGIN, ""] + POINTER.splitlines() + ["", END]


def split_notice(text):
    """(lines before BEGIN, the part from BEGIN to END, lines after END),
    or a reason."""
    lines = text.splitlines()
    b = [i for i, ln in enumerate(lines) if ln == BEGIN]
    e = [i for i, ln in enumerate(lines) if ln == END]
    if len(b) != 1 or len(e) != 1 or b[0] > e[0]:
        return None, "%s: want one line %r and after it one line %r (found %d and %d)" % (
            NOTICE, BEGIN, END, len(b), len(e))
    return (lines[:b[0]], lines[b[0]:e[0] + 1], lines[e[0] + 1:]), None


def listed(part):
    """The paths of the entries in a generated part."""
    return [m.group(1) for m in (re.match(r"^   (\S+) \(", ln) for ln in part) if m]


def run(root, use_git, mode=None):
    """mode: None (the check), "list", "release" or "released"."""
    bad = []
    blocks = {}
    files = tracked(root, use_git)
    fileset = set(files)
    infos = {}
    for rel in files:
        info = parse(root, rel)
        bad += info["bad"]
        infos[rel] = info
        if info["lines"] and not info["bad"]:
            blocks[rel] = info
    for rel in sorted(HAND_WRITTEN):
        if rel not in fileset:
            bad.append("tools/notice.py: HAND_WRITTEN names %s, which is not a tracked file" % rel)
    try:
        with open(os.path.join(root, NOTICE), encoding="utf-8") as f:
            text = f.read()
    except OSError as e:
        print("notice: %s: %s" % (NOTICE, e), file=sys.stderr)
        return 1
    parts, why = split_notice(text)
    if why:
        print("notice: " + why, file=sys.stderr)
        return 1
    before, part, after = parts
    hand = "\n".join(before + after)
    for rel in files:
        info = infos[rel]
        if not rel.startswith(DOMAINS) or info["spdx"] is None or "MIT" not in spdx_ids(info["spdx"]):
            continue
        if info["lines"]:
            continue
        if info["generated"] or rel in HAND_WRITTEN:
            if not names(hand, rel):
                bad.append("%s: %s with upstream text (%s); NOTICE's hand-written part must name it"
                           % (rel, "generated" if info["generated"] else "listed in HAND_WRITTEN", info["spdx"]))
            continue
        bad.append("%s: its SPDX line names MIT (%s) but its header has no Upstream: lines; add Upstream:, "
                   "Upstream-Copyright: and Upstream-License: (tools/notice.py, at the top)" % (rel, info["spdx"]))
    for rel in sorted(blocks):
        if rel in HAND_WRITTEN:
            bad.append("%s: has Upstream: lines and is in HAND_WRITTEN too; take it out of HAND_WRITTEN" % rel)
        if names(hand, rel):
            bad.append("%s: has Upstream: lines and NOTICE's hand-written part names it too; take it out of the "
                       "hand-written part (its entry is made from the header)" % rel)
    want = generated_part(blocks)
    if mode in ("list", "release"):
        if bad:
            print("\n".join("notice: " + b for b in bad), file=sys.stderr)
            print("notice: %s" % ("nothing listed" if mode == "list" else "NOTICE not written"), file=sys.stderr)
            return 1
        if mode == "list":
            print("\n".join(want))
            return 0
        new = "\n".join(before + want + after) + "\n"
        if new != text:
            with open(os.path.join(root, NOTICE), "w", encoding="utf-8") as f:
                f.write(new)
        print("notice: %d entries written into %s" % (len(blocks), NOTICE))
        return 0
    if part == pointer_part() and mode != "released":
        pass
    elif part != want:
        have = listed(part)
        if part == pointer_part():
            bad.append("%s holds the pointer, not the entries (a released tree's NOTICE holds them: "
                       "tools/notice.py --release)" % NOTICE)
        else:
            for rel in have:
                if rel not in blocks:
                    bad.append("%s lists %s, which %s" % (
                        NOTICE, rel, "is not a tracked file" if rel not in fileset else "has no valid Upstream: lines"))
            for rel in sorted(blocks):
                if rel not in have:
                    bad.append("%s has no entry for %s" % (NOTICE, rel))
            diff = list(difflib.unified_diff(part, pointer_part(), "NOTICE (now)", "NOTICE (the pointer)",
                                             lineterm="", n=1))
            bad.append("%s's per-file part is neither the pointer nor the entries the headers make; the "
                       "repository's NOTICE holds the pointer (POINTER in tools/notice.py):\n%s"
                       % (NOTICE, "\n".join(diff)))
    if bad:
        print("\n".join("notice: " + b for b in bad), file=sys.stderr)
        return 1
    if part == want:
        print("notice: %s holds the entries the headers make (%d entries)" % (NOTICE, len(blocks)))
    else:
        print("notice: %s holds the pointer; the headers make %d entries (tools/notice.py --list)"
              % (NOTICE, len(blocks)))
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                    help="the repository (default: the one this tool is in)")
    ap.add_argument("--no-git", action="store_true", help="walk the directory instead of git ls-files")
    how = ap.add_mutually_exclusive_group()
    how.add_argument("--list", dest="mode", action="store_const", const="list",
                     help="print the per-file part with its entries")
    how.add_argument("--release", dest="mode", action="store_const", const="release",
                     help="write the entries into NOTICE (a released tree)")
    how.add_argument("--released", dest="mode", action="store_const", const="released",
                     help="the check, and NOTICE must hold the entries")
    a = ap.parse_args()
    sys.exit(run(a.root, not a.no_git, a.mode))


if __name__ == "__main__":
    main()
