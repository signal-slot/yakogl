<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# fb_pan on the reTerminal, measured on the reTerminal (CM4)

The probe `tools/probes/rpi_4b/fb_pan`, run twice with
`tools/board.sh reterminal run build/fb_pan/zephyr/zephyr.bin <logdir> fb_pan`.
Not measured on the Raspberry Pi 4. `run1-console.txt` and `run2-console.txt`
hold the image's console lines. The console reached the runner as a file
(`BOARD_UART=file:`), filled from the leased console after each image ended.

## The probe's verdict lines

Run 1:

```
fb_pan: VERDICT 1280x720 screens=3/4 row=readable-by-fetch-address taken=at-frame-step later-pan=replaces channel=1 period=16666us taken-max=17943us call-max=1954us failed-pans=0 no-answer=0 | 1824x984 screens=2/4 row=readable-by-fetch-address taken=unknown later-pan=untested channel=1 period=16666us taken-max=17956us call-max=1872us failed-pans=0 no-answer=0
```

Run 2:

```
fb_pan: VERDICT 1280x720 screens=3/4 row=readable-by-fetch-address taken=at-frame-step later-pan=replaces channel=1 period=16666us taken-max=17942us call-max=1688us failed-pans=0 no-answer=0 | 1824x984 screens=2/4 row=readable-by-fetch-address taken=at-frame-step later-pan=untested channel=1 period=16666us taken-max=17956us call-max=1986us failed-pans=0 no-answer=0
```

## The runner's verdict lines

```
board.sh reterminal fb_pan rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=226s measured_on=reTerminal(CM4)
board.sh reterminal fb_pan rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:APP resets=0 record=594b0201,00000001,00000000,00000000 back_after=163s measured_on=reTerminal(CM4)
```

## What the HDMI captures show

Each capture is one solid colour inside a dark border. The captures are
described here, not stored. The first one or two captures after a pan still
showed an earlier picture, so a colour counts for a hold once it appears.

Run 2, four captures in each hold, in the order taken:

| Size | Hold | Captures |
|---|---|---|
| 1280x720 | screen 0, green | green, green, green, green |
| 1280x720 | screen 1, magenta | green, green, magenta, magenta |
| 1280x720 | screen 2, white | magenta, magenta, white, white |
| 1824x984 | screen 0, green | white, white, green, green |
| 1824x984 | screen 1, magenta | green, green, magenta, magenta |

So each pan of a hold reached the screen. There is no screen 3 at either size.

Run 1 took fewer captures (one, one and two in the holds of 1280x720, two and
three in those of 1824x984) and they lag in the same way: 1280x720 screen 0
green; screen 1 green; screen 2 green then magenta; 1824x984 screen 0 white,
white; screen 1 green, green, magenta. All colours appear in the order of the
holds, but in run 1 several came after their own hold had ended.

## Which branch of docs/notes/window-show-without-copy.md follows

The firmware does not grant four screens: 1280x2880 is refused at 1280x720
(three screens granted), and 1824x3936 and 1824x2952 at 1824x984 (two). In each
refusal the firmware answers 2560 rows in memory. The note's next step for a
refused grant is the firmware's `SET_PLANE` call. The ring of four lent
framebuffer screens cannot be built as designed with these grants.

At 1280x720 the scanned row can be read (from the fetch address) and a later
pan replaces an earlier one. At 1824x984 replacement is untested: it needs
three screens. In run 1 one of its 24 pans was not seen taken, and that run
says `taken=unknown` for this size; run 2 says `at-frame-step`.
