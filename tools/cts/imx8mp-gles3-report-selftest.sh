#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-gles3-report-selftest.sh - synthetic i.MX8MP dEQP-GLES3 slice records (built as in
# imx8mp-gles3-pipeline-selftest.sh) through imx8mp-gles3-report.py: a complete run and an incomplete one,
# a complete run whose records begin cases outside the mustpass list (not PARTIAL, the row sums to the
# mustpass count), the three real 9bc82915 slices alone (PARTIAL, exit 1) and completed with synthetic
# slices (exit 0), the record order by first row, and that no ROADMAP.md draft and no --apply are left
# (no document keeps a copy of the result). --names (per slice and entry verdict counts and the
# not-Pass names) on a small fixture and on the three real slices, the default output unchanged before it.
# Campaign selection: --campaign SHA8, --campaign all (every slice given, as the cases above run), and the
# default, the commit declared in tools/cts/imx8mp-gles3-campaign.txt (whatever it names: a synthetic
# campaign at it is generated; it is read with the live cause map less its accepted-shortfall rows, which describe
# the real campaign at that commit, through --causes).
# The three real slices are read from tools/cts/testdata/imx8mp-gles3-report/ (their README.md, results.tsv
# and crc-resolved.tsv as recorded, the files report.py reads), not from tools/cts/log, which grows. The table
# and the mustpass list are the frozen copies under tools/cts/testdata/imx8mp-gles3-e2e/tools/cts/ (the ones
# those slices ran against), never the live ones: the entry and case counts below are theirs.
#
#   TMPDIR=<dir> sh tools/cts/imx8mp-gles3-report-selftest.sh
#
# Host only. Everything is written under $TMPDIR (never /tmp) and removed at the end.
# gate-row: row: tools   imx8mp-gles3-report-selftest.sh (i.MX8MP GLES3 slice records drafted into the result and issue comment)
# gate-row: run: selftest_row tools/cts/imx8mp-gles3-report-selftest.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
REPORT=$HERE/imx8mp-gles3-report.py
: "${TMPDIR:?set TMPDIR to a directory (synthetic records are never written to /tmp)}"
[ -d "$TMPDIR" ] || { echo "TMPDIR is not a directory" >&2; exit 2; }
case $(cd "$TMPDIR" && pwd -P) in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "TMPDIR must not be under /tmp" >&2; exit 2 ;; esac
work=$(mktemp -d "$TMPDIR/imx8mp-report-XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
FROZEN=$HERE/testdata/imx8mp-gles3-e2e/tools/cts
TABLE=$FROZEN/imx8mp-gles3-tree.txt
MUST=$work/gles3-mustpass.txt
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" > "$MUST" || exit 2
export TABLE MUST
# the frozen list's case count, plain and as the drafts print it (thousands comma)
MP=$(grep -vc -e '^#' -e '^[[:space:]]*$' "$MUST")
commas() { python3 -I -c 'import sys; print("{:,}".format(int(sys.argv[1])))' "$1"; }
MPC=$(commas "$MP")

fails=0
ok() { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
expect() { if [ "$2" = 0 ]; then ok "$1"; else bad "$1"; fi; }

C1=0123456789abcdef0123456789abcdef01234567

cat > "$work/gen.py" <<'PY'
# gen.py ROOT HERE COMMIT [EXTRA [CUTS]]
#   EXTRA: 0 none; 1 out-of-list cases beyond the mustpass list (extra passes on every 5th entry, a named
#          out-of-list Fail on every 9th); 2 as 1, plus 2 extra NotSupported on entry 7
#   CUTS:  'a-b:name,...' (0-based entry spans, end exclusive), default three slices dated 2026-11-10
import importlib.util, os, sys
root, here, commit = sys.argv[1:4]
extra = int(sys.argv[4]) if len(sys.argv) > 4 else 0
spec = importlib.util.spec_from_file_location('merge', os.path.join(here, 'imx8mp-gles3-merge.py'))
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
table = m.load_table(os.environ['TABLE'])
per = m.entry_cases(table, os.environ['MUST'])
n = len(table)
if len(sys.argv) > 5:
    cut, names = [], []
    for part in sys.argv[5].split(','):
        span, nm = part.split(':')
        a, b = span.split('-')
        cut.append((int(a), int(b))); names.append(nm)
else:
    cut = [(0, 45), (45, 90), (90, n)]
    names = ['2026-11-10-imx8mp-gles3-%s-rows%03d-%03d' % (commit[:8], a + 1, b) for a, b in cut]

def row(i):
    c = per[i]; k = len(c)
    fail, ns, other, named = 0, 0, 0, []
    if i % 7 == 1 and k >= 3:
        fail, ns, named = 1, 1, [c[1]]
    if i % 11 == 2 and k >= 2:
        other = 1
    begun, passed = k, k - fail - ns - other
    if extra and i % 5 == 0:          # a wildcard that also selects 3 passing cases outside the list
        begun, passed = begun + 3, passed + 3
    if extra and i % 9 == 4:          # and one failing case outside the list, named
        begun, fail = begun + 1, fail + 1
        named.append('dEQP-GLES3.functional.zz_outside_mustpass.case_%d' % i)
    if extra == 2 and i == 7:
        begun, ns = begun + 2, ns + 2
    return (i, table[i], begun, passed, fail, ns, other, 0, ';'.join(named) or '-')

for (a, b), nm in zip(cut, names):
    d = os.path.join(root, nm)
    os.makedirs(d)
    rows = [row(i) for i in range(a, b)]
    with open(os.path.join(d, 'README.md'), 'w') as f:
        f.write('# i.MX8MP dEQP-GLES3 slice (synthetic)\n\norigin/main %s\n' % commit)
        for r in rows:
            f.write('board.sh imx8mp e%02d rc=0 verdict=done resets=absent\n' % r[0])
    with open(os.path.join(d, 'results.tsv'), 'w') as f:
        f.write("# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (';'-separated)\n")
        for r in rows:
            f.write('\t'.join(str(x) for x in r) + '\n')
PY
python3 -I "$work/gen.py" "$work" "$HERE" "$C1" || { echo "generator failed" >&2; exit 2; }
mapfile -t S < <(ls -d "$work"/*-imx8mp-gles3-*/)
[ ${#S[@]} = 3 ] || { echo "generator wrote an unexpected layout" >&2; exit 2; }

echo "== complete run"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[@]}" > "$work/full.out" 2> "$work/full.err"; rc=$?
expect "complete run exits 0" "$rc"
grep -q "$C1" "$work/full.out"; expect "full commit is present" $?
grep -q '`01234567`' "$work/full.out"; expect "short sha is present" $?
grep -q PARTIAL "$work/full.out"; [ $? = 1 ]; expect "no PARTIAL in a complete run" $?
grep -q '133 of 133 entries run' "$work/full.out"; expect "133 entries named" $?
# the slices.py command, in the result bullet (wrapped) and the Remains line
STATE='tools/cts/slices.py state --board imx8mp,x2 --set gles3'
cmds() { tr '\n' ' ' < "$1" | tr -s ' ' | grep -o "\`$STATE[^\`]*\`"; }
[ "$(cmds "$work/full.out")" = "$(printf '`%s --commit %s --cases`\n' "$STATE" "$C1" "$STATE" "$C1")" ]
expect "one commit: both slices.py commands carry --commit with its 40 digits" $?
want=$(python3 "$HERE/imx8mp-gles3-merge.py" --table "$TABLE" --mustpass "$MUST" --totals "${S[@]}" | python3 -c '
import sys
for l in sys.stdin:
    f = l.split()
    if f and f[0] == "total":
        print("| " + " | ".join("{:,}".format(int(x)) for x in f[3:8]) + " |")')
[ -n "$want" ] && grep -qxF "$want" "$work/full.out"; expect "totals row equals merge --totals ($want)" $?
for h in 'result (' 'issue #24'; do
	grep -q "^--- .*$h" "$work/full.out"; expect "block headed $h" $?
done
sed -n '/^--- result/,/^--- GitHub/p' "$work/full.out" | tr '\n' ' ' | tr -s ' ' | grep -q '; 0 resets (every entry run'; expect "the result block says 0 resets" $?
grep -q -- '--- ROADMAP\|--- anchors' "$work/full.out"; [ $? = 1 ]; expect "no ROADMAP.md draft and no anchors block" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --apply "$work" "${S[@]}" > /dev/null 2>&1; [ $? = 2 ]; expect "--apply is gone: a usage error" $?

echo "== record names: numeric slice order, no absolute path"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[2]}" "${S[1]}" "${S[0]}" > "$work/ord.out" 2>&1; rc=$?
expect "slices given in reverse order: exit 0" "$rc"
grep -qF "$work" "$work/ord.out"; [ $? = 1 ]; expect "no absolute path of the scratch directory in the drafts" $?
python3 - "$work/ord.out" <<'PY'
import re, sys
t = open(sys.argv[1]).read()
line = [l for l in t.splitlines() if l.startswith('- Records:')][-1]   # the issue comment's (the result bullet wraps)
rows = [int(x) for x in re.findall(r'-rows(\d+)-', line)]
sys.exit(0 if len(rows) == 3 and rows == sorted(rows) and 'tools/cts/log/' in line else 1)
PY
expect "Records lists the slices by their first row (rows001 before rows0xx), as tools/cts/log/<name>" $?

echo "== incomplete run (entries 90-132 missing)"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[0]}" "${S[1]}" > "$work/part.out" 2> "$work/part.err"; rc=$?
expect "incomplete run exits 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
grep -q 'PARTIAL' "$work/part.out"; expect "marked PARTIAL" $?
grep -q '90-132' "$work/part.out"; expect "the missing entries 90-132 are named" $?
grep -q "$C1" "$work/part.out"; expect "drafts are still printed (commit present)" $?
grep -q '^--- GitHub issue #24 comment' "$work/part.out"; expect "issue comment still printed" $?

echo "== a reset verdict"
rs="$work/reset"; cp -r "${S[1]}" "$rs"
sed -i 's/e46 rc=0 verdict=done resets=absent/e46 rc=0 verdict=done_with_resets resets=2/' "$rs/README.md"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all "${S[0]}" "$rs" "${S[2]}" > "$work/rs.out" 2>&1; rc=$?
{ [ "$rc" = 1 ] && grep -q PARTIAL "$work/rs.out" && grep -q 'e46' "$work/rs.out"; }; expect "reset verdict: exit 1, PARTIAL, e46 named" $?

FIX=$HERE/testdata/imx8mp-gles3-report

cat > "$work/gen1.py" <<'PY'
# one record rerunning entry <i>: begun and passed k+<add> times (k = its mustpass cases), same commit
import importlib.util, os, sys
d, here, commit, i, add = sys.argv[1:6]
i, add = int(i), int(add)
spec = importlib.util.spec_from_file_location('merge', os.path.join(here, 'imx8mp-gles3-merge.py'))
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
table = m.load_table(os.environ['TABLE'])
per = m.entry_cases(table, os.environ['MUST'])
k = len(per[i])
os.makedirs(d)
with open(os.path.join(d, 'README.md'), 'w') as f:
    f.write('# rerun of entry %d (synthetic)\n\norigin/main %s\n' % (i, commit))
    f.write('board.sh imx8mp e%02d rc=0 verdict=done resets=absent\n' % i)
with open(os.path.join(d, 'results.tsv'), 'w') as f:
    f.write('# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n')
    f.write('\t'.join(str(x) for x in (i, table[i], k + add, k + add, 0, 0, 0, 0, '-')) + '\n')
PY

echo "== an entry in two slices, begun counted once"
python3 -I "$work/gen1.py" "$work/dup1" "$HERE" "$C1" 46 500 || { echo "rerun generator failed" >&2; exit 2; }
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[@]}" "$work/dup1" > "$work/dup.out" 2>&1; rc=$?
{ [ "$rc" = 1 ] && grep -q PARTIAL "$work/dup.out" && grep -q 'entry 46 is in both' "$work/dup.out"; }
expect "entry in two slices: exit 1, PARTIAL, entry 46 named" $?
grep -Fq "Totals over the $MPC mustpass cases ($MPC begun)" "$work/dup.out"
expect "the rerun is not summed into begun ($MPC, not $(commas $((MP + 500))) of $MPC)" $?

echo "== a constructed overcount is named, never printed silently"
python3 -I "$work/gen1.py" "$work/dup2" "$HERE" "$C1" 46 5000 || { echo "rerun generator failed" >&2; exit 2; }
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$work/dup2" "${S[@]}" > "$work/over.out" 2>&1; rc=$?
{ [ "$rc" = 1 ] && grep -q PARTIAL "$work/over.out" && grep -q 'entry 46 is in both' "$work/over.out" \
	&& grep -qF '5,000 results the records give beyond' "$work/over.out" && grep -qF "records begin $(commas $((MP + 5000))) cases" "$work/over.out"; }
expect "overcount: exit 1, PARTIAL for the entry in two slices, the 5,000 excess and the raw $(commas $((MP + 5000))) named" $?
tr '\n' ' ' < "$work/over.out" | grep -Fq "$MPC mustpass cases (each counted once, $MPC begun)"
expect "result draft: begun never above its mustpass count" $?
grep -Fq "Totals over the $MPC mustpass cases ($MPC begun)" "$work/over.out"
expect "issue comment: each mustpass case counted once (the 5,000-case excess not printed as begun)" $?
grep -q '^- Mustpass cases only: 5,000 results' "$work/over.out"
expect "the mustpass-only rule is stated in the result draft" $?

cat > "$work/row.py" <<'PY'
# row.py OUT: the result table row of a report output as "pass fail ns other none sum"
import re, sys
t = open(sys.argv[1]).read()
r = [l for l in t.splitlines() if re.fullmatch(r'\| [0-9,]+ \| [0-9,]+ \| [0-9,]+ \| [0-9,]+ \| [0-9,]+ \|', l)]
if len(r) != 1:
    sys.exit('no single five-number row')
v = [int(x.replace(',', '')) for x in re.findall(r'[0-9,]+', r[0])]
print(' '.join(map(str, v + [sum(v)])))
PY
sums_to() { set -- $(python3 -I "$work/row.py" "$1" 2>/dev/null); [ "${6:-}" = "$MP" ]; }

echo "== complete run whose records begin cases outside the mustpass list"
mkdir "$work/x1" "$work/x2"
python3 -I "$work/gen.py" "$work/x1" "$HERE" "$C1" 1 || { echo "generator failed" >&2; exit 2; }
python3 -I "$work/gen.py" "$work/x2" "$HERE" "$C1" 2 || { echo "generator failed" >&2; exit 2; }
mapfile -t X1 < <(ls -d "$work"/x1/*-imx8mp-gles3-*/)
mapfile -t X2 < <(ls -d "$work"/x2/*-imx8mp-gles3-*/)
python3 "$HERE/imx8mp-gles3-merge.py" --table "$TABLE" --mustpass "$MUST" --totals "${X1[@]}" 2>/dev/null | awk '$1=="total"{exit !($3>$2)}'
expect "the synthetic records begin more cases than the mustpass list has (merge --totals begun > mustpass)" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${X1[@]}" > "$work/x1.out" 2>&1; rc=$?
expect "out-of-list cases: exit 0" "$rc"
grep -q PARTIAL "$work/x1.out"; [ $? = 1 ]; expect "out-of-list cases: no PARTIAL marker" $?
sums_to "$work/x1.out"; expect "out-of-list cases: the five-number row sums to the $MP mustpass cases" $?
[ "$(python3 -I "$work/row.py" "$work/x1.out")" = "$(python3 -I "$work/row.py" "$work/full.out")" ]
expect "out-of-list passes and named out-of-list fails are left out: the row equals the run without them" $?
grep -q '^note: mustpass cases only: [0-9,]* results' "$work/x1.out" && grep -q '^- Mustpass cases only:' "$work/x1.out"
expect "the left-out cases are named in a note and in the result draft" $?
grep -Fq "Totals over the $MPC mustpass cases ($MPC begun)" "$work/x1.out"
expect "out-of-list cases: begun is the mustpass count" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${X2[@]}" > "$work/x2.out" 2>&1; rc=$?
{ [ "$rc" = 0 ] && ! grep -q PARTIAL "$work/x2.out" && sums_to "$work/x2.out"; }
expect "extra NotSupported cases too: exit 0, no PARTIAL, the row sums to $MP" $?

echo "== the three real 9bc82915 slices"
# the three Verdin slices only (later X2 slices of the campaign sit beside them in tools/cts/log), frozen in the fixture
mapfile -t REAL < <(ls -d "$FIX"/*-imx8mp-gles3-9bc82915-rows01-13/ "$FIX"/*-imx8mp-gles3-9bc82915-rows17-34/ "$FIX"/*-imx8mp-gles3-9bc82915-rows35-51/ 2>/dev/null)
if [ ${#REAL[@]} = 3 ]; then
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${REAL[@]}" > "$work/real.out" 2>&1; rc=$?
	{ [ "$rc" = 1 ] && grep -q '^\*\*\* PARTIAL' "$work/real.out" && grep -q 'no record: 85 of 133 entries (13-15, 51-132)' "$work/real.out"; }
	expect "real slices: exit 1, PARTIAL, entries 13-15, 51-132 named" $?
	sums_to "$work/real.out"; expect "real slices: the row sums to the $MP mustpass cases" $?
	# Complete the campaign with synthetic records of the missing entries at the same commit; the real
	# records begin 29,594 cases for 28,459 mustpass cases. Names out of lexical order and old mtimes.
	C9=$(python3 -I - "${REAL[0]}" <<'PY'
import re, sys, os
for n in sorted(os.listdir(sys.argv[1])):
    if n.lower().startswith('readme'):
        m = re.search(r'\b[0-9a-f]{40}\b', open(os.path.join(sys.argv[1], n), errors='replace').read())
        if m: print(m.group(0)); break
PY
)
	mkdir "$work/fill"
	python3 -I "$work/gen.py" "$work/fill" "$HERE" "${C9:-9bc82915}" 0 \
		"13-16:2026-12-02-imx8mp-gles3-9bc82915-rows14-16,51-107:2026-12-01-imx8mp-gles3-9bc82915-rows52-107,107-133:2026-11-30-imx8mp-gles3-9bc82915-rows108-133" \
		|| { echo "generator failed" >&2; exit 2; }
	touch -d 2026-11-01 "$work"/fill/*-rows14-16
	mapfile -t FILL < <(ls -d "$work"/fill/*/)
	# The frozen 9bc82915 record of e26 is truly short (500 of its 623 mustpass cases began, verdict=done), which
	# merge.py --check refuses. That is asserted first; the scratch copy is then completed for the rest of the chain.
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${FILL[@]}" "${REAL[@]}" > "$work/short.out" 2>&1; rc=$?
	{ [ "$rc" = 1 ] && grep -q 'e26: begun 500 of 623 mustpass' "$work/short.out"; }; expect "real slices as recorded: exit 1, the short e26 named" $?
	mkdir "$work/realc"; REALC=()
	for d in "${REAL[@]}"; do cp -r "$d" "$work/realc/"; REALC+=("$work/realc/$(basename "$d")/"); done
	awk -F'\t' 'BEGIN { OFS = "\t" } $1 == 26 && $3 == 500 { $3 = 623; $4 += 123 } { print }' "${REAL[1]}results.tsv" > "${REALC[1]}results.tsv"
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${FILL[@]}" "${REALC[@]}" > "$work/real133.out" 2>&1; rc=$?
	expect "real slices completed: exit 0" "$rc"
	grep -q PARTIAL "$work/real133.out"; [ $? = 1 ]; expect "real slices completed: no PARTIAL although they begin cases outside the list" $?
	sums_to "$work/real133.out"; expect "real slices completed: the row sums to the $MP mustpass cases" $?
	python3 - "$work/real133.out" <<'PY'
import re, sys
t = open(sys.argv[1]).read()
first = lambda s: [int(x) for x in re.findall(r'-rows(\d+)-', s)]
rec = ' '.join(l.strip() for l in t.split('--- result')[1].split('--- GitHub issue #24')[0].splitlines())
rec = rec.split('Records:')[1].split(';')[0]
issue = [l for l in t.splitlines() if l.startswith('- Records:')][-1]   # the issue comment's (the result bullet wraps)
want = [1, 14, 17, 35, 52, 108]
sys.exit(0 if first(rec) == first(issue) == want else 1)
PY
	expect "records in the result and issue drafts by first row: rows01, rows14, rows17, rows35, rows52, rows108" $?
	REPORT_FMT=$work/real133.out
	MIXED=1
else
	bad "real slices: expected 3 $FIX/*-imx8mp-gles3-9bc82915-rows* directories, found ${#REAL[@]}"
	REPORT_FMT=$work/full.out
fi

# The campaign measured on two boards: the three real slices on the Verdin, the missing entries (synthetic, fake
# data) as X2 slices whose README says so. Which board measured which entries is read from the records.
echo "== a mixed campaign: Verdin and Armadillo-X2 slices"
blk() { sed -n '/^--- GitHub issue #24/,$p' "$1"; }
sec() { sed -n "/^--- $2/,/^--- /p" "$1" | sed '$d' | tr '\n' ' ' | tr -s ' '; }
if [ -n "${MIXED:-}" ]; then
	mkdir "$work/mixfill"
	for d in "${FILL[@]}"; do
		cp -r "$d" "$work/mixfill/$(basename "$d")"
		r="$work/mixfill/$(basename "$d")/README.md"
		sed -i 's/board\.sh imx8mp/board.sh x2/' "$r"
		printf '\nMeasured on the Armadillo-X2.\n' >> "$r"
	done
	mapfile -t MFILL < <(ls -d "$work"/mixfill/*/)
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${MFILL[@]}" "${REALC[@]}" > "$work/mix.out" 2>&1; rc=$?
	expect "mixed complete: exit 0" "$rc"
	grep -q PARTIAL "$work/mix.out"; [ $? = 1 ]; expect "mixed complete: no PARTIAL (X2 slices are full records)" $?
	grep -qi 'unknown' "$work/mix.out"; [ $? = 1 ]; expect "mixed complete: no unknown board" $?
	sums_to "$work/mix.out"; expect "mixed complete: the row sums to the $MP mustpass cases" $?
	XM='entries 0-12 and 16-50 on the Verdin iMX8M Plus, 13-15 and 51-132 on the Armadillo-X2'
	sec "$work/mix.out" 'result' | grep -qF "measured on $XM, 2026-11-10:"; expect "mixed complete: the result names both boards with their entries" $?
	blk "$work/mix.out" | grep -qF "measured on $XM"; [ $? = 0 ] || blk "$work/mix.out" | grep -q 'Boards:'; expect "mixed complete: the #24 block names the boards" $?
	grep -qF "$work" "$work/mix.out"; [ $? = 1 ]; expect "mixed complete: no scratch path in the drafts" $?
	# the ranges come from the records: take the X2 README line away from the slice of entries 107-132 and that slice is Verdin's
	mkdir "$work/mixv"; cp -r "$work"/mixfill/* "$work/mixv/"
	for d in "$work"/mixv/*-rows108-133; do sed 's/board\.sh x2/board.sh imx8mp/' "$d/README.md" | grep -v 'Armadillo-X2' > "$d/R"; mv "$d/R" "$d/README.md"; done
	mapfile -t MV < <(ls -d "$work"/mixv/*/)
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${MV[@]}" "${REALC[@]}" > "$work/mixv.out" 2>&1; rc=$?
	sec "$work/mixv.out" 'result' | grep -qF 'entries 0-12, 16-50 and 107-132 on the Verdin iMX8M Plus, 13-15 and 51-106 on the Armadillo-X2,'
	expect "mixed: the ranges follow each slice's README (entries 107-132 moved to the Verdin)" $?
	# a mixed campaign with a real gap: the X2 slice of entries 51-106 is missing
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$work"/mixfill/*-rows14-16 "$work"/mixfill/*-rows108-133 "${REAL[@]}" > "$work/mixp.out" 2>&1; rc=$?
	expect "mixed partial: exit 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
	grep -q '^\*\*\* PARTIAL' "$work/mixp.out"; expect "mixed partial: marked PARTIAL" $?
	grep -q 'no record: .*(51-106)' "$work/mixp.out"; expect "mixed partial: the missing entries 51-106 are named" $?
	sec "$work/mixp.out" 'result' | grep -qF 'measured on entries 0-12 and 16-50 on the Verdin iMX8M Plus, 13-15 and 107-132 on the Armadillo-X2,'
	expect "mixed partial: the boards still name the entries each measured" $?
	else
	bad "mixed campaign: needs the three real slices"
fi

echo "== campaign selection: slices of two commits"
C2=fedcba9876543210fedcba9876543210fedcba98
mkdir "$work/camp"
python3 -I "$work/gen.py" "$work/camp" "$HERE" "$C2" 0 '0-20:2026-11-12-imx8mp-gles3-fedcba98-rows01-20' || { echo "generator failed" >&2; exit 2; }
C2D=("$work"/camp/*-imx8mp-gles3-fedcba98-*/)
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[@]}" "${C2D[@]}" > "$work/camp.out" 2> "$work/camp.err"; rc=$?
expect "two commits with --campaign all: refused, exit 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
[ "$(cmds "$work/camp.out")" = "$(printf '`%s --cases`\n' "$STATE" "$STATE")" ]
expect "two commits: neither slices.py command names a commit" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 --campaign 01234567 "${S[@]}" "${C2D[@]}" > "$work/camp1.out" 2> "$work/camp1.err"; rc=$?
expect "--campaign takes the full commit: exit 0" "$rc"
cmp -s "$work/full.out" "$work/camp1.out"; expect "--campaign: stdout equals the report of that commit alone" $?
[ "$(grep -c 'ignoring' "$work/camp1.err")" = 1 ] && grep -q 'campaign 01234567: ignoring .*fedcba98-rows01-20' "$work/camp1.err"
expect "--campaign: one stderr line names the chosen commit and the ignored slice" $?
grep -q fedcba98 "$work/camp1.out"; [ $? = 1 ]; expect "--campaign: the ignored commit does not appear in the report" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[@]}" > "$work/single.out" 2> "$work/single.err"
cmp -s "$work/full.out" "$work/single.out" && [ ! -s "$work/single.err" ]; expect "one commit: output unchanged, nothing on stderr" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 --campaign fedcba98 "${S[@]}" "${C2D[@]}" > "$work/camp2.out" 2> "$work/camp2.err"; rc=$?
expect "--campaign takes the smaller commit: exit 1 (PARTIAL)" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
grep -q '^\*\*\* PARTIAL' "$work/camp2.out" && grep -q fedcba98 "$work/camp2.out" && [ "$(grep -c 'ignoring' "$work/camp2.err")" = 3 ]
expect "--campaign: partial for that commit, the three other slices named on stderr" $?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 --campaign 11111111 "${S[@]}" "${C2D[@]}" > /dev/null 2> "$work/camp3.err"; rc=$?
expect "--campaign matching no input: exit 2 and a message" "$([ "$rc" = 2 ] && grep -q 'matches no input' "$work/camp3.err" && echo 0 || echo 1)"

