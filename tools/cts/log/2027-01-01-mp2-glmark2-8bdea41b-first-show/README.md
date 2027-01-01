<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the first shows of a boot, after the check went quiet

Plan #629 item show-quiet-run, issue #1281. It follows
`2027-01-01-mp2-glmark2-a799bb7f` ("the earlier slice"), whose image printed
the frame buffer check over the serial console inside the second and third
shows of a boot. 4749427a8 removed that print.

## What ran

- Commit: origin/main `8bdea41b` (`8bdea41bfb32fd9cafb861a6747b900f43085249`),
  which contains 4749427a8, clean tree; Zephyr `af17c0c8`, SDK 1.0.1,
  hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `'-DCONFIG_GLMARK2_ARGS="-b
  build:use-vbo=false:duration=12 -b
  texture:texture-filter=nearest:duration=12"'` and
  `CONFIG_GLMARK2_SIZE` "800x600" or "1920x1080" (the connected mode). No
  frame dump, no test knob. `zephyr.bin` sha256:
  800x600 `1c4b168496309e26dbc1f3076d35ab2a50502395eddb7d71a95c4897b424c761`,
  1920x1080 `0cf512420c68c74ad4c342a752238bdb517ae94927a2f884ade514c99b7895ae`.
- Runs: `tools/mp2s_session.sh --count 2` once per image, then `--count 1` once
  more with the 1920x1080 image (`transcript.txt`). Each: `verdict: ok`,
  `VERDICT: PASS ... image boot(s) then Linux`, `mp2s-session: PASS`. Nothing
  was typed on the console. The console was read through the lease's serial
  server and appended to the runner's file after each session's boots.
- Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
  After each session the board was back in OpenSTLinux, the runner's default
  and `/boot/yakogl` removed.

## Show time, worst of a group, in microseconds

| console | first show | shows 2 to 601 | shows 602 to 1201 |
| --- | --- | --- | --- |
| 800x600 boot 1 | 8637 | 15714 | 16605 |
| 800x600 boot 2 | 8585 | 15724 | 16604 |
| 1920x1080 boot 1 | 8586 | 15754 | 16603 |
| 1920x1080 boot 2 | 8581 | 15752 | 16605 |
| 1920x1080 extra | 8628 | 15754 | 16607 |
| earlier slice, boot 1 (800x600) | 8584 | 93062 | 16612 |
| earlier slice, boot 2 (800x600) | 8584 | 93095 | 16605 |

- No group has a show longer than one display period. The first group's worst
  is below a later group's: its shows are all in the build scene (719 frames),
  whose frame leaves less of the period to wait in the show.
- Between the `over 1 shows` line and the first full group each console has one
  line of the board, `board: the LTDC scans 0xb0060000`: no `display_power: rif`
  and no `display_power: fb` line.
- The report at boot is there (`display_power: rif ...`), as are the check of
  the board's own window (`display_power: fb 0xb0060000 + ...: region 9 verdict
  0 rc 0`) and `board: window ...`.
- Every `board: show time` line says 0 copied, and every show was in place. No
  `REFUSED` line.
- The earlier slice ran the 33 default scenes of 10 s; only its show-time lines
  are compared here.

## By eye (NanoKVM, 1920x1080 frames, not kept)

- 800x600: ok. Boot 1: the horse (build) and the textured crate, whole, in the
  top left 800x600, the rest of the screen dark. Boot 2: the horse; no frame of
  the crate.
- 1920x1080: ok. Boots 1 and 2: the textured crate over the full screen. Extra
  boot: the horse over the full screen.

## Consoles

`800x600-boot{1,2}.console.txt`, `1920x1080-boot{1,2}.console.txt`,
`1920x1080-extra.console.txt`.
