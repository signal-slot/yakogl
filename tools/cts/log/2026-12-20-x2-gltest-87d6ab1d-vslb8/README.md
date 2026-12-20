<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-20-x2-gltest-87d6ab1d-vslb8

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Issue #30197: the GC7000UL back end refused a vertex shader with 8 outputs
at temps 20 (a map's symbol program): band 8 had no ceiling of its own and
took the default 16 of `src/shaderc/online/abi.rs` `vs_load_balancing`.
This is the ladder that measures band 8 and, with the same arms, bands 6|7,
4|5 and 9 (docs/notes/gc-vs-load-balancing.md section 6). The method is the
band 12|13 ladder's (`tools/cts/log/2026-12-19-x2-gltest-02de0834-vslb/`).

## What ran, against what

- Base: origin/main `87d6ab1d` (87d6ab1d9e0fe54cf1c955a015c8179ade4f3594).
- On top of it, one scratch commit that is not for main (its whole diff is
  `scratch-arms.diff.txt`), `a50e42001`: bands 4..9's ceiling opened to 40,
  so the arms compile; gl_test case 97 runs the arm instead of its own body
  when `CONFIG_GC_GL_TEST_VSLB_K` is above 0. The arm is
  `tests/ladder_rederive.rs` `gen(k, N, false)`, the generator of the band
  2|3 and 12|13 rungs, with N = `CONFIG_GC_GL_TEST_VSLB_OUTS` vec4 varyings
  (N = 8 for band 8, 7 for 6|7, 5 for 4|5, 9 for band 9): a chain of k
  values, each reading the one before, consumed by a left-associated
  subtraction in reverse, so all k are live at once. The C generator's
  text is byte for byte the Rust one's (checked with `cmp` for N 4..9 and
  k 8..28, vertex and fragment shader).
- The fragment shader checks every varying (`v_j == v0 * (j + 1)`) and
  writes green when all arrive. The case reads four pixels and wants green
  (0xff00ff00) at each.
- temps, measured on the host with the same commit (the online compiler,
  `SHC_ONLINE`, features host-test,gpu-vivante,shaderc-online): k + 1 for
  every N of 4..9 at k 10..28. Every arm compiled and linked on the host
  with num_out N and the load-balancing words `0x0f3f0316` (N 4, 5),
  `0x0f3f0311` (6, 7) and `0x0f3f030e` (8, 9). The image prints the host
  value with each arm (`host temps N`, passed in as
  `CONFIG_GC_GL_TEST_VSLB_TEMPS`); the board compiles the same source with
  the same compiler.
