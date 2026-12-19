#!/usr/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/probes/rpi_5/rpi5_scanout32/verdicts_selftest.sh
#
# Hermetic self-test of verdicts.sh on synthetic logs written to $TMPDIR
# (removed at the end; nothing is written into the repository):
#
#   pass       a complete log -> 'verdicts: PASS', 'q4: yes', exit 0; the
#              6-bit FRCNT wrap (62 -> 1) counts as advancing
#   notnamed   'u3 named: no' -> FAIL, q4 no, exit 3
#   stall      FRCNT equal before and after one swap -> FAIL naming the swap
#   noalt      the same buffer twice in a row -> FAIL
#   restore    'u3 restore: FAIL' -> FAIL; a PASS whose hash differs from the
#              snapshot -> FAIL
#   word       placement overlapping the firmware span at heade, or running
#              past 4096 -> FAIL
#   refused    'u3 dlist: refused ..' -> FAIL (placement refused), q4
#              unanswered, exit 3, swap/named/restore not required
#   oldsnap    a snapshot without heade= -> incomplete (line missing)
#   hrestore   restore heade differing from the snapshot's -> FAIL
#   few        fewer than the minimum of swaps -> incomplete
#   cut        a log cut after the swaps -> incomplete, stop point named
#   gap        lines skipped between seen ones -> incomplete, gap named
#   redact     IPv4, host:port, IPv6, MAC, device path and tty name in
#              printed lines never reach the output; 0x values do
#   usage      argument count, unreadable file -> exit 2; empty log -> 1
#   hw*        hardware-written words: hwskip=none on both lines and a pass
#              log without hwskip= (older probe) -> PASS as before; a skipped
#              word (4:skip) changing, named hw=skip -> PASS 'except hw words
#              off 4'; EXPECT likewise; an undeclared word changing -> FAIL
#              naming word, entry and offset (also under a probe PASS, and
#              for the END word, entry none); a word claimed hw=skip with an
#              empty set -> FAIL; our slot's read-back with a written-back
#              word -> PASS declared, FAIL undeclared; snapshot and restore
#              sets differing, a PASS not saying which words were left out,
#              a count line with undeclared words no line names -> FAIL
#   lact*      DL.LACT pickup: every complete fixture carries one lact-pickup
#              line per swap and restore-lact lines; pickup yes -> q4 yes
#              and PASS naming it; pickup never (swap 1, the probe stops) or
#              no at swap 3 -> FAIL, q4 no, no restore PASS, the stop named;
#              lines claiming named/PASS although LACT never picked up ->
#              FAIL; an older probe with no lact-pickup line -> q4 not yes;
#              the error name on a dlswap swap<k> line stands for the line;
#              restore-lact FAIL -> restore FAIL named, a restore PASS with a
#              FAIL or no restore-lact line -> FAIL; swap-1-only with its
#              restore's LACT not back -> judged FAIL, q4 no; swap-1-only
#              picked up and back (slot B refused) -> incomplete as before
#   vb*        vblank landing (swap-lact-probe): every complete fixture carries
#              one 'u3 vblank <k>:' line per swap (landed in vblank, swap 4
#              across the FRCNT wrap 63 -> 0) and the library's dlswap
#              vblank/lact-timing records; in vblank -> q4 yes and PASS
#              naming it; a missed frame (two steps, also across the wrap),
#              a pickup timeout (tight=miss), a write outside the vblank, the
#              probe's own landed=no -> FAIL, q4 no naming the swap; a line
#              claiming landed=yes over a missed frame -> FAIL; an older probe
#              without the lines -> q4 not yes; boundary=no and odd YLINE
#              values decide nothing; no vblank found at swap 1 or swap 3
#              (LPTRS not written, the probe stops) -> judged FAIL, q4 no
#              naming the vblank wait, not the pickup
#   stop*      (gap 3) a stop at a swap that failed another way: swap 3's
#              FRCNT did not advance (dlswap swap3 FAIL), or swap 1's own
#              restore left a list word different (dlswap swap1 FAIL
#              restore: ..., or only dlswap restore-words FAIL) -> judged
#              FAIL, q4 no naming the stop, not incomplete
#   dlmap*     placement after the END (selftests-s32b), on rpi5_dlmap's
#              layout (HEADE 672, END at word 928, 257 words, 0xb0b0b0b0 fill,
#              word 0 a bare END): every fixture carries a 'u3 walk:' line;
#              placed at 929 with the 257-word restore skipping offset 4 ->
#              PASS naming the END; placed inside the list (900), on the END
#              word (928), below HEADE (32) or at word 0 -> FAIL naming
#              [0, END] (and word 0); past the walk's mem=, or not where the
#              walk line says -> FAIL; a snapshot short of the END -> FAIL; no
#              walk line -> incomplete; no END (end=none, the old 256-word
#              window) -> 'placement refused', q4 unanswered; placed although
#              no END -> FAIL
# `sh verdicts_selftest.sh` works too: it re-runs itself under bash.
#
# rpi5_scanout32: verdicts_selftest.sh, host only, offline.
# gate-row: row: tools   rpi5_scanout32 verdicts self-test (offline)
# gate-row: run: selftest_row tools/probes/rpi_5/rpi5_scanout32/verdicts_selftest.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u
unset LC_ALL LANGUAGE
export LANG=C
HERE=$(cd "$(dirname "$0")" && pwd)
V=$HERE/verdicts.sh
fail=0 nok=0
ok()  { printf '  ok    %s\n' "$1"; nok=$((nok + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
check() { case "$out" in *"$1"*) ok "$2" ;; *) bad "$2: '$1' not in output" ;; esac; }
nope()  { case "$out" in *"$1"*) bad "$2: '$1' appeared in output" ;; *) ok "$2" ;; esac; }
want_rc() { [ "$rc" -eq "$1" ] && ok "$2: exit $1" || bad "$2: rc=$rc, out: $out"; }

