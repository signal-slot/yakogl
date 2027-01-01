<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# fb_pan at 800x600 on the reTerminal, measured on the reTerminal (CM4)

The probe `tools/probes/rpi_4b/fb_pan`, built with
`-DYAKOGL_WERROR=ON -DCONFIG_FB_PAN_WIDTH=800 -DCONFIG_FB_PAN_HEIGHT=600` and
run twice with
`tools/board.sh reterminal run <build>/zephyr/zephyr.bin <logdir> fb_pan`.
Not measured on the Raspberry Pi 4. `run1-console.txt` and `run2-console.txt`
hold the image's console lines. The console reached the runner as a file
(`BOARD_CONSOLE_LOG`), filled from the leased console after each image ended.

## The probe's verdict lines

Run 1:

```
fb_pan: VERDICT 800x600 screens=4/4 row=readable-by-fetch-address taken=at-frame-step later-pan=replaces channel=1 period=16666us taken-max=17942us call-max=2027us failed-pans=0 no-answer=0 | 1824x984 screens=2/4 row=readable-by-fetch-address taken=at-frame-step later-pan=untested channel=1 period=16666us taken-max=17957us call-max=1661us failed-pans=0 no-answer=0
```

Run 2:

```
fb_pan: VERDICT 800x600 screens=4/4 row=readable-by-fetch-address taken=at-frame-step later-pan=replaces channel=1 period=16666us taken-max=17943us call-max=2192us failed-pans=0 no-answer=0 | 1824x984 screens=2/4 row=readable-by-fetch-address taken=at-frame-step later-pan=untested channel=1 period=16666us taken-max=17957us call-max=2019us failed-pans=0 no-answer=0
```

## The runner's verdict lines

```
board.sh reterminal fb_pan rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=164s measured_on=reTerminal(CM4)
board.sh reterminal fb_pan rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=153s measured_on=reTerminal(CM4)
```

## What the console says at 800x600

Both runs agree, except for the longest call.

- Grant: 800x2400 in memory, four screens, at the first request. Pitch 3200
  bytes, size 7680000 bytes.
- When a pan takes effect: at the next frame step, at each of the eight phases
  tried (24 of 24 pans). The active list changes at the step, and the fetch
  address is first seen in the new screen about 1275 us after it. The longest
  time from the call to that point is taken-max, a little over one period.
- A pan every frame, every second and every fourth frame: 0 of 48 missing from
  the next frame, each.
- Two or three pans inside one frame: 16 of 16 bursts replaced, none queued or
  lost.
- Longest pan call, over all pans at this size: 2027 us in run 1, 2192 us in
  run 2.
- Average pan call: not known. The console gives no length for a single call,
  and nothing it prints gives an average. `rpi_fb_counters_get` has the sum and
  the count (`pan_cycles`, `pans`), but the probe does not print them.

The second size, 1824x984, is the screen the firmware reports. It gets two
screens, and 1824x2952 and 1824x3936 are refused with 2560 rows, as in
`2026-12-30-reterminal-display-557bb968-fbpan`. The 2400 rows granted here are
below those 2560.

## What the HDMI captures show

Each capture is one solid colour inside a dark border, with no second colour in
it. In a 1920x1080 capture the colour fills 1312x984 pixels: the firmware
scales the 800x600 screen up and keeps its 4:3 shape. The captures are described
here, not stored. They were taken in the holds of 800x600 only.

| Hold | Run 1, in order | Run 2, in order |
|---|---|---|
| screen 0, green | green, green | green, green |
| screen 1, magenta | green, green | green, green |
| screen 2, white | magenta, magenta | magenta, magenta |
| screen 3, grey | white, white, grey | white, white |

The captures lag: the first two after a pan still show the screen before it, as
in the earlier slice. All four colours appear in the order of the holds in run
1. Run 2 took no third capture in the last hold, so it does not show grey.

## What follows for docs/notes/window-show-without-copy.md

Four screens are granted at 800x600, the scanned row can be read and a later pan
replaces an earlier one. So a ring of four firmware screens, lent to EGL and
flipped by a pan, is possible at this size (the note's change 5, dropped when
1280x720 got only three screens). It needs the framebuffer itself to be
800x600; the board layer's default is 1280x720, where four are refused.
