<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: what stands between Mapbox Streets and a 16 ms GPU frame

A study of the GPU frame of English Mapbox Streets on the AM62P (PowerVR
BXS-4-64), drawn by a web page inside Slint. It compares the line program's
vertex shader with pco, models the shader's cost per vertex, designs how
the HWPerf counter blocks would split TA and 3D time, and ranks the changes
most likely to bring the GPU frame down to about 16 ms. Host compiles, the
byte model (`tests/usc_exec`) and reading only: no driver code changed, no
board run. The board figures this study starts from were measured on the
board and are kept in issue #29239, not here.

## What was measured on the board

Measured on the board (#29239): the page's frame is one TA and one 3D task,
and Slint's window is another kick. TA is longer than 3D, and hiding the
line layers removes almost all of TA (#29205), so TA is the line program.
Each line layer's paint-property mask (word 0 of the header block) is
constant per layer, so per draw. Three masks occur: 0x000 (no property read
per feature), 0x090 (width and floor width) and 0x001 (colour). The share of
line indices per mask is in #29239.

A 16 ms frame needs both TA and 3D under about 14 to 16 ms, and their
overlap to hold: the GPU frame is at least the longer of the two.

## 1. Reference compilers for the line vertex shader

### pco (Mesa 26.2.1)

`pco_shc` stops on the line shader at `set_resource_used`
(`pco_nir_vk.c:31`): its `setup_descriptor_sets` gives descriptor sets
only to samplers, so the two uniform blocks (set 1, bindings 0 and 1 after
the glsl2usc conversion) have no binding table. A small patch to the
harness only (`tools/pco_shc/pco_shc.c`, not Mesa, not `third_party/`)
makes it compile:

- count uniform-block variables (`nir_var_mem_ubo`) with the samplers when
  sizing each set's binding table;
- mark a block binding `is_img_smp = false`, one element;
- in `alloc_descriptor_sets`, give a block binding 4 shared registers per
  element (stride 4): Mesa's `struct pvr_buffer_descriptor` (address, size,
  offset), which `trans_load_buffer` (`pco_trans_nir.c`) reads at `sh+0..1`
  and `sh+3`.

The patch was built in a scratch Mesa tree (meson with `-Dmesa-clc=system
-Dprecomp-compiler=system`, as this host has no LLVMSPIRVLib) and is not
committed. Host compiles of the board's line shader (preprocessed, both
unkeyed, 32-bit attributes), ours on main of 2026-12-18:

| | static groups | bytes | temps | `ld` | `uvsw` | groups run, mask 0x000 |
|---|---|---|---|---|---|---|
| pco | 818 | 8,912 | 61 | 24 | 14 | 374 |
| ours | 857 | 10,192 | 63 | 16 | 26 | 424 |

"Groups run" is the path the byte model executes for one vertex (dash and
border off). The model cannot run pco's masked paths (it refuses a `psel`
form pco uses there), so only mask 0x000 is compared. pco's vertex output is
30 dwords (`vs_output_size`). So pco is not much shorter on the general
shader: 5% static, 12% on the mask-0 path. The shader's length is mostly its
own.

