#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-warm-check.sh on the fixtures of
# tools/testdata/gate_warm_check/: a warm layout (exit 0), the same layout
# missing one entry (exit 1, the entry and its path named, the step summary
# written), and no deps.toml (exit 2 with a clear message).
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
run() { # <layout> [deps.toml]: sets out, rc
  out=$(env -u CCFARM_DEPS_DIR CONNECTED_DEPS_DIR="$1" DEPS_TOML="${2-$fix/deps.toml}" \
    GITHUB_STEP_SUMMARY="$tmp/summary.md" "$check_sh" 2>&1)
  rc=$?
}

cp -r "$fix/warm" "$tmp/warm"

# 1. warm: exit 0, one line
: > "$tmp/summary.md"
start=$(date +%s)
run "$tmp/warm"
took=$(($(date +%s) - start))
[ "$rc" = 0 ] && ok "warm: exit 0" || bad "warm: exit $rc, wanted 0" "$out"
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] && ok "warm: one line" || bad "warm: wanted one line" "$out"
has "warm: counts four entries" "all 4 entries" "$out"
[ ! -s "$tmp/summary.md" ] && ok "warm: no summary" || bad "warm: wrote a summary" "$(cat "$tmp/summary.md")"
[ "$took" -lt 10 ] && ok "warm: ${took} s (< 10 s)" || bad "warm: took ${took} s"

# 2. one entry missing: exit 1, the entry and its path named
cp -r "$fix/warm" "$tmp/cold"
rm "$tmp/cold/beta/bin/beta"
: > "$tmp/summary.md"
run "$tmp/cold"
[ "$rc" = 1 ] && ok "missing: exit 1" || bad "missing: exit $rc, wanted 1" "$out"
has "missing: ::error:: names BETA and its path" \
  "::error title=cold gate machine::BETA is missing: expected $tmp/cold/beta/bin/beta" "$out"
[ "$(printf '%s\n' "$out" | grep -c '::error')" = 1 ] && ok "missing: one ::error:: line" ||
  bad "missing: wanted one ::error:: line" "$out"
has "missing: the image's fault" "the image's fault" "$out"
case "$out" in *ALPHA*|*MALI_CSFFW*|*BOARD_ONLY*) bad "missing: names an entry that is not missing" "$out" ;;
  *) ok "missing: names no other entry" ;; esac
has "missing: step summary lists BETA" "- \`BETA\`: \`$tmp/cold/beta/bin/beta\`" "$(cat "$tmp/summary.md")"

# 3. no layout at all (a machine from an image that prepared nothing): every entry
run "$tmp/nowhere"
[ "$rc" = 1 ] && ok "no layout: exit 1" || bad "no layout: exit $rc, wanted 1" "$out"
has "no layout: 3 of 4" "3 of 4 entries" "$out"

# 4. no deps.toml: exit 2, a clear message
run "$tmp/warm" "$tmp/no-such/deps.toml"
[ "$rc" = 2 ] && ok "no deps.toml: exit 2" || bad "no deps.toml: exit $rc, wanted 2" "$out"
has "no deps.toml: says so" "no readable deps.toml at $tmp/no-such/deps.toml" "$out"

if [ "$fail" = 0 ]; then echo "gate_warm_check_selftest: PASS"; else echo "gate_warm_check_selftest: FAIL"; fi
exit "$fail"
