# Verdin iMX95 gl_test with the X12 panel on (display variant), at 1d245f10

gl_test built with `-DCONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y` (the X12 LVDS
panel on; the default gl_test image has it off) and run on the Toradex
Verdin iMX95 (Mali-G310) on its Mallow carrier with the Toradex 10.1" LVDS
panel on X12. Plan #422, item vi95-panel-slice; issue #7. Run on 2026-12-08,
07:37:08 to 07:39:44 JST (host clock), started by the eMMC one-shot hook
(below, "Why not tools/board.sh").

## What ran, against what

- Commit: `1d245f10` (`1d245f1022fa5f5d60b9fcd5c46777154ed68dec`, the tip of
  `origin/main` fetched on 2026-12-07 22:2x UTC). The image prints
  `sample: build tree=1d245f102 table=6c5b8a70` and
  `vi95_gl_test: build 1d245f102`.
- Image: `driver/samples/zephyr/gl_test` for `verdin_imx95/mimx9596/a55`,
  `-DYAKOGL_WERROR=ON -DCONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y`, built pristine
  the way the gate's `zephyr_werror_image` builds it (the board's CSF firmware
  file made into the header by `driver/tools/mkmalifw.sh`, sha256
  `a27847ea11f8efb3136340c3ba8aab413ae25145eeb4a7f64ff5edd829a2405b`), no
  source or conf change. `.config`: `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y`,
  `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS=y`,
  `CONFIG_YAKOGL_BOARD_HOLD_S=0`, `CONFIG_YAKOGL_VERDIN_IMX95_LIFETIME_S=300`.
  `zephyr.bin` 5,411,992 bytes, sha256
  `7992e8d0da9eefa6abffbc94ca931dae3b3e6c5b5317cd40befb0eec0536a66c`, md5
  `289b6b380ba682fd5bf2d293290e1a53`; footprint (`image_size`) 97,263,616
  bytes.

## The commands

The image staged on the eMMC root file system and read back after dropping
the page cache, then the stored one-shot hook armed and the reboot as its own
ssh command (`BOARD_HOST` is the board's ssh login from the lease; no address
is written here):

```
scp zephyr.bin $BOARD_HOST:/var/yakogl/once-gltest-7992e8d0da9eefa6.bin
ssh $BOARD_HOST -- 'sync; echo 3 > /proc/sys/vm/drop_caches; md5sum /var/yakogl/once-gltest-7992e8d0da9eefa6.bin'
ssh $BOARD_HOST -- 'fw_setenv yako_file /var/yakogl/once-gltest-7992e8d0da9eefa6.bin && fw_setenv yako_once 1'
ssh $BOARD_HOST -- reboot
```

U-Boot's `bootcmd` (`run yako_hook; bootflow scan -b`, already stored on the
board) runs the hook once: it clears `yako_once` with its own `saveenv`,
loads the file from `mmc 0:2` to 0xd0000000 and enters it
(`yakogl-netboot: once=1`, `cleared`, `5411992 bytes read`,
`go 0xd0000000` in `console.txt`).

### Why not tools/board.sh

The item asked for `tools/board.sh imx95` with `BOARD_BOOT=uboot-mmc`, as
the 2026-12-06 slice ran it. In this session the console bridge was held by
the lease's own serial server: the bridge takes one client and answered
`busy: another client is connected` to a second TCP client, and the helper
`tools/imx95_uboot_console.py` opens only `host:port` or a local device, so
board.sh could not have the console. Typing the stop key through the
leased serial server missed U-Boot's 1 s autoboot window three times (the
round trip is longer than the window). The console itself forwarded: a
marker line written from the board's Linux to its console UART was read back
before the runs. So the images were started by the hook route above, which
board.sh's header names as the i.MX8MP's and which the owner allowed for
this board on 2026-11-25, and the console was read through the serial
server.

## Verdict

From `console.txt`, verbatim:

```
gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 529
osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
gl_test: OK (rc=0)
verdin_imx95: display: X12 LVDS, the Toradex 10.1" LVDS panel
verdin_imx95: display up: 1280x800 XRGB8888 at 0xd5214000 stride 5120, pixel clock 71100000 Hz (DISP level 3), FrameGen0 in sync after 49800 us, LDB 0x00000014 0x00082221 0x00001075 0x00000000, backlight 119/255 (TPM5 at 24000000 Hz)
gl_test: panel: board_show = 0 (1280x800 colour bars)
gl_test: panel: holding 30 s
gl_test: panel: OK
yakogl: draws refused 0
gl_test: PASS
yk-record: 594b0201 00000001 00000000 00000000
verdin_imx95: display down: 0 after 0 flip(s)
verdin_imx95: board: run over: PSCI SYSTEM_RESET at 46123 ms
```

