<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: rpi5_gl_scanout, a V3D 7.1 frame in our own HVS6 plane (P11 after P9)

The design of `rpi5_gl_scanout`: a 1920x1080 V3D 7.1 frame
rendered into our own XBGR8888 HVS6 plane, with the memory layout, the cache
rules, the Y flip, the vblank swap and restore, what the 2026-11-25
`rpi5_scanout32` run does and does not answer, the verdict lines, and the
order of items G1-G5.

Status: G1-G4 are built and proven on the board. The probe
`tools/probes/rpi_5/rpi5_gl_scanout/` builds for `rpi_5` with -Werror and its
host checks pass (`verdicts_selftest.sh`, `layout_selftest.sh`). It ran on the
board and `verdicts.sh` passed: V3D 7.1 frames rendered into our own
XBGR8888 HVS6 plane, every frame read back correct (registers and byte
read-backs, not the screenshots), the vblank swaps landed, and the firmware's
plane list was restored. The evidence is the board slice
`tools/cts/log/2026-12-11-pi5-ref-78b1388f/` (its `README.md`, `console.txt`
and `verdicts.txt`); section 10 names each question the design asked and where
the slice answers it, and the probe's README has the session record. The
slice answers the open points on the byte order (section 3), the partial last
tile row and the Y flip (section 7), and the GPU VA window (section 4); the
text of the other sections is the design and stays **unverified** where the
slice does not cover it. The probe also carries a textured frame draw
(`-DRPI5_GL_SCANOUT_FRAME=textured`) with expected bytes, built and
host-checked; no board slice of it is on main, so it has no board verdict yet.
G5 (records) is not complete: section 10 says what it still needs.

The probe is the row `rpi5_gl_scanout (after the GL probes)` in the probe
table of `docs/notes/rpi5-display.md:153`, part of P11 Display (U3) of
`docs/notes/pre-study-rpi5.md:617`. The display side is stage 2 of
`docs/notes/rpi5-display.md:73-90` and its session rules
(`docs/notes/rpi5-display.md:136-139`); this note does not repeat them. The
`rpi5_scanout32` board runs are part of this design: an earlier one refused
its placement, a later one answered Q4 yes by registers, with the swaps
landing (section 2).

Citations are full repository paths; a bare `:N` names a line of the file
named just before it. Figures marked *(tile2)* or *(facts)* are the plan #390
reports glscan-tile2 and glscan-facts, hand-worked from
`driver/src/v3d/v3d_frame.c`, not host-run; **unverified** marks a point no
file at the tip proves. No board address, host name or UART path is in this
file.

## 1. Goal and non-goals

Goal: one Zephyr image for the Pi 5 that

- keeps the firmware's running scanout: it drives HDMI0 with a
  1920x1080 16 bpp picture and hotplug on that port
  (`docs/notes/rpi5-display.md:361-374`, Q6 answered);
- renders full-screen frames with the driver's 7.1 bin-and-render job — the
  `rpi5_triangle` path, board-proven at 64x64 with `FLDONE`/`FRDONE` and a
  read-back check at tolerance 3 (`driver/docs/rpi5-v3d71-facts.md:675-676`)
  — straight into one of two 32 bpp buffers;
- shows each buffer by swapping channel 0's list pointer `LPTRS` at vblank
  between two of our own plane slots
  (`tools/probes/rpi_5/rpi5_scanout32/README.md:36,107-112`);
- restores the firmware's list at the end and stops feeding the watchdog, so
  the board returns to Linux by tryboot
  (`docs/notes/rpi5-display.md:136-139`,
  `tools/probes/rpi_5/rpi5_scanout32/README.md:165-179`; the 2026-11-25
  session came back on its own,
  `tools/probes/rpi_5/rpi5_scanout32/README.md:365-370`).

Non-goals:

- No mode set, no pixel valve, HDMI, PHY or clock writes. The image writes
  only channel 0's `LPTRS` and list words its own placement check approved,
  and writes nothing at all when that check refuses
  (`tools/probes/rpi_5/rpi5_scanout32/README.md:14-21`,
  `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:122-130`). A full
  mode set stays the fallback, scheduled only if a boot leaves no picture
  (`docs/notes/rpi5-display.md:127-129`).
- No CPU copy or format conversion between the render target and the plane:
  the render target *is* the plane's buffer. `docs/notes/rpi5-display.md:153`
  still reads "converts or copies it into the plane"; the byte-order answer
  of section 3 makes the copy unnecessary, and this note plans without one.
