<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test cases 6, 11, 47, 182 and 189 without the lane-z lowerings, flop reset on, at b59d5578, three boots

Plan #629, item splitsoff-gltest (ROADMAP stage 5, issue #1281). Question:
do the five gl_test cases that showed the DK's lane-z fault still need the
ST profile's four compiler lowerings now that the ring-init flop reset is on
by default? Measured on the STM32MP257F-DK. Answer: these five do not.

## What ran

| | |
|---|---|
| Commit | origin/main `b59d5578` (`b59d55788af43292f07e0e8dd6ee73d8129a76e3`), a clean tree (`sample: build tree=b59d55788` on each console) |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test` as `tools/cts/board-stage.sh`'s `dk_build` calls it, with `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SET_HEAD=y -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_GL_TEST_MP2_LANE_Z_AB=y '-DCONFIG_GL_TEST_MP2_CASES="6,11,47,182,189"'` and the session module below appended to `-DZEPHYR_MODULES`; Zephyr `af17c0c8`, SDK 1.0.1; `zephyr.bin` 3,401,256 bytes, sha256 `d76e87fa05041635567b7bb6cd24f143fad7cbeed980058258d43777a2637d17` |
| Its `.config` | `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (the default), `CONFIG_GL_TEST_KNOBS=y`, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100` (`GL_TEST_MP2_CASES` overrides the SET_HEAD) |
| Arms, in order | 0, **2**, 5, 6, 0, 8, 0, 9, 0, 10, 0, 11, 0, 13, 0, 7, 0 |
| Console | the SD console channel (`MP2_NO_CONSOLE=1 MP2_SDLOG=1`), `sdlog=ok`, `row_eligible=yes` in each `meta.txt` |

### The mode-2 arm is not gl_test's own

At this commit `lane_z_arms` (`driver/tools/pvrlab/gl_test.c`) has no
mode-2 arm. It was added at link time by an out-of-tree Zephyr module, with
no change to the repository: `gl_test_runner` is wrapped, and after its
first call (arm 0) the wrapper runs the same cases once more under mode 2,
then sets the mode back. The `mode2arm:` line on each console reads the knob
back as 2. Because the insertion is inside arm 0's call, arm 0's own `rc`
line comes after arm 2's. `zephyr/module.yml` names it (`build: cmake: .`);
its `CMakeLists.txt` is `zephyr_library()`,
`zephyr_library_sources(mode2arm.c)` and
`zephyr_ld_options(-Wl,--wrap=gl_test_runner)`; `mode2arm.c`:

```c
/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Session-only: one more arm for gl_test's lane-z A/B, knob mode 2 (constant
 * file literals, none of the four lane-z lowerings), right after the first
 * arm 0 and before every other arm. gl_test.c is not changed: the linker
 * resolves its call of gl_test_runner to the wrapper. */
#include <zephyr/sys/printk.h>

int gc_debug_set_lane_z_literals(int mode);
void gl_test_restore_context(int c);
int __real_gl_test_runner(int gl_case, int pretransform, int debug);
int __wrap_gl_test_runner(int gl_case, int pretransform, int debug);

int __wrap_gl_test_runner(int gl_case, int pretransform, int debug)
{
	static int calls;
	int rc = __real_gl_test_runner(gl_case, pretransform, debug);

	if (calls++ == 0) {
		int was, rc2;

		printk("gl_test: lane-z arm 2 constant-file: gc_debug_set_lane_z_literals(2) (mode2arm module)\n");
		was = gc_debug_set_lane_z_literals(2);
		gl_test_restore_context(gl_case);
		rc2 = __real_gl_test_runner(gl_case, pretransform, debug);
		printk("gl_test: lane-z arm 2 constant-file: rc %d\n", rc2);
		printk("mode2arm: the mode was %d before arm 2 and %d under it\n", was,
		       gc_debug_set_lane_z_literals(was));
		gl_test_restore_context(gl_case);
	}
	return rc;
}
```

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_splitsoff_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_splitsoff_boot2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_splitsoff_boot3 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
```

`verdict=failed` is the image's last record, `gl_test: FAIL the GPU was
reset 2 time(s)`: both resets are fence timeouts inside arm 5
(`dual16-sh-config`, a test state that fails every case and hangs, as in
`2026-12-24-mp2-gltest-d19a6da4-mode13`). Arms 0 and 2, which decide, ran
before it, and no other arm has a reset.

The flop-reset line, the same in each boot:

```
boot1.console.txt:246:gc_power: flop-reset on
boot2.console.txt:246:gc_power: flop-reset on
boot3.console.txt:246:gc_power: flop-reset on
```

## Case by mode by boot

| case | mode 0 (default), boot 1 / 2 / 3 | mode 2 (no lowering), boot 1 / 2 / 3 |
| --- | --- | --- |
| 6 `fbo` | PASS / PASS / PASS | PASS / PASS / PASS |
| 11 `persist` | PASS / PASS / PASS | PASS / PASS / PASS |
| 47 `es3inst` | PASS / PASS / PASS | PASS / PASS / PASS |
| 182 `fsat` | PASS / PASS / PASS | PASS / PASS / PASS |
| 189 `mulone` | PASS / PASS / PASS | PASS / PASS / PASS |

- Mode 0 is all eight turns of arm 0 in each boot. Arms 6 to 13 and 7 pass
  every case too; arm 5 fails every case.
- Case 182's four reads are exact at mode 2 in every boot (vertex stage
  `0x73bf7340` and `0x59a63373`). With the reset off at `d19a6da4` the then
  default and arms 6, 8, 9, 10 and 11 read lane z wrong.
- In each boot arm 2's console lines equal the first arm 0's, apart from the
  compiler-run counter of the `all:` line (30, then 60: mode 2 compiled its
  own shaders).

## The four lowerings

| profile field | needed by these cases with the flop reset on |
| --- | --- |
| `fs_mul_zw_split` | no |
| `vs_mul_zw_split` | no |
| `dp_mul_mad` | no |
| `vs_out_zw_split` (the one case 182 led to) | no |

Limits: mode 2 turns all four off at once; the float literals stay in the
constant file (`reads_lane_z_literals: false`), so nothing here is about
f20 immediates. The three boots are warm reboots from ST's Linux, and
there was no boot with the flop reset off at this commit.
