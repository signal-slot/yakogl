<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The Orange Pi Zero 2W without a UART

The unit's 40-pin header is not soldered, so uart0 cannot be read (issue
#33058). Linux arms one run, U-Boot starts the image once, the image leaves its
console in DRAM and a status word in the RTC, the SoC resets, and Linux reads
both over ssh. The board runs this route; what each run showed is in the issue.

| File | Where it runs |
|---|---|
| `fixup.cmd` | U-Boot, on every boot, as `/boot/fixup.scr` |
| `noua.sh` | the board's Linux, as root: install, arm, collect, undo |
| `noua_log.py` | the laptop: prints the console and the verdict |
| `noua_selftest.py` | host: the log's format, the verdicts, `noua.sh` on a made tree |
| `qemu_e2e.py`, `qemu_virt.overlay` | host: the whole route in QEMU |

The image's half is `driver/zephyr/lib/board/orangepi_zero2w/` (`noua.c`,
`ramlog.c`; `CONFIG_YAKOGL_ORANGEPI_ZERO2W_NOUA`, on by default).

## The two channels

Sources: `linux:` v6.18, `uboot:` v2026.10, `tfa:` v2.14.0, `armbian:`
armbian/build main (read 2026-12-26), `T5UM` the Allwinner T5 Series User Manual
1.3 (the T507's; same peripherals at the same addresses as the H616 in the
sources above), `UM` the H616 User Manual 1.0.

**The log, in DRAM** at `0x64000000`, 192 KiB. The SPL trains the DRAM again on
every reset. What its source says about the content:

- It resets the controller and the PHY and never clears the array
  (`uboot:arch/arm/mach-sunxi/dram_sun50i_h616.c:95-142`, `:1200-1320`).
- Its size detection writes only the first 64 bytes at `0x40000000` and puts
  them back, "important if controller was already initialized and holds any
  data" (`dram_dw_helpers.c:98-103`, `:116-138`); the last test touches one word
  at three quarters of the size, `0x70000000` on the 1 GB unit (`:158`).
- Not in any source: what the PHY's own read and write training
  (`dram_sun50i_h616.c:440-621`) sends to the array, and whether the cells
  outlast the gap without refresh. **Only the board settles this**, so the script
  writes 32 KiB of a known pattern before each hand-over and the reader counts
  its wrong bits.

**The status word, in the RTC**: general-purpose words 4 to 7 at `0x07000110`.
"Watchdog Reset cannot reset RTC" (T5UM 3.13.3.2); only the loss of VCC-RTC
clears them. Linux exposes words 0 to 7 as an nvmem device
(`linux:drivers/rtc/rtc-sun6i.c:74-75`, `:679-710`). Word 4 is the one-shot
token, 5 the run id, 6 the script's progress, 7 the image's stage, step and
verdict. Word 7 is written from the image's EL2 init on and needs no DRAM, so a
lost log and an image that never ran look different.

PSCI's reset, U-Boot's `reset` and the watchdog are one mechanism on this SoC,
the watchdog at `0x030090a0`: `tfa:plat/allwinner/common/sunxi_native_pm.c:53-66`,
`uboot:drivers/watchdog/sunxi_wdt.c:108-119` (the board's config takes
`SYSRESET_WATCHDOG`, not PSCI). Linux's `reboot` is PSCI's.

### The end of a run

An image does not end with PSCI SYSTEM_RESET. It stops the GPU and powers it
off, or turns the display off, says `halted`, and leaves the watchdog that has been running since the boot
to reset the SoC (`orangepi_zero2w_end()`). Why:

- The watchdog counts down and is restarted by a write to its control register
  (UM 3.6.3.3.2). BL31's reset writes the configuration and the shortest
  interval, 0.5 s, and **does not restart it**
  (`tfa:plat/allwinner/common/sunxi_native_pm.c:53-66`, the same up to TF-A's
  main). Linux's restart handler and U-Boot's do restart it
  (`linux:drivers/watchdog/sunxi_wdt.c`, `sunxi_wdt_restart`). Armbian's
  patch for the reset of a self-refreshing DRAM restarts it "so that it also
  fires when the OS left it running"
  (`armbian:patch/atf/atf-sun50iw9/0003-*`); `sunxi_system_reset` is not patched.
- A count that is already past 0.5 s misses the new interval: no source says
  so, `opi_wdt` showed it on the board. The SoC then never resets: BL31 waits,
  panics and stays in EL3 with the interrupts masked, and it has just
  reprogrammed the only watchdog.
- An untouched count is the state `arm wdt` tests.

So by default no image feeds the watchdog
(`CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S` 0): the reset comes at most 16 s
after the image's boot, and no code in the image can move it except by writing
the watchdog's registers.

