<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S4R01-T6S4R08 on Zephyr from 19ff3f58

Rows T6S4R01-T6S4R08 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image`
rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`, on 2026-12-12. The rows
before them are `2026-12-12-ok3572-gles2-S3-19ff3f58`.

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
| T6S4R01 | 395 | 350 | 45 | 0 | 0 | `deqp: FAILED (rc=-1)` | 9.0 | ae032a39b31b6d4cc3ee1aea0c85f96ffc82b475ab4dc68d4bf22d4bc9bb9db3 | afbcbdfffa93e1884397dafe55bb4d18 |
| T6S4R02 | 367 | 325 | 42 | 0 | 0 | `deqp: FAILED (rc=-1)` | 8.9 | 12634070cc62aa8081acc92da19733630a2a0d0536c80cbb335bb49dd8b8d1d6 | 7078e939590aaa9725c542c7d49178c7 |
| T6S4R03 | 380 | 315 | 65 | 0 | 0 | `deqp: FAILED (rc=-1)` | 9.1 | 3514eb1e31d4bc7d46dd4ace33283db090bb076943808609306f56ffa45ec8cd | 0a9632322e434350718dbb162a014cde |
| T6S4R04 | 307 | 281 | 22 | 4 | 0 | `deqp: FAILED (rc=-1)` | 6.3 | aade6536fceed06b10c17e027503823f756efde52597b91cd2590339274ec23a | 1d2b0af9f4429f37e70e4f9db7710858 |
| T6S4R05 | 480 | 454 | 26 | 0 | 0 | `deqp: FAILED (rc=-1)` | 4.0 | e6331c955ec9fea590214566c0f428e6a6d9ba4b39e0d845776a53da14f10e35 | 7ec31ebcb23b843c5b84aa4a8c2f42eb |
| T6S4R06 | 404 | 392 | 12 | 0 | 0 | `deqp: FAILED (rc=-1)` | 5.8 | 60f49dee9dcde32e2d300eeb276d2b2bd2ea855f8a0e5fd682a9dca8c7a6f351 | 06dc986968457e708ae1fe1c01604217 |
| T6S4R07 | 366 | 351 | 12 | 3 | 0 | `deqp: FAILED (rc=-1)` | 6.3 | 221fb15f6812361ea869a3327b3c3347a029206304ff3133efea5b991c323986 | b8998c0ae7113a82387f955f5cb4110d |
| T6S4R08 | 122 | 72 | 33 | 17 | 0 | `deqp: FAILED (rc=-1)` | 4.0 | ed6644bb227f8335e7cea80e7d23bdf01049b600394df4e16c1793efe687da6d | c24fd6ae4be449226cfb5ff878c382db |

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S4R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=50s uptime=19s
board.sh ok3572-c T6S4R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=22s
board.sh ok3572-c T6S4R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=109s uptime=21s
board.sh ok3572-c T6S4R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=54s uptime=22s
board.sh ok3572-c T6S4R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=15s
board.sh ok3572-c T6S4R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=50s uptime=20s
board.sh ok3572-c T6S4R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=50s uptime=20s
board.sh ok3572-c T6S4R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=44s uptime=15s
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

## Not passed, by the cause the console shows

`refusals.txt` holds every case that did not pass with the first
`yakogl-refusal` (or GL error) line printed while it ran; `-` is a case
with none (dEQP's own NotSupported or QualityWarning). Grouped here by that
text (the shader's byte count left out):

- Fail, 91: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 33: fragment shader: Mali(Valhall: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract
- Fail, 26: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lower
- Fail, 17: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant,
- Fail, 15: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifo
- Fail, 11: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- Fail, 11: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own 
- Fail, 9: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 9: vertex shader: Mali(Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet)
- Fail, 6: fragment shader: Mali(Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, 
- Fail, 5: vertex shader: Mali(Valhall: a loop in a vertex shader is not lowered yet)
- Fail, 4: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not 
- Fail, 4: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowe
- Fail, 4: vertex shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 4: vertex shader: Mali(Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree) is n
- NotSupported, 4: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- NotSupported, 4: vertex shader: Mali(Valhall: a loop in a vertex shader is not lowered yet)
- Fail, 3: fragment shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a const
- NotSupported, 3: fragment shader: Mali(Valhall: a discard other than a highp fragment shader's `if (a < b) discard;` with no else (an unconditional one, o
- NotSupported, 3: fragment shader: Mali(Valhall: a loop past Mesa's unroll limits or with two run-time breaks, or a kept loop with more than two breaks, a 
- NotSupported, 2: fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the ba
- NotSupported, 2: fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the bac
- NotSupported, 2: vertex shader: Mali(Valhall: a varying lane computed from no attribute (a constant or a uniform alone, which Mesa's link moves or rewrites)
- Fail, 1: GL error 0x500 in glGetIntegerv
- Fail, 1: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifor
- Fail, 1: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lo
- Fail, 1: fragment shader: Mali(Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree) 
- Fail, 1: vertex shader: Mali(Valhall: control flow in a fragment shader that only a never-written varying's 
- NotSupported, 1: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- NotSupported, 1: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own 
- NotSupported, 1: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not 
- NotSupported, 1: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)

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
