#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-warm-check.sh -- did this gate machine's image prepare the dependency
# layout, decided in a second and without building anything.
#
#   tools/env/gate-warm-check.sh [--pull-request] [--base-toml FILE] [--generations LIST] [--stamp SHA] [ENTRY...]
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
# The image's generation. A job-built entry missing is a warning only when
# the machine's image is a current generation: then the entry is younger
# than the image and the step builds it (minutes, the list above). A machine
# from an image that predates the last green image jobs, or from one that
# never recorded its generation, lacks the entries for another reason (a
# host that kept an old copy of the image: four pull-request runs spent
# 16-34 minutes building MP2_QEMU, HOST_DEQP_CTS and the dEQP corpora in the
# environment step on 2026-12-22/23, issue #32502), and there each missing
# job-built entry is a `::error title=stale gate image::` naming it and its
# marker, exit 1, in a second instead of tens of minutes of builds.
#
# --stamp SHA (the image job, after its builds) writes the stamp to
#   <layout>/.gate-generation when the layout is warm, so the captured image
#   carries it: one line, SHA (the commit the image job ran on) and
#   `deps.toml=<sha256>`, the hash of the dependency definitions the image
#   was built from. Only the first field is the generation that is judged;
#   the hash is printed with it, so a log tells an image whose definitions
#   differ from the tree's at a glance. A stamp of one field (written before
#   the hash) reads the same.
# --generations LIST (the jobs that start from the image) is the commits of
#   the last green image jobs (tools/env/gate_generations.py), separated by
#   white space. Empty (the API could not be read, or the last green image
#   jobs predate the stamp, so a current image records none): the
#   generation is not checked and a `::warning::` says so; the missing
#   job-built entries stay warnings as before. Given, one line names the
#   machine's stamp, the current generations and whether it is one of them,
#   warm or not (a stale but warm machine costs nothing and is not stopped:
#   failing it would make a pull request red for the image's age).
#
# --pull-request (a pull request's job, .github/actions/gate-env): an entry
#   the image should hold is never built in the job, whatever the
#   generation: each missing one, job-built or not, is a `::error title=cold
#   gate machine::` naming it and its marker, and the line after them says
#   what the generation is (stale, current, or unknown when --generations is
#   empty or not given), exit 1 in a second. Unknown never means rebuild: on
#   2026-12-25 (plan #374, c6-remeasure2) a pull request's job with entries
#   missing and the generation unknown went on to build them, the 30-60
#   minute path. The one exception is a job-built entry this change adds
#   itself (its marker is in no board-less entry of --base-toml): no image
#   can hold it before the merge, so it stays a warning and the step builds
#   it, as above. The nightly, a dispatch, main-watch and the image job pass
#   no --pull-request and build as before. A warm machine passes as before.
#
# Exit 0 (one line when every entry is present, after the stamp line with
# --generations), 1 when an entry nothing builds is missing or a job-built
# one on a stale image, 2 when deps.toml or the --base-toml cannot be read or
# an ENTRY is not one of the board-less entries.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cts=$(cd "$here/../cts" && pwd)
toml=${DEPS_TOML:-$cts/deps.toml}
if [ ! -r "$toml" ]; then
  echo "gate-warm-check: no readable deps.toml at $toml (DEPS_TOML or tools/cts/deps.toml): cannot tell which entries the image prepares" >&2
  exit 2
