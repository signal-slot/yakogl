<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin iMX95 on Mallow: the picture from Zephyr

Status: design (2026-11-20), the board's display fixed by the owner on
2026-11-24, the board's own Linux read on 2026-11-25. Both cold paths are
implemented and host-tested. **The X12 LVDS path comes up from Zephyr on the
board and, since the Force_Disable stop, comes down: `display down: 0`**
(board session 7, 2026-12-01, origin/main 19ad0c3c4, which carries
vi95-force-disable-fix as 2c46ac282; "Session 7" below; records
`20261201-1844-triangle-19ad0c3c` and `20261201-1846-gl_test-panel-19ad0c3c`
under `records/verdin-imx95/`, gitignored). Session 9 (2026-12-01, origin/main 6be494d5) repeated both runs with the same result; its records `20261201-2200-triangle-6be494d5` and `20261201-2200-gl_test-panel-6be494d5` pass `tools/cts/imx95-redact-check.py --check`. Up to session 6 (d6a14ec3) it
did not come down. The rest of this paragraph and the next ones are that
history. First seen 2026-11-27, main 70a3f06f, images started from U-Boot
with `ext4load` and `go` (records `20261127-1520-triangle-70a3f06f` and
`20261127-1523-gl_test-panel-70a3f06f`): `examples/triangle` prints
`verdin_imx95: display up: 1280x800 XRGB8888 ... pixel clock 71100000 Hz
(DISP level 3), FrameGen0 in sync after 49800 us`, reads every pixel back
(`triangle: PASS`), and the camera sees the triangle through its 60 s hold.
`gl_test` with `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y` passes 50 of 50 cases,
then puts its colour bars on the panel (`gl_test: panel: OK`,
`gl_test: PASS`), which the camera sees lit. The down fails in both images
with `Display(NotStopped(FgStatus { fgenable: 0, fgensts: 1, fgchstat: 257
}))` and `display down: -5`. It failed the same way at 472630df, before
7790a11e moved the FrameGen0 stop ahead of the LDB clock gate, so the LDB
clocks were not the cause (U28). The down returns early, so the LDB PLL and
the display domain are not turned off by it; the PSCI reset follows, and the
board returns to Linux.