- No textures until P10 merges (`docs/notes/pre-study-rpi5.md:616`): a
  textured frame is out of G2-G4.
- No camera: the farm lists none for the Pi 5, and verdicts come from
  registers and bytes (`docs/notes/rpi5-display.md:155-164`).

## 2. What the board already says (2026-11-25)

The stage-2 probe `rpi5_scanout32` ran once on the Pi 5 (tryboot, image from
`458834ea`; record `tools/probes/rpi_5/rpi5_scanout32/README.md:351-422`):

- It **refused its placement and wrote nothing**: the firmware's list at
  `HEADE` 672 reaches no END word within the walked 256-word window (8
  entries, stopped at word 896), and with no END the library puts our list
  only wholly before `HEADE`
  (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:17-19,41-50,428`),
  where words 32..671 hold 619 non-zero words, so no 20-word zero span was
  found (`tools/probes/rpi_5/rpi5_scanout32/README.md:372-380`).
- **Q4 is answered yes** by the third run (2026-11-27, image `c0b4f33b`,
  `q4: yes`, 8 of 8 swaps `landed=yes why=landed`, `u3 restore: PASS`;
  `tools/probes/rpi_5/rpi5_scanout32/README.md`, "2026-11-27";
  `docs/notes/rpi5-display.md` section 4). The first run's
  refusal to place its list (no END found by a 256-word walk) was
  fixed by the whole-memory walk, which put our list at word 929 right
  after the firmware's END at word 928. This is a register answer; nobody
  looked at the picture.
- The read-only compare of the firmware's 256 words passed with exactly one
  differing word, 676, entry offset 4, the declared `4:skip` word: the HVS
  writes that context word back while scanning
  (`tools/probes/rpi_5/rpi5_scanout32/README.md:390-392,407-410`; Q2's board
  answer `docs/notes/rpi5-display.md:194-210`; the Linux reading behind it
  `driver/docs/rpi5-v3d71-facts.md:438`). This is already folded into the
  probe: the knob `RPI5_SCANOUT32_HW_WORDS` defaults to `4:skip`
  (`tools/probes/rpi_5/rpi5_scanout32/CMakeLists.txt:34`), the skip applies
  to the firmware's span and to our own slot read-back
  (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:156-181`,
  `tools/probes/rpi_5/rpi5_scanout32/README.md:59-89`), and every differing
  word is named and judged
  (`tools/probes/rpi_5/rpi5_scanout32/README.md:91-105`).

So the frame loop below runs on top of a library whose swap and restore
mechanics are written and host-checked against a channel model
(`tools/v3d/check71.d/hvs6_dlist_swap.sh`, 269 checks,
`tools/probes/rpi_5/rpi5_scanout32/README.md:181-187`) but not yet proven by
a board swap. Everything about a swap that follows is **unverified** on this
firmware until a fixed `rpi5_scanout32` makes one.

## 3. The plane

Linear, unscaled, one plane — the entry `hvs6w_write_plane` writes
(`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:106-148`): a 9-word
entry plus the list's END word, 10 words (`:66-69`); the decoder's ADDR_MODE
0 (linear) comes from the zeroed field (`:104`); no POS1 word, no scaling, no
flip, no tiling (`:31`).

