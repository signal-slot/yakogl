<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# LCDIF flip probe on the Armadillo-X2

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin. Two
development runs (kexec-dev) of `tools/probes/armadillo_x2/lcdif_flip`, the
image built from the commit in `slice.txt` with
`-DCONFIG_LCDIF_FLIP_HOLD_S=10` (default 5), image sha256
c7366e6646bf929ad61f09a2bf5cf53d03d6155db6c96f130f8bda1c217f687f.

## Runner's verdict lines

    board.sh x2 run1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=unread record=594b020e,00000402,00000000 back_after=118s (kexec-dev: a development run, never a row)
    board.sh x2 run2 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=unread record=594b020e,00000402,00000000 back_after=120s (kexec-dev: a development run, never a row)

`verdict=failed` with w1 `00000402` is what the probe's README gives for
`unknown`: the address register reads the last write, so no pair could be
judged from registers and the held pictures decide.

## HDMI capture (NanoKVM, 1920x1080)

A screenshot returns the frame of the previous capture request. Run 1 took one
per `hold` line, so each of its pictures shows the hold before; run 2 took two
per line and the second shows the current hold.

| Held picture | Run 1 | Run 2 |
|---|---|---|
| control: blue alone | blue | blue |
| control: red alone | red | red |
| control: green alone | green | green |
| pair, green written at 0-10 % | green | green |
| pair, 50-60 % | green | green |
| pair, 50-60 % | green | green |
| pair, 70-80 % | green | green |
| pair, 90-100 % | green | green |
| stream (3 captures of it in each run) | green | green |

No capture showed two colours. The pictures are not kept in the tree.

The three controls show their own colour, so the pairs count. By the probe's
README, green is **replaces** and red is **keeps the first**: no picture was
red.

What the pictures do not show:

- A controller that loads the first address and then the second one frame
  later also leaves a held pair green. Only the stream can show that, as red
  frames (by the probe's timing about one frame in four), and six captures of
  it can all miss them.
- The held pairs write the second address down to 200 us before the VSYNC,
  the stream at once or halfway. The 60, 20 and 5 us positions and a VSYNC
  between the steps of the write were not seen.
- The `lost 0` and `late 0` of the verdict line are not measurements: with
  `unknown` the probe runs no judged pair.

## Consoles

`run1.console.txt`, `run2.console.txt`: the image's UART2 output, from its
first line to its reset, read through the farm's serial console (nothing was
sent). Linux's and the boot loader's lines around it are left out.
