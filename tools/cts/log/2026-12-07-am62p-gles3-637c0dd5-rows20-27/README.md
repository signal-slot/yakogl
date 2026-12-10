<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 rows 20-27 at 637c0dd5, native 3D and native 2D arrays on

commit: 637c0dd5d87eb652bd7ef76d535316f3eb96768b

Plan #262 item ts-20-27 (roadmap stage 4, issue #1285). Rows 20-27 of
`tools/cts/am62p-gles3-tree.txt` (`TREE_ROWS=19-26`, counted from 0; images
img20 to img27, row labels `img20-637c0dd5` .. `img27-637c0dd5`), run
2026-12-07 on the Toradex Verdin AM62P (PowerVR BXS-4-64), Torizon OS 7.6.1,
U-Boot from the eMMC. This range holds the texture.filtering.3d images that
used to stall (the linear_mipmap_linear formats, img24 to img27 here).

## What ran

- Board images built from a clean `git worktree` of 637c0dd5 (an `origin/main`
  commit) with `tools/cts/board-stage.sh am62p gles3`: gles3 stage 1 built by the
  stage beside `DEQP_WORK` (`deqp-stage1-am62p-gles3`, VK-GL-CTS 93bca01,
  `DEQP_WORK` itself built with `tools/cts/deps-env.sh --build --board am62p
  DEQP_WORK`), Zephyr af17c0c8aa2a, image build stamp
  `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=637c0dd5d`.
- Environment (names only): `TREE_ROWS=19-26`, `DEQP_PVR_NATIVE_3D=1`,
  `EXTRA_CONF_FILE` (a file outside the tree), `BOARD_BOOT=uboot-mmc`,
  `BOARD_HOST`, `BOARD_UART` (the feed bridge, below), `RUN_BOUND` raised above
  the 780 s dEQP default (the console reached board.sh only after each cycle).
  `RETURN_BOUND`, `YAKOGL_MSAA_FBO`, `DEQP_PVR_INSTANCE_DIVISOR` unset.
