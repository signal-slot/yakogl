<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-25-pi5-glmark2-fa70b037: glmark2's 33 scenes on the Raspberry Pi 5 through the V3D 7.1 table, off-screen

commit: fa70b037ba5ce39ef485f812a8278a42f5398cfd

Plan #593 item pi5-board-gm4 (docs/notes/rpi5-deqp-glmark2.md section 7,
item 13; issue #7). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on
2026-12-25 (UTC), with the board and its console leased together. The
results are read from the console; no HDMI capture was used.

## What ran, against what

- Commit: `fa70b037` (`fa70b037ba5ce39ef485f812a8278a42f5398cfd`), the tip of
  `origin/main` when the session started. It holds the 7.1 glmark2 fixes of
  plan #593 (texglue71's fixed-point-depth compare bit, the depth readback of
  depth-sample71, the table71tex tiled-copy budget) and the main-red fixes
  `7b268d8c8` and `f97effd7f`. Before the board run the formerly red rows
  were rerun on the host at this commit with the features of their headers
  and passed: `gc_scene_kicks_chain`, `gc_scene_kicks_tiled`,
  `gc_scene_kicks_tiled_rt`, `gc_tiled_chain_wire`, `gc_tiled_rt`,
  `gc_tiled_chain`, and `cargo clippy -p yakogl-mali-bifrost-isa
  --all-targets`. No gate.yml run on main had completed on this commit (the
  nightly of the day ran on its ancestor `8fd996948` and was still running).
  Built and run from it exactly, no commit on top.
- Image: `driver/samples/zephyr/glmark2` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`,
  `-DGLMARK2_SRC=<GLMARK2_SRC>`); `CONFIG_GLMARK2_ARGS="--off-screen"` from
  `boards/rpi_5.conf`, so it renders into an 800x600 stand-in buffer and shows
  nothing on HDMI. Image sha256
  `27cf488c30456a21f627c40caba1befe8e8348443ddeb48792d831acc56e20ae`,
  13641600 bytes; build line at boot `sample: build
  tree=v0.1.0-8957-gfa70b037b table=6c5b8a70`, `zephyr: af17c0c8aa2a`.
  `GL_RENDERER: Broadcom V3D 7.1 (YakoGL)`.
- Commands (knob names only):
  1. `PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common`;
  2. `BOARD_CONSOLE_LOG=<file> PI5_COMMON_GM=1 tools/cts/board-stage.sh pi5
     common` (`BOARD_HOST` from the lease): built GM and GT and ran both rows
     (`TREE_IMAGE_DIR=build/common/pi5-fa70b037 tools/board.sh pi5 tree
     tools/cts/common-tree.txt records/pi5/common-fa70b037`). This slice is
     the GM row's record
     (`records/pi5/common-fa70b037/20261225-2127-GM-27cf488c`).
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode. The file was filled by a raw-TCP relay that appended
  every byte of the leased console's forwarded stream to it, from before the
  reboot into the image to after the board's return to Linux.
- `throttled_before=0x0`, `throttled_after=0x0`; the staged image was removed
  and `tryboot.txt` put back (read back), as `meta.txt` says.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f025e,7184003f,01258320 back_after=547s unsupported=0
```

The image's own end lines: `glmark2: score 606: 33 scenes ran, 0 failed, 0
unsupported (33 list entries)`, `glmark2: 800x600 off-screen, shown no, GPU
resets 0, GL errors recorded 1`, `glmark2: GL errors raised 1, draws that
sampled an incomplete texture 0`, `yakogl: draws refused 0`, `glmark2: PASS`.

## Scenes and pictures

`cases.tsv` is `slices.py cases`'s reading of the console: a scene with a
frame time is `Pass`, which means the scene ran to its end. Whether it drew
is read from its `glmark2-picture:` line in `GM.console.txt`.

The three scenes the 2026-12-23 slice named as not drawing now draw, with no
`V3D 7.1` refusal, no `out of GPU memory` and no GL error 0x502 anywhere in
the console:

| scene | picture (`glmark2-picture`) |
|---|---|
| `[desktop] effect=shadow:windows=4` (entry 16) | probes c `ffffffff`, tl `919191ff`, tr `c0c0c0ff`, bl `ffffffff`, br `ffffffff`; `black no` |
| `[shadow] <default>` (entry 23) | probes c `9e9e9eff`, tl `000000ff`, tr `000000ff`, bl `4d4d4dff`, br `4d4d4dff`; `black no` (the shadowed floor corners are no longer black) |
| `[refract] <default>` (entry 24) | probes c `6054bcff`, corners `000000ff`; mean `24 20 31`; `black no` |

Named for completeness, not counted as non-pass:

- `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;`: all five probes `000000ff`, mean
  `0 0 1`, `black no`. A Laplacian edge filter, whose output is mostly black;
  no refusal.
- Before the first scene: `E: invalid file name!!` and `GL error 0x506 in
  glClear` (glmark2's list: `GL error 1 of 1: 0x506 in glClear, entry 255`,
  the canvas set-up before entry 0). It is the only GL error of the run.
- `shadow` and `refract` are slow: their `glmark2-steps:` lines put about
  0.1 s a frame in `textures`.
- `yakogl: program N has no uniform '...'`: uniforms the compiled programs
  do not use.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt`, from the
  sample's build line to the board's hold after `glmark2: PASS`, each line
  with the UTC time `board.sh` read it. The boot loader's lines and the
  Linux boot after the reset are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GM.console.txt`
  (the scenes and the score; value = ms a frame).