| Field | Value | Source |
|---|---|---|
| Size and position | 1920x1080 at (0,0) — the firmware's mode | `docs/notes/rpi5-display.md:361-374`; the same frame bounds as `rpi5_scanout32` (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:155-156`) |
| Depth | 32 bpp | `hvs6w_bpp` returns 4 for the 8888 formats (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:87-99`) |
| Pitch | 7680 bytes = 1920 x 4; checked as a multiple of 4, at least one row, at most 17 bits | `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:120-121`; `pitch = w * 4` at `tools/probes/rpi_5/rpi5_scanout32/src/main.c:1035` |
| Buffer size | 1920 x 1080 x 4 = 8294400 bytes per buffer | `tools/probes/rpi_5/rpi5_scanout32/src/main.c:155-158` (`FB_BYTES`) |
| Fetch address | 40-bit `addr`, carried in PTR0 upper bits and PTR1 | `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:122-123`, `:142-143` |

**Format.** The 7.1 raster store writes R, G, B, A to memory bytes 0-3
*(facts, host reading, never run against a scanout)*. With that memory order
the window format is `RGBA8888` ("R,G,B,A in memory",
`driver/zephyr/lib/board/rpi5_scanout/hvs6_fmt.h:55-58`), and the scanout
entry for it is **XBGR8888**: format code `RGBA8888` (7) with order `ABGR`
(`driver/zephyr/lib/board/rpi5_scanout/hvs6_fmt.h:47-53`, table row `:77`,
inverse map `:108-114`, Linux's use of these two orders `:22-27`). The plane
must therefore be XBGR8888, not the XRGB8888 `rpi5_scanout32` uses today
(`tools/probes/rpi_5/rpi5_scanout32/README.md:6`, the `u3 plane` line at
`tools/probes/rpi_5/rpi5_scanout32/src/main.c:1053-1056`). The writer can
express it (item G1, merged as g1-xbgr): `enum hvs6w_format` has XRGB8888,
ARGB8888, RGB565, XBGR8888 and ABGR8888
(`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:47-55`); the two
ABGR formats get code `RGBA8888` with order `ABGR`, every other 32-bit
format order `ARGB` (`:125-135`). No probe uses it yet: `rpi5_scanout32`
still places XRGB8888. Whether the 7.1 store can
swap R and B is **unverified** (glscan-survey found no such setting);
XRGB8888 would need it, so it is not the plan. If the byte-order answer at
G2/G4 turns out reversed, the plane becomes XRGB8888 and G1 is dropped.

Alpha is ignored: CTL2 is written opaque (`HVS6W_CTL2_OPAQUE` at
`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:73-74`, written at
`:139`) and the CTL0 alpha-mask field is FIXED (`:70-72`, `:135-137`). The
entry's word 4 is the POS3 context word (the writer puts Linux's filler
`0xc0c0c0c0` there, `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:75-76,141`)
— the one word the HVS writes back
(`driver/docs/rpi5-v3d71-facts.md:438`, confirmed on the board, section 2),
so our own slot keeps the same `4:skip` treatment at its read-back
(`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:165-168,1411-1429`).

## 4. The buffers

Two buffers A and B, `FB_BYTES` each, page-aligned static arrays in the
image (the pattern `rpi5_scanout32` already uses:
`tools/probes/rpi_5/rpi5_scanout32/src/main.c:155-158`, `:199-200`). They
live in the image's `sram0`: every Pi 5 probe overlay sets `sram0` to 32 MiB
from `0x200000`, below 4 GiB
(`tools/probes/rpi_5/rpi5_scanout32/boards/rpi_5.overlay:4,14-15`). 2 x
8294400 = 16588800 bytes fit the 32 MiB region with the kernel, the job's
control lists, tile allocation and tile state (section 7); the image must
link, as `rpi5_scanout32` did with the same two arrays.

One buffer, two addresses:

- **For the HVS**, the ARM physical address, which *is* the bus address:
  the offset is 0, the identity, because the BCM2712 `soc` has no
  dma-ranges (`driver/zephyr/lib/board/rpi5_scanout/bus_addr.h:35-44`), and
  display-path addresses are 40 bits (`:46-60`, refused at
  `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:122-123`).
  `rpi5_scanout32` converts `k_mem_phys_addr` through `bcm2712_arm_to_bus`
  (`driver/zephyr/lib/board/rpi5_scanout/bus_addr.h:144-157`, called at
  `tools/probes/rpi_5/rpi5_scanout32/src/main.c:1043-1044`), prints both
  values (`:1047-1051`), and puts the bus value in the plane entry
  (`:1074`, `:1161`). IOMMU4 is off on the board, so a list address is
  an ARM physical address (`docs/notes/rpi5-display.md:43`).
- **For the V3D**, a GPU VA from the probe's own page table: `gpu_map` maps
  the buffer's physical address into the job's VA space, writable
  (`tools/probes/rpi_5/rpi5_triangle/src/main.c:143-157`; the triangle maps
  its target the same way at `:253`, every job object at `:247-253`).

**Open — the GPU VA window.** `rpi5_triangle` maps 16 MiB of GPU VA from
1 MiB with one 4096-entry page table
(`tools/probes/rpi_5/rpi5_triangle/README.md:27`,
`tools/probes/rpi_5/rpi5_triangle/src/main.c:54`), and its board run worked
inside `VA 0x100000..0x12c000` (`driver/docs/rpi5-v3d71-facts.md:675`). The
two framebuffers alone take 16588800 bytes of the 16 MiB window before the
tile allocation, tile state, lists and shaders. G2 must either enlarge the
window (more page-table entries) or map only the buffer being rendered. Not
decided here.

**Guard rows.** 1080 is not a multiple of 64 (section 7), so a full-tile
store could write past the last row; give each buffer the guard rows the
triangle gives its target (`TGT_BYTES` adds two rows and rounds to a page,
`tools/probes/rpi_5/rpi5_triangle/src/main.c:57-63`, sentinel-filled at
`:375-376`; board record "guard rows unchanged",
`driver/docs/rpi5-v3d71-facts.md:676`), and keep the buffers from being
neighbours the store can overrun into.

## 5. Cache rules

The buffers are cacheable image RAM, never mapped a second time
(`device_map` of a RAM page is `-EBUSY` and a panic,
`tools/probes/rpi_5/rpi5_scanout32/README.md:54-57`). All of this needs
`CONFIG_CACHE_MANAGEMENT=y`, or every `sys_cache_data_*` call is a no-op
(`tools/probes/rpi_5/rpi5_scanout32/prj.conf:9-11`).

1. **Before the job**, flush and invalidate every range the job reads or
   writes — control lists, shader code, vertices, tile allocation, tile
   state, overflow block and the target — with
   `sys_cache_data_flush_and_invd_range` (the triangle's `clean()`,
   `tools/probes/rpi_5/rpi5_triangle/src/main.c:158-168`, purpose: the GPU
   sees the CPU's bytes and no dirty CPU line later lands over the GPU's;
   calls at `:378-381`). For the target this drops dirty lines so a CPU line
   of the *previous* frame cannot be written back over the new pixels.
2. **After the job**, clean the V3D's own caches with `v3d_caches_clean`
   (`tools/probes/rpi_5/rpi5_triangle/src/main.c:416`): the GPU caches must
   not keep lines of pixels the HVS will fetch from RAM. The Linux-side
   cache steps this mirrors are
   `driver/docs/rpi5-v3d71-facts.md:163-185` (invalidate before each queue
   start at `:169,184-185`; clean after a job at `:172`).
3. **Before a CPU read-back**, invalidate the range
   (`sys_cache_data_invd_range` at
   `tools/probes/rpi_5/rpi5_triangle/src/main.c:424`; the s32 pattern
   read-back cleans and invalidates at
   `tools/probes/rpi_5/rpi5_scanout32/src/main.c:1254-1255`).
4. **A CPU write to a buffer** (a test pattern, not a rendered frame) is
   followed by `sys_cache_data_flush_range`
   (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:1041-1042`).
