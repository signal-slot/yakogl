<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# deqp (Zephyr)

dEQP-GLES2, the Khronos conformance suite, as a Zephyr image: EGL and GLES2
are YakoGL linked in directly, shaders come from the in-process compiler
(`CONFIG_YAKOGL_SHADERC_ONLINE`), the test data is embedded, and the test log
never exists as a file. A board result is the run's record (`records/`,
committed as a slice under `tools/cts/log/`).

```sh
# stage 1, once per CTS revision: dEQP's libraries with the Zephyr SDK compiler
ZEPHYR_BASE=... ZEPHYR_MODULES="$(tools/cts/zephyr-modules.sh <workspace>)" \
    tools/cts/cts-build-zephyr.sh               # -> build/deqp-zephyr/{cts,build}
# stage 2: the image
west build -b verdin_am62p/am62p54/a53 driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" \
    -DDEQP_SRC=$PWD/build/deqp-zephyr/cts -DDEQP_BUILD=$PWD/build/deqp-zephyr/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"'
```

What is here, and why:

- `driver/samples/zephyr/deqp/src/main.cpp`: the `tcu::App` loop of dEQP's own `tcuMain.cpp`, with the
  arguments built in (`CONFIG_DEQP_CASE`, a `CONFIG_DEQP_SURFACE_SIZE` pbuffer,
  images and shader sources not logged).
- `driver/samples/zephyr/deqp/src/deqp_archive.cpp`: a `tcu::Archive` over the test data, which
  `driver/samples/zephyr/deqp/tools/embed_data.py` turns into C arrays at build time (77 files, 1.1 MB for
  GLES2). There is no file system.
- `driver/samples/zephyr/deqp/src/deqp_log.c`: `--wrap=fopen` hands dEQP a picolibc stream (`fdevopen`)
  for its QPA log. The stream is parsed line by line and never stored. Each case
  becomes one console line, `deqp: <StatusCode> <case>`, and the summary counts
  the cases that began but never reached a result: absence is its own outcome.
  How the console leaves the board (UART, or the panel for a camera) is the
  board's business, not the sample's.
- `driver/samples/zephyr/deqp/src/deqp_stubs.c`: what the framework references and Zephyr lacks (child
  processes for the subprocess modes, `getcwd`/`lstat`/`readlink`). Each one
  fails the way the real call fails when the thing does not exist.
- The package entry (`modules/gles2/tes2TestPackageEntry.cpp`) is compiled into
  the image, because dEQP builds it into the executable and not into any
  library. Without it the image carries the tests but no package to run.

Configuration that matters:

- `CONFIG_ENFORCE_ZEPHYR_STDINT=n`. Zephyr's convention makes `int64_t`
  `long long`, while the SDK's `libstdc++.a` was built with `long`, so every
  libstdc++ call with a 64-bit type mislinks (`istream::seekg`,
  `this_thread::sleep_for` came up unresolved). Stage 1 leaves the same
  `-imacros zephyr_stdint.h` out.
- `CONFIG_POSIX_API`, `POSIX_THREADS`, and full libstdc++ with exceptions and
  RTTI: delibs runs over Zephyr's POSIX layer, and stage 1 compiles against
  those exact headers (`cts-build-zephyr.sh` takes the flags from this sample).
- A 1 MiB main stack (dEQP itself peaks near 10 KB, the compiler near 74 KB)
  and a 64 MiB C heap.
- A 600 s bounded watchdog feed on the AM62P. The online compiler takes about
  0.2 s per shader on the A53, so size a run's case list to that budget.

## Four draw targets

`CONFIG_V3D_DEQP_MRT4=y` (Pi 4, V3D), `CONFIG_PVR_DEQP_MRT4=y` (AM62P,
PowerVR) and `CONFIG_GC_DEQP_MRT4=y` (i.MX8MP GC7000UL, run on the
Armadillo-X2) make `src/main.cpp` call `v3d_debug_set_draw_targets(4)` /
`pvr_debug_set_draw_targets(4)` / `gc_debug_set_draw_targets(4)` before the first context, so
`GL_MAX_DRAW_BUFFERS` and `GL_MAX_COLOR_ATTACHMENTS` answer 4 instead of 3;
the start-up line `deqp: <setter>(4) -> <previous count>` names the knob and
its return value. All default to n and need `DEQP_TEST_KNOBS`, which the
image always selects; the setters are the library's test knobs, defined with
`CONFIG_YAKOGL_TEST_KNOBS`, so the image links against a library built with
that config (the deqp sample always selects it). A product never sets it.

