#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-times-selftest.sh (the per-entry run-time estimator on a synthetic slice)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-times-selftest.sh
#
# Self-test of imx8mp-gles3-times.py: a synthetic slice, and the Pi 4 log (no matching entries): its README,
# frozen in tools/cts/testdata/imx8mp-gles3-times/ (the tool reads only a slice's README and eNN.meta.txt). The
# table and the mustpass list are the frozen copies under tools/cts/testdata/imx8mp-gles3-e2e/tools/cts/.
# Needs TMPDIR (the scratch directory is made under it, never under /tmp).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
t=$here/imx8mp-gles3-times.py
w=$(mktemp -d "${TMPDIR:?set TMPDIR to a scratch directory}/times-selftest.XXXXXX")
trap 'rm -rf "$w"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
FROZEN=$here/testdata/imx8mp-gles3-e2e/tools/cts
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" > "$w/gles3-mustpass.txt"
tt() { python3 -I "$t" --table "$FROZEN/imx8mp-gles3-tree.txt" --mustpass "$w/gles3-mustpass.txt" "$@"; }

s=$w/2026-11-imx8mp-gles3-test-rows01-03
mkdir "$s"
cat > "$s/README.md" <<'EOT'
board.sh imx8mp e00 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=absent record=1,2,3,4 back_after=51s uptime=25s
board.sh imx8mp e00-p1 rc=0 verdict=done boot=uboot-mmc row result=record:DEQP_FAILS resets=absent back_after=40s uptime=20s
board.sh imx8mp e01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=absent record=1,2,3,4 back_after=66s
board.sh imx8mp e02 rc=5 verdict=lost boot=uboot-mmc row boot_verdict=none result=none resets=absent
EOT

tt "$s" > "$w/out.txt" 2> "$w/err.txt" || fail "text run"
[ ! -s "$w/err.txt" ] || fail "warnings: $(cat "$w/err.txt")"
grep -q '^e00 .* 26 ' "$w/out.txt" || fail "e00 is back_after - uptime = 26"
grep -q '^e01 .* 66 ' "$w/out.txt" || fail "e01 without uptime is back_after = 66"
grep -q '^e02 .* none ' "$w/out.txt" || fail "e02 has no time"
if grep -q 'e00-' "$w/out.txt"; then fail "page boot listed"; fi
grep -q 'total  2 of 3 entries timed: measured 92 s' "$w/out.txt" || fail "slice total"

tt --tsv "$s" > "$w/out.tsv" || fail "tsv run"
head -1 "$w/out.tsv" | grep -q '^slice	entry	measured_s	estimate_s	ratio$' || fail "tsv header"
[ "$(wc -l < "$w/out.tsv")" -eq 5 ] || fail "tsv rows"
awk -F'\t' 'NF != 5 { exit 1 }' "$w/out.tsv" || fail "tsv columns"
awk -F'\t' '$2 == "e00" && $3 == 26 && $4 + 0 > 0 && $5 + 0 > 0 { ok = 1 } END { exit !ok }' "$w/out.tsv" || fail "e00 estimate and ratio"
awk -F'\t' '$2 == "e02" && $3 == "none" && $5 == "-" { ok = 1 } END { exit !ok }' "$w/out.tsv" || fail "e02 none row"

