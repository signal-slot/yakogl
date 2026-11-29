#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Raspberry Pi 5 (V3D 7.1): one image per
# "# image <LABEL>:" block of a table (tools/cts/pi5-full-tree.txt). The
# builder is tools/cts/deqp-tree-images.sh (its header says the arguments and
# the environment); this name gives it the board rpi_5.
#
#   tools/cts/pi5-deqp-images.sh [--dry-run] <table> <img-dir> [LABEL...]
#
# Exit status 2, as the builder's own refusals (usage, no table): a LABEL that
# has no "# image <LABEL>:" block in <table>. The message
# "pi5-deqp-images: no image <LABEL> in <table>" goes to stderr, one line per
# unknown label, before anything is listed or built.
set -u
args=("$@")
[ "${1:-}" = --dry-run ] && shift
if [ $# -gt 2 ] && [ -f "$1" ]; then
	table=$1
	shift 2
	# the label set as deqp-tree-images.sh's images() reads it
	known=" $(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); printf "%s ", l }' "$table")"
	unknown=0
	for l in "$@"; do
		case "$known" in
		*" $l "*) ;;
		*) echo "pi5-deqp-images: no image $l in $table" >&2; unknown=1 ;;
		esac
	done
	[ "$unknown" = 0 ] || exit 2
fi
exec "$(dirname "$0")/deqp-tree-images.sh" rpi_5 ${args[@]+"${args[@]}"}
