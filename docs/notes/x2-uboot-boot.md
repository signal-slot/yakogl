<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: booting Zephyr from the eMMC through Atmark's U-Boot

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `dead0002`, `52bf7388`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The Armadillo-X2's U-Boot route, from Atmark's U-Boot
2020.04-at30 source and a read-only board survey: the load commands and file
systems, where Linux stages the file (`mmc 2:5`), the environment and
`fw_setenv`, the `go` address, how a one-boot hook sits beside ABOS's
`bootcount`, `upgrade_available` and rollback, the 10 s watchdog, and the
display state that U-Boot leaves.

Plan #424, issue #23138, item A. This note covers what Atmark's U-Boot
2020.04-at30 offers a one-boot hook on the Armadillo-X2. The hook is the
Verdin iMX8M Plus form of `docs/standalone-boot.md` (`BOARD_BOOT=uboot-mmc`,
`tools/uboot-netboot-lib.sh`). This is the support gate's condition 1 for
the X2: Zephyr booted from the board's own storage.

**Status: the one boot has run** (2026-12-08, "The first session" below:
by hand at the prompt, then `probe` and `run` through the runner); the
defaults (`default <image> N`, `forever`) have not. The facts come from three
places:

- Atmark's source, read on the host.
- A read-only Linux survey of the board (plan #424 item x2-uboot-board-survey,
  2026-12-01, ABOS 3.24, U-Boot `2020.04-at30` per `strings /dev/mmcblk2boot0`).
  The survey wrote nothing, did not reboot, and found `fw_printenv` identical
  before and after.
- The first session at the prompt and through the runner (plan #424 item
  x2-uboot-first-boot, 2026-12-08), measured on the X2, described in
  "The first session" below. Its run directory stayed on the lent task
  machine; no slice of it is in `tools/cts/log/`.

The direct BL33 route (`docs/notes/x2-direct-boot.md`) is a separate plan and
is not touched here. Neither the boot loader in the boot partitions nor
swupdate is written. The only write is to the U-Boot environment, which the
owner allowed on 2026-12-01.

## Sources

- `imx-boot-2020.04-at30.tar.gz` from
  <https://download.atmark-techno.com/armadillo-x2/bootloader/>, sha256
  `de8c353e1a0d2ab55adaf8ae7a06e1a350976022ef7a329308aae2498f66d26c`
  (28,882,152 bytes, fetched 2026-12-01). The prebuilt
  `imx-boot_armadillo_x2_2020.04-at30` that ABOS runs is the one in
  `docs/notes/x2-direct-boot.md`.
- Paths below are relative to the tarball's `imx-boot-2020.04-at30/`. `U/` is
  `uboot-imx/`, `ATF/` is `imx-atf/`. Line numbers are those of this tarball.
- The tarball's `U-Boot` is configured by `U/configs/x2_defconfig` with
  `U/include/configs/armadillo_x2.h` (`U/board/atmark-techno/armadillo_x2/Kconfig:30-31`).
  A Kconfig symbol not set in the defconfig takes its default from
  `U/cmd/Kconfig` and friends. The resolved `.config` was not generated;
  each default below is read from its Kconfig entry.
- "Survey" means the Linux survey above: `lsblk`, `findmnt`,
  `/etc/fw_env.config`, `fw_printenv`, `/proc/iomem`, `/proc/cmdline`.

## Answers