# Armadillo-X2 slice: board.sh x2 lines (back_after only, the Linux-back time after the kexec; an uptime on an x2
# line is not subtracted), a page line, an entry without a time; the board and the time used are named
x=$w/2026-11-imx8mp-gles3-x2-0123abcd-rows01-03
mkdir "$x"
cat > "$x/README.md" <<'EOT'
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0800,000002bb,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e00-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent back_after=37s (kexec-dev)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent back_after=300s uptime=250s (kexec-dev)
board.sh x2 e02 rc=5 verdict=lost boot=kexec-dev DEV boot_verdict=none result=none resets=absent
EOT
tt "$x" > "$w/x.txt" 2> "$w/xerr.txt" || fail "x2 text run"
[ ! -s "$w/xerr.txt" ] || fail "x2 warnings: $(cat "$w/xerr.txt")"
grep -q '^# .*Armadillo-X2.*back_after.*after the kexec.*not U-Boot' "$w/x.txt" || fail "x2 board and time not named"
grep -q '^e00 .* 41 ' "$w/x.txt" || fail "x2 e00 is back_after = 41"
grep -q '^e01 .* 300 ' "$w/x.txt" || fail "x2 e01: uptime not subtracted"
grep -q '^e02 .* none ' "$w/x.txt" || fail "x2 e02 has no time"
if grep -q 'e00-' "$w/x.txt"; then fail "x2 page boot listed"; fi
grep -q 'total  2 of 3 entries timed: measured 341 s' "$w/x.txt" || fail "x2 slice total"
tt --tsv "$x" > "$w/x.tsv" || fail "x2 tsv run"
grep -q '^# .*Armadillo-X2' "$w/x.tsv" || fail "x2 tsv board comment"
grep -v '^#' "$w/x.tsv" | awk -F'\t' 'NF != 5 { exit 1 }' || fail "x2 tsv columns"
awk -F'\t' '$2 == "e00" && $3 == 41 { ok = 1 } END { exit !ok }' "$w/x.tsv" || fail "x2 tsv e00"
# the Verdin output names no board
if grep -q 'Armadillo' "$w/out.txt" "$w/out.tsv"; then fail "Verdin output names the X2"; fi
# a Verdin and an X2 slice together: each slice has its own rule
tt --tsv "$s" "$x" > "$w/both.tsv" || fail "both run"
awk -F'\t' '$1 ~ /test-rows01/ && $2 == "e00" && $3 == 26 { a = 1 } $1 ~ /x2-/ && $2 == "e01" && $3 == 300 { b = 1 } END { exit !(a && b) }' "$w/both.tsv" || fail "both: Verdin 26 and X2 300"

# the Pi 4 log has no board.sh imx8mp lines: no entries, a zero total, exit 0
tt --tsv "$here/testdata/imx8mp-gles3-times/2026-10-31-pi4-gles3-a" > "$w/pi4.tsv" || fail "pi4 run"
[ "$(wc -l < "$w/pi4.tsv")" -eq 2 ] || fail "pi4: header and total only"
grep -q '	TOTAL	0	0.0	-$' "$w/pi4.tsv" || fail "pi4 total"
tt "$w/nonexistent" > /dev/null || fail "missing dir"
# a refused X2 jump is skipped with a note; a ping-less return is timed from its meta.txt fields
r=$w/2026-11-imx8mp-gles3-x2-0123abcd-rows04-06
mkdir "$r"
cat > "$r/README.md" <<'EOT'
board.sh x2 e04 rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none resets=absent record=absent back_after=?s
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=1,2 back_after=?s
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=1,2 back_after=?s
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=1,2 back_after=?s
EOT
printf 'jump=refused\nrefused_rc=3\nrefused=loader refused\n' > "$r/e04.meta.txt"
printf 't_reboot=100\njump=ok\nlost=12\nback=1\nt_back=190\ntimeline=jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back 88s, route --crash\n' > "$r/e05.meta.txt"
printf 't_reboot=100\njump=ok\nlost=12\nback=1\nt_back=190\n' > "$r/e06.meta.txt"
printf 't_reboot=100\njump=ok\nlost=12\nback=1\ntimeline=jump 0s, ping n/a (x), ssh back ?s, route --crash\n' > "$r/e07.meta.txt"
tt "$r" > "$w/r.txt" 2> "$w/rerr.txt" || fail "refused/ping-less run"
[ ! -s "$w/rerr.txt" ] || fail "refused/ping-less warnings: $(cat "$w/rerr.txt")"
grep -q '^# e04 refused .*skipped' "$w/r.txt" || fail "refused note"
if grep -q '^e04 ' "$w/r.txt"; then fail "refused row listed"; fi
grep -q '^e05 .* 88 ' "$w/r.txt" || fail "ping n/a: ssh back 88"
grep -q '^e06 .* 90 ' "$w/r.txt" || fail "ping n/a: t_back - t_reboot 90"
grep -q '^e07 .* 12 ' "$w/r.txt" || fail "ping n/a: lost 12"
grep -q 'total  3 of 3 entries timed: measured 190 s' "$w/r.txt" || fail "refused/ping-less total"
tt --tsv "$r" > "$w/r.tsv" || fail "refused tsv"
grep -q '^# .*e04 refused' "$w/r.tsv" || fail "refused tsv note"

