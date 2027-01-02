<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# glmark2-es2 on Zephyr: the performance measure

YakoGL's performance is measured with a standard benchmark, never with our
own demo's frame rate (the user's rule, 2026-10-03). A speed claim is a
same-board glmark2 run; the public scores in section 3 are other stacks under
other conditions, listed for reference only. The benchmark is **glmark2-es2**: Linaro's OpenGL ES 2.0
benchmark, https://github.com/glmark2/glmark2, used here at commit
`22c527cb0556f3a1ac4445aaa52cc532760928d5` (2025-09-29, version 2023.01).

Licence: glmark2 is GPL-3.0-or-later (libmatrix MIT); Apache-2.0 may be combined with it; upstream is fetched at build at commit `22c527cb0556f3a1ac4445aaa52cc532760928d5`, not committed.

The image is `driver/samples/zephyr/glmark2/`. Upstream is compiled by path,
unchanged except one file (`libmatrix/util.cc`, patched in the build
directory).

**The stage-2 criterion** (`ROADMAP.md`, section 2). On each board (AM62P,
Raspberry Pi 4, i.MX8MP), booted from its own storage with no host,
glmark2-es2 at 800x600 runs all 33 scenes with no failed scene, no GL error
and no scene out of GPU memory; every scene's picture is checked; a frame
rate is recorded for each scene. The scores, the ms a frame and the commit
each was measured at are in the run records (the newest slice per board under
`tools/cts/log/`); this document keeps none.

**What the sample's own verdict checks, and what it does not.** The
`glmark2: PASS` line (`board_finish`) and the record's status are a pass when
at least one scene ran, **no scene failed** (set-up failed) and every scene
that ran drew at least one frame (`run_passes`,
`driver/rust/src/board/glmark2_list.rs`; the score plays no part, and a run
whose scenes all drew slower than 1 FPS scores 0 and passes). It does **not**
fail on an unsupported scene (the run prints "no scene failed; N unsupported,
left out of the score (not a pass or a fail)"), on a GL error or an
incomplete-texture draw (counted and printed, never a verdict), on a scene
that ran out of GPU memory (a console line only), on a black or wrong
picture, or on a list shorter than 33 entries. So a PASS is not the
criterion. The criterion is checked from the tally and the record: the
summary line's counts (33 ran, 0 failed, 0 unsupported), the GL error
counters, the per-scene bad lines (GL error, incomplete texture, refused
draw, out of GPU memory, refused tiled copy) and the picture judgement, all
read by `tools/cts/common-tally.py` (the glmark2 block of a GM row,
"Reading a run" below), and the ms a frame per scene by
`tools/cts/glmark2-ms.py`.

## 1. What glmark2-es2 needs, and what the port gives it

Paths are in the upstream tree (`src/`) at the pinned commit.

| Need | Where upstream asks | In the image |
|---|---|---|
| C++17, exceptions, RTTI, iostreams, `std::map`/`std::string`, `std::filesystem::path` | `meson.build:4` (`cpp_std=c++17`), `-DUSE_EXCEPTIONS` (`src/meson.build`), `libmatrix/util.h:21` | full libstdc++ of the Zephyr SDK 1.0.1 (GCC 14.3), as dEQP has (`prj.conf`). `std::filesystem::path` is in its `libstdc++.a`. |
| A window system ("flavour"): a `NativeState` | `native-state.h:28-70`; `main.cpp` picks one per flavour | **ours**: `NativeStateBoard` in `driver/samples/zephyr/glmark2/src/main.cpp`. The window is a `struct gles_native_window` on `board_window(W, H)`; `flip()` is `board_show()`. |
| EGL + GLES through dlopen/dlsym and glad | `gl-state-egl.cpp:38-49` (`load_proc`), `:326-331` (`dlopen` libEGL), `:665` (libGLESv2) | **ours**: `include/dlfcn.h` + `driver/samples/zephyr/glmark2/src/platform.c`. `dlsym` is YakoGL's `eglGetProcAddress`, which answers for every EGL and GL entry point (`src/gl/egl.rs:3272`). |
| `EGLNativeWindowType` | glad's `EGL/eglplatform.h` has no Zephyr arm | YakoGL's `include/` comes first, so glad uses YakoGL's `eglplatform.h` (`struct gles_native_window *`). |
| The canvas | `canvas-generic.cpp` (CanvasGeneric over a NativeState and a GLState) | upstream, **unchanged**, with upstream's `GLStateEGL`. |
| Data files: `get_resource` (`std::ifstream`), `list_files` (`std::filesystem::directory_iterator`) | `libmatrix/util.cc:233-256` | **patched** (`patches/libmatrix-util-zephyr.patch`): an istream over the linked-in bytes (in place, seekable) and the linked-in paths, on the model of upstream's own ANDROID arm (`util.cc:257-324`). |
| CPU count, process times, idle time | `util.cc:326-381` (`sysconf`, `getrusage`, `/proc/uptime`) | patched: `arch_num_cpus()`; process times are NaN (not measured), so a `--results cpu` line prints `nan`, never a made-up zero; idle time 0.0, as upstream returns when `/proc/uptime` is missing. |
| `getopt_long`, `optarg` | `options.cpp:26,282` | Zephyr's `CONFIG_POSIX_C_LIB_EXT` + `CONFIG_GETOPT_LONG`. `include/getopt.h` adds `<unistd.h>` for `optarg`, as glibc's getopt.h does. |
| `isatty(fileno(stdout))` (colour or not) | `libmatrix/log.cc:126,149,169,189` | Zephyr has no `isatty` with picolibc. `driver/samples/zephyr/glmark2/src/platform.c` answers "not a terminal", so the UART log has no colour codes. |
| `M_PI` | `scene-build.cpp:175`, `model.cpp:282`, ... | `_GNU_SOURCE`, as g++ predefines on Linux. Zephyr's `_POSIX_C_SOURCE=200809L` alone hides picolibc's XSI names. |
| PNG/JPEG decoding | `image-reader.cpp` (libpng, libjpeg-turbo) | upstream's bundled `src/libpng`, `src/zlib`, `src/libjpeg-turbo` (the file lists of their `meson.build`). zlib gets `Z_HAVE_UNISTD_H`, as its configure sets on POSIX. |

Nothing a scene uses is stubbed. `shared-library.cpp`, `options.cpp`,
`results-file.cpp` and `text-renderer.cpp` are compiled as they are.
`--results-file` needs a file system and is refused. The show-fps and title
decorations draw extra text over every frame, which the published runs do
not have, so they are refused too.

### The scenes (`default-benchmarks.h:44-76`: 33 entries, 10 s each, `scene.cpp:49`)

| Scene (entries) | What it stresses | Data files |
|---|---|---|
| build (2: `use-vbo=false/true`) | vertex throughput, client arrays against VBOs | `models/horse.3ds` |
| texture (3: nearest, linear, mipmap) | texture filtering | `models/cube.3ds`, `textures/crate-base.png` |
| shading (4: gouraud, blinn-phong-inf, phong, cel) | per-vertex and per-pixel lighting | `models/cat.3ds` |
| bump (3: high-poly, normals, height) | normal and height maps against geometry | `models/asteroid-{low,high}.3ds`, `textures/asteroid-*.png` |
| effect2d (2: 3x3 and 5x5 kernels) | fragment convolution over the whole window | `textures/effect-2d.png` |
| pulsar (1) | blending, many small quads | none (`texture=false`) |
| desktop (2: blur, shadow) | render-to-texture composition passes | `textures/desktop-*.png`, `effect-2d.png` |
| buffer (3: map / subdata, interleave) | buffer-object updates | none. **Two of the three need GL_OES_mapbuffer** (`scene-buffer.cpp:330-337`). |
| ideas (1) | many draw calls, a classic animated scene | none (data in `scene-ideas/*.cc`) |
| jellyfish (1) | vertex animation, 32 caustics textures, blending | `models/jellyfish.jobj`, `textures/jellyfish*.png` |
| terrain (1) | a multi-pass render-to-texture chain, vertex texture fetch (`scene-terrain.cpp:238-250`) | `textures/terrain-*.jpg` |
| shadow (1) | a depth-texture shadow map (needs GL_OES_depth_texture, `scene-shadow.cpp:479-486`) | `models/horse.3ds` |
| refract (1) | two FBO passes, a depth texture (`scene-refract.cpp:92-99`) | `models/bunny.obj`, `textures/nasa1.png` |
| conditionals, function, loop (3 + 2 + 3) | branches, function calls and loops in shaders | none |

**Extensions and limits that decide part of the score** (read from our tree;
the results are in the run records):
- GL_OES_mapbuffer is advertised and `glMapBufferOES` exists; without it
  `buffer:...update-method=map` (2 of 33 entries) is "Unsupported".
- GL_OES_depth_texture is advertised with `REPORT_ES2` on every GPU
  (`DEPTH_TEXTURE_EXTENSIONS`, `src/core/gl_extensions.rs`); without it shadow and
  refract (2 of 33) are "Unsupported". glmark2's shadow also needs a
  depth-only framebuffer on the V3D (`DRAWS_WITHOUT_COLOUR`, gl_test case 177).
- terrain needs vertex texture units. YakoGL reports 16
  (`GLES_VS_TEX_UNITS` in `src/core/backend.rs`, 16 on the GC7000 too; the
  `gc_debug_vs_units16` switch that selected 8 is gone).

### The score

- Per scene, `Scene::average_fps()` is frames / elapsed seconds, truncated to
  an unsigned integer (`scene.cpp:139-142`). The clock starts after the
  scene's `load()` and `setup()` (`scene.cpp:246-251`), so set-up (shader
  compiles, texture decoding) is not timed.
