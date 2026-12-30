#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The reads record of a recording run on main that was cut: its finished rows
# folded into the previous record.
#
# usage: tools/ci/fold_reads_record.sh [<reads dir>]     (default build/reads)
#
# gate.yml runs it after check.sh, also after a timeout, and uploads
# <reads dir>/record.json when it is there. check.sh writes that file only
# when it got to its end; it then stands as it is. Otherwise the rows that
# ended (<reads dir>/rows) and the newest record on main
# (tools/ci/fetch_reads_record.py) make one of this checkout's commit
# (tools/check_reads.py fold, whose header has the rules). The rows whose
# definition changed since that record's commit are taken from the two
# commits' own listings, as that header says. When a listing is not whole, no
# --changed run could use the previous record either, and the fold keeps none
# of it. With no previous record the fold is of this run's rows alone.
#
# On any error no record is published: the previous one then stays the newest,
# and it answers for more rows than this run's rows alone would. An
# unreachable API is such an error (fetch_reads_record.py exits 2), not "no
# previous record" (1). All of it has FOLD_READS_LIMIT seconds (150), since a
# job cut at its time limit gives its last steps only a few minutes;
# <reads dir>/record.json is put in place whole, after the fold has ended.
#
# The listing removes the files a dead check.sh left in build/check-times:
# run this after the upload of the gate log, which has them.
#
# Exit 0: a record is there, or there is nothing to fold. Exit 1, with a
# warning: no record. Reads what fetch_reads_record.py reads (GH_TOKEN with
# actions: read).
set -u
self=$(realpath "$0") || exit 1
# --fold <reads dir> <scratch dir>: the work, under the time limit below;
# writes <scratch dir>/record.json
if [ "${1-}" = --fold ]; then
  reads=$2 w=$3
  commit=$(git rev-parse HEAD) || exit 1
  python3 -I tools/ci/fetch_reads_record.py "$w/prev.json"
  case $? in
  0) ;;
  1) rm -f "$w/prev.json" ;;
  *) echo "fold_reads_record.sh: the previous record could not be fetched"; exit 1 ;;
  esac
  stale=()
  if [ -f "$w/prev.json" ]; then
    old=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["commit"])' "$w/prev.json") &&
      git show "$old:tools/check.sh" > "$w/old-check.sh" &&
      python3 -I tools/check_reads.py fns "$w/prev.json" > "$w/fns" || exit 1
    fns=()
    [ ! -s "$w/fns" ] || fns=(YAKOGL_CHECK_ROW_FNS="$w/fns")
    # list <check.sh> <commit of its rows, empty for the work tree's>
    list() {
      env -u MAKEFLAGS -u CARGO_MAKEFLAGS ${fns[@]+"${fns[@]}"} YAKOGL_CHECK_ROWS_AT="$2" \
        YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" bash "$1" 2>/dev/null | grep -E $'^(rowdef|machinery)\t'
    }
    # whole <listing>: it got to its end and has no label twice
    whole() {
      grep -q $'^machinery\tsetup\t' "$1" && grep -q $'^rowdef\t' "$1" &&
        [ -z "$(grep $'^rowdef\t' "$1" | cut -f2 | sort | uniq -d)" ]
    }
    list "$w/old-check.sh" "$old" > "$w/old.defs" &
    list tools/check.sh "" > "$w/new.defs"
    wait
    if whole "$w/old.defs" && whole "$w/new.defs"; then
      (set -o pipefail
        cat "$w/old.defs" "$w/new.defs" | sed -n $'s/^rowdef\t//p' | sort | uniq -u | cut -f1 | sort -u) > "$w/stale" || exit 1
      stale=("$w/stale")
    else
      echo "fold_reads_record.sh: a listing of the rows' definitions is not whole"
    fi
  fi
  python3 -I tools/check_reads.py fold "$w/prev.json" "$reads/rows" "$commit" "$w/record.json" ${stale[@]+"${stale[@]}"}
  exit
fi

cd "$(dirname "$self")/../.." || exit 1
reads=${1:-build/reads}
if [ -s "$reads/record.json" ]; then
  echo "fold_reads_record.sh: check.sh finished: its record stands"
  exit 0
fi
# a row's line, rows/<n>, is written as the row ends
if [ -z "$(find "$reads/rows" -name '[0-9]*' -print -quit 2>/dev/null)" ]; then
  echo "fold_reads_record.sh: no row of a recording run ended in $reads: nothing to fold"
  exit 0
fi
w=$(mktemp -d "$reads/fold.XXXXXX") || exit 1
trap 'rm -rf "$w"' EXIT
w=$(realpath "$w")
timeout -k 5 "${FOLD_READS_LIMIT:-150}" bash "$self" --fold "$reads" "$w"
rc=$?
if [ "$rc" -eq 0 ] && [ -s "$w/record.json" ] && mv "$w/record.json" "$reads/record.json"; then
  exit 0
fi
echo "::warning title=reads record::this cut run's rows were not folded (exit $rc; 124 or 137 is the time limit): no record is published, the previous one stays"
exit 1
