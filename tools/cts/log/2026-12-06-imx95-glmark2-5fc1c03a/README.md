# Verdin iMX95 glmark2-es2, default list (33 entries), on Zephyr from 5fc1c03a

Issue #11424 (glmark2 on the Verdin iMX95), issue #7. One run of
`driver/samples/zephyr/glmark2` on the Toradex Verdin iMX95 (Mali-G310) on its
Mallow carrier, the panel on X12, started by the module's own U-Boot through
the one-shot hook. Run day 2026-12-06; times below are host time (JST) of the
console capture.

## What ran, against what

- Commit: `5fc1c03a` (`5fc1c03a02f9e98ea75ce6559c609218bd4556af`, on
  `origin/main`). The console prints `sample: build
  tree=v0.1.0-5755-g5fc1c03a02 table=6c5b8a70`.
- Image: `driver/samples/zephyr/glmark2` for `verdin_imx95/mimx9596/a55` with
  its `boards/verdin_imx95_mimx9596_a55.conf`, `-DYAKOGL_WERROR=ON` (as the
  gate's Zephyr row builds it), no source or conf change.
  `CONFIG_GLMARK2_ARGS` empty: glmark2's default list. Link: `RAM: 265232 KB
  of 512 MB (50.59%)`; the AArch64 header's `image_size` is 271,597,568
  bytes, so the image uses 0xd0000000 to 0xe0304000. Lifetime 1200 s
  (`fed until 1200 s of uptime`) plus WDOG3's 60 s.
- `zephyr.bin`, 15,649,904 bytes, sha256
  `9f886854f3a1291ccd8a09cc14c9e245973bb753406c5c21c0aba5b70a545b85`. The
  same sha256 was read on the board from the staged file after
  `echo 3 > /proc/sys/vm/drop_caches`.

## The commands

`tools/board.sh` did not drive this run; each step was done by hand, in this
order. Host side: ssh to `BOARD_HOST`, the console through the farm's console
bridge (`BOARD_UART`); names only.

1. Linux on the module, over ssh: the image copied to
   `/var/yakogl/<file>` on the eMMC's root file system (ext4, mmc 0:2);
   sha256 checked after dropping the page cache.
2. `fw_setenv yako_file /var/yakogl/<file>; fw_setenv yako_once 1`, then
   `reboot`.
3. Console: autoboot stopped once with a space; at the prompt `bdinfo`
   (`bdinfo.txt`), then `boot`. The board's `bootcmd` (`run yako_hook;
   bootflow scan -b`) ran the hook: `yakogl-netboot: once=1`,
   `Saving Environment to MMC... Writing to MMC(0)... OK`,
   `yakogl-netboot: cleared`, `15649904 bytes read in 51 ms (292.6 MiB/s)`,
   `yakogl-netboot: go 0xd0000000`.
4. The image ran, ended with PSCI `SYSTEM_RESET`, and the board booted its
   Linux by itself (nothing typed).
5. Afterwards, over ssh: `yako_once` empty, `yako_file` set back to the
   value found before the session, the staged file removed. `bootcmd` and
   the boot partitions were not written (only the U-Boot environment, by
   `fw_setenv` and the hook's `saveenv`).

## Verdict

The run's summary lines, verbatim from `console.txt`:

```
                                  glmark2 Score: 46
glmark2: score 46: 27 scenes ran, 6 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 1
glmark2: GL errors raised 28, draws that sampled an incomplete texture 0
yakogl: draws refused 0
glmark2: FAIL rc=-5
verdin_imx95: display down: 0 after 0 flip(s)
verdin_imx95: board: run over: PSCI SYSTEM_RESET at 319230 ms
```

`glmark2: FAIL rc=-5` is the sample's exit for a list with failed entries.
The six failed entries (`glmark2-list:` lines) are 7 phong, 8 cel,
11 bump height, 20 ideas, 22 terrain and 24 refract, all `failed fragment`:
a fragment shader refused by the online compiler at set-up. Entry 22
(terrain) logs three refused fragment shaders, 16 `GL error 0x501` lines in
`glGetAttribLocation` / `glGetUniformLocation`, `[terrain] <default>: Set up
failed` and `glmark2: entry 22 [terrain] <default>: failed, why 2`. No
`ZEPHYR FATAL ERROR`, no data abort, no WDOG3 reset.

## Resets and span

- Resets: one, the image's own end (`PSCI SYSTEM_RESET at 319230 ms`); the
  next U-Boot prints `LM Boot reason: sw, origin: 0, errid: 0`. No WDOG3
  reset, `GPU resets 0`.
- Span: `go` at 10:47:00.963, `glmark2 Score: 46` at 10:51:40.009,
  `run over` at 10:52:20.201 (the board holds 40 s before the reset), the
  next U-Boot at 10:52:23.908, Linux's kernel started at 10:52:26.817 (raw
  record).

## Files

- `console.txt`: the console from the first `U-Boot SPL` banner after
  Linux's `reboot` (10:45:14) through the next U-Boot up to its bootflow
  scan (10:52:26), one line per console line with the host time in front.
  Lines `[sent]` are what the host typed. Control bytes are written as
  `\xNN`. Made from the raw capture by cutting it there. It ends before the
  bootflow line that names the eMMC's device node (`mmc@...`, which the
  release redaction scan reads as an e-mail address); the load of Linux and
  its boot are left out (host name, network, the console UART's name).
- `bdinfo.txt`: U-Boot's `bdinfo` at the prompt before the load (also in
  `console.txt`). It is the fact the 512 MiB window rests on: DRAM bank 0
  0x90000000 + 0x70000000, `relocaddr = 0x00000000ffef5000`, `sp start =
  0x00000000fdee6720`, `TLB addr = 0x00000000fffe0000`, and U-Boot's
  reserved ranges `[0xa0000000-0xa00fffff]`, `[0xfcedc000-0x27fffffff]`,
  `[0xfdee20c0-0xffffffff]`. The lowest one above the window starts at
  0xfcedc000, above the window's end 0xf0000000 and the image's end
  0xe0304000 (`docs/notes/imx95-direct-boot.md`).

Redaction: `tools/cts/imx95-redact-check.py --check` on this directory is
clean. The raw record (the whole console with Linux's shutdown and boot,
camera pictures of the panel) stays in the gitignored
`records/verdin-imx95/20261206-1047-glmark2-5fc1c03a/`.
