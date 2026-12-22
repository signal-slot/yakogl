<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: one board session, every terrain arm and the camera tear look

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `074492c5`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #329, item `am62p-board-runbook` (#1199). Written on the host, from merged
notes and code only. **Nothing here ran on a board and no code changed.** It
is the checklist for the one lease (`target:am62p`, `target:am62p-console`,
`target:am62p-camera`) that the items `am62p-board-before`,
`pvr-mip-tail-e1-board` and `am62p-board-after` share, so that one session
reads as much as possible. Every figure is cited to a note or to code, or
marked **(prediction)** with its arithmetic.

Checked against origin/main `9f5f6e76` (the fetched ref
`refs/connected/origin/remotes/origin/main`). Line numbers below are that tip's
unless a file is named otherwise. No board address, host name or UART path is
in this file: they come from the environment (`tools/board.sh` header,
`ask_farm`), never from a note.

## What is on main, and what is not

| piece | on `9f5f6e76`? | where |
|---|---|---|
| the window's dead clear gone (51 kicks a frame) | yes, `4255adf1` | `am62p-terrain-host-after.md` |
| the 20 us fence poll by default | yes, `1e67474f` | `driver/zephyr/Kconfig:183` |
| `glmark2-counters:` line (V3D and PowerVR) | yes | `driver/samples/zephyr/glmark2/src/main.cpp:1336` |
| re-post line names `site=` and `last_posted=` | yes | `driver/rust/src/gpu/pvr/render.rs:2455` |
| gl_test cases 216, 219, 220, 248 | yes | `driver/tools/pvrlab/gl_test.c:20400` (216), `:20668` area (219, `kickpair`), `:20767` (220), `:20925` (248) |
| `parse.py` reads the counters line | yes | `tools/hostharness/terrain-records/README.md` |
| the re-ring knob `pvr_render_wait_rering` | yes, a plain global, off, **no setter** | `driver/src/pvr_render.c:352`, read at `driver/rust/src/gpu/pvr/render.rs:2438` |
| E1 (tail route) | **no**: a patch inside `pvr-mip-tail-e1.md`, never merged | section (1) of that note, written against `ea371491` |
| three levels a render | **no** (`pvr-mip-three-levels`, ready) | `pvr-mip-three-levels.md` |
| up to 4 renders a KCCB command | **no** (`pvr-chain-submit-knob`, ready) | `pvr-chain-one-submit.md`, "If it is per command" |
| HWPerf timestamps | knob and drain yes (`9f97313bc`), **no caller**: see the HWPerf arm | `pvr-hwperf.md` |
| `am62p_dss_wait_vsync` as `wait_vblank` | **decided: not wired** | `am62p-flip-latch.md`, "Decision: wait_vblank (2026-11)" |

The last row means the display needs **no image of its own**: the camera look
reads the tree as it is.

## The images, and why this order needs the fewest

Every arm builds from the **same** origin/main commit `<main>` (take the tip
when the lease starts, `git fetch origin`, note the sha8). Each arm differs
by at most one commit, so a difference is that commit's. Each image is two
builds (gl_test `GT`, glmark2 `GM`), run as two boots through `board.sh`
(`tools/cts/cts-common.sh` and `tools/cts/pr-session.sh` do that).

| image | built from | carries | arms it serves |
|---|---|---|---|
| **A** | `<main>` | GT with cases `216 219 220 248` and `-DGL_TEST_TEAR_FRAMES=6000`; GM, the default scene list | baseline, camera tear look, gl_test probes, the re-ring knob's **off** arm |
| **B** | `<main>` + the one-line re-ring commit | GT `216`; GM | re-ring knob (on) |
| **C** | `<main>` + E1's patch (and its regenerated tables) | GT `216 219`; GM | E1 tail route |
| **D** | the commit of `pvr-chain-submit-knob`, option on | GT `216 219`; GM | chain submit, **when on main** |
| **E** | the commit of `pvr-mip-three-levels`, knob on | GT `216`; GM | three levels, **when on main** |

Five images, ten boots at most. Reuse: A answers four arms (baseline, camera,
probes, rering-off) and A's case-216 and case-219 lines are the "before" of
B, C, D and E. No arm needs a second baseline image. B, C, D and E each have a
**single changed variable**; do not stack them in one image (the figures would
not separate). Case 248 sits last in A's list so its 6000 frames (about 100 s,
`am62p-flip-latch.md`, "Camera look procedure") run after the timed cases and
the camera window is the end of the run.

**Run order: A, B, C, then D and E if they are on main.** A first because the
other images compare to it and because the camera look needs only A.
B before C: B is a one-line edit with the smallest prediction (-12 ms) and
settles whether the 20 ms fence is the stall before E1's -20 kicks is read.
Run each image's GT before its GM (GT is short; it shows a hang before
glmark2's long run). Within one image, run it twice if the lease allows:
terrain's figure moves by about 1 ms between runs (`pvr-rering-knob.md`).

## Cut-off order (what to drop first if the session must end early)

Drop from the bottom of this list up; keep the top.

1. **E** (three levels): not on main, off by default, a design with the
   largest ES 2.0 risk (`pvr-mip-three-levels-es2.md`).
2. **D** (chain submit): not on main; its own c/s numbers also come from the
   `kickpair` lines of image A (case 219 as landed does not decide it,
   `pvr-chain-one-submit.md`, "Why case 219 as landed does not decide it").
3. E1's dEQP mipmap read-back (step 3 of its procedure): a second whole
   board stage, `board-stage.sh am62p deqp`.
4. **C's GM** (E1 terrain): keep C's GT (216 kicks 24.00 is the cheap proof).
5. **B's GM**: keep B's GT (case 216 `reposts 20 -> 0` is the cheap proof).
6. Image A's case 220 (log only, a V3D question).
7. A's second run of each image.
8. **Never drop**: A's GM baseline and GT `216 219` (the "before" of every
   other arm) and the camera look on A's case 248 (the display question's
   only open board check). The camera look is last in the keep list because
   it needs the least lease time (about 100 s plus shots).

## The commands

Environment as `tools/cts/common-images.sh` lists (`ZEPHYR_WS`, `WEST_VENV`,
`GLMARK2_SRC`, the firmware blob `driver/src/fw/pvr_fw_blob.h` (gitignored, never committed), never
committed). The board address, boot backend and UART come from the
environment (`tools/board.sh` header), not from here. `--dry-run` prints every
command first.

### Arm 1: baseline (image A, the glmark2 half)

```text
tools/cts/board-stage.sh am62p common
python3 -I tools/hostharness/terrain-records/parse.py records/am62p/common-<sha8>
```

`board-stage.sh am62p common` is `cts-common.sh am62p build build/common/am62p-<sha8>`
then `cts-common.sh am62p run ... records/am62p/common-<sha8>`
(`tools/cts/board-stage.sh:363-364`): glmark2 `GM` and the default gl_test.
That is the **record** of the baseline (the verdict, the picture split, the
per-scene ms). The case list (216 219 220 248) is a separate gl_test image,
below.

Read, per scene:

| record line | predicted (confirms) |
|---|---|
| `verdict=` in the INDEX.txt line | `done`, 0 GL errors, 0 resets (`am62p-slow-terrain.md`) |
| terrain `FPS: N FrameTime: X ms` | **79.9 to 82.0 ms, 12.2 to 12.5 FPS** (prediction, `am62p-terrain-host-after.md`, "Board values to expect": 83.06 less the dead window clear, less the poll if the old image lacked it). The kick count is the verdict, not the ms |
| `glmark2-counters: ... [terrain] ...: frames N kicks K waits W reposts R ...` | `kicks` 51 to 52 a frame, `waits` about 51 (the frame-set waits, `pvr-frameset-wait.md` figure, a prediction), `reposts` about 1 or 0, `wait_timeouts` 0 (`glmark2-scene-counters.md`, PowerVR table) |
| `glmark2-frame: [terrain] ...: gl G, swap S, show H, other O, frame F` | gl about 78.7 to 80.8 ms and swap under 1 ms (prediction, `am62p-terrain-host-after.md`). A swap near 20 ms moves the 20 ms fence to `finish_previous` |
| `render: fence N (frame fence) not moved at 20 ms, re-posted 1 kick(s) (M so far) site=<site> last_posted=<k>` | 8 lines printed over terrain if the stall is once a frame; M of about 110 to 125 at the last line. `site=` now names the wait (`render.rs:2455`): **read it**, it settles which wait meets the 20 ms fence (`am62p-slow-terrain.md`, candidate 1) |
| shadow, refract `FrameTime` | 10.6 ms and 35 to 37 ms (`am62p-slow-terrain.md`); unchanged |
| pictures, column `am62p` of `tools/cts/glmark2-pictures.txt` | the same split as the last record (28 match, 5 animated mismatches) |

