#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# src/shaderc/online/mali/bifrost_isa/table.rs is what
# tools/mali/gen_bifrost_isa_rs.py makes from the vendored Bifrost ISA.xml
# (through the vendored bifrost_isa.py), byte for byte; the generator exits 1
# with no output on any table it cannot vouch for, which differs too.
# gate-row: row: gen     src/shaderc/online/mali/bifrost_isa/table.rs == tools/mali/gen_bifrost_isa_rs.py on third_party
# gate-row: run: tools/gate/rows/mali-bifrost-isa.sh
set -u
PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_bifrost_isa_rs.py third_party/mesa-26.2.1/src/panfrost/compiler/bifrost |
  cmp - src/shaderc/online/mali/bifrost_isa/table.rs