An image that needs longer sets the lifetime, in seconds of uptime, and its
main loop calls `orangepi_zero2w_alive()` once a turn. Below the lifetime the
call restarts the count; the first call at or after it ends the run as above.
No timer, interrupt or thread of its own feeds: those go on when the main loop
hangs. So a hang is reset within 16 s of the last call, and no run outlasts its
lifetime by more than 16 s. The end prints the longest time between two
restarts, which says how near a run came to being taken for a hang.

**What this does not cover**: a watchdog reset that itself does not work, for
example with the bus held by a register access that never completes. No source
says that it can happen or that it cannot. The GPU's accesses are recorded one
by one from step 31 on and at a run's end, the display's always, so the run after such a
one names the access, if the DRAM outlived it; a power cycle loses the record.

Rejected: U-Boot saving the log to the card (`CMD_EXT4_WRITE` is off in the
board's U-Boot, and `/boot` is on the ext4 root); ramoops (Linux writes its own
console over the zone in the same boot, and has no check word per record).

### When the log is full

A zone holds 1023 records of 52 bytes, about 52 KiB of text. The first 511
records stay as they are; the later ones go round in the other half, so a long
run's log has its beginning and its end, and the reader prints which records
in between were overwritten. An application's lines are therefore one a second
at most, never one a frame: at two records a second the log is whole for more
than eight minutes. A run of hours takes two lines a minute
(`CONFIG_YAKOGL_BOARD_ORANGEPI_ZERO2W_PACE_S`, `CONFIG_SLINT_SOAK`): two hours
of them are whole (`noua_selftest.py`).

### Where the log is

`0x64000000` is outside the image's window (`0x40200000`-`0x501fffff`) and the
kernel's virtual space, above every load address of U-Boot
(`uboot:include/configs/sunxi-common.h:89-109`: at most `0x4ff00000` plus the
initrd), below `0x70000000`, and far below U-Boot's relocated copy and heap at
the end of DRAM. On the boot after a run the script adds a `no-map`
`nvmem-rmem` node, so Linux never uses the memory and shows it as an nvmem file
(`linux:drivers/nvmem/rmem.c`; `armbian:config/kernel/linux-sunxi64-current.config:2709`,
a module).

## The boot route

Armbian's boot script runs `/boot/fixup.scr`, when it exists, after the
devicetree is loaded and before the kernel is
(`armbian:config/bootscripts/boot-sun50i-next.cmd:120-124`). That file is the
only thing the route adds to the boot. `boot.scr`, `armbianEnv.txt`, the
devicetree, the kernel and the boot area at 8 KiB are not touched.

With a token the script clears it, reads it back, **then** arms the watchdog for
16 s, loads `/boot/yakogl/zephyr.bin` to `0x40200000` and calls `go`. Without
one it reads the RTC and returns.

| What goes wrong | What happens |
|---|---|
| `zephyr.bin` missing or unreadable | The script turns the watchdog off and Linux boots in the same boot. The reader says so. |
| The image hangs before it arms the watchdog | U-Boot's arming is still running: a reset within 16 s, then Linux. |
| The image hangs or faults later | The watchdog resets the SoC 16 s after the image's boot, or after the main loop's last feed. A fault leaves its dump in the log and has the GPU powered off first. |
| The GPU's job interrupt storms, or a job runs when the image ends | The image masks the interrupt after 64 with nothing to do; a storm that keeps the main loop from running ends at the watchdog. The end of the run stops the job before the GPU is off, and the SoC's reset takes what is left. |
| The image's read of the PMIC stops half way | Each step ends after 1 ms and the image goes on at 216 MHz. If the PMIC still holds the bus's data line after a reset, the SPL cannot reach it and the CPU stays at 408 MHz: **a power cycle by hand**. |
| The watchdog's reset does not work | **A power cycle by hand.** `arm wdt` tests this before any image runs. |
| U-Boot itself hangs before the arming (a few register writes) | A power cycle by hand. |
| The devicetree node stops Linux from booting | A power cycle: it clears the RTC words, and the node is only added while word 6 is set. |
| The script's RTC read faults in U-Boot | **Every boot fails, also after a power cycle.** The card has to come out and `/boot/fixup.scr` be deleted on another machine. |

The last case is the route's one risk to the card. Against it: U-Boot maps all
of `0`-`0x40000000` as device memory (`uboot:arch/arm/mach-sunxi/board.c:48-56`),
Linux reads the same registers from the non-secure side, and the RTC's bus clock
is marked `CLK_IGNORE_UNUSED` (`linux:drivers/clk/sunxi-ng/ccu-sun50i-h6-r.c:101-102`).
That U-Boot finds that clock on after a reset is not documented. If it is off,
the likely result is that the token reads 0 and nothing ever runs.

## Host checks

