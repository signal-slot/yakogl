<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: HWPerf per-kick timings of gl_test case 216 (the mip chains), knob on against knob off

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6c5b8a70`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #329, item `am62p-hwperf-board` (#1199). This is the board run of the HWPerf arm
of `am62p-board-runbook.md` ("HWPerf arm"). It ran on the Verdin AM62P
(`target:am62p`, `target:am62p-console`) on 2026-12-01, from origin/main
**`d6a14ec39`**. That commit carries everything the arm needs: the gl_test drain calls
(`54aee6d1c`, `pvr-hwperf-caller`), the `ui32ExtJobRef` write (`8906a0fba`,
`pvr-hwperf-jobref`), the read index handed back (`5e2271456`) and
`tools/pvr-hwperf/decode.py` (`0f179a05a`). No repository file changed for
the session. Image C below is a local experiment that is never committed.

## Images and runs

Every image is the gl_test sample with `CONFIG_GL_TEST_CASES="216"`. The line
`tools/cts/common-images.sh --dry-run --cases '216' am62p tools/cts/common-tree.txt <dir> GT`
prints the west line, and each image adds to it as follows:

| image | built as | sha256 (16) | build line |
|---|---|---|---|
| A, knob off | `common-images.sh --cases '216' am62p ... GT` | `13c5efcc8b53131b` | `sample: build tree=d6a14ec39 table=6c5b8a70` |
| B, knob on | the printed west line plus `-DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (buffer default 1024 KiB) | `3ba4c45839a175e1` | `tree=d6a14ec39` |
| C, diagnostic | B plus one edit, `HW_DATA_SIZE` 60 -> 56 in `driver/rust/src/gpu/pvr/hwperf.rs:180`, reverted after the build | `428b8e1354cd50bd` | `tree=d6a14ec39-dirty` |

C exists because B's reader stops on the first hardware packet (see "Reader
defect"). Without C, the session has no per-kick figure.

**How the runs were made.** `tools/board.sh am62p run` refused at the console
step. The leased console's MCP holds the serial bridge, the bridge takes one
client (`capture: the bridge ... is busy`), and board.sh has a console-file mode
for the Pi 5 only (`uart_is_file`, `tools/board.sh:809`). The AM62P route
needs the console, so each run was made by hand with the steps of board.sh's
uboot-mmc route as its `--dry-run` prints them: copy the image to
`/var/yakogl/once-<token>.bin` and check its sha256 on the board, then
`fw_setenv yako_once/yako_src=mmc/yako_file`, then reboot. The console was read
through the MCP. After each run `yako_once` read empty and the staged image was
removed. So **no run directory, INDEX.txt or `verdict=` line exists**. Each
run's record is its lines below plus the byte range of the leased console's
transcript on the farm (column "console bytes"). The verdict column holds the image's own end
lines (`gl_test: all: 0 of 1 cases failed`, `gl_test: OK (rc=0)`,
`GPU recoveries 0 (HWR counter 0)`), not board.sh's line.

