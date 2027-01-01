<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the tile-status probe, gl_test case 246, arms 0 to 3

Plan #629 item ts-probe-run, issue #1281. Measured on the STM32MP257F-DK
(GCNANOULTRA31_VIP2, GPU core 800 MHz). The design, the arms, the steps and the
page words are in `docs/notes/gc-ts-probe.md`.

**All four arms answer `YES`, with the same page words as the Armadillo-X2.**
The resolve engine (RS) fills a tile-status (TS) buffer on this GPU, and a
resolve through it returns the clear value for the tiles it marks cleared.
Drawing through a TS, a depth TS and sampling through a TS are not in the probe
and stay open.

## What ran

- Commit: origin/main `228d5024` (`228d5024188c...`, in full in `slice.txt`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1.
- One image an arm: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_GC_TS_PROBE=y
  -DCONFIG_GL_TEST_MP2_CASE=246 -DCONFIG_GL_TEST_MP2_TS_PROBE_ARM=<arm>
  -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=60`.
- Run: one session a boot, from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 1 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' --image-name gl_test
  <build>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty).

| arm | console | `zephyr.bin` sha256 | the session's last line |
| --- | --- | --- | --- |
| 0 | `console-arm0.txt` | `eab2ff648256f565707dc702c70e2a5d038972a33c43b7ae668abf2efae63bdf` | `mp2s-session: PASS` |
| 1 | `console-arm1.txt` | `f1b754cfdeb41c4f22a568b0747c63ededf3b51f9883cdc8d3d1ecc75a68a0c0` | `mp2s-session: PASS` |
| 2 | `console-arm2.txt` | `4081fb378b158ce94e242e328b5c411a56f34e8e040bd5d09e92e69217e1f81c` | `mp2s-session: PASS` |
| 3, boot 1 | `console-arm3-boot1.txt` | `4715ffc41b4df13cf4176e55c361a698b160f7502dd34ef9589e95df7d03ae11` | `mp2s-session: FAIL record` |
| 3, boot 2 | `console-arm3-boot2.txt` | the same image | `mp2s-session: PASS` |

Every session, the failed one too, also gave these lines:

```
boot 1: boots left 0, image yes, end yes, linux no
boot 2: boots left -, image no, end no, linux yes
verdict: ok (2 cycle(s))
VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
```

`FAIL record` is not the board's: the session's reader took the console from
the serial server about 800 bytes too early, so the driver's file ended before
Linux's login line (`mp2s-session: no login prompt in raw.log`). The server had
the line. The probe had already ended and the driver had undone its hook. The arm
was repeated once.

The date is the host's (UTC). After the last session the board was in
OpenSTLinux, its U-Boot environment was as before, `/boot` was the same and
`/boot/yakogl` did not exist.

## Outcomes

Steps: 1 set-up, 2 K0 (the control resolve, no TS), 3 K1 (the TS fill), 4 K2
(the resolve through the TS), 5 K3 (the pattern resolve), 6 the readback.

| arm | surface, TS | last step | outcome | first difference | K3 map (expected) |
| --- | --- | --- | --- | --- | --- |
| 0 | TILED, 128B | 6 | `YES` | none | `0x55` (`0x55`) |
| 1 | TILED, 128B, auto-disable | 6 | `YES` | none | `0x55` (`0x55`) |
| 2 | TILED, 256B, compression bits | 6 | `YES` | none | `0x33` (`0x33`) |
| 3, both boots | SUPER_TILED, 128B | 6 | `YES` | none | `0xff` (`0xff`) |

In every boot: 4 kicks completed, 0 fence timeouts, 0 guard dwords changed, the
TS buffer filled whole, K2 4096 of 4096 pixels the clear value, K3 2048 the
clear value and 2048 the surface's, low nibble first.

The page words, arm by arm, are the ones the X2 gave (its words are in the
messages of commits `7968dce02`, arm 0, and `35680be96`, arms 1 to 3):

| arm | page `0xd0` + arm | page `0xd4` + arm | page `0xd8` + arm | X2 |
| --- | --- | --- | --- | --- |
| 0 | `00000404 332d4863 10000000` | `00000155 c8f670c5 08000800` | `ffffffff ff4080bf ffff0000` | equal |
| 1 | `00000414 332d4863 10000000` | `00000155 c8f670c5 08000800` | `ffffffff ff4080bf ffff0000` | equal |
| 2 | `00000424 332d4863 10000000` | `00000133 037b8d2f 08000800` | `ffffffff ff4080bf ffff0000` | equal |
| 3 | `00000434 332d4863 10000000` | `000001ff f2031c5c 08000800` | `ffffffff ff4080bf ffff0000` | equal |

## What it says

- **Fast clear:** the RS fill of the TS buffer works. Arms 0 and 1 show it with
  and without auto-disable. No pixel engine drew into a cleared tile, so a
  fast clear followed by a draw is not shown.
- **Resolve:** an RS resolve reads the TS, from TILED and SUPER_TILED sources,
  with 4 bits for 128 bytes (arms 0, 1, 3) or 256 bytes (arm 2). It went to a
  separate linear buffer; the in-place resolve did not run.
- **Compression:** the resolve word with the compression bits does no harm to a
  cleared tile. No compressed data was written.
- **Sampling through a TS:** not asked. The texture unit never ran.
- **Depth:** not asked. The data is A8R8G8B8 and the registers are the colour
  ones. Arm 3 has the tiling and TS mode an owned depth target would use, and
  cannot tell the super-tile order.
