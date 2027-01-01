#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- did this gate machine's image prepare the dependency
# layout, decided in a second and without building anything.
#
#   tools/env/gate-warm-check.sh [--base-toml FILE] [--stamp SHA] [ENTRY...]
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
# A missing entry is one of three kinds:
#
# - One the environment step builds (marked job_built): a `::warning::` line
#   each and the job goes ahead. The image is older than the entry: a
#   generation is captured from a green job on main (yakogl-gate.yaml,
#   `refresh: main`), made by gate.yml's job `image` on the nightly, on a
#   dispatch and on every merge that changes tools/cts/deps.toml, so a merged
#   entry is missing only until the generation after its merge is captured.
#   On 2026-12-04 that was MP2_QEMU and DEQP_ES2_PROGRAMS (with
#   HOST_DEQP_CTS), 10-16 minutes of the step in every pull request's job.
#   Failing here would make every pull request red for the image's age, not
#   for its change (plan #374: a pull request that failed on it was red on
#   MESA_SHIM_WORK, merged that day), so it is a warning that names the
#   cause, in the log and in the step summary.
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
# --stamp SHA (the image job, after its builds) writes the stamp to
#   <layout>/.gate-generation when the layout is warm, so the captured image
#   carries it: one line, SHA (the commit the image job ran on) and
#   `deps.toml=<sha256>`, the hash of the dependency definitions the image
#   was built from. The stamp is a record of which image a machine started
#   from (tools/ci/host_notice.sh publishes it, the cold-machine refusal
#   names it); no machine is refused for it. The entries decide: an image's
#   age says nothing the missing entries do not, and the pool keeps captures
#   per server, so machines of one run start from different images
#   (issue #33911).
#
# Cold machine. When all of the job-built entries, or all but one, are missing
# (and at least two are, so a layout with one job-built entry keeps the rule
# above), the machine's image did not prepare them: the step would spend tens
# of minutes building from nothing (12 runs on 2026-12, 7 of 7 measured
# missing every one). It fails at once, before building, with one `::error
# title=cold gate machine::` naming each missing entry and the machine's image
# generation (the stamp's commit, or `unknown`); entries nothing builds that
# are missing too are named after them. A machine missing a single entry, or a
# smaller part of them, is a warning as before. Not with --stamp (the image job
# builds the entries itself).
#
# A board's tree a gate row names (deps_env.image_entries: DEQP_STAGE1) is in
# the image too, made by the image job (`deps-env.sh --build-image`). A job
# builds none of them (but the full run on main, for now: gate-env's input
# board-trees): a missing one is a `::warning::` line naming it, and
# the job goes ahead (the row is a gap; an image older than the tree is not
# the change's fault). With --stamp it is an `::error::`, exit 1 and no
# stamp: the image job must not leave a machine without it to be captured.
#
# Exit 0 (one line when every entry is present), 1 when an entry nothing
# builds is missing or the machine is cold (with --stamp, also a board's tree
# the image holds), 2 when deps.toml or the --base-toml
# cannot be read or an ENTRY is not one of the board-less entries.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cts=$(cd "$here/../cts" && pwd)
toml=${DEPS_TOML:-$cts/deps.toml}
if [ ! -r "$toml" ]; then
  echo "gate-warm-check: no readable deps.toml at $toml (DEPS_TOML or tools/cts/deps.toml): cannot tell which entries the image prepares" >&2
  exit 2
fi
base= stamp=
while [ $# -gt 0 ]; do
  case $1 in
    --base-toml)
      if [ $# -lt 2 ] || [ ! -r "$2" ]; then
        echo "gate-warm-check: --base-toml needs a readable file (got '${2-}')" >&2
        exit 2
      fi
      base=$2; shift 2 ;;
    --stamp)
      if [ $# -lt 2 ] || [ -z "$2" ]; then
        echo "gate-warm-check: --stamp needs the image job's commit" >&2
        exit 2
      fi
      stamp=$2; shift 2 ;;
    *) break ;;
  esac
done
export DEPS_TOML=$toml
exec python3 -I - "$cts" "$base" "$stamp" "$@" <<'PY'
import hashlib
import os
import sys
import tomllib

sys.path.insert(0, sys.argv[1])
import deps_env  # noqa: E402  (read only: the same layout and markers)