- Images: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 97
  -DCONFIG_GC_GL_TEST_VSLB_K=<k> -DCONFIG_GC_GL_TEST_VSLB_OUTS=<N>
  -DCONFIG_GC_GL_TEST_VSLB_TEMPS=<k + 1>` (the sweep configuration: online
  compiler, ES 1.00 shaders, first case 97;
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, every image carries `gc_wdog_arm:
  armed`, checked with `strings` before each run). One image per arm.
  Zephyr af17c0c8aa2a.

- n8-k16: sha256 `271b4f847f264fb8b783c3bd318e938f721b0e1e24dc46d592f69909310d2d81`, GC_BUILD_STAMP=2026-12-20T04:23:14Z
- n8-k18: sha256 `81012217267b2c15c960cf548b2c8eacdba7628e73f1721523b3013b64a47c23`, GC_BUILD_STAMP=2026-12-20T04:25:40Z
- n8-k19: sha256 `860a4a4f71842e70f1e678307959b399f38ada6c9aff92040696d1872209fc3f`, GC_BUILD_STAMP=2026-12-20T04:28:19Z
- n8-k20: sha256 `a2070867cc73400e0af16dadeacffaaa83716de2bf019e02f966fb76a6391095`, GC_BUILD_STAMP=2026-12-20T04:30:55Z
- n8-k21: sha256 `5a9b3ebd2294bc3cde4ffa1bc3a6bc3fd3edfe93450569addf6cc74dbba1ae57`, GC_BUILD_STAMP=2026-12-20T04:33:35Z
- n8-k23: sha256 `082f0baf0e695e8c9fa8fa9e6c516fdeb2740906637b741c7cceea6366a5c3e3`, GC_BUILD_STAMP=2026-12-20T04:36:39Z
- n8-k25: sha256 `7ece7c10f1eb488a281f3ca45e978fb9f8a9ed872d5feb5a5c67555cbfc7d2db`, GC_BUILD_STAMP=2026-12-20T04:38:39Z
- n7-k16: sha256 `2f53a8a9bf1a60896814ca7e41bf77355166ba7c09457517afdce8a5d976605a`, GC_BUILD_STAMP=2026-12-20T04:40:57Z
- n7-k18: sha256 `0585c7396a39160d80d410678551fdac274550ba6b0ed2e52703eb5f1896abd9`, GC_BUILD_STAMP=2026-12-20T04:43:55Z
- n7-k19: sha256 `43b2360d35bb9c216361bcf8bdd2ad54d9b34c878a2ac2db42b6ec591355f9f3`, GC_BUILD_STAMP=2026-12-20T04:46:10Z
- n7-k20: sha256 `c6f79a2188c493170d4f2bf1d9d56f0ce117d24dd7de4a4dd6eb23e05dbec9c0`, GC_BUILD_STAMP=2026-12-20T04:47:52Z
- n7-k21: sha256 `b2e05d946aa45c75530916ba08b2862160757e2f0602a94d86252d41d5a51609`, GC_BUILD_STAMP=2026-12-20T04:49:37Z
- n7-k23: sha256 `e4b695b704b5054d986e7efb092d6031c1b5145b4d28ca02585cf1ff28ec9415`, GC_BUILD_STAMP=2026-12-20T04:51:46Z
- n7-k25: sha256 `df880365d0337d190dd3e5f6d8d55cdc66552a41a48585eb9f054bde252d384c`, GC_BUILD_STAMP=2026-12-20T04:54:33Z
- n5-k16: sha256 `dc67ffb9452eb4bb6e5d4691e57941297868eeeabbd2878b85c1e684a203d80d`, GC_BUILD_STAMP=2026-12-20T04:57:34Z
- n5-k18: sha256 `066077e9fe24481c97466e2c68e8aea30dc1382ee26ecafe943cfbc3bb1c56fb`, GC_BUILD_STAMP=2026-12-20T05:00:13Z
- n5-k19: sha256 `c53153a4c9ebce3b32d1b34c1bdac1903b74bfd540f88decc1b59d618c6f7086`, GC_BUILD_STAMP=2026-12-20T05:02:05Z
- n5-k20: sha256 `2ff99c6c72359473f8cd5cd7fe8015ed3781220855c6fc7e92e58a030da7856f`, GC_BUILD_STAMP=2026-12-20T05:04:29Z
- n5-k21: sha256 `87d5f571cdb6bee17b218d787ffe9b609174f49064772b42b56ccc2968459577`, GC_BUILD_STAMP=2026-12-20T05:07:09Z
- n5-k23: sha256 `e8ec4da143111f7acdd587b93e72dd61526106d554d553e55ec8e1abdaea3a6f`, GC_BUILD_STAMP=2026-12-20T05:09:10Z
- n5-k25: sha256 `1e5e7dcdb4a1033627463f64954639992d06c4a43d9a8f026bcf4f7c80dc98be`, GC_BUILD_STAMP=2026-12-20T05:10:33Z
- n9-k16: sha256 `68cf47e93c5bbad325779095adff5d5e6808694b996e782134dfab8b740e586b`, GC_BUILD_STAMP=2026-12-20T05:12:14Z
- n9-k18: sha256 `8159aa864fe107aad1de73fcf2f26d0d819c04368595fa1fd54ee35039f74ee3`, GC_BUILD_STAMP=2026-12-20T05:14:07Z
- n9-k19: sha256 `d310fe01dbae6c75f01a35fe592931e4f925a3d1c0edd8602bc0150a862cce5e`, GC_BUILD_STAMP=2026-12-20T05:15:27Z
- n9-k20: sha256 `67a7fd18d5543475eabf657ac519e3e3e9dd96cce32ac001253ce3f1616ec2db`, GC_BUILD_STAMP=2026-12-20T05:16:48Z
- n9-k21: sha256 `8ff6375ff78cbc391ee0899f5923212ed704cb1431b77d0c382f51d9bfa113df`, GC_BUILD_STAMP=2026-12-20T05:18:16Z
- n9-k23: sha256 `63da874c9d9840b12bdce2799192be09c78c19705ea53d2c89863ca24d0951c1`, GC_BUILD_STAMP=2026-12-20T05:19:26Z
- n9-k25: sha256 `61352e5db027ee1a4ca9e8a8cf2a22f20011473698bf70786bcd18324fe8c7f8`, GC_BUILD_STAMP=2026-12-20T05:20:30Z

- Run, each arm: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>`
  (kexec-dev, a development run; host environment names only: BOARD_HOST).
  SEL=0 is case 97 - 97: case 97 ran alone. BOARD_UART was not set: the
  console bridge was held by the lease's own console reader, which read the
  image's lines (read only, nothing was sent). So the verdict lines say
  `resets=unread`; the resets were read on the console (below). The board
  had no container running, and every run came back on ssh by itself.