5. **List words** are device memory in the SoC window: no cache line holds
   them (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:262-269`,
   `tools/probes/rpi_5/rpi5_scanout32/README.md:56-57`); the library still
   cleans its list range and barriers before `LPTRS`
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:260-263,1430-1434`),
   a no-op there.

**Open:** which GPU flush makes a render visible to the HVS's fetch is not
proven on a board yet (no probe has combined a job with a scanout read-back
of the same bytes). Step 2 plus G4's pixel samples are the test.

## 6. The frame loop

It reuses `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h`
unchanged; the sequence below is the library's (`:114-154`), except the
placement of step 2, which `rpi5_scanout32` does itself. The placement
refusal of section 2 is fixed (section 10, item 1); the swap lines below
ran on the board on 2026-11-27 with an XRGB8888 plane (section 2).

1. **Snapshot** the firmware's `LPTRS` and its list walked entry by entry to
   its END (`hvs6s_snapshot`,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:931`; rules
   `:115-121`, 256-word window `:284-289`), hashing the span with the declared
   hardware words left out (`:156-164`).
2. **Place** two slots, 20 words (10 each — `HVS6W_LIST_WORDS` at
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:69`, the pair
   span at `tools/probes/rpi_5/rpi5_scanout32/src/main.c:165-166`): the
   firmware's list is walked to its END over the whole list memory and our
   pair starts at the word after that END, never below word 32, inside the
   list memory and the 12-bit `LPTRS` field, clear of the other channels'
   lists, `HEADE` and `LACT`
   (`swap_place_after_end` at
   `tools/probes/rpi_5/rpi5_scanout32/src/swap_check.h:824`, rule at
   `tools/probes/rpi_5/rpi5_scanout32/src/main.c:19-28`; the library's
   zero-word first fit, `hvs6s_place_io`, is not used because the unused
   list memory holds a `0xb0b0b0b0` fill). No word value decides it, and
   no END means refusal. On the board: `u3 walk: heade=672 end=928 ...
   place=929`, slot A at 929 and slot B at 939
   (`tools/probes/rpi_5/rpi5_scanout32/README.md:268,456`). A refusal names
   the reason and writes nothing
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:409-432`,
   `tools/probes/rpi_5/rpi5_scanout32/src/main.c:1019-1024`).
3. **Render frame n into the hidden buffer** — the one the channel does not
   scan: buffer B on odd n, A on even (the alternation `rpi5_scanout32`
   already swaps, `tools/probes/rpi_5/rpi5_scanout32/README.md:36`). One 7.1
   job at 1920x1080 with the tiling and sizes of section 7 and the Y flip of
   section 7, cache steps 1-3 of section 5.
4. **Wait for the job**: bin and render done (`FLDONE`/`FRDONE` core
   interrupts, `driver/docs/rpi5-v3d71-facts.md:97-98`, within bounded polls
   as on the board, `driver/docs/rpi5-v3d71-facts.md:675-676`), no overflow
   block. A timeout or `OUTOMEM` stops the loop before any swap: a buffer
   the job did not finish is never shown. The poll bound is **unverified**
   (`rpi5_scanout32` uses `MAX_POLLS` 200, about 12 frames,
   `tools/probes/rpi_5/rpi5_scanout32/src/main.c:163`).
5. **Swap at vblank**: `hvs6s_swap`
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1387`) builds
   the slot's entry from `cfg.plane` — the bus address of the buffer just
   rendered, as `rpi5_scanout32` sets it per swap
   (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:1074`, `:1161`) — writes the
   10 words and reads every one back with the `4:skip` tolerance
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1409-1429`),
   cleans and barriers (`:1430-1434`), waits for a frame edge found by reads
   only: channel 0's `STATUS.FRCNT` (bits 21:16,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_vblank.h:54-57`) read in a
   tight loop until it steps (`hvs6s_wait_vblank_reads` at
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1283`; the
   read-only detector `hvs6v_wait_frame` at
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_vblank.h:124`, rule `:9-11`;
   the same loop carried in the library as `hvs6s_find_step`,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1255`); then
   writes `LPTRS` as one write
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1452`; Linux
   updates a live channel the same way, `:93-95`). Taking the FRCNT step as
   the start of the vertical blank is an assumption no source states
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:202-206`), and
   `PV_INTSTAT` is not touched
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_vblank.h:17-19`).
6. **The swap counts only when `DL.LACT` picks the new list up**: a tight
   loop reads `DL` then `STATUS` until `DL.LACT` (bits 11:0,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:295-298`) equals
   the head just written
   (`hvs6s_tight_loop` `:1335`, `:1466`; the bounded criterion `:136-145`,
   error `HVS6S_ERR_LACT_PICKUP` `:430`, `:1549`; Linux completes a flip the same
   way, `:96-102`, `driver/docs/rpi5-v3d71-facts.md:507-512`). The s32 bounds
   apply: `LACT_FRAMES` 4 frames past the write
   (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:174`).