**pco folds a constant mask; we do not (#29232).** With the mask and block
size words replaced by literals in the source (what a header-keyed variant
would be):

| variant | pco static / run | ours static / run |
|---|---|---|
| mask 0x000 | 319 / 241, 0 `ld`, 60 temps | 858 / 425, 6 `ld`, 63 temps |
| mask 0x090 | 359 / 281, 3 `ld` | 859 / 476, 8 `ld` |
| mask 0x001 | 396 / (not runnable) | 858 / 508, 7 `ld` |

Our static count does not move: a mask test on a constant does not remove
the early return to the uniform fallback in each property reader, nor the
header reads passed to the readers before it. Mesa removes them (constant
folding, then dead control flow and dead loads). With the property readers
replaced by hand with the fallback uniforms (what that folding gives for
mask 0), ours is 338 static groups and 271 run, 0 `ld`, 62 temps. That is a
defect of ours, not a limit of the shader, and the first item of the
ranking (5).

### TI's DDK compiler

Nothing in the repository or the lab compiles with the DDK on this host. The
lab has the DDK's kernel side (the TI kernel driver tree, dual MIT/GPL, with
`rgxhwperf.c` and `rgx_hwperf_table.c`) and the 2026-09-09 capture session's
files (firmware traces, the VDM stream, PDS pages of the triangle test). The
576,296 groups the code cites (`docs/notes/usc-backend.md`,
`src/shaderc/online/powervr/pack.rs`) are pco's, from the offline table, not
the DDK's. The DDK's compiler is closed: `libglslcompiler.so` and
`libusc.so` of TI's user-mode library package for the AM62P, aarch64 only,
under a licence that does not allow redistribution
(`docs/notes/pre-study-luna-sl1680.md` lists the same set for another SoC).
Running it on the host under qemu-user was not tried and is not expected to
work: it talks to the services library and the device.

A DDK compile of the line shader needs one board session under Linux:

- TI's Processor SDK Linux for the AM62P with the 25.2 kernel module and the
  matching 25.2 user-mode libraries (the 2026-09-09 session ran this
  combination);
- a small GLES 3.0 program (EGL on the null-DRM window system, or GBM) that
  compiles and links the line shaders, draws once, and reads the code:
  either `glGetProgramBinary` (format not public; our decoder can find the
  USC run by decoding until the end-of-task group) or, as in the 2026-09-09
  session, the PDS and USC code reached from the VDM stream of the kick,
  dumped by the GPL kernel module we can rebuild;
- the same program timing the line draws with the DDK's HWPerf, for a
  same-board TA figure against ours.

The output is the closed compiler's code: it stays out of the tree, as the
firmware does. Its use is as a measure (groups, temps, how it reads the
block), not as code to copy. The shader sources stay out of the tree too:
Mapbox GL JS v3's shaders are not under an open licence.

## 2. The line vertex shader's cost per vertex

### The machine

From Mesa's device info for BXS-4-64 (`device_info/bxs-4-64.h`) and
`rogue_hw_utils.h`: one cluster; `rogue_get_parallel_instances` is 16, a task
is 32 instances, so one instruction group issues for 16 instances a cycle
and a task takes 2 cycles a group at best. Unified store depth 256, 8 banks:
1792 temp registers per instance slot after the reserved lines; at 63 temps
(rounded to 64) that is 1792 / (2 x 64) = 14 resident tasks, 448 vertices.
pco's `rogue_get_optimal_temps` aims at 24 temps. The core clock is 800 MHz
(`pvr-hwperf.md`, "The clock and its conversion").

### Groups run per vertex (host, main of 2026-12-18)

Byte model, dash off (dash on adds 25 groups):

| mask | general shader | folded by hand / estimate |
|---|---|---|
| 0x000 | 424 (6 `ld`) | 271 (0 `ld`) |
| 0x090 | 474 (8 `ld`) | about 321 |
| 0x001 | 507 (7 `ld`) | about 354 |
| 0x7ff | 803 (16 `ld`) | - |

The folded estimates for 0x090 and 0x001 add the general shader's
difference to mask 0x000 to the hand-folded 271. On the mask-0x011 path,
what runs is: 65 `mbyp`, about 117 groups with `movc` (selects of
flattened `if`s), 26 `uvsw`, about 52 control groups (`br`, `cnd*`), and the
rest arithmetic. Keyed for SHORT/UBYTE attributes the shader is 10 groups
longer (the decode).

### The model

