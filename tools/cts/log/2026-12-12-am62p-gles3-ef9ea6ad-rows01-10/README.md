<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 1-10 at ef9ea6ad, native 3D and native arrays on

One board session on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-12,
12:35-13:27 UTC (host and board clocks agreed to the second). Plan #262,
item t2-s1 (session S1 of the whole tree at one commit): rows 1-10 of
`tools/cts/am62p-gles3-tree.txt` (`TREE_ROWS` 0-9, labels `img1-ef9ea6ad` ..
`img10-ef9ea6ad`).

commit: ef9ea6ad

- Commit: `ef9ea6ad` (`ef9ea6ad036c8c98141a9962ff5e4fb3534fd515`, on
  `origin/main`, holding the img2 reset fixes `c62bdff5` and `9f47b0f42`), a
  clean detached worktree (`git describe`: `ef9ea6ad0`); every image prints
  `YAKOGL_SAMPLE_TREE=ef9ea6ad0 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The tree file
  at this commit has 49 rows.
- Stage 1: VK-GL-CTS 93bca01, the gles3 stage 1 built by
  `cts-build-zephyr.sh MODULE=gles3` exactly as `board-stage.sh` builds it
  (`CTS` = the dependency layout's VK-GL-CTS tree at 93bca01).
- Result: all 10 rows `verdict=done`, every image ended by its own
  `deqp: summary` (`complete=1`, 0 cases without a result). 0 GPU resets in
  every row, img2 included (`fbo.api` .. `fbo.depth`, the row that had 100
  GPU recoveries at 637c0dd5). No `render: HWR during fence` line, no
  `render: fence N timeout` line, no kick that did not complete, no RTI
  watchdog reset, no board hang.

## Verdict lines (tools/board.sh, verbatim after `row NN: `)

```
row 01: board.sh am62p img1-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=217s
row 02: board.sh am62p img2-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=212s
row 03: board.sh am62p img3-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=177s
row 04: board.sh am62p img4-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=295s
row 05: board.sh am62p img5-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=157s
row 06: board.sh am62p img6-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=200s
row 07: board.sh am62p img7-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=467s
row 08: board.sh am62p img8-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=407s
row 09: board.sh am62p img9-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=478s
row 10: board.sh am62p img10-ef9ea6ad rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=220s
```

`board.sh am62p tree` exited 0, and `tools/cts/board-stage-lossy.py` over
the record printed `ok: no done_lossy row in 10 image row(s)`. Its GPU reset
scan printed `no recoveries line; GPU reset lines: 0` for every row.

## Resets

- GPU recoveries (`board.sh`'s `pvr_resets`): 0 in every row, 0 for the
  session. img2: 0 (637c0dd5: 100).
- Board reboots outside the rows: none seen. Each row's console holds two
  boots (the image's and Linux's after it: four `U-Boot SPL` banners, an R5
  and an A53 one each) and nothing else.
- `console-grep.txt` (below) holds no `HWR during fence` and no
  `fence N timeout` line; its `HWR` matches are the `render: HWRT` setup lines
  only, and its `watchdog` matches are Linux's own watchdog at shutdown and
  the image's `board: watchdog armed` line.

## Rows

`back_after` is `board.sh`'s reboot-to-ssh time; it waits for the relayed
console, so it is late by the relay's lag (below) and is no timing claim.
The reboot time is the host clock of `board.sh`'s `meta.txt` (`t_reboot`).
begun / pass / n.s. / warn are each image's own `deqp: summary` and
`deqp: done` counters; no image counted a failure.

| row | label | reboot (UTC) | back_after | begun | pass | fail | n.s. | warn | GPU resets |
|---|---|---|---|---|---|---|---|---|---|
| 1 | img1-ef9ea6ad | 12:35:55 | 217 s | 1701 | 1701 | 0 | 0 | 0 | 0 |
| 2 | img2-ef9ea6ad | 12:39:58 | 212 s | 1905 | 1650 | 0 | 255 | 0 | 0 |
| 3 | img3-ef9ea6ad | 12:43:56 | 177 s | 1683 | 1615 | 0 | 68 | 0 | 0 |
| 4 | img4-ef9ea6ad | 12:47:21 | 295 s | 1975 | 1975 | 0 | 0 | 0 | 0 |
| 5 | img5-ef9ea6ad | 12:52:44 | 157 s | 1643 | 1486 | 0 | 157 | 0 | 0 |
| 6 | img6-ef9ea6ad | 12:55:48 | 200 s | 1557 | 1548 | 0 | 0 | 9 | 0 |
| 7 | img7-ef9ea6ad | 12:59:33 | 467 s | 333 | 333 | 0 | 0 | 0 | 0 |
| 8 | img8-ef9ea6ad | 13:07:47 | 407 s | 304 | 304 | 0 | 0 | 0 | 0 |
| 9 | img9-ef9ea6ad | 13:15:02 | 478 s | 332 | 332 | 0 | 0 | 0 | 0 |
| 10 | img10-ef9ea6ad | 13:23:23 | 220 s | 671 | 671 | 0 | 0 | 0 | 0 |

Every image ended by its own `deqp: summary` before the 600 s RTI bound;
img7 and img9 have the thinnest margin (their reboot-to-ssh time includes
the relay's lag and Linux's boot).

Every case the ten images began is in `tools/cts/gles3-mustpass.txt`
(`deqp-uart-tally.py --mustpass tools/cts/gles3-mustpass.txt` over the ten
consoles: every case seen has a result; the images are built from mustpass
cases only since `7395119f0`). `cases.tsv` lists every case the consoles
gave a result.

## Images and knobs

Each image: `verdin_am62p/am62p54/a53`, `DEQP_MODULE=gles3`, built by
`tools/cts/am62p-deqp-images.sh` with the environment `board-stage.sh am62p
gles3` gives it (`rc=0` for every row). sha256:

```
img1-ef9ea6ad  5e176ae6bbc95c51bf6e175f3e17122bb46d7255ed6d4034eed39cdc41a89359
img2-ef9ea6ad  5024e463dc2e6e47e68012338f8b91d6a8dc7f8850530a418d0efad85395197b
img3-ef9ea6ad  15f45d534d1136ffb4a6f009960f288883872c8d96f422eb6bb5ac9541fbfde2
img4-ef9ea6ad  730579f1c3ed50dd96f000c8104b081a43088c9402726d2e55cd115be5e9c2c9
img5-ef9ea6ad  78b635d7a97c80439d5e5cb19b69e06925d850e1b5857693f97d4e4016488253
img6-ef9ea6ad  93d74cc6d05e0c40282b5c71561a42d1bc075f7df26950bf8339eec404520b2a
img7-ef9ea6ad  d9754fbbe8f3b7844d144d01d76153ea7afac52ee3fda1bfc7beab5007e56f47
img8-ef9ea6ad  4f94835d20c01eee89e9e095b256d2b7c2f65c40e10a387845ad9d1c5dfeaf8b
img9-ef9ea6ad  6e7cf5b0cdf5a526bce0125e3b1d76e9916cb292709408e272de7436c3c24d38
img10-ef9ea6ad 8d430307cbc94356e0e0a5cdf8ce6f0206ac437f9e0142c1983f4e46fb14c390
```

Native 3D and native 2D arrays were forced on with the stage's own arms,
`DEQP_PVR_NATIVE_3D=1` and `DEQP_PVR_NATIVE_ARRAY=1` (no `EXTRA_CONF_FILE`
was needed at this commit: `am62p-deqp-images.sh` passes both as
`-DCONFIG_...`). The build and record directories carry the arm
(`am62p-gles3-ef9ea6ad-n3d1-narr1`). The resolved `.config` of every image
(`configs.txt`) shows `CONFIG_DEQP_PVR_NATIVE_3D=1`,
`CONFIG_DEQP_PVR_NATIVE_ARRAY=1`, REPORT_ES2 off, `CONFIG_YAKOGL_MSAA_FBO=y`
(the gles3 images' default), `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=600` (bounded watchdog feeding: every
console has `rti_arm: armed ... fed for 600 s`).

The commands, as `board-stage.sh am62p gles3` runs them (environment names
only). The stage's dependency check refuses this host because the GLES2
stage 1 (`DEQP_WORK`) is absent, which the gles3 stage never reads; its two
steps were run by hand with exactly the stage's environment:

```
export $(tools/cts/deps-env.sh am62p | xargs)
DEQP_MODULE=gles3 YAKOGL_MSAA_FBO= DEQP_PVR_NATIVE_3D=1 DEQP_PVR_INSTANCE_DIVISOR= \
  DEQP_PVR_NATIVE_ARRAY=1 TREE_ROWS=0-9 DEQP_WORK=<gles3 stage 1> \
  tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt \
  build/deqp/am62p-gles3-ef9ea6ad-n3d1-narr1 ef9ea6ad >> .../build.out
