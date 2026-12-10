<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 28-35 at 637c0dd5 (native 3D and native arrays on)

Plan #313, item ts-28-35 (issue #1285). Verdin AM62P (PowerVR BXS-4-64),
images built from origin/main 637c0dd5
(637c0dd5d87eb652bd7ef76d535316f3eb96768b) in a clean detached worktree.
Rows 28-35 of `tools/cts/am62p-gles3-tree.txt` as it stands at 637c0dd5
(46 rows; `TREE_ROWS=27-34`, counted from 0). Rows 28-34 are the
`texture.filtering.3d.formats.*_linear_mipmap_linear` single-case images,
row 35 the `texture.filtering.3d.sizes` image without the
`*_linear_mipmap_linear` cases.

The board session ran on 2026-12-05 (UTC); the directory is named from that
day (the slice format of `tools/cts/log/README.md`; the plan item named it
`2026-11-...`).

## Result

29 mustpass cases selected, 29 begun, 29 with a result: **27 Pass, 0 Fail,
2 NotSupported** (`srgb_r8_linear_mipmap_linear` and
`srgb_rg8_linear_mipmap_linear`: `GL_EXT_texture_sRGB_R8` / `_RG8` not
advertised). 0 GPU recoveries, 0 RTI watchdog resets: every image ended with
`sample done (0): resetting the SoC` and the board came back to Linux. No
image came near the 600 s watchdog (from the reboot to the next Linux kernel
start: 32-37 s per row, below).

```
board.sh am62p img28-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img29-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=89s
board.sh am62p img30-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=76s
board.sh am62p img31-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=92s
board.sh am62p img32-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img33-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img34-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=76s
board.sh am62p img35-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=97s
```

| row | case(s) | status | image sha256 (16) |
|---|---|---|---|
| img28 | 3d.formats.rgb9_e5_linear_mipmap_linear | Pass | 9b69f88c47d01d6f |
| img29 | 3d.formats.rgba4_linear_mipmap_linear | Pass | 9b7fa17c529fa470 |
| img30 | 3d.formats.rgba8_linear_mipmap_linear | Pass | fb423d252bf723df |
| img31 | 3d.formats.rgba8_snorm_linear_mipmap_linear | Pass | dd05a7cf857b2b53 |
| img32 | 3d.formats.srgb8_alpha8_linear_mipmap_linear | Pass | 22104f8f277617af |
| img33 | 3d.formats.srgb_r8_linear_mipmap_linear | NotSupported | 2d70f4724b01b59d |
| img34 | 3d.formats.srgb_rg8_linear_mipmap_linear | NotSupported | d7178818b04d48ee |
| img35 | 3d.sizes (22 mustpass cases) | 22 Pass | 6f80a26d1a0ee289 |

## Knobs and how it ran

- Native 3D and native 2D arrays forced on through an `EXTRA_CONF_FILE`
  outside the tree (exported for the build) holding
  `CONFIG_DEQP_PVR_NATIVE_3D=1` and `CONFIG_DEQP_PVR_NATIVE_ARRAY=1`
  (native arrays are off by default at 637c0dd5). `DEQP_PVR_NATIVE_3D` was
  not set, so `board-stage.sh`'s stage notes say "unset" and the build and
  record directories carry no `-n3d` suffix. Each image's resolved
  `zephyr/.config` was read before its build tree was deleted: all eight
  have `CONFIG_DEQP_PVR_NATIVE_3D=1` and `CONFIG_DEQP_PVR_NATIVE_ARRAY=1`,
  and each console prints `deqp: pvr_native_array=1
  (CONFIG_DEQP_PVR_NATIVE_ARRAY=1)` and `deqp: pvr_native_3d=1
  (CONFIG_DEQP_PVR_NATIVE_3D=1)` (native cube: the library default, 1).
- Dependencies: `DEQP_WORK` built with `tools/cts/deps-env.sh --build --board
  am62p DEQP_WORK` from the 637c0dd5 worktree; the gles3 stage 1 built by
  `board-stage.sh` beside it.
