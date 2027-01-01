<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 7.1 tiled colour targets on the Raspberry Pi 5: store and load

Issue #34069, plan #634 item rpi5-tiled-run. Two runs of
`tools/probes/rpi_5/rpi5_tiled_target`, one boot each, on the Raspberry Pi 5.

## What ran

- Commit: `884a8bc7c` (`884a8bc7c1b36962cabaa8a73ea591ba59cf49f2`), an `origin/main` commit, built
  from a detached checkout with nothing on top. Zephyr `af17c0c8aa2a`,
  SDK 1.0.1.
- Build: `west build -p always -b rpi_5 -d <build>
  <checkout>/tools/probes/rpi_5/rpi5_tiled_target -- -DYAKOGL_WERROR=ON`.
- Image sha256
  `d70e5c5a23d6fc7117e53a6c63ca9a2bff74612c9ee8704b42e1cf245ef2c803`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  tiled1` (then `tiled2`), `BOARD_HOST` from the lease. The leased console's
  `serial_read` replies were appended to the file through
  `tools/console_unescape.py --json`, from the image's first BL31 line on,
  after the image had printed its last line. So the boot loader's lines are
  not in the files, and the time stamps are when the runner read the file,
  not when the board printed.
- Throttled 0x0 before and after each run.

## Runner's verdict lines

    board.sh pi5 tiled1 rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000002,00000000,00000000 back_after=201s
    board.sh pi5 tiled2 rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000002,00000000,00000000 back_after=205s

`failed` is the probe's own verdict: two of its 18 steps, both of case F1.

## The probe's lines

The 19 lines below are the same in both runs.

    rpi5_tiled: R1 store PASS (0 of 480000 px wrong; 0 words outside the image changed)
    rpi5_tiled: R1 load PASS (0 of 480000 px wrong; 0 words outside the image changed)
    rpi5_tiled: U1 store PASS (0 of 480000 px wrong; 0 words outside the image changed)
    rpi5_tiled: U1 load PASS (0 of 480000 px wrong; 0 words outside the image changed)
    rpi5_tiled: U2 store PASS (0 of 1920000 px wrong; 0 words outside the image changed)
    rpi5_tiled: U2 load PASS (0 of 1920000 px wrong; 0 words outside the image changed)
    rpi5_tiled: X1 store PASS (0 of 65536 px wrong; 0 words outside the image changed)
    rpi5_tiled: X1 load PASS (0 of 65536 px wrong; 0 words outside the image changed)
    rpi5_tiled: B2 store PASS (0 of 256 px wrong; 0 words outside the image changed)
    rpi5_tiled: B2 load PASS (0 of 256 px wrong; 0 words outside the image changed)
    rpi5_tiled: B1 store PASS (0 of 64 px wrong; 0 words outside the image changed)
    rpi5_tiled: B1 load PASS (0 of 64 px wrong; 0 words outside the image changed)
    rpi5_tiled: L1 store PASS (0 of 16 px wrong; 0 words outside the image changed)
    rpi5_tiled: L1 load PASS (0 of 16 px wrong; 0 words outside the image changed)
    rpi5_tiled: L2 store PASS (0 of 64 px wrong; 0 words outside the image changed)
    rpi5_tiled: L2 load PASS (0 of 64 px wrong; 0 words outside the image changed)
    rpi5_tiled: F1 store FAIL (0 of 26999 px wrong; 1289 px past the frame written, up to x 207, y 135; 0 words outside the image changed)
    rpi5_tiled: F1 load FAIL (0 of 26999 px wrong; 1289 px past the frame written, up to x 207, y 135; 0 words outside the image changed)
    rpi5_tiled_target: FAIL (16 of 18 steps pass; failed: F1 store F1 load)

## Verdict per layout

| Layout | Cases | Store | Load |
|---|---|---|---|
| raster (control) | R1 | works | works |
| UIF without XOR | U1, U2 | works | works |
| UIF XOR | X1 | works | works |
| UB-linear 1 | B1 | works | works |
| UB-linear 2 | B2 | works | works |
| LINEARTILE | L1, L2 | works | works |

L1 (4x4) cannot tell LINEARTILE from raster; L2 (16x4) does.

## F1: a frame smaller than its attachment

F1 renders a 203x133 frame into a 320x200 UIF_NO_XOR image. Inside the frame
no pixel is wrong, after the store and after the load. Outside it, 1289 pixels
were written, up to x 207 and y 135. That is every pixel of the 208x136
rectangle that is not in the frame (208 x 136 - 203 x 133 = 1289): the frame
rounded up to 8x8, the UIF block of an RGBA8 image. So neither the tiling of
the store, the load nor the untiling is at fault inside the frame; the store
writes past the frame's edge to the end of the UIF block. The probe does not
print what values those pixels got. The load step's count does not show
whether the second job wrote there again: the buffer is not refilled between
the two.

The packet fields were compared with Mesa's `v3dx_rcl.c` (26.2.1). The store
packet takes `memory_format`, `height_in_ub_or_stride` (the level's padded
height in UIF blocks) and the address from the target, as Mesa's
`store_general` does, and the common packet's image size is the frame's, as
Mesa's `draw_width` and `draw_height` are. No difference that explains F1 was
seen in these fields. Targets whose size is the frame's were not affected in
any case here.

## Not covered

Formats other than RGBA8, several targets, multisampling, mip levels above 0,
and a frame smaller than a LINEARTILE or UB-linear image.

## Files

- `run<n>.console.txt`: the image's console, from BL31 to the `yk-record` line.
- `run<n>.meta.txt`: the runner's facts.
