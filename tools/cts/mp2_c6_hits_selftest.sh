#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of mp2-c6-hits.sh: a small git repository under $TMPDIR with a fixture
# class (RFC 5737 address in a plan log) that must pass, an unclassified fake
# address in a plan path that must fail, and a hit outside the plan paths that is
# reported but must not fail. Only TEST-NET addresses and example names.
set -u
here=$(cd "$(dirname "$0")" && pwd)
chk=$here/mp2-c6-hits.sh
t=$(mktemp -d "${TMPDIR:-/tmp}/mp2-c6-selftest.XXXXXX") || exit 2
trap 'rm -rf "$t"' EXIT
fail=0
ok()  { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

cd "$t" && git init -q . && git config user.email t@example.invalid && git config user.name t || exit 2
mkdir -p tools/cts/log/2026-11-mp2-x other
echo base > tools/cts/mp2-base.txt
git add -A && git commit -qm base && base=$(git rev-parse HEAD)

# 1: only fixture-class hits in the plan paths, one hit elsewhere
echo "peer 192.0.2.1 up" > tools/cts/log/2026-11-mp2-x/a.log
echo "ld 2.42.0.20240723 and Galcore version 6.4.21.1.1058597" > tools/cts/log/2026-11-mp2-x/b.log
echo "ES 4.4.2.1 on example" > other/c.txt
git add -A && git commit -qm one && h1=$(git rev-parse HEAD)
out=$(MP2_C6_FIXTURES=$here/mp2-c6-fixtures.txt bash "$chk" "$base" "$h1" 2>&1); rc=$?
[ $rc -eq 0 ] && ok "fixture-class hits pass" || bad "fixture-class hits pass (rc $rc)"
case $out in *"mp2-c6-hits: plan 2 hits, 2 classified, 0 unclassified; outside 1 hits in 1 files") ok "final line";; *) bad "final line: $(tail -1 <<<"$out")";; esac
grep -q 'other/c.txt .*1' <<<"$out" && ok "outside file listed" || bad "outside file listed"

# 2: an address no class covers in a plan path fails
echo "board at 198.51.100.77 here" > tools/cts/mp2-extra.txt
git add -A && git commit -qm two && h2=$(git rev-parse HEAD)
out=$(bash "$chk" "$base" "$h2" 2>&1); rc=$?
[ $rc -eq 1 ] && ok "unclassified address fails" || bad "unclassified address fails (rc $rc)"
grep -q 'tools/cts/mp2-extra.txt:1.*UNCLASSIFIED' <<<"$out" && ok "unclassified hit named" || bad "unclassified hit named"
case $out in *"1 unclassified;"*|*", 1 unclassified"*) ok "unclassified counted";; *) bad "unclassified counted";; esac

# 3: the same kind of address outside the plan paths never fails the run
git rm -q tools/cts/mp2-extra.txt && echo "x 203.0.113.9" > other/d.txt
git add -A && git commit -qm three && h3=$(git rev-parse HEAD)
out=$(bash "$chk" "$base" "$h3" 2>&1); rc=$?
[ $rc -eq 0 ] && ok "outside-only hit does not fail" || bad "outside-only hit does not fail (rc $rc)"

# 4: unknown commit is a usage error
bash "$chk" "$base" deadbeefdeadbeef >/dev/null 2>&1; [ $? -eq 2 ] && ok "bad commit exits 2" || bad "bad commit exits 2"
[ $fail -eq 0 ] && echo "mp2_c6_hits_selftest: all ok" || echo "mp2_c6_hits_selftest: FAILED"
exit $fail
