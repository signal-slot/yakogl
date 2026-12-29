#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the scope selection (plan #374, criterion c1): a diff of the
# paths of c35b3702 (docs/es3-cts-failures.md, docs/es3/am62p-gles3-notpass.tsv)
# must reach every row that reads the document, by the reads record
# (tools/check_reads.py plan, which tools/gate/change.sh runs). The record and
# the row listing are fixtures (tools/testdata/scope_selftest); a reader left
# out of the selection must make the reach check fail, and so must a
# document deleted on main that the record still holds.
#
# gate-row: row: tools   scope selection reaches every reader of docs/es3-cts-failures.md (c35b3702)
# gate-row: run: bash tools/check_scope_selftest.sh
set -u
cd "$(dirname "$0")/.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check
fails=0
check() {
  checks_ran
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fails=$((fails + 1)); fi
}
fx=$top/tools/testdata/scope_selftest
tmp=$(mktemp -d "${TMPDIR:-/tmp}/scope_selftest.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
doc=docs/es3-cts-failures.md
tsv=docs/es3/am62p-gles3-notpass.tsv

tree=$tmp/tree
cp -r "$fx/tree" "$tree"
git -C "$tree" init -q && git -C "$tree" add . &&
  git -C "$tree" -c user.name=t -c user.email=t@t commit -qm parent
check "the fixture tree is committed" $?
rec=$(git -C "$tree" rev-parse HEAD)
sed "s/@COMMIT@/$rec/" "$fx/record.json" > "$tmp/full.json"
sed "s/@COMMIT@/$rec/" "$fx/record-dropped.json" > "$tmp/dropped.json"
: > "$tmp/stale"

# selection <record> <base> <path>...: the rows the diff reaches
selection() {
  local r=$1 base=$2
  shift 2
  (cd "$tree" && python3 -I "$top/tools/check_reads.py" plan "$r" "$tmp/stale" "$base" "$@") |
    sed -n 's/^want //p'
}
# reach <record> <base> <path>...: fails unless every row of the listing is selected
reach() {
  local sel
  sel=$(selection "$@") || return 2
  [ -n "$sel" ] || return 3
  while IFS= read -r row; do
    grep -qxF -- "$row" <<<"$sel" || { echo "  not reached: $row"; return 1; }
  done < <(grep -v "^#" "$fx/readers.txt")
}

# c35b3702: the document changed with its table; every reader is reached
reach "$tmp/full.json" HEAD $doc $tsv
check "c35b3702: a diff of its paths reaches every row that reads the document" $?
sel=$(selection "$tmp/full.json" HEAD $doc $tsv)
grep -qxF "tools    unrelated" <<<"$sel"
check "c35b3702: a row that does not read it is not reached" $((!$?))
# c35b3702 with one reader removed from the selection: the reach must fail
reach "$tmp/dropped.json" HEAD $doc $tsv > /dev/null
check "c35b3702: a reader removed from the selection fails the reach" $((!$?))

# the document deleted on main since the record; the record still holds it
git -C "$tree" rm -q $doc && git -C "$tree" -c user.name=t -c user.email=t@t commit -qm "delete the document"
check "the document is deleted on main" $?
reach "$tmp/full.json" HEAD $doc
check "deleted document: the record's readers are still reached" $?
reach "$tmp/dropped.json" HEAD $doc > /dev/null
check "deleted document: a reader removed from the selection fails the reach" $((!$?))

checks_end || exit 1
[ "$fails" -eq 0 ] || { echo "check_scope_selftest: $fails failed"; exit 1; }
echo "check_scope_selftest: ok"