- `<label>.console.txt` holds each run's image lines, from the Zephyr banner
  to the suite verdict, as read through the leased console (the reader
  gives no board clock, so the lines carry no time). The runner's own files
  (meta.txt, INDEX.txt, snvs.txt, kexec.log) stay under `records/` on the
  host; the verdict lines are quoted below.

## Result

Every arm drew. No arm wedged.

| label | started (JST) | arm | num_out | host temps | image | case 97 |
|---|---|---|---:|---:|---|---|
| n8-k16-a | 14:07:18 | n8_k16 | 8 | 17 | `271b4f847f264fb8` | PASS |
| n8-k18-a | 14:09:13 | n8_k18 | 8 | 19 | `81012217267b2c15` | PASS |
| n8-k19-a | 14:10:25 | n8_k19 | 8 | 20 | `860a4a4f71842e70` | PASS |
| n8-k20-a | 14:11:27 | n8_k20 | 8 | 21 | `a2070867cc73400e` | PASS |
| n8-k21-a | 14:12:24 | n8_k21 | 8 | 22 | `5a9b3ebd2294bc3c` | PASS |
| n8-k23-a | 14:13:09 | n8_k23 | 8 | 24 | `082f0baf0e695e8c` | PASS |
| n8-k25-a | 14:13:50 | n8_k25 | 8 | 26 | `7ece7c10f1eb488a` | PASS |
| n8-k25-b | 14:14:39 | n8_k25 | 8 | 26 | `7ece7c10f1eb488a` | PASS |
| n8-k25-c | 14:15:18 | n8_k25 | 8 | 26 | `7ece7c10f1eb488a` | PASS |
| n7-k16-a | 14:16:04 | n7_k16 | 7 | 17 | `2f53a8a9bf1a6089` | PASS |
| n7-k18-a | 14:16:40 | n7_k18 | 7 | 19 | `0585c7396a39160d` | PASS |
| n7-k19-a | 14:17:20 | n7_k19 | 7 | 20 | `43b2360d35bb9c21` | PASS |
| n7-k20-a | 14:17:57 | n7_k20 | 7 | 21 | `c6f79a2188c49317` | PASS |
| n7-k21-a | 14:18:36 | n7_k21 | 7 | 22 | `b2e05d946aa45c75` | PASS |
| n7-k23-a | 14:19:11 | n7_k23 | 7 | 24 | `e4b695b704b5054d` | PASS |
| n7-k25-a | 14:19:50 | n7_k25 | 7 | 26 | `df880365d0337d19` | PASS |
| n7-k25-b | 14:20:27 | n7_k25 | 7 | 26 | `df880365d0337d19` | PASS |
| n7-k25-c | 14:21:06 | n7_k25 | 7 | 26 | `df880365d0337d19` | PASS |
| n5-k16-a | 14:21:45 | n5_k16 | 5 | 17 | `dc67ffb9452eb4bb` | PASS |
| n5-k18-a | 14:22:24 | n5_k18 | 5 | 19 | `066077e9fe24481c` | PASS |
| n5-k19-a | 14:23:02 | n5_k19 | 5 | 20 | `c53153a4c9ebce3b` | PASS |
| n5-k20-a | 14:23:40 | n5_k20 | 5 | 21 | `2ff99c6c72359473` | PASS |
| n5-k21-a | 14:24:18 | n5_k21 | 5 | 22 | `87d5f571cdb6bee1` | PASS |
| n5-k23-a | 14:24:56 | n5_k23 | 5 | 24 | `e8ec4da143111f7a` | PASS |
| n5-k25-a | 14:25:30 | n5_k25 | 5 | 26 | `1e5e7dcdb4a10336` | PASS |
| n5-k25-b | 14:26:07 | n5_k25 | 5 | 26 | `1e5e7dcdb4a10336` | PASS |
| n5-k25-c | 14:26:45 | n5_k25 | 5 | 26 | `1e5e7dcdb4a10336` | PASS |
| n9-k16-a | 14:27:26 | n9_k16 | 9 | 17 | `68cf47e93c5bbad3` | PASS |
| n9-k18-a | 14:27:59 | n9_k18 | 9 | 19 | `8159aa864fe107aa` | PASS |
| n9-k19-a | 14:28:38 | n9_k19 | 9 | 20 | `d310fe01dbae6c75` | PASS |
| n9-k20-a | 14:29:15 | n9_k20 | 9 | 21 | `67a7fd18d5543475` | PASS |
| n9-k21-a | 14:29:54 | n9_k21 | 9 | 22 | `8ff6375ff78cbc39` | PASS |
| n9-k23-a | 14:30:27 | n9_k23 | 9 | 24 | `63da874c9d9840b1` | PASS |
| n9-k25-a | 14:31:06 | n9_k25 | 9 | 26 | `61352e5db027ee1a` | PASS |
| n9-k25-b | 14:31:38 | n9_k25 | 9 | 26 | `61352e5db027ee1a` | PASS |
| n9-k25-c | 14:32:16 | n9_k25 | 9 | 26 | `61352e5db027ee1a` | PASS |

