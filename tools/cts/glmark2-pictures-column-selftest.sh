#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of glmark2-pictures-column.py on a fixture copy (testdata/glmark2-pictures-column/) of the table under $TMPDIR with a
# synthetic console (glmark2-picture: lines in the format common-tally.py parses) and synthetic
# frame-dump records: rows carry their own provenance (commit, record), partial fills from
# different record directories add up, and the imx8mp header is written from the rows only.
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
c3='^# imx8mp: .*looked at by eye.*[0-9a-f]{8}.*records/imx8mp/'

refused() { # name, args...: exit 1 and "refused" on stderr
    local name=$1 rc; shift
    py "$@" > /dev/null 2> "$work/err"; rc=$?
    if [ "$rc" = 1 ] && grep -q refused "$work/err"; then ok "refused: $name"
    else bad "refused: $name (exit $rc)"; fi
}
usage_err() { # name, args...: exit 2 (a usage error)
    local name=$1 rc; shift
    py "$@" > /dev/null 2>&1; rc=$?
    if [ "$rc" = 2 ]; then ok "usage error: $name"; else bad "usage error: $name (exit $rc)"; fi
}
nrows() { grep -c "^$2 | " "$1"; }
# the rows of a column without their provenance fields: "<scene>|<value>"
vals() { awk -F' [|] ' -v c="$2" '$1==c{print $2 "|" $3}' "$1"; }

cp "$table" "$work/t.txt"
ncol=$(nrows "$table" imx8mp)
# the console: each scene of the am62p column as a glmark2-picture: line
awk -F' [|] ' '$1=="am62p"{print "12:00:00 glmark2-picture: " $2 ": " $3}' "$table" > "$work/console.txt"
if [ "$(wc -l < "$work/console.txt")" = "$ncol" ]; then ok "console has a line for every scene"
else bad "console scene count differs from the column's"; fi

# ---- a console run: every row gets --commit and --record; the imx8mp header is kept ----
common=(--commit 0123abcd --record records/imx8mp/test-run)
if py "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" --out "$work/new.txt" 2> "$work/err"; then ok "console run"
else bad "console run"; cat "$work/err"; fi
strip() { grep -v -e '^imx8mp | ' "$1"; }
strip "$work/t.txt" > "$work/a"; strip "$work/new.txt" > "$work/b"
if cmp -s "$work/a" "$work/b"; then ok "console run: other lines and the header identical"; else bad "console run: other lines differ"; fi
grep -n -e '^imx8mp | ' "$work/t.txt" | cut -d: -f1 > "$work/l1"
grep -n -e '^imx8mp | ' "$work/new.txt" | cut -d: -f1 > "$work/l2"
if cmp -s "$work/l1" "$work/l2"; then ok "column kept its place"; else bad "column moved"; fi
vals "$work/new.txt" imx8mp > "$work/v1"; vals "$table" am62p > "$work/v2"
if cmp -s "$work/v1" "$work/v2"; then ok "new values are the console's"; else bad "new values differ from the console"; fi
if [ "$(grep '^imx8mp | ' "$work/new.txt" | grep -cv ' | 0123abcd | records/imx8mp/test-run$')" = 0 ]; then
    ok "every console row ends with its commit and record"; else bad "a console row lacks its provenance"; fi
if py "$work/new.txt" imx8mp --check > /dev/null 2>&1; then ok "--check on the new table"; else bad "--check on the new table"; fi
if py "$table" imx8mp --check > /dev/null 2>&1; then ok "--check on the fixture table"; else bad "--check on the fixture table"; fi
cp "$work/t.txt" "$work/ip.txt"
py "$work/ip.txt" imx8mp "$work/console.txt" "${common[@]}" --in-place 2> /dev/null
if cmp -s "$work/ip.txt" "$work/new.txt"; then ok "--in-place equals --out"; else bad "--in-place differs"; fi
mkdir -p "$work/run"; cp "$work/console.txt" "$work/run/console.txt"
py "$work/t.txt" imx8mp "$work/run" "${common[@]}" --out "$work/rd.txt" 2> /dev/null
if cmp -s "$work/rd.txt" "$work/new.txt"; then ok "run dir source equals console file"; else bad "run dir source differs"; fi
# the image's fixed-time frames, after the last picture line: other pictures, read and not judged
{ cat "$work/console.txt"
  sed 's/glmark2-picture: \(.*\): \([0-9]*x[0-9]*;\) probes c ......../glmark2-fixed: \1: at 9750 ms: \2 probes c 12345678/' "$work/console.txt"
  echo "12:00:00 glmark2-fixed: [x] y=z: at 9750 ms: absent (the set-up failed)"; } > "$work/fixed.txt"
