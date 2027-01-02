<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test with three new Vivante defaults, dc8a62f8, two boots of each list

Plan #629, item changes-check-run (ROADMAP stage 5, issue #1281). Measured on
the STM32MP257F-DK. Question: do the back end's three changed defaults draw
correctly?

| change | verdict |
| --- | --- |
| `416ccb401` resolve-engine clears name an owned target's layout | draws correctly |
| `067b7815e` scene programs start on 256 bytes | draws correctly |
| `df5214965` arrays of one buffer, stride and divisor share a stream | draws correctly |

Two cases fail, 216 and 250. None of the three changes causes them: they fail
with the same wrong pixels on a build without the changes, and pass with them
when the image has a larger C heap (below).

## What ran

Commit: origin/main `dc8a62f8`, clean tree (`sample: build tree=dc8a62f81` on
each console); Zephyr `af17c0c8`, SDK 1.0.1. `west build -p always -b
stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test --
-DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<yakogl>
-DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
'-DCONFIG_GL_TEST_MP2_CASES="<list>"'`, plus for every image but `set`
`-DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=300`, and for `clears`, `vertex` and
`programs` `-DCONFIG_GL_TEST_PANEL=1 -DCONFIG_GL_TEST_MP2_PANEL_HOLD_S=25`.

| image | cases | zephyr.bin sha256 |
| --- | --- | --- |
| set | the 50-case regression set, `SET_ORDER` | `05761c00f822f3412ee8971a98cdc9c1d4b9faab7ac410731f451ebd8ccf047b` |
| clears | 66,67,102,103,107,260,162,167,168,169,177,178,179,215,216,277,106,163,165,171,202,204,245,62,53,55,38,119,180,250,266,196,210 | `22d1d913b311beefc4f46874fb95a14ea8150d58cd37b53e04b9e41a8e676159` |
| vertex | 0,63,86,141,221,243,238,239,240,278,230-237,51,52,54,56,57,176,205,203,209,97,65,129,149,27-33,35,36,37,82,83,84,89,69,127,164,273,91,64,105,206,112,113,114,85 | `912a1b9d1416bd2009ad1592a812b990d9532d968f4861f0eb456a603fd7d601` |
| programs | 68,70-81,87,98,100,101,104,108,116,117,120,121,122,128,126,132,138,142,148,150,166,212,213,284,264,90 | `06226d05e8672a8a68810f012350f4bd68a314bbe33cc0a29917cbc537de515c` |
| solo | 216,250 | `fb0f9609b109c2dffd1fd8676f59362f50772fc984c1bbe5b1dce41a8f115dc6` |
| heap32m | 216,250 with `-DCONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE=33554432` | `20f8168d8f94f74490b2044803a6dbf60b47bf4606b3387a5dd4c2171f110ccd` |
| control | 216,250,277 at origin/main `90917ac59`, the parent of `df5214965`: none of the three changes | `dabad9ed9e6228afe1e2c40adbe0184afdbfb1786f4eac8138352b125a02a065` |

Run: `MP2_NO_CONSOLE=1 MP2_SDLOG=1 tools/board-stm32mp2.sh run <zephyr.bin>
<logdir> <name>` (`RUN_BOUND=330` for all but the first boot of `set`), each a
reboot of ST's Linux into the one-shot, so a warm boot. `cases.tsv` and
`slice.txt` come from `tools/cts/mp2-gltest-diff.py --slice` over the eight
runs of the first four images. `solo`, `heap32m` and `control` are not in
`cases.tsv`.

Left out: 262 and 246 (they hang this part or need their own boot), log-only
measurements, and the cases that need a 4x option (they skip). Case 123
`zsapart` is not compiled for a Vivante.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_set_boot1 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0103,ffff0107,ffff0031,00100030 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_set_boot2 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=71s resets=absent record=594b0103,ffff0107,ffff0031,00100030 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_clears_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=90s resets=absent record=594b0103,00d80007,00fa001f,ffff0021 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_clears_boot2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=84s resets=absent record=594b0103,00d80007,00fa001f,ffff0021 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_vertex_boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=110s resets=absent record=594b0103,ffff0007,ffff0039,ffff0039 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_vertex_boot2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=117s resets=absent record=594b0103,ffff0007,ffff0039,ffff0039 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_programs_boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=83s resets=absent record=594b0103,ffff0007,ffff0025,ffff0025 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_programs_boot2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=84s resets=absent record=594b0103,ffff0007,ffff0025,ffff0025 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_solo_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=60s resets=absent record=594b0103,00d80007,00fa0000,ffff0002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_defaults_heap32m rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=60s resets=absent record=594b0103,ffff0007,ffff0002,ffff0002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_control_90917ac5 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=50s resets=absent record=594b0103,00d80007,00fa0001,ffff0003 console=sdlog
```

`bad_record` of `set` is the known count of case 16 as both run and skipped
(`../2026-12-26-mp2-gltest-eb71a619/`); its console says `0 of 49 cases
failed`. No console has a GPU recovery. Every case has the same verdict in
both boots.

## Which cases cover which change

- **Clears.** The resolve engine takes a clear of a whole owned target. Colour,
  RGBA8 textures: 4, 6, 12, 54, 82, 84, 162, 266. Colour with depth or stencil: 67,
  162, 169, 277. Depth alone, super-tiled: 177, 178, 179, 215. In 167 and 168
  the clear has a scissor box as large as the target. Scissored, masked and
  window clears, which must not have changed: 5, 9, 13, 58, 59, 66, 102, 103,
  107, 172, 173, 260. 216 and 250 pass in `heap32m` only.
- **Programs.** Every case uploads its programs through the changed path; 90
  `churn` makes, draws and deletes 1000, and the `programs` list compiles many
  shapes. The image does not print addresses, so the 256 bytes themselves are
  held by `tests/gc_program_align.rs`, not by this run.
- **Streams.** Arrays interleaved in one buffer: most cases (the suite's common
  vertex), among them 0, 27-33, 63, 86, 230-237. Interleaved arrays with a
  divisor: 47, 51, 52 and 141. Arrays that must stay apart (other buffers or
  divisors): 221, 243 and 278.

## Cases 216 and 250

| image | 216, 250 | GL error | 800x600 chain |
| --- | --- | --- | --- |
| clears, solo | fail | 0x505 | black, levels missing |
| control | fail | 0x502 | the same counts of wrong pixels in 250 |
| heap32m | pass | none | right |

`glGenerateMipmap` lays an 800x600 texture out again and copies level 0 through
a C heap buffer of 1,920,000 bytes. `driver/samples/zephyr/gl_test/prj.conf`
gives the heap 524,288, so the copy is refused. Since `1a2199fcb` the library
says so with GL_OUT_OF_MEMORY and keeps the texture; before, it dropped the
level, and the next call found no image (0x502).

Known or new: no older DK slice ran either case. The Armadillo-X2 fails both in
`../2027-01-02-x2-gltest-7ea663fb-noderived/`, which is older than all three
changes, with 250's counts equal to those here.

## On the screen

After the suites of `clears` and `programs` the KVM showed the sample's three
bars (red, green, blue, sharp edges, black around them) in the 1280x720 window.
They are scissored clears of a window, so they do not show the changed clear
path. Case pictures are 64x64 or offscreen and are judged by read-back.

## Also seen

Case 90 logs 380 refused frees (2060 KiB kept): the same numbers as on the X2 in
the slice above, so not from these changes.

Afterwards the board ran OpenSTLinux, the hook was uninstalled and every file
of `/boot` had its earlier sha256.
