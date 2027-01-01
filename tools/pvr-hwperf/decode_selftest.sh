#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of tools/pvr-hwperf/decode.py: decode the hand-written
# tools/testdata/pvr-hwperf/fixture.log and compare with expected.txt there
# (its "# SPDX-" header lines aside); read the same log from stdin; check that --core-mhz changes the
# microseconds; check the busy line and the busy_cut warning; check the gaps
# per kick (post-to-start, start-minus-prev-end, ufo_fail), the glmark2
# frame lines and the per GL context table; and check that a log with no
# drain exits 1.
# usage: sh tools/pvr-hwperf/decode_selftest.sh (the gate runs it as a
# tools row, tools/check_selftests.py)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data=$here/../testdata/pvr-hwperf
py=${PYTHON:-python3}
tmp=$(mktemp -d "${TMPDIR:-.}/pvr-hwperf-test.XXXXXX")
trap 'rm -rf "$tmp"' EXIT INT TERM
fail=0

sed '/^# SPDX-/d' "$data/expected.txt" >"$tmp/want"
"$py" -I "$here/decode.py" "$data/fixture.log" >"$tmp/got"
if cmp -s "$tmp/want" "$tmp/got"; then
	echo "ok   fixture.log matches expected.txt"
else
	echo "FAIL fixture.log differs from expected.txt:"
	diff -u "$tmp/want" "$tmp/got" || true
	fail=1
fi

"$py" -I "$here/decode.py" <"$data/fixture.log" >"$tmp/stdin"
if cmp -s "$tmp/got" "$tmp/stdin"; then
	echo "ok   stdin gives the same table"
else
	echo "FAIL stdin output differs from the file's"
	fail=1
fi

# At 720 MHz: 9000 TA ticks = 3200 us, and the log's ns (at
# 800 MHz) are flagged.
"$py" -I "$here/decode.py" --core-mhz 720 "$data/fixture.log" >"$tmp/720"
if grep -q '^  ta     geometry           60      3200.000       53.333 ' "$tmp/720" &&
	grep -q 'implied 800.000 MHz' "$tmp/720"; then
	echo "ok   --core-mhz 720 rescales the ticks and flags the log's clock"
else
	echo "FAIL --core-mhz 720:"
	cat "$tmp/720"
	fail=1
fi

# A log of the old format (no post_ns on a kick line, or no kick lines) decodes
# with no kick table.
sed '/^\[00:00:07/,$d;/^# A drain from a log/d' "$data/fixture.log" >"$tmp/old.log"
"$py" -I "$here/decode.py" "$tmp/old.log" >"$tmp/old"
if ! grep -q 'post' "$tmp/old" && grep -q 'post-to-start: 2 of 4 kicks, mean 285.000 us a kick, sum 570.000 us' "$tmp/got"; then
	echo "ok   post-to-start summary; an old-format log has no kick table"
else
	echo "FAIL post-to-start or old-format check"
	fail=1
fi
printf '%s\n' '[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=0 dropped=0 other=0 tasks=1 unmatched=0 open=0 overflow=0 span_ticks=0 span_ns=0 err=None' \
	'pvr-hwperf lane=ta tasks=1 gpu_ticks=0 gpu_ns=0 k2s_n=1 k2s_ticks=0 k2s_ns=0' \
	'pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=40000 gpu_ns=50000' >"$tmp/nopost.log"
"$py" -I "$here/decode.py" "$tmp/nopost.log" >"$tmp/nopost"
if ! grep -q 'post' "$tmp/nopost"; then
	echo "ok   a kick line without post_ns adds nothing"
else
	echo "FAIL kick line without post_ns"
	fail=1
fi

# The per-kick table: post-to-post between neighbouring seqs, post to geometry
# start, geometry end to fragment start (ta and 3d lines of one seq).
if grep -q '^  post-to-post: 2 of 4 kicks, mean 750.000 us, sum 1500.000 us, min 600.000 us, max 900.000 us$' "$tmp/got" &&
	grep -q '^  post-to-geom-start: 4 of 4 kicks, mean 400.000 us, min 130.000 us, max 700.000 us$' "$tmp/got" &&
	grep -q '^  geom-end-to-frag-start: 3 of 4 kicks, mean 436.667 us, min 155.000 us, max 1000.000 us$' "$tmp/got" &&
	! grep -q 'per kick' "$tmp/old" "$tmp/nopost"; then
	echo "ok   per-kick post-to-post, post-to-geom-start and geom-end-to-frag-start"
