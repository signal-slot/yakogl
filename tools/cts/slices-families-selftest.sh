#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The self-test of `tools/cts/slices.py families` with a directory of family
# files (one file per cause family, one rule per line):
#
#   on slices made here: a case goes to the family whose rules match it
#   (case glob, message regex); --tsv prints the not-pass list with the
#   family; a case no family names and a rule that matches nothing are
#   listed after the view (exit 0); a case two families name is refused
#   (exit 1, named); a malformed family file is a usage error (exit 2);
#   slices that list only their not-pass cases read with a newer run that
#   lists every case, and one newer than such a run is refused.
#
# It reads neither the slices under tools/cts/log nor the family files of the
# tree: a result pull request adds a slice and nothing else, and its new
# cases are triage (the view's `unclassified`), not a red gate.
#
#   tools/cts/slices-families-selftest.sh   prints "slices-families-selftest: N checks passed, M failed"
#
# Host only, a few seconds.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/slices.py
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/slices-families-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
passed=0 failed=0
# check <what> <want rc> <pattern or -> <command...>: the command's exit code,
# and its stdout and stderr together match the pattern (grep -E)
check() {
  checks_ran
  local what=$1 want=$2 pat=$3 out rc
  shift 3
  out=$("$@" 2>&1)
  rc=$?
  if [ "$rc" -eq "$want" ] && { [ "$pat" = - ] || grep -qE -- "$pat" <<< "$out"; }; then
    passed=$((passed + 1))
    echo "  ok    $what"
  else
    failed=$((failed + 1))
    echo "  FAIL  $what (rc $rc, want $want)"
    sed 's/^/        /' <<< "$out"
  fi
}
fam() { python3 -I "$TOOL" families --log "$tmp/log" --board am62p --set gles3 "$@"; }

# Two slices of one board and set: the newer commit's case wins.
A=$(git -C "$HERE" rev-parse HEAD~1)
B=$(git -C "$HERE" rev-parse HEAD)
spdx='# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'
slice() { # slice <name> <commit> <date>; cases.tsv lines from stdin
  local d=$tmp/log/$1
  mkdir -p "$d"
  printf '%s\n# %s\nboard=am62p\nset=gles3\ncommit=%s\ndate=%s\nresult=cases\nlisted=notpass\n' \
    "$spdx" "$1" "$2" "$3" > "$d/slice.txt"
  { printf '%s\n# %s cases\ncase\tstatus\tvalue\tdetail\n' "$spdx" "$1"; cat; } > "$d/cases.tsv"
}
printf 'dEQP-GLES3.functional.a.one\tFail\t-\tImage comparison failed\ndEQP-GLES3.functional.b.two\tNotSupported\t-\tASTC not supported\n' |
  slice 2026-11-01-am62p-gles3-notpass "$A" 2026-11-01
printf 'dEQP-GLES3.functional.a.three\tFail\t-\tShader output 0 is outside acceptable range\ndEQP-GLES3.functional.c.four\tQualityWarning\t-\tLow-quality result\n' |
  slice 2026-11-02-am62p-gles3-notpass "$B" 2026-11-02
rules() { # rules <dir> <family> <rule line>...: a family file
  local d=$tmp/$1 f=$2
  mkdir -p "$d"
  shift 2
  { printf '%s\n# %s: a test family\n' "$spdx" "$f"; printf '%s\n' "$@"; } > "$d/$f.txt"
}
rules good image "$(printf 'dEQP-GLES3.functional.a.*\tImage comparison')"
rules good range "$(printf 'dEQP-GLES3.functional.a.*\toutside acceptable range$')"
rules good ns 'dEQP-GLES3.functional.b.two'
rules good qw "$(printf 'dEQP-GLES3.*\t^Low-quality result$')" 'dEQP-GLES3.functional.c.*'

check "each case in the family its rules name" 0 '^  image +1 ' fam --rules "$tmp/good"
check "a family whose second rule names the same case again" 0 '^  qw +1 ' fam --rules "$tmp/good"
check "--tsv prints status, case, message and family" 0 "^Fail	dEQP-GLES3\.functional\.a\.three	Shader output 0 is outside acceptable range	range$" fam --rules "$tmp/good" --tsv
fam --rules "$tmp/good" --tsv > "$tmp/list.tsv" 2>&1
check "--tsv lines are sorted by case" 0 - cmp "$tmp/list.tsv" <(sort -t "$(printf '\t')" -k2,2 "$tmp/list.tsv")
check "--cases and --tsv are one or the other" 2 'not allowed with' fam --rules "$tmp/good" --cases --tsv

cp -r "$tmp/good" "$tmp/none" && rm "$tmp/none/ns.txt"
check "a case no family names is listed, not refused" 0 '^no family names: NotSupported dEQP-GLES3\.functional\.b\.two ' fam --rules "$tmp/none"
check "it is in the view as unclassified" 0 '^  unclassified +1 ' fam --rules "$tmp/none"
cp -r "$tmp/good" "$tmp/two" && rules two other 'dEQP-GLES3.functional.b.*'
check "a case two families name is refused, with both rules" 1 'b\.two: in 2 families \(.*ns\.txt:4, .*other\.txt:4\)' fam --rules "$tmp/two"
cp -r "$tmp/good" "$tmp/unused" && rules unused image "$(printf 'dEQP-GLES3.functional.a.*\tImage comparison')" 'dEQP-GLES3.functional.z.*'
check "a rule that matches no case is listed by file and line, not refused" 0 '^rule matches no not-pass case: .*image\.txt:5$' fam --rules "$tmp/unused"
cp -r "$tmp/good" "$tmp/msg" && rules msg image "$(printf 'dEQP-GLES3.functional.a.*\tImage verification')"
check "the message regex must match too" 0 '^no family names: Fail dEQP-GLES3\.functional\.a\.one ' fam --rules "$tmp/msg"

