<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# kexec_zephyr

**Development only.** A result counts only when the board's boot loader
started the image: U-Boot on the Verdin boards (`docs/standalone-boot.md`,
`tools/board.sh`). This tool is the fast development route; `tools/board.sh`
uses it as its `kexec-dev` backend, whose verdict line says DEV and is never
a result row. `board_lock.sh` (below) is the lock every `tools/board.sh` run
takes.

Boots a Zephyr AArch64 image on the Verdin AM62P straight from Torizon Linux,
using the `kexec_load` system call (the board's kernel has `CONFIG_KEXEC=y` but
no kexec-tools). No serial console or U-Boot access is needed: the image is
placed at its link address and the kernel jumps to it with the MMU off.

```sh
# host: freestanding (no libc or sysroot needed): clang compiles and the Zephyr SDK's linker links
# (ZEPHYR_SDK_INSTALL_DIR names the SDK)
clang --target=aarch64-linux-gnu -O2 -static -nostdlib -ffreestanding -fno-stack-protector -c driver/tools/kexec-zephyr/kexec_zephyr.c -o kexec_zephyr.o
"$ZEPHYR_SDK_INSTALL_DIR"/gnu/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-ld.bfd -m aarch64elf -static -o kexec_zephyr kexec_zephyr.o
rm kexec_zephyr.o
scp kexec_zephyr build/zephyr/zephyr.bin torizon@<board>:/tmp/
# board
sudo rmmod pvrsrvkm          # the stock GPU driver must let go of the GPU
sudo /tmp/kexec_zephyr /tmp/zephyr.bin
```

`kexec_run.sh` does the copy, the `rmmod` and the jump in one go, and first
waits for the board's boot to settle (a jump during early boot sometimes gave
a Zephyr that never reached its console):

```sh
BOARD_HOST=torizon@<board> driver/tools/kexec-zephyr/kexec_run.sh build/zephyr/zephyr.bin
```

The image is `zephyr.bin` from a build with `CONFIG_AARCH64_IMAGE_HEADER=y`
(the `verdin_am62p/am62p54/a53` board in `driver/boards/toradex/` sets it); the default load
address 0x82000000 is that board's `zephyr,sram` base.

Linux comes back when Zephyr resets the SoC (`sys_reboot`, or the RTI
watchdog): U-Boot runs its normal `bootcmd`. DDR does NOT survive that reset
(see below), so a Zephyr log or result has to leave the board another way
(the UART, or the panel for a camera).

## NanoPC-T6 (RK3588): nanopc-t6.sh

`nanopc-t6.sh` kexecs a `nanopc_t6` image out of Armbian with this loader
(Armbian ships no kexec-tools, and kexec-tools' arm64 loaders would not place
a Zephyr image at its link address anyway). Without `--go` it checks the
image and the board read-only and prints the plan; it refuses an image
without the board glue's watchdog marker, because Armbian leaves the T6's
watchdog stopped and only the image arms it. The facts, the memory window
and the first board procedure are in `driver/docs/nanopc-t6-mali.md`, "Z1".

```sh
BOARD_HOST=root@<t6> driver/tools/kexec-zephyr/nanopc-t6.sh build/t6_hello/zephyr/zephyr.bin        # dry run
BOARD_HOST=root@<t6> T6_HAND=<name> T6_RECORD_DIR=<dir> \
  driver/tools/kexec-zephyr/nanopc-t6.sh build/t6_hello/zephyr/zephyr.bin --go [--no-linux-wdt]   # the jump
```

`--go` refuses without `T6_HAND` (the person at the power switch for this
run), `T6_UART` (the host tty on the debug UART, only ever read: Armbian
has a root shell on it) and `T6_RECORD_DIR` (where the run's record goes:
the hand, the UART, `dmesg -w`
up to the jump, the new Linux's `dmesg`, and `GLB_RST_ST`, `GLB_RST_CON`,
WDT0 `CR` and `TORR` before and after). It reads the board's state again
under the board lock. Then, before it copies anything, it proves the UART
path: a temporary capture reads `T6_UART`, the board writes one marker line
with a per-run nonce to its serial console (the `console=ttyS` entry of its
kernel command line), and the capture must read that line back within 5 s.
Otherwise it refuses (exit 3, no record directory) and names the bytes the
capture read, whether the board's write succeeded, and the wire from the
debug header to the host's adapter as the first thing to check (2026-11-22:
a jump whose `uart.log` stayed at 0 bytes). The host never writes to
`T6_UART`. The record says the marker was read back; the marker line
itself is not in `uart.log`. `T6_UART` may also be the network serial
adapter on the debug UART ("The debug UART over RFC 2217", below). By default it opens `/dev/watchdog0` for the jump, so
Linux's dw_wdt covers the image's pre-arm window (the script's header says
why that holds), and it jumps only after the board has read `WDT_CR.WDT_EN`
back as 1 after the open: the record carries that line ("linux-wdt: WDT_EN
proof ..."). `--no-linux-wdt` jumps without it. The first jump (2026-10-19,
without it) stopped before any output and held the board until its power was
cut. A WDT0 timeout brings this SoC back into Armbian (measured 2026-10-19:
`driver/docs/nanopc-t6-mali.md`, "The watchdog proof and the trap").

