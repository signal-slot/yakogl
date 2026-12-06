<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: the display design for the GL image (P11, U3)

The Pi 5 display design (P11, U3): which Pi 4 pieces carry over, what the
HVS 6.x and pixel valves make new, one implementation order for a Zephyr
image that draws GL on the board, and what only the board can still answer.

Status: design, 2026-11-20. Nothing here was run; the board evidence it uses
is the 2026-11-19 `rpi5_display` session already recorded in
`driver/docs/rpi5-display.md`. This note is item P11 of
`docs/notes/pre-study-rpi5.md` (section 8, table row at `:614`; U3 at `:572`).
It does not repeat the register-level reading of `driver/docs/rpi5-display.md`
(three routes, the Z0-Z4 checks, 574 lines) or the facts file
`driver/docs/rpi5-v3d71-facts.md` section 10 (`:354-416`). It turns them into
one implementation order for a Zephyr image that draws GL on the Pi 5, and
says what only the board can still answer.

Citation prefixes: `facts:` = `driver/docs/rpi5-v3d71-facts.md`; `dd:` =
`driver/docs/rpi5-display.md`; `pre:` = `docs/notes/pre-study-rpi5.md`; `rpi:`
= Linux `rpi-6.12.y` at the commit the facts file names (facts and line
numbers only, GPL: no code, no constant tables are copied); other paths are
this repository's. No board address, host name or UART path is in this file.

## 1. Which Pi 4 pieces carry over, and which differ

The Pi 4 has no HVS, pixel-valve or HDMI code in this repository at all: the
firmware owns the whole chain and the image only asks it for a framebuffer
through the property mailbox (`driver/zephyr/lib/board/rpi4/rpi_mbox.c:165-225,251-294`,
`dd:32-47`). Everything below the buffer is new on the Pi 5, unless the
firmware keeps doing it.

