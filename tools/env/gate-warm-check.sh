#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- did this gate machine's image prepare the dependency
# layout, decided in a second and without building anything.
#
#   tools/env/gate-warm-check.sh [--pull-request] [--base-toml FILE] [ENTRY...]
#
# The entries looked at are those the image is meant to hold: every entry of
# tools/cts/deps.toml without a `board` key, the set the image's
# `deps-env.sh --build-missing` makes (tools/env/build-gate-image.sh) and the
# environment step's `deps-env.sh --check` refuses the job without. An entry
# is present when its marker exists, located exactly as tools/cts/deps_env.py
# locates it (that module is imported, read only). DEPS_TOML names another
# deps.toml (the self-test).
#
# The entries the gate's environment step builds itself when a machine lacks
# them are those deps.toml marks `job_built = true` (`deps-env.sh
# --build-job`), read from the tree being tested and not from the workflow:
# a pull request's workflow file is the one of the run's creation while its
# tree is merged onto main as it is when the job starts, and a list kept in
# the workflow then disagreed with the tree's deps.toml (Land #26259,
# 2026-12-10: an older gate.yml stopped on UBOOT_V2023_10_SRC, which main
# builds in the job). ENTRY... are taken as job-built too: a workflow file
# from before the marks passes its own list here.
#
# --base-toml FILE is the deps.toml of the base the change is merged onto (a
# pull request's run; the nightly has none). It tells a change's own entry
# from the image's fault, below.
#
# --pull-request is a pull request's run (the gate-env action passes it with
# --base-toml): there a job-built entry the base already has and the machine
# lacks stops the job too, below. The image job and the nightly do not pass
# it: they build what is missing, as before.
#
# A missing entry is one of three kinds:
#
# - One the environment step builds (marked job_built): without
#   --pull-request, a `::warning::` line each and the job goes ahead. The image is older than the entry: a
#   generation of the image is captured only from a green job on main
#   (yakogl-gate.yaml, `refresh: main`), so while main's nightly is red every
#   machine starts from the last green one and builds what was added since.
#   On 2026-12-04 that was MP2_QEMU and DEQP_ES2_PROGRAMS (with
#   HOST_DEQP_CTS), 10-16 minutes of the step in every pull request's job.
#   Failing here would make every pull request red for the image's age, not
#   for its change, so it is a warning that names the cause, in the log and
#   in the step summary.
#   With --pull-request it is an error, exit 1, unless this change adds it
#   (its marker is no board-less entry's marker in --base-toml; no image can
#   hold it yet, so the job builds it and it stays a warning). The step
#   would otherwise build every such entry one after another with no limit
#   (16-34 minutes in runs 51437306667, 51207546603, 51195737061 and
#   51459475868, plan #374 cold-env-cause) on a pull request's machine; the
#   job stops within a minute instead, naming every missing entry and saying
#   the machine is cold. Since the `image` job (gate.yml) a generation no
#   longer waits for a green nightly: it is made on the nightly and on a
#   dispatch of the gate on main, which is the way to warm the pool at once.
# - One this change adds (its marker is no board-less entry's marker in
#   --base-toml) and nothing builds: a `::error::` line each, exit 1. Merged,
#   it would stop every gate job here until the image carried it, and the
#   image is captured only from a green job on main: a deadlock. The change
#   marks it job_built (or the image is given it first).
# - Any other: a `::error::` line each, exit 1. The step would build the
#   job-built entries (up to an hour), and its `--check` would then refuse
#   the job all the same; this says so in a second and frees the machine.
#   That is a machine from an image that did not prepare the layout at all.
#
# Exit 0 (one line when every entry is present), 1 when an entry nothing
# builds is missing, 2 when deps.toml or the --base-toml cannot be read or an
# ENTRY is not one of the board-less entries.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cts=$(cd "$here/../cts" && pwd)
toml=${DEPS_TOML:-$cts/deps.toml}
if [ ! -r "$toml" ]; then
  echo "gate-warm-check: no readable deps.toml at $toml (DEPS_TOML or tools/cts/deps.toml): cannot tell which entries the image prepares" >&2
  exit 2
fi
base=
pr=
while [ $# -gt 0 ]; do
  case $1 in
    --base-toml)
      if [ $# -lt 2 ] || [ ! -r "$2" ]; then
        echo "gate-warm-check: --base-toml needs a readable file (got '${2-}')" >&2
        exit 2
      fi
      base=$2
      shift 2 ;;
    --pull-request) pr=1; shift ;;
    *) break ;;
  esac
