<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP against YakoGL on the boards

The OpenGL ES 2.0 and 3.0 conformance suites, run on the boards against
YakoGL, so progress can be measured instead of guessed. On every board it runs
in a Zephyr image (`driver/samples/zephyr/deqp`, one `CONFIG_DEQP_CASE` filter
per image) booted from the bootloader by `tools/board.sh`; the record comes
back on the UART (AM62P, Pi 4) or in the SNVS (i.MX8MP). A board result is
its run record: the run directory `tools/board.sh` writes under `records/`
(on the host, gitignored) and the redacted slice a session commits under
[`log/`](log/README.md). No document holds a copy of a result.

```
tools/cts/
  README.md                    this file
  log/                         the committed board results, one slice per run (log/README.md)
  testdata/                    fixtures of the parsers' self-tests (testdata/README.md)
  wedge_probe/                 the closed GC7000 shader-hang investigation (wedge_probe/README.md)

  deps.toml                    every external dependency: name, path, marker, build, downloads, packages
  deps-env.sh, deps_env.py     the dependency layout as environment lines (ZEPHYR_WS, PCO_SHC, ...); --check, --build
  deps-selftest.sh             host checks of deps.toml and deps-env.sh (a gate row of its own)
  zephyr-modules.sh            the Zephyr module list of a west workspace, for the builds below
  cts-build-zephyr.sh          stage 1: dEQP's sources and libraries for the Zephyr images
  cts-yakogl-zephyr.patch      applied by cts-build-zephyr.sh to its own clone of the CTS
  cts-yakogl-target.patch      the yakogl dEQP target, applied by cts-build.sh (section 1)
  cts-build.sh                 applies that target; also cross-builds the retired Linux binaries
  toolchain-aarch64-bootlin.cmake  cts-build.sh's toolchain file

  am62p-deqp-images.sh         stage 2, AM62P: one image per line of a filter file
  am62p-full-tree.txt          the whole GLES2 tree for the AM62P, 17 images
  am62p-ms4-tree.txt           the AM62P's 18th image: multisample.* on rgba8888d24s8ms4
  am62p-gles3-tree.txt         the dEQP-GLES3 tree for the AM62P, 49 images (section 2e)
  gen-am62p-gles3-tree.py      writes am62p-gles3-tree.txt; --check is a gate row
  am62p-pixel-cases.txt        the AM62P single-case images of the merged PowerVR pixel causes (9 images, gl_test list in its tail)
  imx8mp-env.sh                sourced by the i.MX8MP build scripts: checks their environment
  imx8mp-deqp-stage1.sh        stage 1 for the i.MX8MP (a wrapper of cts-build-zephyr.sh)
  imx8mp-deqp-build.sh         the i.MX8MP image with the 29-entry table
  imx8mp-full-tree.txt         the whole GLES2 tree for the i.MX8MP, 29 entries (its reference run:
                               the slice log/2026-10-03-imx8mp-gles2-29460f96/)
  imx8mp-gltest-build.sh       one gl_test image in the sweep configuration
  deqp-tree-images.sh          stage 2 for a labelled tree table, one image per row (Pi 4, Pi 5, Verdin iMX95, OK3572-C; the NanoPC-T6's one image)
  pi4-deqp-images.sh           stage 2, Pi 4 (deqp-tree-images.sh rpi_4b)
  t6-deqp-images.sh            stage 2, NanoPC-T6 Zephyr: one image per commit (deqp-tree-images.sh nanopc_t6),
                               each row of mali-gles2-tree.txt written into a copy's case slot (mp2-deqp-slot.py)
                               --run: the tree on the board (console from the lease or T6_CONSOLE_CMD, --unattended)
  t6-console-pty.py            T6_CONSOLE_CMD's bytes as a read-only pty for the T6 runner
  imx95-deqp-images.sh         stage 2, Verdin iMX95 Zephyr (deqp-tree-images.sh verdin_imx95/mimx9596/a55, mali-gles2-tree.txt)
  ok3572-deqp-images.sh        stage 2, Forlinx OK3572-C Zephyr (deqp-tree-images.sh ok3572_c, mali-gles2-tree.txt)
  pi4-full-tree.txt            the whole GLES2 tree for the Pi 4, 29 images
  pi4-gles3-tree.txt           the whole GLES3 tree for the Pi 4, 91 images
  check-deqp-images.py         do the image recipes still build what conformance needs (2d)
  check-gles3-tree.py          does a tree table select every mustpass case exactly once

  baseline-tree.txt, cts-baseline.sh     the five-group baseline (section 2)
  common-tree.txt, cts-common.sh         the common set (section 2)
  common-images.sh, common-tally.py      its images and its tally

  gles2-mustpass.txt           the 17165 cases a GLES2 conformance run must pass
  gles3-mustpass.txt           the 42,810 cases of the GLES3 mustpass
  gen-gles3-mustpass.sh        writes gles3-mustpass.txt from a CTS checkout
  deqp-uart-tally.py           a captured console -> per-group tally and names, Lost in capture
  deqp-precision-values.py     a dEQP log (.qpa or console) -> the out-of-bound got/expected values of builtin_functions.precision cases (`deqp-precision-values-selftest.sh`)
  qpa-from-uart.py             a captured console (DEQP_ECHO_QPA) -> .qpa
  cts-images.py                .qpa -> the result, reference and mask PNGs
  cts_resume.py                which cases still have no result, and why
  cts-summary.py               .qpa -> per-group Pass/Fail/NotSupported/Crash
  cts-refusals.py              the compiler's refusals in a host run, bucketed by reason (2b)
  pr-verdict.py                an AM62P serial log -> the partial-render verdict lines per gl_test case (`--expect pr|stop`; `--selftest`, a gate row of its own)
  cts-selftest.sh              host checks of the parsers above on testdata/ (one gate row per check)
  fault-record.py              decodes the A53 fault record a Zephyr sample leaves in DDR
  check-es100-skips.py         the GL_TEST_ES100 skip list, checked against the code
  glmark2-ms.py                a board's glmark2 console log -> per-scene ms a frame table
  host-deqp-run.sh             dEQP on THIS host: compile/link outcomes only (2b)
  deqp-es2-programs.sh         every dEQP-GLES2 program of a host v3d run, deduplicated (2b)
```

