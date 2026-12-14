#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The tracked self-tests that no row of tools/check.sh runs.

usage: tools/check_selftests.py
       tools/check_selftests.py --blocks

A self-test is a tracked file whose name ends in `selftest.sh` or
`selftest.py` (third_party/ aside). The gate runs it when a runner names it:
tools/check.sh, a row script under tools/gate/rows/ (ROW_SCRIPTS: what it
runs is its row's check), a row of a check.rows file or of a script's header
(its `row:` and `run:` lines, tools/check_rows.py --blocks), or a self-test
that runs others as its checks (RUNNERS). A comment names nothing, and neither does path_scopes() of
tools/check.sh (the path-to-scope map that scope_of_path() reads): it maps a
path to the rows a change of it reaches and runs none. A file is named by
the shortest end of its path that no other self-test shares: its file name,
or `pr-configs/selftest.sh` for one of several `selftest.sh`.

Prints the self-tests no runner names, one path per line, sorted.
tools/check.sh gives each of them a row, so a self-test is in the gate from the
commit that adds it: --blocks prints those rows as tools/check_rows.py
--blocks prints a declared row (the same fields), each labelled `tools
<path>`, run by check.sh's selftest_row (no argument, a TMPDIR of its own),
with no scope: it reads what the `# gate-reads:` lines of its header name
and itself (reads_of), and a change reaches it by those. Every such
self-test has at least one `# gate-reads:` line (one that reads only
itself names itself): nothing is assumed, and --blocks refuses one
without, naming it. One that needs an argument, a lane or a host input
has a row of its own, which names it. A self-test that runs others and is not in RUNNERS costs
a second run of those; it never leaves one out.
"""
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

GATE = "tools/check.sh"
# a line of the gate that loads one of its parts (GATE_PARTS there)
GATE_PART = re.compile(r'^gate_file=(tools/gate/[a-z_]+\.sh); eval "\$GATE_PART"$', re.M)
RUNNERS = (
    GATE,
    "tools/cts/cts-selftest.sh",
    "driver/tools/kexec-zephyr/board_lock_selftest.sh",
)
# the gate's row scripts: each runs its row's check, so what it names runs
ROW_SCRIPTS = "tools/gate/rows/*.sh"
SELFTEST = re.compile(r"selftest\.(sh|py)$")
# the gate's function that names paths without running them, to its closing brace
SCOPE_MAP = re.compile(r"^path_scopes\(\) \{\n.*?^\}\n", re.M | re.S)
# a row in a script's header: its prefix, and the pathspecs of the scripts
# that may carry one (tools/check_rows.py)
sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_rows import HEADER, HEADER_SPECS, US  # noqa: E402
# a line of a self-test's header that names files its row reads
READS = "# gate-reads:"
# what may stand next to a name without being part of a longer one
WORD = frozenset("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.-")


def selftests():
    # Only the names that can be self-tests are asked for (a pathspec's `*`
    # matches across `/`), not the whole tree's; SELFTEST still decides.
    out = subprocess.run(["git", "ls-files", "-z", "--", "*selftest.sh", "*selftest.py"],
                         check=True, capture_output=True, text=True).stdout
    return sorted(p for p in out.split("\0") if SELFTEST.search(p) and not p.startswith("third_party/"))


def ends(paths):
    """How many of `paths` end with each run of whole components (a path is
    one of its own ends)."""
    count = Counter()
    for p in paths:
        parts = p.split("/")
        count.update("/".join(parts[-n:]) for n in range(1, len(parts) + 1))
    return count


def name_of(path, count):
    """The shortest end of `path`, in whole components, that only `path` has
    (`count`: ends() of every self-test)."""
    parts = path.split("/")
    for n in range(1, len(parts)):
        end = "/".join(parts[-n:])
        if count[end] == 1:
            return end
    return path


def named(name, text):
    """Whether `name` stands in `text` with no WORD character next to it.
    str.find, not a regular expression: a pattern that starts with a
    lookbehind is tried at every position of the text, once per self-test,
    and took seconds at each start of the gate."""
    i = text.find(name)
    while i >= 0:
        j = i + len(name)
        if (i == 0 or text[i - 1] not in WORD) and (j == len(text) or text[j] not in WORD):
            return True
        i = text.find(name, i + 1)
    return False


def code(path):
    """What the runner at `path` can run: its lines that are not comments."""
    text = Path(path).read_text(errors="replace")
    if path == GATE:
        # the gate is its script and the parts the script loads
        text += "".join(Path(part).read_text(errors="replace") for part in GATE_PART.findall(text))
        text, maps = SCOPE_MAP.subn("", text)
        if maps != 1:
            sys.exit(f"check_selftests.py: {GATE} has {maps} path_scopes() functions, not 1")
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))


def row_blocks():
    """What the rows of the check.rows files and of the scripts' headers run
    (tools/check_rows.py --blocks): the text of their `row:` and `run:`
    lines, with the lines that continue them. A claim's `paths:` names the
    paths it claims and runs none."""
    out = subprocess.run(["git", "ls-files", "-z", "--", "check.rows", "*/check.rows"],
                         check=True, capture_output=True, text=True).stdout
    texts = [Path(p).read_text(errors="replace").splitlines() for p in sorted(p for p in out.split("\0") if p)]
    # a script's header: its `# gate-row:` lines, the prefix and a blank off
    out = subprocess.run(["git", "grep", "-l", "-I", "-F", HEADER, "--"] + list(HEADER_SPECS),
                         capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit("check_selftests.py: git grep failed: " + out.stderr.strip())
    for path in sorted(out.stdout.splitlines()):
        texts.append([line[len(HEADER) + 1:] for line in Path(path).read_text(errors="replace").splitlines()
                      if line.startswith(HEADER + " ")])
    lines = []
    for text in texts:
        key = None
        for line in text:
            if line[:1] in (" ", "\t") and line.strip() and not line.strip().startswith("#"):
                if key in ("row", "run"):
                    lines.append(line)
                continue
            key = line.partition(":")[0].strip() if ":" in line and not line.startswith("#") else None
            if key in ("row", "run"):
                lines.append(line.partition(":")[2])
    return "\n".join(lines)


def row_scripts():
    out = subprocess.run(["git", "ls-files", "-z", "--", ROW_SCRIPTS], check=True, capture_output=True, text=True).stdout
    return sorted(p for p in out.split("\0") if p)


def unnamed():
    paths = selftests()
    runners = "\n".join([code(r) for r in RUNNERS + tuple(row_scripts())] + [row_blocks()])
    count = ends(paths)
    return [p for p in paths if not named(name_of(p, count), runners)]


def blocks(paths):
    """The rows of the self-tests no runner names, as --blocks lines, with
    no scope and the reads of reads_of."""
    return [US.join(["row", p, "tools   " + p, "", "", "", "", "", "", "", "", "", "", " ".join(reads_of(p)),
                     "selftest_row", p])
            for p in paths]


def reads_of(path):
    """The files a self-test's row reads: the globs of the `# gate-reads:`
    lines of its header (the lines from the top up to the first that is
    neither empty nor starts with `#`), and the self-test itself. check.sh
    traces the row and fails it on a read no glob matches
    (tools/check_reads.py check-row)."""
    globs = header_reads(path)
    return globs + ([path] if path not in globs else [])


def header_reads(path):
    """The globs of the `# gate-reads:` lines of a self-test's header."""
    globs = []
    for line in Path(path).read_text(errors="replace").splitlines():
        if line.strip() and not line.startswith("#"):
            break
        if line.startswith(READS):
            globs += line[len(READS):].split()
    return globs


if __name__ == "__main__":
    if sys.argv[1:] == ["--blocks"]:
        paths = unnamed()
        missing = [p for p in paths if not header_reads(p)]
        if missing:
            sys.exit("check_selftests.py: a self-test no row names declares no `# gate-reads:` line"
                     " (the files it reads, itself included):\n" + "\n".join("  " + p for p in missing))
        print("\n".join(blocks(paths)))
    elif len(sys.argv) != 1:
        sys.exit(__doc__)
    else:
        print("\n".join(unnamed()))