- Command (environment names only): `EXTRA_CONF_FILE TREE_ROWS=27-34
  BOARD_UART RUN_BOUND=1800 RETURN_BOUND=300 BOARD_HOST
  tools/cts/board-stage.sh am62p gles3` (`BOARD_BOOT=uboot-mmc`, the stage's
  default). The images (`am62p-deqp-images.sh`, `DEQP_MODULE=gles3`) all
  built `rc=0` and passed `check-deqp-images.py --gles3`; `board.sh am62p
  tree` ran the eight rows one after the other, one GL client at a time.
  Each image arms the RTI watchdog (`rti_arm: armed ... fed for 600 s`).
  Before it started, the stage removed one stale one-shot image left from an
  earlier glmark2 run (`once-GM-...bin` in the board's stage directory) and
  took over an expired board lease record of that run.
- Console: the farm console lease holds the serial bridge, so the run used the
  feed bridge (`tools/cts/README.md`, "The console under a farm console
  lease"): `tools/am62p_netboot_uart.py feed` on a local port as
  `BOARD_UART`, with a larger `RUN_BOUND`. After each cycle the MCP console
  was read in one `serial_read` window (max_bytes 262144), its `\xNN` escapes
  decoded, the length checked against `bytes` and `next_offset -
  from_offset` (all eight equal: 14210, 14383, 14381, 14224, 14334, 11870,
  11798, 29859 bytes, no `truncated`), overlap trimmed by `from_offset`, and
  appended to the feed. The two undecodable bytes after `\x00` at each SoC
  reset (shown by the console as U+FFFD) were written as `?`, one byte each
  (the length check holds with that). Pieces were contiguous (14638 ...
  125487), nothing dropped.
- Consequence: the times in the consoles and `back_after` are the times the
  relayed bytes reached the capture, not board times; no timing claim is made
  from them.

## Times

Session 2026-12-05 23:00:39 to about 23:15:25 UTC (host clock). Row times come
from the reboot time (`t_reboot` of board.sh's run record) and Linux's uptime
read over ssh when the board answered from a new boot: Linux kernel start =
ssh time - uptime; the row time below is from the reboot to that kernel start
(it includes SPL/U-Boot twice, the image's run, the sample's 20 s display
hold and the SoC reset).

| row | reboot (UTC) | reboot to next Linux start |
|---|---|---|
| img28 | 23:01:00 | 32 s |
| img29 | 23:03:16 | 33 s |
| img30 | 23:05:07 | 32 s |
| img31 | 23:06:45 | 34 s |
| img32 | 23:08:39 | 34 s |
| img33 | 23:10:24 | 33 s |
| img34 | 23:12:10 | 32 s |
| img35 | 23:13:48 | 37 s |

## Files

- `slice.txt`: what ran, against which commit, when (the slice format of
  `tools/cts/log/README.md`); `variant=native-3d-array`.
- `cases.tsv`: one line per case of the rows (case, status, value, first
  message), written by `tools/cts/slices.py cases` from the consoles.
- `img<N>-637c0dd5.console.txt`: each row's console as board.sh's
  `console.txt` derived it, redacted. board.sh had already replaced the two
  dotted quads of each console (the BVNC and the CTS version) with
  documentation addresses; they are written here as
  `<36.53.104-796>` and `<1.4.6-2>` so that no dotted quad remains.
  U-Boot's boot device node in its `Booting bootflow` line is written as
  `<bootdev>` (the redaction scan reads the node name as an e-mail
  address), as the other AM62P slices do.
- `hwr-fence-watchdog.txt`: `grep -nE 'HWR|fence.*timeout|watchdog'` per image.
  The matches are Linux's shutdown lines before each reboot (`watchdog did
  not stop`), the image's `board: watchdog armed` and the `render: HWRT ...`
  render-target setup lines; there is no `render: HWR during fence`, no
  fence timeout and no watchdog reset line. `tools/cts/console-scan.sh`
  reports `hwr=0 fence=0 wdog=3` for each of the eight rows; the three
  `wdog` lines are Linux's shutdown lines before the image's reboot.
