<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-x2-glmark2-terrain-bc96cf3b-tiledstore

commit: bc96cf3bd82940242450bfd4db91037107cc8fa8

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL) in place of the Verdin i.MX8MP (same SoC and GPU), which is off the farm.

Plan #583 item x2-glmark2-terrain3, issues #24 and #1204. The commit is on origin/main and is the one of the dEQP texture slice `2026-12-30-x2-gles3-bc96cf3b-tiledstore`; `src/vivante/tiled_copy.rs` is gone from it, so terrain's two vertex-sampled maps are no longer tiled again each frame. `slice.txt` says `variant=tiledstore` to name what the run was for; the build sets no storage option.

## What ran

`west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2`, from a clean checkout of the commit, with `-DZEPHYR_MODULES=` (the commit's `tools/cts/zephyr-modules.sh`), `-DYAKOGL_DIR=` (that checkout), `-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `-DGLMARK2_SRC=` (glmark2 22c527c), `-DCONFIG_GLMARK2_ARGS="-b terrain"`; Zephyr `af17c0c8aa2a`, `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, `CONFIG_YAKOGL_RUST_UNALIGNED` not set (not the default at this commit).
Two images:

- `screens=3`: `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`, the setting of the newest earlier X2 terrain slices (a copied window is shown without waiting for VSYNC);
- `screens=1`: the default at this commit, the setting of the slices before them, among them the pre-change slice `2026-12-24-x2-glmark2-bd35a34d-pretiled`.

`tools/x2-image-preflight.py` printed `PASS` for both, with the watchdog marker `gc_wdog_arm: armed`.

Run (kexec-dev, a development run), in the order below: `SEL=0x1001 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=<loader dir> BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> <records> <name>`, the console captured by board.sh from the leased bridge. The loader and the record tool were compiled from the commit's `driver/tools/kexec-zephyr` with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`. `tools/cts/x2-glmark2-scenes.sh` was not used for the runs: its `--conf` takes no screen-buffer option.

Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out. The picture values are the image's own; the display was not looked at (no display lease).

## Verdict lines (tools/board.sh, verbatim)

### gm-s3-1 (screens=3, run 1)

- record: `20261231-0253-gm-s3-1-b373b71e`
- image sha256: `b373b71ee55279f25db2db3ec76222ae288a19fb62b848d6291637538f4b2d85`

```
board.sh x2 gm-s3-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031dffff,ffff1dad back_after=58s (kexec-dev: a development run, never a row)
```

### gm-s1-1 (screens=1, run 1)

- record: `20261231-0255-gm-s1-1-26f6c5aa`
- image sha256: `26f6c5aaf6ffcdae8ad8d70256a3cec7fea2eb8d4da5f6d58ac8cbf8182909e2`

```
board.sh x2 gm-s1-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,02c4ffff,ffff1af9 back_after=58s (kexec-dev: a development run, never a row)
```

### gm-s1-2 (screens=1, run 2)

- record: `20261231-0257-gm-s1-2-26f6c5aa`
- image sha256: `26f6c5aaf6ffcdae8ad8d70256a3cec7fea2eb8d4da5f6d58ac8cbf8182909e2`

```
board.sh x2 gm-s1-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,02bfffff,ffff1add back_after=60s (kexec-dev: a development run, never a row)
```

### gm-s3-2 (screens=3, run 2)

- record: `20261231-0258-gm-s3-2-b373b71e`
- image sha256: `b373b71ee55279f25db2db3ec76222ae288a19fb62b848d6291637538f4b2d85`

```
board.sh x2 gm-s3-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031dffff,ffff1daf back_after=58s (kexec-dev: a development run, never a row)
```