A gl_test or glmark2 image needs no `T6_UART`: it keeps its result lines in
DRAM across the reset, and `--go` arms that region, reads it over ssh when
the board is back and exits 0 only when the run in it passed
(`docs/notes/mali-t6-runner.md`, "nanopc-t6.sh: gl_test and glmark2 without
the console").

The image does not set the CPU clock: it runs at the frequency Linux's
cpufreq governor left on the CPU at the jump (issue #11468). So the dry run
prints, and `--go` records right before the jump, the cpufreq facts of the
CPU the jump runs on (CPU 0 on the crash route; `reboot_cpu` on the normal
route): the governor, the driver, `scaling_cur_freq`, `scaling_min_freq`,
`scaling_max_freq`, `scaling_available_frequencies` and `cpuinfo_cur_freq`
("cpufreq: before the jump: ..."), and the jump command reads
`scaling_cur_freq` once more right before `kexec_zephyr` ("cpufreq: at the
jump: ..."). `T6_CPU_KHZ=<one of the steps>` holds that policy at one step
for the jump: the board sets `scaling_min_freq` and `scaling_max_freq` to it
and reads `scaling_cur_freq` back until it is the step (at most 5 s). A
value that is not a step is refused before anything changes, and the
refusal lists the steps. A hold that does not take, a jump the board
refuses and a jump that does not happen write the old min and max back.
Without `T6_CPU_KHZ` nothing is written. `t6-cpufreq.sh`, beside this, does
the reads and writes on the board; its header says why the jump runs on
that CPU.

The later probes go through the same script the same way: build the
`t6_fw` (Z3) or `t6_submit` (Z4) image and pass its `zephyr.bin` in place of
`t6_hello`'s, dry run first. `t6-verdict.sh` then judges the `uart.log` the
`--go` run leaves in `T6_RECORD_DIR`, with the probe name as its first
argument:

```sh
driver/tools/kexec-zephyr/t6-verdict.sh t6_submit <T6_RECORD_DIR>/uart.log
```

It prints one line per expected line (ok, differs or missing) and ends with
`VERDICT <probe> PASS` (exit 0) or `VERDICT <probe> FAIL (<n> of <m>)` (exit
1); exit 2 is a usage error. A `t6_submit` run that stops, whether the sync
wait times out, Z3 stops or the watchdog resets the board during Z4, never
reads PASS. `bash driver/tools/kexec-zephyr/t6-verdict-test.sh` checks the
verdict against the fixtures in `testdata/` (`t6_submit-*.uart`: a passing
run and the stopped ones) on the host, with no board. What each run does and
which lines it must print are in `driver/docs/nanopc-t6-mali.md`, "Z3 board
procedure" and "Z4 board procedure"; they are not repeated here. Both runs
need the owner's go-ahead and someone at the power switch, and neither has
been run on the board.

The crash route's interrupt check (`crash_irq.h`, last step before the
panic) refuses the jump while `/proc/interrupts` has a row with a handler on a
chip not measured with the crash route. The list depends on the board, picked
from the device tree's `compatible`: the NanoPC-T6's list is `GICv3`,
`GICv3-23`, `ITS-PCI-MSI-*`, `ITS-PCI-MSIX-*` and `rockchip_gpio_irq`; a board
whose compatible has `fsl,imx8mp` (the Armadillo-X2) adds `gpio-mxc` and
`irqsteer`, both MMIO chips whose bus lock does not sleep (the X2 went
through the crash route with them on 2026-11-06 and 2026-11-11, before the
check existed; the first jump with the list is to be watched on its console).
Any other chip stays refused. `crash_irq_selftest.sh` tests both lists on the
host.

The X2's list is measured. On 2026-11-27 (Linux 6.12.105, read only over
ssh), `/sys/kernel/irq/*/chip_name` on the X2 named three chips and no others:
`GICv3`, `gpio-mxc` and `irqsteer`. The check, built from `kexec_zephyr.c` and
run alone on the board with no jump, passed with "every row with a handler is
on a measured chip". The PMIC's `pca9450-irq` is let through on purpose. It
is the name of a handler on a `gpio-mxc` row, not a chip: the pca9450 driver
requests a plain threaded interrupt and adds no regmap-irq chip. The RK806
hazard was the sleeping bus lock of the interrupt's own chip. Here that chip
is `gpio-mxc`, whose bus lock does nothing, and the PMIC's I2C reads run only
in the handler's thread, which never runs once the panic has turned
interrupts off on its one CPU. So nothing is unbound on the X2. The
`rk805-pwrkey` step finds no such driver there and goes on. A kernel that
gave the PMIC an interrupt chip of its own would show that chip's name in
the row, and the check would refuse it.

The display probe `t6_display` (step D2, `driver/docs/nanopc-t6-display.md`,
section 2 route (a)) adopts the picture Linux leaves running, so it needs the
crash route (`--crash`: `kexec --crash` into a `crashkernel=` reservation that
holds the image window), not the normal kexec. The adopt accepts two modes,
1024x768 and 1920x1080 at 60 Hz, so before the jump `--crash --go` runs
`t6-kms-mode.py` (beside this) on the board: it holds the mode Linux runs on
HDMI-A-1 when it is one of the two (no size change), else it sets 1024x768
and holds that. The script reads VP0's mode back from Linux and jumps only
when it is the mode held; otherwise it stops the holder by its pid and
Linux's own mode comes back (section 2(a), "The mode before the jump"). Its
record is judged with `t6-verdict.sh t6_display` against the mode it found
(fixture `testdata/t6_display-pass.uart`; `t6-verdict-test.sh` makes the
1920x1080 record from it). The
display probe `t6_cold` (step D8, section 2 route (c)) brings the display up
from cold, so it takes the normal route, which turns Linux's display off.
Its record is judged with `t6-verdict.sh t6_cold` (fixtures
`testdata/t6_cold-pass.uart` and `testdata/t6_cold-stop4.uart`, an image
built to stop after stage 4): the stop the image was built with chooses the
lines, and its `t6_cold: mode` line the mode's values (1024x768 or
1920x1080; a record without the line is of a build before the option and is
judged as 1024x768). Each stage prints its line before its first register access, so a
run that hangs ends with the stage it hung in; its record has no
`t6_cold: chain rc` line, and the verdict's `ends` line names that stage
(or the reads before the chain, when it hung there). `nanopc-t6.sh` has nothing per probe: a run's bound comes from the
image's watchdog marker (`lifetime_s` and the period). The verdict
judges the UART lines only: whether the display shows the four quadrants
and the white border in the right places is the person's answer.

