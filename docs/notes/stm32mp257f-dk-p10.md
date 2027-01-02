<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK P10: direct boot from the bootloader, and the `tools/board.sh` sign-off

The STM32MP257F-DK's P10: what direct boot from ST's own U-Boot means here
(the env-armed one-shot as the sign-off row, the counted default as the
product proof, the FIP never written), the board constraints, what
`tools/board.sh` needs for a DK row (steps, verdict line, record layout,
reset by resource), the gap list with the file each gap lives in, the
board-session order and what is not verified.

Roadmap item P10 (`docs/notes/pre-study-stm32mp257f-dk.md`, the P10 row after
P9): boot the DK's images straight from its own bootloader and sign the board
off through the common runner `tools/board.sh`, as the other boards are. This
note is the procedure and the gap list, written on the host from the tree after P9, and
refreshed against main after the P10 runner steps landed (section 5 says which
gaps are closed and by which commit). **Status: the sign-off set of step 5 has run through `tools/board.sh`
on the DK; since then `tree` and the hang trial have run through it too
(`tools/cts/log/2027-01-02-mp2-gles2-fb43235c-board-tree/`); the other steps
are not recorded by a slice.**
What the board has already shown for the boot paths is cited from its notes,
and what is not shown is in section 7.

`tools/board.sh`, `tools/board/stm32mp257f-dk.sh` and
`tools/board-stm32mp2.sh` are cited by function or verb name. Other citations
are `file:line` on main as of the refresh; they move with the files, so a line
that no longer resolves is a stale citation, not a finding. The note
carries no board address, host name, console path or serial: those come from
the environment (`BOARD_HOST`, `BOARD_UART`) and the farm's leases only.
This note edits no runner; section 4 says what the row needs from
`tools/board.sh` and section 5 which of it has landed.

## 1. What "direct boot" means here, and which path it takes

The i.MX8MP's and the Pi's "direct boot" replaces or skips the vendor
bootloader (`docs/notes/am62p-direct-boot.md`, `docs/notes/imx8mp-direct-boot.md`
use `driver/samples/zephyr/boot_stage2`). **That is not P10.** The pre-study
keeps the DK's chain as ST built it: TF-A v2.10 BL2/BL31, OP-TEE 4.0, ST's
U-Boot 2023.10, and the replacement of U-Boot proper is "a later item"
(`docs/notes/pre-study-stm32mp257f-dk.md`, "Boot route for sign-off"). For
P10 a direct boot is:

> ST's own U-Boot, on the boot that follows a reset, loads the image from the
> microSD's bootfs and `go`es to it at `0xa0000000` (EL2, MMU and caches off,
> `docs/notes/pre-study-stm32mp257f-dk.md` Q8), with no kexec, no jump from
> Linux, and nobody typing at the U-Boot prompt; the image's end (PSCI reset
> or OP-TEE's watchdog) puts ST's Linux back.

The FIP (fip-a, fip-b), BL2 (fsbla1/2), the FWU metadata and U-Boot itself are
never written. Three paths in the tree meet that definition's neighbours;
the table says which is P10's:

