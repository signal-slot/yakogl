<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 16-29, booted by U-Boot from the eMMC (uboot-mmc), at 02d37ba7

Plan #373 item x2-signoff-tree2, issue #23138 (support gate, criterion c3):
the second half (`-b`) of the sign-off tree, entries 16-29 (selectors 15-28)
of `tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS
3.24, U-Boot 2020.04-at30). The X2 stands in for the Verdin iMX8M Plus (same
SoC and GPU), which is off the farm. **Boot form: `uboot-mmc`**: every entry
is one U-Boot one-shot, Atmark's U-Boot loading the image from a file on the
eMMC (`load mmc 2:5 0x60000000 /tmp/yakogl/once-<token>.bin`, `go
0x60000000`), the next boot Armadillo Base OS again. No kexec-dev run is in
this slice. Entries 1-15 are the `-a` slice
(`2026-12-14-x2-gles2-02d37ba7-a`), from the same commit and the same image.

One session, 2026-12-14, 21:49:43 to 22:17:36 UTC on the host (the tree's
first entry to the return of its last).

## What ran, against what

- Commit: `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`), the `-a`
  slice's commit. The image was rebuilt from a clean worktree of that commit
  on this task machine (its stage 1 was not cached here).
- One table image for all 29 entries: `IMX8MP_BOARD=x2
  tools/cts/imx8mp-deqp-build.sh deqp-02d37ba7 'dEQP-GLES2.info.*' --table
  tools/cts/imx8mp-full-tree.txt` (`armadillo_x2/mimx8ml8/a53`), over a
  stage 1 of VK-GL-CTS 93bca01 built the same day by
  `tools/cts/imx8mp-deqp-stage1.sh`. sha256
  `cf90f78644b296a763fd0a1efd623fb0aa98d8a232c9dd7f13c2650168ef3ab7`,
  10944104 bytes: **the same bytes as the `-a` slice's image**. Build stamp
  `YAKOGL_SAMPLE_TREE=02d37ba7a YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr
  `af17c0c8aa2a`; each console begins `sample: build tree=02d37ba7a
  table=6c5b8a70`.
- `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf`: `PASS` (the
  marker `gc_wdog_arm: armed` in a PT_LOAD segment, highest end under the
  0x70000000 limit).
- The runner (`tools/board.sh`) was main's at the time of the session; it
  stamps each run `build 1ebe1377e`. The image, not the runner, is what was
  measured.

## The commands

From a lent task machine: the board by ssh, the console through the farm's
serial lease. Host environment names in effect: `BOARD_HOST`, `BOARD_BOOT`
(`uboot-mmc`), `X2_KEEP_KEY` (1), `X2_TOOLS`, `NETBOOT_BACKUP_DIR`,
`TREE_ROWS` (15-28), `TREE_IMAGE`. `NAMES` left at its default.

```sh
tools/board.sh x2 status        # install: absent
tools/board.sh x2 install       # env saved first, UNDO printed, one fw_setenv
tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261214-2149-deqp-gles2-02d37ba7-b
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
tools/board.sh x2 tally records/x2/20261214-2149-deqp-gles2-02d37ba7-b
```

The hook was absent when the session began and was installed by the runner;
after `uninstall`, `fw_printenv` equals the runner's backup taken before
`install` (every variable line; only libubootenv's `Environment OK, copy N`
header differs). Nothing staged was left on the board (`/var/tmp/yakogl`
gone).

`X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` built with the Zephyr SDK's
`aarch64-zephyr-elf-gcc -O2 -static -nostdlib -nostartfiles -ffreestanding
-fno-stack-protector` and a linker script placing the text at 0x400000, as
for the `-a` slice.

## Verdict lines

Verbatim as `tools/board.sh` printed them during the tree (`tally`, run with
`BOARD_BOOT=uboot-mmc`, recomputes the same lines):

