<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 11-19 at 637c0dd5, native 3D and native arrays on

One board session on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-08,
07:55-08:57 UTC. Plan #262, item ts-11-19: rows 11-19 of
`tools/cts/am62p-gles3-tree.txt` (`TREE_ROWS` 10-18, labels
`img11-637c0dd5` .. `img19-637c0dd5`). The plan named this slice
`2026-11-...`; the directory carries the run day, 2026-12-08, as
`slice.txt`'s `date=` must (`tools/cts/log/README.md`).

commit: 637c0dd5

- Commit: `637c0dd5` (`637c0dd5d87eb652bd7ef76d535316f3eb96768b`, on
  `origin/main`), a clean detached worktree (`git describe`: `637c0dd5d`);
  every image's build stamp is `YAKOGL_SAMPLE_TREE=637c0dd5d
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`.
- Stage 1: VK-GL-CTS 93bca01 (the gles3 stage 1 in the dependency cache,
  `deqp-stage1-am62p-gles3`, reused by `board-stage.sh`).
- Result: all 9 rows `verdict=done`, every image ended by its own
  `deqp: summary` (`complete=1`, 0 cases without a result), 0 GPU resets on
  every row. No RTI watchdog reset, no `render: fence N timeout` line, no
  `render: HWR during fence` line, no board hang.

## Verdict lines (tools/board.sh, verbatim, one per row 11-19)

```
board.sh am62p img11-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img12-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=161s
board.sh am62p img13-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=146s
board.sh am62p img14-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=151s
board.sh am62p img15-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s
board.sh am62p img16-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img17-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=175s
board.sh am62p img18-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=130s
board.sh am62p img19-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=155s
```

### Row 15 ran three times; the third run is the one recorded

Rows 11-14 and the first run of row 15 ran in one `board-stage.sh` call
(`TREE_ROWS=10-18`). The first img15 run reached its `deqp: summary`
(1890 passed, 0 failed, `complete=1`), but the agent's session was
interrupted before `board.sh` printed its verdict line. Its record was
removed. A second call (`TREE_ROWS=14-18`) armed and rebooted img15 again
(08:27:51). Then the farm daemon restarted, which cut the agent's MCP
console reads. The image booted and ran, and the board came back to Linux
by itself (uptime 0 min at 08:30:39), but none of that console reached the
feed bridge. With no console, that run could never get a verdict, so it was
stopped and its record put aside. A third call (`TREE_ROWS=14-18`, same
images, same sha256) ran rows 15-19 with the relay running the whole time.
Rows 15-19 above and below are that call's.
The image is the same in all three runs (sha256 `7ed5ba42…`), and run one
and run three printed the same counters. No row was rerun to change a
result.

## Rows

`span` is the image's time from the reboot to the Linux kernel's start after
it: `t_reboot` (host clock, `board.sh`'s `meta.txt`) to the next Linux
boot's start. That start is the next row's `t_reboot` minus that Linux's
uptime at its shutdown (the `[uptime]` of the first `watchdog: watchdog0:
watchdog did not stop!` line that opens the next console). For img19 it is
the uptime read over ssh after the session: 111.86 s at 1796720292 (08:58:12
UTC). The span includes SPL, U-Boot, the image load, dEQP and the reset. It
is low by the few seconds the shutdown takes. img14 has no span: the reboot
after it was the first img15 run, and that record was removed (above).
`zephyr t` is the image's own uptime at its last line before the reset
(`dss stats after hold t=N ms`): dEQP plus the 20 s display hold.
`back_after` is `board.sh`'s reboot-to-ssh time; it waits for the relayed
console, so it is late by the relay's lag and is no timing claim.

| row | label | reboot (UTC) | span | zephyr t | begun | pass | fail | n.s. | warn | GPU resets |
|---|---|---|---|---|---|---|---|---|---|---|
| 11 | img11-637c0dd5 | 07:55:00 | 104 s | 95.2 s | 2188 | 2128 | 60 | 0 | 0 | 0 |
| 12 | img12-637c0dd5 | 07:58:38 | 113 s | 103.4 s | 2051 | 2051 | 0 | 0 | 0 | 0 |
| 13 | img13-637c0dd5 | 08:01:42 | 98 s | 88.5 s | 1425 | 1425 | 0 | 0 | 0 | 0 |
| 14 | img14-637c0dd5 | 08:04:33 | - | 100.8 s | 1818 | 1818 | 0 | 0 | 0 | 0 |
| 15 | img15-637c0dd5 | 08:42:14 | 125 s | 115.7 s | 1890 | 1890 | 0 | 0 | 0 | 0 |
| 16 | img16-637c0dd5 | 08:45:22 | 126 s | 117.3 s | 1924 | 1924 | 0 | 0 | 0 | 0 |
| 17 | img17-637c0dd5 | 08:48:40 | 125 s | 115.0 s | 1926 | 1926 | 0 | 0 | 0 | 0 |
| 18 | img18-637c0dd5 | 08:51:59 | 89 s | 78.9 s | 1437 | 1430 | 7 | 0 | 0 | 0 |
| 19 | img19-637c0dd5 | 08:54:34 | 106 s | 98.4 s | 2020 | 2020 | 0 | 0 | 0 | 0 |

begun / pass / fail / n.s. / warn are each image's own `deqp: summary` and
`deqp: done` counters (all cases its filter matched, mustpass or not). Every
row ends far inside the 600 s RTI bound.

The not-Pass cases (`cases.tsv`): img11 has 48 `shaders.derivate.{dfdx,dfdy,fwidth}.texture.*_highp`
and 12 `shaders.fragdepth.{compare,write}.*` Fail. img18 has 7
`shaders.qualification_order.variables.valid.*` Fail ("Image comparison
failed").

## Images and knobs

Each image: `verdin_am62p/am62p54/a53`, `DEQP_MODULE=gles3`, built by
`tools/cts/am62p-deqp-images.sh` under `board-stage.sh` (`rc=0`); 17,296,024
bytes, footprint 119,377,920. sha256:

```
img11-637c0dd5 f12b292fcc35b61de12384a1792e4cebd3d00d5cd7c09a5364d17049629ad8ae
img12-637c0dd5 2413473a8ed31a5487fdba35a1a7549902737a8faaf58aef0cf7a6d817adbf68
img13-637c0dd5 401eeab389b708e35a2c5f4ea9c507cbac407f3fc82aa484d472bfb00388a701
img14-637c0dd5 30bc067bee9e07355d55eddf45f30e801f1d7872d5520e3a462a97e882302825
img15-637c0dd5 7ed5ba42187bb0cd66369deb4effdac7f411f7ebee22e12dc28749bf6a5cca05
img16-637c0dd5 1eb279a57c9325b9565a039d527223798a07ad54a1136cd92d51c16eb7bb6fd4
img17-637c0dd5 77b7a11e01396bc32504f68666434bffc0045978897eda53e8fc403e0974f7f5
img18-637c0dd5 969befe1b75cdc8be9bb7d5d8da7d7b796203d162d18317685be71404ead1b7c
img19-637c0dd5 ac23d6abc781fd6702c6ecae0eed05c74b334dd6f506457222500f82be22d22c
```

Rows 15-19 were rebuilt by each of the three calls. Every rebuild gave the
same sha256 and a byte-identical `.config`.

Native 3D and native 2D arrays were forced on by an `EXTRA_CONF_FILE`
outside the tree, in the environment of every build, holding
`CONFIG_DEQP_PVR_NATIVE_ARRAY=1` and `CONFIG_DEQP_PVR_NATIVE_3D=1`.
`board-stage.sh`'s own `DEQP_PVR_NATIVE_3D` knob was left unset, so its
`stage-notes.txt` reads `unset` and the directories carry no `-n3d` arm. The
resolved `.config` of every image (`configs.txt`) shows
`CONFIG_DEQP_PVR_NATIVE_3D=1`, `CONFIG_DEQP_PVR_NATIVE_ARRAY=1`, REPORT_ES2
off, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=600` (bounded watchdog feeding: every
console has `rti_arm: armed ... fed for 600 s`). Each image's build tree was
deleted after its run.