| Path | Armed by | Image on bootfs | Runner | Is it "direct"? |
|---|---|---|---|---|
| **typed one-shot** (`BOARD_BOOT=uboot-mmc`, or `uboot-tftp`; no longer board.sh's default for the DK) | nothing stored: the runner types one line at ST's prompt over the console, `mp2z_*` variables in RAM only | `/boot/yakogl/mp2z-<token>.{scr,bin}` | `tools/board-stm32mp2-uboot.sh` (`:5-48`) | no: the console is written to; it is the typed route of `docs/notes/stm32mp257f-dk-uboot-boot.md` |
| **env-armed one-shot** (`BOARD_BOOT=uboot-sd` in board.sh, its default for the DK; `BOARD_BOOT=standalone` is gone and refused) | `preboot=run yako_hook`, then per run `yako_once` and `yako_file`, in the `u-boot-env` partition, edited from the host by `tools/uboot_env.py` | `/boot/yakogl/once-<token>.bin` | `tools/board-stm32mp2.sh` (its header comment) | **yes, this is P10's sign-off route**: U-Boot's own `preboot` runs before the autoboot countdown, the console is only read, and every run P6-P9 used it |
| **counted default** | `boot_prefixes` gets `/yakogl/standalone/` in front, plus `mp2s_*` | `/boot/yakogl/standalone/{boot.scr.uimg,default.bin}` | `tools/board-stm32mp2-standalone.sh` (header, `:1-60`); board.sh: `default`, `nodefault` and, with `BOARD_BOOT=sd-default`, `status`, `install`, `uninstall` | **yes, the product form**: runs N boots from power-on with no host (`docs/notes/stm32mp257f-dk-standalone.md`, the stage-5 "standalone boot"), then Linux |

Decision for P10 (an assumption, section 7), and the one `tools/board.sh`
now carries: the sign-off *row* is the env-armed one-shot, which is board.sh's
backend `uboot-sd` and its default for the DK (the counted default is
`sd-default`; the typed route is named with `BOARD_BOOT=uboot-mmc|uboot-tftp`),
 because it is what P6-P9 ran, it needs no console input,
and its undo is a single variable set; the counted default is run once with the
P10 image as the product-form proof (`default <image> 2` as on 2026-11-23,
`docs/notes/stm32mp257f-dk-standalone.md`, "Board run"), not as a row.
`forever` is never used without a person (`BOARD_PERSON_PRESENT=1`).

### The variables each path changes

| Path | Stored variables it writes (U-Boot `u-boot-env`) | Undo, printed before the change |
|---|---|---|
| env-armed one-shot | `preboot` (only when the stock environment has none; a preboot of another value is never overwritten: rc 7), `yako_hook`, `yako_mmc`, `yako_addr`, `yako_part`, `yako_bootcmd_prev` at `install`; `yako_once`, `yako_file` per run (U-Boot deletes `yako_once` and saves before it loads anything) | `uninstall` (deletes `preboot` when it is exactly `run yako_hook`, and every `yako_*`); `disarm` clears a pending one-shot and staged images; the pristine environment is kept on the host (`records/stm32mp257f-dk/uboot-env/`) and on the card (`/boot/yakogl/backup/u-boot-env.bin`) |
| counted default | `boot_prefixes`, `mp2s_ver`, `mp2s_left`, `mp2s_prefixes` (the inactive copy, flags + 1, as U-Boot's `saveenv` does) | `nodefault`; `uninstall`; at the prompt `setenv mp2s_left 0; saveenv; boot`; no console: the card in a PC and `tools/mp2s_card_undo.sh --yes <bootfs partition>` |
| typed one-shot | none stored | the typed line's first command echoes the undo; `disarm` removes staged files |

`bootcmd` is never written by any path (it is ST's; the `bootcmd` fallback
prefix of the env-armed route is typed by a person only when `preboot` is
unavailable, and `uninstall` then stops with NEEDS A PERSON until it is
put back).

## 2. The board constraints (binding)

These bind every step, here and in the board sessions of section 6. They are
the runners' own guards (`dev_guard` and `card_check` in
`tools/board-stm32mp2.sh`; `guard_path` in `tools/board-stm32mp2-standalone.sh:175-200`;
`docs/notes/stm32mp257f-dk-uboot-boot.md` section 10):

- **Never write** the partitions `fsbla1`, `fsbla2`, `metadata1`, `metadata2`,
  `fip-a` or `fip-b`; the FWU metadata is only read. Never write `vendorfs`,
  `rootfs` or `userfs`.
- **Never write the eMMC**, and never read it: the eMMC is the disk whose
  `/sys/block/<disk>/device/type` says `MMC`, never a `mmcblk` number (Linux
  numbers the card and the eMMC differently from boot to boot) and never
  `/dev/disk/by-partlabel`, which names the eMMC's partitions.
- **Never repartition** (`gpt`, `part`, `sgdisk`), create a file system, or
  load or unload a kernel module; never touch Tailscale or sshd.
- **Change only** (a) files under `/boot/yakogl/` on the card's bootfs (never
  a stock file under `/boot`: `boot.scr.uimg`, the extlinux files, `Image.gz`
  and the device trees are checked unchanged against `boot-sha256.txt`), and
  (b) the runner's own U-Boot variables of section 1 in `u-boot-env`, by one
  `dd` of one copy, read back byte for byte, the pre-edit bytes put back at
  once on a mismatch. **Each change has its undo printed first**; a step whose
  runner has not printed the undo does not run.
