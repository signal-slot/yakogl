<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-x2-gltest-ebdd2464-ab

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #304 item x2-gltest-ab: gl_test cases 3 (depth) and 44 (es3hdr) with
gc_tiled_rt off, then on, in one boot (docs/notes/gc-tiled-wire.md,
"Console-green (X2, one-boot A/B images)"). It replaces the written stop
`2026-12-11-x2-gltest-36e658e4-ab`, which never ran.

- commit: ebdd2464 (ebdd2464c1c97e3319e5a8eaf9cd9b9e673c2ff7), the origin/main tip.
- How the image was built: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 0 -DCONFIG_GL_TEST_GC_TILED_RT_AB=y -DCONFIG_GC_GL_TEST_SWEEP_LISTS=3,44`
  (the sweep image, prj_sweep.conf, first case 0; the script adds
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`). image sha256 `1b34880e426bf2cbf3fe8c69d6c60db3028e71f595b249ac9119da563d9955e8`,
  `GC_BUILD_STAMP=2026-12-13T21:56:46Z`, Zephyr `af17c0c8aa2a`.
- The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit). NETBOOT_NO_WATCHDOG was not set.
- Run with `SEL=512 X2_KEEP_KEY=1 X2_CONSOLE_LOG=<file> tools/board.sh x2 run`
  (kexec-dev, BOARD_HOST and X2_TOOLS from the environment). SEL=512 is
  selector 0x200 + 0: the list "3,44". The lease's ssh key was persisted for
  the reset and the persisted authorized_keys was put back after the return
  (meta.txt: `key_restore=persisted copy back after the return`). Nothing
  else was written to the board; the staged files in /tmp were removed.
- console.txt is the console of the run (target:x2-console, read only: no
  character was sent). It runs from the image's first line through U-Boot
  to `Starting kernel ...` after the reset. It was put together from the
  console bridge's reads; the image part's length matches the bridge's byte
  offsets exactly. CR LF became LF, the byte the reset garbled is shown as
  U+FFFD, and U-Boot's autoboot backspaces are left out. board.sh's own
  console file got no lines (`console=X2_CONSOLE_LOG: 0 lines`): the run
  ended before the file was written.
- cases.tsv has one row per case and arm, `gl_test.<n>.<name> gc_tiled_rt=off|on`,
  from the `gc_gl_test: CASE <n> arm=...` lines. This is a development run, not a row.

## Verdict line (tools/board.sh, verbatim)

- `board.sh x2 gltest-ab-ebdd2464 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,1000ff00 back_after=28s (kexec-dev: a development run, never a row)`

## Per case and arm (console)

- `I: gc_gl_test: CASE 3 arm=off PASS` (11 of 11 checks ok)
- `I: gc_gl_test: CASE 44 arm=off PASS` (7 of 7 checks ok)
- `I: gc_gl_test: AB arm=off: 2 of 2 passed`
- `I: gc_gl_test: CASE 3 arm=on PASS` (11 of 11 checks ok)
- `I: gc_gl_test: CASE 44 arm=on PASS` (7 of 7 checks ok)
- `I: gc_gl_test: AB arm=on: 2 of 2 passed`
- `gl_test: all: 0 of 4 cases failed (4 passed; 0 timed out ...)`, `I: gc_gl_test: PASS`

The pixel values each check read are the same in both arms (console.txt).

## Console-green, for both arms

- (a) One boot ran one image; the arms were switched by
  `I: gc_gl_test: gc_tiled_rt=1 (arm on)` after the off arm's last case.
- (b) The record is whole: both `AB arm=` lines, `4 of 4 cases passed`,
  GPU resets 0 (the SWEEP counters record: lost work 0, GPU resets 0,
  fence timeouts 0), and the record words agree with the verdict line
  (`yk-record: 594b07ff 00000000 1000ff00`).
- (c) The board came back in Linux: `I: resetting the SoC`, U-Boot's
  `reset cause: watchdog`, then Linux; ssh back after 28 s.
- (d) The verdict line above is quoted as board.sh printed it.