Two fixes for it were tried on the board and did not clear it: the FrameGen0
stop ahead of the LDB clock gate (7790a11e) and the `FGSLR` shadow token
after `FGENABLE` = 0 (e10f44b8); `NotStopped(fgensts: 1)` stayed. The stop
budget was about two frames (33 ms) where Linux waits up to 1 s. The stop now
waits up to 1 s (`display::STOP_WAIT_US`, `dpu::wait_stopped` in 100 us
steps) and reads `FGTIMESTAMP` (frame index 31:14, line index 13:0) when the
wait starts and ends. At 3dbc4ac9 the down waited for SeqComplete0 in the
common-control `IRQ_INTERRUPTSTATUS0` (DPU + 0x102C) and timed out on the
board after 1 s (`SeqTimeout`, that word 0x000d8018: bits 18 and 19, never
20; record `20261128-0030-triangle-3dbc4ac9`), and it returned before the
frame counter was read. Since 152eebf4c the down waits where Linux's
`dpu95_crtc_disable` does: bit 20 of `DISPIRQ0_INTERRUPTSTATUS0` (DPU +
0x38102C), enabled and cleared in that block, `FGENABLE` = 0 with no `FGSLR`
token. Both waits of the down (the sequence complete, then `FGENSTS`) read
`FGTIMESTAMP` when they start and end. On the board the down still returned
-116 (`SeqTimeout`) with `FGENSTS` 0x1, and the console cut the long error
lines. **Board session 4 (2026-11-30, main de7ba37b, records
`20261130-1920-triangle-de7ba37b` and `20261130-1935-gl_test-panel-de7ba37b`)**:
the bring-up and the pictures hold (`triangle: PASS`; `gl_test: all: 0 of 50
cases failed`, `display up`, `gl_test: panel: OK`, the camera sees the
triangle and the colour bars), and the down fails the same way in both
images: `no SeqComplete0 in 1000000 us`, `FGENABLE 0 FGENSTS 0x1`, `frame
counter 3620 -> 3680 (60 frames)`, `moving: FrameGen0 still runs frames`
(gl_test: 1808 -> 1868), `DPU+0x2B0008 FGSTCTRL 0x00000001`, `DPU+0x201C`
and `DPU+0x2020` both 0, `DISPIRQ0 LOCKSTATUS 0x0: unlocked`,
`INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)`, and `DISPIRQ0
INTERRUPTSTATUS0 0x000d8018`, the same word as the common-control
`COMCTRL 0x000d8018`; then `display down: -116 after 0 flip(s)` with "the LDB
and the power stay on". So FrameGen0 keeps running at the panel's 60 Hz after
`FGENABLE` = 0: the disable is not taken (U28). Every line the down prints is now under 100 characters
(`board::verdin_imx95_lvds::DIAG_LINE_MAX`), one value group per line. Either
failure prints (`log_stop_wait`): `X12: <no SeqComplete0 | FrameGen0 still
running> after N us (P polls)`, `X12: FGENABLE e FGENSTS s`, `X12: DISPIRQ0
INTERRUPTSTATUS0 0x...`, `X12: frame counter A -> B (K frames)`, `X12:
<frozen: the pixel clock is dead | moving: FrameGen0 still runs frames>`,
`X12: FGTIMESTAMP start 0x... (frame A line L)`, `X12: FGTIMESTAMP end 0x...
(frame B line M)`, `X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x...`, `X12:
DPU+0x2020 EXTDST0_STATIC 0x...`, `X12: DPU+0x2B0008 FGSTCTRL 0x...`; the
caller's last line is `X12: the down stopped: <SeqTimeout | NotStopped> (the
wait: lines above)`. On success: `LVDS down: SeqComplete0 after N us (P
polls)`, `LVDS down: frame A -> B, FGENSTS stopped`, then `X12: FrameGen0
stopped after N us (P polls)`, `X12: frame counter A -> B`, `X12: FGTIMESTAMP
0x... -> 0x...`.

The DISPIRQ0 lock: before the block is written the down reads
`DISPIRQ0_LOCKSTATUS` (DPU + 0x381004; hal_nxp `PERI_DISPLAY_SEERIS.h`:
LockStatus bit 0, PrivilegeStatus bit 4, FreezeStatus bit 8; `LOCKUNLOCK` at
0x381000 is write-only and never read), and it reads
`DISPIRQ0_INTERRUPTENABLE0` back after enabling bit 20. It prints `X12:
DISPIRQ0 LOCKSTATUS 0x...: <unlocked | locked>[, frozen]` and `X12: DISPIRQ0
INTERRUPTENABLE0 0x... (wrote 0x00100000)` before FrameGen0 is stopped, and
again as the last lines of a timeout's report. Linux never writes the
`LOCKUNLOCK` key (NXP `dpu95-core.c` touches the block only at
`INTERRUPTENABLE`, `INTERRUPTCLEAR` and `INTERRUPTSTATUS`), so a locked block
is left locked and three error lines say so: that it is locked, that the
`INTERRUPTCLEAR0`/`ENABLE0` writes are not taken, and that a SeqComplete0
seen may be stale or never show. An unlocked block whose enable does not read
back gets its own line. On the board (session 4, 2026-11-30) the block read
unlocked and the enable read back as written.

**The FrameGen0 disable fix (vi95-fgdisable-fix, after session 4).** Session
4 read `DPU+0x2020 EXTDST0_STATIC 0x00000000`: ExtDst0 was never made the
display master. NXP's Linux (`dpu95.h:44` `EXTDST_MASTER`, `dpu95-core.c`
`dpu95_dm_extdst0_master`, lf-6.12.y df24f942) and NXP's U-Boot
(`imx95_dpu.c:297`, `:791`, lf_v2025.04 99518e6b) both write 0x8000 there
and 0 at `DOMAINMASK_SEERIS_DISPLAY_STATIC` (+0x201C) before FrameGen0
starts. vi95-fgdisable-study found that, without the master bit, nothing
latches `FGENABLE` = 0. `FGENABLE` is not a shadowed word: Linux, U-Boot and
the i.MX 8 DPU driver write it alone. The down's register order already
matched `dpu95_crtc_disable`. Since this fix, `dpu::configure` writes both
words right after ExtDst0's domain mask (`DPU_Init`), so the X4 path gets
them too. The board up no longer writes them itself (b1b0bab3 did), and
`dpu::stop` is `FGENABLE` = 0 alone: e10f44b8's `FGSLR` token is gone. The
up and the down also read the DomainMask block's lock,
`DOMAINMASK_MASKLOCKSTATUS` (DPU + 0x2004; same bits as DISPIRQ0's;
`MASKLOCKUNLOCK` at 0x2000 is write-only and never read). Right after the
disable write, the down reads `FGENABLE`, `FGENSTS` and `FGSTCTRL` and prints
them on one line. The DISPIRQ0 window is the right one: Linux maps it at DPU
+ 0x381000, and the shared 0x000d8018 decodes as stream 0's per-frame events
in both blocks, not as an alias (vi95-dispirq0-alias-study, from the
sources; not checked on the board).

What session 5 should print for the down (`I:`/`E:` level prefixes left
out). On success:

```
verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked
verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)
verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked
verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop
verdin-imx95 LVDS down: FGENABLE 0 (no FGSLR token)
verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL 0x00000001
verdin-imx95 LVDS down: waiting up to 1000000 us for SeqComplete0
verdin-imx95 LVDS down: polling DISPIRQ0 at DPU+0x38102c bit 20
verdin-imx95 LVDS down: SeqComplete0 after N us (P polls)       (N up to a frame, ~17000)
verdin-imx95 LVDS down: frame A -> B, FGENSTS stopped
verdin-imx95 X12: frame counter stopped: frame F over 50000 us
verdin-imx95 X12: FrameGen0 stopped after N us (P polls)
verdin-imx95 X12: frame counter A -> B
verdin-imx95 X12: FGTIMESTAMP 0x... -> 0x...
verdin_imx95: display down: 0 after N flip(s)
```

The `after the disable` line may read `FGENSTS 0x0` if the frame ended
between the write and the read. Before this, the up prints `X12: DOMAINMASK
MASKLOCKSTATUS 0x0: unlocked` and `X12: EXTDST0_STATIC 0x00008000
DISPLAY_STATIC 0x00000000 after the write`.

On failure, the line that decides is `EXTDST0_STATIC ... before the stop`:

- `EXTDST0_STATIC 0x00000000` with `X12: ExtDst0 is not the display master:
  the disable will not latch`: the master write was not taken. A `DOMAINMASK
  MASKLOCKSTATUS 0x1: locked` line and `X12: DOMAINMASK is locked: its writes
  (the master bit) are not taken` say why. That is not a failure of the fix:
  next, unlock the block or find what locked it.
- `after the disable FGENABLE 1 ...` with `X12: FGENABLE still reads 1: the
  disable write was not taken`: the `FGENABLE` write itself was dropped.
- `EXTDST0_STATIC 0x00008000` and `FGENABLE 0`, and still `no SeqComplete0
  in 1000000 us: COMCTRL 0x...`, then `log_stop_wait`'s lines with `moving:
  FrameGen0 still runs frames`, `X12: frame counter NOT stopped: frame A ->
  B in 50000 us`, `X12: the down stopped: SeqTimeout (the wait: lines
  above)`, and `display down: -116`: the master bit was not enough. The
  study's candidates 2 to 4 come next (U28).

**Board session 5 (2026-12-01, main f3c96af4, records
`20261201-0223-triangle-f3c96af4` and `20261201-0225-gl_test-panel-f3c96af4`,
started from U-Boot with `ext4load` and `go`): the third outcome, the master
bit was not enough.** The bring-up and the pictures hold: `triangle: PASS`
with `display up` and the camera seeing the triangle; `gl_test: all: 0 of 50
cases failed`, `display up`, `gl_test: panel: OK`, `gl_test: PASS`, and the
camera sees the lit colour bars. The up reads `DOMAINMASK MASKLOCKSTATUS 0x0:
unlocked` and `EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 after the
write`, and the down reads the same `before the stop`. `FGENABLE` reads 0
right after the disable (`after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL
0x00000001`), yet FrameGen0 runs on in both images: `no SeqComplete0 in
1000000 us: COMCTRL 0x000d8018`, `FGCHSTAT 0x1`, `frame counter 3621 -> 3681
(60 frames)` (gl_test: 1809 -> 1869), `moving: FrameGen0 still runs frames`,
`frame counter NOT stopped: frame 3686 -> 3689 in 50000 us`, `DISPIRQ0
INTERRUPTSTATUS0 0x000d8018`, then `the down stopped: SeqTimeout` and
`display down: -116 after 0 flip(s)`; the LDB PLL and the display domain stay
on until the PSCI reset, after which the board boots its Linux. So the master
bit is written and read back, the `FGENABLE` write reads back as 0, and the
generator still does not stop (U28).

**The stop ladder (vi95-stop-ladder, after session 5).** Four board
sessions each tried one variant. The down now tries every remaining
candidate in one image and names the one that stops FrameGen0. Step 0 is
the Linux disable as before (`FGENABLE` = 0, SeqComplete0 polled in
DISPIRQ0), with its wait cut to 200 ms
(`board::verdin_imx95_lvds::SEQ_COMPLETE_BUDGET_US`, twelve frames). After
it, and after each later step, the down reads `FGTIMESTAMP`'s frame index,
waits 50 ms (`FRAME_CHECK_US`, three frames at 60 Hz), and reads it again.
The verdict is the counter: `frozen` if it stood, `moving` if it ran. A
SeqComplete0 alone does not decide. The steps add up (step n runs with the
writes of the steps before it still in place), in this order
(`dpu::StopStep::LADDER`, `dpu::stop_step`; sources in the commit and on each
variant). The line numbers are from the branch tips of NXP's linux-imx
lf-6.12.y and uboot-imx lf_v2025.04 as read on 2026-12-01. They are not
the df24f942 and 99518e6b this note cites elsewhere, and the line numbers
may differ between the two:

| n | name | writes (console form) | source |
|---|---|---|---|
| 0 | `linux` | `FGENABLE` = 0 (`FGEN=0`) | Linux `dpu95_crtc_disable` (`dpu95-crtc.c:459`), U-Boot `imx95_dpu_remove` (`imx95_dpu.c:1028`) |
| 1 | `token` | `FGENABLE` = 0, `FGSLR.ShdTokGen` (`FGEN=0 SLR`), with the master bit already set | Linux sends the token right before `FGENABLE` = 1 (`dpu95-crtc.c:432-433`); the board tried it only without the master bit (e10f44b8) |
| 2 | `shden-off` | `FGSTCTRL.ShdEn` cleared, `FGENABLE` = 0 (`SHDEN=0 FGEN=0`) | Linux sets `ShdEn` (`dpu95_fg_hw_init`, `dpu95-framegen.c:373-377`); U-Boot never writes `FGSTCTRL` (`imx95_dpu.c:785-830`) |
| 3 | `pipeline` | ExtDst0 `PIXENGCFG` `Sync_Trigger`, DomainBlend0 `CONTROLTRIGGER.ShdTokGen`, `FGSLR.ShdTokGen` (`ED0TRIG DB0TOK SLR`) | Linux's order around `FGENABLE` = 1 (`dpu95-crtc.c:430-432`), and its `atomic_flush` trigger to a disabled CRTC (`:399-408`); U-Boot `imx95_dpu.c:821-822` |
| 4 | `seq-trigger` | ExtDst0 `PIXENGCFG` `trigger_sequence_complete`, bit 4 (`ED0TRIG=0x10`) | defined by Linux (`dpu95-extdst.c:31`), U-Boot (`imx95_dpu.c:190`) and the header; written by neither driver |
| 5 | `force-disable` | `FGSTCTRL.Force_Disable` (bit 30) set, `FGENABLE` = 0 (`FORCEDIS=1 FGEN=0`) | the header only (`PERI_DISPLAY_SEERIS.h` 1e91007b, no text); written by neither driver |

The order goes from what Linux does at the disable, to what NXP's two
drivers write around FrameGen0, to what only the header names. Step 0's
200 ms plus six 50 ms windows is 500 ms, within the 1 s budget
(`STOP_LADDER_BUDGET_US`). The FrameGen0 offsets and bits were checked
against the header and against Linux's and U-Boot's: FrameGen0 at DPU +
0x2B0000, `FGSTCTRL` +0x8 (`ShdEn` bit 0, `Force_Disable` bit 30),
`FGENABLE` +0x8C (`FgEn` bit 0), `FGSLR` +0x90 (`ShdTokGen` bit 0),
`FGENSTS` +0x94, `FGTIMESTAMP` +0x98 (frame index 31:14). All are right, so
no regs change was needed. The first frozen step ends the ladder; the
steps after it are not written. Only then are `FGENSTS` waited for, the
LDB's clocks gated (0x1E), and stream 0, the LDB PLL and DISPLAY turned off.
If no step freezes the counter, no LDB register is written and the down
returns -116 (`SeqTimeout`), as before (c1).

What session 6 should print for the down (`I:`/`E:` prefixes left out; A, B
are frame indexes, which move about 3 in a 50 ms window at 60 Hz). Every
outcome starts the same:

```
verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked
verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)
verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked
verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop
verdin-imx95 LVDS down: FGENABLE 0 (no FGSLR token)
verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL 0x00000001
verdin-imx95 LVDS down: waiting up to 200000 us for SeqComplete0
verdin-imx95 LVDS down: polling DISPIRQ0 at DPU+0x38102c bit 20
verdin-imx95 LVDS down: no SeqComplete0 in 200000 us: COMCTRL 0x000d8018
```

(or `LVDS down: SeqComplete0 after N us (P polls)` in place of the last
line). Then one line per step tried, each `moving` until the one that
stops it:

```
X12: stop step 0 linux: FGEN=0; EN 0 STS 1 ST 0x1; A->A+3 moving
X12: stop step 1 token: FGEN=0 SLR; EN 0 STS 1 ST 0x1; A->A+3 moving
X12: stop step 2 shden-off: SHDEN=0 FGEN=0; EN 0 STS 1 ST 0x0; A->A+3 moving
X12: stop step 3 pipeline: ED0TRIG DB0TOK SLR; EN 0 STS 1 ST 0x0; A->A+3 moving
X12: stop step 4 seq-trigger: ED0TRIG=0x10; EN 0 STS 1 ST 0x0; A->A+3 moving
X12: stop step 5 force-disable: FORCEDIS=1 FGEN=0; EN 0 STS 1 ST 0x40000000; A->A+3 moving
```

`ST` is `FGSTCTRL` read back after the window: 0x1 until step 2 clears
`ShdEn`, then 0x0, and 0x40000000 once step 5 set `Force_Disable` (a value
that does not change says the write was not taken).

- **Step k stops it** (k = 0 to 5): step k's line ends `B->B frozen`, and
  then:

  ```
  X12: FrameGen0 stopped by step k <name>
  verdin-imx95 LVDS down: frame A -> B, FGENSTS stopped
  verdin-imx95 X12: FrameGen0 stopped after N us (P polls)
  verdin-imx95 X12: frame counter B -> B
  verdin-imx95 X12: FGTIMESTAMP 0x... -> 0x...
  verdin_imx95: display down: 0 after N flip(s)
  ```

  No step after k is printed. The LDB PLL and DISPLAY are off.
- **Step k freezes the counter but `FGENSTS` stays 1**: `LVDS down: frame
  A -> B, FGENSTS running`, `log_stop_wait`'s report headed `X12: FrameGen0
  still running after 1000000 us (10001 polls)`, `X12: the down stopped:
  NotStopped (the wait: lines above)`, `display down: -5`. The LDB is down;
  the LDB PLL and DISPLAY stay on.
- **No step stops it** (all six `moving`):

  ```
  verdin-imx95 LVDS down: no stop step froze FrameGen0
  verdin-imx95 LVDS down: FGCHSTAT 0x...
  verdin-imx95 LVDS down: the LDB and the power stay on
  verdin-imx95 X12: no SeqComplete0 after 200000 us (2001 polls)
  verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1
  verdin-imx95 X12: DISPIRQ0 INTERRUPTSTATUS0 0x000d8018
  verdin-imx95 X12: frame counter A -> A+12 (12 frames)
  verdin-imx95 X12: moving: FrameGen0 still runs frames
  verdin-imx95 X12: FGTIMESTAMP start 0x... (frame A line L)
  verdin-imx95 X12: FGTIMESTAMP end 0x... (frame A+12 line M)
  verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x00000000
  verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x00008000
  verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x00000001
  verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked
  verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)
  verdin-imx95 X12: the down stopped: SeqTimeout (the wait: lines above)
  verdin_imx95: display down: -116 after 0 flip(s)
  ```

  If SeqComplete0 was seen but no step froze the counter, the report is
  headed `X12: SeqComplete0 but no stop after N us (P polls)`. `FGSTCTRL`
  in that report is the word read when step 0's wait ended, before the
  ladder wrote it.

The step lines (no `verdin-imx95 ` prefix, so they fit) and every other line
are under 100 characters (`DIAG_LINE_MAX`). The host tests check this with
the widest values.

**Board session 6 (2026-12-01, main d6a14ec3, records
`20261201-0833-triangle-d6a14ec3` and `20261201-0835-gl_test-panel-d6a14ec3`,
started from U-Boot with `ext4load` and `go`): `FGSTCTRL.Force_Disable`
stops FrameGen0, and the ladder's frozen test misses it.** The bring-up and
the pictures hold: `triangle: PASS` with `display up` and the camera seeing
the triangle; `gl_test: all: 0 of 50 cases failed`, `display up`,
`gl_test: panel: OK`, `gl_test: PASS`, and the camera sees the lit colour
bars. The down printed, in the triangle image (gl_test the same, frames
1821 to 1839):

```
E: X12: stop step 0 linux: FGEN=0; EN 0 STS 1 ST 0x1; 3633->3636 moving
E: X12: stop step 1 token: FGEN=0 SLR; EN 0 STS 1 ST 0x1; 3637->3640 moving
E: X12: stop step 2 shden-off: SHDEN=0 FGEN=0; EN 0 STS 1 ST 0x0; 3640->3643 moving
E: X12: stop step 3 pipeline: ED0TRIG DB0TOK SLR; EN 0 STS 1 ST 0x0; 3644->3647 moving
E: X12: stop step 4 seq-trigger: ED0TRIG=0x10; EN 0 STS 1 ST 0x0; 3647->3650 moving
E: X12: stop step 5 force-disable: FORCEDIS=1 FGEN=0; EN 0 STS 0 ST 0x40000000; 3650->3651 moving
E: verdin-imx95 LVDS down: no stop step froze FrameGen0
E: verdin-imx95 LVDS down: FGCHSTAT 0x0
```

then `X12: FGENABLE 0 FGENSTS 0x0`, `the down stopped: SeqTimeout` and
`display down: -116 after 0 flip(s)`; the LDB PLL and the display domain
stay on until the PSCI reset, after which the board boots its Linux. Steps
0 to 4 ran three frames in each 50 ms window with `FGENSTS` 1. Step 2's
`ST 0x0` shows `ShdEn` was cleared, so the shadow was not what kept
FrameGen0 running. Step 5 is different: its `ST 0x40000000` shows the
`Force_Disable` write was taken, `FGENSTS` read 0 at the end of its window,
`FGCHSTAT` read 0x0 (no sync), and the counter moved one frame, not three.
That is FrameGen0 finishing the frame it was in and stopping. The ladder
calls a step `frozen` only if the counter did not move at all, so it
judged step 5 `moving` and wrote no LDB register (c1 held). No
SeqComplete0 came in any image (`INTERRUPTSTATUS0` 0x000d8018). So c3 is
still open on the board, but the step that stops FrameGen0 is now known:
step 5, `FGSTCTRL.Force_Disable` with `FGENABLE` = 0 (U28).

**The Force_Disable stop (vi95-force-disable-fix, after session 6).** The
ladder is gone from the down (`dpu::StopStep`, `stop_ladder` and the
200 ms SeqComplete0 wait removed); its step 5 is the down's one stop.
This replaces vi95-down-fgslr-fix (95f312f6), which kept the ladder and
accepted step 5 by an `ended` window and a second frozen one; neither ran
on the board. `dpu::stop` sets `FGSTCTRL.Force_Disable` (bit 30) by read-modify-write,
keeping the word's other bits (`ShdEn` stays 1: session 6's step 5 ran with
`ShdEn` already cleared by step 2, so this is the one difference from what
the board showed), then writes `FGENABLE` = 0. `dpu::configure` clears the
bit with the other `FGSTCTRL` fields it sets (0x1 after it), so a
`display up` after a down starts FrameGen0 again (host test: up, down, up,
down). The X4 path's `display::stop` uses the same `dpu::stop`. The down,
in order:

1. the backlight off; `DISPIRQ0_LOCKSTATUS` read, a stale SeqComplete0
   cleared and the event enabled in DISPIRQ0, `INTERRUPTENABLE0` read back;
   the DomainMask lock and ExtDst0's master bit read back (all as before);
2. `FGSTCTRL` |= `Force_Disable`, `FGENABLE` = 0 (`dpu::stop`), and
   `FGENABLE`, `FGENSTS`, `FGSTCTRL` read back at once;
3. the wait (`dpu::wait_halted`, up to `display::STOP_WAIT_US`, 1 s):
   `FGENSTS` polled every 100 us, the frame index read at the end of every
   50 ms window (`dpu::STOP_WINDOW_US`, `FRAME_CHECK_US`). FrameGen0 is
   stopped when `FGENSTS` reads 0, or when the frame index did not move
   over a window after the first; the first window is never judged by the
   counter, since the frame in flight ends in it. A == B in the first
   window decides nothing;
4. `DISPIRQ0_INTERRUPTSTATUS0` (read at the end of the wait) reported as
   `SeqComplete0 seen` or `not seen`, cleared if seen, the event masked;
   nothing waits for it;
5. only once FrameGen0 was judged stopped: the LDB (PHYs, mapper, then
   `LVDS_PHY_CLOCK_CONTROL` 0x1E), then `display::stop` (the pixel link
   off, `dpu::stop` again, `FGENSTS` waited for, LDBPLL, LDBPLL_VCO,
   DISPLAY). c1 holds: the host tests pin `Force_Disable`, `FGENABLE` 0
   and the read that judged the stop before the first LDB write.

What session 7 should print for the down (`I:`/`E:` prefixes left out; A,
B frame indexes). Every outcome starts:

```
verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked
verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)
verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked
verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop
verdin-imx95 LVDS down: FGSTCTRL Force_Disable, FGENABLE 0
verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL 0x40000001
verdin-imx95 LVDS down: waiting up to 1000000 us for FGENSTS 0 or a still counter
verdin-imx95 LVDS down: SeqComplete0 not seen
```

(`FGENSTS 0x0` in the `after the disable` line if the frame ended between
the write and the read; `SeqComplete0 seen` if bit 20 came.)

- **Success** (expected: one frame, about 17 ms, as session 6's step 5):

  ```
  verdin-imx95 X12: FrameGen0 stopped after N us (P polls): FGENSTS 0
  verdin-imx95 X12: frame counter A -> B
  verdin-imx95 X12: FGTIMESTAMP 0x... -> 0x...
  verdin_imx95: display down: 0 after N flip(s)
  ```

  **Session 7 printed this outcome** in both images (2026-12-01, origin/main
  19ad0c3c4, md5 of each image checked at the U-Boot prompt). triangle, after
  its 60 s hold: `after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL
  0x40000001`, `SeqComplete0 seen`, `FrameGen0 stopped after 12100 us (122
  polls): FGENSTS 0`, `frame counter 3621 -> 3622`, `display down: 0 after 0
  flip(s)`. gl_test (50 of 50, then the colour bars for 30 s): the same
  `after the disable` line, `SeqComplete0 seen`, `FrameGen0 stopped after
  0 us (1 polls): FGENSTS 0`, `frame counter 1809 -> 1809`, `display down: 0
  after 0 flip(s)`. No `NotStopped`, `SeqTimeout` or `FgRunning` anywhere.
  The console has no line of its own for the LDB PLL and DISPLAY. The 0 says
  they are off: `display::stop` returns 0 only after the SCMI disables of
  LDBPLL and LDBPLL_VCO, the DISPLAY power-off and its read-back as OFF
  (`display_power::power_off`). SeqComplete0 came this time. Session 6's
  step 5 ran with `ShdEn` cleared and saw none; why it now comes was not
  studied. Both images then
  reset by PSCI and the board returned to Linux.

  N up to about 17000 and B = A or A + 1. `: counter still` in place of
  `: FGENSTS 0` (N 100000, P 1001) says `FGENSTS` stayed 1 while the
  counter stood over the second window; the LDB then goes down and
  `display::stop`'s own `FGENSTS` wait follows, which may fail as below.
  The LDB PLL and DISPLAY are off after `display down: 0`.
- **FrameGen0 not stopped** (`FGENSTS` 1 and the counter moving in every
  window for 1 s; for example the bit not taken, `FGSTCTRL 0x00000001` in
  the `after the disable` line with `X12: FGSTCTRL Force_Disable reads 0:
  the write was not taken`, or the bit needing `ShdEn` cleared):

  ```
  verdin-imx95 LVDS down: FrameGen0 not stopped: the LDB and the power stay on
  verdin-imx95 LVDS down: FGCHSTAT 0x...
  verdin-imx95 X12: FrameGen0 still running after 1000000 us (10001 polls)
  verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1
  verdin-imx95 X12: DISPIRQ0 INTERRUPTSTATUS0 0x000d8018
  verdin-imx95 X12: frame counter A -> A+K (K frames)
  verdin-imx95 X12: moving: FrameGen0 still runs frames
  verdin-imx95 X12: FGTIMESTAMP start 0x... (frame A line L)
  verdin-imx95 X12: FGTIMESTAMP end 0x... (frame A+K line M)
  verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x00000000
  verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x00008000
  verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x40000001
  verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked
  verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)
  verdin-imx95 X12: the down stopped: FgRunning (the wait: lines above)
  verdin_imx95: display down: -116 after 0 flip(s)
  ```

  No LDB register is written; the LDB PLL and DISPLAY stay on until the
  PSCI reset. K about 60 at 60 Hz.
- **Stopped, then `display::stop`'s `FGENSTS` wait fails** (only after
  `counter still`): `log_stop_wait`'s report headed `X12: FrameGen0 still
  running after 1000000 us (10001 polls)` with `frozen: FrameGen0 or its
  pixel clock stopped`, then `X12: the down stopped: NotStopped (the wait:
  lines above)` and `display down: -5`. The LDB is down; the LDB PLL and
  DISPLAY stay on.

Every line is under 100 characters (`DIAG_LINE_MAX`; host-tested with the
widest values).

**The board** (owner, 2026-11-24; this replaces the statement of
2026-11-21 the X4 work was built on): a Toradex Verdin iMX95 module ("Toradex
Verdin iMX95 WB", 8 GB) on a Toradex Mallow carrier with a **Toradex
Capacitive Touch Display 10.1" LVDS on the Mallow's X12 (native LVDS)
connector**; nothing on X4. The board's Linux confirms it (section 6, "What
the board showed": `card0-LVDS-1` connected and enabled, 1280x800, the LVDS
panel overlay applied).

- **X12 LVDS, this board's path** (section 4(b')): `soc::imx95::ldb` (the
  LDB and LVDS PHY 0) with the shared `soc::imx95::{display_power, display,
  dpu}` (the LDB PLL over SCMI, the engine clock select, the interleaver, the
  DPU's one plane), and `board::verdin_imx95_lvds` (the order, the backlight
  on TPM5 channel 0 with its enable on GPIO5_IO04), behind `yd_imx95_lvds_up`
  / `_flip` / `_down` (`ffi::imx95_lvds`). Host tests: the steps in their
  order against the mock System Manager and the display model, the
  refusals, the LDB PLL arithmetic, and the register state after the
  bring-up against the board's Linux dump through the allow list
  (`soc::imx95::lvds_tests`, `board::verdin_imx95_lvds_tests`). The Verdin's
  board layer shows `examples/triangle`'s window with it by default
  (`driver/zephyr/lib/board/verdin_imx95/verdin_imx95_lvds.c`,
  `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS`), built by the gate's Verdin
  iMX95 row.
- **X4 DSI, kept** (section 4(b)): `soc::imx95::{dsi_power, combo_phy, dsi}`
  and `board::verdin_imx95_{dsi, display}` behind `yd_imx95_display_*`,
  selectable with `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X4_DSI`, its tests
  unchanged. Not this board's setup.

What was read on the board (2026-11-25, the owner's session, under the
module's own Linux, read only): the day-one checks M1-M4 (section 6) and
the golden dump of the running LVDS panel
(`driver/docs/imx95-display-dump-linux.txt`). Our Zephyr images ran on the
board the same week (the SCMI, GPU identity, firmware, watchdog probes and
`gl_test` on read-back, `docs/standalone-boot.md`), none of them with the
display.

The goal is the other boards' screen path on it: a Zephyr image puts a
GPU-rendered picture on a display, with the console beside it, in the
product form (U-Boot starts Zephyr, no Linux before it). This note names the
display hardware, what the Mallow puts behind it, three routes in the order
the house method takes them (adopt, cold, none), both cold paths in enough
detail to implement them (sections 4(b) and 4(b')), the board checks with
what they returned, and what is still open.
The overall i.MX 95 pre-study is a separate note; this one is the display
only.

## Sources and rules

| Prefix | Tree or document | Version read |
|---|---|---|
| `ml:` | mainline Linux, `github.com/torvalds/linux` `master` | `65e4fd942f72` (2026-11-19) |
| `nxp:` | NXP's kernel, `github.com/nxp-imx/linux-imx` branch `lf-6.18.y` | `6e694eda40aa` (2026-09-08) |
| `tdx:` | Toradex's kernel, `git.toradex.com/linux-toradex.git` branch `toradex_6.18-2.1.x-imx` (it carries Toradex's overlays in the tree) | `851ac0f91f87` (2026-11-19) |
| `tub:` | Toradex's U-Boot, `git.toradex.com/u-boot-toradex.git` branch `toradex_imx_lf_v2026.04` | `f51b30894e05` (2026-10-28) |
| `nub:` | NXP's U-Boot, `github.com/nxp-imx/uboot-imx` branch `lf_v2026.04` | `bb41975aeb4c` (directory listing and one defconfig) |
| `mub:` | mainline U-Boot, the `github.com/u-boot/u-boot` mirror, `master` | `ece349ade297` (the mirror's last commit, 2026-07-06; directory listing only) |
| `hal:` | `github.com/zephyrproject-rtos/hal_nxp` `master` | `0f32f1caa5cf` (2026-11-19) |
| `z:` | `github.com/zephyrproject-rtos/zephyr` `main` | `4f2d5263e21e` (2026-11-20) |
| `hal:` (DSI) | hal_nxp's DW MIPI DSI driver `mcux/mcux-sdk-ng/drivers/mipi_dsi_imx/fsl_mipi_dsi.c` (the one Zephyr's `dsi_nxp_dwc.c` calls for the i.MX 95) and the camera-side headers `PERI_CAMERA_DSI_MASTER_CSR.h`, `PERI_CAMERA_DSI_OR_CSI_PHY_CSR.h`, `PERI_CAMERA_DSI_STREAM_CSR.h` (`devices/i.MX/i.MX95/periph/`) | `0f32f1caa5cf`, as `hal:` |
| `nxp:` (bridge) | `drivers/gpu/drm/bridge/ti-sn65dsi83.c` of the same tree | `6e694eda40aa` |
| `tsm:` (sources) | `boards/tdx-common/sm/brd_sm_tdx_common.c`, `devices/MIMX95/sm/dev_sm_perf.c` of the same tree | `3aa8a77a15d6` |
| `sm:` | NXP's System Manager, `github.com/nxp-imx/imx-sm` `master` (its EVK configuration, for comparison) | `eec232878ab7` (2026-09-03) |
| `tsm:` | Toradex's System Manager, `git.toradex.com/imx-sm-toradex.git` branch `main`: `configs/verdin-imx95.cfg`, the generated `configs/verdin-imx95/config_scmi.h`, and the SM sources it builds | `3aa8a77a15d6` (2026-11-16) |
| `V95:` | Toradex, Verdin iMX95 Datasheet, Rev. 0.7, 20-Jul-2026 (preliminary), `docs.toradex.com/200007-verdin_imx95_datasheet.pdf` | |
| `MAL:` | Toradex, Mallow Carrier Board V1.1 Datasheet, Rev. 1.9, 24-Sep-2025, `docs.toradex.com/116791-mallow_carrier_board_datasheet.pdf` | |
| `repo:` | this repository | `f7ab6fa0` |

Device-tree paths are under `arch/arm64/boot/dts/freescale/` unless they
say otherwise. `nxp:` and `tdx:` carry the same `imx95.dtsi` display nodes at
the same line numbers; the note cites `nxp:`.

Licences, and what each source may be used for:

| Source | Licence | Use here |
|---|---|---|
| Linux drivers (`nxp:` `dpu95/`, the `imx95-*` bridges, `ti-sn65dsi83.c`, `phy-fsl-imx8mp-lvds.c`; `ml:` `clk-imx95-blk-ctl.c`) | GPL-2.0 (`dpu95`, bridges, PHY: GPL-2.0+; the clock file GPL-2.0) | facts and `file:line` only, never code, comments or tables (`docs/source-form.md`) |
| U-Boot drivers (`tub:` `drivers/video/nxp/imx/imx95_dpu.c`, `imx95-ldb.c`, `imx95-pixel-*.c`, `dw_dsi_imx95.c`) | GPL-2.0+ | as Linux |
| Device trees (`ml:`/`nxp:` `imx95.dtsi`; `tdx:` overlays; `ml:` Verdin files) | `GPL-2.0-only OR MIT` (`imx95.dtsi`, the Toradex overlays), `GPL-2.0-or-later OR MIT` (the Verdin and Mallow files) | facts; the MIT side would allow more, not needed |
| `hal:` register headers (`PERI_DISPLAY_SEERIS.h`, `PERI_LDB.h`, `PERI_DISPLAY_*.h`, `PERI_MIPI_DSI.h`, `MIMX9596_ca55_COMMON.h`) and drivers (`fsl_dpu.c` in `drivers/dpu_1`, `fsl_ldb.c` in `drivers/ldb_1`, `fsl_mipi_dsi.c` in `drivers/mipi_dsi_imx`), the `PERI_CAMERA_DSI_*` headers | BSD-3-Clause (NXP) | **register map and sequence source**; may be generated from or vendored unmodified, as the i.MX8MP's `regs.rs` is (`tools/hal-nxp/gen_regs.py`) |
| `z:` `display_socionext_dpu.c`, `dsi_nxp_dwc.c` and the i.MX 95 M7 device tree | Apache-2.0 | sequence source; may be read and vendored |
| `sm:`, `tsm:` configuration and sources | BSD-3-Clause | facts |
| Datasheets | Toradex documents | facts by section and page |

Not read: the i.MX 95 Reference Manual (IMX95RM). Its address
`nxp.com/docs/en/reference-manual/IMX95RM.pdf` answers "Not found" without an
NXP account; an account was not used. Marek Vasut's i.MX95 display series
says "the DPU chapter is missing from the i.MX95 RM" (cover letter,
2025-10-11, read through its LWN copy, `lwn.net/Articles/1041688/`); that is
his statement, not checked here. lore.kernel.org and patchwork were not
searched directly; the two threads below were read through mirrors (LWN,
and the dri-devel archive at `ratatoskr.run`). Toradex's System Manager
configuration is `tsm:` (its repository is `imx-sm-toradex`, not `imx-sm`).
The Verdin iMX95 developer page was
read; the Mallow product page refused the fetch (HTTP 403), its datasheet was
read instead. Toradex's Dahlia and Development Board datasheets were not
read.

## 1. The display hardware

```
 DDR (linear XRGB8888; the DPU node has no IOMMU)
  |  AXI
  v
 DPU "Seeris" 0x4B400000 (4 MiB)                     display CSR 0x4B010000
  FetchLayer0 0x1D0000 --+                           +0x0 engine clock select (CCM | DSI PLL | LDB PLL/7)
  ConstFrame0 0x0F0000 --LayerBlend1 0x170000        +0x4 pixel interleaver control
                         -> ExtDst0 0x110000         +0x8 pixel link control
  display engine 0: DomainBlend0 0x2A0000 -> FrameGen0 0x2B0000 -> Signature0 0x2D0000
  display engine 1: DomainBlend1 0x320000 -> FrameGen1 0x330000
        | disp0, disp1
        v
 pixel interleaver 0x4B0D0000 (two channels, step 0x10000)
        |                                    \ (DSI only)
        v                                     pixel link -> camera/DSI CSRs 0x4AD00000.. -> DW MIPI DSI 0x4ACF0000
 LVDS CSR 0x4B0C0000: +0x0 PHY clock, +0x4 LDB (pixel mapper),     -> combo D-PHY (shared with CSI 1) -> DSI_1 pins
                      +0x8 LVDS0 PHY, +0xC LVDS1 PHY
        |
        v
 LVDS0 (ch 0), LVDS1 (ch 1) -> Verdin pins 88..144
 power: SCMI domain DISPLAY (13); the DSI side also CAMERA (3)