```sh
python3 tools/probes/orangepi_zero2w/noua/noua_selftest.py
# an image for QEMU: the board's build with two more arguments
#   -DEXTRA_DTC_OVERLAY_FILE=<repo>/tools/probes/orangepi_zero2w/noua/qemu_virt.overlay
#   -DCONFIG_UART_INTERRUPT_DRIVEN=n
python3 tools/probes/orangepi_zero2w/noua/qemu_e2e.py --uboot <qemu_arm64 u-boot.bin> \
	--image <build>/zephyr/zephyr.bin --expect-line 'opi_hello: PASS' --slow
```

## The board session

`$BOARD` is the ssh name of the board as root; run from the checkout. The
images are built for the board as usual, not with the QEMU overlay.

```sh
N=tools/probes/orangepi_zero2w/noua
again() { # [<seconds>]: reboot, wait for a new boot, at most 5 minutes
	old=$(ssh "$BOARD" cat /proc/sys/kernel/random/boot_id) || return 1
	ssh "$BOARD" reboot
	for _ in $(seq $((${1:-300} / 5))); do
		sleep 5
		new=$(ssh -o ConnectTimeout=4 -o BatchMode=yes "$BOARD" cat /proc/sys/kernel/random/boot_id 2>/dev/null) || continue
		[ "$new" != "$old" ] && { echo "back"; return 0; }
	done
	echo "NOT BACK after ${1:-300} s"; return 1
}
judge() { # <name> <run|reset|wdt>: collect, read
	mkdir -p "records/opi/$1" && ssh "$BOARD" "sh /root/noua/noua.sh collect /root/noua/$1" &&
	scp -q "$BOARD:/root/noua/$1/*.bin" "records/opi/$1/" &&
	python3 $N/noua_log.py "records/opi/$1/region.bin" "records/opi/$1/rtc.bin" --expect "$2"
}
```

Do the steps in order; each one's failure says what not to do next.

1. **Preflight, read only.**
   `ssh $BOARD mkdir -p /root/noua; scp $N/fixup.cmd $N/noua.sh $BOARD:/root/noua/; ssh $BOARD sh /root/noua/noua.sh preflight`
   Expect six `ok` lines and `preflight: ok`; RTC words 4 to 7 should be 0. A
   `MISSING` line: stop. Words that are not 0: something else uses them; stop.
2. **The baseline.** `again`. Expect `back`. Not back: stop, this board does not come back from a warm
   reset and the route cannot work.
