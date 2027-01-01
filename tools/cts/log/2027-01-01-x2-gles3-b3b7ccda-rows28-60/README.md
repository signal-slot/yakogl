<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-b3b7ccda, rows 28-60 (entries 27-59)

commit b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-01-x2-gles3-b3b7ccda-rows28-60`, rows 28-60 of `tools/cts/imx8mp-gles3-tree.txt` (entries 27-59, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270101-2026-es3-b3b7ccda-rows28-60-bba205c3`.

## What ran

Run 2027-01-01, 20:26-21:21 UTC (the host's clock): rows 28-60 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=27-59`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-b3b7ccda` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17250264 bba205c3431286e37d35c189782332abf38b925dd0a552e642ac00023ce7121d x2/es3-b3b7ccda/zephyr/zephyr.bin
53516216 dfa611e7df87df5f1ec7aaee7ca752038d5fe610bd8ad24da3b992664b02a9ce x2/es3-b3b7ccda/zephyr/zephyr.elf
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
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main at `c87134f38`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 27 to 59 in order; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-b3b7ccda/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 28-60 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e27 | 20:26:12 | 20:33:47 | 455 s |
| e28 | 20:33:47 | 20:35:05 | 78 s |
| e29 | 20:35:05 | 20:36:38 | 93 s |
| e30 | 20:36:38 | 20:38:08 | 90 s |
| e31 | 20:38:08 | 20:39:31 | 83 s |
| e32 | 20:39:31 | 20:41:06 | 95 s |
| e33 | 20:41:06 | 20:42:35 | 89 s |
| e34 | 20:42:35 | 20:44:13 | 98 s |
| e35 | 20:44:13 | 20:45:55 | 102 s |
| e36 | 20:45:55 | 20:47:37 | 102 s |
| e37 | 20:47:37 | 20:49:24 | 107 s |
| e38 | 20:49:24 | 20:51:10 | 106 s |
| e39 | 20:51:10 | 20:52:56 | 106 s |
| e40 | 20:52:56 | 20:54:21 | 85 s |
| e41 | 20:54:21 | 20:56:06 | 105 s |
| e42 | 20:56:06 | 20:57:20 | 74 s |
| e43 | 20:57:20 | 20:59:04 | 104 s |
| e44 | 20:59:04 | 21:00:24 | 80 s |
| e45 | 21:00:24 | 21:01:55 | 91 s |
| e46 | 21:01:55 | 21:03:16 | 81 s |
| e47 | 21:03:16 | 21:04:37 | 81 s |
| e48 | 21:04:37 | 21:06:04 | 87 s |
| e49 | 21:06:04 | 21:07:20 | 76 s |
| e50 | 21:07:20 | 21:08:40 | 80 s |
| e51 | 21:08:40 | 21:10:35 | 115 s |
| e52 | 21:10:35 | 21:12:00 | 85 s |
| e53 | 21:12:00 | 21:13:11 | 71 s |
| e54 | 21:13:11 | 21:14:23 | 72 s |
| e55 | 21:14:23 | 21:15:37 | 74 s |
| e56 | 21:15:37 | 21:17:01 | 84 s |
| e57 | 21:17:01 | 21:18:42 | 101 s |
| e58 | 21:18:42 | 21:19:57 | 75 s |
| e59 | 21:19:57 | 21:21:15 | 78 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0882,00000561,00000000 back_after=364s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000033a,00000000 back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000004c8,00000000 back_after=83s (kexec-dev: a development run, never a row)
board.sh x2 e30 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000002f4,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e31 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000324,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e32 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081c,0000042e,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e33 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b085c,0000034e,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000003de,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000033c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f8,0000039c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084c,000003c6,00000000 back_after=88s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,000003e0,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,000003a4,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000276,00000000 back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000003b0,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000160,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0804,00000322,00000000 back_after=77s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b6,0000027b,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000001f4,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0864,00000252,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0800,00000220,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000288,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,0000035c,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000002b8,00000009 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000086,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,00000000,0000008c back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,00000000,0000007e back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0894,000000de,0000000c back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e27 | 0 | done | 0 | 364s | - | 0 | 1377 | 1377 | 0 | 0 | 0 | - |
| e28 | 0 | done | 0 | 62s | - | 0 | 826 | 826 | 0 | 0 | 0 | - |
| e29 | 0 | done | 0 | 83s | - | 0 | 1224 | 1224 | 0 | 0 | 0 | - |
| e30 | 0 | done | 0 | 75s | - | 0 | 756 | 756 | 0 | 0 | 0 | - |
| e31 | 0 | done | 0 | 67s | - | 0 | 804 | 804 | 0 | 0 | 0 | - |
| e32 | 0 | done | 0 | 80s | - | 0 | 1070 | 1070 | 0 | 0 | 0 | - |
| e33 | 0 | done | 0 | 76s | - | 0 | 846 | 846 | 0 | 0 | 0 | - |
| e34 | 0 | done | 0 | 81s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |
| e35 | 0 | done | 0 | 85s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | 0 | 85s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |
| e37 | 0 | done | 0 | 88s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | 0 | 85s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | 0 | 86s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | 0 | 62s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | 0 | 81s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | 0 | 48s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | 0 | 77s | - | 0 | 802 | 802 | 0 | 0 | 0 | - |
| e44 | 0 | done | 0 | 55s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e45 | 0 | done | 0 | 66s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e46 | 0 | done | 0 | 56s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e47 | 0 | done | 0 | 56s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e48 | 0 | done | 0 | 56s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | 0 | 52s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | 0 | 55s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |
| e51 | 0 | done | 0 | 90s | - | 0 | 860 | 860 | 0 | 0 | 0 | - |
| e52 | 0 | done | 0 | 54s | - | 0 | 705 | 696 | 0 | 9 | 0 | - |
| e53 | 0 | done | 0 | 38s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | 0 | 33s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | 0 | 38s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | 0 | 46s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |
| e57 | 0 | done | 0 | 61s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | 0 | 40s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e27: none named
- e28: none named
- e29: none named
- e30: none named
- e31: none named
- e32: none named
- e33: none named
- e34: none named
- e35: none named
- e36: none named
- e37: none named
- e38: none named
- e39: none named
- e40: none named
- e41: none named
- e42: none named
- e43: none named
- e44: none named
- e45: none named
- e46: none named
- e47: none named
- e48: none named
- e49: none named
- e50: none named
- e51: none named
- e52: none named
- e53: none named
- e54: none named
- e55: none named
- e56: none named
- e57: none named
- e58: none named
- e59: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0` and otherwise the same. The tool was only read: 47 `serial_read` replies
from offset 0, before the first jump, to 8334716, after Linux's login prompt that followed the last entry, each
starting at the previous reply's `next_offset`, none truncated, joined by `tools/console_unescape.py` with no gap.
One byte the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes longer per
entry than the tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its jump lines
(`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are not
copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case failed. The cases that are not Pass are NotSupported, each by an absent extension:

- e52, `state_query.indexed.blend_*` and `color_mask_*`: "Extension GL_EXT_draw_buffers_indexed not supported."
  (family gc-draw-buffers-indexed-ext-absent)
- e54 and e55, all of their cases, `texture.compressed.astc.*`: "ASTC not supported" (family gc-astc-ext-absent)
- e56 and e57, `texture.filtering.2d.formats.srgb_r8_*` and `texture.filtering.2d_array.formats.srgb_r8_*`:
  "GL_EXT_texture_sRGB_R8 is not supported."; `srgb_rg8_*` of both: "GL_EXT_texture_sRGB_RG8 is not supported."
  (family gc-srgb-r8-rg8-ext-absent)

The filters also select cases that `tools/cts/gles3-mustpass.txt` does not name, all Pass; `cases.tsv` lists them
with the others.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
