#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-warm-check.sh on the fixtures of
# tools/testdata/gate_warm_check/, where deps.toml marks GAMMA job_built (the
# entry the environment step builds): a warm layout (exit 0, one line); GAMMA
# missing (an image older than the entry: a warning, exit 0); BETA missing
# (nothing builds it: an error, exit 1); no layout at all; an ENTRY that is
# no board-less entry and no deps.toml (exit 2); with --base-toml, an entry
# the change adds or moves told from the image's fault; with --pull-request,
# a job-built entry the base has and the machine lacks stops the job (exit 1,
# every missing entry named, the machine called cold) while one the change
# adds is still built; and gate.yml reading the marks from the tree, never a
# list of its own.
set -u
here=$(cd "$(dirname "$0")" && pwd)
check_sh=$here/gate-warm-check.sh
fix=$here/../testdata/gate_warm_check
tmp=$(mktemp -d) || exit 2
trap 'rm -rf "$tmp"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; [ -z "${2-}" ] || printf '%s\n' "$2"; fail=1; }
has() { # <what> <expected substring> <text>
  case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in:" "$3" ;; esac
}
hasnt() { # <what> <unwanted substring> <text>
  case "$3" in *"$2"*) bad "$1: did not want '$2' in:" "$3" ;; *) ok "$1" ;; esac
}
run() { # <layout> [deps.toml [ARG...]]: sets out, rc, sum
  local layout=$1 toml=${2-$fix/deps.toml}
  shift; [ $# -gt 0 ] && shift
  : > "$tmp/summary.md"
  out=$(env -u CCFARM_DEPS_DIR CONNECTED_DEPS_DIR="$layout" DEPS_TOML="$toml" \
    GITHUB_STEP_SUMMARY="$tmp/summary.md" "$check_sh" "$@" 2>&1)
  rc=$?
  sum=$(cat "$tmp/summary.md")
}
# A layout where every entry the image prepares is present (made here: the
# markers are empty files, the fixture's deps.toml names them).
layout() {
  rm -rf "${tmp:?}/$1"
  mkdir -p "$tmp/$1/alpha" "$tmp/$1/beta/bin" "$tmp/$1/gamma"
  touch "$tmp/$1/alpha/ready" "$tmp/$1/beta/bin/beta" "$tmp/$1/gamma/ready"
}

# 1. warm: exit 0, one line, no summary
layout warm
start=$(date +%s)
run "$tmp/warm"
took=$(($(date +%s) - start))
[ "$rc" = 0 ] && ok "warm: exit 0" || bad "warm: exit $rc, wanted 0" "$out"
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] && ok "warm: one line" || bad "warm: wanted one line" "$out"
has "warm: counts five entries (the board's left out)" "all 5 entries" "$out"
[ -z "$sum" ] && ok "warm: no summary" || bad "warm: wrote a summary" "$sum"
[ "$took" -lt 10 ] && ok "warm: ${took} s (< 10 s)" || bad "warm: took ${took} s"

# 2. the step's own entry missing (the image is older than it): a warning, exit 0
layout old
rm "$tmp/old/gamma/ready"
run "$tmp/old"
[ "$rc" = 0 ] && ok "older image: exit 0 (the step builds it)" || bad "older image: exit $rc, wanted 0" "$out"
has "older image: ::warning:: names GAMMA and its path" \
  "::warning title=gate image older than its entries::GAMMA is missing ($tmp/old/gamma/ready)" "$out"
hasnt "older image: no ::error::" "::error" "$out"
has "older image: names the cause" "refresh: main" "$out"
has "older image: step summary lists GAMMA" "- \`GAMMA\`: \`$tmp/old/gamma/ready\`" "$sum"

# 3. an entry nothing in the job builds: an error, exit 1
layout cold
rm "$tmp/cold/beta/bin/beta"
run "$tmp/cold"
[ "$rc" = 1 ] && ok "cold: exit 1" || bad "cold: exit $rc, wanted 1" "$out"
has "cold: ::error:: names BETA and its path" \
  "::error title=cold gate machine::BETA is missing: expected $tmp/cold/beta/bin/beta" "$out"
[ "$(printf '%s\n' "$out" | grep -c '::error')" = 1 ] && ok "cold: one ::error:: line" ||
  bad "cold: wanted one ::error:: line" "$out"
has "cold: the image's fault" "the image's fault" "$out"
hasnt "cold: no warning" "::warning" "$out"
case "$out" in *ALPHA*|*GAMMA*|*BOARD_ONLY*) bad "cold: names an entry that is not missing" "$out" ;;
  *) ok "cold: names no other entry" ;; esac
has "cold: step summary lists BETA" "- \`BETA\`: \`$tmp/cold/beta/bin/beta\`" "$sum"