7. **Do not reuse the other buffer yet**: the swap returns only after
   `FRCNT` advanced twice past the write (`HVS6S_SETTLE_FRAMES` 2,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:312`, enforced
   `:143-145,1534-1544`; Linux ages a list
   one frame past the swap and the library uses two to be safe, `:103-105`).
   Only then may the next frame render into the buffer the channel has left;
   `rpi5_scanout32` additionally holds each buffer on screen 1 s
   (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:161`, `k_msleep` at
   `:1104`, `:1196`).
8. **Alternate for a fixed number of frames** (8, as in S8,
   `tools/probes/rpi_5/rpi5_scanout32/README.md:36`), printing one `u3 swap`
   and one `u3 vblank` record per swap
   (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:616-670`; judged by
   `tools/probes/rpi_5/rpi5_scanout32/verdicts.sh:52-58,105-111`).
9. **Restore**: `hvs6s_restore`
   (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_swap.h:1568`) finds a
   frame edge by reads again (`:1596-1602`), writes the firmware's `LPTRS`
   back —
   always, even when no edge was found (`:1607`, safety `:245-248`) — waits
   two `FRCNT` advances and `DL.LACT` back on the firmware's head
   (`:146-151`, `dlswap restore-lact`), then compares the firmware's span
   byte-equal against the snapshot **except the declared hardware-written
   word** (`tools/probes/rpi_5/rpi5_scanout32/README.md:33,59-89`; the
   default `4:skip` at `tools/probes/rpi_5/rpi5_scanout32/CMakeLists.txt:34`;
   the fold of Q2's answer into the probe, every differing word named at
   `README.md:91-105` and judged by
   `tools/probes/rpi_5/rpi5_scanout32/verdicts.sh:564-583` with its selftest).
   The
   restore runs whatever failed after the first write
   (`README.md:42`). Our own slot words go back to zero only when the
   restore has passed (`README.md:18-20`).