cp -r "$tmp/good" "$tmp/comma" && rules comma ns 'dEQP-GLES3.functional.b.two,dEQP-GLES3.functional.b.x'
check "two globs on one line are a usage error" 2 'one glob a line' fam --rules "$tmp/comma"
cp -r "$tmp/good" "$tmp/empty" && rules empty ns
check "a family file with no rule is a usage error" 2 'no rule' fam --rules "$tmp/empty"
cp -r "$tmp/good" "$tmp/other" && echo x > "$tmp/other/README.md"
check "a file that is not <family>.txt is a usage error" 2 'is not a family file' fam --rules "$tmp/other"
cp -r "$tmp/good" "$tmp/badrx" && rules badrx ns "$(printf 'dEQP-GLES3.functional.b.*\t(')"
check "a bad regex is a usage error" 2 'badrx/ns\.txt line 4' fam --rules "$tmp/badrx"

# A run that lists every case, newer than the not-pass-only slices, reads with
# them as one state: its Pass replaces an older not-pass case. A not-pass-only
# slice newer than such a run is refused (the cases it passed are unknown).
cp -r "$tmp/log" "$tmp/log-notpass"
mkall() { # mkall <name> <commit> <date>: a listed=all slice, cases from stdin
  slice "$@"
  sed -i '/^listed=/d' "$tmp/log/$1/slice.txt"
}
printf 'dEQP-GLES3.functional.a.one\tPass\t-\t\n' | mkall 2026-11-03-am62p-gles3-all "$B" 2026-11-03
check "a newer run's Pass replaces the older not-pass case (whose rule then names none)" 0 '^rule matches no not-pass case: .*image\.txt:4$' fam --rules "$tmp/good"
rm -rf "$tmp/log" && cp -r "$tmp/log-notpass" "$tmp/log"
printf 'dEQP-GLES3.functional.a.one\tPass\t-\t\n' | mkall 2026-10-01-am62p-gles3-all "$A" 2026-10-01
check "a not-pass-only slice newer than a full run is refused" 1 'is newer than 2026-10-01-am62p-gles3-all' fam --rules "$tmp/good"
rm -rf "$tmp/log" && mv "$tmp/log-notpass" "$tmp/log"

# A rule file scoped with `@commit <sha8>`: its rules apply to the cases whose
# current slice has that commit. a.one is from A's slice, a.three from B's.
mkdir -p "$tmp/scope"
cp "$tmp/good"/*.txt "$tmp/scope/"
sc() { # sc <family> <commit line> <glob>: a family file with a commit-scoped rule
  { printf '%s\n# %s: a test family\n' "$spdx" "$1"; printf '%s\n%s\n' "$2" "$3"; } > "$tmp/scope/$1.txt"
}
rm -f "$tmp/scope/image.txt" "$tmp/scope/range.txt"
sc image "@commit ${A:0:8}" 'dEQP-GLES3.functional.a.*'
sc range "@commit ${B:0:8}" 'dEQP-GLES3.functional.a.*'
check "a commit-scoped rule names the case of its commit" 0 '^  image +1 ' fam --rules "$tmp/scope"
check "the other commit's case goes to the other file's rule" 0 '^  range +1 ' fam --rules "$tmp/scope"
cp -r "$tmp/scope" "$tmp/scope2" && rm "$tmp/scope2/image.txt" "$tmp/scope2/range.txt"
{ printf '%s\n# image: a test family\n@commit %s\n%s\n' "$spdx" "${B:0:8}" 'dEQP-GLES3.functional.a.*'; } > "$tmp/scope2/image.txt"
check "a case whose commit no rule is scoped to is unclassified" 0 '^Fail	dEQP-GLES3\.functional\.a\.one	.*	unclassified$' fam --rules "$tmp/scope2" --tsv
sc image "@commit 0123456789abcdef" 'dEQP-GLES3.functional.a.*'
check "a rule scoped to an unrelated commit is listed as matching nothing" 0 '^rule matches no not-pass case: .*image\.txt:5$' fam --rules "$tmp/scope"
sc image "@commit ${A:0:8} ${B:0:8}" 'dEQP-GLES3.functional.a.*'
rm -f "$tmp/scope/range.txt"
check "@commit takes several commits" 0 '^  image +2 ' fam --rules "$tmp/scope"
sc image "@commit zz" 'dEQP-GLES3.functional.a.*'
check "a bad @commit line is a usage error" 2 'image\.txt line 4: @commit' fam --rules "$tmp/scope"


echo "slices-families-selftest: $passed checks passed, $failed failed"
# checks_end names each check line that did not run
if ! checks_end || [ "$failed" -ne 0 ]; then
  exit 1
fi
