#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-gles3-merge-selftest.sh - the synthetic-record selftest of imx8mp-gles3-merge.py (its --selftest):
# disjoint slices, board-form slices with '-' rows (M1), missing entries and --partial (M2), clean and
# non-clean README verdict lines (M3), Armadillo-X2 three-word rows with begun and noresult "-" (w3 not stored).
# (f): an accepted-shortfall row of the cause map, honoured only at its commit, for an entry with a record that stopped short.
# (i)-(k): an entry recorded in parts, replaces= and variant= of slice.txt.
# (l): a shortfall counted in mustpass cases from cases.tsv, failed by --check unless declared.
# Then the CLI cases for Armadillo-X2 slice directory names (x2-<sha8>) and mixes with Verdin 9bc82915 slices.
# Records are written under $TMPDIR (never /tmp) and removed.
#
#   TMPDIR=<dir> tools/cts/imx8mp-gles3-merge-selftest.sh
# gate-row: row: tools   imx8mp-gles3-merge-selftest.sh (synthetic i.MX8MP GLES3 slices merged, missing entries and resets refused)
# gate-row: run: selftest_row tools/cts/imx8mp-gles3-merge-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TMPDIR:?set TMPDIR to a directory (synthetic records are never written to /tmp)}"
[ -d "$TMPDIR" ] || { echo "TMPDIR is not a directory" >&2; exit 2; }
case $(cd "$TMPDIR" && pwd -P) in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "TMPDIR must not be under /tmp" >&2; exit 2 ;; esac
MERGE="$HERE/imx8mp-gles3-merge.py"
python3 "$MERGE" --selftest || exit 1

ROOT=$(mktemp -d "$TMPDIR/imx8mp-merge-x2-XXXXXX") || exit 2
trap 'rm -rf "$ROOT"' EXIT
FAILS=0
expect() { if [ "$2" = 0 ]; then echo "ok   $1"; else echo "FAIL $1"; FAILS=$((FAILS + 1)); fi; }

# Synthetic table (3 entries) and mustpass, as the module selftest builds them.
TABLE=$ROOT/table.txt MUST=$ROOT/mustpass.txt
printf '# synthetic\ndEQP-GLES3.a.*\ndEQP-GLES3.b.*\ndEQP-GLES3.c.*\n' > "$TABLE"
printf '# synthetic\ndEQP-GLES3.a.0\ndEQP-GLES3.a.1\ndEQP-GLES3.b.0\ndEQP-GLES3.b.1\ndEQP-GLES3.c.0\n' > "$MUST"
COMMIT=c29a5ffe1111111111111111111111111111111a
OLD=9bc829150000000000000000000000000000000b

# slice DIR COMMIT BOARD ENTRY...: one README verdict line and one results.tsv row per entry (X2 rows are
# board.sh form: begun/passed numeric here, as a finished entry). Entry 1 has one named failure.
slice() {
    local dir=$1 commit=$2 board=$3; shift 3
    mkdir -p "$dir"
    printf '# slice at origin/main %s\n' "$commit" > "$dir/README.md"
    printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n' > "$dir/results.tsv"
    local i
    for i in "$@"; do
        printf 'board.sh %s e%02d rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=0 record=x back_after=1s\n' \
            "$board" "$i" >> "$dir/README.md"
        case $i in
        0) printf '0\tdEQP-GLES3.a.*\t2\t2\t0\t0\t0\t0\t-\n' >> "$dir/results.tsv" ;;
        1) printf '1\tdEQP-GLES3.b.*\t2\t1\t1\t0\t0\t0\tdEQP-GLES3.b.1\n' >> "$dir/results.tsv" ;;
        2) printf '2\tdEQP-GLES3.c.*\t1\t1\t0\t0\t0\t0\t-\n' >> "$dir/results.tsv" ;;
        esac
    done
}
merge() { python3 "$MERGE" --table "$TABLE" --mustpass "$MUST" "$@"; }

L=$ROOT/log; mkdir -p "$L/x2" "$L/verdin" "$L/mix"
slice "$L/x2/2026-11-imx8mp-gles3-x2-c29a5ffe-rows01-02" "$COMMIT" x2 0 1
slice "$L/x2/2026-11-imx8mp-gles3-x2-c29a5ffe-rows03-03" "$COMMIT" x2 2
slice "$L/verdin/2026-11-imx8mp-gles3-9bc82915-rows01-02" "$OLD" imx8mp 0 1
slice "$L/verdin/2026-11-imx8mp-gles3-9bc82915-rows03-03" "$OLD" imx8mp 2