3. **Install, and boot with nothing armed.**
   `ssh $BOARD sh /root/noua/noua.sh install /root/noua/fixup.cmd && again`
   Expect `installed /boot/fixup.scr`, then `back`. Not back: power cycle once;
   still not back: the card has to come out (the table's last row).
4. **The reset trial, no image.** `ssh $BOARD sh /root/noua/noua.sh arm reset && again && judge reset reset`
   Expect `VERDICT: the U-Boot reset came back; the RTC and the DRAM kept their content`.
   - `the token is still set`: U-Boot does not see the RTC or did not run the
     script. Stop; nothing can be started.
   - `the DRAM lost ...`, or `the region was not shown to Linux`: go on. The RTC
     word still gives stage, step and verdict, without the text.
5. **The watchdog trial, no image.** The same with `wdt`:
   `ssh $BOARD sh /root/noua/noua.sh arm wdt && again && judge wdt wdt`
   Expect `VERDICT: the watchdog reset came back; ...`, about 16 s later than
   step 4. `the watchdog did not reset the SoC within 40 s`: stop. Linux is
   up, but an image that hangs would need a power cycle.
6. **`opi_hello`.**
   `scp <build>/opi_hello/zephyr/zephyr.bin $BOARD:/root/noua/; ssh $BOARD "sh /root/noua/noua.sh image /root/noua/zephyr.bin && sh /root/noua/noua.sh arm run" && again && judge hello run`
   Expect the console from `SoC watchdog armed` to `opi_hello: PASS: counted 10 s`
   and `VERDICT: the image reports PASS`.
7. **`opi_wdt`**, the same way, `judge wdt_age run`: BL31's two writes, made by
   the image 0.8 s after the watchdog's last restart. No GPU.
   - `opi_wdt: 3 NO RESET` and `VERDICT: the image reports PASS`: the writes miss
     a count past 0.5 s. PSCI's reset hangs this board whenever the watchdog has
     run that long.
   - `VERDICT: the image ended without a verdict: the application, step 2`: they
     reset it. The last `2 +N ms` says when: near 0, at once; near 500, the
     write restarts the count. PSCI's reset is then not what hangs.
8. **`opi_gpu_id`**, the same way, `judge gpu_id run`. Expect
   `GPU_ID 0x70930000` in the console and `VERDICT: the image reports PASS`.
   `FAIL at step 2`: the PLL did not lock; `at step 4`: the identity or the
   bring-up. Without a verdict, the step is the one that hung.
   From here on the log also has `GPU off rc 0: JS_STATE ... -> 0x0` and
   `halted`. Not so: stop before the next image.
9. **`opi_gpu_tri`**, three builds, one per run, each only after the one before
   passed: `-DCONFIG_OPI_GPU_TRI_LAST_STAGE=3`, `4`, then `5` (the default);
   `judge tri3 run` and so on. Expect `stage 3 PASS` (`4`, `5`), `GPU off rc 0`
   and `VERDICT: the image reports PASS`. The
   step's first digit from 31 on is the stage; the table below reads a failure.
10. **The HDMI output**, four images, one run each, the next only after the one
   before passed: `opi_disp_census`, `opi_disp_link`, `opi_disp_pattern`,
   `opi_disp_bars` (then the same with `-DCONFIG_OPI_DISP_1080P=y`). A capture
   device or a monitor is on the HDMI port before the run. "Reading
   `opi_disp_*`" below has what to expect. Each needs `display off rc 0` and
   `halted` in its log before the next.
11. **The triangle on the HDMI output**, after `opi_gpu_tri` and
   `opi_disp_bars` passed: `opi_gpu_tri_hdmi`; then, if wanted, with
   `-DCONFIG_OPI_DISP_1080P=y` and `-DCONFIG_OPI_TRI_HDMI_COPY=y`. "Reading
   `opi_gpu_tri_hdmi`" below has what to expect. It needs `display off rc 0`,
   `GPU off rc 0` and `halted` in its log before the next.
12. **GL on the HDMI output**, after `opi_gpu_tri_hdmi` passed: `opi_gl_tri`.
   "Reading `opi_gl_tri`" below has what to expect. It needs `display off
   rc 0`, `GPU off rc 0` and `halted` in its log before the next.
13. **Runs longer than 16 s**, no GPU and no display; both before the first
   image that sets a lifetime (steps 14 and later).
   - `opi_wdt_life`, `judge life run`: a line a second to `39 s`, `lifetime
     over, at 40...`, `PASS: counted to 39 s of 40`, `halted`. Linux is back 16 s
     after that plus its boot. `lifetime over` missing, and the last line at
     about 16 s: the feeding does not reach the watchdog; stop.
   - `opi_wdt_stuck`, `judge stuck run`: `1 fed, 19 s`, `2 the main loop hangs`,
     then `2 +N ms` lines that break off near 16000. The reader says `the main
     loop hung on purpose` and PASS. `3 FAIL`: a hang is not reset; stop, an
     image that hangs would need a power cycle.
14. **An animated picture**, after steps 12 and 13: `opi_gl_spin`, `judge spin
   run`. "Reading `opi_gl_spin`" below has what to expect.
15. **The Slint sample**, after step 14: `opi_slint`, `judge slint run`, five
   minutes. "Reading `opi_slint`" below has what to expect.
16. **GPU jobs that fail**, after step 14: `opi_gl_fault`, `judge fault run`,
   half a minute. "Reading `opi_gl_fault`" below has what to expect.
17. **Two hours of the Slint sample**, after steps 15 and 16: `opi_slint_soak`,
   `again 7800`, `judge soak run`. "Reading `opi_slint_soak`" below has what to
   expect.
18. **Undo.** `ssh $BOARD sh /root/noua/noua.sh uninstall && again`. Or leave it
   installed: without a token it only reads the RTC. `noua.sh clear` drops the
   last run's words and its reserved memory.

`again` that does not come back in steps 4 to 17: wait one more minute (16 s of
watchdog, two boots; and the image's lifetime, when it has one), note what the LEDs and the HDMI output show, then a power cycle by hand. It clears the token and the
run's words, and Linux boots.

### Reading `opi_gpu_tri`

A step without a verdict is the one that hung. `FAIL` lines carry the slot's and
the address space's registers in words, the job's header as memory has it, and
the GPU's power state. The right column is read from the registers' definitions;
no such failure has been seen on the board.

| In the log | What it points to |
|---|---|
| `31 FAIL` | Before any GPU write: the GPU is not the G31, or the tables did not fit. |
| `32 FAIL`, `33 FAIL`: `AS_STATUS 0x1` | The MMU does not finish its command: the L2 or the clock, not the tables. |
| `NOTE: not the words written` at 34 | The registers read back other words. Not a failure; stage 4 decides. |
| `42 FAIL`, `TRANSLATION_FAULT level N`, address in `job` | The GPU walks the tables and stops at level N. Level 0: the root or the mode. Build with `CONFIG_OPI_GPU_TRI_AARCH64_TABLES=y` next. |
| `42 FAIL`, `TRANSTAB_BUS_FAULT` | The walk reads no memory: the root's physical address. |
| `42 FAIL`, `PERMISSION_FAULT`, `ACCESS_FLAG_FAULT` or `MEMORY_ATTRIBUTE_FAULT` | The walk ends at a page whose descriptor bits are wrong for the format. |
| `42 FAIL`, `JOB_CONFIG_FAULT`, no fault of the address space | The header was read and is not a job: stale memory, or the header's words. |
| `42 FAIL`, `timed out`, `JS1 STATUS` 0 | The slot never started the job: the affinity, or the shader cores' power. |
| `42 FAIL`, `timed out`, `JS_STATUS` `ACTIVE` or `TERMINATED` | It started and did not end: the job manager waits for memory. |
| `43 FAIL`, the cell still `ee` | The job ended and the CPU does not see its store: the GPU's caches were not cleaned, or it wrote elsewhere. |
| `52 FAIL`, address in `code` | The shaders' page: its execute permission. |
| `52 FAIL`, address in or after `heap`, or `OOM` | The tiler's memory. |
| `52 FAIL`, `INSTR_*` or `DATA_INVALID_FAULT` | A shader or a descriptor the GPU refuses, though Linux ran the same bytes: memory the GPU reads differently. |
| 52 passes, `vertex 0` all 0 | The position program stored nothing the CPU sees. `heap: 0 pages`: the tiler neither. |
| `53 FAIL`, `TILE_RANGE_FAULT` or an address in `target` | The fragment job's bounds, or the target's mapping. |
| `54 FAIL`, all `?` | Slot 0 ended and no pixel reached memory. |
| `54 FAIL`, all `.` | The clear is right, the triangle is missing: the tiler's lists. |
| `54 FAIL`, `x` in whole blocks | Tiles written back late or partly. |
| `54 FAIL`, few pixels, by a small number | The triangle is there; shading differs from Linux's run. |

### Reading `opi_disp_*`

The chain and its reasons are in `docs/notes/orange-pi-zero-2w-hdmi.md`. The step
is 20 plus the chain's stage (21 to 34); each stage's line names the block and is
printed before its first access. A step without a verdict is the one that hung,
and `display: access N, ... DID NOT COMPLETE` names the register.

| Image | A good run's log | On the HDMI port |
|---|---|---|
| `opi_disp_census` | `open:` all 0, the CCU's words, `the display is cold` | nothing |
| `opi_disp_link` | `HDMI controller 21 2a a0 c1, CONFIG2_ID f3`, 18 PHY writes acknowledged, `UP`, then eight `scan:` lines with `PHY lock 1` | a signal of the mode, its colour undefined |
| `opi_disp_pattern` | the same | the TCON's colour pattern for 8 s |
| `opi_disp_bars` | `0 pixels wrong` before and after, `UP`, the `scan:` lines | red, green, blue, cyan, magenta, yellow, grey, black from the left; a white line one pixel wide at the edge; a black square with a white quarter in the top left corner |

The register lines after `UP` are in the format of
`driver/docs/orangepi-zero2w-display-dump-linux-<mode>.txt` behind the image's name.

| In the log | What it points to |
|---|---|
| `open:` not all 0 in the census | Something opened the display before `go`. The other images turn it off first. |
| `stage 2 failed` | A PLL did not lock. |
| `stage 3 failed`, `... did not open` | A CCU word did not take. Compare the words printed. |
| `stage 9 failed`, identity all 0 or ff | The controller has no clock although its gates read open. |
| `stage 11 failed`, fewer than 18 writes acknowledged | The PHY's I2C: its reset, or the slow clock. |
| `stage 11 failed`, 18 acknowledged | No lock: the pixel clock does not reach the PHY, or its supply is off. |
| `stage 14 failed`, line up to 0 | The TCON does not count: its clock, or the gate in the TCON TOP. |
| `HPD 0` in a good run | No sink, or its cable; not a failure. |
| A pattern, but black in `opi_disp_bars` | The display engine: SRAM C, its clocks, the layer. |
| Bars with noise or lines that jump | The display engine does not get its memory in time; compare the underflow count with the pattern's. |
| Red and blue swapped | The layer's format. |

### Reading `opi_gpu_tri_hdmi`

The display's steps are those above plus 100 (101, 102, 121 to 134, 140 to
142); the GPU's keep their numbers, 1 to 54. The display comes up first and
stays on while the GPU works.

On the screen, dark brown (red 64, green 32, blue 0) with a square in the
middle:

| Build | The square | At 1280x720 | At 1920x1080 |
|---|---|---|---|
| in place | the GPU's memory, 64x64 | x 608-671, y 328-391 | x 928-991, y 508-571 |
| `OPI_TRI_HDMI_COPY` | enlarged 8 or 12 times | x 384-895, y 104-615 | x 576-1343, y 156-923 |

The square is black, then light grey, then the triangle on steel blue
(64, 128, 192), from about 4 s to 11.4 s of uptime. The triangle's corners, in
the target's pixels from the square's top left: **red at (6, 5), top left; green
at (57, 14), right; blue at (24, 56), bottom.** That is
`tools/mali/panfrost/tri/pf_tri_g31.ppm` upside down (its red corner is at the
bottom left, its blue one on top), and not mirrored left to right. It is as
expected: the memory's first line is GL's bottom one, and the flip belongs to
the draw (`docs/notes/orange-pi-zero-2w-hdmi.md`, "Which way up").

| In the log | What it proves |
|---|---|
| `layer: 64x64 at 608,328 from 0x62017000, 256 bytes a line, format 5` | The display reads the GPU's memory (`PA` of `target` in step 31's list), and no other. |
| `UP at` | The display runs before the GPU is powered. |
| `stage 5 PASS` | The GPU drew that memory; it is Linux's picture byte for byte. |
| `the copy at 0x63200000, 0 pixels wrong` | Only with the copy: the framebuffer holds the target. |
| `again: 0 pixels of the target differ from Linux's` | The memory is still the picture at the end of the hold. |

