<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: a flip that never scans the buffer being drawn

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `3adf39e3`, `e9f562d8`, `2483a146`, `2483a1469ae6074b66505a2be4e2a22385b54e3c`, `cd738b1a`, `1d54a4eb`, `1eb9783d`, `bc43ea09`, `6c5b8a70`, `e80f9aea`, `464d5908`, `b4088f60`, `67d472f5`, `22c527cb0556f3a1ac4445aaa52cc532760928d5`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

2026-10-18. Plan #150 item `am62p-flip-latch-design`, read at main
`3adf39e3`. The then hand-over ("New: the AM62P DSS flip does not
wait"; board run now #1211) asks for a choice between a fourth buffer and a `present` that
reports the latched buffer. Option C is implemented (item
`am62p-flip-latch-impl`); "Implemented" below says where the code differs
from the steps. No board run yet.

## The finding in one paragraph

The AM62P `present` does not wait and does not say what the panel scans.
The library rotates its buffers blindly (`(cur + 1) % 3`, `src/gl/egl.rs`
`swap_window_buffers`) and assumes the buffer it draws into next was given
up by the display two presents ago. On the DSS that holds only when the
display latched the flips within two swaps. **A fourth buffer in the same
blind ring does not fix this**: a ring of N buffers is safe up to N-1 swaps
per vsync, and the light glmark2 scenes run at hundreds of swaps per second
against about 59 vsyncs per second (5 to 10 or more swaps per vsync, no
bound). The fix is to let the library know which buffers the display may
still scan, and to pick the next buffer from the others. That needs four
buffers (not three) to stay non-blocking. **Recommended: option C.**

## How the DSS latches a new address

Code read: `driver/rust/src/soc/am62p/dss.rs`,
`driver/rust/src/ip/ti_dss7.rs`, `driver/rust/src/soc/am62p/regs.rs`,
`driver/rust/src/model_am62p.rs`,
`driver/drivers/display/display_am62p_dss_rust.c`.

- The flip is `board_show` (`driver/zephyr/lib/board/am62p/board_am62p.c`)
  -> `pvr_sample_flip_window` (`driver/zephyr/lib/board/common/sample_glue.c`)
  -> `am62p_dss_set_app_buffer` -> `soc::am62p::dss::set_app_buffer`. The
  first flip also enables the plane and the port (`s_shown`).
- `set_app_buffer` writes the VID pipeline registers (`DSS_VID_BA_0`,
  `DSS_VID_BA_EXT_0`, sizes, `ATTRIBUTES`) through `plane_configure`. They
  are shadowed (TRM 12.9.1.4.1.13). Then `commit` sets `GOBIT` in
  `DSS_VP_CONTROL` and returns. It **never waits**.
- The hardware copies the shadow to the active registers at the next frame
  end of the running port and clears `GOBIT`. Until then the panel scans the
  old address. After it, the new one.
- Two writers share one `GOBIT` (the application plane and the safety
  layer). If `GOBIT` is still set, `commit` returns `Go::RodeAlong`: the new
  values are written over the pending ones and latch together (`go_waits`
  counts it). So **flips between two vsyncs overwrite each other: only the
  last one is ever scanned.** The earlier ones are dropped. This is a
  mailbox, which is what makes option C possible.
- `write_and_go` rewrites the commit once if a vsync went by while it was
  being written (the latch may have taken a mix).
- The interrupt (`dss_isr` -> `latch_settled`) sets
  `app_seq_shown = app_seq_pending` when it finds `GOBIT` clear. The seq
  comes from `am62p_dss_plane_cfg.seq`; `plane_init` in `sample_glue.c`
  never sets it (always 0), and nothing in the board layer reads
  `am62p_dss_app_seq_shown`. The driver keeps no "scanned address".
- Panel: 1024x600 at about 58.8 Hz
  (`driver/rust/src/soc/am62p/dss/tests.rs` `board_cfg`: pixel clock
  51.2 MHz, 1349 x 645 total). One XRGB8888 buffer of the panel size is
  2400 KiB. glmark2 windows are 800x600 by default (1875 KiB) and up to
  1920x1080 (8100 KiB, `CONFIG_YAKOGL_BOARD_WINDOW_MAX_KB`).
- There is no `wait_vblank` on the AM62P OSAL (the weak
  `yakogl_zephyr_wait_vblank` in `src/osal/zephyr.c`), so `eglSwapInterval`
  is accepted and ignored and `present` returns 0. The driver has
  `am62p_dss_wait_vsync`, not wired to EGL.

## Why the panel can scan the buffer being drawn

At swap k (`egl.rs`): frame k's buffer is on the GPU; the swap presents the
buffer of frame k-1; it binds `bufs[(cur + 1) % 3]` for frame k+1. That is
the buffer of frame k-2. It is safe only if the display has left it, which
needs the flip of k-1 (made during this swap) to be latched. On the DSS the
flip is latched at the next vsync. Swaps run at CPU/GPU speed, so with more
than two swaps per vsync the flips of k-2 and k-1 are both still shadow
only, the panel still scans an older buffer, and the ring comes round to it
at the third swap. The read-back pixels are right (the GPU draws what it
was told); only the panel can show a half-drawn frame. The i.MX8MP does not
have this: its `present` waits for the LCDIF latch, so the display has
always given up k-2.

## The options

"Light scenes" are the glmark2 scenes at hundreds of fps.

### A. A fourth buffer in the same blind ring

- Memory: +1 buffer (1875 KiB at 800x600, 2400 KiB at the panel size, 8100
  KiB at 1920x1080) from the render carve-out.
- Safe up to 3 swaps per vsync. A light scene makes 5 to 10 or more. **Does
  not remove the defect**, only moves it to higher rates. Rejected.

### B. `present` waits for the latch (the i.MX8MP way), three buffers

- `board_show` blocks until the flip is latched (`app_seq_shown` reaches the
  flip's seq, or `am62p_dss_wait_vsync`) and returns 1, so that swap
  interval 1 does not wait twice.
- Memory: none. Correct at any rate.
- ms/frame: every swap takes up to one vsync period, so **no scene is
  faster than about 17 ms/frame** (59 fps). The light scenes are 2 to 5 ms
  today. The per-scene ms/frame table would read the refresh period for
  them and the 462 score would collapse towards 59 per scene lighter than a
  vsync: the benchmark becomes a vsync meter. Rejected for the benchmark.
  (It is what swap interval 1 means on a real display; see "Left".)

### C. Four buffers and a query of what the display may still scan (recommended)

The display tells the library which of its buffers it may still scan. The
library draws only into others. The flip stays non-blocking and uses the DSS
mailbox: a flip that replaces an unlatched one drops that frame, and the
dropped buffer is free at once.

Roles at the moment the buffer for frame k+1 is chosen (inside swap k):
`D`, frame k, on the GPU; `P`, frame k-1, just presented (shadow only or
latched); `S`, the buffer the panel scans, when it is not `P`. The buffer
for frame k+1, `R`, must be none of them: **four different buffers**. When
swap k+1 then presents `D`, an unlatched `P` is overwritten in the mailbox
and is free again for frame k+2, and a latched `P` has made `S` free, so
one buffer is free at every swap and nothing waits. Three buffers are enough
only if the display waits (option B); four is the minimum for a
non-blocking mailbox.

- Memory: +1 buffer, on the AM62P only. Boards without the query keep three.
- ms/frame: no wait is added in any path. The swap is today's swap (no end
  wait, no vsync wait), so the light scenes keep their frame time. Expected
  score: the 462 of `e9f562d8`, within noise (the host cannot show it; the
  board cell check does).
- Timeline (`docs/notes/egl-swap-timeline.md`, timeline 3): unchanged. The
  swap still submits k, waits for k-1, shows k-1, returns. Only the choice
  of the next buffer changes.
- The panel shows at most one new frame per vsync, always a complete one
  (the newest finished before the latch). Dropped frames are not seen;
  glmark2 measures drawing, so its numbers do not change.
- Correctness needs the report to be **exact or too large, never too
  small** ("The race the report must close").

### D. `present` returns the latched buffer in its return value

The same information as C packed into the `int` that `present` returns
(0, 1 or an errno). It cannot name a set of buffers, and ties the answer to
the call while the panel latches a moment later. A separate query is exact
at the moment the library needs it. D is C with a worse interface. Rejected.

## The race the report must close

`latch_settled` (the ISR) treats "`GOBIT` clear at a vsync" as "the pending
commit was latched". That is true only if `GOBIT` was set and then
consumed. `commit` is entered with `GOBIT` clear (the previous one was
consumed). A vsync that arrives after the commit has marked itself pending
(`app_commit_pending`, set in the closure of `set_app_buffer`) and before
`commit` sets `GOBIT` sees "clear" and settles: the new address is reported
as shown while the panel scans the old one. `app_seq_shown` has this hole
today (harmless: nothing reads it). A report that is too large is safe; one
that is too small is not (the scanned buffer would look free).

The driver therefore keeps, in `DssData` next to `app_seq_pending`:

- `app_addr_pending`: the address written by the commit in progress or
  waiting for a latch;
- `app_addr_shown`: the address of the last commit the ISR knows was
  latched;
- `app_addr_unsure`: non-zero while a vsync fell between "marked pending"
  and "`GOBIT` set": that commit's address may or may not have latched.
  The retry in `write_and_go` (it loops when `vsyncs` changed) arms `GOBIT`
  again, and the next settled vsync clears it;
- `go_armed`: set by `commit` **after** the `GOBIT` write returned `Armed`
  or `RodeAlong`; the ISR reads and clears it when it settles. An ISR that
  runs between the `GOBIT` write and the `go_armed` store finds both clear:
  that is "unsure", never "settled".

The query takes the addresses of the surface's buffers and returns a mask
of those that are busy: equal to `app_addr_shown`, `app_addr_unsure` or
`app_addr_pending`. A buffer is free when it is none of these.

## Recommended: option C, steps

1. **DSS driver** (`driver/rust/src/soc/am62p/dss.rs`):
   - `DssData`: add `app_addr_pending`, `app_addr_shown`, `app_addr_unsure`
     (atomics, as `app_addr` is) and `go_armed`. Update the layout pins in
     `driver/rust/src/ffi/am62p.rs` (`offset_of!` asserts) and regenerate
     `driver/rust/include/yakogl_drivers.h` in the same commit (the gate
     compares the bytes; row "yakogl_drivers.h layout pins" of
     `tools/check.sh`).
   - `set_app_buffer`: store `app_addr_pending` inside the closure, where
     `app_seq_pending` is stored, so a retry rewrites it.
   - `commit`: set `go_armed` after `Armed` / `RodeAlong`.
   - `latch_settled`: settle only when `go_armed` is set and `GOBIT` is
     clear: `app_addr_shown = app_addr_pending`, clear `app_addr_unsure`.
     When a commit is pending and `go_armed` is clear, set
     `app_addr_unsure = app_addr_pending`.
   - New `app_addr_busy(d, addrs: &[u64]) -> u32`: the mask above. It reads
     atomics only, so the GL thread can call it without a lock.
   - `driver/rust/src/ffi/am62p.rs`: `yd_am62p_dss_app_busy`.
     `driver/drivers/display/display_am62p_dss_rust.c` and
     `driver/include/yakogl_drv/am62p_dss.h`: `am62p_dss_app_busy(dev,
     const uint64_t *pa, size_t n)`.
2. **Board layer**: a `board_display_busy(const uint64_t *phys, size_t n)` in
   `driver/zephyr/lib/board/am62p/board_am62p.c` over `am62p_dss_app_busy`
   (declared in the board header `yakogl_board.h`);
   `driver/zephyr/lib/board/common/board.c` gets
   `yakogl_zephyr_display_busy`, next to `yakogl_zephyr_present`, which calls
   it. A board that does not define the hook gets a weak default, and the
   OSAL then reports "no query".
3. **OSAL ABI**: add `uint32_t (*display_busy)(const uint64_t *phys, size_t
   n)` as the last op of `struct osal_ops` (`include/gles_osal.h`, with its
   comment beside `present`: "which of these buffers the display may still
   scan; NULL: `present` waits, or the display does not scan them, and the
   library rotates its buffers as before"), `OsalOps` in `src/core/osal/mod.rs`
   (`has_display_busy()` and `display_busy(&[u64]) -> u32`, beside
   `has_present`), and the offset pin in `src/abi_layout.rs` and
   `src/abi_layout_check.c`. `src/osal/zephyr.c` supplies it over the board
   hook; `zephyr_v3d.c`, `zephyr_gc.c`, `linux.c`, `baremetal.c` and
   `MOCK_OSAL` in `src/testutil.rs` leave it NULL.
4. **EGL** (`src/gl/egl.rs`; owned by the running item `pi4-end-wait`, so
   do this after it merges): `WINDOW_BUFFERS` becomes the maximum, 4, and
   the surface keeps `nbufs` (3 or 4). `window_buffers_ready` allocates by
   `osal::has_display_busy()`. In `swap_window_buffers` the line
   `next = (cur + 1) % WINDOW_BUFFERS` becomes `pick_free(s)`: after
   `osal::present` of `pending`, ask `osal::display_busy` for every
   `bufs[k].phys` and take the first `k`, searching from `cur + 1`, that is
   not `cur`, not busy. Without the op the search is the ring over three
   buffers, so the pick equals today's. If none is free (cannot happen
   with four), call `osal::wait_vblank(100_000)` and ask again; with no
   vblank source take the ring's buffer and `glog_once!` it. Nothing else
   in the swap changes: no new wait, `finish_previous` as now.
5. **Docs**: the AM62P row of the board table in
   `docs/notes/egl-swap-timeline.md`, and the issue of the
   implementing result (#1211).

## Host test plan

All on the host; no board.

1. **Reproduce first** (new `tests/egl_swap_latch.rs`, not
   `tests/egl_swap_timeline.rs`, which `pi4-end-wait` is changing). A fake
   display that models the DSS: `present` writes a shadow address; every
   17 ms of fake time a vsync copies the shadow to the scanned address (a
   flip over an unlatched one overwrites it). A fake GPU whose frames take
   0.3 ms. Assert for every frame: the buffer it draws into is never the
   scanned address and never the shadow address, from its kick to its end.
   With the current ring this fails once there are 3 swaps per vsync (200
   swaps cover 11 vsyncs). The failure is shown before the fix.
2. **The fix**: the same test with `display_busy` supplied by the fake
   display. The assertion holds for 5000 swaps at swap-to-vsync ratios of
   0.5, 1, 2, 3, 10 and 100, with the vsyncs at random offsets. Also: no
   swap waits for a vsync (zero `wait_vblank` calls), no swap waits for its
   own frame's end (the checks `double_buffer_timeline` already makes).
3. **Without the op**: three buffers are allocated and the sequence of drawn
   buffers equals today's ring. This pins the Pi 4 and the i.MX8MP.
4. **Memory**: with the op, `gpu_alloc` is called for 3 buffers besides the
   window's own; without it, for 2. A failed allocation of the fourth falls
   back to the existing "rendered in place" path.
5. **Driver** (`driver/rust/src/soc/am62p/dss/tests.rs` on `model_am62p.rs`,
   which has the shadow, `GOBIT` and the vsync): inject a vsync at each
   step of `set_app_buffer` (before the closure, between the closure and
   `GOBIT`, after `GOBIT`, during the retry) and assert that `app_addr_busy`
   never calls free the address the model's active registers scan. Cover
   `Am62pFaults.go_stuck` (the shadow address stays busy) and two commits
   riding one `GOBIT` (the first address is no longer busy: it was
   dropped).
6. **Gate**: `src/abi_layout*` and `src/gl` reach every row, so
   the pull request's CI gate runs the local set for the implementing result.

## Implemented

Option C, as the steps above, except:

- **The driver's report is kept by the GL thread, not the interrupt.** The
  `go_armed` scheme of "The race the report must close" still has a hole: a
  `go_armed` left set by the previous commit lets the interrupt settle on
  an address whose registers are not written yet, and an interrupt that
  runs after the thread's next commit misses the address it latched. Both
  make the report too small. `set_app_buffer`
  (`driver/rust/src/soc/am62p/dss.rs`) instead
  reads the GO bit itself before it writes, and `commit` counts every GO
  write of every writer (`go_enter`, `go_exit`). A frame end latches only
  when it finds GO set and clears it; only a GO write sets it again. So,
  with no other GO write in between: GO clear before a commit means the
  last commit was latched (the plane scans exactly its address); GO set
  before and still set at the commit's GO read, and set since the last
  commit's own GO, means nothing was latched since that commit wrote its
  address, so that buffer was never scanned and is dropped (the mailbox);
  GO set before and clear at the GO read means a frame end latched the old
  or the new address during the write. Anything else (another writer's GO,
  a commit written twice, the port off) keeps the old address busy until
  GO is seen clear. The report is `app_busy` (`app_addr_pending`, `_shown`,
  `_unsure`, and `app_busy_all` when more than three could be scanned). The
  interrupt is unchanged; `app_seq_shown` keeps its old meaning.
- **When the report holds every buffer** (a frame end inside a commit, or
  the safety layer's GO between two application commits, can leave one
  buffer too many busy until the next frame end), `next_window_buffer`
  (`src/gl/egl.rs`) waits up to 6 vertical periods where EGL has a
  vertical-sync source, else asks again for up to 100 ms (the OSAL clock),
  then takes the ring's buffer; each is logged once. The AM62P has no
  vertical-sync source for EGL, so there it asks again until the next
  frame end settles it.
- **The op's wiring.** `src/osal/zephyr.c` puts the weak, undefined symbol
  `yakogl_zephyr_display_busy` in its table: NULL unless the board library
  defines it. `driver/zephyr/lib/board/common/board.c` defines it over
  `board_display_busy` only
  with `CONFIG_YAKOGL_BOARD_DISPLAY_BUSY` (set by the AM62P board with
  `YAKOGL_SAMPLE_SHOW_ON_DSS`); `board_am62p.c` answers through
  `sample_glue.c` `pvr_sample_window_busy` -> `am62p_dss_app_busy`.
- `docs/notes/egl-swap-timeline.md` is not changed: its AM62P row still
  describes the flip, which did not change.

Host tests: `tests/egl_swap_latch.rs` (the plan above, items 1 to 4: the
blind ring of three draws into a held buffer at 3 and 10 swaps a period;
with the op, 5000 swaps at 0.5 to 100 swaps a period, three vsync offsets,
no violation, no vertical-period wait, no wait for the frame's own end),
and `driver/rust/src/soc/am62p/dss/tests.rs` (item 5: a frame end, a late
interrupt or the
safety layer's GO before every register access of an EGL-like run; the
scanned buffer is never reported free and never one being drawn; two
commits on one GO drop the first; `go_stuck`).

## Cost summary

| | memory | light-scene ms/frame | panel can show a half-drawn frame |
|---|---|---|---|
| today (3, blind ring) | 2 buffers beyond the window's | as measured (462) | yes, above 2 swaps per vsync |
| A (4, blind ring) | +1 | same | yes, above 3 |
| B (3, `present` waits) | 0 | about 17 for every scene | no |
| C (4, busy query) | +1 (2400 KiB at the panel size) | same as today | no, if the report is never too small |
| D | as C | as C | as C, worse interface |

## Left

- The board cell check for C: one glmark2 run on the AM62P, ms/frame per
  scene against the 462 run, and a look at the panel (or the display dump)
  for a torn frame. The glmark2 run is in "Board result"; the panel look
  was made on 2026-12-01 ("Camera look (2026-12-01)" below): no torn frame
  in 120 short-exposure pictures.
- Whether the DSS has finished fetching the old buffer when the frame end
  latches the new address (line-buffer read-ahead). `ti_dss7.rs` quotes the
  TRM: the new configuration is used "at the end of the current frame", so
  the old frame is complete; the board check can confirm.
- Honouring `eglSwapInterval(1)` on the AM62P (wiring `am62p_dss_wait_vsync`
  as `wait_vblank`) caps every scene at the refresh rate, like option B. It
  is a separate decision and changes the benchmark; not part of this.
  Decided in "Decision: wait_vblank (2026-11)" below: not wired.
- `am62p_dss_plane_cfg.seq` stays unset by `plane_init`; the new fields use
  addresses, not seq.

## Board result

2026-10-19. Plan #150 item `am62p-flip-latch-board`. The cell check for
option C, on the AM62P (Verdin AM62P, one GL client).

- **Main commit:** `2483a146` (`2483a1469ae6074b66505a2be4e2a22385b54e3c`),
  which includes the four screen buffers and the `display_busy` op.
- **Image:** the GM image of `tools/cts/common-images.sh` (glmark2, its default
  set), sha256 `c61426b30c1c85252f04f742ba3f5d498bcaa1b1aeafc3b29ea0f2d84f7e923a`.
  Run with `tools/board.sh am62p tree` on the GM row only, `BOARD_UART`-style
  console through the leased serial adapter, `BOARD_BOOT=uboot-mmc`.
- **Record:** `records/am62p/flip-latch-2483a146/20261019-1826-GM-c61426b3/`
  (gitignored; `INDEX.txt`, `console.txt`). Verdict line: `board.sh am62p GM rc=0
  verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0
  record=594b1201,fc3f01cd,6184003f,00258320 back_after=426s unsupported=0`.
- **Score:** `GLMARK2 (18) seq 1: score 461 status 1 (pass) scenes ran 33 failed 0
  unsupported 0 size 800x600 on-screen; ... GL errors raised 0, draws that sampled
  an incomplete texture 0`. Score history, in commit order: 465 at `cd738b1a`,
  289 at `1d54a4eb` (in-place swap), then the EGL double buffer (`1eb9783d`)
  and 462 at `e9f562d8` / `bc43ea09`. This run, 461, is the 462 level: the
  score is back, within noise. The console says `glmark2: the window is
  double-buffered by EGL (shown by the swap)`.

### Per scene, ms per frame

"now" is `common-tally.py --gm-table` (ms/frame from `FrameTime`) on this
record. The per-scene console of the 462 run
(`records/am62p/common-bc43ea09/20261018-1739-GM-47b4a10a`) is not on the node
that ran this session, so no `--gm-diff` could be made. The "before" column
is therefore **not** the 462 run for 30 of the 33 scenes: it is 1000 / fps of
the `cd738b1a` run (score 465; table in `docs/notes/stage2-bench-gap.md`).
`1eb9783d` is not an ancestor of `cd738b1a`, so that run used the in-place
swap and the 64 MiB carve-out, and it raised 2573 GL errors
(`docs/notes/stage2-bench-gap.md`). Its fps are whole numbers, so those ratios
carry up to 1 percent of rounding. Only terrain, shadow and refract are the
figures `381b0f09e:tools/cts/RESULTS.md` cites for the 462 run (93.9, 353, 375).

| # | scene | now ms/frame | before ms/frame | ratio |
|---|---|---|---|---|
| 1 | [build] use-vbo=false | 9.98 | 9.80 | 1.02 |
| 2 | [build] use-vbo=true | 1.14 | 1.14 | 1.00 |
| 3 | [texture] texture-filter=nearest | 1.07 | 1.06 | 1.00 |
| 4 | [texture] texture-filter=linear | 1.07 | 1.07 | 1.00 |
| 5 | [texture] texture-filter=mipmap | 1.09 | 1.09 | 1.00 |
| 6 | [shading] shading=gouraud | 1.42 | 1.42 | 1.00 |
| 7 | [shading] shading=blinn-phong-inf | 1.66 | 1.65 | 1.01 |
| 8 | [shading] shading=phong | 2.07 | 2.06 | 1.00 |
| 9 | [shading] shading=cel | 2.43 | 2.42 | 1.01 |
| 10 | [bump] bump-render=high-poly | 3.03 | 3.04 | 1.00 |
| 11 | [bump] bump-render=normals | 1.19 | 1.18 | 1.01 |
| 12 | [bump] bump-render=height | 1.42 | 1.41 | 1.01 |
| 13 | [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 5.81 | 5.78 | 1.01 |
| 14 | [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 8.99 | 8.93 | 1.01 |
| 15 | [pulsar] light=false:quads=5:texture=false | 1.13 | 1.12 | 1.00 |
| 16 | [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 21.32 | 21.28 | 1.00 |
| 17 | [desktop] effect=shadow:windows=4 | 6.92 | 6.90 | 1.00 |
| 18 | [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 16.14 | 16.13 | 1.00 |
| 19 | [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 16.38 | 16.13 | 1.02 |
| 20 | [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 14.45 | 14.49 | 1.00 |
| 21 | [ideas] speed=duration | 5.74 | 5.56 | 1.03 |
| 22 | [jellyfish] <default> | 6.30 | 6.33 | 1.00 |
| 23 | [terrain] <default> | 93.97 | 93.90 | 1.00 |
| 24 | [shadow] <default> | 353.08 | 353.00 | 1.00 |
| 25 | [refract] <default> | 375.44 | 375.00 | 1.00 |
| 26 | [conditionals] fragment-steps=0:vertex-steps=0 | 1.06 | 1.05 | 1.01 |
| 27 | [conditionals] fragment-steps=5:vertex-steps=0 | 1.83 | 1.83 | 1.00 |
| 28 | [conditionals] fragment-steps=0:vertex-steps=5 | 1.06 | 1.05 | 1.01 |
| 29 | [function] fragment-complexity=low:fragment-steps=5 | 1.27 | 1.27 | 1.00 |
| 30 | [function] fragment-complexity=medium:fragment-steps=5 | 1.79 | 1.79 | 1.00 |
| 31 | [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 1.35 | 1.35 | 1.00 |
| 32 | [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 1.36 | 1.35 | 1.01 |
| 33 | [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 3.89 | 3.88 | 1.00 |

Sum of the 33: 966.85 ms/frame. Every scene is within 3 percent of the
`cd738b1a` figure (the largest: ideas 1.03, build use-vbo=false 1.02, buffer
subdata 1.02, all scenes whose fps is one or two counts different in the old
table), and the three scenes that carry the 462 run's own figures are within
0.1 percent. The frame time did not move against the in-place-swap run, and
the 462 level (score) is kept, as the design expected for option C.

### The four-buffer path on the console

- `eglSwapBuffers: the display held every window buffer; the swap waited for
  one to be free`: **present, once** (at the start of texture `nearest`,
  18:27:13). The line is logged once per run (`glog_once!` in `src/gl/egl.rs`),
  so it says that the rare wait happened at least once, not how often; the
  console has no count. After that scene the frame times did not move, so it
  was not frequent enough to show.
- `still holds every window buffer`: **0** lines. The 100 ms fallback to the
  ring never ran.
- `dss stats` at the end: `vsyncs 20008 app_frames 152650 underflows 0 sync_lost 0
  go_timeouts 0 go_waits 134955 safety_flips 0`. Swaps minus vsyncs is 132642;
  `go_waits` is 134955, 2313 more (1.7 percent), so the GO wait count follows the
  swaps that did not land on a fresh vsync, about as expected. No underflow, no
  lost sync, no timeout, no safety flip.
- The console has no line that names the op by name; the use of the busy
  query is shown by the "held every window buffer" line (printed only from the
  `display_busy` path in `src/gl/egl.rs`) and the GO count above. A reader who wants
  a direct line needs a one-time log in the swap; not added (no code change in
  this item).

### Pictures

`common-tally.py --gm-pictures <record> am62p`: `33 scenes, match 29, mismatch 4`.
The tool prints a line for each scene whose crc16 differs from the reference or
whose probe differs; four scenes have the reference crc16 exactly (shading
blinn-phong-inf 1c8a, effect2d 2116 and e4c5, loop fragment-loop=false 787d)
and print no line, so they are also a match.

```
scene [build] use-vbo=false: picture match (crc16 ed63, reference 5d19)
scene [build] use-vbo=true: picture match (crc16 11ce, reference 160d)
scene [texture] texture-filter=nearest: picture match (crc16 9209, reference 7781)
scene [texture] texture-filter=linear: picture match (crc16 97ab, reference b89f)
scene [texture] texture-filter=mipmap: picture match (crc16 3dc6, reference 2e9d)
scene [shading] shading=gouraud: picture match (crc16 63a4, reference 6e03)
scene [shading] shading=phong: picture match (crc16 e5d7, reference 5171)
scene [shading] shading=cel: picture match (crc16 f09a, reference 0f93)
scene [bump] bump-render=high-poly: picture match (crc16 4cea, reference 6761)
scene [bump] bump-render=normals: picture match (crc16 e006, reference efb3)
scene [bump] bump-render=height: picture match (crc16 f6d8, reference 1ee6)
scene [pulsar] light=false:quads=5:texture=false: picture match (crc16 e07a, reference cef1)
scene [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: picture match (crc16 d4a8, reference 4f6d)
scene [desktop] effect=shadow:windows=4: picture match (crc16 93ae, reference 5362)
scene [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: picture mismatch (probe c b4d9f0 vs cce5f5 (off 24))
scene [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: picture mismatch (probe c b4d9f0 vs d8ebf7 (off 36))
scene [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: picture mismatch (probe c cde6f5 vs b4d9f0 (off 25))
scene [ideas] speed=duration: picture match (crc16 d74f, reference 3561)
scene [jellyfish] <default>: picture match (crc16 4755, reference 0e1e)
scene [terrain] <default>: picture mismatch (probe c a7b223 vs 676d13 (off 69))
scene [shadow] <default>: picture match (crc16 06b0, reference e53f)
scene [refract] <default>: picture match (crc16 0cd3, reference d9d9)
scene [conditionals] fragment-steps=0:vertex-steps=0: picture match (crc16 6361, reference b5cd)
scene [conditionals] fragment-steps=5:vertex-steps=0: picture match (crc16 193c, reference a532)
scene [conditionals] fragment-steps=0:vertex-steps=5: picture match (crc16 f0ab, reference 7984)
scene [function] fragment-complexity=low:fragment-steps=5: picture match (crc16 188f, reference f5e7)
scene [function] fragment-complexity=medium:fragment-steps=5: picture match (crc16 20de, reference 08a8)
scene [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: picture match (crc16 4fd2, reference 787d)
scene [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: picture match (crc16 bf21, reference 787d)
```

The four mismatches are the centre probe of animated scenes: the three
`buffer` scenes (the wave, probe c off by 24, 36 and 25 of 255) and terrain
(probe c off by 69). The reference column notes that "animated scenes are
sampled at the last frame, so one probe moves between runs (e.g. ... buffer,
terrain ...)". The other four corner probes and the mean of each of these four
equal the reference (buffer 42 57 65 against 41 56 66 / 42 57 66; terrain 119
129 44 against 119 129 44), and none is black. They were not judged by eye: the
run was a one-shot boot that ended before a camera look, so **no tear check on the
panel was made**; torn frames are not excluded by this record. What it does show
is that no scene is black and none lost its content under four buffers. The
reference table `tools/cts/glmark2-pictures.txt` is not changed here.

### What this shows, and what is left

- The score history is 465 (`cd738b1a`), 289 (`1d54a4eb`, in-place swap), and
  462 (`e9f562d8`, after the EGL double buffer). With four buffers and
  `display_busy` the score stays at 461, the 462 level, and no scene moved
  against the `cd738b1a` figures beyond 3 percent: option C costs no speed at
  800x600. A scene-by-scene comparison with the 462 run's own console is not
  made (that console is not on this node); `common-tally.py --gm-diff` on
  `records/am62p/common-bc43ea09/20261018-1739-GM-47b4a10a` would make it.
- The display held every buffer at least once (the log-once line), the frame
  times show no cost, and the run ended with 0 underflows and 0 sync losses.
- Not done in this run: a look at the panel for a torn frame (made later, in
  "Camera look (2026-12-01)" below); the line-buffer read-ahead question.

### Camera look procedure

For the tear check the last board run did not make (the "Left" item above).
The case is gl_test case 248 (`tearbars`, `driver/tools/pvrlab/gl_test.c`,
`driver/tools/pvrlab/README.md`): a 1024x600 window, eight black bars on white
that move 1/16 of the width (64 pixels, half the bar pitch) a frame, and in the
top 32 rows the frame number in binary. It swaps with the plain
`eglSwapBuffers` and the default swap interval, so the AM62P's four-buffer
`display_busy` path is the one on the panel. It judges no tear: a camera does.

**The image.** The common-set path of every other gl_test case, one case:

```
tools/cts/common-images.sh --cases 248 am62p tools/cts/common-tree.txt <img-dir> GT
```

(`CONFIG_GL_TEST_CASES="248"`; `ZEPHYR_WS`, `WEST_VENV` and the firmware blob as
`tools/cts/common-images.sh` lists). 600 frames are about ten seconds at the
panel's rate, short for several camera shots. For a longer run build with
`-DEXTRA_CFLAGS=-DGL_TEST_TEAR_FRAMES=6000` added to the row's `west build`
arguments (`--dry-run` prints them): the case's wall time then is about 100
seconds, and the panel keeps the last frame after it. Leave
`CONFIG_GL_TEST_PANEL` at 0: panel mode 1 or 2 draws into the single-buffered
scan-out buffer and never reaches the flip path. Run it with
`tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>` on
`target:am62p`, with `target:am62p-camera` on the same lease for the camera.

**What to capture** (tailvision, `mcp__tailvision-am62p__take_screenshot`).
`calibrate_camera` first, with the first bars on the panel, so exposure and
white balance are locked: the white background is bright, which is what the
detector wants. Then take 15 to 20 screenshots through the run, one after the
other with `reuse_detection=true`, and a short exposure if the camera lets
you set one (the shorter the exposure, the fewer frames one picture holds: at
60 Hz one frame is 16.7 ms, and a picture of 1/60 s or more holds two or
three frames and smears the bars on its own, which is no tear). Keep every
picture: a tear is rare and the counter is what proves it. Take the same number
of pictures of a run of the same image with the camera's exposure at its
longest to see what an exposure that spans frames looks like (blurred,
half-grey bars with no sharp line across them), so that blur is not
mistaken for a tear.

**What a tear looks like.** A frame is torn when the panel scans part of one
buffer and then part of another. Both frames are sharp, and the bars sit at one
phase above a horizontal line and at the other, 64 pixels away, below it: the
bar edges jump by half a pitch at one row, and that row is the same for all
eight bars. The line is where the scan was when the display took the new
address. The read-ahead picture of `docs/notes/am62p-dss-readahead.md` ("board
check") is a tear a few lines above or below the flip point, or a band at the
bottom of the previous frame: look at the rows around the line for a
repeated or missing band of bars.

**The frame counter.** The top row has 16 cells of 64 pixels, the most
significant bit at the left, black = 1. Read each cell as black or white and
the 16 bits as a number: the frame the cell belongs to. The counter band is
32 rows high at the top, so on a torn frame the counter is the upper frame's
(the scan starts at the top) and the bars below the tear line are the next
frame's. Read the bar phase, too: even frame numbers have bar 0 at x = 0, 128,
...; odd ones at x = 64, 192, ... (frame n starts at n x 64 mod 1024, bars 128
apart). A picture whose counter says N and whose lower bars are at the phase of
N + 1 is a torn frame N / N + 1; one whose lower bars are at the phase of N + 2
or later skipped a frame (the swap did not wait), and counts as a hint, not as
a tear.

**What to record.** The console line `gl_test: tear: frames F, ms T, swaps S,
display_busy waits n/a` and the `dss vsyncs V` line (V over T tells whether
the run held the panel's rate: 600 frames at 60 Hz take 10 s, T well under
that means swaps did not wait for the display); the number of pictures, how
many were torn, and their counters. A run with no torn picture in 15 to 20
shots excludes nothing but frequent tears: say so in those words, and repeat
with more shots before calling the panel clean. The result goes into this
note's "Board result", not into the Decision, which this subsection leaves as
it is.

### Camera look (2026-12-01)

Plan #329 item `am62p-camera-tear`, on the Verdin AM62P with its console and
the tailvision camera (`target:am62p-camera`). All images are built from main
`72a66e4a` (`72a66e4afde158a16d147785d4d01e28765d1b8d`, the console's `sample: build tree=72a66e4af
table=6c5b8a70`), gl_test case 248 only, `BOARD_BOOT=uboot-mmc`.

**Result: no torn frame.** 120 pictures at 3 ms exposure through 60 s of
moving bars: 0 torn. 83 hold one sharp frame; 37 hold the panel's change
from one frame to the next, either as both bar phases in uniform grey or as a
smooth fade from top to bottom (the rows the panel had rewritten by then).
None has a sharp horizontal line with bars at one phase above it and the
other phase below it. 120 pictures exclude frequent tears, not rare ones.
The DSS counters of the same run agree: 0 underflows, 0 sync losses, 0 GO
timeouts, 0 safety flips.

**The image the procedure names shows nothing on the panel.** The gl_test
sample's AM62P build leaves `CONFIG_YAKOGL_BOARD` unset (the glmark2
sample's `prj.conf` sets it), so `yakogl_zephyr_present`
(`driver/zephyr/lib/board/common/board.c:35`) is not linked. EGL then has no
display, the window is single-buffered and never reaches the DSS. Run 1, the
procedure's image (`common-images.sh --cases 248` plus
`-DEXTRA_CFLAGS=-DGL_TEST_TEAR_FRAMES=6000`, sha256 `e80f9aea`): `gl_test:
tear: frames 6000, ms 7612, swaps 6000`, `dss vsyncs 466`, and `dss stats
before hold ... app_frames 0`. The panel stayed dark in the camera. The look
was therefore made with the same west line plus `-DCONFIG_YAKOGL_BOARD=y`.
That build changes no file, and it is the four-buffer `display_busy` path of
the glmark2 image (`CONFIG_YAKOGL_BOARD_DISPLAY_BUSY=y`, `app 1`).

**Swaps do not wait for the display.** This is the design of option C:
`present` does not wait, and `display_busy` only keeps EGL out of buffers
the display may scan. 150000 frames take 139.8 s, about 1073 frames a
second, against 8245 vsyncs (59.0 a second). The panel shows about one
frame in 18. `go_waits` 141826 matches `app_frames - vsyncs` = 149999 - 8254
= 141745 (0.06 %). The runbook's prediction "T about 100 s" for 6000 frames
assumed swaps that wait; 6000 frames take 6 to 8 s. So a look needs about
150000 frames (the 16-bit counter wraps; it still reads mod 65536).

**The camera.** `take_screenshot` with `calibrate_camera` locked a 49.6 ms
shutter. That is about three panel periods, so each picture holds two or
three frames at half grey, and its row-by-row readout makes horizontal shade
boundaries with no tear behind them (run 4: 10 pictures, none usable to
judge). The pictures that count were taken over ssh on the camera's Pi
(exclusive lease) with `rpicam-vid --mode 2304:1296:10 --framerate 4
--shutter 3000 --gain 12 --codec mjpeg --segment 1 -t 60000`, about a fifth
of a panel period. Only `take_screenshot` with `screen=` finds no AM62P
panel: the panel is the lower-right screen of the raw frame, and its bottom
edge is at the frame's edge. The bottom few lines may be outside the
picture, so this look cannot answer the read-ahead's "bottom 10 to 13 lines"
question.

| run | image (sha256) | console | camera |
|---|---|---|---|
| 1 | procedure's, 6000 frames (`e80f9aea`) | `frames 6000, ms 7612`, `dss vsyncs 466`, `app_frames 0` | panel dark |
| 2 | procedure's, 60000 frames (`464d5908`) | `frames 60000, ms 74403`, `dss vsyncs 4397`, `app_frames 0` | panel dark |
| 3 | + board layer, 6000 frames (`b4088f60`) | `frames 6000, ms 5861`, `dss vsyncs 364`, `app_frames 5999`, `go_waits 5671`, counters 0 | 1 picture at 49.6 ms (blurred), then the hold |
| 4 | + board layer, 150000 frames (`67d472f5`) | `frames 150000, ms 139913`, `dss vsyncs 8252`, `app_frames 149999`, `go_waits 141824`, counters 0 | 10 pictures at 49.6 ms, multi-frame, not judged |
| 5 | the same image as 4 | `frames 150000, ms 139791`, `dss vsyncs 8245`, `app_frames 149999`, `go_waits 141826`, counters 0 | **120 pictures at 3 ms, 0 torn** |

Run 5's verdict line:

```
board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=219s
```

Every run ended `rc=0 verdict=done ... resets=0`, and case 248 passed in
all five. The record was
`records/am62p/teard-72a66e4a/20261201-0009-zephyr-67d472f5/`, and the
other runs were `records/am62p/{tear,tear60k,tearb,tearc}-72a66e4a/`.
**Those record directories, with their consoles, are lost.** They were in
a scratch worktree that was removed after the session, and the console
lines above were copied from them before that. The camera pictures were
kept separately: `records/am62p/teard-72a66e4a-camera/` (gitignored, on
the task machine only) holds the 120 pictures, the four contact sheets,
and the per-picture scans `scan.txt` / `cls.txt`. A later session that
needs the raw console has to run the image again. The light glmark2
scene (the read-ahead look) was not made: the GM image already has the
board layer, but the session went into finding why case 248 did not show.

### Camera look, glmark2 light scene (2026-12-01)

Plan #329 item `am62p-camera-glmark2`, on the Verdin AM62P with its console
and the tailvision camera (`target:am62p-camera`). The light-scene look that
the runbook's arm 3, step 4 (`am62p-board-runbook.md`) and the case 248
look above left open.

**Result: no torn frame, and the bottom lines are only partly in view.**
206 pictures at 3 ms exposure through the two scenes: 0 torn. The bottom
lines under the scenes' moving edges are below the camera's frame, so this
look cannot answer the read-ahead's "bottom 10 to 13 lines" question
(`am62p-dss-readahead.md`) either. **It confirms the decision below:
`wait_vblank` stays not wired.** The look adds no defect, and the
decision's reason (gl_test's default-interval swaps) is not about tearing.

**The image.** The glmark2 board image from main `4ab1aa89`
(`4ab1aa89f`, the console's `sample: build tree=4ab1aa89f table=6c5b8a70`).
It is the sample's own `prj.conf` (`CONFIG_YAKOGL_BOARD=y`, the four-buffer
`display_busy` path, `app 1`) and the `GM` row's west arguments
(`common-images.sh --dry-run am62p tools/cts/common-tree.txt <dir> GM`),
plus one scene restriction through the sample's Kconfig:

```
'-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=true:duration=60 -b texture:texture-filter=nearest:duration=60"'
```

Image sha256 `ad55db54`. The firmware header came from `$PVR_FW_BLOB`
(`common-images.sh --place-fw-blob`). Both scenes are the runbook's light
pair, 60 s each instead of 10 s. Run with `BOARD_BOOT=uboot-mmc tools/board.sh
am62p run <image> <logdir>`. The camera on the same lease:
`rpicam-vid --mode 2304:1296:10 --width 2304 --height 1296 --framerate 4
--shutter 3000 --gain 12 --codec mjpeg --segment 1 -t 128000` over ssh on the
camera's Pi. Without `--width/--height` rpicam-vid writes 640x480, which is
what run 1 got, too coarse to judge. The MJPEG encoder kept about 1.9 frames a
second at full size.

| run | records | console | camera |
|---|---|---|---|
| 1 | `records/am62p/camgm-4ab1aa89/20261201-2211-zephyr-ad55db54/` | `[build] ... FPS: 902 FrameTime: 1.109 ms`, `[texture] ... FPS: 1050 FrameTime: 0.953 ms`, score 975; `dss stats before hold t=121077 ms: vsyncs 7108 app_frames 117086 underflows 0 sync_lost 0 go_timeouts 0 go_waits 110055 safety_flips 0 app 1` | 517 pictures at 640x480, not judged |
| 2 | `records/am62p/camgm2-4ab1aa89/20261201-2216-zephyr-ad55db54/` | `[build] ... FPS: 902 FrameTime: 1.109 ms`, `[texture] ... FPS: 1052 FrameTime: 0.951 ms`, score 976; `dss stats before hold t=121077 ms: vsyncs 7108 app_frames 117216 underflows 0 sync_lost 0 go_timeouts 0 go_waits 110187 safety_flips 0 app 1` (after the hold: `vsyncs 8286`, the rest the same) | **241 pictures at 2304x1296: 87 in build, 119 in texture, 35 of the held last frame; 0 torn** |

The verdict lines:

```
board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f03cf,6108003f,00258320 back_after=194s unsupported=0
board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f03d0,6108003f,00258320 back_after=199s unsupported=0
```

As in the case 248 look, swaps do not wait for the display:
117216 frames in 120 s against 7108 vsyncs (59.2 a second), about one frame
in 16.5 shown. `go_waits` 110187 matches `app_frames - vsyncs` = 110108
(0.07 %).

**What was judged.** The 206 pictures of the two scenes (`c0000` to
`c0205`), read as contact sheets of the panel and at full size where an
object reached the bottom. `build` is the white horse turning on black;
`texture` is the crate turning on black. A tear would show as a horizontal
row where the horse's outline steps sideways, or where the crate's straight
edges kink, at one row across the whole object. None of the 206 has one:
every crate edge is straight, and every horse outline is unbroken. Both
scenes turn their object only a degree or two in one panel period. A tear
would shift an edge by a few pixels at most, so these scenes see a tear
less well than case 248's 64-pixel bar jump. 206 pictures exclude
frequent tears, not rare ones.

**The bottom lines.** The panel's bottom edge is in the camera's frame only
at the panel's left side. In the 2304x1296 frame it runs from about row 1250
at the panel's left edge (column 1110) down to the frame's last row (1295)
near column 1330. Right of that it is below the frame. That left part of
the window stays black in both scenes. Where the horse's hooves and the
crate's corners reach the bottom (columns 1400 to 1900), roughly the last
50 to 60 panel rows are out of view. This is an estimate from the slope of
the edge and from the panel's height in the frame. The visible bottom
strip shows no discontinuity. Answering the "bottom 10 to 13 lines"
question needs the camera moved so that the whole lower edge is in view,
an owner's action on the rig. The case 248 look above has the same limit.

**Kept.** The pictures are under `records/am62p/camgm2-4ab1aa89-camera/`
(the 241 JPEGs, `times.txt` with each picture's capture time on the
camera's clock, and `scan.txt`, a per-picture row-discontinuity scan of the
bright mask) and `records/am62p/camgm-4ab1aa89-camera/` (run 1's 517).
`records/` is gitignored: they are on this task machine only.

## Decision: wait_vblank (2026-11)

Plan #329 item `am62p-vblank-decide`, on main `4a04fec2`. The question of
the third "Left" item: does `am62p_dss_wait_vsync` become the AM62P's
`wait_vblank`, so that `eglSwapInterval(1)` waits one vertical period a
swap? The rule: wire it only if no benchmark or conformance frame time
moves, that is, only if every image either asks for interval 0 or does not
swap.

**Decision: not wired.** The AM62P keeps no vertical-sync source for EGL:
`eglSwapInterval` is accepted and ignored, and no swap waits for a vertical
period. glmark2 would not move, but gl_test would.

What each image asks for, from the code:

- **EGL's default is 1.** `src/gl/egl.rs:348` (`swap_interval: 1`, the
  process's `EglState`; per display, not per surface, and not reset by
  `eglTerminate`). `eglSwapInterval` stores it at `src/gl/egl.rs:2462`.
  The swap waits it out at `src/gl/egl.rs:2438`, for **every surface kind**
  (a pbuffer and a single-buffered window too), and stops at the first
  -ENOTSUP. `next_window_buffer` asks `wait_vblank` once a round when the
  display holds every buffer (`src/gl/egl.rs:2301`).
- **The AM62P's OSAL.** `src/osal/zephyr.c:728` puts `z_wait_vblank` in the
  table; it calls the weak `yakogl_zephyr_wait_vblank`
  (`src/osal/zephyr.c:605`), which returns -ENOTSUP. Nothing in
  `driver/zephyr/lib/board/am62p/` or `common/` defines a strong one. The
  only strong one is the i.MX8MP's (`board_imx8mp.c:479`, linked with
  `zephyr_gc.c`).
- **glmark2: interval 0.** Upstream `GLStateEGL::valid`
  (`$GLMARK2_SRC/src/gl-state-egl.cpp:425-428`, pinned
  `22c527cb0556f3a1ac4445aaa52cc532760928d5` by
  `driver/samples/zephyr/glmark2/CMakeLists.txt:28`) calls
  `eglSwapInterval(egl_display_, 0)` unless `Options::swap_mode` is
  `SwapModeFIFO`. The default is `SwapModeDefault`
  (`src/options.cpp:36`), and the image passes no `--swap-mode`
  (`CONFIG_GLMARK2_ARGS` defaults to "",
  `driver/samples/zephyr/glmark2/Kconfig:17-19`; no board conf or tools
  script sets it). glad loads `eglSwapInterval` because the EGL version is
  1.5 (`src/gl/egl.rs:829`), and the sample's `dlsym` resolves it through
  `eglGetProcAddress` (`driver/samples/zephyr/glmark2/src/platform.c`).
  The sample's own `GLStateTimed` (`driver/samples/zephyr/glmark2/src/main.cpp:512`) does not call it.
  So, wired or not, glmark2's swaps make no `wait_vblank` call; the 461-462
  score would not move.
- **gl_test: the default, 1, and it swaps.** `driver/tools/pvrlab/gl_test.c`
  never calls `eglSwapInterval`. It calls `eglSwapBuffers` on pbuffers
  (`gl_test.c:3111`, `3261`, `3572`, `3594`, `3608`, `3706`, `3720`,
  `3738`), on single-buffered windows (`4536`, `4566`, `4683`, `4711`,
  `15761`, `15769`, `15820`) and in the panel cube's loop
  (`gl_test.c:23921`, `CUBE_FRAMES`, 120 frames "as fast as the GPU goes") and
  the panel demo (`24076`). With the source wired, each of those swaps
  would wait a vertical period (about 17 ms on the panel): the gl_test
  image's frame times and its per-case times (the TIMEOUT budget) move.
  This is what rules the wiring out.
- **dEQP: no swap.** `driver/samples/zephyr/deqp/src/main.cpp:119` runs on
  a pbuffer (`--deqp-surface-type=pbuffer`), and dEQP's
  `RenderContext::postIterate` swaps windows only
  (`framework/egl/egluGLContextFactory.cpp:540`, `if (m_window)`, as cited
  in `pvr-fence-wait.md`; the CTS checkout was not on this node to re-read).
  Wiring would not move dEQP.
- The host harness `tools/hostharness/scen.c:698` calls
  `eglSwapInterval(dpy, i)` in its scenario fuzzing; it runs on the Linux
  OSAL (`.wait_vblank = NULL`) and is not an AM62P image.

Wiring it later needs one of: gl_test asking for interval 0 (or the swap
waiting for windows EGL shows only, a change to `src/gl/egl.rs:2438` that
moves the i.MX8MP's pbuffer swaps too), and a `wait_vblank` that returns at
the **next** frame end. `am62p_dss_wait_vsync`
(`driver/drivers/display/display_am62p_dss_rust.c:185`) takes a semaphore
that the frame-end interrupt gives (`k_sem_init(&data->vsync, 0, 1)`,
line 357): after an idle stretch it holds a stale count and returns at
once, so a wrapper would have to reset it first (`k_sem_reset`) to wait a
whole period.

Host test: `tests/egl_swap_vblank_am62p.rs`, on a fake of the AM62P's OSAL
table (present that does not wait, `display_busy`, `wait_vblank` answering
-ENOTSUP, a clock):

- `interval_0_the_glmark2_path_makes_no_wait_vblank_call`
- `interval_1_and_the_default_are_ignored_one_call_a_swap_no_wait`
- `gl_test_swaps_pbuffers_and_single_windows_at_the_default_interval`
- `every_buffer_held_for_a_moment_asks_again_without_a_vertical_period`
- `every_buffer_held_for_good_gives_up_after_100_ms_of_the_clock` (the
  `next_window_buffer` path without a source: 100 ms of the clock, not 6
  periods)
- `the_am62p_board_library_defines_no_wait_vblank` (the sources: a change
  that wires it has to change this test and this section)

No code changed: `tests/egl_swap_timeline.rs`, `tests/egl_swap_latch.rs`
and `tests/es2_report_guard.rs` are unchanged and pass.

**Confirmed by the camera look (2026-12-01): `wait_vblank` stays not
wired.** The panel look ("Camera look (2026-12-01)" above) found 0 torn
frames in 120 pictures at 3 ms exposure. The run was gl_test case 248 at
main `72a66e4a` on the four-buffer `display_busy` path, with
`am62p_dss_wait_vsync` not wired as `wait_vblank`. Its verdict line is
`board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row
boot_verdict=done result=legacy:gl_test_all resets=0 record=absent
back_after=219s` and its record was
`records/am62p/teard-72a66e4a/20261201-0009-zephyr-67d472f5/` (since lost;
the console lines are quoted above, and the pictures are in
`records/am62p/teard-72a66e4a-camera/`). The DSS
counters were 0 (underflows, sync losses, GO timeouts, safety flips). Swaps
ran at about 1073 a second against 59.0 vsyncs a second, and the panel
stayed whole. So the look gives no reason to wire a vertical sync to avoid
tearing. The decision's reason (gl_test's default-interval swaps would gain
a vertical period each) is unchanged. `tests/egl_swap_vblank_am62p.rs`
passes at `72a66e4a` and on this commit (`cargo test --no-default-features
--features host-test,gpu-powervr --test egl_swap_vblank_am62p`: 6 passed).
One caveat: case 248 reaches the panel only when the gl_test image is built
with `CONFIG_YAKOGL_BOARD=y`. Without it, the gl_test image's window
surfaces have no `present`, and the wiring question does not arise for
windows there either.
