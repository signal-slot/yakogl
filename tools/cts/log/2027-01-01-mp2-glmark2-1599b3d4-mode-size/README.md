<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 with a window of the mode's size, after the repeat rule

Plan #629 item repeat-show-run. A partial, mode-sized run. Measured on the
STM32MP257F-DK, HDMI at 1920x1080, window 1920x1080.

## What ran

- Commit: origin/main `1599b3d4` (`1599b3d41fa642205489e47fb42c75ba1ea2c314`), clean tree; it holds `f41f811e5`,
  the repeat rule of `board_show()`. Zephyr `af17c0c8`, SDK 1.0.1,
  hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="1920x1080"'` and
  `'-DCONFIG_GLMARK2_ARGS="-b :duration=30 -b build:use-vbo=true -b texture:texture-filter=nearest -b shading:shading=gouraud"'`.
  `zephyr.bin` sha256
  `36bd8c7ae82c630aac0a9a4d8a27a561e8d2d23d96a657998732d08c9af0fe6f`.
- Run: one session, two boots: `BOARD_CONSOLE_LOG=<file>
  tools/mp2s_session.sh --count 2 --image-line 'mp2: board: run over: PSCI
  SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin` (`BOARD_HOST` from
  the lease, `MP2_SUDO` empty). The console file was filled once, after both
  boots, from the lease's serial server, so its lines carry no scene times.

## Verdict lines

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
After the session the board was in OpenSTLinux, `/boot/yakogl` did not exist
and `/boot` compared the same as before (`mp2s-boot: same: 25 files`).

## Shows

Both boots printed `board: window 1920x1080 on the 1920x1080 mode: two
buffers` and `board: the window is scanned in place (no copy)`. Neither
printed a `board_show copies` line or a refusal from the board layer (the
only "refused" texts are `display_power: rif refused 0x0` and
`yakogl: draws refused 0`). The `board: show time` lines, boot 1:

```
board: show time: mean 8632 us, worst 8632 us over 1 shows (1 in place, 0 copied)
board: show time: mean 16843 us, worst 94129 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16600 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16569 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16584 us, worst 16619 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16584 us, worst 16606 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16547 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16599 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16599 us, worst 16652 us over 600 shows (600 in place, 0 copied)
```

boot 2:

```
board: show time: mean 8677 us, worst 8677 us over 1 shows (1 in place, 0 copied)
board: show time: mean 16843 us, worst 94164 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16599 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16569 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16584 us, worst 16604 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16584 us, worst 16604 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16547 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16599 us, worst 16652 us over 600 shows (600 in place, 0 copied)
board: show time: mean 16599 us, worst 16652 us over 600 shows (600 in place, 0 copied)
```

Each boot: 4801 shows counted, all in place, 0 copied. Shows after the last
full 600 are in no line.

## Pictures

NanoKVM screenshots of the HDMI output. A screenshot returns the frame
captured just after the request before it. Times are UTC of the return.

| scene | boot 1 | boot 2 | verdict |
| --- | --- | --- | --- |
| build | 17:00:11 to 17:00:41 | 17:01:51 to 17:02:20 | right: horse whole, smooth shading, no stray or missing triangles |
| texture | 17:00:51 to 17:01:17 | 17:02:21 to 17:02:49 | right: crate whole and textured; a face seen nearly edge-on shows a fine dotted strip |
| shading | 17:01:21 to 17:01:33 | 17:03:02 | right: blue cat whole, smooth gouraud shading |

No frame showed a horizontal step (tear), a black or half-drawn picture. The
dotted strip is what nearest filtering would give; it was not compared with a
reference picture.

Limit: the screenshots were up to 16 s apart, so the first second of a scene
was not caught for certain in any scene. A still shows a tear only when the
capture falls on one.
