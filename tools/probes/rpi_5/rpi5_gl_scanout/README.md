<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# rpi5_gl_scanout

G1-G4 of `docs/notes/rpi5-gl-scanout.md` (built, board-proven): full-screen V3D 7.1 frames
rendered straight into our own 32 bpp XBGR8888 HVS6 plane, shown by swapping
channel 0's list pointer at vblank between two plane slots, then the
firmware's list restored. Part of P11 (Display, U3) of
`docs/notes/pre-study-rpi5.md`, ROADMAP stage 5 (issue #7). G4 ran on the
board and passed; the session record is at the end of this file.

The probe is two halves on code that is already board-proven:

- **The display half** is `rpi5_scanout32`'s sequence, unchanged: S1..S11,
  `hvs6_dlist_swap.h`, and `rpi5_scanout32/src/swap_check.h` and
  `io_filter.h` (included from that probe, not copied). The firmware's list
  is walked from `LPTRS.HEADE` to its END over the whole list memory, our two
  10-word slots go right after the END (word 929 on the board), their words
  are saved and written back. Swap 1 is `run_swap1` (its own snapshot, the
  placement checked again, the swap to slot A and the restore). Then slot B
  is checked, and swaps 2..8 go through `hvs6s_swap`, each written just after
  an `FRCNT` step and counted only when `DL.LACT` picks it up. The final
  restore is byte-equal except the declared hardware-written word
  (`4:skip`). Then the watchdog is no longer fed. Only channel 0's `LPTRS`
  and our 20 list words are written. No pixel valve, HDMI or PHY register is
  written.
- **The GPU half** (`src/gl_frame.c`) is `rpi5_triangle`'s path: M1 (the V3D
  clock through the mailbox, power-on, identity), M2 (one page table, the
  MMU), and the driver's clear-then-triangle job (`v3d_frame_build_triangle`,
  `v3d_frame.c` + `v3d_frame71_tri.c` at `V3D_CL_VER` 71, Mesa's shaders from
  `rpi5_triangle/src/shaders.c`), here at 1920x1080 and into a plane buffer.

## What the image does

Every step prints a line, also when it fails or cannot run.

| Step | What | Console |
|------|------|---------|
| S1..S6 | `rpi5_scanout32`'s: HVS version, channel 0's registers and `FRCNT` series, the firmware's list, pixel valve 0 read only, the snapshot, the walk to the END and the placement right after it | as `rpi5_scanout32` with the `rpi5_gl_scanout:` prefix; `u3 snapshot`, `u3 walk`, `u3 dlist` |
| G2 | only if the firmware's plane is 1920x1080 (else `G2 skip: ...`, nothing is shown). The V3D up (M1, M2), the programs placed, the frame's sizes from `v3d_frame_tiling_gen`/`v3d_frame_alloc_sizes`, printed and checked against the static arrays. Then **frame 1 into buffer A**, read back | `M1 ...`, `M2 mmu_init: 0`, `rpi5_gl_scanout: G2 page table: ...`, `G2 frame 1920x1080: tile 64x64, 30x17 tiles, supertile 2x2 (15x9), ... tile alloc 106496 ..., tile state 130560 ...`, `G2 gpu ok (0)`, the frame lines below |
| S7 | the plane: XBGR8888 (the 7.1 raster store writes R, G, B, A to bytes 0..3, note section 3), the fetch address is the bus address of row 0 of buffer A / B (ARM physical, `bus_addr.h`) | `S7 buffers ok ...`, `u3 plane: addr=0x.. fmt=XBGR8888 pitch=7680 w=1920 h=1080 addr_b=0x.. content=v3d71-frames` |
| S8 / G3 | 8 swaps, A, B, A, B ... Before swap k (k >= 2), **frame k is rendered into the buffer swap k shows** (A for odd k, B for even). The channel is not scanning that buffer: swap 1 restored the firmware's list, and every later swap returns only two `FRCNT` advances after the channel left the other buffer. A frame whose job did not finish stops the swaps before its swap, so a buffer the job did not finish is never shown. Each buffer stays up 1 s | per frame the frame lines below; per swap `rpi5_scanout32`'s `dlswap ...`, `u3 swap <k>: buf A\|B ...`, `u3 vblank <k>: landed=...`; `u3 named: ...` after swap 1 |
| S9 | the count of frames rendered and read back wrong (each frame was read back right after its job) | `rpi5_gl_scanout: S9 frames <n> rendered, <w> read back wrong` |
| S10, S11 | `rpi5_scanout32`'s restore and compare, our words written back, the main stack's high-water mark | `dlswap restore-...`, `u3 restore: PASS\|FAIL ...`, `S11 main stack ...` |
| | the end line, then the watchdog is no longer fed | `rpi5_gl_scanout: PASS (...)` or `rpi5_gl_scanout: FAIL (reason)`, then `rpi5_gl_scanout: feeding stopped, reset expected ...` |

