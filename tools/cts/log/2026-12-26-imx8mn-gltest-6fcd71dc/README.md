<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: GPU powered by our image, gl_test case 266, U-Boot one-shot, at 6fcd71dc

Plan #598 item first-light2, issue #7 (ROADMAP stage 5, "More boards"). The
board is the NXP i.MX 8M Nano EVK (8MNANOD4-EVK; U-Boot reports "NXP
i.MX8MNano Quad Rev1.0 A53 at 1200 MHz", "DRAM: 2 GiB"). It runs NXP's demo
image from its eMMC (U-Boot `2026.04-lf_v2026.04+g6eeef838dac+p0`, BL31
`v2.14.1(release):lf-6.18.20-2.0.0-rc1-5-g0779f89a5`). The farm reaches it
through its serial console only (UART2, 115200 8N1, through the adapter's raw
TCP bridge).

**Boot form `uboot-loady`**: the runner rebooted NXP's Linux, stopped U-Boot's
autoboot, sent the image into RAM with `loady`, checked its size and CRC-32,
and started it with `go`. Nothing was written to the board's storage, and
U-Boot's environment stayed its built-in default. After the image reset the
SoC, NXP's Linux came back by itself. Run: 2026-12-26, 21:59 to 22:43 UTC.

## What ran, against what

- Commit `6fcd71dc` (`6fcd71dced774f96f9b2dc266f4eaf117f4b2907`), origin/main's
  tip when the session started. It holds the GPU power-up (gc-power-imx8mn),
  the hardware database row for revision 0x6203 (gc-hwdb-6203), the
  module clock gating workaround (gc-clockgate-6203) and the fence-timeout
  diagnostics (gc-fence-diag). Both images were built from that clean
  checkout. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1.
- `tools/cts/board-stage.sh imx8mn common` built the gl_test image
  `$IMX8MP_OUT/imx8mn/gltest-6fcd71dc`. This is the sweep configuration of
  `imx8mp-gltest-build.sh`, cases 0..47, so it does not contain case 266.
  `zephyr.bin` is 3311408 bytes, sha256
  `0306956d55237df7ffbc65d4c79e5f45e698510a69737ef8447037b7993c5806`.
  The glmark2 image of the same stage failed to link: the glmark2 sample has
  no imx8m_nano_evk board conf yet (`board_watchdog_feed`, `board_window`,
  `board_gpu_resets` and `board_finish` are undefined; item
  glmark2-imx8mn-conf).
- The case 266 image was built with the configuration of the first-light
  slice `2026-12-25-imx8mn-gltest-9c390ea8`:
  `west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/gl_test
  -- -DZEPHYR_MODULES=<zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DEXTRA_CONF_FILE=boards/imx8mp.conf <IMX8MN_ARGS of imx8mp-env.sh>
  -DCONFIG_GC_GL_TEST_CASE=266 -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`.
  `CONFIG_YAKOGL_IMX8MN_GPU_SRC_RESET=y` is the default, so the SRC pulse is in.
  `zephyr.bin` is 3307312 bytes, sha256
  `1d554594fcd3d51f6d6fb88e945a05779dc67446ca8ae37a9273c3c490e1da57`,
  CRC-32 `d1af4a10`, build stamp `2026-12-26T21:55:45Z`.
  `tools/imx8mn-image-preflight.py` printed PASS (footprint 35258368).
- Commands, with `BOARD_UART` set to the lease's bridge:
  `tools/board.sh imx8mn run <zephyr.bin> records/imx8mn <name>`.
  - `first-light2-c266`: the transfer bound (size / 9000 + 120 = 487 s) ran
    out at block 2954 of 3230. The runner typed `boot` and NXP's Linux came
    back. A first start of the same command was stopped by the session
    before it reached U-Boot (it had typed `root` at the login only).
  - `first-light2-c266b`: the result. For this run the bound was 900 s. That
    was a local, uncommitted edit of `tools/board/imx8mn.sh`, reverted after
    the session, with `BOARD_BUILD_ID=6fcd71dce`. The transfer took 527 s (3230 blocks).
  - `first-light2-sweep0`: the common image. U-Boot cancelled the YMODEM
    transfer at block 68, and NXP's Linux came back.
  - `first-light2-sweep0b`: the common image again. It booted, and ran no
    case (below).

## The runner's verdict lines

```
board.sh imx8mn first-light2-c266 rc=4 verdict=load_failed boot=uboot-loady row boot_verdict=load_failed result=none resets=absent record=absent back_after=513s
board.sh imx8mn first-light2-c266b rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,010aff01,00000006,00000000 back_after=557s
board.sh imx8mn first-light2-sweep0 rc=4 verdict=load_failed boot=uboot-loady row boot_verdict=load_failed result=none resets=absent record=absent back_after=145s
board.sh imx8mn first-light2-sweep0b rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:SWEEP resets=0 record=594b07ff,00000000,0000ff00,00000000 back_after=558s
```

## Result (console.txt)

The GPU was powered by our image, the identity was read and found in the
database, the first fence and every fence after it completed, and case 266
passed:

```
gc_power: imx8mn gpu at 0x38000000, ccm 0x30380000, gpc 0x303a0000, src pulsed
gc_power: step 1 roots
gc_power: step 2 gates
gc_power: step 3 gpumix
gc_power: step 4 src reset
gc_power: step 5 handshake
gc_power: GPC: gpumix on
gc_power: step 6 settle
gc_power: imx8mn gpu power: roots 0xf gates 0x3 was_down 0x0 adb_no_ack false reset true
gc_power: imx8mn power-up rc=0
I: identity 0x14010000: GC7000 rev 0x6203 product 0x70003 customer 0x4 eco 0 (built 20180816 09364500)
I: registers say: features 0xe0687ca5 minor0 0xc9799eff minor1 0xfefbfadb
I: database: MMU v2 secure AHB yes, 2 shader cores, 1 pixel pipe(s)
I: GC7000 bring-up milestone 1 complete (Rust; core clock 600000000 Hz, carveout 0x80000000+128M)
I: fe: running the idle loop at 0x80044000 (WAIT 18310 cycles)
I: render service up: 30 events, pool 130688 KiB free
gl_test: offscreen800: compared clear 387925, texture 39137, colour 41737, mask 153736 px, not compared 17465 px, worst channel difference 1
gl_test:   offscreen800: pixels off     = 0x00000000  want 0x00000000  ok  [check 4]
gl_test: case 266 offscreen800: PASS
yk-record: 594b010e 010aff01 00000006 00000000
I: gc_gl_test: PASS
```

- No `fence ... did not complete` line and no stall dump: the fence that
  never completed in the first-light diagnostic image completes now. So this
  run has no new `sec:`/`irq:` diagnostic lines to show.
- The 800x800 offscreen render read back with 0 pixels off its reference
  (worst channel difference 1). All four regions were compared.
- `AHB_CONTROL (0x3a8)` reads `0xdeaddeac`, the interconnect's pattern for an
  address no slave decodes. The database row says `secure AHB yes`, and the
  driver wrote the non-secure grant alone. The case passed either way.
- The image prints no PM_MODULE_CONTROLS read-back, so this console does not
  show the clock gating workaround's effect.

## The common gl_test image ran no case (sweep.console.txt)

```
I: gc_gl_test: case 7 on the GC7000UL, skipping 25,26,39
I: gc_gl_test: list -513, 0 cases
gl_test: all: 0 of 0 cases failed (0 passed; 0 timed out; ...)
I: gc_gl_test: PASS
```

`tools/board.sh imx8mn run` gives the image no selector, so
`gc_result_selector()` returns -1. The sweep in
`driver/samples/zephyr/gl_test/src/main_imx8mp.c` then tests
`only >= GC_RESULT_SWEEP_SEL_LIST`, where the macro is `0x200u`
(`yakogl_record.h`). The comparison is unsigned and so true for -1: the
image takes list -513, runs 0 cases, and reports PASS. This run is therefore
no gl_test result, and none of its cases is in `cases.tsv`. The power-up and
identity lines of this run are the same as above.

## SNVS LPGPR at U-Boot's prompt (uboot-lpgpr-*.console.txt)

Read with `md.l 0x30370090 4` (LPGPR0..3). Test values were written to the
other registers with `mw.l`, read back, and the old values were written again.

After a power cycle (mains cut for 5 s, at the running display image; nothing
was writing to storage):

```
u-boot=> md.l 0x30370090 4
30370090: 00000000 00000000 00000000 00000000  ................
u-boot=> mw.l 0x30370098 0x5a5a1234
u-boot=> mw.l 0x3037009c 0xa5a54321
u-boot=> md.l 0x30370090 4
30370090: 00000000 00000000 5a5a1234 a5a54321  ........4.ZZ!C..
u-boot=> mw.l 0x30370098 0x00000000
u-boot=> mw.l 0x3037009c 0x00000000
u-boot=> md.l 0x30370090 4
30370090: 00000000 00000000 00000000 00000000  ................
```

After the case-266 run's SoC reset and one clean reboot of NXP's Linux:

```
u-boot=> md.l 0x30370090 4
30370090: 594b010e 010aff01 00000006 00000000  ..KY............
u-boot=> mw.l 0x30370094 0x3c3c5678
u-boot=> mw.l 0x30370098 0x5a5a1234
u-boot=> mw.l 0x3037009c 0xa5a54321
u-boot=> md.l 0x30370090 4
30370090: 594b010e 3c3c5678 5a5a1234 a5a54321  ..KYxV<<4.ZZ!C..
u-boot=> mw.l 0x30370094 0x010aff01
u-boot=> mw.l 0x30370098 0x00000006
u-boot=> mw.l 0x3037009c 0x00000000
u-boot=> md.l 0x30370090 4
30370090: 594b010e 010aff01 00000006 00000000  ..KY............
```

- LPGPR1, LPGPR2 and LPGPR3 can be written from U-Boot and read back.
- LPGPR0 holds no firmware value. After the power cycle it read 0. After two
  warm passes through SPL, BL31, U-Boot and NXP's Linux, it still held the
  image's own record word `594b010e`. Neither the boot firmware nor NXP's
  Linux wrote it.
- A mains cut clears all four registers. The board keeps no SNVS supply when
  the mains are off.
- Every value was restored, and NXP's login came back after each read.

## Files

- `slice.txt`.
- `cases.tsv`, written by `python3 -I tools/cts/slices.py cases` from the
  consoles. `python3 -I tools/cts/slices.py check` exits 0.
- `console.txt`: the whole console of the case-266 run, from NXP's login,
  through the reboot, U-Boot, loady and the image, to NXP's login after the
  image's reset.
- `sweep.console.txt`: the whole console of the common image's run.
- `uboot-lpgpr-cold.console.txt` and `uboot-lpgpr-warm.console.txt`: the
  two LPGPR sessions, each until NXP's login. The cold one also holds U-Boot's
  `version` and `bdinfo`.
- In every console, escape sequences, the YMODEM reply bytes, systemd's
  session ids and the MAC address were removed. The root shell's prompt
  reads `<root shell>:~#`, and the one e-mail address in the kernel's boot
  text reads `<email>`. The host timestamps in the
  run consoles are UTC.
- The runner's records stay out of the tree:
  `records/imx8mn/20261226-2208-first-light2-c266b-1d554594`,
  `20261226-2200-first-light2-c266-1d554594`,
  `20261226-2230-first-light2-sweep0-0306956d` and
  `20261226-2233-first-light2-sweep0b-0306956d`.