| On the screen, with a good log | What it points to |
|---|---|
| Red and blue swapped, the background dark blue | The output's channel order, not the layer's: the background has no format. |
| Red and blue swapped, the background brown | The layer's format. |
| Steel blue missing, brown in its place | The layer's alpha is used although the format has none. |
| The background black | Neither background word shows beside a layer. |
| Slanted or repeated pieces | The pitch. |
| The square stays black or grey | The display engine keeps what it read once, or reads elsewhere. |

### Reading `opi_gl_tri`

The display's steps are those above plus 100; the GL program's are 1 to 6
(`opi_gl_tri/src/gl_scene.h`): 1 EGL and the GPU's bring-up, 2 the shaders, 3
the link, which is where they become the GPU's code, 4 buffers and textures, 5
the draw, 6 its end.

The screen is black, then, at 1280x720: dark teal (0, 64, 72) over the whole
screen; a rectangle, x 128-1151, y 72-647, whose corners run into each other:
**blue top left, yellow top right, red bottom left, green bottom right**; in
its upper left part a black square, x 272-527, y 104-359, with an **orange
capital F** (255, 128, 0), upright and not mirrored.

| In the log | What it proves |
|---|---|
| `glLinkProgram: ok` | The compiler ran on the board and the GL took its program. |
| `glGetError 0x0`, `kicks 1, lost 0` | One frame, both job chains done. |
| `0 points wrong`, then the same CRC-32 twice | The picture in memory is the one above, and nothing wrote it while it was held. |