# (a) a full X2 set of one commit: passes, one commit (no 'different commits').
out=$(merge --check "$L"/x2/*-imx8mp-gles3-*/); rc=$?
expect "(a) x2-<sha8> slices of one commit: --check exits 0" $rc
case $out in *'different commits'*|*FAILED*) expect "(a) reports one commit" 1 ;; *) expect "(a) reports one commit" 0 ;; esac
case $out in *'measured on the Armadillo'*) expect "(a) labels the board X2" 0 ;; *) expect "(a) labels the board X2" 1 ;; esac
case $out in *'3 entries with a record: OK'*) expect "(a) reports all entries (3)" 0 ;; *) expect "(a) reports all entries (3)" 1; echo "$out" ;; esac

# (b) X2 slice plus a Verdin 9bc82915 slice: refused, naming different commits; --campaign takes one commit.
cp -r "$L/verdin/2026-11-imx8mp-gles3-9bc82915-rows01-02" "$L/x2/2026-11-imx8mp-gles3-x2-c29a5ffe-rows03-03" "$L/mix/"
out=$(merge --check "$L"/mix/*-imx8mp-gles3-*/ 2>"$ROOT/err"); rc=$?
expect "(b) x2 slice plus a Verdin 9bc82915 slice: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'different commits'*) expect "(b) names different commits" 0 ;; *) expect "(b) names different commits" 1; echo "$out" ;; esac
case $out in *x2-c29a5ffe*|*9bc82915*) expect "(b) names a slice directory" 0 ;; *) expect "(b) names a slice directory" 1 ;; esac
out=$(merge --check --campaign c29a5ffe "$L"/mix/*-imx8mp-gles3-*/ 2>"$ROOT/err"); rc=$?
case $out in *'checked 1 inputs, 1 entries with a record'*) expect "(b) --campaign takes the other commit" 0 ;; *) expect "(b) --campaign takes the other commit" 1; echo "$out" ;; esac
case $(cat "$ROOT/err") in *'ignoring '*9bc82915-rows01-02*) expect "(b) --campaign names the slice it leaves out" 0 ;; *) expect "(b) --campaign names the slice it leaves out" 1 ;; esac

# (c) the same records under X2-style and Verdin-style names: identical --notpass lines. The record
# board.sh lines say x2 in one set and imx8mp in the other; the directory name must not change the case list.
mkdir -p "$L/cx" "$L/cv"
slice "$L/cx/2026-11-imx8mp-gles3-x2-c29a5ffe-rows01-02" "$COMMIT" x2 0 1
slice "$L/cx/2026-11-imx8mp-gles3-x2-c29a5ffe-rows03-03" "$COMMIT" x2 2
slice "$L/cv/2026-11-imx8mp-gles3-c29a5ffe-rows01-02" "$COMMIT" imx8mp 0 1
slice "$L/cv/2026-11-imx8mp-gles3-c29a5ffe-rows03-03" "$COMMIT" imx8mp 2
nx=$(merge --notpass "$L"/cx/*/ 2>&1); nv=$(merge --notpass "$L"/cv/*/ 2>&1)
# --notpass labels X2 records with a "# measured on the Armadillo-X2" comment (the owner's rule); the case
# lines (everything else) must be identical.
[ "$(echo "$nx" | grep -v '^# measured on the Armadillo-X2')" = "$nv" ]; expect "(c) --notpass of x2 slices equals Verdin slices apart from the board label" $?
case $nx in *'# measured on the Armadillo-X2'*) expect "(c) x2 --notpass carries the board label" 0 ;; *) expect "(c) x2 --notpass carries the board label" 1 ;; esac
case $nv in *'Armadillo'*) expect "(c) Verdin --notpass carries no X2 label" 1 ;; *) expect "(c) Verdin --notpass carries no X2 label" 0 ;; esac
case $nx in *'e1:Fail dEQP-GLES3.b.1'*) expect "(c) the output names the failing case" 0 ;; *) expect "(c) the output names the failing case" 1 ;; esac

