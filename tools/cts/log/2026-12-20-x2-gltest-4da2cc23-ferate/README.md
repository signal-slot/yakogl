<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-20-x2-gltest-4da2cc23-ferate

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
The question: map line layers were measured at about 100 to 150 ns of GPU
time per index with a one-matrix vertex shader and zero-area triangles. Is
that the GC7000UL front end (index fetch, vertex fetch, vertex reuse,
primitive assembly) as this driver programs it, or the hardware's rate?

## What ran, against what

- Base: main `4da2cc23` (4da2cc23e4b158495d19f1c599f376abf1caf3ca), with
  gl_test case 261 `ferate` (driver/tools/pvrlab/gl_test_ferate.inc) and
  `gc_render_perf_fe()` added, uncommitted when the images were built.
- Case 261 draws 300,000 u16 indices of zero-area triangles (every vertex
  on one horizontal line: no fragment) an arm, one warm-up and five timed
  runs, each between two glFinish calls. Per arm it prints the minimum GPU
  busy time (gc_render_perf: the kick's submit to retire), the HI busy
  cycles (TOTAL minus IDLE, core clock 800 MHz) and HI read bytes an index,
  and (image C) the library's draw-step CPU time a draw (osal_draw_stats,
  src/core/draw_steps.rs). The FE and SH profile counters the case also
  prints read 0 for every signal but FE_STALL and FE_PROCESS on this part,
  so they are left out of the console files below.
- Images (`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 261`,
  the sweep configuration, `gc_wdog_arm: armed`), Zephyr
  v4.4.0 af17c0c8aa2a:
  - A, base, the first 18 arms: sha256 `f443c84579b2a0651d4941e5c67aa1478e0c68e56bca3596fb57fe29dff4c09d`, GC_BUILD_STAMP=2026-12-20T08:22:19Z
  - B, base plus the scratch vertex input of `scratch-grouping.diff.txt`
    (one vertex stream per buffer object, stride and divisor, as Mesa
    etnaviv builds them; not for main as it stands), all 27 arms: sha256
    `35a27408ec08983b90c7817cf921b87d4d5c11d79b82203b0a5f602b53b67c05`, GC_BUILD_STAMP=2026-12-20T08:31:42Z
  - C, base, all 27 arms with the draw-step line (the case as committed):
    sha256 `a9d10e6aa6e926607a170994a82dd0b2d250c3eddb84bc5160baaa2b84c112b5`, GC_BUILD_STAMP=2026-12-20T08:46:25Z
- Run, each: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>`
  (kexec-dev, a development run; BOARD_HOST from the environment). No
  container ran on the board. The console (UART2) was read through the
  leased console, read only; `<label>.console.txt` keeps the image's lines
  that matter (banner, the case's lines, the verdict).

## Verdict lines (verbatim)

- A: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0105ff01,00000000 back_after=29s (kexec-dev: a development run, never a row)`
- B: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0105ff01,00000000 back_after=32s (kexec-dev: a development run, never a row)`
- C: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0105ff01,00000000 back_after=29s (kexec-dev: a development run, never a row)`

Every run printed `gl_test: case 261 ferate: PASS` and `I: gc_gl_test:
PASS`, ended with the image's own reset, and came back on ssh by itself.

## Result

GPU time an index, image C (base) and image B (scratch grouping); one draw
of 300,000 indices unless the arm says otherwise.

| arm | arrays | base ns/idx | base cyc/idx | grouping ns/idx |
|---|---:|---:|---:|---:|
| e1_quad (1 float2, quad indices) | 1 | 2.01 | 1.58 | 2.02 |
| e1_seq (sequential indices) | 1 | 3.04 | 2.37 | 3.05 |
| a1_arrays (glDrawArrays) | 1 | 3.06 | 2.37 | 3.06 |
| e1p_quad (no matrix) | 1 | 2.03 | 1.57 | 2.03 |
| e2_sep_quad (two buffers) | 2 | 3.77 | 2.99 | 3.75 |
| e2_ilv_quad (one buffer, stride 16) | 2 | 3.67 | 2.93 | 3.34 |
| e7_sep_quad (seven buffers) | 7 | 19.15 | 15.28 | 19.16 |
| e7_ilv_quad (one buffer, stride 56) | 7 | 12.79 | 10.20 | 11.71 |
| mb_ilv8_quad (SHORT2 int + UBYTE4, stride 8) | 2 | 3.56 | 2.84 | 3.35 |
| mb_tight_quad (the same, two buffers) | 2 | 3.66 | 2.89 | 3.65 |
| mbf_ilv12_quad (FLOAT2 + UBYTE4, stride 12) | 2 | 3.76 | 2.97 | 3.35 |
| mb7_quad (mb_ilv8 + five float2 buffers) | 7 | 15.66 | 12.49 | 13.85 |
| e1_quad_d6000 (50 draws) | 1 | 2.22 | 1.68 | 2.19 |
| e1_quad_d1000 (300 draws) | 1 | 3.05 | 2.16 | 3.05 |
| mb7_quad_d6000 (50 draws) | 7 | 15.90 | 12.61 | 14.07 |
| e1_quad_d1000_uni (a uniform each draw) | 1 | 3.18 | 2.22 | 3.17 |
| e1_quad_d1000_prog (a program switch each draw) | 1 | 3.16 | 2.24 | 3.16 |
| e1t_quad_d1000 (a sampled texture) | 1 | 3.10 | 2.32 | 3.09 |
| e1_quad_d1000_ds (depth and stencil test) | 1 | 3.06 | 2.17 | 3.06 |
| mb7t_quad_d1000_all (all of these, 300 draws) | 7 | 17.03 | 13.35 | 15.26 |

Image A's figures equal image C's to within 1 % (a-base.console.txt).

- The front end is not slow: 1.6 to 2.4 GPU cycles an index with one array,
  about 3 with two, 10 to 15 with seven. A kick with 6 indices takes 20 us
  (the kick's fixed cost). A draw boundary costs about 1 us of GPU time
  (e1_quad_d1000 against e1_quad), per-draw state about 0.1 us more.
- The cost grows with the number of vertex streams more than with the bytes
  read: seven arrays in seven buffers cost 19 ns an index, the same seven
  interleaved in one buffer 12.8 ns (still seven streams in this driver,
  which gives every attribute its own stream). Mesa etnaviv gives one
  stream to each vertex buffer; the scratch change that does the same takes
  2 to 11 % off the interleaved arms (mb7 15.66 to 13.85 ns an index) and
  changes nothing where every array has its own buffer.
- So 250,000 indices of the Mapbox line layout cost about 3.5 to 4.5 ms of
  GPU time a frame here, not 31 ms. The 100 to 150 ns an index is not the
  front end's rate.
- CPU time a draw (image C, `cpu us/draw`): about 53 us of the library's
  draw steps for a plain draw (gl_prog 14.6, gl_attr 10.3, be_emit 10.0,
  gl_tex 5.3), and the wall time per draw is about 95 us (e1_quad_d1000:
  300 draws, 28 ms). With one 2x2 texture bound to a sampler the GL core's
  texture step alone takes 112 us a draw (e1t_quad_d1000: gl_tex 111.8,
  wall 62 ms for 300 draws). At 1,000 to 6,000 indices a draw that is 15 to
  190 ns of CPU an index: the order of the figure that was measured.
