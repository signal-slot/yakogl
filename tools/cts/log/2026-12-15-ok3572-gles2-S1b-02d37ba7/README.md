<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S1R13-T6S1R18 on Zephyr from 02d37ba7

Part S1b of the dEQP-GLES2 tree on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): rows T6S1R13 to T6S1R18
of `tools/cts/mali-gles2-tree.txt`, one Zephyr image per row, started from
U-Boot's prompt by `tools/board.sh ok3572-c` through
`tools/cts/ok3572-deqp-images.sh --run`. Run on 2026-12-15, 03:40:04 to
04:07:19 UTC (host clock). Every row has a result; T6S1R14's comes from its
one rerun (see "T6S1R14" below).

## What ran, against what

- Images: commit `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`),
  `main`'s tip that the plan fixed for the tree, with no change on top, from
  a clean worktree. Stage 1 `tools/cts/deps-env.sh --build --board ok3572_c
  DEQP_WORK` (VK-GL-CTS 93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> T6S1R13 ... T6S1R18`; the firmware
  header is made by the image's build from the pinned linux-firmware file
  (sha256 a27847ea...).
- Build string: every `.built` line ends `build=02d37ba7a` and every console
  prints `ok3572_deqp: build 02d37ba7a`; Zephyr `af17c0c8aa2a`. Each
  `zephyr.bin` is 13,561,336 bytes (`0xceedf8`); lifetime 600 s plus WDT0's
  22.4 s. The same six sha256 came out of builds on two different hosts.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S1R13 | 8fd3af59bae32ce8e1ae33724e7b7742a8bee5c6e0b6558f9bca640a07e90486 | 8927e7bc0e08954af729fa7a9e96f8a8 |
| T6S1R14 | 1db9dbac733b20e86975fdd0a9aefd5f928bedb49ed48f11a9e6d3dda2571171 | 40c9dc7930ae0ca74d7536427d0f68f0 (loaded on the rerun) |
| T6S1R15 | 7c71e0805b72d1b6ffb58c35990df8f14af24d006b60baab4edec4ee4d6e96d2 | 646c87d8de58a4f1fbbad82c4d2afb46 |
| T6S1R16 | 6764b6f4887558813da129d87230f6567991c10ee972da820997da216d9913fc | cdbd8496660e3afe4ce886abdf740b3f |
| T6S1R17 | 8ead1ba7348ac5fb98df721a6ba2e8a76e2769d307d4fd2632470bd94b0cce4c | 426e12e31044b22918fee7e4d89e8701 |
| T6S1R18 | 1ecd6c0e9b459e91b2a9535ca446dcee1b58fcbc8c7a672a1da875d1a9398195 | e94493acc998068decd6a0a55c8bb835 |

## The command

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <rows T6S1R13..T6S1R18> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/gles2-S1b-02d37ba7
```

then once `--run --rerun-lost-of records/ok3572-c/gles2-S1b-02d37ba7` into
`records/ok3572-c/gles2-S1b-02d37ba7-rerun` for T6S1R14.

The farm's serial server held the console bridge's one client, so the
runner took the console from a file and the session agent did the console
steps through the server (`docs/notes/ok3572-c-uboot-route.md`, "When the
farm's serial server holds the bridge"), with the stop of the plan's
uboot-stop-window item: one message holding a `serial_expect` for Linux's
`reboot: Restarting system` (start offset from `serial_status`) followed by
ten `serial_write` calls of four spaces, so the server sends them as soon as
the line matches; `0` at Forlinx's menu once the output was quiet; then the
row's `typed-lines.txt` in 8-byte chunks with the echo compared before the
line ending: `ext4load mmc 0:8 0x60000000 /yakogl/once-<LABEL>-...bin`
(`13561336 bytes read` on every row that reached the prompt),
`md5sum 0x60000000 0xceedf8` (the host's md5 on every such row) and
`go 0x60000000`. The image ends with its PSCI reset and U-Boot boots Linux
with nothing typed; `board.sh` then sees ssh from a new boot and removes the
staged file. Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written (empty at the end).

## Per row

`tools/board.sh`'s verdict lines, verbatim:

```
board.sh ok3572-c T6S1R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=109s uptime=62s
board.sh ok3572-c T6S1R14 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=39s uptime=31s
board.sh ok3572-c T6S1R15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=156s uptime=93s
board.sh ok3572-c T6S1R16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=252s uptime=186s
board.sh ok3572-c T6S1R17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=189s uptime=121s
board.sh ok3572-c T6S1R18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=135s uptime=79s
```

The rerun of T6S1R14 with `--rerun-lost-of`:

```
board.sh ok3572-c T6S1R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=190s uptime=132s
```

seconds = the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`). Counts are the image's own `deqp: done:` line.

| row | label | Pass | Fail | NotSupported | QualityWarning | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 13 | T6S1R13 | 36 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.3 |
| 14 | T6S1R14 | 108 | 4 | 0 | 0 | `deqp: FAILED (rc=-1)` (rerun) | 5.6 |
| 15 | T6S1R15 | 80 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 12.4 |
| 16 | T6S1R16 | 192 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 15.0 |
| 17 | T6S1R17 | 90 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 14.7 |
| 18 | T6S1R18 | 58 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 3.5 |

No GPU restart, no tiler OOM and no watchdog reset on any row (`osal(mali):
restarts 0 ... tiler OOMs 0 grown, 0 with no chunk ... CS stops refused 0`).

### Not-pass cases

Fail, T6S1R14, fragment compile refused by the code generator:
`texture.mipmap.2d.bias.linear_linear`, `.linear_nearest`,
`.nearest_linear`, `.nearest_nearest` (`yakogl-refusal: compile errno=-134
shader=5 stage=fragment bytes=310: online shaderc: the code generator
refused this fragment shader: Mali(Valhall: a texture look-up other than
texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube
map, ` — the line is cut there by the image's refusal buffer; dEQP: `Failed
to compile shader program at glsTextureTestUtil.cpp:411`). The cube-map bias
cases of the same row (`texture.mipmap.cube.bias.*`) pass.

All names above are under `dEQP-GLES2.functional.`; `cases.tsv` has each one
with its detail.

Other lines seen, not results: T6S1R14 prints one link refusal before its
first case (`glLinkProgram(2): online shaderc: fragment varying 'v_color' is
not declared in the vertex shader`, before any `Test case` line; which
program it is was not looked at); the row's cases all have results. `GL error 0x500 in
glGetIntegerv` lines in T6S1R14, T6S1R16 and T6S1R17 come before passing
cases.

### T6S1R14

The first cycle was not stopped: the first space of the stream was written
after U-Boot's autoboot check, during Linux's own early boot (after the
kernel line `Initialise system trusted keyrings`, about 7 s after `reboot:
Restarting system`). On that cycle the wait and the writes were sent in two
messages, so the agent's own turnaround came between the match and the first
write. U-Boot booted Linux, `board.sh` gave `no_prompt` and removed the
staged file; the four spaces reached the root shell, where they do nothing.
From T6S1R15 on, and on the rerun, the wait and the ten writes went in one
message and the first space was written within the DDR init text (1.0 to
1.3 KB after the reboot line); all five such cycles stopped at Forlinx's
menu. The rerun's result is the row's result.

## Files

- `<LABEL>.console.txt`: the serial console of the row from
  `## Starting application` to the image's last line, redacted by
  `tools/cts/ok3572-tree-slice.py`. The runner's console file was fed from
  the serial server's replies by `tools/console_unescape.py --json` (which
  compares each reply's byte count): the image's part of each cycle in full,
  from U-Boot's prompt to the PSCI reset line, and outside it only the lines
  `board.sh`'s scan reads (SPL's and U-Boot's banners, `Loading
  Environment`, the autoboot line, `Starting kernel ...`).
- `cases.tsv`: `tools/cts/slices.py cases`, from the six consoles.
- `slice.txt`: the slice's header.

## Resets, span

The board rebooted twice per row that ran, both asked for (Linux's
`reboot`, the image's PSCI reset), and once for the missed T6S1R14 cycle.
`back_after` holds the agent's typing and the copying of the console; the
images themselves ran 1.3 to 15.0 s.
