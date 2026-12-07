#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-warm-check.sh on the fixtures of
# tools/testdata/gate_warm_check/, with GAMMA as the entry the environment
# step builds: a warm layout (exit 0, one line); GAMMA missing (an image
# older than the entry: a warning, exit 0); BETA missing (nothing builds it:
# an error, exit 1); no layout at all; an ENTRY that is no board-less entry
# and no deps.toml (exit 2).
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
run() { # <layout> [deps.toml [ENTRY...]]: sets out, rc, sum
  local layout=$1 toml=${2-$fix/deps.toml}
  shift; [ $# -gt 0 ] && shift
  [ $# -gt 0 ] || set -- GAMMA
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

# 6. an ENTRY that is not a board-less entry: exit 2
run "$tmp/warm" "$fix/deps.toml" GAMMA NOSUCH BOARD_ONLY
[ "$rc" = 2 ] && ok "bad ENTRY: exit 2" || bad "bad ENTRY: exit $rc, wanted 2" "$out"
has "bad ENTRY: named" "NOSUCH BOARD_ONLY: not a board-less entry" "$out"

# 7. no deps.toml: exit 2, a clear message
run "$tmp/warm" "$tmp/no-such/deps.toml"
[ "$rc" = 2 ] && ok "no deps.toml: exit 2" || bad "no deps.toml: exit $rc, wanted 2" "$out"
has "no deps.toml: says so" "no readable deps.toml at $tmp/no-such/deps.toml" "$out"

# 8. the real deps.toml takes the list gate.yml passes (every name a board-less entry)
list=$(sed -n 's/^ *GATE_STEP_BUILDS: *//p' "$here/../../.github/workflows/gate.yml" | tr -d '"')
if [ -z "$list" ]; then
  bad "gate.yml: no GATE_STEP_BUILDS line"
else
  # shellcheck disable=SC2086  # the list is words
  run "$tmp/warm" "$here/../cts/deps.toml" $list
  [ "$rc" != 2 ] && ok "gate.yml's GATE_STEP_BUILDS are board-less entries of deps.toml" ||
    bad "gate.yml's GATE_STEP_BUILDS: exit 2" "$out"
fi

if [ "$fail" = 0 ]; then echo "gate_warm_check_selftest: PASS"; else echo "gate_warm_check_selftest: FAIL"; fi
exit "$fail"
