<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at bfd80701: CPU exception before the first scene

## What ran

Commit `bfd807016902683d67552de40dc0effed8b46b81` (origin/main), the board-common-am62p
stage, `tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256
`7a199dd3feea4912d491106041f9f10de40d9ba1eb147a82f3d8eb448bf89f81`,
`YAKOGL_SAMPLE_TREE=bfd807016 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GM rc=4 verdict=no_record boot=uboot-mmc row boot_verdict=done result=none resets=absent record=absent back_after=56s

## What happened

glmark2 printed its header and window size, the backend initialised, and the
CPU took an instruction abort (`ELR = FAR = 0x2358b420`, unmapped). `lr`
resolves (`addr2line` on the image's `zephyr.elf`) to the call of
`scanout_acquire` in `yakogl_core::osal::scanout_acquire`
(src/core/osal/mod.rs:814), inlined into `borrow_window_buffers`
(src/gl/egl.rs:1395). The board reset and returned to Linux.

## Cause (read from the source, not tried with a fix)

Two query ids are both 27: `OSAL_QUERY_CYCLES` (src/osal/osal_internal.h,
cf566dc9a) and `OSAL_QUERY_SCANOUT` (include/gles_osal.h, fa95ec21b).
`z_query` (src/osal/zephyr.c) hands id 27 to the timing query.
`struct osal_scanout_ops` is 16 bytes, so the counter query accepts the
buffer, writes the cycle counter and its rate into it and returns 0. EGL
then calls the counter value as `scanout_acquire`.