The frame lines, one set per frame n:

```
rpi5_gl_scanout: frame <n> buf A|B job done (bin 0, render 0, caches_clean 0, overflow blocks <u>, <us> us; BCL .. RCL .. indirect .. bytes, clear 0x.., target VA 0x..)
rpi5_gl_scanout: frame <n> buf A|B job timeout (bin|render <rc>)        (instead, then the stall registers)
rpi5_gl_scanout: frame <n> buf A|B job error 0x<core INT_STS> (...)     (instead)
rpi5_gl_scanout: frame <n> readback 2073600 px, <w> wrong (inside ../.. wrong, max diff .., outside ../.. wrong, edge ../.. wrong, tol 3, rc ..), guard <g> of 122880 bytes changed, edge rows 1080..1087 <e> of 61440 bytes changed (record)
rpi5_gl_scanout: frame <n> pixel centre|near apex|top-left|bottom-right|last tile row (x,y): rr gg bb aa
rpi5_gl_scanout: frame <n> orientation ok|flipped|unknown (apex at memory row 135 of 1080, the top row is memory row 0; ..)
```

Every frame clears to its own colour (`CLEARS[]` in `src/gl_frame.c`, by the
frame number), so a read-back tells frame n from the frame two before it in
the same buffer. The read-back is `tri_check.h` over every pixel at
tolerance 3, with the expected shape computed through the same `y0_top`
viewport the job used. `orientation ok` needs 0 wrong pixels with the apex
(GL's top) in the top half of memory, which the HVS shows at the top.
Otherwise the same check runs with the rows upside down (`flipped` when that
one passes).

## Decisions (G2)

- **GPU VA window** (note section 4, "Open"): the two buffers are
  2 x 8478720 bytes, more than `rpi5_triangle`'s 16 MiB window. The page
  table has 8192 entries (32 MiB of VA from VA 0), and every buffer, both
  plane buffers included, is mapped once at init from VA 1 MiB. The mapped
  VA ends at 0x011fa000.
- **Guard rows** (section 4): 8 rows above row 0 (61440 bytes, 15 pages, so
  the plane's fetch address is page aligned as `rpi5_scanout32`'s was) and 16
  below row 1079. The last tile row covers rows 1080..1087. Those 8 rows are
  printed as a record (`edge rows ...`): they answer section 7's "Edge tiles"
  question, whether the store writes a partial tile row whole, and decide
  nothing. The top rows and rows 1088..1103 must not change.
- **Y** (section 7): `v3d_viewport_gl(.., y0_top = true, 1080, ..)` and
  `v3d_wpos_gl(true, 1080, ..)`. The apex lands at memory row 135.
- **Sizes** (section 7), recomputed on the host by `layout_selftest.sh` with
  the driver's own `v3d_frame.c`: 64x64 tiles, 30x17 = 510, supertiles 2x2
  (15x9 = 135), the last tile row 56 rows of the picture, tile state 130560
  bytes, tile allocation **106496** bytes for one draw (the hand reading;
  the 110592 of glscan-tile2 was wrong). The host build of the frame writes
  BCL 126, RCL 498 and indirect 187 bytes; each list has 16 KiB.
- **Cache steps** (section 5): before each job, every range it reads or
  writes, the whole target buffer included, is flushed and invalidated. After
  it, `v3d_caches_clean`. Before the read-back, the buffer is invalidated.
  Whether that GPU clean also makes the render visible to the HVS's fetch
  was left open by G4 (see the session record).

## How to run

Build (from the Zephyr workspace, `ZEPHYR_TOOLCHAIN_VARIANT=zephyr`):

```sh
west build -p always -b rpi_5 -d build/rpi5_gl_scanout yakogl/tools/probes/rpi_5/rpi5_gl_scanout -- -DYAKOGL_WERROR=ON
```

The G4 board session leases `target:rpi5` together with
`target:rpi5-display` (the NanoKVM on the Pi 5's HDMI output, 1920x1080
screenshots). `target:rpi5-console` is only for watching the console or
recovering the board, never for a verdict. Run the image through
`tools/board.sh pi5 run <zephyr.bin> <logdir>` (tryboot; the PM watchdog
brings the board back to Linux, at the latest 120 s after boot plus one
watchdog period: `CONFIG_YAKOGL_RPI5_WDOG_HOLD_S=120` covers 8 full-frame
read-backs and 8 swaps held 1 s each) with

```sh
BOARD_END_RE='^rpi5_gl_scanout: (PASS|FAIL)'
```

`board.sh`'s default pi5 end lines do not name this probe yet, so the
variable is required.

**The textured frame.** The default image draws `rpi5_triangle`'s triangle,
as in the G4 record. A session that wants a textured frame in the plane
builds the image with `-DRPI5_GL_SCANOUT_FRAME=textured` added after
`-DYAKOGL_WERROR=ON` (the default is `triangle`) and runs it the same way,
with the same `BOARD_END_RE` and `verdicts.sh`. Every frame then draws
`rpi5_tex`'s T1 quad (its `tex2d` program of our 7.1 compiler, the 64x64
RGBA8 pattern texture, `v3d_tex71.c`'s NEAREST/REPEAT records) over the
plane's middle, x 480..1439 and memory rows 270..809, each texel 15 columns
by 9 rows, texel row 0 at the bottom, the frame's clear around it. The
console adds `G2 content textured (...)`, and each frame's pixel lines
print the bytes read and wanted at six fixed points (four texels, two clear
corners). The probe compares every pixel itself; `verdicts.sh` also
recomputes the six points' bytes on its own and names any frame and point
that differ. The screenshot stays confirmation only. Then run `verdicts.sh` on the captured console. It
reads `console.txt` (every line starts with the `HH:MM:SS ` that `board.sh`
writes; `verdicts.sh` drops it), `console.raw` and a slice's plain
`console.txt` alike:

```sh
tools/probes/rpi_5/rpi5_gl_scanout/verdicts.sh <logdir>/console.txt
```

Screenshots from `target:rpi5-display` (one under Linux, one while a
rendered frame is held after the `u3 plane:` line, one after the return to
Linux) go with the record as confirmation only. The verdict is the registers
and the byte read-backs (`docs/notes/rpi5-display.md:155-164`). The rules of
`tools/probes/rpi_5/README.md` apply. A run that does not come back is
reported as needing a person. No board address, UART path or credential goes
into a file.

## Verdict

`verdicts.sh` judges the display half with `rpi5_scanout32/verdicts.sh`
itself. It runs on a copy of the log in which `fmt=XBGR8888` reads
`fmt=XRGB8888` and the end lines read `rpi5_scanout32:`, and its lines are
printed as `display: ...` with its `q4:` line. The GL half is judged in
`verdicts.sh`:

- the build line;
- M1/M2/G2 clean;
- the 1920x1080 sizes line;
- the plane line's `fmt=XBGR8888`;
- every frame n in buffer A (odd n) or B (even n), job `done`, 2073600 px
  read back with 0 wrong, 0 guard bytes changed, orientation `ok`;
- every swap made showing its own finished frame;
- for a textured build (the `G2 content textured` line), each frame's six
  fixed points read back within 1 per channel of the bytes `verdicts.sh`
  computes from the texel pattern and the frame's clear (its header has the
  rule); a missing point is incomplete.

