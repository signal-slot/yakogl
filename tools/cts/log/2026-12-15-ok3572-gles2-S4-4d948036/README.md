<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S4R01-T6S4R08 on Zephyr from 4d948036

Rows T6S4R01 to T6S4R08 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's
`# image` rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): one Zephyr image per row,
started from U-Boot's prompt by `tools/board.sh ok3572-c`. Run on
2026-12-15, 04:35 to 05:07 UTC (host clock).

## What ran, against what

- Images: `origin/main` at `4d948036`
  (`4d94803622811c7f982c8370a0e37eff8373352b`), fetched from GitHub when the
  session began, the tree unchanged. Stage 1
  `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c` (built on the
  day, exit 0), stage 2 `tools/cts/ok3572-deqp-images.sh --keep-going
  tools/cts/mali-gles2-tree.txt <img-dir> T6S4R01 ... T6S4R08` (all eight
  `rc=0`).
- Build string: every `.built` line ends `build=4d9480362` and every console
  prints `ok3572_deqp: build 4d9480362`; Zephyr `af17c0c8aa2a`; the CSF
  firmware header made by the image's build from the pinned linux-firmware
  file; lifetime 600 s plus WDT0's 22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) | bytes |
|---|---|---|---|
| T6S4R01 | b8d9cbd3f14e9c818ddcba3fce3cad3b659949a57d7d14cc94ef923e1eea95a3 | 56565e7f1b44a918f1f482c9ab1e6f9d | 13618680 |
| T6S4R02 | 7739534c80fc0840b528d8952db3c96a0e51ed257804cb8a465b34dc7355fe94 | a514a063da189b556e5cf5c93778a92c | 13618680 |
| T6S4R03 | 025e4a049d1e01a70b5d3e705d1ba70310973fbd5b282a0bfde8bd9375370404 | 0369b4ed0157be912ccd19836c9813b7 | 13618680 |
| T6S4R04 | fbc8899b3df7a9995547cbfdb40fdb0c93cfb7c74131a0041089898ac61174af | f0088df2a7d9797e82b4d1bb8b7ab34b | 13618680 |
| T6S4R05 | c4c022c62223faaa889d10dc271585afef2400020672d5b6592f9c96ccc9f303 | b20fbe57762eee5e17929e342edd4bb1 | 13618680 |
| T6S4R06 | 231af6aea26e1d5e168dc61b93f4258e22c9c71c4ace7d6c5a085d60ccbe7e4d | 2994afd3f43df29b24c3c93493448477 | 13622776 |
| T6S4R07 | dde03fe8a7ff1fc33b26f79c51da1fdbc0c3a406b978f3fb1a7cc6d3f475b952 | 8d5f9642ee02a145761b4cf5992ed72f | 13618680 |
| T6S4R08 | 3a6d2bb92c021b1d79baa01468bec187c5de31a77dab291373c6291933542172 | 1dfbc52e826a441b0c23a988bbff71af | 13618680 |

## The command

One `--run` per row, all into the same record directory, each started as
soon as its image was built:

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <one label> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree
```

The board came from the lease (`RESOURCE_OK3572_C_SSH`). The farm's serial
server held the console bridge's one client, so each row ran in file mode
(`docs/notes/ok3572-c-uboot-route.md`, "When the farm's serial server holds
the bridge"). The session agent's steps were made by a small client of the
leased serial server, kept outside the tree:

- after `t_reboot` appeared in the row's `meta.txt`, the wait for U-Boot
  proper's banner from the server's current offset, three writes of four
  spaces, the wait for `Loading Environment` and six writes of two spaces;
  `0` at Forlinx's menu until the prompt `=> `;
- the row's `typed-lines.txt`, each line written in 8-byte chunks without a
  line ending, its echo matched, then the line ending: `ext4load mmc 0:8
  0x60000000 /yakogl/once-<LABEL>-...bin` (the image's byte count read on
  every row), `md5sum 0x60000000 <size>` (the host's md5 on every row) and
  `go 0x60000000`. `reset` was never needed.

U-Boot stopped on the first cycle of every row (8 of 8). The image ends
with its PSCI reset, and U-Boot boots Linux with nothing typed;
`board.sh` then sees ssh from a new boot and removes the staged file.
Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written; the directory was empty at the end. The
power unit `ok3572-c-kvm-power` was not used.

The console file is the server's whole output from before the first row
on, every `serial_read` reply appended by `tools/console_unescape.py
--json --since <offset>` (each reply starting where the last ended), so
each row's console is the UART's own bytes; the image's console was not
taken from pstore.

## Per row

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S4R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=20s
board.sh ok3572-c T6S4R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=43s uptime=20s
board.sh ok3572-c T6S4R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=39s uptime=16s
board.sh ok3572-c T6S4R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=35s uptime=16s
board.sh ok3572-c T6S4R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=34s uptime=16s
board.sh ok3572-c T6S4R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=169s uptime=149s
board.sh ok3572-c T6S4R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=40s uptime=20s
board.sh ok3572-c T6S4R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=34s uptime=16s
```

