# Raspberry Pi 4 glmark2-es2 (GM row) at 07d901c6

Issue #1196 (plan #440, item pi4-common-r3): the Pi 4 part of the stage-2
common set at the commit of the AM62P's and the i.MX8MP's slices
`2026-12-09-{am62p,imx8mp}-glmark2-07d901c6`. Run day 2026-12-13 (UTC).

## What ran

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), built in a worktree of that commit only:
  `tools/cts/board-stage.sh pi4 common` (the env of
  `tools/cts/deps-env.sh rpi_4b`, `RUSTUP_TOOLCHAIN`,
  `BOARD_HDMI_TIMINGS`; the console is the serial bridge, `BOARD_UART` from
  the lease). It runs `tools/cts/cts-common.sh pi4 build` and `run`, that
  is `tools/board.sh pi4 tree tools/cts/common-tree.txt`, row GM.
- Image: the glmark2 sample, default 33-entry list, `CONFIG_GLMARK2_SIZE="800x600"`,
  no frame dump; sha256 `77f4d29fe5ab7e3361684c0307013e9129c02c9e73c55eafae3cfb9d2a9b0bb0`,
  `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=07d901c61`, zephyr `af17c0c8aa2a`.
- Boot: tryboot (nothing staged on the eMMC; `tryboot.txt` put back, read back).
- Session: tryboot at 09:52:12 UTC, the record at 09:58:12 UTC (369 s after
  boot), back in Linux after 494 s. No board reboot other than the run's own.

## The runner's verdict line

```
board.sh pi4 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00c3,6184003f,00258320 back_after=494s unsupported=0
```

The console's end lines:

```
glmark2: score 195: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
```

`tools/cts/common-tally.py` (run by the stage) against the pi4 column of
`tools/cts/glmark2-pictures.txt`, from the console's probe lines (not a
frame dump; the by-eye verdicts are the dump items' work):

```
glmark2 pictures against column pi4: 33 scenes, match 29, mismatch 4
scene [build] use-vbo=false: picture match (crc16 b99a, reference a05c)
scene [build] use-vbo=true: picture match (crc16 b8a0, reference fc2a)
scene [texture] texture-filter=nearest: picture match (crc16 58f1, reference 739c)
scene [texture] texture-filter=linear: picture match (crc16 ce8b, reference 36f6)
scene [texture] texture-filter=mipmap: picture match (crc16 b70e, reference 53aa)
scene [shading] shading=gouraud: picture match (crc16 1e13, reference f6b9)
scene [shading] shading=blinn-phong-inf: picture match (crc16 84d2, reference e867)
scene [shading] shading=phong: picture match (crc16 4118, reference cb6f)
scene [shading] shading=cel: picture match (crc16 09bb, reference c669)
scene [bump] bump-render=high-poly: picture match (crc16 5547, reference c9a3)
scene [bump] bump-render=normals: picture match (crc16 6425, reference d066)
scene [bump] bump-render=height: picture match (crc16 54b4, reference 4d9d)
scene [pulsar] light=false:quads=5:texture=false: picture match (crc16 e43f, reference 3145)
scene [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: picture mismatch (probe tr ffffff vs c0c0c0 (off 63))
scene [desktop] effect=shadow:windows=4: picture match (crc16 c75c, reference fcba)
scene [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: picture mismatch (probe c c7e3f4 vs b4daf0 (off 19))
scene [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: picture match (crc16 288d, reference b9a9)
scene [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: picture match (crc16 ffea, reference 1dce)
scene [ideas] speed=duration: picture match (crc16 ae75, reference f945)
scene [jellyfish] <default>: picture mismatch (probe c 868049 vs 622e17 (off 82); mean 69 100 187 vs 70 104 197 (off 10))
scene [terrain] <default>: picture mismatch (probe tr 799125 vs 6d841f (off 13); probe bl 5a6717 vs 737d1b (off 25); probe br 789625 vs 637f12 (off 23))
scene [shadow] <default>: picture match (crc16 2cd4, reference cf8c)
scene [refract] <default>: picture match (crc16 f04c, reference a39c)
scene [conditionals] fragment-steps=0:vertex-steps=0: picture match (crc16 f455, reference 1657)
scene [conditionals] fragment-steps=5:vertex-steps=0: picture match (crc16 9f01, reference 0f1d)
scene [conditionals] fragment-steps=0:vertex-steps=5: picture match (crc16 12f5, reference a1d8)
scene [function] fragment-complexity=low:fragment-steps=5: picture match (crc16 887e, reference 408d)
scene [function] fragment-complexity=medium:fragment-steps=5: picture match (crc16 488b, reference 408d)
scene [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: picture match (crc16 a043, reference 3437)
scene [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: picture match (crc16 6ac4, reference 9fb8)
scene [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: picture match (crc16 b58e, reference 59b4)
run records/pi4/common-07d901c6/20261213-0951-GM-77f4d29f
```

## Files

- `GM.console.txt`: the redacted console, the Zephyr side from the boot
  banner to the record line (its title says what is left out).
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` of `GM.console.txt`
  (`value=ms`: ms per frame).
- The whole redacted record (all console lines, `INDEX.txt`, `meta.txt`) stays
  in the gitignored `records/pi4/20261213-0951-common-07d901c6/`.
