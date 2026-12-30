#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# deqp-defect-audit.sh: classify every tests/mali_deqp_*.rs test, ignored ones
# included, one process per test.
#
# A test target is a single file, tests/mali_deqp_<name>.rs, or a directory,
# tests/mali_deqp_<group>/main.rs with the modules mali_deqp_<name>.rs beside
# it. A test of a module is mali_deqp_<name>::<test> in that binary and is
# reported so, as the single file was; a test of main.rs itself is
# <group>::<test>.
#
# tools/mali/run-deqp-tests.sh --include-ignored runs whole binaries and a
# binary's run ends at its first failure; this script builds the binaries
# once and runs each test alone, so every test gets its own class:
#
#   pass     the test passed
#   refused  the panic says 'the pair is refused' or 'refused:' (the online
#            compiler's refusal text is the third column)
#   differs  the panic says 'differs from its reference'
#   crash    another panic, a signal, or the test did not run at all
#   hang     killed by the timeout
#
# Build: cargo test --no-default-features --features
#   host-test,gpu-mali,shaderc-online,no-shader-table --test <each target>
#   --no-run --message-format=json (output in the cargo target dir). Each
# test then runs as `<bin> --exact <test> --include-ignored --test-threads 1`
# under `timeout -s KILL <secs>`, N at a time. Temp files go to $TMPDIR.
#
# usage: tools/mali/deqp-defect-audit.sh [--jobs N] [--timeout SECS]
#                                        [--only <glob>]... [TEST]...
#   --jobs N        tests in parallel (default 4)
#   --timeout SECS  per-test limit (default 180)
#   --only <glob>   only the test files or modules whose base name (x.rs or x)
#                   matches, or every module of the directory <group> matches
#   --diffs DIR     also write the full output (the panic text with the word
#                   diff) of each differs, crash and hang test to
#                   DIR/<file or module>::<test>.txt during the same run (DIR is created)
#   TEST            only these tests, by name (`name`, `file::name` or
#                   `module::name`); default: every test of the selected files
#
# Cargo target dir: CARGO_TARGET_DIR when the caller sets it; else
# <worktree>/target/deqp-defect-audit, so two worktrees never share test
# binaries (cargo keeps the first worktree's binaries when the metadata hash
# is equal and the target dir is shared).
#
# stdout: a TSV line `test<TAB>class<TAB>text` per test (test is
# `file::name` or `module::name`), sorted. stderr: a per-class summary. Exit 0 when the audit
# ran, whatever the classes; 2 for a usage error or a failed build.
#
# Internal modes (the self-test uses them, no cargo):
#   --classify STATUS OUTFILE   print `class<TAB>text` for a test run that
#                               ended with exit STATUS and printed OUTFILE
set -u

FEATURES=host-test,gpu-mali,shaderc-online,no-shader-table

