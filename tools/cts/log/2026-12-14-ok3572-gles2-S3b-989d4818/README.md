<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S3R13-T6S3R24 on Zephyr from 989d4818

Rows T6S3R13 to T6S3R24 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's
`# image` rows, unchanged) on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): one Zephyr image per row,
started from U-Boot's prompt by `tools/board.sh ok3572-c`. Run on
2026-12-14, 20:08:55 to 20:28 UTC (host clock; the board's clock read
2026-12-15 04:xx in its own time zone).

## What ran, against what

- Images: `origin/main` at `989d4818`
  (`989d48186df588f5541943ba35f447925780cdf9`), fetched from GitHub when the
  session began, the tree unchanged. Stage 1
  `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c` (built on the
  day, exit 0), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> T6S3R13 ... T6S3R24` (all twelve
  `rc=0`).
- Build string: every `.built` line ends `build=989d48186` and every console
  prints `ok3572_deqp: build 989d48186`; Zephyr `af17c0c8aa2a`; the CSF
  firmware header from the pinned linux-firmware file (sha256
  a27847ea...); lifetime 600 s plus WDT0's 22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) | bytes |
|---|---|---|---|
| T6S3R13 | 6f1c2ea36463cdd261e006324c02bda7987d2e6e794c96a3ae86153392b54768 | c6ca6a53413cad2f4809acecd23d4a83 | 13590008 |
| T6S3R14 | c1031c54e61f4b212fb989ed5af079a827c34431eb2a793b1ed591507203ace1 | c7f7977b7dad32993ae2170a0130d555 | 13590008 |
| T6S3R15 | 31f770698578cc427e3d8f79231bcebfd5e30e6fbd363204e54d1e074c3f7e81 | c51213090e913ca580d11de29191961b | 13590008 |
| T6S3R16 | bd6154ea3363813b62235c7b0c3adf960c35aef3d9985b43d57236641eb27eee | 0a44782a740397fb2573ef1f5e2f4560 | 13590008 |
| T6S3R17 | eee0bd2a1c0b285f7c370dd40b07ae8221aa4201dd3835b78272564cbb216b8e | 3a4cd04830f6a09146372e5a13b2d03d | 13590008 |
| T6S3R18 | 8878f6aa1798636f057d1a28d6c155d0ff4c432e3f3e96a4cd0de52262e3dec9 | 2a01a4a344ab715ca6f2d007fa63e829 | 13590008 |
| T6S3R19 | 2689be8c21c11f8c72989118e2f318dc9e57150e56beff48e4afb89999504853 | 1124e59eb49ac1945a2890115c304b8f | 13590008 |
| T6S3R20 | 0e52ed17ca308f2584c1c1914d2c962718199f8094f1d1a60ba521cba3142ffc | bc30c32b39c30a9b6e12a87fcfc93241 | 13590008 |
| T6S3R21 | 949737c7cc3dbc01a6f98afcd6c127bf17bf0e26c43fd62cb585f394e8af10af | 89dfa8b7dc414235005d1c0b08ed9653 | 13590008 |
| T6S3R22 | b924a155aff467743633b42c02f1d61ed422b67ededa40b6da16f99abb4676e4 | 567232d5587c19d264918ce2eed55741 | 13590008 |
| T6S3R23 | 41d241403088146dddf263df67dad7e826b0c9209ffcd3cf5d9206fa593c1838 | ea4976613a1977c3110fd6181b2644e4 | 13651448 |
| T6S3R24 | 371c76475555f91ec654cc11a9fa4b0306949b1faa61ba5ffff62d8e9f961a05 | d29cce9a508d0bfeefcc6c63fbb9e588 | 13626872 |

## The command

```
BOARD_UART=file:<path> tools/cts/ok3572-deqp-images.sh --run --rows <T6S3R13..T6S3R24> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree
BOARD_UART=file:<path> tools/cts/ok3572-deqp-images.sh --run \
    --rerun-lost-of records/ok3572-c/mali-gles2-tree \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree-rerun
```

The board came from the lease (`RESOURCE_OK3572_C_SSH`). The farm's serial
server held the console bridge, so each row ran in file mode
(`docs/notes/ok3572-c-uboot-route.md`, "When the farm's serial server holds
the bridge"). Through the server the session agent typed the space key, `0`
at Forlinx's menu, and the row's `typed-lines.txt` in 8-byte chunks, with
each echo compared before the line ending: `ext4load mmc 0:8 0x60000000
/yakogl/once-<LABEL>-...bin` (the image's byte count read on every row),
`md5sum 0x60000000 <size-1>` (the host's md5 on every row) and
`go 0x60000000`. `reset` was never needed. The server's replies were
appended to the console file by `tools/console_unescape.py --json`, each one
starting where the last ended.

The image ends with its PSCI reset, and U-Boot boots Linux with nothing
typed. `board.sh` then sees ssh from a new boot and removes the staged file.
Nothing was stored in U-Boot's environment and nothing but `/userdata/yakogl`
was written; the directory was empty at the end. The power unit
`ok3572-c-kvm-power` was not used.

Spaces sent from U-Boot proper's banner reached the board after the
autoboot check on the first cycle, so U-Boot booted Linux (T6S3R13,
`no_prompt`). Every later cycle sent the keys from SPL's `Jumping to
U-Boot(...)` line, before BL31 and OP-TEE print theirs. They waited in the UART FIFO and
stopped the autoboot every time (12 of 12). Forlinx's menu repeats once per
extra key, and `0` then leaves it.

## Per row

`tools/board.sh`'s verdict lines, verbatim. The first T6S3R13 line is the
cycle not stopped at U-Boot (the image never ran); its rerun is the last
line.

```
board.sh ok3572-c T6S3R13 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=37s uptime=30s
board.sh ok3572-c T6S3R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=79s uptime=22s
board.sh ok3572-c T6S3R15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=68s uptime=20s
board.sh ok3572-c T6S3R16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=57s uptime=19s
board.sh ok3572-c T6S3R17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=66s uptime=22s
board.sh ok3572-c T6S3R18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=62s uptime=22s
board.sh ok3572-c T6S3R19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=67s uptime=22s
board.sh ok3572-c T6S3R20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=57s uptime=16s
board.sh ok3572-c T6S3R21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=19s
board.sh ok3572-c T6S3R22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=60s uptime=21s
board.sh ok3572-c T6S3R23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=67s uptime=21s
board.sh ok3572-c T6S3R24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=64s uptime=22s
board.sh ok3572-c T6S3R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=59s uptime=17s
```

seconds: the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`).

