#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of check-x2-signoff.py on synthetic RESULTS.md / STATUS.md.
set -u
here=$(cd "$(dirname "$0")" && pwd)
chk="$here/check-x2-signoff.py"
w=$(mktemp -d "${TMPDIR:-/tmp}/x2signoff.XXXXXX"); trap 'rm -rf "$w"' EXIT
fail=0
C1=aaaaaaaa1 C2=bbbbbbbb2

mk() { # mk <dir> <commit-tree|-> <commit-gm|-> <commit-gt|-> [extra line]
  mkdir -p "$1"
  {
    echo '| Board | Pass | Fail |'
    if [ "$2" != - ]; then echo "| Armadillo-X2, uboot-mmc, 29 entries (dEQP-GLES2, main \`$2\`, records/x2/deqp-$2/) | 17,318 | **0** |"; fi
    if [ "$3" != - ]; then echo "| Armadillo-X2 | glmark2-es2 800x600: score 40, 33 scenes, uboot-mmc, main \`$3\`, records/x2/common-$3/ |"; fi
    if [ "$4" != - ]; then echo "| Armadillo-X2, uboot-mmc | gl_test 49 of 49, verdict=done, main \`$4\`, records/x2/common-$4/ |"; fi
    echo "| i.MX8MP | 42, 33 scenes; gl_test 49 of 49; measured on the Armadillo-X2 (records/x2/x, kexec-dev, uboot-mmc, main \`dddddddd\`) |"
    if [ -n "${5:-}" ]; then echo "$5"; fi
  } > "$1/R.md"
  echo "- Armadillo-X2 (uboot-mmc, main $C1): dEQP-GLES2 0 failures, glmark2 score 40, gl_test done." > "$1/S.md"
}
case_() { # name want-exit dir
  out=$(python3 "$chk" "$3/R.md" "$3/S.md"); rc=$?
  if { [ "$2" = 0 ] && [ $rc = 0 ] && grep -q '^x2-signoff: PASS$' <<<"$out"; } ||
     { [ "$2" = 1 ] && [ $rc != 0 ] && grep -q '^x2-signoff: FAIL$' <<<"$out"; }; then
    echo "ok   $1"
  else echo "FAIL $1"; echo "$out" | sed 's/^/     /'; fail=1; fi
}

mk "$w/pass" $C1 $C1 $C1;                       case_ "pass (stand-in kexec-dev row beside it ignored)" 0 "$w/pass"
mk "$w/notree" - $C1 $C1;                       case_ "missing tree row" 1 "$w/notree"
mk "$w/two" $C1 $C2 $C1;                        case_ "rows from two commits" 1 "$w/two"
mk "$w/kexec" $C1 $C1 $C1 "| Armadillo-X2, kexec-dev | dEQP-GLES2 records/x2/dev |"
                                                case_ "kexec-dev X2 row" 1 "$w/kexec"
mk "$w/standin" - - -;                          case_ "stand-in rows alone do not count" 1 "$w/standin"
mk "$w/nostatus" $C1 $C1 $C1; echo "- nothing" > "$w/nostatus/S.md"
                                                case_ "STATUS without summary" 1 "$w/nostatus"
out=$(python3 "$chk"); rc=$?
if [ $rc != 0 ] && grep -q '^x2-signoff: FAIL$' <<<"$out"; then echo "ok   current tree FAIL"
else echo "FAIL current tree"; echo "$out"; fail=1; fi
exit $fail