A vertex costs G / 16 cycles at full issue, G the groups run: 424 groups is
26.5 cycles, 33 ns at 800 MHz. The number of vertex invocations depends on
reuse. Mapbox's line mesh adds two vertices and two triangles (6 indices)
per segment, so with ideal reuse the unique vertices are about indices / 3;
indices / 6 is not reached by this mesh. The VDM's index cache
(`vdm_cam_size` 64) sees indices in order, so near-ideal reuse is likely but
not measured. So the VS's share of TA at full issue is

    TA_vs = invocations x G / 16 / 800 MHz,  invocations in [indices / 3, indices]

With the board's index count and mask shares (#29239), this explains only a
part of the measured TA: a small one with ideal reuse, and well short of all
of it even with no reuse. The rest is one or more of:

- USC stalls: 14 resident tasks, and 6 to 8 `ld` per vertex with a `wdf`
  right after each;
- the vertex output: 30 dwords a vertex into the UVS and the parameter
  buffer;
- the tiler: clipping, binning long thin triangles into 16x16 tiles,
  region headers.

A hint that stalls weigh: after #29209 cut 11 `ld` waits and about a fifth
of the groups from the line VS, TA fell by more than the group count did
(#29205, #29239). The two board figures were taken with different methods,
so this is a hint, not a measure. The counters of section 3 decide.

## 3. Splitting TA and 3D in hardware: the counter blocks

### What the core has

`rgx_hwperf_table.c` (TI kernel driver tree, rogue) lists the blocks a
`PERFBUS` core without the S7 or XT top has: `RGX_CNTBLK_ID_TA` (0x0000),
`RASTER` (0x0001), `HUB` (0x0002), `TPU_MCU0` (0x0010), `USC0` (0x0020)
and `PBE0` (0x0060, by `PBE2_IN_XE`). `TEXAS` needs an S7 or XT top and is
absent. Each block has 4 multiplexed counters. A counter is chosen by a
`GROUP_SELECT`, a 16-bit `BIT_SELECT` and a mode
(`RGX_HWPERF_CONFIG_MUX_CNTBLK`, `include/rogue/rgx_hwperf.h:458-480`).
The meaning of a group and bit select (which one counts "TA primitives in"
or "USC cycles busy on vertex tasks") is in neither the DDK headers nor the
kernel source: it lives in Imagination's tools (PVRScope, PVRTune). The
firmware's own statistics block, `RGX_CNTBLK_ID_CUSTOM4_FW`, needs no
select values: `TA_LOCAL_FL_SIZE`, `3D_LOCAL_FL_SIZE` and
`ISP_TILES_IN_FLIGHT` (`rgx_hwperf.h`, `RGX_CUSTOM_FW_CNTRS`).

### Design (not implemented)

1. **Get the select values once, on Linux.** In a board session under the
   DDK, run PVRScope or PVRTune's recorder with the counters of the table
   below, and log the `RGX_HWPERF_CONFIG_MUX_CNTBLK` array that reaches
   `PVRSRVRGXConfigMuxHWPerfCountersKM` (`rgxhwperf.c:265`) from the
   rebuilt kernel module. The values go into `fwif.rs` as named constants,
   with the session's record.
2. **Configure at init.** `fwinit.rs:319-321` hands the firmware a zeroed
   2048-byte object as `SYSINIT.sHWPerfCtl`. Fill it as
   `RGXFWIF_HWPERF_CTL` (`include/rogue/rgx_fwif_hwperf.h` of the TI tree):
   `ui32EnabledMUXBlksCount`, and per block `sBlkCfg[i]` with `ui32Valid`,
   `ui32Enabled`, `eBlockID`, `uiCounterMask` and `aui64CounterCfg[]`
   (index by `rgxfw_hwperf_get_block_ctl`). Pin its size and offsets in
   `fwif.rs`'s `pins!` table as the existing HWPerf fields are
   (`rgx_fwif_alignchecks.h:118-124` names them), and check that 2048 bytes
   holds it. The fallback is the DDK's run-time route: the KCCB command
   `RGXFWIF_KCCB_CMD_HWPERF_CONFIG_ENABLE_BLKS` with an array of
   `RGX_HWPERF_CONFIG_MUX_CNTBLK` in a firmware object, then
   `RGXFWIF_KCCB_CMD_HWPERF_CTRL_BLKS` to enable them
   (`rgx_fwif_km.h:706-742`, `:1008-1011`). The run-time route also lets a
   case turn the counters on only around its frames.
3. **Read them per drain.** The firmware appends the enabled blocks'
   values to each HW packet (TAKICK, TAFINISHED, 3DKICK, 3DFINISHED):
   `RGX_HWPERF_HW_DATA.ui32BlkInfo` holds the block count (high 16 bits) and
   the stream's byte offset (low 16 bits), and each block in
   `aui32CountBlksStream` starts with a word of block id and counter mask
   (`RGX_HWPERF_GET_CNTBLK_IDW`, `RGX_HWPERF_GET_CNT_MASKW`,
   `rgx_hwperf_common.h:500-707`), then the values. The drain already pairs
   each task's start and finish packets; the finish values less the start
   values are that task's counts. They go at the end of the `pvr-hwperf
   kick` line (`c0=..c3=` per block), so `tools/pvr-hwperf/decode.py` and
   older readers keep working. The reader must take the stream offset from
   `ui32BlkInfo`, not a fixed size (`am62p-hwperf-board.md`, the
   `HW_DATA_SIZE` defect).

| block | counter | tells, for this question |
|---|---|---|
| USC0 | cycles busy, and instructions issued, for vertex tasks | groups issued / cycles: how far the VS runs below full issue (stalls) |
| USC0 | vertex tasks or instances started | the real vertex invocations: reuse, against indices / 3 |
| TA | primitives in, primitives out (after cull and clip) | how many line triangles reach the tiler |
| TA | parameter buffer bytes, or tiles written per primitive | the tiler's share of TA |
| RASTER / ISP | pixels or samples rasterised, HSR rejected | overdraw of the 3D |
| TPU_MCU0 | texels or cache misses | the texture side of the 3D (the page's texture in Slint, glyphs) |
| PBE0 | pixels written | the end-of-tile writes |
| CUSTOM4_FW | `ISP_TILES_IN_FLIGHT`, free list sizes | whether the 3D waits on tiles or memory |

The first two rows answer section 2's open question: whether the TA is the
VS issuing slowly, the VS running too often, or the tiler.

## 4. Splitting the 3D per pass and program

What the drain gives today: per kick, the TA and 3D tasks' start and end
(`start_ns`, `end_ns`), each kick's lane (the page's target and Slint's
window are separate kicks, so their 3D times are already separate), the
lanes' sums and the GPU's busy union (`pvr-hwperf.md`, "The GPU's busy
time"). Within one 3D task nothing is split: a tile-based 3D runs tile by
tile, not draw by draw, so no timestamp per draw exists. Per program
attribution needs one of:

- **knock-outs**, as #29205 did for TA: hide a layer group and take the
  difference (cheap, but changes overdraw and HSR);
- **a trivial-shader knob**: the same draws and coverage with each fragment
  shader replaced by a constant colour (same discard and blend): the
  difference is that program's shader time, the rest is ISP, blending and
  memory;
- **the USC counters** of section 3 for pixel tasks (all programs
  together);
- **a kick per layer group** (a test knob): gives per-group 3D times, but
  adds a tile load and store per split; measure an empty split first.

3D costs to check, with what is known on host:

- **The line fragment shader** is 426 static groups and 56 temps keyed
  (host, main of 2026-12-18). At 16 instances a cycle, a pixel's 3D budget
  at a given 3D time is easy to compute (#29239 does it for the measured
  one); a few hundred groups of line shader over part of the screen is a
  large share of it. Its run path per pixel is not measured yet: run it on
  the byte model as done here for the VS.
- **Overdraw of the fill layers.** Mapbox draws fills blended (opacity,
  antialiased edges), so hidden-surface removal does not discard them; every
  covered pixel of every fill layer is shaded.
- **Stencil clipping.** Mapbox writes a stencil mask per tile and tests it
  on each layer draw. It costs ISP work and the mask draws, not shader time.
- **Slint's composition.** The 704x504 map is a femtovg image fill in the
  1024x600 window: femtovg's image fill without discard and scissor is 76
  groups, its unclipped texture copy 41 (host, keyed). At 76 groups, 355k
  pixels is about 1.7M cycles, about 2 ms of Slint 3D a frame. The Slint
  kick's 3D time is already on its own lane: check it there first.
- **MSAA and the page's texture.** Whether the page's context asks for
  antialiasing (four samples on this core cost ISP work and a resolve), and
  whether the page's frame is sampled in place or copied before Slint draws
  it, is decided in the embedded-webgl integration, not here: check both.

## 5. Ranked changes

Estimates are for the GPU frame; each needs a board run to count.

1. **Fold constant branches and dead loads (host only, #29232), then key
   the line VS on its header.** Evidence: section 1, pco folds a literal
   mask to 241 groups run at mask 0, ours stays at 425; folded by hand ours
   is 271, no `ld`. Per mask the run path drops by about a third (424 to
   271, 474 to about 321, 507 to about 354) and the `ld`s from 6-8 to 0-3.
   The folding is a defect against pco and is needed first: without it a
   keyed variant gains nothing. Then a variant keyed on the header's mask
   and block size words, read from the bound block's CPU copy at draw time,
   as the vertex-format and sampler variants are keyed. One variant per
   mask in use (three were seen on the board); a variant of this
   shader costs a compile, slower on the A53s than on the host, once per
   mask per program, cached. The key is per draw, so the draw path reads 2
   words of the block. Expected: a third of the VS's issue time, more if
   the `ld` waits weigh as section 2 suggests. Needs a board run.
2. **Measure before the rest (board).** The counters of section 3 (USC
   vertex issue and invocations, TA primitives) say whether the remaining TA
   is VS stalls, reuse or the tiler. Without them items 3 and 4 are guesses.
3. **Fewer temps in the line VS (#29213, #29214, #29215).** 63 temps give
   about 14 resident vertex tasks; the hand-folded shader still has 62, pco
   60. If the counters show the USC stalling, this is the lever: about 17 of
   the temps hold outputs until the end (#29215) and 20 hold uniforms
   (#29214). Estimate unknown until item 2.
4. **Smaller vertex output.** 30 dwords a vertex go to the UVS and the
   parameter buffer; several are `lowp` (colours, opacity, blur, widths).
   Packing them to 16 bits would cut the write. pco does not do it (26
   32-bit smooth varyings), so it is beyond pco and needs the TA counters
   first.
5. **3D: the Slint composition and the line fragment shader.** Measure the
   Slint lane's 3D now (it is already split per kick). A 1:1 copy of the map
   with a shorter shader than femtovg's 76-group image fill could save
   about 1 to 2 ms there. The line FS path is to be measured on host first.
6. **CPU side, to know what a draw's time is.** `draw_steps`
   (`src/core/draw_steps.rs`) times the GL core's steps exclusively
   (program and variant lookup, uniforms, attributes including index range
   scans, textures, state); the PowerVR back end has no steps, so its own
   work and its wait for the GPU (`wait_fence`, site `FRAME_SET` or `KICK`)
   both fall into "glDraw* outside the timed steps". The wait sites are
   named only for the log; their time is not summed. So today the data can
   tell GL core CPU work from the rest, but not back-end work from waiting.
   Timing `wait_fence` per site (or two PowerVR steps, wait and encode, as
   the GC7000 has) would split it. When the GPU is busy most of the frame,
   as measured on the board (#29239), the wait is likely most of a draw's
   time, which makes the GPU items above the ones that count.
7. **A same-board baseline under the DDK (board, Linux).** The DDK's TA time
   for the same line draws (section 1) says where the hardware's floor is
   for this content, and whether 16 ms is reachable by compiler work alone.
