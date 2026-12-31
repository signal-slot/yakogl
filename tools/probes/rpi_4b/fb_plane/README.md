<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# fb_plane

A probe for the Pi 4 family (Raspberry Pi 4, reTerminal: one `rpi_4b` image).
It asks whether the firmware shows a buffer in our own memory as a plane: the
mailbox call `SET_PLANE` (0x00048015), the route
`docs/notes/window-show-without-copy.md` names for a firmware that refuses a
framebuffer four screens tall (`../fb_pan`). It answers:

1. Is a plane accepted for a 32-bit linear buffer in carve-out memory, with a
   stride wider than the window, at an offset on the screen?
2. Does the display block (HVS) read it from that address?
3. When is another address taken, and does a later call replace a pending one?
4. How long does the call take?
5. Does the framebuffer come back when the plane is removed?

It writes no HVS register. The console is the mini UART only; the screen shows
nothing but the colours.

## Build

From the west workspace, with a checkout of an `origin/main` commit for a board
session:

```sh
west build -p always -b rpi_4b -d build/fb_plane yakogl/tools/probes/rpi_4b/fb_plane -- -DYAKOGL_WERROR=ON
```

## Run

```sh
tools/board.sh [--dry-run] reterminal run build/fb_plane/zephyr/zephyr.bin <logdir> fb_plane
```

`pi4` in place of `reterminal` runs it on the Raspberry Pi 4. The host and the
console come from the environment (`tools/board.sh`, `docs/notes/reterminal-cm4.md`).
The image ends by itself with a `yk-record` line, so no end pattern is needed.
The holds take about 50 s and the measurement about 10 s more; then the PM
watchdog resets the board and tryboot returns it to Linux. The plane is removed
on every way out. Slow calls stop the measurement 40 s after the holds' time,
and the watchdog ends a run that hangs, 190 s after boot.

## What it does

The framebuffer is 1280x720 and grey (`CONFIG_FB_PLANE_WIDTH`, `_HEIGHT`). The
window is 800x600 with a stride of 4096 bytes (1024 pixels), its top left corner
at 240,60 of the display (`CONFIG_FB_PLANE_X`, `_Y`). Its four buffers are a
static of the image, as the V3D's carve-out is. The pixels between the window's
edge and the stride are black.

Each hold lasts `CONFIG_FB_PLANE_HOLD_S` (8) seconds and prints a `holding` line
at its start. Take at least four captures in each and go by the last ones: on
the reTerminal's capture the first one or two after a change are old.

| Hold | The screen should show |
|---|---|
| 1 | grey |
| 2 to 5 | a green, a magenta, a white, a purple window on grey |
| 6, after the removal | grey |

Black stripes or a slanted edge in the window mean the stride was not used.
Black around the window means the framebuffer is not shown beside the plane.

During holds 2 to 5 it finds the list word that holds each buffer's address, and
one that moves inside each buffer: the HVS's own fetch address. Then:

- 24 calls at eight phases of a frame: when the active list and the fetch
  address change, against the steps of the frame counter;
- a call every frame, every second and every fourth frame: is each buffer on
  the screen in the next frame?
- two and three calls inside one frame: is an earlier one shown afterwards?

The first call is made with the format `RGBX32` and, when that is refused or no
list holds the address, with `XRGB8888`.

## The verdict

One line:

```
fb_plane: VERDICT plane=<p> format=<f> scanned=<s> placed=<w>:<W>x<H>+<X>+<Y>/<pitch> row=<r> taken=<t> later-call=<l> around=<a> console=<c> channel=<n> period=<n>us taken-max=<n>us call-avg=<n>us call-max=<n>us calls=<n> failed-calls=<n> removal=<m>
```

