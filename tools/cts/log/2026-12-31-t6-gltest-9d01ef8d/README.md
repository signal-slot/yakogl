<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-t6-gltest-9d01ef8d: gl_test on the landed defaults

commit: 9d01ef8df32e940ca217e26d62eb6919fafada7d

Plan #634 item t6-mip-run, issue #34069. Run on the NanoPC-T6 (RK3588,
Mali-G610) on 2026-12-31 (UTC).

**Verdict: pass, no GPU fault or reset, no lost line.**

## What ran

- Commit: `9d01ef8d`, the tip of `origin/main` when the images were built.
  It contains mip-load, mali-mipmap, t6-pins-short and `f36c92bee`.
  Clean checkout, nothing on top.
- Toolchain: rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src
  (`RUSTUP_TOOLCHAIN=nightly`), Zephyr af17c0c8, Zephyr SDK 1.0.1.
- Build: `cmake -GNinja -S driver/samples/zephyr/gl_test -DBOARD=nanopc_t6
  -DYAKOGL_WERROR=ON` with the west workspace's modules, after
  `driver/tools/mkmalifw.sh`; no option set by hand. Configure printed
  "YakoGL: Rust target features '-strict-align'". The C code is
  size-optimised (the sample's default).
- Run: `T6_CPU_KHZ=1800000 driver/tools/kexec-zephyr/nanopc-t6.sh <image> --go`,
  `T6_UART` unset, `KEXEC_ZEPHYR` and `MMIO_RD` built with the board's gcc.
- sha256 of `zephyr.bin`:
  `b188cc4a5c99268a555cbfa7dfb6150a97fe3f9d62142a0f845a471941c4c375`

## Verdicts, as the runner printed them (exit 0)

```
result region: read back: t6-memres-decode: slot B seq 2168, 118879 bytes, 2167 lines, 0 lost
result: PASS (gl_test, from the result region): VERDICT gl_test PASS, no line lost
```

## Against the uasp arm of 2026-12-30-t6-gltest-df80a61e-cpuarms

The same 50 cases pass. The checked values and pixel rows are equal. Besides
addresses, the build stamp and the new pins lines, these differ: `unipad` 500
draws 23 ms then, 22 ms now; compiler runs 390 then, 394 now; kicks 166 then,
167 now; pages 2730 then, 2735 now. That arm was built speed-optimised and
this one is not, so it is not a before and after of one change. The console
has no mipmap chain line of either kind.