```

| Block | Base, size | Interrupt | Clocks (SCMI ids) | Power | Source |
|---|---|---|---|---|---|
| DPU (`nxp,imx95-dpu`; the M7 tree calls it `socionext,dpu`) | 0x4B400000, 0x400000 | through the display irqsteer, 86 lines (store9, extdst0/1/4/5, domainblend0, framegen0/1, sig0/2, ...) | `pix` DISP1PIX (80), `apb` DISPAPB (75), `axi` DISPAXI (76), `ocram` DISPOCRAM (78), `ldb` LDB PLL / 7, `ldb_vco` LDBPLL_VCO (37) | DISPLAY (13) | `nxp:imx95.dtsi:2584-2726` (clocks `:2696-2701`, domain `:2703`); `z:dts/arm/nxp/imx/nxp_imx95_m7.dtsi:1093-1099`; ids `ml:imx95-clock.h:46-47,87-92`, `ml:imx95-power.h:22` |
| display irqsteer | 0x4B0B0000, 0x1000 | GIC SPI 214-219 (two slots reserved) | DISPAPB | DISPLAY | `nxp:imx95.dtsi:2405-2424` |
| display CSR (`nxp,imx95-display-csr`, the blk-ctrl) | 0x4B010000, 0x10000 | | DISPAPB; sets DISPOCRAM 400 MHz, DISPAPB 133 MHz | DISPLAY | `nxp:imx95.dtsi:2331-2342`; registers `hal:mcux/mcux-sdk/devices/MIMX9596/periph/PERI_DISPLAY_BLK_CTRL_DISPLAYMIX.h:408-415` |
| pixel link (`nxp,imx95-dc-pixel-link`, a register of the display CSR) | display CSR + 0x8 | | | | `nxp:imx95.dtsi:2345-2403` |
| pixel interleaver | 0x4B0D0000, 0x20000 | irqsteer 62 | DISPAPB | | `nxp:imx95.dtsi:2526-2582`; `hal:.../PERI_DISPLAY_INTERLEAVER.h:411-421` |
| LVDS CSR (`nxp,imx95-lvds-csr`), LDB at +0x4, LVDS PHY 0 at +0x8, PHY 1 at +0xC | 0x4B0C0000, 0x10000 | | DISPAPB; LDBPLL (38), LDB PLL / 7 (a fixed /7 of LDBPLL) | DISPLAY | `nxp:imx95.dtsi:341-348,2426-2524`; `hal:.../PERI_LDB.h:408-412`; base `hal:mcux/mcux-sdk/devices/MIMX9596/MIMX9596_ca55_COMMON.h:1817` |
| MIPI DSI host (Synopsys DW MIPI DSI, NXP glue `nxp,imx95-mipi-dsi`) | 0x4ACF0000, 0x10000 | irqsteer 48 | MIPIPHYCFG (66), MIPIPHYPLLBYPASS (67), MIPIPHYPLLREF (68), CAMAPB (62), DISP1PIX (80) | **CAMERA (3)** | `nxp:imx95.dtsi:2104-2127` (domain `:2122`); `nxp:drivers/gpu/drm/bridge/imx/imx95-mipi-dsi.c:23` (the DW core); `hal:.../PERI_MIPI_DSI.h` |
| DSI stream CSR, DSI master CSR (pixel link select at +0x4), combo PHY CSR, MIPI TX PHY CSR | 0x4AD00000, 0x4AD10000, 0x4AD20000 (0x114), 0x4AD20100 (0x14) | | CAMAPB | CAMERA | `nxp:imx95.dtsi:2155-2225`; `hal:.../MIMX9596_ca55_COMMON.h:810-830` |

The DPU's units at their offsets from 0x4B400000, as both GPL drivers and
the BSD header give them: ConstFrame 0x0F0000/0x100000/0x130000/0x140000,
ExtDst 0x110000/0x120000/0x150000/0x160000, LayerBlend 0x170000..0x1C0000,
FetchLayer 0x1D0000/0x1E0000, FetchYUV 0x200000.., FetchEco 0x210000..,
DomainBlend 0x2A0000/0x320000, FrameGen 0x2B0000/0x330000, Signature 0x2D0000
and 0x2E0000 (`nxp:drivers/gpu/drm/imx/dpu95/dpu95-data.h:16-17,54,87-88,107-108,126,141,159-160,196-197`;
`tub:drivers/video/nxp/imx/imx95_dpu.c:669-688,1031-1052`;
`hal:mcux/mcux-sdk-ng/devices/i.MX/i.MX95/periph/PERI_DISPLAY_SEERIS.h:1063-1081,1700-1745,1833-1842`).

Three facts change the house method for this SoC:

- **A permissive register map exists for every block.** hal_nxp (BSD-3)
  has `PERI_DISPLAY_SEERIS.h` for the i.MX 95: 38,294 lines, rev. 4.0 of
  2026-02-28, every DPU register with its fields and a one-line meaning
  (FetchLayer0 `BASEADDRESS0` 0x1D0018 and `BASEADDRESSMSB0` 0x1D001C,
  `SOURCEBUFFERATTRIBUTES0` 0x1D0028, `LAYERPROPERTY0` 0x1D0048; FrameGen0
  `HTCFG1` 0x2B000C, `FGENABLE` 0x2B008C, `FGTIMESTAMP` 0x2B0098, `FGCHSTAT`
  0x2B009C with `PrimSyncStat` bit 8; `PERI_DISPLAY_SEERIS.h:1063-1081,1708-1745,23394`).
  The LVDS CSR, the display CSR, the interleaver, the pixel mapper and the
  DSI host have their own BSD headers. The i.MX8MP display was written from
  its RM and hal_nxp (`driver/docs/imx8mp-display-cold.md`); the i.MX 95 can
  be written from hal_nxp alone, with the GPL drivers only to cross-check.
- **A permissive driver exists for the DPU and the LDB.** hal_nxp's
  `drivers/dpu_1/fsl_dpu.c` (4,918 lines, BSD-3) drives `DISPLAY_SEERIS_Type`
  (`DPU_Init` `:1074`, `DPU_InitFetchUnit` `:1873`, `DPU_InitDisplayTiming`
  `:2303`, `DPU_StartDisplay` `:2466`); `drivers/ldb_1/fsl_ldb.c` (96 lines,
  BSD-3) is the i.MX 95 LVDS sequence (`:33-95`). Upstream Zephyr drives the
  i.MX 95 DPU from the M7 with them: `z:drivers/display/display_socionext_dpu.c`
  (387 lines, Apache-2.0, FetchYUV0, LayerBlend1, ExtDst0, FrameGen0,
  `:209-330`) and `z:drivers/mipi_dsi/dsi_nxp_dwc.c` (the DSI host, combo PHY
  and pixel link, `:109-126`), shown on a Raydium RM692C9 DSI panel
  (`z:boards/shields/nxp_mx9_dsi_oled/`). Zephyr has no LVDS path and no
  Verdin iMX95 board.
- **The DPU has a signature unit.** Signature0 at 0x2D0000 measures a CRC per
  colour channel over up to several windows of the output
  (`CRC_R/G/B_WINDOW0` at 0x2D0400-0x2D0408, reference values and a status
  register; `PERI_DISPLAY_SEERIS.h:1833-1842,1960-1965`). No driver read uses
  it. It is the nearest thing to a camera this display has (section 4).

The SCMI side: the i.MX 95 runs a System Manager on the M33. Linux and
U-Boot reach it through a messaging unit with shared memory in its SRAM
(`ml:imx95.dtsi:338-340,1590-1612`); power domains are SCMI protocol 0x11,
clocks 0x14, performance 0x13.

**Who owns the display on the Verdin iMX95 (Toradex's configuration,
`tsm:`).** The A55 logical machine "AP" (`configs/verdin-imx95.cfg:443`) has
two SCMI agents: "AP-S" (agent 1, secure, MU 1, `:496-499`) and "AP-NS"
(agent 2, non-secure, MU 3, `:570-573`). U-Boot, Linux and our image are
AP-NS. AP-NS holds, all with permission ALL (the highest,
`sm/rpc/scmi/rpc_scmi_config.h:83-89`):

| What | Entry |
|---|---|
| power domains DISPLAY (13) and CAMERA (3) | `config_scmi.h:458-459` (the configuration tool derives them; the `.cfg` has no line for them) |
| performance domains DISP (12) and CAM | `config_scmi.h:467-468` |
| clocks DISP1PIX (80), LDBPLL and LDBPLL_VCO (38, 37), VIDEOPLL1 and its VCO (19, 18), MIPIPHYCFG, MIPIPHYPLLBYPASS, MIPIPHYPLLREF, MIPITESTBYTE (66-69), LPI2C3 | `config_scmi.h:251,269-270,272,294-297,315-316`; `.cfg:584,596` |
| resources, owner with non-secure read/write (`.cfg:562`): DC and all its parts, BLK_CTRL_DISPLAYMIX, BLK_CTRL_CAMERAMIX, CAMERA1-8, LVDS, MIPI_CSI0/1, MIPI_DSI, MIPI_PHY, VIDEO_PLL1, LPI2C3, LPTPM5, LPTPM6, GPIO5 | `.cfg:608-643,755,776,794-795,804-808,892` |
| pins: GPIO_IO06 (TPM5, `PWM_2`, the X12 backlight), XSPI1_DATA4 (GPIO5_IO04, the backlight enable), GPIO_IO12, GPIO_IO19 (`PWM_3_DSI`), GPIO_IO28/29 (`I2C_2_DSI`); the LVDS and DSI pads are dedicated and have no pin entry | `.cfg:946,952,959,968-969,1021`; pads `ml:imx95-verdin.dtsi:885-887,1027-1028,1037-1038` |

**DISPAPB, DISPAXI and DISPOCRAM (75, 76, 78) belong to no agent.** They are
on the System Manager's own list "Modified via PERF protocol"
(`.cfg:149-170`); no agent has a clock permission for them, so an enable or
a rate request returns `DENIED` (permission below SET or EXCLUSIVE,
`sm/rpc/scmi/rpc_scmi_clock.c:1078-1086,1268-1276`); reading the rate is not
checked. The System Manager runs them with the DISPLAY domain
(`devices/MIMX95/sm/dev_sm_clock.c:1511-1519` puts them, with VIDEOPLL1,
LDBPLL and DISP1PIX, in that domain) and sets their rates from the DISP
performance level (`devices/MIMX95/sm/dev_sm_perf.c:1277-1283,2093,2302`).
CAMAPB is the same for the DSI side (`.cfg:164`). So the image does not
switch these clocks: it turns DISPLAY (and, for DSI, CAMERA) on. Toradex's
System Manager starts every performance domain without a local PLL at its
run level, overdrive (`BOARD_PERF_LEVEL` = `DEV_SM_PERF_LVL_ODV`,
`brd_sm_tdx_common.c:107,163`; the loop `dev_sm_perf.c:1374-1394` clamps only
the DRAM and A55 domains, `:1871-1909`), and the configuration sets no other
level (`.cfg` has only `PERF_A55` lines). DISP (12) and CAM (11) therefore
run at ODV, DISPAXI and CAMAXI from the 800 MHz parent (`dev_sm_perf.c:815-836,
921-942`), unless an agent lowered them: no perf request is needed, Z0 reads
the level.

**What turns them off.** The System Manager keeps one vote per agent per
power domain and clock. It clears an agent's votes, which turns a domain off
unless another agent voted for it, in one function
(`sm/rpc/scmi/rpc_scmi_base.c:1024-1130`, power `:1127` and
`sm/rpc/scmi/rpc_scmi_power.c:791-806`, clocks `:1120`), called in two cases
only: the logical machine is shut down or reset (`sm/lmm/lmm_sys.c:1055-1066`
into `sm/lmm/lmm.c:265-276` and `sm/rpc/scmi/rpc_scmi.c:456-470`), or an
agent sends BASE_RESET_AGENT_CONFIGURATION, which needs a base permission of
PRIV over the target (`rpc_scmi_base.c:913-952`) and no agent in this
configuration has any base permission (`config_scmi.h` has no `basePerms`).
The AP machine's stop list names only the A55 domains (`.cfg:452-492`), and
no other agent may vote for DISPLAY (the M7 agent holds only its own domain,
`config_scmi.h:93`). So:

- a U-Boot `go` or `booti`, a normal kexec and a crash kexec are invisible to
  the System Manager: the same agent on the same channel, no machine reset.
  The DISPLAY domain and the clock votes stay as the previous program left
  them. A normal kexec still loses the display, because Linux's own drivers
  power it down on the way out; a crash kexec skips them and keeps it.
- a reset of the AP machine (its watchdogs WDOG4 and the software fault give
  `lm_reset`, WDOG3 `sys_reset`, `.cfg:551-553`) turns the display off.
- our image can turn the display off itself (a DISPLAY off vote from AP-NS);
  the adopt probe must not send one.

## 2. The Mallow, and the other boards

What the Verdin iMX95 brings to the Verdin edge connector:

- **No HDMI.** The `HDMI_1_*` pins are "Not connected. HDMI not supported on
  Verdin i.MX 95" (`V95:` section 3.2, Table 8, page 17); "HDMI port is not
  natively supported ... can be enabled with a DSI-to-HDMI bridge solution on
  the carrier board" (`V95:` 5.4, page 40).
- **One 4-lane MIPI DSI** on `DSI_1` (pins 23-49), straight from the combo
  D-PHY that the DSI shares with one CSI-2 receiver; no multiplexer on the
  module, the mode chosen by `Tx_Rxz` in `COMBO_PHY_MODE_CONTROL`
  (`V95:` 5.4.1, Table 22, pages 40-41). Backlight `PWM_3_DSI` (pin 19,
  GPIO2_IO19), enable `GPIO_10_DSI` (pin 21) through the module's GPIO
  expander (Table 22, page 41).
- **Two native LVDS channels**: LVDS0 on pins 88-114, LVDS1 on pins 118-144
  (module-specific pins), single or dual channel, 18 or 24 bit; "both LVDS
  displays must use the same resolution and timing" (`V95:` 5.4, 5.4.2,
  Tables 23-24, page 42).
- The display I2C buses: `I2C_2_DSI` is LPI2C3 (pins 53/55), `I2C_3_HDMI` is
  I3C2 (unused here), `I2C_1` is LPI2C4 (pins 12/14)
  (`ml:imx95-verdin.dtsi:387-392,467-486`).

### The Mallow

| Mallow connector | Signals | What sits between the SoC and it | I2C | What the SoC must drive | Source |
|---|---|---|---|---|---|
| X12 LVDS, Hirose DF13 40-pin; X13 touch (FFC 10-pin). **This board: the Toradex Capacitive Touch Display 10.1" LVDS** (owner, 2026-11-24; Linux's `card0-LVDS-1`) | `LVDS_1_A` = Verdin pins 88-114 = **LVDS0**; `LVDS_1_B` = pins 118-144 = LVDS1; backlight PWM pin 35 (Verdin 16, `PWM_2` = pad GPIO_IO06, TPM5 channel 0), enable pin 37 (Verdin 46, `I2S_2_D_OUT` = pad XSPI1_DATA4, GPIO5_IO04); +12 V backlight through jumper JP1 | **nothing**: native LVDS, no bridge | touch only (the panel needs none; X13, out of scope) | DPU, interleaver, LDB, LVDS PHY 0, LDB PLL; TPM5 PWM and one GPIO for the backlight | `MAL:` 2.9.3, Tables 16-17, pages 24-25; `V95:` Table 23; pads hal_nxp `fsl_iomuxc.h` (MIMX9596) `IOMUXC_PAD_GPIO_IO06__TPM5_CH0`, `IOMUXC_PAD_XSPI1_DATA4__GPIO5_IO_BIT4` |
| X4 MIPI DSI, Würth 687134149022 34-pin FFC (Toradex "Simple MIPI DSI"). **Not this board's setup** since 2026-11-24 (the owner's statement of 2026-11-21 had the Toradex Capacitive Touch Display 10.1" DSI here; under Linux nothing answers on `I2C_2_DSI`) | `DSI_1` clock and 4 lanes (pins 2-15), `GPIO_10_DSI` (pin 17, "display is OFF when the signal is Low", pull-up on the display), `PWM_3_DSI` (18, 10K to GND), `GPIO_9_DSI` (19, from the display), `I2C_DSI` (20/21 = Verdin 55/53, 1.8K to 1.8 V), `DSI_RESET_CON#` (22 = Verdin 42), 1.8/3.3/5 V | the display carries a **TI SN65DSI83** DSI-to-LVDS bridge and a Riverdi RVT101HVDNWC00-B LVDS panel (Toradex's 7" DSI display the same bridge with an RVT70HSLNWCA0) | SN65DSI83 at 0x2C and the touch controller (Ilitek ILI2132) at 0x41, both on `I2C_2_DSI` (LPI2C3) | DPU, interleaver, pixel link, DW MIPI DSI, combo PHY, then the bridge over I2C; `GPIO_10_DSI` and `GPIO_9_DSI` sit on the module's I/O expander (section 4(b)) | `MAL:` 2.9.1, Table 14, pages 22-23; `tdx:imx95-verdin-panel-cap-touch-10inch-dsi.dtso:32-60,86-125`, `tdx:imx95-verdin-panel-cap-touch-7inch-dsi.dtso:33` |
| X14 HDMI | fed from the Verdin `HDMI_1` pins | nothing, and the module leaves those pins unconnected | | **dead with this module** | `MAL:` 2.9.2, Table 15, pages 23-24; `V95:` Table 8 |

