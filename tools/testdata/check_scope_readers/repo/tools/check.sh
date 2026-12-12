#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A miniature of tools/check.sh for tools/check_scope_readers_selftest.py:
# the path-to-scope map with --scope-of, and rows under `scope` lines. It
# runs nothing: every mode is the plan.
set -u
cd "$(dirname "$0")/.." || exit 2
scope_of_path() {
  case "$1" in
  docs/*) echo docs ;;
  shaders/*) echo shaders ;;
  tests/*.md) echo docs ;;
  tests/*) echo tests ;;
  tools/testdata/* | tools/doc_check*) echo tools ;;
  *) echo all ;;
  esac
}
if [ "${1-}" = "--scope-of" ]; then
  shift
  for sp in "$@"; do echo "$sp $(scope_of_path "$sp")"; done
  exit 0
fi
ROW_SCOPES=all
ROW_TESTS=
scope() { ROW_SCOPES="$*"; }
tests_row() { ROW_TESTS="$*"; }
step() {
  ROW_TESTS=
  echo "plan  $1"
}
# a row's command that is a function of this script
words_listed() {
  cargo test --test "$1" && grep -c . shaders/list.txt
}

scope tools
step "tools   doc_check self-test" bash tools/doc_check_test.sh
# the live document is checked by the checker's own row, which it reaches
scope docs tools
step "tools   docs/table.md has its section" bash tools/doc_check.sh docs/table.md
for t in words; do
  scope lib tests
  step "test    lib ($t)" cargo test --features lib --test "$t"
done
scope lib shaders
tests_row words
step "test    lib (words, and the list)" words_listed words
scope lib tests
step "test    lib" cargo test --features lib
echo "check.sh: plan only"