if [ "$(grep -c 'glmark2-fixed: .*probes c 12345678' "$work/fixed.txt")" = "$ncol" ] \
   && py "$work/t.txt" imx8mp "$work/fixed.txt" "${common[@]}" --out "$work/fx.txt" 2> /dev/null \
   && cmp -s "$work/fx.txt" "$work/new.txt"; then ok "a console with fixed-time lines gives the same table"
else bad "a console with fixed-time lines gives another table"; fi
usage_err "an imx8mp console run with --header-text" "$work/t.txt" imx8mp "$work/console.txt" "${common[@]}" \
    --header-text "looked at by eye on the X2, 0123abcd, records/imx8mp/test-run, framebuffer"

# another column keeps --header-text (it names the commit and the record)
ahdr="the test run 0123abcd, records/am62p/test-run"
acommon=(--commit 0123abcd --record records/am62p/test-run)
if py "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" --header-text "$ahdr" --out "$work/am.txt" 2> "$work/err" \
   && grep -q "^# am62p: $ahdr\$" "$work/am.txt" \
   && [ "$(grep '^am62p | ' "$work/am.txt" | grep -cv ' | 0123abcd | records/am62p/test-run$')" = 0 ]; then
    ok "an am62p console run replaces its header and rows"; else bad "an am62p console run"; cat "$work/err"; fi
usage_err "an am62p console run without --header-text" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}"

sed 1d "$work/console.txt" > "$work/missing.txt"
refused "a missing scene" "$work/t.txt" imx8mp "$work/missing.txt" "${common[@]}"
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
refused "an IP in the header" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" --header-text "$ahdr, board 192.0.2.99"
refused "a /dev/tty path in the header" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" --header-text "$ahdr, /dev/ttyUSB0"
refused "a header without the commit" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" --header-text "records/am62p/test-run"
refused "a header without the record" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" --header-text "commit 0123abcd"
refused "a short commit" "$work/t.txt" imx8mp "$work/console.txt" --commit 0123ab --record records/imx8mp/test-run
refused "a record not under records/" "$work/t.txt" imx8mp "$work/console.txt" --commit 0123abcd --record elsewhere/test-run
# a committed slice as the record: accepted when it exists, in the header, the rows and common-tally.py
slice=tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7
shdr="looked at on HDMI, commit 0123abcd, $slice."
scommon=(--commit 0123abcd --record "$slice")
if py "$work/t.txt" am62p "$work/console.txt" "${scommon[@]}" --header-text "$shdr" --out "$work/sl.txt" 2> "$work/err" \
   && [ "$(grep '^am62p | ' "$work/sl.txt" | grep -c " | 0123abcd | $slice\$")" = "$ncol" ] \
   && py "$work/sl.txt" am62p --check > /dev/null 2>&1; then ok "a console run with an existing slice as its record"
