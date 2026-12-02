#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/am62p-gles3-acceptance.sh: fixture repositories under
# mktemp -d in $TMPDIR, each holding a copy of the tree generator, the
# mustpass list and the tree table, plus a not-pass TSV and a #1285 note made
# to pass or fail c1-c4. Last, a TSV header naming two builds must give c1 FAIL
# and c3 PASS. Reads only testdata/am62p-gles3-acceptance/ and the scripts it runs.
#
#   tools/cts/am62p-gles3-acceptance-selftest.sh
#
# Exit 0 when every case behaves, 1 otherwise.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ACC="$HERE/am62p-gles3-acceptance.sh"
TOP=$(cd "$HERE/../.." && pwd)
# every table, list and TSV the cases read is a copy under testdata: the live
# tree's own (moving) mustpass list, tree table and TSV are the checker's row
DATA="$HERE/testdata/am62p-gles3-acceptance"
WORK=$(mktemp -d "${TMPDIR:-$TOP/build}/am62p-acc-selftest.XXXXXX") || exit 1
trap 'rm -rf "$WORK"' EXIT
BAD=0
SHA=0123456789abcdef0123456789abcdef01234567
SHA8=${SHA:0:8}
N=$(grep -cv -e '^#' -e '^[[:space:]]*$' "$DATA/am62p-gles3-tree.txt")

fail() {
	echo "FAIL: $*" >&2
	BAD=$((BAD + 1))
}

# fixture <name>: a repository whose record passes c1-c4 at $SHA8
fixture() {
	local r="$WORK/$1"
	mkdir -p "$r/tools/cts" "$r/docs/es3" "$r/docs/notes"
	cp "$HERE/gen-am62p-gles3-tree.py" "$DATA/gles3-mustpass.txt" "$DATA/am62p-gles3-tree.txt" "$r/tools/cts/"
	printf '# x\n' >"$r/tools/cts/RESULTS.md"
	printf '# x\n' >"$r/tools/cts/STATUS.md"
	printf '# x\n' >"$r/ROADMAP.md"
	{
		printf '# dEQP-GLES3 on the TI AM62P: header\n'
		printf '# rows 0-%d: build %s, run 2026-11-30\n' $((N - 1)) "$SHA8"
		printf 'Fail\tdEQP-GLES3.functional.a.b\tmsg\n'
		printf 'NotSupported\tdEQP-GLES3.functional.a.c\tmsg\n'
	} >"$r/docs/es3/am62p-gles3-notpass.tsv"
	{
		printf '# note\n\n## 1. Earlier\n\nrow 30 resets 4 (old, outside the outcome section)\n\n'
		printf '## 9. Outcome (#1285)\n\nBuild %s, run 2026-11-30.\n\n' "$SHA8"
		printf '| row | case | resets | time |\n|---|---|---|---|\n'
		for i in $(seq 22 38); do printf '| %d | x | 0 | 12 s |\n' "$i"; done
		printf '\n## 10. After\n\nrow 31 resets 2\n'
	} >"$r/docs/notes/pvr-3d-mipmap-hang.md"
	git -C "$r" init -q
	git -C "$r" add -A
	git -C "$r" -c user.name=t -c user.email=t@t commit -q -m fixture
	printf '%s\n' "$r"
}

