#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/ci/main_watch.py
#
# Pins tools/ci/main_watch.py (the skip-when-unchanged step of
# .github/workflows/main-watch.yml) on fixture answers of the API:
#   passed-gate    a nightly success of the tip: run=false
#   passed-watch   a main-watch success of the tip: run=false
#   dispatch       a run by hand counts too
#   other-sha      a success of an older commit: run=true
#   pull-request   a success of a pull request run with the tip's sha: run=true
#   other-branch   a success on another branch: run=true
#   failed         a failed run of the tip: run=true
#   none           no run at all: run=true
#   unreadable     a file that is not JSON: run=true (never hide a red main)
set -u
cd "$(dirname "$0")/../.." || exit 2
d=$(mktemp -d "${TMPDIR:-/tmp}/main-watch.XXXXXX") || exit 2
trap 'rm -rf "$d"' EXIT
tip=1111111111111111111111111111111111111111
old=2222222222222222222222222222222222222222
fixture() { # name sha branch event conclusion
  printf '{"workflow_runs":[{"head_sha":"%s","head_branch":"%s","event":"%s","conclusion":"%s"}]}' "$2" "$3" "$4" "$5" > "$d/$1.json"
}
fixture passed-gate "$tip" main schedule success
fixture passed-watch "$tip" main schedule success
fixture dispatch "$tip" main workflow_dispatch success
fixture other-sha "$old" main schedule success
fixture pull-request "$tip" main pull_request success
fixture other-branch "$tip" feature schedule success
fixture failed "$tip" main schedule failure
echo '{"workflow_runs":[]}' > "$d/none.json"
echo 'not json' > "$d/unreadable.json"
fails=0
expect() { # case expected
  got=$(python3 -I tools/ci/main_watch.py --tip "$tip" --runs "$d/$1.json" 2>/dev/null)
  if [ "$got" = "run=$2" ]; then echo "ok   $1: run=$2"; else echo "FAIL $1: expected run=$2, got '$got'"; fails=$((fails + 1)); fi
}
expect passed-gate false
expect passed-watch false
expect dispatch false
expect other-sha true
expect pull-request true
expect other-branch true
expect failed true
expect none true
expect unreadable true
# a success in one of two answers is enough
got=$(python3 -I tools/ci/main_watch.py --tip "$tip" --runs "$d/failed.json" --runs "$d/passed-gate.json" 2>/dev/null)
[ "$got" = run=false ] && echo "ok   two answers" || { echo "FAIL two answers: '$got'"; fails=$((fails + 1)); }
# no tip: run
got=$(env -u GITHUB_SHA python3 -I tools/ci/main_watch.py --runs "$d/passed-gate.json" 2>/dev/null)
[ "$got" = run=true ] && echo "ok   no tip" || { echo "FAIL no tip: '$got'"; fails=$((fails + 1)); }
[ "$fails" -eq 0 ] && { echo "main_watch selftest: ok"; exit 0; }
echo "main_watch selftest: $fails failed"
exit 1
