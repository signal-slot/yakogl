<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D: starting the waiting job without the CPU in a wait (study and design)

> Sections (a) to (f) are the first study, at `83c00813`: their line numbers
> are that tree's, and the function names still hold. What they recommended,
> `kick_pending_look`, was built and gave no gain on terrain
> (`pi4-terrain-board-jobs.md`, "Pending-job look"). Section (g) is the
> design that follows from the slices
> `tools/cts/log/2027-01-01-pi4-glmark2-5378294b-arms/` and
> `tools/cts/log/2027-01-01-pi4-glmark2-ad3996d3-arms/`: the interrupt starts
> the parked job.

Candidate 2 of `pi4-terrain-cpu-left.md`: on the Pi 4 a job submitted while
another runs waits in a slot, and starts only when the CPU next looks. This
note answers where, whether an interrupt could start it, which entry points
could look cheaply, whether that is exact, what it gains on terrain and what a
board record must show. Code is cited at `83c00813` (the tip this was written
on); no code was changed and no board was used. Figures are those of
`pi4-slow-terrain.md` (terrain 34.776 ms a frame at `e07d066a`, 8.003 jobs a
frame, `wait.ns` 28.38 ms a frame) and `pi4-terrain-cpu-left.md`.

**Result.** The start is already a single function (`start_pending`) and the
look that triggers it already exists as an OSAL op the back end calls (`completed`,
`z_completed`), so the hook needs **no OSAL change**: a call to
`completed()` from the V3D back end's draw, clear and flush paths, only while a
job is outstanding. It is exact (same job, same order, same fences). The gain
is the part of the GPU's idle time between a short job's end and the next
look: 0.4 to 1.6 ms a terrain frame, estimated here; the measurement
afterwards found none of it, because terrain's draws already looked often
enough. The idle time that is left falls in a CPU stretch with no look at all,
which no hook in the draw path reaches: section (g). One
correction to the ranking note: the record value that confirms it is **not**
the sum of `idle` (see (e)).

## (a) Where a pending job is started today

A job is pending from `z_submit` finding one in flight until `start_pending`
runs. Created: `src/osal/zephyr_v3d.c:1395-1412` (`s.pending = true` at `:1412`,
the kick copied to `s.pend_kick`; the check is `s.inflight`, which stays set
until the CPU *looks*, not until the GPU is done). Started: only by
`start_pending` (`:1466-1478`), which calls `start_job` (`:1422`; the tile-state
`memset` at `:1431`, `v3d_submit_bin` at `:1457`). Every caller of
`start_pending`:

| call site | reached from | when |
|---|---|---|
| `zephyr_v3d.c:1316` end of `finish_inflight` | below | the job in flight has ended (FRDONE seen), its clean and queued TFU jobs run, fence completed |
| `zephyr_v3d.c:1215` end of `bin_finish`' failure branch | `finish_inflight` | a binning failure, after recovery |

So the real question is who calls `finish_inflight` (`:1254`):

| caller | line | trigger | blocks? |
|---|---|---|---|
| `z_wait` | `:1514`, `:1521` | the back end's `wait_job` (`src/v3d/backend.rs:3147`): `wait_queued` in `flush_job` (`backend.rs:3018`), `wait_in_flight` (swap, readbacks, settles), `rt_tfu_settle` (`:2542-2551`) | yes, until FRDONE (timeout 0 only polls) |
| `z_completed` | `:1486-1487` | the back end's `fence_done` (`backend.rs:3176`): `holder` (`:3119`), `rt_tfu_settle`, `v3d_kick_pending` (`:7099-7107`, GL core's `backend::kick_pending`) | no: only when `inflight_ready()` (`:1228`) sees FRDONE |
| `z_submit` | `:1395-1396` | one already pending: the running job is finished first | yes |
| `poll_completed` | `:395-398` | `poll_and_drain` (`:404`), from `z_gpu_alloc` only when frees are held (`:423-424`) and from every `z_gpu_free` (`:467`) | no (poll form, `finish_inflight(true)`) |
| `finish_all` | `:1322-1326` | `osal_v3d_tfu` (`:1344`), `z_gpu_alloc` out of memory (`:430`) | yes |

Between those, nothing looks. In terrain a job is one draw (8 jobs a frame),
and the order of events for job K (`flush_job`, `backend.rs:2935-3019`) is:
record K; `wait_queued` waits K-2, which makes the OSAL start K-1 from
`finish_inflight`; `z_submit(K)` finds K-1 in flight and parks K; then the CPU
records K+1. K-1 ends somewhere in that recording; K starts only at the
`wait_queued` of K+1's flush, i.e. after K+1 is recorded (0.1 to 0.4 ms on
the board, `pi4-terrain-cpu-left.md`). `gpu_free` reaches `poll_completed`
too, but the draw path frees little (terrain: the per-draw frees go through
the back end's arenas, not `gpu_free`; this was not counted, see Limits).

## (b) Is there an interrupt path?

Partly, and it is not the one that matters. `v3d_isr` (`:1010`) is connected
at init (`IRQ_CONNECT`, `:261-262`) and the mask holds only
`V3D_BIN_IRQS` = FLDONE | OUTOMEM (`:170`, unmasked in `start_job`, `:1456`).
On FLDONE it starts the *render* of the job whose bin just ended
(`v3d_submit_render`, `:1048`): so the binner-to-renderer hand-off needs no
CPU. It deliberately never completes a fence: "FRDONE, the TMU clean and the
fence stay in `finish_inflight` (the frees rule, `v3d_frees.h`)" (comment
`:1002-1008`). FRDONE is not unmasked and the code says "FRDONE has no
interrupt" (`:1273`; `v3d-wait-poll.md` section 2.4, which also notes the
status bit exists, `v3d_regs.h:258`). The reasons this is not used, as the code
and `v3d-wait-poll.md` section 5 item 2 give them:

