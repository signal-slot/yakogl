<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-b3b7ccda, rows 61-96 (entries 60-95)

commit b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-01-x2-gles3-b3b7ccda-rows61-96`, rows 61-96 of `tools/cts/imx8mp-gles3-tree.txt` (entries 60-95, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270101-2240-es3-b3b7ccda-rows61-96-ab768d2c`.

## What ran

Run 2027-01-01, 22:40-23:15 UTC (the host's clock): rows 61-96 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=60-95`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-b3b7ccda` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17250264 ab768d2cc38d0197c2743bc0aeed0777fd6bf6e3b8abf004fc55d296fb6acd4d x2/es3-b3b7ccda/zephyr/zephyr.bin
53516216 c2b27f2b7c883a3228e17b2e57316b3ae0325f69c823ede3c085b8326c4e2e65 x2/es3-b3b7ccda/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-b3b7ccda.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203720 KB       256 MB     77.71%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit b3b7ccda65fc24f775256184b8f3fe09472e3d90 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The image was built on the task machine from a clean detached worktree of the commit above: stage 1 from the
dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-b3b7ccda 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0; the default image, no `MSAA_FBO` override, so it has 4x framebuffer objects). The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main at `ba2f12a44`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 60 to 95 in order; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-b3b7ccda/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  BOARD_BUILD_ID=<git describe, once> X2_CONSOLE_LOG=<empty file> \
  timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 61-96 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e60 | 22:40:07 | 22:42:27 | 140 s |
