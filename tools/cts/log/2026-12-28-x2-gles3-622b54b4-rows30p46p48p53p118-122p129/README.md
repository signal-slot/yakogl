<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 30, 46, 48, 53, 118-122, 129 (entries 29, 45, 47, 52, 117-121, 128)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-28-x2-gles3-622b54b4-rows30p46p48p53p118-122p129`, rows 30, 46, 48, 53, 118-122, 129 of `tools/cts/imx8mp-gles3-tree.txt` (entries 29, 45, 47, 52, 117-121, 128, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261228-0907-es3-622b54b4-rows30-129-0523145c`.

## What ran

Run 2026-12-28, 09:07-10:13 UTC (the board's clock): rows 30, 46, 48, 53, 118-122, 129 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=29,45,47,52,117-121,128`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53016864 3f7c4f904846026944d9bfcb55d2333cfac6404575ed291c1d3d3befa6619acc x2/es3-622b54b4/zephyr/zephyr.elf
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

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 11 `ok` lines, `preflight: all ok`.

Plan #623 (issue #24), item x2s4b: session 4 of the plan's X2 dEQP-GLES3 campaign at the campaign commit that
session 1 picked (`2026-12-28-x2-gles3-622b54b4-rows03-10`). The image was built on the task machine from a
detached worktree of that commit with no local change: stage 1 from the dependency cache's VK-GL-CTS tree at its
pin (`93bca01`, with its external sources) given as `CTS`, `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3
es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt` (rc=0, `check-deqp-images: the dEQP
image recipes build what conformance needs`). `zephyr.bin`, the table and both libraries are byte for byte those
of session 1 (only `zephyr.elf` differs). The loader and the record tool (`X2_TOOLS`, outside the tree) came from
the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu`, the README's flags)
and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261228-0907-es3-622b54b4-rows30-129-0523145c`, gitignored), one call per entry (`N` = 29, 45, 47,
52, 117, 118, 119, 120, 121, 128, in order; the next call started only after the previous one ended with wrapper
rc 0 and a verdict line without `done_with_resets`, `not_back` or `refused`):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_TOOLS=<loader dir> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 167 files clean
IMX8MP_BOARD=x2 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <this directory>
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset and the failing cases were named the console-free way: `NAMES` was left at its
default, so after each entry with fails `board.sh x2 tree` ran the same image again with the `DEQP_FAILS` page
selectors, four names a boot (e29: 30 page boots, e52: 1). Every one of the 41 jumps ended `rc=0 verdict=done
boot_verdict=complete`, by the image's own SoC reset; none needed the host `timeout`, none hung. `X2_KEEP_KEY=1`
put the persisted `authorized_keys` back after every entry (sha256 unchanged). Nothing was typed into the
console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and
board.sh's own lease file.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00780450,00000000 back_after=84s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0870,00000258,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0870,00000258,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0842,000202b6,00000009 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b083a,000000bd,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b083a,000000bd,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b083a,000000bd,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08be,000000ff,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0838,0000003c,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08b0,000002f8,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e29 | 0 | done | unread | 84s | - | 30 | 1224 | 1104 | 120 | 0 | 0 | - |
| e45 | 0 | done | unread | 66s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e47 | 0 | done | unread | 54s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e52 | 0 | done | unread | 52s | - | 1 | 705 | 694 | 2 | 9 | 0 | - |
| e117 | 0 | done | unread | 54s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e118 | 0 | done | unread | 48s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e119 | 0 | done | unread | 51s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | unread | 55s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 0 | done | unread | 39s | - | 0 | 60 | 60 | 0 | 0 | 0 | - |
| e128 | 0 | done | unread | 61s | - | 0 | 760 | 760 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e29: 120 failing: crc:3beb; crc:9719; crc:f550; crc:b4f2; crc:4d31; crc:5fd1; crc:5475; crc:ee7a; crc:4c8c; crc:1a96; crc:7a47; crc:dd82; crc:c226; crc:36a1; crc:db62; crc:870a; crc:c3e7; crc:ccfd; crc:7179; crc:d6e5; crc:c918; crc:3dc6; crc:d05c; crc:8c6d; crc:4abc; crc:8663; crc:4947; crc:8d44; crc:f126; crc:6667; crc:e862; crc:d7cc; dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.float_highp; dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.float_mediump; dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.vec2_highp; dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.vec2_mediump; crc:c479; crc:371d; crc:dd3d; dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.vec4_mediump; crc:b5c2; crc:1ac5; crc:fc4f; crc:edb4; crc:442e; crc:0697; crc:5d6a; crc:b73c; crc:2987; crc:5f22; crc:179f; crc:ea81; crc:affe; crc:01a2; crc:b6ba; crc:b009; crc:a6ec; crc:8949; crc:1ca1; crc:e1e6; crc:a4c0; crc:0ac5; crc:bd84; crc:bb6e; crc:43a3; crc:df25; crc:b9a1; crc:036d; crc:01c0; crc:e84e; crc:1884; crc:59e5; dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.float_highp; dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.float_mediump; dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.vec2_highp; dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.vec2_mediump; crc:6818; crc:1389; crc:715c; dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.vec4_mediump; crc:ada9; crc:4dd2; dEQP-GLES3.functional.shaders.derivate.fwidth.linear.vec2_lowp; crc:158d; crc:4f87; crc:feae; crc:56c3; crc:4f05; crc:c11a; crc:942d; crc:29a0; crc:0ba7; crc:91c1; crc:e084; crc:8885; crc:512f; crc:4e71; crc:4246; crc:229e; crc:00c0; crc:9aff; crc:ebe3; crc:83bb; crc:5a48; crc:480a; crc:271c; crc:382b; crc:1b06; crc:804a; crc:f025; crc:990e; crc:418e; dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.float_highp; dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.float_mediump; dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.vec2_highp; dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.vec2_mediump; crc:0f3f; crc:d5b1; crc:167b; dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.vec4_mediump
- e45: none named
- e47: none named
- e52: 2 failing: dEQP-GLES3.functional.state_query.integers.max_samples_getfloat; dEQP-GLES3.functional.state_query.integers.max_samples_getinteger64
- e117: none named
- e118: none named
- e119: none named
- e120: none named
- e121: none named
- e128: none named