- A result that looks like a hardware fault is checked against the USB-C
  supply first: BL2's `Reset reason:` line (`Power-on reset`, `Brownout
  reset` mean the supply; `IWDG system reset` means the watchdog)
  (`docs/notes/stm32mp257f-dk-bringup.md`, "When it looks like a hardware
  fault: supply first").
- Images are built from origin/main commits only, run from a detached
  checkout, with the commit in the record (`tools/cts/README.md`, board rules).

## 3. What a P10 run is, end to end

For the env-armed route (the runner's own header, its `run` verb in `tools/board-stm32mp2.sh`):

1. Host: the image check (AArch64 `Image` header, footprint inside
   `0xa0000000..0xb0000000`, the marker `gc_wdog_arm: armed`).
2. Board lock and pre-checks (ssh, no foreign session, the hook as written,
   no one-shot pending, free space on bootfs, the console free); the undo is
   printed here.
3. Stage `/boot/yakogl/once-<token>.bin`, read back by sha256 after dropping
   the page cache.
4. Start the console capture (`BOARD_UART`, read only).
5. Arm `yako_once` and `yako_file`, read back with `dd` and decoded on the
   host; from here any exit disarms.
6. Reboot. U-Boot's `preboot` loads the image, `go`es to it; the image ends in
   `mp2: <why>: PSCI SYSTEM_RESET at <n> ms` (or OP-TEE's watchdog, about 32 s
   after a hang); Linux is back about 35 s after the reset.
7. Check the one-shot is gone, remove the staged image, write the record,
   print the verdict line.

The image is bounded by `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` (20 s default,
100 s for gl_test, 600 s for dEQP, `docs/notes/stm32mp257f-dk-p9.md` section 2)
and the runner's `RUN_BOUND`/`RETURN_BOUND`.

## 4. What `tools/board.sh` needs for a `stm32mp257f-dk` row

`tools/board.sh` knows the DK: its facts (`hook_stm32mp257f_dk_facts` in
`tools/board/stm32mp257f-dk.sh`:
`BOOTS="uboot-sd uboot-mmc uboot-tftp"`, `YAKO_ADDR=0xa0000000`,
`LOAD_END=0xb0000000`, `MARKER='gc_wdog_arm: armed'`,
`END_RE_DEFAULT='^mp2: .*: PSCI SYSTEM_RESET at [0-9]+ ms'`, `LEGACY_RE` empty),
the verb gate by backend (`hook_stm32mp257f_dk_early`), the env-armed runner's
call under the lease (`mp2_oneshot`) and the typed route's (`mp2_uboot` and
`mp2_lease`, `HOLD_MAX` 2100 s), all in the same file. The backend `uboot-sd` (the
default) hands `run [--expect-watchdog]`, `probe`, `status`, `install`,
`uninstall` and `disarm` to `tools/board-stm32mp2.sh`; `BOARD_BOOT=sd-default`
hands the counted default's `status`, `install` and `uninstall` to
`tools/board-stm32mp2-standalone.sh`; `default` and `nodefault` go there with
any backend. What a P10 row needs on top, in the order of the board.sh steps
(the header of `tools/board.sh`, what `run` does):

| Step | What it needs for the DK | State today |
|---|---|---|
| 1 image check | the DK window and marker | wired (`hook_stm32mp257f_dk_facts`) |
| 2 lock, lease, pre-checks | the runner takes the board lock itself, board.sh takes only the lease (`mp2_lease`; `mp2_oneshot` computes `HOLD_MAX` from the runner's bounds); the pre-checks are the runner's | wired for every route, the env-armed one too |
| 3 clear the result sink | none: the DK has no SNVS-like sink, the console is the record | n/a |
| 4 stage and read back | the runner's, by sha256 | the runner's |
| 5 console capture | `BOARD_UART` read only (the typed route also writes it); `BOARD_UART=file:<path>` or `BOARD_CONSOLE_LOG` for a console the farm leases (`console_file_check`, `console_file_start` and `console_from_file` in `tools/board-stm32mp2.sh`) | the runner's |
| 6 boot | `BOARD_BOOT=uboot-sd`: the armed one-shot; `run` arms it itself, `install` puts the hook | wired, under the lease |
| 7 wait for the end | `END_RE` above, bound `RUN_BOUND` + `RETURN_BOUND` | the runner's |
| 8 read the records | the DK's image prints `yk-record:` lines (`driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c:37`) | decoded by both runners (`result=record:<KIND>`, `resets=`, `record=`); the fallback `result=` is the image's final PASS/FAIL line |
| 9 the verdict line | board.sh's format, section below | the DK runners print shorter variants |
| 10 clean up | one-shot gone, staged image removed | the runner's |

**The verdict line.** board.sh's shape (the header of `tools/board.sh`, "The
verdict line") is
`board.sh <board> <name> rc=<rc> verdict=<v> boot=<backend> <row|DEV>
boot_verdict=<bv> result=<record:KIND|legacy:end line|none> resets=<n|absent>
record=<w0,w1,w2,w3|absent> back_after=<s>s`. The env-armed runner prints
`... boot=uboot-sd <row|blind> boot_verdict= result=<record:<KIND>|pass:<prog>|fail:<prog>|none>
back_after=` and, when the console has a `yk-record:` line, `resets= record=`
(the header of `tools/board-stm32mp2.sh`; printed by its `verdict_line`), the typed runner
`... boot=<uboot-mmc|uboot-tftp> row boot_verdict= result= resets= record=
env_diff= boot_diff= back_after=` (`tools/board-stm32mp2-uboot.sh`; it decodes the
image's last `yk-record:` line with `yakogl-tools record`, the fallbacks are
`pass:<prog>`/`fail:<prog>`/`none`). A sign-off row needs one
shape. The verdict words that count as a pass are `done` (rc 0) and, for the
hang trial only, `watchdog_reset` (rc 0). `returned` (a blind run) and
`done` with `row_eligible=no` are never a row.

**The record layout.** `<logdir>/<YYYYMMDD-HHMM>-<name>-<sha8>/` with
`meta.txt` (key=value, the `left=` lines of an undo that was cut off),
`console.txt`, `INDEX.txt` (build, image sha256 and build line, times, the
verdict line, every file with its sha256 and line count) and, from the typed
runner, `verdict.txt` (`tools/board-stm32mp2-uboot.sh:124`).
Copies are redacted (IPv4, MAC, host names and the console path or bridge become
placeholders; `BOARD_HOST` is never written). For the DK the directory sits
under the gitignored `records/stm32mp257f-dk/`; no record file is committed
(CLAUDE.md: findings go into commit messages and notes). The env-armed runner's
stamp is `HHMM` (`cmd_run` in `tools/board-stm32mp2.sh`), the typed runner's `HHMMSS` (`tools/board-stm32mp2-uboot.sh:927`).

**The reset, by resource.** No runner and no board.sh code resets a DK that
does not answer, and none can cut its supply. A board that does not come back is
`verdict=not_back`, rc 5 (env-armed) or rc 7 (typed), plus a `NEEDS A PERSON`
line, and the runner never retries. In a farm session the next step is the
*session's*, as the env-armed runner's `NEEDS A PERSON` line says
(`needs_person` in `tools/board-stm32mp2.sh`): after the runner has released
the board, one warm reset through `resource:stm32mp257f-dk-reset`, which pulls
NRST and does not cut the supply, so it is not a power-cycle (although the farm
names its capability `power-cycle`). The session waits for ST's Linux to answer
ssh, runs `disarm` and then `status`, and reads BL2's `Reset reason:` lines on
the console: `Pin reset from NRST` is this reset, and an earlier line since the
run's reboot is a reset from before it (for example the watchdog's). It resets
once only and does not retry the step in the same session. A fault which
survives the warm reset needs a person to unplug the supply. The board is
released and reported, and no other item takes it until its owner says it is
back.

## 5. The gaps, and where each one lives

As of main. A closed gap names the commit that closed it (`git log` finds each
one); an open gap is a change to a file that this note does not make.

| # | Gap | File | State |
|---|---|---|---|
| G1 | `BOARD_BOOT=standalone` forwarded only `run` and `status`; `install`, `uninstall`, `disarm`, `probe` and `--expect-watchdog` were refused | `tools/board.sh` | **closed** by `18d061ecd`: `uboot-sd` forwards every verb (`tree` since G4) |
| G2 | The DK's default `run` was the typed route, which writes the console, and the verdict line names `boot=uboot-sd`, which was not in the DK's `BOOTS` | `tools/board.sh` | **closed** by `18d061ecd`: `uboot-sd` is the first of `BOOTS` (`hook_stm32mp257f_dk_facts`), so the default; `BOARD_BOOT=uboot-mmc` keeps the typed route |
| G3 | Three verdict-line shapes; `resets=` and `record=` absent on the DK's lines because nothing decoded the image's `yk-record:` lines | `tools/board-stm32mp2.sh`, `tools/board-stm32mp2-uboot.sh` | **closed**: `fd97eb027` (typed runner), `42d93d33a` (env-armed runner). The two runners still print different verdict variants (section 4); board.sh prints none of its own for the DK |
| G4 | `tally` and `diff` were not DK verbs in board.sh; `tree` was refused for the DK | `tools/board.sh`, `tools/board/stm32mp257f-dk.sh` | **closed for `uboot-sd`** (plan items p10-tally-diff and board-sh-dk-tree): `tally <rundir>` runs `tools/board-stm32mp2.sh tally <rundir>` and `diff <a> <b>` runs `tools/cts/mp2-p9-diff.py --baseline <a> <b>` (a directory means its `results.tsv`), both host-only (`mp2_hostread`: no lease, no board). The typed routes (`uboot-mmc`, `uboot-tftp`) still refuse both ("not a BOARD_BOOT=... verb", rc 2). `tree [sweep options] <zephyr.bin> <outdir>` runs the dEQP-GLES2 sweep `tools/cts/mp2-deqp-sweep.sh` with `tools/board.sh stm32mp257f-dk` as its runner (`mp2_tree`): each shard is a `run` that takes the board lease and gives it back, the tree holds none, and the exit codes are the sweep's (3: the board needs a person). The typed routes refuse `tree` with rc 2 and point to `uboot-sd`. `tree` has run on the board through board.sh, after `install`, as several calls over ranges of the shard list (a part of the list, not a whole tree), each exiting 0, every shard a row with `boot=uboot-sd` (`tools/cts/log/2027-01-02-mp2-gles2-fb43235c-board-tree/`). The gl_test set has no `tree`; its shards are `tools/cts/mp2-gltest-shards.py`'s |
| G5 | The counted default has no `run`-like verb: `default <image> N` reboots nothing and reads nothing; the reboot, the N-boot console scan and the come-back check are `tools/mp2s_session.sh`, `tools/mp2s_console_watch.py`, `tools/mp2s_record_check.py` and `tools/mp2s_comeback.sh`, none called from board.sh. Its proof is one session, not a row | `tools/board.sh`, `tools/board-stm32mp2-standalone.sh` | **shown** by one P10 board session: `default <image> 2`, then `mp2s_console_watch.py scan`, `mp2s_record_check.py --count 2`, `mp2s_comeback.sh` and `nodefault` all passed (the session's raw records are under `records/stm32mp257f-dk/`, gitignored). The counted default is still no row and no board.sh verb; its walk stays those tools, in that order |
| G6 | `not_back` left the board to a person, and the runner's NEEDS A PERSON line did not say what comes next | `tools/board-stm32mp2.sh` | **closed** by `42d93d33a`, its wording corrected by `247e9b9f0`: the line (`needs_person`) names one warm reset through `resource:stm32mp257f-dk-reset` (not a power-cycle), ssh, `disarm`, `status`, BL2's `Reset reason:`, no retry, and a person to unplug the supply if the fault survives |
| G7 | The runners' headers disagreed on the card's device name; a comment only, the code goes by `device/type` | `tools/board-stm32mp2.sh` | **closed** by `42d93d33a` (the runner's header and the comment above `where_env`), together with a print-only restore |
| G8 | `tools/board/selftest/stm32mp257f-dk_selftest.sh` covers the DK's dispatch with stubs (`:847-1000`) but no P10 row | `tools/board/selftest/stm32mp257f-dk_selftest.sh` | open for what G5 moves (G4's tally, diff and tree are pinned by it; the sign-off runs showed the stubs' verdict-line shape matches the real one, so no case was found missing for `uboot-sd` `run`); the uboot-sd, sd-default and refusal cases moved with `18d061ecd` (`:923-996`) |
| G9 | A `watchdog_reset` run (the hang trial) was not a board.sh flag | `tools/board.sh`, `tools/board/stm32mp257f-dk.sh` | **closed for `uboot-sd`**: `run --expect-watchdog` is forwarded by `mp2_oneshot` to `tools/board-stm32mp2.sh` (verdict `watchdog_reset`) and sets the lease's hold from `WDOG_BOUND`; the self-test pins it (`tools/board/selftest/stm32mp257f-dk_selftest.sh`). The typed route does not carry the flag (the comment in the DK branch of `cmd_run` in `tools/board.sh`): there it stays "call the runner directly". The flag has run on the board through board.sh with the hang build of `mp2_hello`: `verdict=watchdog_reset`, rc 0, and the next boot's BL2 read the IWDG as the reset reason. The README of `tools/cts/log/2027-01-02-mp2-gles2-fb43235c-board-tree/` records it (the runner's console file ended at that line; the lines after it were read by eye and had no PSCI line of the image) |
| G10 | The env-armed route held no board lease before `18d061ecd`: the runner took its own host lock only, so two hosts could drive the DK. `mp2_oneshot` (`tools/board/stm32mp257f-dk.sh`) takes the lease, gives it back on return and on the EXIT trap; a SIGKILL leaves it until its expiry | `tools/board.sh` | **closed** by `18d061ecd`; the lease's place is the open question in section 7 |
| G11 | `tools/board-stm32mp2.sh` had no console-from-file mode (`BOARD_UART=file:<path>`, `BOARD_CONSOLE_LOG`), so on the farm, where the DK's console is a leased serial resource and not a bridge on the host, every DK run was blind (`MP2_NO_CONSOLE=1`) and never a row | `tools/board-stm32mp2.sh` | **closed** by `af8ff04d5` (`console_file_check`, `console_file_start`, `console_from_file`); a fatal-error reset is also no clean end there. Run on the board: the gl_test set and the dEQP-GLES2 shards of step 5 (slices under `tools/cts/log/2026-12-15-mp2-gltest-2f540d98/` and `tools/cts/log/*-mp2-gles2-2f540d98-*`) read the leased console from a file and every shard printed a row (`boot_verdict=complete`, `result=record:...`), none `blind` |

What is still open is in files outside this note (G8 and the typed
route's flag of G9, in `tools/board.sh` and `tools/board/selftest/stm32mp257f-dk_selftest.sh`). G5 is shown by a P10 session, as a walk of the mp2s tools and not as a row.

## 6. The order of the board sessions

All on `resource:stm32mp257f-dk` with `resource:stm32mp257f-dk-console`
(serial) and `resource:stm32mp257f-dk-reset` (a warm reset, not a power-cycle); one session at a
time (the board lock and lease), images from origin/main only, P9's results
first.

1. **Preflight, no change** (`status`, and `probe`): the hook state, the
   stored environment decoded on the host (both copies' CRCs), `fwu: bank 0
   accepted`, free space on bootfs, `/boot` on the SD disk by `device/type`,
   the stock boot files against `boot-sha256.txt`. Reads only.
2. **The env-armed one-shot as the sign-off route**: `install` (undo printed
   first, one environment write), then `mp2_hello` (return trial), `gc_triangle`
   and `gl_test` case 1 through `tools/board.sh` with `BOARD_BOOT=uboot-sd`
   (the default), with the console read from a file on the farm (G11). One verdict line each, records
   under `records/stm32mp257f-dk/`.
3. **The hang trial**: `run --expect-watchdog` with the `mp2_hello` hang build
   (`verdict=watchdog_reset`; the board must be back in about 32 s plus
   Linux's boot).
4. **The counted default**, once, with a P10 image. Its prerequisites: `BOARD_BOOT=sd-default tools/board.sh stm32mp257f-dk install` has been run first (`default` refuses with "not installed ... install first" otherwise), and no `yako_*` (or `mp2z_*`) U-Boot environment variable exists (`default` refuses with "a one-shot is armed or left over"), so the env-armed hook of step 2 is uninstalled (`BOARD_BOOT=uboot-sd ... uninstall`) or was never installed before this step. Then `default <image> 2`,
   `systemctl reboot` by the session, the console read for both image boots
   and the third (Linux), `mp2s_console_watch.py scan`, `mp2s_record_check.py
   --count 2`, `mp2s_comeback.sh --before-boot-id`, `nodefault`, `uninstall`,
   and the `/boot` listing compared with the one before (`mp2s-boot: same`).
   No `forever`.
5. **The sign-off set through board.sh**: the same images as P9's slices, a
   row each (`gl_test` set, dEQP shards as the sweep tool splits them), with
   `tree`, `tally` and `diff` (G4, closed for `uboot-sd`), and the board.sh verdict lines in the notes' "Board
   verdicts" and the run's slice under `tools/cts/log/`.
6. **The undo walk**: `uninstall` (stock boot files `same`, `preboot` and the
   `yako_*` variables gone, the environment equal to the pristine image apart
   from the loop's working variables). The board is left as found.

After a `not_back` or a NEEDS A PERSON at any step: stop the session; one warm
reset through the reset resource; wait for ST's Linux to answer ssh; run
`disarm` and `status`; read BL2's `Reset reason:`; do not retry the step in the
same session. A fault which survives the warm reset needs a person to unplug the
supply (section 4).

## 7. What is not verified

- **What the first P10 sessions showed, and what they did not.** The sign-off
  set of step 5 ran through `BOARD_BOOT=uboot-sd tools/board.sh stm32mp257f-dk
  run`: the gl_test set (`tools/cts/log/2026-12-15-mp2-gltest-2f540d98/`)
  and the dEQP-GLES2 shards (`tools/cts/log/*-mp2-gles2-2f540d98-*`, one slice
  per block of shards; the last block of shards has no slice). Every run
  printed a verdict row with `boot=uboot-sd`, `boot_verdict=complete` and a
  decoded record, no run ended `not_back`, none needed a person, and no
  lifetime ended a run. The dEQP failures are shader results (the arithmetic
  class of `docs/notes/stm32mp257f-dk-p9.md` section 6), not boot or runner
  failures. A later DK session ran the remaining steps: the counted default
  (`default <image> 2`, then `mp2s_console_watch.py scan`,
  `mp2s_record_check.py --count 2`, `mp2s_comeback.sh` and `nodefault`, all
  passing); then `install` and the env-armed one-shot of mp2_hello,
  gc_triangle and gl_test case 1 through `tools/board.sh` with
  `BOARD_BOOT=uboot-sd` and the console read from the farm file, each ending
  `verdict=done`; then the hang trial with `run --expect-watchdog`, which
  ended `verdict=watchdog_reset`; then `uninstall`. Its closing `status`
  matched the preflight `status`. Those steps were shown in a session; its
  records are under `records/stm32mp257f-dk/` (gitignored), not in a slice.
  What the sign-off still lacks is the slice of the last block of dEQP-GLES2
  shards. The env-armed one-shot
  had run on the board for
  P6-P9 before (`docs/notes/stm32mp257f-dk-bringup.md`, "Board verdicts";
  `docs/notes/stm32mp257f-dk-p9.md` section 6), the counted default once
  (`docs/notes/stm32mp257f-dk-standalone.md`, "Board run", 2026-11-23). Those
  earlier runs did not go *through* `tools/board.sh`; the step 5 runs did,
  besides the dispatch's stub tests
  (`tools/board/selftest/stm32mp257f-dk_selftest.sh`).
- **`tree` and `run --expect-watchdog` through board.sh** have both run on the
  board, and the slice `tools/cts/log/2027-01-02-mp2-gles2-fb43235c-board-tree/`
  records them (G4, G9). The `tree` calls covered a part of the shard list, not
  the whole tree, and every boot was a warm one.
- **The decision `uboot-sd` / `sd-default`** (made by `18d061ecd`, not by the
  owner): the env-armed one-shot is the backend `uboot-sd` and board.sh's
  default for the DK; the counted default is `BOARD_BOOT=sd-default` for
  `status`, `install` and `uninstall`, and `default`/`nodefault` with any
  backend; `BOARD_BOOT=standalone` is refused. Anything that calls
  `bash tools/board.sh stm32mp257f-dk` without `BOARD_BOOT` therefore gets the
  env-armed runner, not the typed route (this includes `MP2_SWEEP_RUNNER`,
  `docs/notes/stm32mp257f-dk-p9.md` section 2, which still describes the old
  default; `BOARD_BOOT=uboot-mmc` keeps the typed route).
  `tools/cts/mp2-deqp-sweep.sh` called directly runs `tools/board-stm32mp2.sh`
  and is not affected; `tree` gives it board.sh as its runner. If the owner wants the counted default as the row, G5 grows into
  a board.sh verb.
- **Is `/var/tmp` on the DK on the rootfs?** The board lease is
  `/var/tmp/yakogl-board.lease` (`LEASE` in `tools/board.sh`), and every DK run
  reboots the board. If `/var/tmp` is a tmpfs there, the lease is lost on every
  reboot and must move; if it is on the rootfs it survives. The X2 and the
  ok3572-c have their own cases (beside `LEASE`). **Answered:** `findmnt
  /var/tmp` on the DK printed nothing, so `/var/tmp` is on the rootfs and the
  lease survives the runs' reboots; nothing needs to move.
- **The typed route** (`tools/board-stm32mp2-uboot.sh`, `BOARD_BOOT=uboot-mmc`)
  has had one board run, `mp2_hello` on 2026-11-25
  (`docs/notes/stm32mp257f-dk-uboot-boot.md`, "Board run"), and the
  `uboot-tftp` variant of it has never run on the DK. Whether to keep the typed
  routes at all, now that `uboot-sd` is the default and needs no console input,
  or to retire one or both is open (the owner's call); until then they stay and
  are not P10 rows.
- **The console file** (G11), **answered:** a leased console's bytes, appended
  by the caller to `BOARD_CONSOLE_LOG` (`tools/console_unescape.py --json`, or
  the relay `tools/cts/imx8mp-glmark2-console-relay.py`), give the runner
  enough to print a row, not `blind`, for the gl_test set and every dEQP shard
  of step 5.
- Whether a board.sh row for the DK should carry the typed route's `env_diff=`
  and `boot_diff=` fields is open; the env-armed runner reports the same facts
  as `meta.txt` lines instead.
- The DK's `yk-record:` line, **answered:** it survives the console capture
  and is decoded into the row's `result=record:APP` (dEQP shards) or
  `result=record:CASE` (gl_test) and `record=` (the image's words in hex), with
  `resets=absent` when the image saw no reset. A shard with no dEQP Fail
  reads `verdict=done` (rc 0), one with a Fail reads `verdict=failed` (rc 4).
- Whether ST's `preboot` runs on every DK software release: it did on the
  card flashed with OpenSTLinux v26.06.10 (U-Boot 2023.10-stm32mp-r3.1);
  another release was not seen.
- The reset resource (`resource:stm32mp257f-dk-reset`): the step 5 runs did not
  need it. It is a warm reset over NRST; when it was tried, TF-A read `Pin reset
  from NRST` and `Warm boot.` (`docs/notes/stm32mp257f-dk-lane-z.md` section
  6.6). Its effect on the card's state is not recorded, and neither it nor any
  runner gives a boot after a real power-off. What was recorded from the step 5
  runs is BL2's reason after their own
  reboots: `Reset reason: System reset (SYSRST) (0x2074). Warm boot.`
  (see the commit message of the slice `tools/cts/log/2026-12-23-mp2-gles2-2f540d98-shards069-091/`).
- The i.MX8MP's netboot shape (`docs/notes/imx8mp-netboot.md`: TFTP, SNVS) has no
  DK counterpart beyond the typed `uboot-tftp` route (above).
- The residual: P8's display (after P10) needs the same boot path; its
  timeouts are not part of this note.

Next after P10: P8's display (`docs/notes/stm32mp257f-dk-display.md`), and the
roadmap's remaining stage-5 items.
