<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 62-66 (entries 61-65), Armadillo-X2

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP, with `tools/board.sh x2`
(crash-route kexec; `board.sh` labels it `DEV`, rows here by the owner's decision of 2026-11-27). The slice is
rows 62-66 of `tools/cts/imx8mp-gles3-tree.txt` (`TREE_ROWS=61-65`, entries counted from 0; texture.filtering.3d).
Run 2026-12-10, 00:04-00:10 UTC (the host's clock), about 6 min of board time (cap 150 min).
Procedure: `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2"; `X2_PING=ssh
X2_KEEP_KEY=1`, `BOARD_UART` unset, two passes (rows with `NAMES=0`, then the name pass).

Image: rebuilt in this session from a clean worktree of `05769bf2` (the shared deps had no stage 1): gles3 stage 1
from VK-GL-CTS `93bca01`, then `IMX8MP_BOARD=x2 imx8mp-deqp-build.sh --gles3 es3-05769bf2 'dEQP-GLES3.info.*'
--table tools/cts/imx8mp-gles3-tree.txt`. `zephyr.bin` is 16,593,552 bytes, sha256 `851891a6...` (the same size as
the earlier `05769bf2` X2 slices; the digest differs from theirs), with `gc_wdog_arm: armed`; the dry run said
`footprint 239476736`. The runner and the loaders (`kexec_zephyr` linked with `aarch64-zephyr-elf-ld`,
`snvs_lpgpr`) are from main `d56ac5834`. Preflight: `preflight: all ok` (HAL_NXP_DIR pointed at the workspace's
hal_nxp module; the run does not read it). `DEQP_CASELIST` was not set.

## Verdict lines

```
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,fffff555,0000000f back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
```

All five rows are `verdict=done`, `boot_verdict=complete`, `resets=absent` (0 resets). The name pass ran no
page and rebooted nothing: no row had a fail to name. No entry stopped at the watchdog.

## Per entry

Wall time is from the `=== eNN` line to its `rc=` line; `back_after` is the jump to ssh.

| entry | row | wall | back_after | begun | pass | fail | n.s. |
|---|---|---|---|---|---|---|---|
| e61 | 62 | 134 s | 37 s | 18 | 18 | 0 | 0 |
| e62 | 63 | 48 s | 39 s | 18 | 18 | 0 | 0 |
| e63 | 64 | 47 s | 40 s | 18 | 18 | 0 | 0 |
| e64 | 65 | 37 s | 29 s | 18 | 6 | 0 | 12 |
| e65 | 66 | 43 s | 35 s | 18 | 18 | 0 | 0 |

e61's wall time includes the first staging of the image. Every entry is far inside the 600 s WDOG1 window; none
needs re-splitting. e64 (`texture.filtering.3d.formats.srgb8_*` and the like) counts 12 NotSupported cases; they
are counted, not named.

## Console

`BOARD_UART` was unset and the console resource (`x2-console`, read through the console MCP) held 0 bytes for the
whole session (`serial_status`: `bytes_buffered` 0, `current_offset` 0). So **no GPU recovery line and no watchdog
line was observed, because no console line was observed at all**; the records have `resets=absent` and the board
returned after every jump. Every run ended with the image's own reset; WDOG1 expiring on a hung image was not seen.

## Not-pass names

None: no case failed. `cases.tsv` is empty (`listed=notpass`).
