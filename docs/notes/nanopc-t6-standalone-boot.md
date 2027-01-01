<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# NanoPC-T6: how the board could start our image by itself (proposal for the owner's approval)

A proposal, not an action: nothing here was done on a board, no script was
written, and no route below is approved. It compares the ways U-Boot could
start a yakogl Zephyr image from the eMMC file system with nothing typed. For
each it says what is written, how that is undone, what a hung image does and
which board rule it touches. It ends with the one decision asked of the owner.

Sources, by short name:

- **handover**: `docs/notes/nanopc-t6-uboot-handover.md`
- **t6-readme**: `driver/tools/uboot-t6/README.md`
- **mali**: `driver/docs/nanopc-t6-mali.md`
- **runner**: `docs/notes/mali-t6-runner.md`
- **help**: the prompt's own `help` and `printenv` of 2026-11-30,
  `tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/20261130-184922-t6-uboot-reads/answers.txt`
- **U-Boot**: upstream v2026.07 (commit `ece349ad`), cited by file and function
- **Armbian**: the public `armbian/build` repository at commit `bebad4d984fb`

U-Boot and Armbian are GPL: facts are cited, nothing is transcribed.

### How sure each statement is

Every statement below is one of three kinds, and a verdict says which:

- **measured**: read on the board, with the record or the note that holds it.
- **by the source**: what upstream U-Boot v2026.07 or the Armbian tree says.
  The board runs Armbian's own build, `2026.07_armbian`, whose `printenv`
  says `board=nanopi6-series-rk3588s` (help). Its configuration and patches
  were not read. The Armbian commit above builds that board name from
  `config/boards/friendlyelec-rk3588.conf` with U-Boot v2026.10, not the
  board's 2026.07, and the `boot.scr` on the board was not compared with the
  one there. So "by the source" is a prediction. It becomes a fact only when
  it is tried at the prompt.
- **unknown** or **open**: neither. No verdict is drawn from it.

No command named below as a possible part of a script was ever typed for that
purpose on this board, except the five load commands and `go` of the typed
route (handover, section 4 (d)).

## What "standalone" means here

At power-on, U-Boot loads the image from the eMMC's ext4 partition and starts
it. Nothing is typed and no Linux runs first (ROADMAP.md, stages 2 and 5;
`docs/standalone-boot.md`, "NanoPC-T6"). U-Boot and the firmware before it stay.

What exists today: the same image started by kexec from Armbian, or by a typed
`go 0x10000000`. Typed starts passed on 2026-11-24 and again in December
(handover, section 4 (d)). U-Boot starting the image by itself has never run
(handover, section 5).

