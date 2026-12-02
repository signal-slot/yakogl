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
# Exit 2: usage or git error. Last line: mp2-c6-hits: plan <n> hits, <k>
# classified, <u> unclassified; outside <m> hits in <f> files
set -u
base=${1:-9ef46e58}; head=${2:-HEAD}
here=$(cd "$(dirname "$0")" && pwd)
fix=${MP2_C6_FIXTURES:-$here/mp2-c6-fixtures.txt}
# c6's pattern, verbatim.
PAT='([0-9]{1,3}\.){3}[0-9]{1,3}|/dev/tty|ttyUSB|ttyACM|tailnet|\.ts\.net'
# The plan's paths (c8), as globs ('*' matches '/' too).
PLAN='tools/cts/log/2026-11-mp2-*|tools/cts/mp2*|tools/cts/mp2_*|tools/board-stm32mp2*.sh|tools/board_stm32mp2*_selftest.sh|tools/probes/stm32mp257f_dk/verdict/*|driver/samples/zephyr/gl_test/*|docs/notes/stm32mp257f-dk-*.md|docs/notes/pre-study-stm32mp257f-dk.md'
[ -r "$fix" ] || { echo "mp2-c6-hits: no fixture list $fix" >&2; exit 2; }
git rev-parse --verify -q "$base^{commit}" >/dev/null &&
git rev-parse --verify -q "$head^{commit}" >/dev/null ||
  { echo "mp2-c6-hits: unknown commit $base or $head" >&2; exit 2; }

# Added lines as file<TAB>line<TAB>text; then c6's own grep picks the hits.
git diff -U0 --no-color --no-ext-diff "$base" "$head" | awk '
  /^\+\+\+ b\// { f = substr($0, 7); next }
  /^\+\+\+ /    { f = ""; next }
  /^--- /       { next }
  /^@@ /        { s = $3; sub(/^\+/, "", s); sub(/,.*/, "", s); n = s + 0; next }
  /^\+/ && f != "" { printf "%s\t%d\t%s\n", f, n, substr($0, 2); n++ }
' | grep -E "$(printf '^[^\t]*\t[0-9]+\t.*(%s)' "$PAT")" |
PAT=$PAT PLAN=$PLAN FIX=$fix awk -F'\t' '
function g2re(g,   r, i, c) { r = ""
  for (i = 1; i <= length(g); i++) { c = substr(g, i, 1)
    if (c == "*") { r = r ".*"; while (substr(g, i + 1, 1) == "*") i++ }
    else if (index(".[](){}+?^$|\\", c)) r = r "\\" c
    else r = r c }
  return "^(" r ")$" }
BEGIN {
  pat = ENVIRON["PAT"]; plan = ENVIRON["PLAN"]; fix = ENVIRON["FIX"]
  while ((getline l < fix) > 0) {
    if (l ~ /^[ \t]*(#|$)/) continue
    split(l, a, "\t"); if (a[3] == "") continue
    nc++; cn[nc] = a[1]; cg[nc] = g2re(a[2]); cr[nc] = "^(" a[3] ")$"
  }
  np = split(plan, pg, "|"); for (i = 1; i <= np; i++) pr[i] = g2re(pg[i])
}
{
  f = $1; ln = $2; t = $3; for (i = 4; i <= NF; i++) t = t "\t" $i
  inplan = 0; for (i = 1; i <= np; i++) if (f ~ pr[i]) inplan = 1
  cls = ""; rest = t; ok = 1; shown = ""
  while (match(rest, pat)) {
    m = substr(rest, RSTART, RLENGTH); rest = substr(rest, RSTART + (RLENGTH ? RLENGTH : 1))
    hit = ""
    for (i = 1; i <= nc; i++) if (!(inplan && cn[i] ~ /^outside-/) && f ~ cg[i] && m ~ cr[i]) { hit = cn[i]; break }
    if (hit == "") { ok = 0; shown = m; break }
    if (cls == "") cls = hit
  }
  if (!ok) cls = "UNCLASSIFIED"
  if (inplan) {
    pn++; pc[cls]++
    if (ok) pk++
    printf "plan\t%s:%d\t%s\t%s\n", f, ln, cls, (ok ? "" : shown)
  } else {
    on++; of[f]++; if (!(f in ofc) || cls == "UNCLASSIFIED") ofc[f] = cls
    oc[cls]++; if (ok) ok_out++
  }
}
END {
  for (c in pc) printf "class\t%s\t%d\n", c, pc[c]
  for (f in of) printf "outside\t%s\t%s\t%d\n", f, ofc[f], of[f]
  for (c in oc) printf "outsideclass\t%s\t%d\n", c, oc[c]
  nf = 0; for (f in of) nf++
  printf "SUM\t%d\t%d\t%d\t%d\t%d\n", pn, pk, pn - pk, on, nf
}' > "${TMPDIR:-/tmp}/mp2-c6-hits.$$" || exit 2
out="${TMPDIR:-/tmp}/mp2-c6-hits.$$"; trap 'rm -f "$out"' EXIT

echo "== (a) plan paths (base $base): file:line  class"
grep '^plan	' "$out" | cut -f2- | awk -F'\t' '{ printf "  %s  %s%s\n", $1, $2, ($3 != "" ? "  <" $3 ">" : "") }'
echo "== (a) plan paths: hits per class"
grep '^class	' "$out" | sort -k2,2 | awk -F'\t' '{ printf "  %-26s %d\n", $2, $3 }'
echo "== (b) outside plan paths, other plans' content (reported only): file [class] hits"
grep '^outside	' "$out" | sort -k2,2 | awk -F'\t' '{ printf "  %s [%s] %d\n", $2, $3, $4 }'
echo "== (b) outside plan paths: hits per class"
grep '^outsideclass	' "$out" | sort -k2,2 | awk -F'\t' '{ printf "  %-26s %d\n", $2, $3 }'
IFS=$'\t' read -r _ n k u m f < <(grep '^SUM' "$out")
echo "mp2-c6-hits: plan $n hits, $k classified, $u unclassified; outside $m hits in $f files"
[ "$u" -eq 0 ]