| On the screen, with a good log | What it points to |
|---|---|
| Upside down (the F too) | The window surface's flip. |
| Red and blue swapped | The layer's format. |

### Reading `opi_gl_spin`

The display's steps are 121 to 134; the program's are 1 (EGL, the GPU, the
shaders), 2 (the animation, 60 s) and 3 (the first frame once more, read back
and held).

On the screen, at 1280x720 on dark teal (0, 64, 72): a **square of 400 pixels in
the middle, turning anticlockwise, a turn in 4 s** at 60 frames a second, with a
bright F on a dark ground, red, green, blue and yellow from corner to corner;
and a **white bar** as high as the screen that crosses it from left to right in
2.7 s. The end is the first frame: the F upright and not mirrored, blue top
left, yellow top right, red bottom left, green bottom right, the bar at the left
edge. A capture while it turns must show the bar straight: a step in it is a
torn frame, if the capture card itself does not make one of two.

| In the log | What it proves |
|---|---|
| `the first frame is on the screen at ... ms, written at line N` | The TCON's flag came and the layer was added. |
| `N s: 60 frames, worst 16... us, work W us, lines A-B, late 0`, a line a second | Every refresh showed a new frame. `work` is the longest time a frame took without the wait; `lines` are the TCON's at the writes, close together. |
| `30 frames, worst 33... us` | `work` is longer than a refresh: every other one is missed. |
| `late` more than 0 | Something kept the CPU for 100 us in the wait; that frame came one refresh later, whole. |
| `frame 0 again: 0 points wrong` | The GPU still draws the right picture after the run. |

| In the log | What it points to |
|---|---|
| `spin: FAIL` or no first frame, `eglSwapBuffers: FAILED` | The blanking's flag does not come with the interrupts disabled, or the display closed. |
| Frames above 61 a second | The flag is not taken back by writing 0. |

### Reading `opi_gl_fault`

