# Pi 5 dEQP-GLES2 tree, rows 17-31 (V3D 7.1) at 02d37ba7

Plan #379 item deqp14b (item 14 part 2 of `docs/notes/rpi5-deqp-glmark2.md`
section 7: the whole tree from one `origin/main` commit; issue #7). Rows 17
to 31 (counted from 1) of the 31 of `tools/cts/pi5-full-tree.txt` ran on the
Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) on 2026-12-14, 20:45:21 to
22:39:43 UTC (host clock of the session; `tools/board.sh`'s `===` lines).
Rows 1 to 16 are deqp14a's slice `2026-12-14-pi5-gles2-02d37ba7-rows01-16`,
at the same commit; the two slices together are the whole tree.

## What ran, against what

- Commit: `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`), the commit
  of deqp14a's slice. The fifteen images were built afresh from a worktree
  at that commit on the session's host (deqp14a's build directory was on
  another machine), with the stage-1 tree from `tools/cts/deps-env.sh
  --build --board rpi_5 DEQP_WORK` and `tools/board.sh` of the same
  worktree. None carries a prediction commit.
- Images `S4`, `S5f`, `S5v`, `SMALL`, `T1`, `TV`, `T2`, `T3`, `T4`, `T5`,
  `TF`, `U1`, `VA`, `DR` and `XT`: rows 17-31 of
  `tools/cts/pi5-full-tree.txt` (`TREE_ROWS=16-30`, `board.sh` counts from
  0), built with `tools/cts/pi5-deqp-images.sh` (rpi_5,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2; `T5` with `texture-2048.conf`
  as its table marker says). Every `.built` line `rc=0`. Build stamp of each
  image `V3D_BUILD=02d37ba7a`, `zephyr: af17c0c8aa2a`.

