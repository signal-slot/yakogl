#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Mesa 26.2.1's constant folds on fixed inputs, the reference of
# src/shaderc/online/mali/snir/fold.rs (its test fold_tests.rs):
#
#   tools/mali/nir_fold_vectors.sh <mesa tree> > tools/mali/testdata/nir_fold_vectors.txt
#
# <mesa tree> is a tree made by tools/mali/build_pan_shc.sh (MESA_PAN_TREE):
# nir_fold_vectors.c is compiled with its headers and linked with the static
# libraries of its build-pan, so the folds run are the objects pan_shc links
# (nir_constant_expressions.c as Mesa's build generated and compiled it:
# -std=c11 -O0, so no floating-point contraction). Nothing is built in the
# tree. Nothing is printed unless every step succeeds.
#
# What the folds depend on, besides Mesa's sources:
#  - the C library: fsin, fcos, fexp2, flog2 and fpow call sinf, cosf,
#    exp2f, log2f and powf (and sin, cos, pow at 64 bits), and glibc picks
#    their FMA variants on a CPU with FMA and AVX2; fmin, fmax, floor, ...
#    are glibc's too. The committed vectors are glibc 2.44's (printed below);
#  - the CPU: x86-64 SSE arithmetic (the NaN a NaN operand gives, the
#    default NaN 0xffc00000, the out-of-range float to integer conversions),
#    and Mesa's half-float conversions take the F16C instructions when the
#    CPU has them. nir_fold_vectors.c refuses a host without FMA, AVX2 or
#    F16C, or not x86-64, instead of writing other values.
set -euo pipefail

[ $# -eq 1 ] || { echo "usage: $0 <mesa tree>" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=$(cd "$1" && pwd)
b=$tree/build-pan
for a in src/compiler/nir/libnir.a src/compiler/libcompiler.a src/util/libmesa_util.a \
         src/c11/impl/libmesa_util_c11.a src/util/blake3/libblake3.a; do
  [ -f "$b/$a" ] || { echo "nir_fold_vectors.sh: no $b/$a (build the tree with tools/mali/build_pan_shc.sh)" >&2; exit 1; }
done
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# the flags Mesa's build compiled nir_constant_expressions.c with (its -I,
# -D and -std), from the tree's compile_commands.json, without its outputs
python3 -I - "$b/compile_commands.json" > "$tmp/flags" <<'PY'
import json, shlex, sys
for e in json.load(open(sys.argv[1])):
    if e['file'].endswith('/nir_constant_expressions.c') or e['file'] == 'src/compiler/nir/nir_constant_expressions.c':
        args = shlex.split(e['command'])
        while not args[0].startswith('-'):
            args.pop(0)  # the compiler (and ccache)
        out, skip = [], False
        for a in args:
            if skip:
                skip = False
            elif a in ('-o', '-c', '-MQ', '-MF'):
                skip = True
            elif a != '-MD' and not a.startswith('-fdiagnostics-color'):
                out.append(a)
        print('\n'.join(out))
        break
else:
    sys.exit('no nir_constant_expressions.c in ' + sys.argv[1])
PY
mapfile -t flags < "$tmp/flags"
(cd "$b" && cc "${flags[@]}" -Wall -Werror -o "$tmp/nir_fold_vectors.o" -c "$root/tools/mali/nir_fold_vectors.c")
cc -o "$tmp/nir_fold_vectors" "$tmp/nir_fold_vectors.o" \
  -Wl,--start-group "$b/src/compiler/nir/libnir.a" "$b/src/compiler/libcompiler.a" \
  "$b/src/util/libmesa_util.a" "$b/src/c11/impl/libmesa_util_c11.a" "$b/src/util/blake3/libblake3.a" \
  -Wl,--end-group -lz -lzstd -lm -pthread
"$tmp/nir_fold_vectors" > "$tmp/out"
echo "nir_fold_vectors.sh: glibc $(getconf GNU_LIBC_VERSION | sed 's/^glibc //'), $(grep -c . "$tmp/out") lines" >&2
cat "$tmp/out"
