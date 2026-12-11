<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 rows 42-46 at 637c0dd5, native 3D and native 2D arrays on

commit: 637c0dd5d87eb652bd7ef76d535316f3eb96768b

Plan #262 item ts-42-46 (roadmap stage 4, issue #1285). Rows 42-46 of
`tools/cts/am62p-gles3-tree.txt` (`TREE_ROWS=41-45`, counted from 0; images
img42 to img46, row labels `img42-637c0dd5` .. `img46-637c0dd5`), run
2026-12-11 on the Toradex Verdin AM62P (PowerVR BXS-4-64), Torizon OS 7.6.1,
U-Boot from the eMMC. The rows are texture.wrap (img42), transform_feedback
and the first ubo groups (img43), the other ubo groups and
uniform_api.info_query (img44), uniform_api.random/value and
vertex_array_objects (img45), vertex_arrays and info (img46).

## What ran

- Board images built from a clean `git worktree` of 637c0dd5 (an `origin/main`
  commit) with `tools/cts/board-stage.sh am62p gles3`: gles3 stage 1 built by the
  stage beside `DEQP_WORK` (`deqp-stage1-am62p-gles3`, VK-GL-CTS 93bca01,
  `DEQP_WORK` itself built with `tools/cts/deps-env.sh --build --board am62p
  DEQP_WORK`), Zephyr af17c0c8aa2a, image build stamp
  `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=637c0dd5d`.
- Environment (names only): `TREE_ROWS=41-45`, `DEQP_PVR_NATIVE_3D=1`,
  `EXTRA_CONF_FILE` (a file outside the tree), `BOARD_BOOT=uboot-mmc`,
  `BOARD_HOST`, `BOARD_UART` (the feed bridge, below), `RUN_BOUND=3000` (the
  console reached board.sh only as the agent copied it). `RETURN_BOUND`,
  `YAKOGL_MSAA_FBO`, `DEQP_PVR_INSTANCE_DIVISOR` unset. Watchdog feeding and
  the GL client are the image's own at 637c0dd5 (no knob changed them); one
  image ran at a time.