- The score is the integer mean of those values **over the scenes whose
  set-up succeeded** (`main-loop.cpp:115-120`, `:53-58`). A scene that is
  unsupported or fails is left out of both the sum and the count, so a run
  with fewer scenes can score higher. Our summary line prints the counts.
  The run's verdict (`board_finish`) is a fail when no scene ran, a scene
  failed or a scene drew no frame; neither the score nor an unsupported scene
  fails it (see the criterion above).
- A scene whose set-up logged a failed shader compile or program link
  (glmark2's `Error: Failed to add vertex shader`, `... fragment shader`,
  `Failed to link program`, from `Scene::load_shaders_from_strings`,
  `scene.cpp:313-339`) fails, like a set-up that returned false: its result
  is `Set up failed`, it draws no frame and is left out of the score. Most
  scenes stop their set-up there themselves; terrain goes on and draws
  with the program that did not link, and glmark2 then reads its mesh's
  attribute locations, never set, at address 0 (#11424). The sample
  (`after_scene_setup` in `main.cpp`) and the host harness
  (`tools/hostharness/glmark2/host_main.cpp`) apply the rule to the same
  lines. A scene that builds all its shaders is not touched by it.
- The printed per-scene FPS is `ceil(1 / average frame time)`
  (`main-loop.cpp:178`), which rounds the other way from the score's
  truncation.

### What a run prints (UART on the AM62P and the Pi 4; the i.MX8MP: section 2, "Per scene without a console")

Besides upstream's lines the sample prints, per scene, `glmark2-mem:` (before
the entry's set-up and again after it: `entry N <when>: <GPU memory line>`),
then after the scene's result line `glmark2-frame:` (the cost per frame),
`glmark2-steps:`, `glmark2-counters:`, `glmark2-jobs:` (where the image
carries them) and `glmark2-picture:` (the picture value, below). An entry
that is unsupported or failed prints `glmark2: entry N <scene>: unsupported`
or `... failed, why <w>` and has no frame or picture line
(`log_scene_result` in `driver/samples/zephyr/glmark2/src/main.cpp`).
When the last scene is done, one `glmark2-fixed:` line per scene that ran
("The picture at a fixed scene time", below).
At the end, from the score line on, one block that fits the record screen
("The list at the end", below).

```text
glmark2: upstream 22c527cb... (2023.01), size 800x600, args ""
=======================================================
    glmark2 2023.01
=======================================================
    <canvas.print_info(): GL_VENDOR, GL_RENDERER, GL_VERSION, surface config, size>
=======================================================
[build] use-vbo=false: FPS: <n> FrameTime: <ms> ms        (one line per scene, upstream's)
...
glmark2-fixed: [build] use-vbo=false: at 9750 ms: ...      (one per scene that ran)
...
=======================================================
                                  glmark2 Score: <n>
=======================================================
glmark2: GL error <k> of <e>: 0x.. in gl.., entry <n>      (one per kept error, at most 8, below)
glmark2: score <n>: <r> scenes ran, <f> failed, <u> unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets <g>, GL errors recorded <k>
glmark2: GL errors raised <e>, draws that sampled an incomplete texture <i>
glmark2-list:  0 build:use-vbo=false ran <fps> fps  1 ...  (two entries a line)
glmark2-list: why 2-4: link: <reason>                      (each reason once)
yk-record: 594b12.. ...                                   (kind GLMARK2: the verdict)
glmark2: PASS | glmark2: FAIL rc=<rc>                      (board_finish)
```

The banner and upstream's per-scene lines go to the C++ standard streams,
which reach the UART but not `printk`: a board's record screen (the
NanoPC-T6's) shows the sample's own lines only.

### The list at the end (`glmark2-list:`)

A run read from its record screen alone (the NanoPC-T6: no UART wired, the
screen shows the console's last lines over the window,
`driver/docs/nanopc-t6-display.md`, "The record screen") needs, per entry of
the benchmark list, whether it ran and why not, on the last screen. Each
scene prints six or more lines, so the per-scene lines never fit it. After
the score banner the sample prints one block, worded by the driver crate
(`driver/rust/src/board/glmark2_list.rs`, through `yd_gm_list_block`). The
score lines come first:

```text
glmark2: score <n>: <r> scenes ran, <f> failed, <u> unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets <g>, GL errors recorded <n>
glmark2: GL errors raised <n>, draws that sampled an incomplete texture <n>
```

then the list part. The NanoPC-T6's run of the default list on 2026-11-24
halted in terrain (entry 22) on a fatal error, and the fatal path printed
the list part; this is it, as the crate's test
`the_board_run_of_the_default_list_reads_on_one_screen` words it:

```text
glmark2-list:  0 build:use-vbo=false     ran 120 fps      1 build:use-vbo=true      ran 121 fps
glmark2-list:  2 texture:texture-filte.. failed link      3 texture:texture-filte.. failed link
glmark2-list:  4 texture:texture-filte.. failed link      5 shading:shading=gouraud ran 121 fps
glmark2-list:  6 shading:shading=blinn.. failed fragment  7 shading:shading=phong   failed fragment
glmark2-list:  8 shading:shading=cel     failed fragment  9 bump:bump-render=high.. failed fragment
glmark2-list: 10 bump:bump-render=norm.. failed fragment 11 bump:bump-render=height failed fragment
glmark2-list: 12 effect2d:kernel=0,1,0.. failed fragment 13 effect2d:kernel=1,1,1.. ran 121 fps
glmark2-list: 14 pulsar                  ran 121 fps     15 desktop:effect=blur     ran 121 fps
glmark2-list: 16 desktop:effect=shadow   ran 121 fps     17 buffer:interleave=fal.. ran 120 fps
glmark2-list: 18 buffer:interleave=fal.. ran 120 fps     19 buffer:interleave=true  ran 120 fps
glmark2-list: 20 ideas                   failed vertex   21 jellyfish               failed fragment
glmark2-list: 22 terrain                 no end
glmark2-list: why 2-4: link: a texture coordinate other than a vec2 varying read whole or two cons..
glmark2-list: why 6 8-11: fragment shader: a constant operation on or to a value that is not a fin..
glmark2-list: why 7: fragment shader: a constant product in a shape Mesa's algebraic rules move or..
glmark2-list: why 12: fragment shader: a fragment shader texture look-up beside another in a form ..
glmark2-list: why 20: vertex shader: control flow (if, a loop, a return before the end) is not low..
glmark2-list: why 21: fragment shader: a fragment shader operand of a form or in a place no refere..
```

That image drew terrain after its fragment shaders were refused and read
address 0 in glmark2's `Mesh::render_vbo` ("The score", above). With the
rule of #11424 terrain ends `failed fragment` and the run goes on to entry
32: on the host harness's Mali build terrain now ends `failed` (exit 3, no
frame) where it ended with signal 11. On a board the rule has run once, a
development run on the NanoPC-T6 (a jump from Linux, 2026-11-24, #11424):
entries 0 to 32 were listed and the score line printed. No run booted from
a board's storage has it yet.

- The score line ends at the list's size; the window, whether it was shown,
  the GPU resets and the GL errors recorded follow on a line of their own.
- Two entries a line, in list order. An entry is its index (as in the
  `glmark2: entry N` and `glmark2-mem: entry N` lines), a name and the
  result: `ran <n> fps` (the FPS integer of upstream's line), `failed
  <step>` (vertex, fragment, link, file, other), `unsupported`, or `no end`
  (the entry a run ended inside, below). The index is the entry's identity;
  the name is a help, cut to its cell: the scene and the fewest of its
  options that tell it from the other entries of the same scene (an option
  every such entry sets first: `desktop:effect=blur`, not `blur-radius=5`).
- Then each distinct failure reason once: the entries that share it (a run
  of three or more as a range), the step in words and glmark2's first error
  in the set-up without its own head (a refused shader's log, the linker's
  log, or the error line). When the whole reason does not fit the line, its
  last clause does (after its last `: `; for the online compiler's nested
  log, the compiler's own words); still too long, it ends in `..`.
- As many reasons as the rows left allow; when some are not shown, the last
  line says `<n> more reasons not shown`. A list too long for its rows shows
  its last entries under `<n> earlier entries not shown`.
- A pass with unsupported entries ends the block with the "no scene failed;
  N unsupported" line.

**Why it fits.** The bound is the record screen's, named once in the crate:
over the benchmark's 800x600 window (`WINDOW_W`, `WINDOW_H`) the screen
draws 37 text rows of 100 characters (`record_screen::cols`, `rows`), the
first the head and the last the record, so 35 for console lines
(`record_screen::console_rows`, which the screen's own test ties to
`Ring::draw`). Every line of the block is at most 100 characters, so none
wraps. After the block `board_finish` prints at most 7 lines (the sample's
record, an APP record when the GPU was reset, `shaderc: keep`, `yakogl:
draws refused`, PASS or FAIL, `board: holding`, `board: screen state` on the
T6), which leaves the block 28 lines: the three score lines, 24 for the list
and its reasons, the pass line. The default list takes 17 rows of entries,
so 7 rows of reasons. The crate's test `the_worst_run_fits_the_record_screen`
holds the rule for the worst run: all 33 entries failed with reasons of
their own (6 shown, then "27 more reasons not shown"), unsupported entries
and an entry with no end, a pass, every counter at its largest, the
`board_finish` lines at their largest: every line at most 100 characters
and printable ASCII, the block with `board_finish`'s lines at most 35 lines,
and with the eight `glmark2: GL error <k> of <n>` lines before the score
line (printed before it for this reason) inside the ring's 47. The form is
the same for every window: on a wider one the lines are shorter than its
rows.

The readers of the console (`tools/cts/glmark2-ms.py`, `common-tally.py`,
`mp2-glmark2-tally.py`, `x2-scene-table.py`, `pr-regress-compare.py`, the
end lines of `tools/board.sh`) match no list line: no `[scene]` form, no
`FPS:`, no `glmark2: ` prefix. `mp2-glmark2-tally.py` reads the score line
in both forms and the window from its own line.

**A run that does not end.** The sample keeps the list part as it stands
as text (each entry joins it at its set-up with no end yet), and
`board_last_lines()` (`yakogl_board.h`) prints it in the same form. The T6
board layer calls it from its fatal error handler, under Zephyr's register
lines and the `board: fatal error` line, and when its watchdog feeder stops
(a hang, the lifetime's end), right before it draws the record screen;
`main()` calls it after a C++ exception. The list part has at most 24
lines, so the screen shows it with the lines before it. Before this the
screen after a fatal error held the register lines and the last scene's own
lines only: the ran scenes' FPS (upstream's lines) never reach `printk`.

## 2. The port

```text
driver/samples/zephyr/glmark2/
  CMakeLists.txt     checks GLMARK2_SRC is the pinned commit with no local change;
                     builds upstream's common sources + glad + gl-state-egl and the
                     three image libraries as static libraries (upstream's warnings);
                     links the 134 data files with .incbin (glmark2_assets.S,
                     generated in the build directory)
  Kconfig            GLMARK2_SIZE (default 800x600), GLMARK2_ARGS (default empty:
                     the default list), GLMARK2_FRAME_DUMP (below) and
                     measurement knobs, among them GLMARK2_PVR_ONE_KICK_IN_FLIGHT
                     and the Vivante one-boot A/B options ("The Vivante
                     one-boot A/B images", below); off for a score
  prj.conf           C++ runtime, POSIX getopt, online shader compiler, 1 MiB stack,
                     96 MiB heap, board lifetime 900 s (CONFIG_YAKOGL_BOARD_LIFETIME_S)
  boards/            a .conf (and, where the board needs one, an .overlay) per
                     board: Verdin AM62P, Verdin iMX8M Plus, Verdin iMX95,
                     Raspberry Pi 4, NanoPC-T6, Armadillo-X2 and STM32MP257F-DK. The common
                     set builds this image for the first three only
                     (`common-images.sh`)
  patches/libmatrix-util-zephyr.patch
  include/           dlfcn.h, getopt.h, unistd.h, glmark2_platform.h
  src/main.cpp       NativeStateBoard, the run, the outcome counts, the list at
                     the end, board_finish
  src/platform.c     dlopen/dlsym, the data-file table, isatty, the scene clock's pin
```

Build (the Verdin AM62P):

```sh
git clone https://github.com/glmark2/glmark2 build/glmark2-upstream
git -C build/glmark2-upstream checkout 22c527cb0556f3a1ac4445aaa52cc532760928d5
west build -p always -d <ws>/build/gm2-am62p -b verdin_am62p/am62p54/a53 \
    driver/samples/zephyr/glmark2 -- \
    "-DZEPHYR_MODULES=$(tools/cts/zephyr-modules.sh <ws>)" \
    -DGLMARK2_SRC=$PWD/build/glmark2-upstream
RUN_BOUND=960 tools/board.sh am62p run <ws>/build/gm2-am62p/zephyr/zephyr.bin <logdir> glmark2
```

Build and run (the Verdin iMX95, Mali-G310, 800x600 on the X12 panel):

```sh
west build -p always -d <ws>/build/gm2-imx95 -b verdin_imx95/mimx9596/a55 \
    driver/samples/zephyr/glmark2 -- \
    "-DZEPHYR_MODULES=$(tools/cts/zephyr-modules.sh <ws>)" \
    -DGLMARK2_SRC=$PWD/build/glmark2-upstream
RUN_BOUND=1200 BOARD_END_RE='^glmark2: (score [0-9]+: |FAIL rc=)' \
    tools/board.sh imx95 run <ws>/build/gm2-imx95/zephyr/zephyr.bin <logdir> glmark2
```

`RUN_BOUND=1200`: the 33 scenes of 10 s plus the online compiler's time on
the A55 (the image's lifetime is 1200 s, `boards/verdin_imx95_mimx9596_a55.conf`).
`board.sh` has no end regex for imx95 images (its `END_RE_DEFAULT` is empty),
so `BOARD_END_RE` matches the sample's two verdict lines, `glmark2: score N: `
and `glmark2: FAIL rc=`. **These board.sh settings have not been exercised on
the iMX95**: the runs (2026-11-28, main `e9ba85af` and main `45cc999e`)
were started by hand from the U-Boot prompt or through U-Boot's one-shot hook
`yako_once` (`ext4load mmc 0:2` and `go`). The GPU carve-out
(`CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=109674496`) peaked at 31,268 KiB of
107,104 KiB at `45cc999e` (jellyfish, which now runs; 22,172 KiB on
2026-11-28), so about 74 MiB of it is unused; the libc heap's peak was not
measured. On Mali the default list's terrain is refused at glCompileShader
and then crashes the image (a NULL data abort in `Mesh::render_vbo`), so a
full-list run ends in a WDOG3 reset, not in an end line; a score recorded
for that board then comes from a list without terrain
(`CONFIG_GLMARK2_ARGS` in an extra conf file, `-DEXTRA_CONF_FILE`).

The common set's GM image is built from the checkout's HEAD by the stage
script, with `GLMARK2_SRC` naming the pinned upstream checkout (the build
refuses another commit or a modified tree, `driver/samples/zephyr/glmark2/CMakeLists.txt:46-71`):

```sh
GLMARK2_SRC=<glmark2 checkout> tools/cts/board-stage.sh <am62p|pi4|imx8mp> common
```

`board-stage.sh` builds the rows of `tools/cts/common-tree.txt` (GM: this
sample; GT: `gl_test`) through `tools/cts/common-images.sh` into
`build/common/<board>-<sha8>/` (`--dry-run` prints the cmake arguments and
builds nothing) and runs them with `tools/board.sh <board> tree`; the records
go to `records/<board>/common-<sha8>`. The Armadillo-X2 and the STM32MP257F-DK
have no glmark2 image in the common set (they build `gl_test` alone).

`RUN_BOUND=960`: the default list is 33 x 10 s plus set-up (shader compiles
take about 0.2 s each on the A53, `driver/samples/zephyr/deqp/README.md`), about 6-7 minutes, past
the runner's default 420 s bound.

### Why 800x600 on every board

- It is glmark2's own default (`options.cpp:37`), and the size of the
  published Pi 4 and i.MX8MP runs that give a size (section 3).
- It fits all three panels (1024x600, 1280x800, 1920x720), so the run is
  on-screen everywhere at the same pixel count.
- The common "--fullscreen 1920x1080" runs cannot be on-screen here (no panel
  has 1080 lines). For those, `GLMARK2_SIZE="1920x1080"` with
  `GLMARK2_ARGS="--off-screen"` renders into FBOs of that size (the AM62P
  window may be up to 8100 KiB, `driver/samples/zephyr/glmark2/boards/verdin_am62p_am62p54_a53.conf`).
  Off-screen is a different measurement from on-screen (section 3).
- Compare per pixel when the sizes differ (Mpx/s = fps x W x H / 10^6).

### The picture value (`glmark2-picture:`)

A score says how fast a scene ran, not that it drew the right picture. For
every scene that ran, one line gives what its last frame looked like, so two
boards (or a board and the host) can be compared per scene:

```text
glmark2-picture: <scene info string>: 800x600; probes c RRGGBBAA, tl RRGGBBAA, tr RRGGBBAA, bl RRGGBBAA, br RRGGBBAA; crc16 XXXX, crc16q XXXX; mean R G B; black yes|no
glmark2-picture: <scene info string>: absent (the readback failed)
```

- **Probes.** Five pixels, RGBA as 8 hex digits (R first): `c` the centre
  (400,300), `tl` (200,150), `tr` (600,150), `bl` (200,450), `br` (600,450);
  the size is the window's. Alpha depends on the window format (XRGB gives a
  constant), so judge R, G and B.
- **crc16** is CRC-16/CCITT-FALSE (poly 0x1021, init 0xffff) over the RGB
  bytes of a 40x30 grid: the centre of each 20x20 cell, row by row from the
  top, left to right. It is exact: any one-bit difference changes it. Equal
  crc16 means the same picture on that grid.
- **crc16q** is the same with each channel shifted right by 4. It survives
  rounding differences of up to a few levels between GPUs, but not a pixel
  that moves across a quantisation step; treat it as "probably the same".
- **mean** is the mean R, G, B (0..255) over the grid. It is the value to
  compare with a tolerance when the crcs differ (for example within 8 levels
  per channel); the probes serve the same purpose pixel by pixel.
- **black** is `yes` when every probe and grid pixel has R = G = B = 0: a
  scene that drew nothing. A real glmark2 scene is never all black, so
  `black yes` on a board means a lost picture. The host harness
  (`tools/hostharness/glmark2`) renders nothing, so it prints `black yes`
  with `crc16` of an all-zero grid: that is its expected value, not a
  failure.

The frame is read with `glReadPixels` after the scene's last `update()` and
before its last `eglSwapBuffers`, so the pixels are the frame the scene
ended on (the back buffer holds the next frame after the swap). The
readback's cycles are taken out of the sample's own `frame` figure: the
`glmark2-frame:` line's, and PERF page 0's, which is the same total. glmark2's
figures keep them: it reads its scene clock again when it tears the scene down
(`Scene::finish`), so the readback is inside the scene's FPS and frame time and
inside the score, as is the frame dump below where an image has it. The
readback waits for the last frame's render, so that frame's
`swap` (which would have waited) is shorter by that wait: one frame in N of
the `glmark2-frame:` means. The code is in `driver/samples/zephyr/glmark2/src/main.cpp`
(`capture_picture`) and, copied, in `tools/hostharness/glmark2/host_main.cpp`,
which prints the same line on stderr from the same probe and grid code;
change both together. The host reads the XRGB window buffer it gave EGL
instead of calling `glReadPixels` (after `glFinish`): its non-V3D back ends
map the window without a CPU view, so `glReadPixels` there raises
`GL_OUT_OF_MEMORY` (the gate's GL-error check, `glmark2_corpus`, fails on it).
A board whose EGL does not double-buffer the window and maps it without a CPU
view would print `absent (the readback failed)` and count one GL error per
scene: the first board run must show it.

### The picture at a fixed scene time (`glmark2-fixed:`)

The picture value is of the last frame of a timed run. A scene that moves
with the clock ends at another scene time in every run, so that value
differs between two runs of one image. For a picture that does not depend on
the board's speed, the image draws one more frame per scene:

```text
glmark2-fixed: <scene info string>: at 9750 ms: <the picture value>
glmark2-fixed: <scene info string>: at 9750 ms: absent (the readback failed)
glmark2-fixed: <scene info string>: at 9750 ms: absent (the set-up failed)
```

This is done after the timed run of the whole list (`FixedFrameLoop` in
`driver/samples/zephyr/glmark2/src/main.cpp`): the scenes' FPS, the score and
the `glmark2-picture:` lines are taken by then. Each scene that ran is set up
once more with its clock at 0, gets 39 `update()` calls at 250, 500, ... 9750
ms, and is drawn once and read back. The frame is not swapped. In an A/B image
it is the on arm's.

The clock is pinned in one place, `Util::get_timestamp_us()`
(`patches/libmatrix-util-zephyr.patch`, `glmark2_scene_clock_us`). Every
scene's time comes from it, the clocks that `[jellyfish]`, `[desktop]` and
`[ideas]` keep for themselves too, so every scene of the default list has a
fixed frame.

The scene time is that of the last frame of
`tools/cts/glmark2-host-pose.sh --dt 250`, which draws it on the host. That
script's patch pins `Scene`'s clock only: its `[jellyfish]`, `[desktop]` and
`[ideas]` pictures are not at this pose.

The lines are not judged and have no reference. GL errors and GPU resets of
these frames count in the run's end block. The frame dump, below, does not
cover them.

### The frame dump (`CONFIG_GLMARK2_FRAME_DUMP`, a picture for a page)

Where the console is the only way out (the AM62P has no network and no Linux
during the run), a scene's last frame can be sent over it as text. Off by
default and off in every gate and common-set image; set it with
`CONFIG_GLMARK2_FRAME_DUMP=y` and name one scene in `GLMARK2_ARGS` (for
example `-b shading:shading=phong`, the horse), because each scene prints its
whole window. At the picture value's place (after the scene's last `update()`,
before its last swap, and only when the readback worked) the image prints

```text
glmark2-fb: <scene info string> 800x600 begin
glmark2-fb: <y> <crc16 of the row's RGB, hex> <row>   (y = 0 is the top row)
glmark2-fb: end crc32 <hex>
```

`<row>` is the row's RGB888, losslessly, in the shorter of two forms
(`src/gm_fb_row.h`): base64 of its bytes, or `r:` and base64 of its pixels in
runs (a control byte c, then c + 1 pixels as they are for c < 128, or one pixel
that stands c - 126 times). No row refers to another. 800x600 is 1.9 MB of text
at most (minutes at 115200 baud), much less where rows have runs of equal
pixels, so the time a dump takes depends on how well the scene's rows
compress. The scene waits for it, and **the wait counts in glmark2's own FPS,
frame time and score** ("The picture value", above), while the sample's own
`frame` figure (the `glmark2-frame:` line and PERF page 0) leaves it out. The
score of a dump image is not a measurement. Every row has its
number and a CRC-16/CCITT-FALSE (the picture value's), and the end line has
the CRC-32 of all rows, so a lossy UART costs the rows it touched and says
which. `tools/cts/glmark2-fb.py <console log> <out.png> [--scene SUBSTRING]` (or
`--all <console log> <png directory>` for every scene of one log, or
`--rundir <run directory> <png directory>`) writes the
PNG (damaged or missing rows magenta), lists those rows and exits 1; rerun the
board then, pixels are never patched. With every row good it checks the crc32,
then recomputes the probes, crc16, crc16q and mean of the scene's
`glmark2-picture:` line from the dumped pixels: the picture is what the
picture value described. `glmark2-fb.py --self-test` (a gate row of its own) decodes a synthetic log.

### The data files, per board

All 134 files of `data/shaders`, `data/models` and `data/textures`:
9,420,183 bytes, linked in as they are. Decoding them offline into raw
pixels was considered and rejected. The PNG textures decode to 21.9 MB and
the three JPEGs to 2.4 MB: 24.3 MB, about 4.6 times the 5.28 MB of compressed textures. Upstream's
own readers would also no longer be the ones running. Decoding happens in a
scene's set-up, which is not timed (section 1, the score).

The image sizes, RAM footprints and which boards ran which image are
volatile; they are in the run records (not here). What the layout
fixes:

| Board | RAM region the image sits in |
|---|---|
| Verdin AM62P | the 96 MiB heap, the window buffer (up to `CONFIG_YAKOGL_BOARD_WINDOW_MAX_KB=8100`) and the 1 MiB stack, `driver/samples/zephyr/glmark2/boards/verdin_am62p_am62p54_a53.conf` |
| Verdin iMX8M Plus | the 256 MiB RAM region; no UART: the GLMARK2 record carries the numbers (section 2) Today's i.MX8MP board runs are measured on the Armadillo-X2 (`tools/board.sh x2`, same SoC and GPU), the Verdin being off the farm. |
| Verdin iMX95 | the 512 MiB window at 0xd0000000 (`zephyr,sram`; 256 MiB until issue #25233, which the image filled): 96 MiB heap (`prj.conf`), the 104.6 MiB (107,104 KiB) Mali carve-out with the window memory (`driver/samples/zephyr/glmark2/boards/verdin_imx95_mimx9596_a55.conf`); peak 31,268 KiB of 107,104 KiB at main `45cc999e` (2026-12-03, jellyfish; 22,172 KiB in the first run, 2026-11-28, main `92344e4d`) |
| Raspberry Pi 4 | `&sram0` of 288 MiB from 0x200000 (`driver/samples/zephyr/glmark2/boards/rpi_4b.overlay`, ends at 0x12200000, below the firmware's 0x3c100000); the V3D carve-out is 96 MiB (refract's peak and terrain's NPOT chains); kernel VM 512 MiB. The earlier 224 MiB region at a 48 MiB carve-out took 194,192 KiB |
| NanoPC-T6 | Linux, not this image for the stage-2 benchmark (section 4); `driver/samples/zephyr/glmark2/boards/nanopc_t6.conf` is the 96 MiB Mali carve-out of the Zephyr image that ran on the display |

The whole set fits each board's RAM. The Pi 4's boot partition must hold the
~12 MB image (check `df` before staging). If a
smaller set is ever needed, the default list does not use
`textures/nasa2.png` and `nasa3.png` (1.04 MB).

Beside the 96 MiB carve-out, the Pi 4's glmark2 image raises the V3D's
tiled-copy budget to 24 MiB
(`CONFIG_YAKOGL_V3D_TILED_COPIES_BYTES=25165824` in `driver/samples/zephyr/glmark2/boards/rpi_4b.conf`;
the Kconfig default stays 8 MiB for the other boards). refract's 1600x1200
RGBA8 colour render target tiles to 11,001,856 B with its mip chain, over
the 8 MiB default, so one of its draws was refused (GL error 0x505).
Measured on the host harness (`tools/hostharness/glmark2/FINDINGS-refract-budget.md`,
sections 3.2-3.4): 24 MiB clears the refusal and keeps the depth copy beside
it with no refused allocation across the whole list; 16 MiB also clears it
but evicts the depth copy every frame and peaks higher, and both run refract
at the same rate, so the choice rests on memory, not speed. The budget was a workaround for the per-frame CPU tiled copy of a
render target. Since item `v3d-rt-sample` a colour render target the scene
samples is stored by the tile list into a render image the TMU reads as it
is, and its glGenerateMipmap (refract's and terrain's, every frame) is one
TFU job in that image, so the image also sets `CONFIG_YAKOGL_V3D_TFU=y`
(the OSAL runs TFU jobs only with it; the option's default stays `n`
elsewhere). The copies of the render targets are gone from the second
frame of a scene on; the budget still covers the uploaded textures and the
first frame's copies, and can go back to the 8 MiB default once a board run
has read the "render images" and "tiled copies high-water" lines at this
setting (`docs/online-shaderc/v3d-backend.md`, "Render targets sampled from
their render image").

### The record: kind 18 GLMARK2 (`driver/rust/src/board/record.rs`)

The i.MX8MP has no UART and its SNVS keeps only the last record, so the run
ends with one record that is also its verdict, stored after the summary
line and kept by `board_finish`. `driver/rust/src/board/record.rs` (the `GLMARK2` row of `KINDS`,
`glmark2_words`) is the definition; today's images write this layout (flags
`GLMARK2_SCENES` and `GLMARK2_GL`, plus `GLMARK2_OFFSCREEN` = 1 off-screen):

- w1 = score (16 bits, saturating) | the first failed entry << 16 | why it
  failed (`GLMARK2_WHY_*`) << 22 | the first unsupported entry << 26;
- w2 = flags << 28 | status (1 pass, 2 fail) << 24 | scenes ran << 18 |
  failed << 12 | unsupported << 6 | the second unsupported entry (counts
  saturate at 63; an entry is its index in the benchmark list, 63 none);
- w3 = W (12 bits) | H << 12 (12 bits) | GL errors raised << 24 | draws that
  sampled an incomplete texture << 28.

The last two are the GL core's counters for the whole run (issue #13):
`yakogl_gl_errors_raised` (`src/gl/context.rs`: every GL error an entry
point raised, the ones the console's `GL error 0x.. in gl..` lines name) and
`yakogl_incomplete_texture_draws` (`src/gl/draw.rs`: every draw whose
program sampled an incomplete texture, which reads (0,0,0,1)). Each has 4
bits and saturates at 15, which reads "15 or more". They are not a verdict:
a run with GL errors still passes when no scene failed. glmark2 never calls
`glGetError`, so the errors the context kept (`yakogl_gl_errors_recorded`,
at most one without a `glGetError`) are printed on the console line only:

```text
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0 (GL errors recorded 0)
```

The kind-18 words had no free bit, so the size shares w3 with the counters;
a window wider or taller than 4095 drops `GLMARK2_GL` and keeps the full
size, and the decoder then says the counters were not recorded (never 0).
Records from images before 2026-10-12 decode the same way ("not recorded"),
and those before 2026-10-04 (no `GLMARK2_SCENES`) as w1 = score,
w2 = flags << 28 | status << 24 | ran << 16 | failed << 8 | unsupported,
w3 = W << 16 | H.

`yakogl-tools record 594b120e 44960027 62781093 fb258320` (a synthetic
outcome, the packing example of `driver/rust/src/board/record.rs`) prints
`GLMARK2 (18) seq 14: score 39 status 2 (fail) scenes ran 30 failed 1 unsupported 2 size 800x600 on-screen; first failed: entry 22 (default list: terrain), why 2 (fragment shader); unsupported: entry 17 (...), entry 19 (...); GL errors raised 11, draws that sampled an incomplete texture 15 or more`.
A run that fails before the benchmark loop ends with `board_finish`'s APP
record instead. Per-scene numbers on the i.MX8MP come from page runs (kind
24 GM_PAGE, below). The host harness prints the two
counters per scene (`tools/hostharness/glmark2`, the `gm2: scene-end` line)
and checks them against the library's own lines.

### The first GL errors by name: kind 23 GL_ERROR (issue #814)

The GL core keeps the first eight GL errors with the entry point that
raised them and a tag the client sets (`src/gl/context.rs`,
`yakogl_gl_error_tag`, `yakogl_gl_error_first`); the sample sets the tag to
the benchmark-list entry at each entry's setup (255 before the first). At
the end it prints one line per kept error:

```text
glmark2: GL error 1 of 37: 0x505 in glTexImage2D, entry 22
```

With the selector `GL_ERROR_SEL | k` (0x800 | k) in the SNVS it also stores
error k as a kind 23 GL_ERROR record after the GLMARK2 verdict, which then
is the run's last record: the only way the i.MX8MP shows which calls failed.
One boot per error: `SEL=$((0x800)) tools/board.sh imx8mp run <GM image>
<logdir> gle0`, then `0x801`, ... `yakogl-tools record` decodes it and names
the entry point from the GL and EGL headers (w2 is the FNV-1a of its name):

```text
GL_ERROR (23) tag 0: error 0 of 8 kept: 0x505 (GL_OUT_OF_MEMORY) in the entry point with FNV-1a 0xebeea496, tag 22 (glmark2: entry 22 (default list: terrain)); GL errors raised 37
  entry point: glTexImage2D
```

(a synthetic record, `tools/testdata/record-decode.txt`). w3 is the whole
count of errors raised, 32 bits, where GLMARK2's field stops at 15.

### Per scene without a console: kind 24 GM_PAGE, kind 25 RATE

The i.MX8MP keeps one record of 96 payload bits a boot, so its per-scene
FPS and picture values travel in pages, one page a boot, chosen by the
selector (the design: `docs/notes/imx8mp-gm-record.md`). With the selector
`GM_SEL | t << 6 | n` (`GM_SEL` = 0x400) the image cuts its benchmark list
to the page's entries, runs them, stores GLMARK2 as always and then the page
as the run's last record. `driver/rust/src/board/record.rs` (`gm_page_words`, `GmPage`,
`write_gm_lines`) is the definition:

| t | page | entries run | w1 | w2 | w3 |
|---|---|---|---|---|---|
| 0 | F page n (0..10) | 3n, 3n+1, 3n+2 | scene 3n: fps \| frames << 16 | scene 3n+1: the same | scene 3n+2: the same |
| 1 | P0 of scene n (0..32) | n | probe c \| tl << 16 | tr \| bl << 16 | br \| crc16 << 16 |
| 2 | P1 of scene n | n | crc16q \| fps << 16 | frames \| mean R << 16 \| mean G << 24 | mean B \| black << 8 \| W << 9 (11 bits) \| H << 20 (12 bits) |

- **fps** is the integer of upstream's result line (`ceil(1 / mean frame
  time)`, computed from the same `Scene::stats()`), saturating at 0xfffd;
  0xfffe is "set up failed" and 0xffff "unsupported", both with frames 0.
  **frames** is the scene's frame count, saturating at 0xffff.
- **The probes** are carried at RGB565 and printed widened by shift
  (`R5 << 3`, `G6 << 2`, `B5 << 3`), alpha `00`: the floor of the probe's 565
  step. A real change of one step moves R or B by 8 and G by 4, within the
  table's tolerance 8.
- **crc16, crc16q, mean, black** are the console's values unchanged. W = H
  = 0 in P1 (and P0 all 0) is `absent (the readback failed)`.
- **Dropped** against the console: alpha; the low bits of each probe
  channel (565); the console's `FrameTime` (the decode prints `FrameTime`
  as 1000 / FPS, three decimals; `common-tally.py` reads `FrameTime` when the
  line has it and 1000 / FPS otherwise, so for a pages file the two agree); the `glmark2-frame:` line's `gl`, `swap`, `show`, `other`,
  `frame` and GPU-job means (the decode says `not carried (GM_PAGE)`, so the
  table's `gl ms` is `-`); the `glmark2-mem:` lines; the score and GL error
  counters of a page run (its GLMARK2 record is replaced by the page: they
  stay the full run's).

Kind 25 RATE was the cluster sample's frame rate, one boot of the cluster
image with the selector `GM_SEL | 3 << 6` (0x4c0): tag = the run's status,
w1 = the frames presented, w2 = their milliseconds, w3 = W << 16 | H. The
cluster sample was removed on 2026-10-19 (a demo, not a benchmark), so no
image writes it now; `gm-lines` still decodes an old `cl-rate` run into a
`throughput:` line.

`tools/board.sh imx8mp gm <image> <outdir> fps|pictures` runs the
pages (11 boots for `fps`, 66 for `pictures`; resumable,
`GM_ROWS=22` for one page or scene), then `tools/board.sh imx8mp gm-lines
<outdir>` decodes every `gm-f*`, `gm-p*` and `cl-rate` run's `snvs.txt`
(`yakogl-tools record glmark2-pages`) into `<outdir>/glmark2-pages.txt`:

```text
glmark2-pages: decoded from kind GM_PAGE records: F pages 0-8, 10 (missing 9); P0 pages of scenes 0, 21-22 (missing ...); P1 pages of scenes 0, 21-22, 25 (missing ...)
[terrain] <default>: FPS: 6 FrameTime: 166.667 ms
glmark2-frame: [terrain] <default>: 61 frames; us per frame: not carried (GM_PAGE)
glmark2-picture: [terrain] <default>: 800x600; probes c 6080a000, tl 80a0c000, tr 30507000, bl 18283800, br c0c0c000; crc16 51e4, crc16q 0c3b; mean 92 118 140; black no
[shadow] <default>: Set up failed
glmark2-picture: [conditionals] fragment-steps=0:vertex-steps=0: absent (page P0 of scene 25 missing)
throughput: 1280x800: 3600 frames in 60012 ms, 60.0 fps, 61.4 Mpx/s (kind RATE, status pass)
```

(from the synthetic page session `driver/rust/tests/gm-record`, which the
record tests write and check). The lines are a console's as far as
`tools/cts/common-tally.py` is concerned: `--gm-table`, `--gm-diff`,
`--gm-pictures` and `--gm-picture-lines` take the file in place of a
console. A picture needs both P pages; with one missing the line says which,
and the tally judges it `absent`. A page's scene runs first in a fresh boot
(cold caches and GPU clock), so compare page runs with page runs; the score
stays the full run's.

### The frame breakdown on the GC7000: kind 12 PERF

Where one i.MX8MP frame's time goes, one page a boot (the design and the
step-3 board command: `docs/notes/imx8mp-frame-floor.md`, "The
frame-breakdown record"). Only in a GC7000 build (`CONFIG_YAKOGL_DRV_GPU_VIVANTE`);
the AM62P and Pi 4 images do not compile it. With the selector
`PERF_SEL | page` (`PERF_SEL` = 0x1000; experiment 0, page 0..4: 0x1000,
0x1001, 0x1002, 0x1003, 0x1004), read once before the benchmark loop, the image runs
its list as always, counts each scene's frames for that page, prints one
`glmark2-perf: <scene>: page p: w0 w1 w2 w3` line per scene, stores GLMARK2
and then the last scene's page as the run's last record. So it is meant
for an image of one scene (`CONFIG_GLMARK2_ARGS="-b <scene>"`). Another
`0x10xx` selector (experiment 1 and up, or page 5 to 7) is refused: the run
ends at once with `-EINVAL`. Without a PERF selector nothing of it runs.

w0 = `0x594b0c00 | page`; w1..w3 = six 16-bit values, v0 in w1's low half
(`w1 = v1 << 16 | v0`, `w2 = v3 << 16 | v2`, `w3 = v5 << 16 | v4`);
`yakogl-tools record` prints them as `experiment 0 page p: v0 .. v5`. Each
value saturates at 0xffff; means are rounded down; a mean with no count is 0.
The packing is `driver/samples/zephyr/glmark2/src/gm_perf_page.h`, checked
on the host by `driver/samples/zephyr/glmark2/host/run.sh` (known totals to
known words, then each page decoded by `yakogl-tools record`).

| Page | v0 | v1 | v2 | v3 | v4 | v5 |
|---|---|---|---|---|---|---|
| 0: the frame (us per frame) | frames | frame (t2 - t0) | gl (t1 - t0) | swap | show | frame to frame |
| 1: the swap (per frame) | wait us | waits per 100 frames | `gc_render_wait` sleeps per 100 frames | GPU busy us | kicks per 100 frames | submit us |
| 2: the display | intervals under 1.5 T | in [1.5 T, 2.5 T) | at 2.5 T or more | T, us (0: not measured) | frames with present >= 1000 us | `CONFIG_SYS_CLOCK_TICKS_PER_SEC` |
| 3: the GPU (per interval) | HI total kcycles | HI idle kcycles | KiB read | KiB written | core MHz | 0 |
| 4: the fallbacks (w1, w2 only; w3 = 0) | GPU mipmap chains per 100 frames | `glGenerateMipmap` calls on the CPU filter per 100 frames | CPU waits on the GPU outside the swap per 100 frames | KiB per frame of CPU passes over the GPU carve-out | 0 | 0 |

- **t0, t1, t2** are the `glmark2-frame:` line's stamps (`RecordingLoop::draw`);
  frame, gl, swap and show are that line's means, the picture readback left
  out as there. Under EGL's double buffer (the default) the window is shown
  by the swap, so show is about 0 and the show's time is in swap.
- **Frame to frame** is the time from one frame's t0 to the next, so it
  holds the time outside `draw()` too. A scene of N frames has N - 1
  intervals; page 2's bins and page 3's means are over the intervals.
- **Page 1** is the difference over the scene's frames of `osal_gc_wait_stats`
  (wait us, waits), `gc_render_perf` (sleeps) and `osal_gc_gpu_stats`
  (GPU busy, kicks, submit us), less what the last frame's picture readback
  added.
- **Page 2**: T is measured after the scene's last frame, by four calls of
  the board layer's VSYNC wait (`yakogl_zephyr_wait_vblank`), timed, the
  last three averaged. The bins put each interval at its 32 us histogram
  bucket's start, so an interval can count up to 32 us early. "Present" is
  the frame's swap plus show.
- **Page 3** reads `HI_PROFILE_TOTAL_CYCLES`, `_IDLE_CYCLES`, `_READ_BYTES8`
  and `_WRITE_BYTES8` before every frame's t0 (32-bit, they wrap in about
  5 s at 800 MHz) and adds the differences; one count is 16 bytes, not the 8
  of the registers' names (`GC_HI_COUNT_BYTES`,
  `driver/src/vivante/gc_render.h`, which says how it was found); core MHz =
  total cycles / frame-to-frame us. Where page 3 is asked, a `glmark2-page3:`
  line repeats the values in full and ends in `count_bytes 16`. A console
  without that field is from an image from before commit `07f451816`, which
  took a count for 8 bytes: double its KiB. The record's words name no unit;
  the image's commit says which they hold.
- **Page 4** (selector 0x1004, w0 = 0x594b0c04) is the means over the
  scene's frames of the differences of `yakogl_gc_fallback_stats`
  (`driver/samples/zephyr/glmark2/src/gm_gc_fallback.h`: cumulative 64-bit `gpu_mip_chains`,
  `cpu_mip_calls`, `gpu_waits`, `carveout_cpu_bytes`), read where page 1's
  counters are. It uses w1 and w2 only (v4 = v5 = 0, w3 = 0) because the
  Armadillo-X2 stores w0..w2. The sample's `__weak` definition returns
  `-ENOTSUP` until the library's strong one is linked; when the getter fails
  (at the scene's start or end) v0..v3 are all **0xffff**, "not available",
  which no real count reaches, so an image without the counters cannot be
  read as zero. A scene with no frames gives 0, as on the other pages.

### Reading a run: the tally and the ms table

Both scripts read the console log (the AM62P and the Pi 4) or, for the
i.MX8MP, the records; they judge nothing the sample did not print.

- `tools/cts/glmark2-ms.py [--cells] <console log>`: a Markdown table of
  `| scene | FrameTime ms | FPS |` per scene and the final `glmark2 Score`;
  `--cells` prints `terrain 178.86 ms (6 FPS), shadow ..., refract ...`
  instead. Exit 0 parsed; 1 a damaged or missing scene line, a ran count
  that disagrees with the lines, no score (or, with `--cells`, a requested
  scene without a time); 2 no glmark2 output.
- `tools/cts/common-tally.py <board> <outdir> [--prev <earlier outdir>]` (or
  `<board> --row LABEL=<rundir> ...`): per row the verdict and, for GM, the
  score, the ran / failed / unsupported counts, the per-scene bad lines, the
  pictures against the board's column of `tools/cts/glmark2-pictures.txt`
  and the cell (green, amber, failed). The speed-only forms
  `--gm-table <console or rundir>` and `--gm-diff <A> <B>` print FPS and ms a
  frame per scene; `--gm-pictures <console or rundir> <column> [--table
  <file>]` judges the pictures (exit 1 unless every scene matches) and
  `--gm-picture-lines <console or rundir> <column>` prints them in the
  table's form to review and paste into `glmark2-pictures.txt`;
  `--check-records <dir>` and `--self-test` are the others.
  `tools/cts/README.md` ("The glmark2 picture") has the judgement classes.

### The per-kick log (`CONFIG_GLMARK2_KICK_SERIES`)

What each GPU kick of a scene held and what the GPU counted over it. Only with
the Vivante driver (the GC7000UL and the STM32MP257F-DK's GC8000), off by
default, and selecting `YAKOGL_TEST_KNOBS`. A measurement image, **not one for
a score**. Nothing is printed while a scene runs: the lines come after its
other lines (`src/gm_kick_series.h` of the sample). Off, no counter is read and
nothing is stored; on, while a scene is measured, each GPU interrupt reads
eight registers.

| Option | What it does |
|---|---|
| `CONFIG_GLMARK2_KICK_SERIES_SET_SH0` (default), `_SH1`, `_MMU`, `_FE` | one of the four signal sets that `mc`, `sh`, `tx` and `ra` count (below) |
| `CONFIG_GLMARK2_KICK_SERIES_KICKS` (default 1024, 64 to 8192) | how many of a scene's first kicks are stored; the later ones are counted as left out |

A scene's first line (one line on the console):

```text
glmark2-kick: NAME: set SET (mc=.. sh=.. tx=.. ra=..) kicks T stored S left out L, retired R left out M, count 16 B
```

`NAME` is the scene's name in its other lines (with `arm=off ` or `arm=on `
first in an A/B image), `SET` the signal set and what each module counter then
counts, `T`, `S` and `L` the kicks submitted, stored and left out, `R` and `M`
all the retirements and those of them left out, and `count 16 B` the bytes one step of
the GPU's byte counters was taken for. Then one line for each stored kick:

```text
glmark2-kick: NAME: f=F n=N id=ID to=ADDR/WxH targets=P draws=D clears=C verts=V slot=S cmd=ADDR+BYTES arena=ADDR+BYTES ring=WORD vs=ADDR/INSTS fs=ADDR/INSTS ad=A sub=US ret=US busy=0|1|? cyc=.. idle=.. rd=BYTES wr=BYTES mc=.. sh=.. tx=.. ra=.. [shared=N]
```

| Field | Meaning |
|---|---|
| `f`, `n` | the frame (0: the scene's first) and the kick's number in it, from 0 |
| `id` | the back end's own number of the kick |
| `to`, `targets` | address and size of the last colour target drawn to (address 0: none); the runs of draws into one colour target |
| `draws`, `clears`, `verts` | draws with geometry (a mipmap level's quad too), recorded clears, vertices or indices times instances |
| `slot` | the back end's frame slot (its command stream and arena) |
| `cmd`, `arena` | address and bytes of the command stream, and of the arena (client arrays, descriptors) as far as this kick used it |
| `ring` | the front end's ring position after the submit, in 32-bit words |
| `vs`, `fs` | code address and instructions of the **last** draw with geometry only (0: none) |
| `ad` | the number of the kick's address set (below); absent in a console from an older image |
| `sub`, `ret` | submit and retire time, us from the scene's start |
| `busy` | 1: an earlier kick was still running at the submit; 0: none was; `?`: not recorded |
| `cyc`, `idle` | the GPU's total and idle cycles |
| `rd`, `wr` | bytes the whole GPU read and wrote (counts x 16) |
| `mc`, `sh`, `tx`, `ra` | the module counters of the set, raw counts |
| `shared=N` | see below; only when `N` kicks retired in one interrupt |

An address set is printed once, before the first kick that names it, and its
number is good within the scene:

```text
glmark2-kick: NAME: ad=A vb=N:ADDR,.. ib=ADDR vt=N:ADDR,.. ft=N:ADDR,.. zs=ADDR
```

It holds what the kick's **largest** draw (most vertices times instances, the
first of equals) read and tested: `vb` its vertex streams, `ib` its index
buffer (0: drawn without indices), `vt` and `ft` the base addresses of the
textures bound for its vertex and its fragment stage, `zs` its depth target (0:
none). `N` is how many there are; at most 4, 4 and 8 addresses are printed, so
a larger `N` says that the rest was left out.

- **The counters are differences to the interrupt before** (for the first, to
  a reading at the scene's start), so the time the GPU sat idle before a kick
  is in its `cyc` and `idle`; `cyc - idle` is the busy time. A difference
  survives one 32-bit wrap. After a GPU reset within a scene the next one
  means nothing.
- **`shared=N`: the reading belongs to `N` kicks together.** Each of their
  lines repeats the same sum, so it is no kick's own value, and adding the
  lines up counts it `N` times.
- A kick that has no retire record ends its line after `fs=` with
  `no retire record`.
- **`rd` and `wr` count 16 bytes a step.** The first line names the unit. A
  console whose first line has no `, count 16 B` is from an image from before
  commit `07f451816`: it took a step for 8 bytes, and its `rd` and `wr` show
  half of what the GPU moved.

| Set | `mc` | `sh` | `tx` |
|---|---|---|---|
| SH0 | SH0 read bandwidth | fragment shader instructions | texture memory reads, in 8 bytes |
| SH1 | SH1 read bandwidth | rendered pixels | texture memory reads, in 8 bytes |
| MMU | MMU read bandwidth | rendered pixels | texture memory read requests |
| FE | FE read bandwidth | vertex shader instructions | texture memory reads, in 8 bytes |

`ra` is the quads left after early depth in every set. The table says what the
selects ask for. What counts depends on the board:

- **STM32MP257F-DK: `sh`, `tx` and `ra` count**, in the units of the table.
  **`mc` does not**: it is 0, or a few counts that go up and down again (some
  lines show a value just under 2^32), so a level `mc` excludes no client
  (`tools/cts/log/2027-01-02-mp2-glmark2-201012f8-counter-setup/`).
- **i.MX8MP: `sh`, `tx` and `mc` read nothing**: do not use them, whatever the
  set; `ra` counts. The shader counters read 0 in other tools' records too.

**On the DK `sh` and `tx` count because of the MMU's setup stream.** The driver
sends two states there that ST's own driver sends too (`build_st_setup` in
`driver/rust/src/gpu/vivante/mmu.rs`), on that GPU alone. A DK console from an
image without them shows `sh` and `tx` as 0, which says nothing about the draw.
Module clock gating was not the reason
(`tools/cts/log/2027-01-02-mp2-glmark2-0cc782ee-counters/`).

Why `mc` is empty is not known. ST's own driver reads it at the same register
(`MC_PROFILE_MC_READ`, 0x468) with the same selects, so the address is not a
guess, but no board has shown that this GPU counts there.

**Reading it:**

```sh
python3 -I tools/cts/gc_kick_table.py [--frames] [--addresses] <console log>...   # or - for stdin
```

For each scene and each kick number in a frame it gives the median, minimum and
maximum over the frames of busy (`cyc - idle`), `rd`, `wr` and the module
counters, leaving out the first frame. Shared readings are left out of those
per-kick figures and counted once in their frame. `--frames` adds one row a
frame with each kick's busy time and `rd` (`s`: shared, `?`: no reading) and
the frame's totals; `--addresses` adds one row for each kick number and address
set, with busy and `rd` over the kicks that used it. It does not rescale `rd` and `wr`: each scene's table says
at which unit its log made them. A console line that was lost shows as a jump
in `id`, and the frame it may belong to gets no total.

### The Vivante experiment options

The options below change how the Vivante back end runs, to test a cause on a
board: the slot count here, and the two one-boot A/B options in the next part
(chain-open kick and lane-z mode). All of these are off by default, and **none of them is for a scored run**.

| Option | Default | What it changes |
|---|---|---|
| `CONFIG_GLMARK2_GC_STREAM_SLOTS` (3 to 5) | 4, the back end's own number | how many command-stream slots (a stream and an arena each) the back end uses in turn |

- **Slot count.** It tells a state kept per slot, whose period follows the
  number, from one that follows the work done. With 3 the fourth slot's memory
  stays allocated, so the other buffers keep their addresses. 5 takes 1.5 MiB
  more of the GPU memory pool, so buffers allocated later move. The kick log's
  `slot` field shows which slot each kick used.
The slot count away from its default builds `src/gm_gc_experiment.c`, selects
`YAKOGL_TEST_KNOBS`, sets the value before `main()` for the whole run and
prints one line at boot (`REFUSED` follows a value the back end did not take):

```text
glmark2: gc experiment: gc_debug_set_stream_slots(N) (a measurement, not a score)
```

### The Vivante one-boot A/B images

Two options of `driver/samples/zephyr/glmark2/Kconfig` run the benchmark
list twice in one boot, to compare two settings of the Vivante back end. Both
need the Vivante driver, select `YAKOGL_TEST_KNOBS` and exclude each other:
one image switches one setting. Such an image is a measurement, not a score.
Compare its two arms only with each other, within one boot.

The arm `off` runs first, then the arm `on`. `off` and `on` name the arm, not
always a feature being off or on:

| Option | Arm `off` | Arm `on` | Where it means something |
|---|---|---|---|
| `GLMARK2_GC_CHAIN_OPEN_KICK_AB` | `gc_debug_set_chain_open_kick(0)` | `gc_debug_set_chain_open_kick(1)` | the GC7000 (i.MX8M Plus; run on the Armadillo-X2) |
| `GLMARK2_GC_LANE_Z_MODE_AB` | `gc_debug_set_lane_z_literals(0)`: the chip profile's literal placement and lowerings | `gc_debug_set_lane_z_literals(GLMARK2_GC_LANE_Z_MODE)` | the STM32MP257F-DK only (the option depends on `YAKOGL_VIVANTE_ST`) |

- **chain_open_kick** (`docs/notes/gc-kick-continue.md` C5): off, a GPU-made
  mipmap chain ends the open kick; on, the chain stays in it
  (`src/vivante/mipmap.rs`).
- **lane-z mode** (`src/core/gpu/vivante/knobs_lane_z.rs`): on the DK's
  profile, arm `off` (mode 0) has the profile's lane-z lowerings **in
  force**. `GLMARK2_GC_LANE_Z_MODE` (1 to 13, default 2) names what arm `on`
  runs: 2 is float literals in the constant file and no lane-z lowering; 11 is
  only the fragment and vertex `mul`/`mad` splits, with mode 4's literal
  placement. Modes 1, 3, 4, 10, 12 and 13 also change the compiled shaders.
  Modes 5 to 9 compile as mode 0, so they do not compare lowerings. The
  compile cache is keyed by the mode, so the second arm compiles again.

**On the console** each arm starts with its arm line,
`glmark2: arm=off|on: gc_debug_set_<setting>(<value>) (one boot, both arms; a
measurement, not a score)`. The sample's per-scene lines name the scene as
`arm=off <info>` or `arm=on <info>` (`glmark2-mem:` puts the tag after the
entry number), and a `glmark2-result:` line repeats upstream's FPS and frame
time with the tag, since upstream's own result line has none. Each arm ends
with `glmark2: arm=off|on: score <n>, ran <r>, failed <f>, unsupported <u>`.

**What describes which arm** (`run()`, `src/main.cpp` of the sample):

- The end block (the score banner, the score line's counts and the
  `glmark2-list:` lines) and the fields of the GLMARK2 record are the arm
  `on`'s. The GL error and incomplete-texture counts and the GPU resets are
  counted since boot, so they cover both arms.
- The pass verdict, which is also the record's status, needs both arms to
  pass: each ran a scene, had none fail and has a score other than 0.
- A GM page holds the arm `on`'s scenes only, and the PERF record page is the
  arm `on`'s last scene; the arm `off`'s values are on the console.

**Reading the console**, with no build and no board:

```sh
tools/cts/x2-glmark2-scenes.sh --ab-console <log> --commit <sha>
```

It gives one row per scene and arm, with the arm's ms a frame and FPS, then
each row's picture line and each arm's outcome line. It takes the setting from
the arm line, so it reads both images: the commit column is
`<sha8>+chain_open_kick=off|on` or `<sha8>+lane_z_mode=<mode>` (the mode each
arm passed, 0 in the arm `off`).

**Building and recording.** The same script's run mode builds for the
Armadillo-X2: `--conf CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y` (the scene
directories get an `-ab_chain_open_kick` suffix). It does not take the lane-z
option; give `CONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y` and
`CONFIG_GLMARK2_GC_LANE_Z_MODE=<mode>` to the west build of a DK image.

For the chain_open_kick option,
`tools/cts/x2-glmark2-scenes.sh --ab-slice <console> --commit <40 hex> --date YYYY-MM-DD --out <dir> --suffix <word> [--verdict <line>]...`
writes the slice. The directory must be named
`<date>-x2-glmark2-<sha8>-<suffix>` (the suffix is lower case letters and
digits). The console must be redacted first (`tools/cts/console-redact.py`);
the script refuses one that `check-redaction.py` flags. The slice has one
`cases.tsv` row per scene and arm, `glmark2 <scene> chain_open_kick=off|on`,
`slice.txt` has `variant=chainkickab`, and `slices.py check` checks it.
`--ab-slice` refuses a lane-z console, because it writes an X2 slice.

## 3. Public scores (opened 2026-10-03)

Reference only: these are Linux stacks with the vendor or Mesa driver, under
the conditions each row states. They are not our measurement and not a
comparison we make (the website quotes them the same way). The first runs of
our image, and every later one, are in the run records (`tools/cts/log/`).

Every row was read from the page itself. Rows marked (*) were also re-opened
by the author of this file, and the quoted lines matched.

### Raspberry Pi 4 (V3D 4.2, Mesa v3d)

| Score | Command | Size | On/off-screen | Window system | Driver | OS | Date | Source |
|---|---|---|---|---|---|---|---|---|
| 697 (*) | glmark2-es2, flags not stated; "Surface Size: 800x600 windowed" | 800x600 | on-screen (windowed) | not stated | Mesa 23.2.1-1~bpo12+rpt3, GL ES 3.1, glmark2 2023.01 | "Debian GNU/Linux 11 (bullseye) aarch64" as printed (the Mesa string is a bookworm backport) | 2023-01 | https://github.com/geerlingguy/sbc-reviews/issues/4 |
| 450 | `glmark2-es2-drm --off-screen --size 800x600` | 800x600 | off-screen | DRM | Mesa 19.3.2 / 20.1-devel (the thread mixes them) | Raspbian / Ubuntu 64-bit | 2020-04-14 | https://forums.raspberrypi.com/viewtopic.php?t=270951 |
| 168; 256 / 155 | `--off-screen --size 800x600 --visual-config 'red=8:green=8:blue=8:alpha=8:buffer=0'` (256 = performance governor, 155 = ondemand) | 800x600 | off-screen | DRM | Mesa 19.3.2 | Raspbian | 2020-05 | same thread |
| 69 / 50 | `--size 800x600 --visual-config ...` | 800x600 | on-screen | DRM (50: a 60 Hz TV) | Mesa 19.3.2 | Raspbian | 2020-05 | same thread |

### Verdin iMX8M Plus / i.MX8M Plus (Vivante GC7000UL)

| Score | Command | Size | On/off-screen | Window system | Driver | OS | Date | Source |
|---|---|---|---|---|---|---|---|---|
| 382 | `glmark2-es2-wayland --off-screen` (raw log) | 800x600 | off-screen | Wayland | Vivante galcore 6.4.11.p2.745085, GL ES 3.1, glmark2 2023.01 | not stated (Phytec phyBOARD-Pollux) | 2025 (NXP thread) | https://community.nxp.com/pwmxy87654/attachments/pwmxy87654/imx-graphics/784/2/glmark_vivante.txt |
| 953 | `glmark2-es2-wayland -s 640x480` | 640x480 (HDMI 1920x1080 display) | on-screen | Wayland | NXP vendor stack, version not stated | Toradex BSP 5.2.0 | not stated | https://developer.toradex.com/hardware/hardware-resources/general-product-information/2d3d-graphics-acceleration-gpu/ |
| 992 / 987 | `glmark2-es2-wayland -s 640x480` | 640x480 | on-screen | Wayland | GL ES 3.1, version not stated | Variscite BSP 5.4.70 (DART / VAR-SOM-MX8M-PLUS), performance governor | 2022-08-25 | https://variscite.com/blog/compare-the-differences-between-the-nxp-i-mx8-graphic-accelerators/ |

### Verdin AM62P / AM62P (PowerVR BXS-4-64)

| Score | Command | Size | On/off-screen | Window system | Driver | OS | Date | Source |
|---|---|---|---|---|---|---|---|---|
| 306.4 (min 306, max 307) (*) | "Glmark2-DRM", command not stated | not stated | not stated | DRM | not stated | TI Processor SDK Linux 12.01.00, AM62Px SK rev E1, A53 1.4 GHz, LPDDR4 3200 MT/s | not stated | https://software-dl.ti.com/processor-sdk-linux/esd/AM62PX/latest/exports/docs/devices/AM62PX/linux/Linux_Performance_Guide.html (Table 2.15) |
| 776.4 (min 765, max 786) (*) | "Glmark2-Wayland", command not stated | not stated | not stated | Wayland | not stated | same | not stated | same |
| 298 / 744 | `glmark2-es2-drm --off-screen` / `glmark2-es2-wayland --off-screen` | not stated | off-screen | DRM / Wayland | not stated | TI SDK 9.02 | 2024 (SPRADG0A) | https://www.ti.com/lit/pdf/spradg0 (section 4.1) |

Not opened, so not used: OpenBenchmarking result pages (403), and two
i.MX8MP search snippets (335 and 283). AM62x numbers (a different GPU,
AXE-1-16M) are left out.

### Comparability caveats

- **Size.** 800x600, 640x480 and "not stated" all occur. The score is not
  per pixel; compare at the same `--size`, or in Mpx/s.
- **Off-screen and on-screen differ by large factors** (Pi 4 forum, one
  setup: 168 off-screen, 69 on-screen DRM). Compare like with like and say
  which one each number is. Ours is on-screen by default.
- **The window system changes the score on one GPU**: TI's DRM and Wayland
  numbers differ by 2.5x on the same board. Our run has no compositor: the
  frame goes from `eglSwapBuffers` to `board_show` (a DSS flip on the AM62P,
  a CPU copy on the Pi 4, the LCDIF on the i.MX8MP).
- **Vsync.** glmark2 asks `eglSwapInterval(0)` (`gl-state-egl.cpp:427`). Most
  sources do not say whether it took effect. YakoGL has no vsync wait in
  `eglSwapBuffers`, but whether `board_show` waits for the display is not
  measured.
- **CPU and governor** change the score (Variscite: up to 40% with the core
  count; the Pi 4 forum: 256 against 155 with the governor). Zephyr runs one
  A53 here.
- **Driver and glmark2 versions** are old or not stated in most rows. Only
  the 697 (Mesa 23.2.1) and the 382 (galcore 6.4.11) give both.
- **The score leaves unsupported scenes out** (section 1). A source that
  lost a scene scores higher. Our run prints the counts. With the mapbuffer
  gap it would lose 2 of 33 on every board, and 2 more on the Pi 4.

## 4. The NanoPC-T6 (Rockchip RK3588, Mali-G610, back end `gpu-mali`, issue #20)

The board runs glmark2 two ways. This sample's Zephyr image
(`boards/nanopc_t6.conf`) runs on its HDMI screen and is read from the record
screen: build and shading pass there; the run of the default list is open
(issue #11123). On the board's Linux (Armbian 26.8.10 trixie, kernel
6.18.55-current-rockchip64, the panthor driver) glmark2-es2 is a Linux
program, built on the host and linked against YakoGL's own GL/EGL pair, not
the board's glvnd and Mesa. `tools/cts/mali-glmark2-build.sh` makes it:

```
tools/cts/mali-glmark2-build.sh [--dev] [--dry-run] [--gles-lib DIR] <outdir>
tools/cts/mali-glmark2-build.sh --check <outdir>
```

- **Program.** glmark2 at the pin above, with `tools/cts/mali-glmark2-pbuffer.patch`,
  cross-compiled with Debian trixie's `g++-14-aarch64-linux-gnu`. The program
  and the pair need no more than the board's floors: GLIBC 2.41, GLIBCXX 3.4.33,
  CXXABI 1.3.15 (`--check` reads them with `readelf -V`).
- **Why the pbuffer flavour.** The pair (`tools/mali/panthor-gles`) offers
  pbuffer surfaces only. glmark2's own flavours all need a window (x11,
  wayland), a GBM device (drm, gbm) or a surfaceless platform (null). The
  patch adds `pbuffer-glesv2`: an 800x600 EGL pbuffer on
  `EGL_DEFAULT_DISPLAY`, plus the `glmark2-picture:` line of "The picture
  value" after each scene, read with `glReadPixels` before the swap. Frames
  are not shown, so this is an off-screen score (section 3).
- **Layout.** `<outdir>/bin/glmark2-es2-mali` (RUNPATH `$ORIGIN/../lib`),
  `<outdir>/lib/` (exactly `libEGL.so.1` and `libGLESv2.so.2`, built by
  `tools/mali/panthor-gles/build.sh`, or copied with `--gles-lib DIR`),
  `<outdir>/share/glmark2/` (the data; the program finds it beside itself)
  and `<outdir>/BUILD-INFO` (commit, pin, flavour, the version maxima). glmark2
  `dlopen()`s the two libraries by SONAME, the board's glvnd + Mesa 25.0.7 has
  the same names, and the RUNPATH finds ours first.
- **Commit.** The build is refused (exit 3) unless HEAD is on the main ref and
  the tree is clean; `--dev` builds anyway and BUILD-INFO says `dev=yes`, so
  the tree is no record. `--dry-run` prints every step and runs none.
- **Symbols.** `tools/cts/glmark2-mali-symbols.sh [--glmark2-src DIR]
  <glmark2-es2> <libGLESv2.so.2> <libEGL.so.1>` (or `--from-dumps DIR`) checks
  on the host that the program resolves GL and EGL only to the pair and that
  the pair defines every `gl*` and `egl*` name the program imports and glad
  loads.

The per-scene runner is `tools/cts/mali-glmark2-run.sh`, the results are in
its run records (and the `mali` column of
`tools/cts/glmark2-pictures.txt`) and what the frame time measures is in
`docs/notes/mali-glmark2-frametime.md`.
