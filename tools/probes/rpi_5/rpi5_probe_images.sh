#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# rpi5_probe_images.sh: every Zephyr image under tools/probes/rpi_5/ (each
# directory with a CMakeLists.txt and a prj.conf, whichever probes are there:
# no fixed list; common/ has neither file), built for rpi_5 with -Werror on
# our C files (tools/zephyr_image.sh). One row for all of them, so a new
# probe needs no new row; the row is in check.rows beside this script.
set -u
cd "$(dirname "$0")/../../.." || exit 2
n=0
for d in tools/probes/rpi_5/*/; do
  d=${d%/}
  [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
  name=${d##*/}
  tools/zephyr_image.sh rpi_5 "$d" "rpi_5-$name" || { s=$?; echo "rpi_5 probe $name did not build"; exit $s; }
  n=$((n + 1))
done
[ "$n" -gt 0 ] || { echo "no rpi_5 probe image under tools/probes/rpi_5/"; exit 1; }
