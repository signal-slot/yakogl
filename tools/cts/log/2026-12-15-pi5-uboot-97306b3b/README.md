# Pi 5 standalone boot (one-shot tryboot) at 97306b3b: not booted

Plan #379 item pi5-standalone-run, the retry of pi5-standalone-board (slice
of 2026-12-13, not merged), which left the board in a boot-loader loop for
about 29.6 h. Board: Raspberry Pi 5 Model B Rev 1.1 (BCM2712 D0), boot loader
2025/06/13. Issue #7 (ROADMAP stage 5).

**Verdict: not booted.** The one-shot layout of `tools/rpi5/boot-partition.sh`
(rpi5-tryboot-fix, 30e8cd0f5) needs a separate FAT partition (number 3 by
default) and an `autoboot.txt` on partition 1. This card has no such
partition and no free space for one (`board-state.txt`: partition 2 ends at
the card's last sector). The only other route on this card is the boot
loader's ramdisk (`tryboot.txt` with `boot_ramdisk=1` and the FAT image as
`tryboot.img` on partition 1). That route is the one that hung in the last
session. No `reboot "0 tryboot"` was issued; the board stayed on its normal
Linux and answers ssh.

## What was built (host)

- Commit `97306b3b` (`97306b3bafdab4ffd845bd0290680ba8a55490a0`, main,
  contains 30e8cd0f5).
- Image: `tools/probes/rpi_5/rpi5_wdog` (arms the BCM2712 PM watchdog first),
  `west build -p always -b rpi_5 -d <dir> tools/probes/rpi_5/rpi5_wdog -- -DYAKOGL_WERROR=ON`,
  Zephyr SDK 1.0.1; `zephyr.bin` sha256
  `3b99fc167385052e5b65fea34f11165011453f0015378ce20ce38ce58dd47daf`.
- Partition: `tools/rpi5/boot-partition.sh --fetch <dir> --kernel yakogl-default.bin --out <dir> <zephyr.bin>`
  (no `--fat`: mtools is not installed on the build host, and no image was
  going to be staged). It wrote `config.txt` (sha256
  `e7081118bb977e292164d0994bffe0a35aa49156688feb447d34dc3c25314874`), with
  `kernel=yakogl-default.bin`, `enable_uart=1` and `uart_2ndstage=1` under
  `[tryboot]` only; the image; `bcm2712-rpi-5-b.dtb` (sha256 as
  `tools/rpi5/firmware.pin`); and `autoboot.txt` with `tryboot_a_b=1`,
  `boot_partition=1` under `[all]` and `boot_partition=3` under `[tryboot]`.
- `boot-partition.sh --check config.txt autoboot.txt`: "one-shot: the test
  partition 3 only under [tryboot], the default is partition 1", exit 0.

## Why the board step was not run

1. **No partition 3.** `autoboot.txt` would send the tryboot to a partition
   that does not exist. Making one means shrinking the Linux root file system
   of the only Pi 5 card. That is a destructive change that needs a person,
   so it was not done.
2. **A failed tryboot is not one-shot on this boot loader.** The last
   session's console (2026-12-13, pi5-standalone-board) read:
   `TRYBOOT`, `Read tryboot.txt`, `Loading tryboot.img ...`,
   `[sdcard] tryboot.img not found`, `Error 6 loading tryboot.img`,
   `Boot mode: USB-MSD (04) order f`, `Boot mode: RESTART (0f) order 0`,
   `Restart 0 max -1`, and then the same again and again. The RESTART boot mode
   keeps the tryboot flag, and `MAX_RESTARTS` is unset (-1, retry forever).
   Any failure before an image starts (a missing partition or file, a
   ramdisk the loader rejects, a `config.txt` it does not read under
   `[tryboot]`) therefore loops until someone power-cycles the board. The
   image's watchdog can only help once the image has started. The
   rpi5-tryboot-fix layout falls back to Linux only after a reset or a
   power-on. It does not cover this loop.
3. With no remote power, no reset line on the console and nobody confirmed at
   the board, the 15-minute limit per step cannot be enforced after the reboot.
   A loop would hold the board until a person came, as it did for 29.6 h.

## What was done on the board

Read-only checks (`board-state.txt`), then the leftovers of the last session
were removed: `/boot/firmware/tryboot.txt` (`boot_ramdisk=1`) and
`/boot/firmware/boot.img`. While they were there, any manual
`reboot "0 tryboot"` would have looped the boot loader (it looks for
`tryboot.img`). `config.txt` is unchanged (the stock file); the tryboot flag
reads 0; `get_throttled` 0x0.

## Verdict lines

    console: rpi5 login:
    ssh: up, /proc/device-tree/chosen/bootloader/tryboot = 00 00 00 00
    standalone tryboot: not run (no partition 3; failed-tryboot loop, MAX_RESTARTS -1)

The NanoKVM showed tty1 with `Debian GNU/Linux 13 rpi5 tty1` and the login
prompt (confirmation only). The screenshot is not kept, because it shows the
board's network address.

## What a retry needs (one of)

- A person at the board for the session, who can power-cycle it.
- `MAX_RESTARTS=1` in the EEPROM config (`rpi-eeprom-config --edit`). After
  one RESTART the loader then does a watchdog reset (the Raspberry Pi boot
  loader documentation's description of `MAX_RESTARTS`; not measured on this
  board). A watchdog reset
  boots `config.txt` (measured 2026-11-19 with `rpi5_wdog`). This is a
  permanent change to the board's boot loader, for the owner to decide.
- A card with a spare FAT partition for the test partition (partition 3),
  written by a person on a host.
