#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# driver/src/pvr/generated/csbgen/rogue/ is what Mesa's csbgen makes from
# the vendored XML, byte for byte, with the command of Mesa's
# src/imagination/csbgen/rogue/meson.build; every header there has its XML.
# gate-row: row: gen     driver/src/pvr/generated == Mesa's csbgen on third_party
# gate-row: run: tools/gate/rows/pvr-generated.sh
# gate-row: scope: pvr
# gate-row: reads: driver/src/pvr/generated/csbgen/**
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/gen_pack_header.py
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/rogue/*.xml
set -u
m=third_party/mesa-26.2.1/src/imagination/csbgen
g=driver/src/pvr/generated/csbgen/rogue
for h in "$g"/*.h; do
  n=$(basename "$h" .h)
  PYTHONDONTWRITEBYTECODE=1 python3 "$m/gen_pack_header.py" "$m/rogue/$n.xml" | cmp - "$h" || exit 1
done
