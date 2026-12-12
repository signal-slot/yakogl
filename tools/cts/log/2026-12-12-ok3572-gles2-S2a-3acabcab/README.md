<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S2R01-T6S2R08 on Zephyr from 3acabcab

Rows T6S2R01-T6S2R08 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image`
rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`, on 2026-12-12. The rows
before them are `2026-12-12-ok3572-gles2-S1b-3acabcab`.

## What ran, against what

- Images: commit `3acabcab` (`3acabcabdab36585d137765df1d2bb04b71973ba`), the task branch's commit: the board's
  support and the previous session's route (branch head 79083e4d, on top of
  `origin/main` e35b0bab) plus the image's console copy into the board's
  ramoops zone (`docs/notes/ok3572-c-uboot-route.md`, "The image's console
  through pstore"). Stage 1 `tools/cts/deps-env.sh --build DEQP_WORK --board
  ok3572_c` (VK-GL-CTS 93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  --keep-going tools/cts/mali-gles2-tree.txt <img-dir> <LABEL...>`; the
  firmware header is made by the image's build from the pinned
  linux-firmware file.
- Build string: every `.built` line ends `build=3acabcabd` and every console
  prints `ok3572_deqp: build 3acabcabd`. Lifetime 600 s plus WDT0's 22.4 s.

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
| T6S2R01 | 400 | 400 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 11.5 | 2a51eb2b6c2100c0e8db877b7218ab859fb5ea33ddeee73f82c8d3014f854ba8 | 6caa113632b4318eba33cd9dfeb4546c |
| T6S2R02 | 239 | 239 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 6.8 | 05302e1f7ae8d6c30b81eb03ac9d404148db76b0d71f3c4f05f470fc111937c3 | 1dad728358cd756168c4fc565e7f0f88 |
| T6S2R03 | 196 | 196 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 9.0 | 6b07d84ee3700baf24be9b1c2cd7104ef2a40da212cb0f0fb50779a73b055c35 | b014591baf91095ae0bad2064f4dc7f1 |
| T6S2R04 | 400 | 400 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 29.5 | 4517244670cf7ad394b0129692c4187d4dc4e28a1af1340935be83ac9368389e | 3000bb627d5ec9b4de4d06538734ff6e |
| T6S2R05 | 400 | 400 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 38.2 | 4f5419083b8629a1c5d9456e4be08f95bb6789ddbf93738c62c6edb6bfc1e6dc | bb509683edb894e4c047d2275a005ffd |
| T6S2R06 | 288 | 250 | 38 | 0 | 0 | `deqp: FAILED (rc=-1)` | 30.6 | d440a66131489c8ff3ae963bd7b9153e65b5028195215da7235a00727cc2e95b | 03895624e06d78b0c926d5d0626f7fd2 |
| T6S2R07 | 372 | 269 | 103 | 0 | 0 | `deqp: FAILED (rc=-1)` | 11.8 | 6599dde31b344115030ff9bea2257629b1d872bdfe79041a44b943ccc69e7e72 | 1badfbd752980e5af05ad80095f19189 |
| T6S2R08 | 372 | 361 | 11 | 0 | 0 | `deqp: FAILED (rc=-1)` | 15.8 | 3b65972f314a641712a6d7c9cb69c7568e3c731b4689552fc6abffb5b6c6d8b9 | f5e1bee8b15c7b133415dec7831485ec |

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S2R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=19s
board.sh ok3572-c T6S2R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=19s
board.sh ok3572-c T6S2R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=50s uptime=20s
board.sh ok3572-c T6S2R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=72s uptime=22s
board.sh ok3572-c T6S2R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=81s uptime=20s
board.sh ok3572-c T6S2R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=71s uptime=19s
board.sh ok3572-c T6S2R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=19s
board.sh ok3572-c T6S2R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=22s
```

## Resets, span

No GPU restart and no watchdog reset on any row (every console prints
`osal(mali): restarts 0`); the board rebooted twice per row, both asked
for (Linux's `reboot`, the image's PSCI reset). Every row ran on its first
cycle. On T6S2R01 the md5sum line was first typed with another row's size
(`0xce4770`) and erased with backspaces before its line ending, then typed
with this image's size (`0xcf9770`); the console shows both, and the md5
of the loaded bytes is the host's.

## Not passed, by the cause the console shows

`refusals.txt` holds every case that did not pass with the first
`yakogl-refusal` (or GL error) line printed while it ran; `-` is a case
with none (dEQP's own NotSupported or QualityWarning). Grouped here by that
text (the shader's byte count left out):

- Fail, 44: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 32: vertex shader: Mali(Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet)
- Fail, 15: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifo
- Fail, 15: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lower
- Fail, 13: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- Fail, 9: fragment shader: Mali(Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered 
- Fail, 7: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)
- Fail, 6: vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant,
- Fail, 4: GL error 0x500 in glGetIntegerv
- Fail, 3: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws
- Fail, 2: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own 
- Fail, 1: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifor
- Fail, 1: fragment shader: Mali(Valhall: an integer or boolean value is not lowered yet)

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
