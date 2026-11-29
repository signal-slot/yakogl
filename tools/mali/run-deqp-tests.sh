#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# run-deqp-tests.sh - run every tests/mali_deqp_*.rs with the feature set
# named in its header.
#
# Usage: tools/mali/run-deqp-tests.sh [--list] [--include-ignored]
#                                     [--only <glob>]...
#
# The header of each test file has a line `//! cargo test <cargo flags>
# --test <name>`; the flags before `--test` are its feature set. Files with
# the same flags run in one `cargo test <flags> --test a --test b ...`.
# --only restricts to files matching the glob (repeatable; matched against
# the path as `tests/<file>.rs` or the bare file name).
# --list prints the invocations and runs nothing. --include-ignored is passed
# through (`-- --include-ignored`).
# Exit: 0 all groups pass; 1 a group failed or a file has no header; 2 usage.
# Last line: `N groups, M tests files, K failed`.
# See docs/notes/mali-deqp-tests-runner.md.
set -u

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
list=0
ignored=0
only=()
while [ $# -gt 0 ]; do
    case $1 in
    --list) list=1 ;;
    --include-ignored) ignored=1 ;;
    --only)
        [ $# -ge 2 ] || { echo "--only needs a glob" >&2; exit 2; }
        only+=("$2")
        shift
        ;;
    -h | --help)
        sed -n '5,18p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

cd "$root" || exit 2

declare -A group_tests=()
group_order=()
nfiles=0
bad=0
for f in tests/mali_deqp_*.rs; do
    [ -e "$f" ] || continue
    if [ ${#only[@]} -gt 0 ]; then
        hit=0
        for g in "${only[@]}"; do
            # shellcheck disable=SC2254
            case $f in $g | */$g) hit=1 ;; esac
            # shellcheck disable=SC2254
            case ${f##*/} in $g) hit=1 ;; esac
        done
        [ $hit -eq 1 ] || continue
    fi
    nfiles=$((nfiles + 1))
    name=${f##*/}
    name=${name%.rs}
    # First header line `//! cargo test <flags> --test <name>`.
    line=$(grep -m1 -E '^//![[:space:]]+cargo test[[:space:]]' "$f")
    flags=${line#*cargo test}
    flags=${flags%% --test *}
    flags=$(echo "$flags" | xargs)
    if [ -z "$line" ] || [ -z "$flags" ]; then
        echo "error: $f: no feature-set header ('//! cargo test <flags> --test $name')" >&2
        bad=$((bad + 1))
        continue
    fi
    if [ -z "${group_tests[$flags]+x}" ]; then
        group_order+=("$flags")
        group_tests[$flags]=""
    fi
    group_tests[$flags]+=" --test $name"
done

if [ $nfiles -eq 0 ]; then
    echo "error: no tests/mali_deqp_*.rs file matches" >&2
    exit 2
fi

failed=$bad
extra=()
[ $ignored -eq 1 ] && extra=(-- --include-ignored)
for flags in "${group_order[@]}"; do
    # shellcheck disable=SC2206
    args=($flags ${group_tests[$flags]})
    if [ $list -eq 1 ]; then
        echo "cargo test ${args[*]}${extra[*]:+ ${extra[*]}}"
        continue
    fi
    echo "+ cargo test ${args[*]}${extra[*]:+ ${extra[*]}}"
    cargo test "${args[@]}" "${extra[@]}" || failed=$((failed + 1))
done

echo "${#group_order[@]} groups, $nfiles tests files, $failed failed"
[ $failed -eq 0 ]