else bad "a console run with an existing slice as its record"; cat "$work/err"; fi
if python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("ct", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
sys.exit(0 if len(m.read_picture_table(sys.argv[2])["columns"]["am62p"]) == int(sys.argv[3]) else 1)' \
   "$here/common-tally.py" "$work/sl.txt" "$ncol"; then ok "common-tally.py reads rows with a slice record"
else bad "common-tally.py reads rows with a slice record"; fi
gone=tools/cts/log/2026-01-01-none-glmark2-0123abcd
refused "a slice that does not exist" "$work/t.txt" am62p "$work/console.txt" --commit 0123abcd --record "$gone" \
    --header-text "0123abcd, $gone"
refused "a header naming a slice that does not exist" "$work/t.txt" am62p "$work/console.txt" "${acommon[@]}" \
    --header-text "$ahdr, $gone"
refused "a path inside a slice" "$work/t.txt" am62p "$work/console.txt" --commit 0123abcd --record "$slice/console.txt" \
    --header-text "0123abcd, $slice/console.txt"
sed "s#$slice\$#$gone#" "$work/sl.txt" > "$work/slgone.txt"
refused "--check on rows whose slice does not exist" "$work/slgone.txt" am62p --check
# the imx8mp header rules (c3 order, X2 named, probe source named, no "NOT looked at by eye")
for case in "without X2|looked at by eye, commit 0123abcd, records/imx8mp/test-run, framebuffer probes" \
            "without the probe source|looked at by eye on the X2, commit 0123abcd, records/imx8mp/test-run" \
            "saying NOT looked at by eye|NOT looked at by eye on the X2, commit 0123abcd, records/imx8mp/test-run, framebuffer" \
            "with the record before the commit|looked at by eye on the X2, records/imx8mp/test-run, commit 0123abcd, framebuffer"; do
    if python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("c", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
try:
    m.check_imx8mp_header("# imx8mp: " + sys.argv[2])
except m.Refused:
    sys.exit(0)
sys.exit(1)' "$tool" "${case#*|}"; then ok "refused: an imx8mp header ${case%%|*}"; else bad "refused: an imx8mp header ${case%%|*}"; fi
done
# --check: a leaking row, a malformed provenance
awk -F' [|] ' 'BEGIN{OFS=" | "} $1=="imx8mp" && !d {$3=$3 " /dev/ttyS0"; d=1} {print}' "$table" > "$work/leak.txt"
refused "--check on a leaking table" "$work/leak.txt" imx8mp --check
awk 'BEGIN{d=0} /^imx8mp \| / && !d {$0=$0 " | 0123abcd"; d=1} {print}' "$table" > "$work/prov4.txt"
refused "--check on a row with a commit and no record" "$work/prov4.txt" imx8mp --check
awk 'BEGIN{d=0} /^imx8mp \| / && !d {$0=$0 " | 0123ABCD | records/imx8mp/x"; d=1} {print}' "$table" > "$work/provhex.txt"
refused "--check on a row whose commit is not lower-case 8 hex" "$work/provhex.txt" imx8mp --check

# ---- --check without a column: every whole-board column of the table, found from the table ----
# the fixture's mali column is a partial one: refused by name; the table without it is sound
refused "--check of every column: a partial mali column" "$table" --check
if grep -q 'column mali:' "$work/err"; then ok "the refusal names mali"; else bad "the refusal does not name mali"; fi
whole=$work/whole.txt
sed -e '/^# mali:/d' -e '/^mali | /d' "$table" > "$whole"
if py "$whole" --check > "$work/all" 2> "$work/err" && grep -q ': imx8mp ok ' "$work/all" \
   && grep -q ': am62p ok ' "$work/all" && ! grep -q ': host ok ' "$work/all"; then
    ok "--check of every column: the board columns, not host"
else bad "--check of every column on the fixture table"; cat "$work/err"; fi
# a whole mali column (a copy of am62p under that name) is checked as any other
{ cat "$whole"; sed -n -e 's/^# am62p:/# mali:/p' -e 's/^am62p | /mali | /p' "$table"; } > "$work/mali.txt"
if py "$work/mali.txt" --check > "$work/all" 2> "$work/err" && grep -q ': mali ok ' "$work/all"; then
    ok "--check of every column checks a whole mali column"; else bad "a whole mali column is not checked"; cat "$work/err"; fi
# an extra column that nothing names: a copy of am62p under a new name, sound, then broken
{ cat "$whole"; sed -n -e 's/^# am62p:/# extra1:/p' -e 's/^am62p | /extra1 | /p' "$table"; } > "$work/extra.txt"
if py "$work/extra.txt" --check > "$work/all" 2> "$work/err" && grep -q ': extra1 ok ' "$work/all"; then
    ok "--check of every column finds an extra column"; else bad "an extra column is not checked"; cat "$work/err"; fi
awk '/^extra1 \| / && !d {d=1; next} {print}' "$work/extra.txt" > "$work/short.txt"
sed '/^# extra1:/d' "$work/extra.txt" > "$work/nohead.txt"
sed '/^extra1 | /d' "$work/extra.txt" > "$work/norows.txt"
for case in "short|with a row missing" "nohead|without its header" "norows|with a header and no rows"; do
    refused "--check of every column: an extra column ${case#*|}" "$work/${case%%|*}.txt" --check
    if grep -q 'column extra1:' "$work/err"; then ok "the refusal names extra1 (${case%%|*})"
    else bad "the refusal does not name extra1 (${case%%|*})"; fi
done
grep -v -e ' | ' -e '^# [a-z0-9]*:' "$table" > "$work/empty.txt"
refused "--check of every column on a table with none" "$work/empty.txt" --check
usage_err "a console run without a column" "$work/t.txt"

# ---- frame-dump records (imx8mp-glmark2-dumps.sh): rows from the PNGs with their record's provenance ----
mkpng() { # file w h r g b: a solid-colour PNG, written with glmark2-fb.py's writer
    python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("fb", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
w, h, r, g, b = map(int, sys.argv[3:8])
m.write_png(sys.argv[2], w, h, [bytes((r, g, b)) * w] * h)' "$here/glmark2-fb.py" "$@"
}
A=aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
B=bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
mkrec() { # records-dir NN stamp r g b commit [w h]: one dump record; commit "-" writes no commit= line
    local d=$1/$3-gm$2-x-0123abcd
    mkdir -p "$d"; mkpng "$d/gm$2-x.png" "${8:-800}" "${9:-600}" "$4" "$5" "$6"
    { echo "board=x2"; [ "$7" = - ] || echo "commit=$7"; } > "$d/meta.txt"
}
row() { awk -F' [|] ' -v n="$2" '$1=="imx8mp"{k++; if(k==n) print}' "$1"; }
scene() { awk -F' [|] ' -v n="$2" '$1=="imx8mp"{k++; if(k==n) print $2}' "$1"; }

# session one (one machine): scenes 3 and 7
d1=$work/dumps1; mkdir -p "$d1"
mkrec "$d1" 03 20261208-1000 10 20 30 "$A"
mkrec "$d1" 07 20261208-1001 0 0 0 "$A"
mkrec "$d1" 03 20261208-0900 99 99 99 "$A"   # older record of scene 3: loses
mkdir -p "$d1/20261208-1002-gm09-x-0123abcd"
mkpng "$d1/20261208-1002-gm09-x-0123abcd/gm09-x.damaged.png" 800 600 1 2 3   # ignored
py "$work/t.txt" imx8mp --dumps "$d1" --out "$work/p1.txt" 2> "$work/err" && ok "partial fill from one record dir" || { bad "partial fill"; cat "$work/err"; }
r3=$(row "$work/p1.txt" 3)
if [[ $r3 == "imx8mp | $(scene "$work/t.txt" 3) | 800x600; probes c 0a141eff, tl 0a141eff, tr 0a141eff, bl 0a141eff, br 0a141eff; crc16 "* ]] \
   && [[ $r3 == *"; mean 10 20 30; black no | aaaa1111 | records/imx8mp/20261208-1000-gm03-x-0123abcd" ]]; then
    ok "a dump row: its probes, its mean, its record's commit and name"; else bad "a dump row: $r3"; fi
if row "$work/p1.txt" 7 | grep -q "probes c 000000ff.*mean 0 0 0; black yes | aaaa1111 | records/imx8mp/20261208-1001-gm07-x-0123abcd\$"; then
    ok "a black dump reads black yes"; else bad "a black dump reads black yes"; fi
# a partial fill touches only the rows of its records
diff <(sed -n '/^imx8mp | /!p' "$work/t.txt") <(sed -n '/^imx8mp | /!p' "$work/p1.txt") > /dev/null && ok "partial fill: header and other columns kept" || bad "partial fill changed other lines"
keep=$(paste -d'\n' <(grep '^imx8mp | ' "$work/t.txt") <(grep '^imx8mp | ' "$work/p1.txt") | paste - - | awk -F'\t' '$1!=$2' | wc -l)
if [ "$keep" = 2 ]; then ok "partial fill replaced only the rows that have a record"; else bad "partial fill replaced $keep rows"; fi
if py "$work/p1.txt" imx8mp --check > /dev/null 2>&1; then ok "--check on a mixed column (old and new rows)"; else bad "--check on a mixed column"; fi
cp "$work/t.txt" "$work/ip2.txt"; py "$work/ip2.txt" imx8mp --dumps "$d1" --in-place 2> /dev/null
if cmp -s "$work/ip2.txt" "$work/p1.txt"; then ok "partial fill --in-place equals --out"; else bad "partial fill --in-place differs"; fi

# session two (another machine, another record dir, another commit): scenes 7 (again) and 12
d2=$work/dumps2; mkdir -p "$d2"
mkrec "$d2" 07 20261209-1000 40 40 40 "$B"
mkrec "$d2" 12 20261209-1001 50 60 70 "$B"
py "$work/p1.txt" imx8mp --dumps "$d2" --out "$work/p2.txt" 2> "$work/err" && ok "partial fill from a second record dir" || { bad "second fill"; cat "$work/err"; }
if [ "$(row "$work/p2.txt" 3)" = "$(row "$work/p1.txt" 3)" ]; then ok "the first dir's row stays with its own provenance"; else bad "the first dir's row changed"; fi
if row "$work/p2.txt" 7 | grep -q "mean 40 40 40; black no | bbbb2222 | records/imx8mp/20261209-1000-gm07-x-0123abcd\$" \
   && row "$work/p2.txt" 12 | grep -q "mean 50 60 70; black no | bbbb2222 | records/imx8mp/20261209-1001-gm12-x-0123abcd\$"; then
    ok "the second dir's rows carry the second commit and their records"; else bad "the second dir's rows"; fi

# the commit of a record without commit=: --commit stands in; a disagreeing --commit is refused
d3=$work/dumps3; mkdir -p "$d3"; mkrec "$d3" 05 20261210-1000 1 2 3 -
refused "a record with no commit= and no --commit" "$work/t.txt" imx8mp --dumps "$d3"
if py "$work/t.txt" imx8mp --dumps "$d3" --commit cccc3333 --out "$work/p3.txt" 2> /dev/null \
   && row "$work/p3.txt" 5 | grep -q ' | cccc3333 | records/imx8mp/20261210-1000-gm05-x-0123abcd$'; then
    ok "--commit stands in for a record without commit="; else bad "--commit stands in"; fi
refused "a --commit that disagrees with the record's" "$work/t.txt" imx8mp --dumps "$d1" --commit cccc3333
mkrec "$work/wrongsize" 01 20261208-1000 1 2 3 "$A" 64 48
refused "a dump of the wrong size (64x48)" "$work/t.txt" imx8mp --dumps "$work/wrongsize"
refused "no dump records" "$work/t.txt" imx8mp --dumps "$work"/nothing
usage_err "--dumps with --header-text" "$work/t.txt" imx8mp --dumps "$d1" --record records/imx8mp/x --header-text x

# ---- the header step: from the rows only, no records directory ----
cp "$work/p2.txt" "$work/h.txt"
refused "the header step on an incomplete column" "$work/h.txt" imx8mp --header --in-place
if cmp -s "$work/h.txt" "$work/p2.txt"; then ok "a refused header step writes nothing"; else bad "a refused header step wrote"; fi
usage_err "--header on another column" "$work/p2.txt" am62p --header
usage_err "--header with --header-text" "$work/p2.txt" imx8mp --header --header-text x
# a complete column from two record dirs (two sessions, two commits), then the header
f1=$work/full1; f2=$work/full2; mkdir -p "$f1" "$f2"
for i in $(seq 1 "$ncol"); do
    if [ "$i" -le 20 ]; then mkrec "$f1" "$(printf %02d "$i")" 20261211-1100 "$i" 5 6 "$A"
    else mkrec "$f2" "$(printf %02d "$i")" 20261212-1100 "$i" 5 6 "$B"; fi
done
py "$work/t.txt" imx8mp --dumps "$f1" --out "$work/c1.txt" 2> /dev/null
py "$work/c1.txt" imx8mp --dumps "$f2" --out "$work/c2.txt" 2> /dev/null
if [ "$(grep '^imx8mp | ' "$work/c2.txt" | grep -cvE ' [|] [0-9a-f]{8} [|] records/imx8mp/[^ ]+$')" = 0 ]; then
    ok "two partial fills complete the column"; else bad "two partial fills do not complete the column"; fi
if py "$work/c2.txt" imx8mp --header --out "$work/hdr.txt" 2> "$work/err"; then ok "the header step on a complete column"
else bad "the header step on a complete column"; cat "$work/err"; fi
h=$(grep '^# imx8mp:' "$work/hdr.txt")
if grep -qE "$c3" <<< "$h" && ! grep -q 'NOT looked at by eye' <<< "$h" && grep -qw X2 <<< "$h" \
   && grep -q framebuffer <<< "$h"; then ok "the header passes c3, says X2 and framebuffer"; else bad "the header: $h"; fi
if grep -q aaaa1111 <<< "$h" && grep -q bbbb2222 <<< "$h" \
   && grep -qF records/imx8mp/20261211-1100-gm01-x-0123abcd <<< "$h" \
   && grep -qF "records/imx8mp/20261212-1100-gm$(printf %02d "$ncol")-x-0123abcd" <<< "$h"; then
    ok "the header names both commits and the records of the rows"; else bad "the header misses a commit or record"; fi
if py "$work/hdr.txt" imx8mp --check > /dev/null 2>&1; then ok "--check on the headed table"; else bad "--check on the headed table"; fi
if diff <(grep -v '^# imx8mp:' "$work/c2.txt") <(grep -v '^# imx8mp:' "$work/hdr.txt") > /dev/null; then
    ok "the header step changes the header only"; else bad "the header step changed other lines"; fi
py "$work/hdr.txt" imx8mp --header --out "$work/hdr2.txt" 2> /dev/null
if cmp -s "$work/hdr.txt" "$work/hdr2.txt"; then ok "the header step is idempotent"; else bad "the header step is not idempotent"; fi
# a complete column whose one row is old again: refused
awk 'BEGIN{d=0} /^imx8mp \| / && !d {sub(/ [|] [0-9a-f]{8} [|] records\/[^ ]+$/, ""); d=1} {print}' "$work/c2.txt" > "$work/c2old.txt"
refused "the header step with one old row left" "$work/c2old.txt" imx8mp --header

# common-tally.py reads a table whose rows carry provenance
if COMMON_TALLY_PICTURES="$work/hdr.txt" python3 -I -c 'import importlib.util as u, sys
s = u.spec_from_file_location("ct", sys.argv[1]); m = u.module_from_spec(s); s.loader.exec_module(m)
t = m.read_picture_table(sys.argv[2])
sys.exit(0 if t["columns"]["imx8mp"] and all(v["size"] == (800, 600) for v in t["columns"]["imx8mp"].values()) else 1)' \
   "$here/common-tally.py" "$work/hdr.txt"; then ok "common-tally.py reads rows with provenance"; else bad "common-tally.py reads rows with provenance"; fi

if cmp -s "$table" "$work/t.txt"; then ok "fixture table untouched"; else bad "fixture table changed"; fi

if [ "$fail" = 0 ]; then echo "glmark2-pictures-column-selftest: all ok"; else echo "glmark2-pictures-column-selftest: FAILED"; fi
exit "$fail"