# 4. both kinds: exit 1, a warning for GAMMA and an error for BETA
rm "$tmp/cold/gamma/ready"
run "$tmp/cold"
[ "$rc" = 1 ] && ok "both: exit 1" || bad "both: exit $rc, wanted 1" "$out"
has "both: GAMMA a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
has "both: BETA an error" "::error title=cold gate machine::BETA" "$out"

# 5. no layout at all: three errors (ALPHA, BETA, SCRATCH), one warning (GAMMA)
run "$tmp/nowhere"
[ "$rc" = 1 ] && ok "no layout: exit 1" || bad "no layout: exit $rc, wanted 1" "$out"
[ "$(printf '%s\n' "$out" | grep -c '::error')" = 3 ] && ok "no layout: three ::error:: lines" ||
  bad "no layout: wanted three ::error:: lines" "$out"
has "no layout: one built in the job" "1 of 5 entries are missing" "$out"

# 6. an ENTRY that is not a board-less entry: exit 2 (a workflow file from
# before the marks passes its list as ENTRY...)
run "$tmp/warm" "$fix/deps.toml" GAMMA NOSUCH BOARD_ONLY
[ "$rc" = 2 ] && ok "bad ENTRY: exit 2" || bad "bad ENTRY: exit $rc, wanted 2" "$out"
has "bad ENTRY: named" "NOSUCH BOARD_ONLY: not a board-less entry" "$out"

# 7. no deps.toml: exit 2, a clear message
run "$tmp/warm" "$tmp/no-such/deps.toml"
[ "$rc" = 2 ] && ok "no deps.toml: exit 2" || bad "no deps.toml: exit $rc, wanted 2" "$out"
has "no deps.toml: says so" "no readable deps.toml at $tmp/no-such/deps.toml" "$out"

# 8. ENTRY... are job-built too: BETA named (a workflow file's own list) is a warning
layout named
rm "$tmp/named/beta/bin/beta"
run "$tmp/named" "$fix/deps.toml" BETA
[ "$rc" = 0 ] && ok "named ENTRY: exit 0 (built in the job)" || bad "named ENTRY: exit $rc, wanted 0" "$out"
has "named ENTRY: BETA a warning" "::warning title=gate image older than its entries::BETA" "$out"

# 9. --base-toml: BETA, which the change adds and nothing builds, is the change's
# to fix (exit 1, named as such); GAMMA, added and marked, stays a warning
layout added
rm "$tmp/added/beta/bin/beta" "$tmp/added/gamma/ready"
run "$tmp/added" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 1 ] && ok "added: exit 1" || bad "added: exit $rc, wanted 1" "$out"
has "added: ::error:: names BETA as the change's" \
  "::error title=entry the image lacks::BETA is added by this change" "$out"
has "added: says to mark it" "Mark each \`job_built = true\`" "$out"
hasnt "added: not the image's fault" "the image's fault" "$out"
has "added: GAMMA (marked) a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
has "added: step summary lists BETA" "- \`BETA\`: \`$tmp/added/beta/bin/beta\`" "$sum"
# an entry the change moves to a new marker counts as the change's too
layout moved
rm "$tmp/moved/alpha/ready"
run "$tmp/moved" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 1 ] && has "moved: ALPHA (a new marker) is the change's" \
  "::error title=entry the image lacks::ALPHA" "$out" || bad "moved: exit $rc, wanted 1" "$out"
# an entry the base has at the same marker is the image's fault
layout same
rm "$tmp/same/beta/bin/beta"
run "$tmp/same" "$fix/deps.toml" --base-toml "$fix/deps.toml"
[ "$rc" = 1 ] && has "same marker in the base: the image's fault" \
  "::error title=cold gate machine::BETA" "$out" || bad "same: exit $rc, wanted 1" "$out"
# a warm layout passes with a base too, and an unreadable base is exit 2
run "$tmp/warm" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 0 ] && ok "warm with a base: exit 0" || bad "warm with a base: exit $rc" "$out"
run "$tmp/warm" "$fix/deps.toml" --base-toml "$tmp/no-such-base.toml"
[ "$rc" = 2 ] && has "no base file: exit 2, says so" "--base-toml needs a readable file" "$out" ||
  bad "no base file: exit $rc, wanted 2" "$out"

