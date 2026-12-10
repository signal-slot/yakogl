<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P: fragment_out.random.1, its probes, the c7 single cases and gl_test 245 at 42e882ee

commit: 42e882ee48ec8b6711533fb9151e94afb013ab09

Item board-c7e of plan #274 (issue #313's AM62P board, ES 3.0 stage 4).
Single-case checks, not tree rows (`variant=c7e`). Run day 2026-12-10.

## What ran, against what

- `origin/main` at `42e882ee4` (fetched 2026-12-10 08:19 UTC), nothing on top.
  It contains fix-unbound-out (`fdee1adac`, `tests/es3_pvr_unbound_out.rs`)
  and the four-target spill commits (`4b809e3a8`, `7eab36047`, `a86d744bb`,
  `b0123822c`). It does not contain spill-load
  (`tests/es3_pvr_spill_load.rs` is absent; the frame load still says
  "colour attachment N ... is not restored (no output registers for it)").
- gl_test image (`driver/samples/zephyr/gl_test`), built with west:
  `CONFIG_GL_TEST_CASES="245,89,200,102,106,218"`, `CONFIG_PVR_GL_TEST_MRT4=y`,
  `CONFIG_YAKOGL_TEST_KNOBS=y`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
  `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`;
  sha256 `f72f4dba92eb8a0c477a4024171507a124c8346646033f3fd13858daf5488e39`,
  build `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=42e882ee4`, Zephyr `af17c0c8aa2a`.
- dEQP-GLES3 images, one per row of `rows.txt`, built by
  `DEQP_MODULE=gles3 tools/cts/am62p-deqp-images.sh --keep-going rows.txt <img-dir>`
  on a gles3 stage 1 of VK-GL-CTS `93bca018` (`cts-build-zephyr.sh MODULE=gles3`);
  `YAKOGL_MSAA_FBO` the script's default (on), `CONFIG_DEQP_PVR_NATIVE_3D` default (-1,
  native 3D on), `CONFIG_PVR_DEQP_MRT4=y` on row CQ1 only:

  | row | sha256 | cases |
  |---|---|---|
  | FO1 | `4636da00bd86d21cd39d9e611a4a92fcd6c56e35ea73cc95d82e5a901e6d80fa` | fragment_out.random.1 |
  | FP1 | `072072fe2da0a01312813f769d46ec8a7d8356aa088b706cbd316b67cee0da88` | five probes of random.1 |
  | CF1 | `0572263435a7b033db85a7fbffdf50f2c327751e58d2ed368e4c48b3e61b6e0b` | flat shading, swizzle and wrap R, ETC2/EAC |
  | CS1 | `9512f1701823530a1b36cc96bd7689687010375927b379561ae0a836a94aea80` | 2D-array mipmap PCF, cube PCF |
  | CI1 | `48ede8d6ef8d90ed0d302eb395045f0a5049838d04f21ece8a490ca1e6b7956a` | partial integer mask, integer beside another |
  | CQ1 | `a7b584068af07f4b4d3b14268e2325c7c4f9c36f1eb98968f1708ec3ac6eb416` | four draw buffers (MRT4 knob) |

  The case names are those of `tools/cts/am62p-pixel-cases.txt` (rows PF1, PS1,
  PE1, PM1, PC1, PI1, PB1, PQ1, PN1); random.1 has a row of its own.

## The commands

