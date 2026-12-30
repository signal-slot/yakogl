<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 terrain and refract with HI register 0x90 bit 6

Issue #35143, plan #629 item gap-run (E2). Measured on the STM32MP257F-DK, GPU
core 800 MHz.

## What ran

- Commit: origin/main `1a28d2f9` (`1a28d2f910467a4fd2b6e661d4493aa51b698034`), clean tree; Zephyr `af17c0c8`,
  SDK 1.0.1, glmark2 `22c527cb`.
- Image off: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
  -DGLMARK2_SRC=<glmark2> '-DCONFIG_GLMARK2_SIZE="800x600"'
  '-DCONFIG_GLMARK2_ARGS="-b terrain -b refract"'
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099`; `zephyr.bin` sha256
  `12cba3f9c7838f8702d633b8a2c779cb9bbc4e49c71e59b2cc86cac6ade24270`.
- Image on: the same and `-DCONFIG_YAKOGL_STM32MP2_GC_HI_REORDER=y`, the only
  difference of the two `.config` files; sha256
  `d2d0bd061b0ca152badf120be39888942f29864d11841447a822915b4ce3be37`.
- Order: off, on, off.

Runner, for every boot: `tools/board-stm32mp2.sh install <image>` once, then
`tools/board-stm32mp2.sh run <image> <logdir> <name>` with `BOARD_HOST`,
`MP2_NO_CONSOLE=1`, `MP2_SDLOG=1` and `RUN_BOUND=450`, and `uninstall` at the
end. The console files are the image's whole printk text read back from the
card (`sdlog=ok`, `row_eligible=yes`), so they have no U-Boot or TF-A lines.
The board's clock is a day behind; the date is the host's (UTC).

Verdict lines:

- boot 1, off: `board-stm32mp2.sh stm32mp257f-dk e2-off1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=70s resets=absent record=594b0c03,02097cd2,6b5db9b9,00000320 console=sdlog`
- boot 2, on: `board-stm32mp2.sh stm32mp257f-dk e2-on1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=89s resets=absent record=594b0c03,02067cc3,6b79b9c5,00000320 console=sdlog`
- boot 3, off: `board-stm32mp2.sh stm32mp257f-dk e2-off2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=73s resets=absent record=594b0c03,020a7cd7,6b59b9bc,00000320 console=sdlog`

## Reading

The bit was clear and stuck: `hw init: HI 0x090 0x00000381 -> 0x000003c1`.
The per-boot values are in `cases.tsv`.

- refract: 0.09 ms a frame faster with the bit than the mean of the two off
  boots. The rule asks for 3 ms to go on and 1 ms to repeat: drop it. GPU
  idle is under 2 % and the picture mean within one count in every boot.
- terrain: 0.96 ms slower than the mean of the off boots, which differ by
  0.81 ms themselves: no gain.
- Memory read and written a frame do not fall with the bit.
- No fault, GPU reset or refused draw in any boot.
