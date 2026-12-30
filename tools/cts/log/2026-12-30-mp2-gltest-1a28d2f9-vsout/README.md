<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: gl_test 262 and 97 under both VS_HALTI5_UNK008A0 words

Issue #35143, plan #629 item gap-run (E1). Measured on the STM32MP257F-DK, GPU
core 800 MHz. X2 = image B of `2026-12-21-x2-gltest-9a0f677b-vsfscost`
(Armadillo-X2, GC7000UL, Mesa's word).

## What ran

- Commit: origin/main `1a28d2f9` (`1a28d2f910467a4fd2b6e661d4493aa51b698034`), clean tree; Zephyr `af17c0c8`,
  SDK 1.0.1.
- Image `default`: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
  '-DCONFIG_GL_TEST_MP2_CASES="262,97"'
  -DCONFIG_GL_TEST_MP2_VS_OUT_QUARTER_AB=y
  -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=400` (`CONFIG_GL_TEST_KNOBS=y` is the
  sample's default); `zephyr.bin` sha256
  `42cd986d39786dfc83e40ba12e6994bc05d1ee331f9c9a1ef79c37ec7ce7600e`.
- Image `mode1`: the same and the session module below in `ZEPHYR_MODULES`;
  sha256 `e28d60698845692a0f98a4aacc09221b6d33fb90b0baa875e27bfcf78ae387c0`.
  Nothing in the tree changed.
- Arms of each boot: 1 Mesa, 2 quarter, 3 Mesa.

Runner, for every boot: `tools/board-stm32mp2.sh install <image>` once, then
`tools/board-stm32mp2.sh run <image> <logdir> <name>` with `BOARD_HOST`,
`MP2_NO_CONSOLE=1`, `MP2_SDLOG=1` and `RUN_BOUND=450`, and `uninstall` at the
end. The console files are the image's whole printk text read back from the
card (`sdlog=ok`, `row_eligible=yes`), so they have no U-Boot or TF-A lines.
The board's clock is a day behind; the date is the host's (UTC).

Verdict lines:

- default boot 1: `board-stm32mp2.sh stm32mp257f-dk e1-boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=85s resets=absent record=594b0103,ffff0007,ffff0002,ffff0002 console=sdlog`
- default boot 2: `board-stm32mp2.sh stm32mp257f-dk e1-boot2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=78s resets=absent record=594b0103,ffff0007,ffff0002,ffff0002 console=sdlog`
- mode1 boot 1: `board-stm32mp2.sh stm32mp257f-dk e1-eq-boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=83s resets=absent record=594b0103,ffff0007,ffff0002,ffff0002 console=sdlog`

## Why the second image

The X2 comparison needs equal instruction counts, and the default compile
does not have them: the ST profile splits `mul`/`mad` results out of lanes z
and w. Host compile of case 262's sources at this commit:

| shader | GC7000UL | ST default | ST lane-z mode 1 |
|---|---:|---:|---:|
| fragment K20, no varyings | 221 | 261 | 221 |
| vertex C40, no varyings | 449 | 540 | 449 |
| vertex C40, 7 varyings | 470 | 568 | 470 |

With mode 1 every T and C vertex shader and every fragment shader checked
has the GC7000UL's count of every opcode. L was not counted.

```c
/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Session-only: the lane-z knob at mode 1 (f20 immediates, no split) before
 * main, so case 262's shaders have the GC7000UL's instruction counts. */
#include <zephyr/init.h>
#include <zephyr/sys/printk.h>

int gc_debug_set_lane_z_literals(int mode);

static int mode1preset(void)
{
	int was = gc_debug_set_lane_z_literals(1);
	int now = gc_debug_set_lane_z_literals(1);

	printk("mode1preset: the lane-z mode was %d and is %d\n", was, now);
	return 0;
}
SYS_INIT(mode1preset, APPLICATION, 99);
```

(`zephyr/module.yml`: `build: cmake: .`; `CMakeLists.txt`: `zephyr_library()`,
`zephyr_library_sources(mode1preset.c)`.)

## The vertex-output word

GPU busy us of one draw, zero-area quads. Case 97 passes in all nine arms.

| boot | arm | C40 r0 k0 | C40 r7 k0 | r7 / r0 |
|---|---|---:|---:|---:|
| default 1 | 1 Mesa | 11080 | 12230 | 1.104 |
| default 1 | 2 quarter | 23192 | 11649 | 0.502 |
| default 1 | 3 Mesa | 11077 | 12153 | 1.097 |
| default 2 | 1 Mesa | 11073 | 12219 | 1.103 |
| default 2 | 2 quarter | 11089 | 11646 | 1.050 |
| default 2 | 3 Mesa | 11082 | 12163 | 1.098 |
| mode1 1 | 1 Mesa | 9221 | 10115 | 1.097 |
| mode1 1 | 2 quarter | 9204 | 9633 | 1.047 |
| mode1 1 | 3 Mesa | 9222 | 10115 | 1.097 |
| X2 | Mesa | 9211 | 20830 | 2.261 |

Mesa's word already gives at most 1.15 in every Mesa arm: by the plan's rule
the ST part keeps Mesa's word. The r0 value of default boot 1, arm 2, is an
outlier of that one line: the word for one output is the same in every arm,
the same vertex shader reads 11068 and 11073 us at K10 and K20 in that arm, and boot
2 does not repeat it.

## The shader core against the X2

Mesa's word, arm 1, us:

| line | X2 | default 1 | ratio | mode1 1 | ratio |
|---|---:|---:|---:|---:|---:|
| T r0 k20 thin1 | 18322 | 24172 | 1.319 | 18510 | 1.010 |
| T r0 k20 wide2 | 27362 | 35840 | 1.310 | 27604 | 1.009 |
| T r0 k20 big | 18695 | 22078 | 1.181 | 18694 | 1.000 |
| C40 r0 k0 zero | 9211 | 11080 | 1.203 | 9221 | 1.001 |
| C40 r0 k0 wide2 | 9339 | 44634 | 4.779 | 27539 | 2.949 |
| L r0 k0 zero | 8384 | 25298 | 3.017 | 24250 | 2.892 |
| L r0 k0 big | 224 | 234 | 1.045 | 228 | 1.018 |
| L r0 k20 wide2 | 35578 | 145607 | 4.093 | 102244 | 2.874 |
| T r7 k0 zero | 2130 | 993 | 0.466 | 624 | 0.293 |

- At equal instruction counts `T r0 k20` and `C40 r0` (zero-area) are within
  5 % of the X2: the shader cores are equal. The default image's distance
  there comes with its longer shaders, so it says nothing about the core.
- Not explained: a long vertex shader together with covered pixels costs far
  more here than the two alone (`C40 r0 k0 wide2`: one fragment instruction),
  also at equal counts; on the X2 the two add up. `L`, which reads uniform
  blocks, is slow with no pixel at all, and its lines move between arms of
  the same word. The cause was not looked for.