PASS needs both halves and the probe's own PASS. A frame whose job did not
finish is a FAIL, even though the display half then calls the shortened swap
series incomplete. Exit 0 PASS, 1 incomplete, 2 usage, 3 FAIL.

Host checks:

- `sh tools/probes/rpi_5/rpi5_gl_scanout/verdicts_selftest.sh` (checks on
  synthetic logs: pass, CR line ends, a swap that did not land, a read-back
  mismatch, guard and edge rows, orientation, a missing restore, the plane
  format, a job timeout, a swap without its frame, a frame in the wrong
  buffer, the GPU and G2-skip failures, the probe's own FAIL, a truncated
  log, redaction, usage; and a textured build's log: its pass, a wrong
  byte the probe did not count, another frame's clear, an upside-down
  frame, a missing point);
- `sh tools/probes/rpi_5/rpi5_gl_scanout/layout_selftest.sh` (23 checks: the
  sizes above with the driver's `v3d_frame.c` and `v3d_frame71_tri.c` built
  for the host, the buffer layout, the VA window, and the triangle frame
  built into its lists with the Mesa shader record);
- the display half's checks stay `rpi5_scanout32`'s and
  `tools/v3d/check71.d/hvs6_dlist_swap.sh`.

## What a PASS proves, and what it does not

