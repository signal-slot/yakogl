<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-19-x2-gltest-02de0834-vslb

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Issue #29830: the GC7000UL back end refused a vertex shader with 13 outputs
at temps 23 (`Abi(LoadBalancingTempsUnmeasured { num_out: 13, temps: 23,
temps_max: 18 })`). This is the ladder that measures band 12|13 of
`src/shaderc/online/abi.rs` `vs_load_balancing`
(docs/notes/gc-vs-load-balancing.md).

## What ran, against what

- Base: origin/main `02de0834` (02de0834b692e791fbc81ad46302831612b0b571).
- On top of it, two scratch commits that are not for main (their whole diff
  is `scratch-arms.diff.txt`):
  - `bc63ff62e0`: band 10..16's ceiling opened to 40, so the arms compile;
    gl_test case 97 runs the arm instead of its own body when
    `CONFIG_GC_GL_TEST_VSLB_K` is above 0. The arm is shape `n13`:
    `tests/ladder_rederive.rs` `gen(k, 13, false)`, the generator of the
    band 2|3 rungs (`n2_k22` and its neighbours), with 13 vec4 varyings. A
    chain of k values, each reading the one before, consumed by a
    left-associated subtraction in reverse, so all k are live at once.
    The C generator's text is byte for byte the Rust one's (checked with
    `cmp` for k 13..28).
  - `e76ed2b53b`: a second shape, `held` (`CONFIG_GC_GL_TEST_VSLB_SHAPE=1`):
    the 13 varyings are written first and held to the end, then k values
    that stay live until their sum is formed and are read again after it.
    This is the shape where outputs computed early stay in registers.
