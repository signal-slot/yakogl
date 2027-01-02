#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-gles3-finish.sh - the end-of-campaign chain of docs/es3/board-recipe-imx8mp.md step 14 in one script.
#
#   tools/cts/imx8mp-gles3-finish.sh [--partial] [--commit [x2-]SHA8] [--date YYYY-MM-DD] OUTDIR
#
# Runs over the slice directories imx8mp-gles3-acceptance.sh reads: tools/cts/log/*-imx8mp-gles3-<SHA8>*-rows*
# (Verdin), *-imx8mp-gles3-x2-<SHA8>*-rows* and the older *-x2-gles3-<SHA8>*-rows* (Armadillo-X2); default SHA8: the
# commit declared in tools/cts/imx8mp-gles3-campaign.txt, its first line that is neither blank nor a '#' comment.
# --commit is the commit of every step, the report's included, whatever is declared; x2-<SHA8> reads the Armadillo-X2's
# directories only, as imx8mp-gles3-acceptance.sh does. It takes 8 or more lower-case hex digits (a full hash too), of
# which the first 8 are used; anything else is refused (exit 2) before OUTDIR is made.
# The report's date is --date, by default the earliest date that starts the name of a selected slice directory
# (a slice whose day was not kept gives YYYY-MM alone):
#   1 check     merge.py --check            -> check.txt (stdout), check-warnings.txt (stderr WARNING lines);
#                                              stops on a non-zero exit unless --partial (entries without a record allowed)
#   2 notpass   merge.py --notpass          -> notpass.tsv
#   3 filter    grep -v ':NoResult '        -> notpass-run.tsv
#   4 compare   compare.py --tsv --causes --table, board = notpass-run.tsv, host = the vivante rows of
#               docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv -> compare.tsv. The table is the campaign
#               commit's (git show <SHA8>:, kept as tree.txt), the working tree's when git cannot give it
#   5 issues    issues.py --commit SHA8     -> issue-drafts.md
#   6 report    report.py --campaign SHA8 --date DATE -> report.md (stderr -> report.err); its exit code is shown, and is the
#                                              script's exit code unless --partial
# One summary line per step on stdout. It writes only under OUTDIR: the results are the slices themselves
# (tools/cts/slices.py state --board imx8mp,x2 --set gles3), and nothing here is committed. Needs python3, awk, grep.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
SHA= DATE= PARTIAL= BOARDONLY=
OUT=
usage() { echo "usage: $0 [--partial] [--commit [x2-]SHA8] [--date D] OUTDIR" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case $1 in
    --partial) PARTIAL=--partial ;;
    --commit) SHA=${2:?--commit needs a value}; shift ;;
    --date) DATE=${2:?--date needs a value}; shift ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) OUT=$1 ;;
  esac
  shift
done
if [ -z "$SHA" ]; then  # read as imx8mp-gles3-acceptance.sh reads it
  DECL=$HERE/imx8mp-gles3-campaign.txt
  [ -f "$DECL" ] && SHA=$(grep -v '^[[:space:]]*\(#\|$\)' "$DECL" | head -1 | tr -d '[:space:]' | cut -c1-8)
  case $SHA in
    [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]) ;;
    *) echo "no campaign commit: pass --commit or declare it in tools/cts/imx8mp-gles3-campaign.txt" >&2; exit 2 ;;
  esac
