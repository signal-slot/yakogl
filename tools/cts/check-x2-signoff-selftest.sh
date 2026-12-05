#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/check-x2-signoff-selftest.sh
#
# Self-test of check-x2-signoff.py on synthetic RESULTS.md / STATUS.md files
# written to $TMPDIR (no record, no board). Cases: every row present from one
# commit (PASS, with i.MX8MP stand-in rows measured on the X2 beside them,
# one of them kexec-dev); a missing tree row; a tree row with failures; rows
# from two commits; a kexec-dev X2 row; stand-in rows alone (FAIL: they do not
# count); STATUS.md without the summary; an unreadable file (exit 2). Only
# synthetic inputs: the tree's own files give FAIL until the X2's sign-off
# rows exist and PASS after, so they are no case here.
set -u
here=$(cd "$(dirname "$0")" && pwd)
chk="$here/check-x2-signoff.py"
W=$(mktemp -d "${TMPDIR:-/tmp}/x2so.XXXXXX") || exit 2
trap 'rm -rf "$W"' EXIT
fail=0
C1=1a2b3c4d C2=5e6f7a8b

# mk <dir> <tree commit|-> <common commit|-> [tree Fail cell] [extra RESULTS line]
mk() {
  local d=$1 tc=$2 cc=$3 tf=${4:-**0**} extra=${5:-}
  mkdir -p "$d"
  {
    echo '# Board results'
    echo
    echo '## ES 2.0: dEQP-GLES2 (stage 1, met)'
    echo
    echo '| Board | Pass | Fail | NotSupported | QualityWarning / CompatibilityWarning | GPU resets |'
    echo '|---|---:|---:|---:|---|---:|'
    echo "| i.MX8MP, 29 entries (re-run at \`0fbe61a3\`, measured on the Armadillo-X2, \`uboot-mmc\`, \`records/x2/deqp-0fbe61a3/\`) | 17,318 | **0** | 34 | 19 (other) | 0 |"
    [ "$tc" != - ] && echo "| Armadillo-X2, 29 entries (\`uboot-mmc\`, main \`$tc\`, 2026-12-10, \`records/x2/deqp-$tc/\`, 17,371 cases begun) | 17,318 | $tf | 34 | 19 (other) | 0 |"
    echo
    echo '## Common set (stage 2 input)'
    echo
    echo '| Board | glmark2-es2 | gl_test | GPU resets |'
    echo '|---|---|---|---:|'
    echo "| i.MX8MP | 42, 33 scenes, 0 failed, 0 GL errors; measured on the Armadillo-X2 by kexec-dev, main \`$C1\` (\`records/x2/common-$C1/\`) | 49 of 49 | 0 |"
    [ "$cc" != - ] && echo "| Armadillo-X2 | 42, 33 scenes, 0 failed, 0 GL errors; main \`$cc\`, 2026-12-10 (\`uboot-mmc\`, \`records/x2/common-$cc/\`, GM \`verdict=done\`) | 49 of 49 (GT \`verdict=done\`, 0 failed) | 0 |"
    [ -n "$extra" ] && echo "$extra"
    echo
    echo '## ES 3.0: dEQP-GLES3 (stage 4)'
  } > "$d/RESULTS.md"
  {
    echo '# CTS の状況'
    echo "- **Armadillo-X2（i.MX 8M Plus、GC7000UL）。** main $C1 を U-Boot が eMMC から起動（uboot-mmc）: dEQP-GLES2 全ツリー失敗 0、glmark2 42（33 シーン）、gl_test 49/49。"
    echo "- i.MX8MP の共通セット（Armadillo-X2 で測定、measured on the Armadillo-X2）: glmark2 42、gl_test 49/49、dEQP-GLES2 失敗 0、main $C2。"
  } > "$d/STATUS.md"
}

# case_ <name> <want exit> <dir> [line that must be in the output]
case_() {
  local out rc
  out=$(python3 "$chk" "$3/RESULTS.md" "$3/STATUS.md" 2>&1); rc=$?
  local verdict='^x2-signoff: FAIL$'
  [ "$2" = 0 ] && verdict='^x2-signoff: PASS$'
  if [ "$rc" = "$2" ] && { [ "$2" = 2 ] || grep -q "$verdict" <<<"$out"; } &&
     { [ -z "${4:-}" ] || grep -q -- "$4" <<<"$out"; }; then
    echo "ok   $1"
  else
    echo "FAIL $1 (exit $rc, want $2)"; sed 's/^/     /' <<<"$out"; fail=1
  fi
}

mk "$W/pass" $C1 $C1
case_ "pass, stand-in rows beside it ignored" 0 "$W/pass" 'no kexec-dev X2 row  *ok'
mk "$W/notree" - $C1
case_ "missing tree row" 1 "$W/notree" 'tree  *missing'
mk "$W/treefail" $C1 $C1 '**3**'
case_ "tree row with 3 failures" 1 "$W/treefail" 'tree  *missing'
mk "$W/two" $C1 $C2
case_ "rows from two commits" 1 "$W/two" 'one commit  *missing'
mk "$W/kexec" $C1 $C1 '**0**' "| Armadillo-X2 | 40, 33 scenes; kexec-dev, main \`$C1\` (\`records/x2/common-dev-$C1/\`) | 49 of 49 | 0 |"
case_ "kexec-dev X2 row" 1 "$W/kexec" 'no kexec-dev X2 row  *missing'
mk "$W/standin" - -
case_ "stand-in rows alone do not count" 1 "$W/standin" 'gl_test  *missing'
mk "$W/nostatus" $C1 $C1
echo '# CTS の状況' > "$W/nostatus/STATUS.md"
case_ "STATUS.md without the X2 summary" 1 "$W/nostatus" 'STATUS  *missing'
mkdir -p "$W/none"
case_ "unreadable files" 2 "$W/none"

exit $fail