base_toml = sys.argv[2]
stamp = sys.argv[3]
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
built, added, refused = [], [], []
for d in counted:
    _, marker = deps_env.resolve(d, deps, "")
    if not os.path.exists(marker):
        if d["name"] in step_builds:
            built.append((d["name"], marker))
        elif base_markers is not None and marker not in base_markers:
            added.append((d["name"], marker))
        else:
            refused.append((d["name"], marker))

rows_lack = []
for d in deps_env.image_entries(all_deps):
    _, marker = deps_env.resolve(d, deps, d["board"])
    if not os.path.exists(marker):
        rows_lack.append((d["name"], marker))
for name, marker in rows_lack:
    print(f"::{'error' if stamp else 'warning'} title=gate image lacks a row's tree::{name} is "
          f"missing ({marker}): the gate rows that name ${name} are a gap on this machine. "
          f"gate.yml's job `image` makes it (tools/cts/deps-env.sh --build-image).")
if rows_lack and os.environ.get("GITHUB_STEP_SUMMARY"):
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
        f.write("### The gate image lacks a tree a row names\n\n")
        f.writelines(f"- `{n}`: `{m}`\n" for n, m in rows_lack)

STAMP = deps / ".gate-generation"
# the stamp found: "<commit> deps.toml=<sha256>", or one field (older images)
try:
    found = STAMP.read_text().split()
except OSError:
    found = []
have = found[0] if found else None
if not built and not added and not refused:
    if stamp and rows_lack:
        sys.exit(1)
    print(f"gate-warm-check: warm: all {len(counted)} entries the image prepares are in {deps}")
    if stamp:
        with open(deps_env.TOML, "rb") as f:
            defs = hashlib.sha256(f.read()).hexdigest()
        STAMP.write_text(f"{stamp} deps.toml={defs}\n")
        print(f"gate-warm-check: generation {stamp} (deps.toml={defs}) written to {STAMP}")
    sys.exit(0)

total_built = len({d["name"] for d in counted} & step_builds)
if not stamp and len(built) >= 2 and len(built) >= total_built - 1:
    gen = have or "unknown"
    for name, marker in built:
        print(f"::error title=cold gate machine::{name} is missing: expected {marker} "
              f"(image generation {gen})")
    for name, marker in added:
        print(f"::error title=entry the image lacks::{name} is added by this change and the gate "
              f"image does not have it ({marker}): mark it job_built = true in tools/cts/deps.toml")
    for name, marker in refused:
        print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
    print(f"gate-warm-check: cold machine: {len(built)} of the {total_built} job-built entries are "
          f"missing ({' '.join(n for n, _ in built)}); this machine's image generation is {gen}. "
          f"Its image did not prepare them; building them here would take tens of minutes. "
          f"The job stops here and is rerun on another machine.")
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
            f.write(f"### Cold gate machine: {len(built)} of {total_built} job-built entries missing\n\n"
                    f"Image generation: `{gen}`. Missing:\n\n")
            f.writelines(f"- `{n}`: `{m}`\n" for n, m in built)
    sys.exit(1)

lines = []
for name, marker in built:
    print(f"::warning title=gate image older than its entries::{name} is missing "
          f"({marker}): the environment step builds it in this job")
for name, marker in added:
    print(f"::error title=entry the image lacks::{name} is added by this change and the gate "
          f"image does not have it ({marker}): mark it job_built = true in tools/cts/deps.toml")
for name, marker in refused:
    print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
if built:
    msg = (f"gate-warm-check: {len(built)} of {len(counted)} entries are missing and the "
           f"environment step builds them in this job: {' '.join(n for n, _ in built)}. The image "
           f"is older than these entries: gate.yml's job `image` makes the next generation on a "
           f"merge that changes tools/cts/deps.toml, on the nightly and on a dispatch on main "
           f"(tools/env/yakogl-gate.yaml, refresh: main); until it is captured every machine "
           f"builds them.")
    print(msg)
    lines.append(f"### Gate image older than its entries: {len(built)} built in this job\n\n"
                 "gate.yml's job `image` makes the next generation on a merge that changes "
                 "`tools/cts/deps.toml`, on the nightly and on a dispatch on main "
                 "(`tools/env/yakogl-gate.yaml`, `refresh: main`); until it is captured every "
                 "machine builds these in the environment step:\n\n")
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
summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary:
    with open(summary, "a") as f:
        f.writelines(lines)
sys.exit(1 if added or refused or (stamp and rows_lack) else 0)
PY
