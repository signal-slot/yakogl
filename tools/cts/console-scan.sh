#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Did any image of a whole-tree board record recover the GPU, time out a
# fence or end in a watchdog reset? One line per tree row, read off the
# consoles of the slice directories of one commit.
#
#   tools/cts/console-scan.sh <tree-file> <sha8>
#   tools/cts/console-scan.sh --selftest    (runs console-scan-selftest.sh)
#
# Rows, labels and directories as tools/cts/tree-verdicts-check.sh reads
# them: one filter per line, "# image LABEL:" labels the filter after it,
# otherwise the row is img<N> (N counted over every filter line); the
# directories are tools/cts/log/*-<set>-<sha8>* (<set> = the tree file's stem
# minus "-tree", am62p-gles3-tree.txt -> am62p-gles3). An unlabelled row also
# takes the names tools/board.sh gives it under TREE_IMAGE_DIR,
# img<N>-<TREE_TAG> (img2 never matches img20-x).
#
# A row's verdict: the last "board.sh <board> <name> rc=N verdict=<v> ..."
# line (tools/board.sh's verdict line) of any file of the directories, in
# directory-name, then file, order. A row's console: the last of
#   <dir>/<name>.console.txt         (a slice's per-row console,
#                                      tools/cts/log/README.md)
#   <dir>/<name>/console.txt
#   <dir>/[*/]<stamp>-<name>-<sha8>/console.txt
#                                    (a board.sh run directory, "RD=" in
#                                      tools/board.sh, copied in whole)
# in the same order. Only that console is counted.
#
# Line counts, grep -aE anywhere in a line, and where each string comes from:
#   hwr    render: HWR during fence
#            driver/rust/src/gpu/pvr/render.rs ("render: HWR during fence {}
#            (counter {} -> {})"), what tools/board.sh pvr_resets reads and
#            docs/notes/pvr-3d-mipmap-hang.md step 1 greps ("render: HWR")
#          render freelists: .*GPU recoveries [1-9]
#            render.rs run-end summary ("... GPU recoveries N (HWR counter C)"),
#            pvr_resets' first source; counted only when N > 0
#   fence  render: fence [0-9]+ timeout
#            render.rs ("render: fence {} timeout (ufo={}) waiting on the {}")
#          (pvr_backend|render): .*did not complete
#            src/pvr/backend.rs ("pvr_backend: kick {} did not complete ({})",
#            WAIT_MS 20000; the mipmap-chain, swap and shutdown variants) and
#            render.rs ("render: stopped: a kick that did not complete in the
#            stop's time"); pvr-3d-mipmap-hang.md steps 1 and 4 ("did not
#            complete", "pvr_backend: kick N did not complete")
#   wdog   rti_arm: feeding bound of
#            driver/zephyr/lib/board/am62p/rti_arm.c ("rti_arm: feeding bound
#            of %u s over after %u feeds; the RTI resets the SoC"), in board.sh
#            am62p END_RE_DEFAULT and pvr-3d-mipmap-hang.md step 1
#          RTI feeder lifetime over
#            board.sh am62p END_RE_DEFAULT and its watchdog_end boot verdict
#          ZEPHYR FATAL ERROR
#            board.sh am62p END_RE_DEFAULT and its fatal boot verdict (the
#            image's oops; the RTI resets the SoC after it)
#          Kernel panic|Internal error: Oops
#            a Linux kernel panic or oops (the board's own Linux)
#          U-Boot SPL, every one after the first
#            pvr-3d-mipmap-hang.md step 1 ("U-Boot SPL"): a capture starts
#            with one boot banner, a second one is a reset in the capture
# Failing verdicts: watchdog* (board.sh watchdog_end), no_reset,
# done_with_resets (board.sh: done, but pvr_resets > 0).
#
# Prints, per row:
#   <label> image=<name|-> console=<yes|no> hwr=N fence=N wdog=N verdict=<v|missing>[  FLAG]
# (<name>: the board.sh name the verdict or console was found under), then
# one summary line. Exit 1 when any row is flagged (a failing verdict, hwr > 0
# or fence > 0) or no row or no directory is found; 0 otherwise, rows without
# a console or a verdict named in the summary as not checked
# (tree-verdicts-check.sh judges completeness); 2 on usage errors. It prints
# labels, names and counts only: no console text, so no board address.
set -euo pipefail

