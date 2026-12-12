# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The rows of the Mali-G610 library whose command is a function of the
# gate: its feature set, the tests of the library by name with the
# failures the gate knows (tools/mali/gate.env), and the test row judged by
# its own summary. A part of tools/check.sh, loaded among its rows.

# The NanoPC-T6's Mali-G610 (`gpu-mali`): its backend builds each frame in
# the OSAL's buffers and submits it through the Mali OSAL interface
# (src/core/osal/mali.rs; on the host, a mock of it), and its shader back end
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
# mali_lib_tests, the row below. The Mali tests are in more than one test
# binary: the library's and those of its parts that are crates of their own
# (docs/notes/crate-split-plan.md). The row groups MALI_TEST_SOURCES by the
# package that holds each entry, the nearest Cargo.toml above it (the root's
# is the library), and runs each package's `--lib` binary once with the
# row's filters: the tests that passed must be the tests the package's
# entries declare. A directory under an entry that has a Cargo.toml is a
# package of its own too (declared_tests leaves it out of the entry): its
# binary runs whole, its directory its declared source. An entry
# `<package directory>:<source>` is a source compiled into that package's
# binary from outside its directory. A package that has
# the features of the Mali set is built with them, one that reads none
# without; the library is named by no `-p`, so its binary is built where the
# set's tests/ rows build theirs.
mali_lib_tests() {
  local out s d m pkg bad=0
  local -A sources=()
  local -a order=() args
  [ "${#MALI_TEST_SOURCES[@]}" -gt 0 ] ||
    { echo "no MALI_TEST_SOURCES: $MALI_GATE_ENV is missing or does not set it"; return 1; }
  for s in "${MALI_TEST_SOURCES[@]}"; do
    case "$s" in
    *:*) d=${s%%:*} s=${s#*:} ;;
    *)
      d=${s%%#*}
      [ -d "$d" ] || d=$(dirname "$d")
      while [ "$d" != . ] && [ ! -e "$d/Cargo.toml" ]; do d=$(dirname "$d"); done
      ;;
    esac
    [ -n "${sources[$d]+x}" ] || order+=("$d")
    sources[$d]+=" $s"
    [ -d "$s" ] || continue
    while IFS= read -r m; do
      d=${m%/Cargo.toml}
      [ -n "${sources[$d]+x}" ] || order+=("$d")
      sources[$d]=" $d"
    done < <(find "$s" -mindepth 2 -name Cargo.toml | LC_ALL=C sort)
  done
  for d in "${order[@]}"; do
    pkg=$(sed -n 's/^name = "\([^"]*\)"$/\1/p' "$d/Cargo.toml" | head -1)
    [ -n "$pkg" ] || { echo "$d/Cargo.toml: no package name"; bad=1; continue; }
    args=()
    [ "$d" = . ] || args=(-p "$pkg")
    ! grep -q '^host-test = ' "$d/Cargo.toml" || args+=(--no-default-features --features "$MALI_CONFIG")
    args+=(--lib)
    [ "${sources[$d]}" = " $d" ] || args+=(mali:: the_triangle_sample_shaders_build_on_the_mali)
    out=$(cargo_test --libtest --no-fail-fast "${args[@]}" 2>&1) ||
      { printf '%s\n' "$out" | grep -E '^test result|FAILED|panicked' | head -20; bad=1; continue; }
    printf '%s\n' "$out" | grep -E '^test result' | sed "s/^/$pkg: /"
    # shellcheck disable=SC2086  # the sources are words
    printf '%s\n' "$out" | tests_as_declared ${sources[$d]} ||
      { echo "the tests of $pkg that passed are not the tests declared in${sources[$d]} ($MALI_GATE_ENV)"; bad=1; }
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
# cargo_test_judged <judge> -- <cargo_test arguments>: the tests run as
# cargo_test runs them, and the judge decides the row: it reads their whole
# output (libtest's lines) on stdin and cargo_test's status in
# CARGO_TEST_STATUS, and its output and status are the row's. The judge is
# a row's script (tools/gate/rows/), whose header declares the row with
# this command: what the row requires beyond the tests passing (tests by
# name, a count, the ignored ones listed) is in that script. The row's
# notes (fd 3) are the judge's too.
cargo_test_judged() {
  local judge=$1 out status
  [ "${2-}" = -- ] || { echo "cargo_test_judged: usage: <judge> -- <cargo_test arguments>"; return 2; }
  shift 2
  out=$(cargo_test --libtest "$@" 2>&1)
  status=$?
  printf '%s\n' "$out" | CARGO_TEST_STATUS=$status "$judge"
}
