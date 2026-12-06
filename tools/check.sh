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
#   tools/check.sh --quick           the short gate (about 147 rows), for a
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
#   tools/check.sh --jobs N ...      up to N rows at once (YAKOGL_CHECK_JOBS);
#                                    the log stays in the script's order
#
# However many rows run at once, the compilers they start share one set of
# slots sized by the host's free memory (the compiler slots below,
# YAKOGL_CHECK_MEM_PER_COMPILER_MB).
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
# parts, printing `skip` for each so the log says what was not run. A path
# the map does not know, and every shared layer (src/gl, src/shaderc, the
# OSALs, capi, Cargo.toml), selects every row (this script selects the rows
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
cd "${YAKOGL_CHECK_ROOT:-$(dirname "$0")/..}" || exit 2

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
# others name the rows below that carry them in a `scope` line. The map is
# conservative on purpose: a shared layer, a generated file's generator, or
# a path it has never seen selects everything, and a wrong `skip` here is
# what the full run in CI exists to catch. A path the tree key scan reads
# reaches its row as well (scope treekey, tree_key_scope below).
scope_of_path() {
  local s
  s=$(path_scopes "$1")
  [ "$s" != all ] && tree_key_scope "$1" && s="$s treekey"
  echo "$s"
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
# The scopes of <path> in the map, before the tree key scan's.
path_scopes() {
  case "$1" in
  # A document reaches the tools rows as well as the docs rows. The tools rows
  # are the documents' checks: the scripts under tools/ read RESULTS.md,
  # STATUS.md, README.md, ROADMAP.md, the notes and the tables under docs/,
  # website/ and the .md fixtures, and which row reads which document is not
  # written down anywhere. A list kept by hand here was three documents long
  # and missed the rest: #24827 changed tools/cts/RESULTS.md alone, passed
  # with `docs`, and left cts-selftest.sh check 38 red on main for 30 hours
  # (issue #25243). So a change of any document runs every tools row.
  docs/* | */*.md | *.md | website/* | NOTICE | LICENSE* | .github/* | records/* | .gitignore | .ccfarm/*) echo "docs tools" ;;
  tools/precompile/* | tools/shaders/*) echo precompile ;;
  # a precompile fixture is read by the tables' rows and by the tests that name it
  tests/fixtures/precompile*) echo "precompile tests" ;;
  # V3D 7.1 (Raspberry Pi 5): the v3d71 row (tools/v3d/check71.sh) is reached by
  # its own files (src/shaderc/online/v3d/*71*.rs, driver/src/v3d/generated/
  # v3d_packet_v71_pack.h, tools/v3d/check71.sh, check71.d/*, shim71/*, pi5/*,
  # *_71*) and by the shared V3D files 7.1 builds from; all of them are
  # under the three directories below, and the 4.2 rows are reached as before.
  src/shaderc/online/v3d/* | driver/src/v3d/* | tools/v3d/*) echo "v3d v3d71" ;;
  # plan #360's float colour render-target tests: a GPU's own file reaches
  # that GPU's rows (es3_half_float_rt_v3d*, es3_half_float_rt_pvr*,
  # es3_half_float_rt_gc*), as tests/es3_fragdepth_gc* does
  src/shaderc/online/v3d_abi.rs | src/v3d/* | tests/v3d_* | tests/es3_half_float_rt_v3d* | tests/es3_v3d_f32_rt_key* | tests/es3_v3d_clear_float_words* | tests/es3_color_buffer_float_v3d* | tests/depth_resolve_v3d* | tests/es3_fragdepth_v3d*) echo v3d ;;
  src/shaderc/online/mali/* | src/mali/* | tools/mali/* | tests/mali_*) echo mali ;;
  # glsl2pan.py and gl_ref.py import it: the mali row is reached as well
  tools/vivante/es100.py) echo "vivante mali" ;;
  # the generator of both i.MX register maps: the i.MX 8M Plus's row
  # (vivante) and the i.MX 95's (drivers)
  tools/hal-nxp/*) echo "vivante drivers" ;;
  src/shaderc/online/vivante/* | src/vivante/* | driver/src/vivante/* | tools/vivante/* | tools/gc/* | tools/gc7000-isa/* | driver/rust/src/soc/imx8mp/* | tests/gc_* | tests/es3_fragdepth_gc* | tests/es3_half_float_rt_gc* | tests/es3_half_float_mrt_gc*) echo vivante ;;
  # gl_FragDepth's shape test (tests/es3_fragdepth_cases.rs) pins its verdicts
  # on both GPUs: a change there reaches both fragdepth rows, and nothing else
  tests/es3_fragdepth_cases*) echo "vivante v3d" ;;
  src/shaderc/online/powervr/* | src/pvr/* | driver/src/pvr/* | driver/src/pvr_* | driver/src/fw/* | driver/compat/* | tools/pvr/* | tools/pco_shc/* | tools/pco-isa/* | tools/isa-extract/* | tools/glsl2usc.sh | driver/tools/offsetof/* | tests/reference/* | tests/es3_half_float_rt_pvr* | tests/es3_rgba32f_pvr* | driver/rust/src/soc/am62p/* | tools/ti-zephyr/* | tools/ti-trm/*) echo pvr ;;
  driver/tools/pvrlab/*) echo gltest ;;
  # the DK's U-Boot one-shot (scripts, mkimage step, runner, QEMU test): the
  # tools rows that run its self-tests
  driver/tools/uboot-mp2/*) echo tools ;;
  tools/yakogl-tools/*) echo toolscrate ;;
  tools/release/redaction-scan.allow) echo tests ;;
  # it decides which test targets the whole-suite rows build (cargo_test)
  tools/check_live_tests.py) echo all ;;
  # every compiler of every row goes through it (the compiler slots)
  tools/check_rustc_slot.py) echo all ;;
  tools/mali/*) echo mali ;;
  # the HWPerf drain-log decoder and its self-test: the tools scope, where the
  # loop over tools/check_selftests.py already gives the self-test its row.
  # The whole directory, so a future script or fixture there reaches the tools
  # rows and not every row (its README.md stays a docs row: the `*/*.md` arm
  # comes first).
  tools/pvr-hwperf/*) echo tools ;;
  tools/osal/*) echo osal ;;
  driver/samples/* | examples/* | tools/slint/* | tools/probes/* | tools/host-replay/*) echo samples ;;
  driver/rust/* | driver/*) echo drivers ;;
  # A self-test no line claims by name (tools/<tool>_selftest.sh, the usual
  # second file of a new tool): a change of it can break the row that runs it
  # and no other, and that row is a tools row. The gate gives every self-test
  # no row names a row under its own path's scope, the tools scope for this
  # one (the loop over tools/check_selftests.py), and
  # tools/check_scope_selftest.sh requires of every row that does name a
  # self-test that a change of the self-test reaches it. Until 2026-11-27
  # such a file selected every row: 52 of the 362 pull requests merged since
  # 2026-11-13 whose diff reached every row did so for this alone
  # (docs/ci.md, section 6).
  tools/*selftest.sh) echo tools ;;
  # a path confined to tests/ (the GPU-named files above keep their GPU's
  # scope): the `tests` scope, the test rows of the targets it reaches
  # (tools/check_tests_reach.py)
  tests/*) echo tests ;;
  tools/cts/* | tools/testdata/* | tools/*.py | tools/check_selftests_selftest.sh | tools/board.sh | tools/board_selftest.sh | tools/board-stm32mp2.sh | tools/board_stm32mp2_selftest.sh | tools/board-stm32mp2-uboot.sh | tools/board_stm32mp2_uboot_selftest.sh | tools/board_rfc2217_selftest.sh | tools/uart_rfc2217_selftest.sh | tools/uart_rfc2217.py | tools/board-stm32mp2-standalone.sh | tools/board_stm32mp2_standalone_selftest.sh | tools/setup-gate-host.sh | tools/env/* | tools/uboot-netboot-lib.sh | tools/website-check.sh | tools/hostharness/* | tools/README.md) echo tools ;;
  *) echo all ;;
  esac
}
# --jobs N, before the other arguments: up to N rows at once (the pool,
# below; YAKOGL_CHECK_JOBS=N does the same). --no-clippy, likewise before the
# mode: leave out every clippy row (YAKOGL_CHECK_NO_CLIPPY=1 does the same).
# The two may come in either order.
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
  *) break ;;
  esac
done
QUICK=0
[ "${1-}" = "--quick" ] && { CONFIGS=("host-test,gpu-powervr"); QUICK=1; }
# --scope-of <path>...: print each path's scope and exit (tools/check_scope_selftest.sh).
if [ "${1-}" = "--scope-of" ]; then
  shift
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
  if is_clippy_row "$*"; then
    if wanted; then clippy_left "$*"; else skip "$*"; fi
    return
  fi
  if ! wanted; then skip "$*"; return; fi
  queue_line "$(printf '\033[33mgap   %s\033[0m' "$*")"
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
# the self-test is over. Exit 77 is the self-test saying a host input it needs
# is missing (no cc, for one): the row is a gap, not a pass and not a failure
# of the code, as the v3d71 row's check71.d scripts; the marker file tells
# run_row (tools/check_pool_selftest.sh pins it).
selftest_row() {
  local t=$1 tmp run=bash status=0
  case "$t" in *.py) run=python3 ;; esac
  tmp="$PWD/build/selftest/${t//\//_}"
  rm -rf "$tmp" || return 1
  mkdir -p "$tmp" || return 1
  no_board_env env TMPDIR="$tmp" "$run" "$t" || status=$?
  rm -rf "$tmp"
  if [ "$status" -eq 77 ] && [ -n "${ROW_SEQ-}" ]; then
    echo "check.sh: $t exited 77: a host input it needs is missing, so the row is a gap (not a pass)"
    : > "$ROWS/$ROW_SEQ.gap"
  fi
  return "$status"
}

# The scopes a cargo feature set reaches: its GPU, and the precompiled tier.
config_scopes() {
  local out=""
  case "$1" in *gpu-powervr*) out="pvr" ;; *gpu-vivante*) out="vivante" ;; *gpu-v3d*) out="v3d" ;; *gpu-mali*) out="mali" ;; esac
  case "$1" in *precompiled-shaders*) out="$out precompile" ;; esac
  echo "$out"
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
# YAKOGL_CHECK_BASE_SCRIPT=<file> stands in for the merge base's script (the
# self-test).
SCRIPT_ROWS=
rows_changed_by_script() {
  local d base_sh head_sh base_defs head_defs quick=() why
  d=$(mktemp -d "$PWD/build/check/rowdefs.XXXXXX") || return 1
  base_sh=$d/base-check.sh
  if [ -n "${YAKOGL_CHECK_BASE_SCRIPT-}" ]; then
    cp "$YAKOGL_CHECK_BASE_SCRIPT" "$base_sh" || return 1
  else
    git show "$CHANGED_BASE:tools/check.sh" > "$base_sh" 2>/dev/null || { echo "      every row: tools/check.sh (the merge base has none)"; return 1; }
  fi
  if ! grep -q 'YAKOGL_CHECK_ROW_DEFS' "$base_sh"; then
    echo "      every row: tools/check.sh (the merge base's script cannot list its row definitions)"
    return 1
  fi
  [ "$QUICK" -eq 0 ] || quick=(--quick)
  row_defs_of() {
    env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" bash "$1" ${quick[@]+"${quick[@]}"} 2>/dev/null |
      grep -E $'^(rowdef|machinery)\t'
  }
  # the two at once: each takes about 20 s
  row_defs_of "$base_sh" > "$d/base" &
  row_defs_of "$PWD/tools/check.sh" > "$d/head" || { wait; rm -rf "$d"; echo "      every row: tools/check.sh (this script did not list its row definitions)"; return 1; }
  wait $! || { rm -rf "$d"; echo "      every row: tools/check.sh (the merge base's script did not list its row definitions)"; return 1; }
  base_defs=$(cat "$d/base") head_defs=$(cat "$d/head")
  rm -rf "$d"
  if ! printf '%s\n' "$head_defs" | grep -q $'^machinery\tsetup\t' || ! printf '%s\n' "$base_defs" | grep -q $'^machinery\tsetup\t'; then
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
  SCRIPT_ROWS=$PWD/build/check/script-rows.$$
  join -t $'\t' -v 1 <(printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2,3 | sort -t $'\t' -k1,1) \
    <(printf '%s\n' "$base_defs" | grep $'^rowdef\t' | cut -f2,3 | sort -t $'\t' -k1,1) | cut -f1 > "$SCRIPT_ROWS.new"
  printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2,3 | sort > "$SCRIPT_ROWS.h"
  printf '%s\n' "$base_defs" | grep $'^rowdef\t' | cut -f2,3 | sort > "$SCRIPT_ROWS.b"
  comm -23 "$SCRIPT_ROWS.h" "$SCRIPT_ROWS.b" | cut -f1 | sort -u > "$SCRIPT_ROWS"
  rm -f "$SCRIPT_ROWS.new" "$SCRIPT_ROWS.h" "$SCRIPT_ROWS.b"
  return 0
}
# 0 when the row with this label and command runs for a change of this
# script: its definition changed, or its program reads tools/check.sh (a
# file its command names that names check.sh on a line that is not a
# comment).
script_row_wanted() {
  local label=$1 w
  shift
  [ -n "$SCRIPT_ROWS" ] || return 1
  grep -qxF -- "$label" "$SCRIPT_ROWS" && return 0
  for w in "$@"; do
    case "$w" in */* | *.sh | *.py) [ -f "$w" ] && grep -qE '^[[:space:]]*[^#[:space:]].*(^|[^A-Za-z0-9_.-])check\.sh' -- "$w" && return 0 ;; esac
  done
  return 1
}
SCOPES=all
TEST_TARGETS=
TESTS_NARROW=0
if [ -n "$CHANGED_BASE" ]; then
  # YAKOGL_CHECK_PATHS="<path> ..." stands in for the diff (the self-test).
  if [ -n "${YAKOGL_CHECK_PATHS-}" ]; then
    changed_paths=$(printf '%s\n' $YAKOGL_CHECK_PATHS)
  else
    changed_paths=$( { git diff --name-only "$CHANGED_BASE" HEAD
      git status --porcelain | cut -c4- | sed 's/^.* -> //'; } | sort -u | grep . )
  fi
  # A change of this script runs the rows whose definition it changed, not
  # every row (rows_changed_by_script below); when it cannot tell, or the
  # change is outside the row definitions, every row.
  scope_paths=$changed_paths
  if printf '%s\n' "$changed_paths" | grep -qx tools/check.sh && rows_changed_by_script; then
    scope_paths=$(printf '%s\n' "$changed_paths" | grep -vx tools/check.sh)
  fi
  SCOPES=$(for cp in $scope_paths; do scope_of_path "$cp"; done | sort -u | tr '\n' ' ')
  case " $SCOPES " in *" all "*) SCOPES=all ;; esac
  # `tests`: which integration test targets the paths confined to tests/ reach.
  # ALL: cannot tell, every target of the test rows; WIDEN: a reader outside
  # tests/ (a tool, a table proof) reads a changed file, so every row; else
  # the targets, plus redaction_scan (it scans the whole tree, new test file
  # included) and the library's test_rules (it reads tests/*.rs).
  case " $SCOPES " in *" tests "*)
    tests_paths=$(for cp in $changed_paths; do case " $(scope_of_path "$cp") " in *" tests "*) echo "$cp" ;; esac; done)
    TEST_TARGETS=$(python3 -I tools/check_tests_reach.py $tests_paths 2>/dev/null) || TEST_TARGETS=ALL
    case "$TEST_TARGETS" in
    WIDEN) SCOPES=all; TEST_TARGETS= ;;
    ALL | "") TEST_TARGETS=ALL ;;
    *) TEST_TARGETS=$(printf '%s\n' $TEST_TARGETS redaction_scan | sort -u | tr '\n' ' '); TESTS_NARROW=1 ;;
    esac ;;
  esac
  echo "check.sh: --changed $CHANGED_BASE: $(printf '%s\n' "$changed_paths" | grep -c .) path(s), scopes: ${SCOPES:-none}"
  if [ "$SCOPES" = all ]; then
    for cp in $scope_paths; do
      case " $(scope_of_path "$cp") " in *" all "*) echo "      every row: $cp" ;; *" tests "*) echo "      every row: $cp (read outside tests/)" ;; esac
    done
  fi
  [ -n "$TEST_TARGETS" ] && echo "check.sh: tests scope: targets ${TEST_TARGETS% }"
  if [ -n "$SCRIPT_ROWS" ]; then
    echo "check.sh: tools/check.sh changed the definition of $(grep -c . "$SCRIPT_ROWS") row(s); they run, with the rows whose program reads tools/check.sh:"
    sed 's/^/      changed: /' "$SCRIPT_ROWS"
  fi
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
  queue_line "$(printf '\033[2mleft  %s (clippy: left to the nightly)\033[0m' "$*")"
  clippy_left_n=$((clippy_left_n + 1))
}
skip() {
  queue_line "$(printf '\033[2mskip  %s\033[0m' "$*")"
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
# seconds of its build and of its test binaries. The same, one line per row
# in the order the rows ended, goes to build/check-times/<pid>.tsv as each
# row ends, so a cancelled run keeps it too (the CI's artifact).
gate_t0=$SECONDS
GATE_EPOCH0=${EPOCHREALTIME/,/.}
TIMES=build/check-times/$$.tsv
mkdir -p build/check-times && for d in build/check-times/*.tsv; do
  [ -e "$d" ] && [ "$d" != "$TIMES" ] && ! kill -0 "$(basename "$d" .tsv)" 2>/dev/null && rm -f "$d"
done
printf 'row\tlabel\treached\tstarted\tended\twaited_pool\twaited_rows\tran\tverdict\tcompilers\tcompiler_s\tcompiler_s_waiting_for_memory\tmax_rss_mb\tbuild_s\ttests_s\ttarget_dirs\n' > "$TIMES"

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
watch_rows() {
  local main=$1 f n pid now last told label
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
# default is 1, the rows one after another. A test row already runs its
# binaries on every core (cargo_test), so what the pool buys is the rows
# that use one core for a long time (the table proofs, the Mesa table, the
# archives, the images) running beside the others.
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

# The compiler slots. Every compiler cargo starts (rustc, and clippy-driver
# under `cargo clippy`) goes through tools/check_rustc_slot.py (RUSTC_WRAPPER),
# which waits until the host's memory has room for it: the compilers at once
# can never need more memory than the host had free. Without a bound each
# cargo starts one compiler per core: on 2026-10-13 runner C (16 threads, 16
# GB, no swap) ran about ten clippy-drivers of 1 to 1.6 GB under four rows,
# ran out of memory and hung for two hours (its kernel log: "Out of memory:
# Killed process ... (clippy-driver)"). One clippy-driver on the yakogl crate
# peaks at 2.9 GB (measured 2026-10-14 on a developer laptop,
# host-test,gpu-powervr), so a slot is 3072 MB of MemAvailable at the start
# (YAKOGL_CHECK_MEM_PER_COMPILER_MB), and never more slots than cores. A
# compiler of a test crate or a build script takes a sixth of a slot (512 MB:
# 1,135 test crates of four whole-suite rows peaked at 170 MB on average and
# 500 MB at most, issue #25313), any other a whole slot; the wrapper's
# docstring says how.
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
  per=${YAKOGL_CHECK_MEM_PER_COMPILER_MB:-3072}
  [[ $per =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_MEM_PER_COMPILER_MB '$per' is not a count"; exit 2; }
  avail=$(awk '/^MemAvailable:/ { print int($2 / 1024) }' /proc/meminfo)
  [[ $avail =~ ^[0-9]+$ ]] || { echo "check.sh: no MemAvailable in /proc/meminfo"; exit 2; }
  SLOTS=$((avail / per))
  [ "$SLOTS" -le "$(nproc)" ] || SLOTS=$(nproc)
  [ "$SLOTS" -ge 1 ] || SLOTS=1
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
  # lock is free.
  JS_TMP=$(realpath -m "${TMPDIR:-/tmp}")
  for d in "$JS_TMP"/yakogl-check-js.*; do
    [ -d "$d" ] || continue
    if [ -e "$d/lock" ]; then
      # The owner holds a lock on this file for as long as it runs (below); a
      # directory whose lock can be taken has no owner. A pid check alone
      # would take a recycled pid for a live run.
      (flock -n 8) 8< "$d/lock" 2>/dev/null && rm -rf "$d"
    else
      # Made before the owner took the lock, or by a check.sh that had none.
      d_pid=${d##*/yakogl-check-js.}
      d_pid=${d_pid%%.*}
      kill -0 "$d_pid" 2>/dev/null || rm -rf "$d"
    fi
  done
  JS_DIR=$(mktemp -d "$JS_TMP/yakogl-check-js.$$.XXXXXX") || { echo "check.sh: cannot make a directory for the jobserver in $JS_TMP"; exit 2; }
  trap 'rm -rf "$JS_DIR"' EXIT
  exec 7> "$JS_DIR/lock" && flock -n 7 || { echo "check.sh: cannot lock $JS_DIR/lock"; exit 2; }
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
  # The slots: SLOT_UNITS lock files each (tools/check_rustc_slot.py). A
  # RUSTC_WRAPPER the caller set is kept, run by the slots' wrapper.
  # A check.sh started inside a row of another one (a self-test's, with the
  # jobserver variables removed) finds the outer run's slots' wrapper in
  # RUSTC_WRAPPER. That one is not kept: its inner wrapper is the outer run's.
  # Kept, each compiler went through the wrapper twice, on the same slots
  # (the outer YAKOGL_CHECK_* variables are replaced below), and the second
  # waited for the units the first held for it: with one slot, for ever (PR
  # #25319's gate, run 47630483538: the pool self-test's one-slot demo, 3 h
  # 56 min without a line until the job's limit).
  inner=${RUSTC_WRAPPER-}
  [ "${inner##*/}" != check_rustc_slot.py ] || inner=${YAKOGL_CHECK_INNER_WRAPPER-}
  SLOT_UNITS=6
  mkdir "$JS_DIR/slots" || { echo "check.sh: cannot make $JS_DIR/slots"; exit 2; }
  export YAKOGL_CHECK_INNER_WRAPPER=$inner YAKOGL_CHECK_JS_FIFO=$JS_FIFO \
    YAKOGL_CHECK_SLOTS_DIR=$JS_DIR/slots YAKOGL_CHECK_SLOT_UNITS=$SLOT_UNITS \
    YAKOGL_CHECK_SLOTS_UNITS_TOTAL=$((SLOTS * SLOT_UNITS)) RUSTC_WRAPPER=$PWD/tools/check_rustc_slot.py
  JS_OWN=1
  echo "check.sh: $SLOTS compiler slot(s) ($avail MB available, $per MB each, $CORES cores); $CORES jobserver tokens for the compilers' threads"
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
declare -A LANE_W=() LANE_R=()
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
      ROW_DEPS="$ROW_DEPS ${LANE_W[$name]-} ${LANE_R[$name]-}"
      LANE_W[$name]=$me
      LANE_R[$name]=
      ;;
    r:?*)
      ROW_DEPS="$ROW_DEPS ${LANE_W[$name]-}"
      LANE_R[$name]="${LANE_R[$name]-} $me"
      ;;
    *) echo "check.sh: a uses line names '$u', not w:NAME or r:NAME" >&2; exit 2 ;;
    esac
  done
}

# step <label> <command...>
step() {
  local label="$1" n row_uses=$ROW_USES row_key=$ROW_KEY row_needs=$ROW_NEEDS row_needs_how=$ROW_NEEDS_HOW h
  shift
  ROW_USES=
  ROW_KEY=
  ROW_NEEDS=
  ROW_NEEDS_HOW=
  local ta pt=
  for ta in "$@"; do
    [ "$pt" = --test ] && ROW_TESTS="$ROW_TESTS $ta"
    pt=$ta
  done
  if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ]; then
    local -a kw=()
    read -r -a kw <<< "$row_key"
    row_def_closure "$@" ${kw[@]+"${kw[@]}"}
    printf 'rowdef\t%s\t%s\n' "$label" "$(row_def "$label" "$row_uses" "$row_key" "$row_needs" "$@" | sha256sum | cut -c1-64)"
    ROW_TESTS=
    return 0
  fi
  if ! wanted && ! script_row_wanted "$label" "$@"; then ROW_TESTS=; skip "$label"; return 0; fi
  ROW_TESTS=
  if is_clippy_row "$label"; then clippy_left "$label"; return 0; fi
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
    while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do
      wait -n
      flush_entries
    done
    run_row "$n" "$ROW_DEPS" "$row_key" "$@" &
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
  for d in $deps; do
    while [ ! -e "$d" ]; do sleep 0.2; done
  done
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.started"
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
  [ -n "$key" ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_record "$n"
  [ "$PRUNE" -eq 1 ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_prune "$n"
  [ "$PRUNE" -eq 1 ] && [ "$JOBS" -eq 1 ] && prune_target "$n"
  echo $((SECONDS - t0)) > "$ROWS/$n.time"
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.ended"
  row_times "$n" | tee "$ROWS/$n.times" | sed -n 2p >> "$TIMES"
  : > "$ROWS/$n.done"
)

# row_times <n>: row <n>'s times, two lines: the one report_row prints under
# the row's line, and the row's line of $TIMES.
row_times() {
  local n=$1 f="$ROWS/$1"
  awk -F'\t' -v t0="$GATE_EPOCH0" -v label="$(cat "$f.label")" -v n="$n" \
    -v reached="$(cat "$f.reached")" -v forked="$(cat "$f.forked")" -v started="$(cat "$f.started")" \
    -v ended="$(cat "$f.ended")" -v verdict="$(cat "$f.verdict" 2>/dev/null || echo none)" \
    -v dirs="$(sort -u "$f.sets" 2>/dev/null | paste -sd' ')" '
    FILENAME ~ /\.rustc$/ { c++; wait += $2; run += $3; if ($4 > rss) rss = $4; next }
    $1 == "build" { build += $2; next }
    $1 == "tests" { tests += $2; next }
    END {
      line = sprintf("      time  +%.1fs..+%.1fs: waited %.1fs for a place in the pool, %.1fs for earlier rows", \
        started - t0, ended - t0, forked - reached, started - forked)
      if (c) line = line sprintf("; %d compiler(s): %.1f compiler-s compiling, %.1f compiler-s waiting for memory, largest %d MB", \
        c, run, wait, rss / 1024)
      if (build != "" || tests != "") line = line sprintf("; build %.1fs, tests %.1fs", build, tests)
      print line
      printf "%s\t%s\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%s\t%d\t%.1f\t%.1f\t%d\t%.1f\t%.1f\t%s\n", \
        n, label, reached - t0, started - t0, ended - t0, forked - reached, started - forked, ended - started, \
        verdict, c, run, wait, rss / 1024, build, tests, dirs
    }' $([ ! -e "$f.rustc" ] || echo "$f.rustc") $([ ! -e "$f.phases" ] || echo "$f.phases") /dev/null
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
  while [ "$shown" -lt "$entries" ] && [ -e "$ROWS/$((shown + 1)).done" ]; do
    shown=$((shown + 1))
    if [ -e "$ROWS/$shown.line" ]; then cat "$ROWS/$shown.line"; else report_row "$shown"; fi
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
declare -A ROW_DEF_FNS=() FN_TOKENS=() FN_LOCALS=()
ROW_DEF_CLOSURE=()
# fn_tokens <function>: the words of its body, and the names it declares
# local (kept: a body does not change).
fn_tokens() {
  [ -n "${FN_TOKENS[$1]+x}" ] && return
  FN_TOKENS[$1]=" $(declare -f -- "$1" | grep -oE '[A-Za-z_][A-Za-z0-9_]*' | sort -u | tr '\n' ' ')"
  FN_LOCALS[$1]=" $(declare -f -- "$1" | sed -nE 's/^[[:space:]]*(local|declare)( -[A-Za-z]+)* (.*)$/\3/p' |
    grep -oE '(^| )[A-Za-z_][A-Za-z0-9_]*' | tr -d ' ' | sort -u | tr '\n' ' ') "
}
# row_def_closure <word>...: ROW_DEF_CLOSURE, the functions the words name
# and those their bodies name, to the end; each is noted in ROW_DEF_FNS.
row_def_closure() {
  local -A seen=() all=()
  local f g queue=()
  for f in $(compgen -A function); do all[$f]=1; done
  for f in "$@"; do [ -n "${all[$f]-}" ] && [ -z "${seen[$f]-}" ] && seen[$f]=1 && queue+=("$f"); done
  while [ "${#queue[@]}" -gt 0 ]; do
    f=${queue[0]}
    queue=("${queue[@]:1}")
    fn_tokens "$f"
    for g in ${FN_TOKENS[$f]}; do
      [ -n "${all[$g]-}" ] && [ -z "${seen[$g]-}" ] && seen[$g]=1 && queue+=("$g")
    done
  done
  ROW_DEF_CLOSURE=()
  for f in "${!seen[@]}"; do ROW_DEF_CLOSURE+=("$f"); ROW_DEF_FNS[$f]=1; done
}
# The variables the gate changes as it plans, those of the host's free
# memory at the start (the slots), the set-up's loop over old jobserver
# directories, and bash's own: never part of a definition, and neither is a
# name the function declares local.
ROW_DEF_VOLATILE=" SLOTS avail per d d_pid entries shown oks fails gaps skips rows_cached clippy_left_n rc ROW_SCOPES ROW_TESTS ROW_USES ROW_KEY ROW_NEEDS ROW_NEEDS_HOW LANE_W LANE_R ROW_DEF_FNS ROW_DEF_CLOSURE FN_TOKENS ROW_DEPS BASH BASHOPTS BASHPID BASH_ARGC BASH_ARGV BASH_COMMAND BASH_LINENO BASH_SOURCE BASH_SUBSHELL EPOCHREALTIME EPOCHSECONDS FUNCNAME LINENO PIPESTATUS RANDOM SRANDOM SECONDS _ "
row_def_normal() {
  local js=${JS_DIR-/nonexistent-js}
  sed -E "s#$js#<js>#g; s/(^|[^0-9])$$([^0-9]|\$)/\1<pid>\2/g"
}
# row_def <label> <uses> <key spec> <needs> <command...>: the text, with
# ROW_DEF_CLOSURE made for this row.
row_def() {
  local label=$1 uses=$2 key=$3 needs=$4 f v
  shift 4
  {
    echo "label $label"
    printf 'command'; printf ' %q' "$@"; echo
    echo "scope $ROW_SCOPES"
    echo "tests $ROW_TESTS"
    echo "uses $uses"
    echo "rowkey $key"
    echo "needs $needs"
    export -p | grep -vE '^declare -x (OLDPWD|_|MAKEFLAGS|CARGO_MAKEFLAGS|YAKOGL_CHECK_SLOTS_UNITS_TOTAL)(=|$)'
    for f in $(printf '%s\n' "${ROW_DEF_CLOSURE[@]}" | sort); do
      declare -f -- "$f"
      for v in ${FN_TOKENS[$f]}; do
        case "$ROW_DEF_VOLATILE${FN_LOCALS[$f]}" in *" $v "*) continue ;; esac
        declare -F -- "$v" > /dev/null && continue
        declare -p -- "$v" 2>/dev/null
      done
    done
  } | row_def_normal
}
# row_defs_end: the machinery, one line per part: `setup` (the set-up's
# statements outside its functions), `shell` (the statements below the
# rows line that change the shell itself) and `fn:<name>` for each function
# no row's closure holds.
row_defs_end() {
  local f src=${BASH_SOURCE[0]} line st
  line=$(grep -n '^# ==== the rows ====$' "$src" | cut -d: -f1)
  [ "$(printf '%s\n' "$line" | grep -c .)" = 1 ] || { echo "row_defs_end: no single rows line in $src" >&2; exit 1; }
  st=$(head -n "$line" "$src" | setup_statements) || exit 1
  printf 'machinery\tsetup\t%s\n' "$(printf '%s\n' "$st" | sha256sum | cut -c1-64)"
  printf 'machinery\tshell\t%s\n' "$(tail -n +"$line" "$src" | grep -E '^(cd|exec|trap|umask|ulimit|set|shopt|source|\.) ' | sha256sum | cut -c1-64)"
  for f in $(compgen -A function | sort); do
    [ -n "${ROW_DEF_FNS[$f]-}" ] && continue
    printf 'machinery\tfn:%s\t%s\n' "$f" "$(declare -f -- "$f" | row_def_normal | sha256sum | cut -c1-64)"
  done
  exit 0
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
  if printf '%s\n' "$text" | grep -qE '(^|[^<])<<-?[^<]'; then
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
build_env_names() {
  {
    printf '%s\n' RUSTFLAGS RUSTDOCFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_ENCODED_RUSTDOCFLAGS RUSTC \
      CARGO_INCREMENTAL CC CFLAGS CXX CXXFLAGS AR TARGET_CC TARGET_CFLAGS HOST_CC HOST_CFLAGS CROSS_COMPILE
    compgen -e | grep -E '^(CARGO_PROFILE_|CARGO_BUILD_|CARGO_TARGET_[A-Z0-9_]+_(RUSTFLAGS|LINKER)$|CC_|CFLAGS_|CXX_|CXXFLAGS_|AR_)'
    git grep -hoE 'rerun-if-env-changed=[A-Za-z0-9_]+|\b(option_)?env!\("[A-Za-z0-9_]+"' -- '*.rs' ':!third_party' |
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
  src/gl                                         # tests/es3_mrt4_indexed.rs reads the GL core's sources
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
# working tree by its content). The library's own unit tests (src/lib.rs)
# also read src/ and tests/ (src/test_rules.rs). Outside git, the glmark2
# corpus tests/glmark2_corpus.rs reads when an earlier glmark2 row generated
# it (build/glmark2-host/shaders), by content. Left out: the commit and
# `git status`, which yakogl-precompile's tests ask git for; they become the
# mark in a generated table's header, and no test compares a mark with
# anything but another table made from the same tree.
# $1: lib or other.
test_tree_key() {
  local f="$TEST_STATE/tree-key-$1" tmp g=build/glmark2-host/shaders
  local -a paths=("${TEST_TREE_PATHS[@]}")
  [ "$1" = lib ] && paths+=(src tests)
  if [ ! -s "$f" ]; then
    tmp="$f.tmp.$BASHPID"
    {
      tree_listing "${paths[@]}" || return 1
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
    print("\t".join([m["executable"], os.path.dirname(m["manifest_path"]), t["name"], "/".join(t["kind"]), t["src_path"]]))
') || return 1
  if [ -z "$bins" ]; then
    echo "cargo_test: cargo listed no test binary for: cargo test ${cargo_args[*]}"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  fi
  local envk treek_lib treek_other
  # A key that could not be made is a red row, never an empty key.
  envk=$(test_env_key) && treek_lib=$(test_tree_key lib) && treek_other=$(test_tree_key other) &&
    [ ${#envk} -eq 64 ] && [ ${#treek_lib} -eq 64 ] && [ ${#treek_other} -eq 64 ] || {
    echo "cargo_test: the cache key could not be made (env '${envk-}', tree '${treek_other-}', lib tree '${treek_lib-}')"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  }
  [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] &&
    echo "key    row $row: env $envk ($TEST_STATE/env-key), tree $treek_other, lib tree $treek_lib" >&3
  local i=0 ran=0 cached=0 exe dir name kind src label h treek entry
  local -a labels=() hashes=() states=() exes=()
  while IFS=$'\t' read -r exe dir name kind src; do
    i=$((i + 1))
    label="$name ($kind)"
    treek=$treek_other
    [ "$src" = "$PWD/src/lib.rs" ] && treek=$treek_lib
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
    if [ -s "$entry" ] && [ -f "$entry.log" ]; then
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
    if [ "$rc_i" != 0 ]; then
      failed+=("${labels[i - 1]}: exit $rc_i, log $logs/$i.log")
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
  row_phase tests "$t_tests"
  if [ "${#failed[@]}" -gt 0 ]; then
    printf 'cargo_test: %d of %d test binaries failed:\n' "${#failed[@]}" "${#labels[@]}"
    printf '  FAILED binary %s\n' "${failed[@]}"
    return 1
  fi
}

# declared_tests <source>...: the name of every #[test] function the sources
# declare, one per line. A source is
#   <dir>              every .rs file under it,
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
    names=$(find "$file" -type f -name '*.rs' | LC_ALL=C sort | while IFS= read -r f; do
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
  if printf '%s\n' "$lines" | grep -qvE '^ *(PASS|SLOW|SKIP|LEAK) '; then return 1; fi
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

# The summary line and the verdict; the end of every run.
summary() {
  [ -z "${YAKOGL_CHECK_ROW_DEFS-}" ] || row_defs_end
  drain_entries
  stop_watch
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
  echo "check.sh: $oks ok, $fails failed, $gaps gap(s) (a gap was not run: it is not a pass), $skips skipped ($mode), $clippy_left_n clippy rows left to the nightly, $rows_cached not run (passed on main) in $((SECONDS - gate_t0))s; test binaries: $bins_run run, $bins_cached skipped (passed on main); runner: $runner_name"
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
  echo "tree $(test_tree_key other)"
  echo "lib-tree $(test_tree_key lib)"
  echo "names $(test_env_names | tr '\n' ' ')"
  exit 0
fi
# --tree-key-scan: the tree key row alone, and the summary
# (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--tree-key-scan" ]; then
  step "$TREE_KEY_ROW" tree_key_scan
  summary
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
  # as cargo would run rustc) and two rows that run no compiler. Each counts
  # its kind inside the same second as itself and fails above
  # YAKOGL_DEMO_AT_ONCE (default no limit). With one compiler slot the two
  # compilers cannot overlap; the two other rows can, because a row holds
  # no slot. A row waits up to 3 s for the other of its kind, so two that
  # can run at once are seen at once.
  for x in a b; do
    step "demo    compiler $x" "${RUSTC_WRAPPER:-env}" sh -c "touch '$demo/compiler.$x'; sleep 1; n=\$(ls '$demo'/compiler.* | wc -l); rm -f '$demo/compiler.$x'; echo \"compilers: \$n at once\"; test \$n -le ${YAKOGL_DEMO_AT_ONCE:-99}" --crate-name "demo_$x" src/lib.rs
  done
  for x in a b; do
    step "demo    row $x" sh -c "touch '$demo/row.$x'; i=0; while [ \$i -lt 30 ] && [ \$(ls '$demo'/row.* | wc -l) -lt 2 ]; do sleep 0.1; i=\$((i + 1)); done; n=\$(ls '$demo'/row.* | wc -l); sleep 0.5; rm -f '$demo/row.$x'; echo \"rows: \$n at once\"; test \$n -le ${YAKOGL_DEMO_AT_ONCE:-99}"
  done
  [ "${3-}" = nolanes ] || uses w:demo
  step "demo    writes the lane's file" sh -c "sleep 1 && echo written > '$demo/lane'"
  [ "${3-}" = nolanes ] || uses r:demo
  step "demo    reads the lane's file" test -s "$demo/lane"
  # YAKOGL_DEMO_ROW: one more row, a command of the caller's
  # (tools/check_pool_selftest.sh runs a probe of the jobserver in it).
  [ -z "${YAKOGL_DEMO_ROW-}" ] || step "demo    ${YAKOGL_DEMO_ROW_NAME:-extra}" sh -c "$YAKOGL_DEMO_ROW"
  # YAKOGL_DEMO_SELFTEST: one more row, a self-test of the caller's run as
  # the self-test rows run theirs (tools/check_pool_selftest.sh: exit 77 is a
  # gap).
  [ -z "${YAKOGL_DEMO_SELFTEST-}" ] || step "demo    selftest" selftest_row "$YAKOGL_DEMO_SELFTEST"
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
# place of a `uses` line). The first selected reader plans the row that
# makes the tables, just before itself, so the tables are made exactly when a
# row of the run reads them: not only when CONFIGS names `precompiled-shaders`
# (the no-compiler, aarch64 and artefact rows are not CONFIGS rows; a
# narrowed YAKOGL_CHECK_CONFIGS left them reading a table nothing made, #127),
# and not at all when no reader is selected.
TIER_TABLES_ROW=0
uses_tier_tables() {
  if [ "$TIER_TABLES_ROW" -eq 0 ] && wanted; then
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
tests_lib_done=0
for f in "${CONFIGS[@]}"; do
  tier=()
  scope "$(config_scopes "$f") tests"
  case "$f" in host-test,gpu-powervr,shaderc-online | host-test,gpu-vivante,shaderc-online) scope "$ROW_SCOPES local" ;; esac
  case "$f" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-gc7000.rs") ;;
  *precompiled-shaders*) tier=(env "YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/check-powervr.rs") ;;
  esac
  # A change confined to tests/ builds and runs the targets it reaches only
  # (TEST_TARGETS, tools/check_tests_reach.py), and the library's test_rules
  # once: they read tests/*.rs, which no other library test does.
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
  if [ "${#pick[@]}" -gt 0 ] && [ "$tests_lib_done" -eq 0 ]; then
    tests_lib_done=1
    [ "${#tier[@]}" -eq 0 ] || uses_tier_tables
    step "test    $f (--lib test_rules::, reads tests/*.rs)" \
      cargo_test "${tier[@]}" --no-fail-fast --no-default-features --features "$f" --lib test_rules::
  fi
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
    scope "$(config_scopes "$c")"
    uses_tier_tables
    step "clippy  $c (no compiler; lib and its tests)" "${alone[@]}" \
      cargo clippy --no-default-features --features "$c" --lib --profile test
    uses_tier_tables
    step "test    $c (no compiler: shaderc::precompiled)" \
      cargo_test "${alone[@]}" --no-default-features --features "$c" --lib shaderc::precompiled
  done
fi

for f in "${BUILD_ONLY_CONFIGS[@]}"; do
  scope "$(config_scopes "$f")"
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
    { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  for t in "$@"; do
    printf '%s\n' "$out" | grep -qxF "test $t ... ok" || { echo "knob test did not run and pass: $t"; return 1; }
  done
}
scope vivante
step "clippy  $KNOBS_CONFIG" cargo clippy --no-default-features --features "$KNOBS_CONFIG" --all-targets
step "test    $KNOBS_CONFIG (--lib, ${#KNOBS_TESTS[@]} knob tests by name)" knobs_lib_tests "$KNOBS_CONFIG" "${KNOBS_TESTS[@]}"
# The KICK_DIFF comparison (src/vivante/kick.rs `diff`) and the tiled render
# targets behind gc_tiled_rt seen through the GL API (tests/gc_tiled_rt.rs)
# exist only with the knobs, so their test binaries run here; every #[test]
# of the file must pass (tests_as_declared), so a cfg that stops compiling
# them turns the row red, not green.
knobs_file_tests() {
  local out
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "${2:-$KNOBS_CONFIG}" --test "$1" 2>&1) ||
    { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  printf '%s\n' "$out" | tests_as_declared "tests/$1.rs"
}
tests_row gc_kick_diff
step "test    $KNOBS_CONFIG (tests/gc_kick_diff.rs, every declared test)" knobs_file_tests gc_kick_diff
tests_row gc_tiled_rt
step "test    $KNOBS_CONFIG (tests/gc_tiled_rt.rs, every declared test)" knobs_file_tests gc_tiled_rt
# The mipmap chain in the open kick behind gc_chain_open_kick
# (docs/notes/gc-kick-continue.md C5; tests/gc_chain_open_kick.rs) and the
# knob-on W4/W5 words of gc_tiled_rt against Mesa's golden
# (tests/gc_tiled_ez_golden.rs): both need test-knobs, so no other row
# compiles them. Every #[test] of each must pass.
tests_row gc_chain_open_kick
step "test    $KNOBS_CONFIG (tests/gc_chain_open_kick.rs, every declared test)" knobs_file_tests gc_chain_open_kick
tests_row gc_tiled_ez_golden
step "test    $KNOBS_CONFIG (tests/gc_tiled_ez_golden.rs, every declared test)" knobs_file_tests gc_tiled_ez_golden
# W10, a single-level shadow sampled directly behind gc_tiled_sample
# (tests/gc_tiled_sample.rs); glmark2's slow scenes with gc_tiled_rt off and
# on beside the knob-off ceilings (tests/gc_scene_kicks_tiled.rs, the knobs
# without report-es2); and the TS-sourced RS resolve run by rs_interp
# (tests/gc_ts_resolve_interp.rs, no knob). Every #[test] of each must pass.
tests_row gc_tiled_sample
step "test    $KNOBS_CONFIG (tests/gc_tiled_sample.rs, every declared test)" knobs_file_tests gc_tiled_sample
tests_row gc_scene_kicks_tiled
step "test    $KNOBS_CONFIG (tests/gc_scene_kicks_tiled.rs, every declared test)" knobs_file_tests gc_scene_kicks_tiled
tests_row gc_ts_resolve_interp
step "test    host-test,gpu-vivante (tests/gc_ts_resolve_interp.rs, every declared test)" \
  knobs_file_tests gc_ts_resolve_interp "host-test,gpu-vivante"
# W12b's TS-aware depth read, bit-exact against the full read over a
# synthetic depth TS (tests/gc_depth_format_ts.rs) and on seeded random
# surfaces (tests/gc_depth_format_ts_props.rs), no knob. The whole-suite
# rows build both; these rows require every #[test] of each to run and pass.
tests_row gc_depth_format_ts
step "test    host-test,gpu-vivante (tests/gc_depth_format_ts.rs, every declared test)" \
  knobs_file_tests gc_depth_format_ts "host-test,gpu-vivante"
tests_row gc_depth_format_ts_props
step "test    host-test,gpu-vivante (tests/gc_depth_format_ts_props.rs, every declared test)" \
  knobs_file_tests gc_depth_format_ts_props "host-test,gpu-vivante"
# W11, the tiled mip chain behind gc_tiled_chain (tests/gc_tiled_chain_wire.rs:
# terrain's copy backs with gc_tiled_rt, gc_tiled_sample, C5 and the chain
# on, and the knob-off counts). Needs test-knobs, so no other row compiles
# it. Every #[test] must pass.
tests_row gc_tiled_chain_wire
step "test    $KNOBS_CONFIG (tests/gc_tiled_chain_wire.rs, every declared test)" knobs_file_tests gc_tiled_chain_wire
# Plan #355's pure-module host tests (TS sizes, layout, PE/early-z rules,
# register words, tiled chain), no knob: every #[test] of each must pass.
# gc_pe_zs_rules and gc_pe_overwrite_rules keep #[ignore]d cases (documented
# differences from etnaviv), which tests_as_declared refuses, so they run plain.
tests_row gc_ts_sizes
step "test    host-test,gpu-vivante (tests/gc_ts_sizes.rs, every declared test)" \
  knobs_file_tests gc_ts_sizes "host-test,gpu-vivante"
tests_row gc_rs_clear_depth_mask
step "test    host-test,gpu-vivante (tests/gc_rs_clear_depth_mask.rs, every declared test)" \
  knobs_file_tests gc_rs_clear_depth_mask "host-test,gpu-vivante"
tests_row gc_layout_props
step "test    host-test,gpu-vivante (tests/gc_layout_props.rs, every declared test)" \
  knobs_file_tests gc_layout_props "host-test,gpu-vivante"
tests_row gc_tex_layout_etnaviv
step "test    host-test,gpu-vivante (tests/gc_tex_layout_etnaviv.rs, every declared test)" \
  knobs_file_tests gc_tex_layout_etnaviv "host-test,gpu-vivante"
tests_row gc_pe_zs_rules
step "test    host-test,gpu-vivante (tests/gc_pe_zs_rules.rs, ignored etnaviv mismatches left out)" \
  cargo_test --no-default-features --features host-test,gpu-vivante --test gc_pe_zs_rules
tests_row gc_early_z_rules
step "test    host-test,gpu-vivante (tests/gc_early_z_rules.rs, every declared test)" \
  knobs_file_tests gc_early_z_rules "host-test,gpu-vivante"
tests_row gc_pe_overwrite_rules
step "test    host-test,gpu-vivante (tests/gc_pe_overwrite_rules.rs, ignored etnaviv mismatches left out)" \
  cargo_test --no-default-features --features host-test,gpu-vivante --test gc_pe_overwrite_rules
tests_row gc_tiled_regs_mesa
step "test    host-test,gpu-vivante (tests/gc_tiled_regs_mesa.rs, every declared test)" \
  knobs_file_tests gc_tiled_regs_mesa "host-test,gpu-vivante"
tests_row gc_tiled_regs_ts
step "test    host-test,gpu-vivante (tests/gc_tiled_regs_ts.rs, every declared test)" \
  knobs_file_tests gc_tiled_regs_ts "host-test,gpu-vivante"
tests_row gc_tiled_chain
step "test    host-test,gpu-vivante (tests/gc_tiled_chain.rs, every declared test)" \
  knobs_file_tests gc_tiled_chain "host-test,gpu-vivante"
# glmark2's terrain, shadow and refract with `gc_tiled_rt` off and on
# (tests/gc_scene_kicks_tiled_rt.rs, plan #355): the scene harness needs
# report-es2, so no other row compiles the file. Linted and run here; every
# #[test] of it must pass (tests_as_declared).
KNOBS_ES2_CONFIG="$KNOBS_CONFIG,report-es2"
step "clippy  $KNOBS_ES2_CONFIG (tests/gc_scene_kicks_tiled_rt.rs)" \
  cargo clippy --no-default-features --features "$KNOBS_ES2_CONFIG" --test gc_scene_kicks_tiled_rt
step "test    $KNOBS_ES2_CONFIG (tests/gc_scene_kicks_tiled_rt.rs, every declared test)" \
  knobs_file_tests gc_scene_kicks_tiled_rt "$KNOBS_ES2_CONFIG"
# shadow and refract with the depth-sample knob on beside off
# (tests/gc_scene_kicks_depth_tpu.rs): the same report-es2 harness.
tests_row gc_scene_kicks_depth_tpu
step "test    $KNOBS_ES2_CONFIG (tests/gc_scene_kicks_depth_tpu.rs, every declared test)" \
  knobs_file_tests gc_scene_kicks_depth_tpu "$KNOBS_ES2_CONFIG"
scope pvr
step "clippy  $KNOBS_POWERVR_CONFIG" cargo clippy --no-default-features --features "$KNOBS_POWERVR_CONFIG" --all-targets
step "test    $KNOBS_POWERVR_CONFIG (--lib, ${#KNOBS_POWERVR_TESTS[@]} knob tests by name)" \
  knobs_lib_tests "$KNOBS_POWERVR_CONFIG" "${KNOBS_POWERVR_TESTS[@]}"
tests_row pvr_draw_targets_knob
step "test    $KNOBS_POWERVR_CONFIG (tests/pvr_draw_targets_knob.rs, every declared test)" \
  knobs_file_tests pvr_draw_targets_knob "$KNOBS_POWERVR_CONFIG"

# The draw-target knob of each GPU that has one, seen through the GL core
# (plan #368 RC14, docs/notes/mrt4-v3d-pvr.md section 3): the V3D's
# v3d_debug_set_draw_targets on its own (tests/v3d_draw_targets_knob.rs),
# and the four-target proofs of the V3D and the PowerVR back ends, which set
# the count through their GPU's setter (tests/es3_mrt4_v3d.rs,
# tests/es3_mrt4_pvr.rs). Each file compiles only with test-knobs, so no
# other row runs it; every #[test] of it must pass (tests_as_declared).
KNOBS_V3D_CONFIG="host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs"
scope v3d
tests_row v3d_draw_targets_knob
step "test    $KNOBS_V3D_CONFIG (tests/v3d_draw_targets_knob.rs, every declared test)" \
  knobs_file_tests v3d_draw_targets_knob "$KNOBS_V3D_CONFIG"
tests_row es3_mrt4_v3d
step "test    $KNOBS_V3D_CONFIG (tests/es3_mrt4_v3d.rs, every declared test)" \
  knobs_file_tests es3_mrt4_v3d "$KNOBS_V3D_CONFIG"
scope pvr
tests_row es3_mrt4_pvr
step "test    $KNOBS_POWERVR_CONFIG (tests/es3_mrt4_pvr.rs, every declared test)" \
  knobs_file_tests es3_mrt4_pvr "$KNOBS_POWERVR_CONFIG"
# PowerVR integer colour attachments past the pixel's four output registers
# (issue #313; dEQP-GLES3 common.modf vec3/vec4, fragment_out.array.{int,uint},
# the precision mat4 executors): eight to sixteen dwords of one integer layout
# drawn through the GL core, the attachments that do not fit stored to tile
# buffers and loaded back by the layout's end-of-tile program (eot2_tb1,
# eot3_tb12, eot4_tb2, eot4_tb3; src/pvr/mrt_layout.rs). The file sets four
# draw buffers through pvr_debug_set_draw_targets, so it compiles only with
# test-knobs and no other row runs it; every #[test] of it must pass.
tests_row pvr_int_spill
step "test    $KNOBS_POWERVR_CONFIG (tests/pvr_int_spill.rs, every declared test)" \
  knobs_file_tests pvr_int_spill "$KNOBS_POWERVR_CONFIG"
# Its neighbours, the other PowerVR MRT host tests that set the draw-target
# count through pvr_debug_set_draw_targets (fbb08b8b3): each file's
# crate-level cfg needs test-knobs since then, so the whole-suite rows compile
# it to nothing and these rows are the only ones that run it.
# tests/es3_pvr_int_mixed_gl.rs , tests/pvr_mat4_precision.rs and tests/pvr_mat23_precision.rs are the
# spill's mixed layouts and its 54 dEQP programs, tests/pvr_f16_mrt_gl.rs and
# tests/es3_pvr_float_mix_gl.rs the float half, tests/es3_pvr_mrt_load.rs and
# tests/pvr_eot_words_pin.rs the load and the end-of-tile words of every
# layout. Every #[test] of each must pass (tests_as_declared).
for t in es3_pvr_int_mixed_gl pvr_mat4_precision pvr_mat23_precision pvr_f16_mrt_gl es3_pvr_float_mix_gl \
  es3_pvr_mrt_load pvr_eot_words_pin; do
  tests_row "$t"
  step "test    $KNOBS_POWERVR_CONFIG (tests/$t.rs, every declared test)" \
    knobs_file_tests "$t" "$KNOBS_POWERVR_CONFIG"
done
# The partial-render files of the same change declare tests under msaa-fbo
# and under its absence, so no one feature set runs every declared test:
# each runs with the knobs alone and with msaa-fbo beside them.
for t in pvr_pr_eligibility pvr_pr_fill_guard pvr_pr_variant_pbe; do
  step "test    $KNOBS_POWERVR_CONFIG (tests/$t.rs)" \
    cargo_test --no-fail-fast --no-default-features --features "$KNOBS_POWERVR_CONFIG" --test "$t"
  step "test    $KNOBS_POWERVR_CONFIG,msaa-fbo (tests/$t.rs)" \
    cargo_test --no-fail-fast --no-default-features --features "$KNOBS_POWERVR_CONFIG,msaa-fbo" --test "$t"
done

# The STM32MP257F's GPU (`vivante-st`, Cargo.toml): the same back end built
# with ST's GCNANOULTRA31_VIP2 row as `vivante::profile::ACTIVE`. No row
# above has the feature, so they test the i.MX8MP's build; these lint it,
# run the library's tests with it (the GL core's line-width range and the
# back end's clamped wide-line width among them) and the two profile files
# (ACTIVE is the ST row, the range is 1..16).
VIVANTE_ST_CONFIG="host-test,vivante-st,shaderc-online"
scope vivante
step "clippy  $VIVANTE_ST_CONFIG" cargo clippy --no-default-features --features "$VIVANTE_ST_CONFIG" --all-targets
step "test    $VIVANTE_ST_CONFIG (--lib)" \
  cargo_test --no-fail-fast --no-default-features --features "$VIVANTE_ST_CONFIG" --lib
step "test    $VIVANTE_ST_CONFIG (tests/vivante_profile.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$VIVANTE_ST_CONFIG" --test vivante_profile
step "test    $VIVANTE_ST_CONFIG (tests/vivante_st_profile.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$VIVANTE_ST_CONFIG" --test vivante_st_profile

# gl_FragDepth on the GC7000UL (plan #340, docs/notes/gl-fragdepth.md): the
# depth written, clamped, to r0.z with `viv.ps_depth_out_reg` 0 and
# `writes_depth` 1, the `gl_FragCoord` copy that keeps the pixel's depth a
# shader writes and reads, the written values run through the tests/common
# interpreter, and the early-Z rule's PE_DEPTH_CONFIG and RA_EARLY_DEPTH
# words (tests/es3_fragdepth_gc.rs); and the GC7000UL half of the nine dEQP
# fragdepth shapes (tests/es3_fragdepth_cases.rs; its V3D half runs in the
# V3D rows below). Compiles to nothing under report-es2.
scope vivante
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_fragdepth_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_fragdepth_gc
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_fragdepth_cases.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_fragdepth_cases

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
  printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20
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
  passed=$(printf '%s\n' "$out" | sed -nE 's/^test result: ok\. ([0-9]+) passed.*/\1/p' | head -1)
  if [ -z "$passed" ] || [ "$passed" -lt "$V3D_MIN_TESTS" ]; then
    echo "only ${passed:-no} test(s) passed; the row expects at least $V3D_MIN_TESTS"
    return 1
  fi
  # The summary's own ignored count must equal the rows written; if not, a
  # line format changed and the list is incomplete.
  local want got
  want=$(printf '%s\n' "$out" | sed -nE 's/^test result: ok\. .* ([0-9]+) ignored;.*/\1/p' | head -1)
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
scope v3d v3d71
step "test    $V3D71_CONFIG (tests/v3d71_gl_table.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D71_CONFIG" --test v3d71_gl_table
step "test    $V3D71_CONFIG (tests/v3d71_table_tex.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D71_CONFIG" --test v3d71_table_tex
scope v3d
# The V3D compiler (src/shaderc/online/v3d) and the Mesa QPU packer build.rs
# compiles for it exist only in `gpu-v3d` builds (docs/source-form.md, F1),
# so the rows that ran its tests without the feature -- `host-test,shaderc-online`
# and its report-es2 twin, until 2026-10-01 -- no longer can. They run here:
# the QPU interpreter validated on Mesa's code (tests/v3d_sim_mesa.rs), and the
# compiler's own tests (roundtrip, mesa_ref, golden, qpu_ffi, chain, ...) and
# v3d_sim_mesa again in a report-es2 build, whose pins differ (GLSL ES 3.00
# refused). The ES 2.0 build's GL suite is not in that row: it never ran with
# gpu-v3d before either. tests/v3d_cube_noseamless.rs (the Pi 4's
# non-seamless cube defect, docs/v3d-noseamless-cube.md) runs in both builds
# too: the keyed (cube_noseam) programs against a non-seamless reference
# computed in the test, and the unkeyed ones as golden hashes.
step "test    $V3D_CONFIG (tests/v3d_sim_mesa.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_sim_mesa
step "test    $V3D_CONFIG (tests/v3d_cube_noseamless.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_cube_noseamless
# glClear on the V3D (tests/v3d_clear.rs, from the investigation
# es2-v3d-clear.md section 5.1, removed by 358ca5324): the TLB/quad
# decision, the clear quad's state and the scissor geometry, and dEQP's 19
# color_clear cases on a model of the two clear paths. Both builds:
# dEQP-GLES2 runs on the report-es2 one.
step "test    $V3D_CONFIG (tests/v3d_clear.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_clear
# glmark2's V3D allocations replayed through the OSAL's carve-out allocator
# (src/osal/v3d_granules.h) and Mesa's layout (driver/src/v3d/v3d_tex.c), both
# built from C by the test with `cc`: every large request fits the Pi 4's
# 96 MiB, and 48 MiB reproduces the refusals RESULTS.md records.
step "test    $V3D_CONFIG (tests/v3d_glmark2_mem.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_glmark2_mem
# The render image a sampled render target is stored into and its TFU-made
# mip chain (src/v3d/backend.rs RtImage): refract's one-level and 11-level
# layouts and the chain's TFU job against Mesa's rules, and the TLB's and
# the TMU's words of one image agreeing, on the real driver/src/v3d/v3d_tex.c
# (built with cc, as the replay above).
step "test    $V3D_CONFIG (tests/v3d_rt_sample.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_rt_sample
# glmark2 shadow's depth texture sampled from its D24S8 buffer (src/v3d/
# backend.rs depth_sample, GlesTextureBind::depth_id): the GL core's frame
# on the real backend with the real driver/src/v3d/v3d_tex.c (built with
# cc, as the two rows above), no CPU resolve and no tiled copy a frame, the
# texture unit's words equal to the resolve's.
step "test    $V3D_CONFIG (tests/depth_resolve_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test depth_resolve_v3d
# glGenerateMipmap on glmark2's rendered-into RGBA8 chains (terrain, refract)
# on the real V3D backend: the CPU filter with the TFU off, the chain made
# from the render image with it on. Its PowerVR half runs in the PowerVR rows.
step "test    $V3D_CONFIG (tests/mipmap_offer_guard.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test mipmap_offer_guard
# The host OSAL's model of the V3D's TFU (src/osal/linux.c "the TFU", built
# with cc with v3d_tex.c): its mip chains equal the GL core's glGenerateMipmap
# tiled as the backend's CPU copy, for POT and NPOT sizes and RGBA8, R8 and
# RG8; its raster tilings equal the CPU tiling; and the jobs it refuses.
step "test    $V3D_CONFIG (tests/v3d_tfu_host.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_tfu_host
# glGenerateMipmap's TFU job queued behind the render job that stores its
# level 0 (OSAL_QUERY_V3D_TFU_QUEUE), with no CPU wait inside the call: the
# GL core's refract-shaped frame on the real backend and v3d_tex.c (built
# with cc), on an OSAL of the board's order (one job in flight, the queued
# TFU run when that job is finished, before the job sampling the chain).
step "test    $V3D_CONFIG (tests/v3d_tfu_mipmap_nowait.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_tfu_mipmap_nowait
# The CPU time inside the backend's waits for the GPU (v3d_wait_time, beside
# v3d_counters): a known number of waits shows the count and a time that
# adds up, on an OSAL with a stepping clock and on one with none.
step "test    $V3D_CONFIG (tests/v3d_wait_time.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_wait_time
# A CPU mipmap filter of a just-rendered target sees the render, no glFinish
# before it (the order settle_texture's drain guarantees; its PowerVR half
# runs in the PowerVR rows).
step "test    $V3D_CONFIG (tests/gl_settle_order_pin.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test gl_settle_order_pin
# Every CPU reader of a sampled render target's level 0 (the lazy raster
# storage: a reader sees what the last job rendered), on the real backend.
step "test    $V3D_CONFIG (tests/v3d_lazy_raster_readers.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_lazy_raster_readers
# A sampled depth texture's R32F storage: allocated and written only when
# something reads it.
step "test    $V3D_CONFIG (tests/v3d_depth_storage.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_depth_storage
# The uniform values each draw reads (the host arrays against the NC
# uniform block), the guard of the host-only uniform path.
step "test    $V3D_CONFIG (tests/v3d_uniform_host.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_uniform_host
# ES 3.0's integer colour render targets through the GL API (the stand-in
# back end of the test draws nothing); the ES 2.0 report below must refuse
# every one of the formats.
step "test    $V3D_CONFIG (tests/es3_int_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_int_rt
# The V3D's own half of the integer and ES 3.0 colour render targets
# (int-rt-v3d): the TLB render-target rows of src/v3d/state.rs against
# Mesa's table, the clear words, and the compiler's 32-bit TLB writes of an
# integer output on the QPU interpreter. Compiles to nothing under
# report-es2 (no row below).
step "test    $V3D_CONFIG (tests/es3_int_rt_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_int_rt_v3d
# The V3D's 16F and R32F colour render targets as they are today (test-v3d-half):
# the render target words, the clear words and the compiler's TLB writes of a
# float, vec2 and vec4 output. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_half_float_rt_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_half_float_rt_v3d
# The V3D compiler's f32 render-target key (v3d-f32-key): the key of a float
# output and the 32-bit TLB write it selects, against the integer keys. And
# the clear-colour words of the float, 128-bpp and R11F_G11F_B10F render
# targets (v3d-clear-words), in clear_mrt.rs against Mesa's. Compiles to
# nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_v3d_f32_rt_key.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_v3d_f32_rt_key
step "test    $V3D_CONFIG (tests/es3_v3d_clear_float_words.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_v3d_clear_float_words
# The same float render targets on the GC7000UL and the PowerVR as they are
# today (test-gc-half, gc-mrt16f-test, test-pvr-half): the render-target
# state, the RGBA16F-beside-another-draw-buffer path, and the PowerVR's 16F
# and R32F target words. The GC7000UL's RG16F row is #[ignore]d with its
# reason (the GC arm). Compiles to nothing under report-es2.
scope vivante
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_half_float_rt_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_half_float_rt_gc
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_half_float_mrt_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_half_float_mrt_gc
scope pvr
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_half_float_rt_pvr.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_half_float_rt_pvr
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_rgba32f_pvr.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_rgba32f_pvr
# The PowerVR's R, RG and RGB colour targets kept in a four-lane store (#313,
# dEQP-GLES3 fbo family F5): the PBE swizzle writes 0, 0, 1 into the lanes
# of the channels the format lacks. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_fbo_channels.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbo_channels
scope v3d
# The V3D samples the ES 3.0 storage classes (formats-v3d): each class's
# texture shader state record (packed by the real driver/src/v3d/v3d_tex.c)
# and C table row against Mesa's format table, the 32-bit return classes,
# and the compiler's integer-sampler reads on the QPU interpreter. Compiles
# to nothing under report-es2 (no row below).
step "test    $V3D_CONFIG (tests/es3_formats_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_formats_v3d
# ETC2/EAC on the V3D (plan #354, docs/notes/etc2-eac.md): the four block
# classes in V3D_SAMPLED_TEXFMTS with Mesa's ETC2/EAC texture record, the six
# names the GL core decodes at upload sampled in the class each lands in, and
# the draw's sampler carrying its compare (tests/es3_etc2_v3d.rs); the store
# of those classes and the TMU's read of them on the QPU interpreter, within
# dEQP's ETC2/EAC thresholds (tests/es3_decoded_class_v3d.rs). Every 11-bit
# EAC value survives the half-float store of that decode within them
# (tests/eac_half_precision.rs; the PowerVR and GC7000 rows run it with the
# rest of tests/). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_etc2_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_etc2_v3d
step "test    $V3D_CONFIG (tests/es3_decoded_class_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_decoded_class_v3d
step "test    $V3D_CONFIG (tests/eac_half_precision.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test eac_half_precision
# The V3D's float colour targets (v3d-cbf-test-draft, v3d-arm): what the 16F
# targets clear, draw and read back today; with `color-buffer-float` on the
# same file runs the claimed GL_EXT_color_buffer_float path (the V3D's alone
# today, docs/notes/es3-float-targets.md).
step "test    $V3D_CONFIG (tests/es3_color_buffer_float_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_color_buffer_float_v3d
step "test    $V3D_CONFIG,color-buffer-float (tests/es3_color_buffer_float_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG,color-buffer-float" --test es3_color_buffer_float_v3d
# The V3D shader back end's GLSL ES 3.00 gaps the dEQP corpus found
# (matrix vertex attributes, integer shifts, trunc), built and run on the
# interpreter. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_shaderc_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_shaderc_v3d
# ES 3.0 transform feedback objects, varyings, queries and rasterizer
# discard through the GL API (the capture itself is item tf-capture); the ES
# 2.0 report below pins the old answers.
step "test    $V3D_CONFIG (tests/es3_tf_api.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_tf_api
# ES 3.0's sRGB colour buffers and textures through the GL API (the stand-in
# back end stores a clear as one that encodes must); the V3D samples the
# class and refuses a draw into it by name. The ES 2.0 report below must
# have no sRGB format.
step "test    $V3D_CONFIG (tests/es3_srgb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_srgb
# ES 3.0 occlusion queries through the GL API against a sample-counting
# fake back end (results across kicks, the waits before a counter is reset
# or read, the errors); the ES 2.0 report below must refuse them.
step "test    $V3D_CONFIG (tests/es3_occlusion_gl.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_occlusion_gl
# glDrawBuffers, glReadBuffer and four colour attachments through the GL API;
# the ES 2.0 report below runs the file's one test.
step "test    $V3D_CONFIG (tests/es3_mrt_gl.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_mrt_gl
# The float colour target decision of docs/notes/es3-float-targets.md on the V3D build (the PowerVR and GC7000 rows run it with the rest of tests/). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_float_target.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_float_target
# RG32F, RGBA32F and R11F_G11F_B10F are not colour-renderable without GL_EXT_color_buffer_float, on the V3D build (the PowerVR and GC7000 rows run it with the rest of tests/). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_float32_rt_off.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_float32_rt_off
step "test    $V3D_CONFIG (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_color_buffer_float
# The same default-off contract in the PowerVR and the GC7000UL build
# (cbf-test-draft), and with `color-buffer-float` on in all three host
# configurations (core-claim, cbf-feature, v3d-arm): the extension is listed
# only where the build's back end is `color_buffer_float_capable`
# (src/backend.rs), which is the V3D with the feature alone, so the PowerVR
# and GC7000UL rows pass with the feature on unchanged. Compiles to nothing
# under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_color_buffer_float
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_color_buffer_float
step "test    $V3D_CONFIG,color-buffer-float (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG,color-buffer-float" --test es3_color_buffer_float
step "test    host-test,gpu-powervr,shaderc-online,color-buffer-float (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-powervr,shaderc-online,color-buffer-float" --test es3_color_buffer_float
step "test    host-test,gpu-vivante,shaderc-online,color-buffer-float (tests/es3_color_buffer_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-vivante,shaderc-online,color-buffer-float" --test es3_color_buffer_float
# ReadPixels' format/type pairs and values of the 16F colour targets as they
# are today (test-rp-half), the attachment and renderbuffer getters of the
# same targets (test-get-half; the 6.1.13 draw-framebuffer *_BITS test is
# #[ignore]d with its reason), and glBlendFunc on the 16F targets, accepted
# today with no GL_EXT_float_blend claim (blend16f-test). Each runs in the
# three GPUs' host build. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_readpixels_half_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_readpixels_half_float
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_readpixels_half_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_readpixels_half_float
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_readpixels_half_float.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_readpixels_half_float
step "test    $V3D_CONFIG (tests/es3_half_float_getters.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_half_float_getters
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_half_float_getters.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_half_float_getters
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_half_float_getters.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_half_float_getters
step "test    $V3D_CONFIG (tests/es3_half_float_blend.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_half_float_blend
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_half_float_blend.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_half_float_blend
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_half_float_blend.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_half_float_blend
# The float colour surface classes of the back-end ABI (surf-abi):
# GLES_SURF_RG32F, GLES_SURF_RGBA32F and GLES_SURF_R11F_G11F_B10F as
# constants, undrawable on a back end that has not claimed the formats. In
# every GPU host build.
step "test    $V3D_CONFIG (tests/es3_float_surf_abi.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_float_surf_abi
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_float_surf_abi.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_float_surf_abi
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_float_surf_abi.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_float_surf_abi
# The CPU half-float and R11F_G11F_B10F pack helpers of src/gl/float_pack.rs
# (float-pack): the file needs no GPU feature, so the PowerVR host
# configuration runs it (the bulk suite runs it in every configuration).
step "test    host-test,gpu-powervr (tests/es3_float_pack.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr --test es3_float_pack
# glBlitFramebuffer's colour-format errors (ES 3.0.6 4.3.3) with RGBA16F in
# place of the old R32F image (blit-int-r32f): a float image no longer makes
# those blits valid-by-format-change that the integer rules refuse. The three
# GPU host configurations; no GPU draws (the stand-in back end draws
# nothing), and not in a report-es2 build.
step "test    $V3D_CONFIG (tests/es3_blit_int_err.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_blit_int_err
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_blit_int_err.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_blit_int_err
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_blit_int_err.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_blit_int_err
# glClear and glClearBuffer on the 16F colour targets (the PowerVR and GC7000 rows run it with the rest of tests/). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_half_float_clearbuffer.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_half_float_clearbuffer
# The EGL attribute lists of glmark2 and Slint on the Pi 4's
# windows (the PowerVR and GC7000 rows above run it with the rest of tests/).
step "test    $V3D_CONFIG (tests/egl_bench_configs.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test egl_bench_configs
# ES 3.0 vertex arrays in buffer objects (packed 2_10_10_10 and half-float
# converted to float32 rows, the integer w of a narrow ivec4/uvec4 array)
# through the GL API against a recording stand-in back end. Not an ES 2.0
# report row: the test compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_vertex_arrays.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_vertex_arrays
# The PowerVR's native 2D array (docs/es3/pvr-2darray.md): the texture-state
# words of the layer-major copy, the smp each form compiles to and the layer
# arithmetic run in the byte model. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_2darray.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_2darray
# A NPOT PowerVR 2D array with a mip chain (dEQP-GLES3 texture.specification
# *_2d_array 57x44x5 and 57x63x5, family gl-npot-2darray-levels): the GL core
# holds the chain packed (texture.rs packed_npot_array), every level lands
# where the native array's descriptor points, and a stacked-array program
# samples level 0 alone. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_npot_array_chain.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_npot_array_chain
# PowerVR shadow samplers (docs/es3/pvr-2darray.md section 7): every ES 3.00
# shadow look-up form compiles, the compare and the per-texel (PCF) path run
# in the byte model. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_shadow.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_shadow
# The PowerVR's native 3D texture (docs/notes/pvr-3d-native.md): the smp each
# sampler3D form compiles to, the record bit, textureSize, and the grid of
# slices with the switch off. Compiles to nothing under report-es2.
# The online compile cache keys on the native 3D and 2D-array switches.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_native_switch_cache.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_native_switch_cache
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_3d
# The dEQP texture.filtering.3d programs with native 3D on: one 3D smp, at
# most 48 groups (#1285's cost pin); off it is the grid of slices.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_3d_groups.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_3d_groups
# A NPOT PowerVR cube map with a mip chain (dEQP-GLES3 texture.specification
# *cube_57x57*): the GL core holds the chain packed (texture.rs
# packed_npot_cube), every level lands where the descriptor the native
# cube's bind gets points, and a stacked-cube program samples level 0 alone.
# Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_npot_cube.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_npot_cube
# PowerVR textureSize (the 38 dEQP shaders.texture_functions.texturesize
# cases): every sampler kind in both stages, with the TPU's own cube, array
# and volume on and off, run in the byte model over the descriptor words the
# draw's bind gets. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_texsize.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_texsize
# Four-target MRT on PowerVR (tests/es3_mrt4_pvr.rs); needs the test knobs.
step "test    host-test,gpu-powervr,shaderc-online,test-knobs (tests/es3_mrt4_pvr.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_pvr
# The PowerVR instance divisor against a random reference
# (tests/es3_pvr_divisor_random.rs); needs pvr-instance-divisor.
step "test    host-test,gpu-powervr,shaderc-online,pvr-instance-divisor (tests/es3_pvr_divisor_random.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-instance-divisor --test es3_pvr_divisor_random
# PowerVR gl_FragDepth (the dEQP fbo.depth clamp cases): the written depth
# clamped by a saturating fadd, fed to the ISP by depthf, and the record's
# writes_depth kept apart from its sampler flavours (native_cube). Compiles
# to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_fragdepth.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_fragdepth
# The dEQP sglr shaders of texture.specification, texture.units and fbo
# (493 AM62P cases of ad2b5ed failed to compile them): each distinct pair
# through glCompileShader / glLinkProgram on the PowerVR online compiler.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_sglr_shaders.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_sglr_shaders
# A cube face rendered into in the open frame for another framebuffer, then
# sampled by a native-cube program (dEQP-GLES3 texture.specification, fbo):
# the frame is submitted and the twiddled copy made from what was drawn; a
# feedback-loop cube keeps the stacked image. Compiles to nothing under
# report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_cube_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_cube_rt
# pvr_mip_three_levels: three mip levels a render: store words of terrain's chains (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_mip_three_levels.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mip_three_levels
# pvr_mip_formats: three levels a render on every dEQP mipmap.generate format (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_mip_formats.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mip_formats
# pvr_mip_shapes: three levels a render on degenerate chain shapes (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_mip_shapes.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mip_shapes
# pvr_mip_mixed_pitch: three levels a render at NPOT and padded-pitch sizes (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_mip_mixed_pitch.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mip_mixed_pitch
# pvr_mip_ties: the pack tie rule in the three-levels mip chain (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_mip_ties.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mip_ties
# pvr_refract_lod: glmark2 refract's mip LOD and the three-levels knob (docs/notes/pvr-mip-three-levels.md).
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_refract_lod.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_refract_lod
# The six ES 3.0 ETC2/EAC names the GL core decodes at upload (docs/notes/
# etc2-eac.md): each name accepted by glCompressedTexImage* and stored as the
# decoder's values in the class the design gives it, the compressed format
# list of ETC1 and the ten, and the error rules of the sub-image, copy,
# mipmap and FBO forms, through the GL API on a stand-in back end
# (tests/es3_etc2_eac.rs, its header's two builds). The compressed-upload
# error rules of the eleven stored names against ES 3.0.6 3.8.6 and dEQP's
# negative_api expectations (tests/es3_etc2_negative.rs; the PowerVR build,
# which stores every row). Compile to nothing under report-es2.
step "test    host-test,gpu-powervr (tests/es3_etc2_eac.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr --test es3_etc2_eac
step "test    host-test,gpu-vivante (tests/es3_etc2_eac.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante --test es3_etc2_eac
step "test    host-test,gpu-powervr (tests/es3_etc2_negative.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr --test es3_etc2_negative
# gl_FragDepth on the V3D (plan #340, docs/notes/gl-fragdepth.md): the TLB Z
# write per pixel in place of the pass-through Z from the FEP, the
# `writes_z`/`disable_ez` program data and the value each writer computes, run
# on the 4.2 and 7.1 interpreters (tests/es3_fragdepth_v3d.rs); the shader
# record's "fragment shader does Z writes" bit and the binner's early Z bits
# of such a program, packed by the real job builder
# (tests/es3_fragdepth_v3d_state.rs); the written values, lane by lane, on the
# interpreter (tests/es3_fragdepth_v3d_sim.rs); and the V3D half of the nine
# dEQP fragdepth shapes (tests/es3_fragdepth_cases.rs; its GC7000UL half runs
# in the vivante rows above). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_fragdepth_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_fragdepth_v3d
step "test    $V3D_CONFIG (tests/es3_fragdepth_v3d_state.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_fragdepth_v3d_state
step "test    $V3D_CONFIG (tests/es3_fragdepth_v3d_sim.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_fragdepth_v3d_sim
step "test    $V3D_CONFIG (tests/es3_fragdepth_cases.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_fragdepth_cases
# Shadow samplers on the V3D (docs/notes/v3d-shadow.md): every shadow look-up
# form of GLSL ES 3.00 compiles through SHC_ONLINE and its compare (TMUDREF)
# runs on the QPU interpreter against values computed from ES 3.0.6
# 3.8.15.1 (tests/es3_shadow_v3d.rs); a draw's sampler record carries the
# texture's GL_TEXTURE_COMPARE_FUNC, read back and run on the interpreter
# (tests/es3_shadow_v3d_draw.rs; four forms also ride the ETC2 draw row
# above). Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_shadow_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_shadow_v3d
step "test    $V3D_CONFIG (tests/es3_shadow_v3d_draw.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_shadow_v3d_draw
# ES 3.0 multisample renderbuffers, the pin files of docs/notes/es3-msaa-renderbuffers.md:
# today's one-sample behaviour of the GL core and of each back end, and the
# ignored tests of the expected result (not run). Compile to nothing under
# report-es2.
step "test    $V3D_CONFIG (tests/es3_msaa_gl.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl
step "test    host-test,gpu-powervr,shaderc-online,test-knobs (tests/es3_msaa_pvr.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_msaa_pvr
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_msaa_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_msaa_gc
# The remaining multisample test files (stand-in GL core, store, hw words, read errors):
step "test    $V3D_CONFIG (tests/es3_msaa_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_v3d
step "test    $V3D_CONFIG (tests/es3_msaa_gl_blitmask.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_blitmask
step "test    $V3D_CONFIG (tests/es3_msaa_gl_clear.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_clear
step "test    $V3D_CONFIG (tests/es3_msaa_gl_complete.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_complete
step "test    $V3D_CONFIG (tests/es3_msaa_gl_copy.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_copy
step "test    $V3D_CONFIG (tests/es3_msaa_gl_coverage.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_coverage
step "test    $V3D_CONFIG (tests/es3_msaa_gl_draws.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_draws
step "test    $V3D_CONFIG (tests/es3_msaa_gl_ds.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_ds
step "test    $V3D_CONFIG (tests/es3_msaa_gl_es31_absent.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_es31_absent
step "test    $V3D_CONFIG (tests/es3_msaa_gl_formats.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_formats
step "test    $V3D_CONFIG (tests/es3_msaa_gl_iformat.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_iformat
step "test    $V3D_CONFIG (tests/es3_msaa_gl_life.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_life
step "test    $V3D_CONFIG (tests/es3_msaa_gl_mrt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_mrt
step "test    $V3D_CONFIG (tests/es3_msaa_gl_query.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_query
step "test    $V3D_CONFIG (tests/es3_msaa_gl_rect.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_rect
step "test    $V3D_CONFIG (tests/es3_msaa_gl_srgb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_srgb
step "test    $V3D_CONFIG (tests/es3_msaa_gl_state.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_state
step "test    $V3D_CONFIG (tests/es3_msaa_gl_texdst.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_texdst
step "test    $V3D_CONFIG (tests/es3_msaa_gl_window.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_gl_window
step "test    $V3D_CONFIG (tests/es3_msaa_read_errors.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_msaa_read_errors
step "test    host-test,gpu-powervr,shaderc-online,report-es2 (tests/es3_msaa_gl_es2ctx.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test es3_msaa_gl_es2ctx
step "test    host-test,gpu-powervr (tests/msaa_store_api.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr --test msaa_store_api
step "test    host-test,gpu-vivante (tests/msaa_hw_gc_api.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante --test msaa_hw_gc_api
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_msaa_rb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_msaa_rb
# The graphicsfuzz bubblesort_flag shaders through the PowerVR online chain and the USC byte model.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_metamorph_bubblesort.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_metamorph_bubblesort
# Integer-format cube textures on the PowerVR's stacked and native cube paths.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_int_cube.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_int_cube
# The lod-0 texelFetch(Offset) look-ups of 3D and 2D-array textures on the PowerVR.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_texfetch_fixed.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_texfetch_fixed
# The dEQP-GLES3 2D-array group shapes with the native 2D array on and off.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_array_native_cases.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_array_native_cases
# The PowerVR texture state words with base level, max level and min/max LOD.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_tex_lod_words.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_tex_lod_words
# GL_MAX_VERTEX_OUTPUT_COMPONENTS 64 on the PowerVR.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_vout64.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_vout64
# A slice of a volume or a layer of a 2D array rendered into in the open frame
# for another framebuffer, then sampled (dEQP-GLES3 fbo and
# texture.specification 3D / 2D-array): the frame is submitted and the sampled
# image is the one that was drawn; a feedback loop keeps the grid or the
# stacked image. Compiles to nothing under report-es2.
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_pvr_3d_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_3d_rt
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_array_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_array_rt
# A GL_RGB10_A2 renderbuffer on the PowerVR is the 10/10/10/2 surface: its
# sizes, the clear and draw handed over, the read-back round trip.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_rgb10a2_rb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_rgb10a2_rb
# A GL_RGBA32F colour attachment on the PowerVR is a 128-bit render target of
# full 32-bit floats (fix-rgba32f-render): draw, clear, read-back, blit.
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_rgba32f_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_rgba32f_rt
# Flat shading on the V3D and the GC7000UL (docs/notes/es3-flatshading.md): a
# regression guard that pins the provoking vertex (the last), the flat flags
# and the native primitive of every mode. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_flatshade_guard.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_flatshade_guard
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_flatshade_guard.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_flatshade_guard
# The V3D's 15 varying vectors and 64 vertex output components: the record's
# input count and the flag words of inputs 24..63 (v3d_job.c), drawn through
# the GL core and the real job builder. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_v3d_varyings.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_v3d_varyings
# The V3D compiler at the hardware's limits: 64 fragment inputs and their
# flag words, 69 VPM output rows, 65 inputs refused by name, on SHC_ONLINE and
# the QPU interpreter. Compiles to nothing under report-es2.
step "test    $V3D_CONFIG (tests/v3d_varyings_compile.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test v3d_varyings_compile
# Uniform blocks of the size MAX_UNIFORM_BLOCK_SIZE reports, drawn through the
# GL core and read by the V3D's compiled code (the 16384-byte cases are
# ignored until the block moves out of the default-block budget). Compiles to
# nothing under report-es2.
step "test    $V3D_CONFIG (tests/es3_ubo_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_ubo_v3d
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
# The four back ends' main 4x test files with `msaa-fbo` on (each also runs
# in the plain build above, where it pins today's one-sample behaviour).
step "test    host-test,gpu-powervr,shaderc-online,test-knobs,msaa-fbo (tests/es3_msaa_pvr.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs,msaa-fbo --test es3_msaa_pvr
step "test    $V3D_CONFIG,msaa-fbo (tests/es3_msaa_v3d.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG,msaa-fbo" --test es3_msaa_v3d
step "test    host-test,gpu-vivante,shaderc-online,msaa-fbo (tests/es3_msaa_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc
# GC7000UL 4x FBOs at the dEQP sizes (119x131, 40x40) and corner sizes,
# resolved into a guarded single-sample FBO (gc-msaa-pad's padded RS window).
# The file has only an msaa-fbo variant (without it, it compiles to nothing).
# A change of the GC's 4x FBO code (src/vivante/msaa_fbo.rs, vivante scope)
# reaches it as well; src/msaa_hw/gc.rs reaches every row.
scope v3d vivante
step "test    host-test,gpu-vivante,shaderc-online,msaa-fbo (tests/es3_msaa_gc_pad.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_pad
scope v3d
step "test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo (tests/es3_msaa_mali.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_mali
# The multisample test files that had no row of their own, one row per feature
# set (each file's header names it). es3_msaa_gl_off and es3_msaa_ds_resolve
# run both ways, as their headers say.
step "test    $V3D_CONFIG (tests/es3_msaa_{gl_blit_errors,gl_counts,gl_counts2,gl_counts8,gl_ds_formats,gl_ds_only,gl_invalidate,gl_layer,gl_mixed_size,gl_off,gl_order,gl_rbsamples,gl_readbuf,gl_restore,gl_scissor,gl_shared,gl_switch}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" \
    --test es3_msaa_gl_blit_errors --test es3_msaa_gl_counts --test es3_msaa_gl_counts2 --test es3_msaa_gl_counts8 --test es3_msaa_gl_ds_formats --test es3_msaa_gl_ds_only --test es3_msaa_gl_invalidate --test es3_msaa_gl_layer --test es3_msaa_gl_mixed_size --test es3_msaa_gl_off --test es3_msaa_gl_order --test es3_msaa_gl_rbsamples --test es3_msaa_gl_readbuf --test es3_msaa_gl_restore --test es3_msaa_gl_scissor --test es3_msaa_gl_shared --test es3_msaa_gl_switch
step "test    $V3D_CONFIG,msaa-fbo (tests/es3_msaa_{gl_off,v3d_clear,v3d_formats,v3d_invalidate,v3d_life,v3d_mrt,v3d_order,v3d_region,v3d_sizes,v3d_switch,v3d_window,ds_v3d_sizes}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG,msaa-fbo" \
    --test es3_msaa_gl_off --test es3_msaa_v3d_clear --test es3_msaa_v3d_formats --test es3_msaa_v3d_invalidate --test es3_msaa_v3d_life --test es3_msaa_v3d_mrt --test es3_msaa_v3d_order --test es3_msaa_v3d_region --test es3_msaa_v3d_sizes --test es3_msaa_v3d_switch --test es3_msaa_v3d_window --test es3_msaa_ds_v3d_sizes
step "test    host-test,gpu-powervr,shaderc-online,msaa-fbo (tests/es3_msaa_{ds_pvr_sizes,ds_resolve,pvr_clear,pvr_formats,pvr_invalidate,pvr_life,pvr_mrt,pvr_order,pvr_region,pvr_scissor,pvr_sizes,pvr_switch,pvr_window}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-powervr,shaderc-online,msaa-fbo" \
    --test es3_msaa_ds_pvr_sizes --test es3_msaa_ds_resolve --test es3_msaa_pvr_clear --test es3_msaa_pvr_formats --test es3_msaa_pvr_invalidate --test es3_msaa_pvr_life --test es3_msaa_pvr_mrt --test es3_msaa_pvr_order --test es3_msaa_pvr_region --test es3_msaa_pvr_scissor --test es3_msaa_pvr_sizes --test es3_msaa_pvr_switch --test es3_msaa_pvr_window
step "test    host-test,gpu-powervr,shaderc-online (tests/es3_msaa_ds_resolve.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-powervr,shaderc-online" \
    --test es3_msaa_ds_resolve
step "test    host-test,gpu-vivante,shaderc-online,msaa-fbo (tests/es3_msaa_{ds_gc_sizes,gc_clear,gc_formats,gc_invalidate,gc_life,gc_mrt,gc_order,gc_pad,gc_region,gc_switch,gc_window}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-vivante,shaderc-online,msaa-fbo" \
    --test es3_msaa_ds_gc_sizes --test es3_msaa_gc_clear --test es3_msaa_gc_formats --test es3_msaa_gc_invalidate --test es3_msaa_gc_life --test es3_msaa_gc_mrt --test es3_msaa_gc_order --test es3_msaa_gc_pad --test es3_msaa_gc_region --test es3_msaa_gc_switch --test es3_msaa_gc_window
step "test    host-test,gpu-vivante,shaderc-online (tests/es3_msaa_ds_gc.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-vivante,shaderc-online" \
    --test es3_msaa_ds_gc
step "test    host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo (tests/es3_msaa_{mali_formats,mali_invalidate,mali_invalidate_ds,mali_life,mali_region,mali_switch}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo" \
    --test es3_msaa_mali_formats --test es3_msaa_mali_invalidate --test es3_msaa_mali_invalidate_ds --test es3_msaa_mali_life --test es3_msaa_mali_region --test es3_msaa_mali_switch
# The multisample test files no row above names, each in the feature sets of
# its header. The suite rows build some of them too; a row of its own says
# which file failed and is what a change of the file alone reaches.
# tests/depth_resolve_pvr_{edges,rows}.rs name three sets (plain, `report-es2`
# for the separate stencil, `msaa-fbo` for the 4x layout);
# tests/pvr_msaa_ds_blit.rs runs only with `msaa-fbo`;
# tests/es3_rgb10a2_packmsaa_fallback.rs is compiled only where the RGB10_A2
# class falls back (the GC7000UL with the knobs, the V3D under `report-es2`).
scope pvr
for t in depth_resolve_pvr_edges depth_resolve_pvr_rows; do
  for pk in host-test,gpu-powervr,shaderc-online host-test,gpu-powervr,shaderc-online,report-es2 \
    host-test,gpu-powervr,shaderc-online,msaa-fbo; do
    step "test    $pk (tests/$t.rs)" \
      cargo_test --no-fail-fast --no-default-features --features "$pk" --test "$t"
  done
done
step "test    host-test,gpu-powervr,shaderc-online,msaa-fbo (tests/pvr_msaa_ds_blit.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,msaa-fbo --test pvr_msaa_ds_blit
step "test    host-test,gpu-powervr,shaderc-online (tests/pvr_invalidate_unbind_blit_msaa.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_invalidate_unbind_blit_msaa
scope vivante
step "test    host-test,gpu-vivante,shaderc-online,test-knobs (tests/es3_rgb10a2_packmsaa_fallback.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test es3_rgb10a2_packmsaa_fallback
scope v3d
for t in es3_rgb10a2_msaa_v3d es3_v3d_int_rg_msaa; do
  step "test    $V3D_CONFIG (tests/$t.rs)" \
    cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test "$t"
done
step "test    $V3D_CONFIG,report-es2 (tests/es3_rgb10a2_packmsaa_fallback.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG,report-es2" --test es3_rgb10a2_packmsaa_fallback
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
for t in es3_pvr_divisor es3_pvr_divisor_split es3_pvr_divisor_edges; do
  step "test    $PVR_DIVISOR_CONFIG (tests/$t.rs)" \
    cargo_test --no-fail-fast --no-default-features --features "$PVR_DIVISOR_CONFIG" --test "$t"
done
step "test    $PVR_DIVISOR_CONFIG (--lib pvr::backend::)" \
  cargo_test --no-fail-fast --no-default-features --features "$PVR_DIVISOR_CONFIG" --lib pvr::backend::
scope v3d
V3D_ES2_CONFIG="$V3D_CONFIG,report-es2"
step "clippy  $V3D_ES2_CONFIG" cargo clippy --no-default-features --features "$V3D_ES2_CONFIG" --all-targets
step "test    $V3D_ES2_CONFIG (--lib shaderc::online::v3d)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --lib shaderc::online::v3d
# ES 3.0 4.4.4.2 refuses separate depth and stencil images, so the two v3d
# regression pins that build them (shared_depthbuffer, zs_keys honouring
# `split`) compile only under report-es2; no other row runs them.
step "test    $V3D_ES2_CONFIG (--lib v3d::backend_tests, separate depth/stencil)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --lib \
  fbos_sharing_a_depth_renderbuffer_with_their_own_stencil a_recreated_stencil_renderbuffer_keeps_the_fbos_depth
step "test    $V3D_ES2_CONFIG (tests/v3d_sim_mesa.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_sim_mesa
step "test    $V3D_ES2_CONFIG (tests/v3d_cube_noseamless.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_cube_noseamless
step "test    $V3D_ES2_CONFIG (tests/v3d_clear.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_clear
step "test    $V3D_ES2_CONFIG (tests/es3_int_rt.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_int_rt
step "test    $V3D_ES2_CONFIG (tests/es3_tf_api.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_tf_api
step "test    $V3D_ES2_CONFIG (tests/es3_srgb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_srgb
step "test    $V3D_ES2_CONFIG (tests/es3_occlusion_gl.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_occlusion_gl
step "test    $V3D_ES2_CONFIG (tests/es3_mrt_gl.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_mrt_gl
# The ES 2.0 state next to each refusal b7c1484e moved to -ENOTSUP is
# accepted (GL_NO_ERROR, no refused draw), through the report-es2 GL core.
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_refusals.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_refusals
# 4a7b5174: gl_FragData[0] read back is held in a slot; same compile/link answers.
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_fragdata.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_fragdata
# glCopyTex* answers (0658692a) in the ES 2.0 context, every source x destination.
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_copytex.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_copytex
# The uniform answers (3cbecbb9: past 255 active uniforms, the location pool)
# in the ES 2.0 context: names, sizes, types, locations, values, errors.
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_uniforms.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_uniforms
# The ES 2.0 varying and uniform limits keep their answers (the ES 3.0 raises
# of plan #359 do not show under report-es2); the PowerVR and GC7000
# report-es2 rows run it with the rest of tests/.
step "test    $V3D_ES2_CONFIG (tests/es2_report_limits.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es2_report_limits
# The report-es2 compressed format list stays the three extension names
# (the ES 3.0 ten of plan #354 do not show under it).
step "test    $V3D_ES2_CONFIG (tests/es2_compressed_list.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es2_compressed_list
# Plan #360's ES 2.0 answers of the float colour targets (cbf-es2-test): the
# extensions and the storage refusals a report-es2 build must keep. Two of
# its tests are #[ignore]d with their reason: GL_EXT_color_buffer_half_float
# is claimed by every build today and pinned by tests/es2_report_guard.rs
# (plan #351's call, not this file's). The PowerVR's two report-es2
# configurations and the GC7000UL's online one run the file in their bulk
# test rows (CONFIGS); a GC7000UL build without the compiler and the V3D
# build (V3D_ES2_CONFIG) have no bulk row, so they run here.
scope vivante
step "test    host-test,gpu-vivante,report-es2 (tests/es3_cbf_report_es2.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,report-es2 --test es3_cbf_report_es2
scope v3d
step "test    $V3D_ES2_CONFIG (tests/es3_cbf_report_es2.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_cbf_report_es2
# The ES 2.0 answers of a report-es2 build, pinned against the specification
# (item es2-guard-redo); the PowerVR report-es2 rows run it with the rest of
# tests/. Named here for the compiler rows, which need the online compiler
# (the offline table "compiles" any source and refuses it at link time).
step "test    host-test,gpu-powervr,shaderc-online,report-es2 (tests/es2_report_guard.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test es2_report_guard
# The report-es2 program binary answers the ES 3.0 program binary
# (docs/notes/es3-program-binary.md, (f)) must keep; the file needs the
# online compiler without the table, so only this row runs it.
step "test    $V3D_ES2_CONFIG (tests/es2_program_binary_report.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es2_program_binary_report
# The ES 2.0-context guards of plan #351 (items gc-es2ctx-*, gl-es2ctx-*,
# v3d-es2ctx-more-clears): what a report-es2 client of each GPU sees after the
# GL-core, GC7000 and V3D changes made since the old whole dEQP-GLES2 trees.
# Each row names the feature set its test's header names. tests/gc_* reach the
# vivante rows, tests/v3d_* the v3d rows, tests/gl_* every row through `--test`
# (and src/gl reaches all).
scope vivante
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_fbo_complete.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_fbo_complete
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_float_sample.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_float_sample
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_texstore.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_texstore
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_msaa.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_msaa
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_fragdata.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_fragdata
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_more_clears.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_more_clears
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_more_mipmap.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_more_mipmap
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_random3.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_random3
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_rt_switch.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_rt_switch
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_sampler_slots.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_sampler_slots
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_tiled_ts.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_tiled_ts
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gl_es2ctx_buffer_rename.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gl_es2ctx_buffer_rename
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gl_es2ctx_drift_link_with.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gl_es2ctx_drift_link_with
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gl_es2ctx_drift_incomplete_fb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gl_es2ctx_drift_incomplete_fb
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gl_es2ctx_drift_uniform_names.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gl_es2ctx_drift_uniform_names
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_blend_key.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_blend_key
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_copytex.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_copytex
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_pending_clear.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_pending_clear
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_read_format.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_read_format
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gc_es2ctx_drift_uniforms.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_es2ctx_drift_uniforms
step "test    host-test,gpu-vivante,shaderc-online,report-es2 (tests/gl_es2ctx_drift_frag_location.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gl_es2ctx_drift_frag_location
step "test    host-test,gpu-vivante,report-es2 (tests/gl_es2ctx_sweep_current_attrib.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,report-es2 --test gl_es2ctx_sweep_current_attrib
step "test    host-test,gpu-vivante,report-es2 (tests/gl_es2ctx_sweep_program_hint.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,report-es2 --test gl_es2ctx_sweep_program_hint
step "test    host-test,gpu-vivante,report-es2 (tests/gl_es2ctx_sweep_texslot_mark.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-vivante,report-es2 --test gl_es2ctx_sweep_texslot_mark
scope pvr
step "test    host-test,gpu-powervr,shaderc-online,report-es2 (tests/gl_es2ctx_buffer_rename.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test gl_es2ctx_buffer_rename
step "test    host-test,gpu-powervr,shaderc-online,report-es2 (tests/gl_es2ctx_es3_only.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test gl_es2ctx_es3_only
step "test    host-test,gpu-powervr,report-es2 (tests/gl_es2ctx_sweep_current_attrib.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,report-es2 --test gl_es2ctx_sweep_current_attrib
step "test    host-test,gpu-powervr,report-es2 (tests/gl_es2ctx_sweep_program_hint.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,report-es2 --test gl_es2ctx_sweep_program_hint
step "test    host-test,gpu-powervr,report-es2 (tests/gl_es2ctx_sweep_texslot_mark.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,report-es2 --test gl_es2ctx_sweep_texslot_mark
# GL_TEXTURE_SRGB_DECODE_EXT in the core's texture and sampler state (the
# sampler overrides the texture; no back end reads it yet).
step "test    host-test,gpu-powervr,shaderc-online (tests/gl_srgb_decode_state.rs)" \
  cargo_test --no-fail-fast --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_srgb_decode_state
scope v3d
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_more_clears.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_more_clears
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_pending_clear.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_pending_clear
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_tile_pool.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_tile_pool
# The TMU base level stays 0 and max level as before for ES 2.0 textures
# (337a9453 adds texture::state_at; ES 2.0 has no GL_TEXTURE_BASE_LEVEL).
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_base_level.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_base_level
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_msaa.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_msaa
step "test    $V3D_ES2_CONFIG (tests/gl_es2ctx_buffer_rename.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test gl_es2ctx_buffer_rename
step "test    $V3D_ES2_CONFIG (tests/gl_es2ctx_drift_link_with.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test gl_es2ctx_drift_link_with
step "test    $V3D_ES2_CONFIG (tests/gl_es2ctx_drift_incomplete_fb.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test gl_es2ctx_drift_incomplete_fb
step "test    $V3D_ES2_CONFIG (tests/gl_es2ctx_drift_uniform_names.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test gl_es2ctx_drift_uniform_names
step "test    $V3D_ES2_CONFIG (tests/gl_es2ctx_drift_frag_location.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test gl_es2ctx_drift_frag_location
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_blend_key.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_blend_key
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_clear_plan.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_clear_plan
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_colormask.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_colormask
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_fbo_complete.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_fbo_complete
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_mixed_size.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_mixed_size
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_read_format.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_read_format
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_drift_uniform_words.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_drift_uniform_words
step "test    $V3D_ES2_CONFIG (tests/v3d_es2ctx_t5_mem.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test v3d_es2ctx_t5_mem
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
mali_lib_tests() {
  local out
  [ "${#MALI_TEST_SOURCES[@]}" -gt 0 ] ||
    { echo "no MALI_TEST_SOURCES: $MALI_GATE_ENV is missing or does not set it"; return 1; }
  out=$(cargo_test --libtest --no-fail-fast --no-default-features --features "$MALI_CONFIG" --lib \
    mali:: the_triangle_sample_shaders_build_on_the_mali 2>&1) ||
    { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  printf '%s\n' "$out" | tests_as_declared "${MALI_TEST_SOURCES[@]}" ||
    { echo "the Mali tests that passed are not the tests declared in MALI_TEST_SOURCES ($MALI_GATE_ENV)"; return 1; }
}
# mali_known_failures <set> <cargo_test argument>...: run cargo_test (libtest)
# and compare the tests that failed with the lines of <set> in
# MALI_KNOWN_FAILURES (tools/mali/known-failures.txt): green when they are the
# same, test for test. A failure the list does not have is red; so is a listed
# test that passed, was ignored or did not run (the list cannot go stale), a
# binary that failed with no failing test named (a crash, a build failure), and
# a list line without its issue. A test outside what the Mali does today is not
# listed: it says so itself (`cfg_attr(feature = "gpu-mali", ignore = ...)`).
# The sets `tests` and `tests-es2` judge the tests/ targets only: with
# YAKOGL_CHECK_EMPTY_TARGETS=prove a `--tests` row builds the library's own
# tests too (live_test_targets leaves the row as it is), and those are the
# `lib` row's.
mali_known_failures() {
  local set=$1 out listed got bad=0 b
  shift
  [ -r "${MALI_KNOWN_FAILURES-}" ] ||
    { echo "no MALI_KNOWN_FAILURES: $MALI_GATE_ENV is missing or does not set it"; return 1; }
  listed=$(awk -v set="$set" '
    /^[ \t]*(#|$)/ { next }
    $1 != "lib" && $1 != "tests" && $1 != "tests-es2" { print "BAD " FILENAME ":" NR ": no set " $1 ": " $0; next }
    NF != 4 || $4 !~ /^#[0-9]+$/ { print "BAD " FILENAME ":" NR ": not <set> <target> <test> #<issue>: " $0; next }
    $1 == set { print $2 " " $3 }' "$MALI_KNOWN_FAILURES") || return 1
  if printf '%s\n' "$listed" | grep -q '^BAD '; then
    printf '%s\n' "$listed" | sed -n 's/^BAD //p'
    return 1
  fi
  out=$(cargo_test --libtest "$@" 2>&1)
  # "<target> <test> <outcome>" for every test that ran; "<target> CRASHED"
  # for a binary cargo_test names as failed. cargo_test's lines are
  # "     Running <target> (<kind>)" and "  FAILED binary <target> (<kind>): ..."
  got=$(printf '%s\n' "$out" | awk -v set="$set" '
    function mine(kind) { return set == "lib" ? kind != "(test)" : kind == "(test)" }
    /^     Running / { k = $3; sub(/:$/, "", k); t = mine(k) ? $2 : ""; next }
    /^test [^ ]+ (- should panic )?\.\.\. (ok|FAILED|ignored)/ && t != "" {
      o = $0; sub(/^test [^ ]+ (- should panic )?\.\.\. /, "", o); sub(/[ ,].*/, "", o); print t " " $2 " " o }
    /^  FAILED binary / { k = $4; sub(/:$/, "", k); if (mine(k)) print $3 " CRASHED" }')
  if ! printf '%s\n' "$got" | grep -q ' ok$'; then
    echo "no test passed: the build failed, or cargo_test's lines are not read any more"
    printf '%s\n' "$out" | tail -20
    return 1
  fi
  local failed ran
  failed=$(printf '%s\n' "$got" | awk '$3 == "FAILED" { print $1 " " $2 }' | LC_ALL=C sort -u)
  ran=$(printf '%s\n' "$got" | awk 'NF == 3 { print $1 " " $2 " " $3 }')
  # a binary that failed with no failing test of its own
  for b in $(printf '%s\n' "$got" | awk '$2 == "CRASHED" { print $1 }' | LC_ALL=C sort -u); do
    printf '%s\n' "$failed" | grep -q "^$b " ||
      { echo "binary $b failed with no failing test named (see its log above)"; bad=1; }
  done
  local new stale l
  new=$(LC_ALL=C comm -23 <(printf '%s\n' "$failed" | grep .) <(printf '%s\n' "$listed" | grep . | LC_ALL=C sort -u))
  stale=$(LC_ALL=C comm -13 <(printf '%s\n' "$failed" | grep .) <(printf '%s\n' "$listed" | grep . | LC_ALL=C sort -u))
  if [ -n "$new" ]; then
    printf '%s\n' "$new" | sed 's/^/failed, not in the list: /'
    bad=1
  fi
  if [ -n "$stale" ]; then
    while IFS= read -r l; do
      echo "listed, $(printf '%s\n' "$ran" | awk -v k="$l" '$1 " " $2 == k { o = $3 } END { print (o == "" ? "did not run" : o == "ok" ? "passed" : o) }'): $l ($MALI_KNOWN_FAILURES)"
    done <<< "$stale"
    bad=1
  fi
  [ "$bad" -eq 0 ] || { printf '%s\n' "$out" | grep -E '^test result: F|panicked|^cargo_test:|^  FAILED binary' | head -40; return 1; }
  printf '%s\n' "$got" | awk -v n="$(printf '%s\n' "$listed" | grep -c .)" '
    $3 == "ok" { p++ } $3 == "FAILED" { f++ } $3 == "ignored" { i++ } { b[$1] = 1 }
    END { for (k in b) nb++; print p + 0 " passed, " f + 0 " failed (the " n " listed), " i + 0 " ignored, in " nb + 0 " binaries" }'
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
# files that the Mali builds run on it too (issue #11376). The rows below
# that name files stay: they say what each group pins, and their binaries
# are these rows' (built once). A file that needs one more feature
# (`msaa-fbo`) is not reached here and keeps its own row. The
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
# ES 3.0 multisample renderbuffers on the Mali: the pins of today's one-sample
# behaviour and the ignored tests of the 4x result (not run).
step "test    $MALI_CONFIG (tests/es3_msaa_mali.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" --test es3_msaa_mali
# The GL-on-mock pins of the NanoPC-T6 dEQP-GLES2 fixes: each draws through the
# GL core on the Mali mock (feature sets are those of each file's header).
# mali_zs_sharing and the second mali_vcube_magswitch run need `report-es2`:
# without it their ES 2.0 cases are compiled out.
step "test    $MALI_CONFIG (tests/mali_{blend_states,draw_oom,fragment_random,cube_samplers,rgb565_stencil,cube_complete,attr_gap,attr_active,vcube_magswitch}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_blend_states --test mali_draw_oom --test mali_fragment_random \
    --test mali_cube_samplers --test mali_rgb565_stencil --test mali_cube_complete \
    --test mali_attr_gap --test mali_attr_active --test mali_vcube_magswitch
# Plan #377's dEQP-GLES2 compile-refusal families, and plan #402's vsconst and
# mixprec3: each tests/mali_deqp_<family>.rs compiles the shader pairs of its
# Mesa 26.2.1 references
# (tools/mali/testdata/deqp_<family>_*) and byte-compares the program with their
# expect.json through tests/mali_ref; a reference the compiler still refuses is
# #[ignore]d and one test of the file pins its exact refusal text. The files
# therefore run as-is, not through tests_as_declared (which wants no ignored
# test); tests/mali_ref_selftest.rs is that shared module's own test.
step "test    $MALI_CONFIG (tests/mali_deqp_{intval,varylink,constop,unitype,uniarray,mixprec,colourpair,loops,misc,vsconst,mixprec3}.rs, mali_deqp_{vsunif,vsloop,fsunif,vsuniarr,fsint,fsint2,vsloop2,fsunif2,varyload,vsmix}.rs, mali_ref_selftest.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_intval --test mali_deqp_varylink --test mali_deqp_constop \
    --test mali_deqp_unitype --test mali_deqp_uniarray --test mali_deqp_mixprec \
    --test mali_deqp_colourpair --test mali_deqp_loops --test mali_deqp_misc \
    --test mali_deqp_vsconst --test mali_deqp_mixprec3 \
    --test mali_deqp_vsunif --test mali_deqp_vsloop --test mali_deqp_fsunif \
    --test mali_deqp_vsuniarr --test mali_deqp_fsint --test mali_deqp_fsint2 \
    --test mali_deqp_vsloop2 --test mali_deqp_fsunif2 --test mali_deqp_varyload \
    --test mali_deqp_vsmix \
    --test mali_ref_selftest
# The other mali_deqp_* files, byte-compare pins of the later families and
# defect fixes (plans #377 onward), run as-is like the step above, in three parts
# so each line stays readable: with the step above, every tests/mali_deqp_*.rs.
step "test    $MALI_CONFIG (tests/mali_deqp_{arith,audit,boolpix,cfold2,constprod,constrnd,ctrlflow,defects,fclane,fclane2,fmaloc,fsint,fsint2,fsunif,fsunif2,fsunif3,fsunif4,gaps,idxloc,intrnd,intval3,intval4,intval5,irindex,irindex2,irindex3,irindex4,missing}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_arith --test mali_deqp_audit --test mali_deqp_boolpix \
    --test mali_deqp_cfold2 --test mali_deqp_constprod --test mali_deqp_constrnd \
    --test mali_deqp_ctrlflow --test mali_deqp_defects --test mali_deqp_fclane \
    --test mali_deqp_fclane2 --test mali_deqp_fmaloc --test mali_deqp_fsint \
    --test mali_deqp_fsint2 --test mali_deqp_fsunif --test mali_deqp_fsunif2 \
    --test mali_deqp_fsunif3 --test mali_deqp_fsunif4 --test mali_deqp_gaps \
    --test mali_deqp_idxloc \
    --test mali_deqp_intrnd --test mali_deqp_intval3 --test mali_deqp_intval4 \
    --test mali_deqp_intval5 --test mali_deqp_irindex --test mali_deqp_irindex2 \
    --test mali_deqp_irindex3 --test mali_deqp_irindex4 --test mali_deqp_missing
step "test    $MALI_CONFIG (tests/mali_deqp_{loops2,loops3,loops4,misc2,misc3,mixcol,mixprec2,mixprec3,mixprec4,negzero,nonfin,opform,posvary,structmember,texmisc,unif2,unifmp,varylink2,varyload,vs16ref,vsconst,vsloop,vsloop2,vsloop3,vsmix,vsuarr,vsuniarr,vsuniarr2,vsunif}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_loops2 --test mali_deqp_loops3 --test mali_deqp_loops4 \
    --test mali_deqp_misc2 --test mali_deqp_misc3 --test mali_deqp_mixcol \
    --test mali_deqp_mixprec2 --test mali_deqp_mixprec3 --test mali_deqp_mixprec4 \
    --test mali_deqp_negzero --test mali_deqp_nonfin --test mali_deqp_opform --test mali_deqp_posvary --test mali_deqp_structmember \
    --test mali_deqp_texmisc --test mali_deqp_unif2 --test mali_deqp_unifmp \
    --test mali_deqp_varylink2 --test mali_deqp_varyload --test mali_deqp_vs16ref \
    --test mali_deqp_vsconst --test mali_deqp_vsloop --test mali_deqp_vsloop2 \
    --test mali_deqp_vsloop3 \
    --test mali_deqp_vsmix --test mali_deqp_vsuarr --test mali_deqp_vsuniarr \
    --test mali_deqp_vsuniarr2 --test mali_deqp_vsunif
# The third part (plan #377's check rows): the residue and later family pins
# the two steps above do not list, same feature set and form. Then the glmark2
# compile corpus (tests/mali_glmark2_corpus.rs, its verdicts fixture
# tests/fixtures/mali_glmark2_verdicts.txt) with the feature set of its header.
step "test    $MALI_CONFIG (tests/mali_deqp_{arithres,cfdead,constres,ctrlres,fclres,fmares,fsintres,fsunif4,fsunif5,highpfs,irdef,irindex4,kfold,mixprec5,mixres,newtext,posvaryres,t3gap,t4gap,texcoord,texmiscres,varydup,varyload2,varyres,vsconst2,vscprod,vsloop3,vsloop4,vsuniarr3,vsunif3}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_arithres --test mali_deqp_cfdead --test mali_deqp_constres \
    --test mali_deqp_ctrlres --test mali_deqp_fclres --test mali_deqp_fmares \
    --test mali_deqp_fsintres --test mali_deqp_fsunif4 --test mali_deqp_fsunif5 \
    --test mali_deqp_highpfs \
    --test mali_deqp_irdef --test mali_deqp_irindex4 --test mali_deqp_kfold \
    --test mali_deqp_mixprec5 --test mali_deqp_mixres --test mali_deqp_newtext \
    --test mali_deqp_posvaryres --test mali_deqp_t3gap --test mali_deqp_t4gap \
    --test mali_deqp_texcoord --test mali_deqp_texmiscres --test mali_deqp_varydup \
    --test mali_deqp_varyres --test mali_deqp_vsconst2 --test mali_deqp_vscprod \
    --test mali_deqp_varyload2 --test mali_deqp_vsloop3 --test mali_deqp_vsloop4 \
    --test mali_deqp_vsuniarr3 --test mali_deqp_vsunif3
# The fourth part (plan #377's check-rows-now): the family pins that came
# after the three steps above, same feature set (each file's header) and form.
# With it every tests/mali_deqp_*.rs has a row.
step "test    $MALI_CONFIG (tests/mali_deqp_{algrewrite,ar4dyn,constfdot,fcf2c,fcr4,fr6u,fsunires,intvalvs,irx,tc5,uniarr_dyn,vlx}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_algrewrite --test mali_deqp_ar4dyn --test mali_deqp_constfdot \
    --test mali_deqp_fcf2c --test mali_deqp_fcr4 --test mali_deqp_fr6u \
    --test mali_deqp_fsunires --test mali_deqp_intvalvs --test mali_deqp_irx \
    --test mali_deqp_tc5 --test mali_deqp_uniarr_dyn --test mali_deqp_vlx
# The fifth part (plan #387's checksh-mali-row): the residue and train pins
# added after the fourth part, same feature set (each file's header) and form;
# tools/mali/run-deqp-tests.sh --list names the same files. With it every
# tests/mali_deqp_*.rs has a row again.
step "test    $MALI_CONFIG (tests/mali_deqp_{fmares2,fsarx,fsint3,fsopform,fsunif6,fsunif7,intval_uniapi,irvalues,loopvs,mixprec6,mpunif,precmix,vrinflow,vsconst3}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_fmares2 --test mali_deqp_fsarx --test mali_deqp_fsint3 \
    --test mali_deqp_fsopform --test mali_deqp_fsunif6 --test mali_deqp_fsunif7 \
    --test mali_deqp_intval_uniapi --test mali_deqp_irvalues --test mali_deqp_loopvs \
    --test mali_deqp_mixprec6 --test mali_deqp_mpunif --test mali_deqp_precmix \
    --test mali_deqp_vrinflow --test mali_deqp_vsconst3
step "test    $MALI_CONFIG (tests/mali_glmark2_corpus.rs)" \
  cargo_test --no-default-features --features "$MALI_CONFIG" --test mali_glmark2_corpus
# The corpus differential (tools/mali/corpus_diff.py, issue #11252): our side,
# tests/mali_corpus_diff.rs, checks itself on committed references; then the
# tool's self-test without Mesa or the CTS: the pairing of single shaders and
# their partners, the dEQP and glmark2 inputs, the verdicts and the summary,
# and the tool as a command on four committed programs (it runs the Rust test
# on them); 9 planned tests.
mali_corpus_diff_selftest() {
  local out
  out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_corpus_diff.py 2>&1) ||
    { printf '%s\n' "$out" | tail -30; return 1; }
  printf '%s\n' "$out" | tail -4
  printf '%s\n' "$out" | grep -q '^Ran 9 tests in ' || { echo "corpus_diff: not the 9 planned tests"; return 1; }
}
step "test    $MALI_CONFIG (tests/mali_corpus_diff.rs)" \
  cargo_test --no-default-features --features "$MALI_CONFIG" --test mali_corpus_diff
step "run     mali corpus_diff self-test (four committed programs, no Mesa)" mali_corpus_diff_selftest
# Plan #367's glmark2 compile pins: each file compiles reductions of glmark2's
# shader shapes (Mesa 26.2.1 references where the record has one) and pins the
# program or the refusal. Feature sets are those of each file's header.
step "test    $MALI_CONFIG (tests/mali_{arith_const,fs_arith,fau_page,tex_swizzle}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_arith_const --test mali_fs_arith --test mali_fau_page --test mali_tex_swizzle
step "test    $MALI_CONFIG,report-es2 (tests/mali_zs_sharing.rs, mali_vcube_magswitch.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG,report-es2" \
    --test mali_zs_sharing --test mali_vcube_magswitch
# Plan #373's later GL-on-mock pins (check-rows2): the plain build, then the
# `report-es2` build the board's dEQP-GLES2 library is. mali_api_stub keeps its
# #[ignore]s (the cargo test row passes them as ignored, not run).
step "test    $MALI_CONFIG (tests/mali_{vcube_lod,draw_inval,draw_inval_rest,api_stub,blend_words,fragment_random_cases,zs_fidelity,recreate_colour,rebind_stencil_gl}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_vcube_lod --test mali_draw_inval --test mali_draw_inval_rest \
    --test mali_api_stub --test mali_blend_words --test mali_fragment_random_cases \
    --test mali_zs_fidelity --test mali_recreate_colour --test mali_rebind_stencil_gl
step "test    $MALI_CONFIG,report-es2 (tests/mali_{zs_words,blend_words_es2,blend_states_es2,cube_samplers_es2,fragment_random_es2,draw_oom_es2,rgb565_stencil_es2,draw_inval_es2}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG,report-es2" \
    --test mali_zs_words --test mali_blend_words_es2 --test mali_blend_states_es2 \
    --test mali_cube_samplers_es2 --test mali_fragment_random_es2 --test mali_draw_oom_es2 \
    --test mali_rgb565_stencil_es2 --test mali_draw_inval_es2
# Plan #367's GL-level blended-draw pin (glmark2-style alpha and additive blend).
step "test    $MALI_CONFIG (tests/mali_glmark2_blend_draw.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_glmark2_blend_draw
# Plan #395's coverage rows (gate-coverage-audit, cov-run-mali, cov-run-other):
# the Mali test files that no row above named. Their crate-level cfg needs
# `gpu-mali`, which no whole-suite row builds, so they ran nowhere. Feature
# sets are those of each file's header. First the compiler pins (a shader
# pair compiled, the program or the refusal pinned), then the mali_deqp_*
# files the three steps above do not name (they run as-is, like those), the
# GL-on-mock pins, the glmark2 scene pins through the GL core, and the ES 3.0
# depth/stencil blit and depth image pins. They are CI's rows, not part of
# the --local set (`local` is not repeated). Not here, because the row would
# be red or prove nothing at f1e5a2b06: mali_locals (its row is below now)
# and mali_deqp_{newtext,texmiscres,vsconst2} (refusals_pinned fails, the pin
# is older than the compiler), mali_glmark2_program_switch (its build warns, and
# a test row fails on a warning) and mali_glmark2_corpus (it skips without the
# generated corpus; the glmark2 corpus row is its place).
scope mali
step "test    $MALI_CONFIG (tests/mali_{bool_and,const_fold,const_rcp16,effect2d_tex,fragcoord16,fs_operand,fs_refract,ideas,int_loops,int_value_ideas,link_varying_offsets,mploop,nonfinite_const,tex_dependent,tex_multi,tex_vertex,texcoord2,texcoord_425b,texcoord_lane,varying_load,vs_arith,vs_cube_edge,vs_fma,vs_tex2d_cube}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_bool_and --test mali_const_fold --test mali_const_rcp16 \
    --test mali_effect2d_tex --test mali_fragcoord16 --test mali_fs_operand \
    --test mali_fs_refract --test mali_ideas --test mali_int_loops \
    --test mali_int_value_ideas --test mali_link_varying_offsets --test mali_mploop \
    --test mali_nonfinite_const --test mali_tex_dependent --test mali_tex_multi \
    --test mali_tex_vertex --test mali_texcoord2 --test mali_texcoord_425b \
    --test mali_texcoord_lane --test mali_varying_load --test mali_vs_arith \
    --test mali_vs_cube_edge --test mali_vs_fma --test mali_vs_tex2d_cube
step "test    $MALI_CONFIG (tests/mali_deqp_{arithres,cfdead,constres,ctrlres,fclres,fmares,fsintres,fsunif4,fsunif5,highpfs,irdef,irindex4,kfold,mixprec5,mixres,posvaryres,t3gap,t4gap,texcoord,varydup,varyload2,varyres,vscprod,vsloop3,vsloop4,vsuniarr3,vsunif3}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_deqp_arithres --test mali_deqp_cfdead --test mali_deqp_constres \
    --test mali_deqp_ctrlres --test mali_deqp_fclres --test mali_deqp_fmares \
    --test mali_deqp_fsintres --test mali_deqp_fsunif4 --test mali_deqp_fsunif5 \
    --test mali_deqp_highpfs \
    --test mali_deqp_irdef --test mali_deqp_irindex4 --test mali_deqp_kfold \
    --test mali_deqp_mixprec5 --test mali_deqp_mixres --test mali_deqp_posvaryres \
    --test mali_deqp_t3gap --test mali_deqp_t4gap --test mali_deqp_texcoord \
    --test mali_deqp_varydup --test mali_deqp_varyres --test mali_deqp_vscprod \
    --test mali_deqp_varyload2 --test mali_deqp_vsloop3 --test mali_deqp_vsloop4 \
    --test mali_deqp_vsuniarr3 --test mali_deqp_vsunif3
step "test    $MALI_CONFIG (tests/mali_{3d_levels,attr_inactive_loc,attr_records_gl,bool_uniform,depth_in_place,depth_texture,depthonly_gl,depthtex_gl,npot_mip_gl,shadow_pass,vs_cube_edge_gl,vs_tex2d_cube_gl,vsmin_compile}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_3d_levels --test mali_attr_inactive_loc --test mali_attr_records_gl \
    --test mali_bool_uniform --test mali_depth_in_place --test mali_depth_texture \
    --test mali_depthonly_gl --test mali_depthtex_gl --test mali_npot_mip_gl \
    --test mali_shadow_pass --test mali_vs_cube_edge_gl --test mali_vs_tex2d_cube_gl \
    --test mali_vsmin_compile
step "test    $MALI_CONFIG (tests/mali_glmark2_{attribs,buffer_draw,bump_draw,cfl_draw,clear_draw,client_arrays,depth_cull,effect2d_kernel,fbo_depth_rb,index_draw,many_draws,pingpong_blur,pot_mipmap,readpixels,refused_program,rtt_draw,scene_churn,scene_draw,shading_draw,startup_queries,tex_upload,texture_filters,two_unit_draw,uniforms,vertex_texture}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_glmark2_attribs --test mali_glmark2_buffer_draw --test mali_glmark2_bump_draw \
    --test mali_glmark2_cfl_draw --test mali_glmark2_clear_draw --test mali_glmark2_client_arrays \
    --test mali_glmark2_depth_cull --test mali_glmark2_effect2d_kernel --test mali_glmark2_fbo_depth_rb \
    --test mali_glmark2_index_draw --test mali_glmark2_many_draws --test mali_glmark2_pingpong_blur \
    --test mali_glmark2_pot_mipmap --test mali_glmark2_readpixels --test mali_glmark2_refused_program \
    --test mali_glmark2_rtt_draw --test mali_glmark2_scene_churn --test mali_glmark2_scene_draw \
    --test mali_glmark2_shading_draw --test mali_glmark2_startup_queries --test mali_glmark2_tex_upload \
    --test mali_glmark2_texture_filters --test mali_glmark2_two_unit_draw --test mali_glmark2_uniforms \
    --test mali_glmark2_vertex_texture
step "test    $MALI_CONFIG (tests/mali_glmark2_{desktop_draw,ideas_draw,jellyfish_draw,pulsar_draw,terrain_draw}.rs, tests/mali_sweep_shrink.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_glmark2_desktop_draw --test mali_glmark2_ideas_draw --test mali_glmark2_jellyfish_draw \
    --test mali_glmark2_pulsar_draw --test mali_glmark2_terrain_draw --test mali_sweep_shrink
step "test    $MALI_CONFIG (tests/es3_{blit_ds_mali,blit_ds_layers_mali,blit_ds_window_mali,depth_image_switch_mali}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test es3_blit_ds_mali --test es3_blit_ds_layers_mali --test es3_blit_ds_window_mali \
    --test es3_depth_image_switch_mali
# The six of them whose header names a second run with `report-es2` (it
# changes which cases they compile and what they pin), and the five
# multisample files whose crate-level cfg needs `msaa-fbo`
# (tests/es3_msaa_mali.rs, above, does not: it runs in the plain build).
step "test    $MALI_CONFIG,report-es2 (tests/mali_{depth_in_place,depth_texture,shadow_pass,glmark2_startup_queries,vs_cube_edge_gl,vs_tex2d_cube_gl}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG,report-es2" \
    --test mali_depth_in_place --test mali_depth_texture --test mali_shadow_pass \
    --test mali_glmark2_startup_queries --test mali_vs_cube_edge_gl --test mali_vs_tex2d_cube_gl
step "test    $MALI_CONFIG,msaa-fbo (tests/es3_msaa_mali_{clear,order,sizes,window,zs}.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG,msaa-fbo" \
    --test es3_msaa_mali_clear --test es3_msaa_mali_order --test es3_msaa_mali_sizes --test es3_msaa_mali_window --test es3_msaa_mali_zs
# tests/mali_glmark2_program_switch.rs, left out above for its unused-import
# warning (a test row fails on a warning); the import is gone now.
step "test    $MALI_CONFIG (tests/mali_glmark2_program_switch.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_glmark2_program_switch
# Plan #367's glmark2 pins that no row above named: the compiler pins of the
# glmark2 shader shapes (mali_locals among them; its refusal pin passes again),
# the constant fold of built-ins, the sweep-shrink regression, and the GL-level
# scene draws of desktop, ideas, jellyfish, pulsar and terrain. Feature set of
# each file's header (the scene draws are compiled out under report-es2).
step "test    $MALI_CONFIG (tests/mali_{487d,77c5,constprod_left,fea0,fragcolor_lane,libm_fold,locals,loop_fp16,npot_mip,sweep_shrink,terrain_fs,varying_branch,vec_div}.rs, mali_glmark2_{desktop,ideas,jellyfish,pulsar,terrain}_draw.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$MALI_CONFIG" \
    --test mali_487d --test mali_77c5 --test mali_constprod_left --test mali_fea0 \
    --test mali_fragcolor_lane --test mali_libm_fold --test mali_locals \
    --test mali_loop_fp16 --test mali_npot_mip --test mali_sweep_shrink \
    --test mali_terrain_fs --test mali_varying_branch --test mali_vec_div \
    --test mali_glmark2_desktop_draw --test mali_glmark2_ideas_draw \
    --test mali_glmark2_jellyfish_draw --test mali_glmark2_pulsar_draw \
    --test mali_glmark2_terrain_draw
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

# The FFI pins of src/v3d/ffi.rs, asserted against the real headers, and the
# job builder the image links, both with the host C compiler: a header that
# moved, or a warning in the builder, fails here rather than in an image.
# Their byte-for-byte checks against Mesa (tools/v3d/cl_golden.c,
# job_check.c) and the textures' (tex_check) run below against the Mesa
# sources vendored in third_party/mesa-26.2.1 (built by tools/v3d/mesa_ref.sh);
# MESA_V3D_TREE optionally names a built Mesa tree to compare against instead.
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
  scope v3d
  step "cc      v3d FFI layout pins" cc -std=c11 -fsyntax-only -Wall -Wextra -Werror \
    "${v3d_inc[@]}" src/v3d/ffi_layout_check.c
  step "cc      v3d job builder" cc -std=c11 -fsyntax-only -Wall -Wextra -Werror \
    "${v3d_inc[@]}" driver/src/v3d/v3d_job.c
  step "cc      v3d textures" cc -std=c11 -fsyntax-only -Wall -Wextra -Werror \
    "${v3d_inc[@]}" driver/src/v3d/v3d_tex.c
  # The CPU reference the LINEAR board test compares with (dEQP's filters,
  # tools/v3d/tex_filter_ref.h): hand-computed pixels and the test's controls.
  # No Mesa needed. The row requires its "run (planned N), 0 failed" line.
  v3d_filter_ref_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Itools/v3d tools/v3d/tex_filter_ref_check.c \
      -o build/v3d-check/tex_filter_ref_check || return 1
    out=$(build/v3d-check/tex_filter_ref_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^tex_filter_ref_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "tex_filter_ref_check exited 0 without its result line"
      return 1
    }
  }
  step "run     v3d tex_filter_ref_check (dEQP's filters, the LINEAR plan)" v3d_filter_ref_check
  # The board harness that times v3d_tex_store_level (tools/v3d/tex_tiling_bench.h):
  # every size runs and every tiled texel is checked; its refusals; its check
  # can fail. The host's timings are printed but judge nothing.
  v3d_tiling_bench_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror "${v3d_inc[@]}" -Itools/v3d \
      tools/v3d/tex_tiling_bench_check.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      -lm -o build/v3d-check/tex_tiling_bench_check || return 1
    out=$(build/v3d-check/tex_tiling_bench_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^tex_tiling_bench_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "tex_tiling_bench_check exited 0 without its result line"
      return 1
    }
  }
  step "run     v3d tex_tiling_bench_check (the tiling-time harness)" v3d_tiling_bench_check
  # The TFU probe of gl_test case 140 (tools/v3d/tfu_case.h): its sizes
  # reach every tiling, every packed field against its source, one job as
  # Mesa's literals, the refusals, and a compare that can fail.
  v3d_tfu_case_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror "${v3d_inc[@]}" -Itools/v3d \
      tools/v3d/tfu_case_check.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      -lm -o build/v3d-check/tfu_case_check || return 1
    out=$(build/v3d-check/tfu_case_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^tfu_case_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "tfu_case_check exited 0 without its result line"
      return 1
    }
  }
  step "run     v3d tfu_case_check (the TFU probe, case 140)" v3d_tfu_case_check
  # The PowerVR VDM state emitters and the PPP state block
  # (driver/src/pvr_vdm_ppp_gen.c): every field (sizes, enums, indices, clip
  # tiles, address alignment) at its bound is accepted and one past it
  # refused, by name, with nothing written; the vertex PDS
  # program's temps give VDM_STATE5.vs_pds_temp_size 1
  # (tools/pvr/vdm_field_check.c). No Mesa needed.
  # driver/compat/pvr_mesa.h: Mesa's PDS generators and csbgen packers, which
  # the generators call (driver/compat/pvr_mesa.cmake lists the same).
  pvr_mesa_inc=(-Idriver/compat -Idriver/src/pvr/generated -Ithird_party/mesa-26.2.1/include
    -Ithird_party/mesa-26.2.1/src -Ithird_party/mesa-26.2.1/src/imagination
    -Ithird_party/mesa-26.2.1/src/imagination/include -Ithird_party/mesa-26.2.1/src/imagination/common
    -Ithird_party/mesa-26.2.1/src/imagination/vulkan -Ithird_party/mesa-26.2.1/src/imagination/vulkan/pds
    -Ithird_party/mesa-26.2.1/src/imagination/vulkan/pds/pvr_pds_programs)
  pvr_vdm_field_check() {
    local out
    mkdir -p build/pvr-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Idriver/src "${pvr_mesa_inc[@]}" \
      tools/pvr/vdm_field_check.c driver/src/pvr_vdm_ppp_gen.c \
      driver/src/pvr_pds_render_gen.c driver/compat/pvr_mesa_pds.c \
      -o build/pvr-check/vdm_field_check || return 1
    out=$(build/pvr-check/vdm_field_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^vdm_field_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "vdm_field_check exited 0 without its result line"
      return 1
    }
  }
  scope pvr
  step "run     pvr vdm_field_check (VDM/PPP fields refuse, never mask)" pvr_vdm_field_check
  # The render register words the C side packs with Mesa's csbgen
  # (driver/src/pvr_render_regs.c) against the literals the driver carried
  # before (tools/pvr/render_regs_check.c). The row requires its line.
  pvr_render_regs_check() {
    local out
    mkdir -p build/pvr-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Idriver/src "${pvr_mesa_inc[@]}" \
      tools/pvr/render_regs_check.c driver/src/pvr_render_regs.c driver/compat/pvr_mesa_pds.c \
      -o build/pvr-check/render_regs_check || return 1
    out=$(build/pvr-check/render_regs_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^render_regs_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "render_regs_check exited 0 without its result line"
      return 1
    }
  }
  step "run     pvr render_regs_check (csbgen register words = the former literals)" pvr_render_regs_check
  # Every firmware-interface number the PowerVR driver uses (sizes, offsets,
  # command numbers, flags, registers, MMU bits, heaps, the MH tags, the boot
  # alignment-check table), pinned to the board's value and proved against
  # the vendored TI/Img DDK 25.2 headers with the AM62P build configuration
  # (driver/tools/offsetof/ddk_abi_pins.h, one _Static_assert each, through
  # the driver's own include, driver/compat/pvr_ddk.h). The board's build
  # asserts the same list (driver/compat/pvr_ddk_check.c). No DDK checkout
  # needed: third_party/ holds it.
  pvr_ddk_abi_check() {
    local out
    mkdir -p build/pvr-check || return 1
    # shellcheck disable=SC2046  # the flags are one word each
    cc -std=gnu11 -Wall -Wextra -Werror $(driver/tools/offsetof/ddk-cflags.sh) \
      driver/tools/offsetof/ddk_abi_check.c -o build/pvr-check/ddk_abi_check || return 1
    out=$(build/pvr-check/ddk_abi_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^ddk_abi_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "ddk_abi_check exited 0 without its result line"
      return 1
    }
  }
  step "run     pvr ddk_abi_check (FWIF numbers = the vendored DDK 25.2 headers)" pvr_ddk_abi_check
  # driver/src/v3d/v3d_hw.c against the register model (tools/v3d/hw_mock_test.c):
  # the power, MMU, job, overflow, reset and TFU sequences in their Linux order.
  # It was never a gate row before the TFU was added to it.
  v3d_hw_mock_test() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -Wall -Wextra -Werror -Itools/v3d/hostshim -Idriver/src/v3d \
      tools/v3d/hw_mock_test.c driver/src/v3d/v3d_hw.c \
      -o build/v3d-check/hw_mock_test || return 1
    out=$(build/v3d-check/hw_mock_test) || { printf '%s\n' "$out" | grep -v '^  ' | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^hw_mock_test: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "hw_mock_test exited 0 without its result line"
      return 1
    }
  }
  scope v3d
  step "run     v3d hw_mock_test (v3d_hw.c against the register model)" v3d_hw_mock_test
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
  # Tile at upload: the copy made from the caller's rows (v3d_tex_store_box at
  # the unpack stride) and the copy made at a draw from the GL core's storage
  # (v3d_tex_store_level at tex_pitch) must be the same bytes, for every
  # unpack state (tools/v3d/tex_upload_check.c). No Mesa needed. The row
  # requires its "run (planned N), 0 failed" line.
  v3d_upload_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror "${v3d_inc[@]}" \
      tools/v3d/tex_upload_check.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      -lm -o build/v3d-check/tex_upload_check || return 1
    out=$(build/v3d-check/tex_upload_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^tex_upload_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "tex_upload_check exited 0 without its result line"
      return 1
    }
  }
  scope v3d
  step "run     v3d tex_upload_check (eager copy = lazy copy)" v3d_upload_check
  # The V3D OSAL's rule for giving freed GPU memory back
  # (src/osal/v3d_frees.h, which zephyr_v3d.c uses and no host build
  # reaches): tools/v3d/osal_frees_check.c. The row requires its line.
  v3d_frees_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Isrc/osal tools/v3d/osal_frees_check.c \
      -o build/v3d-check/osal_frees_check || return 1
    out=$(build/v3d-check/osal_frees_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^osal_frees_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "osal_frees_check exited 0 without its result line"
      return 1
    }
  }
  step "run     v3d osal_frees_check (frees back at once with no job open)" v3d_frees_check
  # The V3D OSAL's carve-out allocator (src/osal/v3d_granules.h, which
  # zephyr_v3d.c uses and no host build reaches): tools/v3d/osal_granules_check.c
  # (first fit and last fit against one-granule-at-a-time models, and the
  # STRESS1D replay, tools/v3d/stress1d_replay.h). The row requires its line.
  v3d_granules_check() {
    local out
    mkdir -p build/v3d-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Isrc/osal tools/v3d/osal_granules_check.c \
      -o build/v3d-check/osal_granules_check || return 1
    out=$(build/v3d-check/osal_granules_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^osal_granules_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "osal_granules_check exited 0 without its result line"
      return 1
    }
  }
  step "run     v3d osal_granules_check (the carve-out's first fit, small blocks from the top, the STRESS1D replay)" v3d_granules_check
  # The pending-free queue every deferring OSAL shares (src/osal/pending_frees.h:
  # zephyr.c and zephyr_gc.c / zephyr_v3d.c through
  # gc_frees.h / v3d_frees.h): tools/osal/pending_frees_check.c. A full queue
  # waits for its oldest fence, a failed wait refuses and counts, never a
  # silent leak (a code review finding). The row requires its line.
  osal_pending_frees_check() {
    local out
    mkdir -p build/osal-check || return 1
    cc -std=gnu11 -O1 -Wall -Wextra -Werror -Isrc/osal tools/osal/pending_frees_check.c \
      -o build/osal-check/pending_frees_check || return 1
    out=$(build/osal-check/pending_frees_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^pending_frees_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "pending_frees_check exited 0 without its result line"
      return 1
    }
  }
  scope osal
  step "run     osal pending_frees_check (a full queue waits, never leaks silently)" osal_pending_frees_check
  # The GC7000 Zephyr OSAL's rule for the same (src/osal/gc_frees.h, which
  # zephyr_gc.c uses and no host build reaches): tools/gc/osal_frees_check.c.
  gc_frees_check() {
    local out
    mkdir -p build/gc-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Isrc/osal tools/gc/osal_frees_check.c \
      -o build/gc-check/osal_frees_check || return 1
    out=$(build/gc-check/osal_frees_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^osal_frees_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "gc osal_frees_check exited 0 without its result line"
      return 1
    }
  }
  scope vivante
  step "run     gc7000 osal_frees_check (frees back at once with no frame open)" gc_frees_check
  # GPU-neutral OSAL checks (tools/osal/): each program is built from its own
  # .c plus the cc arguments given, and the row requires its
  # "<name>: N checks run (planned N), 0 failed" line.
  # osal_host_check <name> [extra cc arguments]
  osal_host_check() {
    local name=$1 out
    shift
    mkdir -p build/osal-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror -Iinclude -Isrc/osal "$@" "tools/osal/$name.c" \
      -o "build/osal-check/$name" || return 1
    out=$("build/osal-check/$name") || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE "^$name: ([0-9]+) checks run \\(planned \\1\\), 0 failed\$" || {
      echo "$name exited 0 without its result line"
      return 1
    }
  }
  # The one gpu_write / gpu_read argument check all seven OSALs make
  # (src/osal/osal_bounds.h): off + n wrapping, the edges, NULL buffers.
  scope osal
  # And the carve-out range test that lets zephyr_gc.c skip data-cache
  # maintenance on the non-cacheable GPU memory (src/osal/gc_cache_range.h).
  osal_range_checks() {
    osal_host_check osal_bounds_check && osal_host_check gc_cache_range_check
  }
  step "run     osal_bounds_check + gc_cache_range_check (wrapped ranges refused; cache skipped only inside the carve-out)" \
    osal_range_checks
  # The line buffer of the Zephyr OSALs' log() (src/osal/osal_log.h): a line
  # of OSAL_LOG_LINE_MAX - 1 bytes, glog!'s longest, comes out whole.
  step "run     osal_log_check (a 255-byte log line survives the Zephyr OSAL buffer)" \
    osal_host_check osal_log_check
  # The bare-metal OSAL fails closed (src/osal/baremetal.c, linked unchanged;
  # no board build compiles it on this host): init refuses a missing or
  # incomplete board registration and touches no address.
  step "run     baremetal_config_check (init refuses without a complete board)" \
    osal_host_check baremetal_config_check -DYAKOGL_OSAL_BAREMETAL src/osal/baremetal.c
  # The Linux host OSAL's fake device-VA allocator (src/osal/linux_heap.h,
  # which src/osal/linux.c uses and no cargo test reaches -- the Rust host
  # tests run against src/testutil.rs's mock OSAL; linux.c itself is linked
  # by tools/hostharness and a `cmake -DYAKOGL_OSAL=linux` build, neither run
  # by this gate): tools/osal/linux_heap_check.c (a finite range, exhaustion,
  # reuse, coalescing incl. into the bump, and a random sequence against a
  # brute-force first-fit model), from a code review finding.
  step "run     linux osal linux_heap_check (finite range, reuse, no overlap)" \
    osal_host_check linux_heap_check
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
    printf '%s\n' "$out" | grep -E 'FAIL|checks run|boxes stored|no Mesa tree|error' | head -20
    if [ "$status" -ne 0 ]; then
      # No result line: the build stopped (the reference, the shim or the
      # link). The filter above keeps only `collect2: error`, so the end of
      # the whole output goes into the log: it names the file.
      printf '%s\n' "$out" | grep -q 'checks run' || printf '%s\n' "$out" | tail -n 20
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
    printf '%s\n' "$out" | grep -E "FAIL|$what run" | head -20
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
    printf '%s\n' "$out" | grep -q '^Ran 11 tests in ' || { echo "pan_ref_diff: not the 11 planned tests"; return 1; }
  }
  scope mali
  # sweep_passsets.py (sweep PASS sets across board records, corpus
  # verdicts between revisions) on synthetic records; 25 planned tests.
  sweep_passsets_selftest() {
    local out
    out=$(python3 -I tools/mali/test_sweep_passsets.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    printf '%s\n' "$out" | grep -q '^Ran 25 tests in ' || { echo "sweep_passsets: not the 25 planned tests"; return 1; }
  }
  # sweep-shrink-selftest.py (the --delta records ordered by run date, so
  # no SHRINK; plan #367 sweep-shrink-fix) on synthetic records; 13 tests.
  sweep_shrink_selftest() {
    local out
    out=$(python3 -I tools/mali/sweep-shrink-selftest.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    printf '%s\n' "$out" | grep -q '^Ran 13 tests in ' || { echo "sweep_shrink: not the 13 planned tests"; return 1; }
  }
  # valhall_src_info.py (Mesa's valhall.c table as the facts the Mali
  # test compares bir.rs with) on small tables written in the test: it reads
  # the table's layout in full or fails naming the line; 7 planned tests.
  valhall_src_info_selftest() {
    local out
    out=$(python3 -I tools/mali/test_valhall_src_info.py 2>&1) || { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    printf '%s\n' "$out" | grep -q '^Ran 7 tests in ' || { echo "valhall_src_info: not the 7 planned tests"; return 1; }
  }
  # route_cells.py (tools/mali/route.sh compare: the two landing rules of
  # the product route, main -> tip) on synthetic rows; 8 planned tests.
  route_cells_selftest() {
    local out
    out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_route_cells.py 2>&1) ||
      { printf '%s\n' "$out" | tail -30; return 1; }
    printf '%s\n' "$out" | tail -4
    printf '%s\n' "$out" | grep -q '^Ran 8 tests in ' || { echo "route_cells: not the 8 planned tests"; return 1; }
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
    printf '%s\n' "$out" | grep -qx 'OK' || { echo "test_gen_nir_tables: not OK, or a test skipped"; return 1; }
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
    printf '%s\n' "$out" | grep -q '^Ran 19 tests in ' || { echo "nir_refs: not the 19 planned tests"; return 1; }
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
  # The GL suite every board runs, compiled on the host for the PowerVR arm
  # (GL_TEST_HOST) and the GC7000 arm (GL_TEST_USER); the V3D arm is
  # Zephyr-only. gl_internal.h's assertion that the Khronos tokens keep their
  # values is checked here, where a header that shadowed GL_MAX_VERTEX_ATTRIBS
  # once went unseen (the query asked for pname 16 on every board).
  # The PowerVR (host) and GC7000 arms twice each: without the test knobs,
  # as a product library has none, and with them (YAKOGL_TEST_KNOBS, the
  # AM62P and i.MX8MP gl_test images' arm).
  scope gltest local
  for arm in "-DGL_TEST_HOST=1" "-DGL_TEST_HOST=1 -DYAKOGL_TEST_KNOBS=1" "-DGL_TEST_USER=1 -DYAKOGL_GPU_VIVANTE=1" \
    "-DGL_TEST_USER=1 -DYAKOGL_GPU_VIVANTE=1 -DYAKOGL_TEST_KNOBS=1"; do
    step "cc      gl_test.c $arm" cc -std=gnu11 -fsyntax-only -Wall -Wextra -Werror \
      $arm -Iinclude -Isrc -Isrc/osal -Idriver/tools/pvrlab -Idriver/src \
      -Idriver/src/vivante driver/tools/pvrlab/gl_test.c
  done
  # Case 44's GC7000 layout probe, RUN (tests/gltest_hdr_probe.c includes
  # gl_test.c as the GC7000 arm): the slot codes the i.MX8MP's CASE record
  # carries, worked on the layouts the board's one datum allows.
  gltest_hdr_probe() {
    local out
    mkdir -p build || return 1
    cc -std=gnu11 -Wall -Wextra -Werror -DGL_TEST_USER=1 -DYAKOGL_GPU_VIVANTE=1 -Iinclude -Isrc -Isrc/osal \
      -Idriver/tools/pvrlab -Idriver/src -Idriver/src/vivante tests/gltest_hdr_probe.c -o build/gltest_hdr_probe \
      -no-pie -Wl,--unresolved-symbols=ignore-all || return 1
    out=$(build/gltest_hdr_probe) || { printf '%s\n' "$out" | grep -v ' ok$' | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^gltest_hdr_probe: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "gltest_hdr_probe exited 0 without its result line"
      return 1
    }
  }
  step "run     gl_test case 44 probe decode" gltest_hdr_probe
  # backend.h's yakogl_heap_base() on a table without heap_base, RUN
  # (tests/backend_h_heap_base.c): 0, as backend::heap_base reads it. The
  # inline called the pointer unchecked and gl_test jumped to address 0 on
  # the Mali (five cases on the NanoPC-T6); only C reaches the inline.
  backend_h_heap_base() {
    local out
    mkdir -p build || return 1
    cc -std=gnu11 -Wall -Wextra -Werror -Iinclude -Isrc -Isrc/osal tests/backend_h_heap_base.c \
      -o build/backend_h_heap_base || return 1
    out=$(build/backend_h_heap_base) || { printf '%s\n' "$out" | grep -v ' ok$' | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^backend_h_heap_base: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "backend_h_heap_base exited 0 without its result line"
      return 1
    }
  }
  step "run     backend.h yakogl_heap_base without a heap_base (0, as the Rust side)" backend_h_heap_base
  # The two headers gl_test.c includes are generated from tools/shaders/, never
  # edited: regenerate them and refuse a drift. They hold the only copy of the
  # GLSL the suite compiles, while the source list, the offline table and the
  # host tests name the files -- the 61 texts gl_test.c wrote as C string
  # literals became tools/shaders/gltest/ (88246148), so a header that is not
  # that text is a suite drawing one program while everything else checks another.
  scope gltest precompile
  step "gen     gl_test_shaders{,_es100}.h == gen_gl_test_shaders.py on tools/shaders" \
    python3 driver/tools/pvrlab/gen_gl_test_shaders.py --check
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
    printf '%s\n' "$out" | grep -qE "^test result: ok\. $want passed; 0 failed; 0 ignored;" || {
      echo "pvr pool tests: not exactly $want passed:"
      printf '%s\n' "$out" | grep -E '^test result' | head -3
      return 1
    }
    printf '%s\n' "$out" | grep -qE 'pool::tests::the_rust_pool_replays_the_c_pools_golden_trace \.\.\. ok$' || {
      echo "pvr pool tests: the golden-trace replay did not run"
      return 1
    }
  }
  scope pvr drivers
  step "test    pvr render pool (Rust; the C pool's golden trace replayed, 38 tests)" pvr_pool_tests
  # The AM62P RTI arming arithmetic (driver/zephyr/lib/board/am62p/rti_arm.h):
  # the preload for 60 s at each clock rate the board reported, and the
  # refusal of the MHz parents. The row requires its line.
  pvr_rti_arm_check() {
    local out
    mkdir -p build/pvr-check || return 1
    cc -std=c11 -O1 -Wall -Wextra -Werror tools/pvr/rti_arm_check.c \
      -o build/pvr-check/rti_arm_check || return 1
    out=$(build/pvr-check/rti_arm_check) || { printf '%s\n' "$out" | tail -20; return 1; }
    printf '%s\n' "$out" |
      grep -qE '^rti_arm_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
      echo "rti_arm_check exited 0 without its result line"
      return 1
    }
  }
  scope pvr tools
  step "run     am62p rti_arm_check (60 s preload per reported RTI clock rate)" pvr_rti_arm_check
else
  queue_line "$(red "check.sh: no C compiler: the v3d FFI pins were NOT checked; this is a gap, not a pass")"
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
    scope "$(config_scopes "$f")"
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

# The fault-record decoder repeats constants and word offsets that live in
# driver/zephyr/lib/board/imx8mp/gc_sample.c. A decoder that has drifted from
# the writer reports a confident wrong reason, which is worse than no channel
# at all, so its self-test runs here (six pages, well under a second).
if command -v python3 >/dev/null 2>&1; then
  scope tools
  step "tools   fault-record decoder self-test" python3 tools/cts/fault-record.py --self-test
  # The self-test only proves the decoder agrees with ITSELF. This one reads
  # gc_sample.c and checks every word it writes against what the decoder
  # believes, which is what catches a field moving or appearing. It found one
  # the first time it ran: word 14, the map-time uptime, was being written and
  # silently ignored.
  step "tools   fault-record matches its writer" python3 tools/cts/fault-record.py --check-writer
  # The shader-table generator's two guards, both of which exist because the
  # table it writes SHIPS. One: a directory under tools/shaders/ it was never
  # told about is a failure rather than rows nobody reviewed -- cts-runner's
  # 13 GPU-hanging wedge probes lived there, and a regeneration would have
  # shipped them. Two: the row comparison the rebuild refusal rests on,
  # exercised against the committed table so that a parser which has drifted
  # from the emitted shape fails here rather than reporting "nothing changed".
  scope vivante tools
  step "tools   shader-table generator guards" python3 tools/vivante/gen_shader_table.py --self-test
  # The checker reads tests/reference/{vivante_blobs,blobs}.rs, which scope
  # as pvr, so pvr is in the scope line: a diff that only edits a table
  # must reach this row.
  scope vivante gltest precompile pvr tools
  # Every shader gl_test hands to glShaderSource, and every source
  # glsl2usc.sh compiles, has a row in its table: a source added without
  # regenerating the table is a miss at draw time on the board (gl_test
  # case 63, matattr), not a build error.
  step "tools   gl_test shader sources have table rows" python3 -I tools/vivante/check_gl_test_blobs.py
  # The STM32MP257F's GPU row (0x8000/0x6205, issues #7, #1281): the self-test
  # of tools/vivante/gate_st.sh, which needs no Mesa tree. The checks on a
  # Mesa 26.2.1 etnaviv tree (hwdb, golden and the ST shader table) are the
  # rows tools/vivante/gate_st_{hwdb,golden,table}_tree_selftest.sh, named
  # with the other self-tests of the vivante scope further down: they take
  # MESA_ETNA_TREE (exported above when tools/cts/deps-env.sh --present finds
  # the layout's tree complete) or make the layout's tree with
  # mesa-etna-build.sh, and gap only when no tree can be made
  # (tools/vivante/gate_st_tree.sh). Until 2026-12-03 the loop over
  # self-tests no row names ran them, so that the pull request that added
  # them did not change this file and plan every row of the gate
  # (tools/vivante/README.md, "The gate rows of the ST checks"); they got
  # their named rows in a change of this file that named four others (plan
  # #386, selftest-rows), same scope and same runner (selftest_row).
  scope vivante
  step "tools   tools/vivante/gate_st_selftest.sh (no Mesa tree)" selftest_row tools/vivante/gate_st_selftest.sh
  # The source list's gl_test programs (tools/shaders/precompiled.list, apps
  # gl_test and gl_test_es100) are what gl_test.c links, read out of its text
  # by glsl2v3d.py's reader: a case that links a new program and a list that
  # was not told fail here, not as a miss on a board.
  scope gltest precompile
  step "tools   precompiled.list gl_test pairs == what gl_test.c links" python3 tools/precompile/gl_test_pairs.py --check
  # The PowerVR driver's USC blobs (driver/src/pvr_usc_*_blob.h) are the
  # rendering of tools/pco_shc/usc_blobs.txt, the list of what Mesa's pco
  # made for each program, and the clear-attach words are the listed ones
  # in both copies (Mesa's, tests/reference/pvr_internal.rs; the backend's,
  # our encoder's, src/pvr/internal.rs). No Mesa build needed; that the list is what pco
  # makes is `gen_usc_blobs.py capture <capture_usc> --check` against a
  # build (tools/pco_shc/README.md), which this row does not run.
  scope pvr
  step "gen     driver/src/pvr_usc_*_blob.h == tools/pco_shc/usc_blobs.txt" \
    python3 tools/pco_shc/gen_usc_blobs.py render --check
  # The partial render's background-object load shader
  # (tools/pco_shc/spm_load/, Mesa's pvr_uscgen_spm_load as pco compiles it):
  # the committed words disassemble with the online compiler's decoder
  # (yakogl-tools usc-dis), tile the program, end once, read the sampler and
  # texture state from the shared registers the metadata names and nothing
  # past the block the PDS program DMAs, and write pixel output 0; the size
  # and the sha256 are the metadata's. No Mesa build; that the words are
  # what this Mesa's pco makes is the capture --check row below (PCO_SHC).
  step "gen     tools/pco_shc/spm_load: usc-dis decodes the words, metadata holds" \
    python3 tools/pco_shc/gen_spm_load.py check
  # The Zephyr dEQP tally's two verdicts on a log: MISSING (no summary) and
  # INCOMPLETE (fewer case lines than the summary's "with a result": the
  # serial capture lost lines, which on 2026-09-25 hid 12 mustpass cases
  # behind an exit status of 0).
  scope tools
  step "tools   deqp-uart-tally log verdicts" python3 tools/cts/deqp-uart-tally.py --self-test
  # deqp-precision-values.py: out-of-bound got/expected values of precision cases.
  step "tools   deqp-precision-values on synthetic logs" bash tools/cts/deqp-precision-values-selftest.sh
  # The mip3 and pr-session selftests run as checks 69-71 of cts-selftest.sh
  # (the row below), once.
  # The common set's tally: board.sh's verdict per row and what it does not
  # say (glmark2 score and scenes, slint probes, gl_test passed of run and the
  # failing cases), on synthetic runs through board.sh's own tally.
  # No input key (about 28 s): it runs tools/board.sh's tally, which runs
  # cargo and git over the whole checkout (strace, 2026-10-12).
  step "tools   common-tally row verdicts" python3 tools/cts/common-tally.py --self-test
  # The .qpa rebuilt from a CONFIG_DEQP_ECHO_QPA console: a case whose end
  # or an image the bridge lost is named, never read as a picture.
  step "tools   qpa-from-uart rebuild verdicts" python3 tools/cts/qpa-from-uart.py --self-test
  # The AM62P netboot (docs/standalone-boot.md, "The TFTP runner"): the
  # one-shot TFTP server on loopback (a 16 MiB transfer with windows, lost
  # packets, block number wrap, one-shot rename, paths outside the root),
  # about 5 s; and the UART phase scan, one verdict per missing phase,
  # "empty" never a pass.
  # Keyed by what each reads, measured with strace (2026-10-12): the TFTP
  # server only itself; the UART scan itself, tools/board.sh, the RTI arming
  # source and the 2026-10-03 captures.
  rowkey key_python_row tools/tftp_oneshot.py
  step "tools   am62p netboot TFTP server" python3 tools/tftp_oneshot.py --self-test
  rowkey key_python_row tools/am62p_netboot_uart.py tools/board.sh driver/zephyr/lib/board/am62p/rti_arm.c \
    ':(glob)tools/testdata/am62p-netboot-*'
  step "tools   am62p netboot UART phases" python3 tools/am62p_netboot_uart.py --self-test
  # The AM62P direct boot (docs/notes/am62p-direct-boot.md): u-boot.img with
  # Zephyr in place of U-Boot proper, on a synthetic FIT in the prebuilt's form
  # (the payload, load/entry, crc32, fdt-0 and its certificate kept, external
  # data, the refusals, the boot-partition layout against U-Boot's environment).
  step "tools   am62p-mkboot u-boot.img and boot partition" python3 tools/am62p-mkboot.py --self-test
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
    printf '%s\n' "$out" | grep -qE '^mkboot_vectors: [0-9]+ images verified' || {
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
  # The i.MX8MP netboot's verdicts
  # (docs/notes/imx8mp-netboot.md) are tools/board.sh's
  # now, replayed on the 2026-10-03 records by
  # tools/board_selftest.sh ("tools   board.sh dry-run matrix and replays"
  # below); the record's classes and stage table are
  # driver/rust/src/board/record.rs, decoded by yakogl-tools record ("test
  # yakogl-tools" below).
  # The GLES3 mustpass list (tools/cts/gen-gles3-mustpass.sh at VK-GL-CTS
  # 93bca01): its count is pinned, so a list regenerated from another
  # checkout fails here until the pin is changed on purpose, and a tally that
  # read a shorter file would never learn of the missing cases.
  step "tools   gles3-mustpass: 42,810 cases, sorted, unique, all GLES3" python3 -c '
import sys
l = open("tools/cts/gles3-mustpass.txt").read().splitlines()
ok = len(l) == 42810 and l == sorted(set(l)) and all(x.startswith("dEQP-GLES3.") for x in l)
print(len(l), "cases"); sys.exit(0 if ok else 1)'
  # The AM62P GLES3 tree (tools/cts/am62p-gles3-tree.txt) is generated from
  # that list; a hand edit, a case listed twice or in no image, or an image
  # over 2,000 cases fails here, and a case the board's 600 s watchdog cannot
  # fit is split in the generator, not in the table.
  # Keyed by the generator, the list and the table (strace, 2026-10-12).
  rowkey key_python_row tools/cts/gen-am62p-gles3-tree.py tools/cts/gles3-mustpass.txt tools/cts/am62p-gles3-tree.txt
  step "tools   am62p-gles3-tree: generator self-test and table check" sh -c \
    'python3 tools/cts/gen-am62p-gles3-tree.py --self-test && python3 tools/cts/gen-am62p-gles3-tree.py --check'
  # tools/cts/cts-selftest.sh: the CTS tools' own checks (refusal parsing,
  # the image .config check, the tallies, the GLES3 tables, and check 20:
  # images-selftest.sh, the image builders against a fake west). Host only.
  step "tools   cts-selftest.sh (the CTS tools' checks, images-selftest included)" no_board_env tools/cts/cts-selftest.sh
  # tools/cts/es2-tree-gate-selftest.sh: es2-tree-gate.py (the five stage-1
  # fields of a whole dEQP-GLES2 tree record) on synthetic records. Host only.
  # cts-selftest.sh runs it as its check 58 as well, with the count pinned.
  step "tools   es2-tree-gate-selftest.sh (the ES 2.0 tree record gate, synthetic records)" no_board_env bash tools/cts/es2-tree-gate-selftest.sh
  # tools/cts/imx8mp-glmark2-dumps.sh --self-test: the i.MX8MP glmark2 frame-
  # dump image builder against stubs and fixture logs: the 33 scenes, selection
  # by label, number and -b argument, the watchdog arm and frame-dump flags in
  # the build line, the UART-console overlay, the escaped effect2d `;`, a board.sh
  # run line with no address, and the dump decode (a damaged dump: exit 1 and a
  # .damaged.png, never a PNG under the record's name). Host only.
  step "tools   imx8mp-glmark2-dumps.sh --self-test (i.MX8MP glmark2 frame-dump image builder, dry run)" no_board_env bash tools/cts/imx8mp-glmark2-dumps.sh --self-test
  # tools/cts/imx8mp-glmark2-verdicts.py lints the verdict table of the by-eye
  # note (docs/notes/imx8mp-glmark2-pictures-by-eye.md): 33 scenes, record path,
  # commit, verdict word, dump-versus-photograph shape; its self-test runs the
  # checker on tools/cts/testdata/imx8mp-glmark2-verdicts/. Host only.
  step "tools   imx8mp-glmark2-verdicts-selftest.sh (the i.MX8MP glmark2 by-eye verdict table lint)" no_board_env bash tools/cts/imx8mp-glmark2-verdicts-selftest.sh
  # The one-commit glmark2 docs edit rehearsed on synthetic records
  # (cts-selftest.sh runs it as check 67 as well). It reads README.md,
  # ROADMAP.md, website/data.js and docs/release/checklist.md as they are.
  # Host only, under a second.
  step "tools   one-commit-rehearsal-selftest.sh (one-commit docs edit on synthetic records)" no_board_env bash tools/cts/one-commit-rehearsal-selftest.sh
  # The six one-commit glmark2 acceptance checks on fake trees (testdata/
  # glmark2-one-commit-acceptance/), one case per check. Host only.
  step "tools   glmark2-one-commit-acceptance-selftest.sh (the six one-commit checks on fake trees)" no_board_env bash tools/cts/glmark2-one-commit-acceptance-selftest.sh
  # tools/cts/x2-glmark2-scenes-selftest.sh: the X2 scene runner without a board. Host only.
  step "tools   x2-glmark2-scenes-selftest.sh (the X2 glmark2 scene runner, dry run and collect)" no_board_env bash tools/cts/x2-glmark2-scenes-selftest.sh
  scope tools
  # tools/cts/imx8mp-gles3-*-selftest.sh that tools/cts/cts-selftest.sh's gl3check
  # rows do not run. Host only, no board; an edit of any tools/cts file reaches them.
  step "tools   imx8mp-gles3-acceptance-selftest.sh (the campaign acceptance script on a fake repository, one case per check)" no_board_env bash tools/cts/imx8mp-gles3-acceptance-selftest.sh
  step "tools   imx8mp-gles3-compare-selftest.sh (the 9bc82915 comparison on synthetic lists, the cause map and the entry map)" no_board_env bash tools/cts/imx8mp-gles3-compare-selftest.sh
  step "tools   imx8mp-gles3-e2e-selftest.sh (the end-of-campaign chain over a synthetic 133-entry campaign)" no_board_env bash tools/cts/imx8mp-gles3-e2e-selftest.sh
  step "tools   imx8mp-gles3-env-selftest.sh (the i.MX8MP env, stage-1 and artefact scripts refusing by variable name)" no_board_env bash tools/cts/imx8mp-gles3-env-selftest.sh
  step "tools   imx8mp-gles3-finish-selftest.sh (the campaign finish script, partial run, against the committed notpass and compare lists)" no_board_env bash tools/cts/imx8mp-gles3-finish-selftest.sh
  step "tools   imx8mp-gles3-issues-selftest.sh (the cause-grouped issue lister on synthetic compare output)" no_board_env bash tools/cts/imx8mp-gles3-issues-selftest.sh
  step "tools   imx8mp-gles3-redact-selftest.sh (the board-record redactor and the committed i.MX8MP logs clean)" no_board_env bash tools/cts/imx8mp-gles3-redact-selftest.sh
  step "tools   imx8mp-gles3-slice-selftest.sh (the slice README builder against its own fixture)" no_board_env bash tools/cts/imx8mp-gles3-slice-selftest.sh
  step "tools   imx8mp-gles3-times-selftest.sh (the per-entry run-time estimator on a synthetic slice)" no_board_env bash tools/cts/imx8mp-gles3-times-selftest.sh
  # The AM62P GLES3 stage's tools, each self-test on fixtures or a throwaway
  # tree (tools/cts/<name>-selftest.sh). Host only, no board. A change of the
  # script or of its self-test is a tools/cts change, which reaches the tools
  # scope (scope_of_path), so each row runs when either changes.
  step "tools   check-gles3-notpass-run-selftest.sh (the not-pass TSV run check on fixtures and a throwaway git repository)" no_board_env bash tools/cts/check-gles3-notpass-run-selftest.sh
  step "tools   gles3-status-ja-selftest.sh (the Japanese STATUS section builder on a synthetic TSV, tree and mustpass list)" no_board_env bash tools/cts/gles3-status-ja-selftest.sh
  step "tools   am62p-gles3-merge-selftest.sh (the AM62P image merge and NoResult causes, three synthetic images)" no_board_env bash tools/cts/am62p-gles3-merge-selftest.sh
  step "tools   check-gles3-failures-doc-selftest.sh (the es3-cts-failures.md check: a passing doc and the failing ones)" no_board_env bash tools/cts/check-gles3-failures-doc-selftest.sh
  # The live document: the AM62P and Pi 4 family tables of
  # docs/es3-cts-failures.md against docs/es3/{am62p,pi4}-gles3-notpass.tsv and
  # tools/cts/{am62p,pi4}-gles3-families.txt (the checker's defaults). The
  # self-test above runs on fixtures only; this row is the one that reads the
  # document, and a change of any of those paths reaches it (a document or a
  # docs/ table reaches the tools rows, the checker is under tools/cts).
  step "tools   es3-cts-failures.md's family tables agree with the not-pass triage" \
    no_board_env python3 -I tools/cts/check-gles3-failures-doc.py
  step "tools   check-gles3-results-selftest.sh (the RESULTS.md ES 3.0 section check: a passing section and the failing ones)" no_board_env bash tools/cts/check-gles3-results-selftest.sh
  step "tools   check-common-unchanged-selftest.sh (the stage-1 common-set unchanged check on synthetic records)" no_board_env bash tools/cts/check-common-unchanged-selftest.sh
  step "tools   check-redaction-selftest.sh (the record redaction check on a throwaway tree)" no_board_env bash tools/cts/check-redaction-selftest.sh
  # The NanoPC-T6's dEQP-GLES2 runner, tools/cts/mali-deqp-run.sh, against a
  # fake board (ssh, scp and deqp-gles2 stubs: a clean run, a crash with
  # resume, a hang, a panthor reset, lost ssh, --dry-run without ssh, the hold
  # deadline, a slice with no host name). Host only, about 20 s.
  step "tools   mali-deqp-selftest.sh (NanoPC-T6 dEQP-GLES2 runner, fake board)" tools/cts/mali-deqp-selftest.sh
  # tools/cts/mali-kmsg.py, the panthor kernel message classifier the runner
  # logs per chunk (resets, job timeouts, MMU and CS faults), on its fixtures.
  step "tools   mali-kmsg-selftest.sh (panthor kernel message classifier)" bash tools/cts/mali-kmsg-selftest.sh
  # The block of docs/es2-cts-failures.md that tools/cts/mali-deqp-tally.py
  # generates (section M) against the slices its own "Slices:" line names
  # under tools/cts/log/: a block edited by hand, a slice changed after it, or
  # a tally whose output moved fails here.
  step "tools   es2-cts-failures.md's Mali block equals the tally of its slices" \
    python3 -I tools/cts/mali-deqp-tally.py --check-doc docs/es2-cts-failures.md --log tools/cts/log
  scope tools
  # The Mali glmark2 build recipe (--dry-run on stubs), the tally of a run
  # directory and the symbol check of glmark2-es2 against the panthor-gles
  # pair, each on its own fixtures. Host only; a part that needs GLMARK2_SRC or
  # a C compiler prints skip without it, never a gap.
  step "tools   mali-glmark2-build-selftest.sh (NanoPC-T6 glmark2-es2 build recipe, dry run)" no_board_env bash tools/cts/mali-glmark2-build-selftest.sh
  step "tools   glmark2-mali-tally-selftest.sh (Mali glmark2 per-scene tally)" no_board_env bash tools/cts/glmark2-mali-tally-selftest.sh
  step "tools   glmark2-mali-symbols-selftest.sh (glmark2-es2 symbols against the panthor-gles pair)" no_board_env bash tools/cts/glmark2-mali-symbols-selftest.sh
  # The rest of the Mali glmark2 tools, each against fake ssh/scp and stubs:
  # the per-scene runner, the read-only preflight, the /boot + U-Boot env +
  # module snapshot, the session wrapper that chains them, and the end to end
  # chain (build --dry-run, runner on the fake board, tally). Host only.
  step "tools   mali-glmark2-selftest.sh (NanoPC-T6 glmark2-es2 runner, fake board)" no_board_env bash tools/cts/mali-glmark2-selftest.sh
  step "tools   mali-glmark2-preflight-selftest.sh (NanoPC-T6 glmark2 preflight, fake ssh)" no_board_env bash tools/cts/mali-glmark2-preflight-selftest.sh
  step "tools   mali-board-state-selftest.sh (NanoPC-T6 /boot, U-Boot env and module snapshot, fake ssh)" no_board_env bash tools/cts/mali-board-state-selftest.sh
  step "tools   mali-glmark2-session-selftest.sh (NanoPC-T6 glmark2 session wrapper, fake board)" no_board_env bash tools/cts/mali-glmark2-session-selftest.sh
  step "tools   glmark2-mali-e2e-selftest.sh (Mali glmark2 build, runner and tally end to end)" no_board_env bash tools/cts/glmark2-mali-e2e-selftest.sh
  # The licence audit (check 25 of the script above) on its own, so that a diff
  # which reaches no `tools` path (a data file under tools/v3d, 7bd8a8e94) still
  # meets it: every added or changed file is a tracked file the audit reads.
  scope licence
  step "tools   licence audit (SPDX header or allowlist row for every tracked file)" \
    python3 -I tools/license_audit.py --fail-on missing-spdx,unknown-id,third-party-mismatch,generated-mismatch,unused-license,undecided
  # The redaction scan (docs/release/checklist.md line 8): its self-test, then
  # the public classes over HEAD. Exit 3 (private classes not run) and 0 pass;
  # exit 1 (an H/M finding) and 2 (the scan could not run) fail the row.
  # Every tracked file is read, so any changed path reaches it: a tools/ or
  # docs/ change never reaches the cargo test that runs the same scan (#4199).
  step "tools   redaction scan (self-test, then public classes over HEAD)" \
    bash -c 'python3 -I tools/release/redaction-scan.py --self-test | grep -q "self-test passed" && { python3 -I tools/release/redaction-scan.py HEAD; rc=$?; [ "$rc" -eq 0 ] || [ "$rc" -eq 3 ]; }'
  scope tools
  # tools/hostharness/glmark2/compare.py on its fixture run directories: the
  # before/after ms-per-frame table of two GM2_PROFILE runs. Host only.
  step "tools   glmark2 compare-selftest.sh (before/after profile table)" bash tools/hostharness/glmark2/compare-selftest.sh
  # tools/hostharness/glmark2/ref71.sh: its refusals (a missing V3D_SHC or
  # GLMARK2_SRC exits 3 naming it). Needs no Mesa tree. Host only.
  step "tools   glmark2 ref71-selftest.sh (Mesa 7.1 counts script, its refusals)" no_board_env bash tools/hostharness/glmark2/ref71-selftest.sh
  # tools/cts/mali-testdata-ref71.sh: its refusals (a missing v3d_shc exits 3
  # naming V3D_SHC). Needs no Mesa tree. Host only.
  step "tools   mali-testdata-ref71-selftest.sh (Mesa 7.1 counts script, its refusals)" no_board_env bash tools/cts/mali-testdata-ref71-selftest.sh
  # tools/host-replay/selftest/selftest.sh: the replay glue against a stand-in
  # sample (fake_sample.c), per GPU. A clean run must pass and a FAKE_BAD=1 run
  # must be reported. It builds the library per GPU into its output directory
  # (about 500 MB, 2 min on a warm host), removed when it passed; a failed
  # run keeps it, for the logs it names.
  host_replay_selftest() {
    local out=build/host-replay-selftest
    rm -rf "$out" || return 1
    no_board_env tools/host-replay/selftest/selftest.sh "$out" || return 1
    rm -rf "$out"
  }
  scope samples pvr vivante v3d
  step "tools   host-replay selftest.sh (the replay glue against a stand-in sample, per GPU)" host_replay_selftest
  # The self-tests that take no argument, each named in a row of its own (plan
  # #386, selftest-rows): until 2026-12-01 the 228 tracked then ran only through the
  # loop further down, as rows nobody could find by name in this file. Each
  # stands under the scope of its own path (`tools/check.sh --scope-of`),
  # grouped by that scope and sorted by path, so a change of the self-test
  # reaches its row (tools/check_scope_selftest.sh). Rows run side by side:
  # with the rest of the file system read-only, each wrote nothing outside its
  # TMPDIR but three, which write a place of their own
  # (build/rpi5_display/fwfb, build/v3d71/selftest, a git worktree under
  # TMPDIR).
  scope tools
  step "tools   tools/board_session_selftest.sh" selftest_row tools/board_session_selftest.sh
  step "tools   tools/board_stm32mp2_standalone_selftest.sh" selftest_row tools/board_stm32mp2_standalone_selftest.sh
  step "tools   tools/board_stm32mp2_uboot_selftest.sh" selftest_row tools/board_stm32mp2_uboot_selftest.sh
  step "tools   tools/check_live_tests_selftest.py" selftest_row tools/check_live_tests_selftest.py
  step "tools   tools/check_selftests_selftest.sh" selftest_row tools/check_selftests_selftest.sh
  step "tools   tools/cts/am62p-console-redact-selftest.sh" selftest_row tools/cts/am62p-console-redact-selftest.sh
  step "tools   tools/cts/am62p-gles3-acceptance-selftest.sh" selftest_row tools/cts/am62p-gles3-acceptance-selftest.sh
  step "tools   tools/cts/am62p-gles3-e2e-selftest.sh" selftest_row tools/cts/am62p-gles3-e2e-selftest.sh
  step "tools   tools/cts/am62p-gles3-issues-selftest.sh" selftest_row tools/cts/am62p-gles3-issues-selftest.sh
  step "tools   tools/cts/am62p-gles3-preflight-selftest.sh" selftest_row tools/cts/am62p-gles3-preflight-selftest.sh
  step "tools   tools/cts/am62p-gles3-report-selftest.sh" selftest_row tools/cts/am62p-gles3-report-selftest.sh
  step "tools   tools/cts/am62p-gles3-resplit-selftest.sh" selftest_row tools/cts/am62p-gles3-resplit-selftest.sh
  step "tools   tools/cts/am62p-gltest-es3-verdicts-selftest.sh" selftest_row tools/cts/am62p-gltest-es3-verdicts-selftest.sh
  step "tools   tools/cts/am62p-notpass-causes-selftest.sh" selftest_row tools/cts/am62p-notpass-causes-selftest.sh
  step "tools   tools/cts/am62p-session-readme-selftest.sh" selftest_row tools/cts/am62p-session-readme-selftest.sh
  step "tools   tools/cts/board-stage-dated-selftest.sh" selftest_row tools/cts/board-stage-dated-selftest.sh
  step "tools   tools/cts/board-stage-lossy-selftest.sh" selftest_row tools/cts/board-stage-lossy-selftest.sh
  step "tools   tools/cts/check-imx8mp-gles3-notpass-selftest.sh" selftest_row tools/cts/check-imx8mp-gles3-notpass-selftest.sh
  step "tools   tools/cts/check-x2-signoff-selftest.sh" selftest_row tools/cts/check-x2-signoff-selftest.sh
  step "tools   tools/cts/common-tally-pictures-selftest.sh" selftest_row tools/cts/common-tally-pictures-selftest.sh
  step "tools   tools/cts/common-tally-selftest.sh" selftest_row tools/cts/common-tally-selftest.sh
  step "tools   tools/cts/console-redact-selftest.sh" selftest_row tools/cts/console-redact-selftest.sh
  step "tools   tools/cts/console-scan-selftest.sh" selftest_row tools/cts/console-scan-selftest.sh
  step "tools   tools/cts/deqp-es2-programs-selftest.sh" selftest_row tools/cts/deqp-es2-programs-selftest.sh
  step "tools   tools/cts/deqp-limits-tally-selftest.sh" selftest_row tools/cts/deqp-limits-tally-selftest.sh
  step "tools   tools/cts/deqp-uart-tally-selftest.sh" selftest_row tools/cts/deqp-uart-tally-selftest.sh
  step "tools   tools/cts/forcedpr-expected-selftest.sh" selftest_row tools/cts/forcedpr-expected-selftest.sh
  step "tools   tools/cts/gles3-issue-drafts-selftest.sh" selftest_row tools/cts/gles3-issue-drafts-selftest.sh
  step "tools   tools/cts/gles3-notpass-diff-selftest.sh" selftest_row tools/cts/gles3-notpass-diff-selftest.sh
  step "tools   tools/cts/gles3-results-row-selftest.sh" selftest_row tools/cts/gles3-results-row-selftest.sh
  step "tools   tools/cts/gles3-results-section-selftest.sh" selftest_row tools/cts/gles3-results-section-selftest.sh
  step "tools   tools/cts/gles3-rows-selftest.sh" selftest_row tools/cts/gles3-rows-selftest.sh
  step "tools   tools/cts/gles3-status-section-selftest.sh" selftest_row tools/cts/gles3-status-section-selftest.sh
  step "tools   tools/cts/glmark2-ms-selftest.sh" selftest_row tools/cts/glmark2-ms-selftest.sh
  step "tools   tools/cts/glmark2-photo-probes-selftest.sh" selftest_row tools/cts/glmark2-photo-probes-selftest.sh
  step "tools   tools/cts/glmark2-photo-tolerance-selftest.sh" selftest_row tools/cts/glmark2-photo-tolerance-selftest.sh
  step "tools   tools/cts/glmark2-pictures-column-selftest.sh" selftest_row tools/cts/glmark2-pictures-column-selftest.sh
  step "tools   tools/cts/host-deqp-compare-selftest.sh" selftest_row tools/cts/host-deqp-compare-selftest.sh
  step "tools   tools/cts/imx8mp-dtpu-page-selftest.sh" selftest_row tools/cts/imx8mp-dtpu-page-selftest.sh
  step "tools   tools/cts/imx8mp-es2-regress-selftest.sh" selftest_row tools/cts/imx8mp-es2-regress-selftest.sh
  step "tools   tools/cts/imx8mp-es2-summary-selftest.sh" selftest_row tools/cts/imx8mp-es2-summary-selftest.sh
  step "tools   tools/cts/imx8mp-gles3-board-selftest.sh" selftest_row tools/cts/imx8mp-gles3-board-selftest.sh
  step "tools   tools/cts/imx8mp-gles3-causes-selftest.sh" selftest_row tools/cts/imx8mp-gles3-causes-selftest.sh
  step "tools   tools/cts/imx8mp-gles3-x2class-selftest.sh" selftest_row tools/cts/imx8mp-gles3-x2class-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-accept-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-accept-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-issue-texts-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-issue-texts-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-judge-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-judge-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-lookedat-fill-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-lookedat-fill-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-note-fill-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-note-fill-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-pipeline-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-pipeline-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-record-check-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-record-check-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-session-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-session-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-uart-stats-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-uart-stats-selftest.sh
  step "tools   tools/cts/imx8mp-glmark2-wrongscene-selftest.sh" selftest_row tools/cts/imx8mp-glmark2-wrongscene-selftest.sh
  step "tools   tools/cts/imx8mp-gm-perf-selftest.sh" selftest_row tools/cts/imx8mp-gm-perf-selftest.sh
  step "tools   tools/cts/imx95-deqp-images-selftest.sh" selftest_row tools/cts/imx95-deqp-images-selftest.sh
  step "tools   tools/cts/imx95-g310-cause-selftest.sh" selftest_row tools/cts/imx95-g310-cause-selftest.sh
  step "tools   tools/cts/imx95-gles2-accept-selftest.sh" selftest_row tools/cts/imx95-gles2-accept-selftest.sh
  step "tools   tools/cts/imx95-gles2-analyze-selftest.sh" selftest_row tools/cts/imx95-gles2-analyze-selftest.sh
  step "tools   tools/cts/imx95-redact-check-selftest.sh" selftest_row tools/cts/imx95-redact-check-selftest.sh
  step "tools   tools/cts/imx95-rows-tsv-selftest.sh" selftest_row tools/cts/imx95-rows-tsv-selftest.sh
  step "tools   tools/cts/imx95-t6-diff-selftest.sh" selftest_row tools/cts/imx95-t6-diff-selftest.sh
  step "tools   tools/cts/imx95-uart-slice-selftest.sh" selftest_row tools/cts/imx95-uart-slice-selftest.sh
  step "tools   tools/cts/imx95-uboot-row-selftest.sh" selftest_row tools/cts/imx95-uboot-row-selftest.sh
  step "tools   tools/cts/mali-deqp-run-selftest.sh" selftest_row tools/cts/mali-deqp-run-selftest.sh
  step "tools   tools/cts/mali-sweep-record-check-selftest.sh" selftest_row tools/cts/mali-sweep-record-check-selftest.sh
  step "tools   tools/cts/mali-sweep-tally-selftest.sh" selftest_row tools/cts/mali-sweep-tally-selftest.sh
  step "tools   tools/cts/mp2-deqp-compare-selftest.sh" selftest_row tools/cts/mp2-deqp-compare-selftest.sh
  step "tools   tools/cts/mp2-display-record-selftest.sh" selftest_row tools/cts/mp2-display-record-selftest.sh
  step "tools   tools/cts/mp2-glmark2-tally-selftest.sh" selftest_row tools/cts/mp2-glmark2-tally-selftest.sh
  step "tools   tools/cts/mp2_capcheck_selftest.sh" selftest_row tools/cts/mp2_capcheck_selftest.sh
  step "tools   tools/cts/mp2_case_times_selftest.sh" selftest_row tools/cts/mp2_case_times_selftest.sh
  step "tools   tools/cts/mp2_deqp_patshards_selftest.sh" selftest_row tools/cts/mp2_deqp_patshards_selftest.sh
  step "tools   tools/cts/mp2_deqp_results_selftest.sh" selftest_row tools/cts/mp2_deqp_results_selftest.sh
  step "tools   tools/cts/mp2_deqp_shards_selftest.sh" selftest_row tools/cts/mp2_deqp_shards_selftest.sh
  step "tools   tools/cts/mp2_deqp_slot_selftest.sh" selftest_row tools/cts/mp2_deqp_slot_selftest.sh
  step "tools   tools/cts/mp2_deqp_sweep_selftest.sh" selftest_row tools/cts/mp2_deqp_sweep_selftest.sh
  step "tools   tools/cts/mp2_gltest_diff_selftest.sh" selftest_row tools/cts/mp2_gltest_diff_selftest.sh
  step "tools   tools/cts/mp2_gltest_shards_selftest.sh" selftest_row tools/cts/mp2_gltest_shards_selftest.sh
  step "tools   tools/cts/mp2_group_resplit_selftest.sh" selftest_row tools/cts/mp2_group_resplit_selftest.sh
  step "tools   tools/cts/mp2_log_redact_check_selftest.sh" selftest_row tools/cts/mp2_log_redact_check_selftest.sh
  step "tools   tools/cts/mp2_p9_c3_check_selftest.sh" selftest_row tools/cts/mp2_p9_c3_check_selftest.sh
  step "tools   tools/cts/mp2_p9_diff_selftest.sh" selftest_row tools/cts/mp2_p9_diff_selftest.sh
  step "tools   tools/cts/mp2_p9_notes_check_selftest.sh" selftest_row tools/cts/mp2_p9_notes_check_selftest.sh
  step "tools   tools/cts/mp2_p9_record_check_selftest.sh" selftest_row tools/cts/mp2_p9_record_check_selftest.sh
  step "tools   tools/cts/mrt4-verdict-selftest.sh" selftest_row tools/cts/mrt4-verdict-selftest.sh
  step "tools   tools/cts/pi4-abort-causes-selftest.sh" selftest_row tools/cts/pi4-abort-causes-selftest.sh
  step "tools   tools/cts/pi4-console-file-selftest.sh" selftest_row tools/cts/pi4-console-file-selftest.sh
  step "tools   tools/cts/pi4-gles3-aborts2-acceptance-selftest.sh" selftest_row tools/cts/pi4-gles3-aborts2-acceptance-selftest.sh
  step "tools   tools/cts/pi4-gles3-resplit-selftest.sh" selftest_row tools/cts/pi4-gles3-resplit-selftest.sh
  step "tools   tools/cts/pi4-session-readme-selftest.sh" selftest_row tools/cts/pi4-session-readme-selftest.sh
  step "tools   tools/cts/pi4-tally-selftest.sh" selftest_row tools/cts/pi4-tally-selftest.sh
  step "tools   tools/cts/pi5-gltest-verdicts-selftest.sh" selftest_row tools/cts/pi5-gltest-verdicts-selftest.sh
  step "tools   tools/cts/pi5-images-selftest.sh" selftest_row tools/cts/pi5-images-selftest.sh
  step "tools   tools/cts/pr-c2-check-selftest.sh" selftest_row tools/cts/pr-c2-check-selftest.sh
  step "tools   tools/cts/pr-c3-check-selftest.sh" selftest_row tools/cts/pr-c3-check-selftest.sh
  step "tools   tools/cts/pr-c7-check-selftest.sh" selftest_row tools/cts/pr-c7-check-selftest.sh
  step "tools   tools/cts/pr-configs/selftest.sh" selftest_row tools/cts/pr-configs/selftest.sh
  step "tools   tools/cts/pr-pin-audit-selftest.sh" selftest_row tools/cts/pr-pin-audit-selftest.sh
  step "tools   tools/cts/pr-regress-selftest.sh" selftest_row tools/cts/pr-regress-selftest.sh
  step "tools   tools/cts/pr-verdict-selftest.sh" selftest_row tools/cts/pr-verdict-selftest.sh
  step "tools   tools/cts/pvr-cmd3d-decode-selftest.sh" selftest_row tools/cts/pvr-cmd3d-decode-selftest.sh
  step "tools   tools/cts/pvr-fwtrace-pr-selftest.sh" selftest_row tools/cts/pvr-fwtrace-pr-selftest.sh
  step "tools   tools/cts/readme-glmark2-verdicts-selftest.sh" selftest_row tools/cts/readme-glmark2-verdicts-selftest.sh
  step "tools   tools/cts/t6-deqp-images-selftest.sh" selftest_row tools/cts/t6-deqp-images-selftest.sh
  step "tools   tools/cts/t6-lease-transcript-selftest.sh" selftest_row tools/cts/t6-lease-transcript-selftest.sh
  step "tools   tools/cts/t6-redact-check-selftest.sh" selftest_row tools/cts/t6-redact-check-selftest.sh
  step "tools   tools/cts/t6-uboot-deqp-compare-selftest.sh" selftest_row tools/cts/t6-uboot-deqp-compare-selftest.sh
  step "tools   tools/cts/t6-uboot-handover-summary-selftest.sh" selftest_row tools/cts/t6-uboot-handover-summary-selftest.sh
  step "tools   tools/cts/t6-uboot-log-selftest.sh" selftest_row tools/cts/t6-uboot-log-selftest.sh
  step "tools   tools/cts/t6-uboot-rows-selftest.sh" selftest_row tools/cts/t6-uboot-rows-selftest.sh
  step "tools   tools/cts/testdata/am62p-gles3-merge/selftest.py" selftest_row tools/cts/testdata/am62p-gles3-merge/selftest.py
  step "tools   tools/cts/testdata/check-tree-log/selftest.py" selftest_row tools/cts/testdata/check-tree-log/selftest.py
  step "tools   tools/cts/tree-verdicts-check-selftest.sh" selftest_row tools/cts/tree-verdicts-check-selftest.sh
  step "tools   tools/cts/x2-common-selftest.sh" selftest_row tools/cts/x2-common-selftest.sh
  step "tools   tools/cts/x2-deqp-selftest.sh" selftest_row tools/cts/x2-deqp-selftest.sh
  step "tools   tools/cts/x2-glmark2-pictures-selftest.sh" selftest_row tools/cts/x2-glmark2-pictures-selftest.sh
  step "tools   tools/cts/x2-glmark2-scenes-selftest.sh" selftest_row tools/cts/x2-glmark2-scenes-selftest.sh
  step "tools   tools/cts/x2-scene-table-selftest.sh" selftest_row tools/cts/x2-scene-table-selftest.sh
  step "tools   tools/env/gate_probe_selftest.sh" selftest_row tools/env/gate_probe_selftest.sh
  step "tools   tools/env/gate_prune_selftest.sh" selftest_row tools/env/gate_prune_selftest.sh
  step "tools   tools/fwu_metadata_selftest.py" selftest_row tools/fwu_metadata_selftest.py
  step "tools   tools/hostharness/glmark2/report-selftest.sh" selftest_row tools/hostharness/glmark2/report-selftest.sh
  step "tools   tools/hostharness/terrain-records/compare_selftest.sh" selftest_row tools/hostharness/terrain-records/compare_selftest.sh
  step "tools   tools/imx95_bbm_record_selftest.sh" selftest_row tools/imx95_bbm_record_selftest.sh
  step "tools   tools/imx95_mkboot_selftest.py" selftest_row tools/imx95_mkboot_selftest.py
  step "tools   tools/mp2_dt_overlap_selftest.sh" selftest_row tools/mp2_dt_overlap_selftest.sh
  step "tools   tools/mp2_qemu_check_selftest.sh" selftest_row tools/mp2_qemu_check_selftest.sh
  step "tools   tools/mp2_tftp_preflight_selftest.sh" selftest_row tools/mp2_tftp_preflight_selftest.sh
  step "tools   tools/mp2_uboot_redact_selftest.py" selftest_row tools/mp2_uboot_redact_selftest.py
  step "tools   tools/mp2_uboot_session_preflight_selftest.sh" selftest_row tools/mp2_uboot_session_preflight_selftest.sh
  step "tools   tools/mp2s_boot_manifest_selftest.py" selftest_row tools/mp2s_boot_manifest_selftest.py
  step "tools   tools/mp2s_bootfs_check_selftest.py" selftest_row tools/mp2s_bootfs_check_selftest.py
  step "tools   tools/mp2s_build_repro_selftest.sh" selftest_row tools/mp2s_build_repro_selftest.sh
  step "tools   tools/mp2s_card_roundtrip_selftest.sh" selftest_row tools/mp2s_card_roundtrip_selftest.sh
  step "tools   tools/mp2s_card_undo_selftest.sh" selftest_row tools/mp2s_card_undo_selftest.sh
  step "tools   tools/mp2s_comeback_selftest.sh" selftest_row tools/mp2s_comeback_selftest.sh
  step "tools   tools/mp2s_console_watch_selftest.py" selftest_row tools/mp2s_console_watch_selftest.py
  step "tools   tools/mp2s_contract_check_selftest.sh" selftest_row tools/mp2s_contract_check_selftest.sh
  step "tools   tools/mp2s_dispatch_transcript_selftest.py" selftest_row tools/mp2s_dispatch_transcript_selftest.py
  step "tools   tools/mp2s_env_capacity_selftest.sh" selftest_row tools/mp2s_env_capacity_selftest.sh
  step "tools   tools/mp2s_env_diff_selftest.sh" selftest_row tools/mp2s_env_diff_selftest.sh
  step "tools   tools/mp2s_env_plan_selftest.sh" selftest_row tools/mp2s_env_plan_selftest.sh
  step "tools   tools/mp2s_fakeboard_selftest.sh" selftest_row tools/mp2s_fakeboard_selftest.sh
  step "tools   tools/mp2s_fixture_matrix_selftest.sh" selftest_row tools/mp2s_fixture_matrix_selftest.sh
  step "tools   tools/mp2s_fwenv_check_selftest.py" selftest_row tools/mp2s_fwenv_check_selftest.py
  step "tools   tools/mp2s_guard_selftest.sh" selftest_row tools/mp2s_guard_selftest.sh
  step "tools   tools/mp2s_hush_lint_selftest.sh" selftest_row tools/mp2s_hush_lint_selftest.sh
  step "tools   tools/mp2s_image_check_selftest.sh" selftest_row tools/mp2s_image_check_selftest.sh
  step "tools   tools/mp2s_model_selftest.sh" selftest_row tools/mp2s_model_selftest.sh
  step "tools   tools/mp2s_model_sim_diff_selftest.sh" selftest_row tools/mp2s_model_sim_diff_selftest.sh
  step "tools   tools/mp2s_note_undo_selftest.sh" selftest_row tools/mp2s_note_undo_selftest.sh
  step "tools   tools/mp2s_person_gate_selftest.py" selftest_row tools/mp2s_person_gate_selftest.py
  step "tools   tools/mp2s_pipeline_selftest.py" selftest_row tools/mp2s_pipeline_selftest.py
  step "tools   tools/mp2s_plan_model_selftest.sh" selftest_row tools/mp2s_plan_model_selftest.sh
  step "tools   tools/mp2s_plan_sim_selftest.sh" selftest_row tools/mp2s_plan_sim_selftest.sh
  step "tools   tools/mp2s_product_card_selftest.sh" selftest_row tools/mp2s_product_card_selftest.sh
  step "tools   tools/mp2s_protect_scan_selftest.sh" selftest_row tools/mp2s_protect_scan_selftest.sh
  step "tools   tools/mp2s_record_check_selftest.sh" selftest_row tools/mp2s_record_check_selftest.sh
  step "tools   tools/mp2s_redact_check_selftest.sh" selftest_row tools/mp2s_redact_check_selftest.sh
  step "tools   tools/mp2s_report_selftest.sh" selftest_row tools/mp2s_report_selftest.sh
  step "tools   tools/mp2s_reset_reason_selftest.sh" selftest_row tools/mp2s_reset_reason_selftest.sh
  step "tools   tools/mp2s_runner_transcript_selftest.sh" selftest_row tools/mp2s_runner_transcript_selftest.sh
  step "tools   tools/mp2s_script_sim_selftest.sh" selftest_row tools/mp2s_script_sim_selftest.sh
  step "tools   tools/mp2s_selftest_all_selftest.sh" selftest_row tools/mp2s_selftest_all_selftest.sh
  step "tools   tools/mp2s_session_e2e_selftest.sh" selftest_row tools/mp2s_session_e2e_selftest.sh
  step "tools   tools/mp2s_session_selftest.sh" selftest_row tools/mp2s_session_selftest.sh
  step "tools   tools/mp2s_sim_qemu_diff_selftest.sh" selftest_row tools/mp2s_sim_qemu_diff_selftest.sh
  step "tools   tools/mp2s_stage_selftest.py" selftest_row tools/mp2s_stage_selftest.py
  step "tools   tools/mp2s_tree_redact_selftest.py" selftest_row tools/mp2s_tree_redact_selftest.py
  step "tools   tools/mp2s_uimg_check_selftest.sh" selftest_row tools/mp2s_uimg_check_selftest.sh
  step "tools   tools/mp2s_undo_order_selftest.sh" selftest_row tools/mp2s_undo_order_selftest.sh
  step "tools   tools/mp2s_varname_check_selftest.sh" selftest_row tools/mp2s_varname_check_selftest.sh
  step "tools   tools/mp2s_wdt_facts_check_selftest.sh" selftest_row tools/mp2s_wdt_facts_check_selftest.sh
  step "tools   tools/mp2s_written_vars_selftest.sh" selftest_row tools/mp2s_written_vars_selftest.sh
  step "tools   tools/pvr-hwperf/decode_selftest.sh" selftest_row tools/pvr-hwperf/decode_selftest.sh
  step "tools   tools/redact-diff-scan-selftest.sh" selftest_row tools/redact-diff-scan-selftest.sh
  step "tools   tools/setup-gate-host_selftest.sh" selftest_row tools/setup-gate-host_selftest.sh
  step "tools   tools/testdata/efi_varfile_selftest.sh" selftest_row tools/testdata/efi_varfile_selftest.sh
  step "tools   tools/vc4/vc4_selftest.py" selftest_row tools/vc4/vc4_selftest.py
  step "tools   tools/website_check_selftest.sh" selftest_row tools/website_check_selftest.sh
  step "tools   tools/x2_uboot_console_selftest.py" selftest_row tools/x2_uboot_console_selftest.py
  scope drivers
  step "tools   driver/tools/mp2-standalone/selftest.sh" selftest_row driver/tools/mp2-standalone/selftest.sh
  step "tools   driver/tools/uboot-t6/console-check-selftest.sh" selftest_row driver/tools/uboot-t6/console-check-selftest.sh
  step "tools   driver/tools/uboot-t6/preflight-selftest.sh" selftest_row driver/tools/uboot-t6/preflight-selftest.sh
  scope samples
  step "tools   tools/probes/rpi5_display/decode/decode_selftest.sh" selftest_row tools/probes/rpi5_display/decode/decode_selftest.sh
  step "tools   tools/probes/rpi5_display/dump2png_selftest.sh" selftest_row tools/probes/rpi5_display/dump2png_selftest.sh
  step "tools   tools/probes/rpi5_display/fwfb/selftest.sh" selftest_row tools/probes/rpi5_display/fwfb/selftest.sh
  step "tools   tools/probes/rpi5_display/linux_ref_selftest.sh" selftest_row tools/probes/rpi5_display/linux_ref_selftest.sh
  step "tools   tools/probes/rpi5_display/mboxdump/selftest.sh" selftest_row tools/probes/rpi5_display/mboxdump/selftest.sh
  step "tools   tools/probes/rpi5_display/offsets_lint_selftest.sh" selftest_row tools/probes/rpi5_display/offsets_lint_selftest.sh
  step "tools   tools/probes/rpi5_display/record_selftest.sh" selftest_row tools/probes/rpi5_display/record_selftest.sh
  step "tools   tools/probes/rpi5_display/report_texts_selftest.sh" selftest_row tools/probes/rpi5_display/report_texts_selftest.sh
  step "tools   tools/probes/rpi5_display/route_choice_selftest.sh" selftest_row tools/probes/rpi5_display/route_choice_selftest.sh
  step "tools   tools/probes/rpi5_display/session/run_u3_selftest.sh" selftest_row tools/probes/rpi5_display/session/run_u3_selftest.sh
  step "tools   tools/probes/rpi5_display/src/plane_match_selftest.sh" selftest_row tools/probes/rpi5_display/src/plane_match_selftest.sh
  step "tools   tools/probes/rpi5_display/throttled_selftest.sh" selftest_row tools/probes/rpi5_display/throttled_selftest.sh
  step "tools   tools/probes/rpi5_display/tryboot/render_selftest.sh" selftest_row tools/probes/rpi5_display/tryboot/render_selftest.sh
  step "tools   tools/probes/rpi5_display/verdicts_selftest.sh" selftest_row tools/probes/rpi5_display/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_clear/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_clear/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_dispregs/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_dispregs/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_dlmap/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_dlmap/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_dtb/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_dtb/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_hello/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_hello/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_ident/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_ident/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_mbox/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_mbox/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout16/frame16_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout16/frame16_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout16/hold_check_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout16/hold_check_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout16/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout16/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout32/io_filter_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout32/io_filter_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout32/swap_check_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout32/swap_check_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_scanout32/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_scanout32/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_triangle/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_triangle/verdicts_selftest.sh
  step "tools   tools/probes/rpi_5/rpi5_wdog/verdicts_selftest.sh" selftest_row tools/probes/rpi_5/rpi5_wdog/verdicts_selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/display_check/selftest.sh" selftest_row tools/probes/stm32mp257f_dk/display_check/selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/display_check/triangle_selftest.sh" selftest_row tools/probes/stm32mp257f_dk/display_check/triangle_selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/env_read/selftest.sh" selftest_row tools/probes/stm32mp257f_dk/env_read/selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/linux_display_dump/selftest.sh" selftest_row tools/probes/stm32mp257f_dk/linux_display_dump/selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/ramlog/selftest.sh" selftest_row tools/probes/stm32mp257f_dk/ramlog/selftest.sh
  step "tools   tools/probes/stm32mp257f_dk/verdict/selftest.sh" selftest_row tools/probes/stm32mp257f_dk/verdict/selftest.sh
  step "tools   tools/probes/verdin_imx95/imx95_scmi/check_selftest.sh" selftest_row tools/probes/verdin_imx95/imx95_scmi/check_selftest.sh
  step "tools   tools/probes/verdin_imx95/linux_day_one/day_one_selftest.sh" selftest_row tools/probes/verdin_imx95/linux_day_one/day_one_selftest.sh
  scope mali
  step "tools   tools/mali/c4-check-selftest.sh" selftest_row tools/mali/c4-check-selftest.sh
  step "tools   tools/mali/deqp-host-measure-selftest.sh" selftest_row tools/mali/deqp-host-measure-selftest.sh
  step "tools   tools/mali/panthor/board-profile-selftest.sh" selftest_row tools/mali/panthor/board-profile-selftest.sh
  step "tools   tools/mali/panthor/imx95-sdcard-selftest.sh" selftest_row tools/mali/panthor/imx95-sdcard-selftest.sh
  step "tools   tools/mali/panthor/run-on-board-cc-selftest.sh" selftest_row tools/mali/panthor/run-on-board-cc-selftest.sh
  step "tools   tools/mali/refusal-compare-selftest.sh" selftest_row tools/mali/refusal-compare-selftest.sh
  step "tools   tools/mali/sweep-shrink-selftest.py" selftest_row tools/mali/sweep-shrink-selftest.py
  scope vivante
  step "tools   tools/vivante/gate_st_golden_tree_selftest.sh" selftest_row tools/vivante/gate_st_golden_tree_selftest.sh
  step "tools   tools/vivante/gate_st_hwdb_tree_selftest.sh" selftest_row tools/vivante/gate_st_hwdb_tree_selftest.sh
  step "tools   tools/vivante/gate_st_table_selftest.sh" selftest_row tools/vivante/gate_st_table_selftest.sh
  step "tools   tools/vivante/gate_st_table_tree_selftest.sh" selftest_row tools/vivante/gate_st_table_tree_selftest.sh
  step "tools   tools/vivante/gate_st_tree_selftest.sh" selftest_row tools/vivante/gate_st_tree_selftest.sh
  step "tools   tools/vivante/mesa-etna-build_selftest.sh" selftest_row tools/vivante/mesa-etna-build_selftest.sh
  step "tools   tools/vivante/resolve-asm-check-selftest.sh" selftest_row tools/vivante/resolve-asm-check-selftest.sh
  scope v3d v3d71
  step "tools   tools/v3d/check71_selftest.sh" selftest_row tools/v3d/check71_selftest.sh

  scope tools
  # Every self-test no row names. At `b72adb59c` (2026-11-16), 53 of the 94
  # tracked self-tests were named by no row and by no self-test that runs
  # others (issue #6907): they passed when written and nothing ran them again,
  # so the tool under each could break with the gate green.
  # tools/check_selftests.py prints them and each gets a row here, under the
  # scope of its own path (the tools scope where the path reaches every row),
  # so a self-test is in the gate from the commit that adds it. One that needs
  # an argument has a row of its own, which names it (host-replay above).
  # The rows above name every self-test tracked on 2026-12-03, so the tool
  # prints nothing on that tree: this loop runs a self-test added later until
  # it gets a named row of its own.
  if selftests=$(python3 -I tools/check_selftests.py); then
    while IFS= read -r selftest; do
      [ -n "$selftest" ] || continue
      selftest_scopes=$(scope_of_path "$selftest")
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

# RUN the board setup script, do not read it.
#
# board-sudo-setup.sh shipped unrunnable: the fault-record wrapper's heredoc
# expanded $FAULT_RECORD_ADDR at line 132 while the default that sets it sat at
# line 207, so under `set -u` it died with "unbound variable" the first time
# anyone ran it from a clean environment -- which was the user, installing the
# wrapper this work is blocked on. It had been reviewed by reading.
#
# --dry-run prints what it would install and touches no machine, so the gate can
# execute it. `env -u` is the point: inheriting the variable from the developer's
# shell is exactly how the defect stayed invisible here.
scope tools
step "tools   board-sudo-setup.sh --dry-run runs from a clean environment" \
  env -u FAULT_RECORD_ADDR -u KO_DIR -u KEXEC_DIR BOARD_HOST=torizon@gate.invalid \
    driver/tools/kexec-zephyr/board-sudo-setup.sh --dry-run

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
gc_debug_msaa_scratch_zero gc_debug_narrow_la gc_debug_set_chain_open_kick gc_debug_set_depth_tpu gc_debug_set_flip_experiment gc_debug_set_msaa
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
  # No more workers than compiler slots: each worker's compiler takes a slot
  # (an archive is one release unit of the library), so more would wait.
  [ "$JS_OWN" -eq 0 ] || [ "$jobs" -le "$SLOTS" ] || jobs=$SLOTS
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
# tools/board.sh, the one runner for the three boards (driver/docs/one-method.md
# section 4), without a board: every verb on every board and backend under
# --dry-run with ssh/scp/curl/ping/flock/stty/sudo stubbed (none may run), the
# refusals, and the 2026-10-03 AM62P captures, i.MX8MP records, Pi 4 records
# and the i.MX8MP full-tree results replayed through its verdict, tally and
# diff, each against what the old runner prints for the same input. The check
# count is pinned (about 35 s).
# No input key: what it reads has not been traced (it runs board.sh on
# every board and backend), so it runs every time.
scope tools
step "tools   board.sh dry-run matrix and replays" no_board_env tools/board_selftest.sh
# tools/board-stm32mp2.sh, the STM32MP257F-DK's one-shot runner (its U-Boot
# environment edited on the host with tools/uboot_env.py: the board has no
# fw_setenv, #1281), without a board: every verb under --dry-run with ssh,
# scp, stty, flock, sudo and fuser stubbed (none may run; no host, address
# or console path in the output), the refusals, the environment edits on a
# synthetic redundant image (hook, unhook, arm, disarm, byte for byte, the
# hook strings pinned), synthetic consoles through the verdict, and the
# redaction of a run directory. 68 checks, pinned in the script (about 10 s).
# No input key: it runs the runner on fake images every time, as the row above.
scope tools
step "tools   board-stm32mp2.sh dry-run matrix, env edits and replays" tools/board_stm32mp2_selftest.sh
step "tools   board.sh BOARD_UART=rfc2217:// for pi4, am62p and imx8mp (fake RFC 2217 server)" tools/board_rfc2217_selftest.sh
step "tools   uart_rfc2217.py client (fake RFC 2217 server)" tools/uart_rfc2217_selftest.sh
# The STM32MP257F-DK's U-Boot one-shot (driver/tools/uboot-mp2, docs/notes/
# stm32mp257f-dk-uboot-boot.md), without a board: the scripts and their
# mkimage step (selftest.sh; without U-Boot's mkimage on PATH it counts the
# comparison as skipped, MP2_REQUIRE_MKIMAGE=1 fails it), the runner
# (oneshot.sh) through oneshot_selftest.sh with its tools stubbed, the typed
# console helper's and the environment editor's host self-tests. No input key:
# each runs on synthetic input every time.
scope tools
step "tools   uboot-mp2 selftest.sh: one-shot scripts and mkimage step" driver/tools/uboot-mp2/selftest.sh
scope tools
step "tools   uboot-mp2 oneshot.sh dry-run matrix and replays" driver/tools/uboot-mp2/oneshot_selftest.sh
scope tools
step "tools   mp2_uboot_console.py: typed one-shot and phase scan" python3 -I tools/mp2_uboot_console.py --self-test
# the DK U-Boot run's record and note checks: each runs its own synthetic
# cases (57 checks; 19 cases). Not named *selftest.*, so no automatic row.
scope tools
step "tools   mp2_uboot_record_check.py --self-test (a DK U-Boot run record's evidence)" python3 -I tools/mp2_uboot_record_check.py --self-test
scope tools
step "tools   mp2_uboot_note_check.py --self-test (the note's Board run section)" python3 -I tools/mp2_uboot_note_check.py --self-test
scope tools
step "tools   uboot_env.py on the DK's environment layout" python3 -I tools/uboot_env_mp2_selftest.py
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
  if printf '%s\n' "$out" | grep -q '^run.sh: skip:'; then
    # run_row reads the marker only when the row's command fails (as
    # v3d71_checks): with `return 0` the skip was counted ok.
    : > "$ROWS/$ROW_SEQ.gap"
    return 77
  fi
  printf '%s\n' "$out" | grep -Eq '^run.sh: [0-9]+ ok, 0 failed' || {
    echo "uboot-mp2 qemu: no 'run.sh: N ok, 0 failed' line"
    return 1
  }
}
scope tools
step "tools   uboot-mp2 qemu: DK one-shot scripts in U-Boot v2023.10 (skip is a gap)" mp2_qemu_row
# The board lock every board runner takes (driver/tools/kexec-zephyr/
# board_lock.sh), without a board: a second taker refuses at once and names
# the holder's pid and script, and nanopc-t6.sh sources it with LOCK_WAIT 0
# (a jump never waits onto a later session); who_remote.sh, the runner's
# check for remote sessions on the board, leaves out the ssh command it runs
# in and names every other. Every check line of the script must run.
scope tools drivers
step "tools   board_lock.sh: a refusal names the holder; nanopc-t6.sh never waits" \
  driver/tools/kexec-zephyr/board_lock_selftest.sh
# tools/release/make-snapshot.py, the snapshot tool of the public repository
# (#1606 step 7), against a throwaway fixture repository: the snapshot is one
# root commit with no parent, the exclusions are out of its tree and of its
# working tree, the kept paths equal the revision's byte for byte (paths,
# modes and blob ids), author, date and hash come from the arguments or the
# environment with no host identity in the commit, and the refusals: a dirty
# source, a missing revision, a non-empty outdir, a malformed or stale list,
# a kept gitlink. 39 checks, pinned in the script (about 1 s). It writes
# nothing outside its temporary directory, so it runs beside the other rows.
scope tools
step "tools   make-snapshot.py: one root commit, exclusions, refusals" \
  python3 -I tools/release/make-snapshot.py --self-test
# The judge of a NanoPC-T6 record (driver/tools/kexec-zephyr/t6-verdict.sh,
# what nanopc-t6.sh's record is read with), without a board: the predicted
# records in testdata/ pass, and each altered record (a line missing, a value
# off, a stop line) gets its exit code, verdict line and per-line counts.
# About 11 s. No input key: it runs every time, as the row above.
scope drivers
step "tools   t6-verdict.sh: the predicted records pass, each altered record is named" \
  driver/tools/kexec-zephyr/t6-verdict-test.sh
# The i.MX8MP board layer's host model (docs/notes/imx8mp-frame-floor.md,
# "Waits per swap"): the latch thread and yakogl_zephyr_wait_vblank on cc and
# pthreads, about 2 s. It reads the host/ directory and the three board
# files it compiles; the host C compiler is the one tool. Its threads run on
# a simulated clock (host/sim_kernel.c), so the load of the host does not
# change its numbers and it runs next to the other rows. Headers it also reads
# (the rest of board/include, board/common, include/) are not in the key.
scope drivers
rowkey key_host_cc_row driver/zephyr/lib/board/imx8mp/host driver/zephyr/lib/board/imx8mp/board_imx8mp.c \
  driver/zephyr/lib/board/include/yakogl_board.h driver/zephyr/lib/board/common/board_internal.h
step "host    imx8mp latch model: waits per swap" driver/zephyr/lib/board/imx8mp/host/run.sh
# The glmark2 image's PERF page (src/gm_perf_page.h) packed on the host and
# decoded by `yakogl-tools record`, which run.sh builds with cargo when
# YAKOGL_TOOLS is unset, so the toolchain and the tool's crate are in the key.
scope drivers samples toolscrate
rowkey key_perf_page_row driver/samples/zephyr/glmark2/host driver/samples/zephyr/glmark2/src/gm_perf_page.h \
  driver/zephyr/lib/board/include/yakogl_record.h driver/rust/src/board/record.rs
step "host    glmark2 PERF page: packed and decoded by yakogl-tools record" \
  driver/samples/zephyr/glmark2/host/run.sh
# The map --changed selects rows by, pinned path by path, and the plans of
# a docs, a V3D, a gl_test and a shared-layer change.
scope tools local
step "tools   check.sh --changed: the path-to-scope map and four plans" tools/check_scope_selftest.sh
# cargo_test's cache: a recorded binary is skipped, a new key runs it again,
# a failing binary is named and never recorded.
# It writes probe files into the checkout, so it runs alone (w:tree).
uses w:tree
step "tools   check.sh test cache: record, skip, run again on a new key" tools/check_testcache_selftest.sh
# The row pool (--jobs): the same log with one job and four, and a lane
# that orders a writer before its reader.
step "tools   check.sh --jobs: the log in order, the counts, a lane" tools/check_pool_selftest.sh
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
    { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked|left|right' | head -20; return 1; }
  printf '%s\n' "$out" | grep -E '^test result'
  for t in "${MALI_CSFFW_TESTS[@]}"; do
    printf '%s\n' "$out" | grep -qxF "test $t ... ok" || { echo "firmware test did not run and pass: $t"; return 1; }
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
    grep -E 'error:|Error ' "$log" | head -20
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
  for s in bs2_payload_start bs2_count_run bs2_count_back yd_wdog32_arm verdin_imx95_reset; do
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
# (ip::wdog32's yd_wdog32_arm) linked, and no "STUB:" line about the watchdog;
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
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_arm$' ||
    { echo "zephyr.elf does not link yd_wdog32_arm (WDOG3's arming)"; return 1; }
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
# glue (yd_wdog32_arm linked, "board: watchdog armed" once) and its probe's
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
    nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_arm$' ||
      { echo "$name: zephyr.elf does not link yd_wdog32_arm (WDOG3's arming)"; return 1; }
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
# its row and code-byte counts and those of two applications' sublists
# (femtovg; gl_test's ES 1.00 build) are tests/fixtures/precompile_counts.txt's,
# and it compiles against the library. Measured on a warm tree, the tool's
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
# (tools/shaders), the pinned counts and the refusal lists
# (tests/fixtures/precompile_*, online_refused_*). Not in the key: the commit
# and `git status`, which the tool writes into the table as its mark. `--verify`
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
  key_toolchain && key_tree tools/precompile/prove.sh tools/shaders \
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
    scope "$(config_scopes "$f")" precompile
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
step "test    $V3D_CONFIG (tests/shaderc71_clamp.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_clamp
step "test    $V3D_CONFIG (tests/shaderc71_count_bounds.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_count_bounds
step "test    $V3D_CONFIG (tests/shaderc71_deqp_repro.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_deqp_repro
step "test    $V3D_CONFIG (tests/shaderc71_determinism.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_determinism
step "test    $V3D_CONFIG (tests/shaderc71_fs_builtins.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_fs_builtins
step "test    $V3D_CONFIG (tests/shaderc71_limits.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_limits
step "test    $V3D_CONFIG (tests/shaderc71_lists.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_lists
step "test    $V3D_CONFIG (tests/shaderc71_malformed.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_malformed
step "test    $V3D_CONFIG (tests/shaderc71_mali_testdata.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_mali_testdata
step "test    $V3D_CONFIG (tests/shaderc71_prims.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_prims
step "test    $V3D_CONFIG (tests/shaderc71_ref_tables.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_ref_tables
step "test    $V3D_CONFIG (tests/shaderc71_tree_corpus.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test shaderc71_tree_corpus

# driver/rust/src/soc/imx8mp/regs.rs is generated from NXP's BSD-3 hal_nxp
# headers (tools/hal-nxp/gen_regs.py), never edited: regenerate and compare.
# The generator itself refuses inputs whose sha256 is not the pinned one (hal_nxp
# 1e91007b), so a different hal_nxp fails here rather than drifting silently.
# HAL_NXP_DIR is the hal_nxp checkout (Zephyr's modules/hal/nxp); without one
# the row is a gap.
hal_nxp_dir=${HAL_NXP_DIR:-$HOME/com/github/zephyrproject-rtos/modules/hal/nxp}
if command -v python3 >/dev/null 2>&1; then
  scope vivante tools
  step "tools   hal-nxp gen_regs self-test" python3 tools/hal-nxp/gen_regs.py --self-test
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
  # driver/rust/src/soc/am62p/ti_pr114866.rs: the four D-PHY / DSI facts the
  # AM62Px TRM does not state, generated from TI's Zephyr driver vendored
  # unmodified in third_party/zephyr-pr114866-2026-07-29-2473da6b (the
  # generator refuses a file whose sha256 is not the pinned one).
  scope pvr drivers
  step "gen     driver/rust am62p ti_pr114866.rs == gen_dphy_data.py on third_party" \
    python3 tools/ti-zephyr/gen_dphy_data.py --check
  # driver/compat/pvr_rgx_core.h spells out every feature, erratum and value of
  # the vendored DDK's rgx_bvnc_defs_km.h for the rgxlayer pins; generated.
  scope pvr
  step "gen     driver/compat/pvr_rgx_core.h == gen_rgx_core.py" python3 tools/pvr/gen_rgx_core.py --check
fi

summary
