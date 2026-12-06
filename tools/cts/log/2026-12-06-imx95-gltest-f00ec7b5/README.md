# Verdin iMX95 gl_test through tools/board.sh imx95 (uboot-mmc), at f00ec7b5

B7 step (2') of `docs/notes/pre-study-imx95.md` (plan #22378, item #25236;
issue #7): `tools/board.sh imx95` with `BOARD_BOOT=uboot-mmc` stages an image
on the eMMC's root file system, catches U-Boot's prompt, types the one-shot
(load, md5, go), keeps the console, and returns the verdict. Run on
2026-12-06, 13:33:30 to 13:34:33 JST (host clock), on the Toradex Verdin
iMX95 (Mali-G310) on its Mallow carrier.

## What ran, against what

- Commit: `f00ec7b5` (`f00ec7b5436257747cb36fd89fbe1746e541d597`, on
  `origin/main`). The image and `tools/board.sh` both come from a detached
  checkout of it: the runner prints `build v0.1.0-5773-gf00ec7b543`, the image
  prints `sample: build tree=v0.1.0-5773-gf00ec7b543 table=6c5b8a70` and
  `vi95_gl_test: build v0.1.0-5773-gf00ec7b543`.
- Image: `driver/samples/zephyr/gl_test` for `verdin_imx95/mimx9596/a55`,
  `-DYAKOGL_WERROR=ON` (as the gate's row builds it), no source or conf change.
  `zephyr.bin` 5,325,976 bytes, sha256
  `2cb3612bc3737da0dbfa10ee8eaf0389b1c1d8bda27879ced3b3b594fe6477fa`, md5
  `1c5f79fce4cd36da6881d8b29d348de1`; footprint (`image_size`) 97,263,616
  bytes; lifetime 300 s (`fed until 300 s of uptime`) plus WDOG3's 60 s.
- The image file was copied out of its build directory before the run, so
  `INDEX.txt` says `image build: absent (no build id in a build.ninja beside
  the image)`; the build line the image prints at boot is in `INDEX.txt` and
  `console.txt`.

## The command

```
BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... \
    tools/board.sh imx95 run <zephyr.bin> <records>/verdin-imx95 gltest
```

`BOARD_HOST` is the board's ssh login, `BOARD_UART` the console bridge as
`host:port` (raw TCP; names only). No other client held the bridge. Before
the run a marker line written from the board's Linux to its console UART
was read through the bridge.

## Verdict

`tools/board.sh`'s verdict line, verbatim (exit code 0):

```
board.sh imx95 gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP resets=absent record=594b0201,00000001,00000000,00000000 back_after=54s uptime=21s
```

The helper's phase scan (`INDEX.txt`):

```
imx95-scan: verdict=done back=yes lines=3336 cycles=2 spl=+0.0s uboot=+0.7s stopped=+2.0s script=+2.0s refused=absent loaded=+2.0s go=+3.5s image=+3.6s armed=+3.6s result=+19.2s image_end=+19.2s watchdog=absent linux=+25.6s
```

The steps, in order, as `tools/board.sh` and its helper logged them:

1. ssh: the board lease, the board's Linux up, `/var/yakogl = mmc 0:2
   /var/yakogl (/dev/mmcblk0p2)`, no leftover `once-*.bin`.
2. The BBM record: `imx95_bbm_record: no SCMI raw interface ... the record
   cannot be read from Linux`; board.sh then takes the console as the
   record (`no BBM record from Linux (...): the console capture is the
   record`).
3. The image staged as `/var/yakogl/once-gltest-2cb3612bc3737da0-1796531610.bin`
   and read back equal after dropping the page cache.
4. The helper (`typed.log`): `connected, waiting for U-Boot's Net: line`,
   `prompt seen after 1 key(s): autoboot stopped`, the load line typed
   (`echo exact`), `md5 matches the host's: typing the go line`, the go line
   typed.
5. The console: `vi95z: loaded 514498` (hex: 5,325,976 bytes), `md5 for
   d0000000 ... d0514497 ==> 1c5f79fce4cd36da6881d8b29d348de1`,
   `vi95z: go 0xd0000000`, `## Starting application at 0xD0000000 ...`.
6. The run:
   ```
   gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 529
   osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
   gl_test: OK (rc=0)
   yakogl: draws refused 0
   gl_test: PASS
   yk-record: 594b0201 00000001 00000000 00000000
   verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15629 ms
   ```
7. The board came back to its Linux by itself (`LM Boot reason: sw`), ssh
   answered from a new boot (uptime 21 s), board.sh removed the staged file
   (`removed (read back)`).

## Resets and span

- Resets: one, the image's own end (PSCI `SYSTEM_RESET` at 15,629 ms). No
  WDOG3 reset (`watchdog=absent`), `osal(mali): restarts 0`.
- Span: board.sh 13:33:30 to 13:34:33; the reboot at 13:33:39, the go at
  13:33:49, the run over at 13:34:05, Linux's kernel started at 13:34:11
  (raw record).

## Board state

U-Boot's stored environment and boot command were not written: the typed
route stores nothing (no `yako_once`, no `saveenv`). Read over ssh before
(13:19) and after (13:35): `bootcmd=run yako_hook; bootflow scan -b`,
`yako_once` empty, `yako_file` unchanged. The boot partitions were not
written (no write command is typed or run). board.sh prints no boot
partition hashes.

## Files

- `console.txt`: the console from the first `U-Boot SPL` after Linux's
  reboot through the next U-Boot up to its bootflow scan, from board.sh's
  `console.txt` (host time `HH:MM:SS` in front). Control bytes are written
  as `\xNN`, the banner's serial number is replaced by
  `tools/cts/imx95-redact-check.py --fix`. It ends before the bootflow line
  that names the eMMC's device node (`mmc@...`, which the release redaction
  scan reads as an e-mail address); the Linux shutdown before and the load
  and boot of Linux after are left out (host name, network, the console
  UART's name).
- `INDEX.txt`: board.sh's run index, as written.
- `typed.log`: the helper's events (`tools/imx95_uboot_console.py`), as
  written.

`tools/cts/imx95-redact-check.py --check` on this directory: clean. The raw
record stays in the gitignored
`records/verdin-imx95/20261206-1333-gltest-2cb3612b/`.