T=$(mktemp -d "${TMPDIR:-/tmp}/verdicts32-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
[ -r "$V" ] || { echo "verdicts_selftest: $V not found" >&2; exit 2; }

bash -n "$V" && ok "verdicts.sh parses (bash -n)" || bad "verdicts.sh: bash -n"
bash -n "$0" && ok "verdicts_selftest.sh parses (bash -n)" || bad "selftest: bash -n"

# ---- fixture logs ----------------------------------------------------------
SNAP='u3 snapshot: list-ptr=0x00000000 heade=672 words=40 hash=0xdeadbeef'
# the walk (selftests-s32b): END at 711, ours right after it
WK='u3 walk: heade=672 end=711 words=40 entries=1 invalid=0 mem=4096 len=20 place=712'
DL='u3 dlist: placed word 712 len 20'  # fw at 672..711, ours at 712
PL='u3 plane: addr=0x3d000000 fmt=XRGB8888 pitch=7680 w=1920 h=1080'
S1='u3 swap 1: buf A list-ptr=0x00000020 frcnt 10 -> 11'
S2='u3 swap 2: buf B list-ptr=0x00000020 frcnt 11 -> 12'
S3='u3 swap 3: buf A list-ptr=0x00000020 frcnt 12 -> 13'
S4='u3 swap 4: buf B list-ptr=0x00000020 frcnt 62 -> 1'
NM='u3 named: yes (channel 0 list pointer 0x20 after swap 1)'
RS='u3 restore: PASS (32 words and pointer byte-equal, hash=0xdeadbeef)'
TM='rpi5_scanout32: PASS (4 swaps, list restored)'
FS='rpi5_scanout32: feeding stopped, reset expected'
# DL.LACT pickup (lact-probe-a): one lact-pickup line per swap, in order,
# and the restores' restore-lact lines (swap 1's own, then the final one)
LPOK='dlswap lact-pickup ok polls=9 frcnt=10..11 want=32 lact=32'
RLOK='dlswap restore-lact ok polls=30 frcnt=14..16 want=672 lact=672'
# vblank landing (swap-lact-probe): one u3 vblank line per swap, and the
# library's records (shown, not judged)
vbl() { # vbl <k> <landed> <why> <w> <p> <invblank> <tight> [boundary] [yline]
    printf 'u3 vblank %s: landed=%s why=%s frcnt %s -> %s steps=%s invblank=%s tight=%s pickup_reads=41000 pickup_us=%s read_us=0.195 boundary=%s since_us=0.840 yline %s (yline record only)' \
        "$1" "$2" "$3" "$4" "$5" $(( ($5 - $4) & 63 )) "$6" "$7" \
        "$([ "$7" = ok ] && echo 16012.345 || echo none)" "${8:-yes}" "${9:-1081 -> 2}"
}
VB1=$(vbl 1 yes landed 10 11 yes ok)
VB2=$(vbl 2 yes landed 11 12 yes ok)
VB3=$(vbl 3 yes landed 12 13 yes ok)
VB4=$(vbl 4 yes landed 63 0 yes ok)
DVB='dlswap vblank ok mode=vblank reads=5230 frame_reads=0 frcnt=10 yline=1081 since_us=0.840 invblank=yes'
DVT='dlswap lact-timing tight=ok reads=41000 step=40998 frcnt=10..11 yline=1081..2 dt_us=16012.345 read_us=0.195 boundary=yes'
LA=("$LPOK" "$LPOK" "$LPOK" "$LPOK" "$RLOK" "$RLOK" "$DVB" "$DVT" "$VB1" "$VB2" "$VB3" "$VB4")
LAP=("$LPOK" "$LPOK" "$LPOK" "$LPOK" "$RLOK" "$RLOK") # without the vblank lines

mk() { # mk <file> <lines...>
    f=$1; shift
    printf '%s\n' "$@" > "$f"
}
mk "$T/pass.log" '--- Zephyr rpi5_scanout32 ---' 'get_throttled 0x50020 noise' \
    "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$RS" "$TM" "$FS"
mk "$T/notnamed.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" \
    'u3 named: no (channel 0 list pointer stayed 0x0)' "$RS" 'rpi5_scanout32: FAIL (our list not named)'
mk "$T/stall.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" 'u3 swap 2: buf B list-ptr=0x00000020 frcnt 11 -> 11' \
    "$S3" "$S4" "${LA[@]}" "$NM" "$RS" 'rpi5_scanout32: FAIL (FRCNT stalled)'
mk "$T/noalt.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" 'u3 swap 3: buf B list-ptr=0x00000020 frcnt 12 -> 13' \
    "$S4" "${LA[@]}" "$NM" "$RS" "$TM"
mk "$T/restorefail.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" \
    'u3 restore: FAIL (word 7 differs)' 'rpi5_scanout32: FAIL (restore)'
mk "$T/restorehash.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" \
    'u3 restore: PASS (hash=0x12345678)' "$TM"
mk "$T/word.log" "$SNAP" "$WK" 'u3 dlist: placed word 660 len 20' "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$RS" "$TM"
mk "$T/past.log" "$SNAP" "$WK" 'u3 dlist: placed word 4090 len 12' "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$RS" "$TM"
mk "$T/after.log" "$SNAP" "$WK" 'u3 dlist: placed word 712 len 20' "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$RS" "$TM"
mk "$T/refused.log" "$SNAP" 'u3 walk: heade=672 end=711 words=40 entries=1 invalid=0 mem=4096 len=20 place=refused (no room after the END inside the list memory)' \
    'u3 dlist: refused no unused span of 12 words proven' "$TM"
mk "$T/oldsnap.log" 'u3 snapshot: list-ptr=0x00000000 words=32 hash=0xdeadbeef' "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$RS" "$TM"
mk "$T/hrestore.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" \
    'u3 restore: PASS (heade=668 hash=0xdeadbeef)' "$TM"
mk "$T/hrestoreok.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" \
    'u3 restore: PASS (heade=672 hash=0xdeadbeef)' "$TM"
mk "$T/few.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$NM" "$RS" "$TM"
mk "$T/cut.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}"
mk "$T/gap.log" "$SNAP" "$WK" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$RS" "$TM"
mk "$T/redact.log" 'uart bridge arm.example.invalid:40001 on /dev/''tty''AMA0 for 100.64''.7.9' \
    "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" \
    'u3 restore: FAIL (word 7 differs; 100.64''.7.9:443 over /dev/''tty''USB3, link local fe80::1, eth de:ad:be:ef:12:34, nic aa-bb-cc-dd-ee-ff, unit serial-getty@ttyS2.service)' \
    'rpi5_scanout32: FAIL (arm.example.invalid:40001 timed out)'
: > "$T/empty.log"

# hardware-written words
SNAPN='u3 snapshot: list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=none'
RSN='u3 restore: PASS byte-equal list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=none'
SNAPH='u3 snapshot: list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:skip'
RSH='u3 restore: PASS byte-equal except hw words off 4 (1 differed: 1 skip, 0 expect) list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:skip'
SNAPE='u3 snapshot: list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:expect'
RSE='u3 restore: PASS byte-equal except hw words off 4 (1 differed: 0 skip, 1 expect) list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:expect'
D676S='dlswap restore-diff word 676 entry 0 off 4 was 0xc0c0c0c0 now 0xc0c1c0c0 hw=skip'
D676E='dlswap restore-diff word 676 entry 0 off 4 was 0xc0c0c0c0 now 0xc0c1c0c0 hw=expect'
D677='dlswap restore-diff word 677 entry 0 off 5 was 0x00000000 now 0x00000001 hw=no'
CNTS='dlswap restore-diffs total=1 undeclared=0 skip=1 expect=0 shown=1 hwskip=4:skip'
CNTE='dlswap restore-diffs total=1 undeclared=0 skip=0 expect=1 shown=1 hwskip=4:expect'
CNT0='dlswap restore-diffs total=0 undeclared=0 skip=0 expect=0 shown=0 hwskip=none'
RB36S='dlswap readback-diff word 36 entry 0 off 4 was 0xc0c0c0c0 now 0x0badc0de hw=skip (swap 2, after)'
RB36N='dlswap readback-diff word 36 entry 0 off 4 was 0xc0c0c0c0 now 0x0badc0de hw=no (swap 2, after)'
BODY=("$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM")
mk "$T/hwnone.log" "$SNAPN" "${BODY[@]}" "$CNT0" "$RSN" "$TM"
mk "$T/hwskip.log" "$SNAPH" "${BODY[@]}" "$D676S" "$CNTS" "$RSH" "$TM"
mk "$T/hwexpect.log" "$SNAPE" "${BODY[@]}" "$D676E" "$CNTE" "$RSE" "$TM"
mk "$T/hwundecl.log" "$SNAPH" "${BODY[@]}" "$D676S" "$D677" \
    'dlswap restore-diffs total=2 undeclared=1 skip=1 expect=0 shown=2 hwskip=4:skip' \
    'u3 restore: FAIL restore: list word differs list-ptr=0x000002a0 want 0x000002a0 (word-differs) hash=0x11111111 hwskip=4:skip undeclared=1' \
    'rpi5_scanout32: FAIL (the firmware'\''s list was not restored byte-equal)'