else
	echo "FAIL per-kick intervals"
	fail=1
fi

# The busy time (newer logs): a busy line only on the drains that have the
# fields; the time on two lanes at once is the lane sum less the finished
# tasks' union. The kick table shows start and end only where the lines carry
# them. Both are counted against the fixture, not a fixed number.
busy_drains=$(grep -c 'pvr-hwperf: from=.* busy_ticks=' "$data/fixture.log")
span_drains=$(awk '/pvr-hwperf: from=/ { d++ } /pvr-hwperf kick .*post_ns=.* start_ns=/ { s[d] = 1 }
	END { n = 0; for (k in s) n++; print n }' "$data/fixture.log")
if [ "$(grep -c '^  busy [0-9]' "$tmp/got")" = "$busy_drains" ] &&
	grep -q '^  busy 480.000 us (union of the tasks over all lanes), lane sum 448.000 us: 64.000 us on more than one lane at once$' "$tmp/got" &&
	grep -q '^  busy includes 96.000 us of tasks still running at the drain' "$tmp/got" &&
	grep -q '^      21 ta     ref       10048.000           132.000     64.000    192.000    256.000$' "$tmp/got" &&
	[ "$(grep -c ' end_us$' "$tmp/got")" = "$span_drains" ]; then
	echo "ok   busy line, and start/end columns only for kick lines that carry them"
else
	echo "FAIL busy line or start/end columns"
	fail=1
fi
# The gaps per kick: post-to-start, start less the lane's previous finish
# (S(N) - E(N-1)) and ufo_fail; "-" where a line lacks the field.
if grep -q '^      31 ta     ref             960.000                  296.000        2$' "$tmp/got" &&
	grep -q '^      21 3d     ref             260.000                    0.000        -$' "$tmp/got" &&
	grep -q '^  start-minus-prev-end ta: 1 of 2 kicks, mean 536.000 us, min 536.000 us, max 536.000 us$' "$tmp/got" &&
	grep -q '^  ufo_fail: 5 failed checks over 4 kick lines, 1 with at least one$' "$tmp/got" &&
	grep -q '^  ufo_fail: not on the kick lines' "$tmp/got"; then
	echo "ok   gaps per kick: post-to-start, start-minus-prev-end and ufo_fail"
else
	echo "FAIL gaps per kick"
	fail=1
fi

# The glmark2 frames: a summary line in each framed drain, and the list at
# the end with the re-post counts.
if grep -q '^  glmark2 frame: terrain frame 1, reposts +1 (total 126), 4 kick lines, post-to-start max 20600.000 us, start-minus-prev-end max 536.000 us, ufo_fail 5$' "$tmp/got" &&
	grep -q '^  terrain          0      +0     8     4    1100.000          296.000        2$' "$tmp/got" &&
	grep -q '^  2 frames, 1 with a re-post, 1 re-posts$' "$tmp/got" &&
	! grep -q 'glmark2' "$tmp/old"; then
	echo "ok   glmark2 frame summary lines and the frame list"
else
	echo "FAIL glmark2 frame lines"
	fail=1
fi

# A start before the lane's previous finish prints with its sign; a frame
# whose end marker is missing is a warning; ufo_fail not a number is refused.
printf '%s\n' 'glmark2-hwperf: shadow frame 0: reposts +2 (total 2): drain begin' \
	'[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=4 dropped=0 other=0 tasks=2 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 err=None' \
	'pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 start_ns=0 end_ns=50000 ufo_fail=0' \
	'pvr-hwperf kick seq=2 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 start_ns=40000 end_ns=90000 ufo_fail=x' \
	'pvr-hwperf kick seq=3 lane=ta src=fb k2s_ns=10000 gpu_ns=50000 post_ns=none start_ns=48000 end_ns=98000 ufo_fail=1' >"$tmp/gm.log"
"$py" -I "$here/decode.py" "$tmp/gm.log" >"$tmp/gm"
if grep -q '^       3 ta     fb                    -                   -2.000        1$' "$tmp/gm" &&
	grep -q "kick line not read (ufo_fail='x' is not a number)" "$tmp/gm" &&
	grep -q '^warning: end of log: glmark2 frame 0 has no drain end marker$' "$tmp/gm" &&
	grep -q '^  shadow           0      +2     1     2      10.000           -2.000        1$' "$tmp/gm"; then
	echo "ok   negative start-minus-prev-end, bad ufo_fail and an unended frame"
else
	echo "FAIL negative gap, bad ufo_fail or unended frame"
	cat "$tmp/gm"
	fail=1
fi

# --open-questions: the block must be the default output plus the Q1/Q2
# block (expected-open.txt), print one Q1 line and one Q2 line per re-posted
# frame, and say "insufficient data" where the log lacks what the answer needs.
sed '/^# SPDX-/d' "$data/expected-open.txt" >"$tmp/want_open"
"$py" -I "$here/decode.py" --open-questions "$data/fixture.log" >"$tmp/open"
reposted=$(grep -c ': reposts +[1-9]' "$data/fixture.log")
if cmp -s "$tmp/want_open" "$tmp/open" &&
	[ "$(grep -c '^Q1: ' "$tmp/open")" = 1 ] &&
	[ "$(grep -c '^Q2: ' "$tmp/open")" = "$reposted" ] &&
	! grep -q '^Q[12]' "$tmp/got"; then
	echo "ok   --open-questions block, one Q1 line and a Q2 line per re-posted frame"
else
	echo "FAIL --open-questions:"
	diff -u "$tmp/want_open" "$tmp/open" || true
	fail=1
fi

# Q1 wait-for-previous and fw-held alone, Q2 cause1 (the ta ran at once, the
# 3d was late), and no data (kicks without start_ns).
oq() { # name, K of kick 2, its start, kick 1's end (ns)
	printf '%s\n' 'glmark2-hwperf: s frame 0: reposts +1 (total 1): drain begin' \
		'[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=4 dropped=0 other=0 tasks=3 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 err=None' \
		"pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 start_ns=0 end_ns=$4" \
		"pvr-hwperf kick seq=2 lane=ta src=ref k2s_ns=$2 gpu_ns=50000 post_ns=1000 start_ns=$3 end_ns=$(($3 + 50000))" \
		'pvr-hwperf kick seq=2 lane=3d src=ref k2s_ns=15000000 gpu_ns=50000 post_ns=1000 start_ns=15000000 end_ns=15050000' \
		'glmark2-hwperf: s frame 0: drain end (widx 1)' >"$tmp/$1.log"
	"$py" -I "$here/decode.py" --open-questions "$tmp/$1.log" >"$tmp/$1"
}
oq wait 900000 1000000 950000   # posted at 100 us, previous ends at 950 us: waits
oq held 900000 1000000 50000    # previous ended at 50 us: the lane was free
oq none 900000 1000000 950000
sed -i 's/ start_ns=[0-9]* end_ns=[0-9]*//' "$tmp/none.log"
"$py" -I "$here/decode.py" --open-questions "$tmp/none.log" >"$tmp/none"
if grep -q '^Q1: wait-for-previous: ' "$tmp/wait" && grep -q '^Q1: fw-held: ' "$tmp/held" &&
	grep -q '^Q2: frame 0: cause1: ' "$tmp/wait" &&
	grep -q '^Q1: insufficient data: ' "$tmp/none" &&
	grep -q '^Q2: frame 0: insufficient data: ' "$tmp/none"; then
	echo "ok   Q1/Q2 verdicts for a held kick, a late fragment and missing data"
else
	echo "FAIL Q1/Q2 verdicts:"
	cat "$tmp/wait" "$tmp/none"
	fail=1
fi

# Q2's check of the waited fence's own kick at the re-post (20 ms after its
# post, on the drain's clock): running (the fence was late), idle (the re-post
# came before its start); and a drain that printed the 80 kick lines of more
# tasks hit an older driver's cap, so Q1 and Q2 say "insufficient data" or "lower bound"
# and the drain table warns. An uncapped log says none of that.
for c in running idle capped; do
	"$py" -I "$here/decode.py" --open-questions "$data/q2-$c.log" >"$tmp/q2-$c"
done
if grep -q '^Q2: frame 0: cause1: fence kick running at the re-post (the fence was late' "$tmp/q2-running" &&
	grep -q '^Q2 summary: 1 re-posted frames, fence kick running at the re-post 1, idle at the re-post 0' "$tmp/q2-running" &&
	grep -q '^Q2: frame 0: cause1: fence kick idle at the re-post' "$tmp/q2-idle" &&
	grep -q '^Q2 summary: 1 re-posted frames, fence kick running at the re-post 0, idle at the re-post 1' "$tmp/q2-idle" &&
	! grep -q 'cap' "$tmp/q2-running" "$tmp/q2-idle" "$tmp/open"; then
	echo "ok   Q2 tells a running fence kick from an idle one at the re-post, and counts both"
else
	echo "FAIL Q2 fence kick state:"
	grep '^Q2' "$tmp/q2-running" "$tmp/q2-idle"
	fail=1
fi
if grep -q '^  warning: the drain hit the 80-kick cap (80 kick lines, 120 tasks)' "$tmp/q2-capped" &&
	grep -q '^Q1: insufficient data: 1 drain(s) hit the 80-kick cap' "$tmp/q2-capped" &&
	grep -q '^Q2: frame 0: lower bound: ' "$tmp/q2-capped" &&
	grep -q 'a lower bound: a drain hit the cap' "$tmp/q2-capped"; then
	echo "ok   a drain that hit the kick-line cap makes Q1 and Q2 insufficient or a lower bound"
else
	echo "FAIL capped drain:"
	grep '^Q\|cap' "$tmp/q2-capped"
	fail=1
fi

# A current driver prints a line for every task, so more than 80 kick lines is
# not a cap: not when they are all the tasks, and not when the console lost some.
many() { # file, tasks in the totals line, kick lines
	{
		printf '%s\n' "[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=4 dropped=0 other=0 tasks=$2 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 err=None"
		i=1
		while [ "$i" -le "$3" ]; do
			printf '%s\n' "pvr-hwperf kick seq=$i lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=$i start_ns=$i end_ns=$i"
			i=$((i + 1))
		done
	} >"$tmp/$1.log"
	"$py" -I "$here/decode.py" --open-questions "$tmp/$1.log" >"$tmp/$1"
}
many all 102 102
many lost 102 95
if grep -q '^  kicks with a post time field (102 lines):$' "$tmp/all" &&
	grep -q '^  note: the drain has 102 tasks, 95 kick lines' "$tmp/lost" &&
	! grep -q 'cap\|at most\|lower bound' "$tmp/all" "$tmp/lost"; then
	echo "ok   more than 80 kick lines: no cap warning"
else
	echo "FAIL more than 80 kick lines:"
	grep 'kicks with\|cap\|^Q' "$tmp/all" "$tmp/lost"
	fail=1
fi

# The GL contexts (ctx on the kick lines): one table, in the one drain whose
# lines carry ctx, a row per context with its TA and 3D time and the union of
# its own spans; a line without ctx is the row "-", one without a span is left
# out of busy, and a ctx that is not 0x<hex> or none is refused.
if [ "$(grep -c '^  per GL context' "$tmp/got")" = 1 ] &&
	grep -q '^         0x1     4     2       48.000     2      192.000        0.000      240.000$' "$tmp/got" &&
	grep -q '^         0x2     2     1       32.000     1       64.000        0.000       96.000$' "$tmp/got" &&
	grep -q '^        none     1     1       16.000     0        0.000        0.000       16.000$' "$tmp/got"; then
	echo "ok   per GL context: tasks, TA and 3D time and busy per ctx"
else
	echo "FAIL per GL context table"
	fail=1
fi
printf '%s\n' '[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=4 dropped=0 other=0 tasks=4 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 err=None' \
	'pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 start_ns=0 end_ns=50000 ctx=0xa' \
	'pvr-hwperf kick seq=1 lane=3d src=ref k2s_ns=10000 gpu_ns=30000 post_ns=0 start_ns=40000 end_ns=70000 ctx=0xa' \
	'pvr-hwperf kick seq=2 lane=tdm src=ref k2s_ns=10000 gpu_ns=20000 post_ns=0 ctx=0xa' \
	'pvr-hwperf kick seq=3 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 start_ns=80000 end_ns=130000' \
	'pvr-hwperf kick seq=4 lane=ta src=ref k2s_ns=10000 gpu_ns=50000 post_ns=0 ctx=7' >"$tmp/ctx.log"
"$py" -I "$here/decode.py" "$tmp/ctx.log" >"$tmp/ctx"
if grep -q '^         0xa     3     1       50.000     1       30.000       20.000       70.000$' "$tmp/ctx" &&
	grep -q '^           -     1     1       50.000     0        0.000        0.000       50.000$' "$tmp/ctx" &&
	grep -q '^  note: 1 kick lines have no start_ns and end_ns: busy leaves them out$' "$tmp/ctx" &&
	grep -q "kick line not read (ctx='7' is not 0x<hex> or none)" "$tmp/ctx"; then
	echo "ok   per GL context: other lanes, a line without ctx or span, a bad ctx"
else
	echo "FAIL per GL context edge cases"
	cat "$tmp/ctx"
	fail=1
fi

printf '%s\n' '[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=4 dropped=0 other=0 tasks=2 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 busy_ticks=10 busy_ns=3200 busy_open_ns=0 busy_cut=2 err=None' \
	'pvr-hwperf lane=ta tasks=2 gpu_ticks=10 gpu_ns=3200 k2s_n=0 k2s_ticks=0 k2s_ns=0' >"$tmp/cut.log"
"$py" -I "$here/decode.py" "$tmp/cut.log" >"$tmp/cut"
if grep -q '^  warning: busy may be off (busy_cut=2' "$tmp/cut"; then
	echo "ok   busy_cut is a warning"
else
	echo "FAIL busy_cut warning"
	cat "$tmp/cut"
	fail=1
fi

# A transfer job numbers itself apart from the render kicks: its 3dtq line may
# repeat a kick's seq and says the post time is not known. It gets no
# post-to-start and stays out of the kick's per-kick row, even first in the log.
printf '%s\n' '[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=6 dropped=0 other=0 tasks=3 unmatched=0 open=0 overflow=0 span_ticks=10 span_ns=3200 err=None' \
	'pvr-hwperf kick seq=5 lane=3dtq src=fb k2s_ns=7000 gpu_ns=20000 post_ns=none start_ns=0 end_ns=20000 ctx=none' \
	'pvr-hwperf kick seq=5 lane=ta src=ref k2s_ns=40000 gpu_ns=50000 post_ns=1000000 start_ns=30000 end_ns=80000 ctx=0x1' \
	'pvr-hwperf kick seq=5 lane=3d src=ref k2s_ns=100000 gpu_ns=30000 post_ns=1000000 start_ns=90000 end_ns=120000 ctx=0x1' >"$tmp/tq.log"
"$py" -I "$here/decode.py" "$tmp/tq.log" >"$tmp/tq"
if grep -q '^       5 3dtq   fb                -  *-  *20\.000 ' "$tmp/tq" &&
	grep -q '^  per kick, each from its own post (1 kicks' "$tmp/tq" &&
	grep -q '^  post-to-geom-start: 1 of 1 kicks, mean 40\.000 us' "$tmp/tq" &&
	! grep -q 'repeat a seq\|not read' "$tmp/tq"; then
	echo "ok   a transfer job's line has no post time and is not joined to the kick of its seq"
else
	echo "FAIL transfer job line:"
	cat "$tmp/tq"
	fail=1
fi

if printf 'no drain here\n' | "$py" -I "$here/decode.py" >/dev/null; then
	echo "FAIL a log with no drain exited 0"
	fail=1
else
	echo "ok   a log with no drain exits non-zero"
fi

exit "$fail"
