#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# src/shaderc/online/mali/isa/v10.rs is what tools/mali/gen_isa_rs.py makes
# from the vendored isa-v9-v14.xml and valhall/ISA.xml, byte for byte
# (third_party/mesa-26.2.1/UPSTREAM, "Used by"); the generator exits 1 with
# no output on any table it cannot vouch for, which differs too.
# gate-row: row: gen     src/shaderc/online/mali/isa/v10.rs == tools/mali/gen_isa_rs.py on third_party
# gate-row: run: tools/gate/rows/mali-isa.sh
# gate-row: scope: mali
# gate-row: reads: src/shaderc/online/mali/isa/**
# gate-row:   third_party/mesa-26.2.1/src/panfrost/compiler/bifrost/valhall/ISA.xml
# gate-row:   third_party/mesa-26.2.1/src/panfrost/compiler/bifrost/valhall/valhall.py
# gate-row:   third_party/mesa-26.2.1/src/panfrost/compiler/kraid/isa-v9-v14.xml
# gate-row:   tools/mali/gen_isa_rs.py
set -u
c=third_party/mesa-26.2.1/src/panfrost/compiler
PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_isa_rs.py "$c/kraid/isa-v9-v14.xml" "$c/bifrost/valhall" |
  cmp - src/shaderc/online/mali/isa/v10.rs