fi
[ -n "$OUT" ] || usage
GIVEN=$SHA
case $SHA in x2-*) BOARDONLY=x2 SHA=${SHA#x2-} ;; esac  # the steps take the bare hex
case $SHA in *[!0123456789abcdef]*) SHA= ;; esac
[ ${#SHA} -ge 8 ] || { echo "not a commit hash: '$GIVEN'" >&2; usage; }
SHA=$(printf '%.8s' "$SHA")  # the slice directories carry 8 digits
mkdir -p "$OUT" || exit 2
OUT=$(cd "$OUT" && pwd)
cd "$ROOT" || exit 2
C=tools/cts
HOST=docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv
# the three name forms of imx8mp-gles3-acceptance.sh: keep the two in step
VERDIN=$C/log/*-imx8mp-gles3-"$SHA"*-rows*
[ -z "$BOARDONLY" ] || VERDIN=
D=$(ls -d $VERDIN $C/log/*-imx8mp-gles3-x2-"$SHA"*-rows* $C/log/*-x2-gles3-"$SHA"*-rows* 2>/dev/null)
[ -n "$D" ] || { echo "no record directories $C/log/*-imx8mp-gles3-[x2-]$SHA*-rows* or $C/log/*-x2-gles3-$SHA*-rows*" >&2; exit 2; }
if [ -z "$DATE" ]; then  # the campaign's day: the lowest date that starts a selected directory's name
  DATE=$(printf '%s\n' $D | sed -n 's|.*/\([0-9]\{4\}-[0-9][0-9]\(-[0-9][0-9]\)\{0,1\}\)-[^/]*$|\1|p' | LC_ALL=C sort | head -n 1)
  [ -n "$DATE" ] || { echo "no date in the names of the record directories: pass --date" >&2; exit 2; }
fi
py() { python3 -I "$@"; }
spdx() { printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'; }

# 1 check
py $C/imx8mp-gles3-merge.py --check $PARTIAL $D >"$OUT/check.txt" 2>"$OUT/check.err"; rc=$?
grep WARNING "$OUT/check.err" >"$OUT/check-warnings.txt"
grep -v WARNING "$OUT/check.err" >&2
echo "1 check:   rc=$rc, $(tail -n 1 "$OUT/check.txt"), $(wc -l <"$OUT/check-warnings.txt" | tr -d ' ') WARNING line(s) -> check-warnings.txt"
[ $rc -eq 0 ] || { echo "stop: merge.py --check failed (see $OUT/check.txt)" >&2; exit 1; }

# 2 notpass
{ spdx; py $C/imx8mp-gles3-merge.py --notpass $D 2>/dev/null; } >"$OUT/notpass.tsv" || exit 1
echo "2 notpass: $(grep -vc '^#' "$OUT/notpass.tsv") rows -> notpass.tsv"

# 3 filter
grep -v ':NoResult ' "$OUT/notpass.tsv" >"$OUT/notpass-run.tsv"
echo "3 filter:  $(grep -vc '^#' "$OUT/notpass-run.tsv") rows without NoResult -> notpass-run.tsv"

# 4 compare (vivante host rows only: the host file mixes GPUs)
# the entry labels are those of the table the image ran, as merge.py labels them
git show "$SHA:$C/imx8mp-gles3-tree.txt" >"$OUT/tree.txt" 2>/dev/null || cp $C/imx8mp-gles3-tree.txt "$OUT/tree.txt" || exit 1
awk -F'\t' '/^#/ || $1=="gpu" || $1=="vivante"' $HOST >"$OUT/host-vivante.tsv"
{ spdx
  printf '# i.MX8MP (GC7000UL) dEQP-GLES3 board fails at %s against the HOST-ONLY GC7000UL not-pass list %s\n' "$SHA" "$HOST"
  printf '# columns: verdict\tcause\tentry\toutcome\tcase\n'
  py $C/imx8mp-gles3-compare.py --gpu vivante --tsv --causes $C/imx8mp-gles3-causes.tsv --table "$OUT/tree.txt" \
    "$OUT/notpass-run.tsv" "$OUT/host-vivante.tsv"; } >"$OUT/compare.tsv" || { echo "stop: compare.py failed" >&2; exit 1; }
echo "4 compare: $(grep -vc '^#' "$OUT/compare.tsv") rows (host vivante $(grep -c '^vivante' "$OUT/host-vivante.tsv")) -> compare.tsv"

# 5 issues
py $C/imx8mp-gles3-issues.py --commit "$SHA" "$OUT/compare.tsv" >"$OUT/issue-drafts.md" || { echo "stop: issues.py failed" >&2; exit 1; }
echo "5 issues:  $(grep -c '^## ' "$OUT/issue-drafts.md") draft(s) -> issue-drafts.md"

# 6 report
py $C/imx8mp-gles3-report.py --campaign "$SHA" --date "$DATE" $D >"$OUT/report.md" 2>"$OUT/report.err"; rrc=$?
echo "6 report:  rc=$rrc, $(wc -l <"$OUT/report.md" | tr -d ' ') lines -> report.md"

[ -n "$PARTIAL" ] && exit 0
exit $rrc
