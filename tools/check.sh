#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# What to run before pushing. This script is the gate, locally and in the
# CI (.github/workflows/gate.yml), and a red fmt or a single warning is a
# defect rather than a matter of taste: main arrived unformatted twice in one day, and a
# build that already prints a warning is one where the next real warning is
# invisible -- which is how three unused_unsafe of my own survived (283cc56)
# and how a function with no callers did (7715e3f).
#
#   tools/check.sh                   every row: what CI runs
#   tools/check.sh --changed <base>  the rows the diff from <base> can reach
#   tools/check.sh --local <base>    the same, but a diff that reaches everything
#                                    runs the local set only (what tools/land.sh
#                                    runs before a push)
#   tools/check.sh --quick           most of the full plan's rows, for a tight
#                                    edit loop (its rows: YAKOGL_CHECK_PLAN=1
#                                    tools/check.sh --quick prints the plan and
#                                    runs none; without --quick it prints the
#                                    full plan's): fmt, the no_std capi
#                                    build, clippy in every GPU configuration,
#                                    the full test suite in the PowerVR
#                                    configuration and each GPU's focused
#                                    tests (the Vivante knobs, the V3D GL
#                                    suite with its ES 2.0 twins, the Mali
#                                    packers and ISA); the generated-file and
#                                    third_party checks; the host-side C,
#                                    OSAL, Mesa-reference and gl_test rows;
#                                    the aarch64 lints and checks; three of
#                                    the release archives built with --quick
#                                    (the control and the AM62P image); and the tools'
#                                    self-tests (this script's own among
#                                    them) and helper crates. Not run: the
#                                    full gate's other feature
#                                    configurations, the host tests of the
#                                    compiler-less precompiled tier, the
#                                    table proofs, the committed table's
#                                    reproduction with Mesa's compiler, the
#                                    Zephyr images and the glmark2 corpus.
#   tools/check.sh --no-clippy ...   leave out every clippy row (a pull request's
#                                    CI run; the nightly runs them). They are
#                                    counted apart in the summary ("N clippy
#                                    rows left to the nightly"), never a gap.
#                                    YAKOGL_CHECK_NO_CLIPPY=1 does the same.
#   tools/check.sh --only <ERE> ...  of the rows the mode selects, run only
#                                    those whose title matches the extended
#                                    regex (a gate walk of a few rows, e.g.
#                                    --only 'gate_st' --changed <base>). The
#                                    others are counted apart in the summary
#                                    ("N rows left out by --only"), neither
#                                    ok nor gap; a matching gap stays a gap.
#   tools/check.sh --jobs N ...      up to N rows at once (YAKOGL_CHECK_JOBS);
#                                    the log stays in the script's order
#   tools/check.sh --until T ...     start no row at or after the Unix time T
#                                    (seconds): the rows started before it
#                                    end, every later one is `left ... (not
#                                    started: --until)` and counted apart.
#                                    Such a row is not run and not a pass:
#                                    with no failure and no gap the exit
#                                    status is 3, never 0. A run that must
#                                    give a result within a limit uses it
#                                    (.github/workflows/main-watch.yml).
#   tools/check.sh --carry F ...     take over from an earlier run: F holds
#                                    the rows it passed, each at its
#                                    commit; a row whose pass the change
#                                    since does not reach is not run, one
#                                    with a pass it reaches runs after the
#                                    rows with no pass, and F is written
#                                    again with this run's passes
#                                    (tools/gate/carry.sh; main-watch.yml)
#   tools/check.sh --stop-at-failure ...
#                                    start no row once a row has failed:
#                                    the rows that run at that moment end,
#                                    every later one is `left ... (not
#                                    started: a row failed)` and counted
#                                    apart. The run is red by the failed
#                                    row; a row left may hide a second
#                                    failure, which the next run shows. A
#                                    pull request's CI run uses it
#                                    (.github/workflows/gate.yml): its
#                                    author hears of the failure when the
#                                    running rows end, not when every row
#                                    has. The nightly and main run every
#                                    row.
#   YAKOGL_CHECK_FIRST=F tools/check.sh ...
#                                    the rows whose titles F holds, one a
#                                    line, start before the others; every
#                                    row runs or is answered as without it
#                                    (tools/gate/first.sh). A pull request's
#                                    CI run names the rows that failed in its
#                                    previous run.
#
# However many rows run at once, the compilers they start share one memory
# budget sized by the host's free memory (the compilers' memory below,
# YAKOGL_CHECK_MEM_BUDGET_MB).
#
# A test row builds its binaries and runs them concurrently, and skips a
# binary that passed on main with the same key (cargo_test below:
# YAKOGL_CHECK_TEST_JOBS, YAKOGL_TEST_OK, YAKOGL_CHECK_RECORD,
# YAKOGL_CHECK_VERBOSE). The summary counts those binaries apart from the
# rows --changed skipped. A row outside cargo whose inputs are all named has
# an input key (rowkey below), and one that passed on main with the same key
# is not run either; the summary counts those rows too.
#
# --changed runs the rows the change reaches by the reads record of main
# (YAKOGL_CHECK_READS, tools/check_reads.py: the files each row read in
# the last recording run) and every row the record does not answer for (a
# new row, one whose definition the change edits, one that failed or was
# not traced, or every row when there is no record), and prints `skip`
# for each other row so the log says what was not run. --local then
# runs the rows marked `local` of those only: fmt, clippy and the suite in the three
# GPUs' compiler configurations, the gl_test.c arms and this script's own
# self-test. Every other row (the report-es2 and tier pairs, the archive
# symbol checks, the aarch64 arms, the Zephyr images, the table proofs) is
# CI's, and so is the whole run (every landing of a shared layer took 45 to
# 100 minutes here before --local; user, 2026-10-11). The full run is
# CI's (.github/workflows/gate.yml, a self-hosted runner with the gate's
# environment); locally a change is tested where it reaches (user,
# 2026-10-10: "普通はね、ローカルでは変更の影響範囲だけをテストするよ").
#
# In every configuration the library ships in:
#
#   cargo fmt --check                     formatting
#   cargo clippy --all-targets            ZERO warnings, tests included
#   cargo test                            the suite
#
# The test binaries are built at opt-level 3 without debug information
# ([profile.test] in Cargo.toml, docs/ci.md section 3.4): with DWARF a run
# wrote about 120 GiB.
#
# The configurations are not interchangeable. `gpu-vivante` compiles a
# different backend and a different shader table, `report-es2` changes which
# GL version's rules apply, `shaderc-online` compiles the in-process
# compiler, and each has caught
# defects the others could not: a zero-byte allocation only the GC7000
# reached, an ES 3.0-only attachment query, a helper compiled for nobody.
#
# Feature PAIRS are rows of their own because a pair can be broken while
# every single feature is green. A feature the gate never combines is a
# feature the gate does not cover.
#
# `shaderc-online` is the in-process compiler (src/shaderc/online/). It is
# here rather than folded into the default build because it is the only
# configuration that compiles no_std code with no allocator behind it: a
# `std` import or an accidental `alloc` dependency in the front end passes
# every other row and fails on Zephyr, where nobody would see it until the
# image did not link. It is also the only row that runs the USC round trip,
# which decodes every blob of the offline table and re-encodes it byte
# for byte -- the gate on the instruction-set tables. It appears twice,
# because each GPU has its own instruction set and its own table of blobs:
# `shaderc-online` alone runs the PowerVR round trip, and paired with
# `gpu-vivante` the GC7000 one. Neither covers the other -- and the same is
# true a second time over for `tests/online_reflection.rs`, which compares
# the front end's reflection against whichever offline table is compiled in.
# The two tables were built by two different generators, so agreeing with one
# says nothing about the other.
#
# Wall clock: --quick takes from tens of minutes to over an hour, depending
# on the host and on whether the tree is cold or warm (CONTRIBUTING.md); a
# cold tree pays for a build of the crate and its dev-dependencies per
# configuration, which is minutes. The number of rows is not kept here:
# YAKOGL_CHECK_PLAN=1 tools/check.sh [--quick] prints the plan's rows.
set -u

