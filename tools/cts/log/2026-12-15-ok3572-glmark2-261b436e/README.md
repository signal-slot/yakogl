<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C glmark2-es2, default list (33 entries), on Zephyr from 261b436e

Board issue #27010, issue #7; plan #453 item bench-run (pre-study
`docs/notes/pre-study-ok3572-c.md` section 7, item 5). One run of
`driver/samples/zephyr/glmark2` on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, `gpu_id 0xacb41000`), started from the board's U-Boot through the
typed one-shot of `tools/board.sh ok3572-c run`
(`docs/notes/ok3572-c-uboot-route.md`). Run on 2026-12-15, 08:18:53 to
08:25:30 UTC (host clock).

## What ran, against what

- Commit: `261b436e` (`261b436e80dff8081013c984b444c4d4888a1e24`, the tip of
  `origin/main` when the image was built). The image prints `sample: build
  tree=261b436e8 table=6c5b8a70`.
- Image: `driver/samples/zephyr/glmark2` for `ok3572_c` with its
  `boards/ok3572_c.conf`, `-DYAKOGL_WERROR=ON` (the row of
  `driver/samples/check.rows`, `zephyr_werror_image ok3572_c glmark2
  ok3572_c-glmark2 -DGLMARK2_SRC=$GLMARK2_SRC`), no source or conf change.
  glmark2 upstream `22c527cb0556` (2023.01), `CONFIG_GLMARK2_ARGS` empty:
  the default list, 800x600. Link: `RAM: 261136 KB of 256 MB (99.62%)`.
  `zephyr.bin` 15,941,960 bytes, sha256
  `c3f2f66bdad09d4bd8c543f8a4c3f8b6f8a6067bc50fc1dae49d3b7a1d28832d`, md5
  `a5a258dfc2ff5eaaebeebfbf8ed114d6` (U-Boot's md5 of the loaded bytes was
  the same). Lifetime 1200 s (`fed until 1200 s of uptime`) plus WDT0's
  22.4 s.
