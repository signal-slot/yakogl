#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/common-tally.py tools/cts/glmark2-fb.py tools/cts/glmark2-photo-probes.py
# gate-reads: tools/cts/glmark2-pictures-column.py
# gate-reads: tools/cts/testdata/glmark2-pictures-column/glmark2-pictures.txt
# Self-test of glmark2-pictures-column.py on a fixture copy (testdata/glmark2-pictures-column/) of the table under $TMPDIR with a
# synthetic console (glmark2-picture: lines in the format common-tally.py parses).
# Host only; no board. Exit 0 when every check passes.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/glmark2-pictures-column.py
table=$here/testdata/glmark2-pictures-column/glmark2-pictures.txt
work=$(mktemp -d "${TMPDIR:-/var/tmp}/pcol.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
py() { python3 -I "$tool" "$@"; }

cp "$table" "$work/t.txt"
# the console: each scene of the am62p column as a glmark2-picture: line
awk -F' [|] ' '$1=="am62p"{print "12:00:00 glmark2-picture: " $2 ": " $3}' "$table" > "$work/console.txt"
n=$(wc -l < "$work/console.txt")
if [ "$n" = 33 ]; then ok "console has 33 scenes"; else bad "console has $n scenes"; fi

hdr="looked at by eye on the Armadillo-X2 (measured on the X2), commit 0123abcd, records/imx8mp/test-run, probes KVM-approximate"
common=(--commit 0123abcd --record records/imx8mp/test-run)

if py "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" --header-text "$hdr" \
      --out "$work/new.txt" 2> "$work/err"; then ok "replacement runs"
else bad "replacement runs"; cat "$work/err"; fi

# other lines byte for byte: drop the imx8mp header and lines from both and compare
strip() { grep -v -e '^# imx8mp:' -e '^imx8mp | ' "$1"; }
strip "$work/t.txt" > "$work/a"; strip "$work/new.txt" > "$work/b"
if cmp -s "$work/a" "$work/b"; then ok "other lines identical"; else bad "other lines differ"; fi
grep -n -e '^# imx8mp:' -e '^imx8mp | ' "$work/t.txt" | cut -d: -f1 > "$work/l1"
grep -n -e '^# imx8mp:' -e '^imx8mp | ' "$work/new.txt" | cut -d: -f1 > "$work/l2"
if cmp -s "$work/l1" "$work/l2"; then ok "column kept its place"; else bad "column moved"; fi
awk -F' [|] ' '$1=="imx8mp"{print $2 "|" $3}' "$work/new.txt" > "$work/v1"
awk -F' [|] ' '$1=="am62p"{print $2 "|" $3}' "$table" > "$work/v2"
if cmp -s "$work/v1" "$work/v2"; then ok "new values are the console's"; else bad "new values differ from the console"; fi
if grep -q "^# imx8mp: $hdr\$" "$work/new.txt"; then ok "header replaced"; else bad "header not replaced"; fi
if py "$work/new.txt" imx8mp --check > /dev/null 2>&1; then ok "--check on the new table"; else bad "--check on the new table"; fi
if py "$table" imx8mp --check > /dev/null 2>&1; then ok "--check on the fixture table"; else bad "--check on the fixture table"; fi

# --in-place gives the same bytes as --out
cp "$work/t.txt" "$work/ip.txt"
py "$work/ip.txt" imx8mp "$work/console.txt" "${common[@]}" --header-text "$hdr" --in-place 2> /dev/null
if cmp -s "$work/ip.txt" "$work/new.txt"; then ok "--in-place equals --out"; else bad "--in-place differs"; fi

# a run directory source (a board leaves <run dir>/console.txt; common-tally.py reads it)
mkdir -p "$work/run"
cp "$work/console.txt" "$work/run/console.txt"
py "$work/t.txt" imx8mp "$work/run" "${common[@]}" --header-text "$hdr" --out "$work/rd.txt" 2> /dev/null
if cmp -s "$work/rd.txt" "$work/new.txt"; then ok "run dir source equals console file"
else bad "run dir source differs"; fi

refused() { # name, args...: exit 1 and "refused" on stderr
    local name=$1 rc; shift
    py "$@" > /dev/null 2> "$work/err"; rc=$?
    if [ "$rc" = 1 ] && grep -q refused "$work/err"; then ok "refused: $name"
    else bad "refused: $name (exit $rc)"; fi
}

sed 1d "$work/console.txt" > "$work/missing.txt"
refused "a missing scene" "$work/t.txt" imx8mp "$work/missing.txt" "${common[@]}" --header-text "$hdr"
# common-tally.py folds a repeated scene line into one, so a duplicate can only reach the
# tool's own check: call it directly
if python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("c", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
try:
    m.check_scenes(["a", "b", "a"], ["a", "b", "c"])
except m.Refused as e:
    sys.exit(0 if "duplicate" in str(e) else 1)
sys.exit(1)' "$tool"; then ok "refused: a duplicate scene"; else bad "refused: a duplicate scene"; fi
# 192.0.2.0/24 is reserved (RFC 5737): a dotted-quad input of this refusal test, and no
# private-range address for the release redaction scan (tools/release/redaction-scan.py)
refused "an IP in the header" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "$hdr, board 192.0.2.99"
refused "a /dev/tty path in the header" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "$hdr, /dev/ttyUSB0"
refused "a header without the commit" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye, records/imx8mp/test-run"
refused "a header without the record" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye, commit 0123abcd"
refused "a short commit" "$work/t.txt" imx8mp "$work/console.txt" --commit 0123ab \
    --record records/imx8mp/test-run --header-text "commit 0123ab records/imx8mp/test-run"
# X2 header rules (imx8mp): c3 order, X2 named, probe source named, no "NOT looked at by eye"
refused "an imx8mp header without X2" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye, commit 0123abcd, records/imx8mp/test-run, framebuffer probes"
refused "an imx8mp header without the probe source" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye on the X2, commit 0123abcd, records/imx8mp/test-run"
refused "an imx8mp header saying NOT looked at by eye" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "NOT looked at by eye on the X2, commit 0123abcd, records/imx8mp/test-run, framebuffer"
refused "an imx8mp header with the record before the commit" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye on the X2, records/imx8mp/test-run, commit 0123abcd, framebuffer"
# c3/c4 on the scratch copy
if grep -qE '^# imx8mp: .*looked at by eye.*[0-9a-f]{8}.*records/imx8mp/' "$work/new.txt" \
   && ! grep -q 'NOT looked at by eye' "$work/new.txt" && grep -q 'X2' "$work/new.txt" \
   && [ "$(grep -c '^imx8mp | ' "$work/new.txt")" = 33 ]; then ok "c3 and c4 on the scratch copy"
else bad "c3 and c4 on the scratch copy"; fi
# a table whose column has a /dev/tty line fails --check
awk -F' [|] ' 'BEGIN{OFS=" | "} $1=="imx8mp" && !d {$3=$3 " /dev/ttyS0"; d=1} {print}' "$table" > "$work/leak.txt"
refused "--check on a leaking table" "$work/leak.txt" imx8mp --check
# --- frame-dump records (imx8mp-glmark2-dumps.sh): rows from the PNGs, partial runs, header step ---
mkpng() { # file w h r g b: a solid-colour PNG, written with glmark2-fb.py's writer
    python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("fb", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
w, h, r, g, b = map(int, sys.argv[3:8])
m.write_png(sys.argv[2], w, h, [bytes((r, g, b)) * w] * h)' "$here/glmark2-fb.py" "$@"
}
mkrec() { # records-dir NN stamp r g b [w h]
    local d=$1/$3-gm$2-x-0123abcd
    mkdir -p "$d"; mkpng "$d/gm$2-x.png" "${7:-800}" "${8:-600}" "$4" "$5" "$6"
}
dumps=$work/dumps; mkdir -p "$dumps"
mkrec "$dumps" 03 20261208-1000 10 20 30
mkrec "$dumps" 07 20261208-1001 0 0 0
mkrec "$dumps" 03 20261208-0900 99 99 99   # older record of scene 3: loses
mkdir -p "$dumps/20261208-1002-gm09-x-0123abcd"
mkpng "$dumps/20261208-1002-gm09-x-0123abcd/gm09-x.damaged.png" 800 600 1 2 3   # ignored
py "$work/t.txt" imx8mp --dumps "$dumps" --out "$work/part.txt" 2> "$work/err" && ok "partial dump run" || { bad "partial dump run"; cat "$work/err"; }
sc3=$(awk -F' [|] ' '$1=="imx8mp"{n++; if(n==3) print $2}' "$work/t.txt")
sc7=$(awk -F' [|] ' '$1=="imx8mp"{n++; if(n==7) print $2}' "$work/t.txt")
row3=$(grep -F "imx8mp | $sc3 | " "$work/part.txt")
if [[ $row3 == "imx8mp | $sc3 | 800x600; probes c 0a141eff, tl 0a141eff, tr 0a141eff, bl 0a141eff, br 0a141eff; crc16 "* ]] \
   && [[ $row3 == *"; mean 10 20 30; black no" ]]; then ok "a solid dump gives its probes and mean"
else bad "a solid dump gives its probes and mean"; fi
if grep -qF "imx8mp | $sc7 | 800x600; probes c 000000ff" "$work/part.txt" && grep -F "imx8mp | $sc7 | " "$work/part.txt" | grep -q "mean 0 0 0; black yes"; then ok "a black dump reads black yes"
else bad "a black dump reads black yes"; fi
if [ "$(grep '^# imx8mp:' "$work/part.txt")" = "$(grep '^# imx8mp:' "$work/t.txt")" ] && grep '^# imx8mp:' "$work/part.txt" | grep -q 'NOT looked at by eye'
then ok "partial run keeps the NOT looked at by eye header"; else bad "partial run keeps the header"; fi
cp "$work/t.txt" "$work/ip2.txt"; py "$work/ip2.txt" imx8mp --dumps "$dumps" --in-place 2> /dev/null
if cmp -s "$work/ip2.txt" "$work/part.txt"; then ok "partial run --in-place equals --out"; else bad "partial run --in-place differs"; fi
# the header step refuses while scenes are missing, and writes nothing
cp "$work/t.txt" "$work/h.txt"
refused "the header step with 2 of 33 dumps" "$work/h.txt" imx8mp --dumps "$dumps" "${common[@]}" --header-text "$hdr" --in-place
if cmp -s "$work/h.txt" "$work/t.txt"; then ok "a refused header step writes nothing"; else bad "a refused header step wrote"; fi
mkrec "$work/wrongsize" 01 20261208-1000 1 2 3 64 48
refused "a dump of the wrong size (64x48)" "$work/t.txt" imx8mp --dumps "$work/wrongsize"
refused "no dump records" "$work/t.txt" imx8mp --dumps "$work"/nothing
# all 33: the header step sets the looked-at header
full=$work/full; mkdir -p "$full"
for i in $(seq 1 33); do mkrec "$full" "$(printf %02d "$i")" 20261208-1100 "$i" 5 6; done
py "$work/t.txt" imx8mp --dumps "$full" "${common[@]}" --header-text "$hdr" --out "$work/hdr.txt" 2> "$work/err" \
  && ok "the header step with 33 dumps" || { bad "the header step with 33 dumps"; cat "$work/err"; }
if py "$work/hdr.txt" imx8mp --check > /dev/null 2>&1 && grep -q "^# imx8mp: $hdr\$" "$work/hdr.txt" \
   && ! grep -q 'NOT looked at by eye' "$work/hdr.txt"; then ok "the 33-dump table has the looked-at header and passes --check"
else bad "the 33-dump table"; fi
# the same 33 scenes in two partial runs end with the header step's rows
py "$work/t.txt" imx8mp --dumps "$full" --out "$work/p33.txt" 2> /dev/null
if diff <(grep -v '^# imx8mp:' "$work/p33.txt") <(grep -v '^# imx8mp:' "$work/hdr.txt") > /dev/null; then ok "partial rows equal the header step's rows"; else bad "partial rows differ"; fi

if cmp -s "$table" "$work/t.txt"; then ok "fixture table untouched"; else bad "fixture table changed"; fi

if [ "$fail" = 0 ]; then echo "glmark2-pictures-column-selftest: all ok"; else echo "glmark2-pictures-column-selftest: FAILED"; fi
exit "$fail"