# YAKOGL_CHECK_ROOT: the checkout, for a copy of this script kept elsewhere
# (the merge base's, which --changed runs to list its rows: row_defs below).
SELF=$(realpath -- "$0")
cd -P "${YAKOGL_CHECK_ROOT:-$(dirname "$0")/..}" || exit 2
# One locale on every host: a locale the host does not have makes tools fail.
export LC_ALL=C
# The parts of this script: the files under tools/gate/ that hold the gate's
# machinery by concern, loaded where the lines `gate_file=<part>; eval
# "$GATE_PART"` stand, in that order, as if their text stood there (the
# statements run in this shell, at its top level). GATE_PARTS is their
# list, read from those lines. A part is this script to every rule about
# it: a change of one reaches the rows whose definition it changes, or
# every row when it changes the machinery (rows_changed_by_script,
# row_defs_end).
# The merge base's script, listing its row definitions
# (YAKOGL_CHECK_ROWS_AT, script_rows_changed), loads the merge base's
# parts (gate_text), so both scripts are compared whole: gate_script_text
# is the script with each part's text in the place of its line, and a text
# that moves between the script and a part changes no definition. A part
# is loaded by `eval` at the top level, not from a function: a `declare`
# in a function would make its variable local to it.
GATE_PART_LINE='^gate_file=(tools/gate/[a-z_]+\.sh); eval "\$GATE_PART"$'
mapfile -t GATE_PARTS < <(sed -nE "s,$GATE_PART_LINE,\\1,p" "$SELF")
[ "${#GATE_PARTS[@]}" -eq "$(grep -c 'eval "\$GATE_PART"$' "$SELF")" ] ||
  { echo "check.sh: a line that loads a part is not in the form of GATE_PART_LINE"; exit 2; }
