<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 28, 30, 46, 48, 53, 118-122, 129 (entries 27, 29, 45, 47, 52, 117-121, 128)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-622b54b4-rows28p30p46p48p53p118-122p129`, rows 28, 30, 46, 48, 53, 118-122, 129 of `tools/cts/imx8mp-gles3-tree.txt` (entries 27, 29, 45, 47, 52, 117-121, 128, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-1603-es3-622b54b4-rows28p30p46p48p53p118-122p129-0523145c`.

## What ran

Run 2026-12-30, 16:03-16:22 UTC (the host's clock): rows 28, 30, 46, 48, 53, 118-122, 129 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=27,29,45,47,52,117-121,128`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53016928 653fa7e7cb97df4e1d3939d95edffe26604510cc47ac32e1b3f4f9563aba6942 x2/es3-622b54b4/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-622b54b4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203620 KB       256 MB     77.67%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

These entries were run at the same commit on 2026-12-28 without the console
(`2026-12-28-x2-gles3-622b54b4-rows28-28`, `2026-12-28-x2-gles3-622b54b4-rows30p46p48p53p118-122p129`); this session
runs them again to read it.

The image was built on the task machine from a clean detached worktree of the commit above: stage 1 from the
dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`) with the commit's own table. Its
`zephyr.bin` has the same sha256 as the image of the other 622b54b4 slices. The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main's tip
`9a2b367cd`; its table differs from the commit's in rows 27 and 134 only, which this session does not run.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 27, 29, 45, 47, 52, 117 to 121, 128, in order; the next call started only after the previous one ended
with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
# $REC/tree.txt written again from the commit's table (133 entries; the runner had listed main's 134)
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 28,30,46,48,53,118-122,129 \
  --table <the commit's tools/cts/imx8mp-gles3-tree.txt> ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset
the GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e27 | 16:03:09 | 16:10:02 | 413 s |
| e29 | 16:10:11 | 16:11:46 | 95 s |
| e45 | 16:11:53 | 16:13:10 | 77 s |
| e47 | 16:13:19 | 16:14:29 | 70 s |
| e52 | 16:14:29 | 16:15:40 | 71 s |
| e117 | 16:15:47 | 16:16:49 | 62 s |
| e118 | 16:16:49 | 16:17:54 | 65 s |
| e119 | 16:17:54 | 16:18:51 | 57 s |
| e120 | 16:18:51 | 16:19:59 | 68 s |
| e121 | 16:19:59 | 16:20:51 | 52 s |
| e128 | 16:20:53 | 16:22:13 | 80 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0882,00000561,00000000 back_after=372s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00780450,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000202b6,00000009 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,000000ff,00000000 back_after=57s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000003c,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,000002f8,00000000 back_after=66s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e27 | 0 | done | 0 | 372s | - | 0 | 1377 | 1377 | 0 | 0 | 0 | - |
| e29 | 0 | done | 0 | 85s | - | 0 | 1224 | 1104 | 120 | 0 | 0 | - |
| e45 | 0 | done | 0 | 66s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e47 | 0 | done | 0 | 59s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e52 | 0 | done | 0 | 55s | - | 0 | 705 | 694 | 2 | 9 | 0 | - |
| e117 | 0 | done | 0 | 51s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e118 | 0 | done | 0 | 53s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e119 | 0 | done | 0 | 46s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | 0 | 57s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 0 | done | 0 | 40s | - | 0 | 60 | 60 | 0 | 0 | 0 | - |
| e128 | 0 | done | 0 | 66s | - | 0 | 760 | 760 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

none for any entry, because no name page was run (`NAMES=0`). By the console, the cases that are not Pass are:

- e29, Fail, "Runtime check failed: 'gl.checkFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE'": every
  case of `shaders.derivate.{dfdx,dfdy,fwidth}.{fbo_msaa2,fbo_msaa4,fastest.fbo_msaa4,nicest.fbo_msaa4}.*` (none of
  them in the mustpass) and of `shaders.derivate.{dfdx,dfdy,fwidth}.texture.msaa4.*` (five of each eight in the
  mustpass, family gc-derivate-msaa4).
- e52, Fail: `state_query.integers.max_samples_getfloat` ("Got invalid float value") and
  `state_query.integers.max_samples_getinteger64` ("Got invalid integer value").
- e52, NotSupported, "Extension GL_EXT_draw_buffers_indexed not supported": nine cases of `state_query.indexed.*`.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0`. The tool was only read; the capture is 11 `serial_read` replies, each
from the previous reply's `next_offset`, from 0 (before the first jump) to 2284773 (after Linux's login prompt
behind the last entry), joined by `tools/console_unescape.py` into one continuous capture with no gap and none
truncated. One byte the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes
longer per entry than the tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its
11 jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The
consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 11 consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line. This includes the transform-feedback entries e117, e118 and e121,
  which reset the GPU at 5b091df8 (cause `gc-xfb-recover-14-outputs`).
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, `(-1)` for e29 and
  e52, which have fails; U-Boot then prints `reset cause: watchdog`, which is how that reset reads on this board),
  and Linux came back to its login prompt.

## Against the 2026-12-28 slices

- Every entry's record (its three words) is the one of 2026-12-28, and so are all counts. What is new is the reset
  count (`unread` then), the names of the NotSupported cases and the names of the cases outside the mustpass.
- The mustpass cases those slices name are Fail here too, and no other mustpass case is.
- Every one of the 104 checks that slice left as `crc:<hex>` in e29 is the CRC-16 of one Fail of this slice, all of
  them outside the mustpass. Its check `f7e6`, which it decoded as the mustpass name
  `shaders.derivate.fwidth.linear.vec2_lowp`, is `shaders.derivate.fwidth.fastest.fbo_msaa4.vec2_highp`, as its
  README says: the first is a Pass here, the second a Fail.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries, inside the mustpass or not, with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