- The fragment shader checks every varying (n13: `v_j == v0 * (j + 1)`;
  held: each varying's constant) and writes green when all arrive. The case
  reads four pixels and wants green (0xff00ff00) at each.
- temps, measured on the host with the same commits (the online compiler,
  `SHC_ONLINE`, features host-test,gpu-vivante,shaderc-online): n13 gives
  k + 1 for k >= 13, held gives k + 15. Every arm compiled and linked on the
  host with num_out 13 and the load-balancing word `0x0f3f030a`. The image
  prints the host value with each arm (`host temps N`); the board compiles
  the same source with the same compiler.
- Images: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 97
  -DCONFIG_GC_GL_TEST_VSLB_K=<k> [-DCONFIG_GC_GL_TEST_VSLB_SHAPE=1]` (the
  sweep configuration: online compiler, ES 1.00 shaders, first case 97;
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, the image carries `gc_wdog_arm: armed`).
  One image per arm. Zephyr v4.4.0-9848-gaf17c0c8aa2a, footprint 63442944
  bytes, inside the 0x60000000 256 MiB window.

- n13-k17: sha256 `fd1cbc9b912918b5ae7e99f321a78cae54041b57fbb7440eebaa7b5d094e2cfa`, GC_BUILD_STAMP=2026-12-19T11:53:43Z
- n13-k22: sha256 `2cb89b3fca2cd85064bcfa959ef3c9d376b42a99239980d8d7cbc8b0c5be7adb`, GC_BUILD_STAMP=2026-12-19T11:54:42Z
- n13-k25: sha256 `ffbfad62d524f1dd4e9d8e612fbeefff7f2c84b6fbba1df7c7c5f79ceb4a21ed`, GC_BUILD_STAMP=2026-12-19T11:56:37Z
- n13-k19: sha256 `d97cd56ad62a20351b84b32d7a691c2cbb4a991d000cc467a820a3eeccc9cd97`, GC_BUILD_STAMP=2026-12-19T11:57:41Z
- n13-k21: sha256 `02410bc19fb28a1963650be3e4a7531e558b906b783128b1c373434f950589d4`, GC_BUILD_STAMP=2026-12-19T11:58:36Z
- n13-k23: sha256 `7583d788e87680124ec5f09402446b24c425b1794de6f105b947d12d33be328b`, GC_BUILD_STAMP=2026-12-19T11:55:35Z
- n13-k26: sha256 `83507c5ef9108c92ddb3ca790ea7d29561093bc51761a9a560410c2402ab7d9b`, GC_BUILD_STAMP=2026-12-19T11:59:40Z
- held-k12: sha256 `00238326a6e2b19588b110ab3b9cd02d88d22b3eef4f5d3c8c263a2ae5587c7d`, GC_BUILD_STAMP=2026-12-19T12:10:43Z
- held-k8: sha256 `fef3668d48c4035995143d4c8b1327adc101ffd130a5f1e502fa4ca2fc7559da`, GC_BUILD_STAMP=2026-12-19T12:11:56Z

- Run, each arm: `SEL=0 X2_KEEP_KEY=1 BOARD_UART=rfc2217://<bridge> tools/board.sh
  x2 run <image> <logdir>` (kexec-dev, a development run; host environment
  names only: BOARD_HOST, BOARD_UART). SEL=0 is case 97 - 97: case 97 ran
  alone. The board had no container running before each jump
  (`containers=0`), and every run came back on ssh by itself.
- `<label>.console.txt` holds each run's image lines (board clock, JST), from
  the Zephyr banner to the suite verdict, read through the leased console
  (read only). The runner's own files (meta.txt, INDEX.txt, snvs.txt,
  kexec.log) stay under `records/` on the host; the verdict lines are quoted
  below.

## Result

Every arm drew. No arm wedged.

| label | started (JST) | arm | host temps | image | case 97 |
|---|---|---|---:|---|---|
| n13-k17-a | 20:58:48 | n13_k17 | 18 | `fd1cbc9b912918b5` | PASS |
| n13-k22-a | 21:00:12 | n13_k22 | 23 | `2cb89b3fca2cd850` | PASS |
| n13-k25-a | 21:00:58 | n13_k25 | 26 | `ffbfad62d524f1dd` | PASS |
| n13-k19-a | 21:01:55 | n13_k19 | 20 | `d97cd56ad62a2035` | PASS |
| n13-k21-a | 21:02:43 | n13_k21 | 22 | `02410bc19fb28a19` | PASS |
| n13-k23-a | 21:03:31 | n13_k23 | 24 | `7583d788e8768012` | PASS |
| n13-k26-a | 21:04:28 | n13_k26 | 27 | `83507c5ef9108c92` | PASS |
| n13-k26-b | 21:07:02 | n13_k26 | 27 | `83507c5ef9108c92` | PASS |
| n13-k25-b | 21:07:49 | n13_k25 | 26 | `ffbfad62d524f1dd` | PASS |
| n13-k22-b | 21:08:39 | n13_k22 | 23 | `2cb89b3fca2cd850` | PASS |
| n13-k26-c | 21:09:28 | n13_k26 | 27 | `83507c5ef9108c92` | PASS |
| n13-k25-c | 21:10:16 | n13_k25 | 26 | `ffbfad62d524f1dd` | PASS |
| n13-k22-c | 21:11:06 | n13_k22 | 23 | `2cb89b3fca2cd850` | PASS |
| held-k12-a | 21:12:49 | held_k12 | 27 | `00238326a6e2b195` | PASS |
| held-k8-a | 21:13:35 | held_k8 | 23 | `fef3668d48c40359` | PASS |
| held-k12-b | 21:14:25 | held_k12 | 27 | `00238326a6e2b195` | PASS |
| held-k8-b | 21:15:12 | held_k8 | 23 | `fef3668d48c40359` | PASS |

- n13: temps 18, 20, 22, 23, 24, 26 and 27 drew; 23, 26 and 27 three times
  each, in the order the table shows (27, 26, 23 repeated twice after the
  first pass).
- held: temps 23 and 27 drew, twice each.
- Each run printed `gl_test:   vslb: draw k=<k> returned`, four
  `vslb: all thirteen arrive ... = 0xff00ff00  want 0xff00ff00  ok` lines,
  `gl_test: case 97 varyings15: PASS` and `I: gc_gl_test: PASS`.

So band 12|13 is measured to draw up to temps 27. Arms above 27 were not
run: WDOG1 expiring on a hung image has never been observed on the X2, and
the board has no remote power control, so an arm that wedges might hold it
until a person cuts the power. 27 is therefore the highest count seen to
draw, not the limit. The band 2|3 rungs of the same generator wedged at 27
(abi.rs), so the count that hangs is not the same in every band.

## Verdict lines (verbatim)

- n13-k17-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k22-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k25-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n13-k19-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k21-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k23-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=36s (kexec-dev: a development run, never a row)`
- n13-k26-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k26-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n13-k25-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n13-k22-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n13-k26-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n13-k25-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n13-k22-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- held-k12-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- held-k8-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- held-k12-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- held-k8-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`

Resets: every run ended with the image's own reset (`I: resetting the SoC`,
then U-Boot's `reset cause: watchdog`, which is how that reset reads on this
board), `resets=0` on every verdict line. Session: 20:58 to 21:16 JST.
