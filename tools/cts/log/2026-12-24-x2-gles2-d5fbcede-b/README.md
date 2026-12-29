<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 16-29, booted by U-Boot from the eMMC (uboot-mmc), at d5fbcede

Plan #373 item x2-signoff4-tree-b, issue #23138 (support gate, criterion 2):
the second half (`-b`) of the sign-off tree, entries 16-29 (selectors 15-28)
of `tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24,
U-Boot 2020.04-at30). The X2 stands in for the Verdin iMX8M Plus (same SoC and
GPU), which is off the farm.

**Boot form: `uboot-mmc`.** Every entry is one U-Boot one-shot: Atmark's U-Boot
loads the image from a file on the eMMC and starts it with `go 0x60000000`; the
next boot is Armadillo Base OS again. No kexec-dev run. Entries 1-15 are the
`-a` slice (`2026-12-24-x2-gles2-d5fbcede-a`), from the same commit and the same
image bytes.

One session on 2026-12-24, 14:09 to 14:39 UTC (host clock).

## What ran, against what

- Commit: `d5fbcede` (`d5fbcede788ee8c6c0a5f73d5866da1abe9416c1`), the commit
  of `-a` and of `2026-12-24-x2-gltest-d5fbcede` / `-x2-glmark2-d5fbcede`. The
  image and the runner came from a clean worktree of exactly that commit.
- One table image for all 29 entries, rebuilt on this task machine by
  `tools/cts/board-stage.sh x2 deqp` over a stage 1 built the same day
  (`tools/cts/deps-env.sh --build --board imx8mp DEQP_WORK`).
  - `zephyr.bin` sha256
    `c67870909ddc9a8b1844f32d8dc0d8d255d2c89e6db21e040c21a6dc52d94acf`,
    11229992 bytes: **the same bytes as the `-a` slice's image**.
  - Build stamp `tree=d5fbcede7 table=6c5b8a70`.
- `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` and `zephyr.bin`
  printed `PASS` (highest end 0x6c0fa000, under 0x70000000; the marker
  `gc_wdog_arm: armed` in the .bin).

## The commands

Environment names in effect: `BOARD_HOST`, `BOARD_BOOT` (`uboot-mmc`),
`X2_KEEP_KEY` (1), `X2_TOOLS`, `NETBOOT_BACKUP_DIR`, `TREE_IMAGE`, `TREE_ROWS`.
`BOARD_UART` was left unset (the console bridge was held by the lease).
`X2_TOOLS` held `kexec_zephyr` and `snvs_lpgpr`, built with the Zephyr SDK's
`aarch64-zephyr-elf-gcc` (static, freestanding, text at 0x400000).

```sh
tools/board.sh x2 status        # install: absent
tools/board.sh x2 install       # environment saved first, UNDO printed
TREE_ROWS=15-16 tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261224-1410-deqp-gles2-d5fbcede-b
TREE_ROWS=17-21 ...   # the same directory (the tree resumes)
TREE_ROWS=22 ...
TREE_ROWS=23-26 ...
TREE_ROWS=27 ...
TREE_ROWS=28 ...
TREE_ROWS=22 tools/board.sh x2 tree ... records/x2/20261224-e22-console-only   # console only, see below
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
```

After `uninstall`, `fw_printenv` equals the runner's backup taken before
`install` in every variable line (only libubootenv's `Environment OK, copy N`
header differs); `bootcmd` is the original; `/var/tmp/yakogl` and
`/var/log/yakogl-authorized_keys.persisted` are gone. LPGPR0 was not touched.

## Verdict lines

Verbatim as `tools/board.sh` printed them during the tree.

```
board.sh x2 e15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0860,00000050,00000000 back_after=60s uptime=21s
board.sh x2 e16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0840,000000c0,00000000 back_after=51s uptime=15s
board.sh x2 e17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000005a,00000000 back_after=84s uptime=24s
board.sh x2 e18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0834,0000003a,00000000 back_after=44s uptime=18s
board.sh x2 e19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000424,00000000 back_after=83s uptime=19s
board.sh x2 e20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000035f,00000000 back_after=139s uptime=19s
board.sh x2 e21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b084e,000002c7,00000000 back_after=77s uptime=19s
board.sh x2 e22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08ac,000000ed,00000009 back_after=44s uptime=16s
board.sh x2 e23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d8,0000018c,00000000 back_after=52s uptime=20s
board.sh x2 e24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a6,000004f3,00000000 back_after=88s uptime=19s
board.sh x2 e25 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0874,0000025a,00000000 back_after=70s uptime=22s
board.sh x2 e26 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0836,0000023b,00000000 back_after=111s uptime=14s
board.sh x2 e27 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c6,000000fe,00050000 back_after=58s uptime=15s
board.sh x2 e27-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,4b3a5417,db733a1d back_after=58s uptime=15s
board.sh x2 e27-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a05,ffff9f30,ffffffff back_after=62s uptime=20s
board.sh x2 e28 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08c8,000000eb,00000019 back_after=218s uptime=14s
```

Every entry ended `verdict=done boot=uboot-mmc row boot_verdict=cycled`.
`e27-p0` and `e27-p1` are the name pages of entry 28 (selector 0x8000 | page <<
8 | 27), run by the tree because that entry has "other" cases.

## Result

From the LPGPR records (`results.tsv`).

| Entries 16-29 | Count |
| --- | --- |
| Begun | 6655 |
| Pass | 6616 |
| **Fail** | **0** |
| NotSupported | 34 |
| QualityWarning | 5 |
| No result | 0 |

- **No Fail.** No reproducer and no issue is needed.
- Entry 23 (`negative_api.*`): 9 NotSupported, the
  `negative_api.texture.compressedtexsubimage2d_*` cases.
- Entry 28 (`draw.*`, `attribute_location.*`, `rasterization.*`, `buffer.*`):
  5 QualityWarning, `rasterization.interpolation.basic.lines`, `.line_strip`,
  `.line_strip_wide`, `rasterization.interpolation.projected.lines`,
  `.lines_wide`.
- Entry 29 (`default_vertex_attrib.*` .. `multisampled_render_to_texture.*`): 25
  NotSupported, the `clip_control.*` (8), `multisample.*` (16) and
  `multisampled_render_to_texture.readpixels` cases.

The 34 NotSupported names are the ones in `tools/cts/es2-accepted.txt` and the
5 QualityWarnings are the known rasterization ones; the per-row counts and
non-Pass names equal `2026-12-23-x2-gles2-1dd0e707-b`. Every other case of
entries 16-29 passed.

`tools/board.sh x2 tally` ends `stage1: FAIL` for this half-tree record because
it reads the whole 29-entry tree (entries 1-15 are the `-a` slice) and, with no
console in the run directory, counts the 5 "other" as crashes; it is not a
failure of entries 16-29.

## The console

The serial lease held the bridge's one connection, so the runner captured no
console (`resets=unread`). The consoles of the three entries with non-Pass
cases were read from the lease's 1 MiB buffer with `serial_read`:

- `e27.console.txt` (entry 28) and `e28.console.txt` (entry 29) were read right
  after their entries ended, from the session's own run. `e27`: `Failed:
  0/259`, `Warnings: 5/259`; `e28`: `Failed: 0/260`, `Not supported: 25/260`.
- `e22.console.txt` (entry 23): the buffer had already dropped the session's
  own entry-23 console. Entry 23 was therefore run **a second time** after the
  tree, alone, into a separate run directory
  (`20261224-e22-console-only`); this console is from that second run. Its
  record `594b08ac,000000ed,00000009` is identical to the tree's own (`e22`
  above); the slice's `results.tsv` is the tree's. `Failed: 0/246`, `Not
  supported: 9/246`.

Each runs from the hook line `yakogl-netboot: once=eNN-...` to `I: sample done
(0): resetting the SoC`. Changes made: CR and NUL removed; the `yk-record:`
progress lines left out; the byte the reset garbled after the last line
dropped; then `tools/cts/console-redact.py`. The other entries' consoles are not
in this slice; their records are all-Pass counts.

## Resets and span

GPU recoveries: none on the consoles kept. Each entry is two boots by design;
the board came back within the runner's bound every time (`back_after` 44-218
s). No other reboot.

## Files

- `slice.txt`.
- `cases.tsv`: `listed=notpass`, the 34 NotSupported and 5 QualityWarning
  names; every case of entries 16-29 it does not name passed. Written by
  `python3 -I tools/cts/slices.py cases`.
- `results.tsv` (+ `.license`): the runner's count table; rows 0-14 are `-`
  (not run here).
- `e22.console.txt`, `e27.console.txt`, `e28.console.txt`.
- The runner's own record stays out of the tree.
