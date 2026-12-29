#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/isa-ref/bifrost-clauses.mesa-26.2.1.txt is Mesa's own reading of
# the programs the clause packer's corpus packs: tools/mali/bi_disasm_ref.sh
# --clauses builds Mesa 26.2.1's Bifrost disassembler from the vendored files
# (gen_disasm.py on ISA.xml, with bifrost/disassemble.c) and prints the
# fixture's programs again, byte for byte. That the programs are what the
# packer packs, and the text what it packed, is the test's
# (src/shaderc/online/mali/bifrost_isa/clause_tests.rs, in the Mali row of the
# declared tests). Without python3's mako or a C compiler the row is a gap
# (--probe).
# gate-row: row: run     mali bifrost-clauses fixture == Mesa 26.2.1's disassemble_bifrost (bi_disasm_ref.sh --clauses)
# gate-row: run: tools/gate/rows/mali-bifrost-clauses-ref.sh
# gate-row: gap-unless: tools/gate/rows/mali-bifrost-clauses-ref.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  why=$(tools/mali/bi_disasm_ref.sh --probe) && exit 0
  echo "mali bifrost-clauses fixture == Mesa's disassembler: $why"
  exit 1
fi
f=tools/mali/isa-ref/bifrost-clauses.mesa-26.2.1.txt
out=$(tools/mali/bi_disasm_ref.sh --clauses "$f") || exit 1
printf '%s\n' "$out" | cmp - "$f" || { echo "$f: not what Mesa's disassembler prints for its programs"; exit 1; }
echo "$(grep -c '^code ' "$f") programs as Mesa prints them"
