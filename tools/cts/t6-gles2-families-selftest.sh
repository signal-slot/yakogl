#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The self-test of tools/cts/t6-gles2-families.txt, the cause rules of the T6
# (RK3588 Mali-G610) dEQP-GLES2 record:
#   - the file's form: every rule line parses (family, globs, optional regex,
#     optional commit), every regex compiles, no family is named on two lines,
#     every family id is of a known kind;
#   - the rules classify the messages of tools/cts/testdata/t6-gles2-families/
#     messages.tsv (case, board message, expected family).
#   - slices.py families over the fixture slice testdata/t6-gles2-families/log/
#     (a Mali runner slice with a refusals.tsv) prints families.tsv: a case the
#     slice's refusals.tsv names is classified by its refusal text, not by
#     dEQP's 'Failed to compile shader'; a refusals.tsv whose first line is not
#     its header is refused (exit 1).
# It reads no record: a result pull request is never blocked by it, and it
# keeps no count of the rules or of the tree. Host only, a second.
#
#   tools/cts/t6-gles2-families-selftest.sh   prints "t6-gles2-families-selftest: N checks passed, M failed"
# gate-row: row: tools   t6-gles2-families-selftest.sh (t6-gles2-families.txt parses and classifies its message fixture)
# gate-row: run: no_board_env bash tools/cts/t6-gles2-families-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
passed=0 failed=0
check() { checks_ran; if [ "$2" -eq 0 ]; then passed=$((passed + 1)); echo "  ok    $1"; else failed=$((failed + 1)); echo "  FAIL  $1"; sed 's/^/        /' <<< "$3"; fi; }
out=$(python3 -I - "$HERE" <<'PY'
import importlib.util, os, re, sys
here = sys.argv[1]
spec = importlib.util.spec_from_file_location("slices", os.path.join(here, "slices.py"))
sl = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sl)
path = os.path.join(here, "t6-gles2-families.txt")
bad = []
seen = {}
for n, l in enumerate(open(path, encoding="utf-8"), 1):
    l = l.rstrip("\n")
    if not l.strip() or l.startswith("#"):
        continue
    f = l.split("\t")
    if len(f) < 2 or len(f) > 4 or not f[0] or not f[1]:
        bad.append("line %d: <family> TAB <globs> [TAB <regex> [TAB <commit>]]" % n)
        continue
    if f[0] in seen:
        bad.append("line %d: family %s also on line %d" % (n, f[0], seen[f[0]]))
    seen[f[0]] = n
    if len(f) > 2 and f[2]:
        try:
            re.compile(f[2])
        except re.error as e:
            bad.append("line %d: regex: %s" % (n, e))
    elif len(f) > 2:
        bad.append("line %d: empty regex column" % n)
    if not (re.fullmatch(r"[A-Z][A-Z0-9_]*", f[0]) or re.fullmatch(r"(ns|qw|cw)-[a-z0-9-]+", f[0])
            or f[0] in ("render-failure", "gl-error", "compile-refused-text-missing",
                        "link-refused-text-missing")):
        bad.append("line %d: unknown kind of family id %r" % (n, f[0]))
    if not all(g.startswith("dEQP-GLES2.") for g in f[1].split(",") if g):
        bad.append("line %d: a glob outside dEQP-GLES2." % n)
if not seen:
    bad.append("no rule")
rules = sl.read_rules(path) if not bad else []
fx = os.path.join(here, "testdata", "t6-gles2-families", "messages.tsv")
for n, l in enumerate(open(fx, encoding="utf-8"), 1):
    l = l.rstrip("\n")
    if not l.strip() or l.startswith("#"):
        continue
    case, msg, want = l.split("\t")
    got = next((r[0] for r in rules if sl.rule_matches(r, case, msg)), "unclassified") if rules else "-"
    if got != want:
        bad.append("fixture line %d: %r gives %s, want %s" % (n, msg[:60], got, want))
for b in bad:
    print(b)
sys.exit(1 if bad else 0)
PY
)
rc=$?
check "rule file form and fixture classification" "$rc" "$out"
FX=$HERE/testdata/t6-gles2-families
fam() { python3 -I "$HERE/slices.py" families --log "$1" --board t6 --set gles2 --rules "$HERE/t6-gles2-families.txt" --tsv; }
out=$(diff <(grep -v '^#' "$FX/families.tsv") <(fam "$FX/log" 2>&1) 2>&1)
check "families reads the fixture slice's refusals.tsv" "$?" "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/t6-gles2-families-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cp -r "$FX/log" "$tmp/log"
sed -i '1s/^case\trefusal$/case\ttext/' "$tmp"/log/*/refusals.tsv
out=$(fam "$tmp/log" 2>&1)
rc=$?
[ "$rc" -eq 1 ] && grep -q "refusals.tsv: the first line is not" <<< "$out"
check "a refusals.tsv without its header is refused" "$?" "$out"
echo "t6-gles2-families-selftest: $passed checks passed, $failed failed"
checks_end || exit 1
[ "$failed" -eq 0 ]