# expect <name> <want exit> <grep -E pattern on stdout>... -- <acceptance args>
expect() {
	local name=$1 want=$2
	shift 2
	local pats=()
	while [ $# -gt 0 ] && [ "$1" != -- ]; do
		pats+=("$1")
		shift
	done
	shift
	local out rc
	out=$(bash "$ACC" "$@" 2>"$WORK/stderr")
	rc=$?
	[ "$rc" -eq "$want" ] || fail "$name: exit $rc, want $want; stdout: $out"
	local p
	for p in "${pats[@]}"; do
		printf '%s\n' "$out" | grep -Eq "$p" || fail "$name: stdout lacks /$p/: $out"
	done
}

# --- pass -------------------------------------------------------------------
R=$(fixture pass)
expect pass 0 '^c1 PASS ' '^c2 PASS ' '^c3 PASS ' '^c4 PASS ' '^c5 PASS \(informational\)' -- --root "$R"
expect pass-sha 0 '^c1 PASS .*'"$SHA8" '^c4 PASS ' -- --root "$R" --sha "$SHA"
expect pass-sha8 0 '^c1 PASS ' -- --root "$R" --sha "$SHA8"

# re-split rows: 22 split into 22a/22b (one range each), prose outcome lines
R=$(fixture resplit)
T="$R/docs/es3/am62p-gles3-notpass.tsv"
sed -i "s/^# rows 0-.*/# rows 0-21: build $SHA8, run 2026-11-30\n# rows 22a-22a: build $SHA8, run 2026-12-01\n# rows 22b-22b: build $SHA8, run 2026-12-01\n# rows 23-$((N - 1)): build $SHA8, run 2026-11-30/" "$T"
M="$R/docs/notes/pvr-3d-mipmap-hang.md"
sed -i '/^| 22 |/d' "$M"
sed -i 's/^## 10. After$/- row 22a: 7 cases, resets 0\n- row 22b: 8 cases, 0 resets\n\n&/' "$M"
expect resplit 0 '^c1 PASS ' '^c4 PASS ' -- --root "$R" --sha "$SHA"

# the header gles3-notpass.py --splice --resplit writes: one range over the base
# rows, the re-split rows named in a parenthesis
R=$(fixture resplit-head)
T="$R/docs/es3/am62p-gles3-notpass.tsv"
sed -i "s/^# rows 0-.*/# rows 0-$((N - 1)) (21 re-split as 21a-21b, 30 re-split as 30a-30c): build $SHA8, run 2026-11-30\/12-01/" "$T"
expect resplit-head 0 '^c1 PASS .*'"$SHA8" -- --root "$R" --sha "$SHA"

# a re-split made in the generator: MAX_CASES 1900 gives the tree table one more
# row (N+1) and the splice writes 'rows 0-<N-1> (R re-split as Ra-Rb)'
regen() { # regen <fixture>: the fixture's generator re-split, its table regenerated
	sed -i 's/^MAX_CASES = 2000/MAX_CASES = 1900/' "$1/tools/cts/gen-am62p-gles3-tree.py"
	python3 -I "$1/tools/cts/gen-am62p-gles3-tree.py" >/dev/null || fail "regen $1: generator failed"
	N2=$(grep -cv -e '^#' -e '^[[:space:]]*$' "$1/tools/cts/am62p-gles3-tree.txt")
	[ "$N2" -eq $((N + 1)) ] || fail "regen $1: $N2 tree rows, want $((N + 1))"
}
R=$(fixture gen-resplit)
regen "$R"
T="$R/docs/es3/am62p-gles3-notpass.tsv"
sed -i "s/^# rows 0-.*/# rows 0-$((N - 1)) (21 re-split as 21a-21b): build $SHA8, run 2026-11-30\/12-01/" "$T"
expect gen-resplit 0 '^c1 PASS .*'"$SHA8" '^c3 PASS ' -- --root "$R" --sha "$SHA"

R=$(fixture gen-resplit-missing)
regen "$R"
sed -i "s/^# rows 0-.*/# rows 0-$((N - 2)) (21 re-split as 21a-21b): build $SHA8, run 2026-11-30/" "$R/docs/es3/am62p-gles3-notpass.tsv"
expect gen-resplit-missing-row 1 "^c1 FAIL .*rows $((N - 1)) of" -- --root "$R"

R=$(fixture gen-resplit-two)
regen "$R"
sed -i "s/^# rows 0-.*/# rows 0-30 (21 re-split as 21a-21b): build $SHA8, run 2026-11-30\n# rows 31-$((N - 1)): build ad2b5ed, run 2026-10-14/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect gen-resplit-two-builds 1 '^c1 FAIL .*2 builds' -- --root "$R"

R=$(fixture gen-resplit-note)
regen "$R"
sed -i "s/^# rows 0-.*/# rows 0-$((N - 1)): build $SHA8, run 2026-11-30/" "$R/docs/es3/am62p-gles3-notpass.tsv"
expect gen-resplit-no-note 1 "^c1 FAIL .*rows $N of" -- --root "$R"

# the re-split a plan commits: the generator gives functional.vertex_arrays an
# image of its own (OWN), so exactly one row of the table becomes two (N + 1
# rows), and the TSV is the one gles3-notpass.py --splice --tree <new table>
# --resplit R=2 itself writes for the two new rows
R=$(fixture gen-own)
G="$R/tools/cts/gen-am62p-gles3-tree.py"
python3 -I - "$G" <<'EOF'
import sys
s = open(sys.argv[1]).read()
assert "OWN = {\n" in s
open(sys.argv[1], "w").write(s.replace("OWN = {\n", "OWN = {\n    'functional.vertex_arrays',\n", 1))
EOF
python3 -I "$G" >/dev/null || fail "gen-own: the patched generator does not write its table"
GN=$(grep -cv -e '^#' -e '^[[:space:]]*$' "$R/tools/cts/am62p-gles3-tree.txt")
# the re-split base row: the first data line the two tables do not share
GR=$(python3 -I - "$DATA/am62p-gles3-tree.txt" "$R/tools/cts/am62p-gles3-tree.txt" <<'EOF'
import sys
a, b = ([l for l in open(p).read().splitlines() if l.strip() and not l.startswith("#")] for p in sys.argv[1:])
print(next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), len(a)))
EOF
)
if [ "$GN" -ne $((N + 1)) ]; then
	fail "gen-own: the patched generator writes $GN rows, want $((N + 1)) (is vertex_arrays already alone?)"
