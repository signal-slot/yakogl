#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- did this gate machine's image prepare the dependency
# layout, decided in a second and without building anything.
#
#   tools/env/gate-warm-check.sh [ENTRY...]
#
# ENTRY... are the entries the gate's environment step builds itself when a
# machine lacks them (.github/workflows/gate.yml, GATE_STEP_BUILDS: the same
# list that step passes to `tools/cts/deps-env.sh --build`).
#
# The entries looked at are those the image is meant to hold: every entry of
# tools/cts/deps.toml without a `board` key, the set the image's
# `deps-env.sh --build-missing` makes (tools/env/build-gate-image.sh) and the
# environment step's `deps-env.sh --check` refuses the job without. An entry
# is present when its marker exists, located exactly as tools/cts/deps_env.py
# locates it (that module is imported, read only). DEPS_TOML names another
# deps.toml (the self-test).
#
# A missing entry is one of two kinds:
#
# - One the environment step builds (an ENTRY): a `::warning::` line each and
#   the job goes ahead. The image is older than the entry: a generation of
#   the image is captured only from a green job on main (yakogl-gate.yaml,
#   `refresh: main`), so while main's nightly is red every machine starts
#   from the last green one and builds what was added since. On 2026-12-04
#   that was MP2_QEMU and DEQP_ES2_PROGRAMS (with HOST_DEQP_CTS), 10-16
#   minutes of the step in every pull request's job, the nightly having been
#   red since 2026-11-22; on a busy host it ran 28-63 minutes and in 7 of 200
#   runs (2026-11-30 - 2026-12-01) it ended in "failed   HOST_DEQP_CTS: the
#   build exited 1" (plan #425). Failing here would make every pull request
#   red for the image's age, not for its change, so it is a warning that
#   names the cause, in the log and in the step summary.
# - Any other: a `::error::` line each, exit 1. The step would build the
#   ENTRY list (up to an hour), and its `--check` would then refuse the job
#   all the same; this says so in a second and frees the machine. That is a
#   machine from an image that did not prepare the layout at all.
#
# Exit 0 (one line when every entry is present), 1 when an entry nothing
# builds is missing, 2 when deps.toml cannot be read or an ENTRY is not one of
# its board-less entries.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cts=$(cd "$here/../cts" && pwd)
toml=${DEPS_TOML:-$cts/deps.toml}
if [ ! -r "$toml" ]; then
  echo "gate-warm-check: no readable deps.toml at $toml (DEPS_TOML or tools/cts/deps.toml): cannot tell which entries the image prepares" >&2
  exit 2
fi
export DEPS_TOML=$toml
exec python3 -I - "$cts" "$@" <<'PY'
import os
import sys

sys.path.insert(0, sys.argv[1])
import deps_env  # noqa: E402  (read only: the same layout and markers)

step_builds = sys.argv[2:]

try:
    all_deps, _ = deps_env.load()
except SystemExit:
    # load() printed its reason (deps-env.sh: <file>: ...)
    print(f"gate-warm-check: cannot read {deps_env.TOML}", file=sys.stderr)
    sys.exit(2)

counted = [d for d in all_deps if deps_env.in_set(d, "")]
names = {d["name"] for d in counted}
if unknown := [n for n in step_builds if n not in names]:
    print(f"gate-warm-check: {' '.join(unknown)}: not a board-less entry of {deps_env.TOML}",
          file=sys.stderr)
    sys.exit(2)

deps = deps_env.layout()
built, refused = [], []
for d in counted:
    _, marker = deps_env.resolve(d, deps, "")
    if not os.path.exists(marker):
        (built if d["name"] in step_builds else refused).append((d["name"], marker))

if not built and not refused:
    print(f"gate-warm-check: warm: all {len(counted)} entries the image prepares are in {deps}")
    sys.exit(0)

lines = []
for name, marker in built:
    print(f"::warning title=gate image older than its entries::{name} is missing "
          f"({marker}): the environment step builds it in this job")
for name, marker in refused:
    print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
if built:
    msg = (f"gate-warm-check: {len(built)} of {len(counted)} entries are missing and the "
           f"environment step builds them in this job: {' '.join(n for n, _ in built)}. The image "
           f"is older than these entries: a generation is captured only from a green job on main "
           f"(tools/env/yakogl-gate.yaml, refresh: main), so every machine builds them until "
           f"main's nightly is green.")
    print(msg)
    lines.append(f"### Gate image older than its entries: {len(built)} built in this job\n\n"
                 "A generation of the image is captured only from a green job on main "
                 "(`tools/env/yakogl-gate.yaml`, `refresh: main`); until main's nightly is green "
                 "every machine builds these in the environment step:\n\n")
    lines += [f"- `{n}`: `{m}`\n" for n, m in built]
if refused:
    print(f"gate-warm-check: cold: {len(refused)} entries the image prepares are missing in "
          f"{deps} and nothing in this job builds them, so the environment step's --check "
          f"would refuse the job after its builds. This is the image's fault "
          f"(tools/env/build-gate-image.sh, deps-env.sh --build-missing), not the change's; "
          f"the job stops here.")
    lines.append(f"\n### Cold gate machine: {len(refused)} entries missing\n\n"
                 f"The image did not prepare the layout `{deps}` "
                 f"(tools/env/build-gate-image.sh). Missing, and built by nothing in the job:\n\n")
    lines += [f"- `{n}`: `{m}`\n" for n, m in refused]
summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary:
    with open(summary, "a") as f:
        f.writelines(lines)
sys.exit(1 if refused else 0)
PY