| Question | Answer | Source |
|---|---|---|
| `go` | yes | `CMD_GO` default y (`U/cmd/Kconfig`, `config CMD_GO`), not unset in the defconfig; `U/cmd/boot.c:24-46` |
| `booti`, `bootm` | yes (not used: see "Load address") | `CMD_BOOTI` and `CMD_BOOTM` default y; ABOS's own `mmcboot` uses both (`U/include/configs/armadillo_x2.h:136-148`) |
| `ext4load`, `ext4ls`, `ext4write` | yes | `U/configs/x2_defconfig:66-67` (`CMD_EXT4`, `CMD_EXT4_WRITE`); `U/cmd/ext4.c:68-92` |
| `fatload` | yes | `x2_defconfig:68` (`CMD_FAT`) |
| btrfs | yes, read-only, through the generic `load` and `ls`. There is no `btrload`; `btrsubvol` lists subvolumes | `x2_defconfig:64,69` (`CMD_BTRFS`, `CMD_FS_GENERIC`); `U/cmd/btrfs.c:23-27`; `U/fs/fs.c:261-268`; ABOS's `loadimage` reads `boot/Image` from the btrfs rootfs with `load` (`armadillo_x2.h:94-96`) |
| btrfs: compression | zlib, LZO and zstd are all decoded | `U/fs/btrfs/compression.c:199-207`; `U/fs/btrfs/Kconfig` (`FS_BTRFS` selects `LZO` and `ZSTD`) |
| btrfs: subvolumes | a path that meets a subvolume crosses into it. The path root is the file system's **default subvolume**, or the top level (id 5) if none is set | `U/fs/btrfs/inode.c:259-301`; `U/fs/btrfs/disk-io.c:862-874` |
| `saveenv`, `setexpr`, `test`, `echo`, `run`, `source` | yes | defaults y in `U/cmd/Kconfig`; `HUSH_PARSER` at `x2_defconfig:47`; ABOS's env uses `setexpr` and nested `if` (`armadillo_x2.h:158-160, 161-179`) |
| `dcache`, `icache` | yes | `x2_defconfig:62` (`CMD_CACHE`) |
| `md5sum`, `hash` | no | `CMD_MD5SUM` default n, `CMD_HASH` not set |
| `wdt` command | no (`CMD_WDT` not set); the watchdog driver is on | `x2_defconfig:138-140` |
| Console | UART2 (`ttymxc1`), 115200; prompt `u-boot=> `; `bootdelay=2` | `armadillo_x2.h:79, 291`; `x2_defconfig:48`; survey `fw_printenv` |
| Typed line length | at most 2048 characters (`CONFIG_SYS_CBSIZE`) | `armadillo_x2.h:295` |

### Where a file survives a reboot and U-Boot can read it

From the survey (`lsblk`, `findmnt`): the eMMC is `mmcblk2`, U-Boot's
`mmc 2` (`mmcdev=2` in the env; `CONFIG_SYS_MMC_ENV_DEV 2`, `armadillo_x2.h:275`).

| Linux path | Device and file system | FSROOT | U-Boot name | Size |
|---|---|---|---|---|
| `/var/tmp` | `mmcblk2p5` (GPT `app`) btrfs, `compress=zstd:3`, `subvol=/tmp` (id 256) | `/tmp` | `mmc 2:5`, path `/tmp/<file>` | 9 GiB partition |
| `/var/app/volumes` | `mmcblk2p5` btrfs, `subvol=/volumes` (id 258) | `/volumes` | `mmc 2:5`, path `/volumes/<file>` | the same |
| `/var/log` | `mmcblk2p3` (GPT `logs`) ext4 | `/` | `mmc 2:3`, path `/<file>` | 50 MiB, shared with ABOS's logs |
| `/` | an overlay on tmpfs (`/live/overlay_upper`) | | gone at reboot | |
| `/boot` | not a mount point. The kernel is in the active rootfs `mmcblk2p2` (btrfs, mounted read-only) | | `mmc 2:2` | read-only |

Everything else in the root file system is lost at reboot, so the Verdin's
`/var/yakogl` and `/boot/yakogl` have no X2 counterpart.

**The choice: `/var/tmp/yakogl/<file>`, read by
`load mmc 2:5 <addr> /tmp/yakogl/<file>`.** It has room for any image (X2
dEQP images are about 11 MB, the i.MX8MP's up to 16.7 MB:
`docs/es3/board-recipe-imx8mp.md`), it is the scratch area ABOS keeps across
reboots, and U-Boot's btrfs reads it (table above). Three points about it:

