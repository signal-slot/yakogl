#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# src/shaderc/online/mali/bi_ir/ops.rs and bi_ir/early/swizzles.rs are what
# tools/mali/gen_bi_ir_ops_rs.py and tools/mali/gen_bi_swizzles_rs.py make
# from the vendored IR_pseudo.xml, bifrost/ISA.xml and valhall/ISA.xml
# (through the vendored bifrost_isa.py), byte for byte
# (third_party/mesa-26.2.1/UPSTREAM, "Used by"); a generator that refuses
# prints nothing and so differs too.
# gate-row: row: gen     src/shaderc/online/mali/bi_ir/{ops,early/swizzles}.rs == tools/mali/gen_bi_*.py on third_party
# gate-row: run: tools/gate/rows/mali-bi-ir-tables.sh
set -u
d=third_party/mesa-26.2.1/src/panfrost/compiler/bifrost
PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_bi_ir_ops_rs.py "$d" |
  cmp - src/shaderc/online/mali/bi_ir/ops.rs || exit 1
PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_bi_swizzles_rs.py "$d" |
  cmp - src/shaderc/online/mali/bi_ir/early/swizzles.rs
