<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# X2 dEQP-GLES3 multisample rows with every 4x image holding its own samples, image es3-msaa-77cee9ac

commit 77cee9ac92719a05582d0d59a46dc9990c68ff2c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-02 with `tools/board.sh x2` (crash-route kexec): all four entries of `tools/cts/x2-msaa-tree.txt`
(selectors 0-3), one boot per entry, in the order 3, 0, 1, 2, 18:51-18:56 UTC (the host's clock). The image was built
with `MSAA_FBO=1` (the crate's `msaa-fbo` feature, the default of the X2's GLES3 image), so GL_MAX_SAMPLES is 4. The
Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of 2026-11-27 its work runs on the X2 (board.sh
calls these runs `DEV`, "never a row"). Issue #24, plan #583, item x2-ms-colour-deqp.

The commit was the tip of origin/main when the image was first built. It contains the changes this run is about:

- `2cf0c27c5`: one 4x colour target is drawn in its own samples
- `ae220df25`: a 4x colour renderbuffer holds its samples in its own storage
- `52fc624ca`: a 4x blit the resolve engine can do goes straight into its destination
- `1c17ddff1`: the 4x sample store is deleted, every 4x image owns its samples

Records (gitignored): `records/x2/20270102-es3-msaa-77cee9ac`.

## What ran

| entry | what |
|---|---|
| e00 | `fbo.msaa`, `fbo.invalidate.*.unbind_blit_msaa_*`, `fbo.completeness.samples`, two `negative_api.buffer` cases, `state_query.integers.max_samples_*` |
| e01 | `multisample.fbo_{4,8,max}_samples`, `rasterization.fbo.rbo_multisample_{4,max}` |
| e02 | `shaders.derivate` on `texture.msaa4`, `fbo_msaa2` and `fbo_msaa4` (the `fbo_msaa*` cases are outside the mustpass) |
| e03 | control group, single-sample: `fbo.blit.default_framebuffer`, `fbo.color.tex2d`, `rasterization.primitives` |

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-msaa-77cee9ac` (bytes, sha256, file below `$IMX8MP_OUT`), and
`CONFIG_YAKOGL_MSAA_FBO` from the image's `zephyr/.config`:

```
17409696 a155d28c97154219b02331c32eaab4748cba30753764fddd13325ce5b989680f x2/es3-msaa-77cee9ac/zephyr/zephyr.bin
55770352 aa72431b5e1ad27eef3ea8f98c904be1e16e07afaf1aaaf88ffb93f37eb24206 x2/es3-msaa-77cee9ac/zephyr/zephyr.elf
1481 1e7e81ab65cf1cabe9fab9c2df20364c5625706168e6c34b58788ede9055772b x2/es3-msaa-77cee9ac.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
CONFIG_YAKOGL_MSAA_FBO=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203896 KB       256 MB     77.78%
```

Built on the task machine from a clean detached worktree of the commit, VK-GL-CTS at `93bca01`. The image was built twice
on fresh machines with the same sha256. The loader and the record tool came from the commit's
`driver/tools/kexec-zephyr` (clang, linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`). The marker
`gc_wdog_arm: armed` is in the image.

Knob names only (values come from the environment; `N` = 3, 0, 1, 2; `$REC` is the records directory):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 MSAA_FBO=1 tools/cts/imx8mp-deqp-build.sh es3-msaa-77cee9ac 'dEQP-GLES3.info.*' \
  --table tools/cts/x2-msaa-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-msaa-77cee9ac/zephyr/zephyr.bin X2_KEEP_KEY=1 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART \
  PATH=tools/cts/x2-ping:$PATH timeout 1800 tools/board.sh x2 tree tools/cts/x2-msaa-tree.txt $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --table tools/cts/x2-msaa-tree.txt --rows 1-4 ...
```

`BOARD_HOST` and `BOARD_UART` are named, never their values. The slice writer names a slice by its rows and names the
campaign's table, so the directory was renamed and this README, `slice.txt`'s `scope=` and the `.license` texts were
written by hand; the results in `cases.tsv` and the tally are the writer's. Nothing was typed into the console;
`X2_KEEP_KEY=1` put the persisted `authorized_keys` back after every entry.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000041,0000001f back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000034,00040010 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,00000078,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f0,0000007e,0000001a back_after=45s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | 0 | 34s | - | 0 | 96 | 65 | 0 | 31 | 0 | - |
| e1 | 0 | done | 0 | 40s | - | 0 | 72 | 52 | 0 | 16 | 4 | - |
| e2 | 0 | done | 0 | 33s | - | 0 | 120 | 120 | 0 | 0 | 0 | - |
| e3 | 0 | done | 0 | 45s | - | 0 | 152 | 126 | 0 | 26 | 0 | - |

## Against 2026-12-30-x2-gles3-4821b037-msaa

Every case was compared by name, status and message. Both slices hold the same cases and no case differs, so no case
is worse and none was rerun. That slice has `variant=msaa-fbo` in its `slice.txt`; this one has no `variant=`, because
`MSAA_FBO=1` is the default build of the X2's GLES3 image.

## What did not pass, by message

`cases.tsv` has every case with its message. No case failed.

- CompatibilityWarning, as before: `rasterization.fbo.rbo_multisample_{4,max}.primitives.lines_wide` ("Rasterization of
  multisampled wide lines failed") and `....interpolation.lines_wide` ("Interpolation of multisampled wide lines failed")
- NotSupported, the same cases as before with the same messages

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot; the consoles are not copied here (they print
addresses). Every entry's counts agree with its record (LPGPR1..3), which `imx8mp-gles3-slice.py` checked before it
wrote `cases.tsv`. `tools/cts/imx8mp-console-scan.py`: `recoveries 0` on every row, no `NO FINISH`. The consoles have no
`GC7000 stall dump`, no `recover:`, no `GL error 0x505` and no "storage off the owned layout's alignment" line. Every
entry ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads (listed=all). `tally-results.tsv` is `board.sh x2
tally`'s `results.tsv`, renamed as a listed=all slice needs; `e00` to `e03` are the table's selectors.