fi
base= gens=- stamp= pr=
while [ $# -gt 0 ]; do
  case $1 in
    --pull-request) pr=1; shift ;;
    --base-toml)
      if [ $# -lt 2 ] || [ ! -r "$2" ]; then
        echo "gate-warm-check: --base-toml needs a readable file (got '${2-}')" >&2
        exit 2
      fi
      base=$2; shift 2 ;;
    --generations)
      [ $# -ge 2 ] || { echo "gate-warm-check: --generations needs a list (may be empty)" >&2; exit 2; }
      gens=" $2"; shift 2 ;;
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
exec python3 -I - "$cts" "$base" "$gens" "$stamp" "$pr" "$@" <<'PY'
import hashlib
import os
import sys
import tomllib

sys.path.insert(0, sys.argv[1])
import deps_env  # noqa: E402  (read only: the same layout and markers)

base_toml = sys.argv[2]
# "-": not asked; " <list>": asked, the list possibly empty
generations = None if sys.argv[3] == "-" else sys.argv[3].split()
stamp = sys.argv[4]
pull_request = sys.argv[5] == "1"
named = sys.argv[6:]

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

STAMP = deps / ".gate-generation"
# the stamp found: "<commit> deps.toml=<sha256>", or one field (older images)
try:
    found = " ".join(STAMP.read_text().split()) or None
except OSError:
    found = None
have = found.split()[0] if found else None
if generations is not None:
    state = ("not judged (the current generations are not known)" if not generations
             else "current" if have in generations else "not one of them")
    print(f"gate-warm-check: this machine's image stamp: {found or f'none ({STAMP} is missing)'}; "
          f"the last green image jobs ran on {' '.join(generations) or '(unknown)'}: {state}")
if not built and not added and not refused:
    print(f"gate-warm-check: warm: all {len(counted)} entries the image prepares are in {deps}")
    if stamp:
        with open(deps_env.TOML, "rb") as f:
            defs = hashlib.sha256(f.read()).hexdigest()
        STAMP.write_text(f"{stamp} deps.toml={defs}\n")
        print(f"gate-warm-check: generation {stamp} (deps.toml={defs}) written to {STAMP}")
    sys.exit(0)

lines = []
stale = []
cold = []  # a pull request's job: job-built entries the image should have held
if pull_request:
    # only an entry this change adds can be missing from a sound image
    own = [(n, m) for n, m in built if base_markers is not None and m not in base_markers]
    cold = [b for b in built if b not in own]
    built = own
    if cold:
        state = ("unknown (tools/env/gate_generations.py says why above)" if not generations
                 else "current" if have in generations
                 else f"stale: {f'generation {found}' if found else f'no generation ({STAMP} is missing)'}, "
                      f"the last green image jobs ran on {' '.join(generations)}")
        for name, marker in cold:
            print(f"::error title=cold gate machine::{name} is missing: expected {marker}")
        print(f"gate-warm-check: cold: {len(cold)} entries the image should hold are missing in "
              f"{deps}: {' '.join(n for n, _ in cold)}; the image's generation is {state}. A pull "
              f"request's job never builds them (tens of minutes, plan #374 c6), whatever the "
              f"generation; the job stops here. A current image has them: gate.yml's job `image` "
              f"makes it (tools/env/yakogl-gate.yaml, refresh: main).")
        lines.append(f"### Cold gate machine: {len(cold)} entries the image should hold are missing\n\n"
                     f"The image's generation is {state}. A pull request's job does not build "
                     f"them. Missing:\n\n")
        lines += [f"- `{n}`: `{m}`\n" for n, m in cold]
if built and generations is not None and not pull_request:
    if not generations:
        print("::warning title=gate image generation unknown::the current image generations are "
              "not known (tools/env/gate_generations.py says why above: the API could not be read, "
              "or the last green image jobs predate the generation stamp); the missing "
              "job-built entries are built without knowing whether this machine's image is current")
    elif have not in generations:
        stale, built = built, []
        what = f"generation {found}" if found else f"no generation ({STAMP} is missing)"
        for name, marker in stale:
            print(f"::error title=stale gate image::{name} is missing: expected {marker}")
        print(f"gate-warm-check: stale: this machine's image has {what}, the last green image "
              f"jobs ran on {' '.join(generations)}; {len(stale)} job-built entries are missing: "
              f"{' '.join(n for n, _ in stale)}. A current image has them; building them here "
              f"would take tens of minutes. This is the host's copy of the image (connected), not "
              f"the change; the job stops here.")
        lines.append(f"### Stale gate image: {len(stale)} job-built entries missing\n\n"
                     f"This machine's image has {what}; the last green `image` jobs ran on "
                     f"{', '.join(f'`{g}`' for g in generations)}. Missing:\n\n")
        lines += [f"- `{n}`: `{m}`\n" for n, m in stale]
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
sys.exit(1 if added or refused or stale or cold else 0)
PY
