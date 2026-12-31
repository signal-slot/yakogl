<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# fb_plane on the reTerminal, measured on the reTerminal (CM4)

The probe `tools/probes/rpi_4b/fb_plane`, run twice with
`tools/board.sh reterminal run build/fb_plane/zephyr/zephyr.bin <logdir> fb_plane`.
The Compute Module 4 stands in for the Raspberry Pi 4 (the same SoC and GPU);
nothing here was measured on the Raspberry Pi 4. Item pi-plane-run, issue
#34069.

## What ran

- Commit: `b47e74981` (`b47e74981ba5ecce90e80f37ab178f02e33976b6`), on
  `origin/main`.
- Build: `west build -p always -b rpi_4b -d build/fb_plane
  yakogl/tools/probes/rpi_4b/fb_plane -- -DYAKOGL_WERROR=ON`, hold time the
  default.
- Image sha256:
  `de81b2076eb20da99dfb8b13ccc5af3da24eab1447793a470067023711e3c50b`, the same
  in both runs; Zephyr `af17c0c8aa2a`.
- Console: `BOARD_UART=rfc2217://...`, the leased adapter read by the runner.
  `run1-console.txt` and `run2-console.txt` hold the image's lines, with the
  firmware's first `SET_PLANE` answer word for word.

## The probe's verdict lines

Run 1:

```
fb_plane: VERDICT plane=refused format=none scanned=untested placed=unknown row=untested taken=unknown later-call=untested around=unknown console=unknown channel=unknown period=0us taken-max=0us call-avg=8206us call-max=16396us calls=2 failed-calls=0 removal=not-answered
```

Run 2:

```
fb_plane: VERDICT plane=refused format=none scanned=untested placed=unknown row=untested taken=unknown later-call=untested around=unknown console=unknown channel=unknown period=0us taken-max=0us call-avg=8206us call-max=16395us calls=2 failed-calls=0 removal=not-answered
```

## The runner's verdict lines

```
board.sh reterminal fb_plane rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=118s measured_on=reTerminal(CM4)
board.sh reterminal fb_plane rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=119s measured_on=reTerminal(CM4)
```

Run 1 first, then run 2. `pass` says that the probe reached its end, also
when the answer is no.

## What the HDMI captures show

The captures are described here, not stored. A run has two holds, not six:
the plane was refused, so the four window holds never started.

| Run | Hold | Captures, in the order taken |
|---|---|---|
| 1 | 1, the framebuffer before the plane | grey, grey, grey, grey |
| 1 | 6, after the removal | grey, grey, grey, grey |
| 2 | 1, the framebuffer before the plane | grey, grey, grey, grey |
| 2 | 6, after the removal | grey, grey, grey, grey |

Each shows one grey rectangle inside a dark border. No green, magenta, white
or purple window appeared.

## What the answer was

- The firmware left the tag code at `0x00000000` (no response bit) and the
  value words as sent, for `RGBX32` and for `XRGB8888`; the removal was not
  answered either (`removal=not-answered`). It did not serve the tag in this
  boot. Why it does not is not known from these runs.
- `call-avg` and `call-max` are the time to that refusal, not the cost of a
  shown frame.
- The framebuffer stayed in the active display list of channel 1 before and
  after.

## Which branch of docs/notes/window-show-without-copy.md follows

A plane is not a way to show a window here, and the tall framebuffer of four
screens was refused before
(`tools/cts/log/2026-12-30-reterminal-display-557bb968-fbpan`). So the Pi
family keeps its copy.

## The board afterwards

Linux came back after both runs (`back_after`), and after run 2
`/boot/firmware` held no `tryboot.txt`, no `yakogl*` file and no
`config-linux.txt`. In both runs Linux printed a warning from its own display
driver (`vc4_hvs.c:1064`, `__vc4_hvs_stop_channel`) while shutting down for
the tryboot, before the image started; those lines are not in the run files.
