# Pi 5 rpi5_gl_scanout, G4 (V3D 7.1 frames on our own HVS6 plane) at 78b1388f

Plan #379 item glscan-board: G4 of `docs/notes/rpi5-gl-scanout.md` (P11
U3 of `docs/notes/pre-study-rpi5.md`, ROADMAP stage 5, issue #7). The probe
`tools/probes/rpi_5/rpi5_gl_scanout/` was run once on the Raspberry Pi 5
(BCM2712 D0, V3D 7.1) on 2026-12-11. The `tryboot` was at 16:01:57 UTC
(board clock), and the board was back on Linux 241 s later. The record is a
probe, so the slice has no `cases.tsv` (`result=none`).

## What ran, against what

- Commit: `78b1388f` (`78b1388f6a261c7bbcccde1ed27d6da188c032b6`,
  `origin/main`), with no commit on top.
- Build, from the Zephyr workspace (`ZEPHYR_TOOLCHAIN_VARIANT=zephyr`,
  Zephyr SDK 1.0.1), with no warning in the build log:
  `west build -p always -b rpi_5 -d <dir> tools/probes/rpi_5/rpi5_gl_scanout -- -DYAKOGL_WERROR=ON`.
- Image `zephyr.bin`: sha256
  `a6b4fe3868f9a842abaaefac23643a652012b323730e995924a3e9cbfd20113d`,
  119120 bytes, footprint 18227200. Build stamp `RPI5_GL_SCANOUT_BUILD=78b1388f6`,
  `zephyr: af17c0c8aa2a`. The image printed `rpi5_gl_scanout: build 78b1388f6`
  when it booted.
- Command: `BOARD_UART=file:<file> BOARD_HOST=<user@board>
  BOARD_END_RE='^rpi5_gl_scanout: (PASS|FAIL)' tools/board.sh pi5 run
  <zephyr.bin> <logdir> rpi5_gl_scanout`. The console was the farm's leased
  `rpi5-console`. Its bridge takes one client, so `board.sh` ran in its
  console-file mode, and the file was filled from the console MCP's
  `serial_read` replies through `tools/console_unescape.py`. All 40994 bytes
  from the reboot to the probe's `feeding stopped` line were relayed, with
  no gap. `BOARD_END_RE` is needed because `board.sh`'s default pi5 end
  lines do not name this probe.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 rpi5_gl_scanout rc=4 verdict=no_record boot=tryboot row boot_verdict=complete result=none resets=0 record=absent back_after=241s