1. What follows FRDONE is not ISR-safe: the TMU/L2T clean spins
   (`v3d_caches_clean`, `:1302`), `tfu_queue_run` runs TFU jobs with a busy
   spin (`:1311`, `tfu_now`), `complete` runs `drain()` (frees, allocator
   state), and `start_job` does a `memset` of up to 30 KB of non-cacheable
   memory (`:1431`). All of it would sit in interrupt context or move to a
   deferred thread.
2. `finish_inflight` and `start_pending` are thread-context code with no
   lock against the ISR except the `irq_lock` inside `bin_finish` (`:1167`).
   An FRDONE ISR would race with `z_wait`'s `finish_inflight` on
   `s.inflight`, `s.pending` and the fence state.
3. The hang bound and `recover` need the CPU looking.

What would be possible is a *minimal* FRDONE ISR that only starts the pending
job's bin (the registers are the same as `start_job`), leaving the clean,
TFU and fence to the thread. It cannot do that exactly: the TMU clean must run
before the next job (it is part of the previous job's end, and a queued TFU
job must run in the idle GPU between them, `:1311`), and the memset must come
first. So an ISR start would have to reorder them or do them in the ISR. That
is the "medium" risk of `v3d-wait-poll.md`; the polled hook below needs none
of it. An interrupt remains the only way to start with the CPU in a long
non-OSAL loop (a CPU mipmap filter, `texImage`), where no entry point is
called. This study said terrain has no such loop after the mark fix. That
stopped being true with `ad3996d3c`: a window's swap no longer waits for the
job before the window's draw, so that job ends inside the swap's copy to the
screen, which is such a loop. Section (g) answers the three reasons above.

## (c) Entry points for a "kick pending" hook

The hook is `completed()`: `z_completed` (`:1482-1489`) reads two registers
when a job is in flight and its binner is done (`inflight_ready`, `:1228`:
core and hub `INT_STS`; one register, hub, while binning), none when nothing
is in flight, and then `finish_inflight(false)`, which does not wait (FRDONE is
up) but does the clean, the queued TFU jobs, the fence, `drain()` and
`start_pending` (the next job's `memset` and bin start). A read is a
non-cacheable device access; its cost on the Pi 4 was not measured; at 0.5 to
1 us 24 calls a frame (3 entry points x 8 jobs) cost 0.01 to 0.03 ms. The
calls that do finish a job cost what the same finish costs in a wait today
(10 to 60 us, `v3d-wait-poll.md` section 4) plus `memset`; they move that CPU
time from inside a wait into the recording.

Where to put it, cheapest and least conflicting first:

1. **`z_submit`, before `if (s.pending)` (`:1395`)**: poll once
   (`if (s.inflight && inflight_ready()) finish_inflight(false)`). Exactly
   the case where K-1 has already ended when K is submitted: K then starts at
   once and is not parked. One register pair a submit (8 a frame). Needs an
   OSAL edit (`src/osal/**`), and `tools/check.sh` has no host build of
   `zephyr_v3d.c` (`:2807-2823` build only its headers), so no host test.
2. **In the V3D back end, around the recording** (no OSAL edit, no
   `src/gl` edit): `if g.in_flight.is_some() { fence_done(...) }`, i.e. one
   call to the `completed` op, at the top of `draw_in_job`
   (`src/v3d/backend.rs:6130`), of the clear path
   (`backend.rs:6898-6910`, the `begin_job` there) and of `begin_job`
   (`:2654`). That is every point where terrain's recording passes: the GL
   entry points `glBindFramebuffer` (`src/gl/framebuffer.rs:1909`), `glClear`
   (`src/gl/state.rs:445`) and `glDrawArrays` (`src/gl/draw.rs:5294`) reach the
   back end through `v3d_draw` (`backend.rs:6675`), the clear path and
   `flush_job`, so the back end sees them with no `src/gl` change. Per call:
   a function-pointer call and the register pair. A hook in `src/gl/*`
   itself would reach every back end (PowerVR and Mali have other
   `completed`s with other costs, e.g. a fence read through the firmware) and
   conflicts with the items editing `src/gl/draw.rs` and
   `src/gl/framebuffer.rs`; do not.
3. Per-call placement inside a draw (not just at its start) buys little: the
   gain is the lag between a job's end and the *next* look, and with calls
   at 8 draws and 8 flushes a frame the longest unlooked stretch inside one
   job's recording is the part after its last call (the state emit, 6.5 us a
   job, and the draw's texture setup, 5.3 us, `pi4-terrain-cpu-left.md`
   candidate 4): tens of microseconds, not the 0.1 to 0.4 ms of recording.

