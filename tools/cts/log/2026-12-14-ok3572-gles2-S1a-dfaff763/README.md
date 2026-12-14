<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, row T6S1R03 on Zephyr from dfaff763

Part S1a of the dEQP-GLES2 tree on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): row T6S1R03 of
`tools/cts/mali-gles2-tree.txt`, one Zephyr image, started from U-Boot's
prompt by `tools/board.sh ok3572-c` through
`tools/cts/ok3572-deqp-images.sh --run`. Run on 2026-12-14, 23:23:55 to
23:27:15 UTC (host clock).

This is the row that `2026-12-14-ok3572-gles2-S1a-02d37ba7` has no result
for (its image never ran: U-Boot was not stopped on any of three cycles).
The other eleven rows of S1a (T6S1R01, T6S1R02, T6S1R04 to T6S1R12) are in
that slice, from `02d37ba7`, also a commit of `main`; they were not run
again.

## What ran, against what

- Image: commit `dfaff763` (`dfaff7638cd325a25dc88c56010e12e2a4386d1b`),
  `main`'s tip on the run day, with no change on top. Stage 1
  `tools/cts/deps-env.sh --build --board ok3572_c DEQP_WORK` (VK-GL-CTS
  93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> T6S1R03`; the firmware header is
  made by the image's build from the pinned linux-firmware file (sha256
  a27847ea...).
- Build string: the `.built` line ends `build=dfaff7638` and the console
  prints `ok3572_deqp: build dfaff7638`; Zephyr `af17c0c8aa2a`. `zephyr.bin`
  is 13,602,296 bytes (`0xcf8df8`); lifetime 600 s plus WDT0's 22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S1R03 | e51e89d1239257063fd5c46abbd484571fc52d2fda2393be2265cae838109e33 | 7bcde824e90fe8e2a058535e64f00603 |

## The command

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <file: T6S1R03> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/gles2-S1a-dfaff763
```

The farm's serial server held the console bridge's one client, so the
runner took the console from a file and the session agent did the console
steps through the server (`docs/notes/ok3572-c-uboot-route.md`, "When the
farm's serial server holds the bridge"): in one message, the wait for
U-Boot proper's banner (`\nU-Boot v5 (`), three writes of four spaces, the
wait for `Loading Environment`, four writes of two spaces (U-Boot stopped
on the first cycle: `Hit key to stop autoboot('SPACE'):  0`), then `0` at
Forlinx's menu and the row's `typed-lines.txt`, each line's echo matched
before its line ending: `ext4load mmc 0:8 0x60000000
/yakogl/once-T6S1R03-...bin` (`13602296 bytes read in 47 ms`),
`md5sum 0x60000000 0xcf8df8` (`7bcde824...`, the host's md5) and
`go 0x60000000`. The image ended with its PSCI reset and U-Boot booted
Linux with nothing typed; `board.sh` saw ssh from a new boot and removed the
staged file (read back). Nothing was stored in U-Boot's environment and
nothing but `/userdata/yakogl` was written. The power unit
ok3572-c-kvm-power was not used.

## The row

`tools/board.sh`'s verdict line, verbatim:

```
board.sh ok3572-c T6S1R03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=179s uptime=130s
```

and the runner's:

```
ok3572-deqp-images: --run: console: 1 of 1 rows: done 1, reset 0, hang 0, console-lost 0, noboot 0, not run 0
```

seconds = the uptime of the image's last line (`ok3572_c: deqp done: PSCI
SYSTEM_RESET at 19782 ms (20 feeds)`). Counts are the image's own `deqp:
done:` line.

| row | label | Pass | Fail | NotSupported | QualityWarning | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 3 | T6S1R03 | 349 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 19.8 |

The image printed `deqp: summary: 349 cases begun, 349 with a result, 0
without` and `osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no
chunk ... CS stops refused 0`. No not-pass case.

## How the console file was filled

The runner's console file holds, in order:

- the serial server's bytes from the cycle's `U-Boot SPL board init` to the
  image's `OK3572:A2` line (U-Boot's banner, the stop, the menu, the typed
  lines and their answers, `## Starting application`), through
  `tools/console_unescape.py` (`--json --since`, which compares each reply's
  byte count, for the first 8000 bytes; the escaped text for the next 294);
- from `OK3572:B console up` to the image's PSCI line, the image's own copy
  of its console as the board's Linux kept it after the reset
  (`/sys/fs/pstore/console-ramoops-0`, read over ssh before `board.sh`
  ended; `CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE`, the route note's "The
  image's console through pstore") with each LF turned back into CR LF as
  the UART driver sends it. The pstore copy is 76,920 bytes with 1,509 LFs;
  76,920 + 1,509 = 78,429, exactly the serial server's range for the same
  lines (offsets 18,900 to 97,329 of this lease), and the serial server's
  bytes at four places of that range (the end of its first 20,000-byte
  reply, 50,000, 75,000 and the last 229 bytes) were compared with it and
  are equal. This replaced copying 78 KB of serial replies by hand;
- the serial server's `INFO:    system reset......` line, and of the next
  cycle the lines `board.sh`'s scan reads: SPL's banner lines, U-Boot's
  banner and `Starting kernel ...`. The DDR training and U-Boot's other
  lines of that cycle are not in the file.

## Files

- `T6S1R03.console.txt`: the row's console from `## Starting application`
  to the image's last line, redacted by `tools/cts/ok3572-tree-slice.py`.
- `cases.tsv`: `tools/cts/slices.py cases`, from the console.
- `slice.txt`: the slice's header.

## Resets, span

The board rebooted twice, both asked for (Linux's `reboot`, the image's
PSCI reset); no GPU restart, no watchdog reset. `back_after` (179 s) holds
the agent's typing and the copying of the console; the image itself ran
19.8 s.