# (d) done_with_resets: accepted only with a read count, rc=4, every case with a result and a cause row.
# slice() writes verdict=done, resets=0 lines; a recovery slice is the same record with its entry-1 line replaced.
FX="$HERE/testdata/imx8mp-gles3-merge"
mkdir -p "$L/rec"
rslice() {   # NAME RESETS RC
    slice "$L/rec/$1" "$COMMIT" x2 0 1 2
    sed -i "s/^\(board.sh x2 e01 \)rc=0 verdict=done \(.*\) resets=0 /\1rc=$3 verdict=done_with_resets \2 resets=$2 /" "$L/rec/$1/README.md"
}
rslice ok 23 4; rslice unread unread 4; rslice badrc 23 1
out=$(merge --causes "$FX/causes.tsv" --check "$L/rec/ok"); rc=$?
expect "(d) done_with_resets with a read count and a cause: --check exits 0" $rc
case $out in *'e1: GPU recovered 23 times'*'gc-gpu-hang-fixture'*) expect "(d) --check prints the resets and the cause" 0 ;; *) expect "(d) --check prints the resets and the cause" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes-none.tsv" --check "$L/rec/ok"); rc=$?
expect "(d) done_with_resets without a cause row: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'e1: verdict=done_with_resets resets=23'*'no row of the cause map names a cause id for e1'*) expect "(d) the FAIL line names the missing cause" 0 ;; *) expect "(d) the FAIL line names the missing cause" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes.tsv" --check "$L/rec/unread"); rc=$?
expect "(d) done_with_resets with resets=unread: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'resets=unread'*'resets unread'*) expect "(d) resets=unread stays a failure, named" 0 ;; *) expect "(d) resets=unread stays a failure, named" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes.tsv" --check "$L/rec/badrc"); rc=$?
expect "(d) done_with_resets with another rc: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'rc is not 4'*) expect "(d) the FAIL line names the rc" 0 ;; *) expect "(d) the FAIL line names the rc" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes.tsv" --totals "$L/rec/ok" 2>&1)
case $out in *'# e1: GPU recovered 23 times'*) expect "(d) --totals prints the resets" 0 ;; *) expect "(d) --totals prints the resets" 1 ;; esac
out=$(merge --causes "$FX/causes.tsv" --notpass "$L/rec/ok" 2>&1)
case $out in *'# e1: GPU recovered 23 times'*) expect "(d) --notpass prints the resets" 0 ;; *) expect "(d) --notpass prints the resets" 1 ;; esac

# (e) --totals counts a console-read entry from its slice's cases.tsv: the filter also began two cases outside
# the mustpass (a.x, a.y, both Fail); the row's tally says 3 failed and names none (console read), cases.tsv names the one mustpass Fail.
CS="$FX/console-slice"
out=$(python3 "$MERGE" --table "$FX/table.txt" --mustpass "$FX/mustpass.txt" --totals "$CS" 2>&1)
if grep -Eq '^e0 +4 +6 +3 +1 +0 +0 +0$' <<<"$out"; then expect "(e) --totals counts a console-read entry's mustpass split from cases.tsv" 0
else expect "(e) --totals counts a console-read entry's mustpass split from cases.tsv" 1; echo "$out"; fi

