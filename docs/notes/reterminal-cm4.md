<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# reTerminal (CM4) as a V3D 4.2 runner: the board's facts

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `5f18ffb6`, `fe215040`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The reTerminal (Compute Module 4, BCM2711 / V3D 4.2) read-only: boot dir,
RAM against the 256 MiB window, bootloader and tryboot, which UART the
console is, HDMI to the NanoKVM, Linux boot time, and what `tools/board.sh`
must do for it.

2026-12-03. Plan #427 item `rt-facts`, read at main `96d83a289`. Every fact
below was read on the board (`reterminal`, a Seeed reTerminal with a Compute
Module 4) over ssh, read-only: no reboot, no tryboot, no write to the boot
partition, config.txt or the EEPROM. Measured on the reTerminal (CM4), not on
the Raspberry Pi 4 (`pi4-elegance`). `pi4` below is `tools/board.sh pi4`
(the pi4 case near the `RUN_BOUND_DEFAULT=420` line, and `# ---- tryboot (pi4)`).

## The facts

| Fact | Value | Command that showed it | Against pi4-elegance / what board.sh does |
|---|---|---|---|
| Model | Raspberry Pi Compute Module 4 Rev 1.0, BCM2711, V3D 4.2 | `cat /proc/device-tree/model` | Same SoC and GPU; the `rpi_4b` Zephyr images run unchanged (DT file `bcm2711-rpi-cm4.dtb`, the firmware picks it). |
| OS, kernel | Raspberry Pi OS arm64, Debian 13 (trixie), 6.12.47+rpt-rpi-v8 | `grep PRETTY /etc/os-release; uname -a` | Linux side only. |
| Boot device | eMMC (`mmcblk0`): p1 vfat 510 MiB on `/boot/firmware`, p2 ext4 29 GiB on `/` | `mount \| grep -E 'boot\|mmcblk'`, `df -h /boot/firmware` | The pi4 path already uses `/boot/firmware` (`df -B1 --output=avail /boot/firmware`, the staging and `TRY_BAK`): same boot dir, **no change**. 444 MiB free, 14 % used; pi4's check wants twice the image (about 100 MiB at most). |
| Firmware files | `start4.elf`, `fixup4.dat`, `bootcode.bin`, `bcm2711-rpi-cm4.dtb`, `kernel8.img`, `initramfs8`, `overlays/` | `ls -la /boot/firmware` | start4 is the pi4 family: the pi4 `kernel=` line in tryboot.txt works. |
| `tryboot.txt` | **does not exist** | `ls /boot/firmware/tryboot.txt` (No such file) | pi4_stage has the `TRY_HAD=0` branch (no stock file: removed after the run). The pi4 stock file may exist; here board.sh must not die on its absence. `config-linux.txt` also absent (no permanent default). |
| config.txt | `[cm4] otg_mode=1`; `[all]` `enable_uart=1`, `ignore_lcd=1`, `dtoverlay=vc4-kms-v3d-pi4`, `dtoverlay=reTerminal,tp_rotate=1`, `dtoverlay=i2c3,pins_4_5`, `gpio=13=pu`, `arm_64bit=1`, `arm_boost=1`, `disable_fw_kms_setup=1`, `display_auto_detect=1` | `cat /boot/firmware/config.txt` | tryboot.txt replaces config.txt for the one boot, so none of these overlays load for the image. pi4_config writes only `[all] kernel=, arm_64bit=1, enable_uart=1, uart_2ndstage=1`: nothing the image needs is lost. The DSI panel overlay is not loaded in the image run (and panel stays dark). |
| cmdline.txt | `console=serial0,115200 console=tty1 root=PARTUUID=... rootfstype=ext4 ... console=tty3 loglevel=0` | `cat /boot/firmware/cmdline.txt` | `serial0` is `ttyS0` (below). Linux kernel log on the console is quiet (`loglevel=0`) but the login prompt is there. |
| RAM | MemTotal 3,881,712 kB (4 GB CM4; ARM 948 MB + GPU 76 MB visible to `vcgencmd`, rest above 1 GiB); System RAM `00000000-3b3fffff` and `40000000-fbffffff`; CMA 512 MiB | `grep MemTotal /proc/meminfo`; `vcgencmd get_mem arm`/`gpu`; `sudo grep 'System RAM' /proc/iomem` | The load window `YAKO_ADDR=0x200000` .. `LOAD_END=0x10200000` (deqp's 256 MiB `sram0`) lies inside System RAM `0..0x3b3fffff` (about 948 MiB). Same window as pi4, **no change**; with 4 GB there is room above it. |
| Bootloader | EEPROM 2024/07/30 14:02:35, version `5f18ffb6...` (release), update-time 2024-11-02, capabilities 0x7f; `rpi-eeprom` package 28.5 (2025-08 images on disk, not applied) | `vcgencmd bootloader_version`; `dpkg -l rpi-eeprom` | tryboot is supported: the `tryboot` and `boot-mode` nodes exist under `/proc/device-tree/chosen/bootloader`, and a 2024 bootloader is later than the 2021 one that introduced `reboot "0 tryboot"` (not run here). Do **not** update the EEPROM (non-goal). The first real proof is `rt-bringup`'s watchdog run. |
| Boot order | `BOOT_ORDER=0xf15`, `ENABLE_SELF_UPDATE=1`, `BOOT_UART=0`, `WAKE_ON_GPIO=1`, `POWER_OFF_ON_HALT=0` | `vcgencmd bootloader_config` | The digits are tried right to left: `5` (USB, SoC XHCI) first, then `1` (SD / the CM4's eMMC), then `f` (restart). The file's own comment says "SD first": it is wrong for this value. The board booted from eMMC (`mount`), so no bootable USB device is attached; a USB stick with a boot partition would win over the eMMC: the runner must not rely on it and a precheck can read `lsblk` for a USB disk. `BOOT_UART=0`: the bootloader prints nothing on the UART (pi4-elegance's setting was not read and must not be assumed equal). `ENABLE_SELF_UPDATE` matters only for an `rpi-eeprom-update`, which board.sh never runs. |
| Tryboot state now | `chosen/bootloader/tryboot` = 0, `boot-mode` = 1, `partition` = 0, `rsts` = 0x1000 | `od -An -tx1 /proc/device-tree/chosen/bootloader/{tryboot,boot-mode,partition,rsts}` | The Linux was a normal boot (tryboot flag 0): same marker pi4 reads. `reboot "0 tryboot"` was **not** run. |
| Watchdog | the BCM2835 PM watchdog (no module listed in `lsmod`, so built in): `/dev/watchdog`, `/dev/watchdog0` (root only), `/sys/class/watchdog/watchdog0`; `fe100000.watchdog` at `fe100000` in iomem | `ls -l /dev/watchdog*; ls /sys/class/watchdog; sudo grep watchdog /proc/iomem` | Same PM watchdog (`fe100000`) as the pi4; the image's `rpi_wdog.c` (marker `board: PM watchdog resets`) resets through the same block. Whether the reset on a CM4 boots Linux again (tryboot flag cleared by the reset, `rsts`) is only known by a run: item `rt-bringup`. |
| sudo, login | `sudo -n true` ok (passwordless); `who` shows only the ssh login of the farm | `sudo -n true && echo ok; who` | Matches what pi4_stage needs (`sudo install`, `sudo tee`). |
| Throttling | `throttled=0x0` | `vcgencmd get_throttled` | none. |
| Linux boot time | systemd: kernel 2.38 s + userspace 13.77 s = 16.1 s to multi-user (NetworkManager-wait-online 5.8 s of it); `ssh.service` active at +7.8 s after the kernel starts (critical chain: `network.target @7.537s`, `ssh.service +229ms`). The firmware stage before the kernel is not in these numbers. | `systemd-analyze`; `systemd-analyze critical-chain ssh.service`; `journalctl -b -o short-monotonic` | The pi4 `RETURN_BOUND_DEFAULT=300` (seconds from the image's end to Linux) is far above this; the runner may keep 300. `RUN_BOUND_DEFAULT=420` is the image's own length and does not depend on the board. First boot after the watchdog reset adds the firmware and an fsck of the vfat boot partition (`fsck.repair=yes`) on the root: allow the pi4 values until `rt-bringup` has timed it. |

## Console: which UART, and the farm's route

- Zephyr's `rpi_4b` board sets `zephyr,console = &uart1`
  (`boards/raspberrypi/rpi_4b/rpi_4b.dts` of the pinned Zephyr, `uart1` =
  `brcm,bcm2711-aux-uart` at `fe215040`, `pinctrl-0 = <&uart1_gpio14>`): the
  mini UART on GPIO14/15, 115200 8N1 (`docs/notes/pi4-v3d-bringup.md`:
  "mini-UART console"). The images' `rpi_4b.overlay` files do not change it.
- On the reTerminal Linux, `/dev/serial0` is `ttyS0` and
  `/proc/device-tree/aliases/serial0` is `/soc/serial@7e215040`: the same
  mini UART, the same pins (`config.txt` `enable_uart=1`; `cmdline.txt`
  `console=serial0,115200`; `ls -l /dev/serial*`, `tr '\0' '\n' <
  /proc/device-tree/aliases/serial0`). The resource's description says the
  header's pin 8 / pin 10 are wired to the farm's serial adapter. So the
  Zephyr image's console and Linux's console are **one and the same wire**:
  `reterminal-console` carries both, as pi4's `PI4_UART` does on pi4-elegance.
  The mini UART's clock follows the core clock: `enable_uart=1` pins it
  (`init_uart_clock=0x2dc6c00` in `vcgencmd get_config`); tryboot.txt of the
  pi4 path has `enable_uart=1` so it stays so.
- Seen on the console (`serial_write` of one CR, `serial_read`): `reterminal
  login: `. A Linux login prompt answers; the kernel log is quiet (`loglevel=0`).
- The route: the console is an MCP serial server of the farm
  (`reterminal-console`, RFC 2217), with one client at a time, exclusive. The
  pi4 case reads `BOARD_UART` (a device path, or `file:<path>` since
  ab961f4e). For the reTerminal the runner reads **`RETERMINAL_UART`**; a
  session that cannot hand the serial port to board.sh uses
  **`RETERMINAL_CONSOLE_LOG`** (a transcript file it tails, the same job as
  `BOARD_UART=file:<path>`). The tailnet name and port stay in the farm's
  environment, never in a file.

## HDMI and the NanoKVM

- Linux sees `HDMI-A-1` as connected with a 1920x1080 mode, enabled
  (`cat /sys/class/drm/card0-HDMI-A-1/{status,modes,enabled}`; the EDID is 256
  bytes: the NanoKVM's). `HDMI-A-2` is disconnected. `DSI-1` (the panel,
  720x1280) is connected. The reTerminal's HDMI is therefore wired to the
  NanoKVM (`kvm-reterminal`).
- `cube_screenshot` through the NanoKVM, three tries, up to 30 s each: "failed
  to capture screenshot" every time. This is the state the resource's
  description predicts: nothing draws on HDMI (`loglevel=0`, `console=tty1`
  with no text, `disable_fw_kms_setup=1`), and a screenshot only works after a
  mode is set and drawing. Making it draw means running `kmstest` on the
  board, which this read-only session did not do. So: HDMI reaches the
  NanoKVM (link and EDID read), a picture is **not** shown yet.
- For the Zephyr images: they set their own mode through the mailbox
  framebuffer and `hdmi_timings` is optional (pi4's `BOARD_HDMI_TIMINGS`,
  default empty). A CM4 reads the NanoKVM's EDID, which offers 1920x1080@60 and
  1280x720. The V3D tests' scoring is on the console, not on a picture, so
  **RETERMINAL_HDMI_TIMINGS stays empty** unless a run needs the capture; if it
  is set, `pi4_timings_check` already refuses a value that is not 17 integers.

## What differs from pi4-elegance, and what board.sh must do

1. Boot dir: `/boot/firmware`, same. No change.
2. `tryboot.txt` is absent: the `TRY_HAD=0` path, the run removes its own file.
   (Check that the pi4 `pi4_stage` takes `bget TRY_SHA` of a missing file
   without dying: lines near 1973 call `sudo sha256sum /boot/firmware/tryboot.txt`
   and die "cannot read" when it is absent. The reterminal case must test
   `test -e` first. This is the one pi4 step this board breaks.)
3. RAM and window: same window, inside RAM. No change to `YAKO_ADDR` and
   `LOAD_END`.
4. Console: one wire for Zephyr and Linux; env `RETERMINAL_UART` and
   `RETERMINAL_CONSOLE_LOG` (the file form), the board's `UART_VAR` is
   `RETERMINAL_UART`. `END_RE_DEFAULT` as pi4; `RETERMINAL_END_RE` overrides it.
5. Return to Linux with no power control: the only way back after the image is
   the PM watchdog reset the image arms (`NB_WATCHDOG`, marker `board: PM
   watchdog resets`) and the firmware's tryboot flag being one-shot. The board
   has no remote power control and nobody at the switch: if the image hangs
   before arming the watchdog, or the watchdog does not reset a CM4, the board
   is **stranded** until a person comes. Therefore the runner must (a) run the
   watchdog image first and only then the others, (b) stop at the first run that
   does not come back, with no retry, (c) leave nothing in `/boot/firmware`
   that makes the next boot of the image again (pi4_undo from Linux; a stuck
   board cannot be undone: tryboot is one-shot so the next power cycle boots
   Linux from config.txt, which never gets `kernel=` here, and
   `config-linux.txt` stays absent so `nodefault` is not an issue).
6. `RUN_BOUND`/`RETURN_BOUND`: keep pi4's 420 s / 300 s until `rt-bringup` has
   timed a watchdog return (Linux ssh is up about 8 s after the kernel; the
   firmware and the reset add to it).
7. Never in a file: the board's address, the serial adapter's address and port,
   the ssh user, any UART device path, the board's MAC (a `smsc95xx.macaddr` is
   on its kernel command line) and its serial number. The runner reads them
   from the environment (`RETERMINAL_HOST`, which connected sets from the
   resource's ssh destination).

## Env names for the runner

| Name | Meaning |
|---|---|
| `RETERMINAL_HOST` | the ssh destination (`user@host`), from `RESOURCE_RETERMINAL_SSH` |
| `RETERMINAL_UART` | the console's device or serial URL, as `PI4_UART` |
| `RETERMINAL_CONSOLE_LOG` | a file the farm's console transcript is written to; board.sh reads it as `BOARD_UART=file:<path>` |
| `RETERMINAL_END_RE` | the console line that ends a run; default is pi4's `END_RE_DEFAULT` |
| `RETERMINAL_HDMI_TIMINGS` | optional `hdmi_timings` (17 integers), empty by default |

Each name has the generic `BOARD_*` form as pi4 does (`BOARD_HOST` and so on,
which win), and the board names are `reterminal` with the alias `cm4`.

## What this session did not decide

- Whether a watchdog reset boots Linux again on this CM4 (tryboot flag, `rsts`
  after the reset): `rt-bringup`.
- A screenshot of an image's picture through the NanoKVM: needs a drawing
  session, only if a check wants HDMI.
- The firmware stage's time to the kernel: not visible from Linux; the console
  log of a first watchdog run shows it.

## Runner procedure: findings of the read-only sessions

2026-12-04. Plan #427 item `rt-note-run`, from the handoffs of `rt-console`,
`rt-row-times` and `rt-images` as the plan reported them, and from the
repository (`tools/board.sh pi4`, `tools/cts/pi4-gles3-tree.txt`,
`docs/es3/board-recipe-pi4.md`). Anything the repository cannot show is marked
**unconfirmed**. Measured on the reTerminal (CM4) where a device was involved.
No address, port, UART path or credential is in this section.

### Console route (`rt-console`)

Linux writes to the mini UART and the farm's `reterminal-console` reads it: one
wire for both (see "Console" above). The console is a farm serial server with
one exclusive client, so `board.sh` cannot open it as a device. Two routes were
found:

1. **File route (the one to use).** `board.sh reterminal` reads
   `BOARD_UART=file:<path>` (planned env `RETERMINAL_CONSOLE_LOG`; the file form
   exists since ab961f4e). The agent fills the file: it loops `serial_read` /
   `serial_expect` on `target:reterminal-console` with `since=<next_offset>`,
   appends each chunk to the file and passes the returned `next_offset` into the
   next call, until the run's end line (`END_RE`) or the bound. Linux login
   text and the image's `verdict=` lines arrive through the same loop. The
   file must be written while `board.sh` reads it: `rt-console-file` checks
   that `board.sh` follows a growing file.
2. **Device route.** `RETERMINAL_UART` as `PI4_UART` on pi4-elegance, for a
   host that holds the serial adapter itself. The farm's console does not hand
   the port over, so this route is not available to an agent session.
   (**unconfirmed** beyond the resource description.)

The tailnet name, port and adapter stay in the farm's environment.

### Row times (`rt-row-times`)

The Pi 4 dEQP-GLES3 tree has **151 rows** by the item's count (the planner's
reading; `tools/cts/pi4-gles3-tree.txt` has 152 non-comment lines at this
commit, so one of them is not a row or the file moved: recount before slicing
sessions). The time of a row is the **watchdog window** the image runs under
(`RUN_BOUND_DEFAULT=420` s plus the return to Linux, `RETURN_BOUND_DEFAULT=300`
s), not the length of the tests inside it. Sessions of **16 rows fit two
hours**: 16 rows x about 7 min is about 112 min; that is the rows' slicing of
`rt-g3-a` .. `rt-g3-j` (0-15, 16-31, ..., 144 to the last row). The exact
per-row seconds of past sessions are **unconfirmed** here (the handoff's
table is not in the repository).

### Images (`rt-images`)

- The deqp stage-1 work directory is `$CONNECTED_DEPS_DIR/deqp-stage1-rpi_4b-gles3`
  (the variable, not a machine path; the machine's cache holds it between
  tasks). The images of the tree are built there from current origin/main.
- The probe images (watchdog, `v3d_clear`, triangle, `gl_test`) and the deqp
  tree images fit the pi4 window `YAKO_ADDR=0x200000` .. `LOAD_END=0x10200000`
  (256 MiB). `board.sh` refuses an image that does not (`nb_check_image
  "$img" "$LOAD_END"`), so a row that does not fit stops before the board is
  touched. The per-image byte sizes are **unconfirmed** here; the load check
  is the authority.
- The CM4 has 4 GB of RAM and the window lies inside System RAM: no change to
  the window (see the facts table).

## Recording a run: the slice

2026-12-09. Item `rt-note-slices`, from `tools/cts/pi4-slice.py` and its
selftest `tools/cts/pi4-slice-selftest.sh` (synthetic fixtures, no board
data), and from `tools/cts/log/README.md` ("The slice format"). One
reTerminal (CM4) run becomes one slice: `tools/cts/pi4-slice.py` writes it,
a pull request with a result adds that slice directory and nothing else, and
no document copies a slice's numbers. The raw run stays under
`records/reterminal/` (gitignored). This section names no count, score or
run commit (owner rule): the slice is the record.

### The slice

`--out` defaults to `tools/cts/log`; the tool prints the path of the slice it
made:

    tools/cts/log/<YYYY-MM-DD>-reterminal-<set>-<sha8>[-rowsAA-BB]/

`set` is `gles3`, `gles2` or `gltest`. The suffix is the session's `rowsAA-BB`
word; for gltest `--suffix` is any word that tells slices of one commit
apart. The directory holds:

- `slice.txt` with `board=reterminal` (never the alias `cm4`), `set`, the
  full 40-hex `commit`, the run `date`, `result=cases`, `listed=all`, and a
  `scope` naming the rows and the tree file;
- `README.md`, whose title line says it was measured on the reTerminal (CM4)
  and which carries the `commit:` line and the session README's body (a
  gltest slice instead gets one section per record, with its `verdict:`
  line);
- one `<LABEL>.console.txt` per image (gltest: `<name>.console.txt`), plus
  the session's tallies and `cycles.txt` where they exist; every `.txt`
  starts with the two SPDX lines and a title;
- `cases.tsv`, read from the consoles by `tools/cts/slices.py cases`.

### Writing it

A dEQP session is `<YYYY-MM-DD>-reterminal-pi4-<set>-<sha8>[-rowsAA-BB]`
(`tools/cts/pi4-gles3-preflight.sh --board reterminal` names it so; the slice
writer wants the full date, not `YYYY-MM`), with a `README.md` that
`tools/cts/pi4-session-readme.py` wrote and that has a `commit:` line whose
sha8 is the directory's; a GLES2 session's consoles are labelled by
`tools/cts/pi4-full-tree.txt`:

```sh
python3 -I tools/cts/pi4-slice.py --set gles3 <session dir>
python3 -I tools/cts/pi4-slice.py --set gles2 <session dir>
```

A gl_test run is its `tools/board.sh reterminal run` records under
`records/reterminal/`; a record names no full commit, so `--commit` gives it
(`--date` and `--suffix` tell runs of one commit apart):

```sh
python3 -I tools/cts/pi4-slice.py --set gltest --commit <sha40> records/reterminal/<run>...
```

The tool refuses, exit 2 and nothing written: a directory that is not a
reTerminal session of `--set` (a Pi 4 session, or a `gles2` session given
`--set gles3`), a README with no `commit:` line or a sha8 that is not the
directory's, a console that names no build (`v3d_deqp: build <id>` /
`v3d_gl_test: build <id>`) or a build of another commit, a gltest record
whose `meta.txt` names another board, gltest without `--commit`, and a slice
directory that already exists: a slice is never overwritten.

### Checks before the commit

`pi4-slice.py` runs both checks on the directory it wrote and removes the
slice when either fails; run them again before the commit:

```sh
python3 -I tools/cts/slices.py check tools/cts/log/<slice>
python3 -I tools/cts/check-redaction.py --files tools/cts/log/<slice>/*
```

`slices.py check` holds the directory name to `slice.txt`. A redaction hit
(an address, a serial-device path, a board serial) is in a console, never in
a finished slice: redact the session source with
`tools/cts/console-redact.py` and write the slice again.
