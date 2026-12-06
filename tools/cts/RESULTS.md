<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Board results

The newest result of each suite on each board, with the main commit its image
was built from. A new run replaces its row in the same push as the numbers
(the old row stays in git history). The summary in Japanese is
[STATUS.md](STATUS.md); what is open is in
[the GitHub issues](https://github.com/signal-slot/yakogl/issues).

Run records (`records/<board>/...`, consoles and per-case files) are
gitignored. Every image is booted by the board's own bootloader (U-Boot from
eMMC on the AM62P and the i.MX8MP, the Pi firmware's tryboot on the Pi 4) and
run with `tools/board.sh`.

Earlier measurements are in git history. Until 2026-10-16 this file was the
whole measurement log; code comments that cite a RESULTS.md section by name
or date ("1r", "2026-10-04", "What the 43 MiB are", ...) cite that log, which
is read with `git show ab43a20c5:tools/cts/RESULTS.md`. Paths written as
`ab43a20c5:<path>` name a record removed in the same clean-up, read the same
way.

## ES 2.0: dEQP-GLES2 (stage 1, met)

One main commit, `e9901869a`, on the three boards (2026-10-15/16; issue #870,
closed). Mustpass list: 17,165 cases.

| Board | Pass | Fail | NotSupported | QualityWarning / CompatibilityWarning | GPU resets |
|---|---:|---:|---:|---|---:|
| AM62P, 17 images at 1x (re-run at `2330bad5`, 2026-12-01, `records/am62p/deqp-2330bad5/`, 17,371 cases begun: the list plus 206 outside it) | 17,332 | **0** | 34 | 5 / 0 | 0 |
| AM62P, ms4 image (`multisample.*` on the 4x config) | 16 | **0** | 0 | 0 / 0 | 0 |
| AM62P combined (ms4 replaces the 16 1x `multisample.*`) | 17,142 | **0** | 18 | 5 / 0 | 0 |
| i.MX8MP, 29 entries (re-run at `0fbe61a3`, 2026-10-31, `records/imx8mp/deqp-0fbe61a3/`, 17,371 cases begun: the list plus 206 outside it) | 17,318 | **0** | 34 | 19 (other) | 0 |
| Pi 4, 29 rows (every list case has a result; re-run at `46f93767`, 2026-10-24, `records/pi4/deqp-46f93767/`) | 17,126 | **0** | 34 | 3 / 2 | 0 (0 recoveries in 29 records) |

- The 34 NotSupported are the same on the three boards and accepted
  (`docs/es2-cts-failures.md` section C, `tools/cts/es2-accepted.txt`):
  `clip_control` 8, `negative_api.texture.compressedtexsubimage2d_*` 9,
  `multisampled_render_to_texture.readpixels` 1 and `multisample.*` 16 (no
  multisample surface at 1x; the AM62P runs them on its ms4 image).
- The AM62P 1x row is from `2330bad5` (2026-12-01,
  `records/am62p/deqp-2330bad5/`, 17 images, every case has a result, every
  image's own summary counts every case begun with a result, no image re-run).
  The numbers equal `36c4305a`'s and `18462c90`'s
  (2026-11-01). Against
  `177c62fd` (17,330 pass, 5 QualityWarning and 2 CompatibilityWarning) the
  two `flush_finish` timing cases pass without dEQP's warning: 17,332 pass,
  0 fail, 34 not supported, 5 QualityWarning and 0 CompatibilityWarning
  over all 17,371 cases begun. On the 17,165-case list it reads 17,126
  pass. The ms4 row is still from `e9901869a`; the combined row above is
  this run's 17,126 plus the 16 ms4 passes.
- The cases dEQP's timing check warns on are `flush_finish.flush` and
  `flush_finish.flush_wait` (the CompatibilityWarnings of the older runs).
  The AM62P 1x runs at `e9901869a`, `d61a4c5d`, `f41a19e8` and `177c62fd`
  warned on both, the run at `a917d123` only on `flush_finish.flush`; the
  run at `316b4ad7` above neither, both pass. The Pi 4 run at `46f93767`
  warned on both (at `89b4a1c7` only on `flush`).
- The i.MX8MP's 19 warnings appear on NXP's own driver too.
- The EGL double buffer (`1eb9783d`) costs the dEQP images nothing: the glue
  creates no window surface. `driver/samples/zephyr/deqp/src/main.cpp` (the
  AM62P, the i.MX8MP and, through `v3d_deqp`, the Pi 4) runs with
  `--deqp-surface-type=pbuffer`, and the platform port registers no window
  factory (`tools/cts/cts-yakogl-target.patch`). A pbuffer is never
  `EGL_BACK_BUFFER`-buffered: `EglSurface::back` is set only in
  `create_window_surface`, so its swap neither presents nor allocates the two
  extra buffers, and `eglSwapBuffers` takes the `finish_previous` path it
  took before. The glue needs no `EGL_SINGLE_BUFFER`. All three trees above
  (`f41a19e8`, `d0c5dc48`, `46f93767`) contain `1eb9783d` and have 0 failures.
  A per-image wall-time comparison is not made: the
  run records are not in the tree.

## Common set (stage 2 input)

Each row names the main commit it ran from (`tools/cts/common-tree.txt`: glmark2 GM,
gl_test GT). Since 2026-10-19 the common set holds tests and benchmarks only:
the Slint demo (SO, SV) is kept working but is no row, and the AGL cluster
sample (CL) is removed. The AM62P and Pi 4 runs below were made with the
five-row set and only their GM and GT rows are results here; the i.MX8MP row
is from the two-row set.

| Board | glmark2-es2 | gl_test | GPU resets |
|---|---|---|---:|
| AM62P | 488, 33 scenes, 0 failed, 0 unsupported, 0 GL errors, 0 out-of-memory scenes; main `e7a8e8af`, 2026-12-05 (`records/am62p/common-e7a8e8af/20261205-0359-GM-ea89e109/`; GM `verdict=done`, resets 0; an earlier GM run of the same image the same session read 489, `20261205-0352-GM-ea89e109`); slow-scene times (terrain, shadow, refract) not re-read at this commit, the `51091847` values stand (79.82, 10.56, 34.82 ms; #1199, #1006, #1198); pictures against `tools/cts/glmark2-pictures.txt` column `am62p`, checked by value (not by eye through the camera at this commit): 33 scenes, match 27, mismatch 6 (desktop blur, buffer map x2, jellyfish, terrain, refract: moving scenes, probe points off the reference); GT gl_test 50 of 50 | 50 of 50 at `e7a8e8af` (same session, 0 failed, 0 timed out; `20261205-0407-GT-87dcc9af`); earlier: gl_test default list with the partial-render knob off against on at `5f8b8dc9`, 2026-12-01 (`tools/cts/log/2026-11-pr-regress/` `gltest-off.log`, `gltest-on.log`): 50 of 50 off, 50 of 50 on, 0 cases differ, both `verdict=done` | 0 |
| i.MX8MP | 42, 33 scenes, 0 failed, 0 GL errors (#814 fixed by #922); main `445c5653`, 2026-10-20, 1 screen buffer (the default); re-run from main `a917d123` (holds the GC mipmap offer `dc033dc44`, #1106) the same day: score 42 (`records/imx8mp/common-a917d123`, GM `verdict=done`, words `fc3f002a`); re-run from main `f87dde43` on 2026-11-07 (`tools/cts/board-stage.sh imx8mp common`, `uboot-mmc`, `records/imx8mp/common-f87dde43/`): score 42, 33 scenes, 0 failed, 0 GL errors, words `fc3f002a` again, gl_test 49 of 49 run, case 16 skipped, both rows `verdict=done`, resets absent (no per-scene record: the board has no console); per-scene record `records/imx8mp/20261020-2100-glmark2-a917d123/` (66 boots, ms a frame = 1000 / the integer FPS): **terrain 250 ms (4 FPS), shadow 500 ms (2 FPS), refract 500 ms (2 FPS)**, the other 30 scenes 16.95 to 35.71 ms; 1934.56 ms summed (1932.65 at `445c5653`), so the offer moved no scene at this resolution; all 33 pictures match the `imx8mp` column, none black, terrain and refract means equal to the `445c5653` ones (not looked at by eye); per-scene FPS and picture values from the SNVS record (below: terrain 4, shadow 2, refract 2 FPS), pictures in `tools/cts/glmark2-pictures.txt` column `imx8mp` (33 from this run, none black, not looked at by eye); 49 at 3 buffers, 46 at 2 (`bebce725`, below) | 49 of 49 run, case 16 skipped (#4); cases 10 and 17 nondeterministic (#5, #3: 11 boots of `work/egl-double-buffer`'s code, case 17 failed 3, case 10 failed 1; main `0247ac665`, 10 boots: case 17 failed 3, case 10 failed 3, case 44 once) | 0 where counted |
| Pi 4 | 195, 33 scenes, 0 failed, 0 unsupported, 0 GL errors, 0 out-of-memory scenes; main `0ee17984`, 2026-11-26 (`records/pi4/20261126-2107-glmark2-0ee17984/`; GM `verdict=done`, resets 0, record words `594b1201,fc3f00c3,6184003f,00258320`); **terrain 34.79 ms a frame (29 FPS), shadow 7.37 ms (136 FPS), refract 17.28 ms (58 FPS)** (slow-scene times recorded, not judged); pictures against `tools/cts/glmark2-pictures.txt` column `pi4`: 33 scenes, match 29, mismatch 4; terrain picture mismatch (probe c 575c0f vs 4e5411 (off 9); probe tr 799025 vs 6d841f (off 12); probe bl 5c6918 vs 737d1b (off 23); probe br 789625 vs 637f12 (off 23)), refract picture mismatch (probe c 5c386c vs 5a4eb6 (off 74)); the other two mismatches are desktop blur (probe tr off 62) and jellyfish (probe c off 51); the pi4 column is a regression baseline from 445c5653, never checked by eye; no frame dumps (#1209 for terrain) | 13 of 13 (`e555875f`, GT `verdict=done`, resets 0) | 0 |
| NanoPC-T6 (Mali) | no score (1 of 33 scenes has an FPS), 33 of 33 scenes ran, 32 failed, 80 GL error lines, 0 out of GPU memory; main `a57d8104`, 2026-11-11 (the same outcome as the first record, main `da65355e` 2026-11-10), on the board's own Armbian trixie (kernel 6.18.55-current-rockchip64, panthor), `tools/cts/mali-glmark2-session.sh` over the `tools/cts/mali-glmark2-build.sh` tree (`dev=no`; one glmark2-es2 process a scene, 800x600 on an EGL pbuffer of the `tools/mali/panthor-gles` pair, libGLESv2.so.2 sha256 `283d99138184a8692cb09a24f194d2dc3b01bc43f43e63947bba1ee8a3383583`); **desktop shadow 0.96 ms a frame (1042 FPS), picture match; 31 scenes refused at `glCompileShader` by the online compiler (plan #309, #33); terrain aborts in glmark2 itself after its refusals**; per scene under "Mali: NanoPC-T6 ... glmark2-es2" below | see "Mali: NanoPC-T6 (RK3588, Valhall v10, panthor), gl_test sweep" | 0 (0 panthor kernel lines in every scene; same boot_id before and after; /boot and loaded modules unchanged, U-Boot env not compared: no fw_printenv on the board) |

- i.MX8MP glmark2 at 1, 3 and 2 screen buffers (frame-floor step 2, GM half;
  `docs/notes/imx8mp-frame-floor.md`): the GM row of
  `tools/cts/common-images.sh` built from main `bebce725`, and the same row
  built by step 2's `west build` with
  `-DCONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3` and `=2` (each `.config`
  checked; every image says `YAKOGL_SAMPLE_TREE=bebce725`). Each image ran once
  by `tools/board.sh imx8mp run` (`uboot-mmc`), then its 11 per-scene FPS
  pages by `tools/board.sh imx8mp gm <image> <dir> fps`, one client on the
  board at a time, 2026-10-18, `records/imx8mp/gm-arms-bebce725/` (score runs
  at its top, pages in `fps-GM/`, `fps-GM-3buf/`, `fps-GM-2buf/`, each with
  its `glmark2-pages.txt`). Every run and every page `verdict=done`,
  `resets=absent`; every score run 33 ran, 0 failed, 0 unsupported, GL errors
  raised 0, 0 draws that sampled an incomplete texture. No hang.

  | Arm | Score run dir | glmark2 score | Record words |
  |---|---|---:|---|
  | 1 buffer (default) | `20261018-0634-GM-d40ebfc9` | 42 | `594b120e fc3f002a 6184003f 00258320` |
  | 3 buffers | `20261018-0641-GM-3buf-2537aa2d` | 49 | `594b120e fc3f0031 6184003f 00258320` |
  | 2 buffers | `20261018-0648-GM-2buf-19806152` | 46 | `594b120e fc3f002e 6184003f 00258320` |

  Per-scene FPS (upstream's integer FPS, from the GM_PAGE records; the panel
  runs at 58.76 Hz, which upstream rounds up to 59):

  | Scene | 1 buffer | 3 buffers | 2 buffers |
  |---|---:|---:|---:|
  | `[build] use-vbo=false` | 30 | 41 | 40 |
  | `[build] use-vbo=true` | 59 | 65 | 59 |
  | `[texture] texture-filter=nearest` | 59 | 65 | 59 |
  | `[texture] texture-filter=linear` | 59 | 65 | 59 |
  | `[texture] texture-filter=mipmap` | 59 | 64 | 59 |
  | `[shading] shading=gouraud` | 59 | 63 | 59 |
  | `[shading] shading=blinn-phong-inf` | 59 | 62 | 59 |
  | `[shading] shading=phong` | 59 | 62 | 59 |
  | `[shading] shading=cel` | 59 | 62 | 59 |
  | `[bump] bump-render=high-poly` | 59 | 63 | 59 |
  | `[bump] bump-render=normals` | 59 | 65 | 59 |
  | `[bump] bump-render=height` | 59 | 64 | 59 |
  | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 40 | 48 | 44 |
  | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 28 | 28 | 28 |
  | `[pulsar] light=false:quads=5:texture=false` | 55 | 62 | 58 |
  | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 30 | 33 | 33 |
  | `[desktop] effect=shadow:windows=4` | 30 | 58 | 49 |
  | `[buffer] ...:interleave=false:...:update-method=map` | 30 | 33 | 33 |
  | `[buffer] ...:interleave=false:...:update-method=subdata` | 30 | 33 | 33 |
  | `[buffer] ...:interleave=true:...:update-method=map` | 30 | 35 | 35 |
  | `[ideas] speed=duration` | 30 | 46 | 41 |
  | `[jellyfish] <default>` | 30 | 56 | 45 |
  | `[terrain] <default>` | 1 | 1 | 1 |
  | `[shadow] <default>` | 2 | 2 | 2 |
  | `[refract] <default>` | 1 | 1 | 1 |
  | `[conditionals] fragment-steps=0:vertex-steps=0` | 55 | 61 | 59 |
  | `[conditionals] fragment-steps=5:vertex-steps=0` | 50 | 60 | 57 |
  | `[conditionals] fragment-steps=0:vertex-steps=5` | 53 | 61 | 58 |
  | `[function] fragment-complexity=low:fragment-steps=5` | 51 | 60 | 57 |
  | `[function] fragment-complexity=medium:fragment-steps=5` | 49 | 60 | 56 |
  | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 52 | 60 | 58 |
  | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 49 | 60 | 56 |
  | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 49 | 60 | 56 |

  The default reads like the baseline (42). At 3 buffers every light scene
  is above 58 FPS (`build`, `texture`, `shading`, `bump` 62 to 65, the
  shader scenes 60 to 61), but by little: without the latch wait a light
  frame still costs 15 to 16 ms. The scenes the default rounds up to two
  periods (30) gain most (`jellyfish` 56, `desktop` shadow 58). At 2 buffers
  no scene is above the panel's 59, and none is rounded up to two periods.
  `terrain`, `shadow`, `refract` and the 5x5 `effect2d` do not move. The
  panel picture of the 3- and 2-buffer arms was not checked (no camera).

- i.MX8MP common set at 1, 3 and 2 screen buffers (frame-floor step 2):
  the rows of `tools/cts/board-stage.sh imx8mp common`, run on 2026-10-18
  from main `45dc44a8` (default 1 buffer; `records/imx8mp/common-45dc44a8/`),
  and from two local commits that differ from it only by the Kconfig default
  (`default 3`: `common-47c9c974/`, `default 2`: `common-fa755643/`; each
  `.config` checked). Every row `verdict=done`, `resets=absent`, `uboot-mmc`.

  | Row | 1 buffer (default) | 3 buffers | 2 buffers |
  |---|---|---|---|
  | GM | score 42 (`594b120e,fc3f002a,6184003f,00258320`) | 49 (`...fc3f0031...`) | 46 (`...fc3f002e...`) |
  | GT | 49 of 49 run, case 16 skipped, none failing | same | same |

  GM at every arm: 33 ran, 0 failed, **GL errors raised 0**, 0 incomplete-texture
  draws. #814: GM raised 0 GL errors in all three arms here, as in
  `imx8mp-db-baseline` (`499b946e`) and the earlier arms (`bebce725`).
- i.MX8MP common set from main `445c5653` with the per-scene record
  (2026-10-20, `tools/cts/board-stage.sh imx8mp common`, `uboot-mmc`,
  `records/imx8mp/common-445c5653/`). Every row `verdict=done`,
  `resets=absent`: GM `594b120e,fc3f002a,6184003f,00258320` (score 42, 33
  ran, 0 failed, GL errors raised 0, 0 incomplete-texture draws; the same
  words as `a8fdc9f0` and `c5f10ea9`), GT `594b010e,ffff0107,ffff0031,00100031`
  (49 of 49 run, case 16 skipped). The stage's first GM run (`-1700`) was cut
  off by a worker restart (`no_record`); the row is GM `-1709`. The per-scene
  record (`tools/board.sh imx8mp gm <GM image> <dir> pictures`, 66 boots,
  every boot `verdict=done`, resumed once after a worker restart,
  `records/imx8mp/gm-445c5653/pictures/glmark2-pages.txt`): 33 scenes with an
  FPS and a picture value, **1932.65 ms/frame summed (3183 at `c5f10ea9`)**.
  The move is in **terrain, 1000 -> 250 ms (1 -> 4 FPS), and refract, 1000
  -> 500 ms (1 -> 2 FPS)**. Shadow stays at 500 ms (2 FPS), and every other
  scene equals the `c5f10ea9` record within one FPS step (the light scenes at
  the panel's 59). The one GL or GC7000 change between the two commits is
  `dc033dc44` (the GL core offers the GC7000's rendered-into RGBA8 chains to
  the back end, #1106). Terrain and refract are the scenes that call
  `glGenerateMipmap` on a render target, so this is the first board reading
  of that change, although the record cannot show that the GPU chain was
  taken (the i.MX8MP has no console). ms is 1000 /
  integer FPS; no `--gm-diff` ran, because the `c5f10ea9` record is not on
  the node that ran this one.
  Pictures (`--gm-pictures ... imx8mp` against the `a8fdc9f0` column): `33
  scenes, match 28, mismatch 5`, none black or absent. Four are probe c of
  animated scenes (buffer map off 72, terrain 56, shadow 24, refract 32). The
  fifth is **`[texture] texture-filter=mipmap`, probe tl `000000` where
  `a8fdc9f0` had `181c18`**, the change that arrived with `0d21ab47`. It was
  bisected on the board at `c5f10ea9` (`a8fdc9f0` and `4ba42a28` give the
  old value; `0d21ab47`, `1fea2e25` and `9e7b809a` the new one). The only
  library change in `0d21ab47` is `ds_cache::resolve_depth`, which this
  scene never runs, so the mechanism is open. dEQP-GLES2 `texture.mipmap.*`
  read 98 pass, 0 fail, 14 quality warnings at `c5f10ea9`. Which picture is
  right is not known (no camera). The `imx8mp` column is now this run's, with
  that scene marked unexplained in the column's comment.
- The i.MX8MP gl_test cell is from `work/egl-double-buffer` (the
  EGL-double-buffered window); its glmark2 read 42 on 2026-10-17 from the code rebased
  onto `f40a2aba0` (#922's carve-out, 0 GL errors), 43 the day before from
  the same code on `0247ac665`, the whole jellyfish on the panel (no band)
  both times; gl_test (before the rebase) 49 of 49 on 7 of 11 boots, the other 4 lost case 17 (3)
  or case 10 (1); main at `0247ac665` the same day: 49 of 49 on 6 of 10
  boots, case 17 failed 3, case 10 failed 3, case 44 once. Case 17 (ctx2, two
  contexts on pbuffers) is nondeterministic on main too (#3 reopened) and not
  this tree's; #5 covers case 10.
- The README glmark2 table's runs: the GM row of the common set on the
  i.MX8MP from main `445c5653` (2026-10-20); the README's AM62P score is the
  run of main `86d0b482` (2026-10-28) until a main commit is measured, and
  the AM62P column below is the run of `b884868c` (2026-11-27, the row
  above); the Pi 4 column is the run of
  main `c4af4917` (2026-10-22, below). Per scene, ms/frame. The AM62P and Pi 4 columns are
  `glmark2-ms.py` / `common-tally.py --gm-table` (from `FrameTime`). The
  i.MX8MP column is 1000 / the integer FPS of its SNVS record, with the FPS
  in brackets. The earlier columns are the AM62P's 468 run of `6a7021ec`
  (this table before) and the Pi 4's 193 run of `445c5653`.

  | Scene | AM62P `b884868c` | AM62P `6a7021ec` | Pi 4 `c4af4917` | Pi 4 `445c5653` | i.MX8MP (FPS) |
  |---|---:|---:|---:|---:|---:|
  | build use-vbo=false | 5.95 | 5.79 | 4.75 | 6.42 | 33.33 (30) |
  | build use-vbo=true | 1.11 | 1.14 | 3.64 | 3.61 | 16.95 (59) |
  | texture nearest | 0.95 | 1.07 | 3.78 | 3.74 | 16.95 (59) |
  | texture linear | 0.97 | 1.08 | 3.72 | 3.70 | 16.95 (59) |
  | texture mipmap | 1.09 | 1.09 | 3.70 | 3.67 | 16.95 (59) |
  | shading gouraud | 1.30 | 1.42 | 3.69 | 3.66 | 16.95 (59) |
  | shading blinn-phong-inf | 1.61 | 1.66 | 4.43 | 4.42 | 16.95 (59) |
  | shading phong | 2.04 | 2.07 | 4.49 | 4.46 | 16.95 (59) |
  | shading cel | 2.40 | 2.42 | 4.43 | 4.43 | 16.95 (59) |
  | bump high-poly | 2.98 | 3.03 | 4.66 | 4.62 | 16.95 (59) |
  | bump normals | 1.17 | 1.19 | 4.42 | 4.42 | 16.95 (59) |
  | bump height | 1.41 | 1.41 | 4.48 | 4.46 | 16.95 (59) |
  | effect2d edge (3x3) | 5.79 | 5.81 | 4.46 | 4.46 | 25.00 (40) |
  | effect2d 5x5 | 8.96 | 8.99 | 4.47 | 4.47 | 35.71 (28) |
  | pulsar | 1.03 | 1.13 | 4.54 | 4.52 | 18.18 (55) |
  | desktop blur | 21.53 | 21.58 | 11.18 | 13.06 | 33.33 (30) |
  | desktop shadow | 6.79 | 6.80 | 6.51 | 6.87 | 33.33 (30) |
  | buffer map | 16.52 | 16.20 | 10.12 | 10.14 | 33.33 (30) |
  | buffer subdata | 11.75 | 11.43 | 8.97 | 10.03 | 33.33 (30) |
  | buffer interleaved map | 14.48 | 14.51 | 8.80 | 8.76 | 33.33 (30) |
  | ideas | 5.87 | 5.60 | 12.40 | 11.85 | 33.33 (30) |
  | jellyfish | 6.29 | 6.30 | 4.50 | 4.50 | 33.33 (30) |
  | **terrain** | **79.90** | **83.06** | 161.79 | 179.26 | 250.00 (4) |
  | **shadow** | **10.56** | **10.62** | 7.34 | 7.32 | 500.00 (2) |
  | **refract** | **34.83** | **35.09** | 17.27 | 18.72 | 500.00 (2) |
  | conditionals 0/0 | 0.90 | 1.06 | 4.37 | 4.36 | 17.54 (57) |
  | conditionals frag 5 | 1.83 | 1.83 | 4.36 | 4.36 | 19.61 (51) |
  | conditionals vtx 5 | 0.92 | 1.06 | 4.36 | 4.36 | 17.54 (57) |
  | function low | 1.25 | 1.27 | 4.36 | 4.37 | 19.61 (51) |
  | function medium | 1.80 | 1.79 | 4.37 | 4.37 | 19.61 (51) |
  | loop fragment-loop=false | 1.36 | 1.35 | 4.37 | 4.37 | 17.54 (57) |
  | loop uniform=false | 1.36 | 1.36 | 4.37 | 4.37 | 19.61 (51) |
  | loop uniform=true | 4.55 | 3.88 | 4.37 | 4.37 | 19.61 (51) |
  | sum | 261.23 | 264.09 | 347.45 | 370.50 | 1932.65 |

- The AM62P row is from `6a7021ec` (2026-11-01, `records/am62p/common-e4819b69/`,
  GM `20261101-1935-GM-4bcd9ff3`, GT `20261101-1943-GT-0225c49e`), built
  as `e4819b69` before the rebase onto main `561bad55` (main's commits
  between change the V3D compiler and back end, the Mali back end and
  tools, docs and gl_test case 217, none of the code these images run): main
  `61ad38a1` plus #42's path B (the mipmap chain's CPU tail, off by default
  since its board run, below), the case 216 kick count and a `pr-session.sh`
  fix; with the tail off its mipmap chain is main's. The GM and GT images of
  `tools/cts/board-stage.sh am62p common`, run by `tools/board.sh am62p run`
  (`uboot-mmc`), one GL client at a time. GM `verdict=done`, resets 0, GL
  errors 0, 0 draws that sampled an incomplete texture. Record words GM
  `594b1201,fc3f01d4,6184003f,00258320` (`86d0b482`'s but the score, 468
  for 467). It is the first AM62P glmark2 row since `ce3354ac` (the HWRT
  second pair), whose row was never updated. Against `86d0b482`: terrain
  90.94 -> 83.06 ms (121 frames, GL time 81.9 ms a frame), refract 37.05 ->
  35.09 ms, shadow 10.63 -> 10.62 ms, ideas 5.77 -> 5.60 ms, desktop blur
  21.31 -> 21.58 ms, the other 28 scenes within 0.15 ms; summed 274.07 ->
  264.09 ms. The backend's exit line: `ds slots peak 5/32, ds bytes peak
  15564800, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth
  sampled from the buffer 2088 (refused 0)`. Pictures against the `am62p`
  column (the `445c5653` run's): `33 scenes, match 28, mismatch 5`, each one
  probe of an animated scene — desktop blur tr off 63, buffer map c off 18,
  buffer interleaved map c off 12, terrain c off 10 (mean 119 129 44, the
  column's 120 129 44), refract c off 49; every still probe of every scene
  matches, shadow a match (probes c `a0a0a0`, bl `4d4d4d`, br `4c4c4c`,
  mean 34), none black. gl_test 49 of 50 as at `86d0b482`: case 20 `etc`
  fails its first check alone — `3 compressed formats` wanted, 5 seen. The
  gl_test image reports ES 3.0 (`driver/samples/zephyr/gl_test/prj.conf
  CONFIG_YAKOGL_REPORT_ES2=n`) and an ES 3.0 report on the PowerVR stores
  the sRGB ETC2 pair too (`src/gl/texture.rs` `stored_compressed_formats`),
  the list `tests/es3_caps.rs` `known_gaps` states as intended; the
  expectation in `driver/tools/pvrlab/gl_test.c` is what is stale, not the
  back end. Case 215 `shadowmap` ran on its own at `c999f2f7`
  (`records/am62p/shadowmap-c999f2f7/`, PASS, 27.75 ms a frame).
- AM62P #42 path B (`docs/notes/am62p-pvr-mipmap-kicks.md`: the GPU draws
  level 1 and the levels over 64x64 texels, waits for them, and the GL core
  filters the rest with the GPU's sample), 2026-11-01, standard images of
  `tools/cts/pr-session.sh --knob off`, one U-Boot one-shot boot each.
  gl_test case 216 `mipchains` (terrain's four chains a frame, 20 frames):
  main `61ad38a1` plus the kick count 46.15 ms a frame, 43.5 Mpx/s, 40
  kicks a frame, GPU TA|3D 7.75 ms (`records/am62p/mipchains-42/`, run
  `20261101-1810-pr-mip216-before-gltest-53f60fa3`); with path B on 82.95
  ms, 24.2 Mpx/s, 15 kicks, TA|3D 7.00 ms (run
  `20261101-1839-pr-mip216-after-gltest-4352c07f`); the four quadrant
  probes the same in both (PASS; the case has no record, `record=absent`).
  glmark2 with path B on (run `20261101-1917-pr-tail-on-glmark2-fd1287ab`):
  467, 33 scenes, 0 failed, 0 GL errors, terrain 123.8 ms a frame (81
  frames), refract 42.8 ms, summed 312.86 ms; terrain's mean 119 129 44,
  the same as with the tail off, its probes moved with the animation. The
  kicks fell as predicted and every chain-heavy scene got slower: the wait
  for the chain's kicks and the CPU tail's uncached reads (the note). So
  the tail is off by default (`Backend::mip_cpu_tail`), and this row runs
  every level on the GPU.
- The Pi 4 row's run is from main `0ee17984` (2026-11-26,
  `records/pi4/20261126-2107-glmark2-0ee17984/`): score 195, 33 scenes, 0
  failed, 0 unsupported, 0 GL errors, 0 out-of-memory scenes, GM
  `verdict=done`, resets 0; terrain 34.79 ms a frame, shadow 7.37 ms, refract
  17.28 ms. The text below is the earlier `c4af4917` run (per-scene ms
  table, frame dumps), kept for the per-scene comparisons.
- The Pi 4 row is from main `c4af4917` (2026-10-22,
  `records/pi4/20261022-0308-glmark2-c4af4917/`, GM run
  `20261022-0308-GM-2e41f5e9`): the GM image of `cts-common.sh pi4 build`
  (the sample's `rpi_4b.conf`: `CONFIG_YAKOGL_V3D_TFU=y`, 96 MiB
  carve-out), one tryboot with the lab's 17-field `hdmi_timings`, window
  800x600, EGL double buffer, one GL client on the board. The image was
  staged and the console read by hand, the same steps as `board.sh pi4 run`
  (the session could not hand `board.sh` its console and panel settings);
  `board.sh pi4 tally` recomputes the verdict from the run's files: `rc=0
  verdict=done boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00c3,6184003f,00258320`.
  GT was not rerun (12 of 12 at `445c5653`). **Score 195** (193 at
  `445c5653` and `dcbfb30b`). 0 GL errors, 0 refused draws, 0
  incomplete-texture draws, 0 GPU resets. Against `445c5653`: terrain
  179.26 -> 161.79 ms (-9.7 %; GL time 173.9 -> 156.1 ms, its uniforms step
  7.8 ms -> 9 us, no `fs uniform[` line printed), refract 18.72 -> 17.27 ms
  (-7.7 %; GL time 11.59 -> 1.81 ms, swap 7.17 -> 15.42 ms: the wait moved
  to the swap and the frame is now its jobs' GPU time, 16.8 ms at frame 10),
  shadow 7.32 -> 7.34 ms (its jobs take 7.2 ms of GPU), build use-vbo=false
  6.42 -> 4.75, desktop blur 13.06 -> 11.18, buffer subdata 10.03 -> 8.97,
  desktop shadow 6.87 -> 6.51, ideas 11.85 -> 12.40 (+4.6 %, one run; 11.34
  to 12.04 before); every other scene within 1.1 %. Summed 370.50 -> 347.45
  ms. Carve-out high-water 69,092,096 of 100,134,912 bytes, in refract
  (76,772,096 at `dcbfb30b`: the deferred R32F depth storage, 7,680,000
  bytes). Terrain: 9.0 jobs a frame (560 over 62), each frame's swap waits
  (`end waited for in 62 of 62`); 3 TFU chains a frame, all queued behind a
  job, 0 waited; the GPU work of frame 10 is 29.1 ms (8 jobs, 4 TFU jobs
  1.8 ms), so about 130 ms of the 161.8 ms is CPU time outside the timed
  draw steps (sum 0.17 ms) (#1209). Pictures: none black, none absent; 31 of
  33 match the `pi4` column (desktop blur probe tr off 63, jellyfish probe c
  off 33, both animated).
- AM62P glmark2 shadow and refract (353 and 375 ms a frame at `445c5653`, #40, #1006) were the CPU resolve of the 1600x1200 depth texture every frame (`docs/notes/pvr-depth-sample.md`): with the TPU sampling the depth buffer (main `86d0b482`, 2026-10-28) shadow is 10.63 ms (33x) and refract 37.05 ms (10.1x); terrain stays slow (90.9 ms then, 83.1 ms at `6a7021ec`, the row above; CPU GL time). gl_test case 215 `shadowmap` (the scene's two passes a frame on a 1600x1200 depth texture, 20 frames) read on the board 355.20 ms a frame (5.4 Mpx/s) from main `c5dcf5e8` plus the case alone (`records/am62p/shadowmap-base/`), 27.75 ms (69.1 Mpx/s) from `c999f2f7` (`records/am62p/shadowmap-c999f2f7/`), the GPU's busy time 6.35 and 6.37 ms of it (TA|3D), the four picture points equal in both, `depth sampled from the buffer 20 (refused 0)` in the second. The `bc43ea09` image includes the PowerVR `glGenerateMipmap` on the GPU (`d3b8d4b2`). Before it, at `ab43a20c` (`records/am62p/gm-kt-e9d63d06`), terrain took 1,466.6 ms a frame and refract 2,041.9 ms, all CPU time.
- AM62P pictures by eye (the 33 scenes of GM `bc43ea09` `-1739`, the column
  `am62p` until `445c5653`, whose run now gives it and matches it in 29 of
  33 scenes, the 4 others being animated probe c values). Looked at on
  the AM62P panel through the farm camera while the GM
  image ran, in sequence: build (horse), texture (cube), shading (horse, then
  cat; gouraud blue, cel with the green rim), bump (moon, three variants),
  effect2d (edge map, then the white blur), pulsar (coloured quads), desktop
  (windows with penguins), buffer (wave), terrain (green hills), shadow (horse
  with its shadow on the floor), refract (bunny); the shader scenes
  (conditionals, function, loop) showed the rotating plane. The camera's
  exposure saturates bright scenes (66 ms shutter, locked), so colour and
  shading of the shader scenes, desktop and terrain were judged from the probes
  (none black, means 54 to 56 on the shader scenes), not by eye. Ideas and
  jellyfish were not identified with certainty in a frame (a sphere over a plane
  was seen between buffer and terrain), so those two are by value only.
  Verdict lines of the tally against the independent `imx8mp` column (a different
  GPU; tolerance 8): `33 scenes, match 23, mismatch 10`; the ten are animated
  scenes whose last frame is at another time on each board (texture nearest probe
  c off 13, pulsar br 9, desktop shadow tr 128, buffer c 28 / 40 / 68, jellyfish c
  48, terrain c 15, shadow c 28, refract c 146) (none is a static scene). The earlier
  run of the same image (`-1731`) against the `am62p` column: `33 scenes, match
  29, mismatch 4` (desktop blur bl 246, buffer c 24 / 36 / 36, all animated). The
  `[conditionals] vertex-steps=5` scene that was unexplained in an earlier
  session now matches the `imx8mp` column (tr `fdfdfd`), so that earlier black tr
  was the plane's position at the last frame, not a wrong picture. The tally's
  `--gm-pictures ... am62p` reads `33 scenes, match 33`; that is the column
  against the run it was made from, not a check.
- i.MX8MP glmark2 GL errors (#814): the cause is the GC7000's 64 MiB GPU
  carve-out, from which every GC allocation (the board layer's 800x600 window
  and 1280x800 screen copy included) is taken. A diagnostic run from branch
  `b421b447` (main `ab43a20c` plus the 240 MiB carve-out of the glmark2
  image's overlay and the first-GL-errors instrumentation), `board-stage.sh
  imx8mp common` twice, read GM `594b120e fc3f002a 6184003f 00258320`: score
  42, 33 ran, 0 failed, **0 GL errors**, in both runs; GT 48 of 49 (case 44, #6) then 49 of 49. The glmark2 cell above is
  now a run from main (`bebce725`, GL errors raised 0 in all three arms).

## Mali: NanoPC-T6 (RK3588, Valhall v10, panthor), dEQP-GLES2 (stage 5)

The whole tree at origin/main `8ff01055` (2026-11-24, started
2026-11-23T16:39Z; four slices in one boot): `tools/cts/mali-deqp-run.sh`
over `tools/cts/mali-gles2-tree.txt` on the board's own Armbian (kernel
6.18.55-current-rockchip64, panthor) with the `tools/mali/panthor-gles` pair
(issue #20). Causes: `docs/es2-cts-failures.md` section M.

| Slices (`tools/cts/log/`) | Main | Cases | Pass | Fail | NotSupported | ResourceError | QualityWarning | Lost | Kernel lines / resets |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `2026-11-24-t6-gles2-S1-8ff01055` (rows 1-24) | `8ff01055` | 5,141 | 3,882 | 1,222 | 34 | 0 | 3 | 0 | 0 / 0 |
| `2026-11-24-t6-gles2-S2-8ff01055` (rows 25-38) | `8ff01055` | 4,872 | 3,638 | 1,234 | 0 | 0 | 0 | 0 | 0 / 0 |
| `2026-11-24-t6-gles2-S3-8ff01055` (rows 39-68) | `8ff01055` | 4,477 | 1,486 | 2,551 | 440 | 0 | 0 | 0 | 0 / 0 |
| `2026-11-24-t6-gles2-S4-8ff01055` (rows 69-76) | `8ff01055` | 2,675 | 1,944 | 699 | 32 | 0 | 0 | 0 | 0 / 0 |
| **whole list** | `8ff01055` | **17,165** | **10,950** | **5,706** | **506** | **0** | **3** | **0** | **0 / 0** |

- All 76 chunks ended `done`: no crash, hang or GPU fault (`gpu_faults=0`,
  `job_timeouts=0` in every exit line), ssh answered after every chunk, and
  the boot id is the same before and after every slice.
  `mali-deqp-tally.py --check-cover` exits 0.
- Against the tree before (`37305608` of 2026-11-15 with 25 rows rerun at
  `a2482523` on 2026-11-21: 7,353 Pass, 8,836 Fail, 973 NotSupported, 3
  QualityWarning), case by case: 3,597 cases newly pass (3,374 from Fail, 223
  from NotSupported) and no case that passed fails. 244 refused loop and
  return cases moved from NotSupported to Fail (section M.2).
- Not Pass, 6,215: 5,829 cases have a compile or link refusal of the online
  compiler in their own log (Fail 5,357, NotSupported 472), listed by refusal
  text in section M's block (issue #11251). Of the 386 without one: 299 wrong
  pixels of shaders with a bool or bvec value that were refused before (issue
  #11306); 17 cases whose smallest vertex shader does not compile
  (`negative_api` 8, `state_query` 7, `shader_api.compile_link` 2; issue
  #11328); 10 `shaders.random` links refused with a text the record misses
  (issue #11309); 8 `uniform_api` draws refused (issue #11308); 7
  `attribute_location.bind_aliasing.max_inactive_*` links (issue #11307); 3
  wrong pixels of `texture.vertex.cube` and `texturecubelod` 1 (issue
  #7489); 4 of `fbo.render.recreate_colorbuffer.rebind_*` (issue #11329);
  the accepted 34 NotSupported and 3 QualityWarning of
  `docs/es2-cts-failures.md` section C.
- Against the first tree (2026-11-12/13, seven slices from four commits,
  5,260 Pass): 5,700 cases newly pass and 10 that passed do not (7 with wrong
  pixels, 3 refused; section M.2).
- The hang-risk loops (`docs/notes/mali-gles2-forecast.md` section 3, row
  `T6S3R08`, 208 cases): the row's exit line reads `draws=3 refused=205`,
  with no GPU fault and no job timeout.

## Mali: NanoPC-T6 (RK3588, Valhall v10, panthor), gl_test sweep

`panthor-gltest --sweep` on the board's own Linux (panthor, not Zephyr), the
newest record: `tools/cts/log/2026-11-t6-sweep-1a22bd38/` (2026-11-12).
Code: main `1a22bd38e`, cross-built and run by
`tools/mali/panthor/run-on-board.sh` from a detached checkout
(`yakogl-build=v0.1.0-1005-g1a22bd38e`).

| Runs | Cases | PASS | REFUSED | NO-CASE | SKIP | FAIL | FAULT | Kernel messages |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| sweep 1 and 2, equal (the 256 verdict lines are identical) | 256 | **165** | 6 | 73 | 9 | 3 | 0 | 0 |

- The PASS set is the previous record's 161 (`2026-11-t6-sweep336`, main
  `0decb5f7`) plus 4: 218 shadowcmp (was FAIL), 221 instmix (was REFUSED
  compile), 224 and 225 (new cases). Every earlier PASS set is a subset of
  this one (`tools/mali/sweep_passsets.py --delta tools/cts/log`: exit 0).
- FAIL, 3 lines: `verdict case 206 es3levels: FAIL rc -1, first bad check 2
  got 0x04602020 want 0x04602090` (3D levels 1 and 2 read level 0, #4350);
  228 negapi_readpix_fmt (`first bad check -1`: integer textures and
  multisample renderbuffers give GL error 0x502 on this back end, #4496);
  229 tf_deleted_output (`first bad check -1`: the buffer re-created under a
  deleted name is written by the capture, #4496 and #3889).
- REFUSED, 6 lines: 77 transc (compile: fragment arithmetic, #33), 106 mrt3
  (draw: several colour targets without a whole colour clear, #33), 149
  vsunits (draw: a vertex shader that reads more than one texture, #32), 163
  drawbuf0 (draw: first draw buffer GL_NONE, #33), 226 and 227 (compile: a
  fragment shader that mixes highp and mediump float values, #4496).
- Cases 223 to 229 are new in gl_test since the previous record: 223 SKIP,
  224 and 225 PASS, 226 to 229 as above.

### Mali: NanoPC-T6 glmark2-es2 (stage 2 criterion)

Main `a57d8104`, 2026-11-11, the board's own Armbian trixie (kernel
6.18.55-current-rockchip64, panthor 1.5.0): `tools/cts/mali-glmark2-session.sh`
(`tools/cts/mali-glmark2-run.sh` between two `tools/cts/mali-board-state.sh`
snapshots) over the `tools/cts/mali-glmark2-build.sh` tree (`dev=no`, glmark2
`22c527cb` with `mali-glmark2-pbuffer.patch`, the `tools/mali/panthor-gles`
pair; every process's `yakogl-mali: loaded` line names the staged
libGLESv2.so.2, `build=a57d8104`). The same 33 outcomes as the first record
(main `da65355e`, 2026-11-10). Board state, before against after: `/boot`
unchanged (418 files), loaded modules unchanged (94), U-Boot env not compared
(the board has no `fw_printenv`), boot_id unchanged, the board reachable over
ssh after the session. One glmark2-es2 process a scene, 800x600
on an EGL pbuffer, 180 s bound, the 33 default scenes in order. Tallied by
`tools/cts/glmark2-mali-tally.py` (its verdicts agree with the runner's).

| Scenes | ok | refused at compile | crash | GL error lines | out of GPU memory | panthor kernel lines | boot_id |
|---:|---:|---:|---:|---:|---:|---:|---|
| 33 of 33 ran | **1** | 31 | 1 | 80 | 0 | 0 | unchanged |

- The outcome is the host forecast's scene for scene
  (`docs/notes/mali-glmark2-forecast.md`, section 1): the one clean scene is
  `desktop:windows=4:effect=shadow`, 0.96 ms a frame (1042 FPS), 270,819
  draws, `refused=0`, picture in the `mali` column of
  `tools/cts/glmark2-pictures.txt` (its frame looked at, four Tux windows
  with shadows over the Linaro background; the probes c, tl, tr, br and the
  mean agree with the AM62P column, probe bl is a moving window's edge). In
  this run the scene's own value differs from the column at probe tr only
  (`959595` against `c0c0c0`, a moving window's shadow at the last frame); a
  second process of the same build with `GLMARK2_FB=1` gave the column's
  probes c, tl, tr, br and mean, and its frame, decoded by
  `tools/cts/glmark2-fb.py` (600 of 600 rows, crc32 agrees), is the same
  desktop picture.
- The 31 refused scenes stop at the online compiler's first refusal, every
  one a plan #309 cause (#33): 18 scenes `VS: a constant product in a shape
  Mesa's algebraic rules move or fold` (build x2, texture x3, shading x4, bump x3,
  pulsar, buffer x3, shadow, refract), 8 `VS: arithmetic other than +, -, *
  and a dot or matrix product` (conditionals x3, function x2, loop x3), 2
  `FS: a constant operation on or to a value that is not a finite normal
  float` (effect2d 3x3, desktop blur), 1 `FS: a shader with more than 32
  local variables` (effect2d 5x5), 1 `VS: a fused multiply-add other than a
  matrix product's` (ideas), 1 `FS: a gl_FragColor lane other than the
  varying's own lane or a constant` (jellyfish). 27 of them print `Set up
  failed` and draw nothing; desktop blur and the three buffer scenes run on
  without their program (16 GL error lines each: `0x501` in
  `glGetAttribLocation`/`glGetUniformLocation`, `0x502` at the draw, what
  ES 2.0 asks for after a failed link) and their picture values (blur drawn
  without its blur pass; the buffer scenes all black) are no reference.
- terrain: `glmark2-es2-mali` aborts (SIGABRT, rc 134) in libstdc++'s
  `std::vector<int>::operator[]` assertion from `Mesh::render_vbo` after 8 of
  its 9 programs are refused (16 GL error lines before it): glmark2 indexes
  with an unlinked program's -1 attribute location. A consequence of the
  refusals, in glmark2 (the forecast's SIGSEGV; Debian trixie's g++ 14
  enables the assertion), not a YakoGL crash; no panthor line, no exit line.
  The runner's probe after it (`build:use-vbo=false`) passed and the run
  went on; the board answered with the same boot_id throughout.
- `D-DEPTHONLY` (shadow's depth-only framebuffer) and `D-NPOTMIP` (refract)
  were not reached: both scenes stop at the compile refusal first.
- The first session of the same build (17:00 UTC) gave the same 33 outcomes;
  it found two defects of the tools, fixed before this record and pinned by
  their self-tests: the runner judged the clean scene `failed-scene` because
  the back end's stdout log splits glmark2's result line from its header,
  and the tally refused the runner's directory because the `-b` scene text
  keeps upstream's option order (`pulsar:quads=5:texture=false:light=false`)
  while the info string sorts it. One scene of that session lost its kernel
  lines to a single failed `dmesg` read (now retried once); this record has
  them for every scene.

Per scene (ms a frame is glmark2's FrameTime; a refused scene has none;
picture against the `mali` column):

| # | Scene | ms/frame | FPS | Verdict | Picture | panthor lines |
| ---: | --- | ---: | ---: | --- | --- | ---: |
| 1 | `[build] use-vbo=false` | - | - | refused: VS constant product | absent | 0 |
| 2 | `[build] use-vbo=true` | - | - | refused: VS constant product | absent | 0 |
| 3 | `[texture] texture-filter=nearest` | - | - | refused: VS constant product | absent | 0 |
| 4 | `[texture] texture-filter=linear` | - | - | refused: VS constant product | absent | 0 |
| 5 | `[texture] texture-filter=mipmap` | - | - | refused: VS constant product | absent | 0 |
| 6 | `[shading] shading=gouraud` | - | - | refused: VS constant product | absent | 0 |
| 7 | `[shading] shading=blinn-phong-inf` | - | - | refused: VS constant product | absent | 0 |
| 8 | `[shading] shading=phong` | - | - | refused: VS constant product | absent | 0 |
| 9 | `[shading] shading=cel` | - | - | refused: VS constant product | absent | 0 |
| 10 | `[bump] bump-render=high-poly` | - | - | refused: VS constant product | absent | 0 |
| 11 | `[bump] bump-render=normals` | - | - | refused: VS constant product | absent | 0 |
| 12 | `[bump] bump-render=height` | - | - | refused: VS constant product | absent | 0 |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | - | - | refused: FS constant on a non-finite float | absent | 0 |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | - | - | refused: FS more than 32 locals | absent | 0 |
| 15 | `[pulsar] light=false:quads=5:texture=false` | - | - | refused: VS constant product | absent | 0 |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 1.15 | 869 | refused: FS constant on a non-finite float (runs on, 16 GL errors) | no reference | 0 |
| 17 | `[desktop] effect=shadow:windows=4` | 0.96 | 1042 | **ok** | match | 0 |
| 18 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 0.71 | 1416 | refused: VS constant product (runs on, 16 GL errors) | no reference (black) | 0 |
| 19 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 0.69 | 1453 | refused: VS constant product (runs on, 16 GL errors) | no reference (black) | 0 |
| 20 | `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 0.36 | 2801 | refused: VS constant product (runs on, 16 GL errors) | no reference (black) | 0 |
| 21 | `[ideas] speed=duration` | - | - | refused: VS fused multiply-add | absent | 0 |
| 22 | `[jellyfish] <default>` | - | - | refused: FS gl_FragColor lane | absent | 0 |
| 23 | `[terrain] <default>` | - | - | crash: glmark2 aborts after its refusals (16 GL errors) | absent | 0 |
| 24 | `[shadow] <default>` | - | - | refused: VS constant product | absent | 0 |
| 25 | `[refract] <default>` | - | - | refused: VS constant product | absent | 0 |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | - | - | refused: VS arithmetic | absent | 0 |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | - | - | refused: VS arithmetic | absent | 0 |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | - | - | refused: VS arithmetic | absent | 0 |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | - | - | refused: VS arithmetic | absent | 0 |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | - | - | refused: VS arithmetic | absent | 0 |
| 31 | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | - | - | refused: VS arithmetic | absent | 0 |
| 32 | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | - | - | refused: VS arithmetic | absent | 0 |
| 33 | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | - | - | refused: VS arithmetic | absent | 0 |

## Mali: Verdin iMX95 on Zephyr (started by U-Boot)

The Toradex Verdin iMX95 (i.MX 95, Mali-G310; module 0089, 8 GB, V1.1A) on
the Mallow carrier, first session, 2026-11-25. Each image was staged by the
module's Linux as a file on the eMMC's root file system, loaded by the
module's own U-Boot at its prompt (`ext4load mmc 0:2 0xd0000000 <file>`,
the md5 of the loaded bytes compared with the host's) and entered with
`dcache off; icache flush; go 0xd0000000`, a person's session on the UART_3
console (Mallow X11): the U-Boot route of `docs/standalone-boot.md`, typed by
hand, not through `tools/board.sh imx95` and not from the boot command. The
module ran Toradex's Reference Multimedia Image 7.8.0 (U-Boot
2024.04-7.8.0+git.b7c747d8c084, System Manager build 574, commit cc7a8d2d);
nothing in the boot partitions was changed. The images are those of
`tools/probes/verdin_imx95/` and `driver/samples/zephyr/gl_test`
(`-DYAKOGL_WERROR=ON`, display off), built from main `bd6cd44938a7`
(`v0.1.0-3407-gbd6cd44938a7`) with the pinned `MALI_CSFFW`. All five runs
ended by themselves and the board came back to its Linux login each time.
The first five rows do not use the display (the 10.1" LVDS panel on X12). The
next three rows use it: the probe `imx95_lvds_ids` of the display session of
2026-11-27 (image built from main `472630df`), then the triangle and gl_test
with the panel: their console verdicts are board check 6's (images built
from main `c71bf452d`, which contains the `FGSTCTRL.Force_Disable` stop of
the FrameGen0 down, `2c46ac282`; Linux writes no FGSLR token at the
disable; started through the U-Boot prompt route of
`docs/standalone-boot.md` as above), and their image sha256s, times, record
and camera findings are the rerun of 2026-12-06 (images built from main
`c9cd9fdd`, which has the same stop, started by the eMMC one-shot hook
`yako_once`; its console was not captured). The
last row is the one-shot of 2026-11-28 (main `92344e4d`).

| Step | Image | Result | Image sha256 | Run | Record |
|---|---|---|---|---|---|
| WDOG3 resets the board | `imx95_wdog` | **PASS**: found `CS 0x00002900 TOVAL 0x00000400 (stopped)`, armed `rc 0 CS 0x000035e3 TOVAL 0x00001d4c timeout 60000 ms`; alive lines to 50 s, then U-Boot SPL's banner; U-Boot reports `LM Boot reason: fccu, origin: -1, errid: 19` | `c290dd1f6eb13d28` | 2026-11-25 01:24 JST | `records/verdin-imx95/20261125-0124-imx95_wdog-c290dd1f` |
| What the System Manager tells the A55 agent (read only) | `imx95_scmi` | **PASS**: `imx95_scmi: PASS 146 facts, 2 answered with a status, 0 broken`; `imx95_scmi/check.sh`: `24 expected, 24 match, 0 differ, 0 missing; verdict PASS`; agent `2 AP-NS`, vendor `NXP` `IMX`, implementation `0x0000023e`; the GPU, display and camera domains off at entry; the PSCI reset at the end returns to U-Boot (`LM Boot reason: sw`) | `aa8869715ea2774a` | 2026-11-25 01:26 JST | `records/verdin-imx95/20261125-0126-imx95_scmi-aa886971` |
| The GPU's identity after our power-on over SCMI | `imx95_ident` | **PASS**: `imx95_ident: PASS GPU_ID 0xac740001, SHADER_PRESENT 0x00000001, 1 of 9 mock.rs words differ` (the assumed `SHADER_PRESENT` was 0x3; `L2_FEATURES 0x07110306`, `TILER_FEATURES 0x00000809`, `MMU_FEATURES 0x00002830`, `AS_PRESENT 0xff`, `CORE_FEATURES 0x1`, `COHERENCY_FEATURES 0x0`); domain 14 on at perf level 2 (800 MHz), off again at the end | `9734aab313e3dcba` | 2026-11-25 01:27 JST | `records/verdin-imx95/20261125-0127-imx95_ident-9734aab3` |
| The CSF firmware boots from our side | `imx95_fw` | **PASS**: `imx95_fw: PASS GLB 1.5.0, 8 groups, CS features 0x0007085f, suspend 21120/21120`; `MCU_STATUS 0 before, 1 after, booted in 21 us`; the file is the T6's (sha256 `a27847ea…405b`) | `3b1c3a4f1c9fb6a9` | 2026-11-25 01:29 JST | `records/verdin-imx95/20261125-0129-imx95_fw-3b1c3a4f` |
| gl_test, the regression set, on the GL back end over our kernel side (read-back) | `gl_test` | **50 of 50 cases pass**: `gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; ...; 0 skipped ...); precompiled hits 0, compiler runs 529`, `gl_test: PASS`, `yk-record: 594b0201 00000001 00000000 00000000`; 166 kicks, 0 restarts, 0 tiler OOMs; `run over: PSCI SYSTEM_RESET at 15677 ms` | `7b3fd24ec664bd07` | 2026-11-25 01:35 JST | `records/verdin-imx95/20261125-0135-gl_test-7b3fd24e` |
| The X12 LVDS path at reset (read only, DISPLAY on and off) | `imx95_lvds_ids` | **PASS**: `imx95_lvds_ids: PASS lvds csr 0x00000000 0x00000000 0x00000000 0x00000000, dpu id 0x21260400 (the dump's), LDB PLL and TPM5 permitted`; clocks 37/38/80/154 permissions 0xe0000000, 75 none; DISPLAY off at entry; display CSR +0x14/+0x18 reset values, +0x1C 0 (Linux writes 0x33); burst words 0x7fe00204 at reset; U2 (display clocks), U23, U26, U27 answered; U19 not used on X12 | `079c50c9ba66c113` | 2026-11-27 18:01 JST | `records/verdin-imx95/20261127-1801-imx95_lvds_ids-472630df` |
| First triangle on the X12 LVDS panel, display down with FGSTCTRL Force_Disable | `examples/triangle` (`DISPLAY_X12_LVDS=y`) | **Camera: the triangle on the panel** (main `c9cd9fdd`, 2026-12-06, item vi95-panel-fill2, started by the eMMC one-shot hook `yako_once`): the triangle fills most of the panel, a smooth red/green/blue gradient on the grey clear colour, no tearing or stripes, on the picture of 09:36 JST (`triangle-0936-camera.jpg`); the board was back in its Linux at 09:37:41. **Console not captured in this run**: the serial bridge forwarded nothing from the board (0 bytes; a marker written from the board's Linux to its console UART did not arrive either, while the board's LPUART counted its output and received a key typed into the bridge), so this run has no `triangle:` verdict line and no `display down` value. The console verdict is board check 6's (main `c71bf452d`, 2026-12-02, item vi95-panel-check6; its record is not on the rerun's machine): `triangle: PASS`, the down stops FrameGen0 with `FGSTCTRL.Force_Disable` (with `FGENABLE` = 0), then gates the LDB clocks and turns the power off: `display down: 0`, after `board: holding 60 s, then the reset`; check 6's camera showed the panel dark after the down. | `7619e6c9dd07b7e3` (c9cd9fdd, the staged file, equal to a rebuild from c9cd9fdd) | 2026-12-06 09:36 JST | `records/verdin-imx95/20261206-0935-panel-c9cd9fdd` |
| gl_test with the panel lit, display down with FGSTCTRL Force_Disable | `gl_test` (`CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y`) | **Camera: gl_test's frame on the panel** (main `c9cd9fdd`, 2026-12-06, item vi95-panel-fill2, eMMC one-shot hook): three wide vertical bars, blue, cyan-green and pink, with dark gaps, on the pictures of 09:40 and 09:41 JST (`gltest-0940-camera.jpg`, `gltest-0941-camera.jpg`; the first overexposed while the camera's exposure settled), the board's Linux back at 09:41:59. **Console not captured in this run** (the serial bridge forwarded nothing from the board, as in the triangle row): no N/50 count and no `display down` value from this run. Board check 6's console (main `c71bf452d`, 2026-12-02, item vi95-panel-check6; its record is not on the rerun's machine): `gl_test: PASS` with the panel lit, `display down: 0` (the down is the triangle's: Force_Disable stops FrameGen0); gl_test holds the panel 30 s and then 0 s before the reset. gl_test's N/50 with the panel on was not measured at `c71bf452d` or `c9cd9fdd` (the display session at `472630df`, 2026-11-27, counted 50 of 50 twice with the panel on; the read-back run above, display off, is 50 of 50). | `3305f2f370674153` (c9cd9fdd, the staged file, equal to a rebuild from c9cd9fdd) | 2026-12-06 09:40 JST | `records/verdin-imx95/20261206-0935-panel-c9cd9fdd` |
| gl_test, one-shot from the eMMC root file system (read-back; `tools/board.sh imx95` refused, so typed by hand at the U-Boot prompt through the installed hook: `setenv yako_file /var/yakogl/<f>; run yako_mmc`, mmc 0:2, no saveenv), then the BBM record read back by a Zephyr reader image | `gl_test` (main `92344e4d`) | **50 of 50 cases pass**, `yk-record: 594b0201 00000001 00000000 00000000`, `run over: PSCI SYSTEM_RESET at 15513 ms`. The BBM GPR4..7 were cleared to 0 first (`imx95_bbm_clear: PASS`); after gl_test's PSCI reset `imx95_bbm_read: PASS record 594b0201 00000001 00000000 00000000`, equal to the console line (`yakogl-tools record --line`: `class=verdict kind=2 name=APP status=pass resets=absent`); the zeros also survived a Linux boot and reboot. The WDOG3 reset was not measured. `imx95_lvds_ids` after the one-shots: PASS. `tools/board.sh imx95 run` (`BOARD_BOOT=uboot-mmc`) refused with rc 3 before any change (`does not answer (ssh key login and sudo -n)`: the image has root and no sudo); its `uboot-mmc` route is on main since `7e77c5cb9` but has not run on the board yet (the board is off the farm, 2026-12-01). bootcmd, `fw_printenv` sha256 and both boot partitions' sha256 unchanged before and after | `b7e059e9…bcf` | 2026-11-28 00:15 JST | `records/verdin-imx95/20261128-0015-oneshot-92344e4d` |

What these runs do not show:

- The WDOG3 reset's effect on the BBM record is not measured (the PSCI reset
  and a Linux reboot are, in the one-shot row). Linux cannot read the record
  (no SCMI raw interface); the reader is a Zephyr image typed the same way.
- `tools/board.sh imx95` has not run an image: it refused (rc 3, no sudo on
  this image). The one-shot above was the hook's `yako_mmc` typed at the
  prompt; the dEQP-GLES2 tree and the Slint cluster below were started from
  U-Boot's boot command through the same installed hook's `yako_once`, armed
  by hand over ssh without the runner. The direct route has not been tried.
- The X12 panel shows our picture (the triangle and gl_test's colour bars,
  camera-confirmed) and the display down works: at `c71bf452d` it returns 0,
  FrameGen0 stopped by `FGSTCTRL.Force_Disable` with `FGENABLE` = 0, and the
  camera shows the panel dark after the down. The rerun at `c9cd9fdd`
  (2026-12-06) confirmed both pictures by camera but captured no console,
  so gl_test's N/50 with the panel on is not measured after `472630df`.
  The earlier -116 (main `14707e7e`) was history.

### Mali: Verdin iMX95 glmark2-es2 (800x600 on the X12 panel)

glmark2-es2 (`driver/samples/zephyr/glmark2`, `verdin_imx95/mimx9596/a55`, its
`boards/verdin_imx95_mimx9596_a55.conf`, the panel on) from main `45cc999e`,
2026-12-03 23:48 JST (glmark2 upstream `22c527cb`, CSF firmware sha256
`a27847ea11f8efb3`), no source or conf change. Each image was staged on the
eMMC's root file system (sha256 checked on the board after dropping the page
cache) and started by U-Boot through the one-shot hook (`fw_setenv yako_file
…; fw_setenv yako_once 1`, `yako_src=mmc`: `ext4load mmc 0:2` and `go`), as
the dEQP rows below document; `bootcmd` and the boot partitions were not
written, and after the runs `yako_once` is empty and `yako_file` is back to
`row.bin`. `tools/board.sh` did not drive the runs. Run 1 used the default 33
entries (image sha256
`954dcaeed17865f228623fc3fab9ab10ed79991ce16c2e069d348fbaacad0ceb`). Run 2
used the default list without terrain, set at build time by
`CONFIG_GLMARK2_ARGS` in an extra conf file outside the tree (`-DEXTRA_CONF_FILE`,
copied into the record; image sha256
`6d614d76efb49b53eecd7fc02264bed1414b4929ff1c704df02e9a70e6d79965`).

**Score 46**, from run 2, and it covers **32 scenes, not 33**: 27 ran, 5
failed (refused at glCompileShader), 0 unsupported, 0 GPU resets, 0 GL errors
recorded, 0 draws refused. The console then printed `glmark2: FAIL rc=-5`
(the failed scenes), `verdin_imx95: display down: 0 after 0 flip(s)` after
`FrameGen0 stopped after 10400 us (105 polls): FGENSTS 0`, then `board: run
over: PSCI SYSTEM_RESET at 316462 ms` (316 s of the image's 1200 s). Against
the run at main `e9ba85af` (2026-12-02, score 45, 26 ran and 6 refused):
jellyfish now runs (51 FPS) and shadow runs at 48 FPS instead of 3 (the slow
`textures` step of #23453 is gone: 27 us a frame), both from the shared Mali
compiler and back-end work since then. The five refusals are phong, cel, bump
height, ideas and refract. Scenes 1-22 gave the same figures in both runs.

Terrain is left out of the total because it still has no end line (run 1):
three of its fragment shaders are refused at glCompileShader, glmark2 raises
16 GL errors 0x501 in glGetAttribLocation/glGetUniformLocation, then takes a
NULL data abort (FAR 0) in `Mesh::render_vbo` (mesh.cpp:575, called from
terrain-renderer.cpp:54; addr2line on the image's `zephyr.elf`),
`ZEPHYR FATAL ERROR 0: CPU exception on CPU 0`, the image halts and WDOG3
resets the board (U-Boot: `LM Boot reason: fccu`); Linux came back. The
default 33-scene list therefore never prints a score. The NanoPC-T6's Linux
run aborts in terrain the same way.

The light scenes stay capped at 51 FPS (about 19.6 ms a frame, the panel's
flip rate): the score is limited by the display, not the GPU. The camera (28
pictures, judged by eye) has at least one picture of every scene that draws,
all correct, none black or torn: build (horse), texture (crate), shading
gouraud and blinn-phong-inf (the blue-lit cat, smooth and with a specular
highlight: the first camera pictures of the shading scenes), bump high-poly
and normals (lit asteroid, normal-map detail), effect2d (Linaro logo as edges,
then blurred), pulsar (colour-graded quads), desktop blur and shadow (Tux
windows over a blurred background, with drop shadows), buffer (waving grid),
jellyfish (on its blue gradient, the last frame held on the panel after
terrain halted run 1), shadow (horse with its shadow on the floor),
conditionals, function and loop (rotating patterned planes). Colours cannot
be judged from the stills (exposure, reflections on the panel glass). The
console still prints `E: invalid file name!!` (unexplained, an observation).
The refusal reasons are the online compiler's, the shared Mali compiler
work's, not new defects.

Record `records/verdin-imx95/20261203-1448-glmark2-45cc999e` (both consoles
whole from U-Boot to the end, `images.sha256`, the run 2 conf; the pictures
and their scene log in the sibling `.camera/` directory), redacted
(`tools/cts/imx95-redact-check.py --check`: clean). The earlier runs' records
are `records/verdin-imx95/20261202-1336-glmark2-e9ba85af` and
`records/verdin-imx95/20261128-0813-glmark2-92344e4d`.

| # | Scene | Verdin iMX95 | NanoPC-T6 (#33, 11-11) |
| ---: | --- | --- | --- |
| 1 | `[build] use-vbo=false` | 39 FPS (25.756 ms) | refused |
| 2 | `[build] use-vbo=true` | 51 FPS (19.658 ms) | refused |
| 3 | `[texture] texture-filter=nearest` | 51 FPS (19.796 ms) | refused |
| 4 | `[texture] texture-filter=linear` | 51 FPS (19.791 ms) | refused |
| 5 | `[texture] texture-filter=mipmap` | 51 FPS (19.780 ms) | refused |
| 6 | `[shading] shading=gouraud` | 51 FPS (19.703 ms) | refused |
| 7 | `[shading] shading=blinn-phong-inf` | 51 FPS (19.697 ms) | refused |
| 8 | `[shading] shading=phong` | refused: FS operand form (a lane alone first in a sum, a uniform first) | refused |
| 9 | `[shading] shading=cel` | refused: FS operand form (a lane alone first in a sum, a uniform first) | refused |
| 10 | `[bump] bump-render=high-poly` | 51 FPS (19.765 ms) | refused |
| 11 | `[bump] bump-render=normals` | 51 FPS (19.684 ms) | refused |
| 12 | `[bump] bump-render=height` | refused: FS texture look-up beside another | refused |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 51 FPS (19.700 ms) | refused |
| 14 | `[effect2d] kernel=1,1,1,1,1;…` | 51 FPS (19.673 ms) | refused |
| 15 | `[pulsar] light=false:quads=5:texture=false` | 51 FPS (19.928 ms) | refused |
| 16 | `[desktop] …effect=blur…` | 45 FPS (22.566 ms) | refused |
| 17 | `[desktop] effect=shadow:windows=4` | 46 FPS (22.195 ms) | 1042 (the only T6 scene that ran) |
| 18 | `[buffer] …map:interleave=false` | 29 FPS (34.737 ms) | refused |
| 19 | `[buffer] …subdata:interleave=false` | 34 FPS (29.807 ms) | refused |
| 20 | `[buffer] …map:interleave=true` | 31 FPS (33.145 ms) | refused |
| 21 | `[ideas] speed=duration` | refused: FS operand form | refused |
| 22 | `[jellyfish] <default>` | 51 FPS (19.746 ms; newly runs, refused at `e9ba85af`) | refused |
| 23 | `[terrain] <default>` | no frame time: refused at glCompileShader (FS arithmetic other than + - *, then FS texture look-up beside another in two shaders), GL error 0x501 x16, then a NULL data abort in glmark2 `Mesh::render_vbo` (mesh.cpp:575 from terrain-renderer.cpp:54), no end line, image halted, WDOG3 reset (run 1) | refused, then glmark2 abort |
| 24 | `[shadow] <default>` | 48 FPS (20.913 ms; 3 FPS at `e9ba85af`, #23453) | refused |
| 25 | `[refract] <default>` | refused: FS texture look-up beside another | refused |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | 51 FPS (19.657 ms) | refused |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | 51 FPS (19.627 ms) | refused |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | 51 FPS (19.656 ms) | refused |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | 51 FPS (19.637 ms) | refused |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | 51 FPS (19.627 ms) | refused |
| 31 | `[loop] fragment-loop=false:…` | 51 FPS (19.639 ms) | refused |
| 32 | `[loop] fragment-uniform=false:…` | 51 FPS (19.641 ms) | refused |
| 33 | `[loop] fragment-uniform=true:…` | 51 FPS (19.630 ms) | refused |
| | **Total** | **46** at `45cc999e` (32 scenes, run 2: 27 ran, 5 refused; terrain left out; 45 at `e9ba85af`, 46 at `92344e4d`) | no score (one scene with a frame rate) |

The module's own Linux and U-Boot, read on the first run's night, 2026-11-28
(read only): the stock Linux drives the G310 with `mali_kbase` r50p0
(`arch 10.12.7 r0p0`)
and the LVDS panel at 1280x800 (71.1 MHz from `ldbpll` 497.7 MHz); its
kernel has no kexec; `fuse read 2 2 2` gives `00000000 00000080`; DRAM is
0x90000000 + 0x70000000 and 0x100000000 + 0x180000000; the eMMC's boot
areas are 31.5 MiB each.

### Verdin iMX95: dEQP-GLES2, the whole tree

The 76 rows of `tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's rows), one
image per row, built by `tools/cts/imx95-deqp-images.sh` from origin/main
`49dea89a0` (image build string `49dea89a0`, `-DYAKOGL_WERROR=ON`, the pinned
`MALI_CSFFW`, stage 1 `tools/cts/deps-env.sh --build DEQP_WORK --board
verdin_imx95`); main then held trains 4, 5a and IVS. Each image was staged by
the module's Linux as `/var/yakogl/row.bin` on the eMMC's root file system
(md5 against the host's), and the module's U-Boot started it through the
installed one-shot hook (`yako_once`, `yako_src=mmc`: `ext4load mmc 0:2
0xd0000000`, `dcache off; icache flush; go 0xd0000000`). There was one reboot
per row; the boot partitions and `bootcmd` were not written, and the U-Boot
environment after the session equalled the one before. The verdicts are from
the UART_3 console (the BBM record cannot be read under the module's kernel),
saved for every row through the serial bridge from before the reboot to the
Linux login, read with the leased console's MCP `serial_read` (the task ran
on a machine with no direct TCP route to the bridge); each row's console was
cut from U-Boot SPL to the next boot's autoboot line and redacted with
`tools/cts/imx95-redact-check.py --fix`. `tools/cts/imx95-gles2-analyze.sh`
made the six slices (S1a, S1b, S2, S3a, S3b, S4) and ran its seven stages
(all ok), and `tools/mali/refusal-rank.py` ranked the refusals. The previous
whole tree, at `eea792067` (2026-11-28/29), had 12,545 pass, 4,172 fail, 445
not supported and 3 quality warnings; the first, at `e63ab28e`
(2026-11-24/25), 11,435, 5,233, 494 and 3.

| Step | Image | Result | Build | Run | Record |
|---|---|---|---|---|---|
| dEQP-GLES2, the whole tree: 76 rows, one image per row | `vi95_deqp` (`driver/samples/zephyr/deqp`, `verdin_imx95/mimx9596/a55`) | **76 of 76 images reached their `deqp: done` line** (`complete=1`, and `deqp: summary: N cases begun, N with a result, 0 without` in every row; 17,368 begun, 0 without a result). Of the must-pass list's 17,165 cases, **13,908 pass, 2,889 fail, 365 are not supported and 3 end in a quality warning**, 0 lost (+1,363 pass, -1,283 fail, -80 not supported against `eea792067`). Every row reset the board itself (`verdin_imx95: board: run over: PSCI SYSTEM_RESET at N ms`; the longest was T6S2R06 at 65,940 ms of the 600 s lifetime), with `yakogl: draws refused 0`, `osal(mali): restarts 0` and `tiler OOMs 0 grown, 0 with no chunk` in every row. There was no WDOG3 reset, no lifetime end and no hang (`LM Boot reason: sw` after every image), and the module came back to its Linux each time. T6S2R06's first capture lost bytes mid-line (285 result lines for a summary of 288); the row was run once more and that run, 288 of 288, is the one counted. The filters ran 17,368 cases (14,109 pass, 2,891 fail, 365 not supported, 3 warnings); the 203 outside the must-pass list: 201 pass, 2 fail (`random.all_features.fragment.16` and `.56`, as before) | origin/main `49dea89a0` | 2026-12-02 21:28 UTC to 2026-12-03 00:31 UTC (2026-12-03 06:28 to 09:31 JST) | `records/verdin-imx95/20261202-2127-deqp-gles2-49dea89a` (`raw/<label>.raw`: the 76 consoles; `sessions/*`: the six sessions; `analysis/`: the analyze chain's output; `refusal-rank.md`) |

Per slice of the filters (pass / fail / not supported / warning of the cases
run): S1 4,551 / 608 / 34 / 3 of 5,196; S2 4,301 / 571 / 0 / 0 of 4,872;
S3 2,778 / 1,395 / 306 / 0 of 4,479; S4 2,479 / 317 / 25 / 0 of 2,821.

First refusal per must-pass case (`tools/mali/refusal-rank.py` over the six
slices: 3,213 cases whose first refused compile or link is that text, 227
texts as the console prints them cut at the OSAL's 256-byte line; the full
table is `refusal-rank.md` in the record). The top 13, each text shortened
here (stage vs / fs / both), with the count at `eea792067`:

| Cases | At `eea792067` | Refusal |
|--:|--:|---|
| 1,067 | 1,419 | arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) (both) |
| 577 | 972 | a gl_FragColor lane other than the varying's own lane or a constant (fs) |
| 177 | 256 | a constant product in a shape Mesa's algebraic rules move or fold (vs) |
| 174 | 198 | a texture coordinate other than a vec2 varying read whole or two constants (fs) |
| 149 | 116 | a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane (fs; the text at `eea792067` ended at "int") |
| 110 | 116 | a fused multiply-add other than a matrix product's (vs) |
| 85 | 132 | a fragment varying load or conversion of a form no reference draws (fs) |
| 71 | 68 | an integer or boolean value (both; 68 fs at `eea792067`) |
| 69 | 103 | control flow (if, a loop, a return before the end) (both) |
| 67 | 59 | a texture look-up other than texture2D(sampler2D, coordinate) (fs) |
| 63 | 61 | a vertex shader texture look-up other than 2D or cube at a level (vs) |
| 61 | 117 | a loop in a vertex shader (vs) |
| 56 | 83 | a fragment shader that mixes highp and mediump or lowp float values (fs) |

Six texts block 100 or more cases each (the first six rows; ten at
`eea792067`). The fragment constant product fell from 103 to 22.

### Verdin iMX95: the Slint cluster on the X12 panel

`examples/slint` (Slint's FemtoVG renderer over YakoGL, the shaders compiled
on the board) for `verdin_imx95/mimx9596/a55`, built from origin/main
`e921c875` with no source change (`-DYAKOGL_WERROR=ON`, the pinned
`MALI_CSFFW`; the Slint compiler took Noto Sans Light, Regular and SemiBold
through `SLINT_FONT_PATH`). There are two images. The example's default
1024x600 window is copied by the board layer to the panel's top-left. The
panel's own 1280x800 is set at build time with
`-DCONFIG_SLINT_WINDOW_WIDTH=1280 -DCONFIG_SLINT_WINDOW_HEIGHT=800`, and that
window is scanned in place (one buffer). The example's first-frame check
holds reference points for the 1024x600 design only, so it runs only in the
first image. Each image was staged by the module's Linux under `/var/yakogl/`
(md5 checked) and started by the module's U-Boot through the installed
one-shot hook of `tools/board.sh imx95` (`yako_once`, `yako_src=mmc`: `ext4load
mmc 0:2`, `go 0xd0000000`), armed by hand over ssh as for the dEQP tree. The
boot partitions and `bootcmd` were not written. The verdicts are from the
UART_3 console; the pictures are from the camera, which sees the panel
rotated by 180 degrees.

| Step | Image | Result | Image sha256 | Run | Record |
|---|---|---|---|---|---|
| The cluster at 1024x600, copied to the X12 panel | `examples/slint` | **PASS**: all 36 FemtoVG programs (72 shaders) compiled and linked, with no `glCompileShader` or `glLinkProgram` refusal; `display up: 1280x800 XRGB8888 …, FrameGen0 in sync after 49800 us`; `slint: check PASS (tolerance 1 per channel)` (the 5 points within 1 of the AM62P's, 0 sentinel pixels left, 0 of 8192 guard-row pixels changed, crc32 `0x0140cfad`; the NanoPC-T6 had `0xec78d0d0`, a fingerprint, not a verdict), `yakogl: draws refused 0`, `slint: PASS`. 92 frames in 10,057 ms (109.3 ms per frame, each frame copied into the screen buffer). Camera: the cluster (speedometer at 57 km/h, the Slint logo, ODO/TRIP, the fuel bar, tachometer, D2, READY) in the window at the panel's top-left. `display down: -116` (known), `run over: PSCI SYSTEM_RESET at 74216 ms`, back to Linux | `eae187d17fa41990` | 2026-11-29 15:27 JST | `records/verdin-imx95/20261129-1526-slint-e921c875` (`console-w1024.txt`) |
| The cluster at the panel's 1280x800, scanned in place | `examples/slint` (`SLINT_WINDOW` 1280x800) | **PASS**: the same 36 programs, no refusal; `slint: first-frame check skipped` (by design at this size), `yakogl: draws refused 0`, `slint: PASS`. 164 frames in 10,036 ms (61.0 to 61.7 ms per frame). Camera: the cluster filling the panel (70 km/h, 2.8 x1000 rpm, D3, READY, the Slint logo). `display down: -116`, `run over … at 73810 ms`, back to Linux | `57f98b0d753bab2d` | 2026-11-29 15:32 JST | same record (`console-w1280.txt`) |

## Mali: NanoPC-T6 on Zephyr (by kexec)

Zephyr images started out of the board's Armbian by kexec
(`driver/tools/kexec-zephyr/nanopc-t6.sh`) and judged against the predicted
record (`driver/tools/kexec-zephyr/t6-verdict.sh`). A development result;
the runs by U-Boot's `go` are in the next section. The steps Z1 to Z4,
their predicted records and the result of Z1's first half (`t6_hello`,
2026-10-19) are in `driver/docs/nanopc-t6-mali.md`; a step gets its row
here when it has run. The rows after Z4 are gl_test, the dEQP-GLES2 tree
and the two images on the HDMI screen (the triangle and glmark2), run by
`tools/board.sh nanopc-t6 run` and judged by their own summary lines. The
two on the screen ran with no UART wired: their lines are read from the
record screen on the capture unit's pictures
(`driver/docs/nanopc-t6-display.md`, section 4).

| Step | Image | Result | Build | Run | Record |
|---|---|---|---|---|---|
| Z1, second half: the GPU power-on | `t6_gpu` | **PASS**, `VERDICT t6_gpu PASS`: `t6_gpu: PASS: GPU_ID 0xa8670005, L2 ready, 16 ms` | `v0.1.0-915-g1bac19568` (main `1bac19568`) | 2026-11-11 21:36 JST | `records/nanopc-t6/20261111-213650-t6` |
| Z2: AS0 and a cache flush | `t6_mmu` | **PASS**, `VERDICT t6_mmu PASS`: `t6_mmu: PASS: AS0 on TRANSTAB 0x0000000010023000, three cache flush round trips, 13 ms` | `v0.1.0-913-g1f19113a3` (main `1f19113a3`) | 2026-11-11 21:01 JST | `records/nanopc-t6/20261111-210127-t6` |
| Z3: the firmware boots | `t6_fw` | **PASS**, `VERDICT t6_fw PASS`: `t6_fw: Z3: rc 0 step 0, 4 ms`, `t6_fw: PASS` | `v0.1.0-986-g988639752` (main `988639752`) | 2026-11-12 11:41 JST | `records/nanopc-t6/20261112-114132-t6` |
| Z4: one frame submitted from our kernel side | `t6_submit` | **PASS**, `VERDICT t6_submit PASS`: `t6_submit: Z4h: target red 2048 blue 2048 fill 0 other 0 of 4096 pixels`, `t6_submit: PASS` | `v0.1.0-1045-gef86672bf` (main `ef86672bf`) | 2026-11-12 16:42 JST | `records/nanopc-t6/20261112-1642-t6_submit-9dabc1c7` |
| gl_test, the regression set, on the GL back end over our kernel side | `gl_test` | **50 of 50 cases pass**: `gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; ...)` | `v0.1.0-1780-g9ad07f55f` (main `9ad07f55f`) | 2026-11-16 02:54 JST | `records/nanopc-t6/20261116-0254-gl_test-6e41d680` |
| dEQP-GLES2, the whole tree: the 76 rows of `tools/cts/mali-gles2-tree.txt`, one image per row (`tools/cts/t6-deqp-images.sh --run`, unattended) | `t6_deqp` | **52 of 76 rows ran to their `deqp: done` line with a whole console; 18 more reached it with lost console lines (the adapter's silent link, #11686), 5 ended without it (3 hang, 2 reset), and row T6S1R20 did not run: the board did not come back after its jump and has been unreachable since**. Of the must-pass list's 17,165 cases 12,948 pass, 3,856 fail, 358 are not supported, 3 end in a quality warning; 834 of the failures are cases with no result line in any capture (Lost: T6S1R20 336, T6S1R05 146, T6S1R19 103, T6S2R03 96, T6S4R05 52, others 101), so the pass count is a lower bound. 3,358 must-pass cases have a refused shader compile or link as their first refusal (60 texts; 9,482 on 2026-11-17). Each row was run again until its console was whole, and a case takes its result from the cleanest capture that has it (242 run directories for 76 rows) | build `effdee0f6` (main `effdee0f6`) | 2026-12-01 21:09 to 2026-12-02 03:13 UTC | `records/nanopc-t6/20261201-2110-T6S1R01-f03ae4a8` to `records/nanopc-t6/20261202-0251-T6S1R20-47949d61`, one per row (the other row runs: `records/nanopc-t6-attempts/`) |
| The triangle on HDMI: the first show adopts the screen Linux left (1920x1080, a 1024x600 window) | `examples/triangle` | **PASS**: `triangle: check PASS (every pixel read back)`, `triangle: PASS`; 0 of 614,400 pixels wrong, 0 of 23 glReadPixels points differ; the triangle is on 10 pictures of the capture unit | `v0.1.0-3106-g79cf24481` (PR #7016), sha256 `64aead21790f1b13` | 2026-11-23 19:27 JST | `records/nanopc-t6/20261123-1927-triangle-7016-64aead21` |
| glmark2 on HDMI, two scenes (`-b build -b shading`, 800x600): the first double-buffered image, the flip | `driver/samples/zephyr/glmark2` | **PASS**: `glmark2: score 119: 2 scenes ran, 0 failed, 0 unsupported (2 list entries): window 800x600, shown yes, GPU resets 0`, `glmark2: PASS`, `board: screen state 1, 2400 flips`; 0 GL errors, 0 draws refused; the horse and the cat are on the pictures. The score is the display's flip rule (two flips per 60 Hz frame), not the GPU's speed | `v0.1.0-3108-g24e03e6ea` (PR #7016), sha256 `a11fab031a882409` | 2026-11-23 19:49 JST | `records/nanopc-t6/20261123-1949-glmark2-7016-a11fab03` |
| The Slint cluster on HDMI (1024x600, one window shown in place, shaders compiled on the board) | `examples/slint` | **PASS**: `slint: check PASS (tolerance 1 per channel)`, `slint: PASS`; the five points are within 1 of the AM62P's, 0 sentinel pixels left, 0 of 8192 guard-row pixels changed, FINGERPRINT crc32 `0xec78d0d0`, 0 draws refused; the cluster is on the pictures. 252 frames in 10,017 ms (39.7 ms per frame, 25 per second): where the time goes is not measured yet (#11132) | `v0.1.0-3115-gc4927ee12` (#11130), sha256 `274aa9cfbe70f572` | 2026-11-23 20:10 JST | `records/nanopc-t6/20261123-2010-slint-11130-274aa9cf` |

- Z2: every line of the predicted record was seen: Z1's power-on (`GPU_ID`
  0xa8670005, L2 ready), the cache flush round trip (2 polls of 1 µs), AS0's
  tables (4 of 16 pages, the walk of VA 0x04001234 reaches the backing),
  the enable (`LOCK`, `UPDATE`, `UNLOCK` without a wait), AS0 read back as
  written with no fault recorded (`MMU_INT_RAWSTAT` 0x00010000 is AS0's
  "command completed" bit, the fault bits 15:0 are clear), the flush after
  the map, and the PASS line 13 ms after Z2's sequence began (its prints
  included).
- The board came back to Armbian through the image's PSCI reset 30 s after
  the jump (`GLB_RST_ST` 0 before and after; Linux's watchdog was open at
  the jump, its `WDT_EN` proof is in the record).
- Z2's run does not show the power-on's PLL step: the GPU clock was on
  CPLL at hand-over, which was running. Z1's run shows it. It started from
  the hand-over that stopped the first run of the day, the GPU clock on
  NPLL (`CLKSEL_CON(158)` 0x00001f60) and NPLL powered down (`PLL_CON1`
  0x00002083), and the image powered the PLL and saw its lock: `t6_gpu:
  GPU PLL on: PLL_CON6 0x00004000 at hand-over, was on 0, waited 10 us,
  PLL_CON6 0x0000a400`. Then PD_GPU, the soft reset and L2 as predicted,
  the PASS line 16 ms after the power-on began (its prints included), and
  the board back in Armbian 30 s after the jump.
- That hand-over was made under Armbian by a write to the GPU devfreq's
  `min_freq` with the GPU suspended, not by a GPU load
  (`driver/docs/nanopc-t6-mali.md`, "The runs of 2026-11-11").
- Z2 by its design does not show the GPU's own walk of the tables: that is
  Z3's first fetch.
- The same day two runs of the image of main `3aa24a68d` stopped (Z1's
  power-on on a powered-down NPLL; the image's own reading of
  `MMU_INT_RAWSTAT`); both causes were corrected before this run
  (`driver/docs/nanopc-t6-mali.md`, "The runs of 2026-11-11").
- Z3: every line of the predicted record was seen (31 of 31). The image
  carried the board's firmware file (282624 bytes, sha256
  `a27847ea…a2405b`); its 7 loaded sections came up in AS0 on 9 of the 16
  table pages with 7 flushes, 1 protected section skipped, every cache
  clean rc 0. `MCU_STATUS` read 0 before and 1 after the start,
  `JOB_INT_RAWSTAT` 0x80000000 (the global interface bit). The firmware
  wrote its control block into our shared section: GLB version 1.5.0
  (0x01050000, the image's), features 0, instr 0x71, 8 groups of stride
  0xa0, the GLB, CSG 0 and CS 0 offsets as predicted. `GLB_REQ` and
  `GLB_ACK` both read 0x0000050e after the configuration (init req 0x40e,
  acked 0x10e) and the `PING`.
- Z3, the values only the board could give: the MCU's interface
  interrupt was seen 43 µs after the start (budget 1 s), the
  configuration was acknowledged in 32 µs and the `PING` in 5 µs (budget
  100 ms each), and CS 0's `features` word is 0x0007085f (96 work
  registers and 8 scoreboards, the counts panthor reports on this board).
  The firmware did not move the control block's offsets or strides.
- Z3: the whole sequence took 4 ms. The board came back to Armbian
  through the image's PSCI reset 28 s after the jump (`GLB_RST_ST` 0
  before and after; Linux's watchdog was open at the jump, its `WDT_EN`
  proof is in the record). Z3 is the GPU's own first walk of AS0's
  tables, which Z2 by its design did not show.
- Z4: every line of the predicted record was seen (42 of 42). On the
  firmware Z3 booted, our kernel side started CSG 0 / CS 0 (CSG 0 `req`
  and `ack` 0x00000011; CS 0 `ack` 0x00000011 for `req` 0x00000511,
  acknowledged in 47 µs), created the tiler heap (one 2 MiB chunk) and
  submitted the L1 frame (`insert` 0x80, frame digest
  0xa4db81a9d39bfdcc). The stream's sync object reached `seqno` 1 with
  `sync_status` 0 in 230 µs, no fault (`status_cmd_ptr` and `info` 0).
  The target read back as the frame paints it: 2048 red and 2048 blue
  pixels of 4096, none of the fill colour, none other. The stop and the
  terminate were acknowledged in 78 and 64 µs, no refusal.
- Z4, the firmware's publish of `extract`: at the wait's end the output
  page's `extract` still read 0; the drain (`sched::drained`) read 0x80,
  equal to `insert`, on its second look, 10 µs later, and `extract` read
  0x80 again after the group's end. So the sync object's `seqno` (the
  stream's own write) comes first and the firmware's `extract` follows
  within microseconds; a driver that reuses ring space waits for it.
- Z4, the values that move from run to run (checked for form only): the
  wait acknowledged one `CSG_SYNC_UPDATE` and the drain none, and the
  terminate found `CSG_IDLE` and CS 0's `cs_irq` bit pending (`cleared`
  536870912 1 0). The first run of the day (below) saw no sync update
  in its wait and found `CSG_SYNC_UPDATE` pending at the terminate
  (`cleared` 268435456 1 0).
- Z4: the whole sequence took 26 ms from the image's start to its PSCI
  reset (Z3's part 5 ms). The board came back to Armbian 28 s after the
  jump (`GLB_RST_ST` 0 before and after; Linux's watchdog was open at
  the jump, its `WDT_EN` proof is in the record).
- The same day a first Z4 run (the image of main `4f618d77e`, record
  `records/nanopc-t6/20261112-1410-t6_submit-f400b448`) drew the same
  frame (digest and pixel counts equal, `t6_submit: PASS` printed) and
  was judged FAIL: 3 of its 40 predicted lines differed. In all three
  the prediction, made from a host model of the firmware, was wrong and
  the driver right (issue #4515): the group's suspend buffer sizes
  (25600 bytes each, not 0), CS 0's `ack` (it does not mirror the
  request's idle bits) and `extract` at the wait's end (0, published
  later). The model, the record and the verdict were corrected from that
  run, and the drain was added to measure the publish, before this run.
- gl_test: the image (`driver/samples/zephyr/gl_test`,
  `main_mali.c`, then `main_nanopc_t6.c`) is the library as a product has it: the GL core,
  the in-process shader compiler and the Mali back end on the Zephyr
  OSAL over our own kernel side (the driver Z4 ran, no panthor), with
  the board's firmware file embedded (282624 bytes, sha256
  `a27847ea…a2405b`). It ran gl_test's regression set, 50 cases, and
  every case passed (`gl_test: all: 0 of 50 cases failed`, 0 timed out,
  0 skipped; 379 compiler runs, no precompiled shader). The OSAL came
  up with `gpu_id` 0xa8670005, a 32 MiB carve-out and five 2 MiB tiler
  heap chunks.
- gl_test: the image reset through PSCI 4226 ms after its start, and
  the board was back in Armbian 30 s after the jump.
- gl_test, not shown by this run: the suite draws into its own surfaces
  and reads them back, because the board has no display on Zephyr yet.
  On-screen output, the sign-off form (U-Boot starting the image) and
  dEQP have not run on Zephyr.
- The same day a first gl_test run (the image of main `46f66b884`,
  record `records/nanopc-t6/20261116-0025-gl_test-cd738a18`) passed 49
  of 50: case 18 (`image`) ended with `GL_INVALID_OPERATION` in
  `glEGLImageTargetTexture2DOES`. The board's OSAL answered a
  `map_phys` window with a null `impl`, which the GL library reads as
  "no memory" (issue #6757). That was corrected (#6764) before this
  run.
- Next: the dEQP-GLES2 image on Zephyr, then the display.
- dEQP-GLES2, the run of 2026-12-01/02 (main `effdee0f6`, every image built
  from it, run by `t6-deqp-images.sh --run` without `T6_HAND`, the console
  from the farm's RFC 2217 adapter): the helper tools `kexec_zephyr` and
  `mmio_rd` were built on the board (no aarch64 compiler on the host; the
  Zephyr SDK's bare-metal gcc does not link them). The adapter's link goes
  silent in the middle of a row (#11686); the capture then drops and opens
  the link again, which takes about 30 s, so the end of a row of at most
  30 s is often lost, and the adapter sometimes refuses a new connection
  (`REFUSED: cannot connect`, the row is not started). 52 rows have a whole
  console; each of the other rows was run up to six times and every case
  takes the status of the cleanest capture that has one. 834 must-pass
  cases have no result line in any capture and count as failures here.
  T6S1R20 (`texture.wrap.*`) jumped at 2026-12-02 02:51 UTC and the board
  never came back (no Armbian after 803 s, the debug console silent, ssh
  banner timeout); T6S1R19 (same group) has no end line in its capture after 240
  results. Nobody could cut the power, so the tree stops there. 3 rows have
  no end line in their best capture (T6S1R19, T6S2R03, T6S3R17 hang) and 2
  a reset (T6S1R12, T6S4R06). Compared with 2026-11-17 (6,644 pass, 9,545
  fail, 973 not supported, 3 quality warnings) the pass count is 6,304
  higher and the refusals 6,124 fewer.
- dEQP-GLES2, the first refusal of each must-pass case (`python3 -I
  tools/mali/refusal-rank.py records/nanopc-t6`): 3,358 cases in 60 texts.
  The top ones: "arithmetic other than +, -, * ..." 1,062; "a gl_FragColor lane
  other than the varying's own lane or a constant" 686; "a fragment shader
  operand of a form or in a place no reference draws" 224; "a constant
  product in a shape Mesa's algebraic rules move or fold" (vs 170);
  "a texture coordinate other than a vec2 varying read whole or two
  constants" 160; "an integer or boolean value" 145; "a mediump fragment
  shader uniform other than ..." 143; "a fused multiply-add other than a
  matrix product's" 91; "a fragment varying load or conversion of a form no
  reference draws" 79; "a loop in a vertex shader" 67; "a texture look-up
  other than texture2D(sampler2D, coordinate)" 67; "control flow" 67. The
  console carries 256 bytes of a refusal's text, so a few long texts end in
  the middle of a word and a capture that lost lines leaves 10 or so garbled
  texts of one case each.

## Mali: NanoPC-T6 on Zephyr (by U-Boot's `go`)

The same images read from the eMMC and started by U-Boot's `go`, with no
Linux before them (`driver/tools/uboot-t6/prompt-go.sh`: the tool types the
commands at the U-Boot prompt), judged by `t6-verdict.sh` with
`T6_ROUTE=uboot`. A development result too: U-Boot starting the image by
itself, with nothing typed, has not run. Not run on this route: gl_test,
the dEQP-GLES2 tree, glmark2 and Slint. After the reset at the end of the
two display runs the UART reader saw no Linux login (the network UART
adapter's stream stopped); the tool proved the reboot over ssh by a new
boot id.

| Step | Image | Result | Build | Run | Record |
|---|---|---|---|---|---|
| Z1, first half: the counter | `t6_hello` | **PASS**, `VERDICT t6_hello PASS`: `t6_hello: PASS: counted 10 s in 10004 ms` | `v0.1.0-3259-g3dd1795214` | 2026-11-24 10:34 JST | `records/nanopc-t6/20261124-103406-t6-uboot-go` |
| Z1, second half: the GPU power-on | `t6_gpu` | **PASS**, `VERDICT t6_gpu PASS`: `t6_gpu: PASS: GPU_ID 0xa8670005, L2 ready, 19 ms` | `v0.1.0-3259-g3dd1795214` | 2026-11-24 10:38 JST | `records/nanopc-t6/20261124-103839-t6-uboot-go` |
| Z2: AS0 and a cache flush | `t6_mmu` | **PASS**, `VERDICT t6_mmu PASS`: `t6_mmu: PASS: AS0 on TRANSTAB 0x0000000010028000, three cache flush round trips, 13 ms` | `v0.1.0-3259-g3dd1795214` | 2026-11-24 10:40 JST | `records/nanopc-t6/20261124-104043-t6-uboot-go` |
| Z3: the firmware boots | `t6_fw` | **PASS**, `VERDICT t6_fw PASS`: `t6_fw: PASS` | `v0.1.0-3259-g3dd1795214` | 2026-11-24 10:49 JST | `records/nanopc-t6/20261124-104930-t6-uboot-go` |
| Z4: one frame submitted from our kernel side | `t6_submit` | **PASS**, `VERDICT t6_submit PASS`: `t6_submit: PASS` | `v0.1.0-3259-g3dd1795214` | 2026-11-24 10:51 JST | `records/nanopc-t6/20261124-105135-t6-uboot-go` |
| D9: the display from cold, 1920x1080, the four-colour pattern | `t6_cold` | **PASS**, `VERDICT t6_cold PASS`: `t6_cold: chain rc 0 in 63 ms`, 60 frames in 999961 us, `HPD 1` after the 90 s hold, `t6_cold: PASS: Esmart0 of VP0 shows 0x10020000, frames run, no underflow, no bus error`; the pattern is on the capture unit's pictures | `v0.1.0-3328-g30aca2e5ea` | 2026-11-24 21:21 JST | `records/nanopc-t6/20261124-212159-t6-uboot-go` |
| D9: the triangle on HDMI; no picture to adopt (stop 4), so the first show runs the cold chain | `examples/triangle` | **PASS**, `VERDICT triangle PASS`: `board: chain rc 0 in 64 ms`, `triangle: check PASS (every pixel read back)`, `triangle: PASS`; 0 wrong pixels, 0 of 23 glReadPixels points differ; the triangle is on the capture unit's pictures | `v0.1.0-3332-gd80ec98fce` | 2026-11-24 21:13 JST | `records/nanopc-t6/20261124-211350-t6-uboot-go` |

## Vivante: STM32MP257F-DK (GC8000) on Zephyr (one-shot off the card's U-Boot)

The DK's images (`stm32mp257f_dk/stm32mp257fxx/a35`, `-DYAKOGL_WERROR=ON`)
loaded and started by ST's own U-Boot through the runner-owned `preboot` of
`tools/board-stm32mp2.sh`, one boot each; the card's environment is put back
afterwards. A bring-up result, not the sign-off (the boot from the DK's own
storage through `tools/board.sh`, P10, has not run). The USART2 text was read
through connected's serial tools (`MP2_NO_CONSOLE=1`) and judged by
`tools/probes/stm32mp257f_dk/verdict/dk_verdict.py` and the runner's `judge`.
The steps, their expected lines and the findings are in
`docs/notes/stm32mp257f-dk-bringup.md`. The GPU reads model 0x8000, revision
0x6205, product 0x80003, customer 0x15; every boot's BL2 reset reason was a
warm SYSRST or IWDG1 one, never a supply event.

| Step | Image | Result | Build | Run | Record |
|---|---|---|---|---|---|
| 1 return trial: banner, PSCI reset, back in ST's Linux | `mp2_hello` | **PASS**: `verdict=done rc=0`, back after 47 s | `e07d066a` | 2026-11-21 | `20261121-1054-mp2_hello-405d515b` |
| 2 return trial: a hang caught by OP-TEE's SMC watchdog | `mp2_hello` (`CONFIG_MP2_HELLO_HANG=y`) | **PASS**: `verdict=watchdog_reset rc=0` (BL2: `IWDG1SYSRSTF`), back after 89 s | `e07d066a` | 2026-11-21 | `20261121-1055-mp2_hello_hang-832dda7e` |
| 3 board layer and the OP-TEE watchdog armed | `mp2_identify` | **PASS**: `verdict=done rc=0`, `mp2_identify: PASS: watchdog armed (32 s), 3 PETs`, back after 59 s | `e07d066a` | 2026-11-21 | `20261121-1058-mp2_identify-58f413f3` |
| 4 GPU power and identity | `mp2_gpu` | **PASS**: `mp2_gpu: verdict PASS model=0x8000 rev=0x6205 product=0x80003 eco=0x0 customer=0x15 intr=ok idle=ok` (`HI_INTR_ENBL` reads back 0xffffffff, reset reaches idle); the first run (`20261121-1059-mp2_gpu-e0ee66cb`) `verdict=failed rc=4`, fixed by `2da6568d` (the RCC reset) | `e07d066a` (image from the source of `2da6568d`) | 2026-11-21 | `20261121-1107-mp2_gpu-9e520020` |
| 5 a fence retires and its interrupt arrives | `gc_fence` | **PASS**: `gc_fence: fence 1 irqs 1 elapsed 4169 us irq-latency 21 us`, SPI 183 `route=ours`; runner rc=6 from its own post-cycle fault (stale card device after the reboot), the board was fine | `6612c6cb` | 2026-11-21 | `20261121-1855-gc_fence-55ae8385` |
| 6 a clear reads back through the resolve engine | `gc_clear` | **PASS**: `gc_clear: 256x128 wrong pixels 0 (clear 1 0, clear 2 0, guard 0)`, back after 45 s | `6612c6cb` | 2026-11-21 | `20261121-1859-gc_clear-e1a37b77` |
| 7 the first triangle: three-apex read-back | `gc_triangle` | **PASS**: `gc_triangle: PASS (0 failing checks)`, all five checks PASS, back after 44 s | `8fe07a2a` | 2026-11-23 | `20261123-0451-gc_triangle-250f61d4` |
| 8 GL core, `gl_test` case 1 (`uniform`) only | `gl_test` (`CONFIG_GL_TEST_MP2_SET_HEAD=y`) | **PASS**: `gl_test: case 1 uniform: PASS` (10 checks), back after 57 s; no `gl_test: all:` tally line (the one-case image prints none) | `8fe07a2a` | 2026-11-23 | `20261123-0454-gl_test_case1-ed1e6361` |

- Q1, Q6 and Q8 are read: customer 0x15, `CNTFRQ_EL0` 40 MHz, U-Boot hands
  over at EL2 with the MMU and caches off.
- Not yet run: the gl_test regression set (P9), the dEQP-GLES2 sweep with the
  line-width decision (P9, Q11), glmark2, the display (P8), and the boot from
  the DK's own storage through `tools/board.sh` (P10). A cacheable carveout
  mapping was not tried (the Normal non-cacheable mapping read back right in
  steps 5 to 8).

## V3D 7.1: Raspberry Pi 5 on Zephyr

The Pi 5 bring-up (BCM2712 D0, V3D 7.1.10; ROADMAP stage 5, issue #7):
probe images of `tools/probes/rpi_5/`, booted once by the Pi firmware's
tryboot and run with `tools/board.sh pi5 run` (a row: the boot loader
starts the image). Each image arms the BCM2712 PM watchdog first, whose
reset brings Linux back. `get_throttled` read 0x0 before and after every
run. The steps and what each answers are in `docs/notes/pre-study-rpi5.md`
(section 6) and `driver/docs/rpi5-v3d71-facts.md` (section 14); each
probe's README quotes its console.

| Step | Image | Result | Build | Run | Record |
|---|---|---|---|---|---|
| The PM watchdog resets the board | `rpi5_wdog` | **reset**, `verdict=no_end_line` (its pass is the reset: `PM_RSTS 00000020` at the next boot, then Linux) | board-d1's build (`8eb2b3cf`) | 2026-11-19 | commit `8eb2b3cf` (its message; the run directories were not kept) |
| D1: start state and the DTB's GPU nodes | `rpi5_dtb` | **done**: loaded at 0x200000, EL2, x0 = the DTB (0x2efec600); the V3D, SMS, HVS, clock and `pm` nodes printed | `8eb2b3cf` | 2026-11-19 | commit `8eb2b3cf` (its message; the run directories were not kept) |
| D2: V3D identity, no setup | `rpi5_ident` | **done**, `rc=0 verdict=done result=legacy:rpi5_ident_done back_after=213s`: every word equal to Linux's debugfs (`tools/v3d/pi5/v3d_regs.txt`; `ident71.py --compare`: 43 fields, 0 differ) | `8eb2b3cf` (image `dbad2cae`) | 2026-11-20 01:28 JST | `tools/probes/rpi_5/rpi5_ident/README.md`, "On the board" (run directory `20261119-1628-rpi5_ident-dbad2cae`, not kept) |
| M1 to M4: the first clear | `rpi5_clear` | **PASS**, `rc=0 verdict=done result=legacy:v3d_clear_pass back_after=213s`: `v3d_clear: PASS (M1 to M4, 128x64 cleared; 46 pages used incl. page table and scratch, ...)`, `M4: 0 of 8192 target pixels wrong, guard row 0 of 128 changed` | `8eb2b3cf` (image `457d1c7c`) | 2026-11-20 01:37 JST | `tools/probes/rpi_5/rpi5_clear/README.md`, "On the board" (run directory `20261119-1637-rpi5_clear-457d1c7c`, not kept) |
| M5: the first triangle, Mesa's shaders | `rpi5_triangle` | **PASS**, `rc=0 verdict=done result=legacy:v3d_triangle_pass back_after=227s`: `v3d_triangle: PASS (64x64 read back, 0 of 4096 px wrong: 1012 inside, 2796 outside, 288 edge, tol 3; shaders mesa)`, max diff 1 inside, guard rows 0 of 512 bytes changed; the driver's 7.1 triangle job (BCL 126 / RCL 96 / indirect 187 bytes), record 0 fields off Mesa's | `0c58c457` (image `1a869765`) | 2026-11-20 11:38 JST | `tools/probes/rpi_5/rpi5_triangle/README.md`, "On the board" (run directory `20261120-0237-rpi5_triangle-1a869765`, not kept) |
| M5: the first triangle, our shaders | `rpi5_triangle_ours` | **PASS**, `rc=0 verdict=done result=legacy:v3d_triangle_pass back_after=215s`: `v3d_triangle: PASS (64x64 read back, 0 of 4096 px wrong: 1012 inside, 2796 outside, 288 edge, tol 3; shaders ours)`, the same pixels as Mesa's run; our 7.1 compiler's pass-through FS / VS / CS (12, 28, 20 instructions; indirect 219 bytes) | `0c58c457` (image `0fb81874`) | 2026-11-20 11:47 JST | `tools/probes/rpi_5/rpi5_triangle/README.md`, "On the board" (run directory `20261120-0245-rpi5_triangle_ours-0fb81874`, not kept) |
| P10: one TFU mip-chain job (IOC) | `rpi5_tfu` | **PASS**, `rc=0 verdict=done result=legacy:v3d_tfu_pass back_after=222s`: `v3d_tfu: PASS (levels 0-6 checked, 0 px wrong: level 0 exact, levels 1-6 (1365 px) within 2 of the 2x2 box (max 0); done by TFUC in 10 us; IOC 0x00086061; HUB_IDENT1 0x00081117 bit 17 0)`; the 7.1.10 TFU runs the job although `HUB_IDENT1` bit 17 (WITH_TFU) reads 0; `get_throttled` 0x0 before and after | `5857cc88` (image `0e963ee6`) | 2026-11-21 | `tools/probes/rpi_5/rpi5_tfu/README.md`, "On the board" (run directory `20261121-0044-rpi5_tfu-0e963ee6`, not kept) |
| P10, U8: one textured quad and seamless cube-map samples | `rpi5_tex` | **PASS**, `rc=0 verdict=done result=legacy:rpi5_tex_pass back_after=203s`: `v3d_tex: PASS 0 of 4096 px wrong` (T1, 64x64 RGBA8 NEAREST, our 7.1 compiler's programs), `v3d_cube: PASS seamless=yes 0 of 54 samples wrong` (C1, 4x4 cube LINEAR at face centres, edges and corners: the 7.1.10 TMU filters across cube edges), `rpi5_tex: done (both parts ran)`; `get_throttled` 0x0 before and after; `rpi5_triangle_ours` from the same commit, image `4e23b31b`: `v3d_triangle: PASS` 0 of 4096 px wrong (readiness, row above stands) | origin/main `a6f49077` (image sha256 `4822a8ba`) | 2026-11-25 | `tools/probes/rpi_5/rpi5_tex/README.md`, "On the board" (run directory not kept) |
| P10, U8 through our job builder: a seamless cube map and a TFU mip with IOC | `rpi5_cube_ours` | **PASS**, `rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:other resets=0 record=absent back_after=201s` (`record=absent` is expected: the probe prints no `yk-record` line): `v3d_cube71: PASS seamless=yes 0 of 3456 px wrong` (C1, a six-face 4x4 cube LINEAR through `v3d_job71` and `v3d_tex71`, each face `PASS 0 of 576 px wrong`; 48 of 48 edge and corner samples match seamless, 0 of 640 px outside the samples changed, guard rows unchanged), `v3d_cube71_tfu: PASS 0 of 24 px wrong (level 1 of 6 faces by 6 TFU jobs with IOC; level 0 0 px changed)` (C2, `v3d_tfu71`), `rpi5_cube_ours: done (C1 and C2 ran)`. Board identity: `IDENT1 VPM_SIZE 8 (65536 bytes) CTL_IDENT1 0x81001431 HUB_IDENT1 0x00081117`, `HUB_IDENT0..3` `0x42554856 0x00081117 0x00001900 0x00020a10`, log "V3D 7.1, 1 core(s), 12 QPUs, MMU yes" | origin/main `d6b35f00d` with `-DYAKOGL_WERROR=ON` (98640 bytes, image sha256 `af17c0c8aa2a`) | 2026-11-28 | `tools/probes/rpi_5/rpi5_cube_ours/README.md`, "On the board" (record directory not kept) |
| P9, P10: gl_test cases 5, 58, 59, 66, 67 and 102 on one context, through `src/v3d`'s 7.1 table | `gl_test` (`driver/samples/zephyr/gl_test`, `rpi_5`) | **6 of 6 PASS**, no refusals: case 5 PASS, case 58 PASS, case 59 PASS, case 66 PASS, case 67 PASS, case 102 PASS; `v3d_gl_test: 6 of 6 cases passed (1245 ms)`, `jobs 27 submitted, 27 completed`, 27 of 27 jobs, 0 failed, 0 MMU faults. Verdict line `rc=0 verdict=done ... result=legacy:gl_test_record_end resets=0 record=absent back_after=369s`. The record's console copy lacks the px and check lines. Cases 59 and 67 are drawn, not refused (a D24S8 buffer kept by the table). Measured on the Pi 5 itself | origin/main `279e34a58` with `-DYAKOGL_WERROR=ON` (2889376 bytes, 93.11 % of sram0, image sha256 `30d0f2d5…0fb5`) | 2026-12-04 | `records/rpi5/20261204-0458-gltest-279e34a5-30d0f2d5` (gitignored); `driver/samples/zephyr/gl_test/README.md`, "On the board" |
| P13, item 10: dEQP-GLES2 image SMALL (227 cases: info, prerequisite, color_clear, implementation_limits, read_pixels, depth_range, dither, default_vertex_attrib, shader_api, buffer) through the 7.1 table | `deqp` image SMALL (`tools/cts/pi5-deqp-images.sh`, `rpi_5`) | **221 Pass, 6 Fail, 0 NotSupported**, 227 of 227 with a result, 1542 of 1542 jobs completed, 0 failed, 0 MMU faults, 0 hung: `v3d_deqp: build 80351da69 DONE: 227 cases, P 221 F 6 R 0 N 0 other 0`; `board.sh pi5 SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=413s`. The 6 Fail are the table's refusal `DepthScaleTooSmall` ("a depth range whose Z scale is under 0.01 (it needs the no-guardband clipper packet)", `glDrawElements was not recorded (-134)`, GL_INVALID_OPERATION): `depth_range.compare.{half_to_half,one_to_one,zero_to_zero}` and `depth_range.write.{half_to_half,one_to_one,zero_to_zero}`; the image counts them F, not R, because the refusal is logged once. `GL_RENDERER` prints `Broadcom V3D 4.2 (YakoGL)` (`info.renderer` Pass). Tally: 221 Pass, 6 Fail. The 7.1 table is plan #384's; not fixed here. Measured on the Pi 5 itself (`board.sh pi5 tree`, one tryboot per image; no `get_throttled` fault: 0x0 before) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`) with `tools/cts/pi5-deqp-images.sh`, rpi_5 stage 1 tree (`deps-env.sh --build --board rpi_5`) (image sha256 `b55453df…e88c`) | 2026-12-05 | `records/rpi5/20261205-1229-deqp10-80351da6/20261205-1216-SMALL-b55453df` (gitignored) |
| P13, item 10: dEQP-GLES2 image FF (5 cases: flush_finish) through the 7.1 table | `deqp` image FF | **2 Pass, 0 Fail, 3 CompatibilityWarning** (`flush_finish.finish`, `finish_wait`, `flush`: "Suspicious performance behavior"), 5 of 5 with a result, 1024 of 1024 jobs completed, 0 failed, 0 MMU faults: `v3d_deqp: build 80351da69 DONE, none failed: 5 cases, P 2 F 0 R 0 N 0 other 3`; `board.sh pi5 FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=415s`. The warnings are a timing verdict, not a refusal: the cases take 15 to 48 s each (169.9 s for 5), 25 jobs "render took 1200 ms (slow; past 1000 ms)", where the other images take 20 to 170 ms a case; a CompatibilityWarning is not a Fail (the tally's "Fail 0"), named as a new cause (the flush_finish cases' per-frame time on the 7.1 table). Measured on the Pi 5 itself (`board.sh pi5 tree`, one tryboot per image; no `get_throttled` fault: 0x0 before) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`) with `tools/cts/pi5-deqp-images.sh`, rpi_5 stage 1 tree (`deps-env.sh --build --board rpi_5`) (image sha256 `f08bef30…0ca31`) | 2026-12-05 | `records/rpi5/20261205-1229-deqp10-80351da6/20261205-1200-FF-f08bef30` (gitignored) |
| P13, item 10: dEQP-GLES2 image MISC (60 cases: depth_stencil_clear 11, lifetime 33, multisample 16) through the 7.1 table | `deqp` image MISC | **44 Pass, 0 Fail, 16 NotSupported**, 60 of 60 with a result, 89 of 89 jobs completed, 0 failed, 0 MMU faults: `v3d_deqp: build 80351da69 DONE, none failed: 60 cases, P 44 F 0 R 0 N 16 other 0`; `board.sh pi5 MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s`. The 16 NotSupported are all `functional.multisample.*` ("No multisample buffers": the platform has no multisample config, the same on every board). Measured on the Pi 5 itself (`board.sh pi5 tree`, one tryboot per image; no `get_throttled` fault: 0x0 before) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`) with `tools/cts/pi5-deqp-images.sh`, rpi_5 stage 1 tree (`deps-env.sh --build --board rpi_5`) (image sha256 `180e49f4…72b6`) | 2026-12-05 | `records/rpi5/20261205-1229-deqp10-80351da6/20261205-1208-MISC-180e49f4` (gitignored) |
| P13, item 11: dEQP-GLES2 image D (305 cases run: shaders algorithm, builtin_variable, conditionals, declarations, discard, fragdata, function, misc, qualification_order, reserved_operators, return, linkage, invariance; the table's header says 292) through the 7.1 table | `deqp` image D (`tools/cts/pi5-deqp-images.sh`, `rpi_5`) | **298 Pass, 7 Fail, 0 NotSupported**, 305 of 305 with a result, 420 of 420 jobs completed, 0 failed, 0 MMU faults, 0 hung: `v3d_deqp: build 80351da69 DONE: 305 cases, P 298 F 7 R 0 N 0 other 0`; `board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=413s`. The 7 Fail, each a `glGetError() GL_INVALID_OPERATION` from a draw the table refused (no `R`: the image counts a refusal logged once as F): `discard.{basic,dynamic_loop,function_static_loop,function,static_loop}_texture` (5, `glsShaderRenderCase.cpp:742`; the same refusal E's sampler cases print, "V3D 7.1: the table samples no texture in this build (the texture path is host-test only)": P10's texture wiring, plan #384); `builtin_variable.fragcoord_xyz` (`es2fShaderBuiltinVarTests.cpp:320`) and `builtin_variable.pointcoord` (`:520`) (the `gl_FragCoord`/`gl_PointCoord` y transform "is not given on 7.1 yet", `rpi5-deqp-glmark2.md` section 7 item 5, plan #384; these two cases' own refusal lines were not read from the console, the cause is the section's, not seen here). Tally: 298 Pass, 7 Fail. The table is plan #384's; not fixed here. Measured on the Pi 5 itself (`board.sh pi5 tree`, one tryboot per image, `TREE_ROWS`; `get_throttled` 0x0 after); the console reached `board.sh` as a file (`BOARD_CONSOLE_LOG`) fed from the MCP's last bytes of the run, so the record's `console.raw` holds the end block (not-passed table and the `v3d_deqp: build ... DONE` line), not every case line | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`) with `tools/cts/pi5-deqp-images.sh`, rpi_5 stage 1 tree (`deps-env.sh --build --board rpi_5`) (image sha256 `f6fe4bd2…4632`) | 2026-12-05 | `records/rpi5/20261205-2308-deqp11-80351da6/20261205-2317-D-f6fe4bd2` (gitignored) |
| P13, item 11: dEQP-GLES2 image E (453 cases run: shaders constants, keywords, scoping, struct; the table's header says 352) through the 7.1 table | `deqp` image E | **443 Pass, 10 Fail, 0 NotSupported**, 453 of 453 with a result, 537 of 537 jobs completed, 0 failed, 0 MMU faults, 0 hung: `v3d_deqp: build 80351da69 DONE: 453 cases, P 443 F 10 R 0 N 0 other 0`; `board.sh pi5 E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=422s`. The 10 Fail are all `struct.uniform.sampler_*` (`sampler_array_{fragment,vertex}`, `sampler_{fragment,vertex}`, `sampler_in_array_function_arg_{fragment,vertex}`, `sampler_in_function_arg_{fragment,vertex}`, `sampler_nested_{fragment,vertex}`), `glDrawElements was not recorded (-134)`, GL_INVALID_OPERATION at `glsShaderRenderCase.cpp:742`: the table's refusal "V3D 7.1: the table samples no texture in this build (the texture path is host-test only)" (P10's texture wiring, plan #384; not fixed here). Tally: 443 Pass, 10 Fail. Measured on the Pi 5 itself (same route and console note as image D) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`), same builder and stage 1 tree (image sha256 `3e42ac0c…bce7`) | 2026-12-05 | `records/rpi5/20261205-2308-deqp11-80351da6/20261205-2310-E-3e42ac0c` (gitignored) |
| P13, item 11: dEQP-GLES2 image S1 (2949 cases: shaders.operator) through the 7.1 table | `deqp` image S1 | **2949 Pass, 0 Fail, 0 NotSupported**, 2949 of 2949 with a result, 2949 of 2949 jobs completed, 0 failed, 0 MMU faults, 0 hung (2949 cases in 104278 ms): `v3d_deqp: build 80351da69 DONE, all passed: 2949 cases, P 2949 F 0 R 0 N 0 other 0`; `board.sh pi5 S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s`. No refusal. Measured on the Pi 5 itself (same route and console note as image D) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`), same builder and stage 1 tree (image sha256 `ddb6a84c…90c3`) | 2026-12-05 | `records/rpi5/20261205-2308-deqp11-80351da6/20261205-2329-S1-ddb6a84c` (gitignored) |
| P13, item 11: dEQP-GLES2 image S2 (1910 cases: shaders matrix, swizzles, conversions) through the 7.1 table | `deqp` image S2 | **1910 Pass, 0 Fail, 0 NotSupported**, 1910 of 1910 with a result, 6952 of 6952 jobs completed, 0 failed, 0 MMU faults, 0 hung (1910 cases in 58611 ms): `v3d_deqp: build 80351da69 DONE, all passed: 1910 cases, P 1910 F 0 R 0 N 0 other 0`; `board.sh pi5 S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=413s`. No refusal. Measured on the Pi 5 itself (same route and console note as image D) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`), same builder and stage 1 tree (image sha256 `68db1e3f…bf0`) | 2026-12-05 | `records/rpi5/20261205-2308-deqp11-80351da6/20261205-2336-S2-68db1e3f` (gitignored) |
| P13, item 11: dEQP-GLES2 image S3 (2188 cases run: shaders loops, indexing, preprocessor, constant_expressions; the table's header says 2171) through the 7.1 table | `deqp` image S3 | **2188 Pass, 0 Fail, 0 NotSupported**, 2188 of 2188 with a result, 2190 of 2190 jobs completed, 0 failed, 0 MMU faults, 0 hung (2188 cases in 79153 ms): `v3d_deqp: build 80351da69 DONE, all passed: 2188 cases, P 2188 F 0 R 0 N 0 other 0`; `board.sh pi5 S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=422s`. No refusal. Measured on the Pi 5 itself (same route and console note as image D) | origin/main `80351da6907cc7631527a7d32a33c02f0f6ad133` (`80351da69`), same builder and stage 1 tree (image sha256 `0d7d65d0…43e3`) | 2026-12-05 | `records/rpi5/20261205-2308-deqp11-80351da6/20261205-2344-S3-0d7d65d0` (gitignored) |
| Display: the property mailbox (Q1 of `docs/notes/rpi5-display.md`) | `rpi5_mbox` | **PASS**, `PASS (GET_THROTTLED answered by clear board)`, `done (7 of 7 answered)`, `q1: cache maintenance`: the way without cache calls 0 of 7 answered (rc -5), the ways with clean and invalidate 7 of 7 (firmware revision 0x684bf1ce); the earlier `-EIO` was the missing cache maintenance, not the transport. Q2 is `rpi5_scanout16`'s (next row), Q4 waits for `rpi5_scanout32` | `0e7742f0` (image sha256 65ecd23b) | 2026-11-20 | `tools/probes/rpi_5/rpi5_mbox/README.md`, "On the board" (run directory not kept) |
| Display stage 1: adopt the firmware's plane, frame 1 (Q2 of `docs/notes/rpi5-display.md`) | `rpi5_scanout16` | **PASS**, `rc=0 verdict=done result=legacy:rpi5_scanout16_pass back_after=406s`: `verdicts: PASS (plane adopted, both read-backs match, frcnt 35 -> 38 advanced, EN and VIDEN set)`; 1920x1080 RGB565 at 0x3f800000 on HDMI0, 16 text rows and the pattern, byte-equal after the draw and after a 238370 ms hold (first run 2026-11-21, image `2b88a9f6`, 4147200 bytes, same result); Q2 answered: `q2: yes, list changed (1 list words changed in 238370 ms); word 676 entry-off 4 was 0x8000005d now 0x800000d2 per-frame no: hvs-writeback`: the firmware does not edit its list and does not redraw the plane, word 676 is the plane entry's context word (entry offset 4) that the HVS writes back; proof by registers and bytes, no camera; `get_throttled` 0x0 before and after | `ed71b85b` (image `e4852862`) | 2026-11-22 | `tools/probes/rpi_5/rpi5_scanout16/README.md`, "Q2's list word (2026-11-22)" (run directory not kept) |
| Display: pixel valve, clock and HDMI registers, read only (Q3, Q5, Q6 of `docs/notes/rpi5-display.md`) | `rpi5_dispregs` | **PASS**, `rpi5_dispregs: done (pv 2 of 2, clock tags 16 of 16, hdmi read)`, `verdicts.sh` exit 0; `q3: pv0 runs (both valves run) ...; two pixels per clock: unknown (valve active width 960, HVS FWIDTH 1919)`; `q5: hsm on measured 648006592, bvb off measured 324003296, disp off measured 648009856` (core on, 500000000 Hz set, 910010752 measured); `q6: displays: 1, settings: answered, hdmi: hdmi0 hotplug 1 hd_vid_ctl enable 1, hdmi1 hotplug 0 hd_vid_ctl enable 1; the firmware drives HDMI0` (GET_DISPLAY_SETTINGS 1920x1080, 16 bpp, pitch 3840); no register written; `get_throttled` 0x0 before and after, back to Linux after 168 s | `a9ca11e1` (image `e579e282`) | 2026-11-22 | `tools/probes/rpi_5/rpi5_dispregs/README.md`, "On the board" (run directory not kept) |
| Display: map of the HVS6 list memory and the firmware list's END, read only | `rpi5_dlmap` | **done** (`rpi5_dlmap: done (mem_words 4096, channel 0 END found)`, `verdicts.sh` exit 0, `board.sh` `verdict=no_record` rc 4 only because its label table did not know the probe then): the list memory is 4096 words; channel 0's list starts at `HEADE` 672 and runs 9 entries of NEXT 32 (one VALID plane, seven with VALID clear), its END `0x80000000` is at word 928; channels 1 and 2 have `HEADE` 0, word 0 is a bare END (channel 1 is enabled on it); no 20-word zero span exists (zero words only at 33, 37, 673, 677), unused memory reads `0xb0b0b0b0` (4041 words with bit 31 set), so `q4place: none` by a zero-span test and a list has to go after the found END; no register written; back to Linux after 178 s | `22c5fc5f` (image sha256 `85c94c24`) | 2026-11-25 | `tools/probes/rpi_5/rpi5_dlmap/README.md`, "On the board" (run directory not kept) |
| Display stage 2: our XRGB8888 plane, vblank list swap, restore (Q4 of `docs/notes/rpi5-display.md`) | `rpi5_scanout32` | **PASS, `q4: yes`**: `rc=0 verdict=done boot_verdict=complete result=legacy:rpi5_scanout32_pass resets=0 back_after=183s`; the whole-memory walk found the firmware list's END at word 928 (HEADE 672, 257 words, 8 entries) and placed our 20-word list at word 929 (slots A 929, B 939; the 20 saved words were all `0xb0b0b0b0`), XRGB8888 1920x1080 pitch 7680, buffers A at `0xa00000` and B at `0x217000`. 8 swaps alternated A and B, each written in the vblank (`u3 vblank k: landed=yes ... steps=1 invblank=yes tight=ok`), `DL.LACT` picked up each new head within the frame (`polls=0`), `FRCNT` advanced through every swap (14->15, 28->29, ... 52->53), `pointer-named-ours` each time, both buffers read back with 0 mismatches of 8160; `u3 restore: PASS byte-equal except hw words off 4 (1 differed: 1 skip, 0 expect)`: the hardware writes back only offset 4 of the plane entry (word 676 in the firmware's list, word 933 or 943 in ours), the default `RPI5_SCANOUT32_HW_WORDS=4:skip`; `verdicts.sh` exit 0: `q4: yes`, `verdicts: PASS`; main stack 16 KiB, 12108 unused. The board came back to Linux by itself through the PM watchdog and tryboot (`back=1`, `tools/board.sh pi5`, no `yakogl*` or `tryboot*` file left in `/boot/firmware`, every file under it unchanged), `get_throttled` 0x0 before and after. No camera saw the pixels; taking the `FRCNT` step as the start of vblank rests on no source | `c0b4f33b` (image sha256 `0ff2fc09860e`, Zephyr `af17c0c8aa2a`) | 2026-11-27 | `tools/probes/rpi_5/rpi5_scanout32/README.md`, "On the board" (run directory not kept) |

## ES 3.0: dEQP-GLES3 (stage 4)

Mustpass list: 42,810 cases. Images report ES 3.0 (`REPORT_ES2` off).

**AM62P, whole tree** on `ad2b5ed` (main `e51de0af` plus docs; the same
`src/`, `driver/` and `capi/` as main `a63fcc5b`), 2026-10-14:

| Pass | Fail | NotSupported | QualityWarning | No result |
|---:|---:|---:|---:|---:|
| 36,552 | 2,880 | 2,195 | 185 | 998 |

- Every case that is not Pass: `docs/es3/am62p-gles3-notpass.tsv`.
- The 998 without a result: 987 were image 7 stopping at
  `shaders.builtin_functions.precision.clamp.highp_fragment.vec3`
  (`ResourceError`), and 11 slow `texture.filtering.3d` cases did not start.
  Images 20 and 21 hang the GPU in `texture.filtering.3d`
  (`docs/notes/pvr-3d-mipmap-hang.md`).
- Image 7 after `ffee428a`, on the board 2026-10-25 (main `be84094b`): the
  `clamp.highp_fragment.vec3` case passes and the 48 `common.round` /
  `roundeven` cases pass. The old image still hit the 600 s watchdog after 976
  cases (`precision` runs 0.7 to 1.1 s a case), so the table is now 31 images
  (`precision` weighted 6x, README section 2e). On that table images 7 to 10
  (420, 330, 366 and 1,119 cases) and image 6 (1,633 cases) each ended `done`
  with every begun case given a result; image 7 returned after 531 s of the 600
  s. Not yet run: the other 26 images of the 31-image table.
- Failing there, not investigated: `common.modf` (24 cases) and the
  `precision` `mat4`, `mat4x2` and `mat4x3` cases of `matrixcompmult`,
  `outerproduct` and `transpose`.
- Rows re-run later replace their groups (2026-10-14, 0 resets):
  on `cd738b1a` transform_feedback 882 / 882, ubo 1,099 / 1,099,
  occlusion_query 62 / 62, `fbo.blit.conversion` 325 pass / 0 fail / 112
  NotSupported, `fragment_ops.scissor` 26 / 26; on `4e62d171`
  `fragment_ops.blend.fbo_srgb` 1,152 / 1,152.

**AM62P, gl_test ES 3.0 cases** on `cd738b1a`: 196 `occl`, 200 `intrt`, 201
`usamp`, 202 `blitconv`, 203 `tfcap`, 204 `srgb` and 205 `mappbo` all pass, 0
resets.

**Pi 4, whole tree**, 151 of 151 images (`tools/cts/pi4-gles3-tree.txt`; recipe
`docs/es3/board-recipe-pi4.md`; origin/main, tryboot, console through the UART bridge in
`$BOARD_UART`; `docs/es3/pi4-gles3-fails.tsv`, commit `959fccb8a`): each case's result is
from its newest run, at `02a2ed23` (20 images), `87881c78` (76) and `b1b5b845` only (55;
2026-11-25, 131 rows, 35 min 09 s of dEQP time, 0 GPU recoveries, 0 hung jobs, 0 resets).
42,810 mustpass cases, every one with a result: 39,519 Pass / 1,399 Fail /
1,877 NotSupported / 4 QualityWarning / 11 ResourceError / 0 without a result. Of the
1,877 NotSupported, 1,824 are allowed by ES 3.0 (ASTC 1,274, float render targets 334,
indexed draw buffers 89, sRGB R8/RG8 64, samples above 4 18, no multisample default
framebuffer 16, program binaries 14, separate depth and stencil 12, multiview 3) and 53
are real gaps (RC8, plan #339). All 1,399 Fails and 11 ResourceErrors are open: no family
is known to be fixed on main since its run (a host fix is not a board flip). 122 Fails
are RC8 (plan #339), 6 are RC14 (plan #368); the largest of the rest are `texture.shadow`
432 (RC5), `shaders.texture_functions` 294, `fbo.render` 275, `shaders.builtin_functions`
54, `fbo.color` 50. Per family: `tools/cts/pi4-gles3-families.txt`,
`docs/es3/pi4-gles3-notpass.tsv` (3,301 rows) and the 'Pi 4 (V3D) failures by cause
family' section of `docs/es3-cts-failures.md`. Records:
`tools/cts/log/2026-11-pi4-gles3-*/`. Not run on these commits: the ES 2.0 regression rows
and the ES 3.0 gl_test cases. Next: the host fixes of plan #428 (HOST-ONLY, one per
family), then a board rerun of the images they change on the reTerminal (CM4, same
BCM2711 / V3D 4.2, to be said in the record) once plan #427's runner is on main.

**Host, ES 3.0 back-end capability (HOST-ONLY, no GPU result)**: the GC7000UL
samples eight more storage classes in the library (`541975a2`; descriptor
`dc83be67`, `docs/es3/gc-formats.md`). Measured at `541975a2` with
`tools/cts/host-deqp-run.sh --gpu=vivante --module=gles3`: `texture.format`
546 cases, 498 fail / 48 NotSupported, upload refusals 200 -> 64 (compile 0,
image 434); `texture.specification` 1,163 cases, 6 pass / 1,157 fail, upload
refusals 448 -> 141 (compile 0, image 1,013, framebuffer incomplete 3).
Per-group host verdicts on the three GPUs: `docs/es3/host-gles3-tip.tsv`
(`70142d35`).

**i.MX8MP**: not run on the board (recipe `docs/es3/board-recipe-imx8mp.md`).