else
	git -C "$R" -c user.name=t -c user.email=t@t commit -q -am 'generator re-split'
	T="$R/docs/es3/am62p-gles3-notpass.tsv"
	grep "^dEQP-GLES3.functional.vertex_arrays\." "$DATA/gles3-mustpass.txt" | head -2 |
		sed 's/$/\tFail\tbad/' >"$WORK/gen-own-src.tsv"
	grep '^#' "$T" >"$WORK/gen-own-old.tsv"
	python3 -I "$HERE/gles3-notpass.py" --splice "$WORK/gen-own-old.tsv" --rows "$GR-$((GR + 1))" \
		--mustpass "$DATA/gles3-mustpass.txt" --tree "$R/tools/cts/am62p-gles3-tree.txt" --resplit "$GR=2" --commit "$SHA8" --date 2026-12-01 \
		-o "$T" "$WORK/gen-own-src.tsv" >/dev/null 2>"$WORK/stderr" ||
		fail "gen-own: the splice refuses the re-split rows: $(cat "$WORK/stderr")"
	grep -q "^# rows 0-$((N - 1)) ($GR re-split as ${GR}a-${GR}b): build $SHA8, " "$T" ||
		fail "gen-own: the splice wrote another header: $(grep '^# rows' "$T")"
	expect gen-own 0 "^c1 PASS rows 0-$((N - 1)) of $GN tree images .*$SHA8" \
		'^c2 PASS ' '^c3 PASS ' '^c4 PASS ' -- --root "$R" --sha "$SHA"
	# the same with the parts named one by one
	sed -i "/^# rows 0-/c\\# rows 0-$((GR - 1)): build $SHA8, run 2026-11-30\\n# rows ${GR}a-${GR}b: build $SHA8, run 2026-12-01" "$T"
	[ "$GR" -eq $((N - 1)) ] || sed -i "/^# rows ${GR}a-/a\\# rows $((GR + 1))-$((N - 1)): build $SHA8, run 2026-11-30" "$T"
	expect gen-own-subrows 0 "^c1 PASS rows 0-$((N - 1)) of $GN tree images" -- --root "$R" --sha "$SHA"
	# negative: part a missing, part a of a second build, the re-split not
	# named. Only c1 is asked for, so c3 gets a generator that does nothing
	# (its real --self-test costs seconds on each acceptance call).
	printf 'import sys\nsys.exit(0)\n' >"$G"
	sed -i "s/^# rows ${GR}a-${GR}b: /# rows ${GR}b: /" "$T"
	expect gen-own-part-missing 1 "^c1 FAIL .*rows $GR are re-split with parts missing" -- --root "$R"
	sed -i "/^# rows ${GR}b: /a\\# rows ${GR}a: build fedcba98, run 2026-12-02" "$T"
	expect gen-own-part-two-builds 1 '^c1 FAIL .*2 builds \(01234567, fedcba98\)' -- --root "$R"
	sed -i "/^# rows /d" "$T"
	sed -i "1i\\# rows 0-$((N - 1)): build $SHA8, run 2026-11-30" "$T"
	expect gen-own-unnamed 1 "^c1 FAIL .*rows $N of 0-$N have no header range" -- --root "$R"
