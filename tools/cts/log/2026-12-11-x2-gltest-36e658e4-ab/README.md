<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-x2-gltest-36e658e4-ab: written stop, gl_test A/B not run

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP. Board session of plan #304/#355 item x2-session-a2.

- commit: 36e658e4c7cd2d54bb6d6398d60c44f0e8211d9f, the origin/main tip.
- How the image was built: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh ab-gltest 0 -DCONFIG_GL_TEST_GC_TILED_RT_AB=y -DCONFIG_GC_GL_TEST_SWEEP_LISTS=3,44`, from a worktree of that commit with its own zephyr-modules.sh. The image carries `gc_wdog_arm: armed` (checked with grep -aF) and has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`.
- The run it was built for: `SEL=512`, the list "3,44". Both cases would have run with gc_tiled_rt off, then on, in one boot. Case 169 cannot share this image, because it is outside the sweep range 0-47; it needs a first-case-144 image.

## Why it did not run

The session ran out of jumps. Its one jump ran the tip's one-boot A/B glmark2 image
(slice `2026-12-11-x2-glmark2-36e658e4-ab`). That run ended with this verdict line:

- `board.sh x2 gm-ab rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`

The console shows that the board was not hung. The image printed both arms. Then the
console has `board: resetting the SoC`, U-Boot's `reset cause: watchdog`, and Linux
up to `armadillo login:`, well inside the runner's 1500 s. After that reset ssh from
the lent task machine answered `Permission denied (publickey,...)`. The lease key
lived in the board's tmpfs `/root/.ssh`, so it was gone. tools/board.sh needs ssh to
stage an image, so no second jump could be made in this lease. The session rules
forbid persisting the key (`X2_KEEP_KEY`) or retrying.

There are no record words: the run had no ssh after the reset, so board.sh read no
SNVS record (`record=absent`). The board does **not** need a person. It is at the
Linux login prompt, and a new lease (where connected installs the lease key again)
can make the jump.

This is a written stop for this image, measured on the Armadillo-X2. It has no result.