BOARD_HOST=<lease ssh> BOARD_UART=<local feed bridge> BOARD_BOOT=uboot-mmc \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=1800 RETURN_BOUND=240 \
  TREE_IMAGE_DIR=build/deqp/am62p-gles3-ef9ea6ad-n3d1-narr1 TREE_TAG=ef9ea6ad \
  TREE_ROWS=0-9 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt \
  records/am62p/deqp-gles3-ef9ea6ad-n3d1-narr1
python3 -I tools/cts/board-stage-lossy.py records/am62p/deqp-gles3-ef9ea6ad-n3d1-narr1
```

Before the session a stale one-shot of an earlier session
(`/var/yakogl/once-img17-*.bin`) was removed and `tools/board.sh am62p
disarm` run, as the stage's `clear_stale_once` does. `board.sh tree` then,
per row: the eMMC one-shot (read back equal), the env arm, reboot, the
console capture, Linux back, the one-shot removed (read back). One GL
client: one image at a time, nothing else on the board; after the session no
one-shot was left in `/var/yakogl/`.

## The console (feed bridge)

The farm's console lease held the serial bridge, so the console reached
`board.sh` through the feed bridge of `tools/cts/README.md` ("The console
under a farm console lease"): `tools/am62p_netboot_uart.py feed` on a local
port as `BOARD_UART`, fed by the agent with MCP `serial_read` windows of
`max_bytes` 262144, each read from the end of the previous one or up to
150,000 bytes before it (so each reply was saved to a file), its `\xNN` escapes decoded, its length checked against the
reply's `bytes` and offsets, and only the bytes past the last appended
offset appended (overlap trimmed). No reply was truncated and no offset was
skipped. A byte the MCP showed as U+FFFD was written as one `?`.
`RUN_BOUND=1800` covered the relay's lag. `console.ts` times are the
relay's, so the consoles here drop `board.sh`'s `HH:MM:SS` prefix.

## Files

- `<label>.console.txt`: `board.sh`'s `console.txt` of the row (from the
  previous Linux's shutdown to the next Linux login), time prefix dropped,
  NULs dropped, redacted: SoM and carrier serial numbers -> `<serial>`, the
  board's host name -> `<board-host>` (by `board.sh`), the UART device name
  -> `<tty>`, U-Boot's boot device node in its `Booting bootflow` line ->
  `<bootdev>`, and every dotted quad -> `<ip>` (the only ones were the GPU's
  BVNC line, `BVNC <ip>`).
- `slice.txt`: the slice's keys (`tools/cts/log/README.md`, "The slice
  format"); `variant=native-3d-array`, the same variant as the 637c0dd5
  slices, so the three ef9ea6ad sessions and the earlier tree read as one
  variant.
- `cases.tsv`: one line per case the ten consoles gave a result, written by
  `python3 -I tools/cts/slices.py cases` from the consoles and checked by
  `slices.py check`.
- `console-grep.txt`: `grep -naE 'HWR|fence.*timeout|watchdog'` over each
  console (read it as described under "Resets").
- `configs.txt`: the Kconfig knobs of each image's resolved `.config`.