So the Mallow has no HDMI with this module, and the owner's board takes its
picture from **X12**: the Toradex 10.1" LVDS display, the shortest path to a
picture, with no bridge, no I2C, no DSI PHY and one power domain (section
4(b') takes it apart). The X4 path (the 10.1" DSI display through an
SN65DSI83, Toradex's `imx95-verdin-panel-cap-touch-10inch-dsi.dtso`;
section 4(b)) was built for the owner's statement of 2026-11-21 and is kept;
X4 is a Toradex "Simple MIPI DSI" FFC, so such a display plugs in directly
(the "DSI Display Adapter" the overlay's header mentions is for the
Development Board's and Dahlia's Samtec connector, `:5-8`).

X12, this board: Toradex's overlay for it (`imx95-verdin-panel-cap-touch-10inch-lvds.dtso`,
"carrier boards with a Toradex standard LVDS display connector (e.g.,
Mallow)", `:3-6`) names the whole chain: panel 1280x800 at 71.1 MHz, VESA
24-bit (`:34-62`); DPU, pixel link, interleaver channel 0, LDB channel 0,
LVDS PHY 0 (`:65-106,126-137`); LDBPLL_VCO 2,986.2 MHz and LDBPLL 497.7 MHz
("LDBPLL_VCO = 6 * 7 * pixelclk, LDBPLL = 7 * pixelclk", `:80-83`);
backlight `PWM_2` on TPM5 and enable `I2S_2_D_OUT` (GPIO5_IO04) (`:22-32`).
The board's Linux runs exactly that (2026-11-25: the clocks, the LVDS CSR,
FrameGen0 at 1440 x 823 total, `platform/42500000.pwm` channel 0 with
inverse polarity; section 6). The pixel link enabled there is questioned
upstream: Liu Ying (NXP) says the pixel link belongs only to the DSI path
(dri-devel RFC thread, 2026-07-06); the board's Linux has it valid and
enabled under the LVDS panel (U5). On the DSI path the pixel link is
certainly used (section 4(b)).

Mainline's Mallow file enables `I3C2`, `LPI2C3` and `LPI2C4` and puts only a
temperature sensor (0x4F) and the carrier EEPROM (0x57) on `I2C_1`
(`ml:imx95-verdin-mallow.dtsi:107-131`); no display node is in mainline for
any Verdin carrier.

### The other boards, for comparison

| Board | Display connectors | Between SoC and connector | I2C, address | Source |
|---|---|---|---|---|
| Verdin Development Board | X48 `DSI_1` (Samtec LSS-130); J10 "Verdin Mezzanine LVDS" | DSI: Toradex adapters (DSI to HDMI: Lontium LT8912B; DSI to LVDS: TI SN65DSI84; DSI display adapter to the DSI displays above); LVDS: native | LT8912B 0x48 and SN65DSI84 0x2C on `I2C_1` (LPI2C4) | `tdx:imx95-verdin-dsi-to-hdmi.dtso:5-7,65-75`; `tdx:imx95-verdin-dsi-to-lvds-panel-cap-touch-10inch.dtso:95-101`; `tdx:imx95-verdin-mezzanine-panel-cap-touch-10inch-lvds.dtso` header |
| Dahlia | X17 `DSI_1` (LSS-130) | the same DSI adapters | as above | the same overlays' headers |
| Ivy, Yavia, Zinnia | not studied (Ivy and Zinnia enable neither `I2C_2_DSI` nor `I2C_3_HDMI` in mainline) | | | `ml:imx95-verdin-ivy.dtsi`, `-zinnia.dtsi` |
| NXP i.MX 95 EVK (19x19) | LVDS through NXP's LVDS-to-HDMI adapter; DSI through an ADV7535 adapter | ITE IT6263; ADV7535 | IT6263 0x4C on LPI2C3; ADV7535 0x3D on LPI2C2 | `nxp:imx95-evk-it6263-lvds0-common.dtsi:29-34`; `nxp:imx95-19x19-evk-adv7535.dtso:14-19` |
| NXP FRDM i.MX 95 (15x15) | HDMI on the board | IT6263 on LVDS channel 1 | 0x4C on LPI2C4 | `nxp:imx95-15x15-frdm.dts:343-357,497-526` |

The FRDM's on-board IT6263 is the only HDMI path among the candidates that
needs no adapter; it is also the one path validated by the upstream port
(below). For the Mallow it does not matter.

### What of our code carries over

