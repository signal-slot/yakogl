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

U-Boot and Armbian are GPL: facts are cited, nothing is transcribed. What
neither the tree nor those sources show is marked **unknown**.

Two limits apply to every source claim. The board runs Armbian's build,
whose `printenv` says `board=nanopi6-series-rk3588s` (help). Its exact
configuration and patches were not read. And the `boot.scr` on the board was
not compared with the one in `armbian/build`. So a claim about U-Boot or
Armbian is what the source says, not a measurement.

## What "standalone" means here

At power-on, U-Boot loads the image from the eMMC's ext4 partition and starts
it. Nothing is typed and no Linux runs first (ROADMAP.md, stages 2 and 5;
`docs/standalone-boot.md`, "NanoPC-T6"). U-Boot and the firmware before it stay.

What exists today: the same image started by kexec from Armbian, or by a typed
`go 0x10000000`. Typed starts passed on 2026-11-24 and again in December
(handover, section 4 (d)). U-Boot starting the image by itself has never run
(handover, section 5).

The start command is settled. The image is linked at 0x10000000 and entered
there with `go`. It turns the MMU and caches off and arms WDT0 itself
(t6-readme, "What the image does itself" and "go, not booti").

## The limits

- **(B1)** Never write the eMMC's or the microSD's boot partitions or the
  loader area (t6-readme, "Board rules").
- **(B2)** Never touch U-Boot's boot command or environment beyond the
  runner's own variables (the same list).
- **(B3)** Under `/boot`, only `/boot/yakogl` is written. Every other file
  there stays as it is, and `stage.sh` compares them by sha256 (t6-readme,
  "Staging under /boot and the undo").
- **(B4)** A board that does not come back is reported and not retried
  (t6-readme, "Board rules").

These rules were written for typed sessions. A route that adds a boot file
needs the owner to widen B3, or to say that it does not apply.

## What U-Boot can and cannot do here

| Fact | Source |
| --- | --- |
| `bootcmd` is `bootflow scan -lb`, `bootdelay` 1, `boot_targets` `mmc1 nvme mmc0 scsi usb pxe dhcp spi` | handover, section 4 (c) |
| `mmc 0` is the eMMC, with one ext4 partition holding `/boot`; `mmc 1` is `mmc@fe2c0000` | handover, section 4 (c) |
| `mmc@fe2c0000` is the SD slot | U-Boot, `dts/upstream/src/arm64/rockchip/rk3588-nanopc-t6.dtsi`, `&sdmmc` |
| Missing commands: `setexpr`, `dcache`, `icache`, `clk`, `wdt`, `pmic`, `ext4write` | handover, section 4 (c) |
| Present commands: `ext4load`, `go`, `itest`, `test`, `source`, `mw`, and **`fatwrite`, `fatrm`, `fatload`** | help |
| The environment comes "from nowhere" on every boot | handover, section 5 |

The generic `save`, `ln`, `rm`, `mv` and `mkdir` are present too (help), but
they give no way to change ext4. In U-Boot's `fs/fs.c`, writing a file or a
link on ext4 needs `CONFIG_EXT4_WRITE`, and deleting, renaming and making a
directory are unsupported there. That option is off by default
(`fs/ext4/Kconfig`). The two options that select it in the generic code are the
`ext4write` command (`cmd/Kconfig`), which is missing here, and the environment
in ext4 (`env/Kconfig`), while this environment comes from nowhere. The board's
own configuration was not read, so this is the source's answer, not a test.

So "U-Boot cannot write a file here" holds for the **ext4** partition only. On
a **FAT** partition this build has the commands to create and delete a file.
The eMMC has no FAT partition (handover, section 4 (c)). Whether `fatwrite`
and `fatrm` work on this board has not been tried: **unknown**.

How the scan picks a boot file, from the U-Boot source:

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

## The central question: a safe way back

Nothing gives a board back to Linux by itself unless the boot *after* a bad
image takes another path. Two separate things are needed.

### 1. Something must reset the board

| Where the image hangs | What resets the board |
| --- | --- |
| After it armed WDT0 | WDT0, if its timeout resets the SoC from U-Boot's state. That is **not proven** (handover, section 6). It is proven after kexec from Armbian (mali, "The watchdog proof and the trap") |
| Before it armed WDT0 | Nothing. A fault there halts the CPU for good (mali, "Z1", "The pre-arm window"). The board waits for a power cut |