| run | image | console bytes | verdict (image's own lines) | ms a frame | wall (CR_TIMER) us a frame | kicks a frame | reposts | case 216 |
|---|---|---|---|---|---|---|---|---|
| A1 | A | 107..28396 | 0 of 1 failed, OK (rc=0), HWR 0 | **44.25** | 44204 | 40.00 | 0 | PASS |
| A2 | A | 86431..114543 | 0 of 1 failed, OK (rc=0), HWR 0 | **44.20** | 44238 | 40.00 | 0 | PASS |
| B1 | B | 28396..52417 | 0 of 1 failed, OK (rc=0), HWR 0 | **50.00** | 50041 | 40.00 | 0 | PASS |
| B2 | B | 109580..143524 | 0 of 1 failed, OK (rc=0), HWR 0 | **50.05** | 50059 | 40.00 | 0 | PASS |
| C1 | C | 52417..81469 | 0 of 1 failed, OK (rc=0), HWR 0 | **50.00** | 50023 | 40.00 | 0 | PASS |
| C2 | C | 143524..172683 | 0 of 1 failed, OK (rc=0), HWR 0 | **50.05** | 50023 | 40.00 | 0 | PASS |

TA busy, 3D busy and TA|3D (`gl_test.c:20632`, the busy-cycle counters at
800 MHz) are the same on every run within 4 us: 653 to 657, 7459 to 7466 and
7917 to 7923 us a frame.

## The cost of HWPerf itself (noise check)

The runbook requires `|X_H - X_A|` under 1 ms. The measured gap is
**5.80 ms a frame** (B and C mean 50.03, A mean 44.23), and the spread within
each arm is 0.05 ms. Per kick that is **0.145 ms**, about 13 % of the frame.
Kicks (40.00), reposts (0), TA, 3D and TA|3D busy are equal on both arms.
**HWPerf does not change the GPU's work. It lengthens the wall time between kicks.** That is
firmware work per packet (about 16 packets a kick: 12949 packets / 800 kicks)
on the kick path. So, as the runbook says, the knob-on figures below serve
only for ratios, not for the knob-off frame's budget. The drains themselves
sit outside the timed span (`gl_test.c:20586-20619`).

## The drain lines (C, between the case 216 markers)

The measured drain (the second one; the first only moves the start mark):

```text
C1  pvr-hwperf: from=36880 widx=851784 wrap=0 size=1048576 fw_drops=0 packets=12949 dropped=0 other=687 tasks=1600 unmatched=0 open=0 overflow=0 span_ticks=2819644 span_ns=902286080 err=None
C1  pvr-hwperf lane=ta tasks=800 gpu_ticks=200966 gpu_ns=64309120 k2s_n=800 k2s_ticks=6102628 k2s_ns=1952840960
C1  pvr-hwperf lane=3d tasks=800 gpu_ticks=615099 gpu_ns=196831680 k2s_n=800 k2s_ticks=5002058 k2s_ns=1600658560
C2  pvr-hwperf: from=36880 widx=852840 wrap=0 size=1048576 fw_drops=0 packets=12967 dropped=0 other=687 tasks=1600 unmatched=0 open=0 overflow=0 span_ticks=2819645 span_ns=902286400 err=None
C2  pvr-hwperf lane=ta tasks=800 gpu_ticks=199863 gpu_ns=63956160 k2s_n=800 k2s_ticks=6101355 k2s_ns=1952433600
C2  pvr-hwperf lane=3d tasks=800 gpu_ticks=615767 gpu_ns=197045440 k2s_n=800 k2s_ticks=4999484 k2s_ns=1599834880
```

Every requirement holds: `fw_drops=0`, `dropped=0`, `err=None`, `unmatched=0`,
`open=0`, `overflow=0` and no wrap. TA and 3D each have **800 tasks**, which equals the
800 kicks of `per frame: 40.00 kicks (800 over 20 frames)`, so the reader
checks out. No other lane ran (no `3dspm`, so the mip kicks do not
partial-render). `decode.py` on these lines prints the same means (TA 80.386
us, 3D 246.040 us for C1).

## Clock check

- **CR_TIMER is at 800 MHz / 256.** At boot, `GPU core clock measured: 800 MHz (CR_TIMER 31252 ticks in 10 ms)`
  (`pvr_bringup.c:243`). The case's `wall` (CR_TIMER at
  `0x0160`, times 256, divided by 800 MHz, `gl_test.c:20635`) agrees with its
  ARM-timer ms within 0.1 % on all six runs (50023 us against 50.00 ms).
- **HWPerf's stamps do not match it.** The measured drain's `span_ns`
  is 902.29 ms, and the timed span is 20 x 50.023 = 1000.46 ms. The ratio is
  **0.902**, 9.8 % short, where the runbook asks for "within a few percent". The
  first packet comes when the first frame's first kick posts and the last one
  when the last 3D finishes, before the `glFinish` that ends the span returns.
  The ends can hold a few ms, not 98 ms. So the packet timestamp
  (`ui64Timestamp`) does not advance at CR_TIMER's 3.125 MHz across this
  stretch. `hwperf.rs:28-33` already marks the stamp's unit as not known from
  the headers. C1 and C2 give the same span to one tick (2819644, 2819645),
  and their CR_TIMER walls are also equal (50023 us a frame). The runs are
  this repeatable; that alone does not say what the stamp counts.
