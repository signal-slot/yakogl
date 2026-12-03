#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-deps.sh -- the dependency entries of a gate job's machine: make the
# ones its image lacks, and say loudly that it had to.
#
#   tools/env/gate-deps.sh NAME...    a gate job (.github/workflows/gate.yml):
#                                     the entries the job may make itself
#   tools/env/gate-deps.sh --warm     the image's job (gate-warm.yml): every
#                                     entry of the gate's set
#
# A gate machine starts from the pool's image (tools/env/yakogl-gate.yaml),
# which holds the dependency layout, so here every entry is "present" and the
# run takes a second. An entry the image lacks is cold: it is built here
# (tools/cts/deps-env.sh --build --fail-fast), on every job's machine again,
# until the image has it. That cost nobody saw: from 2026-11-23 to 2026-12-03
# every job built MP2_QEMU, and from 2026-11-28 HOST_DEQP_CTS and
# DEQP_ES2_PROGRAMS too, 553 to 1,650 s of each of 34 jobs looked at (median
# 920 s), because the image is captured from a green job on main and no
# nightly was green after 2026-11-19 (docs/ci.md 3.10). So:
#
# - A cold entry that is built is a `::warning` annotation on the run (and a
#   line of the job's summary) that names the entries and their seconds. The
#   job goes on: failing it would fail every pull request until the image is
#   made again, for a cause that is not the pull request's.
# - A build that fails ends the step at once, as an `::error` annotation,
#   with the build's own output and the command that ended it above its
#   "failed" line (deps-env.sh). The entries after it are not tried: on
#   2026-12-01 seven jobs went on to build QEMU after HOST_DEQP_CTS had
#   failed and reported the failure 28 to 63 minutes into the job.
# - --warm makes every entry (--build-missing) and reports what it built as a
#   `::notice`: there a build is the purpose. The job that runs it on main is
#   the one the next image is captured from.
#
# Exit status: 0 every entry is there; 1 one could not be made; 2 usage.
set -u
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
DEPS_ENV=$HERE/../cts/deps-env.sh

usage() { sed -n '5,11p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2; exit 2; }
warm=0
case "${1-}" in
  '' | -h | --help) usage ;;
  --warm) warm=1; [ $# -eq 1 ] || usage ;;
  -*) usage ;;
esac

# Mesa's build (PCO_SPM_LOAD_CAPTURE, PCO_SHC) runs clang and llvm-spirv.
for d in /usr/lib/llvm/23/bin /usr/lib/llvm-21/bin; do
  if [ -d "$d" ]; then PATH="$d:$PATH"; fi
done
export PATH

out=$(mktemp "${TMPDIR:-/tmp}/gate-deps.XXXXXX") || exit 1
trap 'rm -f "$out"' EXIT
host=$(hostname)
start=$SECONDS
if [ "$warm" -eq 1 ]; then
  "$DEPS_ENV" --build-missing --fail-fast 2>&1 | tee "$out"
else
  "$DEPS_ENV" --build --fail-fast "$@" 2>&1 | tee "$out"
fi
rc=${PIPESTATUS[0]}
secs=$((SECONDS - start))

# "NAME 412 s, NAME 95 s" of the entries built here: deps-env.sh's "built"
# lines, each with the seconds of its "end" line.
built=$(awk '
  $2 == "end" && $4 == "exit" { s[$3] = $6 }
  $1 == "built" { printf "%s%s %s s", n++ ? ", " : "", $2, ($2 in s) ? s[$2] : "?" }
' "$out")
count=$(grep -c '^built ' "$out")

# say <kind> <title> <text>: an annotation of the run, and a line of the job's
# summary where there is one.
say() {
  echo "::$1 title=$2::$3"
  if [ -n "${GITHUB_STEP_SUMMARY-}" ]; then
    printf '**%s** (%s): %s\n\n' "$2" "$1" "$3" >> "$GITHUB_STEP_SUMMARY"
  fi
}

if [ "$rc" -ne 0 ]; then
  bad=$(sed -n 's/^deps-env\.sh: not made: //p' "$out")
  say error "gate dependencies" "$host could not make ${bad:-its dependency entries} (deps-env.sh exit $rc, after $secs s${built:+; built before it: $built}). The build's own output and the command that ended it stand above its \"failed\" line in this step's log. The image lacks the entry; this is not the pull request's code (docs/ci.md 3.10)."
  exit 1
fi
if [ "$count" -eq 0 ]; then
  echo "gate-deps: warm: every entry was in the image ($secs s)"
elif [ "$warm" -eq 1 ]; then
  say notice "gate image warmed" "$host built $count dependency entr$([ "$count" -eq 1 ] && echo y || echo ies) the image lacked ($built; $secs s in all). A green job on main is the image's next generation, so later jobs start with them."
else
  say warning "cold gate machine" "$host built $count dependency entr$([ "$count" -eq 1 ] && echo y || echo ies) its image lacks ($built; $secs s in all). Every gate job pays this again until the image is warmed: the gate-warm workflow on main makes the image's next generation (docs/ci.md 3.10)."
fi
exit 0
