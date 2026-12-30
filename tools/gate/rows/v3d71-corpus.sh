#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The V3D 7.1 (Raspberry Pi 5) online back end over the shader sets it meets
# on the board: glmark2-es2's corpus, the dEQP-GLES2 shader library and the
# dEQP-GLES2 programs a host run harvests. Each test compiles every program
# through chain71 and checks each word with codec71 and verify71 against its
# pins. A missing corpus is a gap naming its knob (--probe), never a pass:
# the row sets the test's variable, and a test whose variable names no
# corpus fails instead of skipping. The glmark2 test is #[ignore]d for the
# other rows, so the row runs it with --include-ignored; a target that ran
# no test fails the row. A dEQP run that printed the test's skip line
# anyway fails the row too. Plain `cargo test`, not check.sh's cargo_test:
# the corpora are outside git, so no key of the test cache covers them. The
# row's summary goes to the log and its whole output to
# build/check/<test>.log.
#
# The two dEQP corpora are those of DEQP_GLES2_TEST_DIR and
# DEQP_ES2_PROGRAMS as check.sh started with them: it keeps the values for
# these rows in CORPUS71_ES2_DIR and CORPUS71_PROGRAMS and unsets the
# variables for every other row (the tests/ rows of the V3D feature set
# build the same test files and skip the corpus without them). Run by hand,
# the variables themselves are read.
#
# glmark2: the corpus is build/glmark2-corpus/shaders when the glmark2 corpus
# row (tools/gate/rows/tools-glmark2-corpus.sh) generated it in this run: it
# writes the lane glmark2-corpus, which this row reads, so it is planned
# with this row and has ended when this row starts, and it leaves a mark in
# the run's row directory. Otherwise this row generates the corpus from
# GLMARK2_SRC itself, with that row's run.sh line, into a directory of its
# own, so that it never reads a corpus an earlier run left.
# gate-row: row: test    glmark2 corpus at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_glmark2_corpus.rs)
# gate-row: run: tools/gate/rows/v3d71-corpus.sh glmark2
# gate-row: gap-unless: tools/gate/rows/v3d71-corpus.sh --probe glmark2
# gate-row: quick: no
# gate-row: uses: r:glmark2-corpus
# gate-row: tests: shaderc71_glmark2_corpus
#
# gate-row: row: test    dEQP-GLES2 shader library at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_es2_corpus.rs)
# gate-row: run: tools/gate/rows/v3d71-corpus.sh es2
# gate-row: gap-unless: tools/gate/rows/v3d71-corpus.sh --probe es2
# gate-row: quick: no
# gate-row: tests: shaderc71_es2_corpus
#
# gate-row: row: test    harvested dEQP-GLES2 programs at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_deqp_programs.rs)
# gate-row: run: tools/gate/rows/v3d71-corpus.sh programs
# gate-row: gap-unless: tools/gate/rows/v3d71-corpus.sh --probe programs
# gate-row: quick: no
# gate-row: tests: shaderc71_deqp_programs
set -u
config=host-test,gpu-v3d,shaderc-online,no-shader-table
es2_dir=${CORPUS71_ES2_DIR-${DEQP_GLES2_TEST_DIR-}}
programs=${CORPUS71_PROGRAMS-${DEQP_ES2_PROGRAMS-}}
# probe <set>: 0 when the set's corpus is there; else 1 and the gap's text
probe() {
  case "$1" in
  glmark2)
    [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ] && return 0
    echo "shaderc71_glmark2_corpus: no glmark2 tree at GLMARK2_SRC='${GLMARK2_SRC-}' to generate GLMARK2_CORPUS from (tools/cts/deps-env.sh --build GLMARK2_SRC): the glmark2 shaders were NOT compiled at 7.1"
    ;;
  es2)
    ls "${es2_dir:-/nonexistent}"/*.test >/dev/null 2>&1 && return 0
    echo "shaderc71_es2_corpus: no dEQP GLES2 shader library at DEQP_GLES2_TEST_DIR='$es2_dir' (tools/cts/deps-env.sh --build DEQP_GLES2_TEST_DIR): the library was NOT compiled at 7.1"
    ;;
  programs)
    [ -f "${programs:-/nonexistent}/index.tsv" ] && return 0
    echo "shaderc71_deqp_programs: no harvest at DEQP_ES2_PROGRAMS='$programs' (tools/cts/deps-env.sh --build DEQP_ES2_PROGRAMS): the dEQP-GLES2 programs were NOT compiled at 7.1"
    ;;
  *) echo "usage: tools/gate/rows/v3d71-corpus.sh [--probe] glmark2|es2|programs" >&2; exit 2 ;;
  esac
  return 1
}
if [ "${1-}" = --probe ]; then
  probe "${2-}"
  exit $?
fi
# corpus71_test <test> <VAR=value> [<skip line>]: the row's cargo test, its
# summary on the log and its whole output in build/check/<test>.log.
corpus71_test() {
  local t=$1 kv=$2 skipped=${3-} log="build/check/$1.log" status
  mkdir -p build/check || return 1
  env "$kv" cargo test --no-default-features --features "$config" --test "$t" -- --include-ignored --nocapture >"$log" 2>&1
  status=$?
  grep -E '^(test result|shaderc71 [a-z0-9 ]+: [0-9]|refused|mismatched|  7\.1-only)|panicked|FAILED' "$log" | head -40
  [ "$status" -eq 0 ] || { echo "cargo test --test $t exited $status (the whole output: $log)"; return 1; }
  if grep -E '^test result: ok\. 0 passed' "$log"; then
    echo "cargo test --test $t ran no test: nothing of it was checked (the whole output: $log)"
    return 1
  fi
  if [ -n "$skipped" ] && grep -qF "$skipped" "$log"; then
    echo "$t skipped its corpus although ${kv%%=*} was set: the corpus was NOT compiled (the whole output: $log)"
    return 1
  fi
}
case "${1-}" in
glmark2)
  corpus=build/glmark2-corpus/shaders
  if [ -z "${ROWS_ABS-}" ] || [ ! -e "$ROWS_ABS/glmark2-corpus.made" ]; then
    corpus=build/glmark2-host71/shaders
    mkdir -p build || exit 1
    GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-host71 powervr vivante \
      >build/glmark2-host71.log 2>&1 || { tail -20 build/glmark2-host71.log; exit 1; }
  fi
  [ -f "$corpus/index.txt" ] || { echo "no $corpus/index.txt: the glmark2 corpus was not generated"; exit 1; }
  corpus71_test shaderc71_glmark2_corpus "GLMARK2_CORPUS=$PWD/$corpus"
  ;;
es2) corpus71_test shaderc71_es2_corpus "DEQP_GLES2_TEST_DIR=$es2_dir" "DEQP_GLES2_TEST_DIR is not set" ;;
programs) corpus71_test shaderc71_deqp_programs "DEQP_ES2_PROGRAMS=$programs" "DEQP_ES2_PROGRAMS is not set" ;;
*) probe "${1-}" ;;
esac