- The knobs. At 637c0dd5 `PVR_NATIVE_3D_DEFAULT` and `PVR_NATIVE_ARRAY_DEFAULT`
  are both 0 and `am62p-deqp-images.sh` has no array knob, so the checkout was
  left clean and the build was given `EXTRA_CONF_FILE` holding
  `CONFIG_DEQP_PVR_NATIVE_ARRAY=1` and `CONFIG_DEQP_PVR_NATIVE_3D=1`, plus
  `DEQP_PVR_NATIVE_3D=1` (`-DCONFIG_DEQP_PVR_NATIVE_3D=1`; the build and record
  directories are the stage's `-n3d1` arm). `CONFIG_DEQP_PVR_NATIVE_CUBE=-1`
  (library default).
- The check: each image's resolved `zephyr/.config` holds both
  `CONFIG_DEQP_PVR_NATIVE_ARRAY=1` and `CONFIG_DEQP_PVR_NATIVE_3D=1`
  (`grep -cE '^CONFIG_DEQP_PVR_NATIVE_(ARRAY|3D)=1$'` gave 2 for each of the 5),
  with `# CONFIG_DEQP_REPORT_ES2 is not set` and
  `# CONFIG_YAKOGL_REPORT_ES2 is not set`; every image passed the build's
  `check-deqp-images.py --gles3` (build rc=0 for all 5). Because the build is
  not the library default, `slice.txt` names `variant=native-3d-array`.

| row | image | image sha256 | deqp: done |
|---|---|---|---|
| 42 | img42 | 0c8b71429431e255624ceada91b28ea35434442627b3e7f3292353a28a4dd7c8 | 396 passed, 36 failed, 1008 not supported, 0 warnings, complete=1 |
| 43 | img43 | 1c9374f0d6ee9643cfc6da4a04475c6b94731f4144b29d8cc9293c4fdea555e3 | 2313 passed, 108 failed, 0 not supported, 0 warnings, complete=1 |
| 44 | img44 | 94b47592c62dcc03649e9614d81044c891410b5592bcbf175e67332cba0a4c7f | 1916 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |
| 45 | img45 | 103bd0534b5b0fb509be1d1710961f37e3f979e69904a866fd2fd5757b9e28b3 | 1530 passed, 2 failed, 0 not supported, 0 warnings, complete=1 |
| 46 | img46 | c0dee98a59e398f533d82c5d8185c9cf748f69aa325fc726da3088b3956fff98 | 1011 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |

Every image printed `deqp: summary: N cases begun, N with a result, 0 without`
and ended with `sample done (<rc>): resetting the SoC` (its own reset, not the
RTI watchdog; `rc` is -1 for the images with a failed case, 0 for the others).
`cases.tsv` (written by `tools/cts/slices.py cases` from the five consoles)
lists each case once.

The not-passed cases, by group (from `cases.tsv`):

- img42 texture.wrap: 1008 NotSupported, all ASTC (28 formats x 36); 36 Fail,
  all `etc2_eac_srgb8_alpha8` (`Image verification failed`).
- img43 transform_feedback.array_element.{separate,interleaved}: 108 Fail
  (`Compile failed`).
- img45 uniform_api.random.23 and .83: 2 Fail (`Compile failed`).

## board.sh verdict lines

```
board.sh am62p img42-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=235s
board.sh am62p img43-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=264s
board.sh am62p img44-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s
board.sh am62p img45-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img46-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=189s
```

`back_after` counts the feed's replay delay as well (below): it says when
board.sh saw the console, not when the board was back.

## Resets and the one start that was stopped

0 GPU recoveries in every row (`resets=0`, board.sh's `pvr_resets`; "GPU reset
lines: 0" in the stage's per-record count); no row took the 600 s RTI watchdog.
Each row in this slice is one planned reboot into its image and its own reset
back to Linux.

A first start of the stage (21:42 UTC) rebooted into img42, but the farm's
serial bridge delivered no byte at all for that whole cycle (the console's
buffer stayed at offset 0 through the reboot, the image and the return to
Linux; a line written to the UART from Linux afterwards did arrive). board.sh
could not see the cycle, so that attempt was stopped by hand and set aside
(not a board result: nothing of the image's output exists). The stage was
started again at 21:53 with the console checked live, and img42 ran once more;
the rows above are that second start. No row was run again for its result.

## The console (feed bridge) and the times

The lease's serial MCP server held the UART, so the console reached board.sh
through the feed bridge (`tools/cts/README.md`, "The console under a farm
console lease"): `tools/am62p_netboot_uart.py feed` served a file as
`BOARD_UART`, and during and after each cycle the agent read the MCP buffer in
`serial_read` windows of `max_bytes` 262144, decoded the `\xNN` escapes,
checked the decoded length against the read's `bytes` (equal in every read;
the one U+FFFD byte of the reset noise is kept as `?`), trimmed any overlap by
`from_offset` and appended it to the feed file. No read was `truncated`. The
`<LABEL>.console.txt` time column is therefore replay time, not board time;
the last Linux lines of a row (its login prompt) may sit at the head of the
next row's console, as the copy reached the feed after board.sh had moved on.
Redaction: board.sh's `redact_dir`, then `tools/cts/console-redact.py`; the
dotted-quad words left (the dEQP version and the BVNC) were replaced by
`<version>` and `<bvnc, the CORE_ID>`, U-Boot's board and carrier serial
numbers by `<serial>`, the login banner's UART name by `<uart>`, and U-Boot's
boot device node in its `Booting bootflow` line by `<bootdev>`. No dotted quad
is left in the slice.

Row times are taken from the board: the reboot (`t_reboot` of board.sh's run
record, host clock) and the Linux boot time after the row (`btime` of
`/proc/stat`, i.e. the board clock minus its uptime; board and host clocks
agreed within 3 s). "cycle" is reboot to the next Linux kernel start: Linux
shutdown, SPL, U-Boot, image load, the dEQP run, the image's reset, SPL,
U-Boot. All times UTC.

| row | reboot | Linux back (kernel start) | cycle |
|---|---|---|---|
| img42 | 21:54:16 | 21:57:03 | 167 s |
| img43 | 21:58:36 | 22:02:16 | 220 s |
| img44 | 22:03:19 | 22:05:22 | 123 s |
| img45 | 22:06:24 | 22:07:55 | 91 s |
| img46 | 22:09:01 | 22:11:28 | 147 s |

Session: 2026-12-11 21:53:25 (first row of the second start) to 22:12:16 UTC
(stage end).

## HWR, fence timeout and watchdog lines

`hwr-fence-watchdog.grep.txt` is `grep -nE 'HWR|fence.*timeout|watchdog'` over
each image's console. Each image has 6 such lines and only these kinds: three
Linux shutdown lines of the reboot into the image
(`watchdog: watchdog0: watchdog did not stop!` twice and systemd-shutdown's
`Failed to disable hardware watchdog`), the image's `board: watchdog armed`,
and two `I: render: HWRT ...` lines (the render-target setup, which contain
the letters HWR; not a hardware recovery). No HWR (hardware recovery) line, no
fence timeout and no watchdog reset in any image.

## Files

- `slice.txt`, `cases.tsv`: the slice format (`tools/cts/log/README.md`).
- `img42-637c0dd5.console.txt` .. `img46-637c0dd5.console.txt`: each row's
  console, redacted.
- `hwr-fence-watchdog.grep.txt`: the grep above.
