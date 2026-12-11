# Pi 5 dEQP-GLES2 images S4, S5f, S5v, AL, LA, TF, RT and U1 (V3D 7.1) at cff840fa

Plan #379 item deqp11d (item 11 part 2 of `docs/notes/rpi5-deqp-glmark2.md`
section 7, slice form; issue #7). The eight images ran on the Raspberry Pi 5
itself (BCM2712 D0, V3D 7.1.10) on 2026-12-11, 18:40:38 to 19:41:55 UTC
(host clock of the session; `tools/board.sh`'s `started=` / `ended=`).
"S5" of the plan is the table's two images `S5f` and `S5v`.

## What ran, against what

- Commit: `cff840fa` (`cff840fa56bc67393457931325f37719f2044849`,
  `origin/main` when the session started). All eight images were built from
  it; none carries a prediction commit.
- Images `AL`, `LA`, `RT`, `S4`, `S5f`, `S5v`, `TF` and `U1` of
  `tools/cts/pi5-full-tree.txt` (rows 0, 8, 12, 16, 17, 18, 26 and 27,
  0-based), built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree
  from `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK`,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2). Build stamp of each image
  `V3D_BUILD=cff840fa5`, `zephyr: af17c0c8aa2a`; each 10865576 bytes.

| image | sha256 |
|---|---|
| AL | `8c07e945311feb44eb23ef10340c6e2e20eebec5fe20a8afb8a41b7d34c1126a` |
| LA | `83c2d7e7a0e4e7c18e271c2fa71649d362ae2215f995a37a7a599c52627bf18d` |
| RT | `2abf934079b3d81ca1dbc7e356653c83341634755859b65bb60bd230b6b2de21` |
| S4 | `a5a8a9b51021380bc23a19e39f55eb3e59a89bdd026633e2c54d7924d7abd64d` |
| S5f | `58e8843e430a114fcd1fd9ebd10da69d5e5e2392ca2f40e78e325025197bfaa5` |
| S5v | `4254261c95f5a1ec78997f43f111f7896f569c62197e935db9e809fd14091881` |
| TF | `52f1232aa88ea5d9eafc7888a1c7338e4d1fd50a7c3b7153d8899817135981ca` |
| U1 | `021bf00723b7e5a6797da49975f3a4bb73a7e46c15c30a78024c8f6383751987` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir>
  TREE_ROWS=0,8,12,16,17,18,26,27 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`. One tryboot per image; the board
  returned to Linux by itself after each (the image's PM watchdog, ~250 s
  after boot).
- The tree ran twice into the same `<outdir>` (resumable). The first pass
  ran LA, RT and AL, then stopped before S4: the ssh connection that writes
  `tryboot.txt` timed out in its banner exchange (`writing tryboot.txt failed
  (previous one put back)`, rc 3, nothing staged, the board stayed in
  Linux). Its AL row was set aside, because the console file of that row
  began 20 bytes into the `*** Booting Zephyr OS` line (a relay error of
  the session, not of the board). The second pass, same command, ran AL
  again and then S4, S5f, S5v, TF and U1; LA and RT are the first pass's
  rows. An earlier attempt the same day (RT and S4 alone, records not used
  here) relayed the console in an excerpt form; its S4 row ended
  `done_lossy` for that reason, and both rows were run again here.
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. For each row the session read the leased console from
  before the row's `*** Booting Zephyr OS` line to the image's end line
  (`v3d_deqp: build ... DONE`) and appended every byte from the boot line on
  through `tools/console_unescape.py --json`, contiguously (no gap). The
  consoles are therefore whole: every case of the eight images has its
  result line, and the slice is `listed=all`. Each console's `deqp:` result
  lines agree, case for case, with the image's own `case order:` letters
  (U1's letters stop after 768 cases, as the image says).

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=412s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 S4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=413s
board.sh pi5 S5v rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=425s
board.sh pi5 TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=411s
board.sh pi5 U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=422s
```

