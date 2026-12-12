<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S1R04-T6S1R24 on Zephyr from 3acabcab

Rows T6S1R04-T6S1R24 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image`
rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`, on 2026-12-12. The rows
before them are `2026-12-12-ok3572-gles2-S1a-04488af7`.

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
| T6S1R04 | 101 | 101 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 5.2 | 7c09fd02f30d7890fdeb0b68839b1e668b50e24e9956a5b2611db3b512313092 | da7bfd080e503cb5dcd8b8caac2eaa8d |
| T6S1R05 | 392 | 392 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 0.9 | d4a2e5babcd697acf33d240e81892819f861977faf6934b91a1855bc3ee46a39 | 0c171f86b597069017a6b1c20733250b |
| T6S1R06 | 319 | 319 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 19.1 | 82cfe5a2f9f6b55f9b55c629bd5c99b2998c368f8472c27755b3d36ebad7f563 | 873b6bd48af6198686051c718600059f |
| T6S1R07 | 89 | 63 | 10 | 16 | 0 | `deqp: FAILED (rc=-1)` | 1.1 | 9f06d0ac58138750f109e7542d4ab7a970c1e1b6169c3125d2185dad16a5e04d | a93a363b96a8eb3a37b2a763e4884d60 |
| T6S1R08 | 1 | 0 | 0 | 1 | 0 | `deqp: OK (rc=0)` | 0.1 | 76b1ccf702d2ba1ce33ca0851e65857db05f76c55f9873830a3b48c538fb365b | 739589352d6bd7ac7a8deec2bca2c613 |
| T6S1R09 | 361 | 349 | 0 | 9 | 3 | `deqp: OK (rc=0)` | 8.0 | 49537fca527af06c7feac59e60a1165d5bbabc9a8018212b935b571864773de9 | eb741e0485c09075c5eb1ffe10d93158 |
| T6S1R10 | 396 | 394 | 2 | 0 | 0 | `deqp: FAILED (rc=-1)` | 1.3 | f6b5d4e3d1fc91acc4f7d5811a271d154d68b2d94cb47a655fa1c3525ad4054c | a63be9bb4d652201808305ca7863af1c |
| T6S1R11 | 40 | 40 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.1 | e1756825d5b8d885755a2ef99af3f10eaed31adda13b9bd7b0dc072669e5c52a | 95bfe5a3bf07a3cd5d53bca2da9a3a1b |
| T6S1R12 | 248 | 248 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 13.0 | 6b3648b540dcf43a2d147b0461ed2f1c3ee361c7d1c0e710591efb5479437467 | 6cf17ca68bc23b25ee699d6d910b73ec |
| T6S1R13 | 36 | 36 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.4 | 0a1441dc9a73481d0781446a5aa3ba7bf3edd98566d295d5b832071c09c90584 | 2f5c6cbc613d3f8c629c492e9417eefb |
| T6S1R14 | 112 | 108 | 4 | 0 | 0 | `deqp: FAILED (rc=-1)` | 6.4 | 01b92b04eb339f034417ba631f3e1dffee9af216b68d487d5eeb268d0cc92ece | 1206d1b5113ce41fcc242e94e00a4a5a |
| T6S1R15 | 80 | 80 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 12.6 | bc7127359978a50f59cc52c2bdeb6fa7201764480ccbe1bc165ce084db70a787 | 80cb672273e8b0638c2e58d2f1b0d2cd |
| T6S1R16 | 192 | 192 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 16.6 | f66343c6d6e3b06b8275862764af0f03019fd54e396ca215b1c199f218d9a7d9 | c2847ff2f60791e23ef5fc5eb7875f07 |
| T6S1R17 | 90 | 90 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 15.7 | 8e1c664f295b0bbc3ccac6982cb8807c29692f4f319dc495bd4a564ac4dfc4e1 | 19135a3be832aff2ccb14903d83b2e97 |
| T6S1R18 | 58 | 58 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 3.5 | cb9b39140e7d793f021593494bd1a709064c7c3c2946b2972ae77f2f0c53b4ae | 04360969811a7fc056f8f7c47651207a |
| T6S1R19 | 343 | 244 | 99 | 0 | 0 | `deqp: FAILED (rc=-1)` | 17.2 | 7848b5aec77c08aba2f60b6dc51e025fb6bc9cf452e268240f5e01d5515b897b | f0cf9a46056321a2b6a2d8ae721fca8d |
| T6S1R20 | 336 | 272 | 64 | 0 | 0 | `deqp: FAILED (rc=-1)` | 17.6 | 45796ec0c8f49ad588b36280aa97bceea606b5ef8a470cb6a9cd89c48c2b5b7f | ffffd8affdfa043c47b618e853326792 |
| T6S1R21 | 294 | 246 | 48 | 0 | 0 | `deqp: FAILED (rc=-1)` | 9.8 | 5a5ac6e4f45baf5ece25833caf115d9f8830f3f2c5e8b825cb402eefcdf2b1eb | 018f760cc64598d320fc9fd0ce7fc8b5 |
| T6S1R22 | 294 | 247 | 47 | 0 | 0 | `deqp: FAILED (rc=-1)` | 15.7 | a9baa3b1fda1c9c960a3ddcf2e26874d13ba7aa022607ff5ab2731ca089e2d1b | 6b91e1e649850f635b78d3561f10d01e |
| T6S1R23 | 203 | 203 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 28.3 | af7365255c108f73f3c1d66cd57ac65883dca3efa50924b18b6262d821d88614 | 9e111273f6339bb74c4c64c2ef07236e |
| T6S1R24 | 374 | 374 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 26.9 | e8424f30ca470c93fd953dc9163f98d62451bf0f75da06866cb51aa0c5b3dae6 | e3cb0e3d4819f95c8863bbf021b1b85e |

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S1R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=22s
board.sh ok3572-c T6S1R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=54s uptime=20s
board.sh ok3572-c T6S1R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=72s uptime=22s
board.sh ok3572-c T6S1R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=25s
board.sh ok3572-c T6S1R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=20s
board.sh ok3572-c T6S1R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=53s uptime=23s
board.sh ok3572-c T6S1R10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=42s uptime=18s
board.sh ok3572-c T6S1R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=185s uptime=152s
board.sh ok3572-c T6S1R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=23s
board.sh ok3572-c T6S1R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=175s uptime=153s
board.sh ok3572-c T6S1R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=49s uptime=20s
board.sh ok3572-c T6S1R15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=52s uptime=20s
board.sh ok3572-c T6S1R16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=58s uptime=21s
board.sh ok3572-c T6S1R17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=23s
board.sh ok3572-c T6S1R18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=44s uptime=19s
board.sh ok3572-c T6S1R19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=58s uptime=21s
board.sh ok3572-c T6S1R20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=58s uptime=20s
board.sh ok3572-c T6S1R21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=50s uptime=19s
board.sh ok3572-c T6S1R22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=58s uptime=22s
board.sh ok3572-c T6S1R23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=69s uptime=21s
board.sh ok3572-c T6S1R24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=69s uptime=22s
```

## Resets, span

No GPU restart and no watchdog reset on any row (every console prints
`osal(mali): restarts 0`); the board rebooted twice per row, both asked
for (Linux's `reboot`, the image's PSCI reset). Two cycles before the rows
did not run an image and are not rows: T6S1R04's first try sent the space
key after the autoboot check (the wait and the keys in two tool calls), and
T6S1R05's first try sent it about 87 KB of console late (U-Boot booted
Linux both times, the staged file was removed: `verdict=not_started`).

## Not passed, by the cause the console shows

`refusals.txt` holds every case that did not pass with the first
`yakogl-refusal` (or GL error) line printed while it ran; `-` is a case
with none (dEQP's own NotSupported or QualityWarning). Grouped here by that
text (the shader's byte count left out):

- Fail, 148: fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)
- Fail, 56: vertex shader: Mali(Valhall: an integer or boolean value is not lowered yet)
- Fail, 26: fragment shader: Mali(Valhall: a fragment colour of more than 255 vectorised operations and operands is not lowered yet)
- NotSupported, 26: no refusal line (dEQP's message is in `cases.tsv`)
- Fail, 13: fragment shader: Mali(Valhall: a cube map look-up through a sampler array element other than the first is not lowered yet)
- Fail, 9: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own
- Fail, 5: fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not l
- Fail, 5: vertex shader: Mali(Valhall: a uniform past the FAU's 128 words (Mesa loads it from the UBO) is not lowered yet)
- Fail, 5: vertex shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowe
- Fail, 4: fragment shader: Mali(Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, 
- QualityWarning, 3: no refusal line (dEQP's message is in `cases.tsv`)
- Fail, 1: fragment shader: Mali(Valhall: a highp sampler (Mesa keeps its look-up 32-bit) is not lowered yet)
- Fail, 1: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its ow
- Fail, 1: fragment shader: Mali(Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own 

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