echo "== the declared campaign (tools/cts/imx8mp-gles3-campaign.txt): the default"
# whatever commit the declaration names: a complete synthetic campaign at it, beside the slices of C1
DECL=$(grep -v '^[[:space:]]*\(#\|$\)' "$HERE/imx8mp-gles3-campaign.txt" | head -1 | tr -d '[:space:]')
if [ -n "$DECL" ] && [ "${DECL:0:8}" != "${C1:0:8}" ]; then
	mkdir "$work/decl"
	python3 -I "$work/gen.py" "$work/decl" "$HERE" "$DECL" 0 "0-60:2026-11-14-imx8mp-gles3-${DECL:0:8}-rows01-60,60-133:2026-11-15-imx8mp-gles3-${DECL:0:8}-rows61-133" \
		|| { echo "generator failed" >&2; exit 2; }
	mapfile -t DD < <(ls -d "$work"/decl/*/)
	# The live cause map's accepted-shortfall rows describe the real campaign at that commit, not this synthetic
	# one (every entry a clean done): without them, as the rest of the map stays.
	grep -v '^accepted-shortfall	' "$HERE/imx8mp-gles3-causes.tsv" > "$work/causes-decl.tsv"
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --date 2026-11-10 --causes "$work/causes-decl.tsv" "${S[@]}" "${DD[@]}" > "$work/decl.out" 2> "$work/decl.err"; rc=$?
	expect "no --campaign: the declared commit's complete campaign, exit 0" "$rc"
	grep -q "$DECL" "$work/decl.out" && ! grep -q "${C1:0:8}" "$work/decl.out" && ! grep -q PARTIAL "$work/decl.out"
	expect "no --campaign: the report names the declared commit only, no PARTIAL" $?
	[ "$(grep -c 'ignoring' "$work/decl.err")" = "${#S[@]}" ] && ! grep 'ignoring' "$work/decl.err" | grep -q "${DECL:0:8}-rows"
	expect "no --campaign: every slice of the other commit is named as ignored on stderr, none of the declared one" $?
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --date 2026-11-10 "${S[@]}" > /dev/null 2> "$work/decl2.err"; rc=$?
	{ [ "$rc" = 2 ] && grep -q 'matches no input' "$work/decl2.err" && grep -q 'imx8mp-gles3-campaign.txt' "$work/decl2.err"; }
	expect "no --campaign and no slice of the declared commit: exit 2 naming the declaration" $?
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --date 2026-11-10 --campaign all "${S[@]}" "${DD[@]}" > /dev/null 2>&1; rc=$?
	expect "--campaign all over both commits: refused, exit 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
else
	bad "the declaration names no commit or the synthetic commit: '$DECL'"
fi

echo "== drafts in the layout of their target files"
python3 - "$REPORT_FMT" <<'PY'
import re, sys
out = sys.argv[1]
t = open(out).read()
def block(t, head, nxt):
    return t.split('--- ' + head)[1].split('\n', 1)[1].split('--- ' + nxt)[0].strip('\n')
res = block(t, 'result', 'GitHub')
fails = []
def check(what, cond):
    print(('ok   ' if cond else 'FAIL ') + what)
    if not cond:
        fails.append(what)
dh = [l for l in res.splitlines() if l.startswith('| Pass |')]
check('result: one five-column table "| Pass | Fail | NotSupported | Other | No result |", right-aligned',
      dh == ['| Pass | Fail | NotSupported | Other | No result |'] and '|---:|---:|---:|---:|---:|' in res)
flat = lambda x: ' '.join(x.split())
check('result: the draft opens "**i.MX8MP, whole tree** on `<sha8>` (`<sha>`;"', bool(re.match(r'\*\*i\.MX8MP, whole tree\*\* on `([0-9a-f]{8})` \(`\1[0-9a-f]{32}`;', flat(res))))
check('result: the date follows the recipe, then ": "',
      bool(re.search(r'\), \d{4}-\d{2}-\d{2}: ', ' '.join(res.splitlines()))))
check('result: lines at most 80 columns, bullets "- " with 2-space continuation',
      all(len(l) <= 80 for l in res.splitlines() if not l.startswith('|'))
      and all(l.startswith(('- ', '  ', '|', '**')) or not l or l[0].isalnum() or l[0] in '`(' for l in res.splitlines()))
nums = lambda s: re.findall(r'(?<![\w.,/-])\d{4,}(?![\w,-])', re.sub(r'\d{4}-\d{2}-\d{2}', '', re.sub(r'`[^`]*`', '', s)))
check('result: every count of four digits or more has a thousands comma (42,810)', not nums(res))
sys.exit(1 if fails else 0)
PY
expect "the result draft is well formed" $?

echo "== board named from the records"
mkx() {   # mkx DEST SRC [readme]: copy of a slice as an X2 record (three-word rows, '-' in begun and noresult)
	cp -r "$2" "$1"
	python3 - "$1" "${3:-}" <<'PY'
import os, sys
d, mode = sys.argv[1:3]
if mode != 'readme':
    t = os.path.join(d, 'README.md')
    s = open(t).read().replace('board.sh imx8mp', 'board.sh x2')
    open(t, 'w').write(s)
else:
    with open(os.path.join(d, 'README.md'), 'a') as f:
        f.write('\nMeasured on the Armadillo-X2.\n')
p = os.path.join(d, 'results.tsv')
out = []
for l in open(p):
    f = l.rstrip('\n').split('\t')
    if not l.startswith('#') and len(f) >= 8:
        f[2] = f[7] = '-'
    out.append('\t'.join(f))
open(p, 'w').write('\n'.join(out) + '\n')
PY
}
blk() { sed -n '/^--- GitHub issue #24/,$p' "$1"; }
mkdir "$work/bx2" "$work/bmx"
X=()
for i in 0 1 2; do mkx "$work/bx2/$(basename "${S[$i]}")" "${S[$i]}"; X+=("$work/bx2/$(basename "${S[$i]}")"); done
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${X[@]}" > "$work/bx2.out" 2>&1; rc=$?
expect "all-X2: exit 0" "$rc"
blk "$work/bx2.out" | grep -q 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)'; expect "all-X2: the #24 block says measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)" $?
blk "$work/bx2.out" | grep -q 'Boards:'; [ $? = 1 ]; expect "all-X2: no per-slice board list" $?
mkx "$work/bmx/$(basename "${S[0]}")" "${S[0]}" readme
mkdir "$work/brd"; cp -r "${S[1]}" "${S[2]}" "$work/brd/"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$work/bmx/$(basename "${S[0]}")" "$work/brd/$(basename "${S[1]}")" "$work/brd/$(basename "${S[2]}")" > "$work/brd.out" 2>&1
blk "$work/brd.out" | grep -q 'Boards:.*rows001-045.*Armadillo-X2.*rows046-090.*Verdin'; expect "mixed: the #24 block names each slice's board" $?
blk "$work/brd.out" | grep -q 'measured on the Armadillo-X2'; [ $? = 1 ]; expect "mixed: no blanket X2 claim" $?
mkdir "$work/bro"; ro="$work/bro/$(basename "${S[0]}")"; cp -r "${S[0]}" "$ro"
grep -v 'board\.sh' "$ro/README.md" > "$ro/R" && mv "$ro/R" "$ro/README.md"; echo 'Board: Armadillo-X2' >> "$ro/README.md"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$ro" 2>&1 | sed -n '/^--- GitHub issue #24/,$p' | grep -q 'Armadillo-X2'; expect "a README line 'Armadillo-X2' alone names the X2" $?
blk "$work/full.out" | grep -qE 'Armadillo|Board'; [ $? = 1 ]; expect "all-Verdin: the #24 block names no board" $?
# the result draft names the board too (lines joined: the drafts are wrapped)
sec() { sed -n "/^--- $2/,/^--- /p" "$1" | sed '$d' | tr '\n' ' ' | tr -s ' '; }
XL='measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)'
sec "$work/bx2.out" 'result' | grep -qF "recipe \`docs/es3/board-recipe-imx8mp.md\`), $XL, 2026-11-10:"
expect "all-X2: the result paragraph says $XL" $?
sec "$work/brd.out" 'result' | grep -qF 'measured on entries 0-44 on the Armadillo-X2, 45-132 on the Verdin iMX8M Plus, 2026-11-10'
expect "mixed: the result paragraph names both boards" $?
sec "$work/brd.out" 'result' | grep -q -- '- Boards: `[^`]*rows001-045/`: Armadillo-X2 (i.MX 8M Plus, GC7000UL); `[^`]*rows046-090/`: Verdin'
expect "mixed: the result draft lists each slice's board" $?
for f in result; do
	sec "$work/full.out" "$f" | grep -qE 'Armadillo|Verdin|measured on'; [ $? = 1 ]; expect "all-Verdin: the $f draft names no board (as before)" $?
done

echo "== a WDOG1 end and a hang that read verdict=done are counted from the records"
wd="$work/wdog"; mkdir "$wd"
for i in 0 1 2; do cp -r "${S[$i]}" "$wd/"; done
w0="$wd/$(basename "${S[0]}")"; w1="$wd/$(basename "${S[1]}")"
python3 - "$w0" "$w1" <<'PY'
import sys
# slice 0: entry 3 ends short (shortfall) and its README names the WDOG1 reset; slice 1: a README line names a hang
# at entry 50 whose row is complete; a line that denies a reset must not count.
d0, d1 = sys.argv[1:3]
rows = open(d0 + '/results.tsv').read().split('\n')
for k, l in enumerate(rows):
    f = l.split('\t')
    if f[0] == '3':
        f[2] = str(max(1, int(f[2]) - 1)); f[3] = str(max(0, int(f[3]) - 1)); rows[k] = '\t'.join(f)
open(d0 + '/results.tsv', 'w').write('\n'.join(rows))
open(d0 + '/README.md', 'a').write('\nWDOG1 e03 ended on the watchdog reset after 600 s, the run returned to Linux\nThe watchdog did not reset the other entries.\n')
open(d1 + '/README.md', 'a').write('\nHang: e50 on its last case; the board was power-cycled\n')
PY
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$w0" "$w1" "$wd/$(basename "${S[2]}")" > "$wd.out" 2>&1
grep -q '2 resets or hangs counted from the records (1 reset line, 1 hang line; entries begun short: 3)' "$wd.out"
expect "a WDOG1 end and a hang counted (1 reset line, 1 hang line, shortfall entry 3)" $?
grep -q '0 resets' "$wd.out"; [ $? = 1 ]; expect "no '0 resets' when a WDOG1 end is recorded" $?
# the shortfall alone (no README line) is one hang or reset of unknown kind
python3 - "$w0" <<'PY'
import sys
t = open(sys.argv[1] + '/README.md').read().replace('WDOG1 e03', 'e03')
open(sys.argv[1] + '/README.md', 'w').write(t)
PY
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$w0" "$w1" "$wd/$(basename "${S[2]}")" 2>&1 | grep -q '1 shortfall entry no README line names (3)'
expect "a shortfall no README line names still counts" $?

echo "== the reset sentence follows the X2 verdict lines (made-up data)"
# rs_copy NAME: the three complete slices as X2 verdict lines with every count read as 0
rs_copy() {
	mkdir "$work/$1"; cp -r "${S[@]%/}" "$work/$1/"
	sed -i 's/board\.sh imx8mp \(e[0-9]*\) rc=0 verdict=done resets=absent/board.sh x2 \1 rc=0 verdict=done resets=0/' "$work/$1"/*/README.md
}
rs_run() {   # rs_run NAME [report args]: the report of that copy into $work/NAME.out; its exit status
	local nm=$1; shift
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$@" "$work/$nm"/*/ > "$work/$nm.out" 2>&1
}
rs_line() { grep -qxF -- "- Resets: $2." "$work/$1.out"; }
rs_copy rs0
rs_run rs0; rc=$?
expect "counts read as 0: exit 0" "$rc"
rs_line rs0 '0 resets (every entry run is `verdict=done`, reset count read as 0 in 133 entries)'
expect "counts read as 0: the sentence says read as 0, not resets=absent" $?

