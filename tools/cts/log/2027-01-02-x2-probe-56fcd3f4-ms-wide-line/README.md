<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# Wide lines in a 4x renderbuffer, drawn by YakoGL on the Armadillo-X2

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin. Two
development runs (kexec-dev) of `tools/probes/armadillo_x2/ms_wide_line`, the
image built from the commit in `slice.txt`, image sha256
a9d9e7bce60307cb814559eb2c4855d675b5d1e0ffe953feaf8e4a2b3f4f77e3.

## Runner's verdict lines

    board.sh x2 ms_wide_line rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=0 record=594b020e,00000001,00000000 back_after=68s (kexec-dev: a development run, never a row)
    board.sh x2 ms_wide_line rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=0 record=594b020e,00000001,00000000 back_after=66s (kexec-dev: a development run, never a row)

Both consoles are whole (`64 pictures whole, 0 problems`) and, below their
title line, identical.

## Shapes of the 4x pictures

`compare.py`'s words, the same in both runs: `strict` is the rectangle dEQP's
multisample check wants, `axis` the shape of non-strict lines with the width
along the minor axis, `both` a picture that cannot tell them apart. Shape is
the same for the `flat` and the `vary` picture; colour is judged on `vary`.

| Direction | Width | Shape | Colour |
|---|---|---|---|
| horizontal | 1, 5, 10, 16 | both | both |
| vertical | 1, 5, 10, 16 | both | both |
| diagonal | 1 | both | both |
| diagonal | 5, 10, 16 | axis | axis |
| shallow | 1 | both | both |
| shallow | 5 | axis | both |
| shallow | 10, 16 | axis | axis |

No picture is `strict` or `neither`. Each `axis` picture differs from the axis
shape in 0 pixels.

Width 1 diagonal reads `both` by the pixel rule, but its area (34.50) is that
of the axis shape (34.60), not of the strict one (48.93).

## Against NXP's driver

The crc32 of each of the 64 pictures, 4x and 1x, equals the one NXP's driver
gave for the same picture on the same board under Linux (the table in issue
#37760). So both drivers drew the same pictures.

## Files

- `run1.console.txt`, `run2.console.txt`: the image's UART2 output, from its
  first line to its reset. The capture's time stamps, and Linux's and the boot
  loader's lines around it, are left out.
- `run1.compare.txt`, `run2.compare.txt`: the output of `compare.py` on each.
