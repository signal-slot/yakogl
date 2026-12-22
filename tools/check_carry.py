#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The rows' passes one run of tools/check.sh hands to the next (--carry).

usage: tools/check_carry.py read <passes.json> <head> [<record commit>]
       tools/check_carry.py write <passes.json> <head> < lines

The file is JSON, {"commit": <the commit of the run that wrote it>,
"rows": {<row label>: <the commit the row passed at>}}: each row that
passed in that run or in an earlier one whose pass that run carried. A row
that failed, was a gap or was not started is not in it.

read prints `pass <commit> <label>` for each row whose commit is here, is
<head> or an ancestor of it and, when <record commit> is given (the reads
record's), is that commit or a descendant of it: a pass before the
record's commit is older than the record's own verdict (the run that made
the record ran every row), so it is dropped. Lines `note <text>` say what
was read and what was dropped. A missing or unreadable file is a note and
no pass (exit 0): every row the change reaches then runs.

write reads lines `<commit><TAB><label>` and writes the file for <head>
(a temporary file renamed over it: a run cut while it writes leaves the
file it had).
"""
import json
import os
import subprocess
import sys


def is_ancestor(a, b):
    return subprocess.run(["git", "merge-base", "--is-ancestor", a, b], capture_output=True).returncode == 0


def commit_of(rev):
    out = subprocess.run(["git", "rev-parse", "-q", "--verify", rev + "^{commit}"], capture_output=True, text=True)
    return out.stdout.strip() if out.returncode == 0 else None


def read(path, head, record):
    try:
        with open(path) as f:
            data = json.load(f)
        rows = data["rows"]
        if not isinstance(rows, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in rows.items()):
            raise ValueError("rows is not a map of labels to commits")
    except FileNotFoundError:
        print("note no passes of an earlier run (%s is not there): every row the change reaches runs" % path)
        return 0
    except (OSError, ValueError, KeyError, TypeError) as e:
        print("note the passes of an earlier run are unreadable (%s: %s): every row the change reaches runs" % (path, e))
        return 0
    head_c = commit_of(head)
    record_c = commit_of(record) if record else None
    if head_c is None:
        print("note no commit %s here: no pass is carried" % head)
        return 0
    usable, why = {}, {}
    for sha in sorted(set(rows.values())):
        c = commit_of(sha) if len(sha) == 40 else None
        if c is None:
            why[sha] = "not here"
        elif not is_ancestor(c, head_c):
            why[sha] = "not on the way to the tip"
        elif record_c and not is_ancestor(record_c, c):
            why[sha] = "before the reads record's commit"
        else:
            usable[sha] = c
    dropped = {}
    for label, sha in sorted(rows.items()):
        if sha in usable:
            print("pass %s %s" % (usable[sha], label))
        else:
            dropped[why[sha]] = dropped.get(why[sha], 0) + 1
    print("note %d row pass(es) of the run at %s, at %d commit(s)" %
          (len(rows) - sum(dropped.values()), str(data.get("commit", "?"))[:10], len(usable)) +
          "".join("; %d dropped (%s)" % (n, w) for w, n in sorted(dropped.items())))
    return 0


def write(path, head):
    rows = {}
    for line in sys.stdin:
        line = line.rstrip("\n")
        if not line:
            continue
        sha, _, label = line.partition("\t")
        if not label:
            sys.exit("check_carry.py: a line is not <commit><TAB><label>: %r" % line)
        rows[label] = sha
    tmp = path + ".new"
    with open(tmp, "w") as f:
        json.dump({"commit": head, "rows": rows}, f, indent=0, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)
    return 0


def main(argv):
    if len(argv) in (3, 4) and argv[0] == "read":
        return read(argv[1], argv[2], argv[3] if len(argv) == 4 else "")
    if len(argv) == 3 and argv[0] == "write":
        return write(argv[1], argv[2])
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
