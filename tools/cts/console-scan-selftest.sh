#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/console-scan.sh
# Self-test of console-scan.sh on synthetic slices in $TMPDIR: a clean row, an
# HWR row and a watchdog row, alone and together, plus a fence-timeout line,
# board.sh's img<N>-<tag> names in a run directory and usage errors. No board,
# no addresses.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
if [ -z "${TMPDIR:-}" ] || [ ! -d "$TMPDIR" ]; then
  echo "console-scan-selftest: needs TMPDIR, a directory on disk" >&2
  exit 2
fi
work=$(mktemp -d "$TMPDIR/cscanst.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/cts/log"
cp "$here/console-scan.sh" "$work/cts/"
scan=$work/cts/console-scan.sh
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

sha=0123abcd
# console FILE KIND: a synthetic console of one image
console() {
  {
    echo "U-Boot SPL 2024.04 (Nov 01 2026 - 00:00:00 +0000)"
    echo "[00:00:01.000] deqp: build x"
    echo "[00:00:02.000] Test case 'dEQP-GLES3.functional.x.a'.."
    case $2 in
      clean) echo "[00:00:03.000] deqp: Pass dEQP-GLES3.functional.x.a"
             echo "[00:00:04.000] render freelists: 1 grown, GPU recoveries 0 (HWR counter 0)" ;;
      hwr) echo "[00:00:23.000] <err> render: HWR during fence 12 (counter 0 -> 1)"
           echo "[00:00:24.000] deqp: Fail dEQP-GLES3.functional.x.a" ;;
      wdog) echo "[00:09:59.000] <wrn> rti_arm: feeding bound of 600 s over after 600 feeds; the RTI resets the SoC"
            echo "U-Boot SPL 2024.04 (Nov 01 2026 - 00:00:00 +0000)" ;;
      fence) echo "[00:00:22.000] pvr_backend: kick 7 did not complete (-110)"
             echo "[00:00:23.000] <err> render: fence 7 timeout (ufo=0) waiting on the 3D" ;;
    esac
    echo "[00:10:00.000] deqp: summary: 1 run"
  } >"$1"
}
# slice SET ROWS...: one slice of <set> at $sha, ROWS as label:kind:verdict
slice() {
  local set=$1 d r lab kind v
  shift
  d=$work/cts/log/2026-11-28-$set-$sha-rows01-03
  mkdir -p "$d"
  for r in "$@"; do
    IFS=: read -r lab kind v <<<"$r"
    console "$d/$lab.console.txt" "$kind"
    echo "board.sh am62p $lab rc=0 verdict=$v boot=uboot-mmc row boot_verdict=done result=x resets=0" >>"$d/verdicts.txt"
  done
}
# tree SET LABELS...: a tree file, one labelled filter per label
tree() {
  local set=$1 l
  shift
  for l in "$@"; do printf '# image %s:\ndEQP-GLES3.functional.%s.*\n' "$l" "$l"; done >"$work/$set-tree.txt"
}
# expect NAME WANT_RC SET: run the scan, keep its output in $out
out="" all=""
expect() {
  local rc=0
  out=$("$scan" "$work/$3-tree.txt" "$sha" 2>&1) || rc=$?
  all+=$out$'\n'
  if [ "$rc" = "$2" ]; then ok "$1 (rc $rc)"; else bad "$1: rc $rc, want $2"; printf '%s\n' "$out"; fi
}
has() { # has NAME REGEX: $out has a line matching REGEX
  if grep -qE "$2" <<<"$out"; then ok "$1"; else bad "$1: no line /$2/"; printf '%s\n' "$out"; fi
}

# each fixture alone
tree x-clean-gles3 C
slice x-clean-gles3 C:clean:done
expect "clean row alone" 0 x-clean-gles3
has "clean row line" '^C image=C console=yes hwr=0 fence=0 wdog=0 verdict=done$'
has "clean summary" '^console-scan: OK  rows: 1  flagged: 0 '

