<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S3R01-T6S3R30 on Zephyr from 19ff3f58

Rows T6S3R01-T6S3R30 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image`
rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`, on 2026-12-12. The rows
before them are `2026-12-12-ok3572-gles2-S2b-19ff3f58`.

## What ran, against what

- Images: commit `19ff3f58` (`19ff3f589d5597d5255e79ea98a7b562e8e669b2`), the task branch's commit: the board's
  support and the previous session's route (branch head 79083e4d, on top of
  `origin/main` e35b0bab) plus the image's console copy into the board's
  ramoops zone (`docs/notes/ok3572-c-uboot-route.md`, "The image's console
  through pstore"). Stage 1 `tools/cts/deps-env.sh --build DEQP_WORK --board
  ok3572_c` (VK-GL-CTS 93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  --keep-going tools/cts/mali-gles2-tree.txt <img-dir> <LABEL...>`; the
  firmware header is made by the image's build from the pinned
  linux-firmware file.
- Build string: every `.built` line ends `build=19ff3f589` and every console
  prints `ok3572_deqp: build 19ff3f589`. Lifetime 600 s plus WDT0's 22.4 s.

## The command, per row

```
BOARD_HOST=... BOARD_UART=file:<path> OK3572_IMAGE_CONSOLE=pstore \
    BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/board.sh ok3572-c run <img-dir>/<LABEL>/zephyr/zephyr.bin records/ok3572-c <LABEL>
```

The farm's serial server held the console bridge's one client, so the
session agent did the console steps through the server: the space key from
SPL's line `U-Boot SPL board init` on (U-Boot proper keeps the
pre-loader's UART and its FIFO), `0` at Forlinx's menu, then `ext4load mmc
0:8 0x60000000 /yakogl/once-<LABEL>-...bin`, `md5sum 0x60000000 <size>` and,
with U-Boot's md5 the host's, `go 0x60000000`. Each line was sent whole
without a line ending and its echo compared before the line ending. The
image ends with its PSCI reset and U-Boot boots Linux with nothing typed;
`board.sh` sees ssh from a new boot, reads the image's console from
`/sys/fs/pstore/console-ramoops-0` and removes the staged file. Nothing
was stored in U-Boot's environment and nothing but `/userdata/yakogl` was
written.

## Per row

`cases` are the `deqp: <Status> <case>` lines of the console; seconds =
the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`). The md5 is U-Boot's of the loaded bytes, equal
to the host's on every row.

| label | cases | Pass | Fail | NotSupported | other | the image's verdict | seconds | sha256 of zephyr.bin (`.built`) | md5 |
|---|---|---|---|---|---|---|---|---|---|
| T6S3R01 | 96 | 43 | 10 | 43 | 0 | `deqp: FAILED (rc=-1)` | 2.6 | c0ccda16429fe66e445895fe9934bb272b8143b487f4de07abec7e5aee76b23b | 01421e2d69046f0e17007f8204baeb8f |
| T6S3R02 | 160 | 99 | 6 | 55 | 0 | `deqp: FAILED (rc=-1)` | 5.6 | 281732e0281aab57d4933947b4f75a01dd407619e84eaa628ac3d8cdfc420c41 | c39a948a1c9b7b5606fb03d5071e1ebb |
| T6S3R03 | 32 | 32 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.5 | 90bcc284868ee36d6622b864d244c6e2d9da5ec5b781af8c54b2dc7172a56d24 | 9da2d5ea0f85af9a7e4363a7e852d5dc |
| T6S3R04 | 64 | 18 | 7 | 39 | 0 | `deqp: FAILED (rc=-1)` | 1.5 | c6eeb37168bb7cb2893a01df696b907964122dfcf2728d6fd544015995c9a5f5 | b194e50d1db884e5be0bacc3aa29299f |
| T6S3R05 | 216 | 129 | 20 | 67 | 0 | `deqp: FAILED (rc=-1)` | 6.9 | 724424b37441b9eee1bb560e3117832185371a8517d0a217612647e17dc52e56 | b3ebd3879de899d59d3fb1e9b96f917a |
| T6S3R06 | 1 | 1 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 0.1 | 26ba1ce746ebc9760f2cb1f97c5468981c94658024e3cc7246794074ccbcf8e6 | 0c2b22acac3f03329f2dd1e35c6e73ae |
| T6S3R07 | 68 | 67 | 0 | 1 | 0 | `deqp: OK (rc=0)` | 2.7 | 933dcc537ee2a864d842e67ff9874b0b74380b33f0bfb597e84be17f2088d78b | bc1e59e9d66abeda7a8d6daff77319c3 |
| T6S3R08 | 208 | 184 | 24 | 0 | 0 | `deqp: FAILED (rc=-1)` | 8.1 | 7edee354b71fc6a5e86e95318da6e7d56af5955ca2c2adaefbc71960a3949a64 | 17beea325deaecdd3785055f60743893 |
| T6S3R09 | 70 | 70 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 2.8 | 42d4ebf95c0952e58d6417cf270e137799512e96f3a4f400bc71cb6101765840 | 72e691f519c94c09165f5375eb461f57 |
| T6S3R10 | 70 | 69 | 0 | 1 | 0 | `deqp: OK (rc=0)` | 2.7 | 58dd8da12183380de3bf6a5b5534b01c273ea439fbd4d2ecc3fa27f79c2ea4b9 | 440846ba88573537edc8d61619fb1620 |
| T6S3R11 | 270 | 229 | 41 | 0 | 0 | `deqp: FAILED (rc=-1)` | 9.9 | ae59781a5e276e09f37497e20deefef2875476cf37e64870fcac3b3b5966e499 | ecfdd09dc199d450213966cd34db4aba |
| T6S3R12 | 324 | 235 | 89 | 0 | 0 | `deqp: FAILED (rc=-1)` | 10.6 | 110aa26620a401865bceb89755515b8028341f65ce7de8735b22af15503c4bd9 | 709f512f2de1ee71b03ff2955da134bd |
| T6S3R13 | 144 | 127 | 17 | 0 | 0 | `deqp: FAILED (rc=-1)` | 5.5 | ededcf92e3b6e76cc5072f6175ebfcc82082c7a4c89a72bb569e9a7ef63f185f | b175ef1f7c33c46daa69905d5faa6468 |
| T6S3R14 | 200 | 27 | 173 | 0 | 0 | `deqp: FAILED (rc=-1)` | 10.8 | 6fb1c1763456894119518759d348fc1f2e0e3d45a8601a442b1fa49453b83dd4 | d18d66d643e48490572f0869786e75e7 |
| T6S3R15 | 300 | 192 | 108 | 0 | 0 | `deqp: FAILED (rc=-1)` | 8.1 | 409fd229af77d7670f4a940907a203c91e449506319e97e9a485b2742a3ae45c | 6f2fa067c766cf4479edcd8e106e8374 |
| T6S3R16 | 100 | 74 | 26 | 0 | 0 | `deqp: FAILED (rc=-1)` | 2.9 | fe39a533f4d84a040ef68e161f74d68a9f3db8a1409c6cb65fecb12f1ba3c93a | e7ce8dfc48f069c3b5c3c71e02a0e47f |
| T6S3R17 | 300 | 136 | 164 | 0 | 0 | `deqp: FAILED (rc=-1)` | 6.7 | 648e5ce2c82df3c1b7467a9e7efa3ceb01bb29e4208873d9ce744f67d68941e4 | 9ce232cd2d1a22567c0e4cc7fc1e5ca5 |
| T6S3R18 | 200 | 93 | 107 | 0 | 0 | `deqp: FAILED (rc=-1)` | 4.2 | 1cb4fd38659c715f21b00432c8ac275080a10722a8740e6999142c1d3fc3da15 | 1e1148478dc85e2426ccb58dca1d64ba |
| T6S3R19 | 300 | 230 | 70 | 0 | 0 | `deqp: FAILED (rc=-1)` | 8.7 | 28d585e54c6aba2611ba3b37f4f059fb89323b3fc96be1e2bc58d2bcc7c8e97e | e6324dabb16d04eae0030faf42d36455 |
| T6S3R20 | 100 | 79 | 21 | 0 | 0 | `deqp: FAILED (rc=-1)` | 2.9 | a28880a8793ce170574d166654041410297e898f7fc344b340e84f94018fc8ad | dca61765229b1670ad9ad062d4b35f70 |
| T6S3R21 | 200 | 108 | 92 | 0 | 0 | `deqp: FAILED (rc=-1)` | 4.8 | a4f7a117a1ee7bbd37bbdd68abd6cef774f1e11a4af42ccc93d9d088c55fe13f | 89fe0360e40faff83b5f2edaa4397942 |
| T6S3R22 | 200 | 46 | 154 | 0 | 0 | `deqp: FAILED (rc=-1)` | 3.3 | a502b70788960719cefcedffbfa15a4b9ceb5c0c4ffabe4f9a52d014345fad20 | fbf69925f3736ee201392464976216d4 |
| T6S3R23 | 400 | 321 | 79 | 0 | 0 | `deqp: FAILED (rc=-1)` | 10.6 | 213b30bc4696fc7f1b2627102003e5a8811b3e081fa74c0ca09923cc43f36b29 | ce40846507b37b320042367d9a6563d3 |
| T6S3R24 | 248 | 234 | 14 | 0 | 0 | `deqp: FAILED (rc=-1)` | 7.8 | 8e4ae48cc1a129c6a7f722e5a34bc07f6a73d0ee2a0a2c6047ff9f772d6405de | 109b71acdf3a5386ee803b59c336c941 |
| T6S3R25 | 34 | 21 | 0 | 13 | 0 | `deqp: OK (rc=0)` | 1.1 | f7c8602df2bf76a6cbc4e0c9cf33a200f466b785c7ce6a4b12a2e39445c019bc | cf44d972c37d8620fe738aa4147ef44c |
| T6S3R26 | 34 | 22 | 0 | 12 | 0 | `deqp: OK (rc=0)` | 1.1 | f6535ec9865b467864c890620a0ffc1d9c8bf771a0fd52c969c57299473e3916 | 461aa759f8292af71094f97087a0984e |
| T6S3R27 | 35 | 27 | 0 | 8 | 0 | `deqp: OK (rc=0)` | 1.2 | 8a8d03ed2a1296581523fe00dacc4636624f74e6b9615d0e5796d9610c38e81a | e9c90731a93872addbad3271f54ac4b1 |
| T6S3R28 | 35 | 28 | 0 | 7 | 0 | `deqp: OK (rc=0)` | 1.2 | 2fb9220f98302af345f51a4c68964a8b4d387caffb650f63ca1f4120f10b6b9b | 1ecf2e22673c8a5b8016c2e8860e22d0 |
| T6S3R29 | 35 | 26 | 0 | 9 | 0 | `deqp: OK (rc=0)` | 1.2 | b77ea46adfa4f1fe749257079da77efe08948db77d8a8cb4fd17a14afb5af875 | 283064f9b53728b02d83ef564d06e792 |
| T6S3R30 | 35 | 27 | 0 | 8 | 0 | `deqp: OK (rc=0)` | 1.2 | 32d724ed3f68818167a4ca64e3f3aa1b5494eb7992ac919cbd7dc457d671f02c | 733750c937f447b44f75e75c96f583ff |

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S3R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=20s
board.sh ok3572-c T6S3R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=21s
board.sh ok3572-c T6S3R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=23s
board.sh ok3572-c T6S3R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=19s
board.sh ok3572-c T6S3R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=17s
board.sh ok3572-c T6S3R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=54s uptime=22s
board.sh ok3572-c T6S3R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=22s
board.sh ok3572-c T6S3R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=21s
board.sh ok3572-c T6S3R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=22s
board.sh ok3572-c T6S3R10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=19s
board.sh ok3572-c T6S3R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=52s uptime=21s
board.sh ok3572-c T6S3R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=16s
board.sh ok3572-c T6S3R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=49s uptime=20s
board.sh ok3572-c T6S3R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=55s uptime=22s
board.sh ok3572-c T6S3R15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=49s uptime=19s
board.sh ok3572-c T6S3R16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=23s
board.sh ok3572-c T6S3R17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=44s uptime=15s
board.sh ok3572-c T6S3R18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=21s
board.sh ok3572-c T6S3R19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=18s
board.sh ok3572-c T6S3R20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=23s
board.sh ok3572-c T6S3R21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=22s
board.sh ok3572-c T6S3R22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=19s
board.sh ok3572-c T6S3R23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=21s
board.sh ok3572-c T6S3R24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=19s
board.sh ok3572-c T6S3R25 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=19s
board.sh ok3572-c T6S3R26 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=21s
board.sh ok3572-c T6S3R27 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=19s
board.sh ok3572-c T6S3R28 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=25s
board.sh ok3572-c T6S3R29 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=24s
board.sh ok3572-c T6S3R30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=20s
```

## Build string

Commit `19ff3f58` differs from `3acabcab`, the commit of the rows before
it on this route (`2026-12-12-ok3572-gles2-S1b-3acabcab`,
`2026-12-12-ok3572-gles2-S2a-3acabcab`), only by the S1b slice directory
under `tools/cts/log/`: no source, build or runner file. The images built
after that commit was made carry its build string.

## Resets, span

No GPU restart and no watchdog reset on any row (every console prints
`osal(mali): restarts 0`); the board rebooted twice per row, both asked
for (Linux's `reboot`, the image's PSCI reset). Every row ran on its first
cycle.

## One result line spliced

In `console/T6S3R17.log` the image's first watchdog feed line
(`yakogl-wdt: ok3572_c first feed at 1001 ms`, printed from the timer) came
out in the middle of the result line of
`dEQP-GLES2.functional.shaders.random.conditionals.combined.51`: the console
reads `deqp: Fail dEQP-GLES` + the feed line + `2.functional.shaders.random.conditionals.combined.51`.
`tools/cts/deqp-uart-tally.py` reads a result line whose name is no case
name as damaged, so the case is not in `cases.tsv` (4478 cases, while the
image counted 4479 with a result). Its `Test case` line, its refusal
(`control flow (if, a loop, a return before the end)`, fragment) and its
status line `Fail (Failed to compile shader)` are in the console.

## Not passed, by the cause the console shows

`refusals.txt` holds every case that did not pass with the first
`yakogl-refusal` (or GL error) line printed while it ran; `-` is a case
with none (dEQP's own NotSupported or QualityWarning). Grouped here by that
text (the shader's byte count left out):

- Fail, 266: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 164: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- NotSupported, 115: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 107: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifo
- Fail, 94: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lower
- Fail, 71: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not 
- Fail, 62: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowe
- NotSupported, 60: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant,
- Fail, 55: fragment shader: Mali(Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, 
- Fail, 51: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant,
- Fail, 51: vertex shader: Mali(Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet)
- Fail, 46: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own 
- NotSupported, 32: fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the bac
- Fail, 24: fragment shader: Mali(Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet)
- Fail, 24: vertex shader: Mali(Valhall: a loop in a vertex shader is not lowered yet)
- Fail, 20: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unif
- Fail, 20: vertex shader: Mali(Valhall: a constant fp16 does not hold (past its normal range, or a highp colour or point size constant not exactly) is
- Fail, 18: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 17: vertex shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 16: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant 
- Fail, 15: vertex shader: Mali(Valhall: a vertex shader whose attribute numbering waits for a fold Mesa's back end makes after it numbers the location
- Fail, 14: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant
- NotSupported, 14: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 13: fragment shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a cons
- Fail, 13: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own
- NotSupported, 12: vertex shader: Mali(Valhall: two varying lanes of equal value (Mesa's link merges them) is not lowered yet)
- NotSupported, 10: fragment shader: Mali(Valhall: a break or continue behind a run-time condition in a loop a mediump fragment shader unrolls (Mesa's ladder
- Fail, 7: fragment shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a const
- Fail, 5: fragment shader: Mali(Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered 
- Fail, 5: vertex shader: Mali(Valhall: a -0.0 that a comparison reads through a variable, or that another value reads too (Mesa's rules make it 0.0 
- NotSupported, 5: fragment shader: Mali(Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered 
- NotSupported, 5: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- Fail, 4: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws
- Fail, 4: fragment shader: Mali(Valhall: an integer or boolean value is not lowered yet)
- Fail, 4: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lo
- Fail, 4: fragment shader: Mali(Valhall: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract
- NotSupported, 4: fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the ba
- NotSupported, 4: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not 
- Fail, 3: fragment shader: Mali(Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered
- Fail, 3: vertex shader: Mali(Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree) is 
- Fail, 2: fragment shader: Mali(Valhall: a -0.0 that a comparison reads through a variable, or that another value reads too (Mesa's rules make it 
- Fail, 2: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, ve
- Fail, 2: fragment shader: Mali(Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map,
- Fail, 1: fragment shader: Mali(Valhall: a constant fp16 does not hold (past its normal range, or a highp col
- Fail, 1: fragment shader: Mali(Valhall: a value whose precision class the front end does not know (a folded constant a full-width built-in reads, 
- Fail, 1: fragment shader: Mali(Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree)
- Fail, 1: vertex shader: Mali(Valhall: a -0.0 that a comparison reads through a variable, or that another value reads too (Mesa's rules make it 0.0 t
- Fail, 1: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a c
- Fail, 1: vertex shader: Mali(Valhall: a shape Mesa's algebraic rules rewrite without a reference (max(x, 0.0), clamp(x, -1.0, 1.0), a negated float(
- Fail, 1: vertex shader: Mali(Valhall: a value whose precision class the front end does not know (a folded constant a full-width built-in reads, a c
- Fail, 1: vertex shader: Mali(Valhall: a value whose precision class the front end does not know (a folded constant a full-width built-in reads, a co
- Fail, 1: vertex shader: Mali(Valhall: a varying lane computed from no attribute (a constant or a uniform alo
- Fail, 1: vertex shader: Mali(Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree) is n
- Fail, 1: vertex shader: Mali(Valhall: two varying lanes of equal value (Mesa's link merges them) is not lowered yet)
- Fail, 1: yakogl-refusal: link errno=-134 program=2: online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('a')
- Fail, 1: yakogl-refusal: link errno=-134 program=2: online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('c')
- Fail, 1: yakogl-refusal: link errno=-134 program=2: online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('f')
- Fail, 1: yakogl-refusal: link errno=-134 program=2: online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('k')
- NotSupported, 1: glLinkProgram(2): online shaderc: fragment varying 'v_color' is not declared in the vertex shader; GLSL ES 1.00 section 4.3.5: a varying the fragment shader uses must be declared by the vertex shader, with the same type
- NotSupported, 1: vertex shader: Mali(Valhall: a varying lane computed from no attribute (a constant or a uniform alone, which Mesa's link moves or rewrites

## Files

- `console/<LABEL>.log` (+ `.license`): the row's console: the UART bytes
  from `## Starting application` to the raw lines `OK3572:A1`/`A2` (copied
  from the serial server's replies by `tools/console_unescape.py --json`),
  then the image's own copy of its console from the board's pstore, from
  `OK3572:B console up` to its last line, byte for byte. Nothing was cut
  and nothing needed redaction.
- `cases.tsv`: `tools/cts/slices.py cases`, from the consoles.
- `refusals.txt`: each non-Pass case and the first refusal or GL error line
  of its console.
