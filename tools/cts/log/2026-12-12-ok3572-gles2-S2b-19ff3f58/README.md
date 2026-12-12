<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S2R09-T6S2R14 on Zephyr from 19ff3f58

Rows T6S2R09-T6S2R14 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image`
rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`, on 2026-12-12. The rows
before them are `2026-12-12-ok3572-gles2-S2a-3acabcab`.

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
| T6S2R09 | 398 | 378 | 20 | 0 | 0 | `deqp: FAILED (rc=-1)` | 14.9 | fb78781e707f14dca513152fee2b2f9a7b05be4fd7962e92e9e2cbdebbd10bad | 528b91cf0ff5c5eb5974bfdbb8391509 |
| T6S2R10 | 374 | 342 | 32 | 0 | 0 | `deqp: FAILED (rc=-1)` | 13.7 | 2adbe5b2c9883532e0b8889e39b7108e142efa11ed4940f02ab1a222e51bde11 | 866be97ccaf5ab24a1146f7c9b5cb60c |
| T6S2R11 | 400 | 274 | 126 | 0 | 0 | `deqp: FAILED (rc=-1)` | 12.3 | 9a01e98b09931a1843396e7d8efbb874f95745e540b5dfdd76b0f5f7750de78d | 613bfc43350f5f63c073f11b98284f68 |
| T6S2R12 | 336 | 264 | 72 | 0 | 0 | `deqp: FAILED (rc=-1)` | 11.3 | ff0c4c2d320b9b97cbfd92ffe246342df8e6c87798ebae5661d5be8047f4e8f0 | 38f168e54b2ce991d2065bbc54f75349 |
| T6S2R13 | 361 | 315 | 46 | 0 | 0 | `deqp: FAILED (rc=-1)` | 12.9 | e74a34c491d3de6e13f7237858d1798b05957ec397e556d8a10a86677e7a5a4c | f87ea8970496915b492396ccecff83d0 |
| T6S2R14 | 336 | 331 | 5 | 0 | 0 | `deqp: FAILED (rc=-1)` | 12.6 | 6c68878db11f646a43216f2667b5c4428c70cf9763eb734c4b041d4f29ab7b1b | 2f9afbda6cc883203f074cc3f84cb2ed |

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S2R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=23s
board.sh ok3572-c T6S2R10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=23s
board.sh ok3572-c T6S2R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=52s uptime=20s
board.sh ok3572-c T6S2R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=20s
board.sh ok3572-c T6S2R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=54s uptime=19s
board.sh ok3572-c T6S2R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=54s uptime=21s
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

- Fail, 112: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lower
- Fail, 95: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- Fail, 48: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 21: fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a unifo
- Fail, 13: fragment shader: Mali(Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered 
- Fail, 10: vertex shader: Mali(Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet)
- Fail, 2: fragment shader: Mali(Valhall: control flow (if, a loop, a return before the end) is not lowered yet)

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