fi

# --- c1 fail ----------------------------------------------------------------
R=$(fixture c1-two)
sed -i "s/^# rows 0-.*/# rows 0-10: build b25997e4, run 2026-11-22\n# rows 11-$((N - 1)): build ad2b5ed, run 2026-10-13\/14/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-two-builds 1 '^c1 FAIL .*2 builds' '^c2 PASS ' '^c3 PASS ' '^c4 FAIL ' -- --root "$R"
expect c1-two-builds-sha 1 '^c1 FAIL .*2 builds' '^c4 PASS ' -- --root "$R" --sha "$SHA"

R=$(fixture c1-resplit-two)
sed -i "s/^# rows 0-.*/# rows 0-30 (21 re-split as 21a-21b): build $SHA8, run 2026-11-30\n# rows 31-$((N - 1)): build ad2b5ed, run 2026-10-14/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-resplit-two-builds 1 '^c1 FAIL .*2 builds' -- --root "$R"

R=$(fixture c1-resplit-gap)
sed -i "s/^# rows 0-.*/# rows 0-20 (21 re-split as 21a-21b): build $SHA8, run 2026-11-30\n# rows 22-$((N - 1)): build $SHA8, run 2026-11-30/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-resplit-missing-row 1 '^c1 FAIL .*rows 21 of' -- --root "$R"

R=$(fixture c1-gap)
sed -i "s/^# rows 0-.*/# rows 0-20: build $SHA8, run 2026-11-30\n# rows 22-$((N - 1)): build $SHA8, run 2026-11-30/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-gap 1 '^c1 FAIL .*rows 21 of' -- --root "$R"

R=$(fixture c1-short)
sed -i "s/^# rows 0-.*/# rows 0-$((N - 2)): build $SHA8, run 2026-11-30/" "$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-short 1 "^c1 FAIL .*rows $((N - 1)) of" -- --root "$R"

R=$(fixture c1-beyond)
sed -i "s/^# rows 0-.*/# rows 0-$N: build $SHA8, run 2026-11-30/" "$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-beyond 1 '^c1 FAIL .*beyond' -- --root "$R"

R=$(fixture c1-twice)
sed -i "s/^# rows 0-.*/# rows 0-30: build $SHA8, run 2026-11-30\n# rows 30-$((N - 1)): build $SHA8, run 2026-12-01/" \
	"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-twice 1 '^c1 FAIL .*rows 30 are named by more than one' -- --root "$R"

R=$(fixture c1-noheader)
sed -i '/^# rows /d' "$R/docs/es3/am62p-gles3-notpass.tsv"
expect c1-noheader 1 '^c1 FAIL .*no .# rows' -- --root "$R"

