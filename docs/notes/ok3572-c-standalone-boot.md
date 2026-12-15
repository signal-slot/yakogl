<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C: a standalone boot route for yakogl images (proposal for the owner's approval)

A proposal, not an action: nothing here was done on the board, and no route
below is approved. It lays out the routes by which a yakogl image could start
on the OK3572-C without the Linux staging step, what each writes and where,
which of the owner's limits of 2026-12-12 it breaks, how it is undone, and
the one decision asked of the owner. Facts come from
`docs/notes/ok3572-c-uboot-route.md` (route), `docs/notes/ok3572-c-board-reads.md`
(B1, U-Boot's prompt reads) and `docs/notes/pre-study-ok3572-c.md` (sections 1,
6 and 7); what those notes do not show is marked **unknown**.

## What "standalone" means here

Today `tools/board.sh ok3572-c run` boots the board's Linux, which stages the
image on `/userdata`; the runner then stops U-Boot's autoboot over the console,
loads the file with `ext4load mmc 0:8`, compares its md5 and types `go`
(`ok3572-c-uboot-route.md`, "The typed steps"). Standalone means the image
starts from the board's boot chain by itself, with no Linux boot beforehand
to stage it and no typed console session to start it. It does not mean the
image runs without U-Boot: the chain is the boot ROM, the idbloader, a FIT
with BL31, OP-TEE and U-Boot "v5", then the boot FIT (pre-study section 1),
and all of it is Rockchip's closed or vendor code. What the image may
rely on is unchanged: entry at EL2 with MMU and caches on (`ok3572-c-uboot-route.md`,
"The state `go` enters the image in"). The pre-study's own item 3 (section 7)
adds the SCMI/SMC calls to ATF for the GPU clock and power and a console,
which are independent of the route chosen.

## The limits of 2026-12-12

(L1) write only to `/userdata`; (L2) no `saveenv`; (L3) every path ends in
`go` or `reset` (`ok3572-c-uboot-route.md`, "What must hold"). The
pre-study (section 6) adds that the board's description forbids flashing the
eMMC or changing the boot configuration without the owner's say.

## Candidate routes

### R0. Today's one-shot (the baseline, inside all limits)

Writes: the staged image to `/userdata` (`/yakogl/<file>`), removed by
`board.sh` afterwards. Nothing else. Not standalone: a Linux boot and a typed
console session precede every run. Listed so the others can be compared.

### R1. A boot script or environment that starts the image

Two forms, with different writes:

- **R1a, U-Boot environment (`saveenv`)**: `bootcmd` (today
  `boot_android ${devtype} ${devnum};boot_fit;bootflow scan -bl;`, B1) is
  changed to `ext4load mmc 0:8 0x60000000 /yakogl/<file>; go 0x60000000`
  before the stock commands. Writes the environment block (B1's banner:
  `Loading Environment from ENV_BLK`; where that block lives on the eMMC is
  **unknown**: not read). Breaks L2 outright, and L1 (the block is not on
  `/userdata`).
- **R1b, a boot script on `/userdata` found by the existing `bootflow scan
  -bl`**: the default `bootcmd` already ends in `bootflow scan -bl`, which
  may find a script or extlinux entry on a scanned partition. Read at the
  prompt on 2026-12-15 (farm resources ok3572-c, ok3572-c-console and
  ok3572-c-kvm-power; list commands only, no `-b`, ended in `reset`):
  the order is `boot_android` first, then `boot_fit`, and the stock autoboot
  never reaches the scan: every autoboot of the session printed `No valid
  android hdr`, `Android boot failed, error -1.`, then `## Booting FIT
  Image` and `Starting kernel`. `bootmeth list` gives `extlinux`, `script`,
  `pxe` (and `vbe_simple` global); `bootdev list` gives 7 bootdevs, the eMMC
  `mmc@2a010000.bootdev` among them; `bootdev hunt -l` gives the hunters
  `mmc` (prio 2), `scsi` (4), `usb` (5) and `ethernet` (6). `bootflow scan
  -l` scanned `mmc@2a090000.bootdev` (`Card did not respond to voltage
  select! : -110`), then `mmc@2a010000.bootdev`, then UFS and USB, then PXE
  on both ethernet bootdevs (each TFTP file name about a minute of retries,
  stopped file by file with Ctrl-C), and ended `(0 bootflows, 0 valid)`.
  `bootflow scan -lae mmc@2a010000.bootdev` shows that it does enumerate
  `mmc 0:8` but refuses it: partition 1 (`uboot`) reaches the filesystem
  step (`No filesystem found, err=-1`), while partitions 2 to 8, `userdata`
  included, end at `** No partition found, err=-22: Invalid argument` for
  both `extlinux` and `script`, before any file is looked for; partitions
  9 and up do not exist (`err=-2`). `ext4ls mmc 0:8 /` in the same session
  lists the ext4 root of `/userdata` (`lost+found/`, `yakogl/`), so the
  refusal is not a missing filesystem. So a script or extlinux file on
  `/userdata` is not found by this U-Boot's scan as it stands, and the scan
  runs only after `boot_fit` has failed. On
  the facts in B1 the stock Linux boot comes from `boot_android` or
  `boot_fit` first, so R1b would not take over without a change of the
  environment, which is R1a. Writes: a file on `/userdata` only, if it
  worked. Breaks no limit, but is not shown to be possible.

Undo: R1a: restore the previous `bootcmd` and save again (a second `saveenv`),
or, if the image does not return, a power cycle plus the typed prompt
session to type the old value; the image's WDT0 reset path (it resets the SoC
into the same `bootcmd`) would otherwise loop. That loop is the main risk: a
bad image whose first milliseconds (before WDT0 is armed, which the route
note names as uncovered) hang leaves no console window to stop autoboot
unless the stop key is already in the FIFO, as the runner does today.
Mitigation would need a stop condition in the command itself, the form of
which is **unknown**. R1b: delete the script from `/userdata`.

