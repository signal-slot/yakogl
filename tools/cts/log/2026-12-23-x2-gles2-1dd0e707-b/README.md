<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 16-29, booted by U-Boot from the eMMC (uboot-mmc), at 1dd0e707

Plan #373 item x2-signoff3-tree-b, issue #23138 (support gate, criterion 2):
the second half (`-b`) of the sign-off tree. It covers entries 16-29
(selectors 15-28) of `tools/cts/imx8mp-full-tree.txt`, **measured on the
Armadillo-X2** (Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL,
Armadillo Base OS 3.24, U-Boot 2020.04-at30). The X2 stands in for the Verdin
iMX8M Plus (same SoC and GPU), which is off the farm.

**Boot form: `uboot-mmc`.** Every entry is one U-Boot one-shot: Atmark's U-Boot
loads the image from a file on the eMMC (`load mmc 2:5 0x60000000
/tmp/yakogl/once-<token>.bin`) and starts it with `go 0x60000000`. The next
boot is Armadillo Base OS again. This slice has no kexec-dev run. Entries 1-15
are the `-a` slice (`2026-12-22-x2-gles2-1dd0e707-a`), from the same commit and
the same image bytes.

One session on 2026-12-23, 18:37:47 to 19:08:21 UTC (host clock): from the
start of the tree's first entry to the return of its last boot.

## What ran, against what

- Commit: `1dd0e707` (`1dd0e707b535da434beaaaa82f7e66d9388dd565`), the commit
  of `2026-12-21-x2-gltest-1dd0e707`, `2026-12-21-x2-glmark2-1dd0e707` and
  `2026-12-22-x2-gles2-1dd0e707-a`. The image and the runner came from a clean
  worktree of exactly that commit, with no commit on top.
- One table image for all 29 entries, rebuilt on this task machine by
  `tools/cts/board-stage.sh x2 deqp` (`IMX8MP_BOARD=x2
  tools/cts/imx8mp-deqp-build.sh deqp-1dd0e707 'dEQP-GLES2.info.*' --table
  tools/cts/imx8mp-full-tree.txt`, `armadillo_x2/mimx8ml8/a53`), over a stage 1
  of VK-GL-CTS 93bca01 built the same day (`tools/cts/deps-env.sh --build
  --board imx8mp DEQP_WORK`).
  - `zephyr.bin` sha256
    `559a3f790e6c59d6ec6d369fabf6cff0d07e0e99552a73a706d3a655c3ffe76c`,
    11143352 bytes: **the same bytes as the `-a` slice's image**.
  - Build stamp `tree=1dd0e707b table=6c5b8a70` (each console begins `sample:
    build tree=1dd0e707b table=6c5b8a70`), Zephyr `af17c0c8aa2a`.
- `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` and
  `zephyr.bin` printed `PASS` (lowest paddr 0x60000000, highest end under the
  0x70000000 limit, the marker `gc_wdog_arm: armed` in the .bin).
- Kconfig: `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`, `CONFIG_DEQP_REPORT_ES2=y`,
  `CONFIG_YAKOGL_REPORT_ES2=y`.

## The commands

From a lent task machine: the board by ssh, the console through the farm's
serial lease. Host environment names in effect: `BOARD_HOST`, `BOARD_BOOT`
(`uboot-mmc`), `X2_KEEP_KEY` (1), `X2_TOOLS`, `NETBOOT_BACKUP_DIR`,
`TREE_IMAGE`, `TREE_ROWS`. `NAMES` left at its default. No container was
running.

```sh
tools/board.sh x2 status        # install: absent
tools/board.sh x2 install       # env saved first (47 lines), UNDO printed
TREE_ROWS=15-21 tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261223-1838-deqp-gles2-1dd0e707-b
TREE_ROWS=22    tools/board.sh x2 tree ...   # the same directory (the tree resumes)
TREE_ROWS=23-26 tools/board.sh x2 tree ...
TREE_ROWS=27    tools/board.sh x2 tree ...
TREE_ROWS=28    tools/board.sh x2 tree ...
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
tools/board.sh x2 tally records/x2/20261223-1838-deqp-gles2-1dd0e707-b
```

The tree was run in five parts into one run directory so that the console of
each entry with non-Pass cases could be read from the lease's buffer right
after it ended. Each part ran only the rows named; no row ran twice.

After `uninstall`, `fw_printenv` equals the runner's backup taken before
`install` in every variable line; only libubootenv's `Environment OK, copy N`
header differs. Nothing staged was left on the board (`/var/tmp/yakogl` and
`/var/log/yakogl-authorized_keys.persisted` gone). LPGPR0 read `dead0002`
after the session.

`X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` built with the Zephyr SDK's
`aarch64-zephyr-elf-gcc -O2 -static -nostdlib -nostartfiles -ffreestanding
-fno-stack-protector` and a linker script placing the text at 0x400000, as for
the `-a` slice.

An earlier, interrupted attempt of this item had left the hook installed with
no record kept (its task machine was lost). The runner's own `uninstall`
removed it on 2026-12-23 at 17:00 UTC, before this session; nothing from that
attempt is in this slice.

## Verdict lines

Verbatim as `tools/board.sh` printed them during the tree (`tally`, run with
`BOARD_BOOT=uboot-mmc`, recomputes the same lines):