mk "$T/hwlie.log" "$SNAPH" "${BODY[@]}" "$D677" "$RSH" "$TM"
mk "$T/hwend.log" "$SNAPH" "${BODY[@]}" \
    'dlswap restore-diff word 704 entry none off none was 0x80000000 now 0x00000000 hw=no' "$RSH" "$TM"
mk "$T/hwclaim.log" "$SNAPN" "${BODY[@]}" "$D676S" "$RSN" "$TM"
mk "$T/hwslot.log" "$SNAPH" "${BODY[@]}" "$RB36S" \
    'dlswap readback-diffs total=1 undeclared=0 skip=1 expect=0 shown=1 hwskip=4:skip (swap 2, after)' "$CNTS" "$RSH" "$TM"
mk "$T/hwslotbad.log" "$SNAPN" "${BODY[@]}" "$RB36N" \
    'dlswap readback-diffs total=1 undeclared=1 skip=0 expect=0 shown=1 hwskip=none (swap 2, after)' "$CNT0" "$RSN" \
    'rpi5_scanout32: FAIL (swap 2: slot-word-differs (slot word 4))'
mk "$T/hwmismatch.log" "$SNAPH" "${BODY[@]}" "$CNT0" "$RSN" "$TM"
mk "$T/hwtext.log" "$SNAPH" "${BODY[@]}" "$CNTS" \
    'u3 restore: PASS byte-equal list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:skip' "$TM"
mk "$T/hwcount.log" "$SNAPH" "${BODY[@]}" "$D676S" \
    'dlswap restore-diffs total=12 undeclared=3 skip=9 expect=0 shown=8 hwskip=4:skip' "$RSH" "$TM"
mk "$T/hwbadset.log" 'u3 snapshot: list-ptr=0x000002a0 heade=672 words=40 hash=0xdeadbeef hwskip=4:maybe' \
    "${BODY[@]}" 'u3 restore: PASS byte-equal except hw words off 4 (0 differed) hash=0xdeadbeef hwskip=4:maybe' "$TM"

# DL.LACT pickup (lact-probe-a)
LPF1='dlswap lact-pickup FAIL polls=200 frcnt=10..15 want=32 lact=672'
LPF3='dlswap lact-pickup FAIL polls=200 frcnt=12..17 want=32 lact=672'
RLF='dlswap restore-lact FAIL polls=200 frcnt=20..25 want=672 lact=32'
NMNO='u3 named: no LPTRS 0x00000020 after swap 1, our list at word 32, first read 0x00000020 poll 0, DL.LACT pickup FAIL (want 32 lact 672)'
RSPICK='u3 restore: FAIL DL.LACT did not reach the new head list-ptr=0x00000000 want 0x00000000 (byte-equal / a swap'\''s DL.LACT never reached its head) hash=0xdeadbeef hwskip=none undeclared=0'
RSRL='u3 restore: FAIL restore: DL.LACT not back on the firmware'\''s head list-ptr=0x00000000 want 0x00000000 (byte-equal / DL.LACT not back) hash=0xdeadbeef hwskip=none undeclared=0'
TMF='rpi5_scanout32: FAIL (DL.LACT did not reach the new head)'
# never picked up at swap 1: the probe stops, named no, restore FAIL
mk "$T/lactnone.log" "$SNAP" "$WK" "$DL" "$PL" "$LPF1" "$S1" \
    'u3 swap 2: skipped (swap 1: DL.LACT did not reach the new head)' "$NMNO" "$RLOK" "$RSPICK" "$TMF" "$FS"
# picked up at swaps 1, 2, not at 3: the probe stops after swap 3
mk "$T/lactno3.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$S1" "$NM" "$RLOK" "$LPOK" "$S2" "$LPF3" "$S3" \
    'u3 swap 4: skipped (swap 3 failed)' "$RLOK" "$RSPICK" "$TMF"
# a probe claiming named, restore PASS and PASS although LACT never picked up
mk "$T/lactlie.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "$LPF1" "$LPF1" "$LPF1" "$LPF1" \
    "$RLOK" "$RLOK" "$NM" "$RS" "$TM"
# an older probe: lact-follows (record only), no lact-pickup lines
mk "$T/lactold.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" \
    'dlswap swap1 ok ok lptrs-readback ok frcnt-advance ok settle ok lact-follows no (record only)' "$NM" "$RS" "$TM"
# the summary line's error name stands for a missing lact-pickup line
mk "$T/lacterr.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$S1" "$S2" "$S3" "$S4" \
    'dlswap swap2 FAIL DL.LACT did not reach the new head lptrs-readback ok frcnt-advance ok settle ok' \
    "$NM" "$RLOK" "$RSPICK" "$TMF"
# four swaps picked up, the final restore's DL.LACT not back
mk "$T/rlactfail.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "$LPOK" "$LPOK" "$LPOK" "$LPOK" "$VB1" "$VB2" "$VB3" "$VB4" \
    "$RLOK" "$RLF" "$NM" "$RSRL" 'rpi5_scanout32: FAIL (restore: DL.LACT not back on the firmware'\''s head)'
