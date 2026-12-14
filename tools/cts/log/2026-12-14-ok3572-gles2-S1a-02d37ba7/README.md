<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S1R01-T6S1R12 on Zephyr from 02d37ba7

Part S1a of the dEQP-GLES2 tree on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): rows T6S1R01 to T6S1R12
of `tools/cts/mali-gles2-tree.txt`, one Zephyr image per row, started from
U-Boot's prompt by `tools/board.sh ok3572-c` through
`tools/cts/ok3572-deqp-images.sh --run`. Run on 2026-12-14, 14:10:31 to
15:16:25 UTC (host clock). Row T6S1R03 has no result: its image never ran
(see "T6S1R03" below).

## What ran, against what

- Images: commit `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`),
  `main`'s tip on the run day, with no change on top. Stage 1
  `tools/cts/deps-env.sh --build --board ok3572_c DEQP_WORK` (VK-GL-CTS
  93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> <LABEL>`; the firmware header is
  made by the image's build from the pinned linux-firmware file (sha256
  a27847ea...).
- Build string: every `.built` line ends `build=02d37ba7a` and every console
  prints `ok3572_deqp: build 02d37ba7a`; Zephyr `af17c0c8aa2a`. Each
  `zephyr.bin` is 13,561,336 bytes (`0xceedf8`); lifetime 600 s plus WDT0's
  22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S1R01 | 3814e8ce1c6c811f794513cd37883fb1b55e2ff391bc5f639fa3ff5025bdc4c8 | 4b00796706e278884693d01313498b0d |
| T6S1R02 | 5591a0bbec33f4cf453662ea36c1d96de37900a2fbe92f503a10f2043c541c96 | 8d3ee657b4b2c569146fdc5a42864da2 |
| T6S1R03 | f1bf8260f2e2effb9e77f0f94763a95738a1b5e0e93ada329c5f98fe4997b24a | 370bd89c3c52261a81c420feff1f7111 (host only; never loaded) |
| T6S1R04 | fed471580b4a79f27525704c77f6158a6932c88f28197348e0a74074caf7c9da | ce6e683275e3348776274b9cceb2535f |
| T6S1R05 | 44b1dd7994fdf41bd11ff40d58f298574b545a644849cb9864ae964f7e6b2f5c | 8d15f745c73866b13974046bb38b257a |
| T6S1R06 | 942275b05517e7aab29cc4de778b2e86c955526619e461f678f0bad985ff7e75 | 97d9a3344fb3e38a80a0626d722389e7 |
| T6S1R07 | a04fe04f446277a3466a4d66670d4a01f339c31c8ae0ebdf1ac7804b42a89035 | 09152ff4ab406d7c90bcc3c3785f526b |
| T6S1R08 | 0068085d173e936e2c723f74ec2b721cddf18a0ba284b961d7b00b8eafc48033 | 47ad29d3debed6abef1d2a7456ca13d2 |
| T6S1R09 | 18d60d96d51a3c8cb6fdd5fbfe3d76516e44f4596e25592931f540579df6af64 | 9d29931bc427107909d37c6c4fe7ea18 |
| T6S1R10 | 65b2cd443223a6a87ff477cdc8ed92d1258b74e68c11a968a87a86522171a08e | 8dd04bcb57334c705b44752b61229823 |
| T6S1R11 | b5683d9c55eb40f8e36156ac07ca6ea9897acd8bcf40987e24dd0b2ecd3c32f2 | dba7c17b05311418c8c444fc4f59439a |
| T6S1R12 | b8aa486f8aaf276a91576629e7ca1bc4ed120530bd2e13a3c03fa6f3829a0849 | 3f78540c938a63e9e9808064633780fe |

## The command

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <rows T6S1R01..T6S1R12> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/gles2-S1a-02d37ba7
```

then twice `--run --rerun-lost-of <the previous out-dir>` for T6S1R03.

The farm's serial server held the console bridge's one client, so the
runner took the console from a file and the session agent did the console
steps through the server (`docs/notes/ok3572-c-uboot-route.md`, "When the
farm's serial server holds the bridge"): the space key after SPL's
`Jumping to U-Boot`, `0` at Forlinx's menu, then the row's
`typed-lines.txt`: `ext4load mmc 0:8 0x60000000 /yakogl/once-<LABEL>-...bin`
(`13561336 bytes read` on every row that reached the prompt),
`md5sum 0x60000000 0xceedf8` (the host's md5 on every such row) and
`go 0x60000000`. The image ends with its PSCI reset and U-Boot boots Linux
with nothing typed; `board.sh` then sees ssh from a new boot and removes the
staged file. Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written.

## Per row

`tools/board.sh`'s verdict lines, verbatim:

```
board.sh ok3572-c T6S1R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=376s uptime=327s
board.sh ok3572-c T6S1R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=541s uptime=492s
board.sh ok3572-c T6S1R03 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=47s uptime=39s
board.sh ok3572-c T6S1R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=212s uptime=171s
board.sh ok3572-c T6S1R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=413s uptime=372s
board.sh ok3572-c T6S1R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=367s uptime=312s
board.sh ok3572-c T6S1R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=150s uptime=113s
board.sh ok3572-c T6S1R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=75s uptime=40s
board.sh ok3572-c T6S1R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=346s uptime=304s
board.sh ok3572-c T6S1R10 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=379s lost=1 uptime=342s
board.sh ok3572-c T6S1R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=114s uptime=74s
board.sh ok3572-c T6S1R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=363s uptime=317s
```

The two attempts at T6S1R03 with `--rerun-lost-of`:

```
board.sh ok3572-c T6S1R03 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=172s uptime=165s
board.sh ok3572-c T6S1R03 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=31s uptime=23s
```

seconds = the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`). Counts are the image's own `deqp: done:` line.

| row | label | Pass | Fail | NotSupported | QualityWarning | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 1 | T6S1R01 | 214 | 2 | 8 | 0 | `deqp: FAILED (rc=-1)` | 9.3 |
| 2 | T6S1R02 | 264 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 8.3 |
| 3 | T6S1R03 | - | - | - | - | not run (no_prompt) | - |
| 4 | T6S1R04 | 101 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 5.2 |
| 5 | T6S1R05 | 392 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.0 |
| 6 | T6S1R06 | 319 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 19.2 |
| 7 | T6S1R07 | 63 | 10 | 16 | 0 | `deqp: FAILED (rc=-1)` | 1.1 |
| 8 | T6S1R08 | 0 | 0 | 1 | 0 | `deqp: OK (rc=0)` | 0.2 |
| 9 | T6S1R09 | 349 | 0 | 9 | 3 | `deqp: OK (rc=0)` | 8.1 |
| 10 | T6S1R10 | 394 | 2 | 0 | 0 | `deqp: FAILED (rc=-1)` | 1.3 |
| 11 | T6S1R11 | 40 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.1 |
| 12 | T6S1R12 | 248 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 10.5 |

No GPU restart, no tiler OOM and no watchdog reset on any row that ran
(`osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no chunk ... CS
stops refused 0`).

### Not-pass cases

Fail:

- T6S1R01, link refused by the fragment code generator (Valhall: a
  fragment operand of a form or in a place no reference draws):
  `attribute_location.bind.vec2`, `attribute_location.bind_time.reattach`.
- T6S1R07, fragment compile refused (arithmetic other than `+ - *` not
  lowered): `flush_finish.finish`, `.finish_wait`, `.flush`, `.flush_wait`,
  `.wait`.
- T6S1R07, vertex refusal (a uniform past the FAU's 128 words, not lowered
  yet; `GL_INVALID_OPERATION`): `light_amount.10omni`, `.12omni`,
  `.14omni`, `.16dir`, `.16omni`.
- T6S1R10, mediump fragment uniform / highp sampler refusals:
  `state_query.shader.program_active_uniform_types` (`got invalid value`),
  `state_query.shader.uniform_value_sampler` (`Failed to compile shader`).

NotSupported:

- T6S1R01: 8 `clip_control.*` (`Required extension EXT_clip_control is not
  supported`).
- T6S1R07: 16 `multisample.*` (`No multisample buffers`).
- T6S1R08: `multisampled_render_to_texture.readpixels`
  (`EXT_multisampled_render_to_texture is not supported`).
- T6S1R09: 9 `negative_api.texture.compressedtexsubimage2d_*` (`No suitable
  compressed formats found`).

QualityWarning (T6S1R09): `rasterization.interpolation.basic.lines`,
`.projected.lines`, `.projected.lines_wide` (`Interpolation was calculated
using projected coordinateds`).

All names above are under `dEQP-GLES2.functional.`; `cases.tsv` has each one
with its detail.

### T6S1R10's done_lossy and the same interleave in T6S1R12

The image's watchdog line `yakogl-wdt: ok3572_c first feed at 1000 ms` is
printed from another context and landed inside a result line on both rows,
on the board's own UART (the copy is byte for byte):

```
deqp: Pyakogl-wdt: ok3572_c first feed at 1000 ms
ass dEQP-GLES2.functional.state_query.shader.precision_vertex_mediump_int
```

```
deqp: Pass dEQP-GLES2.functional.texture.filyakogl-wdt: ok3572_c first feed at 1000 ms
tering.2d.linear_mipmap_linear_linear_repeat_etc1
```

`board.sh` counted the first as one lost result (`lost=1`); the
`  Pass (Pass)` line under each and the image's own totals say both
passed. `cases.tsv` has neither of the two cases, since the result line
cannot be read.

### T6S1R03

The image never ran: on all three cycles the space key reached U-Boot after
its autoboot check (`Hit key to stop autoboot('SPACE'):  0`), so U-Boot
booted Linux, `board.sh` gave `no_prompt` and removed the staged file. The
key was sent through the farm's serial server after the agent saw SPL's
`Jumping to U-Boot` (and, on the third cycle, `Trying fit image at`); the
round trip was longer than U-Boot's time from SPL to the autoboot check.
The same timing stopped U-Boot on the other eleven rows. No result exists
for this row; nothing about the image is known from this run.

## Files

- `<LABEL>.console.txt`: the serial console of the row from
  `## Starting application` to the image's last line, redacted by
  `tools/cts/ok3572-tree-slice.py`. The runner's console file was fed from
  the serial server's replies by `tools/console_unescape.py --json` (which
  compares each reply's byte count): the image's part of each cycle in full,
  and outside it only the lines `board.sh`'s scan reads (SPL's banner, the
  prompt, `Starting kernel ...`). On T6S1R02 one reply was written 142
  bytes past its own end; those bytes were checked against the server's
  bytes at the same offsets and are the console's own, so the file stays
  contiguous. One byte of boot ROM text outside the image's part (not in
  this slice) is not UTF-8 and was written as U+FFFD.
- `cases.tsv`: `tools/cts/slices.py cases`, from the eleven consoles.
- `slice.txt`: the slice's header.

## Resets, span

The board rebooted twice per row that ran, both asked for (Linux's
`reboot`, the image's PSCI reset), and once per T6S1R03 cycle.
`back_after` holds the agent's typing and the copying of the console; the
images themselves ran 0.2 to 19.2 s.