- The knobs. At 637c0dd5 `PVR_NATIVE_3D_DEFAULT` and `PVR_NATIVE_ARRAY_DEFAULT`
  are both 0 and `am62p-deqp-images.sh` has no array knob, so the checkout was
  left clean and the build was given `EXTRA_CONF_FILE` holding
  `CONFIG_DEQP_PVR_NATIVE_ARRAY=1` and `CONFIG_DEQP_PVR_NATIVE_3D=1`
  (Zephyr reads it from the environment), plus `DEQP_PVR_NATIVE_3D=1`
  (`-DCONFIG_DEQP_PVR_NATIVE_3D=1`; the build and record directories are the
  stage's `-n3d1` arm). `CONFIG_DEQP_PVR_NATIVE_CUBE=-1` (library default).
- The check: each image's resolved `zephyr/.config` holds both
  `CONFIG_DEQP_PVR_NATIVE_ARRAY=1` and `CONFIG_DEQP_PVR_NATIVE_3D=1`
  (`grep -cE '^CONFIG_DEQP_PVR_NATIVE_(ARRAY|3D)=1$'` gave 2 for each of the 8),
  with `# CONFIG_DEQP_REPORT_ES2 is not set` and
  `# CONFIG_YAKOGL_REPORT_ES2 is not set`; every image also passed
  `check-deqp-images.py --gles3` in the build (build rc=0 for all 8).
  Because the build is not the library default, `slice.txt` names
  `variant=native-3d-array`.

| row | image | image sha256 | deqp: done |
|---|---|---|---|
| 20 | img20 | 1b5f49e3e7ec44970f3942b90c619ceb5dd7ef4dccae07ff2478657ac1f38178 | 1466 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |
| 21 | img21 | 243775913f2cfcd37aa89a43d0269f5be890de9c98232d26739aecc4d9405845 | 1653 passed, 37 failed, 331 not supported, 0 warnings, complete=1 |
| 22 | img22 | ea0b3e45a8608dbefd80142038cd11fd1d8aa3f7fb8ba4d2196fa2f4c78a90ab | 568 passed, 80 failed, 24 not supported, 0 warnings, complete=1 |
| 23 | img23 | b64ff157d803dc6e51f522523ecb6823474fb166601d80c83062c899187246d1 | 50 passed, 0 failed, 10 not supported, 0 warnings, complete=1 |
| 24 | img24 | 6ddc64b5e15411f0b403f80606b4899bae85fce44847493b2095c44a7c1457fc | 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |
| 25 | img25 | 82244d7f123e30790aa710ddb3f0135bc54bf352a71adb2d2156411f0c278e36 | 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |
| 26 | img26 | feab6bde67eff108b136e5fdca942abf3dd8d8ceae39af9180fa8c307176a2fe | 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |
| 27 | img27 | 28c5925e176ccc1594311a8519d454813821648b5040f858084ff026da77d3d6 | 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1 |

Every image printed `deqp: summary: N cases begun, N with a result, 0 without`
and ended with `sample done (0): resetting the SoC` (its own reset, not the RTI
watchdog). `cases.tsv` (written by `tools/cts/slices.py cases` from the eight
consoles) lists each case once.

## board.sh verdict lines

```
board.sh am62p img20-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=155s
board.sh am62p img21-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=231s
board.sh am62p img22-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=271s
board.sh am62p img23-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img24-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=84s
board.sh am62p img25-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=77s
board.sh am62p img26-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=84s
board.sh am62p img27-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
```

`back_after` counts the feed's replay delay as well (below): it says when
board.sh saw the console, not when the board was back.

## Resets

0 GPU recoveries in every row (`resets=0`, board.sh's `pvr_resets`); no row
took the 600 s RTI watchdog; nothing was rerun. Each row is one planned reboot
into its image and its own reset back to Linux.

## The console (feed bridge) and the times

The lease's serial MCP server held the UART, so the console reached board.sh
through the feed bridge (`tools/cts/README.md`, "The console under a farm
console lease"): `tools/am62p_netboot_uart.py feed` served a file as
`BOARD_UART`, and after each cycle the agent read that cycle's console from
the MCP buffer in large `serial_read` windows, decoded the `\xNN` escapes,
checked the decoded length against the read's `bytes` (equal in every read;
the one U+FFFD byte of the reset noise is kept as `?`), trimmed the overlap by
`from_offset` and appended it to the feed file. The `<LABEL>.console.txt` time
column is therefore replay time, not board time. Redaction: board.sh's
`redact_dir`, then `tools/cts/console-redact.py`; the dotted-quad words
board.sh left (`192.0.2.<n>` for the dEQP version and the BVNC) were replaced
by `<version>` and `<bvnc, the CORE_ID>`, U-Boot's board and carrier serial
numbers by `<serial>`, the login banner's UART name by `<uart>`, and U-Boot's
boot device node in its `Booting bootflow` line by `<bootdev>` (the
redaction scan, `tools/release/redaction-scan.py`, reads the node name as an
e-mail address).

Row times are taken from the board instead: the reboot (`t_reboot` of
board.sh's run record, host clock) and the Linux boot time after the row
(`btime` of `/proc/stat`, i.e. the board clock minus its uptime; board and host
clocks agreed within 3 s). "cycle" is reboot to the next Linux kernel start:
Linux shutdown, SPL, U-Boot, image load, the dEQP run, the image's reset, SPL,
U-Boot. All times UTC.

| row | reboot | Linux back (kernel start) | cycle |
|---|---|---|---|
| img20 | 22:59:41 | 23:01:07 | 86 s |
| img21 | 23:02:44 | 23:05:49 | 185 s |
| img22 | 23:06:59 | 23:10:39 | 220 s |
| img23 | 23:11:54 | 23:12:52 | 58 s |
| img24 | 23:14:12 | 23:14:45 | 33 s |
| img25 | 23:16:03 | 23:16:36 | 33 s |
| img26 | 23:17:43 | 23:18:16 | 33 s |
| img27 | 23:19:30 | 23:20:03 | 33 s |

Session: 2026-12-07 22:59:20 (first row) to 23:21:03 UTC (stage end).

## HWR, fence timeout and watchdog lines

`hwr-fence-watchdog.grep.txt` is `grep -nE 'HWR|fence.*timeout|watchdog'` over
each image's console. In every image it finds the same kinds of line and no
others: three Linux shutdown lines of the reboot into the image
(`watchdog: watchdog0: watchdog did not stop!` twice and systemd-shutdown's
`Failed to disable hardware watchdog`), the image's `board: watchdog armed`, and
`I: render: HWRT ...` lines (the render-target setup, which contain the letters
HWR; not a hardware recovery). No HWR (hardware recovery) line, no fence
timeout and no watchdog reset in any image, including the old stalling
texture.filtering.3d linear_mipmap_linear images (img24 to img27).

## Files

- `slice.txt`, `cases.tsv`: the slice format (`tools/cts/log/README.md`).
- `img20-637c0dd5.console.txt` .. `img27-637c0dd5.console.txt`: each row's
  console, redacted.
- `hwr-fence-watchdog.grep.txt`: the grep above.