# ... and a restore PASS line although it was not back, or with no restore-lact line
mk "$T/rlactlie.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "$LPOK" "$LPOK" "$LPOK" "$LPOK" "$VB1" "$VB2" "$VB3" "$VB4" \
    "$RLOK" "$RLF" "$NM" "$RS" "$TM"
mk "$T/rlactnone.log" "$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4" "$LPOK" "$LPOK" "$LPOK" "$LPOK" "$VB1" "$VB2" "$VB3" "$VB4" \
    "$NM" "$RS" "$TM"
# swap-1-only: picked up, its own restore's DL.LACT not back: the probe stops
mk "$T/swap1rl.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$RLF" "$S1" "$VB1" \
    'u3 swap 2: skipped (swap 1: DL.LACT not back on the firmware'\''s head)' "$NM" "$RSRL" \
    'rpi5_scanout32: FAIL (restore: DL.LACT not back on the firmware'\''s head)'
# swap-1-only, picked up and back, but no more swaps (slot B refused): incomplete as before
mk "$T/swap1ok.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$RLOK" "$S1" "$VB1" \
    'u3 swap 2: skipped (slot B refused: place: target range holds a non-zero word)' "$NM" \
    'u3 restore: PASS byte-equal list-ptr=0x00000000 heade=672 words=40 hash=0xdeadbeef hwskip=none' \
    'rpi5_scanout32: FAIL (slot B was refused: its words are not known free)'
# (gap 3) swaps 1, 2 landed, swap 3 picked up but FRCNT did not advance: the
# probe stops after swap 3 (judged, not incomplete)
mk "$T/stopfrcnt.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$S1" "$VB1" "$NM" "$RLOK" "$LPOK" "$S2" "$VB2" \
    'dlswap swap3 FAIL FRCNT did not advance lptrs-readback ok frcnt-advance FAIL settle skip' "$LPOK" \
    'u3 swap 3: buf A list-ptr=0x00000020 frcnt 12 -> 12 judge=frcnt-stalled slot=32' "$VB3" \
    'u3 swap 4: skipped (swap 3 failed)' "$RLOK" \
    'u3 restore: PASS byte-equal list-ptr=0x00000000 heade=672 words=40 hash=0xdeadbeef hwskip=none' \
    'rpi5_scanout32: FAIL (swap 3: frcnt-stalled)'
# (gap 3) swap-1-only, picked up and DL.LACT back, but swap 1's restore left
# a list word different: the probe stops after swap 1 (judged); once with
# the dlswap swap1 line naming it, once with only the restore-words line
RW='dlswap restore-words FAIL word 690 want=0x00000000 got=0x12345678 hwskip=none'
RSW='u3 restore: FAIL restore: list word differs list-ptr=0x00000000 want 0x00000000 (word 690) hash=0xdeadbeef hwskip=none undeclared=1'
mk "$T/stoprestore.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$RLOK" "$RW" "$S1" "$VB1" \
    'dlswap swap1 FAIL restore: list word differs lptrs-readback ok frcnt-advance ok settle ok' \
    'u3 swap 2: skipped (swap 1: the run'\''s restore was not byte-equal)' "$NM" "$RSW" \
    'rpi5_scanout32: FAIL (restore: list word differs)'
mk "$T/stoprestore2.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$RLOK" "$RW" "$S1" "$VB1" \
    'u3 swap 2: skipped (swap 1: the run'\''s restore was not byte-equal)' "$NM" "$RSW" \
    'rpi5_scanout32: FAIL (restore: list word differs)'

# vblank landing (swap-lact-probe)
SW4=("$SNAP" "$WK" "$DL" "$PL" "$S1" "$S2" "$S3" "$S4")
TMV='rpi5_scanout32: FAIL (swap 3 did not land in vblank (missed-frame))'
mk "$T/vbmissed.log" "${SW4[@]}" "${LAP[@]}" "$VB1" "$VB2" "$(vbl 3 no missed-frame 12 14 yes ok)" "$VB4" "$NM" "$RS" "$TMV"
mk "$T/vbmisswrap.log" "${SW4[@]}" "${LAP[@]}" "$VB1" "$VB2" "$VB3" "$(vbl 4 no missed-frame 63 1 yes ok)" "$NM" "$RS" \
    'rpi5_scanout32: FAIL (swap 4 did not land in vblank (missed-frame))'
mk "$T/vbtimeout.log" "${SW4[@]}" "${LAP[@]}" "$VB1" "$(vbl 2 no pickup-timeout 11 30 yes miss)" "$VB3" "$VB4" "$NM" "$RS" \
    'rpi5_scanout32: FAIL (swap 2 did not land in vblank (pickup-timeout))'
mk "$T/vboutside.log" "${SW4[@]}" "${LAP[@]}" "$(vbl 1 no write-not-in-vblank 10 11 no ok)" "$VB2" "$VB3" "$VB4" "$NM" "$RS" \
    'rpi5_scanout32: FAIL (swap 1 did not land in vblank (write-not-in-vblank))'
mk "$T/vbprobe.log" "${SW4[@]}" "${LAP[@]}" "$VB1" "$VB2" "$VB3" "$(vbl 4 no missed-frame 63 0 yes ok)" "$NM" "$RS" \
    'rpi5_scanout32: FAIL (swap 4 did not land in vblank (missed-frame))'
mk "$T/vblie.log" "${SW4[@]}" "${LAP[@]}" "$VB1" "$VB2" "$(vbl 3 yes landed 12 15 yes ok)" "$VB4" "$NM" "$RS" "$TM"
mk "$T/vbold.log" "${SW4[@]}" "${LAP[@]}" "$NM" "$RS" "$TM"
mk "$T/vbyline.log" "${SW4[@]}" "${LAP[@]}" "$(vbl 1 yes landed 10 11 yes ok no '0 -> 8191')" \
    "$(vbl 2 yes landed 11 12 yes ok no '4000 -> 3')" "$VB3" "$(vbl 4 yes landed 63 0 yes ok no '7 -> 7')" "$NM" "$RS" "$TM"
# no FRCNT step found at swap 1: LPTRS not written, the probe stops
NOVB='dlswap vblank FAIL mode=vblank reads=1000000 frame_reads=0 frcnt=10 yline=500 since_us=none invblank=no'
mk "$T/vbnostep.log" "$SNAP" "$WK" "$DL" "$PL" "$NOVB" 'dlswap write FAIL no FRCNT step (vblank) within the read bound' "$RLOK" \
    'dlswap swap1 FAIL no FRCNT step (vblank) within the read bound lptrs-readback FAIL frcnt-advance FAIL settle skip' \
    'u3 swap 1: buf A list-ptr=0x000002a0 frcnt 10 -> 11 judge=pointer-not-latched slot=32' \
    'u3 vblank 1: landed=no why=no-vblank frcnt 0 -> 0 steps=0 invblank=no tight=miss pickup_reads=0 pickup_us=none read_us=none boundary=no since_us=none yline 0 -> 0 (yline record only)' \
    'u3 swap 2: skipped (swap 1: LPTRS was not written)' \
    'u3 named: no LPTRS 0x000002a0 after swap 1, our list at word 32, first read 0x00000000 poll 0, DL.LACT pickup FAIL (want 0 lact 0)' \
    "$RSPICK" 'rpi5_scanout32: FAIL (no FRCNT step (vblank) within the read bound)'
