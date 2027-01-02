<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-56fcd3f4, rows 61-96 (entries 60-95)

commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-02, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-02-x2-gles3-56fcd3f4-rows61-96`, rows 61-96 of `tools/cts/imx8mp-gles3-tree.txt` (entries 60-95, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270102-0757-es3-56fcd3f4-rows61-96-36f4a309`.

## What ran

Run 2027-01-02, 07:57-08:32 UTC (the host's clock): rows 61-96 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=60-95`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-56fcd3f4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17266344 36f4a309d1e3fa8e68d0718d0d2159742a936ee3c018319e5da4635c54e6a1e5 x2/es3-56fcd3f4/zephyr/zephyr.bin
53949672 05089a722683d587cd3cb6de1b03bf9ad156dac4e9744724c1949792028d7185 x2/es3-56fcd3f4/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-56fcd3f4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203736 KB       256 MB     77.72%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The image was built on the task machine from a clean detached worktree of the commit above: stage 1 from the
dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-56fcd3f4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0; the default image, no `MSAA_FBO` override, so it has 4x framebuffer objects). The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main at `9cab35f24`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 60 to 95 in order; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-56fcd3f4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  BOARD_BUILD_ID=<git describe, once> X2_CONSOLE_LOG=<capture> \
  timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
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
| e60 | 07:57:59 | 07:58:47 | 48 s |
| e61 | 07:58:47 | 07:59:36 | 49 s |
| e62 | 07:59:36 | 08:00:32 | 56 s |
| e63 | 08:00:32 | 08:01:19 | 47 s |
| e64 | 08:01:19 | 08:02:08 | 49 s |
| e65 | 08:02:08 | 08:02:58 | 50 s |
| e66 | 08:02:58 | 08:03:49 | 51 s |
| e67 | 08:03:49 | 08:04:54 | 65 s |
| e68 | 08:04:54 | 08:05:45 | 51 s |
| e69 | 08:05:45 | 08:06:29 | 44 s |
| e70 | 08:06:29 | 08:07:16 | 47 s |
| e71 | 08:07:16 | 08:08:03 | 47 s |
| e72 | 08:08:03 | 08:08:54 | 51 s |
| e73 | 08:08:54 | 08:09:41 | 47 s |
| e74 | 08:09:41 | 08:10:36 | 55 s |
| e75 | 08:10:36 | 08:11:31 | 55 s |
| e76 | 08:11:31 | 08:12:24 | 53 s |
| e77 | 08:12:24 | 08:13:14 | 50 s |
| e78 | 08:13:14 | 08:14:11 | 57 s |
| e79 | 08:14:11 | 08:15:06 | 55 s |
| e80 | 08:15:06 | 08:16:01 | 55 s |
| e81 | 08:16:01 | 08:16:57 | 56 s |
| e82 | 08:16:57 | 08:17:50 | 53 s |
| e83 | 08:17:50 | 08:18:54 | 64 s |
| e84 | 08:18:54 | 08:19:54 | 60 s |
| e85 | 08:19:54 | 08:21:00 | 66 s |
| e86 | 08:21:00 | 08:22:03 | 63 s |
| e87 | 08:22:03 | 08:23:17 | 74 s |
| e88 | 08:23:17 | 08:24:21 | 64 s |
| e89 | 08:24:21 | 08:25:29 | 68 s |
| e90 | 08:25:29 | 08:26:37 | 68 s |
| e91 | 08:26:37 | 08:27:50 | 73 s |
| e92 | 08:27:50 | 08:28:54 | 64 s |
| e93 | 08:28:54 | 08:30:02 | 68 s |
| e94 | 08:30:02 | 08:31:03 | 61 s |
| e95 | 08:31:03 | 08:32:04 | 61 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0914,55555555,00000055 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b091e,55555555,05555ff5 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002e,001a0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000032,00160000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e60 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 33s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 33s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 35s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 35s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e67 | 0 | done | 0 | 47s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e68 | 0 | done | 0 | 34s | - | 0 | 20 | 20 | 0 | 0 | 0 | 0 |
| e69 | 0 | done | 0 | 30s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e70 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e71 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e72 | 0 | done | 0 | 36s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | 0 | 32s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e74 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e75 | 0 | done | 0 | 35s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e76 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e77 | 0 | done | 0 | 31s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e78 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e79 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e80 | 0 | done | 0 | 34s | - | 0 | 30 | 26 | 0 | 4 | 0 | 0 |
| e81 | 0 | done | 0 | 35s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | 0 | 34s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | 0 | 42s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 36s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e85 | 0 | done | 0 | 36s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e86 | 0 | done | 0 | 38s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e87 | 0 | done | 0 | 41s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e88 | 0 | done | 0 | 36s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e89 | 0 | done | 0 | 41s | - | 0 | 72 | 46 | 0 | 0 | 26 | - |
| e90 | 0 | done | 0 | 39s | - | 0 | 72 | 50 | 0 | 0 | 22 | - |
| e91 | 0 | done | 0 | 45s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | 0 | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 41s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | 0 | 40s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 40s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |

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

Captured. One TCP client held the bridge's one connection from before the first jump to after Linux's login prompt that
followed the last entry, appending every byte to one file; it connected once and was never cut off, and it sent nothing.
`board.sh` read that file as `X2_CONSOLE_LOG`, so its lines had `resets=0` while it ran; `board.sh x2 tally`'s lines,
recomputed after the split, are the same. `tools/cts/x2-console-split.py` cut the file at its jump lines
(`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are not
copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case fails and none is without a result. Against `2027-01-01-x2-gles3-b3b7ccda-rows61-96`, case by case, the only
statuses that differ are the cases that failed there ("Image comparison failed"), which pass here:

- e68, `texture.format.compressed.eac_r11_*`, `eac_rg11_*`, `eac_signed_r11_*` and `eac_signed_rg11_*`, each
  `2d_npot`, `2d_pot`, `cube_npot` and `cube_pot`
- e69, `texture.format.compressed.etc2_rgb8_punchthrough_alpha1_*` and `etc2_srgb8_punchthrough_alpha1_*`, the same
  four of each

These are the formats the GL core decodes at upload. The measured commit contains `adeb9ac5b`, which writes the decoded
blocks as tiles into storage whose tiled layout the back end owns; `b3b7ccda` does not.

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
