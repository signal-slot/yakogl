<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2-es2, 800x600, 33 scenes, at b4639cc2: the GPU hung once in each of two boots, in `[loop] fragment-loop=false`

Plan #598 item glmark2-onecommit-session, issue #7 (ROADMAP stage 5). Measured
on the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev
0x6203) on 2026-12-31, 22:04 to 22:18 UTC (host clock). The pictures of the
same commit are in `2026-12-31-imx8mn-glmark2-b4639cc2-pictures`.

**Result: not a clean run.** All 33 scenes ran, none failed or was unsupported
by the image's count, and there was no GL error. But the GPU stopped once,
in `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5`; the driver
reset it and went on, and the image ends with `FAIL`. The same image was
started a second time to see whether that repeats: it hung in the same scene
again. A third boot of all 33 scenes at this commit, by the frame-dump image of
the pictures slice, did not hang there (GPU resets 0), so the hang is frequent
but not certain. The run of `2026-12-30-imx8mn-glmark2-59b844ac` had no reset.

Boot 1 (`console.txt`, the run `cases.tsv` is read from):

```
glmark2: score 138: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
```

Boot 2 (`console-2.txt`):

```
glmark2: score 138: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
```

`slices.py cases` reads only the scenes' FPS lines and would call the hung
scene a `Pass`. Its line in `cases.tsv` was set to `Fail` by hand, with the
reason; its frame time holds the 2 s wait and is no measurement. Every other
line is as the tool wrote it.

## The hang

| | boot 1 | boot 2 |
|---|---|---|
| the fence | `fence 45204 did not complete in 2000 ms (completed 45203)` | `fence 44820 did not complete in 2000 ms (completed 44819)` |
| busy units | `FE PE SH` (IDLE_STATE `0x7ffffff2`) | `FE PE SH PA SE RA` (`0x7fffff82`) |
| MMU fault, irq errors | none, 0 | none, 0 |
| events in flight | 2 | 2 |
| frames of the scene | 1097 | 1160 |

In both the front end had fetched all of the ring (`NOTHING PENDING`), the GIC
line was enabled with nothing pending, and `INTR_ACKNOWLEDGE` was 0. After the
reset (`recover: GPU reset and re-initialised (reset 1)`) the scene and the two
after it ran on; the result of the frame the image reads back was withheld
(`GPU work lost`), so the scene's picture line (probe c `00000000`) is not a
picture of a finished frame. The whole stall dumps are in the consoles.

The scene ran without a hang in the one recorded run at 59b844ac, and in one of
three boots at b4639cc2. So a change between the two commits may have brought
it, or it was there before and did not strike in that one run; not looked into
here. The other two
`[loop]` scenes, with the same shader steps, do not hang.

## What ran, against what

- Commit `b4639cc2` (`b4639cc2ee3bf1499d0143c9ee1982407542759b`), origin/main's
  tip when the work started. `6ebef51dc` (the `[shadow]` fix) is its ancestor.
- Image: `tools/cts/board-stage.sh imx8mn glmark2`
  (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/glmark2`,
  with `GLMARK2_SRC` at upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`,
  2023.01), Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. Kconfig in the image:
  `CONFIG_GLMARK2_SIZE="800x600"`, `CONFIG_GLMARK2_ARGS=""` (the default 33
  entries), `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`.
  Build stamp on the console: `sample: build tree=b4639cc2e table=6c5b8a70`.
- `zephyr.bin` 13563504 bytes, sha256
  `05bbd8710efc76b62fc28cc9c60bcd61d63350833008165094215aedf47d1fa6`,
  CRC-32 `42541ca9`. `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

**The image was read from the board's eMMC, and its start was typed at
U-Boot's prompt**; it did not start by itself. The jog boot chain was not
changed.

1. `IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle: NXP's
   login.
2. `tools/board.sh imx8mn stage <zephyr.bin>`: `/yakogl/zephyr.bin` (sent as
   8905058 gzip bytes, no segment sent again) and `/yakogl/left`; the sha256
   read back from the board is the image's. Never `arm`: no `/boot.scr`.
3. Per boot `IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin>
   records/imx8mn glmark2` and a power cycle. At the prompt the runner typed
   `fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin`, `crc32 0x60000000 0xcef670`
   (`42541ca9`), `dcache off`, `icache off`, `go 0x60000000`.

The runner talked to the adapter through a small relay on the session machine
that also sent its keys (space, Ctrl-C) from before the power came on until
`jog: full U-Boot`, because output reaches this machine too late for the keys
to follow U-Boot SPL in time. The console stayed at 115200.

## The runner's verdict lines

```
board.sh imx8mn glmark2 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=385s
board.sh imx8mn glmark2-b rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=384s
```

The `failed` is the image's own: the APP record after `glmark2: FAIL the GPU
was reset 1 time(s)`. The GLMARK2 record before it says status 1 (pass).

## Files

- `slice.txt`, `cases.tsv`: the slice, from boot 1.
- `console.txt`, `console-2.txt`: the consoles of boots 1 and 2, from U-Boot
  SPL of the power cycle to the jog image after the image's own reset, the
  runner's `console.txt` without its time column and escape bytes.