```
board.sh x2 e15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0860,00000050,00000000 back_after=141s uptime=101s
board.sh x2 e16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0840,000000c0,00000000 back_after=52s uptime=16s
board.sh x2 e17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000005a,00000000 back_after=58s uptime=19s
board.sh x2 e18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0834,0000003a,00000000 back_after=44s uptime=18s
board.sh x2 e19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000424,00000000 back_after=84s uptime=20s
board.sh x2 e20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000035f,00000000 back_after=136s uptime=17s
board.sh x2 e21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b084e,000002c7,00000000 back_after=78s uptime=19s
board.sh x2 e22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08ac,000000ed,00000009 back_after=47s uptime=19s
board.sh x2 e23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d8,0000018c,00000000 back_after=51s uptime=18s
board.sh x2 e24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a6,000004f3,00000000 back_after=83s uptime=16s
board.sh x2 e25 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000025a,00000000 back_after=70s uptime=21s
board.sh x2 e26 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0836,0000023b,00000000 back_after=109s uptime=14s
board.sh x2 e27 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c6,000000fe,00050000 back_after=61s uptime=18s
board.sh x2 e27-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,4b3a5417,db733a1d back_after=58s uptime=15s
board.sh x2 e27-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,ffff9f30,ffffffff back_after=61s uptime=18s
board.sh x2 e28 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c8,000000eb,00000019 back_after=227s uptime=19s
```

Every entry `verdict=done boot=uboot-mmc row boot_verdict=cycled`. The two
`e27-p0`, `e27-p1` boots are the name pages of entry 28 (selector 0x8000 |
page << 8 | 27), run by the tree because that entry had "other" cases.

## Result

From the LPGPR records (`results.tsv`, `tools/board.sh x2 tally`): entries
16-29, 6655 cases begun, 6616 Pass, **Fail 0**, NotSupported 34, other 5, no
case without a result.

- Entry 23 (`negative_api.*`): 9 NotSupported, the
  `negative_api.texture.compressedtexsubimage2d_*` cases.
- Entry 28 (`draw.*`, `attribute_location.*`, `rasterization.*`,
  `buffer.*`): 5 QualityWarning, `rasterization.interpolation.basic.lines`,
  `.line_strip`, `.line_strip_wide`, `rasterization.interpolation.projected.lines`,
  `.lines_wide`.
- Entry 29 (`default_vertex_attrib.*` .. `multisampled_render_to_texture.*`):
  25 NotSupported, the `clip_control.*` (8), `multisample.*` (16) and
  `multisampled_render_to_texture.readpixels` cases.

Every one of the 34 NotSupported names is in `tools/cts/es2-accepted.txt`
(checked against the consoles). Every other case of entries 16-29 passed.
The names and statuses are in `cases.tsv` (`listed=notpass`: an absent case
of entries 16-29 passed).

`tools/board.sh x2 tally` ends `stage1: FAIL` for this record: it reads the
whole 29-entry tree, and entries 1-15 are not in this half (the `-a` slice);
without the consoles in the run directories it also cannot check the
NotSupported names and counts the "other" as crashes. None of that is a
failure of entries 16-29.

## The console, and what was done to it by hand

The serial lease held the bridge's one connection, so `BOARD_UART` was not
set and the runner captured no console (`resets=unread` in every verdict
line). The consoles of the three entries with non-Pass cases were read out
of the lease's buffer with `serial_read` right after each finished, from the
hook line `yakogl-netboot: once=eNN-...` to `I: sample done (0): resetting
the SoC`: CR removed, the `yk-record:` progress lines (two a case) left out,
the stray byte after the last line dropped; nothing else changed.

- `e22.console.txt` (entry 23): `Failed: 0/246`, `Not supported: 9/246`,
  `deqp: summary: 246 cases begun, 246 with a result, 0 without`.
- `e27.console.txt` (entry 28): `Failed: 0/259`, `Warnings: 5/259`,
  `deqp: summary: 259 cases begun, 259 with a result, 0 without`.
- `e28.console.txt` (entry 29): `Failed: 0/260`, `Not supported: 25/260`,
  `deqp: summary: 260 cases begun, 260 with a result, 0 without`.

The consoles of the other entries are not in this slice; their records are
all-Pass counts.

## Resets and span

GPU recoveries: unread for the all-Pass entries (no console); the three
consoles above have none. Board reboots: each entry is two boots by design
(`reboot` into the one-shot, the image's own SoC reset back into Linux); the
board came back within the runner's bound every time (`back_after` 44-227 s).
No other reboot.

## Files

- `slice.txt`, `cases.tsv` (`listed=notpass`: the 34 NotSupported and 5
  QualityWarning).
- `results.tsv`: the runner's count table (rows 0-14 `-`: not run here).
- `e22.console.txt`, `e27.console.txt`, `e28.console.txt`: as above.
