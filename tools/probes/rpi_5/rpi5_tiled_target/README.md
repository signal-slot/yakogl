<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# rpi5_tiled_target

Does a V3D 7.1 job of ours store a colour target in a tiled layout on the
Raspberry Pi 5, and load it again (issue #34069)? The 7.1 back end renders
raster images, and the CPU tiles them before they are sampled. The job builder
(`driver/src/v3d/v3d_job71.c`) already takes a memory format per colour
target, but no job of ours has used a tiled one on the board. Rendering into
the tiled image would remove the copy.

```sh
west build -p always -b rpi_5 -d build/rpi5_tiled_target yakogl/tools/probes/rpi_5/rpi5_tiled_target -- -DYAKOGL_WERROR=ON
tools/board.sh pi5 run build/rpi5_tiled_target/zephyr/zephyr.bin <logs>
```

Not run on the board yet.

## What a case does

The buffer is filled with `0xa5a5a5a5`, 64 KiB before and after the image
included. Then two jobs run, and the CPU checks the buffer after each:

1. **store**: the job clears the target to `0x5ad23c96`, draws a pattern
   around a rectangle that stays clear, and stores the target. Red and green
   are the low bytes of the pixel's x and y, blue has their upper bits, and
   alpha is 255, so no two pattern pixels are equal.
2. **load**: a second job loads the same image, draws the pattern with alpha
   119 in one rectangle, and stores it again. Everything else must still be
   the first job's. A load that did nothing leaves 0 there.

The CPU drops the buffer from its cache, untiles the image with
`v3d_tex_load_box` and compares every pixel. The words outside the image must
be unchanged.

## The cases

All are RGBA8. The layout is `v3d_tex_layout`'s, the one a sampled texture of
that size has. If it ever gives another layout than the one named here, the
probe uses that and prints `the layout code gives ...`.

| Case | Image | Layout | Size field | What a PASS of both steps says |
|---|---|---|---|---|
| R1 | 800x600 | raster | 3200 (stride) | the control: the jobs, the shader and the comparison are right |
| U1 | 800x600 | UIF_NO_XOR | 75 UIF blocks | UIF works at a screen's size |
| U2 | 1600x1200 | UIF_NO_XOR | 150 UIF blocks | and at a large one |
| X1 | 256x256 | UIF_XOR | 32 UIF blocks | the XOR form is the one our tiler writes |
| B2 | 16x16 | UBLINEAR_2 | 0 | UB-linear, two UIF blocks wide, works |
| B1 | 8x8 | UBLINEAR_1 | 0 | UB-linear, one UIF block wide, works |
| L1 | 4x4 | LINEARTILE | 0 | the job takes the format at the smallest size |
| L2 | 16x4 | LINEARTILE | 0 | LINEARTILE works |
| F1 | 320x200, frame 203x133 | UIF_NO_XOR | 25 UIF blocks | a frame smaller than its attachment leaves the rest alone |

- The size field is "Height in UB or Stride" of the store and load packets,
  as in Mesa's `v3dx_rcl.c:50-70`.
- **L1 cannot tell LINEARTILE from raster.** A 4x4 image is one utile, whose
  bytes are those of a raster image with a stride of 16. L2 is there for that.
- F1's frame ends inside a tile, a UIF block and a utile.

## Reading the result

- **R1 fails:** the run says nothing about tiling. Fix the probe first.
- **A store fails:** that layout cannot be rendered into as the builder writes
  it. Its load line then says little, because it reads the wrong image.
- **Only a load fails:** the layout is usable for targets that every job
  clears.
- **X1 fails:** the extra line `read as UIF_NO_XOR, 0 of ... px are wrong`
  means that the store ignores XOR.
- **Only F1 fails, with `px past the frame written`:** the V3D writes past the
  frame's edge. The largest x and y show how far. Targets of the frame's own
  size are not affected.

## The console

These lines show the form; the numbers are made up:

```
rpi5_tiled: U1 store PASS (0 of 480000 px wrong; 0 words outside the image changed)
rpi5_tiled: U1 load FAIL (12 of 480000 px wrong, first at 3,4: 0x00000000, want 0xff000403; 0 words outside the image changed)
rpi5_tiled: B2 store FAIL (render: timeout; GPU reset: 0)
rpi5_tiled_target: FAIL (16 of 18 steps pass; failed: U1 load B2 store)
yk-record: 594b0201 00000002 00000000 00000000
```

Each step has one `rpi5_tiled:` line, in every run. The `yk-record` line is the
last one; `tools/board.sh pi5` ends the run on it and takes the verdict from it
(second word 1 is a pass, 2 a failure).

A job's binning and its rendering may each take 200 ms. After a timeout or an
MMU fault the registers are printed, `v3d_reset` turns the GPU off and on, and
the next job runs. If that reset fails, no more jobs are started, and each step
left says `not run`. So do all steps when the power-on or the MMU fails.

Nothing runs afterwards: the board layer's watchdog
(`CONFIG_YAKOGL_RPI5_WDOG`) resets the SoC and tryboot brings Linux back. A
hang ends the same way.

## The files

- `src/main.c`: the board's side: power-on, page table, one job and its wait.
- `src/tiled_core.c`: the cases, the comparison, the verdict lines.
- `test/run.sh`: the host test of `tiled_core.c`. One changed pixel must be
  found in every case, and a model GPU goes wrong in one way at a time. The
  model says nothing about the real V3D.
- `gen/gen_shaders.sh`: makes `src/shaders_ours.h` from `shaders/` with our
  7.1 compiler, after running the fragment shader in the compiler's
  interpreter against the pattern. `--check` only compares.
- The configuration and the board overlay are `rpi5_clear`'s.

## Limits

One colour target, one sample, one level, RGBA8 only. A frame smaller than a
LINEARTILE or UB-linear image is not tried.