# 10. --pull-request: a cold pull request's machine stops at once. GAMMA
# (job_built, and the base has it at the same marker) and BETA missing: exit
# 1, both named, the machine called cold, no warning that the step builds it.
layout prcold
rm "$tmp/prcold/gamma/ready" "$tmp/prcold/beta/bin/beta"
start=$(date +%s)
run "$tmp/prcold" "$fix/deps.toml" --pull-request --base-toml "$fix/deps.toml"
took=$(($(date +%s) - start))
[ "$rc" = 1 ] && ok "pull request, cold: exit 1" || bad "pull request, cold: exit $rc, wanted 1" "$out"
has "pull request, cold: ::error:: names GAMMA" "::error title=cold gate machine::GAMMA is missing: expected $tmp/prcold/gamma/ready" "$out"
has "pull request, cold: ::error:: names BETA" "::error title=cold gate machine::BETA is missing: expected $tmp/prcold/beta/bin/beta" "$out"
has "pull request, cold: the machine is called cold" "gate-warm-check: cold: this pull request's machine lacks" "$out"
has "pull request, cold: the summary line names GAMMA" "entries its base already has: GAMMA." "$out"
hasnt "pull request, cold: no 'builds it in this job'" "::warning" "$out"
has "pull request, cold: step summary lists GAMMA" "- \`GAMMA\`: \`$tmp/prcold/gamma/ready\`" "$sum"
[ "$took" -lt 10 ] && ok "pull request, cold: ${took} s (< 10 s)" || bad "pull request, cold: took ${took} s"
# without a base, every missing job-built entry is the machine's
layout prnobase
rm "$tmp/prnobase/gamma/ready"
run "$tmp/prnobase" "$fix/deps.toml" --pull-request
[ "$rc" = 1 ] && has "pull request, no base: GAMMA an error" "::error title=cold gate machine::GAMMA" "$out" ||
  bad "pull request, no base: exit $rc, wanted 1" "$out"
# GAMMA added by the change (the base lacks it): no image can hold it, the job
# builds it, a warning and exit 0, with the options in either order
layout pradded
rm "$tmp/pradded/gamma/ready"
run "$tmp/pradded" "$fix/deps.toml" --base-toml "$fix/base-deps.toml" --pull-request
[ "$rc" = 0 ] && ok "pull request, the change's own job-built entry: exit 0" ||
  bad "pull request, the change's own job-built entry: exit $rc, wanted 0" "$out"
has "pull request, the change's own job-built entry: a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
# warm with --pull-request: exit 0
run "$tmp/warm" "$fix/deps.toml" --pull-request --base-toml "$fix/deps.toml"
[ "$rc" = 0 ] && ok "pull request, warm: exit 0" || bad "pull request, warm: exit $rc" "$out"
# the action passes --pull-request on a pull request's run only
act=$here/../../.github/actions/gate-env/action.yml
grep -Eq 'tools/env/gate-warm-check\.sh --pull-request --base-toml "\$RUNNER_TEMP/base-deps\.toml"$' "$act" &&
  ok "gate-env: a pull request's warm check passes --pull-request" ||
  bad "gate-env: a pull request's warm check must pass --pull-request" "$(grep -n gate-warm-check.sh "$act")"

# 11. gate.yml keeps no list of its own: its warm checks and builds read the
# marks of the tree being tested (a workflow file older than the tree then
# cannot disagree with it, Land #26259), and the real deps.toml's marks load
# The environment steps live in one composite action (gate-env), shared by
# gate.yml and main-watch.yml; the checks read the workflow and the action.
gy=$tmp/gate-yml
cat "$here/../../.github/workflows/gate.yml" "$here/../../.github/actions/gate-env/action.yml" > "$gy"
gate=$(cat "$gy")
hasnt "gate.yml: no GATE_STEP_BUILDS list" "GATE_STEP_BUILDS" "$gate"
grep -q 'deps-env\.sh --build ' "$gy" && bad "gate.yml: a --build with its own names" "$(grep -n 'deps-env\.sh --build ' "$gy")" ||
  ok "gate.yml: no --build with its own names"
[ "$(grep -c 'tools/cts/deps-env\.sh --build-job$' "$here/../../.github/actions/gate-env/action.yml")" -eq 1 ] &&
  [ "$(grep -c 'uses: \./\.github/actions/gate-env$' "$here/../../.github/workflows/gate.yml")" -ge 2 ] &&
  ok "gate.yml: check and image build the marked entries through the one action" ||
  bad "gate.yml: check and image must both use the action, which holds --build-job"
grep -Eq 'tools/env/gate-warm-check\.sh( --pull-request --base-toml "\$RUNNER_TEMP/base-deps\.toml")?$' "$gy" &&
  ! grep -Eq 'gate-warm-check\.sh [^-]' "$gy" &&
  ok "gate.yml: the warm check is given no list" || bad "gate.yml: the warm check is given a list" "$(grep -n gate-warm-check.sh "$gy")"
run "$tmp/warm" "$here/../cts/deps.toml"
[ "$rc" != 2 ] && ok "the real deps.toml's job_built marks load" || bad "the real deps.toml: exit 2" "$out"

if [ "$fail" = 0 ]; then echo "gate_warm_check_selftest: PASS"; else echo "gate_warm_check_selftest: FAIL"; fi
exit "$fail"