The probe image is a dEQP-GLES3 stage 2 build (`DEQP_MODULE=gles3`,
`tools/cts/README.md`) with the symbol added to the `west build` command:

```sh
# Pi 4 (V3D): board rpi_4b; AM62P (PowerVR): verdin_am62p/am62p54/a53
west build -p always -b rpi_4b -d build/pi4-deqp-mrt4 driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DDEQP_MODULE=gles3 \
    -DDEQP_SRC=$PWD/build/deqp-zephyr/cts -DDEQP_BUILD=$PWD/build/deqp-zephyr/build \
    -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n \
    -DCONFIG_V3D_DEQP_MRT4=y \
    -DCONFIG_DEQP_CASE='"dEQP-GLES3.functional.implementation_limits.*"'
```

(the other arguments as in the stage 2 example at the top; the AM62P arm is
`am62p-deqp-images.sh`'s, with `-DCONFIG_PVR_DEQP_MRT4=y`). Tree images get the
symbol without the direct `west build`: `pi4-deqp-images.sh` builds a row whose
`# image` line carries `(with CONFIG_V3D_DEQP_MRT4=y)` (or every row with
`V3D_DEQP_MRT4=1` in the environment) with `-DCONFIG_V3D_DEQP_MRT4=y`, and
`am62p-deqp-images.sh` does the same for `(with CONFIG_PVR_DEQP_MRT4=y)` /
`PVR_DEQP_MRT4=1` (rows PQ1 and PN1 of `tools/cts/am62p-pixel-cases.txt`).
`--dry-run` shows the knob; rows without the marker stay knob-free.

The probe is meant for the three case groups of
`docs/notes/mrt4-deqp-cases.md`, whose verdict lines are in that note's
"Check lines for a board session's tally":
`functional.implementation_limits.*` (the two count cases; Pi 4 image A1 of
`tools/cts/pi4-gles3-tree.txt`), `functional.draw_buffers_indexed.*` (image
D1; the count alone changes none of the 76 rows), and
`functional.fragment_out.*` (image FR2; the `random.*` cases that today fail
with `GL_INVALID_ENUM` at `es3fFragmentOutputTests.cpp:286`). Re-take the
same groups on the baseline image (the symbol off) first: the note's
expected-flip list is measured against the same build.

## STM32MP257F-DK (A35)

```sh
# stage 1 with the DK's flags (-mcpu=cortex-a35), in a directory of its own
BOARD=stm32mp257f_dk/stm32mp257fxx/a35 WORK=$DEPS/deqp-stage1-stm32mp2 \
CFLAGS=-O2 CXXFLAGS=-O2 ZEPHYR_BASE=... ZEPHYR_MODULES=... tools/cts/cts-build-zephyr.sh
# stage 2
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
    -DDEQP_SRC=$DEPS/deqp-stage1-stm32mp2/cts -DDEQP_BUILD=$DEPS/deqp-stage1-stm32mp2/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"'
```

The DK runs on the board layer (`driver/zephyr/lib/board/stm32mp2`, its
`app.conf` and `app.overlay`), as gc_fence, gc_clear and gl_test: the layer
powers the GPU, arms OP-TEE's watchdog and feeds it for
`CONFIG_YAKOGL_STM32MP2_LIFETIME_S` (600 s here, one group), and
`board_finish()` ends the run with `deqp: PASS`/`FAIL`, the yk-record line
and PSCI SYSTEM_RESET into ST's Linux. The case lines go to USART2. The
image links at 0xa0000000 in the 256 MiB `zephyr,sram` with the i.MX8MP's
160 MiB heap; the GPU carve-out is the board's 64 MiB at 0xfa800000.
At 5b3c0a47 the gles2 image is a 10.2 MiB `zephyr.bin` (the test data
embedded; bootfs has about 34 MiB free) with a 221.8 MiB footprint
(text 7.5, rodata 1.8, bss 50.7, noinit 161.0 with the heap), inside the
runner's 0xa0000000..0xb0000000.
`tools/board-stm32mp2.sh` stages `zephyr.bin` on bootfs (`/boot/yakogl`) and
waits `RUN_BOUND` (120 s by default) for the end line: give a dEQP run
`RUN_BOUND=600` or more.

`CONFIG_DEQP_QUIET_STAMPS=y` (off by default, STM32MP2 only; add
`-DCONFIG_DEQP_QUIET_STAMPS=y` to the stage 2 build) makes the console
quiet: no `deqp: <status> <case>` line per case, but a progress stamp

    deqp: stamp uptime_ms=<u64> case=<index> done=<n> pass=<p> fail=<f> other=<o>

every `CONFIG_DEQP_STAMP_EVERY` finished cases (50 by default) and one at
the end, then the usual `deqp: summary` line. `uptime_ms` is `k_uptime_get()`,
`case` the index of the last case begun, `pass`/`fail` count Pass and Fail,
`other` every other status. `tools/cts/mp2-case-times.py` reads the stamps
(gaps and rates per interval); the names of non-Pass cases are not on the
console in this mode, so a group that fails is rerun in the default image.

The DK has no SNVS record, so it takes no run-time selector; its image
carries a patch slot instead (`CONFIG_DEQP_CASE_SLOT=y` in its board conf).
`tools/cts/mp2-deqp-slot.py` writes it in `zephyr.bin` after the build and
before the runner stages it: `write zephyr.bin --selector <i>` runs entry
`i` of `CONFIG_DEQP_CASE_TABLE` (the tree table `tools/cts/board-stage.sh`
builds in), `--filter '<p>,<p>'` or `--case-list <file>` runs a list of its
own, `--clear` and an unwritten slot run `CONFIG_DEQP_CASE`; `show` reads it
back. The image prints `deqp: case filter '...'` first, so the console says
which list ran. `tools/cts/mp2_deqp_slot_selftest.sh [zephyr.bin]` checks
the tool.

Each boot of the DK lands in one lane-z gain, low (x1.3125) or high
(x1.875), and each shard is its own boot
(`docs/notes/stm32mp257f-dk-lane-z.md`, sections 5 and 6). So the DK image
reads its boot's level before the first case
(`CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` in its board conf; `src/mp2_lane_z.c`,
which compiles mp2_bootstate's draw and classifier,
`tools/probes/stm32mp257f_dk/mp2_bootstate/src/lanez_level.c`). Right after
the case filter line it prints

    deqp: lane-z level=<exact|low|high|other|n/a> texel=0x<centre> even=<e>/<l>/<h>/<o> odd=<e>/<l>/<h>/<o> alpha=<none|excess|short>
    deqp: lane-z mode=<n>[ was=<p> level=... texel=... even=... odd=...]

The ST row splits fragment mul/mad z and w by default, which hides the
fault, so the level program is compiled with the lane-z knob in mode 2 (no
split) around that one compile and the previous mode is restored right after
it; the cases keep the default compile. That is
`CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT`, on by default with the level line
(set by no board conf; `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=n` turns it off).
Without it nothing is drawn and the first line is
`deqp: lane-z level=n/a step=unsplit-off rc=0`: the level cannot be read
(never a wrong `exact`).

The first line is the scaled texel frame of mp2_bootstate (64x64,
`texture2D * u_colorScale + u_colorBias`), counted by 2-pixel column-pair
parity. The second line names the knob mode the cases run under. A session
picks a mode with `-DCONFIG_DEQP_MP2_LANE_Z_MODE=<1..11>` in the stage 2
build (the modes of `src/core/gpu/vivante/knobs_lane_z.rs`; 0, the
default, calls nothing). The image then sets
`gc_debug_set_lane_z_literals(<n>)` after the level line, before the first
case, and the mode line carries the previous mode and the same frame drawn
again under the mode. The call compiles only then, under
`CONFIG_DEQP_MP2_LANE_Z_KNOB` (set by a non-zero mode, never by hand), so
`tools/cts/check-deqp-images.py` keeps it out of every conformance image. The shard consoles keep both lines, and the readers
(`deqp-uart-tally.py`, `slices.py cases`, `mp2-deqp-results.py`,
`mp2-deqp-sweep.sh`, `tools/board-stm32mp2.sh`) take them as no case.

To A/B the vertex z/w split on the DK (class V shards), build one image with
`-DCONFIG_DEQP_MP2_LANE_Z_MODE=11` (DEQP_TEST_KNOBS is always on; the DK conf already sets DEQP_MP2_LANE_Z_LEVEL, which the mode needs) (mode 11,
`vs-zw-split`: mode 4, so the ST row's fragment split stays, and no vertex
mul/mad/dp result in lanes z and w) and one default image (mode 0), and run
the same shards on both. The mode-11 image prints `deqp: lane-z mode=11
was=<p> ...`; the default image prints `deqp: lane-z mode=0` as before.

The vec3 fragment colour output can be placed in t1 instead of t2 (the
`vivante-st` compile option of `tests/vivante_st_color_out_t1.rs`):
`-DCONFIG_DEQP_MP2_COLOROUT_T1=y` in the build (it needs `DEQP_TEST_KNOBS`;
default n). The image then calls `gc_debug_set_colorout_t1(1)` once before
the first case and prints `deqp: colorout-t1 on`; the default DK build prints
`deqp: colorout-t1 off` and changes nothing.

## NanoPC-T6 (Mali-G610)

The image runs through YakoGL's GL core, its in-process compiler and its Mali
backend on the OSAL `src/osal/zephyr_mali.c`, over our own kernel side. It is
kexec'd out of Armbian (`driver/tools/kexec-zephyr/nanopc-t6.sh`, one image
per jump, a development result only); the record is uart2.
`boards/nanopc_t6.conf` sets the Mali and WDT0's bounds (fed until 600 s, and
only while a case begins or ends at least every 60 s); `src/mali_board.c`
prints the build first and ends the run with the OSAL's close line,
`deqp: OK|FAILED (rc=N)` and the PSCI reset back into Armbian. The CSF
firmware is the board glue's (`driver/zephyr/lib/board/nanopc_t6/
nanopc_t6_mali.c`): make `driver/src/fw/mali_csffw_blob.h` with
`driver/tools/mkmalifw.sh <mali_csffw.bin>` first.

```sh
# stage 1 for this board (its own compile flags: Cortex-A55)
BOARD=nanopc_t6 WORK=$PWD/build/deqp-zephyr-t6 ZEPHYR_BASE=... \
    ZEPHYR_MODULES="$(tools/cts/zephyr-modules.sh <workspace>)" tools/cts/cts-build-zephyr.sh