The farm's console lease held the serial bridge, so the console reached
`tools/board.sh` through the feed bridge (`tools/cts/README.md`, "The console
under a farm console lease"); `BOARD_HOST` and `BOARD_UART` from the leases
(names only), `BOARD_BOOT=uboot-mmc`:

    tools/board.sh am62p run <gl_test zephyr.bin> records/am62p/c7e-42e882ee/GT245 GT245
    TREE_IMAGE_DIR=<img-dir> tools/board.sh am62p tree rows.txt records/am62p/c7e-42e882ee/deqp
    tools/board.sh am62p run <FO1 zephyr.bin> records/am62p/c7e-42e882ee/FO1-rerun FO1

The relay of the dEQP rows is abridged: the agent passed on the phase lines
(`U-Boot SPL`, the one-shot hook, the load, the jump, `Starting kernel`), the
Zephyr boot, the `Test case` / `deqp:` / status lines, the frame-load notes and
the summary; the render register dumps, per-draw texture lines, and the U-Boot
and Linux chatter were left out. The gl_test row was relayed whole up to Linux.
The times in the consoles are the host's relay times (UTC), not the board's.
The first FO1 run (tree row 1) ended `verdict=no_spl` because its relay left
out the `U-Boot SPL` line; its console shows the same Pass; FO1 was run again
on its own with the phase lines relayed, and that run is this slice's FO1.

## Verdicts

Verbatim as `tools/board.sh` printed them (record directories under
`records/am62p/c7e-42e882ee/`, gitignored, on the host):

    board.sh am62p GT245 rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=125s
      (GT245/20261210-0826-GT245-f72f4dba)
    board.sh am62p FO1 rc=4 verdict=no_spl boot=uboot-mmc row boot_verdict=no_spl result=none resets=0 record=absent back_after=787s
      (deqp/20261210-0846-FO1-4636da00; the relay fault above, replaced by the rerun)
    board.sh am62p FP1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
      (deqp/20261210-0859-FP1-072072fe)
    board.sh am62p CF1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=80s
      (deqp/20261210-0901-CF1-05722634)
    board.sh am62p CS1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
      (deqp/20261210-0903-CS1-9512f170)
    board.sh am62p CI1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
      (deqp/20261210-0905-CI1-48ede8d6)
    board.sh am62p CQ1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
      (deqp/20261210-0907-CQ1-a7b58406)
    board.sh am62p FO1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
      (FO1-rerun/20261210-0909-FO1-4636da00)

gl_test (`GT245.console.txt`; `slices.py cases` reads the dEQP consoles of a
slice, so these six are here and in the console, not in `cases.tsv`):

    gl_test:   mrt4 over-budget 16F+16F+8+8 status = 0x8cd5  want 0x8cdd (PowerVR)
    gl_test:   mrt4 fail mask (0-3 clear, 4-7 draw, 8-11 none slot, 12-14 scissor, 15-23 register budget) = 524288  want 0  MISMATCH  [check 1]
    gl_test: case 245 mrt4: FAIL
    gl_test: case 89 flatlast: PASS
    gl_test: case 200 intrt: PASS
    gl_test: case 102 maskclear: PASS
    gl_test: case 106 mrt3: PASS
    gl_test: case 218 shadowcmp: PASS
    gl_test: all: 1 of 6 cases failed (5 passed; 0 timed out; first failure case 245 at index 0; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 25

Case 245's only failing bit is 19, part 5(b): the over-budget list
RGBA16F+RGBA16F+RGBA8+RGBA8 is now `GL_FRAMEBUFFER_COMPLETE` (0x8cd5), where
the case still wants `GL_FRAMEBUFFER_UNSUPPORTED` (0x8cdd) on the PowerVR.
Every other part (clear, draw, GL_NONE slot, scissored clear, 16F+8+8) passes.
The case's expectation predates `a86d744bb` (over-budget four-target mixes
spill to tile buffers instead of being refused).

## fragment_out.random.1 and the probes

random.1 (seed 1 of `createRandomCase(2, 4, seed)` in
`es3fFragmentOutputTests.cpp` at `93bca018`): three 128x64 attachments, no
colour mask, one draw then a readPixels per attachment:
`highp ivec4` at location 0 into RGBA8I, `lowp vec3[2]` at locations 1-2 into
SRGB8_ALPHA8 and RGB10_A2. It passes on the board at this commit (twice).
The probes, one property of random.1 each, all pass but random.46, which
skips (`Unsupported attachment format`: R11F_G11F_B10F and RG16F need
GL_EXT_color_buffer_float):

| probe | shares with random.1 |
|---|---|
| fragment_out.basic.fixed.rgb10_a2_lowp_vec3 | RGB10_A2 written by a lowp vec3 alone |
| fragment_out.array.fixed.srgb8_alpha8_lowp_vec3 | a lowp vec3 array into SRGB8_ALPHA8 targets |
| fragment_out.random.27 (RG8I, RGB10_A2, RG32I) | RGB10_A2 beside integer targets, no sRGB |
| fragment_out.random.64 (RG8I, SRGB8_ALPHA8) | sRGB beside an integer target, no RGB10_A2 |
| fragment_out.random.46 (R11F_G11F_B10F, RG16F, RGB10_A2) | a vec3[2] array ending in RGB10_A2, no integer |

## Resets and span

GPU resets 0 on every row. Session 08:26-09:11 UTC (host); each row's
`back_after` is above. The board was left with `yako_once` empty and no
one-shot image in `/var/yakogl`.

## Files

- `slice.txt`, `cases.tsv` (`slices.py cases`, then `slices.py check`)
- `rows.txt`: the dEQP rows as built
- `<LABEL>.console.txt`: each row's console from the Zephyr boot to the reset