done
export DEPS_TOML=$toml
exec python3 -I - "$cts" "$base" "$pr" "$@" <<'PY'
import os
import sys
import tomllib

sys.path.insert(0, sys.argv[1])
import deps_env  # noqa: E402  (read only: the same layout and markers)

base_toml = sys.argv[2]
pull_request = bool(sys.argv[3])
named = sys.argv[4:]

try:
    all_deps, _ = deps_env.load()
except SystemExit:
    # load() printed its reason (deps-env.sh: <file>: ...)
    print(f"gate-warm-check: cannot read {deps_env.TOML}", file=sys.stderr)
    sys.exit(2)

counted = [d for d in all_deps if deps_env.in_set(d, "")]
names = {d["name"] for d in counted}
if unknown := [n for n in named if n not in names]:
    print(f"gate-warm-check: {' '.join(unknown)}: not a board-less entry of {deps_env.TOML}",
          file=sys.stderr)
    sys.exit(2)
step_builds = {d["name"] for d in deps_env.job_built(all_deps)} | set(named)

deps = deps_env.layout()
base_markers = None
if base_toml:
    try:
        with open(base_toml, "rb") as f:
            base = tomllib.load(f).get("dep", [])
    except (OSError, tomllib.TOMLDecodeError) as e:
        print(f"gate-warm-check: cannot read the base's deps.toml {base_toml}: {e}", file=sys.stderr)
        sys.exit(2)
    base_markers = set()
    for d in base:
        # the base's entries as the image may hold them: board-less, by marker
        if not isinstance(d, dict) or "board" in d or "{board}" in d.get("path", "") + d.get("marker", ""):
            continue
        try:
            base_markers.add(deps_env.resolve(d, deps, "")[1])
        except (KeyError, TypeError):
            pass  # not an entry the base's own deps-env.sh would accept
built, added, refused, stale = [], [], [], []
for d in counted:
    _, marker = deps_env.resolve(d, deps, "")
    if not os.path.exists(marker):
        if d["name"] in step_builds:
            if pull_request and (base_markers is None or marker in base_markers):
                stale.append((d["name"], marker))
            else:
                built.append((d["name"], marker))
        elif base_markers is not None and marker not in base_markers:
            added.append((d["name"], marker))
        else:
            refused.append((d["name"], marker))

if not built and not added and not refused and not stale:
    print(f"gate-warm-check: warm: all {len(counted)} entries the image prepares are in {deps}")
    sys.exit(0)

lines = []
for name, marker in built:
    print(f"::warning title=gate image older than its entries::{name} is missing "
          f"({marker}): the environment step builds it in this job")
for name, marker in added:
    print(f"::error title=entry the image lacks::{name} is added by this change and the gate "
          f"image does not have it ({marker}): mark it job_built = true in tools/cts/deps.toml")
for name, marker in refused:
    print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
for name, marker in stale:
    print(f"::error title=cold gate machine::{name} is missing: expected {marker} "
          f"(job_built, not built on a pull request's machine)")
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
if added:
    print(f"gate-warm-check: {len(added)} entries this change adds to tools/cts/deps.toml are "
          f"missing and nothing in the job builds them: {' '.join(n for n, _ in added)}. Merged, "
          f"they would stop every gate job here until the image carried them, and the image is "
          f"captured only from a green job on main. Mark each `job_built = true` (the job builds "
          f"it until the image has it); this is the change's to fix, not the image's.")
    lines.append(f"\n### Entries this change adds that the image lacks: {len(added)}\n\n"
                 "Mark each `job_built = true` in `tools/cts/deps.toml` so the gate job builds it "
                 "until the image carries it:\n\n")
    lines += [f"- `{n}`: `{m}`\n" for n, m in added]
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
if stale:
    print(f"gate-warm-check: cold: this pull request's machine lacks {len(stale)} job-built "
          f"entries its base already has: {' '.join(n for n, _ in stale)}. A pull request's job "
          f"does not build them (one after another, 16-34 minutes); the job stops here. The "
          f"machine's image is older than these entries: the gate's `image` job on main (the "
          f"nightly, or a dispatch of the gate on main) makes the next generation. This is the "
          f"image's fault, not the change's.")
    lines.append(f"\n### Cold gate machine: {len(stale)} job-built entries missing on a pull request\n\n"
                 "A pull request's job does not build them; the gate's `image` job on main (the "
                 "nightly, or a dispatch of the gate on main) makes the next generation:\n\n")
    lines += [f"- `{n}`: `{m}`\n" for n, m in stale]
summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary:
    with open(summary, "a") as f:
        f.writelines(lines)
sys.exit(1 if added or refused or stale else 0)
PY