# without --table: each slice is estimated with the table of the commit it names, from the repository the script is
# in. Entry 0 is 10 cases at commit A, 2 at commit B, 1 in the working tree (0.3 s a case: 3.0, 0.6, 0.3 s)
unset GIT_DIR GIT_WORK_TREE
repo=$w/repo
cts=$repo/tools/cts
mkdir -p "$cts"
cp "$t" "$here/imx8mp-gles3-sessions.py" "$here/imx8mp-gles3-merge.py" "$cts/"
p=dEQP-GLES3.functional.shaders.t
i=0; while [ $i -lt 10 ]; do echo "$p.c$i"; i=$((i + 1)); done > "$w/must10.txt"
g() { git -C "$repo" -c user.name=t -c user.email=t@t.invalid -c commit.gpgsign=false "$@"; }
table() { printf '%s\n' "$1" > "$cts/imx8mp-gles3-tree.txt"; }
commit() { table "$1"; g add -A; g commit -q -m "$1"; g rev-parse HEAD; }
g init -q
ca=$(commit "$p.*")
cb=$(commit "$p.c0,$p.c1")
table "$p.c0"
named() { # DIR COMMIT
    mkdir "$w/$1"
    printf '# slice\n\ncommit %s\n\nboard.sh x2 e00 rc=0 verdict=done resets=0 back_after=30s\n' "$2" > "$w/$1/README.md"
}
named at-a "$ca"
named at-b "$cb"
gone=cccccccccccccccccccccccccccccccccccccccc
named at-gone "$gone"
rt() { python3 -I "$cts/imx8mp-gles3-times.py" --tsv --mustpass "$w/must10.txt" "$@" > "$w/c.tsv" 2> "$w/cerr.txt"; }
est() { awk -F'\t' -v s="$1" '$1 == s && $2 == "e00" { print $4 }' "$w/c.tsv"; }
rt "$w/at-a" "$w/at-b" || fail "commit-table run"
[ "$(est at-a)" = 3.0 ] || fail "slice of commit A: estimate from A's table, got $(est at-a)"
[ "$(est at-b)" = 0.6 ] || fail "slice of commit B: estimate from B's table, got $(est at-b)"
for c in "$ca" "$cb"; do
    grep -q "^table: .* of commit $(printf %.8s "$c"), 1 entries" "$w/cerr.txt" || fail "table line of $c"
done
if grep -q '^table:' "$w/c.tsv"; then fail "table line on stdout"; fi
rt --table "$cts/imx8mp-gles3-tree.txt" "$w/at-a" "$w/at-b" || fail "--table run"
[ "$(est at-a) $(est at-b)" = "0.3 0.3" ] || fail "--table wins over the commit's table"
[ ! -s "$w/cerr.txt" ] || fail "--table prints no table line: $(cat "$w/cerr.txt")"
rt "$w/at-gone" || fail "unavailable commit run"
[ "$(est at-gone)" = 0.3 ] || fail "unavailable commit: the working tree's table"
grep -q "^table: the working tree's .*commit cccccccc .*not available" "$w/cerr.txt" || fail "unavailable commit not said"
echo "imx8mp-gles3-times-selftest: ok"
