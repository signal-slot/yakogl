<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-reterminal-glmark2-014c4eeb: glmark2 after the V3D 4.2 per-draw savings, measured on the reTerminal (CM4)

commit: 014c4eebe870b6347c78a908e63dd3ea014467bb

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item reterminal-draw-run, issue #34069. The commit holds v3d42-steps (c01c0fa0b), v3d42-state-skip (4d1490271), v3d42-stream-once (14b04293b), v3d42-link-serial (f22e59ad3) and v3d42-tex-masks (6f4667dfc).

## What ran

`driver/samples/zephyr/glmark2` for `rpi_4b`, default build (`CONFIG_YAKOGL_RUST_UNALIGNED` off, `CONFIG_YAKOGL_V3D_PACK_SKIP` on, the draw step timer on), `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a. Three images differ only in `CONFIG_GLMARK2_ARGS`. With B = `buffer:columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5`:

- arm ideas-last, image sha256 `fb990bbf3283e1398d272ba8405d9bc2db7026194d18b4e8f3d68ead5a6957e2`: `-b build:use-vbo=false -b B:update-method=map -b B:update-method=subdata -b terrain -b shadow -b refract -b ideas`
- arm ideas-first, image sha256 `488e313c635cbc269decac57baeca3ffe515fbb6031f49ae14cdbf207a594777`: the same with `-b ideas` moved to the front
- arm frame1, image sha256 `0538fce770f2f090854d3795318559f107c609b82eb36ebbe0f7d0bdf8be997e`: `-b terrain:nframes=1 -b refract:nframes=1 -b shadow:nframes=1 -b ideas:nframes=1`

Each boot: `RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`. Verdict lines, in the order run (the console of each is the file named):

GM-last-1.console.txt:

```
board.sh reterminal GM-run1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0079,611c003f,00258320 back_after=209s measured_on=reTerminal(CM4) unsupported=0
```

GM-last-2.console.txt:

```
board.sh reterminal GM-run2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0079,611c003f,00258320 back_after=200s measured_on=reTerminal(CM4) unsupported=0
```

GM-first-1.console.txt:

```
board.sh reterminal GM-first rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0084,611c003f,00258320 back_after=203s measured_on=reTerminal(CM4) unsupported=0
```

GM-first-2.console.txt:

```
board.sh reterminal GM-first-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0081,611c003f,00258320 back_after=201s measured_on=reTerminal(CM4) unsupported=0
```

GM-frame1.console.txt:

```
board.sh reterminal F1-new rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0007,6110003f,00258320 back_after=131s measured_on=reTerminal(CM4) unsupported=0
```

CTL-frame1-a0d82e11.console.txt (the reference picture: the same four one-frame scenes built from a0d82e1192f7, image sha256 `c7fa2bc7283e9efbb45131a4bba63bba95bc36e272873f8e15d345f55b498fe2`; not a case of this slice):

```
board.sh reterminal CTL-f1-old rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0006,6110003f,00258320 back_after=130s measured_on=reTerminal(CM4) unsupported=0
```

No GPU reset in any run. `vcgencmd get_throttled` under Linux after the session: 0x0.

## Where a scene sits in the boot changes its CPU time

ideas took about 2.4 to 2.5 times the CPU time when it ran last as when it ran first, in every step. The image prints the ARM clock once, at start (1500 MHz), and sets no clock. The ratio fits a fall to 600 MHz about a minute into the boot; no run measured the clock at that time, so this is an inference. Compare a scene only with the same scene at the same place in the same list. The `2026-12-30-reterminal-glmark2-a0d82e11-cpuarms` slice ran ideas sixth of six, across that point.

## Pictures

- frame1: terrain, refract and shadow have the same crc16, crc16q, probes and mean as the a0d82e11 reference. ideas' first frame is black in both.
- HDMI (NanoKVM, 1920x1080; screenshots not committed): terrain (arm ideas-last) showed the lit hills, sky and blur. ideas showed the lit tube logo, its shadow, the lettering and the spotlight, then the wire cube, the red sphere and the stippled shadow. The a0d82e11 build showed the same kind of frame at that stage. No stale colour or missing object was seen.
- The last frames of timed scenes differ in time from boot to boot, so their CRCs differ.

## Back-end steps

`beds` holds the job's submit and wait at target changes (terrain), so it is not all CPU work. The steps are in each case's detail in `cases.tsv`.