`parse.py` prints these fields (commit from the console's `sample: build
tree=` line, verdict line, records path, terrain FPS and ms, `glmark2-frame`,
`reposts_so_far`, the `glmark2-counters` keys a frame). Run its `--selftest`
once (`python3 -I tools/hostharness/terrain-records/parse.py --selftest`) on
the host before the lease: it needs no board.

### Arm 2: the gl_test probes and the tear case (image A, the gl_test half)

```text
tools/cts/common-images.sh --dry-run --cases '216 219 220 248' am62p tools/cts/common-tree.txt build/rb/A GT
# add -DEXTRA_CFLAGS=-DGL_TEST_TEAR_FRAMES=6000 to the printed west build line, then
tools/cts/common-images.sh --cases '216 219 220 248' am62p tools/cts/common-tree.txt build/rb/A GT
tools/board.sh am62p run build/rb/A/GT/zephyr/zephyr.bin records/am62p/rb-A-gt
```

`--cases` is `CONFIG_GL_TEST_CASES` (`driver/tools/pvrlab/README.md`, case 248
section). `tools/cts/pr-session.sh <name> --knob off --cases '216 219 220 248'
--glmark2` does the same with logs in `tools/cts/log/<date>-pr-<name>/`
(`{gltest,glmark2}.log`) and adds the glmark2 image with the same overlay; use
it for B to E (it takes `--allow-local` for a commit not on main). For image A
use `common-images.sh` when the tear frames are raised, since `pr-session.sh`
passes no `EXTRA_CFLAGS`.

Read, from the gl_test log (all in `gl_test.c`, case 216 at `:20400`, prints
at `:20511-20528`):

| record line | predicted (confirms) |
|---|---|
| `gl_test: mipchains: 20 frames, X ms a frame` | **46.15** at `61ad38a1` (the last record, `terrain-board-readout.md`); no record at a later main, so A supplies it |
| `gl_test:   per frame: N kicks (M over 20 frames)` (case 216) | **40.00** (4 chains of 9 less 1 plus 5 passes: `am62p-slow-terrain.md`); the dead-clear fix does not touch 216 |
| `gl_test:   per frame: TA busy ..., 3D busy ..., TA|3D ... us, wall ... us` | TA\|3D about 7.75 ms (`61ad38a1`) |
| `gl_test: mipchains: reposts R over 20 frames` (`:20528`) | **R about 20** if the 20 ms fence is once a frame (then 46.15 is 40 kicks at about 0.65 ms plus one fence); **R about 0** if every kick is about 1.15 ms (`terrain-board-readout.md`, candidate 1). Both are priors: this is the one number A decides |
| `gl_test: case 216 mipchains: PASS` | PASS (the four quadrant probes) |
| `gl_test: kickpair: two: 100 reps, X ms a rep, 2.00 kicks a rep, reposts R` and `one: ... 1.00 kicks a rep` (`:20643`) | `c = two - one`, the marginal cost of a queued render: about **1.15 ms** (`pvr-mip-fewer-kicks.md`, a prior). `reposts 0` or the run is void (`pvr-chain-one-submit.md`, "The decision") |
| `gl_test: kickpair: <arm>: last kick, mean us over N reps: submit; post->geom; post->frag; prev frag->frag; wait` (`:20655`) | post to geometry fence 120 to 140 us on an idle GPU (`pvr-fence-wait.md` via the readout); about 1.09 ms when queued. `not built` unless the image has `CONFIG_YAKOGL_DRV_GPU_PVR_KICK_TIMES` |
| case 220 `gl_test: lodtime: LINEAR: ...`, `LINEAR_MIPMAP_LINEAR: ...`, `mipmap/linear time ratio R` | log only. No AM62P record and no prediction: the case was made for the V3D blur jobs (`driver/tools/pvrlab/README.md`, case 220). Record it, do not judge it |
| case 248 `gl_test: tear: frames F, ms T, swaps S, display_busy waits n/a` and `gl_test: tear: dss vsyncs V` | F = 6000, T about 100 s; V over T about **59 a second** (`am62p-dss-readahead.md`: 58.85, 16.99 ms frame). T well under F/60 s means swaps did not wait for the display |

Not printed: the re-post count of a terrain run in the GM (use `glmark2-counters
reposts`), HWPerf timestamps (see the HWPerf arm below).

### Arm 3: the camera tear look (image A, case 248, `target:am62p-camera`)

Same lease, same boot as the case list above. Procedure: `am62p-flip-latch.md`,
"Camera look procedure" (case 248: eight black bars on white moving 64 pixels a
frame, a 16-bit frame counter in the top 32 rows). In short:

1. `calibrate_camera` with the first bars on the panel (white is bright, which
   the detector wants).
2. 15 to 20 `take_screenshot` with `reuse_detection=true` through the run; keep
   every picture. A shorter exposure holds fewer frames; take a second set at
   the longest exposure, so a blur is not mistaken for a tear.
3. A torn frame: bars at one phase above one horizontal line and at the other
   (64 pixels away) below it, the same row for all bars; the counter says which
   two frames. Read the top row's counter against the bar phase (even frame:
   bar 0 at x = 0; odd: x = 64).
4. Light-scene look (`am62p-dss-readahead.md`, "The board check that confirms
   it", the same note's camera item): glmark2 `[build] use-vbo=true`, then
   `[texture] texture-filter=nearest`, held on the panel, 10 or more shots,
   **the bottom 10 to 13 lines first**. Needs a single-scene GM (the sample's
   `CONFIG_GLMARK2_ARGS`, `driver/samples/zephyr/glmark2/Kconfig:17`): a
   short extra GM image. If the lease is short, drop it (the case 248 look is
   the stronger one: moving bars show a tear that glmark2's dark, slow scenes
   would not).

Records (the readout's table, `terrain-board-readout.md`, "AM62P display"):

| record | predicted (confirms: no tear) |
|---|---|
| `dss stats <when> t=.. ms: vsyncs .. app_frames .. underflows .. sync_lost .. go_timeouts .. go_waits .. safety_flips ..` (`driver/zephyr/lib/board/common/sample_glue.c:221`) | `underflows 0`, `sync_lost 0`, `go_timeouts 0`, `safety_flips 0`; `go_waits` within a few percent of `app_frames - vsyncs` (last record: 134955 against 132642). Printed only by a PowerVR sample built with `CONFIG_YAKOGL_SAMPLE_SHOW_ON_DSS`; the GM and gl_test images do not print it: if absent, say so and keep `gl_test: tear: dss vsyncs V` |
| the pictures | no discontinuity in the bottom strip with the counters at 0. A discontinuity there with the counters at 0 is **"hazard"**: a new defect, "AM62P: DSS reads the old buffer after the latch, torn bottom lines in light scenes". A run with no torn picture in 15 to 20 shots excludes only frequent tears: say that in those words |
| decision it feeds | `am62p-flip-latch.md`, "Decision": `wait_vblank` stays **not wired**; the look can only add a defect, it cannot reopen the wiring |

### Arm 4: E1, the tail route (image C)

Build: `<main>` plus the diff of `pvr-mip-tail-e1.md`, section (1) (written
against `ea371491`; it may need a rebase: run `git apply --check` first, on the
host). Regenerate `src/pvr/internal.rs` and `tests/reference/pvr_internal.rs`
as that section orders (the precompile step, then `--verify`). It is an
experiment commit that never goes to main, hence `--allow-local`:

```text
git checkout -b exp-e1 <main>
# apply the diff and regenerate, as in pvr-mip-tail-e1.md (1)
git commit -am 'EXPERIMENT: E1 tail route (never merge)'
tools/cts/pr-session.sh e1-tail --knob off --cases '216 219' --glmark2 --allow-local
```

Image A's case 216 and 219 lines are the "before" (same `<main>`).
Terrain: `parse.py records/am62p/rb-A-gm <C's glmark2 record>` prints the two
and the difference table.

| record line | before (A) | after, predicted |
|---|---|---|
| `per frame: N kicks` (216) | 40.00 | **24.00** (3 chains of 9 -> 5, one of 8 -> 4, plus 5 passes) |
| `mipchains: 20 frames, X ms a frame` | about 46 | 27.8 + the 4 tail kicks' shading if a queued kick is 1.15 ms (16 fewer); 35.7 + shading if a kick is 0.65 ms plus one 20 ms fence a frame. **Confirmed** when the kicks read 24.00, PASS, and X falls by at least 16c - 2 ms (about 16 ms at c = 1.15) |
| terrain `FrameTime` | A's | A's less 20c: about **60 ms** at c = 1.15, about **70 ms** at c = 0.65; `glmark2-counters kicks` about 31 to 32 a frame (51 less 20) |
| `reposts` / re-post lines | A's | not more |
| `verdict=`, GL errors, resets, picture split | done, 0, 0, the same | **the same** (mean terrain pixel within 1) |
| kicks fall, ms do not | | the frame is not kick-bound: it is the waits (`pvr-waited-kick.md`, `HWRT_MEMBERS` = 4), as path B showed |

Optional (cut order 3): `tools/cts/board-stage.sh am62p deqp` on both commits;
expected the same pass and fail per `functional.texture.mipmap.2d.*` case.

### Arm 5: the re-ring knob (image B)

Build: `pvr-rering-knob.md` recipe A, one line in `driver/src/pvr_render.c`
(`bool pvr_render_wait_rering;` is at `:352` on this tip; the note's `:331` is
older):

```text
git checkout -b exp-rering <main>
sed -i 's/^bool pvr_render_wait_rering;$/bool pvr_render_wait_rering = true;/' driver/src/pvr_render.c
git diff --stat                 # one file, one line
git commit -am 'EXPERIMENT: pvr_render_wait_rering on (never merge)'
tools/cts/pr-session.sh rering-on --knob off --cases '216' --glmark2 --allow-local
```

The knob prints nothing when it fires: the commit subject and `git diff` are
the proof, so keep both in the record. The "off" arm is image A (its record,
not a new run).

| record line | A (off) | B (on), predicted |
|---|---|---|
| `render: ... not moved at 20 ms, re-posted ... (M so far) site=...` | about 8 lines | R falls toward 0 if a doorbell is enough |
| `glmark2-counters ... reposts` a frame | about 1 | falls toward 0 |
| terrain `FrameTime` | A's | **about 71 ms**, i.e. about -12 ms (re-ring at 7 ms replaces the 20 ms wait: 20 - 8). The upper bound is -19 ms (the re-post at once). `pvr-rering-knob.md` |
| `gl_test: mipchains: reposts R over 20 frames` | about 20 or 0 | 20 -> 0, and X ms falls by about 12 ms from A's if A's R was 20 (arithmetic) |
| kicks | 40.00 / 51 | **unchanged** (the knob changes no command) |

Reading table: `pvr-rering-knob.md`, "What each outcome means for candidate 1"
(doorbell enough; re-post needed; not the stall; partly; hang). A hang,
`verdict` other than `done`, or an HWR rules the knob out and is a new defect
with the log.

### Arm 6: chain submit, up to 4 renders a KCCB command (image D, when on main)

**When on main** (`pvr-chain-submit-knob`). Build `<main>` at that commit with
its Backend option on (the option's name is the item's; read it from its
commit). Not the experiment of `pvr-chain-one-submit.md` (never merged: its
hold-a-render arms); the product step 1 of that note.

Command: `tools/cts/pr-session.sh chain4 --knob off --cases '216 219' --glmark2`
(no `--allow-local` once on main).

| record line | A (off) | D, predicted |
|---|---|---|
| `kicks a frame` (216, `glmark2-counters kicks`) | 40.00 / 51 | **the same** (renders are unchanged; commands fall, `pvr-chain-one-submit.md`: 13 commands a frame instead of 43) |
| terrain `FrameTime` | A's | **-30 s** with s the per-command cost: at s = 0.9 ms about -27 ms; a gain only if the decision of that note reads "per command" (`s >= 0.5 ms and s >= 0.6c`, from A's `kickpair` lines at 400x300) |
| `kickpair` `post->geom` | about 1.09 ms queued | much sooner on the 2nd to 4th render of a command (the take-up is per command) |
| `verdict=`, pictures, errors | | **the same** (no ES 2.0 answer or picture changes) |

If A's `(four - one) / 3 < 0.3 ms`, the per-kick price is not in the submit
and this arm is worth nothing: drop it.

### Arm 7: three levels a render (image E, when on main)

**When on main** (`pvr-mip-three-levels`, knob off by default; `Backend`
option, name from its commit). Command: `tools/cts/pr-session.sh three --knob off --cases '216' --glmark2`.

