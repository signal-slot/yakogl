<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR HWPerf drain log decoder

`decode.py` turns the PowerVR HWPerf drain's console lines (an AM62P board
log with `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y`) into one table a drain: per
kick lane the task count, the total and mean GPU time and the total and mean
kick-to-start time, in microseconds. Python 3, standard library only.

```
tools/pvr-hwperf/decode.py [--core-mhz MHZ] [--open-questions] console.log
tools/pvr-hwperf/decode.py < console.log
sh tools/pvr-hwperf/decode_selftest.sh    # self-test, exits 0 when it passes
```

`--open-questions` adds a block after the tables that answers the two open
questions of `docs/notes/am62p-slow-terrain.md` from one log, one verdict a
question (details in `docs/notes/pvr-hwperf.md`, "Open questions from one
log"):

```
Q1: <wait-for-previous|fw-held|mixed|insufficient data>: ...
Q2: frame <n>: <cause1|cause2|insufficient data>: ...     (one per re-posted frame)
```

It needs the kick lines with `post_ns`, `start_ns` and `end_ns`, and the
glmark2 per-frame markers for Q2. Without the option the output is unchanged.

Each Q2 line says whether the kick that signals the waited fence was running
at the re-post (the fence was late; the re-post did not unblock it), idle (not
started; the re-post came first) or finished, and `Q2 summary:` counts each.
Older drivers printed only a drain's first 80 kick lines. A drain with exactly
80 kick lines and more tasks lost kicks: the drain table warns, Q1 is
`insufficient data` or `lower bound:`, and the Q2 lines of that frame start
`lower bound` or `insufficient data`. A current driver prints a line for every
completed task, so its logs get no such warning.

`--core-mhz` is the GPU core clock (default 800, `PVR_CORE_CLOCK_HZ`,
`driver/src/pvr_fw_boot.c:283`). The microseconds are recomputed from the raw
ticks at that clock (1 tick = 256 core clocks, `CLOCKS_PER_TICK` and
`ticks_to_ns`, `driver/rust/src/gpu/pvr/hwperf.rs:709-720`). The log's own
`*_ns` fields were printed at the clock the driver passed; when they do not
match `--core-mhz` the drain gets a `note:` with the clock they imply.
The exit status is 1 when the log holds no drain line.

## The line format it reads

`hwperf::drain_log` (`driver/rust/src/gpu/pvr/hwperf.rs:865`) prints the lines
through `km_log!`. `pvr_fw_hwperf_drain` (`driver/src/pvr_fw_boot.c:456`)
calls it, and the C hook `km_log` (`driver/src/pvr_fw_boot.c:118-142`)
passes each line to Zephyr's `LOG_INF` / `LOG_WRN`. On the console each line
therefore has a log prefix such as `[00:00:03.932,511] <inf> gpu_pvr: `. The
decoder finds the text anywhere in a line and drops colour codes and `\r`.

- Totals, one a drain (`hwperf.rs:875`):
  `pvr-hwperf: from=<b> widx=<b> wrap=<b> size=<b> fw_drops=<n> packets=<n>
  dropped=<n> other=<n> tasks=<n> unmatched=<n> open=<n> overflow=<n>
  span_ticks=<t> span_ns=<ns> busy_ticks=<t> busy_ns=<ns> busy_open_ns=<ns>
  busy_cut=<n> err=<Rust Debug: None or Some(...)>` (`TotalsLine`). The four
  `busy_` fields are in newer logs only; a line without them decodes as before.
- Lane, after its totals line (`hwperf.rs:901`). TA and 3D always appear,
  the others only when they ran:
  `pvr-hwperf lane=<ta|3d|3dspm|3dtq|cdm|tla|tdm> tasks=<n> gpu_ticks=<t>
  gpu_ns=<ns> k2s_n=<n> k2s_ticks=<t> k2s_ns=<ns>`. The lane names are
  `hwperf::Lane::name` (`hwperf.rs:514`). The table names the engine of each:
  ta geometry, 3d fragment, 3dspm partial render, 3dtq 3D transfer, cdm
  compute, tla TLA, tdm transfer.
- HWPerf off (`hwperf.rs:867`, `Wrn`):
  `pvr-hwperf: off (no buffer; CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF)`.
- gl_test case 216's block markers (`driver/tools/pvrlab/gl_test.c:20590`
  and `:20617`): `pvr-hwperf-case216: begin` / `end`. The first drain in a
  block only moves the start mark (it covers boot and warm-up). Each later
  one is labelled "measured".