me=${0##*/}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

if [ "${1:-}" = --selftest ] && [ $# -eq 1 ]; then
  exec bash "$here/console-scan-selftest.sh"
fi
if [ $# -ne 2 ]; then
  echo "usage: $me <tree-file> <sha8> | $me --selftest" >&2
  exit 2
fi
tree=$1
sha=$2
if [ ! -r "$tree" ]; then
  echo "$me: cannot read $tree" >&2
  exit 2
fi
case $sha in
  [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]) ;;
  *) echo "$me: sha8 must be 8 lowercase hex digits: $sha" >&2; exit 2 ;;
esac

hwr_re='render: HWR during fence|render freelists: .*GPU recoveries [1-9]'
fence_re='render: fence [0-9]+ timeout|(pvr_backend|render): .*did not complete'
wdog_re='rti_arm: feeding bound of|RTI feeder lifetime over|ZEPHYR FATAL ERROR|Kernel panic|Internal error: Oops'
spl_re='U-Boot SPL'

logdir=$here/log
stem=$(basename "$tree" .txt)
set_name=${stem%-tree}

dirs=()
for d in "$logdir"/*"$set_name"-"$sha"*; do
  [ -d "$d" ] && dirs+=("$d")
done

# Verdict lines of every directory, in order.
verdicts=""
for d in "${dirs[@]}"; do
  for f in "$d"/*; do
    [ -f "$f" ] || continue
    verdicts+=$(grep -aE '^board\.sh [^ ]+ [^ ]+ rc=[0-9-]+ verdict=' "$f" || true)$'\n'
  done
done

# verdict_of LABEL TAGGED -> "<name> <verdict>" of the last line, or nothing
verdict_of() {
  printf '%s' "$verdicts" | awk -v l="$1" -v t="$2" '
    $1 != "board.sh" { next }
    $3 == l { ex = $3 " " $5 }
    t && substr($3, 1, length(l) + 1) == l "-" { tg = $3 " " $5 }
    END { v = (ex != "") ? ex : tg; sub(/ verdict=/, " ", v); if (v != "") print v }'
}

# console_of LABEL TAGGED -> path of the row's last console, or nothing
console_of() {
  local l=$1 t=$2 d n c last=""
  local names=("$l")
  [ "$t" = 1 ] && names+=("$l-*")
  for d in "${dirs[@]}"; do
    for n in "${names[@]}"; do
      # shellcheck disable=SC2206  # $n is a glob on purpose ("img2-*")
      local cands=("$d"/$n.console.txt "$d"/$n/console.txt "$d"/*-$n-"$sha"/console.txt "$d"/*/*-$n-"$sha"/console.txt)
      for c in "${cands[@]}"; do
        [ -f "$c" ] && last=$c
      done
    done
  done
  [ -n "$last" ] && printf '%s\n' "$last"
  return 0
}

# count FILE REGEX -> number of lines that match
count() { grep -acE "$2" "$1" || true; }

labels=$(awk '
  /^# image / { l = $3; sub(/:.*/, "", l); pending = l; next }
  /^#/ || /^[ \t]*$/ { next }
  { idx++; if (pending != "") print pending, 0; else print "img" idx, 1; pending = "" }' "$tree")

echo "tree: $tree  set: $set_name  sha8: $sha  directories: ${#dirs[@]}"
rows=0 flagged=0 nocon=0 nover=0 hsum=0 fsum=0 wsum=0
while read -r lab tagged; do
  [ -n "$lab" ] || continue
  rows=$((rows + 1))
  vv=$(verdict_of "$lab" "$tagged")
  name=${vv% *} v=${vv#* }
  if [ -z "$vv" ]; then name=- v=missing nover=$((nover + 1)); fi
  con=$(console_of "$lab" "$tagged")
  h=0 f=0 w=0 has=no
  if [ -n "$con" ]; then
    has=yes
    h=$(count "$con" "$hwr_re")
    f=$(count "$con" "$fence_re")
    w=$(count "$con" "$wdog_re")
    s=$(count "$con" "$spl_re")
    [ "$s" -gt 1 ] && w=$((w + s - 1))
    if [ "$name" = - ]; then
      name=${con%/console.txt}
      name=${name%.console.txt}
      name=${name##*/}
    fi
  else
    nocon=$((nocon + 1))
  fi
  flag=""
  case $v in
    watchdog* | no_reset | done_with_resets) flag=1 ;;
  esac
  if [ "$h" -gt 0 ] || [ "$f" -gt 0 ]; then flag=1; fi
  [ -n "$flag" ] && flagged=$((flagged + 1))
  hsum=$((hsum + h)) fsum=$((fsum + f)) wsum=$((wsum + w))
  printf '%s image=%s console=%s hwr=%s fence=%s wdog=%s verdict=%s%s\n' \
    "$lab" "$name" "$has" "$h" "$f" "$w" "$v" "${flag:+  FLAG}"
done <<<"$labels"

result=OK
if [ "$rows" -eq 0 ] || [ ${#dirs[@]} -eq 0 ] || [ "$flagged" -gt 0 ]; then result=FAIL; fi
note=""
if [ "$result" = OK ] && [ $((nocon + nover)) -gt 0 ]; then note="  (rows without a console or a verdict: not checked)"; fi
echo "console-scan: $result  rows: $rows  flagged: $flagged  hwr: $hsum  fence: $fsum  wdog: $wsum  no console: $nocon  no verdict: $nover$note"
[ "$result" = OK ]
