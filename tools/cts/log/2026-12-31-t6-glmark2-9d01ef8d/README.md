<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-t6-glmark2-9d01ef8d: glmark2 takes a CPU exception before the first scene

commit: 9d01ef8df32e940ca217e26d62eb6919fafada7d

Plan #634 item t6-mip-run, issue #34069. Run on the NanoPC-T6 (RK3588,
Mali-G610) on 2026-12-31 (UTC).

**Verdict: fault. No scene ran, on two boots of two.** There is no frame time,
CPU time or picture to compare, and neither mipmap path was reached.

## What ran

- Commit, toolchain and runner as in 2026-12-31-t6-gltest-9d01ef8d.
- Build: `cmake -GNinja -S driver/samples/zephyr/glmark2 -DBOARD=nanopc_t6
  -DYAKOGL_WERROR=ON` with `CONFIG_GLMARK2_ARGS` (the six `-b` options in the
  consoles' `glmark2: upstream` line), the arguments of
  2026-12-30-t6-glmark2-df80a61e-cpuarms. No memory or alignment option set by
  hand. Configure printed "YakoGL: Rust target features '-strict-align'".
- sha256 of `zephyr.bin`:
  `7d7d4b4331c628ce05f34aca8b9cd263a205d4e5b337c1b171441b830d2bb88d`

## Verdicts, as the runner printed them (exit 1, no line lost)

```
GM1: result region: read back: t6-memres-decode: slot A seq 45, 3323 bytes, 44 lines, 0 lost
GM1: result: FAIL (glmark2, from the result region): VERDICT glmark2 FAIL (6 of 5); first: missing  expected "glmark2: score {@SC}: {@RAN} scenes ran, 0 failed, {d} unsupported ({d} list entries)"; seen nothing after line 18
GM2: result region: read back: t6-memres-decode: slot B seq 46, 3401 bytes, 45 lines, 0 lost
GM2: result: FAIL (glmark2, from the result region): VERDICT glmark2 FAIL (6 of 5); first: missing  expected "glmark2: score {@SC}: {@RAN} scenes ran, 0 failed, {d} unsupported ({d} list entries)"; seen nothing after line 18
```

GM1: PC alignment fault at `0x80d7ee7d`. GM2: instruction abort at
`0xe543d484`. Both have `lr 0x1012a220`, which is in
`yakogl_gl::gl::egl::borrow_window_buffers`, after the call through the
pointer that `osal::scanout_acquire` returned (`addr2line` and the
disassembly of the built `zephyr.elf`).

## Cause, read from the source

`OSAL_QUERY_CYCLES` (`src/osal/osal_internal.h`) and `OSAL_QUERY_SCANOUT`
(`include/gles_osal.h`) are both 27. The Mali OSAL passes query 27 to
`osal_zephyr_timing_query`, which fills `struct osal_cycles` (the cycle
counter, then its rate; 16 bytes, the size of the scanout ops pair) and returns
0. EGL then calls the counter value as `scanout_acquire`. The AM62P shows the
same crash (2026-12-31-am62p-glmark2-bfd80701). `origin/main` at `64c7782d0`
still has both numbers.

After both boots the board was back in Linux, and Linux's log there has no
panthor fault, reset or timeout line.

## Before, for when a run gets through

The `ua` arm (`uasp` files) of 2026-12-30-t6-glmark2-df80a61e-cpuarms,
`frame` in ms, two boots: terrain 683.754 and 683.910, refract 829.298 and
828.057.
