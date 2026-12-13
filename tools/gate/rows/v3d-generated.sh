#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# driver/src/v3d/generated/ is what Mesa's own generators make from the
# vendored inputs, byte for byte, with the commands of Mesa's meson files
# (driver/src/v3d/v3d_cl.h, v3d_tiling_mesa.c); u_format_table.py needs
# PyYAML, as Mesa's build does.
# gate-row: row: gen     driver/src/v3d/generated == Mesa's generators on third_party
# gate-row: run: tools/gate/rows/v3d-generated.sh
# gate-row: scope: v3d
# gate-row: reads: driver/src/v3d/generated/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/cle/gen_pack_header.py
# gate-row:   third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml
# gate-row:   third_party/mesa-26.2.1/src/util/format/u_format.yaml
# gate-row:   third_party/mesa-26.2.1/src/util/format/u_format_pack.py
# gate-row:   third_party/mesa-26.2.1/src/util/format/u_format_parse.py
# gate-row:   third_party/mesa-26.2.1/src/util/format/u_format_table.py
set -u
m=third_party/mesa-26.2.1/src
g=driver/src/v3d/generated
PYTHONDONTWRITEBYTECODE=1 python3 "$m/broadcom/cle/gen_pack_header.py" \
  "$m/broadcom/cle/v3d_packet.xml" 42 | cmp - "$g/v3d_packet_v42_pack.h" || exit 1
PYTHONDONTWRITEBYTECODE=1 python3 "$m/util/format/u_format_table.py" \
  "$m/util/format/u_format.yaml" --enums | cmp - "$g/util/format/u_format_gen.h"
