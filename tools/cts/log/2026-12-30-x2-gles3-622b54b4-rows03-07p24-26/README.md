<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 3-7, 24-26 (entries 2-6, 23-25)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-622b54b4-rows03-07p24-26`, rows 3-7, 24-26 of `tools/cts/imx8mp-gles3-tree.txt` (entries 2-6, 23-25, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-1535-es3-622b54b4-rows03-07p24-26-7e14600a`.

## What ran

Run 2026-12-30, 15:35-15:53 UTC (the host's clock): rows 3-7, 24-26 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=2-6,23-25`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 7e14600a603a035afe8ac14379df67fcd656b1cff363c0c1eef8e3de7907cc06 x2/es3-622b54b4/zephyr/zephyr.bin
53017424 4ab6922616d47d56ca727d20d04a86077c7269bc0b2f34bcf651a7a6e38834c5 x2/es3-622b54b4/zephyr/zephyr.elf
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

The image was built on the task machine from a clean detached worktree of the commit above and with that commit's
own table (133 entries; main's table has 134 by now, and the entries of this slice read the same in both): stage 1
from the dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`).

Its `zephyr.bin` is not the file of the earlier 622b54b4 slices (`0523145c`): the size, the table fragment and the two
stage 1 libraries are the same, the bytes are not. Rebuilt here from a second worktree path and into another output
directory it came out as `7e14600a` again, so the worktree's name is not the cause; the earlier image was not at
hand, so the cause was not found. The recipe accepts slices by commit, not by image hash. The eight records of this
run are word for word those of the 2026-12-28 run with the other image.

The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`,
compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr
SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main's
`1c58a24de`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 2 to 6, 23, 24, 25, in order; the next call started only after the previous one ended with wrapper rc 0
and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
# $REC/tree.txt: the filters of the commit's own 133-entry table
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 03-07,24-26 --table <the commit's table> ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice, none hung, and none needed the
host `timeout`. `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after every entry. Nothing was typed into the
console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's
own lease file.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e02 | 15:35:14 | 15:37:47 | 153 s |
| e03 | 15:37:52 | 15:39:02 | 70 s |
| e04 | 15:39:06 | 15:40:15 | 69 s |
| e05 | 15:40:18 | 15:41:26 | 68 s |
| e06 | 15:41:32 | 15:42:58 | 86 s |
| e23 | 15:42:59 | 15:44:12 | 73 s |
| e24 | 15:44:15 | 15:45:52 | 97 s |
| e25 | 15:45:57 | 15:53:08 | 431 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087a,000002dd,00000000 back_after=87s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000144,0000004c back_after=57s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000122,00000064 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000000e1,0000002e back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ce,00000166,00000021 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=2 record=594b08de,000601cf,0000003a back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080a,00020310,0007000c back_after=82s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000438,00000000 back_after=418s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e2 | 0 | done | 0 | 87s | - | 0 | 733 | 733 | 0 | 0 | 0 | - |
| e3 | 0 | done | 0 | 57s | - | 0 | 400 | 324 | 0 | 76 | 0 | - |
| e4 | 0 | done | 0 | 56s | - | 0 | 390 | 290 | 0 | 100 | 0 | - |
| e5 | 0 | done | 0 | 52s | - | 0 | 271 | 225 | 0 | 46 | 0 | - |
| e6 | 0 | done | 0 | 70s | - | 0 | 391 | 358 | 0 | 33 | 0 | - |
| e23 | 4 | done_with_resets | 2 | 56s | - | 0 | 527 | 463 | 6 | 58 | 0 | - |
| e24 | 0 | done | 0 | 82s | - | 0 | 805 | 784 | 2 | 12 | 7 | - |
| e25 | 0 | done | 0 | 418s | - | 0 | 1080 | 1080 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e2: none named
- e3: none named
- e4: none named
- e5: none named
- e6: none named
- e23: none named
- e24: none named
- e25: none named

## Resets and hangs

- e23 (`rc=4 verdict=done_with_resets resets=2`): the GPU was reset and re-initialised twice within the entry, each time
  after a fence that did not complete in 2000 ms. The image went on, every case of the entry has a result, and the
  entry ended by the image's own SoC reset like the others, not by the watchdog's expiry. While it ran, `board.sh`
  printed `rc=0 verdict=done resets=unread` for it; the line above is the tally's, with the console read.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split. The tool was only read; the capture is 7 `serial_read` replies, each from the previous
reply's `next_offset`, from 0 (before the first jump) to 1669329 (after Linux's login prompt behind the last entry),
joined by `tools/console_unescape.py` into one continuous capture with no gap and none truncated. One byte the image
prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes longer per entry than the
tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its 8 jump lines (`sysrq:
Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are not copied
into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 8 consoles: a finish line on every row, `recoveries 2` on e23 and
  `recoveries 0` on the other seven.
- The two recoveries of e23, each `E: === GC7000 stall dump: fence timeout ===` (`idle: BUSY -> FE SH`, `ring: NOTHING
  PENDING`, `=== 4 events in flight ===`) and then `E: recover: GPU reset and re-initialised`:
  - reset 1, `fence 399 did not complete in 2000 ms (completed 398)`, fences 399..402 abandoned, during
    `negative_api.vertex_array.draw_elements_instanced_invalid_program`;
  - reset 2, `fence 404 did not complete in 2000 ms (completed 403)`, fences 404..407 abandoned, during
    `negative_api.vertex_array.gen_vertex_arrays`.

  Both cases report Pass. The cases and the fence numbers are those of the 5b091df8 campaign
  (`2026-12-13-imx8mp-gles3-x2-5b091df8-rows17-26`; cause `gc-negapi-va-fence-timeout` in
  `tools/cts/imx8mp-gles3-causes.tsv`), so the defect is still in this commit.

What is not Pass, by group, with the console's reason (`cases.tsv` has every name):

- e23, Fail: `multisample.fbo_max_samples` (the three `proportionality_*` cases and `sample_coverage_invert`, "Failed");
  `negative_api.buffer.blit_framebuffer_multisample` and `read_pixels_fbo_format_mismatch` ("Got invalid error").
- e24, Fail: `rasterization.fbo.rbo_multisample_max.interpolation.lines_wide` ("Found invalid pixel values") and
  `primitives.lines_wide` ("Incorrect rasterization").
- e24, QualityWarning: line cases of `rasterization.interpolation` and `rasterization.fbo.*.interpolation`
  ("Interpolation was calculated using projected coordinateds").
- NotSupported: `fbo.blit`, `fbo.color` and `pbo.renderbuffer` formats, `draw_buffers_indexed` and four
  `negative_api.fragment` cases (GL_EXT_draw_buffers_indexed, GL_KHR_blend_equation_advanced), and the multisample
  cases that need 4 or 8 samples or a multisampled window.

Against the slices of 2026-12-28 (`2026-12-28-x2-gles3-622b54b4-rows03-10`, its rows 3-7, and `-rows24-26`; no console,
listed=notpass): the record words of all eight entries are the same. Five cases differ in status: that session's name
pages could not tell a warning from a failure, so its `cases.tsv` says Fail where the console says QualityWarning:
`rasterization.interpolation.basic.lines`, `basic.line_strip`, `projected.lines`,
`rasterization.fbo.texture_2d.interpolation.lines` and `rbo_singlesample.interpolation.lines`. Two more QualityWarning
cases, `rasterization.interpolation.basic.line_strip_wide` and `projected.lines_wide`, are outside the mustpass; that
session's README had placed them by their CRCs, and the console confirms both. The NotSupported cases are named here
for the first time at this commit.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line (there is none here). The
cases the entries' filters select outside `tools/cts/gles3-mustpass.txt` are named too.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`. It refuses e23's line:
it accepts a recovery only under a cause id with the word `recover`, `hang` or `wdog1`, and the id that lists these two
cases, `gc-negapi-va-fence-timeout`, has none of them. The other seven entries pass it.
