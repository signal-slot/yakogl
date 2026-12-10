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
#                                    runs before a push: about ten minutes)
#   tools/check.sh --quick           the short gate (its rows: YAKOGL_CHECK_PLAN=1
#                                    tools/check.sh --quick prints the plan), for a
#                                    tight edit loop: fmt, the no_std capi
#                                    build, clippy in every GPU configuration,
#                                    the full test suite in the PowerVR
#                                    configuration and each GPU's focused
#                                    tests (the Vivante knobs, the V3D GL
#                                    suite with its ES 2.0 twins, the Mali
#                                    packers and ISA); the generated-file and
#                                    third_party checks; the host-side C,
#                                    OSAL, Mesa-reference and gl_test rows;
#                                    the aarch64 lints and checks; three of
#                                    the 26 release archives; and the tools'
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
# --changed maps each changed path to the parts it can break (scope_of_path
# below: a GPU back end, gl_test, the tools, the precompiled tables, the
# drivers crate, the samples, `tests` -- a change confined to tests/, which
# runs the test rows of the integration targets it reaches
# (tools/check_tests_reach.py) and what every change reaches -- or
# everything) and skips the rows of the other
# parts, printing `skip` for each so the log says what was not run. The
# parts a path reaches are declared beside it: the nearest check.rows file
# above the path that claims it (tools/check_rows.py --scopes), and the
# documents' rule in path_scopes. A path no check.rows claims, and every
# shared layer (src/gl, src/shaderc, the OSALs, capi, Cargo.toml), selects
# every row (this script selects the rows
# whose definition it changed: rows_changed_by_script) -- and --local then
# runs the rows marked `local` only: fmt, clippy and the suite in the three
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
# which decodes all 2,476 blobs of the offline table and re-encodes them byte
# for byte -- the gate on the instruction-set tables. It appears twice,
# because each GPU has its own instruction set and its own table of blobs:
# `shaderc-online` alone runs the PowerVR round trip, and paired with
# `gpu-vivante` the GC7000 one. Neither covers the other -- and the same is
# true a second time over for `tests/online_reflection.rs`, which compares
# the front end's reflection against whichever offline table is compiled in.
# The two tables were built by two different generators, so agreeing with one
# says nothing about the other.
#
# Wall clock on a warm tree, measured 2026-10-25: 190 s for the 147 rows of
# --quick on four lanes. A cold tree pays for a build of the crate and its
# dev-dependencies per configuration, which is minutes; run it once and it
# stays warm.
set -u

# YAKOGL_CHECK_ROOT: the checkout, for a copy of this script kept elsewhere
# (the merge base's, which --changed runs to list its rows: row_defs below).
SELF=$(realpath -- "$0")
cd -P "${YAKOGL_CHECK_ROOT:-$(dirname "$0")/..}" || exit 2
# One locale on every host: a locale the host does not have makes tools fail.
export LC_ALL=C

# YAKOGL_CHECK_READS_RECORD=<dir>: a recording run (the nightly on main,
# issue #25328). Every process of the run, this script's own shells
# included, runs under tools/reads/rowtrace.so, which writes the paths of
# this tree (and of the cargo target directory, where cargo's fingerprints
# name the units it built or found fresh) each process opens, looks at,
# lists and runs into <dir>/trace/<row>, a directory per row (run_row sets
# ROWTRACE_DIR; outside the rows it is empty, and nothing is written). As a
# row ends, tools/check_reads.py reduce-row makes its record, the files it
# read if it passed, and its trace is removed; at the end the rows' records
# make <dir>/record.json. A pull request's --changed run reads such a record
# (YAKOGL_CHECK_READS) to reach the rows that read what it changed. The
# script starts itself again once, with the preload in its environment, so
# that the reads of bash builtins in the rows' own shells are seen as well.
if [ -n "${YAKOGL_CHECK_READS_RECORD-}" ] && [ -z "${YAKOGL_CHECK_READS_PRELOADED-}" ]; then
  READS_DIR=$(realpath -m "$YAKOGL_CHECK_READS_RECORD")
  rm -rf "$READS_DIR/trace" "$READS_DIR/rows" "$READS_DIR/deps" "$READS_DIR/record.json" "$READS_DIR/reduce.log" &&
    mkdir -p "$READS_DIR/trace" "$READS_DIR/rows" "$READS_DIR/deps" ||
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

CONFIGS=(
  "host-test,gpu-powervr"
  "host-test,gpu-powervr,report-es2"
  "host-test,gpu-vivante"
  "host-test,gpu-powervr,shaderc-online"
  "host-test,gpu-vivante,shaderc-online"
  # The pair every dEQP-GLES2 online image is built from: it refuses GLSL ES
  # 3.00, so tests that compile ES 3.00 are cfg'd out of it, and it was never
  # tested until 2026-09-24, when 80 tests failed in it.
  "host-test,gpu-powervr,shaderc-online,report-es2"
  # The i.MX8MP's dEQP-GLES2 image: the GC7000 with the in-process compiler,
  # reporting ES 2.0. Its GC7000 harness pins are per build.
  "host-test,gpu-vivante,shaderc-online,report-es2"
  # The precompiled tier in front of the compiler (`precompiled-shaders`),
  # with the table of the gl_test_es100 app that the step below generates
  # into build/precompiled/ for each GPU: the whole suite with the tier on
  # (every look-up of a source the table holds a hit), and its own tests --
  # a hit runs no compile and is what the compiler makes, the table's
  # programs replayed run no compiler at all.
  "host-test,gpu-powervr,shaderc-online,precompiled-shaders"
  "host-test,gpu-vivante,shaderc-online,precompiled-shaders"
)

# The image configuration: the in-process compiler and no offline table at all.
# It is the one a product ships, and the only one where `pub mod offline` and
# the generated tables are absent, so nothing else catches a new use of them.
#
# BUILT AND LINTED, NOT TESTED, and the reason is worth stating rather than
# leaving as an odd exception: most of the GL suite compiles its shaders
# through the table, and this configuration has none. The online compiler
# serves 98 of the 142 ES 1.00 sources today, so running those tests here
# would fail 297 of them for a reason that is the milestone rather than a
# regression -- a red row nobody could act on. These rows move into CONFIGS
# above when the compiler covers what the suite asks for; until then they
# prove the thing they can prove, which is that the library builds, links and
# lints with no table in it.
BUILD_ONLY_CONFIGS=(
  "host-test,gpu-vivante,shaderc-online,no-shader-table"
  "host-test,gpu-powervr,shaderc-online,no-shader-table"
)
# The parts of the tree a changed path can break. `all` is every row; the
# others name the rows below that carry them in a `scope` line. The claims
# are conservative on purpose: a shared layer, a generated file's generator,
# or a path no check.rows claims selects everything, and a wrong `skip` here is
# what the full run in CI exists to catch. A path the tree key scan reads
# reaches its row as well (scope treekey, tree_key_scope below).
# scopes_of <path> leaves the answer in SCOPES_OF, with no command
# substitution: the selftest rows ask it once for each self-test, and each
# process started there is paid at every start of this script.
scopes_of() {
  path_scopes "$1"
  SCOPES_OF=$PATH_SCOPES
  [ "$SCOPES_OF" != all ] && tree_key_scope "$1" && SCOPES_OF="$SCOPES_OF treekey"
  return 0
}
scope_of_path() {
  scopes_of "$1"
  echo "$SCOPES_OF"
}
# The Rust sources the tree key scan reads (tools/check_tree_key_scan.py, the
# row "tree key: every path a test names is under TEST_TREE_PATHS"). The row
# passes this list to the scan, and tree_key_scope reads it, so the files
# scanned and the paths that reach the row are one list. A `*` is a shell
# pattern here and one path component for the scan.
TREE_KEY_SCAN_DIRS=(src tests tools/yakogl-tools/src tools/precompile/src driver/rust/src
  'driver/samples/zephyr/*/check/src')
# 0 when a change of <path> can make the scan fail: a .rs file it reads, or
# the scan itself. TEST_TREE_PATHS is in this script, which reaches every row.
tree_key_scope() {
  local d
  [ "$1" = tools/check_tree_key_scan.py ] && return 0
  for d in "${TREE_KEY_SCAN_DIRS[@]}"; do
    # shellcheck disable=SC2254  # $d is a pattern on purpose
    case "$1" in $d/*.rs) return 0 ;; esac
  done
  return 1
}
# OWNED[<path>]: the scopes the check.rows files give the path
# (tools/check_rows.py --scopes; the directory that claims it, or `all`).
# Loaded for many paths in one run (owned_scopes_load) before path_scopes
# reads it, as it may run in a subshell ($(scope_of_path)); a path not loaded, or a
# collector that refuses the tree, is `all`.
declare -A OWNED=()
owned_scopes_load() {
  local line
  [ $# -gt 0 ] || return 0
  while IFS= read -r line; do
    OWNED[${line%% *}]=${line#* }
  done < <(python3 -I tools/check_rows.py --scopes "$@" 2>/dev/null)
}
# The scopes of <path>, before the tree key scan's, in PATH_SCOPES.
path_scopes() {
  case "$1" in
  # A document reaches the tools rows as well as the docs rows. The tools rows
  # are the documents' checks: the scripts under tools/ read README.md,
  # ROADMAP.md, the notes and the tables under docs/, website/ and the .md
  # fixtures, and which row reads which document is not written down
  # anywhere. A list kept by hand here was three documents long and missed
  # the rest: #24827 changed tools/cts/RESULTS.md (removed since, #25294)
  # alone, passed with `docs`, and left cts-selftest.sh check 38 red on main
  # for 30 hours (issue #25243). So a change of any document runs every
  # tools row.
  docs/* | */*.md | *.md | website/* | NOTICE | LICENSE* | .github/* | records/* | .gitignore) PATH_SCOPES="docs tools" ;;
  # A claim decides what every path under it reaches, as an edit of this
  # script does.
  check.rows | */check.rows) PATH_SCOPES=all ;;
  # Any other path: the check.rows file of the directory that claims it.
  *) PATH_SCOPES=${OWNED[$1]:-all} ;;
  esac
}
# --jobs N, before the other arguments: up to N rows at once (the pool,
# below; YAKOGL_CHECK_JOBS=N does the same). --no-clippy, likewise before the
# mode: leave out every clippy row (YAKOGL_CHECK_NO_CLIPPY=1 does the same).
# The two may come in either order. --only <ERE>, likewise: only the rows
# whose title matches (only_left below).
ONLY=
NO_CLIPPY=0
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
  *) break ;;
  esac
done
QUICK=0
[ "${1-}" = "--quick" ] && { CONFIGS=("host-test,gpu-powervr"); QUICK=1; }
# --scope-of <path>...: print each path's scope and exit (tools/check_scope_selftest.sh).
if [ "${1-}" = "--scope-of" ]; then
  shift
  owned_scopes_load "$@"
  for sp in "$@"; do echo "$sp $(scope_of_path "$sp")"; done
  exit 0
fi
CHANGED_BASE=
LOCAL=0
[ "${1-}" = "--local" ] && { LOCAL=1; set -- --changed "${2-}"; }
if [ "${1-}" = "--changed" ]; then
  CHANGED_BASE=${2:?usage: tools/check.sh --changed <base-commit>}
  git rev-parse --verify "$CHANGED_BASE^{commit}" >/dev/null 2>&1 ||
    { echo "check.sh: --changed $CHANGED_BASE is not a commit"; exit 2; }
fi
# YAKOGL_CHECK_CONFIGS="host-test,gpu-powervr host-test,gpu-vivante" (space-separated feature
# sets) tests only those, for a change whose reach is known (user, 2026-09-26);
# the image builds, the aarch64 checks and the tool tests still run. Default: all.
if [ -n "${YAKOGL_CHECK_CONFIGS-}" ]; then read -r -a CONFIGS <<< "$YAKOGL_CHECK_CONFIGS"; fi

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

# One directory per run, because a run can hold another (the self-tests run
# check.sh inside the gate); the directories of runs that ended go. The rows
# keep their output under $ROWS, the test rows their binaries' logs and
# state under $TEST_RUN (cargo_test below).
TEST_RUN=build/check/tests-$$
for d in build/check/tests-*; do
  [ -d "$d" ] && ! kill -0 "${d##*-}" 2>/dev/null && rm -rf "$d"
done
ROWS=$TEST_RUN/rows
mkdir -p "$ROWS" || exit 2
ROWS_ABS=$PWD/$ROWS

# YAKOGL_CHECK_PRUNE=1: a full run on a small disk. The full gate of
# 760aad3d filled a 193 GB disk (docs/ci.md 3.7) and needs about 220 GB
# unpruned. With the knob, cargo writes no incremental files
# (CARGO_INCREMENTAL=0 unless the caller set it), and a row that passed
# removes the build directories only it reads (row_private, in the row's
# function), before it is complete, so a row waiting on its `uses` lane
# starts after the removal:
#   <target>/check-artefact         the "no Mesa reference" row's archives
#   build/pvr-check/rgx-target      after pvr km_check, its second and last
#                                   reader (pvr rgxlayer_check is the first)
#   build/zephyr-werror/<image>     each image a Zephyr row built, after that
#                                   row's own checks of it
# No later row reads any of them; a directory a later row reads (the shared
# target's deps, the test-ok store, build/precompiled, build/glmark2-host)
# is never listed. A row that failed keeps its directories. Off by default:
# the CI's runners keep these directories warm between runs. A check.sh
# started from a row (a self-test) never prunes.
PRUNE=0
if [ "${YAKOGL_CHECK_PRUNE-}" = 1 ]; then
  PRUNE=1
  export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" YAKOGL_CHECK_PRUNE=0
fi
# row_private <dir>...: the directories only this row reads.
row_private() { [ -z "${ROW_SEQ-}" ] || printf '%s\n' "$@" >> "$ROWS/$ROW_SEQ.prune"; }
# row_prune <n>: remove what row <n> listed (run_row, after it passed).
row_prune() {
  local n=$1 p
  [ -s "$ROWS/$n.prune" ] || return 0
  sort -u "$ROWS/$n.prune" | while IFS= read -r p; do
    case "$p" in '' | / | . | ..) continue ;; esac
    [ ! -d "$p" ] || { rm -rf -- "$p" && echo "check.sh: pruned $p (YAKOGL_CHECK_PRUNE=1)" >> "$ROWS/$n.out"; }
  done
}

# prune_target <n>: with one row at a time (--jobs 1: no other row shares the
# target), after row <n>, tools/env/gate_prune.sh drops the incremental files
# and compiled test executables of the shared target when its disk has less
# than YAKOGL_CHECK_PRUNE_FREE_BELOW GiB free (default 40). Later rows relink
# what they need, so no row is skipped or changed; a failure of the script is
# only noted. TEST_OK_DIR lies outside the target and is never touched.
# The target directory is pruned with each feature set's directory under it
# (cargo_build below).
prune_target() {
  local n=$1 t=${CARGO_TARGET_DIR:-} rc d
  [ -n "$t" ] && [ -d "$t" ] || return 0
  for d in "$t" "$t"/set/*; do
    [ -d "$d" ] || continue
    tools/env/gate_prune.sh "$d" --incremental --artefacts \
      --if-free-below "${YAKOGL_CHECK_PRUNE_FREE_BELOW:-40}" >> "$ROWS/$n.out" 2>&1
    rc=$?
    [ "$rc" -eq 0 ] || echo "check.sh: gate_prune.sh $d exit $rc, nothing pruned there" >> "$ROWS/$n.out"
  done
  return 0
}

# The log is a list of entries in the script's order: rows, and the lines
# about rows that did not run (`skip`, `gap`, `plan`). Each entry is a file
# under $ROWS named by its number; `n.done` says it is complete, and
# flush_entries prints the complete entries in order, stopping at the first
# that is not. So the log reads the same whether the rows ran one at a time
# or many at once (--jobs below), and a red row's output stays under its own
# FAIL line.
entries=0
shown=0
# queue_line <text>: an entry that is only a line of text.
queue_line() {
  entries=$((entries + 1))
  printf '%s\n' "$*" > "$ROWS/$entries.line" && : > "$ROWS/$entries.done"
  flush_entries
}

# A row that could not run is its own outcome, never folded into ok or failed:
# `gap <what was not checked>` prints it, counts it, and makes the gate red,
# because a skipped step that looks green is how a blind spot is born.
oks=0
fails=0
gaps=0
gap() {
  local text
  if is_clippy_row "$*"; then
    if wanted; then clippy_left "$*"; else skip "$*"; fi
    return
  fi
  if ! wanted; then skip "$*"; return; fi
  only_left "$*" && return
  if [ "${YAKOGL_CHECK_PLAN-}" = reach ]; then
    # what reaches the row, as a plan row says it (step below)
    printf -v text '\033[33mgap   %s\033[0m\treach %s; tests%s' "$*" "$ROW_SCOPES" "${ROW_TESTS:+ $ROW_TESTS}"
  else
    printf -v text '\033[33mgap   %s\033[0m' "$*"
  fi
  queue_line "$text"
  gaps=$((gaps + 1))
  rc=1
}

# no_board_env <command...>: the command without the board and image
# variables an operator's or a farm host's shell exports. The board and CTS
# self-tests (tools/board_selftest.sh, tools/cts/cts-selftest.sh with
# images-selftest.sh) drive tools/board.sh and the image builders
# (tools/cts/*.sh), which read them: BOARD and BOARD_* (BOARD_UART,
# BOARD_HOST, BOARD_BOOT, BOARD_MUSTPASS, ...), TREE_* (TREE_IMAGE,
# TREE_IMAGE_DIR, TREE_ROWS, ...), SEL, REC_SINK, NAMES, DEQP_*, IMX8MP_*
# (IMX8MP_BOARD, IMX8MP_OUT, ...), PI4_*, PI5_*, NETBOOT_*, UART_ADDR,
# UART_REAL, RUN_BOUND, RETURN_BOUND, LOCK, LOCK_WAIT, HOLD_MAX, LEASE_HELD,
# GM_ROWS, MMC_STAGED, REBOOTED, NO_CONSOLE_WHY, WDOG_SELF_ARM, ZEPHYR_* and
# WEST_* (the output directories derive from them), YAKOGL_DIR,
# YAKOGL_TOOLS (board_selftest builds its own), GLMARK2_SRC, HAL_NXP_DIR,
# X2SC_*, RESOURCE_*. Junk values of these exported on a host failed 12 of
# board_selftest's 341 checks (2026-11-10). The self-tests unset most of these themselves;
# this keeps a variable a later board.sh change reads from reaching them
# first. PATH, HOME, TMPDIR, CTS (cts-selftest's VK-GL-CTS checkout) and the
# toolchain's (CARGO_*, RUSTUP_*, RUSTFLAGS) stay.
no_board_env() {
  local v drop=()
  for v in $(compgen -e); do
    case "$v" in
    BOARD | BOARD_* | TREE_* | SEL | REC_SINK | NAMES | DEQP_* | IMX8MP_* | PI4_* | PI5_* | NETBOOT_* | \
      UART_ADDR | UART_REAL | RUN_BOUND | RETURN_BOUND | LOCK | LOCK_WAIT | HOLD_MAX | LEASE_HELD | GM_ROWS | \
      MMC_STAGED | REBOOTED | NO_CONSOLE_WHY | WDOG_SELF_ARM | ZEPHYR_* | WEST_* | YAKOGL_DIR | YAKOGL_TOOLS | \
      GLMARK2_SRC | HAL_NXP_DIR | X2SC_* | RESOURCE_*) drop+=(-u "$v") ;;
    esac
  done
  env "${drop[@]+"${drop[@]}"}" "$@"
}

# selftest_row <path>: a self-test that takes no argument, without the board
# variables and with a temporary directory of its own under the gitignored
# build/ (several refuse to write under /tmp or without TMPDIR), removed when
# the self-test is over. The directory is made by mktemp for this row only:
# a fixed build/selftest/<name>, emptied with `rm -rf` when a row started,
# was the same for every check.sh in the checkout, so a second run removed
# the files of the first one's self-test while it ran (issue #25435;
# tools/check_run_dirs_selftest.sh). Exit 77 is the self-test saying a host
# input it needs is missing (no cc, for one): the row is a gap, not a pass
# and not a failure of the code, as the v3d71 row's check71.d scripts; the
# marker file tells run_row (tools/check_pool_selftest.sh pins it).
selftest_row() {
  local t=$1 tmp run=bash status=0
  case "$t" in *.py) run=python3 ;; esac
  mkdir -p build/selftest || return 1
  tmp=$(mktemp -d "$PWD/build/selftest/${t//\//_}.XXXXXX") || return 1
  no_board_env env TMPDIR="$tmp" "$run" "$t" || status=$?
  rm -rf "$tmp"
  if [ "$status" -eq 77 ] && [ -n "${ROW_SEQ-}" ]; then
    echo "check.sh: $t exited 77: a host input it needs is missing, so the row is a gap (not a pass)"
    : > "$ROWS/$ROW_SEQ.gap"
  fi
  return "$status"
}

# The scopes a cargo feature set reaches: its GPU (vivante-st turns
# gpu-vivante on, Cargo.toml), and the precompiled tier.
# The answer is in CONFIG_SCOPES, not on stdout: a command substitution would
# start a process for each of the hundreds of rows that name a feature set.
config_scopes() {
  local out=""
  case "$1" in *gpu-powervr*) out="pvr" ;; *gpu-vivante* | *vivante-st*) out="vivante" ;; *gpu-v3d*) out="v3d" ;; *gpu-mali*) out="mali" ;; esac
  case "$1" in *precompiled-shaders*) out="$out precompile" ;; esac
  CONFIG_SCOPES=$out
}
# What a change of this script reaches (issue #25313: 36 of 53 slow every-row
# pull request runs had tools/check.sh among their reasons, 27 as the only
# one). The script is two parts:
#
#   the set-up    everything above the line "# ==== the rows ====" except its
#                 functions: the options, the environment, the pool, the
#                 jobserver, the selection. A change there can reach any row.
#   the rows      every `step`, with what defines it (row_def): its label,
#                 its command as `step` gets it, its scope, uses, rowkey,
#                 needs and tests lines, the environment it is started in,
#                 every function its command or rowkey names and, through
#                 their bodies, every function those name (the closure), and
#                 the value of every variable those functions name.
#
# A function no row's closure holds (step, run_row, report_row, wanted, ...)
# is the gate's machinery, and so are the set-up's statements outside its
# functions and the statements below the line that change the shell itself
# (cd, exec, trap, umask, ulimit, set, shopt, source). The merge base's
# script and this one each list their rows' definitions and the machinery
# (YAKOGL_CHECK_ROW_DEFS=1: row_def, row_defs_end); when the machinery is the
# same, the rows to run are the new ones and those whose definition differs,
# with the rows whose program reads this script (the gate's self-tests:
# check_scope_selftest.sh, check_pool_selftest.sh, check_testcache_selftest.sh,
# check_selftests_selftest.sh, check_live_tests_selftest.py, and any other
# program that names check.sh). Every row runs when the machinery differs,
# when the merge base's script cannot list its rows (from before this rule),
# or when a label is not unique. The nightly run on main runs every row: the
# backstop for what this misses (a script a row runs that reads check.sh
# through another script). tools/check_scope_selftest.sh pins each rule.
#
# The rows the check.rows files and the scripts' headers declare
# (tools/check_rows.py --blocks) are rows of the script too: a change of a
# check.rows file is read as a change of this script is (a script's header
# rows are reached by the scopes of the script's path, which each has). The merge base's script lists its rows with the merge
# base's check.rows files (YAKOGL_CHECK_ROWS_AT), so a row block that was
# added or changed is a row whose definition differs (a row's default scope,
# its directory's claim, is part of its definition). A claim that changed
# reaches what the paths it moved reach (claim_changes, below), not every
# row.
#
# YAKOGL_CHECK_BASE_SCRIPT=<file> stands in for the merge base's script (the
# self-test), with the rows of the commit YAKOGL_CHECK_BASE_ROWS_AT (the work
# tree's when unset).
SCRIPT_ROWS=
ROWS_BASE=
rows_changed_by_script() {
  local base_sh rows_at=$CHANGED_BASE
  mkdir -p build/check || return 1
  base_sh=$(mktemp "$PWD/build/check/base-check.XXXXXX") || return 1
  if [ -n "${YAKOGL_CHECK_BASE_SCRIPT-}" ]; then
    cp "$YAKOGL_CHECK_BASE_SCRIPT" "$base_sh" || { rm -f "$base_sh"; return 1; }
    rows_at=${YAKOGL_CHECK_BASE_ROWS_AT-}
  else
    git show "$CHANGED_BASE:tools/check.sh" > "$base_sh" 2>/dev/null ||
      { rm -f "$base_sh"; echo "      every row: tools/check.sh (the merge base has none)"; return 1; }
  fi
  SCRIPT_ROWS=$PWD/build/check/script-rows.$$
  script_rows_changed "$base_sh" "$SCRIPT_ROWS" "$rows_at" || { rm -f "$base_sh"; SCRIPT_ROWS=; return 1; }
  ROWS_BASE=$rows_at
  rm -f "$base_sh"
  return 0
}
# script_rows_changed <base script> <out file> [<commit>]: 0 and the labels
# of the rows whose definition differs between <base script> with the
# check.rows files of <commit> (the work tree's when empty) and this script
# with the work tree's (new rows included) in <out file>; 1 and the reason
# (`every row: ...`) when it cannot tell or the machinery differs.
script_rows_changed() {
  local d base_sh=$1 out=$2 rows_at=${3-} base_defs head_defs quick=() why
  d=$(mktemp -d "$PWD/build/check/rowdefs.XXXXXX") || return 1
  if ! grep -q 'YAKOGL_CHECK_ROW_DEFS' "$base_sh"; then
    rm -rf "$d"
    echo "      every row: tools/check.sh (the merge base's script cannot list its row definitions)"
    return 1
  fi
  [ "$QUICK" -eq 0 ] || quick=(--quick)
  # row_defs_of <script> <commit of the check.rows files, or empty>
  row_defs_of() {
    env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROWS_AT="$2" YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" \
      bash "$1" ${quick[@]+"${quick[@]}"} 2>/dev/null | grep -E $'^(rowdef|machinery)\t'
  }
  # the two at once: each takes about 7 s
  row_defs_of "$base_sh" "$rows_at" > "$d/base" &
  row_defs_of "$PWD/tools/check.sh" "" > "$d/head" || { wait; rm -rf "$d"; echo "      every row: tools/check.sh (this script did not list its row definitions)"; return 1; }
  wait $! || { rm -rf "$d"; echo "      every row: tools/check.sh (the merge base's script did not list its row definitions)"; return 1; }
  base_defs=$(cat "$d/base") head_defs=$(cat "$d/head")
  rm -rf "$d"
  if ! grep -q $'^machinery\tsetup\t' <<<"$head_defs" || ! grep -q $'^machinery\tsetup\t' <<<"$base_defs"; then
    echo "      every row: tools/check.sh (a script's list of row definitions is incomplete)"
    return 1
  fi
  why=$(diff <(printf '%s\n' "$base_defs" | grep $'^machinery\t' | sort) <(printf '%s\n' "$head_defs" | grep $'^machinery\t' | sort) |
    sed -n 's/^[<>] machinery\t\([^\t]*\)\t.*/\1/p' | sort -u | tr '\n' ' ')
  if [ -n "$why" ]; then
    echo "      every row: tools/check.sh (outside the row definitions: ${why% })"
    return 1
  fi
  if [ -n "$(printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2 | sort | uniq -d)" ]; then
    echo "      every row: tools/check.sh (a row label is not unique)"
    return 1
  fi
  comm -23 <(printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2,3 | sort) \
    <(printf '%s\n' "$base_defs" | grep $'^rowdef\t' | cut -f2,3 | sort) | cut -f1 | sort -u > "$out"
  return 0
}
# YAKOGL_CHECK_READS=<record.json> (a pull request's --changed run, with the
# record of the last recording run on main, tools/check_reads.py): a row
# the record answers for (READ_VALID) is reached by what it read
# (READ_WANT), not by its scopes; any other row by its scopes, as before.
# A row's record does not answer when the row is not in it (new, failed,
# a gap, or its reads were not all seen), when its definition differs
# from the record's commit's script (script_rows_changed; when the
# machinery differs, no record answers), or when the change from the
# record's commit to the merge base reaches it (it may read other files
# now). A new path reaches the rows that list its directory or looked for
# it by name (tools/check_reads.py plan). An added path the record cannot
# answer for (a target cargo would find, a path .gitignore ignores) reaches
# by its scopes every row, recorded or not (SCOPES_WIDE), and a row that
# runs a tests/ target the path reaches (TESTS_WIDE, check_tests_reach.py).
declare -A READ_VALID=() READ_WANT=()
SCOPES_WIDE=
TESTS_WIDE=
reads_plan() {
  local commit base_sh stale line wide=() why drift=
  commit=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["commit"])' "$YAKOGL_CHECK_READS" 2>/dev/null)
  if [ -z "$commit" ] || ! git cat-file -e "$commit^{commit}" 2>/dev/null; then
    echo "check.sh: reads record $YAKOGL_CHECK_READS: unreadable, or its commit is not here: every row by its scopes"
    return 0
  fi
  base_sh=$(mktemp "$PWD/build/check/reads-check.XXXXXX") || return 0
  stale=$base_sh.stale
  # YAKOGL_CHECK_READS_SCRIPT=<file> stands in for the record's script (the
  # self-test, which records on a tree that is not committed), with the work
  # tree's check.rows files; else the record's commit's script and files
  local rows_at=$commit
  [ -z "${YAKOGL_CHECK_READS_SCRIPT-}" ] || rows_at=
  if ! { if [ -n "${YAKOGL_CHECK_READS_SCRIPT-}" ]; then cat "$YAKOGL_CHECK_READS_SCRIPT"; else git show "$commit:tools/check.sh"; fi; } > "$base_sh" 2>/dev/null ||
    ! why=$(script_rows_changed "$base_sh" "$stale" "$rows_at"); then
    echo "check.sh: reads record of ${commit:0:10}: not used, every row by its scopes: ${why#*every row: }"
    rm -f "$base_sh" "$stale"
    return 0
  fi
  # shellcheck disable=SC2086  # the paths are words
  while IFS= read -r line; do
    case "$line" in
    "valid "*) READ_VALID[${line#valid }]=1 ;;
    "want "*) READ_WANT[${line#want }]=1 ;;
    "wide "*) wide+=("${line#wide }") ;;
    "drift "*) drift=${line#drift } ;;
    esac
  done < <(python3 -I tools/check_reads.py plan "$YAKOGL_CHECK_READS" "$stale" "$CHANGED_BASE" $changed_paths)
  rm -f "$base_sh" "$stale"
  if [ "${#wide[@]}" -gt 0 ]; then
    owned_scopes_load "${wide[@]}"
    SCOPES_WIDE=$(for line in "${wide[@]}"; do scope_of_path "$line"; done | sort -u | tr '\n' ' ')
    case " $SCOPES_WIDE " in *" all "*) SCOPES_WIDE=all ;; esac
    # the targets of tests/ the wide paths there reach (ALL: every one)
    line=$(for why in "${wide[@]}"; do case "$why" in tests/*) echo "$why" ;; esac; done)
    if [ -n "$line" ]; then
      # shellcheck disable=SC2086  # the paths are words
      TESTS_WIDE=$(python3 -I tools/check_tests_reach.py $line 2>/dev/null) || TESTS_WIDE=ALL
      case "$TESTS_WIDE" in WIDEN) SCOPES_WIDE=all ;; "") TESTS_WIDE=ALL ;; esac
    fi
  fi
  [ -z "$drift" ] || echo "check.sh: reads record of ${commit:0:10}: the change from it to ${CHANGED_BASE:0:10} (${drift% *} path(s)) reaches ${drift#* } recorded row(s); they reach by their scopes"
  echo "check.sh: reads record of ${commit:0:10}: ${#READ_VALID[@]} row(s) answer by what they read, ${#READ_WANT[@]} of them reached; ${#wide[@]} added path(s) it cannot answer for, by their scopes: ${SCOPES_WIDE:-none}${TESTS_WIDE:+; tests/ targets: ${TESTS_WIDE% }}"
}
# 0 when the row with this label and command runs for a change of this
# script: its definition changed, or its program reads tools/check.sh (a
# script its command names, a .sh or .py file or an executable one, that
# names check.sh on a line that is not a comment). A C source the command
# compiles names check.sh in its comments only, and reads nothing.
script_row_wanted() {
  local label=$1 w
  shift
  [ -n "$SCRIPT_ROWS" ] || return 1
  grep -qxF -- "$label" "$SCRIPT_ROWS" && return 0
  for w in "$@"; do
    case "$w" in *.sh | *.py) ;; */*) [ -x "$w" ] || continue ;; *) continue ;; esac
    [ -f "$w" ] && grep -qE '^[[:space:]]*[^#[:space:]].*(^|[^A-Za-z0-9_.-])check\.sh' -- "$w" && return 0
  done
  return 1
}
# claim_changes: for a change of check.rows files, the tracked paths whose
# scopes differ between the claims of the merge base (ROWS_BASE) and those
# of the work tree, in CLAIM_PATHS, and the scopes they had or have, in
# CLAIM_SCOPES (tools/check_rows.py --claim-changes). Such a path reaches
# what it reached and what it reaches now, as a change of it would: a claim
# added, removed, or a path moved from one claim to another reaches the
# rows of those scopes, and nothing else does. A check.rows file the
# collector refuses, on either side, is every row (CLAIM_SCOPES=all).
CLAIM_PATHS=
CLAIM_SCOPES=
claim_changes() {
  local out
  [ -n "$ROWS_BASE" ] || return 0
  if ! out=$(YAKOGL_CHECK_ROWS_AT= python3 -I tools/check_rows.py --claim-changes "$ROWS_BASE" 2>&1); then
    echo "      every row: a check.rows file is refused, here or at ${ROWS_BASE:0:10}:"
    printf '%s\n' "$out" | sed 's/^/        /'
    CLAIM_SCOPES=all
    return 0
  fi
  CLAIM_PATHS=$(printf '%s\n' "$out" | cut -f1 | grep .)
  CLAIM_SCOPES=$(printf '%s\n' "$out" | cut -f2,3 | tr '\t ' '\n\n' | grep . | sort -u | tr '\n' ' ')
  echo "check.sh: the claims of $(printf '%s\n' "$CLAIM_PATHS" | grep -c .) path(s) changed; they reach the scopes they had and have: ${CLAIM_SCOPES:-none}"
}
SCOPES=all
TEST_TARGETS=
TESTS_NARROW=0
# The targets of tests/ whose test code the change adds or edits (issue
# #25448): cargo_test runs each of them again in other orders (order_runs).
# A test's outcome can depend on the tests that ran before it in the same
# process, or beside it on other threads; the row's own run tries one
# order. Issue #25433: a
# GL context inherited the render-target marks of the context that had its
# slot before, and a test pinned the value that leak gave in libtest's
# fixed order. The targets are those tools/check_tests_reach.py says the
# changed paths of tests/ reach; when it cannot tell (ALL, WIDEN), the root
# files the change edits. Paths of tests/ in other crates of the workspace
# are not looked at.
ORDER_TARGETS=
order_targets_of_change() {
  local paths p t
  paths=$(for p in $changed_paths; do case "$p" in tests/*.rs) [ -f "$p" ] && echo "$p" ;; esac; done)
  [ -n "$paths" ] || return 0
  # shellcheck disable=SC2086  # the paths are words
  t=$(python3 -I tools/check_tests_reach.py $paths 2>/dev/null) || t=ALL
  case "$t" in
  ALL | WIDEN | "") t=$(printf '%s\n' $paths | sed -nE 's#^tests/([^/]+)\.rs$#\1#p; s#^tests/([^/]+)/main\.rs$#\1#p') ;;
  esac
  ORDER_TARGETS=$(printf '%s\n' $t | grep . | sort -u | tr '\n' ' ')
}
if [ -n "$CHANGED_BASE" ]; then
  # YAKOGL_CHECK_PATHS="<path> ..." stands in for the diff (the self-test).
  if [ -n "${YAKOGL_CHECK_PATHS-}" ]; then
    changed_paths=$(printf '%s\n' $YAKOGL_CHECK_PATHS)
  else
    # --no-renames: a moved file is its old path removed and its new one
    # added; a rename shows only the new path, and the old one's readers
    # and scopes would not be reached
    changed_paths=$( { git diff --no-renames --name-only "$CHANGED_BASE" HEAD
      git status --porcelain --no-renames | cut -c4-; } | sort -u | grep . )
  fi
  # A change of this script or of a check.rows file runs the rows whose
  # definition it changed, not every row (rows_changed_by_script below); when
  # it cannot tell, or the change is outside the row definitions (a claim
  # of a check.rows file among them), every row.
  # shellcheck disable=SC2086  # the paths are words
  owned_scopes_load $changed_paths
  scope_paths=$changed_paths
  defs_re='tools/check\.sh|(.*/)?check\.rows'
  if grep -qxE "$defs_re" <<<"$changed_paths" && rows_changed_by_script; then
    scope_paths=$(printf '%s\n' "$changed_paths" | grep -vxE "$defs_re")
    grep -qxE '(.*/)?check\.rows' <<<"$changed_paths" && claim_changes
  fi
  # shellcheck disable=SC2086  # the scopes are words
  SCOPES=$( { for cp in $scope_paths; do scope_of_path "$cp"; done; printf '%s\n' $CLAIM_SCOPES; } | grep . | sort -u | tr '\n' ' ')
  case " $SCOPES " in *" all "*) SCOPES=all ;; esac
  # `tests`: which integration test targets the paths confined to tests/ reach.
  # ALL: cannot tell, every target of the test rows; WIDEN: a reader outside
  # tests/ (a tool, a table proof) reads a changed file, so every row; else
  # the targets. The rules about the text of tests/ are the row `tools   source
  # rules` (tools/source_rules.py, scope treekey), not a test target; the scan
  # of the whole tree for private values is the row `tools   redaction scan`
  # (tools/release/check.rows, scope licence: every change reaches it).
  case " $SCOPES " in *" tests "*)
    tests_paths=$(for cp in $changed_paths; do case " $(scope_of_path "$cp") " in *" tests "*) echo "$cp" ;; esac; done
      # a path whose claim changed, as a changed path
      [ -z "$CLAIM_PATHS" ] || YAKOGL_CHECK_ROWS_AT= python3 -I tools/check_rows.py --claim-changes "$ROWS_BASE" 2>/dev/null |
        awk -F'\t' '(" " $2 " " $3 " ") ~ / tests / { print $1 }')
    TEST_TARGETS=$(python3 -I tools/check_tests_reach.py $tests_paths 2>/dev/null) || TEST_TARGETS=ALL
    case "$TEST_TARGETS" in
    WIDEN) SCOPES=all; TEST_TARGETS= ;;
    ALL | "") TEST_TARGETS=ALL ;;
    *) TEST_TARGETS=$(printf '%s\n' $TEST_TARGETS | sort -u | tr '\n' ' '); TESTS_NARROW=1 ;;
    esac ;;
  esac
  order_targets_of_change
  echo "check.sh: --changed $CHANGED_BASE: $(printf '%s\n' "$changed_paths" | grep -c .) path(s), scopes: ${SCOPES:-none}"
  [ -n "$ORDER_TARGETS" ] && echo "check.sh: order runs (cargo_test, order_runs) for the targets of tests/ the change edits: ${ORDER_TARGETS% }"
  if [ "$SCOPES" = all ]; then
    for cp in $scope_paths; do
      case " $(scope_of_path "$cp") " in *" all "*) echo "      every row: $cp" ;; *" tests "*) echo "      every row: $cp (read outside tests/)" ;; esac
    done
  fi
  [ -n "$TEST_TARGETS" ] && echo "check.sh: tests scope: targets ${TEST_TARGETS% }"
  if [ -n "$SCRIPT_ROWS" ]; then
    echo "check.sh: tools/check.sh and the check.rows files changed the definition of $(grep -c . "$SCRIPT_ROWS") row(s); they run, with the rows whose program reads tools/check.sh:"
    sed 's/^/      changed: /' "$SCRIPT_ROWS"
  fi
  [ -n "${YAKOGL_CHECK_READS-}" ] && [ "$LOCAL" -eq 0 ] && reads_plan
fi
ROW_SCOPES=all
ROW_TESTS=
scope() { ROW_SCOPES="$*"; }
# tests_row <target>...: the next row runs those root integration test
# targets (tests/<target>.rs) from a function, so `step` cannot see a
# `--test` in its arguments. A step also reads its own `--test <name>`.
tests_row() { ROW_TESTS="$*"; }
# 0 when the row under the current `scope` line is wanted only for the
# `tests` scope with a narrowed target list: it runs just those targets.
tests_narrow_row() {
  local s
  [ "$TESTS_NARROW" -eq 1 ] || return 1
  for s in $ROW_SCOPES; do
    [ "$s" = tests ] && continue
    case "$s" in all | licence | local) return 1 ;; esac
    case " $SCOPES " in *" $s "*) return 1 ;; esac
  done
  return 0
}
# 0 when the rows under the current `scope` line are selected.
wanted() {
  local s
  # a row the reads record answers for: what it read, and the added paths
  # the record cannot answer for
  if [ -n "${label-}" ] && [ -n "${READ_VALID[$label]+x}" ]; then
    [ -n "${READ_WANT[$label]+x}" ] && return 0
    [ "$SCOPES_WIDE" = all ] && return 0
    for s in $ROW_SCOPES; do
      # `all` and `licence` rows are reached by any such path, as before
      [ "$s" = all ] || [ "$s" = licence ] && [ -n "$SCOPES_WIDE" ] && return 0
      case " $SCOPES_WIDE " in *" $s "*) return 0 ;; esac
    done
    if [ -n "$ROW_TESTS" ] && [ -n "$TESTS_WIDE" ]; then
      [ "$TESTS_WIDE" = ALL ] && return 0
      for s in $ROW_TESTS; do case " $TESTS_WIDE " in *" $s "*) return 0 ;; esac; done
    fi
    return 1
  fi
  if [ "$SCOPES" = all ]; then
    [ "$LOCAL" -eq 0 ] && return 0
    for s in $ROW_SCOPES; do [ "$s" = local ] && return 0; done
    return 1
  fi
  # a row that runs target <t> of tests/ is wanted when the change reaches <t>
  if [ -n "$ROW_TESTS" ] && [ -n "$TEST_TARGETS" ]; then
    [ "$TEST_TARGETS" = ALL ] && return 0
    for s in $ROW_TESTS; do case " $TEST_TARGETS " in *" $s "*) return 0 ;; esac; done
  fi
  for s in $ROW_SCOPES; do
    [ "$s" = all ] && return 0
    # `licence` is reached by any changed path: the audit reads every tracked file.
    [ "$s" = licence ] && [ -n "$changed_paths" ] && return 0
    case " $SCOPES " in *" $s "*) return 0 ;; esac
  done
  return 1
}
skips=0
rows_cached=0
# --no-clippy: a clippy row (its label starts with "clippy") is left out by
# choice, for the nightly gate to run. It is counted apart, never as a skip
# of the scope map and never as a gap.
clippy_left_n=0
is_clippy_row() {
  [ "$NO_CLIPPY" -eq 1 ] && [[ "$1" == "clippy "* ]]
}
clippy_left() {
  local text
  printf -v text '\033[2mleft  %s (clippy: left to the nightly)\033[0m' "$*"
  queue_line "$text"
  clippy_left_n=$((clippy_left_n + 1))
}
# --only <ERE>: a row the mode selects whose title does not match is left
# out by choice, counted apart like the clippy rows above.
only_left_n=0
only_left() {
  [ -n "$ONLY" ] && ! [[ "$1" =~ $ONLY ]] || return 1
  only_mark "$1"
}
only_mark() {
  queue_line "$(printf '\033[2mleft  %s (--only)\033[0m' "$1")"
  only_left_n=$((only_left_n + 1))
}
skip() {
  local text
  printf -v text '\033[2mskip  %s\033[0m' "$*"
  queue_line "$text"
  skips=$((skips + 1))
}

# Every row ends with the seconds it took, so a gate log says where the time
# went: measured 2026-10-10, a full gate is about 45 min alone and 90 min
# beside four cargo builds on this 8-core host, and no row carried a time, so
# nothing said which rows to shorten or run in parallel. The time is the
# row's own, from its start to its end, not the time it waited.
#
# The log prints the rows in the script's order, so a row's line comes when
# every earlier row has ended, and the line's own time says nothing of when
# the row ran (issue #25313: 13 rows printed in one second after a long row
# before them). So each row that ran also prints, under its line, when it
# started and ended (seconds since the gate started), how long it waited for
# a place in the pool and for earlier rows (`uses`), and what its compilers
# did: how many, their seconds compiling and waiting for memory, the largest
# one's peak memory (tools/check_rustc_slot.py), and for a test row the
# seconds of its build and of its test binaries, and the CPU seconds of its
# processes (the pool's weights, below). The same, one line per row
# in the order the rows ended, goes to build/check-times/<pid>.tsv as each
# row ends, so a cancelled run keeps it too (the CI's artifact).
gate_t0=$SECONDS
GATE_EPOCH0=${EPOCHREALTIME/,/.}
# YAKOGL_CHECK_TIMES names the file instead (a self-test that reads the table
# of a run it started: with several runs at once, "the newest file of
# build/check-times" is another run's).
TIMES=${YAKOGL_CHECK_TIMES:-build/check-times/$$.tsv}
unset YAKOGL_CHECK_TIMES # this run's file only: a check.sh a row starts has its own
# Every compiler's line (tools/check_rustc_slot.py: its wait, time, peak
# memory, class), after its row's number, so the classes can be measured
# again from any run's artifact.
COMPILERS=${TIMES%.tsv}.compilers.tsv
mkdir -p build/check-times "$(dirname "$TIMES")" && for d in build/check-times/*.tsv; do
  b=${d##*/}
  [ -e "$d" ] && [ "$d" != "$TIMES" ] && [ "$d" != "$COMPILERS" ] && ! kill -0 "${b%%.*}" 2>/dev/null && rm -f "$d"
done
: > "$COMPILERS"
printf 'row\tlabel\treached\tstarted\tended\twaited_pool\twaited_rows\tran\tverdict\tcompilers\tcompiler_s\tcompiler_s_waiting_for_memory\tmax_rss_mb\tbuild_s\ttests_s\ttarget_dirs\tcpu_s\n' > "$TIMES"

# A row with no progress is named while it waits. The log prints the rows in
# the script's order, so one row that never ends stops the log: PR #25319's
# gate printed nothing for 3 h 56 min until the job's limit (a compiler that
# waited for its own slot), and the log did not say which row. So a watcher
# looks at the running rows every few seconds: a row whose files under
# $ROWS (its output, its compilers' lines) have not changed for
# YAKOGL_CHECK_STALL_S seconds (default 900) is printed with how long it has
# run and its processes, and again each time that long passes. It only
# reports; a long test binary that prints nothing is named too.
STALL_S=${YAKOGL_CHECK_STALL_S:-900}
[[ $STALL_S =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_STALL_S '$STALL_S' is not a count of seconds"; exit 2; }
WATCH_PID=
# stop_watch ends the watcher with SIGTERM. Without a trap bash died at
# once, also inside `$(date +%s)`: the substitution's pipe closed under the
# running date, which then wrote "date: write error: Broken pipe" into the
# run's log (SIGPIPE is ignored on the runners; PR #25255's gate, the --jobs
# self-test's one-job log, issue #25616). bash runs a trap only after the
# command it waits for has ended, so the watcher stops between commands.
watch_rows() {
  local main=$1 f n pid now last told label
  trap 'exit 0' TERM
  declare -A told_at=()
  while kill -0 "$main" 2>/dev/null && [ ! -e "$ROWS/watch.stop" ]; do
    sleep 1 < /dev/null > /dev/null 2>&1
    now=$(date +%s)
    for f in "$ROWS"/*.started; do
      [ -e "$f" ] || continue
      n=${f##*/}
      n=${n%.started}
      [ ! -e "$ROWS/$n.done" ] && [ -e "$ROWS/$n.pid" ] || continue
      last=$(stat -c %Y "$ROWS/$n".* 2>/dev/null | sort -n | tail -1)
      told=${told_at[$n]-0}
      [ $((now - last)) -ge "$STALL_S" ] && [ $((now - told)) -ge "$STALL_S" ] || continue
      told_at[$n]=$now
      label=$(cat "$ROWS/$n.label" 2>/dev/null)
      pid=$(cat "$ROWS/$n.pid")
      printf 'check.sh: no progress for %ss: row %s "%s", running %ss; its processes:\n' \
        "$((now - last))" "$n" "$label" "$((now - $(stat -c %Y "$f")))"
      ps -eo pid=,ppid=,etimes=,stat=,args= | awk -v root="$pid" '
        { p[$1] = $2; l[$1] = $0 }
        END { for (q in p) { x = q; while (x in p && x != root && x > 1) x = p[x]; if (x == root) print substr(l[q], 1, 200) } }' |
        sort -n | head -20 | sed 's/^/      /'
    done
  done
}
# The watcher is no job of this shell (disowned): `wait` and the pool's
# count of rows (jobs -rp) never see it. summary stops it.
start_watch() {
  [ -z "$WATCH_PID" ] || return 0
  watch_rows "$$" &
  WATCH_PID=$!
  disown "$WATCH_PID"
}
stop_watch() {
  [ -n "$WATCH_PID" ] || return 0
  : > "$ROWS/watch.stop"
  kill "$WATCH_PID" 2>/dev/null
  WATCH_PID=
}

# The pool: --jobs N or YAKOGL_CHECK_JOBS=N runs up to N rows at once. The
# default is 1, the rows one after another.
#
# The rows at once are also bounded by the cores they use. Each row has a
# weight, the cores it keeps busy, and the pool starts the next row only
# while the weights of the running rows and its own add up to no more than
# the cores (YAKOGL_CHECK_POOL_CORES, default nproc). One count of rows was
# wrong for the two kinds of rows a gate has (issue #25313; CI runs
# 47806067916, 47785156758, 47677217403, 8 cores, 4 rows): in the first
# ~1,240 s four whole-suite test rows ran and the CPU was full (load1 14 to
# 15, CPU pressure 51-55 %); in the ~3,500 s after them four one-core rows
# ran, load1 2 to 5, and half the cores were idle. "--jobs 8" alone would
# also put eight whole-suite rows at once on the full CPU.
#
# The weight comes from what the row runs (row_weight), not from a list of
# rows:
#   - a whole-suite test row (cargo_test or mali_known_failures that names
#     no target: every test binary of a feature set) weighs a quarter of
#     the cores. One alone does not fill the machine: its build has long
#     stretches of one compiler. On 8 cores a run of every row (docs/ci.md,
#     section 1) took 1174 s one row at a time, 877 s with two and 547-593 s
#     with four; and four whole-suite rows at once fill the CPU (above). So
#     four of them run at once, as before, and nothing beside them. Their
#     compilers share the jobserver and the memory slots with every other
#     row's, as before.
#   - a Zephyr image row (zephyr_*: west, cmake, ninja) weighs 2: four of
#     them at once held load1 5 to 9 on 8 cores (run 47806067916).
#   - every other row weighs 1: a script, a self-test, a row of one test
#     target, a cargo build or clippy (their compilers take jobserver
#     tokens, which bound them already). Four of them at once held load1 2
#     to 5 (the same runs).
#   - a row that starts several processes itself says so in a `weight N`
#     line before its step (`weight:` in a check.rows block), with the
#     measurement in its comment.
# A weight above the cores counts as the cores, so such a row runs alone.
#
# The pool starts the rows in the script's order and never lets a later row
# pass one that waits: a heavy row that does not fit waits for running rows
# to end, and no row behind it starts meanwhile. So it starts at the latest
# when every earlier row has ended; it is never starved by a stream of light
# rows. The price is cores left idle while it waits, at most the length of
# the longest earlier row. A row that waits for its lanes (`uses`, below)
# holds its weight meanwhile, as it held its place in the pool before.
#
# Each row's line of build/check-times also gives its CPU seconds (cpu_s,
# its processes' user and system time), so a weight can be checked against
# what the row used (cpu_s / ran is its mean of cores busy).
#
# Rows that share a path say so in a `uses` line just before the step:
# `w:NAME` writes it, `r:NAME` reads it. A row starts after the last earlier
# row that wrote a NAME it uses, and a writer also after every earlier
# reader, so rows on one path keep the script's order and the other rows
# overlap. Every row reads `tree`, the checkout; a row that edits the
# checkout (a self-test's probe files) writes it, and so runs alone.
# cargo's lock on a target directory already serializes two builds in it; a
# `uses` line is for a path two rows can leave different: a binary or an
# archive cargo copies out under a fixed name for whatever features built it
# last, a generated file another row reads, a scratch directory. <target> is
# the build's own directory (cargo_build below): check.sh's cargo builds each
# feature set in a directory of its own, a script's cargo in $GATE_TARGET.
# The names:
#
#   tree            the checkout
#   precompile-bin  <target>/debug/yakogl-precompile: tools/precompile/prove.sh
#                   builds it per feature set in $GATE_TARGET
#   tier-tables     build/precompiled/check-{powervr,gc7000}.rs
#   precompile-test-tmp  build/test-tmp/precompile-*, yakogl-precompile-list-*
#                   (fixed paths yakogl-precompile's tests write)
#   capi-debug      <target>/debug/libyakogl_capi.a of CAPI_BUILD
#                   (api_coverage.py reads it)
#   release         <target>/release/libyakogl.rlib and libyakogl_capi.a
#                   (the no-table and no-knob rows)
#   rgx-target      build/pvr-check/rgx-target
#   v3d-mesa        build/v3d-check/mesa and build/v3d-check/tmp
JOBS=${YAKOGL_CHECK_JOBS:-1}
[[ $JOBS =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: --jobs/YAKOGL_CHECK_JOBS '$JOBS' is not a count"; exit 2; }
POOL_CORES=${YAKOGL_CHECK_POOL_CORES:-$(nproc)}
[[ $POOL_CORES =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_POOL_CORES '$POOL_CORES' is not a count"; exit 2; }
# The weight of each running row of the pool, by its pid.
declare -A POOL_W=()

# The compilers' memory. Every compiler cargo starts (rustc, and clippy-driver
# under `cargo clippy`) goes through tools/check_rustc_slot.py (RUSTC_WRAPPER),
# which waits until the memory budget has room for it: the compilers at once
# never book more than the budget. Without a bound each cargo starts one
# compiler per core: on 2026-10-13 runner C (16 threads, 16 GB, no swap) ran
# about ten clippy-drivers of 1 to 1.6 GB under four rows, ran out of memory
# and hung for two hours (its kernel log: "Out of memory: Killed process ...
# (clippy-driver)"). The budget is MemAvailable at the start less MEM_KEEP_MB
# (2048) for everything that is not a compiler: the test binaries, cargo,
# nextest, the shells (YAKOGL_CHECK_MEM_BUDGET_MB sets it instead; the
# self-tests do). A compiler books what its class needs: the classes are a
# table of measured peaks in the wrapper (the library's unit-test binary
# about 3.3 GB, a test crate under 0.4 GB), and a compile above its class
# fails its row (over_class), so the table is measured again when it grows.
# Until issue #25313's measurement every compiler but a test crate or a build
# script booked a whole 3072 MB slot: the library's unit-test binary less than
# it uses (3,329 MB in run 47677217403), the library and the small crates far
# more.
#
# The slots are held by the compilers, never by the rows. Until issue #25313
# a pool row held a jobserver token for its whole life, also while it waited
# for cargo's build lock, for another row or for its test binaries; with 4
# rows and 3 slots the cargo that compiled had no token to spare and ran one
# rustc on one thread, and the gate compiled on one core of eight (3 to 5
# hours for a pull request that reached every row).
#
# The jobserver is for the compilers' threads: a GNU make jobserver with one
# token per core, which every cargo of the run shares (cargo -j and rustc's
# parallel code generation take its tokens). So one cargo can use every core
# that is free, and the rows' cargos together use no more than the cores.
# A jobserver already in the environment (check.sh under make -j, or a
# self-test's check.sh inside a row) is used as it is, with the outer run's
# slots when the outer run is a check.sh.
# Diagnostics cargo stored from an earlier build whose jobserver could not be
# opened. cargo keeps a unit's compiler diagnostics in the target directory
# (.fingerprint/<unit>/output-*, or <pkg>/<hash>/fingerprint/output-* in the
# build-dir layout of Cargo 1.100.0 and later, which has no .fingerprint
# directory) and prints them again on every later build
# while the unit is fresh, so one such build makes every row that builds the
# unit red, in every later run, until the source changes. They are removed
# here, before any row: a build that still cannot open its jobserver says so
# again in its own output, and that stays a red row. Only the outermost run
# does it (the arm below that makes the jobserver): a nested check.sh would
# edit files that the sibling rows' cargo writes at the same time, and a
# write between the read and the rename of `sed -i` is lost. Every file it
# edits is named. The match is the JSON field of rustc's diagnostic, so a
# diagnostic whose source snippet only contains the words is kept.
purge_cached_jobserver_warnings() {
  local tgt=${CARGO_TARGET_DIR:-target} f n=0
  local pat='"message":"failed to connect to jobserver from environment variable'
  [ -d "$tgt" ] || return 0
  while IFS= read -r -d '' f; do
    sed -i "\\#$pat#d" "$f" && n=$((n + 1)) && echo "check.sh: purged the cached jobserver diagnostic from $f"
  done < <(find "$tgt" \( -path '*/.fingerprint/*' -o -path '*/fingerprint/*' \) -name 'output-*' -type f \
    -exec grep -l -Z -F "$pat" {} + 2>/dev/null)
  [ "$n" -eq 0 ] || echo "check.sh: removed cached 'failed to connect to jobserver' diagnostics of an earlier build from $n file(s) under $tgt"
}
JS_OWN=0
case " ${CARGO_MAKEFLAGS-} ${MAKEFLAGS-} " in
*--jobserver-auth=*) ;;
*)
  avail=$(awk '/^MemAvailable:/ { print int($2 / 1024) }' /proc/meminfo)
  [[ $avail =~ ^[0-9]+$ ]] || { echo "check.sh: no MemAvailable in /proc/meminfo"; exit 2; }
  MEM_KEEP_MB=2048
  budget=${YAKOGL_CHECK_MEM_BUDGET_MB:-$((avail > MEM_KEEP_MB ? avail - MEM_KEEP_MB : 1))}
  [[ $budget =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_MEM_BUDGET_MB '$budget' is not a count of MB"; exit 2; }
  # The FIFO is outside the checkout. Under build/ it went when the next job's
  # actions/checkout ran `git clean -ffdx` beside a gate that an earlier
  # cancel had orphaned (ps: tools/check.sh alive, its build/check/tests-<pid>
  # gone): that gate's cargo then started rustc with a jobserver it could not
  # open, and rustc's warning "failed to connect to jobserver" was stored in
  # the shared target directory and replayed to every later build of the unit
  # (docs/ci.md; the 7 V3D test rows of run 39062794102, 2026-10-18). That the
  # clean removed the FIFO is INFERRED from those three observations (the
  # orphan alive, its tests-<pid> gone, the pid in the warning not the run's);
  # the removal itself was not observed. A run's directory holds a lock for the
  # run's lifetime, so that the next run sweeps only the directories whose
  # lock is free. The directory gets its name only once its lock is held
  # (made as yakogl-check-jsnew.*, locked, then renamed): a sweep of a run
  # that starts at the same moment found the lock file before the owner held
  # it, took it and removed the directory (the scope self-test's plans, which
  # start check.sh many times at once: "mkfifo: ... No such file or
  # directory").
  #
  # Outside the checkout whatever TMPDIR is (issue #25435). A TMPDIR inside
  # it is common: selftest_row gives each self-test one under build/, and a
  # self-test that starts a check.sh (tools/check_pool_selftest.sh) passed
  # it on, so that run's FIFO was in the checkout. Anything that removes
  # files there while the run lives (the next job's `git clean -ffdx`, a
  # person's `rm -rf build`) removes the FIFO; each rustc that cargo starts
  # after that cannot open it, warns "failed to connect to jobserver", and
  # cargo stores the warning in the target directory, which the run may
  # share with the gate (CARGO_TARGET_DIR is inherited). Then /tmp: a FIFO
  # holds no data, so the size of /tmp does not matter.
  JS_TMP=$(realpath -m "${TMPDIR:-/tmp}")
  case "$JS_TMP/" in "$(realpath "$PWD")/"*) JS_TMP=/tmp ;; esac
  for d in "$JS_TMP"/yakogl-check-jsnew.*; do
    # a run that stopped between making and naming its directory
    d_pid=${d##*/yakogl-check-jsnew.}
    d_pid=${d_pid%%.*}
    [ -d "$d" ] && ! kill -0 "$d_pid" 2>/dev/null && rm -rf "$d"
  done
  for d in "$JS_TMP"/yakogl-check-js.*; do
    [ -d "$d" ] || continue
    if [ -e "$d/lock" ]; then
      # The owner holds a lock on this file for as long as it runs (below); a
      # directory whose lock can be taken has no owner. A pid check alone
      # would take a recycled pid for a live run.
      # stderr first: another sweep may remove the directory between the test
      # and the open, and the failed open must not report into the log.
      (flock -n 8) 2>/dev/null 8< "$d/lock" && rm -rf "$d"
    else
      # Made before the owner took the lock, or by a check.sh that had none.
      d_pid=${d##*/yakogl-check-js.}
      d_pid=${d_pid%%.*}
      kill -0 "$d_pid" 2>/dev/null || rm -rf "$d"
    fi
  done
  JS_DIR=$(mktemp -d "$JS_TMP/yakogl-check-jsnew.$$.XXXXXX") || { echo "check.sh: cannot make a directory for the jobserver in $JS_TMP"; exit 2; }
  trap 'rm -rf "$JS_DIR"' EXIT
  exec 7> "$JS_DIR/lock" && flock -n 7 || { echo "check.sh: cannot lock $JS_DIR/lock"; exit 2; }
  d=$JS_TMP/yakogl-check-js.${JS_DIR##*/yakogl-check-jsnew.}
  mv -T "$JS_DIR" "$d" || { echo "check.sh: cannot rename $JS_DIR to $d"; exit 2; }
  JS_DIR=$d
  # A FIFO and not inherited file descriptors (--jobserver-auth=N,M): the
  # rows run through tools that close descriptors above 2 (common-tally
  # starts its commands through Python's subprocess), and a cargo started
  # under it warned "failed to connect to jobserver". A path survives that.
  JS_FIFO=$JS_DIR/jobserver
  mkfifo "$JS_FIFO" && exec 9<> "$JS_FIFO" || { echo "check.sh: cannot make the jobserver $JS_FIFO"; exit 2; }
  CORES=$(nproc)
  # One token per core, less the one each cargo has without a token (the
  # GNU make convention for -jN).
  [ "$CORES" -le 1 ] || printf '%*s' "$((CORES - 1))" '' | tr ' ' + >&9
  export MAKEFLAGS="-j$CORES --jobserver-auth=fifo:$JS_FIFO" CARGO_MAKEFLAGS="-j$CORES --jobserver-auth=fifo:$JS_FIFO"
  # The budget's units: a lock file each, in $JS_DIR/slots
  # (tools/check_rustc_slot.py). A RUSTC_WRAPPER the caller set is kept,
  # run by the slots' wrapper.
  # A check.sh started inside a row of another one (a self-test's, with the
  # jobserver variables removed) finds the outer run's slots' wrapper in
  # RUSTC_WRAPPER. That one is not kept: its inner wrapper is the outer run's.
  # Kept, each compiler went through the wrapper twice, on the same slots
  # (the outer YAKOGL_CHECK_* variables are replaced below), and the second
  # waited for the units the first held for it: with room for one, for ever (PR
  # #25319's gate, run 47630483538: the pool self-test's one-slot demo, 3 h
  # 56 min without a line until the job's limit).
  inner=${RUSTC_WRAPPER-}
  [ "${inner##*/}" != check_rustc_slot.py ] || inner=${YAKOGL_CHECK_INNER_WRAPPER-}
  mkdir "$JS_DIR/slots" || { echo "check.sh: cannot make $JS_DIR/slots"; exit 2; }
  export YAKOGL_CHECK_INNER_WRAPPER=$inner YAKOGL_CHECK_JS_FIFO=$JS_FIFO \
    YAKOGL_CHECK_SLOTS_DIR=$JS_DIR/slots YAKOGL_CHECK_MEM_BUDGET_MB=$budget RUSTC_WRAPPER=$PWD/tools/check_rustc_slot.py
  JS_OWN=1
  # The compilers a row can have at once, for lockwait_summary: as many of the
  # library's class as the budget holds, at most one per core.
  SLOTS=$(YAKOGL_CHECK_MEM_BUDGET_MB=$budget tools/check_rustc_slot.py --fit lib) || exit 2
  [ "$SLOTS" -le "$CORES" ] || SLOTS=$CORES
  echo "check.sh: compilers book at most $budget MB ($avail MB available, $MEM_KEEP_MB MB kept back; classes in tools/check_rustc_slot.py), $CORES cores; $CORES jobserver tokens for the compilers' threads"
  [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ] || purge_cached_jobserver_warnings
  ;;
esac
ROW_USES=
uses() { ROW_USES="$*"; }
# rowkey <function> [args]: the row after it has an input key (below).
ROW_KEY=
rowkey() { ROW_KEY="$*"; }
# needs <file> <how to make it>: the row after it reads <file>, which the
# checkout does not carry (gitignored). Without it the row is a gap naming
# the file, not a failed build. A plan and the key listing still list the row.
ROW_NEEDS=
ROW_NEEDS_HOW=
needs() { ROW_NEEDS=$1; ROW_NEEDS_HOW=$2; }
# weight <N>: the row after it keeps N cores busy (the pool, above).
ROW_WEIGHT=
weight() {
  [[ ${1-} =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: a weight line says '${1-}', not a count of cores" >&2; exit 2; }
  ROW_WEIGHT=$1
}
# row_weight <weight line or empty> <command...>: the row's weight in the
# pool, at most POOL_CORES (the pool, above).
row_weight() {
  local w=$1 a
  shift
  if [ -z "$w" ]; then
    w=1
    # the runner: past `env NAME=value...` and no_board_env
    if [ "${1-}" = env ]; then
      shift
      while [[ ${1-} == [A-Za-z_]*=* ]]; do shift; done
    fi
    [ "${1-}" != no_board_env ] || shift
    case "${1-}" in
    cargo_test | mali_known_failures)
      w=$((POOL_CORES / 4))
      for a in "${@:2}"; do
        case "$a" in
        --test | --test=* | --lib | --bin | --bin=* | --bins | --example | --example=* | --examples | \
          --bench | --bench=* | --benches | --doc | -p | --package | --package=*) w=1 ;;
        esac
      done
      ;;
    zephyr_*) w=2 ;;
    esac
  fi
  [ "$w" -ge 1 ] || w=1
  [ "$w" -le "$POOL_CORES" ] || w=$POOL_CORES
  echo "$w"
}
# pool_weight: the weights of the rows running now (the jobs of this shell
# are its rows; the stall watcher is disowned).
pool_weight() {
  local p sum=0
  for p in $(jobs -rp); do sum=$((sum + ${POOL_W[$p]-1})); done
  echo "$sum"
}
declare -A LANE_W=() LANE_R=()
# lane_tag <name> <done-file>...: adds each file to ROW_DEPS as <name>=<file>,
# so run_row can say which lane a row waited on (lockwait_summary).
lane_tag() {
  local name=$1 f
  shift
  for f; do ROW_DEPS="$ROW_DEPS $name=$f"; done
}
# lane_deps <n> <uses>: the done-files row <n> waits for, in ROW_DEPS, and
# the lanes updated for the rows after it.
lane_deps() {
  local n=$1 list=$2 u name me="$ROWS/$1.done"
  ROW_DEPS=
  case " $list " in *" w:tree "*) ;; *) list="$list r:tree" ;; esac
  for u in $list; do
    name=${u#?:}
    case "$u" in
    w:?*)
      lane_tag "$name" ${LANE_W[$name]-} ${LANE_R[$name]-}
      LANE_W[$name]=$me
      LANE_R[$name]=
      ;;
    r:?*)
      lane_tag "$name" ${LANE_W[$name]-}
      LANE_R[$name]="${LANE_R[$name]-} $me"
      ;;
    *) echo "check.sh: a uses line names '$u', not w:NAME or r:NAME" >&2; exit 2 ;;
    esac
  done
}
# A row that reads a lane (r:NAME) reads what the lane's writer (w:NAME)
# made, and a fresh checkout has none of it. So a planned reader plans the
# lane's last writer before it when the plan skipped that writer, however
# either was chosen (scopes, a changed row definition, a program that reads
# check.sh, the reads record, --local), and the writer's own reads the same
# way. Lanes only ordered rows before: PR #25403's gate ran the api coverage
# row (its tool names check.sh) without the yakogl-capi build that makes the
# archive it reads (issue #25422). `tree`, every row's implicit r:tree, is
# the checkout itself: no row makes it, so it plans nothing.
# LANE_SKIPPED[NAME]: the last writer the plan skipped, as its saved `step`;
# LANE_SEEN[NAME]: a writer was reached, planned or skipped; LANE_PULL=1:
# the next `step` is such a writer, planned without asking wanted().
# LANE_SKIPPED_ONLY[NAME]: that writer was left out by --only (counted in
# only_left_n, not in skips). ONLY_PULLER_LEFT: whether the row that pulls a
# writer is itself left out by --only (the writer then runs only if its own
# title matches).
declare -A LANE_SKIPPED=() LANE_SEEN=() LANE_SKIPPED_ONLY=()
LANE_PULL=0
ONLY_PULLER_LEFT=1
# lane_skipped <uses> <scopes> <label> <key> <needs> <needs how> <command...>
lane_skipped() {
  local u saved
  saved=$(printf '%q ' "$@")
  for u in $1; do
    case "$u" in w:tree) ;; w:?*) LANE_SKIPPED[${u#w:}]=$saved LANE_SEEN[${u#w:}]=1; unset "LANE_SKIPPED_ONLY[${u#w:}]" ;; esac
  done
}
# lane_writers <label> <uses>: before the planned row <label>, the skipped
# writers of the lanes it reads; then its own writes replace the lanes'.
lane_writers() {
  local label=$1 u name saved scopes=$ROW_SCOPES
  local -a w
  for u in $2; do
    case "$u" in r:tree | w:?*) continue ;; esac
    name=${u#r:}
    if [ -n "${LANE_SKIPPED[$name]+x}" ]; then
      eval "w=(${LANE_SKIPPED[$name]})"
      unset "LANE_SKIPPED[$name]"
      ROW_SCOPES=${w[1]} ROW_USES=${w[0]} ROW_KEY=${w[3]} ROW_NEEDS=${w[4]} ROW_NEEDS_HOW=${w[5]} LANE_PULL=1
      if [ -n "${LANE_SKIPPED_ONLY[$name]+x}" ]; then
        only_left_n=$((only_left_n - 1))
      else
        skips=$((skips - 1))
      fi
      saved=$only_left_n
      step "${w[2]}" "${w[@]:6}"
      [ "$only_left_n" -gt "$saved" ] ||
        queue_line "      (planned for '$label': it reads lane $name, which that row writes)"
      ROW_SCOPES=$scopes
    elif [ -z "${LANE_SEEN[$name]+x}" ]; then
      echo "check.sh: '$label' reads lane $name, and no row before it writes it" >&2
      exit 2
    fi
  done
  for u in $2; do
    case "$u" in w:tree) ;; w:?*) unset "LANE_SKIPPED[${u#w:}]" "LANE_SKIPPED_ONLY[${u#w:}]"; LANE_SEEN[${u#w:}]=1 ;; esac
  done
}

# step <label> <command...>
step() {
  local label="$1" n row_uses=$ROW_USES row_key=$ROW_KEY row_needs=$ROW_NEEDS row_needs_how=$ROW_NEEDS_HOW h pull=$LANE_PULL
  local row_w=$ROW_WEIGHT
  shift
  LANE_PULL=0
  ROW_USES=
  ROW_KEY=
  ROW_NEEDS=
  ROW_NEEDS_HOW=
  ROW_WEIGHT=
  local ta pt=
  for ta in "$@"; do
    [ "$pt" = --test ] && ROW_TESTS="$ROW_TESTS $ta"
    pt=$ta
  done
  local row_tests=$ROW_TESTS
  if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ]; then
    local -a kw=()
    read -r -a kw <<< "$row_key"
    row_def_closure "$@" ${kw[@]+"${kw[@]}"}
    row_def "$label" "$row_uses" "$row_key" "$row_needs" "$@"
    ROW_TESTS=
    return 0
  fi
  if [ "$pull" -eq 0 ] && ! wanted && ! script_row_wanted "$label" "$@"; then
    ROW_TESTS=
    lane_skipped "$row_uses" "$ROW_SCOPES" "$label" "$row_key" "$row_needs" "$row_needs_how" "$@"
    skip "$label"
    return 0
  fi
  ROW_TESTS=
  if is_clippy_row "$label"; then clippy_left "$label"; return 0; fi
  # --only: a row whose title does not match is left out, unless a matching
  # row pulled it in as the writer of a lane it reads. A left-out row still
  # pulls the writers it reads (left out too unless they match), and its own
  # writes stay pullable by a later matching row, as a skipped writer's are.
  local only_out=0
  if [ -n "$ONLY" ] && ! [[ "$label" =~ $ONLY ]]; then only_out=1; fi
  if [ "$pull" -eq 1 ] && [ "$ONLY_PULLER_LEFT" -eq 0 ]; then only_out=0; fi
  ONLY_PULLER_LEFT=$only_out lane_writers "$label" "$row_uses"
  if [ "$only_out" -eq 1 ]; then
    lane_skipped "$row_uses" "$ROW_SCOPES" "$label" "$row_key" "$row_needs" "$row_needs_how" "$@"
    for h in $row_uses; do
      case "$h" in w:tree) ;; w:?*) LANE_SKIPPED_ONLY[${h#w:}]=1 ;; esac
    done
    only_mark "$label"
    return 0
  fi
  # YAKOGL_CHECK_PLAN=reach: each plan line also says what reaches the row,
  # its scopes and its test targets (tools/check_scope_selftest.sh).
  if [ "${YAKOGL_CHECK_PLAN-}" = reach ]; then
    local text
    printf -v text 'plan  %s\treach %s; tests%s; uses%s' "$label" "$ROW_SCOPES" "$row_tests" "${row_uses:+ $row_uses}"
    queue_line "$text"
    oks=$((oks + 1))
    return 0
  fi
  # YAKOGL_CHECK_PLAN=weight: each plan line also gives the row's weight in
  # the pool and its lanes (tools/check_pool_selftest.sh).
  if [ "${YAKOGL_CHECK_PLAN-}" = weight ]; then
    queue_line "$(printf 'plan  %s\tweight %s; uses %s' "$label" "$(row_weight "$row_w" "$@")" "$row_uses")"
    oks=$((oks + 1))
    return 0
  fi
  if [ -n "${YAKOGL_CHECK_PLAN-}" ]; then queue_line "plan  $label"; oks=$((oks + 1)); return 0; fi
  # YAKOGL_CHECK_INPUT_KEYS=1: print each keyed row's key and run nothing
  # (tools/check_testcache_selftest.sh).
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    [ -n "$row_key" ] || return 0
    if h=$(row_key "$row_key" "$@" 2>&1); then
      queue_line "key   $label $(printf '%s\n' "$h" | sha256sum | cut -c1-64)"
    else
      queue_line "key   $label (not made: $(printf '%s\n' "$h" | tail -1))"
    fi
    return 0
  fi
  if [ -n "$row_needs" ] && [ ! -f "$row_needs" ]; then
    gap "$label: $row_needs is missing ($row_needs_how): not built"
    return 0
  fi
  entries=$((entries + 1))
  n=$entries
  printf '%s\n' "$label" > "$ROWS/$n.label"
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.reached"
  lane_deps "$n" "$row_uses"
  start_watch
  if [ "$JOBS" -eq 1 ]; then
    run_row "$n" "$ROW_DEPS" "$row_key" "$@"
  else
    echo "queued $EPOCHREALTIME" > "$ROWS/$n.sched"
    # In the script's order: this row waits until it fits, and no later row
    # starts before it (the pool, above).
    local w
    w=$(row_weight "$row_w" "$@")
    while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ] || [ $(($(pool_weight) + w)) -gt "$POOL_CORES" ]; do
      wait -n
      flush_entries
    done
    run_row "$n" "$ROW_DEPS" "$row_key" "$@" &
    POOL_W[$!]=$w
  fi
  flush_entries
}

# run_row <n> <done-files> <key> <command...>: one row, in a process of its
# own. It waits for the rows it depends on, runs the command with its output
# in n.out and what it writes to fd 3 in n.notes (cargo_test's lines about
# the binaries it did not run), and leaves its verdict in n.verdict and its
# seconds in n.time. n.done comes last: the entry is complete. A row with an
# input key (<key> not empty) that passed on main is not run: its recorded
# log stands in for its output (row_cached).
#
# A row holds no compiler slot and no jobserver token: its compilers take
# them (tools/check_rustc_slot.py), so a row that waits for earlier rows,
# for cargo's build lock or for its test binaries keeps nothing from the
# rows that compile (issue #25313).
run_row() (
  n=$1
  deps=$2
  key=$3
  shift 3
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.forked"
  echo "$BASHPID" > "$ROWS/$n.pid"
  # n.sched: when the row was launched, each lane wait, when it started, and
  # when it ended (lockwait_summary).
  echo "launch $EPOCHREALTIME" >> "$ROWS/$n.sched"
  trap 'echo "end $EPOCHREALTIME" >> "$ROWS/$n.sched"' EXIT
  for d in $deps; do
    [ -e "${d#*=}" ] && continue
    w0=$EPOCHREALTIME
    while [ ! -e "${d#*=}" ]; do sleep 0.2; done
    echo "lane ${d%%=*} $w0 $EPOCHREALTIME" >> "$ROWS/$n.sched"
  done
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.started"
  # A row holds no compiler slot (its compilers take them), so it starts
  # when it is ready: the summary's compiler-slot wait of a row is nil.
  echo "ready $EPOCHREALTIME" >> "$ROWS/$n.sched"
  echo "start $EPOCHREALTIME" >> "$ROWS/$n.sched"
  t0=$SECONDS
  export ROW_SEQ=$n YAKOGL_CHECK_RUSTC_LOG="$ROWS_ABS/$n.rustc"
  # `env NAME=value... <function>`: env cannot run a shell function, so the
  # assignments are exported in the row's own process first, as cargo_test
  # does with its own (the tier rows' table, which the build of the row's
  # `cargo` reads; cargo below).
  local i=2
  if [ "${1-}" = env ]; then
    while [[ ${!i-} == [A-Za-z_]*=* ]]; do i=$((i + 1)); done
    if [ "$i" -gt 2 ] && [ "$(type -t -- "${!i-}")" = function ]; then
      export "${@:2:i-2}"
      shift $((i - 1))
    fi
  fi
  # a recording run: the row's processes, this shell from here on included,
  # write their trace into a directory of the row's own (the shim starts a
  # file there when ROWTRACE_DIR changes), reduced when the row ends
  if [ -n "$READS_DIR" ]; then
    mkdir -p "$READS_DIR/trace/$n" && export ROWTRACE_DIR="$READS_DIR/trace/$n"
  fi
  if [ -n "$key" ] && row_cached "$n" "$key" "$@"; then
    echo $((SECONDS - t0)) > "$ROWS/$n.time"
    : > "$ROWS/$n.done"
    exit 0
  fi
  if [ -e "$ROWS/$n.verdict" ]; then
    : # row_cached could not make the key: the verdict is written
  elif "$@" > "$ROWS/$n.out" 2>&1 3> "$ROWS/$n.notes"; then
    # clippy exits 0 even with warnings, so the warning count is what decides.
    #
    # Count EVERY `warning:` line and drop only cargo's per-crate summaries
    # ("warning: `yakogl` (lib) generated 3 warnings"). The previous pattern was
    # `^warning: [a-z]`, which silently missed every lint whose message begins
    # with anything else -- and clippy opens most of its messages with the
    # offending expression in backticks. `unnecessary_min_or_max` on
    # select.rs:428 sat on main reporting "ok" because its text starts with a
    # backtick: 2026-09-22, found while chasing something else.
    #
    # A gate that cannot see a whole class of its own tool's output is worse
    # than no gate, because it is believed. Anything but a summary counts.
    warns=$(grep -E '^warning: ' "$ROWS/$n.out" | grep -cvE 'generated [0-9]+ warning')
    if [ "$warns" -gt 0 ]; then echo "warn $warns"; else echo ok; fi > "$ROWS/$n.verdict"
  elif [ -e "$ROWS/$n.gap" ]; then
    echo gap > "$ROWS/$n.verdict"
  else
    echo fail > "$ROWS/$n.verdict"
  fi
  # The row's CPU time: this process's and that of the processes it waited
  # for (row_times; the pool's weights, above).
  times > "$ROWS/$n.cpu"
  # a recording run: the row's label, verdict, process and program
  # (tools/check_reads.py reduce)
  if [ -n "$READS_DIR" ]; then
    local st=()
    read -r -a st < "/proc/$BASHPID/stat"
    { printf '%s\t%s\t%s.%s\t%s' "$(cat "$ROWS/$n.label")" "$(cat "$ROWS/$n.verdict")" "$BASHPID" "${st[21]}" \
        "$READS_DIR/deps/$n"
      printf '\t%s' "$@"; echo; } > "$READS_DIR/rows/$n"
    # its record now, and its trace removed: the trace on disk is the
    # running rows', and a run cut short keeps the records of the rows that
    # ended (reads_reduce, tools/check_reads.py reduce-row). A record that
    # cannot be made fails no row: the row then has none.
    env -u LD_PRELOAD -u ROWTRACE_DIR python3 -I tools/check_reads.py reduce-row "$READS_DIR/trace/$n" \
      "$READS_DIR/rows/$n" "$READS_DIR/rows/$n.json" 2>> "$READS_DIR/reduce.log" ||
      echo "$(cat "$ROWS/$n.label"): reduce-row failed" >> "$READS_DIR/reduce.log"
    env -u LD_PRELOAD -u ROWTRACE_DIR rm -rf "$READS_DIR/trace/$n"
  fi
  over_class "$n"
  [ -n "$key" ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_record "$n"
  [ "$PRUNE" -eq 1 ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_prune "$n"
  [ "$PRUNE" -eq 1 ] && [ "$JOBS" -eq 1 ] && prune_target "$n"
  echo $((SECONDS - t0)) > "$ROWS/$n.time"
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.ended"
  row_times "$n" | tee "$ROWS/$n.times" | sed -n 2p >> "$TIMES"
  [ ! -e "$ROWS/$n.rustc" ] || flock "$COMPILERS" awk -v n="$n" '{ print n "\t" $0 }' "$ROWS/$n.rustc" >> "$COMPILERS"
  : > "$ROWS/$n.done"
)

# over_class <n>: row <n> fails when one of its compilers used more memory
# than its class books (tools/check_rustc_slot.py, CLASSES: the 10th field
# of its line, in MB). Nothing broke, the part of MemAvailable the budget
# keeps back held it, but the bound on the compilers at once rests on the
# classes, so a class that no longer holds its compiler is measured again
# before it can rot (issue #25313). The row's output names each compiler.
over_class() {
  local n=$1 over
  [ -e "$ROWS/$n.rustc" ] || return 0
  over=$(awk -F'\t' 'NF >= 10 && $4 > $10 * 1024 {
      printf "  %s (%s, class %s) peaked at %d MB, above the %d MB its class books\n", $6, $7, $9, $4 / 1024, $10 }' \
    "$ROWS/$n.rustc")
  [ -n "$over" ] || return 0
  { echo "check.sh: a compiler used more memory than its class books; measure the class again (tools/check_rustc_slot.py, CLASSES):"
    printf '%s\n' "$over"; } >> "$ROWS/$n.out"
  [ "$(cat "$ROWS/$n.verdict")" = gap ] || echo fail > "$ROWS/$n.verdict"
}

# row_times <n>: row <n>'s times, two lines: the one report_row prints under
# the row's line, and the row's line of $TIMES.
row_times() {
  local n=$1 f="$ROWS/$1"
  awk -F'\t' -v t0="$GATE_EPOCH0" -v label="$(cat "$f.label")" -v n="$n" \
    -v reached="$(cat "$f.reached")" -v forked="$(cat "$f.forked")" -v started="$(cat "$f.started")" \
    -v ended="$(cat "$f.ended")" -v verdict="$(cat "$f.verdict" 2>/dev/null || echo none)" \
    -v dirs="$(sort -u "$f.sets" 2>/dev/null | paste -sd' ')" '
    # `times`: user and system time, as 1m2.345s, of the row and its children
    function secs(t) { split(t, p, "m"); return p[1] * 60 + p[2] }
    FILENAME ~ /\.cpu$/ { cpu += secs($1) + secs($2); next }
    FILENAME ~ /\.rustc$/ { c++; wait += $2; run += $3; if ($4 > rss) rss = $4; next }
    $1 == "build" { build += $2; next }
    $1 == "tests" { tests += $2; next }
    END {
      line = sprintf("      time  +%.1fs..+%.1fs: waited %.1fs for a place in the pool, %.1fs for earlier rows", \
        started - t0, ended - t0, forked - reached, started - forked)
      if (c) line = line sprintf("; %d compiler(s): %.1f compiler-s compiling, %.1f compiler-s waiting for memory, largest %d MB", \
        c, run, wait, rss / 1024)
      if (build != "" || tests != "") line = line sprintf("; build %.1fs, tests %.1fs", build, tests)
      line = line sprintf("; %.1f CPU s", cpu)
      print line
      printf "%s\t%s\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%s\t%d\t%.1f\t%.1f\t%d\t%.1f\t%.1f\t%s\t%.1f\n", \
        n, label, reached - t0, started - t0, ended - t0, forked - reached, started - forked, ended - started, \
        verdict, c, run, wait, rss / 1024, build, tests, dirs, cpu
    }' $([ ! -e "$f.rustc" ] || echo "$f.rustc") $([ ! -e "$f.phases" ] || echo "$f.phases") \
      $([ ! -e "$f.cpu" ] || echo "$f.cpu") /dev/null
}

# report_row <n>: print row <n>'s notes and verdict, and count it.
report_row() {
  local n=$1 label verdict t out="$ROWS/$1.out"
  label=$(cat "$ROWS/$n.label")
  verdict=$(cat "$ROWS/$n.verdict" 2>/dev/null || echo "none")
  t="[$(cat "$ROWS/$n.time" 2>/dev/null || echo '?')s]"
  cat "$ROWS/$n.notes" 2>/dev/null
  case "$verdict" in
  ok)
    green "ok    $label $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    oks=$((oks + 1))
    ;;
  gap)
    printf '\033[33mgap   %s: an input is missing (a gap is not a pass) %s\033[0m\n' "$label" "$t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    tail -5 "$out"
    gaps=$((gaps + 1))
    rc=1
    ;;
  cached\ *)
    printf '\033[2mskip  %s (passed on main %s)\033[0m\n' "$label" "${verdict#cached }"
    [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "      key $(cat "$ROWS/$n.keyhash") ($ROWS/$n.key)"
    sed 's/^/      /' "$out"
    rows_cached=$((rows_cached + 1))
    ;;
  warn\ *)
    red "FAIL  $label: ${verdict#warn } warning(s) $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    grep -E '^warning: |^ +--> ' "$out" | grep -vE 'generated [0-9]+ warning' | head -40
    rc=1
    fails=$((fails + 1))
    ;;
  *)
    red "FAIL  $label $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    [ "$verdict" = fail ] || echo "(the row's process ended without a verdict: '$verdict')"
    # The whole output is kept: the last 40 lines alone cannot name a failed
    # test when a later binary ran after it (`--no-fail-fast` runs them all,
    # and the integration binaries' passes push the `--lib` failure out of the
    # tail). On 2026-10-11 a red precompiled-shaders row left the log with
    # "1 target failed: --lib" and no test name, and the rerun passed.
    # One directory per run ($$ is this run's pid): a check.sh started from a
    # row (a self-test) numbers its logs from 1 too and must not overwrite
    # this run's.
    fail_log="build/check-fail/$$/$((fails + 1)).log"
    mkdir -p "build/check-fail/$$"
    cp "$out" "$fail_log" 2>/dev/null || : > "$fail_log"
    grep -E '^test .* FAILED$|panicked at|^error(\[E[0-9]+\])?: ' "$out" | head -40
    tail -40 "$out"
    echo "(whole output: $fail_log)"
    rc=1
    fails=$((fails + 1))
    ;;
  esac
}

# Print the complete entries in order, up to the first that is not.
flush_entries() {
  local line_text
  while [ "$shown" -lt "$entries" ] && [ -e "$ROWS/$((shown + 1)).done" ]; do
    shown=$((shown + 1))
    # read, not cat: no process for each of the thousand lines of a plan
    if [ -e "$ROWS/$shown.line" ]; then
      IFS= read -r -d '' line_text < "$ROWS/$shown.line"
      printf '%s' "$line_text"
    else
      report_row "$shown"
    fi
  done
}

# Wait for every row and print the rest. A row whose process ended without
# n.done (killed) is completed here with no verdict, which reports it red.
drain_entries() {
  local i
  wait
  for ((i = shown + 1; i <= entries; i++)); do
    [ -e "$ROWS/$i.done" ] || : > "$ROWS/$i.done"
  done
  flush_entries
}

# Input keys for the rows cargo_test does not cover (docs/ci.md, 3.2).
#
# A row whose every input can be named gets `rowkey <function> [args]` before
# its step. The function prints the row's inputs as text: the files it reads
# (key_tree: their git blob ids, and the content of any changed or added in
# the working tree), the bytes of the programs it runs and of what it builds
# and then reads (a binary, a library), the tool versions and the
# environment. The key is the sha256 of that text, the row's command line
# and the text of every shell function the command names. When an entry for
# the key exists in $TEST_OK_DIR/rows/ (cargo_test's directory, YAKOGL_TEST_OK),
# the row is not run: the log prints `skip  <row> (passed on main <commit>)`
# and the output the row printed on main. Entries are written only when
# YAKOGL_CHECK_RECORD=<commit> is set (the gate's run on main), and only for
# a row that passed. A key that cannot be made is a red row. A row whose
# inputs cannot all be named has no rowkey line and runs every time; its
# comment says why. YAKOGL_CHECK_VERBOSE=1 prints each key, and n.key under
# build/check/tests-<pid>/rows/ holds its text.

# row_key <key spec> <command...>: the key text of a row.
row_key() {
  local spec=$1 w
  shift
  local -a fn
  read -r -a fn <<< "$spec"
  echo "command $*"
  for w in "$@"; do
    [ "$(type -t -- "$w")" = function ] && declare -f -- "$w"
  done
  echo "inputs ${fn[*]}"
  "${fn[@]}"
}

# The definition of a row, for a change of this script (rows_changed_by_script):
# row_def <label> <uses> <key spec> <needs> <command...> prints it. The
# functions are those defined when the row's step runs (a row's process
# cannot call one defined after it); the values are those of that moment.
# The run's own paths (its pid, its jobserver directory) are written as
# <pid> and <js>, so two runs of one script list the same text.
#
# The shell writes each text to one process (ROW_DEFS_FD, row_defs_hash),
# which hashes it and prints the `rowdef` and `machinery` lines. The shell
# side uses builtins only: a few forks per row (a pipe, sed, sort, sha256sum)
# made a listing of about 820 rows take 27 s (now about 7 s), and the
# scope self-test lists a script many times.
declare -A ROW_DEF_FNS=() FN_TOKENS=() FN_LOCALS=()
ROW_DEF_CLOSURE=()
# row_defs_hash <pid>: reads the texts from stdin and prints one line per
# text, in order: `rowdef<TAB><label><TAB><sha256>` for a row,
# `machinery<TAB>fn:<name><TAB><sha256>` for a function of the machinery. A
# text starts at a line `\036row<TAB><js dir><TAB><label>` or
# `\036machinery<TAB><js dir><TAB><name>`. In a row's text, `\036env`
# starts the exported variables (the run's own ones are left out),
# `\036fn<TAB><name>` one function of its closure (hashed in the order of
# their names) and `\036vars` the values of the words those functions name,
# in the order of the words. <js dir> and <pid> are written as <js> and
# <pid>.
row_defs_hash() {
  python3 -I -c '
import hashlib, re, sys
pid = re.compile(r"(^|[^0-9])" + re.escape(sys.argv[1]) + r"([^0-9]|$)")
skip_env = re.compile(r"declare -x (OLDPWD|_|MAKEFLAGS|CARGO_MAKEFLAGS|YAKOGL_CHECK_MEM_BUDGET_MB|YAKOGL_CHECK_ROWS_AT)(=|$)")
out = sys.stdout
def done(t):
    if t is None:
        return
    kind, name, js, head, env, fns, vals = t
    lines = head + [l for l in env if not skip_env.match(l)]
    for f in sorted(fns):
        lines += fns[f]
    lines += vals
    text = "".join(pid.sub(r"\1<pid>\2", l.replace(js, "<js>")) + "\n" for l in lines)
    h = hashlib.sha256(text.encode("utf-8", "surrogateescape")).hexdigest()
    out.write("rowdef\t%s\t%s\n" % (name, h) if kind == "row" else "machinery\tfn:%s\t%s\n" % (name, h))
t = None
cur = None
for line in sys.stdin.buffer.read().decode("utf-8", "surrogateescape").split("\n")[:-1]:
    if line.startswith("\036"):
        w = line[1:].split("\t", 2)
        if w[0] == "row":
            done(t)
            t = ("row", w[2], w[1], [], [], {}, [])
            cur = t[3]
        elif w[0] == "machinery":
            done(t)
            t = ("machinery", w[2], w[1], [], [], {}, [])
            cur = t[3]
        elif w[0] == "env":
            cur = t[4]
        elif w[0] == "fn":
            cur = t[5].setdefault(w[1], [])
        elif w[0] == "vars":
            cur = t[6]
        continue
    cur.append(line)
done(t)
' "$1"
}
if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ]; then
  exec {ROW_DEFS_FD}> >(row_defs_hash "$$")
  ROW_DEFS_PID=$!
fi
# fn_tokens <function>: the words of its body, and the names it declares
# local (kept: a body does not change). Of the words, FN_CALLS keeps those
# that name a function of this script (or one defined when the first body
# is read), FN_VARS those that may name a value of the definition (not a
# local, not volatile). The closure and the text walk these short lists, not
# every word of every body for every row.
declare -A FN_CALLS=() FN_VARS=() SCRIPT_FNS=()
# script_fns: SCRIPT_FNS, the names of the functions defined now (those
# from the environment included) and of those this script defines (some
# only further down); made once
script_fns() {
  [ "${#SCRIPT_FNS[@]}" -eq 0 ] || return 0
  local w
  for w in $(compgen -A function; grep -oE '^[[:space:]]*[A-Za-z_][A-Za-z0-9_]*\(\)' "${BASH_SOURCE[0]}" | tr -d ' \t()'); do
    SCRIPT_FNS[$w]=1
  done
}
fn_tokens() {
  [ -n "${FN_TOKENS[$1]+x}" ] && return
  local w
  script_fns
  FN_TOKENS[$1]=" $(declare -f -- "$1" | grep -oE '[A-Za-z_][A-Za-z0-9_]*' | sort -u | tr '\n' ' ')"
  FN_LOCALS[$1]=" $(declare -f -- "$1" | sed -nE 's/^[[:space:]]*(local|declare)( -[A-Za-z]+)* (.*)$/\3/p' |
    grep -oE '(^| )[A-Za-z_][A-Za-z0-9_]*' | tr -d ' ' | sort -u | tr '\n' ' ') "
  FN_CALLS[$1]=
  FN_VARS[$1]=
  for w in ${FN_TOKENS[$1]}; do
    [ -n "${SCRIPT_FNS[$w]-}" ] && FN_CALLS[$1]+=" $w"
    case "$ROW_DEF_VOLATILE${FN_LOCALS[$1]}" in *" $w "*) ;; *) FN_VARS[$1]+=" $w" ;; esac
  done
}
# row_def_closure <word>...: ROW_DEF_CLOSURE, the functions the words name
# and those their bodies name, to the end; each is noted in ROW_DEF_FNS.
row_def_closure() {
  local -A seen=()
  local f g queue=()
  script_fns
  {
    for f in "$@"; do [ -n "$f" ] && [ -n "${SCRIPT_FNS[$f]-}" ] && [ -z "${seen[$f]-}" ] && declare -F -- "$f" && seen[$f]=1 && queue+=("$f"); done
    while [ "${#queue[@]}" -gt 0 ]; do
      f=${queue[0]}
      queue=("${queue[@]:1}")
      fn_tokens "$f"
      for g in ${FN_CALLS[$f]}; do
        [ -z "${seen[$g]-}" ] && declare -F -- "$g" && seen[$g]=1 && queue+=("$g")
      done
    done
  } > /dev/null
  ROW_DEF_CLOSURE=()
  for f in "${!seen[@]}"; do ROW_DEF_CLOSURE+=("$f"); ROW_DEF_FNS[$f]=1; done
}
# closure_vars: each word that a function of the closure names as a value
# (FN_VARS), once and sorted: CLOSURE_VARS[" <the closure's names>"] (a
# space first: an empty closure is a key too) holds those that name no
# function of the script, CLOSURE_FN_VARS[...] the others (a value only
# while no such function is defined).
declare -A CLOSURE_VARS=() CLOSURE_FN_VARS=()
closure_vars() {
  local -A seen=()
  local f v vars=() fn_vars=()
  for f in "${ROW_DEF_CLOSURE[@]}"; do
    for v in ${FN_VARS[$f]}; do
      [ -z "${seen[$v]-}" ] || continue
      seen[$v]=1
      if [ -n "${SCRIPT_FNS[$v]-}" ]; then fn_vars+=("$v"); else vars+=("$v"); fi
    done
  done
  CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]=
  CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]=
  [ "${#vars[@]}" -eq 0 ] || CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]=$(printf '%s\n' "${vars[@]}" | LC_ALL=C sort | tr '\n' ' ')
  [ "${#fn_vars[@]}" -eq 0 ] || CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]=$(printf '%s\n' "${fn_vars[@]}" | LC_ALL=C sort | tr '\n' ' ')
}
# The variables the gate changes as it plans, its start time (gate_t0, a
# second more or less as the host is busy), those of the host's free memory
# at the start (the compilers' budget), the set-up's loop over old jobserver
# directories, and bash's own: never part of a definition, and neither is a
# name the function declares local.
ROW_DEF_VOLATILE=" SLOTS budget avail per d b d_pid gate_t0 ROW_DEFS_FD ROW_DEFS_PID entries shown oks fails gaps skips rows_cached clippy_left_n only_left_n rc ROW_SCOPES ROW_TESTS ROW_USES ROW_KEY ROW_NEEDS ROW_NEEDS_HOW ROW_WEIGHT POOL_W LANE_W LANE_R LANE_SKIPPED LANE_SEEN LANE_SKIPPED_ONLY LANE_PULL ONLY_PULLER_LEFT ROW_DEF_FNS ROW_DEF_CLOSURE FN_TOKENS ROW_DEPS BASH BASHOPTS BASHPID BASH_ARGC BASH_ARGV BASH_COMMAND BASH_LINENO BASH_SOURCE BASH_SUBSHELL EPOCHREALTIME EPOCHSECONDS FUNCNAME LINENO PIPESTATUS RANDOM SRANDOM SECONDS _ "
# row_def <label> <uses> <key spec> <needs> <command...>: the text, with
# ROW_DEF_CLOSURE made for this row, to row_defs_hash.
row_def() {
  local label=$1 uses=$2 key=$3 needs=$4 f v
  shift 4
  {
    printf '\036row\t%s\t%s\n' "${JS_DIR-/nonexistent-js}" "$label"
    echo "label $label"
    printf 'command'; printf ' %q' "$@"; echo
    echo "scope $ROW_SCOPES"
    echo "tests $ROW_TESTS"
    echo "uses $uses"
    echo "rowkey $key"
    echo "needs $needs"
    printf '\036env\n'
    export -p
    for f in "${ROW_DEF_CLOSURE[@]}"; do
      printf '\036fn\t%s\n' "$f"
      declare -f -- "$f"
    done
    [ -n "${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]+x}" ] || closure_vars
    printf '\036vars\n'
    # one call for the words (a word that is no variable prints nothing; no
    # word, no call: `declare -p` alone prints every variable)
    # shellcheck disable=SC2086  # the names are words
    [ -z "${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]}" ] || declare -p -- ${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]}
    for v in ${CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]}; do
      declare -F -- "$v" > /dev/null || declare -p -- "$v"
    done
  } >&"$ROW_DEFS_FD" 2>/dev/null
}
# row_defs_end: the machinery, one line per part: `setup` (the set-up's
# statements outside its functions), `shell` (the statements below the
# rows line that change the shell itself) and `fn:<name>` for each function
# no row's closure holds. The commit the rows are listed at (YAKOGL_CHECK_ROWS_AT) is not
# part of a row's environment: the two scripts compared differ in it.
row_defs_end() {
  local f src=${BASH_SOURCE[0]} line st
  line=$(grep -n '^# ==== the rows ====$' "$src" | cut -d: -f1)
  [ "$(printf '%s\n' "$line" | grep -c .)" = 1 ] || { echo "row_defs_end: no single rows line in $src" >&2; exit 1; }
  st=$(head -n "$line" "$src" | setup_statements) || exit 1
  printf 'machinery\tsetup\t%s\n' "$(printf '%s\n' "$st" | sha256sum | cut -c1-64)"
  printf 'machinery\tshell\t%s\n' "$(tail -n +"$line" "$src" | grep -E '^(cd|exec|trap|umask|ulimit|set|shopt|source|\.) ' | sha256sum | cut -c1-64)"
  for f in $(compgen -A function | sort); do
    [ -n "${ROW_DEF_FNS[$f]-}" ] && continue
    printf '\036machinery\t%s\t%s\n' "${JS_DIR-/nonexistent-js}" "$f"
    declare -f -- "$f"
  done >&"$ROW_DEFS_FD"
  exec {ROW_DEFS_FD}>&-
  wait "$ROW_DEFS_PID"
  exit
}
# setup_statements: stdin without its functions, its comment lines and its
# blank lines (kept when it holds a here-document, whose lines are data). A function starts at a
# line `name() {` or `name() (` in column 0 and ends at the next line that is
# `}` or `)` alone (or on its own line, a one-line function); a function whose end is not found, or a function line
# inside another, fails it (and so selects every row).
setup_statements() {
  local text
  text=$(awk '
    !inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({].*[})]$/ { next }
    !inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({]/ { inf = 1; next }
    inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({]/ { bad = 1 }
    inf && /^[})]$/ { inf = 0; next }
    !inf { print }
    END { if (inf || bad) { print "setup_statements: a function without its end" > "/dev/stderr"; exit 1 } }') || return 1
  if grep -qE '(^|[^<])<<-?[^<]' <<<"$text"; then
    printf '%s\n' "$text"
  else
    printf '%s\n' "$text" | grep -vE '^[[:space:]]*(#|$)'
  fi
}

# row_cached <n> <key spec> <command...>: 0 when the row passed on main with
# this key (its recorded log becomes n.out, the verdict `cached <commit>`).
# A key that cannot be made leaves the verdict `fail` and the reason in n.out.
row_cached() {
  local n=$1 spec=$2 h entry
  shift 2
  if ! row_key "$spec" "$@" > "$ROWS/$n.key" 2> "$ROWS/$n.key.err"; then
    { echo "check.sh: the row's input key could not be made ($spec):"; cat "$ROWS/$n.key.err"; } > "$ROWS/$n.out"
    echo fail > "$ROWS/$n.verdict"
    return 1
  fi
  h=$(sha256sum < "$ROWS/$n.key" | cut -c1-64)
  echo "$h" > "$ROWS/$n.keyhash"
  entry="$TEST_OK_DIR/rows/$h"
  [ -s "$entry" ] && [ -f "$entry.log" ] || return 1
  cp "$entry.log" "$ROWS/$n.out" || return 1
  echo "cached $(head -1 "$entry")" > "$ROWS/$n.verdict"
}

# row_record <n>: a row that passed is recorded under its key, when this is
# a run on main (YAKOGL_CHECK_RECORD=<commit>).
row_record() {
  local n=$1 h d="$TEST_OK_DIR/rows"
  [ -n "${YAKOGL_CHECK_RECORD-}" ] && [ -s "$ROWS/$n.keyhash" ] || return 0
  h=$(cat "$ROWS/$n.keyhash")
  mkdir -p "$d" &&
    cp "$ROWS/$n.out" "$d/$h.log.tmp.$BASHPID" && mv "$d/$h.log.tmp.$BASHPID" "$d/$h.log" &&
    echo "$YAKOGL_CHECK_RECORD" > "$d/$h.tmp.$BASHPID" && mv "$d/$h.tmp.$BASHPID" "$d/$h"
}

# tree_listing <pathspec>...: the tracked files under the pathspecs as git
# has them (mode, blob id, path), then each file changed or added (and not
# ignored) in the working tree, by its content, or `deleted`.
tree_listing() {
  local p changed
  git ls-files -s -- "$@" || return 1
  changed=$(git ls-files -m -- "$@" && git ls-files -o --exclude-standard -- "$@") || return 1
  printf '%s\n' "$changed" | sort -u | while IFS= read -r p; do
    [ -n "$p" ] || continue
    if [ -f "$p" ]; then echo "worktree $(git hash-object -- "$p") $p"; else echo "worktree deleted $p"; fi
  done
}
# key_tree <pathspec>...: one line for the files under the pathspecs. The
# listing is made first, so a git that fails is a key not made, never the
# hash of half a listing.
key_tree() {
  local l
  l=$(tree_listing "$@") || return 1
  echo "tree $* $(printf '%s\n' "$l" | sha256sum | cut -c1-64)"
}
# key_file <path>: a file outside git (a generated table), by content.
key_file() {
  if [ -f "$1" ]; then echo "file $1 $(sha256sum < "$1" | cut -c1-64)"; else echo "file $1 absent"; fi
}
# key_table <path>: a precompiled table by content, the commit in its mark
# masked. yakogl-precompile writes `commit=<hex>[+dirty]` into the table's
# header and its SHC_PRECOMPILED_TOOLCHAIN strings, so the bytes change with
# every commit; the rows that read the tables count symbol names in the
# archives (14mesa_reference, SHC_BLOB_TABLE, ...), which the mark's text
# cannot hold. Without the mask the key could never match across commits.
key_table() {
  if [ -f "$1" ]; then
    echo "table $1 $(sed -E 's/commit=[0-9a-f]+(\+dirty)?/commit=<mark>/g' "$1" | sha256sum | cut -c1-64)"
  else
    echo "table $1 absent"
  fi
}
# key_exe <what> <path>: a program a row runs or a library it reads, by its
# bytes. A path that is not a file is an error: the key is not made.
key_exe() {
  [ -f "$2" ] || { echo "$1: $2 is not a file" >&2; return 1; }
  echo "$1 $(sha256sum < "$2" | cut -c1-64)"
}
# key_program <what> <path>: a program by its bytes and those of every shared
# library it loads (ldd): glslangValidator is a small front end to
# libglslang.so, and pco_shc loads libSPIRV-Tools.so, so a library upgrade
# changes what they make while the program's own bytes stay.
key_program() {
  local lib
  key_exe "$1" "$2" || return 1
  ldd "$2" 2>/dev/null | sed -nE 's/.*=> (\/[^ ]+) .*/\1/p' | sort -u | while read -r lib; do
    key_exe "  library" "$lib" | sed "s|^  library|  library $lib|"
  done
}
# The Rust and C toolchains and what configures them: rustc and cargo,
# the host C compiler and clang (build.rs compiles C), nm (the artefact rows
# read archives with it), every cargo configuration file cargo reads from
# here (rustc-wrapper, [env]), and the variables cargo, rustc and the cc
# crate read.
key_toolchain() {
  local d f
  rustc -vV || return 1
  cargo -V || return 1
  echo "cc: $(cc --version 2>/dev/null | head -1)"
  echo "clang: $(clang --version 2>/dev/null | head -1)"
  echo "nm: $(nm --version 2>/dev/null | head -1)"
  d=$PWD
  while :; do
    for f in "$d/.cargo/config" "$d/.cargo/config.toml"; do [ -f "$f" ] && key_file "$f"; done
    [ "$d" = / ] && break
    d=$(dirname "$d")
  done
  for f in "${CARGO_HOME:-$HOME/.cargo}/config" "${CARGO_HOME:-$HOME/.cargo}/config.toml"; do
    [ -f "$f" ] && key_file "$f"
  done
  env | grep -E '^(RUSTFLAGS|RUSTDOCFLAGS|RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|RUSTUP_TOOLCHAIN|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_[A-Z_]+|CARGO_PROFILE_[A-Z0-9_]+|CARGO_TARGET_[A-Z0-9_]+_(LINKER|RUSTFLAGS|RUNNER)|CC|CC_[A-Za-z0-9_-]+|CFLAGS|CFLAGS_[A-Za-z0-9_-]+|TARGET_CC|TARGET_CFLAGS|HOST_CC|HOST_CFLAGS|AR|AR_[A-Za-z0-9_-]+|CROSS_COMPILE)=' |
    # the compiler slots' wrapper stands for the caller's wrapper, or none
    sed "\#^RUSTC_WRAPPER=$PWD/tools/check_rustc_slot.py\$#{s##RUSTC_WRAPPER=${YAKOGL_CHECK_INNER_WRAPPER-}#;/^RUSTC_WRAPPER=\$/d}" | sort
}
# The Python interpreter and what changes what it imports.
key_python() {
  echo "python: $(python3 -VV 2>&1)"
  env | grep -E '^(PYTHONPATH|PYTHONHOME|PYTHONSAFEPATH)=' | sort
}
# key_python_row <pathspec>...: a Python check that reads only the files
# named (measured with strace for each row that uses it).
key_python_row() {
  key_python && key_tree "$@"
}

# key_host_cc_row <pathspec>...: a host C check: the compiler and the files.
key_host_cc_row() {
  echo "cc: $(${CC:-cc} --version 2>/dev/null | head -1)"
  key_tree "$@"
}
# key_perf_page_row <pathspec>...: the glmark2 PERF page row: the toolchain
# (cc packs, cargo builds yakogl-tools), the named files and the tool's crate.
key_perf_page_row() {
  key_toolchain && key_tree "$@" tools/yakogl-tools Cargo.toml Cargo.lock
}

# The target directories: one per build that rows can share.
#
# cargo lets one build at a time use a target directory (its lock on the
# directory, "Blocking waiting for file lock on artifact directory"), so
# while every row used the one CARGO_TARGET_DIR, one row compiled and the
# others waited, whatever the cores (issue #25313). Builds of different
# feature sets share almost nothing: each unit's hash holds its features,
# profile and target, so each set already had units of its own and only
# the lock was shared. So every `cargo` that check.sh runs builds in
# $GATE_TARGET/set/<build>, where <build> names what decides cargo's units:
#
#   the command's kind      build (build, run, rustc), check, clippy, test
#                           (test, nextest), bench: their units differ
#   the profile             --release, --profile, or the kind's default
#   the features            --features (sorted), --no-default-features,
#                           --all-features
#   the packages            -p
#   the target              --target, and a +toolchain
#   the environment         the variables that change what is built
#                           (build_env_names), when a row set one that
#                           check.sh did not start with
#
# The name is readable, with a hash of all of it after. Rows of one build
# share its directory and its units (each feature set's test rows; a
# single-target row after its set's whole-suite row finds its binary
# built); rows of different builds never wait for each other. A cargo with
# no feature, profile, target or toolchain of its own (`cargo build -p
# yakogl-tools`, `cargo metadata`, `cargo fmt`), one given --target-dir,
# and any cargo a row's script runs (not check.sh's function) use
# $GATE_TARGET itself, as before. The directories are under $GATE_TARGET, so
# the CI's build cache step and the rows that check a path is "in the target
# directory" (dep_info_within) see them; disk use stays about the same,
# because the units were per build before too (measured in issue #25313).
#
# The paths a row reads from a target directory follow: a row that reads
# another row's output names the build that made it (cargo_target, the api
# coverage rows), and a `uses` lane of a path under a target directory
# (precompile-bin, capi-debug, release) still orders its rows.
GATE_TARGET=$(realpath -m -s "${CARGO_TARGET_DIR:-target}")
GATE_TARGET_ENV=${CARGO_TARGET_DIR-}
# The variables that change what cargo builds: cargo's own (the flags, the
# profiles' and targets' settings, incremental) and the cc crate's (a build
# script's C compiler and flags), and every variable a build script of the
# workspace reads (rerun-if-env-changed) or the code compiles in (env!,
# option_env!), found in the source as tools/check_scope_selftest.sh checks.
# git grep looks for the two fixed strings every match holds and grep -oE
# takes the names from those lines: git grep -E with this pattern spent
# 0.7-1.9 s and 5-6 CPU seconds over the tree at each start of this script,
# the fixed strings about 0.1 s, and the names are the same, in order.
build_env_names() {
  {
    printf '%s\n' RUSTFLAGS RUSTDOCFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_ENCODED_RUSTDOCFLAGS RUSTC \
      CARGO_INCREMENTAL CC CFLAGS CXX CXXFLAGS AR TARGET_CC TARGET_CFLAGS HOST_CC HOST_CFLAGS CROSS_COMPILE
    compgen -e | grep -E '^(CARGO_PROFILE_|CARGO_BUILD_|CARGO_TARGET_[A-Z0-9_]+_(RUSTFLAGS|LINKER)$|CC_|CFLAGS_|CXX_|CXXFLAGS_|AR_)'
    git grep -hF -e 'rerun-if-env-changed=' -e 'env!("' -- '*.rs' ':!third_party' |
      grep -oE 'rerun-if-env-changed=[A-Za-z0-9_]+|\b(option_)?env!\("[A-Za-z0-9_]+"' |
      sed -E 's/.*[=("]([A-Za-z0-9_]+)"?$/\1/' | grep -v '^CARGO_'
  } | sort -u
}
BUILD_ENV_NAMES=$(build_env_names)
build_env_text() {
  local v
  for v in $BUILD_ENV_NAMES; do [ -z "${!v+x}" ] || printf '%s=%s\n' "$v" "${!v}"; done
}
BUILD_ENV0=$(build_env_text)
# cargo_build <cargo arguments>: the name of the build's directory under
# $GATE_TARGET/set, or nothing for $GATE_TARGET itself.
cargo_build() {
  local a prev='' sub='' tc='' prof='' nd='' af='' tgt='' f env key slug class
  local -a feats=() pkgs=()
  for a in "$@"; do
    if [ -n "$prev" ]; then
      case "$prev" in
      f) feats+=(${a//,/ }) ;;
      p) pkgs+=("$a") ;;
      t) tgt=$a ;;
      P) prof=$a ;;
      esac
      prev=
      continue
    fi
    case "$a" in
    --) break ;;
    --target-dir | --target-dir=*) return 0 ;;
    +?*) [ -n "$sub" ] || tc=${a#+} ;;
    --features | -F) prev=f ;;
    --features=*) a=${a#*=} && feats+=(${a//,/ }) ;;
    -F?*) a=${a#-F} && feats+=(${a//,/ }) ;;
    --no-default-features) nd=1 ;;
    --all-features) af=1 ;;
    -p | --package) prev=p ;;
    --package=*) pkgs+=("${a#*=}") ;;
    -p?*) pkgs+=("${a#-p}") ;;
    --target) prev=t ;;
    --target=*) tgt=${a#*=} ;;
    --profile) prev=P ;;
    --profile=*) prof=${a#*=} ;;
    --release | -r) prof=release ;;
    # options that take a value, so the value is not read as the command
    --manifest-path | --message-format | --color | --config | -j | --jobs | -Z | --bin | --test | --example | \
      --bench | -E | --filterset | --test-threads | --exclude | --lockfile-path | --cargo-profile) prev=skip ;;
    -*) ;;
    *) [ -n "$sub" ] || sub=$a ;;
    esac
  done
  case "$sub" in
  build | b | run | r | rustc) class=build ;;
  check | c | fix) class=check ;;
  clippy) class=clippy ;;
  test | t | nextest) class=test ;;
  bench) class=bench ;;
  *) return 0 ;;
  esac
  env=$(build_env_text)
  [ "$env" != "$BUILD_ENV0" ] || env=
  [ "${#feats[@]}" -gt 0 ] || [ -n "$nd$af$tgt$prof$tc$env" ] || return 0
  if [ -z "$prof" ]; then
    case "$class" in test) prof=test ;; bench) prof=bench ;; *) prof=dev ;; esac
  fi
  f=$(printf '%s\n' ${feats[@]+"${feats[@]}"} | grep . | sort -u | paste -sd+)
  slug="$class-$prof"
  [ -z "$f" ] || slug="$slug-$f"
  [ -z "$nd" ] || slug="$slug-nodefault"
  [ -z "$af" ] || slug="$slug-allfeatures"
  [ "${#pkgs[@]}" -eq 0 ] || slug="$slug-p$(printf '%s\n' "${pkgs[@]}" | sort -u | paste -sd+)"
  [ -z "$tgt" ] || slug="$slug-$tgt"
  [ -z "$tc" ] || slug="$slug-$tc"
  [ -z "$env" ] || slug="$slug-env"
  key="$slug
$env"
  printf '%s-%s\n' "$(printf '%s' "$slug" | tr -c 'A-Za-z0-9._+=-' _ | cut -c1-120)" "$(printf '%s' "$key" | sha256sum | cut -c1-8)"
}
# cargo_target <cargo arguments>: the target directory that cargo with those
# arguments builds in (for a row that reads what another row built).
cargo_target() {
  local b
  b=$(cargo_build "$@")
  if [ -n "$b" ]; then echo "$GATE_TARGET/set/$b"; else echo "$GATE_TARGET"; fi
}
# cargo: every cargo check.sh itself runs, in its build's target directory.
# A caller that set a CARGO_TARGET_DIR of its own keeps it. The directory is
# noted in the row's file (n.sets), which build/check-times lists.
cargo() {
  local b
  if [ "${CARGO_TARGET_DIR-}" != "$GATE_TARGET_ENV" ]; then command cargo "$@"; return; fi
  b=$(cargo_build "$@")
  [ -z "${ROW_SEQ-}" ] || echo "${b:-.}" >> "$ROWS_ABS/$ROW_SEQ.sets"
  if [ -n "$b" ]; then
    CARGO_TARGET_DIR="$GATE_TARGET/set/$b" command cargo "$@"
  else
    command cargo "$@"
  fi
}

# A test row: cargo_test <cargo test arguments> [-- <harness arguments>]
#
# `cargo test` runs a row's test binaries one after another, so a row took
# the sum of its binaries' times on one core (docs/ci.md, section 1: 405 s
# for 53 binaries, the slowest 78 s). cargo_test builds the binaries
# (`--no-run`), then runs them itself, YAKOGL_CHECK_TEST_JOBS at a time
# (default: every core). Each binary's harness still runs its own tests in
# parallel. Every binary runs, whatever the others do (cargo's
# --no-fail-fast). Each binary's output goes to its own file under
# build/check/tests-<pid>/logs/; the row prints all of them in cargo's order, so a
# row that greps the output reads what `cargo test` printed. A failing
# binary is named at the end with its log.
#
# A binary that already passed on main is not run again. Its key is the
# sha256 of its bytes, the arguments it gets, its directory, the
# environment (test_env_key) and the tracked files the tests read at run
# time (test_tree_key). An entry for the key in YAKOGL_TEST_OK holds the
# main commit that recorded it and the binary's log, which the row prints
# instead. Entries are written only when YAKOGL_CHECK_RECORD=<commit> is
# set: the gate's run on main sets it, a pull request's run never does.
# A row prints `skip   <binary> (passed on main <commit>)` for each binary
# it did not run, outside the row's captured output, so the log says it.
#
# Leading `env NAME=value...` arguments are exported first (the tier rows'
# table), because `env` cannot run a shell function.
exec 3>&1
TEST_OK_DIR=$(realpath -m "${YAKOGL_TEST_OK:-${CARGO_TARGET_DIR:-target}/../test-ok}")
TEST_JOBS=${YAKOGL_CHECK_TEST_JOBS:-$(nproc)}
# cargo-nextest when the host has it (YAKOGL_CHECK_NEXTEST=0 turns it off):
# it runs each test as its own process across all binaries of the row, so
# a binary's tests spread over the cores too. Without it, the binaries run
# concurrently as below. A row that reads libtest's output (`--libtest`) or
# passes harness arguments always runs the binaries itself. The runner is
# part of the cache key: a pass under one runner says nothing about the
# other (nextest runs every test in a fresh process, libtest shares one).
NEXTEST_VERSION=
[ "${YAKOGL_CHECK_NEXTEST-}" = 0 ] || NEXTEST_VERSION=$(cargo nextest --version 2>/dev/null | head -1)
TEST_STATE=$TEST_RUN/state
mkdir -p "$TEST_STATE"
: > "$TEST_STATE/counts"

# The environment a test binary runs in, as text: the toolchain, the host C
# compiler (tests/v3d_glmark2_mem.rs compiles C at run time), every line of
# `tools/cts/deps-env.sh --check` with the sha256 of the line's marker when
# it is a file (pco_shc, glslangValidator, the firmware header: a rebuilt
# tool at the same path is a new key), YAKOGL_TEST_ENV_EXTRA, and the value
# of every environment variable a test reads by name (test_env_names).
# Made once per run; rows that run at once may each make it, the same
# text, each through a temporary file of its own.
test_env_names() {
  grep -rhoE --include='*.rs' '(env::var(_os)?|env_set)\("[A-Za-z0-9_]+"\)' src tests tools driver |
    sed -E 's/.*\("([A-Za-z0-9_]+)"\)$/\1/' | sort -u
}
test_env_key() {
  local f="$TEST_STATE/env-key" st name marker v tmp
  if [ ! -s "$f" ]; then
    tmp="$f.tmp.$BASHPID"
    {
      rustc -vV
      echo "cc: $(cc --version 2>/dev/null | head -1)"
      tools/cts/deps-env.sh --check 2>&1 | while read -r st name marker; do
        if [ -f "${marker-}" ]; then
          echo "$st $name $marker sha256=$(sha256sum < "$marker" | cut -c1-64)"
        else
          echo "$st $name ${marker-}"
        fi
      done
      echo "extra: ${YAKOGL_TEST_ENV_EXTRA-}"
      for v in $(test_env_names); do
        if [ -n "${!v+x}" ]; then echo "env $v=${!v}"; fi
      done
    } > "$tmp" || return 1
    mv "$tmp" "$f" || return 1
  fi
  sha256sum < "$f" | cut -c1-64
}

# The files the test binaries read at run time. A binary's bytes already
# hold what it was compiled from (include_str!, #[path]); these are what the
# tests open while they run. Derived from the code (every fs::read,
# read_dir, File::open, Command and path literal in the test code of the
# workspace) and measured: every test binary of every test row of this
# script (580 binaries, 2026-10-12) run under strace opened, inside the
# checkout, these paths and its own scratch under build/test-tmp, and
# nothing else. The tree key row (tree_key_scan below) fails when a path
# literal in test code names a file outside them.
TEST_TREE_PATHS=(
  tools/shaders                                  # the corpus tests and the source lists
  tests/fixtures tests/reference                 # pinned results; the triangle check's tables
  tools/cts/testdata tools/cts/wedge_probe       # tests/temps_survey.rs, usc_survey.rs
  tools/cts/gles2-mustpass.txt tools/cts/gles3-mustpass.txt  # tests/es3_shaderc_infolog.rs reads the GLES3 list
  tools/testdata/record-decode.txt
  driver/tools/pvrlab/gl_test.c                  # yakogl-tools msaarec: the record layout's constants
  driver/zephyr/lib/board/imx8mp/gc_result.h     # yakogl-tools record (these three)
  driver/zephyr/lib/board/include/yakogl_record.h driver/rust/include/yakogl_drivers.h
  driver/rust/tests/gm-record                    # the GM_PAGE page session: yakogl-drivers board, yakogl-tools record
  tools/v3d/tri-shaders     # the V3D chain tests (library)
  driver/src/v3d src/osal third_party/mesa-26.2.1 # tests/v3d_glmark2_mem.rs compiles C with cc
  tools/mali                                     # src/mali/genxml/mesa_tests.rs: gen_pack_rs.py, pack_ref.c
  src/gl/state.rs                                # tests/v3d71_limits.rs reads the GL core's limits
  # tests/v3d71_verify_corpus.rs runs glsl2v3d.py when V3D_SHC is set; the
  # script imports the two Vivante modules and reads gen_gl_test_shaders.py
  tools/v3d/glsl2v3d.py tools/vivante/glsl2vivante.py tools/vivante/es100.py
  driver/tools/pvrlab/gen_gl_test_shaders.py
  # tests/v3d71_mesa_corpus.rs reads the table, and runs the script that
  # remakes it when V3D_SHC is set
  tools/v3d/es100_counts_71.tsv tools/v3d/es100_ref71.sh
  tools/pco_shc/usc_blobs.txt                    # tests/pvr_ld_encode.rs: the programs' words
  # the V3D 7.1 tests (tests/v3d71_*.rs) compare with the Pi 5's dumps and
  # the shader lists, and read the documents and sources they cite
  tools/v3d/pi5 tools/v3d/gltest-shaders71
  driver/docs/rpi5-v3d71-facts.md docs/notes/pre-study-rpi5.md
  src/v3d/zskeep71.rs src/v3d/backend.rs src/v3d/ffi.rs src/shaderc/online/v3d/select.rs
)
# tree_key_scan: the row that checks the list above against the test code
# (tools/check_tree_key_scan.py over TREE_KEY_SCAN_DIRS).
TREE_KEY_ROW="tools   tree key: every path a test names is under TEST_TREE_PATHS"
tree_key_scan() {
  python3 -I tools/check_tree_key_scan.py --keyed "${TEST_TREE_PATHS[@]}" --scan "${TREE_KEY_SCAN_DIRS[@]}"
}
# The hash of those files (their blob ids; a file changed or added in the
# working tree by its content). Outside git, the glmark2 corpus
# tests/glmark2_corpus.rs reads when an earlier glmark2 row generated it
# (build/glmark2-host/shaders), by content. Left out: the commit and
# `git status`, which yakogl-precompile's tests ask git for; they become the
# mark in a generated table's header, and no test compares a mark with
# anything but another table made from the same tree.
test_tree_key() {
  local f="$TEST_STATE/tree-key" tmp g=build/glmark2-host/shaders
  if [ ! -s "$f" ]; then
    tmp="$f.tmp.$BASHPID"
    {
      tree_listing "${TEST_TREE_PATHS[@]}" || return 1
      if [ -d "$g" ]; then
        find "$g" -type f -print0 | sort -z | xargs -0 -r sha256sum || return 1
      fi
    } > "$tmp.list" || return 1
    sha256sum < "$tmp.list" | cut -c1-64 > "$tmp" && rm -f "$tmp.list" || return 1
    mv "$tmp" "$f" || return 1
  fi
  cat "$f"
}

# The targets of tests/ a whole-suite row builds: those that hold code in
# the row's feature set (docs/ci.md, section 6).
#
# A file of tests/ is a crate of its own, and most open with a crate-level
# `#![cfg(all(feature = "gpu-v3d", ...))]`. Where that is false the crate is
# empty: no item is compiled, the binary holds no test, and running it proves
# nothing. A row that names no target (`cargo test --features F`, or
# `--tests`) still built, linked, hashed and ran one such binary per file:
# on 2026-11-27, 6,361 of the 8,703 test binaries of the nine CONFIGS rows
# and 518 of the 967 of the V3D row. tools/check_live_tests.py reads each
# file's head and names the targets whose cfg is false whatever the host
# (it can only err towards building one); the row then names the others
# (`--lib --test a --test b ...`, or the `--test`s in place of `--tests`).
# A row that names a package, a target or `--all-features` is left as it is,
# and so is every row when the tool cannot tell.
#
# YAKOGL_CHECK_EMPTY_TARGETS=prove (the gate's run on main, gate.yml) builds
# and runs every target as before and requires of each one the tool calls
# empty that it ran no test (cargo_test, below): the proof of the tool on
# the real tree, once a day, so a wrong reading leaves a test unrun on pull
# requests for a day at most and never silently.
#
# Reads and rewrites cargo_test's cargo_args; sets its empty_targets.
EMPTY_TARGETS_MODE=${YAKOGL_CHECK_EMPTY_TARGETS:-skip}
live_test_targets() {
  local a prev="" features="" whole=all split t n=0
  local -a kept=() default=()
  empty_targets=
  for a in "${cargo_args[@]}"; do
    if [ "$prev" = features ]; then
      features="$features,$a"
      prev=
      kept+=("$a")
      continue
    fi
    case "$a" in
    --features | -F) prev=features ;;
    --no-default-features) default=(--no-default-features) ;;
    --tests)
      whole=tests
      continue
      ;;
    -p | --package | --workspace | --all | --exclude | --manifest-path | --all-features | --features=* | -F?* | \
      --lib | --bins | --bin | --bin=* | --test | --test=* | --examples | --example | --example=* | \
      --benches | --bench | --bench=* | --all-targets | --doc) return 0 ;;
    esac
    kept+=("$a")
  done
  split=$(python3 -I tools/check_live_tests.py --split "${default[@]+"${default[@]}"}" "${features#,}" 2>/dev/null) || return 0
  empty_targets=$(printf '%s\n' "$split" | sed -n 's/^empty //p' | tr '\n' ' ')
  [ -n "$empty_targets" ] || return 0
  if [ "$EMPTY_TARGETS_MODE" = prove ]; then
    echo "       every target is built; $(wc -w <<< "$empty_targets") must run no test (tools/check_live_tests.py, YAKOGL_CHECK_EMPTY_TARGETS=prove)" >&3
    return 0
  fi
  [ "$whole" = all ] && kept+=(--lib)
  for t in $(printf '%s\n' "$split" | sed -n 's/^live //p'); do
    kept+=(--test "$t")
    n=$((n + 1))
  done
  # `--tests` with no target left has no spelling: the row stays as it was
  if [ "$whole" = tests ] && [ "$n" -eq 0 ]; then return 0; fi
  echo "       $n target(s) of tests/ built; $(wc -w <<< "$empty_targets") hold no code in ${features#,} (tools/check_live_tests.py)" >&3
  empty_targets=
  cargo_args=("${kept[@]}")
}

# untraced <command...>: in a recording run, the command's programs run
# without the trace (cargo_test's cache keys); else the command as it is.
untraced() {
  if [ -n "$READS_DIR" ]; then (unset LD_PRELOAD; "$@"); else "$@"; fi
}

# row_phase <build|tests> <start>: the seconds since <start> go to the row's
# times (row_times).
row_phase() {
  [ -z "${ROW_SEQ-}" ] ||
    awk -v a="$2" -v b="${EPOCHREALTIME/,/.}" -v w="$1" 'BEGIN { printf "%s\t%.3f\n", w, b - a }' >> "$ROWS_ABS/$ROW_SEQ.phases"
}
cargo_test() {
  local cargo_args=() filter=() harness=() a after_dd=0 value=0 libtest_only=0
  if [ "${1-}" = --libtest ]; then libtest_only=1; shift; fi
  if [ "${1-}" = env ]; then
    shift
    while [ $# -gt 0 ] && [[ $1 == [A-Za-z_]*=* ]]; do export "${1?}"; shift; done
  fi
  while [ $# -gt 0 ]; do
    a=$1
    shift
    if [ "$after_dd" -eq 1 ]; then harness+=("$a"); continue; fi
    if [ "$value" -eq 1 ]; then cargo_args+=("$a"); value=0; continue; fi
    case "$a" in
    --) after_dd=1 ;;
    # every binary runs below, whatever the others do
    --no-fail-fast) ;;
    --features | -F | -p | --package | --test | --bin | --example | --bench | --profile | --target | \
      -j | --jobs | --manifest-path | --exclude | --color | --config | -Z) cargo_args+=("$a"); value=1 ;;
    -*) cargo_args+=("$a") ;;
    # the test name filter cargo passes to every binary
    *) filter+=("$a") ;;
    esac
  done
  local empty_targets=
  live_test_targets
  local runner=libtest
  [ "$libtest_only" -eq 0 ] && [ "${#harness[@]}" -eq 0 ] && [ -n "$NEXTEST_VERSION" ] && runner=nextest
  # The logs are under the row's number (ROW_SEQ, set by run_row), so rows
  # that run at once never share a directory; a second cargo_test in one row
  # takes the next free suffix.
  local row=${ROW_SEQ:-0} k=1
  while [ -e "$TEST_RUN/logs/$row" ]; do k=$((k + 1)); row=${ROW_SEQ:-0}.$k; done
  local logs="$TEST_RUN/logs/$row" alogs="$PWD/$TEST_RUN/logs/$row"
  mkdir -p "$logs" || return 1
  local listing t_build=${EPOCHREALTIME/,/.}
  listing=$(cargo test --no-run --message-format=json-render-diagnostics "${cargo_args[@]}") || {
    echo "cargo_test: the build failed (cargo test --no-run ${cargo_args[*]})"
    echo "0 0" >> "$TEST_STATE/counts"
    row_phase build "$t_build"
    return 1
  }
  row_phase build "$t_build"
  local t_tests=${EPOCHREALTIME/,/.}
  # executable, package directory, target name, kind, source path; cargo's order
  local bins
  bins=$(printf '%s\n' "$listing" | python3 -c '
import json, os, sys
seen = set()
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") != "compiler-artifact" or not m.get("executable") or not m["profile"]["test"]:
        continue
    if m["executable"] in seen:
        continue
    seen.add(m["executable"])
    t = m["target"]
    print("\t".join([m["executable"], os.path.dirname(m["manifest_path"]), t["name"], "/".join(t["kind"])]))
') || return 1
  # A recording run: the dep-info of every unit of this tree the build made
  # or found fresh, and the build scripts' outputs (their rerun-if-changed
  # inputs). A fresh unit runs no compiler, so the trace alone would not see
  # its sources (tools/check_reads.py).
  if [ -n "$READS_DIR" ] && [ -n "${ROW_SEQ-}" ]; then
    printf '%s\n' "$listing" | env -u LD_PRELOAD python3 -I -c '
import json, os, sys
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if not m.get("package_id", "").startswith("path+"):
        continue
    if m.get("reason") == "compiler-artifact":
        for f in m["filenames"]:
            stem = os.path.splitext(os.path.basename(f))[0]
            if stem.startswith("lib") and f.endswith((".rlib", ".rmeta", ".so", ".a")):
                stem = stem[3:]
            d = os.path.join(os.path.dirname(f), stem + ".d")
            if os.path.exists(d):
                print("d " + d)
    elif m.get("reason") == "build-script-executed" and m.get("out_dir"):
        print("b " + os.path.join(os.path.dirname(m["out_dir"]), "output"))
' >> "$READS_DIR/deps/$ROW_SEQ"
  fi
  if [ -z "$bins" ]; then
    echo "cargo_test: cargo listed no test binary for: cargo test ${cargo_args[*]}"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  fi
  local envk treek
  # A key that could not be made is a red row, never an empty key.
  #
  # In a recording run the keys are made outside the trace: what they read
  # (every file under TEST_TREE_PATHS, every .rs file for the environment
  # variable names) decides only whether a binary that passed on main runs
  # again, never what the row's binaries do. The record then names what the
  # binaries themselves read (tools/check_reads.py).
  envk=$(untraced test_env_key) && treek=$(untraced test_tree_key) && [ ${#envk} -eq 64 ] && [ ${#treek} -eq 64 ] || {
    echo "cargo_test: the cache key could not be made (env '${envk-}', tree '${treek-}')"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  }
  [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] &&
    echo "key    row $row: env $envk ($TEST_STATE/env-key), tree $treek" >&3
  local i=0 ran=0 cached=0 exe dir name kind label h entry
  local -a labels=() hashes=() states=() exes=()
  while IFS=$'\t' read -r exe dir name kind; do
    i=$((i + 1))
    label="$name ($kind)"
    h=$( {
      echo "binary $(sha256sum < "$exe" | cut -c1-64)"
      echo "dir ${dir#"$PWD"}"
      echo "args ${filter[*]} -- ${harness[*]}"
      if [ "$runner" = nextest ]; then echo "runner $NEXTEST_VERSION"; else echo "runner libtest"; fi
      echo "env $envk"
      echo "tree $treek"
    } | sha256sum | cut -c1-64)
    labels+=("$label")
    hashes+=("$h")
    exes+=("$exe")
    entry="$TEST_OK_DIR/$h"
    # A recording run runs every binary: one skipped would read nothing,
    # and the record would not know what it reads when it runs.
    if [ -z "$READS_DIR" ] && [ -s "$entry" ] && [ -f "$entry.log" ]; then
      echo "skip   $label (passed on main $(head -1 "$entry"))" >&3
      [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "       key $h" >&3
      cp "$entry.log" "$logs/$i.log" && echo 0 > "$logs/$i.rc"
      states+=(cached)
      cached=$((cached + 1))
      continue
    fi
    [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "run    $label key $h" >&3
    states+=(run)
    ran=$((ran + 1))
    [ "$runner" = nextest ] && continue
    while [ "$(jobs -rp | wc -l)" -ge "$TEST_JOBS" ]; do wait -n; done
    (
      cd "$dir" || exit 2
      CARGO_MANIFEST_DIR=$dir "$exe" "${filter[@]}" "${harness[@]}" > "$alogs/$i.log" 2>&1
      echo $? > "$alogs/$i.rc"
    ) &
  done <<< "$bins"
  wait
  echo "$ran $cached" >> "$TEST_STATE/counts"
  if [ "$runner" = nextest ] && [ "$ran" -gt 0 ]; then
    nextest_run "$logs" || return 1
  fi
  # The targets the change edits, once they passed: their tests in other
  # orders (order_runs). One binary's order runs are ORDER_ONE +
  # ORDER_THREADS + 1 processes at once, so as many binaries run at once as
  # keep that near YAKOGL_CHECK_TEST_JOBS processes (one at least).
  local t_order=${EPOCHREALTIME/,/.} ordered=0 order_slots
  order_slots=$((TEST_JOBS / (ORDER_ONE + ORDER_THREADS + 1)))
  [ "$order_slots" -ge 1 ] || order_slots=1
  if [ -n "$ORDER_TARGETS" ]; then
    i=0
    while IFS=$'\t' read -r exe dir name kind src; do
      i=$((i + 1))
      [ "${states[i - 1]}" = run ] && [ "$kind" = test ] && [ "$(cat "$logs/$i.rc" 2>/dev/null)" = 0 ] || continue
      case " $ORDER_TARGETS " in *" $name "*) ;; *) continue ;; esac
      ordered=$((ordered + 1))
      while [ "$(jobs -rp | wc -l)" -ge "$order_slots" ]; do wait -n; done
      (
        order_runs "$exe" "$dir" "$alogs/$i.order" "${filter[@]}" > "$alogs/$i.order.txt" 2>&1
        echo $? > "$alogs/$i.order.rc"
      ) &
    done <<< "$bins"
    wait
  fi
  local failed=() rc_i
  for ((i = 1; i <= ${#labels[@]}; i++)); do
    if [ "${states[i - 1]}" = cached ]; then
      echo "     Running ${labels[i - 1]}: not run, its log from main"
      cat "$logs/$i.log" 2>/dev/null
    elif [ "$runner" = libtest ]; then
      echo "     Running ${labels[i - 1]}"
      cat "$logs/$i.log" 2>/dev/null
    fi
    rc_i=$(cat "$logs/$i.rc" 2>/dev/null || echo none)
    # a passed binary's order line goes to the log beside the row, as a skip
    # does; a failed one's lines are the row's output
    if [ -e "$logs/$i.order.rc" ]; then
      if [ "$(cat "$logs/$i.order.rc")" = 0 ]; then
        sed "s/^order:/order  ${labels[i - 1]}:/" "$logs/$i.order.txt" >&3
      else
        sed "s/^order:/order  ${labels[i - 1]}:/" "$logs/$i.order.txt"
      fi
    fi
    if [ "$rc_i" != 0 ]; then
      failed+=("${labels[i - 1]}: exit $rc_i, log $logs/$i.log")
    elif [ -e "$logs/$i.order.rc" ] && [ "$(cat "$logs/$i.order.rc")" != 0 ]; then
      failed+=("${labels[i - 1]}: passed in the row's order, failed in another (the order lines above)")
    elif [[ ${labels[i - 1]} == *" (test)" && " $empty_targets" == *" ${labels[i - 1]% (test)} "* ]] &&
      ! grep -qE '^running 0 tests$|^no tests selected in ' "$logs/$i.log"; then
      # YAKOGL_CHECK_EMPTY_TARGETS=prove: the target was called empty
      failed+=("${labels[i - 1]}: tools/check_live_tests.py calls it empty in this feature set and it ran tests, log $logs/$i.log")
    elif [ "${states[i - 1]}" = run ] && [ -n "${YAKOGL_CHECK_RECORD-}" ] && [ ! -e "$logs/norecord" ]; then
      mkdir -p "$TEST_OK_DIR" &&
        cp "$logs/$i.log" "$TEST_OK_DIR/${hashes[i - 1]}.log.tmp" &&
        mv "$TEST_OK_DIR/${hashes[i - 1]}.log.tmp" "$TEST_OK_DIR/${hashes[i - 1]}.log" &&
        echo "$YAKOGL_CHECK_RECORD" > "$TEST_OK_DIR/${hashes[i - 1]}.tmp" &&
        mv "$TEST_OK_DIR/${hashes[i - 1]}.tmp" "$TEST_OK_DIR/${hashes[i - 1]}"
    fi
  done
  [ "$runner" = nextest ] && [ "$ran" -gt 0 ] && cat "$logs/nextest.log"
  [ "$ordered" -eq 0 ] ||
    awk -v a="$t_order" -v b="${EPOCHREALTIME/,/.}" -v n="$ordered" 'BEGIN { printf "order  %d binaries in other orders: %.1fs\n", n, b - a }' >&3
  row_phase tests "$t_tests"
  if [ "${#failed[@]}" -gt 0 ]; then
    printf 'cargo_test: %d of %d test binaries failed:\n' "${#failed[@]}" "${#labels[@]}"
    printf '  FAILED binary %s\n' "${failed[@]}"
    return 1
  fi
}

# declared_tests <source>...: the name of every #[test] function the sources
# declare, one per line. A source is
#   <dir>              every .rs file under it, but those of a directory
#                      under it that has a Cargo.toml: that is another
#                      package, whose tests are in its own binary (the
#                      library's parts that are crates of their own,
#                      docs/notes/crate-split-plan.md),
#   <file.rs>          the file,
#   <file.rs>#<item>   one item of the file: the inline `mod <item> {` block
#                      (its nested modules too) or the `#[test] fn <item>`.
# A declaration is a line that is `#[test]` alone, which is how rustfmt
# writes it (the gate's fmt row); its name is on the first `fn` line after
# it. A `//` comment line declares nothing. A module's block ends at the `}`
# under its `mod` line's own indentation (rustfmt again).
# A source that does not exist, or names no test, is a mistake in the list
# and an error, never zero tests. So is a `#[test]` with no `fn` after it.
# The scan is of the text, not of the compiler's view: a test the scan
# misreads does not go unseen, tests_as_declared reports it from one side or
# the other.
declared_tests() {
  local s file item f names
  [ $# -gt 0 ] || { echo "declared_tests: no source given" >&2; return 1; }
  for s in "$@"; do
    file=${s%%#*}
    item=
    [ "$file" = "$s" ] || item=${s#*#}
    if [ -n "$item" ] && ! [[ $item =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
      echo "$s: '$item' is not the name of a module or a function" >&2
      return 1
    fi
    if [ -n "$item" ] && [ ! -f "$file" ]; then
      echo "$s: an item is named in a file, and $file is not one" >&2
      return 1
    fi
    [ -e "$file" ] || { echo "$s: no such file or directory" >&2; return 1; }
    names=$(find "$file" \( -type d ! -path "$file" -exec test -e '{}/Cargo.toml' \; -prune \) -o \
      \( -type f -name '*.rs' -print \) | LC_ALL=C sort | while IFS= read -r f; do
      awk -v item="$item" -v src="$s" '
        function fail(msg) { print msg > "/dev/stderr"; bad = 1 }
        {
          line = $0
          sub(/^[ \t]+/, "", line)
          sub(/[ \t\r]+$/, "", line)
          if (item != "" && !inmod && line ~ ("^(pub([(][a-z]+[)])? )?mod " item " [{]$")) {
            indent = $0
            sub(/[^ \t].*$/, "", indent)
            inmod = 1
            found++
            next
          }
          if (inmod && $0 == indent "}") inmod = 0
          if (line ~ /^\/\//) next
          if (line == "#[test]") {
            if (pending) fail(FILENAME ":" pending ": #[test] with no fn after it")
            pending = NR
            next
          }
          if (pending && match(line, /(^|[ \t])fn [A-Za-z_][A-Za-z0-9_]*/)) {
            name = substr(line, RSTART, RLENGTH)
            sub(/^.*fn /, "", name)
            pending = 0
            if (item == "" || inmod) print name
            else if (name == item) { found++; print name }
          }
        }
        END {
          if (pending) fail(FILENAME ":" pending ": #[test] with no fn after it")
          if (item != "" && found != 1)
            fail(src ": " found + 0 " item(s) of that name (a `mod " item " {` block or a `#[test] fn " item "`), exactly one is needed")
          exit bad
        }' "$f" || exit 1
    done) || return 1
    [ -n "$names" ] || { echo "$s: no #[test] in it" >&2; return 1; }
    printf '%s\n' "$names"
  done
}

# tests_as_declared <source>...: stdin is the libtest log of one test binary
# (cargo_test prints it, for a binary run now and for one that passed on
# main). Passes when the log's result line says all passed, none failed and
# none ignored, and the tests that passed are the tests the sources declare
# (declared_tests), name by name, a name declared twice having passed twice.
# This is what a pinned count ("exactly N passed") stood for, without the
# number: a test that is no longer compiled, or that the row's filter no
# longer selects, is "declared, did not run"; a test the filter selects from
# a place the row does not list is "ran, no listed source declares it". A
# change that adds or removes a test edits nothing here.
tests_as_declared() {
  local log declared ran results passed named missing extra n
  log=$(cat)
  declared=$(declared_tests "$@" 2>&1) || { printf '%s\n' "$declared"; return 1; }
  results=$(printf '%s\n' "$log" | grep -c '^test result:')
  [ "$results" = 1 ] ||
    { echo "$results 'test result:' line(s); the log of exactly one test binary is expected"; return 1; }
  passed=$(printf '%s\n' "$log" | sed -nE 's/^test result: ok\. ([0-9]+) passed; 0 failed; 0 ignored;.*/\1/p')
  [ -n "$passed" ] ||
    { echo "not 'ok. N passed; 0 failed; 0 ignored': $(printf '%s\n' "$log" | grep '^test result:')"; return 1; }
  ran=$(printf '%s\n' "$log" | sed -nE 's/^test ([^ ]+)( - should panic)? \.\.\. ok$/\1/p')
  named=$(printf '%s\n' "$ran" | grep -c .)
  [ "$named" = "$passed" ] ||
    { echo "the result line says $passed passed, the log names $named passed test(s)"; return 1; }
  missing=$(LC_ALL=C comm -23 <(printf '%s\n' "$declared" | LC_ALL=C sort) <(printf '%s\n' "$ran" | sed 's/.*:://' | LC_ALL=C sort))
  extra=$(LC_ALL=C comm -13 <(printf '%s\n' "$declared" | LC_ALL=C sort) <(printf '%s\n' "$ran" | sed 's/.*:://' | LC_ALL=C sort) | LC_ALL=C sort -u)
  if [ -n "$missing" ]; then
    printf '%s\n' "$missing" |
      sed 's/^/declared, did not run (not compiled, or the filter of the row does not select it): /'
  fi
  # By its path in the binary. When the name also passed from a listed
  # source, the paths of all its tests: the names alone cannot tell which.
  for n in $extra; do
    printf '%s\n' "$ran" | grep -E "(^|::)$n\$" | sed 's/^/ran, no listed source declares it: /'
  done
  [ -z "$missing" ] && [ -z "$extra" ] || return 1
  echo "$passed passed: every #[test] of $*"
}

# One binary's nextest verdict. $1 is nextest's log, $2 the binary id, $3 the
# number of tests nextest selected in it (`cargo nextest list`; a feature set
# can leave a test file with none). Prints the binary's result lines
# (`  PASS [ 0.010s] ( 1/17) <id> <test>`: a status word, then a bracketed
# time, then the id) and returns 0 when every one is PASS, SLOW, SKIP or LEAK,
# 1 when one has another status, 3 when tests were selected and no line names
# the binary: that binary did not report, which is not a pass, and its log
# says so. A binary with no tests selected prints that and returns 0.
nextest_verdict() {
  local lines
  lines=$(grep -E '^ *[A-Z]+ +\[' "$1" | grep -F " $2 ")
  if [ -z "$lines" ]; then
    if [ "$3" = 0 ]; then
      echo "no tests selected in $2"
      return 0
    fi
    echo "no result line for $2 in nextest.log ($3 tests selected; x = nextest listed no count)"
    return 3
  fi
  printf '%s\n' "$lines"
  if grep -qvE '^ *(PASS|SLOW|SKIP|LEAK) ' <<<"$lines"; then return 1; fi
  return 0
}

# cargo_test's nextest arm: one `cargo nextest run` over the binaries that
# are not cached, chosen by their nextest binary ids, which
# `cargo nextest list` maps from their paths (a path without an id is a red
# row, never a binary left out). Reads cargo_test's locals; $1 is the log
# directory. Each binary gets the nextest result lines that name it as its log
# (`  PASS [ 0.010s] ( 1/17) <id> <test>`: a status word, then a bracketed
# time). Cargo's own lines in the same log, such as "Compiling <package> ..."
# when nextest rebuilds a crate whose build script reran, name the package too
# and are not results.
# A binary named by a result line other than PASS, SLOW, SKIP or LEAK failed;
# LEAK is a test that passed and left a process holding its output (nextest
# counts it passed: "2 passed (1 leaky)"). A binary no result line names
# failed too (nextest_verdict).
nextest_run() {
  local logs=$1 ids j id n expr="" st vrc
  ids=$(cargo nextest list "${cargo_args[@]}" --message-format json 2>/dev/null | python3 -c '
import json, sys
for k, v in json.load(sys.stdin)["rust-suites"].items():
    print(v["binary-path"] + "\t" + k)
') || { echo "cargo_test: cargo nextest list failed"; return 1; }
  local -A id_of=()
  while IFS=$'\t' read -r a id; do id_of[$a]=$id; done <<< "$ids"
  local -a run_ids=()
  for ((j = 1; j <= ${#exes[@]}; j++)); do
    [ "${states[j - 1]}" = run ] || continue
    id=${id_of[${exes[j - 1]}]-}
    [ -n "$id" ] || { echo "cargo_test: nextest has no binary id for ${exes[j - 1]}"; return 1; }
    run_ids[j]=$id
    expr="${expr:+$expr | }binary_id(=$id)"
  done
  # The tests nextest selects in each binary (not ignored, matching the filter).
  local -A selected=()
  local counts
  counts=$(cargo nextest list "${cargo_args[@]}" "${filter[@]}" -E "$expr" --message-format json 2>/dev/null | python3 -c '
import json, sys
for k, v in json.load(sys.stdin)["rust-suites"].items():
    n = sum(1 for t in v["testcases"].values() if not t["ignored"] and t["filter-match"]["status"] == "matches")
    print(k + "\t" + str(n))
' ; exit "${PIPESTATUS[0]}") || { echo "cargo_test: cargo nextest list of the selected binaries failed"; return 1; }
  while IFS=$'\t' read -r id n; do selected[$id]=$n; done <<< "$counts"
  cargo nextest run "${cargo_args[@]}" --no-fail-fast --test-threads "$TEST_JOBS" "${filter[@]}" \
    -E "$expr" > "$logs/nextest.log" 2>&1
  st=$?
  local named=0
  for j in "${!run_ids[@]}"; do
    nextest_verdict "$logs/nextest.log" "${run_ids[j]}" "${selected[${run_ids[j]}]-x}" > "$logs/$j.log"
    vrc=$?
    echo "$vrc" > "$logs/$j.rc"
    [ "$vrc" -ne 0 ] && named=$((named + 1))
  done
  if [ "$st" -ne 0 ]; then
    # Nothing from a failed run is recorded. A failed run that names no
    # binary fails them all.
    : > "$logs/norecord"
    if [ "$named" -eq 0 ]; then
      for j in "${!run_ids[@]}"; do echo "$st" > "$logs/$j.rc"; done
    fi
  fi
  return 0
}

# order_runs <exe> <package dir> <log dir> [<filter>...]: the binary's tests
# run again in other orders, for a target the change edits (ORDER_TARGETS).
# The row's own run is one order: libtest's (names sorted, then as threads
# free up) or nextest's (each test alone in its process). A test can pass
# there and fail in another order, for two reasons:
#
#   - it reads state an earlier test of the process left (a static, a mock,
#     a GL context slot): it passes alone only if nothing ran before it, or
#     only if a certain test ran before it;
#   - the product leaks state from one GL context to the next one, which a
#     test sees only when the contexts come in some order (issue #25433).
#
# So the binary runs, each run a process of its own:
#   ORDER_ONE runs in one thread, in a shuffled order (libtest
#     --shuffle-seed): an order is a seed, and the same seed is the same
#     order again, so a failure here is reproduced by its command line;
#   ORDER_THREADS runs on libtest's default threads, shuffled: tests that
#     overlap in time, as GL contexts do in a product;
#   one pass with each test alone in a fresh process (`--exact`): a test that
#     passes only after another one fails here every time.
# The seeds come from the binary's bytes: a rerun of the same tree uses the
# same seeds, a new build other ones. The shuffle is a libtest option that
# a stable toolchain accepts only with RUSTC_BOOTSTRAP=1, set here for the
# test process alone (the compiler never sees it). A toolchain that drops the
# option makes libtest exit with an error: every run fails, none passes
# (tools/check_order_selftest.sh runs an order-independent probe through it).
# Prints one line per failed run with the command that reproduces it, and
# returns 1 when a run failed. The logs are <log dir>/order.*.log.
ORDER_ONE=4
ORDER_THREADS=8
order_runs() {
  local exe=$1 dir=$2 out=$3 base k seed t f rc=0 n=0
  shift 3
  local -a filter=("$@")
  mkdir -p "$out" || return 1
  base=$((16#$(sha256sum < "$exe" | cut -c1-7)))
  for ((k = 1; k <= ORDER_ONE + ORDER_THREADS; k++)); do
    seed=$((base + k))
    if [ "$k" -le "$ORDER_ONE" ]; then
      (cd "$dir" && RUSTC_BOOTSTRAP=1 CARGO_MANIFEST_DIR=$dir "$exe" -Z unstable-options --shuffle-seed "$seed" \
        --test-threads 1 "${filter[@]}" > "$out/order.one-$seed.log" 2>&1; echo $? > "$out/order.one-$seed.rc") &
    else
      (cd "$dir" && RUSTC_BOOTSTRAP=1 CARGO_MANIFEST_DIR=$dir "$exe" -Z unstable-options --shuffle-seed "$seed" \
        "${filter[@]}" > "$out/order.threads-$seed.log" 2>&1; echo $? > "$out/order.threads-$seed.rc") &
    fi
  done
  # each test alone; the names as libtest lists them, the same filter
  (
    cd "$dir" || exit 2
    names=$(CARGO_MANIFEST_DIR=$dir "$exe" --list --format terse "${filter[@]}" 2>"$out/order.alone.log") || exit 2
    st=0
    while IFS= read -r t; do
      CARGO_MANIFEST_DIR=$dir "$exe" --exact "$t" >> "$out/order.alone.log" 2>&1 ||
        { st=1; echo "order: alone: $t failed" >> "$out/order.alone.log"; echo "$t" >> "$out/order.alone.failed"; }
    done < <(printf '%s\n' "$names" | sed -n 's/: test$//p')
    exit "$st"
  ) &
  local alone=$!
  wait "$alone"
  echo $? > "$out/order.alone.rc"
  wait
  for f in "$out"/order.*.rc; do
    n=$((n + 1))
    [ "$(cat "$f")" = 0 ] && continue
    rc=1
    t=${f%.rc}
    case "$t" in
    *.one-*) seed=${t##*.one-}; echo "order: FAILED in one thread, shuffle seed $seed: (cd $dir && RUSTC_BOOTSTRAP=1 $exe -Z unstable-options --shuffle-seed $seed --test-threads 1 ${filter[*]}), log $t.log" ;;
    *.threads-*) seed=${t##*.threads-}; echo "order: FAILED on threads, shuffle seed $seed (the threads' timing is not reproduced by the seed): (cd $dir && RUSTC_BOOTSTRAP=1 $exe -Z unstable-options --shuffle-seed $seed ${filter[*]}), log $t.log" ;;
    *.alone) echo "order: FAILED alone in a process: $(tr '\n' ' ' < "$t.failed" 2>/dev/null)(cd $dir && $exe --exact <test>), log $t.log" ;;
    esac
    grep -hE '^test .* FAILED$|panicked at' "$t.log" | sort -u | head -5 | sed 's/^/         /'
  done
  [ "$rc" -eq 0 ] && echo "order: $n runs passed ($ORDER_ONE shuffled in one thread, $ORDER_THREADS shuffled on threads, each test alone)"
  return "$rc"
}

# reads_reduce: a recording run's record.json, the rows' records merged
# (each row's was made as it ended, run_row). A record that cannot be made
# is said and fails no row: a pull request without a record reaches its
# rows by their scopes, as before. The workflow merges them the same way
# when the run did not get here (gate.yml, "the reads record (main)").
reads_reduce() {
  [ -s "$READS_DIR/reduce.log" ] && sed 's/^/check.sh: reads record: /' "$READS_DIR/reduce.log"
  if env -u LD_PRELOAD -u ROWTRACE_DIR python3 -I tools/check_reads.py merge "$READS_DIR/rows" \
    "$(git rev-parse HEAD)" "$READS_DIR/record.json"; then
    echo "check.sh: the reads record: $READS_DIR/record.json ($(du -h "$READS_DIR/record.json" | cut -f1))"
  else
    echo "check.sh: the reads record was NOT made (tools/check_reads.py merge failed)"
  fi
  env -u LD_PRELOAD rm -rf "$READS_DIR/trace"
}

# lockwait_summary <rows dir> <compiler slots, 0 for an outer run's>: what
# the rows waited for, from their n.sched (run_row) and n.out. Row-minutes
# per wait: `pool` (--jobs rows were running), `lane NAME` (a `uses` lane: an
# earlier row on NAME had not ended), `compiler slot` (the jobserver had no
# token). Then the minutes in which fewer rows ran than there are compiler
# slots while a row waited on the pool or a lane: a slot was free and no row
# could start; slot-minutes weigh them by the free slots (cargo's compilers
# inside a row hold tokens too, so a slot no row holds is an upper bound of a
# free one). And cargo's "Blocking waiting for file lock on <what>" lines per
# <what>: that wait lies inside a row's own time, and cargo prints no length.
# Every line names the compiler slots: the pool self-test compares its jobs-1
# and jobs-4 logs without such lines.
lockwait_summary() {
  local dir=$1 slots=${2:-0} f data p="check.sh: compiler slots and lock waits:"
  data=$(for f in "$dir"/*.sched; do
    [ -e "$f" ] && awk -v r="${f##*/}" '{ gsub(",", "."); print r, $0 }' "$f"
  done)
  if [ -z "$data" ]; then
    echo "$p no row ran"
  else
    printf '%s\n' "$data" | awk -v p="$p" '
      function add(k, v) {
        if (!(k in w)) order[++nk] = k
        w[k] += v
        if (v > 0 && !((k, $1) in seen)) { seen[k, $1] = 1; rows[k]++ }
      }
      $2 == "queued" { q[$1] = $3 }
      $2 == "launch" && ($1 in q) { add("pool", $3 - q[$1]) }
      $2 == "lane" { add("lane " $3, $5 - $4) }
      $2 == "ready" { rd[$1] = $3 }
      $2 == "start" && ($1 in rd) { add("compiler slot", $3 - rd[$1]) }
      END {
        for (i = 1; i <= nk; i++)
          if (w[order[i]] >= 0.05)
            line = line (line == "" ? "" : "; ") sprintf("%s %.1f row-min (%d row(s))", order[i], w[order[i]] / 60, rows[order[i]])
        print p " waited " (line == "" ? "for nothing" : line)
      }'
    # The timeline: +1/-1 rows running and rows waiting on the pool or a lane.
    printf '%s\n' "$data" | awk '
      { if ($3 + 0 > tmax) tmax = $3 + 0; if ($2 == "lane" && $5 + 0 > tmax) tmax = $5 + 0 }
      $2 == "queued" { q[$1] = $3 }
      $2 == "launch" && ($1 in q) { print q[$1], 0, 1; print $3, 0, -1 }
      $2 == "lane" { print $4, 0, 1; print $5, 0, -1 }
      $2 == "start" { st[$1] = $3 }
      $2 == "end" { en[$1] = $3 }
      END { for (r in st) { print st[r], 1, 0; print ((r in en) ? en[r] : tmax), -1, 0 } }' |
      sort -g -k1,1 | awk -v p="$p" -v slots="$slots" '
      NR > 1 && $1 > t {
        if (run > 0 || wait > 0) busy += $1 - t
        if (slots > 0 && run < slots && wait > 0) { idle += $1 - t; free += (slots - run) * ($1 - t) }
      }
      { t = $1; run += $2; wait += $3 }
      END {
        if (slots > 0)
          printf "%s a compiler slot was free and no row could start for %.1f min (%.1f slot-min, %d slot(s)) of %.1f min with rows running or waiting\n", p, idle / 60, free / 60, slots, busy / 60
        else
          printf "%s the compiler slots are an outer run'"'"'s; %.1f min with rows running or waiting\n", p, busy / 60
      }'
  fi
  # cargo's own lock waits, from the output of the rows that ran (a row that
  # passed on main shows main's output).
  for f in "$dir"/*.out; do
    [ -e "$f" ] || continue
    case "$(cat "${f%.out}.verdict" 2>/dev/null)" in cached\ *) continue ;; esac
    grep -o 'Blocking waiting for file lock on .*' "$f" | sed "s|^|${f##*/} |"
  done | awk -v p="$p" '
    { f = $1; sub(/^[^ ]* Blocking waiting for file lock on /, ""); sub(/[ \r]+$/, "")
      if (!($0 in n)) order[++k] = $0
      n[$0]++; if (!(($0, f) in seen)) { seen[$0, f] = 1; r[$0]++ } }
    END {
      for (i = 1; i <= k; i++) line = line (i > 1 ? "; " : "") sprintf("%s %d line(s) in %d row(s)", order[i], n[order[i]], r[order[i]])
      print p " cargo file locks (inside the rows'"'"' time): " (k ? line : "none")
    }'
}

# The summary line and the verdict; the end of every run.
summary() {
  [ -z "${YAKOGL_CHECK_ROW_DEFS-}" ] || row_defs_end
  drain_entries
  stop_watch
  [ -z "$READS_DIR" ] || reads_reduce
  lockwait_summary "$ROWS" "$([ "$JS_OWN" -eq 1 ] && echo "$SLOTS" || echo 0)"
  echo
  mode="every row"
  [ -n "$CHANGED_BASE" ] && mode="--changed $CHANGED_BASE, scopes: $SCOPES"
  [ "$LOCAL" -eq 1 ] && mode="--local $CHANGED_BASE, scopes: $SCOPES"
  # The test binaries the rows ran and the ones they did not run because the
  # same binary passed on main (cargo_test), apart from the rows `--changed`
  # skipped.
  bins_run=0
  bins_cached=0
  runner_name="the binaries concurrently (no cargo-nextest)"
  [ -n "$NEXTEST_VERSION" ] && runner_name="$NEXTEST_VERSION (the rows that read libtest's output run the binaries concurrently)"
  while read -r r c; do
    bins_run=$((bins_run + r))
    bins_cached=$((bins_cached + c))
  done < "$TEST_STATE/counts"
  # The jobserver's tokens are all back: a compiler that waited for memory
  # lent its token and took one again (tools/check_rustc_slot.py). A count
  # short of the start says a token was lost (a cargo or a compiler killed
  # while it held one); it is only reported.
  if [ "$JS_OWN" -eq 1 ]; then
    local back=0 tok
    while read -r -n 1 -t 0.05 -u 9 tok; do back=$((back + 1)); done
    echo "check.sh: jobserver: $back of $((CORES > 1 ? CORES - 1 : 0)) tokens back at the end"
  fi
  local only_n=
  [ -z "$ONLY" ] || only_n=", $only_left_n rows left out by --only '$ONLY'"
  echo "check.sh: $oks ok, $fails failed, $gaps gap(s) (a gap was not run: it is not a pass), $skips skipped ($mode), $clippy_left_n clippy rows left to the nightly$only_n, $rows_cached not run (passed on main) in $((SECONDS - gate_t0))s; test binaries: $bins_run run, $bins_cached skipped (passed on main); runner: $runner_name"
  if [ "$rc" -eq 0 ]; then
    green "check.sh: clean"
  else
    red "check.sh: fix the above before pushing"
  fi
  exit "$rc"
}

# --cargo-test <cargo test arguments>: one test row through cargo_test and
# the summary, nothing else (tools/check_testcache_selftest.sh).
# --test-keys: print cargo_test's keys and the variable names the
# environment key reads, and exit (the self-test).
if [ "${1-}" = "--test-keys" ]; then
  echo "env $(test_env_key)"
  echo "tree $(test_tree_key)"
  echo "names $(test_env_names | tr '\n' ' ')"
  exit 0
fi
# --tree-key-scan: the tree key row alone, and the summary
# (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--tree-key-scan" ]; then
  step "$TREE_KEY_ROW" tree_key_scan
  summary
fi
# --lockwait-summary <rows dir> <slots>: lockwait_summary on a directory of
# n.sched and n.out files, and exit (tools/check_lockwait_selftest.sh).
if [ "${1-}" = "--lockwait-summary" ]; then
  lockwait_summary "${2:?usage: tools/check.sh --lockwait-summary <rows dir> <slots>}" "${3:?slots}"
  exit $?
fi
if [ "${1-}" = "--nextest-verdict" ]; then
  nextest_verdict "${2:?usage: tools/check.sh --nextest-verdict <nextest.log> <binary id> <tests selected>}" "${3:?binary id}" "${4:?tests selected}"
  exit $?
fi
# --tests-as-declared <libtest log> <source>...: tests_as_declared on a log
# file (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--tests-as-declared" ]; then
  tad_log=${2:?usage: tools/check.sh --tests-as-declared <libtest log> <source>...}
  shift 2
  tests_as_declared "$@" < "$tad_log"
  exit $?
fi
# --live-test-args <cargo test arguments>: print the arguments cargo_test
# builds with, one per line, and exit (tools/check_live_tests_selftest.py).
if [ "${1-}" = "--live-test-args" ]; then
  shift
  cargo_args=("$@")
  live_test_targets 3>&2
  printf '%s\n' "${cargo_args[@]}"
  [ -z "$empty_targets" ] || echo "prove: $empty_targets"
  exit 0
fi
if [ "${1-}" = "--cargo-test" ]; then
  shift
  step "test    $*" cargo_test "$@"
  summary
fi
# --order-cargo-test "<target>..." <cargo test arguments>: as --cargo-test,
# with those targets as the ones the change edits (ORDER_TARGETS: they run
# in other orders too; tools/check_order_selftest.sh).
if [ "${1-}" = "--order-cargo-test" ]; then
  ORDER_TARGETS=" ${2?usage: tools/check.sh --order-cargo-test \"<target>...\" <cargo test arguments>} "
  shift 2
  step "test    $*" cargo_test "$@"
  summary
fi
# --keyed-row <key function> [args] -- <command...>: one row with that input
# key through the record and the summary (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--keyed-row" ]; then
  shift
  spec=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do spec+=("$1"); shift; done
  shift
  rowkey "${spec[@]}"
  step "keyed   $*" "$@"
  summary
fi
# --pool-demo <dir> [nolanes]: rows that pass, warn, fail, a gap, and a
# writer and a reader of one path, through the pool and the summary
# (tools/check_pool_selftest.sh). `nolanes` leaves out their `uses` lines,
# the control that shows the reader needs them.
if [ "${1-}" = "--pool-demo" ]; then
  demo=${2:?usage: tools/check.sh --pool-demo <dir> [nolanes]}
  step "demo    passes" true
  step "demo    warns" echo "warning: a demo warning"
  step "demo    fails" sh -c 'echo "demo output"; exit 3'
  gap "demo    was not run"
  # Two compilers (each a row whose command the compiler slots' wrapper runs
  # as cargo would run rustc) and two rows that run no compiler. Each prints
  # how many of its kind ran at once and fails above YAKOGL_DEMO_AT_ONCE
  # (default no limit). With one compiler slot the two compilers cannot
  # overlap; the two other rows can, because a row holds no slot.
  #
  # A hand-shake, not a time window, decides the count (issue #25438: a
  # 1 s window was missed on a loaded host, where the two rows started
  # 3 s apart). Each leaves <kind>.in.<me> when it starts, then waits for
  # one of: its pair's <kind>.done.<pair> (the pair ended first: its count
  # is the count), its pair's <kind>.in.<pair> (both are inside: 2), or a
  # proof that the pair cannot start while this one runs (one row at a
  # time, or, for a compiler, a compiler waiting in the slots' queue for
  # the units this one holds: 1). Then it leaves its count in
  # <kind>.done.<me>. The wait has no time limit that decides: only a pair
  # that neither starts nor ends in 600 s, a broken pool, fails the row.
  rm -f "$demo"/compiler.* "$demo"/row.*
  # shellcheck disable=SC2016 # expanded by the row's sh
  pair='d=$0 k=$1 me=$2 other=$3 jobs=$4 most=$5 i=0
    touch "$d/$k.in.$me"
    while :; do
      if [ -e "$d/$k.done.$other" ]; then n=$(cat "$d/$k.done.$other"); break; fi
      if [ -e "$d/$k.in.$other" ]; then n=2; break; fi
      [ "$jobs" -eq 1 ] && { n=1; break; }
      if [ "$k" = compiler ] && [ -n "${YAKOGL_CHECK_SLOTS_DIR-}" ]; then
        flock -n -E 75 "$YAKOGL_CHECK_SLOTS_DIR/queue" true
        [ $? -eq 75 ] && { n=1; break; }
      fi
      i=$((i + 1))
      [ $i -lt 6000 ] || { echo "$k $me: its pair neither started beside it nor ended in 600 s"; exit 1; }
      sleep 0.1
    done
    echo "$n" > "$d/$k.done.$me.new" && mv "$d/$k.done.$me.new" "$d/$k.done.$me"
    echo "${k}s: $n at once"
    test "$n" -le "$most"'
  for x in a b; do
    y=$([ $x = a ] && echo b || echo a)
    step "demo    compiler $x" "${RUSTC_WRAPPER:-env}" sh -c "$pair" "$demo" compiler $x $y "$JOBS" "${YAKOGL_DEMO_AT_ONCE:-99}" --crate-name "demo_$x" src/lib.rs
  done
  for x in a b; do
    y=$([ $x = a ] && echo b || echo a)
    step "demo    row $x" sh -c "$pair" "$demo" row $x $y "$JOBS" "${YAKOGL_DEMO_AT_ONCE:-99}"
  done
  # The reader leaves lane.read once it has looked. Without the lanes (and
  # more than one job) the writer writes only after that mark, so a pool
  # that lets the reader run beside the writer always shows the read before
  # the write; the 600 s bound decides nothing in a working pool: it ends
  # the wait of a pool that wrongly runs the reader after the writer, whose
  # reader then passes and fails the control.
  rm -f "$demo/lane.read"
  wfirst=
  [ "${3-}" = nolanes ] && [ "$JOBS" -gt 1 ] &&
    wfirst="i=0; until [ -e '$demo/lane.read' ] || [ \$i -ge 6000 ]; do sleep 0.1; i=\$((i + 1)); done; "
  [ "${3-}" = nolanes ] || uses w:demo
  step "demo    writes the lane's file" sh -c "${wfirst}sleep 1 && echo written > '$demo/lane'"
  [ "${3-}" = nolanes ] || uses r:demo
  step "demo    reads the lane's file" sh -c "test -s '$demo/lane'; r=\$?; touch '$demo/lane.read'; exit \$r"
  # YAKOGL_DEMO_ROW: one more row, a command of the caller's
  # (tools/check_pool_selftest.sh runs a probe of the jobserver in it).
  [ -z "${YAKOGL_DEMO_ROW-}" ] || step "demo    ${YAKOGL_DEMO_ROW_NAME:-extra}" sh -c "$YAKOGL_DEMO_ROW"
  # YAKOGL_DEMO_SELFTEST: one more row, a self-test of the caller's run as
  # the self-test rows run theirs (tools/check_pool_selftest.sh: exit 77 is a
  # gap).
  [ -z "${YAKOGL_DEMO_SELFTEST-}" ] || step "demo    selftest" selftest_row "$YAKOGL_DEMO_SELFTEST"
  summary
fi
# --weight-demo <dir>: rows of weight 1 and one of weight 4 through the pool
# (tools/check_pool_weight_selftest.sh): three light rows, the heavy row,
# four light rows. Each row adds its weight to a file of its own in <dir>
# while it runs and writes to <dir>/log, in order, when it started and
# ended and the weights and rows it saw running beside it (its own
# included). The heavy row also spends CPU time (the times table's cpu_s).
# YAKOGL_DEMO_BAD_WEIGHT=1: a weight line of 0 first (refused).
if [ "${1-}" = "--weight-demo" ]; then
  demo=${2:?usage: tools/check.sh --weight-demo <dir>}
  [ -z "${YAKOGL_DEMO_BAD_WEIGHT-}" ] || weight 0
  # weight_row <name> <weight> <work>: the row; <work> is a shell command
  weight_row() {
    weight "$2"
    step "demo    $1 (weight $2)" sh -c '
      d=$1 name=$2 w=$3 work=$4
      # a row that ends meanwhile removes its file: it is then not counted
      seen() {
        s=0 n=0
        for f in "$d"/run.*; do
          v=$(cat "$f" 2> /dev/null) && [ -n "$v" ] || continue
          s=$((s + v)) n=$((n + 1))
        done
      }
      echo "$w" > "$d/run.$name"
      seen
      echo "start $name weight $s rows $n" >> "$d/log"
      i=0
      while [ $i -lt 6 ]; do
        sleep 0.2
        seen
        echo "beside $name weight $s rows $n" >> "$d/log"
        i=$((i + 1))
      done
      eval "$work"
      rm -f "$d/run.$name"
      echo "end $name" >> "$d/log"' - "$demo" "$1" "$2" "$3"
  }
  for x in l1 l2 l3; do weight_row "$x" 1 true; done
  weight_row h 4 'i=0; while [ $i -lt 300000 ]; do i=$((i + 1)); done'
  for x in l4 l5 l6 l7; do weight_row "$x" 1 true; done
  summary
fi
# --cargo-demo <manifest>: three rows that build the crate of <manifest>
# with check.sh's cargo: two with feature `a` (one target directory: the
# second waits for cargo's lock on it), one with feature `c` (a directory of
# its own), then `cargo test --no-run` of the crate (its test crates), each
# feature set in its own row. tools/check_pool_selftest.sh reads when each
# compiler ran.
if [ "${1-}" = "--cargo-demo" ]; then
  manifest=${2:?usage: tools/check.sh --cargo-demo <manifest>}
  step "demo    cargo a" cargo build -q --manifest-path "$manifest" --features a
  step "demo    cargo a again" cargo build -q --manifest-path "$manifest" --features a
  step "demo    cargo c" cargo build -q --manifest-path "$manifest" --features c
  [ -z "${YAKOGL_DEMO_TESTS-}" ] || step "demo    cargo test b" cargo test -q --no-run --manifest-path "$manifest" --features b
  summary
fi

# ==== the rows ====
# Above: the gate's set-up; below: the rows (rows_changed_by_script).
scope all local
step "cargo fmt --check" cargo fmt --check

# The no_std archive crate, which every product build and every board pair go
# through (capi/, `cargo build -p yakogl-capi`). None of the rows below cover
# it: they all carry `host-test`, which links std, so anything the library
# reaches can call into std and pass all nine of them. `f32::floor` in
# src/gl/framebuffer.rs did exactly that on 2026-09-22 -- the crate has no
# libm -- and the break only showed when a board pair was built by hand.
# Twelve seconds on a warm tree, and it is the only row that says "this
# compiles for a target with no operating system". Built as the offline
# images take it (the Mesa reference as the table, `mesa-reference-table`),
# the configuration with the most exported entry points, which
# tools/api_coverage.py reads from this archive.
# The api coverage rows below read the archive from this build's target
# directory (CAPI_ARCHIVE).
CAPI_BUILD=(build -p yakogl-capi --features gpu-powervr,mesa-reference-table)
CAPI_ARCHIVE=$(cargo_target "${CAPI_BUILD[@]}")/debug/libyakogl_capi.a
scope pvr tools
uses w:capi-debug
step "build   yakogl-capi (no_std)" cargo "${CAPI_BUILD[@]}"

# The tables of the tier configurations: yakogl-precompile on the gl_test_es100
# app for each GPU (about 5 s each warm). A configuration with the tier reads
# its GPU's through YAKOGL_PRECOMPILED_TABLE (build.rs).
tier_tables() {
  local gpu feature
  for gpu in powervr gc7000; do
    feature=gpu-powervr
    [ "$gpu" = gc7000 ] && feature=gpu-vivante
    cargo run -q -p yakogl-precompile --features "$feature" -- --app gl_test_es100 \
      -o "build/precompiled/check-$gpu.rs" || return 1
  done
}
# Every row that reads the tier tables says so with `uses_tier_tables` (in
# place of a `uses` line). The row that makes the tables comes just before
# the first reader, in its scopes; when the plan skips it, the first planned
# reader plans it (lane_writers), so the tables are made exactly when a row
# of the run reads them: not only when CONFIGS names `precompiled-shaders`
# (the no-compiler, aarch64 and artefact rows are not CONFIGS rows; a
# narrowed YAKOGL_CHECK_CONFIGS left them reading a table nothing made, #127),
# and not at all when no reader is planned.
TIER_TABLES_ROW=0
uses_tier_tables() {
  if [ "$TIER_TABLES_ROW" -eq 0 ]; then
    TIER_TABLES_ROW=1
    uses w:precompile-bin w:tier-tables
    step "gen     precompiled tables for the tier configurations" tier_tables
  fi
  uses r:tier-tables
}
# tests/es3_shaderc_corpus.rs `corpus` compiles dEQP's GLSL ES 3.00 corpus at
# DEQP_GLES3_TEST_DIR (the deps.toml entry: VK-GL-CTS data/gles3/shaders at
# 93bca01) in the shaderc-online test rows below. Without the corpus the
# test skips itself and its row still passes, so the run says so here: a gap
# naming the entry. The variable is then unset, so that a value naming no
# corpus cannot fail those rows in its place (#382). The gap belongs to the
# rows that compile the test: a CONFIGS entry with shaderc-online and without
# report-es2 (the file's cfg); --quick and a narrowed YAKOGL_CHECK_CONFIGS
# may plan none, and then there is nothing to report. Its scopes are those
# rows' (pvr, vivante, the precompile tier, and local for the two plain
# shaderc-online rows).
corpus_rows=0
for f in "${CONFIGS[@]}"; do
  case "$f" in *report-es2*) ;; *shaderc-online*) corpus_rows=1 ;; esac
done
if ! ls "${DEQP_GLES3_TEST_DIR:-/nonexistent}"/*.test >/dev/null 2>&1; then
  if [ "$corpus_rows" -eq 1 ]; then
    scope pvr vivante precompile local
    gap "es3_shaderc_corpus: no dEQP GLES3 corpus at DEQP_GLES3_TEST_DIR='${DEQP_GLES3_TEST_DIR-}' (tools/cts/deps-env.sh --build DEQP_GLES3_TEST_DIR): the corpus was NOT compiled"
  fi
  unset DEQP_GLES3_TEST_DIR
fi
# The dEQP-GLES2 corpora of the V3D 7.1 corpus rows near the end
# (shaderc71_es2_corpus, shaderc71_deqp_programs; the deps.toml entries
# DEQP_GLES2_TEST_DIR and DEQP_ES2_PROGRAMS). Each of those rows is the only
# one that compiles its corpus: the value is kept for it and the variable
# unset here, so the tests/ rows of the V3D feature set, which build the same
# test files, skip the corpus (as without it) instead of compiling it a
# second time, or failing in the row's place on a value naming no corpus.
CORPUS71_ES2_DIR=${DEQP_GLES2_TEST_DIR-}
CORPUS71_PROGRAMS=${DEQP_ES2_PROGRAMS-}
unset DEQP_GLES2_TEST_DIR DEQP_ES2_PROGRAMS
for f in "${CONFIGS[@]}"; do
  tier=()
  config_scopes "$f"
  scope "$CONFIG_SCOPES tests"
  case "$f" in host-test,gpu-powervr,shaderc-online | host-test,gpu-vivante,shaderc-online) scope "$ROW_SCOPES local" ;; esac
  case "$f" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-gc7000.rs") ;;
  *precompiled-shaders*) tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-powervr.rs") ;;
  esac
  # A change confined to tests/ builds and runs the targets it reaches only
  # (TEST_TARGETS, tools/check_tests_reach.py).
  pick=() clip=(--all-targets)
  if tests_narrow_row; then
    for t in $TEST_TARGETS; do pick+=(--test "$t"); done
    clip=("${pick[@]}")
  fi
  [ "${#tier[@]}" -eq 0 ] || uses_tier_tables
  step "clippy  $f" "${tier[@]}" cargo clippy --no-default-features --features "$f" "${clip[@]}"
  # --no-fail-fast: cargo otherwise stops at the first test BINARY that fails,
  # and every binary after it goes unrun. A red row then names one failure
  # and hides the rest: on 2026-09-23 a gate red on deqp_repro_shaders never
  # ran encoding_vocabulary, whose own failure surfaced a push later.
  [ "${#tier[@]}" -eq 0 ] || uses_tier_tables
  step "test    $f" cargo_test "${tier[@]}" --no-fail-fast --no-default-features --features "$f" ${pick[@]+"${pick[@]}"}
done

# An image without the compiler: the precompiled shaders the whole back end
# (`precompiled-shaders` without `shaderc-online`). Its host configuration
# carries no compiler, so the GL suite, which compiles what it likes, is not
# its test; linted with its unit tests, and run on the back end's own
# (shaderc::precompiled: a source is its row or a refusal by name, a variant
# or a program the table lacks is refused by name, what a GL client sees).
if [ "$QUICK" -eq 0 ]; then
  for gpu in powervr gc7000; do
    feature=gpu-powervr
    [ "$gpu" = gc7000 ] && feature=gpu-vivante
    c="host-test,$feature,precompiled-shaders,no-shader-table"
    alone=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-$gpu.rs")
    config_scopes "$c"
    scope "$CONFIG_SCOPES"
    uses_tier_tables
    step "clippy  $c (no compiler; lib and its tests)" "${alone[@]}" \
      cargo clippy --no-default-features --features "$c" --lib --profile test
    uses_tier_tables
    step "test    $c (no compiler: shaderc::precompiled)" \
      cargo_test "${alone[@]}" --no-default-features --features "$c" --lib shaderc::precompiled
  done
fi

for f in "${BUILD_ONLY_CONFIGS[@]}"; do
  config_scopes "$f"
  scope "$CONFIG_SCOPES"
  step "clippy  $f (no tests: see BUILD_ONLY_CONFIGS)" \
    cargo clippy --no-default-features --features "$f" --lib
done

# The test knobs (`test-knobs`, Cargo.toml): the C entry points and backend
# options the gl_test (i.MX8MP, AM62P) and deqp images set, and the switches
# behind them. No row above has the feature, so they test each knob's
# default, which is what a product runs; these lint each GPU that has knobs
# with them in and run the library's tests, the knob-driven ones among them.
# Those are named here, and each must have run and passed: a knob test that
# stops being compiled would otherwise leave the row green with one test
# fewer.
KNOBS_CONFIG="host-test,gpu-vivante,shaderc-online,test-knobs"
KNOBS_POWERVR_CONFIG="host-test,gpu-powervr,shaderc-online,test-knobs"
KNOBS_POWERVR_TESTS=(
  pvr::backend::rig_tests::a_dump_switched_on_before_the_backend_starts_keeps_its_budget
  pvr::backend::rig_tests::a_frame_past_the_primitive_budget_is_split_into_kicks
  pvr::backend::rig_tests::an_instanced_draw_past_the_budget_is_split_by_instances
  pvr::backend::rig_tests::the_knob_selects_each_clip_mode
  pvr::backend::rig_tests::the_pbe_twiddle_probe_sets_the_memlayout_and_log2_sizes_and_is_off_by_default
  pvr::backend::rig_tests::the_per_draw_debug_dump_has_a_budget_of_draws_from_when_it_is_switched_on
  pvr::backend::rig_tests::the_per_draw_debug_line_names_each_shaders_usc_size
  gl::texture::tests::tex_image_alpha_and_luminance_rows
  gl::texture::tests::narrow_off_keeps_luminance_in_rgba8
)
KNOBS_TESTS=(
  vivante::backend::backend_tests::the_flip_study_draws_a_top_down_target_bottom_up_only_when_asked
  vivante::backend::backend_tests::the_flip_study_ends_a_frame_with_flipped_resolve_copies_only_when_asked
  vivante::backend::backend_tests::msaa_bit_one_adds_etnaviv_s_small_msaa_settings_and_the_probe_reads_the_scratch
  vivante::backend::backend_tests::msaa_bit_two_writes_the_sample_mask_and_coverage_as_etnaviv_does
  vivante::backend::backend_tests::a_multisampled_draw_is_supertiled_and_resolved_like_etnaviv_only_when_on
  vivante::backend::backend_tests::a_4x_rgb565_target_resolves_as_r5g6b5
  vivante::backend::backend_tests::msaa_bit_three_scales_the_viewport_and_clip_to_the_scratch_samples
  vivante::backend::backend_tests::tiled_rt_tests::a_depth_tested_draw_renders_into_a_tiled_shadow_the_rs_copies_back
  vivante::backend::backend_tests::tiled_rt_tests::a_draw_into_a_tiled_shadow_takes_early_depth_and_nothing_else_does
  vivante::backend::backend_tests::tiled_rt_tests::draws_that_do_not_qualify_for_a_shadow_are_drawn_as_before
  vivante::backend::backend_tests::tiled_rt_tests::a_shadow_draw_that_clears_the_colour_tiles_nothing_in
  vivante::backend::backend_tests::tiled_rt_tests::a_draw_elsewhere_finds_the_shadow_written_back_and_a_return_needs_no_tile_in
  vivante::backend::backend_tests::tiled_rt_tests::released_storage_is_never_written_back_by_the_stream
  vivante::backend::backend_tests::tiled_rt_tests::the_copy_back_survives_a_stream_filled_with_shadow_draws
  vivante::ts_probe::tests::hook_tests::every_arm_reads_yes_on_mesas_ts_semantics
  vivante::ts_probe::tests::hook_tests::a_ts_the_rs_ignores_reads_ignored_and_runs_no_k3
  vivante::ts_probe::tests::hook_tests::a_hang_stops_the_arm
  vivante::ts_probe::tests::hook_tests::the_hook_refuses_what_it_cannot_run
  vivante::depth_dump::tests::hook_tests::the_hook_dumps_the_two_reachable_modes
  vivante::depth_dump::tests::hook_tests::the_hook_refuses_what_it_cannot_read
  gl::egl::tests::the_gc7000_offers_the_multisampled_config_while_msaa_is_on
  gl::texture::tests::the_gc7000_narrow_la_knob_selects_the_rgba8_store
  gl::framebuffer::tests::kick_diff_arm_target_sees_a_late_write_through_the_cpu_cache
)
# knobs_lib_tests <features> <test names...>
knobs_lib_tests() {
  local f="$1" out t
  shift
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "$f" --lib 2>&1) ||
    { grep -m20 -E '^test result|FAILED|panicked' <<<"$out"; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  for t in "$@"; do
    grep -qxF "test $t ... ok" <<<"$out" || { echo "knob test did not run and pass: $t"; return 1; }
  done
}
scope vivante
step "clippy  $KNOBS_CONFIG" cargo clippy --no-default-features --features "$KNOBS_CONFIG" --all-targets
step "test    $KNOBS_CONFIG (--lib, ${#KNOBS_TESTS[@]} knob tests by name)" knobs_lib_tests "$KNOBS_CONFIG" "${KNOBS_TESTS[@]}"
# glmark2's terrain, shadow and refract with `gc_tiled_rt` off and on
# (tests/gc_scene_kicks_tiled_rt.rs, plan #355): the scene harness needs
# report-es2, so no other clippy row lints the file (its test row is in its
# header).
KNOBS_ES2_CONFIG="$KNOBS_CONFIG,report-es2"
step "clippy  $KNOBS_ES2_CONFIG (tests/gc_scene_kicks_tiled_rt.rs)" \
  cargo clippy --no-default-features --features "$KNOBS_ES2_CONFIG" --test gc_scene_kicks_tiled_rt
scope pvr
step "clippy  $KNOBS_POWERVR_CONFIG" cargo clippy --no-default-features --features "$KNOBS_POWERVR_CONFIG" --all-targets
step "test    $KNOBS_POWERVR_CONFIG (--lib, ${#KNOBS_POWERVR_TESTS[@]} knob tests by name)" \
  knobs_lib_tests "$KNOBS_POWERVR_CONFIG" "${KNOBS_POWERVR_TESTS[@]}"

# The STM32MP257F's GPU (`vivante-st`, Cargo.toml): the same back end built
# with ST's GCNANOULTRA31_VIP2 row as `vivante::profile::ACTIVE`. No row
# above has the feature, so they test the i.MX8MP's build; these lint it and
# run the library's tests with it (the GL core's line-width range and the
# back end's clamped wide-line width among them). The two profile files
# (ACTIVE is the ST row, the range is 1..16) declare their rows.
VIVANTE_ST_CONFIG="host-test,vivante-st,shaderc-online"
scope vivante
step "clippy  $VIVANTE_ST_CONFIG" cargo clippy --no-default-features --features "$VIVANTE_ST_CONFIG" --all-targets
step "test    $VIVANTE_ST_CONFIG (--lib)" \
  cargo_test --no-fail-fast --no-default-features --features "$VIVANTE_ST_CONFIG" --lib

# gl_FragDepth on the GC7000UL (plan #340, docs/notes/gl-fragdepth.md): the
# depth written, clamped, to r0.z with `viv.ps_depth_out_reg` 0 and
# `writes_depth` 1, the `gl_FragCoord` copy that keeps the pixel's depth a
# shader writes and reads, the written values run through the tests/common
# interpreter, and the early-Z rule's PE_DEPTH_CONFIG and RA_EARLY_DEPTH
# words (tests/es3_fragdepth_gc.rs); and the GC7000UL half of the nine dEQP
# fragdepth shapes (tests/es3_fragdepth_cases.rs; its V3D half runs in the
# V3D rows below). Compiles to nothing under report-es2.
scope vivante

# The Raspberry Pi 4's V3D (`gpu-v3d`). Its only shader back end is the
# in-process compiler and it has no offline table, so its one host
# configuration is the image's feature set plus `host-test` (lib.rs refuses
# every other). Linted with every target. Tested --lib, the GL suite
# (`gl::`, `testutil::`) included: TestGl::shader hands each named shader's
# GLSL ES 1.00 text (testutil::shader_source) to glShaderSource and
# glCompileShader, so the online compiler compiles it as it would an
# application's, and a shader it refuses fails the test with its log.
#
# Two things keep the row honest. The test count: at least V3D_MIN_TESTS must
# pass (2460 when the GL suite joined the row, 2026-09-29), so a filter or a
# cfg that drops a population turns the row red. And the ignored tests: each
# is printed with its reason, one line per test, and kept in
# build/check/v3d-ignored.txt (`ignored<TAB><test><TAB><reason>`), because
# an ignore nobody reads is a skip. Tests gated at compile time by GPU
# (`cfg(feature = "gpu-powervr")`, the
# PowerVR table's own values) are not in this binary and are not listed.
V3D_CONFIG="host-test,gpu-v3d,shaderc-online,no-shader-table"
V3D_MIN_TESTS=2460
V3D_IGNORED="build/check/v3d-ignored.txt"
v3d_lib_tests() {
  local out passed
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "$V3D_CONFIG" --lib 2>&1)
  local status=$?
  grep -m20 -E '^test result|FAILED|panicked' <<<"$out"
  mkdir -p "$(dirname "$V3D_IGNORED")" || return 1
  # "test <path> ... ignored, <reason>" (or no reason) -> one TSV row each
  printf '%s\n' "$out" | sed -nE \
    -e 's/^test ([^ ]+) \.\.\. ignored, (.*)$/ignored\t\1\t\2/p' \
    -e 's/^test ([^ ]+) \.\.\. ignored$/ignored\t\1\t(no reason given)/p' |
    sort > "$V3D_IGNORED" || return 1
  # The ignored population, by name, never silent: on fd 3, which the log
  # prints whatever the row's verdict (run_row).
  if [ -s "$V3D_IGNORED" ]; then
    echo "      $V3D_CONFIG: $(wc -l < "$V3D_IGNORED") ignored test(s), listed in $V3D_IGNORED:" >&3
    sed 's/^/      /' "$V3D_IGNORED" >&3
  fi
  [ "$status" -eq 0 ] || return 1
  passed=$(sed -nE '/^test result: ok\. ([0-9]+) passed.*/{s//\1/p;q;}' <<<"$out")
  if [ -z "$passed" ] || [ "$passed" -lt "$V3D_MIN_TESTS" ]; then
    echo "only ${passed:-no} test(s) passed; the row expects at least $V3D_MIN_TESTS"
    return 1
  fi
  # The summary's own ignored count must equal the rows written; if not, a
  # line format changed and the list is incomplete.
  local want got
  want=$(sed -nE '/^test result: ok\. .* ([0-9]+) ignored;.*/{s//\1/p;q;}' <<<"$out")
  got=$(wc -l < "$V3D_IGNORED")
  if [ "$want" != "$got" ]; then
    echo "the summary says ${want:-?} ignored, $V3D_IGNORED lists $got"
    return 1
  fi
}
scope v3d local
step "clippy  $V3D_CONFIG" cargo clippy --no-default-features --features "$V3D_CONFIG" --all-targets
step "test    $V3D_CONFIG (--lib, GL suite on the online compiler)" v3d_lib_tests
# Every integration test target of tests/ with the V3D feature set, not
# only the files the rows below name: a target that compiles only under
# gpu-v3d (or gates its cases on it) ran nowhere else. A change confined to
# tests/ (scope `tests`) reaches it too. Whole directory, so it does not
# narrow to TEST_TARGETS.
scope v3d tests
step "test    $V3D_CONFIG (every tests/ target)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --tests
# The Raspberry Pi 5's V3D 7.1 table (src/v3d/table71.rs) through the GL core,
# with the feature set its tests' headers name: `gpu-v3d71`, which no other
# row builds, so the row above compiles these targets empty. P9's acceptance
# c3 (the six gl_test cases against Mesa's gl_*.clif, every refusal named in
# docs/notes/v3d71-refusals.md; it includes tests/v3d71_table_cases.rs) and
# P10's textures and TFU mipmaps through the table (src/v3d/table71tex.rs).
# Both build driver/src/v3d/v3d_job71.c, v3d_tex71.c, v3d_tfu71.c and Mesa's
# tiler with the host C compiler (tests/v3d71_table_rig/mod.rs).
V3D71_CONFIG="host-test,gpu-v3d71,shaderc-online,no-shader-table"
# The same float render targets on the GC7000UL and the PowerVR as they are
# today (test-gc-half, gc-mrt16f-test, test-pvr-half): the render-target
# state, the RGBA16F-beside-another-draw-buffer path, and the PowerVR's 16F
# and R32F target words. The GC7000UL's RG16F row is #[ignore]d with its
# reason (the GC arm). Compiles to nothing under report-es2.
scope v3d
# The `msaa-fbo` feature (no effect yet) builds with each GPU's host
# configuration, so a later item that reads it starts from a tree that
# compiles.
msaa_fbo_builds() {
  local c
  for c in "$V3D_CONFIG" host-test,gpu-powervr,shaderc-online host-test,gpu-vivante,shaderc-online \
    host-test,gpu-mali,shaderc-online,no-shader-table; do
    cargo check --no-default-features --features "$c,msaa-fbo" --lib || return 1
  done
}
step "check   msaa-fbo on the four GPUs' host configurations" msaa_fbo_builds
# The `color-buffer-float` feature builds with each GPU's host
# configuration. Its test rows are the `color-buffer-float` rows above
# (tests/es3_color_buffer_float.rs and tests/es3_color_buffer_float_v3d.rs
# with the feature on): the claim lands on the V3D alone.
color_buffer_float_builds() {
  local c
  for c in "$V3D_CONFIG" host-test,gpu-powervr,shaderc-online host-test,gpu-vivante,shaderc-online \
    host-test,gpu-mali,shaderc-online,no-shader-table; do
    cargo check --no-default-features --features "$c,color-buffer-float" --lib || return 1
  done
}
step "check   color-buffer-float on the four GPUs' host configurations" color_buffer_float_builds
# The `pvr-instance-divisor` feature: PowerVR hardware instance divisors up to
# 0xffff (the back end's max_instance_divisor); inert on the other GPUs. It
# builds with each GPU's host configuration here; the PowerVR rows below
# clippy it and run its tests.
pvr_instance_divisor_builds() {
  local c
  for c in "$V3D_CONFIG" host-test,gpu-powervr,shaderc-online host-test,gpu-vivante,shaderc-online \
    host-test,gpu-mali,shaderc-online,no-shader-table; do
    cargo check --no-default-features --features "$c,pvr-instance-divisor" --lib || return 1
  done
}
step "check   pvr-instance-divisor on the four GPUs' host configurations" pvr_instance_divisor_builds
PVR_DIVISOR_CONFIG="host-test,gpu-powervr,shaderc-online,pvr-instance-divisor"
scope pvr
step "clippy  $PVR_DIVISOR_CONFIG" cargo clippy --no-default-features --features "$PVR_DIVISOR_CONFIG" --all-targets
step "test    $PVR_DIVISOR_CONFIG (--lib pvr::backend::)" \
  cargo_test --no-fail-fast --no-default-features --features "$PVR_DIVISOR_CONFIG" --lib pvr::backend::
scope v3d
V3D_ES2_CONFIG="$V3D_CONFIG,report-es2"
step "clippy  $V3D_ES2_CONFIG" cargo clippy --no-default-features --features "$V3D_ES2_CONFIG" --all-targets
# Its --lib row is declared in src/v3d/check.rows.
# Plan #360's ES 2.0 answers of the float colour targets (cbf-es2-test): the
# extensions and the storage refusals a report-es2 build must keep. Two of
# its tests are #[ignore]d with their reason: GL_EXT_color_buffer_half_float
# is claimed by every build today and pinned by tests/es2_report_guard.rs
# (plan #351's call, not this file's). The PowerVR's two report-es2
# configurations and the GC7000UL's online one run the file in their bulk
# test rows (CONFIGS); a GC7000UL build without the compiler and the V3D
# build (V3D_ES2_CONFIG) have no bulk row, so they run here.
scope v3d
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
# The rows the test files declare in their headers, one line per feature set
# (`//! gate: test <features> [every-declared] [also <scope>...]`,
# tools/check_rows.py, issue #25328): each runs its file in that feature set,
# under the scopes of the set (config_scopes) and any `also` scopes, and
# reached by a change of the target. So a row is added, changed or removed in
# its test file alone. When the collector refuses the tree, it runs as a row
# of its own: red, with its reasons.
if declared_rows=$(python3 -I tools/check_rows.py 2>/dev/null); then
  while IFS=$'\t' read -r kind features target form also; do
    [ "$kind" = test ] || continue
    config_scopes "$features"
    scope "$CONFIG_SCOPES${also:+ $also}"
    if [ "$form" = every-declared ]; then
      tests_row "$target"
      step "test    $features (tests/$target.rs, every declared test)" every_declared_test "$target" "$features"
    else
      step "test    $features (tests/$target.rs)" \
        cargo_test --no-fail-fast --no-default-features --features "$features" --test "$target"
    fi
  done <<< "$declared_rows"
else
  scope all
  step "tools   tools/check_rows.py: the rows the test files declare" python3 -I tools/check_rows.py
fi
# The NanoPC-T6's Mali-G610 (`gpu-mali`): its backend builds each frame in
# the OSAL's buffers and submits it through the Mali OSAL interface
# (src/osal/mali.rs; on the host, a mock of it), and its shader back end
# compiles only the triangle programs' shapes (src/mali/backend.rs,
# src/shaderc/online/mali/),
# so the GL suite the V3D
# row runs would fail here at every compile -- the milestone, not a
# regression (driver/docs/nanopc-t6-mali.md, L2 and L3), the reason the
# image rows above are built and not tested. The row lints every target
# with the feature set and runs the library's Mali tests by name: the
# generated descriptor packers (src/mali/genxml/v10.rs) against Mesa's own
# packers on the same 437 cases (mesa_tests, which builds Mesa's v10_pack.h
# from the vendored generator and needs python3 and cc), against the
# descriptors Mesa wrote on the board (board_tests: eight, and seven of a
# linear-layout run), the CS decoder on every word of two board traces and
# the frame builder against the board's whole frame (cs.rs, frame_tests.rs:
# 24 blocks and 51 words; the queue-init stream against the trace's first two
# words) and with our compiler's programs against that frame (every
# difference named), the backend over a mock of its OSAL (the submitted
# words, the buffers' VAs, slot reuse after the fence, the GL program from
# glCompileShader to the submit), each refusal and its message, the Valhall v10
# instruction table (src/shaderc/online/mali/isa/: the board's 132
# instructions and Mesa's 246 test vectors decoded, re-encoded byte-equal
# and described as Mesa 26.2.1 does, every one of the 365 variants through
# the encoder, the variant count against the XML), the backend's refusals,
# and the Valhall back end: tri, tri_varying and the triangle sample
# byte-equal to Mesa 26.2.1's shim programs (tools/mali/testdata/*.expect.json),
# the selector's population (testdata/sel_*) byte-equal too, the board's
# 25.0.7 differences pinned, every reachable gap reached by name (the filters are
# the `mali::` modules and the triangle sample's Mali test; a bare "mali"
# would also match every "normalize" test). The tests that pass must be the
# tests that MALI_TEST_SOURCES (tools/mali/gate.env) declare, so a test that
# stops being compiled, or a filter that stops matching, turns the row red.
MALI_CONFIG="host-test,gpu-mali,shaderc-online,no-shader-table"
# Where the Mali tests are declared is in tools/mali/gate.env, so a Mali
# change that adds a place reaches the mali scope only (this script is scope
# `all`).
MALI_GATE_ENV=tools/mali/gate.env
MALI_TEST_SOURCES=()
# shellcheck source=tools/mali/gate.env
[ -r "$MALI_GATE_ENV" ] && . "$MALI_GATE_ENV"
# mali_lib_tests, the row below. A directory under those sources that has a
# Cargo.toml is a part of the Mali code that is a crate of its own
# (docs/notes/crate-split-plan.md): its tests are not the library's binary's
# (declared_tests leaves them out of the library's sources) but its own
# `--lib` binary's, which this row runs too, with the package's directory as
# its declared source. The crates read no feature, so they are built without
# one.
mali_lib_tests() {
  local out s m dir pkg bad=0
  [ "${#MALI_TEST_SOURCES[@]}" -gt 0 ] ||
    { echo "no MALI_TEST_SOURCES: $MALI_GATE_ENV is missing or does not set it"; return 1; }
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "$MALI_CONFIG" --lib \
    mali:: the_triangle_sample_shaders_build_on_the_mali 2>&1) ||
    { grep -m20 -E '^test result|FAILED|panicked' <<<"$out"; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  printf '%s\n' "$out" | tests_as_declared "${MALI_TEST_SOURCES[@]}" ||
    { echo "the Mali tests that passed are not the tests declared in MALI_TEST_SOURCES ($MALI_GATE_ENV)"; return 1; }
  for s in "${MALI_TEST_SOURCES[@]}"; do
    [ -d "$s" ] || continue
    while IFS= read -r m; do
      dir=${m%/Cargo.toml}
      pkg=$(sed -n 's/^name = "\([^"]*\)"$/\1/p' "$m" | head -1)
      [ -n "$pkg" ] || { echo "$m: no package name"; bad=1; continue; }
      out=$(cargo_test --libtest --no-fail-fast -p "$pkg" --lib 2>&1) ||
        { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20; bad=1; continue; }
      printf '%s\n' "$out" | grep -E '^test result' | sed "s/^/$pkg: /"
      printf '%s\n' "$out" | tests_as_declared "$dir" ||
        { echo "the tests of $pkg that passed are not the tests declared in $dir"; bad=1; }
    done < <(find "$s" -mindepth 2 -name Cargo.toml | LC_ALL=C sort)
  done
  return "$bad"
}
# mali_known_failures <set> <cargo_test argument>...: run cargo_test (libtest)
# and judge its log by the lines of <set> in tools/mali/known-failures.txt
# (tools/mali/known-failures.sh says how: a failure the list does not have is
# red, and so is a listed test that passed). A test outside what the Mali
# does today is not listed: it says so itself
# (`cfg_attr(feature = "gpu-mali", ignore = ...)`).
mali_known_failures() {
  local set=$1
  shift
  cargo_test --libtest "$@" 2>&1 | tools/mali/known-failures.sh "$set"
}
scope mali local
step "clippy  $MALI_CONFIG" cargo clippy --no-default-features --features "$MALI_CONFIG" --all-targets
step "test    $MALI_CONFIG (--lib mali::, every declared test: packers and ISA vs Mesa and the board)" mali_lib_tests
# The rest of the library in the Mali feature set: the GL core's tests on the
# Mali back end and the shader compiler's. The `mali::` tests and the triangle
# sample's Mali test are left to the row above, so none runs twice (libtest's
# --skip is the same substring match as that row's filters).
step "test    $MALI_CONFIG (--lib, every test but the mali:: ones, failures as tools/mali/known-failures.txt)" \
  mali_known_failures lib --no-fail-fast --no-default-features --features "$MALI_CONFIG" --lib \
    -- --skip mali:: --skip the_triangle_sample_shaders_build_on_the_mali
# Every integration test target of tests/ in the Mali feature set and in its
# report-es2 twin, as the V3D's row: a tests/ file that holds code in these
# sets runs with no row of its own, and the tests of the other back ends'
# files that the Mali builds run on it too (issue #11376). The rows the Mali
# test files declare (one per file and feature set) stay: each says which
# file failed and is what a change of the file alone reaches, and their
# binaries are these rows' (built once). They are not in the --local set:
# these two rows run the same tests there. A file that needs one more
# feature (`msaa-fbo`) is not reached here and keeps its own row. The
# tests/mali_deqp_*.rs files #[ignore] the references the compiler still
# refuses and pin the refusal text in one test of each file, so these rows
# compare failures, not the ignored count (tests_as_declared wants none
# ignored). A change confined to tests/ (scope `tests`) reaches them too;
# whole directory, so they do not narrow to TEST_TARGETS.
scope mali local tests
step "test    $MALI_CONFIG (every tests/ target, failures as tools/mali/known-failures.txt)" \
  mali_known_failures tests --no-fail-fast --no-default-features --features "$MALI_CONFIG" --tests
step "test    $MALI_CONFIG,report-es2 (every tests/ target, failures as tools/mali/known-failures.txt)" \
  mali_known_failures tests-es2 --no-fail-fast --no-default-features --features "$MALI_CONFIG,report-es2" --tests
scope mali local
# tools/mali/route.sh measure over the reference directory: the tool runs
# and gives one row per pair (it compares the two counts itself). The rows
# are not judged here: the landing rules are `compare` of two trees.
mali_route_measure() {
  local out
  out=$(tools/mali/route.sh measure tools/mali/testdata) || return 1
  printf '%s\n' "$out" | cut -f2 | LC_ALL=C sort | uniq -c
}
step "run     mali route.sh measure on tools/mali/testdata (one row per pair)" mali_route_measure
# The Mali's shader NIR compile path in the product (the crate feature
# mali-shader-nir, docs/notes/mali-shader-nir.md section 7.4): clippy of
# that feature set. Its test rows, the hook's rules and the path's stack
# bound (tests/mali_shader_nir.rs) and the stack bound of a whole compile and
# link with the path in it (tests/mali_locals.rs), are declared in those
# files. The library's mali:: tests stay the feature-off row's: they pin the
# old path's verdicts on a stage alone, which a stage in the path's class no
# longer gives at its compile.
step "clippy  $MALI_CONFIG,mali-shader-nir" \
  cargo clippy --no-default-features --features "$MALI_CONFIG,mali-shader-nir" --all-targets
# The corpus differential (tools/mali/corpus_diff.py, issue #11252): our side,
# tests/mali_corpus_diff.rs, checks itself on committed references (its row
# is in its header); this is the tool's self-test without Mesa or the CTS:
# the pairing of single shaders and their partners, the dEQP and glmark2
# inputs, the verdicts and the summary, and the tool as a command on four
# committed programs (it runs the Rust test on them); 9 planned tests.
mali_corpus_diff_selftest() {
  local out
  out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_corpus_diff.py 2>&1) ||
    { printf '%s\n' "$out" | tail -30; return 1; }
  printf '%s\n' "$out" | tail -4
  grep -q '^Ran 9 tests in ' <<<"$out" || { echo "corpus_diff: not the 9 planned tests"; return 1; }
}
step "run     mali corpus_diff self-test (four committed programs, no Mesa)" mali_corpus_diff_selftest
# src/mali/genxml/v10.rs and v10_cases.rs are what tools/mali/gen_pack_rs.py
# makes from the vendored v10.xml, byte for byte (third_party/mesa-26.2.1/UPSTREAM,
# "Used by"); a failing generator prints nothing and so differs too.
mali_generated_regenerate() {
  local x=third_party/mesa-26.2.1/src/panfrost/genxml/v10.xml
  PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_pack_rs.py rust "$x" | cmp - src/mali/genxml/v10.rs || return 1
  PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_pack_rs.py cases "$x" | cmp - src/mali/genxml/v10_cases.rs
}
scope mali
step "gen     src/mali/genxml == tools/mali/gen_pack_rs.py on third_party v10.xml" mali_generated_regenerate
# src/shaderc/online/mali/isa/v10.rs is what tools/mali/gen_isa_rs.py makes
# from the vendored isa-v9-v14.xml and valhall/ISA.xml, byte for byte (the
# same UPSTREAM "Used by"); the generator exits 1 with no output on any
# table it cannot vouch for, which differs too.
mali_isa_regenerate() {
  local c=third_party/mesa-26.2.1/src/panfrost/compiler
  PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_isa_rs.py "$c/kraid/isa-v9-v14.xml" "$c/bifrost/valhall" |
    cmp - src/shaderc/online/mali/isa/v10.rs
}
scope mali
step "gen     src/shaderc/online/mali/isa/v10.rs == tools/mali/gen_isa_rs.py on third_party" mali_isa_regenerate

# The V3D job builder's and textures' byte-for-byte checks against Mesa
# (tools/v3d/cl_golden.c, job_check.c, tex_check) run below against the Mesa
# sources vendored in third_party/mesa-26.2.1 (built by tools/v3d/mesa_ref.sh);
# MESA_V3D_TREE optionally names a built Mesa tree to compare against instead.
# The host C checks that need no Mesa build are rows of the check.rows files
# beside them (tools/host_c_check.sh).
#
# driver/src/v3d includes Mesa's generated packers and Mesa's texture tiling
# (driver/src/v3d/generated/, what Mesa's generators make), which include the
# Mesa headers vendored unmodified in third_party/.
v3d_inc=(-Idriver/src/v3d -Idriver/src/v3d/generated -Ithird_party/mesa-26.2.1/src/broadcom
  -Ithird_party/mesa-26.2.1/src -Ithird_party/mesa-26.2.1/include)
if command -v cc >/dev/null 2>&1; then
  # driver/src/v3d/generated/ is what Mesa's own generators make from the
  # vendored inputs, byte for byte, with the commands of Mesa's meson files
  # (driver/src/v3d/v3d_cl.h, v3d_tiling_mesa.c); u_format_table.py needs
  # PyYAML, as Mesa's build does. And every vendored file is the upstream
  # file (third_party/*/UPSTREAM).
  v3d_generated_regenerate() {
    local m=third_party/mesa-26.2.1/src g=driver/src/v3d/generated
    PYTHONDONTWRITEBYTECODE=1 python3 "$m/broadcom/cle/gen_pack_header.py" \
      "$m/broadcom/cle/v3d_packet.xml" 42 | cmp - "$g/v3d_packet_v42_pack.h" || return 1
    PYTHONDONTWRITEBYTECODE=1 python3 "$m/util/format/u_format_table.py" \
      "$m/util/format/u_format.yaml" --enums | cmp - "$g/util/format/u_format_gen.h"
  }
  scope v3d
  step "gen     driver/src/v3d/generated == Mesa's generators on third_party" v3d_generated_regenerate
  # driver/src/pvr/generated/csbgen/rogue/ is what Mesa's csbgen makes from
  # the vendored XML, byte for byte, with the command of Mesa's
  # src/imagination/csbgen/rogue/meson.build; every header there has its XML.
  pvr_generated_regenerate() {
    local m=third_party/mesa-26.2.1/src/imagination/csbgen g=driver/src/pvr/generated/csbgen/rogue h n
    for h in "$g"/*.h; do
      n=$(basename "$h" .h)
      PYTHONDONTWRITEBYTECODE=1 python3 "$m/gen_pack_header.py" "$m/rogue/$n.xml" | cmp - "$h" || return 1
    done
  }
  scope pvr
  step "gen     driver/src/pvr/generated == Mesa's csbgen on third_party" pvr_generated_regenerate
  upstream_files_unmodified() {
    local u
    for u in third_party/*/UPSTREAM; do
      (cd "${u%/UPSTREAM}" && awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $1 "  " $2}' UPSTREAM | sha256sum --quiet -c -) || return 1
    done
  }
  scope all
  step "sha256  third_party files are the upstream files (UPSTREAM)" upstream_files_unmodified
  # The Zephyr files driver/ carries for the Raspberry Pi Zero 2 W (the board,
  # the BCM2710 SoC, its interrupt controllers; driver/UPSTREAM.zephyr-rpi_zero_2w)
  # are the upstream files plus the recorded patches and nothing else: on a
  # copy, the patches reversed (last first, exact context) give every listed
  # hash, and the patches directory holds exactly the patches the record
  # lists. git apply, outside any repository (the copy's parent is a ceiling),
  # reverses them: git is on every gate host, patch(1) need not be.
  carried_zephyr_files_upstream() {
    local u="$PWD/driver/UPSTREAM.zephyr-rpi_zero_2w" t f p listed present
    listed=$(grep -oE 'patches/zephyr-rpi_zero_2w/[0-9]{4}-[^ ]+\.patch' "$u" | sort -u)
    present=$(cd driver && ls patches/zephyr-rpi_zero_2w/*.patch | sort)
    [ "$listed" = "$present" ] || {
      echo "driver/patches/zephyr-rpi_zero_2w/ and the patches: of $u differ:"
      diff <(echo "$listed") <(echo "$present")
      return 1
    }
    t=$(mktemp -d "$PWD/build/check/carried-zephyr.XXXXXX") || return 1
    for f in $(awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $2}' "$u"); do
      mkdir -p "$t/${f%/*}" && cp "driver/$f" "$t/$f" || { rm -rf "$t"; return 1; }
    done
    for p in $(sort -r <<<"$listed"); do
      GIT_CEILING_DIRECTORIES="${t%/*}" git -C "$t" apply -R -p1 "$PWD/driver/$p" ||
        { echo "driver/$p does not reverse on the carried files"; rm -rf "$t"; return 1; }
    done
    (cd "$t" && awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $1 "  " $2}' "$u" | sha256sum --quiet -c -) ||
      { rm -rf "$t"; return 1; }
    rm -rf "$t"
  }
  scope drivers
  step "sha256  driver/ Zephyr files for rpi_zero_2w are upstream's plus the recorded patches" \
    carried_zephyr_files_upstream
  # The TI/Img DDK's RGXStart / RGXStop and firmware image loader
  # (rgxstartstop.c, rgxfwimageutils.c, compiled through driver/compat exactly
  # as the board's build does) on our rgxlayer (driver/rust, feature pvr, built
  # for the host) with a recording register bus (tools/pvr/rgxlayer_check.c):
  # every feature/erratum/value answer = the configuration headers, the image
  # placement = the former loader's, and the start sequence's difference from
  # the one the driver used before = tools/pvr/rgxstart/rgxstart.diff, the stop
  # sequence = rgxstop.trace (tools/pvr/rgxstart/README.md explains each).
  # The host's precompiled core names the personality routine, which the two
  # harnesses define as `rust_eh_personality`. Nightlies from 2026-10 name it
  # v0-mangled (`_RNv..._7___rustc19rust_eh_personality`, the hash per
  # toolchain): that name is linked to the harness's routine. $1: the archive.
  pvr_eh_personality_alias() {
    local s
    s=$(nm -u "$1" 2>/dev/null | grep -oE '_R[0-9A-Za-z_]+rust_eh_personality$' | sort -u | head -1)
    [ -z "$s" ] || echo "-Wl,--defsym=$s=rust_eh_personality"
  }
  pvr_rgxlayer_check() {
    local out d=build/pvr-check/rgxlayer a=build/pvr-check/rgx-target/debug/libyakogl_drivers.a
    mkdir -p "$d" || return 1
    cargo build -q -p yakogl-drivers --features pvr --target-dir build/pvr-check/rgx-target || return 1
    # shellcheck disable=SC2046  # the flags are one word each
    cc -std=gnu11 -O1 -Wall -Wextra -Werror -DTEE_DDK $(driver/tools/offsetof/ddk-cflags.sh) \
      -Idriver/rust/include tools/pvr/rgxlayer_check.c driver/compat/pvr_rgxstartstop.c \
      driver/compat/pvr_rgxfwimageutils.c driver/compat/pvr_rgxlayer_log.c \
      driver/compat/pvr_rgxlayer_check.c "$a" $(pvr_eh_personality_alias "$a") \
      -o build/pvr-check/rgxlayer_check || return 1
    out=$(build/pvr-check/rgxlayer_check "$d") || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^rgxlayer_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "rgxlayer_check exited 0 without its result line"
      return 1
    }
    diff -u --label main-38438f4d.trace --label rgxstart.trace \
      tools/pvr/rgxstart/main-38438f4d.trace "$d/rgxstart.trace" > "$d/rgxstart.diff"
    cmp -s tools/pvr/rgxstart/rgxstart.diff "$d/rgxstart.diff" || {
      echo "RGXStart's sequence moved: its diff from the former one is not tools/pvr/rgxstart/rgxstart.diff"
      diff tools/pvr/rgxstart/rgxstart.diff "$d/rgxstart.diff" | head -20
      return 1
    }
    cmp -s tools/pvr/rgxstart/rgxstop.trace "$d/rgxstop.trace" || {
      echo "RGXStop's sequence moved"
      diff tools/pvr/rgxstart/rgxstop.trace "$d/rgxstop.trace" | head -20
      return 1
    }
  }
  scope pvr drivers
  uses w:rgx-target
  step "run     pvr rgxlayer_check (DDK RGXStart/RGXStop/image loader on the Rust rgxlayer)" pvr_rgxlayer_check
  # The PowerVR kernel side in Rust (driver/rust/src/gpu/pvr: mem, mmu, ccb,
  # freelist, fwinit, render; docs/source-form.md step 7): every layout
  # number it uses against the vendored DDK headers (km_check pins ->
  # pins_check, one _Static_assert each, plus the alignment-check table and
  # the MH tag names), and its scenarios on a recording platform
  # (tools/pvr/km/scenario.h) whose records must hash to tools/pvr/km/
  # records.sha256: the records of the C it replaced (record_c.sh, cut out of
  # origin/main 674ea1cf), and fwinit-step7 for the DDK sizes
  # (fwinit-step7.diff), and render-pr (the partial-render knob on, Rust
  # only). tools/pvr/km/README.md explains each.
  pvr_km_check() {
    local out d=build/pvr-check/km s a=build/pvr-check/rgx-target/debug/libyakogl_drivers.a
    mkdir -p "$d" || return 1
    row_private build/pvr-check/rgx-target # this row is its last reader
    cargo build -q -p yakogl-drivers --features pvr --target-dir build/pvr-check/rgx-target || return 1
    # shellcheck disable=SC2046  # the flag is one word
    cc -std=gnu11 -O1 -Wall -Wextra -Werror -Idriver/rust/include -Itools/pvr/km -Idriver/src \
      tools/pvr/km/km_check.c "$a" $(pvr_eh_personality_alias "$a") \
      -o "$d/km_check" || return 1
    "$d/km_check" pins > "$d/rust_pins.h" || return 1
    # shellcheck disable=SC2046  # the flags are one word each
    cc -std=gnu11 -Wall -Wextra -Werror $(driver/tools/offsetof/ddk-cflags.sh) -I"$d" \
      tools/pvr/km/pins_check.c -o "$d/pins_check" || return 1
    out=$("$d/pins_check") || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^pins_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "pins_check exited 0 without its result line"
      return 1
    }
    for s in mem ccb; do
      "$d/km_check" "$s" > "$d/$s-674ea1cf.rec" || return 1
    done
    "$d/km_check" fwinit-former > "$d/fwinit-674ea1cf.rec" || return 1
    "$d/km_check" fwinit > "$d/fwinit-step7.rec" || return 1
    for s in render render-verbose; do
      "$d/km_check" "$s" > "$d/$s.rec" || return 1
      python3 tools/pvr/km/rec_normalize.py < "$d/$s.rec" > "$d/$s-674ea1cf.norm" || return 1
    done
    # render-pr: the partial-render knob on, Rust only (no C counterpart)
    "$d/km_check" render-pr > "$d/render-pr.rec" || return 1
    python3 tools/pvr/km/rec_normalize.py < "$d/render-pr.rec" > "$d/render-pr.norm" || return 1
    "$d/km_check" render-pr-zs > "$d/render-pr-zs.rec" || return 1
    python3 tools/pvr/km/rec_normalize.py < "$d/render-pr-zs.rec" > "$d/render-pr-zs.norm" || return 1
    cp tools/pvr/km/records.sha256 "$d/" || return 1
    (cd "$d" && sha256sum --quiet -c records.sha256) || {
      echo "a kernel-side record moved: tools/pvr/km/README.md says how to diff it against the C"
      return 1
    }
  }
  uses w:rgx-target
  step "run     pvr km_check (the Rust kernel side = the C it replaced; layouts = the DDK headers)" pvr_km_check
  # The textures are RUN against Mesa 26.2.1, not only compiled: layout,
  # tiling, glTexSubImage2D boxes, the format table, every GL ES 2.0 sampler
  # and the P0/P1 words (tools/v3d/tex_check.c; tools/v3d/tex_check.sh builds
  # it into build/v3d-check/). Nothing but the repo is needed: the Mesa
  # sources vendored in third_party/mesa-26.2.1 are built into
  # build/v3d-check/mesa/ by tools/v3d/mesa_ref.sh. MESA_V3D_TREE, a Mesa tree
  # with build-v3d (tools/v3d/README.md), compares against that tree instead;
  # set and not a Mesa tree (no build-v3d), the rows are one gap naming MESA_V3D_TREE. The row also requires
  # the result line itself, so a run that printed no count cannot pass.
  v3d_mesa_tree=${MESA_V3D_TREE:-}
  v3d_tex_check() {
    local out status
    out=$(tools/v3d/tex_check.sh 2>&1)
    status=$?
    grep -m20 -E 'FAIL|checks run|boxes stored|no Mesa tree|error' <<<"$out"
    if [ "$status" -ne 0 ]; then
      # No result line: the build stopped (the reference, the shim or the
      # link). The filter above keeps only `collect2: error`, so the end of
      # the whole output goes into the log: it names the file.
      grep -q 'checks run' <<<"$out" || printf '%s\n' "$out" | tail -n 20
      return 1
    fi
    printf '%s\n' "$out" |
      grep -qE '^tex_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "tex_check exited 0 without its result line"
      return 1
    }
  }
  # cl_golden (v3d_cl.h's checked packers against the packers of Mesa's own
  # build, which cl_golden_mesa.c compiles apart) and job_check
  # (the job builder through Mesa's CLE decoder) against the same tree, each
  # built with the command in its own header comment, into build/v3d-check/.
  # job_check writes a Mesa log file into TMPDIR, so TMPDIR is under build/.
  # The row requires the program's own "N <what> run (planned N), 0 failed".
  # v3d_mesa_run <name> <what> <cc arguments, without -o>
  v3d_mesa_run() {
    local name=$1 what=$2 out status
    shift 2
    local dir=build/v3d-check
    mkdir -p "$dir/tmp" || return 1
    if ! "$@" -o "$dir/$name" >"$dir/$name.build.log" 2>&1; then
      tail -20 "$dir/$name.build.log"
      return 1
    fi
    out=$(TMPDIR="$PWD/$dir/tmp" "$dir/$name" 2>&1)
    status=$?
    grep -m20 -E "FAIL|$what run" <<<"$out"
    [ "$status" -eq 0 ] || return 1
    printf '%s\n' "$out" |
      grep -qE "^$name: ([0-9]+) $what run \(planned \1\), 0 failed\$" || {
      echo "$name exited 0 without its result line"
      return 1
    }
  }
  scope v3d
  if [ -z "$v3d_mesa_tree" ]; then
    v3d_ref=build/v3d-check/mesa
    uses w:v3d-mesa
    step "build   v3d mesa reference (tools/v3d/mesa_ref.sh)" tools/v3d/mesa_ref.sh
    uses w:v3d-mesa
    step "run     v3d tex_check (against Mesa 26.2.1)" v3d_tex_check
    v3d_mt=third_party/mesa-26.2.1
    uses w:v3d-mesa
    step "run     v3d cl_golden (against Mesa 26.2.1)" v3d_mesa_run cl_golden cases \
      cc -O1 -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$v3d_mt/src" -I"$v3d_mt/include" \
      -I"$v3d_mt/src/broadcom" -I"$v3d_ref/gen" "${v3d_inc[@]}" \
      tools/v3d/cl_golden.c tools/v3d/cl_golden_mesa.c -lm
    uses w:v3d-mesa
    step "run     v3d job_check (against Mesa 26.2.1)" v3d_mesa_run job_check checks \
      cc -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$v3d_mt/src" -I"$v3d_mt/include" \
      -I"$v3d_mt/src/broadcom" -I"$v3d_ref/gen" "${v3d_inc[@]}" \
      tools/v3d/job_check.c \
      driver/src/v3d/v3d_job.c driver/src/v3d/v3d_frame.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      "$v3d_ref/libmesa_ref.a" -lexpat -lz -lm -lpthread
  elif [ -d "$v3d_mesa_tree/build-v3d" ]; then
    uses w:v3d-mesa
    step "run     v3d tex_check (against Mesa 26.2.1)" v3d_tex_check
    v3d_mb=$v3d_mesa_tree/build-v3d
    uses w:v3d-mesa
    step "run     v3d cl_golden (against Mesa 26.2.1)" v3d_mesa_run cl_golden cases \
      cc -O1 -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$v3d_mesa_tree/src" -I"$v3d_mesa_tree/include" \
      -I"$v3d_mesa_tree/src/broadcom" -I"$v3d_mb/src/broadcom" -I"$v3d_mb/src" "${v3d_inc[@]}" \
      tools/v3d/cl_golden.c tools/v3d/cl_golden_mesa.c -lm
    uses w:v3d-mesa
    step "run     v3d job_check (against Mesa 26.2.1)" v3d_mesa_run job_check checks \
      cc -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$v3d_mesa_tree/src" -I"$v3d_mesa_tree/include" \
      -I"$v3d_mesa_tree/src/broadcom" -I"$v3d_mb/src/broadcom" -I"$v3d_mb/src" "${v3d_inc[@]}" \
      tools/v3d/job_check.c \
      driver/src/v3d/v3d_job.c driver/src/v3d/v3d_frame.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      "$v3d_mb/src/broadcom/libbroadcom_v3d.a" "$v3d_mb/src/broadcom/cle/libbroadcom_cle.a" \
      "$v3d_mb/src/broadcom/libv3d_neon.a" "$v3d_mb/src/util/libmesa_util.a" \
      -lexpat -lz -lzstd -lm -lpthread
  else
    gap "v3d tex_check, cl_golden, job_check: MESA_V3D_TREE='$v3d_mesa_tree' has no build-v3d (see tools/v3d/README.md; unset MESA_V3D_TREE for the reference build): the V3D texture and CL packers were NOT compared with Mesa"
  fi
  # The V3D 7.1 (Raspberry Pi 5) host checks: tools/v3d/check71.sh runs each
  # script of tools/v3d/check71.d (its README is the convention). Exit 77 is a
  # missing input (it prints `gap: <names>`): the row is a gap, not a pass and
  # not a failure of the code; the marker file tells run_row.
  v3d71_checks() {
    local status
    tools/v3d/check71.sh
    status=$?
    [ "$status" -eq 77 ] && : > "$ROWS/$ROW_SEQ.gap"
    return "$status"
  }
  # The scripts build the same reference (tools/v3d/mesa_ref.sh rewrites
  # build/v3d-check/mesa in place), so the row is in the v3d rows' lane.
  scope v3d71
  uses w:v3d-mesa
  step "run     v3d71 host checks (tools/v3d/check71.sh)" v3d71_checks
  # pan_shc, the Mali-G610 reference shader tool (tools/mali/README-pan_shc.md),
  # built from this checkout inside MESA_PAN_TREE (a Mesa 26.2.1 tree made by
  # tools/mali/build_pan_shc.sh) and run on the board's two reference programs
  # (tools/mali/testdata/tri*.vert/.frag). Each program region must be
  # byte-equal to what Mesa 26.2.1's own GL driver made for the same source on
  # drm-shim (tools/mali/testdata/*.expect.json, by tools/mali/drm_shim_ref.sh
  # and pan_ref_diff.py extract). The row requires pan_shc's build line, no
  # compiler warning in its sources, a build line equal to
  # `pan_shc: build <git describe of this checkout> mesa 26.2.1`, and
  # pan_ref_diff's count line for both programs: 5 regions compared, 0 differ. Without MESA_PAN_TREE the row is
  # a gap. glslangValidator is GLSLANG (default: on PATH).
  pan_shc_check() {
    # every variable local: run_row, which calls this, keeps its row number in n
    local dir=build/mali-check p out n total=0 want got
    mkdir -p "$dir" || return 1
    # The tree at MESA_PAN_TREE is shared by every checkout on the host, and
    # --update copies THIS checkout's pan_shc sources into it and rebuilds
    # there; two gates at once (two worktrees, 2026-10-19) raced Meson's
    # regeneration ("Some other Meson process is already using this build
    # directory") and each other's build line. One gate at a time in it:
    # the lock is held from the update through the last pan_shc run.
    exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || return 1
    flock 8 || { echo "pan_shc: cannot lock $MESA_PAN_TREE/build-pan"; return 1; }
    if ! tools/mali/build_pan_shc.sh --update "$MESA_PAN_TREE" >"$dir/build.log" 2>&1; then
      tail -20 "$dir/build.log"
      return 1
    fi
    if grep -E 'pan_shc/[^ ]*\.[ch]:[0-9]+:[0-9]+: (warning|error)' "$dir/build.log"; then
      echo "pan_shc: the compiler warned on pan_shc's sources"
      return 1
    fi
    for p in tri tri_varying; do
      PAN_SHC=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc python3 tools/mali/glsl2pan.py \
        "tools/mali/testdata/$p.vert" "tools/mali/testdata/$p.frag" >"$dir/$p.json" 2>"$dir/$p.disasm" || {
        tail -5 "$dir/$p.disasm"
        return 1
      }
      # the build line must name THIS checkout (a stale tree built from another
      # commit prints another describe) and the Mesa the references come from
      want="pan_shc: build $(git describe --always --dirty 2>/dev/null || echo unknown) mesa 26.2.1"
      got=$(head -1 "$dir/$p.json")
      [ "$got" = "$want" ] || { echo "$p: build line '$got', expected '$want'"; return 1; }
      echo "$got"
      out=$(python3 tools/mali/pan_ref_diff.py diff "$dir/$p.json" "$dir/$p.disasm" \
        --expect "tools/mali/testdata/$p.expect.json") || { printf '%s\n' "$out"; return 1; }
      printf '%s\n' "$out" | grep -v '^pan_shc: build '
      n=$(printf '%s\n' "$out" | sed -n 's/^pan_ref_diff: \([0-9]*\) region(s) compared, 0 differ or missing$/\1/p')
      [ -n "$n" ] || { echo "$p: no pan_ref_diff count line"; return 1; }
      total=$((total + n))
    done
    [ "$total" -eq 5 ] || { echo "pan_shc: $total regions compared, 5 planned"; return 1; }
    echo "pan_shc: 5 regions compared (planned 5), 0 differ"
    # The blend shader references (README-pan_shc.md "Blend shaders"):
    # pan_shc --blend on every key of blend_deqp.words, blend_random.sha,
    # blend_u32.words and blend_min_f32.words gives their bytes again, and
    # blend_nir_rules.rs is what gen_blend_nir_rules.py makes from this
    # tree's NIR algebraic rules.
    local shc=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc
    python3 -I tools/mali/blend_deqp_ref.py list | "$shc" --blend >"$dir/blend_deqp.json" 2>/dev/null &&
      python3 -I tools/mali/blend_deqp_ref.py words "$dir/blend_deqp.json" | cmp - tools/mali/testdata/blend_deqp.words ||
      { echo "pan_shc --blend: not blend_deqp.words"; return 1; }
    python3 -I tools/mali/blend_deqp_ref.py random | "$shc" --blend >"$dir/blend_random.json" 2>/dev/null &&
      python3 -I tools/mali/blend_deqp_ref.py digest "$dir/blend_random.json" | cmp - tools/mali/testdata/blend_random.sha ||
      { echo "pan_shc --blend: not blend_random.sha"; return 1; }
    python3 -I tools/mali/blend_deqp_ref.py u32 | "$shc" --blend >"$dir/blend_u32.json" 2>/dev/null &&
      python3 -I tools/mali/blend_deqp_ref.py u32words "$dir/blend_u32.json" | cmp - tools/mali/testdata/blend_u32.words ||
      { echo "pan_shc --blend: not blend_u32.words"; return 1; }
    python3 -I tools/mali/blend_deqp_ref.py min_f32 | "$shc" --blend >"$dir/blend_min_f32.json" 2>/dev/null &&
      python3 -I tools/mali/blend_deqp_ref.py lines "$dir/blend_min_f32.json" | cmp - tools/mali/testdata/blend_min_f32.words ||
      { echo "pan_shc --blend: not blend_min_f32.words"; return 1; }
    echo "pan_shc --blend: blend_deqp.words, blend_random.sha, blend_u32.words and blend_min_f32.words made again, byte-equal"
    exec 8>&-
    PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_blend_nir_rules.py "$MESA_PAN_TREE" |
      cmp - src/shaderc/online/mali/blend_nir_rules.rs ||
      { echo "blend_nir_rules.rs: not what gen_blend_nir_rules.py makes from MESA_PAN_TREE"; return 1; }
    echo "blend_nir_rules.rs == gen_blend_nir_rules.py on MESA_PAN_TREE"
  }
  # pan_ref_diff.py and ref_cases.py without a Mesa tree: the committed
  # pan_shc outputs (testdata/pan_shc-out) against the committed expect.json
  # (exit 0), mutated copies of it (exit 1), the board's traces and the case
  # list's syntax. The test asserts the 11 tests it plans.
  pan_ref_diff_selftest() {
    local out
    out=$(python3 tools/mali/test_pan_ref_diff.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 11 tests in ' <<<"$out" || { echo "pan_ref_diff: not the 11 planned tests"; return 1; }
  }
  scope mali
  # sweep_passsets.py (sweep PASS sets across board records, corpus
  # verdicts between revisions) on synthetic records; 25 planned tests.
  sweep_passsets_selftest() {
    local out
    out=$(python3 -I tools/mali/test_sweep_passsets.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 25 tests in ' <<<"$out" || { echo "sweep_passsets: not the 25 planned tests"; return 1; }
  }
  # sweep-shrink-selftest.py (the --delta records ordered by run date, so
  # no SHRINK; plan #367 sweep-shrink-fix) on synthetic records; 13 tests.
  sweep_shrink_selftest() {
    local out
    out=$(python3 -I tools/mali/sweep-shrink-selftest.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 13 tests in ' <<<"$out" || { echo "sweep_shrink: not the 13 planned tests"; return 1; }
  }
  # valhall_src_info.py (Mesa's valhall.c table as the facts the Mali
  # test compares bir.rs with) on small tables written in the test: it reads
  # the table's layout in full or fails naming the line; 7 planned tests.
  valhall_src_info_selftest() {
    local out
    out=$(python3 -I tools/mali/test_valhall_src_info.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 7 tests in ' <<<"$out" || { echo "valhall_src_info: not the 7 planned tests"; return 1; }
  }
  # route_cells.py (tools/mali/route.sh compare: the two landing rules of
  # the product route, main -> tip) on synthetic rows; 8 planned tests.
  route_cells_selftest() {
    local out
    out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_route_cells.py 2>&1) ||
      { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 8 tests in ' <<<"$out" || { echo "route_cells: not the 8 planned tests"; return 1; }
  }
  # The shader NIR's constant folds (snir/fold.rs) against Mesa's: the
  # vectors tools/mali/nir_fold_vectors.sh makes with MESA_PAN_TREE's own
  # nir_eval_const_opcode (its build-pan libraries, so under the pan_shc
  # row's lock) are the committed tools/mali/testdata/nir_fold_vectors.txt,
  # byte for byte; the Rust test that folds them all is in the Mali test
  # row. Then the translator's tests (test_gen_nir_folds.py); `OK` alone, so
  # none skipped. fold.rs itself is compared by the snir tables row.
  snir_fold_vectors_check() {
    local dir=build/mali-check/snir-fold out
    mkdir -p "$dir" || return 1
    exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || return 1
    flock 8 || { echo "nir_fold_vectors: cannot lock $MESA_PAN_TREE/build-pan"; return 1; }
    TMPDIR=$PWD/$dir tools/mali/nir_fold_vectors.sh "$MESA_PAN_TREE" >"$dir/nir_fold_vectors.txt" || { exec 8>&-; return 1; }
    exec 8>&-
    cmp "$dir/nir_fold_vectors.txt" tools/mali/testdata/nir_fold_vectors.txt ||
      { echo "nir_fold_vectors.txt: not what nir_fold_vectors.sh makes from MESA_PAN_TREE"; return 1; }
    echo "nir_fold_vectors.txt == nir_fold_vectors.sh on MESA_PAN_TREE ($(grep -vc '^#' "$dir/nir_fold_vectors.txt") cases)"
    out=$(PYTHONDONTWRITEBYTECODE=1 MESA_PAN_TREE=$MESA_PAN_TREE python3 -I tools/mali/test_gen_nir_folds.py 2>&1) ||
      { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -3
    grep -qx 'OK' <<<"$out" || { echo "test_gen_nir_folds: not OK, or a test skipped"; return 1; }
  }
  # The shader NIR's generated tables (src/shaderc/online/mali/snir/) are
  # what tools/mali/gen_nir_tables.py makes from MESA_PAN_TREE's Python files
  # and headers (no build needed), byte for byte and both ways: each file it
  # writes equals the committed one, and each committed file that names it as
  # its generator is still written. Then its tests (test_gen_nir_tables.py:
  # the condition evaluator gives gen_blend_nir_rules.py's hand table its
  # values, two runs write the same bytes); `OK` alone, so none skipped.
  snir_tables_check() {
    local dir=build/mali-check/snir f out
    rm -rf "$dir" && mkdir -p "$dir" || return 1
    PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_nir_tables.py "$MESA_PAN_TREE" --out "$dir" || return 1
    for f in "$dir"/*; do
      cmp "$f" "src/shaderc/online/mali/snir/${f##*/}" ||
        { echo "snir/${f##*/}: not what gen_nir_tables.py makes from MESA_PAN_TREE"; return 1; }
    done
    for f in $(grep -l '^// [a-z_]*\.rs - GENERATED by tools/mali/gen_nir_tables\.py' src/shaderc/online/mali/snir/*.rs); do
      [ -f "$dir/${f##*/}" ] || { echo "$f: gen_nir_tables.py no longer makes it"; return 1; }
    done
    out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_gen_nir_tables.py 2>&1) ||
      { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -3
    grep -qx 'OK' <<<"$out" || { echo "test_gen_nir_tables: not OK, or a test skipped"; return 1; }
    out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_gen_nir_rules.py 2>&1) && printf '%s\n' "$out" | tail -3 && grep -qx 'OK' <<<"$out" || { printf '%s\n' "$out" | tail -30; echo "test_gen_nir_rules: not OK, or a test skipped"; return 1; }
  }
  # nir_refs.py (tools/mali/nir_refs.sh: Mesa's NIR per reference pair at
  # two points, cut from the shim's prints and normalised) on fbload_fbload's
  # streams against copies normalised by hand (testdata/nir_refs), the
  # committed fbload_fbload.nir.sha, and small dumps and streams; 19 planned
  # tests.
  nir_refs_selftest() {
    local out
    out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_nir_refs.py 2>&1) ||
      { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    grep -q '^Ran 19 tests in ' <<<"$out" || { echo "nir_refs: not the 19 planned tests"; return 1; }
  }
  step "run     mali pan_ref_diff and ref_cases self-test (no Mesa tree)" pan_ref_diff_selftest
  step "run     mali route_cells self-test" route_cells_selftest
  step "run     mali nir_refs self-test" nir_refs_selftest
  step "run     mali sweep_passsets self-test" sweep_passsets_selftest
  step "run     mali sweep_shrink self-test" sweep_shrink_selftest
  step "run     mali valhall_src_info self-test" valhall_src_info_selftest
  if [ -n "${MESA_PAN_TREE:-}" ]; then
    step "run     mali pan_shc == Mesa 26.2.1 GL driver on the tri pair, the blend references, blend_nir_rules.rs (MESA_PAN_TREE)" pan_shc_check
  else
    gap "mali pan_shc on the tri pair, the blend references and blend_nir_rules.rs: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  fi
  if [ -n "${MESA_PAN_TREE:-}" ]; then
    step "run     mali snir tables == gen_nir_tables.py, its tests (MESA_PAN_TREE)" snir_tables_check
  else
    gap "mali snir tables == gen_nir_tables.py: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  fi
  if [ -n "${MESA_PAN_TREE:-}" ]; then
    step "run     mali snir fold vectors == nir_fold_vectors.sh, the translator's tests (MESA_PAN_TREE)" snir_fold_vectors_check
  else
    gap "mali snir fold vectors == nir_fold_vectors.sh: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  fi
  # The PowerVR render pool's free lists (driver/rust/src/gpu/pvr/pool.rs, the
  # Rust port of the former driver/src/pvr_render_pool.h, which pvr_render.c
  # calls in the Zephyr build): its host tests, the
  # golden trace of the C pool replayed to equality among them. They also run
  # in the "test    yakogl-drivers" row; this row asserts their population (the
  # count and the golden test by name), so a test that stops being compiled
  # or matched fails here instead of shrinking the row. A full table puts the
  # free on the overflow chain, never drops it (a code review finding). The
  # top region's tests and the glmark2/Slint/cluster replays on the AM62P's
  # layout (pool/tests/replay.rs) are among them, glmark2's replay with
  # the POT-extent NPOT chains per carve-out (pool/tests/replay/carveout.rs:
  # refused at 64 MiB, fits the glmark2 image's overlay carve-out), and the
  # same with the partial render's scratch reserved at the window's size
  # (pool/tests/replay/pr_scratch.rs: the colour scratch fits at 800x600 and
  # costs terrain its last HWRT block, the depth/stencil one costs refract).
  pvr_pool_tests() {
    local out want=38
    out=$(cargo_test --libtest --no-fail-fast -p yakogl-drivers --all-features gpu::pvr::pool:: 2>&1) ||
      { printf '%s\n' "$out" | tail -20; return 1; }
    grep -qE "^test result: ok\. $want passed; 0 failed; 0 ignored;" <<<"$out" || {
      echo "pvr pool tests: not exactly $want passed:"
      grep -m3 -E '^test result' <<<"$out"
      return 1
    }
    grep -qE 'pool::tests::the_rust_pool_replays_the_c_pools_golden_trace \.\.\. ok$' <<<"$out" || {
      echo "pvr pool tests: the golden-trace replay did not run"
      return 1
    }
  }
  scope pvr drivers
  step "test    pvr render pool (Rust; the C pool's golden trace replayed, 38 tests)" pvr_pool_tests
else
  queue_line "$(red "check.sh: no C compiler: the generated-file, Mesa and pool rows above were NOT run; this is a gap, not a pass")"
  rc=1
fi

# The gl_test runner (driver/tools/pvrlab/runner): gl_test.c's walk in Rust,
# which every build of gl_test.c links (the images below, panthor-gltest).
# Its host tests pin the lines tools/board.sh parses, byte for byte, and the
# count a board's record carries: a by-name skip is skipped, not failed, and
# the first two failures are named (what tests/gltest_set_tally.c checked of
# the C walker until it moved here, where the skip of case 16 once read as
# the set's first failure).
scope gltest local
step "clippy  yakogl-gltest-runner" cargo clippy -p yakogl-gltest-runner --all-targets
step "test    yakogl-gltest-runner (gl_test's lines and count)" cargo_test -p yakogl-gltest-runner

# The arms that only a PRODUCT build compiles.
#
# Every configuration above carries `host-test`, and that feature is not just
# extra tests: the crate switches implementations on it, so each
# `#[cfg(not(feature = "host-test"))]` block -- the code that actually ships --
# is invisible to all of them. On 2026-09-22 that let a call to a method that
# does not exist (`Global::get_mut`; `Global::get` already returns `&mut T`)
# sit on main in src/shaderc/online/select.rs, with a green gate, until a
# Zephyr image was built from it and the cargo step failed. The gate said
# "clean" about code it had never compiled.
#
# So these build the library as an image takes it: no `host-test`, and for the
# bare-metal target, which is also the only configuration where a std-only
# dependency creeping into no_std code shows up. They run
# clippy with zero warnings (`--lib`): `c_char` is `u8` there and `i8` on x86_64, so a
# cast that is needed on the host is "unnecessary" on the product target
# (issue #1130); both GPUs, because the backends have their own cfg arms.
TARGET_CONFIGS=(
  "osal-zephyr,gpu-vivante,shaderc-online,no-shader-table"
  "osal-zephyr,gpu-powervr,shaderc-online,no-shader-table"
  "osal-zephyr,gpu-v3d,shaderc-online,no-shader-table"
  "osal-zephyr,gpu-mali,shaderc-online,no-shader-table"
  "osal-zephyr,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir"
)
# The compiler-less image (`precompiled-shaders` alone), with the PowerVR
# gl_test_es100 table the tier rows use.
target_precompiled() {
  env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-powervr.rs" \
    cargo check -p yakogl --no-default-features --features osal-zephyr,gpu-powervr,precompiled-shaders \
    --target aarch64-unknown-none
}
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none; then
  for f in "${TARGET_CONFIGS[@]}"; do
    config_scopes "$f"
    scope "$CONFIG_SCOPES"
    step "clippy  $f (aarch64-unknown-none, no host-test)" \
      cargo clippy -p yakogl --no-default-features --features "$f" \
        --target aarch64-unknown-none --lib
  done
  # The gl_test runner as the images take it (an rlib of libyakogl.a behind
  # `gl-test-runner`): no_std, and c_char is u8 here.
  scope gltest
  step "clippy  yakogl-gltest-runner (aarch64-unknown-none)" \
    cargo clippy -p yakogl-gltest-runner --target aarch64-unknown-none --lib
  scope pvr precompile
  uses_tier_tables
  step "check   osal-zephyr,gpu-powervr,precompiled-shaders (aarch64-unknown-none, no compiler)" target_precompiled
else
  queue_line "$(red "check.sh: aarch64-unknown-none is NOT installed -- the product arms were NOT compiled")"
  queue_line "$(red "          (rustup target add aarch64-unknown-none); this is a gap, not a pass")"
  rc=1
fi

# The rows the check.rows files and the scripts' headers declare (`row:`,
# `run:` and the scope, lanes, input key, needed file and weight in the pool
# of its block;
# tools/check_rows.py --blocks, issue #25328): a row that runs one script in
# that script's header (`# gate-row:` lines), another in the check.rows of
# the directory of what it checks. So a row is added, changed or removed
# beside what it runs, and a helper the row needs is a script beside it. A change of a check.rows file runs the rows
# whose block it changed (rows_changed_by_script). When the collector
# refuses the tree, it runs as a row of its own: red, with its reasons.
# A row of the zephyr kind (first field `zephyr`) is not run here: it runs
# with the zephyr rows, at the end of the ZEPHYR_WS branch below.
if block_rows=$(python3 -I tools/check_rows.py --blocks 2>/dev/null); then
  while IFS=$'\x1f' read -r -a block; do
    [ "${block[0]-}" = row ] || continue
    scope "${block[3]}"
    [ -z "${block[4]}" ] || uses "${block[4]}"
    [ -z "${block[5]}" ] || rowkey "${block[5]}"
    [ -z "${block[6]}" ] || needs "${block[6]}" "${block[7]}"
    [ -z "${block[8]}" ] || weight "${block[8]}"
    step "${block[2]}" "${block[@]:9}"
  done <<< "$block_rows"
else
  scope all
  step "tools   tools/check_rows.py --blocks: the rows the check.rows files declare" python3 -I tools/check_rows.py --blocks
fi

if command -v python3 >/dev/null 2>&1; then
  scope tools
  # The AM62P second stage (the same note, "The second stage"): the images
  # am62p-mkboot.py writes for the eMMC user area (Python's zlib) decoded by
  # the loader's own Rust (yakogl-boot-stage2: header, CRC-32, inflate): every
  # ok-*.img loads, every bad-*.img is refused. The row requires the test's
  # "verified" line (without BS2_VECTORS it checks nothing).
  stage2_vectors_check() {
    local d="$PWD/build/stage2-check" out
    rm -rf "$d"
    python3 tools/am62p-mkboot.py stage2-vectors "$d" > /dev/null || return 1
    out=$(BS2_VECTORS="$d" cargo test -q -p yakogl-boot-stage2 mkboot_vectors -- --nocapture 2>&1) ||
      { printf '%s\n' "$out" | tail -20; return 1; }
    grep -qE '^mkboot_vectors: [0-9]+ images verified' <<<"$out" || {
      echo "mkboot_vectors passed without its verified line"
      return 1
    }
    # The LZ4 vectors come from the lz4 command ($LZ4 first, else lz4 on
    # PATH); stage2-vectors writes the deflate and uncompressed ones without
    # it, so their presence is asserted, not assumed from the row's verified
    # line.
    [ -f "$d/ok-lz4-mixed.img" ] || {
      echo "stage2-vectors wrote no LZ4 vectors (ok-lz4-mixed.img): stage2-vectors resolved no lz4 command (it reads \$LZ4 first, else lz4 on PATH)"
      return 1
    }
  }
  # One row either way, so the plan has the same rows on a host with the lz4
  # command and on one without: a gap in the row's place names what was not
  # checked, as the MESA_PAN_TREE row above.
  # lz4 comes from either side of tools/cts/deps.toml: the LZ4 entry built by
  # tools/cts/deps-env.sh --build LZ4, exported as $LZ4 and read first (as in
  # tools/am62p-mkboot.py), or the ZEPHYR_WS entry's packages, brought by
  # tools/setup-gate-host.sh --install.
  if { [ -f "${LZ4:-}" ] && [ -x "$LZ4" ]; } || command -v lz4 > /dev/null 2>&1; then
    step "tools   am62p second stage: mkboot images (stored, deflate, LZ4) decoded by the loader's Rust" stage2_vectors_check
  else
    gap "am62p second stage: mkboot images decoded by the loader's Rust: no lz4 command and no \$LZ4 (tools/cts/deps-env.sh --build LZ4; or the ZEPHYR_WS packages Debian lz4, app-arch/lz4 via tools/setup-gate-host.sh --install): the second-stage vectors were NOT decoded"
  fi
  # tools/cts/cts-selftest.sh: the CTS tools' own checks (refusal parsing,
  # the image .config check, the tallies, the GLES3 tables, and check 20:
  # images-selftest.sh, the image builders against a fake west). Host only.
  # A row per check (`--check <id>`, the ids from `--list`): with the reads
  # record a change reaches only the checks that read what it changed, where
  # the one row of all of them was the longest tools row (487 s) and read
  # every file a check read (issue #25328).
  if cts_checks=$(bash tools/cts/cts-selftest.sh --list); then
    for cts_check in $cts_checks; do
      step "tools   cts-selftest.sh check $cts_check" no_board_env bash tools/cts/cts-selftest.sh --check "$cts_check"
    done
  else
    step "tools   cts-selftest.sh --list" bash tools/cts/cts-selftest.sh --list
  fi
  # The licence audit, a row of its own (cts-selftest.sh check 25 ran it too
  # until it went), so that a diff which reaches no `tools` path (a data file
  # under tools/v3d, 7bd8a8e94) still meets it: every added or changed file is
  # a tracked file the audit reads.
  scope licence
  step "tools   licence audit (SPDX header or allowlist row for every tracked file)" \
    python3 -I tools/license_audit.py --fail-on missing-spdx,unknown-id,third-party-mismatch,generated-mismatch,unused-license,undecided
  scope tools
  # tools/host-replay/selftest/selftest.sh: the replay glue against a stand-in
  # sample (fake_sample.c), per GPU. A clean run must pass and a FAKE_BAD=1 run
  # must be reported. It builds the library per GPU into its output directory
  # (about 500 MB, 2 min on a warm host), removed when it passed; a failed
  # run keeps it, for the logs it names. The directory is this row's own
  # (mktemp): a fixed one, emptied when the row started, was removed under a
  # running row by another check.sh in the checkout (issue #25435).
  host_replay_selftest() {
    local out
    out=$(mktemp -d build/host-replay-selftest.XXXXXX) || return 1
    no_board_env tools/host-replay/selftest/selftest.sh "$out" || { echo "check.sh: host-replay self-test failed; its files are kept in $out"; return 1; }
    rm -rf "$out"
  }
  scope samples pvr vivante v3d
  step "tools   host-replay selftest.sh (the replay glue against a stand-in sample, per GPU)" host_replay_selftest

  scope tools
  # Every self-test no row names (issue #6907: 53 of 94 once ran nowhere):
  # tools/check_selftests.py prints them and each gets a row here, labelled
  # with its path and under the scope of its path (the tools scope where the
  # path reaches every row), with no argument and a TMPDIR of its own
  # (selftest_row). So a self-test is in the gate from the commit that adds
  # it, and adding, moving or removing one edits nothing here (issue #25328,
  # step 6). One that needs an argument, a lane or a host input has a row of
  # its own above, which names it.
  if selftests=$(python3 -I tools/check_selftests.py); then
    # shellcheck disable=SC2086  # the paths are words
    owned_scopes_load $selftests
    while IFS= read -r selftest; do
      [ -n "$selftest" ] || continue
      scopes_of "$selftest"
      selftest_scopes=$SCOPES_OF
      [ "$selftest_scopes" = all ] && selftest_scopes=tools
      # shellcheck disable=SC2086  # a path may have two scopes, one word each
      scope $selftest_scopes
      step "tools   $selftest" selftest_row "$selftest"
    done <<< "$selftests"
  else
    gap "tools/check_selftests.py did not list the self-tests no row names: none of them run"
  fi
  scope tools
  # R-23: nothing checked the public headers against what the library
  # exports and what eglGetProcAddress answers, so a header could promise an
  # entry point the archive never carried, or eglGetProcAddress could answer
  # for a name that is not actually exported (and vice versa), and nobody
  # would notice until an application's link or a conformance run hit it.
  # tools/api_coverage.py reads gl2.h + egl.h (declared), `nm`s the
  # yakogl-capi archive `cargo build -p yakogl-capi` above already built
  # (exported), and parses the PROCS table in src/gl/egl.rs (procaddress).
  scope tools pvr
  step "tools   api_coverage.py self-test" python3 tools/api_coverage.py --self-test
  uses r:capi-debug
  step "tools   api coverage: gl2.h + egl.h vs exported vs eglGetProcAddress" python3 tools/api_coverage.py \
    --capi-artifact "$CAPI_ARCHIVE"
  # The population, not only its zero: a declared-but-not-exported name does
  # not fail api_coverage.py itself (that is a documented gap, not an
  # inconsistency of ours -- see the tool's docstring), so its count is
  # pinned here instead. Both are 0 today: the ES 2.0 core (gl2.h) and the
  # EGL 1.x core (egl.h) are both fully exported. A regression (an entry
  # point lost) and a silent improvement (one gained without updating this
  # pin) are both a red row, never a quiet pass.
  uses r:capi-debug
  step "tools   api coverage: 0 ES 2.0 core + 0 EGL 1.x core entry points missing from the exports" python3 -c '
import re, subprocess, sys
out = subprocess.run([sys.executable, "tools/api_coverage.py", "--capi-artifact", sys.argv[1]], capture_output=True, text=True).stdout
line = next((l for l in out.splitlines() if l.startswith("PINNED ")), None)
if line is None:
    print("no PINNED line in api_coverage.py output"); sys.exit(1)
m = re.match(r"PINNED missing_gl2=(\d+) missing_egl=(\d+)", line)
missing_gl2, missing_egl = int(m.group(1)), int(m.group(2))
print(line)
sys.exit(0 if (missing_gl2, missing_egl) == (0, 0) else 1)' "$CAPI_ARCHIVE"

fi


# The table is GONE from the artefact, not merely absent from the source.
#
# A `#[cfg]` that compiles is not evidence: the point of `no-shader-table` is
# bytes that are not in the image, so the check reads the built archive. The
# pattern is the table MODULE (`mesa_reference`), not a row's name: the
# driver's own programs (`pvr::internal`, `vivante::internal`, our
# compiler's) are rows of the same shape and belong in every image, so a
# looser pattern reports their symbols and invites someone to decide they
# are close enough to zero.
#
# Both arms are built and counted, because "0 symbols" proves nothing unless
# the same command finds them when the table IS there.
#
# The archive is read where cargo put it, asked of cargo: a fixed `.target/`
# held only in the shells that export CARGO_TARGET_DIR=.target, and anywhere
# else it read a stale archive from an earlier build, the control's 0 failing
# a tree whose freshly built archive held 1,200 table symbols (2026-09-23).
# The input key of the three rows that build release archives and read them
# (no table, no Mesa reference, no test knob): the toolchain, the installed
# targets, the files the builds read, the precompiled tables (by content:
# they live in build/), and the text of the functions the rows run. The
# files are what cargo's dep-info for these archives lists (Rust sources,
# the `#[path]` modules in tests/reference/ and driver/rust/, build.rs and
# the C it compiles from driver/ and third_party/), the manifests and the
# lock file, and what makes the tier tables when a row has to
# (tools/precompile, tools/shaders). Each build checks its dep-info against
# this list (dep_info_within), so a new input outside it fails the row
# instead of leaving the key blind to it.
# The test knobs the "no test knob" row requires of each GPU's test-knobs
# archive (check_knobs_absent, below); here because that row's key holds
# them.
KNOB_VIVANTE_SYMBOLS="gc_debug_chain_open_kick gc_debug_depth_dump gc_debug_depth_tpu gc_debug_flip_experiment gc_debug_msaa gc_debug_msaa_scratch gc_debug_msaa_scratch_map
gc_debug_msaa_scratch_zero gc_debug_narrow_la gc_debug_set_chain_open_kick gc_debug_set_depth_tpu gc_debug_set_flip_experiment gc_debug_set_lane_z_literals gc_debug_set_msaa
gc_debug_set_narrow_la gc_debug_set_tiled_chain gc_debug_set_tiled_rt gc_debug_set_tiled_sample gc_debug_tiled_chain gc_debug_tiled_rt gc_debug_tiled_sample gc_debug_ts_probe gc_kick_diff_after_fence gc_kick_diff_arm_target gc_kick_diff_enable gc_kick_diff_stats"
KNOB_POWERVR_SYMBOLS="pvr_debug_narrow_la pvr_debug_set_draw_targets pvr_debug_set_narrow_la pvr_debug_set_split_zs pvr_debug_split_zs"
# The V3D's v3d_debug_msaa and v3d_debug_set_msaa are product code (the
# EGL 4x config switch, src/v3d/backend.rs), in both archives: the row
# leaves them out (KNOB_V3D_PRODUCT) and requires the rest of the namespace.
KNOB_V3D_SYMBOLS="v3d_debug_set_draw_targets"
KNOB_V3D_PRODUCT='^v3d_debug_(set_)?msaa$'
RELEASE_KEY_PATHS=(Cargo.toml Cargo.lock ':(glob)**/Cargo.toml' build.rs src capi include tests/reference
  driver/rust/src/errno_numbers.rs driver/compat driver/src/pvr/generated third_party/mesa-26.2.1
  tools/precompile tools/shaders tools/yakogl-tools/src/shc_print.rs)
key_release_archives() {
  key_toolchain || return 1
  echo "targets: $(rustup target list --installed 2>/dev/null | tr '\n' ' ')"
  key_tree "${RELEASE_KEY_PATHS[@]}" || return 1
  key_table build/precompiled/check-powervr.rs
  key_table build/precompiled/check-gc7000.rs
  declare -f table_symbols mesa_reference_symbols knob_symbols knob_sets dep_info_within release_artifact artifact_dep_info
  declare -f artefact_worker check_no_mesa_reference
  echo "quick $QUICK; knobs $KNOB_VIVANTE_SYMBOLS / $KNOB_POWERVR_SYMBOLS / $KNOB_V3D_SYMBOLS (product $KNOB_V3D_PRODUCT)"
}

# dep_info_within <file.d>: every input cargo's dep-info lists for an archive
# is under RELEASE_KEY_PATHS, generated in the target directory, a
# precompiled table under build/precompiled (its content is in the key), or
# a registry crate's or the toolchain's (Cargo.lock and the toolchain line
# pin those). Any other input is named on stderr and fails the row.
dep_info_within() {
  local target
  target=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') || return 1
  python3 - "$1" "$PWD" "$target" "${CARGO_HOME:-$HOME/.cargo}" "$(rustc --print sysroot)" \
    "${RELEASE_KEY_PATHS[@]}" <<'PY' >&2
import fnmatch, os, re, sys
dfile, root, target, cargo_home, sysroot, *specs = sys.argv[1:]
try:
    text = open(dfile).read()
except OSError as e:
    sys.exit("dep_info_within: no dep-info: %s" % e)
deps = []
for line in text.splitlines():
    _, sep, rest = line.partition(": ")
    if sep:
        deps += [d.replace("\\ ", " ") for d in re.split(r"(?<!\\) ", rest) if d]
def keyed(rel):
    for s in specs:
        if s.startswith(":(glob)"):
            if fnmatch.fnmatch(rel, s[len(":(glob)"):].replace("**/", "*/")):
                return True
        elif rel == s or rel.startswith(s.rstrip("/") + "/"):
            return True
    return False
outside = []
for d in deps:
    p = os.path.realpath(d)
    if p.startswith(os.path.realpath(target) + "/"):
        continue
    if p.startswith(root + "/"):
        rel = p[len(root) + 1:]
        if keyed(rel) or rel.startswith("build/precompiled/"):
            continue
    elif any(p.startswith(os.path.realpath(x) + "/") for x in (cargo_home + "/registry", cargo_home + "/git", sysroot)):
        continue
    outside.append(d)
if not deps:
    sys.exit("dep_info_within: %s lists no input" % dfile)
if outside:
    print("dep_info_within: %s reads inputs the row's key does not hold (RELEASE_KEY_PATHS):" % dfile)
    for d in outside:
        print("  " + d)
    sys.exit(1)
PY
}

# release_artifact <crate> <suffix> <cargo build args...>: build, then print
# the path cargo reports for <crate>'s artifact ending in <suffix> (.rlib, .a)
# in its `compiler-artifact` message. Newer cargo no longer fills
# <target>/release/lib<crate>.<ext>, so the path is read from cargo's own
# output; the dep-info is the `.d` beside it under the same stem
# (artifact_dep_info). The build's own output is discarded.
release_artifact() {
  local crate="$1" suffix="$2" msgs
  shift 2
  msgs=$(cargo build "$@" --message-format=json-render-diagnostics 2>/dev/null) || return 1
  python3 -c '
import json, sys
crate, suffix = sys.argv[1:]
found = None
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == crate:
        for f in m.get("filenames", []):
            if f.endswith(suffix):
                found = f
if not found:
    sys.exit("release_artifact: no %s artifact of %s in cargo output" % (suffix, crate))
print(found)
' "$crate" "$suffix" <<<"$msgs"
}

# artifact_dep_info <artifact>: its dep-info, in the artifact's directory under
# the same stem. cargo names it lib<crate>.d beside an artifact it copied to
# <target>/release (the staticlib; the rlib too on nightly-2026-10-16) and
# <crate>-<hash>.d, without the lib, beside one it leaves in
# <target>/release/build/<crate>/<hash>/out (the rlib on nightly-2026-11-04).
artifact_dep_info() {
  local stem="${1%.*}" b
  b="${stem##*/}"
  if [ -f "$stem.d" ]; then
    echo "$stem.d"
  else
    echo "${stem%/*}/${b#lib}.d"
  fi
}

table_symbols() {
  local rlib n
  rlib=$(release_artifact yakogl .rlib --release --no-default-features --features "$1") || return 1
  dep_info_within "$(artifact_dep_info "$rlib")" || return 1
  n=$(nm --defined-only "$rlib" 2>/dev/null | grep -cE '14mesa_reference|SHC_BLOB_TABLE' || true)
  # The release profile is `lto = true`, and cargo may then build the rlib's
  # object as LLVM bitcode alone, which an nm without the LLVM plugin (GNU
  # binutils 2.46 here, 2026-10-08) reads as "no symbols" -- not one symbol
  # in the whole archive. The table's names are still in its bytes, so they
  # are counted there instead; the control arm keeps this honest (3 with the
  # table, 0 without, measured).
  if [ "$n" -eq 0 ] && ! nm --defined-only "$rlib" 2>/dev/null | grep -qE ' [TtDdRrBb] '; then
    n=$(grep -c -a -E '14mesa_reference|SHC_BLOB_TABLE' "$rlib" || true)
  fi
  echo "$n"
}

check_table_absent() {
  local with without
  with=$(table_symbols "host-test,gpu-vivante,shaderc-online") || return 1
  without=$(table_symbols "host-test,gpu-vivante,shaderc-online,no-shader-table") || return 1
  if [ "$with" -eq 0 ]; then
    echo "the control found no table symbols with the table compiled in ($with):"
    echo "the pattern no longer matches, so the 'without' count means nothing"
    return 1
  fi
  if [ "$without" -ne 0 ]; then
    echo "no-shader-table still links $without table symbol(s)"
    return 1
  fi
  echo "table symbols: $with with the table, $without without"
}

scope vivante precompile
uses w:release
rowkey key_release_archives
step "no table in the artefact" check_table_absent

# No Mesa reference in a product artefact. The Mesa-built tables
# (tests/reference/, `shaderc::mesa_reference`) are host-test material; the
# one product build that may link them is a measurement image that asks for
# them as its table (`mesa-reference-table`: Kconfig YAKOGL_SHADERC_OFFLINE,
# the C builds' SHADERC offline). This builds the archive an image links
# (yakogl-capi, release, as capi/yakogl_capi.cmake does) for the product
# configurations and counts the reference's symbols in it: the modules
# (`14mesa_reference`; the internal programs' `13mesa_internal` and
# `17mesa_clear_shader`; v0 mangling) and the two tables. The control is the
# same command on a measurement build, which must find them. Every OSAL,
# every GPU, the in-process compiler with and without `no-shader-table`, on
# the image target; the host target once (osal-linux). --quick builds the
# control and the AM62P image only; the full matrix (20 archives and two controls) took 863 s here.
# mesa_reference_symbols <target|host> <features> <target dir>: build the
# archive into that cargo target directory and count the reference's symbols.
mesa_reference_symbols() {
  local target="$1" features="$2" dir="$3" lib table=""
  case "$features" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    table="$PWD/build/precompiled/check-gc7000.rs" ;;
  *precompiled-shaders*) table="$PWD/build/precompiled/check-powervr.rs" ;;
  esac
  if [ "$target" = host ]; then
    lib=$([ -z "$table" ] || export YAKOGL_PRECOMPILED_TABLE="$table"
      release_artifact yakogl_capi .a -q -p yakogl-capi --release --no-default-features \
        --features "$features" --target-dir "$dir") || return 1
  else
    lib=$([ -z "$table" ] || export YAKOGL_PRECOMPILED_TABLE="$table"
      release_artifact yakogl_capi .a -q -p yakogl-capi --release --target "$target" \
        --no-default-features --features "$features" --target-dir "$dir") || return 1
  fi
  dep_info_within "$(artifact_dep_info "$lib")" || return 1
  nm "$lib" 2>/dev/null |
    grep -cE '14mesa_reference|13mesa_internal|17mesa_clear_shader|SHC_BLOB_TABLE|SHC_SOURCE_TABLE' || true
}

# The row builds 26 archives (3 with --quick), each a release build with
# `lto = true` and `codegen-units = 1`, so one core each, and cargo's lock
# runs builds in one target directory one at a time: 731 s on runner A in the
# CI run of 5503e1c4 (38148174637) after a change to src/. So the archives
# are built in YAKOGL_CHECK_ARTEFACT_JOBS (default 4) target directories of
# their own at once, <target>/check-artefact/<k>, each archive in the
# directory of its place in the list modulo that count, so a directory
# builds the same configurations every run and stays warm. Measured
# 2026-10-12 without a compiler cache: one archive 39 s cold; two at once in
# two directories 51 s.
# artefact_worker <k> <jobs> <dir> <out> <entry>...: the entries at k, k+jobs, ...
artefact_worker() {
  local k=$1 jobs=$2 dir=$3 out=$4 i=0 e n
  shift 4
  for e in "$@"; do
    if [ $((i % jobs)) -eq "$k" ]; then
      if n=$(mesa_reference_symbols "$(cut -d' ' -f2 <<< "$e")" "$(cut -d' ' -f3 <<< "$e")" "$dir/$k"); then
        echo "$i $n" >> "$out"
      else
        echo "$i failed" >> "$out"
      fi
    fi
    i=$((i + 1))
  done
}

check_no_mesa_reference() {
  local t=aarch64-unknown-none jobs=${YAKOGL_CHECK_ARTEFACT_JOBS:-4} dir out entries=() i k n e
  if ! rustup target list --installed 2>/dev/null | grep -qx "$t"; then
    echo "$t is not installed (rustup target add $t): the image archives were NOT built"
    return 1
  fi
  # "<control|product> <target> <features>", the controls first
  entries=("control $t osal-zephyr,gpu-powervr,mesa-reference-table")
  [ "$QUICK" -eq 1 ] || entries+=("control $t osal-zephyr,gpu-vivante,mesa-reference-table")
  if [ "$QUICK" -eq 1 ]; then
    entries+=("product $t osal-zephyr,gpu-powervr,shaderc-online,no-shader-table"
      "product $t osal-zephyr,gpu-powervr,precompiled-shaders")
  else
    for osal in zephyr baremetal linux; do
      for gpu in powervr vivante v3d; do
        entries+=("product $t osal-$osal,gpu-$gpu,shaderc-online,no-shader-table"
          "product $t osal-$osal,gpu-$gpu,shaderc-online")
      done
    done
    entries+=("product host osal-linux,gpu-powervr,shaderc-online" "product host osal-linux,gpu-vivante,shaderc-online")
    # the precompiled shaders, alone and in front of the compiler
    for gpu in powervr vivante; do
      entries+=("product $t osal-zephyr,gpu-$gpu,precompiled-shaders"
        "product $t osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table,precompiled-shaders")
    done
  fi
  dir=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')/check-artefact || return 1
  row_private "$dir"
  out=$(mktemp "${TMPDIR:-/tmp}/check-artefact.XXXXXX") || return 1
  # No more workers than the compilers' memory holds of their largest
  # compiler, the library's release build (tools/check_rustc_slot.py, class
  # `lib`), so more would wait.
  local fit
  [ "$JS_OWN" -eq 0 ] || fit=$(tools/check_rustc_slot.py --fit lib) || return 1
  [ "$JS_OWN" -eq 0 ] || [ "$jobs" -le "$fit" ] || jobs=$fit
  for ((k = 0; k < jobs; k++)); do
    artefact_worker "$k" "$jobs" "$dir" "$out" "${entries[@]}" &
  done
  wait
  # Judged in the list's order, every entry: a result missing is a failure.
  local -A result=()
  while read -r i n; do result[$i]=$n; done < "$out"
  rm -f "$out"
  for ((i = 0; i < ${#entries[@]}; i++)); do
    e=${entries[i]}
    n=${result[$i]-missing}
    case "$n" in
    failed | missing) echo "the ${e%% *} build [${e#* }] failed ($n)"; return 1 ;;
    esac
    if [ "${e%% *}" = control ]; then
      if [ "$n" -eq 0 ]; then
        echo "the control [${e#* }] links no reference symbol: the pattern no longer matches, so 0 below means nothing"
        return 1
      fi
      echo "control ${e##* }: $n reference symbols"
    elif [ "$n" -ne 0 ]; then
      echo "the product archive [${e#* }] links $n Mesa reference symbol(s)"
      return 1
    fi
  done
  echo "$(grep -c '^product' <<< "$(printf '%s\n' "${entries[@]}")") product archive(s), 0 reference symbols each, in $jobs target directories"
}

scope pvr vivante v3d precompile
# Its archives are built in target directories of its own (above), so it
# shares no `release` path with the two rows around it.
uses_tier_tables
rowkey key_release_archives
step "no Mesa reference in the artefact" check_no_mesa_reference

# No test knob in the artefact either, read the same way, for each GPU that
# has knobs: the C archive a product image links (yakogl-capi with the
# Zephyr image's features, the in-process compiler and no table) must define
# no symbol of its knob namespace -- the GC7000's gc_debug_*, gc_perf_* and
# gc_kick_diff_*, the PowerVR's pvr_debug_*, the V3D's v3d_debug_* -- and no
# gl_test_* symbol (the gl_test runner's, `gl-test-runner`), and the same
# archive with `test-knobs`, what gl_test links on the i.MX8MP, the AM62P
# and the Pi 4, must define exactly the knobs, which is the control: a
# pattern that stopped matching would find neither. Exact sets, so a new `#[no_mangle]` switch in
# the namespace fails here until it is moved behind the feature and listed.
# The namespace is the contract: a switch outside it is product code and is
# not this row's (the PowerVR's in-process compiler keeps its pvr_native_*
# and pvr_proj_* switches in product code and may gain one without touching
# this row). The one exception inside a namespace is named by its pattern
# (KNOB_V3D_PRODUCT: the V3D's v3d_debug_msaa and v3d_debug_set_msaa).
# KNOB_VIVANTE_SYMBOLS, KNOB_POWERVR_SYMBOLS, KNOB_V3D_SYMBOLS and
# KNOB_V3D_PRODUCT: defined with the release archives' key, above.
# knob_symbols <features> <awk pattern> [<awk pattern left out>]: the
# archive's defined globals that match the first pattern and not the second
knob_symbols() {
  local lib
  lib=$(release_artifact yakogl_capi .a -p yakogl-capi --release --no-default-features --features "$1") || return 1
  dep_info_within "$(artifact_dep_info "$lib")" || return 1
  nm --defined-only -g "$lib" 2>/dev/null |
    awk -v pat="$2" -v skip="${3:-^\$}" 'NF == 3 && $3 ~ pat && $3 !~ skip { print $3 }' | sort -u
}

# knob_sets <gpu> <awk pattern> <knobs> [<product switches>]: the product
# archive of gpu-<gpu> defines no symbol matching the pattern, and its
# test-knobs archive exactly <knobs>; symbols matching the optional
# <product switches> pattern are product code and left out of both
knob_sets() {
  local gpu="$1" pat="$2" skip="${4:-^\$}" product knobs want_knobs
  local base="osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table"
  product=$(knob_symbols "$base" "$pat" "$skip") || return 1
  knobs=$(knob_symbols "$base,test-knobs" "$pat" "$skip") || return 1
  want_knobs=$(printf '%s\n' $3 | sort -u)
  if [ "$knobs" != "$want_knobs" ]; then
    echo "$gpu: the test-knobs archive's $pat symbols are not the expected set:"
    diff <(printf '%s\n' "$want_knobs") <(printf '%s\n' "$knobs")
    return 1
  fi
  if [ -n "$product" ]; then
    echo "$gpu: the product archive defines $pat symbols:"
    printf '%s\n' "$product"
    return 1
  fi
  echo "$gpu: $pat symbols: 0 in the product archive, $(printf '%s\n' "$knobs" | wc -l) with test-knobs"
}

# The gl_test runner's symbols are in both GPUs' patterns: neither archive
# here is built with `gl-test-runner`, so the expected sets hold none.
check_knobs_absent() {
  knob_sets vivante '^(gc_(debug|perf|kick_diff)_|gl_test_)' "$KNOB_VIVANTE_SYMBOLS" || return 1
  knob_sets powervr '^(pvr_debug_|gl_test_)' "$KNOB_POWERVR_SYMBOLS" || return 1
  knob_sets v3d '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
}

scope pvr vivante v3d
uses w:release
rowkey key_release_archives
step "no test knob in the artefact" check_knobs_absent

# The rows above name THIS package's features, so they never build the
# workspace's other crates. `yakogl-tools` links the library and calls into it,
# so a change to a public signature breaks it and every row still passes:
# `sema::check` gained a return value and `online-check` went on compiling
# `Ok(())` until someone ran the binary by hand. One row closes that.
scope toolscrate
step "clippy  yakogl-tools" cargo clippy -p yakogl-tools --all-targets
# Clippy alone does not run its tests: the cube helper's level-aware clamp
# (6874c8ee) changed the GLSL prelude and three glsl::tests stayed red on main
# under a clean gate.
step "test    yakogl-tools" cargo_test -p yakogl-tools
# yakogl-mali-panthor (tools/mali/panthor), the development OSAL of the Mali
# port over panthor's uAPI: a std crate for the NanoPC-T6 under Linux that no
# image links, so no row above builds it. Its tests pin the uAPI layout and
# ioctl numbers against the C compiler's and the CS encoders against words
# the board ran; the binaries run on the board only
# (tools/mali/panthor/run-on-board.sh). `gltest` too: panthor-gltest
# compiles gl_test.c (its build.rs) and links the gl_test runner.
scope mali gltest
step "clippy  yakogl-mali-panthor" cargo clippy -p yakogl-mali-panthor --all-targets
step "test    yakogl-mali-panthor" cargo_test -p yakogl-mali-panthor
# The crate is built for the board (aarch64 Linux; tools/mali/panthor/
# run-on-board.sh links it static), and the host rows above do not compile its
# aarch64 cfg arms or link it. The gate links it dynamically: a static glibc
# link makes ld warn that std's lookup_host needs the shared libraries at run
# time (std carries it whether or not the crate resolves a name), and a row
# with a warning is red. Without the rustup target or the cross compiler these
# rows are gaps: not run, not a pass.
mali_target=aarch64-unknown-linux-gnu
if rustup target list --installed 2>/dev/null | grep -qx "$mali_target"; then
  # clippy does not link: the rustup target is all it needs
  # This row is NARROWED (issue #1130 is the reason; drop `--no-deps` when it
  # is fixed). `--no-deps`: the crate links the library (the frame builder,
  # panthor-frame), and the library has never been linted for an aarch64
  # target, where c_char is u8 and eleven `as *const u8` / `as u8` casts are
  # unnecessary (src/util.rs, src/gl/{draw,shader,tf}.rs, ...). The library's
  # aarch64 builds are `cargo check`ed (TARGET_CONFIGS); this row lints this
  # crate's own code.
  # The gate compiles and lints the crate for the board's target; the board
  # binary itself is linked by run-on-board.sh (aarch64-linux-gnu-gcc, static)
  # and prints its build line in the board output, so no link row exists here:
  # the runners carry no cross gcc, and a row that cannot run is a gap, never
  # a pass.
  step "clippy  yakogl-mali-panthor ($mali_target)" \
    cargo clippy -p yakogl-mali-panthor --all-targets --no-deps --target "$mali_target"
else
  gap "clippy  yakogl-mali-panthor ($mali_target): needs rustup target $mali_target"
fi
# yakogl-precompile (tools/precompile), the build-time precompiler of the
# source list: it links the library as an image does -- the in-process
# compiler, no table, no `host-test` -- so no row above builds that
# configuration with std around it. Lint it for every build it makes a table
# for, and run its tests for both GPUs (the GC7000 one has the link-time
# attribute layout; about 15 s and 1 s).
scope precompile pvr vivante
for f in gpu-powervr gpu-vivante gpu-powervr,report-es2 gpu-vivante,report-es2; do
  step "clippy  yakogl-precompile $f" cargo clippy -p yakogl-precompile --features "$f" --all-targets
done
# Its tests write fixed paths under build/test-tmp/ (precompile-refusal,
# ...): run at once, the two builds' tests break each other's files (seen,
# 2026-10-12: "l.list.none: No such file or directory").
uses w:precompile-bin w:precompile-test-tmp
step "test    yakogl-precompile gpu-powervr" cargo_test -p yakogl-precompile --features gpu-powervr
uses w:precompile-bin w:precompile-test-tmp
step "test    yakogl-precompile gpu-vivante" cargo_test -p yakogl-precompile --features gpu-vivante
# The back ends' own programs (the frame and clear quads' shaders; the list's
# `internal` lines), committed as src/pvr/internal.rs and
# src/vivante/internal.rs because every image binds them, compiler or not:
# made again by our compiler and required to be the committed bytes, so a
# compiler change that moves one of them moves the file in the same commit
# (and tests/internal_programs.rs runs the new programs against Mesa's).
uses w:precompile-bin
step "gen     src/pvr/internal.rs == yakogl-precompile --internal (our compiler)" \
  cargo run -q -p yakogl-precompile --features gpu-powervr -- --internal --verify src/pvr/internal.rs
uses w:precompile-bin
step "gen     src/vivante/internal.rs == yakogl-precompile --internal (our compiler)" \
  cargo run -q -p yakogl-precompile --features gpu-vivante -- --internal --verify src/vivante/internal.rs
# The DK one-shot scripts in real U-Boot v2023.10 on QEMU (driver/tools/
# uboot-mp2/qemu/run.sh). Optional: without qemu-system-aarch64, an aarch64
# cross compiler or a host tool it prints "run.sh: skip: <why>" and exits 0;
# the row turns that into a gap (a skip is not a pass), and a run that did not
# print "run.sh: N ok, 0 failed" fails.
mp2_qemu_row() {
  local out status
  out=$(driver/tools/uboot-mp2/qemu/run.sh 2>&1)
  status=$?
  printf '%s\n' "$out"
  [ "$status" -eq 0 ] || return "$status"
  if grep -q '^run.sh: skip:' <<<"$out"; then
    # run_row reads the marker only when the row's command fails (as
    # v3d71_checks): with `return 0` the skip was counted ok.
    : > "$ROWS/$ROW_SEQ.gap"
    return 77
  fi
  grep -Eq '^run.sh: [0-9]+ ok, 0 failed' <<<"$out" || {
    echo "uboot-mp2 qemu: no 'run.sh: N ok, 0 failed' line"
    return 1
  }
}
scope tools
step "tools   uboot-mp2 qemu: DK one-shot scripts in U-Boot v2023.10 (skip is a gap)" mp2_qemu_row
# The tree key scan (tree_key_scan): every path a literal in the test code
# names is under TEST_TREE_PATHS. A file a test reads outside them leaves the
# test cache blind to it. A file scan of a few seconds, with no build. Every
# .rs file the scan reads reaches this row (scope treekey, TREE_KEY_SCAN_DIRS),
# so a pull request that only adds a test runs it (inside the test cache
# self-test, scope tools, it did not, and main turned red: #7819). The
# self-test keeps the control: a probe read outside the key is named.
scope treekey local
step "$TREE_KEY_ROW" tree_key_scan
# The PowerVR backend's view of Mesa's csbgen packers (src/pvr/csbgen.rs and
# the C wrappers build.rs compiles, driver/src/pvr/generated/csbgen_wrap.c)
# is bindgen's output over driver/compat/pvr_csbgen_rs.h, committed so that no
# build needs libclang: regenerate it here and require the committed bytes.
# bindgen loads libclang at run time (clang-sys: LIBCLANG_PATH, else the
# usual places), which this machine has; a gate without it is a red row.
scope pvr toolscrate
step "gen     src/pvr/csbgen.rs + csbgen_wrap.c == bindgen" \
  cargo run -q -p yakogl-tools -- csbgen-bindings --check

# The display/SoC drivers (driver/rust, the yakogl-drivers crate): its own
# lint and its host tests against the register model (src/model.rs), with both
# SoC features, since no row above names the package. `cargo fmt --check` at the
# top already covers it (a workspace member).
# The one Slint sample's frame check (examples/slint/check): the
# AM62P reference table, the tolerance and the record words, on synthetic
# frames. The Zephyr images themselves are not built here.
scope samples
step "clippy  yakogl-slint-check" cargo clippy -p yakogl-slint-check --all-targets
step "test    yakogl-slint-check" cargo_test -p yakogl-slint-check
# The one triangle sample's scene and check (examples/triangle/check):
# the whole-window classification, the tolerance, the PICTURE packing and the
# shader texts against both offline tables, on synthetic frames.
step "clippy  yakogl-triangle-check" cargo clippy -p yakogl-triangle-check --all-targets
step "test    yakogl-triangle-check" cargo_test -p yakogl-triangle-check
# The femtovg example's scene and check (examples/femtovg/check): the
# whole-window classification (its class counts are v3d_gl_femtovg's C
# classifier's), the tolerances and the record words, on synthetic frames.
step "clippy  yakogl-femtovg-check" cargo clippy -p yakogl-femtovg-check --all-targets
step "test    yakogl-femtovg-check" cargo_test -p yakogl-femtovg-check
scope drivers pvr vivante
step "clippy  yakogl-drivers" cargo clippy -p yakogl-drivers --all-features --all-targets
# --all-features is not every arm that ships: a cfg arm can lint clean with all
# features on and fail with one of them off (78c4c208's fence-wait loop was
# the literal empty range 1..1 without pvr-fine-wait, which clippy refuses,
# and this row did not see it). So clippy each feature set an image or a
# knob builds, alone, with -D warnings: none, each SoC, the PowerVR rgxlayer
# alone and as the AM62P builds it, with each opt-in knob and both, the
# i.MX 8M Plus GC7000 side, the NanoPC-T6's (rk3588, mali: the watchdog
# glue, the GPU power-on, the Z3 firmware), the i.MX 95's GPU power-on
# over SCMI (imx95), and the Verdin iMX95's Mali image (imx95, rk3588,
# mali: yd_imx95_osal_up over the T6's OSAL). The V3D has no feature in this
# crate (its driver is C, driver/src/v3d). A new feature or knob joins this
# list.
drivers_clippy_arms() {
  local f
  for f in "" imx8mp am62p pvr am62p,pvr am62p,pvr,pvr-fine-wait am62p,pvr,pvr-kick-times \
    am62p,pvr,pvr-fine-wait,pvr-kick-times am62p,pvr,pvr-grow-scene imx8mp,vivante rk3588,mali imx95 \
    imx95,rk3588,mali; do
    echo "== yakogl-drivers features [$f]"
    cargo clippy -p yakogl-drivers --no-default-features --features "$f" --all-targets -- -D warnings ||
      { echo "clippy refused yakogl-drivers features [$f]"; return 1; }
  done
}
step "clippy  yakogl-drivers, each shipped feature arm (-D warnings)" drivers_clippy_arms
step "test    yakogl-drivers (register model)" cargo_test --no-fail-fast -p yakogl-drivers --all-features
# The Mali-G610's CSF firmware (Z3, driver/docs/nanopc-t6-mali.md, "The
# firmware (Z3)"), which is never committed: the board's mali_csffw.bin at
# MALI_CSFFW (tools/cts/deps.toml; when unset, deps-env.sh's place for it).
# The header driver/tools/mkmalifw.sh makes from it compiles, and the two
# tests that read it (ignored in the row above, which has no firmware) pass
# by name: the section list is the design page's table, and the boot over
# the MCU model reads interface 1.5.0 and gets the PING acknowledged.
# Without the file the row is a gap naming it (`needs`, as the AM62P image
# rows for pvr_fw_blob.h), never a pass and never a failure.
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
mali_csffw=${MALI_CSFFW:-$(tools/cts/deps-env.sh --layout)/mali-csffw/mali_csffw.bin}
scope drivers
needs "$mali_csffw" "tools/cts/deps-env.sh --build MALI_CSFFW fetches it, or name the board's file in MALI_CSFFW"
step "test    yakogl-drivers gpu::mali on the board's mali_csffw.bin (MALI_CSFFW, ${#MALI_CSFFW_TESTS[@]} tests by name)" \
  mali_csffw_check "$mali_csffw"
scope drivers pvr vivante
# The target it ships for: aarch64-unknown-none-softfloat (no FP/SIMD registers:
# the code runs at PRE_KERNEL_1 and in ISRs). With the target installed for the
# default toolchain that is a plain check; otherwise a nightly with rust-src
# builds core for it; with neither the row is a gap. The feature sets an image
# builds: all SoC drivers; the AM62P's (the GPU's rgxlayer and the display
# path); the i.MX 8M Plus GC7000 kernel side (gpu::vivante); the NanoPC-T6's
# (rk3588, mali, as driver/zephyr/CMakeLists.txt builds it); the i.MX 95's
# GPU power-on over SCMI (imx95, soc::imx95) and the Verdin iMX95's Mali
# image (imx95, rk3588, mali); and
# none (only the SoC-independent I2C driver, ip::sn65dsi8x).
drivers_softfloat_check() {
  local t=aarch64-unknown-none-softfloat f
  for f in imx8mp,am62p,pvr,vivante am62p,pvr imx8mp,vivante rk3588,mali imx95 imx95,rk3588,mali ""; do
    if rustup target list --installed 2>/dev/null | grep -qx "$t"; then
      cargo check -p yakogl-drivers --no-default-features --features "$f" --target "$t" || return 1
    else
      CARGO_FUTURE_INCOMPAT_REPORT_FREQUENCY=never cargo +nightly check -p yakogl-drivers \
        --no-default-features --features "$f" --target "$t" -Z build-std=core || return 1
    fi
  done
}
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat ||
  [ -d "$(rustc +nightly --print sysroot 2>/dev/null)/lib/rustlib/src/rust/library/core" ]; then
  step "check   yakogl-drivers (aarch64-unknown-none-softfloat)" drivers_softfloat_check
else
  gap "yakogl-drivers for aarch64-unknown-none-softfloat: neither the target (rustup target add) nor a nightly with rust-src"
fi
# The AM62P second-stage loader's logic (driver/samples/zephyr/boot_stage2/loader,
# the yakogl-boot-stage2 crate): lint, host tests (header, CRC-32, inflate) and
# the target it ships for, aarch64-unknown-none-softfloat (the jump is inline
# assembly there). The cross-check with am62p-mkboot.py is the tools row above.
step "clippy  yakogl-boot-stage2" cargo clippy -p yakogl-boot-stage2 --all-targets
step "test    yakogl-boot-stage2" cargo test --no-fail-fast -p yakogl-boot-stage2
stage2_softfloat_check() {
  local t=aarch64-unknown-none-softfloat
  if rustup target list --installed 2>/dev/null | grep -qx "$t"; then
    cargo clippy -p yakogl-boot-stage2 --target "$t"
  else
    CARGO_FUTURE_INCOMPAT_REPORT_FREQUENCY=never cargo +nightly clippy -p yakogl-boot-stage2 \
      --target "$t" -Z build-std=core
  fi
}
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat ||
  [ -d "$(rustc +nightly --print sysroot 2>/dev/null)/lib/rustlib/src/rust/library/core" ]; then
  step "clippy  yakogl-boot-stage2 (aarch64-unknown-none-softfloat)" stage2_softfloat_check
else
  gap "yakogl-boot-stage2 for aarch64-unknown-none-softfloat: neither the target (rustup target add) nor a nightly with rust-src"
fi
if command -v cc >/dev/null 2>&1; then
  step "cc      boot_stage2.h layout pins" cc -std=c11 -fsyntax-only -Wall -Wextra -Werror \
    -x c driver/samples/zephyr/boot_stage2/loader/include/boot_stage2.h
fi
if command -v cc >/dev/null 2>&1; then
  # The C view of the crate's structs, with the layout pins the Rust side
  # asserts too (driver/rust/include/yakogl_drivers.h).
  step "cc      yakogl_drivers.h layout pins" cc -std=c11 -fsyntax-only -Wall -Wextra -Werror \
    -x c driver/rust/include/yakogl_drivers.h
fi
# One Zephyr image per GPU, built with -DYAKOGL_WERROR=ON: our C files (the
# gl_test suite, the samples' main.c, the OSAL and the layout pins) compile
# without a warning. The cargo rows never compile them, so the i.MX8MP and
# AM62P gl_test images carried three unused-function warnings (cases 142,
# 145, 148, dispatched only on the V3D) that nothing reported. Zephyr's own
# files stay outside -Werror (tisci.c warns). ZEPHYR_WS is the west
# workspace; without one the rows are gaps. About 1 min an image on a warm
# host (56, 58 and 46 s measured), so not in --quick.
zephyr_werror_image() {
  local board="$1" sample="$2" dir="build/zephyr-werror/$3"
  shift 3
  local mods log="$dir.log" root="$PWD" src
  # An example (examples/<name>) or a probe (tools/probes/...) is named by its
  # path from the checkout; a sample by its name under driver/samples/zephyr;
  # ws:<path> is a path in the west workspace (ws:zephyr/samples/hello_world).
  case "$sample" in
    examples/* | tools/*) src="$root/$sample" ;;
    ws:*) src="$ZEPHYR_WS/${sample#ws:}" ;;
    *) src="$root/driver/samples/zephyr/$sample" ;;
  esac
  mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || return 1
  mkdir -p build/zephyr-werror
  row_private "$dir" # read by this row only, and built pristine (-p always)
  if ! (cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
    west build -p always -b "$board" -d "$root/$dir" "$src" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON "$@") >"$log" 2>&1 </dev/null; then
    # The whole log is the row's output: build/check-fail/ keeps it in the
    # CI's artifact, and its end (the lines check.sh prints) is the linker's
    # or ninja's own message, which a grep for 'error:' dropped (issue #25613).
    cat "$log"
    echo "(the whole log: $log)"
    return 1
  fi
  # EGL's display on Zephyr is the board layer's: the OSAL's present hook
  # (src/osal/osal_internal.h, yakogl_zephyr_present) is in an image of the
  # GL library with the board layer (CONFIG_YAKOGL_BOARD) and in no other. An
  # image without the layer then has no present op and single-buffered
  # window surfaces; a default that only refused at each swap left EGL
  # double-buffering with no display. NO_PRESENT_CHECK=1 leaves it out for a
  # sample that makes no GL call (gc_triangle): the linker drops the hook there.
  [ "${NO_PRESENT_CHECK-}" = 1 ] && return 0
  local syms has=0 want=0
  syms=$(nm --defined-only "$dir/zephyr/zephyr.elf") || { echo "nm could not read $dir/zephyr/zephyr.elf"; return 1; }
  grep -q ' yakogl_zephyr_present$' <<<"$syms" && has=1
  grep -q '^CONFIG_YAKOGL=y$' "$dir/zephyr/.config" &&
    grep -q '^CONFIG_YAKOGL_BOARD=y$' "$dir/zephyr/.config" && want=1
  [ "$has" = "$want" ] || {
    echo "$dir: yakogl_zephyr_present defined: $has, the GL library with CONFIG_YAKOGL_BOARD: $want (they must agree)"
    return 1
  }
}
# gc_triangle makes no GL call, so no present hook is linked: its image rows
# leave that check out.
zephyr_triangle_image() { NO_PRESENT_CHECK=1 zephyr_werror_image "$@"; }
# Every Zephyr image under tools/probes/rpi_5/ (each directory with a
# CMakeLists.txt and a prj.conf, whichever probes are there: no fixed list;
# common/ has neither file), built for rpi_5 with -Werror on our C files. One
# row for all of them, so a new probe needs no new row.
zephyr_rpi5_probe_images() {
  local d name n=0
  for d in tools/probes/rpi_5/*/; do
    d=${d%/}
    [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
    name=${d##*/}
    zephyr_werror_image rpi_5 "$d" "rpi_5-$name" || { echo "rpi_5 probe $name did not build"; return 1; }
    n=$((n + 1))
  done
  [ "$n" -gt 0 ] || { echo "no rpi_5 probe image under tools/probes/rpi_5/"; return 1; }
}
# The FDT walker's host test. Without dtc it prints a SKIPPED line and passes
# on 10 checks only, so the row is ok only with dtc and "fdt_walk: N checks,
# 0 failed" without a SKIPPED line. If it fails, test/test_fdt.c lines 211 to
# 231 hard-code dtc's layout of pi5_cut.dts (a different dtc may lay it out
# differently).
fdt_walk_test() {
  local out
  out=$(sh tools/probes/rpi_5/common/fdt/test/run.sh 2>&1) || { tail -20 <<<"$out"; return 1; }
  tail -5 <<<"$out"
  if grep -q SKIPPED <<<"$out"; then echo "the test skipped its dtc-built tree: not a pass"; return 1; fi
  grep -qE '^fdt_walk: [0-9]+ checks, 0 failed$' <<<"$out" || { echo "no 'fdt_walk: N checks, 0 failed' line (see test/test_fdt.c lines 211 to 231)"; return 1; }
}
# examples/triangle-rust for one board: it builds, and its main() is the
# Rust one. The kernel's weak main() (kernel/main_weak.c) also links, so an
# image whose link lost the Rust main would build and boot an empty main.
zephyr_triangle_rust_image() {
  local elf="build/zephyr-werror/$2/zephyr/zephyr.elf" syms
  zephyr_werror_image "$1" examples/triangle-rust "$2" || return 1
  syms=$(nm "$elf") || return 1
  grep -qE '^[0-9a-f]+ T main$' <<<"$syms" && grep -qE '^[0-9a-f]+ T triangle_rust_main$' <<<"$syms" || {
    grep -E ' (main|triangle_rust_main)$' <<<"$syms"
    echo "^ main() is not the Rust one (examples/triangle-rust/CMakeLists.txt)"
    return 1
  }
}
# The image without a compiler (the precompiled shaders of gl_test's ES 1.00
# set its whole back end): it builds, and neither the compiler nor the
# scratch region the OSAL lends it (zephyr_shaderc_scratch.c) is in it.
zephyr_precompiled_only_image() {
  local elf=build/zephyr-werror/am62p-precompiled-only/zephyr/zephyr.elf syms
  zephyr_werror_image verdin_am62p/am62p54/a53 gl_test am62p-precompiled-only \
    -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n \
    -DCONFIG_YAKOGL_SHADERC_PRECOMPILED_ONLY=y '-DCONFIG_YAKOGL_PRECOMPILED_APPS="gl_test_es100"' || return 1
  syms=$(nm "$elf") || return 1
  grep -q 'shaderc11precompiled5alone15SHC_PRECOMPILED' <<<"$syms" || {
    echo "the image has no SHC_PRECOMPILED back end"
    return 1
  }
  if grep -E 'yakogl_shaderc_scratch|shc_online_|7shaderc6online' <<<"$syms" | head -5 | grep .; then
    echo "^ the compiler or its scratch region is in the image without a compiler"
    return 1
  fi
}
# The direct-boot images (docs/notes/am62p-direct-boot.md,
# docs/notes/imx8mp-direct-boot.md): examples/triangle for each board's direct
# variant (the panel from cold, the boot-time marks), and the second-stage
# loader for each board with a payload linked in (a vector image from
# am62p-mkboot.py stage2-vectors, in the loader's own layout: the real
# payload needs the direct image, which the loader row does not build).
zephyr_direct_images() {
  # The direct images and the loader link Rust built with -Z build-std
  # (yakogl_add_rust_archive): a nightly, as the aarch64 cargo rows above use.
  local RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-nightly}"
  export RUSTUP_TOOLCHAIN
  local v="$PWD/build/stage2-check-images"
  rm -rf "$v"
  python3 tools/am62p-mkboot.py stage2-vectors "$v" > /dev/null || return 1
  zephyr_werror_image verdin_am62p/am62p54/a53/direct examples/triangle am62p-direct-triangle || return 1
  zephyr_werror_image verdin_imx8mp/mimx8ml8/a53/direct examples/triangle imx8mp-direct-triangle || return 1
  zephyr_werror_image verdin_am62p/am62p54/a53 boot_stage2 am62p-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  zephyr_werror_image verdin_imx8mp/mimx8ml8/a53 boot_stage2 imx8mp-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  nm build/zephyr-werror/am62p-boot-stage2/zephyr/zephyr.elf | grep -q ' bs2_payload_start$' || {
    echo "the AM62P loader has no linked payload"
    return 1
  }
  # The Verdin iMX95's (docs/notes/imx95-direct-boot.md, section 5): BL33 at
  # 0x90200000 with the counted way back (BOOT_STAGE2_COUNT) and the board
  # glue's WDOG3 arming linked.
  zephyr_werror_image verdin_imx95/mimx9596/a55 boot_stage2 imx95-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  local s95
  s95=$(nm --defined-only build/zephyr-werror/imx95-boot-stage2/zephyr/zephyr.elf) || return 1
  for s in bs2_payload_start bs2_count_run bs2_count_back yd_wdog32_start yd_wdog32_confirm verdin_imx95_reset; do
    grep -q " $s\$" <<<"$s95" || { echo "the Verdin iMX95 loader does not link $s"; return 1; }
  done
  grep -q '^CONFIG_SRAM_BASE_ADDRESS=0x90200000$' build/zephyr-werror/imx95-boot-stage2/zephyr/.config ||
    { echo "the Verdin iMX95 loader is not linked at 0x90200000 (BL33)"; return 1; }
}
# The NanoPC-T6 image (Z1): it builds, and its watchdog glue is in it: the
# EARLY hook resets the GIC's EOI mode, the report, the feeder, and the image
# carries the marker driver/tools/kexec-zephyr/nanopc-t6.sh requires. That
# WDT0 is armed before every init hook (from z_arm64_el1_plat_init, MMU off)
# is checked after every nanopc_t6 image's link, this one's included:
# driver/zephyr/lib/board/nanopc_t6/check_early_hooks.cmake.
zephyr_nanopc_t6_image() {
  local dir=build/zephyr-werror/nanopc_t6 syms marker
  zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_hello nanopc_t6 || return 1
  syms=$(nm "$dir/zephyr/zephyr.elf") || return 1
  for s in yd_t6_early_arm __init_t6_gic_eoi_reset __init_t6_wdt_report __init_t6_wdt_feed_start; do
    grep -qE " $s\$" <<<"$syms" || { echo "zephyr.elf has no $s: the nanopc_t6 watchdog glue is not in the image"; return 1; }
  done
  marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
}
# Z3's probe (t6_fw) and Z4's (t6_submit) embed the CSF firmware,
# driver/src/fw/mali_csffw_blob.h (gitignored, never committed); $2 names
# the probe. With the board's file at <fw> the header is
# made from it first (driver/tools/mkmalifw.sh), and replaced only when its
# bytes differ, so a header from another file never builds the image; without
# the file an existing header is used, as the AM62P rows use pvr_fw_blob.h.
# The two rows may run at once (--jobs): each makes its own copy and renames
# it into place, so neither build reads a header half written by the other.
# zephyr_nanopc_t6_fw_image <fw> <name> [<sample> <dir>]: the probe
# tools/probes/nanopc_t6/<name> by default; <name> also names the row's own
# copy of the header.
zephyr_nanopc_t6_fw_image() {
  mali_csffw_header "$1" "$2" || return 1
  zephyr_werror_image nanopc_t6 "${3:-tools/probes/nanopc_t6/$2}" "${4:-nanopc_$2}"
}
# mali_csffw_header <fw> <name>: driver/src/fw/mali_csffw_blob.h made from
# <fw> when it is there, as above (<name> names this row's own copy).
mali_csffw_header() {
  local f="$1" probe="$2" h=driver/src/fw/mali_csffw_blob.h t="build/zephyr-werror/mali_csffw_blob.$2.h"
  if [ -f "$f" ]; then
    mkdir -p build/zephyr-werror
    bash driver/tools/mkmalifw.sh "$f" "$t" || return 1
    cmp -s "$t" "$h" || { mkdir -p "${h%/*}" && cp "$t" "$h.$probe.new" && mv "$h.$probe.new" "$h"; } || return 1
  fi
}
# A GL image on the NanoPC-T6's Mali, <fw> <sample> <build name> (gl_test:
# driver/samples/zephyr/gl_test, boards/nanopc_t6.conf; examples/triangle:
# the board layer, driver/zephyr/lib/board/nanopc_t6/app.conf): it builds
# with the firmware embedded (its link checks that WDT0 is armed before
# every init hook, check_early_hooks.cmake), and the image is one
# driver/tools/kexec-zephyr/nanopc-t6.sh would load: one
# watchdog marker, the RAM footprint (the AArch64 header's image_size) inside
# zephyr,sram (the window), and the file at most kexec_zephyr's 64 MiB
# (IMG_MAX). The file is also smaller than the carve-out: the OSAL's memory
# is .noinit (src/osal/zephyr_mali.c) and must not be in zephyr.bin, where
# the carve-out would count against IMG_MAX.
zephyr_nanopc_t6_mali_image() {
  local dir="build/zephyr-werror/$3" bin footprint size window marker carve
  zephyr_nanopc_t6_fw_image "$1" "${2##*/}" "$2" "$3" || return 1
  bin="$dir/zephyr/zephyr.bin"
  marker=$(strings -n 20 "$bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  size=$(stat -c %s "$bin")
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  [ "$size" -le $((64 << 20)) ] || { echo "zephyr.bin is $size bytes; kexec_zephyr reads at most 64 MiB"; return 1; }
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  carve=$(sed -n 's/^CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=//p' "$dir/zephyr/.config")
  [ -n "$carve" ] && [ "$size" -lt "$carve" ] || {
    echo "zephyr.bin is $size bytes, not under the carve-out's ${carve:-?}: the file holds the GPU's memory"
    return 1
  }
}
# examples/triangle on the Verdin iMX95 (i.MX 95, Mali-G310; the board
# driver/boards/toradex/verdin_imx95, the glue driver/zephyr/lib/board/
# verdin_imx95): built only, no board yet (docs/standalone-boot.md, "Toradex
# Verdin iMX95"). It builds for the Mali with the board layer and the CSF
# firmware embedded (the T6's file, $1, made into the header as
# zephyr_nanopc_t6_fw_image does), and the image is what that section's
# U-Boot route would load: the RAM footprint (the AArch64 header's
# image_size) inside zephyr,sram; the GPU's bring-up in it (the firmware's
# line and the SCMI power-on's lines, once each; no "STUB:" line about the
# GPU); the screen in it on its default output, the X12 LVDS display
# (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY and _DISPLAY_X12_LVDS, the board
# layer's display lines once each and the X12 line, verdin_imx95_lvds.c,
# yd_imx95_lvds_up linked, and no "no display yet" refusal); and WDOG3's
# (driver/zephyr/lib/board/verdin_imx95/verdin_imx95_wdog.c): its armed line
# and the board layer's "board: watchdog armed" once each, its arming entry
# (ip::wdog32's yd_wdog32_start) linked, and no "STUB:" line about the watchdog;
# and the record without a console (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM,
# verdin_imx95_record.c): its sink line once and the BBM store
# (yd_imx95_bbm_record_store, soc::imx95::bbm) linked, the record
# tools/board.sh imx95 reads back from Linux (docs/standalone-boot.md).
zephyr_verdin_imx95_triangle_image() {
  local dir=build/zephyr-werror/verdin_imx95-triangle bin footprint window line n
  mali_csffw_header "$1" verdin_imx95-triangle || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 examples/triangle verdin_imx95-triangle || return 1
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config" ||
    { echo "the image has no display (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS=y$' "$dir/zephyr/.config" ||
    { echo "the image's screen is not the X12 LVDS display (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM=y$' "$dir/zephyr/.config" ||
    { echo "the image keeps no record in the BBM GPRs (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM)"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  for line in 'verdin_imx95: WDOG3 armed: CS 0x%08x' 'board: watchdog armed' \
    'verdin_imx95: CSF firmware %u bytes embedded' \
    'verdin_imx95: GPU on over SCMI: ' 'verdin_imx95: the SCMI power-on stopped: ' \
    'verdin_imx95: display up: ' 'verdin_imx95: display stopped: ' \
    'verdin_imx95: display: X12 LVDS' \
    'verdin_imx95: record sink: BBM GPR4..7 over SCMI (%s)'; do
    n=$(strings -n 20 "$bin" | grep -cF "$line") || true
    [ "$n" = 1 ] || { echo "zephyr.bin carries '$line' ${n:-0} times, not once"; return 1; }
  done
  n=$(strings -n 20 "$bin" | grep -c 'verdin_imx95: STUB: .*\(Mali\|watchdog\)') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin still carries a Mali or watchdog STUB line"; return 1; }
  n=$(strings -n 20 "$bin" | grep -c 'verdin_imx95: no display yet') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin still carries the no-display refusal"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_start$' ||
    { echo "zephyr.elf does not link yd_wdog32_start (WDOG3's arming)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_bbm_record_store$' ||
    { echo "zephyr.elf does not link yd_imx95_bbm_record_store (the record's BBM sink)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_lvds_up$' ||
    { echo "zephyr.elf does not link yd_imx95_lvds_up (the X12 picture)"; return 1; }
}
# Every Zephyr image under tools/probes/verdin_imx95/ (a directory with a
# CMakeLists.txt and a prj.conf: imx95_wdog, imx95_scmi, imx95_ident,
# imx95_fw, imx95_dsi_ids, imx95_lvds_ids as present;
# tools/probes/verdin_imx95/README.md),
# built for the Verdin iMX95's A55 with -Werror on our C files: built only,
# the board is not in the farm. One row for all of them, so a new probe needs
# no new row. imx95_fw embeds the CSF firmware ($1, made into the header as
# the triangle row does). Each image carries the WDOG3 arming of the board
# glue (yd_wdog32_start linked, "board: watchdog armed" once) and its probe's
# verdict lines; imx95_wdog alone is built with the feeding off.
zephyr_verdin_imx95_probe_images() {
  local d name n=0 dir bin c
  mali_csffw_header "$1" verdin_imx95-probes || return 1
  for d in tools/probes/verdin_imx95/*/; do
    d=${d%/}
    [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
    name=${d##*/}
    dir=build/zephyr-werror/verdin_imx95-$name
    bin=$dir/zephyr/zephyr.bin
    zephyr_werror_image verdin_imx95/mimx9596/a55 "$d" "verdin_imx95-$name" ||
      { echo "verdin_imx95 probe $name did not build"; return 1; }
    nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_start$' ||
      { echo "$name: zephyr.elf does not link yd_wdog32_start (WDOG3's arming)"; return 1; }
    c=$(strings -n 20 "$bin" | grep -cF 'board: watchdog armed') || true
    [ "$c" = 1 ] || { echo "$name: zephyr.bin carries 'board: watchdog armed' ${c:-0} times, not once"; return 1; }
    c=$(strings -n 8 "$bin" | grep -cE "^$name: (PASS|FAIL)") || true
    [ "${c:-0}" -gt 0 ] || { echo "$name: zephyr.bin carries no '$name: PASS' or '$name: FAIL' line"; return 1; }
    if [ "$name" = imx95_wdog ]; then
      grep -q '^# CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED is not set$' "$dir/zephyr/.config" ||
        { echo "imx95_wdog is built with WDOG3 fed: its pass is the unfed reset"; return 1; }
    elif grep -q '^# CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED is not set$' "$dir/zephyr/.config"; then
      echo "$name is built with WDOG3 unfed: only imx95_wdog may be"; return 1
    fi
    n=$((n + 1))
  done
  [ "$n" -gt 0 ] || { echo "no verdin_imx95 probe image under tools/probes/verdin_imx95/"; return 1; }
}
# gl_test on the Verdin iMX95's Mali-G310 (driver/samples/zephyr/gl_test with
# verdin_imx95.conf after the board layer's app.conf, ../common/
# verdin_imx95.cmake; src/main_mali.c, the T6's main): built only, no board
# yet (docs/notes/pre-study-imx95.md, B5). It builds with the firmware
# embedded ($1, as the triangle row), and the image is a read-back image the
# U-Boot route would load: the board layer on, the display off
# (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY not y, no display line in the file), the
# RAM footprint (the AArch64 header's image_size) inside zephyr,sram, the file
# smaller than the carve-out (the OSAL's memory is .noinit, not in zephyr.bin),
# the build line, the GPU's bring-up lines and WDOG3's armed line once each,
# and the record's BBM sink (board-sh's verdin_imx95_record.c) linked.
zephyr_verdin_imx95_gltest_image() {
  local dir=build/zephyr-werror/verdin_imx95-gl_test bin footprint size window carve line n
  mali_csffw_header "$1" verdin_imx95-gl_test || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 gl_test verdin_imx95-gl_test || return 1
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_BOARD_VERDIN_IMX95=y$' "$dir/zephyr/.config" ||
    { echo "the image has no board layer (CONFIG_YAKOGL_BOARD_VERDIN_IMX95)"; return 1; }
  # the record's sink: board_finish() stores the last record through
  # board_sink_store(), which verdin_imx95_record.c makes the BBNSM GPR4..7
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM=y$' "$dir/zephyr/.config" ||
    { echo "the image has no BBM record sink (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_bbm_record_store$' ||
    { echo "zephyr.elf does not link yd_imx95_bbm_record_store (the record's BBM sink)"; return 1; }
  if grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config"; then
    echo "the read-back image brings the display up (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y)"
    return 1
  fi
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  size=$(stat -c %s "$bin")
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  carve=$(sed -n 's/^CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=//p' "$dir/zephyr/.config")
  [ -n "$carve" ] && [ "$size" -lt "$carve" ] || {
    echo "zephyr.bin is $size bytes, not under the carve-out's ${carve:-?}: the file holds the GPU's memory"
    return 1
  }
  for line in 'vi95_gl_test: build %s' 'verdin_imx95: WDOG3 armed: CS 0x%08x' 'board: watchdog armed' \
    'verdin_imx95: CSF firmware %u bytes embedded' \
    'verdin_imx95: GPU on over SCMI: ' 'verdin_imx95: the SCMI power-on stopped: '; do
    n=$(strings -n 20 "$bin" | grep -cF "$line") || true
    [ "$n" = 1 ] || { echo "zephyr.bin carries '$line' ${n:-0} times, not once"; return 1; }
  done
  n=$(strings -n 20 "$bin" | grep -cF 'verdin_imx95: display up: ') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin carries the display's bring-up line: the panel is in the image"; return 1; }
}
# glmark2-es2 for the Verdin iMX95 (driver/samples/zephyr/glmark2 with
# boards/verdin_imx95_mimx9596_a55.conf): it builds with the firmware embedded
# ($1) from the glmark2 checkout GLMARK2_SRC, for the Mali with the board layer
# and the panel on, the RAM footprint inside zephyr,sram.
zephyr_verdin_imx95_glmark2_image() {
  local dir=build/zephyr-werror/verdin_imx95-glmark2 bin footprint window
  mali_csffw_header "$1" verdin_imx95-glmark2 || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 glmark2 verdin_imx95-glmark2 "-DGLMARK2_SRC=$GLMARK2_SRC" || return 1
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_BOARD_VERDIN_IMX95=y$' "$dir/zephyr/.config" ||
    { echo "the image has no board layer (CONFIG_YAKOGL_BOARD_VERDIN_IMX95)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config" ||
    { echo "the glmark2 image runs on the panel: CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY is not y"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
}
# The STM32MP257F-DK's return-trial image (mp2_hello, issues #7 and #1281)
# with the board layer's OP-TEE watchdog on (its prj.conf leaves it off, for
# the runner's MP2_NO_WATCHDOG=1 step): it builds, and it carries the layer's
# watchdog marker once (driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c, the
# "gc_wdog_arm: armed" line tools/board-stm32mp2.sh refuses an image
# without). That the layer's early code is what the image runs is checked
# after every stm32mp2 image's link (stm32mp2/check_early_hooks.cmake).
zephyr_stm32mp2_hello_image() {
  local dir=build/zephyr-werror/stm32mp257f_dk-mp2_hello marker
  zephyr_werror_image stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_hello \
    stm32mp257f_dk-mp2_hello -DCONFIG_YAKOGL_STM32MP2_WDOG=y || return 1
  marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^gc_wdog_arm: armed OP-TEE arm,smc-wdt ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
}
# No input key: an image's inputs include the west workspace and the Zephyr
# SDK, thousands of files outside the checkout, and a module edited in place
# moves no revision check.sh could read; so the images are built every time.
if [ "$QUICK" -eq 0 ]; then
  scope pvr vivante v3d gltest drivers samples precompile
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
    # The AM62P images embed the PowerVR firmware, driver/src/fw/pvr_fw_blob.h
    # (gitignored, never committed).
    needs_pvr_fw_blob() { needs driver/src/fw/pvr_fw_blob.h "make it with driver/tools/mkfwblob.sh"; }
    scope pvr gltest drivers samples precompile
    needs_pvr_fw_blob
    step "zephyr  am62p gl_test image, -Werror on our C files" zephyr_werror_image \
      verdin_am62p/am62p54/a53 gl_test am62p \
      -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n
    needs_pvr_fw_blob
    step "zephyr  am62p gl_test image without a compiler (precompiled shaders only), -Werror" \
      zephyr_precompiled_only_image
    scope vivante gltest drivers samples
    step "zephyr  imx8mp gl_test image, -Werror on our C files" zephyr_werror_image \
      verdin_imx8mp/mimx8ml8/a53 gl_test imx8mp -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y
    # gc_triangle (the three-apex read-back check) for the i.MX8MP and the
    # STM32MP257F-DK, and the DK's gl_test image (its first case runs there).
    step "zephyr  imx8mp gc_triangle image, -Werror on our C files" zephyr_triangle_image \
      verdin_imx8mp/mimx8ml8/a53 gc_triangle imx8mp-gc_triangle
    step "zephyr  stm32mp257f-dk gc_triangle image, -Werror on our C files" zephyr_triangle_image \
      stm32mp257f_dk/stm32mp257fxx/a35 gc_triangle stm32mp257f-dk-gc_triangle
    step "zephyr  stm32mp257f-dk gl_test image, -Werror on our C files" zephyr_werror_image \
      stm32mp257f_dk/stm32mp257fxx/a35 gl_test stm32mp257f-dk-gl_test -DCONFIG_GL_TEST_MP2_SET_HEAD=y
    # The DK's board-session images (issues #7, #1281): the return trial
    # (mp2_hello, with the watchdog marker), the identity and the GPU power
    # probes, and the fence and clear samples (no GL call, as gc_triangle:
    # no present hook to check).
    step "zephyr  stm32mp257f_dk mp2_hello image (the return trial, the watchdog marker), -Werror on our C files" \
      zephyr_stm32mp2_hello_image
    step "zephyr  stm32mp257f_dk mp2_identify image, -Werror on our C files" zephyr_werror_image \
      stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_identify stm32mp257f_dk-mp2_identify
    step "zephyr  stm32mp257f_dk mp2_gpu image (GPU power and identity), -Werror on our C files" zephyr_werror_image \
      stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_gpu stm32mp257f_dk-mp2_gpu
    step "zephyr  stm32mp257f_dk gc_fence image, -Werror on our C files" zephyr_triangle_image \
      stm32mp257f_dk/stm32mp257fxx/a35 gc_fence stm32mp257f_dk-gc_fence
    step "zephyr  stm32mp257f_dk gc_clear image, -Werror on our C files" zephyr_triangle_image \
      stm32mp257f_dk/stm32mp257fxx/a35 gc_clear stm32mp257f_dk-gc_clear
    scope v3d gltest drivers samples
    step "zephyr  rpi4 gl_test image, -Werror on our C files" zephyr_werror_image rpi_4b gl_test rpi4
    # The examples (examples/README.md): each one built for the three boards
    # (the NanoPC-T6's triangle is with its Mali images below), its board
    # files the board layer's app.conf and app.overlay.
    scope pvr drivers samples
    needs_pvr_fw_blob
    step "zephyr  am62p examples/triangle image, -Werror on our C files" zephyr_werror_image \
      verdin_am62p/am62p54/a53 examples/triangle am62p-triangle
    scope vivante drivers samples
    step "zephyr  imx8mp examples/triangle image, -Werror on our C files" zephyr_werror_image \
      verdin_imx8mp/mimx8ml8/a53 examples/triangle imx8mp-triangle
    scope v3d drivers samples
    step "zephyr  rpi4 examples/triangle image, -Werror on our C files" zephyr_werror_image \
      rpi_4b examples/triangle rpi4-triangle
    scope pvr drivers samples
    needs_pvr_fw_blob
    step "zephyr  am62p examples/triangle-rust image, -Werror on our C files, the Rust main" \
      zephyr_triangle_rust_image verdin_am62p/am62p54/a53 am62p-triangle-rust
    scope vivante drivers samples
    step "zephyr  imx8mp examples/triangle-rust image, -Werror on our C files, the Rust main" \
      zephyr_triangle_rust_image verdin_imx8mp/mimx8ml8/a53 imx8mp-triangle-rust
    scope v3d drivers samples
    step "zephyr  rpi4 examples/triangle-rust image, -Werror on our C files, the Rust main" \
      zephyr_triangle_rust_image rpi_4b rpi4-triangle-rust
    scope pvr vivante drivers samples tools
    needs_pvr_fw_blob
    step "zephyr  direct-boot images: am62p and imx8mp triangle (direct variants), boot_stage2 for both and for verdin_imx95, -Werror" \
      zephyr_direct_images
    scope drivers samples
    step "zephyr  nanopc_t6 t6_hello image (Z1, the watchdog glue), -Werror on our C files" \
      zephyr_nanopc_t6_image
    # The GPU power-on sample (Z1's second half) is C the gate must compile.
    step "zephyr  nanopc_t6 t6_gpu image (Z1, GPU power-on), -Werror on our C files" \
      zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_gpu nanopc_t6_gpu
    # Z2's probe (AS0's page tables, the cache flush round trip) likewise.
    step "zephyr  nanopc_t6 t6_mmu image (Z2, AS0 and a cache flush), -Werror on our C files" \
      zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_mmu nanopc_t6_mmu
    # D2's probe (the display adopt after a crash kexec) likewise.
    step "zephyr  nanopc_t6 t6_display image (D2, the display adopt), -Werror on our C files" \
      zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_display nanopc_t6_display
    # D8's probe (the cold display bring-up after a normal kexec) likewise.
    step "zephyr  nanopc_t6 t6_cold image (D8, the cold display bring-up), -Werror on our C files" \
      zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_cold nanopc_t6_cold
    # Z3's probe (the firmware boot): without the board's mali_csffw.bin and
    # without a header made from it the row is a gap naming the file.
    needs_mali_csffw() {
      if [ -f "$mali_csffw" ] || [ ! -f driver/src/fw/mali_csffw_blob.h ]; then
        needs "$mali_csffw" "the board's CSF firmware, from which driver/tools/mkmalifw.sh makes driver/src/fw/mali_csffw_blob.h: tools/cts/deps-env.sh --build MALI_CSFFW fetches it, or name the board's file in MALI_CSFFW"
      fi
    }
    needs_mali_csffw
    step "zephyr  nanopc_t6 t6_fw image (Z3, the firmware boot), -Werror on our C files" \
      zephyr_nanopc_t6_fw_image "$mali_csffw" t6_fw
    # Z4's probe (one frame submitted from our kernel side) embeds the same
    # firmware: the same gap without it.
    needs_mali_csffw
    step "zephyr  nanopc_t6 t6_submit image (Z4), -Werror on our C files" \
      zephyr_nanopc_t6_fw_image "$mali_csffw" t6_submit
    # gl_test on the Mali (the GL core, the online compiler, the Mali backend,
    # the OSAL over our own kernel side): the same firmware, the same gap.
    scope mali gltest drivers samples
    needs_mali_csffw
    step "zephyr  nanopc_t6 gl_test image (Mali), -Werror on our C files, fits the kexec window" \
      zephyr_nanopc_t6_mali_image "$mali_csffw" gl_test nanopc_t6-gl_test
    # The triangle example on the board layer (its window at the carve-out's
    # end, the screen adopted at the first show): the same firmware, the same
    # gap, the same fit.
    scope mali drivers samples
    needs_mali_csffw
    step "zephyr  nanopc_t6 examples/triangle image (Mali, the board layer), -Werror on our C files, fits the kexec window" \
      zephyr_nanopc_t6_mali_image "$mali_csffw" examples/triangle nanopc_t6-triangle
    # examples/triangle on the Verdin iMX95's A55 (Mali-G310): built only,
    # with the same firmware embedded: the same gap without it.
    scope mali drivers samples
    needs_mali_csffw
    step "zephyr  verdin_imx95 examples/triangle image (Mali-G310, built only), -Werror on our C files" \
      zephyr_verdin_imx95_triangle_image "$mali_csffw"
    # The Verdin iMX95's first-session probes (tools/probes/verdin_imx95):
    # imx95_fw embeds the same firmware, the same gap without it.
    needs_mali_csffw
    step "zephyr  verdin_imx95 probe images (tools/probes/verdin_imx95/*, built only), -Werror on our C files" \
      zephyr_verdin_imx95_probe_images "$mali_csffw"
    # gl_test on the Verdin iMX95's Mali-G310 (read-back, no display): the
    # same firmware, the same gap.
    scope mali gltest drivers samples
    needs_mali_csffw
    step "zephyr  verdin_imx95 gl_test image (Mali-G310, read-back, built only), -Werror on our C files" \
      zephyr_verdin_imx95_gltest_image "$mali_csffw"
    # glmark2-es2 on the Verdin iMX95's Mali-G310 (driver/samples/zephyr/
    # glmark2, boards/verdin_imx95_mimx9596_a55.conf): built only. It needs
    # the same firmware and a glmark2 checkout (GLMARK2_SRC); without either
    # the row is a gap naming it (one gap at a time: the glmark2 tree wins).
    scope mali drivers samples
    needs_mali_csffw
    if [ ! -f "${GLMARK2_SRC-}/src/default-benchmarks.h" ]; then
      needs "${GLMARK2_SRC-}/src/default-benchmarks.h" "no glmark2 checkout at GLMARK2_SRC='${GLMARK2_SRC-}' (set GLMARK2_SRC; tools/cts/deps-env.sh --build GLMARK2_SRC)"
    fi
    step "zephyr  verdin_imx95 glmark2 image (Mali-G310, panel on, built only), -Werror on our C files" \
      zephyr_verdin_imx95_glmark2_image "$mali_csffw"
    scope drivers samples
    step "zephyr  rpi_5 probe images (tools/probes/rpi_5/*), -Werror on our C files" \
      zephyr_rpi5_probe_images
    # The Raspberry Pi Zero 2 W: Zephyr's hello_world for rpi_zero_2w with the
    # pin, the board and SoC from driver/ (carried from upstream Zephyr,
    # driver/UPSTREAM.zephyr-rpi_zero_2w). Built, not run on a board: the row
    # says the carried files build against the pin's arch code and drivers.
    step "zephyr  rpi_zero_2w hello_world image (board and SoC carried from upstream), built not run" \
      zephyr_werror_image rpi_zero_2w ws:zephyr/samples/hello_world rpi_zero_2w
    # The rows of the zephyr kind the check.rows files and the scripts'
    # headers declare (`row: zephyr ...`, tools/check_rows.py --blocks,
    # issue #25328), each with the scope, lanes, input key and needed file of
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
      [ -z "${block[8]}" ] || weight "${block[8]}"
      step "${block[2]}" "${block[@]:9}"
    done <<< "${block_rows-}"
  else
    gap "zephyr images: no west workspace at ZEPHYR_WS='${ZEPHYR_WS-}' (set ZEPHYR_WS): our C files were NOT compiled with -Werror"
  fi
fi

# The FDT walker of the rpi_5 probes (host cc with ASan/UBSan, no Zephyr); its
# full run needs dtc, so without it the row is a gap, not the 10-check pass.
scope drivers samples
if command -v dtc >/dev/null 2>&1; then
  step "test    rpi_5 fdt_walk host test (ASan/UBSan, dtc-built tree)" fdt_walk_test
else
  gap "rpi_5 fdt_walk host test: dtc is not on PATH (install device-tree-compiler): the dtc-built tree was NOT tested"
fi

# The precompiled tables (yakogl-precompile, tools/precompile/prove.sh): for
# each build, the whole list's table made twice is the same bytes, each of
# its rows is what the compiler makes for that row alone in a fresh cache,
# each source's row and code-byte counts in it and in two applications'
# sublists (femtovg; gl_test's ES 1.00 build) are the run's file under
# tests/fixtures/precompile_counts/, and it compiles against the library. Measured on a warm tree, the tool's
# build for each feature set included: 51 s (PowerVR), 164 s (GC7000), 35 s
# and 5 s (their ES 2.0 builds), so not in --quick.
#
# Then the Mesa table from the same list: tools/glsl2usc.sh, which reads its
# inputs and variants from tools/shaders/precompiled.list, regenerates
# tests/reference/blobs.rs byte for byte with the toolchain the table records
# (PCO_SHC; GLSLANG; GLSL2USC_CACHE keeps a rerun at about 3.5 minutes).
# Without PCO_SHC the row is a gap: the list's PowerVR half was not shown to
# be the committed table's.
# The input key of the table proofs (tools/precompile/prove.sh FEATURES): the
# tool and the library's rlib it builds and runs (their bytes hold everything
# they were compiled from), the toolchain (rustc compiles the table against
# the rlib), and what the tool reads at run time, measured with strace on
# 2026-10-12 (gpu-vivante,report-es2): the list and its sources
# (tools/shaders), the pinned counts (tests/fixtures/precompile_counts/) and
# the refusal lists (tests/fixtures/precompile_*, online_refused_*). Not in
# the key: the commit and `git status`, which the tool writes into the table
# as its mark. `--verify`
# does compare marks, but the two it compares are made by the same row from
# the same checkout, so the commit's value cannot change the verdict; a
# checkout that changes during the row can (seen 2026-10-12: a file edited
# while the GC7000 proof ran gave "+dirty" in one mark only), which is why
# the rows that edit the checkout run alone (`uses w:tree`).
key_prove() {
  local out tool rlib
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    echo "artefacts of $1: not built (YAKOGL_CHECK_INPUT_KEYS)"
  else
    out=$(tools/precompile/prove.sh --artefacts "$1") || return 1
    read -r tool rlib <<< "$out"
    key_program tool "$tool" && key_exe rlib "$rlib" || return 1
  fi
  key_toolchain && key_tree tools/precompile/prove.sh tools/shaders tests/fixtures/precompile_counts \
    ':(glob)tests/fixtures/precompile_*' ':(glob)tests/fixtures/online_refused_*'
}
# The input key of the Mesa table (mesa_table_repro): the yakogl-tools
# binary tools/glsl2usc.sh runs (`cargo run`, so its bytes), pco_shc and
# glslang (their bytes), the variables the tool reads, and the files it
# reads, measured with strace on 2026-10-12: glsl2usc.sh, the list and its
# sources (tools/shaders) and the committed table it is compared with. Not
# in the key: GLSL2USC_CACHE, a memo of pco_shc's output whose entries are
# keyed by the text, the stage, the variant, the tools' ids and the options
# (cache_key_material in tools/yakogl-tools/src/glsl2usc.rs), so an entry
# is what pco_shc makes.
key_mesa_table() {
  local exe glslang
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    echo "yakogl-tools: not built (YAKOGL_CHECK_INPUT_KEYS)"
  elif [ -n "${YAKOGL_TOOLS-}" ]; then
    key_program yakogl-tools "$YAKOGL_TOOLS" || return 1
  else
    exe=$(cargo build -q -p yakogl-tools --message-format=json | python3 -c '
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "yakogl-tools" and m.get("executable"):
        print(m["executable"])') || return 1
    key_program yakogl-tools "$exe" || return 1
  fi
  key_program pco_shc "${PCO_SHC-}" || return 1
  glslang=$(command -v "${GLSLANG:-glslangValidator}") && key_program glslang "$glslang" || return 1
  env | grep -E '^(PCO_DEBUG|GLSL2USC_OPT|GLSL2USC_UNROLL|GLSL2USC_KEEP|YAKOGL_TOOLS_ROOT)=' | sort
  key_tree tools/glsl2usc.sh tools/shaders tests/reference/blobs.rs
}
mesa_table_repro() {
  local out=build/mesa-repro/blobs.rs log=build/mesa-repro/glsl2usc.log
  mkdir -p build/mesa-repro && rm -f "$out"
  if ! env -u GLSL2USC_NEW_REFERENCE GLSL2USC_OUT="$PWD/$out" tools/glsl2usc.sh >"$log" 2>&1; then
    tail -20 "$log"
    return 1
  fi
  # The rows are the reference. The header's `// toolchain:` line names the
  # pco_shc and glslang BINARIES (the first 12 hex digits of their SHA-256),
  # and two hosts' builds of one Mesa source differ in that hash while every
  # USC row is the same (tools/pco_shc/build_pco_shc.sh, 2026-10-07 vs
  # 2026-10-10). So the ids are printed as provenance and the rows are
  # compared byte for byte; a pco_shc whose rows differ still fails here.
  local recorded here
  recorded=$(grep -m1 '^// toolchain: ' tests/reference/blobs.rs | cut -c15-)
  here=$(grep -m1 '^// toolchain: ' "$out" | cut -c15-)
  cmp <(grep -v '^// toolchain: ' "$out") <(grep -v '^// toolchain: ' tests/reference/blobs.rs) || {
    echo "the table glsl2usc.sh makes from precompiled.list is not tests/reference/blobs.rs (log: $log)"
    echo "  recorded toolchain: $recorded"
    echo "  this host:          $here"
    return 1
  }
  echo "$(grep -c '^    ShcBlob {$' "$out") rows, byte for byte (recorded $recorded; this host $here)"
}
if [ "$QUICK" -eq 0 ]; then
  for f in gpu-powervr gpu-vivante gpu-powervr,report-es2 gpu-vivante,report-es2; do
    config_scopes "$f"
    scope "$CONFIG_SCOPES" precompile
    uses w:precompile-bin
    rowkey key_prove "$f"
    step "gen     precompiled table $f: deterministic, rows == fresh compiles, counts pinned, compiles" \
      tools/precompile/prove.sh "$f"
  done
  scope pvr precompile
  if [ -n "${PCO_SHC-}" ] && [ -x "${PCO_SHC-}" ]; then
    rowkey key_mesa_table
    step "gen     tests/reference/blobs.rs == tools/glsl2usc.sh on precompiled.list (pco_shc)" mesa_table_repro
  else
    gap "tests/reference/blobs.rs from precompiled.list: no pco_shc at PCO_SHC='${PCO_SHC-}' (set PCO_SHC, GLSLANG, GLSL2USC_CACHE): the list was NOT shown to make the committed table"
  fi
  # The partial render's load shader (tools/pco_shc/spm_load/) regenerated
  # with the same Mesa build's capture_spm_load (tools/pco_shc/README.md)
  # and compared byte for byte. The program is tools/cts/deps.toml's
  # PCO_SPM_LOAD_CAPTURE (deps-env.sh prints it; `deps-env.sh --check` says
  # missing on a host prepared before the entry, and `--build
  # PCO_SPM_LOAD_CAPTURE` makes it beside pco_shc); without the variable it
  # is looked for beside PCO_SHC: the tools/README.md form (PCO_SHC in the
  # build directory, or a link into it), then the deps layout's tree at
  # <PCO_SHC's directory>.src. Without PCO_SHC the row is a gap; with a
  # PCO_SHC and no program (a host prepared before the entry) the row is a
  # gap naming the build, never a pass.
  spm_load_capture() {
    local p
    for p in "${PCO_SPM_LOAD_CAPTURE-}" \
             "$(dirname "$(readlink -f "$PCO_SHC")")/capture_spm_load" \
             "$(dirname "$PCO_SHC").src/mesa-26.2.1/build/src/imagination/vulkan/capture_spm_load"; do
      if [ -n "$p" ] && [ -x "$p" ]; then echo "$p"; return 0; fi
    done
    return 1
  }
  key_spm_load() {
    key_program capture_spm_load "$1" || return 1
    key_tree tools/pco_shc/gen_spm_load.py tools/pco_shc/spm_load
  }
  scope pvr
  if [ -z "${PCO_SHC-}" ] || [ ! -x "${PCO_SHC-}" ]; then
    gap "tools/pco_shc/spm_load from capture_spm_load: no pco_shc at PCO_SHC='${PCO_SHC-}' (set PCO_SHC): the load shader was NOT shown to be what Mesa's pco makes"
  elif spm_load_cap=$(spm_load_capture); then
    rowkey key_spm_load "$spm_load_cap"
    step "gen     tools/pco_shc/spm_load == gen_spm_load.py capture (capture_spm_load of PCO_SHC's build)" \
      python3 tools/pco_shc/gen_spm_load.py capture "$spm_load_cap" --check
  else
    gap "tools/pco_shc/spm_load from capture_spm_load: no capture_spm_load at PCO_SPM_LOAD_CAPTURE='${PCO_SPM_LOAD_CAPTURE-}' or beside PCO_SHC='$PCO_SHC' (tools/cts/deps-env.sh --build PCO_SPM_LOAD_CAPTURE, or ninja -C <mesa>/build src/imagination/vulkan/capture_spm_load in a tree built by tools/pco_shc/build_pco_shc.sh): the load shader was NOT shown to be what Mesa's pco makes"
  fi
fi

# glmark2's shaders through the online compiler of each back end
# (tests/glmark2_corpus.rs). The corpus is GPL-3.0 text and never committed:
# tools/hostharness/glmark2/run.sh generates it from GLMARK2_SRC (glmark2 at
# the pinned commit) into build/glmark2-host/shaders. Without GLMARK2_SRC the
# row is a gap. The same run's logs must hold no depth texture sampled stale
# (shadow and refract on the PowerVR, pvr-depth-resolve: "the backend did not
# resolve its depth"), and no GL error: the GC7000's run has the i.MX8MP
# glmark2 image's GPU memory (run.sh, YAKOGL_GC_CARVEOUT_BYTES), where a
# 64 MiB carve-out raised GL errors in terrain, shadow and refract (#814).
glmark2_corpus_tests() {
  local c stale glerr
  GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-host powervr vivante \
    >build/glmark2-host.log 2>&1 || { tail -20 build/glmark2-host.log; return 1; }
  stale=$(grep -l 'did not resolve its depth' build/glmark2-host/logs/*/*.log || true)
  [ -z "$stale" ] || { echo "a depth texture sampled stale in: $stale"; return 1; }
  glerr=$(grep -l -E 'GL error 0x[0-9a-f]+ in ' build/glmark2-host/logs/*/*.log || true)
  [ -z "$glerr" ] || {
    echo "GL errors in: $glerr"
    grep -h -E 'GL error 0x|GC carve-out' build/glmark2-host/logs/*/*.log | sort | uniq -c | head -20
    return 1
  }
  # and headroom: each entry's GC memory peak (the sum of its heaps' "at
  # most", an upper bound) within 3/4 of the modelled carve-out. The host
  # returns a free at once and runs one entry per process; the board holds a
  # free until its kick completes and runs every entry in one fragmenting
  # pool. At 64 MiB terrain peaked at 83% here with no error, and the board
  # raised GL errors in every common set (#814).
  local budget tight f
  budget=$(sed -n 's/^YAKOGL_GC_CARVEOUT_BYTES=\([0-9]*\).*/\1/p' build/glmark2-host/gc-settings.txt)
  [ -n "$budget" ] || { echo "no YAKOGL_GC_CARVEOUT_BYTES in build/glmark2-host/gc-settings.txt"; return 1; }
  tight=$(for f in build/glmark2-host/logs/vivante/*.log; do
    awk -v b="$budget" -v f="${f##*/}" '/osal\(linux\): heap 0x/ {
        for (i = 2; i < NF; i++) if ($i == "at" && $(i + 1) == "most,") s += $(i - 1)
      } END { if (s * 4 > b * 3) printf "entry %s: %d of %d bytes\n", f, s, b }' "$f"
  done)
  [ -z "$tight" ] || { echo "GC7000 peak above 3/4 of the i.MX8MP glmark2 carve-out:"; echo "$tight"; return 1; }
  # Plain `cargo test`, not cargo_test: the corpus is generated under
  # build/, outside git, so no key of cargo_test covers it.
  for c in host-test,gpu-powervr,shaderc-online host-test,gpu-vivante,shaderc-online \
    host-test,gpu-v3d,shaderc-online,no-shader-table; do
    GLMARK2_CORPUS="$PWD/build/glmark2-host/shaders" cargo test --no-default-features --features "$c" \
      --test glmark2_corpus -- --nocapture 2>&1 | grep -E '^(SKIP|test result|(powervr|gc7000|v3d):)' || return 1
  done
}
if [ "$QUICK" -eq 0 ]; then
  # tools: the row runs tools/hostharness/glmark2/run.sh, so a change there
  # reaches it (the scope map sends tools/hostharness/* to `tools`).
  scope pvr vivante v3d tools
  if [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ]; then
    mkdir -p build
    # It regenerates build/glmark2-host/shaders, which tests/glmark2_corpus.rs
    # in every test row reads, so it runs alone (w:tree).
    uses w:tree
    tests_row glmark2_corpus
    step "test    glmark2 corpus generated from GLMARK2_SRC compiles and links (tests/glmark2_corpus.rs)" glmark2_corpus_tests
  else
    gap "glmark2 corpus: no glmark2 tree at GLMARK2_SRC='${GLMARK2_SRC-}' (set GLMARK2_SRC): the glmark2 shaders were NOT compiled"
  fi
fi

# The V3D 7.1 (Raspberry Pi 5) online back end over the shader sets P13 meets
# on the board (plan #386): glmark2-es2's corpus, the dEQP-GLES2 shader
# library and the dEQP-GLES2 programs a host run harvests. Each test compiles
# every program through chain71 and checks each word with codec71 and
# verify71 against its pins. A missing corpus is a gap naming its knob, never
# a pass: the row sets the test's variable, and a test whose variable names
# no corpus fails instead of skipping; a run that printed the test's skip
# line anyway fails the row too. Plain `cargo test`, not cargo_test: the
# corpora are outside git, so no key of cargo_test covers them.
# corpus71_test <test> <skip line> <VAR=value>: the row's cargo test, its
# summary on the log and its whole output in build/check/<test>.log.
corpus71_test() {
  local t=$1 skipped=$2 kv=$3 log="build/check/$1.log" status
  mkdir -p build/check || return 1
  env "$kv" cargo test --no-default-features --features "$V3D_CONFIG" --test "$t" -- --nocapture >"$log" 2>&1
  status=$?
  grep -E '^(test result|shaderc71 [a-z0-9 ]+: [0-9]|refused|mismatched|  7\.1-only)|panicked|FAILED' "$log" | head -40
  [ "$status" -eq 0 ] || { echo "cargo test --test $t exited $status (the whole output: $log)"; return 1; }
  if grep -qF "$skipped" "$log"; then
    echo "$t skipped its corpus although ${kv%%=*} was set: the corpus was NOT compiled (the whole output: $log)"
    return 1
  fi
}
# glmark2: GLMARK2_CORPUS is build/glmark2-host/shaders when the glmark2
# corpus row above is in this run (it writes the tree, w:tree, so this row,
# r:tree like every row, runs after it). Otherwise this row generates the
# corpus from GLMARK2_SRC itself, with that row's run.sh line, into a
# directory of its own, so that it never reads a corpus an earlier run left.
shaderc71_gm2_reuse=0
if [ "$QUICK" -eq 0 ] && [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ]; then
  scope pvr vivante v3d tools
  tests_row glmark2_corpus
  wanted && shaderc71_gm2_reuse=1
  tests_row
fi
shaderc71_glmark2_tests() {
  local corpus=build/glmark2-host/shaders
  if [ "$shaderc71_gm2_reuse" -eq 0 ]; then
    corpus=build/glmark2-host71/shaders
    GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-host71 powervr vivante \
      >build/glmark2-host71.log 2>&1 || { tail -20 build/glmark2-host71.log; return 1; }
  fi
  [ -f "$corpus/index.txt" ] || { echo "no $corpus/index.txt: the glmark2 corpus was not generated"; return 1; }
  corpus71_test shaderc71_glmark2_corpus "SKIP shaderc71_glmark2_corpus" "GLMARK2_CORPUS=$PWD/$corpus"
}
if [ "$QUICK" -eq 0 ]; then
  scope v3d v3d71 precompile tools
  tests_row shaderc71_glmark2_corpus
  if [ -n "${GLMARK2_SRC-}" ] && [ -d "${GLMARK2_SRC-}/src" ]; then
    mkdir -p build
    step "test    glmark2 corpus at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_glmark2_corpus.rs)" shaderc71_glmark2_tests
  else
    gap "shaderc71_glmark2_corpus: no glmark2 tree at GLMARK2_SRC='${GLMARK2_SRC-}' to generate GLMARK2_CORPUS from (tools/cts/deps-env.sh --build GLMARK2_SRC): the glmark2 shaders were NOT compiled at 7.1"
    tests_row
  fi
  scope v3d v3d71 precompile tools
  tests_row shaderc71_es2_corpus
  if ls "${CORPUS71_ES2_DIR:-/nonexistent}"/*.test >/dev/null 2>&1; then
    step "test    dEQP-GLES2 shader library at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_es2_corpus.rs)" \
      corpus71_test shaderc71_es2_corpus "DEQP_GLES2_TEST_DIR is not set" "DEQP_GLES2_TEST_DIR=$CORPUS71_ES2_DIR"
  else
    gap "shaderc71_es2_corpus: no dEQP GLES2 shader library at DEQP_GLES2_TEST_DIR='$CORPUS71_ES2_DIR' (tools/cts/deps-env.sh --build DEQP_GLES2_TEST_DIR): the library was NOT compiled at 7.1"
    tests_row
  fi
  scope v3d v3d71 precompile tools
  tests_row shaderc71_deqp_programs
  if [ -f "${CORPUS71_PROGRAMS:-/nonexistent}/index.tsv" ]; then
    step "test    harvested dEQP-GLES2 programs at V3D 7.1: chain71, codec71, verify71 (tests/shaderc71_deqp_programs.rs)" \
      corpus71_test shaderc71_deqp_programs "DEQP_ES2_PROGRAMS is not set" "DEQP_ES2_PROGRAMS=$CORPUS71_PROGRAMS"
  else
    gap "shaderc71_deqp_programs: no harvest at DEQP_ES2_PROGRAMS='$CORPUS71_PROGRAMS' (tools/cts/deps-env.sh --build DEQP_ES2_PROGRAMS): the dEQP-GLES2 programs were NOT compiled at 7.1"
    tests_row
  fi
fi

# The other host tests of the V3D 7.1 online back end (tests/shaderc71_*.rs),
# each with the feature set its header names: the in-tree shader sets through
# chain71, codec71 and verify71 (deqp_repro, mali_testdata, tree_corpus), the
# ceilings on our counts against Mesa's tables (count_bounds), the Points and
# Lines variants (prims), the GLES2 limits, built-ins and clamps (limits,
# fs_builtins, clamp), malformed input (malformed), repeated compiles
# (determinism) and the refusal lists and reference tables themselves (lists,
# ref_tables). The `every tests/ target` row builds them too; these name them,
# so a change of one reaches its own row.
scope v3d v3d71

# driver/rust/src/soc/imx8mp/regs.rs is generated from NXP's BSD-3 hal_nxp
# headers (tools/hal-nxp/gen_regs.py), never edited: regenerate and compare.
# The generator itself refuses inputs whose sha256 is not the pinned one (hal_nxp
# 1e91007b), so a different hal_nxp fails here rather than drifting silently.
# HAL_NXP_DIR is the hal_nxp checkout (Zephyr's modules/hal/nxp); without one
# the row is a gap.
hal_nxp_dir=${HAL_NXP_DIR:-$HOME/com/github/zephyrproject-rtos/modules/hal/nxp}
if command -v python3 >/dev/null 2>&1; then
  scope vivante
  if [ -d "$hal_nxp_dir/mcux/mcux-sdk-ng/devices/i.MX/i.MX8MP/periph" ]; then
    hal_nxp_regs_regenerate() {
      python3 tools/hal-nxp/gen_regs.py "$hal_nxp_dir" | cmp - driver/rust/src/soc/imx8mp/regs.rs
    }
    scope vivante
    step "gen     driver/rust imx8mp regs.rs == gen_regs.py on hal_nxp 1e91007b" hal_nxp_regs_regenerate
  else
    gap "imx8mp regs.rs: no hal_nxp at $hal_nxp_dir (set HAL_NXP_DIR): the generated registers were NOT checked"
  fi
  # driver/rust/src/soc/imx95/regs.rs: the i.MX 95 display's registers
  # (soc::imx95::dpu, ::display, ::combo_phy), the same generator and pin.
  scope drivers
  if [ -d "$hal_nxp_dir/mcux/mcux-sdk-ng/devices/i.MX/i.MX95/periph" ]; then
    hal_nxp_imx95_regs_regenerate() {
      python3 tools/hal-nxp/gen_regs.py --soc imx95 "$hal_nxp_dir" | cmp - driver/rust/src/soc/imx95/regs.rs
    }
    scope drivers
    step "gen     driver/rust imx95 regs.rs == gen_regs.py --soc imx95 on hal_nxp 1e91007b" hal_nxp_imx95_regs_regenerate
  else
    gap "imx95 regs.rs: no hal_nxp at $hal_nxp_dir (set HAL_NXP_DIR): the generated registers were NOT checked"
  fi
fi

summary
