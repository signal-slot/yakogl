#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of common-tally.py glmark2_pictures() on synthetic console text
# (testdata/common-tally-pictures/<name>.in, no board data): (1) a parsed picture line followed by
# an unparseable one for the same scene keeps the parsed value, (2) lines after a "board: record, "
# line are not read, (3) an ordinary log (absent then parsed, a scene printed twice) is unchanged.
# Host only.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
exec python3 -I - "$here" <<'PY'
import importlib.util, sys
here = sys.argv[1]
spec = importlib.util.spec_from_file_location("common_tally", here + "/common-tally.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
data = here + "/testdata/common-tally-pictures/"
def load(n):
    return m.glmark2_pictures(open(data + n + ".in").read())
bad = 0
def check(name, cond):
    global bad
    print(("ok: " if cond else "FAIL: ") + name)
    bad += not cond
r = load("later-unparsed")
check("parsed line kept over a later unparseable one",
      r["order"] == ["[build] <default>"] and r["scenes"]["[build] <default>"] is not None
      and r["raw"]["[build] <default>"].startswith("64x48; probes c 11223344"))
r = load("marker")
check("lines after 'board: record, ' ignored",
      r["order"] == ["[build] <default>"] and r["scenes"]["[build] <default>"] is not None)
r = load("ordinary")
check("ordinary log unchanged",
      r["order"] == ["[build] <default>", "[shading] <default>"]
      and all(v is not None for v in r["scenes"].values()) and r["missing"] == {})
sys.exit(1 if bad else 0)
PY
