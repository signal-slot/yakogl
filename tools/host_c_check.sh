#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A host C check of the gate: build one program, run it, and require its
# result line.
#
#   tools/host_c_check.sh [--drop <regex>] <program> <cc> <cc arguments...>
#
# <cc arguments> build <program> (the script adds `-o <program>` and makes
# its directory). The program must exit 0 and print the line
# `<name>: N checks run (planned N), 0 failed`, <name> being the program's
# file name: a program that stopped before its count, or ran fewer checks
# than it planned, fails the row even with exit 0. On a failure the last 20
# lines of its output are printed, without the lines --drop matches (a
# check's own `ok` lines). The rows that run it are in the check.rows files
# beside the programs (tools/v3d, tools/pvr, tools/osal, tools/gc, ...).
set -u
drop='^$'
if [ "${1-}" = --drop ]; then
  drop=${2:?usage: tools/host_c_check.sh [--drop <regex>] <program> <cc> <cc arguments...>}
  shift 2
fi
[ $# -ge 2 ] || { echo "usage: tools/host_c_check.sh [--drop <regex>] <program> <cc> <cc arguments...>" >&2; exit 2; }
prog=$1
name=${prog##*/}
shift
mkdir -p "$(dirname "$prog")" || exit 1
"$@" -o "$prog" || exit 1
out=$("$prog") || { printf '%s\n' "$out" | grep -vE "$drop" | tail -20; exit 1; }
printf '%s\n' "$out" | grep -qE "^$name: ([0-9]+) checks run \\(planned \\1\\), 0 failed\$" || {
  echo "$name exited 0 without its result line"
  exit 1
}