R=$(fixture c1-sha)
expect c1-wrong-sha 1 '^c1 FAIL .*not fedcba98' '^c4 FAIL .*fedcba98' -- --root "$R" --sha fedcba9876543210fedcba9876543210fedcba98

# --- c2 fail ----------------------------------------------------------------
R=$(fixture c2)
printf 'NoResult\tdEQP-GLES3.functional.texture.filtering.3d.formats.rgba8_linear_mipmap_linear\t\n' \
	>>"$R/docs/es3/am62p-gles3-notpass.tsv"
expect c2-noresult 1 '^c1 PASS ' '^c2 FAIL 1 NoResult' -- --root "$R"

# --- c3 fail ----------------------------------------------------------------
R=$(fixture c3)
sed -i '$d' "$R/tools/cts/am62p-gles3-tree.txt"
expect c3-table 1 '^c3 FAIL --check exit' -- --root "$R"
R=$(fixture c3-gen)
rm "$R/tools/cts/gen-am62p-gles3-tree.py"
expect c3-nogen 1 '^c3 FAIL .*does not exist' -- --root "$R"

# --- c4 fail ----------------------------------------------------------------
R=$(fixture c4-nosec)
sed -i 's/^## 9. Outcome (#1285)$/## 9. Results/' "$R/docs/notes/pvr-3d-mipmap-hang.md"
expect c4-no-section 1 '^c4 FAIL .*no outcome section' -- --root "$R"

R=$(fixture c4-reset)
sed -i 's/^| 30 | x | 0 |/| 30 | x | 1 |/' "$R/docs/notes/pvr-3d-mipmap-hang.md"
expect c4-reset 1 '^c4 FAIL .*resets not 0: 30 \(1\)' -- --root "$R"

R=$(fixture c4-missing)
sed -i '/^| 38 |/d' "$R/docs/notes/pvr-3d-mipmap-hang.md"
expect c4-missing-row 1 '^c4 FAIL .*rows 38 have no resets' -- --root "$R"

R=$(fixture c4-nosha)
sed -i "s/^Build $SHA8, run/Build of the day, run/" "$R/docs/notes/pvr-3d-mipmap-hang.md"
expect c4-no-sha 1 "^c4 FAIL .*does not name build $SHA8" -- --root "$R"

# --- c5 informational only --------------------------------------------------
R=$(fixture c5)
printf 'edited\n' >>"$R/ROADMAP.md"
expect c5-edited 0 '^c5 FAIL \(informational\)' -- --root "$R"
expect c5-base 0 '^c5 FAIL \(informational\) no such revision' -- --root "$R" --base no-such-rev

# --- usage ------------------------------------------------------------------
expect usage-opt 2 -- --bogus
expect usage-arg 2 -- --sha
expect usage-hex 2 -- --sha xyz1234
expect usage-short 2 -- --sha abc
expect usage-root 2 -- --root "$WORK/no-such-dir"

# --- a TSV whose header names two builds ------------------------------------
# The header of the checked-in TSV as of 2026-12-02 (two builds), over the
# testdata tree table: c1 must say 'N builds', c3 must pass.
R=$(fixture two-builds)
cp "$DATA/am62p-gles3-notpass-two-builds.tsv" "$R/docs/es3/am62p-gles3-notpass.tsv"
CUR_NB=$(sed -n 's/^# rows [0-9a-z]*-[0-9a-z]*: build \([0-9a-fA-F]*\), run .*/\1/p' "$R/docs/es3/am62p-gles3-notpass.tsv" |
	tr 'A-F' 'a-f' | sort -u | wc -l)
[ "$CUR_NB" -gt 1 ] || fail "two-builds: the testdata TSV names $CUR_NB build(s)"
expect two-builds 1 "^c1 FAIL .*$CUR_NB builds" '^c3 PASS ' -- --root "$R"

if [ $BAD -eq 0 ]; then
	echo "am62p-gles3-acceptance self-test ok"
	exit 0
fi
echo "am62p-gles3-acceptance self-test: $BAD failure(s)" >&2
exit 1