# ... and at swap 3, after two landed swaps (its lact-pickup FAIL line follows from it)
mk "$T/vbnostep3.log" "$SNAP" "$WK" "$DL" "$PL" "$LPOK" "$S1" "$VB1" "$NM" "$RLOK" "$LPOK" "$S2" "$VB2" "$NOVB" \
    'dlswap swap3 FAIL no FRCNT step (vblank) within the read bound lptrs-readback FAIL frcnt-advance FAIL settle skip' \
    'dlswap lact-pickup FAIL polls=0 frcnt=0..0 want=42 lact=672' \
    'u3 swap 3: buf A list-ptr=0x0000002a frcnt 12 -> 13 judge=pointer-not-latched slot=32' \
    'u3 vblank 3: landed=no why=no-vblank frcnt 0 -> 0 steps=0 invblank=no tight=miss pickup_reads=0 pickup_us=none read_us=none boundary=no since_us=none yline 0 -> 0 (yline record only)' \
    'u3 swap 4: skipped (swap 3 failed)' "$RLOK" "$RSPICK" 'rpi5_scanout32: FAIL (no FRCNT step (vblank) within the read bound)'

# rpi5_dlmap's layout (selftests-s32b): HEADE 672, END at word 928 (257
# words, 8 entries before it, 7 with VALID clear), the rest a 0xb0b0b0b0
# fill, word 0 a bare END channel 1 runs; ours right after the END at 929
SNAPD='u3 snapshot: list-ptr=0x000002a0 heade=672 words=257 hash=0x5eed0928 hwskip=4:skip'
wkd() { # wkd <end> <words> <place> [mem]
    printf 'u3 walk: heade=672 end=%s words=%s entries=8 invalid=7 mem=%s len=20 place=%s' "$1" "$2" "${4:-4096}" "$3"
}
WKD=$(wkd 928 257 929)
DLD='u3 dlist: placed word 929 len 20 (slot A 929, slot B 939)'
RSD='u3 restore: PASS byte-equal except hw words off 4 (1 differed: 1 skip, 0 expect) list-ptr=0x000002a0 heade=672 words=257 hash=0x5eed0928 hwskip=4:skip'
BODYD=("$PL" "$S1" "$S2" "$S3" "$S4" "${LA[@]}" "$NM" "$D676S" "$CNTS" "$RSD" "$TM")
mk "$T/dlmap.log" "$SNAPD" "$WKD" "$DLD" "${BODYD[@]}"
mk "$T/dlmapover.log" "$SNAPD" "$(wkd 928 257 900)" 'u3 dlist: placed word 900 len 20' "${BODYD[@]}"
mk "$T/dlmapend.log" "$SNAPD" "$(wkd 928 257 928)" 'u3 dlist: placed word 928 len 20' "${BODYD[@]}"
mk "$T/dlmapbefore.log" "$SNAPD" "$(wkd 928 257 32)" 'u3 dlist: placed word 32 len 20' "${BODYD[@]}"
mk "$T/dlmapzero.log" "$SNAPD" "$(wkd 928 257 0)" 'u3 dlist: placed word 0 len 20' "${BODYD[@]}"
mk "$T/dlmapmem.log" "$SNAPD" "$(wkd 928 257 929 940)" "$DLD" "${BODYD[@]}"
mk "$T/dlmapmove.log" "$SNAPD" "$WKD" 'u3 dlist: placed word 949 len 20' "${BODYD[@]}"
mk "$T/dlmapshort.log" 'u3 snapshot: list-ptr=0x000002a0 heade=672 words=256 hash=0x5eed0928 hwskip=4:skip' \
    "$WKD" "$DLD" "${BODYD[@]}"
mk "$T/dlmapnowalk.log" "$SNAPD" "$DLD" "${BODYD[@]}"
# no END in the walk (the old 256-word bound): the window kept, refused
SNAPW='u3 snapshot: list-ptr=0x000002a0 heade=672 words=256 hash=0x0badf00d window=noend hwskip=4:skip'
WKN='u3 walk: heade=672 end=none words=256 entries=8 invalid=7 mem=4096 len=20 place=refused (no END within the walk, walk stopped at word 896 = 0x20000000)'
mk "$T/dlmapnoend.log" "$SNAPW" "$WKN" 'u3 dlist: refused no END within the walk' \
    'rpi5_scanout32: FAIL (our list was refused: no place after the firmware list'\''s END)' "$FS"
mk "$T/dlmapnoendlie.log" "$SNAPW" "$WKN" "$DLD" "${BODYD[@]}"

run() { out=$(bash "$V" "$1" 2>&1); rc=$?; }

# ---- pass -------------------------------------------------------------------
run "$T/pass.log"
want_rc 0 "pass log"
check "verdicts: PASS (4 swaps alternating" "PASS named"
check "q4: yes" "q4 yes"
check "8 of 8 expected verdict lines" "all eight keys counted"
check "missing: none" "nothing missing"
check "[9] rpi5_scanout32: feeding stopped, reset expected" "feeding stopped printed next to PASS"
check "frcnt 62 -> 1" "the wrapped FRCNT swap prints"
nope "get_throttled" "noise lines are not verdict lines"
nope "FAIL" "no FAIL in the pass output"

# ---- our list not named ---------------------------------------------------
run "$T/notnamed.log"
want_rc 3 "not named"
check "verdicts: FAIL (our list was not named" "FAIL names the cause"
check "q4: no (channel 0 did not name our list" "q4 no"

# ---- FRCNT stall on one swap ----------------------------------------------
run "$T/stall.log"
want_rc 3 "stall"
check "FRCNT stalled at swap 2" "the stalled swap is named"
check "q4: no (FRCNT stalled at swap 2 (11 -> 11))" "q4 names the stall"
nope "stalled at swap 1" "only swap 2 stalled"

# ---- buffers do not alternate ----------------------------------------------
run "$T/noalt.log"
want_rc 3 "no alternation"
check "buffers did not alternate at swap 3" "alternation failure named"
check "q4: no (buffers did not alternate" "q4 no"