| Piece | Pi 4 (BCM2711) in the repo | BCM2712 | Verdict |
|---|---|---|---|
| Mailbox client | base `0xfe00b880`, bus alias `0xc0000000` | base `0x10_7c013880`, no alias, buffer must be below 4 GiB (`rpi_mbox.c:22-52`; node `rpi:bcm2712.dtsi` `mailbox`/`soc`, see `dd:32-47`) | Code carries over, **untried**: every request, even `GET_THROTTLED`, returned `-EIO` on the 2026-11-19 run (`dd:531-538`) |
| Framebuffer tags (`rpi_fb_alloc_virtual`, pan, vsync) | the Pi 4's one-request allocation (`rpi_mbox.c:251-294`, pan `:304`) | the same tags exist for Linux's firmware-fb driver, but whether a `kernel=` image is answered is open (`dd:181-258`, `dd:531-538`) | Carries over *if* the transport is fixed; not the first-frame path |
| 32 bpp buffer, window format by pixel order | `repo:driver/rust/src/board/rpi4.rs:28-91`, `board_rpi4.c:212-322` | The firmware's own plane is **RGB565**, 1920x1080, pitch 3840 (`dd:517-530`); `adopt.h` has no 32 bpp window for RGB565 (`driver/zephyr/lib/board/rpi5_scanout/adopt.h:21,34,94`) | **Differs.** The GL window needs a 32 bpp format, so either a 16 bpp conversion at present time or our own display list (section 2) |
| Console (`fbcon`, 8x16 font) | 32 bpp only (`driver/zephyr/lib/board/rpi4/fbcon.h:15`, `fbcon.c:67-80`) | needs a 16 bpp path while the firmware plane is RGB565 | Differs (small, host-testable) |
| Cache handling of the buffer | Normal non-cacheable mapping (`rpi_mbox.c:288`) | same mapping; the adopted plane was written and read back byte-equal through it (`dd:524-530`) | Carries over; `fb_flush.h` has the range maths if a cacheable mapping is ever chosen (`rpi5_scanout/fb_flush.h:41-63`) |
| HVS | none (firmware) | HVS 6.x, `brcm,bcm2712-hvs` at `0x10_7c580000` size `0x1a000`, display list in its own memory, interrupts 2/9/16 on `disp_intr` (`facts:354-383`, `rpi:bcm2712.dtsi:612-623`) | **New.** Two register layouts: C0 (version 0x53) and D0 (0x54); the board is D0, `VERSION` 0x2454 (`dd:94-99`, `dd:517-530`; decode `hvs6_dlist.h:243`, `hvs6_chan.h:42`) |
| Display-list format | none | 6.x word format; one unscaled plane is written by `hvs6_dlist_write.h:83`, decoded by `hvs6_dlist.h:332` | **Differs** from the Pi 4's list (not used by us there) |
| List memory | firmware's | Linux starts its allocator after `HVS_BOOTLOADER_DLIST_END` (32 words) so as never to overwrite the firmware's list (`facts:354-383`, `rpi:vc4_hvs.c:1570-1583`, `rpi:vc4_regs.h:1056`); first-fit placement is in `dlist_alloc.h:61-133` | New; needed only on the (ii)-style routes |
| Output-to-FIFO map | none | output 0 to FIFO 0, output 2 to FIFO 2, outputs 1, 3, 4 to FIFO 1 (`facts:354-383`, `rpi:vc4_hvs.c:916-932`; `hvs6_chan.h:277`) | **New.** On the board FIFO 0 runs 1920x1080 and FIFO 1 runs 640x480 with no list (`dd:517-530`) |
| Pixel valve | firmware's | `pixelvalve0` `0x10_7c410000`, `pixelvalve1` `0x10_7c411000`, SPI 101/110 (`facts:354-383`, `rpi:bcm2712.dtsi:292-302`); timing words from a CEA mode in `pv_timing.h:43-101` | **New**, and not yet understood: Linux's `PV_HORZB` says 1920, the firmware's says 960 (`dd:559-562`) |
| HDMI controller and PHY | firmware's | nine register regions per port, `vc6_hdmi_phy_init` (`facts:384-416`, `rpi:vc4_hdmi_phy.c:954-1198`); capture-and-replay plan in `hdmi_phy.h:3-30`, plan steps `:220-330` | **New.** The PHY constants are GPL tables and may not be copied; `route3.h` leaves `phy-init` as a named placeholder (`route3.h:78-83`) |
| Clocks | firmware | firmware clocks 4 (core), 16 (disp), 13 (hdmi/HSM), 14 (bvb); DVP gate and resets at `0x10_7c700000` (`dd:49-93`, `facts:354-383`); builders in `fw_clk.h` (no `SET_CLOCK_STATE` yet, `route3.h:78-97`) | New |
| IOMMU4 in front of the HVS | none | disabled (`MMMU_CTRL` 0) on the board, so a list address is an ARM physical address (`dd:517-530`); its registers are at `rpi:bcm2712-iommu.c:24-81` | New; recheck on every session |
| Hand-over from the firmware | n/a | the firmware leaves the scanout running and hands over no `simple-framebuffer` node (`dd:517-530,539-540`); Linux's own handling is `vc4_hvs.c:1570-1583`, `vc4_crtc.c:553-610`, `vc4_drv.c:306-312,397-400` (`facts:354-383`) | New: this is what route (i) uses |

## 2. The first frame: take over the firmware's mode, or do a full mode set

### Evidence

- The firmware leaves HDMI0 scanning out for a `kernel=` image: channel 0 mode
  2, 1920x1080, frame counter advancing 27 to 33 in 100 ms, one unity RGB565
  plane at the top of the first GiB, both pixel valves enabled, IOMMU4 off
  (`dd:517-530`).
- The CPU can write that plane: a pattern over 4147200 bytes read back
  byte-equal twice, the list unchanged afterwards (`dd:524-530`); verdicts
  `u3 scanout: running`, `u3 adopt-readback: PASS` (`dd:495-512`).
- The mailbox transport got no answer at all, so route B is unproven, not
  closed (`dd:531-538`).
- HDMI registers were never read, because the HSM clock query was
  unanswered (`dd:541-543`).
- The route the results pick is A (`dd:566-574`).

### Option (i): take over the firmware's mode

The image never programs the pixel valve, HDMI or PHY. In two stages:

1. **Frame 1, no list change.** Read the channel-0 list (`hvs6_dlist_first_plane`,
   `hvs6_dlist.h:332`), run `rpi5_adopt_check` (`adopt.h:115`), draw RGB565
   into the found plane through the non-cacheable mapping. A 16 bpp console
   and a pattern are enough to call it a frame. This is exactly what
   `rpi5_display` already does for its pattern (`tools/probes/rpi5_display/README.md:5-40`);
   what is missing is the text and a 16 bpp `fbcon`.
