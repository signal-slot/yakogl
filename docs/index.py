#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The index of the documents under docs/, made from the documents.

usage: docs/index.py [--check] [<pathspec>...]

Every tracked docs/**/*.md says what it is in its own first lines:

    <!-- SPDX ... -->            (comment lines, optional)
    # <title>
                                 (blank lines and `>` quote lines, optional)
    <summary: the first paragraph, prose>

The summary is the first paragraph after the title that is prose: it does
not start with `#`, `|`, a list marker, a code fence, `<` or a rule. A `>`
quote between the title and the summary (a status or citation banner) is
skipped.

Without --check, prints one line per document, sorted by path, the fields
separated by a tab:

    <path><TAB><title><TAB><summary>

so `docs/index.py | grep -i mali` is the index of the Mali documents. The
output is not committed; docs/README.md keeps only the map of directories and
the rules.

--check prints nothing and exits 0 when every document has a title and a
summary; else it names each document that does not and why, on stderr, and
exits 1. docs/index_selftest.py runs it on the tree, so the gate refuses a
document without them.

<pathspec> limits the documents (git pathspecs, default `docs/*.md`).
"""
import re
import subprocess
import sys

TITLE = re.compile(r"^# (\S.*)$")
# a line that starts something other than a prose paragraph
NOT_PROSE = re.compile(r"^(#|\||>|<|```|~~~|\s*([-*+]|\d+[.)])\s|\s*(-{3,}|\*{3,}|_{3,}|={3,})\s*$)")


def entry(text):
    """(title, summary) of a document, or (None, why) when it has not both."""
    lines = text.split("\n")
    i = 0
    while i < len(lines) and (not lines[i].strip() or re.match(r"^<!--.*-->\s*$", lines[i])):
        i += 1
    m = TITLE.match(lines[i]) if i < len(lines) else None
    if not m:
        return None, "the first line after the comments is not a '# ' title"
    title = m.group(1).strip()
    i += 1
    while i < len(lines) and (not lines[i].strip() or lines[i].startswith(">")):
        i += 1
    if i >= len(lines):
        return None, "no summary paragraph under the title"
    if NOT_PROSE.match(lines[i]):
        return None, "the title is followed by '%s', not a summary paragraph" % lines[i][:40]
    para = []
    while i < len(lines) and lines[i].strip() and not NOT_PROSE.match(lines[i]):
        para.append(lines[i].strip())
        i += 1
    return title, " ".join(para)


def documents(specs):
    out = subprocess.run(["git", "ls-files", "-z", "--"] + specs,
                         capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("docs/index.py: git ls-files failed: " + out.stderr.strip())
    return sorted(p for p in out.stdout.split("\0") if p.startswith("docs/") and p.endswith(".md"))


def main(argv):
    check = bool(argv) and argv[0] == "--check"
    specs = argv[1:] if check else argv
    if any(s.startswith("-") for s in specs):
        sys.exit(__doc__)
    bad = []
    for path in documents(specs or ["docs/*.md"]):
        with open(path, encoding="utf-8") as f:
            title, summary = entry(f.read())
        if title is None:
            bad.append("%s: %s" % (path, summary))
        elif not check:
            print("%s\t%s\t%s" % (path, title, summary))
    if bad:
        sys.stderr.write("docs/index.py: a document must say what it is in a '# ' title and a "
                         "summary paragraph under it (docs/README.md):\n")
        sys.stderr.write("".join("  %s\n" % b for b in bad))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