# ---- a dlswap swap<k> FAIL line for a cause the checks do not name -----------
for k in 2 4; do
    sed "s/^\(u3 swap $k: .*\)\$/\1\ndlswap swap$k FAIL read-back mismatch lptrs-readback FAIL frcnt-advance ok settle ok/" \
        "$T/pass.log" > "$T/swapfail$k.log"
    grep -q "^dlswap swap$k FAIL " "$T/swapfail$k.log" || bad "swapfail$k.log was not built"
    run "$T/swapfail$k.log"
    want_rc 3 "swap $k FAIL line"
    check "q4: no (swap $k failed" "swap $k FAIL: q4 no"
    nope "q4: yes" "swap $k FAIL: no q4 yes"
    nope "verdicts: PASS" "swap $k FAIL: no PASS"
done

# ---- restore ---------------------------------------------------------------
run "$T/restorefail.log"
want_rc 3 "restore FAIL"
check "restore FAIL" "restore failure named"
check "q4: yes" "q4 is judged from the swaps, not the restore"
run "$T/restorehash.log"
want_rc 3 "restore hash differs"
check "restore PASS carries hash=0x12345678 but the snapshot has hash=0xdeadbeef" "hash mismatch named"

# ---- placement ----------------------------------------------------------------
run "$T/word.log"
want_rc 3 "overlap"
check "placed [660,680) overlaps the firmware list [672,712)" "overlap named"
run "$T/past.log"
want_rc 3 "past 4096"
check "placed [4090,4102) runs past word 4096" "past 4096 named"
run "$T/after.log"
want_rc 0 "placed right after the firmware span"
check "q4: yes" "adjacent placement is valid"
run "$T/refused.log"
want_rc 3 "refused"
check "verdicts: FAIL (placement refused: no unused span of 12 words proven)" "refusal is a FAIL"
check "q4: unanswered (placement refused)" "refusal leaves q4 unanswered"
nope "missing: u3 swap" "swap lines not required after a refusal"
run "$T/oldsnap.log"
want_rc 1 "old snapshot"
check "missing: u3 snapshot" "snapshot without heade= is missing"
run "$T/hrestore.log"
want_rc 3 "restore heade mismatch"
check "restore carries heade=668 but the snapshot has heade=672" "heade mismatch named"
run "$T/hrestoreok.log"
want_rc 0 "restore heade equal"

# ---- truncated, too few swaps, gap ------------------------------------------
run "$T/cut.log"
want_rc 1 "cut log"
check "verdicts: incomplete" "cut: incomplete"
check "q4: unanswered" "cut: q4 unanswered"
check "5 of 8 expected verdict lines" "cut: five keys seen"
check "missing: u3 named u3 restore rpi5_scanout32 terminal" "cut: missing lines named"
check "[5] u3 swap 4: buf B" "cut: the stop point is the last swap"
check "the image stopped there" "cut: stop claimed"
if grep -q '^verdicts: PASS\|^verdicts: FAIL' <<< "$out"; then bad "cut names a verdict"; else ok "cut names no verdict"; fi
run "$T/few.log"
want_rc 1 "too few swaps"
check "u3 swap (need 4, saw 3)" "few: the swap shortfall named"
check "gap: missing between seen lines: u3 swap" "few: the shortfall is not a tail"
run "$T/gap.log"
want_rc 1 "gap log"
check "gap: missing between seen lines: u3 dlist" "gap named"
nope "q4: yes" "gap: no q4 answer"

# ---- redaction --------------------------------------------------------------
run "$T/redact.log"
want_rc 3 "redact log"
check "0x" "0x values print unredacted"
nope "100.64" "no IPv4"
nope "arm.example" "no host"
nope "fe80" "no IPv6"
nope "de:ad:be:ef" "no MAC (colon)"
nope "aa-bb-cc-dd-ee-ff" "no MAC (dash)"
nope "/dev/""tty""USB3" "no device path"
nope "tty""USB3" "no UART name"
nope "ttyS2" "no tty name in a unit"
check "<host-port>" "host:port marker"
check "<ipv6/mac>" "IPv6/MAC marker"
check "<uart>" "UART marker"

# ---- usage ------------------------------------------------------------------
out=$(bash "$V" 2>&1); rc=$?; want_rc 2 "no arguments"
out=$(bash "$V" "$T/pass.log" extra 2>&1); rc=$?; want_rc 2 "two arguments"
out=$(bash "$V" "$T/no-such.log" 2>&1); rc=$?; want_rc 2 "unreadable log"
run "$T/empty.log"
want_rc 1 "empty log"
check "no expected verdict line was seen at all" "empty log says nothing was seen"

# ---- hardware-written words ----------------------------------------------------
run "$T/pass.log"
check "firmware list restored byte-equal)" "no hwskip= (older probe): PASS text unchanged"
nope "except hw words" "no hwskip=: nothing left out"
run "$T/hwnone.log"
want_rc 0 "hwskip=none"
check "firmware list restored byte-equal)" "hwskip=none: plain byte-equal PASS"
run "$T/hwskip.log"
want_rc 0 "4:skip, word 676 changed"
check "restored byte-equal except hw words off 4 (hwskip=4:skip))" "skip: PASS names the words left out"
check "[7] u3 restore: PASS byte-equal except hw words off 4" "skip: the restore line is shown"
run "$T/hwexpect.log"
want_rc 0 "4:expect, word 676 changed"
check "except hw words off 4 (hwskip=4:expect)" "expect: PASS names the expected word"
run "$T/hwundecl.log"
want_rc 3 "undeclared word 677"
check "restore word 677 (entry 0 off 5) changed 0x00000000 -> 0x00000001, not a declared hardware-written word (hwskip=4:skip)" "undeclared: word, entry, offset and values named"
nope "restore word 676" "undeclared: the skipped word 676 is not a reason"
check "q4: yes" "undeclared: q4 still judged from the swaps"
run "$T/hwlie.log"
want_rc 3 "undeclared word under a probe PASS"
check "restore word 677 (entry 0 off 5) changed" "a PASS line does not hide an undeclared word"
run "$T/hwend.log"
want_rc 3 "END word changed"
check "restore word 704 (entry none off none) changed 0x80000000 -> 0x00000000" "END word (no entry) named"
run "$T/hwclaim.log"
want_rc 3 "hw=skip with an empty set"
check "restore word 676 (entry 0 off 4) changed 0xc0c0c0c0 -> 0xc0c1c0c0, not a declared hardware-written word (hwskip=none)" "a skip not in the set is a FAIL"
run "$T/hwslot.log"
want_rc 0 "our slot's word 36 written back, 4:skip"
check "verdicts: PASS" "slot: a declared written-back word passes"
run "$T/hwslotbad.log"
want_rc 3 "our slot's word 36 written back, empty set"
check "our slot word 36 (entry 0 off 4) changed 0xc0c0c0c0 -> 0x0badc0de, not a declared hardware-written word (hwskip=none)" "slot: the undeclared word named"
run "$T/hwmismatch.log"
want_rc 3 "sets differ"
check "restore hwskip=none but the snapshot has hwskip=4:skip" "snapshot and restore sets must agree"
run "$T/hwtext.log"
want_rc 3 "PASS without 'except'"
check "restore PASS with hwskip=4:skip does not say 'byte-equal except hw words off ...'" "a PASS must say what it left out"
run "$T/hwcount.log"
want_rc 3 "undeclared only counted"
check "a restore-diffs line counts 3 undeclared word(s) changed" "count line beyond the cap judged"
run "$T/hwbadset.log"
want_rc 3 "malformed set"
check "malformed hwskip=4:maybe" "a malformed set is named"