rs_copy rsrec
sed -i 's/board\.sh x2 e46 rc=0 verdict=done resets=0/board.sh x2 e46 rc=4 verdict=done_with_resets resets=2/' "$work"/rsrec/*/README.md
printf '\n- Recovery e46: 2 GPU recoveries in the entry, which went on to its end\n' >> "$work/rsrec/$(basename "${S[1]}")/README.md"
python3 -I -c 'import os, sys
t = [l for l in open(os.environ["TABLE"]).read().splitlines() if l.strip() and not l.startswith("#")]
print("made-up-recover\t%s\tmade-up cause" % t[46].split(",")[0])' > "$work/causes-rec.tsv"
rs_run rsrec --causes "$work/causes-rec.tsv"; rc=$?
expect "a recovery that went on to its end: exit 0" "$rc"
rs_line rsrec 'reset count read as 0 in 132 entries; GPU recoveries in 1 entry, 2 in all (e46 2); verdicts other than done: e46 done_with_resets'
expect "a recovery that went on to its end: counted once, with how often, not as a reset or hang" $?

rs_copy rsun
sed -i 's/\(e4[68] rc=0 verdict=done\) resets=0/\1 resets=unread/; s/\(e47 rc=0 verdict=done\) resets=0/\1/' "$work"/rsun/*/README.md
rs_run rsun; rc=$?
expect "unread: exit 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
rs_line rsun 'reset verdicts NOT CLEAN, see the problems; reset count read as 0 in 130 entries; reset count unread, not a measured 0, in 2 entries (46, 48); no reset field, not a measured 0, in 1 entry (47)'
expect "unread and no reset field: named apart from the counts read as 0" $?