### R2. A separate boot partition, or the FIT in `boot` partition 3

Writes: a new or replaced partition on the eMMC, outside `/userdata`: either
replace the `boot` FIT (kernel plus device tree, 112M partition per
`partitions` in B1) with one that holds our image, or add a partition (the
partition table is on the eMMC and would change). Breaks L1 and the "boot
configuration" rule; L2 not by itself. Linux would no longer boot unless the
FIT is put back, which also removes the `/userdata` staging that the
one-shot relies on. Whether U-Boot's `boot_fit` accepts a FIT without a
kernel entry for an image of ours, and how it passes control (a loadable
with an entry address?) is **unknown**. The eMMC's partition map as U-Boot
sees it (read on 2026-12-15 with `part list mmc 0`, after `mmc part` failed
in B1's run; `mmc list` gave `mmc@2a010000: 0 (eMMC)`, `mmc@2a090000: 1`,
`mmc@2a000000: 2`, and `mmc dev 0; mmc info` an MMC 5.1 device of 58.3 GiB in
HS400ES with 4 MiB boot areas and 16 MiB RPMB): `Partition Type: EFI`,
1 `uboot` 0x4000-0x7fff, 2 `misc` 0x8000-0x9fff, 3 `boot` 0xa000-0x29fff,
4 `recovery` 0x2a000-0x69fff, 5 `backup` 0x6a000-0x79fff, 6 `rootfs`
0x7a000-0x1c79fff, 7 `oem` 0x1c7a000-0x1cb9fff, 8 `userdata`
0x1cba000-0x748ffde (start and end LBA), every one with `attrs: 0` (no
bootable attribute). So the `boot` FIT is partition 3 and `/userdata` is
partition 8, as the one-shot's `mmc 0:8` assumes.

Undo: write the original boot FIT back. That needs a copy of it (a backup
read of partition 3 from Linux, not yet taken, and a write needs Linux or
rockusb). If the image does not return, the board does not reach Linux and
the way back is the boot ROM's download route (B1 lists `rockusb`, `rbrom`
and `download` among U-Boot's commands; whether the farm can drive the
board's maskrom or loader mode, and whether the USB device port is wired
to anything the farm holds, is **unknown**). This is the least reversible
route.

### R3. An SD card