- What follows gives each ns figure **two ways**: at 320 ns a tick
  (`ticks_to_ns`, 800 MHz), and scaled by 1000.46 / 902.29 = **1.109** (354.8 ns a tick, the
  runbook's rule "every ns below scales by the ratio"). Which one is right is
  open (new issue 3 below).

## Per kick

C1 and C2 differ by under 0.6 %. The figures are their mean, over 800 tasks a lane:

| per kick | ticks | at 800 MHz | scaled x1.109 |
|---|---|---|---|
| 3D GPU (`lane=3d gpu_ns / tasks`) | 769.3 | **0.246 ms** | 0.273 ms |
| TA GPU (`lane=ta gpu_ns / tasks`) | 250.5 | **0.080 ms** | 0.089 ms |
| kick-to-start, 3D (`k2s_ns / k2s_n`) | 6251 | 2.000 ms | 2.218 ms |
| kick-to-start, TA | 7627 | 2.441 ms | 2.707 ms |
| the frame's wall a kick, knob on (C) | | 1.251 ms | |
| the frame's wall a kick, knob off (A) | | 1.106 ms | |

**Kick-to-start does not measure each kick's own take-up, so it cannot be used.**
The mean k2s (2.0 to 2.4 ms) is longer than the wall time between kicks
(1.25 ms), and the TA k2s sum (1.95 s) is more than twice the stretch (0.90 s).
k2s runs from "the last `FW_BGSTART` before the start"
(`hwperf.rs:539-557`, kept at `:643`, taken into the open task at `:657`). In
this stream `FW_BGSTART` does not come once per kick, so one old stamp serves
many kicks and their k2s overlap. In the warm-up drain, with the kicks spaced
by setup, it reads 0.82 ms (TA) and 1.04 ms (3D) a kick. That is not the
queued chain's figure either. New issue 2 below.

**GPU execution.** 3D runs 0.25 ms (0.27 scaled) and TA 0.08 ms (0.09) of a
knob-off kick of 1.106 ms. Even added with no overlap, 0.33 ms (0.36)
is **30 % (33 %)** of the kick. The other **0.74 to 0.78 ms a kick** is not GPU execution:
firmware take-up, host CPU and the waits. For comparison, gl_test's busy
counters give 3D 0.187 ms and TA 0.016 ms a kick (7462 and 655 us over 40
kicks). HWPerf's start-to-finish brackets are longer than the units' busy
cycles: by a third for 3D, five times for TA, whose bracket includes the
geometry front end's set-up.

## Placement in the hypothesis table (`am62p-board-runbook.md`, "Hypotheses and the record values")

| column | reading | record |
|---|---|---|
| GPU execution | **confirms** the prior: `3d gpu_ns / tasks` 0.246 ms (0.273 scaled) is inside 0.1 to 0.3 ms, `ta` 0.080 ms (0.089) is under 0.1 ms. The "refutes" row (3D 0.8 ms or more) is excluded under both clocks | C1, C2 lane lines |
| firmware latency (kick to start) | **not measured**: the k2s mark is not per kick (above); neither the 0.7 to 1.0 ms "confirms" nor the under 0.3 ms "refutes" can be read | C1, C2 k2s fields |
| sum within 10 % of the frame's ms a kick | not testable without k2s | |
| `lane=3dspm` | 0 tasks (no partial render) | C1, C2 |
| 20 ms fence | reposts 0 on all six runs; no `render: fence ... re-posted` line | all runs |

So case 216's queued mip kick is not GPU-bound. About 70 % of a kick is
outside the GPU's TA and 3D execution. This agrees with
`am62p-pvr-mipmap-kicks.md` and `pvr-mip-three-levels.md` (fewer kicks did
not give a proportional gain). Splitting that 70 % into firmware take-up and
host time needs a per-kick mark (issue 2).

## Reader defect: `HW_DATA_SIZE` 60 against the firmware's 56

With main's reader (image B), both drains stop at the first hardware packet:

```text
B1  pvr-hwperf: from=0 widx=36880 ... packets=23 dropped=0 other=4 tasks=0 ... err=Some(BadSize { off: 1328, size: 80 })
B1  pvr-hwperf: from=36880 widx=851688 ... packets=7 dropped=0 other=0 tasks=0 ... err=Some(BadSize { off: 368, size: 80 })
B2  (the same two errors at the same offsets; widx=852392)
```

`HW_DATA_SIZE` is 60 (`hwperf.rs:180`, from the 15 `u32` of
`RGX_HWPERF_HW_DATA` up to `aui32CountBlksStream` in the vendored
`rgx_hwperf_common.h:636-672`). The firmware's TA and 3D packets are 80 bytes:
a 24-byte header plus **56** bytes of data. `decode` (`hwperf.rs:339-340`)
then refuses every one. The reader uses only offsets 0 to 28 of the data
(`hwperf.rs:341-349`). With the minimum at 56 (image C), both drains read to
the end, `err=None`, with 1600 tasks. Which of the 15 fields the firmware leaves
out is not known from these packets. New issue 1 below.

## What is left

- Issue 1 (the reader) is the precondition for any HWPerf use on main.
- Issue 2 (a per-kick start mark) is needed to read the firmware's latency,
  which is the open half of the hypothesis table.
- Issue 3 (the stamp's unit) decides which column of the per-kick table holds.
- glmark2 terrain was not measured with HWPerf. A whole scene list would fill
  the 1 MiB buffer, and the glmark2 sample has no drain call yet
  (`am62p-board-runbook.md`, HWPerf arm).