- Kick, after the lanes (`pvr-hwperf-k2s:` source line first), only when the
  drain was given a join (`yd_pvr_hwperf_drain_join`), one a completed task in
  finish order, however many the drain holds (older drivers: the first 80):
  `pvr-hwperf kick seq=<n> lane=<name> src=<ref|fb|none>
  k2s_ns=<ns> gpu_ns=<ns> post_ns=<ns|none> start_ns=<ns> end_ns=<ns>
  [ufo_fail=<n>] ctx=<0xN|none>` (`KickLine`, `hwperf.rs`). `post_ns` is the kick's CPU post
  time on the packets' clock (through the clock pair), `none` when the post
  ring has no time for it. `start_ns` and `end_ns` (newer logs) are the task's
  start and finish from the drain's first packet, on the firmware's clock.
  `ufo_fail` (newer logs) is how many times the firmware checked this kick's
  fences, found them unmet and retried, before the task started (`Task::ufo_fail`:
  the UFO `CHECK_FAIL` and `PRCHECK_FAIL` packets of the kick's
  `ui32ExtJobRef` on the lane's data master); it is left out when the drain
  read no UFO packet at all, so `ufo_fail=0` means checked and met. `ctx`
  (newer logs) is the GL context that submitted the kick (`Task::ctx`: the
  library's context number, its pool slot plus one), `0x0` for a kick that
  named none, `none` when the post ring has no entry for it. A kick
  line without `post_ns` (an older log) is ignored.

  `seq` is a render kick's number on the `ta`, `3d` and `3dspm` lanes only. A
  transfer job (`3dtq`, `tla`, `tdm`) carries the transfer context's own job
  number, so one `seq` can name both. The driver records no post time for
  transfer jobs: their lines are `src=fb` or `none`, `post_ns=none` and
  `ctx=none` (not known). In a log of an older driver a transfer line with
  `src=ref`, a `post_ns` or a `ctx` took them from the render kick of the same
  number; do not read them as its own.

- glmark2 frame markers, from the glmark2 sample built with its HWPerf knob
  (`driver/samples/zephyr/glmark2`, `GM_HWPERF`), one pair a frame (frame 0
  is the scene's first): `glmark2-hwperf: <scene> frame <n>: reposts +<r>
  (total <t>): drain begin` and `glmark2-hwperf: <scene> frame <n>: drain end
  (widx <w>)`. `reposts +r` is how many 20 ms re-posts that frame made.

`k2s` (kick to start) runs from the firmware's last `FW_BGSTART` before the
task's start to that start (`Task::kick_to_start_ticks`, `hwperf.rs:555`).

## The busy line

When the totals line has the `busy_` fields, the drain prints one more line
under `span`: `busy X us (union of the tasks over all lanes), lane sum Y us:
Z us on more than one lane at once`. Busy is the time at least one task ran
on any lane. The lane sum adds each lane's GPU time, so two tasks at once (an
application's TA beside a UI's 3D) are in it twice; `Z` is that shared time,
the lane sum less the busy time of the finished tasks. A task still running
at the drain is counted in busy up to the drain's last packet, and a second
line says how much that adds (`busy_open_ns`, as logged). `busy_cut` above 0
is a `warning:`: the busy time may be off (stamps out of order, or more
separate stretches than the drain holds; `hwperf::BUSY_SLOTS`).

## The post-time columns

When a drain has kick lines with `post_ns`, the table of that drain ends with
one row a kick: `seq`, `lane`, `src`, `post_us` (the post time, `-` for
`none`), `post_to_start_us` and `gpu_us`, then `start_us` and `end_us` when
the lines carry `start_ns` and `end_ns`. **Post-to-start** is the time from
the CPU posting the kick to the GPU starting it. With `src=ref` the log's
`k2s_ns` is exactly that (it runs from the kick's own post to its start), so
the column shows it. With `src=fb` (no usable post time) `k2s_ns` runs from
the firmware's last `FW_BGSTART` instead, so the column shows `-`. Last, one
summary line a drain: `post-to-start: N of M kicks, mean X us a kick, sum Y
us`, over the `src=ref` kicks. The sum is the frame's total when the drain is
one frame (gl_test case 216 drains once a frame). When the drain had more
tasks than kick lines (an older driver's 80, or lines the console lost), a
`note:` says the sum covers only those. A log
with no kick lines, or kick lines without `post_ns`, decodes as before.

## The per-kick intervals

After that, the same kick lines once more, one row a kick: the `ta` and `3d`
lines of one `seq` joined (`seq` 0 and the other lanes are left out).

- `post_us`: the kick's post time (`post_ns`).
- `post_to_post_us`: this kick's post less the post of the kick before it
  (`seq - 1`); `-` when that kick has no line with a post time in the drain.
  Both posts are CPU counter readings put on one scale by the same clock
  pair, so the interval is CPU time: what the host spent from one post to
  the next.
- `post_to_geom_us`: the `ta` line's `k2s_ns` (`src=ref` only): post to
  geometry start.
- `geom_us`, `frag_us`: the two lines' `gpu_ns`.
- `geom_to_frag_us`: the `3d` line's `k2s_ns` less the `ta` line's `k2s_ns`
  and `gpu_ns`: geometry end to fragment start. Both lines must be
  `src=ref`.

Three summary lines follow: `post-to-post`, `post-to-geom-start` and
`geom-end-to-frag-start`, each `N of M kicks, mean, min, max` (post-to-post
also its sum). The post is on the CPU's clock and the starts are on the
firmware's packet stamp; `docs/notes/pvr-hwperf.md` ("The post time on the
kick lines") says what that means for the two intervals that mix them.

## The gaps per kick

Then, for the same kick lines in log order, one row a line: `seq`, `lane`,
`src`, and

- `post_to_start_us`: as above (`src=ref` only).
- `start_minus_prev_end_us`: S(N) - E(N-1), the line's `start_ns` less the
  `end_ns` of the line before it on the same lane in the drain (kick lines
  come in finish order, and a lane runs one task at a time). `-` for the
  lane's first line in the drain, or when a line has no `start_ns`/`end_ns`.
  Negative values keep their sign. Small next to a large post-to-start, the
  lane was busy with the kick before; large, the lane stood idle while the
  kick waited.
- `ufo_fail`: the line's `ufo_fail`, `-` when the line has none.

A summary line per lane, `start-minus-prev-end <lane>: N of M kicks, mean,
min, max`, and one for the drain, `ufo_fail: X failed checks over M kick
lines, K with at least one` (or `ufo_fail: not on the kick lines` when no
line carries the field).

## The GL contexts

When a drain's kick lines carry `ctx`, a last table `per GL context` has one
row per context: `ctx` (`-` for the lines without the field), `tasks` (kick
lines), `ta_n` and `ta_gpu_us`, `3d_n` and `3d_gpu_us`, `other_gpu_us` (the
other lanes together) and `busy_us`, the union of the context's lines'
`start_ns`..`end_ns`, so its own TA and 3D at once count once. A line without
`start_ns`/`end_ns` is left out of `busy_us`, and a note says how many. Two
contexts' busy times can overlap each other: their sum is not the drain's
busy time. Like the other kick tables it covers only the printed kick lines.

## The glmark2 frames

A drain between a pair of `glmark2-hwperf:` markers ends with one line
`glmark2 frame: <scene> frame <n>, reposts +<r> (total <t>), <k> kick lines,
post-to-start max X us, start-minus-prev-end max Y us, ufo_fail Z` (`-` where
no kick line had the value). After the last drain, a list `glmark2 frames
(between glmark2-hwperf: markers):` has one row a frame (scene, frame,
re-posts, the drain number, kick lines, the same maxima and the `ufo_fail`
sum) and a last line `F frames, R with a re-post, P re-posts`. A frame whose
end marker is missing is a `warning:`. The drain's own label is as before.

## What the log does not hold

A drain without a join (`drain_log`) prints lane totals only, and the lane
table comes from those totals: the `gpu_max_us` column prints `-`, and each
drain says `job refs: none in the log`. The per-task rows (`seq` is the kick's
`ui32ExtJobRef`) come only from the kick lines of a joined drain.

A task still running at the drain has no kick line; the totals line counts it
(`open`, and `overflow` for a start beyond the four a lane can hold). A task
cut in two by the buffer's wrap has none either (`open` and `unmatched`).

A drain also gets a `warning:` when packets were lost (`fw_drops`,
`dropped`), when the reader stopped (`err` not `None`), when tasks are
unpaired (`unmatched`, `open`, `overflow`), or when the lane tasks do not add
up to the totals line's `tasks`.

## The self-test

`tools/testdata/pvr-hwperf/fixture.log` is written by hand in the format
above and is not a board capture. It has a case-216 block with a warm-up and
a measured drain (lanes ta, 3d, tdm; one `\r` line), an unmarked drain with
drops, a reader error, unpaired tasks and `*_ns` at 720 MHz, a coloured `off`
line, a stray lane line, a drain of kick lines with `post_ns` (one line a kick,
with `none` and `src=fb` among them), a drain whose kicks have a `ta` and
a `3d` line each, and a drain with the `busy_` fields and `start_ns`/`end_ns`
(a TA inside the previous kick's 3D, and a 3D still running at the drain),
two glmark2 frames between their markers whose kick lines carry
`ufo_fail` (one frame with a re-post), and a drain whose kick lines carry
`ctx` (two contexts, one TA inside the other context's 3D, and a kick with
`ctx=none`). The self-test also cuts the log down to
the lines of the older format, and checks one kick line without `post_ns`:
neither prints a kick table. It checks a negative start-minus-prev-end, a
`ufo_fail` that is not a number and a frame with no end marker on a short
log of its own, and the per-context table's other-lane column, a line
without `ctx` or without a span and a `ctx` that is not `0x<hex>` or `none`
on another. It decodes `q2-running.log`, `q2-idle.log` and `q2-capped.log`
(fence kick running or idle at the re-post, and a drain that hit an older
driver's 80-kick cap). It writes a log of its own with more than 80 kick lines
a drain, which gets no cap warning. `decode_selftest.sh` compares the decoder's
output with `tools/testdata/pvr-hwperf/expected.txt` (its `# SPDX-` lines
aside; `expected-open.txt` is the same with `--open-questions`), reads the log from stdin as well, checks `--core-mhz 720`, the busy
line and the `busy_cut` warning, and checks the exit status of a log with no
drain. The gate runs it as a tools row
(`tools/check_selftests.py`). The fixture and the expected table live under
`tools/testdata/`.
