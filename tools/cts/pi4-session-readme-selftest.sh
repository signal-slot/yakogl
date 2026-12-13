#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pi4-session-readme-selftest.sh
#
# gate-row: row: tools   pi4-session-readme-selftest.sh (a Pi 4 GLES3 session README, and its records as a slice)
# gate-row: run: no_board_env bash tools/cts/pi4-session-readme-selftest.sh
# gate-row: reads: tools/cts/*.py tools/cts/gles3-mustpass.txt tools/cts/pi4-gles3-tree.txt
# gate-row:   tools/cts/testdata/pi4-session-readme/** tools/redact-diff-scan.py
#
# Hermetic check of tools/cts/pi4-session-readme.py on the synthetic two-round
# session of testdata/pi4-session-readme/: S1 (round 1, stopped at a refused
# case), S1a (round 2, the one-case image of that case), S1b and S1c (round 2,
# the rest of S1). Rows are the labels' places in the re-split tree, the
# verdict of a stopped image is named, the counts of each image add up to its
# group rows. A tally of a label that is not in the tree, and group rows that
# do not add up, are refused.
set -u
unset LANGUAGE LC_ALL
export LANG=C
HERE=$(cd "$(dirname "$0")" && pwd)
D=$HERE/testdata/pi4-session-readme
PY=$HERE/pi4-session-readme.py
SHA=0123456789abcdef0123456789abcdef01234567
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