# gate_text <file>: the text of a file this script loads, of the commit
# whose rows are listed or of the work tree.
gate_text() {
  if [ -n "${YAKOGL_CHECK_ROWS_AT-}" ]; then
    git show "$YAKOGL_CHECK_ROWS_AT:$1"
  else
    cat "$1"
  fi
}
# gate_script_text [<lines>]: this script (its first <lines> lines when
# given) with the text of each part in the place of the line that loads it.
gate_script_text() {
  local line
  if [ -n "${1-}" ]; then head -n "$1" "$SELF"; else cat "$SELF"; fi | while IFS= read -r line; do
    if [[ $line =~ $GATE_PART_LINE ]]; then
      gate_text "${BASH_REMATCH[1]}" || exit 1
    else
      printf '%s\n' "$line"
    fi
  done
}
# shellcheck disable=SC2016  # evaluated where a part is loaded
GATE_PART='if [ -n "${YAKOGL_CHECK_ROWS_AT-}" ]; then
  gate_part_text=$(gate_text "$gate_file") || exit 2
  eval "$gate_part_text"
  unset gate_part_text
else
  . "$gate_file" || exit 2
fi'

# YAKOGL_CHECK_READS_RECORD=<dir>: a recording run (the nightly on main,
# issue #25328). Every process of the run, this script's own shells
# included, runs under tools/reads/rowtrace.so, which writes the paths of
# this tree (and of the cargo target directory, where cargo's fingerprints
# name the units it built or found fresh) each process opens, looks at,
# lists and runs into <dir>/trace/<row>, a directory per row (run_row sets
# ROWTRACE_DIR; outside the rows it is empty, and nothing is written). As a
# row ends, tools/check_reads.py reduce-row makes its record, the files it
# read if it passed and the functions of the gate its shells ran
# (row_fns_start, tools/gate/step.sh), and its trace is removed; at the
# end the rows' records make <dir>/record.json. A pull request's --changed
# run reads such a record (YAKOGL_CHECK_READS) to reach the rows that read
# what it changed. The script starts itself again once, with the preload in
# its environment, so that the reads of bash builtins in the rows' own
# shells are seen as well.
if [ -n "${YAKOGL_CHECK_READS_RECORD-}" ] && [ -z "${YAKOGL_CHECK_READS_PRELOADED-}" ]; then
  READS_DIR=$(realpath -m "$YAKOGL_CHECK_READS_RECORD")
  rm -rf "$READS_DIR/trace" "$READS_DIR/rows" "$READS_DIR/deps" "$READS_DIR/fns" "$READS_DIR/record.json" "$READS_DIR/reduce.log" &&
    mkdir -p "$READS_DIR/trace" "$READS_DIR/rows" "$READS_DIR/deps" "$READS_DIR/fns" ||
    { echo "check.sh: cannot make the reads record's directory $READS_DIR"; exit 2; }
  cc -O2 -shared -fPIC -o "$READS_DIR/rowtrace.so" tools/reads/rowtrace.c -ldl ||
    { echo "check.sh: cannot build tools/reads/rowtrace.c for the reads record"; exit 2; }
  # ASan refuses a library loaded before its own unless told not to check.
  exec env LD_PRELOAD="$READS_DIR/rowtrace.so${LD_PRELOAD:+ $LD_PRELOAD}" ROWTRACE_DIR= \
    ROWTRACE_ROOT="$(pwd -P):$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")" ASAN_OPTIONS="${ASAN_OPTIONS:+$ASAN_OPTIONS:}verify_asan_link_order=0" \
    YAKOGL_CHECK_READS_PRELOADED="$READS_DIR" YAKOGL_CHECK_READS_OWNER=$$ bash "$SELF" "$@"
fi
# The run that records is the one exec'ed above (the same pid). A check.sh
# that one of its rows starts (a self-test's plans) inherits the preload, so
# its reads count for that row, but it records nothing itself.
READS_DIR=
[ -n "${YAKOGL_CHECK_READS_PRELOADED-}" ] && [ "${YAKOGL_CHECK_READS_OWNER-}" = "$$" ] && READS_DIR=$YAKOGL_CHECK_READS_PRELOADED