- The board has no display in this image (`board_ok3572_c.c`: the window is
  in the Mali carve-out's window memory, `board_show` refuses): the frames
  are drawn and read back, nothing is on a screen.

## The command

```
BOARD_HOST=... BOARD_UART=file:<path> OK3572_IMAGE_CONSOLE=pstore \
    tools/board.sh ok3572-c run <zephyr.bin> records/ok3572-c glmark2-2
```

The farm's serial server held the console bridge, so the runner took the
console from a file and the image's console from pstore
(`docs/notes/ok3572-c-uboot-route.md`, "When the farm's serial server holds
the bridge" and "The image's console through pstore"). `BOARD_END_RE` was
not set: the end line is the board glue's `ok3572_c: ...: PSCI SYSTEM_RESET
at`. The steps, in order:

1. `board.sh`: Linux 6.12.58 up, `/userdata/yakogl = mmc 0:8 /yakogl
   (/dev/mmcblk0p8)`, no leftover `once-*.bin`; the image staged as
   `/userdata/yakogl/once-glmark2-2-c3f2f66bdad09d4b-1797322733.bin` and read
   back equal; `sync; reboot`.
2. The session agent, through the serial server: the wait for `U-Boot v5 (`
   and the space keys in one message (autoboot stopped at Forlinx's menu),
   `0`, then at `=> ` the three lines of `typed-lines.txt`, each written
   whole, its echo matched, then the line ending: `ext4load` (`15941960
   bytes read in 54 ms`), `md5sum` (the host's md5), `go 0x60000000`.
3. The image ran 325 s and ended with its PSCI reset after its 40 s hold;
   U-Boot booted Linux with nothing typed; `board.sh` saw ssh from a new
   boot, the same kernel, read `/sys/fs/pstore/console-ramoops-0` into
   `image-console.txt` and removed the staged file (read back).

Nothing was stored in U-Boot's environment and nothing but
`/userdata/yakogl` was written.

An earlier cycle of the same image (`glmark2-1`, 08:12) was not started:
the agent's wait for the banner began after U-Boot had passed it, U-Boot
booted Linux, the staged file was removed. Its verdict line:

```
board.sh ok3572-c glmark2-1 rc=4 verdict=not_started boot=uboot-mmc row boot_verdict=not_started result=none resets=absent record=absent back_after=25s uptime=18s
```

## Verdict

`tools/board.sh`'s verdict line, verbatim (exit code 0):

```
board.sh ok3572-c glmark2-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=372s uptime=19s
```

The image's last lines, verbatim from `image-console.txt`:

```
                                  glmark2 Score: 474 
glmark2: score 474: 28 scenes ran, 5 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 1
glmark2: GL errors raised 28, draws that sampled an incomplete texture 0
glmark2-list:  0 build:use-vbo=false     ran 209 fps      1 build:use-vbo=true      ran 682 fps
glmark2-list:  2 texture:texture-filte.. ran 829 fps      3 texture:texture-filte.. ran 815 fps
glmark2-list:  4 texture:texture-filte.. ran 846 fps      5 shading:shading=gouraud ran 508 fps
glmark2-list:  6 shading:shading=blinn.. ran 460 fps      7 shading:shading=phong   ran 347 fps
glmark2-list:  8 shading:shading=cel     failed fragment  9 bump:bump-render=high.. ran 215 fps
glmark2-list: 10 bump:bump-render=norm.. ran 794 fps     11 bump:bump-render=height failed fragment
glmark2-list: 12 effect2d:kernel=0,1,0.. ran 379 fps     13 effect2d:kernel=1,1,1.. ran 139 fps
glmark2-list: 14 pulsar                  ran 779 fps     15 desktop:effect=blur     ran 122 fps
glmark2-list: 16 desktop:effect=shadow   ran 234 fps     17 buffer:interleave=fal.. ran 74 fps
glmark2-list: 18 buffer:interleave=fal.. ran 105 fps     19 buffer:interleave=true  ran 87 fps
glmark2-list: 20 ideas                   failed fragment 21 jellyfish               ran 228 fps
glmark2-list: 22 terrain                 failed fragment 23 shadow                  ran 232 fps
glmark2-list: 24 refract                 failed fragment 25 conditionals:fragment.. ran 919 fps
glmark2-list: 26 conditionals:fragment.. ran 482 fps     27 conditionals:fragment.. ran 896 fps
glmark2-list: 28 function:fragment-com.. ran 706 fps     29 function:fragment-com.. ran 452 fps
glmark2-list: 30 loop:fragment-loop=fa.. ran 687 fps     31 loop:fragment-uniform.. ran 687 fps
glmark2-list: 32 loop:fragment-uniform.. ran 412 fps
glmark2-list: why 8 20: fragment shader: a fragment shader operand of a form or in a place no refe..
glmark2-list: why 11 24: fragment shader: a fragment shader texture look-up beside another in a fo..
glmark2-list: why 22: fragment shader: +, -, * and abs) is not lowered yet
yk-record: 594b1201 fc8801da 6270503f 0f258320
shaderc: keep high-water 55104 of 1048576 bytes (4800 held now)
yakogl: draws refused 0
glmark2: FAIL rc=-5
board: holding 40 s, then the reset
ok3572_c: board: run over: PSCI SYSTEM_RESET at 325109 ms (326 feeds)
```

`glmark2: FAIL rc=-5` is the sample's exit for a list with failed entries.
The five failed entries are 8 `shading=cel`, 11 `bump-render=height`, 20
ideas, 22 terrain and 24 refract, all `failed fragment`: a fragment shader
refused by the online compiler at set-up (`yakogl-refusal: compile
errno=-134 ... stage=fragment`, three causes named on the `why` lines).
The 28 GL errors raised are `0x501` in `glGetAttribLocation` /
`glGetUniformLocation` of entry 22 (terrain) on its refused program; the
console lists the first 8. No
`ZEPHYR FATAL ERROR`, no data abort, no WDT0 reset, `GPU resets 0`,
`draws refused 0`.

## Resets, span

The board rebooted twice, both asked for (Linux's `reboot`, the image's
PSCI reset at 325109 ms, 326 feeds); no watchdog reset, no GPU reset.
`back_after` 372 s is from the reboot to ssh from the new boot and holds
the agent's typing. The image's `yk-record` line is in `image-console.txt`;
the runner's `record=absent` is read from the console file, which holds
U-Boot's part only.

## Files

- `console.txt`: U-Boot's banner and the prompt to the image's first pstore
  line, as the agent appended them from the serial server into the runner's
  console file (the run directory's `console.txt`, host time UTC).
- `image-console.txt`: the image's console from `OK3572:B console up` to the
  reset, byte for byte as the board's Linux kept it in pstore.
- `INDEX.txt` (+ `.license`): the runner's record of the run, byte for byte.
- `cases.tsv`: `tools/cts/slices.py cases`, from `image-console.txt`
  (milliseconds a frame per scene, and the score).