One more caution: under kexec, a dEQP row that hung the board hard was "not
reset by WDT0 in time" (runner, the list with T6S1R20). WDT0 is not a cure for
every hang.

The pre-arm gap could be closed from the script. The build has no `wdt`
command, but it has `mw`, and WDT0 is a plain register block. A script could
open the gates and arm WDT0 as its last step before `go`, with the register
writes `driver/rust/src/ip/dw_wdt.rs` (`arm`) makes. The image accepts a WDT0
that already runs: it sets its own period and restarts it (mali, "Z1", the
glue). It must be the last step, because a running WDT0 cannot be stopped
(mali, "Z1", "Reset behaviour"). This has never been tried.

### 2. The next boot must know that the image was already tried

Where could a script keep that one bit?

| Place | Can the script read it? | Can it set or clear it? | Survives a reset? | Survives a power cut? | Verdict |
| --- | --- | --- | --- | --- | --- |
| `GLB_RST_ST` (0xfd7c0c04) | yes, `itest` reads a memory address (U-Boot `cmd/itest.c`, `evalexp`); the value a script would see is **unknown** | not needed: the hardware sets it; whether it can be cleared is **unknown** | it is the reset's own record | no: U-Boot's name for 0 is a power-on reset | **Open** (below). It could tell a WDT0 reset from other resets, but not remember one across a power cut |
| The boot-mode word (0xfd588080) | too late: U-Boot overwrites it before `bootcmd` (`arch/arm/mach-rockchip/boot_mode.c`, `setup_boot_mode`, called by `board_late_init`) | yes | yes by design | **unknown** | **No** |
| Another PMU1GRF `os_reg` word (`grf_rk3588.h`, `rk3588_pmu1grf`) | yes | `mw` | **unknown** | **unknown** | **Open.** Words 2 to 5 hold the DRAM size (`drivers/ram/rockchip/sdram_rk3588.c`; `arch/arm/mach-rockchip/sdram.c`, `rockchip_sdram_size`). Who uses the other four is **unknown** |
| DRAM at 0x118000-0x1f7fff | yes | `mw`, but through the data cache | yes across PSCI `SYSTEM_RESET` (runner, "The result region"); across a WDT0 reset **unknown** | not to be relied on | **Possible, with a trap** (below) |
| A file on the eMMC's ext4 | yes | no: this build has no ext4 write (above) | yes | yes | Only Linux or the image could clear it. No eMMC driver for this board was found under `driver/`, so today the image cannot |
| A file on a FAT partition | yes | `fatwrite`, `fatrm` | yes | yes | **The only place that also survives a power cut**; needs an SD card |
| The U-Boot environment | yes | no: the "nowhere" driver has no save (`env/nowhere.c`; `env/env.c`, `env_save`) | no | no | **No** |

The reset cause: U-Boot's source names the bits of `GLB_RST_ST`
(`arch/arm/include/asm/arch-rockchip/cru.h`, the enum under `CRU_GLB_RST_ST`;
`cru_rk3588.h` puts the register at offset 0xc04). 0 is a power-on reset, bits
0 and 1 a global reset, bits 2 and 3 a thermal reset, bits 4 and 5 a watchdog
reset. `arch/arm/mach-rockchip/cpu-info.c`, `get_reset_cause`, decodes them, and
`print_cpuinfo` puts the result in the variable `reset_reason`. Do not count on
that variable: `print_cpuinfo` is built only with `CONFIG_DISPLAY_CPUINFO`,
which upstream's `nanopc-t6-rk3588_defconfig` turns off. The setting of the
board's own build was not read, and its recorded `printenv` has no
`reset_reason` (help). A script would read the register itself.

Whether that works is open. Linux read 0x0 after a WDT0 reset and 0x0 after a
PSCI reset (mali, "Z1"), but by then the DDR loader, SPL, U-Boot and Linux had
all run, and any of them may have cleared it. Before the first kexec jump Linux
read 0x2 (mali, "The first jump"), so the word is not always 0 by then. The
value at the prompt was never read (handover, section 4 (d)). One read at the prompt straight after a WDT0
reset, and one after a PSCI reset to compare, would settle it.

