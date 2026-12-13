#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# On its own fixtures. Host only; a part that needs GLMARK2_SRC or a C
# compiler prints skip without it, never a gap.
# gate-row: row: tools   glmark2-mali-tally-selftest.sh (Mali glmark2 per-scene tally)
# gate-row: run: no_board_env bash tools/cts/glmark2-mali-tally-selftest.sh
# gate-row: reads: tools/cts/common-tally.py tools/cts/glmark2-host-ref.sh
# gate-row:   tools/cts/glmark2-mali-tally.py tools/cts/glmark2-pictures.txt
# gate-row:   tools/cts/testdata/glmark2-mali-tally-forecast.clean.expected
# gate-row:   tools/cts/testdata/glmark2-mali-tally-forecast.faults.expected
# gate-row:   tools/cts/testdata/glmark2-mali-tally-forecast.ok.txt
# gate-row:   tools/cts/testdata/glmark2-mali-tally-forecast.verdicts.txt
# gate-row:   tools/cts/testdata/glmark2-mali-tally/**
#
#   tools/cts/glmark2-mali-tally-selftest.sh
#
# Host-only check of tools/cts/glmark2-mali-tally.py on the synthetic run
# directories of tools/cts/testdata/glmark2-mali-tally/ (the layout of the
# tally's header; nothing here is a board run):
#   clean/             33 scenes, every one ok, each with a picture
#   faults/            a GPU fault (terrain, panthor MMU fault, black picture),
#                      a hang (refract, timeout=1), a GL error (shadow), a
#                      crash (jellyfish, signal 11, a documentation address
#                      in its log), out of GPU memory, a refused program and
#                      two scenes not run
#   oom/               seven scenes: the back end's OSAL refusal and missing sample
#                      store, GL error 0x505, the kernel's Out of memory (.kmsg) and
#                      page allocation failure (.log) are oom; 0x506 stays gl-error;
#                      a 'draw refused' line is fail with plan #309's note
#   oom-lib/           two scenes: the library's own memory lines (eglSwapBuffers' window
#                      buffer, the blend-key variant) are oom
#   malformed-log/     a log whose result line names another scene
#   malformed-status/  exit=x
#   malformed-kmsg/    a .kmsg without mali-kmsg.py's line
#   runner-dir/        33 scenes in tools/cts/mali-glmark2-run.sh's layout (scenes.tsv,
#                      meta.txt, log/<n>.out|.err, kmsg/<n>.log|.class): ok, an
#                      out-of-gpu-memory, a gl-error, a crash after an exit line
#                      (jellyfish), terrain's crash without one, a gpu-fault; the
#                      runner's verdicts agree with the tally's, and the cases
#                      below change one to see the disagreement (exit 3)
#   pictures.txt       a 'mali' column: the clean run's pictures
# Each output is compared with its *.expected byte for byte (the table without
# its first line, the tool's build); the clean run's picture lines must be the
# fixture table's 'mali' lines and judge as matches with common-tally.py's
# own --gm-pictures. Exits 0 only if every check passes.
#
# Every tally call reads the fixture table (--table pictures.txt), never the
# repository's tools/cts/glmark2-pictures.txt: a board column added there (the
# mali column of a NanoPC-T6 run) must not move this test. The "no reference"
# case is a column the fixture table lacks (--column nomali).
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TALLY="$HERE/glmark2-mali-tally.py"
T="$HERE/testdata/glmark2-mali-tally"
TABLE="$T/pictures.txt"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/glmark2-mali-tally.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
ok=0
bad=0

check() { # check <label> <command...>: passes when the command exits 0
  local label=$1
  shift
  if "$@"; then
    ok=$((ok + 1))
    echo "  ok    $label"
  else
    bad=$((bad + 1))
    echo "  FAIL  $label"
  fi
}

tally() { python3 -I "$TALLY" --table "$TABLE" "$@"; }

same() { # same <expected file> <command...>: stdout equals the file
  local want=$1
  shift
  "$@" >"$WORK/out" 2>"$WORK/err" || return 1
  cmp -s "$want" "$WORK/out" || { diff -u "$want" "$WORK/out" | head -20; return 1; }
}

table() { tally "$@" | tail -n +2; }

rc_is() { # rc_is <code> <command...>
  local want=$1
  shift
  "$@" >"$WORK/out" 2>"$WORK/err"
  [ "$?" -eq "$want" ]
}