## Console

Not captured: the console was not leased to this session, so `board.sh` printed `resets=unread` on every
verdict line and GPU recoveries were not read. The record (LPGPR1..3) is the result; no dEQP detail message is
in `cases.tsv`.

## The slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: `listed=notpass`, the mustpass cases of
these rows that failed, from the count table `results.tsv` (`slices.py cases` printed one "resets unread (no
console read), not a measured 0" note per entry, the reason it exits 1; `slices.py check` passes). The count
table names failing cases only: the NotSupported cases of these rows (the `n.s.` column above) are counted, not
named.

e29's table entry filters dEQP's whole `shaders.derivate.*` (and the other groups of the entry), so it also runs
cases that are not in the mustpass; `begun`, `pass` and `fail` count them. Of its 120 fails, 104 name checks match
no mustpass name and stay `crc:<hex>` in `results.tsv` (`DEQP_CASELIST` was not set); they are the non-mustpass
`derivate.*.{fbo_msaa2,fbo_msaa4,fastest.fbo_msaa4,nicest.fbo_msaa4}` cases. One name check, `f7e6`, matched the
mustpass name `shaders.derivate.fwidth.linear.vec2_lowp`; it is also the CRC of
`shaders.derivate.fwidth.fastest.fbo_msaa4.vec2_highp`, which is not in the mustpass and is a Fail of the
console-read slice `2026-12-25-x2-gles3-9ec4c734-derivate`, where `fwidth.linear.vec2_lowp` is a Pass. It
appears among the `fwidth.fastest.fbo_msaa4` checks in the page order, so it is that case: `cases.tsv` leaves
`fwidth.linear.vec2_lowp` out (its title line says so); `results.tsv` keeps the name as the page decoded it.
The mustpass fails of e29 are the 15 `shaders.derivate.{dfdx,dfdy,fwidth}.texture.msaa4.*` cases (family
gc-derivate-msaa4), the same set as that slice.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
