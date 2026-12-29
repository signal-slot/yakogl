#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Mesa 26.2.1's Bifrost disassembly of single instruction words, for
# src/shaderc/online/mali/bifrost_isa/tests.rs:
#
#   tools/mali/bi_disasm_ref.sh <words> > tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt
#
# <words> holds "fma xxxxxx" / "add xxxxx" lines (the list the test writes
# to YAKOGL_BIFROST_CASE_WORDS; anything after a tab is ignored, so the
# fixture itself is also a word list: tools/gate/rows/mali-bifrost-disasm-ref.sh). bifrost_gen_disasm.c is made with Mesa's own command
# (src/panfrost/compiler/bifrost/meson.build:56-63) from the vendored,
# unmodified gen_disasm.py, bifrost_isa.py and bifrost/ISA.xml, and compiled
# with Mesa's hand-written bifrost/disassemble.c and bi_print_common.c and
# tools/mali/bi_disasm_ref.c; it needs python3 with mako and a C compiler.
# Nothing is written unless every step succeeds.
#
#   tools/mali/bi_disasm_ref.sh --clauses <programs> > tools/mali/isa-ref/bifrost-clauses.mesa-26.2.1.txt
#
# The same build with tools/mali/bi_clause_ref.c instead: Mesa's
# disassemble_bifrost (verbose) on whole programs, for
# src/shaderc/online/mali/bifrost_isa/clause_tests.rs. <programs> holds
# "code <name> <hex>" lines (the list the test writes to
# YAKOGL_BIFROST_CLAUSE_PROGRAMS; the fixture's other lines start with a
# tab, so the fixture is also such a list).
#
#   tools/mali/bi_disasm_ref.sh --probe
# exits 0 when python3 with mako and cc are there.
set -euo pipefail

if [ "${1-}" = --probe ]; then
  command -v cc >/dev/null || { echo "no cc"; exit 1; }
  python3 -c 'import mako' 2>/dev/null || { echo "no python3 mako"; exit 1; }
  exit 0
fi
main=bi_disasm_ref
if [ "${1-}" = --clauses ]; then
  main=bi_clause_ref
  shift
fi
[ $# -eq 1 ] || { echo "usage: $0 [--clauses] <words> | --probe" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
m="$root/third_party/mesa-26.2.1/src"
b="$m/panfrost/compiler/bifrost"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

PYTHONDONTWRITEBYTECODE=1 python3 "$b/gen_disasm.py" "$b/bifrost/ISA.xml" > "$tmp/bifrost_gen_disasm.c"
cc -std=gnu11 -O1 -w -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$m" -I"$m/../include" -I"$b" -I"$b/bifrost" \
  -o "$tmp/$main" "$tmp/bifrost_gen_disasm.c" "$b/bifrost/disassemble.c" "$b/bi_print_common.c" \
  "$root/tools/mali/$main.c"
if [ "$main" = bi_clause_ref ]; then
  {
    echo "# Mesa 26.2.1's disassemble_bifrost (verbose; gen_disasm.py on the vendored bifrost/ISA.xml,"
    echo "# with bifrost/disassemble.c) on the programs the clause packer's corpus packs, by"
    echo "# tools/mali/bi_disasm_ref.sh --clauses: a code line, then Mesa's text, each line after a tab."
    grep -E '^code ' "$1" | "$tmp/$main"
  } > "$tmp/out"
  cat "$tmp/out"
  exit 0
fi
{
  echo "# Mesa 26.2.1's bi_disasm_fma / bi_disasm_add (gen_disasm.py on the vendored bifrost/ISA.xml,"
  echo "# with bifrost/disassemble.c) on single words, by tools/mali/bi_disasm_ref.sh; the register"
  echo "# block every source and destination is printed from is tools/mali/bi_disasm_ref.c's."
  grep -E '^(fma|add) ' "$1" | cut -f1 | "$tmp/bi_disasm_ref"
} > "$tmp/out"
cat "$tmp/out"