Writes: the SD card only; the eMMC is left alone. The carrier's SD boot and
boot-order resistors are named in the pre-study (section 6, open question)
and whether `SARADC_VIN0_BOOT` can be set without a hardware change is
**unknown**. B1's `boot_targets=mmc1 mmc0 ...` suggests U-Boot, once
running, tries `mmc1` before `mmc0`, but `bootcmd` does not use
`boot_targets` before `boot_android`, and which mmc device the SD slot is
(`mmc list` shows `mmc@2a090000: 1` and `mmc@2a000000: 2`) is **unknown**.
Whether the boot ROM reads an SD card before the eMMC (it does so only for
other boot-order settings; the board's setting is **unknown**) decides if
the SD route is standalone at all, or only the second stage of today's
typed route. There is no farm resource that inserts or removes a card, so a
card swap is a person's action.

Breaks: L1 as written, if the card is a "write outside `/userdata`" (the owner
may read L1 as the eMMC's partitions only; that is for the owner to say). L2
and L3 not by themselves. Undo: remove the card; the eMMC was never written.
Needs a person at the board, since the farm has no card switching.

## What each route would break, at a glance

| Route | L1 (only `/userdata`) | L2 (no `saveenv`) | L3 (ends in `go`/`reset`) | Writes | Undo |
| --- | --- | --- | --- | --- | --- |
| R0 one-shot | kept | kept | kept | `/userdata` file | none needed |
| R1a env | broken | broken | kept in the image; the boot loop risk above | the environment block | a second saveenv via the typed prompt session |
| R1b script on `/userdata` | kept | kept | kept | `/userdata` file | delete it; as read on 2026-12-15 it does not work: the scan refuses `mmc 0:8` (`err=-22`) and runs only after `boot_fit` fails |
| R2 boot FIT / partition | broken | kept | at risk: no prompt route if the image hangs | an eMMC partition | write the backed-up FIT; recovery route **unknown** |
| R3 SD card | arguable | kept | kept | the card | remove the card (a person) |

## What is not decided by the route

- The GPU's SCMI clock and power through SMC (pre-study section 7, item 3) and
  the console: the image already has uart0 and the pstore copy
  (`ok3572-c-uboot-route.md`), so a standalone image keeps those.
- The pstore console route needs Linux's ramoops after the reset
  (`ok3572-c-uboot-route.md`, "The image's console through pstore"), so with
  R2 (no Linux) the image's output reads only from the serial console.
- Recovery by the farm's power unit `ok3572-c-kvm-power`: cutting its port
  does not power-cycle the board. On 2026-12-15, with the board in Linux,
  `power_cycle` (5 s off) answered `on, after being off`; the console showed
  no boot ROM, SPL or `U-Boot v5 (` line within 60 s, only weston losing and
  regaining the NanoKVM as HDMI sink (`connector 230 is disconnected`, then
  `connected, EDID ... model 'NanoKVM'`, kernel time 31.17 s to 36.74 s), and
  Linux's `boot_id` and uptime ran on unchanged. The unit switches the
  NanoKVM only; the farm has no power control of the board itself. Every
  route that can leave the board without Linux depends on that, and on a way
  back to Linux that does not need the board's own Linux (R1a, R2): today
  that way is a person at switch S1.

## Recommendation of the author, not a decision

Keep R0 until the benchmarks and dEQP-GLES2 need no more than it gives; the
one-shot already covers the owner's goals (runs, results, recovery by `reset`
or WDT0). If a standalone route is wanted, R1b is within all limits and
costs a one-time read-only check at the prompt (does `bootflow scan -bl`
reach `mmc 0:8`, and in what order); R3 is next (the eMMC untouched but a
person is needed); R1a and R2 break limits and need a tested recovery first.

## The question for the owner

May the standalone route be one that breaks a limit of 2026-12-12, and if so
which one: R1a (write the environment with `saveenv`), R2 (write an eMMC
boot partition or FIT, with a backup first), R3 (an SD card, a person
insert it, with the reading of L1 that a card is not the eMMC), or none of
them, staying with R0 and checking R1b by reads only?

Options: R0 and the R1b read | R1a | R2 | R3
