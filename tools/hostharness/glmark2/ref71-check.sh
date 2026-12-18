#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# ref71-check.sh - the glmark2 host harness's expected outcomes through the
# Pi 5's 7.1 table (P12 row R2, docs/notes/rpi5-gate-rows.md).
#
# Usage: tools/hostharness/glmark2/ref71-check.sh <report.txt> [<run dir>]
#        tools/hostharness/glmark2/ref71-check.sh --run
#   <report.txt>  report.py's output (run.sh's stdout for `v3d71`)
#   <run dir>     run.sh's output directory; only read for a scene flagged
#                 `nonblack`, whose picture line is in logs/v3d71/<#>.log
#   --run         run `GM2_WRITE=0 GM2_OFFSCREEN=1 run.sh "$GLMARK2_SRC" <tmp> v3d71`
#                 and check it (the gate row); exit 3 `gap: GLMARK2_SRC`
#                 without a checkout
#
# environment: REF71_EXPECT  the expectation file (default: ref71-expect.txt
#                            beside this script)
#
# Exit 0 when every scene listed in the expectation file meets its line; 1
# when one does not (each is printed as `FAIL: <scene>: why`); 2 on bad
# input. Scenes the file does not list are not checked.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
EXPECT="${REF71_EXPECT:-$HERE/ref71-expect.txt}"

if [ "${1-}" = "--run" ]; then
  if [ -z "${GLMARK2_SRC-}" ] || [ ! -f "${GLMARK2_SRC-}/src/default-benchmarks.h" ]; then
    echo "gap: GLMARK2_SRC (a glmark2 checkout, tools/cts/deps-env.sh --build GLMARK2_SRC)" >&2
    exit 3
  fi
  work="$(mktemp -d "${TMPDIR:-/tmp}/ref71_check.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  GM2_WRITE=0 GM2_OFFSCREEN=1 "$HERE/run.sh" "$GLMARK2_SRC" "$work/out" v3d71 >"$work/report.txt" 2>"$work/err.txt" || {
    echo "ref71-check.sh: run.sh failed:" >&2
    tail -20 "$work/err.txt" >&2
    exit 1
  }
  exec "$0" "$work/report.txt" "$work/out"
fi

if [ $# -lt 1 ] || [ $# -gt 2 ] || [ ! -f "$1" ] || [ ! -f "$EXPECT" ]; then
  sed -n '5,9p' "$0" >&2
  exit 2
fi

exec python3 -I - "$1" "$EXPECT" "${2-}" <<'PY'
import os, re, sys

report, expect, rundir = sys.argv[1:4]

# report.py's Scenes table: | # | `entry` | status, frames, draws, refused, GL errors, incomplete |
scenes, in_scenes = {}, False
for line in open(report, errors="replace"):
    if line.startswith("### "):
        in_scenes = line.strip() == "### Scenes"
        continue
    m = in_scenes and re.match(r"\| (\d+) \| `(.*)` \| (.*) \|$", line.rstrip("\n"))
    if m:
        scenes[m.group(2)] = (int(m.group(1)), m.group(3))
if not scenes:
    sys.exit("ref71-check.sh: %s has no Scenes table rows" % report)

fails = []
checked = 0
for line in open(expect):
    if line.startswith("#") or not line.strip():
        continue
    name, _, flag = line.rstrip("\n").partition("\t")
    flag = flag.strip()
    if flag not in ("", "nonblack"):
        sys.exit("ref71-check.sh: %s: unknown flag '%s' for %s" % (expect, flag, name))
    checked += 1
    if name not in scenes:
        fails.append((name, "not in the report's Scenes table"))
        continue
    idx, cell = scenes[name]
    f = [x.strip() for x in cell.split(",")]
    if len(f) != 6 or f[0] != "ok":
        fails.append((name, "no ok end line (%s)" % cell))
        continue
    if f[3] != "0":
        fails.append((name, "refused=%s" % f[3]))
    if f[4] != "0":
        fails.append((name, "GL errors=%s" % f[4]))
    if flag == "nonblack":
        if not rundir:
            sys.exit("ref71-check.sh: %s is flagged nonblack: give the run directory" % name)
        log = os.path.join(rundir, "logs", "v3d71", "%d.log" % idx)
        pic = [l for l in open(log, errors="replace") if l.startswith("glmark2-picture:")] if os.path.isfile(log) else []
        if not pic:
            fails.append((name, "no glmark2-picture line in %s" % log))
        elif not pic[-1].rstrip().endswith("black no"):
            fails.append((name, "the picture is black"))
for name, why in fails:
    print("FAIL: %s: %s" % (name, why))
if fails:
    sys.exit(1)
print("ref71-check.sh: %d listed scenes meet their expectation" % checked)
PY