| e61 | 22:42:27 | 22:43:20 | 53 s |
| e62 | 22:43:20 | 22:44:12 | 52 s |
| e63 | 22:44:12 | 22:45:01 | 49 s |
| e64 | 22:45:01 | 22:45:46 | 45 s |
| e65 | 22:45:46 | 22:46:35 | 49 s |
| e66 | 22:46:35 | 22:47:24 | 49 s |
| e67 | 22:47:24 | 22:48:24 | 60 s |
| e68 | 22:48:24 | 22:49:13 | 49 s |
| e69 | 22:49:13 | 22:50:07 | 54 s |
| e70 | 22:50:07 | 22:50:58 | 51 s |
| e71 | 22:50:58 | 22:51:54 | 56 s |
| e72 | 22:51:54 | 22:52:47 | 53 s |
| e73 | 22:52:47 | 22:53:36 | 49 s |
| e74 | 22:53:36 | 22:54:28 | 52 s |
| e75 | 22:54:28 | 22:55:22 | 54 s |
| e76 | 22:55:22 | 22:56:17 | 55 s |
| e77 | 22:56:17 | 22:57:07 | 50 s |
| e78 | 22:57:07 | 22:57:58 | 51 s |
| e79 | 22:57:58 | 22:58:54 | 56 s |
| e80 | 22:58:54 | 22:59:45 | 51 s |
| e81 | 22:59:45 | 23:00:36 | 51 s |
| e82 | 23:00:36 | 23:01:30 | 54 s |
| e83 | 23:01:30 | 23:02:26 | 56 s |
| e84 | 23:02:26 | 23:03:26 | 60 s |
| e85 | 23:03:26 | 23:04:24 | 58 s |
| e86 | 23:04:24 | 23:05:26 | 62 s |
| e87 | 23:05:26 | 23:06:29 | 63 s |
| e88 | 23:06:29 | 23:07:31 | 62 s |
| e89 | 23:07:31 | 23:08:40 | 69 s |
| e90 | 23:08:40 | 23:09:46 | 66 s |
| e91 | 23:09:46 | 23:10:54 | 68 s |
| e92 | 23:10:54 | 23:11:54 | 60 s |
| e93 | 23:11:54 | 23:13:02 | 68 s |
| e94 | 23:13:02 | 23:14:10 | 68 s |
| e95 | 23:14:10 | 23:15:08 | 58 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0914,aaaaaaaa,00000055 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00080020,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b091e,55555555,05555ff5 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=35s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e60 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 38s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 37s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 35s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 34s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e67 | 0 | done | 0 | 48s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e68 | 0 | done | 0 | 34s | - | 0 | 20 | 4 | 16 | 0 | 0 | 0 |
| e69 | 0 | done | 0 | 36s | - | 0 | 40 | 32 | 8 | 0 | 0 | - |
| e70 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e71 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e72 | 0 | done | 0 | 36s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | 0 | 32s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e74 | 0 | done | 0 | 38s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e75 | 0 | done | 0 | 35s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e76 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e77 | 0 | done | 0 | 30s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e78 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e79 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e80 | 0 | done | 0 | 35s | - | 0 | 30 | 26 | 0 | 4 | 0 | 0 |
| e81 | 0 | done | 0 | 30s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | 0 | 34s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | 0 | 40s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 40s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e85 | 0 | done | 0 | 36s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e86 | 0 | done | 0 | 37s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e87 | 0 | done | 0 | 40s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e88 | 0 | done | 0 | 41s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e89 | 0 | done | 0 | 40s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e90 | 0 | done | 0 | 42s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e91 | 0 | done | 0 | 44s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | 0 | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 41s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | 0 | 42s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 35s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e60: none named
- e61: none named
- e62: none named
- e63: none named
- e64: none named
- e65: none named
- e66: none named
- e67: none named
- e68: none named
- e69: none named
- e70: none named
- e71: none named
- e72: none named
- e73: none named
- e74: none named
- e75: none named
- e76: none named
- e77: none named
- e78: none named
- e79: none named
- e80: none named
- e81: none named
- e82: none named
- e83: none named
- e84: none named
- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named
- e91: none named
- e92: none named
- e93: none named
- e94: none named
- e95: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0` and otherwise the same. The tool was only read: 20 `serial_read` replies
from offset 0, before the first jump, to 1836178, after Linux's login prompt that followed the last entry, each
starting at the previous reply's `next_offset`, none truncated, joined by `tools/console_unescape.py` with no gap.
One byte the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes longer per
entry than the tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its jump lines
(`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are not
copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (N): resetting the SoC`, N being -1 for e68 and
  e69, which have failing cases, and 0 for the others; U-Boot then prints `reset cause: watchdog`, which is how that
  reset reads on this board), and Linux came back.

Failing cases, all with the console's message "Image comparison failed":

- e68, `texture.format.compressed.eac_r11_*`, `eac_rg11_*`, `eac_signed_r11_*` and `eac_signed_rg11_*`, each
  `2d_npot`, `2d_pot`, `cube_npot` and `cube_pot`
- e69, `texture.format.compressed.etc2_rgb8_punchthrough_alpha1_*` and `etc2_srgb8_punchthrough_alpha1_*`, the same
  four of each

These are the six formats the GL core decodes at upload; the natively stored ETC1 and ETC2 formats pass. They passed in
`2026-12-29-x2-gles3-622b54b4-rows68-83`. Likely cause, read from the code: at the measured commit
`texture_write_decoded` (`src/gl/texture.rs`) writes the decoded blocks at linear row addresses, also into storage
whose tiled layout the back end owns, which became the default after 622b54b4 (`020b7c735`). `adeb9ac5b`, after the
measured commit, names this cause and writes them as tiles; it has not been run here.

Cases that are neither Pass nor Fail:

- QualityWarning "Low-quality method used": e84, `texture.mipmap.cube.generate.*` (family gc-mipmap-cube-seamless)
- QualityWarning "Low-quality result": e85-e90, `texture.shadow.*` (families gc-shadow-float-compare-quality and
  gc-shadow-mipmap-quality)
- NotSupported "GL_EXT_texture_sRGB_R8 is not supported." and "GL_EXT_texture_sRGB_RG8 is not supported.": the
  `srgb_r8_*` and `srgb_rg8_*` cases of `texture.filtering.3d.formats` (e64), `texture.filtering.cube.formats` (e67)
  and `texture.format.sized` (e72, e75, e77, e80) (family gc-srgb-r8-rg8-ext-absent)

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
