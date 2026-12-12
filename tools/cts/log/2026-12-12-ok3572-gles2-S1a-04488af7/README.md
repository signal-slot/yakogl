<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S1R01-T6S1R03 on Zephyr from 04488af7

The first dEQP rows on the Forlinx OK3572-C (Rockchip RK3572, Mali-G310,
GPU_ID 0xacb41000, variant 1; board issue #27010): rows T6S1R01 to T6S1R03
of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows,
unchanged), one Zephyr image per row, started from U-Boot's prompt by
`tools/board.sh ok3572-c`. Run on 2026-12-12, 08:34:44 to 08:46:12 UTC
(host clock), after the probe and gl_test of the same day
(`2026-12-12-ok3572-gltest-1d68a006`).

## What ran, against what

- Images: commit `04488af7` (`04488af7cef42fca28ea4ba086cab5f20587b230`), the task
  branch's commit, three commits on top of `0fd2a98df0`, which holds
  `origin/main` at `e35b0bab13cb` and the board's support (not on
  `origin/main` on the run day). Stage 1
  `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c` (VK-GL-CTS
  93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> <LABEL>`, one label at a time; the
  firmware header is made by the image's build from the pinned
  linux-firmware file (sha256 a27847ea...).
- Build string: every `.built` line ends `build=04488af7c` and every
  console prints `ok3572_deqp: build 04488af7c`. Each `zephyr.bin` is
  13,518,704 bytes; lifetime 600 s plus WDT0's 22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S1R01 | f073cfa4ee068b8c5a21eca4cd824fd60862a603ad80a9194f614c09f2894fe0 | 532750fadf368ad7a9f53880d3d61650 |
| T6S1R02 | f2ad292a272bc0abe07d67889f7a80148662ecea9700a6e5f2b0c9c517bc22e8 | cf06e265fb167f28d318c22cba571fa8 |
| T6S1R03 | 29edab20b73fe04968eafaccd72cad27d6fba2621be226f4236ef0c9d4d9208e | 4d6dc417844ceaec95bc436670579be6 |

## The command, per row

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/board.sh ok3572-c run <img-dir>/<LABEL>/zephyr/zephyr.bin records/ok3572-c <LABEL>
```

The farm's serial server held the console bridge's one client, so the
runner took the console from a file and the session agent did the console
steps through the server (`docs/notes/ok3572-c-uboot-route.md`, "When the
farm's serial server holds the bridge"): the space key from U-Boot's banner
on, `0` at Forlinx's menu, then `ext4load mmc 0:8 0x60000000
/yakogl/once-<LABEL>-...bin` (`13518704 bytes read in 47 ms` on every
row), `md5sum 0x60000000 0xce4770` (the host's md5 on every row) and
`go 0x60000000`. The image ends with its PSCI reset and U-Boot boots Linux
with nothing typed; `board.sh` then sees ssh from a new boot and removes the
staged file. Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written.

## Per row

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S1R01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=203s uptime=156s
board.sh ok3572-c T6S1R02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=210s uptime=165s
board.sh ok3572-c T6S1R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=214s uptime=161s
```

seconds = the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at <n> ms`).

| row | label | cases | Pass | Fail | NotSupported | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 1 | T6S1R01 | 224 | 214 | 2 | 8 | `deqp: FAILED (rc=-1)` | 9.2 |
| 2 | T6S1R02 | 264 | 264 | 0 | 0 | `deqp: OK (rc=0)` | 8.3 |
| 3 | T6S1R03 | 349 | 349 | 0 | 0 | `deqp: OK (rc=0)` | 19.7 |

Every row printed `deqp: summary: <n> cases begun, <n> with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no
chunk ... CS stops refused 0`.

The two failures, both a link refused by the fragment code generator
(`yakogl-refusal: link errno=-134 ... online shaderc: the code generator
refused this fragment shader: Mali(Valhall: a fragment shader operand of a
form or in a place no reference draws ...`):

- `dEQP-GLES2.functional.attribute_location.bind.vec2`
- `dEQP-GLES2.functional.attribute_location.bind_time.reattach`

The eight NotSupported cases are `dEQP-GLES2.functional.clip_control.*`
(`Required extension EXT_clip_control is not supported`).

Before the first row two cycles were not stopped at U-Boot (the space key
arrived after the autoboot check; U-Boot booted Linux, the image never
ran, the staged file was removed):

```
board.sh ok3572-c T6S1R01 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=57s uptime=49s
board.sh ok3572-c T6S1R01 rc=4 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt result=none resets=absent record=absent back_after=87s uptime=78s
```

## Files

- `console/<LABEL>.log` (+ `.license`): the serial console of the row from
  `## Starting application` to the image's last line, every byte, copied
  from the serial server's replies by `tools/console_unescape.py --json`
  (which compares each reply's byte count). Nothing was cut and nothing
  needed redaction.
- `cases.tsv`: `tools/cts/slices.py cases`, from the three consoles.

## Resets, span

No GPU restart and no watchdog reset on any row; the board rebooted twice
per row, both asked for (Linux's `reboot`, the image's PSCI reset).
`back_after` holds the agent's typing and the copying of the console; the
images themselves ran 8 to 20 s.
