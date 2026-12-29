<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK first light: gl_test case 266, U-Boot one-shot over the serial console, at 9c390ea8

Plan #598 item first-light, issue #7 (ROADMAP stage 5, "More boards"). The
board is the NXP i.MX 8M Nano EVK (8MNANOD4-EVK; U-Boot reports "NXP
i.MX8MNano Quad Rev1.0 A53 at 1200 MHz", "DRAM: 2 GiB"), running NXP's demo
image from its eMMC (U-Boot `2026.04-lf_v2026.04+g6eeef838dac+p0`, BL31
`v2.14.1(release):lf-6.18.20-2.0.0-rc1-5-g0779f89a5`). The farm reaches it
through its serial console only. **Boot form `uboot-loady`**: the runner
rebooted NXP's Linux, stopped U-Boot's autoboot, sent the image into RAM with
`loady`, checked its size and CRC-32, and started it with `go`. Nothing was
written to the board's storage, and U-Boot's environment stayed its built-in
default. The image's reset brought NXP's Linux back by itself. Run: 2026-12-25,
20:59 to 21:09 UTC.

## What ran, against what

- Commit `9c390ea8` (`9c390ea8e1fa732b0d4f80406913305f72f4dc5e`), origin/main's
  tip at the session's start. The image was built from a clean checkout of
  exactly that commit.
- Image: gl_test, case 266 (`offscreen800`) alone:
  `west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/gl_test
  -- -DZEPHYR_MODULES=<zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DEXTRA_CONF_FILE=boards/imx8mp.conf -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n
  -DCONFIG_GC_COMMON_PANEL_CONSOLE=n -DCONFIG_UART_CONSOLE=y
  -DCONFIG_YAKOGL_VIVANTE_IMX8MN=y -DCONFIG_GC_GL_TEST_CASE=266
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`. This is the `driver/boards/check.rows`
  imx8m_nano_evk row plus the 8M Nano profile, the case and the
  watchdog arm that the runner requires. Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1.
  - `zephyr.bin` sha256
    `edc9af4ba1a0e126b0f29fd1d39fcf675bcc7682343428f86622431c6434e9b8`,
    3278640 bytes, CRC-32 `e07616bb`. Build stamp `2026-12-25T20:47:05Z`.
  - Watchdog marker `board: watchdog armed`: one hit.
- Console: the board's UART2 (A53 console). Line settings, read with
  `serial_status`: 115200 baud, 8 data bits, no parity, 1 stop bit, through
  the adapter's RFC 2217 port, set by the adapter.
- Commands: `tools/board.sh imx8mn status` (`state=login`), then twice
  `tools/board.sh imx8mn run <zephyr.bin> records/imx8mn first-light-c266`
  with `BOARD_UART` set to the lease's bridge.
  - The first run left the bridge's
    transfer bound at the runner's own estimate (size / 9000 + 120 = 484 s).
    YMODEM ran out of it at block 2933 of 3202, and the runner typed `boot`
    instead of `go`.
  - The second run raised the bound to 780 s. This was a local, uncommitted
    edit of `tools/board/imx8mn.sh` (`IMX8MN_XFER_BOUND`), reverted after the
    session, with `BOARD_BUILD_ID` set to the clean build's describe. The
    transfer took 539 s (3202 blocks, about 168 ms a block: YMODEM's
    stop-and-wait over the network bridge, against the 89 ms a 1029-byte
    block takes at 115200 baud).

## The runner's verdict lines

```
board.sh imx8mn first-light-c266 rc=4 verdict=load_failed boot=uboot-loady row boot_verdict=load_failed result=none resets=absent record=absent back_after=510s
board.sh imx8mn first-light-c266 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b0103,010aff05,00000000,00000000 back_after=568s
```

- The first line is the transfer bound running out. Nothing ran, and NXP's
  Linux came back.
- The second line is the result. `boot_verdict=done`: the phases were
  `console_open, state, typed, reboot_typed, autoboot_seen, prompt,
  loady_ready, ymodem_sent, size_ok, crc_ok, go, reset_seen, linux_back`.
  The image booted, armed WDOG1, ran its case, wrote its record and reset the
  SoC within a second of the `go`. Linux was back 568 s after the reboot.
  `verdict=failed` is the CASE record: `case 266 check 255 status 5 (no device)`.

## Result

```
I: gc_gl_test: case 266 on the GC7000UL
E: gc_gl_test: FAIL the GPU device did not initialise
yk-record: 594b0103 010aff05 00000000 00000000
```

**Case 266 gave no result: the GPU was never powered.** The board's `gpu`
node on main has no `gpc`/`ccm` ranges, so the driver calls
`gc_board_power_on()`. On main that is the weak default, which returns
`-ENOTSUP` (`driver/drivers/gpu/gpu_vivante_gc_rust.c`;
`imx8m_nano_evk_mimx8mn6_a53.dts` says so). So this image did not read the
GPU's identity registers, and printed no `gl_test: offscreen800: compared ...`
summary. `cases.tsv` holds case 266 as `NoResult`.

## Also run in this session: a diagnostic image, not this slice's result

A second image was built from the same commit plus one local, uncommitted
C file. That file was a strong `gc_board_power_on()` doing the GPUMIX
power-up of the soc-power item's `soc::imx8mn::gpu_power` (branch commit
`9666d60b4`, not on main): four CCM roots, CCGR87 and CCGR79, the GPUMIX PGC
power-up and the two ADB400 handshakes. The SRC pulse was left out. Its image
sha256 begins `75dca7070d530a98`. Because the image is not a commit, no case
of it is in `cases.tsv`. Its lines are the evidence for the
follow-up work:

```
diag-power: GPUMIX PGC SR 0x00000000 PUP 0x00000000 HSK 0x02f7ffff MAP 0x0000ffff
diag-power: GPUMIX on, handshake acked (HSK 0x2af7ffff)
I: identity 0x14010000: GC7000 rev 0x6203 product 0x70003 customer 0x4 eco 0 (built 20180816 09364500)
I: registers say: features 0xe0687ca5 minor0 0xc9799eff minor1 0xfefbfadb
W: GC7000 rev 0x6203 product 0x70003 is not in the hardware database
I: registers: MMU v2 secure AHB no, 0 shader cores, 0 pixel pipe(s)
E: fence 1 did not complete in 2000 ms (completed 0)
gl_test: offscreen800: compared clear 387925, texture 39137, colour 41737, mask 153736 px, not compared 17465 px, worst channel difference 255
gl_test: case 266 offscreen800: FAIL
board.sh imx8mn diag-power-c266 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,010a0402,00097fc7,00000000 back_after=915s
```

What these lines show:

- With GPUMIX on, the identity registers read model 0x7000 (GC7000),
  revision 0x6203, product 0x70003, eco 0, customer 0x4. These are the words
  the pre-study read under NXP's Linux.
- The kernel driver's hardware database has no row for revision 0x6203.
- The first kick's fence never completed. The front end consumed every
  submitted command and sat in its idle loop, with no interrupt. offscreen800
  read back all zero (0x97fc7 = 622535 px off, 17465 px = 2.7 % not compared).
- WDOG1, armed by the image, reset the SoC 60 s after its 300 s feeding bound
  ended (`gc_wdog_arm: feeding bound of 300 s over`).

## Files

- `slice.txt`.
- `cases.tsv`, written by hand because the case never printed a `gl_test:
  case` line. `python3 -I tools/cts/slices.py check` exits 0.
- `console.txt`: the case-266 run's console, from U-Boot SPL after the reboot
  to U-Boot SPL after the image's reset. Host timestamps are UTC. Escape
  sequences and the YMODEM reply bytes were removed.
- The runner's records (`records/imx8mn/20261225-2050-first-light-c266-edc9af4b`,
  `20261225-2059-first-light-c266-edc9af4b`,
  `20261225-2110-diag-power-c266-75dca707`) stay out of the tree.