# The external inputs (ZEPHYR_WS, HAL_NXP_DIR, PCO_SHC, GLMARK2_SRC,
# DEQP_GLES3_TEST_DIR, DEQP_GLES2_TEST_DIR, DEQP_ES2_PROGRAMS, ...) are the
# entries of the dependency layout,
# tools/cts/deps.toml: the one definition of the gate's environment, which the
# gate image builds (tools/env/build-gate-image.sh). An entry the caller left
# unset or empty is taken from the layout here, so the CI, a pool machine and
# a laptop get the same inputs and nothing has to be passed in; a value the
# caller set is kept. Only entries whose tree is there are loaded
# (deps-env.sh --present): several rows test only "is the variable set"
# (MESA_PAN_TREE's pan_shc row), and a path to a missing tree would make them
# fail instead of being a gap. Without a layout nothing is loaded, and each
# row that needs an entry is a gap naming it. On 2026-11-01 the pool
# machines' only values were stale ones passed in from outside, and the gate
# failed on them (#382).
if deps_lines=$(tools/cts/deps-env.sh --present 2>/dev/null); then
  while IFS= read -r deps_line; do
    case "$deps_line" in [A-Za-z_]*=*) ;; *) continue ;; esac
    deps_name=${deps_line%%=*}
    [ -n "${!deps_name-}" ] || export "$deps_line"
  done <<<"$deps_lines"
fi
unset deps_lines deps_line deps_name
# ZEPHYR_WS as an absolute path: the declared image rows (tools/check.rows)
# name it in `needs:` and build from inside it.
if [ -n "${ZEPHYR_WS-}" ]; then ZEPHYR_WS=$(readlink -f "$ZEPHYR_WS"); fi

# --jobs N, before the other arguments: up to N rows at once (the pool,
# below; YAKOGL_CHECK_JOBS=N does the same). --no-clippy, likewise before the
# mode: leave out every clippy row (YAKOGL_CHECK_NO_CLIPPY=1 does the same).
# The two may come in either order. --only <ERE>, likewise: only the rows
# whose title matches (only_left below). --until <T>, likewise: no row
# starts at or after the Unix time T (until_passed below). --carry <file>,
# likewise: the passes of an earlier run (tools/gate/carry.sh).
# --stop-at-failure, likewise: no row starts once a row has failed
# (failure_seen below).
ONLY=
UNTIL=
CARRY_FILE=
STOP_AT_FAILURE=0
NO_CLIPPY=0
# YAKOGL_CHECK_FIRST=<file>: the rows it names start first (first.sh). Not
# for the check.sh a row starts, nor part of a row's environment.
FIRST_FILE=${YAKOGL_CHECK_FIRST-}
unset YAKOGL_CHECK_FIRST
[ -n "${YAKOGL_CHECK_NO_CLIPPY-}" ] && [ "$YAKOGL_CHECK_NO_CLIPPY" != 0 ] && NO_CLIPPY=1
while :; do
  case "${1-}" in
  --jobs)
    YAKOGL_CHECK_JOBS=${2:?usage: tools/check.sh --jobs <N> [...]}
    shift 2
    ;;
  --no-clippy)
    NO_CLIPPY=1
    shift
    ;;
  --only)
    ONLY=${2:?usage: tools/check.sh --only <ERE> [...]}
    [[ "" =~ $ONLY ]]
    [ $? -ne 2 ] || { echo "check.sh: --only '$ONLY' is not an extended regex"; exit 2; }
    shift 2
    ;;
  --until)
    UNTIL=${2:?usage: tools/check.sh --until <Unix time in seconds> [...]}
    case "$UNTIL" in *[!0-9]*) echo "check.sh: --until '$UNTIL' is not a Unix time in seconds"; exit 2 ;; esac
    shift 2
    ;;
  --carry)
    CARRY_FILE=${2:?usage: tools/check.sh --carry <passes.json> [...]}
    shift 2
    ;;
  --stop-at-failure)
    STOP_AT_FAILURE=1
    shift
    ;;
  *) break ;;
  esac
done
QUICK=0
[ "${1-}" = "--quick" ] && QUICK=1
CHANGED_BASE=
LOCAL=0
[ "${1-}" = "--local" ] && { LOCAL=1; set -- --changed "${2-}"; }
if [ "${1-}" = "--changed" ]; then
  CHANGED_BASE=${2:?usage: tools/check.sh --changed <base-commit>}
  git rev-parse --verify "$CHANGED_BASE^{commit}" >/dev/null 2>&1 ||
    { echo "check.sh: --changed $CHANGED_BASE is not a commit"; exit 2; }
fi
# Preflight: the gate's own tools. A host without rustfmt or clippy used to
# print "FAIL cargo fmt --check" and one FAIL per clippy row with rustup's
# message buried in the tail; stop at once and say what to install instead
# (exit 2: the gate did not run, which is neither green nor a code defect).
missing=()
command -v cargo >/dev/null 2>&1 || missing+=("cargo (install rustup)")
cargo fmt --version >/dev/null 2>&1 || missing+=("rustfmt (rustup component add rustfmt)")
[ "$NO_CLIPPY" -eq 1 ] || cargo clippy --version >/dev/null 2>&1 || missing+=("clippy (rustup component add clippy)")
if [ "${#missing[@]}" -gt 0 ]; then
  printf '\033[31mtools/check.sh: cannot run, missing: %s\033[0m\n' "${missing[*]}" >&2
  printf 'The active toolchain is "%s"; set RUSTUP_TOOLCHAIN to one that has them.\n' \
    "$(rustup show active-toolchain 2>/dev/null | cut -d' ' -f1)" >&2
  exit 2