# ---- DL.LACT pickup (lact-probe-a) ---------------------------------------------
run "$T/pass.log"
check "q4: yes (channel 0's list pointer swapped 4 times under the running scanout, named after the first swap, DL.LACT picked up every swap" "pickup yes: q4 yes names the pickup"
check "[l] dlswap lact-pickup ok polls=9 frcnt=10..11 want=32 lact=32" "pickup yes: the pickup lines are shown"
check "[l] dlswap restore-lact ok" "pickup yes: the restore-lact lines are shown"
check "DL.LACT picked up each swap and came back" "pickup yes: PASS names the pickup"
run "$T/lactnone.log"
want_rc 3 "pickup never (swap 1): judged, not incomplete"
check "q4: no (swap 1: DL.LACT did not reach the new head (want=32 lact=672))" "pickup never: q4 no names swap 1"
nope "q4: yes" "pickup never: no q4 yes"
nope "verdicts: PASS" "pickup never: no PASS"
nope "u3 restore: PASS" "pickup never: no restore PASS"
check "restore FAIL (a swap's DL.LACT did not reach the new head)" "pickup never: restore FAIL names the error"
check "the probe stopped at swap 1's failed DL.LACT pickup" "pickup never: the stop is named"
check "our list was not named" "pickup never: not named"
run "$T/lactno3.log"
want_rc 3 "pickup no at swap 3"
check "q4: no (swap 3: DL.LACT did not reach the new head (want=32 lact=672))" "pickup no: q4 names swap 3"
check "3 of 4 swaps made: the probe stopped at swap 3's failed DL.LACT pickup" "pickup no: the stop at swap 3"
nope "q4: yes" "pickup no: no q4 yes"
nope "u3 restore: PASS" "pickup no: no restore PASS"
run "$T/lactlie.log"
want_rc 3 "pickup never, probe lines claim PASS"
check "q4: no (swap 1: DL.LACT did not reach the new head" "claimed PASS: q4 no"
nope "q4: yes" "claimed PASS: no q4 yes"
nope "verdicts: PASS" "claimed PASS: no verdicts PASS"
check "restore PASS although a swap's DL.LACT pickup is not ok" "claimed PASS: the restore PASS is refused"
check "u3 named: yes although swap 1's DL.LACT pickup is not ok" "claimed PASS: the named line is refused"
run "$T/lactold.log"
want_rc 3 "older probe without lact-pickup lines"
check "q4: no (swap 1: no dlswap lact-pickup line, DL.LACT pickup not shown)" "older probe: q4 not yes"
check "swap 4: no dlswap lact-pickup line" "older probe: every swap without a line named"
run "$T/lacterr.log"
want_rc 3 "error name on the swap2 summary line"
check "q4: no (swap 2: DL.LACT did not reach the new head (named on its dlswap swap line))" "error name: swap 2's pickup FAIL"
check "swap 3: no dlswap lact-pickup line" "error name: swaps without either line still named"
run "$T/rlactfail.log"
want_rc 3 "restore-lact failed"
check "restore FAIL (restore: DL.LACT not back on the firmware's head)" "restore-lact: restore FAIL names the error"
check "restore: DL.LACT not back on the firmware's head (want=672 lact=32)" "restore-lact: the line's values named"
check "q4: yes" "restore-lact: q4 still judged from the swaps"
run "$T/rlactlie.log"
want_rc 3 "restore PASS although restore-lact failed"
check "restore PASS although DL.LACT did not come back to the firmware's head" "restore-lact FAIL refuses a restore PASS"
run "$T/rlactnone.log"
want_rc 3 "restore PASS without restore-lact"
check "restore PASS without a dlswap restore-lact line" "a restore PASS needs a restore-lact line"
run "$T/swap1rl.log"
want_rc 3 "swap-1-only, its restore's DL.LACT not back"
check "q4: no (swap 1's restore: DL.LACT not back on the firmware's head; the probe stopped after swap 1)" "swap-1-only: q4 no"
check "restore FAIL (restore: DL.LACT not back on the firmware's head)" "swap-1-only: restore FAIL named"
nope "u3 restore: PASS" "swap-1-only: no restore PASS"
run "$T/swap1ok.log"
want_rc 1 "swap-1-only, picked up and back, slot B refused: incomplete"
check "q4: unanswered" "swap-1-only ok: q4 unanswered"