**Reentrancy and locking the OSAL requires.** There is no mutex or
`k_spin`: the OSAL's calls (`z_submit`, `z_wait`, `z_completed`,
`osal_v3d_tfu`, `z_gpu_alloc`, `z_gpu_free`) run in the one application
thread; only `v3d_isr` is asynchronous, and it touches `bin_pending`,
`bin_rc`, `s.ov`, `s.bin`, `if_c_fldone`, `if_c_render` and the render
registers (`:1010-1056`) and never `s.inflight`, `s.pending` or a fence. The
hook must therefore:

- be called only from that thread, never from the ISR or a callback;
- not be called from inside a back-end sequence that has half-updated
  `g.queued` / `g.in_flight` (`flush_job` between `wait_queued` and
  `submit_job`): `finish_inflight` completes a fence, and `fence_done` users
  re-read `g.in_flight`'s fence (the back end only keeps the two fences, it
  does not reorder on completion, so a call at the *top* of a function is
  safe);
- not hold an `irq_lock` over the call (`bin_finish` takes one itself and
  spins `k_busy_wait(10)` inside its loop, `:1220`; `z_completed` avoids
  that loop because it enters `finish_inflight` only when `inflight_ready()`
  is true, and `inflight_ready` is true during binning only for a fault or the
  hang bound);
