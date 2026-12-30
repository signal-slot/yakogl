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

With the default options the probe takes about two minutes and then resets the
board. Capture the console (`BOARD_UART` or `X2_CONSOLE_LOG`): the verdict line
is there. Take one screenshot of the HDMI output after each `hold` line (5 s
each) and several during `stream` (10 s).
Options: `-DCONFIG_LCDIF_FLIP_REPEATS=`, `_HOLD_S=`, `_STREAM_S=`.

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

The host test of the logic, on a model of the controller, is
`flip_trial_selftest.sh`.
