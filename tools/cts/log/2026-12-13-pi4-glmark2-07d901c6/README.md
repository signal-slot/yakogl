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

## By-eye frame-dump verdicts

The console probes above are not a picture check; the frame dumps are. Each
scene was dumped with `tools/cts/pi4-glmark2-dumps.sh` from images built at
`07d901c6` (with main's dump script and ring tooling) and compared by eye with
the pi4 column of `tools/cts/glmark2-pictures.txt`. The rule: same size, not
black, probes and mean within tolerance 8, and a correct picture by eye. A
crc16 difference on an animated scene is not a mismatch. Every dump decoded
600 of 600 rows good, its frame crc32 agreed, and glmark2 reported 0 GL errors
and 0 GPU resets.

Result: all 33 scenes **match**. No scene is a mismatch, a hang or a GL error.

- Scenes 1-6 and 24-28 were measured on the reTerminal (Compute Module 4, same
  BCM2711 / V3D 4.2), not on the Pi 4. The others were measured on the Pi 4
  (pi4-elegance, over ssh).
- The four scenes the console probes flagged above (16, 18, 22, 23) are judged
  correct by eye: their differences are animation phase, so none is a drawing
  fault.
- Scenes 13 and 14 count only from their rerun with the `;` escape fix; the
  earlier run without it built the wrong kernel.
- The records are gitignored and live only where they were made (the
  `records/` directory of the host that ran each dump).

| # | scene | verdict | board | record |
|---|-------|---------|-------|--------|
| 1 | [build] use-vbo=false | match | reTerminal (CM4) | records/reterminal/20261215-0836-gm01-build-7242bb3b |
| 2 | [build] use-vbo=true | match | reTerminal (CM4) | records/reterminal/20261215-0849-gm02-build-b4abd39a |
| 3 | [texture] texture-filter=nearest | match | reTerminal (CM4) | records/reterminal/20261215-0903-gm03-texture-ade02ea0 |
| 4 | [texture] texture-filter=linear | match | reTerminal (CM4) | records/reterminal/20261215-0916-gm04-texture-2db1e7dc |
| 5 | [texture] texture-filter=mipmap | match | reTerminal (CM4) | records/reterminal/20261215-0930-gm05-texture-2e8b6664 |
| 6 | [shading] shading=gouraud | match | reTerminal (CM4) | records/reterminal/20261215-0944-gm06-shading-34b5f937 |
| 7 | [shading] shading=blinn-phong-inf | match | Pi 4 | records/pi4/ssh-a2a/20261218-1051-gm07-shading-567132ee |
| 8 | [shading] shading=phong | match | Pi 4 | records/pi4/ssh-a2a/20261218-1058-gm08-shading-d3a0795f |
| 9 | [shading] shading=cel | match | Pi 4 | records/pi4/ssh-a2a/20261218-1109-gm09-shading-e259fb93 |
| 10 | [bump] bump-render=high-poly | match | Pi 4 | records/pi4/20261218-1722-gm10-bump-3db4b1fa |
| 11 | [bump] bump-render=normals | match | Pi 4 | records/pi4/20261218-1733-gm11-bump-e57e2194 |
| 12 | [bump] bump-render=height | match | Pi 4 | records/pi4/20261218-1743-gm12-bump-33b9a916 |
| 13 | [effect2d] kernel=0,1,0;1,-4,1;0,1,0; (rerun with the `;` fix) | match | Pi 4 | records/pi4/20261219-0649-gm13-effect2d-01dc06ba |
| 14 | [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; (rerun with the `;` fix) | match | Pi 4 | records/pi4/20261219-0700-gm14-effect2d-73c0fa16 |
| 15 | [pulsar] light=false:quads=5:texture=false | match | Pi 4 | records/pi4/20261217-2338-gm15-pulsar-690a7295 |
| 16 | [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 (probe flagged; correct by eye, probes equal) | match | Pi 4 | records/pi4/20261217-2347-gm16-desktop-fb2fbbe4 |
| 17 | [desktop] effect=shadow:windows=4 | match | Pi 4 | records/pi4/20261217-2357-gm17-desktop-88be4f4e |
| 18 | [buffer] interleave=false:update-method=map (probe flagged; centre b5daf0 vs b4daf0 now, animation) | match | Pi 4 | records/pi4/20261218-1800-gm18-buffer-fe006714 |
| 19 | [buffer] interleave=false:update-method=subdata | match | Pi 4 | records/pi4/20261218-1811-gm19-buffer-01aafcb6 |
| 20 | [buffer] interleave=true:update-method=map | match | Pi 4 | records/pi4/20261219-0855-gm20-buffer-734ca09f |
| 21 | [ideas] speed=duration | match | Pi 4 | records/pi4/20261218-2149-gm21-ideas-dc93b064 |
| 22 | [jellyfish] <default> (probe flagged; correct by eye, corner probes equal, centre/mean differ by animation phase) | match | Pi 4 | records/pi4/20261218-2159-gm22-jellyfish-8711a0a8 |
| 23 | [terrain] <default> (probe flagged; correct by eye, animated) | match | Pi 4 | records/pi4/20261218-2208-gm23-terrain-2e7154ae |
| 24 | [shadow] <default> | match | reTerminal (CM4) | records/reterminal/20261215-0617-gm24-shadow-a33265bf |
| 25 | [refract] <default> | match | reTerminal (CM4) | records/reterminal/20261215-0624-gm25-refract-cce36571 |
| 26 | [conditionals] fragment-steps=0:vertex-steps=0 | match | reTerminal (CM4) | records/reterminal/20261215-0629-gm26-conditionals-df891a76 |
| 27 | [conditionals] fragment-steps=5:vertex-steps=0 | match | reTerminal (CM4) | records/reterminal/20261215-0635-gm27-conditionals-ce81789f |
| 28 | [conditionals] fragment-steps=0:vertex-steps=5 | match | reTerminal (CM4) | records/reterminal/20261215-0640-gm28-conditionals-09047a47 |
| 29 | [function] fragment-complexity=low:fragment-steps=5 | match | Pi 4 | records/pi4/20261218-2233-gm29-function-593039dc |
| 30 | [function] fragment-complexity=medium:fragment-steps=5 | match | Pi 4 | records/pi4/20261218-2243-gm30-function-e5150c34 |
| 31 | [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | match | Pi 4 | records/pi4/20261218-2316-gm31-loop-52c05ef1 |
| 32 | [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | match | Pi 4 | records/pi4/20261219-0815-gm32-loop-92a73bde |
| 33 | [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | match | Pi 4 | records/pi4/20261219-0825-gm33-loop-3d9e471c |