| Ours | From | On the Mallow |
|---|---|---|
| `ip::sn65dsi8x` (`driver/rust/src/ip/sn65dsi8x.rs`) | the Verdin AM62P's SN65DSI83 and the Verdin iMX8MP's SN65DSI84 (`driver/docs/am62p-display-cold.md`, `driver/docs/imx8mp-display-cold.md`) | **yes, unchanged**: the i.MX8MP drives the same panel (Riverdi 10.1", 1280x800, 1404 x 840 total) through the same bridge family; only the pixel clock (70 MHz) and the lane rate (420 Mbit/s) differ (section 4(b)) |
| `ip::dw_mipi_dsi` (`driver/rust/src/ip/dw_mipi_dsi.rs`) | the STM32MP25's Synopsys DW MIPI DSI host | **the host sequence and plan**: the i.MX 95 DSI is the same DW core (`nxp:drivers/gpu/drm/bridge/imx/imx95-mipi-dsi.c:23`). Two changes: `probe` accepts ST's versions only (`:447-452`), and the `Phy` trait (`:265`) gets a new implementation for the NXP combo D-PHY (section 4(b)) |
| `firmware::scmi` (`driver/rust/src/firmware/scmi.rs`) | the STM32MP2 over OP-TEE | **the codec and client** (power, clock, perf); the `Transport` trait (`:127`) needs an i.MX MU-plus-SRAM transport, and the client a CLOCK_PARENT_SET (message 0xD, `tsm:sm/rpc/scmi/rpc_scmi_clock.c:61,524`) for DISP1PIX and the MIPI PHY clocks |
| `ip::adv7535` | the STM32MP257F-DK | no (NXP's EVK adapter only) |
| `ip::lcdifv3`, `ip::samsung_dsim`, `ip::cdns_dsi`, `ip::ti_dss7` | i.MX8MP, AM62P | no: different controller and DSI host |
| LT8912B | none in the tree | only for the DSI-to-HDMI adapter, which does not fit the Mallow's X4 |
| an LPI2C, a PCAL6416A and a TPM PWM driver | none in Rust (`ip::stm32_i2c`, `ip::imx_pwm` are other blocks) | LPI2C3 for the bridge, LPI2C2 for the module's I/O expander that holds the bridge enable, TPM6 for the backlight (section 4(b)). The bridge driver reaches I2C and GPIOs through `Env::i2c_write`, `i2c_write_read`, `gpio_set` (`driver/rust/src/env.rs:54-55`, served by the C side): Zephyr's `nxp,lpi2c` and PCA-series GPIO (`nxp,pcal6416`) drivers serve them on this A55 board (U19, answered by the build); the TPM PWM is ours (`ip::tpm_pwm`) |

The X12 LVDS path needs no bridge code (new: `soc::imx95::ldb`, about 170
lines, and the board module with the backlight); the X4 path reuses the
bridge and the DSI host and adds the combo D-PHY.

## 3. What exists upstream, and what U-Boot leaves

| Where | State | Source |
|---|---|---|
| mainline Linux | **no i.MX 95 display.** `imx95.dtsi` has no display node; the clock and power ids exist; the blk-ctrl clock driver knows `nxp,imx95-display-csr`, `-lvds-csr` and `-display-master-csr`; `drivers/gpu/drm/imx/dc/` matches only `fsl,imx8qxp-dc`; `fsl-ldb.c` has no i.MX 95 entry | `ml:imx95.dtsi` (grep); `ml:drivers/clk/imx/clk-imx95-blk-ctl.c:163-257,532-537`; `ml:drivers/gpu/drm/imx/dc/dc-drv.c:247`; `ml:drivers/gpu/drm/bridge/fsl-ldb.c:381-385` |
| posted series | Marek Vasut, "[PATCH 00/39] Add i.MX95 DPU/DSI/LVDS support", 2025-10-11: the DPU in the `dc` driver, tested on a "Toradex i.MX95 Verdin EVK v1.2" (DSI through LT8912, single LVDS panel); review asked for a separate module; not merged. Piyush Patle, "[RFC] drm/imx: upstream direction for i.MX95 display support", 2026-06-24: an LVDS-only port validated on the FRDM (IT6263, channel 1, 1080p60); open issues: a full modeset wedges the ExtDst shadow load (FrameGen must be disabled and re-enabled), the clock list is wrong, the two display engines are not modelled; no series posted by 2026-10-18 | `lwn.net/Articles/1041688/`; the dri-devel thread (read through `ratatoskr.run/dri-devel/2026/06/17170118/t`) |
| NXP's kernel | the full stack: `dpu95/` (11,743 lines; 3,383 of them the blitter, local dimming and other SoCs' data), `imx95-pixel-interleaver.c` (402), `imx95-pixel-link.c` (315), `imx95-ldb.c` (578), `imx95-mipi-dsi.c` (1,348), the LVDS PHY in `phy-fsl-imx8mp-lvds.c` (317, shared with i.MX8MP/93) | `nxp:drivers/gpu/drm/imx/dpu95/`, `nxp:drivers/gpu/drm/bridge/imx/`, `nxp:drivers/phy/freescale/phy-fsl-imx8mp-lvds.c:297-299` |
| Toradex's kernel | NXP's stack plus the Verdin overlays (section 2) | `tdx:` |
| mainline U-Boot | no i.MX 95 video: `drivers/video/imx/` holds IPU, LCDIF and LDB of older SoCs; no Verdin iMX95 defconfig | `mub:drivers/video/imx/`, `mub:configs/` |
| NXP's U-Boot | i.MX 95 video drivers (`imx95_dpu.c`, `imx95-ldb.c`, the interleaver and pixel link, `dw_dsi_imx95.c`) and EVK defconfigs that light a panel (`imx95_19x19_evk_lvds_defconfig`: `VIDEO_IMX95_DPU`, `_LVDS`, `PHY_IMX8MP_LVDS_PHY`, `SPLASH_SCREEN`) | `nub:drivers/video/nxp/imx/`, `nub:configs/imx95_19x19_evk_lvds_defconfig` |
| **Toradex's U-Boot** | carries the same drivers but **does not use them**: `verdin-imx95_defconfig` enables no video; its device tree includes the upstream `imx95.dtsi`, which has no display node; the only Verdin iMX95 device tree in it is `imx95-verdin-wifi-dev` | `tub:configs/verdin-imx95_defconfig:13,41`; `tub:arch/arm/dts/imx95-verdin.dtsi:12` |
| Zephyr | DPU and DSI from the M7 (section 1); no A55 display, no LVDS, no Verdin iMX95 | `z:` |

The U-Boot DPU driver is the shortest whole sequence read: 1,082 lines for
one plane (FetchLayer0 into LayerBlend1 over ConstFrame0, ExtDst, DomainBlend,
FrameGen; XRGB8888; the display CSR clock select `DSIP_CLK_SEL` = 2 for LVDS
PLL / 7) (`tub:drivers/video/nxp/imx/imx95_dpu.c:331-334,543-599,716-822`).
Its `remove` stops the FrameGen and the fetch (`:1017-1029`); the driver
sets only `DM_FLAG_PRE_RELOC` (`:1080`).

## 4. Routes

### (a) Adopt a display something else left running

What the scanout looks like from the CPU, from the BSD header: FrameGen0
`FGENABLE` (0x4B6B008C) bit 0 set, `FGCHSTAT` (0x4B6B009C) `PrimSyncStat`
set, `FGTIMESTAMP` (0x4B6B0098) moving; the plane is the fetch unit the
previous stage used: FetchLayer0 `BASEADDRESS0`/`MSB0` (0x4B5D0018/1C),
`SOURCEBUFFERATTRIBUTES0` (stride and bits per pixel, 0x4B5D0028),
`SOURCEBUFFERDIMENSION0` (0x4B5D002C), `LAYERPROPERTY0` (source buffer enable,
0x4B5D0048), or FetchYUV0 for Zephyr's own M7 driver. The active size is
FrameGen0 `HTCFG1`/`VTCFG1`. Writing pixels into that buffer and reading them
back is the whole adopt. Nothing may be read before the DISPLAY domain is
known to be on (U6).

Who could leave one on the Mallow:

| Previous stage | Leaves a display? | Note |
|---|---|---|
| Toradex's U-Boot as shipped | **no** (section 3) | |
| a Toradex U-Boot rebuilt with NXP's video drivers and a Mallow DSI device tree (with an SN65DSI83 driver, which the read U-Boot tree does not show) | yes, by NXP's EVK precedent | a boot loader of our own to carry, as the T6 note concluded for Rockchip's (`driver/docs/nanopc-t6-display.md`, 2(b)); whether `go` leaves the FrameGen running is open (U9). Not proposed |
| Linux (Toradex's 6.18 BSP with the overlay `imx95-verdin-panel-cap-touch-10inch-dsi.dtbo`), then a crash kexec into Zephyr | yes, if the board runs that kernel with that overlay applied | the T6's development route (`driver/docs/nanopc-t6-display.md`, 2(a)); the crash path skips the drivers' shutdown, so the DPU keeps scanning; the logical machine is not reset (section 1). Needs kexec and a crash reservation in that kernel (U8) |
| mainline Linux | no (no driver) | |

**(a) cannot run on the board's image** (2026-11-25, M3): Toradex's
Reference Multimedia Image 7.8.0 (kernel 6.6.157-7.8.0) has
`# CONFIG_KEXEC is not set` and `# CONFIG_CRASH_DUMP is not set`, so there is
no crash kexec to keep the panel running into Zephyr (U8). Its Linux does
drive the X12 panel, so the golden dump, (a)'s main value, came from M4's
reads instead (section 6). (a) would need a kernel of our own build: not proposed.

Needs: a SCMI transport only to read the DISPLAY domain state first; no
clock or power change. Size: small, as on the T6: a reader of a dozen
registers, a pattern, a read-back. Value: it gives the golden dump (the
register values of the working DSI mode on this board: DPU, display CSR,
camera-side CSRs, DW host, and the bridge's I2C registers) that the cold path
is checked against, and it settles the points where NXP's two sources
disagree (U13-U16). It is development only; it is not the product.

### (b) Cold: X4 DSI from Zephyr (kept; not this board's setup since 2026-11-24)

Implemented for the owner's statement of 2026-11-21 and kept, selectable
(`CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X4_DSI`); its shared steps (SCMI, the
display CSR, the interleaver, the DPU) are the X12 path's too. Everything
below is for the Toradex Capacitive Touch Display 10.1" DSI on X4, as
Toradex's overlay
`tdx:imx95-verdin-panel-cap-touch-10inch-dsi.dtso` (cited `dsi.dtso:N`)
describes it. Register maps are hal_nxp's BSD headers; the sequences are
hal_nxp's `fsl_mipi_dsi.c` (BSD-3, cited `fsl_mipi_dsi.c:N`), Zephyr's
`dsi_nxp_dwc.c` (Apache-2.0, `dsi_nxp_dwc.c:N`), and, for facts only, NXP's
glue `nxp:drivers/gpu/drm/bridge/imx/imx95-mipi-dsi.c` (GPL, `glue:N`; Toradex's
copy is the same file) and `nxp:ti-sn65dsi83.c` (GPL, `sn65:N`). Where the
permissive and the GPL source give different values, both are listed and a
U-number names the board reading that decides.

**The display.**

| What | Value | Source |
|---|---|---|
| Panel | Riverdi RVT101HVDNWC00-B, 217 x 136 mm, LVDS `vesa-24`, behind the SN65DSI83 | `dsi.dtso:32-37` |
| Mode | 1280 x 800, pixel clock **70.000 MHz**; H: active 1280, front porch 36, sync 24, back porch 64, total **1404**; V: active 800, front porch 8, sync 8, back porch 24, total **840**; hsync and vsync active low, DE active high, data on the rising edge; refresh 70 MHz / (1404 x 840) = **59.36 Hz** | `dsi.dtso:39-53` |
| DSI link | 4 data lanes, RGB888 (24 bpp), video **burst** mode, no EoT packet, continuous clock (the SN65DSI83 asks for the mode flags `VIDEO`, `VIDEO_BURST`, `VIDEO_NO_HFP`, `VIDEO_NO_HBP`, `VIDEO_NO_HSA`, `NO_EOT_PACKET`, format RGB888) | `dsi.dtso:100`; `sn65:921-925` |
| Lane rate | 70 MHz x 24 / 4 = **420 Mbit/s** a lane (Linux takes `pixel clock x bpp / lanes` with no margin: `glue:887-911` through `phy_mipi_dphy_get_default_config`); DSI clock lane 210 MHz (DDR); lane byte clock 52.5 MHz | `glue:887-911,1093-1118` |
| Same as the i.MX8MP | the same panel and timing (1404 x 840) run on the Verdin iMX8MP at 69.3 MHz and 426.6 Mbit/s, 2.6 % above the pixel payload, because the Samsung DSIM broke with no margin (`driver/docs/imx8mp-display-cold.md`, "The chain"); here the DW host runs with none (risk below, U17) | |

**Clock plan (SCMI, agent AP-NS).** All rates are Toradex's overlay and NXP's
`imx95.dtsi`; the ids are `imx95-clock.h` (`IMX95_CCM_NUM_CLK_SRC` = 41).

| Clock (id) | Parent | Rate | Source |
|---|---|---|---|
| VIDEOPLL1_VCO (18) | | 3,360 MHz | `dsi.dtso:72-76` |
| VIDEOPLL1 (19) | VIDEOPLL1_VCO | 420 MHz (/8) | `dsi.dtso:72-76` |
| DISP1PIX (80) | **VIDEOPLL1** | 70 MHz (420 / 6, exact): the DPU's `pix` and the DSI host's `pix`; the DPU sets it to the mode's clock, `tub:imx95_dpu.c:592-593` | `dsi.dtso:72-75`; `nxp:imx95.dtsi:2109-2113` |
| MIPIPHYCFG (66) | 24M (2) | 24 MHz: `cfgclkfreqrange` = (24 - 17) x 4 = **0x1C** (`glue:665-672`; hal and Zephyr write 0x1C, `dsi_nxp_dwc.c:109-111`) | `nxp:imx95.dtsi:2115-2120` |
| MIPIPHYPLLREF (68) | 24M (2) | 24 MHz, the D-PHY PLL's input (Fin) | as above; `PERI_CAMERA_DSI_MASTER_CSR.h:489-495` (`Dphy_ref_clock_source` 0 = 24 MHz) |
| MIPIPHYPLLBYPASS (67) | VIDEOPLL1 | (Linux sets the parent; the PLL is in clock-generation mode, so it carries nothing) | `nxp:imx95.dtsi:2115-2120` |
| CAMAPB (62), DISPAPB/AXI/OCRAM (75, 76, 78) | | the System Manager's, from the CAM and DISP perf levels (ODV, section 1) | `tsm:` |
| LPI2C3 (129), LPI2C2 (48), TPM6 (155) | | the bridge bus (100 kHz), the expander bus (400 kHz), the backlight PWM | `ml:imx95-verdin.dtsi:395-399,468-476`; `tsm:config_scmi.h:271-272,310` |

AP-NS holds every one of these with ALL (section 1, and `config_scmi.h:271-272,310`
for the I2C and TPM clocks). DISP1PIX's parent and the PHY clocks' parents
need CLOCK_PARENT_SET.

**The NXP combo D-PHY PLL for 420 Mbit/s.** The PLL output is the DDR clock,
Fout = lane rate / 2 = **210 MHz**; Fout = Fin x M / (N x div), Fin 24 MHz,
2 MHz <= Fin / N <= 8 MHz, M 64-625, N 1-16, div 1/2/4/8 from
`vco_cntrl[5:4]` (`glue:155-170,549-651`); hal's form is
VCO = Fin x (M_field + 2) / (N_field + 1) with VCO = 2 x Fout for Fout in
160-320 MHz (`fsl_mipi_dsi.c:505-563,1153-1180`). Both searches land on the
same exact point:

| Parameter | Value | Linux (`glue:`) | hal (`fsl_mipi_dsi.c:`) |
|---|---|---|---|
| N | 4 (Fin / N = 6 MHz); field N - 1 = 3 | first exact hit, n = 4 (n = 3 gives M 53, below 64), `:594-631` | n_field = 3, `:530-560` |
| M | 70; field M - 2 = 68 = **0x44** | `:119-123,744-749` | m_field = 68, `:1290-1291` |
| VCO, div | 420 MHz, / 2 | `vco_cntrl` 0x1F (band 160-220 MHz) or 0x19 (210-330); both have div 2, Linux keeps the first: **0x1F**, `:226-238` | **0x19** (`{210, 25}`), `:1184-1205` |
| prop_cntrl | 0x0D | `:226-238` | 13, `:1109-1121` |
| hsfreqrange | | **0x16** (`{449, 0x16}`), `:241-310` | **0x05** (`{425.0, 5}`), `:1064-1100` |
| sr_osc_freq_target | | 0x7D0 (always), `:732-733` | **0x384** (Fout <= 500 MHz), `:1127-1150` |

The test-interface writes (8-bit registers reached through the DW host's
`PHY_TST_CTRL0/1` at 0xB4/0xB8, the 12-bit test code in two halves,
`fsl_mipi_dsi.c:1212-1240`, `glue:436-498`), in hal's order
(`fsl_mipi_dsi.c:1243-1317`), with the value for this mode:

| Test code | Register | Value | Differs? |
|---|---|---|---|
| 0x16A | PLL_13 `pll_mpll_prog_rw` | 0x03 | |
| 0x1AB, 0x1AA | CB_1, CB_0 (LP-RX reference) | 0x06, 0x53 | |
| 0x1AC | CB_2 `cb_clkdiv_clk_en_rw` (below 450 Mbit/s) | 0x10 | |
| 0x402 | CLK_TERMLOWCAP | 0x02 | |
| 0x272, 0x271, 0x270, 0x272 | SLEW_7 off, `sr_osc_freq_target` high, low, SLEW_7 on | 0x00, **0x03, 0x84** (hal) / **0x07, 0xD0** (Linux), 0x10 | U15 |
| 0x17A, 0x179 | PLL_29, PLL_28: M field | 0x00, 0x44 | |
| 0x178 | PLL_27: N override enable, N field | 0x98 | |
| 0x17B | PLL_30: VCO override enable, `vco_cntrl`, M override enable | **0xB3** (hal, 0x19) / **0xBF** (Linux, 0x1F) | U14 |
| 0x15E, 0x162 | PLL_1 `cpbias` 0x10; PLL_5 `gmp` 1, `int` 0 | 0x10, 0x01 | |
| 0x173-0x176 | PLL_22-25: lock thresholds | 0x02, 0x00, 0x60, 0x03 | |
| 0x166 | PLL_9 `pll_lock_sel_rw` | 0x04 | |
| 0x16E | PLL_17: `prop_cntrl`, power-on override | **0x0D** (hal: its comment says the power-on bits are set, its value does not) / **0xCD** (Linux sets bits 7:6, `glue:790-793`) | U15 |
| 0x17C | PLL_31: clock out left and right | 0x03 | |

Then hal waits 100 ms (`fsl_mipi_dsi.c:1316`). Linux writes the PLL_* codes
read-modify-write (`glue:513-531`); hal writes whole bytes. U-Boot's
`tub:dw_dsi_imx95.c` has Linux's values (`:249-250,575-581,624-641`).

**The camera-side CSRs** (CAMERA domain, CAMAPB; addresses
`hal:MIMX9596_ca55_COMMON.h:810-830,2017`, fields the `PERI_CAMERA_DSI_*`
headers):

| Register | Value | Meaning | Source |
|---|---|---|---|
| DSI master CSR 0x4AD10004 `DSI_PIXEL_LINK_CONTROL` | 0 | `Pixel_link_sel` = pixel link 0 (interleaver channel 0, display engine 0) | `MASTER_CSR.h:472-478`; `dsi_nxp_dwc.c:112-113`; Linux's mux `nxp:imx95.dtsi:2168-2173`, `glue:381-427,809` |
| DSI master CSR 0x4AD10008 `DSI_CLOCK_SETTING` | 0 | PLL reference 24 MHz, not the pixel-link clock | `MASTER_CSR.h:484-500`; `glue:823` |
| DSI master CSR 0x4AD10000 `DSI_CLOCK_GATING_CONTROL` | 0x2 | display 0 async FIFO clock on, display 1 gated, D-PHY PLL clkin/clkout/clkext on (1 = gated) | `MASTER_CSR.h:428-466`; `glue:861-862` |
| DSI stream CSR 0x4AD00000 `DSI_HOST_CONFIGURATION` | 0 | `Pixel_link_format` RGB 24-bit, `shutdown` 0 | `STREAM_CSR.h:429-458`; `glue:825-828` |
| PHY CSR 0x4AD20100 `COMBO_PHY_MODE_CONTROL` | **0xF3** (Linux: `PHY_enable_ext` lanes 0-3, `PLL_clksel` 01 clock generation, `Tx_Rxz` 1 DSI) / **0x03** (Zephyr: no lane enables) | | `OR_CSI_PHY_CSR.h:622-655`; `glue:848-851`; `dsi_nxp_dwc.c:117`; U16 |
| PHY CSR 0x4AD20104 `COMBO_PHY_FREQ_CONTROL` | `Phy_cfgclkfreqrange` 0x1C, `Phy_hsfreqrange` 0x16 or 0x05: **0x0016001C** / **0x0005001C** | | `OR_CSI_PHY_CSR.h:657-669`; `glue:706-708`; `dsi_nxp_dwc.c:109-111`; U13 |
| PHY CSR 0x4AD20108 `COMBO_PHY_TEST_MODE_CONTROL` | 0x2000 (`turndisable_0`) after the PLL (Linux only) | | `OR_CSI_PHY_CSR.h:778-784`; `glue:859` |
| PHY CSR 0x4AD2010C `COMBO_PHY_TEST_MODE_STATUS` | read: `phy_lock` bit 11 | | `OR_CSI_PHY_CSR.h:934-940` |
| CSI-2 receiver 1 (0x4AD40000) test interface +0x50/+0x54, RX test code 0x302 | bit 1 (`HSRXENTERM` bypass on the shared PHY's clock lane), written and read back (Linux only) | | `glue:143-148,840-846`; `nxp:imx95.dtsi:2252-2256`; U16 |

And in the display CSR: 0x4B010000 `DSIP_CLK0_SEL` = 0 (CCM video PLL clock,
i.e. DISP1PIX; `PERI_DISPLAY_BLK_CTRL_DISPLAYMIX.h:428-438`,
`tub:imx95_dpu.c:331-334,595-596`), 0x4B010008 `PIXEL_LINK_CTRL` = 0x3
(`PL0_valid`, `PL0_enable`; `PERI_DISPLAY_BLK_CTRL_DISPLAYMIX.h:471-488`,
`dsi_nxp_dwc.c:114-116`, Linux's pixel-link bridge sets valid then enable in
its `enable`, `nxp:imx95-pixel-link.c:80-96,276-282`).

**The DW MIPI DSI host at 0x4ACF0000** (`hal:PERI_MIPI_DSI.h`; the sequence
is `ip::dw_mipi_dsi::attach`, which follows `dw-mipi-dsi.c`; hal's
`DSI_Init`, `DSI_SetDpiConfig`, `DSI_InitDphy`, `DSI_PowerUp` are the
permissive equivalent, `fsl_mipi_dsi.c:271-603`). For this mode,
`ip::dw_mipi_dsi::plan` gives:

| Field | Value | Note |
|---|---|---|
| `DPI_COLOR_CODING` | 0x5 (24 bit) | |
| `DPI_CFG_POL` | 0x6 (hsync, vsync active low) | the glue writes 0x6 whatever the mode (`glue:821`); the same here |
| `VID_MODE_CFG` | burst, low power in every blanking region | |
| `PCKHDL_CFG` | no EoTp | the bridge's `NO_EOT_PACKET` |
| `CLKMGR_CFG` escape divider | 3 (52.5 MHz / 3 = 17.5 MHz <= 20) | `esc_division(420, 20)` |
| `VID_PKT_SIZE` | 1280 | |
| `VID_HLINE_TIME`, `HSA`, `HBP` | 1053, 18, 48 lane byte clocks (burst: x 420 / 8 / 70, exact) | 1053 x 4 lanes = 4212 bytes a line against 3840 of pixels |
| `VID_VSA/VBP/VFP/VACTIVE_LINES` | 8, 24, 8, 800 | |
| PHY timing | clock LP-to-HS 65, HS-to-LP 40; data LP-to-HS 49, HS-to-LP 23 (byte clocks, the 450 Mbit/s row) | `glue:1125-1201`; the same row in `fsl_mipi_dsi.c:33-58` |
| `PHY_IF_CFG` | 4 lanes; stop wait 0x20 (Linux) / 0x28 (hal) | `fsl_mipi_dsi.c:452` |
| two-frame wait | 34 ms | |
| lock | `PHY_STATUS` bit 0, as hal polls it (`fsl_mipi_dsi.c:565-580`): `lock_in_phy_status` true | |

`probe` must accept the i.MX 95's `VERSION` (U18). The glue's `phy_ops`
map one to one onto the `Phy` trait: `get_lane_mbps` (420), `get_timing`
(the row above), `init` (master and stream CSRs, the CSI-1 termination
bypass, `COMBO_PHY_MODE_CONTROL`, `COMBO_PHY_FREQ_CONTROL`, the test-code
writes, `COMBO_PHY_TEST_MODE_CONTROL`, the clock gating; `glue:803-865`),
`power_off` (gate everything, `glue:867-885`). New code: that `Phy`
(about 250 lines with its tests) and a test-code writer.

**The SN65DSI83** at 0x2C on LPI2C3 (0x42530000, 100 kHz, pads GPIO_IO28/29,
`ml:imx95-verdin.dtsi:468-476,921-924`; `dsi.dtso:86-113`), enable
`GPIO_10_DSI`. `ip::sn65dsi8x::plan` with the i.MX8MP's `Board` (4 lanes,
24 bpp, format 2 = VESA, 200 ohm termination, no reset line) and the mode
above at 420 Mbit/s gives, and NXP's driver computes the same
(`sn65:337-370`):

| CSR | Value | |
|---|---|---|
| 0x0A | 0x05: `LVDS_CLK_RANGE` 2 (62.5-87.5 MHz), `HS_CLK_SRC` (0x85 once `PLL_EN_STAT`) | |
| 0x0B | 0x10: `DSI_CLK_DIVIDER` 3 (210 / 3 = 70 MHz LVDS clock) | |
| 0x10 | `CHA_DSI_LANES` 0 (four lanes); 0x26 in the i.MX8MP golden, our driver writes only those two bits | |
| 0x12 | 0x2A: `CHA_DSI_CLK_RANGE` 42 (210 <= f < 215 MHz) | the lane rate sits on the range's lower edge |
| 0x18 | 0x18 by our plan and the i.MX8MP's Linux dump of the same panel; **0x78** by `sn65:563-568` (HS and VS negative from the panel's `hsync-active`/`vsync-active` 0) | U20 |
| 0x20-0x3A | 1280, 800, sync delay 33, HSA 24, VSA 8, HBP 64, VBP 24, HFP 36, VFP 8 | the i.MX8MP golden holds the same bytes, `driver/src/display/golden-linux-2026-09-21.txt:934-942` |

The order is SLLSEC1I's (the bridge CSRs with the DSI clock lane in HS and no
video, then PLL, soft reset, then video), which NXP's driver keeps with
`pre_enable_prev_first` (the DSI host comes up first, `sn65:995`) and its
`pre_enable`/`enable` split (`sn65:473-670`).

**GPIOs, backlight, touch.**

| Signal | Where | What to do | Source |
|---|---|---|---|
| `GPIO_10_DSI` (Verdin 21, X4 17; Toradex calls it `DSI_1_BKL_EN`) | the module's NXP **PCAL6416A** I/O expander at **0x20** on **LPI2C2** (0x44350000, on-module `CTRL_I2C`, 400 kHz), line **3** | the bridge's EN (Toradex's `enable-gpios`) and, on the display, "display OFF when Low": low >= 10 ms, then high before the bridge's CSRs | `dsi.dtso:88-90`; `ml:imx95-verdin.dtsi:395-420`; `V95:` 1.7.9 and Table 22, page 41; `MAL:` Table 14 |
| `GPIO_9_DSI` (Verdin 17, X4 19) | expander line **2**, input | the touch interrupt (falling edge); not needed for the picture | `dsi.dtso:119-122` |
| `DSI_RESET_CON#` (Verdin 42 = `I2S_2_BCLK`, X4 22) | **GPIO5_IO06** (0x43850000; pad XSPI1_DATA6, 0x51E), active low, 1.8K pull-up on the Mallow | Toradex's overlay makes it the touch controller's reset; left undriven it is released by the pull-up | `dsi.dtso:117-124`; `ml:imx95-verdin.dtsi:875-877`; `MAL:` Table 14 |
| `PWM_3_DSI` (Verdin 19, X4 18) | **TPM6 channel 2** (0x42510000), pad GPIO_IO19 mux TPM6_CH2 (0x11E) | period 6,666,667 ns (**150 Hz**), normal polarity; brightness steps 0, 45, 63, 88, 119, 158, 203, 255 of 255, default step 4 (119, 47 %); 10K to GND on the Mallow, so an undriven pin is dark | `dsi.dtso:24-30,158-161`; `ml:imx95-verdin.dtsi:687-690,1037-1039`; `MAL:` Table 14 |
| touch | **Ilitek ILI2132 at 0x41** on LPI2C3, the bridge's bus | not part of the picture | `dsi.dtso:115-125` |

AP-NS owns LPI2C2 and LPI2C3, LPTPM6, GPIO2 and GPIO5 and their pins
(`tsm:.cfg:752,755,775-776,795,959,968-969,978-979,1023`). The expander's own
registers (output port, configuration port) are from NXP's PCAL6416A data
sheet, not read here (U19).

**The order, cold** (the i.MX8MP's order, `driver/docs/imx8mp-display-cold.md`
"The sequence", which the bridge's data sheet fixes; hal's and Zephyr's DSI
steps inside it):

| Step | What | Registers | Permissive source |
|---|---|---|---|
| 1 | SCMI: power DISPLAY (13) and CAMERA (3) on; read perf DISP (12) and CAM (11) (ODV expected); VIDEOPLL1_VCO 3,360 MHz, VIDEOPLL1 420 MHz; DISP1PIX parent VIDEOPLL1, 70 MHz; MIPIPHYCFG and MIPIPHYPLLREF parent 24M, 24 MHz; MIPIPHYPLLBYPASS parent VIDEOPLL1; enable DISP1PIX, 66, 67, 68, LPI2C2/3, TPM6 | (SCMI) | `firmware::scmi` + MU transport + CLOCK_PARENT_SET |
| 2 | Expander: `GPIO_10_DSI` output low (bridge in reset, display off) for at least 10 ms; backlight PWM at 0 | PCAL6416A over LPI2C2; TPM6 | Zephyr's `gpio_pca_series.c` (U19) |
| 3 | Display CSR: `DSIP_CLK0_SEL` 0 (CCM); interleaver control `Mode` 0 (bypass) | 0x4B010000, 0x4B010004 | `PERI_DISPLAY_BLK_CTRL_DISPLAYMIX.h` |
| 4 | Pixel interleaver channel 0, as for LVDS | `PERI_DISPLAY_INTERLEAVER.h:411-421` | |
| 5 | DPU configured, not started: one plane, LayerBlend1 over ConstFrame0, ExtDst0, DomainBlend0, FrameGen0 1280 x 800 in 1404 x 840 | `PERI_DISPLAY_SEERIS.h` | `fsl_dpu.c`; `display_socionext_dpu.c:256-327` |
| 6 | Pixel link 0: master CSR select 0, clock setting 0; stream CSR RGB 24; display CSR `PIXEL_LINK_CTRL` 0x3 | the table above | `dsi_nxp_dwc.c:112-116` |
| 7 | DW host attach (`ip::dw_mipi_dsi::attach`): `PWR_UP` 0, escape divider, DPI, packet handler, burst video config, command mode, line and vertical timing, PHY held in reset, PHY timing, `PHY_IF_CFG`; then `Phy::init`: CSI-1 termination bypass, `COMBO_PHY_MODE_CONTROL`, `COMBO_PHY_FREQ_CONTROL`, the test-code table, `COMBO_PHY_TEST_MODE_CONTROL`, clock gating 0x2; `PHY_RSTZ` 0xF, `PWR_UP` 1, wait `PHY_STATUS` lock and clock-lane stop state; two frames; command mode with the clock lane requested in HS | `PERI_MIPI_DSI.h`, the CSR tables above | `fsl_mipi_dsi.c:271-603,1243-1317`; `dsi_nxp_dwc.c:44-133` |
| 8 | Bridge: `GPIO_10_DSI` high, ID (retried, as the AM62P display's power-up needed), CSRs, PLL, `PLL_EN_STAT`, soft reset, 10 ms (`ip::sn65dsi8x::Bridge::start`) | SN65DSI83 over LPI2C3 | SLLSEC1I Table 7-2 |
| 9 | DPU started: FrameGen0 enabled, shadow loads, wait `PrimSyncStat` | | as LVDS step 5 |
| 10 | DW host to video mode (`ip::dw_mipi_dsi::video_on`) | `MODE_CFG` | |
| 11 | Bridge link check: `IRQ_STAT` (0xE5) cleared, read after 1 ms (`check_link`; `sn65:646-668`) | | |
| 12 | Backlight: TPM6 channel 2, 150 Hz, the default duty | TPM | |

Expected size: the part shared with the LVDS path (the hal_nxp register
module, the DPU one-plane path, the interleaver, the MU transport and the
SCMI calls; sized under (b') below), plus the combo D-PHY `Phy` and its
test-code writer (about 250 lines), the camera-side CSR setup (about 80),
the board layer for the bridge, the expander and the PWM (about 150), and
host tests for the PLL search and the CSR values, with both sources' values
as cases. The DW host and the bridge are already ours.

### (b') Cold: X12 LVDS from Zephyr (this board; the product form)

The owner's display since 2026-11-24: the Toradex Capacitive Touch Display
10.1" LVDS on X12. Implemented in Rust from hal_nxp's BSD headers (the
`PERI_LDB.h` block is generated into `soc::imx95::regs::ldb` with the
others, `tools/hal-nxp/gen_regs.py`) and `fsl_ldb.c` / `fsl_dpu.c`, its
values checked against the board's Linux dump (section 6). The order, in
the sequence U-Boot's and hal_nxp's agree on
(`tub:drivers/video/nxp/imx/imx95_dpu.c:880-1006`;
`hal:mcux/mcux-sdk-ng/drivers/ldb_1/fsl_ldb.c:33-95`;
`z:drivers/display/display_socionext_dpu.c:256-327`), with the LDB placed
where the DSI side's steps are (after the DPU is configured, before
FrameGen0 starts), and what the code writes:

| Step | What | Values (the dump's, where it has the word) | Code |
|---|---|---|---|
| 1 | SCMI as AP-NS: DISPLAY (13) on and read back; the DISP level read (ODV, 3); LDBPLL_VCO (37) 2,986,200,000 Hz and LDBPLL (38) 497,700,000 Hz (CLOCK_RATE_SET, flags 0), both enabled, LDBPLL read back and divided by 7: 71,100,000 Hz. DISP1PIX (80) is not sent (Linux: 24 MHz, no user); DISPAPB/AXI/OCRAM never (section 1) | the dump's clocks | `display_power::power_on`, `PixelSource::LdbPll`, `ldb_rates` |
| 2 | display CSR: `DSIP_CLK0_SEL` = 2 (LVDS PLL Div/7), interleaver control 0 (bypass) | +0x0 = 0x2, +0x4 = 0 | `display::prepare` (`CLK_SEL_LDB`) |
| 4 | interleaver channel 0: `SW_RST` pulse (10 µs), CTRL 0x600 (HSYNC, VSYNC active low, DE high, RGB) | CTRL 0x600, SWRST 0, ICTRL 0 | `display::prepare` |
| 5 | the DPU's one plane (FetchLayer0 into LayerBlend1 over ConstFrame0, ExtDst0, DomainBlend0, FrameGen0), configured, not started; the panel's timing as FrameGen0 holds it, no DSI quirk: H 1280 + 60 + 40 + 60 = 1440, V 800 + 7 + 9 + 7 = 823, 59.99 Hz (`display::VERDIN_LVDS_10INCH`, U24) | HTCFG1 0x059F0500, HTCFG2 0x80630027, VTCFG1 0x03360320, VTCFG2 0x800F0008, the fetch words | `dpu::configure` with `dpu::Form::Hal` (U22) |
| 5' | pixel link 0 valid, then enable (as Linux has it; `Route::Lvds { pixel_link: false }` leaves it off, U5) | +0x8 = 0x3 | `display::prepare` |
| 3 | the LDB: `LVDS_PHY_CLOCK_CONTROL` 0x14 (channel 1's serializer and DI1's mapper gated, U4), the pixel mapper 0x00082221 (channel 0 to DI0, 24 bit, SPWG, DI0 HSYNC and VSYNC active low, `VSYNC_ADJ_EN`), LVDS PHY 0 "disabled" (0x7) for 100 ms, then 0x1075 (`fsl_ldb.c`'s final word); PHY 1 not touched | 0x14, 0x00082221, 0x1075, 0 | `ldb::up` with `ldb::Form::Linux` |
| 5'' | FrameGen0 enabled, `PrimSyncStat` waited for (100 ms) | FGENABLE 1, FGCHSTAT 0x100 | `display::start` |
| 6 | the backlight: TPM5's clock (154) enabled and read over SCMI; TPM5 channel 0 edge-aligned **low-true** (CnSC 0x24), 150 Hz, 119/255 (Linux: period 6,666,667 ns, duty 3,111,111 ns, polarity inverse, brightness 4 of 7); then GPIO5_IO04 high (RGPIO PSOR, then PDDR); the pads GPIO_IO06 (TPM5_CH0) and XSPI1_DATA4 (GPIO5_IO04) from the board devicetree | Linux's pwm | `board::verdin_imx95_lvds::backlight_on`, `ip::tpm_pwm` (`Pwm::low_true`) |

Down: the enable low, the PWM stopped, TPM5's clock off. Then FrameGen0 is
stopped as in Linux's `dpu95_crtc_disable` with the one write the board
needs (Status, "The Force_Disable stop"): SeqComplete0 enabled in DISPIRQ0,
`FGSTCTRL.Force_Disable` set and `FGENABLE` = 0 (`dpu::stop`, no `FGSLR`
token; ExtDst0 is the display master, which `dpu::configure` set), then up
to 1 s for `FGENSTS` 0 or a frame counter that stands over a 50 ms window
after the first (`dpu::wait_halted`; its frame ends only on the LDB's
clock). SeqComplete0 is reported, not waited for. After that the LDB's
PHYs and mapper go off and every gate is set (0x1E), then the pixel link
goes off, then LDBPLL and LDBPLL_VCO, then DISPLAY. If FrameGen0 does not
stop, no LDB register is written, the power stays on, and the down returns
`FgRunning` (-116). The board has not yet confirmed that the down completes
(U28; session 7). The host tests pin the order, the two writes, the
judgement, no LDB write before it, the up/down/up restart, and the
not-stopped path (`board::verdin_imx95_lvds_tests`,
`soc::imx95::display_tests`).

**Where the sources disagree and what the code does** (the rule: the dump
settles a value when it is a fact of this board's wiring or of what Linux
runs that our path is meant to equal; where two values may both work and
the dump shows only one, hal_nxp's is the default and the other is a named,
tested option):

| What | hal_nxp | the dump (Linux) | Code | Settled by |
|---|---|---|---|---|
| LDB channel 1, PHY 1, sync polarities, `VSYNC_ADJ_EN`, clock gates | `LDB_Init` routes channel 1 to DI0 too (mapper 0x2A5), enables PHY 1 (0x1075), sets only DI0's VSYNC polarity, never writes the gates | channel 0 only, PHY 1 off, both polarities, `VSYNC_ADJ_EN`, ch1/DI1 gated | **the dump's** (`ldb::Form::Linux`, the default); `ldb::Form::HalInit` is `LDB_Init` from reset, tested | the dump (one panel on channel 0 is this board's wiring) |
| FrameGen0 primary kick | (vtotal, htotal) = (823, 1440) | (800, 1281) | **hal's** (`dpu::Form::Hal`); `dpu::Form::Linux` reproduces the dump | U22 |
| FrameGen0 secondary kick | enabled at the primary's point | disabled (0x00F00140, not written) | hal's; Linux's in `Form::Linux` | U22 |
| panic mode and colour | white with test pattern (6), white | constant colour (1), green 0x000FFC00 | hal's; Linux's in `Form::Linux` (only seen in a FIFO panic) | U22 |
| FetchLayer0 `BURSTBUFFERMANAGEMENT` | the whole word 0x1010 (`SetMaxBurstLength`, `CombinerTimeout` 0) | 0x1FE7F010 (63 and 255; the unused FetchYUV0 reads the same, likely the reset value) | hal's; 0x1FE7F010 in `Form::Linux` | U22 (the probe `imx95_lvds_ids` reads the reset value) |
| FetchLayer0 `LAYERPROPERTY0.AlphaConstEnable0` | not written | set (0x80000200) | hal's; set in `Form::Linux` | U22 |
| pixel link 0 under LVDS | (no LVDS pixel-link code) | valid and enabled (0x3) | **the dump's** (on); `Route::Lvds { pixel_link: false }` tested | U5 |
| display CSR +0x14..+0x1C | +0x14 is reserved in the header; AXCACHE and QOS are not written by `fsl_dpu.c` | 0x1A150A00, 0x00330303, 0x33 | not written | U27 |

Every word of the dump the path writes equals the dump with `Form::Linux`
on both (the buffer's address aside), and with the defaults the words that
differ are exactly the rows above (host test
`with_the_defaults_the_words_that_differ_are_the_named_options_and_the_allow_list_covers_them`;
the allow list `driver/docs/imx95-display-allow.txt` names their bits).
The dumped words the path does not write at all are listed in the test
`the_dumped_words_the_path_does_not_write_are_these` (reset values or
Linux's own: the display CSR's +0xC..+0x20, FetchYUV0, the FrameGen0 skew
regulation and interrupt words, Signature0, the status words).

Not needed for X12: the DSI host and combo PHY, the CAMERA domain, any I2C.
Not needed for a first picture: the irqsteer (poll `FGCHSTAT`), the signature
unit (the proof reads it, U7).

Size, as built: `soc::imx95::ldb` 170 lines; the LVDS route in `display`,
`display_power` and `dpu` about 150; `board::verdin_imx95_lvds` 220;
`ffi::imx95_lvds` 400 with its tests; `verdin_imx95_lvds.c` 140; host tests
about 750 lines. hal_nxp's `fsl_dpu.c`/`fsl_ldb.c` are not vendored: the
Rust subset follows them (`docs/source-form.md` allows either).

The same vendoring choice applies to hal_nxp's `fsl_mipi_dsi.c` (1,317
lines) on the DSI path; there the Rust host already exists, so only the
D-PHY part would be new either way.

Risks (both variants unless marked):

| Risk | Note |
|---|---|
| The System Manager refuses a request | Toradex's configuration gives AP-NS everything the path needs (section 1); a request on DISPAPB/AXI/OCRAM returns `DENIED` by design, so the code must not send one. A board with another System Manager build is checked by Z0 |
| LVDS only: LDB PLL rate: the VCO must be 6 x 7 x the pixel clock; the PLL may not reach a mode's exact rate | the Toradex panel's rate is the overlay's; other panels are later |
| DSI: the link has no margin. 420 Mbit/s is exactly 70 MHz x 24 / 4; the i.MX8MP's Samsung DSIM broke the same panel's picture with no margin (issue #8) | the DW host in burst mode sends each line's 3840 bytes inside a 4212-byte line time (1053 byte clocks), so 372 byte times a line are left for the packet overhead and the LP-HS turnarounds (49 + 23 byte clocks); Toradex's BSP runs exactly this. If the picture breaks: raise the lane rate to a point the PLL makes exactly (e.g. Fout 216 MHz, M 72, N 4: 432 Mbit/s, 2.9 % margin); the line time follows from the rate, and the bridge's divider stays 3 (LVDS 72 MHz over a 70 MHz pixel clock, as the i.MX8MP runs 71.1 over 69.3); U17 |
| DSI: NXP's two sources disagree on four D-PHY values (hsfreqrange, `vco_cntrl`, `sr_osc_freq_target`, the PLL power-on override) and on the lane enables and the CSI-side termination bypass | start from Linux's values (the ones Toradex's BSP runs on this display) and keep hal's as the fallback; the M4 reads decide what can be read (U13, U16), a cold run the rest (U14, U15) |
| DSI: the bridge's EN sits behind the module's I/O expander on another I2C bus | two I2C buses and an expander before the first DSI byte; a wrong expander write can touch the module's other lines (the line names, among them USB recovery and the TPM on lines 10-13, `ml:imx95-verdin.dtsi:416-432`): write only line 3's bits, read-modify-write |
| A full mode change wedges the ExtDst shadow load unless the FrameGen is disabled and re-enabled (the upstream port's open defect) | set the mode once, at start; flips change only the fetch address |
| Reading DPU registers with DISPLAY off | U6; the probe reads the domain state first |

### (c) No display at first

The GPU work does not wait for a display. As on the NanoPC-T6 before its
display existed, `gl_test`, dEQP and glmark2 render into off-screen targets
and check by reading back (`driver/docs/nanopc-t6-mali.md`: pixel read-back
on every case). What it gives for sign-off: every GL result and every number
except "a picture on the panel". What it does not: the console screen, the
scan-out view, and the display item of the product form. Size: nothing new
for the display. It is not a route to a picture; it is what runs while the
display is open.

### Proof without a camera

From the BSD header, all readable by the image: `FGENABLE` and `FGENSTS`
(the FrameGen runs), `FGCHSTAT.PrimSyncStat` (the primary channel is in
sync), `FGTIMESTAMP` read twice (frames advance), FetchLayer0's address,
stride and size read back equal to our buffer, the control words equal to
the golden dump. On the LVDS path also: the LVDS CSR's four words read
back after the start (`Up::ldb`, the dump's 0x14, 0x00082221, 0x1075, 0). On
the DSI path also: `COMBO_PHY_TEST_MODE_STATUS.phy_lock`
and the DW host's `PHY_STATUS` (lock, lanes in stop state or HS), its
`INT_ST0/1` and `VID_PKT_STATUS` (no FIFO errors), and the bridge's
`PLL_EN_STAT` and `IRQ_STAT` (0xE5: no SoT, ECC, CRC or sync error once
cleared), as the i.MX8MP's health word reads them. The bridge can also draw
its own test pattern (`CHA_TEST_PATTERN`, 0x3C bit 4, with the vertical
fields that only the pattern uses), which separates "bridge and panel work"
from "the DSI stream is right" when a person looks at the panel. Beyond what
the other boards had: **Signature0**
gives per-window CRCs of what the display engine actually sends; a CRC that
is stable while the buffer is unchanged, changes when one pixel changes, and
equals the CRC measured under Linux for the same pattern proves the content
without a camera (U7). A person at the panel confirms; the farm has no
capture device for this panel.

## 5. Recommendation

1. **(c) from day one**: the GPU bring-up and its sign-off do not depend on
   the display. Done on the board on 2026-11-25: `gl_test` 50 of 50 on
   read-back, display off (`docs/standalone-boot.md`).
2. **The day-one reads (section 6)**: done on 2026-11-25; Linux drives the
   X12 LVDS panel, the golden dump is recorded, and (a) cannot run on this
   image (no kexec).
3. **(b') cold on X12**, implemented and host-tested against the dump: the
   next board session runs the probe `imx95_lvds_ids` (the X12 path's
   identity before the cold run, U22 and U26-U27), then `examples/triangle`
   with the board layer's default output, X12. The product form is signed off
   with U-Boot starting the image (the `go` route works on this board,
   `docs/standalone-boot.md`).
4. **(b) on X4** stays in the tree, selectable, for a DSI display.

Why LVDS on X12: it is the owner's display (2026-11-24) and the shortest
path: one power domain, the LDB PLL, the LDB and one PHY, no bridge, no
I2C. Why cold rather than a U-Boot that lights the panel: Toradex's U-Boot
does not (its `dm tree` shows no video device, 2026-11-25), and carrying our
own U-Boot build for it is the cost the T6 note refused. Toradex's System
Manager configuration (section 1) leaves the order as it was: our agent
holds DISPLAY, the LDB PLL, the LVDS block, TPM5 (as a resource) and GPIO5
and their pins, and nothing between U-Boot and our image (`go`) turns the
display off; at `go` from U-Boot the DISPLAY domain is off (our probe
`imx95_scmi`, 2026-11-25), so the cold path starts from reset values.

What would change it:

- **A DSI display on X4 instead**: (b), already built
  (`CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X4_DSI`).
- **Toradex's 7" DSI display instead of the 10.1"**: the X4 path with its
  mode (1024 x 600 at 60 MHz, 2 lanes, `tdx:...7inch-dsi.dtso:39-53,100`):
  720 Mbit/s a lane, a new PLL point and timing row.
- **An HDMI monitor is required**: the Mallow cannot give it with this
  module. It needs a DSI-to-HDMI device on X4 that the Mallow's FFC takes
  (Toradex's own adapter has the LSS-130 connector of the Development Board
  and Dahlia), or another carrier; then new bridge code (LT8912B or the
  device's own).
- **The board runs mainline Linux or no Linux**: no adopt; (b) without a
  golden dump, from the header and the permissive drivers alone, with the
  signature unit and the FrameGen status as the proof.
- **The board's System Manager is not Toradex's `main` configuration**
  (another build, or a configuration that gives the display to the M7):
  Z0 shows it; then the permissions are a firmware question for the owner.
  As read (section 1), they change nothing in this order.

## 6. Board checks for day one (reads only)

Under the board's Linux, over ssh, nothing written:

| Check | What is read | What it gives |
|---|---|---|
| M1 | `/proc/device-tree/model` and `compatible`; `uname -r`; `/etc/os-release`; the applied overlays (Toradex's `overlays.txt`) | the carrier; whether the kernel is Toradex's BSP (has the DPU driver) or mainline (has no display) |
| M2 | `/sys/class/drm/*/status` and `modes` (expected 1280x800): which connector, LVDS or DSI; `dmesg` lines of the DPU, the LDB, `imx95-mipi-dsi`, `sn65dsi83`, `panel`; the backlight (`/sys/class/backlight`, `/sys/kernel/debug/pwm`); `i2cdetect -r -y` on the `I2C_2_DSI` bus (LPI2C3); the DSI bridge's registers (reads only) | **which display Linux drives**, the backlight as it runs, the DSI bridge (U20) |
| M3 | `dmesg` SCMI and System Manager lines; `/sys/kernel/debug/clk/clk_summary` rows of the display's clocks (the LDB PLL, its dividers and gates, DISP1PIX, the video PLL, the bus clocks, the MIPI PHY clocks, TPM5/6); `pm_genpd_summary` for display and camera; `/proc/config.gz` for `KEXEC`, `CRASH_DUMP`, `STRICT_DEVMEM`; `/proc/iomem` for a crash reservation | what the System Manager lets the AP set; whether (a) can run |
| M4 | behind the gates (a display connector live and DISPLAY on; the LVDS CSR behind an LVDS connector, the DSI side behind a DSI connector and CAMERA): one 32-bit read each of the `#@read` blocks of the allow list (the LVDS CSR, the DPU's units, the display CSR, the interleaver, the DSI side), never a `#@noread` word | the golden dump, with an allow list as the T6's and X2's (`driver/docs/nanopc-t6-display-allow.txt`) |

M1 to M4 are one script, `tools/probes/verdin_imx95/linux_day_one/day_one.sh`
(its README; M4's read list and gates are the `#@read` lines of
`driver/docs/imx95-display-allow.txt`). Three defects of it showed on the
board on 2026-11-25 and are fixed: the wrapper sent the whole script as one
ssh argument, which the board's Dropbear (v2022.83) answered with a
connection reset (it now copies the script and the list to a fresh
directory under the board's `/tmp`, a tmpfs, runs them there and removes
them); the reader was `python3`, whose `mmap` module the board's image
lacks, and the image has no busybox `devmem` but `/usr/bin/devmem2` (the
reader is now chosen by reading the first gated word with each of python3,
devmem2 and devmem, and devmem2 is one of them); and M4's gate asked for a
DSI connector, which the LVDS panel never gives, while seven words of the
old list faulted on read (the gates now know LVDS, and those words are
`#@noread`).

Under U-Boot, at its prompt: `dm tree` (no `video` device), `bdinfo` (DRAM
banks, where a buffer may live). No register reads: U-Boot has not powered
the display domain.

### What the board showed (2026-11-25, under its own Linux, read only)

Read by the owner's session with the board's tools (not yet with the fixed
`day_one.sh`), the panel showing Toradex's Qt demo. **Nothing of ours ran
the display.**

| Check | Result |
|---|---|
| M1 | "Toradex Verdin iMX95 WB", 8 GB (MemTotal 7,884,200 kB), six cores; the device tree says "on Verdin Development Board" (`fdt_board=dev`, the default; the carrier is a Mallow); Toradex Reference Multimedia Image "TDX Wayland with XWayland 7.8.0+build.17 (scarthgap)", kernel 6.6.157-7.8.0, U-Boot 2024.04-7.8.0+git.b7c747d8c084, `bootcmd=bootflow scan -b`; overlays `verdin-imx95_panel-cap-touch-10inch-lvds_overlay.dtbo verdin-imx95_spidev_overlay.dtbo`; console `ttyLP2,115200` (Verdin UART_3); root `/dev/mmcblk0p2` |
| M2 | `card0-LVDS-1` connected, enabled, 1280x800: **Linux drives the X12 LVDS panel**; nothing answers on `I2C_2_DSI` (no bridge, as expected); the backlight `platform/42500000.pwm` channel 0 "backlight-lvds-native", period 6,666,667 ns, duty 3,111,111 ns, polarity inverse, brightness 4 of 7 |
| M3 | "SCMI Protocol v2.1 'NXP:IMX' Firmware version 0x23e", "NXP SM MISC Version 1.1", "NXP SM BBM Version 1.0"; clocks `ldbpll_vco` 2,986,200,000, `ldbpll` 497,700,000, `ldb_phy_div` 497,700,000, `lvds_ch0_gate` on, `lvds_ch1_gate` off, `ldb_pll_div7` 71,100,000, `lvds_di0_gate` on, `lvds_di1_gate` off, `disp1pix` 24,000,000 with no user, `dispapb` 133,333,333, `dispocram` 400,000,000, `dispaxi` 800,000,000; domains display and camera on; `CONFIG_KEXEC` not set, `CONFIG_CRASH_DUMP` not set, `CONFIG_STRICT_DEVMEM=y`, `CONFIG_IO_STRICT_DEVMEM` not set, `CONFIG_DRM_IMX95_DPU=m`: **(a) cannot run** |
| M4 | the dump, `driver/docs/imx95-display-dump-linux.txt` (one `devmem2` read each); seven words faulted (below) |

The GPU under the same Linux: Arm's `mali_kbase` r50p0 (no panthor), "GPU
identified as 0x4 arch 10.12.7 r0p0 status 0", at 0x4d900000, interrupts
GICv3 320 (gpu), 321 (job), 322 (mmu), OPPs 500/800/1000 MHz, running at
500 MHz (`docs/notes/pre-study-imx95.md`).

**The dump, decoded** against hal_nxp's BSD headers (`PERI_LDB.h`,
`PERI_DISPLAY_BLK_CTRL_DISPLAYMIX.h`, `PERI_DISPLAY_INTERLEAVER.h`,
`PERI_DISPLAY_SEERIS.h`, hal 1e91007b):

| Word | Value | Decode | Our path |
|---|---|---|---|
| LVDS CSR +0x0 `LVDS_PHY_CLOCK_CONTROL` | 0x14 | `LVDS_PHY_DIV` 0 (PHY clock = PLL clock); `Serializer_Ch0_clock_Ctrl` 0, `Ch1` 1, `PixelMapper_Di0_clock_Ctrl` 0, `Di1` 1: "1: not clocked" in the header. With Linux's clk_summary (ch0 and DI0 gates on, ch1 and DI1 off) this answers U4: four set-to-gate clock gates in bits 1-4 | writes 0x14 |
| +0x4 `PIXEL_MAPPER_CONTROL` | 0x00082221 | `CH0_MODE` 1 (enabled, to DI0), `CH1_MODE` 0, no split, `CH0_DATA_WIDTH` 1 (24 bit), `CH0_BIT_MAPPING` 0 (SPWG), `DI0_VSYNC_POLARITY` 1 and `DI0_HSYNC_POLARITY` 1 (active low), `VSYNC_ADJ_EN` 1; async FIFO off, external bandgap resistor | writes it (`ldb::Form::Linux`) |
| +0x8 `LVDS0_CONTROL` | 0x1075 | `CH0_EN`, `LVDS_EN` 0 (= enabled: the header's "0: Enable"), `BG_EN`, `PRE_EMPH_EN`, `PRE_EMPH_ADJ` 3, `CM_ADJ` 0, `CC_ADJ` 2: `fsl_ldb.c`'s final word exactly | writes it after the 100 ms park |
| +0xC `LVDS1_CONTROL` | 0 | PHY 1 off | not touched |
| display CSR +0x0 | 0x2 | `DSIP_CLK0_SEL` 2: LVDS PLL Div/7; engine 1 select 0 | writes 2 |
| +0x4 | 0 | interleaver bypass | writes 0 |
| +0x8 `PIXEL_LINK_CTRL` | 0x3 | `PL0_enable`, `PL0_valid`: Linux has pixel link 0 on under LVDS (U5) | writes 0x2 then 0x3 (option off) |
| +0xC, +0x10 | 0, 0 | reserved in the header | not written |
| +0x14 | 0x1A150A00 | **reserved in the header** (`RESERVED_0` covers +0xC..+0x17): not decoded | not written (U27) |
| +0x18 `AXCACHE_CONTROL` | 0x00330303 | ArCache 3, AwCache 3, CmdSeq ArCache 3, AwCache 3 | not written (U27) |
| +0x1C `QOS_SETTING` | 0x33 | Display ArQoS 3, panic QoS 3 | not written (U27) |
| +0x20 `DISPLAYENGINE_PLANE_ASSOCIATION` | 0 | every fetch unit on engine 0 | not written |
| interleaver CTRL (ch 0) | 0x600 | HSYNC, VSYNC active low; DE high; RGB | writes 0x600 |
| interleaver +0x20 SWRST, +0x50 ICTRL | 0, 0 | | pulses SWRST; ICTRL not written |
| DPU `COMCTRL_IPIDENTIFIER` | 0x21260400 | the IP's identity (family 2, configuration 1, application 2, feature set 6, evolution 0, maturity 4) | read in the proof |
| FetchLayer0 +0x8..+0x10 | 0x1, 0xFF, 0x1FE7F010 | ShdEn; the sublayers' sticky shadow-load requests; burst word: 16 buffers, burst 16, `SetMaxBurstLength` 63, `CombinerTimeout` 255 | 0x1, 0xFF, **0x1010** (hal; U22) |
| FetchLayer0 +0x18..+0x48 | 0xA2700000, 0, 0, 0, 0x002013FF, 0x031F04FF, 0x08080800, 0x10080000, 0, 0, 0, 0xFF, 0x80000200 | Linux's buffer (below 4 GiB, U12), no auto-update address, 32 bpp, stride 5120, 1280x800, R8 G8 B8 A0 at 16/8/0, offset 0, no clip window, constant alpha 0xFF, `SourceBufferEnable0` and `AlphaConstEnable0` | the same but `AlphaConstEnable0` (hal; U22) |
| FetchYUV0 | 0x1, 0x1FE7F010, ..., 0x002004FF, 0x3FFF3FFF, 0x08080808, 0x18100800 | unused by Linux: its reset or idle state (the same burst word as FetchLayer0's) | not touched |
| ExtDst0 +0x8, +0xC, +0x14 | 0x101, 0, 0 | ShdEn, `KICK_MODE` external | writes 0x101 |
| FrameGen0 +0x8..+0x18 | 0x1, 0x059F0500, 0x80630027, 0x03360320, 0x800F0008 | ShdEn; htotal 1440, hactive 1280; HsEn, hsync + hback 100, hsync 40; vtotal 823, vactive 800; VsEn, vsync + vback 16, vsync 9: the panel at 71.1 MHz, 59.99 Hz (U24) | the same words |
| FrameGen0 +0x1C..+0x28 (INT0-3) | 0 | no interrupt points | not written |
| FrameGen0 +0x2C `PKICKCONFIG` | 0x83200501 | enabled at row 800, column 1281 | **0x833705A0** (hal: row 823, column 1440; U22) |
| FrameGen0 +0x30 `SKICKCONFIG` | 0x00F00140 | disabled (row 240, column 320 left in it) | **0x833705A0** (hal; U22) |
| FrameGen0 +0x34..+0x74 | 0x112, then the skew regulation words (`FGSRCR1` 0: off) and `FGKSDR` 0x00020002 | not used by this path | not written |
| FrameGen0 +0x78..+0x80 | 0x00010001, 0x00010001, 0x2 | areas at (1, 1); primary input only | the same |
| FrameGen0 +0x84, +0x88 | 0x1, 0x000FFC00 | panic: constant colour, green | **0x6, 0x7FFFFFFF** (hal; U22) |
| FrameGen0 +0x8C, +0x94, +0x98, +0x9C | 0x1, 0x1, (time stamp), 0x100 | enabled, running, `PrimSyncStat` | what `start` waits for |
| Signature0 | 0 and the reset thresholds; CRCs 0xFFFFFFFF | Linux does not run it (U7 needs our image) | the proof starts window 0 |

**The words that faulted** (one read killed the reader; the board went on
running): FetchLayer0 +0x14 and +0x4C, FetchYUV0 +0x24 (reserved words in
the header's typedef), ExtDst0 +0x10 `SOFTWAREKICK`, FrameGen0 +0x90
`FGSLR` and +0xA0 `FGCHSTATCLR`, Signature0 +0x20 `SOFTWAREKICK`
(write-only, `__O`). A read of a write-only or reserved DPU word is a bus
fault on this SoC: the read list leaves them out (`#@noread`), the display
model refuses them, and no code of ours reads them (the probes and the
proof read only `__IO`/`__I` words).

**Where the dump disagrees with what the note or the shared code assumed**,
and what was done:

- The note (U4) said hal_nxp's `PERI_LDB.h` names only the PHY divider bit
  of the LVDS CSR's first word. At hal 1e91007b the header names all five
  bits (the divider and the four gates, "1: not clocked"); the dump and
  Linux's clk_summary agree with it. Corrected (U4); the path writes the
  dump's 0x14.
- The note's step 3 and `fsl_ldb.c` would enable channel 1 and PHY 1 too;
  the board runs channel 0 and PHY 0 only. The path follows the dump;
  `fsl_ldb.c`'s form is `ldb::Form::HalInit`.
- The shared DPU code (`fsl_dpu.c`'s values, run on the X4 path) differs
  from Linux's in five words (the table above). Kept as the default, named
  `dpu::Form::Linux` for the alternative; U22.
- The shared display model knew only engine clock select 0 (DISP1PIX); it
  now runs FrameGen0 from select 2 with LDBPLL on, and refuses the seven
  faulting words.
- The DSI path's `timing` moves the vertical sync one line (Linux's DSI
  quirk); on LVDS the dump holds the panel's timing unchanged, so the LVDS
  route does not.
- The backlight: the note said "TPM5 `PWM_2`"; the pad tables give channel
  0 (GPIO_IO06's mux 1 is `TPM5_CH0`) and Linux runs channel 0 with inverse
  polarity: `ip::tpm_pwm` gained low-true pulses (`Pwm::low_true`).
- The display CSR's +0x14 word (0x1A150A00) sits in a reserved range of the
  header and is not decoded; AXCACHE and QOS hold non-zero values our path
  does not write. Whether Linux wrote them or they are reset values is U27.

Under Zephyr (the first probe image, later):

| Check | What the image does | Answers |
|---|---|---|
| Z0 | SCMI base discovery (agent id, expected 2 "AP-NS"; protocols); power state of domains 13 and 3; the perf DISP and CAM levels (expected 3, ODV); rate and state of clocks 75, 76, 78, 80, 18, 19, 62, 66, 67, 68; `CLOCK_GET_PERMISSIONS` on 18, 19, 66-68, 80 (expected all) and 75 (expected none) | does our image reach the System Manager, and is the display domain on? |
| Z1 | only if Z0 says DISPLAY is on: FrameGen0/1 enable and status, the fetch unit's address, stride and size | after a crash kexec: **a scanout to adopt?** |
| Z2 | the cold X12 path of section 4(b') (`examples/triangle` with the board layer's default output), with the read-backs of "Proof without a camera"; the X4 path of 4(b) for a DSI display | **our own picture** |

Z0 is the probe `tools/probes/verdin_imx95/imx95_scmi` (read only, all
three domains and the clocks the port uses; `check.sh` compares it with
Toradex's configuration): run on 2026-11-25, PASS, agent 2 "AP-NS",
implementation 0x23e, power domains 14 (GPU), 13 (DISPLAY) and 3 (CAMERA)
**off** at entry from U-Boot. Z1 is moot on this board (no kexec; DISPLAY
off after U-Boot). The X12 side's identity before Z2 (U22, U26, U27) is
`imx95_lvds_ids`: the LDB PLL's and TPM5's SCMI state and permissions, then
DISPLAY on and the LVDS CSR, the display CSR and the DPU words the options
concern, as reset leaves them. The DSI side's (U13, U16, U18, U19, U21) is
`imx95_dsi_ids`.

**The first board run's expected lines** (X12, `examples/triangle`; the
values the host tests give, the pixel clock as the SM makes it):

```
verdin_imx95: display: X12 LVDS, the Toradex 10.1" LVDS panel
verdin-imx95 LVDS: 1280x800 at 71100 kHz (LDB PLL / 7), LDB 0x00000014 0x00082221 0x00001075 0x00000000, backlight 119/255 low-true
verdin_imx95: display up: 1280x800 XRGB8888 at 0x... stride 5120, pixel clock 71100000 Hz (DISP level 3), FrameGen0 in sync after N us, LDB 0x00000014 0x00082221 0x00001075 0x00000000, backlight 119/255 (TPM5 at 24000000 Hz)
```

or `verdin_imx95: display stopped: rc -5, DPU side` (or `backlight side`)
after the line `verdin-imx95 X12: the up stopped: ...` that names the step;
then a person sees the triangle at the panel's top left on black, the
backlight lit. TPM5's rate is the mock's 24 MHz assumption (U26).

Which result picks which route:

| M2: the display driven by Linux | M3: kexec and crash reservation | Route |
|---|---|---|
| yes | yes | (a) by crash kexec for the dump and the reference, then cold |
| **yes (X12 LVDS, 2026-11-25)** | **no** | **the dump from M4, then (b') directly: this board** |
| no (mainline, or no overlay) | | cold from the sources alone, Linux's values first |

## 7. Unknowns

| # | Question | What answers it |
|---|---|---|
| U1 | Answered by the owner on 2026-11-24, replacing the statement of 2026-11-21 (the 10.1" DSI on X4): the **Toradex Capacitive Touch Display 10.1" LVDS on X12**, nothing on X4. M2 confirmed it on 2026-11-25 (`card0-LVDS-1` connected, enabled, 1280x800; the LVDS overlay applied; nothing on `I2C_2_DSI`) | answered |
| U2 | Answered from `tsm:` (section 1): AP-NS (agent 2) holds DISPLAY, CAMERA, perf DISP and CAM, DISP1PIX, the LDB and video PLLs and the MIPI PHY clocks with ALL, and owns the DPU, LVDS, DSI and the pins; DISPAPB/AXI/OCRAM are the System Manager's; only a reset of the AP machine clears the votes, so a `go` or a kexec keeps them. Still open: that the board runs this configuration | Z0 (agent id, permissions, domain state); the System Manager's build line in Linux's `dmesg` (M3) |
| U3 | Answered by M1 (2026-11-25): Toradex's BSP, Reference Multimedia Image 7.8.0, kernel 6.6.157-7.8.0 with the DPU driver as a module (`CONFIG_DRM_IMX95_DPU=m`) and the 10.1" LVDS overlay; the GPU under Arm's `mali_kbase` r50p0, not panthor | answered |
| U4 | Answered by M4 (2026-11-25): the LVDS CSR's +0x0 reads 0x14 under the running panel while Linux reports `lvds_ch0_gate` and `lvds_di0_gate` on, `lvds_ch1_gate` and `lvds_di1_gate` off: bits 1-4 are set-to-gate clock gates (serializer ch0, ch1, pixel mapper DI0, DI1), bit 0 the PHY divider, as Linux's clock driver has them. hal_nxp's `PERI_LDB.h` at 1e91007b names all five too (this note said it named only the divider: wrong). The path writes 0x14 | answered |
| U5 | Half answered by M4 (2026-11-25): Linux runs the LVDS panel with pixel link 0 valid and enabled (display CSR + 0x8 = 0x3), as Toradex's overlay asks; NXP's Liu Ying says the link is DSI only. Whether the LVDS picture needs it is not settled by a read: the path turns it on as Linux has it (`Route::Lvds { pixel_link: true }`) | a cold run with `pixel_link: false` (`board::verdin_imx95_lvds::Config::stream.route`) showing the same picture |
| U6 | What does a read of a DPU register do with the DISPLAY domain off: a bus error, a stall, zero? | do not try it; Z0 reads the domain first |
| U7 | Is Signature0's CRC usable as a proof: stable over frames, sensitive to one pixel, equal to the value under Linux for the same pattern? Its CRC polynomial is not stated in the header | a board run of the signature unit in Z2, and the same windows under Linux |
| U8 | Answered by M3 (2026-11-25): no. The board's image has `# CONFIG_KEXEC is not set` and `# CONFIG_CRASH_DUMP is not set` (and `CONFIG_STRICT_DEVMEM=y`, `CONFIG_IO_STRICT_DEVMEM` not set, which let `devmem2` read the display's registers): route (a) cannot run on this image | answered |
| U9 | If a video U-Boot were ever used: does `go` or `booti` leave the FrameGen running, or does pre-boot device removal run the driver's `remove`? | not on the recommended path; a U-Boot run only if (a) through U-Boot is ever wanted |
| U10 | Out of scope: the X12 panel's touch is on X13 and not part of the picture; under Linux nothing answers on `I2C_2_DSI` (M2, 2026-11-25), so the X4 display's bus is empty on this board. Which bus X13's touch uses (LPI2C4 by the Mallow's datasheet, LPI2C3 by Toradex's LVDS overlay) was not read | an `i2cdetect` of LPI2C3 and LPI2C4 under Linux, if touch is ever wanted |
| U11 | Does the IMX95RM, with an NXP account, have the DPU chapter, and is it needed now that hal_nxp's header exists? | someone with an account reads its table of contents; until then the header is the documentation |
| U12 | hal_nxp's `DPU_SetFetchUnitSrcBufferAddr` takes a 32-bit address (`fsl_dpu.c:2518`); the hardware has an MSB register. Is the A55's frame buffer below 4 GiB on this board? | the image's memory map (DRAM starts at 0x80000000; its first 16 MiB are reserved for the M7, `ml:imx95-verdin.dtsi:162-165`); `bdinfo` |
| U13 | `Phy_hsfreqrange` for 420 Mbit/s: 0x16 (Linux and U-Boot, `glue:262-263`) or 0x05 (hal and Zephyr, `fsl_mipi_dsi.c:1078`)? The two tables put the 420 Mbit/s point on opposite sides of a range edge | M4: `COMBO_PHY_FREQ_CONTROL` (0x4AD20104) under Linux, a plain CSR read |
| U14 | `vco_cntrl` 0x1F (Linux) or 0x19 (hal): the 210 MHz point lies in both bands of the databook table both copy | not a plain read (PLL_30 is behind the test interface, whose read needs TESTCLK/TESTEN writes): a cold run with each, PHY lock and the bridge's error status as the check |
| U15 | `sr_osc_freq_target` 0x7D0 (Linux, any rate) or 0x384 (hal, at this rate), and PLL_17 with or without the power-on override bits (Linux 0xCD, hal 0x0D) | as U14 |
| U16 | `COMBO_PHY_MODE_CONTROL` with the four lane enables (0xF3, Linux) or without (0x03, Zephyr), `COMBO_PHY_TEST_MODE_CONTROL.turndisable_0`, and the CSI-1 clock-lane termination bypass (Linux only): which are needed for TX? | M4 reads 0x4AD20100 and 0x4AD20108 under Linux; the CSI-1 test register is behind its test interface (as U14) |
| U17 | Does the zero-margin link (420 Mbit/s for 70 MHz x 24 / 4) give a stable picture through the DW host, where the i.MX8MP's DSIM needed 2.6 %? | M2 (Linux's picture is stable, a person looks); Z2's error counters over a minute |
| U18 | The i.MX 95 DW host's `VERSION` (`ip::dw_mipi_dsi::probe` accepts 1.30, 1.31, 1.41); hal writes `PHY_TMR_RD_CFG`, so 1.31 or later | M4 read of 0x4ACF0000 |
| U19 | Answered by the build at the workspace pin (zephyr af17c0c8aa2a): the A55's `nxp_mimx95_a55.dtsi` has LPI2C1-8 (`nxp,lpi2c`, clocks from the SCMI clock protocol) and the SCMI pin control (`nxp,imx95-pinctrl`), and `i2c_mcux_lpi2c.c`, `gpio_pca_series.c` (`nxp,pcal6416`, whose part table is the expander's register map) and `pinctrl_imx_scmi.c` build into the Verdin's image. Two gaps, handled in the board glue: the dtsi has no TPM node (the backlight is `ip::tpm_pwm`, only its pad is Zephyr's), and the LPI2C driver neither enables its SCMI clock nor waits for one, so the buses and the expander are `zephyr,deferred-init` and the first show turns LPI2C2/3 on over SCMI before it initialises them. Still open: that the SM leaves those clocks to AP-NS as read (`tsm:`), and the expander's answer on the board | Z2 (the first show's lines) |
| U20 | Bridge `LVDS_FMT` (0x18): 0x18 (our plan; the i.MX8MP's Linux dump of the same panel) or 0x78 (NXP's driver from the panel's active-low syncs)? An LVDS panel with DE likely ignores it | M2 `i2cdump` of 0x2C |
| U21 | The display's power-up after `GPIO_10_DSI` rises: how long until the bridge answers on I2C (the AM62P's adapter needed about 50 ms, `ip::sn65dsi8x` retries for a second) | Z2's ID retry count |
| U22 | Half answered on the board (2026-11-27, 70a3f06f): with `Form::Hal` FrameGen0 is in sync after 49,800 us and the panel shows the picture, so hal's words are enough for the bring-up. Still open: which of the DPU words `fsl_dpu.c` and Linux disagree on matter: the primary kick point, the secondary kick, the panic mode and colour, FetchLayer0's burst word (`SetMaxBurstLength`, `CombinerTimeout`), `AlphaConstEnable0` (section 4(b')'s table). The path writes hal's (`dpu::Form::Hal`, also the X4 path's); `dpu::Form::Linux` writes the dump's | the probe `imx95_lvds_ids` reads the reset values (is 0x1FE7F010 FetchLayer0's reset burst word?); the first cold run with `Form::Hal` (`FGCHSTAT`, the picture), and with `Form::Linux` if it fails |
| U23 | X12: Linux's Dither0 `POLARITYCTRL0` (0x4B711008) under the LVDS panel was not read. The path writes 0x4 (DE high, syncs low), consistent with the interleaver's 0x600 and the LDB's active-low DI0 syncs | the next `day_one.sh` run (the word is in the read list now); the probe `imx95_lvds_ids` reads its reset value |
| U24 | X12: the panel's timing is FrameGen0's (H 60/40/60, V 7/9/7 around 1280x800); the totals and the sync-plus-back-porch sums are fixed by the words, the split into front porch, sync and back porch is the reading of the `Hsync`/`Vsync` fields (`fsl_dpu.c`'s: value = width - 1). Toradex's overlay's `panel-timing` (`tdx:...10inch-lvds.dtso:34-62`) was not re-read for this change (no network access) | read the overlay's panel-timing node, or `/sys/kernel/debug/dri/*/state` under Linux |
| U25 | X12: the backlight pads' settings (GPIO_IO06, XSPI1_DATA4): the board devicetree uses TPM6's (FSEL "slightly fast", DSE x4); Linux's pinctrl words for them were not read | `/proc/device-tree` under Linux (the overlay's pinctrl group), or `ml:imx95-verdin.dtsi` |
| U26 | Half answered on the board (2026-11-27, 70a3f06f): the up line reads `TPM5 at 24000000 Hz` and the camera sees the panel lit, so the clock is AP-NS's to enable and the enable on GPIO5_IO04 rises. Still open, as read: TPM5's SCMI clock (154): AP-NS's permission (Toradex's configuration gives AP-NS the LPTPM5 resource; the clock line was not found in `config_scmi.h` as read) and its rate (24 MHz assumed, as TPM6's); whether GPIO5's registers answer without a clock of ours (Linux drives the enable; our image does not turn any GPIO clock on) | `imx95_lvds_ids` (clock 154's state, rate, permissions); the first cold run (the backlight lights, the enable rises) |
| U27 | X12: the display CSR's +0x14 (0x1A150A00, a reserved word in the header), `AXCACHE_CONTROL` 0x00330303 and `QOS_SETTING` 0x33 under Linux: written by Linux or reset values? The path writes none of them | `imx95_lvds_ids` reads them after DISPLAY comes on, before any write |
| U28 | X12: why FrameGen0 does not stop. After `FGENABLE` = 0, `FGENSTS` still reads 1 (`FGCHSTAT` 0x101) when the two-frame wait (about 33 ms) runs out, with the LDB clocks still on (7790a11e's order, on the board 2026-11-27 at 70a3f06f: `display down: -5`, records `20261127-1520-triangle-70a3f06f` and `20261127-1523-gl_test-panel-70a3f06f`). `dpu::stop` wrote `FGENABLE` alone while `FGSTCTRL.SHDEN` is set, so the write may wait in the shadow. Linux writes no token there (`dc_crtc_atomic_disable` in `drivers/gpu/drm/imx/dc/dc-crtc.c` and NXP's `dpu95_crtc_disable`: `FGENABLE` 0, then up to 1 s for the sequence-complete interrupt); the token is ours. `dpu::stop` writes `FGSLR.SHDTOKGEN` after `FGENABLE` = 0 (e10f44b8): the board still read `fgensts 1` with it. The stop now waits up to 1 s as Linux does and reports `FGTIMESTAMP`'s frame index at the start and the end of the wait and the time waited. At 3dbc4ac9 the sequence-complete wait in the common-control word timed out first (`SeqTimeout`, record `20261128-0030-triangle-3dbc4ac9`) and the counter was never logged; since 152eebf4c that wait is on `DISPIRQ0_INTERRUPTSTATUS0` bit 20 as in Linux, and both failure paths print the frame counter, its verdict, `FGTIMESTAMP` and the raw `DISPIRQ0` status (`log_stop_wait`). On the board at de7ba37b (2026-11-30, records `20261130-1920-triangle-de7ba37b`, `20261130-1935-gl_test-panel-de7ba37b`): **moving**. In 1 s the counter ran 60 frames (3620 -> 3680, `FGTIMESTAMP` 0x038900e5 -> 0x03980165), `FGENSTS` 0x1, `FGSTCTRL` 0x1 (SHDEN), DISPIRQ0 unlocked with bit 20 enabled, and its `INTERRUPTSTATUS0` read 0x000d8018, equal to the common-control word. The pixel clock lives; FrameGen0 does not take `FGENABLE` = 0. Session 4 also read `DPU+0x2020 EXTDST0_STATIC` 0: ExtDst0 was not the display master, which Linux and U-Boot set (`dpu95.h:44`, `imx95_dpu.c:791`). Since vi95-fgdisable-fix, `dpu::configure` writes it (0x8000, with +0x201C = 0) and `dpu::stop` drops the `FGSLR` token. The down also prints `DOMAINMASK MASKLOCKSTATUS` (+0x2004) and an `after the disable FGENABLE e FGENSTS s FGSTCTRL 0x...` line. On the board at f3c96af4 (session 5, 2026-12-01, records `20261201-0223-triangle-f3c96af4`, `20261201-0225-gl_test-panel-f3c96af4`): the master bit does not stop it. `EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000` both after the up's write and before the stop, `DOMAINMASK MASKLOCKSTATUS 0x0`, `after the disable FGENABLE 0 FGENSTS 0x1 FGSTCTRL 0x00000001`, and still **moving** (3621 -> 3681 in 1 s, then 3686 -> 3689 in 50 ms; gl_test 1809 -> 1869), no bit 20 (`INTERRUPTSTATUS0` 0x000d8018), `display down: -116` in both images. Since vi95-stop-ladder the down does not try one more variant. It tries them all in one image, in order, and stops at the first one whose frame counter stands over 50 ms: 0 `linux` (`FGENABLE` = 0, up to 200 ms for SeqComplete0), 1 `token` (`FGSLR` with the master bit), 2 `shden-off` (`FGSTCTRL.ShdEn` cleared, `FGENABLE` = 0 again), 3 `pipeline` (ExtDst0 sync trigger, DomainBlend0 token, `FGSLR`), 4 `seq-trigger` (ExtDst0 `trigger_sequence_complete`), 5 `force-disable` (`FGSTCTRL.Force_Disable`, bit 30, header only). Each step prints `X12: stop step <n> <name>: ...; A->B <frozen/moving>`, and a stop prints `X12: FrameGen0 stopped by step <n> <name>`. The FrameGen0 offsets and bits match the header, Linux and U-Boot (Status, "The stop ladder"). On the board at d6a14ec3 (session 6, 2026-12-01, records `20261201-0833-triangle-d6a14ec3`, `20261201-0835-gl_test-panel-d6a14ec3`): steps 0 to 4 (`linux`, `token`, `shden-off`, `pipeline`, `seq-trigger`) all **moving**, three frames a 50 ms window with `FGENSTS` 1; step 2 read `ST 0x0`, so `ShdEn` was cleared and the shadow is not the cause. Step 5 `force-disable` read `ST 0x40000000` (the write taken), `STS 0`, then `FGCHSTAT 0x0` and `FGENSTS 0x0`, with the counter one frame on (3650->3651; gl_test 1838->1839): FrameGen0 finished the frame in flight and stopped. The ladder needs zero frames for `frozen`, so it judged step 5 `moving`, wrote no LDB register, and the down returned -116 in both images (c3 still open). Since vi95-force-disable-fix the ladder is gone: `dpu::stop` sets `FGSTCTRL.Force_Disable` (read-modify-write, `ShdEn` kept) and writes `FGENABLE` = 0, the down waits up to 1 s for `FGENSTS` 0 or a counter that stands over a 50 ms window after the first (`dpu::wait_halted`), SeqComplete0 is reported and not waited for, and `dpu::configure` clears the bit again (host-tested up, down, up). The not-stopped path returns `FgRunning` (-116) with the same report (Status, "The Force_Disable stop") | answered by session 7 (2026-12-01, origin/main 19ad0c3c4, records `20261201-1844-triangle-19ad0c3c`, `20261201-1846-gl_test-panel-19ad0c3c`): FrameGen0 needs `FGSTCTRL.Force_Disable` with `FGENABLE` = 0. Both images printed `FGSTCTRL 0x40000001`, `SeqComplete0 seen`, `FrameGen0 stopped after 12100 us (122 polls): FGENSTS 0` (gl_test: `0 us (1 polls)`) and `display down: 0 after 0 flip(s)`, so the LDB PLL and DISPLAY were turned off (the 0 needs DISPLAY read back OFF) |