On T6S4R06 Linux's ssh answered 149 s after its boot (uptime), not about
20 s as on the other rows; the image itself had ended normally (its PSCI
reset at 5816 ms). The slice does not say why Linux was slow that boot.

seconds: the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`).

| row | label | cases | Pass | Fail | NotSupported | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 69 | T6S4R01 | 395 | 350 | 45 | 0 | `deqp: FAILED (rc=-1)` | 9.0 |
| 70 | T6S4R02 | 367 | 325 | 42 | 0 | `deqp: FAILED (rc=-1)` | 8.9 |
| 71 | T6S4R03 | 380 | 315 | 65 | 0 | `deqp: FAILED (rc=-1)` | 9.2 |
| 72 | T6S4R04 | 307 | 281 | 22 | 4 | `deqp: FAILED (rc=-1)` | 6.3 |
| 73 | T6S4R05 | 480 | 459 | 21 | 0 | `deqp: FAILED (rc=-1)` | 4.3 |
| 74 | T6S4R06 | 404 | 393 | 11 | 0 | `deqp: FAILED (rc=-1)` | 5.8 |
| 75 | T6S4R07 | 366 | 351 | 12 | 3 | `deqp: FAILED (rc=-1)` | 6.4 |
| 76 | T6S4R08 | 122 | 78 | 27 | 17 | `deqp: FAILED (rc=-1)` | 4.2 |

Every row printed `deqp: summary: <n> cases begun, <n> with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no chunk
... CS stops refused 0`. No row hung, faulted or was reset by WDT0.

## Not passed, by the cause the console shows

Each case's first `yakogl-refusal` (or GL error) line printed while it ran,
grouped by the code generator's words (cut short):

| cases | status | stage | what the code generator refused |
|---|---|---|---|
| 96 | Fail | fragment | arithmetic other than +, -, * and a dot or matrix product |
| 33 | Fail | fragment | fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract |
| 30 | Fail | vertex | arithmetic other than +, -, * and a dot or matrix product |
| 16 | Fail | fragment | a fragment shader operand of a form or in a place no reference draws |
| 12 | Fail | vertex | a constant product in a shape Mesa's algebraic rules move or fold |
| 11 | Fail | fragment | a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int ... |
| 11 | Fail | fragment | a gl_FragColor lane other than the varying's own lane or a constant |
| 9 | Fail | fragment | control flow (if, a loop, a return before the end) |
| 9 | Fail | vertex | a fused multiply-add other than a matrix product's |
| 5 | Fail | vertex | a loop in a vertex shader |
| 4 | Fail | vertex | control flow (if, a loop, a return before the end) |
| 4 | Fail | vertex | three or more additions or multiplications in a chain |
| 3 | Fail | fragment | a constant product in a shape Mesa's algebraic rules move or fold |
| 1 | Fail | fragment | three or more additions or multiplications in a chain |
| 1 | Fail | - | `GL error 0x500 in glGetIntegerv` (`shaders.builtin_variable.max_draw_buffers_fragment`) |
| 5 | NotSupported | fragment | arithmetic other than +, -, * and a dot or matrix product |
| 4 | NotSupported | vertex | a loop in a vertex shader |
| 4 | NotSupported | fragment | a loop Mesa keeps (a run-time bound) in a mediump fragment shader |
| 3 | NotSupported | fragment | a discard other than a highp fragment shader's `if (a < b) discard;` |
| 3 | NotSupported | fragment | a loop past Mesa's unroll limits or with two run-time breaks ... |
| 2 | NotSupported | vertex | a varying lane computed from no attribute |
| 1 | NotSupported | fragment | control flow |
| 1 | NotSupported | fragment | a gl_FragColor lane other than the varying's own lane or a constant |
| 1 | NotSupported | fragment | a mediump fragment shader uniform other than ... |

No image came out wrong: every Fail but one is a shader the online compiler
refused (errno -134), and the one other is the GL error above. The case
names are the `Fail` and `NotSupported` lines of `cases.tsv`; each one's
refusal is the line before its `deqp: <Status>` in the row's console.

## Files

- `<LABEL>.console.txt`: the serial console of the row from `## Starting
  application` to the image's last line (`tools/cts/ok3572-tree-slice.py`),
  redacted by that writer. Three `#` lines head each file.
- `cases.tsv`: `tools/cts/slices.py cases`, from the eight consoles.
- `slice.txt`: board, set, commit, date and the rows.
