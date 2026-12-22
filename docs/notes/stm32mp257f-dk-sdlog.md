<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK SD console channel: the image's printk ring on raw card sectors

The STM32MP257F-DK's console-free result channel: why it exists (no serial
console or reset reachable from the task machines, and a warm reset that
loses DDR), what the image writes and where on the boot microSD, what the
runner checks and writes around a run, the guards that keep both off every
other byte of the card, and the states a run can come back in.

Issue #1281, plan #548. Image side: `driver/zephyr/lib/board/stm32mp2/sdlog_mp2.c`
(commit 9d05dd608). Runner side: `tools/board-stm32mp2.sh` with `MP2_SDLOG=1`
and `tools/probes/stm32mp257f_dk/sdlog/gpt_range.py` (commit 34e601606). This
note is the design those two rely on; the header of the runner is the
reference for its exact lines. It carries no board address, host name or
console path, and no result of any run.

## 1. Why it exists

A DK session needs the image's console text. The task machines reach the DK
by ssh only: its serial console and its reset device are not on them, and the
KVM is away. So a run is blind: the image runs, resets the board through PSCI
`SYSTEM_RESET`, and U-Boot boots Linux again.

The earlier blind channel, `MP2_RAMLOG=1`, mirrors every printk character
into a RAM ring (`driver/zephyr/lib/board/common/ramlog.c`) for the host to
read back from DDR after the reset. On the DK the warm reset does not keep
DDR, so that ring never came back. The card does survive the reset, so the
image copies the ring there itself, just before the reset, and the runner
reads it back from Linux.

The channel is opt-in on both sides. With the options off, no image contains
the writer and no run changes.

## 2. The image side

Kconfig (`driver/zephyr/lib/board/stm32mp2/Kconfig`):

| symbol | meaning |
|---|---|
| `CONFIG_YAKOGL_RAMLOG` | the ring itself; the channel depends on it |
| `CONFIG_YAKOGL_RAMLOG_ADDR`, `CONFIG_YAKOGL_RAMLOG_SIZE` | where the ring lies in RAM and its bytes, header included |
| `CONFIG_YAKOGL_STM32MP2_SDLOG` | off by default; compiles `sdlog_mp2.c` |
| `CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR` | first 512-byte card sector of the copy; default 10485760 (2048-aligned), range 34 and up |

`mp2_reset_to_linux()` calls `mp2_sdlog_flush()` after its "PSCI SYSTEM_RESET
at" line and before the SMC. The fatal error handler and the lifetime timer
end in the same function, so a fault or a lifetime reset also leaves the
text. A hang that reaches none of them leaves nothing: see section 6.

The writer drives SDMMC1 (the microSD) only, polled, with interrupts locked,
over the controller's internal DMA, command for command as U-Boot's
`stm32_sdmmc2.c` does. It reuses what U-Boot left (clock, pins, supplies,
power and clock registers, the selected card in the transfer state) and sends
only commands that need no RCA (CMD17, CMD18, CMD25, CMD12), so the card is
not initialised again. Every wait is bounded (100 ms a response, 3 s a
transfer or busy, 8 s the whole flush), and it runs once per boot.

## 3. The sector layout

From sector `S` = `CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR`, the card holds
`CONFIG_YAKOGL_RAMLOG_SIZE` bytes rounded up to whole 512-byte sectors: the
ring exactly as it lies in RAM. There is no second format.

- Bytes 0 to 31 of the range are the ring header of eight little-endian
  `u32`: magic 0x474C4B59, version 1, ring size (the region minus 32), head
  (total bytes ever written), seq, flags (bit 0 = wrapped), two reserved
  words. The ring data follows; byte `i` of the stream is `data[i % size]`.
- `ramlog/ramlog_decode.py` reads the bytes unchanged, as it reads a ring
  dumped from DDR. The channel adds no framing of its own.
- The range lies in the unpartitioned sectors between the card's last
  partition and its backup GPT (the default is inside the free range
  measured on the DK's 124735488-sector card: after sector 10065886, before
  the backup GPT at 124735455). Neither the image nor the runner relies on
  that measurement: both check the card's GPT at each use (section 4).

Write order: the image writes the whole ring, reads the first sector back,
prints "mp2: sdlog wrote <n> sectors at <s>", and then writes again the
sectors that line itself changed, the header's sector last. So the line is
the last text on the card, and the header, whose magic marks the ring as
present, is written after the data it describes.

## 4. Safety guards

Both sides refuse by the same rule before a write; the image has no
Zephyr in the check (`mp2_sdlog_gpt_header`, `mp2_sdlog_gpt_range`), so it is
tested on synthetic GPTs on the host (`host/sdlog_gpt_test.sh`), and the
runner's copy, `gpt_range.py`, is tested by the runner's selftest.

