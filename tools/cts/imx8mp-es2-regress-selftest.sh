#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-es2-regress-selftest.sh - selftest of imx8mp-es2-regress.py: the real baseline against itself (exit 0),
# synthetic READMEs built from the baseline's counts (same, split over two files, better, WORSE by a failure,
# by a missing pass, by a reset, missing entry, page lines ignored, the board named from an x2 line with no
# record) and record words the tool must refuse (exit 2: w2 halves swapped, wrong kind, counts above begun or the
# case total, too few words), and named NotSupported cases (listed accepted, unlisted or a larger drop WORSE,
# no case names judged on counts). Files go under $TMPDIR (never /tmp).
#
#   TMPDIR=<dir> sh tools/cts/imx8mp-es2-regress-selftest.sh
set -u
# grep_text <text> <grep argument>...: grep over <text>, given to grep as a
# here-document. Through a pipe (printf ... | grep -q), a grep that stops at
# its first match leaves printf writing to a closed pipe: "write error:
# Broken pipe" on stderr, or a false status under pipefail. POSIX sh has no
# here-string.
grep_text() {
  _grep_text=$1
  shift
  grep "$@" <<GREP_TEXT_EOF
$_grep_text
GREP_TEXT_EOF
}
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TMPDIR:?set TMPDIR to a directory (synthetic files are never written to /tmp)}"
[ -d "$TMPDIR" ] || { echo "TMPDIR is not a directory" >&2; exit 2; }
case $(cd "$TMPDIR" && pwd -P) in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "TMPDIR must not be under /tmp" >&2; exit 2 ;; esac
T=$(mktemp -d "$TMPDIR/es2-regress.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
TOOL="$HERE/imx8mp-es2-regress.py"
BASE="$HERE/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv"
fails=0

# gen OUT FIRST LAST [MODE]: verdict lines of the baseline's entries FIRST..LAST (MODE: ok, fail3 = three more failures
# in entry 3, pass3 = one pass fewer in entry 3, reset3 = resets=1 in entry 3, better14 = entry 14 passes all, worse14 = entry 14
# one pass fewer and one other more; encodings
# the tool must refuse: swap14 = entry 14's w2 halves swapped, swap22 = entry 22's, kind3 = entry 3's w0 of kind 12,
# name3 = entry 3's result=record:APP, over3 = entry 3's begun one below its counts, total3 = entry 3's begun above its
# case total, short3 = entry 3's record of two words; stale3 = entry 3 not clean with a PROGRESS record, read as WORSE)
gen() {
    BOARDN=${BOARDN:-imx8mp} python3 -I - "$BASE" "$1" "$2" "$3" "${4:-ok}" <<'PY'
import sys, os
BN = os.environ['BOARDN']
base, out, a, b, mode = sys.argv[1:]
lines = []
for ln in open(base):
    if ln.startswith("#"):
        continue
    f = ln.split("\t")
    i = int(f[0])
    if not int(a) <= i <= int(b):
        continue
    begun, p, fl, ns, ot = (int(x) for x in f[2:7])
    resets, rc, verdict, kname, w0 = "absent", 0, "done", "DEQP", 0x594b08cc
    if i == 3 and mode == "fail3":
        p, fl = p - 3, fl + 3
    if i == 3 and mode == "pass3":
        p, begun = p - 1, begun
    if i == 3 and mode == "reset3":
        resets = "1"
    if i == 14 and mode == "better14":
        p, ns, ot = p + 14, 0, 0
    if i == 14 and mode == "worse14":
        p, ot = p - 1, ot + 1
    w1 = (fl << 16) | p
    w2 = (ot << 16) | ns
    if (i, mode) in ((14, "swap14"), (22, "swap22")):
        w2 = (ns << 16) | ot
    if i == 3 and mode == "kind3":
        w0 = 0x594b0ccc
    if i == 3 and mode == "name3":
        kname = "APP"
    if i == 3 and mode == "over3":
        begun -= 1
    if i == 3 and mode == "total3":
        begun += 1
    w3 = 0xffff0000 | begun
    rec = "%08x,%08x,%08x,%08x" % (w0, w1, w2, w3)
    if i == 3 and mode == "short3":
        rec = "%08x,%08x" % (w0, w1)
    if i == 3 and mode == "stale3":
        rc, verdict, kname, rec = 4, "no_record", "PROGRESS", "594b0500,00000301,00004e20,00000002"
    lines.append("board.sh %s e%02d rc=%d verdict=%s boot=uboot-mmc row boot_verdict=cycled "
                 "result=record:%s resets=%s record=%s back_after=60s uptime=20s"
                 % (BN, i, rc, verdict, kname, resets, rec))
    lines.append("board.sh %s e%02d-p0 rc=0 verdict=done record=594b0a00,00000000,00000000,00000000" % (BN, i))
open(out, "w").write("# synthetic\n" + "\n".join(lines) + "\n")
PY
}

# expect NAME EXIT PATTERN ARGS...: run the tool, check the exit status and that the output matches PATTERN
expect() {
    name=$1 want=$2 pat=$3
    shift 3
    out=$(python3 -I "$TOOL" "$@" 2>&1)
    rc=$?
    if [ "$rc" = "$want" ] && grep_text "$out" -q -e "$pat"; then
        echo "ok   $name"
    else
        echo "FAIL $name (exit $rc, want $want, pattern '$pat')"
        printf '%s\n' "$out" | tail -3
        fails=$((fails + 1))
    fi
}

# the real baseline against itself, as a tsv and as a directory holding it as results.tsv
expect real-baseline 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$BASE"
mkdir "$T/dir"
cp "$BASE" "$T/dir/results.tsv"
expect real-baseline-dir 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/dir"

# the baseline's counts as verdict lines
gen "$T/all.md" 0 28
expect same 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/all.md"
out=$(python3 -I "$TOOL" "$T/all.md" | grep -c ' same ')
[ "$out" = 29 ] && echo "ok   same-lines" || { echo "FAIL same-lines ($out)"; fails=$((fails + 1)); }

# two slices as two files (es2a, es2b) and as two directories
gen "$T/a.md" 0 14
gen "$T/b.md" 15 28
expect two-files 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/a.md" "$T/b.md"
mkdir "$T/da" "$T/db"
cp "$T/a.md" "$T/da/README.md"
cp "$T/b.md" "$T/db/README.md"
expect two-dirs 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/da" "$T/db"

# acceptance c3 shapes: the summary is the LAST line, exactly (anchored), for a complete record in a directory's
# README.md (python3 -I tools/cts/imx8mp-es2-regress.py <record dir>), for one entry missing and for one better
mkdir "$T/c3"; cp "$T/all.md" "$T/c3/README.md"
last() { # NAME EXIT LINE ARGS...: the tool's last output line is exactly LINE
    name=$1 want=$2 line=$3
    shift 3
    out=$(python3 -I "$TOOL" "$@" 2>&1)
    rc=$?
    if [ "$rc" = "$want" ] && [ "$(printf '%s\n' "$out" | tail -n 1)" = "$line" ]; then
        echo "ok   $name"
    else
        echo "FAIL $name (exit $rc, want $want, last '$(printf '%s\n' "$out" | tail -n 1)')"
        fails=$((fails + 1))
    fi
}
last c3-exact 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/c3"
grep -v '^board.sh imx8mp e05 ' "$T/all.md" > "$T/one-missing.md"
last c3-one-missing 1 'es2 regress: 28/29 entries, 0 worse, 1 missing' "$T/one-missing.md"
gen "$T/g2.md" 0 28 better14
last c3-better 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/g2.md"

# a synthetic Armadillo-X2 record (board.sh x2 lines, fake data): same verdicts, the board named in the header,
# the last line unchanged; a worse X2 record is WORSE; a Verdin record names the Verdin
BOARDN=x2 gen "$T/x2.md" 0 28
last c3-x2 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/x2.md"
expect x2-names-board 0 '^es2 regress: board Armadillo-X2 (baseline' "$T/x2.md"
BOARDN=x2 gen "$T/x2w.md" 0 28 worse14
expect x2-worse 1 'e14 WORSE passed 98->97 bad 14->15' "$T/x2w.md"
expect verdin-names-board 0 '^es2 regress: board Verdin i.MX8MP (baseline' "$T/all.md"
BOARDN=x2 gen "$T/x2b.md" 15 28
expect mixed-boards 0 'board Armadillo-X2, Verdin i.MX8MP' "$T/a.md" "$T/x2b.md"
# board.sh x2 lines with no record (record=absent, made-up values): the header names the Armadillo-X2 from the
# verdict line itself, never 'board not named by the records'; the entries are missing; a Verdin line the Verdin
printf '%s\n' 'board.sh x2 e00 rc=4 verdict=no_record boot=uboot-mmc row resets=absent record=absent back_after=60s' \
    'board.sh x2 e01 rc=3 verdict=hang boot=uboot-mmc row back_after=90s' > "$T/x2none.md"
expect x2-no-record 1 '^es2 regress: board Armadillo-X2 (baseline' "$T/x2none.md"
last x2-no-record-missing 1 'es2 regress: 0/29 entries, 0 worse, 29 missing' "$T/x2none.md"
out=$(python3 -I "$TOOL" "$T/x2none.md" 2>&1 | grep -c 'not named by the records')
[ "$out" = 0 ] && echo "ok   x2-no-record-not-unnamed" || { echo "FAIL x2-no-record-not-unnamed"; fails=$((fails + 1)); }
mkdir "$T/x2nd"; cp "$T/x2none.md" "$T/x2nd/README.md"
expect x2-no-record-dir 1 '^es2 regress: board Armadillo-X2 (baseline' "$T/x2nd"
sed 's/^board.sh x2 /board.sh imx8mp /' "$T/x2none.md" > "$T/vnone.md"
expect verdin-no-record 1 '^es2 regress: board Verdin i.MX8MP (baseline' "$T/vnone.md"
expect x2-no-record-mixed 1 'board Armadillo-X2, Verdin i.MX8MP' "$T/a.md" "$T/x2none.md"

# one slice only: 14 entries missing
expect missing 1 'es2 regress: 15/29 entries, 0 worse, 14 missing' "$T/a.md"

# worse and better
gen "$T/f.md" 0 28 fail3
expect worse-fail 1 'e03 WORSE' "$T/f.md"
gen "$T/p.md" 0 28 pass3
expect worse-pass 1 'e03 WORSE' "$T/p.md"
gen "$T/r.md" 0 28 reset3
expect worse-reset 1 'e03 WORSE.*not clean' "$T/r.md"
gen "$T/g.md" 0 28 better14
expect better 0 'e14 better' "$T/g.md"
gen "$T/x.md" 0 28 worse14
expect worse-other 1 'e14 WORSE passed 98->97 bad 14->15' "$T/x.md"

# an encoding the tool cannot read stops it (exit 2, the entry and the reason), never better or WORSE: e14 (other 14)
# read with w2 swapped would be 'better', e22 (notsup 9) 'WORSE'
gen "$T/s14.md" 0 28 swap14
expect swapped-w2-e14 2 'e14: record=.*w2 (notsup | other << 16) reads 14,0 where the baseline has 0,14: halves swapped' "$T/s14.md"
gen "$T/s22.md" 0 28 swap22
expect swapped-w2-e22 2 'e22: record=.*halves swapped, unknown record encoding' "$T/s22.md"
gen "$T/k.md" 0 28 kind3
expect bad-kind 2 'e03: record=.*w0 is kind 12, not a DEQP record' "$T/k.md"
gen "$T/n.md" 0 28 name3
expect bad-kind-name 2 'e03: record=.*result=record:APP' "$T/n.md"
gen "$T/o.md" 0 28 over3
expect over-begun 2 'e03: record=.*exceeds cases begun 993' "$T/o.md"
gen "$T/t.md" 0 28 total3
expect over-total 2 "e03: record=.*cases begun 995 exceeds the entry's 994 cases" "$T/t.md"
gen "$T/w.md" 0 28 short3
expect two-words 2 'e03: record=594b08cc,.* neither .absent. nor three or four hex words' "$T/w.md"
# a failed row's stale record (not DEQP) is no tally: the entry is WORSE, not refused
gen "$T/st.md" 0 28 stale3
expect stale-record 1 'e03 WORSE passed 994->0 bad 0->994 (row not clean)' "$T/st.md"

# kind 9 (DEQP_CASES, two bits per case, w0 low byte = cases begun): e00 and e01 as kind-9 records built from the
# baseline's own counts (all pass, so the entries read 'same'); a Fail or a no-result pair is WORSE; a pair past the
# cases begun, or a begun above the entry's cases, is refused
python3 -I - "$BASE" "$T/k9.md" "$T/k9f.md" "$T/k9n.md" "$T/k9x.md" "$T/k9o.md" <<'PY'
import sys
base, ok, fail, nores, extra, over = sys.argv[1:]
rows = {}
for ln in open(base):
    f = ln.split("\t")
    if not ln.startswith("#") and int(f[0]) in (0, 1):
        rows[int(f[0])] = int(f[2])
def rec(n, pairs, begun=None):
    w = [0, 0, 0]
    for i, v in enumerate(pairs):
        w[1 + i // 16] |= v << (2 * (i % 16))
    return "%08x,%08x,%08x" % (0x594b0900 | (n if begun is None else begun), w[1], w[2])
def write(path, mut):
    out = []
    for i in (0, 1):
        n = rows[i]
        pairs = [1] * n
        r = mut(i, n, pairs)
        out.append("board.sh x2 e%02d rc=0 verdict=done boot=kexec-dev DEV result=record:DEQP_CASES resets=absent "
                   "record=%s back_after=30s" % (i, r))
    open(path, "w").write("\n".join(out) + "\n")
write(ok, lambda i, n, p: rec(n, p))
write(fail, lambda i, n, p: rec(n, [2] + p[1:] if i == 0 else p))
write(nores, lambda i, n, p: rec(n, [0] + p[1:] if i == 0 else p))
write(extra, lambda i, n, p: rec(n, p + [1], n) if i == 0 else rec(n, p))
write(over, lambda i, n, p: rec(n, p, n + 1) if i == 0 else rec(n, p))
PY
expect kind9-same 1 'e00 same passed [0-9]*->[0-9]* bad 0->0' "$T/k9.md"
expect kind9-names-board 1 '^es2 regress: board Armadillo-X2 (baseline' "$T/k9.md"
# the kind-9 entries merged with kind-8 rows for the other entries: complete, none worse
gen "$T/rest.md" 2 28
expect kind9-with-kind8 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/k9.md" "$T/rest.md"
gen "$T/k8.md" 0 28
expect kind8-unchanged 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/k8.md"
expect kind9-fail 1 'e00 WORSE' "$T/k9f.md" "$T/rest.md"
expect kind9-noresult 1 'e00 WORSE' "$T/k9n.md" "$T/rest.md"
expect kind9-pair-past-begun 2 'e00: record=.*case [0-9]* has a result but only [0-9]* cases begun' "$T/k9x.md"
expect kind9-begun-over-total 2 "e00: record=.*cases begun [0-9]* exceeds the entry's [0-9]* cases" "$T/k9o.md"
sed 's/result=record:DEQP_CASES/result=record:DEQP/' "$T/k9.md" > "$T/k9name.md"
expect kind9-name-mismatch 2 'e00: record=.*w0 says kind DEQP_CASES, the line says result=record:DEQP' "$T/k9name.md"

# named refusals (a directory's cases.tsv), with names of the real accepted lists. refdir NAME ENTRY DROP CASE...:
# a directory of the baseline's counts where ENTRY has DROP passes fewer (moved to notsup) and a cases.tsv that
# names the CASEs NotSupported
LISTED1=$(grep '^dEQP-GLES2\.functional\.negative_api\.' "$HERE/es2-accepted.txt" | sed 's/[ #].*//' | sed -n 1p)
LISTED2=$(grep '^dEQP-GLES2\.functional\.negative_api\.' "$HERE/es2-accepted.txt" | sed 's/[ #].*//' | sed -n 2p)
VIV=$(grep '^dEQP-GLES2\.functional\.fbo\.' "$HERE/es2-accepted-vivante.txt" | sed 's/[ #].*//' | sed -n 1p)
UNLISTED=dEQP-GLES2.functional.negative_api.selftest.not_listed
refdir() {
    d="$T/$1" e=$2 drop=$3
    shift 3
    mkdir "$d"
    gen "$d/README.md" 0 28
    python3 -I - "$d/README.md" "$e" "$drop" <<'PY'
import re, sys
path, e, drop = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
s, k = re.subn(r"(board\.sh imx8mp e%02d rc=.*record=[0-9a-f]{8},)([0-9a-f]{8}),([0-9a-f]{8})" % e,
               lambda m: "%s%08x,%08x" % (m.group(1), int(m.group(2), 16) - drop, int(m.group(3), 16) + drop),
               open(path).read())
assert k == 1
open(path, "w").write(s)
PY
    printf 'case\tstatus\tvalue\tdetail\n' > "$d/cases.tsv"
    for c in "$@"; do printf '%s\tNotSupported\t-\t\n' "$c" >> "$d/cases.tsv"; done
}
refdir ref-ok 22 2 "$LISTED1" "$LISTED2"
expect refused-listed 0 'e22 same passed [0-9]*->[0-9]* bad 0->0 (2 listed NotSupported)' "$T/ref-ok"
last refused-listed-total 0 'es2 regress: 29/29 entries, 0 worse, 0 missing' "$T/ref-ok"
refdir ref-viv 21 1 "$VIV"
expect refused-vivante-list 0 'e21 same passed [0-9]*->[0-9]* bad 0->0 (1 listed NotSupported)' "$T/ref-viv"
# an unlisted refusal is WORSE, beside a listed one and also when the passes did not drop (a gain elsewhere)
refdir ref-un 22 1 "$LISTED1" "$UNLISTED"
expect refused-unlisted 1 "e22 WORSE .*(1 NotSupported not listed, first $UNLISTED)" "$T/ref-un"
refdir ref-hidden 22 0 "$UNLISTED"
expect refused-unlisted-same-counts 1 'e22 WORSE .*not listed' "$T/ref-hidden"
# a drop larger than the entry's listed refusals is WORSE; another entry's listed name does not count
refdir ref-over 22 2 "$LISTED1"
expect refused-drop-larger 1 'e22 WORSE .*(1 listed NotSupported)' "$T/ref-over"
refdir ref-other 22 1 "$VIV"
expect refused-other-entry 1 'e22 WORSE passed [0-9]*->[0-9]* bad 0->0$' "$T/ref-other"
# no case names (the verdict text alone, or a directory without cases.tsv): judged on counts as before
expect refused-no-names-text 1 'e22 WORSE passed [0-9]*->[0-9]* bad 0->0$' "$T/ref-ok/README.md"
rm "$T/ref-ok/cases.tsv"
expect refused-no-names-dir 1 'e22 WORSE passed [0-9]*->[0-9]* bad 0->0$' "$T/ref-ok"

# bad input
expect no-args 2 'baseline' --help
expect bad-path 2 'es2 regress:' "$T/nonexistent"

[ "$fails" = 0 ] && echo "imx8mp-es2-regress-selftest: all ok" || echo "imx8mp-es2-regress-selftest: $fails failed"
[ "$fails" = 0 ]
