#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board. Self-test of imx8mp-gles3-slice.py --campaign in its Armadillo-X2 name form: a synthetic run
# directory (rows53-54 of the frozen table under tools/cts/testdata/imx8mp-gles3-e2e, one made-up console per entry,
# the fixture's x2-lines.txt and x2-results.tsv) written with IMX8MP_BOARD=x2 and with --out named
# <date>-x2-gles3-<sha8>-rows53-54 gives a slice that `slices.py check` accepts and that carries board=x2, set=gles3,
# listed=all and 'Armadillo-X2' in slice.txt; the families command reads it (--board x2 --set gles3). The older
# --out name (imx8mp-gles3-x2) carries board=x2 too when IMX8MP_BOARD is not x2, and IMX8MP_BOARD=x2 with another --out name is refused.
# No case count is pinned. Scratch under $TMPDIR, never /tmp.
# usage: bash tools/cts/selftest_imx8mp_gles3_slice.sh
#
# imx8mp-gles3-slice.py --campaign in its Armadillo-X2 name form
# (<date>-x2-gles3-<sha8>-rows<a>-<b>): a synthetic run written with
# IMX8MP_BOARD=x2 carries board=x2, set=gles3, listed=all and 'Armadillo-X2',
# passes slices.py check and is read by slices.py families. No case count.
# gate-row: row: tools   selftest_imx8mp_gles3_slice.sh (an X2 GLES3 slice from a synthetic run: board=x2, set=gles3, listed=all)
# gate-row: run: selftest_row tools/cts/selftest_imx8mp_gles3_slice.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/imx8mp-gles3-slice.py
slice=$here/testdata/imx8mp-gles3-slice
base=${TMPDIR:-$PWD}
case "$(cd "$base" && pwd -P)" in /tmp | /tmp/* | /var/tmp | /var/tmp/*) echo "selftest: refusing scratch under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "$base/x2-slice-selftest.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
FROZEN=$here/testdata/imx8mp-gles3-e2e/tools/cts
TABLE=$FROZEN/imx8mp-gles3-tree.txt
MUST=$tmp/gles3-mustpass.txt
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" > "$MUST" || exit 2
full=9bc82915e06367b46e3a62b644dbf2bb659d72ad
h8=${full:0:8}
nfail=0
ok() { echo "ok: $*"; }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }

mkdir -p "$tmp/runs/20261210-0100-e52-$h8" "$tmp/runs/20261210-0110-e53-$h8" "$tmp/tally" "$tmp/log"
cp "$slice/x2-results.tsv" "$tmp/tally/results.tsv"
printf '| entry | begun |\n|---|---|\n' > "$tmp/tally/rows.md"
cat > "$tmp/con.py" <<'PYEOF'
# con.py HERE OUT ENTRY TABLE MUST [fail=CASE]: a synthetic console of one entry, all its mustpass cases
import importlib.util, os, sys
here, out, ent, table, must = sys.argv[1:6]
fails = {a[5:] for a in sys.argv[6:] if a.startswith('fail=')}
sp = importlib.util.spec_from_file_location('m', os.path.join(here, 'imx8mp-gles3-merge.py'))
m = importlib.util.module_from_spec(sp)
sp.loader.exec_module(m)
t = m.load_table(table)
cases = m.entry_cases([t[int(ent)]], must)[0]
lines, n = ['01:00:00 *** Booting Zephyr OS ***'], 0
for c in cases:
    st = 'Fail' if c in fails else 'Pass'
    lines += ["01:00:01 Test case '%s'.." % c, '01:00:01   %s' % st, '01:00:01 deqp: %s %s' % (st, c)]
    n += 1
lines.append('01:00:02 deqp: summary: %d cases begun, %d with a result, 0 without' % (n, n))
open(out, 'w').write('\n'.join(lines) + '\n')
PYEOF
f1=dEQP-GLES3.functional.state_query.texture.texture_2d_array_is_texture
f2=dEQP-GLES3.functional.state_query.texture.texture_2d_array_texture_base_level_gettexparameterf
python3 -I "$tmp/con.py" "$here" "$tmp/runs/20261210-0100-e52-$h8/console.txt" 52 "$TABLE" "$MUST" || exit 2
python3 -I "$tmp/con.py" "$here" "$tmp/runs/20261210-0110-e53-$h8/console.txt" 53 "$TABLE" "$MUST" fail=$f1 fail=$f2 || exit 2

go() { # out-dir: the tool on the synthetic run
	local o=$1
	shift
	python3 -I "$tool" --table "$TABLE" --mustpass "$MUST" --campaign --commit "$full" --rows 53-54 --date 2026-12-10 \
		--lines "$slice/x2-lines.txt" --records "$tmp/runs" --results "$tmp/tally/results.tsv" --out "$o" "$@"
}
name=2026-12-10-x2-gles3-$h8-rows53-54
out=$tmp/log/$name
IMX8MP_BOARD=x2 go "$out" > "$tmp/w.log" 2>&1 && ok "x2 slice written" || bad "refused: $(cat "$tmp/w.log")"
python3 -I "$here/slices.py" check "$out" > "$tmp/c.log" 2>&1 && ok "slices.py check passes" || bad "check: $(cat "$tmp/c.log")"
for kv in board=x2 set=gles3 listed=all result=cases "commit=$full"; do
	grep -qx "$kv" "$out/slice.txt" && ok "slice.txt has $kv" || bad "slice.txt lacks $kv"
done
grep -q '^scope=.*Armadillo-X2' "$out/slice.txt" && ok "scope= says Armadillo-X2" || bad "scope= lacks Armadillo-X2"
grep -q "^$f1	Fail	" "$out/cases.tsv" && grep -q '	Pass	' "$out/cases.tsv" \
	&& ok "cases.tsv lists Fail and Pass cases (listed=all)" || bad "cases.tsv lacks a Fail or a Pass row"
grep -q 'Armadillo-X2' "$out/README.md" && grep -qF "\`$name\`" "$out/README.md" \
	&& ok "README names the slice and the X2" || bad "README: name or X2 missing"
mkdir -p "$tmp/no-rules"
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# other: a rule that names none of the cases\n# Cause: none\n# issue: none yet\ndEQP-GLES3.nothing.*\n' > "$tmp/no-rules/other.txt"
python3 -I "$here/slices.py" families --log "$tmp/log" --board x2 --set gles3 --rules "$tmp/no-rules" > "$tmp/f.log" 2>&1
grep -q "$f1" "$tmp/f.log" && ok "families (--board x2 --set gles3) reads the slice and lists its Fail as unclassified" \
	|| bad "families on the slice: $(head -5 "$tmp/f.log")"
# IMX8MP_BOARD=x2 with another --out name is refused, not written under the wrong name
IMX8MP_BOARD=x2 go "$tmp/log/2026-12-10-imx8mp-gles3-x2-$h8-rows53-54" > "$tmp/o.log" 2>&1
rc=$?
[ $rc = 2 ] && [ ! -e "$tmp/log/2026-12-10-imx8mp-gles3-x2-$h8-rows53-54/slice.txt" ] \
	&& ok "IMX8MP_BOARD=x2 with the older --out name is refused" || bad "older name under IMX8MP_BOARD=x2: rc=$rc"
# without IMX8MP_BOARD, the older name is still an X2 slice: board=x2
old=$tmp/log/2026-12-10-imx8mp-gles3-x2-$h8-rows53-54
env -u IMX8MP_BOARD bash -c "$(declare -f go); tool=$tool TABLE=$TABLE MUST=$MUST full=$full slice=$slice tmp=$tmp; go $old" > "$tmp/d.log" 2>&1 \
	&& python3 -I "$here/slices.py" check "$old" >> "$tmp/d.log" 2>&1 && grep -qx 'board=x2' "$old/slice.txt" && ok "the older name carries board=x2 and passes slices.py check" || bad "older name: $(cat "$tmp/d.log")"
[ "$nfail" = 0 ] && echo "x2 slice selftest: all ok" || { echo "x2 slice selftest: $nfail failed" >&2; exit 1; }
