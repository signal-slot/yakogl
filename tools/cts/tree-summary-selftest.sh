#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tree-summary.sh reads plain, "row NN: " prefixed and tagged verdict lines.
# Host only.
# gate-row: row: tools   tree-summary-selftest.sh (tree-summary.sh verdict line forms)
# gate-row: run: no_board_env bash tools/cts/tree-summary-selftest.sh
# Self-test of tree-summary.sh: which verdict-line forms it reads (plain,
# "row NN: " prefixed, tagged labels). Checks the rows it reads, no counts.
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d "${TMPDIR:-/var/tmp}/tsumst.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
tree=$work/x1-gles3-tree.txt
printf '%s\n' 'dEQP-GLES3.a.*' 'dEQP-GLES3.b.*' >"$tree"
d=$work/log/d-x1-gles3-aaaaaaaa
mkdir -p "$d"
printf 'dEQP-GLES3.a.one\tPass\ndEQP-GLES3.b.one\tFail\n' >"$d/cases.tsv"
run() { LOGDIR=$work/log MUSTPASS=/dev/null "$here/tree-summary.sh" "$tree" aaaaaaaa; }

# (a) plain lines, exact labels
{ echo "board.sh x1 img1 rc=0 verdict=done resets=0"
  echo "board.sh x1 img2 rc=0 verdict=done resets=0"; } >"$d/console.log"
out=$(run); rc=$?
if [ $rc -eq 0 ] && printf '%s\n' "$out" | grep -qE '^img1 +1 .* done$'; then ok "plain lines"
else bad "plain lines"; echo "$out"; fi

# (b) "row NN: " prefix and tagged labels, as a merged slice README has them
{ echo "row 01: board.sh x1 img1-aaaaaaaa rc=0 verdict=done resets=0"
  echo "row 02: board.sh x1 img2-aaaaaaaa rc=4 verdict=done_with_resets resets=3"; } >"$d/console.log"
out=$(run); rc=$?
if [ $rc -eq 0 ] && printf '%s\n' "$out" | grep -qE '^img1 +1 .* done$' &&
  printf '%s\n' "$out" | grep -qE '^img2 +2 .* done_with_resets \(resets=3\)$'; then ok "row NN: prefix, tagged labels"
else bad "row NN: prefix"; echo "$out"; fi

# (c) a missing row stays missing; img2 is not satisfied by img20-x
echo "row 01: board.sh x1 img20-aaaaaaaa rc=0 verdict=done resets=0" >"$d/console.log"
out=$(run); rc=$?
if [ $rc -eq 1 ] && printf '%s\n' "$out" | grep -qE '^img1 .* missing$'; then ok "missing row"
else bad "missing row"; echo "$out"; fi

if [ $fail -eq 0 ]; then echo "tree-summary-selftest: OK"; fi
exit $fail
