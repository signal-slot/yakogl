#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   kvm-region-compare-selftest.sh (800x800 region of a KVM screenshot against a reference, synthetic pictures)
# gate-row: run: selftest_row tools/cts/kvm-region-compare-selftest.sh
# Selftest of kvm-region-compare.py: pictures are built at run time (stdlib only): an exact match, a
# match shifted by 2 pixels, JPEG-like noise inside the tolerance, a wrong picture, a bad size, and the
# cases.tsv row accepted by slices.py's reader. With Pillow, also JPEG captures of the
# driver/samples/imx8mn_pattern picture in a 1920x1080 frame (4:2:0, 4:2:2, 4:4:4): right ones pass;
# one shifted by a pixel, one with red and blue swapped and one with a wrong patch fail; the same
# verdicts for PNG captures. Without Pillow the JPEG cases are skipped, and say so.
# Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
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
# JPEG captures of the imx8mn_pattern picture; Pillow encodes them, as it decodes them in the tool.
pattern="$here/../../driver/samples/imx8mn_pattern/reference.ppm"
if python3 -I -c 'import PIL' 2>/dev/null; then
  python3 -I - "$pattern" "$work" <<'PY' || exit 1
import sys
from PIL import Image, ImageOps
work = sys.argv[2]
ref = Image.open(sys.argv[1]).convert("RGB")
r, g, b = ref.split()
patch = ref.copy()
patch.paste(ImageOps.invert(ref.crop((300, 500, 440, 640))), (300, 500))
# name -> picture, its origin in the frame. "odd" puts the picture's edges inside the 2x2 chroma blocks.
for name, pic, at in (("right", ref, (560, 140)), ("odd", ref, (561, 141)), ("shift1", ref, (561, 140)),
                      ("swap", Image.merge("RGB", (b, g, r)), (560, 140)), ("patch", patch, (560, 140))):
    frame = Image.new("RGB", (1920, 1080), (40, 40, 40))
    frame.paste(pic, at)
    frame.save("%s/%s.png" % (work, name))
    for tag, sub in (("420", 2), ("422", 1), ("444", 0)):
        frame.save("%s/%s-%s.jpg" % (work, name, tag), quality=80, subsampling=sub)
PY
  # name, want exit, the line's sub=, args...
  jcheck() {
    local name=$1 want=$2 sub=$3; shift 3
    check "$name" "$want" "$@"
    case "$out" in *" sub=$sub qmean="*) ;; *) echo "FAIL $name: no sub=$sub in the line"; fail=1 ;; esac
  }
  for t in 420:4:2:0 422:4:2:2 444:4:4:4 png:none; do
    tag=${t%%:*} sub=${t#*:}
    if [ "$tag" = png ]; then end=.png; else end=-$tag.jpg; fi
    jcheck "$tag-right" 0 "$sub" "$work/right$end" "$pattern"
    jcheck "$tag-odd-origin" 0 "$sub" "$work/odd$end" "$pattern"
    case "$out" in *"dx=1 dy=1 "*) ;; *) echo "FAIL $tag-odd-origin: origin not found at +1,+1"; fail=1 ;; esac
    # --search 0: the origin search would otherwise find the shifted picture
    jcheck "$tag-shift1" 1 "$sub" "$work/shift1$end" "$pattern" --search 0
    jcheck "$tag-swap" 1 "$sub" "$work/swap$end" "$pattern"
    jcheck "$tag-patch" 1 "$sub" "$work/patch$end" "$pattern"
  done
else
  echo "skip JPEG cases: Pillow is not importable on this host"
fi
[ "$fail" = 0 ] && echo "kvm-region-compare selftest: all ok"
exit "$fail"
