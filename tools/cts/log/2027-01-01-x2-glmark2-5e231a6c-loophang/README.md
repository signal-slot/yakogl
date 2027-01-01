<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: glmark2-es2, the short [loop] list at 5e231a6c, the commit that brought the quarter value in VS_HALTI5_UNK008A0: no hang in 5 boots

Plan #598 item x2-unk008a0-ab, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated ten times, the list of
`2027-01-01-x2-glmark2-28c17af1-loophang`.

**Result: 0 hangs in 5 boots**, in 60100 frames of the two `[loop]` scenes and 30045
of `[function]`. Five boots were the most this session was to make.

From this commit on, field C of the vertex-output word `VS_HALTI5_UNK008A0` is a
quarter of Mesa's value from two outputs on
(`docs/notes/gc-vs-output-unk008a0.md`). Its parent `61420719b`, with Mesa's value,
**hung in its first boot** (`2027-01-01-x2-glmark2-61420719-loophang`), so the
quarter value is not needed for the hang. That answer rests on the parent's
hang alone and does not need one here.

## What the clean boots say, and what they do not

- 28c17af1 also has the quarter value and hung in 3 of 3 boots: 3 hangs in 35649
  `[loop]` frames. At that rate, five clean boots would come with a probability of
  0.6 %. But the rate is itself known from three hangs only: allowing for that,
  the probability is about 5 %.
- So the hang may be rarer here than at 28c17af1, or this may be chance. The two
  commits differ in much more than this word.
- They do not show that the quarter value keeps the hang away: 28c17af1 has it too.
  Against the parent's one hang in 11889 frames the difference is well within
  chance (that one hang had a 17 % chance to fall in the parent's boot if both
  images hang equally often).

## The boots

The lines are the image's own and the runner's verdict.

Boot 1 (`q1`, `console.txt`): no hang in 12020 `[loop]` frames:

```
glmark2: score 59: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 q1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,6178003f back_after=349s unsupported=0 (kexec-dev: a development run, never a row)
```

Boot 2 (`q2`, `console-2.txt`): no hang in 12020 `[loop]` frames:

```
glmark2: score 59: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 q2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,6178003f back_after=353s unsupported=0 (kexec-dev: a development run, never a row)
```

Boot 3 (`q3`, `console-3.txt`): no hang in 12020 `[loop]` frames:

```
glmark2: score 59: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 q3 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,6178003f back_after=349s unsupported=0 (kexec-dev: a development run, never a row)
```

Boot 4 (`q4`, `console-4.txt`): no hang in 12020 `[loop]` frames:

```
glmark2: score 59: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 q4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,6178003f back_after=354s unsupported=0 (kexec-dev: a development run, never a row)
```

Boot 5 (`q5`, `console-5.txt`): no hang in 12020 `[loop]` frames:

```
glmark2: score 59: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 q5 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,6178003f back_after=354s unsupported=0 (kexec-dev: a development run, never a row)
```

## What ran

- Commit `5e231a6c4` (`5e231a6c4b88914f5b5ba54edf65927b5056dfa8`), on origin/main. `git diff 61420719b
  5e231a6c4` changes, outside comments, documents and tests, only the function
  that gives the word (`src/vivante/shader.rs`). The disassembly of the two
  images agrees: this one chooses between 0x110 and 0x44 by the output count, the
  other divides 0x110 for every count.
- Image: the glmark2 image of `tools/cts/board-stage.sh x2 common` at this commit,
  with the size and the scene list added (`west build -p always -b armadillo_x2/mimx8ml8/a53
  driver/samples/zephyr/glmark2`, `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`), Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1. Kconfig: `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
  `CONFIG_GLMARK2_SIZE="800x600"` and `CONFIG_GLMARK2_ARGS` holding this, ten times:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- `zephyr.bin` 13438072 bytes, sha256
  `60276f38222b1eb2aef38aebabac2d742ae0a6764ec118e531445994634bcae6`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=...
  tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (the runner of a7be37c62; kexec-dev,
  development runs). No container was running.

## Files

- `slice.txt`, `cases.tsv`: the slice, as `tools/cts/slices.py cases` writes it: a
  repeated scene once, with its first pass in boot 1. Nothing was set by hand;
  no boot had a hang. The score is boot 1's, of this list only.
- `console.txt`, `console-2.txt` to `console-5.txt`: the consoles of the five boots,
  from the image's first line to U-Boot's `reset cause:`, without the runner's
  time column.