2. **A 32 bpp plane for GL, our own list after the bootloader's.** Build
   one unscaled XRGB8888 plane with `hvs6w_write_plane` (`hvs6_dlist_write.h:83`),
   place it at or above word 32 with `dlist_place`/`dlist_swap`
   (`dlist_alloc.h:88-133`; floor per `rpi:vc4_hvs.c:1570-1583`) and only
   where it overlaps neither the firmware's list span nor the words below it
   that the probe has not shown unused. The firmware's list does not start at
   word 0: it starts at channel 0's `DISPX_LPTRS.HEADE`, read at run time
   (HEADE = 672 (s32dumprun, read-only skeleton run); field mask
   `hvs6_chan.h:94`). The span is `[HEADE, END word)`; the byte-equal snapshot
   and restore cover exactly that span. The rule is enforced by
   `swap_placement_ok` (`tools/probes/rpi_5/rpi5_scanout32/src/swap_check.h:89-99`:
   no overlap, `word+len <= 4096`, unknown lengths refused) and judged again by
   `verdicts.sh` (`tools/probes/rpi_5/rpi5_scanout32/verdicts.sh:257-258`, the
   snapshot's mandatory `heade=` field at `:137`). Then point
   channel 0's `DISP_DL`/list pointer at it. This edits only the HVS, not the
   wire; the pixel valve and HDMI stay as the firmware left them. Double
   buffering is then a list swap at vertical blank (`dlist_swap`), not a
   mailbox pan.

Cost: S for stage 1 (code exists), M for stage 2 (the list write and swap
exist as pure headers; the MMIO side and a stop-the-firmware question do not).
Risk: the firmware's HVS state, the plane order and whether the firmware
redraws into its buffer afterwards; all three are answered by reading
(`dd:517-530`) and only the third is not yet seen beyond one 100 ms window.

### Option (ii): full mode set

The image resets and programs HVS channel, pixel valve and HDMI0 itself, as
`route3.h` plans (`route3.h:3-100`). It needs, in this order: firmware clock
state (`fw_clk.h` cannot yet switch clocks on), the HVS global init, the DVP
reset pulse, the PHY init, pixel valve timing, HDMI controller phases
(`route3.h:78-97`). The PHY init has no licensable source here: the constants
are the GPL tables of `rpi:vc4_hdmi_phy.c:954-1198` and the project's only
lawful route is to capture the board's own working values (`hdmi_phy.h:3-30`,
`dd:466-468`). Whether the facts file's sequence is *sufficient* on a board the
firmware has not set up is open (`facts:384-416`).

Cost: L. Needs a Linux register dump per mode, a mode table, and a place to
put a stable result (U3's "route C is its own plan", `dd:387-411`).

### Decision

**Option (i), in two stages, first.** Arguments:

1. The 2026-11-19 session proved its premises: a running scanout, a writable
   plane, no IOMMU translation, a D0 HVS (`dd:517-530`). Option (ii) rests on
   the opposite premise, that nothing is running, which the board refuted.
2. Option (ii)'s hard parts are exactly the ones the repo cannot yet do
   lawfully: PHY constants (`route3.h:78-83`) and clock enable
   (`route3.h:88-91`). Option (i) needs neither.
3. The sink mode comes from the firmware (the board's sink is pinned by
   `cmdline.txt`, which Zephyr does not read, `dd:442-451`), so taking over
   also gets a mode the display is known to accept.
4. GL needs 32 bpp, which stage 2 provides without a mode change.
5. Option (ii) stays the fallback for a boot where the firmware leaves
   nothing running (e.g. no sink attached, HDMI1 only); it is scheduled only
   if a session shows that case matters.

Not decided here: whether to keep `fbcon` at 16 bpp forever or only until
stage 2; it is a board-layer choice.

## 3. The probe plan for a later board session

Rules of every Pi 5 session apply (`tools/probes/rpi_5/README.md:24-34`): the
PM watchdog is armed in the first init hook, one run goes through
`tools/board.sh pi5 run` and `tryboot`, the PM watchdog brings the board back
to Linux, a run that does not return is reported as needing a person.

`rpi5_display` (U3 probe; lives at `tools/probes/rpi5_display` until #321 releases
`tools/probes/rpi_5/`, `tools/probes/rpi5_display/README.md:5-6`) already
ran. The three probes below are proposals, named as they would sit under
`tools/probes/rpi_5/`; each is a small extension of it, reusing its
`verdicts.sh` pattern (every step prints a line even on the failing path,
`tools/probes/rpi5_display/README.md:36-43`).

| Probe | What it does | What it prints | PASS |
|---|---|---|---|
| `rpi5_mbox` (first, cheapest) | Only the mailbox: `GET_THROTTLED`, `GET_FIRMWARE_REVISION`, then the five clock-rate queries, with raw status and response codes | `rpi5_mbox: tag <id> status <hex> answered <hex> value <hex>` per request | `GET_THROTTLED` is answered. Explains the `-EIO` of `dd:531-538` before anyone judges route B |
| `rpi5_scanout16` (frame 1) | Z0/Z1 snapshot as in `rpi5_display`, adopt the plane, 16 bpp `fbcon` text on the top rows and a pattern below, hold, read back twice, stop feeding | `u3 plane: …`, `u3 adopt-readback: PASS`, `rpi5_scanout16: text rows <n> changed`, frame counter before and after | the plane is adopted, the pattern and text read back byte-equal twice, `STATUS.FRCNT` advances, `PV_CONTROL.EN` and `VIDEN` set (`dd:412-434`) |
| `rpi5_scanout32` (stage 2) | builds the XRGB8888 plane, takes the firmware's list start from `LPTRS.HEADE` and places it at or above word 32 clear of the firmware span (`swap_check.h:89`, `verdicts.sh:257`), swaps channel 0's pointer at vblank, alternates two buffers, then restores the firmware's list | `u3 snapshot: … heade=<n> words=<n> …`, `u3 dlist: placed word <n> len <n>`, `u3 plane: addr=… fmt=XRGB8888`, `FRCNT` per swap, `u3 restore: PASS` | the list names our buffer, `FRCNT` advances through each swap, the firmware's list is restored byte-equal at the end, the watchdog returns the board |
| `rpi5_gl_scanout` (after the GL probes) | renders with the 7.1 job (the `rpi5_triangle` path) into a render target, converts or copies it into the plane, reads it back | `rpi5_gl_scanout: 4096 px, 0 wrong` and the plane readback line | the plane holds the rendered image byte-equal |

Observation. Since 2026-11 the farm has `target:rpi5-display`, a NanoKVM on
the Pi 5's HDMI output (screenshots at 1920x1080; lease it with `target:rpi5`
when a session must see the picture). What it lets a session check, and what
it does not:

- It can show that **something scans out**: the firmware's picture before the
  Zephyr run, a changed picture after hand-over (stage 2's pattern, text rows
  or the GL triangle), and that the picture returns after the restore. It
  also shows a black screen or a sink that lost sync, which no register read
  says (`dd:430-434`).
- It cannot prove byte equality (a screenshot is scaled, compressed and taken
  at one instant) nor a torn or one-frame-late swap (Q4's limit). So it is a
  confirmation, never the proof; registers and byte read-backs stay the
  verdict (`dd:412-434`), and the capture is attached to the record.
- Procedure: take a screenshot while Linux runs (reference), lease the
  capture beside `target:rpi5` for the tryboot run, take one while the image
  holds its pattern (after the `u3 plane:` line, before the watchdog), and
  one after the return to Linux. No address of the KVM goes in a file. The
  serial console (`target:rpi5-console`) is for observing or recovering only.
- A sink on HDMI0 is what Q6's with-sink half needs; the capture device is the
  sink, so a no-sink boot cannot be run through it.

The Linux side, under ssh before the Zephyr run, supplies the references
(`dd:363-376`).

## 4. Open questions only the board can answer

1. **Why does the mailbox not answer?** Answered 2026-11-20 by `rpi5_mbox`
   (one tryboot run, image from `0e7742f0`): the missing cache maintenance of
   `rpi5_display`'s image. Every request, including `GET_THROTTLED`, returned
   `-EIO` with response code 0 (`dd:531-538`) because that image had no
   `CONFIG_CACHE_MANAGEMENT`, so `rpi_mbox.c`'s clean before the doorbell and
   invalidate after the reply did nothing with the data cache on. In the probe
   the same registers and buffer without the cache calls again got 0 of 7
   answered (status 0, and the buffer read after an invalidate was still
   zeros: the firmware never saw the request), while the clean-and-invalidate
   way and the board layer's `rpi_mbox_request_timed()` answered 7 of 7 with
   status 0x80000000 (firmware revision 0x684bf1ce, core and V3D clocks
   500000000 Hz, disp, HDMI HSM and bvb clocks 0 Hz). The base, channel and a
   `kernel=` image are not the cause. Any image that sends a mailbox request
   builds with `CONFIG_CACHE_MANAGEMENT=y`; record in
   `tools/probes/rpi_5/rpi5_mbox/README.md`.
2. **Does the firmware redraw into its plane after hand-over, and does it
   keep the list?** The plane half and the list half are answered.
   `rpi5_scanout16` ran once on 2026-11-21 (tryboot, image from `2b88a9f6`,
   record in `tools/probes/rpi_5/rpi5_scanout16/README.md`). The verdict was
   `verdicts: PASS (plane adopted, both read-backs match, frcnt 48 -> 51
   advanced, EN and VIDEN set)` and the Q2 line was `q2: yes, list changed (1
   list words changed in 240012 ms)`.
   *Plane: no redraw.* The probe wrote the 1920x1080 RGB565 plane at
   0x3f800000. It hashed the same in all 24 samples of a 240 s hold, and
   readback 2 was byte-equal over all 4147200 bytes. LPTRS (0x2a0) and both
   valves' words did not change.
   *List: answered (2026-11-22).* `rpi5_scanout16` ran again (tryboot, image
   built from `ed71b85b`, 238370 ms hold; README section "Q2's list word
   (2026-11-22)"). Exactly one list word changed: **word 676**, which is
   entry offset 4 of the plane entry at word 672 (`HEADE`), the entry's context
   word (`ctx-off 4`, 32 words in the entry). It was `0x8000005d` in the
   adopted snapshot; the samples during the hold read other values (for
   example `0x80000103`, `0x8000002a`, `0x800003b2`) and the last one `0x800000d2`
   (`u3 q2: word 676 entry-off 4 was 0x8000005d now 0x800000d2 per-frame no`;
   `q2: ... hvs-writeback`). The other 63 words, including the pointer word
   (`0x3f800000`, entry word 6), did not change. Two bursts of 16
   consecutive frames (FRCNT 44-59 at the start, 10-25 at the end) read
   `w676=0x80008000` in every frame, so it is not rewritten each frame:
   the value differs between the hold's samples, not within a burst. It is
   a hardware-written status word, not the firmware editing its list.
   *For U3's restore:* the byte-equal restore of the firmware's list
   (`rpi5_scanout32`) must skip, or expect to differ at, entry offset 4
   (absolute word 676 in the firmware's list); every other word must be equal.
3. **Which pixel valve feeds HDMI0, and does the firmware run it at two
   pixels per clock?** Linux reads 1920 active pixels, the firmware's valve
   960 (`dd:559-562`). Matters only for option (ii) and for any plane resize.
   Answered 2026-11-22 by `rpi5_dispregs` (read-only, tryboot, image built
   from `a9ca11e1`; record in `tools/probes/rpi_5/rpi5_dispregs/README.md`,
   "On the board"). Both valves run: pv0 `clk_select 0 pixel_rep 0`, active
   960x1080, HVS channel 0 FWIDTH 1919 and 1079 lines; pv1 active 320x480,
   channel 1 FWIDTH 639 and 479 lines. The repo's mapping is pv0 to HDMI0
   and pv1 to HDMI1, and with Q6's HDMI0 the firmware's picture comes from
   pv0 and channel 0. The valve's active width (960) is half the channel's
   1920 pixels, which is consistent with two pixels per clock, but the
   probe's verdict is `two pixels per clock: unknown`: no register read
   names it. Not needed for stage 1 or 2, which program neither valve.
4. **Can channel 0's list pointer be changed under a running scanout without
   a visible glitch, and is the vblank the safe point?** Not read anywhere
   (`facts:354-383` shows Linux's enable path, not a hot swap). Stage 2's gate. The probe prints `heade=` in its snapshot line.
   *Board runs on stage 2: the first two runs did not answer Q4 (history
   here); the third run did ("Board answer" after the bullets below).*
   `rpi5_scanout32` ran on the Pi 5 three times (records in `tools/probes/rpi_5/rpi5_scanout32/README.md`,
   "On the board"). The first run (2026-11-25, image of `458834ea`) refused
   to place its list and wrote nothing, because the 256-word walk found no
   END. The second run (2026-11-26, image built from `77ddb606`, default
   `4:skip`) **failed: the placement worked, swap 1 landed in vblank, then
   the image took a CPU exception.** `board.sh pi5` reported
   `rc=4 verdict=no_end_line`; the board came back to Linux by itself through
   the watchdog and tryboot (`back=1`).
   *Where the lists are* (the `rpi5_dlmap` read-only map, 2026-11-25, image
   of `22c5fc5f`; its README): the firmware's list is words 672..928, eight
   entries of NEXT 32 (only entry 0 at word 672 has VALID set; entries 1..7
   are `0x20000000`, VALID clear) and its END at **word 928**
   (`0x80000000`); unused list memory holds a `0xb0b0b0b0` fill, not zeros
   (so zeros are no proof of free room), and word 0 is a bare END that
   channel 1 uses while enabled. The first run's walk stopped at word 896,
   one entry short of that END. With the whole-memory walk the probe found
   it: `S3 list read from word 672: 4096 words; END at word 928 (list index 256)`,
   `u3 walk: heade=672 end=928 words=257 entries=8 invalid=7 mem=4096 len=20 place=929`.
   **Our list went to word 929**, right after the END (slot A 929, slot B 939,
   20 words each; the 20 saved words 929..948 were all `0xb0b0b0b0`):
   `u3 dlist: placed word 929 len 20 (slot A 929, slot B 939)`.
   *Swap 1* wrote `LPTRS` just after a vblank found by reads and the HVS
   picked it up: `dlswap lact-pickup ok polls=0 frcnt=14..15 want=929 lact=929`,
   `u3 vblank 1: landed=yes why=landed frcnt 14 -> 15 steps=1 invblank=yes tight=ok pickup_reads=127834 pickup_us=16666.629 ...`,
   `u3 named: yes LPTRS 0x000003a1 after swap 1, our list at word 929 ... DL.LACT pickup ok (want 929 lact 929)`.
   The library's restore of the firmware's list inside swap 1 also read
   right (`dlswap restore-lact ok ... want=672 lact=672`, `dlswap restore-words ok fw 672..928 byte-equal except hw words off 4 (1 differed)`;
   the one differing word 676 is the declared `4:skip` word). Then, at about
   1.6 s of Zephyr time, between swap 1 and swap 2: `ELR_ELn: 0x0000000000000020`,
   `EC: 0x20 (Instruction Abort ...)`, `FAR_ELn: 0x0000000000000020`,
   `lr: 0x000000000020bd18`, `ZEPHYR FATAL ERROR 0: CPU exception on CPU 0`,
   `Halting system`: an instruction fetch from address 0x20, a jump through a
   null pointer. The image printed no `u3 swap 2`, no `u3 restore` and no end
   line. The verdict lines are `q4: unanswered (incomplete log)` and
   `verdicts: incomplete (the run did not print all expected verdict lines)`.
   *What this shows, and what not:* one pointer swap at vblank was picked up
   by the HVS (`LACT` reached the new head, FRCNT advanced by one). It does
   **not** answer Q4: the two-buffer alternation over 8 swaps, FRCNT through
   each, and `u3 restore: PASS` were not reached, so there is no `q4: yes`,
   and nobody looked at the picture. The fault is a code defect in the probe
   or the library (a null callback or function pointer after swap 1), not
   shown to be a display effect; the fix is a code change, then another board
   run.
   *How stage 2 measures it* (the merged method, reads and one LPTRS write;
   the second run reached swap 1 only):
   - *Frame edge, by reads only.* `hvs6v_wait_frame`
     (`driver/zephyr/lib/board/rpi5_scanout/hvs6_vblank.h:124-166`) reads
     channel 0's STATUS (`DISP0_STATUS`, `:54`) and polls until FRCNT (bits
     21:16, six bits, `:56-57`) differs from the first read; that step is the
     edge, with the poll interval's resolution. `struct hvs6v_io` has no
     `write32` (`:59-65`), and `PV_INTSTAT` is not used because
     `pv_wait_vblank` clears it, a write (`hvs6_vblank.h:17-19`). YLINE is
     not used either (`:31-35`). `hvs6_dlist_swap.h` reaches it through
     `hvs6s_find_step` (`:1255`, calling `hvs6v_wait_frame` at `:1266`).
   - *When LPTRS is written, and the pickup.* `hvs6s_swap` finds the edge
     first (`hvs6s_wait_vblank_reads`, `hvs6_dlist_swap.h:1283`), samples,
     then writes `LPTRS.HEADE` once (`:1356`). A tight loop with no
     `io->wait` (`hvs6s_tight_loop`, `:1335`; the call at `:1466`) reads DL
     then STATUS per iteration until `DISP0_DL.LACT` (bits 11:0,
     `:263`) equals the new head, at most `tight_reads` iterations. This
     times the pickup: the iteration of the first FRCNT step, and the
     clock from write to pickup when one is given. Linux's own check is the
     same read of LACT (`facts:497-503`); the facts say nothing of a latch bit
     and do not assume a vblank-only latch (`facts:530-532`).
   - *Which lines count a swap as landed.* The probe prints per swap
     `u3 vblank <k>: landed=yes|no why=<reason> frcnt <w> -> <p> steps=<n>
     invblank=yes|no tight=ok|miss ...` (`rpi5_scanout32/src/main.c:99`,
     printed at `:441`) next to the library's `dlswap lact-pickup ok|FAIL`,
     `dlswap vblank` and `dlswap lact-timing` lines
     (`hvs6_dlist_swap.h:159-203`). `verdicts.sh` (header `:61-109`) counts
     swap k as landed when its line says `landed=yes`, `invblank=yes`,
     `tight=ok` and FRCNT stepped at most once from w to p, and its
     `lact-pickup` line is ok. `q4: yes` needs every swap landed and
     every pickup ok (`verdicts.sh:600-602`); a missing or non-ok line,
     a missed frame, `tight=miss` or a write outside the vblank gives
     `q4: no` naming the first. YLINE, `boundary=` and the times are printed
     and decide nothing.
   - *Restore.* `hvs6s_restore` (`hvs6_dlist_swap.h:1568`) finds a frame edge
     by reads again, then writes the firmware's `LPTRS` and runs the same
     tight loop until `DL.LACT` is back on the firmware's `HEADE`
     (`dlswap restore-lact ok|FAIL`, `dlswap restore-vblank ...`, `:161`,
     `:224`). A vblank not found still writes and fails nothing by itself
     (`:1468-1470`). The compare is byte-equal over the firmware's span except
     the declared hardware word: the probe builds with
     `RPI5_SCANOUT32_HW_WORDS=4:skip` (`CMakeLists.txt:34`), which is Q2's
     entry offset 4, and the lines carry `hwskip=4:skip`.
   - *What this cannot prove.* Registers show that LPTRS was written right
     after an FRCNT step, that `DL.LACT` reached the new head, and that FRCNT
     went on advancing. They do not show a glitch on the screen (a torn or
     one-frame-late picture): the edge is seen only to the poll interval,
     the facts leave open whether a mid-frame write is latched at the next
     line or frame (`facts:510-517`), and a camera or capture frame would be
     a confirmation, never the proof. `landed=yes` is "no register shows a
     problem", not "no glitch".
   - *Board answer (2026-11-27, third run).* **Q4: yes, as far as registers
     can say.** `rpi5_scanout32` (image built from `c0b4f33b`, the
     integration tip with s32-nullfix's 16 KiB main stack, default
     `4:skip`; record in `tools/probes/rpi_5/rpi5_scanout32/README.md`, "2026-11-27")
     swapped channel 0's list pointer 8 times under the running scanout,
     alternating buffer A (list at word 929) and B (word 939). Every one of
     the 8 `u3 vblank <k>` lines says `landed=yes why=landed` with
     `steps=1 invblank=yes tight=ok`, every `dlswap lact-pickup` is ok
     (`polls=0`, `DL.LACT` equal to the new head), and FRCNT advanced by one
     across each write (14 -> 15 ... 52 -> 53). `verdicts.sh` gave `q4: yes`
     and the probe `u3 restore: PASS byte-equal except hw words off 4 (1
     differed: 1 skip, 0 expect)`; `DL.LACT` came back to 672, and
     `board.sh pi5` gave `rc=0 verdict=done` with the watchdog returning the
     board to Linux by tryboot. This is a register answer: nobody looked at
     the picture, and the limits in the previous bullet stand.
     The Q2 list half agrees: the hardware wrote back only plane-entry
     offset 4, word 676 in the firmware's list (`0x80000188` -> `0x8000037c`,
     skipped) and, in our own list, word 933 or 943 (`0xc0c0c0c0` ->
     `0x800003c2`), so `4:skip` is enough for both. The main stack used 4276
     of 16384 bytes (`unused 12108`), more than the old 4 KiB, which fits the
     overflow diagnosis of the second run's fault.
5. **Do the disp (16) and HSM (13) clocks matter to HVS register reads?** The
   HSM rate was never answered, so HDMI registers were skipped
   (`dd:541-543`); the HVS ones were read with the disp clock unknown
   (`dd:456-458`). Partly answered 2026-11-22 by `rpi5_dispregs` (image
   built from `a9ca11e1`, same README): `q5: hsm on measured 648006592, bvb
   off measured 324003296, disp off measured 648009856`. Per tag: core (4)
   state on, rate 500000000, measured 910010752; hsm (13) state on, rate 0,
   measured 648006592; bvb (14) state off, rate 0, measured 324003296; disp
   (16) state off, rate 0, measured 648009856 (max 910000000, 648000000,
   324000000, 648000000). GET_CLOCK_RATE answers 0 for hsm, bvb and disp
   while the measured rates sit at the max, so the rate tag does not tell
   the HDMI path's clocks; the HSM is on and measured, which is why the
   HDMI registers could be read (`hdmi read`). The probe's HVS and pixel
   valve reads came back live with disp reporting off, so the state tag is
   not a gate for them. Whether a full mode set must enable disp or bvb
   itself stays an option (ii) question.
6. **HDMI0 or HDMI1, and a board without a sink.** The firmware drove HDMI0
   with hotplug seen on one port only (`dd:517-530`); with no sink or the other
   port the picture of the firmware may not exist, and option (ii) becomes
   necessary. On 2026-11-21 the boot loader again saw hotplug on HDMI0 and
   none on HDMI1, and logged `FB0 ... 1920x1080 stride 3840 base 0x3f800000`.
   That is the plane `rpi5_scanout16` adopted. The case with no sink, or a sink
   on the other port, is still open. The registers answered the with-sink
   half on 2026-11-22 (`rpi5_dispregs`, image built from `a9ca11e1`, same
   README): `q6: displays: 1, settings: answered, hdmi: hdmi0 hotplug 1
   hd_vid_ctl enable 1, hdmi1 hotplug 0 hd_vid_ctl enable 1; the firmware
   drives HDMI0`. GET_DISPLAY_SETTINGS answered 1920x1080 at 16 bpp, pitch
   3840, so the firmware leaves a picture without any mode set by Zephyr,
   and the Decision stands. HDMI1 reads HD_VID_CTL enabled (0x98010000
   against HDMI0's 0x80010000) with no hotplug, so that bit alone does not
   say which port has a sink; hotplug does. A boot with no sink or with the
   sink on HDMI1 was not run; the Decision's fallback (point 5) stays
   unscheduled.
7. **Is a 32 MiB 3840x2160 buffer ever wanted?** The board layer must take the
   granted size from the answer and refuse by name a window that does not fit
   the image's `sram0` (`dd:442-451`).
8. **Pan and vsync cost on the Pi 5**, if the mailbox is ever fixed
   (`dd:462-465`).
9. **Is the sequence of `facts:384-416` enough for the PHY** on a board where
   the firmware did not set it up, and may a captured value be reused for a
   second mode (`dd:466-468`)?
10. **P12/P13 interaction.** Whether the CTS stages need the screen at all:
    a headless `gl_test` does not, so P11 is not on the critical path of
    `board71` (`pre:614`: "may be a separate item after the CTS").

## 5. P11's items, in order

One order answers U3 (`pre:572`) and ends with a GL frame on the screen. The
detail of the last four is in `docs/notes/rpi5-gl-scanout.md:447-486`
(items G1-G5); the first rows are what the board already answered above.

1. **Hand-over and plane adopt** (done): `rpi5_display`, `rpi5_mbox`,
   `rpi5_scanout16`, `rpi5_dispregs` (Q1, Q2 plane half, Q5, Q6 with-sink).
   Decision: take over the firmware's mode (section 2, option (i)).
2. **Own list and vblank swap, 32 bpp** (done): `rpi5_scanout32`, Q2 list
   half and Q4 `yes` (2026-11-27). Registers say it; a `target:rpi5-display`
   screenshot is a confirmation to add on the next session, not a new probe.
3. **G1, XBGR8888 plane format** (host, merged as g1-xbgr). Needs nothing.
4. **G2, probe skeleton `rpi5_gl_scanout`**: two buffers, `gpu_map`, one 7.1
   render into buffer A, read-back lines, no swap. Needs P9 (the 7.1 table
   drawing on the board, plan #384's `board71`).
5. **G3, frame loop**: render into the plane's buffer, swap at vblank, restore.
   Needs G1 and G2.
6. **G4, board session** on `target:rpi5` with `target:rpi5-console` (observe
   only) and, new, `target:rpi5-display` for the three screenshots of
   section 3. Verdict: byte-equal read-back, `FRCNT` through each swap,
   `u3 restore: PASS`; the screenshot is attached.
7. **G5, records**: probe README, the U3 row of `pre:575`, and the run's
   slice under `tools/cts/log/` in a commit of its own.
8. **Only if a session shows the need**: option (ii), a full mode set for a
   boot with no sink or HDMI1 (Q6, Q9), and the 3840x2160 buffer of Q7.

U3 is answered when item 6 passes: the Zephyr image shows its own GL frame
through the firmware's HDMI0 chain and returns the board to Linux. P11 is
not on `board71`'s path (open question 10).