fi

rc=0
red() { printf '\033[31m%s\033[0m\n' "$*"; }
green() { printf '\033[32m%s\033[0m\n' "$*"; }

gate_file=tools/gate/run_dirs.sh; eval "$GATE_PART"
gate_file=tools/gate/log.sh; eval "$GATE_PART"
gate_file=tools/gate/change.sh; eval "$GATE_PART"
gate_file=tools/gate/select.sh; eval "$GATE_PART"
gate_file=tools/gate/carry.sh; eval "$GATE_PART"
gate_file=tools/gate/first.sh; eval "$GATE_PART"
gate_file=tools/gate/times.sh; eval "$GATE_PART"
gate_file=tools/gate/pool.sh; eval "$GATE_PART"
gate_file=tools/gate/declare.sh; eval "$GATE_PART"
gate_file=tools/gate/step.sh; eval "$GATE_PART"
gate_file=tools/gate/defs.sh; eval "$GATE_PART"
gate_file=tools/gate/keys.sh; eval "$GATE_PART"
gate_file=tools/gate/tests.sh; eval "$GATE_PART"
gate_file=tools/gate/order.sh; eval "$GATE_PART"
gate_file=tools/gate/summary.sh; eval "$GATE_PART"
gate_file=tools/gate/modes.sh; eval "$GATE_PART"
# ==== the rows ====
# Above: the gate's set-up; below: the rows (rows_changed_by_script).

# The rows the check.rows files and the scripts' headers declare
# (tools/check_rows.py --blocks), read once, here: the rows below that read
# a lane need the row that makes it for its readers (FOR_READERS). The rows
# themselves are planned further down.
# The paths a declared row names as `$NAME` (ROW_PATHS): the west workspace,
# the glmark2 checkout, and the Mali's CSF firmware, which is never
# committed: the board's mali_csffw.bin at MALI_CSFFW (tools/cts/deps.toml;
# when unset, deps-env.sh's place for it).
ROW_PATHS[ZEPHYR_WS]=${ZEPHYR_WS-}
ROW_PATHS[GLMARK2_SRC]=${GLMARK2_SRC-}
ROW_PATHS[MALI_CSFFW]=${MALI_CSFFW:-$(tools/cts/deps-env.sh --layout)/mali-csffw/mali_csffw.bin}
SUITES=()
declare -A SUITE_ALSO=()
if block_rows=$(python3 -I tools/check_rows.py --blocks 2>/dev/null); then
  while IFS=$'\x1f' read -r -a block; do
    case "${block[0]-}" in
    for:?*) FOR_READERS[${block[0]#for:}]=$(printf '%q ' "${block[@]}") ;;
    suite)
      SUITES+=("${block[2]}")
      SUITE_ALSO[${block[2]}]=${block[3]-}
      ;;
    esac
  done <<< "$block_rows"
else
  ROWS_REFUSED=1
  unset block_rows
fi
# The feature sets the whole suite runs in (CONFIGS) are the `suite:` blocks
# of the check.rows files, in their order (the top check.rows holds them);
# --quick is the first alone. YAKOGL_CHECK_CONFIGS="host-test,gpu-powervr
# host-test,gpu-vivante" (feature sets, separated by blanks) runs those
# only, for a change whose reach is known; the image builds, the aarch64
# checks and the tool tests still run.
CONFIGS=("${SUITES[@]}")
[ "$QUICK" -eq 0 ] || CONFIGS=("${SUITES[@]:0:1}")
if [ -n "${YAKOGL_CHECK_CONFIGS-}" ]; then read -r -a CONFIGS <<< "$YAKOGL_CHECK_CONFIGS"; fi
# tests/es3_shaderc_corpus.rs `corpus` compiles dEQP's GLSL ES 3.00 corpus at
# DEQP_GLES3_TEST_DIR (the deps.toml entry: VK-GL-CTS data/gles3/shaders at
# 93bca01) in the shaderc-online test rows below. Without the corpus the
# test skips itself and its row still passes, so the run says so here: a gap
# naming the entry. The variable is then unset, so that a value naming no
# corpus cannot fail those rows in its place (#382). The gap belongs to the
# rows that compile the test: a CONFIGS entry with shaderc-online and without
# report-es2 (the file's cfg); --quick and a narrowed YAKOGL_CHECK_CONFIGS
# may plan none, and then there is nothing to report. It is in the --local
# set, as the two plain shaderc-online rows are.
corpus_rows=0
for f in "${CONFIGS[@]}"; do
  case "$f" in *report-es2*) ;; *shaderc-online*) corpus_rows=1 ;; esac
