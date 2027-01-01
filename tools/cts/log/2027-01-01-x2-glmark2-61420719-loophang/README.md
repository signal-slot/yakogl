<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: glmark2-es2, the short [loop] list at 61420719, before the quarter value in VS_HALTI5_UNK008A0: the GPU hung in the first boot

Plan #598 item x2-unk008a0-ab, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated ten times, the list of
`2027-01-01-x2-glmark2-28c17af1-loophang`.

**Result: 1 hang in 1 boot**, in `[loop]` `fragment-uniform=false`, in 11889
frames of the two `[loop]` scenes. This commit is the parent of `5e231a6c4`, which
set field C of the vertex-output word `VS_HALTI5_UNK008A0` to a quarter of Mesa's
value from two outputs on (`docs/notes/gc-vs-output-unk008a0.md`). Here the word
is still Mesa's, `0x0001000e | ((0x110 / outputs) << 20)`. **So the quarter value is not needed
for the hang.** The series was to stop at the first hang, so this is the only
boot. One hang says nothing about whether the quarter value changes how often it
comes. The other arm, the same list at `5e231a6c4`, is
`2027-01-01-x2-glmark2-5e231a6c-loophang`.

## The boot

The lines are the image's own and the runner's verdict.

```
glmark2: score 58: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 m1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=unread record=594b020f,00010002,00000000 back_after=373s (kexec-dev: a development run, never a row)
```

`resets=unread`: the runner had no console in this boot, because the farm's
serial tool held the bridge. `console.txt` was recorded beside the runner: up to
the first scene's start by that tool, from the second entry's end on by
`tools/uart_rfc2217.py capture`. About 10 s between the two are missing and
marked in the file: the end of entry 0 (`[function]`) and the start of entry 1. The
image counts the GPU's resets itself over the whole boot (`GPU resets 1`), and
that one is in the console with its dump. All 20 `[loop]` passes have their frame line.

## The stall dump

Entries count from 0; FE and WAIT are ring words: where the front end stood
(DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | DMA_ADDRESS | FE / WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | AXI_STATUS |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 26 | fragment-uniform=false | 15977 | 0x8004ad10 | 6980 / 7004 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x000000f1 |

DMA_LOW / DMA_HIGH `0x08010e01` / `0x00000040`, DMA_DEBUG_STATE `0x00000005`, no MMU
fault, irq errors 0, 2 events in flight. All of this is as in the three hangs at
28c17af1, except AXI_STATUS, which there read `0x000000d1`, `0x000000dd` and
`0x000000d5`. So it is the same hang.

## What ran

- Commit `61420719b` (`61420719b060ff3da386d4eff8eb01990a9eedd1`), on origin/main. `git diff 61420719b
  5e231a6c4` changes, outside comments, documents and tests, only the function
  that gives the word (`src/vivante/shader.rs`). The disassembly of the two
  images agrees: this one divides 0x110 for every output count, the other chooses
  between 0x110 and 0x44.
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
  `bf2993e0b86ee9ca590e3345678718e0ffcf8d37eedff283340de2ed1426a555`.
- The boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=...
  tools/board.sh x2 run <zephyr.bin> records/x2 m1` (the runner of a7be37c62; kexec-dev,
  a development run). No container was running.

## Files

- `slice.txt`, `cases.tsv`: the slice. The tool lists a repeated scene once, by
  its first pass, and does not see a hang in a later one: the
  `fragment-uniform=false` line was set to `Fail` by hand. The values of the other two
  scenes were set by hand too, to their first recorded pass (entry 3 and entry 1),
  because the gap cut entry 1's name off its result. The score is of this list only.
- `console.txt`: the console, from the image's first line to U-Boot's `reset
  cause:`, with the gap above.