The DRAM trap: U-Boot maps that range as cached memory
(`arch/arm/mach-rockchip/rk3588/rk3588.c`, `rk3588_mem_map`), and this build
has no `dcache` command. The image's entry cleans only its own window (t6-readme,
"What the image does itself"). So a mark written by `mw` may still sit in the
cache at `go` and never reach DRAM. Starting through `bootm` would flush the
cache first (`arch/arm/cpu/armv8/cpu.c`, `cleanup_before_linux`), but that path
has never started our image.

A mark that a power cut erases, the reset cause included, has a second
weakness. An image that hangs before WDT0 runs needs a power cut, and that cut
makes the board try the same image again. Only a mark on storage, or WDT0 armed
by the script, breaks that loop.

### How the other boards solve it

- **i.MX 8M Nano**: `tools/board/imx8mn-boot.cmd` keeps the boots left in a
  file on a FAT partition. It lowers the count and reads it back *before* the
  image starts. At zero it deletes itself and Linux boots
  (`docs/standalone-boot.md`, "NXP i.MX 8M Nano EVK").
- **STM32MP257F-DK**: `driver/tools/mp2-standalone/mp2-standalone.cmd` keeps
  the count in the saved environment, and saves it before anything is loaded
  (`docs/standalone-boot.md`, "STM32MP257F-DK").

Both spend the attempt first and start the image second, in storage U-Boot can
write. On the T6 only a FAT partition offers that. The Nano's script cannot be
copied as it is: it counts with `setexpr`, which this build lacks. One file per
boot left, deleted one at a time, needs no arithmetic.

## Candidate routes

### R0. Today: kexec, or a typed `go`

- **Writes:** kexec writes nothing under `/boot` (`docs/standalone-boot.md`,
  "NanoPC-T6"). The typed route writes `/boot/yakogl/<image>.bin`.
- **Undo:** `stage.sh undo`, from Linux. The boot path never changed, so any
  reset or power cut returns to Armbian.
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

In both, when our script decides for Linux it must itself load and `source`
Armbian's script, because the scan does not try a second one in that partition.
Armbian's script takes its paths from the `prefix` variable
(`config/bootscripts/boot-rockchip64.cmd`), so `/boot.scr` would have to set it.

- **Writes:** one script on the ext4 root, and the image in `/boot/yakogl`.
- **Undo:** R1b, delete the file; R1a, put the old file back. Both need a
  running Linux. Without one: U-Boot's prompt over the serial console, or a
  person with an SD card whose script boots Armbian, as `mmc1` is scanned first.
- **Hung image, script without a mark:** the same image starts after every
  reset. It is an **endless loop**, and so is a *good* image that ends in a
  reset. Linux never returns by itself.
- **Hung image, script with a mark in DRAM or a register:** the script could
  start the image only when no mark is there, and set the mark first. A reset
  then leads to Armbian, and a power-on leads to the image. This rests on the
  open points above: the mark must reach its place and survive a WDT0 reset.
  A pre-arm hang still loops across power cuts unless the script arms WDT0.
- **Hung image, script that reads the reset cause:** if `GLB_RST_ST` still shows
  a watchdog reset at that point (**unknown**), the script could go to Armbian
  after one, with no mark to write. An image that ends by PSCI `SYSTEM_RESET`
  would look like any other reset and start again. A power cut clears the cause,
  so a pre-arm hang loops as above.
- **Rule:** R1a breaks B3. R1b with `/boot/boot.scr.uimg` breaks B3 as
  written. `/boot.scr` is outside `/boot`, so it evades the letter of B3 and
  not its purpose.
- **Unknown:** whether an Armbian package update rewrites `/boot/boot.scr`
  (matters for R1a), and every open point of the mark
  and of the reset cause.

### R2. An `extlinux.conf`

The scan would find `/extlinux/extlinux.conf` or
`/boot/extlinux/extlinux.conf` before any script. None exists today (handover,
section 4 (a)).

**It cannot start `zephyr.bin` as it is.** extlinux loads the kernel to
`kernel_addr_r` and runs `booti` (`boot/pxe_utils.c`, `label_boot`). `booti`
moves our image to the start of DRAM, because bit 3 of its header flags is
clear (`arch/arm/lib/image.c`, `booti_setup`; t6-readme, "go, not booti"). The
image runs only at 0x10000000. `label_boot` uses `bootm` for a file in U-Boot's
own image format, which carries a load address. So a wrapped image might start;
that has never been tried.