done
if ! ls "${DEQP_GLES3_TEST_DIR:-/nonexistent}"/*.test >/dev/null 2>&1; then
  if [ "$corpus_rows" -eq 1 ]; then
    scope local
    gap "es3_shaderc_corpus: no dEQP GLES3 corpus at DEQP_GLES3_TEST_DIR='${DEQP_GLES3_TEST_DIR-}' (tools/cts/deps-env.sh --build DEQP_GLES3_TEST_DIR): the corpus was NOT compiled"
  fi
  unset DEQP_GLES3_TEST_DIR
fi
# The dEQP-GLES2 corpora of the V3D 7.1 corpus rows
# (tools/gate/rows/v3d71-corpus.sh: shaderc71_es2_corpus,
# shaderc71_deqp_programs; the deps.toml entries DEQP_GLES2_TEST_DIR and
# DEQP_ES2_PROGRAMS). Each of those rows is the only one that compiles its
# corpus: the value is kept for it (exported: the script reads it) and the
# variable unset here, so the tests/ rows of the V3D feature set, which
# build the same test files, skip the corpus (as without it) instead of
# compiling it a second time, or failing in the row's place on a value
# naming no corpus.
export CORPUS71_ES2_DIR=${DEQP_GLES2_TEST_DIR-}
export CORPUS71_PROGRAMS=${DEQP_ES2_PROGRAMS-}
unset DEQP_GLES2_TEST_DIR DEQP_ES2_PROGRAMS
# The targets of tests/ whose code is the same in every feature set: they
# name neither the library nor a dependency, and no feature or environment
# changes their text (tools/check_live_tests.py --same). Every row below
# compiled and ran each of them again to the same result (docs/ci.md,
# section 6.4), so the first row of the run that runs tests builds and runs
# them and the later ones leave them out (SAME_RAN: those run so far). The
# run on main (YAKOGL_CHECK_EMPTY_TARGETS=prove) still runs them in every
# row: the proof of the reading on the real tree, as for the empty targets.
# A feature every entry of CONFIGS has is on in each of these rows, so it
# changes no target's text between them: --same is given those.
SAME_ON=$(printf '%s\n' "${CONFIGS[@]}" | tr ',' '\n' | sort | uniq -c | awk -v n="${#CONFIGS[@]}" '$1 == n { print $2 }' | tr '\n' ' ')
SAME_CODE=
# shellcheck disable=SC2086  # the features are words
[ "$EMPTY_TARGETS_MODE" = prove ] ||
  SAME_CODE=$(python3 -I tools/check_live_tests.py --same $SAME_ON 2>/dev/null | sed -n 's/^same //p' | tr '\n' ' ')
SAME_RAN=
for f in "${CONFIGS[@]}"; do
  tier=()
  scope "${SUITE_ALSO[$f]}"
  case "$f" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-gc7000.rs") ;;
  *precompiled-shaders*) tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-powervr.rs") ;;
  esac
  # A change that reaches the row only through tests/ builds and runs the
  # targets it reaches only (TEST_TARGETS, tools/check_tests_reach.py;
  # tests_narrow_row), and of those the ones that
  # hold code in this feature set (tools/check_live_tests.py): a target whose
  # cfg is false here has no test to run, and the runner calls a run of no
  # test a failure. When the tool cannot tell, every target is named.
  pick=() clip=(--all-targets) none_live=0 narrow=0 left_same=0
  if tests_narrow_row "test    $f"; then
    clip=()
    narrow=1
    for t in $TEST_TARGETS; do clip+=(--test "$t"); done
    empty=$(python3 -I tools/check_live_tests.py --split --no-default-features "$f" 2>/dev/null | sed -n 's/^empty //p' | tr '\n' ' ')
    for t in $TEST_TARGETS; do
      case " $SAME_RAN " in *" $t "*) left_same=1; continue ;; esac
      case " $empty " in *" $t "*) ;; *) pick+=(--test "$t") ;; esac
    done
    [ "${#pick[@]}" -gt 0 ] || none_live=1
  fi
  [ "${#tier[@]}" -eq 0 ] || uses r:tier-tables
  step "clippy  $f" "${tier[@]}" cargo clippy --no-default-features --features "$f" "${clip[@]}"
  # --no-fail-fast: cargo otherwise stops at the first test BINARY that fails,
  # and every binary after it goes unrun. A red row then names one failure
  # and hides the rest: on 2026-09-23 a gate red on deqp_repro_shaders never
  # ran encoding_vocabulary, whose own failure surfaced a push later.
  [ "${#tier[@]}" -eq 0 ] || uses r:tier-tables
  if [ "$none_live" -eq 1 ] && [ "$left_same" -eq 1 ]; then
    step "test    $f" echo "none of the targets the change reaches holds code in $f that an earlier row did not run (tools/check_live_tests.py; --same: ${SAME_RAN% }): ${TEST_TARGETS% }"
  elif [ "$none_live" -eq 1 ]; then
    step "test    $f" echo "none of the targets the change reaches holds code in $f (tools/check_live_tests.py): ${TEST_TARGETS% }"
  elif [ "$narrow" -eq 1 ]; then
    step "test    $f" cargo_test "${tier[@]}" --no-fail-fast --no-default-features --features "$f" ${pick[@]+"${pick[@]}"}
  else
    step "test    $f" cargo_test --leave "$SAME_RAN" "${tier[@]}" --no-fail-fast --no-default-features --features "$f"
  fi
  # the same-code targets this row runs, now that it is in the run
  if [ "$STEP_TAKEN" -eq 1 ] && [ "$none_live" -eq 0 ]; then
    if [ "$narrow" -eq 1 ]; then
      for t in $SAME_CODE; do
        case " ${pick[*]} " in *" $t "*) case " $SAME_RAN " in *" $t "*) ;; *) SAME_RAN="$SAME_RAN$t " ;; esac ;; esac
      done
    else
      SAME_RAN=$SAME_CODE
    fi
  fi
  # yakogl-shaderc's, yakogl-gl's and the back end's unit tests in the tier
  # sets (the other sets' rows of the packages are in src/shaderc/check.rows,
  # src/gl/check.rows and the back end's; these read the tier tables).
  if [ "${#tier[@]}" -gt 0 ]; then
    tier_pkgs="yakogl-shaderc yakogl-gl"
    case "$f" in *gpu-powervr*) tier_pkgs+=" yakogl-pvr" ;; *gpu-vivante*) tier_pkgs+=" yakogl-vivante" ;; esac
    for tier_pkg in $tier_pkgs; do
      scope
      uses r:tier-tables
      step "clippy  $tier_pkg $f" "${tier[@]}" cargo clippy -p "$tier_pkg" --no-default-features --features "$f" --all-targets
      uses r:tier-tables
      step "test    $tier_pkg $f" cargo_test "${tier[@]}" --no-fail-fast -p "$tier_pkg" --no-default-features --features "$f"
    done
  fi
done

# The feature sets of the GPUs whose host configuration is one set (their
# rows are declared in src/v3d/check.rows, tests/check.rows and
# tools/gate/rows/). The Raspberry Pi 4's V3D (`gpu-v3d`): its only shader
# back end is the in-process compiler and it has no offline table, so its
# one host configuration is the image's feature set plus `host-test` (lib.rs
# refuses every other).
V3D_CONFIG="host-test,gpu-v3d,shaderc-online,no-shader-table"
# The same set for a build that reports OpenGL ES 2.0: the feature set the
# headers of the tests/v3d_es2ctx_*.rs files name, which declare their rows
# in it.
V3D_ES2_CONFIG="$V3D_CONFIG,report-es2"
# The Raspberry Pi 5's V3D 7.1 table (src/v3d/table71.rs) through the GL
# core, with the feature set its tests' headers name: `gpu-v3d71`.
V3D71_CONFIG="host-test,gpu-v3d71,shaderc-online,no-shader-table"
# every_declared_test <target> <features>: the target's tests in that feature
# set, and every #[test] of tests/<target>.rs must have run and passed
# (tests_as_declared): a cfg that stops compiling a test, or an #[ignore],
# turns the row red, not green.
every_declared_test() {
  local out
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "$2" --test "$1" 2>&1) ||
    { grep -m20 -E '^test result|FAILED|panicked' <<<"$out"; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  printf '%s\n' "$out" | tests_as_declared "tests/$1.rs"
}
gate_file=tools/gate/mali.sh; eval "$GATE_PART"
gate_file=tools/gate/artefact.sh; eval "$GATE_PART"
# The Mali-G610's CSF firmware (Z3, driver/docs/nanopc-t6-mali.md, "The
# firmware (Z3)") in the row of driver/rust/check.rows: the header
# driver/tools/mkmalifw.sh makes from the board's file compiles, and the two
# tests that read it (ignored in the crate's own row, which has no
# firmware) pass by name: the section list is the design page's table, and
# the boot over the MCU model reads interface 1.5.0 and gets the PING
# acknowledged.
MALI_CSFFW_TESTS=(
  gpu::mali::fw::tests::the_boards_file_parses_into_the_design_pages_table
  gpu::mali::csf::tests::the_boards_file_boots_over_the_model
)
mali_csffw_check() {
  local f="$1" out t
  mkdir -p build/mali-csffw
  bash driver/tools/mkmalifw.sh "$f" build/mali-csffw/mali_csffw_blob.h || return 1
  if command -v cc >/dev/null 2>&1; then
    printf '#include "mali_csffw_blob.h"\n_Static_assert(sizeof(mali_csffw_blob) == MALI_CSFFW_SIZE, "size");\n' |
      cc -std=c11 -fsyntax-only -Wall -Wextra -Werror -Ibuild/mali-csffw -x c - || return 1
  fi
  out=$(cargo_test --libtest env MALI_CSFFW="$f" --no-fail-fast -p yakogl-drivers --features mali --lib gpu::mali:: \
    -- --ignored 2>&1) ||
    { grep -m20 -E '^test result|FAILED|panicked|left|right' <<<"$out"; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  for t in "${MALI_CSFFW_TESTS[@]}"; do
    grep -qxF "test $t ... ok" <<<"$out" || { echo "firmware test did not run and pass: $t"; return 1; }
  done
}
gate_file=tools/gate/declared.sh; eval "$GATE_PART"
# The rows the test files declare in their headers, one line per feature set
# (`//! gate: test <features> [every-declared] [also local]`,
# tools/check_rows.py --test-blocks): each runs its file in that feature
# set (`also local` puts it in the --local set). So a row is added, changed or removed in its test
# file alone. When the collector refuses the tree, it runs as a row of its
# own: red, with its reasons.
if test_rows=$(python3 -I tools/check_rows.py --test-blocks 2>/dev/null); then
  declared_rows "$test_rows"
else
  scope
  step "tools   tools/check_rows.py: the rows the test files declare" python3 -I tools/check_rows.py
fi
# The rows of the check.rows files and the scripts' headers.
if [ "$ROWS_REFUSED" -eq 0 ]; then
  declared_rows "$block_rows"
else
  scope
  step "tools   tools/check_rows.py --blocks: the rows the check.rows files declare" python3 -I tools/check_rows.py --blocks
fi
# Every self-test no row names: tools/check_selftests.py --blocks prints a
# row for each, labelled with its path, with no argument and a
# TMPDIR of its own (selftest_row). So a self-test is in the gate from the
# commit that adds it, and adding, moving or removing one edits nothing
# here. One that needs an argument, a lane or a host input has a row of its
# own, which names it.
if command -v python3 >/dev/null 2>&1; then
  scope
  if selftest_rows=$(python3 -I tools/check_selftests.py --blocks); then
    declared_rows "$selftest_rows"
  else
    gap "tools/check_selftests.py did not list the self-tests no row names: none of them run"
  fi
fi




gate_file=tools/gate/zephyr.sh; eval "$GATE_PART"
# No input key: an image's inputs include the west workspace and the Zephyr
# SDK, thousands of files outside the checkout, and a module edited in place
# moves no revision check.sh could read; so the images are built every time.
if [ "$QUICK" -eq 0 ]; then
  scope
  # The workspace by its real path: given through a symbolic link, Zephyr's
  # CMake sees linker snippets under the real ZEPHYR_BASE as foreign files
  # and writes them into the generated .ld as paths relative to the build
  # directory, which the preprocessor resolves from include/generated/ two
  # levels deeper (runner A, 2026-10-19: "swi_tables.ld: No such file" on the
  # nanopc_t6 images; the CONTRIBUTING.md caveat before this).
  # Since then zephyr/linker_snippets.cmake rewrites those snippet includes to
  # absolute paths at the end of every configure, so the image rows also
  # build from a checkout at any depth (am62p, scratch worktrees,
  # 2026-10-18).
  if [ -n "${ZEPHYR_WS-}" ]; then ZEPHYR_WS=$(readlink -f "$ZEPHYR_WS"); fi
  if [ -n "${ZEPHYR_WS-}" ] && [ -d "${ZEPHYR_WS-}/zephyr" ]; then
    # The rows of the zephyr kind the check.rows files and the scripts'
    # headers declare (`row: zephyr ...`, tools/check_rows.py --blocks,
    # issue #25328), each with the marks, lanes, input key and needed file of
    # its block: here, after the zephyr helpers, so their commands reach
    # zephyr_werror_image and the others, and without a west workspace they
    # are in the gap below. When the collector refuses the tree there are
    # none (its own row fails above).
    while IFS=$'\x1f' read -r -a block; do
      [ "${block[0]-}" = zephyr ] || continue
      scope "${block[3]}"
      [ -z "${block[4]}" ] || uses "${block[4]}"
      [ -z "${block[5]}" ] || rowkey "${block[5]}"
      [ -z "${block[6]}" ] || needs "${block[6]}" "${block[7]}"
      [ -z "${block[10]}" ] || weight "${block[10]}"
      # shellcheck disable=SC2086  # the targets are words
      [ -z "${block[11]}" ] || tests_row ${block[11]}
      for block_w in "${!block[@]}"; do
        [ "$block_w" -ge 13 ] || continue
        row_paths "${block[$block_w]}"
        block[block_w]=$ROW_PATHS_OUT
      done
      step "${block[2]}" "${block[@]:13}"
    done <<< "${block_rows-}"
  else
    gap "zephyr images: no west workspace at ZEPHYR_WS='${ZEPHYR_WS-}' (set ZEPHYR_WS): our C files were NOT compiled with -Werror"
  fi
fi


summary
