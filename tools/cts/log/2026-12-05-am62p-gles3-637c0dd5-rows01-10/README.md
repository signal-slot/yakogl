<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 1-10 at 637c0dd5, native 3D and native arrays on

One board session on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-05,
08:40-09:45 UTC (host and board clocks agreed to under a second). Plan #313,
item ts-01-10: rows 1-10 of `tools/cts/am62p-gles3-tree.txt` (`TREE_ROWS`
0-9, labels `img1-637c0dd5` .. `img10-637c0dd5`). The plan named this
slice `2026-11-...`; the directory carries the run day, 2026-12-05, as
`slice.txt`'s `date=` must (`tools/cts/log/README.md`).

commit: 637c0dd5

- Commit: `637c0dd5` (`637c0dd5d87eb652bd7ef76d535316f3eb96768b`, on
  `origin/main`), a clean detached worktree (`git describe`: `637c0dd5d`);
  every image prints `sample: build tree=637c0dd5d table=6c5b8a70`. Rows 1-10
  of the tree file are the same at this commit and at the current tip.
- Stage 1: VK-GL-CTS 93bca01 (`DEQP_WORK` of `tools/cts/deps-env.sh --build
  --board am62p`, and the gles3 stage 1 beside it built by
  `cts-build-zephyr.sh MODULE=gles3` exactly as `board-stage.sh` builds it).
- Result: all 10 rows `verdict=done`, every image ended by its own
  `deqp: summary` (`complete=1`, 0 cases without a result). 9 rows with 0
  GPU resets; img2 (`fbo.api` .. `fbo.depth`) `done_with_resets` with 100
  GPU recoveries. No RTI watchdog reset, no `render: fence N timeout`
  line, no board hang.

## Verdict lines (tools/board.sh, verbatim after `row NN: `)

```
row 01: board.sh am62p img1-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=194s
row 02: board.sh am62p img2-637c0dd5 rc=4 verdict=done_with_resets boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=100 record=absent back_after=278s
row 03: board.sh am62p img3-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=167s
row 04: board.sh am62p img4-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=269s
row 05: board.sh am62p img5-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=145s
row 06: board.sh am62p img6-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
row 07: board.sh am62p img7-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=532s
row 08: board.sh am62p img8-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=431s
row 09: board.sh am62p img9-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=612s
row 10: board.sh am62p img10-637c0dd5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=245s
```

img2 is recorded as it ran: `done_with_resets`, `resets=100` is
`board.sh`'s `pvr_resets` (the firmware's HWR counter); its console has 75
`render: HWR during fence` lines and the firmware's HWR dumps (`BIF read`
faults, `dm=3`), around the `fbo.blit` / `fbo.color` cases (the
`fbo.color.tex3d.*` cases fail there), one `pvr_backend: kick 5254 did not
complete (-5)` (an aborted kick among the recoveries, not the 20 s wait
running out) and three `cube(draw): the GPU work did not complete; nothing to
read` lines. Every case still got a result. It was not rerun.

`tools/cts/console-scan.sh tools/cts/am62p-gles3-tree.txt 637c0dd5` over this
slice: `hwr=0 fence=0` for every row but img2 (`hwr=75 fence=1`, the kick
line above, `FLAG`); `wdog=3` on every row counts the `U-Boot SPL` banners
after the first (each console holds two boots, each with an R5 and an A53
SPL banner: the image's boot and Linux's after its reset), not a watchdog.

## Rows

