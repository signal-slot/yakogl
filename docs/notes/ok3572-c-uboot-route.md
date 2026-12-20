<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C: starting a Zephyr image from U-Boot's prompt

The route `tools/board.sh ok3572-c` runs: Linux stages the image on
`/userdata`, the runner stops U-Boot's autoboot over the console, loads the
file, compares its md5 and types `go`. This note holds what the runner and
the board layer rely on: the state `go` enters the image in and how the
image leaves it, the addresses, the typed steps with their timeout path, and
what brings the board back to Linux. Board issue #27010; the pre-study is
`docs/notes/pre-study-ok3572-c.md` (item B2).

## What must hold

The board's own supply has one switch, on the carrier, and U-Boot's prompt
has no watchdog. Recovery of a board that does not return to Linux is a
power cycle through the farm's power unit `ok3572-c-kvm-power` by the session
holding it (its registration says it feeds the NanoKVM, not the board: see
`ok3572-c-board-reads.md`, B1, for what is not yet shown), or the switch. So:

- every path of the runner that reached the prompt ends in `go` or `reset`;
- the image arms WDT0 before any init hook and ends in PSCI `SYSTEM_RESET`;
- nothing is stored: no `saveenv`, no environment change, no write to any
  partition but `/userdata` (the owner's limits, 2026-12-12).

## The state `go` enters the image in

Sources: Rockchip's U-Boot, branch `v5`, at `18e35f2e75dd` (GPL: facts with
file and line, nothing copied), and Zephyr at `af17c0c8aa2a`.

| Fact | Source | On the board |
| --- | --- | --- |
| `go` is a plain call of the address from U-Boot proper; no cache or MMU change, no exception level change | `cmd/boot.c:17-26`, `:45`; the ARM override `arch/arm/lib/cmd_boot.c` is built for ARMv7-M only (`arch/arm/lib/Makefile:31`) | the image's first lines follow `## Starting application` at once |
| U-Boot proper runs at EL2 | the BL31 is a binary; the board's Linux, started by the same U-Boot, prints "CPU: All CPU(s) started at EL2" | the board layer prints "entered at EL2" |
| the MMU, the data cache and the instruction cache are on | `arch/arm/cpu/armv8/cache_v8.c:1105-1110` (the armv8 `enable_caches`: `icache_enable`, `dcache_enable`; Rockchip's own in `arch/arm/mach-rockchip/board.c:367-374` is for 32-bit only) | `SCTLR_EL2 0x30c51835`: M, C and I set |
| all DRAM is mapped 1:1 as Normal memory with no execute-never bit; `0x20000000-0x40000000` is device memory | `arch/arm/mach-rockchip/rk3572/rk3572.c:137-168` | the image runs at its link address and its early UART lines print |
| `ext4load` leaves the file's bytes partly in the data cache (partial sectors go through the CPU) | the same paths as on the NanoPC-T6, `driver/rust/src/board/nanopc_t6_go.rs` | U-Boot's md5 of the loaded bytes is the host's |

What Zephyr does with it (`arch/arm64/core/reset.S`, `reset.c`): entered at
EL2, `z_arm64_el2_init` with `CONFIG_ARM64_BOOT_DISABLE_DCACHE`
(`ok3572_c_defconfig`) cleans and invalidates the data cache by set/way and
then clears `SCTLR_EL2.C` and `.M`, before it drops to EL1; `z_prep_c`
zeroes `.bss` after that with the MMU off, and the EL1 MMU is turned on
later without another invalidate (`arch/arm64/core/mmu.c`,
`enable_mmu_el1`). Two things would break that: a store between the clean
and the turn-off (a dirty line the following cache-off reads do not see),
and a load in the same window (a line the EL1 MMU hits later, after the
memory under it changed). The function as compiled does neither: the clean
is inlined and only registers are used between its first `dc cisw` and the
`msr sctlr_el2`. `driver/zephyr/lib/board/ok3572_c/check_early_hooks.cmake`
fails the link of every image for the board if that stops being true (a
memory access other than the frame's save and restore, or a call other than
the platform hook at the end).

The board layer records the entry state in reset.S's first hook (two
stores, before the clean, through the same cache) and prints it with the
watchdog report: `ok3572_c: entered at EL2 with SCTLR_EL2 0x... (MMU on,
D-cache on, I-cache on)`.

## Addresses

