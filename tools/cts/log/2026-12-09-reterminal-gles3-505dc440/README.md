<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# reTerminal (CM4) dEQP-GLES3 rerun at 505dc440: fbo, fragment_out, compile, state and transform-feedback cases

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

commit: 505dc4406d6fc22b96e40cf4fa1e25b4c6655894 (`origin/main`, 2026-12-09)

Plan #428 (Pi 4 / V3D 4.2 half of ROADMAP stage 4), item `rt-verdict-fbo`,
acceptance criterion c5 for the families fixed on the host: fbo.render (incl.
F2, `d3c73be59`), fbo.color and fbo.blit (FB2, FB3), fragment_out.random (FR2),
fbo.invalidate / lifetime, negative_api, state_query, shaders.fragdepth, the
small compile families (samplers 3d, metamorphic, uniform_block) and
transform_feedback (TF1, TF2). All fixes named are ancestors of `505dc440`.

## What ran

The cases are the not-Pass (Fail, ResourceError) cases of the Pi 4 state
(`tools/cts/slices.py state --board pi4 --set gles3 --cases
Fail,QualityWarning,ResourceError`) whose families above have a merged host
fix, mapped to the tree images that hold them by `tools/cts/pi4-rerun-set.py
--notpass`: FB2 3, FB3 50, FB4 283, FR2 31, M1 7, R1 14, S10 15, S16 1, S32d 2,
SQ 26, LT 1, TF1 1, TF2 1 (435 cases). They ran as five images built with
`tools/cts/pi4-deqp-images.sh` (`DEQP_MODULE=gles3`) from a table whose
filters list exactly those cases, one image per group (the Pass cases of the
tree images were not rerun; NotSupported cases were not rerun):

| image | tree images | cases | sha256 | build |
|---|---|---|---|---|
| RFB4 | FB4 (fbo.render, fbo.invalidate) | 283 | `81063eedb8b78791f1f3003179d9641c82aa9b6a07162ca6f9ccb2aed5127b38` | 505dc4406 |
| RFB23 | FB2, FB3 (fbo.blit, fbo.color) | 53 | `4307c49a285d584c0dd4f08294cb57a9d09cc927bc0d51ff56381a5a6fdc9b0e` | 505dc4406 |
| RMIX | FR2, M1, R1, S10, S16, S32d, SQ | 96 | `4cf1fa044c9c49e1d36751fbf4c3cc46d11e0ab0abeeac512081da967ca25321` | 505dc4406 |
| RLT | LT (lifetime, alone: its group init needs transform feedback) | 1 | `0e53ebdb394ee2b689aef9d739fca6804834d013dd9c988396a4f07ba00a8eae` | 505dc4406 |
| RTF | TF1, TF2 (transform_feedback) | 2 | `43e2bad944361e3fa899d521c258f6872e4fba468529e3f28139bf038d02e1a0` | 505dc4406 |

The images are the stock `rpi_4b` deqp sample (PM watchdog armed by the board
layer, `board: watchdog armed`, `V3D_DEQP_LIFETIME_S` default); only
`CONFIG_DEQP_CASE` differs from the tree's images. Stage 1:
`tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`, VK-GL-CTS
at 93bca01.

## Commands, in order

The console is the farm's `reterminal-console` lease, whose MCP server holds
the serial bridge, so every run used the console-file route
(`RETERMINAL_CONSOLE_LOG`, `tools/board.sh` header "The pi5 console file"):
the session appended the MCP's `serial_read` replies through
`tools/console_unescape.py --json --since <offset>`, each reply checked
against its own byte count before it was appended.

1. Watchdog image first (`docs/notes/reterminal-cm4.md`, "What differs", 5):
   `RETERMINAL_HOST RETERMINAL_CONSOLE_LOG tools/board.sh reterminal run
   <gl_test rpi_4b zephyr.bin> <rundir> gltest` (gl_test built with `west
   build -b rpi_4b driver/samples/zephyr/gl_test` at 505dc4406). It came
   back to Linux through the PM watchdog; only then the dEQP images ran.
2. `RETERMINAL_HOST RETERMINAL_CONSOLE_LOG tools/board.sh reterminal run
   <image> <rundir> RFB4` (default `RUN_BOUND`).