# clean: 33 scenes ok
check "clean: table matches" same "$T/clean.table.expected" table "$T/clean"
check "clean: 33 ok" grep -q '^scenes run 33 of 33; ok 33;' "$T/clean.table.expected"
check "clean: picture lines match" same "$T/clean.picture-lines.expected" tally --picture-lines "$T/clean"
check "clean: 33 'mali | ' lines" test "$(tally --picture-lines "$T/clean" | grep -c '^mali | ')" -eq 33
check "clean: picture lines are the table's mali column" \
  same <(grep '^mali | ' "$TABLE") tally --picture-lines "$T/clean"
cat "$T"/clean/*.log >"$WORK/console.txt"
check "clean: common-tally.py --gm-pictures judges every scene a match" \
  rc_is 0 python3 -I "$HERE/common-tally.py" --gm-pictures "$WORK/console.txt" mali --table "$TABLE"
check "clean: picture lines under --column" \
  test "$(tally --picture-lines --column mali2 "$T/clean" | grep -c '^mali2 | ')" -eq 33
check "clean: results row, 33 of 33, none failed" \
  sh -c "python3 -I '$TALLY' --results-row --table '$TABLE' '$T/clean' | head -1 | grep -q '33 of 33 scenes ran, 0 failed, 0 GL errors, 0 out of GPU memory'"
check "clean: no cause" \
  sh -c "python3 -I '$TALLY' --causes --table '$TABLE' '$T/clean' | grep -q 'no failed scene: no issue to open'"
check "clean: a column the table lacks makes every picture no-reference" \
  sh -c "python3 -I '$TALLY' --table '$TABLE' --column nomali '$T/clean' | grep -q 'column nomali (not in the table: every scene no-reference): 33 scenes, no-reference 33'"

# faults: each verdict, then the pinned outputs
check "faults: table matches" same "$T/faults.table.expected" table "$T/faults"
for want in '^23 \[terrain\] <default> +gpu-fault ' '^25 \[refract\] <default> +hang ' \
            '^24 \[shadow\] <default> +gl-error ' '^22 \[jellyfish\] <default> +crash ' \
            '^18 \[buffer\] .*update-method=map +oom ' '^27 \[conditionals\] fragment-steps=5:vertex-steps=0 +fail ' \
            '^33 \[loop\] .* +not-run '; do
  check "faults: /$want/" grep -Eq "$want" "$T/faults.table.expected"
done
check "faults: terrain's picture black" grep -Eq '^23 .* black +3$' "$T/faults.table.expected"
check "faults: results row matches" same "$T/faults.results-row.expected" \
  tally --results-row "$T/faults"
check "faults: causes match" same "$T/faults.causes.expected" tally --causes "$T/faults"
check "faults: 6 causes" grep -q '): 6$' "$T/faults.causes.expected"
check "faults: the refusal is plan #309's" grep -q 'plan #309 owns these' "$T/faults.causes.expected"
check "faults: no address, login or UART in any output" \
  sh -c "! cat '$T'/faults.*.expected | grep -Eq '192\.0\.2\.|root@|/dev/tty'"
check "faults: the log does hold the address" grep -q '192\.0\.2\.7' "$T"/faults/22-jellyfish-default.log
check "faults: picture lines skip the scenes without a value" \
  test "$(tally --picture-lines "$T/faults" 2>/dev/null | grep -c '^mali | ')" -eq 28

# oom: the memory failures of the back end, GL_OUT_OF_MEMORY and the kernel
check "oom: table matches" same "$T/oom.table.expected" table "$T/oom"
check "oom: causes match" same "$T/oom.causes.expected" tally --causes "$T/oom"
for want in '^01 .* oom ' '^02 .* oom ' '^03 .* oom ' '^04 .* oom ' '^05 .* oom ' \
            '^06 .* gl-error ' '^07 .* fail '; do
  check "oom: /$want/" grep -Eq "$want" "$T/oom.table.expected"
done
check "oom-lib: table matches" same "$T/oom-lib.table.expected" table "$T/oom-lib"
check "oom-lib: the window buffer and the blend variant lines are oom" \
  grep -q 'not-run 31, oom 2;' "$T/oom-lib.table.expected"
check "oom: the OSAL refusal, the missing sample store, GL 0x505 and both kernel lines are oom" \
  grep -q 'oom 5, gl-error 1, fail 1;' "$T/oom.table.expected"
check "oom: the .kmsg line is the cause, its time stamp off" \
  grep -q 'oom: Out of memory: Killed process # ' "$T/oom.causes.expected"
check "oom: the .kmsg line is in the excerpt" \
  grep -q '^  > kmsg: Out of memory: Killed process 2841' "$T/oom.causes.expected"
check "oom: the .log kernel line's time stamp is off the cause" \
  grep -q 'oom: glmark2-es2-mal: page allocation failure' "$T/oom.causes.expected"
check "oom: GL 0x505 is no gl-error cause" \
  sh -c "! grep -q 'gl-error: .*0x505' '$T/oom.causes.expected'"
check "oom: GL 0x506 stays gl-error" grep -q 'gl-error: GL error 0x506 in glDrawArrays' "$T/oom.causes.expected"
check "oom: the OSAL refusal is not plan #309's" \
  sh -c "! awk -v n=1 '/^## Draft issue /{on = (\$4 == n)} on' '$T/oom.causes.expected' | grep -q 'plan #309'"
check "oom: the missing sample store is not plan #309's" \
  sh -c "! awk -v n=2 '/^## Draft issue /{on = (\$4 == n)} on' '$T/oom.causes.expected' | grep -q 'plan #309'"
check "oom: the draw refused line is still plan #309's" \
  sh -c "awk -v n=7 '/^## Draft issue /{on = (\$4 == n)} on' '$T/oom.causes.expected' | grep -q 'plan #309 owns these'"

# a refused program with the GL errors that follow it (0x501 at glGetAttribLocation,
# 0x502 at the draw, the NanoPC-T6's desktop blur and buffer scenes): the refusal is
# the cause, fail, as the runner's refused-draw; the GL errors are "also" and counted
mkdir -p "$WORK/refgl"
cp "$T/clean/env.txt" "$WORK/refgl/"
for ext in log status kmsg; do cp "$T/clean/01-build-use-vbo-false.$ext" "$WORK/refgl/"; done
sed -i 's/refused=0 first_refused=-/refused=2 first_refused=compile: online shaderc: the code generator refused this vertex shader: Mali(x)/' \
  "$WORK/refgl/01-build-use-vbo-false.log"
printf 'yakogl: GL error 0x501 in glGetAttribLocation\nyakogl: GL error 0x502 in current_drawable_program\n' >> "$WORK/refgl/01-build-use-vbo-false.log"
tally "$WORK/refgl" > "$WORK/refgl.txt" 2>&1
check "a refused program outranks the GL errors that follow it: fail, the refusal the cause" \
  sh -c "grep -q '^01 \[build\] use-vbo=false  *fail ' '$WORK/refgl.txt' &&
    grep -q '^scene \[build\] use-vbo=false: fail (fail: refused: compile: online shaderc: .*Mali(x)); also gl-error: GL error 0x501 in glGetAttribLocation, GL error 0x502 in current_drawable_program' '$WORK/refgl.txt'"
check "...and its GL error lines are still counted" grep -q 'scenes run 1 of 33; not-run 32, fail 1; GL error lines 2,' "$WORK/refgl.txt"

# runner-dir: a mali-glmark2-run.sh run directory, read directly
R="$T/runner-dir"
check "runner-dir: table matches" same "$T/runner-dir.table.expected" table "$R"
check "runner-dir: picture lines match" same "$T/runner-dir.picture-lines.expected" tally --picture-lines "$R"
check "runner-dir: results row matches" same "$T/runner-dir.results-row.expected" \
  tally --results-row "$R"
check "runner-dir: the runner's verdicts agree, exit 0" rc_is 0 tally "$R"
check "runner-dir: no disagreement on stderr" test ! -s "$WORK/err"
for want in '^18 .* oom ' '^22 .* crash ' '^23 .* crash ' '^24 .* gl-error ' '^25 .* gpu-fault '; do
  check "runner-dir: /$want/" grep -Eq "$want" "$T/runner-dir.table.expected"
done
check "runner-dir: gpu-fault, crash x2, oom, gl-error, 28 ok" \
  grep -q 'gpu-fault 1, crash 2, oom 1, gl-error 1, ok 28;' "$T/runner-dir.table.expected"
check "runner-dir: the kmsg line is counted" grep -Eq '^25 .* 3$' "$T/runner-dir.table.expected"
check "runner-dir: a crash after the exit line has no signal number invented" \
  grep -q 'crash: killed by a signal (number not recorded)' "$T/runner-dir.table.expected"
check "runner-dir: terrain's crash without an exit line is found by the tally" \
  grep -q 'crash: no yakogl-mali-exit line' "$T/runner-dir.table.expected"
check "runner-dir: 31 picture lines" test "$(tally --picture-lines "$R" 2>/dev/null | grep -c '^mali | ')" -eq 31
check "runner-dir: the run's own pictures.txt is the picture lines" \
  same <(grep '^mali | ' "$R/pictures.txt") tally --picture-lines "$R"
cp -r "$R" "$WORK/mismatch"
awk -F'\t' -v OFS='\t' 'NR == 20 { $3 = "gl-error" } { print }' "$R/scenes.tsv" >"$WORK/mismatch/scenes.tsv"
check "runner-dir: a differing verdict exits 3" rc_is 3 tally "$WORK/mismatch"
check "runner-dir: the scene and both verdicts on stderr" \
  grep -q 'scene \[buffer\] .*update-method=subdata: runner verdict gl-error, tally verdict ok' "$WORK/err"
check "runner-dir: the table is still printed" grep -q '^scenes run 33 of 33' "$WORK/out"
check "runner-dir: --allow-verdict-mismatch exits 0" rc_is 0 tally --allow-verdict-mismatch "$WORK/mismatch"
check "runner-dir: ... and still names it" \
  grep -q '^glmark2-mali-tally: allowed: scene .*runner verdict gl-error' "$WORK/err"
cp -r "$R" "$WORK/notrun"
awk -F'\t' -v OFS='\t' 'NR == 34 { $3 = "not-run"; $4 = $5 = $6 = $7 = "-" } { print }' "$R/scenes.tsv" >"$WORK/notrun/scenes.tsv"
check "runner-dir: a not-run scene gives no disagreement" rc_is 0 tally "$WORK/notrun"
check "runner-dir: ... and the table says not-run" grep -Eq '^33 .* not-run ' "$WORK/out"
cp -r "$R" "$WORK/badrow"
sed -i '2s/^build:use-vbo=false/nosuch:scene/' "$WORK/badrow/scenes.tsv"
check "runner-dir: an unknown scene exits 1" rc_is 1 tally "$WORK/badrow"

# --baseline: the per-scene move from a baseline run, --forward-only the exit status
check "baseline: default output is unchanged without it" \
  same "$T/faults.table.expected" table "$T/faults"
check "baseline: faults -> clean, every failed scene moved forward, exit 0 with --forward-only" \
  rc_is 0 tally --baseline "$T/faults" --forward-only "$T/clean"
check "baseline: summary 33 clean (was 25), 8 forward, 0 back" \
  grep -q '^delta: 33 clean (was 25), 8 moved forward, 0 moved back$' "$WORK/out"
check "baseline: a missing scene becomes clean" \
  grep -q '^delta \[loop\] .*: missing -> clean$' "$WORK/out"
check "baseline: a crash becomes clean" \
  grep -q '^delta \[jellyfish\] <default>: crash -> clean$' "$WORK/out"
check "baseline: a refusal becomes clean" \
  grep -q '^delta \[conditionals\] .*: refused -> clean$' "$WORK/out"
check "baseline: the table is printed first" \
  sh -c "head -1 '$WORK/out' | grep -q '^glmark2-mali-tally: build ' && sed -n 2p '$WORK/out' | grep -q '^run clean'"
check "baseline: clean -> faults moved back, plain exit 0" \
  rc_is 0 tally --baseline "$T/clean" "$T/faults"
check "baseline: summary 25 clean (was 33), 0 forward, 8 back" \
  grep -q '^delta: 25 clean (was 33), 0 moved forward, 8 moved back$' "$WORK/out"
check "baseline: clean -> not-run is back, named missing" \
  grep -q '^delta \[loop\] .*: clean -> missing$' "$WORK/out"
check "baseline: --forward-only exits 4 when a scene moved back" \
  rc_is 4 tally --baseline "$T/clean" --forward-only "$T/faults"
check "baseline: the table is still printed on exit 4" grep -q '^scenes run ' "$WORK/out"
check "baseline: the same run moves nothing, exit 0" \
  rc_is 0 tally --baseline "$T/clean" --forward-only "$T/clean"
check "baseline: ... summary 33 clean (was 33), 0 forward, 0 back" \
  grep -q '^delta: 33 clean (was 33), 0 moved forward, 0 moved back$' "$WORK/out"
check "baseline: a scene's frame time change on both runs is shown" \
  sh -c "! grep -q '^delta .*ms ' '$WORK/out'"
cp -r "$T/clean" "$WORK/slower"
sed -i 's/FrameTime: [0-9.]* ms/FrameTime: 9.99 ms/' "$WORK/slower/01-build-use-vbo-false.log"
check "baseline: a frame time change without a move is a delta line, exit 0" \
  rc_is 0 tally --baseline "$T/clean" --forward-only "$WORK/slower"
check "baseline: ... 'ms A -> B'" grep -Eq '^delta \[build\] use-vbo=false: clean -> clean; ms [0-9.]+ -> 9.99$' "$WORK/out"
cp -r "$T/clean" "$WORK/gone"
rm -f "$WORK"/gone/33-*
check "baseline: a scene without files is missing; clean -> missing is back, exit 4" \
  rc_is 4 tally --baseline "$T/clean" --forward-only "$WORK/gone"
check "baseline: ... named" grep -q '^delta \[loop\] .*: clean -> missing$' "$WORK/out"
check "baseline: a runner directory is a baseline too" \
  rc_is 0 tally --baseline "$T/runner-dir" --forward-only "$T/clean"
check "baseline: another output mode keeps its stdout, the delta on stderr" \
  sh -c "python3 -I '$TALLY' --table '$TABLE' --baseline '$T/faults' --picture-lines '$T/clean' 2>'$WORK/derr' | cmp -s - '$T/clean.picture-lines.expected' && grep -q '^delta: 33 clean (was 25)' '$WORK/derr'"
check "baseline: --forward-only without --baseline is usage, exit 2" rc_is 2 tally --forward-only "$T/clean"
check "baseline: a missing baseline directory exits 1" rc_is 1 tally --baseline "$T/nope" "$T/clean"
check "baseline: --baseline needs a value" rc_is 2 tally --baseline

# --host-verdicts: the host's compile prediction against the board's verdict per scene
HV="$T/../glmark2-mali-tally-forecast.verdicts.txt"
FC="$T/../glmark2-mali-tally-forecast"
check "forecast: without the option the output is unchanged" \
  same "$T/faults.table.expected" table "$T/faults"
check "forecast: faults run, table and forecast lines match" \
  same "$FC.faults.expected" table --host-verdicts "$HV" "$T/faults"
check "forecast: the default table comes first, unchanged" \
  sh -c "head -n \$(wc -l < '$T/faults.table.expected') '$FC.faults.expected' | cmp -s - '$T/faults.table.expected'"
check "forecast: faults, summary 8 clean, 3 refused, 22 without a line, 6 flagged" \
  grep -q '^forecast: host predicts 8 clean, 3 refused, 22 without a line; 6 flagged$' "$FC.faults.expected"
check "forecast: predicted clean, board failing is flagged (terrain gpu-fault)" \
  grep -q '^forecast \[terrain\] <default>: host clean; board gpu-fault; FLAG predicted clean, board failing' "$FC.faults.expected"
check "forecast: predicted refused, board failing is consistent, no flag" \
  grep -Eq '^forecast \[conditionals\] fragment-steps=5:vertex-steps=0: host refused: fs 6c61: .*; board fail$' "$FC.faults.expected"
check "forecast: predicted refused, board clean is a stale fixture (ideas)" \
  grep -q '^forecast \[ideas\] speed=duration: host refused: vs 51b2: .*FLAG predicted refused, board clean (a stale fixture)' "$FC.faults.expected"
check "forecast: a scene without a line has no prediction and no flag" \
  grep -q '^forecast \[buffer\] .*update-method=map: host no prediction; board oom$' "$FC.faults.expected"
check "forecast: clean run, only the three refused scenes are stale" \
  same "$FC.clean.expected" table --host-verdicts "$HV" "$T/clean"
check "forecast: clean run, 3 flagged" \
  grep -q '^forecast: host predicts 8 clean, 3 refused, 22 without a line; 3 flagged$' "$FC.clean.expected"
check "forecast: flags alone exit 0 without --strict" rc_is 0 tally --host-verdicts "$HV" "$T/faults"
check "forecast: --strict exits 5 when a scene is flagged" rc_is 5 tally --host-verdicts "$HV" --strict "$T/faults"
check "forecast: --strict still prints the table and forecast" grep -q '^forecast: host predicts ' "$WORK/out"
check "forecast: --strict exits 0 when nothing is flagged" rc_is 0 tally --host-verdicts "$T/../glmark2-mali-tally-forecast.ok.txt" --strict "$T/clean"
check "forecast: --strict without --host-verdicts is usage, exit 2" rc_is 2 tally --strict "$T/clean"
check "forecast: another output mode keeps its stdout, the forecast on stderr" \
  sh -c "python3 -I '$TALLY' --table '$TABLE' --host-verdicts '$HV' --picture-lines '$T/clean' 2>'$WORK/ferr' | cmp -s - '$T/clean.picture-lines.expected' && grep -q '^forecast: host predicts 8 clean' '$WORK/ferr'"
printf '0 nosuch:scene vs aaaa: ok\n' >"$WORK/hv-unknown.txt"
check "forecast: an unknown scene exits 1" rc_is 1 tally --host-verdicts "$WORK/hv-unknown.txt" "$T/clean"
printf 'not a verdict line\n' >"$WORK/hv-bad.txt"
check "forecast: a malformed line exits 1" rc_is 1 tally --host-verdicts "$WORK/hv-bad.txt" "$T/clean"
check "forecast: a missing file exits 1" rc_is 1 tally --host-verdicts "$T/nope.txt" "$T/clean"
check "forecast: --host-verdicts needs a value" rc_is 2 tally --host-verdicts

# --compare: per-scene movement against an earlier record (compare/old: build ok, jellyfish crash,
# terrain ok, shadow gl-error; compare/new: build ok, jellyfish ok, terrain gpu-fault, shadow ok)
CMP="$T/compare"
check "compare: without the option the output is unchanged" \
  same "$T/faults.table.expected" table "$T/faults"
check "compare: table and compare lines match" \
  same "$T/compare.table.expected" table --compare "$CMP/old" "$CMP/new"
check "compare: exit 0 although a scene moved back" rc_is 0 tally --compare "$CMP/old" "$CMP/new"
check "compare: a crash that runs is forward" \
  grep -q '^compare \[jellyfish\] <default>: crash -> ok; forward$' "$WORK/out"
check "compare: a clean scene that faults is back" \
  grep -q '^compare \[terrain\] <default>: ok -> gpu-fault; back$' "$WORK/out"
check "compare: a scene that stays ok is unchanged" \
  grep -q '^compare \[build\] use-vbo=false: ok -> ok; unchanged$' "$WORK/out"
check "compare: 33 scene lines" test "$(grep -c '^compare \[' "$WORK/out")" -eq 33
check "compare: totals" \
  grep -q '^compare: clean scenes 2 -> 3; GL error lines 4 -> 0; moved forward 2, back 1, unchanged 30$' "$WORK/out"
check "compare: another output mode keeps its stdout, the lines on stderr" \
  sh -c "python3 -I '$TALLY' --table '$TABLE' --compare '$CMP/old' --causes '$CMP/new' 2>'$WORK/cerr' | cmp -s - '$T/compare.causes.expected' && grep -q '^compare: clean scenes 2 -> 3' '$WORK/cerr'"
check "compare: a missing earlier directory exits 1" rc_is 1 tally --compare "$T/nope" "$CMP/new"
check "compare: --compare needs a value" rc_is 2 tally --compare

# malformed input exits 1, usage 2
for m in log status kmsg; do
  check "malformed-$m exits 1" rc_is 1 tally "$T/malformed-$m"
  check "malformed-$m names it" grep -q 'malformed: ' "$WORK/err"
done
check "missing run directory exits 1" rc_is 1 tally "$T/nope"
check "no run directory: usage, exit 2" rc_is 2 tally
check "unknown option: usage, exit 2" rc_is 2 tally --nope "$T/clean"

echo "glmark2-mali-tally-selftest: $ok passed, $bad failed"
[ "$bad" -eq 0 ]
