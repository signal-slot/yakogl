#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pi4-rerun-set.py (the dEQP-GLES3 images a set of cases needs rerun)
# against the tree and mustpass list, with its --families / --fixed-after
# and --notpass (slices.py state output) inputs. Host only.
# gate-row: row: tools   pi4-rerun-set-selftest.sh (the Pi 4 dEQP-GLES3 images a set of fixed cases needs rerun)
# gate-row: run: no_board_env bash tools/cts/pi4-rerun-set-selftest.sh
#
#   tools/cts/pi4-rerun-set-selftest.sh
#
# Host-only check of tools/cts/pi4-rerun-set.py on the real tree and mustpass
# list; fixtures (case lists, a families file, a not-pass tsv) are made under
# mktemp -d in $TMPDIR. Nothing here is a board run. It checks:
#   - a case in a re-split label (T17aa) names that label alone
#   - a glob spanning two images (texture.shadow: T08 + T09)
#   - a case or glob not in the mustpass list is an error (exit 1, no output)
#   - --fixed-after: the globs of the families whose 4th column is a commit;
#     pending:, '-' and an empty 4th column left out; a commit already in the
#     build left out
#   - --notpass limits the cases to the not-Pass rows
#   - stdin input, tree order of the output, no input (exit 2)
#   - a --families glob with no mustpass case does not end the run and is
#     named on stderr (a name a tree filter selects adds its image); the same
#     name in CASES stays an error; the committed families file runs
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/pi4-rerun-set.py
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
chk() { local l=$1; shift; if "$@"; then ok "$l"; else bad "$l"; fi; }

WORK=$(mktemp -d "${TMPDIR:-.}/pi4-rerun-set.XXXXXX") || exit 2
trap 'rm -rf "$WORK"' EXIT
T() { python3 -I "$TOOL" "$@"; }
eq() { [ "$1" = "$2" ]; }

F=dEQP-GLES3.functional.
TAB=$(printf '\t')

# a case in a re-split label
RS=${F}texture.wrap.etc2_eac_rgba8.clamp_clamp_nearest_npot
echo "$RS" > "$WORK/resplit.txt"
chk "re-split case -> T17aa 1" eq "$(T "$WORK/resplit.txt")" "T17aa${TAB}1"

# a glob spanning two images, from stdin
chk "shadow glob -> T08, T09" eq "$(echo "${F}texture.shadow.*" | T | cut -f1 | tr '\n' ' ')" "T08 T09 "

# tree order, not input order; a name and a glob of the same image counted once
printf '%s\n%s\n%s\n' "${F}texture.shadow.2d.*" "$RS" "${F}texture.shadow.*" > "$WORK/two.txt"
chk "output in tree order" eq "$(T "$WORK/two.txt" | cut -f1 | tr '\n' ' ')" "T08 T09 T17aa "

# errors: not in the mustpass list
echo "${F}texture.no_such_group.case" > "$WORK/bad.txt"
out=$(T "$WORK/bad.txt" 2>"$WORK/err"); rc=$?
chk "unknown case: exit 1, no output" test "$rc" = 1 -a -z "$out"
chk "unknown case named in the error" grep -q 'texture.no_such_group.case is not a case' "$WORK/err"
echo "${F}texture.no_such_group.*" > "$WORK/badglob.txt"
out=$(T "$WORK/badglob.txt" 2>/dev/null); rc=$?
chk "glob matching nothing: exit 1" test "$rc" = 1 -a -z "$out"
printf '%s\n%s\n' "$RS" "${F}nope.x" > "$WORK/mixed.txt"
out=$(T "$WORK/mixed.txt" 2>/dev/null); rc=$?
chk "one bad line spoils the run, nothing printed" test "$rc" = 1 -a -z "$out"

# no input
chk "no input: exit 2" test "$(T </dev/null >/dev/null 2>&1; echo $?)" = 2

# --notpass
cat > "$WORK/np.tsv" <<EOT
# header
T08.console.txt:Fail ${F}texture.shadow.2d.linear.always_depth24_stencil8
T09.console.txt:NotSupported ${F}texture.shadow.cube.linear.always_depth24_stencil8
EOT
chk "--notpass keeps only the listed rows" eq "$(echo "${F}texture.shadow.*" | T --notpass "$WORK/np.tsv" | tr '\n' ' ')" "T08${TAB}1 T09${TAB}1 "
printf '%s\n' "T08.console.txt:Pass ${F}texture.shadow.2d.linear.always_depth24_stencil8" > "$WORK/np2.tsv"
chk "--notpass: a Pass row is not not-Pass" eq "$(echo "${F}texture.shadow.*" | T --notpass "$WORK/np2.tsv")" ""

