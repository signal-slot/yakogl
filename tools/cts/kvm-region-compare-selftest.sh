#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   kvm-region-compare-selftest.sh (800x800 region of a KVM screenshot against a reference, synthetic pictures)
# gate-row: run: selftest_row tools/cts/kvm-region-compare-selftest.sh
# Selftest of kvm-region-compare.py: pictures are built at run time (stdlib only): an exact match, a
# match shifted by 2 pixels, JPEG-like noise inside the tolerance, a wrong picture, a bad size, and the
# cases.tsv row accepted by slices.py's reader. Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/kvm-region-compare.py"
work=$(mktemp -d "${TMPDIR:-$PWD}/kvmrc.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT
fail=0
python3 -I - "$here" "$work" <<'PY' || exit 1
import importlib.util, os, random, sys
here, work = sys.argv[1:3]
sp = importlib.util.spec_from_file_location("pd", os.path.join(here, "glmark2-picdiff.py"))
pd = importlib.util.module_from_spec(sp); sp.loader.exec_module(pd)
def ref_rows():
    rows = []
    for y in range(800):
        r = bytearray()
        for x in range(800):
            if (x // 100 + y // 100) % 2:
                r += bytes(((x * 255) // 800, (y * 255) // 800, 200))
            else:
                r += bytes((30, (x + y) % 256, 220 - y // 5))
        rows.append(bytes(r))
    return rows
ref = ref_rows()
def shot(ox, oy, noise=0, pic=ref, w=1920, h=1080):
    rnd = random.Random(1)
    rows = [bytes([40, 40, 40]) * w for _ in range(h)]
    for y in range(800):
        r = bytearray(rows[oy + y])
        r[ox * 3:(ox + 800) * 3] = pic[y]
        rows[oy + y] = bytes(r)
    if noise:
        rows = [bytes(min(255, max(0, v + rnd.randint(-noise, noise))) for v in r) for r in rows]
    return w, h, rows
pd.write_png(work + "/ref.png", 800, 800, ref)
pd.write_png(work + "/exact.png", *shot(560, 140))
pd.write_png(work + "/shift2.png", *shot(562, 138))
pd.write_png(work + "/noise.png", *shot(560, 140, noise=6))
pd.write_png(work + "/wrong.png", *shot(560, 140, pic=[bytes(255 - v for v in r) for r in ref]))
pd.write_png(work + "/smallref.png", 640, 480, [bytes(640 * 3)] * 480)
pd.write_png(work + "/smallshot.png", 1280, 720, [bytes(1280 * 3)] * 720)
with open(work + "/ref.ppm", "wb") as f:
    f.write(b"P6\n800 800\n255\n" + b"".join(ref))
PY
check() { # name, want exit, args...
  local name=$1 want=$2; shift 2
  out=$(python3 -I "$tool" "$@" 2>&1); rc=$?
  if [ "$rc" != "$want" ]; then echo "FAIL $name: exit $rc, want $want: $out"; fail=1; else echo "ok   $name: $out"; fi
}
check exact 0 "$work/exact.png" "$work/ref.png"
check exact-ppm-ref 0 "$work/exact.png" "$work/ref.ppm"
check shifted2 0 "$work/shift2.png" "$work/ref.png"
check shifted2-nosearch 1 "$work/shift2.png" "$work/ref.png" --search 0
check noise 0 "$work/noise.png" "$work/ref.png"
check wrong 1 "$work/wrong.png" "$work/ref.png"
check bad-ref-size 2 "$work/exact.png" "$work/smallref.png"
check small-shot 2 "$work/smallshot.png" "$work/ref.png"
check missing-file 2 "$work/nope.png" "$work/ref.png"
out=$(python3 -I "$tool" "$work/shift2.png" "$work/ref.png" --tsv-row | tail -n 1)
mkdir "$work/slice"
{ printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# t\ncase\tstatus\tvalue\tdetail\n%s\n' "$out"; } > "$work/slice/cases.tsv"
if python3 -I - "$here" "$work/slice/cases.tsv" <<'PY'
import importlib.util, os, sys
sp = importlib.util.spec_from_file_location("sl", os.path.join(sys.argv[1], "slices.py"))
m = importlib.util.module_from_spec(sp); sp.loader.exec_module(m)
cases, probs = m.read_cases(sys.argv[2], want_value=True)
print("\n".join(probs)); sys.exit(1 if probs or not cases else 0)
PY
then echo "ok   tsv-row accepted by slices.py"; else echo "FAIL tsv-row: $out"; fail=1; fi
[ "$fail" = 0 ] && echo "kvm-region-compare selftest: all ok"
exit "$fail"
