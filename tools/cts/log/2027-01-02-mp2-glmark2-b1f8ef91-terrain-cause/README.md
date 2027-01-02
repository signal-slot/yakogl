<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: terrain's slow first kicks against the vertex-window words, SNAP_PAGES and the buffer addresses

Plan #629 item terrain-cause-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600, with the scene list of
`2027-01-02-mp2-glmark2-a6430a51-terrain-start`. K0 is a frame's first kick;
"slow" is over 250 Mcycles busy (cyc - idle); "both off" is terrain without
bloom and tilt-shift.

**Result: none of the three is the cause.**

- **Vertex-window words (B): no.** Both judged scenes have as many slow K0s as
  the control, as slow and with as many bytes read, in both boots.
- **SNAP_PAGES (C): no.** The same. The GPU takes the command at every kick
  without a hang, and the picture is whole.
- **Addresses: they do not separate slow from fast.** In each scene every K0
  uses one and the same set of vertex, index, texture and depth addresses, slow
  or fast, in both passes and both boots.

The cause of the slow K0s is still not known.

## What ran

- Commit: main `b1f8ef91` (full sha in `slice.txt`), tracked sources clean;
  Zephyr `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024`,
  the option below, and `CONFIG_GLMARK2_ARGS` with the list
  `-b terrain:tilt-shift=false -b terrain:bloom=false:tilt-shift=false -b
  terrain -b refract`. `GLMARK2_GC_LANE_Z_MODE_START` is 0:

| image | option | list | `zephyr.bin` sha256 |
| --- | --- | --- | --- |
| A | none (control) | twice | `5f5b361b33cc067e0ffd31fc26a12c9cb0b580b80abf5248db0808d991226b2b` |
| B | `-DCONFIG_GLMARK2_GC_LOOP_HANG_MODE_4=y` | once | `a7d2174cde4f6c858b40fda74fbb8d19059e07a4ceb2520c12b349bc3a15a0e5` |
| C | `-DCONFIG_GLMARK2_GC_KICK_INVALIDATE=0x1000` | once | `33fd87eecf1d72c3158b9070c426f8d2f46c0c9ac70f37b07d6a7798e37b818e` |
| D | `-DCONFIG_GLMARK2_GC_KICK_INVALIDATE=0x080` | once | `cc47b56128079993e545a1c86c78c7d7d88b29d404743ccfdf093ebf0a8d4c66` |

- The `.config` files differ in these options and the list only. C was built in
  A's build directory.
- The options were in force: B's console says `gc_debug_set_loop_hang(4) in
  force` (it calls them NXP's words; on this part they are derived from ST's
  feature database), C's and D's name their mask without `REFUSED`, and their K0
  command stream is 24 bytes longer than A's (4896 against 4872).
- ST's feature database (gcnano-binaries `c981b560`) sets both features that
  gate the command for this GPU, `SNAPPAGE_CMD` and `SH_SNAP2PAGE_FIX`, so a
  missing feature does not explain C.
- Run in the order A, B, C, D, one session an image from the board's own
  microSD: `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2
  --image-name glmark2 --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at
  [0-9]+ ms' <image>.bin`. All four printed (`sessions.txt` has the rest):

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each counted boot: `Reset reason: System reset (SYSRST)`, `glmark2: PASS`, GPU
resets 0, GL errors 0, every kick stored and printed. `sh` and `tx` count, so
the MMU setup words that are the default now are active. The consoles have
their escape sequences removed and stop before the boot of Linux. The date is
the host's (UTC).

## Slow K0 per image, boot, pass and scene