# stage 2: one image per case filter
west build -p always -b nanopc_t6 -d build/t6-deqp driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
    -DDEQP_SRC=$PWD/build/deqp-zephyr-t6/cts -DDEQP_BUILD=$PWD/build/deqp-zephyr-t6/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"'
```

The whole tree of `tools/cts/mali-gles2-tree.txt` is one image per commit:
`boards/nanopc_t6.conf` turns on the DK's patch slot (`CONFIG_DEQP_CASE_SLOT`,
room 65535 bytes, above the table's longest row), and
`tools/cts/t6-deqp-images.sh` builds the image once (`<img-dir>/base/`) and
writes each row's filter into the slot of a copy, `<img-dir>/<LABEL>/zephyr/
zephyr.bin`, with `tools/cts/mp2-deqp-slot.py`; `tools/board.sh nanopc-t6
tree` runs the copies (`tools/cts/README.md`, section 2d). The image prints
`deqp: slot filter, <n> bytes` and then `deqp: case filter '...'`, so the
console names the row's list.

Memory: about 183 MiB of the board's 256 MiB window (`nanopc_t6.dts`): the
gl_test image's GL core and OSAL memory, with a 64 MiB carve-out
(`boards/nanopc_t6.conf`: a 2048x2048 texture and its mip chain take
33.5 MiB), dEQP's code and the 64 MiB C heap. `zephyr.bin` is about 12 MiB
of the 64 MiB `kexec_zephyr` reads: the OSAL's memory is `.noinit`
(`src/osal/zephyr_mali.c`), so the file does not hold it. Every case
filter gives the same sizes (the whole package is linked; only the slot's
bytes differ). `driver/tools/kexec-zephyr/nanopc-t6.sh` refuses an image
over either limit before it copies anything to the board.

## Verdin iMX95 (Mali-G310, built only)

The NanoPC-T6's image on the Verdin iMX95: the same `src/mali_board.c`
(the build line `vi95_deqp: build ...`, the OSAL's close line,
`deqp: OK|FAILED (rc=N)`; the end is `mali_deqp_finish()` here, called by
`src/main.cpp`, since the board layer's `sample_glue.c` has its own
`pvr_sample_finish`) over the board glue and the board layer
(`driver/zephyr/lib/board/verdin_imx95`: WDOG3, the GPU's SCMI power-on, the
CSF firmware, which is the G610's file), ending in `board_finish()` (the
`yk-record` line and PSCI SYSTEM_RESET). The board files are the board
layer's `app.conf` and `app.overlay`, then `verdin_imx95.conf` here
(`../common/verdin_imx95.cmake` merges it after `app.conf`; a
`boards/<board>.conf` would be merged before it and lose): the carve-out at
64 MiB for the GL side plus `app.conf`'s 8800 KiB of window memory
(76,120,064 bytes), the board layer's lifetime 600 s and alive window 60 s,
no hold, and the X4 panel off (`CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=n`;
`=y` on the command line asks for it). Stage 1 is the board's own
(`tools/cts/deps-env.sh --build DEQP_WORK --board verdin_imx95`), the tree's
images `tools/cts/imx95-deqp-images.sh` (`tools/cts/README.md`, section 5).

Memory (2026-11-21, rows T6S1R08, T6S4R01 and T6S1R06 of
`mali-gles2-tree.txt`, built with `-DYAKOGL_WERROR=ON`): the RAM footprint
(the AArch64 header's `image_size`) is 200,294,400 bytes (191.0 MiB) of the
256 MiB at 0xd0000000 (`verdin_imx95_mimx9596_a55.dts`, `zephyr,sram`), so
the image ends at 0xdbf04000 and leaves 65 MiB: the T6's image (about
183 MiB) plus the 8800 KiB of window memory. `zephyr.bin` is 12,645,672
bytes, the same for every row (the whole package is linked; only the filter
string differs). The layout as configured holds it; nothing was moved.

**Multisample overlay (`msaa-fbo.conf`).** `deqp/msaa-fbo.conf` sets `CONFIG_YAKOGL_MSAA_FBO=y`, which turns on the yakogl `msaa-fbo` cargo feature (ES 3.0 multisample renderbuffers, `docs/notes/es3-msaa-renderbuffers.md`) in this image. It is opt-in and host-tested only, so no board file selects it. Build with `west build ... -- -DEXTRA_CONF_FILE=msaa-fbo.conf` (several files: `-DEXTRA_CONF_FILE="a.conf;msaa-fbo.conf"`). A back end reports `GL_MAX_SAMPLES` 4 only when its capability is gated on under `msaa-fbo`; without the option every back end reports no multisample FBOs. On the Pi 4 (V3D 4.2) the option works as on the other back ends: the V3D back end (`src/v3d/backend.rs`) reports `GL_MAX_SAMPLES` 4 and draws 4x FBOs, host-tested (`tests/es3_msaa_v3d.rs`) and not yet checked on a board; the V3D 7.1 table of the Pi 5 reports 0 either way. The Verdin i.MX8MP is away, so i.MX8MP / GC7000UL board runs are done on the Armadillo-X2 (same SoC and GPU); a record of such a run must say it was measured on the X2.

## Orange Pi Zero 2W (Mali-G31)

The board has no UART. `boards/orangepi_zero2w.conf` has the image print two
short lines a case (`DEQP_ROW_RECORD`, `src/deqp_log.c`) into a console that
Linux reads from RAM after the reset; `src/zero2w_board.c` feeds the watchdog,
bounds each case and ends the row. `tools/probes/orangepi_zero2w/deqp` has the
build, the driver that runs the tree in rows, and how each end of a row is read.