# classify STATUS OUTFILE: print "class<TAB>text".
classify() {
  local status=$1 out=$2 text msg
  case "$status" in
    124 | 137)
      printf 'hang\tkilled after the timeout\n'
      return 0
      ;;
  esac
  if [ "$status" -gt 128 ] 2>/dev/null; then
    printf 'crash\tkilled by signal %s\n' "$((status - 128))"
    return 0
  fi
  # the panic message: the rest of the 'panicked at' line, or (newer Rust)
  # the first non-empty line after it
  msg=$(awk '
    /panicked at/ { sub(/.*panicked at [^ ]*:[0-9]+:[0-9]+:?[ ]*/, ""); if ($0 != "") { print; exit } found = 1; next }
    found && NF { print; exit }' "$out")
  if [ "$status" -eq 0 ]; then
    if grep -q '^running 1 test' "$out"; then
      printf 'pass\t\n'
    else
      printf 'crash\tthe test did not run\n'
    fi
    return 0
  fi
  if [ -z "$msg" ]; then
    printf 'crash\texit %s without a panic message\n' "$status"
    return 0
  fi
  if grep -q 'differs from its reference' "$out"; then
    printf 'differs\t%s\n' "$(oneline "${msg%%: differs from its reference*}")"
  elif [[ $msg == *'the pair is refused: '* ]]; then
    printf 'refused\t%s\n' "$(oneline "${msg#*the pair is refused: }")"
  elif [[ $msg == *'refused: '* ]]; then
    printf 'refused\t%s\n' "$(oneline "${msg#*refused: }")"
  else
    printf 'crash\t%s\n' "$(oneline "$msg")"
  fi
}

# oneline TEXT: one line, tabs and runs of blanks squeezed, 200 characters.
oneline() {
  text=$(printf '%s' "$1" | tr '\t\n' '  ' | tr -s ' ')
  printf '%.200s' "$text"
}

# run_one DIR SECS BIN TEST LABEL: run one test, write DIR/LABEL.tsv.
run_one() {
  local dir=$1 secs=$2 bin=$3 test=$4 label=$5 st res
  timeout -s KILL "$secs" "$bin" --exact "$test" --include-ignored --test-threads 1 \
    >"$dir/$label.out" 2>&1 </dev/null
  st=$?
  res=$(classify "$st" "$dir/$label.out")
  printf '%s\t%s\n' "$label" "$res" >"$dir/$label.tsv"
  # DEFECT_AUDIT_DIFFS (set by --diffs): keep the full text of a defect
  case "$res" in
    differs$'\t'* | crash$'\t'* | hang$'\t'*)
      [ -z "${DEFECT_AUDIT_DIFFS:-}" ] || cp "$dir/$label.out" "$DEFECT_AUDIT_DIFFS/$label.txt"
      ;;
  esac
}

# target_dir ROOT: the cargo target dir: the caller's, else one in the worktree.
target_dir() {
  printf '%s' "${CARGO_TARGET_DIR:-$1/target/deqp-defect-audit}"
}

if [ "${1:-}" = "--classify" ]; then
  [ $# -eq 3 ] || { echo "usage: $0 --classify STATUS OUTFILE" >&2; exit 2; }
  classify "$2" "$3"
  exit 0
fi
if [ "${1:-}" = "--target-dir" ]; then # internal: self-test
  [ $# -eq 2 ] || { echo "usage: $0 --target-dir ROOT" >&2; exit 2; }
  target_dir "$2"
  exit 0
fi
if [ "${1:-}" = "--run-one" ]; then # internal: xargs worker
  shift
  run_one "$@"
  exit 0
fi

die_usage() {
  echo "deqp-defect-audit: $1" >&2
  echo "usage: $0 [--jobs N] [--timeout SECS] [--only <glob>]... [--diffs DIR] [TEST]..." >&2
  exit 2
}

jobs=4
secs=180
only=()
want=()
diffs=
while [ $# -gt 0 ]; do
  case "$1" in
    --jobs) [ $# -ge 2 ] || die_usage "--jobs needs a number"; jobs=$2; shift ;;
    --timeout) [ $# -ge 2 ] || die_usage "--timeout needs seconds"; secs=$2; shift ;;
    --only) [ $# -ge 2 ] || die_usage "--only needs a glob"; only+=("$2"); shift ;;
    --diffs) [ $# -ge 2 ] || die_usage "--diffs needs a directory"; diffs=$2; shift ;;
    -h | --help) sed -n '/^# deqp-defect-audit.sh:/,/^set -u/{/^set -u/!p;}' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) die_usage "unknown argument '$1'" ;;
    *) want+=("$1") ;;
  esac
  shift
done
case "$jobs$secs" in *[!0-9]* | "") die_usage "--jobs and --timeout take whole numbers" ;; esac
[ "$jobs" -ge 1 ] || die_usage "--jobs must be at least 1"

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd) || exit 2
cd "$root" || exit 2
if [ -n "$diffs" ]; then
  mkdir -p "$diffs" || exit 2
  DEFECT_AUDIT_DIFFS=$(cd "$diffs" && pwd) || exit 2
  export DEFECT_AUDIT_DIFFS
fi
CARGO_TARGET_DIR=$(target_dir "$root")
export CARGO_TARGET_DIR
self=$(realpath "${BASH_SOURCE[0]}")

