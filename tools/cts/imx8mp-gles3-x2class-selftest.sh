#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of imx8mp-gles3-x2class.py on synthetic slice fixtures built here (no board values):
# every class (clean, watchdog, early-stop, gpu-reset, unproven), the sequence byte, the expected counts.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-.}/x2class.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
tool="$here/imx8mp-gles3-x2class.py"
fail=0
ok() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

# synthetic table: 10 entries of 100 cases each (a.N.*), a 10-case entry for kind 9 (b.*)
python3 -I - "$tmp" <<'PY'
import sys
d = sys.argv[1]
ents = ['t.a%d.*' % i for i in range(9)] + ['t.b.*']
open(d + '/table.txt', 'w').write('# synthetic\n' + '\n'.join(ents) + '\n')
cases = ['t.a%d.c%d' % (i, k) for i in range(9) for k in range(100)] + ['t.b.c%d' % k for k in range(10)]
open(d + '/must.txt', 'w').write('\n'.join(cases) + '\n')

def w(kind, low, a, b, c=0):
    return '%08x,%08x,%08x,%08x' % (low | kind << 8 | 0x1234 << 16, a, b, c)
def tally(ended_pass, fail, extra_begun=0, begun=None):
    ended = ended_pass + fail
    seq = (2 * ended + extra_begun - 64) % 256
    return w(8, seq, ended_pass | fail << 16, 0)
def line(n, verdict, rec, back, resets='absent'):
    return ('board.sh x2 e%02d rc=0 verdict=%s boot=kexec-dev DEV boot_verdict=cycled result=record:DEQP resets=%s '
            'record=%s back_after=%ss\n' % (n, verdict, resets, rec, back))
L = [
    line(0, 'done', tally(100, 0), 95),                         # clean
    line(1, 'done', tally(60, 3), 690),                         # watchdog: 37 short, back 690
    line(2, 'done', tally(50, 0), 300),                         # early-stop: 50 short, back 300
    line(3, 'done_with_resets', tally(100, 0), 120, '2'),       # gpu-reset by resets=
    line(4, 'done', tally(70, 0), 650),                         # unproven: back between 630 and 680
    line(5, 'done', tally(100, 0, 1), 100),                     # unproven: complete but seq odd (a case begun, no end)
    line(6, 'done', 'absent', 100),                             # unproven: no record
    line(7, 'done', tally(40, 0, 1), 700),                      # watchdog, begun-no-end noted
    line(8, 'done', tally(30, 0), 660),                         # gpu-reset by the console scan below (recoveries)
    line(9, 'done', w(9, 10, 0x55555, 0), 80),                  # kind 9: 10 cases, all Pass (2 bits = 1) clean
]
open(d + '/s1.md', 'w').write('# slice\n\n```\n' + ''.join(L) + '```\n')
import os
os.makedirs(d + '/s1'); os.rename(d + '/s1.md', d + '/s1/README.md')
os.makedirs(d + '/s2')
open(d + '/s2/README.md', 'w').write('# slice\n```\n' + line(1, 'done', tally(60, 3), 100) + line(1, 'done', tally(100, 0), 99) + '```\n')
os.makedirs(d + '/s3')
open(d + '/s3/README.md', 'w').write('# slice\n```\n' + line(2, 'done', tally(10, 0), 90) + line(2, 'done', tally(10, 0), 640)
                                    .replace('rc=0', 'rc=0') + '```\n')
os.makedirs(d + '/bad')
open(d + '/bad/README.md', 'w').write('no verdict lines here\n')
open(d + '/scan.txt', 'w').write(
    'row   2  10:00:00   600s  results   50  recoveries  0  !! NO FINISH (watchdog end)\n'
    'row   8  10:20:00   610s  results   30  recoveries  3  !! NO FINISH (hang)\n')
os.makedirs(d + '/s4')
open(d + '/s4/README.md', 'w').write('# slice\n```\n' + line(2, 'done', tally(50, 0), 300) + '```\n')
PY
T="--table $tmp/table.txt --mustpass $tmp/must.txt"
out=$(python3 -I "$tool" $T "$tmp/s1")
cls() { printf '%s\n' "$out" | awk -F'\t' -v n="$1" '$1==n {print $7}'; }
col() { printf '%s\n' "$out" | awk -F'\t' -v n="$1" -v c="$2" '$1==n {print $c}'; }

ok "clean (e0)" '[ "$(cls 0)" = clean ]'
ok "watchdog (e1): shortfall 37, back_after 690" '[ "$(cls 1)" = watchdog ] && [ "$(col 1 4)" = 37 ] && [ "$(col 1 5)" = 690 ] && [ "$(col 1 3)" = 63 ]'
ok "early-stop (e2)" '[ "$(cls 2)" = early-stop ] && [ "$(col 2 4)" = 50 ]'
ok "gpu-reset from resets= (e3)" '[ "$(cls 3)" = gpu-reset ]'
ok "unproven: back_after between the limits (e4)" '[ "$(cls 4)" = unproven ]'
ok "unproven: complete count, sequence byte says begun-no-end (e5)" '[ "$(cls 5)" = unproven ] && [ "$(col 5 6)" = begun-no-end ]'
ok "unproven: no record (e6)" '[ "$(cls 6)" = unproven ] && [ "$(col 6 6)" = n/a ]'
ok "watchdog with a begun-no-end case (e7)" '[ "$(cls 7)" = watchdog ] && [ "$(col 7 6)" = begun-no-end ]'
ok "kind 9 record (<=32 cases) is clean (e9)" '[ "$(cls 9)" = clean ] && [ "$(col 9 2)" = 10 ] && [ "$(col 9 3)" = 10 ]'
ok "sequence verdict ok on a clean end" '[ "$(col 0 6)" = ok ]'
ok "a reason is the last column" '[ -n "$(col 0 8)" ] && [ "$(printf "%s\n" "$out" | awk -F"\t" "NR == 1 {print NF}")" = 8 ]'