- **Writes:** the `.conf` file, and a wrapped image.
- **Undo:** delete the file, from Linux. Without Linux, as in R1.
- **Hung image:** an **endless loop**. An extlinux file has no conditions: it
  cannot read a mark, count, or arm WDT0.
- **Rule:** B3, when the file is under `/boot`.
- **Unknown:** whether the wrapped form starts.

Other files the scan would take (an EFI program) have the same lack of a
condition and were not studied further.

### R3. Hooks in Armbian's own boot script

From `config/bootscripts/boot-rockchip64.cmd`:

- **R3a, `armbianEnv.txt`**: the script imports it as variables. It runs no
  command from it, so by itself it **cannot start the image**. Something on the
  board also rewrites this file (handover, section 5, "Board state after s1e").
- **R3b, `/boot/fixup.scr`**: the script sources this file, if it exists, just
  before it starts Linux. It is a hook meant for the user, and it **can** hold
  our commands. When it returns, Linux boots with no extra work.

For R3b:

- **Writes:** `/boot/fixup.scr`, and the image in `/boot/yakogl`.
- **Undo:** delete the file, from Linux. Without Linux, as in R1.
- **Hung image:** as R1: an endless loop without a mark, and the same open
  points with one.
- **Rule:** breaks B3 as written; no stock file changes.
- **Weakness:** the hook runs after Linux's device tree and ramdisk were loaded
  at 0x12000000 and 0x12180000 (handover, section 5), inside our image's
  window. An image file over 32 MiB overwrites them, so a failed load could no
  longer fall back to Linux. The hook is also skipped when a device-tree overlay
  failed to apply.
- **Unknown:** whether the script on the board has this hook.

### R4. An SD card that holds the script

`mmc1` comes first in `boot_targets`, so a script on a card runs before
Armbian's. The image stays in `/boot/yakogl` on the eMMC. The card needs one
FAT partition, as partition 1 or marked bootable, and **no boot loader**.

The script can spend an attempt first, as the Nano's does: delete one marker
file, check that it is gone, load the image from `mmc 0:1`, `go`. With no
marker left it returns, and the scan goes on to the eMMC and Armbian.

- **Writes:** the card's file system, and the image in `/boot/yakogl`, which is
  already allowed. No boot file on the eMMC.
- **Undo:** take the card out (a person, **no Linux needed**), or delete the
  script from Linux.
- **Hung image after the arm:** if WDT0 resets the board, the next boot has one
  marker less. After N boots Armbian is back. If WDT0 does not, a power cut
  does the same.
