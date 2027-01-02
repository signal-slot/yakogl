<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-56fcd3f4, rows 97-133 (entries 96-132)

commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-02, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-02-x2-gles3-56fcd3f4-rows97-133`, rows 97-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 96-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270102-0928-es3-56fcd3f4-rows97-133-36f4a309`.

## What ran

Run 2027-01-02, 09:28-10:15 UTC (the host's clock): rows 97-133 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=96-132`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-56fcd3f4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17266344 36f4a309d1e3fa8e68d0718d0d2159742a936ee3c018319e5da4635c54e6a1e5 x2/es3-56fcd3f4/zephyr/zephyr.bin
53949272 cc2e522ed5b3a29a88d66832110ea1bb2663822fb333197eaf80ce0380e9f4e3 x2/es3-56fcd3f4/zephyr/zephyr.elf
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
sha256 as the image of the rows 61-96 slice. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the
commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts
that ran the session are those of main at `3fd07b698`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 96 to 132 in order; the next call started only after the previous one ended with wrapper rc 0 and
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
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 97-133 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console.

The split read `$REC` through links whose names begin with the entry number. `x2-console-split.py` takes the runs in
directory-name order, and e99 and e100 started within the same minute, so their own names sort `e100` first and the tool
refuses the directory itself. It still checked each console segment's selector against its run's.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e96 | 09:28:52 | 09:30:20 | 88 s |
| e97 | 09:30:24 | 09:31:08 | 44 s |
| e98 | 09:31:08 | 09:32:01 | 53 s |
| e99 | 09:32:01 | 09:32:46 | 45 s |
| e100 | 09:32:46 | 09:33:41 | 55 s |
| e101 | 09:33:41 | 09:34:38 | 57 s |
| e102 | 09:34:38 | 09:35:34 | 56 s |
| e103 | 09:35:34 | 09:36:25 | 51 s |
| e104 | 09:36:25 | 09:37:28 | 63 s |
| e105 | 09:37:28 | 09:39:48 | 140 s |
| e106 | 09:39:48 | 09:41:10 | 82 s |
| e107 | 09:41:10 | 09:42:07 | 57 s |
| e108 | 09:42:07 | 09:43:00 | 53 s |
| e109 | 09:43:00 | 09:43:48 | 48 s |
| e110 | 09:43:48 | 09:44:42 | 54 s |
| e111 | 09:44:42 | 09:45:37 | 55 s |
| e112 | 09:45:37 | 09:46:31 | 54 s |
| e113 | 09:46:31 | 09:47:25 | 54 s |
| e114 | 09:47:25 | 09:48:37 | 72 s |
| e115 | 09:48:37 | 09:49:46 | 69 s |
| e116 | 09:49:46 | 09:50:56 | 70 s |
| e117 | 09:50:56 | 09:52:11 | 75 s |
| e118 | 09:52:11 | 09:53:22 | 71 s |
| e119 | 09:53:22 | 09:54:33 | 71 s |
| e120 | 09:54:33 | 09:55:51 | 78 s |
| e121 | 09:55:51 | 09:56:58 | 67 s |
| e122 | 09:56:58 | 09:58:24 | 86 s |
| e123 | 09:58:24 | 09:59:46 | 82 s |
| e124 | 09:59:46 | 10:01:10 | 84 s |
| e125 | 10:01:10 | 10:02:36 | 86 s |
| e126 | 10:02:36 | 10:04:08 | 92 s |
| e127 | 10:04:08 | 10:06:26 | 138 s |
| e128 | 10:06:26 | 10:08:10 | 104 s |
| e129 | 10:08:10 | 10:10:01 | 111 s |
| e130 | 10:10:01 | 10:11:25 | 84 s |
| e131 | 10:11:25 | 10:14:01 | 156 s |
| e132 | 10:14:01 | 10:15:25 | 84 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e6,00000093,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,00000040,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,00000083,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,0000007e,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0826,000000b3,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,0000007f,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b8,0000007c,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0846,000000c3,00000000 back_after=121s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=63s (kexec-dev: a development run, never a row)
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,000000ff,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000003c,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000001b0,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084a,00000145,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0854,0000024a,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0896,0000016b,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000019b,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=95s (kexec-dev: a development run, never a row)
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,000002f8,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,00000273,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000031b,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08da,0000030d,00000000 back_after=121s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=57s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e96 | 0 | done | 0 | 40s | - | 0 | 147 | 147 | 0 | 0 | 0 | - |
| e97 | 0 | done | 0 | 33s | - | 0 | 64 | 64 | 0 | 0 | 0 | - |
| e98 | 0 | done | 0 | 40s | - | 0 | 131 | 131 | 0 | 0 | 0 | - |
| e99 | 0 | done | 0 | 33s | - | 0 | 126 | 126 | 0 | 0 | 0 | - |
| e100 | 0 | done | 0 | 42s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e101 | 0 | done | 0 | 40s | - | 0 | 179 | 179 | 0 | 0 | 0 | - |
| e102 | 0 | done | 0 | 41s | - | 0 | 127 | 127 | 0 | 0 | 0 | - |
| e103 | 0 | done | 0 | 35s | - | 0 | 124 | 124 | 0 | 0 | 0 | - |
| e104 | 0 | done | 0 | 45s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 0 | done | 0 | 121s | - | 0 | 195 | 195 | 0 | 0 | 0 | - |
| e106 | 0 | done | 0 | 63s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |
| e107 | 0 | done | 0 | 38s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | 0 | 33s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | 0 | 40s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | 0 | 55s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e115 | 0 | done | 0 | 51s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e116 | 0 | done | 0 | 52s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e117 | 0 | done | 0 | 55s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e118 | 0 | done | 0 | 51s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e119 | 0 | done | 0 | 49s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | 0 | 55s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 0 | done | 0 | 36s | - | 0 | 60 | 60 | 0 | 0 | 0 | - |
| e122 | 0 | done | 0 | 52s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | 0 | 59s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | 0 | 48s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |
| e125 | 0 | done | 0 | 45s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | 0 | 55s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | 0 | 95s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |
| e128 | 0 | done | 0 | 60s | - | 0 | 760 | 760 | 0 | 0 | 0 | - |
| e129 | 0 | done | 0 | 56s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | 0 | 60s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | 0 | 121s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | 0 | 57s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e96: none named
- e97: none named
- e98: none named
- e99: none named
- e100: none named
- e101: none named
- e102: none named
- e103: none named
- e104: none named
- e105: none named
- e106: none named
- e107: none named
- e108: none named
- e109: none named
- e110: none named
- e111: none named
- e112: none named
- e113: none named
- e114: none named
- e115: none named
- e116: none named
- e117: none named
- e118: none named
- e119: none named
- e120: none named
- e121: none named
- e122: none named
- e123: none named
- e124: none named
- e125: none named
- e126: none named
- e127: none named
- e128: none named
- e129: none named
- e130: none named
- e131: none named
- e132: none named

## Console

Captured. The console bridge's one connection was held by `tools/am62p_netboot_uart.py capture`, which only reads, from
before the first jump until after Linux's login prompt that followed the last entry: one file of 4244090 bytes from one
connection that stayed open, so there is no gap. `board.sh` read each entry's part of that file as it ran
(`X2_CONSOLE_LOG`), and its lines said `resets=0` then; after the session `tools/cts/x2-console-split.py` cut the file at
its jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry), and the
verdict lines above are `board.sh x2 tally`'s, recomputed from those. The consoles are not copied into the slice (they
print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case fails and none is without a result. Against `2027-01-02-x2-gles3-b3b7ccda-rows97-133`, case by case, the only
statuses that differ are the cases that failed there ("Image verification failed"), which pass here:

- e114, `texture.wrap.eac_r11.*`, `eac_rg11.*`, `eac_signed_r11.*` and `eac_signed_rg11.*`: every case of the four
- e116, `texture.wrap.etc2_rgb8_punchthrough_alpha1.*` and `etc2_srgb8_punchthrough_alpha1.*`: every case of both

These are the formats the GL core decodes at upload. The measured commit contains `adeb9ac5b`, which writes the decoded
blocks as tiles into storage whose tiled layout the back end owns; `b3b7ccda` does not.

Entry 105 ran to its end with every case passing, `texture.units.all_units.only_cube.1` (where it ran out of GPU pool
memory at 622b54b4) and every case after it included; its console has no `does not fit` and no `GL_OUT_OF_MEMORY` line.

Cases that are neither Pass nor Fail: NotSupported "ASTC not supported", e107-e113, all of `texture.wrap.astc_*` (family
gc-astc-wrap-absent).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