tree x-hwr-gles3 H
slice x-hwr-gles3 H:hwr:done_with_resets
expect "HWR row alone" 1 x-hwr-gles3
has "HWR row line" '^H image=H console=yes hwr=1 fence=0 wdog=0 verdict=done_with_resets  FLAG$'

tree x-wdog-gles3 W
slice x-wdog-gles3 W:wdog:watchdog_end
expect "watchdog row alone" 1 x-wdog-gles3
has "watchdog row line" '^W image=W console=yes hwr=0 fence=0 wdog=2 verdict=watchdog_end  FLAG$'

# the HWR line alone fails a row whose verdict says done
tree x-hwrdone-gles3 H
slice x-hwrdone-gles3 H:hwr:done
expect "HWR line, verdict done" 1 x-hwrdone-gles3

# fence-timeout lines
tree x-fence-gles3 F
slice x-fence-gles3 F:fence:done
expect "fence row" 1 x-fence-gles3
has "fence row line" '^F image=F console=yes hwr=0 fence=2 wdog=0 verdict=done  FLAG$'

# the three together, and a row with nothing recorded
tree x-all-gles3 C H W M
slice x-all-gles3 C:clean:done H:hwr:done_with_resets W:wdog:no_reset
expect "three rows" 1 x-all-gles3
has "missing row line" '^M image=- console=no hwr=0 fence=0 wdog=0 verdict=missing$'
has "three-row summary" '^console-scan: FAIL  rows: 4  flagged: 2  hwr: 1  fence: 0  wdog: 2  no console: 1  no verdict: 1$'

# board.sh's names: unlabelled rows img<N>-<tag>, the console in a run
# directory; img2 never takes img20's lines
printf 'dEQP-GLES3.functional.a.*\ndEQP-GLES3.functional.b.*\n' >"$work/x-tag-gles3-tree.txt"
d=$work/cts/log/2026-11-28-x-tag-gles3-$sha-rows01-02
mkdir -p "$d/full/20261128-0100-img1-t-$sha" "$d/full/20261128-0110-img20-t-$sha"
console "$d/full/20261128-0100-img1-t-$sha/console.txt" clean
console "$d/full/20261128-0110-img20-t-$sha/console.txt" hwr
console "$d/img2-t.console.txt" clean
{
  echo "board.sh am62p img1-t rc=0 verdict=done boot=uboot-mmc"
  echo "board.sh am62p img20-t rc=0 verdict=done_with_resets boot=uboot-mmc"
  echo "board.sh am62p img2-t rc=0 verdict=done boot=uboot-mmc"
} >"$d/verdicts.txt"
expect "tagged names" 0 x-tag-gles3
has "img1 from its run directory" '^img1 image=img1-t console=yes hwr=0 fence=0 wdog=0 verdict=done$'
has "img2 not img20" '^img2 image=img2-t console=yes hwr=0 fence=0 wdog=0 verdict=done$'

# no directory of the commit: FAIL
tree x-none-gles3 A
expect "no directory" 1 x-none-gles3

# nothing that looks like an address in any output above
if grep -qE '([0-9]{1,3}\.){3}[0-9]{1,3}|/dev/tty' <<<"$all"; then bad "address in output"; else ok "no address in output"; fi

# usage errors
rc=0; "$scan" >/dev/null 2>&1 || rc=$?
if [ "$rc" = 2 ]; then ok "no arguments (rc 2)"; else bad "no arguments: rc $rc"; fi
rc=0; "$scan" "$work/x-clean-gles3-tree.txt" 0123ABCD >/dev/null 2>&1 || rc=$?
if [ "$rc" = 2 ]; then ok "bad sha8 (rc 2)"; else bad "bad sha8: rc $rc"; fi

if [ "$fail" = 0 ]; then echo "console-scan-selftest: OK"; exit 0; fi
echo "console-scan-selftest: FAIL"
exit 1