out=$(python3 -I "$tool" $T --scan "$tmp/scan.txt" "$tmp/s1")
ok "console scan: recoveries > 0 makes e8 gpu-reset" '[ "$(cls 8)" = gpu-reset ]'
out=$(python3 -I "$tool" $T --scan "$tmp/scan.txt" "$tmp/s4")
ok "console scan: watchdog end with 50 short and a short back_after is a watchdog" '[ "$(cls 2)" = watchdog ]'
out=$(python3 -I "$tool" $T "$tmp/s2")
ok "an entry twice: the last line counts" '[ "$(printf "%s\n" "$out" | wc -l)" = 1 ] && [ "$(cls 1)" = clean ]'

python3 -I "$tool" $T "$tmp/bad" >/dev/null 2>&1 && rc=0 || rc=$?
ok "unreadable input (no verdict line) exits 2" '[ "$rc" = 2 ]'
python3 -I "$tool" $T "$tmp/nothere" >/dev/null 2>&1 && rc=0 || rc=$?
ok "unreadable input (no directory) exits 2" '[ "$rc" = 2 ]'
python3 -I "$tool" $T "$tmp/s1" >/dev/null 2>&1 && rc=0 || rc=$?
ok "an unproven or non-clean entry still exits 0" '[ "$rc" = 0 ]'

sum=$(python3 -I "$tool" $T --expected | awk -F'\t' '$1=="sum" {print $2}')
n=$(python3 -I "$tool" $T --expected | grep -c '^[0-9]')
ok "expected begun: one line per entry of the synthetic table, summing to its 910 cases" '[ "$sum" = 910 ] && [ "$n" = 10 ]'
python3 -I "$tool" --help >/dev/null 2>&1 && rc=0 || rc=$?
ok "--help works" '[ "$rc" = 0 ]'

# without --table: each slice is judged by the table of the commit it names, from the repository the script is in.
# Entry 0 is 100 cases at commit A, 50 at commit B, 10 in the working tree
unset GIT_DIR GIT_WORK_TREE
repo=$tmp/repo
cts=$repo/tools/cts
mkdir -p "$cts"
cp "$tool" "$here/imx8mp-gles3-merge.py" "$cts/"
g() { git -C "$repo" -c user.name=t -c user.email=t@t.invalid -c commit.gpgsign=false "$@"; }
table() { printf '%s\n' "$1" > "$cts/imx8mp-gles3-tree.txt"; }
commit() { table "$1"; g add -A; g commit -q -m "$1"; g rev-parse HEAD; }
g init -q
ca=$(commit 't.a0.*')
# (the table's patterns know '*' only, so 50 and 10 cases are named one by one)
cb=$(commit "$(seq -s, -f 't.a0.c%g' 0 49)")
table "$(seq -s, -f 't.a0.c%g' 0 9)"
for s in "a $ca" "b $cb"; do
    d=$tmp/at-${s% *}
    mkdir "$d"
    { printf '# slice\n\ncommit %s\n\n' "${s#* }"; grep '^board.sh x2 e00 ' "$tmp/s1/README.md"; } > "$d/README.md"
done
rtool() { python3 -I "$cts/imx8mp-gles3-x2class.py" --mustpass "$tmp/must.txt" "$@"; }
expcol() { printf '%s\n' "$out" | awk -F'\t' '{ printf "%s ", $2 }'; }
out=$(rtool "$tmp/at-a" "$tmp/at-b" 2> "$tmp/err.txt")
ok "two commits in one call: each slice by its own commit's table" '[ "$(expcol)" = "100 50 " ]'
ok "a table line per commit on stderr" '[ "$(grep -c "^table: .* of commit" "$tmp/err.txt")" = 2 ]'
out=$(rtool --table "$cts/imx8mp-gles3-tree.txt" "$tmp/at-a" "$tmp/at-b" 2> "$tmp/err.txt")
ok "--table wins over the commits' tables, no table line" '[ "$(expcol)" = "10 10 " ] && [ ! -s "$tmp/err.txt" ]'
out=$(rtool --expected 2>/dev/null)
ok "--expected without slices: the working tree's table" '[ "$(expcol)" = "10 10 " ]'
out=$(rtool --expected "$tmp/at-a" 2>/dev/null)
ok "--expected with a slice: its commit's table" '[ "$(expcol)" = "100 100 " ]'
rtool --expected "$tmp/at-a" "$tmp/at-b" >/dev/null 2>&1 && rc=0 || rc=$?
ok "--expected of slices with different tables exits 2" '[ "$rc" = 2 ]'

[ "$fail" = 0 ] && echo "x2class selftest: all ok"
exit "$fail"
