<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-x2-gltest-92f85fc8-fence

commit: 92f85fc8dbd2e647e5d0ab58588f523b139814ef

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #265 item x2fence2, issue #24.

The commit is on origin/main and contains 079ac2338 (vivante osal: a free after a failed submit waits for the open frame's kick), the change this session follows. With no failed submit, frees are stamped as before. Neither case list forces a failed submit, so this slice shows that the normal path is unchanged. It does not exercise the new path.

Build: a clean worktree of exactly that commit, nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` with rust-src (`RUSTUP_TOOLCHAIN=nightly`), Zephyr af17c0c8aa2a, Zephyr SDK 1.0.1, board `armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. The configure prints `YakoGL: Rust target features '-strict-align'`. Both images carry the watchdog marker `gc_wdog_arm: armed` and pass `tools/x2-image-preflight.py`.

Runs (kexec-dev, development runs): `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=... BOARD_HOST=... tools/board.sh x2 run <image> records/x2 <name>`, with `SEL=256` for gt-sweep only. `kexec_zephyr` and `snvs_lpgpr` were built from the same commit with clang and lld.

The console was captured from the leased serial bridge by the farm's serial tool, not by board.sh: that tool held the bridge's one client, so `BOARD_UART` was unset. The lines carry no host time stamps. Carriage returns and the byte the reset garbled are removed. Each console runs from the lines just before the crash jump to U-Boot's `reset cause:` line; the Linux boots before and after are left out.

Neither console has a `recovering the GPU` line. Case 16 (msaa) ran its 1x half only: no 4x EGL config is offered.

## gt-default: the sample's own default list, 49 cases

- record: `20270101-0445-gt-default-92f85fc8-f41a38bd`
- image sha256: `f41a38bd8180825830a127cfc0eea98432444774f08ca3bb68d47fb6865c87c7`

```
board.sh x2 gt-default-92f85fc8 rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=39s (kexec-dev: a development run, never a row)
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
osal(gc): pending frees: high-water 0/128, waits 0 (opt-in 0), refused 0 (0 unsubmitted, 0 no wait, 0 KiB kept), held peak 0 KiB
```

`bad_record` (rc 4) is the runner's reading of the CASE record's status field, not a failed case. The record is the same as in `2026-12-24-x2-gltest-d5fbcede`.

## gt-sweep: cases 0-47

- record: `20270101-0447-gt-sweep-92f85fc8-d55d47e5`
- image sha256: `d55d47e5f650dc625b6e65f77ef41bd993a6fa694bd018e8ac4b989617087340`

```
board.sh x2 gt-sweep-92f85fc8 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=38s (kexec-dev: a development run, never a row)
gl_test: all: 0 of 43 cases failed (43 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 4 skipped, first skip case 16); precompiled hits 0, compiler runs 197
osal(gc): pending frees: high-water 0/128, waits 0 (opt-in 0), refused 0 (0 unsubmitted, 0 no wait, 0 KiB kept), held peak 0 KiB
```