`cases.tsv` is made by `python3 -I tools/cts/slices.py cases` from
`console.txt`.

## The camera

`tailvision-imx95` (`capture_debug`, the whole 4608x2592 frame, turned by
180 degrees because the camera hangs upside down) at 07:38:02 JST, during
`gl_test: panel: holding 30 s`: the panel shows three vertical colour bars,
blue, green and red from left to right, with black between and around
them. That is gl_test's 1280x800 colour-bar frame. No tearing or shifted
rows could be seen in the still. The glass reflects the room, so the
colour accuracy cannot be judged from it. Before the run the panel showed
the board's Linux demo screen. The pictures stay in the raw record.

## The probe `imx95_lvds_ids`: verdicts, U2 and U19

The session also ran `tools/probes/verdin_imx95/imx95_lvds_ids` from an image
of `1d245f10` (its sha8 is `1d245f10`, the commit of this slice; the probe
image's own sha256 is not in the tree). Its console, and the `examples/triangle`
console, stay in the gitignored raw record named under "Files". **This slice's
`console.txt` holds no probe output**: it starts at the gl_test image's
`U-Boot SPL`, and a search of it for `imx95_lvds_ids` finds nothing. So no
verdict line of this run is quoted here, and none is invented.

- Probe verdict of this run: not in the tree. Open for want of a committed
  console line; the raw record has it.
- U2 (does the System Manager leave the display and LPI2C clocks to AP-NS):
  not answered by this slice. What the tree holds is the earlier probe run
  (main `472630df`), as `docs/notes/pre-study-imx95.md` B6 records it:
  "`imx95_lvds_ids`: PASS (DPU id 0x21260400; LDB PLL, DISP1PIX and TPM5
  permitted to AP-NS; DISPAPB not)". DISPAPB not being AP-NS's is what
  `driver/docs/imx95-display-allow.txt`'s and the display note's reading
  expects (DISPAPB/AXI/OCRAM are the System Manager's). That is a statement
  about the display clocks only; the LPI2C clocks are not in the probe's list.
  This slice's own evidence is indirect: `display up: ... FrameGen0 in sync`
  and `display down: 0` in the verdict above, which the display path reaches
  only if the clocks it asked AP-NS for were granted.
- U19 (does the GPIO expander answer): not answered. The probe does not touch
  the expander, and X12 LVDS does not use it (the expander holds the DSI
  bridge enable, X4 only). Nothing in `console.txt` shows an expander
  answer. Open for X4 DSI only.

## Resets and span

- Resets: one, the image's own end (PSCI `SYSTEM_RESET` at 46,123 ms). No
  WDOG3 reset, `osal(mali): restarts 0`. The board came back to its Linux by
  itself (`LM Boot reason: sw`); ssh answered at 07:39:44 (uptime 93 s).
- Span: the reboot at 07:37:08, the camera at 07:38:02, ssh back and the
  board state read at 07:39:44.

## Board state

The boot partitions were not written, and `bootcmd` was not changed (read
after: `bootcmd=run yako_hook; bootflow scan -b`). The hook's own `saveenv`
cleared `yako_once`. `yako_file` was set back to the value it had before the
session, and the staged `once-*.bin` files were removed. Read over ssh after
the run: `yako_once` empty, `yako_default` empty.

## Files

- `console.txt`: the console from the first `U-Boot SPL` after Linux's
  reboot through the next U-Boot up to its bootflow scan. It was read through
  the leased serial server, which puts no host time on a line, so the lines
  have no time in front (the 2026-12-06 slice's have one). Control bytes are
  written as `\xNN`, and the banner's serial number is replaced by
  `tools/cts/imx95-redact-check.py --fix`. It ends before the bootflow line
  that names the eMMC's device node. The Linux shutdown before and the boot
  of Linux after are left out (host name, network, the console UART's name).
- `cases.tsv`: one line per gl_test case (`tools/cts/slices.py cases`).

`tools/cts/imx95-redact-check.py --check` on this directory: clean. The raw
record stays in the gitignored `records/verdin-imx95/20261208-panel-1d245f10/`,
with the same session's `imx95_lvds_ids` and `examples/triangle` consoles and
the camera pictures.