| record line | A (off) | E, predicted (`pvr-mip-three-levels.md`, (f)) |
|---|---|---|
| `per frame: N kicks` (216) | 40.00 | **21.00** |
| `mipchains: 20 frames, X ms a frame` | about 46.15 | 46.15 - 19c: about **24 ms** at c = 1.15; about 34 ms at the other reading. Confirmed when the fall is at least 19c - 2 ms |
| terrain `FrameTime`, `kicks` | A's, 51 | A's - 23c: about **57 ms**; kicks about 29 a frame (51 less 23) at c = 1.15 (prediction; see `pvr-mip-three-levels-es2.md` for the picture change this knob would bring) |
| refract `FrameTime` | 35 ms | about 28 ms (-6c) |
| pictures, `verdict=` | the same | **the same**, within tolerance 8 (`pvr-mip-three-levels-es2.md`: the knob is the one that may move bytes; read that note's table before calling a mismatch) |
| kicks fall, ms do not | | not kick-bound (`am62p-pvr-mipmap-kicks.md`) |

Ran 2026-11-27 on the Verdin AM62P:

- Arm A `02a2ed23`: 216 at 40.00 kicks, 44.20 ms, PASS; terrain 80.011 ms
  and 51.01 kicks; refract 34.915 ms.
- Arm E `074492c5`: 216 at 21.00 kicks, 44.20 ms, PASS; terrain 74.189 ms
  and 28.01 kicks; refract 36.426 ms.
- Case 219: c = 0.35 ms.
- Pictures: 27 / 6 on both arms.

**Missed**, not kick-bound. The table and the records are in
`pvr-mip-three-levels.md`, "Measured on the Verdin AM62P (2026-11-27)".

## HWPerf arm: the firmware's own kick timings (image H, after `pvr-hwperf-enable`)

Host-written, **nothing here ran on a board**. One extra arm for the same
session. It splits the ~1.1 ms a queued mip kick (about 1.8 ms a kick in the
frame) into the firmware's take-up of the post and the GPU's execution, which
the host's reads cannot (`pvr-hwperf.md`, `am62p-slow-terrain.md`, "Open").
Needs main to carry `9f97313bc` (`pvr-hwperf-enable`, the knob and `pvr_fw_hwperf_drain`) and the reader
`driver/rust/src/gpu/pvr/hwperf.rs`; check `git log` for both first.

### What is wired, and what is not

On: the Kconfig knob **`CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF`** (`driver/zephyr/Kconfig:211`,
default off; buffer `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF_BUF_KB`, default 1024,
range 64 to 2048). `driver/src/pvr_fw_boot.c:430-436` passes
`YD_PVR_FWINIT_HWPERF` and the buffer size to the firmware init; the init logs
`HWPerf on: buffer <N> KiB at fw 0x.., filter 0x..` (`fwinit.rs:339`) or
`HWPerf: a <N> KiB buffer does not fit ...; HWPerf stays off` (`:362`).

**Not wired: no output path.** `pvr_fw_hwperf_drain()` (`pvr_fw_boot.c:450`,
declared in `driver/src/pvr_drv.h:87`) has **no caller** in gl_test, the
glmark2 sample or the driver. With the knob on and nothing else changed the
console shows only the boot line `HWPerf on`; the `pvr-hwperf` lines below are
never printed. So this arm cannot be run from main as it is. **Smallest
follow-up (do not do it here):** in `driver/tools/pvrlab/gl_test.c` case 216,
declare `extern int pvr_fw_hwperf_drain(void);` (gl_test does not include
`pvr_drv.h`) and call it once before the first measured frame (discards the
boot and warm-up stretch) and once after the last frame, **outside** the timed
span and before the case's own prints. Optional, same size: a call at the end of
each glmark2 scene in `driver/samples/zephyr/glmark2/src/main.cpp`; the buffer
is never freed, so a whole glmark2 run fills 1 MiB (the firmware then drops
packets, counted as `fw_drops=`), so use case 216 first. Also open: the
`ui32ExtJobRef` write in `render.rs`, which would tie packets to kicks; without
it `ext_job_ref` is 0 and a kick is told by order only.

### Build (image H, no repository file changed)

Same `<main>` commit as image A, plus that follow-up commit if it is not on
main yet (then say so in the record and take A from the same commit without
the knob). The knob is one more `-D` on the printed west line, as arm 2 does
for the tear frames (`common-images.sh` takes no extra argument):

```text
tools/cts/common-images.sh --dry-run --cases '216' am62p tools/cts/common-tree.txt build/rb/H GT
# append  -DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y  to the printed west build line, then run that line
tools/board.sh am62p run build/rb/H/GT/zephyr/zephyr.bin records/am62p/rb-H-gt
```

The off arm is **image A's** case 216 (same commit, `--cases` containing 216),
not a new build. For a glmark2 image (only once the glmark2 calls exist) do the
same with `GM` and `-DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y`. Keep `-DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF_BUF_KB=1024` the
default; a larger one risks the "does not fit" refusal.

**A GM image that drains around one scene, or sets the re-ring knob.** The
glmark2 sample has two options of its own, both off by default
(`driver/samples/zephyr/glmark2/Kconfig`, `src/gm_hwperf_scene.c`), so both
arms come from one main commit with no local patch. They are more `-D`
arguments on the west line that
`tools/cts/common-images.sh --dry-run am62p tools/cts/common-tree.txt <dir> GM`
prints (the line itself is the same with and without them):

```text
# HWPerf around terrain's first frames (the driver's knob and the sample's scene):
  -DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y '-DCONFIG_GLMARK2_HWPERF_SCENE="terrain"' -DCONFIG_GLMARK2_HWPERF_FRAMES=8 '-DCONFIG_GLMARK2_ARGS="-b terrain"'
# the re-ring arm of candidate 1 (alone for a glmark2 run, or with the line above):
  -DCONFIG_GLMARK2_PVR_WAIT_RERING=y
```

An image with either option prints `glmark2: options: hwperf_scene="..."
hwperf_frames=N (...), pvr_render_wait_rering=0|1` right after its
`glmark2: upstream` line: that line is the record's arm, and an image with
neither option does not print it. With a scene named, the buffer is drained
once when the scene's frames start (`glmark2-hwperf: scene <name>: mark begin`
to `mark end`: the boot and the set-up, not a measurement) and once after each
of its first N frames. Before each frame's drain there is one line,
`glmark2-hwperf: frame <i>: cntvct a..b cntfrq f cr_timer a..b frame_us u
reposts a..b (+d) kicks_done a..b (+d)`: the CPU counter and `RGX_CR_TIMER` at
the frame's start and end, and the driver's re-post total
(`pvr_render_reposts`) and completed kicks at both. A frame with `+1` re-post
is one whose fence was met after the 20 ms re-post; its `pvr-hwperf` lines
follow, up to `glmark2-hwperf: frame <i>: drain end`. The swap does not wait
for the frame's own last kicks, so their packets are in the next frame's
drain. Name one scene in `CONFIG_GLMARK2_ARGS` too: a whole scene list
overflows the buffer before the named scene starts (`fw_drops=` on the mark's
drain says so). A scene named without `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF` makes
no drain, and the options line says so. Neither option is for a score.