- **The path only holds if p5 has no default subvolume set.** Linux mounts
  the subvolumes by name (`subvol=/tmp`), which says nothing about the
  default. U-Boot starts from the default subvolume, so check at the first
  prompt session: `ls mmc 2:5 /` must list `tmp` and `volumes`. If it does
  not, the default is set, and the path is relative to that subvolume.
- **The file is zstd-compressed on the disk.** U-Boot decodes it, but that
  costs CPU time inside the 10 s watchdog budget ("The watchdog" below). The
  runner can write the file uncompressed: `chattr +m` on the empty file
  before the write (btrfs's no-compress flag). That takes the decompression
  off U-Boot's path.
- **`yako_mmc` in `tools/uboot-netboot-lib.sh` runs `ext4load`.** btrfs
  needs `load` (the generic command; it also reads ext4). The runner item
  makes the load command a per-board value instead of copying the string.

**Fallback: `/var/log/yakogl/<file>`,
`ext4load mmc 2:3 <addr> /yakogl/<file>`.** This is the Verdin's exact
`yako_mmc` with `NB_MMC=2:3`. The partition is ABOS's log partition and only
50 MiB, so the runner's "twice the image free" check decides whether it can
be used. Neither the GP partition `mmcblk2gp1` (vfat, `/var/at-log`) nor a
raw eMMC range is needed.

As on the Verdin, `board.sh` reads the location with `findmnt -T` (device,
FSROOT) and refuses unless the device is `/dev/mmcblk2p5` with FSROOT `/tmp`
(or `/dev/mmcblk2p3` for the fallback). Linux writes the file, runs `sync`
(this commits the btrfs transaction U-Boot reads), drops the page cache,
checks the file by sha256, and reboots through `reboot`, which unmounts.

### How the environment is stored and written from Linux

- **Where:** in the eMMC boot partition that is currently active. Two
  redundant copies of 8 KiB sit at 0x3FE000 and 0x3FA000:
  - `CONFIG_ENV_SIZE=0x2000`, `ENV_OFFSET=0x3FE000`, `ENV_OFFSET_REDUND=0x3FA000`
    and `SYS_REDUNDAND_ENVIRONMENT` (`x2_defconfig:13-14, 24, 75-76`).
  - The hardware partition follows the eMMC's `PARTITION_CONFIG` boot
    partition, not a fixed one: `mmc_get_env_part()` at
    `U/board/atmark-techno/armadillo_x2/board.c:68-77`. It overrides
    `CONFIG_SYS_MMC_ENV_PART 1` at `armadillo_x2.h:276`.
  - The survey's `/etc/fw_env.config`:

    ```
    /dev/mmcblk2boot1 0x3fe000 0x2000
    /dev/mmcblk2boot1 0x3fa000 0x2000
    ```

    This matches `PARTITION_CONFIG: 0x10` (boot1 active) in
    `docs/notes/x2-direct-boot.md`.
  - After an ABOS boot-loader update flips the active partition, the
    environment moves with it. So the runner reads `/etc/fw_env.config`
    every time and never names `mmcblk2boot1` itself.
- **Writing from Linux:** `fw_setenv` (and `fw_printenv`), configured by
  `/etc/fw_env.config`. Like `saveenv`, it writes the copy that is not
  current and switches the flag, so a cut write leaves the other copy valid.
  `fw_printenv` on the board says "Environment OK, copy 1".
- **This is not rewriting the boot loader.** The at30 image is 3,466,992
  bytes (0x34E7F0, `docs/notes/x2-direct-boot.md`) and ends below 0x3FA000.
  An env write touches only 0x3FA000-0x3FBFFF or 0x3FE000-0x3FFFFF. No byte
  of SPL, TF-A, OP-TEE or U-Boot changes, and `PARTITION_CONFIG` is not
  written. ABOS itself writes the same area at every boot while an update is
  pending (`bootcount_env.c`, below) and in `rollback`.
- **No write filter:** `CONFIG_ENV_WRITEABLE_LIST` (default n, `U/env/Kconfig:626-633`)
  is not set, so `yako_*` variables load like any other. The
  `CFG_ENV_FLAGS_LIST_STATIC` at `armadillo_x2.h:229-255` applies only when
  that option is set.
- **Room:** the survey's environment is about 4.4 KB. The Verdin hook adds
  about 1.5 KB: `yako_hook`, `yako_dflt`, `yako_mmc`, `yako_net` and
  `yako_bootcmd_prev`, the saved copy of `bootcmd`. The total is under the
  8 KiB copy, but the runner should check it after its write.

### Boot count, `upgrade_available`, `altbootcmd` and rollback

**The boot count is the env variable `bootcount`, not LPGPR0.**

- **The counter.** `CONFIG_BOOTCOUNT_LIMIT=y`, `CONFIG_BOOTCOUNT_ENV=y`,
  `CONFIG_BOOTCOUNT_BOOTLIMIT=3` (`x2_defconfig:20, 82-83`).
  `U/drivers/bootcount/bootcount_env.c:10-28` reads and stores `bootcount`
  only while `upgrade_available` is non-zero. While it is 0, the load
  returns 0 and the store does nothing.
- **When it counts.** At every boot, `bootdelay_process()` calls
  `bootcount_inc()` (`U/common/autoboot.c:331`). That stores the count plus
  one (an env save while `upgrade_available` is set) and also sets
  `bootcount` in the RAM environment, always (`U/include/bootcount.h:122-137`).
- **When it fires.** If the count is above `bootlimit`, U-Boot runs
  `altbootcmd` instead of `bootcmd` (`bootcount.h:105-120`,
  `autoboot.c:372-375`). `altbootcmd` logs and runs `rollback`
  (`armadillo_x2.h:180-183`). With `upgrade_available` > 0, `rollback`
  switches the boot partition (`rollback_mmc`: `mmc partconf 2 0 ${fallback} 0`)
  or the rootfs (`rollback_other`), then resets. With 0, it logs "Rollback
  target is not ready, refusing to rollback" and resets. In both cases it
  first clears `bootcount` and saves the env (`armadillo_x2.h:150-179`).
- **The board's values.** The compiled-in default is `upgrade_available=1`
  (`armadillo_x2.h:149`), but the board's stored env has
  `upgrade_available=0`, `bootlimit=3` and no `bootcount` (survey). ABOS
  sets 1 while an update is on trial and 0 once the update is accepted. So
  as long as no update is pending, the count does not run and nothing can
  trigger a rollback.
- **LPGPR0.** U-Boot's POST code keeps its boot-mode word there:
  - `CONFIG_POST` and `CONFIG_SYS_POST_WORD_ADDR 0x30370090` (SNVS LPGPR0 by
    its alias) at `armadillo_x2.h:14-18`.
  - `post_bootmode_init()` writes `0xDEAD0000 | POST_NORMAL` = `0xdead0002`
    at each boot (`U/post/post.c:24, 96-122`). This is the `dead0002` that
    earlier notes read and called "U-Boot's boot count".
  - The record rule stays as it is: the image keeps its record in
    LPGPR1..3 and never writes LPGPR0. A word with `POST_POWERTEST` (0x08)
    or `POST_SLOWTEST` (0x04) set would change what POST does at the next
    boot.

**How the one-boot hook must sit in this, so that it never starts ABOS's
rollback:**

1. **It goes in front of ABOS's `bootcmd`**, as on the Verdin:
   `bootcmd = run yako_hook; <ABOS's bootcmd>`. `altbootcmd`, `rollback`,
   `bootlimit` and `upgrade_available` stay as they are. If `altbootcmd`
   runs (count over the limit), the hook does not run at all, because the
   hook lives only in `bootcmd`.
2. **The hook acts only while `upgrade_available` is 0.** With an update on
   trial, a hooked boot that ends in the image's watchdog reset would be an
   "unfinished boot" for ABOS. Three in a row would roll the update back.
   - So with `test "${upgrade_available}" = 0` false (this includes unset),
     the hook clears `yako_once`, saves, prints
     `yakogl-netboot: upgrade pending, booting Linux` and falls through to
     ABOS's `bootcmd`.
   - The runner refuses to arm in the same case (`fw_printenv -n upgrade_available`
     must print `0`).
3. **Before its `saveenv`, the hook runs `setenv bootcount`**, the same step
   `rollback` takes at `armadillo_x2.h:162`.
   - Why: `bootcount_inc()` has already put `bootcount=1` into the RAM
     environment (`bootcount.h:136`), and the hook's `saveenv` would write it
     to the eMMC.
   - Harmless while `upgrade_available=0`, since the count is not read then.
     But a stale `bootcount=1` would count against the next update's trial.
     Deleting it leaves the stored env as ABOS had it.
4. **The rest is the Verdin's hook:** clear `yako_once` and save *before*
   the load; on any failed load, fall through to ABOS's `bootcmd`.
   `yako_default_left` stays the hook's own count, 1 to 9.
   `default <image> N` needs the same `upgrade_available=0` check at every
   boot, which point 2 already gives.
5. **Nothing writes LPGPR0, the boot partitions' first 0x3FA000 bytes,
   `PARTITION_CONFIG` or `mmc partconf`.**

A sketch of the X2 strings. The runner item writes the real ones in
`tools/uboot-netboot-lib.sh`. Each value is one line in the env; `<LOAD>` is
`load mmc 2:5` (or `ext4load mmc 2:3` for the fallback).

```
bootcmd   = run yako_hook; <ABOS's bootcmd>
yako_hook = if test -n "${yako_once}"; then
              echo yakogl-netboot: once=${yako_once}; setenv yako_once;
              if test "${upgrade_available}" = 0; then setenv bootcount;
                if saveenv; then echo yakogl-netboot: cleared; run yako_${yako_src};
                else echo yakogl-netboot: saveenv failed, booting Linux; fi;
              else echo yakogl-netboot: upgrade pending, booting Linux; saveenv; fi;
            fi;
            if test -n "${yako_default}"; then
              if test "${upgrade_available}" = 0; then run yako_dflt; fi; fi
yako_mmc  = if <LOAD> ${yako_addr} ${yako_file}; then
              echo yakogl-netboot: go ${yako_addr}; dcache off; icache off; go ${yako_addr};
            fi; echo yakogl-netboot: mmc load failed, booting Linux
```

`yako_dflt` is the Verdin's. Inside it, `setenv bootcount` goes before each
`saveenv`, for the same reason as point 3.

### Load address for `go`

**`go 0x60000000`, the file loaded straight to 0x60000000.** This is the
kexec variant's link address, the same as the Verdin iMX8M Plus. No copy is
needed.

- **U-Boot's DRAM banks.** With OP-TEE, bank 0 runs from 0x40000000 up to
  OP-TEE's base and bank 1 from OP-TEE's end to the end of DRAM
  (`U/arch/arm/mach-imx/imx8m/soc.c:256-296`). OP-TEE is at 0x56000000 with
  32 MiB (`BL32_BASE`/`BL32_SIZE`, `docs/notes/x2-direct-boot.md`). So bank 0
  is 0x40000000-0x55FFFFFF and bank 1 is 0x58000000-0xBFFFFFFF on the
  2 GiB board (`PHYS_SDRAM_SIZE`, `armadillo_x2.h:283-285`). Linux's
  `/proc/iomem` shows the same two System RAM ranges (survey).
- **U-Boot's own memory** sits in bank 0, below 0x55000000:
  - Its RAM top is OP-TEE's base minus 16 MiB for the M7's vrings
    (`board.c:1307-1315`).
  - It relocates under that with a 32 MiB `malloc` area (`CONFIG_SYS_MALLOC_LEN`,
    `armadillo_x2.h:280`). The survey's `fdtcontroladdr=52bf7388` and the
    iomem "reserved" range 0x52BBE000-0x52BD1FFF are that relocated copy.
  - Its load buffers are also in bank 0: `loadaddr=0x40480000`
    (`armadillo_x2.h:258`), `fdt_addr=0x45000000` and
    `overlay_addr=0x45020000` (`armadillo_x2.h:80-82`).
- **0x60000000 to 0x6FFFFFFF is free.** Linux reserves it as
  `crashkernel=256M@0x60000000` from the command line (survey `/proc/iomem`,
  `optargs`); it is not a device-tree reservation. U-Boot uses none of it.
- **U-Boot's overlap check passes.** A file load checks the target against
  the LMB map (`U/fs/fs.c:462-487`). That map reserves from U-Boot's stack
  to the end of the bank holding it (`U/arch/arm/lib/bootm.c:51-82`), which
  is bank 0. A load to 0x60000000 in bank 1 is accepted. The image must stay
  under 0x70000000, the window of the DTS's `zephyr,sram`, which the
  runner's `LOAD_END` already checks.
- **Avoid:** OP-TEE (0x56000000, 32 MiB; never mapped by the image) and the
  GPU carve-out at 0x80000000. Neither is in the window.
- **Why `go`, not `booti`.** `booti` would move the image (`text_offset` 0)
  to the start of DRAM ("What the image does on a `go` entry" in
  `docs/standalone-boot.md`). `go` jumps with x0 = 0 and x1 = argv
  (`U/cmd/boot.c:16-22`); Zephyr ignores both. `dcache off; icache off`
  before it leaves the MMU and caches off, as on the Verdin.

### The watchdog

U-Boot starts WDOG1 with a **10 s** timeout, not the Verdin's 60 s
(`CONFIG_WATCHDOG_TIMEOUT_MSECS=10000`, `CONFIG_IMX_WATCHDOG`, `CONFIG_WDT`
at `x2_defconfig:138-140`). The control DT has `fsl,ext-reset-output`
(`U/arch/arm/dts/armadillo_x2.dts:304-307`), so `WCR_WDT` is set
(`U/drivers/watchdog/imx_watchdog.c:60-83`). The image's arming
(`gc_wdog_arm.c`) keeps the running bits and sets 60 s. The expected `WCR`
is 0x13bf found and 0x77bf after arming (x2-uboot-image-entry's reading).

The X2's new limit is this: from U-Boot's last service of the watchdog to
the image's arming at `PRE_KERNEL_1` must take under 10 s. That window
holds the file load, `go` and the BSS clear with the caches off. The first
boot session records U-Boot's `<n> bytes read in <t> ms` line and the
`WCR` the image found. If the limit is missed, the board comes back to
Linux with "reset cause: watchdog" and no WDOG breadcrumb. This is safe,
but it is not a result.

### The display under U-Boot

**U-Boot at30 shows nothing and leaves the HDMI side powered off.**

- No video driver: `x2_defconfig` sets no `VIDEO`, `DM_VIDEO` or
  `SPLASH_SCREEN`. The splash and logo block of `armadillo_x2.h:350-360` is
  under `#ifdef CONFIG_DM_VIDEO`, so it is not built.
- The board code powers MEDIAMIX ("dispmix") and the MIPI PHY domain only
  (`board.c:1167-1169`, through TF-A's GPC SIP call).
- TF-A starts with every domain off, HDMIMIX and the HDMI PHY included
  (`ATF/plat/imx/imx8m/imx8mp/gpc.c:64-95`).
- So at `go`, LCDIF3 (0x32FC6000, inside HDMIMIX), the PVI, the DW-HDMI
  controller and the HDMI PHY are unpowered and unclocked.

What follows for the image:

- **It cannot adopt the display** as it adopts Linux's under kexec
  (`yakogl,imx8mp-lcdif-adopt`, `docs/notes/x2-lcdif-1080.md`). There is no
  running LCDIF3 to adopt.
- **It must not read LCDIF3 at all** before HDMIMIX is up. A read of a
  powered-down domain stalls the core until the watchdog resets it; that was
  the Verdin's step C failure on MEDIAMIX.
- **The check must look at HDMIMIX.** `lcdif_unreachable` (`media.rs`)
  checks MEDIAMIX, and MEDIAMIX *is* on under U-Boot, so that check would
  wrongly pass. The decision comes from the GPC's HDMIMIX state (plan item
  x2-display-auto).
- **The picture in this boot form comes from cold** (`driver/docs/x2-hdmi-cold.md`:
  HDMIMIX, LCDIF3, PVI, DW-HDMI and PHY brought up by the image; written and
  host-tested, never run). This is plan item x2-uboot-display.
- **Until then, build the first U-Boot `gl_test` without the adopt display**
  (`CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n`, as `armadillo_x2_direct.conf`
  does). The dEQP image already has the display off.

Seen at the prompt on 2026-12-08: `md.l 0x32fc6000` (LCDIF3) is a
synchronous external abort (`esr 0x96000210`) and U-Boot resets itself, so
LCDIF3 does not answer under U-Boot. The HDMI TX block control at
0x32FC0000 does answer (0), and the CCM roots and gate of the HDMI block read
as enabled (HDMI_APB 0x11000000, HDMI_AXI and HDMI_REF_266M 0x10000000,
CCGR95 3), so neither of those tells the image whether LCDIF3 can be read.
`PU_PWRHSK` read 0x5867ffff and `PU_PGC_SW_PUP_REQ` 0. The decision for the
image stays the GPC's HDMIMIX state (plan item x2-display-auto); until it is
there, no image that starts from U-Boot may carry the adopt display.

## What the first session checks

Answered on 2026-12-08 ("The first session" below); kept as the list the
session followed, in the order of item C:

1. `ls mmc 2:5 /` lists `tmp` and `volumes`, so p5 has no default subvolume.
   Then `load mmc 2:5 0x60000000 /tmp/yakogl/<file>` reads the staged file
   (`<n> bytes read`, with n equal to the file's size).
2. The time of that load, and the `WCR` the image finds, inside 10 s.
3. `go 0x60000000` after `dcache off; icache off` starts the image. Its
   watchdog reset brings ABOS back, `fw_printenv` shows no `yako_once` and
   no `bootcount`, and `upgrade_available` is still 0.
4. LPGPR0 reads `dead0002` after the run, and LPGPR1..3 hold the record.

## The first session (2026-12-08)

Plan #424 item x2-uboot-first-boot, measured on the Armadillo-X2 (ABOS 3.24,
U-Boot 2020.04-at30). The image was gl_test for `armadillo_x2/mimx8ml8/a53`
from origin/main with the adopt display off
(`-DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n`, "The display under U-Boot"), the
watchdog marker in it, case 0 selected through LPGPR2. The run directory stayed on the lent task
machine; no slice of it reached `tools/cts/log/`.

**By hand at the prompt.** The file was staged as `/var/tmp/yakogl/<file>`
(`chattr +C` on the empty file, then written, sha256 read back), LPGPR1..3
cleared (LPGPR0 written back as read), ABOS rebooted from Linux and the
autoboot stopped at the prompt. Then, in order:

1. `ls mmc 2:5 /` lists `tmp`, `volumes`, `boot_0`, `boot_1` and
   `containers_storage`: p5 has no default subvolume, and `/tmp/yakogl/<file>`
   is the path. `load mmc 2:5 0x60000000 /tmp/yakogl/<file>` read the whole
   file (2.9 MB) in under 70 ms; the runner's copy, written without
   `chattr +C`, loaded in the same time. The 10 s budget is not near.
2. `dcache off; icache off; go 0x60000000` started the image: its console
   lines on UART2, the GPU brought up, the case passed, and the image reset
   the SoC at its end. U-Boot then printed `reset cause: watchdog` and
   `log_wdt_reset() reset by wdt`, and booted ABOS with no key sent. The
   `WCR` the image found is not on the console (the arm prints before the
   console is up, as under kexec-dev).
3. After the return `fw_printenv` was identical to the backup taken before
   the session, LPGPR0 still read `dead0002` and LPGPR1..3 held the image's
   record. Nothing was saved at the prompt. `crc32` is not a command of this
   U-Boot ("Unknown command"), so the read-back is the byte count `load`
   prints.

**Through the runner** (`BOARD_BOOT=uboot-mmc tools/board.sh x2`, with
`X2_KEEP_KEY=1`): `install` (env saved, UNDO printed), `probe`, `run` with
the same image, `nodefault`, `uninstall`. The hook printed
`yakogl-netboot: once=<token>`, `Saving Environment to MMC... OK` and
`yakogl-netboot: cleared`, then for the probe `mmc load failed, booting Linux`
(nothing staged, by design) and for the run the load, `go`, the same image
output and the same watchdog reset. After each cycle `yako_once` and
`bootcount` were absent and `upgrade_available` 0. After `uninstall` every
variable equalled the backup taken before the session; only libubootenv's
active copy had changed (the redundant env's flag, as at every write).

**What the session changed in the runner:**

- **ABOS's `fw_printenv` writes "Environment OK, copy N" on stdout**, before
  the values and with `-n` too (libubootenv; Toradex's `fw_printenv` does
  not). `install`'s UNDO line came out with that text in every value, and
  `uninstall` would have written `bootcmd` with that line first, a boot
  command U-Boot cannot run. `board.sh` now runs every X2 board command that
  names `fw_printenv` with a board-side `fw_printenv` that drops that first
  line and keeps the exit status; `tools/board_selftest.sh` runs `uninstall`
  against a fake board that prints the line.
- **busybox `df` has no `--output`**: the free-space read of the staging
  directory is `df -P -B1 <dir> | awk 'NR == 2 { print $4 }'` on every board.
- **A lent task machine loses its ssh key at the first reboot.** connected
  writes that key only into the live `/root/.ssh/authorized_keys`, which is
  on the tmpfs overlay; after a reboot ssh answers `Permission denied
  (publickey)` while the board sits at its login. `X2_KEEP_KEY=1` now applies
  to `uboot-mmc` as to kexec-dev (`driver/docs/x2-ssh-key.md`): the key is
  persisted before the arm and the persisted copy put back once ssh returns.
  Without it the runner waits out `RUN_BOUND` and reports NEEDS-PERSON with
  the board fine. A hand session needs the same before its reboot.

**What a hand session needs to know:**

- **Stopping the autoboot.** U-Boot prints `Hold key pressed for tests: t
  (fast) / T (slow)` at the `DRAM:` line: POST's memory test, so never send
  `t` or `T`. A key sent at the `MMC:` line is lost, and one sent after `Hit
  any key to stop autoboot` from a slow client misses the 2 s countdown. What
  worked: wait for `Loading Environment`, then send a space, twice more right
  after; the prompt came at the countdown's end. Clear the extra spaces with
  Ctrl-C. `tools/x2_uboot_console.py` sends a space every `KEY_PERIOD`; the
  farm's serial lease holds the bridge's one client, so that tool cannot
  connect while the lease is open.
- **The console under the lease.** The lease's console is the only client of
  the bridge, so `BOARD_UART` stays unset for the runner and the console is
  copied from the lease into the run directory by hand.
- **`/var/tmp` is emptied at every boot** (ABOS's bootmisc). U-Boot reads the
  staged file before Linux starts, so the one-shot works; a file staged for a
  hand session is gone after any boot that did not stop at the prompt, so
  stage it again before the next try. `/tmp` goes too (the record tool is
  copied again after each boot).
- **`chattr +m` does not exist** in busybox; `chattr +C` on the empty file
  does (`lsattr` shows `C`). On btrfs, no-COW also turns off compression. The
  runner does not set it, and its copy loaded as fast.
- **LCDIF3 at the prompt aborts** ("The display under U-Boot"). A read-only
  session must not `md` 0x32FC6000; U-Boot resets itself and the board boots
  ABOS, which ends the session without its `boot`.