# (f) accepted shortfall: a done_stopped entry 1 that began 1 of its 2 cases (one Fail, one without a result) passes only
# when the cause map declares it at the campaign commit; the OK line names it. sslice NAME: entries 0 1 2 with entry 1 short.
mkdir -p "$L/short"
sslice() {
    slice "$L/short/$1" "$COMMIT" x2 0 1 2
    sed -i "s/^\(board.sh x2 e01 \)rc=0 verdict=done /\1rc=4 verdict=done_stopped /" "$L/short/$1/README.md"
    sed -i "s/^1\tdEQP-GLES3.b.\*\t2\t1\t1\t/1\tdEQP-GLES3.b.*\t1\t0\t1\t/" "$L/short/$1/results.tsv"
}
sslice s
out=$(merge --causes "$FX/causes-none.tsv" --check "$L/short/s" 2>/dev/null); rc=$?
expect "(f) undeclared shortfall: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'e1: verdict=done_stopped resets=0 rc=4 is not a clean done'*) expect "(f) undeclared: the FAIL line names e1" 0 ;; *) expect "(f) undeclared: the FAIL line names e1" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes-shortfall.tsv" --check "$L/short/s" 2>/dev/null); rc=$?
expect "(f) declared shortfall with a record: --check exits 0" $rc
case $out in *'accepted shortfall: e1 (gc-fixture-family)'*'issue: to be filed'*) expect "(f) declared: --check names the accepted shortfall" 0 ;; *) expect "(f) declared: --check names the accepted shortfall" 1; echo "$out" ;; esac
case $out in *'entries with a record: OK (1 accepted shortfall: e1 gc-fixture-family)'*) expect "(f) declared: the OK line names it" 0 ;; *) expect "(f) declared: the OK line names it" 1; echo "$out" ;; esac
out=$(merge --causes "$FX/causes-shortfall.tsv" --totals "$L/short/s" 2>/dev/null)
case $out in *'# accepted shortfall: e1 (gc-fixture-family)'*) expect "(f) --totals prints the accepted shortfall" 0 ;; *) expect "(f) --totals prints the accepted shortfall" 1 ;; esac
mkdir -p "$L/short/norec"; slice "$L/short/norec/a" "$COMMIT" x2 0; slice "$L/short/norec/b" "$COMMIT" x2 2
out=$(merge --causes "$FX/causes-shortfall.tsv" --check "$L"/short/norec/*/ 2>/dev/null); rc=$?
expect "(f) declared entry without a record: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'e1: accepted shortfall declared (gc-fixture-family) but no input has a record'*) expect "(f) no record: the FAIL line names the declaration" 0 ;; *) expect "(f) no record: the FAIL line names the declaration" 1; echo "$out" ;; esac
slice "$L/short/clean" "$COMMIT" x2 0 1 2
out=$(merge --causes "$FX/causes-shortfall.tsv" --check "$L/short/clean" 2>/dev/null); rc=$?
expect "(f) declared entry with a clean done (stale row): --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'e1: accepted shortfall declared'*'stale'*) expect "(f) stale: the FAIL line says the row is stale" 0 ;; *) expect "(f) stale: the FAIL line says the row is stale" 1; echo "$out" ;; esac
sslice rs; sed -i "s/^\(board.sh x2 e01 .*\) resets=0 /\1 resets=3 /" "$L/short/rs/README.md"
out=$(merge --causes "$FX/causes-shortfall.tsv" --check "$L/short/rs" 2>/dev/null); rc=$?
expect "(f) declared entry with resets: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'not the accepted shortfall declared (gc-fixture-family): resets is not 0'*) expect "(f) resets: the FAIL line names them" 0 ;; *) expect "(f) resets: the FAIL line names them" 1; echo "$out" ;; esac
slice "$L/short/other" "$COMMIT" x2 0 1 2
sed -i "s/^\(board.sh x2 e02 \)rc=0 verdict=done /\1rc=4 verdict=done_stopped /" "$L/short/other/README.md"
sed -i "s/^2\tdEQP-GLES3.c.\*\t1\t1\t0\t/2\tdEQP-GLES3.c.*\t0\t0\t0\t/" "$L/short/other/results.tsv"
out=$(merge --causes "$FX/causes-shortfall.tsv" --check "$L/short/other" 2>/dev/null); rc=$?
expect "(f) a declaration of another commit does not apply: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'e2: verdict=done_stopped resets=0 rc=4 is not a clean done'*) expect "(f) another commit: e2 stays undeclared" 0 ;; *) expect "(f) another commit: e2 stays undeclared" 1; echo "$out" ;; esac
printf 'accepted-shortfall\te1\tgc-fixture-family\n' > "$ROOT/causes-bad.tsv"
out=$(merge --causes "$ROOT/causes-bad.tsv" --check "$L/short/s" 2>/dev/null); rc=$?
expect "(f) a malformed declaration row: --check exits 1" $((rc == 1 ? 0 : 1))
case $out in *'an accepted-shortfall row is'*) expect "(f) malformed: the FAIL line names the row shape" 0 ;; *) expect "(f) malformed: the FAIL line names the row shape" 1; echo "$out" ;; esac
# (f) rows are keyed by entry and commit: one entry declared for two commits is judged by the campaign's row.
printf 'accepted-shortfall\te1\tgc-old-family\t9bc82915\tfixture: old\n' | cat - "$FX/causes-shortfall.tsv" > "$ROOT/causes-two.tsv"
out=$(merge --causes "$ROOT/causes-two.tsv" --check "$L/short/s" 2>/dev/null); rc=$?
case $rc:$out in 0:*'OK (1 accepted shortfall: e1 gc-fixture-family)'*) expect "(f) two commits of one entry: the campaign's row applies" 0 ;; *) expect "(f) two commits of one entry: the campaign's row applies" 1; echo "$out" ;; esac
printf 'accepted-shortfall\te1\tgc-again\tc29a5ffe\tfixture: repeat\n' | cat "$ROOT/causes-two.tsv" - > "$ROOT/causes-twice.tsv"
out=$(merge --causes "$ROOT/causes-twice.tsv" --check "$L/short/s" 2>/dev/null); rc=$?
case $rc:$out in 1:*'e1 is declared twice for commit c29a5ffe'*) expect "(f) a repeat of one entry and commit is refused" 0 ;; *) expect "(f) a repeat of one entry and commit is refused" 1; echo "$out" ;; esac
# (g) a slice that keeps only a slice-format cases.tsv (no console file in the tree, as the 5b091df8 X2 slices):
# read_statuses() takes the per-case statuses from it, so --notpass names the NotSupported and the Fail case.
CO="$FX/cases-only-slice"
out=$(python3 "$MERGE" --table "$FX/table.txt" --mustpass "$FX/mustpass.txt" --notpass "$CO" 2>&1)
case $out in *'e0:NotSupported dEQP-GLES3.a.1'*) expect "(g) a cases-only slice: --notpass names its NotSupported case" 0 ;; *) expect "(f) a cases-only slice: --notpass names its NotSupported case" 1; echo "$out" ;; esac
case $out in *'e0:Fail dEQP-GLES3.a.3'*) expect "(g) a cases-only slice: --notpass names its Fail case" 0 ;; *) expect "(f) a cases-only slice: --notpass names its Fail case" 1 ;; esac
case $out in *'e0:Pass '*) expect "(g) a cases-only slice: no Pass case is listed" 1 ;; *) expect "(g) a cases-only slice: no Pass case is listed" 0 ;; esac

# (h) --totals takes a cases-only slice's mustpass split from its cases.tsv (listed=all, a line for every mustpass
# case), as --notpass does: e0's filter also began a Pass and a Fail outside the mustpass, e1 stopped after b.0
# (NoResult lines). The tally guess would take the extras off Pass and leave one Fail too many.
RT="$HERE/testdata/imx8mp-gles3-report-totals"
out=$(python3 "$MERGE" --table "$RT/table.txt" --mustpass "$RT/mustpass.txt" --totals "$RT"/*-rows01-02 2>&1)
if grep -Eq '^e0 +4 +6 +2 +1 +0 +1 +0$' <<<"$out" && grep -Eq '^e1 +3 +2 +0 +1 +0 +0 +2$' <<<"$out"; then
    expect "(h) --totals counts a cases-only entry's mustpass split from cases.tsv" 0
else expect "(h) --totals counts a cases-only entry's mustpass split from cases.tsv" 1; echo "$out"; fi

# (i) an entry in parts: PTABLE's entry 0 has two patterns; part NAME FILTER BEGUN PASSED FAILED NAMES [RESETS]
# is an input that ran entry 0 with FILTER. rest is entry 1, whole.
PTABLE=$ROOT/ptable.txt PMUST=$ROOT/pmust.txt PL=$ROOT/parts
printf 'dEQP-GLES3.a.*,dEQP-GLES3.b.*\ndEQP-GLES3.c.*\n' > "$PTABLE"
printf 'dEQP-GLES3.%s\n' a.0 a.1 b.0 b.1 b.2 c.0 > "$PMUST"
part() {
    mkdir -p "$PL/$1"
    local v=done rc=0; case ${7:-0} in 0|unread) ;; *) v=done_with_resets rc=4 ;; esac
    printf '# slice at origin/main %s\nboard.sh x2 e00 rc=%s verdict=%s result=record:DEQP resets=%s record=x\n' \
        "$COMMIT" $rc $v "${7:-0}" > "$PL/$1/README.md"
    printf '0\t%s\t%s\t%s\t%s\t0\t0\t-\t%s\n' "$2" "$3" "$4" "$5" "$6" > "$PL/$1/results.tsv"
}
keys() { printf '%s\n' "${@:2}" > "$PL/$1/slice.txt"; }     # NAME key=value...
pm() { (cd "$PL" && python3 -I "$MERGE" --table "$PTABLE" --mustpass "$PMUST" --causes "$PC" "$@" 2>&1); }
# has WHAT RC TEXT...: the last run's exit code is RC and its output has each TEXT; hasnt WHAT TEXT: it has not.
has() {
    local what=$1 want=$2 ok=0 t; shift 2
    [ "$rc" = "$want" ] || ok=1
    for t in "$@"; do grep -qF -- "$t" <<<"$out" || ok=1; done
    expect "$what" $ok; [ $ok = 0 ] || printf 'exit %s\n%s\n' "$rc" "$out"
}
hasnt() { if grep -qF -- "$2" <<<"$out"; then expect "$1" 1; echo "$out"; else expect "$1" 0; fi; }
PC=$ROOT/pcauses.tsv
printf 'gc-gpu-hang-fixture\tdEQP-GLES3.b.*\tfixture\n' > "$PC"
A='dEQP-GLES3.a.*' B='dEQP-GLES3.b.*'
part pa "$A" 2 1 1 dEQP-GLES3.a.1
part pb "$B" 3 2 1 dEQP-GLES3.b.2
mkdir -p "$PL/rest"
printf '# slice at origin/main %s\nboard.sh x2 e01 rc=0 verdict=done result=record:DEQP resets=0 record=x\n' "$COMMIT" > "$PL/rest/README.md"
printf '1\tdEQP-GLES3.c.*\t1\t1\t0\t0\t0\t-\t-\n' > "$PL/rest/results.tsv"
out=$(pm --check pa pb rest); rc=$?
has "(i) two complete parts are the entry" 0 '2 entries with a record: OK' 'e0 is recorded in 2 parts, together its 5 mustpass cases: pa (2) + pb (3)'
out=$(pm --totals pa pb rest | tr -s ' '); rc=$?
has "(i) the counts of the parts are summed" 0 'e0 5 5 3 2 0 0 0'
out=$(pm --notpass pa pb rest); rc=$?
has "(i) the not-pass lists of the parts are joined" 0 'e0:Fail dEQP-GLES3.a.1' 'e0:Fail dEQP-GLES3.b.2'
out=$(pm --check --partial pa); rc=$?
has "(i) a missing part is refused with --partial too, naming what no input has" 1 'pa: entry 0 filter differs from the table: missing part: no input has 3 of the' "$B"
out=$(pm --check pa rest); rc=$?
has "(i) an entry with a missing part has no record" 1 'no record: 1 of 2 entries (0)'
part pab "$A,dEQP-GLES3.b.0" 3 3 0 -
out=$(pm --check pab pb rest); rc=$?
has "(i) overlapping parts are refused, naming the shared case" 1 'entry 0 is in both pab and pb: the parts overlap in 1 case(s) (first: dEQP-GLES3.b.0)'
part pbc "$B,dEQP-GLES3.c.0" 4 4 0 -
out=$(pm --check pa pbc rest); rc=$?
has "(i) a part with another entry's case is refused, naming it" 1 'pbc: entry 0' '1 case(s) of other entries (first: dEQP-GLES3.c.0)'
part pbz "$B,dEQP-GLES3.z.*" 4 4 0 -
out=$(pm --check pa pbz rest); rc=$?
has "(i) a part with a pattern foreign to the entry is refused, naming it" 1 'pbz: entry 0' 'matches dEQP-GLES3.z.*'
part pbn "$B" 3 2 1 dEQP-GLES3.a.0
out=$(pm --check pa pbn rest); rc=$?
has "(i) a part whose record names the other part's case is refused" 1 'pbn: entry 0' 'its record names dEQP-GLES3.a.0'
part pbd "$B" - - 0 -
out=$(pm --check --partial pa pbd); rc=$?
has "(i) a part without a usable tally is refused with --partial too" 1 'pbd: entry 0' 'no usable record'
part re "$B,$A" 5 5 0 -
out=$(pm --check re rest); rc=$?
has "(i) one input alone still needs the table's filter" 1 're: entry 0 filter differs from the table'
part whole "$A,$B" 5 5 0 -
out=$(pm --check whole pb rest); rc=$?
has "(i) a part beside the whole entry is refused" 1 'pb: entry 0 filter differs from the table, and whole has the whole entry'
# the reset rules hold for each part, and the recoveries are summed
part pbu "$B" 3 3 0 - unread
out=$(pm --check pa pbu rest); rc=$?
has "(i) an unread reset count in one part is refused" 1 'e0: verdict=done resets=unread' '(pbu)'
part par "$A" 2 2 0 - 2; part pbr "$B" 3 3 0 - 3
out=$(pm --check par pbr rest); rc=$?
has "(i) the recoveries of the parts are summed" 0 'e0: GPU recovered 5 times'
# a case part a began outside the mustpass does not stand in for one part b lacks
part pax "$A" 3 3 0 -; part pbs "$B" 2 2 0 - 3
out=$(pm --check pax pbs rest); rc=$?
has "(i) an extra case of one part does not hide another part's missing one" 1 'not every case has a result (none=1)' 'e0: begun 2 of 3 mustpass (shortfall) in the part pbs'
out=$(pm --totals pax pbs rest | tr -s ' '); rc=$?
has "(i) --totals keeps that case under none" 0 'e0 5 5 4 0 0 0 1'

# (j) replaces=: the slice that names another gives the entries both have; the named one keeps its others.
O=2026-12-01-x2-gles3-c29a5ffe-old N=2026-12-02-x2-gles3-c29a5ffe-new
part $O "$A,$B" 5 4 1 dEQP-GLES3.a.0 unread
tail -n 1 "$PL/rest/README.md" >> "$PL/$O/README.md"; cat "$PL/rest/results.tsv" >> "$PL/$O/results.tsv"
part $N "$A,$B" 5 5 0 -
out=$(pm --check $O $N); rc=$?
has "(j) two default inputs with one entry and no replaces= are refused" 1 "entry 0 is in both $O and $N"
keys $N board=x2 "replaces=2026-12-01-x2-gles3-c29a5ffe-absent,$O"
for order in "$O/ $N/" "$N/ $O/"; do
    out=$(pm --check $order); rc=$?
    has "(j) the replacing slice gives the entry ($order)" 0 '2 entries with a record: OK' "$N/ replaces $O/ for entries 0"
done
out=$(pm --notpass $O $N); rc=$?
hasnt "(j) nothing of the replaced row is listed" dEQP-GLES3.a.0
keys $O "replaces=$N"
out=$(pm --check $O $N); rc=$?
has "(j) slices that replace each other are refused" 1 'entry 0: replaces= forms a cycle' 'no record: 1 of 2 entries (0)'
rm "$PL/$O/slice.txt" "$PL/$N/slice.txt"
keys pa "replaces=$O"; keys pb "replaces=$O"
out=$(pm --check $O pa pb); rc=$?
has "(j) two parts replace a whole entry" 0 '2 entries with a record: OK' 'e0 is recorded in 2 parts'
out=$(pm --check $O pa); rc=$?
has "(j) one part that replaces the whole entry leaves it incomplete" 1 'pa: entry 0 filter differs from the table: missing part'
rm "$PL/pa/slice.txt" "$PL/pb/slice.txt"

# (k) variant=: the slice is left out and named, whatever its commit.
cp -r "$PL/$O" "$PL/var"; sed -i "s/$COMMIT/$OLD/" "$PL/var/README.md"; keys var board=x2 variant=knob
out=$(pm --check var $N rest); rc=$?
has "(k) a variant input is left out of the campaign" 0 'checked 2 inputs, 2 entries with a record: OK'
[ "$(grep -c '^variant knob: ignoring var ' <<<"$out")" = 1 ]; expect "(k) one line names the variant" $?
out=$(pm --check var rest); rc=$?
has "(k) an entry only a variant has is missing" 1 'no record: 1 of 2 entries (0)'
out=$(pm --check --partial var); rc=$?
has "(k) nothing but variants is an error" 2 'every input is a variant'

# (l) the shortfall is counted in mustpass cases: LTABLE's entry 0 has 3 mustpass cases and its filter begins
# more. lslice NAME LISTED CASE=STATUS...: the tally says 4 begun, 4 passed; cases.tsv names the cases.
LTABLE=$ROOT/ltable.txt LMUST=$ROOT/lmust.txt LL=$ROOT/short-cases
printf 'dEQP-GLES3.a.*\n' > "$LTABLE"
printf 'dEQP-GLES3.%s\n' a.0 a.1 a.2 > "$LMUST"
lslice() {   # NAME LISTED CASE=STATUS...
    local d=$LL/$1 listed=$2 c; shift 2
    slice "$d" "$COMMIT" x2 0
    sed -i "s/^0\t.*/0\tdEQP-GLES3.a.*\t4\t4\t0\t0\t0\t0\t-/" "$d/results.tsv"
    printf 'listed=%s\n' "$listed" > "$d/slice.txt"
    printf 'case\tstatus\tvalue\tdetail\n' > "$d/cases.tsv"
    for c in "$@"; do printf 'dEQP-GLES3.%s\t%s\t-\t\n' "${c%=*}" "${c#*=}" >> "$d/cases.tsv"; done
}
lm() { (cd "$LL" && python3 -I "$MERGE" --table "$LTABLE" --mustpass "$LMUST" --causes "$LC" "$@" 2>&1); }
LC=$ROOT/lcauses-none.tsv; : > "$LC"
lslice hidden all a.0=Pass a.1=Pass a.x=Pass a.y=Pass
out=$(lm --check hidden); rc=$?
has "(l) extra cases do not hide a shortfall: --check exits 1" 1 'FAIL: e0: begun 2 of 3 mustpass: a shortfall that no accepted-shortfall row declares'
lslice noresult all a.0=Pass a.1=Pass a.2=NoResult a.x=Pass
out=$(lm --check noresult); rc=$?
has "(l) a NoResult line is no result: --check exits 1" 1 'FAIL: e0: begun 2 of 3 mustpass'
out=$(lm --totals hidden); rc=$?
has "(l) without --check an undeclared shortfall only warns" 0 'WARNING: e0: begun 2 of 3 mustpass (shortfall)'
hasnt "(l) without --check there is no FAIL line" 'FAIL'
# declared: the entry stopped, its record says so, the row names entry and commit
LC=$ROOT/lcauses.tsv
printf 'accepted-shortfall\te0\tgc-fixture-family\t%s\tfixture: stopped\n' "${COMMIT:0:8}" > "$LC"
cp -r "$LL/hidden" "$LL/declared"
sed -i "s/^\(board.sh x2 e00 \)rc=0 verdict=done /\1rc=4 verdict=done_stopped /" "$LL/declared/README.md"
out=$(lm --check declared); rc=$?
has "(l) a declared shortfall passes, though extra cases fill the tally" 0 'accepted shortfall: e0 (gc-fixture-family)' '1 entries with a record: OK (1 accepted shortfall: e0 gc-fixture-family)' 'WARNING: e0: begun 2 of 3'
hasnt "(l) a declared shortfall has no FAIL line" 'FAIL:'
# listed=notpass names only what did not pass: an absent case passed
LC=$ROOT/lcauses-none.tsv
lslice notpass notpass a.1=NotSupported
out=$(lm --check notpass); rc=$?
has "(l) listed=notpass: an absent case is no shortfall" 0 '1 entries with a record: OK'
hasnt "(l) listed=notpass: no shortfall warning" '(shortfall)'

# (m) the entry count of the --check line: board.sh tally writes a '-' row for every entry a slice did not run,
# and such an entry has no record.
slice "$L/dashes" "$COMMIT" x2 0
printf '%s\tdEQP-GLES3.%s.*\t-\t-\t-\t-\t-\t-\t-\n' 1 b 2 c >> "$L/dashes/results.tsv"
out=$(merge --check --partial "$L/dashes" 2>&1); rc=$?
has "(m) '-' rows are not counted as entries with a record" 0 '1 entries with a record: OK; 2 of 3 entries have none'
out=$(merge --check "$L/dashes" 2>&1); rc=$?
has "(m) without --partial they are refused and not counted" 1 'no record: 2 of 3 entries (1-2)' '1 entries with a record: FAILED'
hasnt "(m) without --partial the verdict line has no 'have none'" 'have none'

echo "merge-selftest x2 names:$([ $FAILS = 0 ] && echo OK || echo "FAILED ($FAILS)")"
[ $FAILS = 0 ]