`tools/board.sh nanopc-t6 run <zephyr.bin> <logdir>` runs an image through
this script the way the other boards run (backend `kexec-dev`, so the verdict
line says DEV). It calls `nanopc-t6.sh <zephyr.bin> --go` with
`T6_RECORD_DIR` set to the run directory, `BOARD_UART` (or `T6_UART`) as
`T6_UART` and `BOARD_SCREEN` (or `T6_SCREEN`) as `T6_SCREEN`, and with
`T6_CRASH=1` it adds `--crash`, this script's crash route
(`driver/docs/nanopc-t6-display.md`, section 2(a)). A run needs the UART,
the screen (the capture unit on the HDMI output; crash route only) or both,
and each one set is proven before the load (section 2(a), "The screen
path"); every refusal stays this
script's, and the lock is this script's
too (board.sh takes only its board lease, which waits no longer:
`LOCK_WAIT` 0). The run's verdict comes from the `uart.log`: for a probe
(`<probe>: build` in it) it is `t6-verdict.sh`'s PASS or FAIL, for a sample
its result line (`gl_test: all:`, `deqp: summary:`). `<logdir>` must be
outside any checkout, as `T6_RECORD_DIR` must. The runner's other options
(`T6_CPU_KHZ`, `T6_ALLOW_SESSIONS`, `SCREEN_PROOF_S`) reach it through the
environment: board.sh passes its own environment on.

```sh
BOARD_HOST=root@<t6> tools/board.sh --dry-run nanopc-t6 run build/t6_hello/zephyr/zephyr.bin <logdir>   # prints, touches nothing
BOARD_HOST=root@<t6> BOARD_UART=<tty> T6_HAND=<name> \
  tools/board.sh nanopc-t6 run build/t6_hello/zephyr/zephyr.bin <logdir>                              # the jump
BOARD_HOST=root@<t6> BOARD_UART=<tty> T6_HAND=<name> T6_CPU_KHZ=1800000 \
  tools/board.sh nanopc-t6 run build/t6_hello/zephyr/zephyr.bin <logdir>                              # the jump, CPU clock held at 1.8 GHz
BOARD_HOST=root@<t6> BOARD_UART=<tty> T6_HAND=<name> T6_CRASH=1 \
  tools/board.sh nanopc-t6 run build/t6_hello/zephyr/zephyr.bin <logdir>                              # the jump, crash route
BOARD_HOST=root@<t6> BOARD_SCREEN=<unit> T6_HAND=<name> T6_CRASH=1 \
  tools/board.sh nanopc-t6 run build/t6_display/zephyr/zephyr.bin <logdir>                            # seen through the HDMI capture
```

### The debug UART over RFC 2217

The T6's debug UART (UART2, 1500000 8N1) can be wired to a network serial
adapter that speaks RFC 2217 instead of a USB adapter on the host. The
adapter stores 115200; each session must set 1500000 itself, and it takes
one client at a time. The three T6 runners (`nanopc-t6.sh`,
`../uboot-t6/prompt-reads.sh`, `../uboot-t6/prompt-go.sh`) take it as

```sh
T6_UART=rfc2217://<host>:<port>   # in the environment, as with a tty
```

With `--go` a runner runs itself again through `t6-uart-rfc2217.py`
(`run -- <command>`). That tool:

- reads the address from `T6_UART` only (never from its command line) and
  never prints it; the runners' messages and records say "the debug UART
  over RFC 2217" and the pty's path;
- sets 1500000 baud, 8 data bits, no parity, 1 stop bit and no flow control,
  and requires the adapter's answers to say exactly that; otherwise it
  exits 40 and the runner does not start (41: the tool failed during the
  run);
- gives the runner a pty as `T6_UART` (and `T6_UART_RFC2217=1`), raw with
  no echo before any byte is relayed, and holds no fd of the pty's slave,
  so the runners' own checks (`fuser`, `stty` read-back, `TIOCEXCL`, the
  UART proof by a marker line) run unchanged on it;
- drops the board's bytes while no process has the pty open, and flushes
  what a reader left unread when it closes, so no old boot's lines reach
  the next reader;
