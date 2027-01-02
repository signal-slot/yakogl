<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-56fcd3f4, rows 28-60 (entries 27-59)

commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-02, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-02-x2-gles3-56fcd3f4-rows28-60`, rows 28-60 of `tools/cts/imx8mp-gles3-tree.txt` (entries 27-59, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270102-1101-es3-56fcd3f4-rows28-60-36f4a309`.

## What ran

Run 2027-01-02, 11:01-11:52 UTC (the host's clock): rows 28-60 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=27-59`), one boot per entry.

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
(rc=0; the default image, no `MSAA_FBO` override, so it has 4x framebuffer objects). Its `zephyr.bin` has the same
sha256 as the image of the rows 97-133 slice of this commit. The loader and the record tool (`X2_TOOLS`, outside the
tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main at `f8d9e26a6`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 27 to 59 in order; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
python3 -I tools/am62p_netboot_uart.py capture <the console bridge> <capture> <stamped copy>      # before the first jump, to the end
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-56fcd3f4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  BOARD_BUILD_ID=<git describe, once> X2_CONSOLE_LOG=<capture> \
  timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/x2-console-split.py <capture> <links to $REC's run directories, named in entry order>
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 28-60 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console. After
every entry the wrapper put the board's persisted `authorized_keys` back and checked its sha256.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e27 | 11:01:53 | 11:09:07 | 434 s |
| e28 | 11:09:07 | 11:10:27 | 80 s |
| e29 | 11:10:27 | 11:12:02 | 95 s |
| e30 | 11:12:02 | 11:13:30 | 88 s |
| e31 | 11:13:30 | 11:14:49 | 79 s |
| e32 | 11:14:49 | 11:16:17 | 88 s |
| e33 | 11:16:17 | 11:17:44 | 87 s |
| e34 | 11:17:44 | 11:19:14 | 90 s |
| e35 | 11:19:14 | 11:20:54 | 100 s |
| e36 | 11:20:54 | 11:22:28 | 94 s |
| e37 | 11:22:28 | 11:24:14 | 106 s |
| e38 | 11:24:14 | 11:25:56 | 102 s |
| e39 | 11:25:56 | 11:27:36 | 100 s |
| e40 | 11:27:36 | 11:29:00 | 84 s |
| e41 | 11:29:00 | 11:30:40 | 100 s |
| e42 | 11:30:40 | 11:31:51 | 71 s |
| e43 | 11:31:51 | 11:33:27 | 96 s |
| e44 | 11:33:27 | 11:34:39 | 72 s |
| e45 | 11:34:39 | 11:36:01 | 82 s |
| e46 | 11:36:01 | 11:37:09 | 68 s |
| e47 | 11:37:09 | 11:38:26 | 77 s |
| e48 | 11:38:26 | 11:39:43 | 77 s |
| e49 | 11:39:43 | 11:40:56 | 73 s |
| e50 | 11:40:56 | 11:42:11 | 75 s |
| e51 | 11:42:11 | 11:43:58 | 107 s |
| e52 | 11:43:58 | 11:45:07 | 69 s |
| e53 | 11:45:07 | 11:46:02 | 55 s |
| e54 | 11:46:02 | 11:46:55 | 53 s |
| e55 | 11:46:55 | 11:47:53 | 58 s |
| e56 | 11:47:53 | 11:48:57 | 64 s |
| e57 | 11:48:57 | 11:50:22 | 85 s |
| e58 | 11:50:22 | 11:51:24 | 62 s |
| e59 | 11:51:24 | 11:52:32 | 68 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0882,00000561,00000000 back_after=361s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000033a,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000004c8,00000000 back_after=82s (kexec-dev: a development run, never a row)
board.sh x2 e30 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000002f4,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e31 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000324,00000000 back_after=68s (kexec-dev: a development run, never a row)
board.sh x2 e32 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081c,0000042e,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e33 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b085c,0000034e,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000003de,00000000 back_after=77s (kexec-dev: a development run, never a row)
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000033c,00000000 back_after=83s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f8,0000039c,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084c,000003c6,00000000 back_after=88s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,000003e0,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,000003a4,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000276,00000000 back_after=68s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000003b0,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000160,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0804,00000322,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b6,0000027b,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000001f4,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0864,00000252,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0800,00000220,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000288,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,0000035c,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000002b8,00000009 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000086,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,00000000,0000008c back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0894,000000de,0000000c back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e27 | 0 | done | 0 | 361s | - | 0 | 1377 | 1377 | 0 | 0 | 0 | - |
| e28 | 0 | done | 0 | 66s | - | 0 | 826 | 826 | 0 | 0 | 0 | - |
| e29 | 0 | done | 0 | 82s | - | 0 | 1224 | 1224 | 0 | 0 | 0 | - |
| e30 | 0 | done | 0 | 70s | - | 0 | 756 | 756 | 0 | 0 | 0 | - |
| e31 | 0 | done | 0 | 68s | - | 0 | 804 | 804 | 0 | 0 | 0 | - |
| e32 | 0 | done | 0 | 75s | - | 0 | 1070 | 1070 | 0 | 0 | 0 | - |
| e33 | 0 | done | 0 | 75s | - | 0 | 846 | 846 | 0 | 0 | 0 | - |
| e34 | 0 | done | 0 | 77s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |
| e35 | 0 | done | 0 | 83s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | 0 | 79s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |
| e37 | 0 | done | 0 | 88s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | 0 | 86s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | 0 | 86s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | 0 | 68s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | 0 | 81s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | 0 | 51s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | 0 | 76s | - | 0 | 802 | 802 | 0 | 0 | 0 | - |
| e44 | 0 | done | 0 | 56s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e45 | 0 | done | 0 | 65s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e46 | 0 | done | 0 | 50s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e47 | 0 | done | 0 | 60s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e48 | 0 | done | 0 | 60s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | 0 | 56s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | 0 | 55s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |
| e51 | 0 | done | 0 | 90s | - | 0 | 860 | 860 | 0 | 0 | 0 | - |
| e52 | 0 | done | 0 | 52s | - | 0 | 705 | 696 | 0 | 9 | 0 | - |
| e53 | 0 | done | 0 | 38s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | 0 | 33s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | 0 | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | 0 | 40s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |
| e57 | 0 | done | 0 | 60s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | 0 | 31s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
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

Captured. The console bridge's one connection was held by `tools/am62p_netboot_uart.py capture`, which only reads, from
before the first jump until after Linux's login prompt that followed the last entry: one file of 8334575 bytes from one
connection that stayed open, so there is no gap. `board.sh` read each entry's part of that file as it ran
(`X2_CONSOLE_LOG`) and printed `resets=0`; after the session `tools/cts/x2-console-split.py` cut the file at its 33 jump
lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry), and the verdict
lines above are `board.sh x2 tally`'s, recomputed from those. The consoles are not copied into the slice (they print
addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case failed and none is NoResult. The cases that are not Pass are NotSupported, each by an absent extension:

- e52, `state_query.indexed.blend_*` and `color_mask_*`: "Extension GL_EXT_draw_buffers_indexed not supported."
  (family gc-draw-buffers-indexed-ext-absent)
- e54 and e55, all of their cases, `texture.compressed.astc.*`: "ASTC not supported" (family gc-astc-ext-absent)
- e56 and e57, `texture.filtering.2d.formats.srgb_r8_*` and `texture.filtering.2d_array.formats.srgb_r8_*`:
  "GL_EXT_texture_sRGB_R8 is not supported."; `srgb_rg8_*` of both: "GL_EXT_texture_sRGB_RG8 is not supported."
  (family gc-srgb-r8-rg8-ext-absent)

Against `2027-01-01-x2-gles3-b3b7ccda-rows28-60` (the same entries at b3b7ccda) no case changed: `cases.tsv` has the
same cases with the same status and message, and every record word is the same.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
