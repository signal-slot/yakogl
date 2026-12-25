<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-25-pi5-glmark2-7b67691c: glmark2's 33 scenes on the Raspberry Pi 5 through the V3D 7.1 table, off-screen

commit: 7b67691cc3e29071afa7b53358af0b33796914df

Plan #379 item gm-fixed-board (items 5 and 13 of
docs/notes/rpi5-deqp-glmark2.md section 7; issue #7). Run on the Raspberry
Pi 5 (BCM2712 D0, V3D 7.1.10) on 2026-12-25 (UTC), with the board and its
console leased. The results are read from the console. This run checks on
the board the two glmark2 causes that were fixed and checked on the host
harness: the desktop texture-copy memory cause (`d44284cc9`) and the
compare code 0x18 cause of refract and shadow (`d109f8cc2`).

## What ran, against what

- Commit: `7b67691c` (`7b67691cc3e29071afa7b53358af0b33796914df`), the tip
  of `origin/main` when the session started. Both `d44284cc9` and
  `d109f8cc2` are its ancestors (`git merge-base --is-ancestor`). Built and
  run from it exactly, with no commit on top.
- Image: `driver/samples/zephyr/glmark2` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`,
  `-DGLMARK2_SRC=<GLMARK2_SRC>`). `CONFIG_GLMARK2_ARGS="--off-screen"` comes
  from `boards/rpi_5.conf`, so the image renders into an 800x600 stand-in
  buffer and shows nothing on HDMI. Image sha256
  `234c3410c6f1e4b7a8d12dd63b84344fde3287d74ca34da540263647b162d636`,
  13637504 bytes. Build line at boot: `sample: build
  tree=v0.1.0-8901-g7b67691cc table=6c5b8a70`, `zephyr: af17c0c8aa2a`.
  `GL_RENDERER: Broadcom V3D 7.1 (YakoGL)`.
- Commands (knob names only):
  1. `PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common`;
  2. `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> PI5_COMMON_GM=1
     tools/cts/board-stage.sh pi5 common`. It built GM and GT and ran the
     rows (`tools/board.sh pi5 tree tools/cts/common-tree.txt
     records/pi5/common-7b67691c`). This slice is the GM row's record
     (`records/pi5/common-7b67691c/20261225-0830-GM-234c3410`). The GT row
     is not part of this slice.
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode. The session agent filled the file from the console
  MCP's `serial_read` replies through `tools/console_unescape.py --json`,
  every byte from the reboot into the image to `board: feeding stopped`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f025e,7184003f,01258320 back_after=545s unsupported=0
```

The image's own end lines:

```
glmark2: score 606: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600 off-screen, shown no, GPU resets 0, GL errors recorded 1
glmark2: GL errors raised 1, draws that sampled an incomplete texture 0
yakogl: draws refused 0
glmark2: PASS
```

## desktop, refract and shadow

`cases.tsv` is `slices.py cases`'s reading of the console. A scene with a
frame time is `Pass`, which means the scene ran to its end, not that it drew
right. In the 0e958d2a slice these three scenes ran but drew empty or partial
pictures. In this run the console has no refusal line and no out-of-memory
line at all, so no refusal could have been hidden by the once-per-epoch
refusal log: the first refusal of a run is always printed.

| scene | picture (`glmark2-picture`) | outcome |
|---|---|---|
| `[desktop] effect=shadow:windows=4` (entry 16) | centre `ffffffff`, corners `919191ff` `c0c0c0ff` `ffffffff` `ffffffff`, mean `197 202 182`, `black no` | **passes on the board.** No `out of GPU memory` and no `table71tex` refusal. Entry 15 (`desktop` blur) ends with 20663040 of 100134912 carve-out bytes in use (88513280 at 0e958d2a), and entry 16 starts with a longest free run of 70435840 bytes (3260416 at 0e958d2a). The memory cause fixed in `d44284cc9` is closed on the board. |
| `[shadow] <default>` (entry 23) | centre `9e9e9eff`, top corners black, bottom corners `4d4d4dff`, mean `34 34 34`, `black no` | **passes on the board.** No `compare code 0x18` refusal. The bottom corner probes, black at 0e958d2a, are now drawn. The compare-code cause fixed in `d109f8cc2` is closed for shadow. |
| `[refract] <default>` (entry 24) | centre `5e53bcff`, corners black, mean `24 20 31`, `black no` | **passes on the board.** At 0e958d2a every probe was black. Now the refracted object in the centre is drawn, and there is no refusal. The compare-code cause fixed in `d109f8cc2` is closed for refract. |

## Scenes that did not pass

None. All 33 scenes ran, and glmark2 counts 0 failed and 0 unsupported. The
console has no `draw refused` line, and its end line reads `yakogl: draws
refused 0`. Named for completeness, none of them a non-pass:

- `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` (entry 12): all five probes
  `000000ff`, mean `0 0 1`, `black no`. This is a Laplacian edge filter,
  whose output is mostly black. It has no refusal and is not judged without
  a reference picture (the same as at 0e958d2a).
- Before the first scene: `E: invalid file name!!` and `GL error 0x506 in
  glClear`. glmark2's list gives `GL error 1 of 1: 0x506 in glClear, entry
  255`, the canvas set-up before entry 0. This is the run's only GL error
  (0e958d2a recorded 4, among them desktop shadow's 0x502).
- `yakogl: program N has no uniform '...'` (`ModelViewMatrix`, `NormalMap`,
  `HeightMap`, `FragmentLoops`, the fog uniforms) are uniforms that the
  compiled programs do not use.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt`, from the
  sample's build line to the board's hold after `glmark2: PASS`. Each line
  carries the UTC time `board.sh` read it. The boot loader's lines and the
  Linux boot after the reset are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GM.console.txt`
  (33 scenes and the score; value = ms a frame).
