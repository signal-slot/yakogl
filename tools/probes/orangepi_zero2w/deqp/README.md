<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP-GLES2 on the Orange Pi Zero 2W

One image of `driver/samples/zephyr/deqp`, one command on the host for the
whole tree. The board has no UART, so a result comes back as every other run's
does ([`../noua/README.md`](../noua/README.md)): Linux arms one start of the
image, the image runs a row of cases and is reset, and Linux reads the console
the image left in RAM.

## How a row works

- **The row.** `opi_deqp.py` takes the first cases of
  `tools/cts/gles2-mustpass.txt` that have no result yet and writes their names into
  the image's case slot (`tools/cts/mp2-deqp-slot.py`'s format, 128 KiB). It asks for
  as many as the console's zone in RAM holds when they pass (`batch()`). Nothing is
  built between two rows.
- **The record.** The image prints two short lines a case
  (`driver/samples/zephyr/deqp/src/deqp_log.c`, `DEQP_ROW_RECORD`): `@12
  <hash>` when the case begins, `=Pass 135` with the milliseconds when it has its
  result, and 48 characters of dEQP's message when it did not pass. The hash is
  of the case's name. The host finds the name by it, so a lost line never moves
  a result to another case. dEQP's own two lines a case are not printed.
- **The console's zone** loses its middle when it runs over, so the image does not
  let it: one case may print 4 KiB, the rest is dropped and counted, and the row
  ends while 8 KiB are free. Should the console lack records all the same, the cases
  without a result run again; none of them is given one.
- **A loss of GPU work** stands in the record of the case that had it
  (`lost=<n>`; `GPU work lost during this case` in the result, also of a case that
  passed). At a case's end the image waits for the GPU and makes the one read the
  GL library withholds after a loss, so the next case begins clean.
- **The memory a row needed.** At its end the image prints the high-water marks
  of the GPU memory and the C heap and how far the GPU wrote into the tiler heap;
  `run` shows the line after each row. The C heap's is as of the last case that
  ended.
- **The end of a row.** In order of how the host reads it:

  | What happened | The case that ran | The others |
  |---|---|---|
  | The row ran to its end | its result | a case dEQP did not run: `NoResult` |
  | The console's zone was full | has its result | go into the next row |
  | The image's half hour was over | goes into the next row | go into the next row |
  | One case took more than two minutes | `Timeout` | go into the next row |
  | A fatal error, or the watchdog's reset | `Crash`, with the reason | go into the next row |
  | The GPU did not come back from its restarts | has its result | go into the next row |
  | The board lost its power, or the RAM its content | unknown: the next row takes a quarter of the cases, until the case is alone in a row; then `Crash` | go into the next row |

- **The watchdog.** The image's half hour and a case's two minutes are
  `boards/orangepi_zero2w.conf`'s of the sample. A thread feeds the watchdog in
  between: dEQP's own rendering on the CPU may take longer than the watchdog's
  16 s (`src/zero2w_board.c`).

## Build

Stage 1 is dEQP's libraries, stage 2 the image, as for every board
(`driver/samples/zephyr/deqp/README.md`):

```sh
export ZEPHYR_MODULES="$(tools/cts/zephyr-modules.sh <workspace>)"
BOARD=orangepi_zero2w WORK=$PWD/build/deqp-zero2w tools/cts/cts-build-zephyr.sh
west build -b orangepi_zero2w driver/samples/zephyr/deqp -d build/z/opi_deqp -- \
	-DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
	-DDEQP_SRC=$PWD/build/deqp-zero2w/cts -DDEQP_BUILD=$PWD/build/deqp-zero2w/build
```

## Run

After steps 1 to 14 of the board session in `../noua/README.md`. `$BOARD` is the
ssh name of the board as root; the directory is on the host, under `records/`.

```sh
D=tools/probes/orangepi_zero2w/deqp
S=records/opi/deqp-$(date +%F)
# first a small group and a group of shaders, then the tree
python3 $D/opi_deqp.py run $S --image build/z/opi_deqp/zephyr/zephyr.bin --only 'dEQP-GLES2.functional.color_clear.*'
python3 $D/opi_deqp.py run $S --image build/z/opi_deqp/zephyr/zephyr.bin --only 'dEQP-GLES2.functional.shaders.swizzles.*'
python3 $D/opi_deqp.py run $S --image build/z/opi_deqp/zephyr/zephyr.bin
python3 $D/opi_deqp.py status $S   # the cases that did not pass, and the count of each status
```

`status` lists a case that passed with a loss, too. A row's line says how many
of its cases run again, and why; while the board is away, a line a minute says what
`run` waits for. `run` can be stopped and started again at any time: it collects the row that was
on the board and goes on with the cases that are left. It ends with exit status 0
when every case has a result and with 3 when the board needs a hand; the message
says what. After a power cycle the same command goes on.

`opi_deqp.py slice <dir> tools/cts/log/<date>-zero2w-gles2-<sha8> --commit <sha> --date <date>`
makes the slice that goes into the tree (`tools/cts/log/README.md`).

Host check: `python3 tools/probes/orangepi_zero2w/deqp/opi_deqp_selftest.py`.