T=$(mktemp -d "${TMPDIR:-/tmp}/pi4-session-readme-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
S=$T/2026-11-pi4-gles3-01234567-aborts2
mkdir "$S"
cp "$D"/session/*.tally.txt "$S/"

out=$(python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --times "$D/times.tsv" -o - "$S" 2>&1)
rc=$?
[ $rc -eq 0 ] && ok "README written" || bad "rc=$rc: $out"
has() { grep -qF -- "$1" <<<"$out" && ok "$2" || bad "$2 (missing: $1)"; }
has "commit: $SHA" "commit line"
has "rows 2-5 of" "row range of the re-split tree"
has "(4 images: S1 S1a S1b S1c)" "images in tree order, A1 and Z9 (no tally) left out"
has "| 2 | S1 | 3 | 0 | 0 | 1 | - | - | - | STOPPED after 4 cases (dEQP ended the session early) |" "round-1 label row"
has "| 3 | S1a | 0 | 0 | 0 | 1 | 0.8 s | 0 | 0 | STOPPED after 1 cases (dEQP ended the session early) |" "one-case aborted image"
has "| 4 | S1b | 5 | 0 | 0 | 0 | 3.0 s | 0 | 0 | DONE, all passed |" "finished image, own verdict"
has "| 5 | S1c | 4 | 0 | 2 | 0 | - | - | - | complete |" "finished image without own verdict line"
grep -q 'incomplete (no complete' <<<"$out" && bad "a stopped image is not 'incomplete'" || ok "no stopped image called incomplete"

# S1 and its re-split parts: 4 + 1 + 5 + 6 results in the table rows
sum=$(printf '%s\n' "$out" | awk -F'|' '/^\| [0-9]+ \|/ { t += $4 + $5 + $6 + $7 } END { print t }')
[ "$sum" = 16 ] && ok "counts of the four images add up to 16 cases" || bad "sum $sum, want 16"

# an unknown label is refused
cp "$S/S1b.tally.txt" "$S/Q7.tally.txt"
python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" -o - "$S" >"$T/o" 2>&1 \
    && bad "a tally of a label not in the tree is refused" \
    || { grep -q 'not in the tree: Q7' "$T/o" && ok "unknown label refused by name" || bad "refusal text"; }
rm -f "$S/Q7.tally.txt"

# group rows that do not add up are refused
sed 's/^TOTAL .*/TOTAL 9 0 0 0/' "$D/session/S1b.tally.txt" > "$S/S1b.tally.txt"
python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" -o - "$S" >"$T/o" 2>&1 \
    && bad "group rows that do not add up are refused" \
    || { grep -q 'do not add up' "$T/o" && ok "inconsistent tally refused" || bad "refusal text"; }

# --causes: the section; an unknown label refused; no --causes = old bytes
cp "$D"/session/*.tally.txt "$S/"
cout=$(python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --times "$D/times.tsv" --causes "$D/causes.tsv" -o - "$S" 2>&1)
chas() { grep -qxF -- "$1" <<<"$cout" && ok "$2" || bad "$2 (missing: $1)"; }
chas '## Refusing cases' "causes: section written"
chas '| image | case | cause | issue |' "causes: table header"
chas '| S1 | dEQP-GLES3.x.y | target larger than tile memory \| 2048 | #12 |' "causes: row, pipe escaped"
chas '| S1a | dEQP-GLES3.x.z | ETC2 cube not sampled | draft: V3D: ETC2 cube |' "causes: drafted title"
chas '| S1c | dEQP-GLES3.q | job builder refused the draw | - |' "causes: no issue is '-'"
head -n "$(wc -l < "$D/golden-no-causes.md")" <<<"$cout" | cmp -s - "$D/golden-no-causes.md" \
    && ok "causes: text above the section is the output without --causes" || bad "causes: prefix differs"
python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --times "$D/times.tsv" -o - "$S" 2>&1 \
    | cmp -s - "$D/golden-no-causes.md" && ok "no --causes: output byte for byte as before" \
    || bad "no --causes: output differs from golden-no-causes.md"
printf 'Q7\tc\tcause\t-\n' > "$T/bad.tsv"
python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --causes "$T/bad.tsv" -o - "$S" >"$T/o" 2>&1 \
    && bad "causes: unknown label refused" \
    || { grep -q 'label not in the tree: Q7' "$T/o" && ok "causes: unknown label refused by name" || bad "causes: refusal text"; }
printf 'S1\tc\tcause\n' > "$T/bad.tsv"
python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --causes "$T/bad.tsv" -o - "$S" >"$T/o" 2>&1 \
    && bad "causes: short line refused" || ok "causes: short line refused"

# reTerminal (CM4): a reterminal-named dir says so; a Pi 4 dir stays as before
RS=$T/2026-12-reterminal-pi4-gles3-01234567-aborts2
mkdir "$RS"; cp "$D"/session/*.tally.txt "$RS/"
rout=$(python3 -I "$PY" --commit "$SHA" --tree "$D/tree.txt" --times "$D/times.tsv" -o - "$RS" 2>&1)
RL='Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.'
grep -qxF -- "$RL" <<<"$rout" && ok "reterminal dir: README names the reTerminal (CM4)" || bad "reterminal dir: line missing"
grep -q 'reTerminal' <<<"$out" && bad "pi4 dir: no reTerminal text" || ok "pi4 dir: no reTerminal text"
printf '%s\n' "$rout" | grep -vxF -- "$RL" | sed 's/2026-12-reterminal-/2026-11-/' | diff -q - <(printf '%s\n' "$out") >/dev/null \
    && ok "reterminal README is the Pi 4 one plus the line (and the dir name)" || bad "reterminal README differs beyond the line and dir name"
bout=$(python3 -I "$PY" --board reterminal --commit "$SHA" --tree "$D/tree.txt" -o - "$S" 2>&1)
grep -qxF -- "$RL" <<<"$bout" && ok "--board reterminal on a Pi 4 named dir" || bad "--board reterminal"
python3 -I "$PY" --self-test >/dev/null 2>&1 && ok "python --self-test" || bad "python --self-test"

# --slice: a records directory of synthetic consoles becomes a slice
# <date>-pi4-gles3-<sha8>-<session>/ that slices.py check accepts. Private
# details below are fakes assembled at run time, so this file holds none.
con() { # con <build id> <case>: a one-case dEQP console
    printf '10:00:01 v3d_deqp: build %s\n' "$1"
    printf "10:00:02 Test case '%s'..\n10:00:02 deqp: Pass %s\n  Pass (Pass)\n" "$2" "$2"
    printf '10:00:04 deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1'
    printf ' | deqp: summary: 1 cases begun, 1 with a result, 0 without\n'
    printf '10:00:04 v3d_deqp: build %s DONE: 1 cases, P 1 F 0 R 0 N 0 other 0\n' "$1"
}
un=ykfakelogin                       # a login name (rule g, given by BOARD_USER)
tt=tty; uart="/dev/${tt}USB3"        # a UART path
ip=$(printf '%d.%d.%d.%d' 10 1 2 3)  # a private address
SR=$T/rec
mkdir "$SR"
con 01234567 dEQP-GLES3.functional.a.one > "$SR/S1c.console.txt"
printf 'console %s on %s, board %s, logged in as %s\n' "$uart" "$ip" "$un@$ip" "$un" >> "$SR/S1c.console.txt"
con 01234567 dEQP-GLES3.functional.a.two > "$SR/S1b.console.txt"
printf 'TOTAL 1 0 0 0\nby %s\n' "$un" > "$SR/S1b.tally.txt"
printf 'cycle S1b by %s\ncycle S1c\n' "$un" > "$SR/cycles.txt"
LOG=$T/log
mkdir "$LOG"
sl() { BOARD_USER=$un python3 -I "$PY" --slice --commit "$SHA" --date 2026-12-08 \
    --tree "$D/tree.txt" --out "$LOG" "$@"; }
sl --session fixed-a --labels S1c,S1b "$SR" >"$T/o" 2>&1 && ok "slice written" || bad "slice: $(cat "$T/o")"
SD=$LOG/2026-12-08-pi4-gles3-01234567-fixed-a
[ "$(cat "$T/o")" = "$SD" ] && ok "slice directory is <date>-pi4-gles3-<sha8>-<session>" || bad "slice directory: $(cat "$T/o")"
python3 -I "$HERE/slices.py" check "$SD" >"$T/o" 2>&1 && ok "slices.py check accepts it" || bad "check: $(cat "$T/o")"
for k in board=pi4 set=gles3 "commit=$SHA" date=2026-12-08 result=cases listed=all \
         'scope=fixed-a: images S1b S1c of tools/cts/pi4-gles3-tree.txt'; do
    grep -qxF -- "$k" "$SD/slice.txt" || bad "slice.txt lacks $k"
done
[ "$(sed -n 1p "$SD/slice.txt")" = '# SPDX-License-Identifier: Apache-2.0' ] \
    && grep -q '^# 2026-12-08-pi4-gles3-01234567-fixed-a: ' "$SD/slice.txt" \
    && ok "slice.txt: SPDX lines, title, keys, scope in tree order" || bad "slice.txt head"
grep -q '^replaces=\|^variant=' "$SD/slice.txt" && bad "no replaces/variant unless given" || ok "no replaces/variant unless given"
grep -q "^dEQP-GLES3\.functional\.a\.one	Pass	" "$SD/cases.tsv" \
    && grep -q "^dEQP-GLES3\.functional\.a\.two	Pass	" "$SD/cases.tsv" \
    && ok "cases.tsv has the consoles' cases" || bad "cases.tsv: $(cat "$SD/cases.tsv")"
grep -qx "commit: $SHA" "$SD/README.md" && [ -f "$SD/cycles.txt" ] && [ -f "$SD/S1b.tally.txt" ] \
    && ok "README commit line, cycles.txt and the tally kept" || bad "README, cycles.txt or tally"
if grep -rqF -e "$uart" -e "$ip" -e "$un" "$SD"; then bad "every file redacted"; else ok "every file redacted (tty, address, login name)"; fi
for f in S1c.console.txt S1b.tally.txt cycles.txt; do
    grep -q '<user>' "$SD/$f" || bad "$f: login name not <user>"
done
grep -q 'logged in as <user>$' "$SD/S1c.console.txt" && ok "BOARD_USER's name becomes <user>" || bad "BOARD_USER name"
sl --session fixed-a --labels S1b "$SR" >"$T/o" 2>&1 \
    && bad "an existing slice is refused" \
    || { grep -q 'never overwritten' "$T/o" && ok "an existing slice is refused" || bad "existing slice: $(cat "$T/o")"; }
python3 -I "$PY" --slice --user "$un" --commit "$SHA" --date 2026-12-08 --tree "$D/tree.txt" \
    --out "$LOG" --session by-flag --labels S1c "$SR" >"$T/o" 2>&1 \
    && grep -q 'logged in as <user>$' "$LOG/2026-12-08-pi4-gles3-01234567-by-flag/S1c.console.txt" \
    && ok "--user's name becomes <user>" || bad "--user: $(cat "$T/o")"
sl --session opt --variant knob-x --replaces 2026-12-07-pi4-gles3-01234567-fixed-a --labels S1b "$SR" >"$T/o" 2>&1 \
    && grep -qx 'variant=knob-x' "$LOG/2026-12-08-pi4-gles3-01234567-opt/slice.txt" \
    && grep -qx 'replaces=2026-12-07-pi4-gles3-01234567-fixed-a' "$LOG/2026-12-08-pi4-gles3-01234567-opt/slice.txt" \
    && ok "--variant and --replaces become slice.txt keys" || bad "variant/replaces: $(cat "$T/o")"

# refusals leave nothing behind
refused() { # refused <what> <text> <args...>
    local what=$1 text=$2; shift 2
    if sl "$@" >"$T/o" 2>&1; then bad "$what is refused"
    elif ! grep -qF -- "$text" "$T/o"; then bad "$what: refusal text: $(cat "$T/o")"
    elif [ -e "$LOG/2026-12-08-pi4-gles3-01234567-other" ]; then bad "$what: a slice was left"
    else ok "$what is refused, nothing left"; fi
}
cp "$SR/S1b.console.txt" "$T/S1b.keep"
con 89abcdef dEQP-GLES3.functional.a.two > "$SR/S1b.console.txt"
refused "a console of another commit" "not the commit 01234567" --session other --labels S1b,S1c "$SR"
printf 'deqp: Pass dEQP-GLES3.functional.a.two\n' > "$SR/S1b.console.txt"
refused "a console without a build line" "names no build" --session other --labels S1b "$SR"
cp "$T/S1b.keep" "$SR/S1b.console.txt"
refused "a label not in the tree" "not in the tree: Q7" --session other --labels S1b,Q7 "$SR"
refused "a label given twice" "given twice: S1b" --session other --labels S1b,S1b "$SR"
refused "a label without a console" "no S1a.console.txt" --session other --labels S1a "$SR"
refused "a session word with a slash" "--session" --session ../x --labels S1b "$SR"
# what console-redact.py does not rewrite is caught by check-redaction.py
printf 'Seri%s : 10000000%s\n' al 4b1d2c3e >> "$SR/S1b.console.txt"
refused "a slice check-redaction.py rejects" "check-redaction.py --files found" --session other --labels S1b "$SR"

grep -Eq '/home/|/Users/|/dev/tty|\.ts\.net|([0-9]{1,3}\.){3}[0-9]{1,3}' <<<"$out" \
    && bad "README names a private detail" || ok "README names no home path, address or tty"

echo "pi4-session-readme selftest: $fail failed"
[ $fail -eq 0 ]