**The re-attach guard arm.** `CONFIG_GLMARK2_REATTACH_SAME_KEEPS` (default n)
makes the glmark2 sample call `gl_set_reattach_same_keeps(1)` once after the
EGL/GL context is made current, so glmark2 shadow's per-frame re-attach of its
depth texture adds no clear kick. An arm line for the staging:
`PVR_ARM='shadow-guard:CONFIG_GLMARK2_REATTACH_SAME_KEEPS=y' tools/cts/board-stage.sh am62p common`.
The image prints `glmark2: gl_set_reattach_same_keeps(1)` at start; not for a
score.

### Lines to read

In the gl_test log, after the case's drain call (`hwperf.rs:831-877`, `Inf`
level, so check the log level shows them):

```text
pvr-hwperf: from=F widx=W wrap=.. size=.. fw_drops=D packets=P dropped=.. other=.. tasks=T unmatched=.. open=.. overflow=.. span_ticks=.. span_ns=.. err=..
pvr-hwperf lane=ta tasks=.. gpu_ticks=.. gpu_ns=.. k2s_n=.. k2s_ticks=.. k2s_ns=..
pvr-hwperf lane=3d tasks=.. gpu_ticks=.. gpu_ns=.. k2s_n=.. k2s_ticks=.. k2s_ns=..
```

(more `lane=` lines only for lanes that ran: `3dspm` is a partial render,
`3dtq` the transfer queue.) Fields:

- `gpu_ticks` / `gpu_ns`: sum over the lane's tasks of finish less start.
- `k2s_ticks` / `k2s_ns` over `k2s_n` tasks: sum of start less the stamp of the
  last firmware background-task start before it (`Task::kick_to_start_ticks`,
  `hwperf.rs:555`), the firmware's take-up of the KCCB post. A task with no
  background stamp before it is not counted (`k2s_n < tasks`).
- **The core clock** is `PVR_CORE_CLOCK_HZ` = 800 MHz (`pvr_fw_boot.c:283`),
  passed by `pvr_fw_hwperf_drain`; the timer is `RGX_CR_TIMER`, 1 tick per 256
  core clocks, so `ns = ticks * 256 * 1e9 / 800e6 = ticks * 320`
  (`ticks_to_ns`, `hwperf.rs:714`; test `:1118`). The `*_ns` fields are
  already converted. **Check the clock**: `span_ns` of a drain over the timed
  frames must equal the case's own wall time (`gl_test: mipchains: 20 frames, X
  ms a frame` times 20) within a few percent; if not, the 800 MHz is wrong and
  every ns below scales by the ratio. (Not yet checked on a board.)
- `fw_drops` 0 and `dropped` 0, `err=None`, `unmatched`/`open` 0 or 1 (a wrap
  mark cuts a task: `wrap` changed between `from` and `widx`), else the
  summary is partial and the run is void for the ratios.

### From the lines to ms a kick

Drain once before and once after the 20 measured frames. Case 216 has 40 kicks
a frame (800 over 20 frames; the gl_test line `per frame: N kicks`). Terrain
has 5 chains of 9 kicks (`am62p-pvr-mipmap-kicks.md`; 51 to 52 kicks a frame in
all). Then, over the stretch:

```text
3D GPU ms a kick   = lane=3d gpu_ns / lane=3d tasks / 1e6
TA GPU ms a kick   = lane=ta gpu_ns / lane=ta tasks / 1e6
take-up ms a kick  = lane=3d k2s_ns / lane=3d k2s_n / 1e6
share of a kick    = (3D ms + take-up ms) against the case's X ms a frame / kicks a frame
```

`tasks` should equal the kicks (800), a check of the reader. Kicks of a chain
are queued behind each other, so a kick's `k2s` includes waiting for the
previous kick's 3D: take-up less the previous kick's `gpu` is the firmware's
own latency; the totals only bound it (`Task::prev_finish` is not printed).
That is why the case 219 pair (`kickpair`, an idle GPU, arm 2) is read beside
it: its `post->geom` of 120 to 140 us is the idle-GPU floor.

### Hypotheses and the record values

Prior (`am62p-slow-terrain.md`): GPU busy about 0.19 ms of about 1.1 ms a
queued kick, about 0.9 ms between the post and the geometry fence.

| reading | firmware latency (kick to start) | GPU execution |
|---|---|---|
| **confirms** | `k2s_ns / k2s_n` **0.7 to 1.0 ms**, about the same on every kick (a fixed per-post cost), and `3d gpu_ns / tasks` **0.1 to 0.3 ms** and `ta` under 0.1 ms; their sum is within 10 % of the frame's ms a kick | the opposite row |
| **refutes** | `k2s` under **0.3 ms** a kick (near the 0.12 to 0.14 ms idle floor) | `3d gpu_ns / tasks` **0.8 ms or more**, i.e. GPU busy about the whole kick; then `pvr-fence-wait.md`'s fence-read reading is wrong and path A or fewer tiles matters, not the doorbell/latency route |
| **in between** | `k2s` 0.3 to 0.7 ms and `3d` 0.3 to 0.8 ms: both pay; rank by which is larger and which a fix can move |  |

Also read: `k2s` that grows along a chain (the first kick low, the later ones
high) is queueing behind the GPU, not firmware latency; `lane=3dspm` with
tasks above 0 means mip kicks are partial-rendering (extra GPU time the host
did not know of); `fw_drops` above 0 voids the run. The 20 ms fence
(`reposts` of arm 1) is a separate stall: the HWPerf stretch of a frame with a
re-post shows a `k2s` of about 20 ms on one kick. Each reading is a prior to
check against the record, not a result.

### Noise check: the reading must not move what it measures

HWPerf adds firmware work (a packet per task and per event, and UFO packets)
and, in the follow-up, a drain between frames. Compare, same commit, same
case, A (knob off) against H (knob on):

| record | requirement |
|---|---|
| `gl_test: mipchains: 20 frames, X ms a frame` | `|X_H - X_A|` under **1 ms** (run-to-run spread about 1 ms, `pvr-rering-knob.md`); take A and H twice each if the lease allows and compare the spread of the pairs |
| `per frame: N kicks`, `reposts R over 20 frames` | equal on both arms (a changed count means the knob changed the schedule) |
| `TA|3D ... us, wall ... us` | within the same noise |

Beyond 1 ms, report the difference as the cost of HWPerf itself (the first
board check `pvr-hwperf-enable` leaves open) and do not use H's ms a kick for
the frame's budget, only for the ratio of take-up to GPU time. The drain's own
console print must stay outside the measured span: a UART print of five lines
between frames is a time the frame loop would otherwise count.

## After the session

Per arm: `docs/notes/` record with `<main>` and each experiment commit, the
`verdict=` line, the records path (`records/am62p/...` or
`tools/cts/log/<date>-pr-<name>/`), the table above filled in. No figure is
written into `README.md` or another document. A figure that is a defect is a new issue; the outcome rows
go into the #1199 comment. The `am62p-board-before` item writes the baseline
and camera result; `pvr-mip-tail-e1-board` the E1 and re-ring rows;
`am62p-board-after` the final comment.

## What this note does not settle

- The exact option names of arms 6 and 7: they are not on main.
- Whether `common-images.sh` accepts `EXTRA_CFLAGS` for the tear frames
  directly: `am62p-flip-latch.md` says to append it to the printed west line.
  Run `--dry-run` first.
- The HWPerf split of the 0.9 ms: the knob is on main but nothing calls the
  drain (see the HWPerf arm); it needs the gl_test call first.

## dEQP-GLES3 tree session

Plan #400, item `runbook-gles3`. How a session runs rows of
`tools/cts/am62p-gles3-tree.txt` (49 rows, generated by
`tools/cts/gen-am62p-gles3-tree.py`; row N is image `img<N+1>`, rows counted
from 0 as `board.sh tree` counts them). Written from the scripts at
`841ee7ca`. **Nothing here ran on a board.** The board's login and console
come from the environment only: `BOARD_HOST` (else the lease's
`RESOURCE_AM62P_SSH`) and `BOARD_UART` (else
`RESOURCE_AM62P_CONSOLE_HOST:RESOURCE_AM62P_CONSOLE_PORT`), as the
`tools/cts/board-stage.sh` header says; ask the farm (`ask_farm`), never
write them into a file. A tool marked "(when present)" is not on main at
`841ee7ca`; use it only once it is.

### 0. Before the board

1. The commit: an origin/main commit, checked out detached
   (tools/cts/README.md section 2d). Note its sha8; every image and every
   result of the session names it.
2. The table is the generator's: `tools/cts/gen-am62p-gles3-tree.py --check`
   and `tools/cts/check-gles3-tree.py tools/cts/am62p-gles3-tree.txt` (its
   verdict line must say 49 images and 0 not matched, 0 matched more than
   once, 0 empty images).
3. The firmware header: `driver/src/fw/pvr_fw_blob.h` (gitignored, never committed), copied from
   `$PVR_FW_BLOB` (`export $(tools/cts/deps-env.sh am62p | xargs)`), never
   committed.
4. A stale one-shot: `tools/board.sh am62p disarm`. `board-stage.sh` removes
   a leftover `once-*.bin` from the board's stage directory itself.
5. The console is the bridge's main_uart0 port:
   `python3 tools/am62p_netboot_uart.py probe "$BOARD_UART"`. Under a farm
   console lease use the feed bridge (tools/cts/README.md, "The console under
   a farm console lease").
6. (when present) `tools/cts/am62p-gles3-preflight.sh` checks env, table and
   images in one command.

### 1. The images, from an origin/main commit only

`tools/cts/board-stage.sh am62p gles3` builds the images with
`tools/cts/am62p-deqp-images.sh` (`DEQP_MODULE=gles3`; the gles3 stage 1 is
`GLES3_WORK`, else `<DEQP_WORK>-gles3`, built by `cts-build-zephyr.sh
MODULE=gles3` when it is missing) into `build/deqp/am62p-gles3-<sha8>`, and
then runs `tools/board.sh am62p tree` into `records/am62p/deqp-gles3-<sha8>`
(tools/cts/README.md section 2e). `board-stage.sh am62p deqp` is the
**GLES2** tree (`am62p-full-tree.txt`); the GLES3 tree is the `gles3` set.
`TREE_ROWS=0-10` builds and runs only those rows. Dry run first (no deps
layout, no board):

```sh
BOARD_STAGE_DRY_RUN=1 TREE_ROWS=<rows> tools/cts/board-stage.sh am62p gles3
```

The images alone, the command `board-stage.sh` prints:

```sh
DEQP_MODULE=gles3 DEQP_WORK=<gles3 stage 1> TREE_ROWS=<rows> \
  tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt \
  build/deqp/am62p-gles3-<sha8> <sha8> >> build/deqp/am62p-gles3-<sha8>/build.out
