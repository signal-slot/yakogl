<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S2R01-T6S2R14 on Zephyr from cb2fcc91

Rows T6S2R01 to T6S2R14 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's
`# image` rows, unchanged; `fragment_ops` and `shaders.operator`) on the
Forlinx OK3572-C (Rockchip RK3572, Mali-G310, GPU_ID 0xacb41000; board issue
#27010): one Zephyr image per row, started from U-Boot's prompt by
`tools/board.sh ok3572-c`. Run on 2026-12-14, 22:49 to 23:21 UTC (host
clock; the board's clock read 2026-12-15 in its own time zone).

## What ran, against what

- Images: `origin/main` at `cb2fcc91`
  (`cb2fcc9128c485f53b1c795060ed1f915afce8e4`), fetched from GitHub when the
  session began, the tree unchanged. Stage 1
  `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c` (built on the
  day, exit 0), stage 2 `tools/cts/ok3572-deqp-images.sh --keep-going
  tools/cts/mali-gles2-tree.txt <img-dir> T6S2R01 ... T6S2R14` (all fourteen
  `rc=0`).
- Build string: every `.built` line ends `build=cb2fcc912` and every console
  prints `ok3572_deqp: build cb2fcc912`; Zephyr `af17c0c8aa2a`; the CSF
  firmware header from the pinned linux-firmware file; lifetime 600 s plus
  WDT0's 22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) | bytes |
|---|---|---|---|
| T6S2R01 | 42e645c7c29b407e37991711adf47fa35d9cc19f08ef36785391f5cd22e7594e | 0a49bddc60ce232c7ae0651e4cc84392 | 13688312 |
| T6S2R02 | e13bf32bac27a360953f2b3c682d44d65969f16eaaa6df18e67d96de187fd28a | d19b67b12d3ee42a44aa85d588097c0b | 13651448 |
| T6S2R03 | e87f3ff1ef7359b97a7602be2264633db55ce83e76a081915540b18c88892e36 | 67e49f6c91771924810825c89d8e974e | 13602296 |
| T6S2R04 | bb93980ea8b1bdd2619b26507b2a61087dd5a9c4c0ae41445f67a3b0a9568cb2 | 4c89865913a6e4bf53065ebf9d271d43 | 13610488 |
| T6S2R05 | de730ef76c103db7f4a42b9f199e71b3791b87f0ef605c84c70aa4424ac5c3ca | 5e5c0888bdb61e0650f67320defdb97a | 13667832 |
| T6S2R06 | 15c8db5515ae76824499034eac3e027d404098e3d656db86efc9c9109944a122 | f762fd0bba36e32b40fb3684703fbe01 | 13610488 |
| T6S2R07 | 329b3b8d2768558aba59cab98b34eb5475908e11c5e5e9cefff8e6950d5e2f8c | 0b9b4964980af3c01a1f1d4b1cce5493 | 13602296 |
| T6S2R08 | c3f135d40fbdbb46549ca0630135f69a10737b9de6fef6164ec7efaf93ba7f3a | c201b0fff0e52adcc350d94d951473e6 | 13602296 |
| T6S2R09 | 1821b863c2edf3217f0ce3dedbae196cc31c039eeef7bfb17f1d49e93aa4a62f | a1997db1e61a66dfde95e2291b1ed2d5 | 13602296 |
| T6S2R10 | 63b6178f86e89898c28f1baf3dd7531a1bcc2ff8df5981422a513298a6d1b0bb | 2b918254f71ba89c14f155ed29737e10 | 13602296 |
| T6S2R11 | 6a144f1ad8c7862241e06de70dc0f7235595a9d44c8d8735f95172b40c01d2f3 | 5a7ceacf7235aeb608da2a79f5add566 | 13602296 |
| T6S2R12 | 01f7601f2827c60aff8aeecd3b17c218d9fbb1d1efc060030190585c2621d8b0 | 12e94f7464ebb4eb85b28f652523315f | 13602296 |
| T6S2R13 | 11d719b1ed0d333a148856bad13801a55d9e9af8751dd6f418f00fc8ef6f7afd | 74007ce9ed0494c92b3b199c9b7ce25f | 13602296 |
| T6S2R14 | 17f40ccdf12d465a4023798e9dc3b81172710178d2d451f8961d6956e71a39d5 | faaa32202ff217c3916103ab4f854592 | 13602296 |

## The command

```
BOARD_UART=file:<path> OK3572_IMAGE_CONSOLE=pstore BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <labels> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree
```

The command was run once per row, or for two rows together (T6S2R01 and
T6S2R02), each as soon as that row's image was built. Every run went into the
same record directory. The board came from the lease (`RESOURCE_OK3572_C_SSH`).
The farm's serial server held the console bridge, so each row ran in file
mode (`docs/notes/ok3572-c-uboot-route.md`, "When the farm's serial server
holds the bridge" and "The image's console through pstore").

Through the server, the session agent sent the space key from SPL's line
`U-Boot SPL board init` on and `0` at Forlinx's menu. It then typed the
row's `typed-lines.txt`: `ext4load mmc 0:8 0x60000000
/yakogl/once-<LABEL>-...bin` (the image's byte count was read on every row),
`md5sum 0x60000000 <size-1>` (the host's md5 on every row) and
`go 0x60000000`. Each line was sent whole without a line ending, and its
echo was compared before the line ending went. `reset` was never needed.
Every cycle (14 of 14) was stopped at U-Boot on the first try.

Only U-Boot's banner line and the range from the prompt before `ext4load`
to the line `OK3572:B console up` were copied from the server into the
console file. `tools/console_unescape.py --json --since <offset>` copied
them, one reply each. The image ends with its PSCI reset, and U-Boot then
boots Linux with nothing typed. `board.sh` waits for ssh from a new boot.
It then reads the image's console from `/sys/fs/pstore/console-ramoops-0`
into `image-console.txt` and removes the staged file.

Nothing was stored in U-Boot's environment and nothing but `/userdata/yakogl`
was written; the directory was empty at the end. The power unit
`ok3572-c-kvm-power` was not used.

## Per row

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S2R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=73s uptime=21s
board.sh ok3572-c T6S2R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=110s uptime=51s
board.sh ok3572-c T6S2R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=69s uptime=33s
board.sh ok3572-c T6S2R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=80s uptime=21s
board.sh ok3572-c T6S2R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=91s uptime=22s
board.sh ok3572-c T6S2R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=80s uptime=24s
board.sh ok3572-c T6S2R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=61s uptime=20s
board.sh ok3572-c T6S2R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=69s uptime=24s
board.sh ok3572-c T6S2R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=71s uptime=25s
board.sh ok3572-c T6S2R10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=21s
board.sh ok3572-c T6S2R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=23s
board.sh ok3572-c T6S2R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=61s uptime=21s
board.sh ok3572-c T6S2R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=60s uptime=20s
board.sh ok3572-c T6S2R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=20s
```

seconds: the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`).

| row | label | cases | Pass | Fail | NotSupported | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 25 | T6S2R01 | 400 | 400 | 0 | 0 | `deqp: OK (rc=0)` | 11.0 |
| 26 | T6S2R02 | 239 | 239 | 0 | 0 | `deqp: OK (rc=0)` | 6.5 |
| 27 | T6S2R03 | 196 | 196 | 0 | 0 | `deqp: OK (rc=0)` | 8.2 |
| 28 | T6S2R04 | 400 | 400 | 0 | 0 | `deqp: OK (rc=0)` | 28.6 |
| 29 | T6S2R05 | 400 | 400 | 0 | 0 | `deqp: OK (rc=0)` | 38.5 |
| 30 | T6S2R06 | 288 | 250 | 38 | 0 | `deqp: FAILED (rc=-1)` | 27.6 |
| 31 | T6S2R07 | 372 | 271 | 101 | 0 | `deqp: FAILED (rc=-1)` | 11.9 |
| 32 | T6S2R08 | 372 | 361 | 11 | 0 | `deqp: FAILED (rc=-1)` | 15.9 |
| 33 | T6S2R09 | 398 | 378 | 20 | 0 | `deqp: FAILED (rc=-1)` | 14.9 |
| 34 | T6S2R10 | 374 | 342 | 32 | 0 | `deqp: FAILED (rc=-1)` | 13.7 |
| 35 | T6S2R11 | 400 | 274 | 126 | 0 | `deqp: FAILED (rc=-1)` | 12.3 |
| 36 | T6S2R12 | 336 | 265 | 71 | 0 | `deqp: FAILED (rc=-1)` | 11.4 |
| 37 | T6S2R13 | 361 | 315 | 46 | 0 | `deqp: FAILED (rc=-1)` | 13.0 |
| 38 | T6S2R14 | 336 | 331 | 5 | 0 | `deqp: FAILED (rc=-1)` | 12.7 |

Every row printed `deqp: summary: <n> cases begun, <n> with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no chunk
... CS stops refused 0`. No row hung, faulted or was reset by WDT0.

Every Fail is a shader that the online compiler refused with errno -134.
The line before each `deqp: Fail` is a refusal of the form
`yakogl-refusal: compile errno=-134 ... the code generator refused this
<stage> shader: Mali(Valhall: ...)`. No image came out wrong. The refusals
before the Fails, counted:

| Fails | stage | what the code generator refused |
|---|---|---|
| 219 | vertex 125, fragment 94 | arithmetic other than +, -, * and a dot or matrix product |
| 109 | fragment | a gl_FragColor lane other than the varying's own lane or a constant |
| 41 | vertex | a fused multiply-add other than a matrix product's |
| 41 | fragment | a fragment shader operand of a form or in a place no reference draws |
| 22 | fragment | a fragment shader that mixes highp and mediump or lowp float values |
| 11 | fragment | control flow (if, a loop, a return before the end) |
| 4 | vertex | a constant product in a shape Mesa's algebraic rules move or fold |
| 2 | fragment | a mediump fragment shader uniform other than float/vec2/vec3/vec4/vec4 array/int |
| 1 | fragment | an integer or boolean value |

The case names are the `Fail` lines of `cases.tsv`. Each one's refusal is
the line before its `deqp: Fail` in the row's console.

## Files

- `<LABEL>.console.txt`: the row's console from U-Boot's `## Starting
  application` line to the image's last line, redacted by
  `tools/cts/ok3572-tree-slice.py`; three `#` lines head each file. The
  lines up to `OK3572:B console up` are the serial console. Every line after
  it is the image's own copy in pstore (`image-console.txt`, its first line
  being that same `OK3572:B` line). `ok3572-tree-slice.py` and
  `ok3572_tree_row.py` read only a run directory's `console.txt`. So the
  writer was given copies of the run directories in which `console.txt` is
  these two parts joined, and each row's verdict was read again from that
  (all 14 `done`). The run directories themselves were left as `board.sh`
  wrote them.
- `cases.tsv`: `tools/cts/slices.py cases`, from the fourteen consoles.
- `slice.txt`: board, set, commit, date and the rows.