A PASS proves `rpi5_scanout32`'s list (placement after the END, 8 swaps
landed in vblank and picked up, restore byte-equal except word offset 4)
with our XBGR8888 plane. It also proves that each of the 8 buffers shown
held, in RAM, the frame the V3D rendered for it: every pixel within
tolerance 3, the guard rows untouched, GL's top in memory row 0's half. It
does not prove that the HVS fetched those bytes (no latch bit, no camera).
The screenshot is the confirmation for that. It also does not prove that
the byte order is right on screen: that the V3D's R lands in the HDMI red
channel can only be seen in the screenshot, or proven by a later scanout
read-back. G4 records both.

## Session record (G4, G5)

One run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1) through
`tools/board.sh pi5 run` with `BOARD_END_RE` as above, leased
`target:rpi5`, `target:rpi5-display` and `target:rpi5-console`. Its record is
the slice `tools/cts/log/2026-12-11-pi5-ref-78b1388f/`: `README.md` (what
ran, against which commit, image and command), `console.txt` (the probe's
console) and `verdicts.txt` (`verdicts.sh`'s output on it, exit 0, PASS).

What it settled, in the terms of this README:

- the verdict comes from the registers (`LPTRS`, `DL.LACT`, `FRCNT`, the list
  words before and after) and the byte read-backs of the two plane buffers:
  every frame rendered, read back with 0 wrong pixels, guard rows unchanged,
  orientation ok, plane format XBGR8888; every swap landed in vblank and was
  picked up; the firmware's list restored byte-equal except the declared
  hardware-written word; the board came back to Linux by the watchdog;
- the decisions of G2 (VA window, guard rows, Y, sizes) held on the board,
  and the edge rows below the picture were not written;
- the screenshots (`target:rpi5-display`) are confirmation only: by eye they
  agree with the XBGR8888 byte order and show that the HVS fetched our
  buffers. They are not in the slice (the login screen prints the board's
  addresses) and decide nothing;
- the note's open point on which GPU cache flush makes a render visible to the
  HVS stayed answered by the read-back plus the screenshot, not by a latch
  bit.

Not done (G5 and the textured frame): the probe has a textured draw
(`-DRPI5_GL_SCANOUT_FRAME=textured`, see "How to run") with its expected-byte
verdict in `verdicts.sh`, checked on the host only. No textured board slice
exists under `tools/cts/log/` on main, so it needs its own session (leases
`target:rpi5`, `target:rpi5-display` and the console). The scanout code the
probe takes from `rpi5_scanout32` by include is not yet a shared library.
See `docs/notes/rpi5-gl-scanout.md` section 10.