```

`DEQP_PVR_NATIVE_3D=0|1` and `DEQP_PVR_INSTANCE_DIVISOR=0|1` are arms: they
add `-n3d<v>` / `-idiv<v>` to both directory names and to
`stage-notes.txt`. A run for the not-pass TSV leaves both unset.

### 2. The run: one row is one image, under the 600 s watchdog

Each row boots one image. The RTI watchdog
(`CONFIG_YAKOGL_AM62P_WDT_SECONDS`) resets the SoC 600 s after the boot if
the image has not ended. The capture must outlast that reset, so the run
uses `RUN_BOUND` of at least 900 and `RETURN_BOUND=240`
(`docs/notes/pvr-3d-mipmap-hang.md` sections 7 and 8; board.sh's own default
for a dEQP image is 780/180). `BOARD_MUSTPASS` names the GLES3 list, else the
tally reads the GLES2 one. On the AM62P `TREE_RETRIES` is 0: a refusal stops
the chain.

```sh
BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
RUN_BOUND=900 RETURN_BOUND=240 TREE_ROWS=<rows> \
  tools/cts/board-stage.sh am62p gles3
```

or, to write the record straight into its session directory (step 5), the
tree by hand once the images are built:

```sh
BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
RUN_BOUND=900 RETURN_BOUND=240 TREE_ROWS=<rows> \
TREE_IMAGE_DIR=build/deqp/am62p-gles3-<sha8> TREE_TAG=<sha8> \
  tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record dir>