The start command of the typed route is measured: the image is linked at
0x10000000 and entered there with `go`. It turns the MMU and caches off and
arms WDT0 itself (t6-readme, "What the image does itself" and "go, not
booti"; handover, sessions 4, 6 and 7). A script would use the same command.

## The limits

- **(B1)** "Never write the eMMC or the microSD's boot partitions or the
  loader area" (t6-readme, "Board rules").
- **(B2)** Never touch U-Boot's boot command or environment beyond the
  runner's own variables (the same list).
- **(B3)** Under `/boot`, the tools write `/boot/yakogl` only. Every other
  file there stays as it is, and `stage.sh` compares them by sha256. This is
  the second sentence of B1 and what `stage.sh` does (t6-readme, "Staging
  under /boot and the undo"). It is written as a description of the tool,
  not as a rule of its own. This note reads it as one.
- **(B4)** A board that does not come back is reported and not retried
  (t6-readme, "Board rules").

These rules were written for typed sessions. Whether they bind a boot file
that a person asks for is the owner's to say. This note assumes they do, so
a route that adds a boot file needs the owner to widen the rule it names.

## What U-Boot can and cannot do here

| Fact | Kind and source |
| --- | --- |
| `bootcmd` is `bootflow scan -lb`, `bootdelay` 1, `boot_targets` `mmc1 nvme mmc0 scsi usb pxe dhcp spi` | measured (handover, section 4 (c); help) |
| `mmc 0` is the eMMC (`mmc@fe2e0000`), with one ext4 partition holding `/boot`; `mmc 1` is `mmc@fe2c0000` | measured (handover, section 4 (c)) |
| `mmc@fe2c0000` is the SD slot | by the source (U-Boot, `dts/upstream/src/arm64/rockchip/rk3588-base.dtsi`, `sdmmc`, and `rk3588-nanopc-t6.dtsi`, alias `mmc1`; Armbian, the comment in `config/boards/nanopct6.eos`) |
| Missing commands: `setexpr`, `dcache`, `icache`, `clk`, `wdt`, `pmic`, `ext4write` | measured (handover, section 4 (c)) |
| Present commands: `ext4load`, `go`, `itest`, `test`, `source`, `mw`, `reset`; `fatwrite`, `fatrm`, `fatload`; the file commands `save`, `rm`, `mv`, `mkdir`; `saveenv`, `sf`, `mmc` | measured (help) |
| The environment is loaded "from nowhere" on every boot seen, and `printenv` shows no `reset_reason` variable | measured (handover, section 5; help) |

What the present commands can do is less sure than that they are present:

- **FAT.** The build has the commands to create and delete a file on a FAT
  partition. The eMMC has no FAT partition (handover, section 4 (c)). Whether
  `fatwrite` and `fatrm` work on this board has not been tried: **unknown**.
- **ext4.** There is no `ext4write`, but the generic `save` and `rm` are
  present. By the source they write ext4 only when the build has
  `CONFIG_EXT4_WRITE` (`fs/fs.c`, the ext4 entry of `fstypes`), which the
  `ext4write` command selects (`cmd/Kconfig`, `CMD_EXT4_WRITE`) and which
  neither upstream's nor Armbian's defconfig for the board sets. So by the
  source `save` and `rm` answer "unsupported" on the eMMC. That was not
  tried, and trying `save` there would be a write the rules forbid. So:
  U-Boot cannot write the ext4 partition **by the source**.
- **The environment.** `saveenv` is present. By the source it saves to the
  place the environment was loaded from, and "nowhere" has no save
  (`env/env.c`, `env_save`; `env/nowhere.c`). It was never typed, and B2
  forbids it.

How the scan picks a boot file, all **by the source**:

- Per device, if no partition is marked bootable, only partition 1 is scanned.
  If some are marked, only those are (`boot/bootdev-uclass.c`; `cmd/bootflow.c`,
  `do_bootflow_scan`, sets `BOOTFLOWIF_ONLY_BOOTABLE`).
- In a partition, the extlinux method comes before the script method
  (`boot/bootmeth_extlinux.c` and `boot/bootmeth_script.c`, the numbers in the
  driver names).
- The prefixes are `/`, then `/boot/` (`boot/bootstd-uclass.c`,
  `default_prefixes`), unless the build's device tree names others
  (**unknown**). Under each prefix `boot.scr.uimg` is tried before `boot.scr`
  (`boot/bootmeth_script.c`, `script_read_bootflow_file`).
- When a script returns, the scan goes on to the next method, partition or
  device (`cmd/bootflow.c`, `do_bootflow_scan`; `boot/bootflow.c`,
  `bootflow_run_boot`). It does not look for a second script in the same
  partition.

Measured of all this: the board boots `/boot/boot.scr` from the eMMC when
nothing else is there (handover, section 4 (a) and (c)). No record in the
tree shows a second boot file or a card offered to this U-Boot.

## The central question: a safe way back

Nothing gives a board back to Linux by itself unless the boot *after* a bad
image takes another path. Two separate things are needed.

### 1. Something must reset the board

| Where the image hangs | What resets the board |
| --- | --- |
| After it armed WDT0 | WDT0, if its timeout resets the SoC from U-Boot's state. That is **open** (handover, section 6). After kexec from Armbian it is measured (mali, "The watchdog proof and the trap") |
| Before it armed WDT0 | Nothing of the image's own. A fault there halts the CPU for good (mali, "Z1", "The pre-arm window"). The board waits for a power cut |

One more caution: under kexec, a dEQP row that hung the board hard was "not
reset by WDT0 in time" (runner, the list with T6S1R20). WDT0 is not a cure for
every hang.

The pre-arm gap might be closed from the script. The build has no `wdt`
command, but it has `mw`, and WDT0 is a plain register block. A script could
open the gates and arm WDT0 as its last step before `go`, with the register
writes `driver/rust/src/ip/dw_wdt.rs` (`arm`) makes. The image accepts a WDT0
that already runs: it sets its own period and restarts it (mali, "Z1", the
glue; measured under kexec with Linux's WDT0). It must be the last step,
because a running WDT0 cannot be stopped (mali, "Z1", "Reset behaviour").
This has never been tried from U-Boot, and the state of WDT0's gates at the
prompt is still unread (handover, section 6). **Open.**

### 2. The next boot must know that the image was already tried

Where could a script keep that one bit, or read it?

| Place | Can the script read it? | Can it set or clear it? | Survives a reset? | Survives a power cut? | Verdict |
| --- | --- | --- | --- | --- | --- |
| `GLB_RST_ST` (0xfd7c0c04) | by the source yes: `itest` reads a memory address (`cmd/itest.c`, `evalexp`) | **unknown** | **unknown** at the prompt (below) | it describes one reset, so a power cut replaces it | **Open.** What U-Boot reads there at the prompt after each kind of reset was never read. One prompt read after a WDT0 reset and one after a PSCI reset would settle it (below) |
| The boot-mode word (0xfd588080) | by the source too late: U-Boot writes it back to "normal" before `bootcmd` (`arch/arm/mach-rockchip/boot_mode.c`, `setup_boot_mode`, called by `board_late_init`; the address is `ROCKCHIP_BOOT_MODE_REG` in `arch/arm/mach-rockchip/rk3588/Kconfig`) | `mw` | by design, until U-Boot clears it | **unknown** | **No, by the source.** Not read on the board |
| A PMU1GRF `os_reg` word (0xfd58a200 onward; `grf_rk3588.h`, `rk3588_pmu1grf`) | by the source yes | `mw` | **unknown** | **unknown** | **Open.** Words 2 to 5 hold the DRAM size (`drivers/ram/rockchip/sdram_rk3588.c`; `arch/arm/mach-rockchip/sdram.c`, `rockchip_sdram_size`). Who uses the other four is **unknown** |
| DRAM at 0x118000-0x1f7fff | by the source yes | `mw`, but through the data cache | measured across PSCI `SYSTEM_RESET` from Linux (runner, "The result region"); across a WDT0 reset **unknown** | not to be relied on | **Open, with a trap** (below). The runner's result region already lies there |
| A file on the eMMC's ext4 | yes (`ext4size`, `ext4load`: measured) | by the source no (above); not tried | yes | yes | **No, by the source.** Linux or the image would have to clear it, and no eMMC driver for this board is in `driver/rust/src` or the board glue |
| A file on a FAT partition | by the source yes | by the source `fatwrite`, `fatrm`; not tried | yes | yes | **Possible by the source**; needs a FAT partition, so an SD card |
| The U-Boot environment | yes | by the source no (above); never typed | no | no | **No, by the source**, and B2 forbids it |
| SPI flash (`sf`), raw eMMC blocks (`mmc write`) | by the source yes | by the source yes | yes | yes | **Not proposed.** Whether this board has the flash chip is **unknown** (R5a). Raw blocks outside the partition include the loader area B1 protects |

#### `GLB_RST_ST`: what is known and what is not

- **Measured, under Linux only.** Linux reads 0x0 after a WDT0 reset, after a
  PSCI reset and after a cold power-on, so "it is no reset-cause record as
  Linux sees it" (mali, "Z1", "Unknown until the first run with the UART").
  Once, before the first jump of 2026-10-19, Armbian read 0x2 (mali, "The
  first jump"); which reset came before that boot is not recorded. So the
  register is not always zero.
- **Not measured: the prompt.** A script reads the register from U-Boot,
  before any Linux runs. Every value above was read after the DDR loader,
  SPL, U-Boot and Linux had all run. The prompt read is on the read list
  since 2026-11 and no session reached it (handover, section 4 (d) and
  section 6: "not read"). Linux's reads do not show what the script would see.
- **Bit names, by the source.** U-Boot names the bits
  (`arch/arm/include/asm/arch-rockchip/cru.h`, the `CRU_GLB_RST_ST` enum,
  in the header that includes `cru_rk3588.h` for this SoC): 0 is a power-on,
  bits 0 and 1 the first and second global reset, bits 2 and 3 the same by
  the thermal sensor, bits 4 and 5 the same by a watchdog. U-Boot decodes
  them (`arch/arm/mach-rockchip/cpu-info.c`, `get_reset_cause`) and
  `print_cpuinfo` there sets the variable `reset_reason`. That header is
  shared by several Rockchip SoCs. It is not the RK3588 manual and not a
  measurement, and the handover's rule stands: a bit meaning is claimed only
  from the manual or from comparing a read after a WDT0 return with a read
  at the prompt (handover, section 6). In those names the 0x2 Armbian once
  read would be a second global reset; nothing on the board confirms it.
- **`reset_reason` is not there.** The board's `printenv` shows no such
  variable (help), and both defconfigs read have `CONFIG_DISPLAY_CPUINFO`
  off (U-Boot, `configs/nanopc-t6-rk3588_defconfig`; Armbian,
  `patch/u-boot/v2026.10/defconfig/nanopi6-series-rk3588s_defconfig`). So a
  script cannot count on it. It would read the register itself with `itest`.
- **If the prompt read does tell a WDT0 reset apart**, a script could start
  the image only when the last reset was not the watchdog's. That covers a
  hang after the arm. It does not cover a hang before the arm, and it does
  not survive a power cut, which by those names reads as a power-on. Whether
  a good image's own PSCI reset can be told from a power-on is a second
  unknown of the same read.

The same header names two more words, `rst_sts` and `rst_clr`, in PMU1GRF
(`grf_rk3588.h`). A search of `driver/rust/src`, `driver/tools/uboot-t6` and
U-Boot's `arch/arm/mach-rockchip` found no reader of them, and no record
shows them read on the board: **unknown**.

#### The DRAM trap

By the source U-Boot maps that range as cached memory
(`arch/arm/mach-rockchip/rk3588/rk3588.c`, `rk3588_mem_map`), and this build
has no `dcache` command (measured). The image's entry cleans only its own
window (t6-readme, "What the image does itself"). So a mark written by `mw`
may still sit in the cache at `go` and never reach DRAM. The Linux path of
`bootm` would clean the cache first (`arch/arm/lib/bootm.c`,
`boot_jump_linux`; `arch/arm/cpu/armv8/cpu.c`, `cleanup_before_linux`), but
that path expects a Linux kernel and has never started our image. Whether a
mark written this way arrives was not tried: **unknown**.

A mark that a power cut erases has a second weakness. An image that hangs
before WDT0 runs needs a power cut, and that cut makes the board try the same
image again. Only a mark on storage, or WDT0 armed by the script, breaks that
loop.

### How the other boards solve it

- **i.MX 8M Nano**: `tools/board/imx8mn-boot.cmd` keeps the boots left in a
  file on a FAT partition. It lowers the count and reads it back *before* the
  image starts. At zero it deletes itself and Linux boots
  (`docs/standalone-boot.md`, "NXP i.MX 8M Nano EVK").
- **STM32MP257F-DK**: `driver/tools/mp2-standalone/mp2-standalone.cmd` keeps
  the count in the saved environment, and saves it before anything is loaded
  (`docs/standalone-boot.md`, "STM32MP257F-DK").

Both spend the attempt first and start the image second, in storage U-Boot can
write. On the T6, by the source, only a FAT partition offers that among the
places this note proposes. The Nano's script cannot be copied as it is: it
counts with `setexpr`, which this build lacks (measured). One file per boot
left, deleted one at a time, needs no arithmetic.

## Candidate routes

### R0. Today: kexec, or a typed `go`

- **Writes:** kexec writes nothing under `/boot` (`docs/standalone-boot.md`,
  "NanoPC-T6"). The typed route writes `/boot/yakogl/<image>.bin`.
- **Undo:** `stage.sh undo`, from Linux. The boot path never changed, so any
  reset or power cut returns to Armbian (t6-readme, "Staging under /boot
  and the undo").
- **Hung image:** after the arm, WDT0 (see above). Before it, under kexec
  Linux's WDT0 covers the gap (mali, "Z1"); under a typed `go` a power cut is
  needed. No boot loop is possible.
- **Rule:** none touched.
- **Unknown:** nothing that matters here. It is not standalone.

### R1. Our own boot script on the eMMC

Two forms:

- **R1a**: replace or edit `/boot/boot.scr`. This changes a stock file.
- **R1b**: add a file the scan finds earlier, `/boot/boot.scr.uimg` or
  `/boot.scr`. No stock file changes.

By the source, in both, when our script decides for Linux it must itself load
and `source` Armbian's script, because the scan does not try a second one in
that partition. Armbian's script takes its paths from the `prefix` variable
(`config/bootscripts/boot-rockchip64.cmd`), so `/boot.scr` would have to set
it. That the scan takes the added file first was never tried on this board.

- **Writes:** one script on the ext4 root, and the image in `/boot/yakogl`.
- **Undo:** R1b, delete the file; R1a, put the old file back. Both need a
  running Linux. Without one: U-Boot's prompt over the serial console, or,
  by the source, a person with an SD card whose script boots Armbian, as
  `mmc1` is scanned first.
- **Hung image, script without a mark:** the same image starts after every
  reset. It is an **endless loop**, and so is a *good* image that ends in a
  reset. Linux never returns by itself.
- **Hung image, script with a mark in DRAM or a register:** the script could
  start the image only when no mark is there, and set the mark first. A reset
  then leads to Armbian, and a power-on leads to the image. Every part of
  this is **open**: no place for the mark is known to work (the table
  above). With `GLB_RST_ST` instead of a mark, see its list above.
  A pre-arm hang still loops across power cuts unless the script arms WDT0.
- **Rule:** R1a breaks B3. R1b with `/boot/boot.scr.uimg` breaks B3 as
  read here. `/boot.scr` is outside `/boot`, so it evades the letter of B3
  and not its purpose.
- **Unknown:** whether an Armbian package update rewrites `/boot/boot.scr`
  (matters for R1a), and every open point of the mark.

### R2. An `extlinux.conf`

By the source the scan would find `/extlinux/extlinux.conf` or
`/boot/extlinux/extlinux.conf` before any script. None exists today (handover,
section 4 (a)).

**By the source it cannot start `zephyr.bin` as it is.** extlinux loads the
kernel to `kernel_addr_r` and runs `booti` (`boot/pxe_utils.c`, `label_boot`).
`booti` moves our image to the start of DRAM, because bit 3 of its header
flags is clear (`arch/arm/lib/image.c`, `booti_setup`; t6-readme, "go, not
booti"). The image runs only at 0x10000000. `label_boot` uses `bootm` for a
file in U-Boot's own image format, which carries a load address. Whether a
wrapped image starts that way is **unknown**; it has never been tried.

- **Writes:** the `.conf` file, and a wrapped image.
- **Undo:** delete the file, from Linux. Without Linux, as in R1.
- **Hung image:** an **endless loop**. An extlinux file has no conditions: it
  cannot read a mark, count, or arm WDT0.
- **Rule:** B3, when the file is under `/boot`.
- **Unknown:** whether the wrapped form starts.

Other files the scan would take (an EFI program) have the same lack of a
condition and were not studied further.

### R3. Hooks in Armbian's own boot script

From `config/bootscripts/boot-rockchip64.cmd`, so **by the source**; the
script on the board was not compared with it:

- **R3a, `armbianEnv.txt`**: the script imports it as variables. It runs no
  command from it, so by itself it **cannot start the image**. Something on
  the board also rewrites this file (measured: handover, section 5, "Board
  state after s1e"). It can change `prefix`, and so move where the script
  looks for the kernel and for the hook of R3b; that is still an edit of a
  stock file.
- **R3b, `/boot/fixup.scr`**: the script sources this file, if it exists, just
  before it starts Linux. The script calls it the user's fixup script, and it
  **can** hold our commands. When it returns, Linux boots with no extra work.

For R3b:

- **Writes:** `/boot/fixup.scr`, and the image in `/boot/yakogl`.
- **Undo:** delete the file, from Linux. Without Linux, as in R1.
- **Hung image:** as R1: an endless loop without a mark, and the same open
  points with one.
- **Rule:** breaks B3 as read here; no stock file changes.
- **Weakness:** the hook runs after Linux's device tree and ramdisk were loaded
  at 0x12000000 and 0x12180000 (measured addresses: handover, section 5),
  inside our image's window. An image file over 32 MiB overwrites them, so a
  failed load could no longer fall back to Linux. The hook is also skipped
  when a device-tree overlay failed to apply.
- **Unknown:** whether the script on the board has this hook.

### R4. An SD card that holds the script

`mmc1` comes first in `boot_targets` (measured), so by the source a script on
a card runs before Armbian's. The image stays in `/boot/yakogl` on the eMMC.
The card needs one FAT partition, as partition 1 or marked bootable, and **no
boot loader**. No record in the tree shows a card in this board, so the whole
route is by the source.

The script can spend an attempt first, as the Nano's does: delete one marker
file, check that it is gone, load the image from `mmc 0:1`, `go`. With no
marker left it returns, and the scan goes on to the eMMC and Armbian.

- **Writes:** the card's file system, at every boot that spends a marker, and
  the image in `/boot/yakogl`, which the tools already write. No boot file on
  the eMMC.
- **Undo:** take the card out (a person, **no Linux needed**), or delete the
  script from Linux.
- **Hung image after the arm:** if WDT0 resets the board, the next boot has one
  marker less. After N boots Armbian is back. If WDT0 does not, each boot needs
  a power cut instead.
- **Hung image before the arm:** a power cut, which the farm can give
  (`nanopc-t6-power`; `driver/tools/uboot-t6/lease-route.md`, "Recovering a
  stuck board"). If `fatrm` worked, the marker is already gone, so there is
  **no endless loop**. But N markers can need N power cuts, and that section
  allows one. So N must be 1 until WDT0 is proven from U-Boot's state.
- **The product form** has no marker and starts the image at every power-on.
  It loops by design; taking the card out ends it.
- **Rule:** **open, B1.** As written B1 names "the microSD's boot
  partitions", and this card's FAT partition is one: U-Boot boots from it
  and the script deletes a file on it. The rule was written before anyone
  proposed a card of our own, and it may have meant a card that holds a
  system. Only the owner can say which. The card carries no loader, so the
  loader-area part of B1 is not touched. Putting the card in is a person's
  action, once.
- **Does it count as standalone?** The image comes from the eMMC, but the
  start depends on a card. ROADMAP.md, stage 2, asks for a boot "from its own
  storage with no host". Whether a card in the board's slot is its own storage
  is for the owner to say; choosing R4 says yes.
- **Unknown:** whether the slot is free; whether `fatrm` works here; whether
  this U-Boot takes a script from a card at all; and whether the boot ROM
  passes over a card with no loader. By the source U-Boot's SPL first uses
  the device it came from (`arch/arm/dts/rk3588s-u-boot.dtsi`,
  `spl-boot-order`).

### R5. A changed U-Boot, or a saved environment

- **R5a, `saveenv` today**: by the source not possible while the environment
  is loaded "from nowhere" (above). Armbian's configuration also names SPI
  flash as a place for it
  (`patch/u-boot/v2026.10/defconfig/nanopi6-series-rk3588s_defconfig`; the
  handover, section 5, names the same pair of options for the board's
  build). That chip is optional on the non-LTS board
  (`rk3588-nanopc-t6.dtsi`, the comment at `&sfc`). Whether this board has
  one, and what `saveenv` would then do, is **unknown**.
- **R5b, a U-Boot of our own**: it could have `wdt`, `dcache`, a boot count and
  a saved environment, which would solve the way back properly.

- **Writes:** the eMMC loader area, where U-Boot was read at sectors 64 to
  22799 (handover, section 5); or SPI flash.
- **Undo:** write the old loader back, from Linux. If the new one does not
  start, there is no Linux: a person with the boot ROM's USB mode. Whether the
  farm can reach that mode is **unknown**.
- **Hung image:** covered by design, if the new U-Boot works. A bad U-Boot
  leaves the board dead until a person repairs it.
- **Rule:** breaks B1 (the loader) and B2 (the environment).

## At a glance

Every cell but R0's is by the source or open; none was tried.

| Route | Starts our image by itself? | Writes | Undo without Linux | Hang after WDT0 is armed | Hang before | Rule |
| --- | --- | --- | --- | --- | --- | --- |
| R0 kexec, typed `go` | no | `/boot/yakogl`, or nothing | not needed | back to Armbian, if WDT0 resets | power cut, then Armbian (kexec: Linux's WDT0) | none |
| R1a edited `boot.scr` | by the source yes | a stock file in `/boot` | console, or a rescue SD card | loop, unless a mark or `GLB_RST_ST` works (**open**) | power cut, then the same hang again | B3 |
| R1b added script | by the source yes | one new file on the eMMC | the same | the same | the same | B3 (for `/boot.scr`, its purpose) |
| R2 `extlinux.conf` | not as `zephyr.bin`; wrapped **unknown** | one new file and a wrapped image | the same | loop, no mark possible | the same | B3 |
| R3a `armbianEnv.txt` | no | a stock file | - | - | - | B3 |
| R3b `fixup.scr` | yes, if the board's script has the hook (**unknown**) | one new file in `/boot` | console, or a rescue SD card | as R1 | as R1 | B3 |
| **R4 SD card with a count** | by the source yes | the card, `/boot/yakogl` | take the card out | Armbian after N boots | one power cut per marker left, then Armbian | B1 as written (**open**); a person once |
| R5 own U-Boot or environment | yes | the loader area or SPI flash | USB recovery, a person | covered by design | covered by design | B1, B2 |

"Loop" means the board never returns to Linux without a person or the console.
For every "if WDT0 resets", see "Something must reset the board".

## What the route does not decide

- **WDT0 from U-Boot's state.** It must be proven before any route, with the
  image that arms WDT0 and never feeds it
  (`CONFIG_YAKOGL_NANOPC_T6_WDT_PROOF`) and a typed `go`, under the rule of
  handover, section 6.
- **`GLB_RST_ST` at the prompt.** The same session reads it at the prompt
  after that WDT0 return and after a PSCI return. The reads are already on
  the prompt read list (handover, section 3, step 3).
- **How long the product runs.** Today's image stops feeding WDT0 after a
  set lifetime, whose range ends at 3600 s
  (`driver/zephyr/lib/board/nanopc_t6/Kconfig`, `YAKOGL_NANOPC_T6_LIFETIME_S`;
  `driver/zephyr/lib/board/Kconfig`, `YAKOGL_BOARD_LIFETIME_S`). A product
  image needs a form without that end.
- **Reading the result.** The DRAM result region needs an arm block that the
  runner writes before the jump (runner, "The result region"). A power-on start
  has none, so the output is on the serial console only.

## What blocks any attempt now

- **The console.** The serial adapter of `nanopc-t6` stops passing bytes (issue
  #11874). The next U-Boot session must wait until the farm has repaired it
  (handover, section 4 (d), "State after session 8"). Without a console nobody
  sees what a script did, and nobody can stop autoboot.
- **The second board is not a substitute.** `nanopc-t6-2` has no console wired
  (handover, section 4 (d)) and no power switch on the farm (plan #640, device
  rules). A hang there would need a person. It must never be used for this work.

## Recommendation of the author, not a decision

**R4, in the counted form**, if the owner reads B1 as not covering a card of
our own. By the source it is the only route where U-Boot itself can spend the
attempt before the image starts, in a place that keeps it across a reset and
a power cut. It changes no boot file on the eMMC, and its undo needs neither
Linux nor a console. Its price is one visit by a person to put a card in, a
start that depends on that card, and three things nobody has tried here: a
script taken from a card, `fatrm`, and a card with no loader in the slot.

If no card may be used, R1b is next. It waits on the two open points it
rests on: that WDT0 resets the board from U-Boot's state, and that the next
boot can tell (a mark that arrives and survives, or `GLB_RST_ST` at the
prompt). If neither way of telling works, R1b has no way back and should not
be tried. R2 and R3a do not do the job by the source. R5 risks the board for
something R4 may give without that risk.

With either answer the order is: the console is repaired, WDT0 is proven by a
typed `go` and `GLB_RST_ST` is read at the prompt, then the script is written
and each of its commands is tried by hand at the prompt, then one boot with a
single marker.

## The question for the owner

Which route may we prepare for the NanoPC-T6, to be tried only after its
console is repaired?

Options: R4, an SD card of our own put in once by a person, which B1 is then
read not to cover and which counts as the board's own storage (recommended) |
R1b, one added script on the eMMC, widening rule B3 | R5, a U-Boot of our
own, lifting rules B1 and B2 | none, stay with R0
