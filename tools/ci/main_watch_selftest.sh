#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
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
# and --base on a repository of five commits, rec <- a <- b <- tip, and old
# before rec:
#   base-newest    passed runs of a and b: base=b (the fewest commits to the tip)
#   base-failed    only a failed run of b: the record's commit
#   base-older     a passed run of old, before the record: the record's commit
#   base-other     a passed run of a commit not on the way to the tip: the record's commit
#   base-pr        a passed pull request run of b: the record's commit
#   base-unreadable  not JSON: the record's commit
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
# --base, on a repository of its own
r="$d/repo"
git init -q "$r" && git -C "$r" config user.email selftest@invalid && git -C "$r" config user.name selftest &&
  git -C "$r" config commit.gpgsign false || exit 2
c() { git -C "$r" commit -q --allow-empty -m "$1" && git -C "$r" rev-parse HEAD; }
c_old=$(c old) c_rec=$(c rec) c_a=$(c a) c_b=$(c b) c_tip=$(c tip)
git -C "$r" checkout -q -b side "$c_rec" && c_side=$(c side) && git -C "$r" checkout -q -
runs() { # name sha:event:conclusion...
  local f="$d/$1.json" sep= x
  shift
  printf '{"workflow_runs":[' > "$f"
  for x in "$@"; do
    IFS=: read -r sha ev concl <<<"$x"
    printf '%s{"head_sha":"%s","head_branch":"main","event":"%s","conclusion":"%s"}' "$sep" "$sha" "$ev" "$concl" >> "$f"
    sep=,
  done
  printf ']}' >> "$f"
}
runs base-newest "$c_a:schedule:success" "$c_b:workflow_dispatch:success"
runs base-failed "$c_b:schedule:failure"
runs base-older "$c_old:schedule:success"
runs base-other "$c_side:schedule:success"
runs base-pr "$c_b:pull_request:success"
cp "$d/unreadable.json" "$d/base-unreadable.json"
expect_base() { # case expected-sha
  got=$(cd "$r" && python3 -I "$OLDPWD/tools/ci/main_watch.py" --base "$c_rec" --tip "$c_tip" --runs "$d/$1.json" 2>/dev/null)
  if [ "$got" = "base=$2" ]; then echo "ok   $1"; else echo "FAIL $1: expected base=$2, got '$got'"; fails=$((fails + 1)); fi
}
expect_base base-newest "$c_b"
expect_base base-failed "$c_rec"
expect_base base-older "$c_rec"
expect_base base-other "$c_rec"
expect_base base-pr "$c_rec"
expect_base base-unreadable "$c_rec"
[ "$fails" -eq 0 ] && { echo "main_watch selftest: ok"; exit 0; }
echo "main_watch selftest: $fails failed"
exit 1
