#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: docs/* docs/**/*.md docs/*/*.md docs/*/host-gc-gles3-05769bf2/README.md
# gate-reads: docs/*/host-gc-gles3-5454be1b/README.md docs/*/host-gc-gles3-c29a5ffe/README.md
# gate-reads: tools/selftest_checks.py
"""docs/index.py on a stand-in tree, then --check on this tree.

    python3 -I docs/index_selftest.py

The stand-in tree is a git repository in a temporary directory with one
document of each kind: a good one, one with a banner before its summary, one
with comment lines only before the title, and three that are refused (no
title first, a heading right under the title, a table right under it). Then
`docs/index.py --check` must pass on the tracked documents of this tree: a
document without a title and a summary fails the gate here, with no list of
files kept anywhere.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.append(os.path.join(ROOT, "tools"))
from selftest_checks import Sites  # noqa: E402
TOOL = os.path.join(HERE, "index.py")
SPDX = "<!-- SPDX-License-Identifier: Apache-2.0 -->\n"

DOCS = {
    "docs/a-good.md": SPDX + "# Good\n\nWhat it is,\nin two lines.\n\nMore.\n",
    "docs/notes/b-banner.md": SPDX + "# Banner\n\n> Status: old.\n> Still old.\n\nThe summary.\n",
    "docs/c-plain.md": "# Plain\nNo blank line.\n",
    "docs/notes/x-late-title.md": SPDX + "Implemented.\n\n# Late\n\nText.\n",
    "docs/notes/y-heading.md": SPDX + "# Heading\n\n## Part\n\nText.\n",
    "docs/z-table.md": "# Table\n\n| a | b |\n",
    "src/not-docs.md": "no title\n",
}
GOOD = ["docs/a-good.md\tGood\tWhat it is, in two lines.",
        "docs/c-plain.md\tPlain\tNo blank line.",
        "docs/notes/b-banner.md\tBanner\tThe summary."]
REFUSED = ["docs/notes/x-late-title.md", "docs/notes/y-heading.md", "docs/z-table.md"]

sites = Sites("check")
failed = []


def check(cond, what):
    sites.ran()
    if not cond:
        failed.append(what)
        print("FAIL:", what)


def run(cwd, *args):
    return subprocess.run([sys.executable, "-I", TOOL] + list(args), cwd=cwd,
                          capture_output=True, text=True)


def main():
    with tempfile.TemporaryDirectory() as tmp:
        for path, text in DOCS.items():
            os.makedirs(os.path.join(tmp, os.path.dirname(path)), exist_ok=True)
            with open(os.path.join(tmp, path), "w") as f:
                f.write(text)
        subprocess.run(["git", "init", "-q", tmp], check=True)
        subprocess.run(["git", "-C", tmp, "add", "."], check=True)

        r = run(tmp)
        check(r.returncode == 1, "a tree with refused documents exits 1 (got %d)" % r.returncode)
        check(r.stdout.splitlines() == GOOD, "the index lists the good documents only: %r" % r.stdout)
        named = [p for p in REFUSED if p + ":" in r.stderr]
        check(named == REFUSED, "every refused document is named: %r" % r.stderr)
        check("src/not-docs.md" not in r.stdout + r.stderr, "a file outside docs/ is not read")

        r = run(tmp, "--check", "docs/a-good.md", "docs/notes/b-banner.md")
        check(r.returncode == 0 and r.stdout == "" and r.stderr == "",
              "--check on good documents prints nothing and exits 0: %r %r" % (r.stdout, r.stderr))

        r = run(tmp, "docs/notes/*")
        check(r.stdout.splitlines() == GOOD[2:], "a pathspec limits the documents: %r" % r.stdout)

    r = run(ROOT, "--check")
    check(r.returncode == 0, "every document of this tree has a title and a summary:\n" + r.stderr)
    return 0 if sites.end() and not failed else 1


if __name__ == "__main__":
    sys.exit(main())