(`tools/board.sh pi5 tally` of the tree directory, after the first pass's
refused S4 attempt, which wrote only `meta.txt`, was moved out of it.)
`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row; the tree exited 0. `get_throttled` read `0x0` before
and after each row; each row's staged image was removed and `tryboot.txt` put
back (read back by `board.sh`).

## The images' own end lines

```
v3d_deqp: build cff840fa5 DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE, all passed: 19 cases, P 19 F 0 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE: 200 cases, P 54 F 146 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE, all passed: 2027 cases, P 2027 F 0 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE: 100 cases, P 50 F 50 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE: 20 cases, P 4 F 16 R 0 N 0 other 0
v3d_deqp: build cff840fa5 DONE: 1267 cases, P 1202 F 65 R 0 N 0 other 0
```

(AL, LA, RT, S4, S5f, S5v, TF, U1 in that order.) Every image's
`deqp: summary` line has as many cases with a result as cases begun; none
ended `INCOMPLETE` or `STOPPED`. Every image: `osal(v3d71): ... failed 0;
MMU faults 0; recoveries 0; ... hung: none`. S4's cases took 59040 ms in the
image, U1's 44034 ms, the others under 7 s. An image runs every case of its
filter in the dEQP tree, which can be more than the mustpass names the table
counts (S4 2027, S5f 100, TF 20).

## Cause of every case that did not pass

One cause, in three images: `REF_NO_TEXTURES`, the `no-texture` row of
`tools/cts/pi5-family-refusals.txt`. The console's refusal line is
`yakogl/v3d71: draw refused: V3D 7.1: the table samples no texture in this
build (the texture path is host-test only)`, printed once per image; the
draw then is not recorded (`glDrawElements was not recorded (-134)`) and
dEQP sees `GL_INVALID_OPERATION`. A product gpu-v3d71 build carries the 7.1
table without its texture modules (`src/v3d/mod.rs`), so every draw that
samples a texture is refused. In each image the refusal is the only cause
the driver logged, and its count is the image's Fail count (`log: 0 causes
logged once, N repeats not printed`: the printed line plus N repeats).

- **Fail, 146 cases of RT** (`shaders.random.texture.*`): 1 + 145 repeats.
  dEQP's message `Draw: glGetError() returned GL_INVALID_OPERATION at
  glsRandomShaderCase.cpp:611`. The 54 cases that pass had no draw refused
  (`R` 0, `passed with one refused: 0`); which of them sample a texture was
  not looked at.
- **Fail, 16 cases of TF** (`shaders.texture_functions.fragment.*` and
  `vertex.*`): 1 + 15 repeats, `draw: glGetError() returned
  GL_INVALID_OPERATION at glsShaderRenderCase.cpp:742`. The 4 that pass are
  `texture_functions.invalid.*`, compile-error cases that draw nothing.
- **Fail, 50 cases of S5f** (`shaders.random.all_features.fragment.*`):
  1 + 49 repeats, the same message as RT. S5v (the vertex half) passes all
  100.
- **Fail, 65 cases of U1** (`uniform_api.*`): 1 + 64 repeats,
  `glDrawElements(...): glGetError() returned GL_INVALID_OPERATION at
  es2fUniformApiTests.cpp:1867`. They are the 51 `value.*.render.*` cases
  whose uniforms include a `sampler2D` or `samplerCube` (every such case
  fails, none passes) and 14 `uniform_api.random.*` cases (0, 3, 21, 29,
  33, 47, 48, 54, 55, 60, 79, 88, 93, 94).

`tools/cts/pi5-refusals.py` on the eight consoles names RT's and TF's as
expected, and S5f's and U1's as new: the `no-texture` row's scope lists RT
and TF but not S5f and U1. The cause is the same refusal (above); what the
checker asks for is S5f and U1 entries in that row's scope.

No other case did not pass: AL, LA, S4 and S5v pass every case.

## Files

`AL.console.txt`, `LA.console.txt`, `RT.console.txt`, `S4.console.txt`,
`S5f.console.txt`, `S5v.console.txt`, `TF.console.txt`, `U1.console.txt`:
each row's console from `*** Booting Zephyr OS` to the image's end line, as
`board.sh` stored it (`console.raw`, CR removed, three `#` lines added).
`board.sh`'s scrub has rewritten the dotted CTS version in the `dEQP Core`
line to a documentation address (`192.0.2.1`); nothing else is changed.
`cases.tsv`: read from the eight consoles by `python3 -I tools/cts/slices.py
cases`. The raw run directories stay under `records/` on the host
(gitignored).
