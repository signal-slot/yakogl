#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# run-deqp-tests.sh: run the host tests of the tests/mali_deqp_* targets, each
# with the feature set its header names (docs/notes/mali-deqp-tests-runner.md).
#
# Left out: a mali_deqp_*.rs module of another directory target, as those of
# tests/mali_snir/ (mali_deqp_matched_b2, mali_deqp_opform2 and
# mali_deqp_snir_bodies when this was written). Run one with the command its
# header names.
#
# A test target is a single file, tests/mali_deqp_<name>.rs, or a directory,
# tests/mali_deqp_<group>/main.rs with the modules mali_deqp_<name>.rs beside
# it (a test of a module is named mali_deqp_<name>::<test> in that binary).
#
# Every such file's (a directory's main.rs's) leading comment block holds
#   //! cargo test <flags> --test <name>
# The flags of that line are the target's feature set. Targets with the same
# flags run in one `cargo test <flags> --test a --test b ...`. A directory of
# which --only picks only some modules runs in an invocation of its own,
# `... --test <group> -- mali_deqp_<name>:: ...`.
#
# usage: tools/mali/run-deqp-tests.sh [--list] [--include-ignored]
#                                     [--only <glob>]...
#   --list             print the planned invocations, run nothing
#   --include-ignored  pass `-- --include-ignored` to the test binaries
#   --only <glob>      only the files whose path (tests/x.rs) or base name
#                      (x.rs) matches <glob>; repeatable. A directory is
#                      matched as <group> or tests/<group>/main.rs (all its
#                      modules); a module as x.rs, tests/x.rs or
#                      tests/<group>/x.rs. For a directory and its modules
#                      the <glob> names every / of the path: * stands for none
#
# The last line is `N groups, M tests files, K failed`, where N counts the
# invocations, M the single files and modules, and K the invocations that
# failed and the targets without a feature-set header. The exit code is 0
# when K is 0, 1 otherwise, 2 for a usage error.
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
      sed -n '/^# run-deqp-tests.sh:/,/^set -u/{/^set -u/!p;}' "$0" | sed 's/^# \{0,1\}//'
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

# named <path>...: selected, for a directory and its modules: a glob has to
# have as many / as the path it matches (a * of [[ == ]] also matches /, so
# tests/mali_deqp_g*.rs would match every main.rs of a mali_deqp_g... group).
named() {
  local g p gs ps
  [ ${#only[@]} -eq 0 ] && return 0
  for g in "${only[@]}"; do
    g=${g#./}
    gs=${g//[^\/]/}
    for p in "$@"; do
      ps=${p//[^\/]/}
      # shellcheck disable=SC2053  # $g is a pattern on purpose
      [[ ${#gs} -eq ${#ps} && $p == $g ]] && return 0
    done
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

files=()              # the selected targets' files: x.rs or <group>/main.rs
declare -A count=()   # file -> the single files or modules it stands for
declare -A filters=() # <group>/main.rs picked in part -> " mali_deqp_a:: ..."
for f in tests/mali_deqp_*.rs; do
  [ -f "$f" ] || continue
  selected "$f" || continue
  files+=("$f")
  count[$f]=1
done
for f in tests/mali_deqp_*/main.rs; do
  [ -f "$f" ] || continue
  d=${f%/main.rs}
  g=${d##*/}
  all=0
  picked=()
  for m in "$d"/mali_deqp_*.rs; do
    [ -f "$m" ] || continue
    all=$((all + 1))
    b=${m##*/}
    named "$m" "$b" "tests/$b" && picked+=("${b%.rs}::")
  done
  if named "$g" "$g/" "$d" "$d/" "$f" || { [ $all -gt 0 ] && [ ${#picked[@]} -eq $all ]; }; then
    count[$f]=$((all > 0 ? all : 1))
  elif [ ${#picked[@]} -gt 0 ]; then
    count[$f]=${#picked[@]}
    filters[$f]=" ${picked[*]}"
  else
    continue
  fi
  files+=("$f")
done
if [ ${#files[@]} -eq 0 ]; then
  echo "run-deqp-tests: no tests/mali_deqp_* target or module of one matches" \
    "(mali_deqp_*.rs modules of other directory targets are left out)" >&2
  echo "0 groups, 0 tests files, 1 failed"
  exit 1
fi

failed=0
nfiles=0
keys=()            # the distinct flag strings, in first-seen order
declare -A tests=() # flags -> " --test a --test b ..."
partial=()         # the invocations of directories picked in part
for f in "${files[@]}"; do
  nfiles=$((nfiles + count[$f]))
  name=${f%/main.rs}
  name=$(basename "$name" .rs)
  if ! flags=$(header_flags "$f"); then
    echo "run-deqp-tests: $f: no feature-set header" \
      "(expected '//! cargo test <flags> --test $name')" >&2
    failed=$((failed + 1))
    continue
  fi
  if [ -n "${filters[$f]-}" ]; then
    partial+=("cargo test $flags --test $name --${filters[$f]}")
    continue
  fi
  if [ -z "${tests[$flags]+set}" ]; then
    keys+=("$flags")
    tests[$flags]=""
  fi
  tests[$flags]+=" --test $name"
done

invocations=()
for flags in "${keys[@]}"; do
  invocations+=("cargo test $flags${tests[$flags]}")
done
invocations+=("${partial[@]}")

groups=0
for line in "${invocations[@]}"; do
  groups=$((groups + 1))
  read -r -a cmd <<<"$line"
  if [ $ignored -eq 1 ]; then
    [[ $line == *' -- '* ]] || cmd+=(--)
    cmd+=(--include-ignored)
  fi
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
