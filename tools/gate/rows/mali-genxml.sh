#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# src/mali/genxml/{v7,v10}.rs, {v7,v10}_cases.rs and shared.rs are what
# tools/mali/gen_pack_rs.py makes from the vendored v7.xml and v10.xml, byte
# for byte (third_party/mesa-26.2.1/UPSTREAM, "Used by"); a failing
# generator prints nothing and so differs too. Each arch module is made with
# the other arch's XML beside it: what both state identically is in
# shared.rs, which both re-export.
# gate-row: row: gen     src/mali/genxml == tools/mali/gen_pack_rs.py on third_party v7.xml and v10.xml
# gate-row: run: tools/gate/rows/mali-genxml.sh
set -u
d=third_party/mesa-26.2.1/src/panfrost/genxml
gen() { PYTHONDONTWRITEBYTECODE=1 python3 tools/mali/gen_pack_rs.py "$@"; }
gen rust "$d/v7.xml" "$d/v10.xml" | cmp - src/mali/genxml/v7.rs || exit 1
gen rust "$d/v10.xml" "$d/v7.xml" | cmp - src/mali/genxml/v10.rs || exit 1
gen shared "$d/v7.xml" "$d/v10.xml" | cmp - src/mali/genxml/shared.rs || exit 1
gen cases "$d/v7.xml" | cmp - src/mali/genxml/v7_cases.rs || exit 1
gen cases "$d/v10.xml" | cmp - src/mali/genxml/v10_cases.rs