10. **Stop feeding the watchdog**: the board returns to Linux by tryboot
    through `tools/board.sh pi5`
    (`tools/probes/rpi_5/rpi5_scanout32/README.md:165-179`,
    `docs/notes/rpi5-display.md:136-139`), as the 2026-11-25 run did even in
    its failure (`README.md:365-370`).

No step programs the pixel valve, HDMI or PHY. Whether the swap is
glitch-free on screen (Q4, answered yes by registers in `docs/notes/rpi5-display.md` section 4) stays what
only a landed swap plus registers can say, with the limits spelled out at
`docs/notes/rpi5-display.md:315-322`: `landed=yes` means "no register shows
a problem" (the landing rules, `tools/probes/rpi_5/rpi5_scanout32/README.md:107-155`).

## 7. Frame sizes, Y orientation, edge tiles

**Tiling.** With one 32 bpp render target and no MSAA, the 7.1 branch takes
the first table size whose colour and depth fit the TLB — 64x64
(`driver/src/v3d/v3d_frame.c:57-62,77-93`; the board jobs used 64x64,
`driver/docs/rpi5-v3d71-facts.md:675-676`). Tiles: 1920/64 = 30 by
ceil(1080/64) = 17, 510 tiles, the last tile row covering only
1080 − 16 x 64 = 56 rows *(tile2)* (`driver/src/v3d/v3d_frame.c:94-95`).
Supertiles 2x2, 15 x 9 = 135 ≤ 256 (`driver/src/v3d/v3d_frame.c:97-115`,
`V3D_MAX_SUPERTILES` at `:22`; the port's rule, not checked against Mesa's
`v3dx_rcl.c`, which is not vendored). Framebuffer width 1920 sits under the
7.1 limit 7680 (`driver/docs/rpi5-v3d71-facts.md:666`).

**Sizes.** From `v3d_frame_alloc_sizes` (`driver/src/v3d/v3d_frame.c:118-128`):
tile state 510 x 256 = 130560 bytes (`:127`); tile allocation grows by
510 x 128 / 2 bytes per draw, capped at 512 KiB (`:124-125`). The report's
figure 110592 for one draw *(tile2)* does not match a hand read of
`:122-126`, which gives 106496 — **unverified**, G2 recomputes it. The
triangle proves the function's own numbers (16384 for one draw at 64x64,
`tools/probes/rpi_5/rpi5_triangle/src/main.c:328-335`, board-confirmed
`driver/docs/rpi5-v3d71-facts.md:676`): the probe computes with
`v3d_frame_tiling_gen`/`v3d_frame_alloc_sizes`, prints the sizes before
using them, and refuses when a static array is too small, as
`rpi5_triangle` does (`tools/probes/rpi_5/rpi5_triangle/src/main.c:329-335`).

**Edge tiles.** Whether the store writes only the 56 rows of the partial
last tile row, or a full 64, is **unverified**; the guard rows of section 4
cover both. G4's read-back samples in the last tile row answer it.

**Y.** GL's row 0 is the bottom of the picture; the HVS fetches memory row 0
as the top line (POS0 y and POS2 lines at
`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:138,140`). The
board-proven case is *not* flipped: `y0_top = false` puts GL y=0 at memory
row 0, and the triangle's read-back matched unflipped
(`tools/probes/rpi_5/rpi5_triangle/src/main.c:322-323`; "rows not flipped",
with a flipped re-check giving more wrong pixels at `:482-487`,
`driver/docs/rpi5-v3d71-facts.md:676`). A full-screen frame therefore needs
one flip, not two. The plan takes the viewport path, Mesa's:
`v3d_viewport_gl(.., y0_top = true, fb_height = 1080, ..)`
(`driver/src/v3d/v3d_frame.c:369-386`) with `v3d_wpos_gl(true, 1080, ..)`
for `gl_FragCoord` (`:388-394`). The store's `Height` flip field is the
alternative, **unverified**. The plane's own v-flip bit in PTR0
(`driver/docs/rpi5-v3d71-facts.md:439`) is not used: the note keeps the
entry as `hvs6w_write_plane` writes it (no flip,
`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:31`). Neither flip
has run at 1920x1080; G4's orientation line (section 8) is where that gets
proven.

## 8. Verification: registers and bytes, with a KVM screenshot to confirm

The Pi 5 has no camera the farm can lease, and nothing is judged by a
picture (`docs/notes/rpi5-display.md:155-164`; the s32 statement,
`tools/probes/rpi_5/rpi5_scanout32/README.md:222-228`). A monitor frame, if
someone takes one, confirms and never proves
(`docs/notes/rpi5-display.md:160-162`).

