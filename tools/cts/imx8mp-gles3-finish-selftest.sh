#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-gles3-finish-selftest.sh - runs imx8mp-gles3-finish.sh (--partial: the recorded slices are 56 of 133
# entries) into $TMPDIR and checks that the rows of its notpass.tsv other than NoResult are the cases and statuses
# the same slices' cases.tsv give (tools/cts/slices.py state over those slices alone), that compare.tsv has one row
# per such case, and that no committed file changed.
#
#   TMPDIR=<dir> sh tools/cts/imx8mp-gles3-finish-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
: "${TMPDIR:?set TMPDIR to a directory (never /tmp)}"
[ -d "$TMPDIR" ] || { echo "TMPDIR is not a directory" >&2; exit 2; }
case $(cd "$TMPDIR" && pwd -P) in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "TMPDIR must not be under /tmp" >&2; exit 2 ;; esac
O=$(mktemp -d "$TMPDIR/finish-selftest.XXXXXX") || exit 2
trap 'rm -rf "$O"' EXIT
fail=0
ck() { if cmp -s "$2" "$3"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
B=$(cd "$ROOT" && git status --porcelain docs 2>/dev/null | md5sum)
sh "$HERE/imx8mp-gles3-finish.sh" --partial "$O/out" >"$O/summary.txt" || { cat "$O/summary.txt"; echo "FAIL finish.sh exit"; exit 1; }
cat "$O/summary.txt"
[ "$(grep -c '^[1-6] ' "$O/summary.txt")" -eq 6 ] && echo "ok   six summary lines" || { echo "FAIL summary lines"; fail=1; }
mkdir "$O/log"
for d in "$ROOT"/tools/cts/log/*-imx8mp-gles3-9bc82915-retired/*-imx8mp-gles3-9bc82915-rows*; do ln -s "$d" "$O/log/"; done
python3 -I "$HERE/slices.py" state --log "$O/log" --board imx8mp,x2 --set gles3 --mustpass "$HERE/gles3-mustpass.txt" --cases |
  awk -F'\t' '/^  [A-Za-z]+\t/ { sub(/^  /, "", $1); print $2 "\t" $1 }' | sort >"$O/slices.txt"
grep -v '^#' "$O/out/notpass.tsv" | grep -v ':NoResult ' | sed 's/^e[0-9]*:\([A-Za-z]*\) \(.*\)$/\2	\1/' | sort >"$O/finish.txt"
[ -s "$O/slices.txt" ] && ck "notpass.tsv's rows other than NoResult == the slices' cases ($(wc -l <"$O/slices.txt" | tr -d ' '))" \
  "$O/finish.txt" "$O/slices.txt" || { echo "FAIL no case from the slices"; fail=1; }
grep -v '^#' "$O/out/compare.tsv" | cut -f5 | sort >"$O/compare-cases.txt"
cut -f1 "$O/slices.txt" >"$O/slice-cases.txt"
ck "compare.tsv has one row per case of the slices" "$O/compare-cases.txt" "$O/slice-cases.txt"
# without --partial the four slices are an incomplete campaign: the chain stops at step 1
if sh "$HERE/imx8mp-gles3-finish.sh" "$O/strict" >"$O/strict.txt" 2>&1; then echo "FAIL strict run did not stop"; fail=1; else echo "ok   incomplete campaign stops without --partial"; fi
A=$(cd "$ROOT" && git status --porcelain docs 2>/dev/null | md5sum)
[ "$A" = "$B" ] && echo "ok   no committed file changed" || { echo "FAIL docs changed"; fail=1; }
[ $fail -eq 0 ] && echo "imx8mp-gles3-finish-selftest: ok" || echo "imx8mp-gles3-finish-selftest: FAILED"
exit $fail
