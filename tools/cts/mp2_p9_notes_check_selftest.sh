#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/deqp-uart-tally.py tools/cts/mp2-p9-diff.py tools/cts/mp2-p9-notes-check.py
# gate-reads: tools/cts/testdata/mp2-p9-tree/**
#
#   tools/cts/mp2_p9_notes_check_selftest.sh
#
# Host-only check of tools/cts/mp2-p9-notes-check.py on synthetic notes in a
# temporary directory: a complete set (c1, c2, c3 ok, exit 0) and one set per
# failure (no gl_test diff line in Board verdicts, the diff line outside it,
# missing not 0, a build sha8 that differs between the two notes, a prefix
# sha8 that does not, a Q11 line without a record name, one without a width,
# a Q11 line missing from the pre-study row, no Board verdicts section),
# --only, and the exit codes. A default --docs-p9 run reads frozen excerpts
# of the three notes (tools/cts/testdata/mp2-p9-tree/) and must print the
# summary line; its verdict is not asserted. The default acceptance run
# reads the same frozen tree and must give exit 0 with nothing failed. No
# live note or shard log is read. Nothing here is a real capture.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/mp2-p9-notes-check.py
D=$(mktemp -d "${TMPDIR:-/tmp}/mp2-p9-notes.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
chk() { local l=$1; shift; if "$@"; then ok "$l"; else bad "$l"; fi; }
nogrep() { ! grep -q -- "$2" <<<"$1"; }

# gen_full <dir>: a complete synthetic set (all three criteria ok)
gen_full() {
  local w=$1
  mkdir -p "$w"
  cat >"$w/bringup.md" <<'EOF'
# STM32MP257F-DK bring-up (synthetic note)

## A step section

Some step text.

## Board verdicts

| step | verdict |
| --- | --- |
| 9 `gl_test` set | run 2026-11-25, images built from `d4c3b2a1`, `20261125-1012-gl_test_set-9f8e7d6c`, every shard:

    mp2-gltest-diff: new 0, flaky 0, expected 2, missing 0

### How the first steps were run

Images built at e07d066a for steps 1-4.

## The next section

text
EOF
  cat >"$w/p9.md" <<'EOF'
# STM32MP257F-DK P9 (synthetic note)

## Procedure

The last lines are `mp2-p9-diff: shared S, new N, fixed F, missing M` and
`mp2-gltest-diff: new N, flaky F, expected E, missing M`.

## Result (2026-11-25)

dEQP-GLES2 sweep of all 83 groups, images built from `d4c3b2a1`:

    mp2-p9-diff: shared 19, new 0, fixed 0, missing 0

- Q11: the DK draws 3 px wide at glLineWidth(3.0) (record `20261125-1500-q11_wideline-9f8e7d6c`): option A stands.
EOF
  cat >"$w/prestudy.md" <<'EOF'
# Pre-study (synthetic note)

| Q11 | wide lines on the emulating core | **Answered (2026-11-25, q11-board):** the registers draw width 3 (`20261125-1500-q11_wideline-9f8e7d6c`); report 1 to 4 |
EOF
}

run() {
  local w=$1
  shift
  python3 -I "$TOOL" --docs-p9 --bringup "$w/bringup.md" --p9 "$w/p9.md" \
           --prestudy "$w/prestudy.md" "$@" 2>&1
}

# the complete set: every criterion ok
w=$D/full; gen_full "$w"
out=$(run "$w"); rc=$?
chk "full: exit 0" test $rc -eq 0
chk "full: c1 ok" grep -qx 'c1: ok' <<<"$out"
chk "full: c2 ok" grep -qx 'c2: ok' <<<"$out"
chk "full: c3 ok" grep -qx 'c3: ok' <<<"$out"
chk "full: summary" grep -qx 'mp2-p9-notes-check: 3 ok, 0 missing' <<<"$out"

# no gl_test diff line in the section (the build commit stays)
w=$D/no-diffline; gen_full "$w"
grep -v 'mp2-gltest-diff: new' "$w/bringup.md" >"$w/t" && mv "$w/t" "$w/bringup.md"
out=$(run "$w"); rc=$?
chk "no diff line: exit 1" test $rc -eq 1
chk "no diff line: c1 missing" grep -q '^c1: missing:.*mp2-gltest-diff' <<<"$out"
chk "no diff line: c2 ok" grep -qx 'c2: ok' <<<"$out"
chk "no diff line: summary" grep -qx 'mp2-p9-notes-check: 2 ok, 1 missing' <<<"$out"

# the diff line outside the section (before Board verdicts)
w=$D/line-outside; gen_full "$w"
line=$(grep 'mp2-gltest-diff: new' "$w/bringup.md")
grep -v 'mp2-gltest-diff: new' "$w/bringup.md" >"$w/t" && mv "$w/t" "$w/bringup.md"
{ head -1 "$w/bringup.md"; printf '%s\n' "$line"; tail -n +2 "$w/bringup.md"; } >"$w/t2"
mv "$w/t2" "$w/bringup.md"
out=$(run "$w"); rc=$?
chk "line outside: exit 1" test $rc -eq 1
chk "line outside: c1 missing" grep -q '^c1: missing:.*mp2-gltest-diff' <<<"$out"
chk "line outside: c2 ok" grep -qx 'c2: ok' <<<"$out"

# no Board verdicts section at all
w=$D/no-section; gen_full "$w"
sed -i '/^## Board verdicts/,$d' "$w/bringup.md"
out=$(run "$w"); rc=$?
chk "no section: exit 1" test $rc -eq 1
chk "no section: c1 missing" grep -q "^c1: missing:.*'Board verdicts' section" <<<"$out"
chk "no section: c2 missing too" grep -q "^c2: missing:.*'Board verdicts'" <<<"$out"
chk "no section: c3 ok" grep -qx 'c3: ok' <<<"$out"
chk "no section: summary" grep -qx 'mp2-p9-notes-check: 1 ok, 2 missing' <<<"$out"

# the diff line there but missing not 0
w=$D/missing3; gen_full "$w"
sed -i 's/mp2-p9-diff: shared 19, new 0, fixed 0, missing 0/mp2-p9-diff: shared 19, new 0, fixed 0, missing 3/' "$w/p9.md"
out=$(run "$w"); rc=$?
chk "missing 3: exit 1" test $rc -eq 1
chk "missing 3: c2 message" grep -q '^c2: missing:.*missing 3, not 0' <<<"$out"
chk "missing 3: c1 ok" grep -qx 'c1: ok' <<<"$out"
chk "missing 3: summary" grep -qx 'mp2-p9-notes-check: 2 ok, 1 missing' <<<"$out"

# a different build sha8 in the two notes
w=$D/sha-differs; gen_full "$w"
sed -i 's/built from `d4c3b2a1`/built from `11aa22bb3`/' "$w/p9.md"
out=$(run "$w"); rc=$?
chk "sha differs: exit 1" test $rc -eq 1
chk "sha differs: c1 ok" grep -qx 'c1: ok' <<<"$out"
chk "sha differs: c2 names both" grep -q '^c2: missing:.*11aa22bb3.*d4c3b2a1' <<<"$out"
chk "sha differs: c3 ok" grep -qx 'c3: ok' <<<"$out"

# a 7-digit sha in one note and its 8-digit prefix in the other: the same commit
w=$D/sha-prefix; gen_full "$w"
sed -i 's/`d4c3b2a1`/`d4c3b2a`/' "$w/bringup.md"
out=$(run "$w"); rc=$?
chk "sha prefix: exit 0" test $rc -eq 0
chk "sha prefix: summary" grep -qx 'mp2-p9-notes-check: 3 ok, 0 missing' <<<"$out"

# no build sha8 in the P9 note
w=$D/sha-p9-absent; gen_full "$w"
sed -i 's/images built from `d4c3b2a1`:/the sweep:/' "$w/p9.md"
out=$(run "$w"); rc=$?
chk "sha absent in P9: exit 1" test $rc -eq 1
# (the synthetic paths print as p9.md, prestudy.md, bringup.md)
chk "sha absent in P9: c2 message" grep -q "^c2: missing:.*'built from <sha>' commit in p9.md" <<<"$out"

# a Q11 line with a width but no record name
w=$D/q11-no-record; gen_full "$w"
sed -i 's/^- Q11.*/- Q11: the DK draws 3 px wide at 3.0: keep option A./' "$w/p9.md"
out=$(run "$w"); rc=$?
chk "Q11 no record: exit 1" test $rc -eq 1
chk "Q11 no record: c3 names the P9 note" grep -q '^c3: missing:.*p9.md' <<<"$out"
chk "Q11 no record: c1 ok" grep -qx 'c1: ok' <<<"$out"
chk "Q11 no record: c2 ok" grep -qx 'c2: ok' <<<"$out"

# a Q11 line with a record name but no measured width
w=$D/q11-no-width; gen_full "$w"
sed -i 's/^- Q11.*/- Q11: see the board record `20261125-1500-q11_wideline-9f8e7d6c` for the measurement./' "$w/p9.md"
out=$(run "$w"); rc=$?
chk "Q11 no width: exit 1" test $rc -eq 1
chk "Q11 no width: c3 names the P9 note" grep -q '^c3: missing:.*p9.md' <<<"$out"

# the pre-study Q11 row without a record name
w=$D/q11-prestudy; gen_full "$w"
sed -i 's/^| Q11 .*/| Q11 | wide lines: the registers draw width 3; the range decision is open |/' "$w/prestudy.md"
out=$(run "$w"); rc=$?
chk "Q11 pre-study: exit 1" test $rc -eq 1
chk "Q11 pre-study: c3 names the pre-study" grep -q '^c3: missing:.*prestudy.md' <<<"$out"

# --only
out=$(run "$D/full" --only c2); rc=$?
chk "--only c2: exit 0" test $rc -eq 0
chk "--only c2: its line" grep -qx 'c2: ok' <<<"$out"
chk "--only c2: summary counts one" grep -qx 'mp2-p9-notes-check: 1 ok, 0 missing' <<<"$out"
chk "--only c2: no c1 line" nogrep "$out" '^c1:'
chk "--only c2: no c3 line" nogrep "$out" '^c3:'
out=$(run "$D/no-diffline" --only c1); rc=$?
chk "--only c1 failing: exit 1" test $rc -eq 1
chk "--only c1 failing: summary" grep -qx 'mp2-p9-notes-check: 0 ok, 1 missing' <<<"$out"
run "$D/full" --only c4 >/dev/null; chk "c4 in docs-p9 mode exits 2" test $? -eq 2

# a note that cannot be read
python3 -I "$TOOL" --docs-p9 --bringup "$D/nope.md" >"$D/err.out" 2>&1
chk "missing note exits 2" test $? -eq 2
chk "error line" grep -q '^mp2-p9-notes-check: ' "$D/err.out"

# the default notes: the live tool in a scratch tree whose notes are the
# frozen excerpts of testdata/mp2-p9-tree/; the summary line prints whatever
# they hold (no live note is read here)
R=$D/root
mkdir -p "$R/tools/cts" && cp -r "$HERE/testdata/mp2-p9-tree/." "$R/" &&
  cp "$TOOL" "$HERE/mp2-p9-diff.py" "$HERE/deqp-uart-tally.py" "$R/tools/cts/" || exit 2
python3 -I "$R/tools/cts/mp2-p9-notes-check.py" --docs-p9 >"$D/real.out" 2>&1
tail -1 "$D/real.out" >"$D/real.last"
chk "real notes: summary line" grep -Eqx 'mp2-p9-notes-check: [0-9]+ ok, [0-9]+ missing' "$D/real.last"

# ---- acceptance mode (c2, c3, c4) ----
A=$D/accept; mkdir -p "$A/log/x-mp2-gles2-1/s1"
P=dEQP-GLES2.functional
printf '%s.a\n%s.b\n' $P $P >"$A/must.txt"
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n' >"$A/base.tsv"
: >"$A/acc.txt"
SHARD=$A/log/x-mp2-gles2-1/s1/shard-1.log
printf "deqp: case filter '%s.*'\n13:00:01 deqp: Pass %s.a\n" $P $P >"$SHARD"
# case b has no result: missing 1
DOPT=(--p9-diff-opt=--baseline="$A/base.tsv" --p9-diff-opt=--accepted="$A/acc.txt"
      --p9-diff-opt=--mustpass="$A/must.txt")
LOGS="$A/log/*-mp2-gles2-*/s*/shard-*.log"
SUMLINE='mp2-p9-diff: shared 0, new 0, fixed 0, missing 1'

# gen_acc <dir>: every acceptance criterion ok
gen_acc() {
  local w=$1; mkdir -p "$w"
  cat >"$w/bringup.md" <<'EOF'
## Board verdicts

shard 1 (100 s lifetime): mp2-gltest-diff: new 0, flaky 0, expected 1, missing 0; 41 s of 100 s
EOF
  cat >"$w/p9.md" <<EOF
# P9
shard 1: mp2-gltest-diff: new 0, flaky 0, expected 1, missing 0
took 41 s / 100 s
    $SUMLINE
- $P.b: missing, cause: the shard hit the lifetime
EOF
  cat >"$w/prestudy.md" <<'EOF'
| Q11 | wide lines | **Decided (2026-11-25):** option A; `records/stm32mp257f-dk/20261125-1500-q11_wideline-9f8e7d6c` |
EOF
}
arun() {
  local w=$1; shift
  python3 -I "$TOOL" --bringup "$w/bringup.md" --p9 "$w/p9.md" --prestudy "$w/prestudy.md" \
    --shard-logs "$LOGS" "${DOPT[@]}" "$@" 2>&1
}

w=$D/acc-full; gen_acc "$w"
out=$(arun "$w"); rc=$?
chk "accept full: exit 0" test $rc -eq 0
chk "accept full: c2 ok" grep -qx 'c2: ok' <<<"$out"
chk "accept full: c3 ok" grep -qx 'c3: ok' <<<"$out"
chk "accept full: c4 ok" grep -qx 'c4: ok' <<<"$out"
chk "accept full: summary" grep -qx 'mp2-p9-notes-accept: 3 ok, 0 failed, 0 pending' <<<"$out"
arun "$w" --strict >/dev/null; chk "accept full --strict: exit 0" test $? -eq 0

# c2
w=$D/acc-c2-untimed; gen_acc "$w"
sed -i 's/; 41 s of 100 s//' "$w/bringup.md"
out=$(arun "$w"); rc=$?
chk "c2 no time: exit 1" test $rc -eq 1
chk "c2 no time: failed, names the note" grep -q '^c2: failed: bringup.md: .*without a time' <<<"$out"
w=$D/acc-c2-onenote; gen_acc "$w"
sed -i '/mp2-gltest-diff: new/d' "$w/bringup.md"
out=$(arun "$w")
chk "c2 one note lacks lines: failed" grep -q "^c2: failed: no 'mp2-gltest-diff: new' line in bringup.md" <<<"$out"
w=$D/acc-c2-pending; gen_acc "$w"
sed -i '/mp2-gltest-diff: new/d' "$w/bringup.md" "$w/p9.md"
out=$(arun "$w"); rc=$?
chk "c2 absent: exit 0" test $rc -eq 0
chk "c2 absent: pending" grep -q '^c2: pending' <<<"$out"
out=$(arun "$w" --strict); rc=$?
chk "c2 absent --strict: exit 1" test $rc -eq 1
chk "c2 absent --strict: failed line" grep -q '^c2: failed: pending (--strict)' <<<"$out"

w=$D/acc-c2-untimed-all; gen_acc "$w"
sed -i 's/; 41 s of 100 s//; /took 41/d' "$w/bringup.md" "$w/p9.md"
out=$(arun "$w")
chk "c2 untimed everywhere: pending" grep -q '^c2: pending' <<<"$out"

# c3
w=$D/acc-c3-differs; gen_acc "$w"
sed -i 's/missing 1$/missing 0/' "$w/p9.md"
out=$(arun "$w"); rc=$?
chk "c3 differs: exit 1" test $rc -eq 1
chk "c3 differs: failed, both lines" grep -q '^c3: failed:.*missing 0.*missing 1' <<<"$out"
w=$D/acc-c3-nocause; gen_acc "$w"
sed -i '/cause/d' "$w/p9.md"
out=$(arun "$w")
chk "c3 missing without cause: failed" grep -q "^c3: failed: missing 1.*$P.b" <<<"$out"
w=$D/acc-c3-nolog; gen_acc "$w"
out=$(arun "$w" --shard-logs "$A/none/*.log"); rc=$?
chk "c3 no logs: exit 0" test $rc -eq 0
chk "c3 no logs: pending" grep -q '^c3: pending' <<<"$out"
w=$D/acc-c3-noquote; gen_acc "$w"
sed -i '/mp2-p9-diff: shared/d' "$w/p9.md"
out=$(arun "$w")
chk "c3 no quoted line: pending" grep -q '^c3: pending:.*quoted' <<<"$out"
w=$D/acc-c3-zero; gen_acc "$w"
printf "13:00:02 deqp: Pass %s.b\n" $P >>"$SHARD"
sed -i 's/missing 1$/missing 0/; /cause/d' "$w/p9.md"
out=$(arun "$w")
chk "c3 missing 0 needs no cause: ok" grep -qx 'c3: ok' <<<"$out"
sed -i '$d' "$SHARD"

# c4
w=$D/acc-c4-open; gen_acc "$w"
sed -i 's/\*\*Decided (2026-11-25):\*\* option A; /**Answered:** /' "$w/prestudy.md"
out=$(arun "$w"); rc=$?
chk "c4 not decided: exit 0" test $rc -eq 0
chk "c4 not decided: pending" grep -q '^c4: pending' <<<"$out"
w=$D/acc-c4-nooption; gen_acc "$w"
sed -i 's/option A; //' "$w/prestudy.md"
out=$(arun "$w")
chk "c4 no option: failed" grep -q '^c4: failed:.*neither option A nor B' <<<"$out"
w=$D/acc-c4-norecord; gen_acc "$w"
sed -i 's/`records[^`]*`/the board/' "$w/prestudy.md"
out=$(arun "$w")
chk "c4 no record: failed" grep -q '^c4: failed:.*record' <<<"$out"
w=$D/acc-c4-optionB; gen_acc "$w"
sed -i 's/option A/option B/' "$w/prestudy.md"
out=$(arun "$w")
chk "c4 option B: ok" grep -qx 'c4: ok' <<<"$out"
w=$D/acc-c4-norow; gen_acc "$w"
echo '| Q10 | other |' >"$w/prestudy.md"
out=$(arun "$w")
chk "c4 no row: failed" grep -q "^c4: failed: no '| Q11' row" <<<"$out"

# --only and bad option
w=$D/acc-full
out=$(arun "$w" --only c3)
chk "accept --only c3: one line, summary" grep -qx 'mp2-p9-notes-accept: 1 ok, 0 failed, 0 pending' <<<"$out"
chk "accept --only c3: no c2 line" nogrep "$out" '^c2:'
arun "$w" --only c1 >/dev/null; chk "accept --only c1 exits 2" test $? -eq 2

# the defaults: the live tool in the scratch tree $R (frozen notes, one
# trimmed shard log, the baseline slice and trimmed lists of
# testdata/mp2-p9-tree/), never the live notes or the growing log tree
python3 -I "$R/tools/cts/mp2-p9-notes-check.py" >"$D/acc-real.out" 2>&1; rc=$?
chk "fixture tree: exit 0 (pending is not failed)" test $rc -eq 0
chk "fixture tree: no failed" grep -Eqx 'mp2-p9-notes-accept: [0-9]+ ok, 0 failed, [0-9]+ pending' <(tail -1 "$D/acc-real.out")

echo "mp2_p9_notes_check selftest: $pass ok, $fail failed"
[ "$fail" -eq 0 ]
