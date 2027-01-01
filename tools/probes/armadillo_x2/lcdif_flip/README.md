<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# lcdif_flip

Answers one question on the Armadillo-X2: does a buffer address written to the
LCDIFv3 while `SHADOW_LOAD_EN` is still set replace the pending one? The flip
without a wait in `docs/notes/window-show-without-copy.md` ("The X2's flip and
busy answer") rests on it. The display driver is not changed.

## What it does

1. Brings the display up with the existing driver and fills three
   screen-sized buffers: blue, red, green.
2. Measures the frame, and what a read of the address register means: the
   address being scanned, or only the last write. The manual does not say.
3. If it is the scanned address: from blue, makes red pending, writes green
   before the VSYNC with the steps of the note, and reads which one the next
   frame scans and whether it stays for two more. 56 positions in the frame
   (the first write at each eighth; the second at once, halfway, or 1000, 200,
   60, 20, 5 us before the VSYNC), 12 rounds.
4. Prints the verdict line and stores the record.
5. Holds pictures for the HDMI capture: each colour alone, five pairs, then a
   stream of pairs. This does not depend on the registers.
6. Runs the four late arms: a pair in every frame, red pending from a quarter
   of the frame on, green written 200, 60, 20 or 5 us before the VSYNC. First
   it measures where the controller's VSYNC flag rises against the clear of
   `SHADOW_LOAD_EN`.

## Build

From the checkout. A board image is built from an `origin/main` commit.

```sh
export $(tools/cts/deps-env.sh imx8mp)
. "$ZEPHYR_VENV/bin/activate"
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
west build -p always -d build/lcdif_flip -b armadillo_x2/mimx8ml8/a53 \
    tools/probes/armadillo_x2/lcdif_flip -- \
    "-DZEPHYR_MODULES=$(tools/cts/zephyr-modules.sh $ZEPHYR_WS)" \
    -DYAKOGL_DIR=$PWD -DYAKOGL_WERROR=ON
```

## Run

```sh
tools/board.sh --dry-run x2 run build/lcdif_flip/zephyr/zephyr.bin <logdir> lcdif_flip
tools/board.sh x2 run build/lcdif_flip/zephyr/zephyr.bin <logdir> lcdif_flip
```

With the default options the probe takes up to about three minutes and then
resets the board. Capture the console (`BOARD_UART` or `X2_CONSOLE_LOG`): the verdict line
is there. Take one screenshot of the HDMI output after each `hold` line (5 s
each) and several during `stream` (10 s) and after each `hold late` line (10 s).
A NanoKVM screenshot is the frame of the request before it: drop the first one
after each line.
Options: `-DCONFIG_LCDIF_FLIP_REPEATS=`, `_HOLD_S=`, `_STREAM_S=`, `_LATE_S=`.

## Reading it

```
lcdif_flip: verdict: replaces (replaced N kept N other N; raced N, of them lost N; skipped N; queued N late N)
```

| Verdict | Meaning | Record w1 |
|---|---|---|
| `replaces` | every judged pair showed the second address | `00000101` |
| `keeps the first` | every judged pair showed the first (`queued`: the second came one frame later) | `00000201` |
| `mixed` | anything else, a lost raced pair included; the ten lines before it say where in the frame | `00000301` |
| `unknown` | the address register does not read the scanned address, so no pair was run or judged | `00000402` |

- `raced`: the VSYNC fell between the steps of the second write. Either
  address may then be shown first, but the second must follow; `lost` counts
  those where it did not.
- `skipped`: the first address was already taken when the second was due.
- `late`: `SHADOW_LOAD_EN` stayed set past the VSYNC.
- Record w2 is replaced (bits 0-11), kept (12-23), other (24-31, at most 255).
  w1 `00001002` is a failed setup, `00001102` a display without frames.

`unknown` ends the run as a failure (`verdict=failed` from `tools/board.sh`)
because the registers gave no answer. The run is still good: judge the
pictures. They count only when the three `hold control` pictures show their own
colour. Then a pair's green means replaces, red keeps the first, blue neither;
two colours in one picture mean a torn frame. In the stream any red means that
a first address was shown.

### The late arms

```
lcdif_flip: late: frame N ns; the VSYNC flag rises N to N ns after SHADOW_LOAD_EN clears
lcdif_flip: late 20 us: begin, N pairs, one a frame: red pending, green written 20 us before the VSYNC
lcdif_flip: hold late 20 us: for about 10 s the screen must be green, red = the older address was loaded
lcdif_flip: late 20 us: result: written N / N / N us before the VSYNC (smallest / middle / largest of N); split N raced N skipped N
lcdif_flip: late 20 us: the registers do not tell the loaded address, the picture decides
```

"The VSYNC" in these lines is the moment `SHADOW_LOAD_EN` is seen clear, which
is what the display driver goes by. The time of the write is taken after the
read that follows it, so the write was in by then. Both times are good to about
one register access.

- `split`: the write was in before the VSYNC, but `SHADOW_LOAD_EN` was set
  again after it. Counted in the result like any other pair.
- `raced`: the VSYNC fell between the looks before and after the write.
- `skipped`: red was already taken when green was due.

The picture decides unless the address register reads the scanned address. Only
then does the last line give a count instead: `the older address was scanned
after N of N`. No other register of the LCDIFv3 gives the loaded address.

Every frame is one pair, so the share of red pictures is the share of pairs
that loaded late; if the controller always takes the address earlier than the
arm writes it, every picture is red. A raced or skipped pair may also show red,
for one frame, and rightly: the busy answer then counts red as shown. Red
counts as a late load only when its share is clearly above (raced + skipped) /
pairs. An arm where that share is large says nothing; neither does one without
timed pairs.

What an arm means for the ring of buffers:

- **Green in all four arms:** a replaced address is never scanned. The busy
  answer holds two buffers, shown and pending, and the ring of four is enough.
- **Red in an arm:** the controller had already taken the older address when
  the new one was written that close to the VSYNC. The replaced buffer is on
  the screen for one more frame, so the busy answer must count one more buffer
  as held, and the ring needs a **fifth buffer**. The smallest lead of the arms
  that stayed green bounds how early the address is taken.

## Host tests

`flip_trial_selftest.sh` runs the pairs and the verdict, and
`late_lead_selftest.sh` the late arms and their timing arithmetic, both on the
model of the controller in `test/lcdif_model.h`.
