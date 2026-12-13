#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# src/mali/genxml/v10.rs and v10_cases.rs are what tools/mali/gen_pack_rs.py
# makes from the vendored v10.xml, byte for byte
# (third_party/mesa-26.2.1/UPSTREAM, "Used by"); a failing generator prints
# nothing and so differs too.
# gate-row: row: gen     src/mali/genxml == tools/mali/gen_pack_rs.py on third_party v10.xml
# gate-row: run: tools/gate/rows/mali-genxml.sh
# gate-row: scope: mali
# gate-row: reads: src/mali/genxml/** third_party/mesa-26.2.1/src/panfrost/genxml/v10.xml
# gate-row:   tools/mali/gen_pack_rs.py
set -u
x=third_party/mesa-26.2.1/src/panfrost/genxml/v10.xml
PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_pack_rs.py rust "$x" | cmp - src/mali/genxml/v10.rs || exit 1
PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_pack_rs.py cases "$x" | cmp - src/mali/genxml/v10_cases.rs