Commands (environment names only):

```
export $(tools/cts/deps-env.sh am62p | xargs)
EXTRA_CONF_FILE=<file outside the tree> TREE_ROWS=10-18 (then 14-18) \
  BOARD_BOOT=uboot-mmc BOARD_HOST=<lease ssh> BOARD_UART=<local feed bridge> \
  RUN_BOUND=2400 tools/cts/board-stage.sh am62p gles3
```

`board-stage.sh` built the images (`am62p-deqp-images.sh`) and ran them
with `tools/board.sh am62p tree` (`TREE_IMAGE_DIR`, `TREE_TAG=637c0dd5`):
the eMMC one-shot (`/var/yakogl/once-*.bin`, read back equal), the env arm
read back, reboot, the console capture, Linux back, the one-shot removed
(read back). One GL client: one image at a time, nothing else on the board.
After the session no one-shot was left, no board lease was held, and
`yako_once` / `yako_default` were empty.

## The console (feed bridge)

The farm's console lease held the serial bridge, so the console reached
`board.sh` through the feed bridge of `tools/cts/README.md` ("The console
under a farm console lease"). `tools/am62p_netboot_uart.py feed` served a
local port as `BOARD_UART`. The agent fed it with MCP `serial_read` windows
of `max_bytes` 262144, each read from about 130 KB before the end of the
previous one so that each reply was saved to a file. Each window had its
`\xNN` escapes decoded, its length checked against the reply's `bytes` and
offsets, and only the bytes past the last appended offset appended (overlap
trimmed). No window was truncated and no offset inside a row's capture was
skipped. The MCP shows a byte that is not UTF-8 as U+FFFD; the relay wrote
it as one `?` (one such byte per reset, line noise). `RUN_BOUND=2400`
covered the relay's lag. `console.ts` times are the relay's, so the
consoles here drop `board.sh`'s `HH:MM:SS` prefix.

## Files

- `<label>.console.txt`: after the three `#` lines every committed `.txt`
  starts with, `board.sh`'s `console.txt` of the row (from the
  previous Linux's shutdown to the next Linux login), time prefix dropped,
  NULs dropped, redacted: SoM and carrier serial numbers -> `<serial>`, the
  board's host name -> `<board-host>` (by `board.sh`), the UART device name
  -> `<tty>`, U-Boot's boot device node in its `Booting bootflow` line ->
  `<bootdev>`, and every dotted quad -> `<ip>` (the only ones were
  `board.sh`'s scrub of the GPU's BVNC line and of the dEQP version string).
- `slice.txt`: the slice's keys (`tools/cts/log/README.md`, "The slice
  format"); `variant=native-3d-array`, because at 637c0dd5 the library's
  defaults for both were off, so this run is not the default build of that
  commit.
- `cases.tsv`: one line per case the nine consoles gave a result (`case`,
  `status`, `value`, `detail`), written by `python3 -I tools/cts/slices.py
  cases` from the consoles and checked by `slices.py check`.
- `console-grep.txt`: `grep -naE 'HWR|fence.*timeout|watchdog'` over each
  console. Read it this way: `watchdog` lines are Linux's own watchdog at
  shutdown, and `rti_arm` is not matched. `HWR` matches only the
  `render: HWRT` setup lines. No `fence.*timeout` line.
  `tools/cts/console-scan.sh tools/cts/am62p-gles3-tree.txt 637c0dd5` over
  this slice: `hwr=0 fence=0 verdict=done` on all nine rows. Its `wdog=3`
  counts the `U-Boot SPL` banners after the first, not a watchdog: each
  console holds two boots, the image's and Linux's after its reset, and
  each boot prints an R5 and an A53 SPL banner.
- `configs.txt`: the Kconfig knobs of each image's resolved `.config`.
