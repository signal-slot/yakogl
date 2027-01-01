<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# ms_wide_line

Shows what a wide line looks like in a renderbuffer of 4 samples, as text on
the console, from one OpenGL ES 3.0 source for YakoGL and for a Linux driver.
It gives the pictures that `tools/cts/x2-gles3-families/gc-msaa-wide-lines.txt`
says are missing: dEQP-GLES3 warns about these lines on the GC7000UL, and its
records hold no picture.

- `src/ms_wide_line.c`: the drawing and the printing, ES 3.0 and the C library
  only.
- `src/main.c`, `CMakeLists.txt`, `prj.conf`: the Zephyr image for the
  Armadillo-X2 (YakoGL).
- `linux/main.c`: the Linux program (the system's libEGL and libGLESv2).
- `compare.py`: which shape the lines in a log have. `compare_selftest.py` is
  its test and a row of the gate.

## What it draws

One line at a time into a 64x64 RGBA8 renderbuffer, resolved with
`glBlitFramebuffer` and read back:

- into 4 samples (`4x`) and into a single sample (`1x`, no resolve);
- horizontal, vertical, 45 degrees (`diagonal`) and a shallow slope;
- widths 1, 5, 10 and the top of `GL_ALIASED_LINE_WIDTH_RANGE`; a width that is
  not below the top is drawn once, as the top;
- in white (`flat`), and with green running from 0 to 1 along the line
  (`vary`). Red is 1 in both, so a pixel's red is its coverage.

## Zephyr image (YakoGL)

From the checkout. A board image is built from an `origin/main` commit.

```sh
export $(tools/cts/deps-env.sh imx8mp)
. "$ZEPHYR_VENV/bin/activate"
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
west build -p always -d build/ms_wide_line -b armadillo_x2/mimx8ml8/a53 \
    tools/probes/armadillo_x2/ms_wide_line -- \
    "-DZEPHYR_MODULES=$(tools/cts/zephyr-modules.sh $ZEPHYR_WS)" \
    -DYAKOGL_DIR=$PWD -DYAKOGL_WERROR=ON
```

```sh
tools/board.sh --dry-run x2 run build/ms_wide_line/zephyr/zephyr.bin <logdir> ms_wide_line
tools/board.sh x2 run build/ms_wide_line/zephyr/zephyr.bin <logdir> ms_wide_line
```

The result is on the console only, so the console must be captured
(`BOARD_UART` or `X2_CONSOLE_LOG`). The text is up to half a megabyte: 45 s at
115200 baud. The board resets at the end. Nothing is shown on the screen.

## Linux program

With a C compiler and the EGL and GLES development files (Debian and Ubuntu:
`libegl-dev` and `libgles-dev`; a vendor driver brings its own):

```sh
cd tools/probes/armadillo_x2/ms_wide_line
cc -std=c11 -O2 -o ms_wide_line linux/main.c src/ms_wide_line.c -lEGL -lGLESv2 -ldl
./ms_wide_line > linux.log
```

It needs no window system: a pbuffer, or a context without a surface. It
tries these EGL platforms in turn until one gives an ES 3.0 context:

| `MSWL_PLATFORM` | Display |
|---|---|
| `default` | `eglGetDisplay(EGL_DEFAULT_DISPLAY)` |
| `surfaceless` | Mesa's surfaceless platform |
| `gbm` | the GBM platform, on the first `/dev/dri/renderD128` to `135` that works |
| `device` | the EGL device platform, on the first device that works |

`MSWL_PLATFORM=gbm ./ms_wide_line` tries that one only. `gbm` loads
`libgbm.so.1` at run time: building needs no GBM header or library.

The log starts with one line `ms_wide_line: EGL platform NAME failed: ...` for
each platform that gave no context, then `ms_wide_line: EGL platform NAME` for
the one used, its `EGL_VENDOR`, `EGL_VERSION` and `GL_VENDOR`; the other facts
of the driver follow as `mswl:` lines before the pictures. Look at the
`GL_RENDERER` line: a software renderer says nothing about the GPU.

## The text

Every line of the probe starts with `mswl: `; other console text between the
lines does no harm.

```
mswl: probe format=1 size=64 subpixel_bits=N
mswl: GL_RENDERER ...            (then GL_VERSION, GL_MAX_SAMPLES, GL_ALIASED_LINE_WIDTH_RANGE, GL_SAMPLES)
mswl: begin 4x-diagonal-w5.000-vary samples=4 width=5000 ends=14300,15100,48900,49700
mswl: cov 63 0000...             one digit a pixel, y from 63 (the top) down to 0
mswl: grn 52 0000...             vary only: green, two hex digits a pixel, rows with something drawn
mswl: end 4x-diagonal-w5.000-vary crc32=xxxxxxxx
mswl: done pictures=N errors=0
```

- `cov`: 0 to 4 quarters of full red after the resolve; `?` is a red that is no
  quarter. A single-sample picture has 0 and 4 only.
- `width` and `ends` (x0,y0,x1,y1, y up) are in 1/1000 pixel.
- `crc32` is zlib's, over the lines from `begin` to the last row, each without
  the tag and with a newline.
- `error ...` lines name a GL error or an incomplete framebuffer. `done` counts
  them, and the run then ends as failed.

## Comparing

```sh
python3 -I tools/probes/armadillo_x2/ms_wide_line/compare.py <console log>
```

```
4x-diagonal-w5.000-vary: shape strict (strict 0, axis N pixels differ; area N, strict N, axis N); colour strict (strict 0, axis N pixels differ)
```

| Shape | Meaning |
|---|---|
| `strict` | the rectangle dEQP's multisample check wants, its width at right angles to the line |
| `axis` | the axis-aligned shape of non-strict lines, its width along the minor axis |
| `both` | the picture cannot tell them apart: always so for horizontal and vertical lines, and for thin ones |
| `neither` | some other shape: compare the areas (in pixels: drawn, then each shape's), and read the rows |

`colour` says the same of the green: taken at the position along the line
(`strict`) or along the major axis (`axis`).

The rule is that of `tcuRasterizationVerifier.cpp` in VK-GL-CTS
`93bca01861b0e3ef3c387027a9791e6d065f900c`: a pixel wholly inside the shape is
fully covered, one wholly outside is empty, one on the border is free, because
the places of the samples are not known. The script's own text says where the
single-sample pictures are judged otherwise than in dEQP.

A picture whose checksum or rows are wrong is named in a `DAMAGED` line and not
judged; the exit status is then 1. Exit 0 says that the log is whole, not that
a shape is right.
