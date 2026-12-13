#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# tools/cts/x2-es2-slice.py on fake session records built here: a one-session
# write, a second session extending the directory, a record of another commit
# refused, an entry twice refused, a planted address refused; slices.py check
# on the result. Host only, no board.
# gate-row: row: tools   x2-es2-slice-selftest.sh (the X2 ES 2.0 regression slice writer: write, extend, refusals)
# gate-row: run: no_board_env bash tools/cts/x2-es2-slice-selftest.sh
# gate-row: reads: tools/cts/gles2-mustpass.txt tools/cts/imx8mp-full-tree.txt
# gate-row:   tools/cts/imx8mp-gles3-merge.py tools/cts/slices.py tools/cts/x2-es2-slice-selftest.sh
# gate-row:   tools/cts/x2-es2-slice.py
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/x2-es2-slice.py"
slices="$here/slices.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/x2-es2-slice-selftest.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

C=$(git -C "$here" rev-parse HEAD)
S8=${C:0:8}
OTHER=0123456789abcdef0123456789abcdef01234567
HEAD='# index	filter	begun	passed	failed	notsup	other	noresult	failing names (;-separated)'

# rec <name> <commit> <entry>... : a session record with those entries
rec() {
	local d="$t/rec/$1" c=$2 i f
	shift 2
	mkdir -p "$d"
	echo "commit=$c" > "$d/meta.txt"
	printf '%s\n' "$HEAD" > "$d/results.tsv"
	: > "$d/verdicts.txt"
	for i in "$@"; do
		f=$(grep -v '^#' "$here/imx8mp-full-tree.txt" | sed -n "$((i + 1))p")
		if [ "$i" = 1 ]; then
			printf '1\t%s\t19\t18\t1\t0\t0\t-\tdEQP-GLES2.functional.color_clear.complex_rgb\n' "$f" >> "$d/results.tsv"
		else
			printf '%s\t%s\t9\t9\t0\t0\t0\t-\t-\n' "$i" "$f" >> "$d/results.tsv"
		fi
		printf 'board.sh x2 e%02d rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00090009,00000000 back_after=40s\n' "$i" >> "$d/verdicts.txt"
		printf 'board.sh x2 e%02d-p1 rc=0 verdict=done page\n' "$i" >> "$d/verdicts.txt"
	done
}
run() { python3 -I "$tool" --log "$t/log" "$@"; }
dirs() { ls -d "$t"/log/*-x2-es2-* 2>/dev/null; }

rec a "$C" 0 1 2
rec b "$C" 3 4
rec dup "$C" 4 5
rec wrong "$OTHER" 6
rec bad "$C" 7
# planted values are joined at run time: no address-like text sits in the file
oct=10; usr=root
echo "board.sh x2 e07 rc=0 ssh $usr@$oct.1.2.3 record=594b0808,00090009,00000000" >> "$t/rec/bad/verdicts.txt"
rec tty "$C" 8
dv=/dev/tty; echo "board.sh x2 e08 rc=0 console=${dv}USB3 record=594b0808,00090009,00000000" >> "$t/rec/tty/verdicts.txt"
rec nometa "$C" 9
rm "$t/rec/nometa/meta.txt"

# one session
if run --commit "$C" --date 2026-12-10 "$t/rec/a" >"$t/out" 2>&1; then ok "one session written"; else bad "one session: $(cat "$t/out")"; fi
d=$(dirs)
[ "$(basename "$d")" = "2026-12-10-x2-es2-$S8" ] && ok "directory named <date>-x2-es2-<sha8>" || bad "directory name: $d"
grep -q '^board=x2$' "$d/slice.txt" && grep -q '^set=es2$' "$d/slice.txt" && grep -q "^commit=$C\$" "$d/slice.txt" && ok "slice.txt: board, set, commit" || bad "slice.txt keys"
grep -q 'measured on the Armadillo-X2' "$d/README.md" && grep -q 'Armadillo-X2' "$d/README.md" && ok "README names the Armadillo-X2" || bad "README text"
[ "$(grep -c '^board\.sh x2 e[0-9]* rc=' "$d/README.md")" = "$(grep -c '^board\.sh x2 e[0-9]* rc=' "$d/verdicts.txt")" ] && ok "README repeats every verdict line once" || bad "README verdict lines"
grep -q 'e00-p1' "$d/README.md" && bad "page line kept" || ok "page lines left out"
grep -q 'color_clear.complex_rgb	Fail' "$d/cases.tsv" && ok "cases.tsv names the failing case" || bad "cases.tsv"
python3 -I "$slices" check "$d" >/dev/null && ok "slices.py check after one session" || bad "check after one session"

# a second session extends the directory
if run --commit "$C" "$t/rec/b" >"$t/out" 2>&1; then ok "second session extends"; else bad "extend: $(cat "$t/out")"; fi
[ "$(dirs | wc -l)" = 1 ] && ok "still one directory" || bad "directories: $(dirs)"
n=$(grep -c '^board\.sh x2 e[0-9]* rc=' "$d/verdicts.txt")
[ "$n" = 5 ] && [ "$(cut -f1 "$d/results.tsv" | grep -c '^[0-9]')" = 5 ] && ok "entries merged, each once" || bad "merge: $n verdict lines"
python3 -I "$slices" check "$d" >/dev/null && ok "slices.py check after the extension" || bad "check after extension"
python3 -I "$slices" state --log "$t/log" --board x2 --set es2 2>&1 | grep -q "$S8" && ok "slices.py state names the sha8" || bad "state names no sha8"
cp -r "$d" "$t/before"

# refusals leave the directory as it is
refuse() {  # refuse <label> <expected text> args...
	local label=$1 want=$2
	shift 2
	if run "$@" >"$t/out" 2>&1; then bad "$label: accepted"
	elif grep -q "$want" "$t/out"; then ok "$label refused"
	else bad "$label: refused for another reason: $(cat "$t/out")"; fi
}
refuse "wrong commit" "campaign commit" --commit "$C" "$t/rec/wrong"
refuse "record without a commit" "names no commit" --commit "$C" "$t/rec/nometa"
refuse "duplicate entry (in the directory)" "an entry once" --commit "$C" "$t/rec/dup"
refuse "same record twice" "already in the slice" --commit "$C" "$t/rec/b"
refuse "planted address" "c8" --commit "$C" "$t/rec/bad"
refuse "planted tty path" "c8" --commit "$C" "$t/rec/tty"
rec x "$C" 10
rec y "$C" 10
refuse "duplicate entry (two sessions)" "an entry once" --commit "$C" "$t/rec/x" "$t/rec/y"
diff -r "$t/before" "$d" >/dev/null && ok "a refusal writes nothing" || bad "a refusal changed the directory"

[ "$fail" = 0 ] && echo "x2-es2-slice-selftest: all ok"
exit "$fail"