- **SD only.** The image's controller is SDMMC1, the microSD in ST's device
  tree; the eMMC is SDMMC2 and its address is not in the writer. The runner's
  card is the disk `/boot` is mounted from, with `/sys/block/<disk>/device/type`
  equal to `SD` (an eMMC says `MMC`).
- **No fixed device name.** The runner never assumes `mmcblk0` or `mmcblk1`;
  the node follows from `/boot` in each boot. Right before every read or
  write of the range it asks the board again: the whole-disk node is a block
  device, its type is SD, `/boot` is still mounted from the resolved bootfs,
  and the disk size is the one from `/sys/block/<disk>/size`.
- **GPT free range.** Nothing is written unless the card's first 34 sectors
  (protective MBR, primary GPT header, 128 entries) check: signature,
  revision, header CRC32 and entry-array CRC32, the backup header on the
  card's last sector (runner), the range inside the usable LBAs (so in
  neither the primary nor the backup GPT, and on the card), and overlapping
  no partition entry, an unused entry's bytes included in the CRC. An entry
  size or count the check does not read, an entry that ends before it starts,
  or a wrapping or empty range is a refusal, not a guess.
- **One runner write.** The runner's only write is blanking the range's first
  sector (512 zero bytes by `dd`, read back with the page cache dropped and
  compared on the host), before the arm and again after the read. It is free
  space, so there is nothing to undo, and the runner's `dev_guard` (partitions
  of the SD disk only) is for the environment and bootfs; this sector is
  guarded by the GPT check instead.
- **Blank before arm.** A blank first sector has no magic, so a ring an
  earlier run left on the card is never read as this run's. If the blank does
  not read back, the run stops (rc 5) before the arm.
- **No other state.** No U-Boot variable changes (the arm is the ordinary
  one), nothing of the channel is on bootfs or in the environment, and
  `disarm` and `uninstall` are unchanged. `MP2_SDLOG=1` is refused with
  `MP2_RAMLOG=1` and for `probe` (rc 2).

The runner finds the interface in the image's Zephyr `.config`, as
`MP2_RAMLOG` does (beside the image, or `MP2_RAMLOG_CONFIG`): it must exist,
be no older than the image, and say `CONFIG_YAKOGL_RAMLOG=y` and
`CONFIG_YAKOGL_STM32MP2_SDLOG=y`; sector and size come from it (the Kconfig
default sector when the line is absent). A run whose image was built without
the options cannot be started by mistake.

## 5. Failure states

The image prints one of two lines at the end: "mp2: sdlog refused: <why>"
(the card's GPT or the range did not check; nothing was written) or "mp2:
sdlog wrote <n> sectors at <s>". A controller error or timeout leaves the
card as it was, or the header sector blank, and the reset still follows.

The runner records `sdlog=` in the run's meta:

| state | meaning |
|---|---|
| `ok` | the ring decoded; `sdlog_lost=<n>` when it wrapped |
| `missing` | the first sector is still blank (the image wrote nothing), or the read failed (`sdlog_read=failed`) |
| `no_ring` | something else is there: no magic or version |
| `truncated` | the ring's header claims more than the range holds |
| `refused` | the card or the range was refused after the reboot; nothing read, nothing written (`sdlog_refused=` says why) |

A refusal before the arm is `REFUSED:` with rc 3, before any change.

The bytes themselves are not kept (`sdlog_sha256` only); the decoded text is
`ramlog.txt` and, blind, `console.txt` with `console_source=sdlog`. With a
console, the console stays the verdict's and the ring is kept beside it.

Row eligibility, for a blind run: it is a row (the verdict line says
`console=sdlog`) only when all of these hold: `sdlog=ok`, the ring did not
wrap (no bytes lost: the whole console from the image's first line), and the
text has the image's end line (the layer's "mp2: <why>: PSCI SYSTEM_RESET at
<n> ms", which a lifetime or fatal-error reset is too, and their verdicts say
so). Anything else is `row_eligible=no` and the line says `blind`. A blind run
with no text back is `verdict=returned` (rc 0), `boot_verdict=unknown`,
`result=none`, with `sdlog=<state>` at the end of the line. A ring too small
for the whole console is therefore not a row: the ring is sized for the
longest shard (`CONFIG_YAKOGL_RAMLOG_SIZE`), not for the average one.

After the read the first sector is blanked again (`sdlog_blank_after=ok|failed`);
a failure is a warning only, since the next run blanks before its arm anyway.

## 6. Limits

- The channel needs the card and Linux to come back. An image that hangs
  without reaching the reset, the fatal handler or the lifetime timer leaves
  the sectors blank (`missing`), and without a reset device nothing returns
  the board to Linux by itself; that is a separate question.
- Nothing is verified on the card by the image after the last sector write
  beyond the header sector's read-back.
- The transfer sequence is built from U-Boot's driver; a board run of it is
  the sdlog trial's, not this note's.