tools/board.sh am62p tally <record dir>
```

Read one `board.sh am62p img<N>-<sha8> rc=... verdict=...` line per row.
Only `verdict=done` with `resets=0` is a clean row. Not clean:
`done_with_resets`; `done_stopped` (dEQP ended itself, `complete=0`);
`done_lossy` (the capture lost result lines: rerun the row); `scan_failed`
(rc 4, the transport: rerun the row); a row the watchdog ended (the RTI reset
is in its capture: `RTI feeder lifetime over`, then a new `U-Boot SPL`
banner, no `deqp: summary`). Keep each row's `back_after`: rows near 600 s
are the next to split. In the 49-row table each 3D `*_linear_mipmap_linear`
case of `texture.filtering.3d.formats` and `3d.sizes` (the old images 20
and 21, #1285) is a row of its own; #1285 needs 0 resets on all of them.

### Our image booted, not Linux

`uboot-mmc` boots our image through the U-Boot one-shot
(`tools/uboot-netboot-lib.sh`; `docs/notes/am62p-netboot.md`,
`docs/notes/am62p-direct-boot.md`). A row's `console.txt` shows, in order:

- `yakogl-netboot: once=<token>`, `yakogl-netboot: cleared`,
  `yakogl-netboot: go 0x82000000`: the one-shot fired and the image loaded;
- `*** Booting Zephyr OS build ...` and `rti_arm: armed ...` (board.sh's
  AM62P marker), then dEQP's `Test case '...'` lines and `deqp: summary` /
  `deqp: done:`;
- only after that, the next `U-Boot SPL` banner and `Starting kernel ...`.

`Starting kernel ...` and a Linux `login:` prompt **without** the Zephyr
banner before them mean our image never ran: `yakogl-netboot: mmc load
failed, booting Linux`, `saveenv failed, booting Linux`, or no `once=` line
at all (the hook did not fire; `tools/board.sh am62p status` shows the env).
That row is a boot failure, not a result: fix the boot and rerun it. A
console that shows only a login prompt before the first row is Linux as it
was left, not our image: probe the console and check the board with
`tools/board.sh am62p status` before starting.

### 3. An aborted or overrun row: re-split and rerun

A row that ends without a result for every case (watchdog reset,
`done_stopped`, a GPU hang) is split in the generator, never by hand in the
table:

1. Name the slow unit from the console (`Test case` lines and their times).
2. Change `tools/cts/gen-am62p-gles3-tree.py`: `ISOLATE` (each
   `_linear_mipmap_linear` case of a unit in its own image), `OWN` (a unit in
   an image of its own), `SPLIT` (divide by the next name level), `WEIGHT` (a
   unit's cases count N times against `MAX_CASES`), `NARROW` (only a unit's
   mustpass names). Regenerate with `tools/cts/gen-am62p-gles3-tree.py`,
   then run it with `--check` and `--self-test`, and
   `tools/cts/check-gles3-tree.py tools/cts/am62p-gles3-tree.txt`.
3. Land that change on origin/main, generator and table in one commit.
4. Build the new rows from that main commit and rerun them (steps 1 and 2,
   `TREE_ROWS=<new rows>`). A re-split renumbers the rows after it: a
   slice's `scope=` names the rows of the table it ran, with the table's
   commit when the table has changed since.
5. (when present) `tools/cts/am62p-gles3-resplit.py` turns the aborted row
   into the generator change and the rerun row list.

### 4. The result: a slice, and the cause family of each new case

The session's result is a slice under `tools/cts/log/`
(`tools/cts/log/README.md`, "The slice format"):
`<date>-am62p-gles3-<sha8>[-rowsAA-BB]/` with `slice.txt` (`board=am62p`,
`set=gles3`, the full commit, the run date, `result=cases`,
`scope=rows AA-BB of tools/cts/am62p-gles3-tree.txt`) and the redacted
per-row consoles. Write its `cases.tsv` from the consoles and check it:

```sh
python3 -I tools/cts/slices.py cases tools/cts/log/<slice>
python3 -I tools/cts/slices.py check tools/cts/log/<slice>
python3 -I tools/cts/slices.py state --board am62p --set gles3 --mustpass tools/cts/gles3-mustpass.txt
```

A rerun of rows at a later commit is a slice of its own; `state` takes each
case from the newest slice that has it. Then every case that did not pass
needs exactly one cause family:

```sh
python3 -I tools/cts/slices.py families --board am62p --set gles3 --rules tools/cts/am62p-gles3-families
```

After the view it lists each case no family takes (`no family names: ...`)
and each rule that no longer matches a case (`rule matches no not-pass
case: ...`, a fixed cause: delete the rule, or the file when it was the
last); it exits 1 only for a case two families take. Add the rules to the
family's file (`tools/cts/am62p-gles3-families/<family>.txt`, one a line: a
case glob, a tab, a message regex); a new cause is a new file whose `#`
lines say where the outcome is decided and the issue. The slice's pull
request needs none of this: the gate does not read the tree's slices
against the family files.

Before the slice is made, `tools/cts/gles3-notpass.py --splice` can still
write a not-pass TSV in the session's working directory (not in the tree)
for the one-build check `tools/cts/check-gles3-notpass-run.py <TSV>
tools/cts/am62p-gles3-tree.txt` and the plan's acceptance
`tools/cts/am62p-gles3-acceptance.sh --tsv <TSV>`. (when present)
`tools/cts/am62p-gles3-report.py` prints the per-row table and the #1285
section.

### 5. Records

One directory per session, `records/am62p/<YYYYMMDD-HHMM>-<name>-<sha8>/`
(gitignored: `records/*` in `.gitignore`): the tree's per-row directories,
the `board.sh` verdict lines, `build.out`, `stage-notes.txt` and the tally.
`board-stage.sh` writes `records/am62p/deqp-gles3-<sha8>`; run the tree by
hand with the session directory as its outdir (step 2), or move the record
there. Redact before anything is quoted or copied:

```sh
python3 tools/cts/console-redact.py records/am62p/<YYYYMMDD-HHMM>-<name>-<sha8>
```

A directory is walked and its files rewritten in place: dotted quads become
`<addr>` (the dEQP version token stays readable), UART paths `<uart>`, home
paths `<home>`. With a `README.md` in the directory,
`console-redact.py --check-readme <dir>` checks its first `commit: <40-hex>`
line; (when present) `tools/cts/am62p-session-readme.py` writes it. Figures
go into the commit message, the TSV and the issue; no per-session file goes
into the tree.

### 6. gl_test ES 3.0 cases 196-205, at the same commit

After the tree rows, from the same commit, one gl_test image with the ES 3.0
cases:

```sh
tools/cts/common-images.sh --cases 196,197,198,199,200,201,202,203,204,205 \
  am62p tools/cts/common-tree.txt build/common/am62p-es3-<sha8> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run \
  build/common/am62p-es3-<sha8>/GT/zephyr/zephyr.bin <record dir>/gltest-es3 gltest-es3
```

Use a new image directory when the case list changes (a build made with
other arguments is refused). The expected readings are in the cases
(`driver/tools/pvrlab/gl_test.c`, tools/cts/README.md section 2): 196 `occl`
q0 to q4 `available 1` with 0, 1, 0, 1, 1; 202 `blitconv` 12 / 12; 203
`tfcap` 9 / 9; 204 `srgb` 8 / 8; 205 `mappbo` 15 / 15. A clean run is
`verdict=done` with `resets=0`; redact the record as in step 5. (when
present) `tools/cts/am62p-gltest-es3-verdicts.py` turns the serial log into
PASS/FAIL per case, the verdict and the resets.

## Wait arms (candidates 1 and 7)