`glmark2-ms.py [--cells] <console log>` reads a glmark2-es2 console log of any
of the three board images and prints a Markdown table: one row per scene with
the scene string, upstream's `FrameTime` in ms and the FPS, then the final
score. `--cells` prints only `terrain 178.86 ms (6 FPS), shadow ..., refract
...`, the ms-a-frame cells of a glmark2 result (a board reports ms a frame,
not fps). Exit 0: parsed; 1: a scene line damaged, a scene that started
and printed no result, a ran count that disagrees with the lines, no score, or
(with `--cells`) one of the three scenes without a time; 2: no glmark2 output.
`cts-selftest.sh --check glmark2_ms` runs it on `testdata/glmark2-ms/` (a pass log in
each board's format with its expected table and cells, and one log per exit).

## 0. The dependencies outside the repository

`deps.toml` is the one list of everything the gate and the board tools need
that is not in the repository (the west workspace, the Zephyr SDK, `pco_shc`,
the panfrost tree, glmark2, the firmware header, the boards' dEQP trees, ...).
Each `[[dep]]` has its environment variable (`name`, `aliases`), its `path` in
the layout directory (`tools/cts/deps-env.sh --layout`: connected's
`$CONNECTED_DEPS_DIR` in a farm turn, else `~/.local/share/connected/deps/yakogl`), the `marker` file only a usable tree
has, the `board` it belongs to, a `build` command that makes it from nothing,
the `inputs` that build downloads (url and sha256) and the distribution
`packages` it needs per family. The key list is in the header of `deps.toml`.

- `tools/cts/deps-env.sh --check [board]` is what every host and image is
  judged by: one ok / missing line per entry, exit 1 when one is missing.
- `tools/cts/deps-env.sh [board]` prints the `NAME=value` lines.
- `tools/cts/deps-env.sh --packages apt` prints the packages of all entries;
  `tools/setup-gate-host.sh` installs them with its own base list. An image
  recipe reads the same list at the commit it builds.
- `tools/cts/deps-env.sh --build NAME...` (or `--build-missing [board]`) makes
  entries on a host or an image, on purpose: it fetches the inputs, runs the
  `build` with `$DEPS` set to the layout directory, and checks the marker. It
  never touches an entry that is present. The gate never builds them. To try
  it without touching the host, point `CONNECTED_DEPS_DIR` at an empty directory.
- `tools/env/build-gate-image.sh --pvr-fw-blob <path>` makes a fresh VM into
  the gate's image from these tools alone: `setup-gate-host.sh --install`,
  the firmware header copied into the layout (the one hand step, it is never
  committed), `deps-env.sh --build-missing`, then `deps-env.sh --check`.
- A change that adds a gate row needing an external tree adds its `[[dep]]` in
  the same commit. Without it a host or an image cannot learn from the
  repository what to install and build (PR #1078 needed the `MESA_PAN_TREE`
  entry fixed by hand on every runner). A tree that cannot be rebuilt (the
  firmware header) has no `build` and a `note` saying why.
- `deps-selftest.sh` checks all of this against a fake `deps.toml`.

## 1. Build

The board images: stage 1 is `tools/cts/cts-build-zephyr.sh` (dEQP's sources
and libraries for Zephyr, `WORK=`), stage 2 the per-board image script of
section 2.

`cts-build.sh` has one job that is still used: it applies
`cts-yakogl-target.patch` to the CTS checkout (step 2 below), and
`host-deqp-run.sh` (2b) refuses to run without that target. Its other job,
the cross-build of the Linux aarch64 `deqp-gles2` and `deqp-egl` that the
retired Linux pair ran, has no user now.

```sh
tools/cts/cts-build.sh
```

Needs a VK-GL-CTS checkout (`CTS=<VK-GL-CTS checkout>`; the script's own
default is a personal layout path, so set `CTS=`). The script

1. unpacks the Bootlin `aarch64--glibc--stable-2024.05-1` SDK under
   `build/cts/toolchain/` and relocates it. A pruned copy of that SDK without
   `Scrt1.o` and `crti.o` cannot link an executable. Put a downloaded tarball
   at `build/cts/toolchain/aarch64--glibc--stable-2024.05-1.tar.xz` (or
   `BOOTLIN_TARBALL=`) to build without network;
2. applies `cts-yakogl-target.patch` to the CTS checkout if the target is not
   already there, and leaves it **uncommitted**: the checkout is the user's;
3. builds into `build/cts/aarch64` (gitignored).

### What the target is

`DEQP_TARGET=yakogl` builds `framework/platform/yakogl/tcuYakoGLPlatform.cpp`,
which registers a native display whose `getLegacyNative()` is `EGL_DEFAULT_DISPLAY`
— the only display YakoGL's `eglGetDisplay()` accepts — and **no window and no
pixmap factory**. `eglu::GLContextFactory` turns that into a `NotSupportedError`
for those surface types and falls through to `eglCreatePbufferSurface()`. So the
platform never has to produce a `struct gles_native_window`, which a test process
could not allocate.

Nothing GL or EGL is linked: `libGLESv2.so.2` and `libEGL.so.1` are `dlopen`ed by
SONAME at run time, which is why `BOARD_LIB_DIR` is all the runner needs.

## 2. Run on a board

One image runs one filter; a whole tree runs one image per line of the
board's table (or, on the i.MX8MP, one image with the table and a selector).
`BOARD_HOST=user@host` comes from the environment only; the variables are in
`tools/board.sh`'s header.

- **AM62P** (U-Boot TFTP):

  ```sh
  ZEPHYR_WS=... DEQP_WORK=<stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt <img-dir> <tag> > <img-dir>/build.out
  TREE_IMAGE_DIR=<img-dir> TREE_TAG=<tag> tools/board.sh am62p tree tools/cts/am62p-full-tree.txt <outdir>
  tools/board.sh am62p diff <earlier outdir> <outdir>
  ```

  The tree can start on image 1 while the later ones build (it waits for each
  `img<N> rc=` line in `build.out`). `<tag>` names the image directories
  (`img<N>-<tag>`) and must be the same in both commands: the builder's
  default is the checkout's short hash, board.sh's is empty.
  The multisample.* group needs dEQP's 4x multisampled config, a second image
  (`tools/cts/am62p-ms4-tree.txt`, section 2d); the 17 images of the full tree
  run on the single-sampled config, where those 16 cases are NotSupported.
  A `# image <LABEL>: ... (with CONFIG_PVR_DEQP_MRT4=y)` line builds that row
  with `-DCONFIG_PVR_DEQP_MRT4=y` (four draw buffers; rows PQ1 and PN1 of
  `tools/cts/am62p-pixel-cases.txt`); rows without the marker build as before,
  and `--dry-run` shows the knob as `[CONFIG_PVR_DEQP_MRT4=y]`.
  `PVR_DEQP_MRT4=1` in the environment gives every row of the run the knob, as if
  each carried the marker (unset or 0: only the marked rows).
- **i.MX8M Plus**: section 2c.
- **Raspberry Pi 4**: section 5.

**ES 3.0 gl_test cases.** An ES 3.0 gl_test image needs `CONFIG_GL_TEST_CASES` for `gl_test`; `tools/cts/common-images.sh --cases 202,203 am62p ...` sets `CONFIG_GL_TEST_CASES` for the gl_test row (the Pi 4's `CONFIG_V3D_GL_TEST_CASE` for one case, `CONFIG_V3D_GL_TEST_CASES` for a list; `--pipe` adds `-pipe` to the compile; use a new `<img-dir>` when the case list changes, a build directory made with other arguments is refused). The expected readings are in the cases themselves (`driver/tools/pvrlab/gl_test.c`): 196 `occl` q0 to q4 `available 1` with 0, 1, 0, 1, 1; 202 `blitconv` 12 / 12; 203 `tfcap` 9 / 9; 204 `srgb` 8 / 8; 205 `mappbo` 15 / 15. Each skips by name in an ES 2.0 context.

**gl_test record to slice.** `python3 -I tools/cts/am62p-gltest-slice.py --commit <sha40> [--cases 196-205] records/am62p/<YYYYMMDD-HHMM>-<name>-<sha8>` writes `tools/cts/log/<date>-am62p-gltest-<sha8>/` (`slice.txt`, `cases.tsv`, the redacted `GT.console.txt`), the cases judged as `am62p-gltest-es3-verdicts.py` does; it refuses a record of another build, a case of the range with no trace in the console, and an existing slice. Then `python3 -I tools/cts/slices.py check <dir>`. Its self-test is `selftest_am62p_gltest_slice.sh`.

Board rules for every run: one GL client per board (check that the board is idle first); images only from commits on origin/main, built from a detached checkout (section 2d), with the commit recorded beside each result; `BOARD_BOOT=uboot-mmc` on the two Verdins, tryboot (board.sh's default) on the Pi 4. The ES 2.0 sign-off runs are one command each, `tools/cts/board-stage.sh <board> common|deqp` (and `am62p ms4`, `am62p gles3`; for the Armadillo-X2 `x2 common|deqp|gles3` build the images only; for the STM32MP257F-DK `stm32mp257f-dk common|deqp` build the gl_test and the dEQP-GLES2 tree images only); that script's header names the environment.

### The baseline: five groups, one command per board

`tools/cts/baseline-tree.txt` holds the five groups that say whether a board
is worth measuring further, one image each: `info` (6 mustpass cases),
`prerequisite` (3), `negative_api` (246), `state_query` (396) and
`shaders.functions` (256), labelled BI, BP, BN, BQ and BF. The same table
runs on all three boards:

```sh
tools/cts/cts-baseline.sh <am62p|pi4|imx8mp> build <img-dir>        # the board's own builder
tools/cts/cts-baseline.sh <am62p|pi4|imx8mp> run <img-dir> <outdir> [<earlier outdir>]
```

`build` calls `am62p-deqp-images.sh` (which names a labelled row's directory
by its label), `pi4-deqp-images.sh`, or `imx8mp-deqp-build.sh --table` (one
image, the rows by selector), each with its usual environment. `run` is
`tools/board.sh <board> tree` on the table: from the bootloader, resumable, a
tally per group from the records (passed, failed, not supported), and with an
earlier baseline's outdir the per-case diff. `--dry-run` before the board
prints every command and does nothing. The baseline is the full-tree method
with a five-row table, not a second runner; `tools/board/selftest/tree_selftest.sh`
checks the three boards' dry runs.

### The common set: two images, one command per board

Before anything else, every board runs the common set
(`tools/cts/common-tree.txt`, driver/docs/one-method.md): glmark2 (GM) and
gl_test with the sample's default case list (GT), one image each, from the
bootloader. Tests and benchmarks only: the Slint demo is kept working but is
no row (the user's decision of 2026-10-19; until then the set also held two
Slint rows, SO and SV, and the AGL cluster sample, CL, since removed).

```sh
tools/cts/cts-common.sh <am62p|pi4|imx8mp> build <img-dir>
tools/cts/cts-common.sh <am62p|pi4|imx8mp> run <img-dir> <outdir> [<earlier outdir>]
tools/cts/cts-common.sh <am62p|pi4|imx8mp> tally <outdir> [<earlier outdir>]
```

`build` is `tools/cts/common-images.sh` (its header has the environment:
`ZEPHYR_WS`, `GLMARK2_SRC` and the AM62P firmware header); it gives every
image its board's watchdog self-arm and reports an image without the arm line
as `rc=no_marker`. `run` is
`tools/board.sh <board> tree` on the table, then `tools/cts/common-tally.py`:
per row the record words, board.sh's verdict recomputed from the files, the
glmark2 score with its failed and unsupported scenes and, from the GM run's
`console.txt` (the AM62P and the Pi 4), a per-scene verdict: the lines of the
`GLMARK2_BAD_LINES` table at the top of the script (a GL error, an incomplete
texture sampled, a refused or unrecorded draw, out of GPU memory, a refused
tiled copy; each row cites the RESULTS.md section, at 275bb1519, that found it) are given to their scene by
the next scene's result line (the sample's `glmark2-mem: entry N before
setup|end:` lines carry no scene name; a console without any such line gets the
remark "no glmark2-mem lines"), and the cell reads `amber` with each scene and its line counts
when one has any and the verdict is done, `failed` when the verdict is, else
`green` (`green (record only)` on the i.MX8MP, which has no console; amber
does not change the exit status), gl_test's passed of run with the failing case
numbers (on the i.MX8MP only the
first: its CASE record carries no more), the GPU resets with their source
(`resets (record) N` when the record carries a count, `resets (console count) N`
from board.sh's count of the console's recovery lines, else `resets absent`) and the image's sha256
and build ids; with an earlier common run, the row-by-row diff (for the GM row
also the cell and each scene's changed line counts). `--dry-run`
prints every command and does nothing. `common-tally.py --self-test` runs in
`tools/check.sh` (it replays the `glmark2-*.txt`
console snippets in `tools/cts/testdata`; `cts-selftest.sh --check gm_row` runs the
GM row and its diff through the command line);
`tools/board/selftest/tree_selftest.sh` checks the three boards' dry runs.

Speed is read per scene, in ms per frame, from same-board glmark2 runs, never
from a demo's fps. Two modes of `common-tally.py` do it; they judge nothing and
exit 0 (2 when a console has no scene line). `SRC` is a glmark2 console file or
a run directory (its `console.txt`):

    tools/cts/common-tally.py --gm-table SRC
    tools/cts/common-tally.py --gm-diff A B

`--gm-table` prints one row per scene (name with options, FPS, ms/frame, `ms
from`) read from the scene's result line, then, where the console has the
`glmark2-frame:` line, the GL-call time per frame (`gl ms`) and the `end waited
for in N of N` counts; then the score. ms/frame is glmark2's own `FrameTime`
(three decimals) when the line prints it, and 1000 / FPS only when it does not
(the FPS is an integer: refract at FPS 3 is 1000 / 3 = 333.33 but its
FrameTime is 403.8 ms). `ms from` says which was used, `FrameTime` or
`1000/FPS`, and the last line counts both. A scene that set up failed or is
unsupported has `-`. A scene run twice is `name #2`.

glmark2 prints `<scene info>:` when a scene starts and ` FPS: n FrameTime: x
ms` when it ends, so everything the scene prints in between (the driver's
lines, GL errors) sits between the two and the result line has no scene in
front of it. The parser names such a line by, in this order, the
`glmark2-mem: entry N <info>: before setup` line that opened the scene, the
`glmark2-frame:` line right after the result line (it has the full info), or
the header line before it cut at the first part that is not an option (the
last way loses nothing but a trailing option that holds no `=`). Until
2026-10-18 only a result line with its scene was read: five scenes (use-vbo=false,
gouraud, blinn-phong-inf, terrain, shadow) were missing from 28 of 33.

`--gm-diff` takes two consoles of the same board, A the earlier. Per scene it
prints the ms/frame of A and B, the delta in ms and in % (B against A,
positive is slower) and `*` when the scene moved more than 5%; a scene with no
FPS in one run or present in one run only is named so, and a row whose A or B
ms is 1000 / FPS says `(A: 1000/FPS)` or `(B: 1000/FPS)`. The last lines count
the scenes from FrameTime and from 1000 / FPS in each run, then give the score
of each run and its change. Examples, on fixtures:
`common-tally.py --gm-diff tools/cts/testdata/glmark2-speed-a.txt
tools/cts/testdata/glmark2-speed-b.txt` (`cts-selftest.sh --check gm_speed`) and
`glmark2-speed-late-{a,b}.txt`, the shape of a real console: FPS lines after
other lines, refract with FPS 3 and FrameTime 403.8, a scene with no
FrameTime.

### Resuming an interrupted common set

`tools/cts/board-stage.sh <board> common` can be run again at the same commit
and picks up where it stopped, with no hand cleanup. `common-images.sh` writes
`<img-dir>/<LABEL>/.complete` (HEAD, the image's sha256, the build ids) as the
last step of a good build. A directory with the marker, the same HEAD and an
image that still matches its sha256 is reused (the row's `.built` line is
written again, nothing is built); a directory without the marker is an
interrupted build and is deleted and rebuilt; a marked directory from another
commit, or whose image changed, is refused (`rc=exists`) as before. On the
two Verdins, `board-stage.sh` also removes any `once-*.bin` that a killed run
left in the board's stage directory and says so in one line. Rows with a
finished record stay skipped (`board.sh tree`).

### What `board-stage.sh` requires per board

`board-stage.sh` checks the dependency layout (`deps-env.sh --check`) but
stops only for the entries the board and the set read. An entry that is
missing and not in the list below is ignored: the shader compilers and Mesa
trees (`PCO_SHC`, `MESA_PAN_TREE`, `GLSLANG`, `GLSL2USC_CACHE`) and
`HAL_NXP_DIR` belong to the gate, and no image is built with them. A missing
entry in the list stops the run (exit 2) with the same message as before.

| Set | Required entries |
| --- | --- |
| every image | `ZEPHYR_WS`, `WEST_VENV`, `ZEPHYR_SDK_INSTALL_DIR` |
| `common` (add) | `GLMARK2_SRC` |
| `am62p` (add) | `PVR_FW_BLOB` |
| `imx8mp` (add) | `IMX8MP_OUT` |
| `deqp`, `ms4` (add) | `DEQP_WORK` (am62p, pi4), `DEQP_STAGE1` (imx8mp, x2) |
| `x2 common` | the three of every image and `IMX8MP_OUT`; no `GLMARK2_SRC` (it builds the gl_test image alone) |
| `x2 deqp` | the three of every image, `IMX8MP_OUT` and `DEQP_STAGE1` |
| `stm32mp257f-dk common` | the three of every image; no `IMX8MP_OUT`, no `GLMARK2_SRC` |
| `stm32mp257f-dk deqp` | the three of every image; no `IMX8MP_OUT`, no `DEQP_STAGE1`: its stage 1 is the DK's own, `DEQP_STAGE1_DK` (no `deps.toml` entry), which the stage checks itself (exit 2 when missing) |
| `x2 gles3` | the three of every image and `IMX8MP_OUT`; no `DEQP_STAGE1`: its stage 1 is the gles3 one, `DEQP_STAGE1_GLES3` (default `$IMX8MP_OUT/deqp-stage1-gles3`, not a `deps.toml` entry), which the stage checks itself (exit 2 when missing) |

When the X2 console reaches a lent task machine only through the lease's console tool, the runner's per-entry `console.txt` can hold parts of its neighbours. `tools/cts/x2-console-split.py <capture> <record-dir>` rebuilds each entry's `console.txt` from one continuous capture (cut at the `sysrq: Trigger a crash` jump lines, matched to the runs by `deqp: selector N`; it refuses on a count or selector mismatch and leaves `meta.txt`, `snvs.txt` and `kexec.log` alone). Its self-test is `tools/cts/x2-console-split-selftest.sh`.

`tools/cts/x2-es2-slice.py --commit <40-hex> RECORD_DIR...` writes (or extends) the Armadillo-X2 ES 2.0 regression slice, one `tools/cts/log/<date>-x2-es2-<sha8>/` filled by several sessions' redacted records of one commit; it refuses a wrong commit, a duplicate entry and a planted address, and a refusal writes nothing. Its self-test is `tools/cts/x2-es2-slice-selftest.sh`.

`board-stage.sh x2` takes the sets `common`, `deqp` and `gles3`. `x2 ms4` is
refused with exit 2 (the 4x multisample tree is the AM62P's), as is any other
board or set name (the usage line); `imx8mp gles3` and `pi4 gles3` stay
refused too. `tools/cts/board-stage.sh x2 gles3` checks the gles3 stage 1
(`libdeqp-gles3-package.a` under `$DEQP_STAGE1_GLES3/build/modules/gles3/`;
exit 2 when it is missing), then runs `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-<sha8> 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt` and writes the image to
`$IMX8MP_OUT/x2/es3-<sha8>/zephyr/zephyr.bin` (the build log is
`$IMX8MP_OUT/x2/es3-<sha8>.log`; a failed build exits 1). The x2 stage runs no
board command,
so it reads no `BOARD_HOST` and no `BOARD_UART` and needs no lease. Its dry
run (`BOARD_STAGE_DRY_RUN=1`) names the set's output before the layout is read
and needs none of the entries above.

`board-stage.sh stm32mp257f-dk common` (the name `tools/board-stm32mp2.sh`
prints) is build only as well: `west build` of `driver/samples/zephyr/gl_test`
for `stm32mp257f_dk/stm32mp257fxx/a35` (`-DYAKOGL_WERROR=ON`, case 1 alone),
the image at `build/common/stm32mp257f-dk-<sha8>/zephyr/zephyr.bin`, checked
for the `gc_wdog_arm: armed` marker the runner requires. It reads no
`BOARD_HOST` or `BOARD_UART`; running the image is `tools/board-stm32mp2.sh
run`. `stm32mp257f-dk ms4|gles3` are refused (exit 2).

`board-stage.sh stm32mp257f-dk deqp` builds the whole dEQP-GLES2 table
(`tools/cts/imx8mp-full-tree.txt`, 29 rows, one image as for x2) with
`driver/samples/zephyr/deqp` for the same board, from the DK's own stage 1
(`-mcpu=cortex-a35`, `driver/samples/zephyr/deqp/README.md`) named by
`DEQP_STAGE1_DK`; the image is `build/deqp/stm32mp257f-dk-<sha8>/zephyr/zephyr.bin`
(log: the same name with `.log`). It then holds the image to the runner's
limits and stops with exit 2, naming the one it breaks, when `zephyr.bin`
exceeds 34 MiB (bootfs's free space) or the allocated sections (`readelf` of
`zephyr.elf`) leave `0xa0000000..0xb0000000`. It runs nothing on the board;
`tools/board-stm32mp2.sh run` does, with `RUN_BOUND=600` or more.

The list is `needed_deps` in `board-stage.sh`; `images-selftest.sh` checks
both directions against the real `deps.toml`, and against what the builders
read: every `deps.toml` entry (`${NAME`) that `cts-common.sh`,
`common-images.sh`, `zephyr-modules.sh`, `*-deqp-images.sh`,
`cts-build-zephyr.sh` or an `imx8mp-*.sh` script reads must be in some row
of the table; a builder that
starts to read another tree adds it to `needed_deps` in the same commit, and
a new builder joins the `builders` list of the self-test (which plants such
a read in a scratch copy to show the guard fires). The Pi 4 uses
`MESA_V3D_TREE` in no stage; it is not a `deps.toml` entry, so it has no
row.

### The Armadillo-X2 images

The X2 (`armadillo_x2/mimx8ml8/a53`, the i.MX8MP SoC and GPU of the Verdin)
is built by the same scripts with `IMX8MP_BOARD=x2` (`imx8mp-env.sh`). Its
images go to `$IMX8MP_OUT/x2/<name>`, never into the Verdin's directory. Both
images get `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the marker `gc_wdog_arm: armed`
that `tools/board.sh x2 run` requires); `WDOG_SELF_ARM=0` turns it off.

    IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh gltest-<sha8> 0
      -> $IMX8MP_OUT/x2/gltest-<sha8>/zephyr/zephyr.bin
    IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh deqp-<sha8> 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt
      -> $IMX8MP_OUT/x2/deqp-<sha8>/zephyr/zephyr.bin
    IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-<sha8> 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
      -> $IMX8MP_OUT/x2/es3-<sha8>/zephyr/zephyr.bin

The dEQP-GLES2 build needs `DEQP_STAGE1` (stage 1 of `imx8mp-deqp-stage1.sh`,
shared with the Verdin). The dEQP-GLES3 build (the whole GLES3 mustpass in
the 133 rows of `imx8mp-gles3-tree.txt`) needs the gles3 stage 1 of
`imx8mp-deqp-stage1.sh gles3`, `DEQP_STAGE1_GLES3` (default
`$IMX8MP_OUT/deqp-stage1-gles3`, also shared with the Verdin). The console is UART2 from the sample's board
configuration, so `IMX8MP_CONSOLE=1` is refused. `DRYRUN=1` prints the west
command and builds nothing.

`tools/cts/board-stage.sh x2 common`, `x2 deqp` and `x2 gles3` run exactly
those three commands for HEAD (`<sha8>` is HEAD's abbreviated hash);
`BOARD_STAGE_DRY_RUN=1` prints them and builds nothing. `x2 common` builds
the gl_test image alone (the glmark2 X2 image is built with west, see
`driver/samples/zephyr/glmark2/boards/armadillo_x2_mimx8ml8_a53.conf`).
`x2 gles3` stops with exit 2 before the build when the gles3 stage 1 is missing
(`$DEQP_STAGE1_GLES3/build/modules/gles3/libdeqp-gles3-package.a`). The x2
stage builds only: it runs no board command, takes no lease, and reads no
`BOARD_HOST` or `BOARD_UART`. `x2 ms4` is refused (exit 2).

Running an image is `tools/board.sh x2 run` (one image) or
`TREE_IMAGE=<image> tools/board.sh x2 tree <table> <dir>` (a table image,
with the table it was built from: `imx8mp-full-tree.txt` or
`imx8mp-gles3-tree.txt`); see "The
Armadillo-X2" in `driver/tools/kexec-zephyr/README.md`.

### The glmark2 picture

A score says how fast a scene ran, not that it drew the right picture. The
glmark2 image prints a `glmark2-picture:` line per scene (probes, crc16, mean,
black; `driver/docs/glmark2.md`, "The picture value"), and the tally judges
it against `tools/cts/glmark2-pictures.txt`, one line per scene and column:

    <column> | <scene info string> | <the text after "glmark2-picture: <scene>: ">

The column is the board (`am62p`, `pi4`, `imx8mp`) the run was made on, or
`host`. A GM row is judged against the column of its board; each scene is:

- `match`: every probe's R, G, B and the mean's R, G, B are within the
  table's `tolerance` (8 levels, as the Slint probes allow a few levels of
  rounding between GPUs) of the reference, and the size is the same. `crc16`
  is informational: a differing crc16 is named, never judged.
- `mismatch`: a probe or the mean is further off, or the size differs.
- `black`: all black where the reference is not (a lost picture).
- `absent`: the readback failed (the value starts with `absent`:
  `glmark2-picture: <scene>: absent ...`).
- `unreadable`: the line has a value that does not parse (one character
  too many or too few, a console that lost a character). The row prints the
  first 80 characters of the value as it stands in the console; read the
  line itself (`grep -a glmark2-picture console.txt | cat -A`). It is not a
  failed readback.
- `no reference`: the board's column has no line for the scene.

The cell: `black` makes it `failed`; `mismatch`, `absent`, `unreadable` and `no reference`
make it `amber` (the verdict stays `done`, so the exit status is 0); all
`match` leaves it as the known-bad lines made it. A console with no picture
line (an image from before the picture value) is not judged on pictures. The
row prints a summary and each scene that is not a plain match; `--prev`
names a scene whose state changed.

    tools/cts/common-tally.py --gm-pictures SRC COLUMN [--table FILE]
    tools/cts/common-tally.py --gm-picture-lines SRC COLUMN

`--gm-pictures` judges one console against a column (exit 1 unless every
scene matches, 2 with no picture line) and prints a line per scene, a match
too ("picture match (crc16 X, as the reference)" when the crc16 is the
reference's), so its scene lines add up to the summary's scenes count.
`--gm-picture-lines` prints the
console's pictures as table lines for COLUMN: a board session runs it on a
console whose pictures were looked at, and adds the lines to the table. Never
copy a column from another board: a board's reference is its own run.

The `host` column is what the host harness (`tools/hostharness/glmark2`)
prints: it draws nothing, so every scene is black with the crc16 of an
all-zero grid. It checks the parser and the table; no board is judged
against it. Fixtures: `testdata/glmark2-picture-{match,mismatch,black,absent,unreadable}.txt`
against `testdata/glmark2-pictures-test.txt` (`cts-selftest.sh --check gm_pictures`;
`COMMON_TALLY_PICTURES` names another table).

#### The i.MX8MP pages

The i.MX8MP has no console. `tools/board.sh imx8mp gm <image> <outdir>
fps|pictures` runs the page boots and `gm-lines <outdir>` decodes them
into `<outdir>/glmark2-pages.txt`: console-style lines (`driver/docs/glmark2.md`,
"Per scene without a console"; design `docs/notes/imx8mp-gm-record.md`). The
tally reads that file:

- **The GM row**, when it has no `console.txt` and a `glmark2-pages.txt` is in
  its run directory or the directory that holds it (a tree's outdir), takes
  the speed and the pictures from it. The cell is `green (record and pages)`,
  or `amber` / `failed` by the pictures as for a console; the known-bad lines
  (GL error, incomplete texture, refusals) are not in the record, so the
  per-scene known-bad verdict is not given and the row says so. A console, if
  there is one, wins.
- **`--gm-table`, `--gm-diff`, `--gm-pictures`, `--gm-picture-lines`** take the
  file as they take a console. ms/frame is 1000 / the integer FPS (`ms from`
  says `1000/FPS` on every row): the file's `FrameTime` is derived from the same
  integer, which glmark2 rounds up, so it is not glmark2's own. A diff of a
  pages file against a console marks the rows `(A: 1000/FPS)`.
- **What the record drops is `not in record`, never a failure**: `FrameTime`,
  the `glmark2-frame:` means (the `gl ms` and `end waited` cells of the table),
  the `glmark2-mem:` lines, the GL error lines, the score of a page run (the
  GLMARK2 record has the full run's), and in a picture the alpha and the low
  bits of each probe channel (RGB565; a step is 8 in R and B, 4 in G, inside the
  table's tolerance 8). A scene whose P0 or P1 page was not run has
  `absent (page P0 of scene N missing)` in the file: the tally calls its picture
  `not in record` (counted, listed, no amber); a failed readback is still
  `absent`.

Fixture: `testdata/imx8mp-pages/` (`glmark2-pages.txt` is `board.sh gm-lines`
run on the 18 synthetic page runs of `driver/rust/tests/gm-record/runs`, byte
for byte `driver/rust/tests/gm-record/glmark2-pages.txt`; a GM run directory
with a synthetic record and a `tree.txt` beside it);
`cts-selftest.sh --check gm_pages`.

The board images compile shaders in the image (the online compiler) or look
them up in the offline table.

Running the pages: build the GM image as the common set does (`tools/cts/common-images.sh imx8mp`) and run the full common set first (score, scene counts and GL error counters come from it). Then `tools/board.sh imx8mp gm <GM image> <common outdir> pictures` (66 boots, about 1.9 h; `fps` is 11 boots, 23 min; resumable by rerunning; `GM_ROWS=22` runs one scene). The `gm` verb ends with `gm-lines`, which writes and prints `<outdir>/glmark2-pages.txt`; its first line names every missing page: rerun those (`GM_ROWS`), then `tools/board.sh imx8mp gm-lines <outdir>`. `common-tally.py --gm-table <outdir>/glmark2-pages.txt` gives the per-scene ms/frame; `--gm-picture-lines <outdir>/glmark2-pages.txt imx8mp` prints the column lines. An A/B of the screen buffers needs only `fps`.
- A killed `gm` run leaves a `once-*.bin` in the board's stage directory that must be removed (as `board-stage.sh` does, or `board.sh imx8mp disarm`) before the runner proceeds. Background tasks need a timeout of at least 7200000 ms for the 66 boots.
- Caveats: the probes are RGB565 floors (alpha `00`), so the `imx8mp` column must come from this board's pages; a `mismatch` off by exactly 16 between two runs of the same image is two 565 steps, not noise. Each page runs its scenes first in a fresh boot, so compare page FPS with page FPS, not with the full run's score (the warm-up difference between a cut list and the full run is not measured). A page run's own GLMARK2 record is replaced by the page (its score and GL error counters are not read). A scene that sets up but draws no frame is stored with fps 0 (the decode prints `FPS: 0`, the tally gives it no ms/frame).

### Seeing the pixels behind a failure

`Got faulty pixels` is not something to reason about from a case name. Build
one image for a small slice with `CONFIG_DEQP_ECHO_QPA=y`, run it, and rebuild
the log from the console:

```sh
tools/cts/qpa-from-uart.py <run dir>/console.txt slice.qpa
tools/cts/cts-images.py --out images slice.qpa
```

That writes `<case>/Images.TestImage.png`, `Images.ReferenceImage.png` and
`Images.DifferenceMask.png` per failing case. The images take seconds each at
the console's baud rate: a slice, never a suite.

## 2b. On the host, without a board

```sh
tools/cts/host-deqp-run.sh                   # the whole mustpass list
tools/cts/host-deqp-run.sh shaders.struct    # cases whose name contains this
GPU=powervr tools/cts/host-deqp-run.sh       # the PowerVR's online back end
GPU=v3d tools/cts/host-deqp-run.sh           # the V3D's online back end
```

Builds deqp-gles2 for the host (`build/host-deqp/deqp`, once) and the library
with the linux OSAL, the GC7000 back end and the online compiler
(`build/host-deqp/lib`; with `GPU=powervr` the PowerVR's back end, in
`build/host-deqp/lib-powervr`, and the run in `run-<commit>-powervr`), then
runs the list in fresh processes of 100 cases.
The linux OSAL keeps the command stream instead of executing it, so **every
read-back is black and no render verdict from this run is ever quoted**. What
is real is each case's compile and link outcome with our info log;
`cts-refusals.py` buckets the refusals, separating gaps (cases dEQP failed)
from correct refusals (negative cases it passed). The script prints how many
cases began against how many were asked for, and each chunk's exit status: a
134 is a panic that cost that chunk. Label every number from it HOST-ONLY.

`GPU` is `vivante` (the default), `powervr` or `v3d` (`build/host-deqp/lib-v3d`,
the run in `run-<commit>-v3d`; the script exports
`YAKOGL_V3D_TILED_COPIES_BYTES=16777216` unless the caller set it, as the Pi 4
image does). The whole gles3 mustpass on all three: `ab43a20c5:docs/es3-host-run.md`.
`MODULE=gles3` runs dEQP-GLES3 instead: it builds `deqp-gles3` in
its own directory, links a library that reports ES 3.0
(`YAKOGL_REPORT_ES2=OFF`), and runs the union of the checkout's
`android/cts/main/gles3-main-*.txt`. The argument is a substring filter on
case names, never a command.

`MODULE=gles3 GPU=powervr` also builds the library with `-DYAKOGL_MSAA_FBO=ON` (the crate's `msaa-fbo`, as the AM62P image sets it); no other GPU or module gets it, and a caller's own `-DYAKOGL_MSAA_FBO=` in `LIB_CMAKE_ARGS` wins.

```sh
export CTS=<VK-GL-CTS>                                   # checked out at 93bca01, the revision the board records use
python3 $CTS/external/fetch_sources.py                   # once per checkout
git -C $CTS apply $PWD/tools/cts/cts-yakogl-target.patch # or tools/cts/cts-build.sh, which applies it
tools/cts/host-deqp-run.sh info                          # gles2
MODULE=gles3 tools/cts/host-deqp-run.sh dEQP-GLES3.info. # gles3
```

| module | deqp build dir | library dir | run dir |
|---|---|---|---|
| gles2 | `build/host-deqp/deqp` | `build/host-deqp/lib` (`lib-powervr`, `lib-v3d`) | `build/host-deqp/run-<commit>` (`-powervr`, `-v3d`) |
| gles3 | `build/host-deqp/deqp-gles3` | `build/host-deqp/lib-es3` (`lib-powervr-es3`, `lib-v3d-es3`) | `build/host-deqp/run-<commit>-gles3` (`-powervr-gles3`, `-v3d-gles3`) |

A run removes and recreates its run directory, so two runs of the same module
and commit at once need their own `OUT=`. On 2026-10-08 the gles3 `info`
cases reported `OpenGL ES 3.0 YakoGL` and `OpenGL ES GLSL ES 3.00`
(HOST-ONLY).

`tools/cts/host-deqp-compare-selftest.sh` checks `--compare-only` on hand-written fake run directories (indented and unindented `<Result` lines, an empty side refused); no build, no dEQP.

**Extra cargo features.** `EXTRA_FEATURES='a,b' tools/cts/host-deqp-run.sh ...`
appends those features to the ones the CMake options give (it is
`-DYAKOGL_EXTRA_FEATURES=a,b`, a `LIB_CMAKE_ARGS` entry: its own library
directory `lib-<gpu>[-es3]-x<cksum>`, the same suffix on the default run
directory, and `lib-cmake-args=` in `$OUT/commit`). Unset, the run is unchanged.
Check the feature on cargo's line in `build/host-deqp/lib-*-build.log`. For
example `GPU=powervr EXTRA_FEATURES=pvr-instance-divisor`.

### Every dEQP-GLES2 program as a corpus: `deqp-es2-programs.sh`

```sh
tools/cts/deqp-es2-programs.sh                     # build, run the mustpass, extract
tools/cts/deqp-es2-programs.sh --stage extract --out DIR   # extract again from DIR/run
```

The C++-generated dEQP-GLES2 shaders (shaders.random, operator, loops,
uniform_api, ...) are not in the `.test` library; only a deqp-gles2 run logs
them. This runs the whole `gles2-mustpass.txt` against the V3D 4.2 library
(`host-deqp-run.sh --gpu=v3d`, its `--build-only` first) with shader sources
logged, and `deqp-es2-programs.py` writes `OUT/index.tsv` (id, first case,
cases, 4.2 outcome, first refusal line), `OUT/programs/<id>.vert/.frag`,
`OUT/cases-without-program.txt` and `OUT/commit`. The id is the first 16 hex
digits of sha256(vs NUL fs), so it is stable across runs. The text is dEQP's
output and is not committed. `deqp-es2-programs-selftest.sh` checks the
extract over `testdata/deqp-es2-programs/`.

### The HOST-ONLY tip table and not-pass list: `host-gles3-tally.py`

```sh
python3 -I tools/cts/host-gles3-tally.py --part docs/es3/host-gles3-part-v3d.tsv <run dir>   # one GPU's run, as a text file
python3 -I tools/cts/host-gles3-tally.py --merge <part> <part> <part> \
    --owners docs/es3/host-gles3-owners.tsv \
    --tip docs/es3/host-gles3-tip.tsv --notpass docs/es3/host-gles3-notpass.tsv
python3 -I tools/cts/host-gles3-tally.py --apply-owners <not-pass list or part> docs/es3/host-gles3-owners.tsv --out <file>
python3 -I tools/cts/host-gles3-tally.py --check-owned <not-pass list or part>
python3 -I tools/cts/host-gles3-tally.py --selftest
```

The script's docstring has the formats. The not-pass list holds the counting
verdicts only (refusals, wrong GL errors, crashes, compile failures), and its
last two columns, `rc` and `owner`, come from owner rules: `--owners RULES`
(repeatable) fills them while merging, and `--apply-owners NOTPASS RULES...
--out FILE` fills them in a list or part file already written (rc and owner
are replaced, so a second triage needs no clean copy). The rules file
`docs/es3/host-gles3-owners.tsv` begins with the header
`# host-gles3-owners: gpu<TAB>case_re<TAB>message_re<TAB>rc<TAB>owner<TAB>note`;
each rule is a gpu (`powervr`, `v3d`, `vivante` or `*`), two Python
`re.search` patterns over the case and the message (empty: anything), the rc
(`RC1`..`RC18` of `docs/es3-cts-failures.md`, `G7`, `new`, or `allowed` for a
NotSupported row the ES 3.0 mustpass permits), the owner and a note. An owner is a plan or issue
reference `#<n>` or `#<n>/#<m>` (any number), `host-artefact` (the cause is only
the Linux OSAL's missing command stream, written down in `docs/notes/`),
`issue:<slug>` (slug `[a-z0-9-]+`: a new GitHub issue drafted in a report,
before it has a number), `unowned`, or `none`, which goes with `allowed` and
only with it. `--check-owned NOTPASS` exits 1, listing gpu/rc/message counts,
if a row of a written list is `unowned` or owned by a closed plan (#335, #355,
#354, #359, #360, #361, #364); otherwise it exits 0 and prints the row count
by owner. Lines starting with `#` are comments. The
first matching rule wins, so the specific ones go first. A row that no rule
matches is printed on stderr, and the run exits 1 without writing anything.

### The multisample groups, per `GPU=`, without and with `msaa-fbo`

The three groups the multisample renderbuffer work moves
(`docs/notes/es3-msaa-renderbuffers.md` (d)) are one filter each. `MODULE=gles3`
is required; the filter is a substring of the case name. A run removes its
`OUT`, so each run gets its own:

```sh
export CTS=<VK-GL-CTS> MODULE=gles3
for GPU in vivante powervr v3d; do
  for G in fbo.msaa. multisample.fbo_max_samples. rasterization.fbo.rbo_multisample_max.; do
    GPU=$GPU OUT=$PWD/build/host-deqp/msaa-$GPU-off-${G%.} \
      tools/cts/host-deqp-run.sh "dEQP-GLES3.functional.$G"
  done
done
```

This is the **without** arm: the library as it builds today (`msaa-fbo` off,
`GL_MAX_SAMPLES` 1).

**With `msaa-fbo`.** The feature reaches the host library through the CMake
option `YAKOGL_MSAA_FBO` (`CMakeLists.txt`, `capi/yakogl_capi.cmake`, OFF by
default), which the script takes as a library option
(`--lib-cmake-arg=`, or `LIB_CMAKE_ARGS`; `EXTRA_FEATURES=msaa-fbo` gives the
same library under another key):

```sh
GPU=v3d OUT=$PWD/build/host-deqp/msaa-v3d-on-fbo.msaa \
  tools/cts/host-deqp-run.sh --lib-cmake-arg=-DYAKOGL_MSAA_FBO=ON \
  dEQP-GLES3.functional.fbo.msaa.
```

A run with a library option builds its own library directory
(`build/host-deqp/lib[-powervr|-v3d]-es3-x<cksum>`), so the with arm never
changes the library of a without run and nothing has to be set back.
`OUT/commit` records the option (`lib-cmake-args=-DYAKOGL_MSAA_FBO=ON`), and
the library directory's `CMakeCache.txt` has `YAKOGL_MSAA_FBO:BOOL=ON`.
`--compare=<the without run's OUT>` prints each case whose status moved.
All three back ends (`vivante`, `powervr`, `v3d`) report `GL_MAX_SAMPLES` 4
with it.

**Reading the counts.** Each run ends with `OUT/summary.txt`: the per-group
table (Pass, Fail, NotSupported, ... per case group, `--by-group 3`) and the
failures by message; `OUT/failures.tsv` lists each failing case. A move from
NotSupported or Fail to Pass is a status move, not a render verdict. Every
count is **HOST-ONLY** (the linux OSAL reads black): record it in
`docs/notes/es3-msaa-renderbuffers.md`, never as a board result.

**Mesa's V3D 7.1 counts for the .test library.** `V3D_SHC=<v3d_shc>
tools/cts/es2lib-ref71.sh` runs Mesa's `v3d_shc --device 71` over every
expect-pass GLES2 program of `data/gles2/shaders/*.test` (the set
`tools/es100_oracle.py`'s `programs_of()` yields; the test files from
`--cts`, `$DEQP_GLES2_TEST_DIR` or `$CONNECTED_DEPS_DIR/VK-GL-CTS-gles2-data`)
and writes `tools/shaders/deqp_es2_lib_counts_71.tsv` (names, instruction,
thread and uniform counts, never shader text). Without `V3D_SHC` it exits 3
with `gap: V3D_SHC`. The header of the script has the columns.

## 2c. The whole tree on the Verdin i.MX8M Plus, one image

The i.MX8MP has no UART, so its tree is one dEQP image that carries the
29-entry table (`imx8mp-deqp-build.sh --table tools/cts/imx8mp-full-tree.txt`).
`tools/board.sh imx8mp tree` boots it once per entry with the selector in SNVS
word 1, decodes each SNVS record, reads the failing names from the DEQP_FAILS
pages, and writes `results.tsv` (one line per entry: index, filter, begun,
passed, failed, notsup, other, noresult, names) and `rows.md`. `TREE_PREV=<an
earlier outdir>` adds the per-entry diff. The commands are in 2d.

gl_test images on the i.MX8MP:

- Environment of the i.MX8MP build scripts: `export ZEPHYR_VENV=$ZEPHYR_WS/.venv IMX8MP_OUT=<out> DEQP_STAGE1=<stage 1>` (`tools/cts/imx8mp-env.sh` checks it and sets `ZEPHYR_BASE` from the workspace).
- gl_test builds need `-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`, else `board.sh` refuses the image (rc=3). A `;` inside a sweep list is written `\;`.
- An interrupted run can leave `/var/yakogl/once-*.bin` on the board: `tools/board.sh imx8mp disarm` before retrying (`board-stage.sh` removes them itself). One boot takes about 2 to 2.5 minutes.
- Free space in the deps cache (`IMX8MP_OUT`) before a tree run: a row once stopped on a full local disk quota (board.sh could not write its `once` token) and was rerun from the same records directory.

## 2d. The whole GLES2 tree from a detached checkout of main, per board

What a conformance image is (checked on the host by
`tools/cts/check-deqp-images.py`, which `tools/board/selftest/tree_selftest.sh` runs, and on
each built image's `.config` by the three builders): the in-process compiler
(`CONFIG_YAKOGL_SHADERC_ONLINE=y`, the choice's default), no precompiled tier
(`YAKOGL_PRECOMPILED_SHADERS`, `YAKOGL_SHADERC_PRECOMPILED_ONLY` off; the V3D
cannot take them anyway), the context reporting ES 2.0
(`CONFIG_YAKOGL_REPORT_ES2=y`, and `CONFIG_DEQP_REPORT_ES2=y`, which selects
it), no test knob set (the sample selects `YAKOGL_TEST_KNOBS` and calls none),
and the memory of the last passing sweeps: Pi 4 48 MiB carve-out with 16 MiB
of tiled copies (image T5: `texture-2048.conf`, 64 / 24 MiB), i.MX8MP 160 MiB
C heap, AM62P 256 MiB GPU carve-out (`boards/*.overlay`). A sweep image runs
on dEQP's default single-sampled config; only the AM62P's MS4 image names
`rgba8888d24s8ms4`. A builder whose image fails the check reports
`rc=not-conformance` and the tree skips it. A dEQP-GLES3 image
(`DEQP_MODULE=gles3`) is checked with `--gles3`: both report switches must be
off (`-DCONFIG_DEQP_REPORT_ES2=n` only drops the select; the AM62P builder also
passes `-DCONFIG_YAKOGL_REPORT_ES2=n`), because dEQP's GLES3 context queries
`GL_NUM_EXTENSIONS` at start and an ES 2.0 report ends the run there.

Common to all three (the scripts build the checkout they live in, so run them
from the detached one):

```sh
git worktree add --detach <sweep> main        # or: git clone ... && git checkout --detach main
SW=<sweep>; HEAD8=$(git -C $SW rev-parse --short=8 HEAD)
export ZEPHYR_WS=<west workspace> WEST_VENV=$ZEPHYR_WS/.venv ZEPHYR_SDK_INSTALL_DIR=<zephyr sdk 1.0.1>
export BOARD_HOST=<user@host>                 # tools/board.sh's header has the board variables
$SW/tools/board.sh --dry-run <board> tree <table> <outdir>   # prints every command, touches nothing
```

Stage 1 (dEQP's libraries, about 1.9 GB, once per CTS revision and board
family; no duration is recorded in this repository) is
`ZEPHYR_BASE=$ZEPHYR_WS/zephyr ZEPHYR_MODULES="$($SW/tools/cts/zephyr-modules.sh $ZEPHYR_WS)" WORK=<stage 1> BOARD=<zephyr board> CTS=<VK-GL-CTS> $SW/tools/cts/cts-build-zephyr.sh`.

**AM62P** (`BOARD=verdin_am62p/am62p54/a53`; `BOARD_BOOT=uboot-tftp`, or
`uboot-mmc` for the eMMC boot; `BOARD_UART=host:port` of the bridge). The
checkout needs `driver/src/fw/pvr_fw_blob.h` (`driver/tools/mkfwblob.sh
<rgx.fw>`, never committed).

```sh
export DEQP_WORK=<stage 1>
$SW/tools/cts/am62p-deqp-images.sh $SW/tools/cts/am62p-full-tree.txt <img> $HEAD8 > <img>/build.out    # 17 images
$SW/tools/cts/am62p-deqp-images.sh $SW/tools/cts/am62p-ms4-tree.txt <img-ms4> ms4 > <img-ms4>/build.out # 1 image
TREE_IMAGE_DIR=<img> TREE_TAG=$HEAD8 $SW/tools/board.sh am62p tree $SW/tools/cts/am62p-full-tree.txt <rec>/full
TREE_IMAGE_DIR=<img-ms4> TREE_TAG=ms4 $SW/tools/board.sh am62p tree $SW/tools/cts/am62p-ms4-tree.txt <rec>/ms4
$SW/tools/board.sh am62p tally <rec>/full      # per image, the mustpass table, every case not Pass
$SW/tools/board.sh am62p tally <rec>/ms4
```

Time: each image runs until dEQP is done or the 600 s watchdog feeder stops
(`CONFIG_YAKOGL_AM62P_WDT_SECONDS`), plus the boot: at most about 11 min per
image, 18 images, so under 3.3 h on the board with the builds overlapping the
run; no full-tree wall time is recorded. The last tree's numbers are in its
record. The tally of a new sweep is that table: 17 image rows plus `ms4`,
and `tools/cts/deqp-uart-tally.py --mustpass tools/cts/gles2-mustpass.txt <console logs of both trees>`
for the combined mustpass count (it keeps the last status of a case, so the
MS4 log replaces image 17's NotSupported multisample rows when named last).

**i.MX8M Plus** (`BOARD=verdin_imx8mp/mimx8ml8/a53`; `BOARD_BOOT=uboot-tftp`
or `uboot-mmc`; no UART: the record is in the SNVS). One image carries all 29
rows, picked by selector:

```sh
export ZEPHYR_VENV=$ZEPHYR_WS/.venv IMX8MP_OUT=<out> DEQP_STAGE1=<stage 1>
$SW/tools/cts/imx8mp-deqp-stage1.sh                                   # stage 1, log $IMX8MP_OUT/deqp-stage1.log
$SW/tools/cts/imx8mp-deqp-build.sh wt-$HEAD8 'dEQP-GLES2.info.*' --table $SW/tools/cts/imx8mp-full-tree.txt
TREE_IMAGE=$IMX8MP_OUT/wt-$HEAD8/zephyr/zephyr.bin $SW/tools/board.sh imx8mp tree $SW/tools/cts/imx8mp-full-tree.txt <rec>/full
$SW/tools/board.sh imx8mp tally <rec>/full                            # results.tsv, rows.md
```

The build prints `rc=0` and, for the image's `.config`, the
`check-deqp-images.py` verdict. Time: 29 selector boots, each at most the
600 s WDOG1 bound (`CONFIG_GC_BOARD_WDOG_SECONDS`) plus the boot, so at most
about 5 h; not recorded as a whole. The tally is `results.tsv` (2c); the
committed reference is `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv`
(2026-10-03), and the i.MX8MP section of `tools/cts/RESULTS.md` at d8583f20
has the per-entry table. Compare with `diff <(cut -f1-8 <that file>) <(cut -f1-8 <rec>/full/results.tsv)`
or `tools/board.sh imx8mp diff <earlier tree dir> <rec>/full` when the
earlier tree's directory is kept. Known intermittent rows: see
issues #10, #5, #4.

**Raspberry Pi 4** (`BOARD=rpi_4b` for stage 1; backend tryboot, so no
`BOARD_BOOT`; `BOARD_UART` the debug probe's by-id device or its bridge's `host:port`,
`BOARD_HDMI_TIMINGS` as the lab's; the environment values are in section 6).
Needs `RUSTUP_TOOLCHAIN=nightly` as for any V3D sample, and the 256 MiB
`dram0` overlay the sample already carries.

```sh
export DEQP_WORK=<stage 1 for rpi_4b>
$SW/tools/cts/pi4-deqp-images.sh $SW/tools/cts/pi4-full-tree.txt <img>      # 29 images, <img>/<LABEL>.built
TREE_IMAGE_DIR=<img> $SW/tools/board.sh pi4 tree $SW/tools/cts/pi4-full-tree.txt <rec>/full
$SW/tools/board.sh pi4 tally <rec>/full
$SW/tools/board.sh pi4 diff <earlier tree> <rec>/full
```

Time: measured, an image costs its 240 s lifetime plus the boots, about
5.4 min (images D and E: 5 min 24 s and 5 min 21 s), so 29 images are about
2 h 40 min on the board. The last tree's numbers are in its record; compare a
new tree with `tools/board.sh pi4 diff`.

For all three, an image with no `deqp: summary` line, or fewer case lines than
its summary counts, is a missing result, never a pass
(`deqp-uart-tally.py`'s MISSING, INCOMPLETE and FATAL); rerun that image
(`TREE_ROWS=<n>`; a finished run of the same image is skipped).

So is an image dEQP ended early. dEQP stops a session itself after a case
that ends in ResourceError, in a fatal error or with an error in its deinit
(`tcuTestSessionExecutor.cpp`): the image then prints `deqp: done: ...,
complete=0`, and the cases after that one never began. The tally names it
`STOPPED` (exit 1) and `board.sh` gives the verdict `done_stopped` (rc 4).
A rerun of the same image stops at the same case: fix what the case ran
into, or split the image at that case, and run the new image.

The tally tells a case the capture lost from a case that never ran. NoResult
is a mustpass case in the records' case filters with no line, which the image
never began. Lost is a case the image counted as run (`deqp: summary: N cases
begun, M with a result`; `deqp: done: ...`; on the Pi 4 also `v3d_deqp: build B
DONE...: N cases, P p F f ...`) whose lines the console never delivered: the
image's M against the result lines seen, placed by the gaps in the
`v3d_deqp: case #N` numbering (the AM62P image prints no such
number, so there the count is known and the cases stay in `none`). A
`Lost in capture` line names each range, the cases either side, the counters,
and (time-stamped logs) a silent stretch of the console; `--table` adds a
`lost` column (only when there is one), and the pass/fail totals stay the lines
seen, with the image's counters printed under them. `deqp-uart-tally.py --lost
<console>` prints the count; `board.sh` turns it into the verdict `done_lossy`
with `lost=<n>` (rc 4; every other verdict keeps its meaning, and
`common-tally.py` counts it as not `done`). Fixture:
`tools/testdata/pi4-tryboot-F1rerun2-a27d69c0.console.txt`, the deqp lines of the
Pi 4 F1 rerun that lost 260 of 1923 cases (self-test and `tools/board/selftest/`).

### DK P9 chain

Roadmap P9 (`docs/notes/stm32mp257f-dk-p9.md`): the STM32MP257F-DK's gl_test
and dEQP-GLES2 sweep, diffed against the i.MX8MP. Each DK run is a one-shot
that lasts about 20 s (the IWDG resets the board after about 32 s,
`docs/notes/stm32mp257f-dk-uboot-boot.md` section 9), so the tree runs shard
by shard; the diff side is host-only. Only `mp2-deqp-sweep.sh` touches a
board, through the runner.

- `mp2-p9-diff.py` diffs a DK dEQP-GLES2 run against the i.MX8MP baseline:
  `tools/cts/mp2-p9-diff.py [--baseline results.tsv] [--accepted FILE]
  [--mustpass FILE] [--report-only] RESULT...` — a RESULT is a DK results.tsv
  (the per-row form `tools/board.sh` writes, last column the failing names) or
  a UART log (`deqp: <Status> <case>` lines, read with `deqp-uart-tally.py`'s
  own parser); several are merged, the last status of a case wins; the
  defaults are the i.MX8MP files of the full-tree run (2c). A failure is any status but
  Pass, NotSupported, QualityWarning and CompatibilityWarning. Classes
  `shared`, `new`, `fixed`, `accepted` (an `--accepted` name whose state
  differs from the baseline) and `missing`, each with a count line and the
  sorted names; last line `mp2-p9-diff: shared S, new N, fixed F, missing M`;
  exit 1 when `new` or `missing` is nonzero — unless `--report-only`, which
  always exits 0 — and 2 on a usage or input error.
  `mp2_p9_diff_selftest.sh` checks every class on synthetic baselines, tsv
  rows and logs. No board.
- `mp2-p9-c3-check.sh [--notes FILE] [--diff-opt OPT]... [LOG...]` is plan
  #405's acceptance c3 as one command: it runs `mp2-p9-diff.py --report-only`
  over the shard logs (default `tools/cts/log/*-mp2-gles2-*/s*/shard-*.log`),
  prints its last line and the last `mp2-p9-diff: ...` line quoted in the
  notes file (default `docs/notes/stm32mp257f-dk-p9.md`), and ends with
  `mp2-p9-c3: ok` or `mp2-p9-c3: failed: <what>`: the lines must be equal,
  and when `missing` is not 0 every missing case must be on a notes line that
  says "cause". Exit 0 ok, 1 failed, 2 usage. `mp2-p9-notes-check.py` runs
  the same check as its c3. `mp2_p9_c3_check_selftest.sh` checks it on
  synthetic logs and notes. No board.
- `mp2-gltest-diff.py` is the gl_test side: `tools/cts/mp2-gltest-diff.py
  --baseline LOG [--baseline LOG]... [--set lib.rs] [--expected FILE]
  [--report-only] RESULT...`, a RESULT a DK gl_test UART log (`gl_test: case
  N <name>: PASS|FAIL|TIMEOUT|SKIP` verdict lines) or a result list read from
  one. The baseline is the i.MX8MP's own gl_test record (its logs, read the
  same way: a case skipped there is the i.MX8MP's skip, a case failing in any
  of them is flaky); the regression set is the runner's `SET_ORDER`; `--expected` defaults to
  `mp2-gltest-expected.txt` (one case number per line, then a `#` reason: the
  DK's expected differences, currently the Q11 wide-line cases on its
  WIDELINE_TRIANGLE_EMU core). Classes `new`, `flaky`, `expected`, `stale`
  (expected but passing), `skipped` and `missing`; last line
  `mp2-gltest-diff: new N, flaky F, expected E, missing M`; exit 1 when `new`
  or `missing` is nonzero, unless `--report-only`. `mp2_gltest_diff_selftest.sh`
  checks every class on synthetic logs. No board.
- `mp2-deqp-shards.py` splits a case list into shards that fit the 20 s
  lifetime: `python3 -I tools/cts/mp2-deqp-shards.py <cases> --out DIR
  [--times times.tsv] [--budget-ms 15000] [--default-ms 100] [--overhead-ms 0]`
  writes `shard-NNNN.txt` (case names, one per line, in input order) and
  `manifest.tsv` (a header line, then `index`, `cases`, `est_ms` and `file`
  per shard). Shards are greedy consecutive slices, so the split is stable:
  the same inputs give the same bytes; a case that cannot fit the budget alone
  is an error (exit 1, nothing written). The time table is `name<TAB>ms` rows
  and can be extracted from an i.MX8MP results file.
  `mp2_deqp_shards_selftest.sh` checks the fixtures in
  `testdata/mp2-deqp-shards/` (every case once, every shard inside the budget,
  the manifest matching the files, two runs equal) and the coverage of the
  real `gles2-mustpass.txt`. No board.
- `mp2-deqp-slot.py` reads or writes the case slot of the DK's dEQP image:
  `show IMAGE` or `write IMAGE --selector N [--table TREE] | --filter
  '...' | --case-list FILE | --clear [-o OUT]` — the fixed block
  `driver/samples/zephyr/deqp` carries in `.rodata` (Kconfig `DEQP_CASE_SLOT`),
  found by its magic and rewritten after the build, since the DK image has no
  file system and its board layer has no SNVS record; every write is read back
  and checked. `mp2_deqp_slot_selftest.sh` checks it on a synthetic image. No
  board.
- `mp2-deqp-sweep.sh [--dry-run] [--case-list FILE] [--exclude FILE]
  [--first N] [--last N] [--budget-ms MS] [--times TSV] [--report-only]
  <zephyr.bin> <outdir>` is the sweep: it expands the case list (default
  `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt`, read the way
  `mp2-deqp-list-check.sh` reads them) to `OUT/cases.txt`, splits it with
  `mp2-deqp-shards.py`, writes each shard's list into a copy of the image with
  `mp2-deqp-slot.py` and runs that through `MP2_SWEEP_RUNNER` (default
  `tools/board-stm32mp2.sh`; `RUN_BOUND=600` or more is the caller's to set
  for deqp), skips a shard whose log already holds a result line (`--first` /
  `--last` resume or split a sweep), and ends with `mp2-p9-diff.py` over all
  the shard logs, given `--exclude` of the exclude file in use (`--exclude`,
  `MP2_DEQP_EXCLUDE`, or the default one; the 21 names pending Q11 are then
  "excluded", not "missing") — its exit 1 (new failures, missing cases) is
  the sweep's; last, `mp2-log-redact-check.sh OUT` runs and a hit fails the
  sweep (the logs must be redacted before commit).
  `mp2_deqp_sweep_selftest.sh` runs the chain against a fake runner, no board.
- `mp2-deqp-compare.py [--strict] [--imx8mp FILE] [--quiet] DK_RESULT...`
  diffs the DK's per-case dEQP-GLES2 results against the i.MX8MP's failures
  (the same input forms; `--imx8mp` defaults to the i.MX8MP full-tree
  results.tsv): three sorted lists — DK-only, i.MX8MP-only and common
  failures — and the last line `mp2-deqp-compare: dk-only N, imx8mp-only M,
  common K`; exit 0, with `--strict` exit 1 on any DK-only failure, 2 on a
  usage or input error. `mp2-deqp-compare-selftest.sh` checks it on synthetic
  inputs. No board.

## 2e. The AM62P dEQP-GLES3 tree

`am62p-gles3-tree.txt` is generated (`tools/cts/gen-am62p-gles3-tree.py`; `--check`
is a gate row in `tools/check.sh`) from `gles3-mustpass.txt`: 49 images, every
mustpass case matched by exactly one line. The board resets the SoC 600 s after
an image booted (the RTI watchdog, `CONFIG_YAKOGL_AM62P_WDT_SECONDS`, minus the
boot), so a row's run must end well inside that; the generator keeps each image
under about 480 s by splitting what the board measured as slow, and a new slow
group is split there, not in the table.

`tools/cts/board-stage.sh am62p gles3` runs the whole table as one command: it
builds the images from HEAD into `build/deqp/am62p-gles3-<sha8>` (a gles3 stage 1
from `GLES3_WORK`, else the sibling `<DEQP_WORK>-gles3`, reused when complete and
built by `cts-build-zephyr.sh MODULE=gles3` otherwise; every image is checked with
`--gles3`) and runs `board.sh am62p tree` into `records/am62p/deqp-gles3-<sha8>`.
`TREE_ROWS=3,5-9` builds and runs only those rows (rows from 0, as board.sh), and
`DEQP_PVR_NATIVE_3D=0|1` passes `-DCONFIG_DEQP_PVR_NATIVE_3D` to every image; the
arm is then part of both directory names (`...-n3d1`) and of `stage-notes.txt` in
the record directory. `DEQP_PVR_INSTANCE_DIVISOR=0|1` does the same for the PowerVR
hardware instance divisors (`-DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y/n`, the crate's
`pvr-instance-divisor` feature, `docs/notes/instanceid-per-draw.md` row
"P3 (full path)"): an unset arm leaves the Kconfig default n (the software path,
the back end takes divisor 1 only), both arms compose (`...-n3d1-idiv1`), and an
image built with 1 is only reported built when its resolved `.config` still carries
the symbol (`check-deqp-images.py --pvr-instance-divisor`; on a non-PowerVR board the
deqp sample's CMake already refuses the arm at configure time).
`BOARD_STAGE_DRY_RUN=1` prints the build and tree commands
and the rows without a layout or a board.

Measured on 2026-10-10 from main `c4ccc966`
(`records/am62p/deqp-gles3-c4ccc966/{full,full2}`): the span from the first to the
last `Test case` line of each image's console (cases are those dEQP began, which
includes cases outside the mustpass list that the filters also match).

| Image (old numbering) | cases begun | span |
|---|---|---|
| 1 | 1,726 | 78 s |
| 2 | 1,956 | 71 s |
| 3 | 1,683 | 77 s |
| 4 | 1,981 | 150 s |
| 5 | 1,085 (stopped early, see below) | 44 s |
| 6 | 1,121 | 59 s |
| 7 | 1,085 (0 passed, stopped early) | 116 s |
| 8 | 2,333 | 79 s |
| 9 | 2,051 | 83 s |
| 10 | 1,425 | 69 s |
| 11 | 1,818 | 83 s |
| 12 | 1,890 | 97 s |
| 13 | 1,924 | 99 s |
| 14 | 1,926 | 97 s |
| 15 | 1,437 | 55 s |
| 16 | 2,020 | 76 s |
| 17 | 1,466 | 57 s (the first run left no record, `scan_failed`; the rerun passed) |
| 18 | 2,021 | 91 s |
| 19 | 485 begun, never finished | 459 s, then the watchdog |
| 20 | 1,723 | 258 s |
| 21 | 1,440 | 45 s |
| 22 | 2,421 | 90 s |
| 23 | 1,916 | 87 s |
| 24 | 1,532 | 50 s |
| 25 | 1,011 | 103 s |

Old image 19 (`texture.filtering.*`, `format`, `mipmap`, `shadow`, `size`) ran
`filtering.2d` (234 cases begun, 13 s), `2d_array` (222 begun, 100 s) and then
`filtering.3d.combinations`: the 27 `linear_linear_*` cases took 0 to 1 s each,
then `linear_mipmap_linear_linear_clamp_clamp_clamp` took 337 s and the next one
(`..._clamp_clamp_mirror`) had run 141 s more when the watchdog fired. Those
`linear_mipmap_*` and `nearest_mipmap_*` 3D cases are not in the mustpass list
(its 3d.combinations are `linear_linear_*`, `linear_nearest_*` and `nearest_*`),
so the tally never counted them; the `3d.combinations` filter now names only
the mustpass prefixes. `filtering.3d.formats` and `3d.sizes` are named the
same way: one image each for their cases but the `*_linear_mipmap_linear` ones,
and each of those 15 cases in an image of its own (`ISOLATE` in the generator),
so a hang or a slow check there costs only that case
(`docs/notes/pvr-3d-mipmap-hang.md`).

Old image 11 had four GPU context resets, all in `shaders.metamorphic.bubblesort_flag`
(`variant_1` three times, `variant_2` once); the driver recovered within 3 s each
and the image finished with 1,816 pass and 2 fail in 83 s, so it keeps its row.

Not caused by time and not changed here: old image 5 reports `complete=0`
(it ends after `implementation_limits.max_server_wait_timeout`).

Old image 7 (`builtin_functions`) stopped at
`precision.clamp.highp_fragment.vec3` with `ResourceError` until `ffee428a`.
On the board on 2026-10-25 (main `be84094b`, bridge on the console) that case
passed, the 48 `common.round` / `roundeven` cases passed, and `common.modf`
(24 cases) failed. But the image ran only 976 cases before the 600 s watchdog:
the `precision` cases take about 0.7 to 1.1 s each (584 of the 1,147 in 420 s;
a second image ran 561 in 600 s). The generator now weights them 6x (`WEIGHT`)
and divides `builtin_functions` and `builtin_functions.precision` by function
name, so `precision` is spread over several images (31 then; 46 with the
`3d.formats` / `3d.sizes` split above). The 6x is an empirical figure: the new image 7 ended `done` with a
`back_after` of 531 s against the 600 s watchdog, a thin margin; if a later
tree resets it, raise `WEIGHT` before anything else.

The table above is the 2026-10-10 measurement that set today's split. The
first tree on the new table (`f2a13877`, 2026-10-11, RESULTS.md at 275bb1519) measured
the new texture rows: images 20 (`texture.filtering.3d.formats`) and 21
(`texture.filtering.3d.sizes`; both numbers are of that tree, before the
split into 46 images) hang the GPU on their 14th case (a
`linear_mipmap_linear` 3D case each), and the board comes back only through
the RTI reset. Every other image of that tree ended `done` (image 11 with 4
resets). Images 5 and 7 still stop early, for the reasons above.

AM62P board runs need `BOARD_BOOT=uboot-mmc` (or `uboot-tftp`), `BOARD_UART` (a bridge, or the console file below) and `driver/src/fw/pvr_fw_blob.h` in the checkout (never committed). The console must be the main_uart0 port of the bridge: check it with `python3 tools/am62p_netboot_uart.py probe <host:port>` and a raw read that shows bytes before the first image. A stale one-shot image left in `/var/yakogl/` by an interrupted run (`once-img8-*.bin`, ...) makes `board.sh` refuse (rc=3) and blocks `board.sh tree`: `tools/board.sh am62p disarm` clears the U-Boot env, and the file itself may have to be removed by hand (`board-stage.sh am62p common` removes it before a run). A bridge capture timeout (`verdict=scan_failed`, rc 4) is a transport problem: rerun the row. Another session's dEQP tree may hold the board for hours; on the AM62P `TREE_RETRIES` is 0, so wait for a quiet board. A gles3 stage 1 is not the farm's `DEQP_WORK` (GLES2): build one with `tools/cts/cts-build-zephyr.sh MODULE=gles3`.

### The console under a farm console lease (console file)

When the agent holds `target:am62p-console` (`resource:serial-am62p`) itself, the lease's serial MCP server holds the board's serial bridge, which takes one client: `board.sh`'s capture gets `busy`, and `board-stage.sh` without a bridge address dies with `no console`. Then the console comes from a file the agent fills: `BOARD_UART=file:<path>` (or `BOARD_CONSOLE_LOG=<path>`, which wins over `BOARD_UART`). `board.sh am62p` then opens no bridge on its U-Boot routes (`run`, `probe`, `tree`; `BOARD_BOOT=uboot-mmc` or `uboot-tftp`): just before each row's reboot, `tools/am62p_netboot_uart.py follow` takes the file's new bytes into the row's `console.raw` and `console.ts`, so the phase scan, its `--back` wait, the verdict line and the resets count read them as a bridge capture's. `meta.txt` says `console_capture=file` and `console_file_start=<time> offset <bytes>`; the path is written `<BOARD_UART>`. Nothing can be typed in this mode: `NETBOOT_ROUTE=typed` (and `kexec-dev`) is refused with rc 2; the env route, the default, types nothing.

The procedure, for a whole `board-stage.sh am62p gles3|deqp|common` or one `board.sh am62p run|tree`:

1. Note the console's current offset: `serial_status` (`current_offset`), or the `next_offset` of a `serial_read`.
2. Start the stage in the background with the file (an absolute path outside the checkout):
   ```sh
   BOARD_UART=file:$TMPDIR/am62p.console RUN_BOUND=900 RETURN_BOUND=240 \
     tools/cts/board-stage.sh am62p gles3 > $TMPDIR/stage.log 2>&1 &
   ```
   (`BOARD_HOST` from the board lease as usual; no `RESOURCE_AM62P_CONSOLE_HOST`/`_PORT` is needed.)
3. Loop until the stage has exited: `serial_read since=<next_offset> max_bytes=16384 timeout_ms=5000`, and append each reply through the helper, a quoted heredoc of the reply copied as it came:
   ```sh
   python3 -I tools/console_unescape.py --json --since <since> >> $TMPDIR/am62p.console <<'EOF'
   {"bytes":...,"from_offset":...,"next_offset":...,"output":"..."}
   EOF
   ```
   then go on from its `next_offset` (exit 3 is a gap: read that offset again). Keep each reply well under the MCP's ~30 KB cap. Bytes appended before a row's capture starts are skipped by that row, so the loop may begin at once; keep it running between rows of a tree. Pass the `\r\n` after U-Boot's `Starting kernel ...`: each row's return waits for that line.
4. Wait for the verdict lines and the exit code in `$TMPDIR/stage.log` as for a bridge run.

`console.ts` times are when `follow` read the bytes, as late as the agent's appends: append at least every few seconds and make no timing claim from such a run. Host check: `bash tools/board_am62p_console_file_selftest.sh`.

### The console from the image's RAM ring (no serial console)

When no serial console can be had, a row can take the image's console from its RAM ring (`driver/zephyr/lib/board/common/ramlog.c`): `AM62P_IMAGE_CONSOLE=ramlog` with `AM62P_RAMLOG_ADDR` and `AM62P_RAMLOG_SIZE` (the ring's physical address and its bytes, header included). The two have no default: a run without them is refused with rc 2. The image must be built with `CONFIG_YAKOGL_RAMLOG=y` at the same address and size; `board.sh` reads the image's `.config` beside `zephyr.bin` (or `AM62P_RAMLOG_CONFIG`) and refuses a mismatch with rc 2. Only `BOARD_BOOT=uboot-mmc` `run` and `tree` take the mode (the env route; `probe` and `uboot-tftp` are refused). `BOARD_UART` is not needed and not used. The run checks python3 on the board, clears the ring's magic through `/dev/mem`, arms `yako_once` and reboots as usual. It then waits up to `RUN_BOUND + RETURN_BOUND` s for ssh from a new boot (a changed `boot_id`), reads the region over ssh (python3 `mmap` of `/dev/mem`) and decodes it into the run's `console.txt` (`tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py`). The verdict line ends in `console=ramlog ramlog=<state>`, and `meta.txt` says `console_source=ramlog`. Several outcomes are failures and never `done`: a ring with the wrong magic or version (`verdict=ring_no_ring`), a wrong size, a truncated read, a ring that wrapped and lost its start (`ring_wrapped`), and a `boot_id` that never changed (`same_boot`, rc 5). One tree row, with `BOARD_HOST` from the board lease:

```sh
AM62P_IMAGE_CONSOLE=ramlog AM62P_RAMLOG_ADDR=<addr> AM62P_RAMLOG_SIZE=<size> \
BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 \
TREE_IMAGE_DIR=build/deqp/am62p-gles3-<sha8> TREE_TAG=<sha8> TREE_ROWS=<n> \
  tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-<sha8>
```

`board-stage.sh` still asks for a console, so call `board.sh` directly as above. Add `--dry-run` after `board.sh` to see the steps first. Host check: `bash tools/board_am62p_ramlog_selftest.sh`.

### The console under a farm console lease (feed bridge)

`board.sh am62p` takes the console file directly (above); the feed bridge below is for a client that needs a bridge address.

A console lease's serial MCP server holds the board's serial bridge for the whole agent turn, so `board.sh`'s `probe` / `capture` get `busy` (rc 4) on it. (A farm stage that runs `board-stage.sh` as a command does not hold the bridge and does not hit this.) Use the feed bridge: it serves a growing file as a local serial bridge, and `board.sh` runs unchanged beside the MCP server.

```sh
FEED=$PWD/build/am62p-console                      # any path outside git
python3 tools/am62p_netboot_uart.py feed "$FEED" <free local port> &   # SIGTERM stops it
FEED_PID=$!
export BOARD_UART=<local-host>:<free local port>      # board.sh and cts-common.sh read it
# ... run board.sh / cts-common.sh as usual (BOARD_HOST, BOARD_BOOT, ...)
kill "$FEED_PID"
```

While the run goes on, the agent:
1. reads the MCP console as often as it can and appends each piece to `$FEED` unchanged (`printf '%s' "$piece" >> "$FEED"`; whole pieces, no re-ordering);
2. forwards what a client typed: the feed appends keystrokes sent into the bridge to `$FEED.tx`; send the new bytes to the MCP console. Only the typed route (`NETBOOT_ROUTE=typed`, TFTP boot) types; the `uboot-mmc` route of the common set does not, so `$FEED.tx` stays empty.

How the feed behaves (same protocol as the real bridge; the script's docstring, "Feed bridge"): one client at a time (a second gets `busy\r\n` and is closed, so `probe` exits 4; a quiet client is held open, so `probe` exits 0). A client gets only bytes appended after it connected (start `board.sh` first, its capture connects before the reboot, then append); bytes appended while no client is connected are dropped; a file that shrinks is read again from its start. `console.ts` times are the times `capture` received the bytes, as late as the agent's appends: append at least every few seconds, and make no timing claim from such a run. A relay must pass the `\r\n` after `Starting kernel ...` (`board.sh`'s `scan --back` waits for the line ending). SIGTERM ends the feed with exit 0. Host check: `python3 tools/am62p_netboot_uart.py --self-test`. Used on a real board on 2026-10-18 (7 rows, all `verdict=done`). The same works for the Pi 4's bridge.

The AM62P common set by hand, as run on 2026-10-17:
```sh
export $(tools/cts/deps-env.sh am62p | xargs)
mkdir -p driver/src/fw && cp "$PVR_FW_BLOB" driver/src/fw/   # never committed
tools/board.sh am62p disarm
tools/cts/cts-common.sh am62p build build/common/am62p-<sha8>
BOARD_HOST=<lease ssh> BOARD_UART=<main_uart0 bridge host:port> BOARD_BOOT=uboot-mmc \
  tools/cts/cts-common.sh am62p run build/common/am62p-<sha8> records/am62p/common-<sha8>
```

## 3. Reading the numbers

| outcome | what it means |
|---|---|
| `Pass` / `Fail` | what the test decided. |
| `NotSupported` | the test asked for something the implementation does not advertise and skipped itself. **Allowed** in an AOSP mustpass run — it is not a failure, but a large count means a capability is not being advertised. |
| `QualityWarning`, `CompatibilityWarning` | allowed too: right answer, outside a preferred precision or behaviour. |
| `Crash`, `Timeout`, `InternalError`, `ResourceError` | a driver bug. Each one also costs a process restart, so a run with many of them is much slower than its case count suggests. |
| NoResult | a mustpass case the image never began (2d). |
| Lost | a case the image ran whose result line the capture dropped (2d). Not a failure and not NoResult. |

Conformance means every one of the 17165 mustpass cases is `Pass` or
`NotSupported`. The `src/*_NOTES.md` files say what is implemented and what is
stubbed. Treat a group's number as
a measurement, not a verdict on the group.

## 4. Case counts in the mustpass

17165 cases. The ten largest groups:

| group | cases |
|---|---|
| `functional.shaders` | 10101 |
| `functional.fragment_ops` | 1923 |
| `functional.uniform_api` | 1267 |
| `functional.texture` | 807 |
| `functional.fbo` | 709 |
| `functional.clipping` | 602 |
| `functional.vertex_arrays` | 571 |
| `functional.state_query` | 396 |
| `functional.negative_api` | 246 |
| `functional.draw` | 101 |

`gles2-mustpass.txt` is a copy of
`external/openglcts/data/gl_cts/data/mustpass/gles/aosp_mustpass/main/gles2-main.txt`.
It is tracked here so a baseline is reproducible against a fixed list.
(`android/cts/main/gles2-main-2026-03-01.txt` is a 0-byte placeholder in this
checkout — not the list to use.) The binary knows 19825 cases in all; the
`accuracy`, `performance` and `stress` groups are outside the mustpass.

## 5. Raspberry Pi 4 (V3D 4.2) and Verdin iMX95 (Mali-G310), Zephyr only

The Pi 4 boots Raspberry Pi OS by default. Each Zephyr image runs once through
the firmware's tryboot and ends with its PM watchdog reset, which brings the
board back to Linux (`docs/standalone-boot.md`, "Raspberry Pi 4").
The record is read from the Pi's UART (GPIO 14/15), never from the HDMI panel:
`BOARD_UART` is either the serial device wired to it on this host or
`host:port` of a serial bridge (a raw TCP stream of the UART, one client at a
time, as the AM62P's console).

- `tools/board.sh pi4 run <zephyr.bin> <logdir> [name]` (backend tryboot):
  one image, once. It refuses (exit 3, nothing changed on the board) when the
  board does not answer, when `who` there shows a session from another
  machine, when a process on this host holds the UART device (a bridge that
  answers `busy` 12 times, 10 s apart, refuses after staging, with the image
  removed again and no reboot), or when `/boot/firmware` has less than twice
  the image free; it reads the staged image and `tryboot.txt` back before the
  reboot, captures the UART into the run directory's `console.txt` (from a
  bridge: `console.raw` and `console.ts` from `tools/am62p_netboot_uart.py
  capture`, `console.txt` derived from them) until the record's end line, waits for Linux
  (a new boot_id), removes the image and puts the old `tryboot.txt` back.
- `tools/cts/pi4-deqp-images.sh <table> <img-dir>` builds the 29 images of
  `pi4-full-tree.txt` (one `<img-dir>/<LABEL>/` each, never reused);
  `TREE_IMAGE_DIR=<img-dir> tools/board.sh pi4 tree pi4-full-tree.txt <outdir>`
  runs them in file order and tallies: per group with every non-Pass case by
  name, the recoveries per record; `tools/board.sh pi4 diff <a> <b>` is the
  per-case diff of two trees.
- The console arrives through a serial bridge that can stall and drop its
  backlog (a TCP bridge, 2026-10-10: 260 of 1923 cases of an F1 rerun, 34 of
  another, while the image's own summary counted all of them). Such a row
  reads `verdict=done_lossy ... lost=<n>` in `board.sh pi4 run|tally|tree`, and
  the tally lists the lost case numbers as `Lost`, not NoResult. The image ran
  them; the capture does not show their results, so the row is not a result:
  rerun it until the verdict is `done` (`TREE_ROWS=<n>`). `console.ts` has the
  arrival times; a stall shows there as a silent stretch (named, informational,
  in the Lost lines), and the lines dropped after it are not at the hole itself.

Nothing in the scripts names a machine. The environment, with the lab's
values as placeholders (`tools/cts/deps-env.sh` prints the dependency
layout):

```sh
export BOARD_HOST=<user>@<pi4>                 # key login, passwordless sudo (PI4_HOST is read too)
# the Raspberry Pi Debug Probe; its tty number changes when USB re-enumerates,
# the by-id name does not
export BOARD_UART=<probe by-id device path>
# or the probe behind a serial bridge: its host:port
# export BOARD_UART=<bridge>:<port>
# the 1920x720 bar panel (17 fields, as the board's own tryboot.txt had them)
export BOARD_HDMI_TIMINGS='1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1'
# build
export ZEPHYR_WS=<west workspace>              # Zephyr af17c0c8
export WEST_VENV=$ZEPHYR_WS/.venv ZEPHYR_SDK_INSTALL_DIR=<zephyr-sdk-1.0.1>
export RUSTUP_TOOLCHAIN=nightly
export DEQP_WORK=<stage 1: cts-build-zephyr.sh with BOARD=rpi_4b>
tools/cts/pi4-deqp-images.sh tools/cts/pi4-full-tree.txt build/img
TREE_IMAGE_DIR=build/img tools/board.sh pi4 tree tools/cts/pi4-full-tree.txt records/pi4/<tree>
tools/board.sh pi4 diff records/pi4/<earlier tree> records/pi4/<tree>
```

**reTerminal (CM4), a second V3D 4.2 runner.** The reTerminal is a Compute
Module 4 (BCM2711, the same V3D 4.2): it runs the same `rpi_4b` images and the
same tables (`pi4-full-tree.txt`, `pi4-gles3-tree.txt`) through
`tools/board.sh reterminal` (alias `cm4`), on the pi4 tryboot path. Its console
is the farm's `reterminal-console`: the agent copies that transcript into a
file and `BOARD_UART=file:<path>` reads it (the facts, with the board's boot
partition, RAM and console route, are in `docs/notes/reterminal-cm4.md`).
It has no power control: an image that strands the board is a stop, not a
retry; report it. A session's directory under `tools/cts/log/` is
`<date>-reterminal-pi4-gles3-<sha8>-rowsAA-BB`, and its records go under
`records/reterminal/`, each saying it was measured on the reTerminal (CM4).
Host and console names stay in the environment, never in a file.

The NanoPC-T6's Zephyr tree is built the same way, by the same builder
(`t6-deqp-images.sh` is `deqp-tree-images.sh nanopc_t6`: `-DYAKOGL_WERROR=ON`,
and it refuses to start without `driver/src/fw/mali_csffw_blob.h`):

```sh
driver/tools/mkmalifw.sh <mali_csffw.bin>      # the header, never committed
export DEQP_WORK=<stage 1: cts-build-zephyr.sh with BOARD=nanopc_t6>
tools/cts/t6-deqp-images.sh tools/cts/mali-gles2-tree.txt build/t6-img
TREE_IMAGE_DIR=build/t6-img tools/board.sh nanopc-t6 tree tools/cts/mali-gles2-tree.txt records/nanopc-t6/<tree>
```

On the farm the same tree runs through `t6-deqp-images.sh --run`, which
takes the board and the console from the leases (`target:nanopc-t6`,
`target:nanopc-t6-console`) by variable name and needs no person at the
power switch with `--unattended` (`t6-deqp-images.sh --help` lists every
variable; no value is printed or written):

```sh
# the board: BOARD_HOST, else RESOURCE_NANOPC_T6_SSH. The console, the first set of:
#   T6_CONSOLE_CMD='<a command printing the console bytes>'  (one session for the tree, a read-only pty)
#   T6_UART / BOARD_UART=<tty> or rfc2217://...              (the adapter, opened per row)
#   RESOURCE_NANOPC_T6_CONSOLE_HOST/_PORT (or RESOURCE_SERIAL_NANOPC_T6_HOST/_PORT): rfc2217://
tools/cts/t6-deqp-images.sh --run --unattended tools/cts/mali-gles2-tree.txt build/t6-img <outside-the-checkout>/<tree>
```

The record directory must lie outside the checkout (the runner's rule).
The two aarch64 helpers `nanopc-t6.sh` copies to the board each row, the
kexec loader `KEXEC_ZEPHYR` and the MMIO reader `MMIO_RD`, are used as given
when both are set; else `nanopc-t6.sh` cross-compiles them with `CROSS_GCC`
(default `aarch64-linux-gnu-gcc`) when that is on `PATH`. A farm task machine
has no cross gcc: then `--run` builds them once on the board with its own gcc
and `nanopc-t6.sh`'s flags. One ssh session carries every `.c` and `.h` of
`driver/tools/kexec-zephyr` to a fresh temporary directory there (so a header
a helper includes goes along), builds both, removes the directory and brings
the binaries back into `<tree>/helpers`, which then are `KEXEC_ZEPHYR` and
`MMIO_RD` for the run. A result that is not an aarch64 ELF stops the run
(exit 2). `--run --dry-run` says which of the three ways a run takes.
Attended runs set `T6_HAND=<name>` instead of `--unattended`, as before.
Unattended, the script gives `nanopc-t6.sh --go` a `T6_HAND` that says
nobody is at the switch (`nobody (T6_UNATTENDED=1: ...)`, in each row's
`record.txt`). A row that does not come back into Armbian ends as a hang or
reset, the tree stops there (rc 5), and `<tree>/INCOMPLETE.txt` names the
row (incomplete), the reason, the rows left and the command that resumes
(the same command: finished rows are skipped; the incomplete row too, until
its run directory is moved out).
A refused row (rc 3) stops it the same way; a console whose adapter answers
"busy" (its one client slot held, e.g. by the farm's own serial console
server of the lease) is named there. Self-test without a board:
`tools/cts/t6-deqp-run-selftest.sh` (a fake console through
`t6-console-pty.py`, a fake `board.sh`).

The Verdin iMX95's (Mali-G310) tree is the T6's rows, `mali-gles2-tree.txt`
as it is, built by the same builder (`imx95-deqp-images.sh` is
`deqp-tree-images.sh verdin_imx95/mimx9596/a55`: `-DYAKOGL_WERROR=ON`, the same
firmware refusal, the build string `VI95_DEQP_BUILD`). Its stage 1 is its own
(Cortex-A55 flags), a `deps.toml` entry like the other boards':

```sh
driver/tools/mkmalifw.sh <mali_csffw.bin>      # the G610's file is the G310's
tools/cts/deps-env.sh --build DEQP_WORK --board verdin_imx95
export DEQP_WORK=$(tools/cts/deps-env.sh --layout)/deqp-stage1-verdin_imx95
tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt build/vi95-img
```

The image build knows nothing of the boot route (the T6's kexec out of
Armbian, the Verdin's U-Boot `go`); running the images is the board's run
script, which has to provide (no `tools/board.sh` entry for the board yet):

- the start: `zephyr.bin` loaded at 0xd0000000 (`zephyr,sram` of
  `verdin_imx95_mimx9596_a55.dts`, 512 MiB) and entered there as
  `docs/standalone-boot.md`, "Toradex Verdin iMX95", has it (U-Boot's
  `dcache off; icache off; go 0xd0000000`); the image's RAM footprint (the
  AArch64 header's `image_size`, at offset 16 of the file) must fit the
  256 MiB: 88.8 MiB for gl_test, 191.0 MiB for a dEQP row (`zephyr.bin`
  4.4 MiB and 12.1 MiB; rows T6S1R08, T6S4R01 and T6S1R06 built on
  2026-11-21, the same size each);
- the record: the console (LPUART1, 115200) carries every line, as on the
  T6. A run ends with `deqp: summary: ...`, `deqp: OK|FAILED (rc=N)`, then
  the board layer's `deqp: PASS|FAIL`, the `yk-record` line and
  `verdin_imx95: board: run over: PSCI SYSTEM_RESET at N ms` (gl_test: the
  same with `gl_test: all: ...` and `gl_test: OK|FAILED (rc=N)`). A hang ends
  in `verdin_imx95: WDOG3 feeding stopped at ...` and WDOG3's reset within
  60 s; the lifetime in `verdin_imx95: lifetime over: PSCI SYSTEM_RESET`.
  The run bound is the image's lifetime plus WDOG3's 60 s: 600 s + 60 s for
  a dEQP row (`deqp/verdin_imx95.conf`), 300 s + 60 s for gl_test;
- the reset-surviving record: both images end in the board layer's
  `board_finish()`, whose `board_sink_store()` is `verdin_imx95_record.c`
  (`CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM`, on by default): the record's four
  words go into the BBNSM GPR4..7 over SCMI, and `tools/board.sh imx95`
  reads them back from Linux (`tools/imx95_bbm_record.sh`); whether they
  survive the reset is U2 of `docs/notes/pre-study-imx95.md`. The gl_test
  row checks the sink is linked. A per-case running tally for a console-less run would hang
  off `deqp_log.c` where the i.MX8M Plus's SNVS tally does
  (`deqp_snvs_progress`); neither is written here;
- the image's identity: the `.built` line's `build=` (from
  `VI95_DEQP_BUILD`), and the `vi95_deqp: build <describe>` line the image
  prints first (`vi95_gl_test: build ...` for gl_test).

**The Verdin iMX95 dEQP tree by hand (U-Boot `ext4load`, one image per row).**
No `tools/board.sh` entry runs it; the 76 rows of `mali-gles2-tree.txt` are
typed at the module's U-Boot prompt on the UART_3 console, the files staged
and read back over ssh. The session's addresses, the serial device and the
credentials are environment only (`$VI95_SSH` is the ssh command with host and
credentials, set by the session; never in a file, a log or a commit).

1. Build, from one origin/main commit only (a detached checkout, section 2d),
   stage 1 and the images as above: `tools/cts/deps-env.sh --build DEQP_WORK
   --board verdin_imx95`, then `tools/cts/imx95-deqp-images.sh
   tools/cts/mali-gles2-tree.txt <img-dir>` (76 rows, the 64 MiB GL carve-out,
   about 191 MiB of the 256 MiB window). The lifetime is
   `CONFIG_YAKOGL_BOARD_LIFETIME_S` of `deqp/verdin_imx95.conf`: 600 s per
   dEQP row, plus WDOG3's 60 s. The console line `verdin_imx95: WDOG3 armed:
   ... fed until N s of uptime` is the primary source of a row's lifetime;
   the conf is only the default.
2. Print the lines of the rows of the session (nothing is run; a row whose
   image does not fit the window is refused, exit 1):

   ```sh
   python3 -I tools/cts/imx95-uboot-row.py --storage <dev:part> \
       --stage <stage-dir>/ [--fs ext4|fat] [--mount <dir>] [--conf <file>] \
       <img-dir> <LABEL|LABEL-LABEL>...
   ```

   `--storage` is U-Boot's `<dev:part>` of the file system the module's Linux
   stages to (the eMMC's root file system); `--stage` is a path on the module
   (a trailing `/` adds `<LABEL>.bin`, needed for more than one label); a
   range is two labels with the same prefix (`T6S1R01-T6S1R12`). Per row it
   prints the host's md5 and sizes, then in this order (`--fs fat` for a FAT
   boot-files partition prints `fatload mmc <dev:part> 0xd0000000 <name>` with
   the name relative to the partition: `--stage` must lie under `--mount`,
   default `/boot`; session S1a's route):
   - the ssh side: `$VI95_SSH 'rm -f <file>'`, `$VI95_SSH 'cat > <file>' <
     zephyr.bin`, `$VI95_SSH 'md5sum <file>'`;
   - the U-Boot side: `ext4load mmc <dev:part> 0xd0000000 <file>`, `md5sum
     0xd0000000 0x<size>` (both md5s must equal the host's), then
     `dcache off; icache flush; go 0xd0000000`;
   - the run bound (lifetime + WDOG3 period) and the undo line.
3. Per row: stage over ssh, load at the U-Boot prompt, compare the md5, `go`,
   and keep the console from `go` to the next row's `go` as that row's
   capture (named after its label). The board comes back to U-Boot or Linux
   by itself (PSCI SYSTEM_RESET, or WDOG3 within 60 s of a hang). The boot
   partitions and the boot command are never written. When the row is over,
   remove the staged file again (`$VI95_SSH 'rm -f <file>'`, the undo line);
   no staged file stays on the module.
4. The BBM record (U2): `tools/imx95_bbm_record.sh read` over ssh does not
   work on the module's Linux (no SCMI raw mode), so a session has no
   read-back and its `bbm` column is `not-read`. Whether a row passed or hung
   is decided by the console: the `deqp: summary:` / `deqp: PASS|FAIL` /
   `yk-record:` / `run over` lines, else `WDOG3 feeding stopped` or `lifetime
   over`, and the `LM Boot reason` line of the next boot. Time per row: the
   uptime in the run-over, lifetime-over or feeding-stopped line against the
   lifetime.
5. The session's table, then its check (exit 1 on any violation; one OK line
   per directory):

   ```sh
   python3 -I tools/cts/imx95-rows-tsv.py --out <logdir>/rows.tsv \
       --lifetime-s 600 [--seconds LABEL=N] [--bbm-dir <dir>] <captures-dir>
   python3 -I tools/cts/imx95-rows-tsv.py --check <logdir>
   ```

   The columns are `row label cases status seconds lifetime_s bbm exit_line`;
   the status is `done`, `lifetime`, `hang` or `noboot`. `--lifetime-s` is
   used only for a capture with no `fed until` line, and `--seconds
   LABEL=N` (host-timed) only for one with no end line; `--map LABEL=FILE`
   names a capture whatever its file name. Without `--bbm-dir` or `--bbm`
   every row is `not-read`.
6. Where it goes: the logs under
   `tools/cts/log/<date>-imx95-gles2-<Sx>-<sha8>/` (`<Sx>` the session,
   `<sha8>` the commit the images were built from; redacted before they are
   committed), the board records under the gitignored
   `records/verdin-imx95/<YYYYMMDD-HHMM>-<name>-<sha8>/`.
7. Redaction, before anything is committed under `tools/cts/log/`. The
   module's own U-Boot prints what the T6's Linux route never showed
   (`printenv`'s `ethaddr`, `serial#`, `serverip`, `ipaddr`, the Toradex
   banner's `Serial#`, the module's host name), so each console capture is
   rewritten and then checked, in this order:

   ```sh
   python3 -I tools/cts/imx95-redact-check.py --fix <logdir>/console
   python3 -I tools/cts/imx95-redact-check.py --check <logdir>/console
   python3 -I tools/cts/mali-slice-redact.py <logdir>
   python3 -I tools/redact-diff-scan.py origin/main..HEAD
   ```

   - `imx95-redact-check.py --fix PATH...` rewrites each file (a directory is
     walked) in place: the values become `<redacted>`, `<serial>`, `<mac>`,
     `<addr>`, `<addr6>`, `<uart>`, `<home>`, `<host>`, and NUL bytes are
     removed. `--check PATH...` changes nothing: it prints `path:line:kind`
     (kinds `env serial somhost mac addr6 addr uart home tailnet secret nul`,
     never the value) and exits 1 on a hit, 0 when clean, 2 on a usage
     error or a missing path. A call with no mode flag prints the hits,
     rewrites nothing and exits 2. After a rewrite `--check` must be clean; a hit
     then means a rule missed a spelling: fix the line by hand and report
     the pattern. The UART and home rules take everything up to the next
     whitespace, a trailing `,` included.
   - `mali-slice-redact.py [--user NAME] SLICE...` scans every file of the
     slice, `README.md` and `rows.tsv` included, and prints `REDACT
     <file>:<line>: <kind>` (ipv4, tailnet, ipv6, mac, userhost, serial-path,
     uart, usb-serial, uboot-id, ...; never the matched text). Exit 1 on a
     hit: edit the line (or rerun `imx95-redact-check.py --fix`), never the
     scanner.
   - `redact-diff-scan.py origin/main..HEAD` reads only the lines the
     commit(s) add (ipv4, tailnet-ip, tailnet-dns, tty, mac, credential,
     private-key) and prints `path:line: class: masked`. Exit 1 on a hit:
     redact that line and amend the commit; the marker `redact-scan: ok` is
     for patterns and made-up values, never for a real address or name.
     Run it once more after the commit (`HEAD~1..HEAD`).

   Their selftests are `imx95-redact-check-selftest.sh` and
   `mali-slice-redact-selftest.sh`. A host name of the form
   `verdin-imx95-<hex>` is caught by `imx95-redact-check.py` (somhost) and by
   `tools/release/redaction-scan.py`, whose `som-serial` class lists the
   AM62P, i.MX8MP and iMX95 modules.

8. The slice and the diff. `imx95-uart-slice.py` reads the session's
   `console/<label>.log` and `rows.tsv` and writes, in the same directory,
   the files `mali-deqp-tally.py`, `mali-family-tree.py` and
   `mali-fail-triage.py` read (`results.tsv`, `chunks.tsv`, `refusals.tsv`,
   `refusals/<label>.txt` and, if absent, `meta.txt`, with `os=zephyr`). A
   case that began and has no result is `Lost` (`chunk-hang`, `chunk-crash`
   or `not-run`), never `Fail`; a console case of the row's filter that the
   mustpass list lacks goes to `extra.tsv`. `imx95-t6-diff.py` then lists
   the cases whose state or refusal differs from the T6's tree at 8ff01055,
   counted per transition and per cause:

   ```sh
   python3 -I tools/cts/imx95-uart-slice.py --commit <sha> <logdir>
   python3 -I tools/cts/imx95-t6-diff.py --markdown --imx95 <logdir> [--imx95 <logdir>]...
   ```

A FAT boot-files partition (S1a's route) needs `--fs fat`: the file name
`fatload` takes is relative to the partition, so `--stage` must lie under
`--mount` (default `/boot`). The example call, for a partition U-Boot sees
as `0:1`:

```sh
python3 -I tools/cts/imx95-uboot-row.py --storage 0:1 --stage /boot/ --fs fat <img-dir> <labels>
```

prints `fatload mmc 0:1 0xd0000000 <LABEL>.bin` at the U-Boot side and keeps
the full `/boot/<LABEL>.bin` in the ssh lines. The staged files are removed
again (the `rm -f` line of each row, step 3) and the stock boot files of the
partition stay unchanged: nothing else on it is written, renamed or listed
in the boot command.

`imx95-t6-diff.py --tsv` prints the differences as `case`, T6 result,
iMX95 result (a Lost case reads `Lost`, no header); `imx95-gles2-analyze.sh`
pipes it into `imx95-g310-cause.py --summary`.

The tools' selftests are `imx95-uboot-row-selftest.sh`,
`imx95-rows-tsv-selftest.sh`, `imx95-uart-slice-selftest.sh` and
`imx95-t6-diff-selftest.sh` next to them.

A dEQP image costs its lifetime (`CONFIG_V3D_DEQP_LIFETIME_S`, 240 s) plus
the boots, whatever its case count: images D and E took 5 min 24 s and
5 min 21 s from the start of the tryboot run to its end (2026-10-03).

An image without a screen (the framebuffer mailbox call failing) prints no
v3d_deqp board record: no build line, no DONE line, no OSAL diag line. Its
last line is then the deqp sample's `deqp: summary:`, which is why
`tools/board.sh pi4` takes that as an end line too, and recoveries are counted from
the OSAL's `GPU reset (recovery N)` lines, which are printed either way.
From 2026-10-01 until the commit that disabled Zephyr's own mailbox driver in
`driver/samples/zephyr/common/rpi_4b_sram.dtsi`, every image built on Zephyr
af17c0c8 ran that way (the mailbox replies were taken by Zephyr's ISR;
`driver/docs/rpi4-v3d.md`, "Measured on the board").

A leftover `/boot/firmware/yakogl-*.bin` or a non-empty `tryboot.txt` refuses the next run; `tools/board.sh pi4 status` shows both. `BOARD_HDMI_TIMINGS` must be the lab's 17 fields (never `1920x720`; `board.sh` refuses anything that is not 17 integers, #905). If the cube rows of the GLES2 tree (T3, T4) fail, read `docs/v3d-noseamless-cube.md`.

## 5b. Raspberry Pi 5 (V3D 7.1), Zephyr only: naming the refusals

The Pi 5's dEQP-GLES2 images are the blocks of `pi5-full-tree.txt`
(`pi5-deqp-images.sh` builds them, `tools/board.sh pi5 tree` runs them). A
product `gpu-v3d71` build refuses shapes the 7.1 table has not taken, so a
record's non-passes are named, not counted: `pi5-family-refusals.txt` lists
the expected ones, one line per family (cause, where its text occurs, and per
image the case globs and the number of cases a board run showed), and

```
python3 -I tools/cts/pi5-refusals.py SMALL=<console of the image> [LABEL=<file>]...
python3 -I tools/cts/pi5-refusals.py --check
```

prints per image which refusals were expected, which are new (one issue each:
a refusal no family names, a family's text outside its scope, more cases than
its `=N`, a non-pass with no refusal line) and which expected ones did not
appear (the table may have taken the shape: the line then leaves the file).
A record is the image's console (`yakogl/v3d71: draw refused: ...`,
`online shaderc: ...`, `0:<line>: ...` and dEQP's `<Status> (<text>)` lines,
the forms `cts-refusals.py` reads in a .qpa) or a `<case><TAB><refusal>` file.
`--check` compares the file with the tree table, the mustpass list and the
refusal texts of `src/v3d/*.rs`. `pi5-refusals-selftest.sh` runs both on
synthetic records, without a board. The file carries no count of a run
beyond the measured scope of each family.

## 6. NanoPC-T6 (Mali-G610 over panthor, Armbian)

The NanoPC-T6 (RK3588) runs dEQP-GLES2 as a Linux process on the board's own
Armbian, not in a Zephyr image: `deqp-gles2` loads `libGLESv2.so.2` and
`libEGL.so.1` of the Mali back end (`gpu-mali`) and reaches the GPU through the
panthor kernel driver (`/dev/dri/renderD128`). Issue #20 holds the board's open
work; `driver/docs/nanopc-t6-mali.md` is the board note. The scripts:

- `tools/mali/panthor-gles/` (`build.sh <outdir>`, `check.sh <outdir>`): the
  `libGLESv2.so.2` / `libEGL.so.1` pair for `aarch64-unknown-linux-gnu`
  (`tools/mali/panthor-gles/README.md`). Its constructor prints
  `yakogl-mali: loaded` on stderr, and `yakogl-mali-exit:` when the process
  ends.
- `mali-deqp-build.sh --out DIR [--gles-lib DIR] [--dry-run] [--allow-dirty]`:
  cross-builds `deqp-gles2` (VK-GL-CTS at `CTS_COMMIT` with
  `cts-yakogl-target.patch`) for the board's Armbian into the `DIR` the runner
  takes as `--build`: `deqp-gles2`, `data/gles2/`, `mustpass`, `lib/` (the pair
  of `tools/mali/panthor-gles`, copied from `--gles-lib`, not built here) and
  `build.txt` (`commit=`, `dirty=`, `cts=`, `toolchain=`, `glibc_max=`,
  `glibcxx_max=`, `cxxabi_max=`, `build_seconds=`). It uses Debian trixie's
  `g++-14-aarch64-linux-gnu` (`MALI_DEQP_TOOLCHAIN` in `deps.toml`) and fails
  when a symbol of `deqp-gles2` needs more than the board's GLIBC 2.41,
  GLIBCXX 3.4.33 or CXXABI 1.3.15, or when the program links `libGLESv2` or
  `libEGL` directly. The tree must be clean (`--allow-dirty` is for local tests
  and marks `build.txt` `dirty=yes`). `--dry-run` prints every step and runs
  none. `CTS`, `TOOLCHAIN`, `BUILD` and `JOBS` are environment; the script's
  header lists them. It has no self-test.
- `mali-deqp-run.sh`: the runner. `BOARD_HOST=<user>@<t6> tools/cts/mali-deqp-run.sh
  --build DIR --out SLICEDIR --rows A-B [--tree F] [--session S1..S4|smoke]
  [--dry-run]`. `DIR` is a cross-build directory (`deqp-gles2`, `data/`,
  `build.txt` with a `commit=` line, `lib/` with the pair); a real run
  refuses unless that commit is on `origin/main` (exit 6). One tree row is
  one chunk: one `deqp-gles2` process over the row's mustpass cases, started
  under `setsid` and `timeout` from `/root/yakogl-mali/<sha8>/` (staged for the
  run and removed at its end; `/tmp` is tmpfs on the board), between
  `/dev/kmsg` markers with a `dmesg -w` capture around them. A process that
  stops early (a crash, the timeout) is followed by a fresh one over the cases
  no process began. After each chunk it checks that the board still answers
  ssh and that `boot_id` is unchanged; a board that does not ends the run
  (exit 8 or 7, nothing retried) and the rest is `Lost board-lost`. It takes
  the board lock and refuses while a process holds the render node (exit 3).
  The exit codes are listed at the head of the script.
- `mali-deqp-selftest.sh`: the runner against a fake board (a fake `ssh` and
  `scp` on PATH, fixtures in `testdata/mali-deqp-run/`, its `README.md`): a
  clean run, a crash with resume, a hang, a panthor job-timeout line, a missing
  `yakogl-mali: loaded` line, lost ssh, a commit not on the main ref, `--dry-run`
  making no ssh call, and a slice that keeps no host name or address. About
  20 s, host only.
- `mali-kmsg.py [--json] [FILE|-]`: classifies the panthor lines of a kernel
  capture into one `kmsg: resets=N timeouts=N mmu_faults=N fw_faults=N
  gpu_faults=N other_panthor=N first=<line>` line (the patterns come from the
  panthor sources; `docs/notes/mali-panthor-kmsg.md` says what the driver logs on
  a reset, a fault and a job timeout). `mali-kmsg-selftest.sh` checks it on the
  captures in `testdata/mali-kmsg/`.
- `mali-gles2-tree.txt`: the tree table of the four sessions; `--tree`
  defaults to it.
- `mali-deqp-tally.py --check-cover|--tally [--markdown]`: the slices -> the
  cover check and the tally by status and cause, printed for the reader (no
  document keeps a copy, #25294; `docs/es2/board-recipe-mali.md` section 7).
  `mali-deqp-tally-selftest.sh` runs its `--self-test` on
  `testdata/mali-deqp/`.
- `mali-slice-readme.py [--write|--check] SLICEDIR`: the `README.md` of a
  committed `t6-gles2` slice, from its `meta.txt`, `chunks.tsv`, `results.tsv`
  and `kmsg/`: session, rows, commit, kernel and library, the dEQP status
  counts, the Lost counts by reason, the chunks that were not done or had
  kernel lines, resets or a changed `ssh_after`/`boot_same`, and the runner
  command with `BOARD_HOST` left as a placeholder. Bare it prints, `--write`
  writes `SLICEDIR/README.md`, `--check` exits 1 unless that file equals the
  output; input with an address or `user@host` is refused (exit 2).
  `mali-slice-readme-selftest.sh` checks it on `testdata/mali-slice-readme/`.
- `python3 -I mali-rerun-tree.py [--mustpass FILE] [--max N] [--prefix P]
  [--reason R]... SLICE... > rerun.txt`: a tree table (the form of `mali-gles2-tree.txt`,
  labels `T6RR001`..., `I95RR001`... for slices with `board=verdin-imx95`,
  `--prefix P` overrides; a mix of boards exits 2) of the Lost cases of the slices, once each and in
  mustpass order, for a rerun session read with the runner's `--tree`. A
  `chunk-crash` or `chunk-hang` case is a row of its own; `board-lost` and
  `not-run` cases fill rows of at most `--max` (default 400); `--reason`
  keeps only the Lost cases with that reason. A Lost case missing from the
  mustpass list exits 1, an unreadable slice 2. Run its rows with the
  runner's default session (`adhoc`) or `smoke`.
  `mali-rerun-tree-selftest.sh` compares its table with
  `testdata/mali-rerun-tree/expected.txt`.
- `python3 -I mali-family-tree.py [--mustpass FILE] [--families FILE] [--max N]
  [--refusal TEXT]... SLICE... > rows.txt`: a tree table (labels `T6RF001`...)
  of the cases whose first refusal in the slices' `refusals.tsv` is a
  compile refusal, one family per row group (`mali-family-refusals.txt` maps
  refusal texts to families), for reruns of one family;
  `docs/notes/mali-deqp-families.md` section 17 counts them.
  `mali-family-tree-selftest.sh` checks it, and the families file on the
  board refusals of `testdata/mali-family-tree/messages.tsv`.
- `mali-deqp-e2e-selftest.sh`: the runner's slices on its fake board (three
  runs over a 7-case tree in `testdata/mali-deqp-e2e/`: clean with a dEQP
  Fail, a hang, a crash) through `mali-deqp-tally.py`: `--check-cover` passes
  and fails on a removed case, a short chunk row or emptied `kmsg`/`resets`/
  `ssh_after`; `--tally` agrees with awk over `results.tsv`; `--markdown`
  equals a pinned fixture. About 15 s, host only.

Nothing in them names a machine. The board comes from the farm's lease
(`target:nanopc-t6`, over ssh), and `BOARD_SSH_OPTS` (optional) is passed to
`ssh` and `scp`; the console lease is `target:nanopc-t6-console`. The runner
takes the same board lock as `tools/mali/panthor/run-on-board.sh`, so spell
`BOARD_HOST` the same way as that script does.

```sh
tools/cts/mali-deqp-run.sh --dry-run --build <build dir> --out <slice dir> --rows 1-1
tools/cts/mali-deqp-selftest.sh     # prints "mali-deqp-selftest: N checks passed"
tools/cts/mali-kmsg-selftest.sh
tools/cts/mali-slice-readme-selftest.sh
tools/cts/mali-rerun-tree-selftest.sh
tools/cts/mali-deqp-e2e-selftest.sh
```

The gate runs all of them: each declares its own row in its header.

`--dry-run` makes no ssh call and writes nothing: it lists the rows and cases it
would run, says whether the build's commit is on `origin/main`, and goes on
past that where a real run stops. Run it with `--rows 1-1` on a build directory
before taking the board. A real run writes a slice (`tools/cts/log/README.md`,
"t6-gles2 slices") and keeps its raw logs, unredacted, in `RAW_DIR` (default
`build/mali-deqp-run/<slice name>/`, ignored by git). A crash, a hang or a GPU
fault must leave the board usable over ssh; the chunk's `status`, `resets` and
`ssh_after` say whether it did.