```

`no_record` and `rc=4` mean only that the probe prints no `yk-record` line.
The run itself was clean. Before and after, `throttled` read `0x0`. The
staged image was removed and `tryboot.txt` was put back (`board.sh` read
both back). The PM watchdog returned the board to Linux, and `PM_RSTS` was
`0x20` on the boot that followed.

## Verdict of the probe: `verdicts.sh`

`verdicts.txt` holds the output of
`tools/probes/rpi_5/rpi5_gl_scanout/verdicts.sh console.txt` on this
slice's `console.txt` (exit 0). Its verdict lines:

```
verdicts: build: ok
verdicts: gpu: ok (mailbox ok, power_on ok, identity ok, mmu_init ok, G2 ok)
verdicts: plane: fmt=XBGR8888
verdicts: frame 1..8: buf A/B alternating, job done, readback 2073600 px 0 wrong, guard 0 bytes changed, orientation ok   (one line per frame in verdicts.txt)
q4: yes (channel 0's list pointer swapped 8 times under the running scanout, named after the first swap, DL.LACT picked up every swap, FRCNT advanced through every swap, every swap written in the vblank and picked up within one frame step)
display: PASS (8 swaps alternating, our list named at word 929 after the firmware list's END at word 928 (heade 672), DL.LACT picked up each swap and came back, each swap landed in vblank within one frame step, FRCNT advanced, firmware list restored byte-equal except hw words off 4 (hwskip=4:skip))
verdicts: PASS (8 frames rendered at 1920x1080 into buffers A/B, each read back with 0 wrong px and its guard rows unchanged, orientation ok, plane fmt=XBGR8888, 8 swaps each showing its frame; display: PASS (...))
```

The verdict comes from the registers (`LPTRS`, `DL.LACT`, `FRCNT`, the
list words before and after) and the byte read-backs of the two plane
buffers. It does not come from the screenshots.

## What the G4 record asks for

- **Edge rows** (section 7, "Edge tiles"): `edge rows 1080..1087 0 of 61440
  bytes changed` in each of the 8 frames. The store did not write the
  8 rows of the last tile row that lie below the picture. Rows 1088..1103
  and the 8 rows above row 0 (the guard, 122880 bytes) did not change
  either.
- **Orientation**: `orientation ok (apex at memory row 135 of 1080, the top
  row is memory row 0; 0 wrong as rendered, flipped check not run)` in each
  frame. The pixel near the apex, (960,155), reads `03 03 f9 ff`.
- **Job times**, frame 1 to 8: 1790, 1800, 1831, 1832, 1832, 1829, 1832 and
  1830 us. Each job had bin 0, render 0, caches_clean 0, overflow blocks 0,
  BCL 126, RCL 498 and indirect 187 bytes.
- **Sizes**, on the board: 64x64 tiles, 30x17, supertiles 2x2 (15x9), last
  tile row 56 of 64 rows, tile alloc 106496, tile state 130560. These are
  the figures `layout_selftest.sh` computes on the host.
- **GPU VA**: a page table with 8192 entries (32 MiB), VA
  0x00100000..0x011fa000 mapped, as the README's G2 decision says.
- **Stack**: `S11 main stack size 16384 unused 12124 (ok, need 4096 unused)`.
- **Swaps**: 8 of 8 landed in the vblank, each picked up by `DL.LACT` within
  one frame step (dt about 16666.5 us). Our list was at word 929, right after
  the firmware's END at word 928. Each swap's after-read differs from the
  written words only in the declared hardware word (offset 4). The final
  restore is byte-equal except that word, the list hash is `0x7fdcbefd`
  before and after, and words 929..948 were written back as saved.
- **Console note**: `<wrn> os: xlat tables low: 14 of 16 in use`, printed
  during M1. This is a record only: no mapping failed.

## Screenshots (confirmation only)

Screenshots came from the NanoKVM on HDMI0 (`target:rpi5-display`,
1920x1080). They are not part of the slice, because the Linux login screen
they show prints the board's addresses. Six were taken. The first three
(one before the run and two while frames 4..8 were on the console) still
showed the Linux tty1 login screen of the boot before the run. The fourth
and fifth, taken after `board.sh` had seen the board back on Linux, showed
the probe's picture: the triangle with its apex at the top in blue,
bottom-left red and bottom-right green, full-screen, on a purple clear and
then on a teal one. The sixth showed the login screen of the new boot. The
NanoKVM's pictures run behind the board, apparently one buffered picture per
request, so a screenshot is not the screen at the time of the request.

By eye, and with that caveat, the purple matches frame 5's clear (bytes
`30 20 60`: R 0x30, G 0x20, B 0x60), and the teal matches frame 8's
(`10 50 50`) or frame 6's (`20 60 30`). With the byte order swapped, the
apex would be red and the bottom-left blue, which is not what the
screenshots show. So the screenshots agree with the XBGR8888 byte order (the
V3D's byte 0 lands in HDMI red) and with what the read-backs say. They also
show that the HVS fetched our buffers, which a PASS alone does not prove.
They decide nothing.

## Files

- `console.txt`: the probe's console from `board: watchdog armed` to
  `rpi5_gl_scanout: feeding stopped`, with CRs and the log's colour escapes
  removed and nothing else changed. The boot loader's lines before it are
  left out (they carry the board's serial number and the SD card's CID).
  The rest of the run's capture stays under `records/` on the host.
- `verdicts.txt`: `verdicts.sh`'s output on that `console.txt`.
