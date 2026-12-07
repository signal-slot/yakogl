#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gen_check.sh: driver/src/v3d/generated/ is what Mesa's own generators make
# from the vendored inputs, byte for byte, with the commands of Mesa's meson
# files (v3d_cl.h, v3d_tiling_mesa.c here); u_format_table.py needs PyYAML,
# as Mesa's build does. The gate's row is in check.rows here.
set -u
cd "$(dirname "$0")/../../.." || exit 2
export PYTHONDONTWRITEBYTECODE=1
m=third_party/mesa-26.2.1/src g=driver/src/v3d/generated
python3 "$m/broadcom/cle/gen_pack_header.py" "$m/broadcom/cle/v3d_packet.xml" 42 | cmp - "$g/v3d_packet_v42_pack.h" || exit 1
python3 "$m/util/format/u_format_table.py" "$m/util/format/u_format.yaml" --enums | cmp - "$g/util/format/u_format_gen.h"