| row | label | cases | Pass | Fail | NotSupported | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 13 | T6S3R13 | 144 | 129 | 15 | 0 | `deqp: FAILED (rc=-1)` | 5.6 |
| 14 | T6S3R14 | 200 | 27 | 173 | 0 | `deqp: FAILED (rc=-1)` | 10.9 |
| 15 | T6S3R15 | 300 | 191 | 109 | 0 | `deqp: FAILED (rc=-1)` | 8.1 |
| 16 | T6S3R16 | 100 | 74 | 26 | 0 | `deqp: FAILED (rc=-1)` | 2.9 |
| 17 | T6S3R17 | 300 | 136 | 164 | 0 | `deqp: FAILED (rc=-1)` | 6.8 |
| 18 | T6S3R18 | 200 | 93 | 107 | 0 | `deqp: FAILED (rc=-1)` | 4.2 |
| 19 | T6S3R19 | 300 | 228 | 72 | 0 | `deqp: FAILED (rc=-1)` | 8.7 |
| 20 | T6S3R20 | 100 | 79 | 21 | 0 | `deqp: FAILED (rc=-1)` | 2.9 |
| 21 | T6S3R21 | 200 | 114 | 86 | 0 | `deqp: FAILED (rc=-1)` | 5.0 |
| 22 | T6S3R22 | 200 | 47 | 153 | 0 | `deqp: FAILED (rc=-1)` | 3.3 |
| 23 | T6S3R23 | 400 | 321 | 79 | 0 | `deqp: FAILED (rc=-1)` | 10.7 |
| 24 | T6S3R24 | 248 | 234 | 14 | 0 | `deqp: FAILED (rc=-1)` | 7.9 |

Every row printed `deqp: summary: <n> cases begun, <n> with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no chunk
... CS stops refused 0`. No row hung, faulted or was reset by WDT0.

Every Fail is a shader that the online compiler refused with errno -134
(`yakogl-refusal: compile|link errno=-134 ... the code generator refused
this <stage> shader: Mali(Valhall: ...)`). No image came out wrong. The
refusal before each Fail, counted:

| Fails | stage | what the code generator refused |
|---|---|---|
| 487 | fragment 340, vertex 147 | arithmetic other than +, -, * and a dot or matrix product |
| 123 | fragment | a gl_FragColor lane other than the varying's own lane or a constant |
| 111 | fragment | a fragment shader operand of a form or in a place no reference draws |
| 61 | fragment | a texture coordinate other than a vec2 varying read whole or two constants |
| 45 | fragment | a mediump fragment shader uniform other than float/vec2/vec3/vec4 |
| 37 | fragment, vertex | control flow (if, a loop, a return before the end) |
| 36 | vertex | a fused multiply-add other than a matrix product's |
| 50 | vertex 32, fragment 18 | a constant product in a shape Mesa's algebraic rules move or fold |
| 15 | vertex | attribute numbering that waits for a Mesa back-end fold |
| 11 | fragment | a texture look-up other than texture2D(sampler2D, coordinate) |
| 9 | fragment | a fragment shader mixing highp with mediump or lowp |
| 34 | both | 13 smaller kinds (-0.0 through a variable, addition chains, integer or boolean values, fp16 gl_FragCoord, varying placement at link, precision class unknown, ...) |

The case names are the `Fail` lines of `cases.tsv`; each one's refusal is
the line before its `deqp: Fail` in the row's console.

## Files

- `<LABEL>.console.txt`: the serial console of the row from `## Starting
  application` to the image's last line, the best capture of each row
  (`tools/cts/ok3572-tree-slice.py`, which takes T6S3R13 from the rerun),
  redacted by that writer. Three `#` lines head each file.
- `cases.tsv`: `tools/cts/slices.py cases`, from the twelve consoles.
- `slice.txt`: board, set, commit, date and the rows.

Each reply written to the console file came out 2 bytes per boot longer
than the reply's byte count (`console_unescape.py`'s warning). The cause is
one byte that is not UTF-8, printed by the pre-loader just before its `DDR
...` line on every boot. The server gives it as U+FFFD, 3 bytes in place of
1. It falls outside the image's lines that this slice keeps.