The G4 board session (`rpi5_gl_scanout`) leases `target:rpi5-display` (the
NanoKVM on the Pi 5's HDMI output, 1920x1080 screenshots) together with
`target:rpi5`, as `docs/notes/rpi5-display.md` section 3 ("Observation")
says. It takes the screenshots there: one under Linux (reference), one while
the image holds a rendered frame (after the `u3 plane:` line, before the
watchdog), one after the return to Linux, and attaches them to the record.
They are confirmation only (something scans out, the sink kept sync, the
picture returns); the verdict stays the registers and byte read-backs below.
No address of the KVM goes in a file; `target:rpi5-console` stays for
observing or recovering.

The proof is: the placement lines; the per-swap `u3 swap` and `u3 vblank`
lines with `FRCNT` advancing through each swap and `DL.LACT` picking the new
head (`tools/probes/rpi_5/rpi5_scanout32/src/main.c:616-660`, judged by
`tools/probes/rpi_5/rpi5_scanout32/verdicts.sh:87-124`); the
`u3 restore: PASS byte-equal except hw words` line
(`tools/probes/rpi_5/rpi5_scanout32/README.md:38`); and a CPU read-back of
each buffer after an invalidate (section 5 step 3), checking inside, outside
and at the edge of the rendered shape with the triangle's tolerance 3
(`tools/probes/rpi_5/rpi5_triangle/src/main.c:71`, `:437`, `:498`). The slot
entry read back from the list must name the buffer just rendered, as s32's
sequence judge requires of every swap
(`tools/probes/rpi_5/rpi5_scanout32/README.md:36`).

`docs/notes/rpi5-display.md:153` proposed the line `rpi5_gl_scanout: 4096 px,
0 wrong` (the 64x64-triangle figure). The per-frame lines below are the plan
at the tip; the exact names are proposals, **unverified**, and every one
follows the "every step prints a line even on the failing path" rule
(`tools/probes/rpi_5/rpi5_scanout32/README.md:25`):

| Line | Meaning |
|---|---|
| `rpi5_gl_scanout: frame <n> buf <A\|B> job done\|timeout\|error <hex>` | step 4 per frame |
| `rpi5_gl_scanout: frame <n> readback <n> px, <n> wrong` | step 3's read-back of frame n against the expected render |
| `rpi5_gl_scanout: orientation <ok\|flipped>` | the top screen row holds the shape's top (section 7) |
| `rpi5_gl_scanout: PASS (...)` / `FAIL (reason)`, then `feeding stopped, reset expected ...` | the end line, as s32's (`tools/probes/rpi_5/rpi5_scanout32/README.md:40`) |

The judge is a `verdicts.sh` with a host selftest, reusing s32's rules: PASS
needs the placement valid, every swap counted with its pickup, every swap
landed, and the restore byte-equal but for declared words
(`tools/probes/rpi_5/rpi5_scanout32/verdicts.sh:126-149`); a refusal is
`FAIL (placement refused: ...)` with `q4: unanswered` (`:137-138`); a
missing line is an incomplete log, never a PASS (`:349-352`). The plane line
must name `fmt=XBGR8888` after G1 (today's prints `fmt=XRGB8888`,
`tools/probes/rpi_5/rpi5_scanout32/src/main.c:1053`).

## 9. The ordered items

- **G1 — XBGR plane format** (writer part merged as g1-xbgr).
  `hvs6w_format` has `HVS6W_XBGR8888` (code 7, order ABGR) and
  `hvs6w_write_plane` writes it
  (`driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:47-55`,
  `:125-135`); the format table already knows the entry
  (`driver/zephyr/lib/board/rpi5_scanout/hvs6_fmt.h:77`). Its host mock and
  check script exist and get the case
  (`driver/zephyr/lib/board/test/hvs6_dlist_write_mock.c`,
  `tools/v3d/check71.d/hvs6_dlist_write.sh`). Depends on nothing, not even
  P9. Plan item g1-xbgr.
- **G2 — probe skeleton (done).** New `tools/probes/rpi_5/rpi5_gl_scanout/`
  (main.c; prj.conf with the watchdog and `CONFIG_CACHE_MANAGEMENT` as
  `tools/probes/rpi_5/rpi5_scanout32/prj.conf:6-11`; CMakeLists; the s32
  overlay): the two buffers with guard rows, `gpu_map`, the sizes from
  `v3d_frame_alloc_sizes`, the `y0_top = true` viewport, one 7.1 render into
  buffer A, the read-back lines — no swap yet. It also settles the GPU VA
  window of section 4 and rechecks the size figures of section 7 on the
  host. Needs P9 merged (`docs/notes/pre-study-rpi5.md:615`).
- **G3 — frame loop (done).** Section 6 on the placement s32 now uses: the whole-memory
  walk finds the firmware list's END (word 928) and puts our list right
  after it (word 929; `tools/probes/rpi_5/rpi5_scanout32/README.md`,
  "2026-11-27"), with host mock checks in
  `tools/v3d/check71.d/hvs6_dlist_swap.sh`. The board answer to Q4 came
  with s32's third run (2026-11-27: `q4: yes`); G3 takes it as it is. Needs G1, G2.
- **G4 — board session (done, slice `2026-12-11-pi5-ref-78b1388f`).** The probe's `verdicts.sh` and selftest first (the
  s32 pattern, `tools/probes/rpi_5/rpi5_scanout32/README.md:181-187`), then
  one run on `target:rpi5` with the exclusive `target:rpi5-console`, through
  `tools/board.sh pi5` with `BOARD_END_RE` and tryboot
  (`tools/probes/rpi_5/rpi5_scanout32/README.md:165-179`): read-back lines,
  `FRCNT` through each swap, every swap landed, `u3 restore: PASS`, the
  board back in Linux by the watchdog. Session rules:
  `docs/notes/rpi5-display.md:136-139`, `tools/probes/rpi_5/README.md:24-34`.
