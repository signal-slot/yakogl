#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gen_check.sh: driver/src/pvr/generated/csbgen/rogue/ is what Mesa's csbgen
# makes from the vendored XML, byte for byte, with the command of Mesa's
# src/imagination/csbgen/rogue/meson.build; every header there has its XML.
# The gate's row is in check.rows here.
set -u
cd "$(dirname "$0")/../../.." || exit 2
export PYTHONDONTWRITEBYTECODE=1
m=third_party/mesa-26.2.1/src/imagination/csbgen g=driver/src/pvr/generated/csbgen/rogue
for h in "$g"/*.h; do
  n=$(basename "$h" .h)
  python3 "$m/gen_pack_header.py" "$m/rogue/$n.xml" | cmp - "$h" || exit 1
done