Every kind of failure of a GPU job, one after the other, and an ordinary frame
after each. The display's steps are 121 to 134; step 1 is EGL, the GPU and the
programs. For case *n* (from 0) step 10(*n*+1)+1 is the frame that fails, +2 the
frame that waited behind it, +3 the ordinary frame.

On the screen: `opi_gl_spin`'s frame 0, standing still (the F upright, the bar at
the left edge), for about ten seconds. A flash of another picture between two
cases is the frame that failed.

| Case | What fails | What the log must say of it |
|---|---|---|
| 0 | the fragment job's framebuffer pointer is unmapped | slot 0, a translation fault (`AS_FAULTSTATUS` 0x..c0 to 0x..c7) at an address in the page `0x20000000` |
| 1 | the vertex/tiler job's tiler context is unmapped | slot 1, the same |
| 2 | its attribute buffers are unmapped | slot 1, the same |
| 3 | the tiler heap has one page for 4000 triangles | slot 1, a fault (`JS_STATUS` 0x60 is OOM) or `timed out`: which one is not documented |
| 4 | a fragment shader that does not end | slot 0, `timed out`, after 500 ms |
| 5 | a vertex shader that does not end | slot 1, `timed out`, after 500 ms |
| 6 | a fragment fault while an ordinary frame waits behind it | as case 0; `the frame behind it: 0 points wrong` |
| 7 | a hang while an ordinary frame waits behind it | as case 5; `the frame behind it: 0 points wrong` |

The log first says `an ordinary frame before any failure: 0 points wrong`. Each case prints `osal(mali-jm): kick N LOST` with the registers, `the GPU was
restarted (restart n+1)`, and ends with `case n: PASS: ... the next frame: 0
points wrong`. Then `0 of 8 cases failed`.

Two lines follow for failures one after the other (steps 101 and 102): `24 times 1
failures and an ordinary frame: PASS` is more losses than the OSAL's 16 in a row,
each with a good frame after it, and `1 times 15 failures and an ordinary frame:
PASS` as many in a row as it takes without giving the GPU up, less one. The run ends
with `lost 47, restarts 47` and `VERDICT: the image reports PASS`. After that the usual end: `display off rc 0`,
`GPU off rc 0`, `halted`.

| In the log | What it points to |
|---|---|
| `NOT restarted: every later kick is -EIO` | The GPU did not come back from its reset, or its address space did not take the tables. The case is the one to look at. |
| `the first read after the loss gave out a pixel` | The GL library no longer withholds it (`read_pixels_sync`): an application would take the lost frame's memory for a picture. |
| `the same frame read again: 0 points wrong` | The picture is right, a read of it failed. |
| `the next frame: N points wrong`, and as many read again, nothing more lost | The restart left something behind: a quirk, a power block, stale translations. |
| case 3: `0 lost and 0 restarts` | The GPU did not stop at the heap's end: look at what it wrote. |
| case 3: slot 0 instead of 1 | The tiler dropped the triangles without an error, or one page was enough. |
| case 6: `the second kick was submitted after the first had ended` | The slow frame was too short (`the slow frame: ... rounds in ... us`): the overlap was not tested. |
| case 6: slot 1, `timed out` | The slow frame was too long: the same line. |
| no line after `case n:` | The GPU holds the bus: the step has the case. The watchdog resets the SoC. |

### Reading `opi_slint`

`examples/slint` built with `slint.conf`
(`driver/zephyr/lib/board/orangepi_zero2w/`). The screen stays black for half a
minute after the start: the first frame links every program of the renderer
before anything is shown.

On the screen: the vehicle cluster, 1024x600 in the middle of black, its
gauges and values moving with the demo's drive, for four minutes; then the last
frame held for 5 s.

| In the log | What it proves |
|---|---|
| `slint: window 0:` to `window 3:`, `slint: GL_RENDERER` | The windows are in the carve-out and EGL is up. |
| `frame 1 (build + default state): rc 0, ok` | Every program compiled on the board. |
| five `slint: point` lines, `slint: check PASS` | The first frame's colours at the reference points are the other boards'. |
| `slint-frame: frames=120 ms_per_frame=X`, again and again | The frame time, the wait for the blanking in it: 16.67 when every refresh showed a frame, up to 33.33 when a frame takes longer than one. |
| `board: N s: F frames, worst ... us, work W us, ...`, a line a second | As `opi_gl_spin`'s. |
| `slint: animation: N frames in 240... ms` | The run went to its end; the verdict is `slint: PASS`. |