selected() { # base name without .rs
  local g
  [ ${#only[@]} -eq 0 ] && return 0
  for g in "${only[@]}"; do
    # shellcheck disable=SC2053
    [[ $1 == $g || $1.rs == $g ]] && return 0
  done
  return 1
}

args=()
declare -A grouped=() # the targets that are a directory
declare -A part=()    # <group> picked in part -> " mali_deqp_a mali_deqp_b "
for f in tests/mali_deqp_*.rs; do
  [ -f "$f" ] || continue
  b=$(basename "$f" .rs)
  selected "$b" && args+=(--test "$b")
done
for f in tests/mali_deqp_*/main.rs; do
  [ -f "$f" ] || continue
  d=${f%/main.rs}
  g=${d##*/}
  grouped[$g]=1
  all=0
  picked=()
  for m in "$d"/mali_deqp_*.rs; do
    [ -f "$m" ] || continue
    all=$((all + 1))
    b=$(basename "$m" .rs)
    selected "$b" && picked+=("$b")
  done
  if ! selected "$g" && { [ $all -eq 0 ] || [ ${#picked[@]} -ne $all ]; }; then
    [ ${#picked[@]} -gt 0 ] || continue
    part[$g]=" ${picked[*]} "
  fi
  args+=(--test "$g")
done
[ ${#args[@]} -gt 0 ] || { echo "deqp-defect-audit: no tests/mali_deqp_*.rs file matches" >&2; exit 2; }

base=${TMPDIR:-/tmp}
work=$(mktemp -d "$base/deqp-defect-audit-XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT

echo "deqp-defect-audit: building ${#args[@]} test binaries" >&2
if ! cargo test --no-default-features --features "$FEATURES" "${args[@]}" \
  --no-run --message-format=json >"$work/build.json" 2>"$work/build.err"; then
  tail -n 30 "$work/build.err" >&2
  echo "deqp-defect-audit: the build failed" >&2
  exit 2
fi
# `<test name> <executable>` for each mali_deqp test target
python3 -I -c '
import json, sys
for line in open(sys.argv[1]):
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m.get("executable") and \
       "test" in m["target"]["kind"] and m["target"]["name"].startswith("mali_deqp_"):
        print(m["target"]["name"], m["executable"])
' "$work/build.json" | sort -u >"$work/bins"
[ -s "$work/bins" ] || { echo "deqp-defect-audit: the build produced no test binary" >&2; exit 2; }

: >"$work/jobs"
n=0
while read -r name bin; do
  "$bin" --list --include-ignored 2>/dev/null | sed -n 's/: test$//p' |
    while read -r t; do
      label="$name::$t"
      short=$t # the name without its module
      if [ -n "${grouped[$name]-}" ]; then
        mod=
        case "$t" in mali_deqp_*::*) mod=${t%%::*} label=$t short=${t#*::} ;; esac
        if [ -n "${part[$name]-}" ]; then
          [[ -n $mod && ${part[$name]} == *" $mod "* ]] || continue
        fi
      fi
      if [ ${#want[@]} -gt 0 ]; then
        hit=0
        for w in "${want[@]}"; do
          [ "$w" = "$t" ] || [ "$w" = "$short" ] || [ "$w" = "$label" ] ||
            [ "$w" = "$name::$t" ] && hit=1
        done
        [ $hit -eq 1 ] || continue
      fi
      printf '%s\0%s\0%s\0' "$bin" "$t" "$label"
    done
done <"$work/bins" >"$work/jobs"
[ -s "$work/jobs" ] || { echo "deqp-defect-audit: no test matches" >&2; exit 2; }

mkdir -p "$work/out"
xargs -0 -n 3 -P "$jobs" "$self" --run-one "$work/out" "$secs" <"$work/jobs"

# the TSV, sorted by test, and the per-class summary
cat "$work/out"/*.tsv | LC_ALL=C sort
echo "deqp-defect-audit: summary" >&2
cat "$work/out"/*.tsv | cut -f2 | LC_ALL=C sort | uniq -c |
  awk '{ printf "  %-8s %d\n", $2, $1 }' >&2
exit 0
