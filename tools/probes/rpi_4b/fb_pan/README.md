<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# fb_pan

A probe for the Pi 4 family (Raspberry Pi 4, reTerminal: one `rpi_4b` image).
It answers the two questions change 4 of
`docs/notes/window-show-without-copy.md` asks:

1. Does the firmware grant a framebuffer four screens tall?
2. Does the display block (HVS) show which row is scanned, so that software can
   tell when a pan was taken, and does a later pan replace one not taken yet?

It writes no HVS register. The console is the mini UART only; the screen shows
nothing but the colours.

## Build

From the west workspace, with a checkout of an `origin/main` commit for a board
session:

```sh
west build -p always -b rpi_4b -d build/fb_pan yakogl/tools/probes/rpi_4b/fb_pan -- -DYAKOGL_WERROR=ON
```

## Run

```sh
tools/board.sh [--dry-run] reterminal run build/fb_pan/zephyr/zephyr.bin <logdir> fb_pan
```

`pi4` in place of `reterminal` runs it on the Raspberry Pi 4. The host and the
console come from the environment (`tools/board.sh`, `docs/notes/reterminal-cm4.md`).
The image ends by itself with a `yk-record` line, so no end pattern is needed.
It takes about 40 s for each screen size; then the PM watchdog resets the board
and tryboot returns it to Linux. The watchdog also ends a run that hangs, 180 s
after boot.

## What it does

The first size is 1280x720 (`CONFIG_FB_PAN_WIDTH`, `_HEIGHT`). When the firmware
reports another screen size, everything is repeated at that size. For each size:

1. Ask for four screens; when refused, for three, two, one. Print the grant
   (size, pitch, address) and each refusal.
2. Hold each screen for `CONFIG_FB_PAN_HOLD_S` (6) seconds, for a capture:

   | Screen | First row at 720 | Colour |
   |---|---|---|
   | 0 | 0 | green |
   | 1 | 720 | magenta |
   | 2 | 1440 | white |
   | 3 | 2160 | grey |

   Meanwhile, print each HVS channel's active list and find the list word that
   holds the shown screen's address on every screen. That gives the channel too.
   A word that moves inside the shown screen is the HVS's own fetch address.
3. 24 pans at eight phases of a frame: when the active list, the pointer and the
   fetch address change, and how far that is from a step of the frame counter.
   Steps 4 and 5 run only when these show that the row can be read.
4. A pan every frame, every second and every fourth frame: is each one on the
   screen in the next frame?
5. Two and three pans inside one frame: is an earlier one shown afterwards?

## The verdict

One line, a part for each size, separated by `|`:

```
fb_pan: VERDICT 1280x720 screens=<n>/4 row=<r> taken=<t> later-pan=<l> channel=<c> period=<n>us taken-max=<n>us call-max=<n>us failed-pans=<n> no-answer=<n>
```

| Field | Value | Means |
|---|---|---|
| `screens` | `4/4` | the four-screen framebuffer is granted; less is the largest number granted (with `no-answer` above 0, a larger one may not have been refused) |
| `row` | `readable-by-active-list` | each pan makes another list the active one: the active list's pointer is the scanned screen |
| | `readable-by-fetch-address` | the HVS's fetch address shows the scanned screen |
| | `unproved` | the pointer changes, but nothing shows when it is scanned (it is rewritten in place, or no frame counter moves): count it as not readable |
| | `not-readable` | no list word follows the pan |
| | `untested` | one screen only, or a pan failed |
| `taken` | `at-frame-step` | every pan was taken within an eighth of a period of a frame counter step |
| | `off-frame-step` | not so |
| | `unknown` | the row cannot be read, or a frame step was hidden in a long call |
| `later-pan` | `replaces` | an earlier pan inside the same frame, not taken yet, is never shown |
| | `queues` | it is shown first |
| | `lost` | the last pan is not on the screen six frames later |
| | `call-waits` | two pans never fit in one frame |
| | `taken-at-once` | each pan is on the screen before the next one: none is left to replace |
| | `untested` | fewer than three screens, a row that cannot be read (`unproved`, `not-readable`), or no burst that could be read |
| `channel` | `unknown` | no list word follows the pan, or `row` is `untested` |
| `period`, `taken-max` | `0us` | not measured; `taken-max` only for a readable row |
| `no-answer` | | framebuffer requests that failed without a refusal (a timeout, no mapping) |

For the note's table: `row=readable-...` with `replaces` is its first row,
`readable-...` with `queues` its second, any other `row` its third. The note has no
row for `lost`, `call-waits` and `taken-at-once`: they need a new decision.

`yk-record` says pass when both questions have an answer at the first size,
also when the answer is no (a row that cannot be read answers the second).
Check the capture against the hold lines: the verdict cannot see the screen.

`test/run.sh` runs the measurement on the host against a model display, once for
each kind of answer.