- leave the TFU rule alone: `osal_v3d_tfu` still starts with `finish_all`
  (`:1344`), and a queued TFU job (`tfu_queue_run`, `:1311`) now runs in the
  hook's call rather than in the next wait, so a call that finishes a job
  with TFU jobs behind it blocks for their run (806 to 114 us each for
  terrain's chains, `pi4-slow-terrain.md`; 2.64 ms a frame in all). That
  time is GPU time that had to elapse, but the recording is late by it: it
  is the one way the hook can cost frame time (below).

## (d) Is it exact?

Same job, same order, same results; what changes is when.

- Order: jobs run one at a time in submit order (`start_pending` starts only
  `s.pend_kick`, the next job; there is one pending slot, `:1395`), the
  render still follows from the ISR at FLDONE, the clean and TFU jobs still
  run between the render and the next bin (`:1302-1311`, then `:1316`). An
  earlier `completed()` runs the same `finish_inflight`.
- Fences: `complete` (`:1144`) gives the same `completed` /
  `prev_completed` pair; `z_wait` answers an old fence from them (`:1527`),
  so a wait after an earlier completion returns the same `last_rc`. An older
  fence's result is kept for two completions (`prev_*`); the hook can finish
  two jobs before the back end waits for the older one, which is the case the
  comment on `z_wait` already names ("both may have completed, in either order
  of its waits").
- Results: unchanged pixels. Earlier completion lets `drain()` return frees
  earlier, so `gpu_alloc`'s first fit may place a later block at another
  address (visible in a dump, not in a picture), and `kick_pending`
  (`:7099`) answers false earlier, which makes the GL core's settle paths
  skip a wait that would have returned at once; the counters `waits`
  (`g.waits`, each `wait_job`) do not change, since the back end still calls
  `wait` for each fence. The `~` mark (`render_late`, `:1273-1275`) stays on
  those jobs (FRDONE is up when the hook looks) but their `render` shrinks
  to nearly the real time.
- A failure: a hung or faulted job is recovered by the same code
  (`:1286-1294`) one look earlier; `hung_refused` and the `-EIO` path are
  the same.
- ES 2.0 answers: none depends on timing; `tests/es2_report_guard.rs` pins
  strings and queries, and a change in `src/v3d/backend.rs` that only adds a
  call to an op cannot reach them. `tests/es2_report_guard.rs` should be
  in the gate rows regardless (`tools/check.sh --changed` reaches it through
  `src/v3d/**`).

## (e) Expected gain, and the record that confirms it

The loss is the GPU idle between a short job's end and the look that starts
its successor. Let R be the time it takes to record the next job after the
successor is parked (0.1 to 0.4 ms), and D the duration of the running job.
The exposure of a pair is about `max(0, R - D)` less the stretch after the
last call, and the 8 jobs of terrain are 4 short ones (jobs 1, 2, 4, 5:
16 tiles, well under 1 ms) and 4 of 7 to 9 ms (`pi4-terrain-cpu-left.md`):

    4 short jobs x (R - D) ~ 4 x (0.1 to 0.4) = 0.4 to 1.6 ms a frame

consistent with the candidate's 0.5 to 1.5 ms. It is a bound only if the
frame is GPU-bound at those points, which it is (28.4 of 34.7 ms is inside
`wait_job`); the hook cannot help a stretch where the CPU is the limit, and it
moves the clean, the memset and any queued TFU run from the wait into the
recording, so the CPU time outside the waits (34.717 - 28.38 = 6.34 ms at
`e07d066a`) rises by what moved (the memset 0.07 to 1.8 ms, 10 to 60 us a
clean) while the waits fall by the same and the frame falls by the idle that
went. If the recording is the critical path at a point the hook moves a TFU
run into, the frame can lose up to that TFU run (0.1 to 0.8 ms): terrain's
chains are queued behind the *last* job of the frame's mipmap pass, so check
this on the board before keeping the hook at the clear path.

**What does not confirm it: `idle`.** `pi4-terrain-cpu-left.md` candidate 2
says to read the sum of `idle` over the frame-10 line. That field is
`s.if_c_bin - recent_prev_end` (`:769`), and `recent_prev_end` is `c_end`, the
stamp the OSAL takes when the CPU *saw* the previous job end (`:1312`, then
`note_job_done`, `:1315`). A parked job starts inside the same
`finish_inflight` that stamped it, so its `idle` is only the OSAL's own edge
(the fence, `drain()`, the `memset`: 10 to 60 us plus the memset), whether the
GPU waited a microsecond or a millisecond for the look. The lag is inside the
**previous** job's `render` (`last_job_cyc.render = c_frdone - s.if_c_render`,
`:1285`, taken when the CPU looked, flagged `~`). `idle` is large only for a
job submitted to an idle OSAL (no job outstanding), which this hook does not
touch. And a job with a queued TFU job behind it always reads `idle` 0:
`tfu_now` moves `recent_prev_end` past that job's own bin start before
`note_job_done` subtracts the two, and a negative gap is written as 0
(`src/osal/zephyr_v3d.c:1353`, `:762`, `:771` at `7ddd238d0`).
So `idle` stays about the same after the change; do not use it as a
gain and do not read a small sum as "no gain".

**Record values that were to confirm it** (the run was made and met neither 1
nor 2, `pi4-terrain-board-jobs.md`; for the design in (g) use the values there)
(Pi 4, `tools/cts/board-stage.sh rpi4
common`, the same image otherwise; `glmark2-jobs` frame 10 and
`glmark2-counters: terrain`; `glmark2-jobs-bin-prep` adds `prep` and `bin`):

1. **Terrain FrameTime and `glmark2-frame` frame us fall by 0.4 to 1.6 ms**
   from 34.776 / 34717 us at `e07d066a` (the same commit plus the hook;
   more than 1.6 ms would mean idle the estimate did not count, none would
   mean the recording is not the critical path). This is the confirming
   value.
2. **The sum of `render` over the `~` jobs of the frame-10 line falls by
   about the same amount** (its `render` carries the lag; the line's render
   sum is 23.49 ms at `e07d066a` and went to 27.26 ms in a later run, which
   `v3d-jobs-readout` is explaining; a rise of that kind with a flat frame
   time is this lag moving). The `~` marks stay; the render of a short job
   goes from about the recording time to about its real 0.2 to 0.8 ms.
3. `glmark2-counters` `wait.ns` a frame falls by the moved clean and
   memset, and **frame less `wait.ns`** (6.34 ms) rises by that much, not
   by more than 2 ms (more means the TFU run moved into the recording and the
   chains are the cost). `waits` stays 8.003 a frame (the back end still
   waits for each fence): a change in it means the hook changed an order,
   which it must not.
4. `idle` sum unchanged within the 10 to 60 us a job (it is a control,
   not the gain). With `prep` printed: the `prep` of a parked job falls by
   the lag (it counts from the submit, `:1406`, `last_job_cyc.prep = c_bin -
   c0`), the others do not.

## (f) Diff sketch and the test that pins it

The back-end part below is in the tree (`src/v3d/backend.rs:3497`, called at
`:2910`, `:6841` and `:7724` at `7ddd238d0`). The `z_submit` poll is not, and
(g) replaces it.

Back end only (`src/v3d/backend.rs`, owner of that tree: plan #308; apply
after it releases the file, small, on the current `origin/main`). `fence_done`
is the existing look (`backend.rs:3176`); a variant that ignores the result
and skips the call when nothing is outstanding:

```diff
+/// Let the OSAL look at the job in flight (a register read) so that a job
+/// parked behind a finished one starts now, not at the next wait: the one
+/// call to `completed`, only while a job is outstanding. Order and fences
+/// are the OSAL's (docs/notes/v3d-pending-start.md).
+fn kick_pending_look(g: &V3dState) {
+    if g.in_flight.is_none() {
+        return;
+    }
+    if let Some(c) = osal::ops().and_then(|o| o.completed) {
+        // SAFETY: a plain query.
+        let _ = unsafe { c() };
+    }
+}
@@ fn draw_in_job(g: &mut V3dState, target: Target, d: &GlesDraw, ...) -> i32 {
+    kick_pending_look(g);
     let mut retried_for_memory = false;
@@ fn begin_job(g: &mut V3dState, target: Target) -> i32 {
+    kick_pending_look(g);
     let rc = choose_arenas(g);
```

and the same one call at the top of the clear path (`backend.rs:6898`). An
optional `z_submit` poll (candidate 1 of the list in (c)) is a second,
independent change in `src/osal/zephyr_v3d.c` (`:1395`):

```diff
-	if (s.pending)
-		(void)finish_inflight(false);
+	if (s.inflight && !s.pending && inflight_ready())
+		(void)finish_inflight(false); /* K-1 is over: start this job at once */
+	if (s.pending)
+		(void)finish_inflight(false);
```

**Host test that pins it.** No host build of `zephyr_v3d.c` exists (its V3D 7.1
sibling has had one since, `tools/v3d/check71.d/osal71_mock.sh`), so the pin is on the back end's
sequence of OSAL calls, with the V3D back end test platform
(`src/v3d/backend_tests.rs:334-527`, `p_completed`; its model completes jobs
as the test sets it, `async_jobs`) or a `tests/v3d_*.rs` file in the style of
`tests/v3d_depth_storage.rs` with its own `OsalOps`:

1. Record terrain-shaped jobs (one draw each, 8 jobs, the second
   framebuffer's clear first) with a fake `completed` that counts calls and
   a fake `wait`/`submit` that log `(op, fence)`. Assert: (i) the sequence of
   `submit` and `wait` fences is **identical** with and without the hook
   (order, fence numbers, `wait` count: 8 a frame); (ii) `completed` is
   called before each draw's first record and the clear's, **never** with no
   job outstanding, and never from `flush_job` between `wait_queued` and
   `submit_job`; (iii) with a fake in which job K-1 completes at the call,
   the parked job's start is reported by the fake before the next `wait`
   (the hook's whole effect).
2. `tests/es2_report_guard.rs` unchanged (ES 2.0 answers), plus
   `tests/v3d_terrain_jobs.rs` (`v3d-terrain-job-pin`: 8.003 jobs a frame, 289
   of 289 waited) unchanged, which pins that no job is added or merged.
3. For the OSAL part (optional poll in `z_submit`), a C check beside
   `tools/v3d/osal_frees_check.c` that includes `zephyr_v3d.c` against a mock
   of the registers (`tools/v3d/hw_mock_test.c` is the starting point) is
   needed before it can be gated; without it only the board checks it, so it
   is left out of the first change.

## Limits

- These limits are those of (a) to (f).
- Every figure under (e) is an estimate from the recording time and the short
  jobs' durations, as in `pi4-terrain-cpu-left.md`. The board run that
  followed did not confirm them.
- The register-read cost (0.5 to 1 us) is assumed, not measured; `idle`'s
  10 to 60 us is the only recorded OSAL edge.
- Which `gpu_free` calls the draw path makes in terrain was not counted:
  each is a free poll (`poll_completed`) and so already a look. If there
  are several a draw, part of this gain is already taken and the board's
  `~` render values will be smaller than assumed.
- Not touched: `src/osal`, `src/v3d`, `src/gl`, `driver/`, other notes.
  The correction on `idle` belongs in `pi4-terrain-cpu-left.md` candidate 2
  and `v3d-wait-poll.md` section 6 (the "(b) is the gap" row), by their
  owners.

## (g) Design: the interrupt starts the parked job

Code is cited at origin/main `7ddd238d0`; `zephyr_v3d.c` is
`src/osal/zephyr_v3d.c`. Linux is v6.12, `drivers/gpu/drm/v3d/`, read from
source. No count or time of a run is copied here; the slices hold them.

**Choice.** Candidate 1, extended: the V3D interrupt runs the whole
successful end of a job (the cache clean, the queued TFU jobs one by one, the
tile-state clear, the next bin), and leaves every failure and all bookkeeping
to the thread. Option `CONFIG_YAKOGL_V3D_SELF_START`, off by default.
The form of candidate 1 that leaves a job with TFU work to the thread would
gain nothing on terrain, for the reason in the next paragraph.

### What has to be closed

In the `ad3996d3` slice the swap submits the window's draw, which parks
behind the frame's last off-screen job, and then copies the previous frame to
the screen (`src/gl/egl.rs:2730` the submit, `:2768` the wait, `:2784` and
`:2648` the show; the copy is `driver/zephyr/lib/board/rpi4/board_rpi4.c:328-331`).
The off-screen job ends during the copy. Its entry in the terrain
`glmark2-jobs` line is the first one: it has the `~` mark **and** a `tfu`
field. So a TFU job (the `glGenerateMipmap` of the picture just drawn) stands
between that job and the window's draw. Five of terrain's eight jobs have one
behind them, and so has the first of refract's three. Whatever starts the
parked job must also run that TFU job, or it stops right there.

Two more facts from the same lines decide what is bounded:

- The clean is short. `total - prep - bin - render - tfu` is the clean plus
  the OSAL's own steps around it, and it is a few microseconds for every job
  of both slices.
- The tile-state clear is short at a window's size: the `prep` of a job that
  was submitted to an idle GPU (ideas has one in every frame) is that clear
  and little else, some tens of microseconds at most.
  `v3d-tile-state-zero.md` gives the rate.

The TFU job is the only long step, up to milliseconds for refract's texture.
It is long because the CPU polls for its end (`driver/src/v3d/v3d_hw.c:555-571`).

### The candidates

**1. The interrupt does it.** `v3d_isr` already does this for the bin: FLDONE
starts the render (`zephyr_v3d.c:1025-1044`). FRDONE is a bit of the same
status and mask registers (`driver/src/v3d/v3d_regs.h:253-258`). The end of a
TFU job is a hub interrupt, TFUC (`v3d_regs.h:124-129`), which on this chip
arrives on the same line (`zephyr_v3d.c:171-176`); `v3d_tfu_run` already sets
the job's interrupt bit (`v3d_hw.c:552`). Linux takes both: `V3D_INT_FRDONE`
and `V3D_HUB_INT_TFUC` are in its masks, and `v3d_irq` calls `v3d_hub_irq` when
one line serves both (`v3d_irq.c`). So no step has to be polled for long.

- *Exactness*: same jobs, same order, same steps in the same order; see the
  answers below.
- *Where the tile-state clear goes*: not to the time of parking. All jobs
  share one array (`src/v3d/backend.rs:3697`), and `flush_job` parks a job
  right after the wait that started the one before it (`backend.rs:3313-3314`),
  so the running job's binner may still be using the array. The clear stays
  where it is now, just before the bin.
- *Gain*: the whole lag, on every scene that parks a job, in any CPU stretch.
- *Cost*: an interrupt of some tens of microseconds a job. The same work is
  done in a wait today.

**2. The interrupt wakes a high-priority thread that runs
`finish_inflight`.** This is close to Linux, where the interrupt signals a
fence and a scheduler thread submits the next job. It needs the least new
logic.

- *Lock*: a `k_mutex` around every call that reads or changes the OSAL's
  state: `z_submit`, `z_wait`, `z_completed`, `z_gpu_alloc`, `z_gpu_free`,
  `osal_v3d_tfu`, `z_map_phys` (it reads the windows the clear looks up) and
  the `z_query` cases `V3D_JOB_OPEN`, `V3D_TFU_QUEUE` and `V3D_BIN_POOL`. A spin
  lock will not do: `finish_inflight` prints, drains and can reset the GPU.
  `z_wait` would hold it while it polls, which is harmless, because the waiter
  then does the worker's work. `z_gpu_free` calls `z_wait` (`:340-348`), which
  a recursive mutex allows.
- *Cost*: a lock and unlock pair a call (not measured), two thread switches
  a job, and a stack large enough for the failure prints.
- *Exactness*: trivially the same, since the same code runs under one lock.
- *Why not*: the worker polls for the TFU job's end at high priority. The
  image runs on one CPU (no board file sets `CONFIG_SMP`), so the swap's copy
  stands still for the length of that TFU job. Terrain has CPU time to spare.
  Refract's TFU job is the longest, and its CPU work plus that poll comes to
  about its GPU work, so what it gains could be lost again. Removing the poll
  means taking TFUC as an interrupt, which is candidate 1's hard part with a
  thread added. It also relies on the application's thread being preemptible;
  `main` is, but a cooperative application thread would bring the lag back.

**3. Both jobs in the hardware's own queue.** The queue exists: the comment at
the head of Linux's `v3d_sched.c` speaks of "filling up the CT[01]Q FIFOs with
jobs" and of "the HW's semaphores to interlock" bin and render, and says that
the driver does neither. It creates every queue with `hw_jobs_limit = 1`, and
relies on the interrupt, the fence and the scheduler thread for the next
start.

- *Not exact here*: nothing in a control list starts a TFU job, so a queued
  render would sample a mipmap chain before it is made. The CPU also does the
  clean, and the cache invalidation before each list (`v3d_hw.c:366-375`,
  called at `:413` and `:427`). The tile state and the tile lists are one set
  for all jobs (`backend.rs:3695-3697`), so the second bin would overwrite the
  lists the first render still reads (`v3d-bin-overlap.md` (c)). A hang or a
  fault could no longer be given to one job by what was submitted.
- *Gain*: none on terrain's gap, which has a TFU job in it.
- The depth of the queue, and whether QMA, QMS and QTS are queued with the
  list, are not documented in the tree or in Linux.

**4. Another order in the swap.**

- *Wait for the off-screen job before the copy*: that is the parent's rule
  (`finish_previous`), in other words the revert. Terrain gets its time back.
  Refract, shadow and desktop shadow lose what `ad3996d3c` gave them, which
  the table "All scenes, frame" in that slice shows, and the two-context frame
  that commit was made for is serialised again.
- *Copy first, submit after*: the window's draw is then not even parked while
  the copy runs, and the job in front of it may be the parked one. The gap
  gets no smaller, and refract and shadow lose the overlap of their window
  draw with the copy.
- *Wait only when something is parked*: a frame with two or more jobs nearly
  always has something parked there, so this is the first form again.
- It is exact in every form, and it helps only this one caller.

**Fallback**, only if the board shows the interrupt cannot be made exact: a
look inside the board's copy loop. It treats one caller, and the poll for the
TFU job would run inside the copy.

| | order, fences, frees, clean, TFU | terrain | refract, shadow | ideas | host test |
|---|---|---|---|---|---|
| 1, TFU left to the thread | exact | none | shadow only | none | header |
| **1, TFU by interrupt** | exact | the whole lag | gain | none | header, and `v3d_hw.c` on a register model |
| 2, thread | exact | the lag, less the TFU poll | shadow gains, refract open | none | the lock cannot be tested on the host |
| 3, hardware queue | **not exact** | none | not built | none | none |
| 4, order in the swap | exact | as the parent | **lose** | none | `tests/egl_swap_timeline.rs` |

Ideas has one job a frame. It is never parked, so no candidate moves it.

### The reasons in (b), answered

1. *The clean spins.* It stays in the interrupt with a bound of its own of
   50 us, where the thread's has 100 ms a step (`v3d_hw.c:377-389`). Past the
   bound the machine stops and the thread runs the full clean from the start,
   which is safe to repeat. The clean cannot be skipped or left unwaited: the
   next bin starts an L2T flush (`v3d_hw.c:373`), and Linux takes a lock so
   that no flush is started while a clean is being waited for
   (`v3d_flush_l2t`, `v3d_gem.c`).
   *The TFU jobs run with a busy wait.* Not in the interrupt: it writes the
   registers and returns, and TFUC is the next event.
   *`complete` runs `drain()`.* Not in the interrupt: it puts the ended job's
   record in a list of two, and the thread completes the fence and drains at
   its next call.
   *`start_job` clears the tile state.* In the interrupt, up to 128 KiB (a
   1920x1080 window in 64x64 tiles). A job with more stays parked, and the
   thread starts it at its next look, as today.
2. *No lock against the interrupt.* One `k_spinlock` guards the machine. The
   thread holds it only to submit, queue, take an ended record or stop the
   machine, never over a poll, a print or a reset. The interrupt takes it too,
   so the design does not depend on there being one CPU.
3. *The hang bound and `recover` need the CPU looking.* They still do, and
   nothing changes: a stage that does not end, or ends with an MMU fault, is
   found at the same looks as today. The interrupt goes on only when the stage
   ended and the hub's status shows no fault; otherwise nothing more starts.

### The machine

Stages of the running job: `IDLE`, `BIN`, `RENDER`, `TFU`, `STOPPED`. Beside it:
one parked job, the TFU queue (today's `tfu_q`, `zephyr_v3d.c:1090-1096`), and
up to two ended records.

| event | does |
|---|---|
| FLDONE in `BIN` | as today: the pool record, then the render; FRDONE unmasked |
| OUTOMEM in `BIN` | as today; with the pool dry, `STOPPED` |
| FRDONE in `RENDER` | hub fault: `STOPPED`. Else the clean, then the first TFU job queued for this fence, or the end of the job |
| TFUC in `TFU` | hub fault or a wrong conversion count (`v3d_hw.c:576-578`): `STOPPED`. Else the next TFU job for this fence, or the end of the job |
| end of the job | its record to the ended list; then the parked job's clear and bin, or `IDLE` |

An interrupt acts only on the bits of the stage it found on entry. The start of
each stage clears that stage's stale bit first, as now (`v3d_hw.c:406`, `:424`,
`:538`). The interrupt must clear the hub's TFUC itself, because the line is
level-triggered.

Two ended records are enough. At most two jobs are outstanding, and `z_submit`
takes the ended ones before it adds a third.

### Each call against the interrupt

- **Every call** first takes the ended records, in order, and runs `complete`
  (`:1137`) and `note_job_done` (`:752`) for each. `s.completed`,
  `prev_completed`, both results, the frees and the job ring therefore stay
  the thread's alone.
- **`z_submit`**: with a job still parked it waits until the running one has
  ended (today's `:1388-1389`). Then, under the lock, it starts the job on an
  idle machine or parks it. The tile state's CPU address is looked up here
  (`cpu_of`, `:1379`) and kept in the record, so the interrupt never reads the
  windows table. No start can be lost: either the interrupt sees the parked
  job, or the submit sees `IDLE`.
- **`z_wait`**: polls the machine's state instead of FRDONE, which it must no
  longer consume. Each pass also reads the hub's fault bits and the stage's
  age against `JOB_HANG_US`. On a fault or a late stage it takes the lock and
  looks once more. If the stage has moved on, or its done bit is up with no
  fault, it lets the interrupt run. Otherwise it masks the interrupts and sets
  `STOPPED`, as `bin_finish` does for FLDONE (`:1158-1186`). Outside the lock it
  then prints, calls `recover`, completes the fence with the error, drops the
  TFU jobs of that fence, and starts the parked job. A timeout of 0 still
  answers 1.
- **`z_completed`**: takes the ended records, and handles a stopped or late
  stage as above. It is true no earlier than today, because a job ends after
  its TFU jobs.
- **`z_gpu_alloc`, `z_gpu_free`**: unchanged but for the first step. A free is
  fenced against `s.submitted` (`:477-479`), which the interrupt never
  changes, and goes back only when the thread has completed that fence. An
  ended job not yet taken only makes a free wait longer, never shorter.
  `src/osal/v3d_frees.h` keeps its rule.
- **`OSAL_QUERY_V3D_TFU_QUEUE`**: under the lock, behind the parked job, else
  the running one, else run now. A TFU job cannot come too late for the job
  that samples its chain: that job is submitted after this call, so it is not
  parked yet.
- **`osal_v3d_tfu`**: waits until the machine is `IDLE` with nothing parked,
  then polls as today with TFUC masked. Only the thread can start anything
  from there, so the TFU is alone.
- **`z_map_phys`**: its page-table flush can now overlap a bin's start. It can
  overlap a render's start today. It only adds pages no submitted job names.
- **`recover`**: runs with everything masked and the stage `STOPPED`. The
  reset masks all interrupts (`v3d_irq_quiesce`), and each stage's start
  unmasks its own. A failed reset leaves `hung` set and the machine `STOPPED`,
  and the parked job is refused with `-EIO` as in `start_pending` (`:1464-1469`).

### Changes, file by file (one pull request)

| file | change |
|---|---|
| `src/osal/v3d_self_start.h` (new) | the machine above in plain C with no Zephyr in it: submit, event, queue a TFU job, take an ended record, stop, resume; the hardware steps are calls through a small table |
| `src/osal/zephyr_v3d.c` | under the option: the table's functions, `v3d_isr` reading core and hub status, and the calls above. With the option off, today's code is compiled unchanged. The close record (`osal_v3d_diag_print`) prints the option, and how many jobs the interrupt ended, how many it started, and how often it stopped for the thread |
| `driver/src/v3d/v3d_hw.c`, `v3d.h` | `v3d_tfu_run` split into a start and an end check that it calls itself, with the same writes; the clean with a bound as an argument |
| `zephyr/Kconfig` | `YAKOGL_V3D_SELF_START`, `bool`, `default n`, `depends on YAKOGL_GPU_V3D && !YAKOGL_GPU_V3D71` |
| `tests/v3d_self_start.rs` (new) | the host test below, with its `//! gate:` line in its own header |
| `src/osal/zephyr_v3d.h`, `src/osal/v3d_frees.h` | the comments that say FRDONE has no interrupt name the option |

`src/v3d/backend.rs` does not change. `kick_pending_look` then only takes an
ended record. It can go when the option becomes the default.

**Times.** Each job's stamps live in its own record, because the next job
starts before the thread has read the last one's. `render` ends at the
interrupt, so `render_late` is 0. `idle` is computed when the job starts, which
also makes it right for a job with a TFU job behind it.

### Host test

`tests/v3d_self_start.rs` builds C and runs it, as `tests/v3d_osal_windows.rs`
does.

1. *The machine against a model GPU.* Three jobs with zero or one TFU job
   each, and one fixed case with two behind one job. Every thread call is split at its lock boundaries, and every
   order of thread steps and GPU events is walked. In each: jobs start in
   submit order and one at a time; clean, TFU jobs, clear and bin come in that
   order; no TFU job runs beside a render; each fence completes once, in
   order, after its TFU jobs; no free goes back before its fence; and when
   the thread makes no call at all, a parked job still starts.
2. *Failures at every stage*: a fault, a stage that never ends, a clean past
   its bound, a wrong conversion count, a dry overflow pool, a done bit that
   rises between the late look and the lock. The failed fence gets its error,
   its TFU jobs are dropped, the parked job runs after the reset, and after a
   failed reset nothing runs.
3. *The registers*: the same machine on `driver/src/v3d/v3d_hw.c` with the
   shim of `tools/v3d/hw_mock_test.c`, comparing the writes of two jobs and a
   TFU job with the order today's code gives.
4. `tools/v3d/hw_mock_test.c`, unchanged, still passes: `v3d_tfu_run`'s writes
   are the same.

Revert checks: the test must fail without the fault check at FRDONE, without
the second look under the lock, and with a TFU job left to the thread.

The glue in `zephyr_v3d.c` is then covered by the Zephyr image builds with the
option on and off, and by the board. A host build of the whole OSAL like
`osal71_mock.sh` would cover it too; it is a separate change.

### Expected gain

Let `L` be the `render~` of the first entry in the `ad3996d3` slice's
`glmark2-jobs` line of a scene, less the `render` of the same job in the
`5378294b` slice, where the CPU waited for it (the last entry there).

- **Terrain**: up to `L`. Nearly all of its frame is waits for the GPU, so the
  CPU does not limit it. This can be more than `ad3996d3c` cost, because the
  parent had a smaller lag of its own, behind the window's draw.
- **Refract**: up to `L`, until the GPU's own work is the limit.
- **Shadow**: `L` is large, but the frame cannot go below the CPU's own part,
  `frame` less `wait.ns / frames`.
- **Ideas**: nothing.

Risks: the copy and the GPU share memory bandwidth, so the swap may take
longer once the GPU is busy during it; the interrupt's tens of microseconds
fall into the recording instead of into a wait; and an interrupt that is never
acknowledged would stop the image, which the board's watchdog ends.

### What the board must show

One commit, two images, the option off and on, in one session. Only the
images of one session compare.

| line and field | confirms | refutes |
|---|---|---|
| `glmark2-jobs: [terrain]`, first entry, `render` | the `~` is gone and the value falls to about that job's in the `5378294b` slice | `~` stays: the interrupt did not end the job |
| the same line, second entry (the window's draw), `prep` | falls by the same amount; it is the time parked | unchanged: the job ended, the next did not start |
| `glmark2-frame: [terrain]`, `frame` and `gl` | both fall by about that amount, `swap` stays | the two above hold and `frame` stays: the lag was not on the critical path |
| `glmark2-counters: [terrain]`, `wait.ns / frames` | falls with `frame` | falls while `frame` stays: the time moved to the CPU |
| `jobs`, `waits`, `mip.queued` a frame; `tfu` in the jobs line | unchanged; these are the controls | any change: an order or a wait changed, which is a defect |
| `idle` of the entries with no `tfu` | about as with the option off | grows: the interrupt is late |
| the same fields for `[refract]`, `[shadow]`, `[desktop] effect=shadow`, `[ideas]` | the first three fall or stay, ideas stays | a rise beyond the spread between two boots |
| the close record | jobs ended and started by the interrupt are close to the jobs; stops, recoveries and MMU faults 0 | stops above 0 |

`gl_test` and the glmark2 pictures must be the same with the option on. Do not
read `idle` of an entry with a `tfu` field across the two images: with the
option off it is always 0 ((e)).

### V3D 7.1

The choice does not apply there as it is. `src/osal/zephyr_v3d71.c` has no
interrupt handler and no parked job: `z_submit` polls the binning and the next
submit finishes the render. Its TFU registers differ too. The header could
serve it once it has both.
