#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- does this machine have the dependencies the CI image
# is meant to prepare? Decided in seconds, building nothing.
#
# The gate's environment step runs `deps-env.sh --build ...`, which builds a
# missing entry. On a cold machine that is a 30-60 minute rebuild of the world
# (qemu, the CTS host build) that ends in "failed HOST_DEQP_CTS". A cold
# machine is the image's fault (the image of the last green run on main was
# not prepared, or is not this one); this check makes that visible in a
# minute, not after an hour.
#
# The set: every entry of tools/cts/deps.toml with a path and a marker that
# needs no board (or board "*", which an entry requires), except what the
# environment step fetches or makes in seconds itself (CHEAP below) and
# create-only entries. command and rustup_target entries are left to
# `deps-env.sh --check`. Marker paths follow tools/cts/deps_env.py: under the
# layout directory ($CONNECTED_DEPS_DIR, else $CCFARM_DEPS_DIR, else
# ~/.local/share/connected/deps/yakogl, else the old ~/.local/share/ccfarm/...
# on a machine without the first).
#
#   gate-warm-check.sh [deps.toml]    (default: tools/cts/deps.toml)
#
# Exit 0: all present (one line). 1: some missing (one ::error:: line, and the
# list in $GITHUB_STEP_SUMMARY when set). 2: no deps.toml / cannot read it.
# GATE_WARM_LAYOUT overrides the layout directory (the self-test's).

set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
toml=${1:-$here/../cts/deps.toml}
[ -r "$toml" ] || { echo "gate-warm-check: no readable deps.toml at $toml" >&2; exit 2; }

layout=${GATE_WARM_LAYOUT:-${CONNECTED_DEPS_DIR:-${CCFARM_DEPS_DIR:-}}}
if [ -z "$layout" ]; then
  layout=$HOME/.local/share/connected/deps/yakogl
  old=$HOME/.local/share/ccfarm/deps/yakogl
  if [ ! -d "$layout" ] && [ -d "$old" ]; then layout=$old; fi
fi

python3 -I - "$toml" "$layout" <<'PY'
import os, sys, tomllib
toml, layout = sys.argv[1:3]
# Fetched or made in seconds by the environment step itself (gate.yml).
CHEAP = {"MALI_CSFFW", "DEQP_GLES3_TEST_DIR", "DEQP_GLES2_TEST_DIR",
         "PCO_SPM_LOAD_CAPTURE", "LZ4"}
try:
    with open(toml, "rb") as f:
        deps = tomllib.load(f).get("dep", [])
except (OSError, tomllib.TOMLDecodeError) as e:
    print(f"gate-warm-check: {toml}: {e}", file=sys.stderr)
    sys.exit(2)
by = {d.get("name"): d for d in deps}
# The entries the image prepares: no board, or "*" when an entry requires it.
need = {d["name"] for d in deps if d.get("board") is None}
for n in list(need):
    stack = list(by[n].get("requires", []))
    while stack:
        r = stack.pop()
        if r in by and r not in need:
            need.add(r)
            stack += by[r].get("requires", [])
need = [n for n in need if n not in CHEAP]
missing = []
for d in deps:
    if d["name"] not in need or "path" not in d or d.get("create"):
        continue
    if "{board}" in d["path"] + d["marker"]:
        continue
    m = layout if d["marker"] == "." else os.path.join(layout, d["marker"])
    if not os.path.exists(m):
        missing.append((d["name"], m))
checked = sum(1 for d in deps if d["name"] in need and "path" in d and not d.get("create")
              and "{board}" not in d["path"] + d["marker"])
if not missing:
    print(f"gate-warm-check: warm, {checked} entries present in {layout}")
    sys.exit(0)
print("::error::cold gate machine: missing " + "; ".join(f"{n} (expected {m})" for n, m in missing)
      + f" in {layout}; the image is not prepared, nothing was built")
s = os.environ.get("GITHUB_STEP_SUMMARY")
if s:
    with open(s, "a") as f:
        f.write(f"### Cold gate machine\n\nMissing {len(missing)} of {checked} prepared dependencies "
                f"in `{layout}` (the image is at fault; the job stops here instead of rebuilding):\n\n")
        for n, m in missing:
            f.write(f"- `{n}`: `{m}`\n")
sys.exit(1)
PY
