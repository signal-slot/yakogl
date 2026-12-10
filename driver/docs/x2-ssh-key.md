<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: the runner's ssh key across the reset

## Why the key was lost

Armadillo Base OS mounts `/` as an overlay over a tmpfs (upper layer in
`/live/overlay_upper`, the persisted root file system under it, visible at
`/live/rootfs`). `/root`, `/etc` and `/tmp` start each boot as the persisted
copy; whatever was written to them since is gone after a reset. `/var/log`
and `/var/app/volumes` are on the eMMC and stay. `/var/tmp` is on the eMMC
too, but OpenRC's bootmisc empties it at every boot (`clean_tmp_dirs` in
`/etc/conf.d/bootmisc`): nothing the runner needs after the reset can wait
there.

The farm nodes' keys are in the persisted `/root/.ssh/authorized_keys`. A
lent task machine's key is not: connected writes it into the live file when
the lease starts, so it sits in the tmpfs. Every kexec-dev run ends with the
image resetting the SoC; Linux boots again with the persisted file, the task
machine's ssh is refused (`Permission denied (publickey)`), and
`tools/board.sh x2` waits out `X2_WAIT_BACK_MAX` and ends `verdict=not_back`.
A second run (gl_test after glmark2) cannot start. Nothing in board.sh's
steps was skipped: the key was simply never on persistent storage.

## The fix: `X2_KEEP_KEY=1`

```sh
X2_KEEP_KEY=1 BOARD_HOST=root@<x2> X2_TOOLS=<dir of kexec_zephyr, snvs_lpgpr> \
  tools/board.sh x2 run <image> records/x2 <name>
```

Just before the jump (after the image is staged and read back) the runner:

1. compares the live and the persisted `authorized_keys`
   (`grep -cvxF -f`); when every live line is persisted already it changes
   nothing (`key_keep=` in meta.txt says so) — a farm node's run;
2. otherwise prints one `UNDO (board, as root): ...` line, copies the
   persisted file to `/var/log/yakogl-authorized_keys.persisted` (eMMC),
   keeps a base64 copy on the host, and runs `persist_file /root/.ssh/authorized_keys`, checked with `cmp`;
3. after the reset, once ssh is back, writes the host's copy back with
   `persist_file` (the live file keeps the lease key for the rest of the
   lease), checks its sha256 against the one read before, and removes the
   kept copy (`key_restore=` in meta.txt).

A loader refusal restores at once. A run that does not come back leaves the
lease key persisted (that is what lets the next turn reach the board) and
`key_restore=` names the UNDO line; run it on the board as root to put the
persisted file back by hand. Nothing else is persisted, and `/etc`, sshd's
configuration and the boot loader are never touched. Unset or `0`: nothing
is persisted, the run behaves as before.

`tools/cts/imx8mp-gles3-board.sh` has the same knob for whole dEQP trees; it
keeps the copy for the whole tree, board.sh for one run.

`BOARD_BOOT=uboot-mmc` (the one-shot through Atmark's U-Boot,
`docs/notes/x2-uboot-boot.md`) reboots Armadillo Base OS and loses the key
the same way. `X2_KEEP_KEY=1` does the same three steps there: the keep just
before the arm's env write, the restore once ssh answers from the new boot,
and an exit before the reboot puts the persisted copy back at once. A hand
session at the U-Boot prompt does steps 2 and 3 by hand around its reboots.

## If the key is lost anyway

The board stays at `armadillo login:` on UART2 (target:x2-console); it does
not need a person. Ask connected to install the farm's keys again (its
"Install keys", `install_resource_keys` for the resource), or run from a farm
node whose key is persisted. Never type a password on the console.