- **G5 — records (open, see section 10).** The probe's README with the session record; the U3 row
  of `docs/notes/pre-study-rpi5.md:575`; the index line in
  `tools/probes/rpi_5/README.md`; and the run's slice under
  `tools/cts/log/`, in a commit of its own.

## 10. Open questions and what the board slice settled

The run of the probe is recorded in the slice
`tools/cts/log/2026-12-11-pi5-ref-78b1388f/` (`README.md`, `console.txt`,
`verdicts.txt`). This section does not repeat it: it names the questions
the design asked and where the slice answers them, and what stays open.

Answered by the slice (read the slice for the lines and values):

1. Placement (section 2): our list sits right after the firmware list's END
   and the walk is kept; the restore is byte-equal except the hardware-written
   word the probe declares.
2. Q4 of `docs/notes/rpi5-display.md` section 4: yes, by registers. The
   proof limits in that section stand.
3. The byte order: the 7.1 store writes R,G,B,A, and the plane reads it as
   XBGR8888 (the `fmt=XBGR8888` read-back).
4. The partial last tile row and the `y0_top = true` viewport at full size:
   the slice's orientation and edge-row lines.
5. The GPU VA window: a bigger page table than `rpi5_triangle`'s, as G2
   decided (section 4).
6. Tile allocation and tile state sizes (section 7): the slice's size line
   matches `layout_selftest.sh`.
7. Whether a raw RGB plane needs the UPM fields in PTR0 that Linux sets
   (`tools/probes/rpi_5/rpi5_scanout32/README.md:227-229`,
   `driver/zephyr/lib/board/rpi5_scanout/hvs6_dlist_write.h:33-36`): frames
   that render and read back show the fetch path works with the probe's
   values.
8. Frame time (`driver/zephyr/lib/board/rpi5_scanout/hvs6_vblank.h:46`): not
   needed for a PASS, since the swap waits for the job and then for vblank;
   the slice has the job times.
9. Whether the hardware writes list words other than entry offset 4
   (`driver/docs/rpi5-v3d71-facts.md:534-535`): the slice's restore line
   shows only that word differed. s32's knob takes up to four offsets if a
   later run shows more.

Still open:

- Which GPU cache flush makes a render visible to the HVS's fetch (section
  5). The run is answered by the byte read-back plus the screenshots, not by
  a latch bit. Start from `driver/docs/rpi5-v3d71-facts.md:163-185`.
- A textured frame in the plane. The probe's `src/gl_frame.c` has the draw
  and `verdicts.sh` the six-point byte check, both host-checked. A textured
  board slice does not exist under `tools/cts/log/` on main yet; it needs a
  session with `target:rpi5`, `target:rpi5-display` and the console leased.
- G5: `tools/probes/rpi_5/README.md` has no index line for the probe yet, and
  the U3 row of `docs/notes/pre-study-rpi5.md:575` still says scanout of a
  rendered frame waits for P9 and P10. The scanout code the probe takes from
  `rpi5_scanout32` by include is not a shared library yet. A textured board
  slice completes the record.
