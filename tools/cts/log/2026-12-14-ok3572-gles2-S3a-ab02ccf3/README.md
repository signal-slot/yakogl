<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S3R01-T6S3R12 on Zephyr from ab02ccf3

Rows T6S3R01 to T6S3R12 of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's
`# image` rows, unchanged: shaders.indexing, shaders.loops up to
while_constant_iterations, shaders.matrix) on the Forlinx OK3572-C (Rockchip
RK3572, Mali-G310; board issue #27010), one Zephyr image per row, started
from U-Boot's prompt by `tools/board.sh ok3572-c`. Plan #453, item
gles2-s3a. Run on 2026-12-14, 20:55:48 to 21:46:40 UTC (host clock).

## What ran, against what

- Images: `origin/main` at `ab02ccf3`
  (`ab02ccf382a2c9990c480a04c4fb85c2d2e38355`), the checkout as it was,
  nothing on top. Stage 1 `tools/cts/deps-env.sh --build DEQP_WORK --board
  ok3572_c` (VK-GL-CTS 93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> T6S3R01 ... T6S3R12`. T6S3R08 to
  T6S3R12 were built by a second call of the same command after the first
  was stopped at T6S3R08 (its partial build directory removed, nothing
  else changed).
- Build string: every `.built` line ends `build=ab02ccf38` and every
  console prints `ok3572_deqp: build ab02ccf38` (Zephyr `af17c0c8aa2a`).
  Each `zephyr.bin` is 13,598,200 bytes; `ext4load` read 13598200 bytes on
  every row.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S3R01 | e234f66880433628a418a3f0c8741dca0f1c97496f1ee8913046dd0687e9bb95 | f788eaa490eb3ed3200283c605efae8e |
| T6S3R02 | 428553c62b066e3b4e2eb657d1d5844dc4d0ffb07bcbf64a6812c3cafcf564af | ca863520d7370947d3a6705c42063708 |
| T6S3R03 | 7ff049507f63e9d0c9f902913a7182264fca2003652c653eb7cbab1899275bf0 | 1f4623fcfaa49f588daa44fbd81bf00c |
| T6S3R04 | 5d71ca7de677e63b8000f84f09105c89ce43937d58b4baa74d26be1bb4802940 | 6fdfa20b816ec448b6c5a2b0242c0e4c |
| T6S3R05 | 6ebf02bac436dc99ce9285f25c5d812e8ae2507a8ebaa214c8c658678f92eb20 | 70b4ac7156c5e06a7538401ea52c5878 |
| T6S3R06 | 2ea65ec59aedee7595173ad61576cef4eb68f8c0a07b9f1d5f4769ae190ae241 | d711cdadef712c525b19255406546489 |
| T6S3R07 | a11275f439285a75daf905bbed3f2932d5d00469eadaeded114a957a843d1dd2 | 6c6fad02ea87b5bdfa6723946e51ba6f |
| T6S3R08 | be4aadece3a3b028d8171040a67f04ad7da53c3e783b9951f2765e26ef89d4f8 | aaaaceebf5ea0babd510ec118d4184e0 |
| T6S3R09 | 44fcd55e9a6d63750d06aced0b53dee5f38b1e653cd2ba74684f42eced2f6c2b | e93d206c5a5259ed7f0a3ff1dff1d5d6 |
| T6S3R10 | a9581f53ac0810563b2cb47bfb19f1dcd50e9031b4bc4ef4be2a00d1c8832520 | c837a40387b1bc76a4eb8033bb540dcb |
| T6S3R11 | 3455a4467cd301285d2241b64d8328e3bec494f29ea84ece84deb10ec6cdfc26 | f6f53463f2e7fe3519aa77bf1944e261 |
| T6S3R12 | 8dbe6c6627f47d862490b4c5c59cbb22d81674adbd6994c72cedfe763808e684 | 394a83a45107e3150a63df2cd28887bb |

## The command

```
BOARD_UART=<the console bridge, host:port> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <one label per line> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree
```

called once per row as each image was built (the board from
`RESOURCE_OK3572_C_SSH`, the lease). The console's serial server was never
used in this session, so the bridge's one client was free and
`tools/ok3572_uboot_console.py oneshot` typed the route itself (no
`file:` mode, no agent typing): the space key from `Loading Environment`,
`0` at Forlinx's menu, `ext4load mmc 0:8 0x60000000 /yakogl/once-<LABEL>-...bin`,
`md5sum 0x60000000 0xcf7df8` (the host's md5 on every row) and
`go 0x60000000`. Every row was stopped at U-Boot on its first cycle. The
image ends with its PSCI reset and U-Boot boots Linux with nothing typed;
`board.sh` then sees ssh from a new boot and removes the staged file (read
back). Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written. The power unit `ok3572-c-kvm-power` was not
used.

## Per row

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S3R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=36s uptime=17s
board.sh ok3572-c T6S3R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=40s uptime=21s
board.sh ok3572-c T6S3R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=21s
board.sh ok3572-c T6S3R04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=41s uptime=21s
board.sh ok3572-c T6S3R05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=21s
board.sh ok3572-c T6S3R06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=37s uptime=21s
board.sh ok3572-c T6S3R07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=40s uptime=21s
board.sh ok3572-c T6S3R08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=47s uptime=22s
board.sh ok3572-c T6S3R09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=35s uptime=19s
board.sh ok3572-c T6S3R10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=34s uptime=19s
board.sh ok3572-c T6S3R11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=44s uptime=22s
board.sh ok3572-c T6S3R12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=48s uptime=26s
```

seconds = the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`).

| row | label | cases | Pass | Fail | NotSupported | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 39 | T6S3R01 | 96 | 43 | 10 | 43 | `deqp: FAILED (rc=-1)` | 2.7 |
| 40 | T6S3R02 | 160 | 99 | 6 | 55 | `deqp: FAILED (rc=-1)` | 5.6 |
| 41 | T6S3R03 | 32 | 32 | 0 | 0 | `deqp: OK (rc=0)` | 1.6 |
| 42 | T6S3R04 | 64 | 18 | 7 | 39 | `deqp: FAILED (rc=-1)` | 1.6 |
| 43 | T6S3R05 | 216 | 129 | 20 | 67 | `deqp: FAILED (rc=-1)` | 7.0 |
| 44 | T6S3R06 | 1 | 1 | 0 | 0 | `deqp: OK (rc=0)` | 0.2 |
| 45 | T6S3R07 | 68 | 67 | 0 | 1 | `deqp: OK (rc=0)` | 2.7 |
| 46 | T6S3R08 | 208 | 184 | 24 | 0 | `deqp: FAILED (rc=-1)` | 8.1 |
| 47 | T6S3R09 | 70 | 70 | 0 | 0 | `deqp: OK (rc=0)` | 2.8 |
| 48 | T6S3R10 | 70 | 69 | 0 | 1 | `deqp: OK (rc=0)` | 2.8 |
| 49 | T6S3R11 | 270 | 229 | 41 | 0 | `deqp: FAILED (rc=-1)` | 9.9 |
| 50 | T6S3R12 | 324 | 241 | 83 | 0 | `deqp: FAILED (rc=-1)` | 10.9 |

Every row printed `deqp: summary: <n> cases begun, <n> with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no
chunk ... CS stops refused 0`. No row crashed, hung or lost its console.

## The cases that did not pass

Each Fail and each NotSupported case of this slice follows a
`yakogl-refusal: compile` or `link errno=-134 ... online shaderc: the code
generator refused this vertex|fragment shader: Mali(Valhall: ...)` line in
its console: the online compiler refused the program, and dEQP reports a
refused compile as NotSupported (`Shader is not supported`) and a refused
link (or a draw with the program refused) as Fail. No case failed on a
rendered image the compiler had accepted. The causes the refusals name,
cases per cause (`cases.tsv` holds every case, its status and message):

| status | cases | the code generator's reason (`Mali(Valhall: ...`, cut) |
|---|---|---|
| Fail | 58 | a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet |
| Fail | 32 | a constant product in a shape Mesa's algebraic rules move or fold |
| Fail | 27 | a fragment shader operand of a form or in a place no reference draws |
| Fail | 24 | a loop in a vertex shader is not lowered yet |
| Fail | 20 | a constant fp16 does not hold (past its normal range, or a highp colour or point size constant not exactly) |
| Fail | 16 | a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int |
| Fail | 9 | a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet |
| Fail | 4 | arithmetic other than +, -, * and a dot or matrix product |
| Fail | 1 | a fragment shader that mixes highp and mediump or lowp float values |
| NotSupported | 116 | arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) |
| NotSupported | 60 | a constant product in a shape Mesa's algebraic rules move or fold |
| NotSupported | 12 | two varying lanes of equal value (Mesa's link merges them) is not lowered yet |
| NotSupported | 12 | a loop Mesa keeps (a run-time bound) in a mediump fragment shader |
| NotSupported | 5 | a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet |
| NotSupported | 1 | a varying lane computed from no attribute |

## Files

- `<LABEL>.console.txt`: the serial console of the row from `## Starting
  application` to the image's last line, redacted by
  `tools/cts/ok3572-tree-slice.py` (console-redact.py and
  mali-slice-redact.py's patterns), three `#` lines in front.
- `cases.tsv`: `tools/cts/slices.py cases`, from the twelve consoles. It
  holds 1577 of the 1579 cases: in two consoles the board's watchdog line
  `yakogl-wdt: ok3572_c first feed at 1000 ms` was printed inside a `deqp:
  Pass` line, and the reader does not take the split line. Both cases are
  Pass in the console (the line goes on after the watchdog's line, and
  `Pass (Pass)` follows): `dEQP-GLES2.functional.shaders.loops.do_while_constant_iterations.conditional_continue_fragment`
  (T6S3R07) and
  `dEQP-GLES2.functional.shaders.loops.for_constant_iterations.conditional_continue_fragment`
  (T6S3R09). The consoles are kept as the board printed them.
- `slice.txt`: board, set, commit, date and scope.

## Resets, span

No GPU restart and no watchdog reset on any row; the board rebooted twice
per row, both asked for (Linux's `reboot`, the image's PSCI reset). Each
row took 34 to 48 s from the reboot to ssh from a new boot (`back_after`);
the images themselves ran 0.2 to 10.9 s. Between rows the board waited for
the next image's build (about 4 min each); from 21:23 to 21:31 none ran
(the first build call had stopped at T6S3R08 and was started again).