| image | sha256 |
|---|---|
| S4 | `520c1fc77148d551409f6c044b5a2b25122558a9f51bc3a48687d7ac68c7c35c` |
| S5f | `080ee32839604be1709dcd640ca47a16f9bb7436123027cbf445aa290d1b4c3d` |
| S5v | `dbc00e094f7143277d9129b9216e633027528aa64b4d6ed032981a888059a946` |
| SMALL | `36e58e48c503c02cfebe874176bb169b9d08855220b3673e4d32c28a5335ca68` |
| T1 | `4c2ef258b4cde525db927931f6416df75d07b36a03cd31fc3300045ce51d45cc` |
| TV | `da5ffe17d4d601441a2a35fb5a7578cae649717eda850b9ce48fb5785d6f98e8` |
| T2 | `1a24f5fa782d08e6f42658c98efe0be7e9d42f9638d95628d64c0e80855c7d96` |
| T3 | `8e3f443166eb593ae2bfd45caceab0bd4fa74471290fcb7f262e65ff92630a77` |
| T4 | `a17a9c4922cffee2042b30038a20d3fef26bcdee84d4ba6d096aa1a6dd11d82c` |
| T5 | `b912fdbc213011df331b4ccef54afee1780794a78a05f5ff2025cb34ed94ee40` |
| TF | `f33f15b84783044fade2768efa0e9adb7a4bf49448837bdc033c87b25e8073d5` |
| U1 | `251796d2cc4f8eb6f7069f5fbd42d652d7ab7749bbfc7b328341d315e77fa760` |
| VA | `e85201838c593090c8031b0b8d09657f85b10eaffa155ea470c5f294b2aa094e` |
| DR | `66c659fb6b2d5612ae8a3ba0aa89a29dc5568f5dfe254504d941db0040a46d7a` |
| XT | `41755c03dc1982b9dbad9367ce7ffeb3cf15a97020ccc5f19eacf9d3c76bd185` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=16-30
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One pass, no row retried or refused. One tryboot per image;
  the board returned to Linux by itself after each (the image's PM
  watchdog, ~250 s after boot).
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. For each row the session read the leased console in
  replies of up to 256 KiB (contiguous, or overlapping bytes already read,
  never with a gap; positions taken from each reply's `next_offset`), took
  the bytes from the row's `*** Booting Zephyr OS` line to the image's end
  line (`v3d_deqp: build ... DONE`) and appended them to the console file.
  The consoles are therefore whole: every case of the fifteen images has its
  result line, and the slice is `listed=all`. Each console's `deqp:` result
  lines agree in number with the image's own `deqp: summary` line; no reply
  reported `truncated`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 S4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=415s
board.sh pi5 S5v rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=421s
board.sh pi5 SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=415s
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=425s
board.sh pi5 TV rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=412s
board.sh pi5 T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=465s
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=423s
board.sh pi5 T5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s
board.sh pi5 U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s
board.sh pi5 VA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 DR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 XT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row. After the last row the board was in Linux with
`get_throttled` `0x0`, no `yakogl-*` image on `/boot/firmware` and no
`tryboot.txt` left.

## The images' own end lines

```
v3d_deqp: build 02d37ba7a DONE, all passed: 2027 cases, P 2027 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 100 cases, P 50 F 50 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 227 cases, P 221 F 6 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 134 cases, P 0 F 134 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 90 cases, P 0 F 90 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 248 cases, P 0 F 248 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 304 cases, P 0 F 304 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 69 cases, P 0 F 69 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 7 cases, P 0 F 7 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 20 cases, P 4 F 16 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 1267 cases, P 1202 F 65 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 571 cases, P 571 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 101 cases, P 101 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, none failed: 12 cases, P 3 F 0 R 0 N 9 other 0
```

(S4, S5f, S5v, SMALL, T1, TV, T2, T3, T4, T5, TF, U1, VA, DR, XT in that
order.) Every image's `deqp: summary` line has as many cases with a result
as cases begun; none ended `INCOMPLETE` or `STOPPED`. Every image:
`osal(v3d71): ... failed 0; MMU faults 0; recoveries 0; ... hung: none`.

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py --families <the families file at
02d37ba7>` on the fifteen consoles names every non-pass of SMALL, T1, TV,
T2, T3, T4, T5, TF and XT as expected, and reports S5f's 50 and U1's 65 as
`NEW` (exit 1): at `02d37ba7` the `no-texture` row has no S5f or U1 scope.
Their cause is the same `no-texture` refusal (below), and the same cases
failed the same way in the `2026-12-11` slice at `cff840fa`. (The families
file at a later `main` no longer has the `no-texture` row: the product
table took the texture path after `02d37ba7`.) No case of these fifteen
images changed status against an earlier pi5 slice that has it (the
`cff840fa`, `686abdc8` and `ecf008c6` slices).

- **Fail, 134 cases of T1, 90 of TV, 248 of T2, 304 of T3, 69 of T4, 7 of
  T5, 16 of TF, 50 of S5f** (`shaders.random.all_features.fragment.*`) **and
  65 of U1** (`uniform_api.random.*` and the sampler cases of
  `uniform_api.value.*.render.*`): `REF_NO_TEXTURES`, the `no-texture` row
  of `tools/cts/pi5-family-refusals.txt` at `02d37ba7`. The console's
  refusal line, printed once an image, is `yakogl/v3d71: draw refused: V3D
  7.1: the table samples no texture in this build (the texture path is
  host-test only)`; each later draw of the same kind is not recorded
  (`glDrawElements was not recorded (-134)`), and dEQP sees
  `GL_INVALID_OPERATION` (`Set vertex attributes`, `Draw`, `Set texturing
  state`, `glReadPixels()` or `glDrawElements(...)` at the dEQP source line
  the case reports) or an `Image comparison failed` on the missing draw.
  The image's `log: ... repeats not printed` count is the number of cases
  after the first.
- **Fail, 6 cases of SMALL** (`depth_range.compare.*` and
  `depth_range.write.*`, `half_to_half`, `one_to_one`, `zero_to_zero`):
  `DepthScaleTooSmall`, the `depth-scale` row: `draw refused: draw71: V3D
  7.1: a depth range whose Z scale is under 0.01 (it needs the
  no-guardband clipper packet)`.
- **NotSupported, 8 cases of XT** (`clip_control.*`): `NoClipControlExtension`,
  the `clip-control` row: `Required extension EXT_clip_control is not
  supported`.
- **NotSupported, 1 case of XT**
  (`multisampled_render_to_texture.readpixels`):
  `NoMultisampledRenderToTexture`, the `msrtt` row.

S4, S5v, VA and DR pass every case.

## Files

`<LABEL>.console.txt` for each of the fifteen images: the row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the fifteen consoles by `python3 -I tools/cts/slices.py cases`.
The raw run directories stay under `records/` on the host (gitignored).
