#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gen_check.sh <pack|isa>: the generated Mali tables are what their
# generator makes from the vendored Mesa files, byte for byte (the gate's
# rows in tools/mali/check.rows). A generator that fails prints nothing, so
# its output differs too.
#
#   pack  src/mali/genxml/v10.rs and v10_cases.rs == gen_pack_rs.py on v10.xml
#   isa   src/shaderc/online/mali/isa/v10.rs == gen_isa_rs.py on
#         isa-v9-v14.xml and valhall/ISA.xml
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 2
export PYTHONDONTWRITEBYTECODE=1
m=third_party/mesa-26.2.1/src/panfrost
case "${1-}" in
pack)
  python3 tools/mali/gen_pack_rs.py rust "$m/genxml/v10.xml" | cmp - src/mali/genxml/v10.rs || exit 1
  python3 tools/mali/gen_pack_rs.py cases "$m/genxml/v10.xml" | cmp - src/mali/genxml/v10_cases.rs
  ;;
isa)
  python3 tools/mali/gen_isa_rs.py "$m/compiler/kraid/isa-v9-v14.xml" "$m/compiler/bifrost/valhall" |
    cmp - src/shaderc/online/mali/isa/v10.rs
  ;;
*)
  echo "usage: tools/mali/gen_check.sh <pack|isa>" >&2
  exit 2
  ;;
esac
