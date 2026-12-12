<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C gl_test through tools/board.sh ok3572-c (console file), at 1d68a006

The first GL run of an image of ours on the Forlinx OK3572-C (Rockchip
RK3572, Mali-G310, GPU_ID 0xacb41000, variant 1), board issue #27010: after
the probe `tools/probes/ok3572_c/ok3572_gpu` had passed on the same day
(`docs/notes/rk3572-gpu-power.md`, "What the board read"). Run on
2026-12-12, 08:22:39 to 08:26:05 UTC (host clock; the board's clock read
16:24 CST).

## What ran, against what

- Commit: `1d68a006` (`1d68a0061d6e100cb00873601031b3755aa92e9f`), the task branch's
  commit, two commits on top of `0fd2a98df0`, which holds `origin/main` at
  `e35b0bab13cb` and the board's support (not on `origin/main` on the run
  day). The runner prints `build 1d68a0061`, the image
  `ok3572_gl_test: build 1d68a0061`.
- Image: `driver/samples/zephyr/gl_test` for `ok3572_c`,
  `-DYAKOGL_WERROR=ON` (the row of `driver/samples/check.rows`), no source
  or conf change. `zephyr.bin` 5,468,880 bytes, sha256
  `fb9d8a4a0f94c29955b054b3e2d6ad9489160a970c285e058c3b2a4e1618d526`, md5
  `52f488151ab28c781936c89a6ab84cad`; footprint 88,879,104 bytes; lifetime
  300 s (`fed until 300 s of uptime`) plus WDT0's 22.4 s. The firmware is
  the pinned linux-firmware file (sha256 a27847ea...).

## The command

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^gl_test: OK \(rc=0\)' \
    tools/board.sh ok3572-c run <zephyr.bin> records/ok3572-c gl_test-2
```

The farm's serial server held the console bridge's one client, so the
runner took the console from a file
(`docs/notes/ok3572-c-uboot-route.md`, "When the farm's serial server holds
the bridge"). The steps, in order:

1. `board.sh`: the board lease, Linux 6.12.58 up, `/userdata/yakogl = mmc
   0:8 /yakogl (/dev/mmcblk0p8)`, no leftover `once-*.bin`; the image
   staged as `/userdata/yakogl/once-gl_test-2-fb9d8a4a0f94c299-1797063759.bin`
   and read back equal; `sync; reboot`.
2. The session agent, through the serial server: the space key from
   `Loading Environment` (autoboot stopped at Forlinx's menu), `0`, then
   at `=> ` the three lines of `typed-lines.txt`, each in 8-byte chunks
   with its echo compared before the line ending: `ext4load mmc 0:8
   0x60000000 /yakogl/once-...bin` (`5468880 bytes read in 24 ms`),
   `md5sum 0x60000000 0x5372d0` (the host's md5), `go 0x60000000`.
3. The image ran and ended with its PSCI reset; U-Boot booted Linux with
   nothing typed; `board.sh` saw ssh from a new boot, the same kernel, and
   removed the staged file.

Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written.

## Verdict

`tools/board.sh`'s verdict line, verbatim (exit code 0):

```
board.sh ok3572-c gl_test-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=194s uptime=149s
```

The image's last lines: `gl_test: all: 0 of 50 cases failed (50 passed; 0
timed out; ...; 0 skipped ...); precompiled hits 0, compiler runs 555`,
`osal(mali): kicks 166, completed 166; ...`, `osal(mali): restarts 0 ...
tiler OOMs 0 grown, 0 with no chunk ...`, `gl_test: OK (rc=0)`,
`ok3572_c: gl_test done: PSCI SYSTEM_RESET at 5609 ms (5 feeds)`. The image
has no `yk-record` line (`record=absent`).

A run of the same sources built before the commit (build string
`0fd2a98df-dirty`, sha256 37cabe41..., 08:10 to 08:15 UTC) gave the same
lines: the two copies differ in `csg ack 52 us` / `51 us`, `first feed at
1001 ms` / `1000 ms` and the reset at 5598 / 5609 ms. Its verdict line:

```
board.sh ok3572-c gl_test-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=267s uptime=214s
```

## Files

- `console.txt`: the console as the session agent copied it from the
  serial server into the runner's console file, not the whole capture. Of
  the image's 128,984 bytes between the `go` and the reset, these lines
  are left out, each run of them marked `[...]`: the pixel rows
  (`gl_test: px ...`), the texture dumps (`gl_test: NxN texture @...`) and
  the passed per-check lines (`gl_test:   ... ok  [check N]`; no check line
  ended otherwise). Every other line of the image is there, each
  `gl_test: case N <name>: PASS` among them. Outside the image, the boot
  ROM's DDR training and U-Boot's device lines are left out and the menu
  lines are written once. The time stamps are the moment the runner read
  the file (after the run), not the moment a line was printed. The scan's
  `cycles=4` in `INDEX.txt` counts the two `U-Boot SPL` lines the copy
  keeps of each of the two boot cycles.
- `INDEX.txt` (+ `.license`): the runner's record of the run, byte for
  byte.
- `cases.tsv`: `tools/cts/slices.py cases`, from `console.txt`.

## Resets, span

No GPU restart (`restarts 0`), no watchdog reset: the board rebooted twice
in the run, both asked for (Linux's `reboot`, the image's PSCI reset).
`back_after` 194 s is from the reboot to ssh from the new boot and holds
the agent's typing and copying; the image itself ran 5.6 s.