# ---- vblank landing (swap-lact-probe) --------------------------------------------
run "$T/pass.log"
check "every swap written in the vblank and picked up within one frame step)" "in vblank: q4 yes names the landing"
check "each swap landed in vblank within one frame step" "in vblank: PASS names the landing"
check "[v] u3 vblank 1: landed=yes why=landed frcnt 10 -> 11 steps=1" "in vblank: the u3 vblank lines are shown"
check "[v] u3 vblank 4: landed=yes why=landed frcnt 63 -> 0 steps=1" "in vblank: one step across the FRCNT wrap lands"
check "[v] dlswap vblank ok mode=vblank" "in vblank: the dlswap vblank record is shown"
check "[v] dlswap lact-timing tight=ok" "in vblank: the dlswap lact-timing record is shown"
run "$T/vbmissed.log"
want_rc 3 "missed frame at swap 3"
check "q4: no (swap 3: missed a frame (frcnt 12 -> 14, 2 steps from the write to the pickup))" "missed frame: q4 no names swap 3"
check "verdicts: FAIL (swap 3: missed a frame" "missed frame: the verdict names it"
nope "swap 1: missed" "missed frame: only swap 3"
nope "q4: yes" "missed frame: no q4 yes"
run "$T/vbmisswrap.log"
want_rc 3 "missed frame across the wrap"
check "q4: no (swap 4: missed a frame (frcnt 63 -> 1, 2 steps" "missed frame: 63 -> 1 is two steps"
run "$T/vbtimeout.log"
want_rc 3 "pickup timeout at swap 2"
check "q4: no (swap 2: DL.LACT pickup timeout (the tight loop ran out, tight=miss))" "timeout: q4 no names swap 2"
nope "swap 2: missed a frame" "timeout: named as the timeout, not the frames"
nope "verdicts: PASS" "timeout: no PASS"
run "$T/vboutside.log"
want_rc 3 "written outside the vblank"
check "q4: no (swap 1: written outside the vblank (invblank=no))" "outside: q4 no"
run "$T/vbprobe.log"
want_rc 3 "the probe's own landed=no"
check "q4: no (swap 4: did not land in vblank (why=missed-frame))" "landed=no: the probe's reason named"
run "$T/vblie.log"
want_rc 3 "landed=yes over a missed frame"
check "q4: no (swap 3: missed a frame (frcnt 12 -> 15, 3 steps" "claimed landed: the fields decide"
check "u3 vblank 3: landed=yes although it did not land" "claimed landed: the claim is refused"
run "$T/vbold.log"
want_rc 3 "older probe without u3 vblank lines"
check "q4: no (swap 1: no u3 vblank line, vblank landing not shown)" "no vblank lines: q4 not yes"
check "swap 4: no u3 vblank line" "no vblank lines: every swap named"
run "$T/vbyline.log"
want_rc 0 "boundary=no and odd YLINE values"
check "q4: yes" "YLINE and boundary decide nothing: q4 yes"
check "verdicts: PASS" "YLINE and boundary decide nothing: PASS"
run "$T/vbnostep.log"
want_rc 3 "no vblank found at swap 1: judged, not incomplete"
check "q4: no (swap 1: no vblank found (no FRCNT step (vblank) within the read bound), LPTRS not written)" "no step: q4 names the vblank wait"
check "the probe stopped at swap 1's vblank wait (no FRCNT step (vblank) within the read bound)" "no step: the stop is named"
nope "no dlswap lact-pickup line" "no step: the missing pickup is not the reason"
nope "u3 restore: PASS" "no step: no restore PASS"
run "$T/vbnostep3.log"
want_rc 3 "no vblank found at swap 3"
check "q4: no (swap 3: no vblank found (no FRCNT step (vblank) within the read bound), LPTRS not written)" "no step at 3: q4 names swap 3's vblank wait"
check "3 of 4 swaps made: the probe stopped at swap 3's vblank wait" "no step at 3: the stop at swap 3"
nope "DL.LACT did not reach the new head at swap 3" "no step at 3: the pickup FAIL line is not the reason"
run "$T/stopfrcnt.log"
want_rc 3 "gap 3: stop at swap 3's FRCNT failure: FAIL, not incomplete"
check "verdicts: FAIL (" "gap 3 swap: FAIL"
nope "verdicts: incomplete" "gap 3 swap: not incomplete"
check "q4: no (FRCNT stalled at swap 3 (12 -> 12))" "gap 3 swap: q4 names the failed swap"
check "3 of 4 swaps made: the probe stopped at swap 3's failure (FRCNT did not advance)" "gap 3 swap: the stop is named"
run "$T/stoprestore.log"
want_rc 3 "gap 3: stop at swap 1's restore (list word differs): FAIL, not incomplete"
check "verdicts: FAIL (" "gap 3 restore: FAIL"
nope "verdicts: incomplete" "gap 3 restore: not incomplete"
check "q4: no (swap 1's restore: list word differs; the probe stopped after swap 1)" "gap 3 restore: q4 no names swap 1's restore"
check "1 of 4 swaps made: the probe stopped at swap 1's restore: list word differs" "gap 3 restore: the stop is named"
check "restore FAIL" "gap 3 restore: the restore FAIL is named"
run "$T/stoprestore2.log"
want_rc 3 "gap 3: swap 1's restore-words FAIL without a dlswap swap1 line"
check "the probe stopped at swap 1's restore: dlswap restore-words FAIL" "gap 3 restore: the restore-words line names the stop"
run "$T/swap1ok.log"
want_rc 1 "gap 3: swap-1-only with no failed swap or restore line stays incomplete"

# ---- placement after the END (selftests-s32b, rpi5_dlmap's layout) ----------
run "$T/dlmap.log"
want_rc 0 "dlmap: placed at 929, after the END at 928"
check "our list named at word 929 after the firmware list's END at word 928 (heade 672)" "dlmap: PASS names the END"
check "except hw words off 4 (hwskip=4:skip))" "dlmap: the 257-word restore skips entry offset 4"
check "[2] u3 walk: heade=672 end=928 words=257" "dlmap: the walk line is shown"
run "$T/dlmapover.log"
want_rc 3 "dlmap: placed inside the firmware list"
check "placed word 900 is not after the firmware list's END at word 928 (overlaps [0, 928])" "dlmap overlap: named"
check "placed [900,920) overlaps the firmware list [672,929)" "dlmap overlap: the span named"
run "$T/dlmapend.log"
want_rc 3 "dlmap: placed on the END word"
check "placed word 928 is not after the firmware list's END at word 928" "dlmap END word: named"
run "$T/dlmapbefore.log"
want_rc 3 "dlmap: placed below HEADE (zero words there are not free)"
check "placed word 32 is not after the firmware list's END at word 928 (overlaps [0, 928])" "dlmap before: named"
run "$T/dlmapzero.log"
want_rc 3 "dlmap: placed at word 0"
check "placed at word 0 (channel 1's bare END)" "dlmap word 0: named"
check "placed word 0 is not after the firmware list's END" "dlmap word 0: inside [0, END]"
run "$T/dlmapmem.log"
want_rc 3 "dlmap: past the list memory"
check "placed [929,949) runs past the list memory (mem=940)" "dlmap mem: named"
run "$T/dlmapmove.log"
want_rc 3 "dlmap: dlist and walk disagree"
check "u3 dlist placed word 949 len 20, the walk line place=929 len=20" "dlmap move: named"
run "$T/dlmapshort.log"
want_rc 3 "dlmap: snapshot short of the END"
check "snapshot words=256 does not cover the walked list 672..928 (257 words, END included)" "dlmap short: named"
run "$T/dlmapnowalk.log"
want_rc 1 "dlmap: no walk line"
check "missing: u3 walk" "dlmap no walk: the walk line is required"
run "$T/dlmapnoend.log"
want_rc 3 "dlmap: no END found"
check "verdicts: FAIL (placement refused: no END within the walk)" "dlmap no END: placement refused"
check "q4: unanswered (placement refused)" "dlmap no END: q4 unanswered"
check "missing: none" "dlmap no END: nothing more required"
run "$T/dlmapnoendlie.log"
want_rc 3 "dlmap: placed although no END"
check "placed at word 929 although the walk found no END (nothing is known free)" "dlmap no END placed: named"
check "placed at word 929 although the walk line refused the placement" "dlmap no END placed: the refusal named"

if [ $fail -eq 0 ]; then
    echo "verdicts_selftest: all $nok checks passed"
else
    echo "verdicts_selftest: $fail failed"
    exit 1
fi
