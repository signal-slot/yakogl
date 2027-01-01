<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-gltest-f2a4882c-selfstart: gl_test, parked V3D jobs start by themselves: on

commit: f2a4882c056650800e032a14fe366185c22abf5f

Plan #278 item pi4-self-start-board, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC). Run 5 of 5 in one session, one boot each:
off1, on1, off2, on2 (glmark2), then gl_test with the option on.
The option is `CONFIG_YAKOGL_V3D_SELF_START` (`docs/notes/v3d-pending-start.md` (g)).
The slices are `2027-01-01-pi4-glmark2-f2a4882c-{off1,on1,off2,on2}` and
`2027-01-01-pi4-gltest-f2a4882c-selfstart`.

## What ran

- `f2a4882c` alone: `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/gl_test --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DCONFIG_YAKOGL_V3D_SELF_START=y
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`; the same for every run.
- Image sha256 `fce4fcd455580beb2be6f133f98ae1bee7fba178e75cba51a1f1c5f0c0e3fd90`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> <name>` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. The console
  file stays empty; the serial bridge timed out again. Linux cleared the RAM ring's magic
  word before the run and read the ring after it (`tools/cts/pi4-ramlog/README.md`).
  No byte was lost.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 GT-ON rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=262s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 GT-ON rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=262s
```

From Linux before and after: throttled=0x0, 71.5 C; throttled=0x0, 69.6 C.

## What it says

13 of 13 cases pass with the option on, with no stop, recovery or MMU fault. The close
record says that the interrupt ended all 59 jobs but started no parked job and ran no
queued TFU job: this list never parks one. Only the glmark2 slices of the session run
that path.

## The close record

```
BASELINE (first completed) job 1: core_sts 0x0 hub_sts 0x0 err 0x1000 ct0 cs 0x0 ea 0x201011 ca 0x201011 ra 0x0 qba 0x201000 qea 0x201011 ct1 ca 0x22306a ra 0x223069 qba 0x223000 qea 0x22306a
FIRST FAILURE: none (no timeout)
slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
binner out of memory: 0 jobs (2 overflow blocks of 256 KiB, CONFIG_YAKOGL_V3D_BIN_OVERFLOW_BLOCKS; each such job ends in a GPU reset)
binning by interrupt (IRQ 106): 118 interrupts, 0 overflow blocks fed by the ISR
parked jobs start from the interrupt (CONFIG_YAKOGL_V3D_SELF_START): the ISR ended 59 jobs, started 0 parked jobs, ran 0 queued TFU jobs and stopped 0 times for the thread
carve-out: 20226304 bytes used now, 49586432 at most, of 49803264; 0 frees held
osal(v3d): pending frees: high-water 0/256, waits 0 (opt-in 0), refused 0 (0 unsubmitted, 0 no wait, 0 KiB kept)
carve-out find: 100 calls, 67240 map reads (672 a call, at most 3632 in one); free runs 12, longest 29420544 bytes; small blocks from the top: off (CONFIG_YAKOGL_V3D_CARVEOUT_TOP_BELOW 0)
packets (packet skip on, CONFIG_YAKOGL_V3D_PACK_SKIP): 59 jobs ended; emitted 3471, skipped 9474; groups compared 5974, mismatches 660
allocations refused for lack of GPU memory: 1 (1 size slots; the line is printed at each size's 1st, 10th, 100th, ... refusal)
UIFCFG 0x00000045 (read at init)
log: 0 causes logged once, 0 repeats not printed
--- the verdicts ---

v3d_gl_test: case 5 PASS
v3d_gl_test: case 58 PASS
v3d_gl_test: case 59 PASS
v3d_gl_test: case 66 PASS
v3d_gl_test: case 67 PASS
v3d_gl_test: case 102 PASS
v3d_gl_test: case 3 PASS
v3d_gl_test: case 9 PASS
v3d_gl_test: case 11 PASS
v3d_gl_test: case 12 PASS
v3d_gl_test: case 13 PASS
v3d_gl_test: case 4 PASS
v3d_gl_test: case 178 PASS
v3d_gl_test: 13 of 13 cases passed (2829 ms)
v3d_gl_test: build f2a4882c0
v3d_gl_test RECORD end, build f2a4882c0
```