- band 8 (num_out 8): temps 17, 19, 20, 21, 22, 24 and 26 drew; 26 three
  times.
- band 6|7 (num_out 7): temps 17, 19, 20, 21, 22, 24 and 26 drew; 26 three
  times.
- band 4|5 (num_out 5): temps 17, 19, 20, 21, 22, 24 and 26 drew; 26 three
  times.
- band 9 (num_out 9): temps 17, 19, 20, 21, 22, 24 and 26 drew; 26 three
  times.
- Each run printed `gl_test:   vslb: draw k=<k> returned`, four
  `vslb: every varying arrives ... = 0xff00ff00  want 0xff00ff00  ok` lines,
  `gl_test: case 97 varyings15: PASS` and `I: gc_gl_test: PASS`.

So each of the four bands is measured to draw up to temps 26. Arms above 26
were not run: 27 is the lowest count ever seen to wedge the GPU (band 2|3),
WDOG1 expiring on a hung image has never been observed on the X2, and the
board has no remote power control. 26 is therefore the highest count seen to
draw in each band, not the limit.

The first arm (n8-k16-a) was started by a command meant as the runner's dry
run (`DRY=1` in the environment; the runner's dry run is the `--dry-run`
argument). It was the first arm of the plan, built and checked like the
others, and it is recorded like them.

## Verdict lines (verbatim)

- n8-k16-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n8-k18-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n8-k19-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n8-k20-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n8-k21-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n8-k23-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n8-k25-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n8-k25-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n8-k25-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n7-k16-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n7-k18-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n7-k19-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n7-k20-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n7-k21-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n7-k23-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n7-k25-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n7-k25-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n7-k25-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k16-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k18-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k19-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n5-k20-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k21-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k23-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n5-k25-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n5-k25-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n5-k25-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n9-k16-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n9-k18-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n9-k19-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n9-k20-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n9-k21-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n9-k23-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`
- n9-k25-a: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=23s (kexec-dev: a development run, never a row)`
- n9-k25-b: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- n9-k25-c: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=28s (kexec-dev: a development run, never a row)`

Resets: every run whose console was read past the suite verdict ended with
the image's own reset (`I: resetting the SoC`, then U-Boot's `reset cause:
watchdog`, which is how that reset reads on this board); the others were read
up to the verdict only. Every run came back on ssh 23 to 28 s after the jump.
Session: 14:07 to 14:33 JST.