`span` is the image's time from the reboot to the Linux kernel's start after
it: `t_reboot` (host clock, `board.sh`'s `meta.txt`) to the next Linux
boot's start, which is the next row's reboot time minus that Linux's uptime
at its shutdown (the `[uptime]` of the `systemd-shutdown ... watchdog` lines
that open the next console), and for img10 the uptime read over ssh after
the session (175.04 s at 09:46:57). The span includes SPL, U-Boot, the
image load, dEQP and the reset; it is low by the few seconds the shutdown
takes (img1: 105 s this way, 109 s from the uptime read over ssh at
08:42:56). `back_after` is `board.sh`'s reboot-to-ssh time; it waits for the
relayed console, so it is late by the relay's lag (below) and is no timing
claim.

| row | label | reboot (UTC) | span | begun | pass | fail | n.s. | warn | GPU resets |
|---|---|---|---|---|---|---|---|---|---|
| 1 | img1-637c0dd5 | 08:40:25 | 105 s | 1726 | 1726 | 0 | 0 | 0 | 0 |
| 2 | img2-637c0dd5 | 08:45:22 | 224 s | 1956 | 1576 | 125 | 255 | 0 | 100 |
| 3 | img3-637c0dd5 | 08:51:27 | 112 s | 1683 | 1543 | 72 | 68 | 0 | 0 |
| 4 | img4-637c0dd5 | 08:55:45 | 218 s | 1981 | 1981 | 0 | 0 | 0 | 0 |
| 5 | img5-637c0dd5 | 09:01:40 | 90 s | 1662 | 1357 | 148 | 157 | 0 | 0 |
| 6 | img6-637c0dd5 | 09:05:29 | 154 s | 1585 | 1558 | 16 | 0 | 11 | 0 |
| 7 | img7-637c0dd5 | 09:10:10 | 484 s | 420 | 420 | 0 | 0 | 0 | 0 |
| 8 | img8-637c0dd5 | 09:20:31 | 354 s | 330 | 282 | 18 | 0 | 30 | 0 |
| 9 | img9-637c0dd5 | 09:29:13 | 477 s | 366 | 306 | 18 | 0 | 42 | 0 |
| 10 | img10-637c0dd5 | 09:40:52 | 190 s | 1119 | 1061 | 20 | 0 | 38 | 0 |

begun / pass / fail / n.s. / warn are each image's own `deqp: summary` and
`deqp: done` counters (all cases its filter matched, mustpass or not). Each
of the rows ends inside the 600 s RTI bound by a wide margin except img7 and img9
(dEQP's part of their span is about 400 s). The relay windows bracket every
span the same way (the kernel line was in a window read at most 3 min after
the computed start).

Over the 12,104 mustpass cases rows 1-10 select (`deqp-uart-tally.py
--mustpass tools/cts/gles3-mustpass.txt` over the ten consoles): 11,092 Pass,
413 Fail, 480 NotSupported, 115 QualityWarning, 4 CompatibilityWarning, 0
without a result. `cases.tsv` lists every case the consoles gave a result,
mustpass or not.

## Images and knobs

Each image: `verdin_am62p/am62p54/a53`, `DEQP_MODULE=gles3`, built by
`tools/cts/am62p-deqp-images.sh` under `board-stage.sh` (`rc=0`, the
`.config` passed `check-deqp-images.py --config --gles3`); 17,296,024 bytes,
footprint 119,377,920. sha256:

```
img1-637c0dd5  6fac574343ccd466333d20d4ec5332e5eff1bcb698bad7c0752938e9ca9a48e1
img2-637c0dd5  56c820a9ebc97c465e6a5fba3bf0494a05b4c3c74d975aca3ab721b575a0c60b
img3-637c0dd5  9fd4fee124b5c61c216a2ded92dcaf619e0a3a9bb00f0d1ee3491fa928307e05
img4-637c0dd5  4269530a14e70473d9cbd40f9c41be1ae1606972f09bf9efa104b7d512da8143
img5-637c0dd5  dfb604c5bec7e96ea96f800d170ee48ae7f9acc756b5c011646c93df8acdc048
img6-637c0dd5  0613cd9a6e18ca2b0aac7ba6cecb339880e38fe8d3678e2dc0c99783118b2a34
img7-637c0dd5  9bd0bebf6fa5dec80fd75c56662ad43c39f7e077064cbf2575c5054b2ea514ae
img8-637c0dd5  e35b322f22aed17a4853ca9b332d7cf5d84f184075eb46e6213a877cf17043e3
img9-637c0dd5  e248f0a8a923d9aca9d1a22bb03783c65a988c19650c37da158b0f9add55a9f0
img10-637c0dd5 5223b538cb12a18414485c267673b57b9f954d7aac0b7b5a96393eb59b419301
```

Native 3D and native 2D arrays were forced on by an `EXTRA_CONF_FILE`
outside the tree, in the environment of every build, holding
`CONFIG_DEQP_PVR_NATIVE_3D=1` and `CONFIG_DEQP_PVR_NATIVE_ARRAY=1` (Zephyr
reads `EXTRA_CONF_FILE` from the environment; the build log says
`Merged configuration`). `board-stage.sh`'s own `DEQP_PVR_NATIVE_3D` knob was
left unset, so its `stage-notes.txt` reads `unset` and the directories carry
no `-n3d` arm; the resolved `.config` of every image (`configs.txt`) shows
`CONFIG_DEQP_PVR_NATIVE_3D=1`, `CONFIG_DEQP_PVR_NATIVE_ARRAY=1`, REPORT_ES2
off, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=600` (bounded watchdog feeding: the image
arms the RTI and feeds it for 600 s; every console has `rti_arm: armed ...
fed for 600 s`). Each image's build tree was deleted after its run.

Commands, once per row K = 0..9 (environment names only):

```
export $(tools/cts/deps-env.sh am62p | xargs)
EXTRA_CONF_FILE=<file outside the tree> TREE_ROWS=K BOARD_BOOT=uboot-mmc \
  BOARD_HOST=<lease ssh> BOARD_UART=<local feed bridge> RUN_BOUND=1800 \
  tools/cts/board-stage.sh am62p gles3
```

Each call built row K's image (`am62p-deqp-images.sh`) and ran it with
`tools/board.sh am62p tree` (`TREE_IMAGE_DIR`, `TREE_TAG=637c0dd5`): the
eMMC one-shot (`/var/yakogl/once-*.bin`, read back equal), the env arm read
back, reboot, the console capture, Linux back, the one-shot removed (read
back). One GL client: one image at a time, nothing else on the board; after
the session no one-shot was left and no `yako_once` / `yako_default` was set.

## The console (feed bridge)

The farm's console lease held the serial bridge, so the console reached
`board.sh` through the feed bridge of `tools/cts/README.md` ("The console
under a farm console lease"): `tools/am62p_netboot_uart.py feed` on a local
port as `BOARD_UART`, fed by the agent with MCP `serial_read` windows of
`max_bytes` 262144, each read from about 140 KB before the end of the
previous one (so each result was large enough to be saved to a file), its
`\xNN` escapes decoded, its length checked against the reply's `bytes` and
offsets, and only the bytes past the last appended offset appended (overlap
trimmed). No window was truncated and no offset was skipped. The MCP shows a
byte that is not UTF-8 as U+FFFD; the relay wrote it as one `?` (one such
byte, line noise at a reset). `RUN_BOUND=1800` covered the relay's lag (up to
about 3 min). `console.ts` times are the relay's, so the consoles here drop
`board.sh`'s `HH:MM:SS` prefix.

## Files

- `<label>.console.txt`: `board.sh`'s `console.txt` of the row (from the
  previous Linux's shutdown to the next Linux login), time prefix dropped,
  NULs dropped, redacted: SoM and carrier serial numbers -> `<serial>`, the
  board's host name -> `<board-host>`, the UART device name -> `<tty>`,
  U-Boot's boot device node in its `Booting bootflow` line -> `<bootdev>`,
  and every dotted quad -> `<ip>` (the only ones were `board.sh`'s scrub of the
  GPU's BVNC line, `BVNC <ip>`).
- `slice.txt`: the slice's keys (`tools/cts/log/README.md`, "The slice
  format"); `variant=native-3d-array`, because at 637c0dd5 the library's
  defaults for both were off (`PVR_NATIVE_3D_DEFAULT` and
  `PVR_NATIVE_ARRAY_DEFAULT` are 0 in its `src/shaderc/mod.rs`), so this
  run is not the default build of that commit.
- `cases.tsv`: one line per case the ten consoles gave a result (`case`,
  `status`, `value`, `detail`), written by `python3 -I tools/cts/slices.py
  cases` from the consoles and checked by `slices.py check`.
- `console-grep.txt`: `grep -naE 'HWR|fence.*timeout|watchdog'` over each
  console. Read it this way: `watchdog` lines are Linux's own watchdog at
  shutdown and `rti_arm` is not matched; `fence.*timeout` matches only the
  `fence_sync.client_wait_sync_timeout_*` case names (img3), never a
  `render: fence N timeout` line; `HWR` matches `render: HWRT` setup lines in
  every image and the 75 `render: HWR during fence` recoveries with their
  dumps in img2 only.
- `configs.txt`: the Kconfig knobs of each image's resolved `.config`.
