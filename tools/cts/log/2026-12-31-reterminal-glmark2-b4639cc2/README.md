<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-reterminal-glmark2-b4639cc2: glmark2 after the V3D 4.2 per-draw savings, measured on the reTerminal (CM4)

commit: b4639cc2ee3bf1499d0143c9ee1982407542759b

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item reterminal-draw-run, issue #34069. The commit holds v3d42-steps (c01c0fa0b), v3d42-state-skip (4d1490271), v3d42-stream-once (14b04293b), v3d42-link-serial (f22e59ad3) and v3d42-tex-masks (6f4667dfc).

## What ran

`driver/samples/zephyr/glmark2` for `rpi_4b`, default build (`CONFIG_YAKOGL_RUST_UNALIGNED` off, `CONFIG_YAKOGL_V3D_PACK_SKIP` on, `CONFIG_SPEED_OPTIMIZATIONS` on), `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a. The images differ in `CONFIG_GLMARK2_ARGS` and, for the references, in the source commit. With B = `buffer:columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5`:

- ideas-last: `-b build:use-vbo=false -b B:update-method=map -b B:update-method=subdata -b terrain -b shadow -b refract -b ideas`
- ideas-first: the same with `-b ideas` moved to the front
- frame1: `-b terrain:nframes=1 -b refract:nframes=1 -b shadow:nframes=1 -b ideas:nframes=1`
- ideas-x10: `-b ideas` ten times

| image | commit | sha256 |
|---|---|---|
| ideas-last | b4639cc2 | `e3a0057e7c73fefe85fd1c259dc3c39b5cc83cd9aef6c2d0472fffc301596b24` |
| ideas-first | b4639cc2 | `7b77fa3b2cbc40736a64d70b9b422a5e3d512aa3774a195baf9c15a95995fb6e` |
| frame1 | b4639cc2 | `810d222531b8766592a7655f15f905f1c59486d7f280e4439c79eda1d4bffe10` |
| ideas-x10 | b4639cc2 | `e3163558e43f1db26aee5c2e050eaecf4ab5e31fe203b114a08495906603e4d1` |
| reference ideas-last | a0d82e11 | `6ca5fcfd95a8382c260177519a8ef462e2203417bfc8194b87c0db7481ad825d` |
| reference ideas-first | a0d82e11 | `f05b56dba41775f0c0eb913a3ff978edbd556d70017f0e5248c25f947a4d2ba5` |
| reference frame1 | a0d82e11 | `c7fa2bc7283e9efbb45131a4bba63bba95bc36e272873f8e15d345f55b498fe2` |
| reference ideas-first | 014c4eeb | `488e313c635cbc269decac57baeca3ffe515fbb6031f49ae14cdbf207a594777` |

Each boot: `RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`. The `CTL-*` consoles are the references: they are not cases of this slice.

Verdict lines, in the order run (the console of each is `<name>.console.txt`; `GM-old-*` are `CTL-old-*`, `CTL-first-014c4eeb` is `CTL-mid-first`, `CTL-frame1-old` is `CTL-old-frame1`):

```
board.sh reterminal GM-last-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0079,611c003f,00258320 back_after=207s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-old-last-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0070,611c003f,00258320 back_after=203s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-first-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0084,611c003f,00258320 back_after=201s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-old-first-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0077,611c003f,00258320 back_after=201s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-last-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0078,611c003f,00258320 back_after=204s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-old-last-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0070,611c003f,00258320 back_after=202s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-first-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0084,611c003f,00258320 back_after=202s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-old-first-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0078,611c003f,00258320 back_after=201s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-frame1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0007,6110003f,00258320 back_after=129s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal CTL-frame1-old rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0006,6110003f,00258320 back_after=130s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal GM-ideas10 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0082,6128003f,00258320 back_after=243s measured_on=reTerminal(CM4) unsupported=0
board.sh reterminal CTL-first-014c4eeb rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0082,611c003f,00258320 back_after=202s measured_on=reTerminal(CM4) unsupported=0
```

One earlier start of `CTL-frame1-old` stopped at the runner's pre-checks (it saw another ssh session on the board); no image ran. No GPU reset in any run. `vcgencmd get_throttled` under Linux after the session: 0x0. The `GT-1` boot of the gl_test slice ran between `CTL-frame1-old` and `GM-ideas10`.

## The CPU slows down about a minute after the image starts

In the ideas-x10 boot (us a frame):

| scene of the ten | cpu (frame - wait) | gl | swap |
|---|---|---|---|
| 1 | 6492 | 2394 | 4094 |
| 2 to 5 | 6083 to 6092 | 2362 to 2372 | 3720 to 3728 |
| 6 (the change falls inside it) | 8131 | 3982 | 4151 |
| 7 to 10 | 10594 to 10634 | 5839 to 5878 | 4756 to 4757 |

From scenes 2 to 5 to scenes 7 to 10, `gl` and its steps take about 2.5 times as long, CPU time per frame about 1.7 times, and `swap` about 1.3 times. The fifth scene's picture line comes 57 s after the image's `board: ARM clock measured` line and the sixth's 68 s after it (console time stamps, whole seconds).

The image reads the ARM clock once, at its start (1500 MHz), and sets none. Under Linux the firmware reports `initial_turbo=60`; neither the board's `config.txt` nor the runner's `tryboot.txt` sets it. A fall from 1500 to 600 MHz when those 60 s end fits the time and the `gl` ratio. No run read the clock later, so this is an inference.

Compare a scene only with the same scene at the same place in the same list. In ideas-last, `ideas` runs after the change. In ideas-first, `ideas` runs before it, `shadow` runs across it and `refract` after it. The `2026-12-30-reterminal-glmark2-a0d82e11-cpuarms` slice ran `ideas` sixth of six, from 54 to 65 s after that line in its base consoles, so its `ideas` figures mix both speeds.

## ideas beside the a0d82e11 build

us a frame, the two runs of each:

| place | build | cpu | gl | swap |
|---|---|---|---|---|
| first | a0d82e11 | 8031, 8031 | 3821, 3829 | 4206, 4198 |
| first | b4639cc2 | 6390, 6415 | 2393, 2390 | 3994, 4021 |
| last | a0d82e11 | 14656, 14665 | 9399, 9391 | 5259, 5276 |
| last | b4639cc2 | 10998, 11048 | 5899, 5896 | 5099, 5152 |

`gl` fell by 37 to 38 % in both places. CPU time per frame fell by 20 % run first and by 25 % run last.

## The other scenes beside the a0d82e11 build

CPU us a frame, a0d82e11 then b4639cc2, the two runs of each:

| scene | ideas-first: a0d82e11 | ideas-first: b4639cc2 | ideas-last: a0d82e11 | ideas-last: b4639cc2 |
|---|---|---|---|---|
| build | 4983, 4971 | 4126, 4108 | 5046, 5053 | 4251, 4312 |
| buffer map | 6702, 6680 | 6595, 6581 | 6823, 6836 | 6805, 6805 |
| buffer subdata | 7403, 7400 | 7211, 7189 | 7391, 7389 | 7346, 7344 |
| terrain | 5888, 5866 | 5322, 5314 | 5861, 5871 | 5386, 5388 |
| shadow | 4640, 4625 | 4555, 4551 | 4350, 4367 | 4346, 4346 |
| refract | 11486, 11485 | 10839, 10815 | 10155, 10224 | 9612, 9642 |

## Back-end steps of ideas

us a frame at b4639cc2, run first (run 1; run 2 differs by at most 1 in each): program 221, uniforms 60, attribs 115, textures 134, state 89, back rest 400, back ds 56, back textures 123, back frame 76, back vertex 59, back emit 447, sum 1785. The a0d82e11 image does not time all of these, so its steps are not compared. All scenes' steps are in `cases.tsv`.

`gl` run first is higher here than at 014c4eeb. The 014c4eeb image run in this session gave `gl` 2241, cpu 6331 and a step sum of 1644, against `gl` 2390 to 2393, cpu 6390 to 6415 and sums of 1784 to 1785 at b4639cc2. It is one run of 014c4eeb; CPU time per frame differs by about 1 % because `swap` was longer in that run. The cause was not looked for.

## Pictures

- frame1: terrain, refract and shadow have the same crc16, crc16q, mean and probes as the a0d82e11 reference. `ideas`' first frame is black in both.
- HDMI (NanoKVM, 1920x1080; screenshots not committed), b4639cc2 images: terrain showed the lit hills, sky and blur; the shadow scene the lit horse and its shadow; `ideas` the lettering with the blue logo under the spotlight, and the lettering over the purple wire cube. No stale colour or missing object was seen in them.
- The last frames of timed scenes differ in time from boot to boot, so their CRCs differ.

## What `back ds` holds

`back ds` holds the job's submit and wait at target changes (terrain), so it is not all CPU work.
