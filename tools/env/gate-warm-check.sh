#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- is this gate machine warm (its image prepared the
# dependency layout), decided in seconds and without building anything.
#
#   tools/env/gate-warm-check.sh
#
# The gate's environment step (.github/workflows/gate.yml) runs
# `tools/cts/deps-env.sh --build <a few entries>` before `--check`. On a
# machine whose image did not prepare the layout, that step built every
# dependency from nothing (qemu's 1,879 objects, the host VK-GL-CTS and its
# libraries among them) for 28-63 minutes and then died on
# "failed   HOST_DEQP_CTS: the build exited 1" (7 of 200 runs,
# 2026-11-30 - 2026-12-01, plan #425). A cold machine is the image's fault
# (tools/env/build-gate-image.sh runs `deps-env.sh --build-missing`, which
# makes every one of these); this check runs right before that step and
# makes it visible within a minute.
#
# The entries counted are those the image is meant to prepare: every entry
# of tools/cts/deps.toml without a `board` key, the set the image's
# `deps-env.sh --build-missing` makes and the environment step's
# `deps-env.sh --check` refuses the job without. Left out are the entries
# that step itself makes in seconds to about a minute from a pinned download
# or a tree the image has (STEP_MADE below); a runner prepared before such an
# entry existed still goes ahead. DEQP_ES2_PROGRAMS and MP2_QEMU are counted:
# making them there is the long build this check exists to stop.
#
# An entry is present when its marker exists, located exactly as
# tools/cts/deps_env.py locates it (that module is imported, read only: the
# layout from CONNECTED_DEPS_DIR / CCFARM_DEPS_DIR / ~/.local/share/...,
# `path`/`marker` under it, `command` on PATH, `rustup_target` in the
# sysroot). DEPS_TOML names another deps.toml (the self-test).
#
# Exit 0 and one line when every counted entry is present. Exit 1 when one is
# missing: one `::error::` line per missing entry with its expected path, and
# the list in $GITHUB_STEP_SUMMARY when that is set. Exit 2 when deps.toml
# cannot be read.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cts=$(cd "$here/../cts" && pwd)
toml=${DEPS_TOML:-$cts/deps.toml}
if [ ! -r "$toml" ]; then
  echo "gate-warm-check: no readable deps.toml at $toml (DEPS_TOML or tools/cts/deps.toml): cannot tell which entries the image prepares" >&2
  exit 2
fi
export DEPS_TOML=$toml
exec python3 -I - "$cts" <<'PY'
import os
import sys

sys.path.insert(0, sys.argv[1])
import deps_env  # noqa: E402  (read only: the same layout and markers)

# Made by the environment step itself from a pinned download or a tree the
# image has, in seconds to about a minute (gate.yml's comment on that step).
STEP_MADE = {"MALI_CSFFW", "DEQP_GLES3_TEST_DIR", "DEQP_GLES2_TEST_DIR",
             "PCO_SPM_LOAD_CAPTURE", "LZ4"}

try:
    all_deps, _ = deps_env.load()
except SystemExit:
    # load() printed its reason (deps-env.sh: <file>: ...)
    print(f"gate-warm-check: cannot read {deps_env.TOML}", file=sys.stderr)
    sys.exit(2)

deps = deps_env.layout()
counted = [d for d in all_deps if deps_env.in_set(d, "") and d["name"] not in STEP_MADE]
missing = []
for d in counted:
    _, marker = deps_env.resolve(d, deps, "")
    if not os.path.exists(marker):
        missing.append((d["name"], marker))

if not missing:
    print(f"gate-warm-check: warm: all {len(counted)} entries the image prepares are in {deps}")
    sys.exit(0)

for name, marker in missing:
    print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
print(f"gate-warm-check: cold: {len(missing)} of {len(counted)} entries the image prepares "
      f"are missing in {deps}. This is the image's fault (tools/env/build-gate-image.sh, "
      f"deps-env.sh --build-missing), not the change's; the job stops here instead of "
      f"rebuilding them for 30-60 minutes.")
summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary:
    with open(summary, "a") as f:
        f.write(f"### Cold gate machine: {len(missing)} dependency entries missing\n\n"
                f"The image did not prepare the layout `{deps}` "
                f"(tools/env/build-gate-image.sh). Missing:\n\n")
        for name, marker in missing:
            f.write(f"- `{name}`: `{marker}`\n")
sys.exit(1)
PY
