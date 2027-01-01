<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: gl_test case 281 `loopstress` at bdca9940: no GPU hang in 4 boots

Plan #598 item x2-loop-stress, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC).

**Result: 0 hangs in 4 boots**, in 80000 frames of the loop arm and 80000 of
the control arm. The case did not reproduce the hang of glmark2's `[loop]`
scenes, so as it is it cannot replace the glmark2 list for testing a fix.

## The boots

| boot | loop arm | control arm |
|---|---|---|
| 1 | 20000 frames, 0 hangs, 83.028 s | 20000 frames, 0 hangs, 79.335 s |
| 2 | 20000 frames, 0 hangs, 83.030 s | 20000 frames, 0 hangs, 79.335 s |
| 3 | 20000 frames, 0 hangs, 83.037 s | 20000 frames, 0 hangs, 79.343 s |
| 4 | 20000 frames, 0 hangs, 83.037 s | 20000 frames, 0 hangs, 79.343 s |
| all | 80000 frames, 0 hangs, 332.1 s | 80000 frames, 0 hangs, 317.4 s |

Every arm's verdict line reads `VERDICT clean: 20000 frames, GPU resets 0, lost
work 0, 0 px differ from frame 1 (207168 px drawn)`. The runner's lines:

```
board.sh x2 ls-b1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0119ff01,00000010 back_after=191s (kexec-dev: a development run, never a row)
board.sh x2 ls-b2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0119ff01,00000010 back_after=192s (kexec-dev: a development run, never a row)
board.sh x2 ls-b3 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0119ff01,00000010 back_after=190s (kexec-dev: a development run, never a row)
board.sh x2 ls-b4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0119ff01,00000010 back_after=191s (kexec-dev: a development run, never a row)
```

There is no stall dump, so there are no counter lines, DMA_ADDRESS or busy units
of a hang to compare with the glmark2 hang's.

## Against the glmark2 list

The list is the two slices `2027-01-01-x2-glmark2-0f58fdfb-gpipectl` and
`-gpipecgoff`, the newest on this board: 5 boots.

| | glmark2 list, `[loop]` scenes | case 281, loop arm |
|---|---|---|
| frames | 119072 | 80000 |
| time in those frames | 2005 s | 332 s |
| hangs | 8 | 0 |
| frames per hang | 14884 | none seen |
| time per hang, in those frames | 251 s | none seen in 332 s |
| time per hang, whole boots with the return to Linux | 422 s (3372 s) | none seen in 764 s |
| a frame | 16.7 ms, paced by the display | 4.15 ms, back to back |

- **If the hang comes per frame**, 5.4 hangs were expected in 80000 frames. None
  comes by chance in 0.5 % of cases, or 1.3 % with the uncertainty of 8 hangs
  allowed for. Over all five X2 `loophang` and `gpipe` slices (12 hangs in
  226710 frames) it is 1.4 % and 2.3 %.
- **If it comes per second**, only 1.3 hangs were expected in 332 s, and none is
  no surprise (27 %). The i.MX 8M Nano speaks against this reading: its `[loop]`
  frames take 7.0 ms and it hung about as often per frame. That is another
  revision of the GPU at another clock.
- **The list has not run at this commit.** Commits to the Vivante
  driver, the back end and the compiler lie between 0f58fdfb and bdca9940. That one
  of them made the hang rarer is not excluded. Nor is it that the rate varies:
  5e231a6c had 0 hangs in 60100 frames.

What the case leaves out and the list has: the copy to the scanned-out buffer, the
window's rotating buffers, the wait for the panel between frames, and the changes
of scene. Which of them matters, if any, is not known. That the case's shaders
compile to glmark2's instruction words was compared for the Nano's profile only.

For a fix, the list stays the test. At one hang in 14884 frames, 45000 clean
`[loop]` frames come by chance in 5 % of cases and 95000 (four 20-block boots) in
0.2 %, 0.7 % with the rate's own uncertainty; at 5e231a6c 60100 clean frames came
without a fix. The same number of frames of this case would show nothing, as it
has not hung without a fix.

The control arm is clean too. With no hang in the loop arm this says nothing
about whether the loop is needed.

## The counters on a healthy GPU

Once a boot, over 30 submits of the loop arm. Boot 1:

```
I: counter check: no stall, 30 submits between the reads
I: counter: vertex shader instructions 0 then 0 after 125609 us: not counting
I: counter: rasterizer pixels 5802051 then 12011510 after 125609 us: rising
I: counter: pixel shader instructions 0 then 0 after 116937 us: not counting
I: counter: pixels drawn 2882 then 2882 after 116937 us: constant
I: counter: rasterizer quads 4043645 then 5922823 after 116937 us: rising
I: counter: rasterizer primitives 183996 then 240519 after 116126 us: rising
```

The other three boots give the same verdict words. So on this GPU the three rasterizer counters move
while it draws, and a `constant` from them in a hang dump means something. The
shader counters do not count, and "pixels drawn" does not follow the work.

## What ran

- Commit `bdca9940` (`bdca9940a1c7107e061444d60077a4ed5f8540ba`), on origin/main.
- Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1, the nightly Rust toolchain:

```
IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh ls-cc-bdca9940 0 \
  -DCONFIG_GC_GL_TEST_SWEEP=n -DCONFIG_GC_GL_TEST_CASE=281 \
  -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y
```

- The `.config` has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` and a 900 s deadline;
  `tools/x2-image-preflight.py` printed PASS.
- `zephyr.bin` 3384424 bytes, sha256
  `a5bfc2c810e3cf16ce57841020577be02be2c3bfd29b084e617d237967aad92b`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=... BOARD_HOST=...
  BOARD_UART=... tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (kexec-dev,
  development runs). No container was running. These are all the boots made.
- After boot 4 the board was on its Linux, with the persisted key file put back.

## Files

- `slice.txt`, `cases.tsv`: the slice (`variant=loopstress`).
- `boot1.console.txt` to `boot4.console.txt`: the consoles, from the image's first
  line to U-Boot's `reset cause:`, without the runner's time column and without
  control characters.