```
board.sh x2 e15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0860,00000050,00000000 back_after=61s uptime=22s
board.sh x2 e16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0840,000000c0,00000000 back_after=57s uptime=21s
board.sh x2 e17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000005a,00000000 back_after=78s uptime=18s
board.sh x2 e18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0834,0000003a,00000000 back_after=45s uptime=18s
board.sh x2 e19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000424,00000000 back_after=84s uptime=19s
board.sh x2 e20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000035f,00000000 back_after=137s uptime=17s
board.sh x2 e21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b084e,000002c7,00000000 back_after=77s uptime=19s
board.sh x2 e22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08ac,000000ed,00000009 back_after=47s uptime=18s
board.sh x2 e23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d8,0000018c,00000000 back_after=57s uptime=25s
board.sh x2 e24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a6,000004f3,00000000 back_after=87s uptime=19s
board.sh x2 e25 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000025a,00000000 back_after=70s uptime=21s
board.sh x2 e26 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0836,0000023b,00000000 back_after=115s uptime=18s
board.sh x2 e27 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c6,000000fe,00050000 back_after=63s uptime=20s
board.sh x2 e27-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,4b3a5417,db733a1d back_after=61s uptime=19s
board.sh x2 e27-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,ffff9f30,ffffffff back_after=61s uptime=19s
board.sh x2 e28 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c8,000000eb,00000019 back_after=221s uptime=17s
```

Every entry ended `verdict=done boot=uboot-mmc row boot_verdict=cycled`.
`e27-p0` and `e27-p1` are the name pages of entry 28 (selector 0x8000 | page <<
8 | 27), run by the tree because that entry had "other" cases.

## Result

The counts come from the LPGPR records (`results.tsv`, `tools/board.sh x2
tally`).

| Entries 16-29 | Count |
| --- | --- |
| Begun | 6655 |
| Pass | 6616 |
| **Fail** | **0** |
| NotSupported | 34 |
| QualityWarning | 5 |
| No result | 0 |

- Entry 23 (`negative_api.*`): 9 NotSupported, the
  `negative_api.texture.compressedtexsubimage2d_*` cases.
- Entry 28 (`draw.*`, `attribute_location.*`, `rasterization.*`, `buffer.*`):
  5 QualityWarning, `rasterization.interpolation.basic.lines`, `.line_strip`,
  `.line_strip_wide`, `rasterization.interpolation.projected.lines`,
  `.lines_wide`.
- Entry 29 (`default_vertex_attrib.*` .. `multisampled_render_to_texture.*`): 25
  NotSupported, the `clip_control.*` (8), `multisample.*` (16) and
  `multisampled_render_to_texture.readpixels` cases.

Every one of the 34 NotSupported names is in `tools/cts/es2-accepted.txt`
(checked against the consoles). Every other case of entries 16-29 passed. The
per-row counts and the non-Pass names are the same as in
`2026-12-14-x2-gles2-02d37ba7-b`.

`tools/board.sh x2 tally` ends `stage1: FAIL` for this record, for reasons that
are not failures of entries 16-29:

- It reads the whole 29-entry tree, and entries 1-15 are not in this half.
- Without the consoles in the run directories it cannot check the
  NotSupported names, and it counts the 5 "other" as crashes.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not set
and the runner captured no console (`resets=unread` in every verdict line: the
X2's records carry no reset field). The consoles of the three entries with
non-Pass cases were read out of the lease's buffer (1 MiB) with the lease's
`serial_read` right after each ended. They run from the hook line
`yakogl-netboot: once=eNN-...` to `I: sample done (0): resetting the SoC`.
Changes made to them:

- CR and NUL removed;
- the `yk-record:` progress lines (two per case) left out;
- the byte the reset garbled after the last line dropped;
- then `tools/cts/console-redact.py`, which rewrote the dEQP version token.

Nothing else was changed.

- `e22.console.txt` (entry 23): `Failed: 0/246`, `Not supported: 9/246`,
  `deqp: summary: 246 cases begun, 246 with a result, 0 without`.
- `e27.console.txt` (entry 28): `Failed: 0/259`, `Warnings: 5/259`,
  `deqp: summary: 259 cases begun, 259 with a result, 0 without`.
- `e28.console.txt` (entry 29): `Failed: 0/260`, `Not supported: 25/260`,
  `deqp: summary: 260 cases begun, 260 with a result, 0 without`.

The consoles of the other entries are not in this slice; their records are
all-Pass counts.

## Resets and span

- GPU recoveries: none on the three consoles kept; the other entries are
  unread.
- Board reboots: each entry is two boots by design (`reboot` into the
  one-shot, then the image's own SoC reset back into Linux). The board came
  back within the runner's bound every time (`back_after` 45-221 s). There was
  no other reboot.

## Files

- `slice.txt`.
- `cases.tsv`: `listed=notpass`, so it lists the 34 NotSupported and the 5
  QualityWarning; every case of entries 16-29 it does not name passed. Written
  by `python3 -I tools/cts/slices.py cases`.
- `results.tsv`: the runner's count table. Rows 0-14 are `-` (not run here).
- `e22.console.txt`, `e27.console.txt`, `e28.console.txt`: the consoles
  described above.
- The runner's own record (`meta.txt`, `INDEX.txt`, `snvs.txt`,
  `env-before.txt` per run, and the install backup) stays out of the tree.
  What it says is quoted above.