| In the log | What it points to |
|---|---|
| `yakogl-refusal: link errno=-95` and a shape's name, then Slint's panic | A program the arch-7 compiler does not translate. |
| `vdd-gpu-sys not read: rc -5 refusal R detail D` | 1: the bus's clock is not the 24 MHz oscillator. 2: the step in D's second byte (`ip/sunxi_twi.rs`, `Step`) got the status in the first, 0xff for no end. 3: another PMIC. |
| Nothing after `GL_RENDERER`, the reset 16 s later | One link took a watchdog period, or hung. |
| A Rust panic about an allocation | The C heap (`app.conf`) or the UI heap is too small. |
| `osal(mali-jm): kick N LOST`, `slint: a frame was lost` | A chain faulted or took 500 ms. The line has the slot and the fault; the GPU was restarted and the run goes on. |
| `the interrupt GIVEN UP` in the OSAL's last lines | The job interrupt came again and again with nothing to do. The pictures are right, the frames slower. |
| `-EIO` and a fault address in the tiler heap | A frame needs more than `YAKOGL_MALI_JM_HEAP_BYTES`. |

With `slint_prof.conf` after `slint.conf` the log also has `prof:` lines: three when
the animation starts, then five every ten seconds, in microseconds a frame.

| In the log | What it says |
|---|---|
| `CPU N kHz measured` | About 1008000: the SPL's rate. About 408000: the SPL did not reach the PMIC. |
| `D-cache 1 I-cache 1` | A 0 explains a slow CPU by itself. |
| `a byte load: A ps cached, B ps from the GPU's memory` | B times the bytes read back a frame is what a read-back costs. |
| `a 16-byte store: A ps to the GPU's memory, B ps to cached memory and cleaned` | A times a frame's stores to the GPU's memory is their cost; B is what they would cost in a cached mapping. |
| `frame`: `draw`, `swap`, `wait`, `show` | Their sum is the frame. `swap` is the CPU's work at the frame's end, `wait` the time for the frame before it on the GPU, `show` the time to the blanking. |
| `GPU`: `vertex+tiler`, `fragment`, `idle` | The two chains, and the time between kicks. `idle` near 0: the GPU sets the frame rate. |
| `waited for`, `in flight` | All the CPU's waits for the GPU; 200/100 is a frame submitted behind a running one each time, 100/100 no overlap at all. |
| `ends irq`, `poll` | Who saw the chains end. All `poll`: the interrupt does not arrive. |
| `draw`: `render` less `in GL` | Slint and FemtoVG themselves. |
| `gl`: time/calls by kind | The GL core and the back end. |
| `steps` | The draws again, before the bar the GL core, after it the back end. `code` is the program lookup and the blend shader; `zs` the checks, the arenas and the copy of the draw's descriptors to the GPU's memory. |

### Reading `opi_slint_soak`

The Slint sample built with `slint.conf` and then `slint_soak.conf`: the same
picture for 118 minutes, the fuel gauge empty and full again every 23. It ends
by itself, two hours after its start; the board is back in Linux a minute later.

Two lines a minute, both for the whole minute:

```
board: S s: F frames, worst W us, work K us, lines A-B, late L
soak: M min: F frames, lost 0 restarts 0 gl-lost 0 refused 0; KiB: gl N/H held D, keep N/H, c N/H free R, ui N/H free R
```

| In the log | What it proves |
|---|---|
| `soak: starts at`, `soak: ends at`, a `vdd-gpu-sys` line after the one and before the other | The run went from end to end, and the GPU's supply is what it was. |
| `soak:` 1 min to 118 min, none missing | The log held the whole run. A `[noua: records A-B were overwritten` says that it did not. |
| `lost 0 restarts 0 gl-lost 0 refused 0` in every line | No kick failed, and the library gave up no frame and no draw. |
| `gl`, `keep`, `c`, `ui`: now/the most so far | The GPU memory's pages, the compiler's results, the C heap, Slint's heap. After the first minutes the second number stands still and the first goes up and down below it. |
| `soak: since the first minute, in bytes:` | What each holds more than after the first minute. Near 0 but for what the moment of the frame explains. |
| `board:` lines: `F` 3600, `worst`, `late` alike in the first and the last ten | No drift in the frame rate or the blanking. |
| `the tiler heap: at most A of B KiB used by a frame` | How far the GPU ever wrote into it. |
| `slint: PASS` | The first frame's check and every swap. It does not judge the numbers above. |

| In the log | What it points to |
|---|---|
| A first number of `gl`, `c` or `ui` that rises by the same amount every few minutes | A leak in the GL library, in the compiler or C code, or in the sample. |
| `keep` rising after the first minutes | Programs linked again and again. |
| `held` rising | Freed GPU memory that no finished kick gives back. |
| `F` falling, or `worst` rising, over the run | A list that grows, or a CPU that is slowed down: compare the `work` times. |
| Nothing for the last minutes and `halted` missing | A hang: the watchdog reset the board. The last lines and the step say where. |