# a Recovery line in a campaign whose verdict lines all say resets=absent: a recovery, and absent is not 0
mkdir "$work/rsab"; cp -r "${S[@]%/}" "$work/rsab/"
printf '\nRecovery e50: 1 GPU recovery in the entry, which went on to its end\n' >> "$work/rsab/$(basename "${S[1]}")/README.md"
rs_run rsab; rc=$?
rs_line rsab 'GPU recoveries in 1 entry, 1 in all (e50 1); no reset field, not a measured 0, in 132 entries (0-49, 51-132); every entry run is `verdict=done`'
expect "a Recovery line alone: counted, the other entries not called 0 resets" $?

echo "== an accepted shortfall is named as one, not as a reset or hang (made-up data)"
# sf_copy NAME: rs_copy's slices with entry 3 ended early (done_stopped, one case never begun)
sf_copy() {
	rs_copy "$1"
	sed -i 's/board\.sh x2 e03 rc=0 verdict=done resets=0/board.sh x2 e03 rc=0 verdict=done_stopped resets=0/' "$work/$1"/*/README.md
	python3 - "$work/$1/$(basename "${S[0]}")/results.tsv" <<'PY'
import sys
rows = open(sys.argv[1]).read().split('\n')
for k, l in enumerate(rows):
    f = l.split('\t')
    if f[0] == '3':
        f[2], f[3] = str(int(f[2]) - 1), str(int(f[3]) - 1)
        rows[k] = '\t'.join(f)
open(sys.argv[1], 'w').write('\n'.join(rows))
PY
}
printf 'accepted-shortfall\te3\tmade-up-oom\t%s\tmade-up reason\n' "${C1:0:8}" > "$work/causes-sf.tsv"
printf '# no rows\n' > "$work/causes-nosf.tsv"
sf_copy sfok
rs_run sfok --causes "$work/causes-sf.tsv"; rc=$?
expect "accepted shortfall without a reset: exit 0" "$rc"
rs_line sfok '0 resets (verdicts other than done: e3 done_stopped, reset count read as 0 in 133 entries); accepted shortfall, not a reset or hang and not counted: e3 (made-up-oom)'
expect "accepted shortfall without a reset: named with its cause id, no reset or hang counted" $?
sf_copy sfrec
sed -i 's/\(e03 rc=0 verdict=done_stopped\) resets=0/\1 resets=1/' "$work"/sfrec/*/README.md
rs_run sfrec --causes "$work/causes-sf.tsv"; rc=$?
expect "accepted shortfall with a recovery: exit 1 (merge accepts it with 0 resets only)" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
rs_line sfrec 'reset verdicts NOT CLEAN, see the problems; 1 resets or hangs counted from the records (1 shortfall entry no README line names (3); entries begun short: 3); reset count read as 0 in 132 entries; GPU recoveries in 1 entry, 1 in all (e3 1); accepted shortfall whose record shows a reset, hang or recovery too: e3 (made-up-oom)'
expect "accepted shortfall with a recovery: counted as before and named with its cause id" $?
sf_copy sfno
rs_run sfno --causes "$work/causes-nosf.tsv"; rc=$?
expect "shortfall that is not accepted: exit 1" "$([ "$rc" = 1 ] && echo 0 || echo 1)"
rs_line sfno 'reset verdicts NOT CLEAN, see the problems; 1 resets or hangs counted from the records (1 shortfall entry no README line names (3); entries begun short: 3); reset count read as 0 in 133 entries'
expect "shortfall that is not accepted: counted, not named as accepted" $?

echo "== a refused X2 jump and a ping-less return (made-up data)"
rf="$work/refused"; mkdir "$rf"
for i in 0 1 2; do cp -r "${S[$i]}" "$rf/"; done
r1="$rf/$(basename "${S[1]}")"; r2="$rf/$(basename "${S[2]}")"
python3 - "$r1" "$r2" <<'PY'
import sys
d1, d2 = sys.argv[1:3]
# slice 1: entry 46 was refused (no record, no t_reboot/back/rc_cycle); its meta.txt carries the cause
t = open(d1 + '/README.md').read().replace('board.sh imx8mp e46 rc=0 verdict=done resets=absent', 'board.sh x2 e46 rc=3 verdict=refused')
open(d1 + '/README.md', 'w').write(t)
rows = [l for l in open(d1 + '/results.tsv').read().split('\n') if l.split('\t')[0] != '46']
open(d1 + '/results.tsv', 'w').write('\n'.join(rows))
open(d1 + '/meta.txt', 'w').write('jump=refused (exit 3)\nrefused_rc=3\nrefused=kexec_zephyr refused (exit 3): made-up loader line\n')
# slice 2: a return without ping: lost=, back=1 and a timeline with 'ping n/a'
open(d2 + '/README.md', 'a').write('\nlost=120 back=1\ntimeline: t0 reboot, ping n/a, ssh up at 95 s\n')
PY
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$r1" "$(dirname "$r1")/$(basename "${S[0]}")" "$r2" > "$rf.out" 2>&1; rc=$?
{ [ "$rc" = 1 ] && grep -q PARTIAL "$rf.out"; }; expect "refused row: exit 1, PARTIAL (no record for the entry)" $?
grep -q 'refused, not a reset or hang and not counted: e46 (kexec_zephyr refused (exit 3): made-up loader line)' "$rf.out"
expect "refused row: e46 named with its cause" $?
grep -q 'reset verdicts NOT CLEAN\|reset verdicts not clean' "$rf.out"; [ $? = 1 ]; expect "refused row: not a reset verdict problem" $?
grep -q 'resets or hangs counted' "$rf.out"; [ $? = 1 ]; expect "refused row: not counted as a reset or hang" $?
grep -q 'refused kexec jump, with its cause for the close: e46' "$rf.out"; expect "refused row: listed under Remains" $?
mkdir "$rf/ok"; for i in 0 1 2; do cp -r "${S[$i]}" "$rf/ok/"; done
python3 - "$rf/ok/$(basename "${S[2]}")" <<'PY'
import sys
open(sys.argv[1] + '/README.md', 'a').write('\nlost=120 back=1\ntimeline: t0 reboot, ping n/a, ssh up at 95 s\n')
PY
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$rf"/ok/*-imx8mp-gles3-* > "$rf/ok.out" 2>&1; rc=$?
expect "ping-less return: complete run exits 0" "$rc"
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "${S[@]}" > "$rf/base.out" 2>&1
sed "s#$rf/ok#$work#g" "$rf/ok.out" > "$rf/ok2.out"
cmp -s "$rf/base.out" "$rf/ok2.out"; expect "ping-less return: an ordinary return, the drafts are unchanged" $?

python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --help > /dev/null; expect "--help works" $?

# --names: opt-in per slice and entry verdict counts and not-Pass names, after the default output, which stays
# byte for byte what it is without the option.
echo "== --names on a small fixture"
nf=$work/names
mkdir -p "$nf"
python3 -I - "$nf" "$HERE" "$C1" <<'PY' || bad "the --names fixture could not be built"
import importlib.util, os, sys
root, here, commit = sys.argv[1:4]
spec = importlib.util.spec_from_file_location('merge', os.path.join(here, 'imx8mp-gles3-merge.py'))
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
table = m.load_table(os.environ['TABLE'])
per = m.entry_cases(table, os.environ['MUST'])
d = os.path.join(root, '2026-11-imx8mp-gles3-x2-%s-rows01-04' % commit[:8])
os.makedirs(d)
c1, c2 = per[1], per[2]
rows = {
    0: [len(per[0]), len(per[0]), 0, 0, 0, 0, '-'],
    # a named Fail, a CRC group of two candidates, an unresolved CRC and a name outside the mustpass list
    1: [10, 6, 4, 0, 0, 0, ';'.join([c1[0], '%s,%s' % (c1[1], c1[2]), 'crc:beef',
                                     'dEQP-GLES3.functional.zz_outside.case'])],
    # one named Fail, a NotSupported only cases.tsv names, one more NotSupported only counted
    2: [10, 7, 1, 2, 0, 0, c2[0]],
    # an X2 three-word row: '-' in begun and noresult
    3: ['-', 5, 0, 0, 0, '-', '-'],
}
with open(os.path.join(d, 'README.md'), 'w') as f:
    f.write('# i.MX8MP dEQP-GLES3 slice (synthetic), measured on the Armadillo-X2\n\norigin/main %s\n' % commit)
    for i in rows:
        f.write('board.sh x2 e%02d rc=0 verdict=done resets=absent\n' % i)
with open(os.path.join(d, 'results.tsv'), 'w') as f:
    f.write("# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (';'-separated)\n")
    for i in range(len(table)):
        r = rows.get(i, ['-'] * 7)
        f.write('\t'.join([str(i), table[i]] + [str(x) for x in r]) + '\n')
with open(os.path.join(d, 'cases.tsv'), 'w') as f:
    f.write('%s\tNotSupported\n%s\tPass\n' % (c2[1], c2[3]))
with open(os.path.join(root, 'expect'), 'w') as f:
    f.write('    Fail %s\n    Fail one of: %s, %s\n' % (c1[0], c1[1], c1[2]))
    f.write('    Fail crc:beef (unresolved)\n    Fail dEQP-GLES3.functional.zz_outside.case (outside the mustpass list)\n')
    f.write('    Fail %s\n    NotSupported %s\n' % (c2[0], c2[1]))
PY
ND=$(ls -d "$nf"/*-rows01-04)
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 "$ND" > "$nf/def.out" 2>&1; rc_d=$?
python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 --names "$ND" > "$nf/nam.out" 2>&1; rc_n=$?
[ "$rc_d" = "$rc_n" ]; expect "--names leaves the exit status as it is ($rc_d)" $?
head -c "$(wc -c < "$nf/def.out")" "$nf/nam.out" | cmp -s - "$nf/def.out"; expect "--names: the default output comes first, unchanged" $?
grep -qF -- '--- names (--names:' "$nf/def.out"; [ $? = 1 ]; expect "without --names there is no names block" $?
grep -qxF "tools/cts/log/$(basename "$ND")/ (Armadillo-X2 (i.MX 8M Plus, GC7000UL), commit 01234567):" "$nf/nam.out"
expect "--names heads the slice with its board and commit" $?
sed -n '/^--- names (--names:/,$p' "$nf/nam.out" > "$nf/block"
grep -q '^  e0: Pass [0-9]*, Fail 0, NotSupported 0, other 0 (begun [0-9]*, no result 0); not Pass 0, named 0$' "$nf/block"
expect "--names: a clean entry names nothing" $?
grep -qxF '  e1: Pass 6, Fail 4, NotSupported 0, other 0 (begun 10, no result 0); not Pass 4, named 4' "$nf/block"
expect "--names: a CRC group counts once" $?
grep -qxF '  e2: Pass 7, Fail 1, NotSupported 2, other 0 (begun 10, no result 0); not Pass 3, named 2, 1 unnamed' "$nf/block"
expect "--names: a NotSupported only counted is unnamed" $?
grep -qxF '  e3: Pass 5, Fail 0, NotSupported 0, other 0 (begun 5, no result -); not Pass 0, named 0' "$nf/block"
expect "--names: an X2 three-word row" $?
grep '^    ' "$nf/block" | cmp -s - "$nf/expect"; expect "--names: the not-Pass lines, in record order, cases.tsv statuses after them" $?
grep -q '^  e4' "$nf/block"; [ $? = 1 ]; expect "--names: all-'-' rows are left out" $?

echo "== --names on the recorded 9bc82915 slices"
if [ "${#REAL[@]}" = 3 ]; then
	# real.out is the default output of the same command, written by the real-slices check above
	python3 "$REPORT" --table "$TABLE" --mustpass "$MUST" --campaign all --date 2026-11-10 --names "${REAL[@]}" > "$work/rn.nam" 2>&1; rc_n=$?
	[ "$rc_n" = 1 ]; expect "real slices: --names leaves the exit status as it is (1, PARTIAL)" $?
	head -c "$(wc -c < "$work/real.out")" "$work/rn.nam" | cmp -s - "$work/real.out"
	expect "real slices: the default output comes first, unchanged" $?
	[ "$(grep -c '^tools/cts/log/.*-imx8mp-gles3-9bc82915-rows.*/ (Verdin iMX8M Plus, commit 9bc82915):$' "$work/rn.nam")" = 3 ]
	expect "real slices: one heading per slice" $?
	[ "$(grep -c '^  e[0-9]*: Pass ' "$work/rn.nam")" = 48 ]; expect "real slices: one line per entry run (48)" $?
	grep -qxF '  e2: Pass 709, Fail 24, NotSupported 0, other 0 (begun 733, no result 0); not Pass 24, named 24' "$work/rn.nam"
	expect "real slices: e2 counts" $?
	grep -qxF '    Fail dEQP-GLES3.functional.default_vertex_attrib.mat2x3.vertex_attrib_1f' "$work/rn.nam"
	expect "real slices: e2 names a failing case" $?
	grep -qxF '  e3: Pass 317, Fail 7, NotSupported 76, other 0 (begun 400, no result 0); not Pass 83, named 7, 76 unnamed' "$work/rn.nam"
	expect "real slices: e3's NotSupported cases are counted, not named" $?
	grep -qxF '  e25: Pass 716, Fail 364, NotSupported 0, other 0 (begun 1080, no result 0); not Pass 364, named 0, 364 unnamed' "$work/rn.nam"
	expect "real slices: e25 over the naming cap is count-only" $?
else
	bad "--names: the three recorded 9bc82915 slices are not all present"
fi

echo "== one figure: merge --totals, merge --notpass and the report on a slice that keeps only cases.tsv"
# testdata/imx8mp-gles3-report-totals/: an X2 slice (tally with '-' begun, cases.tsv listed=all, no console) whose
# e0 filter also began a Pass and a Fail outside the mustpass and whose e1 stopped after its first case. The tally
# alone cannot tell which begun cases were outside the mustpass; the per-case statuses can, and every path reads them.
RT=$HERE/testdata/imx8mp-gles3-report-totals
RTS=$RT/2026-12-14-imx8mp-gles3-x2-c29a5ffe-rows01-02
MERGE=$HERE/imx8mp-gles3-merge.py
tot=$(python3 "$MERGE" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --totals "$RTS" 2>/dev/null \
	| awk '$1 == "total" {print $4, $5, $6, $7, $8}')
np=$(python3 "$MERGE" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --notpass "$RTS" 2>/dev/null | awk '
	/^#/ {next} {split($1, a, ":"); s = a[2]; if (s == "Fail") f++; else if (s == "NotSupported") n++;
	else if (s == "NoResult") r++; else o++} END {print f + 0, n + 0, o + 0, r + 0}')
mp_rt=$(grep -vc -e '^#' -e '^[[:space:]]*$' "$RT/mustpass.txt")
np=$(echo "$np" | awk -v m="$mp_rt" '{print m - $1 - $2 - $3 - $4, $1, $2, $3, $4}')
rep=$(python3 "$REPORT" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --campaign c29a5ffe --date 2026-12-14 "$RTS" 2>/dev/null \
	| awk -F'|' '/^\| [0-9]/ {gsub(/[ ,]/, "", $0); split($0, a, "|"); print a[2], a[3], a[4], a[5], a[6]; exit}')
[ -n "$tot" ] && [ "$tot" = "$np" ]
expect "one figure: merge --totals ($tot) equals the --notpass statuses ($np)" $?
[ -n "$rep" ] && [ "$rep" = "$np" ]
expect "one figure: the report's row ($rep) equals the --notpass statuses ($np)" $?
python3 "$MERGE" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --totals "$RTS" 2>/dev/null \
	| grep -Eq '^e0 +4 +6 +2 +1 +0 +1 +0$'
expect "one figure: the cases outside the mustpass (one Pass, one Fail) are taken from the right status" $?
python3 "$MERGE" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --totals "$RTS" 2>/dev/null \
	| grep -Eq '^e1 +3 +2 +0 +1 +0 +0 +2$'
expect "one figure: NoResult lines of cases.tsv are no result, not other" $?

if [ "$fails" = 0 ]; then echo "report selftest: OK"; exit 0; fi
echo "report selftest: FAILED ($fails)"; exit 1