3. The same for RFB23, RMIX, RLT and RTF with `RUN_BOUND` set, so that
   `board.sh` follows the console file while the session relays it (the
   relay is slower than the run; the image's own lifetime and watchdog are
   unchanged).

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=308s measured_on=reTerminal(CM4)
board.sh reterminal RFB4 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=420s measured_on=reTerminal(CM4)
board.sh reterminal RFB23 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:deqp_summary resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
board.sh reterminal RMIX rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=418s measured_on=reTerminal(CM4)
board.sh reterminal RLT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal RTF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
```

RFB4's `no_end_line` is the relay, not the board: the image ran to its end
(its end line below, `complete=1`, 283 of 283 with a result) and the board
returned to Linux, but the session's relay of its 130 KB console had not
reached the end line within the default 420 s `RUN_BOUND`. Its console in
this slice was read again from the console MCP's buffer after the run
(offsets of the same lease, each chunk checked against its byte count), from
the firmware's first line to the image's end line. The later runs set
`RUN_BOUND` for that reason.

The images' end lines:

```
RFB4   v3d_deqp: build 505dc4406 DONE: 283 cases, P 0 F 283 R 0 N 0 other 0
RFB23  v3d_deqp: build 505dc4406 DONE, all passed: 53 cases, P 53 F 0 R 0 N 0 other 0
RMIX   v3d_deqp: build 505dc4406 DONE: 96 cases, P 62 F 34 R 0 N 0 other 0
RLT    v3d_deqp: build 505dc4406 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
RTF    v3d_deqp: build 505dc4406 DONE, all passed: 2 cases, P 2 F 0 R 0 N 0 other 0
```

Every image: `complete=1`, `N cases begun, N with a result, 0 without`,
`FIRST FAILURE: none (no timeout)`, 0 GPU recoveries, 0 MMU faults, no hung
job, 0 binner out-of-memory jobs, 0 allocations refused for lack of GPU
memory. Every run came back to Linux through the PM watchdog (a new boot_id
each time); no run needed a person.

## Result against the Pi 4 state

Moved to Pass (all were Fail, the two transform_feedback cases ResourceError,
on the Pi 4):

- fbo.blit.default_framebuffer r8 (3) and fbo.color (50): all 53.
- fragment_out.random seeds 11, 27, 31, 43, 64 (the FR2 set).
- shaders.fragdepth (15), samplers.single_tex_3d / multi_tex_3d (14),
  shaders.metamorphic.synthetic.variant_3, shaders.uniform_block.valid
  long_instance_name_fragment / _vertex.
- negative_api: buffer.blit_framebuffer, shader.uniformui(v)_incompatible_type,
  texture.texsubimage2d / 3d.
- state_query: 20 of 26 (compressed_texture_formats, max_fragment_input,
  max_varying, max_vertex_output, the integers64 limits, rbo
  renderbuffer_component_size_color, shader program_active_uniform_types and
  program_binary).
- lifetime.attach.deleted_output.buffer_transform_feedback; transform_feedback
  array.interleaved.lines.highp_ivec4 and basic_types.interleaved.lines.highp_mat4.

Still Fail:

- fbo.render: all 275 rerun cases, `Image comparison failed` (recreate_color,
  recreate_depth_stencil, resize, shared_colorbuffer, shared_colorbuffer_clear,
  shared_depth_stencil, stencil_clear). The host fixes (fbo.render, F2) do not
  carry to the board.
- fragment_out.random: the 26 RC14 seeds (`fragment output at location N ends
  at 4, beyond the 3 draw buffers`), plan #368.
- fbo.invalidate unbind_blit_msaa_* (8), negative_api.buffer
  blit_framebuffer_multisample and read_pixels_fbo_format_mismatch,
  state_query max_samples (2): multisample renderbuffers, plan #339.
- state_query max_draw_buffers / max_color_attachments getfloat and
  getinteger64 (4): the draw-buffer count, plan #368.

## Files

- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
- `<image>.console.txt`: the UART console of each run, from the firmware's
  first line to the image's end line, carriage returns and terminal control
  bytes removed. The root partition's PARTUUID on the firmware's
  command-line echo is replaced by `<partuuid>`. The Linux shutdown before
  each tryboot and the login banner after the watchdog reset are not kept.
