#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The arch-7 programs the product's compile is held to from their sources
# (tools/mali/testdata/v7/*/ with .vert and .frag files; the tests are
# product_bifrost_tests.rs `programs_are_mesa_s`) are what
# tools/mali/texc_refs.py draws on the drm-shim's Mali-G31, byte for byte and
# both ways: the sources alone, drawn into a scratch directory, give the same
# files and no other. A <name>.fs.ours beside them is not drawn and not
# compared: it holds our own words of a program whose words differ from
# Mesa's on purpose, which its test names. A <name>.fs.nested is not drawn
# either: it is <name>.frag with a call inside the expression whose operand it
# writes. Mesa reads that operand after the call and so has other words for
# it; the test holds it to the words of <name>.frag, where the operand is read
# into a variable first. Without a shim with
# tools/mali/mesa-drm-shim-g31.patch (MESA_SHIM_WORK, tools/cts/deps.toml)
# the row is a gap (--probe).
# gate-row: row: run     mali texc refs v7 == texc_refs.py on every source directory (MESA_SHIM_WORK)
# gate-row: run: tools/gate/rows/mali-texc-refs-v7.sh
# gate-row: gap-unless: tools/gate/rows/mali-texc-refs-v7.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  why=$(tools/gate/rows/mali-nir-refs-v7.sh --probe) && exit 0
  echo "mali texc refs v7: ${why#mali nir refs v7: }"
  exit 1
fi
v7=tools/mali/testdata/v7
top=$PWD/build/mali-check/texc-v7
rm -rf "$top" && mkdir -p "$top.scratch" || exit 1
draw() {
  local d=$1 out
  mkdir -p "$top/$d" && cp "$v7/$d"/*.vert "$v7/$d"/*.frag "$top/$d/" || return 1
  out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/texc_refs.py --dir "$top/$d" \
    --build-dir "$MESA_SHIM_WORK" --scratch "$top.scratch" 2>&1) ||
    { printf '%s\n' "$out" | grep -v '^WROTE ' | tail -30; return 1; }
  diff -r -x '*.fs.ours' -x '*.fs.nested' "$top/$d" "$v7/$d" || { echo "$v7/$d: not what texc_refs.py draws"; return 1; }
  echo "$d: $(printf '%s\n' "$out" | grep -c '^WROTE ') program pairs are Mesa's"
}
pids=()
for d in "$v7"/*/; do
  compgen -G "$d*.vert" >/dev/null || continue
  draw "$(basename "$d")" &
  pids+=($!)
done
[ ${#pids[@]} -gt 0 ] || { echo "$v7: no directory with sources"; exit 1; }
rc=0
for p in "${pids[@]}"; do wait "$p" || rc=1; done
rm -rf "$top.scratch"
exit $rc