- doubles 0xff (telnet IAC) both ways;
- opens a lost connection again, sets the line again, and prints one
  line with the time and the length of the gap (the gap's bytes are lost);
- tells a silent link from a silent board (issue #11686). The adapter's
  stream can stop for good while the TCP connection stays open. After 5 s
  with no byte (`T6_UART_SILENT_S`), the tool asks the adapter for its
  baud rate (RFC 2217 SET-BAUDRATE with the value 0). This is a telnet
  command to the adapter, not data: no byte of it reaches the board. If
  there is no answer within 3 s (`T6_UART_ANSWER_S`), or the answer is not
  1500000, the tool drops the connection, opens it again and sets the line
  exactly as the first time. The answer 1500000 only shows that the adapter
  and the connection work: the board may be silent, or the adapter may have
  stopped reading the board, and the answer cannot tell these apart. Such
  answers print nothing during the run; one line at the end counts them;
- writes each line about the connection (lost, dropped, set again) to
  stderr and also into the runner's stream, as a line of its own that
  starts with `#### t6-uart-rfc2217:`. So `uart.log` shows where its hole
  is, and the line cannot be read as the board's output;
- passes SIGTERM and SIGHUP to the runner, SIGINT to its process group, and
  waits for it: a runner is never killed between the steps of a jump;
- exits with the runner's status and leaves no process or file behind.

A dry run does not connect; it says that `T6_UART` is an RFC 2217
address. `python3 -I t6-uart-rfc2217.py --self-test` proves each point
against a made-up adapter on 127.0.0.1, and `board_lock_selftest.sh` runs
it and a `nanopc-t6.sh --go` through it on its fake board. Through
`tools/board.sh nanopc-t6`, `BOARD_UART=rfc2217://<host>:<port>` is handed on
as `T6_UART` the same way.

### The U-Boot route: `T6_ROUTE=uboot t6-verdict.sh`

`t6-verdict.sh <probe> <uart.log>` judges a T6 record from either start. The
route is the environment variable `T6_ROUTE`: `kexec` (the default,
`nanopc-t6.sh`) or `uboot` (U-Boot's `go`, `../uboot-t6/prompt-go.sh`; the
session itself is in `../uboot-t6/README.md`); another value is a usage error
(exit 2). The script does not detect the route from the log: whoever starts it
sets it, and a record read as the wrong route FAILs (never passes). Its
header comment and `t6-verdict-test.sh` are the source of every rule below;
the fixtures are in `testdata/`.

How the routes differ, for every probe:

| Line | kexec | uboot | Fixture |
|---|---|---|---|
| `T6:G go: SCTLR_EL2 0x.. -> 0x..` (after `T6:A`) | none allowed | required: the first value has M, C or I set, the second has all three clear and equals `T6:A`'s SCTLR_EL2; window `0x10000000-0x20000000` | `t6_hello-uboot-pass.uart` (a kexec record read as uboot misses it: `t6_hello-pass.uart`) |
| GICv3 CPU interface line | required | not judged (U-Boot does not touch the CPU interface) | same pair |
| `T6:A` SCTLR_EL2 | M, C, I clear | M, C, I clear | same pair |

`T6:A` is judged with or without the trailing ` CNTFRQ_EL0 <decimal>`
(images built before `banner_a_el2` printed it have none): the template is
the form the record's own `T6:A` line has, and a non-decimal value differs on
either form. The fixtures all carry the field; the no-field form is the test's
own copy with the field cut (`t6_hello-pass.uart` on kexec,
`t6_submit-uboot-wdt0-pass.uart` on uboot).

What each probe needs on the U-Boot route (the rest of a probe's lines are
the kexec ones):

- `t6_hello`: the `T6:G` line above (`t6_hello-uboot-pass.uart`).
- `t6_gpu`: the `RK806 at hand-over` line says whether U-Boot left the GPU
  supply (DCDC1, `vdd_gpu_s0`) on or off, because nothing there enabled it.
  Off needs `clock set: kept ..`, then `vdd_gpu_s0 enable: frame sent`;
  on needs the same clock line and `enable: not sent`. A `kept 1` clock set
  is the keep outcome, `kept 0` the move (`wrote CLKSEL_CON(158) 0x40ff0024`
  read back `0x1f24` in the move fixture). A refused clock set stops the run
  with a stop line before `t6_gpu: PASS`, so the verdict is FAIL. A word
  other than `on`/`off`, or the enable line that does not match the supply,
  is FAIL. Fixtures: `t6_gpu-uboot-supply-on-pass.uart`,
  `t6_gpu-uboot-supply-off-pass.uart`, `t6_gpu-uboot-move-pass.uart`,
  `t6_gpu-uboot-clock-refused-stop9.uart` (FAIL). The kexec table predicts
  the supply on and no enable line, so a supply-off record read as kexec
  FAILs on the supply line.
- Any probe: a `t6: CNTFRQ_EL0 0` line (the glue refused a zero counter
  frequency at entry) is FAIL on either route, naming that refusal. Fixture:
  `t6_gpu-uboot-cntfrq-zero-stop.uart`.
- `t6_fw`, `t6_submit`: a pass prints none of `gpu_up`'s hand-over lines, so
  the supply on and off read alike. A run that stopped in Z1 (Z3 step 3)
  prints Z1's record, and then the supply, clock-set and enable lines are
  judged for form only (`table_z1_stop`); the stop line is a differing line,
  and a `PASS` line edited over a stopped run still FAILs. The test builds
  these records from `t6_fw-pass.uart`, `t6_fw-z1fail.uart`,
  `t6_submit-pass.uart` and `t6_submit-z3-stop.uart` behind U-Boot's header;
  there is no stored fixture for them.
- `t6_cold`: the `VIDEO` line of the chain may read HPD 0 or 1 (a display
  fed from the board's 5 V that the image switches on has not raised
  hot-plug when the chain ends); on kexec it must be 1. The `HPD 1` line
  after the hold stays required, and is the proof of a connected display.
  Fixture: `t6_cold-uboot-hold90-pass.uart`; the same record read as kexec
  FAILs, an HPD of 2 or an HPD 0 after the hold FAILs on either.
- `triangle`: the `VIDEO` line of the cold chain may read HPD 0 or 1, as
  `t6_cold`'s; on kexec it must be 1. The board layer's read-backs after the
  hold are required there, with `HPD 1` among them: the proof of a connected
  display on this route (on kexec they are judged when the record has them;
  the records of images before them have none). The hold line is the
  record's own, 60 s or longer. Fixtures: `triangle-uboot-hold90-pass.uart`
  (the board record of a go run: the chain's HPD 0, HPD 1 after the 90 s
  hold) and `triangle-uboot-cold-pass.uart`, `triangle-uboot-adopt-pass.uart`
  (the kexec parts behind U-Boot's header, with the read-backs; the kexec
  forms are `triangle-cold-pass.uart` and `triangle-adopt-pass.uart`). Read
  as kexec they FAIL.

A WDT0 return. An image that WDT0 resets instead of PSCI `SYSTEM_RESET`
prints no reset line, so the record's end differs. The script treats a record
as a WDT0 return only when all of these hold:

1. the route is `uboot`;
2. no line of the record contains `PSCI SYSTEM_RESET at`;
3. a line of the form `<probe>: PASS` (`PASS` at the end, or followed by
   `:` or a space) is followed by a line that starts a boot banner, `DDR V<digit>`
   or `U-Boot <digit>`.

The script then puts the reset line the probe's table expects in front of
that banner (`t6: <probe> done: PSCI SYSTEM_RESET at 0 ms (0 feeds)`; for the
triangle `t6: board: run over: ...`) and judges the record as usual. A
hung image has no `PASS` line, so nothing is inserted: the lines after where
it stopped are missing and the verdict is FAIL naming them, never PASS. On the
kexec route there is no such allowance. Fixtures:
`t6_submit-uboot-wdt0-pass.uart` (PASS),
`t6_submit-uboot-wdt0-hung.uart` (FAIL, 13 lines missing, from Z4a on) and
`t6_submit-uboot-wdt0-hung-z4.uart` (FAIL, 10 missing, from Z4d on); the pass
record read as kexec FAILs.

## The Armadillo-X2: `tools/board.sh x2`

The Armadillo-X2 has the Verdin i.MX8MP's SoC and GPU under Armadillo Base OS.
`tools/board.sh x2` has one backend, `kexec-dev`: the crash route into the
`crashkernel=256M@0x60000000` reservation of the board's kernel command line,
the window `armadillo_x2/mimx8ml8/a53` links into. Every x2 run is therefore a
development run (the direct boot is an unrun plan,
`docs/notes/x2-direct-boot.md`).

```sh
# host, once per checkout: the loader and the record tool (never committed).
# ZEPHYR_SDK_INSTALL_DIR names the Zephyr SDK; no AArch64 Linux GCC, libc or lld is needed.
(cd driver/tools/kexec-zephyr &&
 for t in kexec_zephyr snvs_lpgpr; do
   clang --target=aarch64-linux-gnu -O2 -static -nostdlib -ffreestanding -fno-stack-protector -c $t.c -o $t.o &&
   "$ZEPHYR_SDK_INSTALL_DIR"/gnu/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-ld.bfd -m aarch64elf -static -o $t $t.o &&
   rm $t.o || exit 1
 done)
BOARD_HOST=root@<x2> tools/board.sh x2 status
BOARD_HOST=root@<x2> tools/board.sh x2 run build/x2/gl_test/zephyr/zephyr.bin <logdir>
```

What differs from the Verdin's crash route, each read on the board on
2026-11-06 (Armadillo Base OS 3.24-at.3, kernel 6.12.105):

- **root, no sudo.** root logs in over ssh and there is no `sudo`, so no
  wrapper is installed: the run starts the loader itself,
  `kexec_zephyr zephyr.bin 0x60000000 --crash`.
- **Nothing is installed.** `/` is an overlay over a tmpfs and `/tmp` is a
  tmpfs. Each run copies the loader, `snvs_lpgpr` and the image into
  `/tmp/yakogl-kexec`; the reboot that ends the run removes them, so the
  record tool is copied again before the record is read. `/var/tmp` is on the
  eMMC, so the board lease (`/var/tmp/yakogl-board.lease`) survives the reboot
  as on the other boards.
- **The record is LPGPR1..3, through `/dev/mem`.** The kernel has no nvmem
  driver for the SNVS LPGPR (`CONFIG_NVMEM_SNVS_LPGPR` is not set), so
  `snvs_lpgpr` reads and writes the four registers; that works with
  `CONFIG_IO_STRICT_DEVMEM=y`. LPGPR0 holds U-Boot's boot count (it read
  `dead0002`), so an X2 image stores w0..w2 in LPGPR1..3 and no w3
  (`CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0`). The runner clears LPGPR1..3
  (the selector `SEL` goes into LPGPR2), writes LPGPR0 back as it read it, and
  records the result as the three words `w0 w1 w2` (`snvs.txt`): no value
  stands in for w3, and `yakogl-tools record --words 3` (which `board.sh`
  uses for a three-word record) prints every field of w3 as `-`. What that
  costs, from `gc_result.h` and `deqp_snvs.c`: a DEQP row record loses the
  cases begun and the first failing name check (begun is derived as
  pass + fail + notsup + other, so a case that began without a result is not
  counted), DEQP_CASES its GPU resets, and the DEQP_FAILS pages hold four
  names instead of six (the X2 image writes them so, `GC_RESULT_DEQP_FAILS_PER_PAGE`).
  Decision: an X2 tree names its failing cases from those shorter pages in the
  selector form (`TREE_IMAGE`): a row whose cases are not all Pass or
  NotSupported boots pages p0, p1, ... and `results_tsv` reads
  `ceil(n / 4)` of them, `n` being the count page p0 itself stores (w0's low
  byte: every case that is neither Pass nor NotSupported, a Fail and any other
  status such as a crash or a timeout alike, so `failed + other` of the row);
  a page below that count that did not finish shows as `PAGE<k>-ABSENT`. That
  is because the record is the only result a run without
  `BOARD_UART` has; with a console (`NAMES=0`) the names come from
  `tools/cts/deqp-uart-tally.py` instead and no page boots are spent.
  Run directories written before `15e7d174` hold a stand-in fourth word
  `00000000` in `snvs.txt` and `rec0`; `board.sh` drops it (`rec_args`) and
  decodes those records as three words too.
- **OpenRC, not systemd.** The boot has finished when the runlevel is
  `default` and no `openrc` process is left; the readiness read waits for
  that for up to 40 s. There is no remoteproc entry for the M7.
- **A running container refuses the run.** The crash route ends every
  process without a shutdown.
- **The console is opt-in.** UART2 is on the board's own USB serial adapter
  (CON6). With `BOARD_UART` set (a local device or a bridge's `host:port`)
  the run captures it as an i.MX8MP U-Boot run does; without it the record is
  the only result. A character sent to that console while the board boots
  stops U-Boot at its prompt, so the capture only reads.

The image must carry the watchdog marker `gc_wdog_arm: armed`
(`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`): the board has no remote power control,
and `board.sh` refuses an image without it.

State (2026-11-07): `status`, `probe` and every step of `run` before the jump
ran on the board for two images built from main `98251549`: gl_test
(`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 0`, sha256
`87a2fbca`) and the dEQP-GLES2 table image (`IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh <name> 'dEQP-GLES2.info.*' --table
tools/cts/imx8mp-full-tree.txt`, 29 rows, sha256 `fa58a962`). Both carry the
marker and the Image header, end below `0x70000000` (`0x62d1f000` and
`0x6d3a1000`) and pass `--dry-run x2 run`. On the board: the readiness read
(OpenRC settled, no `kexec_zephyr`, no container, crash window 268435456,
`kexec_crash_loaded` 0), the copy of the tools, the record cleared (`SEL=0`
for gl_test, `SEL=1` for dEQP) and read back as `dead0002 00000000
5345000<SEL> 00000000` with LPGPR0 unchanged, and the image's sha256 read back
equal to the host's. The jump was not taken; the record was written back as
found and the copies removed. `status` exits 1 when `/tmp/yakogl-kexec` is
absent (its last command is busybox `ls` of it), after printing every read.
The crash route ran on this board before from commands typed by hand (the
header of `driver/boards/atmark/armadillo_x2/armadillo_x2_mimx8ml8_a53.dts`).
The first jump through `board.sh` was made on 2026-11-06 (main `f1eae634b44d`,
gl_test case 0 built with `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh
<name> 0`, run as `SEL=0 tools/board.sh x2 run`): rc=0, verdict=done,
boot_verdict=complete, record `594b010e,0000ff01,00000005,00000000` (case 0
triangle pass; w3 is not stored on this board), ssh back 26 s after the jump,
U-Boot reporting "reset cause: watchdog", LPGPR0 unchanged. Two points that run
did not show: `gc_wdog_arm: armed` is printed before the UART2 console's first
line, so the console does not prove the arm, and the image resets the SoC
itself at the end, so WDOG1 expiring on a hung image has not been seen here.
Whether WDOG1 resets a hung image on the X2 is still open: the proof image
(main `22265e87`, `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 0
-DCONFIG_GC_BOARD_WDOG_PROOF=y`, which never feeds WDOG1 and stores record tag 3)
carries the marker and passed the dry run, `status` and `probe` on the board,
but has not been jumped, because no person was declared at the board for it.

## The loader refuses to jump without a running watchdog (AM62P)

A Zephyr image entered this way has exactly one way back: the RTI watchdog
Linux left armed. The SoC code feeds it for a bounded time
(`SOC_AM62PX_A53_FEED_INHERITED_WDT_SECONDS`) and then lets it reset the SoC --
but only if it is already running. If it is not, the feeder logs "RTI watchdog
not running, nothing to feed" and returns, and an image that hangs holds the
board until someone cuts the power. That happened on 2026-09-23: a Qt Quick 3D
demo was jumped to about 20 s into Linux's boot, hung, and its picture was
still on the panel hours later.

So `kexec_zephyr` reads MAIN RTI0's DWDCTRL (0x0e000090) through `/dev/mem` on
an AM62P (`ti,am62p5` in the device tree) and refuses the jump unless it reads
0xa98559da ("enabled"), exit status 3. `--no-watchdog` (or
`BOARD_NO_WATCHDOG=1` for `kexec_run.sh`) skips the check for a deliberate
experiment. On other SoCs it checks nothing and says so. `kexec_run.sh` also
waits for `systemctl is-system-running --wait` first; whether Torizon has
always armed the watchdog by then is not measured yet (the check makes that
question safe to get wrong). A runner that calls the loader itself should do
the same. The durable fix is for the image to arm the RTI itself when it finds it
stopped (the SoC code, not this repository).

## What a previous Linux leaves behind (Verdin AM62P, Torizon 7.6.1)

- The GICv3 CPU interface stays in split EOI/deactivate mode; a Zephyr image
  must clear `ICC_CTLR_EL1.EOImode` before it enables interrupts (the
  A53 SoC hook does), otherwise each interrupt is delivered once and the
  kernel hangs in its first timed wait.
- The K3 RTI watchdog (60 s, 50 % window) keeps running and cannot be
  stopped: service it in the open window (down counter below half the
  preload) or the SoC resets 30..60 s after the jump. The watchdog is also
  the only way back: nothing can reset the board remotely, so an image that
  halts one CPU on a fatal error while a timer on another CPU keeps feeding
  the watchdog hangs the board until someone cuts the power. Give the feeder
  a bounded lifetime (`SOC_AM62PX_A53_FEED_INHERITED_WDT_SECONDS`) and stop
  it from the fatal-error handler.
- `tidss` has a shutdown callback, so the panel is off when Zephyr starts;
  runtime PM may have powered I2C1 down. Both are handled by the AM62P
  board files (`driver/zephyr/lib/board/am62p/app.overlay`: the display
  nodes and the `yakogl,tisci-power-on` node that switches I2C1 on).
- DDR does not keep its contents across the warm reset, so a RAM console or
  a result buffer cannot be read back from Linux afterwards; use the UART.

## Bus masters left running by Linux

The kexec path does not stop devices. The CPSW Ethernet receive DMA kept writing
frames into its old buffers after the jump, which by then were Zephyr's rodata
(2026-09-16, seen as text/rodata pages changing to `45 00 ..`/ARP/broadcast-MAC
words). The tool now takes the interface (`ethernet0`, `eth0` or `end0`) down
through rtnetlink right before the jump and ignores SIGHUP/SIGPIPE so it survives
the ssh session dropping with the link. Unbinding the driver instead oopses in
`free_netdev` on Torizon 7.6. Add other bus masters to `quiesce_bus_masters()`
as they are found.

## board_lock.sh: one board, several sessions

Every kexec runner used to open the shared lock and block on it:

```sh
exec 9>"$LOCK"
flock 9
```

That prevents two runs at once and nothing else, and a shared board produces
two failures it does not touch. Both were measured here on 2026-09-21.

**Waiting for ever.** Eight runs queued on the one lock, the oldest waiting 25
minutes. Each would have taken its turn long after the session that started it
had moved on, kexecing a board somebody else was by then using.

**Holding for ever.** One runner held the lock for 30 minutes and every other
session stopped. Its own wait loop had a 560 s cap, so the cap did not fire --
which is the point: a script cannot be relied on to bound itself at exactly the
moment it has gone wrong.

`board_lock.sh` bounds both. Source it in place of those two lines:

```sh
-exec 9>"$LOCK"
-flock 9
+. "$REPO/driver/tools/kexec-zephyr/board_lock.sh"
```

The runner keeps its own `$LOCK`, which is taken as the default, so that is the
whole change. Sourcing acquires the lock; `LOCK_WAIT` (2700 s) gives up rather
than queueing, and once the lock is held a watchdog kills the run after
`HOLD_MAX` (900 s) however wedged it is. Set `BOARD_LOCK_NO_ACQUIRE=1` for a
script that only reads the board and wants the helpers.

Without `LOCK`, the lock is per board: `board-<12 hex digits of
sha256(BOARD_HOST)>.lock`, so runs on different boards do not queue behind each
other and the file name carries no address. Keep one spelling of `BOARD_HOST`
per board (an alias and an address would be two locks). Sourcing it with
neither `LOCK` nor `BOARD_HOST` set is refused.

The file lives in `/run/user/<uid>/yakogl-locks/`, the same path for every
session of the user on this host, whichever checkout or worktree it runs from.
That directory lasts as long as the user has any login session. If the
directory cannot be created, sourcing is refused; there is no fallback place.

### The watchdog must not hold the lock itself

`exec 9>"$BOARD_LOCK"` runs before the watchdog, so the watchdog subshell
inherits fd 9 and so does the `sleep` it forks. An flock is released only when
**every** duplicated descriptor is closed. The EXIT trap kills the subshell,
but `sleep` is its child: it survives, reparented, still holding fd 9, and
holds the board for the rest of `HOLD_MAX` after the run it was guarding has
finished. With `HOLD_MAX=1800` that is a half-hour dead hold after every run.

Hence `exec 9>&-` as the subshell's first act. Closing the watchdog's copy
does not release the parent's lock — one open file description, and the parent
still has its own fd — so a run holds the board exactly as long as it did
before; only the orphan loses the ability to. Killing the `sleep` in the trap
as well would also work, but `exec 9>&-` holds when the trap does not run at
all: a SIGKILLed run, or one that dies before the trap is installed.

**If you try to reproduce this, beware a clean result.** The first attempt
here came back with the lock free and no orphan — because the trap won the
race and killed the subshell *before* it had forked `sleep`. There was nothing
to orphan. In a real run the subshell has been alive for minutes and the
orphan is certain, so a short test reproduces the conditions under which the
bug cannot happen. Give the watchdog a second to fork before ending the run,
and check for the `sleep` by name:

```sh
for f in /proc/[0-9]*/fd/*; do
  [ "$(readlink "$f")" = "$(readlink -f "$LOCK")" ] && ps -o pid=,args= -p "$(echo "$f" | cut -d/ -f3)"
done
```

The same trap caught the reporting side: `board_lock_holder` used to filter
`sleep` out by name, so the report written to find holders was structurally
unable to see the holder it most often had. Since 2026-10-19 the holder
writes a record of itself into the lock file (pid, start time, command
line), a refusal reads it, and when that process is gone the refusal names
whatever still has the lock open from /proc, as above; nothing needs lsof.

**And do not try to identify an orphan from its parent pid.** Every
backgrounded job in these sessions is reparented to the harness's reaper, so a
parent of 1 or of the reaper is the NORMAL state for a healthy background
process, not evidence that anything died. A `sleep` holding the lock with no
live parent shell is equally likely to be:

* an orphaned watchdog, which should be killed; or
* somebody's deliberate reservation of the board -- `flock 9` then `sleep 900`
  to hold a window for an installer or a reboot. bash execs the final `sleep`
  into the same pid, so `ps` shows `sleep` with the *shell's* start time, and
  an elapsed time longer than the sleep's own duration is just the `flock`
  wait that preceded it.

Those two are indistinguishable by process inspection. One was killed here on
2026-09-22 in the belief it was the first when it was the second, taking out a
reservation someone had made to protect a user's install window. So:
`board_lock_holder` REPORTS; deciding that a holder is dead requires knowing
whose it was. Ask the owner, or wait for HOLD_MAX. It is a shared board and the
cost of waiting is far smaller than the cost of killing the wrong thing.

### Never edit a runner while one is running

bash reads a script incrementally from the file, by byte offset, as it
executes. Editing that file under a live instance shifts everything after the
point it has reached, and the running shell then parses the middle of a line as
though it were the start of one. The error it reports is at whatever line the
offset lands in, which has nothing to do with the edit and sends you looking in
the wrong place:

```
run_gc_slint_ring.sh: line 383: syntax error near unexpected token `('
run_gc_slint_ring.sh: line 383: `[ -n "$tj" ] || { echo "no jump -- rerun (...)"; exit 1; }'
```

That line is valid, and `bash -n` on the file passes. It was a run started 23
minutes before an unrelated edit to the same file, and it died AFTER kexecing
the board — so a board slot was spent and no reading came back, which on a
shared board is somebody else's turn as well as your own.

Take a snapshot and run that:

```sh
cp build/run_gc_slint_ring.sh build/run_gc_slint_ring.RUNNING.sh
timeout 3600 ./build/run_gc_slint_ring.RUNNING.sh --baseline
```

The copy cannot move under the running shell however much the original is
edited. Worth doing for any run long enough that you might improve the script
while waiting for it — which, for a kexec runner, is every run.

### Choosing HOLD_MAX

The default 900 s suits a runner that builds **before** taking the lock and
then only kexecs. A runner that builds while holding it needs more, and the
watchdog firing on a working run is worse than no watchdog, because it teaches
people to remove it.

The gl_test runners take the lock first: about 90 s of build, plus the sample's
own hold, which for a regression set at `DEADLINE=400` is `400 + 70 + 6*code`
and approaches 850 s with nothing wrong at all. Those set it higher before
sourcing:

```sh
HOLD_MAX=${HOLD_MAX:-1800}
. "$REPO/driver/tools/kexec-zephyr/board_lock.sh"
```

Work it out from what your runner does *while holding the lock*, and leave
headroom for the slowest legitimate case. The bound is the point, not the
number. The same reasoning applies to any wait loop inside the lock: bound it
yourself with a message that says which wait failed, rather than leaving the
watchdog to kill the run with no explanation.

### Worktrees

Source from the main checkout (`$REPO`), not a worktree path (`$WT`), unless
your branch already contains this file. A worktree cut before `4131efc` does
not have it, and the runner will fail on the source line with nothing useful
to say.

It also defines `bssh` and `bscp`, which wrap the calls that actually hang:
`ConnectTimeout` covers a board that is already gone, and `timeout` covers one
that leaves mid-call, which `ConnectTimeout` does not.

When it gives up it names who has the lock open, oldest first. `ps` alone
cannot tell a holder from a waiter -- both show the runner -- because
`flock(1)` exits once it has the lock and leaves the shell holding the
descriptor. So a process with the lock open and no `flock` child is the holder;
one with a live `flock` child is still in the queue. `board_lock_holder` prints
that, and it is worth running by hand when the board seems stuck:

```sh
BOARD_HOST=<user@board> BOARD_LOCK_NO_ACQUIRE=1 . driver/tools/kexec-zephyr/board_lock.sh
board_lock_holder
```