| What | Where | Source |
| --- | --- | --- |
| DRAM banks | `0x40200000 + 0x08200000`, `0x49400000 + 0xb6c00000` | `bdinfo` at the prompt |
| ATF, shared memory, OP-TEE | `0x40000000-0x40100000`, `-0x40200000`, `0x48400000-0x49400000` | `bdinfo`; Linux `/proc/iomem` |
| U-Boot after relocation | `0xfdc73000`; its logo buffer at `0xfdf00000` (its own console line) | `bdinfo`; the console |
| U-Boot's load addresses | `0x40400000` to `0x4a200000` (`ramdisk_addr_r`), `kernel_comp_addr_r 0x45480000 + 0x2000000` | `include/configs/rk3572_common.h:53-63` |
| the image: link, load and `go` address | `0x60000000`, a 256 MiB window to `0x70000000` (`zephyr,sram`) | `driver/boards/forlinx/ok3572_c/ok3572_c.dts` |

The window lies in the second bank, 350 MiB above `ramdisk_addr_r`, the
highest load address, and its end is 2.2 GiB below U-Boot's relocation
address (U-Boot's heap, 32 MiB by `SYS_MALLOC_LEN`'s Rockchip default, and
its stack lie just under that address; their exact extent was not read). The image carries
the AArch64 Image header, whose first word is a branch to `__start`, so the
entry is the load address. `tools/board.sh` refuses an image whose
`image_size` runs past the window.

## The typed steps

`tools/ok3572_uboot_console.py oneshot` (its header has the bounds). The
console is the debug UART at 1500000 8N1 through a bridge that takes one
client.