# --notpass on rows of a reTerminal (CM4) session dir
# (<date>-reterminal-pi4-gles3-<sha8>-rowsAA-BB/<LABEL>.console.txt:<Status> <case>)
RT=$HERE/testdata/pi4-rerun-set/reterminal
chk "--notpass reterminal rows: Fail/NotSupported kept, Pass dropped" eq "$(echo "${F}texture.shadow.*" | T --notpass "$RT/notpass.tsv" | tr '\n' ' ')" "T08${TAB}1 T09${TAB}1 "
sed 's/^[^:]*://' "$RT/notpass.tsv" > "$WORK/np-bare.tsv"
chk "--notpass: reterminal record prefix or none, same cases" eq "$(echo "${F}texture.shadow.*" | T --cases --notpass "$RT/notpass.tsv")" "$(echo "${F}texture.shadow.*" | T --cases --notpass "$WORK/np-bare.tsv")"

# --fixed-after
HEAD=$(git -C "$HERE" rev-parse HEAD 2>/dev/null)
PREV=$(git -C "$HERE" rev-parse HEAD~1 2>/dev/null)
{
  echo '# a families file'
  printf 'fam-shadow\t%s\t-\tdeadbeef0000\n' "${F}texture.shadow.2d.*"
  printf 'fam-wrap\t%s\t-\tpending:fix-x\n' "$RS"
  printf 'fam-open\t%s\n' "${F}texture.size.*"
  printf 'fam-dash\t%s\t-\t-\n' "${F}texture.size.*"
} > "$WORK/fam.txt"
chk "--fixed-after: only the commit rule (T08 only)" eq "$(T --families "$WORK/fam.txt" --fixed-after 1234abcd)" "T08${TAB}144"
chk "--fixed-after needs --families" test "$(T --fixed-after abc </dev/null >/dev/null 2>&1; echo $?)" = 1
if [ -n "$HEAD" ] && [ -n "$PREV" ]; then
  printf 'fam-old\t%s\t-\t%s\n' "${F}texture.shadow.2d.*" "$PREV" > "$WORK/fam2.txt"
  printf 'fam-self\t%s\t-\t%s@2026-12-04\n' "$RS" "$HEAD" >> "$WORK/fam2.txt"
  chk "--fixed-after HEAD: commits in the build are left out" eq "$(T --families "$WORK/fam2.txt" --fixed-after "$HEAD")" ""
  chk "--fixed-after HEAD~1: HEAD (with @date) is after it" eq "$(T --families "$WORK/fam2.txt" --fixed-after "$PREV")" "T17aa${TAB}1"
else
  ok "(no git history: the ancestor checks are skipped)"
fi

# families rules that select no mustpass case
OUT=${F}shaders.constant_expressions.other.complex_fragment
NOROW=dEQP-GLES3.no_such_group.case
NOGLOB=${F}shaders.derivate.*.fbo_msaa*
{
  printf 'fam-shadow\t%s\t-\tdeadbeef0000\n' "${F}texture.shadow.2d.*"
  printf 'fam-outside\t%s,%s,%s\t-\tdeadbeef0000\n' "$OUT" "$NOROW" "$NOGLOB"
} > "$WORK/fam3.txt"
out=$(T --cases --families "$WORK/fam3.txt" --fixed-after 1234abcd 2>"$WORK/err"); rc=$?
chk "families outside the mustpass: exit 0" test "$rc" = 0
chk "a name a tree filter selects: its image (S01)" eq "$(printf '%s\n' "$out" | grep -v '^  ' | cut -f1 | tr '\n' ' ')" "S01 T08 "
chk "--cases lists that name" eq "$(printf '%s\n' "$out" | grep -cxF "  $OUT")" 1
chk "that name is named with its rule" grep -qF "rule fam-outside: $OUT: not in the mustpass list, image S01" "$WORK/err"
chk "a name no filter selects is named, left out" grep -qF "rule fam-outside: $NOROW: selects no mustpass case, left out" "$WORK/err"
chk "a glob with no mustpass case is named, left out" grep -qF "rule fam-outside: $NOGLOB: selects no mustpass case, left out" "$WORK/err"
printf '%s\n' "T.console.txt:Fail $OUT" > "$WORK/np3.tsv"
chk "--notpass applies to such a name too" eq "$(T --families "$WORK/fam3.txt" --fixed-after 1234abcd --notpass "$WORK/np3.tsv" 2>/dev/null)" "S01${TAB}1"
echo "$OUT" > "$WORK/outside.txt"
out=$(T "$WORK/outside.txt" 2>"$WORK/err"); rc=$?
chk "the same name in CASES: exit 1, no output" test "$rc" = 1 -a -z "$out"
out=$(T --families "$WORK/fam3.txt" --fixed-after 1234abcd "$WORK/outside.txt" 2>/dev/null); rc=$?
chk "CASES stays strict beside --families" test "$rc" = 1 -a -z "$out"

# the committed families file; a sha git does not know takes every commit rule
out=$(T --families "$HERE/pi4-gles3-families.txt" --fixed-after 000000000000 2>"$WORK/err"); rc=$?
chk "committed families file: exit 0, images printed" test "$rc" = 0 -a -n "$out"

printf '\n%d ok, %d failed\n' "$pass" "$fail"
[ "$fail" = 0 ]