Plan #518, item `ab-decision-rule`, written on the host before any run:
the pre-registered A/B/C/D rule for the item `board-ab-wait`, four glmark2
images of one origin/main commit `<main>`. Candidate 1 is the once-a-frame
20 ms fence (`am62p-slow-terrain.md`, "Fix candidates, ranked", 1; the
knobs' Kconfig help says of it); candidate 7 is the fence wait ending on
the GPU interrupt instead of the poll (candidate 7 there, `pvr-fence-wait.md`).
This section is rules only: no figure, score or commit of the session
appears here; the results are the slices (below) and the issue comment.

### The arms and their Kconfig lines

Each arm is the **same** `<main>` commit (an origin/main commit, fetched,
its sha8 noted; the four slices share that one sha8), the **same** glmark2
image build (the sample's defaults: 800x600, the default scene list), and
**one** added Kconfig line. Nothing else may differ between the images.

| arm | slice suffix | extra Kconfig line(s) | what it tests |
|---|---|---|---|
| A | `-ab-a` | none (the defaults; the wait knobs' defaults are `tests/pvr_wait_knobs.rs`'s contract) | the baseline: the 20 ms re-post and the poll as they are |
| B | `-ab-b` | `CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y` (equivalently `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS=1`; the bool is period 1 and wins over the int) | candidate 1: does a doorbell alone end the 20 ms fence |
| C | `-ab-c` | `CONFIG_YAKOGL_DRV_GPU_PVR_REPOST_EARLY=y` (its `CONFIG_YAKOGL_DRV_GPU_PVR_REPOST_MS` defaults to 2; equivalently `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS=<1..19>` without the bool). One C per session: if the session tries a second millisecond, a new suffix (`-ab-c` stays the first) | candidate 1: is the 20 ms re-post itself the stall |
| D | `-ab-d` | `CONFIG_YAKOGL_DRV_GPU_PVR_IRQ_WAIT=y` | candidate 7: the interrupt instead of the poll |

The B and C knobs are on main (they default off; `driver/zephyr/Kconfig`).
**D's knob is not on main** until the plan's `irq-wait-knob` item lands
(the design is `irq-wait-design`, `docs/notes/pvr-irq-wait.md`): check
`driver/zephyr/Kconfig` for `YAKOGL_DRV_GPU_PVR_IRQ_WAIT` at `<main>`
first; if it is absent, skip D and say so in the session record and the
issue comment -- do not build D from a non-main commit.

C's knob is **not shown to be safe** (its Kconfig help: the re-posted copy
reaches the firmware while the kick may still be queued, at a few
milliseconds). That is exactly what this arm measures: an arm whose
pictures, GL errors or HWR change is a finding, not a winner, and becomes a
new issue with the log.

### How the lines reach the image -- and what is missing

`tools/cts/board-stage.sh am62p common` builds the glmark2 image through
`tools/cts/cts-common.sh am62p build` -> `tools/cts/common-images.sh`, and
**neither takes an extra Kconfig line for a row**: `common-images.sh` has
`--cases` (gl_test rows only, `CONFIG_GL_TEST_CASES`) and `--pipe`, and
`MSAA_FBO=1` adds `-DEXTRA_CONF_FILE=msaa-fbo.conf` to gl_test rows only
(`common-images.sh:174-184`). `tools/cts/pr-session.sh` passes a fixed set
(`--knob` is `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`, `--one-in-flight`
the glmark2 one-kick option) and no free-form `-D`. **What `board-ab-wait`
must add** (its code item, before the session): one way to append `-D`
arguments to the glmark2 row -- for example a `COMMON_GM_EXTRA_CONF`
environment variable that `common-images.sh`'s `row_args` appends verbatim
to `ARGS` when the row is `glmark2` (the args hash, `args_key`, then tells
the arms' build directories apart by itself, which the resume logic needs
anyway), passed through `cts-common.sh` untouched. Until it exists, the
manual route, per arm, from a clean checkout at `<main>`:

```text
tools/cts/common-images.sh --dry-run am62p tools/cts/common-tree.txt build/ab/<arm> glmark2
# takes the printed argument list, appends the arm's -DCONFIG_...=y line, and runs
# west build -p always -b <ZBOARD> -d build/ab/<arm>/glmark2 driver/samples/zephyr/glmark2 --
#   <the printed arguments, plus the arm's line>
tools/board.sh am62p run build/ab/<arm>/glmark2/zephyr/zephyr.bin records/am62p/ab-<arm>
```

(the dry-run line prints `<label> <sample> -b <board> <args...>`; the west
command is the one `common-images.sh:261-262` prints into each row's log).
A build directory of one arm is never reused for another (the resume logic
refuses arguments that differ; with the manual route, one directory per
arm keeps them apart regardless). Arm A is a plain
`tools/cts/board-stage.sh am62p common` at the same `<main>`, or the same
manual build without an extra line; both are arm A.

### The slices

One slice per arm, same sha8, the run day's date
(`tools/cts/log/README.md`, "The slice format"; words as suffixes):

```text
tools/cts/log/<date>-am62p-glmark2-<sha8>-ab-a/
tools/cts/log/<date>-am62p-glmark2-<sha8>-ab-b/
tools/cts/log/<date>-am62p-glmark2-<sha8>-ab-c/
tools/cts/log/<date>-am62p-glmark2-<sha8>-ab-d/
```

Each holds `slice.txt` with `board=am62p`, `set=glmark2`,
`commit=<the full 40-hex sha of <main>>`, `date=<date>`, `result=cases`,
`value=ms`, and `variant=` naming the arm (`rering-every-ms`,
`repost-early`, `irq-wait`; arm A carries no `variant`: it is the default
build). Each arm's pull request adds that slice directory and nothing
else. Check each before it is committed:

```text
python3 -I tools/cts/slices.py check tools/cts/log/<date>-am62p-glmark2-<sha8>-ab-<x>
```

The pictures are judged against the `am62p` column of
`tools/cts/glmark2-pictures.txt` as usual (`tools/cts/common-tally.py
--gm-pictures <console> am62p`, per its header); the split (match /
animated mismatch / no reference, per scene) of every arm is written into
the issue comment beside arm A's, never into a document.

### The win rule

Read the same lines in every arm's record
(`glmark2-frame: [terrain] ...: gl G, swap S, show H, other O, frame F`,
`glmark2-counters: ... [terrain] ... reposts R ... wait_timeouts W ...`,
the re-post lines, the verdict line):

1. **A run is valid only with `verdict=done` and 0 resets.** An arm that
   does not reach it is out of the rule, whatever its ms; a reset or a
   hang under an arm's knob is that knob's finding (a new issue with the
   log), and C's especially (the Kconfig help's safety caveat).
2. **The picture split is equal to arm A's**: every scene's judgement
   against the `am62p` column (match, animated mismatch, no reference) is
   the same in the arm as in A, per scene. An arm whose split differs is
   out of the rule for the same reason as 1 says: a picture change is a
   finding first. (An arm that only re-times the fence is not expected to
   move a picture; a moved picture means the knob changed what is drawn,
   not merely when.)
3. **The re-post lines say what the knob did.** Arm A prints
   `render: fence N (frame fence) not moved at 20 ms, re-posted 1 kick(s)
   (M so far) site=<site> last_posted=<k>` lines over terrain and a
   `reposts` count in its `glmark2-counters` line. In B the count falls
   toward 0 if a doorbell alone ends the fence; in C the line names the
   arm's millisecond in place of 20 and the count moves accordingly. The
   counts are read, and quoted in the issue comment, not turned into a
   threshold here.
4. **The winner is the arm with the lowest terrain `frame F`** among the
   arms that pass 1 and 2, **by more than the run-to-run spread** (about
   1 ms between runs, `pvr-rering-knob.md`): take each arm twice where
   the lease allows and require the gap against arm A's nearer runs to
   exceed the spread of A's own pair. Inside the spread: **no winner**;
   the rule then says so, and the knobs stay default-off. The other
   scenes' `frame F` (shadow, refract) are recorded per arm; they do not
   decide (they are the slow-terrain note's other candidates' business).
5. The winning arm's knob stays **default off** on main; the
   confirmation run (`confirm-winner`) re-checks the pictures against the
   `am62p` column, and reruns dEQP-GLES2
   `texture.mipmap.2d.generate.*` when the winner changes the mip chain
   (B and D change no command: no rerun; C re-posts a KICK: rerun).
   The landing pull request is the knob's own, ordered after this
   session, not part of it.

Order of the session: A first (every arm compares to it), then B, C, D.
Cut order if the lease ends early: D, then C, then B; A's record is never
dropped.