1. From the line `Loading Environment` the space key is sent every 50 ms
   (no line ending, no other key: Rockchip's hotkeys are control
   characters and Ctrl-B is the boot ROM's download) until `Hit key to stop
   autoboot('SPACE')` is printed. `bootdelay` is 0, so the key must already
   be in the UART's FIFO then.
2. Forlinx's menu follows (`0:Exit to console`, `1:Reboot`, `2:Display
   type`, `3:csi type`); it is printed again for every key it gets. When
   the output is quiet, `0` (no line ending) gives the prompt `=> `.
3. `ext4load mmc 0:8 0x60000000 /yakogl/<file>`; its `N bytes read` must be
   the image's size.
4. `md5sum 0x60000000 0x<size>`; its md5 must be the host's.
5. `go 0x60000000`.

Each line is typed in chunks of 8 bytes 20 ms apart and its echo compared
before the line ending is sent. Only these three lines and `reset` can be
typed; each is matched as a whole. A wrong size or md5, or a prompt that
does not come back, types `reset`; no prompt after the stop key types
`reset` and then the menu's `1`. Anything typed after Linux is up lands in
the root shell on the console, where none of the four lines does anything.

## When the farm's serial server holds the bridge

A task that leases the console gets it through the farm's serial server,
which is then the bridge's one client: the helper's own connection is
refused as busy. `BOARD_UART=file:<path>` is the route then (as the Pi 5's
console file, `tools/board.sh`'s header). `board.sh` stages, reboots,
waits and gives its verdict as before, and its helper only follows the
file (`ok3572_uboot_console.py follow`). The session agent does the two
things that need the console, through the server's tools:

- The stop is one step: `python3 -I tools/ok3572_uboot_console.py
  stop-step` prints it as a JSON list of the server's calls (`serial_expect`
  and `serial_write` with their text). The agent issues the whole list in
  one message, in order, and reads nothing in between: the wait for the
  banner and the keys are then one request, with no agent round trip
  between U-Boot's line and the first key (the runs that failed at 02d37ba7
  and in S1b-02d37ba7 sent the keys in a second message). The step is
  `tools/ok3572_stopkey_selftest.py`'s subject: it replays a recorded
  console with a slow feeder and fails when the keys come after the
  autoboot line. What the step holds: `serial_expect` for U-Boot proper's banner
  (`\nU-Boot v5 (`), three `serial_write` calls of four spaces (no line
  ending), `serial_expect` for `Loading Environment`, six `serial_write`
  calls of two spaces. The server runs the calls one after the other, but
  the first write reaches the console anything from under 0.1 s to over
  2 s after the line it waited for, and the window from `Loading
  Environment` to the autoboot check is under a second: with the keys sent
  from that line alone, one cycle in six of 2026-12-12 was not stopped
  (U-Boot booted Linux; the staged image is removed by `board.sh`, verdict
  `no_prompt`). Keys sent from the banner on are still there at the check:
  the board's U-Boot keeps the pre-loader's UART (`PreSerial: 0, raw`), for
  which the ns16550 driver skips its init and so the FIFO reset
  (`drivers/serial/ns16550.c:326`), and before the autoboot check only
  `hotkey_init` (`common/hotkey.c:30-35`, `common/board_r.c:697`, before
  `initr_env`) and `board_debug_init`
  (`arch/arm/mach-rockchip/board.c:107-112`) read the console, one
  character each, acting on control characters only. A wait given a start
  offset past the banner never matches: leave the offset out or take it
  from `serial_status`.
- The lines of `<rundir>/typed-lines.txt`, each in chunks of 8 bytes, its
  echo read back and compared before the line ending is sent, the `bytes
  read` and the md5 compared before `go`.

The agent then appends what the server gave to the file
(`tools/console_unescape.py`): the image's lines and the lines the scan
reads (`U-Boot SPL`, `U-Boot v5`, the prompt, the answers, `Starting
kernel`). The cycle's bound is longer by `OK3572_AGENT_TYPING`.

## The image's console through pstore

Copying the image's console out of the serial server was most of a cycle:
the session agent read every byte from the server and wrote it back into
the console file (3 to 4 min per dEQP row on 2026-12-12, for 50 to 80 KB).
The board's own Linux gives a way around the UART: the factory kernel has
a ramoops region (`reserved-memory/ramoops@40110000`, 0xe0000 bytes, ecc 0;
its dmesg lists `ramoops: console 0x80000@0x40140000`) and keeps the
previous boot's console zone as `/sys/fs/pstore/console-ramoops-0`. The
DRAM keeps it through U-Boot and through the image's PSCI reset (measured
on 2026-12-12: the zone written by the image came back whole after the
reset, `ok3572_hello`, verdict done).

- The image (`CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE`, on by default;
  `driver/zephyr/lib/board/ok3572_c/ok3572_c_pstore.c`) writes every console
  byte from the UART console's init on, as well as to uart0, into that zone
  in Linux's `persistent_ram_buffer` layout (signature `DBGC`, start, size,
  the ring), mapped as device memory; the PSCI reset is preceded by a
  `dsb sy`. The copy begins with the line `OK3572:B console up`; the raw
  lines `OK3572:A1`/`A2` before it are on uart0 only.
- `OK3572_IMAGE_CONSOLE=pstore tools/board.sh ok3572-c run ...` (file mode
  only): the cycle is over when ssh answers from a new boot; the runner
  then reads `/sys/fs/pstore/console-ramoops-0` into the run directory's
  `image-console.txt`, and the scan (`ok3572_uboot_console.py scan
  --image`) takes its lines as everything after the go. A file whose first
  line is not `OK3572:B console up` is a Linux boot's console (the image
  never ran or stopped before the copy) and is left out: the verdict then
  is not done.
- The agent copies from the serial server only U-Boot's banner line and the
  range from the prompt `=> ` before the ext4load to the line `OK3572:B
  console up` (two `serial_read` replies with their offsets, appended by
  `tools/console_unescape.py --json --since <offset>`): about 500 bytes, not
  the whole console. The banner is what the scan counts a cycle by; the
  prompt, the answers and the go are its route.
- Typing: each line is sent in one `serial_write` without a line ending,
  its echo is matched whole with `serial_expect`, then the line ending is
  sent. On 2026-12-12 the 85-byte ext4load line came back intact this way.
  The stop key must go in the same message as the wait for the banner (the
  first try of the day with the wait and the keys in two messages sent the
  keys after the autoboot check; U-Boot booted Linux, nothing ran).
- A hang: the image's copy holds everything up to the hang; WDT0 resets the
  board, and Linux is expected to keep the zone as after the PSCI reset (not
  yet measured after a WDT0 reset; the scan says
  `watchdog_reset`, and the last `Test case` line of `image-console.txt` is
  the case begun).

## Many rows in one Linux session: the chain

`tools/board.sh ok3572-c run` reboots Linux for every image: Linux stages
the file, reboots, the image runs and resets, U-Boot boots Linux again, and
the next row starts over. In the first dEQP sessions on the board nearly
all of a row's board time went to Linux going down and coming up, not to
the tests. `tools/board.sh ok3572-c chain <logdir> <image> <label>...`
(behind `tools/cts/ok3572-deqp-images.sh --run --chain [--batch N]`)
keeps Linux out of the way between rows:

1. In one Linux session every row's image is staged under
   `/userdata/yakogl` (`once-<token>.bin` each) and read back by sha256.
   The free space is read first: the images and one more copy of the
   largest must fit, else the chain is refused (rc 2, nothing written;
   `--batch N` chains fewer rows). A leftover `once-*.bin` refuses it, as
   it refuses `run`.
2. Linux reboots once. Row 1 is `run`'s one-shot: the stop, `ext4load`,
   `md5sum`, `go`, and `reset` on a wrong answer.
3. The image ends in its PSCI `SYSTEM_RESET`, and the board starts again
   from the boot ROM into U-Boot. As soon as the row's end line is in its
   console, the next row's helper is on the console and does that row's
   one-shot in the new cycle (with the bridge, the row's own helper is
   stopped first, since the bridge takes one client; the next one connects
   while the boot ROM, the DDR init and the SPL run).
4. After the last row's end line, or after a row that did not end by its end
   line (a `reset` typed, U-Boot not stopped, WDT0, a helper that ended),
   nothing is typed: U-Boot boots Linux as after every run, ssh must answer
   from a new boot, and every staged file is removed and the directory
   read back. The rows not reached are staged again by the next chain,
   which the tree script starts from the first row without a record.

Every limit of `run` holds: only `/userdata/yakogl` is written, nothing is
stored in U-Boot (no `saveenv`, no `setenv`), and every path that reaches
the prompt ends in `go` or `reset` (each row's lines are `run`'s four). A
board that does not come back is `NEEDS-PERSON`, rc 5, as for `run`; the
stage is then left on `/userdata`, named in the record, and the next run
or chain refuses until it is looked at.

Each row keeps `run`'s run directory `<YYYYMMDD-HHMM>-<label>-<sha8>`, made
when its cycle starts, with its own `meta.txt`, console, verdict line and
`INDEX.txt`; so `console-row.txt`, `console-rows.tsv`, the resume and
`tools/cts/ok3572-tree-slice.py` read a chained row as a per-row one. A row
whose next cycle was the next row's has `chained=1`: its capture ends at its
end line, and the verdict is the helper's `scan --chained` (the end line
after `go` and the marker is done without Linux after it). `back_after` of a
chained row counts from the previous row's end line. The chain's own
directory `<logdir>/chain-<YYYYMMDD-HHMMSS>/` holds `meta.txt` (the
staging and the cleanup), `chain.txt` (each row's outcome) and
`typed-lines-<nn>-<label>.txt` (each row's lines in typed order, `reset`
last).

With the console from a file (`BOARD_UART=file:<path>`) one follower
captures the whole chain into the chain's directory, and each row's
`console.ts` is cut from it at the end lines, so a chunk of the file that
holds one row's end and the next cycle's banner loses neither. The session
agent stops the autoboot in every cycle, as above, and types the lines of
the row's `<rundir>/typed-lines.txt` once board.sh has named that row's
directory (the previous row's end line is in the file by then); after the
last row it types nothing and appends the console until Linux has started.

With the bridge, a row whose helper connects after the next cycle's banner
lacks the banner in its capture. If a chained row reads `not_started` with
the image's lines in its console, that gap is why; say so in the session's
report.

The image's console through pstore (`OK3572_IMAGE_CONSOLE=pstore`) is
`run`'s only: no Linux boots between chained rows to read it, so `chain`
refuses it (rc 2).

The per-row `run` stays the default and the fallback: `--run` without
`--chain` is unchanged, and either resumes a tree the other began.

## The way back

- The image ends with `ok3572_c: <why>: PSCI SYSTEM_RESET at <n> ms`; the
  BL31 resets the SoC, the boot ROM starts again and `bootcmd` boots Linux
  (the key is not sent in that cycle).
- WDT0 (`0x2c0c0000`, 24 MHz, TOP 13: 22.4 s) is armed at the end of
  Zephyr's EL1 init and fed by a 1 s timer for at most
  `CONFIG_YAKOGL_OK3572_C_LIFETIME_S`. Its timeout resets the whole SoC the
  same way (the boot ROM, the DDR init, U-Boot, Linux): `ok3572_hello` with
  `wdt_proof.conf` stops the feeding and never ends, and
  `OK3572_EXPECT=watchdog tools/board.sh ok3572-c run` passes only when the
  console shows a new boot cycle without the image's end line.
- The runner waits for Linux in the console from a new cycle, then for ssh
  from a new `boot_id`, and removes the staged file. Without ssh inside its
  bounds it says `NEEDS-PERSON`, exits 5 and sends nothing more.

What is not covered: a hang between `go` and the arming (a few
milliseconds of Zephyr's reset code) has no watchdog behind it.
