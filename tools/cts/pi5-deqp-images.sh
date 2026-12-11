#!/bin/sh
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
# Exit status: whatever deqp-tree-images.sh returns, except that a LABEL the
# table has no "# image <LABEL>:" block for is refused here, before anything
# is listed or built: "pi5-deqp-images: unknown image label NAME" (and the
# labels the table has) on stderr, exit 2 (the status deqp-tree-images.sh's
# own refusals use).
dry=
[ "${1:-}" = --dry-run ] && { dry=--dry-run; shift; }
if [ $# -ge 3 ] && [ -f "$1" ]; then
	have=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$1")
	tbl=$1
	img=$2
	shift 2
	for l in "$@"; do
		if ! grep -qxF -- "$l" <<EOF
$have
EOF
		then
			echo "pi5-deqp-images: unknown image label $l (the table has: $(echo $have))" >&2
			exit 2
		fi
	done
	set -- "$tbl" "$img" "$@"
fi
exec "$(dirname "$0")/deqp-tree-images.sh" rpi_5 $dry "$@"
