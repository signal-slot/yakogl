# Verdin iMX95 glmark2-es2, default list (33 entries), on Zephyr from 25eb7f04 with the shader NIR switch

Issue #25324 (the shader NIR line on main), #25305 (the product switch).
One run of `driver/samples/zephyr/glmark2` on the Toradex Verdin iMX95
(Mali-G310) on its Mallow carrier, the panel on X12, started by the
module's own U-Boot through the one-shot hook. Run day 2026-12-06; times
below are host time (JST) of the console capture.

## What ran, against what

- Commit: `25eb7f04` (`25eb7f044c712bfd38b5476c90639930e7b54b17`, branch
  `issue/25324`: main with the shader NIR line on top). The console
  prints `sample: build tree=v0.1.0-6172-g25eb7f044c table=6c5b8a70`.
- Image: `driver/samples/zephyr/glmark2` for `verdin_imx95/mimx9596/a55`
  with its `boards/verdin_imx95_mimx9596_a55.conf`, `-DYAKOGL_WERROR=ON`
  and `-DCONFIG_YAKOGL_MALI_SHADER_NIR=y` (its `zephyr/.config` has the
  switch); no source or conf change. `CONFIG_GLMARK2_ARGS` empty:
  glmark2's default list. Link: `RAM: 267280 KB of 512 MB (50.98%)`; the
  AArch64 header's `image_size` is 273,694,720 bytes, so the image uses
  0xd0000000 to 0xe0504000, inside the 512 MiB window
  (`docs/notes/imx95-direct-boot.md`). Lifetime 1200 s plus WDOG3's 60 s.
- `zephyr.bin`, 17,783,920 bytes, sha256
  `07589448334c0de48f298dec6cf32a076bf70114a83b653116e5580d0e1469d1`. The
  same sha256 was read on the board from the staged file after
  `echo 3 > /proc/sys/vm/drop_caches`.

## The route

The runner of the dEQP-GLES2 tree slices of the same day, with this one
image as its only row. Host side: ssh to `BOARD_HOST`, the console through
the farm's console bridge (`BOARD_UART`); names only.

1. ssh: the image copied to `/var/yakogl/<file>` (ext4, mmc 0:2); sha256
   checked after dropping the page cache.
2. `fw_setenv yako_file /var/yakogl/<file>; fw_setenv yako_once 1`, a
   marker line written to the console UART, `systemctl reboot`.
3. U-Boot's `bootcmd` (`run yako_hook; bootflow scan -b`) ran the hook:
   `yakogl-netboot: once=1`, `yakogl-netboot: cleared`,
   `yakogl-netboot: go 0xd0000000`. Nothing was typed on the console.
4. The image ran, ended with PSCI `SYSTEM_RESET`, and the board booted
   its Linux by itself; ssh answered from a new `boot_id`.
5. Afterwards: `yako_once` empty, `yako_file` back to the value found
   before the session, the staged file removed. `bootcmd` and the boot
   partitions were not written.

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
verdin_imx95: board: run over: PSCI SYSTEM_RESET at 319831 ms
```

`glmark2: FAIL rc=-5` is the sample's exit for a list with failed entries.
The six failed entries are 7 phong, 8 cel, 11 bump height, 20 ideas,
22 terrain and 24 refract: each has a fragment shader that the online
compiler refuses. Entry 22 (terrain) ends `failed, why 3`: two of its
programs are refused at `glLinkProgram`, because a stage the old path
refuses waits for its program and the shader NIR path does not take that
program. No `ZEPHYR FATAL ERROR`, no data abort, no WDOG3 reset.

## Resets and span

- Resets: one, the image's own end (`PSCI SYSTEM_RESET at 319831 ms`);
  the next U-Boot prints `LM Boot reason: sw, origin: 0, errid: 0`.
  No WDOG3 reset, `GPU resets 0`.
- Span: `go` at 22:04:41.496, `glmark2 Score: 46` at 22:09:20.543,
  `run over` at 22:10:01.610, the next U-Boot at 22:10:05.839.

## Files

- `console.txt`: the console from the first `U-Boot SPL` banner after
  Linux's `reboot` through the next U-Boot up to its bootflow scan, one
  line per console line with the host time in front. Control bytes are
  written as `\xNN`. It ends before the bootflow line that names the
  eMMC's device node; the load of Linux and its boot are left out.

Redaction: `tools/cts/imx95-redact-check.py --check` on this directory is
clean. The raw record (the whole session console with Linux's shutdown and
boot) stays outside the tree.