| image | boot | pass | scene | first K0's slot | slow K0 | in frames | frame ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A | 1 | 1 | tilt-shift off | 3 | 16 of 33 | 1, 3, ... 31 | 306.154 |
| A | 1 | 1 | both off | 3 | 12 of 48 | 0, 4, ... 44 | 208.682 |
| A | 1 | 1 | default | 2 | 0 of 62 | none | 162.436 |
| A | 1 | 2 | tilt-shift off | 3 | 0 of 75 | none | 133.635 |
| A | 1 | 2 | both off | 1 | 0 of 85 | none | 118.743 |
| A | 1 | 2 | default | 1 | 0 of 62 | none | 162.884 |
| A | 2 | 1 | tilt-shift off | 3 | 16 of 33 | 1, 3, ... 31 | 306.689 |
| A | 2 | 1 | both off | 3 | 13 of 49 | 0, 4, ... 48 | 204.795 |
| A | 2 | 1 | default | 3 | 20 of 20 | every frame | 525.131 |
| A | 2 | 2 | tilt-shift off | 2 | 0 of 75 | none | 133.611 |
| A | 2 | 2 | both off | 0 | 0 of 85 | none | 118.516 |
| A | 2 | 2 | default | 0 | 0 of 62 | none | 162.333 |
| B | 1 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 315.768 |
| B | 1 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 209.631 |
| B | 1 | 1 | default | 2 | 0 of 61 | none | 164.922 |
| B | 2 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 315.223 |
| B | 2 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 210.230 |
| B | 2 | 1 | default | 2 | 0 of 61 | none | 164.581 |
| C | 1 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 313.226 |
| C | 1 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 206.142 |
| C | 1 | 1 | default | 2 | 0 of 62 | none | 161.865 |
| C | 2 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 315.233 |
| C | 2 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 205.520 |
| C | 2 | 1 | default | 2 | 0 of 62 | none | 162.339 |
| D | 1 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 313.775 |
| D | 1 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 208.456 |
| D | 1 | 1 | default | 2 | 0 of 61 | none | 164.212 |
| D | 2 | 1 | tilt-shift off | 3 | 16 of 33 | 1, 3, ... 31 | 306.216 |
| D | 2 | 1 | both off | 3 | 13 of 49 | 0, 4, ... 48 | 205.599 |
| D | 2 | 1 | default | 3 | 20 of 20 | every frame | 524.893 |

Only the first pass and the two scenes without tilt-shift judge. A has slow K0s
there in both boots, so both comparisons count.

Medians of those K0s without a scene's first frame (MB are the log's bytes):

| image | boot | scene | slow: n | busy M | rd MB | fast: n | busy M | rd MB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A | 1 | tilt-shift off | 16 | 382.0 | 2939 | 16 | 92.2 | 206 |
| A | 2 | tilt-shift off | 16 | 383.2 | 2959 | 16 | 92.4 | 211 |
| B | 1 | tilt-shift off | 16 | 384.2 | 2950 | 15 | 94.5 | 215 |
| B | 2 | tilt-shift off | 16 | 385.8 | 2958 | 15 | 94.2 | 211 |
| C | 1 | tilt-shift off | 16 | 383.3 | 2957 | 15 | 92.3 | 215 |
| C | 2 | tilt-shift off | 16 | 384.2 | 2966 | 15 | 93.1 | 218 |
| D | 1 | tilt-shift off | 16 | 383.1 | 2952 | 15 | 93.1 | 207 |
| D | 2 | tilt-shift off | 16 | 381.8 | 2943 | 16 | 92.2 | 204 |
| A | 1 | both off | 11 | 386.0 | 2964 | 36 | 97.1 | 234 |
| A | 2 | both off | 12 | 386.2 | 2962 | 36 | 96.1 | 227 |
| B | 1 | both off | 12 | 389.8 | 2986 | 36 | 99.2 | 247 |
| B | 2 | both off | 12 | 388.0 | 2966 | 36 | 99.0 | 235 |
| C | 1 | both off | 12 | 387.1 | 2964 | 36 | 96.5 | 227 |
| C | 2 | both off | 12 | 387.1 | 2969 | 36 | 95.8 | 222 |
| D | 1 | both off | 12 | 387.1 | 2970 | 36 | 97.8 | 241 |
| D | 2 | both off | 12 | 386.8 | 2970 | 36 | 96.5 | 232 |

B's fast K0s take about 2 to 3 % more busy cycles than A's. C is level with A
and with D, its control for the stall.

**The phase goes with the frames drawn before, not with the image.** In both
off the slow frames are 0, 4, ... where the scene before drew 33 frames (A, and
D's second boot) and 2, 6, ... where it drew 32 (B, C, and D's first boot); D
has both. Default was slow throughout in the two boots where the two scenes
before drew 33 and 49 frames, 82 together, and never at 81 (48 + 33 or 32 + 49).
`2027-01-02-mp2-glmark2-201012f8-counter-setup` saw the same 82 against 81.

## The addresses (image A)

All K0s of a scene name one address set (`ad=`), in both passes and boots:

| | tilt-shift off | both off |
| --- | --- | --- |
| vertex streams | 0xb0e13b00, 0xb1293b00, 0xb1713b00, 0xb1b93b00 | the same |
| index buffer | none | none |
| vertex textures | 0xb0c68900, 0xb0c13000 | the same |
| fragment textures | 0xb1e93b00, 0xb1fe9400, 0xb213ed00, 0xb0cbe200, 0xb0c13000 | the same |
| depth | 0xb246a000 | 0xb0a0b000 |
| slow / fast, boot 1 pass 1 | 16 / 16 | 11 / 36 |
| slow / fast, boot 1 pass 2 | 0 / 74 | 0 / 84 |
| slow / fast, boot 2 pass 1 | 16 / 16 | 12 / 36 |
| slow / fast, boot 2 pass 2 | 0 / 74 | 0 / 84 |

(Frame 0 is left out.) B, C and D have the same sets.

- **Within pass 1** the one set has both speeds, so neither an address in it nor
  an overlap between two of them separates slow from fast.
- **Together with what the log had before** (target, command buffer, arena,
  vertex and fragment program): within one scene of one boot's pass 1 the
  stream slot, and with it the command buffer and arena address, does separate
  them: slots 0 and 2 are slow in tilt-shift off, slot 3 in A's both off. But
  that is the interval of 2 or 4 frames over four slots: in B's both off the
  slow slot is 0. And every whole combination that is slow in pass 1 occurs
  again in pass 2 and is fast there, 7 to 19 times each.
- So no logged address, and no combination of them, decides the speed of a K0.
  The log covers the kick's largest draw, and does not show uniform contents.

## Refract

Medians without frame 0, busy in Mcycles, rd in MB:

| image | boot | pass | K0 busy | K0 rd | K1 busy | K1 rd | K2 busy | K2 rd | frame ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A | 1 | 1 | 10.850 | 21.06 | 1.942 | 10.63 | 15.006 | 61.50 | 34.848 |
| A | 1 | 2 | 10.851 | 21.05 | 1.938 | 10.63 | 14.962 | 61.48 | 34.861 |
| A | 2 | 1 | 10.849 | 21.05 | 1.943 | 10.63 | 15.014 | 61.49 | 34.888 |
| A | 2 | 2 | 10.846 | 21.04 | 1.949 | 10.63 | 14.969 | 61.49 | 34.840 |
| B | 1 | 1 | 10.750 | 20.66 | 1.945 | 10.63 | 14.978 | 61.39 | 34.729 |
| B | 2 | 1 | 10.752 | 20.66 | 1.944 | 10.63 | 14.975 | 61.40 | 34.724 |
| C | 1 | 1 | 10.845 | 21.06 | 1.940 | 10.63 | 14.983 | 61.55 | 34.867 |
| C | 2 | 1 | 10.848 | 21.05 | 1.946 | 10.63 | 14.994 | 61.54 | 34.838 |
| D | 1 | 1 | 10.853 | 21.06 | 1.941 | 10.63 | 15.009 | 61.50 | 34.885 |
| D | 2 | 1 | 10.848 | 21.05 | 1.945 | 10.63 | 15.004 | 61.45 | 34.855 |

Against A's first pass B's K0 takes 0.9 % less and reads 1.9 % less, and its K2
takes 0.2 % less; the frame is 0.1 to 0.2 ms shorter. C and D are within 0.2 %
of A in every kick: the stall and the command cost nothing that shows.

## The predictions

`predictions.txt`, written at 14:21:08Z; the first session began at 15:25:30Z. The
file was lost with a temporary directory in between and was put back word for
word before the first boot, as its first line says. What came true: A's slow K0s
and its clean second pass, slow K0s in B, C and D as in A, shared address sets,
C and D's cost under 1 %. What did not: B's K0 and K2 in refract were to change
by a few per cent and changed by less than one.

## By eye

NanoKVM, at 1920x1080. It returns the frame of the request before, so two were
taken and the second counts.

- A: tilt-shift off and refract (boot 1, pass 1), default (boot 2, pass 2).
- B, C and D: both off and refract (boot 1).

All whole: the hills and the bunny complete, no speckle, block or missing
triangle, and the images look alike.

## Files

`console-<image>-boot<n>.txt`: the console of each counted boot; `python3 -I
tools/cts/gc_kick_table.py --frames --addresses <console>` prints its tables.
`cases.tsv`: one line a scene, image, boot and pass. `predictions.txt`.
`sessions.txt`: the session tool's verdict lines.
