#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# run-deqp-tests.sh: run the tests/mali_deqp_*.rs host tests, each with the
# feature set its header names (docs/notes/mali-deqp-tests-runner.md).
#
# Every such file's leading comment block holds the line
#   //! cargo test <flags> --test <name>
# The flags of that line are the file's feature set. Files with the same
# flags run in one `cargo test <flags> --test a --test b ...`.
#
# usage: tools/mali/run-deqp-tests.sh [--list] [--include-ignored]
#                                     [--only <glob>]...
#   --list             print the planned invocations, run nothing
#   --include-ignored  pass `-- --include-ignored` to the test binaries
#   --only <glob>      only the files whose path (tests/x.rs) or base name
#                      (x.rs) matches <glob>; repeatable
#
# The last line is `N groups, M tests files, K failed`, where K counts the
# groups that failed and the files without a feature-set header. The exit
# code is 0 when K is 0, 1 otherwise, 2 for a usage error.
set -u

die_usage() {
  echo "run-deqp-tests: $1" >&2
  echo "usage: $0 [--list] [--include-ignored] [--only <glob>]..." >&2
  exit 2
}

list=0
ignored=0
only=()
while [ $# -gt 0 ]; do
  case "$1" in
    --list) list=1 ;;
    --include-ignored) ignored=1 ;;
    --only)
      [ $# -ge 2 ] || die_usage "--only needs a glob"
      only+=("$2")
      shift
      ;;
    --only=*) only+=("${1#--only=}") ;;
    -h | --help)
      sed -n '5,22p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) die_usage "unknown argument '$1'" ;;
  esac
  shift
done

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd) || exit 2
cd "$root" || exit 2

# selected <path>: 0 when no --only was given or one of the globs matches.
selected() {
  local g
  [ ${#only[@]} -eq 0 ] && return 0
  for g in "${only[@]}"; do
    # shellcheck disable=SC2053  # $g is a pattern on purpose
    if [[ $1 == $g || ${1##*/} == $g || ./$1 == $g ]]; then
      return 0
    fi
  done
  return 1
}

# header_flags <file>: print the flags of the file's
# `//! cargo test <flags> --test <name>` line, read from the leading comment
# block only (blank lines and // lines; the first other line ends it).
# Returns 1 when there is no such line or it names no flags.
header_flags() {
  local line flags words
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      '' | //*) ;;
      *) break ;;
    esac
    case "$line" in
      //*'cargo test '*' --test '*)
        flags=${line#*cargo test }
        flags=${flags%% --test *}
        # squeeze runs of blanks to one space
        read -r -a words <<<"$flags"
        [ ${#words[@]} -gt 0 ] || return 1
        echo "${words[*]}"
        return 0
        ;;
    esac
  done <"$1"
  return 1
}

files=()
for f in tests/mali_deqp_*.rs; do
  [ -e "$f" ] || continue
  selected "$f" && files+=("$f")
done
if [ ${#files[@]} -eq 0 ]; then
  echo "run-deqp-tests: no tests/mali_deqp_*.rs file matches" >&2
  echo "0 groups, 0 tests files, 1 failed"
  exit 1
fi

failed=0
nfiles=0
keys=()            # the distinct flag strings, in first-seen order
declare -A tests=() # flags -> " --test a --test b ..."
for f in "${files[@]}"; do
  nfiles=$((nfiles + 1))
  if ! flags=$(header_flags "$f"); then
    echo "run-deqp-tests: $f: no feature-set header" \
      "(expected '//! cargo test <flags> --test $(basename "$f" .rs)')" >&2
    failed=$((failed + 1))
    continue
  fi
  if [ -z "${tests[$flags]+set}" ]; then
    keys+=("$flags")
    tests[$flags]=""
  fi
  tests[$flags]+=" --test $(basename "$f" .rs)"
done

groups=0
for flags in "${keys[@]}"; do
  groups=$((groups + 1))
  read -r -a cmd <<<"cargo test $flags${tests[$flags]}"
  [ $ignored -eq 1 ] && cmd+=(-- --include-ignored)
  if [ $list -eq 1 ]; then
    echo "${cmd[*]}"
    continue
  fi
  echo "run-deqp-tests: group $groups: ${cmd[*]}" >&2
  if ! "${cmd[@]}"; then
    echo "run-deqp-tests: group $groups FAILED: ${cmd[*]}" >&2
    failed=$((failed + 1))
  fi
done

echo "$groups groups, $nfiles tests files, $failed failed"
[ $failed -eq 0 ]
