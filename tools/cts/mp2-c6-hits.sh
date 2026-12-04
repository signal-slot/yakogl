#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# mp2-c6-hits.sh [BASE [HEAD]]: classify every hit of acceptance c6's pattern
# over the added lines of `git diff BASE HEAD` (plan #405, STM32MP257F-DK P9).
# Defaults: BASE=9ef46e58 (the plan base), HEAD=HEAD. Uses git, grep, awk.
#
#  (a) plan paths: each hit with file:line and class, a count per class.
#      Exit 1 when a hit there fits no class of tools/cts/mp2-c6-fixtures.txt.
#  (b) whole diff, outside the plan paths: grouped by file, marked "outside plan
#      paths, other plans' content"; reported only, never fails the run.
# A hit is one added line that c6's grep selects (as `grep -nE` counts them).
# Exit 2: usage, git or fixture-list error. Last line: mp2-c6-hits: plan <n>
# hits, <k> classified, <u> unclassified; outside <m> hits in <f> files
#
# grep (GNU) does all pattern matching with c6's pattern verbatim: it picks the
# hit lines and cuts out every matched text (-o). awk only compares those texts
# with the fixture regexes, which carry no {m,n} interval: mawk, the default
# awk of Debian and Ubuntu, mis-handles intervals in a dynamic regex (it took
# '6.4.21' as a match of c6's IPv4 term in 'Galcore version 6.4.21.1.1058597').
set -u
case ${1-} in -h|--help) sed -n '4,13p' "$0"; exit 0 ;; esac
[ $# -le 2 ] || { echo "usage: mp2-c6-hits.sh [BASE [HEAD]]" >&2; exit 2; }
base=${1:-9ef46e58}; head=${2:-HEAD}
here=$(cd "$(dirname "$0")" && pwd)
fix=${MP2_C6_FIXTURES:-$here/mp2-c6-fixtures.txt}
# c6's pattern, verbatim.
PAT='([0-9]{1,3}\.){3}[0-9]{1,3}|/dev/tty|ttyUSB|ttyACM|tailnet|\.ts\.net'
# The plan's paths (c8), as globs ('*' matches '/' too).
PLAN='tools/cts/log/2026-11-mp2-*|tools/cts/mp2*|tools/cts/mp2_*|tools/board-stm32mp2*.sh|tools/board_stm32mp2*_selftest.sh|tools/probes/stm32mp257f_dk/verdict/*|driver/samples/zephyr/gl_test/*|docs/notes/stm32mp257f-dk-*.md|docs/notes/pre-study-stm32mp257f-dk.md'
[ -r "$fix" ] || { echo "mp2-c6-hits: no fixture list $fix" >&2; exit 2; }
if awk -F'\t' '!/^[ \t]*(#|$)/ && ($3 == "" || $3 ~ /[{}]/) { print FILENAME ":" FNR ": " $0; bad = 1 } END { exit !bad }' "$fix" >&2; then
  echo "mp2-c6-hits: a fixture line needs class<TAB>glob<TAB>regex, and the regex no {m,n} interval" >&2
  exit 2
fi
git rev-parse --verify -q "$base^{commit}" >/dev/null &&
git rev-parse --verify -q "$head^{commit}" >/dev/null ||
  { echo "mp2-c6-hits: unknown commit $base or $head" >&2; exit 2; }

work=$(mktemp -d "${TMPDIR:-/tmp}/mp2-c6-hits.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT

# Added lines as file<TAB>line<TAB>text; c6's own grep picks the hit lines.
git -c core.quotePath=false diff -U0 --no-color --no-ext-diff --no-textconv \
    --src-prefix=a/ --dst-prefix=b/ "$base" "$head" > "$work/diff" || exit 2
awk '
  /^\+\+\+ b\// { f = substr($0, 7); next }
  /^\+\+\+ /    { f = ""; next }
  /^@@ /        { s = $3; sub(/^\+/, "", s); sub(/,.*/, "", s); n = s + 0; next }
  /^\+/ && f != "" { printf "%s\t%d\t%s\n", f, n, substr($0, 2); n++ }
' "$work/diff" > "$work/added" || exit 2
grep -E "$(printf '^[^\t]*\t[0-9]+\t.*(%s)' "$PAT")" "$work/added" > "$work/hits"
[ $? -le 1 ] || exit 2
# Every text c6 matches on each hit line: <hit line number>:<text>.
cut -f3- "$work/hits" | grep -noE "$PAT" > "$work/texts"
[ $? -le 1 ] || exit 2

PLAN=$PLAN awk -F'\t' '
function g2re(g,   r, i, c) { r = ""
  for (i = 1; i <= length(g); i++) { c = substr(g, i, 1)
    if (c == "*") { r = r ".*"; while (substr(g, i + 1, 1) == "*") i++ }
    else if (index(".[](){}+?^$|\\", c)) r = r "\\" c
    else r = r c }
  return "^(" r ")$" }
FILENAME == ARGV[1] {
  if ($0 ~ /^[ \t]*(#|$)/) next
  nc++; cn[nc] = $1; cg[nc] = g2re($2); cr[nc] = "^(" $3 ")$"; next }
FILENAME == ARGV[2] {
  i = index($0, ":"); k = substr($0, 1, i - 1) + 0
  nt[k]++; tx[k, nt[k]] = substr($0, i + 1); next }
FNR == 1 { np = split(ENVIRON["PLAN"], pg, "|"); for (i = 1; i <= np; i++) pr[i] = g2re(pg[i]) }
{
  f = $1; ln = $2
  inplan = 0; for (i = 1; i <= np; i++) if (f ~ pr[i]) inplan = 1
  cls = ""; ok = 1; shown = ""
  for (j = 1; j <= nt[FNR]; j++) {
    m = tx[FNR, j]; hit = ""
    for (i = 1; i <= nc; i++)
      if (!(inplan && cn[i] ~ /^outside-/) && f ~ cg[i] && m ~ cr[i]) { hit = cn[i]; break }
    if (hit == "") { ok = 0; shown = m; break }
    if (cls == "") cls = hit
  }
  if (cls == "") ok = 0
  if (!ok) cls = "UNCLASSIFIED"
  if (inplan) {
    pn++; pc[cls]++; if (ok) pk++
    printf "plan\t%s:%d\t%s\t%s\n", f, ln, cls, (ok ? "" : shown)
  } else {
    on++; of[f]++; if (!(f in ofc) || cls == "UNCLASSIFIED") ofc[f] = cls
    oc[cls]++
  }
}
END {
  for (c in pc) printf "class\t%s\t%d\n", c, pc[c]
  for (f in of) printf "outside\t%s\t%s\t%d\n", f, ofc[f], of[f]
  for (c in oc) printf "outsideclass\t%s\t%d\n", c, oc[c]
  nf = 0; for (f in of) nf++
  printf "SUM\t%d\t%d\t%d\t%d\t%d\n", pn, pk, pn - pk, on, nf
}' "$fix" "$work/texts" "$work/hits" > "$work/out" || exit 2
out=$work/out

echo "== (a) plan paths (base $base): file:line  class"
grep '^plan	' "$out" | cut -f2- | awk -F'\t' '{ printf "  %s  %s%s\n", $1, $2, ($3 != "" ? "  <" $3 ">" : "") }'
echo "== (a) plan paths: hits per class"
grep '^class	' "$out" | LC_ALL=C sort -t'	' -k2,2 | awk -F'\t' '{ printf "  %-26s %d\n", $2, $3 }'
echo "== (b) outside plan paths, other plans' content (reported only): file [class] hits"
grep '^outside	' "$out" | LC_ALL=C sort -t'	' -k2,2 | awk -F'\t' '{ printf "  %s [%s] %d\n", $2, $3, $4 }'
echo "== (b) outside plan paths: hits per class"
grep '^outsideclass	' "$out" | LC_ALL=C sort -t'	' -k2,2 | awk -F'\t' '{ printf "  %-26s %d\n", $2, $3 }'
IFS=$'\t' read -r _ n k u m f < <(grep '^SUM' "$out")
echo "mp2-c6-hits: plan $n hits, $k classified, $u unclassified; outside $m hits in $f files"
[ "$u" -eq 0 ]
