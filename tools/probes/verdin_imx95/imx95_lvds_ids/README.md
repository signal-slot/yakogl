<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# imx95_lvds_ids

**Question.** Is the X12 LVDS path there, and what do its parts hold before
the cold run writes them? What AP-NS may do with the LDB PLL (37, 38) and
TPM5's clock (154, the backlight's PWM) and what they run at when U-Boot
hands over; the LVDS CSR's four words, the display CSR's nine and the DPU
words the cold path's defaults and Linux disagree on, as reset leaves them
(display note, `driver/docs/imx95-display.md` sections 4(b') and 6; U22,
U23, U26, U27). Read only, with one SCMI write: DISPLAY on, and back off.

**What it does.**
1. SCMI, read only: DISPLAY's (13) state, the DISP level (12), and for
   LDBPLL_VCO (37), LDBPLL (38), DISP1PIX (80), TPM5 (154) and DISPAPB (75)
   CLOCK_ATTRIBUTES (on or off), CLOCK_RATE_GET and CLOCK_GET_PERMISSIONS
   (state, parent, rate).
2. DISPLAY on over SCMI (POWER_STATE_SET, read back); the LDB PLL is not
   touched.
3. One 32-bit read each: the LVDS CSR 0x4B0C0000-0x0C; the display CSR
   0x4B010000-0x20; the DPU's `COMCTRL_IPIDENTIFIER`, FetchLayer0
   `BURSTBUFFERMANAGEMENT` (+0x1D0010) and `LAYERPROPERTY0` (+0x1D0048),
   FetchYUV0 `BURSTBUFFERMANAGEMENT` (+0x20000C), FrameGen0 `SKICKCONFIG`,
   `SECSTATCONFIG`, `FGINCTRLPANIC`, `FGCCR` (+0x2B0030, 34, 84, 88), Dither0
   `POLARITYCTRL0` (+0x311008); the interleaver's channel 0 CTRL. No
   write-only or reserved word (the allow list's `#@noread`: those faulted
   on the board under Linux). TPM5 and GPIO5 are not read: their clocks may
   be off.
4. DISPLAY off again if it was off.

Every line it prints is also kept in the verdict record in DRAM, which the
board's Linux reads after the reset (below); the console's lines are the
same as without it.

**Expected lines** (illustrative; the LVDS CSR's reset values are not
known, the dump's running values are 0x14, 0x00082221, 0x1075, 0):

```
imx95_lvds_ids: before pd 13 state = 0x40000000 (rc 0)
imx95_lvds_ids: perf 12 level = 3 (rc 1, SUCCESS)
imx95_lvds_ids: clk 37 (LDBPLL_VCO) = off, 0 Hz, permissions 0xe0000000 (state parent rate) [rc 5 2 1, SUCCESS SUCCESS SUCCESS]
imx95_lvds_ids: clk 154 (TPM5) = off, 24000000 Hz, permissions 0x...
imx95_lvds_ids: pd 13 set 0x00000000, reads 0x00000000 (rc 0)
imx95_lvds_ids: ldb 0x4b0c0000 = 0x...
imx95_lvds_ids: dpu 0x4b400000 = 0x21260400
imx95_lvds_ids: lvds csr = 0x... 0x... 0x... 0x...
imx95_lvds_ids: pd 13 set 0x40000000, reads 0x40000000 (rc 0)
imx95_lvds_ids: PASS lvds csr 0x... 0x... 0x... 0x..., dpu id 0x21260400 (the dump's), LDB PLL and TPM5 permitted
```

**Reading it.**
- `clk 37`/`38` permissions without `state` and `rate`: the cold path's
  CLOCK_RATE_SET would be DENIED: a System Manager configuration question
  for the owner (the design note's section 1). `clk 154` without `state`:
  the backlight's clock cannot be enabled by us (U26).
- `dpu ... 0x4b5d0010`: 0x1FE7F010 makes the dump's burst word FetchLayer0's
  reset value (U22); `dpu ... 0x4b711008` is POLARITYCTRL0 at reset (U23).
- `csr 0x4b010014`, `0x4b010018`, `0x4b01001c` equal to the dump's
  (0x1A150A00, 0x00330303, 0x33): reset values; different: Linux writes
  them (U27).
- `dpu id` not the dump's 0x21260400: another DPU revision than the board's
  Linux ran on; stop and report.
- `DISPLAY did not come on`: the `pd ... set` line has the SCMI status.

## Read-back without the console

When the serial console gives nothing, the lines come back through the
board's Linux. The probe is built with `VI95_PROBE_RECORD` (its
`CMakeLists.txt`): each line it prints also goes into the verdict record
(`../common/vi95_record.h`), 64 KiB at 0x80FF0000. That is the end of the
M7's reserve, which Toradex's Linux marks no-map and leaves unused. The
record has a magic word, a version, a stamp, the flags (ended, a line
dropped, a line cut), a CRC-32 of the text and one of the header. The probe
marks it ended just before its PSCI reset. After the reboot, Linux maps it
read-only through `/dev/mem` with the image's `devmem2`, as root (the same
`sudo -n` that `tools/board.sh imx95` uses; no change to the board's
configuration). `../common/vi95_record.py` turns the words back into the
lines.

The board's ssh destination comes from the environment (`VI95_SSH` below),
never from a file. From the top of the checkout:

1. Before the one-shot, clear the record's magic word, so an earlier run's
   record is not read as this one's:
   `ssh "$VI95_SSH" 'sudo -n devmem2 0x80ff0000 w 0'`. This is one write to
   the reserve, which nothing else uses.
2. Run the image as a one-shot from the eMMC, over ssh, through the hook
   already stored on the board:
   `BOARD_BOOT=uboot-mmc BOARD_CONSOLE_LOG=<the leased console's file>
   tools/board.sh imx95 run build/imx95_lvds_ids/zephyr/zephyr.bin <logdir>
   imx95_lvds_ids`. If the console file stays silent, the run's boot
   verdict is `not_started`, because the console scan saw nothing. The
   image still ran if the board came back from a new boot (the run's ssh
   step). Go on once ssh answers.
3. Read the record on the board:

   ```sh
   python3 -I tools/probes/verdin_imx95/common/vi95_record.py --board-script |
       ssh "$VI95_SSH" 'sudo -n sh -s' > <logdir>/vi95_record.txt
   ```

   The script reads 0x80FF0000's header (eight words) and, when w0 is the
   magic, the text's words, with one `devmem2 ADDR w` each (about a
   thousand for this probe's lines, a few seconds). Before them it prints
   the `/proc/iomem` lines of 0x80000000-0x80FFFFFF. It writes nothing.
4. Decode it on the host:

   ```sh
   python3 -I tools/probes/verdin_imx95/common/vi95_record.py <logdir>/vi95_record.txt > <logdir>/imx95_lvds_ids.txt
   ```

   stdout is the probe's lines as the console printed them, ending with
   the `PASS` or `FAIL` verdict; read them as above. stderr has one
   `vi95_record: ...` line per fact: the stamp, the line count, `ended` or
   `NOT ended` (the probe stopped before its reset: a hang, a fault or the
   watchdog), the iomem area the address is in, and the board script's own
   remarks (`board: ...`).

Exit codes: 0 is a whole record. 3 is no record: w0 is not the magic, or
nothing was read. The record was never written, was cleared in step 1 and
not written again, or did not survive the reset; `board: devmem2 failed at
word 0` means `/dev/mem` refused the map. 4 is a broken record: a CRC or a
length does not match (a reset between two writes, or DRAM that changed
over the reset); `--force` prints its text anyway, for a person to read,
never as a result. 2 is a usage error. A `/proc/iomem` note that 0x80FF0000
is System RAM means this Linux's device tree lacks the no-map reserve: the
record cannot be trusted there.

Not measured yet (nothing of this has run on the board): whether DRAM keeps
the record over the i.MX 95's reset. The next boot's DDR training runs
again before U-Boot. The record is started by the probe's first line (its
build line). So exit 3 after a run whose image was seen to start (the
camera, the board's return) most likely means no, and exit 0 means yes. The host test
is `../common/vi95_record_selftest.sh`. It compiles the writer for the host,
runs the board script against a fake `devmem2` over the writer's bytes, and
decodes the result.

**Build**: `west build -p always -b verdin_imx95/mimx9596/a55 -DYAKOGL_WERROR=ON -d build/imx95_lvds_ids yakogl/tools/probes/verdin_imx95/imx95_lvds_ids`.
