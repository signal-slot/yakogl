<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 17-34 (entries 16-33)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows17-34`, rows 17-34 of `tools/cts/imx8mp-gles3-tree.txt` (entries 16-33, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261201-1531-es3-05769bf2-rows17-34-464ea9ed`.

## What ran

Run 2026-12-01, 15:32-19:04 UTC (the board's clock): rows 17-34 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=16-33`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921112 20e5569db1c7ed17e6fcc54ebba0b92c15118a65c8e54a2c0627264f038358f8 x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     233864 KB       256 MB     89.21%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows17-34-<image sha8>`):

```
TREE_ROWS=16-33 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0862,000001d1,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,00000176,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0818,004800b4,00000030 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0830,003300d5,00000030 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b2,005a010c,00000013 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b081a,0000002d,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0834,0000003a,00000000 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08de,000d01c8,0000003a back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b080a,001a02ea,0007001a back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0830,016c02cc,00000000 back_after=254s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0830,017a013e,00000000 back_after=400s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0882,009804c5,00040000 back_after=179s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0834,0000033a,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,01380390,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e30 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a8,000002f4,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e31 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00000324,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e32 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b081c,0000042e,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e33 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b085c,0000034e,00000000 back_after=74s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e16 | 0 | done | absent | 85s | - | 0 | 465 | 465 | 0 | 0 | 0 | - |
| e17 | 0 | done | absent | 70s | - | 0 | 374 | 374 | 0 | 0 | 0 | - |
| e18 | 0 | done | absent | 39s | - | 18 | 300 | 180 | 72 | 48 | 0 | - |
| e19 | 0 | done | absent | 40s | - | 13 | 312 | 213 | 51 | 48 | 0 | - |
| e20 | 0 | done | absent | 40s | - | 23 | 377 | 268 | 90 | 19 | 0 | - |
| e21 | 0 | done | absent | 35s | - | 0 | 45 | 45 | 0 | 0 | 0 | - |
| e22 | 0 | done | absent | 29s | - | 0 | 58 | 58 | 0 | 0 | 0 | - |
| e23 | 0 | done | absent | 59s | - | 4 | 527 | 456 | 13 | 58 | 0 | - |
| e24 | 0 | done | absent | 85s | - | 9 | 805 | 746 | 26 | 26 | 7 | - |
| e25 | 0 | done | absent | 254s | - | 0 | 1080 | 716 | 364 | 0 | 0 | - |
| e26 | 0 | done | absent | 400s | - | 0 | 696 | 318 | 378 | 0 | 0 | - |
| e27 | 0 | done | absent | 179s | - | 33 | 1377 | 1221 | 152 | 0 | 4 | - |
| e28 | 0 | done | absent | 65s | - | 0 | 826 | 826 | 0 | 0 | 0 | - |
| e29 | 0 | done | absent | 78s | - | 0 | 1224 | 912 | 312 | 0 | 0 | - |
| e30 | 0 | done | absent | 76s | - | 0 | 756 | 756 | 0 | 0 | 0 | - |
| e31 | 0 | done | absent | 67s | - | 0 | 804 | 804 | 0 | 0 | 0 | - |
| e32 | 0 | done | absent | 80s | - | 0 | 1070 | 1070 | 0 | 0 | 0 | - |
| e33 | 0 | done | absent | 74s | - | 0 | 846 | 846 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e16: none named
- e17: none named
- e18: 72 failing: dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_highp_float; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_highp_vec2; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_highp_vec3; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_highp_vec4; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_lowp_float; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_lowp_vec2; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_lowp_vec3; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_lowp_vec4; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_mediump_float; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_mediump_vec2; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_mediump_vec3; dEQP-GLES3.functional.fragment_out.array.fixed.srgb8_alpha8_mediump_vec4; dEQP-GLES3.functional.fragment_out.array.float.rg16f_highp_float; dEQP-GLES3.functional.fragment_out.array.float.rg16f_highp_vec2; dEQP-GLES3.functional.fragment_out.array.float.rg16f_highp_vec3; dEQP-GLES3.functional.fragment_out.array.float.rg16f_highp_vec4; dEQP-GLES3.functional.fragment_out.array.float.rg16f_lowp_float; dEQP-GLES3.functional.fragment_out.array.float.rg16f_lowp_vec2; dEQP-GLES3.functional.fragment_out.array.float.rg16f_lowp_vec3; dEQP-GLES3.functional.fragment_out.array.float.rg16f_lowp_vec4; dEQP-GLES3.functional.fragment_out.array.float.rg16f_mediump_float; dEQP-GLES3.functional.fragment_out.array.float.rg16f_mediump_vec2; dEQP-GLES3.functional.fragment_out.array.float.rg16f_mediump_vec3; dEQP-GLES3.functional.fragment_out.array.float.rg16f_mediump_vec4; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_highp_float; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_highp_vec2; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_highp_vec3; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_highp_vec4; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_lowp_float; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_lowp_vec2; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_lowp_vec3; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_lowp_vec4; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_mediump_float; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_mediump_vec2; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_mediump_vec3; dEQP-GLES3.functional.fragment_out.array.float.rgba16f_mediump_vec4; dEQP-GLES3.functional.fragment_out.array.int.rg32i_highp_int; dEQP-GLES3.functional.fragment_out.array.int.rg32i_highp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rg32i_highp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rg32i_highp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rg32i_lowp_int; dEQP-GLES3.functional.fragment_out.array.int.rg32i_lowp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rg32i_lowp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rg32i_lowp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rg32i_mediump_int; dEQP-GLES3.functional.fragment_out.array.int.rg32i_mediump_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rg32i_mediump_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rg32i_mediump_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_highp_int; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_highp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_highp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_highp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_lowp_int; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_lowp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_lowp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_lowp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_mediump_int; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_mediump_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_mediump_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba16i_mediump_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_highp_int; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_highp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_highp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_highp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_lowp_int; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_lowp_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_lowp_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_lowp_ivec4; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_mediump_int; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_mediump_ivec2; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_mediump_ivec3; dEQP-GLES3.functional.fragment_out.array.int.rgba32i_mediump_ivec4
- e19: 51 failing: dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_highp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_highp_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_highp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_highp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_lowp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_lowp_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_lowp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_lowp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_mediump_uint; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_mediump_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_mediump_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rg32ui_mediump_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_highp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_highp_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_highp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_highp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_lowp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_lowp_uvec2,dEQP-GLES3.functional.fragment_out.basic.fixed.r8_highp_float; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_lowp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_lowp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_mediump_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_mediump_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_mediump_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba16ui_mediump_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_highp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_highp_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_highp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_highp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_lowp_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_lowp_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_lowp_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_lowp_uvec4; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_mediump_uint; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_mediump_uvec2; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_mediump_uvec3; dEQP-GLES3.functional.fragment_out.array.uint.rgba32ui_mediump_uvec4; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_highp_float; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_highp_vec2; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_highp_vec3; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_highp_vec4; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_lowp_float; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_lowp_vec2; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_lowp_vec3; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_lowp_vec4; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_mediump_float; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_mediump_vec2; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_mediump_vec3; dEQP-GLES3.functional.fragment_out.basic.fixed.srgb8_alpha8_mediump_vec4; dEQP-GLES3.functional.fragment_out.basic.float.rg16f_highp_vec4; dEQP-GLES3.functional.fragment_out.basic.float.rg16f_lowp_vec4; dEQP-GLES3.functional.fragment_out.basic.float.rg16f_mediump_vec4
- e20: 90 failing: dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_highp_int; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_highp_ivec2; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_highp_ivec3; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_highp_ivec4; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_lowp_int; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_lowp_ivec2; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_lowp_ivec3; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_lowp_ivec4; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_mediump_int; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_mediump_ivec2; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_mediump_ivec3; dEQP-GLES3.functional.fragment_out.basic.int.rgba32i_mediump_ivec4; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_highp_uint; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_highp_uvec2; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_highp_uvec3; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_highp_uvec4; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_lowp_uint; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_lowp_uvec2; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_lowp_uvec3; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_lowp_uvec4; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_mediump_uint; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_mediump_uvec2; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_mediump_uvec3; dEQP-GLES3.functional.fragment_out.basic.uint.rgba32ui_mediump_uvec4; dEQP-GLES3.functional.fragment_out.random.0; dEQP-GLES3.functional.fragment_out.random.1; dEQP-GLES3.functional.fragment_out.random.11; dEQP-GLES3.functional.fragment_out.random.12; dEQP-GLES3.functional.fragment_out.random.15; dEQP-GLES3.functional.fragment_out.random.17; dEQP-GLES3.functional.fragment_out.random.18; dEQP-GLES3.functional.fragment_out.random.19; dEQP-GLES3.functional.fragment_out.random.21; dEQP-GLES3.functional.fragment_out.random.24; dEQP-GLES3.functional.fragment_out.random.25; dEQP-GLES3.functional.fragment_out.random.27; dEQP-GLES3.functional.fragment_out.random.29; dEQP-GLES3.functional.fragment_out.random.31; dEQP-GLES3.functional.fragment_out.random.33; dEQP-GLES3.functional.fragment_out.random.41; dEQP-GLES3.functional.fragment_out.random.42; dEQP-GLES3.functional.fragment_out.random.43; dEQP-GLES3.functional.fragment_out.random.44; dEQP-GLES3.functional.fragment_out.random.45; dEQP-GLES3.functional.fragment_out.random.50; dEQP-GLES3.functional.fragment_out.random.52; dEQP-GLES3.functional.fragment_out.random.53; dEQP-GLES3.functional.fragment_out.random.55; dEQP-GLES3.functional.fragment_out.random.56; dEQP-GLES3.functional.fragment_out.random.57; dEQP-GLES3.functional.fragment_out.random.6; dEQP-GLES3.functional.fragment_out.random.60; dEQP-GLES3.functional.fragment_out.random.61; dEQP-GLES3.functional.fragment_out.random.62; dEQP-GLES3.functional.fragment_out.random.64; dEQP-GLES3.functional.fragment_out.random.65; dEQP-GLES3.functional.fragment_out.random.66; dEQP-GLES3.functional.fragment_out.random.67; dEQP-GLES3.functional.fragment_out.random.68; dEQP-GLES3.functional.fragment_out.random.69; dEQP-GLES3.functional.fragment_out.random.70; dEQP-GLES3.functional.fragment_out.random.71; dEQP-GLES3.functional.fragment_out.random.72; dEQP-GLES3.functional.fragment_out.random.75; dEQP-GLES3.functional.fragment_out.random.78; dEQP-GLES3.functional.fragment_out.random.79; dEQP-GLES3.functional.fragment_out.random.8; dEQP-GLES3.functional.fragment_out.random.82; dEQP-GLES3.functional.fragment_out.random.83; dEQP-GLES3.functional.fragment_out.random.84; dEQP-GLES3.functional.fragment_out.random.85; dEQP-GLES3.functional.fragment_out.random.86; dEQP-GLES3.functional.fragment_out.random.87; dEQP-GLES3.functional.fragment_out.random.88; dEQP-GLES3.functional.fragment_out.random.89; dEQP-GLES3.functional.fragment_out.random.9; dEQP-GLES3.functional.fragment_out.random.90; dEQP-GLES3.functional.fragment_out.random.92; dEQP-GLES3.functional.fragment_out.random.93; dEQP-GLES3.functional.fragment_out.random.94; dEQP-GLES3.functional.fragment_out.random.96; dEQP-GLES3.functional.fragment_out.random.97; dEQP-GLES3.functional.fragment_out.random.98; dEQP-GLES3.functional.fragment_out.random.99; dEQP-GLES3.functional.implementation_limits.max_color_attachments; dEQP-GLES3.functional.implementation_limits.max_combined_fragment_uniform_components; dEQP-GLES3.functional.implementation_limits.max_combined_vertex_uniform_components; dEQP-GLES3.functional.implementation_limits.max_draw_buffers; dEQP-GLES3.functional.implementation_limits.max_uniform_block_size; dEQP-GLES3.functional.implementation_limits.max_vertex_output_components
- e21: none named
- e22: none named
- e23: 13 failing: dEQP-GLES3.functional.multisample.fbo_max_samples.proportionality_alpha_to_coverage; dEQP-GLES3.functional.multisample.fbo_max_samples.proportionality_sample_coverage; dEQP-GLES3.functional.multisample.fbo_max_samples.proportionality_sample_coverage_inverted; dEQP-GLES3.functional.multisample.fbo_max_samples.sample_coverage_invert; dEQP-GLES3.functional.negative_api.buffer.blit_framebuffer_multisample; dEQP-GLES3.functional.negative_api.buffer.clear_bufferiv; dEQP-GLES3.functional.negative_api.buffer.clear_bufferuiv; dEQP-GLES3.functional.negative_api.buffer.read_pixels_fbo_format_mismatch; crc:808d; dEQP-GLES3.functional.pbo.renderbuffer.rgba32i_clears; dEQP-GLES3.functional.pbo.renderbuffer.rgba32i_triangles; dEQP-GLES3.functional.pbo.renderbuffer.rgba32ui_clears; dEQP-GLES3.functional.pbo.renderbuffer.rgba32ui_triangles
- e24: 33 failing: dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_max.interpolation.lines_wide; dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_max.primitives.lines_wide; dEQP-GLES3.functional.rasterization.fbo.rbo_singlesample.interpolation.lines; dEQP-GLES3.functional.rasterization.fbo.texture_2d.interpolation.lines; dEQP-GLES3.functional.rasterization.interpolation.basic.line_strip; crc:30e6; dEQP-GLES3.functional.rasterization.interpolation.basic.lines; dEQP-GLES3.functional.rasterization.interpolation.projected.lines; crc:c680; dEQP-GLES3.functional.read_pixels.alignment.rgba_int_1; dEQP-GLES3.functional.read_pixels.alignment.rgba_int_2; dEQP-GLES3.functional.read_pixels.alignment.rgba_int_4; dEQP-GLES3.functional.read_pixels.alignment.rgba_int_8; dEQP-GLES3.functional.read_pixels.alignment.rgba_uint_1; dEQP-GLES3.functional.read_pixels.alignment.rgba_uint_2; dEQP-GLES3.functional.read_pixels.alignment.rgba_uint_4; dEQP-GLES3.functional.read_pixels.alignment.rgba_uint_8; dEQP-GLES3.functional.read_pixels.rowlength.rgba_int_17; dEQP-GLES3.functional.read_pixels.rowlength.rgba_int_19; dEQP-GLES3.functional.read_pixels.rowlength.rgba_int_23; dEQP-GLES3.functional.read_pixels.rowlength.rgba_int_29; dEQP-GLES3.functional.read_pixels.rowlength.rgba_uint_17; dEQP-GLES3.functional.read_pixels.rowlength.rgba_uint_19; dEQP-GLES3.functional.read_pixels.rowlength.rgba_uint_23; dEQP-GLES3.functional.read_pixels.rowlength.rgba_uint_29; dEQP-GLES3.functional.read_pixels.skip.rgba_int_0_3; dEQP-GLES3.functional.read_pixels.skip.rgba_int_3_0; dEQP-GLES3.functional.read_pixels.skip.rgba_int_3_3; dEQP-GLES3.functional.read_pixels.skip.rgba_int_3_5; dEQP-GLES3.functional.read_pixels.skip.rgba_uint_0_3; dEQP-GLES3.functional.read_pixels.skip.rgba_uint_3_0; dEQP-GLES3.functional.read_pixels.skip.rgba_uint_3_3; dEQP-GLES3.functional.read_pixels.skip.rgba_uint_3_5
- e25: none named
- e26: none named
- e27: 129 failing: dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.lowp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.mediump_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.mediump_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.mediump_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.mediump_vertex.vec4; crc:8c86; crc:fc61; crc:4794; crc:3773; dEQP-GLES3.functional.shaders.builtin_functions.precision.smoothstep.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.smoothstep.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.smoothstep.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.smoothstep.lowp_vertex.vec4; crc:db49; crc:abae; crc:ab85; crc:db62; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.lowp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.mediump_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.mediump_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.mediump_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.mediump_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.lowp_vertex.vec3,dEQP-GLES3.functional.shaders.conversions.matrix_combine.bvec2_bvec2_to_mat2_fragment; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.lowp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.mediump_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.mediump_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.mediump_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.step.mediump_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.lowp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.mediump_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.mediump_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.mediump_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.mediump_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.lowp_vertex.vec4; crc:e71b; crc:97fc; crc:786d; crc:088a; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_fragment.scalar; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_fragment.vec2; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_vertex.scalar; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_vertex.vec2; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.highp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.lowp_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.lowp_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.lowp_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.lowp_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.mediump_fragment.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.mediump_fragment.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.mediump_vertex.vec3; dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.mediump_vertex.vec4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat2x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat2x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat3x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat3x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat4x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_fragment.mat4x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat2x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat2x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat3x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat3x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat4x2,dEQP-GLES3.functional.shaders.constant_expressions.builtin_functions.common.max_vec4_vertex; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.highp_vertex.mat4x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat2x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat2x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat3x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat3x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat4x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_fragment.mat4x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat2x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat2x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat3x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat3x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat4x2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.lowp_vertex.mat4x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.mediump_fragment.mat2; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.mediump_fragment.mat2x3; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.mediump_fragment.mat2x4; dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.mediump_fragment.mat3; PAGE32-NOT-KIND-10
- e28: none named
- e29: none named
- e30: none named
- e31: none named
- e32: none named
- e33: none named

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: for each row's own boot (not the name pages), the span from the console offset at the
row's `=== e<NN> (` line was searched with the regular expression `recovering the GPU \(|gc_wdog_arm:
(FAILED|feeding bound|proof)|deqp: summary...`, again after every hit, until the row's summary line. The
two recovery strings are those `tools/cts/imx8mp-console-scan.py` counts. The 100 name-page boots were
not searched (the console MCP keeps the last 1 MiB, about four boots); for them `resets=absent` from
`board.sh` is all there is, and on the X2 that field cannot show a recovery (the three-word record has
no reset word).

- **e23: two GPU recoveries**, both in `negative_api.vertex_array`, both after
  `I: gl_fb_target: framebuffer 1 incomplete (status 0x8cd7)`:
  - in `draw_elements_instanced_invalid_program`: `E: fence 399 did not complete in 2000 ms (completed 398)`,
    stall dump `idle: BUSY -> FE SH`, `ring: NOTHING PENDING -- the front end has consumed every submitted
    command and is in its idle loop`, then `recovering the GPU (fence timeout): fences 399..402 abandoned,
    398 already done` and `E: recover: GPU reset and re-initialised (reset 1)`; the case then reported
    `Pass` (with `yakogl/vivante: draw refused (-1)`);
  - in `gen_vertex_arrays`: `E: fence 404 did not complete in 2000 ms (completed 403)`, the same dump
    (`FE SH` busy, nothing pending), `recovering the GPU (fence timeout): fences 404..407 abandoned, 403
    already done`.

  The row finished (`complete=1`) and its record is a normal `DEQP` record; `board.sh` printed
  `resets=absent` because the X2 record cannot carry the count.
- **No other GPU recovery and no watchdog end** in the 18 rows' own boots.

Each row printed the dEQP totals and its summary line; the 18 summary lines agree with the record words
and `results.tsv`:

```
e16 deqp: summary: 465 cases begun, 465 with a result, 0 without   (done: 465 passed, 0 failed, 0 not supported)
e17 deqp: summary: 374 cases begun, 374 with a result, 0 without   (done: 374 passed, 0 failed, 0 not supported)
e18 deqp: summary: 300 cases begun, 300 with a result, 0 without   (done: 180 passed, 72 failed, 48 not supported)
e19 deqp: summary: 312 cases begun, 312 with a result, 0 without   (done: 213 passed, 51 failed, 48 not supported)
e20 deqp: summary: 377 cases begun, 377 with a result, 0 without   (done: 268 passed, 90 failed, 19 not supported)
e21 deqp: summary: 45 cases begun, 45 with a result, 0 without     (done: 45 passed, 0 failed, 0 not supported)
e22 deqp: summary: 58 cases begun, 58 with a result, 0 without     (done: 58 passed, 0 failed, 0 not supported)
e23 deqp: summary: 527 cases begun, 527 with a result, 0 without   (done: 456 passed, 13 failed, 58 not supported)
e24 deqp: summary: 805 cases begun, ...                            (done: 746 passed, 26 failed, 26 not supported, 7 warnings)
e25 deqp: summary: 1080 cases begun, 1080 with a result, 0 without (done: 716 passed, 364 failed, 0 not supported)
e26 deqp: summary: 696 cases begun, 696 with a result, 0 without   (done: 318 passed, 378 failed, 0 not supported)
e27 deqp: summary: 1377 cases begun, 1377 with a result, 0 without (done: 1221 passed, 152 failed, 0 not supported, 4 warnings)
e28 deqp: summary: 826 cases begun, 826 with a result, 0 without   (done: 826 passed, 0 failed, 0 not supported)
e29 deqp: summary: 1224 cases begun, 1224 with a result, 0 without (done: 912 passed, 312 failed, 0 not supported)
e30 deqp: summary: 756 cases begun, 756 with a result, 0 without   (done: 756 passed, 0 failed, 0 not supported)
e31 deqp: summary: 804 cases begun, 804 with a result, 0 without   (done: 804 passed, 0 failed, 0 not supported)
e32 deqp: summary: 1070 cases begun, 1070 with a result, 0 without (done: 1070 passed, 0 failed, 0 not supported)
e33 deqp: summary: 846 cases begun, 846 with a result, 0 without   (done: 846 passed, 0 failed, 0 not supported)
```

(e24's summary line was cut by the read after "805 cas"; its totals block printed 805 cases. Every row
printed `complete=1`.) Every run ended with the image's own reset, so WDOG1 expiring on a hung image is
still not observed on the X2.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since 2026-11-16 (owner's
  rule of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for
  `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed`)
  from a clean worktree of `05769bf2`, with a gles3 stage 1 built in the same session from VK-GL-CTS
  `93bca01`. The stage 1 libraries (`2fff5184`, `7b842c95`) and the table conf (`5b7a6123`) are byte for
  byte those of `rows01-13`, and `zephyr.bin` has the same size (16,593,552 bytes), but its sha256 is
  **`464ea9ed`, not `rows01-13`'s `851891a6`**. Two builds of it from two worktree paths gave the same
  `464ea9ed`, and the image holds no worktree path, so the difference comes from this host's toolchain
  or workspace (rustc 1.99.1, Zephyr `af17c0c8aa2a` here), not from the commit. c1 asks for one commit, not
  one image (recipe, "Campaign commit and image"). The runner and the loader `kexec_zephyr` and
  `snvs_lpgpr` come from the integration tip `c36ea5aa` (`clang -c`, linked with
  `aarch64-zephyr-elf-ld.bfd`; no lld on the host). `board.sh` read the image's build as
  `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1`, `X2_STOP_APPS=1`
  and `RUN_BOUND=800` (`board.sh x2` does not read it), `BOARD_UART` unset. No container was running on
  the board in this session (`containers=0` in every `meta.txt`), so nothing was stopped or started. Each
  wrapper call ran under `timeout` with a host-side guard that would stop it after 900 s without a new
  `=== e` line; the guard never fired. Every call ended with `X2_KEEP_KEY: the persisted
  /root/.ssh/authorized_keys is back as it was`.
- **Order of the calls.** (1) `TREE_ROWS=16-20` with names (rows and pages); (2) `TREE_ROWS=21-25` with
  names, stopped by hand (`kill -TERM` of the wrapper right after the `e25-p0` verdict, so the board was in
  Linux and the key restore ran: `STOPPED by signal at e25`); (3) `TREE_ROWS=26-33 NAMES=0`; (4)
  `TREE_ROWS=27` with names (the row's run was reused, `finished run ..., skipped`, and only its pages ran).
  Why (2) was stopped: e25 has 364 fails, more than the 160 that 40 pages of four names can hold, and
  the recipe ("Pages") leaves such a row at counts; one e25 page also took 249 s (a full rerun of the
  entry), so 40 of them would have taken about 3 h for an incomplete list. The one finished page,
  `e25-p0`, was moved out of the record directory so that e25 stays a counts-only row; its verdict line
  is not in `verdicts.txt`. e26 (378) and e29 (312) are also above 160 and ran with `NAMES=0`.
- **Per entry** (`meta.txt` timeline; wall time from the `=== eNN` line to its `rc=` line, staging and the
  record read included; Linux uptime when the record was read):

  | entry | start (UTC) | ping lost | ssh back | Linux uptime at the read | wall | pages (window) |
  |---|---|---|---|---|---|---|
  | e16 | 15:32:16 | 10 s | 85 s | 24 s | 125 s | - |
  | e17 | 15:34:23 | 10 s | 70 s | 19 s | 77 s | - |
  | e18 | 15:35:42 | 9 s | 39 s | 17 s | 47 s | 18 (15:36-15:51) |
  | e19 | 15:51:41 | 9 s | 40 s | 18 s | 47 s | 13 (15:52-16:02) |
  | e20 | 16:03:27 | 9 s | 40 s | 16 s | 47 s | 23 (16:04-16:23) |
  | e21 | 16:24:12 | 8 s | 24 s | 21 s | 43 s | - |
  | e22 | 16:25:25 | 9 s | 24 s | 16 s | 35 s | - |
  | e23 | 16:26:31 | 8 s | 54 s | 21 s | 67 s | 4 (16:27-16:31) |
  | e24 | 16:32:29 | 9 s | 85 s | 20 s | 92 s | 9 (16:34-16:49) |
  | e25 | 16:50:19 | 9 s | 250 s | 25 s | 260 s | counts only |
  | e26 | 16:59:45 | 9 s | 399 s | 20 s | 406 s | counts only |
  | e27 | 17:07:10 | 9 s | 174 s | 23 s | 185 s | 33 (17:23-19:03) |
  | e28 | 17:10:54 | 10 s | 55 s | 21 s | 72 s | - |
  | e29 | 17:12:42 | 9 s | 70 s | 21 s | 85 s | counts only |
  | e30 | 17:14:42 | 9 s | 70 s | 21 s | 83 s | - |
  | e31 | 17:16:46 | 10 s | 55 s | 21 s | 74 s | - |
  | e32 | 17:18:55 | 8 s | 69 s | 21 s | 87 s | - |
  | e33 | 17:21:03 | 10 s | 70 s | 21 s | 81 s | - |

  The 18 rows took 32 min of wall time over the session; the 100 name pages took about 2 h 45 min (about
  50 s a page for e18-e20, 64 s for e23, 105 s for e24, 3 min for e27). The longest row is e26: 399 s from
  the jump to ssh, so about 380 s in the image, inside the 600 s WDOG1 window with about 220 s to spare.
  No row needs re-splitting. On the Verdin's `9bc82915` slice, e26 stopped early at `precision.reflect`
  with 500 cases begun; here it ran all 696.
- **Names.** e18, e19, e20, e23 and e24 are named in full (e23 has one and e24 two hash-only names,
  `crc:<hex>`, a CRC with no case of the row's filters in `gles3-mustpass.txt`; a CRC that matches two
  cases is written as both, joined by a comma). e27 is named in part: its pages stopped at `e27-p32`,
  whose record is a `DEQP_STATUS` record (kind 11: `case index 144 status 'QualityW'`) instead of a name
  page (kind 10), so the tally writes `PAGE32-NOT-KIND-10` and names 128 of e27's 156 non-Pass cases (116
  by name, 12 `crc:`); the last 28 (fails and the 4 QualityWarnings) are not named. e25, e26 and e29 are
  counts only (above 160).
- **What the counts say.** 11,942 cases begun, 10,274 Pass, 1,458 Fail, 199 NotSupported, 11
  QualityWarning (`other`), 0 without a result. The Verdin's `9bc82915` slice of the same rows is a
  different commit and board and is not compared row by row here.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Console names, 2026-12-13

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP: one crash-route kexec per entry with tools/board.sh x2 (through tools/cts/imx8mp-gles3-board.sh, `NAMES=0`, `X2_PING=ssh X2_KEEP_KEY=1`), the 05769bf2 table image (sha256 `851891a6`, rebuilt byte-identical from 05769bf2 with stage 1 from VK-GL-CTS `93bca01`), the console of each run read through the console lease and cut with `tools/cts/x2-console-split.py`. The count records are unchanged; the page loop is not used, so the page selector's overlapping bit fields (pages 32 and up) do not matter. `eNN.console.txt` runs from the kernel's jump line to the image's own reset line (`I: sample done (-1): resetting the SoC`); the HH:MM:SS stamps are when the split tool ran, not the board's times. `results.tsv` names every failing case of the entry from its console, and `cases.tsv` is regenerated by `tools/cts/slices.py cases` (it lists only the cases of `tools/cts/gles3-mustpass.txt`; a failing case outside that list is named in `results.tsv` and the console only). `board.sh x2` printed `resets=unread` (no `BOARD_UART`); the recoveries were read from the console instead.

Verdict lines (verbatim from tools/board.sh x2; `back_after` is the jump to ssh):

```
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0830,016c02cc,00000000 back_after=251s
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0830,017a013e,00000000 back_after=413s
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,01380390,00000000 back_after=72s
```

| entry | console result | board time (jump to ssh back included) | GPU recoveries in the console | watchdog stop |
|---|---|---|---|---|
| e25 (row 26) | 1080 begun, 716 pass, 364 fail | 4 min 22 s | 0 | none |
| e26 (row 27) | 696 begun, 318 pass, 378 fail | 7 min 0 s | 0 | none |
| e29 (row 30) | 1224 begun, 912 pass, 312 fail | 1 min 19 s | 0 | none |

No `recovering the GPU` or `stall dump` line, no `gc_wdog_arm: FAILED`, `re-init failed` or `deqp: fatal`; each run ended with `deqp: summary: ... 0 without` and the image's own reset.
