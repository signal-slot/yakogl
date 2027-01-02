<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test at 7ea663fb, after the last derived copy is deleted

commit: 7ea663fb0377cb9c3474428ead22c1bef4e25f27 (on origin/main)

**Measured on the Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin
iMX8M Plus (same SoC and GPU), off the farm. Plan #583, item x2-after-gltest, issue #24. The commit is the one of
`2027-01-01-x2-gles3-7ea663fb-noderived`. It contains `45780c267`, so case 177 has its second depth sampling pass.

## What ran

One boot per image, 2027-01-02 (the host's clock, 00:42 to 01:09 UTC). All were built from a clean worktree of the
commit: nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a, Zephyr SDK 1.0.1, board
`armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, no 4x option. The sweeps are
`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh sweep<first> <first>` (which skips 25, 26 and 39); the default
image is `west build` of `driver/samples/zephyr/gl_test`. Each passed `tools/x2-image-preflight.py`.

| image | cases | SEL | zephyr.bin bytes | sha256 |
|---|---|---|---|---|
| gt-default | the sample's own default list | none | 3375880 | `44e81f86039d95f4fb3c9ebf904c91d992e5301228209d373316ae615bdd434d` |
| gt-sweep0 | 0-47 | 256 | 3375888 | `18964259cf9f480d9d63542ab578f3252337d9192ae97670a0e5cc422b7061dd` |
| gt-sweep48 | 48-95 | 256 | 3375888 | `867de752fe10f67560f10ce18e1fa356018b319033d095f2de2be36f5e4c40c4` |
| gt-sweep96 | 96-143 | 256 | 3375888 | `f3dfe1bd68f653e1b7e8e73bde7fab87031ba64006e36b1aaae352367fce361a` |
| gt-sweep144 | 144-191 | 256 | 3375888 | `3fb0ae6f4c132ebe5c38d8aec4ab68002523c493e363324e5e4d9905bc579eb0` |
| gt-sweep192 | 192-239 | 256 | 3375888 | `fd54759e31936b2be7065686e42a1d8b210835460f13d84400251601078d7026` |
| gt-sweep240 | 240-287 | 256 | 3375888 | `80d5273647ce160a6e57dd56fa0fbe4f828715830ce129223e42a5a2c37a4f44` |

`SEL=<selector> X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=... BOARD_HOST=... BOARD_UART=rfc2217://... tools/board.sh x2 run
<image> records/x2 <name>`: kexec-dev, development runs. `kexec_zephyr` and `snvs_lpgpr` were built from the same
commit with clang and the nightly toolchain's `ld.lld`. The console was captured by board.sh from the leased serial
bridge. Each `*.console.txt` runs from the crash jump to U-Boot's `reset cause:` line; the time column, control bytes
and `yk-record:` lines are removed. `cases.tsv` is written by `python3 -I tools/cts/slices.py cases`.

## Verdict lines

```
board.sh x2 gt-default-7ea663fb rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,ffff0107,ffff0031 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep0-7ea663fb rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep48-7ea663fb rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0fffff00 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep96-7ea663fb rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,6413ff00 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep144-7ea663fb rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ffffff00 back_after=68s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep192-7ea663fb rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ffefff00 back_after=150s (kexec-dev: a development run, never a row)
board.sh x2 gt-sweep240-7ea663fb rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=18 record=594b07ff,00121212,0142ff00 back_after=388s (kexec-dev: a development run, never a row)
```

`bad_record` on the default image is the runner's reading of the CASE record's status field, as in earlier X2 slices.
A sweep's own "N of M cases failed" line counts each `no case N` number in its range as a failure; `cases.tsv` lists
only real cases.

## Case 177

```
gl_test:   zonly: programs linked       = 0x00000003  want 0x00000003  ok  [check 1]
gl_test:   zonly: error after setup     = 0x00000000  want 0x00000000  ok  [check 2]
gl_test:   zonly: status                = 0x00008cd5  want 0x00008cd5  ok  [check 3]
gl_test:   zonly: error after the draw  = 0x00000000  want 0x00000000  ok  [check 4]
gl_test:   zonly: error after sampling  = 0x00000000  want 0x00000000  ok  [check 5]
gl_test:   zonly: pass 1 top            (32, 4) = 0xff0000b8  want 0xff0000b7  ok  [check 6]
gl_test:   zonly: pass 1 left           ( 4,32) = 0xff000049  want 0xff000048  ok  [check 7]
gl_test:   zonly: pass 1 bottom         (32,59) = 0xff00004b  want 0xff00004a  ok  [check 8]
gl_test:   zonly: pass 1 right          (59,32) = 0xff0000b6  want 0xff0000b5  ok  [check 9]
gl_test:   zonly: pass 2 target         = 0x00008cd5  want 0x00008cd5  ok  [check 10]
gl_test:   zonly: pass 2 top            (32, 4) = 0xff000043  want 0xff000044  ok  [check 11]
gl_test:   zonly: pass 2 left           ( 4,32) = 0xff00007b  want 0xff00007c  ok  [check 12]
gl_test:   zonly: pass 2 bottom         (32,59) = 0xff00007a  want 0xff00007b  ok  [check 13]
gl_test:   zonly: pass 2 right          (59,32) = 0xff000044  want 0xff000045  ok  [check 14]
gl_test: case 177 zonly: PASS
```

Both passes are right: the second pass sampled the redrawn depth texture, not the first ramp.

## Cases that failed

None of these has a result in an earlier X2 gl_test slice, so this record cannot say when they began to fail.

- 216 mipchains: `glGenerateMipmap` raises GL error 0x502, and the four points read 0xff000000.
- 218 shadowcmp: the `GEQUAL linear` points are mostly wrong (0x00 or 0xff where a filtered value is wanted).
- 241 es3_precision_int and 242 es3_precision_uint: results read 0, with fence timeouts and GPU recovery. All the
  `recovering the GPU` lines of this record are in these two cases (gt-sweep240).
- 250 miplevels: GL error 0x502 after the read-backs; the console also gives the per-level differences.
- 277 imgdepth: the x and y depth ramps read wrong values.

## Against the earlier X2 slices

Compared case by case with the newest earlier X2 gl_test slice that has each case, default builds first. The only
cases whose status differs are 214 splitkick and 223 msaarbo: they passed in `2027-01-01-x2-gltest-768f4318-msaa`,
a 4x build, and are skipped here because this build has no 4x options. Every other case with an earlier result has
the same status. Many cases from 51 up have no earlier X2 result in any slice, most of 240-287 among them.