| Field | Value | Means for the design |
|---|---|---|
| `plane` | `accepted` | the firmware answered the call; whether it did anything is `scanned` |
| | `refused` | no plane this way: the window copy stays |
| | `no-answer` | the mailbox timed out: says nothing, run again |
| | `untested` | no framebuffer or no mailbox: run again |
| `scanned` | `fetched` | the HVS reads the plane from our buffer: a window can be shown without a copy |
| | `listed` | the active list holds our address, but no word shows it being read: go by the captures |
| | `not-seen` | no list holds our address: the call is ignored, or the firmware shows a copy of its own (the captures tell). Either way it does not remove the copy |
| | `untested` | no plane was accepted |
| `placed` | `as-asked` | size, place and stride in the HVS are the ones asked: any window buffer can be shown as it is |
| | `changed` | they are not: compare the numbers. A moved place is a border the firmware adds; another stride rules the buffers out |
| | `unknown` | the list's entry was not read |
| `row` | `readable-by-active-list` | each call makes another list the active one: `display_busy` can answer from it |
| | `readable-by-fetch-address` | `display_busy` can answer from the fetch address |
| | `unproved` | the pointer changes, but nothing shows when it is scanned: count it as not readable |
| | `not-readable` | the pointer does not follow the calls. For both, no buffer is ever known to be free: the copy stays |
| | `untested` | nothing to read (`scanned=not-seen` or no plane), or a call failed in the holds |
| `taken` | `at-frame-step` | every address was taken within an eighth of a period of a frame counter step: no tearing, and the counter can serve as the vblank source |
| | `off-frame-step` | not so: a switch may tear |
| | `unknown` | not readable, or a frame step was hidden in a long call |
| `later-call` | `replaces` | an earlier call not taken yet is never shown: a ring of four buffers never waits |
| | `queues` | it is shown first: call only when the last one was taken |
| | `lost` | the last call is not on the screen six frames later: the same rule, as a call while one is pending is dropped |
| | `call-waits` | two calls never fit in one frame: the call itself paces, and costs the CPU `call-avg` |
| | `taken-at-once` | each is on the screen before the next one: none is left to replace |
| | `untested` | not readable, a call failed, or no burst that could be read |
| `around` | `kept` | the framebuffer is still in the list beside the plane |
| | `dropped` | it is not while the plane is shown |
| | `unknown` | it was in no list before the plane either |
| `console` | `comes-back` | the plane left the list and the framebuffer is in it: releasing the window is one call |
| | `still-covered` | the plane is still in the list after three removals: a released buffer stays scanned |
| | `lost` | the plane left, the framebuffer did not come back: it must be asked for again |
| | `unknown` | the lists cannot tell: go by the last hold's captures |
| `channel` | `unknown` | no list held the plane |
| `period`, `taken-max` | `0us` | not measured; `taken-max` counts from the call's start |
| `call-avg`, `call-max` | | from the request to the firmware's answer, over all calls but the removal: what each shown frame costs |
| `failed-calls` | above 0 | a call failed, or the time ran out, after the first one was accepted; the later answers are missing |
| `removal` | `not-answered` | the firmware did not answer the removal; the reset takes the plane off |

The place is in pixels of the display's mode. The framebuffer is not: the
firmware may enlarge its 1280x720 to the screen, and the plane is not enlarged
with it. Compare the captures before choosing a window's place and size.

`yk-record` says pass when every question has an answer, also when the answer is
no. The verdict cannot see the screen: check the captures against the holds.

## The message

The layout is taken from Raspberry Pi's Linux 6.12.123 (`raspberrypi/linux`,
branch `rpi-6.12.y`), `drivers/gpu/drm/vc4/vc4_firmware_kms.c`, last changed by
`f385221f4cb5`; no code is copied. The tag's value is 60 bytes, little-endian:

| Byte | Field | Here |
|---|---|---|
| 0 | display ID | what `GET_DISPLAY_ID` (0x00040016) says of display 0 |
| 1 | plane ID, eight for each display | 1 |
| 2 | image format (`vc_image_types.h`) | 49 (`RGBX32`) or 44 (`XRGB8888`) |
| 3 | layer, signed; the framebuffer is on -127 | 1 |
| 4, 6 | width, height, 16 bits | 800, 600 |
| 8, 10 | pitch in bytes, vertical pitch, 16 bits | 4096, 0 as in Linux |
| 12 to 27 | source x, y, width, height, 16.16 | 0, 0, 800, 600 |
| 28 to 35 | place x, y, width, height, 16 bits | 240, 60, 800, 600 |
| 36 to 39 | alpha, memory planes, V before U, colour encoding | 255, 1, 0, 0 |
| 40 to 55 | four bus addresses | the buffer at 0xc0000000, 0, 0, 0 |
| 56 | transform | 0 |

The removal is the same tag with the display and plane ID and all else 0. Linux
looks at no word of the answer. The probe prints the first answer whole and
takes the tag's response bit as the acceptance.

`test/run.sh` runs the measurement on the host against a model of the firmware
and the display block, once for each kind of answer.