- **Hung image before the arm:** a power cut, which the farm can give
  (`nanopc-t6-power`; `driver/tools/uboot-t6/lease-route.md`, "Recovering a
  stuck board"). The marker is already gone, so there is **no endless loop**.
- **The product form** has no marker and starts the image at every power-on.
  It loops by design; taking the card out ends it.
- **Rule:** B1 needs the owner's word. It names "the microSD's boot
  partitions", and this route puts a boot script on a card partition that U-Boot
  boots from. This note reads B1 as meant for the loader and for a card that
  already boots a system, not for a card made for this purpose with no loader.
  The owner has to confirm that. Putting the card in is a person's action, once.
- **Unknown:** whether the slot is free; whether `fatrm` works here; and whether
  the boot ROM passes over a card with no loader. U-Boot's SPL first uses the
  device it came from (`arch/arm/dts/rk3588s-u-boot.dtsi`, `spl-boot-order`).

### R5. A changed U-Boot, or a saved environment

- **R5a, `saveenv` today**: not possible while the environment is loaded "from
  nowhere" (the table above). Armbian's configuration also names SPI flash as a
  place for it
  (`patch/u-boot/v2026.10/defconfig/nanopi6-series-rk3588s_defconfig`). That
  chip is optional on the non-LTS board (`rk3588-nanopc-t6.dtsi`, the comment at
  `&sfc`). Whether this board has one is **unknown**.
- **R5b, a U-Boot of our own**: it could have `wdt`, `dcache`, a boot count and
  a saved environment, which would solve the way back properly.

- **Writes:** the eMMC loader area, where U-Boot was read at sectors 64 to
  22799 (handover, section 5); or SPI flash.
- **Undo:** write the old loader back, from Linux. If the new one does not
  start, there is no Linux: a person with the boot ROM's USB mode. Whether the
  farm can reach that mode is **unknown**.
- **Hung image:** well covered, if the new U-Boot works. A bad U-Boot leaves
  the board dead until a person repairs it.
- **Rule:** breaks B1 (the loader) and B2 (the environment).

## At a glance

| Route | Starts our image by itself? | Writes | Undo without Linux | Hang after WDT0 is armed | Hang before | Rule |
| --- | --- | --- | --- | --- | --- | --- |
| R0 kexec, typed `go` | no | `/boot/yakogl`, or nothing | not needed | back to Armbian, if WDT0 resets | power cut, then Armbian (kexec: Linux's WDT0) | none |
| R1a edited `boot.scr` | yes | a stock file in `/boot` | console, or a rescue SD card | loop, unless a mark or the reset cause works (**unknown**) | power cut, then the same hang again | B3 |
| R1b added script | yes | one new file on the eMMC | the same | the same | the same | B3 (for `/boot.scr`, its purpose) |
| R2 `extlinux.conf` | not as `zephyr.bin`; wrapped **unknown** | one new file and a wrapped image | the same | loop, no mark possible | the same | B3 |
| R3a `armbianEnv.txt` | no | a stock file | - | - | - | B3 |
| R3b `fixup.scr` | yes, if the board's script has the hook | one new file in `/boot` | console, or a rescue SD card | as R1 | as R1 | B3 |
| **R4 SD card with a count** | yes | the card, `/boot/yakogl` | take the card out | Armbian after N boots | power cut, then Armbian after N boots | B1, if it covers such a card (owner to confirm); a person once |
| R5 own U-Boot or environment | yes | the loader area or SPI flash | USB recovery, a person | covered by design | covered by design | B1, B2 |

"Loop" means the board never returns to Linux without a person or the console.
For every "if WDT0 resets", see "Something must reset the board".

## What the route does not decide

- **WDT0 from U-Boot's state.** It must be proven before any route, with the
  image that arms WDT0 and never feeds it
  (`CONFIG_YAKOGL_NANOPC_T6_WDT_PROOF`) and a typed `go`, under the rule of
  handover, section 6.
- **How long the product runs.** Today's image stops feeding WDT0 after a
  lifetime of at most 3600 s (`driver/zephyr/lib/board/nanopc_t6/Kconfig`,
  `YAKOGL_NANOPC_T6_LIFETIME_S`). A product image needs a form without that
  end.
- **Reading the result.** The DRAM result region needs an arm block that the
  runner writes before the jump (runner, "The result region"). A power-on start
  has none, so the output is on the serial console only.

## What blocks any attempt now

- **The console.** The serial adapter of `nanopc-t6` stops passing bytes (issue
  #11874). The next U-Boot session must wait until the farm has repaired it
  (handover, section 4 (d), "State after session 8"). Without a console nobody
  sees what a script did, and nobody can stop autoboot.
- **The second board is not a substitute.** `nanopc-t6-2` has no console wired
  (handover, section 4 (d)). It also has no power switch on the farm; that comes
  from the farm's device rules, and no file of this tree records it. A hang
  there would need a person. It must never be used for this work.

## Recommendation of the author, not a decision

**R4, in the counted form.** It is the only route where U-Boot itself can spend
the attempt before the image starts, in a place that survives both a reset and
a power cut. It changes no boot file on the eMMC, and its undo needs neither
Linux nor a console. Its price is one visit by a person to put a card in.

If no card may be used, R1b is next. It should wait until WDT0 is proven from
U-Boot's state and a prompt session shows one way to recognise a WDT0 reset:
either `GLB_RST_ST` read after it, or a mark in DRAM or an `os_reg` word that
survives it. Neither outlives a power cut for certain, so R1b also needs the
script to arm WDT0. R2 and R3a do not do the job. R5 risks the board for
something R4 gives without that risk.

With either answer the order is: the console is repaired, WDT0 is proven by a
typed `go`, then the script is written and tested on the host, then one counted
boot.

## The question for the owner

Which route may we prepare for the NanoPC-T6, to be tried only after its
console is repaired?

Options: R4, an SD card put in once by a person, confirming that rule B1 does
not forbid a boot script on it (recommended) | R1b, one added
script on the eMMC, widening rule B3 | R5, a U-Boot of our own, lifting rules
B1 and B2 | none, stay with R0
