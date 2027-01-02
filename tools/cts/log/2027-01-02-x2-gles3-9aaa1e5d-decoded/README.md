<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP-GLES3: textures the CPU decodes (EAC, punch-through ETC2), sampled from owned tiled storage

commit 9aaa1e5d0a155466a540e8f617c432b137780e3b

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) in place of the Verdin i.MX8MP (same SoC and GPU), which is off
the farm. Runs of `tools/board.sh x2` (crash-route kexec; board.sh calls them `DEV`, and by the owner's decision of
2026-11-27 they are rows). Issue #24, plan #583.

## What ran

`dEQP-GLES3.functional.texture.format.compressed.*` and the `eac_*`, `etc2_*` and punch-through groups of
`dEQP-GLES3.functional.texture.wrap.*`, as the four entries of `table.txt` (not the campaign tree, whose entries also
hold other texture formats). The names are those of `tools/cts/gles3-mustpass.txt`; `etc1` is not among them.

The commit has `adeb9ac5b` ("decoded EAC and punch-through ETC2 uploads into owned storage are written as tiles") and
`tests/gc_tiled_storage_decoded.rs`. The commit of the earlier slices below, `b3b7ccda6`, does not have that change.

Built from a clean detached worktree of the commit, VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`, default
build (`CONFIG_YAKOGL_MSAA_FBO=y` as the X2 GLES3 image has it). The loader and the record tool
(`driver/tools/kexec-zephyr`) were compiled with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.
The host-side preflight ended `preflight: all ok` (without the board read). Session 04:35:56-04:40:08 UTC,
2027-01-02.

Artefacts (`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9aaa1e5d`: bytes, sha256, file below `$IMX8MP_OUT`):

```
17217192 1e4c585d1d3f6d5469cf72dab46dd9b54e061587c2343307cf23a605e9a73b0c x2/es3-9aaa1e5d/zephyr/zephyr.bin
53797784 7a0cdcf2c8af94925ed3699a831be440776ada466961c2978218091d5b4e6ff9 x2/es3-9aaa1e5d/zephyr/zephyr.elf
612 e9bb18c6df21906345ff486e88c1dd0d2ac67bcb6a7675333b6e4fef1a3f6343 x2/es3-9aaa1e5d.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203688 KB       256 MB     77.70%
```

The commands, environment names only (`$REC` is the records directory; `N` = 0, 1, 2, 3, one call each):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-9aaa1e5d 'dEQP-GLES3.info.*' --table table.txt
PATH=tools/cts/x2-ping:$PATH BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
  TREE_IMAGE=$IMX8MP_OUT/x2/es3-9aaa1e5d/zephyr/zephyr.bin TREE_ROWS=N NAMES=0 X2_KEEP_KEY=1 \
  timeout 3600 tools/board.sh x2 tree table.txt $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/slices.py cases <this directory> --mustpass tools/cts/gles3-mustpass.txt
```

## Verdict lines

Verbatim from `tools/board.sh x2`:

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,0000002c,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000006c,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000006c,00000000 back_after=43s (kexec-dev: a development run, never a row)
```

Every entry ends `deqp: done: N passed, 0 failed, 0 not supported, 0 warnings, complete=1` (44, 144, 108, 108) and
`deqp: summary:` with no case without a result. `imx8mp-console-scan.py`: `recoveries 0` on every row.

## Against the earlier slices

Each of the 404 cases was compared with the newest earlier X2 slice that has it:
`2027-01-01-x2-gles3-b3b7ccda-rows61-96` (the 44 `format.compressed` cases) and
`2027-01-02-x2-gles3-b3b7ccda-rows97-133` (the 360 `wrap` cases). No case is worse. The cases that were Fail there
("Image comparison failed") and pass here are, for each of the six formats `eac_r11`, `eac_rg11`, `eac_signed_r11`,
`eac_signed_rg11`, `etc2_rgb8_punchthrough_alpha1` and `etc2_srgb8_punchthrough_alpha1`:

- `texture.format.compressed.<format>_{2d,cube}_{npot,pot}`;
- every case of `texture.wrap.<format>`:
  `{clamp,repeat,mirror}_{clamp,repeat,mirror}_{nearest,linear}_{npot,pot}`.

The other cases were Pass there and are Pass here.

## Files

`cases.tsv` is read from `e00`-`e03.console.txt`, which hold the dEQP lines of each entry's console and nothing else
of it. `e0N.meta.txt` is the run's `meta.txt`; `tally-results.tsv` and `rows.md` are `board.sh x2 tally`'s.
