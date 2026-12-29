#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt is Mesa's own reading of
# its words: tools/mali/bi_disasm_ref.sh builds Mesa 26.2.1's Bifrost
# disassembler from the vendored files (gen_disasm.py on ISA.xml, with
# bifrost/disassemble.c) and prints the fixture's words again, byte for
# byte. That the words are what our encoder packs, and the text what it
# packed, is the test's (src/shaderc/online/mali/bifrost_isa/tests.rs, in the
# Mali row of the declared tests). Without python3's mako or a C compiler
# the row is a gap (--probe).
# gate-row: row: run     mali bifrost-cases fixture == Mesa 26.2.1's Bifrost disassembler (bi_disasm_ref.sh)
# gate-row: run: tools/gate/rows/mali-bifrost-disasm-ref.sh
# gate-row: gap-unless: tools/gate/rows/mali-bifrost-disasm-ref.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  why=$(tools/mali/bi_disasm_ref.sh --probe) && exit 0
  echo "mali bifrost-cases fixture == Mesa's disassembler: $why"
  exit 1
fi
f=tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt
out=$(tools/mali/bi_disasm_ref.sh "$f") || exit 1
printf '%s\n' "$out" | cmp - "$f" || { echo "$f: not what Mesa's disassembler prints for its words"; exit 1; }
echo "$(grep -cE '^(fma|add) ' "$f") words as Mesa prints them"
