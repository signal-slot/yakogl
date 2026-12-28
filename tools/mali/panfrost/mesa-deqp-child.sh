#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Mesa's own dEQP result on pf_deqp's board (README.md, "Mesa's own
# result"): the child pf_deqp runs instead of its own when PF_DEQP_CHILD names
# this file. It runs the stock dEQP program beside it (deqp-gles3, or
# $MESA_DEQP; tools/cts/mali-deqp-build.sh --module gles3) with the arguments
# pf_deqp gives, over the system's EGL and GLES libraries, headless, and turns
# dEQP's own two lines a case
#
#   Test case 'dEQP-GLES3...'..
#     Pass (Pass)
#
# into the lines pf_deqp reads, so the results file, the resuming, the
# timeout and the Lost verdicts are the same as for our library. The counts
# (refusals, lost work, job faults) are 0: only our library has them.
#
#   PF_DEQP_CHILD=$PWD/mesa-deqp-child.sh ./pf_deqp --results mesa.tsv
set -uo pipefail
[ "${1:-}" = --deqp ] || { echo "mesa-deqp-child: pf_deqp's child: the first argument is --deqp" >&2; exit 2; }
shift
exe=${MESA_DEQP:-$(cd "$(dirname "$0")" && pwd)/deqp-gles3}
export EGL_PLATFORM=${EGL_PLATFORM:-surfaceless}
# Our library has the one config, RGBA8888 with D24S8. Mesa has many, and dEQP
# left to choose takes one of another colour format: every case that compares
# alpha then fails on the config, not on the driver.
config=${MESA_DEQP_CONFIG:-rgba8888d24s8ms0}
start="^Test case '(.*)'\.\.$"
result='^  ([A-Za-z]+) \((.*)\)$'
# bash's own read, not awk: Debian's mawk holds a pipe's lines until its
# buffer is full, and pf_deqp times each case by its line
stdbuf -oL -eL "$exe" "$@" --deqp-gl-config-name="$config" 2>&1 | {
	c=
	while IFS= read -r l; do
		printf '%s\n' "$l"
		if [[ $l =~ $start ]]; then
			c=${BASH_REMATCH[1]}
			printf 'pf_deqp: case-start %s\n' "$c"
		elif [ -n "$c" ] && [[ $l =~ $result ]]; then
			printf 'pf_deqp: case-end\t%s\t%s\t%s\t0\t0\t0\t0\t-\t-\n' "$c" "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]//$'\t'/ }"
			c=
		fi
	done
}
